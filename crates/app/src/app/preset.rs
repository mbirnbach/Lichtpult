//! The tab for making presets: choosing an effect, changing effects, and
//! putting presets into a sequence.

use super::*;
use lichtpult_core::{effect::{By, Kind, Start, READY}, motion::{Curve, Path, PathKind, CURVES, PATHS}, pattern::{ColorModel, Pattern}};
use crate::draw;

/// What the tab shows.
#[derive(Clone, Copy, PartialEq)]
enum Open {
    /// Pick an effect for a new preset, or for one more in this preset.
    Choose(Option<Uuid>),
    Preset(Uuid),
}

#[derive(Default)]
pub struct Studio {
    open: Option<Open>,
    /// As in the show, and with the changes that are not in it yet.
    base: Option<Preset>,
    draft: Option<Preset>,
    effect: usize,
    step: Option<usize>,
}

/// A step being dragged to another place.
struct Dragged(usize);

const ORDERS: [(By, &str); 7] = [
    (By::LeftToRight, k("Left to right")), (By::RightToLeft, k("Right to left")), (By::FrontToBack, k("Front to back")), (By::BackToFront, k("Back to front")),
    (By::Name, k("By name")), (By::Random, k("Random")), (By::Shuffle, k("New random order each time")),
];
const STARTS: [(Start, &str); 3] = [(Start::End, k("From one end")), (Start::Centre, k("From the centre outwards")), (Start::Ends, k("From the ends to the centre"))];

/// A number with its label behind it.
fn number(ui: &mut Ui, label: &str, v: &mut f64, range: std::ops::RangeInclusive<f64>, speed: f64, unit: &str) -> bool {
    ui.horizontal(|ui| {
        let r = ui.add(DragValue::new(v).range(range).clamp_existing_to_range(false).speed(speed).max_decimals(2).suffix(unit));
        let changed = r.changed();
        r.labelled_by(ui.label(label).id);
        changed
    }).inner
}

fn slide(ui: &mut Ui, label: &str, v: &mut f64, range: std::ops::RangeInclusive<f64>, percent: bool) -> bool {
    let k = if percent { 100.0 } else { 1.0 };
    let mut x = *v * k;
    let (before, ends) = (x, (range.start() * k, range.end() * k));
    crate::theme::slide(ui, label, &mut x, ends, if percent { " %" } else { "" }, if percent { 0 } else { 1 });
    if x != before {
        *v = x / k;
    }
    x != before
}

fn title(ui: &mut Ui, text: &str) {
    ui.label(crate::theme::title(text));
}

/// Columns side by side, as high as the tab.
fn column(ui: &mut Ui, id: &str, w: f32, add: impl FnOnce(&mut Ui)) {
    let h = (ui.available_height() - 6.0).max(120.0);
    panel(FRAME).show(ui, |ui| {
        ui.set_width(w);
        ui.set_height(h - 20.0);
        ScrollArea::vertical().id_salt(id).auto_shrink(false).show(ui, |ui| ui.vertical(add));
    });
}

impl App {
    /// The name on the tab while something is open.
    pub fn studio_title(&self) -> Option<String> {
        match self.studio.open? {
            Open::Choose(_) => Some(t("New effect").into()),
            Open::Preset(id) => Some(self.show.presets.get(&id)?.name.clone()),
        }
    }

    pub fn edit_preset(&mut self, id: Uuid) {
        self.flush();
        self.studio = Studio { open: Some(Open::Preset(id)), ..Studio::default() };
        self.tab = Tab::Preset;
    }

    pub fn choose_effect(&mut self, add_to: Option<Uuid>) {
        self.flush();
        self.studio = Studio { open: Some(Open::Choose(add_to)), ..Studio::default() };
        self.tab = Tab::Preset;
    }

    pub fn close_studio(&mut self) {
        self.flush_preset();
        self.studio = Studio::default();
        if self.tab == Tab::Preset {
            self.tab = Tab::Live;
        }
    }

    pub fn new_sequence(&mut self, steps: Vec<Uuid>) {
        self.flush();
        let near = steps.first().copied();
        let r = self.live.edit("New sequence", |s| s.add_preset(t("New sequence"), PresetBody::Sequence(Sequence::new(steps)), near));
        if let Some(id) = self.edited(r, "") {
            self.edit_preset(id);
        }
    }

    pub fn copy_preset(&mut self, id: Uuid) {
        self.flush();
        let r = self.live.edit("Duplicate preset", |s| s.duplicate_preset(id));
        if let Some(id) = self.edited(r, "") {
            self.edit_preset(id);
        }
    }

    pub fn delete_preset(&mut self, id: Uuid) {
        self.flush();
        let (cues, sequences) = self.show.preset_users(id);
        let done = if cues + sequences == 0 { t("Preset deleted").to_string() } else { tf!("Preset deleted, also from {}", used(cues, sequences)) };
        let r = self.live.edit("Delete preset", |s| s.remove_preset(id));
        self.edited(r, &done);
    }

    /// Writes finished changes into the show.
    pub fn flush_preset(&mut self) {
        let Some(Open::Preset(id)) = self.studio.open else { return };
        let (Some(base), Some(draft)) = (&self.studio.base, &self.studio.draft) else { return };
        if base == draft || self.show.presets.get(&id) != Some(base) {
            return;
        }
        let new = draft.clone();
        let r = self.live.edit("Change preset", |s| s.set_preset(id, new));
        // A refused change goes back to what it was.
        self.studio.base = None;
        self.edited(r, "");
    }

