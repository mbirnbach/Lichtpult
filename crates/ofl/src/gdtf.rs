//! Reads GDTF files (gdtf.eu, DIN SPEC 15800).
//!
//! A GDTF file describes the parts of a light and which channel moves which
//! part. We put its channels into the terms of the Open Fixture Library, so
//! that one reader decides what a channel does.

use super::{Pixels, Reader, Slot, EDITION, LARGEST};
use lichtwerk_core::{Function, Profile};
use roxmltree::{Document, Node};
use serde_json::{json, Value as Json};
use std::{collections::{BTreeMap, BTreeSet}, io::Read};
use uuid::Uuid;

/// A light type, and what else a stage plan needs to know about it.
pub(super) struct Light {
    pub profile: Profile,
    /// Name of each mode, and the first channel of each part with an address
    /// of its own, by the number of its break.
    pub starts: Vec<(String, Vec<(i64, u16)>)>,
    /// More DMX turns it against the direction the file counts in.
    pub pan_back: bool,
    pub tilt_back: bool,
    /// Stays the same when the maker, or a program, writes the file anew.
    pub type_id: Option<Uuid>,
}

pub(super) fn read(bytes: &[u8]) -> Result<Light, String> {
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(bytes)).map_err(|e| format!("cannot open the GDTF file: {e}"))?;
    let mut text = String::new();
    zip.by_name("description.xml").map_err(|_| "there is no light in this GDTF file")?
        .take(4 * LARGEST).read_to_string(&mut text).map_err(|e| format!("cannot read the GDTF file: {e}"))?;
    import(&text)
}

fn import(text: &str) -> Result<Light, String> {
    let doc = Document::parse(text.trim_start_matches('\u{feff}')).map_err(|e| format!("not a GDTF file: {e}"))?;
    let light = doc.descendants().find(|n| n.has_tag_name("FixtureType")).ok_or("not a GDTF file")?;
    let word = |k: &str| light.attribute(k).map(str::trim).filter(|s| !s.is_empty());
    let name = word("Name").or(word("LongName")).ok_or("the light type has no name")?;
    let file = File::new(light);
    let mut left_out = vec![];
    let mut parts = vec![];
    for m in all(light, "DMXMode") {
        let name = m.attribute("Name").unwrap_or("?");
        match file.mode(m) {
            Ok(p) => parts.push((name, p)),
            Err(e) => left_out.push(format!("Mode \"{name}\" is left out: {e}.")),
        }
    }
    if parts.is_empty() {
        return Err(left_out.into_iter().next().unwrap_or("the light type has no modes".into()));
    }
    let (mut modes, mut resting) = (vec![], vec![]);
    let (mut pan, mut tilt, mut split) = (None, None, false);
    for (name, p) in &parts {
        let none = Default::default();
        let mut r = Reader { j: &p.wheels, steady: &none, pixels: Pixels::default(), resting: std::mem::take(&mut resting), pan, tilt };
        let slots: Vec<Option<Slot>> = p.slots.iter().map(|s| s.as_ref().map(|(i, fine, beams)| {
            Slot { name: p.channels[*i].0.clone(), j: &p.channels[*i].1, fine: *fine, beams: beams.clone() }
        })).collect();
        modes.push(r.build(Some(name.to_string()), &[], &slots, &[], (10.0, 60.0)));
        (resting, pan, tilt) = (r.resting, r.pan, r.tilt);
        split |= p.starts.len() > 1;
    }
    let mut comments: Vec<String> = word("Description").filter(|d| d.len() < 400).map(|d| if d.ends_with(['.', '!', '?']) { d.into() } else { format!("{d}.") }).into_iter().collect();
    if !resting.is_empty() {
        comments.push(format!("Not controllable yet: {}.", resting.join(", ")));
    }
    if split {
        comments.push("Some modes have parts with start addresses of their own. Here they follow one after the other.".into());
    }
    comments.extend(left_out);
    let has = |f: Function| modes.iter().any(|m| m.channels.iter().any(|c| c.function == f));
    let widest = parts.iter().max_by_key(|p| p.1.cells).map_or(0, |p| p.1.columns);
    // The same file gives the same id on every computer, until this reader gets
    // more out of it, which the letter counts. Version 8 tells
    // these from the ones of the Open Fixture Library.
    let id = Uuid::new_v5(&Uuid::NAMESPACE_URL, format!("gdtf{EDITION}b{text}").as_bytes());
    let back = |axis: &str| {
        let num = |f: &Node, k: &str| f.attribute(k).and_then(|v| v.trim().parse::<f64>().ok());
        all(light, "ChannelFunction").find(|f| attribute(*f) == axis)
            .is_some_and(|f| num(&f, "PhysicalFrom").zip(num(&f, "PhysicalTo")).is_some_and(|(a, b)| a > b))
    };
    let starts = parts.iter().map(|(name, p)| (name.to_string(), p.starts.clone())).collect();
    let profile = Profile {
        id: uuid::Builder::from_bytes(id.into_bytes()).with_version(uuid::Version::Custom).into_uuid(),
        manufacturer: word("Manufacturer").unwrap_or_default().into(),
        name: name.into(),
        comments: (!comments.is_empty()).then(|| comments.join(" ")),
        pan_range: if has(Function::Pan) { pan.unwrap_or(540.0) } else { 0.0 },
        tilt_range: if has(Function::Tilt) { tilt.unwrap_or(270.0) } else { 0.0 },
        per_pixel: false,
        columns: widest,
        rings: vec![],
        modes,
    };
    let type_id = word("FixtureTypeID").and_then(|i| Uuid::parse_str(i).ok()).filter(|i| !i.is_nil());
    Ok(Light { profile, starts, pan_back: back("Pan"), tilt_back: back("Tilt"), type_id })
}

