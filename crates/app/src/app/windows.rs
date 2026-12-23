//! Windows besides the main one: Live pages for a second screen or a touch
//! screen, and the preview.

use super::*;
use serde::{Deserialize, Serialize};

/// A window as it is remembered with its show.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Kept {
    /// The page on show, or none for the preview.
    page: Option<String>,
    /// Corner and size inside, as the system counts them.
    at: Option<[f32; 4]>,
    #[serde(default)]
    full: bool,
    /// Pages next to the first one.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    more: Vec<String>,
    /// The main window, which is only here if it has more pages.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    main: bool,
}

/// More would be too narrow for a finger.
pub const MOST_COLUMNS: usize = 4;

struct Pane {
    id: u64,
    preview: bool,
    /// Where it is opened. Must stay the same, or the window would be put back.
    start: Option<[f32; 4]>,
    start_full: bool,
    /// Was its place checked? The screens are only known once the app runs.
    placed: bool,
    /// Frames until a window that came back with its show is looked for behind
    /// the main one, which the system puts in front at the start.
    look: u8,
    now: Option<[f32; 4]>,
    full: bool,
    drag: Option<Pos2>,
    /// How many pages stand next to the first one.
    more: usize,
}

impl Pane {
    fn viewport(&self) -> ViewportId {
        ViewportId::from_hash_of(("window", self.id))
    }
}

#[derive(Default)]
pub struct Windows {
    /// Their pages are in this order in [`Live::pages`], after those of the main window.
    panes: Vec<Pane>,
    /// How many pages the main window has next to its first one.
    more: usize,
    next: u64,
    /// The screens there are, to not open a window where none is any more.
    screens: Vec<Rect>,
}

/// Can enough of the window be seen to grab it?
fn visible(at: [f32; 4], screens: &[Rect]) -> bool {
    let bar = Rect::from_min_size(pos2(at[0], at[1]), vec2(at[2], 40.0));
    screens.iter().map(|s| s.intersect(bar)).any(|r| r.width() >= 80.0 && r.height() >= 20.0)
}

impl App {
    pub fn know_screens(&mut self, screens: Vec<Rect>) {
        self.windows.screens = screens;
    }

    fn open_pane(&mut self, preview: bool, at: Option<[f32; 4]>, full: bool) {
        self.windows.next += 1;
        self.windows.panes.push(Pane { id: self.windows.next, preview, start: at, start_full: full, placed: false, look: 0, now: at, full, drag: None, more: 0 });
    }

    /// Where the pages of a window are among [`App::other_pages`]. Those of
    /// the main window, for `None`, are only the ones next to its first.
    fn places(&self, window: Option<usize>) -> std::ops::Range<usize> {
        let w = &self.windows;
        let own = |p: &Pane| if p.preview { 0 } else { 1 + p.more };
        match window {
            None => 0..w.more,
            Some(i) => {
                let from = w.more + w.panes[..i].iter().map(own).sum::<usize>();
                from..from + own(&w.panes[i])
            }
        }
    }

    pub fn is_split(&self) -> bool {
        self.windows.more > 0
    }

    /// Shows this many pages next to each other in the window the user works in.
    pub fn split(&mut self, ctx: &Context, columns: usize) {
        let front = self.front(ctx);
        let window = self.windows.panes.iter().position(|p| !p.preview && p.viewport() == front);
        self.split_window(window, columns);
    }

    pub fn split_window(&mut self, window: Option<usize>, columns: usize) {
        if self.show.pages.is_empty() {
            return self.tell("This show has no page yet. Make one in the Live tab first.".into(), true);
        }
        let columns = columns.clamp(1, MOST_COLUMNS);
        if window.is_none() {
            self.tab = Tab::Live;
            if self.editor.on {
                self.set_editing(false);
            }
        }
        let (at, mut pages) = (self.places(window), self.other_pages());
        let want = if window.is_none() { columns - 1 } else { columns };
        let main = self.live.page();
        let fade = pages.get(at.start + want.min(at.len())..at.end).and_then(|gone| self.show.pages.get(*gone.first()?)).map(|p| p.fade);
        pages.drain((at.start + want).min(at.end).min(pages.len())..at.end.min(pages.len()));
        for i in at.end..at.start + want {
            // Most want to see another page there.
            let new = (0..self.show.pages.len()).find(|p| *p != main && !pages.contains(p)).unwrap_or(main);
            pages.insert(i.min(pages.len()), new);
        }
        match window {
            None => self.windows.more = columns - 1,
            Some(i) => self.windows.panes[i].more = columns - 1,
        }
        self.live.show_also(pages, fade);
    }

