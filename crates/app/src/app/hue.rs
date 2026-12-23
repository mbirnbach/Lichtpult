//! Philips Hue: linking a bridge and taking its lights into the show.

use super::*;
use lichtpult_core::smart::{Hue, Kind, NewHue};
use lichtpult_hue::{api, Job, Link, Step};

#[derive(Default)]
pub struct HueWindow {
    pub open: bool,
    job: Option<Job>,
    address: String,
    /// Where the links are kept; None forgets them when the app closes.
    file: Option<PathBuf>,
}

fn can(kind: Kind) -> &'static str {
    match kind {
        Kind::Color => t("colour"),
        Kind::White { .. } => t("warm to cool white"),
        Kind::Dimmer => t("dimmable"),
        Kind::Plug => t("on and off"),
    }
}

fn new(bridge: &str, l: &api::Light) -> NewHue {
    NewHue { hue: Hue { bridge: bridge.into(), light: l.id.clone() }, name: l.name.clone(), kind: l.kind }
}

impl App {
    /// The bridges that were linked before.
    pub fn remember_bridges(&mut self, file: Option<PathBuf>) {
        let links = file.as_ref().map(|f| lichtpult_hue::read_links(f)).unwrap_or_default();
        self.live.set_bridges(links);
        self.hue.file = file;
    }

    fn set_bridges(&mut self, links: Vec<Link>) {
        if let Some(Err(e)) = self.hue.file.as_ref().map(|f| lichtpult_hue::write_links(f, &links)) {
            self.tell(tf!("The Hue Bridge works for now, but could not be remembered: {e}"), true);
        }
        self.live.set_bridges(links);
    }

    pub fn open_hue(&mut self) {
        if self.refuse() {
            return;
        }
        self.hue.open = true;
        self.live.look_for_hue_lights();
    }

    pub fn hue_window(&mut self, ctx: &Context) {
        let step = self.hue.job.as_ref().map(Job::step);
        if let Some(Step::Linked(link)) = &step {
            self.hue.job = None;
            let mut links: Vec<Link> = self.live.bridges().into_iter().map(|b| b.0).collect();
            // Linked again, such as after a reset.
            let area = links.iter().find(|l| l.id == link.id).and_then(|l| l.area.clone());
            links.retain(|l| l.id != link.id);
            links.push(Link { area, ..link.clone() });
            self.set_bridges(links);
            self.tell(t("Hue Bridge linked. Now add its lights").into(), false);
        }
        if !self.hue.open {
            return;
        }
        ctx.request_repaint_after(Duration::from_millis(200));
        let mut open = true;
        egui::Window::new("Philips Hue").open(&mut open).default_pos([330.0, 80.0]).collapsible(false).resizable(false).default_width(560.0).show(ctx, |ui| {
            let bridges = self.live.bridges();
            for (link, state) in &bridges {
                ui.push_id(&link.id, |ui| self.bridge(ui, link, state));
                ui.separator();
            }
            self.link_bridge(ui, step, &bridges.iter().map(|b| &b.0).collect::<Vec<_>>());
        });
        self.hue.open = open;
        if !open {
            // Nobody waits for the button any more.
            self.hue.job = None;
        }
    }