pub(super) fn all<'a, 'd>(n: Node<'a, 'd>, tag: &'static str) -> impl Iterator<Item = Node<'a, 'd>> {
    n.descendants().filter(move |n| n.has_tag_name(tag))
}

pub(super) fn kids<'a, 'd>(n: Node<'a, 'd>, tag: &'static str) -> impl Iterator<Item = Node<'a, 'd>> {
    n.children().filter(move |n| n.has_tag_name(tag))
}

/// "128/1", "128/2" or "128/1s" as a value of a channel with this many bytes.
/// Fewer bytes are repeated, so that 255/1 stays the end; with "s" they are not.
fn value(s: &str, bytes: u32) -> Option<u64> {
    let (v, n) = s.trim().split_once('/').unwrap_or((s.trim(), "1"));
    let v: u64 = v.trim().parse().ok()?;
    let shift = n.ends_with('s');
    let n = n.trim_end_matches('s').trim().parse::<u32>().ok()?.clamp(1, 4);
    let v = v.min((1 << (8 * n)) - 1);
    if n >= bytes {
        return Some(v >> (8 * (n - bytes)));
    }
    Some((0..bytes).fold(0, |all, i| {
        let byte = if i < n || !shift { v >> (8 * (n - 1 - i % n)) & 255 } else { 0 };
        all << 8 | byte
    }))
}

/// A part of the light, as often as it is there.
struct Part {
    names: Vec<String>,
    /// First address by break, from the reference that put it there.
    first: BTreeMap<i64, i64>,
    /// For channels that leave the break to the reference.
    own: Option<(i64, i64)>,
    /// The beams in it, by number.
    beams: std::ops::Range<usize>,
}

pub(super) type Matrix = [[f64; 4]; 4];

pub(super) const HERE: Matrix = [[1.0, 0.0, 0.0, 0.0], [0.0, 1.0, 0.0, 0.0], [0.0, 0.0, 1.0, 0.0], [0.0, 0.0, 0.0, 1.0]];

/// "{1,0,0,0}{0,1,0,0}{0,0,1,0}{0,0,0,1}", the place in the last column.
fn matrix(s: Option<&str>) -> Matrix {
    let n: Vec<f64> = s.unwrap_or("").split(['{', '}', ',']).filter_map(|v| v.trim().parse().ok()).collect();
    if n.len() != 16 || n.iter().any(|v| !v.is_finite()) {
        return HERE;
    }
    std::array::from_fn(|r| std::array::from_fn(|c| n[r * 4 + c]))
}

pub(super) fn times(a: &Matrix, b: &Matrix) -> Matrix {
    std::array::from_fn(|r| std::array::from_fn(|c| (0..4).map(|k| a[r][k] * b[k][c]).sum()))
}

/// A mode in the terms of the reader.
struct Parts {
    /// Name and description of each channel.
    channels: Vec<(String, Json)>,
    /// Channel, byte and beams at each address.
    slots: Vec<Option<(usize, usize, Vec<u16>)>>,
    wheels: Json,
    cells: usize,
    columns: u16,
    /// First channel of each break.
    starts: Vec<(i64, u16)>,
}

/// A stretch of a channel, on the 8-bit scale.
struct Span<'a, 'd> {
    node: Node<'a, 'd>,
    from: u8,
    to: u8,
    /// None if the file does not say.
    physical: Option<(f64, f64)>,
}

struct File<'a, 'd> {
    /// The parts that others can refer to.
    shapes: BTreeMap<&'a str, Node<'a, 'd>>,
    wheels: BTreeMap<&'a str, Node<'a, 'd>>,
    filters: BTreeMap<&'a str, &'a str>,
    pretty: BTreeMap<&'a str, &'a str>,
}

impl<'a, 'd> File<'a, 'd> {
    fn new(light: Node<'a, 'd>) -> Self {
        let named = |n: Node<'a, 'd>| n.attribute("Name").map(|k| (k, n));
        let list = |tag: &'static str| kids(light, tag).flat_map(|c| c.children()).filter(Node::is_element).filter_map(named).collect();
        let pair = |tag: &'static str, key: &'static str| all(light, tag).filter_map(|n| Some((n.attribute("Name")?, n.attribute(key)?))).collect();
        File { shapes: list("Geometries"), wheels: list("Wheels"), filters: pair("Filter", "Color"), pretty: pair("Attribute", "Pretty") }
    }

