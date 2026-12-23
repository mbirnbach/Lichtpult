//! What stands and hangs around the lights: the part of the Patch tab for it.

use super::*;
use super::patch::capital;
use lichtwerk_core::stage::{Picture, StageObject, Thing, THINGS};

impl App {
    /// The things on the plan, with what is being changed right now.
    pub fn scenery(&self) -> Vec<StageObject> {
        let draft = self.patch.object.as_ref();
        self.show.stage.iter().map(|o| draft.filter(|d| d.id == o.id).unwrap_or(o).clone()).collect()
    }

    /// Writes a changed thing into the show.
    pub fn flush_object(&mut self) {
        let Some(new) = self.patch.object.take() else { return };
        if self.show.stage.iter().find(|o| o.id == new.id).is_none_or(|o| *o == new) {
            return;
        }
        self.change_object(new);
    }

    pub fn change_object(&mut self, new: StageObject) {
        self.patch.object = None;
        let r = self.live.edit("Change the stage", |s| s.set_object(new));
        self.edited(r, "");
    }

    fn pick(&mut self, id: Option<Uuid>) {
        self.selected.clear();
        self.patch.form = None;
        self.patch.picked = id;
    }

    pub fn add_object(&mut self, kind: Thing, at: Option<(f64, f64)>) {
        self.flush();
        let mut picture = None;
        if kind == Thing::Picture {
            let Some(f) = rfd::FileDialog::new().add_filter(t("Pictures"), &["png", "jpg", "jpeg"]).pick_file() else { return };
            match std::fs::read(&f).map_err(|e| tf!("cannot read it: {e}")).and_then(crate::things::picture) {
                Ok(p) => picture = Some(p),
                Err(e) => return self.tell(capital(&say(&e)), true),
            }
        }
        let r = self.live.edit("Add to the stage", |s| {
            let id = s.add_object(kind, t(kind.name()), at)?;
            if let (Some((bytes, w, h)), Some(o)) = (picture, s.stage.iter_mut().find(|o| o.id == id)) {
                o.size = (120.0, (120.0 * h / w.max(1.0)).clamp(1.0, 5000.0));
                o.picture = Some(Picture(Arc::new(bytes)));
            }
            Ok(id)
        });
        if let Some(id) = self.edited(r, "") {
            self.pick(Some(id));
        }
    }

    pub fn copy_object(&mut self) {
        self.flush();
        let Some(id) = self.patch.picked else { return };
        let r = self.live.edit("Duplicate", |s| s.copy_object(id));
        if let Some(id) = self.edited(r, "") {
            self.pick(Some(id));
        }
    }

    pub fn remove_object(&mut self) {
        self.flush();
        let Some(id) = self.patch.picked.take() else { return };
        let r = self.live.edit("Remove from the stage", |s| s.remove_object(id));
        self.edited(r, t("Removed from the stage"));
    }

    pub fn nudge_object(&mut self, dx: f64, dy: f64) {
        self.flush();
        let Some(mut o) = self.show.stage.iter().find(|o| Some(o.id) == self.patch.picked).cloned() else { return };
        (o.x, o.y) = (o.x + dx, o.y + dy);
        self.change_object(o);
    }

    /// Everything on the stage, and a way to add more.
    pub fn stage_list(&mut self, ui: &mut Ui) {
        ui.add_space(10.0);
        ui.label(crate::theme::title(t("On the stage")));
        ui.label(RichText::new(t("Show where things are, so you and AI assistants know the room.")).color(DIM));
        let mut add = None;
        ui.menu_button(t("Add to the stage"), |ui| {
            for (kind, name, _) in THINGS {
                if ui.button(t(name)).clicked() {
                    add = Some(*kind);
                    ui.close();
                }
            }
        });
        if let Some(kind) = add {
            self.add_object(kind, None);
            return;
        }
        let mut hit = None;
        // The front ones first, like a stack seen from above.
        for o in self.show.stage.iter().rev() {
            ui.push_id(o.id, |ui| {
                if ui.selectable_label(false, o.name.lines().next().unwrap_or("")).clicked() {
                    hit = Some(o.id);
                }
            });
        }
        if hit.is_some() {
            self.pick(hit);
        }
    }

