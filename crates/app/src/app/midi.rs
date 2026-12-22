//! MIDI in the app: assign a control to something, and the list of all assignments.

use super::*;
use egui::{containers::menu::{MenuButton, MenuConfig}, PopupCloseBehavior};
use lichtwerk_core::{midi::{Action as Job, Binding, Control, How, Pick, LIVE_TRIGGERS}, modify::MODIFIERS};
use lichtwerk_live::midi::{binding, describe, OWN_INPUT};

/// How a button or key switches something.
pub fn how_box(ui: &mut Ui, id: (&str, usize), how: &mut How) {
    let name = |h: How| match h {
        How::Toggle => "On and off",
        How::Hold => "While held",
        How::On => "On only",
        How::Off => "Off only",
    };
    ComboBox::from_id_salt(id).selected_text(name(*how)).width(100.0).show_ui(ui, |ui| {
        for h in [How::Toggle, How::Hold, How::On, How::Off] {
            ui.selectable_value(how, h, name(h));
        }
    });
}

/// A slider that changes the value once it is let go, so that this is one step to undo.
fn slide(ui: &mut Ui, value: &mut f64, slider: impl FnOnce(&mut f64) -> Slider<'_>) {
    let id = ui.next_auto_id().with("sliding");
    let mut v = ui.data(|d| d.get_temp(id)).unwrap_or(*value);
    if ui.add(slider(&mut v)).dragged() {
        ui.data_mut(|d| d.insert_temp(id, v));
    } else {
        ui.data_mut(|d| d.remove::<f64>(id));
        *value = v;
    }
}

/// What is special about a control. Most need none of it.
fn options(ui: &mut Ui, b: &mut Binding) {
    let stay = MenuConfig::new().close_behavior(PopupCloseBehavior::CloseOnClickOutside);
    let (r, _) = MenuButton::new("Options").config(stay).ui(ui, |ui| {
        let level = b.action.is_level();
        let note = matches!(b.control, Control::Note { .. });
        if b.action != Job::Shift {
            ui.checkbox(&mut b.shift, "Only with the Shift button held");
        }
        ui.checkbox(&mut b.feedback, if level { "Move the fader on the controller" } else { "Light the button on the controller" });
        if level {
            ui.checkbox(&mut b.inverted, "Upside down");
            if matches!(b.control, Control::Cc { cc: 0..32, .. }) && !b.steps {
                ui.checkbox(&mut b.fine, "Sends fine steps").on_hover_text("For faders that send two controls, the second one 32 further on (14 bit)");
            }
            if b.steps {
                slide(ui, &mut b.speed, |v| Slider::new(v, 0.1..=25.0).logarithmic(true).max_decimals(1).text("Speed"));
            }
            if let Job::Tempo { low, high } = &mut b.action {
                slide(ui, low, |v| Slider::new(v, 20.0..=400.0).max_decimals(0).text("bpm at the bottom"));
                slide(ui, high, |v| Slider::new(v, 20.0..=400.0).max_decimals(0).text("bpm at the top"));
            }
        } else if note || matches!(b.control, Control::Cc { .. }) {
            ui.checkbox(&mut b.latch, "Sends on and off in turn").on_hover_text("For buttons that send only one message each time they are pressed");
        }
        if let Job::ResetModifier { of: Some(_), start, .. } = &mut b.action {
            ui.checkbox(start, "Back to its start value");
        }
    });
    let name = format!("Options for {}", describe(&b.control));
    r.widget_info(|| WidgetInfo::labeled(Role::Button, true, name.clone()));
}

