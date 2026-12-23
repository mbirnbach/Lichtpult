//! Writes light types as GDTF files, so that a stage plan has its lights with
//! it. The reader in `gdtf` gets the same channels back from them.

use lichtwerk_core::{extra::{LAMP_OFF, LAMP_ON}, *};
use std::{collections::BTreeMap, fmt::Write as _, io::Write as _};
use uuid::Uuid;

/// Text in an XML file.
pub(super) fn esc(s: &str) -> String {
    s.chars().filter(|c| *c >= ' ').fold(String::new(), |mut out, c| {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            c => out.push(c),
        }
        out
    })
}

/// A name as GDTF files allow it.
pub(super) fn clean(s: &str) -> String {
    let s: String = s.chars().map(|c| if c.is_alphanumeric() || !c.is_ascii() || " #%'()*+-_/".contains(c) { c } else { ' ' }).collect();
    let s = s.split_whitespace().collect::<Vec<_>>().join(" ");
    if s.is_empty() { "-".into() } else { s }
}

/// What the modes of a light type are called in the file.
pub(super) fn mode_names(p: &Profile) -> Vec<String> {
    let mut out: Vec<String> = vec![];
    for (i, m) in p.modes.iter().enumerate() {
        let name = clean(&m.name.clone().unwrap_or_else(|| p.mode_label(i)));
        let mut free = name.clone();
        let mut n = 2;
        while out.contains(&free) {
            free = format!("{name} ({n})");
            n += 1;
        }
        out.push(free);
    }
    out
}

/// How often a type is there: strips of another length are other types.
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord)]
pub(super) struct Kind {
    pub profile: Uuid,
    pub pixels: u16,
    pub columns: u16,
}

pub(super) fn zip(files: &[(String, Vec<u8>)]) -> Result<Vec<u8>, String> {
    let mut z = zip::ZipWriter::new(std::io::Cursor::new(vec![]));
    for (name, data) in files {
        z.start_file(name.as_str(), zip::write::SimpleFileOptions::default()).map_err(|e| e.to_string())?;
        z.write_all(data).map_err(|e| e.to_string())?;
    }
    Ok(z.finish().map_err(|e| e.to_string())?.into_inner())
}

/// `pan_back` if more DMX turns these heads clockwise seen from above.
pub(super) fn write(p: &Profile, kind: &Kind, pan_back: bool) -> Result<Vec<u8>, String> {
    zip(&[("description.xml".into(), xml(p, kind, pan_back).into_bytes())])
}

#[derive(Default)]
struct Out {
    /// Name to the name for people, the feature and the unit.
    attributes: BTreeMap<String, (String, &'static str, &'static str)>,
    /// What is in each wheel, in order.
    wheels: BTreeMap<String, Vec<String>>,
    /// Trees of parts, and where they begin.
    shapes: String,
    modes: String,
}

/// A stretch of a channel.
#[derive(Clone)]
struct Run {
    from: u8,
    to: u8,
    attribute: String,
    /// The name of a choice, and its slot on a wheel or 0.
    set: Option<(String, usize)>,
    physical: Option<(f64, f64)>,
}

