//! Reads MVR files (My Virtual Rig): a stage as planned in another program,
//! with its lights, their types and addresses, trusses and what else stands
//! there. Lengths are in millimetres, x to the right, y away from the
//! audience, z up.

use super::{write, gdtf::{self, all, kids, times, Light, Matrix, HERE}, model::{self, Bounds}, LARGEST};
use lichtpult_core::{patch::{self, NewLights}, stage::{StageObject, Thing, THINGS}, *};
use roxmltree::{Document, Node};
use std::{collections::{BTreeMap, BTreeSet}, io::Read};
use uuid::Uuid;

/// Plan units in a metre, as the usual sizes of stage things have it.
pub(super) const METRE: f64 = 25.0;
/// Lights closer than this on the plan would cover each other.
const APART: f64 = 11.0;
/// More things than this are scenery nobody wants to see behind the lights.
const THINGS_AT_MOST: usize = 400;

/// What the file says about a light beyond what a show keeps.
pub(super) struct About {
    /// As in the file, where several lights can have the same name.
    pub name: String,
    pub addressed: bool,
    /// None if the file has no light type for it.
    pub light: Option<Typed>,
}

#[derive(Clone)]
pub(super) struct Typed {
    pub type_id: Option<Uuid>,
    pub mode: String,
}

pub(super) struct Plan {
    pub show: Show,
    pub notes: Vec<String>,
    pub lights: BTreeMap<Uuid, About>,
}

/// A stage plan as a show, and what to know about it.
pub fn stage(name: &str, bytes: &[u8]) -> Result<(Show, Vec<String>), String> {
    plan(name, bytes, &|_, usual| usual).map(|p| (p.show, p.notes))
}

/// The same id every time the file is read, as long as it gives one.
fn own_id(n: Node, used: &mut BTreeSet<Uuid>) -> Uuid {
    let id = n.attribute("uuid").map(str::trim).filter(|u| !u.is_empty())
        .map(|u| Uuid::parse_str(u).unwrap_or_else(|_| Uuid::new_v5(&Uuid::NAMESPACE_URL, format!("mvr/{u}").as_bytes())))
        .filter(|u| !u.is_nil() && !used.contains(u)).unwrap_or_else(Uuid::new_v4);
    used.insert(id);
    id
}

/// `scale` gets the ids of all that is in the file and the scale that suits
/// it, and says how many plan units a metre has.
pub(super) fn plan(name: &str, bytes: &[u8], scale: &dyn Fn(&BTreeSet<Uuid>, f64) -> f64) -> Result<Plan, String> {
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(bytes)).map_err(|e| format!("cannot open the MVR file: {e}"))?;
    let mut files: BTreeMap<String, usize> = BTreeMap::new();
    for i in 0..zip.len() {
        if let Some(n) = zip.by_index(i).ok().and_then(|f| f.name().ok().map(|n| n.to_lowercase())) {
            files.insert(n, i);
        }
    }
    let mut read = |name: &str| -> Option<Vec<u8>> {
        let mut data = vec![];
        zip.by_index(*files.get(&name.to_lowercase())?).ok()?.take(8 * LARGEST).read_to_end(&mut data).ok()?;
        Some(data)
    };
    let text = read("GeneralSceneDescription.xml").ok_or("there is no stage in this MVR file")?;
    let text = String::from_utf8_lossy(&text);
    let doc = Document::parse(text.trim_start_matches('\u{feff}').trim_end_matches('\0')).map_err(|e| format!("cannot read the MVR file: {e}"))?;
    let scene = all(doc.root_element(), "Scene").next().ok_or("there is no stage in this MVR file")?;

    let mut parts = vec![];
    for layer in kids(scene, "Layers").flat_map(|l| kids(l, "Layer")) {
        walk(layer, &HERE, 0, &mut parts);
    }
    let mut show = Show { name: name.into(), ..Show::default() };
    let mut notes = vec![];
    let lights: Vec<&(Node, Matrix)> = parts.iter().filter(|p| p.0.has_tag_name("Fixture")).collect();
    let mut used = BTreeSet::new();
    let ids: Vec<Uuid> = parts.iter().map(|p| own_id(p.0, &mut used)).collect();
    let scale = scale(&used, usual_scale(&lights));
    show.metre = Some(scale);
    let light_ids: Vec<Uuid> = parts.iter().zip(&ids).filter(|p| p.0.0.has_tag_name("Fixture")).map(|p| *p.1).collect();
    let about = add_lights(&mut show, &lights, &light_ids, scale, &mut read, &mut notes);

    let symbols: BTreeMap<&str, Node> = all(scene, "Symdef").filter_map(|s| Some((s.attribute("uuid")?, s))).collect();
    let mut sizes: BTreeMap<String, Option<Bounds>> = BTreeMap::new();
    let (mut things, mut unseen) = (vec![], 0);
    for ((n, at), id) in parts.iter().zip(&ids).filter(|p| !p.0.0.has_tag_name("Fixture")) {
        // Files that refer in circles come to an end.
        let (mut corners, mut left) = (vec![], 10_000);
        let mut size = |file: &str| *sizes.entry(file.into()).or_insert_with(|| model::bounds(file, &read(file)?));
        kids(*n, "Geometries").for_each(|g| shape(g, at, &symbols, 0, &mut left, &mut size, &mut corners));
        match thing(*n, *id, at, &corners, scale) {
            Some(t) => things.push(t),
            None => unseen += 1,
        }
    }
    // Large things first, so that they do not cover the small ones.
    things.sort_by(|a, b| (b.size.0 * b.size.1).total_cmp(&(a.size.0 * a.size.1)));
    if things.len() > THINGS_AT_MOST {
        notes.push(format!("The file has {} stage parts. The largest {THINGS_AT_MOST} are on the plan.", things.len()));
        things.truncate(THINGS_AT_MOST);
    }
    // From the floor to the top.
    things.sort_by(|a, b| a.height_m.unwrap_or(0.0).total_cmp(&b.height_m.unwrap_or(0.0)));
    if unseen > 0 {
        notes.push(format!("{unseen} stage parts are left out because the file does not say how large they are, or they are tiny."));
    }
    show.stage = things;
    if show.fixtures.is_empty() && show.stage.is_empty() {
        return Err("there are no lights and no stage in this MVR file".into());
    }
    Ok(Plan { show, notes, lights: about })
}