    /// Lists a part and all in it.
    fn walk(&self, n: Node<'a, 'd>, at: &Matrix, first: &BTreeMap<i64, i64>, own: Option<(i64, i64)>, depth: usize, parts: &mut Vec<Part>, beams: &mut Vec<[f64; 3]>) {
        if depth > 32 || parts.len() > 4096 {
            return;
        }
        let at = times(at, &matrix(n.attribute("Position")));
        let mut names: Vec<String> = n.attribute("Name").map(String::from).into_iter().collect();
        let (mut first, mut own) = (first.clone(), own);
        let mut inside = n;
        let me = parts.len();
        let from = beams.len();
        let spot = |beams: &mut Vec<[f64; 3]>| beams.push([at[0][3], at[1][3], at[2][3]]);
        let refers = n.has_tag_name("GeometryReference");
        if refers {
            let Some(shape) = n.attribute("Geometry").and_then(|g| self.shapes.get(g)) else { return };
            inside = *shape;
            names.extend(shape.attribute("Name").map(String::from));
            let outer = first.clone();
            for b in kids(n, "Break") {
                let num = |k: &str| b.attribute(k).and_then(|v| v.rsplit('.').next()?.trim().parse::<i64>().ok()).unwrap_or(1).clamp(-100_000, 100_000);
                let (b, offset) = (num("DMXBreak"), num("DMXOffset"));
                let offset = offset + outer.get(&b).map_or(0, |o| o - 1);
                first.insert(b, offset);
                own = Some((b, offset));
            }
        }
        parts.push(Part { names, first: first.clone(), own, beams: 0..0 });
        if inside.has_tag_name("Beam") || inside.has_tag_name("Laser") {
            spot(beams);
        }
        for k in inside.children().filter(|k| k.is_element() && k.has_attribute("Name")) {
            self.walk(k, &at, &first, own, depth + 1, parts, beams);
        }
        // Someone forgot the lamp of a pixel.
        if refers && beams.len() == from {
            spot(beams);
        }
        parts[me].beams = from..beams.len();
    }

    fn mode(&self, m: Node<'a, 'd>) -> Result<Parts, String> {
        let (mut parts, mut beams) = (vec![], vec![]);
        if let Some(g) = m.attribute("Geometry").and_then(|g| self.shapes.get(g)) {
            self.walk(*g, &HERE, &BTreeMap::new(), None, 0, &mut parts, &mut beams);
        }
        let list: Vec<Node> = all(m, "DMXChannel").collect();
        let rest = self.defaults(&list);
        let mut channels = vec![];
        // Channel, break, addresses and beams.
        let mut placed: Vec<(usize, i64, Vec<i64>, std::ops::Range<usize>)> = vec![];
        for (i, ch) in list.iter().enumerate() {
            let offsets: Vec<i64> = ch.attribute("Offset").unwrap_or("").split(',').filter_map(|o| o.trim().parse().ok()).filter(|o| (1..100_000).contains(o)).collect();
            channels.push(self.channel(*ch, &rest, rest[i].1));
            if offsets.is_empty() {
                // It exists in the desk only.
                continue;
            }
            let geometry = ch.attribute("Geometry").unwrap_or("");
            let brk = ch.attribute("DMXBreak").unwrap_or("1").trim().parse::<i64>().ok();
            let known = parts.iter().any(|p| p.names.iter().any(|n| n == geometry));
            if !known && self.shapes.values().any(|s| s.descendants().any(|d| d.attribute("Name") == Some(geometry))) {
                // That part is not in this mode.
                continue;
            }
            let whole = Part { names: vec![geometry.into()], first: BTreeMap::new(), own: None, beams: 0..beams.len() };
            for p in parts.iter().chain((!known).then_some(&whole)).filter(|p| p.names.iter().any(|n| n == geometry)) {
                let (b, first) = match brk {
                    Some(b) => (b, p.first.get(&b).copied().unwrap_or(1)),
                    None => p.own.unwrap_or((1, 1)),
                };
                placed.push((i, b, offsets.iter().map(|o| first - 1 + o).collect(), p.beams.clone()));
            }
        }
        if placed.iter().any(|p| p.2.iter().any(|a| *a < 1)) {
            return Err("a channel comes before the first one".into());
        }
        // Parts with an address of their own come one after the other.
        let mut size: BTreeMap<i64, i64> = BTreeMap::new();
        for (_, b, at, _) in &placed {
            let s = size.entry(*b).or_insert(0);
            *s = at.iter().copied().fold(*s, i64::max);
        }
        let total: i64 = size.values().sum();
        if !(1..=512).contains(&total) {
            return Err(format!("it has {total} channels"));
        }
        let start = |b: i64| size.range(..b).map(|s| s.1).sum::<i64>();

        // Lamps that no channel tells apart are one beam.
        let mut marks: Vec<BTreeSet<usize>> = vec![BTreeSet::new(); beams.len()];
        for (k, (.., r)) in placed.iter().enumerate().filter(|(_, p)| p.3.len() < beams.len()) {
            marks[r.clone()].iter_mut().for_each(|m| {
                m.insert(k);
            });
        }
        let mut cells: Vec<(&BTreeSet<usize>, Vec<usize>)> = vec![];
        for (i, m) in marks.iter().enumerate() {
            match cells.iter_mut().find(|c| c.0 == m) {
                Some(c) => c.1.push(i),
                None => cells.push((m, vec![i])),
            }
        }
        let middle: Vec<[f64; 3]> = cells.iter().map(|c| std::array::from_fn(|a| c.1.iter().map(|b| beams[*b][a]).sum::<f64>() / c.1.len() as f64)).collect();
        let (order, columns) = arrange(&middle);
        let mut number = vec![0u16; beams.len()];
        for (n, c) in order.iter().enumerate() {
            cells[*c].1.iter().for_each(|b| number[*b] = n as u16);
        }

        let mut slots: Vec<Option<(usize, usize, Vec<u16>)>> = (0..total).map(|_| None).collect();
        for (i, b, at, r) in &placed {
            let mut mine: Vec<u16> = if r.len() == beams.len() { vec![] } else { number[r.clone()].to_vec() };
            mine.sort_unstable();
            mine.dedup();
            for (byte, a) in at.iter().enumerate() {
                slots[(start(*b) + a - 1) as usize].get_or_insert_with(|| (*i, byte, mine.clone()));
            }
        }
        Ok(Parts { channels, slots, wheels: self.wheels_of(&list), cells: cells.len(), columns, starts: size.keys().map(|b| (*b, start(*b) as u16)).collect() })
    }

