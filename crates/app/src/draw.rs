//! Drawing curves and movement paths with the mouse.

use crate::{lang::{k, t}, tf, theme::*};
use eframe::egui::*;
use lichtwerk_core::{feature::{FadePart, Feature, FEATURES}, motion::{Curve, Path, PathKind, FADES}};
use std::collections::BTreeSet;
use uuid::Uuid;

const GRID: Color32 = Color32::from_rgb(60, 62, 100);
/// How close the pointer must be to the line, on screen.
const NEAR: f32 = 9.0;
pub const CURVE_HINT: &str = k("Drag a point to move it, or the line to add one. Double-click a point to remove it, or the line to bend or straighten it.");
pub const PATH_HINT: &str = k("Drag a point to move it, or the line to add one. Double-click a point to remove it.");

/// What the pointer did to one of the points or the line between them.
enum Act {
    Move(usize, Pos2),
    Add(Pos2),
    Remove(usize),
    Turn(Pos2),
}

/// Points to drag, on a line that takes new ones.
fn handles(ui: &mut Ui, area: &Response, label: &str, points: &[Pos2], line: &[Pos2]) -> Option<Act> {
    let grabbed = area.id.with("grabbed");
    let pointer = ui.input(|i| i.pointer.interact_pos());
    let near = |at: Pos2| line.windows(2).any(|w| {
        let (d, a) = (w[1] - w[0], at - w[0]);
        let t = if d.length_sq() > 0.0 { (a.dot(d) / d.length_sq()).clamp(0.0, 1.0) } else { 0.0 };
        (a - d * t).length() <= NEAR
    });
    let mut act = None;
    let mut taken = false;
    for (i, at) in points.iter().enumerate() {
        let r = ui.interact(Rect::from_center_size(*at, Vec2::splat(15.0)), area.id.with(i), Sense::click_and_drag()).on_hover_and_drag_cursor(CursorIcon::Grab);
        r.widget_info(|| WidgetInfo::labeled(Role::Button, true, tf!("{label}, point {}", i + 1)));
        let big = r.hovered() || r.dragged();
        ui.painter().circle(*at, if big { 6.0 } else { 4.5 }, Color32::WHITE, Stroke::new(1.5, FRAME));
        taken |= big;
        if r.double_clicked() {
            act = Some(Act::Remove(i));
        } else if let Some(p) = pointer.filter(|_| r.dragged()) {
            act = Some(Act::Move(i, p));
        }
    }
    if taken {
        return act;
    }
    if area.drag_started() {
        if let Some(from) = ui.input(|i| i.pointer.press_origin()).filter(|p| near(*p)) {
            return Some(Act::Add(from));
        }
    }
    // The new point follows the pointer until it is let go.
    if area.dragged() {
        if let (Some(i), Some(p)) = (ui.data(|d| d.get_temp::<usize>(grabbed)), pointer) {
            return Some(Act::Move(i, p));
        }
    } else {
        ui.data_mut(|d| d.remove::<usize>(grabbed));
    }
    if let Some(p) = pointer.filter(|p| area.hovered() && near(*p)) {
        ui.painter().circle(p, 4.0, Color32::TRANSPARENT, Stroke::new(1.5, Color32::WHITE));
        ui.ctx().set_cursor_icon(CursorIcon::Copy);
        if area.double_clicked() {
            return Some(Act::Turn(p));
        }
    }
    act
}

fn follow(ui: &Ui, area: &Response, point: Option<usize>) {
    if let Some(i) = point {
        ui.data_mut(|d| d.insert_temp(area.id.with("grabbed"), i));
    }
}

fn line_of(c: &Curve, r: Rect, once: bool) -> Vec<Pos2> {
    let at = |x: f64, y: f64| pos2(r.left() + x as f32 * r.width(), r.bottom() - y as f32 * r.height());
    let mut line = vec![];
    for (i, w) in c.points.windows(2).enumerate() {
        let n = if c.curved.get(i) == Some(&true) { 16 } else { 1 };
        line.push(at(w[0].0, w[0].1));
        for k in 1..n {
            let x = w[0].0 + (w[1].0 - w[0].0) * k as f64 / n as f64;
            line.push(at(x, if once { c.once(x) } else { c.at(x) }));
        }
    }
    line.extend(c.points.last().map(|p| at(p.0, p.1)));
    line
}

