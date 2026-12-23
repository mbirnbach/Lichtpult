//! Light types described by hand, channel by channel, as the manual of a
//! light lists them. The description can be read back from any light type, so
//! it can also be changed or copied.

use crate::{extra::{HOLD, LAMP_OFF, LAMP_ON}, model::*, swap::Swapped};
use std::collections::{BTreeMap, BTreeSet};
use uuid::Uuid;

/// Channel kinds: key and label.
pub const PARTS: &[(&str, &str)] = &[
    ("dimmer", "Dimmer"),
    ("dimmer_fine", "Dimmer fine"),
    ("red", "Red"),
    ("green", "Green"),
    ("blue", "Blue"),
    ("white", "White"),
    ("warm_white", "Warm white"),
    ("cool_white", "Cool white"),
    ("amber", "Amber"),
    ("lime", "Lime"),
    ("uv", "UV"),
    ("color_temperature", "Colour temperature"),
    ("cyan", "Cyan"),
    ("magenta", "Magenta"),
    ("yellow", "Yellow"),
    ("strobe", "Strobe"),
    ("pan", "Pan"),
    ("pan_fine", "Pan fine"),
    ("tilt", "Tilt"),
    ("tilt_fine", "Tilt fine"),
    ("move_speed", "Moving speed"),
    ("color_wheel", "Colour wheel"),
    ("color_wheel2", "Second colour wheel"),
    ("gobo", "Gobos"),
    ("gobo_turn", "Gobo rotation"),
    ("gobo2", "Second gobos"),
    ("gobo2_turn", "Second gobo rotation"),
    ("prism", "Prism"),
    ("prism_turn", "Prism rotation"),
    ("zoom", "Zoom"),
    ("zoom_fine", "Zoom fine"),
    ("focus", "Focus"),
    ("focus_fine", "Focus fine"),
    ("iris", "Iris"),
    ("iris_fine", "Iris fine"),
    ("frost", "Frost"),
    ("fog", "Fog"),
    ("own", "Program or setting"),
    ("command", "Lamp and reset"),
    ("fixed", "Something else"),
];

/// A channel of another light type that has no words here. It stays as it is.
pub const KEPT: &str = "kept";

const TURNS: &[(&str, &str)] = &[("angle", "Angle"), ("rotatingCW", "Turns right"), ("rotatingCCW", "Turns left"), ("stopped", "Stands still"), ("bouncing", "To and fro")];

/// What sections of values on such a channel can mean, besides the colours,
/// gobos and prisms that go by their own names. Empty for plain channels.
pub fn meanings(kind: &str) -> &'static [(&'static str, &'static str)] {
    match kind {
        "strobe" => &[("open", "Open"), ("closed", "Closed"), ("strobe", "Strobe"), ("randomStrobe", "Random strobe"), ("lightningStrobe", "Lightning"),
            ("pulseOpening", "Pulse, opening"), ("pulseClosing", "Pulse, closing"), ("pulseAlternating", "Pulse, both ways"), ("burstPulse", "Pulse, bursts"),
            ("randomPulseOpening", "Random pulse, opening"), ("randomPulseClosing", "Random pulse, closing"), ("randomPulseAlternating", "Random pulse, both ways"), ("randomBurstPulse", "Random bursts"),
            ("syncStrobe", "Strobe, all heads together"), ("randomSyncStrobe", "Random strobe, all heads together")],
        "frost" => &[("", "Slider"), ("pulseIncreasing", "Pulse, rising"), ("pulseDecreasing", "Pulse, falling"), ("off", "Off"), ("on", "On")],
        "move_speed" => &[("tracking", "As fast as it can"), ("vector", "Speed")],
        "color_wheel" | "color_wheel2" => &[("rainbowCW", "Wheel turns right"), ("rainbowCCW", "Wheel turns left")],
        "gobo" | "gobo2" => &[("open", "Open"), ("cycleCW", "Wheel turns right"), ("cycleCCW", "Wheel turns left")],
        "gobo_turn" | "gobo2_turn" | "prism_turn" => TURNS,
        "prism" => &[("open", "Open")],
        "own" => &[("", "Slider")],
        "command" => &[(LAMP_ON, "Lamp on"), (LAMP_OFF, "Lamp off")],
        _ => &[],
    }
}

