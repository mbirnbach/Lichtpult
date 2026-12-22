//! Adding, moving and removing lights, and the light types that need no file.

use crate::model::*;
use uuid::Uuid;

/// Channel kinds for describing a light by hand: key and label. The guide of a
/// light lists its channels in this way.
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
    ("zoom", "Zoom"),
    ("focus", "Focus"),
    ("iris", "Iris"),
    ("frost", "Frost"),
    ("fog", "Fog"),
    ("fixed", "Something else"),
];

/// Distance between new lights on the plan.
const GAP: f64 = 30.0;
/// Lights per row before a new one starts.
const ROW: usize = 12;
pub(crate) const SIZE: f64 = 9.0;
pub const LAST_UNIVERSE: u16 = 32767;

/// One channel of a hand-made light.
#[derive(Clone, Debug, PartialEq)]
pub struct Part {
    pub kind: String,
    /// What a "fixed" channel stays at.
    pub value: u8,
}

impl Part {
    pub fn new(kind: &str) -> Part {
        Part { kind: kind.into(), value: 0 }
    }

    fn channel(&self, offset: u16) -> Option<Channel> {
        let range = |from, to, state: Option<&str>| DmxRange { from, to, state: state.map(Into::into), physical: None };
        let mut ranges = vec![range(0, 255, None)];
        let color = |n: &str| Function::Color(n.into());
        let function = match self.kind.as_str() {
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
            "color_temperature" => {
                ranges[0].physical = Some((2700.0, 6500.0));
                Function::ColorTemperature
            }
            "cyan" => color("Cyan"),
            "magenta" => color("Magenta"),
            "yellow" => color("Yellow"),
            "strobe" => {
                // The usual layout: off at the bottom, then slow to fast.
                ranges = vec![range(0, 9, Some("open")), range(10, 255, Some("strobe"))];
                Function::Shutter
            }
            "pan" => Function::Pan,
            "pan_fine" => Function::PanFine,
            "tilt" => Function::Tilt,
            "tilt_fine" => Function::TiltFine,
            "zoom" => {
                ranges[0].physical = Some((10.0, 60.0));
                Function::Zoom
            }
            "focus" => Function::Focus,
            "iris" => Function::Iris,
            "frost" => Function::Frost,
            "fog" => Function::Fog,
            "fixed" => {
                ranges = vec![range(self.value, self.value, None)];
                Function::Unsupported("Fixed".into())
            }
            _ => return None,
        };
        Some(Channel { offset, function, beams: vec![], ranges })
    }
}

fn mode(name: Option<&str>, parts: &[Part]) -> Result<Mode, String> {
    if parts.is_empty() || parts.len() > 512 {
        return Err("a light needs 1 to 512 channels".into());
    }
    let mut channels = vec![];
    for (i, p) in parts.iter().enumerate() {
        if p.kind != "fixed" && parts[..i].iter().any(|q| q.kind == p.kind) {
            let label = PARTS.iter().find(|x| x.0 == p.kind).map_or("", |x| x.1);
            return Err(format!("\"{label}\" is in the list twice"));
        }
        channels.push(p.channel(i as u16).ok_or_else(|| format!("there is no channel kind \"{}\"", p.kind))?);
    }
    Ok(Mode { name: name.map(Into::into), footprint: parts.len() as u16, channels })
}

impl Profile {
    /// A light described channel by channel. `per_pixel` repeats the channels
    /// for every LED.
    pub fn from_parts(name: &str, parts: &[Part], per_pixel: bool, pan: f64, tilt: f64) -> Result<Profile, String> {
        if name.trim().is_empty() {
            return Err("give the light type a name".into());
        }
        let has = |k: &str| parts.iter().any(|p| p.kind == k);
        for (fine, coarse) in [("pan_fine", "pan"), ("tilt_fine", "tilt"), ("dimmer_fine", "dimmer")] {
            if has(fine) && !has(coarse) {
                return Err("a fine channel needs its main channel too".into());
            }
        }
        let range = |k: &str, v: f64| if has(k) { v.clamp(1.0, 1080.0) } else { 0.0 };
        Ok(Profile {
            id: Uuid::new_v4(),
            manufacturer: "Own".into(),
            name: name.trim().into(),
            comments: None,
            pan_range: range("pan", pan),
            tilt_range: range("tilt", tilt),
            per_pixel,
            columns: 0,
            rings: vec![],
            modes: vec![mode(None, parts)?],
        })
    }