fn xml(p: &Profile, kind: &Kind, pan_back: bool) -> String {
    let mut o = Out::default();
    for (i, (m, name)) in p.modes.iter().zip(mode_names(p)).enumerate() {
        // What a channel does during a built-in program is left out.
        let m = &Mode { channels: m.channels.iter().filter(|c| c.when.is_none()).cloned().collect(), ..m.clone() };
        if !p.per_pixel || m.footprint as u32 * kind.pixels.max(1) as u32 <= 512 {
            o.mode(p, m, &name, i + 1, kind, pan_back);
        }
    }
    let count = if p.per_pixel { format!(" {} LEDs", kind.pixels.max(1)) } else { String::new() };
    let name = format!("{}{count}", clean(&p.name));
    let id = if p.per_pixel { Uuid::new_v5(&p.id, format!("{}/{}", kind.pixels, kind.columns).as_bytes()) } else { p.id };
    let mut x = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"no\"?>\n<GDTF DataVersion=\"1.2\">\n<FixtureType Name=\"{0}\" ShortName=\"{0}\" LongName=\"{0}\" Manufacturer=\"{1}\" Description=\"{2}\" FixtureTypeID=\"{3}\" Thumbnail=\"\" RefFT=\"\" CanHaveChildren=\"No\">\n",
        esc(&name), esc(&clean(&p.manufacturer)), esc(p.comments.as_deref().unwrap_or("")), id.to_string().to_uppercase());
    x += "<AttributeDefinitions><ActivationGroups/><FeatureGroups>";
    let mut groups: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    for (group, feature) in o.attributes.values().filter_map(|a| a.1.split_once('.')) {
        let g = groups.entry(group).or_default();
        if !g.contains(&feature) {
            g.push(feature);
        }
    }
    for (g, list) in groups {
        let list: String = list.iter().map(|f| format!("<Feature Name=\"{f}\"/>")).collect();
        let _ = write!(x, "<FeatureGroup Name=\"{g}\" Pretty=\"{g}\">{list}</FeatureGroup>");
    }
    x += "</FeatureGroups><Attributes>\n";
    for (a, (pretty, feature, unit)) in &o.attributes {
        let _ = writeln!(x, "<Attribute Name=\"{}\" Pretty=\"{}\" Feature=\"{feature}\" PhysicalUnit=\"{unit}\"/>", esc(a), esc(pretty));
    }
    x += "</Attributes></AttributeDefinitions>\n<Wheels>\n";
    for (w, slots) in &o.wheels {
        let _ = write!(x, "<Wheel Name=\"{w}\">");
        // Without anything but an open slot nobody could tell what kind of wheel it is.
        let mut slots = slots.clone();
        let filler = if w.starts_with("Color") { "#ff0000" } else { "Gobo" };
        if !slots.iter().any(|s| !matches!(s.as_str(), "" | "#ffffff")) {
            if slots.is_empty() {
                slots.push(String::new());
            }
            slots.push(filler.into());
        }
        for (i, s) in slots.iter().enumerate() {
            let (name, color) = match s.as_str() {
                "" | "#ffffff" => ("Open".to_string(), "#ffffff"),
                c if c.starts_with('#') => (c.into(), c.split('/').next().unwrap_or(c)),
                // The reader puts the number of the slot in front.
                g => (g.strip_prefix(&format!("{} ", i + 1)).unwrap_or(g).to_string(), "#ffffff"),
            };
            let _ = write!(x, "<Slot Name=\"{}\" Color=\"{}\" MediaFileName=\"\"/>", esc(&clean(&name)), cie(color));
        }
        x += "</Wheel>\n";
    }
    x += "</Wheels>\n<PhysicalDescriptions/>\n<Models>";
    for (name, l, w, h, shape) in [("Body", 0.3, 0.2, 0.1, "Cube"), ("Base", 0.3, 0.25, 0.1, "Base"), ("Yoke", 0.3, 0.12, 0.3, "Yoke"), ("Head", 0.22, 0.22, 0.3, "Head"), ("Lens", 0.05, 0.05, 0.01, "Cylinder")] {
        let _ = write!(x, "<Model Name=\"{name}\" Length=\"{l}\" Width=\"{w}\" Height=\"{h}\" PrimitiveType=\"{shape}\"/>");
    }
    let _ = write!(x, "</Models>\n<Geometries>\n{}</Geometries>\n<DMXModes>\n{}</DMXModes>\n<Revisions/>\n<FTPresets/>\n<Protocols/>\n</FixtureType>\n</GDTF>\n", o.shapes, o.modes);
    x
}

/// "#rrggbb" as x, y and brightness in percent.
fn cie(hex: &str) -> String {
    let part = |i: usize| {
        let v = hex.get(i..i + 2).and_then(|h| u8::from_str_radix(h, 16).ok()).unwrap_or(255) as f64 / 255.0;
        if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
    };
    let [r, g, b] = [part(1), part(3), part(5)];
    let (x, y, z) = (0.4124 * r + 0.3576 * g + 0.1805 * b, 0.2126 * r + 0.7152 * g + 0.0722 * b, 0.0193 * r + 0.1192 * g + 0.9505 * b);
    let sum = x + y + z;
    if sum <= 0.0 { "0.312700,0.329000,0.000000".into() } else { format!("{:.6},{:.6},{:.6}", x / sum, y / sum, y * 100.0) }
}

fn place(x: f64, y: f64, z: f64) -> String {
    format!("{{1,0,0,{x:.4}}}{{0,1,0,{y:.4}}}{{0,0,1,{z:.4}}}{{0,0,0,1}}")
}

/// Beams that share channels, with the smaller sets inside.
struct Part {
    name: String,
    beams: Vec<u16>,
    inside: Vec<Part>,
}

impl Part {
    /// False if it overlaps a set without being in it.
    fn put(&mut self, set: &[u16], name: &str) -> bool {
        let within = |a: &[u16], b: &[u16]| a.iter().all(|x| b.contains(x));
        if let Some(p) = self.inside.iter_mut().find(|p| within(set, &p.beams)) {
            return p.put(set, name);
        }
        if self.inside.iter().any(|p| p.beams.iter().any(|b| set.contains(b))) {
            return false;
        }
        self.inside.push(Part { name: name.into(), beams: set.to_vec(), inside: vec![] });
        true
    }