    fn bridge(&mut self, ui: &mut Ui, link: &Link, state: &lichtpult_hue::State) {
        let show = self.show.clone();
        let mut remove = false;
        ui.horizontal(|ui| {
            ui.label(crate::theme::title(&link.name));
            ui.label(RichText::new(if state.problem.is_some() { "" } else if state.fast { t("connected, fast") } else { t("connected") }).color(DIM));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                remove = ui.button(t("Unlink")).on_hover_text(t("Lichtpult no longer controls its lights. They stay in the show.")).clicked();
            });
        });
        if let Some(p) = &state.problem {
            ui.label(RichText::new(say(p)).color(ALERT));
        }
        if remove {
            let links = self.live.bridges().into_iter().map(|b| b.0).filter(|l| l.id != link.id).collect();
            return self.set_bridges(links);
        }
        let c = &state.contents;
        if c.lights.is_empty() {
            if state.problem.is_none() {
                ui.label(RichText::new(t("No lights yet. Set them up in the Hue app first.")).color(DIM));
            }
            return;
        }
        let mut add: Vec<NewHue> = vec![];
        let open: Vec<NewHue> = c.lights.iter().map(|l| new(&link.id, l)).filter(|n| show.hue_light(&n.hue).is_none()).collect();
        ScrollArea::vertical().id_salt("lights").max_height(260.0).auto_shrink([false, true]).show(ui, |ui| {
            for l in &c.lights {
                let n = new(&link.id, l);
                ui.horizontal(|ui| {
                    let (r, _) = ui.allocate_exact_size(vec2(240.0, 26.0), Sense::hover());
                    let mut who = ui.new_child(UiBuilder::new().max_rect(r).layout(Layout::left_to_right(Align::Center)));
                    who.label(&l.name);
                    if l.there {
                        who.label(RichText::new(can(l.kind)).color(DIM));
                    } else {
                        who.label(RichText::new(t("not reachable")).color(ALERT)).on_hover_text(t("The bridge can't reach it. Is it switched on at the wall?"));
                    }
                    if !c.rooms.is_empty() {
                        let mut room = c.rooms.iter().find(|r| r.lights.contains(&l.id)).map_or("", |r| &r.id);
                        let before = room;
                        let shown = c.rooms.iter().find(|r| r.id == room).map_or(t("No room"), |r| &r.name);
                        let r = ComboBox::from_id_salt(("room", &l.id)).width(130.0).truncate().selected_text(shown).show_ui(ui, |ui| {
                            for r in &c.rooms {
                                ui.selectable_value(&mut room, &r.id, &r.name);
                            }
                        });
                        r.response.widget_info(|| WidgetInfo::labeled(Role::ComboBox, true, tf!("Room of {}", l.name)));
                        r.response.on_hover_text(t("Its room on the Hue Bridge. Choosing another changes it in the Hue app too."));
                        if room != before {
                            self.live.move_hue(&n.hue, room);
                        }
                    }
                    let r = ui.button(t("Blink"));
                    r.widget_info(|| WidgetInfo::labeled(Role::Button, true, tf!("Blink {}", l.name)));
                    if r.on_hover_text(t("See which light it is")).clicked() {
                        self.live.blink(&n.hue);
                    }
                    match show.hue_light(&n.hue) {
                        Some(f) => {
                            let said = if f.name == l.name { t("in the show").into() } else { tf!("in the show as {}", f.name) };
                            ui.add(Label::new(RichText::new(said).color(DIM)).truncate());
                        }
                        None => {
                            let r = ui.button(t("Add"));
                            r.widget_info(|| WidgetInfo::labeled(Role::Button, true, tf!("Add {}", l.name)));
                            if r.clicked() {
                                add = vec![n.clone()];
                            }
                        }
                    }
                });
            }
        });
        ui.horizontal(|ui| {
            if open.len() > 1 && ui.button(tf!("Add all {}", open.len())).clicked() {
                add = open;
            }
            if ui.button(t("Look for new lights")).clicked() {
                self.live.look_for_hue_lights();
            }
        });
        if !add.is_empty() {
            self.flush();
            let r = self.live.edit("Add Hue lights", |s| s.add_hue(&add));
            if let Some(ids) = self.edited(r, if add.len() == 1 { t("Light added. Drag it to its place in the Patch tab") } else { t("Lights added. Drag them to their places in the Patch tab") }) {
                self.selected = ids.into_iter().collect();
            }
        }
        if c.areas.is_empty() {
            ui.label(RichText::new(t("Hue lights are slow, so better no fast effects. They get faster in an entertainment area, which you make in the Hue app.")).color(DIM));
            return;
        }
        let mut area = link.area.clone();
        ui.horizontal(|ui| {
            ui.label(t("Fast changes for"));
            let shown = c.areas.iter().find(|a| Some(&a.id) == area.as_ref()).map_or(t("no lights"), |a| &a.name);
            let r = ComboBox::from_id_salt("area").width(180.0).selected_text(shown).show_ui(ui, |ui| {
                ui.selectable_value(&mut area, None, t("no lights"));
                for a in &c.areas {
                    ui.selectable_value(&mut area, Some(a.id.clone()), &a.name);
                }
            });
            r.response.widget_info(|| WidgetInfo::labeled(Role::ComboBox, true, t("Fast changes for")));
        });
        ui.label(RichText::new(t("An entertainment area from the Hue app. While Lichtpult uses it, nothing else can, such as Hue Sync.")).color(DIM));
        if area != link.area {
            let links = self.live.bridges().into_iter().map(|b| if b.0.id == link.id { Link { area: area.clone(), ..b.0 } } else { b.0 }).collect();
            self.set_bridges(links);
        }
    }

    fn link_bridge(&mut self, ui: &mut Ui, step: Option<Step>, linked: &[&Link]) {
        ui.label(crate::theme::title(if linked.is_empty() { t("Link your Hue Bridge") } else { t("Another Hue Bridge") }));
        let mut link = None;
        match step {
            Some(Step::Looking) => {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(t("Looking for it"));
                });
                return;
            }
            Some(Step::Press(b)) => {
                ui.label(RichText::new(t("Now press the round button on top of the Hue Bridge.")).size(15.0));
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(RichText::new(tf!("Waiting for {}", b.name)).color(DIM));
                    if ui.button(t("Cancel")).clicked() {
                        self.hue.job = None;
                    }
                });
                return;
            }
            Some(Step::Failed(e)) => drop(ui.label(RichText::new(say(&e)).color(ALERT))),
            Some(Step::Found(all)) => {
                if all.is_empty() {
                    ui.label(RichText::new(t("No Hue Bridge found. Is it on, and in the same network as this computer?")).color(ALERT));
                }
                for b in &all {
                    ui.horizontal(|ui| {
                        if linked.iter().any(|l| l.id == b.id && l.address == b.address) {
                            ui.label(RichText::new(t("linked")).color(DIM));
                        } else {
                            let r = ui.button(tx("Link", "hue"));
                            r.widget_info(|| WidgetInfo::labeled(Role::Button, true, tf!("Link {}", b.name)));
                            if r.clicked() {
                                link = Some(b.address.clone());
                            }
                        }
                        ui.label(&b.name);
                        ui.label(RichText::new(&b.address).color(DIM));
                    });
                }
            }
            Some(Step::Linked(_)) | None => {
                ui.label(RichText::new(t("The square box your Hue lights belong to. It must be in the same network as this computer.")).color(DIM));
            }
        }
        ui.horizontal(|ui| {
            if ui.button(t("Find it")).clicked() {
                self.hue.job = Some(Job::find());
            }
            ui.label(RichText::new(t("or")).color(DIM));
            let r = ui.add(TextEdit::singleline(&mut self.hue.address).hint_text(t("its address, like 192.168.1.20")).desired_width(190.0));
            r.widget_info(|| WidgetInfo::labeled(Role::TextInput, true, t("Address of the Hue Bridge")));
            let text = self.hue.address.trim();
            // Tests have a bridge of their own on this computer.
            let good = text.parse::<std::net::Ipv4Addr>().is_ok() || cfg!(test) && text.starts_with("http://127.0.0.1");
            if ui.add_enabled(good, egui::Button::new(tx("Link", "hue"))).clicked() {
                link = Some(text.into());
            }
        });
        if let Some(address) = link {
            self.hue.job = Some(Job::link(address));
        }
    }

    /// Which Hue light a light of the show is. True if that was changed.
    pub fn hue_choice(&mut self, ui: &mut Ui, f: &Fixture) -> bool {
        let Some(hue) = &f.hue else { return false };
        let bridges = self.live.bridges();
        let here = bridges.iter().find(|b| b.0.id == hue.bridge);
        let light = here.and_then(|b| b.1.contents.lights.iter().find(|l| l.id == hue.light));
        let mut to = None;
        let r = ComboBox::from_id_salt("hue light").width(240.0).truncate().selected_text(light.map_or(t("Choose a Hue light"), |l| &l.name)).show_ui(ui, |ui| {
            for (link, state) in &bridges {
                for l in &state.contents.lights {
                    let n = new(&link.id, l);
                    let on = n.hue == *hue;
                    let free = on || self.show.hue_light(&n.hue).is_none();
                    if ui.add_enabled(free, egui::Button::selectable(on, &l.name)).clicked() && !on {
                        to = Some(n);
                    }
                }
            }
        });
        r.response.widget_info(|| WidgetInfo::labeled(Role::ComboBox, true, t("Hue light")));
        r.response.on_hover_text(t("If the lamp was replaced, choose the new one here. Presets and effects stay."));
        let problem = match (here, light) {
            (None, _) => Some(t("Its Hue Bridge is not linked to this computer.")),
            (Some(b), None) if !b.1.contents.lights.is_empty() => Some(t("This light is no longer on the Hue Bridge.")),
            (_, Some(l)) if !l.there => Some(t("The Hue Bridge can't reach this light.")),
            _ => None,
        };
        if let Some(p) = problem {
            ui.label(RichText::new(p).color(ALERT));
        }
        ui.horizontal(|ui| {
            if ui.add_enabled(light.is_some(), egui::Button::new(t("Blink"))).on_hover_text(t("See which light it is")).clicked() {
                self.live.blink(hue);
            }
            if ui.button(t("Hue lights")).clicked() {
                self.open_hue();
            }
        });
        let Some(n) = to else { return false };
        let r = self.live.edit("Choose another Hue light", |s| s.set_hue(f.id, &n));
        self.edited(r, t("Changed")).is_some()
    }
}
