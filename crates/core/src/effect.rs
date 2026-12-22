//! Making effects: ready-made ones to start from, the running order of their
//! lights, and the few handles most people need.

use crate::{model::*, motion::{Curve, Path, PathKind}, pattern::{scramble, ColorModel, Pattern}};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use uuid::Uuid;

/// What a light must be able to do.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Brightness,
    Colour,
    Movement,
}

pub struct Ready {
    pub key: &'static str,
    pub name: &'static str,
    pub about: &'static str,
    pub kind: Kind,
}

const fn ready(kind: Kind, key: &'static str, name: &'static str, about: &'static str) -> Ready {
    Ready { key, name, about, kind }
}

/// Effects to start from.
pub const READY: &[Ready] = &[
    ready(Kind::Brightness, "wave", "Wave", "Brightness rolls over the lights"),
    ready(Kind::Brightness, "breathe", "Breathe", "All lights swell and fade together"),
    ready(Kind::Brightness, "beat_flash", "Beat flash", "A flash on every beat"),
    ready(Kind::Brightness, "running", "Running light", "One light after the other"),
    ready(Kind::Brightness, "back_and_forth", "Back and forth", "One light runs to the end and back"),
    ready(Kind::Brightness, "twinkle", "Twinkle", "Lights blink up in random order"),
    ready(Kind::Brightness, "own_curve", "My own curve", "You draw how the brightness goes up and down"),
    ready(Kind::Colour, "rainbow", "Rainbow", "All colours pass over the lights"),
    ready(Kind::Colour, "color_fade", "Colour fade", "All lights fade from colour to colour"),
    ready(Kind::Colour, "color_chase", "Colour chase", "Your colours move from light to light"),
    ready(Kind::Colour, "drops", "Drops", "Streaks of colour run along, best on LED strips"),
    ready(Kind::Colour, "fire", "Fire", "Flickers like flames"),
    ready(Kind::Movement, "circle", "Circle", "Beams draw circles"),
    ready(Kind::Movement, "eight", "Figure eight", "Beams draw an eight on its side"),
    ready(Kind::Movement, "sweep", "Sweep", "Beams swing from side to side"),
    ready(Kind::Movement, "nod", "Nod", "Beams swing up and down"),
    ready(Kind::Movement, "own_path", "My own path", "You draw where the beams go"),
];

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum By {
    #[default]
    LeftToRight,
    RightToLeft,
    FrontToBack,
    BackToFront,
    Name,
    /// The same every time.
    Random,
    /// New at every start.
    Shuffle,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Start {
    #[default]
    End,
    /// From the centre outwards.
    Centre,
    /// From both ends to the centre.
    Ends,
}

/// How the lights of an effect take turns.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Order {
    pub by: By,
    pub start: Start,
    /// Every LED takes its own turn, rather than every light.
    pub leds: bool,
}

/// Lights this close to each other along the order take the same turn.
const NEAR: f64 = 2.0;

impl Show {
    pub fn can(&self, light: &Fixture, kind: Kind) -> bool {
        let Some((_, m)) = self.mode(light) else { return false };
        let has = |f: &dyn Fn(&Function) -> bool| m.channels.iter().any(|c| f(&c.function));
        match kind {
            Kind::Brightness => has(&|f| matches!(f, Function::Dimmer | Function::Color(_))),
            Kind::Colour => has(&|f| matches!(f, Function::Color(c) if matches!(c.as_str(), "Red" | "Green" | "Blue" | "Cyan" | "Magenta" | "Yellow"))),
            Kind::Movement => has(&|f| *f == Function::Pan) && has(&|f| *f == Function::Tilt),
        }
    }

