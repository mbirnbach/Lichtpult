#[allow(unused_imports)]
use crate::{lang::{self, k, say, t, tx, Lang}, tf};
use crate::{icons::{self, Icon}, menu::{self, Action}, stage, theme::*};
use eframe::egui::{self, ecolor::Hsva, *, Modifiers};
use lichtwerk_core::*;
use lichtwerk_core::feature::{part, Feature};
use lichtwerk_core::list::Row;
use lichtwerk_core::midi::{Action as Job, How};
use lichtwerk_core::modify::MODIFIERS;
use lichtwerk_core::render::{pulses, random_shutter};
use lichtwerk_live::{mcp, midi::Midi, os2l::{self, Os2l}, osc, view, Command, Live};
use lichtwerk_output::{Connection, Device, Inputs, Source, Wire};
use serde_json::json;
use std::{
    collections::{BTreeMap, BTreeSet},
    path::{Path, PathBuf},
    sync::{atomic::{AtomicBool, Ordering}, Arc},
    time::{Duration, Instant},
};
use seek::{holds, Seek};
use uuid::Uuid;

mod assistant;
mod edit;
mod guard;
mod hue;
mod keys;
mod last;
mod look;
mod leds;
mod clips;
mod midi;
mod music;
mod more;
mod scenery;
mod page;
mod patch;
mod preset;
mod seek;
mod own;
mod extra;
mod several;
mod plan;
mod take;
mod windows;

pub use patch::STEP;
pub use several::Ask;

#[derive(PartialEq, Clone, Copy)]
enum Tab { Design, Live, Patch, Preset }

#[derive(PartialEq, Clone, Copy)]
enum Protocol { ArtNet, Sacn, Usb, EspNet, Ola }

/// What to do once unsaved changes are dealt with.
enum Next { New, Pick, Open(PathBuf), Quit }

pub struct App {
    /// Where the show was saved. Imported projects have none: they are never overwritten.
    file: Option<PathBuf>,
    /// The show as last saved or opened. Undoing back to it leaves nothing to save.
    saved: Arc<Show>,
    editor: edit::Editor,
    patch: patch::Patch,
    asking: Option<Next>,
    quitting: bool,
    /// Name typed for a new preset.
    more: more::More,
    studio: preset::Studio,
    /// Asked for in the list of steps, done after drawing.
    step_from_hand: bool,
    /// Light, pan and tilt last set by hand.
    aimed: Option<(Uuid, f64, f64)>,
    /// Asking for a name, and what for.
    naming: Option<(Naming, String)>,
    seek: Seek,
    /// Letters typed to pick lights by name, and when the last one came.
    typed: (String, Option<Instant>),
    /// The system menu bar, where there is one.
    menu: Option<menu::Bar>,
    live: Arc<Live>,
    engine: Option<std::thread::JoinHandle<()>>,
    show: Arc<Show>,
    /// Colours for buttons, worked out once per show.
    colors: BTreeMap<Uuid, Vec<String>>,
    warnings: Vec<String>,
    tab: Tab,
    selected: BTreeSet<Uuid>,
    /// Picked LEDs, while they are set one by one.
    leds: Option<leds::Picked>,
    drag: Option<Pos2>,
    /// Cue held down by a flash button.
    flashing: Option<(Uuid, ViewportId)>,
    /// Keys held down, in which window, and what they switched on.
    keys_down: Vec<(Key, ViewportId, Job)>,
    windows: windows::Windows,
    last: last::Last,
    /// Values of a light, and how many LEDs it has.
    copied: Option<(FixtureLook, u16, lichtwerk_core::reuse::Copied)>,
    spread: Option<several::Spread>,
    lock: guard::Lock,
    /// What the keys act on in the Live page, and did that just change?
    spot: Option<page::Spot>,
    spot_moved: bool,
    /// The slider of a cue, frame or list the keys act on.
    spot_slider: Option<(Uuid, Modifier)>,
    /// A value being typed, and when the last key came.
    typed_value: Option<(String, f64)>,
    take: Option<take::Take>,
    newer: Option<plan::Newer>,
    said: Option<(String, Vec<String>)>,
    /// Groups of cues that show only their name.
    closed: BTreeSet<Uuid>,
    midi: Arc<lichtwerk_live::midi::Midi>,
    os2l: Arc<Os2l>,
    /// A message being changed: its place, how it was, and how it is now.
    sending: Option<(usize, lichtwerk_core::midi::Sending, lichtwerk_core::midi::Sending)>,
    pub(crate) midi_open: bool,
    /// Where clips were put.
    clips_at: Option<std::path::PathBuf>,
    icon: TextureHandle,
    /// What the next MIDI control the user operates is for.
    learning: Option<Job>,
    picked: Hsva,
    palette_open: bool,
    settings_open: bool,
    pub(crate) hue: hue::HueWindow,
    pub(crate) look: look::Look,
    notes_open: bool,
    /// Last answer worth telling the user: text, is it a problem, when.
    message: Option<(String, bool, Instant)>,
    protocol: Protocol,
    device: Device,
    usb_universe: u16,
    /// Where the outputs go, in their order.
    wires: Vec<Wire>,
    pub(crate) dmx_in: Inputs,
    /// What is chosen for the next one. USB if it is a port.
    source: Source,
    address: String,
    pub(crate) ports: Vec<(String, String)>,
    port: String,
    ai_allowed: Arc<AtomicBool>,
    assistant: assistant::Assistant,
    remote: Vec<(&'static str, Result<String, String>)>,
}

/// Light types from makers or the Open Fixture Library rather than a show?
fn holds_types(path: &Path) -> bool {
    match path.extension().and_then(|e| e.to_str()) {
        Some("zip" | "gdtf") => true,
        Some("json") => std::fs::read(path).is_ok_and(|b| lichtwerk_ofl::is_light_type(&b)),
        _ => false,
    }
}

pub fn load(path: &Path) -> Result<(Show, Vec<String>), String> {
    let bytes = std::fs::read(path).map_err(|e| tf!("Cannot read {}: {e}", path.display()))?;
    if path.extension().is_some_and(|e| e == "json") {
        return serde_json::from_slice(&bytes).map(|s| (s, vec![])).map_err(|e| tf!("Not a Lichtwerk show: {e}"));
    }
    let name = path.file_stem().unwrap_or_default().to_string_lossy();
    if path.extension().is_some_and(|e| e.eq_ignore_ascii_case("mvr")) {
        return lichtwerk_ofl::stage(&name, &bytes);
    }
    lichtwerk_lightkey::import(&name, &bytes).map(|i| (i.show, i.warnings)).map_err(|e| tf!("Cannot open this file: {e}"))
}

impl App {
    /// `remote` starts OSC and AI access, on this computer only.
    pub fn new(ctx: &Context, show: Show, warnings: Vec<String>, remote: bool) -> App {
        install(ctx);
        let show = Arc::new(show);
        let (live, engine) = Live::start(show.clone());
        let ai_allowed = Arc::new(AtomicBool::new(true));
        let mut services = vec![];
        if remote {
            live.share_beat(Box::new(lichtwerk_link::Link::default()));
            if let Some(dir) = lichtwerk_live::library::folder() {
                live.open_library(&dir);
            }
            let at = |port| std::net::SocketAddr::from(([127, 0, 0, 1], port));
            let busy = |e: std::io::Error| format!("off: {e}");
            services.push(("OSC", osc::serve(live.clone(), at(osc::PORT)).map(|a| a.to_string()).map_err(busy)));
            services.push(("AI", mcp::serve(live.clone(), at(mcp::PORT), ai_allowed.clone()).map(|a| format!("http://{a}/mcp")).map_err(busy)));
        }
        let os2l = if remote { Os2l::serve(live.clone(), os2l::PORT) } else { Os2l::new(live.clone()) };
        let midi = if remote { Midi::serve(live.clone()) } else { Midi::new(live.clone()) };
        let m = midi.clone();
        let dmx_in = Inputs::new(Arc::new(move |universe, values| m.dmx(universe, values)));
        let icon = icon();
        let pixels = ColorImage::from_rgba_unmultiplied([icon.width as usize, icon.height as usize], &icon.rgba);
        let smooth = TextureOptions::LINEAR.with_mipmap_mode(Some(TextureFilter::Linear));
        let assistant = assistant::Assistant::new(live.clone(), ai_allowed.clone(), remote);
        let mut app = App {
            icon: ctx.load_texture("icon", pixels, smooth),
            file: None, saved: show.clone(), editor: Default::default(), patch: Default::default(), more: Default::default(), studio: Default::default(), step_from_hand: false, aimed: None, asking: None, quitting: false, naming: None, seek: Seek::default(), typed: (String::new(), None), menu: if remote { menu::Bar::install() } else { None },
            live, engine: Some(engine), show: show.clone(), colors: BTreeMap::new(), warnings: vec![], tab: Tab::Live,
            selected: BTreeSet::new(), leds: None, drag: None, flashing: None, keys_down: vec![], windows: Default::default(), last: Default::default(), copied: None, spread: None, lock: Default::default(), spot: None, spot_moved: false, spot_slider: None, typed_value: None, take: None, newer: None, said: None, closed: BTreeSet::new(), midi, os2l, sending: None, midi_open: false, clips_at: None, learning: None, picked: Hsva::new(0.0, 0.0, 1.0, 1.0),
            palette_open: true, settings_open: false, hue: Default::default(), look: Default::default(), notes_open: false, message: None, protocol: Protocol::ArtNet, device: Device::Pro, usb_universe: 0, wires: vec![], dmx_in, source: Source::ArtNet { universe: 1 },
            address: String::new(), ports: vec![], port: String::new(), ai_allowed, assistant, remote: services,
        };
        app.adopt(show, warnings);
        app
    }

    #[cfg(test)]
    pub fn midi(&self) -> Arc<Midi> {
        self.midi.clone()
    }

    #[cfg(test)]
    pub fn live(&self) -> Arc<Live> {
        self.live.clone()
    }

    fn adopt(&mut self, show: Arc<Show>, warnings: Vec<String>) {
        self.saved = show.clone();
        self.editor = Default::default();
        self.patch.close();
        self.take(show);
        self.warnings = warnings;
        self.midi.new_show();
        self.selected.clear();
        self.forget_windows();
        self.flashing = None;
        self.keys_down.clear();
    }

    fn take(&mut self, show: Arc<Show>) {
        self.colors = show.cues.values().map(|c| (c.id, view::colors(&show, &c.presets)))
            .chain(show.presets.keys().map(|p| (*p, view::colors(&show, &[*p]))))
            .collect();
        self.show = show;
    }

    fn unsaved(&self) -> bool {
        !Arc::ptr_eq(&self.show, &self.saved)
    }

    pub fn open(&mut self, path: &Path) {
        if holds_types(path) {
            self.take_types(&[path.to_path_buf()]);
            return;
        }
        match load(path) {
            Ok((show, warnings)) => {
                let show = Arc::new(show);
                self.keep_last(true);
                self.live.load(show.clone());
                self.adopt(show, warnings);
                self.opened(path);
                self.file = path.extension().is_some_and(|e| e == "json").then(|| path.to_path_buf());
            }
            Err(e) => self.tell(e, true),
        }
    }

    /// Runs `next`, asking first if work would be lost.
    fn leave(&mut self, ctx: &Context, next: Next) {
        // The first show can be opened by anyone, or a locked app would be of no use.
        let playing = !self.show.fixtures.is_empty() || !self.show.pages.is_empty();
        if !matches!(next, Next::Quit) && playing && self.refuse() {
            return;
        }
        self.flush();
        if self.unsaved() {
            self.asking = Some(next);
            return;
        }
        match next {
            Next::Pick => {
                if let Some(f) = rfd::FileDialog::new().add_filter(t("Shows"), &["lightkeyproj", "json", "mvr"]).pick_file() {
                    self.open(&f);
                }
            }
            Next::New => {
                let show = Arc::new(Show { name: "New show".into(), ..Show::default() });
                self.keep_last(true);
                self.live.load(show.clone());
                self.adopt(show, vec![]);
                self.belongs_to(None);
                self.file = None;
                self.tab = Tab::Patch;
            }
            Next::Open(f) => self.open(&f),
            Next::Quit => {
                self.quitting = true;
                ctx.send_viewport_cmd_to(ViewportId::ROOT, ViewportCommand::Close);
            }
        }
    }

    fn save(&mut self, choose: bool) {
        let file = match &self.file {
            Some(f) if !choose => Some(f.clone()),
            _ => rfd::FileDialog::new().add_filter(t("Lichtwerk show"), &["json"]).set_file_name(format!("{}.json", if self.show.name == "New show" { t("New show") } else { &self.show.name })).save_file(),
        };
        if let Some(f) = file {
            self.save_to(&f);
        }
    }

    pub fn save_to(&mut self, file: &Path) {
        self.flush();
        // Write next to the file first, so a failure cannot damage the old one.
        let part = file.with_extension("json.part");
        let done = serde_json::to_vec(&*self.show).map_err(|e| e.to_string())
            .and_then(|b| std::fs::write(&part, b).and_then(|_| std::fs::rename(&part, file)).map_err(|e| e.to_string()));
        match done {
            Ok(()) => {
                self.file = Some(file.to_path_buf());
                self.saved = self.show.clone();
                self.belongs_to(Some(file));
                self.tell(tf!("Saved {}", file.file_name().unwrap_or_default().to_string_lossy()), false);
            }
            Err(e) => self.tell(tf!("Not saved: {e}"), true),
        }
    }

