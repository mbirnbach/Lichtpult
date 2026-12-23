//! Curves and movement paths: pure functions of time, 0..1 per round.
//!
//! The spline and its timing reproduce what Lightkey 6.0.2 sends, measured
//! from its output (docs/lightkey-format.md).

use serde::{Deserialize, Serialize};

/// One value over time. `y` is 0..1 of the property's range.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Curve {
    /// (x, y), sorted by x. The last point meets the first of the next round.
    pub points: Vec<(f64, f64)>,
    /// Per segment: curved or straight.
    pub curved: Vec<bool>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum PathKind {
    /// Straight at constant speed.
    Line,
    Smooth,
    /// Jumps from point to point.
    Points,
}

/// A closed pan/tilt figure in degrees.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Path {
    pub kind: PathKind,
    pub points: Vec<(f64, f64)>,
}

/// Cubic from `p[1]` to `p[2]` over `h[1]`; `h[0]` and `h[2]` are the lengths
/// of the neighbouring segments. `x` is 0..1.
pub(crate) fn spline(p: [f64; 4], h: [f64; 3], x: f64) -> f64 {
    let slope = |i: usize| if h[i] > 0.0 { (p[i + 1] - p[i]) / h[i] } else { 0.0 };
    let tangent = |i: usize| match h[i] + h[i + 1] {
        s if s > 0.0 => (slope(i) * h[i + 1] + slope(i + 1) * h[i]) / s * h[1],
        _ => 0.0,
    };
    let (x2, x3) = (x * x, x * x * x);
    (2.0 * x3 - 3.0 * x2 + 1.0) * p[1] + (x3 - 2.0 * x2 + x) * tangent(0)
        + (3.0 * x2 - 2.0 * x3) * p[2] + (x3 - x2) * tangent(1)
}

/// Ready-made ways to fade: key and name.
pub const FADES: &[(&str, &str)] = &[
    ("straight", "Straight"), ("smooth", "Smooth"), ("slow_start", "Slow start"), ("slow_end", "Slow end"),
    ("early", "Done early"), ("steps", "In steps"), ("flicker", "Flicker on"),
];

/// Ready-made shapes of one round: key and name.
pub const CURVES: &[(&str, &str)] = &[
    ("sine", "Wave"), ("triangle", "Up and down"), ("rise", "Rise"), ("fall", "Fall"), ("pulse", "Half on, half off"),
    ("flash", "Short flash"), ("double", "Two beats"), ("stairs", "Stairs"),
];

/// Ready-made paths: key and name.
pub const PATHS: &[(&str, &str)] = &[
    ("circle", "Circle"), ("eight", "Figure eight"), ("sweep", "Side to side"), ("nod", "Up and down"), ("square", "Square"),
    ("triangle", "Triangle"), ("star", "Star"), ("wave", "Wave"), ("zigzag", "Zigzag"), ("corners", "Jump between corners"),
    ("flower", "Flower"), ("spiral", "Spiral"), ("sway", "Slow bow"), ("jumps", "Jump around"),
];

/// Points closer than this count as above each other.
const GAP: f64 = 1e-6;
/// The most points a drawn curve or path can have.
pub const MOST: usize = 200;

impl Curve {
    pub fn straight(points: &[(f64, f64)]) -> Curve {
        Curve { points: points.to_vec(), curved: vec![false; points.len().saturating_sub(1)] }
    }

    fn round(n: usize, f: impl Fn(f64) -> f64) -> Curve {
        Curve { points: (0..=n).map(|i| i as f64 / n as f64).map(|x| (x, f(x))).collect(), curved: vec![true; n] }
    }

    /// One of `FADES`, from 0 to 1.
    pub fn fade(key: &str) -> Option<Curve> {
        Some(match key {
            "straight" => Curve::straight(&[(0.0, 0.0), (1.0, 1.0)]),
            "smooth" => Curve::round(4, |x| (1.0 - (x * std::f64::consts::PI).cos()) / 2.0),
            "slow_start" => Curve::round(4, |x| x * x),
            "slow_end" => Curve::round(4, |x| 1.0 - (1.0 - x) * (1.0 - x)),
            "early" => Curve::straight(&[(0.0, 0.0), (0.75, 1.0), (1.0, 1.0)]),
            "steps" => Curve::straight(&[(0.0, 0.0), (0.25, 0.0), (0.25, 0.25), (0.5, 0.25), (0.5, 0.5), (0.75, 0.5), (0.75, 0.75), (1.0, 0.75), (1.0, 1.0)]),
            "flicker" => Curve::straight(&[(0.0, 0.0), (0.0, 0.4), (0.08, 0.4), (0.08, 0.0), (0.3, 0.0), (0.3, 0.6), (0.4, 0.6), (0.4, 0.1), (0.6, 0.1), (0.6, 0.8), (0.65, 0.8), (0.65, 0.2), (0.85, 0.2), (0.85, 1.0), (1.0, 1.0)]),
            _ => return None,
        })
    }

