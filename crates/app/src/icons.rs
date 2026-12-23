//! Our own icons, drawn with a few lines so that they are sharp at any size.

use crate::{lang::t, theme::*};
use eframe::egui::*;
use std::f32::consts::TAU;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Icon { Bulb, Snow, Eye, Undo, Keep, List, Plug, Lock, Unlock, Folder, Steps, Effect, Note, Chat, Back, Next, Pause, Play, Stop }

/// A small cross that takes something away. Call `widget_info` on it to say what.
pub fn cross(ui: &mut Ui) -> Response {
    let (r, k) = ui.allocate_exact_size(vec2(24.0, 24.0), Sense::click());
    k.widget_info(|| WidgetInfo::labeled(Role::Button, true, t("Remove")));
    let on = k.hovered() || k.has_focus();
    if on {
        ui.painter().circle_filled(r.center(), 10.0, KEY);
    }
    let (c, d) = (r.center(), 3.8);
    let pen = Stroke::new(1.6, if on { TEXT } else { DIM });
    ui.painter().line_segment([c - vec2(d, d), c + vec2(d, d)], pen);
    ui.painter().line_segment([c - vec2(d, -d), c + vec2(d, -d)], pen);
    k.on_hover_text(t("Remove"))
}

/// Draws an icon into a square around `at`; `s` is its side.
pub fn paint(p: &Painter, icon: Icon, at: Pos2, s: f32, c: Color32) {
    // Icons are thought of as 16 units wide, with 0, 0 in the middle.
    let k = s / 16.0;
    let t = |x: f32, y: f32| at + vec2(x, y) * k;
    let pen = Stroke::new((1.5 * k).max(1.0), c);
    let line = |points: &[(f32, f32)]| {
        p.add(Shape::line(points.iter().map(|q| t(q.0, q.1)).collect(), pen));
    };
    let closed = |points: &[(f32, f32)]| {
        p.add(Shape::closed_line(points.iter().map(|q| t(q.0, q.1)).collect(), pen));
    };
    let solid = |points: &[(f32, f32)]| {
        p.add(Shape::convex_polygon(points.iter().map(|q| t(q.0, q.1)).collect(), c, Stroke::NONE));
    };
    let arc = |x: f32, y: f32, r: f32, from: f32, to: f32| {
        let n = 24;
        p.add(Shape::line((0..=n).map(|i| t(x, y) + Vec2::angled(from + (to - from) * i as f32 / n as f32) * r * k).collect(), pen));
    };
    match icon {
        Icon::Bulb => {
            arc(0.0, -1.8, 4.6, TAU * 0.34, TAU * 1.16);
            line(&[(-2.4, 2.2), (-2.0, 4.0), (2.0, 4.0), (2.4, 2.2)]);
            line(&[(-1.4, 6.4), (1.4, 6.4)]);
            line(&[(-6.6, -6.6), (6.6, 6.6)]);
        }
        Icon::Snow => for i in 0..3 {
            let d = Vec2::angled(i as f32 * TAU / 6.0 + TAU / 4.0);
            p.line_segment([at - d * 7.0 * k, at + d * 7.0 * k], pen);
            for side in [-1.0, 1.0] {
                let (from, d) = (at + d * side * 4.0 * k, d * side);
                for turn in [-1.0, 1.0] {
                    p.line_segment([from, from + emath::Rot2::from_angle(turn * 0.8) * d * 2.8 * k], pen);
                }
            }
        },
        Icon::Eye => {
            let lid = |s: f32| (0..=16).map(|i| i as f32 / 16.0).map(|f| t(-7.0 + 14.0 * f, s * 4.6 * (f * TAU / 2.0).sin())).collect::<Vec<_>>();
            p.add(Shape::line(lid(-1.0), pen));
            p.add(Shape::line(lid(1.0), pen));
            p.circle_filled(at, 2.3 * k, c);
        }
        Icon::Undo => {
            arc(0.0, 0.6, 5.4, -TAU * 0.40, TAU * 0.36);
            solid(&[(-7.6, -2.9), (-2.2, -3.4), (-5.2, 1.0)]);
        }
        Icon::Keep => {
            line(&[(-6.5, 1.5), (-6.5, 6.2), (6.5, 6.2), (6.5, 1.5)]);
            line(&[(0.0, -6.8), (0.0, 1.8)]);
            line(&[(-3.2, -1.2), (0.0, 2.0), (3.2, -1.2)]);
        }
        Icon::List => for y in [-4.8, 0.0, 4.8] {
            p.circle_filled(t(-5.6, y), 1.5 * k, c);
            line(&[(-2.2, y), (7.0, y)]);
        },
        Icon::Plug => {
            line(&[(-2.6, -7.0), (-2.6, -3.0)]);
            line(&[(2.6, -7.0), (2.6, -3.0)]);
            line(&[(-5.4, -2.8), (5.4, -2.8)]);
            line(&[(-4.4, -2.8), (-4.4, 0.2), (-3.0, 2.6), (0.0, 3.6), (3.0, 2.6), (4.4, 0.2), (4.4, -2.8)]);
            line(&[(0.0, 3.6), (0.0, 7.2)]);
        }
        Icon::Lock | Icon::Unlock => {
            closed(&[(-5.0, -0.6), (5.0, -0.6), (5.0, 6.6), (-5.0, 6.6)]);
            p.circle_filled(t(0.0, 3.0), 1.4 * k, c);
            let x = if icon == Icon::Lock { 0.0 } else { 6.0 };
            arc(x, -3.6, 3.0, -TAU / 2.0, 0.0);
            line(&[(x - 3.0, -3.6), (x - 3.0, -0.6)]);
            if icon == Icon::Lock {
                line(&[(3.0, -3.6), (3.0, -0.6)]);
            }
        }
        Icon::Folder => {
            solid(&[(-7.0, -5.2), (-2.0, -5.2), (-0.4, -3.4), (-7.0, -3.4)]);
            p.rect_filled(Rect::from_two_pos(t(-7.0, -4.0), t(7.0, 5.6)), 1.6 * k, c);
        }
        Icon::Steps => for (i, x) in [-5.4f32, 0.0, 5.4].into_iter().enumerate() {
            let top = 3.0 - i as f32 * 4.2;
            p.rect_filled(Rect::from_two_pos(t(x - 1.9, top), t(x + 1.9, 6.0)), 0.8 * k, c);
        },
        Icon::Effect => {
            // A sparkle with a small one beside it.
            let star = |x: f32, y: f32, r: f32| {
                let q = r * 0.22;
                solid(&[(x, y - r), (x + q, y), (x, y + r), (x - q, y)]);
                solid(&[(x - r, y), (x, y - q), (x + r, y), (x, y + q)]);
            };
            star(-1.6, 1.2, 6.0);
            star(5.2, -5.0, 2.8);
        }
        Icon::Note => {
            closed(&[(-5.4, -6.8), (5.4, -6.8), (5.4, 6.8), (-5.4, 6.8)]);
            for y in [-3.4, 0.0, 3.4] {
                line(&[(-2.6, y), (2.6, y)]);
            }
        }
        Icon::Chat => {
            closed(&[(-6.8, -5.8), (6.8, -5.8), (6.8, 3.4), (-0.8, 3.4), (-4.2, 6.8), (-4.2, 3.4), (-6.8, 3.4)]);
            for x in [-3.2, 0.0, 3.2] {
                p.circle_filled(t(x, -1.2), 1.0 * k, c);
            }
        }
        Icon::Play => solid(&[(-4.0, -6.2), (6.2, 0.0), (-4.0, 6.2)]),
        Icon::Stop => {
            p.rect_filled(Rect::from_center_size(at, Vec2::splat(10.0 * k)), 1.2 * k, c);
        }
        Icon::Pause => for x in [-3.2, 3.2] {
            p.rect_filled(Rect::from_center_size(t(x, 0.0), vec2(3.4, 11.0) * k), 1.0 * k, c);
        },
        Icon::Back | Icon::Next => {
            let s = if icon == Icon::Next { 1.0 } else { -1.0 };
            solid(&[(-5.0 * s, -5.6), (4.0 * s, 0.0), (-5.0 * s, 5.6)]);
            p.line_segment([t(5.4 * s, -5.4), t(5.4 * s, 5.4)], Stroke::new(2.2 * k, c));
        }
    }
}

