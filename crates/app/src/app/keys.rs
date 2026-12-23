//! Keys of the computer's keyboard that switch cues and more.

use super::*;
use lichtpult_core::midi::Shortcut;

/// How a key is called in the show, or `None` if it cannot be assigned.
fn name(key: Key, m: Modifiers) -> Option<String> {
    let taken = matches!(key, Key::Escape | Key::Tab | Key::Delete | Key::Backspace | Key::ArrowLeft | Key::ArrowRight | Key::ArrowUp | Key::ArrowDown);
    if taken || m.command || m.ctrl || m.mac_cmd {
        return None;
    }
    Some(format!("{}{}{}", if m.alt { "Alt+" } else { "" }, if m.shift { "Shift+" } else { "" }, key.name()))
}

/// Keys that went down in this frame.
fn downs(ctx: &Context) -> Vec<(Key, Modifiers)> {
    ctx.input(|i| i.events.iter().filter_map(|e| match e {
        Event::Key { key, pressed: true, repeat: false, modifiers, .. } => Some((*key, *modifiers)),
        _ => None,
    }).collect())
}

impl App {
    /// Lets go of keys that came up, also when another window takes them.
    pub fn keys_up(&mut self, ctx: &Context) {
        let (up, down): (Vec<_>, Vec<_>) = std::mem::take(&mut self.keys_down).into_iter()
            .partition(|k| ctx.input_for(k.1, |i| !i.focused || !i.key_down(k.0)));
        self.keys_down = down;
        for (_, _, job) in up {
            let _ = self.midi.key(&job, false);
        }
    }

    /// Does what the show has keys for. Returns the names of those used.
    pub fn shortcuts(&mut self, ctx: &Context) -> Vec<String> {
        let mut used = vec![];
        for (key, m) in downs(ctx) {
            // These also press a button that has the focus.
            if matches!(key, Key::Space | Key::Enter) && ctx.egui_wants_keyboard_input() {
                continue;
            }
            let Some(n) = name(key, m) else { continue };
            let show = self.show.clone();
            for k in show.keys.iter().filter(|k| k.key == n) {
                if let Err(e) = self.midi.key(&k.action, true) {
                    self.tell(e, true);
                }
                self.keys_down.push((key, ctx.viewport_id(), k.action.clone()));
                used.push(n.clone());
            }
        }
        used
    }

    /// The key pressed for a new assignment.
    pub fn learn_key(&mut self, ctx: &Context) {
        let Some((key, m)) = downs(ctx).into_iter().find(|k| k.0 != Key::Escape) else { return };
        let Some(job) = self.learning.clone() else { return };
        let Some(key) = name(key, m) else {
            return self.tell(t("This key has a job already. Take another, without Cmd or Ctrl.").into(), true);
        };
        match lichtpult_live::midi::shortcut(&self.show, job, key) {
            Ok(k) => {
                self.midi.learn(false);
                self.learning = None;
                self.flush();
                let done = tf!("Key {} controls {}", k.key, self.job_name(&k.action));
                let r = self.live.edit("Assign key", |s| {
                    s.bind_key(k);
                    Ok(())
                });
                self.edited(r, &done);
            }
            Err(e) => {
                let e = say(&e);
                self.tell(tf!("Not assigned: {e}"), true);
            }
        }
    }

    pub fn remove_key(&mut self, k: &Shortcut) {
        self.flush();
        let r = self.live.edit("Remove key", |s| {
            s.keys.retain(|x| x != k);
            Ok(())
        });
        self.edited(r, "");
    }

    /// The list of keys in the MIDI window.
    pub fn key_list(&mut self, ui: &mut Ui) {
        let show = self.show.clone();
        Grid::new("keys").num_columns(4).spacing([14.0, 5.0]).show(ui, |ui| {
            for (i, k) in show.keys.iter().enumerate() {
                let mut new = k.clone();
                ui.label(&k.key);
                ui.scope(|ui| {
                    ui.set_width(150.0);
                    ui.add(Label::new(self.job_name(&k.action)).truncate());
                });
                match &mut new.action {
                    Job::Cue { how, .. } | Job::Preset { how, .. } => midi::how_box(ui, ("key", i), how),
                    _ => drop(ui.label("")),
                }
                let x = crate::icons::cross(ui);
                x.widget_info(|| WidgetInfo::labeled(Role::Button, true, tf!("Remove key {}", k.key)));
                if x.clicked() {
                    self.remove_key(k);
                } else if new != *k {
                    let r = self.live.edit("Change key", |s| {
                        *s.keys.get_mut(i).ok_or(t("it is gone"))? = new;
                        Ok(())
                    });
                    self.edited(r, "");
                }
                ui.end_row();
            }
        });
    }
}
