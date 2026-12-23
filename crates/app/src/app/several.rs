//! Several lights at once: groups, spreading values, copying, favourite colours.

use super::*;
use lichtpult_core::several::{Along, Order};
use serde_json::Value as Json;

/// A value being spread over the selected lights.
pub struct Spread {
    what: &'static str,
    along: Along,
    /// Place from 0 to 1, and a number or a colour.
    stops: Vec<(f64, Json)>,
    lights: BTreeSet<Uuid>,
}

/// What a click in a light's menu asks for.
#[derive(Clone, Copy, PartialEq)]
pub enum Ask { Copy, Paste, SameType, Group, Ungroup, Clear, InUse(Uuid, bool) }

fn color(v: &Json) -> Color32 {
    v.as_str().map_or(Color32::WHITE, hex)
}

fn text(c: Color32) -> Json {
    json!(format!("#{:02x}{:02x}{:02x}", c.r(), c.g(), c.b()))
}

impl App {
    /// The group that is selected as a whole.
    fn chosen_group(&self) -> Option<usize> {
        self.show.groups.iter().position(|g| g.lights.len() == self.selected.len() && g.lights.iter().all(|l| self.selected.contains(l)))
    }

    pub fn ask(&mut self, a: Ask) {
        match a {
            Ask::Copy => self.copy_values(),
            Ask::Paste => self.paste_values(),
            Ask::SameType => self.select_same_type(),
            Ask::Group => self.group_selected(),
            Ask::Ungroup => self.ungroup_selected(),
            Ask::InUse(l, on) => {
                // A light that is out of use cannot be selected everywhere.
                let ids = if self.selected.contains(&l) { self.selected.iter().copied().collect() } else { vec![l] };
                self.set_in_use(&ids, on);
            }
            Ask::Clear => self.run(Command::ClearFixtures { fixtures: self.selected.iter().map(|l| l.to_string()).collect(), leds: vec![] }),
        }
    }

    pub fn group_selected(&mut self) {
        self.flush();
        let ids: Vec<Uuid> = self.selected.iter().copied().collect();
        let r = self.live.edit("Group lights", |s| s.group_lights(&ids, "").map(|i| {
            // Lights whose names have nothing in common.
            if s.groups[i].name == "Group" {
                let _ = s.rename_group(i, t("Group"));
            }
            s.groups[i].name.clone()
        }));
        if let Some(name) = self.edited(r, "") {
            self.tell(tf!("Group \"{name}\": one click now selects all of it, a double click a single light"), false);
        }
    }

    pub fn ungroup_selected(&mut self) {
        self.flush();
        let ids: Vec<Uuid> = self.selected.iter().copied().filter(|l| self.show.group_of(*l).is_some()).collect();
        if ids.is_empty() {
            return self.tell(t("These lights are in no group").into(), false);
        }
        let r = self.live.edit("Ungroup lights", |s| {
            s.ungroup(&ids);
            Ok(())
        });
        self.edited(r, "");
    }

    pub fn select_same_type(&mut self) {
        let types: BTreeSet<Uuid> = self.show.fixtures.iter().filter(|f| self.selected.contains(&f.id)).map(|f| f.profile).collect();
        if types.is_empty() {
            return self.tell(t("Select a light first").into(), false);
        }
        self.selected = self.show.fixtures.iter().filter(|f| types.contains(&f.profile)).map(|f| f.id).collect();
        self.live.select(self.selected.iter().copied().collect());
    }

    pub fn copy_values(&mut self) {
        let show = self.show.clone();
        let Some(f) = show.fixtures.iter().find(|f| self.selected.contains(&f.id)) else {
            return self.tell(t("Select the light to copy from first").into(), false);
        };
        if let Some((mut look, beams)) = self.live.copy_light(f.id) {
            let effects = self.live.copy_effects(f.id);
            // What an effect changes is no fixed value.
            for p in effects.effects.iter().flat_map(|e| e.props()) {
                look.all.remove(&p);
                look.beams.values_mut().for_each(|b| drop(b.remove(&p)));
            }
            self.tell(tf!("Copied what {} does{}. Select other lights and paste.", f.name, if effects.effects.is_empty() { "" } else { t(", with its effects") }), false);
            self.copied = Some((look, beams, effects));
        }
    }