/// Do the values of this section go from slow to fast, or along an angle?
pub fn gradual(what: &str) -> bool {
    !matches!(what, "open" | "closed" | "stopped" | "tracking" | "bouncing")
        && (what.starts_with("rainbow") || what.starts_with("cycle") || what.starts_with("rotating") || what.starts_with("shake:")
            || matches!(what, "angle" | "vector") || what.ends_with("trobe") || crate::render::pulses(what))
}

/// Values of a channel and what they do.
#[derive(Clone, Debug, PartialEq)]
pub struct Slot {
    pub from: u8,
    pub to: u8,
    /// As in `DmxRange::state`; "angle" on a channel that turns something.
    pub what: String,
    /// The other way round: from fast to slow.
    pub falls: bool,
    /// Physical values at the start and the end, such as degrees.
    pub span: Option<(f64, f64)>,
}

impl Slot {
    pub fn new(from: u8, to: u8, what: &str) -> Slot {
        Slot { from, to, what: what.into(), falls: false, span: None }
    }

    fn range(&self) -> DmxRange {
        let (from, to) = if self.falls { (self.to, self.from) } else { (self.from, self.to) };
        DmxRange { from, to, state: (!self.what.is_empty()).then(|| self.what.clone()), physical: self.span }
    }

    fn of(r: &DmxRange) -> Slot {
        Slot { from: r.from.min(r.to), to: r.from.max(r.to), what: r.state.clone().unwrap_or_default(), falls: r.from > r.to, span: r.physical }
    }
}

/// One channel of a light.
#[derive(Clone, Debug, PartialEq)]
pub struct Part {
    pub kind: String,
    /// What an "own" setting is called.
    pub name: String,
    /// What a "fixed" channel stays at, and where "own" and "command" rest.
    pub value: u8,
    pub slots: Vec<Slot>,
    /// Every head has such a channel.
    pub each: bool,
    /// Only for these heads, counted from 0; empty for the whole light.
    pub only: Vec<u16>,
    /// The channels behind `KEPT`.
    pub kept: Vec<Channel>,
}

fn function(kind: &str) -> Option<Function> {
    let color = |n: &str| Function::Color(n.into());
    Some(match kind {
        "dimmer" => Function::Dimmer,
        "dimmer_fine" => Function::DimmerFine,
        "red" => color("Red"),
        "green" => color("Green"),
        "blue" => color("Blue"),
        "white" => color("White"),
        "warm_white" => color("WarmWhite"),
        "cool_white" => color("CoolWhite"),
        "amber" => color("Amber"),
        "lime" => color("Lime"),
        "uv" => color("Ultraviolet"),
        "color_temperature" => Function::ColorTemperature,
        "cyan" => color("Cyan"),
        "magenta" => color("Magenta"),
        "yellow" => color("Yellow"),
        "strobe" => Function::Shutter,
        "pan" => Function::Pan,
        "pan_fine" => Function::PanFine,
        "tilt" => Function::Tilt,
        "tilt_fine" => Function::TiltFine,
        "move_speed" => Function::MoveSpeed,
        "color_wheel" => Function::ColorWheel(0),
        "color_wheel2" => Function::ColorWheel(1),
        "gobo" => Function::Gobo(0),
        "gobo2" => Function::Gobo(1),
        "gobo_turn" => Function::GoboRotation(0),
        "gobo2_turn" => Function::GoboRotation(1),
        "prism" => Function::Prism(0),
        "prism_turn" => Function::PrismRotation(0),
        "zoom" => Function::Zoom,
        "zoom_fine" => Function::ZoomFine,
        "focus" => Function::Focus,
        "focus_fine" => Function::FocusFine,
        "iris" => Function::Iris,
        "iris_fine" => Function::IrisFine,
        "frost" => Function::Frost,
        "fog" => Function::Fog,
        "own" => Function::Extra(String::new()),
        "command" => Function::Command,
        "fixed" => Function::Unsupported("Fixed".into()),
        _ => return None,
    })
}

/// The channel that turns to an angle, beside the one that keeps turning.
fn angle(f: &Function) -> Option<Function> {
    match f {
        Function::GoboRotation(n) => Some(Function::GoboAngle(*n)),
        Function::PrismRotation(n) => Some(Function::PrismAngle(*n)),
        _ => None,
    }
}

