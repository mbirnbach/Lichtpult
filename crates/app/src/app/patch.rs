//! The Patch tab: which lights there are, their addresses and their places.

use super::*;
use lichtwerk_core::patch::{generic, NewLights, Part, LAST_UNIVERSE, PARTS};

const COLS: u32 = 32;
const LIBRARY: &str = "Library";
/// More are found by typing.
const LISTED: usize = 60;
const OUT_OF_USE: &str = "For lights that are broken or not there. They stay dark, but keep their places and presets.";
/// New places snap to steps of this size.
pub const STEP: f64 = 5.0;

/// The form for new lights.
pub struct Form {
    profile: Uuid,
    mode: usize,
    name: String,
    count: u16,
    pixels: u16,
    universe: u16,
    /// One-based, as on the light's display.
    address: u16,
    /// The user chose the address, so it stays.
    fixed: bool,
}

/// A light type described by hand.
struct Own {
    name: String,
    parts: Vec<Part>,
    per_pixel: bool,
    pan: f64,
    tilt: f64,
    problem: Option<String>,
}

/// Another type for the selected lights.
#[derive(Default)]
struct Swap {
    /// Type, mode and LEDs, once one is picked on the left.
    to: Option<(Profile, usize, u16)>,
    /// What it would mean, and for which show, lights and mode.
    means: Option<(Arc<Show>, Vec<Uuid>, usize, u16, Result<lichtwerk_core::swap::Swapped, String>)>,
}

#[derive(Default)]
pub struct Patch {
    pub form: Option<Form>,
    own: Option<Own>,
    swap: Option<Swap>,
    filter: String,
    /// Put the cursor into the search field.
    pub find: bool,
    /// Universe on the map; follows the form and the selection.
    universe: u16,
    /// Changes to the selected light, until a field is done.
    draft: Option<Fixture>,
    /// The thing on the stage that is picked, and changes to it.
    pub picked: Option<Uuid>,
    pub object: Option<lichtwerk_core::stage::StageObject>,
}

impl Patch {
    /// Another show is open.
    pub fn close(&mut self) {
        *self = Patch::default();
    }
}