    /// Name, resting value and bytes of every channel.
    fn defaults(&self, list: &[Node<'a, 'd>]) -> Vec<(String, u64, u32)> {
        list.iter().map(|ch| {
            let bytes = (ch.attribute("Offset").unwrap_or("").split(',').filter(|o| o.trim().parse::<i64>().is_ok()).count() as u32).clamp(1, 4);
            let functions: Vec<Node> = all(*ch, "ChannelFunction").collect();
            let first = ch.attribute("InitialFunction").and_then(|l| {
                let name = l.rsplit('.').next()?;
                functions.iter().find(|f| f.attribute("Name") == Some(name))
            }).or(functions.first());
            let v = first.and_then(|f| f.attribute("Default")).or(ch.attribute("Default")).and_then(|v| value(v, bytes)).unwrap_or(0);
            let attribute = all(*ch, "LogicalChannel").next().and_then(|l| l.attribute("Attribute")).unwrap_or("");
            (format!("{}_{attribute}", ch.attribute("Geometry").unwrap_or("")), v, bytes)
        }).collect()
    }

    /// The functions a channel has while the others are at rest.
    fn functions(&self, ch: Node<'a, 'd>, rest: &[(String, u64, u32)], bytes: u32) -> Vec<Span<'a, 'd>> {
        let master = |f: &Node<'a, 'd>| f.attribute("ModeMaster").filter(|m| !m.is_empty())
            .map(|m| (m, f.attribute("ModeFrom").unwrap_or("0/1"), f.attribute("ModeTo").unwrap_or("0/1")));
        let on = |f: &Node<'a, 'd>| master(f).is_none_or(|(m, from, to)| {
            let name = m.split('.').next().unwrap_or(m);
            rest.iter().find(|r| r.0 == name).is_none_or(|(_, v, n)| (value(from, *n).unwrap_or(0)..=value(to, *n).unwrap_or(0)).contains(v))
        });
        let list: Vec<Node> = all(ch, "ChannelFunction").collect();
        let useful = |f: &Node<'a, 'd>| !matches!(attribute(*f), "" | "NoFeature");
        let mut now: Vec<Node> = list.iter().filter(|f| on(f)).copied().collect();
        // A gobo that turns only while it is in the beam does nothing at rest.
        // Then the first case in which something happens counts.
        if !now.iter().any(useful) {
            if let Some(case) = list.iter().find(|f| useful(f)).map(master) {
                now = list.iter().filter(|f| master(f) == case).copied().collect();
            }
        }
        spans(&now, bytes, 0, (1 << (8 * bytes)) - 1, None)
    }

    fn channel(&self, ch: Node<'a, 'd>, rest: &[(String, u64, u32)], default: u64) -> (String, Json) {
        let bytes = rest.iter().zip(all(ch.parent().unwrap_or(ch), "DMXChannel")).find(|(_, c)| *c == ch).map_or(1, |(r, _)| r.2);
        let functions = self.functions(ch, rest, bytes);
        let mut caps = vec![];
        let mut name = "";
        for f in &functions {
            let a = attribute(f.node);
            if name.is_empty() && !matches!(a, "" | "NoFeature") {
                name = a;
            }
            caps.extend(self.caps(a, f, bytes));
        }
        let name = match split(name) {
            // The reader matches prisms with what turns them by name.
            ("Prism", n, "") => format!("Prism {n}"),
            ("Prism", n, _) => format!("Prism {n} rotation"),
            _ => self.pretty.get(name).filter(|p| !p.is_empty()).map_or(name, |p| p).to_string(),
        };
        (name, json!({ "defaultValue": default >> (8 * (bytes - 1)), "dmxValueResolution": "8bit", "capabilities": caps }))
    }

