//! Reads light types of the Open Fixture Library (open-fixture-library.org)
//! and GDTF files, which many makers offer for their lights.
//!
//! Every channel gets the one job that matters most. Channels Lichtwerk cannot
//! drive rest at the default the file gives, and are listed in the comments.

mod gdtf;
mod own;
mod model;
mod mvr;
mod update;
mod write;
mod write_type;

pub use mvr::stage;
pub use update::{compare, Change, Update, What};
pub use write::mvr;

use lichtwerk_core::{render::{random_shutter, SHAKES}, *};
use serde_json::{Map, Value as Json};
use std::collections::BTreeMap;
use std::io::Read;
use uuid::Uuid;

type Object = Map<String, Json>;

/// Does this look like a light type and not like a show?
pub fn is_light_type(bytes: &[u8]) -> bool {
    serde_json::from_slice::<Json>(bytes).is_ok_and(|j| j["modes"].is_array() && (j["availableChannels"].is_object() || j["templateChannels"].is_object()))
}

/// `manufacturer` is used if the file does not name one.
pub fn import(bytes: &[u8], manufacturer: Option<&str>) -> Result<Profile, String> {
    let j: Json = serde_json::from_slice(bytes).map_err(|e| format!("not a light type: {e}"))?;
    let name = j["name"].as_str().filter(|n| !n.trim().is_empty()).ok_or("the light type has no name")?;
    let modes = j["modes"].as_array().ok_or("the light type has no modes")?;
    let steady = steady(&j);
    let mut r = Reader { pixels: Pixels::read(&j["matrix"]), j: &j, steady: &steady, resting: vec![], pan: None, tilt: None };
    let modes = modes.iter().map(|m| r.mode(m)).collect::<Result<Vec<_>, _>>()?;
    if modes.is_empty() {
        return Err("the light type has no modes".into());
    }
    let mut comments: Vec<String> = j["comment"].as_str().filter(|c| !c.is_empty()).map(String::from).into_iter().collect();
    if !r.resting.is_empty() {
        comments.push(format!("Not controllable yet: {}.", r.resting.join(", ")));
    }
    let maker = j["manufacturer"]["name"].as_str().map(String::from)
        .or_else(|| j["manufacturerKey"].as_str().or(manufacturer).map(title));
    let has = |f: Function| modes.iter().any(|m| m.channels.iter().any(|c| c.function == f));
    Ok(Profile {
        // The same file gives the same id on every computer.
        id: Uuid::new_v5(&Uuid::NAMESPACE_URL, format!("{EDITION}{j}").as_bytes()),
        manufacturer: maker.unwrap_or_default(),
        name: name.trim().into(),
        comments: (!comments.is_empty()).then(|| comments.join(" ")),
        pan_range: if has(Function::Pan) { r.pan.unwrap_or(540.0) } else { 0.0 },
        tilt_range: if has(Function::Tilt) { r.tilt.unwrap_or(270.0) } else { 0.0 },
        per_pixel: false,
        columns: if r.pixels.rows > 1 { r.pixels.columns } else { 0 },
        rings: vec![],
        modes,
    })
}

/// Raise it when lights come out differently, so that a fresh download
/// replaces what an older Lichtwerk made of the same file.
const EDITION: u8 = 4;

/// "chauvet-dj" to "Chauvet Dj"
fn title(key: &str) -> String {
    key.split(['-', '_']).map(|w| {
        let mut c = w.chars();
        c.next().map_or(String::new(), |f| f.to_uppercase().chain(c).collect())
    }).collect::<Vec<_>>().join(" ")
}

/// The LEDs of a light with several, by key.
#[derive(Default)]
struct Pixels {
    /// Key and beam number, in reading order.
    keys: Vec<(String, u16)>,
    /// Column, row and layer of each key.
    at: Vec<[usize; 3]>,
    groups: Vec<(String, Vec<u16>)>,
    columns: u16,
    rows: u16,
}

impl Pixels {
    fn read(m: &Json) -> Pixels {
        let mut p = Pixels::default();
        let mut grid: Vec<([usize; 3], Option<String>)> = vec![];
        if let Some(layers) = m["pixelKeys"].as_array() {
            for (z, layer) in layers.iter().enumerate() {
                for (y, row) in layer.as_array().into_iter().flatten().enumerate() {
                    for (x, k) in row.as_array().into_iter().flatten().enumerate() {
                        grid.push(([x, y, z], k.as_str().map(String::from)));
                    }
                }
            }
        } else if let Some(n) = m["pixelCount"].as_array() {
            let n: Vec<usize> = (0..3).map(|i| n.get(i).and_then(Json::as_u64).unwrap_or(1).clamp(1, 512) as usize).collect();
            if n[0] * n[1] * n[2] > 4096 {
                return p;
            }
            for z in 0..n[2] {
                for y in 0..n[1] {
                    for x in 0..n[0] {
                        // Only the directions the light has count: "3", "(3, 1)".
                        let part: Vec<String> = [x, y, z].iter().zip(&n).filter(|(_, n)| **n > 1).map(|(i, _)| (i + 1).to_string()).collect();
                        let key = match &part[..] {
                            [] => "1".into(),
                            [one] => one.clone(),
                            more => format!("({})", more.join(", ")),
                        };
                        grid.push(([x, y, z], Some(key)));
                    }
                }
            }
        }
        let size = |i: usize| grid.iter().map(|g| g.0[i] + 1).max().unwrap_or(0);
        let (columns, rows, layers) = (size(0), size(1), size(2));
        for (at, key) in grid {
            if let Some(key) = key {
                // Holes keep their number, so the others stay where they are.
                p.keys.push((key, (at[2] * rows * columns + at[1] * columns + at[0]) as u16));
                p.at.push(at);
            }
        }
        // A pillar is a row seen from above.
        (p.columns, p.rows) = (columns as u16, (rows * layers) as u16);
        for (name, g) in m["pixelGroups"].as_object().into_iter().flatten() {
            let beams = p.keys.iter().zip(&p.at).filter(|((key, _), at)| match g {
                Json::String(s) => s == "all",
                Json::Array(list) => list.iter().any(|k| k.as_str() == Some(key)),
                Json::Object(rules) => rules.iter().all(|(axis, tests)| tests.as_array().into_iter().flatten().filter_map(Json::as_str).all(|t| {
                    let i = match axis.as_str() {
                        "x" => 0,
                        "y" => 1,
                        "z" => 2,
                        "name" => return regex_lite::Regex::new(t).is_ok_and(|r| r.is_match(key)),
                        _ => return false,
                    };
                    fits(at[i] as i64 + 1, t)
                })),
                _ => false,
            }).map(|((_, b), _)| *b).collect();
            p.groups.push((name.clone(), beams));
        }
        p
    }