    pub fn paste_values(&mut self) {
        let Some((look, beams, effects)) = self.copied.clone() else {
            return self.tell(t("Copy the values of a light first").into(), false);
        };
        if self.selected.is_empty() {
            return self.tell(t("Select the lights to paste to first").into(), false);
        }
        let fixtures: Vec<Uuid> = self.selected.iter().copied().collect();
        if effects.effects.is_empty() {
            return self.run(Command::Paste { fixtures, look, beams });
        }
        // Effects live in presets, so these lights get one of their own.
        let lights = self.selected.clone();
        let r = self.live.edit("Paste effect", |s| s.add_copied(&effects, &effects.name, &lights));
        let Some(id) = self.edited(r, "") else { return };
        if !look.is_empty() {
            self.run(Command::Paste { fixtures: fixtures.clone(), look, beams });
        }
        // Values set by hand would hide the effect.
        let hide: Vec<Prop> = effects.effects.iter().flat_map(|e| e.props()).collect();
        self.live.release(&fixtures, &hide);
        self.run(Command::PresetOn { preset: id });
        self.seek.show(id);
        let name = self.show.presets.get(&id).map_or(String::new(), |p| p.name.clone());
        self.tell(tf!("These lights now run the new preset \"{name}\""), false);
    }

    /// Next to the tabs: what is selected, and what can be done with it.
    pub fn selection_bar(&mut self, ui: &mut Ui) {
        let n = self.selected.len();
        let count = match n {
            0 => t("No lights selected").to_string(),
            1 => t("1 light selected").to_string(),
            n => tf!("{n} lights selected"),
        };
        match self.chosen_group() {
            // A group goes by its name, which can be changed right here.
            Some(g) => {
                let id = Id::unique(("group name", g));
                let mut name = ui.data(|d| d.get_temp::<String>(id)).unwrap_or(self.show.groups[g].name.clone());
                let r = ui.add(TextEdit::singleline(&mut name).desired_width(110.0)).on_hover_text(t("Name of this group"));
                r.widget_info(|| WidgetInfo::labeled(Role::TextInput, true, t("Name of the group")));
                if r.has_focus() {
                    ui.data_mut(|d| d.insert_temp(id, name));
                } else if r.lost_focus() {
                    ui.data_mut(|d| d.remove::<String>(id));
                    if name != self.show.groups[g].name && !ui.input(|i| i.key_pressed(Key::Escape)) {
                        let r = self.live.edit("Rename group", |s| s.rename_group(g, &name));
                        self.edited(r, "");
                    }
                }
                ui.label(RichText::new(tf!("{n} lights")).color(DIM));
            }
            None => {
                ui.label(RichText::new(count).color(DIM));
            }
        }
        let groups = self.show.clone();
        ui.menu_button(t("Groups"), |ui| {
            for g in &groups.groups {
                if ui.button(&g.name).clicked() {
                    self.selected = g.lights.iter().copied().collect();
                    self.live.select(g.lights.clone());
                }
            }
            if !groups.groups.is_empty() {
                ui.separator();
            }
            if ui.add_enabled(n > 1, egui::Button::new(t("Group selected lights"))).clicked() {
                self.group_selected();
            }
            let any = self.selected.iter().any(|l| groups.group_of(*l).is_some());
            if ui.add_enabled(any, egui::Button::new(t("Ungroup"))).clicked() {
                self.ungroup_selected();
            }
        });
        if self.tab == Tab::Design && n > 0 {
            if ui.button(t("Copy")).on_hover_text(t("Take what this light does, to give it to others")).clicked() {
                self.copy_values();
            }
            if ui.add_enabled(self.copied.is_some(), egui::Button::new(t("Paste"))).clicked() {
                self.paste_values();
            }
            self.led_bar(ui);
            let on = self.spread.is_some();
            if ui.selectable_label(on, t("Spread")).on_hover_text(t("From one value at the first light to another at the last, such as a colour gradient or a fan of beams")).clicked() {
                self.leds = None;
                self.spread = if on { None } else { Some(Spread { what: "", along: Along::default(), stops: vec![], lights: BTreeSet::new() }) };
            }
        }
    }