    /// The pages of the other windows, and those next to the first one here.
    fn other_pages(&self) -> Vec<usize> {
        self.live.pages().split_off(1)
    }

    pub fn new_live_window(&mut self) {
        if self.show.pages.is_empty() {
            return self.tell("This show has no page yet. Make one in the Live tab first.".into(), true);
        }
        let shown = self.live.pages();
        // Most want to see another page there.
        let page = (0..self.show.pages.len()).find(|p| !shown.contains(p)).unwrap_or(shown[0]);
        self.live.show_also(shown[1..].iter().copied().chain([page]).collect(), None);
        self.open_pane(false, None, false);
    }

    pub fn toggle_preview_window(&mut self) {
        match self.windows.panes.iter().position(|p| p.preview) {
            Some(i) => self.close_window(i),
            None => self.open_pane(true, None, false),
        }
    }

    pub fn close_window(&mut self, i: usize) {
        let at = self.places(Some(i));
        let pane = self.windows.panes.remove(i);
        if !pane.preview {
            let mut pages = self.other_pages();
            if at.end <= pages.len() {
                let fade = self.show.pages.get(pages[at.start]).map(|p| p.fade);
                pages.drain(at);
                self.live.show_also(pages, fade);
            }
        }
    }

    /// The window the user works in.
    pub fn front(&self, ctx: &Context) -> ViewportId {
        self.windows.panes.iter().map(Pane::viewport).find(|v| !ctx.embed_viewports() && ctx.input_for(*v, |i| i.focused)).unwrap_or(ViewportId::ROOT)
    }

    pub fn close_front(&mut self, ctx: &Context) {
        let front = self.front(ctx);
        match self.windows.panes.iter().position(|p| p.viewport() == front) {
            Some(i) => self.close_window(i),
            None => self.tell("This is the main window. Quit closes Lichtwerk.".into(), false),
        }
    }

    /// Another show was opened, and the live show has forgotten the pages, too.
    pub fn forget_windows(&mut self) {
        self.windows.panes.clear();
        self.windows.more = 0;
        self.live.show_also(vec![], None);
    }

    pub fn kept_windows(&self) -> Vec<Kept> {
        let pages = self.other_pages();
        let names = |window| -> Vec<String> {
            self.places(window).map(|i| pages.get(i).and_then(|i| self.show.pages.get(*i)).map_or(String::new(), |p| p.name.clone())).collect()
        };
        let main = Kept { page: None, at: None, full: false, more: names(None), main: true };
        let others = self.windows.panes.iter().enumerate().map(|(i, p)| {
            let mut all = names(Some(i)).into_iter();
            Kept { page: all.next(), at: p.now, full: p.full, more: all.collect(), main: false }
        });
        Some(main).filter(|m| !m.more.is_empty()).into_iter().chain(others).collect()
    }

    pub fn bring_windows(&mut self, all: &[Kept]) {
        self.forget_windows();
        let mut pages = vec![];
        for k in all {
            // A page can be gone if the show was changed elsewhere.
            let there: Vec<usize> = k.page.iter().chain(&k.more).filter_map(|n| self.show.pages.iter().position(|p| p.name == *n)).take(MOST_COLUMNS - k.main as usize).collect();
            pages.extend(&there);
            if k.main {
                self.windows.more = there.len();
                continue;
            }
            if k.page.is_some() && there.is_empty() {
                continue;
            }
            self.open_pane(k.page.is_none(), k.at, k.full);
            let pane = self.windows.panes.last_mut().expect("just opened");
            (pane.look, pane.more) = (20, there.len().saturating_sub(1));
        }
        self.live.show_also(pages, Some(0.0));
    }

