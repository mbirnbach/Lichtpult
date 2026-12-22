//! MIDI in the app: assign a control to something, and the list of all assignments.

use super::*;
use lichtwerk_core::midi::{Action as Job, Binding, Control, How, LIVE_TRIGGERS};
use lichtwerk_live::midi::{binding, describe, OWN_INPUT};

impl App {
    fn job_name(&self, j: &Job) -> String {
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
            Job::Tap => "Tap the beat".into(),
            Job::Master => "Master".into(),
        }
    }

    /// Entries for the context menu of anything a controller can operate.
    pub fn midi_menu(&mut self, ui: &mut Ui, job: Job) {
        if ui.button("Assign MIDI control").clicked() {
            self.midi.learn(true);
            self.learning = Some(job.clone());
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
        let mut cancel = false;
        let r = Modal::new(Id::unique("learn")).show(ctx, |ui| {
            ui.set_width(320.0);
            ui.strong(format!("Assign a control to \"{}\"", self.job_name(&job)));
            ui.label("Press a button or move a fader on your MIDI controller.");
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
        egui::Window::new("MIDI").open(&mut open).resizable(false).default_width(520.0).show(ctx, |ui| {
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
            ui.separator();
            ui.strong("Controls");
            let show = self.show.clone();
            let (clips, own): (Vec<_>, Vec<_>) = show.midi.iter().enumerate().partition(|(_, b)| b.control.channel() == LIVE_TRIGGERS);
            if own.is_empty() {
                ui.label(RichText::new("Right-click a cue, preset, page, the master or a button like Blackout to assign one.").color(DIM));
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
        });
        self.midi_open = open;
    }

    fn assignments(&mut self, ui: &mut Ui, id: &str, list: &[(usize, &Binding)]) {
        Grid::new(id).num_columns(4).spacing([14.0, 5.0]).show(ui, |ui| {
            for (i, b) in list {
                let mut new = (*b).clone();
                let what = ui.label(describe(&b.control));
                if let Some(input) = &b.input {
                    what.on_hover_text(input);
                }
                ui.scope(|ui| {
                    // A grid would squeeze a label that may be cut.
                    ui.set_width(150.0);
                    ui.add(Label::new(self.job_name(&b.action)).truncate());
                });
                match &mut new.action {
                    Job::Cue { how, .. } | Job::Preset { how, .. } => {
                        let name = |h: How| match h {
                            How::Toggle => "On and off",
                            How::Hold => "While held",
                            How::On => "On only",
                            How::Off => "Off only",
                        };
                        ComboBox::from_id_salt((id, i)).selected_text(name(*how)).width(100.0).show_ui(ui, |ui| {
                            for h in [How::Toggle, How::Hold, How::On, How::Off] {
                                ui.selectable_value(how, h, name(h));
                            }
                        });
                    }
                    a if a.is_level() && matches!(b.control, Control::Cc { .. }) => {
                        ui.checkbox(&mut new.steps, "Endless knob");
                    }
                    _ => {
                        ui.label("");
                    }
                }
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