    /// The effect goes on at once, so its lights show what it does.
    fn add_effect(&mut self, name: &str, to: Option<Uuid>, make: impl Fn(&Show, &BTreeSet<Uuid>) -> Result<Effect, String>) {
        let lights = if self.selected.is_empty() { self.show.fixtures.iter().map(|f| f.id).collect() } else { self.selected.clone() };
        let dark = self.live.read(|e| !lights.iter().any(|l| {
            e.resolved().get(l).is_some_and(|b| b.iter().any(|b| b.get(&Prop::Dimmer).and_then(Value::num).unwrap_or(0.0) > 0.0))
        }));
        let r = self.live.edit("Add effect", |s| {
            let mut e = make(s, &lights)?;
            if let Some(id) = to {
                let mut p = s.presets.get(&id).ok_or(t("there is no such preset"))?.clone();
                let before = p.effect_lights();
                let PresetBody::Look { effects, .. } = &mut p.body else { return Err(t("a sequence takes presets, not effects").into()) };
                effects.push(e);
                s.tend(&mut p, &before);
                s.set_preset(id, p)?;
                return Ok(id);
            }
            // Around where the lights point now, if they were aimed.
            if let (Some([.., w, h]), Some(at)) = (e.area(), self.live_position(&lights)) {
                e.set_area([at.0, at.1, w, h]);
            }
            let mut p = Preset { name: name.into(), body: PresetBody::Look { look: Look::new(), effects: vec![e] } };
            s.tend(&mut p, &BTreeSet::new());
            if dark && !p.lit() {
                s.set_lit(&mut p, true);
            }
            s.add_preset(name, p.body, None)
        });
        if let Some(id) = self.edited(r, "") {
            let on = self.live.read(|e| e.active_presets().contains(&id));
            if !on {
                self.run(Command::TogglePreset { preset: id });
            }
            self.edit_preset(id);
            let last = |p: &Preset| match &p.body { PresetBody::Look { effects, .. } => effects.len().saturating_sub(1), _ => 0 };
            self.studio.effect = self.show.presets.get(&id).map_or(0, last);
        }
    }

    /// Pan and tilt set by hand on the first of these lights.
    fn live_position(&self, lights: &BTreeSet<Uuid>) -> Option<(f64, f64)> {
        self.aimed.filter(|a| lights.contains(&a.0)).map(|a| (a.1, a.2))
    }

    pub fn preset_tab(&mut self, ui: &mut Ui) {
        match self.studio.open {
            Some(Open::Choose(to)) => self.choose_tab(ui, to),
            Some(Open::Preset(id)) => self.preset_editor(ui, id),
            None => self.tab = Tab::Live,
        }
    }

    fn choose_tab(&mut self, ui: &mut Ui, to: Option<Uuid>) {
        let n = self.selected.len();
        ui.horizontal(|ui| {
            ui.label(match n {
                0 => t("Pick an effect for all lights, or select lights in the preview first.").to_string(),
                1 => t("Pick an effect for the selected light.").to_string(),
                n => tf!("Pick an effect for the {n} selected lights."),
            });
        });
        let show = self.show.clone();
        let (mut hit, mut own, mut act) = (None, None, None);
        ScrollArea::vertical().id_salt("choose").auto_shrink(false).show(ui, |ui| {
            if !show.templates.is_empty() {
                ui.add_space(4.0);
                ui.label(RichText::new(t("Your own")).color(DIM));
                ui.horizontal_wrapped(|ui| {
                    for t in &show.templates {
                        let able = show.fixtures.iter().any(|f| (n == 0 || self.selected.contains(&f.id)) && show.can_do(f, &t.effect));
                        // Not switched off, so that its menu still opens.
                        let k = crate::icons::effect(ui, "", &t.name, true)
                            .on_hover_text(if able { lang::t("Right-click to rename or delete") } else { lang::t("These lights can't do this. Right-click to rename or delete") });
                        if k.clicked() && able {
                            own = Some(t.clone());
                        }
                        k.context_menu(|ui| {
                            if ui.button(lang::t("Rename")).clicked() {
                                act = Some((t.id, true));
                            }
                            if ui.button(lang::t("Delete")).clicked() {
                                act = Some((t.id, false));
                            }
                        });
                    }
                });
            }
            for (kind, label) in [(Kind::Brightness, k("Brightness")), (Kind::Colour, k("Colour")), (Kind::Movement, k("Movement"))] {
                let label = t(label);
                let able = show.fixtures.iter().any(|f| (n == 0 || self.selected.contains(&f.id)) && show.can(f, kind));
                ui.add_space(4.0);
                ui.label(RichText::new(if able { label.to_string() } else { tf!("{label}: these lights can't do this") }).color(DIM).size(12.0));
                ui.horizontal_wrapped(|ui| {
                    for r in READY.iter().filter(|r| r.kind == kind) {
                        if crate::icons::effect(ui, r.key, t(r.name), able).on_hover_text(t(r.about)).clicked() {
                            hit = Some(r);
                        }
                    }
                });
            }
        });
        match act {
            Some((id, true)) => {
                let name = show.templates.iter().find(|t| t.id == id).map_or(String::new(), |t| t.name.clone());
                self.naming = Some((Naming::Rename(id), name));
            }
            Some((id, false)) => {
                let r = self.live.edit("Delete template", |s| s.remove_template(id));
                self.edited(r, t("Template deleted"));
            }
            None => {}
        }
        if let Some(r) = hit {
            self.add_effect(t(r.name), to, |s, lights| s.ready_effect(r.key, lights));
        }
        if let Some(t) = own {
            self.add_effect(&t.name, to, |s, lights| s.fit_effect(&t.effect, lights));
        }
    }