    /// Keys in the order an insert block asks for.
    fn order(&self, repeat: &Json) -> Vec<String> {
        let mut all: Vec<(&String, [usize; 3])> = self.keys.iter().map(|k| &k.0).zip(self.at.iter().copied()).collect();
        match repeat {
            Json::Array(list) => return list.iter().filter_map(|k| k.as_str().map(String::from)).collect(),
            Json::String(s) if s == "eachPixelGroup" => return self.groups.iter().map(|g| g.0.clone()).collect(),
            Json::String(s) if s == "eachPixelABC" => all.sort_by(|a, b| natural(a.0).cmp(&natural(b.0))),
            Json::String(s) => {
                // "eachPixelXYZ": x changes first.
                let axes: Vec<usize> = s.trim_start_matches("eachPixel").chars().filter_map(|c| "XYZ".find(c)).collect();
                all.sort_by_key(|(_, at)| axes.iter().rev().map(|a| at[*a]).collect::<Vec<_>>());
            }
            _ => {}
        }
        all.into_iter().map(|k| k.0.clone()).collect()
    }

    fn beams(&self, key: &str) -> Vec<u16> {
        self.keys.iter().find(|k| k.0 == key).map(|k| vec![k.1])
            .or_else(|| self.groups.iter().find(|g| g.0 == key).map(|g| g.1.clone())).unwrap_or_default()
    }
}

/// Tests such as "<=5", "=2", "3n+1", "even".
fn fits(v: i64, test: &str) -> bool {
    let n = |s: &str| s.trim().parse::<i64>().unwrap_or(0);
    match test {
        "even" => v % 2 == 0,
        "odd" => v % 2 == 1,
        t if t.starts_with("<=") => v <= n(&t[2..]),
        t if t.starts_with(">=") => v >= n(&t[2..]),
        t if t.starts_with('=') => v == n(&t[1..]),
        t => match t.split_once('n') {
            Some((every, off)) => v % n(every).max(1) == n(off.trim_start_matches('+')) % n(every).max(1),
            None => false,
        },
    }
}

/// Sorts "LED 2" before "LED 10".
fn natural(s: &str) -> Vec<(u64, String)> {
    let mut out: Vec<(u64, String)> = vec![];
    let mut digits = false;
    for c in s.chars() {
        if c.is_ascii_digit() != digits || out.is_empty() {
            digits = c.is_ascii_digit();
            out.push((0, String::new()));
        }
        let Some(last) = out.last_mut() else { continue };
        match c.to_digit(10) {
            Some(d) => last.0 = last.0.saturating_mul(10).saturating_add(d as u64),
            None => last.1.extend(c.to_lowercase()),
        }
    }
    out
}

/// "50%", "-3Hz", "530deg" or a keyword.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Amount {
    Share(f64),
    Hertz(f64),
    Degrees(f64),
    Other(f64),
}

fn amount(v: &Json) -> Option<Amount> {
    if let Some(n) = v.as_f64() {
        return Some(Amount::Other(n));
    }
    let s = v.as_str()?.trim();
    let word = match s {
        "off" | "closed" | "stop" | "instant" | "out" | "default" | "center" => Some(0.0),
        "slow" | "slow CW" | "dark" | "narrow" | "near" | "low" | "small" | "short" | "weak" => Some(0.01),
        "fast" | "fast CW" | "bright" | "open" | "wide" | "far" | "high" | "big" | "long" | "in" | "strong" | "right" | "bottom" | "cold" | "CTB" => Some(1.0),
        "slow CCW" | "slow reverse" => Some(-0.01),
        "fast CCW" | "fast reverse" | "left" | "top" | "warm" | "CTO" => Some(-1.0),
        _ => None,
    };
    if let Some(w) = word {
        return Some(Amount::Share(w));
    }
    let end = s.find(|c: char| !(c.is_ascii_digit() || "+-.".contains(c))).unwrap_or(s.len());
    let n: f64 = s[..end].parse().ok()?;
    Some(match s[end..].trim() {
        "%" => Amount::Share(n / 100.0),
        "Hz" => Amount::Hertz(n),
        "bpm" | "rpm" => Amount::Hertz(n / 60.0),
        "deg" => Amount::Degrees(n),
        _ => Amount::Other(n),
    })
}

impl Amount {
    fn size(self) -> f64 {
        match self {
            Amount::Share(v) | Amount::Hertz(v) | Amount::Degrees(v) | Amount::Other(v) => v,
        }
    }
}

/// `key` or `keyStart` and `keyEnd`.
fn span(c: &Json, key: &str) -> Option<(Amount, Amount)> {
    if let Some(v) = amount(&c[key]) {
        return Some((v, v));
    }
    Some((amount(&c[format!("{key}Start")])?, amount(&c[format!("{key}End")])?))
}

/// What a file says about a range of values, on the 8-bit scale.
struct Cap<'a> {
    from: u8,
    to: u8,
    kind: &'a str,
    j: &'a Json,
}

impl Cap<'_> {
    fn len(&self) -> u16 {
        self.to.saturating_sub(self.from) as u16
    }
}

/// One channel of a mode, as the file names it.
struct Slot<'a> {
    name: String,
    j: &'a Json,
    /// 0 is the channel itself, 1 its fine half.
    fine: usize,
    beams: Vec<u16>,
}

/// May a channel move?
#[derive(Clone, Copy, Default, PartialEq)]
enum Hold {
    #[default]
    Free,
    /// Others depend on it, but only as far as they matter to the light's own programs.
    Own,
    /// What others do depends on it.
    Still,
}

struct Reader<'a> {
    j: &'a Json,
    /// Channels that others depend on, with only the values that leave those as they are.
    steady: &'a Object,
    pixels: Pixels,
    /// Names of channels that stay at their default.
    resting: Vec<String>,
    pan: Option<f64>,
    tilt: Option<f64>,
}

fn range(from: u8, to: u8, state: Option<String>, physical: Option<(f64, f64)>) -> DmxRange {
    DmxRange { from, to, state, physical }
}

