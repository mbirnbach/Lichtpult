//! The preview: every fixture on the plan with the light it gives.

use crate::{app::{Ask, STEP}, lang::{k, t, tx}, theme::*, things::{self, Hold}};
use eframe::egui::*;
use lichtpult_core::{several::LightGroup, stage::{StageObject, Thing, THINGS}, Engine, Fixture, Function, Prop, Show, Value};
use lichtpult_live::view;
use std::collections::BTreeSet;
use uuid::Uuid;

/// What a light looks like from outside, which decides its symbol.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Kind { Head, HeadLed, Led, Blinder, Strobe, Spot }

fn kind(show: &Show, f: &Fixture) -> Kind {
    let has = |ok: &dyn Fn(&Function) -> bool| view::has(show, f, |x| ok(x));
    let color = has(&|x| matches!(x, Function::Color(_)));
    if has(&|x| *x == Function::Tilt) {
        return if color { Kind::HeadLed } else { Kind::Head };
    }
    let name = show.profiles.get(&f.profile).map(|p| p.name.to_lowercase()).unwrap_or_default();
    match () {
        _ if name.contains("blind") => Kind::Blinder,
        _ if name.contains("strob") => Kind::Strobe,
        _ if color => Kind::Led,
        _ => Kind::Spot,
    }
}

pub struct Lamp {
    pub id: Uuid,
    pub kind: Kind,
    pub name: String,
    /// x right, y up, in plan units.
    pub at: Vec2,
    /// Where each pixel of a strip or matrix is; empty for ordinary lamps.
    pub dots: Vec<Vec2>,
    /// Per beam: light 0..1 and colour.
    pub beams: Vec<(f32, Color32)>,
    /// Direction on the plan and how far the beam leans over, for heads.
    pub aim: Option<(f32, f32)>,
    pub zoom: f32,
    pub gobo: Option<String>,
    pub manual: bool,
    /// Not in use.
    pub off: bool,
}

pub fn lamps(e: &Engine) -> Vec<Lamp> {
    let show = e.show();
    let mut spare = 0.0;
    let low = show.fixtures.iter().filter_map(|f| f.placement.as_ref()).map(|p| p.y as f32).fold(0.0, f32::min);
    show.fixtures.iter().map(|f| {
        // Fixtures nobody placed yet line up below the plan.
        let at = f.placement.as_ref().map_or_else(|| {
            spare += 20.0;
            vec2(spare - 20.0, low - 40.0)
        }, |p| vec2(p.x as f32, p.y as f32));
        let beams = e.resolved().get(&f.id).map(|b| b.as_slice()).unwrap_or_default();
        let num = |p: Prop| beams.first().and_then(|b| b.get(&p)).and_then(Value::num);
        Lamp {
            id: f.id,
            kind: kind(show, f),
            name: f.name.clone(),
            at,
            dots: match &f.placement {
                Some(p) if beams.len() > 1 && (p.line.len() > 1 || f.columns > 0) => (0..beams.len() as u16)
                    .filter_map(|b| show.beam_position(f, b)).map(|(x, y)| vec2(x as f32, y as f32)).collect(),
                _ => vec![],
            },
            beams: beams.iter().map(|b| (
                if e.blackout { 0.0 } else { (view::light(show, f, b) * e.master) as f32 },
                view::color_of(b).map_or(Color32::from_rgb(255, 244, 220), |c| hex(&c)),
            )).collect(),
            aim: aim(show, f, num(Prop::Pan), num(Prop::Tilt)),
            zoom: num(Prop::Zoom).unwrap_or(20.0) as f32,
            gobo: view::WHEELS.iter().filter(|w| w.gobo).map(|w| beams.first().map(|b| w.now(b).what).unwrap_or_default())
                .find(|g| !g.is_empty() && g != "open"),
            manual: e.overrides.contains_key(&f.id) && !f.disabled,
            off: f.disabled,
        }
    }).collect()
}

