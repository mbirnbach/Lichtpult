//! JSON views of the show for the UI and for AI clients.

use std::sync::Arc;
use lichtpult_core::{feature::{FadePart, FEATURES}, render::{pulses, random_shutter, PULSES, SHAKES}, effect::Kind, modify::MODIFIERS, motion::{Curve, FADES}, stage::Thing, *};
use serde_json::{json, Value as Json};
use std::collections::{BTreeMap, BTreeSet};
use uuid::Uuid;

pub fn has(show: &Show, f: &Fixture, want: impl Fn(&Function) -> bool) -> bool {
    show.mode(f).is_some_and(|(_, m)| m.channels.iter().any(|c| want(&c.function)))
}

pub fn physical(show: &Show, f: &Fixture, want: Function) -> Option<(f64, f64)> {
    show.mode(f)?.1.channels.iter().find(|c| c.function == want)?.ranges.first()?.physical
}

pub fn states(show: &Show, f: &Fixture, want: Function) -> Vec<String> {
    show.mode(f).into_iter()
        .flat_map(|(_, m)| m.channels.iter())
        .filter(|c| c.function == want)
        .flat_map(|c| c.ranges.iter().filter_map(|r| r.state.clone()))
        .collect()
}

/// The words for one wheel that puts something into the beam.
pub struct Wheel {
    /// What is in the beam, how fast it turns, to which angle it is turned,
    /// how fast it shakes, how fast the whole wheel turns, how fast it
    /// swings to and fro.
    pub keys: [&'static str; 6],
    pub label: &'static str,
    pub gobo: bool,
    pub n: u8,
}

const fn wheel(gobo: bool, n: u8, label: &'static str, keys: [&'static str; 6]) -> Wheel {
    Wheel { keys, label, gobo, n }
}

pub const WHEELS: [Wheel; 5] = [
    wheel(true, 0, "Gobos", ["gobo", "gobo_spin", "gobo_angle", "gobo_shake", "gobo_wheel_spin", "gobo_bounce"]),
    wheel(true, 1, "Second gobo wheel", ["gobo2", "gobo2_spin", "gobo2_angle", "gobo2_shake", "gobo2_wheel_spin", "gobo2_bounce"]),
    wheel(true, 2, "Third gobo wheel", ["gobo3", "gobo3_spin", "gobo3_angle", "gobo3_shake", "gobo3_wheel_spin", "gobo3_bounce"]),
    wheel(false, 0, "Prism", ["prism", "prism_spin", "prism_angle", "prism_shake", "prism_wheel_spin", "prism_bounce"]),
    wheel(false, 1, "Second prism", ["prism2", "prism2_spin", "prism2_angle", "prism2_shake", "prism2_wheel_spin", "prism2_bounce"]),
];

/// What a wheel does now. A light without a value there is open and still.
#[derive(Clone, Debug, PartialEq)]
pub struct Turned {
    pub what: String,
    /// Turns per second, to the left below 0.
    pub spin: f64,
    pub angle: Option<f64>,
    /// Turns per second while swinging to and fro.
    pub bounce: f64,
    /// Shakes per second.
    pub shake: f64,
    /// Turns per second of the whole wheel, one gobo after the other.
    pub wheel: f64,
}

impl Wheel {
    fn function(&self) -> Function {
        if self.gobo { Function::Gobo(self.n) } else { Function::Prism(self.n) }
    }

    fn rotation(&self) -> Function {
        if self.gobo { Function::GoboRotation(self.n) } else { Function::PrismRotation(self.n) }
    }

    fn prop(&self, what: &str) -> Prop {
        Prop::Other(format!("{}{what}{}", if self.gobo { "gobo" } else { "prism" }, self.n + 1))
    }

    fn slot(&self) -> Prop {
        if self.gobo { Prop::Gobo(self.n) } else { self.prop("Type") }
    }

    /// "open" and everything else once.
    fn choices(&self, show: &Show, f: &Fixture) -> Vec<String> {
        if !has(show, f, |x| *x == self.function()) {
            return vec![];
        }
        let mut out = vec!["open".to_string()];
        for s in states(show, f, self.function()) {
            if !out.contains(&s) && !s.starts_with("shake:") && !s.starts_with("cycle") {
                out.push(s);
            }
        }
        out
    }

    /// Fastest turns to the left and right per second.
    fn spins(&self, show: &Show, f: &Fixture) -> Option<(f64, f64)> {
        let (_, m) = show.mode(f)?;
        let ranges = &m.channels.iter().find(|c| c.function == self.rotation())?.ranges;
        let top = |s: &str| ranges.iter().find(|r| r.state.as_deref() == Some(s)).map_or(0.0, |r| r.physical.map_or(2.0, |(a, b)| a.max(b)));
        Some((-top("rotatingCCW"), top("rotatingCW"))).filter(|r| r.0 < r.1)
    }

    /// Fastest swing to and fro. Lights that cannot do it alone need both directions.
    fn bounces(&self, show: &Show, f: &Fixture) -> Option<f64> {
        let (_, m) = show.mode(f)?;
        let own = m.channels.iter().find(|c| c.function == self.rotation())?.ranges.iter().find(|r| r.state.as_deref() == Some("bouncing"));
        match own {
            Some(r) => Some(r.physical.map_or(2.0, |(a, b)| a.max(b))),
            None => self.spins(show, f).map(|(l, r)| r.min(-l)),
        }.filter(|m| *m > 0.0)
    }

    fn angles(&self, show: &Show, f: &Fixture) -> Option<(f64, f64)> {
        let want = if self.gobo { Function::GoboAngle(self.n) } else { Function::PrismAngle(self.n) };
        has(show, f, |x| *x == want).then(|| physical(show, f, want).map_or((0.0, 360.0), |(a, b)| (a.min(b), a.max(b))))
    }

    /// Most shakes per second.
    fn shakes(&self, show: &Show, f: &Fixture) -> Option<f64> {
        let (_, m) = show.mode(f).filter(|_| self.gobo)?;
        m.channels.iter().filter(|c| c.function == self.function() || c.function == Function::GoboShake(self.n)).flat_map(|c| &c.ranges)
            .filter(|r| r.state.as_deref().is_some_and(|s| s == "shaking" || s.starts_with("shake:")))
            .map(|r| r.physical.map_or(SHAKES, |(a, b)| a.max(b))).filter(|m| *m > 0.0).reduce(f64::max)
    }

    pub fn now(&self, p: &Props) -> Turned {
        let state = |k: Prop| match p.get(&k) { Some(Value::State(s)) => s.as_str(), _ => "" };
        let num = |k: Prop| p.get(&k).and_then(Value::num);
        let mode = state(self.prop("RotationMode"));
        let speed = num(self.prop("RotationSpeed")).unwrap_or(0.0);
        let what = state(self.slot());
        Turned {
            what: if what.is_empty() || what.starts_with("cycle") { "open".into() } else { what.into() },
            spin: match mode { "rotatingCW" => speed, "rotatingCCW" => -speed, _ => 0.0 },
            bounce: if mode == "bouncing" { speed } else { 0.0 },
            angle: num(self.prop("Angle")).filter(|_| mode == "indexed"),
            shake: if state(self.prop("ShakeMode")) == "shaking" { num(self.prop("ShakeSpeed")).unwrap_or(1.0) } else { 0.0 },
            wheel: turning(what, num(self.prop("CycleSpeed"))),
        }
    }
}

/// Signed turns per second of a wheel in this state.
fn turning(state: &str, speed: Option<f64>) -> f64 {
    // Imports may only say that it turns.
    let speed = speed.unwrap_or(0.5);
    if state.ends_with("CCW") { -speed } else if state.ends_with("CW") { speed } else { 0.0 }
}

/// Fastest turns of a whole wheel to the left and right per second.
fn wheel_spins(show: &Show, f: &Fixture, wheel: Function, word: &str) -> Option<(f64, f64)> {
    let (_, m) = show.mode(f)?;
    let ranges = &m.channels.iter().find(|c| c.function == wheel)?.ranges;
    let top = |way: &str| ranges.iter().find(|r| r.state.as_deref().is_some_and(|s| s.strip_prefix(word) == Some(way)))
        .map_or(0.0, |r| r.physical.map_or(1.0, |(a, b)| a.max(b)));
    Some((-top("CCW"), top("CW"))).filter(|r| r.0 < r.1)
}