/// Those values of channels that others depend on which change nothing there.
fn steady(j: &Json) -> Object {
    j["availableChannels"].as_object().into_iter().flatten().filter_map(|(k, ch)| {
        let list = caps(ch);
        let at = default_of(ch);
        let rest = list.iter().find(|c| (c.from..=c.to).contains(&at)).filter(|_| list.iter().any(|c| c.j["switchChannels"].is_object()))?;
        let mut ch = ch.clone();
        ch["capabilities"] = list.iter().filter(|c| c.j["switchChannels"] == rest.j["switchChannels"]).map(|c| c.j.clone()).collect();
        Some((k.clone(), ch))
    }).collect()
}

/// How many bytes the numbers in a channel count in.
fn bytes(ch: &Json) -> u32 {
    match ch["dmxValueResolution"].as_str() {
        Some(r) => r.trim_end_matches("bit").parse::<u32>().map_or(1, |b| (b / 8).clamp(1, 4)),
        None => ch["fineChannelAliases"].as_array().map_or(0, Vec::len).min(3) as u32 + 1,
    }
}

fn small(v: u64, bytes: u32) -> u8 {
    (v >> (8 * (bytes - 1))).min(255) as u8
}

fn default_of(ch: &Json) -> u8 {
    match &ch["defaultValue"] {
        Json::String(s) => s.trim_end_matches('%').parse::<f64>().map_or(0, |p| (p.clamp(0.0, 100.0) * 2.55).round() as u8),
        v => small(v.as_u64().unwrap_or(0), bytes(ch)),
    }
}

fn caps(ch: &Json) -> Vec<Cap<'_>> {
    let n = bytes(ch);
    let one = |j| (0, 255, j);
    let list: Vec<(u8, u8, &Json)> = match ch["capabilities"].as_array() {
        Some(l) => l.iter().map(|c| {
            let at = |i: usize, other: u8| c["dmxRange"][i].as_u64().map_or(other, |v| small(v, n));
            (at(0, 0), at(1, 255), c)
        }).collect(),
        None if ch["capability"].is_object() => vec![one(&ch["capability"])],
        None => vec![],
    };
    list.into_iter().map(|(from, to, j)| Cap { from, to: to.max(from), kind: j["type"].as_str().unwrap_or(""), j }).collect()
}

