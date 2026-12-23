//! Tools for several lights at once: groups, spreading a value over them, and
//! taking values from one light to another.

use crate::{effect::natural, model::*, swap::missing};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

/// Lights that are selected together.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct LightGroup {
    pub name: String,
    pub lights: Vec<Uuid>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Order {
    #[default]
    LeftToRight,
    TopToBottom,
    Name,
    Address,
}

/// Which light, or which of its LEDs, comes where.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Along {
    pub order: Order,
    /// From the outside to the middle.
    pub mirror: bool,
    pub reverse: bool,
    /// Lights further apart differ more, instead of equal steps.
    pub by_distance: bool,
    /// Every LED counts instead of every light.
    pub each_led: bool,
}

/// The value at `t` between the stops, which are (place 0..1, value).
pub fn between(stops: &[(f64, Value)], t: f64) -> Option<Value> {
    let mut stops: Vec<_> = stops.iter().collect();
    stops.sort_by(|a, b| a.0.total_cmp(&b.0));
    let next = stops.iter().position(|s| s.0 >= t);
    Some(match next {
        None => stops.last()?.1.clone(),
        Some(0) => stops[0].1.clone(),
        Some(i) => {
            let (a, b) = (stops[i - 1], stops[i]);
            Value::lerp(&a.1, &b.1, (t - a.0) / (b.0 - a.0).max(1e-9))
        }
    })
}

impl Show {
    pub fn group_of(&self, light: Uuid) -> Option<&LightGroup> {
        self.groups.iter().find(|g| g.lights.contains(&light))
    }

    /// Every light has one group at most, so these leave the ones they had.
    /// Without a name it gets one from the names of the lights.
    pub fn group_lights(&mut self, ids: &[Uuid], name: &str) -> Result<usize, String> {
        let lights: Vec<Uuid> = self.fixtures.iter().map(|f| f.id).filter(|f| ids.contains(f)).collect();
        if lights.len() < 2 {
            return Err("select at least two lights to group".into());
        }
        self.leave_groups(&lights);
        let taken = |s: &Show, n: &str| s.groups.iter().any(|g| g.name.eq_ignore_ascii_case(n));
        let name = name.trim();
        if taken(self, name) {
            return Err(format!("there is a group \"{name}\" already"));
        }
        let name = if name.is_empty() {
            let names: Vec<&str> = self.fixtures.iter().filter(|f| lights.contains(&f.id)).map(|f| f.name.as_str()).collect();
            let same = names[0].char_indices().map(|(i, c)| i + c.len_utf8())
                .take_while(|i| names.iter().all(|n| n.get(..*i) == names[0].get(..*i))).last().unwrap_or(0);
            let common = names[0][..same].trim_end_matches(|c: char| c.is_ascii_digit() || c.is_whitespace() || c == '-' || c == '_');
            let common = if common.is_empty() { "Group" } else { common };
            std::iter::once(common.to_string()).chain((2..).map(|i| format!("{common} {i}"))).find(|n| !taken(self, n)).unwrap_or_default()
        } else {
            name.into()
        };
        self.groups.push(LightGroup { name, lights });
        Ok(self.groups.len() - 1)
    }

    pub fn rename_group(&mut self, group: usize, name: &str) -> Result<(), String> {
        let name = name.trim();
        if name.is_empty() {
            return Err("give the group a name".into());
        }
        if self.groups.iter().enumerate().any(|(i, g)| i != group && g.name.eq_ignore_ascii_case(name)) {
            return Err(format!("there is a group \"{name}\" already"));
        }
        self.groups.get_mut(group).ok_or("the group is gone")?.name = name.into();
        Ok(())
    }

    /// Dissolves the groups these lights are in.
    pub fn ungroup(&mut self, ids: &[Uuid]) {
        self.groups.retain(|g| !g.lights.iter().any(|l| ids.contains(l)));
    }

    pub(crate) fn leave_groups(&mut self, ids: &[Uuid]) {
        self.groups.iter_mut().for_each(|g| g.lights.retain(|l| !ids.contains(l)));
        self.groups.retain(|g| g.lights.len() > 1);
    }

