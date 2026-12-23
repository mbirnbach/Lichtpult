//! Drawings of what stands and hangs around the lights, seen from above.

use crate::{app::STEP, lang::t, tf, theme::*};
use eframe::egui::*;
use lichtwerk_core::stage::{StageObject, Thing};
use std::io::Cursor;
use uuid::Uuid;

const LINE: Color32 = Color32::from_rgb(168, 171, 208);
const BODY: Color32 = Color32::from_rgb(76, 78, 126);
const FLOOR: Color32 = Color32::from_rgb(68, 69, 118);
/// Pictures are kept no larger than this on either side.
const SIDE: u32 = 1600;

type Place<'a> = &'a dyn Fn((f64, f64)) -> Pos2;

/// What a drag changes.
#[derive(Clone, Copy, PartialEq)]
pub enum Part {
    All,
    Corner,
    /// The first or last end of something long.
    End(bool),
    Turn,
}

#[derive(Clone, Copy)]
pub struct Hold {
    pub id: Uuid,
    pub part: Part,
    pub from: Pos2,
}

impl Hold {
    /// The thing after dragging from one place on the plan to another.
    pub fn apply(&self, o: &StageObject, from: (f64, f64), to: (f64, f64)) -> StageObject {
        let mut o = o.clone();
        let snap = |v: f64| (v / STEP).round() * STEP;
        match self.part {
            Part::All => (o.x, o.y) = (snap(o.x + to.0 - from.0), snap(o.y + to.1 - from.1)),
            Part::Turn => {
                // The handle is above the middle.
                let deg = (to.1 - o.y).atan2(to.0 - o.x).to_degrees() - 90.0;
                o.rotation_deg = ((deg / 15.0).round() * 15.0).rem_euclid(360.0);
            }
            Part::End(last) => {
                let fixed = o.place((if last { -0.5 } else { 0.5 }, 0.0));
                let to = (snap(to.0), snap(to.1));
                let (dx, dy) = (to.0 - fixed.0, to.1 - fixed.1);
                if dx.hypot(dy) >= STEP {
                    o.size.0 = dx.hypot(dy);
                    (o.x, o.y) = ((to.0 + fixed.0) / 2.0, (to.1 + fixed.1) / 2.0);
                    let turn = if last { dy.atan2(dx) } else { (-dy).atan2(-dx) };
                    o.rotation_deg = turn.to_degrees().rem_euclid(360.0);
                }
            }
            Part::Corner => {
                // The opposite corner stays where it is.
                let fixed = o.place((-0.5, 0.5));
                let (x, y) = o.local(to);
                let old = o.size;
                let (w, h) = ((x + old.0 / 2.0).max(1.0), (old.1 / 2.0 - y).max(1.0));
                o.size = if matches!(o.kind, Thing::Picture | Thing::Text) {
                    let k = (w / old.0).max(h / old.1).max(4.0 / old.0.min(old.1));
                    (old.0 * k, old.1 * k)
                } else {
                    (snap(w).max(STEP), snap(h).max(STEP))
                };
                let off = o.place((-0.5, 0.5));
                (o.x, o.y) = (o.x + fixed.0 - off.0, o.y + fixed.1 - off.1);
            }
        }
        o
    }
}

fn long(o: &StageObject) -> bool {
    matches!(o.kind, Thing::Truss | Thing::Curtain | Thing::Screen | Thing::Line) && o.line.is_empty()
}