    fn preset_editor(&mut self, ui: &mut Ui, id: Uuid) {
        let show = self.show.clone();
        let Some(now) = show.presets.get(&id) else {
            // Deleted or undone.
            self.close_studio();
            return;
        };
        // Someone else's change wins over a draft.
        if self.studio.base.as_ref() != Some(now) {
            (self.studio.base, self.studio.draft) = (Some(now.clone()), Some(now.clone()));
        }
        let Some(mut p) = self.studio.draft.clone() else { return };
        let mut gone = false;
        let before = p.effect_lights();
        ScrollArea::horizontal().id_salt("studio").auto_shrink(false).show(ui, |ui| ui.horizontal_top(|ui| {
            column(ui, "about", 180.0, |ui| gone = self.about_preset(ui, &show, id, &mut p));
            match &mut p.body {
                PresetBody::Sequence(s) => self.sequence_columns(ui, &show, s),
                PresetBody::Look { effects, .. } => {
                    let at = self.studio.effect.min(effects.len().saturating_sub(1));
                    if let Some(e) = effects.get_mut(at) {
                        self.effect_columns(ui, &show, e);
                    }
                }
            }
        }));
        if gone || !Arc::ptr_eq(&show, &self.show) {
            return;
        }
        if p.effect_lights() != before {
            show.tend(&mut p, &before);
        }
        self.studio.draft = Some(p);
        let busy = ui.input(|i| i.pointer.any_down()) || ui.ctx().egui_wants_keyboard_input();
        if !busy {
            self.flush_preset();
        }
    }

