//! Another type for lights that are in the show already: the venue has
//! different ones, or an import only had a stand-in. Looks, effects and places
//! stay, as far as the new light can do the same.

use crate::{model::*, patch::{drawing, SIZE}};
use std::collections::{BTreeMap, BTreeSet};
use uuid::Uuid;

/// What a change of type means for the show.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Swapped {
    /// Lights that did not fit at their address any more.
    pub moved: Vec<Uuid>,
    /// Used in presets or effects, but not in the new light: "gobos".
    pub lost: Vec<&'static str>,
}

/// How a light gets its colours.
#[derive(Clone, Copy, PartialEq)]
enum Paint {
    Mixed,
    Wheel,
    None,
}

impl Swapped {
    /// In a sentence, if there is something to know.
    pub fn note(&self) -> Option<String> {
        let moved = match self.moved.len() {
            0 => None,
            1 => Some("1 light gets a new address, so set it on the light too.".to_string()),
            n => Some(format!("{n} lights get new addresses, so set them on the lights too.")),
        };
        let lost = match &self.lost[..] {
            [] => None,
            [one] => Some(one.to_string()),
            [all @ .., last] => Some(format!("{} and {last}", all.join(", "))),
        }.map(|l| format!("Your presets use {l}, which the new type can't do."));
        moved.into_iter().chain(lost).reduce(|a, b| format!("{a} {b}"))
    }
}

impl Show {
    fn paint(&self, f: &Fixture) -> Paint {
        if self.can(f, crate::effect::Kind::Colour) {
            Paint::Mixed
        } else if self.mode(f).is_some_and(|(_, m)| m.channels.iter().any(|c| c.function == Function::ColorWheel(0))) {
            Paint::Wheel
        } else {
            Paint::None
        }
    }

    /// Makes these lights another type. They keep their address if the new
    /// type fits there, else they get a free one.
    pub fn change_type(&mut self, ids: &[Uuid], profile: Profile, mode: usize, pixels: u16) -> Result<Swapped, String> {
        let m = profile.modes.get(mode).cloned().ok_or("this light type has no such mode")?;
        let pixels = if profile.per_pixel { pixels.clamp(1, 512) } else { 1 };
        let channels = if profile.per_pixel { m.footprint as u32 * pixels as u32 } else { m.footprint as u32 };
        if channels > 512 {
            return Err(format!("needs {channels} channels, but a universe has 512"));
        }
        let ids: BTreeSet<Uuid> = ids.iter().copied().collect();
        let old: Vec<Fixture> = self.fixtures.iter().filter(|f| ids.contains(&f.id)).cloned().collect();
        if old.is_empty() || old.len() < ids.len() {
            return Err("this light is gone".into());
        }
        let before = Show { profiles: self.profiles.clone(), ..Show::default() };
        let (columns, size) = drawing(&profile, &m, pixels);
        let id = profile.id;
        self.profiles.entry(id).or_insert(profile);
        // A show can have another version of the type, and that one counts.
        if self.profiles[&id].modes.get(mode).is_none_or(|k| k.footprint != m.footprint) {
            return Err("this show has another version of this light type, without this mode".into());
        }

        let mut out = Swapped::default();
        let at = self.addresses(&old, channels, &mut out.moved);
        let mut lost = BTreeSet::new();
        for was in &old {
            let mut f = was.clone();
            (f.profile, f.mode, f.pixels, f.columns, f.hue) = (id, mode, pixels, columns, None);
            (f.universe, f.address) = at[&(was.universe, was.address, before.footprint(was))];
            self.universe(f.universe);
            let turns = |s: &Show, f: &Fixture| s.mode(f).is_some_and(|(_, m)| m.channels.iter().any(|c| c.function == Function::Pan));
            let (headed, heads) = (turns(&before, was), turns(self, &f));
            if let Some(p) = &mut f.placement {
                let same = before.mode(was).is_some_and(|(p, m)| drawing(p, m, was.pixels) == (columns, size));
                if !same {
                    let strip = columns == 0 && size.0 > SIZE;
                    // A strip keeps the way it was laid.
                    if !strip {
                        p.line.clear();
                    } else if p.line.is_empty() {
                        let (s, c) = p.rotation_deg.to_radians().sin_cos();
                        let (dx, dy) = (size.0 / 2.0 * c, size.0 / 2.0 * s);
                        p.line = vec![(p.x - dx, p.y - dy), (p.x + dx, p.y + dy)];
                    }
                    p.size = size;
                }
                if heads && !headed {
                    // Towards the audience, as new heads do.
                    p.home_deg = (p.rotation_deg - 90.0 + 180.0).rem_euclid(360.0) - 180.0;
                }
            }
            if let Some(here) = self.fixtures.iter_mut().find(|x| x.id == f.id) {
                *here = f.clone();
            }
            self.carry_over(&before, was, &f, &mut lost);
        }
        out.lost = lost.into_iter().collect();
        Ok(out)
    }