    /// What a function does, in the terms of the Open Fixture Library.
    fn caps(&self, a: &str, f: &Span<'a, 'd>, bytes: u32) -> Vec<Json> {
        let sets: Vec<Span> = {
            let list: Vec<Node> = kids(f.node, "ChannelSet").collect();
            let raw = |k: u8, end: u8| (k as u64) << (8 * (bytes - 1)) | if end > 0 { (1 << (8 * (bytes - 1))) - 1 } else { 0 };
            spans(&list, bytes, raw(f.from, 0), raw(f.to, 1), f.physical)
        };
        let title = |s: &Span| s.node.attribute("Name").unwrap_or("").trim().to_string();
        let cap = |s: &Span, more: Json| {
            let mut c = json!({ "dmxRange": [s.from, s.to] });
            if let (Json::Object(c), Json::Object(more)) = (&mut c, more) {
                c.extend(more);
            }
            c
        };
        let share = |v: f64| format!("{}%", v.clamp(0.0, 1.0) * 100.0);
        let (lo, hi) = f.physical.unwrap_or((0.0, 1.0));
        let emitter = |color: &str| vec![cap(f, json!({ "type": "ColorIntensity", "color": color, "brightnessStart": share(lo), "brightnessEnd": share(hi) }))];
        let color = match a {
            "ColorAdd_R" | "ColorRGB_Red" => "Red",
            "ColorAdd_G" | "ColorRGB_Green" => "Green",
            "ColorAdd_B" | "ColorRGB_Blue" => "Blue",
            "ColorSub_C" | "ColorRGB_Cyan" => "Cyan",
            "ColorSub_M" | "ColorRGB_Magenta" => "Magenta",
            "ColorSub_Y" | "ColorRGB_Yellow" => "Yellow",
            "ColorAdd_W" => "White",
            "ColorAdd_WW" => "Warm White",
            "ColorAdd_CW" => "Cold White",
            "ColorAdd_RY" => "Amber",
            "ColorAdd_GY" => "Lime",
            "ColorAdd_UV" => "UV",
            // Emitters we have no slider for. The reader leaves this one dark.
            _ if a.starts_with("ColorAdd_") => "Indigo",
            _ => "",
        };
        if !color.is_empty() {
            return emitter(color);
        }
        let degrees = |kind: &str, whole: f64| {
            let (a, b) = f.physical.unwrap_or((0.0, whole));
            vec![cap(f, json!({ "type": kind, "angleStart": format!("{a:.3}deg"), "angleEnd": format!("{b:.3}deg") }))]
        };
        let slider = |kind: &str, key: &str| vec![cap(f, json!({ "type": kind, format!("{key}Start"): share(lo), format!("{key}End"): share(hi) }))];
        let turning = |kind: &str, wheel: Option<String>| -> Vec<Json> {
            let says = |s: &Span| way(&title(s)).is_some();
            let detailed = sets.iter().any(|s| s.node.has_attribute("PhysicalFrom") || says(s));
            let list: Vec<&Span> = if detailed { sets.iter().collect() } else { vec![f] };
            list.into_iter().map(|s| {
                let sign = way(&title(s));
                let speed = |v: f64| match sign {
                    Some(d) => v.abs() * d,
                    None => v,
                };
                let (a, b) = match s.physical {
                    // Degrees a second; the reader wants turns.
                    Some((a, b)) => (format!("{:.4}Hz", speed(a) / 360.0), format!("{:.4}Hz", speed(b) / 360.0)),
                    None => (format!("{}%", speed(1.0)), format!("{}%", speed(100.0))),
                };
                cap(s, json!({ "type": kind, "wheel": wheel, "speedStart": a, "speedEnd": b }))
            }).collect()
        };
        let a_name = a;
        let pace = || f.physical.map_or(("1%".to_string(), "100%".to_string()), |(a, b)| (format!("{a:.3}Hz"), format!("{b:.3}Hz")));
        match split(a) {
            ("Dimmer", ..) => slider("Intensity", "brightness"),
            ("Pan", _, "") => degrees("Pan", 540.0),
            ("Tilt", _, "") => degrees("Tilt", 270.0),
            ("Zoom", 1, "") => match f.physical {
                Some(_) => degrees("Zoom", 0.0),
                None => slider("Zoom", "angle"),
            },
            ("Focus", 1, "") => slider("Focus", "distance"),
            ("Iris", 1, "") => slider("Iris", "openPercent"),
            ("Frost", 1, "") => slider("Frost", "frostIntensity"),
            ("Frost", 1, "PulseOpen" | "PulseClose") => {
                let (a, b) = pace();
                let name = if a_name.ends_with("Open") { "Pulse opening" } else { "Pulse closing" };
                vec![cap(f, json!({ "type": "FrostEffect", "effectName": name, "speedStart": a, "speedEnd": b }))]
            }
            // Kelvin, if the file says so.
            ("CTC" | "CTO" | "CTB", ..) if f.physical.is_some_and(|(a, b)| a.min(b) >= 1000.0) => {
                let (a, b) = f.physical.unwrap_or_default();
                vec![cap(f, json!({ "type": "ColorTemperature", "colorTemperatureStart": format!("{a}K"), "colorTemperatureEnd": format!("{b}K") }))]
            }
            // Files rarely say which end is fast. Without a word on it, it stays a setting.
            ("PositionMSpeed", ..) if lo > hi || f.node.parent().is_some_and(|p| all(p, "ChannelSet").any(|s| s.attribute("Name") == Some("Tracking"))) => {
                if lo == hi {
                    return vec![cap(f, json!({ "type": "NoFunction" }))];
                }
                vec![cap(f, json!({ "type": "PanTiltSpeed", "speedStart": share(lo), "speedEnd": share(hi) }))]
            }
            ("Fog" | "Haze", 1, "") => slider("Fog", "fogOutput"),
            ("Shutter", 1, "") | ("StrobeModeShutter", 1, "") => {
                let effect = |s: &Span| {
                    let name = title(s).to_lowercase();
                    let open = if name.contains("clos") { false } else if name.contains("open") { true } else { s.physical.map_or(s.from > f.from, |(a, b)| (a + b) / 2.0 > 0.5) };
                    cap(s, json!({ "type": "ShutterStrobe", "shutterEffect": if open { "Open" } else { "Closed" } }))
                };
                if !sets.is_empty() {
                    return sets.iter().map(effect).collect();
                }
                if lo == hi || f.from == f.to {
                    return vec![effect(f)];
                }
                // From shut to open without a word on where it changes.
                let end = |at: u8, open: bool| json!({ "dmxRange": [at, at], "type": "ShutterStrobe", "shutterEffect": if open { "Open" } else { "Closed" } });
                vec![end(f.from, lo > hi), end(f.to, hi > lo)]
            }
            ("Shutter", 1, "StrobeEffect") if !sets.is_empty() && sets.iter().all(|s| flash(&title(s)).is_some()) => sets.iter().filter_map(|s| {
                let (effect, random) = flash(&title(s))?;
                let (a, b) = s.physical.map_or(("1%".into(), "100%".into()), |(a, b)| (format!("{a:.3}Hz"), format!("{b:.3}Hz")));
                Some(cap(s, json!({ "type": "ShutterStrobe", "shutterEffect": effect, "speedStart": a, "speedEnd": b, "randomTiming": random })))
            }).collect(),
            ("Shutter", 1, kind) if kind.starts_with("Strobe") && !kind.contains("Effect") => {
                let effect = match kind.replace("Random", "").as_str() {
                    "StrobePulse" => "Pulse",
                    "StrobePulseOpen" => "RampUp",
                    "StrobePulseClose" => "RampDown",
                    _ => "Strobe",
                };
                let (a, b) = pace();
                let sound = title(f).to_lowercase().contains("sound");
                vec![cap(f, json!({ "type": "ShutterStrobe", "shutterEffect": effect, "speedStart": a, "speedEnd": b, "randomTiming": kind.contains("Random"), "soundControlled": sound }))]
            }
            (kind @ ("Gobo" | "Color"), n, "" | "WheelIndex") => sets.iter().filter_map(|s| {
                let slot = s.node.attribute("WheelSlotIndex")?.trim().parse::<u32>().ok().filter(|i| *i > 0)?;
                Some(cap(s, json!({ "type": "WheelSlot", "wheel": format!("{kind}{n}"), "slotNumber": slot })))
            }).collect(),
            (kind @ ("Gobo" | "Prism"), n, "Pos") => {
                let (a, b) = f.physical.unwrap_or((0.0, 360.0));
                let kind = if kind == "Gobo" { "WheelSlotRotation" } else { "PrismRotation" };
                vec![cap(f, json!({ "type": kind, "wheel": format!("Gobo{n}"), "angleStart": format!("{a:.3}deg"), "angleEnd": format!("{b:.3}deg") }))]
            }
            (kind @ ("Gobo" | "Color"), n, "WheelSpin") => turning("WheelRotation", Some(format!("{kind}{n}"))),
            ("Gobo", n, "SelectShake" | "WheelShake" | "PosShake") => {
                let slots: Vec<&Span> = sets.iter().filter(|s| s.node.attribute("WheelSlotIndex").is_some_and(|i| i.trim() != "0")).collect();
                let shake = |s: &Span| {
                    // Each gobo has the whole speed range unless it says otherwise.
                    let (a, b) = if s.node.has_attribute("PhysicalFrom") { s.physical } else { f.physical }
                        .map_or(("1%".into(), "100%".into()), |(a, b)| (format!("{a:.3}Hz"), format!("{b:.3}Hz")));
                    let slot = s.node.attribute("WheelSlotIndex").and_then(|i| i.trim().parse::<u32>().ok());
                    cap(s, json!({ "type": "WheelShake", "wheel": format!("Gobo{n}"), "slotNumber": slot, "shakeSpeedStart": a, "shakeSpeedEnd": b }))
                };
                if slots.is_empty() { vec![shake(f)] } else { slots.into_iter().map(shake).collect() }
            }
            ("Gobo", n, "PosRotate") => turning("WheelSlotRotation", Some(format!("Gobo{n}"))),
            ("Prism", _, "PosRotate") => turning("PrismRotation", None),
            ("Prism", _, "") => {
                let out = |s: &Span| {
                    let name = title(s).to_lowercase();
                    ["open", "off", "out", "no prism", "none", "empty"].iter().any(|w| name == *w || name.starts_with(&format!("{w} ")))
                        || s.node.attribute("WheelSlotIndex") == Some("1") && sets.len() > 1
                };
                let named: Vec<&Span> = sets.iter().filter(|s| !title(s).is_empty()).collect();
                if named.is_empty() {
                    return if f.from == 0 && f.to == 255 {
                        vec![json!({ "dmxRange": [0, 0], "type": "NoFunction" }), json!({ "dmxRange": [255, 255], "type": "Prism" })]
                    } else {
                        vec![cap(f, json!({ "type": "Prism" }))]
                    };
                }
                named.into_iter().map(|s| cap(s, if out(s) { json!({ "type": "NoFunction" }) } else { json!({ "type": "Prism", "comment": title(s) }) })).collect()
            }
            ("" | "NoFeature", ..) => vec![cap(f, json!({ "type": "NoFunction" }))],
            // The names in the file say what it is.
            _ => {
                let quiet = |n: &str| {
                    let n = n.to_lowercase();
                    ["no function", "no feature", "nofeature", "idle", "reserved", "unused", "no effect", "not used", "-"].contains(&n.trim())
                };
                let one = |s: &Span, name: String, whole: bool| {
                    // It counts beside what else the channel does.
                    let kind = if quiet(&name) { "NoFunction" } else { "Effect" };
                    let mut c = json!({ "type": kind, "comment": name });
                    if let (true, Some((a, b))) = (whole, s.physical.filter(|(a, b)| a != b)) {
                        c["valueStart"] = json!(a);
                        c["valueEnd"] = json!(b);
                    }
                    cap(s, c)
                };
                let named: Vec<&Span> = sets.iter().filter(|s| !title(s).is_empty()).collect();
                // "Slow" and "Fast" at the two ends make a slider, not a choice.
                let middle: u32 = named.iter().map(|s| s.to as u32 - s.from as u32 + 1).sum();
                if named.is_empty() || named.len() < 3 && middle * 4 < f.to as u32 - f.from as u32 {
                    let own = title(f);
                    let own = if own.is_empty() { self.pretty.get(a).filter(|p| !p.is_empty()).map_or(a, |p| p).to_string() } else { own };
                    return vec![one(f, own, true)];
                }
                named.into_iter().map(|s| one(s, title(s), true)).collect()
            }
        }
    }