    /// Starts from what the outer lights do now, so an earlier spread can be changed.
    fn stops_from_now(&self, what: &str, along: Along) -> Vec<(f64, Json)> {
        let Some(prop) = view::SPREADS.iter().find(|s| s.0 == what).map(|s| s.2.clone()) else { return vec![] };
        let lights: Vec<Uuid> = self.show.fixtures.iter()
            .filter(|f| self.selected.contains(&f.id) && view::controls(&self.show, f).get(what).is_some()).map(|f| f.id).collect();
        let mut places = self.show.along(&lights, along);
        places.sort_by(|a, b| a.2.total_cmp(&b.2));
        let at = |(id, beam, _): &(Uuid, Option<u16>, f64)| self.live.read(|e| {
            let p = e.resolved().get(id)?.get(beam.unwrap_or(0) as usize)?;
            if what == "color" { view::color_of(p).map(|c| json!(c)) } else { p.get(&prop)?.num().map(|n| json!(n)) }
        });
        let usual = || match what { "color" => json!("#ffffff"), "iris" | "white_to_color" => json!(1.0), "color_temperature" => json!(5600.0), _ => json!(0.0) };
        [(0.0, places.first()), (1.0, places.last())].map(|(t, p)| (t, p.and_then(at).unwrap_or_else(usual))).into()
    }