    pub fn draw_windows(&mut self, ctx: &Context, lamps: &[stage::Lamp]) {
        let mut close = vec![];
        for i in 0..self.windows.panes.len() {
            let slots = self.places(Some(i));
            let Windows { panes, screens, .. } = &mut self.windows;
            if !std::mem::replace(&mut panes[i].placed, true) {
                panes[i].start = panes[i].start.filter(|a| visible(*a, screens));
            }
            let pane = &self.windows.panes[i];
            let (id, preview) = (pane.viewport(), pane.preview);
            let page = if preview { None } else { self.other_pages().get(slots.start).copied() };
            let title = match page.and_then(|p| self.show.pages.get(p)) {
                _ if preview => "Preview".to_string(),
                Some(p) => format!("Live: {}", p.name),
                None => "Live".into(),
            };
            let size = pane.start.map_or(if preview { [900.0, 560.0] } else { [760.0, 520.0] }, |s| [s[2], s[3]]);
            let mut b = ViewportBuilder::default().with_title(title).with_app_id("lichtwerk").with_inner_size(size).with_min_inner_size([320.0, 240.0]).with_icon(crate::icon());
            if let Some(s) = pane.start {
                b = b.with_position([s[0], s[1]]);
            }
            if pane.start_full {
                b = b.with_fullscreen(true);
            }
            let before = (self.editor.on, self.learning.is_some(), self.settings_open);
            let own = ctx.show_viewport_immediate(id, b, |ui, class| {
                let own = class != ViewportClass::EmbeddedWindow;
                if own {
                    self.window_keys(ui.ctx(), preview);
                }
                if preview {
                    backdrop(ui.painter(), ui.max_rect());
                }
                let frame = egui::Frame::NONE.fill(if preview { Color32::TRANSPARENT } else { PANEL }).inner_margin(if preview { 0 } else { 10 });
                CentralPanel::default().frame(frame).show(ui, |ui| {
                    if preview {
                        self.preview_pane(ui, i, lamps);
                    } else {
                        self.live_pane(ui, slots.clone(), i + 2);
                    }
                });
                if !own {
                    return false;
                }
                let v = ui.input(|i| i.viewport().clone());
                let pane = &mut self.windows.panes[i];
                pane.full = v.fullscreen.unwrap_or(false);
                // In full screen the place to go back to counts.
                if let (Some(o), Some(s), false) = (v.outer_rect, v.inner_rect, pane.full || v.minimized == Some(true)) {
                    pane.now = Some([o.left(), o.top(), s.width(), s.height()]);
                }
                if pane.look > 0 {
                    pane.look -= 1;
                    let main = ui.ctx().input_for(ViewportId::ROOT, |i| i.viewport().outer_rect);
                    if pane.look == 0 && main.zip(v.outer_rect).is_some_and(|(m, o)| m.contains_rect(o)) {
                        ui.ctx().send_viewport_cmd(ViewportCommand::Focus);
                    }
                }
                if v.close_requested() {
                    close.push(id);
                }
                true
            });
            // What was asked for here goes on in the main window.
            let after = (self.editor.on, self.learning.is_some(), self.settings_open);
            if own && after != before && (after.0 && !before.0 || after.1 && !before.1 || after.2 && !before.2) {
                ctx.send_viewport_cmd_to(ViewportId::ROOT, ViewportCommand::Focus);
            }
        }
        for id in close {
            if let Some(i) = self.windows.panes.iter().position(|p| p.viewport() == id) {
                self.close_window(i);
            }
        }
    }

    fn window_keys(&mut self, ctx: &Context, preview: bool) {
        if preview {
            return self.keys(ctx);
        }
        self.menu_keys(ctx);
        if self.asks_something(ctx) {
            return;
        }
        let used = self.shortcuts(ctx);
        let pressed = |k: Key| ctx.input(|i| i.key_pressed(k) && i.modifiers.is_none()) && !used.iter().any(|u| u == k.name());
        if pressed(Key::T) {
            self.run(Command::Tap);
        }
        if pressed(Key::B) {
            self.act(ctx, Action::Blackout);
        }
        if pressed(Key::F11) {
            self.act(ctx, Action::FullScreen);
        }
    }