impl App {
    pub fn job_name(&self, j: &Job) -> String {
        let cue = |c: &Uuid| self.show.cues.get(c).map_or("a cue that is gone".into(), |c| c.name.clone());
        match j {
            Job::Cue { cue: c, .. } => cue(c),
            Job::CueLevel { cue: c } => format!("Level of {}", cue(c)),
            Job::Preset { preset, .. } => edit::preset_name(&self.show, preset),
            Job::Page { page } => format!("Page {page}"),
            Job::CuelistNext => "Next cue in the list".into(),
            Job::CuelistBack => "Previous cue in the list".into(),
            Job::CuelistStartStop => "Start or stop the cuelist".into(),
            Job::CuelistPause => "Pause the cuelist".into(),
            Job::CuesOff => "All cues off".into(),
            Job::Blackout => "Blackout".into(),
            Job::Freeze => "Freeze".into(),
            Job::Blind => "Try out".into(),
            Job::Modifier { of, modifier } => {
                let owner = (0..self.show.pages.len()).flat_map(|p| view::sliders(&self.show, p)).find(|s| s.of.id == *of).map_or("", |s| s.name);
                format!("{} of {owner}", modifier.label())
            }
            Job::Tap => "Tap the beat".into(),
            Job::Shift => "Shift button".into(),
            Job::PageStep { back } => if *back { "Previous page" } else { "Next page" }.into(),
            Job::Sync { downbeat } => if *downbeat { "The bar begins now" } else { "The beat is now" }.into(),
            Job::DoubleTempo => "Double tempo".into(),
            Job::HalfTempo => "Half tempo".into(),
            Job::Tempo { low, high } => format!("Tempo from {low:.0} to {high:.0} bpm"),
            Job::Clear => "Give lights back to the cues".into(),
            Job::PresetsOff { sequences } => if *sequences { "All sequences off" } else { "All presets off" }.into(),
            Job::FrameOff { frame } => format!("{} off", self.frame_name(*frame)),
            Job::FrameStep { frame, back } => format!("{} cue in {}", if *back { "Previous" } else { "Next" }, self.frame_name(*frame)),
            Job::Everywhere { modifier } => format!("{} of all cues on the page", modifier.label()),
            Job::ResetModifier { of: None, modifier, .. } => format!("Reset {} of all cues on the page", modifier.label()),
            Job::ResetModifier { of: Some(of), modifier, .. } => format!("Reset {}", self.job_name(&Job::Modifier { of: *of, modifier: *modifier })),
            Job::Property { property, .. } => format!("{} of the lights", view::SPREADS.iter().find(|s| s.0 == property).map_or(property.as_str(), |s| s.1)),
            Job::Select { what } => match what {
                Pick::All => "Select all lights".into(),
                Pick::None => "Select no light".into(),
                Pick::Next => "Select the next light".into(),
                Pick::Back => "Select the previous light".into(),
                Pick::These(l) => format!("Select {} light{}", l.len(), if l.len() == 1 { "" } else { "s" }),
            },
            Job::Master => "Master".into(),
            Job::Crossfade => "Crossfade slider".into(),
        }
    }

    fn frame_name(&self, id: Uuid) -> String {
        self.show.pages.iter().flat_map(|p| &p.frames).find(|f| f.modifiers.id == id).map_or("a frame that is gone".into(), |f| f.name.clone())
    }

    /// Jobs that have no button of their own in the window.
    fn more_jobs(&mut self, ui: &mut Ui) {
        let mut pick = None;
        let mut item = |ui: &mut Ui, j: Job| {
            if ui.button(self.job_name(&j)).clicked() {
                pick = Some(j);
            }
        };
        if !self.show.midi.iter().any(|b| b.action == Job::Shift) {
            item(ui, Job::Shift);
        }
        ui.menu_button("Pages and presets", |ui| {
            for j in [Job::PageStep { back: false }, Job::PageStep { back: true }, Job::CuesOff, Job::PresetsOff { sequences: false }, Job::PresetsOff { sequences: true }] {
                item(ui, j);
            }
        });
        let page = self.show.pages.get(self.live.page());
        let frames: Vec<(String, Uuid)> = page.into_iter().flat_map(|p| &p.frames).map(|f| (f.name.clone(), f.modifiers.id)).collect();
        if !frames.is_empty() {
            ui.menu_button("Frames", |ui| for (name, frame) in frames {
                ui.menu_button(name, |ui| for j in [Job::FrameStep { frame, back: false }, Job::FrameStep { frame, back: true }, Job::FrameOff { frame }] {
                    item(ui, j);
                });
            });
        }
        ui.menu_button("Tempo", |ui| {
            for j in [Job::Tap, Job::Sync { downbeat: false }, Job::Sync { downbeat: true }, Job::DoubleTempo, Job::HalfTempo, Job::Tempo { low: 60.0, high: 180.0 }] {
                item(ui, j);
            }
        });
        ui.menu_button("Choosing lights", |ui| {
            for what in [Pick::All, Pick::None, Pick::Next, Pick::Back] {
                item(ui, Job::Select { what });
            }
            if !self.selected.is_empty() {
                item(ui, Job::Select { what: Pick::These(self.selected.iter().copied().collect()) });
            }
            item(ui, Job::Clear);
            ui.menu_button("Fader for the selected lights", |ui| for (key, ..) in view::SPREADS.iter().filter(|s| s.0 != "color") {
                item(ui, Job::Property { property: key.to_string(), lights: None });
            });
        });
        ui.menu_button("Sliders of all cues on the page", |ui| for (modifier, ..) in MODIFIERS {
            item(ui, Job::Everywhere { modifier });
        });
        ui.menu_button("Reset sliders", |ui| {
            for s in view::sliders(&self.show, self.live.page()) {
                for m in s.of.values.keys() {
                    item(ui, Job::ResetModifier { of: Some(s.of.id), modifier: *m, start: false });
                }
            }
            for (modifier, ..) in MODIFIERS {
                item(ui, Job::ResetModifier { of: None, modifier, start: false });
            }
        });
        if let Some(j) = pick {
            self.midi.learn(true);
            self.learning = Some(j);
        }
    }