    /// One of `CURVES`.
    pub fn shape(key: &str) -> Option<Curve> {
        Some(match key {
            "sine" => Curve::round(8, |x| (1.0 - (x * std::f64::consts::TAU).cos()) / 2.0),
            "triangle" => Curve::straight(&[(0.0, 0.0), (0.5, 1.0), (1.0, 0.0)]),
            "rise" => Curve::straight(&[(0.0, 0.0), (1.0, 1.0)]),
            "fall" => Curve::straight(&[(0.0, 1.0), (1.0, 0.0)]),
            "pulse" => Curve::straight(&[(0.0, 1.0), (0.5, 1.0), (0.5, 0.0), (1.0, 0.0)]),
            "flash" => Curve::straight(&[(0.0, 1.0), (0.15, 0.0), (1.0, 0.0)]),
            "double" => Curve::straight(&[(0.0, 0.0), (0.06, 1.0), (0.2, 0.0), (0.26, 0.7), (0.45, 0.0), (1.0, 0.0)]),
            "stairs" => Curve::straight(&[(0.0, 0.0), (0.25, 0.0), (0.25, 0.33), (0.5, 0.33), (0.5, 0.67), (0.75, 0.67), (0.75, 1.0), (1.0, 1.0)]),
            _ => return None,
        })
    }

    /// Upside down: a fade out seen as progress.
    pub fn flipped(mut self) -> Curve {
        self.points.iter_mut().for_each(|p| p.1 = 1.0 - p.1);
        self
    }

    pub fn check(&self) -> Result<(), String> {
        let p = &self.points;
        if !(2..=MOST).contains(&p.len()) {
            return Err(format!("a curve needs 2 to {MOST} points"));
        }
        if p.iter().any(|p| !(0.0..=1.0).contains(&p.0) || !(0.0..=1.0).contains(&p.1)) {
            return Err("the points of a curve must be from 0 to 1".into());
        }
        if p.windows(2).any(|w| w[0].0 > w[1].0) || p[0].0 > GAP || p[p.len() - 1].0 < 1.0 - GAP {
            return Err("the points of a curve must run from 0 to 1, from left to right".into());
        }
        Ok(())
    }

    pub fn check_fade(&self) -> Result<(), String> {
        self.check()?;
        if self.points[0].1 > 0.01 || self.points[self.points.len() - 1].1 < 0.99 {
            return Err("a fade must start at 0 and end at 1".into());
        }
        Ok(())
    }

    /// Adds a point; the result is its number.
    pub fn add_point(&mut self, x: f64, y: f64) -> Option<usize> {
        let n = self.points.len();
        if !(2..MOST).contains(&n) {
            return None;
        }
        let i = (1..n - 1).find(|i| self.points[*i].0 > x).unwrap_or(n - 1);
        self.curved.resize(n - 1, false);
        self.points.insert(i, (x, y));
        self.curved.insert(i, self.curved[i - 1]);
        self.move_point(i, x, y);
        Some(i)
    }

    /// The ends only move up and down, the others stay between their neighbours.
    pub fn move_point(&mut self, i: usize, x: f64, y: f64) {
        let n = self.points.len();
        if i >= n {
            return;
        }
        let x = if i == 0 || i + 1 == n { self.points[i].0 } else { x.max(self.points[i - 1].0).min(self.points[i + 1].0) };
        self.points[i] = (x, y.clamp(0.0, 1.0));
    }

    /// The ends stay.
    pub fn remove_point(&mut self, i: usize) {
        if i > 0 && i + 1 < self.points.len() {
            self.points.remove(i);
            if i < self.curved.len() {
                self.curved.remove(i);
            }
        }
    }