fn aim(show: &Show, f: &Fixture, pan: Option<f64>, tilt: Option<f64>) -> Option<(f32, f32)> {
    if !view::has(show, f, |x| *x == Function::Tilt) {
        return None;
    }
    let p = f.placement.as_ref()?;
    let pan = if p.pan_inverted { -pan.unwrap_or(0.0) } else { pan.unwrap_or(0.0) };
    Some(((p.home_deg + pan).to_radians() as f32, tilt.unwrap_or(0.0).to_radians().sin() as f32))
}

/// Through a light that is not in use.
fn cross(p: &Painter, r: Rect) {
    let s = Stroke::new(2.0, DIM);
    p.line_segment([r.left_top(), r.right_bottom()], s);
    p.line_segment([r.right_top(), r.left_bottom()], s);
}

/// What the user did on the plan.
#[derive(Default)]
pub struct Done {
    /// Lights, and where they were put.
    pub moved: Vec<(Uuid, f64, f64)>,
    /// A thing that was moved, turned or resized.
    pub changed: Option<StageObject>,
    pub add: Option<(Thing, (f64, f64))>,
    pub copy: bool,
    pub remove: bool,
    /// Chosen in the menu of a light, for the selected ones.
    pub ask: Option<Ask>,
}

/// Draws the plan. Click selects a light with its group, a double click the
/// light alone; Shift or Cmd adds, dragging draws a box.
/// With `arrange`, dragging a light moves the selected ones; the result is
/// where they were put. It can also pick one of the things around the lights.
pub fn show(ui: &mut Ui, lamps: &[Lamp], objects: &[StageObject], groups: &[LightGroup], selected: &mut BTreeSet<Uuid>, picked: &mut Option<Uuid>, drag: &mut Option<Pos2>, arrange: bool) -> Done {
    let mut done = Done::default();
    let (rect, area) = ui.allocate_exact_size(ui.available_size(), Sense::click_and_drag());
    let p = ui.painter_at(rect);
    if lamps.is_empty() && objects.is_empty() {
        return done;
    }
    let mut plan = Rect::NOTHING;
    lamps.iter().flat_map(|l| std::iter::once(&l.at).chain(&l.dots)).for_each(|p| plan.extend_with(p.to_pos2()));
    for o in objects {
        // Of an arch only the part that is there counts, not its whole circle.
        let ends = if o.line.len() > 1 { o.line.iter().map(|c| o.place(*c)).collect() } else { o.corners().to_vec() };
        let half = if o.line.len() > 1 { o.thick as f32 / 2.0 } else { 0.0 };
        ends.iter().for_each(|c| plan = plan.union(Rect::from_center_size(pos2(c.0 as f32, c.1 as f32), Vec2::splat(half * 2.0))));
    }
    if arrange {
        // Space to put things further out.
        plan = plan.expand(30.0);
    }
    let room = rect.shrink2(vec2(64.0, 50.0)).size().max(vec2(10.0, 10.0));
    // One scale for both directions; a single row or lamp must not blow up.
    let scale = (room.x / plan.width().max(60.0)).min(room.y / plan.height().max(60.0)).min(5.0);
    let place = |v: Vec2| rect.center() + vec2(v.x - plan.center().x, plan.center().y - v.y) * scale;
    let back = |p: Pos2| {
        let d = (p - rect.center()) / scale;
        ((plan.center().x + d.x) as f64, (plan.center().y - d.y) as f64)
    };
    // The thing that is being changed, as it is right now.
    let holding = ui.scope_id().with("holding");
    let hold: Option<Hold> = if arrange { ui.data(|d| d.get_temp(holding)) } else { None };
    let mut now = None;
    if let (Some(h), Some(to)) = (hold, ui.input(|i| i.pointer.latest_pos())) {
        now = objects.iter().find(|o| o.id == h.id).filter(|_| (to - h.from).length() >= 4.0).map(|o| h.apply(o, back(h.from), back(to)));
        if !ui.input(|i| i.pointer.any_down()) {
            ui.data_mut(|d| d.remove::<Hold>(holding));
            done.changed = now.clone();
        }
    }
    let objects: Vec<&StageObject> = objects.iter().map(|o| now.as_ref().filter(|n| n.id == o.id).unwrap_or(o)).collect();
    for o in &objects {
        things::draw(ui, &p, o, &|(x, y)| place(vec2(x as f32, y as f32)), scale);
    }
    let held = ui.scope_id().with("held");
    // The light that was grabbed, and from where.
    let grab: Option<(Uuid, Pos2)> = if arrange { ui.data(|d| d.get_temp(held)) } else { None };
    let mut shift = Vec2::ZERO;
    if let (Some((id, from)), Some(to)) = (grab, ui.input(|i| i.pointer.latest_pos())) {
        if let Some(l) = lamps.iter().find(|l| l.id == id) {
            // The grabbed light snaps, the others keep their distance to it.
            let d = (to - from) / scale;
            let step = STEP as f32;
            let snap = |v: f32| (v / step).round() * step;
            shift = vec2(snap(l.at.x + d.x), snap(l.at.y - d.y)) - l.at;
            if d.length() * scale < 4.0 {
                shift = Vec2::ZERO;
            }
        }
        if !ui.input(|i| i.pointer.any_down()) {
            ui.data_mut(|d| d.remove::<(Uuid, Pos2)>(held));
            if shift != Vec2::ZERO {
                done.moved = lamps.iter().filter(|l| selected.contains(&l.id)).map(|l| (l.id, (l.at + shift).x as f64, (l.at + shift).y as f64)).collect();
            }
        }
        ui.ctx().set_cursor_icon(CursorIcon::Grabbing);
    }
    let shifted: Vec<Lamp>;
    let lamps = if shift == Vec2::ZERO { lamps } else {
        shifted = lamps.iter().map(|l| {
            let by = if selected.contains(&l.id) { shift } else { Vec2::ZERO };
            Lamp { at: l.at + by, dots: l.dots.iter().map(|d| *d + by).collect(), name: l.name.clone(), beams: l.beams.clone(), gobo: l.gobo.clone(), ..*l }
        }).collect();
        &shifted
    };
    let near = lamps.iter().enumerate()
        .filter(|(_, l)| l.dots.is_empty())
        .flat_map(|(i, a)| lamps[i + 1..].iter().filter(|b| b.dots.is_empty()).map(move |b| (a.at - b.at).length()))
        .filter(|d| *d > 0.5).fold(f32::MAX, f32::min);
    let size = (8.5 * scale / 2.0).min(near * scale * 0.42).clamp(7.0, 22.0);

    for l in lamps {
        let n = l.beams.len().max(1) as f32;
        let level = l.beams.iter().map(|b| b.0).sum::<f32>() / n;
        if level <= 0.004 {
            continue;
        }
        let mut c = [0.0; 3];
        for (v, x) in &l.beams {
            for (sum, part) in c.iter_mut().zip([x.r(), x.g(), x.b()]) {
                *sum += part as f32 * v / (level * n);
            }
        }
        let c = Color32::from_rgb(c[0] as u8, c[1] as u8, c[2] as u8);
        let at = place(l.at);
        if !l.dots.is_empty() {
            // A strip glows where it is lit, in a few overlapping spots.
            let step = l.dots.len().div_ceil(12);
            for (dots, beams) in l.dots.chunks(step).zip(l.beams.chunks(step)) {
                let share = 1.0 / beams.len() as f32;
                let sum = |f: &dyn Fn(&Color32) -> u8| beams.iter().map(|b| f(&b.1) as f32 * b.0 * share).sum::<f32>() as u8;
                let c = Color32::from_rgb(sum(&|c| c.r()), sum(&|c| c.g()), sum(&|c| c.b()));
                glow(&p, place(dots[dots.len() / 2]), size * 2.2, c, 0.35);
            }
            continue;
        }
        match l.aim {
            Some((dir, lean)) => beam(&p, at, vec2(dir.cos(), -dir.sin()) * lean, l.zoom, size, c, level),
            None => glow(&p, at, size * 4.5, c, level * 0.5),
        }
    }
    let group = |id: Uuid| groups.iter().find(|g| g.lights.contains(&id)).map_or(vec![id], |g| g.lights.clone());
    let mut hit: Option<Vec<Uuid>> = None;
    for l in lamps {
        let at = place(l.at);
        let strip = l.dots.iter().fold(Rect::NOTHING, |r, d| r.union(Rect::from_center_size(place(*d), Vec2::splat(4.0))));
        let body = if l.dots.is_empty() { Rect::from_center_size(at, Vec2::splat(size * 2.0 + 6.0)) } else { strip.expand(4.0) };
        let r = ui.interact(body, ui.scope_id().with(l.id), if arrange { Sense::click_and_drag() } else { Sense::click() });
        r.widget_info(|| WidgetInfo::selected(Role::Button, true, selected.contains(&l.id), &l.name));
        if r.clicked() {
            hit = Some(if r.double_clicked() { vec![l.id] } else { group(l.id) });
        }
        if r.secondary_clicked() && !selected.contains(&l.id) {
            *selected = group(l.id).into_iter().collect();
        }
        r.context_menu(|ui| {
            for (label, a) in [(k("Copy values"), Ask::Copy), (k("Paste values"), Ask::Paste), (k("Clear values set by hand"), Ask::Clear)] {
                if ui.button(t(label)).clicked() {
                    done.ask = Some(a);
                }
            }
            ui.separator();
            for (label, a) in [(k("Select all of this type"), Ask::SameType), ("Group", Ask::Group), (k("Ungroup"), Ask::Ungroup)] {
                if ui.button(if a == Ask::Group { tx("Group", "action") } else { t(label) }).clicked() {
                    done.ask = Some(a);
                }
            }
            if ui.button(if l.off { t("Use again") } else { t("Take out of use") }).on_hover_text(t("For lights that are broken or not there. They keep their presets.")).clicked() {
                done.ask = Some(Ask::InUse(l.id, l.off));
            }
        });
        if arrange && r.drag_started() {
            if !selected.contains(&l.id) {
                *selected = group(l.id).into_iter().collect();
            }
            if let Some(from) = ui.input(|i| i.pointer.press_origin()) {
                ui.data_mut(|d| d.insert_temp(held, (l.id, from)));
            }
        }
        let on = selected.contains(&l.id);
        if !l.dots.is_empty() {
            let gap = l.dots.windows(2).map(|d| (place(d[0]) - place(d[1])).length()).fold(f32::MAX, f32::min);
            let edge = if on { Stroke::new(3.0, MARK) } else { Stroke::new(1.0, Color32::from_white_alpha(150)) };
            p.rect(strip.expand(2.5), 2, Color32::from_rgb(28, 28, 44), edge, StrokeKind::Outside);
            for (d, (v, c)) in l.dots.iter().zip(&l.beams) {
                p.circle_filled(place(*d), (gap * 0.42).clamp(1.2, 5.0), mix(Color32::from_rgb(52, 52, 70), *c, v.sqrt()));
            }
            if l.manual {
                p.circle_filled(strip.right_top(), 4.5, ALERT);
            }
            // Strips stand close together, so names go beside them, upright.
            let (to, align) = if strip.height() > strip.width() {
                (strip.left_center() - vec2(7.0, 0.0), Align2::RIGHT_CENTER)
            } else {
                (strip.center_top() - vec2(0.0, 7.0), Align2::CENTER_BOTTOM)
            };
            name(&p, to, align, l, on);
            if l.off {
                cross(&p, strip.shrink(1.0));
            }
            continue;
        }
        symbol(&p, l, at, size, on);
        if l.manual {
            p.circle_filled(at + vec2(size, size) * 0.75, 4.5, ALERT);
        }
        // Names go above, or outwards when another light is in the way.
        let blocked = lamps.iter().any(|o| {
            let d = place(o.at) - at;
            o.id != l.id && o.dots.is_empty() && d.x.abs() < size * 1.5 && d.y.abs() < size * 2.0 + 22.0
        });
        let (to, align) = match (blocked, at.x < rect.center().x) {
            (false, _) => (vec2(0.0, -size - 11.0), Align2::CENTER_CENTER),
            (true, true) => (vec2(-size - 10.0, 0.0), Align2::RIGHT_CENTER),
            (true, false) => (vec2(size + 10.0, 0.0), Align2::LEFT_CENTER),
        };
        name(&p, at + to, align, l, on);
        if l.off {
            cross(&p, Rect::from_center_size(at, Vec2::splat(size * 1.2)));
        }
    }

    // Handles come last, so that they win over what is below them.
    if let Some(o) = objects.iter().find(|o| arrange && Some(o.id) == *picked) {
        if let Some(h) = things::handles(ui, &p, o, &|(x, y)| place(vec2(x as f32, y as f32))) {
            ui.data_mut(|d| d.insert_temp(holding, h));
        }
    }
    let under = |at: Pos2| objects.iter().rev().find(|o| arrange && o.distance(back(at)) * scale as f64 <= 3.0).map(|o| (o.id, o.kind));
    let pointer = ui.input(|i| i.pointer.interact_pos());
    if arrange {
        let spot = ui.scope_id().with("spot");
        if area.secondary_clicked() {
            if let Some(at) = pointer {
                ui.data_mut(|d| d.insert_temp(spot, back(at)));
                *picked = under(at).map(|o| o.0);
                selected.clear();
            }
        }
        area.context_menu(|ui| {
            if picked.is_some() {
                done.copy = ui.button(t("Duplicate")).clicked();
                done.remove = ui.button(t("Remove")).clicked();
                ui.separator();
            }
            ui.menu_button(t("Add here"), |ui| {
                for (kind, name, _) in THINGS {
                    if ui.button(t(name)).clicked() {
                        done.add = ui.data(|d| d.get_temp(spot)).map(|at| (*kind, at));
                        ui.close();
                    }
                }
            });
        });
    }

    let add = ui.input(|i| i.modifiers.shift || i.modifiers.command);
    if let Some(ids) = hit {
        *picked = None;
        if !add {
            *selected = ids.into_iter().collect();
        } else if ids.iter().all(|i| selected.contains(i)) {
            selected.retain(|i| !ids.contains(i));
        } else {
            selected.extend(ids);
        }
    } else if area.clicked() && !add {
        selected.clear();
        *picked = pointer.and_then(under).map(|o| o.0);
    }
    if area.drag_started() {
        let from = ui.input(|i| i.pointer.press_origin());
        // Large things lie under the lights, so they only move once picked.
        match from.and_then(|f| Some((f, under(f)?))) {
            Some((from, (id, kind))) if *picked == Some(id) || !matches!(kind, Thing::Stage | Thing::Audience | Thing::Picture) => {
                *picked = Some(id);
                selected.clear();
                ui.data_mut(|d| d.insert_temp(holding, Hold { id, part: things::Part::All, from }));
            }
            _ => *drag = from,
        }
    }
    if let (Some(from), Some(to)) = (*drag, ui.input(|i| i.pointer.latest_pos())) {
        let r = Rect::from_two_pos(from, to);
        p.rect(r, 2, Color32::from_white_alpha(20), Stroke::new(1.0, Color32::WHITE), StrokeKind::Inside);
        if area.drag_stopped() {
            if !add {
                selected.clear();
            }
            selected.extend(lamps.iter().filter(|l| r.contains(place(l.at))).flat_map(|l| group(l.id)));
            *picked = None;
            *drag = None;
        }
    }
    done
}

