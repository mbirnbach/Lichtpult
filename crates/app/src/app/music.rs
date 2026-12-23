//! Other programs: VirtualDJ, starting with Ableton, and MIDI that is sent.

use super::*;
use lichtwerk_core::midi::{Message, Sending};
use lichtwerk_live::midi::OWN_OUTPUT;

const KINDS: [&str; 5] = ["Nothing", "Note", "Control", "Program", "System"];

fn kind(m: &Option<Message>) -> &'static str {
    match m {
        None => KINDS[0],
        Some(Message::Note { .. }) => KINDS[1],
        Some(Message::Cc { .. }) => KINDS[2],
        Some(Message::Program { .. }) => KINDS[3],
        Some(Message::Sysex(_)) => KINDS[4],
    }
}

/// The words of [`KINDS`] as they are shown.
fn shown(kind: &'static str) -> &'static str {
    match kind {
        "Nothing" => tx("Nothing", "MIDI"),
        "Note" => tx("Note", "MIDI"),
        "Control" => tx("Control", "MIDI"),
        "Program" => tx("Program", "MIDI"),
        "System" => tx("System", "MIDI"),
        other => other,
    }
}

fn numbers(m: &Option<Message>) -> (u8, u8, u8) {
    match m {
        Some(Message::Note { channel, note, velocity }) => (*channel, *note, *velocity),
        Some(Message::Cc { channel, cc, value }) => (*channel, *cc, *value),
        Some(Message::Program { channel, program }) => (*channel, *program, 127),
        _ => (1, 60, 127),
    }
}

fn hex_text(b: &[u8]) -> String {
    b.iter().map(|b| format!("{b:02X}")).collect::<Vec<_>>().join(" ")
}

/// Bytes as people copy them from a manual, with or without F0 and F7.
fn hex_bytes(s: &str) -> Option<Vec<u8>> {
    let clean: String = s.chars().filter(|c| !c.is_whitespace() && *c != ',').collect();
    if !clean.is_ascii() || clean.len() % 2 != 0 {
        return None;
    }
    let all: Vec<u8> = (0..clean.len()).step_by(2).map(|i| u8::from_str_radix(&clean[i..i + 2], 16).ok()).collect::<Option<_>>()?;
    let all = all.strip_prefix(&[0xf0]).unwrap_or(&all);
    let all = all.strip_suffix(&[0xf7]).unwrap_or(all);
    (!all.is_empty() && all.iter().all(|b| *b < 128)).then(|| all.to_vec())
}

/// One line to choose a message.
pub fn message(ui: &mut Ui, id: (usize, &'static str), label: &str, m: &mut Option<Message>) {
    ui.label(label);
    let now = kind(m);
    let r = ComboBox::from_id_salt(id).selected_text(shown(now)).width(80.0).show_ui(ui, |ui| KINDS.into_iter().find(|k| ui.selectable_label(*k == now, shown(k)).clicked())).inner.flatten();
    let (channel, a, b) = numbers(m);
    if let Some(k) = r.filter(|k| *k != now) {
        *m = match k {
            "Note" => Some(Message::Note { channel, note: a, velocity: b }),
            "Control" => Some(Message::Cc { channel, cc: a, value: b }),
            "Program" => Some(Message::Program { channel, program: a }),
            // Harmless: asks devices who they are.
            "System" => Some(Message::Sysex(vec![0x7e, 0x7f, 0x06, 0x01])),
            _ => None,
        };
    }
    let n = |ui: &mut Ui, what: &'static str, about: &'static str, v: &mut u8, range: std::ops::RangeInclusive<u8>| {
        let d = ui.add(DragValue::new(v).range(range).prefix(format!("{} ", t(what))).speed(0.2)).on_hover_text(t(about));
        d.widget_info(|| WidgetInfo::labeled(Role::SpinButton, true, format!("{label} {}", t(about))));
    };
    ui.horizontal(|ui| match m {
        Some(Message::Note { channel, note, velocity }) => {
            n(ui, "", k("note"), note, 0..=127);
            n(ui, k("vel"), k("velocity, 0 lets go of the note"), velocity, 0..=127);
            n(ui, k("ch"), k("channel"), channel, 1..=16);
        }
        Some(Message::Cc { channel, cc, value }) => {
            n(ui, "", k("control"), cc, 0..=127);
            n(ui, k("val"), k("value"), value, 0..=127);
            n(ui, k("ch"), k("channel"), channel, 1..=16);
        }
        Some(Message::Program { channel, program }) => {
            n(ui, "", k("program"), program, 0..=127);
            n(ui, k("ch"), k("channel"), channel, 1..=16);
        }
        Some(Message::Sysex(bytes)) => {
            let key = ui.make_persistent_id((id, "hex"));
            let mut text = ui.data(|d| d.get_temp::<String>(key)).unwrap_or_else(|| hex_text(bytes));
            let good = hex_bytes(&text);
            let r = ui.add(TextEdit::singleline(&mut text).desired_width(170.0).text_color_opt(good.is_none().then_some(ALERT)))
                .on_hover_text(t("Pairs of hexadecimal digits, as in the manual of the device"));
            if r.has_focus() {
                ui.data_mut(|d| d.insert_temp(key, text));
            } else if r.lost_focus() {
                ui.data_mut(|d| d.remove::<String>(key));
                if let Some(b) = hex_bytes(&text) {
                    *bytes = b;
                }
            }
        }
        None => {}
    });
}

impl App {
    pub fn add_sending(&mut self, action: Job) {
        // The next free note, so that two cues do not say the same.
        let used: BTreeSet<u8> = self.show.midi_out.iter().filter_map(|o| match o.on { Some(Message::Note { note, .. }) => Some(note), _ => None }).collect();
        let note = (60..=127).chain(0..60).find(|n| !used.contains(n)).unwrap_or(60);
        let new = Sending { action, to: None, on: Some(Message::Note { channel: 1, note, velocity: 127 }), off: Some(Message::Note { channel: 1, note, velocity: 0 }) };
        self.change_sendings("Send MIDI", |all| all.push(new));
        self.midi_open = true;
    }

    fn change_sendings(&mut self, what: &str, change: impl FnOnce(&mut Vec<Sending>)) {
        self.flush();
        let r = self.live.edit(what, |s| {
            let mut all = s.midi_out.clone();
            change(&mut all);
            s.set_midi_out(all)
        });
        self.edited(r, "");
    }

    /// The list of what is sent, in the MIDI window.
    pub fn sendings(&mut self, ui: &mut Ui) {
        ui.label(crate::theme::title(t("Send to other programs and devices")));
        let show = self.show.clone();
        if show.midi_out.is_empty() {
            ui.label(RichText::new(t("Right-click a cue, preset or page and choose \"Send MIDI with this\". Other programs then hear when it goes on and off.")).color(DIM));
            return;
        }
        let outputs = self.midi.status().outputs;
        let (mut change, mut remove) = (None, None);
        ScrollArea::vertical().id_salt("sendings").max_height(260.0).show(ui, |ui| {
            for (i, o) in show.midi_out.iter().enumerate() {
                let mut new = self.sending.as_ref().filter(|d| d.0 == i && d.1 == *o).map_or(o, |d| &d.2).clone();
                let was = new.clone();
                panel(FRAME).show(ui, |ui| {
                    ui.horizontal(|ui| {
                        let name = self.job_name(&o.action);
                        ui.add_sized([150.0, 18.0], Label::new(RichText::new(&name).strong()).truncate());
                        ui.label(tx("to", "send"));
                        let own = if cfg!(windows) { t("Choose an output") } else { OWN_OUTPUT };
                        ComboBox::from_id_salt(("to", i)).width(170.0).selected_text(o.to.as_deref().unwrap_or(own)).show_ui(ui, |ui| {
                            if !cfg!(windows) {
                                ui.selectable_value(&mut new.to, None, OWN_OUTPUT);
                            }
                            for p in &outputs {
                                ui.selectable_value(&mut new.to, Some(p.clone()), p);
                            }
                        }).response.on_hover_text(tf!("Programs find \"{OWN_OUTPUT}\" among their MIDI inputs"));
                        if o.to.as_ref().is_some_and(|t| !outputs.contains(t)) {
                            ui.label(RichText::new(t("not connected")).color(ALERT));
                        }
                        let x = crate::icons::cross(ui);
                        x.widget_info(|| WidgetInfo::labeled(Role::Button, true, tf!("Stop sending with {name}")));
                        if x.clicked() {
                            remove = Some(i);
                        }
                    });
                    Grid::new(("messages", i)).num_columns(4).show(ui, |ui| {
                        for (label, try_it, m) in [(k("When it goes on"), k("Try when it goes on"), &mut new.on), (k("When it goes off"), k("Try when it goes off"), &mut new.off)] {
                            message(ui, (i, if label.ends_with("on") { "on" } else { "off" }), t(label), m);
                            let b = ui.add_enabled(m.is_some(), egui::Button::new(t("Try")).small());
                            b.widget_info(|| WidgetInfo::labeled(Role::Button, true, t(try_it)));
                            if let Some(m) = m.as_ref().filter(|_| b.clicked()) {
                                if let Err(e) = self.midi.send(new.to.as_deref(), m) {
                                    self.tell(e, true);
                                }
                            }
                            ui.end_row();
                        }
                    });
                });
                // The note that is let go of is the one that was struck.
                if let (Some(Message::Note { channel: c, note: n, .. }), Some(Message::Note { channel, note, .. })) = (&was.on, &new.on) {
                    if let Some(Message::Note { channel: oc, note: on, .. }) = new.off.as_mut().filter(|m| Some(&**m) == was.off.as_ref()) {
                        if (*oc, *on) == (*c, *n) {
                            (*oc, *on) = (*channel, *note);
                        }
                    }
                }
                if new != *o {
                    change = Some((i, new));
                }
            }
        });
        // Dragging a number is one change, not a hundred.
        if ui.input(|i| i.pointer.any_down()) || ui.ctx().egui_wants_keyboard_input() {
            self.sending = change.map(|(i, new)| (i, show.midi_out[i].clone(), new));
            return;
        }
        self.sending = None;
        if let Some(i) = remove {
            self.change_sendings("Stop sending MIDI", |all| drop((i < all.len()).then(|| all.remove(i))));
        } else if let Some((i, new)) = change {
            self.change_sendings("Change MIDI message", |all| if let Some(o) = all.get_mut(i) { *o = new });
        }
    }

    /// Below the tempo in the connections window.
    fn when_music_starts(&mut self, ui: &mut Ui) {
        let mut on = self.show.link_start;
        let r = ui.add_enabled(self.show.link, Checkbox::new(&mut on, t("Start and stop the cuelist with the music")))
            .on_hover_text(t("In Ableton Live, also switch on \"Start Stop Sync\" under Settings, Link"));
        if r.changed() {
            let r = self.live.edit("Change Ableton Link", |s| {
                s.link_start = on;
                Ok(())
            });
            self.edited(r, "");
        }
    }

    pub fn music(&mut self, ui: &mut Ui) {
        self.when_music_starts(ui);
        ui.separator();
        ui.label(crate::theme::title("VirtualDJ"));
        let from = self.show.os2l;
        let (mut on, mut network) = (from != Os2lFrom::Nobody, from == Os2lFrom::Network);
        ui.checkbox(&mut on, t("Let VirtualDJ set the beat and switch cues"));
        if on {
            ui.checkbox(&mut network, t("Also from other computers in the network")).on_hover_text(t("Anyone in the same network can then switch cues, so only use it in a network of your own"));
        }
        let want = match (on, network) {
            (false, _) => Os2lFrom::Nobody,
            (true, false) => Os2lFrom::Here,
            (true, true) => Os2lFrom::Network,
        };
        if want != from {
            let r = self.live.edit("Change VirtualDJ", |s| {
                s.os2l = want;
                Ok(())
            });
            self.edited(r, "");
        }
        if !on {
            return;
        }
        let s = self.os2l.status();
        let text = match (&s.problem, s.clients, s.bpm) {
            (Some(p), ..) => {
                let p = say(p);
                tf!("This does not work right now: {p}")
            }
            (_, 0, _) if s.announced => t("Not connected yet. In the settings of VirtualDJ, search for os2l, choose Yes and leave os2lDirectIP empty.").into(),
            (_, 0, _) => tf!("Not connected yet. In the settings of VirtualDJ, search for os2l, choose Yes and enter the address of this computer with :{} as os2lDirectIP.", s.port.unwrap_or(os2l::PORT)),
            (_, _, Some(_)) if self.show.link || self.show.midi_clock => t("Connected. The beat comes from Ableton Link or MIDI clock.").into(),
            (_, _, Some(bpm)) => tf!("Connected at {bpm:.0} bpm."),
            _ => t("Connected. The beat comes as soon as music plays.").into(),
        };
        ui.label(RichText::new(text).color(if s.problem.is_some() { ALERT } else { DIM }));
        ui.label(RichText::new(t("For a pad that switches a cue, use this action: os2l_button 'name of the cue'")).color(DIM));
        match &s.last {
            Some(Ok(done)) => {
                let done = look::outcome(done);
                ui.label(RichText::new(tf!("Last button: {done}")).color(DIM));
            }
            Some(Err(e)) => {
                let e = say(e);
                ui.label(RichText::new(tf!("Last button: {e}")).color(ALERT));
            }
            None => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn system_messages_as_text() {
        assert_eq!(hex_bytes("F0 7e 7F 06 01 f7"), Some(vec![0x7e, 0x7f, 6, 1]));
        assert_eq!(hex_bytes("7E7F0601").map(|b| hex_text(&b)), Some("7E 7F 06 01".into()));
        for bad in ["", "f0f7", "7", "80", "zz", "ä1"] {
            assert_eq!(hex_bytes(bad), None, "{bad}");
        }
    }
}
