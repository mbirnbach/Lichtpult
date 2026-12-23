//! Writes a show's lights and stage as an MVR file, for programs that draw or
//! simulate stages.

use super::{mvr::METRE, write_type::{self, clean, esc, mode_names, Kind}};
use lichtpult_core::{stage::{StageObject, Thing, THINGS}, *};
use std::{collections::{BTreeMap, BTreeSet}, fmt::Write as _};
use uuid::Uuid;

/// Tells the reader what a thing is, whatever its name.
pub(super) fn class(kind: Thing) -> Uuid {
    // The old name of the program stays here, so the ids stay the same.
    Uuid::new_v5(&Uuid::NAMESPACE_URL, format!("lichtwerk/{}", kind.name()).as_bytes())
}

/// Has it a body in the room?
pub(super) fn solid(kind: Thing) -> bool {
    !matches!(kind, Thing::Text | Thing::Line | Thing::Picture)
}

/// Lights below this stand rather than hang, in metres.
const STANDS: f64 = 1.0;

/// How high a light is: as measured, or as the truss it hangs on.
fn height(show: &Show, f: &Fixture) -> Option<f64> {
    f.placement.as_ref()?.height_m.or_else(|| show.truss_of(f)?.height_m)
}

fn heads(show: &Show, f: &Fixture) -> bool {
    show.mode(f).is_some_and(|(_, m)| m.channels.iter().any(|c| c.function == Function::Pan))
}