pub fn label(kind: &str) -> &'static str {
    PARTS.iter().find(|p| p.0 == kind).map_or("As in the original", |p| p.1)
}

fn is_color(s: &str) -> bool {
    let hex = |s: &str| s.strip_prefix('#').is_some_and(|h| h.len() == 6 && h.chars().all(|c| c.is_ascii_hexdigit()));
    s.split('/').count() <= 2 && s.split('/').all(hex)
}

impl Part {
    /// With the most usual sections of values, to be corrected.
    pub fn new(kind: &str) -> Part {
        let s = Slot::new;
        let slots = match kind {
            "strobe" => vec![s(0, 9, "open"), s(10, 255, "strobe")],
            "color_temperature" => vec![Slot { span: Some((2700.0, 6500.0)), ..s(0, 255, "") }],
            "zoom" => vec![Slot { span: Some((10.0, 60.0)), ..s(0, 255, "") }],
            "move_speed" => vec![s(0, 9, "tracking"), s(10, 255, "vector")],
            "color_wheel" | "color_wheel2" => vec![s(0, 9, "#ffffff"), s(10, 19, "#ff0000")],
            "gobo" | "gobo2" => vec![s(0, 9, "open"), s(10, 19, "Gobo 1")],
            "prism" => vec![s(0, 127, "open"), s(128, 255, "Prism")],
            "gobo_turn" | "gobo2_turn" | "prism_turn" => {
                vec![s(0, 127, "angle"), Slot { falls: true, ..s(128, 189, "rotatingCW") }, s(190, 193, "stopped"), s(194, 255, "rotatingCCW")]
            }
            "command" => vec![Slot { span: Some((HOLD, HOLD)), ..s(200, 209, LAMP_ON) }, Slot { span: Some((HOLD, HOLD)), ..s(210, 219, LAMP_OFF) }],
            "fixed" => vec![],
            _ => vec![s(0, 255, "")],
        };
        Part { kind: kind.into(), name: String::new(), value: 0, slots, each: false, only: vec![], kept: vec![] }
    }

    /// The likeliest next section: as wide as the last one.
    pub fn add_slot(&mut self) {
        let last = self.slots.last().cloned();
        let from = last.as_ref().map_or(0, |l| l.to.saturating_add(1));
        let wide = last.as_ref().map_or(9, |l| l.to - l.from);
        let n = self.slots.len();
        let what = match self.kind.as_str() {
            "color_wheel" | "color_wheel2" => {
                let usual = ["#ffffff", "#ff0000", "#ff8000", "#ffff00", "#00ff00", "#00ffff", "#0000ff", "#ff00ff", "#ff80c0"];
                usual.iter().find(|c| !self.slots.iter().any(|s| s.what == **c)).unwrap_or(&"#ffffff").to_string()
            }
            "gobo" | "gobo2" => format!("Gobo {n}"),
            "prism" => format!("Prism {n}"),
            "own" => format!("Program {}", n + 1),
            "command" if self.slots.iter().any(|s| s.what == LAMP_OFF) => "Reset".into(),
            k => meanings(k).iter().find(|m| !self.slots.iter().any(|s| s.what == m.0)).map_or("open", |m| m.0).into(),
        };
        // One slider or several choices, not both.
        if self.kind == "own" {
            self.slots.iter_mut().filter(|s| s.what.is_empty()).for_each(|s| s.what = "Program 1".into());
        }
        let span = last.and_then(|l| l.span).filter(|_| self.kind == "command");
        self.slots.push(Slot { span, ..Slot::new(from, from.saturating_add(wide), &what) });
    }