type Types = Vec<(&'static str, Vec<Arc<Profile>>)>;

fn number(ui: &mut Ui, label: &str, v: &mut u16, range: std::ops::RangeInclusive<u16>) -> bool {
    ui.horizontal(|ui| {
        let r = ui.add(DragValue::new(v).range(range).clamp_existing_to_range(false).speed(0.1));
        let changed = r.changed();
        r.labelled_by(ui.label(label).id);
        changed
    }).inner
}

fn title(p: &Profile) -> String {
    if matches!(p.manufacturer.as_str(), "" | "Generic" | "Own") { p.name.clone() } else { format!("{} {}", p.manufacturer, p.name) }
}

impl App {
    /// Writes a changed light into the show.
    pub fn flush_light(&mut self) {
        let Some(new) = self.patch.draft.take() else { return };
        if self.show.fixtures.iter().find(|f| f.id == new.id).is_none_or(|f| *f == new) {
            return;
        }
        let r = self.live.edit("Change light", |s| s.set_light(new));
        self.edited(r, "");
    }

    pub fn move_lights(&mut self, places: &[(Uuid, f64, f64)]) {
        self.flush();
        let r = self.live.edit("Move lights", |s| s.place_lights(places));
        self.edited(r, "");
    }

    pub fn nudge_lights(&mut self, dx: f64, dy: f64) {
        let places: Vec<_> = self.show.fixtures.iter().filter(|f| self.selected.contains(&f.id))
            .filter_map(|f| f.placement.as_ref().map(|p| (f.id, p.x + dx, p.y + dy))).collect();
        if !places.is_empty() {
            self.move_lights(&places);
        }
    }

    pub fn remove_lights(&mut self) {
        self.flush();
        let ids: Vec<Uuid> = std::mem::take(&mut self.selected).into_iter().collect();
        if ids.is_empty() {
            return;
        }
        let what = if ids.len() == 1 { "Remove light".into() } else { format!("Remove {} lights", ids.len()) };
        let r = self.live.edit(&what, |s| {
            s.remove_lights(&ids);
            Ok(())
        });
        self.edited(r, if ids.len() == 1 { "Light removed" } else { "Lights removed" });
    }

    pub fn set_in_use(&mut self, ids: &[Uuid], on: bool) {
        self.flush();
        let r = self.live.edit(if on { "Use lights again" } else { "Take lights out of use" }, |s| {
            s.set_in_use(ids, on);
            Ok(())
        });
        self.edited(r, if on { "Back in use" } else { "Out of use. Click it in the Patch tab to change that" });
    }

    fn types(&self) -> Types {
        let lib = generic();
        let known = |p: &&Profile| !lib.iter().any(|g| g.id == p.id);
        let mine = self.show.profiles.values().filter(known).cloned().map(Arc::new).collect();
        let more = self.live.library().types().iter().filter(|p| !self.show.profiles.contains_key(&p.id)).cloned().collect();
        vec![("In this show", mine), (LIBRARY, more), ("Generic", lib.into_iter().map(Arc::new).collect())]
    }

    fn choose_type(&mut self, p: &Profile) {
        self.flush();
        let mode = (0..p.modes.len()).find(|m| p.lights_up(*m)).unwrap_or(0);
        if let Some(s) = self.patch.swap.as_mut().filter(|_| !self.selected.is_empty()) {
            let leds = self.show.fixtures.iter().find(|f| self.selected.contains(&f.id)).map_or(1, |f| f.pixels);
            *s = Swap { to: Some((p.clone(), mode, if p.per_pixel && leds < 2 { 60 } else { leds })), means: None };
            return;
        }
        self.selected.clear();
        self.patch.picked = None;
        self.patch.form = Some(Form {
            profile: p.id, mode, name: self.show.light_name(p), count: 1, pixels: if p.per_pixel { 60 } else { 1 },
            universe: 1, address: 1, fixed: false,
        });
    }

    pub fn patch_tab(&mut self, ui: &mut Ui) {
        let types = self.types();
        ui.spacing_mut().scroll = style::ScrollStyle::solid();
        Panel::left("types").exact_size(220.0).show_separator_line(false).frame(egui::Frame::NONE).show(ui, |ui| self.type_list(ui, &types));
        Panel::right("light").exact_size(270.0).show_separator_line(false).frame(egui::Frame::NONE.inner_margin(Margin { left: 10, ..Margin::ZERO })).show(ui, |ui| {
            ScrollArea::vertical().id_salt("light").auto_shrink(false).show(ui, |ui| {
                if self.selected.is_empty() {
                    self.patch.swap = None;
                }
                if !self.selected.is_empty() {
                    self.patch.form = None;
                    if self.patch.swap.is_some() { self.swap_form(ui) } else { self.light_form(ui) }
                } else if self.patch.picked.is_some() {
                    self.patch.form = None;
                    self.object_form(ui);
                } else {
                    self.add_form(ui, &types);
                }
            });
        });
        self.address_map(ui, &types);
        self.own_window(ui.ctx());
    }

    fn type_list(&mut self, ui: &mut Ui, types: &[(&str, Vec<Arc<Profile>>)]) {
        let r = ui.add(TextEdit::singleline(&mut self.patch.filter).hint_text("Find a light type").desired_width(200.0));
        r.widget_info(|| WidgetInfo::labeled(Role::TextInput, true, "Find a light type"));
        if std::mem::take(&mut self.patch.find) {
            r.request_focus();
        }
        let (mut hit, mut gone) = (None, None);
        let (mut any, mut more) = (false, false);
        let words = self.patch.filter.to_lowercase();
        let h = (ui.available_height() - 62.0).max(40.0);
        ScrollArea::vertical().id_salt("types").auto_shrink(false).max_height(h).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 1.0;
            ui.spacing_mut().interact_size.y = 20.0;
            for (group, list) in types {
                let list: Vec<&Profile> = list.iter().map(|p| &**p).filter(|p| {
                    let name = title(p).to_lowercase();
                    words.split_whitespace().all(|w| name.contains(w))
                }).collect();
                if list.is_empty() {
                    continue;
                }
                any = true;
                ui.label(RichText::new(*group).color(DIM));
                if *group == LIBRARY && words.trim().is_empty() && list.len() > LISTED {
                    // Nobody scrolls through hundreds of names.
                    ui.label(format!("{} lights. Type the maker or", list.len()));
                    ui.label("model above to find yours.");
                    continue;
                }
                for p in list.iter().take(LISTED) {
                    let on = self.patch.form.as_ref().is_some_and(|f| f.profile == p.id)
                        || self.patch.swap.as_ref().and_then(|s| s.to.as_ref()).is_some_and(|t| t.0.id == p.id);
                    let r = ui.selectable_label(on, title(p));
                    if r.clicked() {
                        hit = Some((*p).clone());
                    }
                    if *group == LIBRARY {
                        r.context_menu(|ui| {
                            if ui.button("Remove from library").clicked() {
                                gone = Some(p.id);
                                ui.close();
                            }
                        });
                    }
                }
                if list.len() > LISTED {
                    ui.label(RichText::new(format!("{} more, type to find them", list.len() - LISTED)).color(DIM));
                }
            }
            if !any {
                ui.label(RichText::new("No light with this name.").color(DIM));
                if self.live.library().types().is_empty() {
                    more = ui.button("Get more lights").clicked();
                } else {
                    ui.label(RichText::new("Try fewer words, or take a generic one with the same channels.").color(DIM));
                }
            }
        });
        if more {
            self.more_lights();
        }
        if let Some(p) = hit {
            self.choose_type(&p);
        }
        if let Some(id) = gone {
            let r = self.live.library().remove(id);
            match r {
                Ok(()) => self.tell("Removed from the library".into(), false),
                Err(e) => self.tell(capital(&e), true),
            }
            self.patch.form = None;
        }
        if ui.button("Describe your own").on_hover_text("List the channels as printed in the light's manual").clicked() {
            self.patch.own = Some(Own { name: String::new(), parts: vec![Part::new("dimmer")], per_pixel: false, pan: 540.0, tilt: 270.0, problem: None });
        }
        if ui.button("Import light types").on_hover_text("GDTF files from the maker's website, other light files you have, Lightkey projects or other Lichtwerk shows. You can also drop them on the window.").clicked() {
            if let Some(f) = rfd::FileDialog::new().add_filter("Light types and shows", &["gdtf", "json", "zip", "mvr", "lightkeyproj"]).pick_files() {
                self.take_types(&f);
            }
        }
    }

    /// Adds the light types of these files to the library.
    pub fn take_types(&mut self, files: &[PathBuf]) {
        if self.refuse() {
            return;
        }
        let (mut new, mut problems): (Vec<Profile>, Vec<String>) = (vec![], vec![]);
        for f in files {
            let found = if holds_types(f) {
                std::fs::read(f).map_err(|e| format!("cannot read it: {e}")).and_then(|b| lichtwerk_ofl::read(&b))
            } else {
                load(f).map(|(show, _)| lichtwerk_ofl::Found { types: show.profiles.into_values().collect(), problems: vec![] })
            };
            match found {
                Ok(found) => {
                    new.extend(found.types);
                    problems.extend(found.problems);
                }
                Err(e) => problems.push(format!("{}: {e}", f.file_name().unwrap_or_default().to_string_lossy())),
            }
        }
        let only = if let [p] = &new[..] { Some(p.clone()) } else { None };
        let added = self.live.library().add(new);
        let more = match problems.len() {
            0 => String::new(),
            1 => format!(". Could not read {}", problems[0]),
            n => format!(". Could not read {n} lights, the first is {}", problems[0]),
        };
        match added {
            Ok(n) => self.tell(match n {
                0 if !more.is_empty() => more.trim_start_matches(". ").into(),
                0 => "You already have these light types".into(),
                1 => format!("Added 1 light type{more}"),
                n => format!("Added {n} light types{more}"),
            }, !more.is_empty()),
            Err(e) => self.tell(capital(&e), true),
        }
        self.tab = Tab::Patch;
        // One light was picked on purpose, so go on with it.
        if let Some(p) = only {
            self.patch.filter.clear();
            self.choose_type(&p);
        }
    }

    /// Channels the form would use: universe, first, length, and what is wrong.
    fn wanted(&self, types: &[(&str, Vec<Arc<Profile>>)]) -> Option<(u16, u16, u32, Option<String>)> {
        let f = self.patch.form.as_ref()?;
        let p = types.iter().flat_map(|t| &t.1).find(|p| p.id == f.profile)?;
        let n = p.modes.get(f.mode)?.footprint as u32 * f.pixels.max(1) as u32 * f.count.max(1) as u32;
        let first = f.address.saturating_sub(1);
        Some((f.universe, first, n, self.show.address_problem(f.universe, first, n)))
    }

    fn add_form(&mut self, ui: &mut Ui, types: &[(&str, Vec<Arc<Profile>>)]) {
        let Some(mut f) = self.patch.form.take() else {
            ui.strong("Add lights");
            ui.label(RichText::new("Pick your light on the left.").color(DIM));
            if self.live.library().types().is_empty() {
                if ui.button("Get more lights").on_hover_text("Yours is not there? Download ready-made lights from many makers.").clicked() {
                    self.more_lights();
                }
            }
            ui.label(RichText::new("Then drag it in the preview to where it hangs. The bottom edge is the audience.").color(DIM));
            self.stage_list(ui);
            return;
        };
        let Some(p) = types.iter().flat_map(|t| &t.1).find(|p| p.id == f.profile).map(|p| (**p).clone()) else { return };
        ui.strong(title(&p));
        if p.modes.len() > 1 {
            ComboBox::from_id_salt("mode").width(240.0).selected_text(p.mode_label(f.mode)).show_ui(ui, |ui| {
                for i in 0..p.modes.len() {
                    ui.selectable_value(&mut f.mode, i, p.mode_label(i));
                }
            });
            ui.label(RichText::new("Pick the mode the light itself is set to.").color(DIM));
        } else {
            ui.label(RichText::new(p.mode_label(0)).color(DIM));
        }
        if !p.lights_up(f.mode) {
            ui.label(RichText::new("In this mode Lichtwerk can't set brightness or color. Pick another one if there is one.").color(ALERT));
        }
        if let Some(c) = &p.comments {
            ui.label(RichText::new("Notes on this light").color(DIM)).on_hover_text(c);
        }
        let r = ui.add(TextEdit::singleline(&mut f.name).hint_text("Name").desired_width(120.0));
        r.widget_info(|| WidgetInfo::labeled(Role::TextInput, true, "Name of the first light"));
        number(ui, "How many", &mut f.count, 1..=512);
        if p.per_pixel {
            number(ui, "LEDs each", &mut f.pixels, 1..=512);
        }
        if !f.fixed {
            let n = p.modes[f.mode].footprint as u32 * f.pixels as u32 * f.count as u32;
            let (u, a) = self.show.free_address(n);
            (f.universe, f.address) = (u, a + 1);
        }
        let moved = ui.horizontal(|ui| {
            number(ui, "Universe", &mut f.universe, 1..=LAST_UNIVERSE) | number(ui, "First address", &mut f.address, 1..=512)
        }).inner;
        f.fixed |= moved;
        self.patch.universe = f.universe;
        self.patch.form = Some(f);
        let Some((universe, address, n, problem)) = self.wanted(types) else { return };
        match &problem {
            Some(e) => ui.label(RichText::new(capital(e)).color(ALERT)),
            None => ui.label(RichText::new(format!("Channels {} to {}", address + 1, address as u32 + n)).color(DIM)),
        };
        let Some(f) = &self.patch.form else { return };
        let count = f.count;
        let label = if count == 1 { "Add light".into() } else { format!("Add {count} lights") };
        if ui.add_enabled(problem.is_none(), egui::Button::new(label)).clicked() {
            let new = NewLights { profile: p, mode: f.mode, name: f.name.clone(), count, pixels: f.pixels, universe, address };
            let r = self.live.edit("Add lights", |s| s.add_lights(new));
            if let Some(ids) = self.edited(r, if count == 1 { "Light added" } else { "Lights added" }) {
                self.patch.form = None;
                self.selected = ids.into_iter().collect();
            }
        }
    }

    fn light_form(&mut self, ui: &mut Ui) {
        if self.selected.len() > 1 {
            self.flush_light();
            ui.strong(format!("{} lights selected", self.selected.len()));
            ui.horizontal(|ui| {
                if ui.button("Line up").on_hover_text("In a row, evenly between the outermost two").clicked() {
                    self.line_up();
                }
                self.turn_buttons(ui);
            });
            ui.horizontal(|ui| {
                self.swap_button(ui);
                if ui.button("Remove lights").clicked() {
                    self.remove_lights();
                }
            });
            let ids: Vec<Uuid> = self.selected.iter().copied().collect();
            let off = self.show.fixtures.iter().filter(|f| ids.contains(&f.id)).all(|f| f.disabled);
            if ui.button(if off { "Use again" } else { "Take out of use" }).on_hover_text(OUT_OF_USE).clicked() {
                self.set_in_use(&ids, off);
            }
            ui.label(RichText::new("Drag them in the preview, or use the arrow keys.").color(DIM));
            return;
        }
        let id = self.selected.first().copied().unwrap_or_default();
        if self.patch.draft.as_ref().is_some_and(|d| d.id != id) {
            self.flush_light();
        }
        let show = self.show.clone();
        let Some(stored) = show.fixtures.iter().find(|f| f.id == id) else { return };
        if self.patch.draft.is_none() {
            self.patch.universe = stored.universe;
        }
        let mut f = self.patch.draft.take().unwrap_or_else(|| stored.clone());
        let r = ui.add(TextEdit::singleline(&mut f.name).hint_text("Name").desired_width(120.0));
        r.widget_info(|| WidgetInfo::labeled(Role::TextInput, true, "Light name"));
        if let Some(p) = show.profiles.get(&f.profile) {
            ui.label(RichText::new(title(p)).color(DIM));
            if p.modes.len() > 1 {
                ComboBox::from_id_salt("light mode").width(240.0).selected_text(p.mode_label(f.mode)).show_ui(ui, |ui| {
                    for i in 0..p.modes.len() {
                        ui.selectable_value(&mut f.mode, i, p.mode_label(i));
                    }
                });
            }
            if p.per_pixel {
                number(ui, "LEDs", &mut f.pixels, 1..=512);
            }
        }
        number(ui, "Universe", &mut f.universe, 1..=LAST_UNIVERSE);
        let mut address = f.address.saturating_add(1);
        if number(ui, "Address", &mut address, 1..=512) {
            f.address = address.max(1) - 1;
        }
        let head = view::has(&show, &f, |x| *x == Function::Pan);
        if let Some(p) = &mut f.placement {
            let mut on = p.height_m.is_some();
            ui.horizontal(|ui| {
                if ui.checkbox(&mut on, "Height").on_hover_text("Above the floor. Helps AI assistants to know the room.").changed() {
                    p.height_m = on.then_some(3.0);
                }
                if let Some(h) = &mut p.height_m {
                    ui.add(DragValue::new(h).range(0.0..=100.0).speed(0.05).max_decimals(2).suffix(" m"))
                        .widget_info(|| WidgetInfo::labeled(Role::SpinButton, true, "Height in metres"));
                }
            });
            if head {
                ui.checkbox(&mut p.pan_inverted, "Reverse pan");
            }
        }
        ui.checkbox(&mut f.ignores_master, "Ignore the master fader");
        ui.checkbox(&mut f.disabled, "Out of use").on_hover_text(OUT_OF_USE);
        let alike: BTreeSet<Uuid> = show.fixtures.iter().filter(|o| (o.profile, o.mode) == (stored.profile, stored.mode)).map(|o| o.id).collect();
        let turned = head || f.placement.as_ref().is_some_and(|p| !p.line.is_empty());
        self.patch.draft = Some(f);
        ui.horizontal(|ui| {
            if turned {
                self.turn_buttons(ui);
            }
            if ui.button("Remove light").clicked() {
                self.patch.draft = None;
                self.remove_lights();
            }
        });
        ui.horizontal(|ui| {
            self.swap_button(ui);
            if alike.len() > 1 && ui.button(format!("Select all {}", alike.len())).on_hover_text("All lights of this type").clicked() {
                self.flush_light();
                self.selected = alike;
            }
        });
        let busy = ui.input(|i| i.pointer.any_down()) || ui.ctx().egui_wants_keyboard_input();
        if !busy {
            self.flush_light();
        }
    }

    fn swap_button(&mut self, ui: &mut Ui) {
        if ui.button("Change type").on_hover_text("Another light hangs there? Places, presets and effects stay.").clicked() {
            self.flush();
            self.patch.swap = Some(Swap::default());
        }
    }

    fn swap_form(&mut self, ui: &mut Ui) {
        self.flush_light();
        let Some(mut s) = self.patch.swap.take() else { return };
        let ids: Vec<Uuid> = self.selected.iter().copied().collect();
        let which = match &ids[..] {
            [id] => self.show.fixtures.iter().find(|f| f.id == *id).map_or(String::new(), |f| f.name.clone()),
            _ => format!("{} lights", ids.len()),
        };
        ui.strong(format!("Change the type of {which}"));
        let mut go = false;
        if let Some((p, mode, leds)) = &mut s.to {
            ui.label(title(p));
            if p.modes.len() > 1 {
                ComboBox::from_id_salt("new mode").width(240.0).selected_text(p.mode_label(*mode)).show_ui(ui, |ui| {
                    for i in 0..p.modes.len() {
                        ui.selectable_value(mode, i, p.mode_label(i));
                    }
                });
                ui.label(RichText::new("Pick the mode the light itself is set to.").color(DIM));
            } else {
                ui.label(RichText::new(p.mode_label(0)).color(DIM));
            }
            if p.per_pixel {
                number(ui, "LEDs each", leds, 1..=512);
            }
            if !p.lights_up(*mode) {
                ui.label(RichText::new("In this mode Lichtwerk can't set brightness or color. Pick another one if there is one.").color(ALERT));
            }
            // Tried on a copy, so that nobody is surprised.
            if s.means.as_ref().is_none_or(|m| !Arc::ptr_eq(&m.0, &self.show) || (&m.1, m.2, m.3) != (&ids, *mode, *leds)) {
                let r = Show::clone(&self.show).change_type(&ids, p.clone(), *mode, *leds);
                s.means = Some((self.show.clone(), ids.clone(), *mode, *leds, r));
            }
            let r = s.means.as_ref().map(|m| &m.4);
            match r {
                Some(Ok(w)) => if let Some(n) = w.note() {
                    ui.label(n);
                },
                Some(Err(e)) => drop(ui.label(RichText::new(capital(e)).color(ALERT))),
                None => {}
            }
            go = ui.add_enabled(matches!(r, Some(Ok(_))), egui::Button::new("Change")).clicked();
        } else {
            ui.label(RichText::new("Pick the new type on the left. Places, presets and effects stay.").color(DIM));
        }
        if ui.button("Cancel").clicked() {
            return;
        }
        if let (true, Some((p, mode, leds))) = (go, &s.to) {
            let r = self.live.edit("Change light type", |show| show.change_type(&ids, p.clone(), *mode, *leds));
            if let Some(w) = self.edited(r, "Light type changed") {
                if let Some(f) = self.show.fixtures.iter().find(|f| w.moved.contains(&f.id)) {
                    self.patch.universe = f.universe;
                }
                return;
            }
        }
        self.patch.swap = Some(s);
    }

    fn turn_buttons(&mut self, ui: &mut Ui) {
        for (label, by) in [("Turn left", 15.0), ("Turn right", -15.0)] {
            if ui.button(label).clicked() {
                self.flush();
                let ids = self.selected.clone();
                let r = self.live.edit("Turn lights", |s| {
                    s.fixtures.iter_mut().filter(|f| ids.contains(&f.id)).filter_map(|f| f.placement.as_mut()).for_each(|p| p.turn(by));
                    Ok(())
                });
                self.edited(r, "");
            }
        }
    }

    /// Spreads the selected lights evenly between the two that are furthest apart.
    fn line_up(&mut self) {
        let mut at: Vec<(Uuid, f64, f64)> = self.show.fixtures.iter().filter(|f| self.selected.contains(&f.id))
            .filter_map(|f| f.placement.as_ref().map(|p| (f.id, p.x, p.y))).collect();
        let wide = |k: fn(&(Uuid, f64, f64)) -> f64| at.iter().map(k).fold(f64::MIN, f64::max) - at.iter().map(k).fold(f64::MAX, f64::min);
        let across = wide(|a| a.1) >= wide(|a| a.2);
        at.sort_by(|a, b| if across { a.1.total_cmp(&b.1) } else { a.2.total_cmp(&b.2) });
        let (Some(a), Some(b)) = (at.first().copied(), at.last().copied()) else { return };
        let n = (at.len() - 1).max(1) as f64;
        for (i, p) in at.iter_mut().enumerate() {
            let t = i as f64 / n;
            (p.1, p.2) = (a.1 + (b.1 - a.1) * t, a.2 + (b.2 - a.2) * t);
        }
        self.move_lights(&at);
    }

    /// All 512 channels of a universe and who has them.
    fn address_map(&mut self, ui: &mut Ui, types: &[(&str, Vec<Arc<Profile>>)]) {
        let show = self.show.clone();
        let mut all: Vec<u16> = show.universes.iter().map(|u| u.number).chain(self.patch.form.as_ref().map(|f| f.universe)).collect();
        all.sort();
        all.dedup();
        if !all.contains(&self.patch.universe) {
            self.patch.universe = all.first().copied().unwrap_or(1);
        }
        ui.horizontal(|ui| {
            if all.is_empty() {
                ui.label(RichText::new("Universe 1").color(DIM));
            }
            for u in all {
                if ui.selectable_label(self.patch.universe == u, format!("Universe {u}")).clicked() {
                    self.patch.universe = u;
                    if let Some(f) = &mut self.patch.form {
                        (f.universe, f.fixed) = (u, true);
                    }
                }
            }
            if let Some(p) = show.patch_problems().first() {
                ui.label(RichText::new(p).color(ALERT));
            }
        });
        let area = ui.available_rect_before_wrap();
        let cell = vec2((area.width() / COLS as f32).floor().max(6.0), ((area.height() - 4.0) / (512 / COLS) as f32).clamp(8.0, 30.0));
        let map = Rect::from_min_size(area.min, vec2(cell.x * COLS as f32, cell.y * (512 / COLS) as f32));
        let r = ui.interact(map, ui.scope_id().with("map"), Sense::click());
        r.widget_info(|| WidgetInfo::labeled(Role::Group, true, "Channels"));
        let p = ui.painter_at(area);
        p.rect_filled(map, 2, FRAME);
        let at = |c: u32| Rect::from_min_size(map.min + vec2((c % COLS) as f32 * cell.x, (c / COLS) as f32 * cell.y), cell);
        // A light can run over the end of a row.
        let rows = |from: u32, to: u32| {
            let to = to.min(512);
            (from / COLS..=to.saturating_sub(1) / COLS).filter_map(move |row| {
                let (a, b) = (from.max(row * COLS), to.min((row + 1) * COLS));
                (a < b).then(|| at(a).union(at(b - 1)).shrink(1.0))
            }).collect::<Vec<_>>()
        };
        for row in 0..512 / COLS {
            p.text(at(row * COLS).left_center() + vec2(3.0, 0.0), Align2::LEFT_CENTER, (row * COLS + 1).to_string(), FontId::proportional(9.0), KEY);
        }
        let u = self.patch.universe;
        for f in show.fixtures.iter().filter(|f| f.universe == u) {
            let on = self.selected.contains(&f.id);
            let (a, b) = (f.address as u32, f.address as u32 + show.footprint(f) as u32);
            for (i, r) in rows(a, b).into_iter().enumerate() {
                p.rect(r, 3, if on { Color32::from_rgb(120, 126, 220) } else { KEY }, if on { Stroke::new(1.5, MARK) } else { Stroke::NONE }, StrokeKind::Inside);
                if i == 0 {
                    p.with_clip_rect(r).text(r.left_center() + vec2(4.0, 0.0), Align2::LEFT_CENTER, &f.name, FontId::proportional(10.0), TEXT);
                }
            }
        }
        if let Some((universe, first, n, problem)) = self.wanted(types).filter(|w| w.0 == u) {
            debug_assert_eq!(universe, u);
            let c = if problem.is_some() { ALERT } else { MARK };
            for r in rows(first as u32, first as u32 + n) {
                p.rect(r, 3, c.gamma_multiply(0.25), Stroke::new(1.5, c), StrokeKind::Inside);
            }
        }
        let Some(pos) = r.hover_pos().filter(|q| map.contains(*q)) else { return };
        let q = (pos - map.min) / cell;
        let c = (q.y as u32 * COLS + (q.x as u32).min(COLS - 1)).min(511);
        let who = show.occupant(u, c, c + 1, None).map(|f| (f.id, f.name.clone()));
        if r.clicked() {
            match (&who, &mut self.patch.form) {
                (_, Some(f)) => (f.address, f.fixed) = (c as u16 + 1, true),
                (Some((id, _)), None) => {
                    self.flush();
                    self.selected = [*id].into();
                }
                _ => {}
            }
        }
        r.on_hover_text(who.map_or(format!("Channel {}, free", c + 1), |w| format!("Channel {}, {}", c + 1, w.1)));
    }

    fn own_window(&mut self, ctx: &Context) {
        let Some(mut own) = self.patch.own.take() else { return };
        let (mut cancel, mut done) = (false, None);
        let r = Modal::new(Id::unique("own")).show(ctx, |ui| {
            ui.set_width(380.0);
            ui.strong("Describe a light");
            ui.label(RichText::new("List its channels in the order of its manual, for the mode it is set to.").color(DIM));
            let name = ui.add(TextEdit::singleline(&mut own.name).hint_text("Name, such as Stage Par 64").desired_width(f32::INFINITY));
            name.widget_info(|| WidgetInfo::labeled(Role::TextInput, true, "Light type name"));
            if ui.memory(|m| m.focused().is_none()) {
                name.request_focus();
            }
            let mut gone = None;
            ScrollArea::vertical().max_height(300.0).show(ui, |ui| {
                for (i, part) in own.parts.iter_mut().enumerate() {
                    ui.horizontal(|ui| {
                        ui.add_sized([24.0, 20.0], Label::new(RichText::new((i + 1).to_string()).color(DIM)));
                        let label = PARTS.iter().find(|p| p.0 == part.kind).map_or("", |p| p.1);
                        ComboBox::from_id_salt(("part", i)).width(150.0).selected_text(label).show_ui(ui, |ui| {
                            for (k, l) in PARTS {
                                ui.selectable_value(&mut part.kind, k.to_string(), *l);
                            }
                        });
                        if part.kind == "fixed" {
                            ui.label("stays at");
                            ui.add(DragValue::new(&mut part.value));
                        }
                        if ui.small_button("Remove").clicked() {
                            gone = Some(i);
                        }
                    });
                }
            });
            if let Some(i) = gone {
                own.parts.remove(i);
            }
            if ui.button("Add channel").clicked() {
                // The next colour is the likeliest guess.
                let next = ["red", "green", "blue", "white"].iter().find(|k| !own.parts.iter().any(|p| p.kind == **k)).unwrap_or(&"fixed");
                own.parts.push(Part::new(next));
            }
            let has = |k: &str| own.parts.iter().any(|p| p.kind == k);
            for (k, label, v) in [("pan", "Pan range", &mut own.pan), ("tilt", "Tilt range", &mut own.tilt)] {
                if has(k) {
                    ui.horizontal(|ui| {
                        ui.add(DragValue::new(v).range(1.0..=1080.0).suffix("°"));
                        ui.label(label);
                    });
                }
            }
            ui.checkbox(&mut own.per_pixel, "LED strip: every LED has these channels");
            if let Some(e) = &own.problem {
                ui.label(RichText::new(capital(e)).color(ALERT));
            }
            ui.horizontal(|ui| {
                if ui.button("Use this light").clicked() {
                    match Profile::from_parts(&own.name, &own.parts, own.per_pixel, own.pan, own.tilt) {
                        Ok(p) => done = Some(p),
                        Err(e) => own.problem = Some(e),
                    }
                }
                cancel = ui.button("Cancel").clicked();
            });
        });
        if let Some(p) = done {
            if let Err(e) = self.live.library().add(vec![p.clone()]) {
                self.message = Some((capital(&e), true, Instant::now()));
            }
            self.choose_type(&p);
        } else if !cancel && !r.should_close() {
            self.patch.own = Some(own);
        }
    }

    pub fn describing(&self) -> bool {
        self.patch.own.is_some()
    }
}

pub fn capital(s: &str) -> String {
    let mut c = s.chars();
    c.next().map_or(String::new(), |f| f.to_uppercase().chain(c).collect())
}
