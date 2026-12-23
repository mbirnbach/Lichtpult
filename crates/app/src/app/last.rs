//! Remembers for each show file what was on, for after a restart or a crash.

use super::*;
use lichtwerk_live::Snapshot;
use serde::{Deserialize, Serialize};

/// How many shows are remembered.
const SHOWS: usize = 20;

/// The file, latest show first.
#[derive(Default, Serialize, Deserialize)]
struct Book {
    /// Bring everything back without asking.
    #[serde(default)]
    always: bool,
    #[serde(default)]
    shows: Vec<(PathBuf, Snapshot)>,
    /// The windows each of them had.
    #[serde(default)]
    windows: Vec<(PathBuf, Vec<windows::Kept>)>,
    /// The ways to the lights, the same for all shows.
    #[serde(default)]
    outputs: Vec<Wire>,
    /// The lighting desks it listens to.
    #[serde(default)]
    inputs: Vec<Source>,
}

fn read(file: &Path) -> Book {
    // Damaged or missing: nothing is remembered, which harms nobody.
    std::fs::read(file).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
}

fn write(file: &Path, book: &Book) {
    let part = file.with_extension("part");
    let _ = file.parent().map_or(Ok(()), std::fs::create_dir_all)
        .and_then(|_| std::fs::write(&part, serde_json::to_vec(book).unwrap_or_default()))
        .and_then(|_| std::fs::rename(&part, file));
}

struct Offer {
    state: Snapshot,
    /// What was on when it was made, and since when that is different.
    before: Snapshot,
    moved_on: Option<Instant>,
}

#[derive(Default)]
pub struct Last {
    /// None remembers nothing.
    book: Option<PathBuf>,
    /// The show that is open.
    show: Option<PathBuf>,
    written: Option<Snapshot>,
    windows: Option<Vec<windows::Kept>>,
    looked: Option<Instant>,
    offer: Option<Offer>,
    /// Open last time, for the start screen.
    pub again: Option<PathBuf>,
}

impl App {
    /// Call before the first show is opened.
    pub fn remember(&mut self, book: Option<PathBuf>) {
        self.last.again = book.as_ref().and_then(|b| read(b).shows.into_iter().map(|s| s.0).next()).filter(|f| f.is_file());
        // The lights are where they were.
        let Book { outputs, inputs, .. } = book.as_ref().map(|b| read(b)).unwrap_or_default();
        outputs.into_iter().for_each(|w| self.attach(w));
        self.dmx_in.set(inputs);
        // Apart, since nobody else may read the keys in there.
        self.remember_bridges(book.as_ref().map(|b| b.with_file_name("hue.json")));
        self.last.book = book;
    }

    pub fn keep_wires(&self) {
        if let Some(book) = &self.last.book {
            let mut b = read(book);
            b.outputs = self.wires.clone();
            b.inputs = self.dmx_in.sources();
            write(book, &b);
        }
    }

    /// The show now belongs to this file, or to none.
    pub fn belongs_to(&mut self, file: Option<&Path>) {
        self.last.show = file.map(|f| f.canonicalize().unwrap_or(f.to_path_buf()));
        (self.last.written, self.last.looked, self.last.offer, self.last.windows) = (None, None, None, None);
    }

    /// A show was opened: what about the state it was left in?
    pub fn opened(&mut self, file: &Path) {
        self.belongs_to(Some(file));
        let Some(book) = &self.last.book else { return self.live.startup() };
        let Book { always, shows, windows, .. } = read(book);
        if let Some((_, w)) = windows.into_iter().find(|s| Some(&s.0) == self.last.show.as_ref()) {
            self.bring_windows(&w);
        }
        let state = shows.into_iter().find(|s| Some(&s.0) == self.last.show.as_ref()).map(|s| s.1).filter(|s| !s.is_empty());
        match state {
            Some(s) if always => self.live.restore(&s),
            state => {
                self.live.startup();
                let before = self.live.snapshot();
                self.last.offer = state.filter(|s| *s != before).map(|state| Offer { state, before, moved_on: None });
            }
        }
    }

    /// Writes down what is on, if that changed.
    pub fn keep_last(&mut self, now: bool) {
        if !now && self.last.looked.is_some_and(|t| t.elapsed() < Duration::from_secs(1)) {
            return;
        }
        self.last.looked = Some(Instant::now());
        self.keep_windows();
        let state = self.live.snapshot();
        if let Some(o) = &mut self.last.offer {
            if o.moved_on.is_none() && state != o.before {
                o.moved_on = Some(Instant::now());
            }
            // Still there after a slip, but not all evening.
            if o.moved_on.is_none_or(|t| t.elapsed() < Duration::from_secs(30)) {
                return;
            }
            self.last.offer = None;
        }
        let (Some(book), Some(show)) = (&self.last.book, &self.last.show) else { return };
        if self.last.written.as_ref() == Some(&state) {
            return;
        }
        let mut b = read(book);
        b.shows.retain(|s| s.0 != *show);
        b.shows.insert(0, (show.clone(), state.clone()));
        b.shows.truncate(SHOWS);
        write(book, &b);
        self.last.written = Some(state);
    }

    fn keep_windows(&mut self) {
        let now = self.kept_windows();
        let (Some(book), Some(show)) = (&self.last.book, &self.last.show) else { return };
        // No windows at the start is nothing to write down.
        if self.last.windows.as_ref() == Some(&now) || self.last.windows.is_none() && now.is_empty() && !read(book).windows.iter().any(|w| w.0 == *show) {
            return;
        }
        let mut b = read(book);
        b.windows.retain(|w| w.0 != *show);
        if !now.is_empty() {
            b.windows.insert(0, (show.clone(), now.clone()));
        }
        b.windows.truncate(SHOWS);
        write(book, &b);
        self.last.windows = Some(now);
    }

    fn set_always(&mut self, on: bool) {
        if let Some(book) = &self.last.book {
            let mut b = read(book);
            b.always = on;
            write(book, &b);
        }
    }

    pub fn toggle_always(&mut self) {
        let Some(on) = self.last.book.as_ref().map(|b| !read(b).always) else { return };
        self.set_always(on);
        self.tell(if on { t("From now on, a show opens with what was on last time") } else { t("From now on, you are asked before anything comes back") }.into(), false);
    }

    /// Asks whether to go on where the show was left.
    pub fn offer_bar(&mut self, ui: &mut Ui) {
        let Some(offer) = &self.last.offer else { return };
        let s = &offer.state;
        let n = s.cues.len() + s.waiting.len() + s.presets.len();
        let what = match n {
            _ if s.blackout => t("When this show was last open, it was in blackout.").into(),
            0 => t("When this show was last open, some values were different.").into(),
            1 => t("When this show was last open, 1 cue was on.").into(),
            n => tf!("When this show was last open, {n} cues were on."),
        };
        let (mut back, mut always, mut no) = (false, false, false);
        Panel::top("last").exact_size(34.0).show_separator_line(false).frame(egui::Frame::NONE.fill(FRAME).inner_margin(Margin::symmetric(12, 0))).show(ui, |ui| {
            ui.horizontal_centered(|ui| {
                ui.label(what);
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    no = ui.button(t("Not now")).clicked();
                    always = ui.button(t("Always")).on_hover_text(t("Bring back what was on every time a show opens. The View menu changes this.")).clicked();
                    back = ui.button(t("Bring it back")).clicked();
                });
            });
        });
        if always {
            self.set_always(true);
        }
        if back || always || no {
            if let Some(o) = self.last.offer.take().filter(|_| !no) {
                self.live.restore(&o.state);
            }
        }
    }
}