/// A button with an icon. Without `words` the name is only a hint, for
/// pointers and screen readers. `lit` is its colour while it is on;
/// one that only does something once has `None` for `on`.
pub fn button(ui: &mut Ui, icon: Icon, name: &str, words: bool, on: impl Into<Option<bool>>, lit: Color32, enabled: bool) -> Response {
    let h = 30.0;
    let toggle: Option<bool> = on.into();
    let on = toggle == Some(true);
    ui.add_enabled_ui(enabled, |ui| {
        let text = words.then(|| ui.painter().layout_no_wrap(name.into(), FontId::proportional(13.0), Color32::PLACEHOLDER));
        let w = text.as_ref().map_or(36.0, |t| t.size().x + 40.0);
        let (r, k) = ui.allocate_exact_size(vec2(w, h), Sense::click());
        k.widget_info(|| if toggle.is_some() { WidgetInfo::selected(Role::Button, enabled, on, name) } else { WidgetInfo::labeled(Role::Button, enabled, name) });
        if ui.is_rect_visible(r) {
            let fill = if on { lit } else if k.is_pointer_button_down_on() { KEY } else if k.hovered() { mix(FRAME, KEY, 0.7) } else { Color32::TRANSPARENT };
            let c = if on { INK } else if !enabled { DIM.gamma_multiply(0.45) } else { TEXT };
            ui.painter().rect_filled(r, 8, fill);
            if k.has_focus() {
                ui.painter().rect_stroke(r, 8, Stroke::new(2.0, FOCUS), StrokeKind::Inside);
            }
            paint(ui.painter(), icon, pos2(if text.is_some() { r.left() + 18.0 } else { r.center().x }, r.center().y), 16.0, c);
            if let Some(t) = text {
                ui.painter().galley(pos2(r.left() + 31.0, r.center().y - t.size().y / 2.0), t, c);
            }
        }
        k
    }).inner
}