    /// Can we make it shine (or steam) in this mode? Some only run programs.
    pub fn lights_up(&self, mode: usize) -> bool {
        let works = |c: &Channel| matches!(c.function, Function::Dimmer | Function::Color(_) | Function::Fog | Function::Shutter);
        self.modes.get(mode).is_some_and(|m| m.channels.iter().any(works))
    }

    pub fn mode_label(&self, i: usize) -> String {
        let Some(m) = self.modes.get(i) else { return "?".into() };
        let n = if m.footprint == 1 { "1 channel".into() } else { format!("{} channels", m.footprint) };
        let n = if self.per_pixel { format!("{n} per LED") } else { n };
        match &m.name {
            // "8-channel" says it already.
            Some(name) if !self.per_pixel && name.to_lowercase().starts_with(&format!("{}-ch", m.footprint)) => name.clone(),
            Some(name) => format!("{name} ({n})"),
            None => n,
        }
    }
}

/// Light types every show can use. Their ids never change.
pub fn generic() -> Vec<Profile> {
    let make = |n: u128, name: &str, per_pixel: bool, modes: &[(&str, &str)]| {
        let modes = modes.iter().filter_map(|(label, parts)| {
            let parts: Vec<Part> = parts.split(' ').map(Part::new).collect();
            mode((!label.is_empty()).then_some(*label), &parts).ok()
        }).collect::<Vec<_>>();
        let heads = modes.iter().any(|m| m.channels.iter().any(|c| c.function == Function::Pan));
        Profile {
            id: Uuid::from_u128(0x4c69_6368_7477_8000_8000_0000_0000_0000 + n),
            manufacturer: "Generic".into(), name: name.into(), comments: None,
            pan_range: if heads { 540.0 } else { 0.0 }, tilt_range: if heads { 270.0 } else { 0.0 },
            per_pixel, columns: 0, rings: vec![], modes,
        }
    };
    vec![
        make(1, "Dimmer", false, &[("", "dimmer")]),
        make(2, "LED PAR", false, &[
            ("RGB", "red green blue"),
            ("RGBW", "red green blue white"),
            ("RGBA", "red green blue amber"),
            ("RGBWA + UV", "red green blue white amber uv"),
            ("Dimmer, RGB", "dimmer red green blue"),
            ("Dimmer, RGBW", "dimmer red green blue white"),
            ("Dimmer, RGB, strobe", "dimmer red green blue strobe"),
            ("Dimmer, RGBW, strobe", "dimmer red green blue white strobe"),
            ("Dimmer, strobe, RGB", "dimmer strobe red green blue"),
            ("Dimmer, strobe, RGBW", "dimmer strobe red green blue white"),
        ]),
        make(3, "LED white", false, &[("Warm, cool", "warm_white cool_white"), ("Dimmer, warm, cool", "dimmer warm_white cool_white")]),
        make(4, "LED strip", true, &[("RGB", "red green blue"), ("RGBW", "red green blue white")]),
        make(5, "Moving head", false, &[
            ("Dimmer, RGBW", "pan tilt dimmer red green blue white"),
            ("16 bit, dimmer, RGBW", "pan pan_fine tilt tilt_fine dimmer red green blue white"),
            ("16 bit, dimmer, strobe, RGBW", "pan pan_fine tilt tilt_fine dimmer strobe red green blue white"),
        ]),
        make(6, "Strobe light", false, &[("Dimmer, speed", "dimmer strobe"), ("Speed, dimmer", "strobe dimmer")]),
        make(7, "Fog machine", false, &[("", "fog")]),
    ]
}