    fn channels(&self) -> Result<Vec<Channel>, String> {
        if self.kind == KEPT {
            return Ok(self.kept.clone());
        }
        let function = function(&self.kind).ok_or_else(|| format!("there is no channel kind \"{}\"", self.kind))?;
        let one = |function: Function, ranges| Channel { offset: 0, function, beams: vec![], ranges, when: None };
        if self.kind == "fixed" {
            return Ok(vec![one(function, vec![DmxRange { from: self.value, to: self.value, ..Default::default() }])]);
        }
        let known = meanings(&self.kind);
        let own = self.kind == "own";
        let label = if own && !self.name.trim().is_empty() { self.name.trim() } else { label(&self.kind) };
        if own && self.name.trim().is_empty() {
            return Err(format!("give \"{label}\" a name, as the manual calls it"));
        }
        if own && self.slots.len() > 1 && self.slots.iter().any(|s| s.what.trim().is_empty()) {
            return Err(format!("\"{label}\": every choice needs a name"));
        }
        if self.slots.is_empty() {
            return Err(format!("say which values do what on \"{label}\""));
        }
        let mut sorted: Vec<&Slot> = self.slots.iter().collect();
        sorted.sort_by_key(|s| s.from);
        for s in &sorted {
            if s.from > s.to {
                return Err(format!("\"{label}\": {} to {} is the wrong way round", s.from, s.to));
            }
            if known.is_empty() {
                continue;
            }
            let ok = known.iter().any(|k| k.0 == s.what) || match self.kind.as_str() {
                "color_wheel" | "color_wheel2" => is_color(&s.what),
                "gobo" | "gobo2" | "prism" | "own" | "command" => !s.what.trim_start_matches("shake:").trim().is_empty(),
                _ => false,
            };
            if !ok {
                return Err(format!("\"{label}\": say what {} to {} does", s.from, s.to));
            }
        }
        if let Some(w) = sorted.windows(2).find(|w| w[1].from <= w[0].to) {
            return Err(format!("\"{label}\": {} to {} and {} to {} overlap", w[0].from, w[0].to, w[1].from, w[1].to));
        }
        if own || self.kind == "command" {
            let rest = DmxRange { from: self.value, to: self.value, ..Default::default() };
            let function = if own { Function::Extra(self.name.trim().into()) } else { function };
            return Ok(vec![one(function, [rest].into_iter().chain(self.slots.iter().map(|s| s.range())).collect())]);
        }
        let (turned, rest): (Vec<_>, Vec<_>) = self.slots.iter().partition(|s| s.what == "angle");
        let mut out = vec![];
        // The angle comes first: it decides where the light rests.
        if let (Some(f), false) = (angle(&function), turned.is_empty()) {
            out.push(one(f, turned.iter().map(|s| DmxRange { state: None, ..s.range() }).collect()));
        }
        if !rest.is_empty() {
            out.push(one(function, rest.iter().map(|s| s.range()).collect()));
        }
        Ok(out)
    }

    /// From the channels at one address.
    fn of(here: Vec<Channel>) -> Part {
        let blank = |kind: &str| Part { kind: kind.into(), name: String::new(), value: 0, slots: vec![], each: false, only: vec![], kept: vec![] };
        let bare = |c: &Channel| Channel { offset: 0, beams: vec![], ..c.clone() };
        let known = |f: &Function| PARTS.iter().find(|p| function(p.0).as_ref() == Some(f)).map(|p| p.0);
        let turning = |f: &Function| PARTS.iter().find(|p| function(p.0).as_ref().and_then(angle).as_ref() == Some(f)).map(|p| p.0);
        let slots = |c: &Channel| c.ranges.iter().map(Slot::of).collect::<Vec<_>>();
        let angles = |c: &Channel| c.ranges.iter().map(|r| Slot { what: "angle".into(), ..Slot::of(r) }).collect::<Vec<_>>();
        let part = match &here[..] {
            [c] if matches!(c.function, Function::Unsupported(_)) && c.ranges.len() == 1 && c.ranges[0].from == c.ranges[0].to => Part { value: c.ranges[0].from, ..blank("fixed") },
            [c @ Channel { function: f @ (Function::Extra(_) | Function::Command), .. }] if !c.ranges.is_empty() => Part {
                name: if let Function::Extra(n) = f { n.clone() } else { String::new() },
                value: c.ranges[0].from,
                slots: c.ranges[1..].iter().map(Slot::of).collect(),
                ..blank(if *f == Function::Command { "command" } else { "own" })
            },
            [c] => match (known(&c.function), turning(&c.function)) {
                (Some(k), _) if k != "fixed" => Some(Part { slots: slots(c), ..blank(k) }),
                (_, Some(k)) => Some(Part { slots: angles(c), ..blank(k) }),
                _ => None,
            }.unwrap_or(blank(KEPT)),
            [a, b] if turning(&a.function).is_some() && turning(&a.function) == known(&b.function) => {
                Part { slots: angles(a).into_iter().chain(slots(b)).collect(), ..blank(known(&b.function).unwrap_or(KEPT)) }
            }
            _ => blank(KEPT),
        };
        // Whatever these words cannot say stays as it is.
        let bare: Vec<Channel> = here.iter().map(bare).collect();
        if part.kind != KEPT && part.channels().is_ok_and(|c| c.iter().map(|c| (&c.function, &c.ranges, &c.when)).eq(bare.iter().map(|c| (&c.function, &c.ranges, &c.when)))
            || part.kind == "fixed" && bare[0].when.is_none()) {
            part
        } else {
            Part { kept: bare, ..blank(KEPT) }
        }
    }
}