    /// Gives every light, or every LED, its turn.
    pub fn in_order(&self, lights: &BTreeSet<Uuid>, order: Order) -> Vec<EffectFixture> {
        struct Pixel<'a> { f: &'a Fixture, beams: Vec<u16>, at: (f64, f64) }
        let mut all: Vec<Pixel> = vec![];
        for f in self.fixtures.iter().filter(|f| lights.contains(&f.id)) {
            let home = f.placement.as_ref().map_or((0.0, 0.0), |p| (p.x, p.y));
            let own = if order.leds { self.pixels(f) } else { vec![] };
            if own.len() < 2 {
                all.push(Pixel { f, beams: vec![], at: home });
                continue;
            }
            all.extend(own.into_iter().map(|beams| {
                let at: Vec<_> = beams.iter().filter_map(|b| self.beam_position(f, *b)).collect();
                let n = at.len().max(1) as f64;
                let at = if at.is_empty() { home } else { (at.iter().map(|p| p.0).sum::<f64>() / n, at.iter().map(|p| p.1).sum::<f64>() / n) };
                Pixel { f, beams, at }
            }));
        }
        let xs = || all.iter().map(|p| p.at.0);
        let middle = (xs().fold(f64::MAX, f64::min) + xs().fold(f64::MIN, f64::max)) / 2.0;
        let place = |p: &Pixel| match order.by {
            By::LeftToRight => p.at.0,
            By::RightToLeft => -p.at.0,
            // The audience is at the bottom.
            By::FrontToBack => p.at.1,
            By::BackToFront => -p.at.1,
            _ => 0.0,
        };
        let mut turns: Vec<Vec<usize>> = vec![];
        let mut row: Vec<usize> = (0..all.len()).collect();
        match order.by {
            By::Random | By::Shuffle => row.sort_by_key(|i| scramble(all[*i].f.id.as_u128() as u64 ^ all[*i].beams.first().map_or(0, |b| *b as u64 + 1))),
            By::Name => row.sort_by_cached_key(|i| natural(&all[*i].f.name)),
            _ => row.sort_by(|a, b| place(&all[*a]).total_cmp(&place(&all[*b]))),
        }
        let placed = !matches!(order.by, By::Random | By::Shuffle | By::Name);
        // LEDs are closer to each other than lights.
        let near = if order.leds { 0.01 } else { NEAR };
        for i in row {
            match turns.last_mut() {
                Some(t) if placed && place(&all[i]) - place(&all[t[0]]) <= near => t.push(i),
                _ => turns.push(vec![i]),
            }
        }
        let n = turns.len();
        let turn = |i: usize| match order.start {
            Start::End => i,
            Start::Centre => (n - 1) / 2 - i.min(n - 1 - i),
            Start::Ends => i.min(n - 1 - i),
        };
        turns.iter().enumerate().flat_map(|(i, t)| t.iter().map(move |p| (i, *p))).map(|(i, p)| EffectFixture {
            id: all[p].f.id, beams: all[p].beams.clone(), index: turn(i) as f64, mirrored: all[p].at.0 < middle - 0.01,
        }).collect()
    }

    /// A ready-made effect for those of the lights that can do it.
    pub fn ready_effect(&self, key: &str, lights: &BTreeSet<Uuid>) -> Result<Effect, String> {
        let ready = READY.iter().find(|r| r.key == key).ok_or_else(|| format!("there is no effect \"{key}\""))?;
        let able: BTreeSet<Uuid> = self.fixtures.iter().filter(|f| lights.contains(&f.id) && self.can(f, ready.kind)).map(|f| f.id).collect();
        if able.is_empty() {
            return Err(match ready.kind {
                Kind::Brightness => "none of these lights can be dimmed",
                Kind::Colour => "none of these lights can mix colours",
                Kind::Movement => "none of these lights can move",
            }.into());
        }
        // A single strip or panel is only interesting LED by LED.
        let single = able.len() == 1;
        let leds = ready.kind != Kind::Movement && (single || matches!(key, "drops" | "fire"));
        let by = if key == "twinkle" { By::Shuffle } else { By::LeftToRight };
        let order = Order { by, start: Start::End, leds };
        let fixtures = self.in_order(&able, order);
        let n = fixtures.iter().fold(1.0, |n: f64, f| n.max(f.index + 1.0));
        let level = |curve, spread: f64| EffectShape::Level { prop: Prop::Dimmer, curve, shift: spread / n };
        let pattern = |prop, values, pattern| EffectShape::Pattern { prop, values, pattern, phase: 0.0 };
        let on = || vec![Value::Num(0.0), Value::Num(1.0)];
        let rgb = |v: &[[f64; 3]]| v.iter().map(|c| Value::Rgb(*c)).collect::<Vec<_>>();
        let path = |kind, points: &[(f64, f64)]| EffectShape::Path {
            path: Path { kind, points: points.to_vec() },
            shift: if n > 1.0 { 0.5 / n } else { 0.0 }, pan_offset: 0.0, tilt_offset: 0.0, mirror_pan: false, mirror_tilt: false,
        };
        let vivid = [[1.0, 0.0, 0.2], [0.1, 0.0, 1.0], [0.0, 0.9, 0.6]];
        let (secs, shape) = match key {
            "wave" => (4.0, level(sine(), 1.0)),
            "own_curve" => (4.0, level(Curve::straight(&[(0.0, 0.0), (0.25, 1.0), (0.5, 0.3), (0.75, 0.6), (1.0, 0.0)]), 1.0)),
            "breathe" => (4.0, level(sine(), 0.0)),
            "beat_flash" => (0.0, level(Curve { points: vec![(0.0, 1.0), (1.0, 0.0)], curved: vec![false] }, 0.0)),
            "running" => (0.4 * n.clamp(2.0, 10.0), pattern(Prop::Dimmer, on(), Pattern::Rain { length: 1.0, distance: (n - 1.0).max(1.0), fringe: 0.0, noise: 0.0 })),
            "back_and_forth" => (0.6 * n.clamp(2.0, 10.0), pattern(Prop::Dimmer, on(), Pattern::Scanner { length: 1.0, overshoot: 0.0, fringe: 0.0, noise: 0.0 })),
            "twinkle" => {
                let points = vec![(0.0, 0.0), (0.08, 1.0), (0.35, 0.0), (1.0, 0.0)];
                (3.0, level(Curve { points, curved: vec![false; 3] }, 1.0))
            }
            "rainbow" => {
                let line = |a: f64, b: f64| Curve { points: vec![(0.0, a), (1.0, b)], curved: vec![false] };
                (8.0, EffectShape::ColorCurve { model: ColorModel::Hsb, curves: [(line(0.0, 1.0), 1.0 / n), (line(1.0, 1.0), 0.0), (line(1.0, 1.0), 0.0)] })
            }
            "color_fade" => (12.0, pattern(Prop::Color, rgb(&vivid), Pattern::Chase { shift: 0.0, delay: 0.0, smooth: 1.0, steps: 1.0 })),
            "color_chase" => (3.0, pattern(Prop::Color, rgb(&vivid), Pattern::Chase { shift: 1.0, delay: 0.0, smooth: 0.3, steps: 1.0 })),
            "drops" => (1.0, pattern(Prop::Color, rgb(&[[0.0; 3], vivid[0], vivid[1]]), Pattern::Rain { length: (n / 6.0).ceil(), distance: (n / 4.0).ceil(), fringe: 0.7, noise: 0.0 })),
            "fire" => (1.0, pattern(Prop::Color, rgb(&[[0.0; 3], [0.8, 0.05, 0.0], [1.0, 0.4, 0.0], [1.0, 0.8, 0.3]]), Pattern::Fire { speed: 0.4, cooling: 0.4, sparking: 0.5 })),
            "circle" => {
                let points: Vec<_> = (0..8).map(|i| (i as f64 / 8.0 * std::f64::consts::TAU).sin_cos()).map(|(s, c)| (30.0 * s, 45.0 + 20.0 * c)).collect();
                (8.0, path(PathKind::Smooth, &points))
            }
            "eight" => {
                let points: Vec<_> = (0..12).map(|i| i as f64 / 12.0 * std::f64::consts::TAU).map(|a| (40.0 * a.sin(), 45.0 + 18.0 * (2.0 * a).sin())).collect();
                (10.0, path(PathKind::Smooth, &points))
            }
            "own_path" => (8.0, path(PathKind::Smooth, &[(-30.0, 30.0), (0.0, 60.0), (30.0, 30.0), (0.0, 45.0)])),
            "sweep" => (6.0, path(PathKind::Smooth, &[(-40.0, 45.0), (0.0, 45.0), (40.0, 45.0), (0.0, 45.0)])),
            _ => (6.0, path(PathKind::Smooth, &[(0.0, 20.0), (0.0, 45.0), (0.0, 70.0), (0.0, 45.0)])),
        };
        let length = if secs > 0.0 { EffectLength::Seconds(secs) } else { EffectLength::Beats(1.0) };
        Ok(Effect { fixtures, length, shape, shuffle: by == By::Shuffle, order: Some(order) })
    }
}