/// LEDs per row, and the size on the plan.
pub(crate) fn drawing(profile: &Profile, m: &Mode, pixels: u16) -> (u16, (f64, f64)) {
    // Lights with many beams show them all, in a line or in rows.
    let beams = if profile.per_pixel { pixels } else {
        m.channels.iter().flat_map(|c| &c.beams).max().map_or(1, |b| b.saturating_add(1))
    };
    let columns = if profile.per_pixel || beams < 2 { 0 } else { profile.columns };
    let size = if columns > 0 {
        let n = |v: u16| (v as f64 * 4.0).clamp(SIZE, 80.0);
        (n(columns), n(beams.div_ceil(columns)))
    } else if beams > if profile.per_pixel { 1 } else { 5 } {
        ((beams as f64 * 1.5).clamp(20.0, 120.0), SIZE)
    } else {
        (SIZE, SIZE)
    };
    (columns, size)
}

/// Lights to add.
pub struct NewLights {
    pub profile: Profile,
    pub mode: usize,
    /// "MH6" goes on with MH7.
    pub name: String,
    pub count: u16,
    /// LEDs of a strip.
    pub pixels: u16,
    pub universe: u16,
    /// Zero-based.
    pub address: u16,
}

/// Splits "MH06" into "MH", 6 and the digits it had.
fn numbered(name: &str) -> (&str, Option<(u32, usize)>) {
    let stem = name.trim_end_matches(|c: char| c.is_ascii_digit());
    let digits = &name[stem.len()..];
    (stem, digits.parse().ok().map(|n| (n, digits.len())))
}

impl Show {
    fn span(&self, f: &Fixture) -> (u32, u32) {
        (f.address as u32, f.address as u32 + self.footprint(f) as u32)
    }

    /// The light that has one of these channels.
    pub fn occupant(&self, universe: u16, from: u32, to: u32, except: Option<Uuid>) -> Option<&Fixture> {
        self.fixtures.iter().find(|f| {
            let (a, b) = self.span(f);
            f.universe == universe && Some(f.id) != except && a < to && from < b
        })
    }

    /// The first room for so many channels in a row: universe and address.
    pub fn free_address(&self, channels: u32) -> (u16, u16) {
        let mut all: Vec<u16> = self.universes.iter().map(|u| u.number).collect();
        all.sort();
        let next = all.last().map_or(1, |n| n.saturating_add(1).min(LAST_UNIVERSE));
        for u in all {
            let mut at = 0;
            while at + channels.max(1) <= 512 {
                match self.occupant(u, at, at + channels.max(1), None) {
                    None => return (u, at as u16),
                    // Lights without channels must not stop the search.
                    Some(f) => at = self.span(f).1.max(at + 1),
                }
            }
        }
        (next, 0)
    }

    /// Why these channels cannot be used, if so.
    pub fn address_problem(&self, universe: u16, address: u16, channels: u32) -> Option<String> {
        let (from, to) = (address as u32, address as u32 + channels);
        if !(1..=LAST_UNIVERSE).contains(&universe) {
            return Some(format!("universes go from 1 to {LAST_UNIVERSE}"));
        }
        if to > 512 {
            return Some(format!("needs channels {} to {to}, but a universe ends at 512", from + 1));
        }
        self.occupant(universe, from, to, None).map(|f| {
            let (a, b) = self.span(f);
            format!("{} already has channels {} to {b}", f.name, a + 1)
        })
    }

    /// A name for the next light of this type.
    pub fn light_name(&self, profile: &Profile) -> String {
        let last = self.fixtures.iter().rev().find(|f| f.profile == profile.id).map(|f| f.name.clone());
        let stem = match &last {
            Some(n) => numbered(n).0.to_string(),
            None => profile.name.split([' ', '-']).filter_map(|w| w.chars().next()).filter(|c| c.is_alphanumeric()).take(3).collect::<String>().to_uppercase(),
        };
        self.free_name(&format!("{stem}1"))
    }