/// Marks the picked thing; the result is a handle that was just grabbed.
pub fn handles(ui: &mut Ui, p: &Painter, o: &StageObject, place: Place) -> Option<Hold> {
    let c = o.corners().map(place);
    p.add(Shape::closed_line(c.to_vec(), Stroke::new(1.5, MARK)));
    let mut spots = vec![];
    if long(o) {
        spots.push((Part::End(false), place(o.place((-0.5, 0.0))), CursorIcon::Grab));
        spots.push((Part::End(true), place(o.place((0.5, 0.0))), CursorIcon::Grab));
    } else {
        spots.push((Part::Corner, c[1], CursorIcon::ResizeNwSe));
        let (top, mid) = (place(o.place((0.0, 0.5))), place((o.x, o.y)));
        let out = if (top - mid).length() > 0.1 { (top - mid).normalized() } else { vec2(0.0, -1.0) };
        let knob = top + out * 18.0;
        p.line_segment([top, knob], Stroke::new(1.5, MARK));
        spots.push((Part::Turn, knob, CursorIcon::Grab));
    }
    let mut hold = None;
    for (i, (part, at, cursor)) in spots.into_iter().enumerate() {
        let r = ui.interact(Rect::from_center_size(at, Vec2::splat(16.0)), ui.scope_id().with(("handle", o.id, i)), Sense::drag()).on_hover_and_drag_cursor(cursor);
        p.circle(at, 5.0, Color32::WHITE, Stroke::new(1.5, FRAME));
        if r.drag_started() {
            hold = ui.input(|i| i.pointer.press_origin()).map(|from| Hold { id: o.id, part, from });
        }
    }
    hold
}

/// Swatches for its own colours, and a way back to the usual ones.
pub fn colors(ui: &mut Ui, o: &mut StageObject, filled: bool) {
    let usual = |c: Color32| c.to_srgba_unmultiplied();
    let line = if o.kind == Thing::Text { TEXT } else { LINE };
    let fill = if o.kind == Thing::Stage { FLOOR } else { BODY };
    let swatch = |ui: &mut Ui, label: &str, c: &mut Option<[u8; 4]>, before: Color32| {
        let mut now = c.unwrap_or(usual(before));
        let r = ui.color_edit_button_srgba_unmultiplied(&mut now);
        if r.labelled_by(ui.label(label).id).changed() {
            *c = Some(now);
        }
    };
    swatch(ui, t("Colour"), &mut o.color, line);
    if filled {
        swatch(ui, t("Inside"), &mut o.fill, fill);
    }
    if (o.color.is_some() || o.fill.is_some()) && ui.button(t("Usual colours")).clicked() {
        (o.color, o.fill) = (None, None);
    }
}

/// Points along a way, the same distance apart, each with its direction.
fn along(way: &[Pos2], step: f32) -> Vec<(Pos2, Vec2)> {
    let total: f32 = way.windows(2).map(|w| (w[1] - w[0]).length()).sum();
    let n = (total / step.max(1.0)).round().clamp(1.0, 400.0);
    let mut out = vec![];
    let (mut seg, mut before) = (0, 0.0);
    for i in 0..=n as usize {
        let want = total * i as f32 / n;
        while seg + 2 < way.len() && before + (way[seg + 1] - way[seg]).length() < want {
            before += (way[seg + 1] - way[seg]).length();
            seg += 1;
        }
        let d = way[seg + 1] - way[seg];
        let len = d.length().max(0.001);
        out.push((way[seg] + d * ((want - before) / len).clamp(0.0, 1.0), d / len));
    }
    out
}

