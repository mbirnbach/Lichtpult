//! The window for describing a light type, or changing and copying one.

use super::{patch::{capital, title}, *};
use crate::{lang::{self, say, t, tx}, tf};
use lichtpult_core::extra::HOLD;
use lichtpult_core::own::{gradual, label, meanings, Own, Part, Slot, KEPT, PARTS};

pub struct Describe {
    own: Own,
    /// The type that is corrected; else it becomes a new one.
    change: Option<Uuid>,
    problem: Option<String>,
}

fn hex_of(c: Color32) -> String {
    format!("#{:02x}{:02x}{:02x}", c.r(), c.g(), c.b())
}

/// One section of values: from, to and what they do. True to remove it.
fn section(ui: &mut Ui, kind: &str, at: &str, s: &mut Slot) -> bool {
    let named = |r: Response, what: &str| {
        let what = format!("{at}: {what}");
        r.widget_info(move || WidgetInfo::labeled(Role::TextInput, true, &what));
    };
    let mut gone = false;
    ui.horizontal(|ui| {
        ui.add_space(32.0);
        named(ui.add(DragValue::new(&mut s.from)), t("from"));
        ui.label(t("to"));
        named(ui.add(DragValue::new(&mut s.to)), t("to"));
        let wheel = kind.starts_with("color_wheel");
        let gobos = matches!(kind, "gobo" | "gobo2");
        // What goes by a name or colour of its own, as one choice among the rest.
        let fixed = meanings(kind).iter().find(|m| m.0 == s.what);
        let two = s.what.contains('/');
        let shakes = s.what.starts_with("shake:");
        let own: &[(&str, bool, &str)] = if wheel {
            &[(lang::k("Colour"), !two, "#ff0000"), (lang::k("Two colours"), two, "#ff0000/#0000ff")]
        } else if gobos {
            &[(lang::k("Gobo"), !shakes, "Gobo"), (lang::k("Gobo, shaking"), shakes, "shake:Gobo")]
        } else if kind == "prism" {
            &[(lang::k("Prism"), true, "Prism")]
        } else if kind == "own" {
            &[(lang::k("Choice"), true, "Program 1")]
        } else if kind == "command" {
            &[(lang::k("Another command"), true, "Reset")]
        } else {
            &[]
        };
        let shown = fixed.map(|m| m.1).or(own.iter().find(|o| o.1).map(|o| o.0)).unwrap_or(lang::k("Choose"));
        let r = ComboBox::from_id_salt("what").width(150.0).selected_text(t(shown)).show_ui(ui, |ui| {
            for (l, on, first) in own {
                if ui.selectable_label(fixed.is_none() && *on, t(l)).clicked() && (fixed.is_some() || !*on) {
                    // A gobo keeps its name when it starts to shake.
                    let name = if fixed.is_none() && gobos { s.what.trim_start_matches("shake:") } else { "" };
                    s.what = match name {
                        "" => first.to_string(),
                        n if first.starts_with("shake:") => format!("shake:{n}"),
                        n => n.into(),
                    };
                }
            }
            for (k, l) in meanings(kind) {
                ui.selectable_value(&mut s.what, k.to_string(), t(l));
            }
        });
        named(r.response, t("what"));
        if fixed.is_none() && wheel {
            let mut colors: Vec<Color32> = s.what.split('/').map(hex).collect();
            let mut changed = false;
            for c in &mut colors {
                changed |= ui.color_edit_button_srgba(c).changed();
            }
            if changed {
                s.what = colors.iter().map(|c| hex_of(*c)).collect::<Vec<_>>().join("/");
            }
        } else if fixed.is_none() && !own.is_empty() {
            let mut name = s.what.trim_start_matches("shake:").to_string();
            let hint = if gobos { t("Words such as stars, beams or dots choose the picture") } else if kind == "own" { t("Name, such as Rainbow") } else if kind == "command" { t("Name, such as Reset") } else { t("Name, such as 3 sides") };
            let r = ui.add(TextEdit::singleline(&mut name).desired_width(120.0)).on_hover_text(hint);
            if r.changed() {
                s.what = if shakes { format!("shake:{name}") } else { name.clone() };
            }
            named(r, t("name"));
            if gobos {
                let (r, _) = ui.allocate_exact_size(Vec2::splat(20.0), Sense::hover());
                crate::gobo::draw(ui.painter(), r.center(), 10.0, &name, Color32::WHITE);
            }
        }
        if kind == "own" && fixed.is_none() {
            let mut more = s.span.is_some();
            if ui.checkbox(&mut more, t("More or less")).on_hover_text(t("These values go from less to more, such as from slow to fast")).changed() {
                s.span = more.then_some((0.0, 1.0));
                s.falls &= more;
            }
        }
        if kind == "own" && (fixed.is_some() || s.span.is_some()) {
            ui.checkbox(&mut s.falls, tx("Backwards", "values")).on_hover_text(t("From more to less, such as from fast to slow"));
        }
        if kind == "command" {
            let mut secs = s.span.map_or(HOLD, |p| p.0);
            let r = ui.add(DragValue::new(&mut secs).range(0.1..=30.0).max_decimals(1).suffix(" s")).on_hover_text(t("How long to send it. The manual says how long the light needs."));
            if r.changed() {
                s.span = Some((secs, secs));
            }
            named(r, t("seconds"));
        }
        if gradual(&s.what) {
            let text = match s.what.as_str() { "vector" => t("Slow to fast"), "angle" => tx("Backwards", "values"), _ => t("Fast to slow") };
            ui.checkbox(&mut s.falls, text);
        }
        gone = crate::icons::cross(ui).clicked();
    });
    gone
}