pub fn faded(c: Color32, a: f32) -> Color32 {
    // Zero alpha in the blend equation makes light add up where beams cross.
    let a = a.clamp(0.0, 1.0);
    Color32::from_rgba_premultiplied((c.r() as f32 * a) as u8, (c.g() as f32 * a) as u8, (c.b() as f32 * a) as u8, 0)
}

/// The name of a light; on a bright pill while it is selected.
fn name(p: &Painter, at: Pos2, align: Align2, l: &Lamp, on: bool) {
    let c = if on { INK } else if l.off { DIM } else { TEXT };
    let g = p.layout_no_wrap(l.name.clone(), FontId::proportional(12.0), c);
    let r = align.anchor_size(at, g.size());
    if on {
        p.rect_filled(r.expand2(vec2(6.0, 1.0)), 8, MARK);
    } else {
        // Readable on a truss or in the light of another lamp.
        for d in [vec2(0.0, 1.0), vec2(1.0, 0.0), vec2(-1.0, 0.0), vec2(0.0, -1.0)] {
            p.add(epaint::TextShape::new(r.min + d, g.clone(), c).with_override_text_color(Color32::from_rgba_unmultiplied(30, 30, 60, 150)));
        }
    }
    p.galley(r.min, g, c);
}

const CASE: Color32 = Color32::from_rgb(24, 24, 42);
const GLASS: Color32 = Color32::from_rgb(52, 53, 78);