/// A light type described by hand.
#[derive(Clone, Debug, PartialEq)]
pub struct Own {
    pub name: String,
    pub parts: Vec<Part>,
    /// A strip of any length: every LED has these channels.
    pub per_pixel: bool,
    /// How often the channels marked `each` come one after the other.
    pub heads: u16,
    /// Heads side by side, if they form several rows; else 0.
    pub columns: u16,
    /// Every second row is wired backwards.
    pub snake: bool,
    pub pan: f64,
    pub tilt: f64,
    /// Heads per ring from the middle, taken over from a round light.
    pub rings: Vec<u16>,
    /// Taken from a light that has what is a mistake elsewhere, such as two strobes.
    pub odd: bool,
}

impl Default for Own {
    fn default() -> Own {
        Own { name: String::new(), parts: vec![Part::new("dimmer")], per_pixel: false, heads: 1, columns: 0, snake: false, pan: 540.0, tilt: 270.0, rings: vec![], odd: false }
    }
}

impl Own {
    /// How far apart the heads are, and where each part begins.
    pub fn offsets(&self) -> Vec<(u32, u32)> {
        let heads = self.repeats();
        let (mut at, mut out) = (0, vec![]);
        let mut i = 0;
        while i < self.parts.len() {
            let run = self.parts[i..].iter().take_while(|p| p.each == self.parts[i].each).count() as u32;
            let times = if self.parts[i].each { heads } else { 1 };
            out.extend((0..run).map(|k| (at + k, if times > 1 { run } else { 0 })));
            at += run * times;
            i += run as usize;
        }
        out
    }

    fn repeats(&self) -> u32 {
        if self.per_pixel { 1 } else { self.heads.max(1) as u32 }
    }

    /// Channels of the light, or of one LED of a strip.
    pub fn footprint(&self) -> u32 {
        self.parts.iter().map(|p| if p.each { self.repeats() } else { 1 }).sum()
    }

    /// Which head the nth one in the order of channels is on the light.
    fn head(&self, n: u16) -> u16 {
        let c = self.columns;
        if self.snake && c > 1 && n / c % 2 == 1 { n / c * c + (c - 1 - n % c).min(self.heads - 1 - n / c * c) } else { n }
    }

    fn channels(&self) -> Result<Vec<Channel>, String> {
        let mut out = vec![];
        let heads = self.repeats() as u16;
        for (p, (at, step)) in self.parts.iter().zip(self.offsets()) {
            let made = p.channels()?;
            for n in 0..if p.each { heads } else { 1 } {
                let beams = if p.each && heads > 1 { vec![self.head(n)] } else if heads > 1 { p.only.clone() } else { vec![] };
                out.extend(made.iter().map(|c| Channel { offset: (at + step * n as u32) as u16, beams: if beams.is_empty() && heads > 1 { c.beams.clone() } else { beams.clone() }, ..c.clone() }));
            }
        }
        // Stable, so that an angle stays before its rotation.
        out.sort_by_key(|c| c.offset);
        Ok(out)
    }