impl<'a> Reader<'a> {
    /// Looks a channel up by its own name, a fine name or a changing name.
    fn find(&self, key: &str, depth: usize) -> Option<Slot<'a>> {
        let in_list = |list: Option<&'a Object>, sub: &dyn Fn(&str) -> String, beams: Vec<u16>| {
            for (k, ch) in list.into_iter().flatten() {
                let name = ch["name"].as_str().map_or_else(|| sub(k), sub);
                if sub(k) == key {
                    return Some(Slot { name, j: ch, fine: 0, beams });
                }
                let alias = ch["fineChannelAliases"].as_array().into_iter().flatten().position(|a| a.as_str().is_some_and(|a| sub(a) == key));
                if let Some(i) = alias {
                    return Some(Slot { name, j: ch, fine: i + 1, beams });
                }
            }
            None
        };
        if let Some(f) = in_list(self.j["availableChannels"].as_object(), &|s| s.into(), vec![]) {
            return Some(f);
        }
        let templates = self.j["templateChannels"].as_object();
        if templates.is_some() {
            for p in self.pixels.keys.iter().map(|k| &k.0).chain(self.pixels.groups.iter().map(|g| &g.0)) {
                if let Some(f) = in_list(templates, &|s| s.replace("$pixelKey", p), self.pixels.beams(p)) {
                    return Some(f);
                }
            }
        }
        // Another channel decides what this one is. We leave that one at its
        // default, so this is what it is then.
        (depth < 4).then(|| self.switched(key)).flatten().and_then(|(_, target)| self.find(&target, depth + 1))
    }

    /// The channel that decides over a changing one, and what it is by default.
    fn switched(&self, key: &str) -> Option<(&'a String, String)> {
        for (k, ch) in self.j["availableChannels"].as_object().into_iter().flatten() {
            let list = caps(ch);
            if !list.iter().any(|c| c.j["switchChannels"].get(key).is_some()) {
                continue;
            }
            let at = default_of(ch);
            let c = list.iter().find(|c| (c.from..=c.to).contains(&at))?;
            return Some((k, c.j["switchChannels"][key].as_str()?.into()));
        }
        None
    }

    /// Everything a changing channel can be, but for doing nothing.
    fn variants(&self, decider: &str, key: &str) -> Vec<Slot<'a>> {
        let all = caps(&self.j["availableChannels"][decider]);
        let mut names: Vec<&str> = all.iter().filter_map(|c| c.j["switchChannels"][key].as_str()).collect();
        names.dedup();
        names.into_iter().filter_map(|n| self.find(n, 1)).filter(|f| caps(f.j).iter().any(|c| c.kind != "NoFunction")).collect()
    }

    fn mode(&mut self, m: &'a Json) -> Result<Mode, String> {
        let mut list: Vec<Option<String>> = vec![];
        for c in m["channels"].as_array().into_iter().flatten() {
            match c {
                Json::String(s) => list.push(Some(s.clone())),
                Json::Object(o) if o.get("insert").and_then(Json::as_str) == Some("matrixChannels") => {
                    let keys = self.pixels.order(&c["repeatFor"]);
                    let t: Vec<Option<&str>> = c["templateChannels"].as_array().into_iter().flatten().map(Json::as_str).collect();
                    let put = |t: &Option<&str>, k: &String| t.map(|t| t.replace("$pixelKey", k));
                    if c["channelOrder"].as_str() == Some("perChannel") {
                        t.iter().for_each(|t| list.extend(keys.iter().map(|k| put(t, k))));
                    } else {
                        keys.iter().for_each(|k| list.extend(t.iter().map(|t| put(t, k))));
                    }
                }
                _ => list.push(None),
            }
        }
        if list.is_empty() || list.len() > 512 {
            return Err(format!("mode \"{}\" has {} channels", m["name"].as_str().unwrap_or("?"), list.len()));
        }
        // Channels that others depend on must not move.
        let mut found: Vec<Option<Slot>> = list.iter().map(|k| self.find(k.as_ref()?, 0)).collect();
        let mut deciding: BTreeMap<&String, bool> = BTreeMap::new();
        for (k, f) in list.iter().zip(&mut found) {
            let Some((decider, _)) = k.as_ref().and_then(|k| self.switched(k)) else { continue };
            // The speed of a program that is not running may be all that hangs on it.
            let own = f.as_ref().is_none_or(own::only);
            *deciding.entry(decider).or_insert(true) &= own;
            if own && f.as_ref().is_none_or(|f| caps(f.j).iter().all(|c| c.kind == "NoFunction")) {
                *f = self.variants(decider, k.as_deref().unwrap_or("")).into_iter().find(own::only).or(f.take());
            }
        }
        let fixed: Vec<Hold> = list.iter().map(|k| match k.as_ref().and_then(|k| deciding.get(k)) {
            None => Hold::Free,
            Some(true) => Hold::Own,
            Some(false) => Hold::Still,
        }).collect();
        Ok(self.build(m["name"].as_str().map(String::from), &list, &found, &fixed, self.degrees(m)))
    }

    fn build(&mut self, name: Option<String>, keys: &[Option<String>], found: &[Option<Slot<'a>>], fixed: &[Hold], zoom: (f64, f64)) -> Mode {
        let kinds: Vec<&str> = found.iter().flatten().flat_map(|f| caps(f.j)).map(|c| c.kind).collect();
        let about = About {
            mixes: kinds.contains(&"ColorIntensity"),
            shutter: kinds.contains(&"ShutterStrobe"),
            dims: kinds.contains(&"Intensity") || kinds.contains(&"ColorIntensity"),
            zoom,
            prisms: found.iter().flatten().filter(|f| f.fine == 0 && caps(f.j).iter().any(|c| c.kind == "Prism")).map(|f| f.name.to_lowercase()).collect(),
        };
        let mut wheels: BTreeMap<String, u8> = BTreeMap::new();
        let mut channels: Vec<Channel> = vec![];
        let mut deciders: Vec<(&String, String, Vec<DmxRange>)> = vec![];
        for (i, f) in found.iter().enumerate() {
            let offset = i as u16;
            let Some(f) = f else {
                channels.push(rest(offset, 0));
                continue;
            };
            let hold = fixed.get(i).copied().unwrap_or_default();
            let made = match hold {
                Hold::Free => self.jobs(f, &about, &mut wheels),
                Hold::Own => vec![],
                Hold::Still => match keys.get(i).and_then(Option::as_ref).and_then(|k| self.steady.get(k)) {
                    Some(j) => self.jobs(&Slot { name: f.name.clone(), j, fine: 0, beams: f.beams.clone() }, &about, &mut wheels),
                    None => vec![],
                },
            };
            let own = own::jobs(f, &made);
            if let (Hold::Still, Some(key), Some((Function::Extra(setting), ranges))) = (hold, keys.get(i).and_then(Option::as_ref), own.iter().find(|o| matches!(o.0, Function::Extra(_)))) {
                deciders.push((key, setting.clone(), ranges.clone()));
            }
            let made: Vec<_> = own.into_iter().chain(made).collect();
            if made.is_empty() {
                let quiet = f.fine > 0 || caps(f.j).iter().all(|c| matches!(c.kind, "NoFunction" | "Maintenance"));
                // One name for "Red 1" to "Red 12".
                let name = f.name.trim_end_matches(|c: char| c.is_ascii_digit() || c == ' ').to_string();
                if !quiet && !name.is_empty() && !self.resting.contains(&name) {
                    self.resting.push(name);
                }
                let v = default_of(f.j);
                channels.push(rest(offset, if f.fine > 0 { 0 } else { v }));
            }
            channels.extend(made.into_iter().map(|(function, ranges)| Channel { offset, function, beams: f.beams.clone(), ranges, when: None }));
        }
        own::tell_apart(&mut channels);
        for (key, setting, choices) in &deciders {
            // Only if the setting still has its name.
            if channels.iter().any(|c| c.function == Function::Extra(setting.clone()) && c.ranges == *choices) {
                for (i, k) in keys.iter().enumerate() {
                    let Some(k) = k.as_ref().filter(|k| self.switched(k).is_some_and(|s| s.0 == *key)) else { continue };
                    channels.extend(self.others(i as u16, key, k, setting, choices, &about, &mut wheels));
                }
            }
        }
        own::tell_apart(&mut channels);
        // A fine half works only with a coarse one that uses its whole range.
        for (fine, coarse) in FINE {
            let ok = |c: &Channel| c.function == coarse && matches!(c.ranges[..], [DmxRange { from: 0, to: 255, .. }]);
            if !channels.iter().any(ok) || channels.iter().any(|c| c.function == coarse && !ok(c)) {
                channels.iter_mut().filter(|c| c.function == fine).for_each(|c| *c = rest(c.offset, 0));
            }
        }
        Mode { name, footprint: found.len() as u16, channels }
    }

    /// What a channel is while a setting is something else than usual.
    fn others(&mut self, offset: u16, decider: &str, key: &str, setting: &str, choices: &[DmxRange], about: &About, wheels: &mut BTreeMap<String, u8>) -> Vec<Channel> {
        let Some((_, usual)) = self.switched(key) else { return vec![] };
        let all = caps(&self.j["availableChannels"][decider]);
        let mut by: Vec<(&str, Vec<String>)> = vec![];
        for r in choices {
            let (Some(name), Some(cap)) = (&r.state, all.iter().find(|c| (c.from, c.to) == (r.from.min(r.to), r.from.max(r.to)))) else { continue };
            let Some(to) = cap.j["switchChannels"][key].as_str().filter(|t| *t != usual) else { continue };
            match by.iter_mut().find(|b| b.0 == to) {
                Some(b) => b.1.push(name.clone()),
                None => by.push((to, vec![name.clone()])),
            }
        }
        let found: Vec<(Slot, Vec<String>)> = by.into_iter().filter_map(|(to, choices)| Some((self.find(to, 1)?, choices))).collect();
        found.into_iter().flat_map(|(f, choices)| {
            let made = self.jobs(&f, about, wheels);
            let own = own::jobs(&f, &made);
            let when = Some(When { setting: setting.into(), choices });
            let mut out: Vec<Channel> = own.into_iter().chain(made).map(|(function, ranges)| Channel { offset, function, beams: f.beams.clone(), ranges, when: when.clone() }).collect();
            if out.is_empty() {
                out.push(Channel { when, ..rest(offset, if f.fine > 0 { 0 } else { default_of(f.j) }) });
            }
            out
        }).collect()
    }

    fn degrees(&self, m: &Json) -> (f64, f64) {
        let of = |j: &Json| {
            let d = &j["physical"]["lens"]["degreesMinMax"];
            Some((d[0].as_f64()?, d[1].as_f64()?)).filter(|(a, b)| a < b)
        };
        of(m).or_else(|| of(self.j)).unwrap_or((10.0, 60.0))
    }

    /// The jobs of a channel; empty if it has none we can do.
    fn jobs(&mut self, f: &Slot<'a>, about: &About, wheels: &mut BTreeMap<String, u8>) -> Vec<(Function, Vec<DmxRange>)> {
        let caps = caps(f.j);
        let widest = |kind: &str| caps.iter().filter(|c| c.kind == kind).max_by_key(|c| c.len());
        if f.fine > 0 {
            let whole = |k: &str| widest(k).is_some_and(|c| (c.from, c.to) == (0, 255));
            let fine = [("Intensity", Function::DimmerFine), ("Pan", Function::PanFine), ("Tilt", Function::TiltFine),
                ("Zoom", Function::ZoomFine), ("BeamAngle", Function::ZoomFine), ("Focus", Function::FocusFine), ("Iris", Function::IrisFine)];
            return fine.into_iter().find(|(k, _)| f.fine == 1 && whole(k)).map(|(_, f)| (f, vec![range(0, 255, None, None)])).into_iter().collect();
        }
        // Low to high, whichever way round the file has it.
        // A step of fixed brightness is no fader.
        let fader = |kind: &str| caps.iter().filter(|c| c.kind == kind && c.len() > 1 && span(c.j, "brightness").is_none_or(|(a, b)| a != b)).max_by_key(|c| c.len());
        if let Some(c) = fader("Intensity") {
            let (mut from, to) = level(c, "brightness");
            // Below its range the light is off, and off is where it must get to.
            if from < to && from <= 16 && caps.iter().filter(|o| o.to < from).all(|o| o.kind == "NoFunction" || off(o)) {
                from = 0;
            }
            return vec![(Function::Dimmer, vec![range(from, to, None, None)])];
        }
        // A switch: off below, on above.
        let on = caps.iter().find(|c| c.kind == "Intensity" && span(c.j, "brightness").is_some_and(|(a, _)| a.size() > 0.0));
        if let (Some(no), Some(yes)) = (caps.iter().find(|c| off(c)), on) {
            return vec![(Function::Dimmer, vec![range(no.from, yes.to, None, None)])];
        }
        if let Some(c) = fader("ColorIntensity") {
            let name = match c.j["color"].as_str().unwrap_or("") {
                "Warm White" => "WarmWhite",
                "Cold White" => "CoolWhite",
                "UV" => "Ultraviolet",
                "Indigo" | "" => return vec![],
                other => other,
            };
            let (from, to) = level(c, "brightness");
            return vec![(Function::Color(name.into()), vec![range(from, to, None, None)])];
        }
        for (kind, function) in [("Pan", Function::Pan), ("Tilt", Function::Tilt)] {
            if let Some(c) = widest(kind).filter(|c| c.len() > 1) {
                if let Some((Amount::Degrees(a), Amount::Degrees(b))) = span(c.j, "angle") {
                    let slot = if kind == "Pan" { &mut self.pan } else { &mut self.tilt };
                    slot.get_or_insert((b - a).abs().max(1.0));
                }
                return vec![(function, vec![range(c.from, c.to, None, None)])];
            }
        }
        let strobes = caps.iter().any(|c| c.kind == "ShutterStrobe") || !about.shutter && caps.iter().any(|c| c.kind == "StrobeSpeed");
        if let Some(c) = widest("ColorTemperature").filter(|c| c.len() > 1) {
            let kelvin = |a: Amount| match a {
                Amount::Share(s) if s < 0.0 => 2700.0,
                Amount::Share(s) => 5600.0 + 2400.0 * s,
                a => a.size(),
            };
            return match span(c.j, "colorTemperature") {
                Some((a, b)) if kelvin(a) != kelvin(b) => vec![(Function::ColorTemperature, vec![range(c.from, c.to, None, Some((kelvin(a), kelvin(b))))])],
                _ => vec![],
            };
        }
        if strobes {
            return shutter(&caps, default_of(f.j), about).map(|r| (Function::Shutter, r)).into_iter().collect();
        }
        if let Some(c) = widest("Zoom").or(widest("BeamAngle")).filter(|c| c.len() > 1) {
            let (lo, hi) = about.zoom;
            let deg = |a: Amount| match a {
                Amount::Degrees(d) => d,
                a => lo + (hi - lo) * a.size().clamp(0.0, 1.0),
            };
            let d = span(c.j, "angle").map_or((lo, hi), |(a, b)| (deg(a), deg(b)));
            return vec![(Function::Zoom, vec![range(c.from, c.to, None, Some(d))])];
        }
        if let Some(r) = frost(&caps) {
            return vec![(Function::Frost, r)];
        }
        for (kind, key, function) in [("Focus", "distance", Function::Focus), ("Iris", "openPercent", Function::Iris),
            ("Fog", "fogOutput", Function::Fog), ("FogOutput", "fogOutput", Function::Fog)] {
            if let Some(c) = widest(kind).filter(|c| c.len() > 1) {
                let (from, to) = level(c, key);
                return vec![(function, vec![range(from, to, None, None)])];
            }
        }
        if let Some(w) = self.wheel(f, &caps, wheels) {
            return vec![w];
        }
        if let Some(s) = own::move_speed(&caps) {
            return vec![s];
        }
        if let Some(p) = prism(f, &caps, about) {
            return vec![p];
        }
        let turning = self.turning(f, &caps, about, wheels);
        if !turning.is_empty() {
            return turning;
        }
        // Colour presets stand in for a wheel if there is no other colour.
        let presets: Vec<&Cap> = caps.iter().filter(|c| c.kind == "ColorPreset" && c.j["colors"][0].is_string()).collect();
        if !about.mixes && !presets.is_empty() {
            let n = count(wheels, 'c');
            wheels.insert(format!("c{}", f.name), n);
            let mut ranges: Vec<DmxRange> = caps.iter().find(|c| c.kind == "NoFunction").map(|c| range(c.from, c.to, None, None)).into_iter().collect();
            ranges.extend(presets.iter().map(|c| range(c.from, c.to, c.j["colors"][0].as_str().map(String::from), None)));
            return vec![(Function::ColorWheel(n), ranges)];
        }
        vec![]
    }

    fn wheel(&self, f: &Slot, caps: &[Cap], wheels: &mut BTreeMap<String, u8>) -> Option<(Function, Vec<DmxRange>)> {
        let name = caps.iter().filter(|c| c.kind == "WheelSlot").find_map(|c| c.j["wheel"].as_str()).unwrap_or(&f.name);
        let slots = self.j["wheels"][name]["slots"].as_array().filter(|s| !s.is_empty())?;
        let of = |kind: &str| slots.iter().filter(|s| s["type"] == kind).count();
        let colors = of("Color") > 0;
        if !colors && of("Gobo") == 0 {
            return None;
        }
        // Numbers start at 1 and go round.
        let slot = |n: i64| &slots[(n - 1).rem_euclid(slots.len() as i64) as usize];
        let color = |n: i64| {
            let s = slot(n);
            match s["type"].as_str() {
                Some("Open") => Some("#ffffff".to_string()),
                Some("Color") => s["colors"][0].as_str().map(str::to_lowercase).or_else(|| {
                    let warm = amount(&s["colorTemperature"])?.size() < 5000.0;
                    Some(if warm { "#ffd7a5" } else { "#e4ecff" }.into())
                }),
                _ => None,
            }
        };
        let gobo = |n: i64| {
            let i = (n - 1).rem_euclid(slots.len() as i64) + 1;
            let s = slot(n);
            (s["type"] == "Gobo").then(|| {
                let name = s["name"].as_str().map(String::from).or_else(|| s["resource"].as_str().and_then(|r| r.rsplit('/').next()).map(title));
                name.map_or(format!("Gobo {i}"), |n| format!("{i} {n}"))
            })
        };
        let mut open: Vec<DmxRange> = vec![];
        let mut rest: Vec<DmxRange> = vec![];
        let mut put = |from: u8, to: u8, n: f64| {
            let whole = n.fract() == 0.0;
            let i = n.floor() as i64;
            let is_open = whole && slot(i)["type"] == "Open";
            let state = match (colors, whole) {
                (true, true) => color(i),
                (true, false) => color(i).zip(color(i + 1)).map(|(a, b)| format!("{a}/{b}")),
                (false, true) => gobo(i),
                (false, false) => None,
            };
            if is_open {
                open.push(range(from, to, state, None));
            } else if state.is_some() {
                rest.push(range(from, to, state, None));
            }
        };
        for c in caps.iter().filter(|c| c.kind == "WheelSlot") {
            if let Some(n) = c.j["slotNumber"].as_f64() {
                put(c.from, c.to, n);
            } else if let (Some(a), Some(b)) = (c.j["slotNumberStart"].as_f64(), c.j["slotNumberEnd"].as_f64()) {
                // The wheel turns freely: stop where each slot is centred.
                let (lo, hi) = (a.min(b), a.max(b));
                for n in (lo.ceil() as i64)..=(hi.floor() as i64).min(lo.ceil() as i64 + 64) {
                    let t = if a == b { 0.0 } else { (n as f64 - a) / (b - a) };
                    let v = (c.from as f64 + t * c.len() as f64).round() as u8;
                    put(v, v, n as f64);
                }
            }
        }
        if open.is_empty() && rest.is_empty() {
            return None;
        }
        if open.is_empty() && !colors {
            // Without an open slot, the default is as good as any.
            let v = default_of(f.j);
            open.push(range(v, v, None, None));
        }
        let n = number(wheels, if colors { 'c' } else { 'g' }, name);
        // The first range is where the wheel rests.
        open.extend(rest);
        if !colors {
            open.extend(caps.iter().filter(|c| c.kind == "WheelShake").filter_map(|c| {
                let g = gobo(c.j["slotNumber"].as_i64()?)?;
                Some(range(c.from, c.to, Some(format!("shake:{g}")), shakes(c)))
            }));
        }
        let (_, mut spins) = turns(caps, "WheelRotation", 1.0);
        spins.sort_by_key(|r| std::cmp::Reverse(r.to - r.from));
        for r in &mut spins {
            r.state = r.state.take().map(|s| s.replace("rotating", if colors { "rainbow" } else { "cycle" }));
        }
        open.extend(spins);
        Some((if colors { Function::ColorWheel(n) } else { Function::Gobo(n) }, open))
    }

    /// A channel that turns the gobo or the prism: to an angle, or on and on.
    fn turning(&self, f: &Slot, caps: &[Cap], about: &About, wheels: &mut BTreeMap<String, u8>) -> Vec<(Function, Vec<DmxRange>)> {
        let has = |kind: &str| caps.iter().any(|c| c.kind == kind);
        let (kind, angle, rotation) = if has("WheelSlotRotation") || !has("PrismRotation") && caps.iter().any(|c| c.kind == "WheelShake" && c.j["slotNumber"].is_null()) {
            let gobos = |name: &str| self.j["wheels"][name]["slots"].as_array().is_some_and(|s| s.iter().any(|s| s["type"] == "Gobo"));
            let named = caps.iter().find_map(|c| c.j["wheel"].as_str().or(c.j["wheel"][0].as_str()));
            let name = named.unwrap_or(&f.name);
            if !gobos(name) {
                return vec![];
            }
            let n = number(wheels, 'g', name);
            ("WheelSlotRotation", Function::GoboAngle(n), Function::GoboRotation(n))
        } else if has("PrismRotation") {
            // "Prism 2 rotation" belongs to "Prism 2".
            let name = f.name.to_lowercase();
            let n = about.prisms.iter().enumerate().filter(|(_, p)| name.starts_with(p.as_str())).max_by_key(|(_, p)| p.len()).map_or(0, |(i, _)| i.min(9) as u8);
            ("PrismRotation", Function::PrismAngle(n), Function::PrismRotation(n))
        } else {
            return vec![];
        };
        let mut out = vec![];
        let shake = caps.iter().filter(|c| c.kind == "WheelShake" && c.j["slotNumber"].is_null()).max_by_key(|c| c.len())
            .map(|c| range(c.from, c.to, Some("shaking".into()), shakes(c)));
        if !has(kind) {
            // Nothing else on this channel, so it says when to rest.
            let Some(r) = shake else { return vec![] };
            let v = default_of(f.j);
            let rest = caps.iter().find(|c| c.kind == "NoFunction" || c.kind == "WheelSlot").map_or((v, v), |c| (c.from, c.to));
            let Function::GoboRotation(n) = rotation else { return vec![] };
            return vec![(Function::GoboShake(n), vec![range(rest.0, rest.1, Some("stopped".into()), None), r])];
        }
        let degrees = |a: Amount| if let Amount::Degrees(d) = a { d } else { a.size() * 360.0 };
        let angles = caps.iter().filter(|c| c.kind == kind && c.len() > 1).filter_map(|c| {
            let (a, b) = span(c.j, "angle").map(|(a, b)| (degrees(a), degrees(b)))?;
            (a != b).then(|| range(c.from, c.to, None, Some((a, b))))
        }).max_by_key(|r| r.to - r.from);
        let (mut stop, mut turns) = turns(caps, kind, 2.0);
        // The first range of a direction is the one in use.
        turns.sort_by_key(|r| std::cmp::Reverse(r.to - r.from));
        if stop.is_none() && angles.is_none() {
            let v = default_of(f.j);
            stop = Some((v, v));
        }
        // Before the turning, which would hold the channel still.
        if let (Some(r), Function::GoboRotation(n)) = (shake, &rotation) {
            out.push((Function::GoboShake(*n), vec![r]));
        }
        out.extend(angles.map(|r| (angle, vec![r])));
        if !turns.is_empty() {
            let mut ranges: Vec<DmxRange> = stop.map(|(a, b)| range(a, b, Some("stopped".into()), None)).into_iter().collect();
            ranges.extend(turns);
            out.push((rotation, ranges));
        }
        out
    }
}

