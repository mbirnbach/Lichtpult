//! Our own sketches of gobos. Light types only name their gobos, so the
//! picture follows from words in the name; the real pattern may differ.

use eframe::egui::*;
use std::f32::consts::TAU;

#[derive(Clone, Copy, PartialEq, Debug)]
enum Kind { Open, Beams, Hazard, Heart, Stars, Flower, Spiral, Triangles, Squares, Lines, Dots, Ring, Leaves }

/// English and German.
const WORDS: &[(Kind, &[&str])] = &[
    (Kind::Open, &["open", "offen"]),
    (Kind::Hazard, &["biohazard", "radioactive"]),
    (Kind::Heart, &["heart", "herz"]),
    (Kind::Stars, &["star", "asterisk", "astrisk", "stern"]),
    (Kind::Flower, &["flower", "sun", "petal", "blume", "blüte", "sonne"]),
    (Kind::Spiral, &["spiral", "swirl", "hurricane", "hypnotic", "tunnel", "vortex", "wave", "wirbel", "strudel", "welle"]),
    (Kind::Beams, &["beam", "ray", "radial", "fan", "cone", "laser", "strahl", "fächer", "kegel"]),
    (Kind::Triangles, &["triang", "kite", "dreieck"]),
    (Kind::Squares, &["square", "diamond", "chess", "grid", "quadrat", "raute", "gitter", "karo"]),
    (Kind::Lines, &["line", "bar", "stripe", "striped", "dash", "linie", "streifen", "balken"]),
    (Kind::Leaves, &["leaves", "foliage", "leaf", "cloud", "shatter", "shred", "glass", "organic", "abstract", "splash", "breakup", "blob", "blatt", "blätter", "laub", "wolke", "scherbe"]),
    (Kind::Dots, &["dots", "bubble", "drops", "sprinkle", "circles", "holes", "punkte", "blasen", "tropfen", "kreise", "löcher"]),
    (Kind::Ring, &["circle", "circular", "ring", "donut", "dot", "spot", "hole", "eclipse", "kreis", "punkt", "loch"]),
];

fn kind(name: &str) -> Option<Kind> {
    let name = name.to_lowercase();
    let words: Vec<&str> = name.split(|c: char| !c.is_alphabetic()).collect();
    WORDS.iter().find(|(_, keys)| keys.iter().any(|k| words.iter().any(|w| w.starts_with(k)))).map(|k| k.0)
}

