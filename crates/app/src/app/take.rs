//! The window for taking presets from another show, and the printed list of lights.

use super::{patch::capital, *};
use lichtwerk_core::take::{within, Pairs, Taken};

/// Of the two lists.
const HIGH: f32 = 420.0;

pub struct Take {
    from: Show,
    file: String,
    which: BTreeSet<Uuid>,
    /// For our lights the one over there.
    pairs: Pairs,
}

/// In a sentence.
fn told(t: &Taken) -> String {
    let presets = |n: usize| if n == 1 { "1 preset".to_string() } else { format!("{n} presets") };
    let mut all = vec![if t.presets == 0 { "Nothing new".into() } else { format!("Took {}", presets(t.presets)) }];
    if t.known > 0 {
        all.push(format!("{} {} here already", presets(t.known), if t.known == 1 { "was" } else { "were" }));
    }
    if t.empty > 0 {
        all.push(format!("{} would do nothing with your lights", presets(t.empty)));
    }
    if !t.lost.is_empty() {
        all.push(format!("Your lights can't do everything: {}", t.lost.iter().copied().collect::<Vec<_>>().join(", ")));
    }
    all.join(". ")
}

/// Opens a file with the program the system has for it.
pub fn open_file(path: &Path) -> std::io::Result<()> {
    let with = if cfg!(target_os = "macos") { "open" } else if cfg!(windows) { "explorer" } else { "xdg-open" };
    std::process::Command::new(with).arg(path).spawn().map(drop)
}

impl App {
    pub fn choose_source(&mut self) {
        if let Some(f) = rfd::FileDialog::new().add_filter("Shows and Lightkey projects", &["json", "lightkeyproj"]).pick_file() {
            self.take_from(&f);
        }
    }

    pub fn take_from(&mut self, file: &Path) {
        self.flush();
        if self.show.fixtures.is_empty() {
            return self.tell("Add your lights first, so that the presets have something to work with".into(), true);
        }
        match load(file) {
            Ok((from, _)) if from.presets.is_empty() => self.tell("There are no presets in this show".into(), true),
            Ok((from, _)) => {
                let file = file.file_stem().unwrap_or_default().to_string_lossy().into_owned();
                self.take = Some(Take { pairs: self.show.pair_lights(&from), which: from.presets.keys().copied().collect(), file, from });
            }
            Err(e) => self.tell(e, true),
        }
    }