    fn act(&mut self, ctx: &Context, a: Action) {
        use Action::*;
        let edits = matches!(a, Undo | Redo | EditPage | NewCue | NewPage | Duplicate | Delete | SavePreset | Patch | Group | Ungroup | Midi | Always | MoreLights | HueLights | RemoveLock | TakePresets | UpdatePlan)
            && !(a == RemoveLock && self.is_locked());
        let design = matches!(a, Design | Clear | Copy | Paste | Palette | SelectAll | SameType | LampsOn | LampsOff);
        if (edits || design && self.live_only()) && self.refuse() {
            return;
        }
        match a {
            Action::Lock => self.toggle_lock(),
            Action::RemoveLock => self.remove_lock(),
            Action::Language(l) => {
                crate::lang::speak(l.unwrap_or_else(crate::lang::of_computer));
                self.keep_setting("language", match l { None => serde_json::Value::Null, Some(Lang::German) => "de".into(), Some(Lang::English) => "en".into() });
                if self.menu.is_some() {
                    self.menu = menu::Bar::install();
                }
            }
            Action::FullScreen => {
                let front = self.front(ctx);
                let on = ctx.input_for(front, |i| i.viewport().fullscreen.unwrap_or(false));
                ctx.send_viewport_cmd_to(front, ViewportCommand::Fullscreen(!on));
            }
            Action::LiveWindow => self.new_live_window(),
            Action::Split(n) => self.split(ctx, n),
            Action::PreviewWindow => self.toggle_preview_window(),
            Action::CloseWindow => self.close_front(ctx),
            Action::MoreLights => self.more_lights(),
            Action::HueLights => self.open_hue(),
            Action::Monitor => self.look.monitor = !self.look.monitor,
            Action::ControlLog => self.toggle_log(),
            Action::LampsOn | Action::LampsOff => self.switch_lamps(a == Action::LampsOn),
            Action::TakePresets => self.choose_source(),
            Action::UpdatePlan => self.choose_plan(),
            Action::WritePlan => self.write_plan(),
            Action::PrintLights => self.print_sheet(),
            Action::NewShow => self.leave(ctx, Next::New),
            Action::Open => self.leave(ctx, Next::Pick),
            Action::Save => self.save(false),
            Action::SaveAs => self.save(true),
            Action::Quit => self.leave(ctx, Next::Quit),
            Action::Undo | Action::Redo => {
                self.flush();
                let redo = a == Action::Redo;
                match self.live.undo(redo) {
                    Ok(what) => {
                        let what = say(&what);
                        self.tell(if redo { tf!("Redone: {what}") } else { tf!("Undone: {what}") }, false);
                    }
                    Err(e) => self.tell(e, false),
                }
                self.refresh();
            }
            Action::EditPage => self.set_editing(!self.editor.on),
            Action::NewCue => self.new_cue("", None, lichtwerk_live::Place::Button(None)),
            Action::NewPage => {
                self.flush();
                let r = self.live.edit("New page", |s| Ok(s.add_page(t("New page"))));
                if let Some(i) = self.edited(r, "") {
                    self.run(Command::Page { page: self.show.pages[i].name.clone(), fade: None });
                    self.set_editing(true);
                }
            }
            Action::Duplicate if self.tab == Tab::Patch => self.copy_object(),
            Action::Duplicate => self.duplicate_selected(),
            Action::Delete if self.tab == Tab::Patch && self.patch.picked.is_some() => self.remove_object(),
            Action::Delete if self.tab == Tab::Patch => self.remove_lights(),
            Action::Delete => self.delete_selected(),
            Action::SelectAll if self.editor.on => {
                self.editor.frame = None;
                self.editor.cues = self.show.pages.get(self.live.page()).map(|p| p.cues.iter().copied().collect()).unwrap_or_default();
            }
            Action::SelectNone if self.editor.on => {
                (self.editor.frame, self.editor.cues) = (None, BTreeSet::new());
            }
            Action::SelectAll => self.selected = self.show.fixtures.iter().map(|f| f.id).collect(),
            Action::SelectNone => self.selected.clear(),
            Action::Clear => self.run(Command::ClearFixtures { fixtures: vec![], leds: vec![] }),
            Action::SavePreset => {
                if self.live.read(|e| e.overrides.is_empty()) {
                    self.tell(t("Set some lights by hand first").into(), true);
                } else {
                    self.naming = Some((Naming::Preset, String::new()));
                }
            }
            Action::Design => {
                self.flush();
                self.tab = Tab::Design;
            }
            Action::Live => self.tab = Tab::Live,
            Action::Patch => {
                self.set_editing(false);
                self.tab = Tab::Patch;
            }
            Action::Palette => self.palette_open = !self.palette_open,
            Action::Assistant => self.toggle_assistant(),
            Action::Connections => self.connect_window(),
            Action::Copy => self.copy_values(),
            Action::Paste => self.paste_values(),
            Action::Group => self.group_selected(),
            Action::Ungroup => self.ungroup_selected(),
            Action::SameType => self.select_same_type(),
            Action::Always => self.toggle_always(),
            Action::Midi => self.midi_open = !self.midi_open,
            Action::Blackout => {
                let on = !self.live.read(|e| e.blackout);
                self.run(Command::Blackout { on });
            }
            Action::Blind => {
                self.run(Command::Blind { on: !self.live.is_blind(), keep: true });
            }
            Action::DropBlind => {
                if self.live.is_blind() {
                    self.run(Command::Blind { on: false, keep: false });
                }
            }
            Action::Freeze => {
                let on = !self.live.read(|e| e.is_frozen());
                self.run(Command::Freeze { on });
            }
        }
    }

    fn connect_window(&mut self) {
        if self.refuse() {
            return;
        }
        self.settings_open = !self.settings_open;
        self.ports = lichtwerk_output::serial_ports();
    }

    fn dialogs(&mut self, ctx: &Context) {
        self.lock_window(ctx);
        self.take_window(ctx);
        self.plan_window(ctx);
        self.more_window(ctx);
        self.hue_window(ctx);
        self.monitor_window(ctx);
        self.log_window(ctx);
        if let Some((what, mut name)) = self.naming.take() {
            let mut keep = true;
            let (title, button) = match what {
                Naming::Preset => (k("Save as preset"), k("Save preset")),
                Naming::Template(_) => (k("Save effect as template"), k("Save template")),
                Naming::Rename(_) => (k("Rename template"), k("Rename")),
                Naming::NewSet(_) => (k("New control set"), k("Add control set")),
                Naming::RenameSet(_) => (k("Rename control set"), k("Rename")),
            };
            let r = crate::theme::modal(Id::unique("name")).show(ctx, |ui| {
                ui.set_width(300.0);
                ui.label(crate::theme::title(t(title)));
                if matches!(what, Naming::Template(_)) {
                    ui.label(RichText::new(t("It will be under \"Your own\" when you choose an effect, for any lights of this show.")).color(DIM));
                }
                if matches!(what, Naming::NewSet(_)) {
                    ui.label(RichText::new(t("The same buttons and faders can do something else in each set, for another song or another person.")).color(DIM));
                }
                let field = ui.add(TextEdit::singleline(&mut name).hint_text(t("Name")).desired_width(f32::INFINITY));
                field.widget_info(|| WidgetInfo::labeled(Role::TextInput, true, t("New name")));
                let enter = field.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
                if !enter {
                    field.request_focus();
                }
                ui.horizontal(|ui| {
                    let ready = !name.trim().is_empty();
                    if ui.add_enabled(ready, egui::Button::new(t(button))).clicked() || enter && ready {
                        match &what {
                            Naming::Preset => {
                                let r = self.live.save_preset(&name);
                                self.edited(r, t("Preset saved"));
                            }
                            Naming::Template(e) => {
                                let r = self.live.edit("Save template", |s| s.save_template(&name, e));
                                self.edited(r, t("Template saved"));
                            }
                            Naming::Rename(id) => {
                                let r = self.live.edit("Rename template", |s| s.rename_template(*id, &name));
                                self.edited(r, "");
                            }
                            Naming::NewSet(like) => {
                                let r = self.live.edit("Add control set", |s| s.add_control_set(&name, like.as_deref()));
                                if r.is_ok() {
                                    self.midi.choose_set(Some(name.trim()));
                                }
                                self.edited(r, t("Control set added. Assign controls to fill it"));
                            }
                            Naming::RenameSet(old) => {
                                let now = self.midi.control_set();
                                let r = self.live.edit("Rename control set", |s| s.rename_control_set(old, &name));
                                if r.is_ok() && now == *old {
                                    self.midi.choose_set(Some(name.trim()));
                                }
                                self.edited(r, "");
                            }
                        }
                        keep = false;
                    }
                    keep &= !ui.button(t("Cancel")).clicked();
                });
            });
            if keep && !r.should_close() {
                self.naming = Some((what, name));
            }
        }
        if let Some(next) = self.asking.take() {
            let (mut save, mut drop, mut cancel) = (false, false, false);
            let r = crate::theme::modal(Id::unique("unsaved")).show(ctx, |ui| {
                ui.set_width(320.0);
                ui.label(crate::theme::title(t("Save your changes first?")));
                ui.label(RichText::new(t("Changes to cues, presets and pages are lost otherwise.")).color(DIM));
                ui.horizontal(|ui| {
                    save = ui.button(t("Save")).clicked();
                    drop = ui.button(t("Don't save")).clicked();
                    cancel = ui.button(t("Cancel")).clicked();
                });
            });
            if save {
                self.save(false);
            } else if drop {
                self.saved = self.show.clone();
            }
            if (save || drop) && !self.unsaved() {
                self.leave(ctx, next);
            } else if !(save || cancel || r.should_close()) {
                self.asking = Some(next);
            }
        }
    }

    fn tell(&mut self, text: String, problem: bool) {
        self.message = Some((say(&text), problem, Instant::now()));
    }

    fn run(&mut self, c: Command) {
        match self.live.apply(c) {
            Ok(_) => {}
            Err(e) => self.tell(e, true),
        }
    }

    /// What the stage shows while there are no lights on it.
    fn start_view(&mut self, ui: &mut Ui, area: Rect) {
        let c = area.center();
        logo(ui, &self.icon, c - vec2(0.0, 50.0));
        ui.painter().text(c + vec2(0.0, 24.0), Align2::CENTER_CENTER, t("Open a Lightkey project or a Lichtwerk show, or start with your lights."), FontId::proportional(16.0), TEXT);
        let ctx = ui.ctx().clone();
        if let Some(f) = self.last.again.clone() {
            let name = f.file_stem().unwrap_or_default().to_string_lossy().into_owned();
            let button = Rect::from_center_size(c + vec2(0.0, 110.0), vec2(270.0, 34.0));
            if ui.put(button, egui::Button::new(tf!("Open {name} again")).truncate()).clicked() {
                self.leave(&ctx, Next::Open(f));
            }
        }
        for (x, label, a) in [(-70.0, k("Open a show"), Action::Open), (70.0, k("Add lights"), Action::Patch)] {
            let button = Rect::from_center_size(c + vec2(x, 68.0), vec2(130.0, 34.0));
            // What most people want first stands out.
            let fill = if a == Action::Open { ACCENT } else { KEY };
            if ui.put(button, egui::Button::new(t(label)).fill(fill)).clicked() {
                self.act(&ctx, a);
            }
        }
    }

