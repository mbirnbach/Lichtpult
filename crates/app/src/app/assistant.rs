//! The chat with an AI beside the stage, and connecting a service for it.

use super::*;
use egui::text::{LayoutJob, TextFormat};
use lichtwerk_chat::{keys::{Keys, Memory, System}, service::{self, Kind, Offer, Service, OFFERS, PROGRAMS}, Chat, Line, Mode, Step};
use serde::{Deserialize, Serialize};
use std::sync::mpsc::{channel, Receiver, TryRecvError};

/// As kept on the disk. Keys are not in here.
#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct Kept {
    open: bool,
    services: Vec<Service>,
    chosen: String,
    mode: Mode,
}

/// A service that is being connected.
struct Form {
    service: Service,
    key: String,
    key_page: Option<&'static str>,
    /// Someone types the address.
    own: bool,
    job: Option<Receiver<Result<Vec<String>, String>>>,
    problem: String,
}

#[derive(Default)]
struct Setup {
    form: Option<Form>,
    /// Which programs are installed.
    found: Vec<bool>,
    /// A program someone wants, but that is not there.
    missing: Option<usize>,
}

pub struct Assistant {
    chat: Chat,
    keys: Arc<dyn Keys>,
    kept: Kept,
    file: Option<PathBuf>,
    setup: Option<Setup>,
    text: String,
    find: String,
    /// The text field gets the focus.
    begin: bool,
}

impl Assistant {
    pub fn new(live: Arc<Live>, allowed: Arc<AtomicBool>, real: bool) -> Assistant {
        let keys: Arc<dyn Keys> = if real { Arc::<System>::default() } else { Arc::<Memory>::default() };
        let folder = lichtwerk_live::library::folder().filter(|_| real).and_then(|d| Some(d.parent()?.join("assistant"))).unwrap_or_else(|| std::env::temp_dir().join("lichtwerk-assistant"));
        Assistant { chat: Chat::new(live, allowed, keys.clone(), folder), keys, kept: Kept::default(), file: None, setup: None, text: String::new(), find: String::new(), begin: false }
    }

    fn keep(&self) -> Result<(), String> {
        let Some(f) = &self.file else { return Ok(()) };
        f.parent().map_or(Ok(()), std::fs::create_dir_all)
            .and_then(|_| std::fs::write(f, serde_json::to_vec_pretty(&self.kept).unwrap_or_default())).map_err(|e| e.to_string())
    }

    fn service(&self) -> Option<&Service> {
        self.kept.services.iter().find(|s| s.id == self.kept.chosen)
    }

    pub fn is_open(&self) -> bool {
        self.kept.open
    }

    /// Nobody goes on while the window is locked.
    pub fn lock(&mut self) {
        self.chat.stop();
        self.setup = None;
    }
}

fn mode_name(m: Mode) -> &'static str {
    match m {
        Mode::Always => t("Ask before every change"),
        Mode::Careful => t("Ask only when it matters"),
        Mode::Never => t("Never ask"),
    }
}

/// The lights a tool is for, in few words.
fn lights(args: &serde_json::Value) -> String {
    let names: Vec<&str> = args["fixtures"].as_array().into_iter().flatten().filter_map(|n| n.as_str()).collect();
    match names.len() {
        0 => t("all lights").into(),
        1..=3 => names.join(", "),
        n => tf!("{n} lights"),
    }
}

