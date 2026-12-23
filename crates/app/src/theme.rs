//! Colours and small widgets. Dark, because it is used next to a stage.

use crate::lang::t;
use eframe::egui::{self, *};

/// The stage goes from the first at the top to the second at the bottom.
const STAGE: [Color32; 2] = [Color32::from_rgb(66, 67, 116), Color32::from_rgb(41, 41, 78)];
pub const PANEL: Color32 = Color32::from_rgb(42, 43, 78);
pub const FRAME: Color32 = Color32::from_rgb(30, 31, 58);
pub const KEY: Color32 = Color32::from_rgb(72, 74, 116);
/// Folders of presets.
pub const FOLDER: Color32 = Color32::from_rgb(132, 137, 214);
/// Writing on something bright.
pub const INK: Color32 = Color32::from_rgb(20, 20, 40);
pub const FOCUS: Color32 = Color32::from_rgb(150, 155, 255);
pub const ACCENT: Color32 = Color32::from_rgb(120, 126, 220);
pub const TEXT: Color32 = Color32::from_rgb(236, 237, 248);
pub const DIM: Color32 = Color32::from_rgb(170, 173, 206);
pub const ALERT: Color32 = Color32::from_rgb(255, 170, 70);

const WORDMARK: &str = "wordmark";
pub const MEDIUM: &str = "medium";

/// Text looks at home when it is set in the font of the system: the files
/// for normal and for stronger text. Where there is none, egui brings its own.
fn system_font() -> Option<&'static [FontData; 2]> {
    static FONT: std::sync::OnceLock<Option<[FontData; 2]>> = std::sync::OnceLock::new();
    let read = |p: &str| std::fs::read(p).ok().map(|b| &*b.leak());
    let weight = |d: &'static [u8], w: f32| {
        let mut f = FontData::from_static(d);
        f.tweak.coords = epaint::text::VariationCoords::new([(b"wght", w)]);
        f
    };
    FONT.get_or_init(|| {
        if cfg!(target_os = "macos") {
            let d = read("/System/Library/Fonts/SFNS.ttf")?;
            return Some([weight(d, 420.0), weight(d, 600.0)]);
        }
        let pairs: &[(&str, &str)] = if cfg!(windows) {
            &[(r"C:\Windows\Fonts\segoeui.ttf", r"C:\Windows\Fonts\seguisb.ttf")]
        } else {
            &[
                ("/usr/share/fonts/truetype/noto/NotoSans-Regular.ttf", "/usr/share/fonts/truetype/noto/NotoSans-Bold.ttf"),
                ("/usr/share/fonts/noto/NotoSans-Regular.ttf", "/usr/share/fonts/noto/NotoSans-Bold.ttf"),
                ("/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf", "/usr/share/fonts/truetype/dejavu/DejaVuSans-Bold.ttf"),
            ]
        };
        pairs.iter().find_map(|(a, b)| Some([FontData::from_static(read(a)?), FontData::from_static(read(b)?)]))
    }).as_ref()
}

/// Stronger text, for titles.
pub fn title(text: impl Into<String>) -> RichText {
    RichText::new(text).family(FontFamily::Name(MEDIUM.into()))
}

/// The stage colour behind everything.
pub fn backdrop(p: &Painter, r: Rect) {
    let mut m = Mesh::default();
    for (y, c) in [(r.top(), STAGE[0]), (r.bottom(), STAGE[1])] {
        m.colored_vertex(pos2(r.left(), y), c);
        m.colored_vertex(pos2(r.right(), y), c);
    }
    m.add_triangle(0, 1, 2);
    m.add_triangle(1, 2, 3);
    p.add(m);
}

/// A panel that floats on the stage.
pub fn float(outer: Margin) -> egui::Frame {
    egui::Frame::NONE.fill(PANEL).corner_radius(14).inner_margin(10).outer_margin(outer).stroke(Stroke::new(1.0, mix(PANEL, Color32::WHITE, 0.09)))
        .shadow(Shadow { offset: [0, 3], blur: 14, spread: 0, color: Color32::from_black_alpha(70) })
}