    /// Name, play and what is in it. True if the preset is not to be written.
    fn about_preset(&mut self, ui: &mut Ui, show: &Show, id: Uuid, p: &mut Preset) -> bool {
        edit::field(ui, t("Preset name"), &mut p.name);
        let on = self.live.read(|e| e.active_presets().contains(&id));
        ui.horizontal(|ui| {
            let b = egui::Button::new(if on { t("Stop") } else { t("Play") }).min_size(vec2(64.0, 0.0));
            if ui.add(if on { b.fill(ACCENT) } else { b }).clicked() {
                self.run(Command::TogglePreset { preset: id });
            }
            if ui.button(t("New button")).on_hover_text(t("Puts it on the page in the Live view. You can also drag it there from the palette.")).clicked() {
                self.new_cue(&p.name, Some(vec![id]), lichtpult_live::Place::Button(None));
            }
        });
        let mut leave = !Arc::ptr_eq(&self.live.show(), &self.show) || self.tab != Tab::Preset;
        let mut lit = p.lit();
        let mut relight = false;
        if let PresetBody::Look { look, effects } = &mut p.body {
            ui.add_space(4.0);
            if effects.is_empty() {
                ui.label(RichText::new(tf!("Fixed values for {}. To change them, set the lights by hand, then right-click the preset and choose \"Update\".",
                    if look.len() == 1 { t("1 light").into() } else { tf!("{} lights", look.len()) })).color(DIM));
            } else {
                title(ui, t("Effects"));
            }
            let mut remove = None;
            for (i, e) in effects.iter().enumerate() {
                ui.horizontal(|ui| {
                    if ui.selectable_label(self.studio.effect == i && effects.len() > 1, t(effect_name(e))).clicked() {
                        self.studio.effect = i;
                    }
                    if effects.len() > 1 && crate::icons::cross(ui).clicked() {
                        remove = Some(i);
                    }
                });
            }
            if let Some(i) = remove {
                effects.remove(i);
                self.studio.effect = 0;
            }
            let only_moves = !effects.is_empty() && !effects.iter().any(|e| e.kind() == Some(Kind::Brightness));
            if only_moves && ui.checkbox(&mut lit, t("Turn the lights on")).on_hover_text(t("Otherwise they stay dark until something else sets their brightness")).changed() {
                relight = true;
            }
            if ui.button(if effects.is_empty() { t("Add an effect") } else { t("Add another effect") }).clicked() {
                self.choose_effect(Some(id));
                leave = true;
            }
            if let Some(e) = effects.get(self.studio.effect.min(effects.len().saturating_sub(1))) {
                if ui.button(t("Save as template")).on_hover_text(t("Keeps this effect with all its settings, to use it again for other lights")).clicked() {
                    self.naming = Some((Naming::Template(e.clone()), String::new()));
                }
            }
        }
        if relight {
            show.set_lit(p, lit);
        }
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            if ui.button(t("Duplicate")).clicked() {
                self.copy_preset(id);
                leave = true;
            }
            if ui.button(t("Delete")).clicked() {
                self.delete_preset(id);
                leave = true;
            }
        });
        let (cues, steps) = show.preset_users(id);
        if cues + steps > 0 {
            ui.label(RichText::new(tf!("Used in {}. Changes show there too.", used(cues, steps))).color(DIM));
        }
        leave
    }

    fn effect_columns(&mut self, ui: &mut Ui, show: &Show, e: &mut Effect) {
        column(ui, "timing", 236.0, |ui| {
            title(ui, t("Speed"));
            let own_time = matches!(&e.shape, EffectShape::Pattern { pattern: Pattern::Fire { .. } | Pattern::Snakes { .. } | Pattern::Jellyfish { .. }, .. });
            if matches!(e.shape, EffectShape::Gradient { .. }) {
                ui.label(RichText::new(t("This one stands still.")).color(DIM));
            } else if own_time {
                ui.label(RichText::new(t("Runs at its own pace. Change it under Look.")).color(DIM));
            } else {
                timing(ui, &mut e.length);
            }
            ui.add_space(6.0);
            title(ui, t("Lights"));
            let before = e.order;
            let mut order = e.order.unwrap_or_default();
            let shown = ORDERS.iter().find(|o| Some(o.0) == before.map(|b| b.by)).map_or(k("As imported"), |o| o.1);
            ComboBox::from_id_salt("order").width(200.0).selected_text(t(shown)).show_ui(ui, |ui| {
                for (by, label) in ORDERS {
                    if ui.selectable_label(before.is_some_and(|b| b.by == by), t(label)).clicked() {
                        order.by = by;
                        e.order = Some(order);
                    }
                }
            });
            let mut lights = e.lights();
            if e.order.is_some() {
                if !matches!(order.by, By::Random | By::Shuffle) {
                    let shown = STARTS.iter().find(|s| s.0 == order.start).map_or("", |s| s.1);
                    ComboBox::from_id_salt("start").width(200.0).selected_text(t(shown)).show_ui(ui, |ui| {
                        for (s, label) in STARTS {
                            ui.selectable_value(&mut order.start, s, t(label));
                        }
                    });
                }
                let has_leds = show.fixtures.iter().any(|f| lights.contains(&f.id) && show.pixels(f).len() > 1);
                if has_leds && e.kind() != Some(Kind::Movement) {
                    ui.checkbox(&mut order.leds, t("Every LED on its own"));
                }
            }
            let mut other = false;
            ui.horizontal(|ui| {
                ui.label(RichText::new(if lights.len() == 1 { t("1 light").into() } else { tf!("{} lights", lights.len()) }).color(DIM));
                if ui.button(tx("Show", "select")).on_hover_text(t("Selects them in the preview")).clicked() {
                    self.selected = lights.clone();
                }
                let able: BTreeSet<Uuid> = show.fixtures.iter().filter(|f| self.selected.contains(&f.id) && show.can_do(f, e)).map(|f| f.id).collect();
                if !able.is_empty() && able != lights && ui.button(t("Use selected")).on_hover_text(t("Only the lights selected in the preview")).clicked() {
                    (lights, other) = (able.clone(), true);
                }
                if !able.is_subset(&lights) && ui.button(t("Add")).on_hover_text(t("The lights selected in the preview join in")).clicked() {
                    lights.extend(able);
                    other = true;
                }
            });
            if other || (e.order.is_some() && Some(order) != before) {
                e.arrange(show, &lights, order);
            }
            if let Some(mut s) = e.spread() {
                if slide(ui, t("Offset, first to last"), &mut s, -2.0..=2.0, true) {
                    e.set_spread(s);
                }
                ui.label(RichText::new(t("At 0 % all lights do the same.")).color(DIM));
            }
        });
        let drawn = matches!(e.shape, EffectShape::Level { .. } | EffectShape::Path { .. } | EffectShape::Position { .. } | EffectShape::ColorCurve { .. });
        if drawn {
            column(ui, "shape", 290.0, |ui| drawing(ui, e));
        }
        column(ui, "look", if drawn { 184.0 } else { 260.0 }, |ui| {
            title(ui, t("Look"));
            shape_editor(ui, e);
        });
    }

    fn sequence_columns(&mut self, ui: &mut Ui, show: &Show, s: &mut Sequence) {
        column(ui, "seq_time", 236.0, |ui| {
            title(ui, t("Timing"));
            let mut beat = s.beat_multiplier.is_some();
            ui.horizontal(|ui| {
                ui.selectable_value(&mut beat, false, t("By time"));
                ui.selectable_value(&mut beat, true, t("On the beat")).on_hover_text(t("Follows the tempo in beats per minute"));
            });
            match (beat, &mut s.beat_multiplier) {
                (true, Some(m)) => drop(number(ui, t("beats per step"), m, 0.125..=64.0, 0.02, "")),
                (true, m) => *m = Some(1.0),
                (false, m) => {
                    *m = None;
                    number(ui, t("Hold each step"), &mut s.hold, 0.0..=3600.0, 0.02, " s");
                }
            }
            ui.horizontal(|ui| {
                number(ui, t("Fade to the next"), &mut s.fade, 0.0..=3600.0, 0.02, " s");
                draw::fade(ui, t("How it fades"), &mut s.fade_curve, Some(draw::Own { parts: &mut s.fade_parts, selected: &self.selected }));
            });
            if !beat {
                // Shown as speed, since larger is faster for everyone else.
                let mut speed = 100.0 / s.time_scale.max(0.01);
                if number(ui, t("Speed"), &mut speed, 1.0..=1000.0, 1.0, " %") {
                    s.time_scale = 100.0 / speed.max(1.0);
                }
            }
            ui.add_space(6.0);
            title(ui, t("Order"));
            let label = |s: &Sequence| match (s.random, s.autoreverse, s.reversed) {
                (true, ..) => k("Random"),
                (_, true, false) => k("Forwards and back"),
                (_, true, true) => k("Backwards and forth"),
                (_, false, true) => k("Backwards"),
                _ => k("Forwards"),
            };
            ComboBox::from_id_salt("run").width(200.0).selected_text(t(label(s))).show_ui(ui, |ui| {
                for (random, autoreverse, reversed) in [(false, false, false), (false, false, true), (false, true, false), (true, false, false)] {
                    let other = Sequence { random, autoreverse, reversed, ..s.clone() };
                    if ui.selectable_label(label(&other) == label(s), t(label(&other))).clicked() {
                        *s = other;
                    }
                }
            });
            let mut ever = s.repeat == 0;
            if ui.checkbox(&mut ever, t("Repeat until stopped")).changed() {
                s.repeat = if ever { 0 } else { 1 };
            }
            if !ever {
                let mut n = s.repeat as f64;
                if number(ui, t("times"), &mut n, 1.0..=9999.0, 0.05, "") {
                    s.repeat = n.round().max(1.0) as u32;
                }
                ui.checkbox(&mut s.freeze_at_end, t("Stay on the last step"));
            }
            let moves = s.steps.iter().filter_map(|st| show.presets.get(&st.preset)).any(|p| matches!(&p.body, PresetBody::Look { look, .. } if look.values().any(|l| l.all.contains_key(&Prop::Pan))));
            if moves {
                ui.checkbox(&mut s.smooth_moves, t("Move smoothly through all steps")).on_hover_text(t("Moving heads glide in one curve and never stop at a step"));
            }
        });
        column(ui, "steps", 400.0, |ui| self.steps(ui, show, s));
    }

    fn steps(&mut self, ui: &mut Ui, show: &Show, s: &mut Sequence) {
        ui.horizontal(|ui| {
            title(ui, t("Steps"));
            let by_hand = self.live.read(|e| !e.overrides.is_empty());
            if ui.add_enabled(by_hand, egui::Button::new(t("Add what is set by hand"))).on_hover_text(t("Saves the values set by hand as a preset and adds it"))
                .on_disabled_hover_text(t("Set lights in the Design tab first")).clicked() {
                self.step_from_hand = true;
            }
        });
        let beat = s.beat_multiplier.is_some();
        let (hold, fade) = (s.hold, s.fade);
        let mut remove = None;
        let mut rows: Vec<Rect> = vec![];
        for (i, st) in s.steps.iter_mut().enumerate() {
            let (r, _) = ui.allocate_exact_size(vec2(ui.available_width() - 6.0, 26.0), Sense::hover());
            rows.push(r);
            let name = Rect::from_min_max(r.min, pos2(r.right() - 230.0, r.max.y));
            let k = ui.interact(name, ui.scope_id().with(("step", i)), Sense::click_and_drag());
            k.dnd_set_drag_payload(Dragged(i));
            let text = show.presets.get(&st.preset).map_or("", |p| p.name.as_str());
            let on = self.studio.step == Some(i);
            k.widget_info(|| WidgetInfo::selected(Role::Button, true, on, tf!("Step {}: {text}", i + 1)));
            ui.painter().rect_filled(r, 4, if on || k.hovered() { KEY } else { PANEL });
            label_in(ui, Rect::from_min_size(r.min + vec2(6.0, 0.0), vec2(20.0, r.height())), &(i + 1).to_string(), DIM, Align2::LEFT_CENTER);
            for (j, c) in self.colors.get(&st.preset).map_or(&[][..], |c| &c[..c.len().min(3)]).iter().enumerate().rev() {
                ui.painter().circle_filled(pos2(r.left() + 34.0 + j as f32 * 4.0, r.center().y), 5.0, hex(c));
            }
            label_in(ui, Rect::from_min_max(pos2(r.left() + 52.0, r.top()), name.max), text, TEXT, Align2::LEFT_CENTER);
            if k.clicked() {
                self.studio.step = if on { None } else { Some(i) };
            }
            let mut side = ui.new_child(UiBuilder::new().max_rect(Rect::from_min_max(pos2(name.right(), r.top()), r.max)).layout(Layout::right_to_left(Align::Center)));
            if crate::icons::cross(&mut side).clicked() {
                remove = Some(i);
            }
            // Times equal to the default follow it.
            let time = |ui: &mut Ui, own: &mut Option<f64>, all: f64, what: &str| {
                let mut v = own.unwrap_or(all);
                let color = if own.is_some() { TEXT } else { DIM };
                ui.style_mut().visuals.override_text_color = Some(color);
                let d = ui.add(DragValue::new(&mut v).range(0.0..=3600.0).speed(0.02).max_decimals(2).suffix(" s")).on_hover_text(what);
                d.widget_info(|| WidgetInfo::labeled(Role::SpinButton, true, format!("{what} {}", i + 1)));
                ui.style_mut().visuals.override_text_color = None;
                if d.changed() {
                    *own = Some(v).filter(|v| (v - all).abs() > 1e-9);
                }
            };
            if st.fade.is_some() {
                draw::fade(&mut side, &tf!("How step {} fades", i + 1), &mut st.fade_curve, None);
            }
            time(&mut side, &mut st.fade, fade, t("Fade after step"));
            if beat {
                let d = side.add(DragValue::new(&mut st.beats).range(0.25..=64.0).speed(0.02).max_decimals(2).suffix(" ×")).on_hover_text(t("Length of this step"));
                d.widget_info(|| WidgetInfo::labeled(Role::SpinButton, true, tf!("Length of step {}", i + 1)));
            } else {
                time(&mut side, &mut st.hold, hold, t("Hold of step"));
            }
        }
        let (rest, _) = ui.allocate_exact_size(vec2(ui.available_width() - 6.0, ui.available_height().max(44.0)), Sense::hover());
        let hint = if s.steps.is_empty() { t("Drag presets from the palette here") } else { t("Drag more presets here") };
        label_in(ui, Rect::from_min_size(rest.min, vec2(rest.width(), 40.0)), hint, DIM, Align2::CENTER_CENTER);
        if let Some(i) = remove {
            s.steps.remove(i);
            self.studio.step = None;
            return;
        }
        // Presets from the palette and steps on the way to another place.
        let ctx = ui.ctx().clone();
        let area = rows.iter().fold(rest, |a, r| a.union(*r));
        let Some(at) = ctx.input(|i| i.pointer.latest_pos()).filter(|p| area.contains(*p) && ui.clip_rect().contains(*p)) else { return };
        let (preset, moved) = (DragAndDrop::payload::<Uuid>(&ctx), DragAndDrop::payload::<Dragged>(&ctx));
        if preset.is_none() && moved.is_none() {
            return;
        }
        let to = rows.iter().position(|r| at.y < r.center().y).unwrap_or(rows.len());
        let y = rows.get(to).map(|r| r.top() - 2.0).or(rows.last().map(|r| r.bottom() + 2.0)).unwrap_or(rest.top());
        ui.painter().hline(rest.x_range(), y, Stroke::new(2.0, Color32::from_rgb(120, 200, 255)));
        if !ctx.input(|i| i.pointer.any_released()) {
            return;
        }
        if let Some(p) = preset {
            DragAndDrop::clear_payload(&ctx);
            if matches!(show.presets.get(&p).map(|p| &p.body), Some(PresetBody::Look { .. })) {
                s.steps.insert(to, Step::new(*p));
            } else {
                self.tell(t("A sequence can't be a step of a sequence").into(), true);
            }
        } else if let Some(d) = moved.filter(|d| d.0 < s.steps.len()) {
            DragAndDrop::clear_payload(&ctx);
            let st = s.steps.remove(d.0);
            s.steps.insert(if to > d.0 { to - 1 } else { to }.min(s.steps.len()), st);
            self.studio.step = None;
        }
    }

    /// Saves the values set by hand as a preset and makes it the last step.
    pub fn add_step_from_hand(&mut self) {
        if !std::mem::take(&mut self.step_from_hand) {
            return;
        }
        let Some(Open::Preset(seq)) = self.studio.open else { return };
        self.flush_preset();
        let n = self.show.presets.get(&seq).map_or(1, |p| match &p.body { PresetBody::Sequence(s) => s.steps.len() + 1, _ => 1 });
        let name = format!("{} {n}", self.show.presets.get(&seq).map_or(t("Step"), |p| &p.name));
        let r = self.live.save_preset(&name);
        let Some(new) = self.edited(r, "") else { return };
        // It went on in place of the values; the sequence is what should run.
        self.run(Command::TogglePreset { preset: new });
        let r = self.live.edit("Add step", |s| {
            let mut p = s.presets.get(&seq).ok_or(t("there is no such preset"))?.clone();
            if let PresetBody::Sequence(q) = &mut p.body {
                q.steps.push(Step::new(new));
            }
            s.set_preset(seq, p)
        });
        self.edited(r, t("Step added"));
    }
}