/// What a tool does, as people would say it.
fn about(tool: &str, a: &serde_json::Value) -> String {
    let of = |keys: &[&str]| keys.iter().find_map(|k| a[k].as_str()).unwrap_or("?").to_string();
    match tool {
        "list_fixtures" => t("Look at the lights").into(),
        "list_cues" => t("Look at the cues").into(),
        "list_presets" => t("Look at the presets").into(),
        "get_state" => t("Look at what is on").into(),
        "list_light_types" => t("Look for light types").into(),
        "list_stage" => t("Look at the stage").into(),
        "preview_cue" => tf!("Preview {}", of(&["cue"])),
        "switch_cue" | "switch_preset" => {
            let name = of(&["cue", "preset"]);
            if a["on"] == false { tf!("Switch off {name}") } else { tf!("Switch on {name}") }
        }
        "show_page" => tf!("Show the page {}", of(&["page"])),
        "set_lights" => tf!("Set {}", lights(a)),
        "spread_lights" => tf!("Spread values over {}", lights(a)),
        "command_lights" => tf!("Send a command to {}", lights(a)),
        "set_defaults" => tf!("Change the default values of {}", lights(a)),
        "clear_lights" => tf!("Give back to the cues: {}", lights(a)),
        "group_lights" => tf!("Change the group of {}", lights(a)),
        "remove_lights" => tf!("Remove from the show: {}", lights(a)),
        "change_light_type" => tf!("Change the type of {}", lights(a)),
        "modify" => tf!("Adjust {}", of(&["cue", "frame", "cuelist"])),
        "save_preset" | "create_effect" | "create_sequence" => tf!("Make the preset {}", of(&["name"])),
        "edit_effect" | "edit_sequence" => tf!("Change the preset {}", of(&["preset"])),
        "delete_preset" => tf!("Delete the preset {}", of(&["preset"])),
        "create_cue" => tf!("Make the cue {}", of(&["name"])),
        "edit_cue" => tf!("Change the cue {}", of(&["cue"])),
        "delete_cue" => tf!("Delete the cue {}", of(&["cue"])),
        "add_lights" => t("Add lights to the show").into(),
        "describe_light_type" => t("Describe a light type").into(),
        "edit_light" => tf!("Change the light {}", of(&["fixture", "light"])),
        "add_to_stage" | "edit_stage" | "remove_from_stage" => t("Change the stage plan").into(),
        "send_midi" => t("Set up a MIDI message").into(),
        "undo" => t("Undo the last change to the show").into(),
        "set_global" => t("Change settings for all lights").into(),
        other => other.replace('_', " "),
    }
}

/// What the tool was told, on one line.
fn details(a: &serde_json::Value) -> String {
    let short = |v: &serde_json::Value| v.as_str().map_or_else(|| v.to_string().replace('"', ""), str::to_string);
    a.as_object().into_iter().flatten().map(|(k, v)| format!("{}: {}", k.replace('_', " "), short(v))).collect::<Vec<_>>().join(", ")
}

/// The little Markdown that chats use: lists, headings, bold and code.
fn written(ui: &mut Ui, text: &str) {
    let size = 13.5;
    let plain = TextFormat { font_id: FontId::proportional(size), color: TEXT, line_height: Some(19.0), ..Default::default() };
    let bold = TextFormat { color: Color32::WHITE, font_id: FontId::new(size, FontFamily::Name(crate::theme::MEDIUM.into())), ..plain.clone() };
    let code = TextFormat { font_id: FontId::monospace(size - 1.0), color: DIM, ..plain.clone() };
    let mut job = LayoutJob::default();
    for (i, line) in text.trim().lines().filter(|l| !l.trim_start().starts_with("```")).enumerate() {
        if i > 0 {
            job.append("\n", 0.0, plain.clone());
        }
        let bare = line.trim_start();
        let (head, line) = match bare.strip_prefix("- ").or_else(|| bare.strip_prefix("* ")) {
            Some(l) => {
                job.append("•  ", (line.len() - bare.len()) as f32 * 5.0 + 4.0, plain.clone());
                (false, l)
            }
            None if bare.starts_with('#') => (true, bare.trim_start_matches('#').trim_start()),
            None => (false, line),
        };
        for (i, part) in line.split("**").enumerate() {
            let strong = head || i % 2 == 1;
            for (i, part) in part.split('`').enumerate() {
                job.append(part, 0.0, if i % 2 == 1 { code.clone() } else if strong { bold.clone() } else { plain.clone() });
            }
        }
    }
    ui.add(Label::new(job).wrap().selectable(true));
}

impl App {
    /// Services connected before, and where to keep them.
    pub fn remember_assistant(&mut self, file: Option<PathBuf>) {
        self.assistant.kept = file.as_ref().and_then(|f| std::fs::read(f).ok()).and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
        self.assistant.chat.set_mode(self.assistant.kept.mode);
        self.assistant.file = file;
    }