/// How fast the colour wheel turns now.
pub fn color_spin(p: &Props) -> f64 {
    let speed = p.get(&Prop::Other("rainbowSpeed1".into())).and_then(Value::num);
    match p.get(&Prop::ColorWheel(0)) {
        Some(Value::State(s)) if s.starts_with("rainbow") => turning(s, speed),
        _ => 0.0,
    }
}

/// A gobo or prism in words people read.
pub fn wheel_name(state: &str) -> String {
    let Some(name) = state.strip_prefix("builtin.") else {
        return match state.strip_prefix("prism").map(str::parse::<u8>) {
            Some(Ok(n)) => format!("{n}-facet"),
            _ if state == "open" => "Open".into(),
            _ => state.into(),
        };
    };
    let words: Vec<&str> = name.split('_').map(|w| w.trim_end_matches(|c: char| c.is_ascii_digit())).filter(|w| !w.is_empty()).collect();
    let mut c = words.join(" ");
    if let Some(first) = c.get_mut(..1) {
        first.make_ascii_uppercase();
    }
    c
}

/// Extra light sources beside red, green and blue: key, value, name in a
/// light type, and what people read.
pub const EMITTERS: [(&str, Prop, &str, &str); 5] = [
    ("warm_white", Prop::WarmWhite, "WarmWhite", "Warm white"),
    ("cool_white", Prop::CoolWhite, "CoolWhite", "Cool white"),
    ("amber", Prop::Amber, "Amber", "Amber"),
    ("lime", Prop::Lime, "Lime", "Lime"),
    ("uv", Prop::Ultraviolet, "Ultraviolet", "UV"),
];

/// Not one of [`EMITTERS`].
fn colored(x: &Function) -> bool {
    matches!(x, Function::Color(c) if !EMITTERS.iter().any(|e| e.2 == c))
}

fn mixes(show: &Show, f: &Fixture) -> bool {
    has(show, f, |x| matches!(x, Function::Color(c) if matches!(c.as_str(), "Red" | "Cyan")))
}

/// Warmest and coldest white in Kelvin. Lights without a channel for it mix
/// it from their colours.
fn whites(show: &Show, f: &Fixture) -> Option<(f64, f64)> {
    if has(show, f, |x| *x == Function::ColorTemperature) {
        return Some(physical(show, f, Function::ColorTemperature).map_or((2700.0, 6500.0), |(a, b)| (a.min(b), a.max(b))));
    }
    mixes(show, f).then_some((2000.0, 10000.0))
}

/// What can be set on a fixture, in the words `set_fixtures` takes.
pub fn controls(show: &Show, f: &Fixture) -> Json {
    let mut c = serde_json::Map::new();
    let mut put = |k: &str, v: Json| drop(c.insert(k.into(), v));
    let level = json!("0..1");
    // Lamps without a dimmer channel are dimmed through their colours.
    if has(show, f, |x| matches!(x, Function::Dimmer | Function::Color(_))) {
        put("dimmer", level.clone());
    }
    if has(show, f, colored) {
        put("color", json!("any, as #rrggbb"));
    } else if has(show, f, |x| matches!(x, Function::ColorWheel(_))) {
        put("color", json!({ "wheel": states(show, f, Function::ColorWheel(0)).into_iter().filter(|s| !s.starts_with("rainbow")).collect::<Vec<_>>() }));
    }
    for (key, _, name, _) in EMITTERS {
        if has(show, f, |x| matches!(x, Function::Color(c) if c == name)) {
            put(key, level.clone());
        }
    }
    if let Some((lo, hi)) = whites(show, f) {
        put("color_temperature", json!({ "kelvin": [lo, hi] }));
    }
    if has(show, f, |x| *x == Function::GreenSaturation) {
        put("green", json!("-1..1"));
    }
    if has(show, f, |x| *x == Function::XfadeToColor) {
        put("white_to_color", level.clone());
    }
    if let Some((lo, hi)) = wheel_spins(show, f, Function::ColorWheel(0), "rainbow") {
        put("color_spin", json!({ "turns_per_second": [lo, hi] }));
    }
    if let Some((p, _)) = show.mode(f) {
        if has(show, f, |x| *x == Function::Pan) {
            put("pan", json!({ "degrees": [-p.pan_range / 2.0, p.pan_range / 2.0] }));
        }
        if has(show, f, |x| *x == Function::Tilt) {
            put("tilt", json!({ "degrees": [-p.tilt_range / 2.0, p.tilt_range / 2.0] }));
        }
    }
    if let Some((a, b)) = physical(show, f, Function::Zoom) {
        put("zoom", json!({ "degrees": [a.min(b), a.max(b)] }));
    }
    for (name, func) in [("focus", Function::Focus), ("iris", Function::Iris), ("frost", Function::Frost), ("fog", Function::Fog)] {
        if has(show, f, |x| *x == func) {
            put(name, level.clone());
        }
    }
    let frost = frost_ways(show, f);
    if frost.len() > 1 {
        put("frost_pulse", json!(frost));
        put("frost_pulse_hz", json!({ "hertz": beats(show, f, Function::Frost) }));
    }
    let shutter = states(show, f, Function::Shutter);
    if !shutter.is_empty() {
        if shutter.iter().any(|s| steady_pulse(s)) {
            put("pulse_hz", json!({ "hertz": beats(show, f, Function::Shutter) }));
        }
        if shutter.iter().any(|s| random_shutter(s)) {
            put("random_speed", level.clone());
        }
        if shutter.iter().any(|s| s == "strobe") {
            put("strobe_hz", json!("0 is off"));
        }
        put("shutter", json!(shutter));
    }
    if states(show, f, Function::MoveSpeed).iter().any(|s| s == "vector") {
        put("move_speed", level.clone());
    }
    for w in &WHEELS {
        let choices = w.choices(show, f);
        if choices.is_empty() {
            continue;
        }
        put(w.keys[0], json!(choices));
        if let Some((lo, hi)) = w.spins(show, f) {
            put(w.keys[1], json!({ "turns_per_second": [lo, hi] }));
        }
        if let Some((lo, hi)) = w.angles(show, f) {
            put(w.keys[2], json!({ "degrees": [lo, hi] }));
        }
        if let Some(hi) = w.bounces(show, f) {
            put(w.keys[5], json!({ "turns_per_second": [0.0, hi] }));
        }
        if let Some(hi) = w.shakes(show, f) {
            put(w.keys[3], json!({ "shakes_per_second": [0.0, hi] }));
        }
        if let Some((lo, hi)) = w.gobo.then(|| wheel_spins(show, f, w.function(), "cycle")).flatten() {
            put(w.keys[4], json!({ "turns_per_second": [lo, hi] }));
        }
    }
    let own: serde_json::Map<String, Json> = show.own_settings(f).into_iter().map(|s| {
        if s.choices.is_empty() {
            return (s.name, json!("0..1"));
        }
        let more: Vec<&String> = s.choices.iter().filter(|c| c.1).map(|c| &c.0).collect();
        let mut v = json!({ "choices": s.choices.iter().map(|c| &c.0).collect::<Vec<_>>() });
        if more.len() == s.choices.len() {
            v["level"] = json!("0..1");
        } else if !more.is_empty() {
            v["level_for"] = json!(more);
        }
        (s.name, v)
    }).collect();
    if !own.is_empty() {
        put("own", own.into());
    }
    Json::Object(c)
}

pub fn rgb(s: &str) -> Option<[f64; 3]> {
    let s = s.split('/').next()?.strip_prefix('#')?;
    let n = u32::from_str_radix(s, 16).ok().filter(|_| s.len() == 6)?;
    Some([16, 8, 0].map(|b| ((n >> b) & 255) as f64 / 255.0))
}

pub fn hex(c: [f64; 3]) -> String {
    let [r, g, b] = c.map(|v| (v.clamp(0.0, 1.0) * 255.0).round() as u8);
    format!("#{r:02x}{g:02x}{b:02x}")
}

pub fn color_of(p: &Props) -> Option<String> {
    p.iter().find_map(|(k, v)| match (k, v) {
        (Prop::Color, Value::Rgb(c)) => Some(hex(*c)),
        (Prop::ColorWheel(_), Value::State(s)) if rgb(s).is_some() => Some(s.split('/').next()?.into()),
        _ => None,
    })
}

fn steady_pulse(state: &str) -> bool {
    pulses(state) && !random_shutter(state)
}