/// The symbol of a light, with what it shows right now in its lens.
fn symbol(p: &Painter, l: &Lamp, at: Pos2, size: f32, on: bool) {
    let rim = if on { Stroke::new(2.5, MARK) } else { Stroke::new(1.5, Color32::from_rgb(214, 216, 236)) };
    let (v, c) = l.beams.first().copied().unwrap_or((0.0, Color32::BLACK));
    let lit = |v: f32, c: Color32| mix(GLASS, c, v.max(0.0).sqrt());
    let dir = l.aim.map(|(d, _)| vec2(d.cos(), -d.sin()));
    if let Some(d) = dir {
        // The yoke that holds a head on both sides, and where it points.
        let side = vec2(-d.y, d.x);
        for s in [-1.0, 1.0] {
            let m = at + side * s * (size + 2.5);
            p.line_segment([m - d * size * 0.45, m + d * size * 0.45], Stroke::new(3.5, rim.color));
        }
        let tip = at + d * (size + 6.5);
        p.add(Shape::convex_polygon(vec![tip, at + d * (size + 1.5) + side * 4.0, at + d * (size + 1.5) - side * 4.0], rim.color, Stroke::NONE));
    }
    // Lamps with several colour zones show them as slices.
    if l.beams.len() > 1 && l.kind != Kind::Blinder {
        let shown = l.beams.len().min(12);
        p.circle(at, size, CASE, rim);
        let r = size * 0.78;
        for (i, (v, c)) in l.beams.iter().take(shown).enumerate() {
            // A slice of the round lens.
            let end = |i: usize| (i as f32 / shown as f32 * 2.0 - 1.0) * r;
            let (x0, x1) = (end(i) + 0.4, end(i + 1) - 0.4);
            let high = |x: f32| (r * r - x * x).max(0.0).sqrt();
            let edge = |up: f32, back: bool| (0..=4).map(move |k| if back { 4 - k } else { k }).map(move |k| x0 + (x1 - x0) * k as f32 / 4.0).map(move |x| at + vec2(x, up * high(x)));
            p.add(Shape::convex_polygon(edge(-1.0, false).chain(edge(1.0, true)).collect(), lit(*v, *c), Stroke::NONE));
        }
        return;
    }
    match l.kind {
        Kind::Blinder => {
            let r = Rect::from_center_size(at, vec2(size * 2.5, size * 1.36));
            p.rect(r, size * 0.3, CASE, rim, StrokeKind::Middle);
            for (i, x) in [-1.0f32, 1.0].into_iter().enumerate() {
                let (v, c) = l.beams.get(i).copied().unwrap_or((v, c));
                let m = at + vec2(x * size * 0.58, 0.0);
                p.circle_filled(m, size * 0.5, lit(v, c));
                p.circle_filled(m, size * 0.2, mix(lit(v, c), Color32::WHITE, 0.25));
            }
        }
        Kind::Strobe => {
            let r = Rect::from_center_size(at, vec2(size * 2.5, size * 1.2));
            p.rect(r, size * 0.2, CASE, rim, StrokeKind::Middle);
            p.rect_filled(r.shrink2(vec2(size * 0.25, size * 0.36)), size * 0.2, lit(v, c));
        }
        Kind::Led | Kind::HeadLed => {
            p.circle(at, size, CASE, rim);
            // LEDs in rings.
            let c = lit(v, c);
            let (rings, dot) = if size < 11.0 { (1, size * 0.2) } else { (2, size * 0.135) };
            p.circle_filled(at, dot, c);
            for ring in 1..=rings {
                let n = ring * 6;
                let r = size * if rings == 1 { 0.54 } else { 0.35 * ring as f32 };
                (0..n).for_each(|i| {
                    p.circle_filled(at + Vec2::angled(i as f32 / n as f32 * std::f32::consts::TAU) * r, dot, c);
                });
            }
        }
        Kind::Head | Kind::Spot => {
            p.circle(at, size, CASE, rim);
            match l.gobo.as_ref().filter(|_| v > 0.004) {
                Some(g) => crate::gobo::draw(p, at, size * 0.78, g, lit(v, c)),
                None => {
                    p.circle_filled(at, size * 0.7, lit(v, c));
                    if v < 0.01 {
                        // A little shine, so that it reads as glass.
                        p.circle_filled(at - Vec2::splat(size * 0.24), size * 0.14, mix(GLASS, Color32::WHITE, 0.3));
                    }
                }
            }
        }
    }
}

