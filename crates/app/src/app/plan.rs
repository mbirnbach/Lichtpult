//! The window for bringing a show up to date with a newer stage plan, and
//! writing one for other programs.

use super::{patch::capital, *};
use lichtwerk_ofl::{compare, Update, What};

pub struct Newer {
    update: Update,
    file: String,
    take: BTreeSet<What>,
}

fn named(what: What, n: usize) -> String {
    let some = |one: &str, more: &str| if n == 1 { one.to_string() } else { more.replace('#', &n.to_string()) };
    match what {
        What::New => some("Add 1 new light", "Add # new lights"),
        What::Address => some("New address for 1 light", "New addresses for # lights"),
        What::Type => some("Another type or mode for 1 light", "Another type or mode for # lights"),
        What::Place => some("Move 1 light on the plan", "Move # lights on the plan"),
        What::Name => some("Another name for 1 light", "Other names for # lights"),
        What::Stage => some("Update 1 thing on the stage", "Update # things on the stage"),
        What::Gone => some("Remove 1 light that is not in the plan", "Remove # lights that are not in the plan"),
        What::GoneStage => some("Remove 1 thing on the stage that is not in the plan", "Remove # things on the stage that are not in the plan"),
    }
}

impl App {
    pub fn choose_plan(&mut self) {
        if let Some(f) = rfd::FileDialog::new().add_filter("Stage plans (MVR)", &["mvr"]).pick_file() {
            self.update_from(&f);
        }
    }

    pub fn update_from(&mut self, file: &Path) {
        self.flush();
        let read = std::fs::read(file).map_err(|e| format!("Cannot read {}: {e}", file.display()));
        match read.and_then(|b| compare(&self.show, &b)) {
            Ok(u) if u.changes.is_empty() => self.tell("Your show is up to date with this plan".into(), false),
            Ok(update) => {
                let file = file.file_stem().unwrap_or_default().to_string_lossy().into_owned();
                self.newer = Some(Newer { update, file, take: What::ALL.into_iter().filter(|w| w.usual()).collect() });
            }
            Err(e) => self.tell(capital(&e), true),
        }
    }

    /// The answer at the top, or in a window if there is more to say.
    fn say(&mut self, done: String, more: Vec<String>) {
        self.tell(done.clone(), false);
        if !more.is_empty() {
            self.said = Some((done, more));
        }
    }

    pub fn plan_window(&mut self, ctx: &Context) {
        if let Some((done, more)) = self.said.take() {
            let mut ok = false;
            let r = crate::theme::modal(Id::unique("about the plan")).show(ctx, |ui| {
                ui.set_width(420.0);
                ui.label(crate::theme::title(&done));
                ScrollArea::vertical().max_height(300.0).show(ui, |ui| more.iter().for_each(|m| drop(ui.label(m))));
                ui.add_space(4.0);
                ok = ui.button("OK").clicked();
            });
            if !ok && !r.should_close() {
                self.said = Some((done, more));
            }
        }
        let Some(mut n) = self.newer.take() else { return };
        let (mut go, mut cancel) = (false, false);
        let r = crate::theme::modal(Id::unique("newer plan")).show(ctx, |ui| {
            ui.set_width(560.0);
            ui.label(crate::theme::title(format!("Update your show from {}", n.file)));
            ui.label(RichText::new("Presets, cues and everything else you made stay as they are.").color(DIM));
            ui.add_space(4.0);
            ScrollArea::vertical().id_salt("plan changes").max_height(380.0).show(ui, |ui| {
                ui.set_width(ui.available_width());
                if n.update.shared() == 0 && !self.show.fixtures.is_empty() {
                    ui.label(RichText::new("None of your lights are in this plan. Is it the right file?").color(ALERT));
                }
                for what in What::ALL {
                    let count = n.update.count(what);
                    if count == 0 {
                        continue;
                    }
                    let mut on = n.take.contains(&what);
                    if ui.checkbox(&mut on, named(what, count)).changed() {
                        if on { n.take.insert(what); } else { n.take.remove(&what); }
                    }
                    ui.push_id(what as usize, |ui| ui.indent("list", |ui| {
                        let list: Vec<&str> = n.update.changes.iter().filter(|c| c.what == what).map(|c| c.text.as_str()).collect();
                        // Long lists say how long they are.
                        let short = matches!(what, What::Place | What::Stage | What::GoneStage);
                        if short {
                            let shown = list[..list.len().min(20)].join(", ");
                            let more = if list.len() > 20 { format!(" and {} more", list.len() - 20) } else { String::new() };
                            ui.label(RichText::new(shown + &more).color(DIM));
                        } else {
                            list.iter().take(100).for_each(|t| drop(ui.label(RichText::new(*t).color(DIM))));
                            if list.len() > 100 {
                                ui.label(RichText::new(format!("and {} more", list.len() - 100)).color(DIM));
                            }
                        }
                    }));
                    if matches!(what, What::Gone) && on {
                        ui.label(RichText::new("They also go from your presets and effects.").color(ALERT));
                    }
                }
                for t in &n.update.notes {
                    ui.label(RichText::new(t).color(DIM));
                }
            });
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                let any = n.update.changes.iter().any(|c| n.take.contains(&c.what));
                go = ui.add_enabled(any, egui::Button::new("Update show")).clicked();
                cancel = ui.button("Cancel").clicked();
                ui.label(RichText::new("You can undo it.").color(DIM));
            });
        });
        if go {
            match self.live.edit("Update from a plan", |s| n.update.apply(s, &n.take)) {
                Ok(told) => {
                    self.refresh();
                    self.say("Your show is updated".into(), told);
                }
                Err(e) => {
                    self.tell(capital(&e), true);
                    self.newer = Some(n);
                }
            }
        } else if !cancel && !r.should_close() {
            self.newer = Some(n);
        }
    }

    pub fn write_plan(&mut self) {
        self.flush();
        if let Some(f) = rfd::FileDialog::new().add_filter("Stage plan (MVR)", &["mvr"]).set_file_name(format!("{}.mvr", self.show.name)).save_file() {
            self.write_plan_to(&f);
        }
    }

    pub fn write_plan_to(&mut self, file: &Path) {
        self.flush();
        let done = lichtwerk_ofl::mvr(&self.show).map_err(|e| capital(&e))
            .and_then(|(b, notes)| std::fs::write(file, b).map(|_| notes).map_err(|e| format!("Not written: {e}")));
        match done {
            Ok(notes) => {
                let name = file.file_name().unwrap_or_default().to_string_lossy().into_owned();
                self.say(format!("Wrote {name}"), notes);
            }
            Err(e) => self.tell(e, true),
        }
    }
}