    /// The wheels in use, named after the attribute that turns them.
    fn wheels_of(&self, list: &[Node<'a, 'd>]) -> Json {
        let mut out = serde_json::Map::new();
        for f in list.iter().flat_map(|c| all(*c, "ChannelFunction")) {
            let (kind @ ("Gobo" | "Color"), n, _) = split(attribute(f)) else { continue };
            let Some(wheel) = f.attribute("Wheel").and_then(|w| self.wheels.get(w.rsplit('.').next().unwrap_or(w))) else { continue };
            let slots: Vec<Json> = kids(*wheel, "Slot").enumerate().map(|(i, s)| {
                let name = s.attribute("Name").unwrap_or("").trim();
                let color = s.attribute("Filter").and_then(|f| self.filters.get(f.rsplit('.').next().unwrap_or(f)).copied()).or(s.attribute("Color")).map_or("#ffffff".into(), hex);
                let lower = name.to_lowercase();
                let blank = s.attribute("MediaFileName").is_none_or(str::is_empty) && color == "#ffffff";
                let open = blank && (["open", "no gobo", "empty", "white"].iter().any(|w| lower.starts_with(w)) || i == 0 && (lower.is_empty() || kind == "Color"));
                json!({ "type": if open { "Open" } else { kind }, "name": Some(name).filter(|n| !n.is_empty()), "colors": [color] })
            }).collect();
            out.entry(format!("{kind}{n}")).or_insert(json!({ "slots": slots }));
        }
        json!({ "wheels": out })
    }
}