pub fn draw(ui: &Ui, p: &Painter, o: &StageObject, place: Place, scale: f32) {
    let at = |u: f64, v: f64| place(o.place((u, v)));
    let paint = |c: Option<[u8; 4]>, usual| c.map_or(usual, |[r, g, b, a]| Color32::from_rgba_unmultiplied(r, g, b, a));
    let (line, body, floor, ink) = (paint(o.color, LINE), paint(o.fill, BODY), paint(o.fill, FLOOR), paint(o.color, TEXT));
    let thin = Stroke::new(1.0, line);
    let shape = |c: &[(f64, f64)], fill: Color32, stroke: Stroke| {
        p.add(Shape::convex_polygon(c.iter().map(|c| at(c.0, c.1)).collect(), fill, stroke));
    };
    let block = |u: f64, v: f64, w: f64, h: f64, fill: Color32, stroke: Stroke| {
        shape(&[(u - w / 2.0, v - h / 2.0), (u + w / 2.0, v - h / 2.0), (u + w / 2.0, v + h / 2.0), (u - w / 2.0, v + h / 2.0)], fill, stroke);
    };
    let oval = |u: f64, v: f64, w: f64, h: f64, fill: Color32, stroke: Stroke| {
        let c: Vec<_> = (0..40).map(|i| (i as f64 / 40.0 * std::f64::consts::TAU).sin_cos()).map(|(s, c)| (u + c * w / 2.0, v + s * h / 2.0)).collect();
        shape(&c, fill, stroke);
    };
    let (w, h) = (o.size.0 as f32 * scale, o.size.1 as f32 * scale);
    let bent = o.line.len() > 1;
    let way: Vec<Pos2> = if bent { o.line.iter().map(|c| at(c.0, c.1)).collect() } else { vec![at(-0.5, 0.0), at(0.5, 0.0)] };
    let thick = if bent { o.thick as f32 * scale } else { h };
    match o.kind {
        Thing::Stage => block(0.0, 0.0, 1.0, 1.0, floor, Stroke::new(1.5, line.gamma_multiply(0.7))),
        Thing::Riser => {
            block(0.0, 0.0, 1.0, 1.0, body, thin);
            let edge = |v: f64| (4.0 / v / scale as f64).min(0.2);
            block(0.0, 0.0, 1.0 - 2.0 * edge(o.size.0), 1.0 - 2.0 * edge(o.size.1), Color32::TRANSPARENT, Stroke::new(1.0, line.gamma_multiply(0.4)));
        }
        Thing::Truss => {
            let t = thick.clamp(5.0, 60.0);
            let metal = line.gamma_multiply(0.85);
            let pts = along(&way, t.max(9.0) * 0.9);
            let side = |s: f32| pts.iter().map(|(c, d)| *c + vec2(-d.y, d.x) * t / 2.0 * s).collect::<Vec<_>>();
            let (a, b) = (side(1.0), side(-1.0));
            // A light ground makes it one piece, then the struts and the pipes.
            let mut ground = Mesh::default();
            for (i, (l, r)) in a.iter().zip(&b).enumerate() {
                ground.colored_vertex(*l, line.gamma_multiply(0.16));
                ground.colored_vertex(*r, line.gamma_multiply(0.16));
                if i > 0 {
                    let k = i as u32 * 2;
                    ground.add_triangle(k - 2, k - 1, k);
                    ground.add_triangle(k - 1, k, k + 1);
                }
            }
            p.add(ground);
            let zigzag = (0..pts.len()).map(|i| if i % 2 == 0 { a[i] } else { b[i] }).collect();
            p.add(Shape::line(zigzag, Stroke::new((t * 0.09).clamp(1.0, 2.5), metal.gamma_multiply(0.75))));
            for end in [0, pts.len() - 1] {
                p.line_segment([a[end], b[end]], Stroke::new((t * 0.12).clamp(1.5, 4.0), metal));
            }
            for rail in [a, b] {
                p.add(Shape::line(rail, Stroke::new((t * 0.15).clamp(1.8, 5.0), metal)));
            }
        }
        Thing::Curtain => {
            let t = thick.clamp(4.0, 30.0);
            let wave = along(&way, 2.0).iter().enumerate().map(|(i, (c, d))| *c + vec2(-d.y, d.x) * (i as f32 * 0.8).sin() * t / 2.0).collect();
            p.add(Shape::line(wave, Stroke::new(1.8, line)));
        }
        Thing::Line => {
            p.add(Shape::line(way.clone(), Stroke::new(thick.clamp(1.0, 40.0), line)));
        }
        Thing::Screen => block(0.0, 0.0, 1.0, 1.0, Color32::from_rgb(200, 206, 236), Stroke::new(1.0, Color32::WHITE)),
        Thing::Audience => {
            // Rows of heads, every other row between those in front.
            let step = 11.0f32.max(9.0 * scale.min(1.6));
            let (cols, rows) = ((w / step).clamp(1.0, 90.0) as usize, (h / step).clamp(1.0, 30.0) as usize);
            for r in 0..rows {
                for c in 0..cols {
                    let u = (c as f64 + if r % 2 == 0 { 0.3 } else { 0.7 }) / cols as f64 - 0.5;
                    p.circle_filled(at(u, 0.5 - (r as f64 + 0.5) / rows as f64), step * 0.27, line.gamma_multiply(0.45));
                }
            }
        }
        Thing::Person => {
            oval(0.0, -0.05, 1.0, 0.7, body, thin);
            oval(0.0, 0.0, 0.42, 0.42 * o.size.0 / o.size.1, line, Stroke::NONE);
        }
        Thing::Drums => {
            let k = o.size.0 / o.size.1;
            let drum = |u: f64, v: f64, d: f64| oval(u, v, d, d * k, body, thin);
            let cymbal = |u: f64, v: f64, d: f64| oval(u, v, d, d * k, Color32::from_rgb(178, 160, 112), Stroke::new(1.0, Color32::from_rgb(222, 205, 160)));
            // The bass drum points to the audience, the drummer sits behind.
            block(0.0, -0.22, 0.34, 0.5, body, thin);
            drum(-0.3, 0.12, 0.26);
            drum(0.33, 0.1, 0.32);
            drum(-0.13, -0.08, 0.2);
            drum(0.13, -0.08, 0.2);
            cymbal(-0.36, -0.2, 0.28);
            cymbal(0.36, -0.24, 0.28);
            oval(0.0, 0.34, 0.24, 0.24 * k, line, Stroke::NONE);
        }
        Thing::Keyboard => {
            block(0.0, 0.0, 1.0, 1.0, body, thin);
            block(0.0, 0.18, 0.92, 0.5, Color32::from_rgb(222, 224, 240), Stroke::NONE);
            let keys = (w / 4.0).clamp(6.0, 36.0) as usize;
            for i in 1..keys {
                let u = -0.46 + 0.92 * i as f64 / keys as f64;
                p.line_segment([at(u, -0.07), at(u, 0.43)], Stroke::new(1.0, FRAME));
            }
        }
        Thing::Speaker => {
            shape(&[(-0.5, -0.5), (0.5, -0.5), (0.32, 0.5), (-0.32, 0.5)], body, thin);
            p.line_segment([at(-0.46, -0.3), at(0.46, -0.3)], Stroke::new(2.0, line));
        }
        Thing::Desk => {
            block(0.0, 0.0, 1.0, 1.0, body, thin);
            let n = (w / 7.0).clamp(4.0, 24.0) as usize;
            for i in 0..n {
                let u = -0.44 + 0.88 * i as f64 / (n - 1) as f64;
                p.line_segment([at(u, -0.36), at(u, 0.2)], Stroke::new(1.0, line.gamma_multiply(0.6)));
                p.circle_filled(at(u, -0.3 + 0.45 * ((i * 7 % 5) as f64 / 5.0)), 1.6, TEXT);
            }
        }
        Thing::Table | Thing::Box => block(0.0, 0.0, 1.0, 1.0, body, thin),
        Thing::Round => oval(0.0, 0.0, 1.0, 1.0, body, thin),
        Thing::Text => {
            let lines = o.name.lines().count().max(1) as f32;
            let size = (h / lines * 0.8).clamp(6.0, 200.0);
            let words = p.layout_no_wrap(o.name.clone(), FontId::proportional(size), ink);
            let turn = -o.rotation_deg.to_radians() as f32;
            // Text turns around its corner, so find where that has to be.
            let corner = at(0.0, 0.0) + emath::Rot2::from_angle(turn) * (-words.size() / 2.0);
            p.add(epaint::TextShape::new(corner, words, ink).with_angle(turn));
        }
        Thing::Picture => match texture(ui, o) {
            Some(t) => {
                let mut m = Mesh::with_texture(t.id());
                for (c, uv) in [(-0.5, 0.5), (0.5, 0.5), (0.5, -0.5), (-0.5, -0.5)].into_iter().zip([pos2(0.0, 0.0), pos2(1.0, 0.0), pos2(1.0, 1.0), pos2(0.0, 1.0)]) {
                    m.vertices.push(epaint::Vertex { pos: at(c.0, c.1), uv, color: Color32::from_white_alpha(o.color.map_or(170, |c| c[3])) });
                }
                m.indices = vec![0, 1, 2, 0, 2, 3];
                p.add(m);
            }
            None => block(0.0, 0.0, 1.0, 1.0, Color32::TRANSPARENT, Stroke::new(1.0, line.gamma_multiply(0.5))),
        },
    }
    let named = match o.kind {
        Thing::Text | Thing::Line | Thing::Picture => false,
        Thing::Riser | Thing::Box | Thing::Table | Thing::Round => true,
        // The drawing says it already, unless someone gave it a name.
        _ => o.name.trim_end_matches(|c: char| c.is_ascii_digit() || c == ' ') != o.kind.name(),
    };
    if named {
        let text = p.layout_no_wrap(o.name.clone(), FontId::proportional(11.0), DIM);
        let area = Rect::from_points(&o.corners().map(place));
        let empty = matches!(o.kind, Thing::Riser | Thing::Box | Thing::Table | Thing::Round);
        let spot = if o.kind == Thing::Stage {
            area.left_bottom() + vec2(6.0, -4.0 - text.size().y)
        } else if empty && text.size().x + 6.0 < area.width() && text.size().y + 4.0 < area.height() {
            area.center() - text.size() / 2.0
        } else {
            pos2(area.center().x - text.size().x / 2.0, area.bottom() + 2.0)
        };
        p.galley(spot, text, DIM);
    }
}

