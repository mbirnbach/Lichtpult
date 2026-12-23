//! What only some lights have: programs and settings of their own, commands
//! such as a reset, and lamps that can be switched.

use super::*;
use lichtwerk_core::extra::{amount, choice, command_name, Lamps, LAMP_OFF, LAMP_ON, OFF};

/// The programs and settings of a light. Changes go to `set`.
pub fn settings_card(ui: &mut Ui, show: &Show, f: &Fixture, now: &Props, set: &mut Vec<(&str, serde_json::Value)>) {
    ScrollArea::vertical().id_salt("own").auto_shrink(false).show(ui, |ui| {
        for s in show.own_settings(f) {
            ui.push_id(&s.name, |ui| {
                let is = now.get(&choice(&s.name));
                if s.choices.is_empty() {
                    let mut v = is.and_then(Value::num).unwrap_or(s.rest);
                    if slide(ui, &s.name, &mut v, (0.0, 1.0), "", 2).changed() {
                        set.push(("own", json!({ &s.name: v })));
                    }
                } else {
                    let on = match is { Some(Value::State(c)) if c != OFF => Some(c.as_str()), _ => None };
                    ui.label(&s.name);
                    let r = ComboBox::from_id_salt("choice").width(ui.available_width()).truncate().selected_text(on.unwrap_or(t("Off"))).show_ui(ui, |ui| {
                        if ui.selectable_label(on.is_none(), t("Off")).clicked() {
                            set.push(("own", json!({ &s.name: OFF })));
                        }
                        for (c, _) in &s.choices {
                            if ui.selectable_label(on == Some(c), c).clicked() {
                                set.push(("own", json!({ &s.name: c })));
                            }
                        }
                    });
                    r.response.widget_info(|| WidgetInfo::labeled(Role::ComboBox, true, &s.name));
                    if s.choices.iter().any(|c| c.1 && on == Some(&c.0)) {
                        let mut v = now.get(&amount(&s.name)).and_then(Value::num).unwrap_or(0.5);
                        if slide(ui, &tf!("{}: how much", s.name), &mut v, (0.0, 1.0), "", 2).changed() {
                            set.push(("own", json!({ &s.name: { "level": v } })));
                        }
                    }
                }
                ui.add_space(6.0);
            });
        }
        ui.label(RichText::new(t("The light does these by itself, so the preview cannot show them.")).size(10.0).color(DIM));
    });
}

impl App {
    /// Commands of the picked lights: choose one, then send it. Two steps, as
    /// a reset in the middle of a show is seen by everyone.
    pub fn command_card(&mut self, ui: &mut Ui, lights: &[&Fixture]) {
        let mut all: Vec<String> = vec![];
        for (c, _) in lights.iter().flat_map(|f| self.show.commands(f)) {
            if !all.contains(&c) {
                all.push(c);
            }
        }
        let id = Id::unique("command");
        let mut picked: String = ui.data(|d| d.get_temp(id)).filter(|p| all.contains(p)).unwrap_or_default();
        let r = ComboBox::from_id_salt("command").width(170.0).truncate().selected_text(if picked.is_empty() { t("Choose").into() } else { say(command_name(&picked)) }).show_ui(ui, |ui| {
            for c in &all {
                ui.selectable_value(&mut picked, c.clone(), say(command_name(c)));
            }
        });
        r.response.widget_info(|| WidgetInfo::labeled(Role::ComboBox, true, t("Command")));
        if ui.add_enabled(!picked.is_empty(), egui::Button::new(t("Send"))).on_disabled_hover_text(t("Choose a command first")).clicked() {
            self.command(lights.iter().map(|f| f.id).collect(), &picked);
        }
        let hears = self.live.read(|e| lights.iter().find_map(|f| e.telling(f.id).map(String::from)));
        if let Some(c) = hears {
            ui.label(tf!("{} is being sent", say(command_name(&c))));
        }
        ui.label(RichText::new(t("Sent for a few seconds, and never part of a preset.")).size(10.0).color(DIM));
        ui.data_mut(|d| d.insert_temp(id, picked));
    }

    fn command(&mut self, lights: Vec<Uuid>, command: &str) {
        let r = self.live.apply(Command::Tell { fixtures: lights.iter().map(Uuid::to_string).collect(), command: command.into() });
        match r {
            Ok(done) => self.tell(done, false),
            Err(e) => self.tell(super::patch::capital(&say(&e)), true),
        }
    }

    /// The lamps of the selected lights, or of all if none are selected.
    pub fn switch_lamps(&mut self, on: bool) {
        let command = if on { LAMP_ON } else { LAMP_OFF };
        let lights: Vec<Uuid> = self.show.fixtures.iter()
            .filter(|f| self.selected.is_empty() || self.selected.contains(&f.id))
            .filter(|f| self.show.commands(f).iter().any(|c| c.0 == command)).map(|f| f.id).collect();
        if lights.is_empty() {
            let why = if self.selected.is_empty() { t("No light here has a lamp that can be switched. LEDs do not need it") } else { t("None of the selected lights has a lamp that can be switched. LEDs do not need it") };
            return self.tell(why.into(), false);
        }
        self.command(lights, command);
    }

    /// When lamps go on and off by themselves. Only for shows that have some.
    pub fn lamp_settings(&mut self, ui: &mut Ui) {
        let has = |c: &str| self.show.fixtures.iter().any(|f| self.show.commands(f).iter().any(|o| o.0 == c));
        if !has(LAMP_ON) && !has(LAMP_OFF) {
            return;
        }
        ui.separator();
        ui.label(crate::theme::title(t("Lamps")));
        let Lamps { mut on_at_start, mut off_at_end } = self.show.lamps;
        let a = ui.checkbox(&mut on_at_start, t("On when the lights are connected")).changed();
        let b = ui.checkbox(&mut off_at_end, t("Off when Lichtwerk quits")).on_hover_text(t("Quitting takes a few seconds longer then")).changed();
        if a || b {
            let r = self.live.set_lamps(Lamps { on_at_start, off_at_end });
            self.edited(r, "");
        }
    }
}