    /// The beams as they come in the file.
    fn order(&self) -> Vec<u16> {
        let mut list: Vec<(u16, Vec<u16>)> = self.inside.iter().map(|p| (p.beams[0], p.order())).collect();
        list.extend(self.beams.iter().filter(|b| !self.inside.iter().any(|p| p.beams.contains(b))).map(|b| (*b, vec![*b])));
        list.sort_by_key(|l| l.0);
        list.into_iter().flat_map(|l| l.1).collect()
    }

    fn write(&self, at: &dyn Fn(u16) -> (f64, f64), mode: usize, around: &[(String, String)], out: &mut String) {
        let mut list: Vec<(u16, Option<&Part>)> = self.inside.iter().map(|p| (p.beams[0], Some(p))).collect();
        list.extend(self.beams.iter().filter(|b| !self.inside.iter().any(|p| p.beams.contains(b))).map(|b| (*b, None)));
        list.sort_by_key(|l| l.0);
        let lens = |b: u16, name: &str, out: &mut String| {
            let (x, y) = at(b);
            let _ = write!(out, "<Beam Name=\"{name}\" Model=\"Lens\" Position=\"{}\"/>", place(x, y, 0.0));
        };
        for (b, p) in list {
            match p {
                None => lens(b, &format!("Beam {mode}-{}", b + 1), out),
                Some(p) => {
                    let mut own = String::new();
                    if p.beams.len() == 1 && p.inside.is_empty() {
                        lens(b, &p.name, &mut own);
                    } else {
                        let _ = write!(own, "<Geometry Name=\"{}\" Position=\"{}\">", p.name, place(0.0, 0.0, 0.0));
                        p.write(at, mode, around, &mut own);
                        own.push_str("</Geometry>");
                    }
                    for (_, name) in around.iter().filter(|a| a.0 == p.name) {
                        own = format!("<Geometry Name=\"{name}\" Position=\"{}\">{own}</Geometry>", place(0.0, 0.0, 0.0));
                    }
                    out.push_str(&own);
                }
            }
        }
    }
}

/// Where the beams are, in metres: in rings, in rows, or in a row.
fn spot(p: &Profile, columns: u16, count: u16, beam: u16) -> (f64, f64) {
    if !p.rings.is_empty() && p.rings.iter().map(|r| *r as u32).sum::<u32>() == count as u32 {
        let mut first = 0;
        for (i, n) in p.rings.iter().enumerate() {
            if beam < first + n {
                let radius = if i == 0 && *n == 1 { 0.0 } else { 0.06 * (i as f64 + 0.5) };
                let turn = std::f64::consts::TAU * (beam - first) as f64 / *n as f64;
                return (radius * turn.sin(), radius * turn.cos());
            }
            first += n;
        }
    }
    let wide = if columns > 0 { columns } else { count }.max(1);
    let step = (1.0 / wide as f64).clamp(0.02, 0.12);
    let rows = count.div_ceil(wide);
    ((beam % wide) as f64 * step - (wide - 1) as f64 / 2.0 * step, (rows - 1) as f64 / 2.0 * step - (beam / wide) as f64 * step)
}