    /// Entries for the context menu of anything a controller can operate.
    pub fn midi_menu(&mut self, ui: &mut Ui, job: Job) {
        if ui.button("Assign MIDI or key").clicked() {
            self.midi.learn(true);
            self.learning = Some(job.clone());
        }
        if job.is_state() && ui.button("Send MIDI with this").on_hover_text("Tells another program or device when this goes on or off").clicked() {
            self.add_sending(job.clone());
        }
        let same = |a: &Job| match (a, &job) {
            (Job::Preset { preset: a, .. }, Job::Preset { preset: b, .. }) => a == b,
            (a, b) if b.cue().is_some() => a.cue() == b.cue(),
            (a, b) => a == b,
        };
        let show = self.show.clone();
        // The clips for Ableton stay; the list in the MIDI window has them.
        for b in show.midi.iter().filter(|b| same(&b.action) && b.control.channel() != LIVE_TRIGGERS) {
            if ui.button(format!("Remove {}", describe(&b.control))).clicked() {
                self.unbind(b);
            }
        }
        for k in show.keys.iter().filter(|k| same(&k.action)) {
            if ui.button(format!("Remove key {}", k.key)).clicked() {
                self.remove_key(k);
            }
        }
    }

    fn unbind(&mut self, b: &Binding) {
        self.flush();
        let r = self.live.edit("Remove MIDI control", |s| {
            s.midi.retain(|x| x != b);
            Ok(())
        });
        self.edited(r, "");
    }

    /// Waits for the user to operate a control.
    pub fn learn_window(&mut self, ctx: &Context) {
        let Some(job) = self.learning.clone() else { return };
        if let Some(with) = self.midi.learned() {
            self.learning = None;
            self.flush();
            let what = describe(&with.control);
            match binding(&self.show, job, with) {
                Ok(b) => {
                    let done = format!("{what} controls {}", self.job_name(&b.action));
                    let r = self.live.edit("Assign MIDI control", |s| {
                        s.bind(b);
                        Ok(())
                    });
                    self.edited(r, &done);
                }
                Err(e) => self.tell(format!("Not assigned: {e}"), true),
            }
            return;
        }
        let slider = job.is_level() && job.cue().is_none();
        if !slider {
            self.learn_key(ctx);
        }
        let mut cancel = false;
        let r = Modal::new(Id::unique("learn")).show(ctx, |ui| {
            ui.set_width(320.0);
            ui.strong(format!("Assign a control to \"{}\"", self.job_name(&job)));
            ui.label(if slider { "Move a fader or knob on your MIDI controller." } else { "Press a key, or press a button or move a fader on your MIDI controller." });
            let inputs = self.midi.status().inputs;
            let devices: Vec<&String> = inputs.iter().filter(|i| *i != OWN_INPUT).collect();
            ui.label(RichText::new(if devices.is_empty() {
                "No MIDI controller found. Plug one in; it is picked up by itself.".into()
            } else {
                format!("Listening to {}", devices.iter().map(|s| s.as_str()).collect::<Vec<_>>().join(", "))
            }).color(DIM));
            cancel = ui.button("Cancel").clicked();
        });
        if cancel || r.should_close() {
            self.midi.learn(false);
            self.learning = None;
        }
    }