/// Turns per second and where they stop. Files that only say "fast" get
/// `usual` for it.
fn turns(caps: &[Cap], kind: &str, usual: f64) -> (Option<(u8, u8)>, Vec<DmxRange>) {
    let speed = |a: Amount| if let Amount::Share(s) = a { s * usual } else { a.size() };
    let mut stop = None;
    let mut turns: Vec<DmxRange> = vec![];
    for c in caps {
        let Some((a, b)) = span(c.j, "speed").filter(|_| c.kind == kind).map(|(a, b)| (speed(a), speed(b))) else {
            if c.kind == "NoFunction" {
                stop.get_or_insert((c.from, c.to));
            }
            continue;
        };
        let way = |v: f64| Some(if v > 0.0 { "rotatingCW" } else { "rotatingCCW" }.to_string());
        if a == 0.0 && b == 0.0 {
            stop = Some((c.from, c.to));
        } else if a * b < 0.0 {
            // From one way over a stop to the other.
            let still = (c.from as f64 + c.len() as f64 * a / (a - b)).round() as u8;
            stop = Some((still, still));
            turns.push(range(c.from, still, way(a), Some((a.abs(), 0.0))));
            turns.push(range(still, c.to, way(b), Some((0.0, b.abs()))));
        } else {
            turns.push(range(c.from, c.to, way(a + b), Some((a.abs(), b.abs()))));
        }
    }
    (stop, turns)
}