    /// Takes the place of the cards while a value is spread.
    pub fn spread_panel(&mut self, ui: &mut Ui) {
        let Some(mut s) = self.spread.take() else { return };
        let show = self.show.clone();
        let lights: Vec<&Fixture> = show.fixtures.iter().filter(|f| self.selected.contains(&f.id)).collect();
        let can: Vec<Json> = lights.iter().map(|f| view::controls(&show, f)).collect();
        let choices: Vec<_> = view::SPREADS.iter().filter(|x| can.iter().any(|c| c.get(x.0).is_some())).collect();
        let leds = lights.iter().any(|f| show.beam_count(f) > 1);
        if !leds && lights.len() < 2 {
            ui.centered_and_justified(|ui| ui.label(RichText::new(t("Select at least two lights to spread a value over them.")).color(DIM)));
            self.spread = Some(s);
            return;
        }
        let mut fresh = s.lights != self.selected;
        if fresh {
            s.along.each_led = leds && lights.len() == 1;
        }
        if !choices.iter().any(|c| c.0 == s.what) {
            s.what = choices.first().map_or("", |c| c.0);
            fresh = true;
        }
        let mut changed = false;
        ScrollArea::horizontal().id_salt("spread").auto_shrink(false).show(ui, |ui| ui.horizontal_top(|ui| {
            let h = (ui.available_height() - 6.0).max(120.0) - 16.0;
            panel(FRAME).show(ui, |ui| {
                ui.set_width(270.0);
                ui.set_height(h);
                ui.vertical(|ui| {
                    ui.label(crate::theme::title(t("What to spread")));
                    ui.horizontal_wrapped(|ui| {
                        for (key, label, _) in &choices {
                            if ui.selectable_label(s.what == *key, t(label)).clicked() && s.what != *key {
                                s.what = key;
                                fresh = true;
                            }
                        }
                    });
                });
            });
            let before = s.along;
            panel(FRAME).show(ui, |ui| {
                ui.set_width(230.0);
                ui.set_height(h);
                ui.vertical(|ui| {
                    ui.label(crate::theme::title(t("From which light to which")));
                    for (o, label) in [(Order::LeftToRight, k("Left to right")), (Order::TopToBottom, k("Top to bottom")), (Order::Name, k("By name")), (Order::Address, k("By address"))] {
                        ui.radio_value(&mut s.along.order, o, t(label));
                    }
                    ui.add_space(4.0);
                    ui.checkbox(&mut s.along.mirror, t("Outside to middle"));
                    ui.checkbox(&mut s.along.reverse, t("The other way round"));
                    ui.add_enabled_ui(matches!(s.along.order, Order::LeftToRight | Order::TopToBottom), |ui| {
                        ui.checkbox(&mut s.along.by_distance, t("Mind the gaps between lights")).on_hover_text(t("Lights further apart differ more, instead of equal steps"));
                    });
                    if leds {
                        ui.checkbox(&mut s.along.each_led, t("Every LED by itself"));
                    }
                });
            });
            // Another order keeps the values.
            changed |= before != s.along && !fresh;
            if fresh {
                s.stops = self.stops_from_now(s.what, s.along);
            }
            // The widest range any of the lights has; the others go as far as they can.
            let ends = can.iter().filter_map(|c| c.get(s.what)).map(|c| (view::within(c, f64::MIN), view::within(c, f64::MAX)))
                .reduce(|a, b| (a.0.min(b.0), a.1.max(b.1))).unwrap_or((0.0, 1.0));
            let unit = match s.what { "pan" | "tilt" | "zoom" => "°", "color_temperature" => " K", _ => "" };
            panel(FRAME).show(ui, |ui| {
                ui.set_width(430.0);
                ui.set_height(h);
                ui.vertical(|ui| {
                    ui.label(crate::theme::title(t("Values")));
                    let last = s.stops.len().saturating_sub(1);
                    let mut gone = None;
                    for i in 0..s.stops.len() {
                        let name = if i == 0 { t("First").to_string() } else if i == last { t("Last").into() } else if last == 2 { t("Between").into() } else { tf!("Between {i}") };
                        ui.horizontal(|ui| {
                            ui.scope(|ui| {
                                ui.set_width(74.0);
                                ui.label(&name);
                            });
                            let v = &mut s.stops[i].1;
                            if s.what == "color" {
                                let c = color(v);
                                let mut c = [c.r(), c.g(), c.b()];
                                ui.spacing_mut().interact_size.x = 60.0;
                                let r = ui.color_edit_button_srgb(&mut c);
                                r.widget_info(|| WidgetInfo::labeled(Role::Button, true, tf!("{name} colour")));
                                if r.changed() {
                                    *v = text(Color32::from_rgb(c[0], c[1], c[2]));
                                    changed = true;
                                }
                            } else {
                                let mut n = v.as_f64().unwrap_or(0.0);
                                ui.spacing_mut().slider_width = 150.0;
                                let r = ui.add(Slider::new(&mut n, ends.0..=ends.1).suffix(unit).max_decimals(if ends.1 > 1.0 { 0 } else { 2 }));
                                r.widget_info(|| WidgetInfo::slider(true, n, tf!("{name} value")));
                                if r.changed() {
                                    *v = json!(n);
                                    changed = true;
                                }
                            }
                            if i > 0 && i < last {
                                let mut at = s.stops[i].0 * 100.0;
                                let (lo, hi) = (s.stops[i - 1].0 * 100.0, s.stops[i + 1].0 * 100.0);
                                if ui.add(DragValue::new(&mut at).range(lo..=hi).suffix(" %").max_decimals(0)).on_hover_text(t("How far along the lights")).changed() {
                                    s.stops[i].0 = at / 100.0;
                                    changed = true;
                                }
                                if crate::icons::cross(ui).clicked() {
                                    gone = Some(i);
                                }
                            }
                        });
                    }
                    if let Some(i) = gone {
                        s.stops.remove(i);
                        changed = true;
                    }
                    ui.horizontal(|ui| {
                        if s.stops.len() < 8 && ui.button(t("Add a value between")).clicked() {
                            let (a, b) = (&s.stops[last - 1], &s.stops[last]);
                            // It starts where the light is already, so nothing jumps.
                            let v = match (a.1.as_f64(), b.1.as_f64()) {
                                (Some(a), Some(b)) => json!((a + b) / 2.0),
                                _ => text(mix(color(&a.1), color(&b.1), 0.5)),
                            };
                            s.stops.insert(last, ((a.0 + b.0) / 2.0, v));
                        }
                        if ui.button(tx("Swap", "values")).on_hover_text(t("Turn the values round")).clicked() {
                            s.stops.reverse();
                            s.stops.iter_mut().for_each(|x| x.0 = 1.0 - x.0);
                            changed = true;
                        }
                    });
                    ui.add_space(6.0);
                    ui.label(RichText::new(t("The lights follow as you change something. Save the result as a preset or cue.")).color(DIM));
                });
            });
        }));
        s.lights = self.selected.clone();
        if changed {
            self.run(Command::Spread {
                fixtures: self.selected.iter().map(|l| l.to_string()).collect(), what: s.what.into(),
                values: s.stops.iter().map(|x| x.1.clone()).collect(), at: Some(s.stops.iter().map(|x| x.0).collect()), along: s.along,
            });
        }
        self.spread = Some(s);
    }