fn attribute<'a>(f: Node<'a, '_>) -> &'a str {
    f.attribute("Attribute").unwrap_or("NoFeature").trim()
}

/// Ways to flash that only have a name, and whether they come at random.
fn flash(name: &str) -> Option<(&'static str, bool)> {
    let name = name.to_lowercase();
    let effect = if name.contains("lightning") { "Lightning" } else if name.contains("burst") { "Burst" } else { return None };
    Some((effect, name.contains("random")))
}

/// "Gobo1PosRotate" to ("Gobo", 1, "PosRotate").
fn split(a: &str) -> (&str, u32, &str) {
    let Some(i) = a.find(|c: char| c.is_ascii_digit()) else { return (a, 1, "") };
    let end = a[i..].find(|c: char| !c.is_ascii_digit()).map_or(a.len(), |e| i + e);
    (&a[..i], a[i..end].parse().unwrap_or(1), &a[end..])
}

/// 1 clockwise, -1 the other way, 0 for a stop, if the name says so.
fn way(name: &str) -> Option<f64> {
    let name = name.to_lowercase();
    let words: Vec<&str> = name.split(|c: char| !c.is_alphanumeric()).collect();
    let any = |list: &[&str]| words.iter().any(|w| list.contains(w));
    if any(&["ccw", "counter", "counterclockwise", "anticlockwise", "anti", "backwards"]) {
        Some(-1.0)
    } else if any(&["cw", "clockwise", "forwards"]) {
        Some(1.0)
    } else if any(&["stop", "stopped", "no"]) {
        Some(0.0)
    } else {
        None
    }
}