/// How the frost of a light can move: standing still first. One or none if it cannot.
fn frost_ways(show: &Show, f: &Fixture) -> Vec<String> {
    let mut out = vec!["linear".to_string()];
    out.extend(states(show, f, Function::Frost).into_iter().filter(|s| pulses(s)));
    out
}

/// Pulses per second a light can do, from slow to fast.
fn beats(show: &Show, f: &Fixture, func: Function) -> (f64, f64) {
    let ranges = show.mode(f).into_iter().flat_map(|(_, m)| &m.channels).filter(|c| c.function == func).flat_map(|c| &c.ranges);
    ranges.filter(|r| r.state.as_deref().is_some_and(steady_pulse)).map(|r| r.physical.unwrap_or(PULSES))
        .map(|(a, b)| (a.min(b), a.max(b))).reduce(|x, y| (x.0.min(y.0), x.1.max(y.1))).unwrap_or(PULSES)
}

/// Checks and converts values from a client. `color` works on every fixture
/// that has colours: wheels take the nearest one they have.
pub fn parse_values(show: &Show, f: &Fixture, values: &BTreeMap<String, Json>) -> Result<Props, String> {
    parse_values_on(show, f, values, &Props::new())
}

/// The same for a light that shows `now`: a new speed goes to the way it
/// flashes already, or else to the first one that has such a speed.
pub fn parse_values_on(show: &Show, f: &Fixture, values: &BTreeMap<String, Json>, now: &Props) -> Result<Props, String> {
    let keep = |key: &str, prop: &Prop, all: &[String], fits: &dyn Fn(&str) -> bool| -> Option<String> {
        let now = match now.get(prop) { Some(Value::State(s)) => Some(s.as_str()), _ => None };
        [values.get(key).and_then(|v| v.as_str()), now].into_iter().flatten().find(|s| fits(s) && all.iter().any(|a| a == s))
            .or_else(|| all.iter().map(String::as_str).find(|s| fits(s))).map(String::from)
    };
    let mut out = Props::new();
    let allowed = controls(show, f);
    for (key, v) in values {
        if allowed.get(key).is_none() {
            let can: Vec<_> = allowed.as_object().into_iter().flatten().map(|(k, _)| k.as_str()).collect();
            return Err(format!("{} has no \"{key}\"; it has: {}", f.name, can.join(", ")));
        }
        let num = |lo: f64, hi: f64| match v.as_f64() {
            Some(n) if (lo..=hi).contains(&n) => Ok(Value::Num(n)),
            _ => Err(format!("{key} of {} must be a number from {lo} to {hi}", f.name)),
        };
        let half = |tilt: bool| show.mode(f).map_or(0.0, |(p, _)| if tilt { p.tilt_range } else { p.pan_range } / 2.0);
        let state = |func: Function| match v.as_str() {
            Some(s) if states(show, f, func.clone()).iter().any(|x| x == s) => Ok(Value::State(s.into())),
            _ => Err(format!("{key} of {} must be one of: {}", f.name, states(show, f, func).join(", "))),
        };
        match key.as_str() {
            "dimmer" => drop(out.insert(Prop::Dimmer, num(0.0, 1.0)?)),
            "color" => {
                let c = v.as_str().and_then(rgb).ok_or("color must look like #ff8800")?;
                if has(show, f, colored) {
                    out.insert(Prop::Color, Value::Rgb(c));
                } else {
                    // Between two slots there are two colours at once.
                    let whole = v.as_str().filter(|s| states(show, f, Function::ColorWheel(0)).iter().any(|w| w == s));
                    out.insert(Prop::ColorWheel(0), Value::State(whole.map_or(hex(c), String::from)));
                }
            }
            "color_temperature" => {
                let (lo, hi) = whites(show, f).unwrap_or_default();
                let kelvin = num(lo, hi)?;
                if has(show, f, |x| *x == Function::ColorTemperature) {
                    out.insert(Prop::ColorTemperature, kelvin);
                } else if values.contains_key("color") {
                    return Err(format!("{} mixes its white from its colours, so give either color or color_temperature", f.name));
                } else {
                    out.insert(Prop::Color, Value::Rgb(lichtpult_core::modify::white(kelvin.num().unwrap_or(5600.0))));
                }
            }
            "green" => drop(out.insert(Prop::GreenSaturation, num(-1.0, 1.0)?)),
            "white_to_color" => drop(out.insert(Prop::XfadeToColor, num(0.0, 1.0)?)),
            "color_spin" => {
                let (lo, hi) = wheel_spins(show, f, Function::ColorWheel(0), "rainbow").unwrap_or_default();
                let turns = num(lo, hi)?.num().unwrap_or(0.0);
                if turns != 0.0 {
                    if values.contains_key("color") && allowed["color"]["wheel"].is_array() {
                        return Err("color_spin runs through all colours, so leave color out".into());
                    }
                    out.insert(Prop::ColorWheel(0), Value::State(if turns > 0.0 { "rainbowCW" } else { "rainbowCCW" }.into()));
                    out.insert(Prop::Other("rainbowSpeed1".into()), Value::Num(turns.abs()));
                } else {
                    out.entry(Prop::ColorWheel(0)).or_insert(Value::State("open".into()));
                }
            }
            "pan" => drop(out.insert(Prop::Pan, num(-half(false), half(false))?)),
            "tilt" => drop(out.insert(Prop::Tilt, num(-half(true), half(true))?)),
            "zoom" => {
                let (a, b) = physical(show, f, Function::Zoom).unwrap_or((0.0, 0.0));
                out.insert(Prop::Zoom, num(a.min(b), a.max(b))?);
            }
            "focus" => drop(out.insert(Prop::Focus, num(0.0, 1.0)?)),
            "iris" => drop(out.insert(Prop::Iris, num(0.0, 1.0)?)),
            "frost" => {
                out.insert(Prop::Frost, num(0.0, 1.0)?);
                // A slider ends a pulse, and an "on" from elsewhere.
                if !states(show, f, Function::Frost).is_empty() {
                    out.entry(frost_state()).or_insert(Value::State("linear".into()));
                }
            }
            "frost_pulse" => {
                let can = frost_ways(show, f);
                let s = v.as_str().filter(|s| can.iter().any(|c| c == s)).ok_or_else(|| format!("{key} of {} must be one of: {}", f.name, can.join(", ")))?;
                out.insert(frost_state(), Value::State(s.into()));
            }
            "frost_pulse_hz" => {
                let (lo, hi) = beats(show, f, Function::Frost);
                out.insert(Prop::Other("frostPulseSpeed".into()), num(lo, hi)?);
                if let Some(s) = keep("frost_pulse", &frost_state(), &frost_ways(show, f), &pulses).filter(|_| !values.contains_key("frost_pulse")) {
                    out.insert(frost_state(), Value::State(s));
                }
            }
            "pulse_hz" => {
                let (lo, hi) = beats(show, f, Function::Shutter);
                out.insert(Prop::Other("shutterPulseSpeed".into()), num(lo, hi)?);
                if let Some(s) = keep("shutter", &Prop::Shutter, &states(show, f, Function::Shutter), &steady_pulse) {
                    out.insert(Prop::Shutter, Value::State(s));
                }
            }
            "random_speed" => {
                if let Some(s) = keep("shutter", &Prop::Shutter, &states(show, f, Function::Shutter), &random_shutter) {
                    out.insert(if pulses(&s) { Prop::Other("shutterPulseSpeed".into()) } else { Prop::StrobeSpeed }, num(0.0, 1.0)?);
                    out.insert(Prop::Shutter, Value::State(s));
                }
            }
            "fog" => drop(out.insert(Prop::Fog, num(0.0, 1.0)?)),
            "shutter" => drop(out.insert(Prop::Shutter, state(Function::Shutter)?)),
            "strobe_hz" => {
                let hz = num(0.0, 25.0)?;
                let on = hz.num() > Some(0.0);
                out.insert(Prop::Shutter, Value::State(if on { "strobe" } else { "open" }.into()));
                out.insert(Prop::StrobeSpeed, hz);
            }
            "move_speed" => {
                let v = num(0.0, 1.0)?;
                // At full speed a head follows as fast as it can.
                out.insert(Prop::Other("speedMode".into()), Value::State(if v.num() < Some(1.0) { "vector" } else { "tracking" }.into()));
                out.insert(Prop::Other("vectorSpeed".into()), v);
            }
            k if EMITTERS.iter().any(|e| e.0 == k) => {
                let prop = EMITTERS.iter().find(|e| e.0 == k).map(|e| e.1.clone());
                out.extend(prop.zip(Some(num(0.0, 1.0)?)));
            }
            "own" => out.extend(parse_own(show, f, v)?),
            _ => {
                let w = WHEELS.iter().find(|w| w.keys.contains(&key.as_str())).ok_or_else(|| format!("unknown value \"{key}\""))?;
                let mode = |s: &str| (w.prop("RotationMode"), Value::State(s.into()));
                if *key == w.keys[0] {
                    let can = w.choices(show, f);
                    let s = v.as_str().filter(|s| can.iter().any(|c| c == s)).ok_or_else(|| format!("{key} of {} must be one of: {}", f.name, can.join(", ")))?;
                    out.insert(w.slot(), Value::State(s.into()));
                } else if *key == w.keys[1] {
                    let (lo, hi) = w.spins(show, f).unwrap_or_default();
                    let turns = num(lo, hi)?.num().unwrap_or(0.0);
                    out.extend([mode(if turns > 0.0 { "rotatingCW" } else if turns < 0.0 { "rotatingCCW" } else { "stopped" })]);
                    out.insert(w.prop("RotationSpeed"), Value::Num(turns.abs()));
                } else if *key == w.keys[5] {
                    let turns = num(0.0, w.bounces(show, f).unwrap_or(0.0))?;
                    let on = turns.num() > Some(0.0);
                    if on && values.get(w.keys[1]).is_some_and(|v| v.as_f64() != Some(0.0)) {
                        return Err(format!("{key} turns both ways, so leave {} out", w.keys[1]));
                    }
                    if on || !values.contains_key(w.keys[1]) {
                        out.extend([mode(if on { "bouncing" } else { "stopped" })]);
                        out.insert(w.prop("RotationSpeed"), turns);
                    }
                } else if *key == w.keys[3] {
                    let hz = num(0.0, w.shakes(show, f).unwrap_or(0.0))?;
                    out.insert(w.prop("ShakeMode"), Value::State(if hz.num() > Some(0.0) { "shaking" } else { "stopped" }.into()));
                    out.insert(w.prop("ShakeSpeed"), hz);
                } else if *key == w.keys[4] {
                    let (lo, hi) = wheel_spins(show, f, w.function(), "cycle").unwrap_or_default();
                    let turns = num(lo, hi)?.num().unwrap_or(0.0);
                    if turns != 0.0 {
                        if values.contains_key(w.keys[0]) {
                            return Err(format!("{key} runs through all gobos, so leave {} out", w.keys[0]));
                        }
                        out.insert(w.slot(), Value::State(if turns > 0.0 { "cycleCW" } else { "cycleCCW" }.into()));
                        out.insert(w.prop("CycleSpeed"), Value::Num(turns.abs()));
                    } else if !values.contains_key(w.keys[0]) {
                        out.insert(w.slot(), Value::State("open".into()));
                    }
                } else {
                    if let Some(k) = [w.keys[1], w.keys[5]].into_iter().find(|k| values.get(*k).is_some_and(|v| v.as_f64() != Some(0.0))) {
                        return Err(format!("{key} holds still, so leave {k} out"));
                    }
                    let (lo, hi) = w.angles(show, f).unwrap_or_default();
                    out.insert(w.prop("Angle"), num(lo, hi)?);
                }
            }
        }
    }
    // Whichever comes first, an angle means holding still at it.
    for w in WHEELS.iter().filter(|w| values.contains_key(w.keys[2])) {
        out.insert(w.prop("RotationMode"), Value::State("indexed".into()));
    }
    // Idle fixtures have a closed shutter, so raising the dimmer alone would stay dark.
    let raised = out.get(&Prop::Dimmer).and_then(Value::num) > Some(0.0);
    if raised && allowed.get("shutter").is_some() {
        out.entry(Prop::Shutter).or_insert(Value::State("open".into()));
    }
    Ok(out)
}

