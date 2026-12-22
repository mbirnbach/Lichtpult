//! Patterns: a set of samples (levels or colours) moved over a row of pixels.
//! Pure functions of time, like everything in the engine; "random" ones draw
//! their numbers from a hash, so the same moment always looks the same.
//!
//! Chase, scanner, yo-yo, fill, rain, meteor and snakes reproduce the timing
//! and fades Lightkey 6.0.2 sends, measured from its output
//! (docs/lightkey-format.md). Fire and jellyfish only look alike.

use crate::{model::Value, motion::Curve};
use serde::{Deserialize, Serialize};
use std::f64::consts::{FRAC_PI_2, PI, TAU};

/// Lengths and distances count pixels. In all but `Chase` the first sample is
/// the background.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Pattern {
    /// Every pixel takes on each sample in turn. `shift`, `delay` and
    /// `smooth` are parts of the time one sample lasts.
    Chase { shift: f64, delay: f64, smooth: f64, steps: f64 },
    /// An eye running back and forth.
    Scanner { length: f64, overshoot: f64, fringe: f64, noise: f64 },
    /// Fills up and empties again. `center` is the share spent filling.
    YoYo { center: f64, steepness: f64 },
    /// Pixels drop in one by one and pile up at the far end.
    Fill,
    Rain { length: f64, distance: f64, fringe: f64, noise: f64 },
    /// Rain with a trail that crumbles away at random.
    Meteor { length: f64, distance: f64, trail: f64 },
    /// Streaks of random length and distance, each given as (min, max).
    Snakes { length: (f64, f64), distance: (f64, f64), speed: f64, fringe: f64, noise: f64 },
    Fire { speed: f64, cooling: f64, sparking: f64 },
    /// Blobs that drift and pulsate. With `palette` each runs through all colours.
    Jellyfish { count: f64, size: f64, speed: f64, fringe: f64, palette: bool },
}

