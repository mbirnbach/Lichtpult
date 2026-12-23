//! The offer to download ready-made lights: once on the first start, later
//! whenever the user asks for it.

use super::*;
use lichtwerk_live::download::{Download, State, URL};

pub struct More {
    pub open: bool,
    /// First start: greet, and ask only this once.
    welcome: bool,
    job: Option<Download>,
    /// Remembers the answer; None forgets it when the app closes.
    settings: Option<PathBuf>,
    url: String,
}

impl Default for More {
    fn default() -> More {
        More { open: false, welcome: false, job: None, settings: None, url: URL.into() }
    }
}

impl App {
    /// Greets on the first start, unless there is already something to work with.
    pub fn welcome(&mut self, settings: Option<PathBuf>) {
        let answered = settings.as_ref().and_then(|f| std::fs::read(f).ok())
            .and_then(|b| serde_json::from_slice::<serde_json::Value>(&b).ok())
            .is_some_and(|j| j["offer_lights"] == false);
        self.more.settings = settings;
        if !answered && self.show.fixtures.is_empty() && self.live.library().types().is_empty() {
            (self.more.open, self.more.welcome) = (true, true);
        }
    }

    #[cfg(test)]
    pub fn download_from(&mut self, url: String) {
        self.more.url = url;
    }

    pub fn more_lights(&mut self) {
        self.more.open = true;
    }

    /// Not asked again on the next start.
    fn answered(&mut self) {
        self.more.welcome = false;
        self.keep_setting("offer_lights", false.into());
    }

    /// If this fails, the only harm is one more question.
    pub fn keep_setting(&mut self, name: &str, value: serde_json::Value) {
        let Some(f) = &self.more.settings else { return };
        let mut all: serde_json::Map<String, serde_json::Value> = std::fs::read(f).ok()
            .and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
        all.insert(name.into(), value);
        let _ = f.parent().map_or(Ok(()), std::fs::create_dir_all)
            .and_then(|_| std::fs::write(f, serde_json::Value::Object(all).to_string() + "\n"));
    }

    pub fn more_window(&mut self, ctx: &Context) {
        let state = self.more.job.as_ref().map(Download::state);
        if let Some(State::Loading(_)) = state {
            ctx.request_repaint_after(Duration::from_millis(50));
        }
        if let Some(State::Done(_)) = state {
            if self.more.settings.is_some() && self.more.welcome {
                self.answered();
            }
        }
        if !self.more.open {
            // It went on in the background.
            match state {
                Some(State::Done(n)) => {
                    self.more.job = None;
                    self.tell(tf!("{n} lights are ready in the Patch tab"), false);
                }
                // No dialog in the middle of a show.
                Some(State::Failed(e)) => {
                    self.more.job = None;
                    self.tell(e, true);
                }
                Some(State::Cancelled) => self.more.job = None,
                _ => {}
            }
            return;
        }
        let (mut start, mut close, mut forget, mut patch) = (false, false, false, false);
        let welcome = self.more.welcome;
        let again = !self.live.library().types().is_empty();
        let r = crate::theme::modal(Id::unique("more")).frame(egui::Frame::popup(&ctx.global_style()).inner_margin(20)).show(ctx, |ui| {
            ui.set_width(400.0);
            ui.spacing_mut().item_spacing.y = 10.0;
            ui.spacing_mut().button_padding = vec2(14.0, 7.0);
            let title = |ui: &mut Ui, t: &str| ui.label(RichText::new(t).size(18.0).strong());
            match &state {
                None | Some(State::Cancelled) => {
                    title(ui, if welcome { t("Welcome to Lichtwerk") } else if again { t("Update your lights") } else { t("Get more lights") });
                    ui.label(if again && !welcome {
                        t("Download the newest list of ready-made lights. Your own lights and shows stay as they are.")
                    } else {
                        t("Would you like to download ready-made lights? There are more than 650 models from many makers. You pick yours by name, and Lichtwerk knows how to control it.")
                    });
                    ui.label(RichText::new(t("It's free, about 3 MB, and takes a few seconds. After that you don't need the internet.")).color(DIM));
                    if welcome {
                        ui.label(RichText::new(t("You can also do this later: choose \"Get more lights\" in the Lights menu.")).color(DIM));
                    }
                    ui.horizontal(|ui| {
                        let main = egui::Button::new(RichText::new(t("Download lights")).color(Color32::WHITE)).fill(ACCENT);
                        start = ui.add(main).clicked();
                        forget = ui.button(t("Not now")).clicked();
                    });
                    ui.label(RichText::new(t("From the Open Fixture Library, a free community project.")).small().color(DIM));
                }
                Some(State::Loading(v)) => {
                    title(ui, t("Downloading lights"));
                    ui.add(egui::ProgressBar::new(*v).fill(ACCENT).show_percentage());
                    ui.label(RichText::new(t("You can keep working in the meantime.")).color(DIM));
                    ui.horizontal(|ui| {
                        close = ui.button(t("Continue in the background")).clicked();
                        if ui.button(t("Cancel")).clicked() {
                            if let Some(j) = &self.more.job {
                                j.cancel();
                            }
                        }
                    });
                }
                Some(State::Done(n)) => {
                    title(ui, t("Your lights are ready"));
                    ui.label(tf!("{n} lights are now in the Patch tab. Type the maker or model there to find yours."));
                    ui.horizontal(|ui| {
                        let main = egui::Button::new(RichText::new(t("Add my lights")).color(Color32::WHITE)).fill(ACCENT);
                        patch = ui.add(main).clicked();
                        close = ui.button(t("Close")).clicked();
                    });
                }
                Some(State::Failed(e)) => {
                    title(ui, t("That didn't work"));
                    ui.label(say(e));
                    ui.horizontal(|ui| {
                        let main = egui::Button::new(RichText::new(t("Try again")).color(Color32::WHITE)).fill(ACCENT);
                        start = ui.add(main).clicked();
                        close = ui.button(t("Close")).clicked();
                    });
                }
            }
        });
        if start {
            self.more.job = Some(Download::start(self.live.clone(), &self.more.url));
        } else if forget {
            self.answered();
            self.more.open = false;
        } else if close || patch || r.should_close() {
            self.more.open = false;
            if !matches!(state, Some(State::Loading(_))) {
                self.more.job = None;
            }
        }
        if patch {
            self.act(ctx, Action::Patch);
            self.patch.find = true;
        }
    }
}