/// "{1,0,0}{0,1,0}{0,0,1}{0,0,0}": where the axes point, and the place.
fn matrix(n: Node) -> Matrix {
    let text = kids(n, "Matrix").next().and_then(|m| m.text()).unwrap_or("");
    let v: Vec<f64> = text.split(['{', '}', ',']).filter_map(|v| v.trim().parse().ok()).filter(|v: &f64| v.is_finite()).collect();
    if v.len() != 12 {
        return HERE;
    }
    std::array::from_fn(|r| std::array::from_fn(|c| if r == 3 { HERE[3][c] } else { v[c * 3 + r] }))
}

/// Lists everything that is somewhere, in layers and groups.
fn walk<'a, 'd>(n: Node<'a, 'd>, at: &Matrix, depth: usize, out: &mut Vec<(Node<'a, 'd>, Matrix)>) {
    if depth > 32 || out.len() > 50_000 {
        return;
    }
    let at = times(at, &matrix(n));
    if ["Fixture", "Truss", "SceneObject", "VideoScreen"].contains(&n.tag_name().name()) {
        out.push((n, at));
    }
    for c in kids(n, "ChildList").flat_map(|l| l.children()).filter(Node::is_element) {
        walk(c, &at, depth + 1, out);
    }
}

fn word<'a>(n: Node<'a, '_>, tag: &'static str) -> Option<&'a str> {
    kids(n, tag).next()?.text().map(str::trim).filter(|t| !t.is_empty())
}

/// Lights are drawn larger than they are, so a tight rig gets a larger plan.
fn usual_scale(lights: &[&(Node, Matrix)]) -> f64 {
    let at: Vec<(f64, f64)> = lights.iter().map(|l| (l.1[0][3] / 1000.0, l.1[1][3] / 1000.0)).collect();
    // Enough to see how tight it is.
    let mut near: Vec<f64> = at.iter().take(1500).map(|a| {
        at.iter().map(|b| (a.0 - b.0).hypot(a.1 - b.1)).filter(|d| *d > 0.05).fold(f64::MAX, f64::min)
    }).filter(|d| *d < f64::MAX).collect();
    near.sort_by(f64::total_cmp);
    near.get(near.len() / 10).map_or(METRE, |d| (APART / d).clamp(METRE, 3.0 * METRE))
}