impl Out {
    fn mode(&mut self, p: &Profile, m: &Mode, name: &str, number: usize, kind: &Kind, pan_back: bool) {
        let has = |f: Function| m.channels.iter().any(|c| c.function == f);
        let (pan, tilt) = (has(Function::Pan) || has(Function::InfinitePan), has(Function::Tilt) || has(Function::InfiniteTilt));
        let count = m.channels.iter().flat_map(|c| &c.beams).max().map_or(1, |b| b.saturating_add(1)).min(512);
        let body = format!("Body {number}");
        let (yoke, head) = (format!("Yoke {number}"), format!("Head {number}"));
        let main = if p.per_pixel { format!("LED {number}") } else if tilt { head.clone() } else if pan { yoke.clone() } else { body.clone() };

        // One part for each set of beams with channels of its own.
        let mut all = Part { name: main.clone(), beams: (0..count).collect(), inside: vec![] };
        let mut sets: Vec<Vec<u16>> = m.channels.iter().map(|c| {
            let mut b = c.beams.clone();
            b.sort_unstable();
            b.dedup();
            b
        }).filter(|b| !b.is_empty() && b.len() < count as usize).collect();
        sets.sort_by(|a, b| b.len().cmp(&a.len()).then(a.cmp(b)));
        sets.dedup();
        let mut names: BTreeMap<Vec<u16>, String> = BTreeMap::new();
        for s in sets {
            let name = if let [b] = s[..] { format!("Beam {number}-{}", b + 1) } else { format!("Part {number}-{}", names.len() + 1) };
            if all.put(&s, &name) {
                names.insert(s, name);
            }
        }

        // What each address does. Several jobs can share one, as turning a gobo and setting its angle.
        let mut at: BTreeMap<u16, Vec<&Channel>> = BTreeMap::new();
        m.channels.iter().filter(|c| c.offset < m.footprint).for_each(|c| at.entry(c.offset).or_default().push(c));
        let fines = [(Function::Dimmer, Function::DimmerFine), (Function::Pan, Function::PanFine), (Function::Tilt, Function::TiltFine),
            (Function::Zoom, Function::ZoomFine), (Function::Focus, Function::FocusFine), (Function::Iris, Function::IrisFine)];
        let is_fine = |f: &Function| fines.iter().any(|p| p.1 == *f);
        let mut fine_used = vec![];
        let mut channels = String::new();
        let mut taken: Vec<String> = vec![];
        let mut spare = String::new();
        // Parts that others go around, and the names of those.
        let mut around: Vec<(String, String)> = vec![];
        let coarse: Vec<(&u16, &Vec<&Channel>)> = at.iter().filter(|(_, l)| !is_fine(&l[0].function)).collect();
        for (offset, list) in coarse {
            let c = list[0];
            let fine = fines.iter().find(|p| p.0 == c.function)
                .and_then(|p| at.iter().find(|(o, l)| !fine_used.contains(*o) && l[0].function == p.1 && l[0].beams == c.beams)).map(|(o, _)| *o);
            fine_used.extend(fine);
            let runs = self.runs(p, list, pan_back);
            let attribute = runs.iter().find(|r| r.attribute != "NoFeature").map_or("NoFeature".into(), |r| r.attribute.clone());
            let mut beams = c.beams.clone();
            beams.sort_unstable();
            beams.dedup();
            let mut part = match &c.function {
                Function::Pan | Function::InfinitePan if !names.contains_key(&beams) => yoke.clone(),
                _ => names.get(&beams).cloned().unwrap_or(main.clone()),
            };
            if taken.contains(&format!("{part}_{attribute}")) {
                // A second channel for the same thing needs a part of its own.
                let own = format!("Extra {number}-{}", offset + 1);
                if names.contains_key(&beams) {
                    around.push((part, own.clone()));
                } else {
                    let _ = write!(spare, "<Geometry Name=\"{own}\" Position=\"{}\"/>", place(0.0, 0.0, 0.0));
                }
                part = own;
            }
            taken.push(format!("{part}_{attribute}"));
            channels += &channel(*offset, fine, &part, &attribute, &runs, rest(c));
        }
        for (o, _) in at.iter().filter(|(o, l)| is_fine(&l[0].function) && !fine_used.contains(*o)) {
            // Fine without its coarse half: nothing to move.
            let part = format!("Extra {number}-{}", o + 1);
            let _ = write!(spare, "<Geometry Name=\"{part}\" Position=\"{}\"/>", place(0.0, 0.0, 0.0));
            self.attributes.entry("NoFeature".into()).or_insert(about("NoFeature"));
            channels += &channel(*o, None, &part, "NoFeature", &[Run { from: 0, to: 255, attribute: "NoFeature".into(), set: None, physical: None }], 0);
        }

        let mut lamps = String::new();
        // Programs number beams by where they are. Beams that act together
        // stand together, so that their numbers stay.
        let part_of = |b: u16| -> Vec<usize> { m.channels.iter().enumerate().filter(|(_, c)| c.beams.contains(&b)).map(|c| c.0).collect() };
        let mut groups: Vec<Vec<usize>> = vec![];
        let mut order: Vec<(usize, u16)> = (0..count).map(|b| {
            let own = part_of(b);
            let n = groups.iter().position(|g| *g == own).unwrap_or_else(|| {
                groups.push(own);
                groups.len() - 1
            });
            (n, b)
        }).collect();
        order.sort_unstable();
        let place_of: BTreeMap<u16, u16> = order.iter().enumerate().map(|(i, o)| (o.1, i as u16)).collect();
        let single = groups.len() == count as usize;
        // Rings read in the order they are written.
        let as_drawn = single && if p.rings.is_empty() { p.columns == 0 || count % p.columns == 0 } else { all.order().windows(2).all(|w| w[0] < w[1]) };
        let shape = if as_drawn { p.clone() } else { Profile { rings: vec![], columns: 0, ..p.clone() } };
        all.write(&|b| spot(&shape, shape.columns, count, place_of[&b]), number, &around, &mut lamps);
        lamps += &spare;
        let here = place(0.0, 0.0, 0.0);
        let o = &mut self.shapes;
        if p.per_pixel {
            let n = kind.pixels.max(1);
            let _ = writeln!(o, "<Geometry Name=\"{main}\" Position=\"{here}\">{lamps}</Geometry>");
            let _ = write!(o, "<Geometry Name=\"{body}\" Model=\"Body\" Position=\"{here}\">");
            for i in 0..n {
                let (x, y) = spot(&Profile { rings: vec![], ..p.clone() }, kind.columns, n, i);
                let _ = write!(o, "<GeometryReference Name=\"LED {number}-{}\" Geometry=\"{main}\" Model=\"Lens\" Position=\"{}\"><Break DMXBreak=\"1\" DMXOffset=\"{}\"/></GeometryReference>", i + 1, place(x, y, -0.05), i as u32 * m.footprint as u32 + 1);
            }
            o.push_str("</Geometry>\n");
        } else {
            let mut inner = lamps;
            if tilt {
                inner = format!("<Axis Name=\"{head}\" Model=\"Head\" Position=\"{}\">{inner}</Axis>", place(0.0, 0.0, -0.25));
            }
            if pan {
                inner = format!("<Axis Name=\"{yoke}\" Model=\"Yoke\" Position=\"{}\">{inner}</Axis>", place(0.0, 0.0, -0.1));
            }
            let model = if pan || tilt { "Base" } else { "Body" };
            let _ = writeln!(o, "<Geometry Name=\"{body}\" Model=\"{model}\" Position=\"{here}\">{inner}</Geometry>");
        }
        // Channels that do nothing we know of still belong to the light.
        let covered = |a: u16| at.contains_key(&a);
        if let Some(last) = m.footprint.checked_sub(1).filter(|a| !covered(*a)) {
            self.attributes.entry("NoFeature".into()).or_insert(about("NoFeature"));
            channels += &channel(last, None, &main, "NoFeature", &[Run { from: 0, to: 255, attribute: "NoFeature".into(), set: None, physical: None }], 0);
        }
        let _ = writeln!(self.modes, "<DMXMode Name=\"{}\" Description=\"\" Geometry=\"{body}\"><DMXChannels>\n{channels}</DMXChannels><Relations/><FTMacros/></DMXMode>", esc(name));
    }