    pub fn build(&self) -> Result<Profile, String> {
        if self.name.trim().is_empty() {
            return Err("give the light type a name".into());
        }
        let n = self.footprint();
        if n == 0 || n > 512 {
            return Err(if n == 0 { "a light needs 1 to 512 channels".into() } else { format!("a light needs 1 to 512 channels, and this has {n}") });
        }
        if let Some(b) = self.parts.iter().filter(|p| !p.each && self.repeats() > 1).flat_map(|p| &p.only).find(|b| **b as u32 >= self.repeats()) {
            return Err(format!("there is no head {}", b + 1));
        }
        for (i, p) in self.parts.iter().enumerate().filter(|_| !self.odd) {
            if !matches!(p.kind.as_str(), "fixed" | "command" | KEPT) && self.parts[..i].iter().any(|q| q.kind == p.kind && q.name.trim() == p.name.trim() && q.only == p.only) {
                let twice = format!("\"{}\" is in the list twice", if p.kind == "own" { p.name.trim() } else { label(&p.kind) });
                let split = self.parts[..i].iter().any(|q| q.kind == p.kind && q.each != p.each);
                return Err(if split { format!("{twice}. Let the one for the whole light be \"Something else\" that stays at 255") } else { twice });
            }
        }
        let has = |k: &str| self.parts.iter().any(|p| p.kind == k);
        for (fine, coarse) in [("pan_fine", "pan"), ("tilt_fine", "tilt"), ("dimmer_fine", "dimmer"), ("zoom_fine", "zoom"), ("focus_fine", "focus"), ("iris_fine", "iris")] {
            if has(fine) && !has(coarse) && !self.odd {
                return Err("a fine channel needs its main channel too".into());
            }
        }
        for (turn, wheel) in [("gobo_turn", "gobo"), ("gobo2_turn", "gobo2"), ("prism_turn", "prism")] {
            if has(turn) && !has(wheel) && !self.odd {
                return Err(format!("\"{}\" needs a channel \"{}\" too", label(turn), label(wheel)));
            }
        }
        if self.repeats() > 1 && !self.parts.iter().any(|p| p.each || !p.only.is_empty() || p.kept.iter().any(|c| !c.beams.is_empty())) {
            return Err("say which channels every head has".into());
        }
        let range = |k: &str, v: f64| if has(k) { v.clamp(1.0, 1080.0) } else { 0.0 };
        let rows = self.repeats() > 1 && self.columns > 0 && self.columns < self.heads;
        Ok(Profile {
            id: Uuid::new_v4(),
            manufacturer: "Own".into(),
            name: self.name.trim().into(),
            comments: None,
            pan_range: range("pan", self.pan),
            tilt_range: range("tilt", self.tilt),
            per_pixel: self.per_pixel,
            columns: if rows { self.columns } else { 0 },
            rings: if !rows && self.rings.iter().map(|r| *r as u32).sum::<u32>() == self.repeats() { self.rings.clone() } else { vec![] },
            modes: vec![Mode { name: None, footprint: n as u16, channels: self.channels()? }],
        })
    }

    /// The description of a light type in one of its modes.
    pub fn read(p: &Profile, mode: usize) -> Result<Own, String> {
        let m = p.modes.get(mode).ok_or("this light type has no such mode")?;
        let mut at: BTreeMap<u16, Vec<Channel>> = BTreeMap::new();
        for c in &m.channels {
            at.entry(c.offset).or_default().push(c.clone());
        }
        let count = m.channels.iter().flat_map(|c| &c.beams).max().map_or(1, |b| b.saturating_add(1));
        let mut own = Own {
            name: p.name.clone(), parts: vec![], per_pixel: p.per_pixel, heads: if p.per_pixel { 1 } else { count }, columns: p.columns, snake: false,
            pan: if p.pan_range > 0.0 { p.pan_range } else { 540.0 }, tilt: if p.tilt_range > 0.0 { p.tilt_range } else { 270.0 },
            rings: p.rings.clone(), odd: false,
        };
        let beamed = |o: u16| own.heads > 1 && at.get(&o).is_some_and(|c| c.iter().any(|c| !c.beams.is_empty()));
        let mut regular = true;
        let mut o = 0;
        while o < m.footprint {
            let part = |o: u16| at.get(&o).cloned().map_or(Part::new("fixed"), Part::of);
            if !beamed(o) {
                own.parts.push(part(o));
                o += 1;
                continue;
            }
            let run = (o..m.footprint).take_while(|x| beamed(*x)).count() as u16;
            if run % count != 0 {
                regular = false;
                break;
            }
            own.parts.extend((o..o + run / count).map(|o| Part { each: true, ..part(o) }));
            o += run;
        }
        // The same channels must come out again.
        let same = |own: &Own| own.channels().is_ok_and(|new| {
            let key = |c: &Channel| (c.offset, format!("{:?}", c.function), c.beams.clone());
            let set = |c: &[Channel]| c.iter().filter(|c| !matches!(c.function, Function::Unsupported(_))).map(key).collect::<BTreeSet<_>>();
            set(&new) == set(&m.channels)
        });
        if !regular || !same(&own) {
            own.snake = true;
            if !regular || !same(&own) {
                // Not head by head: say it for every channel.
                own.snake = false;
                own.parts = (0..m.footprint).map(|o| {
                    let Some(here) = at.get(&o) else { return Part::new("fixed") };
                    let only = here[0].beams.clone();
                    if here.iter().all(|c| c.beams == only) {
                        Part { only, ..Part::of(here.clone()) }
                    } else {
                        Part { kept: here.iter().map(|c| Channel { offset: 0, ..c.clone() }).collect(), kind: KEPT.into(), ..Part::new("fixed") }
                    }
                }).collect();
            }
        }
        own.odd = own.build().is_err();
        Ok(own)
    }
}