fn add_lights(show: &mut Show, lights: &[&(Node, Matrix)], ids: &[Uuid], scale: f64, read: &mut dyn FnMut(&str) -> Option<Vec<u8>>, notes: &mut Vec<String>) -> BTreeMap<Uuid, About> {
    let mut about = BTreeMap::new();
    let mut types: BTreeMap<String, Option<Light>> = BTreeMap::new();
    let (mut unknown, mut modeless, mut unplugged, mut torn) = (vec![], vec![], vec![], vec![]);
    let mut count: BTreeMap<String, usize> = BTreeMap::new();
    let label = |n: Node| n.attribute("name").map(str::trim).filter(|s| !s.is_empty()).unwrap_or("Light").to_string();
    lights.iter().for_each(|l| *count.entry(label(l.0).to_lowercase()).or_default() += 1);
    let mut taken: BTreeSet<String> = BTreeSet::new();
    let mut later = vec![];
    for ((n, at), id) in lights.iter().zip(ids) {
        // Programs often name all lights after their type.
        let mut name = label(*n);
        if count[&name.to_lowercase()] > 1 {
            if let Some(id) = word(*n, "FixtureID").or(word(*n, "UnitNumber")).filter(|i| *i != "0") {
                name = format!("{name} {id}");
            }
        }
        let mut free = name.clone();
        let mut i = 2;
        while !taken.insert(free.to_lowercase()) {
            free = format!("{name} {i}");
            i += 1;
        }
        let name = free;

        let spec = word(*n, "GDTFSpec").unwrap_or("").to_string();
        let light = types.entry(spec.clone()).or_insert_with(|| {
            let data = read(&spec).or_else(|| read(&format!("{spec}.gdtf")))?;
            gdtf::read(&data).ok()
        });
        let (profile, mode) = match light {
            Some(l) => {
                let wanted = word(*n, "GDTFMode").unwrap_or("");
                let mode = l.starts.iter().position(|m| m.0.trim() == wanted);
                if mode.is_none() {
                    modeless.push(name.clone());
                }
                (l.profile.clone(), mode.unwrap_or(0))
            }
            None => {
                unknown.push(name.clone());
                let Some(p) = patch::generic().into_iter().find(|p| p.name == "Dimmer") else { continue };
                (p, 0)
            }
        };
        // A show of its own finds the usual size and drawing for it.
        let mut one = Show::default();
        let Ok(_) = one.add_lights(NewLights { profile: profile.clone(), mode, name: name.clone(), count: 1, pixels: 1, universe: 1, address: 0 }) else { continue };
        let Some(mut f) = one.fixtures.pop() else { continue };
        f.id = *id;
        show.profiles.entry(profile.id).or_insert(profile);

        let mut addresses: Vec<(i64, u32)> = all(*n, "Address").filter_map(|a| {
            let text = a.text()?.trim();
            // Counted through all universes, or "universe.address".
            let v = match text.split_once('.') {
                Some((u, a)) => (u.trim().parse::<u32>().ok()?.checked_sub(1)?).checked_mul(512)?.checked_add(a.trim().parse().ok()?)?,
                None => text.parse().ok()?,
            };
            Some((a.attribute("break").and_then(|b| b.trim().parse().ok()).unwrap_or(0), v.checked_sub(1)?))
        }).collect();
        addresses.sort();
        if let Some(l) = light {
            // The parts must follow each other as they do here.
            let starts = &l.starts[mode].1;
            if starts.len() > 1 && addresses.iter().zip(starts).any(|(a, s)| a.1 as i64 - addresses[0].1 as i64 != s.1 as i64) {
                torn.push(name.clone());
            }
        }
        about.insert(*id, About {
            name: label(*n), addressed: addresses.first().is_some_and(|a| a.1 / 512 < patch::LAST_UNIVERSE as u32),
            light: light.as_ref().map(|l| Typed { type_id: l.type_id, mode: l.starts[mode].0.clone() }),
        });
        place(&mut f, at, scale, light.as_ref());
        match addresses.first().filter(|a| a.1 / 512 < patch::LAST_UNIVERSE as u32) {
            Some((_, a)) => {
                (f.universe, f.address) = ((a / 512 + 1) as u16, (a % 512) as u16);
                if !show.universes.iter().any(|u| u.number == f.universe) {
                    show.universes.push(Universe { number: f.universe, label: String::new(), refresh_hz: 40.0, priority: 100 });
                }
                show.fixtures.push(f);
            }
            None => later.push(f),
        }
    }
    show.universes.sort_by_key(|u| u.number);
    // Lights without an address get what the others left.
    for mut f in later {
        unplugged.push(f.name.clone());
        (f.universe, f.address) = show.free_address(show.footprint(&f) as u32);
        if !show.universes.iter().any(|u| u.number == f.universe) {
            show.universes.push(Universe { number: f.universe, label: String::new(), refresh_hz: 40.0, priority: 100 });
        }
        show.fixtures.push(f);
    }
    let stacked = spread(&mut show.fixtures);
    let mut note = |list: &[String], what: &str| match list {
        [] => {}
        [one] => notes.push(format!("{what}: {one}.")),
        [some @ ..] if some.len() <= 6 => notes.push(format!("{what}: {}.", some.join(", "))),
        [some @ ..] => notes.push(format!("{what}: {} and {} more.", some[..5].join(", "), some.len() - 5)),
    };
    note(&unknown, "The file has no light type for these, so they are simple dimmers for now");
    note(&modeless, "The mode in the plan is not in the light type, so these use its first one");
    note(&unplugged, "These had no DMX address and got a free one");
    note(&torn, "These have parts with addresses of their own. Only the first address fits, so set the others on the light to follow it");
    note(&stacked, "These hang above each other and are drawn side by side");
    notes.extend(show.patch_problems());
    about
}