/// "2 cues and 1 sequence"
fn used(cues: usize, sequences: usize) -> String {
    let c = match cues { 0 => None, 1 => Some(t("1 cue").to_string()), n => Some(tf!("{n} cues")) };
    let s = match sequences { 0 => None, 1 => Some(t("1 sequence").to_string()), n => Some(tf!("{n} sequences")) };
    match (c, s) {
        (Some(c), Some(s)) => tf!("{c} and {s}"),
        (c, s) => c.or(s).unwrap_or_default(),
    }
}

fn effect_name(e: &Effect) -> &'static str {
    match (&e.shape, e.kind()) {
        (EffectShape::Unknown { .. }, _) => k("Imported effect, not played yet"),
        (EffectShape::Gradient { .. }, _) => k("Colour gradient"),
        (_, Some(Kind::Brightness)) => k("Brightness"),
        (_, Some(Kind::Colour)) => k("Colour"),
        (_, Some(Kind::Movement)) => k("Movement"),
        _ => k("Beam"),
    }
}

fn timing(ui: &mut Ui, l: &mut EffectLength) {
    let mut beat = matches!(l, EffectLength::Beats(_));
    ui.horizontal_wrapped(|ui| {
        ui.selectable_value(&mut beat, false, t("By time"));
        ui.selectable_value(&mut beat, true, t("On the beat")).on_hover_text(t("Follows the tempo in beats per minute"));
        match (beat, &mut *l) {
            (false, EffectLength::Seconds(s)) => drop(number(ui, t("per round"), s, 0.05..=3600.0, 0.02, " s")),
            (true, EffectLength::Beats(b)) => drop(number(ui, t("beats a round"), b, 0.125..=256.0, 0.02, "")),
            (false, EffectLength::Beats(_)) => *l = EffectLength::Seconds(4.0),
            (true, EffectLength::Seconds(_)) => *l = EffectLength::Beats(4.0),
        }
    });
}