/// A button of a size of its own, with icon and name in its middle.
pub fn large(ui: &mut Ui, icon: Icon, name: &str, size: Vec2) -> Response {
    let (r, k) = ui.allocate_exact_size(size, Sense::click());
    k.widget_info(|| WidgetInfo::labeled(Role::Button, true, name));
    let fill = if k.is_pointer_button_down_on() { ACCENT } else if k.hovered() { mix(KEY, Color32::WHITE, 0.12) } else { KEY };
    ui.painter().rect_filled(r, 9, fill);
    if k.has_focus() {
        ui.painter().rect_stroke(r, 9, Stroke::new(2.0, FOCUS), StrokeKind::Inside);
    }
    let text = ui.painter().layout_no_wrap(name.into(), FontId::proportional(13.0), TEXT);
    let left = r.center().x - (text.size().x + 20.0) / 2.0;
    paint(ui.painter(), icon, pos2(left + 7.0, r.center().y), 12.0, TEXT);
    ui.painter().galley(pos2(left + 20.0, r.center().y - text.size().y / 2.0), text, TEXT);
    k
}

/// Buttons that belong together stand in one dark pill.
pub fn pill<R>(ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> R {
    let ground = ui.painter().add(Shape::Noop);
    let r = ui.scope(|ui| {
        ui.spacing_mut().item_spacing.x = 2.0;
        ui.add_space(2.0);
        let r = add(ui);
        ui.add_space(2.0);
        r
    });
    ui.painter().set(ground, epaint::RectShape::filled(Rect::from_center_size(r.response.rect.center(), vec2(r.response.rect.width(), 34.0)), 10, FRAME));
    r.inner
}

/// A large button with a small picture of what an effect does.
pub fn effect(ui: &mut Ui, key: &str, name: &str, enabled: bool) -> Response {
    {
        // Without a frame of its own around it, so that it can go to the next row.
        let (r, k) = ui.allocate_exact_size(vec2(156.0, 38.0), if enabled { Sense::click() } else { Sense::hover() });
        k.widget_info(|| WidgetInfo::labeled(Role::Button, enabled, name));
        let c = if enabled { TEXT } else { DIM.gamma_multiply(0.5) };
        let fill = if !enabled { mix(PANEL, KEY, 0.35) } else if k.is_pointer_button_down_on() { ACCENT } else if k.hovered() { mix(KEY, Color32::WHITE, 0.12) } else { KEY };
        ui.painter().rect_filled(r, 9, fill);
        if k.has_focus() {
            ui.painter().rect_stroke(r, 9, Stroke::new(2.0, FOCUS), StrokeKind::Inside);
        }
        let area = Rect::from_min_size(r.min + vec2(4.0, 4.0), vec2(42.0, 30.0));
        ui.painter().rect_filled(area, 6, FRAME);
        picture(&ui.painter().with_clip_rect(area), key, area.shrink2(vec2(5.0, 6.0)), if enabled { 1.0 } else { 0.35 });
        label_in(ui, r.with_min_x(area.right() + 8.0), name, c, Align2::LEFT_CENTER);
        k
    }
}

fn picture(p: &Painter, key: &str, r: Rect, strong: f32) {
    let light = Color32::from_rgb(255, 226, 150).gamma_multiply(strong);
    let line = Color32::from_rgb(150, 206, 255).gamma_multiply(strong);
    let pen = Stroke::new(1.8, line);
    let hue = |h: f32| Color32::from(ecolor::Hsva::new(h, 0.85, 1.0, 1.0)).gamma_multiply(strong);
    let curve = |f: &dyn Fn(f32) -> (f32, f32)| {
        // From 0 to 1 both ways, up is up.
        p.add(Shape::line((0..=40).map(|i| f(i as f32 / 40.0)).map(|(x, y)| pos2(r.left() + x * r.width(), r.bottom() - y * r.height())).collect(), pen));
    };
    // Five lamps in a row, each with its brightness and colour.
    let lamps = |f: &dyn Fn(usize) -> (f32, Color32)| for i in 0..5 {
        let (v, c) = f(i);
        let at = pos2(r.left() + r.width() * (i as f32 + 0.5) / 5.0, r.center().y);
        p.circle_filled(at, 3.2, mix(KEY, c, v));
    };
    match key {
        "wave" => curve(&|x| (x, 0.5 - 0.42 * (x * TAU * 1.5).cos())),
        "breathe" => curve(&|x| (x, (x * TAU / 2.0).sin().powi(2))),
        "beat_flash" => curve(&|x| (x, (1.0 - (x * 2.999).fract()).powi(3))),
        "running" => lamps(&|i| ([0.0, 0.25, 0.55, 1.0, 0.0][i], light)),
        "back_and_forth" => {
            lamps(&|i| ([0.0, 0.3, 1.0, 0.3, 0.0][i], light));
            for s in [-1.0, 1.0] {
                let tip = pos2(r.center().x + s * r.width() * 0.5, r.bottom());
                p.add(Shape::convex_polygon(vec![tip, tip + vec2(-s * 5.0, -2.5), tip + vec2(-s * 5.0, 2.5)], line, Stroke::NONE));
                p.line_segment([pos2(r.center().x, r.bottom()), tip], Stroke::new(1.2, line));
            }
        }
        "twinkle" => for (x, y, s) in [(0.12, 0.7, 3.0), (0.36, 0.2, 4.5), (0.62, 0.75, 5.0), (0.88, 0.3, 3.5)] {
            let at = r.min + vec2(x, y) * r.size();
            for d in [vec2(1.0, 0.0), vec2(0.0, 1.0)] {
                p.line_segment([at - d * s, at + d * s], Stroke::new(1.5, light));
            }
        },
        "own_curve" | "own_path" => {
            let points = if key == "own_curve" { [(0.0, 0.1), (0.3, 0.9), (0.65, 0.35), (1.0, 0.8)] } else { [(0.05, 0.2), (0.3, 0.95), (0.6, 0.1), (0.95, 0.75)] };
            let at = points.map(|(x, y)| pos2(r.left() + x * r.width(), r.bottom() - y * r.height()));
            p.add(Shape::line(at.to_vec(), pen));
            for a in at {
                p.circle_filled(a, 2.4, Color32::WHITE.gamma_multiply(strong));
            }
        }
        "rainbow" => lamps(&|i| (1.0, hue(i as f32 / 5.5))),
        "color_fade" => for i in 0..34 {
            let x = r.left() + r.width() * i as f32 / 34.0;
            p.rect_filled(Rect::from_min_size(pos2(x, r.top() + 3.0), vec2(r.width() / 34.0 + 0.5, r.height() - 6.0)), 0, mix(hue(0.58), hue(0.93), i as f32 / 33.0));
        },
        "color_chase" => lamps(&|i| (1.0, hue([0.0, 0.0, 0.6, 0.6, 0.13][i]))),
        "drops" => for (i, (x, y)) in [(0.1, 0.55), (0.37, 0.95), (0.64, 0.35), (0.9, 0.75)].into_iter().enumerate() {
            let at = r.min + vec2(x, y) * r.size();
            for k in 0..5 {
                p.circle_filled(at - vec2(0.0, k as f32 * 3.0), 1.9, hue(0.5 + i as f32 * 0.07).gamma_multiply(1.0 - k as f32 * 0.2));
            }
        },
        "fire" => for (x, h, c) in [(-0.24, 0.7, 0.03), (0.24, 0.62, 0.03), (0.0, 1.0, 0.07), (0.0, 0.55, 0.14)] {
            let (foot, w) = (pos2(r.center().x + x * r.width(), r.bottom()), r.width() * 0.17);
            let top = foot - vec2(0.0, h * (r.height() + 3.0));
            p.add(Shape::convex_polygon(vec![foot + vec2(-w * 0.6, 0.0), foot + vec2(-w, -5.0), top, foot + vec2(w, -5.0), foot + vec2(w * 0.6, 0.0)], hue(c), Stroke::NONE));
        },
        "circle" => drop(p.circle_stroke(r.center(), r.height() * 0.5, pen)),
        "eight" => curve(&|x| (0.5 + 0.46 * (x * TAU).sin(), 0.5 + 0.44 * (x * TAU * 2.0).sin())),
        "sweep" => for i in 0..5 {
            let a = (i as f32 - 2.0) * 0.36 + TAU / 4.0;
            let from = pos2(r.center().x, r.top() - 1.0);
            p.line_segment([from, from + Vec2::angled(a) * (r.height() + 1.0)], Stroke::new(1.6, line.gamma_multiply(if i == 3 { 1.0 } else { 0.4 })));
        },
        "nod" => {
            let x = r.center().x;
            p.line_segment([pos2(x, r.top() + 2.0), pos2(x, r.bottom() - 2.0)], pen);
            for (y, s) in [(r.top(), -1.0), (r.bottom(), 1.0)] {
                p.add(Shape::convex_polygon(vec![pos2(x, y + s), pos2(x - 4.0, y - s * 5.0), pos2(x + 4.0, y - s * 5.0)], line, Stroke::NONE));
            }
        }
        // One of the user's own.
        _ => paint(p, Icon::Effect, r.center(), 16.0, light),
    }
}