    fn toolbar(&mut self, ui: &mut Ui, manual: usize) {
        let (blackout, frozen) = self.live.read(|e| (e.blackout, e.is_frozen()));
        // On a Mac this is the title bar, so it moves and zooms the window.
        if self.menu.is_some() {
            let bar = ui.interact(ui.max_rect(), ui.scope_id().with("title bar"), Sense::click_and_drag());
            if bar.drag_started() {
                ui.ctx().send_viewport_cmd(ViewportCommand::StartDrag);
            } else if bar.double_clicked() {
                let full = ui.input(|i| i.viewport().maximized.unwrap_or(false));
                ui.ctx().send_viewport_cmd(ViewportCommand::Maximized(!full));
            }
        }
        ui.horizontal_centered(|ui| {
            let ctx = ui.ctx().clone();
            if self.menu.is_none() {
                if let Some(a) = menu::show(ui) {
                    self.act(&ctx, a);
                }
                ui.separator();
            }
            let mut outputs: Vec<_> = self.live.outputs().into_iter().map(|(n, p)| (say(&n), p)).collect();
            outputs.extend(self.live.bridges().into_iter().map(|(l, s)| (l.name, s.problem)));
            let trouble = outputs.iter().find_map(|(n, p)| p.as_ref().map(|p| format!("{n}: {}", say(p))));
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                ui.add_space(8.0);
                let name = if self.show.name.is_empty() && self.show.fixtures.is_empty() { t("No show open") } else if self.show.name.is_empty() || self.show.name == "New show" { t("New show") } else { &self.show.name };
                ui.label(title(if self.unsaved() { tf!("{name} (not saved)") } else { name.into() }));
                let (text, c) = match (&trouble, outputs.len()) {
                    (Some(t), _) => (t.clone(), ALERT),
                    (None, 0) => (t("No output").into(), DIM),
                    (None, _) => (outputs.iter().map(|o| o.0.as_str()).collect::<Vec<_>>().join(", "), DIM),
                };
                ui.label(RichText::new(text).small().color(c));
            });
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let (locked, live_only) = (self.is_locked(), self.live_only());
                icons::pill(ui, |ui| {
                    if icons::button(ui, if locked { Icon::Lock } else { Icon::Unlock }, if locked { t("Unlock") } else { t("Lock") }, locked, locked, ACCENT, true)
                        .on_hover_text(if locked { t("Unlock the show to change it") } else { t("Lock: play the show without changing it by accident") }).clicked() {
                        self.toggle_lock();
                    }
                    if !live_only && icons::button(ui, Icon::List, t("Palette"), false, self.palette_open, ACCENT, true).on_hover_text(t("Palette: the presets of this show")).clicked() {
                        self.palette_open = !self.palette_open;
                    }
                    if icons::button(ui, Icon::Chat, t("Assistant"), false, self.assistant.is_open() && !locked, ACCENT, !locked).on_hover_text(t("Assistant: ask an AI to help with the show")).clicked() {
                        self.toggle_assistant();
                    }
                    if icons::button(ui, Icon::Plug, t("Connections"), false, None, ACCENT, !locked).on_hover_text(t("Connections: where the light goes, and what controls it")).clicked() {
                        self.connect_window();
                    }
                    if !self.warnings.is_empty() {
                        let name = tf!("Import notes ({})", self.warnings.len());
                        if icons::button(ui, Icon::Note, &name, false, self.notes_open, ALERT, true).on_hover_text(&name).clicked() {
                            self.notes_open = !self.notes_open;
                        }
                    }
                });
                icons::pill(ui, |ui| {
                    let k = icons::button(ui, Icon::Bulb, t("Blackout"), true, blackout, Color32::from_rgb(255, 118, 118), true).on_hover_text(t("Dim everything to zero (B)"));
                    k.context_menu(|ui| self.midi_menu(ui, Job::Blackout));
                    if k.clicked() {
                        self.run(Command::Blackout { on: !blackout });
                    }
                    let k = icons::button(ui, Icon::Snow, t("Freeze"), true, frozen, Color32::from_rgb(140, 214, 255), true).on_hover_text(t("Hold the output as it is"));
                    k.context_menu(|ui| self.midi_menu(ui, Job::Freeze));
                    if k.clicked() {
                        self.run(Command::Freeze { on: !frozen });
                    }
                    let blind = self.live.is_blind();
                    let k = icons::button(ui, Icon::Eye, t("Try out"), true, blind, ALERT, true).on_hover_text(t("The lights stay as they are while you change things in the preview"));
                    k.context_menu(|ui| self.midi_menu(ui, Job::Blind));
                    if k.clicked() {
                        self.run(Command::Blind { on: !blind, keep: true });
                    }
                });
                if !live_only {
                    icons::pill(ui, |ui| {
                        if icons::button(ui, Icon::Undo, t("Clear"), false, None, ACCENT, manual > 0).on_hover_text(t("Clear: give the lights back to the cues")).clicked() {
                            self.run(Command::ClearFixtures { fixtures: vec![], leds: vec![] });
                        }
                        if icons::button(ui, Icon::Keep, t("Save as preset"), false, None, ACCENT, manual > 0 && !locked).on_hover_text(t("Save as preset: keep what you set by hand")).clicked() {
                            self.naming = Some((Naming::Preset, String::new()));
                        }
                    });
                }
                let text = match (&self.message, manual) {
                    (Some((t, problem, at)), _) if at.elapsed() < Duration::from_secs(6) => {
                        RichText::new(t).color(if *problem { ALERT } else { TEXT })
                    }
                    (_, 0) => RichText::new(t("No overrides")).color(DIM),
                    (_, 1) => RichText::new(t("1 light set by hand")).color(ALERT),
                    (_, n) => RichText::new(tf!("{n} lights set by hand")).color(ALERT),
                };
                ui.add(Label::new(text).truncate());
            });
        });
    }

    fn master(&mut self, ui: &mut Ui) {
        let (mut level, bpm, beat) = self.live.read(|e| (e.master, e.bpm, e.beat(self.live.now())));
        ui.vertical_centered(|ui| ui.label(title(t("Master"))));
        let space = ui.available_rect_before_wrap();
        let bar = Rect::from_min_max(space.min, pos2(space.right(), space.bottom() - 46.0));
        let (moved, r) = fader_at(ui, bar, t("Master"), &mut level, true);
        r.context_menu(|ui| self.midi_menu(ui, Job::Master));
        if moved {
            self.run(Command::Master { level });
        }
        let tap = Rect::from_min_max(pos2(space.left(), space.bottom() - 40.0), space.max);
        let r = key(ui, tap, "", &[], false).on_hover_text(t("Tap the beat here, or press T. Scroll to fine-tune."));
        r.widget_info(|| WidgetInfo::labeled(Role::Button, true, t("Tap tempo")));
        let linked = self.live.link_peers().is_some_and(|n| n > 0);
        let line = if linked { tap.translate(vec2(0.0, -6.0)) } else { tap };
        label_in(ui, line, &format!("{bpm:.0} bpm"), TEXT, Align2::CENTER_CENTER);
        if linked {
            ui.painter().text(tap.center() + vec2(0.0, 10.0), Align2::CENTER_CENTER, t("Link"), FontId::proportional(10.0), DIM);
        }
        // A short flash on every beat.
        let flash = (1.0 - beat.rem_euclid(1.0) * 4.0).max(0.0) as f32;
        ui.painter().circle_filled(tap.right_top() + vec2(-8.0, 8.0), 3.0, mix(KEY, Color32::WHITE, flash));
        r.context_menu(|ui| self.midi_menu(ui, Job::Tap));
        if r.clicked() {
            self.run(Command::Tap);
        }
        let turn = ui.input(|i| i.smooth_scroll_delta().y);
        if r.hovered() && turn.abs() > 0.5 && !linked {
            self.run(Command::Tempo { bpm: (bpm + turn.signum() as f64 * 0.5).clamp(20.0, 400.0) });
        }
    }

    fn live_page(&mut self, ui: &mut Ui) {
        let show = self.show.clone();
        if self.live.page() >= show.pages.len() {
            ui.label(t("This show has no page for buttons yet."));
            if ui.button(t("Add a page")).clicked() {
                let ctx = ui.ctx().clone();
                self.act(&ctx, Action::NewPage);
            }
            return;
        }
        if self.editor.on {
            self.edit_page(ui);
            return;
        }
        if self.is_split() {
            return self.split_page(ui);
        }
        self.play_page(ui, self.live.page(), true);
    }

    /// The buttons and the cuelist of a page. What keys and dragged presets
    /// do belongs to the main window.
    fn play_page(&mut self, ui: &mut Ui, at: usize, main: bool) {
        let show = self.show.clone();
        let Some(page) = show.pages.get(at) else { return };
        self.sliders(ui, &show, at);
        let active: BTreeSet<Uuid> = self.live.read(|e| e.active_cues()).into_iter().collect();
        ScrollArea::both().id_salt("page").auto_shrink(false).show(ui, |ui| {
            let origin = ui.min_rect().min;
            let put = |r: &[f64; 4]| edit::put(origin, r);
            let mut area = Rect::from_min_size(origin, Vec2::ZERO);
            let whole = Rect::from_min_size(origin, ui.available_size());
            ui.interact(whole, ui.scope_id().with("ground"), Sense::click()).context_menu(|ui| {
                if ui.button(t("Edit page")).clicked() {
                    if at != self.live.page() {
                        self.run(Command::Page { page: page.name.clone(), fade: None });
                    }
                    self.set_editing(true);
                }
            });
            let mut places = vec![];
            for f in &page.frames {
                let r = put(&f.rect);
                area = area.union(r);
                ui.painter().rect_filled(r, 10, FRAME);
                label_in(ui, Rect::from_min_size(r.min + vec2(10.0, 7.0), vec2(r.width() - 20.0, 22.0)), &f.name, TEXT, Align2::LEFT_CENTER);
            }
            for b in &page.buttons {
                let Some(cue) = show.cues.get(&b.cue) else { continue };
                let r = put(&b.rect);
                area = area.union(r);
                places.push((b.cue, r));
                if b.fader {
                    let mut v = self.live.read(|e| e.cue_level(b.cue)).unwrap_or(0.0);
                    let (moved, k) = fader_at(ui, r, &cue.name, &mut v, b.vertical);
                    self.edit_from(&k, b.cue, Job::CueLevel { cue: b.cue });
                    if moved {
                        self.run(Command::CueLevel { cue: b.cue.to_string(), level: v });
                    }
                    let at = Rect::from_min_size(r.min + vec2(2.0, 4.0), vec2(r.width() - 4.0, 16.0));
                    label_in(ui, at, &cue.name, if v > 0.9 { INK } else { TEXT }, Align2::CENTER_CENTER);
                } else {
                    self.cue_key(ui, r, cue, active.contains(&b.cue));
                }
                if main && self.spot == Some(page::Spot::Cue(b.cue)) {
                    self.mark_spot(ui, r);
                }
            }
            if !page.cuelist.is_empty() {
                let left = area.right() + if area.width() > 0.0 { 14.0 } else { 0.0 };
                let mut list = ui.new_child(UiBuilder::new().max_rect(Rect::from_min_size(pos2(left, origin.y + 3.0), vec2(420.0, 9999.0))));
                self.cuelist(&mut list, at, page, &active);
                let whole = list.min_rect();
                area = area.union(whole.expand(4.0));
                if main && self.spot == Some(page::Spot::List) {
                    self.mark_spot(ui, whole);
                }
            }
            if main {
                self.drop_preset(ui, origin, whole.union(area), &places, None);
            }
            ui.allocate_rect(area, Sense::hover());
        });
    }

    /// The sliders of a page: whose, their values, and which.
    fn page_sliders<'a>(&self, show: &'a Show, page: usize) -> Vec<(String, &'a lichtwerk_core::Modifiers, Modifier)> {
        view::sliders(show, page).into_iter().flat_map(|s| {
            // Other programs can move some that have no slider of their own.
            self.live.read(|e| MODIFIERS.iter().map(|m| m.0).filter(|m| s.of.values.contains_key(m) || e.modifier(s.of, *m) != m.neutral())
                .map(|m| (if s.kind == "cuelist" { say(s.name) } else { s.name.to_string() }, s.of, m)).collect::<Vec<_>>())
        }).collect()
    }

    /// Sliders for the modifiers of the page, below its buttons.
    fn sliders(&mut self, ui: &mut Ui, show: &Show, page: usize) {
        let all = self.page_sliders(show, page);
        if all.is_empty() {
            return;
        }
        Panel::bottom(ui.scope_id().with("sliders")).exact_size(70.0).show_separator_line(false).frame(egui::Frame::NONE.inner_margin(Margin { top: 6, ..Margin::ZERO })).show(ui, |ui| {
            ScrollArea::horizontal().id_salt("sliders").auto_shrink(false).show(ui, |ui| ui.horizontal(|ui| {
                for (name, of, m) in all {
                    self.slider(ui, &name, of, m);
                }
            }));
        });
    }

    fn slider(&mut self, ui: &mut Ui, name: &str, of: &lichtwerk_core::Modifiers, m: Modifier) {
        let v = self.live.read(|e| e.modifier(of, m));
        let start = of.values.get(&m).copied().unwrap_or(m.neutral());
        let mut to = None;
        let mut begin = false;
        let all = panel(FRAME).inner_margin(Margin::symmetric(8, 3)).show(ui, |ui| {
            ui.set_width(150.0);
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 1.0;
                ui.horizontal(|ui| {
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let moved = (v - start).abs() > 1e-6;
                        let text = RichText::new(m.show(v)).small().color(if moved { ALERT } else { DIM });
                        let r = ui.add(Label::new(text).selectable(false).sense(Sense::click())).on_hover_text(t("Click to go back to where it starts"));
                        if r.clicked() {
                            to = Some(None);
                        }
                        ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                            ui.add(Label::new(RichText::new(t(m.label())).small()).selectable(false).truncate());
                        });
                    });
                });
                let mut place = m.place(v);
                ui.spacing_mut().slider_width = 150.0;
                ui.spacing_mut().interact_size.y = 15.0;
                let r = ui.add(Slider::new(&mut place, 0.0..=1.0).show_value(false).trailing_fill(m.place(m.neutral()) < 0.01));
                r.widget_info(|| WidgetInfo::slider(true, place, tf!("{} of {name}", t(m.label()))));
                if r.changed() {
                    // Easy to put back in the middle by hand.
                    let near = (place - m.place(m.neutral())).abs() < 0.015;
                    to = Some(Some(if near { m.neutral() } else { m.at(place) }));
                }
                r.context_menu(|ui| {
                    if ui.button(t("No change")).on_hover_text(t("Where the cue is as it was made")).clicked() {
                        to = Some(Some(m.neutral()));
                    }
                    begin = ui.button(t("Always start here")).clicked();
                    self.midi_menu(ui, Job::Modifier { of: of.id, modifier: m });
                });
                ui.add(Label::new(RichText::new(name).small().color(DIM)).selectable(false).truncate());
            });
        });
        if self.spot_slider == Some((of.id, m)) {
            self.mark_slider(ui, all.response.rect);
        }
        if let Some(value) = to {
            self.run(Command::Modify { of: of.id, modifier: m, value });
        }
        if begin {
            let mut new = of.clone();
            new.values.insert(m, v);
            let r = self.live.edit("Change slider", |s| s.set_modifiers(new));
            self.edited(r, t("The slider starts here from now on"));
        }
    }

    fn cue_key(&mut self, ui: &mut Ui, r: Rect, cue: &Cue, on: bool) {
        let k = key(ui, r, &cue.name, &self.colors[&cue.id], on);
        if self.edit_from(&k, cue.id, Job::Cue { cue: cue.id, how: How::Toggle }) {
            return;
        }
        let id = cue.id.to_string();
        if !cue.flash {
            if k.clicked() {
                self.run(Command::Toggle { cue: id, fade: None });
            }
        } else if k.is_pointer_button_down_on() && self.flashing.is_none() {
            self.flashing = Some((cue.id, ui.ctx().viewport_id()));
            self.run(Command::Activate { cue: id, fade: None });
        }
    }

    /// Opens a cue in edit mode, by its context menu or a click with Cmd or Ctrl.
    fn edit_from(&mut self, k: &Response, cue: Uuid, job: Job) -> bool {
        k.context_menu(|ui| {
            if ui.button(t("Edit cue")).clicked() {
                self.select_cue(cue);
            }
            self.midi_menu(ui, job);
        });
        let command = k.ctx.input(|i| i.modifiers.command);
        if command && k.clicked() {
            self.select_cue(cue);
        }
        command
    }

    fn cuelist(&mut self, ui: &mut Ui, at: usize, page: &Page, active: &BTreeSet<Uuid>) {
        let state = self.live.cuelist_of(at);
        let main = at == self.live.page();
        let of = || Some(page.name.clone()).filter(|_| !main);
        ui.horizontal(|ui| {
            let mut k = |ui: &mut Ui, icon: Icon, name: &str, c: Command, job: Job| {
                let r = icons::large(ui, icon, name, vec2(96.0, 34.0));
                r.context_menu(|ui| self.midi_menu(ui, job));
                if r.clicked() {
                    self.run(c);
                }
            };
            let go = |back| Command::Go { page: Some(page.name.clone()), back, fade: None };
            k(ui, Icon::Back, t("Back"), go(true), Job::CuelistBack);
            k(ui, Icon::Next, t("Go"), go(false), Job::CuelistNext);
            let paused = state.is_some_and(|s| s.paused);
            k(ui, if paused { Icon::Play } else { Icon::Pause }, if paused { t("Resume") } else { t("Pause") }, Command::PauseCuelist { page: of(), on: None }, Job::CuelistPause);
            k(ui, if state.is_some() { Icon::Stop } else { Icon::Play }, if state.is_some() { t("Stop") } else { t("Start") }, Command::RunCuelist { page: of(), on: None }, Job::CuelistStartStop);
        });
        // Only the page of the main window can be faded by hand.
        if main {
            let (r, _) = ui.allocate_exact_size(vec2(410.0, 26.0), Sense::hover());
            let (moved, k) = crossfader(ui, r, self.live.crossfader(), state.is_some());
            k.context_menu(|ui| self.midi_menu(ui, Job::Crossfade));
            if let Some(level) = moved {
                self.run(Command::Crossfade { level, back: ui.input(|i| i.modifiers.shift), pick_up: false });
            }
        }
        let show = self.show.clone();
        let closed = self.closed.clone();
        for row in page.rows(|g| closed.contains(&g)) {
            let (whole, _) = ui.allocate_exact_size(vec2(410.0, 28.0), Sense::hover());
            let (cue, depth) = match row {
                Row::Group { group, depth } => {
                    let on = group.cues.iter().find(|c| active.contains(c)).and_then(|c| show.cues.get(c)).map(|c| c.name.as_str());
                    if self.group_row(ui, whole.with_min_x(whole.left() + depth as f32 * 14.0), group, on).clicked() {
                        self.open_or_close(group.id);
                    }
                    continue;
                }
                Row::Cue { cue, depth } => (cue, depth),
            };
            let Some(cue) = show.cues.get(&cue) else { continue };
            let r = whole.with_min_x(whole.left() + depth as f32 * 14.0);
            let on = active.contains(&cue.id);
            let k = key(ui, r, &cue.name, &self.colors[&cue.id], on);
            if let Some((held, all)) = state.filter(|s| s.cue == cue.id).and_then(|s| s.hold) {
                // How much of the hold time is over.
                let share = if all > 0.0 { (held / all) as f32 } else { 1.0 };
                let line = Rect::from_min_size(r.left_bottom() - vec2(0.0, 5.0), vec2(r.width() * share, 3.0));
                ui.painter().rect_filled(line.translate(vec2(1.0, 0.0)), 1, Color32::from_rgb(90, 95, 220));
            }
            let c = if on { Color32::from_rgb(60, 60, 90) } else { DIM };
            label_in(ui, r.shrink2(vec2(10.0, 0.0)), &edit::times(cue), c, Align2::RIGHT_CENTER);
            let job = Job::Cue { cue: cue.id, how: How::On };
            if !self.edit_from(&k, cue.id, job) && k.clicked() {
                self.run(Command::Toggle { cue: cue.id.to_string(), fade: None });
            }
        }
    }

    fn design(&mut self, ui: &mut Ui) {
        let show = self.show.clone();
        let lights: Vec<&Fixture> = show.fixtures.iter().filter(|f| self.selected.contains(&f.id)).collect();
        let Some(first) = lights.first() else {
            ui.centered_and_justified(|ui| ui.label(RichText::new(t("Select lights in the preview to change them.")).color(DIM)));
            return;
        };
        if self.spread.is_some() {
            return self.spread_panel(ui);
        }
        // Offer what the first light can do; the rest take what they have.
        let can = view::controls(&show, first);
        let has = |k: &str| can.get(k).is_some();
        let targets = self.targets();
        let single = targets.iter().any(|t| !t.1.is_empty());
        // Show what the first of the picked LEDs does.
        let (shown, beam) = targets.first().and_then(|(id, leds)| {
            let f = show.fixtures.iter().find(|f| f.id == *id)?;
            Some((f, leds.first().and_then(|n| show.leds(f).get(n - 1)?.first().copied()).unwrap_or(0)))
        }).unwrap_or((*first, 0));
        let now: Props = self.live.read(|e| e.resolved().get(&shown.id).and_then(|b| b.get(beam as usize)).cloned()).unwrap_or_default();
        let by_hand: Vec<FixtureLook> = self.live.read(|e| lights.iter().filter_map(|f| e.overrides.get(&f.id).cloned()).collect());
        let own: Vec<&FixtureLook> = lights.iter().filter_map(|f| show.defaults.get(&f.id)).collect();
        let asked: std::cell::Cell<Option<(Fallback, &'static [Feature])>> = Default::default();
        let num = |p: Prop| now.get(&p).and_then(Value::num);
        let mut set: Vec<(&str, serde_json::Value)> = vec![];
        let all: Vec<serde_json::Value> = lights.iter().map(|f| view::controls(&show, f)).collect();
        ScrollArea::horizontal().id_salt("design").auto_shrink(false).show(ui, |ui| ui.horizontal_top(|ui| {
            let h = (ui.available_height() - 6.0).max(120.0);
            let card = |ui: &mut Ui, title: &str, w: f32, about: &'static [Feature], add: &mut dyn FnMut(&mut Ui)| {
                panel(FRAME).show(ui, |ui| {
                    ui.set_width(w);
                    ui.set_height(h - 20.0);
                    ui.vertical(|ui| {
                        let any = |l: &FixtureLook| !part(l, about).is_empty();
                        let (set, own) = (by_hand.iter().any(any), own.iter().any(|l| any(l)));
                        let (menu, _) = egui::containers::menu::MenuButton::from_button(egui::Button::new(crate::theme::title(title)).frame(false)).ui(ui, |ui| {
                            for (label, what, can, hint) in [
                                (k("Use as default"), Fallback::Set, set, k("These lights do this whenever nothing else tells them what to do")),
                                (k("Set to default"), Fallback::Load, own, k("Take the default as if it was set by hand")),
                                (k("Forget default"), Fallback::Reset, own, k("Go back to what these lights do out of the box")),
                            ] {
                                if ui.add_enabled(can, egui::Button::new(t(label))).on_hover_text(t(hint)).on_disabled_hover_text(if what == Fallback::Set { t("Change it first") } else { t("There is no default of your own") }).clicked() {
                                    asked.set(Some((what, about)));
                                }
                            }
                        });
                        let at = menu.rect.right_center() + vec2(7.0, 1.0);
                        let c = if own { Color32::from_rgb(120, 200, 255) } else { DIM };
                        ui.painter().add(Shape::convex_polygon(vec![at + vec2(-3.5, -2.0), at + vec2(3.5, -2.0), at + vec2(0.0, 2.5)], c, Stroke::NONE));
                        menu.on_hover_text(if own { t("Has a default of your own. Click to change it") } else { t("Click for default values") });
                        // Not everything can differ from LED to LED.
                        if single && !about.iter().any(|a| match a {
                            Feature::Dimmer => show.reach(shown, &Prop::Dimmer, &[beam]).is_some(),
                            Feature::Color => [Prop::Color, Prop::ColorWheel(0)].iter().any(|p| show.reach(shown, p, &[beam]).is_some()),
                            Feature::Position => show.reach(shown, &Prop::Pan, &[beam]).or(show.reach(shown, &Prop::Tilt, &[beam])).is_some(),
                            Feature::Shutter => show.reach(shown, &Prop::Shutter, &[beam]).is_some(),
                            _ => false,
                        }) {
                            ui.label(RichText::new(t("Whole light")).size(10.0).color(DIM));
                        }
                        add(ui);
                    });
                });
            };
            if has("dimmer") {
                card(ui, t("Dimmer"), 56.0, &[Feature::Dimmer, Feature::Shutter], &mut |ui| {
                    let mut v = num(Prop::Dimmer).unwrap_or(0.0);
                    if fader(ui, ui.available_rect_before_wrap(), t("Dimmer"), &mut v, true) {
                        set.push(("dimmer", json!(v)));
                    }
                });
            }
            if has("color") {
                card(ui, t("Colour"), 206.0, &[Feature::Color], &mut |ui| {
                    let slots: Vec<String> = can["color"]["wheel"].as_array().into_iter().flatten().filter_map(|s| s.as_str().map(String::from)).collect();
                    let current = view::color_of(&now);
                    let spin = &can["color_spin"]["turns_per_second"];
                    // The favourites below, with the button for more, take a row for every ten.
                    let below = 12.0 + 20.0 * (self.show.favorites.len() / 10 + 1) as f32 + if slots.is_empty() || spin.is_array() { 46.0 } else { 0.0 };
                    let side = (ui.available_height() - below).clamp(90.0, ui.available_width());
                    ui.vertical_centered(|ui| {
                        if slots.is_empty() {
                            // Follow the light, but keep the hue when it is grey or black.
                            if let Some(c) = current.as_ref().map(|c| hex(c)).filter(|c| Color32::from(self.picked) != *c && !ui.input(|i| i.pointer.any_down())) {
                                self.picked = c.into();
                            }
                            let mut new = crate::wheel::disc(ui, side, &mut self.picked);
                            let mut v = self.picked.v as f64 * 100.0;
                            if slide(ui, t("Lightness"), &mut v, (0.0, 100.0), " %", 0).changed() {
                                self.picked.v = v as f32 / 100.0;
                                new = true;
                            }
                            if new {
                                let c = Color32::from(self.picked);
                                set.push(("color", json!(format!("#{:02x}{:02x}{:02x}", c.r(), c.g(), c.b()))));
                            }
                        } else {
                            let slots: Vec<String> = slots.into_iter().filter(|s| s.starts_with('#')).collect();
                            if let Some(i) = crate::wheel::slots(ui, side, &slots, match now.get(&Prop::ColorWheel(0)) { Some(Value::State(s)) => Some(s), _ => None }) {
                                set.push(("color", json!(slots[i])));
                            }
                            if let (Some(lo), Some(hi)) = (spin[0].as_f64(), spin[1].as_f64()) {
                                let mut v = view::color_spin(&now).clamp(lo, hi);
                                if slide(ui, t("Colour wheel turns per second"), &mut v, (lo, hi), "", 2).on_hover_text(t("Runs through all colours of the wheel")).changed() {
                                    set.push(("color_spin", json!(if v.abs() < (hi - lo) * 0.02 { 0.0 } else { v })));
                                }
                            }
                        }
                    });
                    self.favorites(ui, &now);
                });
            }
            if has("pan") && has("tilt") {
                card(ui, t("Position"), 240.0, &[Feature::Position], &mut |ui| {
                    let range = |k: &str| can[k]["degrees"][1].as_f64().unwrap_or(0.0);
                    let (pr, tr) = (range("pan"), range("tilt"));
                    let (pan, tilt) = (num(Prop::Pan).unwrap_or(0.0), num(Prop::Tilt).unwrap_or(0.0));
                    let mut pad = ui.available_rect_before_wrap();
                    pad.max.y -= if has("move_speed") { 66.0 } else { 24.0 };
                    let spot = |pan: f64, tilt: f64| vec2((pan / pr.max(1.0)) as f32, -(tilt / tr.max(1.0)) as f32);
                    let others: Vec<Vec2> = self.live.read(|e| lights.iter().skip(1).filter_map(|f| {
                        let b = e.resolved().get(&f.id)?.first()?;
                        let n = |p: Prop| b.get(&p).and_then(Value::num);
                        Some(spot(n(Prop::Pan)?, n(Prop::Tilt)?))
                    }).collect());
                    let light = view::color_of(&now).map_or(Color32::WHITE, |c| hex(&c));
                    if let Some(to) = crate::wheel::aim(ui, pad, spot(pan, tilt), &others, light) {
                        set.push(("pan", json!(to.x as f64 * pr)));
                        set.push(("tilt", json!(-to.y as f64 * tr)));
                    }
                    let line = Rect::from_min_max(pad.left_bottom(), pos2(pad.right(), pad.bottom() + 24.0));
                    label_in(ui, line, &tf!("Pan {pan:.0}°, tilt {tilt:.0}°"), DIM, Align2::LEFT_CENTER);
                    if has("move_speed") {
                        let mut v = view::move_speed(&now);
                        let row = Rect::from_min_max(pos2(pad.left(), pad.bottom() + 26.0), pos2(pad.right(), pad.bottom() + 66.0));
                        if slide(&mut ui.new_child(UiBuilder::new().max_rect(row)), t("Moving speed"), &mut v, (0.0, 1.0), "", 2).changed() {
                            set.push(("move_speed", json!(v)));
                        }
                    }
                });
            }
            if BEAM.iter().any(|k| has(k)) {
                let list = |k: &str| -> Vec<&str> { can[k].as_array().into_iter().flatten().filter_map(|s| s.as_str()).collect() };
                let other = |k: &str| num(Prop::Other(k.into())).unwrap_or(1.0);
                let hertz = |k: &str| (can[k]["hertz"][0].as_f64().unwrap_or(1.0), can[k]["hertz"][1].as_f64().unwrap_or(10.0));
                let frost = match now.get(&Prop::Other("frostState".into())) { Some(Value::State(s)) if pulses(s) => s.as_str(), _ => "linear" };
                let way = match now.get(&Prop::Shutter) { Some(Value::State(s)) => s.as_str(), _ => "closed" };
                let deg = |i: usize| can["zoom"]["degrees"][i].as_f64().unwrap_or(0.0);
                let strobe = if way == "strobe" { num(Prop::StrobeSpeed).unwrap_or(0.0) } else { 0.0 };
                let speed = if pulses(way) { other("shutterPulseSpeed") } else { num(Prop::StrobeSpeed).unwrap_or(1.0) };
                // Key, name, value, range, unit, digits after the point.
                let mut rows = vec![
                    ("zoom", k("Zoom"), num(Prop::Zoom).unwrap_or(deg(0)), (deg(0), deg(1)), "°", 0),
                    ("focus", k("Focus"), num(Prop::Focus).unwrap_or(0.5), (0.0, 1.0), "", 2),
                    ("iris", k("Iris"), num(Prop::Iris).unwrap_or(1.0), (0.0, 1.0), "", 2),
                    ("frost", k("Frost"), num(Prop::Frost).unwrap_or(0.0), (0.0, 1.0), "", 2),
                    ("frost_pulse_hz", k("Frost pulse speed"), other("frostPulseSpeed"), hertz("frost_pulse_hz"), " Hz", 1),
                    ("fog", k("Fog"), num(Prop::Fog).unwrap_or(0.0), (0.0, 1.0), "", 2),
                    ("strobe_hz", k("Strobe"), strobe, (0.0, 25.0), " Hz", 0),
                    ("random_speed", k("Speed"), speed, (0.0, 1.0), "", 2),
                    ("pulse_hz", k("Pulse speed"), speed, hertz("pulse_hz"), " Hz", 1),
                ];
                rows.retain(|r| has(r.0) && match r.0 {
                    "frost_pulse_hz" => frost != "linear",
                    "random_speed" => random_shutter(way),
                    "pulse_hz" => pulses(way) && !random_shutter(way),
                    _ => true,
                });
                // Pulses and the like have a list; open, closed and strobe do without.
                let ways = Some(list("shutter")).filter(|l| l.iter().any(|w| !matches!(*w, "open" | "closed" | "strobe")));
                let lists = [("frost_pulse", k("Frost pulse"), frost, Some(list("frost_pulse")).filter(|_| has("frost_pulse"))), ("shutter", k("Shutter"), way, ways)];
                let cells = rows.len() + lists.iter().filter(|l| l.3.is_some()).count();
                let cols = if cells > 4 { 2 } else { 1 };
                card(ui, t("Beam"), if cols == 2 { 340.0 } else { 180.0 }, &[Feature::Zoom, Feature::Focus, Feature::Iris, Feature::Frost, Feature::Fog, Feature::Shutter], &mut |ui| {
                    ui.spacing_mut().item_spacing = vec2(20.0, 8.0);
                    ui.columns(cols, |ui| {
                        let mut n = 0;
                        let mut next = || { n += 1; ((n - 1) * cols / cells).min(cols - 1) };
                        for (key, label, v, (lo, hi), unit, digits) in &rows {
                            let mut v = v.clamp(*lo, *hi);
                            if slide(&mut ui[next()], t(label), &mut v, (*lo, *hi), unit, *digits).changed() {
                                set.push((key, json!(v)));
                            }
                        }
                        for (key, label, on, ways) in &lists {
                            let Some(ways) = ways else { continue };
                            let ui = &mut ui[next()];
                            ui.vertical(|ui| {
                                ui.spacing_mut().item_spacing.y = 3.0;
                                ui.label(RichText::new(t(label)).size(12.0).color(DIM));
                                ComboBox::from_id_salt(key).width(ui.available_width()).selected_text(shutter(on)).show_ui(ui, |ui| {
                                    for (i, w) in ways.iter().enumerate().filter(|(i, w)| !ways[..*i].contains(w) && !w.starts_with("mode")) {
                                        if ui.push_id(i, |ui| ui.selectable_label(on == w, shutter(w))).inner.clicked() {
                                            set.push((key, json!(w)));
                                        }
                                    }
                                });
                            });
                        }
                    });
                });
            }
            let extra: Vec<_> = view::EMITTERS.iter().filter(|e| has(e.0)).collect();
            if !extra.is_empty() || ["color_temperature", "green", "white_to_color"].iter().any(|k| has(k)) {
                card(ui, t("White and more"), 190.0, &[Feature::Color], &mut |ui| {
                    let mut slide = |ui: &mut Ui, key: &'static str, label: &str, v: f64, lo: f64, hi: f64, unit: &str| {
                        let mut v = v.clamp(lo, hi);
                        if slide(ui, label, &mut v, (lo, hi), unit, if hi > 1.0 { 0 } else { 2 }).changed() {
                            set.push((key, json!(v)));
                        }
                    };
                    if has("color_temperature") {
                        let end = |i: usize| can["color_temperature"]["kelvin"][i].as_f64().unwrap_or(5600.0);
                        let v = num(Prop::ColorTemperature).or(ui.data(|d| d.get_temp(Id::unique("kelvin")))).unwrap_or(5600.0);
                        slide(ui, "color_temperature", t("Warm to cold"), v, end(0), end(1), " K");
                    }
                    for (key, prop, _, label) in &extra {
                        slide(ui, key, t(label), num(prop.clone()).unwrap_or(0.0), 0.0, 1.0, "");
                    }
                    if has("green") {
                        slide(ui, "green", t("Green"), num(Prop::GreenSaturation).unwrap_or(0.0), -1.0, 1.0, "");
                    }
                    if has("white_to_color") {
                        slide(ui, "white_to_color", t("White to colour"), num(Prop::XfadeToColor).unwrap_or(1.0), 0.0, 1.0, "");
                    }
                });
                // Where white is mixed from colours, nothing else knows the number.
                if let Some(k) = set.iter().find(|s| s.0 == "color_temperature").and_then(|s| s.1.as_f64()) {
                    ui.data_mut(|d| d.insert_temp(Id::unique("kelvin"), k));
                }
            }
            for w in view::WHEELS.iter().filter(|w| has(w.keys[0])) {
                card(ui, t(w.label), (if w.gobo { 236.0 } else { 130.0 }) + if turns(&can, w).iter().any(|t| t.is_some()) { 190.0 } else { 0.0 }, if w.gobo { &[Feature::Gobo] } else { &[Feature::Prism] }, &mut |ui| wheel_card(ui, w, &all, &w.now(&now), &can, &mut set));
            }
            if has("own") {
                card(ui, t("Programs and settings"), 230.0, &[Feature::Own], &mut |ui| extra::settings_card(ui, &show, shown, &now, &mut set));
            }
            if lights.iter().any(|f| !show.commands(f).is_empty()) {
                panel(FRAME).show(ui, |ui| {
                    ui.set_width(180.0);
                    ui.set_height(h - 20.0);
                    ui.vertical(|ui| {
                        ui.label(title(t("Commands")));
                        self.command_card(ui, &lights);
                    });
                });
            }
        }));
        if let Some((what, about)) = asked.take() {
            self.default_values(what, about);
        }
        if set.is_empty() {
            return;
        }
        let new = |k: &str, old: Prop| set.iter().find(|s| s.0 == k).and_then(|s| s.1.as_f64()).or(num(old));
        if set.iter().any(|s| s.0 == "pan") {
            self.aimed = new("pan", Prop::Pan).zip(new("tilt", Prop::Tilt)).map(|(p, t)| (first.id, p, t));
        }
        for (id, leds) in targets {
            let Some(f) = lights.iter().find(|f| f.id == id) else { continue };
            let own = view::controls(&show, f);
            let values: BTreeMap<String, serde_json::Value> = set.iter()
                .filter(|(k, v)| own.get(*k).is_some_and(|o| o.as_array().is_none_or(|a| !v.is_string() || a.contains(v))))
                // Lights with other programs keep out of it.
                .filter(|(k, v)| *k != "own" || view::parse_values(&show, f, &[(k.to_string(), v.clone())].into()).is_ok())
                .map(|(k, v)| {
                    // Heads with a smaller range go as far as they can.
                    let range = ["degrees", "turns_per_second", "shakes_per_second", "kelvin"].iter().map(|u| &own[*k][*u]).find(|r| r.is_array()).unwrap_or(&serde_json::Value::Null);
                    let v = match (v.as_f64(), range[0].as_f64(), range[1].as_f64()) {
                        (Some(v), Some(lo), Some(hi)) => json!(v.clamp(lo, hi)),
                        _ => v.clone(),
                    };
                    (k.to_string(), v)
                })
                .collect();
            if !values.is_empty() {
                self.run(Command::SetFixtures { fixtures: vec![f.id.to_string()], values, leds });
            }
        }
    }

    /// What the menu of a card asks for.
    fn default_values(&mut self, what: Fallback, about: &[Feature]) {
        let ids: Vec<Uuid> = self.selected.iter().copied().collect();
        match what {
            Fallback::Set => {
                let hand: Look = self.live.read(|e| e.overrides.iter().filter(|(l, _)| ids.contains(l)).map(|(l, v)| (*l, v.clone())).collect());
                let r = self.live.edit("Set default values", |s| s.set_defaults(&hand, about));
                self.edited(r, t("These lights do this from now on when nothing else tells them what to do"));
            }
            Fallback::Reset => {
                let r = self.live.edit("Forget default values", |s| s.reset_defaults(&ids, about));
                self.edited(r, t("Back to what these lights do out of the box"));
            }
            Fallback::Load => {
                let show = self.show.clone();
                for f in show.fixtures.iter().filter(|f| ids.contains(&f.id)) {
                    if let Some(look) = show.defaults.get(&f.id).map(|l| part(l, about)).filter(|l| !l.is_empty()) {
                        self.run(Command::Paste { fixtures: vec![f.id], look, beams: show.beam_count(f) });
                    }
                }
            }
        }
    }

    fn edit_bar(&mut self, ui: &mut Ui) {
        if !self.editor.on {
            if ui.add_enabled(!self.is_locked(), egui::Button::new(t("Edit page"))).on_hover_text(t("Arrange buttons and change cues")).clicked() {
                self.set_editing(true);
            }
            return;
        }
        if ui.add(egui::Button::new(t("Done")).fill(ui.visuals().selection.bg_fill)).clicked() {
            self.set_editing(false);
        }
        let ctx = ui.ctx().clone();
        if ui.button(t("New page")).clicked() {
            self.act(&ctx, Action::NewPage);
        }
        if self.show.pages.is_empty() {
            return;
        }
        if ui.button(t("New list cue")).on_hover_text(t("Cues in the list run one after the other")).clicked() {
            let after = self.editor.cues.first().copied();
            self.new_cue("", None, lichtwerk_live::Place::List(after));
        }
        if ui.button(t("New frame")).clicked() {
            self.new_frame();
        }
        if ui.button(t("New button")).on_hover_text(t("Takes over palette presets that are on and values set by hand")).clicked() {
            self.act(&ctx, Action::NewCue);
        }
    }

    fn palette(&mut self, ui: &mut Ui) {
        let on: BTreeSet<Uuid> = self.live.read(|e| e.active_presets()).into_iter().collect();
        let show = self.show.clone();
        let mut hit = None;
        let mut update = None;
        let mut button = None;
        let mut learn = None;
        let mut act = None;
        if !show.fixtures.is_empty() {
            ui.horizontal(|ui| {
                let half = vec2((ui.available_width() - ui.spacing().item_spacing.x) / 2.0, 28.0);
                if ui.add(egui::Button::new(t("New effect")).min_size(half)).on_hover_text(t("Rainbows, chases, movements and more")).clicked() {
                    self.choose_effect(None);
                }
                if ui.add(egui::Button::new(t("New sequence")).min_size(half)).on_hover_text(t("Presets one after the other")).clicked() {
                    self.new_sequence(vec![]);
                }
            });
        }
        let seen = self.seek_bar(ui, &show);
        ScrollArea::vertical().id_salt("palette").auto_shrink(false).show(ui, |ui| {
            if show.palette.is_empty() {
                ui.label(RichText::new(t("Presets of the show appear here.")).color(DIM));
            }
            if seen.as_ref().is_some_and(|s| s.is_empty()) {
                ui.label(RichText::new(if self.seek.unused { t("Every preset is used in a cue or sequence.") } else { t("No preset is called that.") }).color(DIM));
            }
            self.nodes(ui, &show, &show.palette, &on, &seen, 0, &mut hit, &mut update, &mut button, &mut learn, &mut act);
        });
        self.seek.done(ui.ctx());
        match act {
            Some((_, Do::Cue(page, cue))) => self.show_cue(page, cue),
            Some((id, Do::Edit)) => self.edit_preset(id),
            Some((id, Do::Sequence)) => self.new_sequence(vec![id]),
            Some((preset, Do::Send)) => self.add_sending(Job::Preset { preset, how: How::Toggle }),
            Some((id, Do::Copy)) => self.copy_preset(id),
            Some((id, Do::Delete)) => self.delete_preset(id),
            None => {}
        }
        if let Some(p) = update {
            let r = self.live.update_preset(p);
            self.edited(r, t("Preset updated"));
        }
        if let Some(preset) = learn {
            self.midi.learn(true);
            self.learning = Some(Job::Preset { preset, how: How::Toggle });
        }
        if let Some(p) = button {
            self.new_cue(&edit::preset_name(&show, &p), Some(vec![p]), lichtwerk_live::Place::Button(None));
        }
        if let Some(preset) = hit {
            self.run(Command::TogglePreset { preset });
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn nodes(
        &self, ui: &mut Ui, show: &Show, nodes: &[PaletteNode], on: &BTreeSet<Uuid>, seen: &Option<BTreeSet<Uuid>>, depth: usize, hit: &mut Option<Uuid>, update: &mut Option<Uuid>,
        button: &mut Option<Uuid>, learn: &mut Option<Uuid>, act: &mut Option<(Uuid, Do)>,
    ) {
        for (i, n) in nodes.iter().enumerate() {
            match n {
                PaletteNode::Group { name, children, .. } => {
                    let has = |ok: &dyn Fn(&Uuid) -> bool| holds(children, ok);
                    if seen.as_ref().is_some_and(|s| !has(&|p| s.contains(p))) {
                        continue;
                    }
                    let to_show = self.seek.fresh().is_some_and(|f| has(&|p| *p == f));
                    let id = ui.make_persistent_id((depth, i, name, seen.is_some()));
                    let mut fold = collapsing_header::CollapsingState::load_with_default_open(ui.ctx(), id, depth == 0 || seen.is_some());
                    if to_show {
                        fold.set_open(true);
                    }
                    let (r, k) = ui.allocate_exact_size(vec2(ui.available_width(), 26.0), Sense::click());
                    k.widget_info(|| WidgetInfo::selected(Role::Button, true, fold.is_open(), name));
                    if k.clicked() {
                        fold.toggle(ui);
                    }
                    if k.hovered() || k.has_focus() {
                        ui.painter().rect_filled(r, 7, mix(PANEL, KEY, 0.6));
                    }
                    let turn = emath::Rot2::from_angle(fold.openness(ui.ctx()) * std::f32::consts::TAU / 4.0);
                    let tip = pos2(r.left() + 9.0, r.center().y);
                    let corners = [vec2(-2.5, -4.0), vec2(3.0, 0.0), vec2(-2.5, 4.0)].map(|v| tip + turn * v);
                    ui.painter().add(Shape::convex_polygon(corners.to_vec(), DIM, Stroke::NONE));
                    icons::paint(ui.painter(), Icon::Folder, pos2(r.left() + 25.0, r.center().y), 14.0, FOLDER);
                    label_in(ui, r.with_min_x(r.left() + 38.0), name, TEXT, Align2::LEFT_CENTER);
                    fold.show_body_unindented(ui, |ui| {
                        egui::Frame::NONE.inner_margin(Margin { left: 16, ..Margin::ZERO })
                            .show(ui, |ui| self.nodes(ui, show, children, on, seen, depth + 1, hit, update, button, learn, act));
                    });
                }
                PaletteNode::Preset(id) => {
                    let Some(p) = show.presets.get(id).filter(|_| seen.as_ref().is_none_or(|s| s.contains(id))) else { continue };
                    let (r, k) = ui.allocate_exact_size(vec2(ui.available_width(), 26.0), Sense::click_and_drag());
                    if self.seek.found == Some(*id) {
                        ui.painter().rect_stroke(r, 7, Stroke::new(1.5, MARK), StrokeKind::Inside);
                        if self.seek.fresh().is_some() {
                            k.scroll_to_me(Some(Align::Center));
                        }
                    }
                    k.dnd_set_drag_payload(*id);
                    let active = on.contains(id);
                    k.widget_info(|| WidgetInfo::selected(Role::Button, true, active, &p.name));
                    let fill = if active { Color32::WHITE } else if k.hovered() { KEY } else { Color32::TRANSPARENT };
                    ui.painter().rect_filled(r, 7, fill);
                    let dot = pos2(r.left() + 13.0, r.center().y);
                    let text = if active { INK } else { TEXT };
                    let colors = &self.colors[id];
                    let soft = if active { INK } else { DIM };
                    match &p.body {
                        PresetBody::Sequence(_) => icons::paint(ui.painter(), Icon::Steps, dot + vec2(2.0, 0.0), 14.0, soft),
                        // Looks show their colours, others what they are.
                        PresetBody::Look { .. } if !colors.is_empty() => for (j, c) in colors.iter().take(3).enumerate().rev() {
                            ui.painter().circle(dot + vec2(j as f32 * 4.0 - 2.0, 0.0), 5.5, hex(c), Stroke::new(1.0, if active { Color32::WHITE } else { PANEL }));
                        },
                        PresetBody::Look { effects, .. } if !effects.is_empty() => icons::paint(ui.painter(), Icon::Effect, dot + vec2(2.0, 0.0), 14.0, soft),
                        PresetBody::Look { .. } => {
                            ui.painter().circle_stroke(dot + vec2(1.0, 0.0), 4.5, Stroke::new(1.5, soft));
                        }
                    }
                    label_in(ui, Rect::from_min_max(pos2(r.left() + 32.0, r.top()), r.max), &p.name, text, Align2::LEFT_CENTER);
                    if k.clicked() {
                        *hit = Some(*id);
                    }
                    k.context_menu(|ui| {
                        for (label, what) in [(lang::k("Edit preset"), Do::Edit), (lang::k("New sequence with this preset"), Do::Sequence), (lang::k("Duplicate"), Do::Copy), (lang::k("Delete"), Do::Delete)] {
                            // Sequences cannot be steps.
                            if (what != Do::Sequence || matches!(p.body, PresetBody::Look { .. })) && ui.button(t(label)).clicked() {
                                *act = Some((*id, what));
                            }
                        }
                        let (cues, sequences) = (show.cues_with(*id), show.sequences_with(*id));
                        ui.add_enabled_ui(!cues.is_empty() || !sequences.is_empty(), |ui| ui.menu_button(t("Where it is used"), |ui| {
                            ScrollArea::vertical().max_height(320.0).show(ui, |ui| {
                                for (page, cue) in cues {
                                    let label = if show.pages.len() > 1 { format!("{}: {}", show.pages[page].name, show.cues[&cue].name) } else { show.cues[&cue].name.clone() };
                                    if ui.button(label).clicked() {
                                        *act = Some((*id, Do::Cue(page, cue)));
                                    }
                                }
                                for s in sequences {
                                    if ui.button(tf!("Sequence {}", show.presets[&s].name)).clicked() {
                                        *act = Some((s, Do::Edit));
                                    }
                                }
                            });
                        }));
                        ui.separator();
                        if ui.button(t("New button with this preset")).clicked() {
                            *button = Some(*id);
                        }
                        if ui.button(t("Update with values set by hand")).clicked() {
                            *update = Some(*id);
                        }
                        if ui.button(t("Assign MIDI control")).clicked() {
                            *learn = Some(*id);
                        }
                        if ui.button(t("Send MIDI with this")).clicked() {
                            *act = Some((*id, Do::Send));
                        }
                    });
                }
            }
        }
    }

    /// What is chosen in the window.
    fn wire(&self) -> Result<Wire, String> {
        let text = self.address.trim();
        let ip = text.parse::<std::net::Ipv4Addr>().ok();
        let maybe = |empty: &str| if ip.is_some() || text.is_empty() { Ok(ip) } else { Err(tf!("enter an address like 192.168.1.50, or leave it empty for {empty}")) };
        Ok(match self.protocol {
            Protocol::Usb => Wire::Usb { port: self.port.clone(), device: self.device, universe: self.usb_universe() },
            Protocol::ArtNet => Wire::ArtNet { address: ip.ok_or(t("enter the address of the Art-Net device, like 192.168.1.50"))? },
            Protocol::Sacn => Wire::Sacn { address: maybe(t("multicast"))?, priority: self.show.universes.first().map_or(100, |u| u.priority) },
            Protocol::EspNet => Wire::EspNet { address: maybe(tx("everyone in the network", "send to"))? },
            Protocol::Ola => Wire::Ola { address: maybe(tx("this computer", "send to"))? },
        })
    }

    /// The one that is chosen, or the first of the show.
    fn usb_universe(&self) -> u16 {
        let all = &self.show.universes;
        all.iter().find(|u| u.number == self.usb_universe).or(all.first()).map_or(1, |u| u.number)
    }

    fn connect(&mut self) {
        match self.wire() {
            Ok(w) if self.wires.contains(&w) => self.tell(t("This connection is there already").into(), false),
            Ok(w) => {
                self.attach(w);
                self.keep_wires();
            }
            Err(e) => self.tell(tf!("Not connected: {e}"), true),
        }
    }

    fn dmx_inputs(&mut self, ui: &mut Ui) {
        ui.label(crate::theme::title(t("DMX input")));
        ui.label(RichText::new(t("Buttons and faders of a lighting desk can control cues, like those of a MIDI controller.")).color(DIM));
        let mut all = self.dmx_in.sources();
        let before = all.len();
        for (s, heard) in self.dmx_in.status() {
            ui.horizontal(|ui| {
                let x = crate::icons::cross(ui);
                x.widget_info(|| WidgetInfo::labeled(Role::Button, true, tf!("Remove {}", say(&s.name()))));
                if x.clicked() {
                    all.retain(|a| *a != s);
                }
                ui.label(say(&s.name()));
                match heard.last {
                    _ if heard.problem.is_some() => {}
                    Some(t) if t.elapsed() < Duration::from_secs(3) => drop(ui.label(RichText::new(lang::t("receiving")).color(DIM))),
                    Some(_) => drop(ui.label(RichText::new(t("nothing just now")).color(DIM))),
                    None => drop(ui.label(RichText::new(t("nothing received yet")).color(DIM))),
                }
            });
            if let Some(p) = heard.problem {
                ui.label(RichText::new(say(&p)).color(ALERT));
            } else if heard.shared && heard.last.is_none_or(|t| t.elapsed() > Duration::from_secs(3)) {
                ui.label(RichText::new(t("Another program listens to desks too, such as Lightkey or OLA. If nothing arrives here, quit it.")).color(ALERT));
            }
        }
        if before > 0 {
            ui.label(RichText::new(t("Right-click a cue, choose Assign MIDI or key, then move something on the desk.")).color(DIM));
        }
        ui.horizontal(|ui| {
            let mut universe = self.source.universe();
            let mut kinds = vec![(Source::ArtNet { universe }, "Art-Net".to_string()), (Source::Sacn { universe }, "sACN".into()), (Source::EspNet { universe }, "ESP Net".into())];
            // Simple cables cannot tell when a frame begins.
            kinds.extend(self.ports.iter().filter(|p| lichtwerk_output::likely(&p.1) == Device::Pro).map(|(port, about)| (Source::Usb { port: port.clone(), universe }, about.clone())));
            let shown = kinds.iter().find(|k| k.0 == self.source).map_or(String::new(), |k| k.1.clone());
            let r = ComboBox::from_id_salt("dmx in").selected_text(shown).width(130.0).truncate().show_ui(ui, |ui| {
                for (s, name) in kinds {
                    ui.selectable_value(&mut self.source, s, name);
                }
            });
            r.response.widget_info(|| WidgetInfo::labeled(Role::ComboBox, true, t("Where DMX comes from")));
            ui.label(t("Universe"));
            let range = match self.source {
                Source::ArtNet { .. } => 0..=32767,
                Source::EspNet { .. } => 0..=255,
                _ => 1..=63999,
            };
            ui.add(egui::DragValue::new(&mut universe).range(range));
            match &mut self.source {
                Source::ArtNet { universe: u } | Source::Sacn { universe: u } | Source::EspNet { universe: u } | Source::Usb { universe: u, .. } => *u = universe,
            }
            if ui.add_enabled(!all.contains(&self.source), egui::Button::new(t("Listen"))).clicked() {
                all.push(self.source.clone());
            }
        });
        if all.len() != before {
            self.dmx_in.set(all);
            self.keep_wires();
        }
    }

    pub(super) fn attach(&mut self, w: Wire) {
        self.live.add_output(w.name(), Box::new(Connection::start(&w)));
        self.wires.push(w);
    }

    fn output_choice(&mut self, ui: &mut Ui) {
        if self.protocol == Protocol::Usb {
            if self.ports.is_empty() {
                ui.label(RichText::new(t("No USB interface found. Plug it in and reopen this window.")).color(DIM));
                return;
            }
            let shown = self.ports.iter().find(|p| p.0 == self.port).map_or(t("Choose an interface"), |p| p.1.as_str());
            let before = self.port.clone();
            let r = ComboBox::from_id_salt("port").selected_text(shown).width(300.0).truncate().show_ui(ui, |ui| {
                for (port, about) in &self.ports {
                    ui.selectable_value(&mut self.port, port.clone(), format!("{about}, {port}"));
                }
            });
            r.response.widget_info(|| WidgetInfo::labeled(Role::ComboBox, true, t("USB interface")));
            if self.port != before {
                self.device = self.ports.iter().find(|p| p.0 == self.port).map_or(Device::Pro, |p| lichtwerk_output::likely(&p.1));
            }
            ui.horizontal(|ui| {
                let r = ComboBox::from_id_salt("device").selected_text(t(self.device.name())).width(210.0).show_ui(ui, |ui| {
                    for (d, name) in Device::ALL {
                        ui.selectable_value(&mut self.device, d, t(name));
                    }
                });
                r.response.widget_info(|| WidgetInfo::labeled(Role::ComboBox, true, t("Kind of interface")));
                let mut now = self.usb_universe();
                let r = ComboBox::from_id_salt("usb universe").selected_text(tf!("Universe {now}")).width(100.0).show_ui(ui, |ui| {
                    for u in &self.show.universes {
                        ui.selectable_value(&mut now, u.number, tf!("Universe {}", u.number));
                    }
                });
                r.response.widget_info(|| WidgetInfo::labeled(Role::ComboBox, true, t("Universe for USB")));
                self.usb_universe = now;
            });
            ui.label(RichText::new(match self.device {
                Device::Pro => t("Enttec DMX USB Pro, DMXking ultraDMX and others with a processor of their own."),
                Device::ProTwo => t("The second output gets the next universe."),
                Device::Open => t("Enttec Open DMX USB and cheap cables. They depend on this computer, so lights can flicker when it is very busy. A black Eurolite box can look the same from here: choose Eurolite for it."),
                Device::Eurolite => t("The first one, the MK2 and the PRO cable."),
            }).color(DIM));
        } else {
            let hint = match self.protocol {
                Protocol::Sacn => t("IP address, empty for multicast"),
                Protocol::EspNet => t("IP address, empty for everyone"),
                Protocol::Ola => t("IP address, empty for this computer"),
                _ => t("IP address"),
            };
            ui.add(TextEdit::singleline(&mut self.address).hint_text(hint).desired_width(240.0));
            if self.protocol == Protocol::Ola {
                ui.label(RichText::new(t("For interfaces that only the Open Lighting Architecture knows. It must be running, with the same universe numbers set up in it.")).color(DIM));
            }
        }
        if ui.add_enabled(self.protocol != Protocol::Usb || self.ports.iter().any(|p| p.0 == self.port), egui::Button::new(t("Connect"))).clicked() {
            self.connect();
        }
    }

    fn connections(&mut self, ctx: &Context) {
        let mut open = self.settings_open;
        egui::Window::new(t("Connections")).id(Id::unique("Connections")).open(&mut open).collapsible(false).resizable(false).default_width(380.0).show(ctx, |ui| {
            ui.label(crate::theme::title(t("DMX output")));
            let outputs = self.live.outputs();
            if outputs.is_empty() {
                ui.label(RichText::new(t("Nothing is sent to your lights yet.")).color(DIM));
            }
            for (i, (name, problem)) in outputs.iter().enumerate() {
                ui.horizontal(|ui| {
                    if ui.button(t("Disconnect")).clicked() {
                        self.live.remove_output(i);
                        if i < self.wires.len() {
                            self.wires.remove(i);
                        }
                        self.keep_wires();
                    }
                    ui.label(say(name));
                });
                if let Some(p) = problem {
                    ui.label(RichText::new(say(p)).color(ALERT));
                }
            }
            ui.horizontal(|ui| {
                for (p, name) in [(Protocol::ArtNet, "Art-Net"), (Protocol::Sacn, "sACN"), (Protocol::Usb, "USB"), (Protocol::EspNet, "ESP Net"), (Protocol::Ola, "OLA")] {
                    ui.selectable_value(&mut self.protocol, p, name);
                }
            });
            self.output_choice(ui);
            self.lamp_settings(ui);
            ui.separator();
            ui.horizontal(|ui| {
                ui.label(crate::theme::title(t("Philips Hue")));
                let bridges = self.live.bridges();
                let bad = bridges.iter().filter(|b| b.1.problem.is_some()).count();
                let (said, color) = match bridges.len() {
                    0 => (t("no bridge linked").into(), DIM),
                    1 if bad == 0 => (bridges[0].0.name.clone(), DIM),
                    n if bad == 0 => (tf!("{n} bridges"), DIM),
                    _ => (t("there is a problem").into(), ALERT),
                };
                ui.label(RichText::new(said).color(color));
                if ui.button(t("Hue lights")).clicked() {
                    self.open_hue();
                }
            });
            ui.separator();
            self.dmx_inputs(ui);
            ui.separator();
            ui.horizontal(|ui| {
                ui.label(crate::theme::title(t("MIDI")));
                let n = self.midi.status().inputs.len();
                ui.label(RichText::new(if n == 1 { t("1 input").into() } else { tf!("{n} inputs") }).color(DIM));
                if ui.button(t("Show controls")).clicked() {
                    self.midi_open = true;
                }
            });
            ui.separator();
            ui.label(crate::theme::title(t("Tempo")));
            let mut on = self.show.link;
            if ui.checkbox(&mut on, t("Follow Ableton Link")).changed() {
                let r = self.live.set_link(on);
                self.edited(r, "");
            }
            ui.label(RichText::new(match self.live.link_peers() {
                None => t("Tempo and beat from Ableton Live, DJ and other music programs in your network.").into(),
                Some(0) => t("No music program found yet. In Ableton Live, click Link at the top left. Until then Lichtwerk sets the tempo, and a program that joins takes it over.").into(),
                Some(1) => tf!("Connected to 1 program at {:.0} bpm.", self.live.read(|e| e.bpm)),
                Some(n) => tf!("Connected to {n} programs at {:.0} bpm.", self.live.read(|e| e.bpm)),
            }).color(DIM));
            self.music(ui);
            ui.separator();
            ui.label(crate::theme::title(t("Remote control")));
            ui.label(RichText::new(t("Only programs on this computer can connect.")).color(DIM));
            for (name, state) in &self.remote {
                ui.horizontal(|ui| {
                    ui.label(say(name));
                    match state {
                        Ok(at) => ui.add(Label::new(RichText::new(at).color(DIM)).selectable(true)),
                        Err(e) => ui.label(RichText::new(say(e)).color(ALERT)),
                    };
                });
            }
            let mut on = self.ai_allowed.load(Ordering::Relaxed);
            if ui.checkbox(&mut on, t("AI may change the lights")).changed() {
                self.ai_allowed.store(on, Ordering::Relaxed);
            }
        });
        self.settings_open = open;
        let mut open = self.notes_open;
        egui::Window::new(t("Import notes")).id(Id::unique("Import notes")).open(&mut open).default_width(460.0).show(ctx, |ui| {
            ui.label(RichText::new(t("These parts of the project work differently here, or not yet.")).color(DIM));
            ScrollArea::vertical().max_height(320.0).show(ui, |ui| self.warnings.iter().for_each(|w| drop(ui.label(say(w)))));
        });
        self.notes_open = open;
    }

    fn menu_keys(&mut self, ctx: &Context) {
        let typing = ctx.egui_wants_keyboard_input();
        let mut items: Vec<_> = menu::MENU.iter().flat_map(|m| m.1).filter_map(|(a, _, k)| Some((*a, (*k)?))).collect();
        // Cmd+S would also catch Cmd+Shift+S.
        items.sort_by_key(|i| !i.1.0);
        for (a, (shift, key)) in items {
            let mods = if shift { Modifiers::COMMAND | Modifiers::SHIFT } else { Modifiers::COMMAND };
            if !(typing && for_text(a)) && ctx.input_mut(|i| i.consume_key(mods, key)) {
                self.act(ctx, a);
            }
        }
    }

    /// Something waits for an answer or for text, so keys are not for the lights.
    fn asks_something(&self, ctx: &Context) -> bool {
        ctx.text_edit_focused() || self.more.open || self.describing() || self.learning.is_some() || self.asking.is_some() || self.naming.is_some() || self.asks_password() || self.take.is_some()
    }

    fn keys(&mut self, ctx: &Context) {
        self.menu_keys(ctx);
        if self.asks_something(ctx) {
            return;
        }
        let typing = ctx.egui_wants_keyboard_input();
        // Keys of the show come before our own.
        let used = self.shortcuts(ctx);
        if typing {
            return;
        }
        let names = matches!(self.tab, Tab::Design | Tab::Patch) && self.leds.is_none() && self.pick_typed(ctx, &used);
        let pressed = |k: Key| ctx.input(|i| i.key_pressed(k) && i.modifiers.is_none()) && !used.iter().any(|u| u == k.name()) && !(names && k.name().len() == 1);
        if pressed(Key::T) {
            self.run(Command::Tap);
        }
        if pressed(Key::B) {
            self.act(ctx, Action::Blackout);
        }
        if ctx.input(|i| i.key_pressed(Key::F11)) && !used.iter().any(|u| u == "F11") {
            self.act(ctx, Action::FullScreen);
        }
        if self.tab == Tab::Live && !self.editor.on {
            // Escape leaves these before anything else.
            let inner = self.spot_slider.is_some() || self.typed_value.is_some();
            self.page_keys(ctx, &used);
            if inner && pressed(Key::Escape) {
                return;
            }
        }
        if self.tab == Tab::Design && !self.selected.is_empty() && self.leds.is_none() {
            for (k, x, y) in [(Key::ArrowLeft, -1.0, 0.0), (Key::ArrowRight, 1.0, 0.0), (Key::ArrowUp, 0.0, 1.0), (Key::ArrowDown, 0.0, -1.0)] {
                if ctx.input(|i| i.key_pressed(k) && !i.modifiers.command && !i.modifiers.alt) {
                    self.step_selection(x, y, ctx.input(|i| i.modifiers.shift));
                }
            }
        }
        // The system turns Cmd+C and Cmd+V into these.
        if !self.editor.on {
            let (copy, paste) = ctx.input(|i| (i.events.contains(&Event::Copy), i.events.iter().any(|e| matches!(e, Event::Paste(_)))));
            if copy && !self.selected.is_empty() {
                self.copy_values();
                // An empty clipboard would swallow the paste.
                ctx.copy_text("Lichtwerk light".into());
            }
            if paste && self.copied.is_some() {
                self.paste_values();
            }
        }
        if self.tab == Tab::Patch && !self.selected.is_empty() {
            if pressed(Key::Delete) || pressed(Key::Backspace) {
                self.remove_lights();
            }
            for (k, x, y) in [(Key::ArrowLeft, -STEP, 0.0), (Key::ArrowRight, STEP, 0.0), (Key::ArrowUp, 0.0, STEP), (Key::ArrowDown, 0.0, -STEP)] {
                if pressed(k) {
                    self.nudge_lights(x, y);
                }
            }
        }
        if self.tab == Tab::Patch && self.patch.picked.is_some() {
            if pressed(Key::Delete) || pressed(Key::Backspace) {
                self.remove_object();
            }
            for (k, x, y) in [(Key::ArrowLeft, -STEP, 0.0), (Key::ArrowRight, STEP, 0.0), (Key::ArrowUp, 0.0, STEP), (Key::ArrowDown, 0.0, -STEP)] {
                if pressed(k) {
                    self.nudge_object(x, y);
                }
            }
        }
        if self.editor.on && self.tab == Tab::Live {
            if pressed(Key::Delete) || pressed(Key::Backspace) {
                self.delete_selected();
            }
            let g = lichtwerk_core::edit::GRID;
            for (k, x, y) in [(Key::ArrowLeft, -g, 0.0), (Key::ArrowRight, g, 0.0), (Key::ArrowUp, 0.0, -g), (Key::ArrowDown, 0.0, g)] {
                if pressed(k) {
                    self.nudge(x, y);
                }
            }
        }
        if pressed(Key::Escape) {
            // Escape also ends typing, which must not be lost.
            self.flush();
            // Back step by step: from LEDs to whole lights, then to none.
            if self.leds.take().is_some() {
                return;
            }
            self.selected.clear();
            (self.patch.picked, self.spot) = (None, None);
            (self.editor.frame, self.editor.group, self.editor.cues) = (None, None, BTreeSet::new());
        }
    }

    pub fn draw(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        self.refresh();
        let dropped: Vec<PathBuf> = ctx.input(|i| i.raw.dropped_files.iter().map(|f| f.path().to_path_buf()).filter(|p| p.is_file()).collect());
        let (types, shows): (Vec<_>, Vec<_>) = dropped.into_iter().partition(|p| holds_types(p));
        if !types.is_empty() {
            self.take_types(&types);
        }
        if let Some(f) = shows.into_iter().next() {
            self.leave(&ctx, Next::Open(f));
        }
        if let Some(a) = self.menu.as_ref().and_then(|m| m.chosen()) {
            // The system menu takes these keys before a text field can.
            let key = menu::MENU.iter().flat_map(|m| m.1).find(|i| i.0 == a).and_then(|i| i.2);
            match key.filter(|_| for_text(a) && ctx.egui_wants_keyboard_input()) {
                Some((shift, key)) => ctx.input_mut(|i| i.events.push(Event::Key {
                    key, physical_key: None, pressed: true, repeat: false,
                    modifiers: if shift { Modifiers::COMMAND | Modifiers::SHIFT } else { Modifiers::COMMAND },
                })),
                None => self.act(&ctx, a),
            }
        }
        if ctx.input(|i| i.viewport().close_requested()) && self.unsaved() && !self.quitting {
            ctx.send_viewport_cmd(ViewportCommand::CancelClose);
            self.asking = Some(Next::Quit);
        }
        self.keys_up(&ctx);
        self.keys(&ctx);
        self.keep_last(false);
        // Flash cues end wherever the pointer is let go.
        if let Some((id, _)) = self.flashing.filter(|f| !ctx.input_for(f.1, |i| i.pointer.any_down())) {
            self.flashing = None;
            self.run(Command::Deactivate { cue: id.to_string(), fade: None });
        }
        self.tidy_leds();
        let lamps = self.live.read(stage::lamps);
        let manual = lamps.iter().filter(|l| l.manual).count();
        backdrop(ui.painter(), ui.max_rect());
        // Beside the round window buttons of a Mac, which full screen hides.
        let left = if self.menu.is_some() && !ctx.input(|i| i.viewport().fullscreen.unwrap_or(false)) { 84 } else { 12 };
        Panel::top("toolbar").exact_size(50.0).show_separator_line(false).frame(egui::Frame::NONE.fill(Color32::from_black_alpha(70)).inner_margin(Margin { left, right: 10, ..Margin::ZERO }))
            .show(ui, |ui| self.toolbar(ui, manual));
        // Nothing but the start view while there is nothing to control.
        let empty = self.show.fixtures.is_empty() && self.show.pages.is_empty() && self.show.presets.is_empty() && self.show.stage.is_empty() && self.tab == Tab::Live && !self.editor.on;
        if self.assistant.is_open() && !self.is_locked() {
            Panel::right("assistant").default_size(330.0).size_range(270.0..=560.0).resizable(true).show_separator_line(false).frame(float(Margin { left: 2, right: 8, top: 8, bottom: 8 }))
                .show(ui, |ui| self.assistant_panel(ui));
        }
        if self.palette_open && !self.live_only() && !empty {
            Panel::right("palette").default_size(268.0).show_separator_line(false).frame(float(Margin { left: 2, right: 8, top: 8, bottom: 8 }))
                .show(ui, |ui| self.palette(ui));
        }
        if !empty {
        Panel::bottom("control").default_size(366.0).size_range(196.0..=580.0).resizable(true).show_separator_line(false)
            .frame(float(Margin { left: 8, right: if self.palette_open && !self.live_only() { 6 } else { 8 }, top: 2, bottom: 8 })).show(ui, |ui| {
                Panel::left("master").exact_size(76.0).show_separator_line(false).frame(egui::Frame::NONE.inner_margin(Margin { right: 10, ..Margin::ZERO }))
                    .show(ui, |ui| self.master(ui));
                ui.horizontal(|ui| {
                    crate::icons::pill(ui, |ui| {
                        if !self.live_only() {
                            ui.selectable_value(&mut self.tab, Tab::Design, t("Design"));
                        }
                        ui.selectable_value(&mut self.tab, Tab::Live, t("Live"));
                        if !self.is_locked() && ui.selectable_label(self.tab == Tab::Patch, t("Patch")).on_hover_text(t("Add lights, set addresses, place them")).clicked() {
                            self.act(&ctx, Action::Patch);
                        }
                        if let Some(t) = self.studio_title() {
                            ui.selectable_value(&mut self.tab, Tab::Preset, t);
                        }
                    });
                    if self.tab == Tab::Preset && ui.button(t("Done")).clicked() {
                        self.close_studio();
                    }
                    ui.add_space(6.0);
                    if self.tab == Tab::Live {
                        let show = self.show.clone();
                        // Side by side, each has a menu of its own.
                        let tabs = if self.is_split() && !self.editor.on { &[][..] } else { &show.pages[..] };
                        for (i, p) in tabs.iter().enumerate() {
                            let r = ui.selectable_label(i == self.live.page(), &p.name);
                            r.context_menu(|ui| self.midi_menu(ui, Job::Page { page: p.name.clone() }));
                            if r.clicked() {
                                if self.editor.on {
                                    self.set_editing(true);
                                }
                                self.run(Command::Page { page: p.name.clone(), fade: None });
                            }
                        }
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| self.edit_bar(ui));
                    } else {
                        self.selection_bar(ui);
                    }
                });
                ui.add_space(4.0);
                if self.tab == Tab::Live && self.editor.on && !self.show.pages.is_empty() {
                    Panel::right("inspector").exact_size(286.0).show_separator_line(false).frame(egui::Frame::NONE.inner_margin(Margin { left: 10, top: 4, ..Margin::ZERO }))
                        .show(ui, |ui| self.inspector(ui));
                }
                match self.tab {
                    Tab::Design => self.design(ui),
                    Tab::Patch => self.patch_tab(ui),
                    Tab::Preset => self.preset_tab(ui),
                    Tab::Live => self.live_page(ui),
                }
            });
        }
        if let Some(l) = self.live.picked() {
            self.selected = l.into_iter().collect();
        }
        let mut selected = std::mem::take(&mut self.selected);
        if self.only_used(&mut selected) {
            self.live.select(selected.iter().copied().collect());
        }
        let before = selected.clone();
        self.offer_bar(ui);
        if self.live.is_blind() {
            Panel::top("blind").exact_size(34.0).show_separator_line(false).frame(egui::Frame::NONE.fill(ALERT.gamma_multiply(0.25)).inner_margin(Margin::symmetric(12, 0))).show(ui, |ui| {
                ui.horizontal_centered(|ui| {
                    ui.label(t("Trying out: the lights stay as they are. Only this preview changes."));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui.button(t("Drop changes")).on_hover_text(t("Go back to what the lights show")).clicked() {
                            self.act(&ctx, Action::DropBlind);
                        }
                        if ui.button(t("Show on lights")).clicked() {
                            self.act(&ctx, Action::Blind);
                        }
                    });
                });
            });
        }
        let mut asked = None;
        CentralPanel::default().frame(egui::Frame::NONE).show(ui, |ui| {
            if self.leds.is_some() {
                std::mem::swap(&mut self.selected, &mut selected);
                self.led_view(ui);
                std::mem::swap(&mut self.selected, &mut selected);
                return;
            }
            asked = self.stage_view(ui, &lamps, &mut selected, &before);
        });
        self.picked_on_stage(selected, &before, asked);
        self.draw_windows(&ctx, &lamps);
        self.connections(&ctx);
        self.midi_window(&ctx);
        self.learn_window(&ctx);
        self.dialogs(&ctx);
        self.add_step_from_hand();
        // The preset being dragged follows the pointer.
        if let (Some(p), Some(at)) = (DragAndDrop::payload::<Uuid>(&ctx), ctx.input(|i| i.pointer.latest_pos())) {
            let text = edit::preset_name(&self.show, &p);
            let paint = ctx.layer_painter(LayerId::new(Order::Tooltip, Id::unique("dragged")));
            let g = paint.layout_no_wrap(text, FontId::proportional(13.0), TEXT);
            let r = Rect::from_min_size(at + vec2(12.0, 8.0), g.size()).expand2(vec2(8.0, 5.0));
            paint.rect_filled(r, 4, KEY);
            paint.galley(r.min + vec2(8.0, 5.0), g, TEXT);
        }
        ctx.request_repaint_after(Duration::from_millis(25));
    }

    /// The plan with its lights. `before` is what was selected.
    fn stage_view(&mut self, ui: &mut Ui, lamps: &[stage::Lamp], selected: &mut BTreeSet<Uuid>, before: &BTreeSet<Uuid>) -> Option<Ask> {
        let area = ui.max_rect();
        let things = self.scenery();
        let mut picked = self.patch.picked;
        let done = stage::show(ui, lamps, &things, &self.show.groups, selected, &mut picked, &mut self.drag, self.tab == Tab::Patch);
        if picked != self.patch.picked || selected != before {
            self.flush();
            self.patch.picked = picked;
        }
        if !done.moved.is_empty() {
            self.move_lights(&done.moved);
        }
        if let Some(o) = done.changed {
            self.change_object(o);
        }
        if let Some((kind, at)) = done.add {
            self.add_object(kind, Some(at));
            selected.clear();
        }
        if done.copy {
            self.copy_object();
        }
        if done.remove {
            self.remove_object();
        }
        if lamps.is_empty() && things.is_empty() {
            self.start_view(ui, area);
        }
        done.ask
    }

    /// Goes on with what was selected on the plan.
    fn picked_on_stage(&mut self, mut selected: BTreeSet<Uuid>, before: &BTreeSet<Uuid>, asked: Option<Ask>) {
        let live_only = self.live_only();
        if live_only {
            selected.clear();
        }
        self.only_used(&mut selected);
        // Picking lights means the user wants to change them.
        if selected != *before && !selected.is_empty() && !matches!(self.tab, Tab::Patch | Tab::Preset) {
            self.tab = Tab::Design;
        }
        self.selected = selected;
        if self.selected != *before {
            self.live.select(self.selected.iter().copied().collect());
        }
        if let Some(a) = asked.filter(|_| !live_only) {
            self.ask(a);
        }
    }

    /// Lights out of use can only be picked where that can be changed.
    fn only_used(&self, lights: &mut BTreeSet<Uuid>) -> bool {
        let n = lights.len();
        if self.tab != Tab::Patch {
            lights.retain(|l| self.show.fixtures.iter().any(|f| f.id == *l && !f.disabled));
        }
        lights.len() < n
    }

    /// Ends playback. The outputs are sent dark first.
    pub fn quit(&mut self) {
        self.keep_last(true);
        self.live.stop();
        if let Some(t) = self.engine.take() {
            let _ = t.join();
        }
    }
}

