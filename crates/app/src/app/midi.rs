//! MIDI in the app: assign a control to something, and the list of all assignments.

use super::*;
use egui::{containers::menu::{MenuButton, MenuConfig}, PopupCloseBehavior};
use lichtwerk_core::{midi::{Action as Job, Binding, Choice, Control, How, Message, Pick, DMX_INPUT, LIVE_TRIGGERS}, modify::MODIFIERS};
use lichtwerk_live::midi::{binding, describe, OWN_INPUT};

/// How a button or key switches something.
pub fn how_box(ui: &mut Ui, id: (&str, usize), how: &mut How) {
    let name = |h: How| match h {
        How::Toggle => t("On and off"),
        How::Hold => t("While held"),
        How::On => t("On only"),
        How::Off => t("Off only"),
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

/// The two messages that light a button, changed in one go once the mouse is let go.
fn own_light(ui: &mut Ui, b: &mut Binding) {
    let mut on = b.has_own_light();
    if ui.checkbox(&mut on, t("Own colours for this button")).on_hover_text(t("For controllers with coloured buttons")).changed() {
        let channel = b.control.channel();
        let (a, z) = match b.control {
            Control::Cc { cc, .. } => (Message::Cc { channel, cc, value: 127 }, Message::Cc { channel, cc, value: 0 }),
            Control::Program { program, .. } => (Message::Program { channel, program }, Message::Program { channel, program }),
            Control::Note { note, .. } | Control::Clip { note, .. } => (Message::Note { channel, note, velocity: 127 }, Message::Note { channel, note, velocity: 0 }),
            Control::Pitch { .. } | Control::Dmx { .. } => return,
        };
        (b.lit, b.unlit) = if on { (Some(a), Some(z)) } else { (None, None) };
    }
    if !on {
        return;
    }
    let id = ui.scope_id().with("own light");
    let mut both = ui.data(|d| d.get_temp(id)).unwrap_or((b.lit.clone(), b.unlit.clone()));
    let mut from = ui.data(|d| d.get_temp(id.with("from"))).unwrap_or(both.clone());
    // Something else changed it meanwhile, such as undo.
    if from != (b.lit.clone(), b.unlit.clone()) {
        both = (b.lit.clone(), b.unlit.clone());
        from = both.clone();
    }
    Grid::new(id).num_columns(3).show(ui, |ui| {
        music::message(ui, (0, "lit"), t("While on"), &mut both.0);
        ui.end_row();
        music::message(ui, (1, "unlit"), t("While off"), &mut both.1);
        ui.end_row();
    });
    ui.label(RichText::new(t("Launchpad, APC and others have a colour for each velocity (vel). Their manual has the list.")).color(DIM));
    if ui.input(|i| i.pointer.any_down()) {
        ui.data_mut(|d| {
            d.insert_temp(id, both);
            d.insert_temp(id.with("from"), from);
        });
    } else {
        ui.data_mut(|d| d.remove::<(Option<Message>, Option<Message>)>(id));
        // With neither it would be the usual light again.
        if both != (None, None) {
            (b.lit, b.unlit) = both;
        }
    }
}

/// What is special about a control. Most need none of it.
fn options(ui: &mut Ui, b: &mut Binding, set: &str) {
    let stay = MenuConfig::new().close_behavior(PopupCloseBehavior::CloseOnClickOutside);
    let (r, _) = MenuButton::new(t("Options")).config(stay).ui(ui, |ui| {
        let level = b.action.is_level();
        let note = matches!(b.control, Control::Note { .. });
        if b.action != Job::Shift {
            ui.checkbox(&mut b.shift, t("Only with the Shift button held"));
        }
        if !set.is_empty() {
            let mut always = b.set.is_empty();
            if ui.checkbox(&mut always, t("In every control set")).changed() {
                b.set = if always { String::new() } else { set.into() };
            }
        }
        let dmx = matches!(b.control, Control::Dmx { .. });
        if !dmx {
            ui.checkbox(&mut b.feedback, if level { t("Move the fader on the controller") } else { t("Light the button on the controller") });
        }
        if !level && b.feedback && !dmx {
            own_light(ui, b);
        }
        if level {
            ui.checkbox(&mut b.inverted, t("Upside down"));
            if matches!(b.control, Control::Cc { cc: 0..32, .. }) && !b.steps {
                ui.checkbox(&mut b.fine, t("Sends fine steps")).on_hover_text(t("For faders that send two controls, the second one 32 further on (14 bit)"));
            }
            if dmx {
                let [mut low, mut high] = b.range.unwrap_or([0, 255]).map(f64::from);
                slide(ui, &mut low, |v| Slider::new(v, 0.0..=254.0).max_decimals(0).text(t("Value at the bottom")));
                slide(ui, &mut high, |v| Slider::new(v, 1.0..=255.0).max_decimals(0).text(t("Value at the top")));
                let new = [low as u8, (high as u8).max(low as u8 + 1)];
                b.range = Some(new).filter(|r| *r != [0, 255]);
            }
            if b.steps {
                slide(ui, &mut b.speed, |v| Slider::new(v, 0.1..=25.0).logarithmic(true).max_decimals(1).text(t("Speed")));
            }
            if let Job::Tempo { low, high } = &mut b.action {
                slide(ui, low, |v| Slider::new(v, 20.0..=400.0).max_decimals(0).text(t("bpm at the bottom")));
                slide(ui, high, |v| Slider::new(v, 20.0..=400.0).max_decimals(0).text(t("bpm at the top")));
            }
        } else if note || matches!(b.control, Control::Cc { .. }) {
            ui.checkbox(&mut b.latch, t("Sends on and off in turn")).on_hover_text(t("For buttons that send only one message each time they are pressed"));
        }
        if let Job::ResetModifier { of: Some(_), start, .. } = &mut b.action {
            ui.checkbox(start, t("Back to its start value"));
        }
    });
    let name = tf!("Options for {}", say(&describe(&b.control)));
    r.widget_info(|| WidgetInfo::labeled(Role::Button, true, name.clone()));
}

impl App {
    pub fn job_name(&self, j: &Job) -> String {
        let cue = |c: &Uuid| self.show.cues.get(c).map_or(t("a cue that is gone").into(), |c| c.name.clone());
        match j {
            Job::Cue { cue: c, .. } => cue(c),
            Job::CueLevel { cue: c } => tf!("Level of {}", cue(c)),
            Job::Preset { preset, .. } => edit::preset_name(&self.show, preset),
            Job::Page { page } => tf!("Page {page}"),
            Job::CuelistNext => t("Next cue in the list").into(),
            Job::CuelistBack => t("Previous cue in the list").into(),
            Job::CuelistStartStop => t("Start or stop the cuelist").into(),
            Job::CuelistPause => t("Pause the cuelist").into(),
            Job::CuesOff => t("All cues off").into(),
            Job::Blackout => t("Blackout").into(),
            Job::Freeze => t("Freeze").into(),
            Job::Blind => t("Try out").into(),
            Job::Modifier { of, modifier } => {
                let owner = (0..self.show.pages.len()).flat_map(|p| view::sliders(&self.show, p)).find(|s| s.of.id == *of).map_or(String::new(), |s| if s.kind == "cuelist" { say(s.name) } else { s.name.into() });
                tf!("{} of {owner}", say(modifier.label()))
            }
            Job::Tap => t("Tap the beat").into(),
            Job::Shift => t("Shift button").into(),
            Job::PageStep { back } => if *back { t("Previous page") } else { t("Next page") }.into(),
            Job::Sync { downbeat } => if *downbeat { t("The bar begins now") } else { t("The beat is now") }.into(),
            Job::DoubleTempo => t("Double tempo").into(),
            Job::HalfTempo => t("Half tempo").into(),
            Job::Tempo { low, high } => tf!("Tempo from {low:.0} to {high:.0} bpm"),
            Job::Clear => t("Give lights back to the cues").into(),
            Job::PresetsOff { sequences } => if *sequences { t("All sequences off") } else { t("All presets off") }.into(),
            Job::FrameOff { frame } => tf!("{} off", self.frame_name(*frame)),
            Job::FrameStep { frame, back } => if *back { tf!("Previous cue in {}", self.frame_name(*frame)) } else { tf!("Next cue in {}", self.frame_name(*frame)) },
            Job::Everywhere { modifier } => tf!("{} of all cues on the page", say(modifier.label())),
            Job::ResetModifier { of: None, modifier, .. } => tf!("Reset {} of all cues on the page", say(modifier.label())),
            Job::ResetModifier { of: Some(of), modifier, .. } => tf!("Reset {}", self.job_name(&Job::Modifier { of: *of, modifier: *modifier })),
            Job::Property { property, .. } => tf!("{} of the lights", say(view::property_name(property))),
            Job::Choose { property, to, .. } => match (say(view::property_name(property)), to) {
                (p, Choice::Next) => tf!("Next: {p} of the lights"),
                (p, Choice::Back) => tf!("Previous: {p} of the lights"),
                (p, Choice::Number(n)) => tf!("{p} {n} of the lights"),
            },
            Job::ControlSet { name } => tf!("Control set {name}"),
            Job::ControlSetStep { back } => if *back { t("Previous control set") } else { t("Next control set") }.into(),
            Job::Select { what } => match what {
                Pick::All => t("Select all lights").into(),
                Pick::None => t("Select no light").into(),
                Pick::Next => t("Select the next light").into(),
                Pick::Back => t("Select the previous light").into(),
                Pick::These(l) => if l.len() == 1 { t("Select 1 light").into() } else { tf!("Select {} lights", l.len()) },
            },
            Job::Master => t("Master").into(),
            Job::Crossfade => t("Crossfade slider").into(),
        }
    }

    fn frame_name(&self, id: Uuid) -> String {
        self.show.pages.iter().flat_map(|p| &p.frames).find(|f| f.modifiers.id == id).map_or(t("a frame that is gone").into(), |f| f.name.clone())
    }

    /// Jobs that have no button of their own in the window.
    fn more_jobs(&mut self, ui: &mut Ui) {
        let (mut pick, mut choose) = (None, None);
        let mut item = |ui: &mut Ui, j: Job| {
            if ui.button(self.job_name(&j)).clicked() {
                pick = Some(j);
            }
        };
        if !self.show.midi.iter().any(|b| b.action == Job::Shift) {
            item(ui, Job::Shift);
        }
        ui.menu_button(t("Pages and presets"), |ui| {
            for j in [Job::PageStep { back: false }, Job::PageStep { back: true }, Job::CuesOff, Job::PresetsOff { sequences: false }, Job::PresetsOff { sequences: true }] {
                item(ui, j);
            }
        });
        let page = self.show.pages.get(self.live.page());
        let frames: Vec<(String, Uuid)> = page.into_iter().flat_map(|p| &p.frames).map(|f| (f.name.clone(), f.modifiers.id)).collect();
        if !frames.is_empty() {
            ui.menu_button(t("Frames"), |ui| for (name, frame) in frames {
                ui.menu_button(name, |ui| for j in [Job::FrameStep { frame, back: false }, Job::FrameStep { frame, back: true }, Job::FrameOff { frame }] {
                    item(ui, j);
                });
            });
        }
        ui.menu_button(t("Tempo"), |ui| {
            for j in [Job::Tap, Job::Sync { downbeat: false }, Job::Sync { downbeat: true }, Job::DoubleTempo, Job::HalfTempo, Job::Tempo { low: 60.0, high: 180.0 }] {
                item(ui, j);
            }
        });
        ui.menu_button(t("Choosing lights"), |ui| {
            for what in [Pick::All, Pick::None, Pick::Next, Pick::Back] {
                item(ui, Job::Select { what });
            }
            if !self.selected.is_empty() {
                item(ui, Job::Select { what: Pick::These(self.selected.iter().copied().collect()) });
            }
            item(ui, Job::Clear);
        });
        // Only what some light can do.
        let keys = view::fader_keys(&self.show, &self.selected);
        if !keys.is_empty() {
            ui.menu_button(t("Faders for the selected lights"), |ui| ScrollArea::vertical().max_height(420.0).show(ui, |ui| for key in &keys {
                item(ui, Job::Property { property: key.to_string(), lights: None });
            }));
        }
        let some: Vec<&str> = view::CHOICES.into_iter().filter(|k| keys.contains(k)).collect();
        if !some.is_empty() {
            ui.menu_button(t("Buttons for the selected lights"), |ui| for key in some {
                ui.menu_button(say(view::property_name(key)), |ui| ScrollArea::vertical().max_height(420.0).show(ui, |ui| {
                    let mut to = |ui: &mut Ui, name: &str, to| if ui.button(name).clicked() {
                        choose = Some(Job::Choose { property: key.into(), to, lights: None });
                    };
                    to(ui, tx("Next", "choice"), Choice::Next);
                    to(ui, tx("Previous", "choice"), Choice::Back);
                    for (i, name) in view::choice_names(&self.show, &self.selected, key).iter().enumerate() {
                        to(ui, &format!("{}. {}", i + 1, say(name)), Choice::Number(i + 1));
                    }
                }));
            });
        }
        if !self.show.midi_sets.is_empty() {
            ui.menu_button(t("Changing the control set"), |ui| {
                for j in [Job::ControlSetStep { back: false }, Job::ControlSetStep { back: true }] {
                    item(ui, j);
                }
                for name in &self.show.midi_sets {
                    item(ui, Job::ControlSet { name: name.clone() });
                }
            });
        }
        ui.menu_button(t("Sliders of all cues on the page"), |ui| for (modifier, ..) in MODIFIERS {
            item(ui, Job::Everywhere { modifier });
        });
        ui.menu_button(t("Reset sliders"), |ui| {
            for s in view::sliders(&self.show, self.live.page()) {
                for m in s.of.values.keys() {
                    item(ui, Job::ResetModifier { of: Some(s.of.id), modifier: *m, start: false });
                }
            }
            for (modifier, ..) in MODIFIERS {
                item(ui, Job::ResetModifier { of: None, modifier, start: false });
            }
        });
        if let Some(j) = pick.or(choose) {
            self.learn(j);
        }
    }

    /// The next control that is operated is for this.
    pub fn learn(&mut self, job: Job) {
        self.midi.learn(true);
        self.learning = Some(job);
    }

    /// Entries for the context menu of anything a controller can operate.
    pub fn midi_menu(&mut self, ui: &mut Ui, job: Job) {
        if ui.button(t("Assign MIDI or key")).clicked() {
            self.learn(job.clone());
        }
        if job.is_state() && ui.button(t("Send MIDI with this")).on_hover_text(t("Tells another program or device when this goes on or off")).clicked() {
            self.add_sending(job.clone());
        }
        if let Some(c) = job.cue().filter(|_| self.show.midi.iter().any(|b| matches!(b.control, Control::Clip { .. }))) {
            let out = self.show.no_clips.contains(&c);
            if ui.button(if out { t("Make a clip for Ableton again") } else { t("Make no clip for Ableton") }).clicked() && !self.refuse() {
                // All that are selected, if this is one of them.
                let cues = if self.editor.cues.contains(&c) { self.editor.cues.clone() } else { [c].into() };
                self.flush();
                let r = self.live.edit("Choose clips for Ableton", |s| {
                    if out {
                        s.no_clips.retain(|c| !cues.contains(c));
                    } else {
                        s.no_clips.extend(cues);
                    }
                    Ok(())
                });
                self.edited(r, t("This counts once you update the clips, under MIDI and keys"));
            }
        }
        let same = |a: &Job| match (a, &job) {
            (Job::Preset { preset: a, .. }, Job::Preset { preset: b, .. }) => a == b,
            (a, b) if b.cue().is_some() => a.cue() == b.cue(),
            (a, b) => a == b,
        };
        let show = self.show.clone();
        // The clips for Ableton stay; the list in the MIDI window has them.
        for b in show.midi.iter().filter(|b| same(&b.action) && b.control.channel() != LIVE_TRIGGERS) {
            if ui.button(tf!("Remove {}", say(&describe(&b.control)))).clicked() {
                self.unbind(b);
            }
        }
        for k in show.keys.iter().filter(|k| same(&k.action)) {
            if ui.button(tf!("Remove key {}", k.key)).clicked() {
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
            let what = say(&describe(&with.control));
            match binding(&self.show, job, with) {
                Ok(mut b) => {
                    if !b.action.is_for_all_sets() {
                        b.set = self.midi.control_set();
                    }
                    let done = tf!("{what} controls {}", self.job_name(&b.action));
                    let r = self.live.edit("Assign MIDI control", |s| {
                        s.bind(b);
                        Ok(())
                    });
                    self.edited(r, &done);
                }
                Err(e) => {
                    let e = say(&e);
                    self.tell(tf!("Not assigned: {e}"), true);
                }
            }
            return;
        }
        let slider = job.is_level() && job.cue().is_none();
        if !slider {
            self.learn_key(ctx);
        }
        let mut cancel = false;
        let r = crate::theme::modal(Id::unique("learn")).show(ctx, |ui| {
            ui.set_width(320.0);
            ui.label(crate::theme::title(tf!("Assign a control to \"{}\"", self.job_name(&job))));
            ui.label(match (slider, self.dmx_in.sources().is_empty()) {
                (true, true) => t("Move a fader or knob on your MIDI controller."),
                (true, false) => t("Move a fader or knob on your MIDI controller or lighting desk."),
                (false, true) => t("Press a key, or press a button or move a fader on your MIDI controller."),
                (false, false) => t("Press a key, or press a button or move a fader on your MIDI controller or lighting desk."),
            });
            let inputs = self.midi.status().inputs;
            let desks: Vec<String> = self.dmx_in.sources().iter().map(|s| s.name()).collect();
            let devices: Vec<&String> = inputs.iter().filter(|i| *i != OWN_INPUT).chain(&desks).collect();
            ui.label(RichText::new(if devices.is_empty() {
                t("No MIDI controller found. Plug one in; it is picked up by itself.").into()
            } else {
                tf!("Listening to {}", devices.iter().map(|s| s.as_str()).collect::<Vec<_>>().join(", "))
            }).color(DIM));
            cancel = ui.button(t("Cancel")).clicked();
        });
        if cancel || r.should_close() {
            self.midi.learn(false);
            self.learning = None;
        }
    }

    pub fn midi_window(&mut self, ctx: &Context) {
        let mut open = self.midi_open;
        egui::Window::new(t("MIDI and keys")).id(Id::unique("MIDI and keys")).open(&mut open).resizable(false).default_width(520.0).show(ctx, |ui| {
            let s = self.midi.status();
            ui.label(crate::theme::title(t("Inputs")));
            if let Some(p) = &s.problem {
                let p = say(p);
                ui.label(RichText::new(tf!("MIDI is not available: {p}")).color(ALERT));
            }
            if s.inputs.is_empty() {
                ui.label(t("No MIDI inputs found. New ones are picked up by themselves."));
            }
            for i in &s.inputs {
                ui.horizontal(|ui| {
                    ui.label(i);
                    if i == OWN_INPUT {
                        ui.label(RichText::new(t("for programs like Ableton Live")).color(DIM));
                    }
                });
            }
            ui.horizontal(|ui| {
                ui.label(RichText::new(match &s.last {
                Some((input, what, ago)) if *ago < 5.0 => {
                    let what = say(what);
                    if input == DMX_INPUT { tf!("Received: {what}") } else { tf!("Received: {what} from {input}") }
                }
                _ => t("Nothing received just now.").into(),
                }).color(DIM));
                if ui.button(t("Control log")).on_hover_text(t("Shows all that comes in, and what it does")).clicked() && !self.look.log {
                    self.toggle_log();
                }
            });
            let mut on = self.show.midi_clock;
            ui.horizontal(|ui| {
                if ui.checkbox(&mut on, t("Take the tempo from MIDI clock")).changed() {
                    let r = self.live.edit("Change MIDI clock", |s| {
                        s.midi_clock = on;
                        s.link &= !on;
                        Ok(())
                    });
                    self.edited(r, "");
                }
                if let Some(bpm) = s.clock {
                    ui.label(RichText::new(tf!("receiving {bpm:.0} bpm")).color(DIM));
                }
            });
            let mut on = self.show.timecode;
            ui.horizontal(|ui| {
                let r = ui.checkbox(&mut on, t("Let cuelists follow MIDI time code"));
                if r.on_hover_text(t("Cues with a time go on when a song or film gets there")).changed() {
                    let r = self.live.edit("Change time code", |s| {
                        s.timecode = on;
                        Ok(())
                    });
                    self.edited(r, "");
                }
                if let Some(p) = self.live.timecode() {
                    ui.label(RichText::new(tf!("receiving {}", timecode::written(p.at.floor()))).color(DIM));
                }
            });
            let show = self.show.clone();
            if !show.keys.is_empty() {
                ui.separator();
                ui.label(crate::theme::title(t("Keys")));
                self.key_list(ui);
            }
            ui.separator();
            ui.horizontal(|ui| {
                ui.label(crate::theme::title(tx("Controls", "assignments")));
                ui.menu_button(t("Add"), |ui| self.more_jobs(ui));
                self.control_sets(ui);
            });
            let set = self.midi.control_set();
            let ours = show.midi.iter().filter(|b| matches!(b.control, Control::Clip { .. })).count();
            let (clips, own): (Vec<_>, Vec<_>) = show.midi.iter().enumerate().filter(|(_, b)| !matches!(b.control, Control::Clip { .. })).filter(|(_, b)| b.counts_in(&set)).partition(|(_, b)| b.control.channel() == LIVE_TRIGGERS);
            if own.is_empty() {
                ui.label(RichText::new(t("Right-click a cue, preset, page, the master or a button like Blackout to assign a MIDI control or a key.")).color(DIM));
            }
            let open_clips = self.look.found.as_ref().filter(|f| f.1.elapsed() < Duration::from_millis(500) && f.0.control.channel() == LIVE_TRIGGERS).map(|_| true);
            ScrollArea::vertical().max_height(300.0).show(ui, |ui| {
                self.assignments(ui, "own", &own);
                if !clips.is_empty() {
                    CollapsingHeader::new(tf!("Live Triggers for Ableton Live ({})", clips.len())).open(open_clips).show(ui, |ui| {
                        ui.label(RichText::new(tf!("From your Lightkey project. In Ableton, send the track to \"{OWN_INPUT}\", channel {LIVE_TRIGGERS}.")).color(DIM));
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

    /// Which set of controls is in use, and what to do with them.
    fn control_sets(&mut self, ui: &mut Ui) {
        let (all, now) = (self.show.midi_sets.clone(), self.midi.control_set());
        if !all.is_empty() {
            let mut to = now.clone();
            let r = ComboBox::from_id_salt("control set").selected_text(&now).width(120.0).show_ui(ui, |ui| for s in &all {
                ui.selectable_value(&mut to, s.clone(), s);
            });
            r.response.widget_info(|| WidgetInfo::labeled(Role::ComboBox, true, t("Control set")));
            if to != now {
                self.midi.choose_set(Some(&to));
            }
        }
        let new = |like| (Naming::NewSet(like), String::new());
        let mut remove = false;
        ui.menu_button(t("Control sets"), |ui| {
            if ui.button(t("New control set")).on_hover_text(t("The same buttons and faders can do something else in each set")).clicked() {
                self.naming = Some(new(None));
            }
            if !self.show.midi.is_empty() && ui.button(t("Save as a file…")).on_hover_text(t("For another show, or to share")).clicked() {
                let name = if now.is_empty() { tx("Controls", "assignments") } else { &now };
                if let Some(f) = rfd::FileDialog::new().add_filter(t("Lichtwerk controls"), &["json"]).set_file_name(format!("{name}.controls.json")).save_file() {
                    self.write_controls(&f);
                }
            }
            if ui.button(t("Open from a file…")).clicked() && !self.refuse() {
                if let Some(f) = rfd::FileDialog::new().add_filter(t("Lichtwerk controls"), &["json"]).pick_file() {
                    self.read_controls(&f);
                }
            }
            if all.is_empty() {
                return;
            }
            if ui.button(tf!("New one like {now}")).clicked() {
                self.naming = Some(new(Some(now.clone())));
            }
            if ui.button(tf!("Rename {now}")).clicked() {
                self.naming = Some((Naming::RenameSet(now.clone()), now.clone()));
            }
            remove = all.len() > 1 && ui.button(tf!("Delete {now}")).clicked();
            let mut first = self.show.first_set() == now;
            if ui.add_enabled(!first, Checkbox::new(&mut first, t("The show opens with this one"))).changed() {
                let r = self.live.edit("Choose the first control set", |s| {
                    s.midi_set = now.clone();
                    Ok(())
                });
                self.edited(r, "");
            }
        });
        if remove {
            let r = self.live.edit("Delete control set", |s| s.remove_control_set(&now));
            self.edited(r, t("Control set deleted. Undo brings it back"));
        }
    }

    pub fn write_controls(&mut self, file: &Path) {
        self.flush();
        match std::fs::write(file, self.show.write_controls(&self.midi.control_set())) {
            Ok(()) => self.tell(t("Controls saved").into(), false),
            Err(e) => self.tell(tf!("Not saved: {e}"), true),
        }
    }

    pub fn read_controls(&mut self, file: &Path) {
        self.flush();
        let r = std::fs::read(file).map_err(|e| tf!("cannot read it: {e}"))
            .and_then(|b| self.live.edit("Add controls from a file", |s| s.read_controls(&b)));
        let said = match &r {
            Ok((name, 0)) => tf!("Added \"{name}\""),
            Ok((name, n)) => tf!("Added \"{name}\". Left out {n} for things this show does not have"),
            Err(_) => String::new(),
        };
        if let Some((name, _)) = self.edited(r, &said) {
            self.midi.choose_set(Some(&name));
        }
    }

    fn assignments(&mut self, ui: &mut Ui, id: &str, list: &[(usize, &Binding)]) {
        Grid::new(id).num_columns(5).spacing([14.0, 5.0]).show(ui, |ui| {
            for (i, b) in list {
                let mut new = (*b).clone();
                let found = self.look.found.as_ref().filter(|f| f.0 == **b && f.1.elapsed() < Duration::from_secs(5));
                let text = RichText::new(format!("{}{}", if b.shift { "Shift + " } else { "" }, say(&describe(&b.control))));
                let what = ui.label(if found.is_some() { text.color(MARK).strong() } else { text });
                if found.is_some_and(|f| f.1.elapsed() < Duration::from_millis(500)) {
                    what.scroll_to_me(Some(Align::Center));
                }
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
                        ui.checkbox(&mut new.steps, t("Endless knob"));
                    }
                    _ => {
                        ui.label("");
                    }
                }
                options(ui, &mut new, &self.midi.control_set());
                let x = crate::icons::cross(ui);
                x.widget_info(|| WidgetInfo::labeled(Role::Button, true, tf!("Remove {}", say(&describe(&b.control)))));
                if x.clicked() {
                    self.unbind(b);
                } else if new != **b {
                    let r = self.live.edit("Change MIDI control", |s| {
                        *s.midi.get_mut(*i).ok_or(t("it is gone"))? = new;
                        Ok(())
                    });
                    self.edited(r, "");
                }
                ui.end_row();
            }
        });
    }
}