    /// New places by old ones, so that lights doing the same go on doing it.
    fn addresses(&self, old: &[Fixture], channels: u32, moved: &mut Vec<Uuid>) -> BTreeMap<(u16, u16, u16), (u16, u16)> {
        let ids: BTreeSet<Uuid> = old.iter().map(|f| f.id).collect();
        // Everyone else, and then one after the other the changed ones.
        let mut rest = Show { universes: self.universes.clone(), profiles: self.profiles.clone(), ..Show::default() };
        rest.fixtures = self.fixtures.iter().filter(|f| !ids.contains(&f.id)).cloned().collect();
        let spot = Uuid::new_v4();
        let block = Mode { name: None, footprint: channels as u16, channels: vec![] };
        rest.profiles.insert(spot, Profile {
            id: spot, manufacturer: String::new(), name: String::new(), comments: None, pan_range: 0.0, tilt_range: 0.0,
            per_pixel: false, columns: 0, rings: vec![], modes: vec![block],
        });
        let take = |rest: &mut Show, (universe, address): (u16, u16)| {
            let name = "another of these lights".into();
            rest.universe(universe);
            rest.fixtures.push(Fixture { id: Uuid::new_v4(), name, profile: spot, mode: 0, universe, address, placement: None, ..old[0].clone() });
        };
        let olds: BTreeSet<(u16, u16, u16)> = old.iter().map(|f| (f.universe, f.address, self.footprint(f))).collect();
        let mut at = BTreeMap::new();
        for k in &olds {
            if rest.address_problem(k.0, k.1, channels).is_none() {
                take(&mut rest, (k.0, k.1));
                at.insert(*k, (k.0, k.1));
            }
        }
        for k in &olds {
            if !at.contains_key(k) {
                let free = rest.free_address(channels);
                take(&mut rest, free);
                at.insert(*k, free);
                moved.extend(old.iter().filter(|f| (f.universe, f.address, self.footprint(f)) == *k).map(|f| f.id));
            }
        }
        at
    }