    /// Like `at` for something that happens once: it does not join up with a
    /// next round, and never leaves 0 to 1.
    pub fn once(&self, u: f64) -> f64 {
        let p = &self.points;
        let n = p.len();
        if n < 2 {
            return u.clamp(0.0, 1.0);
        }
        if u >= 1.0 {
            return p[n - 1].1;
        }
        let u = u.max(0.0);
        let i = (0..n - 1).rev().find(|&i| p[i].0 <= u).unwrap_or(0);
        let (a, b) = (p[i], p[i + 1]);
        let h = b.0 - a.0;
        if h <= 0.0 || u >= b.0 {
            return b.1;
        }
        let x = ((u - a.0) / h).max(0.0);
        if !self.curved.get(i).copied().unwrap_or(false) {
            return a.1 + (b.1 - a.1) * x;
        }
        // The ends go on in the direction they have.
        let before = if i > 0 { p[i - 1] } else { (a.0 - h, 2.0 * a.1 - b.1) };
        let after = if i + 2 < n { p[i + 2] } else { (b.0 + h, 2.0 * b.1 - a.1) };
        spline([before.1, a.1, b.1, after.1], [a.0 - before.0, h, after.0 - b.0], x).clamp(0.0, 1.0)
    }

    pub fn at(&self, u: f64) -> f64 {
        let p = &self.points;
        let n = p.len().saturating_sub(1);
        let Some(&(_, only)) = p.first() else { return 0.0 };
        let u = u.rem_euclid(1.0);
        // The last segment starting at or before `u`, so steps switch cleanly.
        let Some(i) = (0..n).rev().find(|&i| p[i].0 <= u) else { return only };
        let ((x0, y0), (x1, y1)) = (p[i], p[i + 1]);
        let h = x1 - x0;
        if h <= 0.0 || u >= x1 {
            return y1;
        }
        let x = (u - x0) / h;
        if !self.curved.get(i).copied().unwrap_or(false) {
            return y0 + (y1 - y0) * x;
        }
        let before = if i == 0 { (p[n - 1].0 - 1.0, p[n - 1].1) } else { p[i - 1] };
        let after = if i + 1 == n { (p[1].0 + 1.0, p[1].1) } else { p[i + 2] };
        spline([before.1, y0, y1, after.1], [x0 - before.0, h, after.0 - x1], x)
    }
}

/// Splits a round into segments of the given relative lengths and returns the
/// segment at `u` with the position inside it.
fn segment(lengths: &[f64], u: f64) -> Option<(usize, f64)> {
    let total: f64 = lengths.iter().sum();
    if total <= 0.0 {
        return None;
    }
    let mut t = u.rem_euclid(1.0) * total;
    for (i, &h) in lengths.iter().enumerate() {
        if t < h {
            return Some((i, t / h));
        }
        t -= h;
    }
    Some((lengths.len() - 1, 1.0))
}