    /// What happens over the whole of a channel, from 0 to 255.
    fn runs(&mut self, p: &Profile, list: &[&Channel], pan_back: bool) -> Vec<Run> {
        let mut found: Vec<Run> = vec![];
        for c in list {
            let slider = matches!(c.function, Function::Dimmer | Function::Color(_) | Function::ColorTemperature | Function::GreenSaturation | Function::XfadeToColor
                | Function::Pan | Function::Tilt | Function::Zoom | Function::Focus | Function::Iris | Function::Fog);
            let whole = DmxRange { from: 0, to: 255, state: None, physical: None };
            let ranges: Vec<&DmxRange> = if c.ranges.is_empty() { vec![&whole] } else if slider { c.ranges.iter().take(1).collect() } else { c.ranges.iter().collect() };
            for (i, r) in ranges.iter().enumerate() {
                let Some((attribute, set, physical)) = self.meaning(p, &c.function, r, i == 0 && c.ranges.len() > 1, pan_back) else { continue };
                let physical = if r.from <= r.to { physical } else { physical.map(|(a, b)| (b, a)) };
                found.push(Run { from: r.from.min(r.to), to: r.from.max(r.to), attribute, set, physical });
            }
        }
        // The first to claim a value has it.
        let mut out: Vec<Run> = vec![];
        let owner = |v: u8| found.iter().position(|r| (r.from..=r.to).contains(&v));
        let mut from = 0u16;
        while from < 256 {
            let who = owner(from as u8);
            let mut to = from;
            while to < 255 && owner(to as u8 + 1) == who {
                to += 1;
            }
            out.push(match who {
                None => Run { from: from as u8, to: to as u8, attribute: "NoFeature".into(), set: None, physical: None },
                Some(i) => {
                    let r = &found[i];
                    let share = |v: u16| if r.to > r.from { (v as f64 - r.from as f64) / (r.to - r.from) as f64 } else { 0.0 };
                    let physical = r.physical.map(|(a, b)| if r.from == r.to { (a, b) } else { (a + (b - a) * share(from), a + (b - a) * share(to)) });
                    Run { from: from as u8, to: to as u8, physical, ..r.clone() }
                }
            });
            from = to + 1;
        }
        for r in &out {
            self.attributes.entry(r.attribute.clone()).or_insert_with(|| about(&r.attribute));
        }
        out
    }

