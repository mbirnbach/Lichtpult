//! Round controls: the colour disc, the wheel of a light with its slots, and
//! the field that aims a head.

use crate::{lang::t, theme::*};
use eframe::egui::{ecolor::Hsva, *};
use std::f32::consts::TAU;

/// All hues around, paler towards the middle. True when a colour was picked.
pub fn disc(ui: &mut Ui, side: f32, color: &mut Hsva) -> bool {
    let (r, k) = ui.allocate_exact_size(Vec2::splat(side), Sense::click_and_drag());
    k.widget_info(|| WidgetInfo::labeled(Role::Group, true, t("Colour disc")));
    let (at, radius) = (r.center(), side / 2.0 - 3.0);
    let before = *color;
    if let Some(to) = k.interact_pointer_pos().filter(|_| k.is_pointer_button_down_on()) {
        let d = (to - at) / radius;
        (color.h, color.s) = ((d.angle() / TAU + 1.0).fract(), d.length().min(1.0));
        if color.v < 0.05 {
            color.v = 1.0;
        }
    }
    let (rings, n) = (10u32, 72u32);
    let mut m = Mesh::default();
    m.colored_vertex(at, Color32::WHITE);
    for ring in 1..=rings {
        let s = ring as f32 / rings as f32;
        for i in 0..n {
            let h = i as f32 / n as f32;
            m.colored_vertex(at + Vec2::angled(h * TAU) * radius * s, Hsva::new(h, s, 1.0, 1.0).into());
            let (a, b) = (1 + (ring - 1) * n + i, 1 + (ring - 1) * n + (i + 1) % n);
            if ring == 1 {
                m.add_triangle(0, a, b);
            } else {
                m.add_triangle(a - n, b - n, a);
                m.add_triangle(b - n, a, b);
            }
        }
    }
    ui.painter().add(m);
    ui.painter().circle_stroke(at, radius, Stroke::new(1.5, FRAME));
    let spot = at + Vec2::angled(color.h * TAU) * radius * color.s;
    ui.painter().circle(spot, 8.0, Hsva { v: 1.0, ..*color }, Stroke::new(3.0, Color32::WHITE));
    ui.painter().circle_stroke(spot, 10.0, Stroke::new(1.0, INK.gamma_multiply(0.6)));
    *color != before
}

/// The colours of a wheel as it is in the light. Two in one slot go by
/// "#ff0000/#0000ff". Gives the one that was clicked.
pub fn slots(ui: &mut Ui, side: f32, all: &[String], now: Option<&str>) -> Option<usize> {
    let (r, whole) = ui.allocate_exact_size(Vec2::splat(side), Sense::click());
    let (at, radius) = (r.center(), side / 2.0 - 4.0);
    let hole = radius * 0.36;
    let n = all.len().max(1) as f32;
    // The first is in the middle at the top.
    let from = |i: f32| (i - 0.5) / n * TAU - TAU / 4.0;
    let over = |p: Pos2| {
        let d = p - at;
        (hole..=radius).contains(&d.length()).then(|| ((d.angle() + TAU / 4.0) / TAU * n + 0.5).rem_euclid(n) as usize)
    };
    let mut hit = whole.interact_pointer_pos().filter(|_| whole.clicked()).and_then(over);
    let hover = whole.hover_pos().and_then(over);
    let p = ui.painter().clone();
    p.circle_filled(at, radius + 3.0, KEY);
    for (i, s) in all.iter().enumerate() {
        let on = now == Some(s);
        let (a, b) = (from(i as f32), from(i as f32 + 1.0));
        let colors: Vec<Color32> = s.split('/').map(hex).collect();
        let grown = if on { 3.0 } else if hover == Some(i) { 1.5 } else { 0.0 };
        let steps = (96.0 / n).ceil().max(4.0) as u32;
        let mut m = Mesh::default();
        for k in 0..steps {
            let c = colors[(k as usize * colors.len() / steps as usize).min(colors.len() - 1)];
            let c = if on || hover == Some(i) { c } else { mix(c, FRAME, 0.08) };
            let base = m.vertices.len() as u32;
            for a in [a + (b - a) * k as f32 / steps as f32, a + (b - a) * (k + 1) as f32 / steps as f32] {
                m.colored_vertex(at + Vec2::angled(a) * hole, c);
                m.colored_vertex(at + Vec2::angled(a) * (radius + grown), c);
            }
            m.add_triangle(base, base + 1, base + 2);
            m.add_triangle(base + 1, base + 2, base + 3);
        }
        p.add(m);
        // A place of its own for the keyboard and screen readers.
        let mid = at + Vec2::angled((a + b) / 2.0) * (hole + radius) / 2.0;
        let k = ui.interact(Rect::from_center_size(mid, Vec2::splat((radius - hole) * 0.4)), whole.id.with(i), Sense::click());
        k.widget_info(|| WidgetInfo::selected(Role::Button, true, on, s));
        if k.clicked() {
            hit = Some(i);
        }
        if on || k.has_focus() {
            p.circle(mid, 6.0, INK.gamma_multiply(0.85), Stroke::new(2.0, Color32::WHITE));
        }
    }
    if n > 1.0 {
        for i in 0..all.len() {
            let d = Vec2::angled(from(i as f32));
            p.line_segment([at + d * hole, at + d * (radius + 3.0)], Stroke::new(2.0, FRAME));
        }
    }
    p.circle(at, hole, FRAME, Stroke::new(2.0, FRAME));
    if let Some(c) = now {
        p.circle_filled(at, hole * 0.62, hex(c.split('/').next().unwrap_or(c)));
    }
    hit
}

/// Where a head points, from -1 to 1 both ways. `others` are the other
/// selected heads. Gives where it was dragged to.
pub fn aim(ui: &mut Ui, pad: Rect, at: Vec2, others: &[Vec2], light: Color32) -> Option<Vec2> {
    let r = ui.interact(pad, ui.scope_id().with("pad"), Sense::click_and_drag());
    r.widget_info(|| WidgetInfo::labeled(Role::Group, true, t("Position")));
    let p = ui.painter().with_clip_rect(pad);
    p.rect_filled(pad, 10, KEY);
    let line = |a: f32| Stroke::new(1.0, Color32::from_white_alpha((a * 255.0) as u8));
    for f in [0.33, 0.66] {
        p.add(epaint::EllipseShape::stroke(pad.center(), pad.size() / 2.0 * f, line(0.08)));
    }
    p.hline(pad.x_range(), pad.center().y, line(0.14));
    p.vline(pad.center().x, pad.y_range(), line(0.14));
    let place = |v: Vec2| pad.shrink(9.0).clamp(pad.center() + v * pad.size() / 2.0);
    for o in others {
        p.circle_filled(place(*o), 4.0, Color32::from_white_alpha(110));
    }
    let spot = place(at);
    p.circle_filled(spot, 15.0, light.gamma_multiply(0.22));
    p.circle(spot, 8.0, Color32::WHITE, Stroke::new(2.0, FRAME));
    let to = r.interact_pointer_pos().filter(|_| r.is_pointer_button_down_on())?;
    Some((pad.clamp(to) - pad.center()) / pad.size() * 2.0)
}