    /// Brings presets, effects and defaults of a light over to its new type.
    pub(crate) fn carry_over(&mut self, before: &Show, was: &Fixture, now: &Fixture, lost: &mut BTreeSet<&'static str>) {
        let (n, m) = (before.beam_count(was).max(1), self.beam_count(now).max(1));
        let (from, to) = (before.paint(was), self.paint(now));
        // The old LED at the same part of the light.
        let source = |b: u16| ((b as u32 * 2 + 1) * n as u32 / (m as u32 * 2)) as u16;
        let groups = self.pixels(now);
        let Some((profile, mode)) = self.mode(now).map(|(p, m)| (p.clone(), m.clone())) else { return };
        let mut change = |look: &mut FixtureLook, note: bool| {
            if n != m && !look.beams.is_empty() {
                let old = std::mem::take(&mut look.beams);
                if m == 1 {
                    look.all.extend(old.get(&source(0)).cloned().unwrap_or_default());
                } else {
                    look.beams = (0..m).filter_map(|b| Some((b, old.get(&source(b))?.clone()))).collect();
                }
            }
            for props in std::iter::once(&mut look.all).chain(look.beams.values_mut()) {
                paint_over(props, from, to);
                if note {
                    lost.extend(props.iter().filter_map(|(p, v)| missing(&profile, &mode, p, v)));
                }
            }
        };
        if let Some(l) = self.defaults.get_mut(&now.id) {
            change(l, false);
        }
        let mut again = vec![];
        for (id, p) in &mut self.presets {
            let PresetBody::Look { look, effects } = &mut p.body else { continue };
            if let Some(l) = look.get_mut(&now.id) {
                change(l, true);
            }
            for (i, e) in effects.iter_mut().enumerate() {
                let mine: Vec<EffectFixture> = e.fixtures.iter().filter(|f| f.id == now.id).cloned().collect();
                if mine.is_empty() {
                    continue;
                }
                if n != m || e.order.is_some_and(|o| o.leds) {
                    if e.order.is_some() {
                        again.push((*id, i));
                    } else if mine.iter().any(|f| !f.beams.is_empty()) {
                        let turns: Vec<EffectFixture> = if groups.len() < 2 {
                            let mid = source(0);
                            mine.iter().find(|f| f.beams.contains(&mid)).or(mine.first()).into_iter()
                                .map(|f| EffectFixture { beams: vec![], ..f.clone() }).collect()
                        } else {
                            groups.iter().filter_map(|g| {
                                let b = source(*g.first()?);
                                let f = mine.iter().find(|f| f.beams.is_empty() || f.beams.contains(&b))?;
                                Some(EffectFixture { beams: g.clone(), ..f.clone() })
                            }).collect()
                        };
                        let here = e.fixtures.iter().position(|f| f.id == now.id).unwrap_or(0);
                        e.fixtures.retain(|f| f.id != now.id);
                        e.fixtures.splice(here..here, turns);
                    }
                }
            }
        }
        for (id, i) in again {
            let Some(PresetBody::Look { effects, .. }) = self.presets.get(&id).map(|p| &p.body) else { continue };
            let lights = effects[i].fixtures.iter().map(|f| f.id).collect();
            let Some(order) = effects[i].order else { continue };
            let fixtures = self.in_order(&lights, order);
            if let Some(PresetBody::Look { effects, .. }) = self.presets.get_mut(&id).map(|p| &mut p.body) {
                effects[i].fixtures = fixtures;
            }
        }
        let has = |f: Function| mode.channels.iter().any(|c| c.function == f);
        for e in self.presets.values().filter_map(|p| match &p.body { PresetBody::Look { effects, .. } => Some(effects), _ => None }).flatten() {
            if !e.fixtures.iter().any(|f| f.id == now.id) {
                continue;
            }
            match &e.shape {
                EffectShape::Position { .. } | EffectShape::Path { .. } if !has(Function::Pan) || !has(Function::Tilt) => {
                    lost.insert("movement");
                }
                EffectShape::ColorCurve { .. } if to != Paint::Mixed => {
                    lost.insert("colour effects");
                }
                EffectShape::Pattern { prop: Prop::Color, .. } | EffectShape::Gradient { prop: Prop::Color, .. } if to != Paint::Mixed => {
                    lost.insert("colour effects");
                }
                EffectShape::Level { prop, .. } | EffectShape::Pattern { prop, .. } | EffectShape::Gradient { prop, .. } if *prop != Prop::Color => {
                    lost.extend(missing(&profile, &mode, prop, &Value::Num(0.5)));
                }
                _ => {}
            }
        }
    }
}

/// Mixed colours become colours of the wheel and the other way round.
fn paint_over(props: &mut Props, from: Paint, to: Paint) {
    match (from, to) {
        (Paint::Mixed, Paint::Wheel) => if let Some(Value::Rgb(c)) = props.remove(&Prop::Color) {
            let [r, g, b] = c.map(|v| (v.clamp(0.0, 1.0) * 255.0).round() as u8);
            props.insert(Prop::ColorWheel(0), Value::State(format!("#{r:02x}{g:02x}{b:02x}")));
        },
        (Paint::Wheel, Paint::Mixed) => {
            let Some(Value::State(s)) = props.get(&Prop::ColorWheel(0)) else { return };
            // Of two halves the first.
            let hex = s.split('/').next().and_then(|h| h.strip_prefix('#')).filter(|h| h.len() == 6);
            if let Some(n) = hex.and_then(|h| u32::from_str_radix(h, 16).ok()) {
                props.remove(&Prop::ColorWheel(0));
                props.insert(Prop::Color, Value::Rgb([16, 8, 0].map(|b| (n >> b & 255) as f64 / 255.0)));
            }
        }
        _ => {}
    }
}