    /// Where each light (or LED) stands from 0 to 1 along the order.
    pub fn along(&self, lights: &[Uuid], how: Along) -> Vec<(Uuid, Option<u16>, f64)> {
        let mut all: Vec<(&Fixture, Option<u16>)> = self.fixtures.iter().filter(|f| lights.contains(&f.id)).flat_map(|f| {
            let n = self.beam_count(f);
            let each = how.each_led && n > 1;
            (0..if each { n } else { 1 }).map(move |b| (f, each.then_some(b)))
        }).collect();
        let place = |(f, b): &(&Fixture, Option<u16>)| {
            let at = b.and_then(|b| self.beam_position(f, b)).or_else(|| f.placement.as_ref().map(|p| (p.x, p.y)));
            // Lights without a place come last.
            at.map_or(f64::MAX, |(x, y)| if how.order == Order::LeftToRight { x } else { -y })
        };
        let spots: Vec<f64> = match how.order {
            Order::LeftToRight | Order::TopToBottom => {
                all.sort_by(|a, b| place(a).total_cmp(&place(b)));
                all.iter().map(place).collect()
            }
            Order::Name => {
                all.sort_by(|a, b| natural(&a.0.name).cmp(&natural(&b.0.name)).then(a.1.cmp(&b.1)));
                (0..all.len()).map(|i| i as f64).collect()
            }
            Order::Address => {
                all.sort_by_key(|(f, b)| (f.universe, f.address, *b));
                (0..all.len()).map(|i| i as f64).collect()
            }
        };
        // Lights above each other get the same step. Hand-drawn rows are never quite straight.
        let mut steps = vec![0.0; spots.len()];
        for i in 1..spots.len() {
            let gap = spots[i] - spots[i - 1];
            steps[i] = steps[i - 1] + if gap <= 0.5 { 0.0 } else if !how.by_distance { 1.0 } else if spots[i] == f64::MAX { 0.0 } else { gap };
        }
        let end = steps.last().copied().unwrap_or(0.0).max(1e-9);
        all.iter().zip(steps).map(|((f, b), s)| {
            let mut t = s / end;
            if how.mirror {
                t = 1.0 - (2.0 * t - 1.0).abs();
            }
            (f.id, *b, if how.reverse { 1.0 - t } else { t })
        }).collect()
    }

    /// Values of a light with `beams` LEDs as another light can show them.
    /// What it has no channel for is left out.
    pub fn fit(&self, look: &FixtureLook, beams: u16, to: &Fixture) -> FixtureLook {
        let Some((profile, mode)) = self.mode(to) else { return FixtureLook::default() };
        let has = |f: Function| mode.channels.iter().any(|c| c.function == f);
        let mixes = !matches!(missing(profile, mode, &Prop::Color, &Value::Rgb([0.0; 3])), Some(_));
        let can = |p: &Prop, v: &Value| {
            // Asked with a value that needs the channel; a neutral one always passes.
            let probe = match p {
                Prop::Iris | Prop::XfadeToColor | Prop::Pan | Prop::Tilt => Value::Num(0.0),
                Prop::WarmWhite | Prop::CoolWhite | Prop::Amber | Prop::Lime | Prop::Ultraviolet | Prop::Frost | Prop::Fog | Prop::GreenSaturation => Value::Num(1.0),
                Prop::StrobeSpeed => return has(Function::Shutter),
                Prop::Other(s) if s == "shutterPulseSpeed" => return has(Function::Shutter),
                Prop::Other(s) if s == "frostPulseSpeed" => return has(Function::Frost),
                _ => v.clone(),
            };
            missing(profile, mode, p, &probe).is_none()
        };
        let one = |props: &Props| -> Props {
            props.iter().filter_map(|(p, v)| {
                let (p, v) = match (p, v) {
                    (Prop::Color, Value::Rgb(c)) if !mixes && has(Function::ColorWheel(0)) =>
                        (Prop::ColorWheel(0), Value::State(hex(*c))),
                    (Prop::ColorWheel(0), Value::State(s)) if mixes && !has(Function::ColorWheel(0)) =>
                        (Prop::Color, Value::Rgb(if s == "open" { [1.0; 3] } else { rgb(s)? })),
                    (Prop::Pan, Value::Num(n)) => (Prop::Pan, Value::Num(n.clamp(-profile.pan_range / 2.0, profile.pan_range / 2.0))),
                    (Prop::Tilt, Value::Num(n)) => (Prop::Tilt, Value::Num(n.clamp(-profile.tilt_range / 2.0, profile.tilt_range / 2.0))),
                    (p, v) => (p.clone(), v.clone()),
                };
                can(&p, &v).then_some((p, v))
            }).collect()
        };
        let n = self.beam_count(to).max(1);
        let from = beams.max(1) as u32;
        let mut out = FixtureLook { all: one(&look.all), beams: Default::default() };
        if n > 1 {
            // A longer strip shows the same picture, stretched.
            out.beams = (0..n).filter_map(|b| Some((b, one(look.beams.get(&((b as u32 * from / n as u32) as u16))?))))
                .filter(|b| !b.1.is_empty()).collect();
        } else if let Some(first) = look.beams.values().next() {
            out.all.extend(one(first));
        }
        out
    }
}

fn hex(c: [f64; 3]) -> String {
    let [r, g, b] = c.map(|v| (v.clamp(0.0, 1.0) * 255.0).round() as u8);
    format!("#{r:02x}{g:02x}{b:02x}")
}

fn rgb(s: &str) -> Option<[f64; 3]> {
    let n = u32::from_str_radix(s.strip_prefix('#')?.get(..6)?, 16).ok()?;
    Some([16, 8, 0].map(|b| (n >> b & 255) as f64 / 255.0))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stops() {
        let s = [(0.0, Value::Num(0.0)), (1.0, Value::Num(4.0)), (0.5, Value::Num(10.0))];
        let at = |t| between(&s, t).and_then(|v| v.num());
        assert_eq!([0.0, 0.25, 0.5, 0.75, 1.0].map(at), [0.0, 5.0, 10.0, 7.0, 4.0].map(Some));
        assert_eq!(between(&[], 0.5), None);
    }
}