    /// Swatches below the colour picker.
    pub fn favorites(&mut self, ui: &mut Ui, now: &Props) {
        let show = self.show.clone();
        let (mut use_it, mut gone) = (None, None);
        ui.spacing_mut().item_spacing = vec2(3.0, 3.0);
        ui.horizontal_wrapped(|ui| {
            for (i, f) in show.favorites.iter().enumerate() {
                let c = view::color_of(f).map_or(Color32::WHITE, |c| hex(&c));
                let (r, k) = ui.allocate_exact_size(Vec2::splat(17.0), Sense::click());
                k.widget_info(|| WidgetInfo::labeled(Role::Button, true, tf!("Favourite {}", i + 1)));
                ui.painter().rect(r, 5, c, Stroke::new(if k.hovered() { 2.0 } else { 1.0 }, if k.hovered() { Color32::WHITE } else { DIM }), StrokeKind::Inside);
                if k.clicked() {
                    use_it = Some(f.clone());
                }
                k.context_menu(|ui| {
                    if ui.button(t("Remove")).clicked() {
                        gone = Some(i);
                    }
                });
            }
            let (r, k) = ui.allocate_exact_size(Vec2::splat(17.0), Sense::click());
            ui.painter().rect_filled(r, 5, if k.hovered() { ACCENT } else { KEY });
            ui.painter().text(r.center(), Align2::CENTER_CENTER, "+", FontId::proportional(14.0), TEXT);
            let k = k.on_hover_text(t("Keep this colour as a favourite"));
            k.widget_info(|| WidgetInfo::labeled(Role::Button, true, t("Add favourite")));
            if k.clicked() {
                // With everything that goes into it, also what is not used, so
                // that it looks the same whatever was set before.
                let mut new: Props = view::EMITTERS.iter().map(|e| (e.1.clone(), Value::Num(0.0))).collect();
                new.extend([(Prop::GreenSaturation, Value::Num(0.0)), (Prop::XfadeToColor, Value::Num(1.0))]);
                let keep: Vec<Prop> = new.keys().cloned().chain([Prop::ColorTemperature]).collect();
                new.extend(now.iter().filter(|(p, _)| keep.contains(p)).map(|(p, v)| (p.clone(), v.clone())));
                let c = view::color_of(now).and_then(|c| view::rgb(&c)).unwrap_or([1.0; 3]);
                new.insert(Prop::Color, Value::Rgb(c));
                let r = self.live.edit("Add favourite colour", |s| {
                    if s.favorites.contains(&new) {
                        return Err(t("this colour is a favourite already").into());
                    }
                    s.favorites.push(new);
                    Ok(())
                });
                self.edited(r, "");
            }
        });
        if let Some(i) = gone {
            let r = self.live.edit("Remove favourite colour", |s| {
                if i < s.favorites.len() {
                    s.favorites.remove(i);
                }
                Ok(())
            });
            self.edited(r, "");
        }
        let single = self.leds.as_ref().is_some_and(|l| !l.is_empty());
        if let Some(all) = use_it.as_ref().filter(|_| single) {
            let look = FixtureLook { all: all.clone(), beams: Default::default() };
            for (id, leds) in self.targets() {
                let Some(f) = show.fixtures.iter().find(|f| f.id == id) else { continue };
                let mut props = show.fit(&look, 1, f).all;
                // The rest belongs to the whole light and stays as it is.
                props.retain(|p, _| show.reach(f, p, &[0]).is_some());
                self.run(Command::SetProps { fixtures: vec![id], props, leds });
            }
        } else if let Some(all) = use_it {
            self.run(Command::Paste { fixtures: self.selected.iter().copied().collect(), look: FixtureLook { all, beams: Default::default() }, beams: 1 });
        }
    }