/// Draws the gobo as light on a dark disc.
pub fn draw(p: &Painter, at: Pos2, r: f32, name: &str, light: Color32) {
    let dark = Color32::from_rgb(12, 12, 22);
    let polar = |a: f32, d: f32| at + Vec2::angled(a - TAU / 4.0) * r * d;
    let fill = |points: Vec<Pos2>| {
        p.add(Shape::convex_polygon(points, light, Stroke::NONE));
    };
    p.circle_filled(at, r, dark);
    match kind(name) {
        Some(Kind::Open) => {
            p.circle_filled(at, r * 0.9, light);
        }
        Some(Kind::Beams) => (0..8).for_each(|i| {
            let a = i as f32 / 8.0 * TAU;
            fill(vec![polar(a, 0.12), polar(a - 0.17, 0.9), polar(a + 0.17, 0.9)]);
        }),
        Some(Kind::Hazard) => {
            for i in 0..3 {
                let a = i as f32 / 3.0 * TAU;
                fill(vec![polar(a, 0.25), polar(a - 0.5, 0.88), polar(a, 0.92), polar(a + 0.5, 0.88)]);
            }
            p.circle_filled(at, r * 0.15, light);
        }
        Some(Kind::Heart) => {
            for s in [-1.0, 1.0] {
                p.circle_filled(at + vec2(s * 0.27, -0.2) * r, r * 0.31, light);
            }
            fill(vec![at + vec2(-0.53, -0.02) * r, at + vec2(0.0, -0.22) * r, at + vec2(0.53, -0.02) * r, at + vec2(0.0, 0.66) * r]);
        }
        Some(Kind::Stars) => [(0.0, 0.0, 0.42), (0.7, 0.62, 0.2), (2.5, 0.62, 0.24), (4.6, 0.62, 0.2)].iter().for_each(|(a, d, s)| {
            let c = polar(*a, *d);
            for i in 0..5 {
                let t = i as f32 / 5.0 * TAU - TAU / 4.0;
                let side = Vec2::angled(t + TAU / 4.0) * r * *s * 0.32;
                fill(vec![c + Vec2::angled(t) * r * *s, c + side, c - side]);
            }
        }),
        Some(Kind::Flower) => {
            for i in 0..6 {
                p.circle_filled(polar(i as f32 / 6.0 * TAU, 0.58), r * 0.25, light);
            }
            p.circle_filled(at, r * 0.2, light);
        }
        Some(Kind::Spiral) => (0..2).for_each(|arm| {
            let line = (0..=40).map(|i| i as f32 / 40.0).map(|t| polar(t * TAU * 1.1 + arm as f32 * TAU / 2.0, 0.06 + t * 0.82)).collect();
            p.add(Shape::line(line, Stroke::new(r * 0.15, light)));
        }),
        Some(Kind::Triangles) => [0.85, 0.45].iter().for_each(|d| {
            let points = (0..3).map(|i| polar(i as f32 / 3.0 * TAU, *d)).collect();
            p.add(Shape::closed_line(points, Stroke::new(r * 0.13, light)));
        }),
        Some(Kind::Squares) => (-1..=1).for_each(|x| (-1..=1).filter(|y| (x + y) % 2 == 0).for_each(|y| {
            let c = at + vec2(x as f32, y as f32) * r * 0.42;
            p.rect_filled(Rect::from_center_size(c, Vec2::splat(r * 0.4)), 0, light);
        })),
        Some(Kind::Lines) => (-2..=2).for_each(|i| {
            let x = i as f32 * 0.34;
            let h = (0.8 - x * x).max(0.0).sqrt();
            p.line_segment([at + vec2(x, -h) * r, at + vec2(x, h) * r], Stroke::new(r * 0.14, light));
        }),
        Some(Kind::Dots) => {
            p.circle_filled(at, r * 0.2, light);
            for (n, d, s) in [(5, 0.45, 0.13), (8, 0.77, 0.12)] {
                for i in 0..n {
                    p.circle_filled(polar(i as f32 / n as f32 * TAU, d), r * s, light);
                }
            }
        }
        Some(Kind::Ring) => {
            p.circle_stroke(at, r * 0.55, Stroke::new(r * 0.25, light));
        }
        Some(Kind::Leaves) => (0..9).for_each(|i| {
            // Uneven spots, the same every time.
            let (a, d) = (i as f32 * 2.4, 0.15 + (i as f32 / 9.0).sqrt() * 0.62);
            let (c, along) = (polar(a, d), Vec2::angled(a * 1.7) * r * 0.22);
            fill(vec![c + along, c + along.rot90() * 0.5, c - along, c - along.rot90() * 0.5]);
        }),
        None => {
            // Nothing known but its place on the wheel.
            let digits: String = name.chars().skip_while(|c| !c.is_ascii_digit()).take_while(char::is_ascii_digit).collect();
            let text = if digits.is_empty() { name.chars().next().map(String::from).unwrap_or_default() } else { digits };
            p.text(at, Align2::CENTER_CENTER, text, FontId::proportional(r * 1.0), light);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_to_pictures() {
        for (name, want) in [
            ("open", Some(Kind::Open)), ("builtin.beams_08_circle", Some(Kind::Beams)), ("builtin.circles_50_biohazard", Some(Kind::Hazard)),
            ("builtin.symbol_40_heart2", Some(Kind::Heart)), ("3 Stars", Some(Kind::Stars)), ("Gobo 4", None), ("2 Dots", Some(Kind::Dots)),
            ("5 Big circle", Some(Kind::Ring)), ("7 Earth", None),
        ] {
            assert_eq!(kind(name), want, "{name}");
        }
    }
}