    pub fn take_window(&mut self, ctx: &Context) {
        let Some(mut t) = self.take.take() else { return };
        let (mut go, mut cancel) = (false, false);
        let show = self.show.clone();
        let r = crate::theme::modal(Id::unique("take")).show(ctx, |ui| {
            ui.set_width(700.0);
            ui.label(crate::theme::title(format!("Take presets from {}", t.file)));
            ui.add_space(4.0);
            ui.horizontal_top(|ui| {
                ui.allocate_ui(vec2(270.0, HIGH), |ui| ui.vertical(|ui| {
                    ui.horizontal(|ui| {
                        ui.label("Presets");
                        if ui.small_button("All").clicked() {
                            t.which = t.from.presets.keys().copied().collect();
                        }
                        if ui.small_button("None").clicked() {
                            t.which.clear();
                        }
                    });
                    ScrollArea::vertical().id_salt("take presets").max_height(HIGH).min_scrolled_height(HIGH).auto_shrink([false, true]).show(ui, |ui| {
                        tree(ui, &t.from, &t.from.palette, &mut t.which);
                        let listed: BTreeSet<Uuid> = within(&t.from.palette).into_iter().collect();
                        for p in t.from.presets.keys().filter(|p| !listed.contains(p)) {
                            tick(ui, &t.from, *p, &mut t.which);
                        }
                    });
                }));
                ui.add_space(12.0);
                ui.allocate_ui(vec2(400.0, HIGH), |ui| ui.vertical(|ui| {
                    ui.label("Your lights, and whose part each one takes over");
                    ScrollArea::vertical().id_salt("take lights").max_height(HIGH).min_scrolled_height(HIGH).auto_shrink([false, true]).show(ui, |ui| {
                        let theirs = t.from.lights_by_name();
                        let about = |s: &Show, id: &Uuid| s.fixtures.iter().find(|f| f.id == *id)
                            .map_or("Nobody".into(), |f| match s.profiles.get(&f.profile) { Some(p) => format!("{}, {}", f.name, p.name), None => f.name.clone() });
                        for id in show.lights_by_name() {
                            ui.horizontal(|ui| {
                                ui.scope(|ui| {
                                    ui.set_width(170.0);
                                    ui.add(Label::new(about(&show, &id)).truncate());
                                });
                                let now = t.pairs.get(&id).copied();
                                let shown = now.map_or("Nobody".into(), |n| about(&t.from, &n));
                                let name = show.fixtures.iter().find(|f| f.id == id).map_or("", |f| &f.name);
                                let r = ComboBox::from_id_salt(("part", id)).width(190.0).truncate().selected_text(&shown).show_ui(ui, |ui| {
                                    if ui.selectable_label(now.is_none(), "Nobody").clicked() {
                                        t.pairs.remove(&id);
                                    }
                                    for o in &theirs {
                                        if ui.push_id(o, |ui| ui.selectable_label(now == Some(*o), about(&t.from, o))).inner.clicked() {
                                            t.pairs.insert(id, *o);
                                        }
                                    }
                                });
                                r.response.widget_info(|| WidgetInfo::labeled(Role::ComboBox, true, format!("Part of {name}")));
                            });
                        }
                    });
                }));
            });
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                let n = t.which.len();
                let label = if n == 1 { "Take 1 preset".into() } else { format!("Take {n} presets") };
                go = ui.add_enabled(n > 0 && !t.pairs.is_empty(), egui::Button::new(label)).clicked();
                cancel = ui.button("Cancel").clicked();
                ui.label(RichText::new("They are added at the end of the palette. The other show stays as it is.").color(DIM));
            });
        });
        if go {
            match self.live.edit("Take presets", |s| s.take_presets(&t.from, &t.which, &t.pairs)) {
                Ok(done) => {
                    self.refresh();
                    self.tell(told(&done), false);
                }
                Err(e) => {
                    self.tell(capital(&e), true);
                    self.take = Some(t);
                }
            }
        } else if !cancel && !r.should_close() {
            self.take = Some(t);
        }
    }

    /// Writes the list of lights into this folder.
    pub fn write_sheet(&mut self, dir: &Path) -> std::io::Result<PathBuf> {
        self.flush();
        let name: String = self.show.name.chars().map(|c| if c.is_alphanumeric() || " -_".contains(c) { c } else { '-' }).take(80).collect();
        let file = dir.join(format!("{} lights.pdf", name.trim()).trim_start());
        std::fs::write(&file, self.show.patch_sheet())?;
        Ok(file)
    }

    pub fn print_sheet(&mut self) {
        if self.show.fixtures.is_empty() {
            return self.tell("There are no lights to list yet".into(), true);
        }
        match self.write_sheet(&std::env::temp_dir()).and_then(|f| open_file(&f)) {
            Ok(()) => self.tell("The list opens in the program for PDF files, where you can print it".into(), false),
            Err(e) => self.tell(format!("The list cannot be opened: {e}"), true),
        }
    }
}

fn tick(ui: &mut Ui, from: &Show, p: Uuid, which: &mut BTreeSet<Uuid>) {
    let Some(preset) = from.presets.get(&p) else { return };
    let mut on = which.contains(&p);
    if ui.push_id(p, |ui| ui.checkbox(&mut on, &preset.name)).inner.changed() {
        if on { which.insert(p); } else { which.remove(&p); }
    }
}

fn tree(ui: &mut Ui, from: &Show, nodes: &[PaletteNode], which: &mut BTreeSet<Uuid>) {
    for (i, n) in nodes.iter().enumerate() {
        match n {
            PaletteNode::Preset(p) => tick(ui, from, *p, which),
            PaletteNode::Group { name, children, .. } => {
                let all = within(children);
                let mut on = !all.is_empty() && all.iter().all(|p| which.contains(p));
                if ui.push_id(i, |ui| ui.checkbox(&mut on, RichText::new(name).strong())).inner.changed() {
                    for p in all {
                        if on { which.insert(p); } else { which.remove(&p); }
                    }
                }
                ui.push_id(i, |ui| ui.indent("in", |ui| tree(ui, from, children, which)));
            }
        }
    }
}
