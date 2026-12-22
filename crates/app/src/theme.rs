//! Colours and small widgets. Dark, because it is used next to a stage.

use eframe::egui::{self, *};

pub const BAR: Color32 = Color32::from_rgb(45, 44, 50);
pub const STAGE: Color32 = Color32::from_rgb(66, 68, 112);
pub const PANEL: Color32 = Color32::from_rgb(49, 51, 88);
pub const FRAME: Color32 = Color32::from_rgb(37, 39, 69);
pub const KEY: Color32 = Color32::from_rgb(80, 83, 122);
pub const ACCENT: Color32 = Color32::from_rgb(120, 126, 220);
pub const TEXT: Color32 = Color32::from_rgb(236, 237, 248);
pub const DIM: Color32 = Color32::from_rgb(170, 173, 206);
pub const ALERT: Color32 = Color32::from_rgb(255, 170, 70);

const WORDMARK: &str = "wordmark";

/// The app icon as pixels.
pub fn icon() -> IconData {
    eframe::icon_data::from_png_bytes(include_bytes!("../../../assets/icon.png")).unwrap_or_default()
}

/// Icon and name, centred on a point.
pub fn logo(ui: &Ui, icon: &TextureHandle, center: Pos2) {
    let name = ui.painter().layout_no_wrap("Lichtwerk".into(), FontId::new(54.0, FontFamily::Name(WORDMARK.into())), TEXT);
    let (side, gap) = (72.0, 18.0);
    let left = center.x - (side + gap + name.size().x) / 2.0;
    let at = Rect::from_min_size(pos2(left, center.y - side / 2.0), Vec2::splat(side));
    ui.painter().image(icon.id(), at, Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0)), Color32::WHITE);
    ui.painter().galley(pos2(at.right() + gap, center.y - name.size().y / 2.0), name, TEXT);
}

pub fn install(ctx: &Context) {
    ctx.set_theme(Theme::Dark);
    // The text font has no arrows, which are common in preset names.
    let mut fonts = FontDefinitions::default();
    if let Some(f) = fonts.families.get_mut(&FontFamily::Proportional) {
        f.push("Hack".into());
    }
    // Only for the name of the app; it falls back like other text.
    let mut wordmark = vec!["Manrope Bold".to_string()];
    wordmark.extend(fonts.families.get(&FontFamily::Proportional).cloned().unwrap_or_default());
    fonts.font_data.insert("Manrope Bold".into(), std::sync::Arc::new(FontData::from_static(include_bytes!("../../../assets/Manrope-Bold.ttf"))));
    fonts.families.insert(FontFamily::Name(WORDMARK.into()), wordmark);
    ctx.set_fonts(fonts);
    ctx.all_styles_mut(|s| {
        let v = &mut s.visuals;
        v.override_text_color = Some(TEXT);
        v.panel_fill = PANEL;
        v.window_fill = PANEL;
        v.window_stroke = Stroke::new(1.0, KEY);
        v.extreme_bg_color = FRAME;
        v.selection.bg_fill = ACCENT;
        v.widgets.noninteractive.bg_stroke = Stroke::new(1.0, KEY);
        for (w, c) in [
            (&mut v.widgets.inactive, KEY),
            (&mut v.widgets.hovered, KEY.gamma_multiply(1.25)),
            (&mut v.widgets.active, Color32::from_rgb(120, 126, 220)),
            (&mut v.widgets.open, KEY),
        ] {
            w.bg_fill = c;
            w.weak_bg_fill = c;
            w.corner_radius = CornerRadius::same(5);
        }
        s.spacing.item_spacing = vec2(8.0, 6.0);
        s.spacing.button_padding = vec2(10.0, 4.0);
        s.spacing.slider_width = 170.0;
    });
}

pub fn hex(s: &str) -> Color32 {
    Color32::from_hex(s).unwrap_or(Color32::WHITE)
}