    /// Picks lights by the start of their name, as it is typed. True if the
    /// letters were for this, so that they do nothing else.
    pub fn pick_typed(&mut self, ctx: &Context, used: &[String]) -> bool {
        let turn = ctx.input_mut(|i| {
            if i.consume_key(Modifiers::CTRL | Modifiers::SHIFT, Key::Tab) { Some(false) } else { i.consume_key(Modifiers::CTRL, Key::Tab).then_some(true) }
        });
        if let Some(on) = turn {
            // egui also takes Ctrl+Shift+Tab for the control before, and a
            // control in focus would swallow all keys after this.
            ctx.memory_mut(|m| m.move_focus(FocusDirection::None));
            self.next_by_name(on);
            return true;
        }
        let new: String = ctx.input(|i| i.events.iter().filter_map(|e| match e { Event::Text(t) => Some(t.as_str()), _ => None }).collect());
        if new.trim().is_empty() || used.iter().any(|u| u.eq_ignore_ascii_case(&new)) {
            return false;
        }
        // After a pause a new name begins.
        let going = self.typed.1.is_some_and(|t| t.elapsed() < Duration::from_millis(1200));
        let longer = if going { format!("{}{new}", self.typed.0) } else { new.clone() };
        let mut hits = self.show.lights_typed(&longer);
        self.typed.0 = longer;
        if hits.is_empty() && !going {
            self.typed = (String::new(), None);
            return false;
        }
        self.typed.1 = Some(Instant::now());
        if hits.is_empty() {
            self.tell(tf!("No light is called \"{}\"", self.typed.0), false);
            return true;
        }
        self.selected = hits.iter().copied().collect();
        self.live.select(std::mem::take(&mut hits));
        true
    }

    /// The next or previous light by name.
    fn next_by_name(&mut self, on: bool) {
        let all = self.show.lights_by_name();
        let (n, at) = (all.len(), all.iter().position(|l| self.selected.contains(l)));
        if n == 0 {
            return;
        }
        let i = match at {
            Some(i) if on => (i + 1) % n,
            Some(i) => (i + n - 1) % n,
            None => if on { 0 } else { n - 1 },
        };
        self.selected = [all[i]].into();
        self.live.select(vec![all[i]]);
    }

    /// The nearest light in a direction becomes the selected one, or joins.
    pub fn step_selection(&mut self, x: f64, y: f64, join: bool) {
        let at = |f: &Fixture| f.placement.as_ref().map(|p| (p.x, p.y));
        let on: Vec<(f64, f64)> = self.show.fixtures.iter().filter(|f| self.selected.contains(&f.id)).filter_map(at).collect();
        // The outermost of the selected ones is where it goes on from.
        let Some(from) = on.into_iter().max_by(|a, b| (a.0 * x + a.1 * y).total_cmp(&(b.0 * x + b.1 * y))) else { return };
        let next = page::nearest(from, self.show.fixtures.iter().filter(|f| !self.selected.contains(&f.id)).filter_map(|f| Some((f.id, at(f)?))), (x, y));
        if let Some(id) = next {
            if !join {
                self.selected.clear();
            }
            self.selected.insert(id);
            self.live.select(self.selected.iter().copied().collect());
        }
    }
}