/// A curve to change. With `fade` it runs once, from 0 to 1.
pub fn curve(ui: &mut Ui, label: &str, c: &mut Curve, size: Vec2, fade: bool) -> bool {
    let (out, area) = ui.allocate_exact_size(size, Sense::click_and_drag());
    let r = out.shrink(9.0);
    let p = ui.painter().clone();
    p.rect_filled(out, 5, FRAME);
    for i in 0..=4 {
        let t = i as f32 / 4.0;
        p.vline(r.left() + t * r.width(), r.y_range(), Stroke::new(1.0, GRID));
        p.hline(r.x_range(), r.top() + t * r.height(), Stroke::new(1.0, GRID));
    }
    let line = line_of(c, r, fade);
    p.with_clip_rect(out).add(Shape::line(line.clone(), Stroke::new(2.0, MARK)));
    let points: Vec<Pos2> = c.points.iter().map(|q| pos2(r.left() + q.0 as f32 * r.width(), r.bottom() - q.1 as f32 * r.height())).collect();
    // Values go in steps of 1/32 across and 5 % up, so that they can be hit again.
    let back = |at: Pos2| {
        let (x, y) = (((at.x - r.left()) / r.width()) as f64, ((r.bottom() - at.y) / r.height()) as f64);
        ((x * 32.0).round() / 32.0, ((y * 20.0).round() / 20.0).clamp(0.0, 1.0))
    };
    let last = c.points.len().saturating_sub(1);
    match handles(ui, &area, label, &points, &line) {
        // A fade always starts at nothing and ends complete.
        Some(Act::Move(i, _)) if fade && (i == 0 || i == last) => return false,
        Some(Act::Move(i, at)) => {
            let (x, y) = back(at);
            let old = c.points[i];
            c.move_point(i, x, y);
            return c.points[i] != old;
        }
        Some(Act::Add(at)) => {
            let (x, y) = back(at);
            follow(ui, &area, c.add_point(x, y));
        }
        Some(Act::Remove(i)) => c.remove_point(i),
        Some(Act::Turn(at)) => {
            let x = ((at.x - r.left()) / r.width()) as f64;
            c.curved.resize(last, false);
            if let Some(i) = (0..last).find(|i| x <= c.points[i + 1].0) {
                c.curved[i] = !c.curved[i];
            }
        }
        None => return false,
    }
    true
}

/// Where the beam goes, with pan across and tilt up.
pub fn path(ui: &mut Ui, w: &mut Path, size: Vec2) -> bool {
    let (out, area) = ui.allocate_exact_size(size, Sense::click_and_drag());
    let p = ui.painter().with_clip_rect(out);
    p.rect_filled(out, 5, FRAME);
    // The view stays as it is during a drag, or the points would run away.
    let kept = area.id.with("view");
    let down = ui.input(|i| i.pointer.any_down());
    let fit = || {
        let r = w.points.iter().fold(Rect::NOTHING, |r, q| r.union(Rect::from_pos(pos2(q.0 as f32, q.1 as f32))));
        let r = if r.is_finite() { r } else { Rect::from_pos(pos2(0.0, 45.0)) };
        let scale = (out.width() / (r.width() * 1.35).max(60.0)).min(out.height() / (r.height() * 1.35).max(60.0));
        (r.center(), scale)
    };
    let (mid, scale) = ui.data(|d| d.get_temp::<(Pos2, f32)>(kept)).filter(|_| down).unwrap_or_else(fit);
    ui.data_mut(|d| d.insert_temp(kept, (mid, scale)));
    let at = |q: (f64, f64)| out.center() + vec2(q.0 as f32 - mid.x, mid.y - q.1 as f32) * scale;
    let step = if scale > 2.0 { 15 } else { 45 };
    for i in -24..=24 {
        let v = (i * step) as f64;
        let c = if i == 0 { LINE } else { GRID };
        p.vline(at((v, 0.0)).x, out.y_range(), Stroke::new(1.0, c));
        p.hline(out.x_range(), at((0.0, v)).y, Stroke::new(1.0, c));
    }
    let n = if w.kind == PathKind::Smooth { 192 } else { 0 };
    let mut line: Vec<Pos2> = (0..=n).filter(|_| n > 0).filter_map(|i| w.at(i as f64 / n as f64)).map(at).collect();
    let corners: Vec<Pos2> = w.points.iter().map(|q| at(*q)).collect();
    if n == 0 {
        line = corners.iter().chain(corners.first()).copied().collect();
    }
    let ink = if w.kind == PathKind::Points { MARK.gamma_multiply(0.35) } else { MARK };
    p.add(Shape::line(line.clone(), Stroke::new(2.0, ink)));
    let back = |s: Pos2| {
        let d = (s - out.center()) / scale;
        (((mid.x + d.x) as f64).round().clamp(-270.0, 270.0), ((mid.y - d.y) as f64).round().clamp(-135.0, 135.0))
    };
    match handles(ui, &area, t("Path"), &corners, &line) {
        Some(Act::Move(i, to)) => {
            let new = back(to);
            let changed = w.points[i] != new;
            w.points[i] = new;
            return changed;
        }
        Some(Act::Add(s)) if w.points.len() < lichtwerk_core::motion::MOST => {
            let i = gap(&corners, &line, s, w.kind);
            w.points.insert(i, back(s));
            follow(ui, &area, Some(i));
        }
        Some(Act::Remove(i)) if w.points.len() > 2 => drop(w.points.remove(i)),
        _ => return false,
    }
    true
}