/// Settings only this light has: a name of a choice, a number, both, or "off".
fn parse_own(show: &Show, f: &Fixture, v: &Json) -> Result<Props, String> {
    let settings = show.own_settings(f);
    let mut out = Props::new();
    for (key, v) in v.as_object().ok_or("own must be an object with names of settings, as in controls")? {
        let s = settings.iter().find(|s| s.name == *key).or(settings.iter().find(|s| s.name.eq_ignore_ascii_case(key))).ok_or_else(|| {
            format!("{} has no setting \"{key}\"; it has: {}", f.name, settings.iter().map(|s| s.name.as_str()).collect::<Vec<_>>().join(", "))
        })?;
        let level = |v: &Json| v.as_f64().filter(|n| (0.0..=1.0).contains(n)).map(Value::Num).ok_or_else(|| format!("{key} of {} must be a number from 0 to 1", f.name));
        let (choice, how) = if v.is_object() { (&v["choice"], &v["level"]) } else if v.is_number() && !s.choices.is_empty() { (&Json::Null, v) } else { (v, &Json::Null) };
        match choice {
            Json::Null if !how.is_null() && !s.choices.is_empty() => {}
            Json::String(c) if !s.choices.is_empty() || c == extra::OFF => {
                let known = s.choices.iter().find(|o| o.0 == *c).or(s.choices.iter().find(|o| o.0.eq_ignore_ascii_case(c)));
                let c = match known {
                    Some(k) => &k.0,
                    None if c == extra::OFF => c,
                    None => return Err(format!("{key} of {} must be off or one of: {}", f.name, s.choices.iter().map(|c| c.0.as_str()).collect::<Vec<_>>().join(", "))),
                };
                out.insert(extra::choice(&s.name), Value::State(c.clone()));
            }
            v if s.choices.is_empty() => drop(out.insert(extra::choice(&s.name), level(v)?)),
            _ => return Err(format!("{key} of {} needs the name of a choice", f.name)),
        }
        if !how.is_null() {
            out.insert(extra::amount(&s.name), level(how)?);
        }
    }
    Ok(out)
}

/// How fast a head moves, 0..1.
pub fn move_speed(p: &Props) -> f64 {
    match p.get(&Prop::Other("speedMode".into())) {
        Some(Value::State(s)) if s == "vector" => p.get(&Prop::Other("vectorSpeed".into())).and_then(Value::num).unwrap_or(0.0),
        _ => 1.0,
    }
}

fn frost_state() -> Prop {
    Prop::Other("frostState".into())
}

/// What a shutter or a frost does, in words people read.
pub fn shutter_name(state: &str) -> &str {
    match state {
        "closed" => "Closed",
        "open" => "Open",
        "strobe" => "Strobe",
        "syncStrobe" => "Strobe together",
        "randomSyncStrobe" => "Random strobe together",
        "randomStrobe" => "Random strobe",
        "lightningStrobe" => "Lightning",
        "pulseOpening" => "Pulse, opening",
        "pulseClosing" => "Pulse, closing",
        "pulseAlternating" => "Pulse, both ways",
        "burstPulse" => "Pulse, bursts",
        "randomPulseOpening" => "Random pulse, opening",
        "randomPulseClosing" => "Random pulse, closing",
        "randomPulseAlternating" => "Random pulse, both ways",
        "randomBurstPulse" => "Random bursts",
        "linear" => "No pulse",
        "pulseIncreasing" => "Pulse, rising",
        "pulseDecreasing" => "Pulse, falling",
        s => s,
    }
}

/// What a light has default values of its own for.
fn defaults_of(show: &Show, f: &Fixture) -> Vec<&'static str> {
    let Some(own) = show.defaults.get(&f.id) else { return vec![] };
    FEATURES.iter().filter(|x| !lichtpult_core::feature::part(own, &[x.0]).is_empty()).map(|x| x.1).collect()
}

/// Extent of the plan: (min x, max x, min y, max y).
fn extent(show: &Show) -> (f64, f64, f64, f64) {
    show.fixtures.iter().filter_map(|f| f.placement.as_ref())
        .flat_map(|p| std::iter::once((p.x, p.y)).chain(p.line.iter().copied()))
        .fold((f64::MAX, f64::MIN, f64::MAX, f64::MIN), |e, (x, y)| (e.0.min(x), e.1.max(x), e.2.min(y), e.3.max(y)))
}

fn share(v: f64, lo: f64, hi: f64) -> f64 {
    if hi > lo { (((v - lo) / (hi - lo)) * 1000.0).round() / 1000.0 } else { 0.5 }
}