pub fn mix(a: Color32, b: Color32, t: f32) -> Color32 {
    a.lerp_to_gamma(b, t)
}

/// Fades light colours towards white so they stay readable as text.
fn tint(colors: &[String]) -> Option<Color32> {
    match colors {
        [one] => Some(hex(one)).filter(|c| c.r().max(c.g()).max(c.b()) - c.r().min(c.g()).min(c.b()) > 40),
        _ => None,
    }
}

/// How a cue button looks: white when on, tinted when the cue has one colour.
pub fn paint_key(ui: &Ui, rect: Rect, name: &str, colors: &[String], on: bool, bright: bool) {
    let c = tint(colors);
    let mut fill = match (on, c) {
        (true, Some(c)) => mix(c, Color32::WHITE, 0.55),
        (true, None) => Color32::WHITE,
        (false, Some(c)) => mix(KEY, c, 0.22),
        (false, None) => KEY,
    };
    if bright {
        fill = mix(fill, Color32::WHITE, if on { 0.25 } else { 0.08 });
    }
    let text = match (on, c) {
        (true, _) => Color32::from_rgb(20, 20, 40),
        (false, Some(c)) => mix(c, Color32::WHITE, 0.6),
        _ => TEXT,
    };
    ui.painter().rect_filled(rect.shrink(0.75), 4, fill);
    label_in(ui, rect.shrink2(vec2(8.0, 0.0)), name, text, Align2::LEFT_CENTER);
}

/// A cue button.
pub fn key(ui: &mut Ui, rect: Rect, name: &str, colors: &[String], on: bool) -> Response {
    let r = ui.interact(rect, ui.scope_id().with(("key", rect.min.x as i32, rect.min.y as i32)), Sense::click());
    r.widget_info(|| WidgetInfo::selected(Role::Button, true, on, name));
    paint_key(ui, rect, name, colors, on, if on { r.is_pointer_button_down_on() } else { r.hovered() });
    if r.has_focus() {
        ui.painter().rect_stroke(rect.shrink(1.5), 4, Stroke::new(2.0, Color32::from_rgb(150, 155, 255)), StrokeKind::Inside);
    }
    r
}

/// One line of text, cut off with an ellipsis if it does not fit.
pub fn label_in(ui: &Ui, rect: Rect, text: &str, color: Color32, align: Align2) {
    let mut job = text::LayoutJob::simple_singleline(text.into(), FontId::proportional(13.0), color);
    job.wrap = text::TextWrapping::truncate_at_width(rect.width().max(0.0));
    let g = ui.painter().layout_job(job);
    let at = align.align_size_within_rect(g.size(), rect).min;
    ui.painter().galley(at, g, color);
}

/// A fader that fills from the bottom (or left). Click or drag anywhere;
/// arrow keys work when focused. Returns true when moved.
pub fn fader(ui: &mut Ui, rect: Rect, name: &str, value: &mut f64, vertical: bool) -> bool {
    fader_at(ui, rect, name, value, vertical).0
}