    /// The attribute for a range, the choice it stands for, and its physical span.
    #[allow(clippy::type_complexity)]
    fn meaning(&mut self, p: &Profile, f: &Function, r: &DmxRange, rests: bool, pan_back: bool) -> Option<(String, Option<(String, usize)>, Option<(f64, f64)>)> {
        let half = |range: f64, whole: f64, back: bool| {
            let h = if range > 0.0 { range } else { whole } / 2.0;
            Some(if back { (h, -h) } else { (-h, h) })
        };
        let full = Some((0.0, 1.0));
        let plain = |a: &str, physical| Some((a.to_string(), None, physical));
        let state = r.state.as_deref();
        // Turns a second to degrees a second.
        let turning = |a: String, s: &str| {
            if s == "stopped" {
                return Some((a, Some(("Stop".to_string(), 0)), Some((0.0, 0.0))));
            }
            let sign = if s.ends_with("CCW") { -360.0 } else { 360.0 };
            let name = if sign < 0.0 { "CCW" } else { "CW" };
            Some((a, Some((name.to_string(), 0)), r.physical.map(|(x, y)| (x * sign, y * sign))))
        };
        match f {
            Function::Dimmer => plain("Dimmer", full),
            Function::Color(c) => {
                let a = match c.as_str() {
                    "Red" => "ColorAdd_R", "Green" => "ColorAdd_G", "Blue" => "ColorAdd_B", "White" => "ColorAdd_W",
                    "WarmWhite" => "ColorAdd_WW", "CoolWhite" => "ColorAdd_CW", "Amber" => "ColorAdd_RY", "Lime" => "ColorAdd_GY",
                    "Ultraviolet" => "ColorAdd_UV", "Cyan" => "ColorSub_C", "Magenta" => "ColorSub_M", "Yellow" => "ColorSub_Y",
                    _ => "ColorAdd_BM",
                };
                plain(a, full)
            }
            Function::ColorTemperature => plain("CTC", r.physical),
            Function::GreenSaturation => Some((self.own("Green"), None, full)),
            Function::XfadeToColor => Some((self.own("Crossfade to color"), None, full)),
            Function::Pan => plain("Pan", half(p.pan_range, 540.0, pan_back)),
            Function::Tilt => plain("Tilt", half(p.tilt_range, 270.0, false)),
            Function::InfinitePan => plain("PanRotate", None),
            Function::InfiniteTilt => plain("TiltRotate", None),
            Function::Zoom => plain("Zoom", r.physical),
            Function::Focus => plain("Focus1", full),
            Function::Iris => plain("Iris", full),
            Function::Frost => {
                let hertz = r.physical.or((r.from > r.to).then_some((1.0, 10.0)));
                match state {
                    Some("pulseIncreasing") => plain("Frost1PulseOpen", hertz),
                    Some("pulseDecreasing") => plain("Frost1PulseClose", hertz),
                    Some("off") => plain("Frost1", Some((0.0, 0.0))),
                    Some("on") => plain("Frost1", Some((1.0, 1.0))),
                    _ => plain("Frost1", full),
                }
            }
            Function::Fog => plain("Fog1", full),
            // As fast as DMX says, or as fast as set here.
            Function::MoveSpeed => match state {
                Some("tracking") => None,
                _ => plain("PositionMSpeed", Some((1.0, 0.0))),
            },
            Function::Shutter => {
                let open = |name: &str, v: f64| Some(("Shutter1".to_string(), Some((name.to_string(), 0)), Some((v, v))));
                let hertz = r.physical.or((r.from > r.to).then_some((1.0, 20.0)));
                match state {
                    Some("open") => open("Open", 1.0),
                    Some("closed") => open("Closed", 0.0),
                    Some("strobe" | "syncStrobe") => plain("Shutter1Strobe", hertz),
                    Some("randomPulseOpening") => plain("Shutter1StrobeRandomPulseOpen", hertz),
                    Some("randomPulseClosing") => plain("Shutter1StrobeRandomPulseClose", hertz),
                    Some("randomPulseAlternating") => plain("Shutter1StrobeRandomPulse", hertz),
                    Some("randomStrobe" | "randomSyncStrobe") => plain("Shutter1StrobeRandom", hertz),
                    Some("pulseOpening") => plain("Shutter1StrobePulseOpen", hertz),
                    Some("pulseClosing") => plain("Shutter1StrobePulseClose", hertz),
                    Some("pulseAlternating") => plain("Shutter1StrobePulse", hertz),
                    // The standard has no word for these. Their name says it.
                    Some(s) => {
                        let name = match s {
                            "lightningStrobe" => "Lightning",
                            "burstPulse" => "Burst",
                            "randomBurstPulse" => "Random burst",
                            s => s,
                        };
                        Some(("Shutter1StrobeEffect".into(), Some((name.into(), 0)), hertz))
                    }
                    None => None,
                }
            }
            Function::ColorWheel(n) | Function::Gobo(n) => {
                let a = if matches!(f, Function::Gobo(_)) { format!("Gobo{}", n + 1) } else { format!("Color{}", n + 1) };
                match state.unwrap_or("") {
                    s if s.starts_with("rainbow") || s.starts_with("cycle") => turning(format!("{a}WheelSpin"), s),
                    s => {
                        let (shaken, s) = s.strip_prefix("shake:").map_or((false, s), |s| (true, s));
                        let slots = self.wheels.entry(a.clone()).or_default();
                        let slot = slots.iter().position(|x| x == s).unwrap_or_else(|| {
                            slots.push(s.into());
                            slots.len() - 1
                        });
                        let name = if s.is_empty() || s == "#ffffff" { "Open".to_string() } else { s.to_string() };
                        if shaken { Some((format!("{a}SelectShake"), Some((name, slot + 1)), r.physical)) } else { Some((a, Some((name, slot + 1)), None)) }
                    }
                }
            }
            Function::GoboRotation(n) => {
                self.wheels.entry(format!("Gobo{}", n + 1)).or_default();
                turning(format!("Gobo{}PosRotate", n + 1), state?)
            }
            Function::PrismRotation(n) => turning(format!("Prism{}PosRotate", n + 1), state?),
            Function::GoboAngle(n) => {
                self.wheels.entry(format!("Gobo{}", n + 1)).or_default();
                plain(&format!("Gobo{}Pos", n + 1), r.physical.or(Some((0.0, 360.0))))
            }
            Function::PrismAngle(n) => plain(&format!("Prism{}Pos", n + 1), r.physical.or(Some((0.0, 360.0)))),
            Function::GoboShake(n) => state.filter(|s| *s == "shaking").and_then(|_| plain(&format!("Gobo{}PosShake", n + 1), r.physical)),
            Function::Prism(n) => Some((format!("Prism{}", n + 1), Some((state.unwrap_or("Open").to_string(), 0)), None)),
            Function::Extra(name) => {
                let a = self.own(name);
                match state {
                    Some(s) => Some((a, Some((s.into(), 0)), r.physical)),
                    None if rests => None,
                    None => Some((a, None, r.physical.or(full))),
                }
            }
            Function::Command => state.map(|s| {
                let name = match s {
                    LAMP_ON => "Lamp on",
                    LAMP_OFF => "Lamp off",
                    s => s,
                };
                ("Control1".into(), Some((name.to_string(), 0)), None)
            }),
            Function::Unsupported(name) => match state {
                _ if name == "Fixed" => None,
                Some(s) => Some((self.own(name), Some((s.into(), 0)), None)),
                None => Some((self.own(name), None, full)),
            },
            Function::DimmerFine | Function::PanFine | Function::TiltFine | Function::ZoomFine | Function::FocusFine | Function::IrisFine => None,
        }
    }