fn round(v: f64) -> f64 {
    (v * 100.0).round() / 100.0
}

/// Light a beam gives, 0..1: its dimmer, unless the shutter is closed.
pub fn light(show: &Show, f: &Fixture, b: &Props) -> f64 {
    let shut = has(show, f, |x| *x == Function::Shutter)
        && !matches!(b.get(&Prop::Shutter), Some(Value::State(s)) if s != "closed");
    if shut { 0.0 } else { b.get(&Prop::Dimmer).and_then(Value::num).unwrap_or(0.0) }
}

/// The nearest number a light can do, by its entry in [`controls`].
pub fn within(can: &Json, n: f64) -> f64 {
    range(can).map_or(n, |(lo, hi)| n.clamp(lo, hi))
}

/// Both ends of a number, by its entry in [`controls`].
pub fn range(can: &Json) -> Option<(f64, f64)> {
    let range = ["degrees", "turns_per_second", "shakes_per_second", "kelvin", "hertz"].iter().map(|u| &can[*u]).find(|r| r.is_array());
    Some(match (range, can.as_str()) {
        (Some(r), _) => (r[0].as_f64()?, r[1].as_f64()?),
        (None, Some("-1..1")) => (-1.0, 1.0),
        (None, Some("0..1")) => (0.0, 1.0),
        (None, Some("0 is off")) => (0.0, 25.0),
        _ => return None,
    })
}

/// What can be spread over lights: key in [`controls`], name for people.
pub const SPREADS: [(&str, &str, Prop); 17] = [
    ("color", "Colour", Prop::Color), ("dimmer", "Dimmer", Prop::Dimmer), ("pan", "Pan", Prop::Pan), ("tilt", "Tilt", Prop::Tilt),
    ("zoom", "Zoom", Prop::Zoom), ("focus", "Focus", Prop::Focus), ("iris", "Iris", Prop::Iris), ("frost", "Frost", Prop::Frost), ("fog", "Fog", Prop::Fog),
    ("color_temperature", "Warm to cold", Prop::ColorTemperature), ("green", "Green", Prop::GreenSaturation), ("white_to_color", "White to colour", Prop::XfadeToColor),
    ("warm_white", "Warm white", Prop::WarmWhite), ("cool_white", "Cool white", Prop::CoolWhite), ("amber", "Amber", Prop::Amber), ("lime", "Lime", Prop::Lime), ("uv", "UV", Prop::Ultraviolet),
];

/// What a fader can move beside [`SPREADS`]: parts of the colour, speeds, and
/// what has choices, where the way of the fader is shared out among them.
pub const FADERS: [(&str, &str); 27] = [
    ("hue", "Hue"), ("saturation", "Saturation"), ("brightness", "Colour brightness"), ("color_wheel", "Colour wheel"), ("color_spin", "Colour wheel spin"),
    ("shutter", "Shutter"), ("strobe_hz", "Strobe"), ("pulse_hz", "Shutter pulses"), ("random_speed", "Random strobe speed"),
    ("frost_pulse", "Frost pulse"), ("frost_pulse_hz", "Frost pulse speed"), ("move_speed", "Movement speed"),
    ("gobo", "Gobo"), ("gobo_spin", "Gobo spin"), ("gobo_angle", "Gobo angle"), ("gobo_shake", "Gobo shake"), ("gobo2", "Second gobo"), ("gobo2_spin", "Second gobo spin"), ("gobo2_angle", "Second gobo angle"), ("gobo3", "Third gobo"),
    ("prism", "Prism"), ("prism_spin", "Prism spin"), ("prism_angle", "Prism angle"), ("prism2", "Second prism"), ("prism2_spin", "Second prism spin"), ("prism2_angle", "Second prism angle"),
    ("gobo_wheel_spin", "Gobo wheel spin"),
];

/// Properties with choices: a button can take the next one.
pub const CHOICES: [&str; 8] = ["frost_pulse", "color_wheel", "gobo", "gobo2", "gobo3", "prism", "prism2", "shutter"];

/// Which of [`SPREADS`] and [`FADERS`] a fader can move on some of these
/// lights, or on any light if there are none.
pub fn fader_keys(show: &Show, lights: &BTreeSet<Uuid>) -> Vec<&'static str> {
    let mut seen = BTreeSet::new();
    let kinds: Vec<&Fixture> = show.fixtures.iter().filter(|f| (lights.is_empty() || lights.contains(&f.id)) && seen.insert((f.profile, f.mode))).collect();
    let can: Vec<Json> = kinds.iter().map(|f| controls(show, f)).collect();
    let all = SPREADS.iter().map(|s| s.0).filter(|k| *k != "color").chain(FADERS.iter().map(|f| f.0));
    all.filter(|k| match k {
        _ if color_part(k).is_some() => can.iter().any(|c| !c["color"].is_null()),
        _ if CHOICES.contains(k) => kinds.iter().any(|f| choices(show, f, k).len() > 1),
        _ => can.iter().any(|c| range(&c[*k]).is_some()),
    }).collect()
}

/// The names of what a button can choose, by the first light that has it.
pub fn choice_names(show: &Show, lights: &BTreeSet<Uuid>, property: &str) -> Vec<String> {
    let all = show.fixtures.iter().filter(|f| lights.is_empty() || lights.contains(&f.id)).map(|f| choices(show, f, property)).find(|c| c.len() > 1);
    let name = |c: &String| if matches!(property, "shutter" | "frost_pulse") { shutter_name(c).to_string() } else { wheel_name(c) };
    all.unwrap_or_default().iter().map(name).collect()
}

pub fn property_name(key: &str) -> &str {
    SPREADS.iter().find(|s| s.0 == key).map(|s| s.1).or(FADERS.iter().find(|f| f.0 == key).map(|f| f.1)).unwrap_or(key)
}

/// One part of the colour circle: which of hue, saturation and brightness.
pub(crate) fn color_part(property: &str) -> Option<usize> {
    ["hue", "saturation", "brightness"].iter().position(|p| *p == property)
}

fn choice_slot(property: &str) -> Option<Prop> {
    match property {
        "color_wheel" => Some(Prop::ColorWheel(0)),
        "shutter" => Some(Prop::Shutter),
        "frost_pulse" => Some(frost_state()),
        _ => WHEELS.iter().find(|w| w.keys[0] == property).map(Wheel::slot),
    }
}

/// All a light can have there, in the order of its wheel. Empty for anything else.
pub(crate) fn choices(show: &Show, f: &Fixture, property: &str) -> Vec<String> {
    let all = match property {
        "color_wheel" => states(show, f, Function::ColorWheel(0)),
        "shutter" => states(show, f, Function::Shutter),
        "frost_pulse" => frost_ways(show, f),
        _ => return WHEELS.iter().find(|w| w.keys[0] == property).map_or(vec![], |w| w.choices(show, f)),
    };
    let mut out: Vec<String> = vec![];
    for s in all {
        if !s.starts_with("rainbow") && !out.contains(&s) {
            out.push(s);
        }
    }
    out
}

pub(crate) fn choose(property: &str, state: &str) -> Option<Props> {
    Some([(choice_slot(property)?, Value::State(state.into()))].into())
}

/// Which of the [`choices`] a light has now, counted from 0.
pub(crate) fn chosen(e: &Engine, f: &Fixture, property: &str, all: &[String]) -> usize {
    let now = choice_slot(property).and_then(|k| beams_now(e, f).first()?.get(&k).cloned());
    let Some(Value::State(now)) = now else { return all.iter().position(|c| c == "open").unwrap_or(0) };
    // A wheel can also be told a colour, and takes the nearest it has.
    let far = |c: &String| Some(rgb(c)?.iter().zip(rgb(&now)?).map(|(a, b)| (a - b).powi(2)).sum::<f64>());
    all.iter().position(|c| *c == now)
        .or_else(|| all.iter().enumerate().filter_map(|(i, c)| Some((i, far(c)?))).min_by(|a, b| a.1.total_cmp(&b.1)).map(|x| x.0))
        .unwrap_or(0)
}

/// Where a number stands that a fader moves. `None` if nobody set it.
pub(crate) fn standing(e: &Engine, f: &Fixture, property: &str) -> Option<f64> {
    let prop = match property {
        "move_speed" => Some(Prop::Other("vectorSpeed".into())),
        "dimmer" => None,
        _ => SPREADS.iter().find(|s| s.0 == property).map(|s| s.2.clone()),
    };
    let beams = beams_now(e, f);
    prop.and_then(|k| beams[0].get(&k)?.num()).or_else(|| values_of(e, f, &beams)[property].as_f64())
}