/// How what is on a wheel can swing, turn, stand at an angle and shake, and
/// how the wheel turns, each from its lowest to its highest.
fn turns(can: &serde_json::Value, w: &view::Wheel) -> [Option<(f64, f64)>; 5] {
    [(5, "turns_per_second"), (1, "turns_per_second"), (2, "degrees"), (3, "shakes_per_second"), (4, "turns_per_second")].map(|(i, k)| {
        let r = &can[w.keys[i]][k];
        r[0].as_f64().zip(r[1].as_f64())
    })
}

/// The gobos or prisms of a wheel, and how they turn.
fn wheel_card(ui: &mut Ui, w: &view::Wheel, all: &[serde_json::Value], now: &view::Turned, can: &serde_json::Value, set: &mut Vec<(&str, serde_json::Value)>) {
    // Different lights can have different gobos: show what any of them has.
    let mut choices: Vec<&str> = vec![];
    for s in all.iter().flat_map(|c| c[w.keys[0]].as_array().into_iter().flatten()).filter_map(|s| s.as_str()) {
        if !choices.contains(&s) {
            choices.push(s);
        }
    }
    let [bounce, spin, angle, shake, wheel] = turns(can, w);
    // Pictures on the left, how they move on the right.
    let (whole, any) = (ui.available_rect_before_wrap(), [bounce, spin, angle, shake, wheel].iter().any(|t| t.is_some()));
    let (left, right) = if any { whole.split_left_right_at_x(whole.right() - 180.0) } else { (whole, whole) };
    let mut pictures = ui.new_child(UiBuilder::new().id_salt("pictures").max_rect(left.with_max_x(if any { left.right() - 6.0 } else { left.right() })));
    ScrollArea::vertical().id_salt(w.label).auto_shrink(false).show(&mut pictures, |ui| {
        ui.horizontal_wrapped(|ui| {
            for s in choices {
                let on = now.what == s;
                let name = if s == "open" { tx("Open", "gobo").into() } else { say(&view::wheel_name(s)) };
                let clicked = if w.gobo {
                    let (r, k) = ui.allocate_exact_size(Vec2::splat(42.0), Sense::click());
                    ui.painter().rect_filled(r, 5, if on { ACCENT } else { KEY });
                    crate::gobo::draw(ui.painter(), r.center(), 17.0, s, if k.hovered() || on { Color32::WHITE } else { TEXT });
                    k.widget_info(|| WidgetInfo::selected(Role::Button, true, on, &name));
                    let k = k.on_hover_text(if s == "open" { t("Open: no gobo in the beam").into() } else { tf!("{name}. The picture is a sketch; the real pattern can look different.") });
                    k.clicked()
                } else {
                    ui.selectable_label(on, if s == "open" { t("No prism") } else { &name }).clicked()
                };
                if clicked {
                    set.push((w.keys[0], json!(s)));
                }
            }
        });
    });
    let open = now.what == "open";
    let ui = &mut ui.new_child(UiBuilder::new().id_salt("moves").max_rect(right));
    let mut slide = |ui: &mut Ui, on: bool, key: &'static str, label: &str, mut v: f64, (lo, hi): (f64, f64), unit: &str, digits: usize| {
        let r = ui.add_enabled_ui(on, |ui| crate::theme::slide(ui, label, &mut v, (lo, hi), unit, digits)).inner
            .on_disabled_hover_text(if w.gobo { t("Pick a gobo first") } else { t("Pick a prism first") });
        if r.changed() {
            // Easy to stop: close to the middle is still.
            let v = if digits > 0 && v.abs() < (hi - lo) * 0.02 { 0.0 } else { v };
            set.push((key, json!(v)));
        }
    };
    if let Some(r) = spin {
        slide(ui, !open, w.keys[1], t("Turns per second"), now.spin.clamp(r.0, r.1), r, "", 2);
    }
    if let Some(r) = bounce {
        slide(ui, !open, w.keys[5], t("Swing to and fro"), now.bounce.clamp(r.0, r.1), r, "", 2);
    }
    if let Some(r) = angle {
        slide(ui, !open, w.keys[2], t("Angle"), now.angle.unwrap_or(r.0), r, "°", 0);
    }
    if let Some(r) = shake {
        slide(ui, !open, w.keys[3], t("Shakes per second"), now.shake.clamp(r.0, r.1), r, "", 1);
    }
    if let Some(r) = wheel {
        slide(ui, true, w.keys[4], t("Whole wheel spin"), now.wheel.clamp(r.0, r.1), r, "", 2);
    }
}