fn place(f: &mut Fixture, at: &Matrix, scale: f64, light: Option<&Light>) {
    let Some(p) = &mut f.placement else { return };
    let (x, y) = (at[0][3] / 1000.0 * scale, at[1][3] / 1000.0 * scale);
    let axis = |c: usize| (at[0][c], at[1][c], at[2][c]);
    let (ux, uy, _) = axis(0);
    // A bar that stands upright has no direction on the plan.
    let turn = if ux.hypot(uy) > 0.3 { uy.atan2(ux) } else { 0.0 };
    for q in &mut p.line {
        let (dx, dy) = (q.0 - p.x, q.1 - p.y);
        *q = (x + dx * turn.cos() - dy * turn.sin(), y + dx * turn.sin() + dy * turn.cos());
    }
    (p.x, p.y) = (x, y);
    p.height_m = Some((at[2][3] / 1000.0).clamp(0.0, 100.0)).map(|h| (h * 100.0).round() / 100.0);
    let head = p.home_deg != 0.0;
    if !head {
        p.rotation_deg = round(turn.to_degrees());
        return;
    }
    // Tilting turns the beam from straight down towards its y axis, or away
    // from it if the channel runs the other way.
    let back = light.is_some_and(|l| l.tilt_back);
    let (vx, vy, _) = axis(1);
    if vx.hypot(vy) > 0.3 {
        let (vx, vy) = if back { (-vx, -vy) } else { (vx, vy) };
        p.home_deg = round(vy.atan2(vx).to_degrees());
    }
    // Upside down, on the floor, it turns the other way seen from above.
    let floor = at[2][2] < -0.3;
    p.pan_inverted = light.is_some_and(|l| l.pan_back) != floor;
}

fn round(degrees: f64) -> f64 {
    (degrees * 10.0).round() / 10.0 + 0.0
}

/// Lights at the same spot of the plan go next to each other. Returns them.
fn spread(fixtures: &mut [Fixture]) -> Vec<String> {
    let mut spots: BTreeMap<(i64, i64), Vec<usize>> = BTreeMap::new();
    for (i, f) in fixtures.iter().enumerate() {
        if let Some(p) = &f.placement {
            spots.entry(((p.x / 3.0).round() as i64, (p.y / 3.0).round() as i64)).or_default().push(i);
        }
    }
    let mut names = vec![];
    for list in spots.values_mut().filter(|l| l.len() > 1) {
        let height = |i: usize| fixtures[i].placement.as_ref().and_then(|p| p.height_m).unwrap_or(0.0);
        list.sort_by(|a, b| height(*b).total_cmp(&height(*a)));
        let n = list.len();
        for (k, i) in list.iter().enumerate() {
            let Some(p) = &mut fixtures[*i].placement else { continue };
            let dx = (k as f64 - (n - 1) as f64 / 2.0) * p.size.0.max(9.0) * 1.2;
            p.x += dx;
            p.line.iter_mut().for_each(|q| q.0 += dx);
            names.push(fixtures[*i].name.clone());
        }
    }
    names
}

/// Corners of all models in it, in the room.
fn shape<'a>(g: Node<'a, '_>, at: &Matrix, symbols: &BTreeMap<&str, Node<'a, '_>>, depth: usize, left: &mut u32, size: &mut dyn FnMut(&str) -> Option<Bounds>, out: &mut Vec<[f64; 3]>) {
    if depth > 8 {
        return;
    }
    for n in g.children().filter(Node::is_element) {
        if *left == 0 {
            return;
        }
        *left -= 1;
        let at = times(at, &matrix(n));
        match n.tag_name().name() {
            "Geometry3D" => if let Some(b) = n.attribute("fileName").and_then(&mut *size) {
                out.extend(model::corners(b).map(|c| model::put(&at, c)));
            },
            "Symbol" => if let Some(s) = n.attribute("symdef").and_then(|s| symbols.get(s)) {
                kids(*s, "ChildList").for_each(|l| shape(l, &at, symbols, depth + 1, left, size, out));
            },
            _ => {}
        }
    }
}