/// The file, and what to know about it.
pub fn mvr(show: &Show) -> Result<(Vec<u8>, Vec<String>), String> {
    if show.fixtures.is_empty() && !show.stage.iter().any(|o| solid(o.kind)) {
        return Err("there are no lights and no stage in this show".into());
    }
    let mm = 1000.0 / show.metre.unwrap_or(METRE);
    let mut files: Vec<(String, Vec<u8>)> = vec![];
    let (mut low, mut nowhere) = (0, 0);

    // The plan knows whether a head turns mirrored. That is because it stands
    // on the floor, or because its type counts the other way.
    let mut votes: BTreeMap<Uuid, i32> = BTreeMap::new();
    for f in show.fixtures.iter().filter(|f| heads(show, f)) {
        if let Some((p, h)) = f.placement.as_ref().zip(height(show, f)) {
            *votes.entry(f.profile).or_default() += if p.pan_inverted == (h < STANDS) { -1 } else { 1 };
        }
    }
    let backwards = |id: &Uuid| votes.get(id).is_some_and(|v| *v > 0);

    let mut types: BTreeMap<Kind, String> = BTreeMap::new();
    let mut lights = String::new();
    for (i, f) in show.fixtures.iter().enumerate() {
        let known = show.mode(f);
        let mut spec = String::new();
        if let Some((p, _)) = known {
            let kind = if p.per_pixel { Kind { profile: p.id, pixels: f.pixels, columns: f.columns } } else { Kind { profile: p.id, pixels: 1, columns: 0 } };
            let file = match types.get(&kind) {
                Some(n) => n.clone(),
                None => {
                    let word = |s: &str| {
                        let s: String = clean(s).chars().map(|c| if c.is_ascii_alphanumeric() || c == '-' { c } else { '_' }).take(60).collect();
                        s
                    };
                    let base = format!("{}@{}", word(&p.manufacturer), word(&p.name));
                    let mut name = format!("{base}.gdtf");
                    let mut n = 2;
                    while files.iter().any(|f| f.0.eq_ignore_ascii_case(&name)) {
                        name = format!("{base}@{n}.gdtf");
                        n += 1;
                    }
                    files.push((name.clone(), write_type::write(p, &kind, backwards(&p.id))?));
                    types.insert(kind, name.clone());
                    name
                }
            };
            spec = format!("<GDTFSpec>{}</GDTFSpec><GDTFMode>{}</GDTFMode>", esc(&file), esc(&mode_names(p)[f.mode]));
        }
        let h = height(show, f);
        low += (h.is_none() && f.placement.is_some()) as usize;
        nowhere += f.placement.is_none() as usize;
        let at = f.placement.as_ref().map_or(turned(0.0, true, [0.0; 3]), |p| {
            let (mut x, mut y, mut turn) = (p.x, p.y, p.rotation_deg);
            if let [a, b] = p.line[..] {
                (x, y, turn) = ((a.0 + b.0) / 2.0, (a.1 + b.1) / 2.0, (b.1 - a.1).atan2(b.0 - a.0).to_degrees());
            }
            let spot = [x * mm, y * mm, h.unwrap_or(0.0) * 1000.0];
            if heads(show, f) {
                // The y axis is where tilting goes. Pan sees it from the other side on the floor.
                let up = p.pan_inverted == backwards(&f.profile);
                turned(if up { p.home_deg - 90.0 } else { p.home_deg + 90.0 }, up, spot)
            } else {
                turned(turn, h.is_none_or(|h| h >= STANDS), spot)
            }
        });
        // Smart lights have none.
        let address = if f.hue.is_some() { String::new() } else { format!("<Address break=\"0\">{}</Address>", (f.universe.max(1) as u32 - 1) * 512 + f.address as u32 + 1) };
        let _ = writeln!(lights, "<Fixture name=\"{}\" uuid=\"{}\">{at}{spec}<Addresses>{}</Addresses><FixtureID>{n}</FixtureID><FixtureIDNumeric>{n}</FixtureIDNumeric><UnitNumber>0</UnitNumber><CustomId>0</CustomId></Fixture>",
            esc(&f.name), id(f.id), address, n = i + 1);
    }

    let mut things = String::new();
    let mut kinds: BTreeSet<&str> = BTreeSet::new();
    let mut flat = 0;
    let mut classes = String::new();
    for o in show.stage.iter() {
        if !solid(o.kind) {
            flat += 1;
            continue;
        }
        if kinds.insert(o.kind.name()) {
            let _ = write!(classes, "<Class name=\"{}\" uuid=\"{}\"/>", o.kind.name(), id(class(o.kind)));
        }
        thing(o, mm, &mut files, &mut things);
    }

    let mut xml = format!("<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"no\"?>\n<GeneralSceneDescription verMajor=\"1\" verMinor=\"6\" provider=\"Lichtpult\" providerVersion=\"{}\">\n<Scene>\n<AUXData>{classes}</AUXData>\n<Layers>\n", env!("CARGO_PKG_VERSION"));
    for (name, inside) in [("Stage", things), ("Lights", lights)] {
        if !inside.is_empty() {
            let layer = Uuid::new_v5(&Uuid::NAMESPACE_URL, format!("lichtwerk/layer/{name}").as_bytes());
            let _ = write!(xml, "<Layer name=\"{name}\" uuid=\"{}\"><ChildList>\n{inside}</ChildList></Layer>\n", id(layer));
        }
    }
    xml += "</Layers>\n</Scene>\n</GeneralSceneDescription>\n";
    files.insert(0, ("GeneralSceneDescription.xml".into(), xml.into_bytes()));

    let mut notes = vec![];
    if low > 0 {
        notes.push(format!("{low} {} no height yet, so {} on the floor in the file. You can enter heights under Patch.",
            if low == 1 { "light has" } else { "lights have" }, if low == 1 { "it is" } else { "they are" }));
    }
    if nowhere > 0 {
        notes.push(format!("{nowhere} {} not on the plan, so {} in the middle.", if nowhere == 1 { "light is" } else { "lights are" }, if nowhere == 1 { "it is" } else { "they are" }));
    }
    if flat > 0 {
        notes.push("Words, lines and pictures on the plan are not in the file.".into());
    }
    Ok((write_type::zip(&files)?, notes))
}

/// Other programs write these in capitals.
fn id(u: Uuid) -> String {
    u.to_string().to_uppercase()
}

/// Its x axis points this way on the plan. If not `up`, it lies on its back.
fn turned(degrees: f64, up: bool, [x, y, z]: [f64; 3]) -> String {
    let (s, c) = degrees.to_radians().sin_cos();
    let n = |v: f64| format!("{:.6}", v + 0.0).replace("-0.000000", "0.000000");
    let f = if up { 1.0 } else { -1.0 };
    format!("<Matrix>{{{},{},0.000000}}{{{},{},0.000000}}{{0.000000,0.000000,{}}}{{{},{},{}}}</Matrix>", n(c), n(s), n(-s * f), n(c * f), n(f), n(x), n(y), n(z))
}

/// Usual heights in metres for things nobody has measured.
fn usual(kind: Thing) -> f64 {
    match kind {
        Thing::Stage => 0.6,
        Thing::Riser => 0.4,
        Thing::Audience => 0.05,
        Thing::Person => 1.8,
        Thing::Drums => 1.3,
        Thing::Speaker => 1.5,
        Thing::Table => 0.8,
        Thing::Curtain => 4.0,
        Thing::Screen => 2.5,
        _ => 1.0,
    }
}