/// Shakes per second over a range, if the file says so.
fn shakes(c: &Cap) -> Option<(f64, f64)> {
    let speed = |a: Amount| if let Amount::Share(s) = a { s.abs() * SHAKES } else { a.size().abs() };
    span(c.j, "shakeSpeed").map(|(a, b)| (speed(a), speed(b)))
}

/// What the rest of a mode can do.
struct About {
    mixes: bool,
    shutter: bool,
    dims: bool,
    zoom: (f64, f64),
    /// Names of the channels that put a prism in.
    prisms: Vec<String>,
}

const FINE: [(Function, Function); 6] = [
    (Function::DimmerFine, Function::Dimmer), (Function::PanFine, Function::Pan), (Function::TiltFine, Function::Tilt),
    (Function::ZoomFine, Function::Zoom), (Function::FocusFine, Function::Focus), (Function::IrisFine, Function::Iris),
];

/// The number of a wheel, the same wherever it is named.
fn number(wheels: &mut BTreeMap<String, u8>, kind: char, name: &str) -> u8 {
    let n = count(wheels, kind);
    *wheels.entry(format!("{kind}{name}")).or_insert(n)
}

/// A channel that puts prisms into the beam.
fn prism(f: &Slot, caps: &[Cap], about: &About) -> Option<(Function, Vec<DmxRange>)> {
    let list: Vec<&Cap> = caps.iter().filter(|c| c.kind == "Prism").collect();
    if list.is_empty() {
        return None;
    }
    let v = default_of(f.j);
    let rest = caps.iter().find(|c| c.kind == "NoFunction").map_or((v, v), |c| (c.from, c.to));
    let mut ranges = vec![range(rest.0, rest.1, None, None)];
    for c in &list {
        let name = match c.j["comment"].as_str().map(str::trim).filter(|s| !s.is_empty()) {
            Some(s) => s.to_string(),
            None if list.len() == 1 => "Prism".into(),
            None => format!("Prism {}", ranges.len()),
        };
        if !ranges.iter().any(|r| r.state.as_ref() == Some(&name)) {
            ranges.push(range(c.from, c.to, Some(name), None));
        }
    }
    let n = about.prisms.iter().position(|p| *p == f.name.to_lowercase()).unwrap_or(0).min(9) as u8;
    Some((Function::Prism(n), ranges))
}