    pub fn object_form(&mut self, ui: &mut Ui) {
        let id = self.patch.picked.unwrap_or_default();
        if self.patch.object.as_ref().is_some_and(|d| d.id != id) {
            self.flush_object();
        }
        let Some(mut o) = self.patch.object.take().or_else(|| self.show.stage.iter().find(|o| o.id == id).cloned()) else {
            self.patch.picked = None;
            return;
        };
        let text = o.kind == Thing::Text;
        let label = if text { t("Words") } else { t("Thing name") };
        let field = if text { TextEdit::multiline(&mut o.name).desired_rows(2) } else { TextEdit::singleline(&mut o.name) };
        let r = ui.add(field.hint_text(if text { t("Text") } else { t("Name") }).desired_width(180.0));
        r.widget_info(|| WidgetInfo::labeled(if text { Role::MultilineTextInput } else { Role::TextInput }, true, label));
        if !text && o.kind != Thing::Picture {
            ComboBox::from_id_salt("thing").width(180.0).height(420.0).selected_text(t(o.kind.name())).show_ui(ui, |ui| {
                for (kind, name, _) in THINGS.iter().filter(|t| !matches!(t.0, Thing::Text | Thing::Picture)) {
                    ui.selectable_value(&mut o.kind, *kind, t(name));
                }
            });
        }
        let size = |ui: &mut Ui, label: &str, v: &mut f64| {
            let r = ui.add(DragValue::new(v).range(1.0..=5000.0).clamp_existing_to_range(false).speed(0.5).max_decimals(0));
            r.labelled_by(ui.label(label).id);
        };
        ui.horizontal(|ui| {
            if text {
                size(ui, t("Size"), &mut o.size.1);
            } else {
                size(ui, t("Width"), &mut o.size.0);
                size(ui, t("Depth"), &mut o.size.1);
            }
        });
        if !text {
            let mut on = o.height_m.is_some();
            ui.horizontal(|ui| {
                if ui.checkbox(&mut on, t("Height")).on_hover_text(t("Of its top above the floor. Helps AI assistants to know the room.")).changed() {
                    o.height_m = on.then_some(if o.kind == Thing::Truss { 4.0 } else { 1.0 });
                }
                if let Some(h) = &mut o.height_m {
                    ui.add(DragValue::new(h).range(0.0..=100.0).speed(0.05).max_decimals(2).suffix(" m"))
                        .widget_info(|| WidgetInfo::labeled(Role::SpinButton, true, t("Height in metres")));
                }
            });
        }
        ui.horizontal(|ui| {
            for (label, by) in [(k("Turn left"), 15.0), (k("Turn right"), -15.0)] {
                if ui.button(t(label)).clicked() {
                    o.rotation_deg = (o.rotation_deg + by).rem_euclid(360.0);
                }
            }
        });
        if o.kind == Thing::Picture {
            ui.horizontal(|ui| {
                let mut part = o.color.map_or(170, |c| c[3]) as f64 / 2.55;
                let r = ui.add(Slider::new(&mut part, 0.0..=100.0).suffix(" %").max_decimals(0));
                if r.labelled_by(ui.label(t("Strength")).id).changed() {
                    o.color = Some([255, 255, 255, (part * 2.55).round() as u8]);
                }
            });
        } else {
            let filled = !matches!(o.kind, Thing::Text | Thing::Line | Thing::Truss | Thing::Curtain | Thing::Audience | Thing::Screen);
            ui.horizontal(|ui| {
                crate::things::colors(ui, &mut o, filled);
            });
        }
        self.patch.object = Some(o);
        let order = ui.horizontal(|ui| (ui.button(t("To the front")).clicked(), ui.button(t("To the back")).clicked())).inner;
        if order.0 || order.1 {
            self.flush();
            let r = self.live.edit("Change the order", |s| s.raise_object(id, order.0));
            self.edited(r, "");
        }
        let (copy, remove) = ui.horizontal(|ui| (ui.button(t("Duplicate")).clicked(), ui.button(t("Remove")).clicked())).inner;
        if copy {
            self.copy_object();
        }
        if remove {
            self.remove_object();
        }
        ui.label(RichText::new(t("Drag it in the preview, or use the arrow keys. The white dots change its size and turn it.")).color(DIM));
        let busy = ui.input(|i| i.pointer.any_down()) || ui.ctx().egui_wants_keyboard_input();
        if !busy {
            self.flush_object();
        }
    }
}