/// `lean` points where the beam goes; its length is 0 (straight at us) to 1.
fn beam(p: &Painter, at: Pos2, lean: Vec2, zoom: f32, size: f32, c: Color32, level: f32) {
    let len = lean.length();
    glow(p, at, size * 3.4, c, level * (0.65 - 0.35 * len));
    if len < 0.05 {
        return;
    }
    let dir = lean / len;
    let side = vec2(-dir.y, dir.x);
    let reach = size * 17.0 * len;
    let start = size * 0.62;
    let half = (zoom.clamp(3.0, 70.0) / 2.0).to_radians().tan() * reach + start;
    let mut m = Mesh::default();
    // Bright in the middle and at the lamp, softly gone at the edges and the end.
    let (rows, cols) = (10u32, 12u32);
    // Wide beams spread the same light over more room.
    let bright = level * (0.42 + 0.3 * (size * 3.0 / (half + size)).min(1.0));
    for row in 0..=rows {
        let d = (row as f32 / rows as f32).powf(1.4);
        let w = start + (half - start) * d;
        for col in 0..=cols {
            let s = col as f32 / cols as f32 * 2.0 - 1.0;
            let a = (1.0 - s * s).powi(2) * (1.0 - d).powf(1.5);
            m.colored_vertex(at + dir * reach * d + side * w * s, faded(c, a * bright));
        }
    }
    for row in 0..rows {
        for col in 0..cols {
            let (i, below) = (row * (cols + 1) + col, (row + 1) * (cols + 1) + col);
            m.add_triangle(i, i + 1, below);
            m.add_triangle(i + 1, below, below + 1);
        }
    }
    p.add(m);
}

fn glow(p: &Painter, at: Pos2, r: f32, c: Color32, level: f32) {
    let mut m = Mesh::default();
    m.colored_vertex(at, faded(c, level));
    let (rings, n) = (5u32, 32u32);
    for ring in 1..=rings {
        let d = ring as f32 / rings as f32;
        for i in 0..n {
            m.colored_vertex(at + Vec2::angled(i as f32 / n as f32 * std::f32::consts::TAU) * r * d, faded(c, level * (1.0 - d * d).powi(2) * (1.0 - 0.4 * d)));
            let (a, b) = (1 + (ring - 1) * n + i, 1 + (ring - 1) * n + (i + 1) % n);
            if ring == 1 {
                m.add_triangle(0, a, b);
            } else {
                m.add_triangle(a - n, b - n, a);
                m.add_triangle(b - n, a, b);
            }
        }
    }
    p.add(m);
}