fn thing(o: &StageObject, mm: f64, files: &mut Vec<(String, Vec<u8>)>, out: &mut String) {
    let (wide, deep) = (o.size.0 * mm, o.size.1 * mm);
    let truss = o.kind == Thing::Truss;
    let bent = o.line.len() > 1;
    let thick = if bent { o.thick.max(1.0) * mm } else { wide.min(deep) };
    let high = if truss { thick.clamp(50.0, 1000.0) } else { o.height_m.unwrap_or(usual(o.kind)).max(0.01) * 1000.0 };
    let bottom = if truss { (o.height_m.unwrap_or(0.0) * 1000.0 - high / 2.0).max(0.0) } else { 0.0 };
    let mut body = |w: f64, d: f64, at: String| {
        let round = o.kind == Thing::Round;
        let name = format!("{}_{:.0}_{:.0}_{:.0}.3ds", if round { "round" } else { "box" }, w, d, high);
        if !files.iter().any(|f| f.0 == name) {
            files.push((name.clone(), model(round, [w, d, high])));
        }
        format!("<Geometry3D fileName=\"{name}\">{at}</Geometry3D>")
    };
    let shape: String = if bent {
        o.line.windows(2).map(|w| {
            let (a, b) = ((w[0].0 * wide, w[0].1 * deep), (w[1].0 * wide, w[1].1 * deep));
            let (dx, dy) = (b.0 - a.0, b.1 - a.1);
            body(dx.hypot(dy).max(1.0), thick, turned(dy.atan2(dx).to_degrees(), true, [(a.0 + b.0) / 2.0, (a.1 + b.1) / 2.0, 0.0]))
        }).collect()
    } else {
        body(wide, deep, String::new())
    };
    let tag = match o.kind {
        Thing::Truss => "Truss",
        Thing::Screen => "VideoScreen",
        _ => "SceneObject",
    };
    let name = if o.name.trim().is_empty() { THINGS.iter().find(|t| t.0 == o.kind).map_or("Box", |t| t.1) } else { o.name.trim() };
    let _ = writeln!(out, "<{tag} name=\"{}\" uuid=\"{}\">{}<Classing>{}</Classing><Geometries>{shape}</Geometries><FixtureID>0</FixtureID><FixtureIDNumeric>0</FixtureIDNumeric></{tag}>",
        esc(name), id(o.id), turned(o.rotation_deg, true, [o.x * mm, o.y * mm, bottom]), id(class(o.kind)));
}

/// A box or a pillar of this size in millimetres that stands on its place, as
/// a 3DS file, which every version of the format allows.
fn model(round: bool, [w, d, h]: [f64; 3]) -> Vec<u8> {
    let around: Vec<(f64, f64)> = if round {
        (0..24).map(|i| (std::f64::consts::TAU * i as f64 / 24.0).sin_cos()).map(|(s, c)| (c * w / 2.0, s * d / 2.0)).collect()
    } else {
        [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)].iter().map(|(x, y)| (x * w / 2.0, y * d / 2.0)).collect()
    };
    let n = around.len() as u16;
    let points: Vec<[f64; 3]> = [0.0, h].iter().flat_map(|z| around.iter().map(move |p| [p.0, p.1, *z])).collect();
    let mut faces: Vec<[u16; 3]> = vec![];
    for i in 0..n {
        let j = (i + 1) % n;
        faces.extend([[i, j, n + j], [i, n + j, n + i]]);
    }
    for i in 1..n - 1 {
        faces.extend([[0, i + 1, i], [n, n + i, n + i + 1]]);
    }
    let chunk = |id: u16, body: Vec<u8>| [&id.to_le_bytes()[..], &(body.len() as u32 + 6).to_le_bytes(), &body].concat();
    let points = [(points.len() as u16).to_le_bytes().to_vec(), points.iter().flatten().flat_map(|v| (*v as f32).to_le_bytes()).collect()].concat();
    // The last number says that all three edges are seen.
    let faces = [(faces.len() as u16).to_le_bytes().to_vec(), faces.iter().flat_map(|f| [f[0], f[1], f[2], 7]).flat_map(u16::to_le_bytes).collect()].concat();
    let mesh = chunk(0x4100, [chunk(0x4110, points), chunk(0x4120, faces)].concat());
    let object = chunk(0x4000, [b"Body\0".to_vec(), mesh].concat());
    chunk(0x4d4d, [chunk(0x0002, 3u32.to_le_bytes().to_vec()), chunk(0x3d3d, object)].concat())
}