fn count(wheels: &BTreeMap<String, u8>, kind: char) -> u8 {
    wheels.keys().filter(|k| k.starts_with(kind)).count().min(9) as u8
}

fn rest(offset: u16, value: u8) -> Channel {
    Channel { offset, function: Function::Unsupported("Fixed".into()), beams: vec![], ranges: vec![range(value, value, None, None)], when: None }
}

fn off(c: &Cap) -> bool {
    match c.kind {
        "Intensity" => span(c.j, "brightness").is_some_and(|(a, b)| a.size() == 0.0 && b.size() == 0.0),
        "ShutterStrobe" => c.j["shutterEffect"] == "Closed",
        _ => false,
    }
}

/// Where a slider begins and ends.
fn level(c: &Cap, key: &str) -> (u8, u8) {
    let (a, b) = span(c.j, key).map_or((0.0, 1.0), |(a, b)| (a.size(), b.size()));
    if a > b { (c.to, c.from) } else { (c.from, c.to) }
}

/// Values that go from slow to fast.
fn paced(c: &Cap, state: &str) -> DmxRange {
    let speed = span(c.j, "speed");
    let hertz = match speed {
        Some((Amount::Hertz(a), Amount::Hertz(b))) if a != b => Some((a, b)),
        _ => None,
    };
    // Nobody counts what comes at random: there, slow has to come first.
    let backwards = (hertz.is_none() || random_shutter(state)) && speed.is_some_and(|(a, b)| a.size() > b.size());
    if backwards { range(c.to, c.from, Some(state.into()), hertz.map(|(a, b)| (b, a))) } else { range(c.from, c.to, Some(state.into()), hertz) }
}