fn texture(ui: &Ui, o: &StageObject) -> Option<TextureHandle> {
    let bytes = &o.picture.as_ref()?.0;
    let key = Id::unique(("picture", o.id, bytes.len()));
    if let Some(t) = ui.data(|d| d.get_temp::<Option<TextureHandle>>(key)) {
        return t;
    }
    let t = decode(bytes).ok().map(|i| {
        let i = i.to_rgba8();
        let image = ColorImage::from_rgba_unmultiplied([i.width() as usize, i.height() as usize], &i);
        ui.ctx().load_texture("picture", image, TextureOptions::LINEAR)
    });
    ui.data_mut(|d| d.insert_temp(key, t.clone()));
    t
}

/// Reads a picture, made small enough for a plan.
fn decode(bytes: &[u8]) -> Result<image::DynamicImage, String> {
    let bad = t("this picture cannot be read. Use a PNG or JPEG file");
    let mut r = image::ImageReader::new(Cursor::new(bytes)).with_guessed_format().map_err(|_| bad)?;
    let mut limits = image::Limits::default();
    (limits.max_image_width, limits.max_image_height) = (Some(20_000), Some(20_000));
    r.limits(limits);
    let i = r.decode().map_err(|_| bad)?;
    Ok(if i.width().max(i.height()) > SIDE { i.thumbnail(SIDE, SIDE) } else { i })
}

/// A picture file for the show, with its width and height.
pub fn picture(bytes: Vec<u8>) -> Result<(Vec<u8>, f64, f64), String> {
    let i = decode(&bytes)?;
    let (w, h) = (i.width() as f64, i.height() as f64);
    if bytes.len() < 1_000_000 {
        return Ok((bytes, w, h));
    }
    let mut out = Cursor::new(vec![]);
    let r = if i.color().has_alpha() { i.write_to(&mut out, image::ImageFormat::Png) } else { i.to_rgb8().write_to(&mut out, image::ImageFormat::Jpeg) };
    r.map_err(|e| tf!("cannot prepare the picture: {e}"))?;
    Ok((out.into_inner(), w, h))
}