    fn free_name(&self, wanted: &str) -> String {
        let taken = |n: &str| self.fixtures.iter().any(|f| f.name.eq_ignore_ascii_case(n));
        let (stem, number) = numbered(wanted);
        let (mut n, width) = number.unwrap_or((2, 1));
        let mut name = wanted.to_string();
        while taken(&name) {
            name = format!("{stem}{n:0width$}");
            n += 1;
        }
        name
    }

    pub(crate) fn universe(&mut self, number: u16) {
        if !self.universes.iter().any(|u| u.number == number) {
            self.universes.push(Universe { number, label: String::new(), refresh_hz: 40.0, priority: 100 });
            self.universes.sort_by_key(|u| u.number);
        }
    }

    /// Adds lights at addresses in a row and in a line on the plan, below what is there.
    pub fn add_lights(&mut self, new: NewLights) -> Result<Vec<Uuid>, String> {
        let NewLights { profile, mode, name, count, pixels, universe, address } = new;
        let m = profile.modes.get(mode).ok_or("this light type has no such mode")?;
        if !(1..=512).contains(&count) {
            return Err("add 1 to 512 lights at a time".into());
        }
        let pixels = if profile.per_pixel { pixels.max(1) } else { 1 };
        let each = m.footprint as u32 * pixels as u32;
        if let Some(p) = self.address_problem(universe, address, each * count as u32) {
            return Err(p);
        }
        let first = if name.trim().is_empty() { self.light_name(&profile) } else { name.trim().to_string() };
        let (columns, (wide, tall)) = drawing(&profile, m, pixels);
        let gap = GAP.max(wide + 10.0);
        let below = GAP.max(tall + 10.0);
        let low = self.fixtures.iter().filter_map(|f| f.placement.as_ref()).map(|p| p.y).reduce(f64::min);
        let middle = {
            let x = self.fixtures.iter().filter_map(|f| f.placement.as_ref()).map(|p| p.x);
            let (a, b) = x.fold((f64::MAX, f64::MIN), |(a, b), x| (a.min(x), b.max(x)));
            if a <= b { (a + b) / 2.0 } else { 0.0 }
        };
        let head = m.channels.iter().any(|c| c.function == Function::Pan);
        self.universe(universe);
        let mut ids = vec![];
        let mut name = first;
        for i in 0..count as usize {
            let in_row = (count as usize - i / ROW * ROW).min(ROW);
            let x = middle + ((i % ROW) as f64 - (in_row - 1) as f64 / 2.0) * gap;
            let y = low.map_or(0.0, |y| y - below) - (i / ROW) as f64 * below;
            name = self.free_name(&name);
            let id = Uuid::new_v4();
            self.fixtures.push(Fixture {
                id, name: name.clone(), profile: profile.id, mode, universe,
                address: (address as u32 + each * i as u32) as u16,
                pixels, columns, ignores_master: false, disabled: false,
                pan_limits: (None, None), tilt_limits: (None, None),
                placement: Some(Placement {
                    x, y, height_m: None,
                    // Down on the plan, where the audience usually is.
                    home_deg: if head { -90.0 } else { 0.0 },
                    rotation_deg: 0.0, pan_inverted: false, size: (wide, tall),
                    line: if columns == 0 && wide > SIZE { vec![(x - wide / 2.0, y), (x + wide / 2.0, y)] } else { vec![] },
                }),
            });
            ids.push(id);
        }
        self.profiles.entry(profile.id).or_insert(profile);
        Ok(ids)
    }