/// One round, dark at both ends.
fn sine() -> Curve {
    let points = (0..=8).map(|i| i as f64 / 8.0).map(|x| (x, (1.0 - (x * std::f64::consts::TAU).cos()) / 2.0)).collect();
    Curve { points, curved: vec![true; 8] }
}

/// Sorts "L2" before "L10".
pub(crate) fn natural(s: &str) -> Vec<(u64, String)> {
    let mut out: Vec<(u64, String)> = vec![(0, String::new())];
    let mut digits = false;
    for c in s.chars() {
        if c.is_ascii_digit() != digits {
            digits = !digits;
            out.push((0, String::new()));
        }
        if let Some(last) = out.last_mut() {
            match c.to_digit(10) {
                Some(d) => last.0 = last.0.saturating_mul(10).saturating_add(d as u64),
                None => last.1.extend(c.to_lowercase()),
            }
        }
    }
    out
}

impl Effect {
    pub fn lights(&self) -> BTreeSet<Uuid> {
        self.fixtures.iter().map(|f| f.id).collect()
    }

    fn turns(&self) -> f64 {
        self.fixtures.iter().fold(1.0, |n: f64, f| n.max(f.index + 1.0))
    }

    /// The property it changes, for telling and for conflicts.
    pub fn kind(&self) -> Option<Kind> {
        match &self.shape {
            EffectShape::Position { .. } | EffectShape::Path { .. } => Some(Kind::Movement),
            EffectShape::ColorCurve { .. } => Some(Kind::Colour),
            EffectShape::Level { prop, .. } | EffectShape::Pattern { prop, .. } | EffectShape::Gradient { prop, .. } => match prop {
                Prop::Dimmer => Some(Kind::Brightness),
                Prop::Color => Some(Kind::Colour),
                _ => None,
            },
            EffectShape::Unknown { .. } => None,
        }
    }