/// What a light cannot do of a value, in words, unless it asks for nothing.
pub(crate) fn missing(profile: &Profile, mode: &Mode, prop: &Prop, value: &Value) -> Option<&'static str> {
    let has = |f: &dyn Fn(&Function) -> bool| mode.channels.iter().any(|c| f(&c.function));
    let number = value.num().unwrap_or(0.0);
    let state = |f: Function| match value {
        Value::State(s) => s == "open" || s == "stopped" || mode.channels.iter().filter(|c| c.function == f)
            .any(|c| c.ranges.iter().any(|r| r.state.as_deref() == Some(s))),
        _ => true,
    };
    let emitter = |name: &str| number <= 0.0 || has(&|f| matches!(f, Function::Color(c) if c == name));
    let turns = |f: Function, range: f64| if !has(&|x| *x == f) { Some("movement") } else if number.abs() > range / 2.0 + 0.5 { Some("some positions") } else { None };
    let (ok, word) = match prop {
        Prop::Dimmer => (has(&|f| matches!(f, Function::Dimmer | Function::Color(_))), "brightness"),
        Prop::Color => (*value == Value::Rgb([1.0; 3]) || has(&|f| matches!(f, Function::Color(c) if matches!(c.as_str(), "Red" | "Green" | "Blue" | "Cyan" | "Magenta" | "Yellow"))), "colors"),
        // The closest one on the wheel is taken.
        Prop::ColorWheel(n) => (has(&|f| *f == Function::ColorWheel(*n)) || matches!(value, Value::State(s) if s == "open" || s.eq_ignore_ascii_case("#ffffff")), "colors"),
        Prop::WarmWhite => (emitter("WarmWhite"), "warm white"),
        Prop::CoolWhite => (emitter("CoolWhite"), "cool white"),
        Prop::Amber => (emitter("Amber"), "amber"),
        Prop::Lime => (emitter("Lime"), "lime"),
        Prop::Ultraviolet => (emitter("Ultraviolet"), "UV"),
        Prop::Pan => return turns(Function::Pan, profile.pan_range),
        Prop::Tilt => return turns(Function::Tilt, profile.tilt_range),
        Prop::Zoom => (has(&|f| *f == Function::Zoom), "zoom"),
        Prop::Focus => (has(&|f| *f == Function::Focus), "focus"),
        Prop::Iris => (number >= 1.0 || has(&|f| *f == Function::Iris), "iris"),
        Prop::Frost => (number <= 0.0 || has(&|f| *f == Function::Frost), "frost"),
        Prop::Fog => (number <= 0.0 || has(&|f| *f == Function::Fog), "fog"),
        Prop::Shutter => (state(Function::Shutter), "strobe"),
        Prop::Other(s) if s == "frostState" => (match value {
            Value::State(s) if crate::render::pulses(s) => state(Function::Frost),
            Value::State(s) => s == "off" || has(&|f| *f == Function::Frost),
            _ => true,
        }, "frost"),
        Prop::Gobo(n) => (state(Function::Gobo(*n)), "gobos"),
        Prop::Other(s) if s.starts_with("goboShakeMode") => {
            let can = has(&|f| matches!(f, Function::GoboShake(_)))
                || mode.channels.iter().flat_map(|c| &c.ranges).any(|r| r.state.as_deref().is_some_and(|s| s.starts_with("shake:")));
            (can || *value != Value::State("shaking".into()), "gobo shake")
        }
        p if crate::extra::setting_of(p).is_some() => {
            let Some(n) = crate::extra::setting_of(p).filter(|n| crate::extra::choice(n) == *p) else { return None };
            let ranges = || mode.channels.iter().filter(|c| c.function == Function::Extra(n.into())).flat_map(|c| c.ranges.iter().skip(1));
            (match value {
                Value::State(s) => s == crate::extra::OFF || ranges().any(|r| r.state.as_ref() == Some(s)),
                _ => ranges().any(|r| r.state.is_none()),
            }, "programs and settings")
        }
        Prop::Other(s) => match s.strip_prefix("prismType").and_then(|n| n.parse::<u8>().ok()) {
            Some(n) => (state(Function::Prism(n.saturating_sub(1))), "prism"),
            None => return None,
        },
        Prop::ColorTemperature => (has(&|f| matches!(f, Function::ColorTemperature)), "colour temperature"),
        Prop::GreenSaturation => (number == 0.0 || has(&|f| *f == Function::GreenSaturation), "green"),
        Prop::XfadeToColor => (number >= 1.0 || has(&|f| *f == Function::XfadeToColor), "white to colour"),
        Prop::StrobeSpeed => return None,
    };
    (!ok).then_some(word)
}