impl App {
    pub fn describe_new(&mut self) {
        self.patch.own = Some(Describe { own: Own::default(), change: None, problem: None });
    }

    /// Opens a light type to correct it, or as the start of another one.
    pub fn describe(&mut self, p: &Profile, mode: usize, change: bool) {
        match Own::read(p, mode) {
            Ok(mut own) => {
                if !change {
                    own.name = tf!("{} copy", title(p));
                }
                self.patch.own = Some(Describe { own, change: change.then_some(p.id), problem: None });
            }
            Err(e) => self.tell(capital(&say(&e)), true),
        }
    }

    pub fn own_window(&mut self, ctx: &Context) {
        let Some(mut d) = self.patch.own.take() else { return };
        let (mut cancel, mut done) = (false, None);
        let r = crate::theme::modal(Id::unique("own")).show(ctx, |ui| {
            ui.set_width(620.0);
            let own = &mut d.own;
            ui.label(crate::theme::title(if d.change.is_some() { t("Change a light type") } else { t("Describe a light") }));
            ui.label(RichText::new(t("List its channels in the order of its manual, for the mode it is set to.")).color(DIM));
            let name = ui.add(TextEdit::singleline(&mut own.name).hint_text(t("Name, such as Stage Par 64")).desired_width(f32::INFINITY));
            name.widget_info(|| WidgetInfo::labeled(Role::TextInput, true, t("Light type name")));
            if own.name.is_empty() && ui.memory(|m| m.focused().is_none()) {
                name.request_focus();
            }
            ui.horizontal(|ui| {
                let several = own.heads > 1;
                if ui.radio(!own.per_pixel && !several, t("One lamp")).clicked() {
                    (own.per_pixel, own.heads) = (false, 1);
                }
                if ui.radio(several, t("Several heads or LEDs")).clicked() && !several {
                    (own.per_pixel, own.heads) = (false, 4);
                    // Colours are what differs most often.
                    let color = |p: &Part| matches!(p.kind.as_str(), "red" | "green" | "blue" | "white" | "amber" | "uv" | "warm_white" | "cool_white" | "lime");
                    if !own.parts.iter().any(|p| p.each) {
                        own.parts.iter_mut().for_each(|p| p.each = color(p));
                    }
                }
                if ui.radio(own.per_pixel, t("LED strip")).on_hover_text(t("Every LED has these channels. You say how many LEDs when you add it.")).clicked() {
                    (own.per_pixel, own.heads) = (true, 1);
                }
            });
            if own.heads > 1 {
                ui.horizontal(|ui| {
                    let r = ui.add(DragValue::new(&mut own.heads).range(2..=512));
                    r.widget_info(|| WidgetInfo::labeled(Role::SpinButton, true, t("Heads")));
                    ui.label(t("heads,"));
                    let mut wide = if own.columns == 0 { own.heads } else { own.columns };
                    let r = ui.add(DragValue::new(&mut wide).range(1..=own.heads));
                    r.widget_info(|| WidgetInfo::labeled(Role::SpinButton, true, t("Side by side")));
                    if r.changed() {
                        own.columns = if wide < own.heads { wide } else { 0 };
                    }
                    ui.label(t("side by side"));
                    if own.columns > 1 && own.columns < own.heads {
                        ui.checkbox(&mut own.snake, t("Every second row runs backwards"));
                    }
                });
                ui.label(RichText::new(t("Say whose each channel is. Those of every head come once per head, one head after the other.")).color(DIM));
            }
            let (mut gone, mut swap) = (None, None);
            let offsets = own.offsets();
            let (heads, last) = (own.heads, own.parts.len().saturating_sub(1));
            ScrollArea::vertical().max_height(330.0).auto_shrink([false, true]).show(ui, |ui| {
                for (i, part) in own.parts.iter_mut().enumerate() {
                    let (at, step) = offsets.get(i).copied().unwrap_or_default();
                    let number = format!("{}", at + 1);
                    ui.push_id(i, |ui| {
                        ui.horizontal(|ui| {
                            let r = ui.add_sized([24.0, 20.0], Label::new(RichText::new(&number).color(DIM)));
                            if step > 0 {
                                r.on_hover_text(tf!("Then {}, {} and so on, for the next heads", at + step + 1, at + 2 * step + 1));
                            }
                            let r = ComboBox::from_id_salt("part").width(170.0).selected_text(t(label(&part.kind))).show_ui(ui, |ui| {
                                for (k, l) in PARTS {
                                    if ui.selectable_label(part.kind == *k, t(l)).clicked() && part.kind != *k {
                                        *part = Part { each: part.each, only: std::mem::take(&mut part.only), ..Part::new(k) };
                                    }
                                }
                            });
                            r.response.widget_info(|| WidgetInfo::labeled(Role::ComboBox, true, tf!("Channel {number}")));
                            if part.kind == "own" {
                                let r = ui.add(TextEdit::singleline(&mut part.name).hint_text(t("Its name")).desired_width(130.0));
                                r.widget_info(|| WidgetInfo::labeled(Role::TextInput, true, tf!("Channel {number} name")));
                            }
                            if matches!(part.kind.as_str(), "fixed" | "own" | "command") {
                                ui.label(if part.kind == "fixed" { t("stays at") } else { t("else at") });
                                let r = ui.add(DragValue::new(&mut part.value));
                                r.widget_info(|| WidgetInfo::labeled(Role::SpinButton, true, tf!("Channel {number} stays at")));
                            }
                            if part.kind == KEPT {
                                ui.label(RichText::new(t("has no words here and works as before")).color(DIM));
                            }
                            if let ("zoom", [s]) = (part.kind.as_str(), &mut part.slots[..]) {
                                let mut span = s.span.unwrap_or((10.0, 60.0));
                                let a = ui.add(DragValue::new(&mut span.0).range(0.0..=180.0).max_decimals(1).suffix("°")).changed();
                                ui.label(t("to"));
                                if ui.add(DragValue::new(&mut span.1).range(0.0..=180.0).max_decimals(1).suffix("°")).changed() || a {
                                    s.span = Some(span);
                                }
                            }
                            if heads > 1 {
                                let shown = match &part.only[..] {
                                    _ if part.each => t("Every head").to_string(),
                                    [] => t("Whole light").into(),
                                    [n] => tf!("Only head {}", n + 1),
                                    many => tf!("Heads {}", many.iter().map(|n| (n + 1).to_string()).collect::<Vec<_>>().join(", ")),
                                };
                                let r = ComboBox::from_id_salt("whose").width(120.0).truncate().selected_text(shown).show_ui(ui, |ui| {
                                    if ui.selectable_label(!part.each && part.only.is_empty(), t("Whole light")).clicked() {
                                        (part.each, part.only) = (false, vec![]);
                                    }
                                    if ui.selectable_label(part.each, t("Every head")).clicked() {
                                        (part.each, part.only) = (true, vec![]);
                                    }
                                    for n in 0..heads {
                                        if ui.selectable_label(!part.each && part.only == [n], tf!("Only head {}", n + 1)).clicked() {
                                            (part.each, part.only) = (false, vec![n]);
                                        }
                                    }
                                });
                                r.response.widget_info(|| WidgetInfo::labeled(Role::ComboBox, true, tf!("Whose is channel {number}")));
                            }
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if crate::icons::cross(ui).clicked() {
                                    gone = Some(i);
                                }
                                if ui.add_enabled(i < last, egui::Button::new("↓").small()).on_hover_text(t("One place down")).clicked() {
                                    swap = Some(i);
                                }
                                if ui.add_enabled(i > 0, egui::Button::new("↑").small()).on_hover_text(t("One place up")).clicked() {
                                    swap = Some(i - 1);
                                }
                            });
                        });
                        if !meanings(&part.kind).is_empty() {
                            let mut out = None;
                            for (n, s) in part.slots.iter_mut().enumerate() {
                                if ui.push_id(n, |ui| section(ui, &part.kind, &tf!("Channel {number}, line {}", n + 1), s)).inner {
                                    out = Some(n);
                                }
                            }
                            if let Some(n) = out {
                                part.slots.remove(n);
                            }
                            ui.horizontal(|ui| {
                                ui.add_space(32.0);
                                let full = part.slots.last().is_some_and(|s| s.to == 255);
                                let r = ui.add_enabled(!full, egui::Button::new(t("Add values")).small());
                                r.widget_info(|| WidgetInfo::labeled(Role::Button, true, tf!("Add values to channel {number}")));
                                if r.on_disabled_hover_text(t("The last line goes up to 255 already")).clicked() {
                                    part.add_slot();
                                }
                            });
                        }
                    });
                }
            });
            if let Some(i) = gone {
                own.parts.remove(i);
            } else if let Some(i) = swap {
                own.parts.swap(i, i + 1);
            }
            ui.horizontal(|ui| {
                if ui.button(t("Add channel")).clicked() {
                    // The next colour is the likeliest guess.
                    let next = ["red", "green", "blue", "white"].iter().find(|k| !own.parts.iter().any(|p| p.kind == **k)).unwrap_or(&"fixed");
                    let each = own.heads > 1 && own.parts.last().is_some_and(|p| p.each);
                    own.parts.push(Part { each, ..Part::new(next) });
                }
                let n = own.footprint();
                let text = match (own.per_pixel, n) {
                    (true, 1) => t("1 channel per LED").to_string(),
                    (true, _) => tf!("{n} channels per LED"),
                    (false, 1) => t("1 channel in all").to_string(),
                    (false, _) => tf!("{n} channels in all"),
                };
                ui.label(RichText::new(text).color(DIM));
            });
            let has = |k: &str| own.parts.iter().any(|p| p.kind == k);
            for (k, label, v) in [("pan", lang::k("Pan range"), &mut own.pan), ("tilt", lang::k("Tilt range"), &mut own.tilt)] {
                if has(k) {
                    ui.horizontal(|ui| {
                        ui.add(DragValue::new(v).range(1.0..=1080.0).suffix("°"));
                        ui.label(t(label));
                    });
                }
            }
            if let Some(e) = &d.problem {
                ui.label(RichText::new(capital(&say(e))).color(ALERT));
            }
            ui.horizontal(|ui| {
                if ui.button(if d.change.is_some() { t("Save changes") } else { t("Use this light") }).clicked() {
                    match own.build() {
                        Ok(p) => done = Some(p),
                        Err(e) => d.problem = Some(e),
                    }
                }
                cancel = ui.button(t("Cancel")).clicked();
            });
        });
        match (done, d.change) {
            (Some(p), Some(id)) => {
                if let Err(e) = self.correct(Profile { id, ..p }) {
                    d.problem = Some(e);
                    self.patch.own = Some(d);
                }
            }
            (Some(p), None) => {
                if let Err(e) = self.live.library().add(vec![p.clone()]) {
                    self.message = Some((capital(&say(&e)), true, Instant::now()));
                }
                self.choose_type(&p);
            }
            _ if !cancel && !r.should_close() => self.patch.own = Some(d),
            _ => {}
        }
    }

    fn correct(&mut self, p: Profile) -> Result<(), String> {
        self.flush();
        let mut text = t("Light type changed").to_string();
        if self.show.profiles.contains_key(&p.id) {
            let done = self.live.edit("Change light type", |s| s.correct_type(p.clone()))?;
            if let Some(n) = done.note() {
                // Two sentences of their own, so each is said by itself.
                let n = match n.find(" Your presets use ") {
                    Some(i) => format!("{} {}", say(&n[..i]), say(&n[i + 1..])),
                    None => say(&n),
                };
                text = format!("{text}. {n}");
            }
        }
        self.live.library().replace(p)?;
        self.refresh();
        self.tell(text, false);
        Ok(())
    }
}