/// Colours or levels in a row, to change, add and take away.
fn samples(ui: &mut Ui, values: &mut Vec<Value>, first: &str) {
    let mut gone = None;
    let many = values.len() > 2;
    ui.horizontal_wrapped(|ui| {
        for (i, v) in values.iter_mut().enumerate() {
            match v {
                Value::Rgb(c) => {
                    let mut rgb = c.map(|c| c as f32);
                    // The picker works in light, colours are kept as on a screen.
                    let mut c32 = Color32::from_rgb((rgb[0] * 255.0).round() as u8, (rgb[1] * 255.0).round() as u8, (rgb[2] * 255.0).round() as u8);
                    let r = ui.color_edit_button_srgba(&mut c32).on_hover_text(if many { t("Click to change, right-click to remove") } else { t("Click to change") });
                    r.widget_info(|| WidgetInfo::labeled(Role::Button, true, tf!("Colour {}", i + 1)));
                    if r.changed() {
                        rgb = [c32.r(), c32.g(), c32.b()].map(|c| c as f32 / 255.0);
                        *c = rgb.map(|c| c as f64);
                    }
                    if many && r.secondary_clicked() {
                        gone = Some(i);
                    }
                }
                Value::Num(n) => {
                    let mut p = *n * 100.0;
                    let r = ui.add(DragValue::new(&mut p).range(0.0..=100.0).suffix(" %").max_decimals(0));
                    if r.changed() {
                        *n = p / 100.0;
                    }
                    if many && r.secondary_clicked() {
                        gone = Some(i);
                    }
                }
                Value::State(_) => {}
            }
        }
        if ui.button(t("Add")).on_hover_text(t("One more")).clicked() {
            values.extend(values.last().cloned());
        }
    });
    if !first.is_empty() {
        ui.label(RichText::new(first).color(DIM));
    }
    if let Some(i) = gone {
        values.remove(i);
    }
}