impl Show {
    /// Puts a corrected light type in the place of the old one with its id.
    /// Gobos and colours that got another name keep their name in presets.
    pub fn correct_type(&mut self, new: Profile) -> Result<Swapped, String> {
        let Some(old) = self.profiles.remove(&new.id) else { return Ok(Swapped::default()) };
        let stand_in = Uuid::new_v4();
        let names = renamed(&old, &new);
        let mut by_leds: BTreeMap<u16, Vec<Uuid>> = BTreeMap::new();
        for f in self.fixtures.iter_mut().filter(|f| f.profile == new.id) {
            f.profile = stand_in;
            by_leds.entry(f.pixels).or_default().push(f.id);
        }
        self.profiles.insert(stand_in, Profile { id: stand_in, ..old });
        let ids: BTreeSet<Uuid> = by_leds.values().flatten().copied().collect();
        let looks = self.presets.values_mut().filter_map(|p| match &mut p.body { PresetBody::Look { look, .. } => Some(look), _ => None });
        for (_, l) in looks.flatten().chain(self.defaults.iter_mut()).filter(|l| ids.contains(l.0)) {
            for (prop, value) in l.beams.values_mut().chain([&mut l.all]).flatten() {
                if let Value::State(s) = value {
                    if let Some(n) = names.get(&(prop.clone(), s.clone())) {
                        *s = n.clone();
                    }
                }
            }
        }
        let mut out = Swapped::default();
        for (leds, ids) in by_leds {
            let mode = self.fixtures.iter().find(|f| f.id == ids[0]).map_or(0, |f| f.mode).min(new.modes.len().saturating_sub(1));
            let done = self.change_type(&ids, new.clone(), mode, leds)?;
            out.moved.extend(done.moved);
            out.lost.extend(done.lost);
        }
        out.lost.sort();
        out.lost.dedup();
        self.profiles.remove(&stand_in);
        self.profiles.insert(new.id, new);
        Ok(out)
    }
}

/// States by what the same DMX values are called now.
fn renamed(old: &Profile, new: &Profile) -> BTreeMap<(Prop, String), String> {
    let mut out = BTreeMap::new();
    let all = |p: &Profile| p.modes.first().map(|m| m.channels.clone()).unwrap_or_default();
    let now = all(new);
    for c in all(old) {
        let prop = match &c.function {
            Function::Gobo(n) => Prop::Gobo(*n),
            Function::ColorWheel(n) => Prop::ColorWheel(*n),
            Function::Extra(n) => crate::extra::choice(n),
            Function::Prism(n) => Prop::Other(format!("prismType{}", n + 1)),
            _ => continue,
        };
        let Some(there) = now.iter().find(|d| d.function == c.function) else { continue };
        let named = |s: &str| there.ranges.iter().any(|r| r.state.as_deref() == Some(s));
        for r in &c.ranges {
            let Some(was) = r.state.as_ref().filter(|s| !named(s) && s.as_str() != "open") else { continue };
            let middle = (r.from as u16 + r.to as u16) / 2;
            let hit = there.ranges.iter().find(|r| (r.from.min(r.to) as u16..=r.from.max(r.to) as u16).contains(&middle));
            if let Some(s) = hit.and_then(|h| h.state.clone()).filter(|s| s != "open") {
                out.entry((prop.clone(), was.clone())).or_insert(s);
            }
        }
    }
    out
}