/// What the LEDs of a light have, also what was set by hand since the last
/// frame. A knob that turns fast asks more often than there are frames.
fn beams_now(e: &Engine, f: &Fixture) -> Vec<Props> {
    let mut beams = e.resolved().get(&f.id).cloned().unwrap_or_default();
    if beams.is_empty() {
        beams.push(Props::new());
    }
    if let Some(look) = e.overrides.get(&f.id) {
        for (i, b) in beams.iter_mut().enumerate() {
            b.extend(look.all.iter().chain(look.beams.get(&(i as u16)).into_iter().flatten()).map(|(k, v)| (k.clone(), v.clone())));
        }
    }
    beams
}

/// What the first LED of a light has now.
pub(crate) fn now(e: &Engine, f: &Fixture) -> Props {
    beams_now(e, f).swap_remove(0)
}

/// The colour a light has now.
pub(crate) fn color_now(e: &Engine, f: &Fixture) -> Option<[f64; 3]> {
    rgb(&color_of(beams_now(e, f).first()?)?)
}

pub(crate) fn live_values(e: &Engine, f: &Fixture) -> Json {
    values_of(e, f, e.resolved().get(&f.id).map_or(&[], |b| b))
}

fn values_of(e: &Engine, f: &Fixture, beams: &[Props]) -> Json {
    let empty = Props::new();
    let p = beams.first().unwrap_or(&empty);
    let state = |k: Prop| match p.get(&k) { Some(Value::State(s)) => Some(s.as_str()), _ => None };
    let level = |b: &Props| light(e.show(), f, b);
    // Strips report their average, so a chase does not read as dark.
    let dimmer = beams.iter().map(level).sum::<f64>() / beams.len().max(1) as f64;
    let mut v = json!({ "dimmer": round(dimmer), "color": color_of(p) });
    for (k, prop) in [("pan", Prop::Pan), ("tilt", Prop::Tilt), ("zoom", Prop::Zoom)] {
        if let Some(n) = p.get(&prop).and_then(Value::num) {
            v[k] = json!(round(n));
        }
    }
    for (key, prop, name, _) in &EMITTERS {
        if let Some(n) = p.get(prop).and_then(Value::num).filter(|n| *n > 0.0 && has(e.show(), f, |x| matches!(x, Function::Color(c) if c == name))) {
            v[*key] = json!(round(n));
        }
    }
    for (key, prop, func) in [
        ("color_temperature", Prop::ColorTemperature, Function::ColorTemperature),
        ("green", Prop::GreenSaturation, Function::GreenSaturation),
        ("white_to_color", Prop::XfadeToColor, Function::XfadeToColor),
    ] {
        if let Some(n) = p.get(&prop).and_then(Value::num).filter(|_| has(e.show(), f, |x| *x == func)) {
            v[key] = json!(round(n));
        }
    }
    if state(Prop::Shutter) == Some("strobe") {
        v["strobe_hz"] = json!(p.get(&Prop::StrobeSpeed).and_then(Value::num).unwrap_or(0.0));
    }
    let speed = |k: Prop| json!(round(p.get(&k).and_then(Value::num).unwrap_or(1.0)));
    if let Some(s) = state(Prop::Shutter).filter(|s| (pulses(s) || random_shutter(s)) && states(e.show(), f, Function::Shutter).iter().any(|x| x == s)) {
        v["shutter"] = json!(s);
        let of = if pulses(s) { Prop::Other("shutterPulseSpeed".into()) } else { Prop::StrobeSpeed };
        v[if random_shutter(s) { "random_speed" } else { "pulse_hz" }] = speed(of);
    }
    if let Some(s) = state(frost_state()).filter(|s| pulses(s) && states(e.show(), f, Function::Frost).iter().any(|x| x == s)) {
        v["frost_pulse"] = json!(s);
        v["frost_pulse_hz"] = speed(Prop::Other("frostPulseSpeed".into()));
    }
    if color_spin(p) != 0.0 && has(e.show(), f, |x| *x == Function::ColorWheel(0)) {
        v["color_spin"] = json!(round(color_spin(p)));
    }
    for w in &WHEELS {
        let t = w.now(p);
        if t.wheel != 0.0 && has(e.show(), f, |x| *x == w.function()) {
            v[w.keys[4]] = json!(round(t.wheel));
        }
        if t.what == "open" || !has(e.show(), f, |x| *x == w.function()) {
            continue;
        }
        v[w.keys[0]] = json!(t.what);
        if t.spin != 0.0 {
            v[w.keys[1]] = json!(round(t.spin));
        } else if t.bounce != 0.0 {
            v[w.keys[5]] = json!(round(t.bounce));
        } else if let Some(a) = t.angle {
            v[w.keys[2]] = json!(round(a));
        }
        if t.shake > 0.0 && w.shakes(e.show(), f).is_some() {
            v[w.keys[3]] = json!(round(t.shake));
        }
    }
    let own: serde_json::Map<String, Json> = e.show().own_settings(f).into_iter().filter_map(|s| {
        let now = match p.get(&extra::choice(&s.name))? {
            Value::State(c) => match p.get(&extra::amount(&s.name)).and_then(Value::num) {
                Some(n) if s.choices.iter().any(|o| o.0 == *c && o.1) => json!({ "choice": c, "level": round(n) }),
                _ => json!(c),
            },
            v => json!(round(v.num()?)),
        };
        Some((s.name, now))
    }).collect();
    if !own.is_empty() {
        v["own"] = own.into();
    }
    if let Some(c) = e.telling(f.id) {
        v["hears_command"] = json!(extra::command_name(c));
    }
    if beams.len() > 1 {
        v["beams"] = beams.iter().map(|b| json!([round(level(b)), color_of(b)])).collect();
    }
    v
}

/// Every fixture with its place on the plan, what it can do and what it does now.
/// Light types to add lights from: those of the show, then the generic ones.
/// Those of the show first, then the generic ones, then the library.
pub fn light_types(show: &Show, library: &[Arc<Profile>]) -> Vec<Arc<Profile>> {
    let mut all: Vec<Arc<Profile>> = show.profiles.values().filter(|p| smart::Kind::of(p).is_none()).cloned().map(Arc::new).collect();
    let more = patch::generic().into_iter().map(Arc::new).chain(library.iter().cloned());
    all.extend(more.filter(|g| !show.profiles.contains_key(&g.id)));
    all
}

/// What the channel at `offset` of a light does, in words.
pub fn channel_name(show: &Show, f: &Fixture, offset: u16) -> String {
    use Function::*;
    let Some((p, m)) = show.mode(f) else { return "unknown".into() };
    let foot = m.footprint.max(1);
    let (led, at) = if p.per_pixel { (Some(offset / foot + 1), offset % foot) } else { (None, offset) };
    let nth = |what: &str, n: u8| if n == 0 { what.to_string() } else { format!("{what} {}", n + 1) };
    let Some(c) = m.channels.iter().find(|c| c.offset == at) else { return "not used".into() };
    let name = match &c.function {
        Dimmer => "Brightness".into(),
        DimmerFine => "Brightness, fine".into(),
        Color(c) => c.chars().enumerate().flat_map(|(i, c)| (i > 0 && c.is_uppercase()).then_some(' ').into_iter().chain([if i > 0 { c.to_ascii_lowercase() } else { c }])).collect(),
        ColorTemperature => "Colour temperature".into(),
        GreenSaturation => "Green".into(),
        XfadeToColor => "White to colour".into(),
        Pan => "Pan".into(),
        PanFine => "Pan, fine".into(),
        Tilt => "Tilt".into(),
        TiltFine => "Tilt, fine".into(),
        Zoom => "Zoom".into(),
        ZoomFine => "Zoom, fine".into(),
        Focus => "Focus".into(),
        FocusFine => "Focus, fine".into(),
        Iris => "Iris".into(),
        IrisFine => "Iris, fine".into(),
        Frost => "Frost".into(),
        Fog => "Fog".into(),
        Shutter => "Shutter".into(),
        ColorWheel(n) => nth("Colour wheel", *n),
        Gobo(n) => nth("Gobo wheel", *n),
        GoboRotation(n) => nth("Gobo rotation", *n),
        GoboAngle(n) => nth("Gobo angle", *n),
        GoboShake(n) => nth("Gobo shake", *n),
        Prism(n) => nth("Prism", *n),
        PrismRotation(n) => nth("Prism rotation", *n),
        PrismAngle(n) => nth("Prism angle", *n),
        InfinitePan => "Endless pan".into(),
        InfiniteTilt => "Endless tilt".into(),
        MoveSpeed => "Movement speed".into(),
        Command => "Lamp and reset".into(),
        Extra(s) | Unsupported(s) => s.clone(),
    };
    let beam = match c.beams[..] {
        [b] if show.beam_count(f) > 1 && !p.per_pixel => Some(b + 1),
        _ => led,
    };
    beam.map_or(name.clone(), |b| format!("{name}, LED {b}"))
}