    fn keep_assistant(&mut self) {
        if let Err(e) = self.assistant.keep() {
            self.tell(tf!("The settings of the assistant could not be saved: {e}"), true);
        }
    }

    pub fn toggle_assistant(&mut self) {
        if self.refuse() {
            return;
        }
        self.assistant.kept.open = !self.assistant.kept.open;
        self.assistant.begin = self.assistant.kept.open;
        self.keep_assistant();
    }

    pub fn assistant_panel(&mut self, ui: &mut Ui) {
        let mut close = false;
        ui.horizontal(|ui| {
            ui.label(crate::theme::title(t("Assistant")));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let r = crate::icons::cross(ui);
                r.widget_info(|| WidgetInfo::labeled(Role::Button, true, t("Close the assistant")));
                close = r.on_hover_text(t("Close the assistant")).clicked();
                if self.assistant.setup.is_none() && !self.assistant.chat.lines().is_empty() && ui.button(t("New chat")).on_hover_text(t("Forget what was said and start again")).clicked() {
                    self.assistant.chat.clear();
                    self.assistant.begin = true;
                }
            });
        });
        if close {
            return self.toggle_assistant();
        }
        if self.assistant.service().is_none() && self.assistant.setup.is_none() {
            self.open_setup();
        }
        ui.add_space(4.0);
        match self.assistant.setup.take() {
            Some(s) => self.setup(ui, s),
            None => self.talk(ui),
        }
    }

    fn open_setup(&mut self) {
        self.assistant.setup = Some(Setup { found: PROGRAMS.iter().map(|p| p.find().is_some()).collect(), ..Default::default() });
    }

    fn talk(&mut self, ui: &mut Ui) {
        self.choices(ui);
        ui.add_space(4.0);
        let lines = self.assistant.chat.lines();
        let busy = self.assistant.chat.is_busy();
        Panel::bottom("ask").show_separator_line(false).resizable(false).frame(egui::Frame::NONE.inner_margin(Margin { top: 8, ..Margin::ZERO })).show(ui, |ui| self.composer(ui, busy));
        let mut answer = None;
        ScrollArea::vertical().id_salt("chat").auto_shrink(false).stick_to_bottom(true).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 8.0;
            if lines.is_empty() {
                ui.label(RichText::new(t("Ask about your show, or say what you would like to see.")).color(DIM));
                for example in [k("What can my lights do?"), k("Make a calm blue look"), k("Give the show a slow rainbow")] {
                    if ui.add(egui::Button::new(t(example)).wrap()).clicked() {
                        self.assistant.text = t(example).into();
                        self.assistant.begin = true;
                    }
                }
            }
            for (i, l) in lines.iter().enumerate() {
                match l {
                    Line::You(said) => {
                        ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
                            crate::theme::panel(KEY).show(ui, |ui| {
                                ui.set_max_width(ui.available_width() * 0.88);
                                ui.with_layout(Layout::left_to_right(Align::Min), |ui| ui.add(Label::new(said).wrap().selectable(true)));
                            });
                        });
                    }
                    Line::Ai(said) => written(ui, said),
                    Line::Problem(p) => drop(ui.add(Label::new(RichText::new(say(p)).color(ALERT)).wrap().selectable(true))),
                    Line::Tool { name, args, step: Step::Asks, .. } => {
                        // These say it all in their first line.
                        let more = if matches!(name.as_str(), "switch_cue" | "switch_preset" | "show_page") { String::new() } else { details(args) };
                        answer = answer.or(question(ui, &about(name, args), &more, true).map(|a| (i, a)));
                    }
                    Line::Own { what, step: Step::Asks } => answer = answer.or(question(ui, t("The program wants to do this on your computer:"), what, false).map(|a| (i, a))),
                    Line::Tool { name, args, step, problem } => did(ui, &about(name, args), *step, &[details(args), problem.clone()].into_iter().filter(|x| !x.is_empty()).collect::<Vec<_>>().join("\n")),
                    Line::Own { what, step } => did(ui, what, *step, ""),
                }
            }
            if busy && !lines.iter().any(|l| matches!(l, Line::Tool { step: Step::Asks, .. } | Line::Own { step: Step::Asks, .. })) {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(RichText::new(t("Working on it")).color(DIM));
                });
            }
        });
        if let Some((line, (yes, all))) = answer {
            self.assistant.chat.answer(line, yes, all);
            self.assistant.begin = true;
        }
    }

    /// Which model answers, and when it asks.
    fn choices(&mut self, ui: &mut Ui) {
        let Some(now) = self.assistant.service().cloned() else { return };
        let (mut to, mut mode) = (None, self.assistant.kept.mode);
        let shown = if now.kind == Kind::Program { &now.name } else if now.model.is_empty() { t("Choose a model") } else { &now.model };
        let width = ui.available_width();
        let mut change = false;
        let r = ComboBox::from_id_salt("model").width(width).truncate().selected_text(shown).height(340.0).close_behavior(PopupCloseBehavior::CloseOnClickOutside).show_ui(ui, |ui| {
            let services = &self.assistant.kept.services;
            if services.iter().map(|s| s.models.len()).sum::<usize>() > 12 {
                edit::field(ui, t("Search models"), &mut self.assistant.find);
            }
            let words = self.assistant.find.to_lowercase();
            for s in services {
                if s.kind == Kind::Program {
                    if ui.selectable_label(s.id == now.id, &s.name).clicked() {
                        to = Some((s.id.clone(), String::new()));
                    }
                    continue;
                }
                ui.label(RichText::new(&s.name).color(DIM).size(11.5));
                for m in s.models.iter().filter(|m| m.to_lowercase().contains(words.trim())) {
                    if ui.selectable_label(s.id == now.id && *m == now.model, m).clicked() {
                        to = Some((s.id.clone(), m.clone()));
                    }
                }
            }
            ui.separator();
            change = ui.button(t("Change service…")).clicked();
            if change || to.is_some() {
                ui.close();
            }
        });
        r.response.widget_info(|| WidgetInfo::labeled(Role::ComboBox, true, t("Model")));
        let r = ComboBox::from_id_salt("asks").width(width).truncate().selected_text(mode_name(mode)).show_ui(ui, |ui| {
            for (m, more) in [
                (Mode::Always, k("Nothing changes without your yes")),
                (Mode::Careful, k("Asks before it deletes something, or changes something for all lights")),
                (Mode::Never, k("Everything it does is on the lights at once. Better not during a show")),
            ] {
                ui.selectable_value(&mut mode, m, mode_name(m)).on_hover_text(t(more));
            }
        });
        r.response.widget_info(|| WidgetInfo::labeled(Role::ComboBox, true, t("When the assistant asks")));
        if mode != self.assistant.kept.mode {
            self.assistant.kept.mode = mode;
            self.assistant.chat.set_mode(mode);
            self.keep_assistant();
        }
        if let Some((id, model)) = to {
            if let Some(s) = self.assistant.kept.services.iter_mut().find(|s| s.id == id) {
                s.model = model;
            }
            self.assistant.kept.chosen = id;
            self.assistant.find.clear();
            self.keep_assistant();
        }
        if change {
            self.open_setup();
        }
    }

    fn composer(&mut self, ui: &mut Ui, busy: bool) {
        let Some(service) = self.assistant.service().cloned() else { return };
        let ready = service.kind == Kind::Program || !service.model.is_empty();
        let picked: Vec<String> = self.show.fixtures.iter().filter(|f| self.selected.contains(&f.id)).map(|f| f.name.clone()).collect();
        if !picked.is_empty() {
            let shown = if picked.len() == 1 { tf!("“{}” is selected, so you can say “this light”", picked[0]) } else { tf!("{} lights are selected, so you can say “these lights”", picked.len()) };
            ui.add(Label::new(RichText::new(shown).color(DIM).size(11.5)).truncate());
        }
        let new_line = KeyboardShortcut::new(Modifiers::SHIFT, Key::Enter);
        let hint = if ready { t("Write to the assistant") } else { t("Choose a model first") };
        let r = ui.add_enabled(ready, TextEdit::multiline(&mut self.assistant.text).hint_text(hint).desired_rows(3).desired_width(f32::INFINITY).return_key(new_line));
        r.widget_info(|| WidgetInfo::labeled(Role::MultilineTextInput, ready, t("Write to the assistant")));
        if std::mem::take(&mut self.assistant.begin) {
            r.request_focus();
        }
        let enter = r.has_focus() && ui.input(|i| i.key_pressed(Key::Enter) && !i.modifiers.shift);
        let empty = self.assistant.text.trim().is_empty();
        ui.horizontal(|ui| {
            let mut go = false;
            if busy {
                if ui.button(t("Stop answer")).on_hover_text(t("What is done already stays. Undo takes it back.")).clicked() {
                    self.assistant.chat.stop();
                }
            } else {
                go = ui.add_enabled(ready && !empty, egui::Button::new(t("Send")).fill(ACCENT)).clicked() || enter && ready && !empty;
            }
            let to = if service.is_here() { t("Stays on this computer").to_string() } else { tf!("Goes to {}", service.name) };
            ui.add(Label::new(RichText::new(to).color(DIM).size(11.5)).truncate());
            if go {
                // What is being typed elsewhere belongs to the show already.
                self.flush();
                let mut about = format!("Open show: {}", self.show.name);
                if !picked.is_empty() {
                    about += &format!(". Lights the operator has selected: {}", picked.join(", "));
                }
                let text = std::mem::take(&mut self.assistant.text);
                self.assistant.chat.send(&service, text.trim(), &about);
                self.assistant.begin = true;
            }
        });
    }

    fn setup(&mut self, ui: &mut Ui, mut s: Setup) {
        let mut done = None;
        ScrollArea::vertical().id_salt("setup").auto_shrink(false).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 7.0;
            if let Some(mut f) = s.form.take() {
                if self.form(ui, &mut f, &mut done) {
                    s.form = Some(f);
                }
            } else {
                self.offers(ui, &mut s, &mut done);
            }
        });
        match done {
            None => self.assistant.setup = Some(s),
            Some(None) => self.assistant.begin = true,
            Some(Some(new)) => {
                let kept = &mut self.assistant.kept;
                kept.chosen = new.id.clone();
                match kept.services.iter_mut().find(|x| x.id == new.id) {
                    Some(x) => *x = new,
                    None => kept.services.push(new),
                }
                self.assistant.begin = true;
                self.keep_assistant();
            }
        }
    }

    /// `done` gets None to go back to the chat, or a service that is ready.
    fn offers(&mut self, ui: &mut Ui, s: &mut Setup, done: &mut Option<Option<Service>>) {
        let wide = |ui: &mut Ui, name: &str| ui.add(egui::Button::new(name).min_size(vec2(ui.available_width(), 30.0)).truncate()).clicked();
        if self.assistant.service().is_some() {
            let mut remove = None;
            for x in &self.assistant.kept.services {
                ui.horizontal(|ui| {
                    ui.label(&x.name);
                    ui.label(RichText::new(t("connected")).color(DIM));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let r = ui.button(t("Disconnect"));
                        r.widget_info(|| WidgetInfo::labeled(Role::Button, true, tf!("Disconnect {}", x.name)));
                        if r.on_hover_text(t("Also deletes the key from this computer")).clicked() {
                            remove = Some(x.id.clone());
                        }
                    });
                });
            }
            if let Some(id) = remove {
                self.assistant.chat.stop();
                self.assistant.keys.remove(&id);
                self.assistant.kept.services.retain(|x| x.id != id);
                if self.assistant.kept.chosen == id {
                    self.assistant.kept.chosen = self.assistant.kept.services.first().map(|x| x.id.clone()).unwrap_or_default();
                }
                self.keep_assistant();
            } else if ui.button(t("Back to the chat")).clicked() {
                *done = Some(None);
            }
            ui.separator();
        } else {
            ui.label(t("The assistant answers questions about your show and changes it with you. It needs an AI service, which you choose yourself."));
        }
        ui.label(crate::theme::title(t("With a key of your own")));
        ui.label(RichText::new(t("What you write, and what the assistant looks up in your show, goes to the service. Most charge for it.")).color(DIM));
        let form = |o: &Offer| Form {
            service: Service { id: o.id.into(), name: o.name.into(), kind: o.kind, address: o.address.into(), model: String::new(), models: vec![] },
            key: String::new(), key_page: o.key_page, own: false, job: None, problem: String::new(),
        };
        for o in OFFERS.iter().filter(|o| o.key_page.is_some()) {
            if wide(ui, o.name) {
                s.form = Some(form(o));
            }
        }
        if wide(ui, t("Another service")) {
            let service = Service { id: "own".into(), name: String::new(), kind: Kind::OpenAi, address: String::new(), model: String::new(), models: vec![] };
            s.form = Some(Form { service, key: String::new(), key_page: None, own: true, job: None, problem: String::new() });
        }
        ui.add_space(4.0);
        ui.label(crate::theme::title(t("On this computer")));
        ui.label(RichText::new(t("Free, and nothing leaves the computer. Needs one of these programs, and a strong computer.")).color(DIM));
        for o in OFFERS.iter().filter(|o| o.key_page.is_none()) {
            if wide(ui, o.name) {
                let mut f = form(o);
                look(&mut f);
                s.form = Some(f);
            }
        }
        ui.add_space(4.0);
        ui.label(crate::theme::title(t("With an assistant you use already")));
        ui.label(RichText::new(t("These programs bring their own login, so you need no key. They are made for programmers.")).color(DIM));
        for (i, p) in PROGRAMS.iter().enumerate() {
            let there = s.found.get(i) == Some(&true);
            if wide(ui, &if there { p.name.to_string() } else { tf!("{} (not installed)", p.name) }) {
                if there {
                    *done = Some(Some(Service { id: p.id.into(), name: p.name.into(), kind: Kind::Program, address: String::new(), model: String::new(), models: vec![] }));
                } else {
                    s.missing = if s.missing == Some(i) { None } else { Some(i) };
                }
            }
            if s.missing == Some(i) && !there {
                ui.label(RichText::new(t("Install it with this command in a terminal, then look again:")).color(DIM));
                ui.add(Label::new(RichText::new(p.install).monospace().size(11.5)).wrap().selectable(true));
                ui.horizontal(|ui| {
                    if ui.button(t("Copy command")).clicked() {
                        ui.ctx().copy_text(p.install.into());
                    }
                    if ui.button(t("Look again")).clicked() {
                        s.found = PROGRAMS.iter().map(|p| p.find().is_some()).collect();
                    }
                });
            }
        }
    }

    /// False if it is closed.
    fn form(&mut self, ui: &mut Ui, f: &mut Form, done: &mut Option<Option<Service>>) -> bool {
        match f.job.as_ref().map(|j| j.try_recv()) {
            Some(Ok(Ok(models))) => {
                f.job = None;
                let key = f.key.trim();
                if key.is_empty() {
                    self.assistant.keys.remove(&f.service.id);
                } else if !self.assistant.keys.set(&f.service.id, key) {
                    self.tell(t("This computer has no safe place for the key, so it is needed again after the next start").into(), true);
                }
                f.service.model = service::usual_model(&f.service.id, &models);
                f.service.models = models;
                *done = Some(Some(f.service.clone()));
                return false;
            }
            Some(Ok(Err(e))) => (f.job, f.problem) = (None, e),
            Some(Err(TryRecvError::Disconnected)) => f.job = None,
            _ => {}
        }
        let name = if f.own { t("Another service") } else { f.service.name.as_str() };
        ui.label(crate::theme::title(name));
        let mut go = false;
        if f.own {
            ui.label(RichText::new(t("Any service that works like the one of OpenAI (“OpenAI-compatible”).")).color(DIM));
            edit::field(ui, t("Address, such as https://example.com/v1"), &mut f.service.address);
        }
        if let Some(page) = f.key_page {
            ui.label(t("The service gives you a key on its website, after you sign up there. It is like a password for programs."));
            ui.hyperlink_to(tf!("Get a key from {}", f.service.name), page);
        }
        if f.own || f.key_page.is_some() {
            let label = if f.own { t("Key, if it needs one") } else { t("Paste the key here") };
            let r = ui.add(TextEdit::singleline(&mut f.key).password(true).hint_text(label).desired_width(f32::INFINITY));
            r.widget_info(|| WidgetInfo::labeled(Role::PasswordInput, true, label));
            go = r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
            ui.label(RichText::new(t("The key is kept with the passwords of this computer, never in your show.")).color(DIM));
        }
        if !f.problem.is_empty() {
            ui.add(Label::new(RichText::new(say(&f.problem)).color(ALERT)).wrap().selectable(true));
        }
        let mut back = false;
        ui.horizontal(|ui| {
            let ready = f.job.is_none() && (f.key_page.is_none() || !f.key.trim().is_empty()) && !f.service.address.trim().is_empty();
            go = ui.add_enabled(ready, egui::Button::new(t("Connect")).fill(ACCENT)).clicked() || go && ready;
            back = ui.button(t("Back")).clicked();
            if f.job.is_some() {
                ui.spinner();
            }
        });
        if go {
            look(f);
        }
        !back
    }
}