const LINE: Color32 = Color32::from_rgb(92, 95, 146);

/// Which place in the row a new point on the line takes.
fn gap(corners: &[Pos2], line: &[Pos2], at: Pos2, kind: PathKind) -> usize {
    let n = corners.len();
    if kind != PathKind::Smooth {
        let far = |i: usize| {
            let (a, b) = (corners[i], corners[(i + 1) % n]);
            let d = b - a;
            let t = if d.length_sq() > 0.0 { ((at - a).dot(d) / d.length_sq()).clamp(0.0, 1.0) } else { 0.0 };
            (at - a - d * t).length()
        };
        return (0..n).min_by(|a, b| far(*a).total_cmp(&far(*b))).map_or(n, |i| i + 1);
    }
    let closest = |to: Pos2, from: usize| (from..line.len()).min_by(|a, b| (line[*a] - to).length().total_cmp(&(line[*b] - to).length())).unwrap_or(0);
    // Corners come one after the other along the line, so count those passed.
    let hit = closest(at, 0);
    let mut seen = 0;
    let mut passed = 0;
    for c in corners {
        // The first place after the last corner where the line meets this one.
        let i = (seen..line.len()).find(|i| (line[*i] - *c).length() < 3.0).unwrap_or_else(|| closest(*c, seen));
        if i <= hit {
            passed += 1;
        }
        seen = i;
    }
    passed.clamp(1, n)
}

fn small(ui: &Ui, r: Rect, c: &Curve, ink: Color32) {
    ui.painter().add(Shape::line(line_of(c, r.shrink(5.0), true), Stroke::new(1.6, ink)));
}

/// Curves for some values or lights, and the lights that are selected.
pub struct Own<'a> {
    pub parts: &'a mut Vec<FadePart>,
    pub selected: &'a BTreeSet<Uuid>,
}

fn part_name(p: &FadePart) -> String {
    let mut words: Vec<&str> = FEATURES.iter().filter(|f| p.features.contains(&f.0)).map(|f| t(f.2)).collect();
    if words.len() > 2 {
        words.truncate(2);
        words.push("…");
    }
    let what = if words.is_empty() { t("Everything").into() } else { words.join(", ") };
    match p.lights.len() {
        0 => what,
        1 => tf!("{what} of 1 light"),
        n => tf!("{what} of {n} lights"),
    }
}

/// Which of the curves is shown, and what it is for.
fn choose(ui: &mut Ui, own: &mut Own, at: &mut Option<usize>) -> bool {
    let before = own.parts.clone();
    ui.horizontal_wrapped(|ui| {
        ui.selectable_value(at, None, t("All values"));
        for (i, p) in own.parts.iter().enumerate() {
            ui.push_id(i, |ui| ui.selectable_value(at, Some(i), part_name(p)));
        }
        if ui.button("+").on_hover_text(t("Let some values or lights fade in another way")).clicked() {
            own.parts.push(FadePart { features: vec![Feature::Dimmer], lights: vec![], curve: Curve::straight(&[(0.0, 0.0), (1.0, 1.0)]) });
            *at = Some(own.parts.len() - 1);
        }
    });
    let Some(p) = at.and_then(|i| own.parts.get_mut(i)) else { return *own.parts != before };
    ui.separator();
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(3.0, 3.0);
        for (f, _, name) in FEATURES {
            let on = p.features.contains(&f);
            if ui.selectable_label(on, t(name)).clicked() {
                if on { p.features.retain(|x| *x != f) } else { p.features.push(f) }
            }
        }
    });
    let mut gone = false;
    ui.horizontal(|ui| {
        if ui.selectable_label(p.lights.is_empty(), t("All lights")).clicked() {
            p.lights.clear();
        }
        let some = match p.lights.len() { 0 => t("Only the selected").into(), 1 => t("1 light").into(), n => tf!("{n} lights") };
        if ui.add_enabled_ui(!own.selected.is_empty() || !p.lights.is_empty(), |ui| ui.selectable_label(!p.lights.is_empty(), some)).inner
            .on_hover_text(t("Click to use the lights that are selected now")).on_disabled_hover_text(t("Select lights first")).clicked() && !own.selected.is_empty() {
            p.lights = own.selected.iter().copied().collect();
        }
        gone = ui.button(t("Remove")).clicked();
    });
    if gone {
        own.parts.remove(at.take().unwrap_or(0));
    }
    ui.separator();
    *own.parts != before
}