impl Path {
    /// One of `PATHS`, 60 degrees wide and high at most, around pan 0 and tilt 45.
    pub fn shape(key: &str) -> Option<Path> {
        use std::f64::consts::TAU;
        let ring = |n: usize, f: &dyn Fn(f64) -> (f64, f64)| (0..n).map(|i| f(i as f64 / n as f64 * TAU)).collect::<Vec<_>>();
        let (kind, points) = match key {
            "circle" => (PathKind::Smooth, ring(8, &|a| (a.sin(), a.cos()))),
            "eight" => (PathKind::Smooth, ring(12, &|a| (a.sin(), 0.5 * (2.0 * a).sin()))),
            "sweep" => (PathKind::Smooth, vec![(-1.0, 0.0), (0.0, 0.0), (1.0, 0.0), (0.0, 0.0)]),
            "nod" => (PathKind::Smooth, vec![(0.0, -1.0), (0.0, 0.0), (0.0, 1.0), (0.0, 0.0)]),
            "square" => (PathKind::Line, vec![(-1.0, 1.0), (1.0, 1.0), (1.0, -1.0), (-1.0, -1.0)]),
            "triangle" => (PathKind::Line, vec![(0.0, 1.0), (1.0, -1.0), (-1.0, -1.0)]),
            "star" => (PathKind::Line, (0..5).map(|i| (i as f64 * 0.4 * TAU).sin_cos()).collect()),
            "wave" => (PathKind::Smooth, vec![(-1.0, 0.0), (-0.5, 0.5), (0.0, 0.0), (0.5, -0.5), (1.0, 0.0), (0.5, -0.5), (0.0, 0.0), (-0.5, 0.5)]),
            "zigzag" => (PathKind::Line, vec![(-1.0, -0.5), (-0.5, 0.5), (0.0, -0.5), (0.5, 0.5), (1.0, -0.5), (0.5, 0.5), (0.0, -0.5), (-0.5, 0.5)]),
            "corners" => (PathKind::Points, vec![(-1.0, 1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, -1.0)]),
            // Five petals, drawn in one go.
            "flower" => (PathKind::Smooth, ring(40, &|a| ((5.0 * a).cos() * a.sin(), (5.0 * a).cos() * a.cos()))),
            // Out in two rounds and back in two more.
            "spiral" => (PathKind::Smooth, ring(32, &|a| { let r = 1.0 - 0.85 * (a / std::f64::consts::PI - 1.0).abs(); (r * (4.0 * a).sin(), r * (4.0 * a).cos()) })),
            "sway" => (PathKind::Smooth, vec![(-1.0, 0.4), (-0.5, -0.2), (0.0, -0.4), (0.5, -0.2), (1.0, 0.4), (0.5, -0.2), (0.0, -0.4), (-0.5, -0.2)]),
            "jumps" => (PathKind::Points, vec![(0.2, 0.9), (-0.8, -0.3), (0.9, 0.1), (-0.1, -0.9), (-0.6, 0.7), (0.6, -0.6), (0.0, 0.1), (-1.0, 0.2), (0.8, 0.8), (-0.4, -0.6)]),
            _ => return None,
        };
        Some(Path { kind, points: points.into_iter().map(|(x, y)| (30.0 * x, 45.0 + 30.0 * y)).collect() })
    }

    pub fn check(&self) -> Result<(), String> {
        if !(2..=MOST).contains(&self.points.len()) {
            return Err(format!("a path needs 2 to {MOST} points"));
        }
        if self.points.iter().any(|p| !(-720.0..=720.0).contains(&p.0) || !(-360.0..=360.0).contains(&p.1)) {
            return Err("pan must be within 720 and tilt within 360 degrees".into());
        }
        Ok(())
    }