pub fn type_name(p: &Profile) -> String {
    format!("{} {}", p.manufacturer, p.name).trim().to_string()
}

pub fn fixtures(e: &Engine) -> Json {
    let show = e.show();
    let (x0, x1, y0, y1) = extent(show);
    let third = |v: f64, names: [&'static str; 3]| names[if v < 0.34 { 0 } else if v < 0.67 { 1 } else { 2 }];
    let mut placed: Vec<&Fixture> = show.fixtures.iter().filter(|f| f.placement.is_some()).collect();
    placed.sort_by(|a, b| {
        let x = |f: &Fixture| f.placement.as_ref().map_or(0.0, |p| p.x);
        x(a).total_cmp(&x(b))
    });
    show.fixtures.iter().map(|f| {
        let model = show.profiles.get(&f.profile);
        let mut v = json!({
            "id": f.id,
            "name": f.name,
            "model": model.map(|p| format!("{} {}", p.manufacturer, p.name).trim().to_string()),
            "dmx": { "universe": f.universe, "address": f.address + 1, "channels": show.footprint(f) },
            "controls": controls(show, f),
            "now": live_values(e, f),
            "manual": e.overrides.contains_key(&f.id),
        });
        if f.hue.is_some() {
            v["dmx"] = json!("none, a Philips Hue light. It is slow, so no fast effects");
        }
        let told: Vec<String> = show.commands(f).iter().map(|c| extra::command_name(&c.0).to_string()).collect();
        if !told.is_empty() {
            v["commands"] = json!(told);
        }
        if f.disabled {
            v["in_use"] = json!(false);
        }
        if let Some(g) = show.group_of(f.id) {
            v["group"] = json!(g.name);
        }
        let own = defaults_of(show, f);
        if !own.is_empty() {
            v["own_defaults"] = json!(own);
        }
        let leds = show.leds(f);
        if leds.len() > 1 {
            v["leds"] = json!({ "count": leds.len() });
            // The ends of a strip say enough, and long lists tire.
            if leds.len() <= 64 && f.placement.as_ref().is_some_and(|p| p.line.len() < 2) {
                v["leds"]["places"] = leds.iter().map(|l| {
                    let of: Vec<_> = l.iter().filter_map(|b| show.beam_position(f, *b)).collect();
                    let mean = |k: &dyn Fn(&(f64, f64)) -> f64| of.iter().map(k).sum::<f64>() / of.len().max(1) as f64;
                    json!([share(mean(&|p| p.0), x0, x1), share(mean(&|p| p.1), y0, y1)])
                }).collect();
            }
        }
        if let Some(p) = &f.placement {
            let (x, y) = (share(p.x, x0, x1), share(p.y, y0, y1));
            // Neighbours of the same model, which is how people think of a row.
            let row: Vec<&&Fixture> = placed.iter().filter(|o| o.profile == f.profile).collect();
            let i = row.iter().position(|o| o.id == f.id).unwrap_or(0);
            v["position"] = json!({
                "x": x, "y": y,
                "plan": [round(p.x), round(p.y)],
                "area": format!("{} {}", third(y, ["bottom", "middle", "top"]), third(x, ["left", "center", "right"])),
                "order_in_model": format!("{} of {} from the left", i + 1, row.len()),
                "left_neighbour": i.checked_sub(1).and_then(|i| row.get(i)).map(|f| &f.name),
                "right_neighbour": row.get(i + 1).map(|f| &f.name),
                "home_deg": round(p.home_deg),
                "height_m": p.height_m,
            });
            if let Some(m) = show.metre {
                v["position"]["metres"] = json!([p.x / m, p.y / m].map(|v| (v * 100.0).round() / 100.0));
            }
            if let Some(t) = show.truss_of(f) {
                v["position"]["hangs_on"] = json!(t.name);
                if let (None, Some(h)) = (p.height_m, t.height_m) {
                    v["position"]["height_m"] = json!(h);
                }
            }
            let near: Vec<Json> = show.things_near(f).into_iter().map(|(o, d)| {
                let (dx, dy) = (o.x - p.x, o.y - p.y);
                let side = if d < 1.0 { "right here" } else if dx.abs() > dy.abs() { if dx > 0.0 { "to the right" } else { "to the left" } } else if dy > 0.0 { "further up" } else { "further down" };
                json!({ "name": o.name, "is": side })
            }).collect();
            if !near.is_empty() {
                v["position"]["near"] = near.into();
            }
            if let (Some(a), Some(b)) = (p.line.first(), p.line.get(1..).and_then(|l| l.last())) {
                let at = |p: &(f64, f64)| json!([share(p.0, x0, x1), share(p.1, y0, y1)]);
                v["position"]["strip"] = json!({ "first_pixel": at(a), "last_pixel": at(b) });
            }
        }
        v
    }).collect()
}

/// What stands and hangs around the lights, from back to front.
pub fn stage(show: &Show) -> Json {
    let (x0, x1, y0, y1) = extent(show);
    let list: Vec<Json> = show.stage.iter().map(|o| {
        let mut v = json!({
            "id": o.id, "name": o.name, "kind": o.kind,
            "x": share(o.x, x0, x1), "y": share(o.y, y0, y1),
            "plan": [round(o.x), round(o.y)],
            "size": [round(o.size.0), round(o.size.1)],
            "rotation_deg": round(o.rotation_deg),
            "height_m": o.height_m,
        });
        if o.kind == Thing::Truss {
            v["lights"] = show.fixtures.iter().filter(|f| show.truss_of(f).is_some_and(|t| t.id == o.id)).map(|f| f.name.as_str()).collect();
        }
        if !o.line.is_empty() {
            v["bent"] = true.into();
        }
        v
    }).collect();
    json!({ "things": list })
}

/// "Page, frame" of a cue, to tell equal names apart.
pub fn cue_place(show: &Show, id: Uuid) -> String {
    for p in &show.pages {
        if let Some(f) = p.frames.iter().find(|f| f.cues.contains(&id)) {
            return format!("{}, {}", p.name, f.name);
        }
        if p.cues.contains(&id) {
            return p.name.clone();
        }
        if p.cuelist.contains(&id) {
            return format!("{}, cuelist", p.name);
        }
    }
    "not on a page".into()
}

/// The colours an effect runs through; `None` if it is not about colour.
fn effect_colors(shape: &EffectShape) -> Option<Vec<String>> {
    let rgb = |v: &Value| match v {
        Value::Rgb(c) => Some(hex(*c)),
        _ => None,
    };
    match shape {
        EffectShape::Pattern { prop: Prop::Color, values, .. } => Some(values.iter().filter_map(rgb).collect()),
        EffectShape::Gradient { prop: Prop::Color, stops } => Some(stops.iter().filter_map(|s| rgb(&s.1)).collect()),
        EffectShape::ColorCurve { model, curves } => {
            Some((0..6).filter_map(|i| rgb(&pattern::curve_color(*model, curves, i as f64 / 6.0, 0.0))).collect())
        }
        EffectShape::Unknown { property, .. } if property == "Color" => Some(vec!["#000000".into()]),
        _ => None,
    }
}

/// Up to six colours a preset uses, for its button. Black is "off", not a colour.
pub fn colors(show: &Show, presets: &[Uuid]) -> Vec<String> {
    fn add(show: &Show, id: &Uuid, nested: bool, out: &mut Vec<String>) {
        match show.presets.get(id).map(|p| &p.body) {
            Some(PresetBody::Look { look, effects }) => {
                let moving: Vec<_> = effects.iter().filter_map(|e| effect_colors(&e.shape)).flatten().collect();
                let props = look.values().flat_map(|f| std::iter::once(&f.all).chain(f.beams.values()));
                // Next to a colour effect, the stored colour is only a leftover.
                let still = props.filter_map(color_of).filter(|_| moving.is_empty());
                for c in moving.iter().cloned().chain(still).filter(|c| c != "#000000") {
                    if out.len() < 6 && !out.contains(&c) {
                        out.push(c);
                    }
                }
            }
            // Sequences hold no sequences.
            Some(PresetBody::Sequence(s)) if !nested => s.steps.iter().for_each(|s| add(show, &s.preset, true, out)),
            _ => {}
        }
    }
    let mut out = vec![];
    presets.iter().for_each(|p| add(show, p, false, &mut out));
    out
}

pub fn cues(show: &Show) -> Json {
    show.pages.iter().map(|p| json!({
        "page": p.name,
        "cues": p.cues.iter().chain(&p.cuelist).filter_map(|id| show.cues.get(id)).map(|c| json!({
            "id": c.id,
            "name": c.name,
            "place": cue_place(show, c.id),
            "colors": colors(show, &c.presets),
            "contents": c.presets.iter().filter_map(|p| show.presets.get(p)).map(|p| &p.name)
                .filter(|n| !n.starts_with('#')).collect::<Vec<_>>(),
            // Cues with the same number replace each other.
            "group": c.group,
            // Names it stands under in the cuelist, the outer one first.
            "list_groups": p.groups_of(c.id).map(|g| &g.name).collect::<Vec<_>>(),
            "time_code": c.at.map(lichtpult_core::timecode::written),
            "at_start": c.startup,
            "at_end": c.shutdown,
            "fade_in": c.fade_in,
            "fade_out": c.fade_out,
            "fade_in_curve": fade(&c.fade_in_curve),
            "fade_out_curve": fade(&c.fade_out_curve),
            "own_curves": parts(show, &c.fade_in_parts, "in").into_iter().chain(parts(show, &c.fade_out_parts, "out")).collect::<Vec<_>>(),
        })).collect::<Vec<_>>(),
    })).collect()
}

/// Fade curves of some lights or values.
fn parts(show: &Show, parts: &[FadePart], key: &str) -> Vec<Json> {
    parts.iter().map(|p| {
        let mut v = json!({
            "features": p.features,
            "fixtures": show.fixtures.iter().filter(|f| p.lights.contains(&f.id)).map(|f| &f.name).collect::<Vec<_>>(),
        });
        v[key] = fade(&Some(p.curve.clone()));
        v
    }).collect()
}

/// A group of sliders on a page.
pub struct Sliders<'a> {
    /// "cue", "frame" or "cuelist".
    pub kind: &'static str,
    pub name: &'a str,
    pub of: &'a Modifiers,
}