/// Each stretch ends where the next one begins. Those that do not give a
/// physical value have their share of `whole`.
fn spans<'a, 'd>(list: &[Node<'a, 'd>], bytes: u32, first: u64, last: u64, whole: Option<(f64, f64)>) -> Vec<Span<'a, 'd>> {
    let from = |n: &Node| value(n.attribute("DMXFrom").unwrap_or("0/1"), bytes).unwrap_or(0).clamp(first, last);
    let mut list: Vec<(u64, Node)> = list.iter().map(|n| (from(n), *n)).collect();
    list.sort_by_key(|n| n.0);
    let small = |v: u64| (v >> (8 * (bytes - 1))) as u8;
    list.iter().map(|(a, node)| {
        let b = list.iter().map(|n| n.0).find(|n| n > a).map_or(last, |n| n - 1);
        let num = |k: &str| node.attribute(k).and_then(|v| v.trim().parse::<f64>().ok()).filter(|v| v.is_finite());
        let part = |v: u64| whole.map(|(x, y)| x + (y - x) * (v - first) as f64 / (last - first).max(1) as f64);
        let physical = match (num("PhysicalFrom"), num("PhysicalTo")) {
            (None, None) => part(*a).zip(part(b)),
            (x, y) => Some((x.unwrap_or(0.0), y.unwrap_or(1.0))),
        };
        Span { node: *node, from: small(*a), to: small(b), physical }
    }).collect()
}

/// The order in which to number beams, and how many are in a row if they form
/// several rows of the same length.
fn arrange(at: &[[f64; 3]]) -> (Vec<usize>, u16) {
    let mut order: Vec<usize> = (0..at.len()).collect();
    let size = |a: usize| at.iter().map(|p| p[a]).fold(f64::MIN, f64::max) - at.iter().map(|p| p[a]).fold(f64::MAX, f64::min);
    let wide = (0..3).map(size).fold(0.0, f64::max);
    if at.len() < 2 || wide < 1e-4 {
        return (order, 0);
    }
    let near = wide / at.len() as f64 / 2.0;
    // Across, then the other direction in which it has some size.
    let across = if size(0) > near { 0 } else if size(1) >= size(2) { 1 } else { 2 };
    let up = (0..3).filter(|a| *a != across).max_by(|a, b| size(*a).total_cmp(&size(*b))).unwrap_or(1);
    order.sort_by(|a, b| at[*b][up].total_cmp(&at[*a][up]));
    let mut rows: Vec<Vec<usize>> = vec![];
    for i in order {
        match rows.last_mut().filter(|r| (at[r[0]][up] - at[i][up]).abs() <= near) {
            Some(r) => r.push(i),
            None => rows.push(vec![i]),
        }
    }
    rows.iter_mut().for_each(|r| r.sort_by(|a, b| at[*a][across].total_cmp(&at[*b][across]).then(a.cmp(b))));
    let n = rows[0].len();
    if n < 2 && rows.len() > 1 || rows.iter().any(|r| r.len() != n) {
        // Neither a row nor a grid, such as a ring.
        return ((0..at.len()).collect(), 0);
    }
    let columns = if rows.len() > 1 { n as u16 } else { 0 };
    (rows.into_iter().flatten().collect(), columns)
}

/// A colour as "x,y,Y" to "#rrggbb", as bright as it gets.
fn hex(s: &str) -> String {
    let n: Vec<f64> = s.split(',').filter_map(|v| v.trim().parse().ok()).collect();
    let [x, y, ..] = n[..] else { return "#ffffff".into() };
    if y <= 1e-6 {
        return "#ffffff".into();
    }
    let (cx, cz) = (x / y, (1.0 - x - y) / y);
    let rgb = [3.2406 * cx - 1.5372 - 0.4986 * cz, -0.9689 * cx + 1.8758 + 0.0415 * cz, 0.0557 * cx - 0.2040 + 1.0570 * cz].map(|v: f64| v.max(0.0));
    let top = rgb.iter().copied().fold(1e-6, f64::max);
    let part = rgb.map(|v| {
        let v = v / top;
        let v = if v <= 0.0031308 { v * 12.92 } else { 1.055 * v.powf(1.0 / 2.4) - 0.055 };
        // White as files write it is a hair off.
        if v > 0.985 { 255 } else { (v * 255.0).round() as u8 }
    });
    format!("#{:02x}{:02x}{:02x}", part[0], part[1], part[2])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn values_colours_and_grids() {
        assert_eq!([value("255/1", 2), value("255/1s", 2), value("300/2", 1), value("4660/2", 3), value("7", 1), value("x", 1)], [Some(65535), Some(65280), Some(1), Some(0x123412), Some(7), None]);
        assert_eq!(hex("0.312700,0.329000,100.000000"), "#ffffff");
        assert_eq!((hex("0.64,0.33,21"), hex("0.15,0.06,7"), hex("broken")), ("#ff0000".into(), "#0000ff".into(), "#ffffff".into()));
        let grid = [[0.1, 0.0, 0.0], [0.0, 0.0, 0.0], [0.1, 0.1, 0.0], [0.0, 0.1, 0.0]];
        assert_eq!(arrange(&grid), (vec![3, 2, 1, 0], 2));
        assert_eq!(arrange(&grid[..2]), (vec![1, 0], 0));
        assert_eq!(arrange(&grid[..3]), (vec![0, 1, 2], 0));
        assert_eq!((way("Rotation CCW fast"), way("Stop"), way("Slow")), (Some(-1.0), Some(0.0), None));
    }
}