    pub fn at(&self, u: f64) -> Option<(f64, f64)> {
        let p = &self.points;
        let n = p.len();
        let first = *p.first()?;
        let dist = |a: (f64, f64), b: (f64, f64)| (a.0 - b.0).hypot(a.1 - b.1);
        match self.kind {
            PathKind::Points => Some(p[((u.rem_euclid(1.0) * n as f64) as usize).min(n - 1)]),
            PathKind::Line => {
                let h: Vec<f64> = (0..n).map(|i| dist(p[i], p[(i + 1) % n])).collect();
                let Some((i, x)) = segment(&h, u) else { return Some(first) };
                let (a, b) = (p[i], p[(i + 1) % n]);
                Some((a.0 + (b.0 - a.0) * x, a.1 + (b.1 - a.1) * x))
            }
            PathKind::Smooth => {
                // A segment lasts as long as the square root of the distance
                // *before* it. Odd, but it is what Lightkey does.
                let h: Vec<f64> = (0..n).map(|i| dist(p[(i + n - 1) % n], p[i]).sqrt()).collect();
                let Some((i, x)) = segment(&h, u) else { return Some(first) };
                // Also measured: the first segment has no memory of the last.
                let before = if i == 0 { h[0] } else { h[i - 1] };
                let lens = [before, h[i], h[(i + 1) % n]];
                let q = [p[(i + n - 1) % n], p[i], p[(i + 1) % n], p[(i + 2) % n]];
                Some((spline(q.map(|q| q.0), lens, x), spline(q.map(|q| q.1), lens, x)))
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Positions Lightkey sent for a 10 s round of this figure.
    #[test]
    fn smooth_path_matches_recorded_output() {
        let p = Path { kind: PathKind::Smooth, points: vec![(-45.0, 30.0), (-30.0, 80.0), (45.0, 30.0), (30.0, 80.0)] };
        let recorded = [
            (0.277, -47.5, 31.5),
            (1.252, -49.7, 52.3),
            (2.226, -41.2, 76.1),
            (3.201, -19.7, 75.1),
            (4.176, 19.5, 46.9),
            (5.152, 47.4, 29.7),
            (6.127, 52.9, 46.6),
            (7.102, 43.8, 73.1),
            (8.077, 23.7, 77.4),
            (9.053, -14.3, 50.8),
        ];
        for (t, a, b) in recorded {
            let (pan, tilt) = p.at(t / 10.0).unwrap();
            assert!((pan - a).abs() < 0.3 && (tilt - b).abs() < 0.3, "{t}: {pan} {tilt}, recorded {a} {b}");
        }
    }

    #[test]
    fn line_and_points() {
        let mut p = Path { kind: PathKind::Line, points: vec![(0.0, 45.0), (0.0, -45.0)] };
        assert_eq!(p.at(0.25), Some((0.0, 0.0)));
        assert_eq!(p.at(0.75), Some((0.0, 0.0)));
        p.kind = PathKind::Points;
        assert_eq!((p.at(0.49), p.at(0.5)), (Some((0.0, 45.0)), Some((0.0, -45.0))));
        p.points = vec![(5.0, 5.0); 3];
        p.kind = PathKind::Smooth;
        assert_eq!(p.at(0.3), Some((5.0, 5.0)));
    }

    #[test]
    fn ready_made_curves_and_paths() {
        for (key, _) in FADES {
            let c = Curve::fade(key).unwrap();
            c.check_fade().unwrap();
            assert_eq!((c.once(-1.0).min(0.0), c.once(1.0), c.once(9.0)), (0.0, 1.0, 1.0), "{key}");
            assert!((0..=100).all(|i| (0.0..=1.0).contains(&c.once(i as f64 / 100.0))), "{key}");
        }
        CURVES.iter().for_each(|(key, _)| Curve::shape(key).unwrap().check().unwrap());
        PATHS.iter().for_each(|(key, _)| Path::shape(key).unwrap().check().unwrap());
        let close = |key, x, y: f64| (Curve::fade(key).unwrap().once(x) - y).abs() < 0.02;
        assert!(close("smooth", 0.25, 0.146) && close("slow_start", 0.1, 0.01) && close("slow_end", 0.5, 0.75) && close("early", 0.375, 0.5));
        assert_eq!(Curve::fade("early").unwrap().flipped().once(0.8), 0.0);
    }

    #[test]
    fn drawing_a_curve() {
        let mut c = Curve::shape("triangle").unwrap();
        c.curved[1] = true;
        assert_eq!(c.add_point(0.75, 0.9), Some(2));
        assert_eq!((c.points.len(), c.curved.clone()), (4, vec![false, true, true]));
        c.move_point(2, 0.1, 2.0);
        assert_eq!(c.points[2], (0.5, 1.0), "not past its neighbour");
        c.move_point(0, 0.4, 0.3);
        assert_eq!(c.points[0], (0.0, 0.3));
        c.remove_point(2);
        c.remove_point(0);
        assert_eq!((c.points.len(), c.curved.clone()), (3, vec![false, true]));
        c.check().unwrap();
        assert!(Curve::straight(&[(0.0, 0.0), (0.7, 0.2), (0.6, 1.0), (1.0, 0.0)]).check().is_err());
        assert!(Curve::straight(&[(0.0, 0.5), (1.0, 1.0)]).check_fade().is_err());
        assert!(Curve::straight(&[(0.0, f64::NAN), (1.0, 1.0)]).check().is_err());
    }

    #[test]
    fn curve_steps_and_wraps() {
        let c = Curve { points: vec![(0.0, 1.0), (0.0625, 1.0), (0.0625, 0.5), (1.0, 0.5)], curved: vec![false; 3] };
        assert_eq!([0.0, 0.06, 0.0625, 0.9, 1.01, -0.1].map(|u| c.at(u)), [1.0, 1.0, 0.5, 0.5, 1.0, 0.5]);
        let sine = Curve {
            points: (0..=8).map(|i| (i as f64 / 8.0, (i as f64 / 4.0 * std::f64::consts::PI).sin())).collect(),
            curved: vec![true; 8],
        };
        assert!((sine.at(0.3) - (0.6 * std::f64::consts::PI).sin()).abs() < 0.03);
    }
}