/// Everything on a page that has modifiers: its frames, its cuelist, its cues.
pub fn sliders(show: &Show, page: usize) -> Vec<Sliders<'_>> {
    let Some(p) = show.pages.get(page) else { return vec![] };
    let frames = p.frames.iter().map(|f| Sliders { kind: "frame", name: &f.name, of: &f.modifiers });
    let list = (!p.cuelist.is_empty()).then_some(Sliders { kind: "cuelist", name: "Cuelist", of: &p.modifiers });
    let cues = p.cues.iter().chain(&p.cuelist).filter_map(|c| show.cues.get(c)).map(|c| Sliders { kind: "cue", name: &c.name, of: &c.modifiers });
    frames.chain(list).chain(cues).collect()
}

/// Where the modifiers of these pages stand: those with a slider and those moved.
pub fn modifiers(e: &Engine, pages: &[usize]) -> Json {
    let once: std::collections::BTreeSet<usize> = pages.iter().copied().collect();
    once.into_iter().flat_map(|p| sliders(e.show(), p)).collect::<Vec<_>>().iter().flat_map(|s| MODIFIERS.iter().filter_map(|(m, key, _)| {
        let v = e.modifier(s.of, *m);
        (s.of.values.contains_key(m) || v != m.neutral()).then(|| {
            let mut j = json!({ "modifier": key, "value": short(v) });
            j[s.kind] = json!(s.name);
            j
        })
    })).collect()
}

fn short(v: f64) -> f64 {
    (v * 1000.0).round() / 1000.0
}

/// The name of a ready-made fade, or its points.
fn fade(c: &Option<Curve>) -> Json {
    let Some(c) = c else { return "straight".into() };
    match FADES.iter().find(|f| Curve::fade(f.0).as_ref() == Some(c)) {
        Some(f) => f.0.into(),
        None => c.points.iter().map(|p| json!([short(p.0), short(p.1)])).collect(),
    }
}

/// Every preset in the palette with the folder it is in.
pub fn palette(show: &Show) -> Vec<(String, uuid::Uuid)> {
    fn walk(show: &Show, nodes: &[PaletteNode], folder: &str, out: &mut Vec<(String, uuid::Uuid)>) {
        for n in nodes {
            match n {
                PaletteNode::Preset(p) if show.presets.contains_key(p) => out.push((folder.into(), *p)),
                PaletteNode::Preset(_) => {}
                PaletteNode::Group { name, children, .. } => {
                    walk(show, children, &if folder.is_empty() { name.clone() } else { format!("{folder} / {name}") }, out)
                }
            }
        }
    }
    let mut out = vec![];
    walk(show, &show.palette, "", &mut out);
    out
}

pub fn presets(show: &Show) -> Json {
    palette(show).into_iter().map(|(folder, id)| json!({
        "id": id,
        "name": show.presets[&id].name,
        "folder": folder,
        "sequence": matches!(show.presets[&id].body, PresetBody::Sequence(_)),
        "colors": colors(show, &[id]),
        "contents": contents(show, &show.presets[&id].body),
        "in_cues": show.cues_with(id).iter().map(|(_, c)| &show.cues[c].name).collect::<Vec<_>>(),
        "in_sequences": show.sequences_with(id).iter().map(|p| &show.presets[p].name).collect::<Vec<_>>(),
    })).collect()
}

/// What a sequence or the effects of a look are made of.
fn contents(show: &Show, body: &PresetBody) -> Json {
    let light = |id: &Uuid| show.fixtures.iter().find(|f| f.id == *id).map(|f| f.name.clone());
    match body {
        PresetBody::Sequence(s) => json!({
            "steps": s.steps.iter().map(|st| json!({
                "preset": show.presets.get(&st.preset).map(|p| &p.name), "hold": st.hold, "fade": st.fade, "beats": st.beats, "fade_curve": fade(&st.fade_curve),
            })).collect::<Vec<_>>(),
            "hold": s.hold, "fade": s.fade, "fade_curve": fade(&s.fade_curve), "own_curves": parts(show, &s.fade_parts, "curve"), "beats_per_step": s.beat_multiplier, "repeat": s.repeat,
        }),
        PresetBody::Look { look, effects } => json!({
            "fixed_values_for": look.keys().filter_map(light).collect::<Vec<_>>(),
            "effects": effects.iter().map(|e| {
                let (seconds, beats) = match e.length {
                    EffectLength::Seconds(s) => (Some(s), None),
                    EffectLength::Beats(b) => (None, Some(b)),
                };
                let colors: Vec<String> = match &e.shape {
                    EffectShape::Pattern { values, .. } => values.iter().filter_map(|v| match v { Value::Rgb(c) => Some(hex(*c)), _ => None }).collect(),
                    _ => vec![],
                };
                let points = |p: &[(f64, f64)]| p.iter().map(|p| json!([round(p.0), round(p.1)])).collect::<Vec<_>>();
                let (curve, path) = match &e.shape {
                    EffectShape::Level { curve, .. } => (Some(curve.points.iter().map(|p| json!([short(p.0), short(p.1)])).collect::<Vec<_>>()), None),
                    EffectShape::Path { path, .. } => (None, Some(json!({ "points": points(&path.points), "style": path.kind }))),
                    _ => (None, None),
                };
                json!({
                    "curve": curve, "path": path,
                    "changes": match e.kind() {
                        Some(Kind::Brightness) => "brightness",
                        Some(Kind::Colour) => "color",
                        Some(Kind::Movement) => "movement",
                        None => "other",
                    },
                    "seconds": seconds, "beats": beats, "fixtures": e.lights().iter().filter_map(light).collect::<Vec<_>>(),
                    "offset": e.spread(), "range": e.range(), "area": e.area(), "colors": colors,
                })
            }).collect::<Vec<_>>(),
        }),
    }
}