/// The curve or path of an effect, to draw in.
fn drawing(ui: &mut Ui, e: &mut Effect) {
    let which = ui.scope_id().with("which");
    let (range, area) = (e.range(), e.area());
    let paths = matches!(e.shape, EffectShape::Path { .. });
    let names: &[&'static str] = match &e.shape {
        EffectShape::Position { .. } => &[k("Pan"), k("Tilt")],
        EffectShape::ColorCurve { model: ColorModel::Hsb, .. } => &[k("Hue"), k("Saturation"), k("Brightness")],
        EffectShape::ColorCurve { model: ColorModel::Rgb, .. } => &[k("Red"), k("Green"), k("Blue")],
        EffectShape::ColorCurve { model: ColorModel::Cmy, .. } => &[k("Cyan"), k("Magenta"), k("Yellow")],
        _ => &[],
    };
    let mut at = ui.data(|d| d.get_temp::<usize>(which)).unwrap_or(0).min(names.len().saturating_sub(1));
    let mut ready = None;
    ui.horizontal(|ui| {
        if names.is_empty() {
            title(ui, if paths { t("Path") } else { t("Curve") });
        }
        for (i, n) in names.iter().enumerate() {
            ui.selectable_value(&mut at, i, t(n));
        }
        ui.menu_button(t("Ready-made"), |ui| {
            for (key, name) in if paths { PATHS } else { CURVES } {
                if ui.button(t(name)).clicked() {
                    ready = Some(*key);
                    ui.close();
                }
            }
        });
    });
    ui.data_mut(|d| d.insert_temp(which, at));
    let size = vec2(ui.available_width(), (ui.available_height() - 58.0).clamp(90.0, 260.0));
    if let EffectShape::Path { path, .. } = &mut e.shape {
        draw::path(ui, path, size);
        ui.label(RichText::new(t(draw::PATH_HINT)).color(DIM));
        if let Some(new) = ready.and_then(Path::shape) {
            *path = new;
            // It stays where it was, and as large.
            if let (Some([pan, tilt, w, h]), Some(own)) = (area, e.area()) {
                let k = w.max(h) / own[2].max(own[3]).max(1.0);
                e.set_area([pan, tilt, own[2] * k, own[3] * k]);
            }
        }
        return;
    }
    let curve: &mut Curve = match &mut e.shape {
        EffectShape::Level { curve, .. } => curve,
        EffectShape::Position { pan, tilt, .. } => if at == 0 { &mut pan.0 } else { &mut tilt.0 },
        EffectShape::ColorCurve { curves, .. } => &mut curves[at].0,
        _ => return,
    };
    draw::curve(ui, t(names.get(at).copied().unwrap_or(k("Curve"))), curve, size, false);
    ui.label(RichText::new(t(draw::CURVE_HINT)).color(DIM));
    if let Some(new) = ready.and_then(Curve::shape) {
        *curve = new;
        if let Some((low, high)) = range.filter(|r| r.0 < r.1) {
            e.set_range(low, high);
        }
    }
}