#[derive(Clone, Copy, Debug)]
pub struct Clock {
    /// Rounds since the start, or on the beat grid if `grid` is set.
    pub round: f64,
    /// Where on the beat grid the pattern was switched on.
    pub grid: Option<f64>,
    /// Seconds since the start.
    pub secs: f64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ColorModel {
    Hsb,
    Rgb,
    Cmy,
}

impl ColorModel {
    pub fn rgb(self, [a, b, c]: [f64; 3]) -> [f64; 3] {
        match self {
            ColorModel::Rgb => [a, b, c],
            ColorModel::Cmy => [1.0 - a, 1.0 - b, 1.0 - c],
            ColorModel::Hsb => [5.0, 3.0, 1.0].map(|n| {
                let k = (n + a.rem_euclid(1.0) * 6.0) % 6.0;
                c * (1.0 - b * k.min(4.0 - k).clamp(0.0, 1.0))
            }),
        }
    }
}

/// Three colour components, each with its curve and time offset.
pub fn curve_color(model: ColorModel, curves: &[(Curve, f64); 3], round: f64, index: f64) -> Value {
    let v = std::array::from_fn(|i| curves[i].0.at(round - index * curves[i].1).clamp(0.0, 1.0));
    Value::Rgb(model.rgb(v))
}

/// The value at `at` between stops sorted by place.
pub fn gradient(stops: &[(f64, Value)], at: f64) -> Option<Value> {
    let i = stops.partition_point(|s| s.0 <= at);
    match (i.checked_sub(1).and_then(|i| stops.get(i)), stops.get(i)) {
        (Some(a), Some(b)) => Some(Value::lerp(&a.1, &b.1, (at - a.0) / (b.0 - a.0))),
        (a, b) => a.or(b).map(|s| s.1.clone()),
    }
}

pub(crate) fn scramble(mut x: u64) -> u64 {
    x = x.wrapping_add(0x9e37_79b9_7f4a_7c15);
    x = (x ^ (x >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    x ^ (x >> 31)
}

/// 0..1 from up to three whole numbers.
fn dice(a: i64, b: i64, c: i64) -> f64 {
    (scramble(scramble(scramble(a as u64) ^ b as u64) ^ c as u64) >> 11) as f64 / (1u64 << 53) as f64
}

/// Dice rolled at whole numbers, blended in between.
fn drift(x: f64, a: i64, b: i64) -> f64 {
    let (i, f) = (x.floor() as i64, x.rem_euclid(1.0));
    let f = f * f * (3.0 - 2.0 * f);
    dice(i, a, b) * (1.0 - f) + dice(i + 1, a, b) * f
}

/// How bright an eye or snake is `d` pixels from its middle.
fn fringed(length: f64, fringe: f64, d: f64) -> f64 {
    if fringe <= 0.0 {
        return 1.0;
    }
    let reach = (length / 2.0).floor() + 1.0;
    (((reach - d) / (reach * fringe)).clamp(0.0, 1.0) * FRAC_PI_2).sin()
}

fn noisy(w: f64, noise: f64, roll: f64) -> f64 {
    // Only faded pixels flicker; the solid part stays solid.
    w * (1.0 - noise * roll * (1.0 - w))
}

const SNAKES: usize = 60;

impl Pattern {
    /// Prepares one moment for a row of `n` pixels; the result gives each
    /// pixel's value by its place in the row.
    pub fn sampler<'a>(&'a self, values: &'a [Value], n: f64, phase: f64, clock: Clock) -> Box<dyn Fn(f64) -> Value + 'a> {
        let Some(first) = values.first() else { return Box::new(|_| Value::Num(0.0)) };
        let m = values.len() as i64;
        let front = (m - 1).max(1);
        // Rounds, and the first one a newly started pattern may show.
        let (u, from) = match clock.grid {
            Some(g) => (clock.round, g.ceil() as i64),
            None => (clock.round + phase, 0),
        };
        let over = move |k: i64, w: f64| {
            Value::lerp(first, &values[(1 + k.rem_euclid(front)).min(m - 1) as usize], w.clamp(0.0, 1.0))
        };
        // Which streak covers a pixel, and how many pixels behind its head.
        let streak = move |i: f64, period: f64| {
            let x = u * period - i;
            let k = (x / period).floor();
            (k as i64 >= from).then_some((k as i64, x - k * period))
        };
        match *self {
            Pattern::Chase { shift, delay, smooth, steps } => {
                let steps = steps.max(1.0);
                Box::new(move |i| {
                    let s = if clock.grid.is_some() {
                        // On the beat, the chase moves one pixel per beat.
                        (u - i) / steps
                    } else {
                        let t = u * m as f64;
                        (if delay > 0.0 { (t - i * delay).max(0.0) } else { t }) - i * shift / steps
                    };
                    let (k, f) = (s.floor(), s - s.floor());
                    let at = |k: f64| &values[(k as i64).rem_euclid(m) as usize];
                    let f = if f < smooth { (1.0 - (PI * f / smooth).cos()) / 2.0 } else { 1.0 };
                    Value::lerp(at(k - 1.0), at(k), f)
                })
            }
            Pattern::Scanner { length, overshoot, fringe, noise } => {
                let sweep = if clock.grid.is_some() { u } else { u * 2.0 };
                let k = sweep.floor();
                let way = (n - length + 2.0 * overshoot).max(0.0);
                let gone = ((sweep - k) * way + 1e-9).floor();
                let at = if k.rem_euclid(2.0) == 0.0 { gone } else { way - gone } - overshoot;
                Box::new(move |i| {
                    let d = i - at;
                    if d < 0.0 || d >= length {
                        return first.clone();
                    }
                    let w = fringed(length, fringe, (d - (length - 1.0) / 2.0).abs());
                    over(k as i64, noisy(w, noise, dice(i as i64, (clock.secs * 20.0) as i64, 1)))
                })
            }
            Pattern::YoYo { center, steepness } => {
                let (k, x) = (u.floor(), u - u.floor());
                let c = center.clamp(0.0, 1.0);
                let level = if x < c { x / c } else { (1.0 - x) / (1.0 - c).max(1e-9) };
                let lit = (n * level.powf(1.0 + 4.0 * steepness)).round();
                Box::new(move |i| if i < lit { over(k as i64, 1.0) } else { first.clone() })
            }
            Pattern::Fill => {
                // The first drop travels n pixels, the next one n - 1, and so on.
                let n = n.round().max(1.0);
                let mut step = ((u - u.floor()) * n * (n + 1.0) / 2.0 + 1e-9).floor();
                let mut filled = 0.0;
                while filled < n - 1.0 && step >= n - filled {
                    step -= n - filled;
                    filled += 1.0;
                }
                let k = u.floor() as i64;
                Box::new(move |i| if i == step || i >= n - filled { over(k, 1.0) } else { first.clone() })
            }
            Pattern::Rain { length, distance, fringe, noise } => {
                let period = (length + distance).max(1.0);
                Box::new(move |i| {
                    let Some((k, x)) = streak(i, period).filter(|s| s.1 < length) else { return first.clone() };
                    let f = if fringe > 0.0 { ((x / length - 1.0 + fringe) / fringe).max(0.0) } else { 0.0 };
                    over(k, noisy((f * FRAC_PI_2).cos(), noise, dice(k, i as i64, 2)))
                })
            }
            Pattern::Meteor { length, distance, trail } => {
                let period = (length + distance).max(1.0);
                // Each lit pixel loses a fixed share at random moments.
                let keep = 1.0 - 0.5 * (-1.8 * trail).exp();
                let rate = 8.0 * (1.0 - trail).max(0.02).powf(1.4);
                let speed = if clock.secs > 0.0 { (u - clock.grid.unwrap_or(phase)).abs() / clock.secs * period } else { 0.0 };
                Box::new(move |i| {
                    let Some((k, x)) = streak(i, period) else { return first.clone() };
                    let mut left = if speed > 0.0 { (x - length) / speed } else { 0.0 };
                    let (mut w, mut roll) = (1.0, 0);
                    while left > 0.0 && w > 0.004 {
                        left += (1.0 - dice(k, i as i64, roll)).max(1e-9).ln() / rate;
                        if left > 0.0 {
                            w *= keep;
                        }
                        roll += 1;
                    }
                    over(k, w)
                })
            }
            Pattern::Snakes { length, distance, speed, fringe, noise } => {
                // A long random queue that starts over once it has passed.
                let between = |(a, b): (f64, f64), k: i64, c: i64| {
                    (a + dice(k, c, 3) * (b.max(a) - a + 1.0)).floor().clamp(a, b.max(a))
                };
                let count = SNAKES as i64 * front;
                let mut ends = Vec::with_capacity(count as usize);
                let mut total = 0.0;
                for k in 0..count {
                    let l = between(length, k, 0).max(1.0);
                    ends.push((total, l));
                    total += l + between(distance, k, 1).max(0.0);
                }
                // Measured at 0.25 and 0.5; a straight line in between.
                let head = clock.secs * (12.0 + 56.0 * speed.max(0.0));
                Box::new(move |i| {
                    let x = (head - i).floor();
                    if x < 0.0 {
                        return first.clone();
                    }
                    let x = x % total;
                    let k = ends.partition_point(|e| e.0 <= x).max(1) - 1;
                    let (start, l) = ends[k];
                    let d = x - start;
                    if d >= l {
                        return first.clone();
                    }
                    let w = fringed(l, fringe, (d - (l - 1.0) / 2.0).abs());
                    over(k as i64, noisy(w, noise, dice(i as i64, k as i64, 4)))
                })
            }
            Pattern::Fire { speed, cooling, sparking } => {
                let t = clock.secs * (0.6 + 1.8 * speed);
                Box::new(move |i| {
                    // Flames climb, flicker and lick up to a wandering height.
                    let h = i / n.max(1.0);
                    let tongue = drift(i * 0.35 - t * 6.0, 0, 5);
                    let flicker = drift(t * 9.0, i as i64, 6);
                    let burst = drift(t * 2.0, (i / 5.0) as i64, 7);
                    let height = 0.35 + 0.9 * (1.0 - cooling) + 0.5 * sparking * burst;
                    let heat = (1.15 - h / height.max(0.05)) * (0.55 + 0.6 * tongue) + 0.35 * (flicker - 0.5);
                    palette(values, heat)
                })
            }
            Pattern::Jellyfish { count, size, speed, fringe, palette: whole } => {
                let t = clock.secs;
                let blobs: Vec<(f64, f64, f64, i64)> = (0..count.clamp(0.0, 200.0) as i64).map(|j| {
                    let way = if dice(j, 0, 8) < 0.5 { -1.0 } else { 1.0 };
                    let pace = way * speed * (2.0 + 6.0 * dice(j, 1, 8));
                    // They come and go, so fewer than `count` show at a time.
                    let life = (t * (0.08 + 0.12 * dice(j, 2, 8)) + dice(j, 3, 8)).rem_euclid(1.0);
                    let pulse = 0.65 + 0.35 * (t * TAU * (0.3 + 0.5 * dice(j, 4, 8)) + j as f64).sin();
                    let half = 0.5 + 6.0 * size * pulse * (life * PI).sin();
                    ((dice(j, 5, 8) * n + pace * t).rem_euclid(n.max(1.0)), half, (life * PI).sin(), j)
                }).collect();
                let front = &values[1.min(values.len() - 1)..];
                Box::new(move |i| {
                    let mut out = first.clone();
                    for &(at, half, bright, j) in &blobs {
                        let d = (i - at).abs();
                        let d = d.min(n - d) / half;
                        if d >= 1.0 {
                            continue;
                        }
                        let w = if fringe > 0.0 { (((1.0 - d) / fringe).min(1.0) * FRAC_PI_2).sin() } else { 1.0 };
                        let c = if whole { palette(front, w * bright) } else { front[j as usize % front.len()].clone() };
                        out = Value::lerp(&out, &c, w * bright);
                    }
                    out
                })
            }
        }
    }
}

/// `x` 0..1 through evenly spaced samples.
fn palette(values: &[Value], x: f64) -> Value {
    let x = x.clamp(0.0, 1.0) * (values.len() - 1) as f64;
    let i = (x as usize).min(values.len().saturating_sub(2));
    Value::lerp(&values[i], &values[(i + 1).min(values.len() - 1)], x - i as f64)
}

#[cfg(test)]
mod tests {
    use super::*;

    const RGB: [[f64; 3]; 4] = [[0.0; 3], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];

    /// Eight pixels as letters; faded ones in lower case.
    fn row(p: &Pattern, from: usize, phase: f64, round: f64, grid: Option<f64>) -> String {
        let values: Vec<Value> = RGB[from..].iter().map(|c| Value::Rgb(*c)).collect();
        let s = p.sampler(&values, 8.0, phase, Clock { round, grid, secs: round * 4.0 });
        (0..8).map(|i| match s(i as f64) {
            Value::Rgb(c) => {
                let top = (0..3).max_by(|a, b| c[*a].total_cmp(&c[*b])).unwrap();
                match c[top] {
                    v if v < 0.01 => '.',
                    v if v > 0.99 => ['R', 'G', 'B'][top],
                    _ => ['r', 'g', 'b'][top],
                }
            }
            _ => '?',
        }).collect()
    }

    // The rows below are what Lightkey 6.0.2 sent for the same settings.

    #[test]
    fn chase() {
        let p = Pattern::Chase { shift: 0.25, delay: 0.0, smooth: 0.0, steps: 1.0 };
        assert_eq!(row(&p, 1, 0.0, 0.01, None), "RBBBBGGG");
        assert_eq!(row(&p, 1, 0.0, 0.34, None), "GRRRRBBB");
        assert_eq!(row(&p, 1, 0.25, 0.01, None), "RRRRBBBB");
        let p = Pattern::Chase { shift: 0.0, delay: 0.25, smooth: 0.0, steps: 1.0 };
        assert_eq!(row(&p, 1, 0.0, 0.01, None), "RRRRRRRR");
        assert_eq!(row(&p, 1, 0.0, 0.43, None), "GGRRRRRR");
        let p = Pattern::Chase { shift: 1.0, delay: 0.0, smooth: 0.0, steps: 3.0 };
        assert_eq!(row(&p, 1, 0.0, 0.01, None), "RBBBGGGR");
        // On the beat the time offset is ignored: one pixel per beat.
        let p = Pattern::Chase { shift: 0.5, delay: 0.0, smooth: 0.0, steps: 2.0 };
        assert_eq!(row(&p, 1, 0.0, 2.1, Some(1.6)), "GRRBBGGR");
        assert_eq!(row(&p, 1, 0.0, 3.1, Some(1.6)), "GGRRBBGG");
    }

    #[test]
    fn streaks() {
        let p = Pattern::Rain { length: 4.0, distance: 2.0, fringe: 0.0, noise: 0.0 };
        assert_eq!(row(&p, 0, 0.0, 0.01, None), "R.......");
        assert_eq!(row(&p, 0, 0.0, 1.21, None), "GG..RRRR");
        assert_eq!(row(&p, 0, 0.5, 0.01, None), "RRRR....");
        // On the beat nothing shows before the first beat.
        assert_eq!(row(&p, 0, 0.0, 2.9, Some(2.4)), "........");
        assert_eq!(row(&p, 0, 0.0, 3.01, Some(2.4)), "R.......");
        let p = Pattern::Snakes { length: (4.0, 4.0), distance: (3.0, 3.0), speed: 0.5, fringe: 1.0, noise: 0.0 };
        assert_eq!(row(&p, 0, 0.0, 0.159 / 4.0, None), "...rrrr.");
    }

    #[test]
    fn scanner() {
        let p = Pattern::Scanner { length: 3.0, overshoot: 0.0, fringe: 0.0, noise: 0.0 };
        let at = |u| row(&p, 0, 0.0, u, None);
        assert_eq!([at(0.01), at(0.41), at(0.51), at(0.61)], ["RRR.....", "....RRR.", ".....GGG", "....GGG."]);
        assert_eq!(row(&p, 0, 0.0, 12.41, Some(12.4)), "..RRR...");
        for (length, fringe, want) in [
            (3.0, 1.0, vec![181, 255, 181]), (4.0, 1.0, vec![181, 247, 247, 181]), (6.0, 1.0, vec![142, 212, 251, 251, 212, 142]),
            (7.0, 0.5, vec![181, 255, 255, 255, 255, 255, 181]), (8.0, 0.5, vec![207, 255, 255, 255, 255, 255, 255, 207]),
        ] {
            for (i, want) in want.into_iter().enumerate() {
                let got = fringed(length, fringe, (i as f64 - (length - 1.0) / 2.0).abs()) * 255.0;
                assert!((got - want as f64).abs() < 1.0, "length {length}, pixel {i}: {got}, not {want}");
            }
        }
    }

    #[test]
    fn filling() {
        let at = |p: &Pattern, u| row(p, 0, 0.0, u, None);
        assert_eq!(at(&Pattern::Fill, 0.8 / 4.0), ".......R");
        assert_eq!(at(&Pattern::Fill, 1.8 / 4.0), ".R....RR");
        assert_eq!(at(&Pattern::Fill, 3.95 / 4.0), "RRRRRRRR");
        let p = Pattern::YoYo { center: 0.25, steepness: 0.0 };
        assert_eq!([at(&p, 0.12), at(&p, 0.25), at(&p, 0.5), at(&p, 1.01)], ["RRRR....", "RRRRRRRR", "RRRRR...", "........"]);
        let p = Pattern::YoYo { center: 0.0, steepness: 0.5 };
        assert_eq!(row(&p, 0, 0.0, 34.05, Some(33.8)), "GGGGGGG.");
        assert_eq!(row(&p, 0, 0.0, 34.65, Some(33.8)), "........");
    }

    #[test]
    fn random_patterns_stay_in_range_and_repeat_exactly() {
        let all = [
            Pattern::Fire { speed: 0.5, cooling: 0.5, sparking: 0.5 },
            Pattern::Jellyfish { count: 30.0, size: 0.5, speed: 0.75, fringe: 1.0, palette: true },
            Pattern::Meteor { length: 2.0, distance: 8.0, trail: 0.5 },
            Pattern::Snakes { length: (5.0, 20.0), distance: (2.0, 8.0), speed: 0.25, fringe: 0.0, noise: 1.0 },
        ];
        let values: Vec<Value> = RGB.iter().map(|c| Value::Rgb(*c)).collect();
        for p in all {
            let mut seen = std::collections::BTreeSet::new();
            for step in 0..200 {
                let t = step as f64 * 0.37;
                let clock = Clock { round: t, grid: None, secs: t };
                let (a, b) = (p.sampler(&values, 40.0, 0.0, clock), p.sampler(&values, 40.0, 0.0, clock));
                let lit = (0..40).filter(|i| {
                    let v = a(*i as f64);
                    assert_eq!(v, b(*i as f64));
                    let Value::Rgb(c) = v else { panic!() };
                    assert!(c.iter().all(|c| (0.0..=1.0).contains(c)), "{p:?} {c:?}");
                    c.iter().any(|c| *c > 0.05)
                }).count();
                seen.insert(lit);
            }
            assert!(seen.len() > 3, "{p:?} does not move: {seen:?}");
        }
        // Damaged files must not hang or crash.
        for p in [Pattern::Rain { length: 0.0, distance: 0.0, fringe: 0.0, noise: 0.0 }, Pattern::Fill] {
            for values in [&values[..0], &values[..1], &values[..2]] {
                p.sampler(values, 0.0, 0.0, Clock { round: 0.3, grid: None, secs: 1.0 })(0.0);
            }
        }
    }
}