/// Asks the service for its models, which also tries the key.
fn look(f: &mut Form) {
    let key = Some(f.key.trim().to_string()).filter(|k| !k.is_empty());
    match service::check_address(&f.service.address, key.is_some()) {
        Ok(a) => f.service.address = a,
        Err(e) => return f.problem = e,
    }
    if f.own {
        f.service.name = f.service.address.split("://").nth(1).and_then(|a| a.split(['/', ':']).next()).unwrap_or_default().into();
    }
    f.problem.clear();
    let (tx, rx) = channel();
    let service = f.service.clone();
    std::thread::spawn(move || tx.send(lichtwerk_chat::models(&service, key.as_deref())));
    f.job = Some(rx);
}

/// Yes or no, and whether that goes for all that follows.
fn question(ui: &mut Ui, what: &str, more: &str, all: bool) -> Option<(bool, bool)> {
    let mut answer = None;
    crate::theme::panel(mix(FRAME, ALERT, 0.16)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.add(Label::new(crate::theme::title(what)).wrap());
        if !more.is_empty() {
            let short: String = more.chars().take(300).collect();
            let cut = short.len() < more.len();
            let r = ui.add(Label::new(RichText::new(if cut { short + "…" } else { short }).color(DIM).size(11.5)).wrap());
            if cut {
                r.on_hover_text(more);
            }
        }
        ui.horizontal_wrapped(|ui| {
            if ui.add(egui::Button::new(t("Allow")).fill(ACCENT)).clicked() {
                answer = Some((true, false));
            }
            if ui.button(t("Don't allow")).clicked() {
                answer = Some((false, false));
            }
            if all && ui.button(t("Allow all")).on_hover_text(t("Everything until this answer is finished")).clicked() {
                answer = Some((true, true));
            }
        });
    });
    answer
}

/// A line about a tool that needs nobody any more.
fn did(ui: &mut Ui, what: &str, step: Step, more: &str) {
    let (state, color) = match step {
        Step::Failed => (t("did not work"), ALERT),
        Step::Refused => (t("not allowed"), DIM),
        _ => ("", DIM),
    };
    let text = if state.is_empty() { what.to_string() } else { format!("{what}: {state}") };
    let r = ui.horizontal(|ui| {
        let (r, _) = ui.allocate_exact_size(vec2(12.0, 16.0), Sense::hover());
        if step == Step::Runs {
            ui.painter().circle_stroke(r.center(), 3.0, Stroke::new(1.4, ACCENT));
        } else {
            ui.painter().circle_filled(r.center(), 2.6, if step == Step::Done { ACCENT } else { color });
        }
        ui.add(Label::new(RichText::new(text).color(color).size(11.5)).truncate())
    }).inner;
    if !more.is_empty() {
        r.on_hover_text(more);
    }
}