    /// Other lights or another order. How far they are apart stays.
    pub fn arrange(&mut self, show: &Show, lights: &BTreeSet<Uuid>, order: Order) {
        // Without lights it is not known how many there were, so what is set
        // from one light to the next stays instead.
        let fresh = self.fixtures.is_empty();
        let (spread, before) = (self.spread().filter(|_| !fresh), self.turns());
        self.fixtures = show.in_order(lights, order);
        let now = self.turns();
        if let EffectShape::Pattern { pattern: Pattern::Rain { length, distance, .. }, .. } = &mut self.shape {
            // One streak at a time stays one at a time.
            if !fresh && *length + *distance == before.max(*length + 1.0) {
                *distance = (now - *length).max(1.0);
            }
        }
        self.order = Some(order);
        self.shuffle = order.by == By::Shuffle;
        if let Some(s) = spread {
            self.set_spread(s);
        }
    }

    /// How many rounds the first light is ahead of the last: 0 is all
    /// together, 1 fills a round. `None` if the shape has no such thing.
    pub fn spread(&self) -> Option<f64> {
        let shift = match &self.shape {
            EffectShape::Level { shift, .. } | EffectShape::Path { shift, .. } => *shift,
            EffectShape::Position { pan, .. } => pan.1,
            EffectShape::ColorCurve { curves, .. } => curves[0].1,
            _ => return None,
        };
        Some(shift * self.turns())
    }

    pub fn set_spread(&mut self, rounds: f64) {
        let new = rounds / self.turns();
        match &mut self.shape {
            EffectShape::Level { shift, .. } | EffectShape::Path { shift, .. } => *shift = new,
            EffectShape::Position { pan, tilt, .. } => (tilt.1, pan.1) = (tilt.1 + new - pan.1, new),
            EffectShape::ColorCurve { curves, .. } => {
                let old = curves[0].1;
                curves.iter_mut().filter(|c| c.1 == old).for_each(|c| c.1 = new);
            }
            _ => {}
        }
    }

    /// Lowest and highest value of a level effect.
    pub fn range(&self) -> Option<(f64, f64)> {
        let EffectShape::Level { curve, .. } = &self.shape else { return None };
        let y = || curve.points.iter().map(|p| p.1);
        Some((y().fold(f64::MAX, f64::min), y().fold(f64::MIN, f64::max))).filter(|r| r.0 <= r.1)
    }

    pub fn set_range(&mut self, low: f64, high: f64) {
        let Some((a, b)) = self.range().filter(|(a, b)| b > a) else { return };
        // Never flat, or the shape would be lost.
        let high = high.max(low + 0.01);
        if let EffectShape::Level { curve, .. } = &mut self.shape {
            curve.points.iter_mut().for_each(|p| p.1 = low + (p.1 - a) / (b - a) * (high - low));
        }
    }

    /// Middle and size of a movement in degrees: pan, tilt, width, height.
    pub fn area(&self) -> Option<[f64; 4]> {
        let EffectShape::Path { path, .. } = &self.shape else { return None };
        let span = |v: &dyn Fn(&(f64, f64)) -> f64| path.points.iter().map(v).fold((f64::MAX, f64::MIN), |r, v| (r.0.min(v), r.1.max(v)));
        let (p, t) = (span(&|p| p.0), span(&|p| p.1));
        (p.0 <= p.1).then_some([(p.0 + p.1) / 2.0, (t.0 + t.1) / 2.0, p.1 - p.0, t.1 - t.0])
    }

    pub fn set_area(&mut self, to: [f64; 4]) {
        let Some(from) = self.area() else { return };
        let fit = |v: f64, i: usize| {
            // A line has no height that could be stretched.
            let size = if from[i + 2] > 1e-6 { to[i + 2].max(1.0) / from[i + 2] } else { 1.0 };
            to[i] + (v - from[i]) * size
        };
        if let EffectShape::Path { path, .. } = &mut self.shape {
            path.points.iter_mut().for_each(|p| *p = (fit(p.0, 0), fit(p.1, 1)));
        }
    }
}