/// Also returns the response, for a context menu.
pub fn fader_at(ui: &mut Ui, rect: Rect, name: &str, value: &mut f64, vertical: bool) -> (bool, Response) {
    let r = ui.interact(rect, ui.scope_id().with(("fader", rect.min.x as i32, rect.min.y as i32)), Sense::click_and_drag());
    let before = *value;
    if let Some(p) = r.interact_pointer_pos().filter(|_| r.is_pointer_button_down_on() && ui.input(|i| i.pointer.primary_down())) {
        *value = if vertical { (rect.bottom() - p.y) / rect.height() } else { (p.x - rect.left()) / rect.width() } as f64;
    }
    if r.has_focus() {
        ui.memory_mut(|m| m.set_focus_lock_filter(r.id, EventFilter { vertical_arrows: true, horizontal_arrows: true, ..Default::default() }));
        let step = |k| ui.input(|i| i.num_presses(k)) as f64 * 0.05;
        *value += step(Key::ArrowUp) + step(Key::ArrowRight) - step(Key::ArrowDown) - step(Key::ArrowLeft);
    }
    *value = value.clamp(0.0, 1.0);
    r.widget_info(|| WidgetInfo::slider(true, *value, name));
    let p = ui.painter().with_clip_rect(rect);
    p.rect_filled(rect, 5, KEY);
    let mut full = rect;
    if vertical { full.min.y = rect.bottom() - rect.height() * *value as f32 } else { full.max.x = rect.left() + rect.width() * *value as f32 }
    p.rect_filled(full, 5, Color32::WHITE);
    if r.has_focus() {
        p.rect_stroke(rect, 5, Stroke::new(2.0, Color32::from_rgb(150, 155, 255)), StrokeKind::Inside);
    }
    let text = if *value >= 0.995 { "Full".into() } else { format!("{:.0} %", *value * 100.0) };
    let at = if vertical { rect.center_bottom() - vec2(0.0, 12.0) } else { rect.right_center() - vec2(24.0, 0.0) };
    let c = if full.contains(at) { Color32::from_rgb(20, 20, 40) } else { TEXT };
    p.text(at, Align2::CENTER_CENTER, text, FontId::proportional(12.0), c);
    (*value != before, r)
}

/// The slider for fading to the next cue by hand. It moves with the pointer
/// and never jumps to it, as a jump would show in the lights. At an end it
/// waits until it is taken up again.
pub fn crossfader(ui: &mut Ui, rect: Rect, at: f64, on: bool) -> (Option<f64>, Response) {
    let r = ui.interact(rect, ui.scope_id().with("crossfade"), Sense::click_and_drag());
    let knob = 40.0;
    let track = rect.width() - knob;
    let done = r.id.with("done");
    if r.drag_started() {
        ui.data_mut(|d| d.remove::<bool>(done));
    }
    let mut to = at;
    if r.dragged_by(PointerButton::Primary) && !ui.data(|d| d.get_temp(done).unwrap_or(false)) {
        to += (r.drag_delta().x / track) as f64;
    }
    if r.has_focus() {
        ui.memory_mut(|m| m.set_focus_lock_filter(r.id, EventFilter { horizontal_arrows: true, ..Default::default() }));
        let step = |k| ui.input(|i| i.num_presses(k)) as f64 * 0.05;
        to += step(Key::ArrowRight) - step(Key::ArrowLeft);
    }
    to = to.clamp(0.0, 1.0);
    if r.dragged() && to != at && (to == 0.0 || to == 1.0) {
        ui.data_mut(|d| d.insert_temp(done, true));
    }
    r.widget_info(|| WidgetInfo::slider(on, to, "Crossfade"));
    ui.painter().rect_filled(rect, 5, KEY);
    // Beside the knob, never under it.
    let side = if to < 0.5 { Align2::RIGHT_CENTER } else { Align2::LEFT_CENTER };
    label_in(ui, rect.shrink2(vec2(10.0, 0.0)), if on { "Crossfade by hand" } else { "Start to crossfade by hand" }, DIM, side);
    let k = Rect::from_min_size(rect.min + vec2(track * to as f32, 0.0), vec2(knob, rect.height()));
    ui.painter().rect_filled(k, 5, if on { Color32::WHITE } else { DIM });
    if r.has_focus() {
        ui.painter().rect_stroke(rect, 5, Stroke::new(2.0, Color32::from_rgb(150, 155, 255)), StrokeKind::Inside);
    }
    let r = r.on_hover_text("Drag to the other end to fade to the next cue, then back for the one after. Hold Shift for the cue before.");
    ((to != at).then_some(to), r)
}

pub fn panel(fill: Color32) -> egui::Frame {
    egui::Frame::NONE.fill(fill).corner_radius(8).inner_margin(8)
}
/// What is selected, or found.
pub const MARK: Color32 = Color32::from_rgb(120, 200, 255);