fn shape_editor(ui: &mut Ui, e: &mut Effect) {
    if let Some([mut pan, mut tilt, mut w, mut h]) = e.area() {
        let (wide, high) = (w > 1e-6, h > 1e-6);
        let mut new = slide(ui, t("Pan"), &mut pan, -270.0..=270.0, false);
        new |= slide(ui, t("Tilt"), &mut tilt, -135.0..=135.0, false);
        new |= wide && slide(ui, t("Width"), &mut w, 1.0..=360.0, false);
        new |= high && slide(ui, t("Height"), &mut h, 1.0..=180.0, false);
        if new {
            e.set_area([pan, tilt, w, h]);
        }
        if let EffectShape::Path { mirror_pan, path, .. } = &mut e.shape {
            ui.checkbox(mirror_pan, t("Mirror left and right")).on_hover_text(t("Lights on the left move the other way round"));
            let ways = [(PathKind::Smooth, k("Smooth curves")), (PathKind::Line, k("Straight lines")), (PathKind::Points, k("Jump from point to point"))];
            let shown = ways.iter().find(|w| w.0 == path.kind).map_or("", |w| w.1);
            ComboBox::from_id_salt("way").width(ui.available_width()).selected_text(t(shown)).show_ui(ui, |ui| {
                for (kind, name) in ways {
                    ui.selectable_value(&mut path.kind, kind, t(name));
                }
            });
        }
        return;
    }
    if let Some((mut low, mut high)) = e.range() {
        let mut new = slide(ui, t("Lowest"), &mut low, 0.0..=1.0, true);
        new |= slide(ui, t("Highest"), &mut high, 0.0..=1.0, true);
        if new {
            e.set_range(low, high);
        }
        return;
    }
    let (at_once, dark, between) = if e.fixtures.iter().any(|f| !f.beams.is_empty()) {
        (t("LEDs at once"), t("LEDs dark in between"), t("LEDs in between"))
    } else {
        (t("lights at once"), t("lights dark in between"), t("lights in between"))
    };
    match &mut e.shape {
        EffectShape::Pattern { values, pattern, .. } => {
            let colours = matches!(values.first(), Some(Value::Rgb(_)));
            samples(ui, values, match (&*pattern, colours) {
                (Pattern::Chase { .. }, _) => "",
                (_, true) => t("The first colour is the background."),
                (_, false) => t("The first value is the background."),
            });
            match pattern {
                Pattern::Chase { shift, smooth, .. } => {
                    slide(ui, t("Offset from one to the next"), shift, 0.0..=1.0, true);
                    slide(ui, t("Softness"), smooth, 0.0..=1.0, true);
                }
                Pattern::Scanner { length, fringe, .. } => {
                    number(ui, at_once, length, 1.0..=200.0, 0.05, "");
                    slide(ui, t("Soft edge"), fringe, 0.0..=1.0, true);
                }
                Pattern::Rain { length, distance, fringe, .. } => {
                    number(ui, at_once, length, 1.0..=200.0, 0.05, "");
                    number(ui, dark, distance, 0.0..=200.0, 0.05, "");
                    slide(ui, t("Soft tail"), fringe, 0.0..=1.0, true);
                }
                Pattern::Meteor { length, distance, trail } => {
                    number(ui, at_once, length, 1.0..=200.0, 0.05, "");
                    number(ui, between, distance, 0.0..=200.0, 0.05, "");
                    slide(ui, t("Trail"), trail, 0.0..=1.0, true);
                }
                Pattern::Snakes { speed, fringe, .. } => {
                    slide(ui, t("Pace"), speed, 0.0..=1.0, true);
                    slide(ui, t("Soft edge"), fringe, 0.0..=1.0, true);
                }
                Pattern::Fire { speed, cooling, sparking } => {
                    slide(ui, t("Pace"), speed, 0.0..=1.0, true);
                    slide(ui, t("Cooling"), cooling, 0.0..=1.0, true);
                    slide(ui, t("Sparks"), sparking, 0.0..=1.0, true);
                }
                Pattern::Jellyfish { speed, size, fringe, .. } => {
                    slide(ui, t("Pace"), speed, 0.0..=1.0, true);
                    slide(ui, t("Size"), size, 0.0..=1.0, true);
                    slide(ui, t("Soft edge"), fringe, 0.0..=1.0, true);
                }
                Pattern::YoYo { center, steepness } => {
                    slide(ui, t("Time spent filling"), center, 0.0..=1.0, true);
                    slide(ui, t("Steepness"), steepness, 0.0..=1.0, true);
                }
                Pattern::Fill => {}
            }
        }
        EffectShape::Gradient { stops, .. } => {
            let mut values: Vec<Value> = stops.iter().map(|s| s.1.clone()).collect();
            let n = values.len();
            samples(ui, &mut values, t("From the first light to the last."));
            if values.len() == n {
                stops.iter_mut().zip(values).for_each(|(s, v)| s.1 = v);
            } else {
                // Spread evenly over the same lights.
                let (a, b) = (stops.first().map_or(0.0, |s| s.0), stops.last().map_or(0.0, |s| s.0));
                let gaps = values.len().saturating_sub(1).max(1) as f64;
                *stops = values.into_iter().enumerate().map(|(i, v)| (a + (b - a) * i as f64 / gaps, v)).collect();
            }
        }
        EffectShape::ColorCurve { curves, .. } => {
            let flat = |c: &lichtpult_core::motion::Curve| c.points.windows(2).all(|w| w[0].1 == w[1].1);
            // Hue runs by itself; the other two are plain values.
            for (i, label) in [(1, t("Saturation")), (2, t("Brightness"))] {
                if flat(&curves[i].0) {
                    let mut v = curves[i].0.points.first().map_or(1.0, |p| p.1);
                    if slide(ui, label, &mut v, 0.0..=1.0, true) {
                        curves[i].0.points.iter_mut().for_each(|p| p.1 = v);
                    }
                }
            }
        }
        EffectShape::Position { mirror_pan, .. } => {
            ui.checkbox(mirror_pan, t("Mirror left and right")).on_hover_text(t("Lights on the left move the other way round"));
        }
        _ => drop(ui.label(RichText::new(t("The shape of this imported effect can't be changed yet. Speed and lights can.")).color(DIM))),
    }
}