    /// An attribute the standard has no name for.
    fn own(&mut self, name: &str) -> String {
        let a = format!("Own_{}", clean(name).replace(' ', "_"));
        self.attributes.entry(a.clone()).or_insert((name.into(), "Control.Control", "None"));
        a
    }
}

/// The value a channel has when nobody uses it.
fn rest(c: &Channel) -> u8 {
    let middle = |r: &DmxRange| ((r.from as u16 + r.to as u16) / 2) as u8;
    match (&c.function, &c.ranges[..]) {
        (Function::Pan | Function::Tilt, _) => 128,
        (_, []) => 0,
        (Function::Iris, [r, ..]) => r.to,
        (Function::Unsupported(_) | Function::Extra(_) | Function::Command, [r, _, ..]) => middle(r),
        (_, [r, ..]) => r.from,
    }
}

fn about(a: &str) -> (String, &'static str, &'static str) {
    let has = |s: &str| a.contains(s);
    let feature = if a == "Dimmer" { "Dimmer.Dimmer" }
        else if a.starts_with("Pan") || a.starts_with("Tilt") { "Position.PanTilt" }
        else if a.starts_with("ColorAdd") || a.starts_with("ColorSub") { "Color.RGB" }
        else if a.starts_with("Color") || a == "CTC" { "Color.Color" }
        else if a.starts_with("Gobo") { "Gobo.Gobo" }
        else if a == "Zoom" || a.starts_with("Focus") { "Focus.Focus" }
        else if ["Iris", "Frost", "Shutter", "Prism"].iter().any(|s| a.starts_with(s)) { "Beam.Beam" }
        else { "Control.Control" };
    let unit = if has("Rotate") || has("WheelSpin") { "AngularSpeed" }
        else if a == "Pan" || a == "Tilt" || a == "Zoom" || a.ends_with("Pos") { "Angle" }
        else if has("Strobe") || has("Shake") { "Frequency" }
        else if a == "CTC" { "Temperature" }
        else if has("ColorAdd") || has("ColorSub") { "ColorComponent" }
        else { "None" };
    (a.into(), feature, unit)
}