fn thing(n: Node, id: Uuid, at: &Matrix, corners: &[[f64; 3]], scale: f64) -> Option<StageObject> {
    let name = n.attribute("name").map(str::trim).unwrap_or("");
    let class = word(n, "Classing").and_then(|c| Uuid::parse_str(c).ok());
    let kind = match (THINGS.iter().find(|t| class == Some(write::class(t.0))), n.tag_name().name()) {
        (Some(t), _) => t.0,
        (_, "Truss") => Thing::Truss,
        (_, "VideoScreen") => Thing::Screen,
        _ => known(name),
    };
    let (lo, hi) = model::around(corners.iter().copied())?;
    // Along the axis that is longest on the plan.
    let turn = (0..3).map(|c| (at[0][c], at[1][c])).map(|(x, y)| {
        let long = |(x, y): (f64, f64)| {
            let d = corners.iter().map(|c| c[0] * x + c[1] * y);
            d.clone().fold(f64::MIN, f64::max) - d.fold(f64::MAX, f64::min)
        };
        let len = x.hypot(y);
        if len > 0.3 { (long((x / len, y / len)), y.atan2(x)) } else { (0.0, 0.0) }
    }).max_by(|a, b| a.0.total_cmp(&b.0)).map_or(0.0, |t| t.1);
    let (s, c) = turn.sin_cos();
    let own = model::around(corners.iter().map(|p| [p[0] * c + p[1] * s, p[1] * c - p[0] * s, 0.0]))?;
    let (wide, deep) = (own.1[0] - own.0[0], own.1[1] - own.0[1]);
    if wide.max(deep) < 200.0 || wide.max(deep) > 500_000.0 {
        return None;
    }
    let (mx, my) = ((own.0[0] + own.1[0]) / 2.0, (own.0[1] + own.1[1]) / 2.0);
    let unit = scale / 1000.0;
    // Half a turn looks the same, and reads better without it.
    let mut degrees = round(turn.to_degrees());
    if degrees > 90.0 { degrees -= 180.0 } else if degrees <= -90.0 { degrees += 180.0 }
    let height = if kind == Thing::Truss { (lo[2] + hi[2]) / 2.0 } else { hi[2] };
    Some(StageObject {
        id, kind,
        name: if name.is_empty() { THINGS.iter().find(|t| t.0 == kind).map_or("Box", |t| t.1).into() } else { name.into() },
        x: (mx * c - my * s) * unit, y: (mx * s + my * c) * unit,
        size: ((wide * unit).clamp(1.0, 5000.0), (deep * unit).clamp(1.0, 5000.0)),
        rotation_deg: degrees,
        height_m: Some((height / 10.0).round() / 100.0).map(|h| h.clamp(0.0, 100.0)),
        line: vec![], thick: 0.0, picture: None, color: None, fill: None,
    })
}

/// What a part is, by its name.
fn known(name: &str) -> Thing {
    let name = name.to_lowercase();
    let words: &[(Thing, &[&str])] = &[
        (Thing::Truss, &["truss", "traverse", "pipe"]),
        (Thing::Riser, &["riser", "platform", "podest"]),
        (Thing::Desk, &["foh", "mixing desk", "console"]),
        (Thing::Stage, &["stage", "bühne", "deck"]),
        (Thing::Curtain, &["curtain", "drape", "molton", "backdrop", "vorhang"]),
        (Thing::Screen, &["screen", "led wall", "leinwand"]),
        (Thing::Audience, &["audience", "crowd", "seats", "publikum"]),
        (Thing::Drums, &["drum", "schlagzeug"]),
        (Thing::Keyboard, &["keyboard", "piano"]),
        (Thing::Speaker, &["speaker", "line array", "subwoofer", "monitor", "lautsprecher"]),
        (Thing::Person, &["person", "singer", "musician", "human"]),
        (Thing::Table, &["table", "tisch"]),
    ];
    words.iter().find(|(_, w)| w.iter().any(|w| name.contains(w))).map_or(Thing::Box, |w| w.0)
}