/// The slider first, for that is where the light rests. Then its pulses.
fn frost(caps: &[Cap]) -> Option<Vec<DmxRange>> {
    let slider = caps.iter().filter(|c| c.kind == "Frost" && c.len() > 1).max_by_key(|c| c.len()).map(|c| {
        let (from, to) = level(c, "frostIntensity");
        range(from, to, None, None)
    });
    let pulses: Vec<DmxRange> = caps.iter().filter(|c| c.kind == "FrostEffect").filter_map(|c| {
        // The library has free text there.
        let name = c.j["effectName"].as_str()?.to_lowercase();
        let has = |words: [&str; 3]| words.iter().any(|w| name.contains(w));
        let state = match name.contains("random") {
            true => return None,
            _ if has(["opening", "ramp up", "rising"]) => "pulseIncreasing",
            _ if has(["closing", "ramp down", "falling"]) => "pulseDecreasing",
            _ => return None,
        };
        Some(paced(c, state))
    }).collect();
    let rest = || caps.iter().find(|c| c.kind == "NoFunction").map(|c| range(c.from, c.to, Some("off".into()), None));
    let first = slider.or_else(|| rest().filter(|_| !pulses.is_empty()))?;
    Some(std::iter::once(first).chain(pulses).collect())
}

fn shutter(caps: &[Cap], default: u8, about: &About) -> Option<Vec<DmxRange>> {
    let (mut open, mut closed, mut more) = (vec![], vec![], vec![]);
    let mut spare = None;
    for c in caps {
        let effect = match c.kind {
            "ShutterStrobe" => c.j["shutterEffect"].as_str().unwrap_or(""),
            "StrobeSpeed" => "Strobe",
            "NoFunction" => {
                spare.get_or_insert(range(c.from, c.to, Some("open".into()), None));
                continue;
            }
            _ => continue,
        };
        if c.j["soundControlled"] == true {
            continue;
        }
        let random = (c.j["randomTiming"] == true) as usize;
        let state = match effect {
            "Open" => {
                open.push(range(c.from, c.to, Some("open".into()), None));
                continue;
            }
            "Closed" => {
                closed.push(range(c.from, c.to, Some("closed".into()), None));
                continue;
            }
            "Strobe" => ["strobe", "randomStrobe"][random],
            "RampUp" => ["pulseOpening", "randomPulseOpening"][random],
            "RampDown" => ["pulseClosing", "randomPulseClosing"][random],
            "Pulse" | "RampUpDown" => ["pulseAlternating", "randomPulseAlternating"][random],
            "Burst" => ["burstPulse", "randomBurstPulse"][random],
            "Lightning" => "lightningStrobe",
            _ => continue,
        };
        more.push(paced(c, state));
    }
    if open.is_empty() {
        open.extend(spare);
    }
    if open.is_empty() && !more.is_empty() {
        // Strobe only: its slow end is as near to open as it gets.
        open.push(range(default, default, Some("open".into()), None));
    }
    // The first range is where the shutter rests. A light with another way to
    // go dark rests open; otherwise the shutter keeps it dark.
    if !about.dims {
        std::mem::swap(&mut open, &mut closed);
    }
    open.extend(closed);
    open.extend(more);
    (!open.is_empty()).then_some(open)
}

/// What a file from the library's website holds.
#[derive(Default)]
pub struct Found {
    pub types: Vec<Profile>,
    /// Lights that could not be read, and why.
    pub problems: Vec<String>,
}

/// More than any real light type needs.
const LARGEST: u64 = 8 << 20;

/// Reads one light type, or a zip file of them. A GDTF file is a zip file too.
pub fn read(bytes: &[u8]) -> Result<Found, String> {
    if !bytes.starts_with(b"PK") {
        return import(bytes, None).map(|p| Found { types: vec![p], problems: vec![] });
    }
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(bytes)).map_err(|e| format!("cannot open the zip file: {e}"))?;
    let mut files: Vec<(String, Vec<u8>)> = vec![];
    let mut out = Found::default();
    for i in 0..zip.len().min(20_000) {
        let Ok(f) = zip.by_index(i) else { continue };
        let Ok(name) = f.name().map(|n| n.to_string()) else { continue };
        // macOS adds a shadow of every file.
        if name == "description.xml" {
            drop(f);
            return gdtf::read(bytes).map(|l| Found { types: vec![l.profile], problems: vec![] });
        }
        let inner = name.to_lowercase().ends_with(".gdtf");
        if !(name.ends_with(".json") || inner) || name.contains("__MACOSX") {
            continue;
        }
        let mut data = vec![];
        if inner {
            if f.take(4 * LARGEST).read_to_end(&mut data).is_ok() {
                match gdtf::read(&data) {
                    Ok(l) => out.types.push(l.profile),
                    Err(e) => out.problems.push(format!("{name}: {e}")),
                }
            }
            continue;
        }
        if f.take(LARGEST).read_to_end(&mut data).is_ok() {
            files.push((name, data));
        }
    }
    let makers: Json = files.iter().find(|f| f.0.ends_with("manufacturers.json"))
        .and_then(|f| serde_json::from_slice(&f.1).ok()).unwrap_or_default();
    for (name, data) in files.iter().filter(|f| is_light_type(&f.1)) {
        // maker/light.json
        let folder = name.rsplit('/').nth(1);
        let key = serde_json::from_slice::<Json>(data).ok().and_then(|j| j["manufacturerKey"].as_str().map(String::from)).or(folder.map(String::from));
        match import(data, key.as_deref()) {
            Ok(mut p) => {
                if let Some(m) = key.and_then(|k| makers[k]["name"].as_str()) {
                    p.manufacturer = m.into();
                }
                out.types.push(p);
            }
            Err(e) => out.problems.push(format!("{name}: {e}")),
        }
    }
    if out.types.is_empty() && out.problems.is_empty() {
        return Err("there are no light types in this zip file".into());
    }
    Ok(out)
}