fn channel(offset: u16, fine: Option<u16>, part: &str, attribute: &str, runs: &[Run], rest: u8) -> String {
    let value = |v: u8| if fine.is_some() { format!("{}/2", (v as u32) << 8) } else { format!("{v}/1") };
    let physical = |r: Option<(f64, f64)>| r.map_or(String::new(), |(a, b)| format!(" PhysicalFrom=\"{a:.6}\" PhysicalTo=\"{b:.6}\""));
    // Choices next to each other make one function.
    let mut functions: Vec<Vec<&Run>> = vec![];
    for r in runs {
        match functions.last_mut().filter(|f| r.set.is_some() && f[0].set.is_some() && f[0].attribute == r.attribute && !r.attribute.ends_with("WheelSpin")) {
            Some(f) => f.push(r),
            None => functions.push(vec![r]),
        }
    }
    let mut body = String::new();
    let mut initial = 1;
    let mut count: BTreeMap<&str, usize> = BTreeMap::new();
    let mut first = format!("{attribute} 1");
    for f in &functions {
        let a = f[0].attribute.as_str();
        let n = count.entry(a).or_default();
        *n += 1;
        let holds = (f[0].from..=f[f.len() - 1].to).contains(&rest);
        if holds && initial == 1 {
            first = format!("{a} {n}");
            initial = 2;
        }
        let whole = if f.len() == 1 { f[0].physical } else if a == "Shutter1" { Some((0.0, 1.0)) } else { None };
        let wheel = if a.starts_with("Gobo") || a.starts_with("Color") && !a.contains('_') {
            let digits = a.find(|c: char| c.is_ascii_digit()).map_or(a.len(), |i| i + a[i..].find(|c: char| !c.is_ascii_digit()).unwrap_or(a.len() - i));
            format!(" Wheel=\"{}\"", &a[..digits])
        } else {
            String::new()
        };
        let _ = write!(body, "<ChannelFunction Name=\"{0} {n}\" Attribute=\"{0}\" OriginalAttribute=\"\" DMXFrom=\"{1}\" Default=\"{2}\"{3} RealFade=\"0\" RealAcceleration=\"0\"{wheel}>",
            esc(a), value(f[0].from), value(if holds { rest } else { f[0].from }), physical(whole));
        if let ("PositionMSpeed", Some((a, b))) = (a, whole) {
            let set = |name: &str, at: u8| format!("<ChannelSet Name=\"{name}\" DMXFrom=\"{}\"/>", value(at));
            body += &if a > b { set("Tracking", f[0].from) + &set("Slower", f[0].from + 1) } else { set("Slower", f[0].from) + &set("Tracking", f[0].to) };
        }
        for r in f {
            if let Some((name, slot)) = &r.set {
                let slot = if *slot > 0 { format!(" WheelSlotIndex=\"{slot}\"") } else { String::new() };
                let _ = write!(body, "<ChannelSet Name=\"{}\" DMXFrom=\"{}\"{}{slot}/>", esc(&clean(name)), value(r.from), physical(r.physical));
            }
        }
        body += "</ChannelFunction>";
    }
    let offsets = fine.map_or(format!("{}", offset + 1), |f| format!("{},{}", offset + 1, f + 1));
    let snap = if matches!(attribute, "Dimmer" | "Pan" | "Tilt" | "Zoom" | "Focus1" | "Iris") || attribute.starts_with("ColorAdd") || attribute.starts_with("ColorSub") { "No" } else { "Yes" };
    let master = if attribute == "Dimmer" { "Grand" } else { "None" };
    format!("<DMXChannel DMXBreak=\"1\" Offset=\"{offsets}\" InitialFunction=\"{0}_{1}.{1}.{2}\" Highlight=\"None\" Geometry=\"{0}\"><LogicalChannel Attribute=\"{1}\" Snap=\"{snap}\" Master=\"{master}\" MibFade=\"0\" DMXChangeTimeLimit=\"0\">{body}</LogicalChannel></DMXChannel>\n",
        part, esc(attribute), esc(&first))
}