/// A way of the shutter or frost in words. Open and closed are not said like elsewhere.
fn shutter(state: &str) -> String {
    match state {
        "open" => tx("Open", "shutter").into(),
        _ => say(view::shutter_name(state)),
    }
}

/// What the card for the beam shows.
const BEAM: [&str; 7] = ["zoom", "focus", "iris", "frost", "fog", "strobe_hz", "shutter"];

/// What to do with the default values of a light.
#[derive(Clone, Copy, PartialEq)]
enum Fallback { Set, Load, Reset }

/// What the menu of a preset asks for.
#[derive(Clone, Copy, PartialEq)]
enum Do { Edit, Sequence, Copy, Delete, Send, Cue(usize, Uuid) }

/// What a name is asked for.
enum Naming {
    Preset,
    Template(Effect),
    Rename(Uuid),
    /// Another set of MIDI controls, empty or like this one.
    NewSet(Option<String>),
    RenameSet(String),
}

/// Shortcuts that a text field needs for itself.
fn for_text(a: Action) -> bool {
    matches!(a, Action::SelectAll | Action::Undo | Action::Redo | Action::Clear)
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut Ui, frame: &mut eframe::Frame) {
        if let Some(w) = frame.winit_window() {
            self.know_screens(w.available_monitors().map(|m| {
                let (at, size, scale) = (m.position(), m.size(), m.scale_factor() as f32);
                Rect::from_min_size(pos2(at.x as f32, at.y as f32) / scale, vec2(size.width as f32, size.height as f32) / scale)
            }).collect());
        }
        self.draw(ui);
    }
}

impl Drop for App {
    fn drop(&mut self) {
        self.quit();
    }
}