    /// Several pages next to each other, each with a menu to choose it. The
    /// first of the main window is no slot; `None` stands for it.
    fn columns(&mut self, ui: &mut Ui, slots: &[Option<usize>], window: usize) {
        let show = self.show.clone();
        ui.columns(slots.len(), |cols| for (n, (ui, slot)) in cols.iter_mut().zip(slots).enumerate() {
            ui.push_id(("column", n), |ui| {
                let mut pages = self.other_pages();
                let Some(at) = slot.map_or(Some(self.live.page()), |s| pages.get(s).copied()).filter(|p| *p < show.pages.len()) else { return };
                let mut to = at;
                let r = ComboBox::from_id_salt("page of this column").width(ui.available_width().min(200.0)).selected_text(&show.pages[at].name).show_ui(ui, |ui| for (i, p) in show.pages.iter().enumerate() {
                    ui.selectable_value(&mut to, i, &p.name);
                }).response;
                let name = if window == 1 { format!("Page {}", n + 1) } else { format!("Page {} in window {window}", n + 1) };
                r.widget_info(|| WidgetInfo::labeled(Role::ComboBox, true, name.clone()));
                // With an id of its own, or it would close the list of pages.
                Popup::context_menu(&r).id(r.id.with("midi")).show(|ui| self.midi_menu(ui, Job::Page { page: show.pages[at].name.clone() }));
                if to != at {
                    match slot {
                        None => self.run(Command::Page { page: show.pages[to].name.clone(), fade: None }),
                        Some(s) => {
                            pages[*s] = to;
                            self.live.show_also(pages, Some(show.pages[to].fade));
                        }
                    }
                }
                ui.add_space(4.0);
                self.play_page(ui, to, slot.is_none());
            });
        });
    }

    /// The page of the main window and those next to it.
    pub fn split_page(&mut self, ui: &mut Ui) {
        let slots: Vec<Option<usize>> = std::iter::once(None).chain(self.places(None).map(Some)).collect();
        self.columns(ui, &slots, 1);
    }

    fn live_pane(&mut self, ui: &mut Ui, slots: std::ops::Range<usize>, window: usize) {
        if slots.len() > 1 && !self.show.pages.is_empty() {
            if let Some((text, problem, _)) = self.message.as_ref().filter(|m| m.2.elapsed() < Duration::from_secs(6)) {
                ui.label(RichText::new(text).color(if *problem { ALERT } else { TEXT }));
            }
            return self.columns(ui, &slots.map(Some).collect::<Vec<_>>(), window);
        }
        let slot = slots.start;
        let show = self.show.clone();
        let mut pages = self.other_pages();
        let Some(at) = pages.get(slot).copied().filter(|p| *p < show.pages.len()) else {
            ui.label("This show has no page for buttons yet.");
            return;
        };
        ui.horizontal_wrapped(|ui| {
            for (i, p) in show.pages.iter().enumerate() {
                let r = ui.selectable_label(i == at, &p.name);
                r.widget_info(|| WidgetInfo::selected(Role::Button, true, i == at, format!("{} in window {}", p.name, window)));
                if r.clicked() && i != at {
                    pages[slot] = i;
                    self.live.show_also(pages.clone(), Some(p.fade));
                }
            }
            if let Some((text, problem, _)) = self.message.as_ref().filter(|m| m.2.elapsed() < Duration::from_secs(6)) {
                ui.add_space(12.0);
                ui.label(RichText::new(text).color(if *problem { ALERT } else { TEXT }));
            }
        });
        ui.add_space(4.0);
        self.play_page(ui, at, false);
    }

    fn preview_pane(&mut self, ui: &mut Ui, i: usize, lamps: &[stage::Lamp]) {
        std::mem::swap(&mut self.drag, &mut self.windows.panes[i].drag);
        let before = self.selected.clone();
        let mut selected = std::mem::take(&mut self.selected);
        let asked = self.stage_view(ui, lamps, &mut selected, &before);
        self.picked_on_stage(selected, &before, asked);
        std::mem::swap(&mut self.drag, &mut self.windows.panes[i].drag);
    }
}

#[cfg(test)]
#[test]
fn windows_stay_in_reach() {
    let one = [Rect::from_min_size(pos2(0.0, 0.0), vec2(1440.0, 900.0))];
    let two = [one[0], Rect::from_min_size(pos2(1440.0, -200.0), vec2(1920.0, 1080.0))];
    let there = [1600.0, -100.0, 700.0, 500.0];
    assert!(visible(there, &two) && !visible(there, &one));
    assert!(visible([1300.0, 100.0, 700.0, 500.0], &one) && !visible([1400.0, 100.0, 700.0, 500.0], &one));
    assert!(!visible([10.0, 895.0, 700.0, 500.0], &one) && !visible(there, &[]));
}