/// The app icon as pixels.
pub fn icon() -> IconData {
    eframe::icon_data::from_png_bytes(include_bytes!("../../../assets/icon.png")).unwrap_or_default()
}

/// Icon and name, centred on a point.
pub fn logo(ui: &Ui, icon: &TextureHandle, center: Pos2) {
    let name = ui.painter().layout_no_wrap("Lichtpult".into(), FontId::new(54.0, FontFamily::Name(WORDMARK.into())), TEXT);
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
    let mut medium = fonts.families.get(&FontFamily::Proportional).cloned().unwrap_or_default();
    if let Some([normal, strong]) = system_font() {
        for (name, data) in [("System", normal), ("System strong", strong)] {
            fonts.font_data.insert(name.into(), std::sync::Arc::new(data.clone()));
        }
        fonts.families.entry(FontFamily::Proportional).or_default().insert(0, "System".into());
        medium.insert(0, "System strong".into());
    }
    fonts.families.insert(FontFamily::Name(MEDIUM.into()), medium);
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
        v.window_stroke = Stroke::new(1.0, mix(PANEL, Color32::WHITE, 0.14));
        v.window_corner_radius = CornerRadius::same(12);
        v.menu_corner_radius = CornerRadius::same(9);
        v.extreme_bg_color = FRAME;
        v.text_edit_bg_color = Some(Color32::from_rgb(54, 56, 94));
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
            w.corner_radius = CornerRadius::same(7);
        }
        // Also the title bar of the front window, which should stay calm.
        v.widgets.open.weak_bg_fill = mix(PANEL, KEY, 0.3);
        // Boxes to tick and sliders stand out a little more than buttons.
        v.widgets.inactive.bg_fill = mix(KEY, Color32::WHITE, 0.12);
        v.handle_shape = style::HandleShape::Circle;
        v.slider_trailing_fill = true;
        s.spacing.slider_rail_height = 5.0;
        s.text_styles.insert(TextStyle::Heading, FontId::new(15.0, FontFamily::Name(MEDIUM.into())));
        s.spacing.window_margin = Margin::same(14);
        s.spacing.item_spacing = vec2(8.0, 6.0);
        s.spacing.interact_size.y = 24.0;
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
        (true, _) => INK,
        (false, Some(c)) => mix(c, Color32::WHITE, 0.6),
        _ => TEXT,
    };
    ui.painter().rect_filled(rect.shrink(0.75), 7, fill);
    label_in(ui, rect.shrink2(vec2(8.0, 0.0)), name, text, Align2::LEFT_CENTER);
}

/// A slider below its name and its value, which can also be typed.
pub fn slide(ui: &mut Ui, name: &str, value: &mut f64, (lo, hi): (f64, f64), unit: &str, digits: usize) -> Response {
    // Rounding for display must not count as a change.
    let shown = format!("{value:.digits$}").parse().unwrap_or(*value).clamp(lo, hi);
    let mut moved = shown;
    let v = &mut moved;
    let r = ui.vertical(|ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        let w = ui.available_width();
        let typed = ui.horizontal(|ui| {
            ui.set_width(w);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let calm = &mut ui.visuals_mut().widgets.inactive;
                (calm.weak_bg_fill, calm.bg_fill) = (Color32::TRANSPARENT, Color32::TRANSPARENT);
                ui.spacing_mut().button_padding = vec2(4.0, 0.0);
                ui.spacing_mut().interact_size = vec2(30.0, 18.0);
                let speed = (hi - lo) / 200.0;
                let r = ui.add(DragValue::new(v).range(lo..=hi).speed(speed).suffix(unit).max_decimals(digits)).on_hover_text(t("Drag, or click to type"));
                ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                    ui.add(Label::new(RichText::new(name).size(12.0).color(DIM)).selectable(false).truncate());
                });
                r
            }).inner
        }).inner;
        ui.spacing_mut().slider_width = w;
        ui.spacing_mut().interact_size.y = 15.0;
        let s = ui.add(Slider::new(v, lo..=hi).max_decimals(digits).show_value(false).trailing_fill(lo >= 0.0));
        s.widget_info(|| WidgetInfo::slider(true, *v, name));
        s | typed
    }).inner;
    if moved != shown {
        *value = moved;
    }
    r
}