/// A button with the way something fades; a click opens it.
pub fn fade(ui: &mut Ui, label: &str, c: &mut Option<Curve>, mut own: Option<Own>) -> bool {
    let straight = || Curve::straight(&[(0.0, 0.0), (1.0, 1.0)]);
    let (r, b) = ui.allocate_exact_size(vec2(28.0, 22.0), Sense::click());
    b.widget_info(|| WidgetInfo::labeled(Role::Button, true, label));
    ui.painter().rect_filled(r, 4, if b.hovered() { ACCENT } else { KEY });
    small(ui, r, c.as_ref().unwrap_or(&straight()), TEXT);
    if own.as_ref().is_some_and(|o| !o.parts.is_empty()) {
        ui.painter().circle_filled(r.right_top() + vec2(-4.0, 4.0), 3.0, MARK);
    }
    let b = b.on_hover_text(label);
    let which = b.id.with("which");
    let mut changed = false;
    Popup::menu(&b).close_behavior(PopupCloseBehavior::CloseOnClickOutside).show(|ui| {
        ui.set_width(272.0);
        let mut at: Option<usize> = ui.data(|d| d.get_temp(which)).flatten();
        if let Some(own) = &mut own {
            at = at.filter(|i| *i < own.parts.len());
            changed |= choose(ui, own, &mut at);
            ui.data_mut(|d| d.insert_temp(which, at));
        }
        let mut part = own.and_then(|o| o.parts.get_mut(at?));
        let mut drawn = false;
        let mut now = part.as_ref().map(|p| p.curve.clone()).or(c.clone()).unwrap_or_else(straight);
        ui.horizontal(|ui| {
            for (key, name) in FADES {
                let Some(ready) = Curve::fade(key) else { continue };
                let (r, b) = ui.allocate_exact_size(vec2(31.0, 26.0), Sense::click());
                b.widget_info(|| WidgetInfo::selected(Role::Button, true, now == ready, t(name)));
                ui.painter().rect_filled(r, 4, if now == ready { ACCENT } else { KEY });
                small(ui, r, &ready, TEXT);
                if b.on_hover_text(t(name)).clicked() {
                    (now, drawn) = (ready, true);
                }
            }
        });
        drawn |= curve(ui, t("Fade"), &mut now, vec2(268.0, 130.0), true);
        ui.label(RichText::new(t(CURVE_HINT)).color(DIM));
        if drawn {
            changed = true;
            match &mut part {
                Some(p) => p.curve = now,
                None => *c = Some(now).filter(|n| *n != straight()),
            }
        }
    });
    changed
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn new_points_go_between_their_neighbours() {
        let at = |v: &[(f32, f32)]| v.iter().map(|p| pos2(p.0, p.1)).collect::<Vec<_>>();
        let square = at(&[(0.0, 0.0), (100.0, 0.0), (100.0, 100.0), (0.0, 100.0)]);
        let gaps = |kind| [(50.0, 2.0), (98.0, 50.0), (50.0, 99.0), (1.0, 50.0)].map(|p| {
            let line: Vec<Pos2> = (0..=80).map(|i| i as f32 / 20.0).map(|t| {
                let i = (t as usize).min(3);
                square[i] + (square[(i + 1) % 4] - square[i]) * (t - i as f32)
            }).collect();
            gap(&square, &line, pos2(p.0, p.1), kind)
        });
        assert_eq!(gaps(PathKind::Line), [1, 2, 3, 4]);
        assert_eq!(gaps(PathKind::Smooth), [1, 2, 3, 4]);
    }
}