    pub fn midi_window(&mut self, ctx: &Context) {
        let mut open = self.midi_open;
        egui::Window::new("MIDI and keys").open(&mut open).resizable(false).default_width(520.0).show(ctx, |ui| {
            let s = self.midi.status();
            ui.strong("Inputs");
            if let Some(p) = &s.problem {
                ui.label(RichText::new(format!("MIDI is not available: {p}")).color(ALERT));
            }
            if s.inputs.is_empty() {
                ui.label("No MIDI inputs found. New ones are picked up by themselves.");
            }
            for i in &s.inputs {
                ui.horizontal(|ui| {
                    ui.label(i);
                    if i == OWN_INPUT {
                        ui.label(RichText::new("for programs like Ableton Live").color(DIM));
                    }
                });
            }
            ui.label(RichText::new(match &s.last {
                Some((input, what, ago)) if *ago < 5.0 => format!("Received: {what} from {input}"),
                _ => "Nothing received just now.".into(),
            }).color(DIM));
            let mut on = self.show.midi_clock;
            ui.horizontal(|ui| {
                if ui.checkbox(&mut on, "Take the tempo from MIDI clock").changed() {
                    let r = self.live.edit("Change MIDI clock", |s| {
                        s.midi_clock = on;
                        s.link &= !on;
                        Ok(())
                    });
                    self.edited(r, "");
                }
                if let Some(bpm) = s.clock {
                    ui.label(RichText::new(format!("receiving {bpm:.0} bpm")).color(DIM));
                }
            });
            let show = self.show.clone();
            if !show.keys.is_empty() {
                ui.separator();
                ui.strong("Keys");
                self.key_list(ui);
            }
            ui.separator();
            ui.horizontal(|ui| {
                ui.strong("Controls");
                ui.menu_button("Add", |ui| self.more_jobs(ui));
            });
            let ours = show.midi.iter().filter(|b| matches!(b.control, Control::Clip { .. })).count();
            let (clips, own): (Vec<_>, Vec<_>) = show.midi.iter().enumerate().filter(|(_, b)| !matches!(b.control, Control::Clip { .. })).partition(|(_, b)| b.control.channel() == LIVE_TRIGGERS);
            if own.is_empty() {
                ui.label(RichText::new("Right-click a cue, preset, page, the master or a button like Blackout to assign a MIDI control or a key.").color(DIM));
            }
            ScrollArea::vertical().max_height(300.0).show(ui, |ui| {
                self.assignments(ui, "own", &own);
                if !clips.is_empty() {
                    CollapsingHeader::new(format!("Live Triggers for Ableton Live ({})", clips.len())).show(ui, |ui| {
                        ui.label(RichText::new(format!("From your Lightkey project. In Ableton, send the track to \"{OWN_INPUT}\", channel {LIVE_TRIGGERS}.")).color(DIM));
                        self.assignments(ui, "clips", &clips);
                    });
                }
            });
            ui.separator();
            self.clips(ui, ours);
            ui.separator();
            self.sendings(ui);
        });
        self.midi_open = open;
    }

    fn assignments(&mut self, ui: &mut Ui, id: &str, list: &[(usize, &Binding)]) {
        Grid::new(id).num_columns(5).spacing([14.0, 5.0]).show(ui, |ui| {
            for (i, b) in list {
                let mut new = (*b).clone();
                let what = ui.label(format!("{}{}", if b.shift { "Shift + " } else { "" }, describe(&b.control)));
                if let Some(input) = &b.input {
                    what.on_hover_text(input);
                }
                ui.scope(|ui| {
                    // A grid would squeeze a label that may be cut.
                    ui.set_width(150.0);
                    ui.add(Label::new(self.job_name(&b.action)).truncate());
                });
                match &mut new.action {
                    Job::Cue { how, .. } | Job::Preset { how, .. } => how_box(ui, (id, *i), how),
                    a if a.is_level() && matches!(b.control, Control::Cc { .. }) => {
                        ui.checkbox(&mut new.steps, "Endless knob");
                    }
                    _ => {
                        ui.label("");
                    }
                }
                options(ui, &mut new);
                let x = ui.small_button("Remove");
                x.widget_info(|| WidgetInfo::labeled(Role::Button, true, format!("Remove {}", describe(&b.control))));
                if x.clicked() {
                    self.unbind(b);
                } else if new != **b {
                    let r = self.live.edit("Change MIDI control", |s| {
                        *s.midi.get_mut(*i).ok_or("it is gone")? = new;
                        Ok(())
                    });
                    self.edited(r, "");
                }
                ui.end_row();
            }
        });
    }
}