    /// Changes a light. The same address as another light of the same type is
    /// fine: both then do the same.
    pub fn set_light(&mut self, new: Fixture) -> Result<(), String> {
        let at = self.fixtures.iter().position(|f| f.id == new.id).ok_or("this light is gone")?;
        let old = self.fixtures[at].clone();
        if new.name.trim().is_empty() {
            return Err("give the light a name".into());
        }
        if new.name != old.name && self.fixtures.iter().any(|f| f.id != new.id && f.name.eq_ignore_ascii_case(new.name.trim())) {
            return Err(format!("there is a light \"{}\" already", new.name.trim()));
        }
        let where_ = |f: &Fixture| (f.universe, f.address, f.profile, f.mode, f.pixels);
        if where_(&new) != where_(&old) {
            if self.mode(&new).is_none() {
                return Err("this light type has no such mode".into());
            }
            let (from, to) = self.span(&new);
            let twin = |f: &Fixture| (f.address, f.profile, f.mode, f.pixels) == (new.address, new.profile, new.mode, new.pixels);
            // Without the light itself, and without its twins.
            let mut rest = Show { profiles: self.profiles.clone(), fixtures: self.fixtures.clone(), ..Show::default() };
            rest.fixtures.retain(|f| f.id != new.id && !(f.universe == new.universe && twin(f)));
            if let Some(p) = rest.address_problem(new.universe, new.address, to - from) {
                return Err(format!("{}: {p}", new.name.trim()));
            }
        }
        self.universe(new.universe);
        self.fixtures[at] = Fixture { name: new.name.trim().into(), ..new };
        Ok(())
    }

    /// Puts lights at places on the plan.
    pub fn place_lights(&mut self, places: &[(Uuid, f64, f64)]) -> Result<(), String> {
        for (id, x, y) in places {
            if !x.is_finite() || !y.is_finite() {
                return Err("a place needs two numbers".into());
            }
            let f = self.fixtures.iter_mut().find(|f| f.id == *id).ok_or("this light is gone")?;
            let p = f.placement.get_or_insert(Placement {
                x: *x, y: *y, height_m: None, home_deg: -90.0, rotation_deg: 0.0, pan_inverted: false, size: (SIZE, SIZE), line: vec![],
            });
            let (dx, dy) = (x - p.x, y - p.y);
            (p.x, p.y) = (*x, *y);
            for q in &mut p.line {
                *q = (q.0 + dx, q.1 + dy);
            }
        }
        Ok(())
    }

    /// Takes lights away, also from presets, effects and defaults.
    pub fn remove_lights(&mut self, ids: &[Uuid]) {
        self.fixtures.retain(|f| !ids.contains(&f.id));
        self.defaults.retain(|f, _| !ids.contains(f));
        self.leave_groups(ids);
        for p in self.presets.values_mut() {
            if let PresetBody::Look { look, effects } = &mut p.body {
                look.retain(|f, _| !ids.contains(f));
                for e in effects.iter_mut() {
                    e.fixtures.retain(|f| !ids.contains(&f.id));
                }
                effects.retain(|e| !e.fixtures.is_empty());
            }
        }
    }
}

impl Placement {
    /// Turns the light on the plan, a strip around its middle.
    pub fn turn(&mut self, degrees: f64) {
        self.home_deg = wrap(self.home_deg + degrees);
        self.rotation_deg = wrap(self.rotation_deg + degrees);
        let (lo, hi) = self.line.iter().fold(((f64::MAX, f64::MAX), (f64::MIN, f64::MIN)), |(a, b), p| {
            ((a.0.min(p.0), a.1.min(p.1)), (b.0.max(p.0), b.1.max(p.1)))
        });
        let c = ((lo.0 + hi.0) / 2.0, (lo.1 + hi.1) / 2.0);
        let (s, k) = degrees.to_radians().sin_cos();
        for p in &mut self.line {
            let (x, y) = (p.0 - c.0, p.1 - c.1);
            *p = (c.0 + x * k - y * s, c.1 + x * s + y * k);
        }
    }
}

/// -180 up to 180, without 180 becoming -180.
fn wrap(d: f64) -> f64 {
    let r = d.rem_euclid(360.0);
    if r > 180.0 { r - 360.0 } else { r }
}