/// A cue button.
pub fn key(ui: &mut Ui, rect: Rect, name: &str, colors: &[String], on: bool) -> Response {
    let r = ui.interact(rect, ui.scope_id().with(("key", rect.min.x as i32, rect.min.y as i32)), Sense::click());
    r.widget_info(|| WidgetInfo::selected(Role::Button, true, on, name));
    paint_key(ui, rect, name, colors, on, if on { r.is_pointer_button_down_on() } else { r.hovered() });
    if r.has_focus() {
        ui.painter().rect_stroke(rect.shrink(1.5), 6, Stroke::new(2.0, FOCUS), StrokeKind::Inside);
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
    p.rect_filled(rect, 9, KEY);
    let mut full = rect;
    if vertical { full.min.y = rect.bottom() - rect.height() * *value as f32 } else { full.max.x = rect.left() + rect.width() * *value as f32 }
    p.rect_filled(full, 9, Color32::from_rgb(244, 245, 255));
    // Marks at every quarter, seen on both the light and the dark part.
    if rect.height().max(rect.width()) > 90.0 {
        for i in 1..4 {
            let f = i as f32 / 4.0;
            let mark = Stroke::new(1.0, Color32::from_rgba_unmultiplied(130, 132, 190, 90));
            if vertical {
                p.hline(rect.center().x - 6.0..=rect.center().x + 6.0, rect.top() + rect.height() * f, mark);
            } else {
                p.vline(rect.left() + rect.width() * f, rect.center().y - 5.0..=rect.center().y + 5.0, mark);
            }
        }
    }
    if r.has_focus() {
        p.rect_stroke(rect, 5, Stroke::new(2.0, FOCUS), StrokeKind::Inside);
    }
    let text = if *value >= 0.995 { t("Full").into() } else { format!("{:.0} %", *value * 100.0) };
    let at = if vertical { rect.center_bottom() - vec2(0.0, 12.0) } else { rect.right_center() - vec2(24.0, 0.0) };
    let c = if full.contains(at) { INK } else { TEXT };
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
    r.widget_info(|| WidgetInfo::slider(on, to, t("Crossfade")));
    ui.painter().rect_filled(rect, 5, KEY);
    // Beside the knob, never under it.
    let side = if to < 0.5 { Align2::RIGHT_CENTER } else { Align2::LEFT_CENTER };
    label_in(ui, rect.shrink2(vec2(10.0, 0.0)), if on { t("Crossfade by hand") } else { t("Start to crossfade by hand") }, DIM, side);
    let k = Rect::from_min_size(rect.min + vec2(track * to as f32, 0.0), vec2(knob, rect.height()));
    ui.painter().rect_filled(k, 5, if on { Color32::WHITE } else { DIM });
    if r.has_focus() {
        ui.painter().rect_stroke(rect, 5, Stroke::new(2.0, FOCUS), StrokeKind::Inside);
    }
    let r = r.on_hover_text(t("Drag to the other end to fade to the next cue, then back for the one after. Hold Shift for the cue before."));
    ((to != at).then_some(to), r)
}

pub fn panel(fill: Color32) -> egui::Frame {
    egui::Frame::NONE.fill(fill).corner_radius(10).inner_margin(10)
}
/// What is selected, or found.
pub const MARK: Color32 = Color32::from_rgb(120, 200, 255);

/// A window that has to be answered first.
pub fn modal(id: egui::Id) -> egui::Modal {
    let frame = Frame::new().fill(PANEL).inner_margin(18).corner_radius(14).stroke(Stroke::new(1.0, mix(PANEL, Color32::WHITE, 0.14)))
        .shadow(egui::Shadow { offset: [0, 12], blur: 40, spread: 0, color: Color32::from_black_alpha(140) });
    egui::Modal::new(id).frame(frame)
}
