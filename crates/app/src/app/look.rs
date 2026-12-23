//! Windows for finding out why something does not work: the DMX that goes out
//! or comes in, and what controllers and other programs send.

use super::*;
use lichtwerk_core::midi::{Binding, Control};
use lichtwerk_live::log::{Came, Entry, Kind};

const COLS: usize = 16;
const CELL: Vec2 = vec2(38.0, 17.0);

#[derive(Default)]
pub struct Look {
    pub monitor: bool,
    /// The universe on show, of what comes in or of what goes out.
    universe: u16,
    input: bool,
    /// Only the channels of the selected lights.
    chosen: bool,
    pub log: bool,
    paused: bool,
    filter: String,
    /// Shows everything if there is none.
    kind: Option<Kind>,
    entries: Vec<Entry>,
    turn: u64,
    /// The assignment to point out in the MIDI window, and since when.
    pub found: Option<(Binding, Instant)>,
}

impl App {
    pub fn monitor_window(&mut self, ctx: &Context) {
        if !self.look.monitor {
            return;
        }
        ctx.request_repaint_after(Duration::from_millis(50));
        let mut open = true;
        egui::Window::new("DMX monitor").open(&mut open).collapsible(false).resizable(false).default_pos([330.0, 80.0]).show(ctx, |ui| self.monitor(ui));
        self.look.monitor = open;
    }

    fn monitor(&mut self, ui: &mut Ui) {
        let show = self.show.clone();
        let (out, inp) = (self.live.dmx_now(), self.midi.dmx_now());
        let l = &mut self.look;
        l.input &= !inp.is_empty();
        let all: Vec<u16> = if l.input { inp.keys().copied().collect() } else { out.keys().copied().collect() };
        if !all.contains(&l.universe) {
            l.universe = all.first().copied().unwrap_or(1);
        }
        ui.set_width(CELL.x * COLS as f32 + 34.0);
        ui.horizontal(|ui| {
            let name = |input: bool, u: u16| format!("Universe {u}{}", if input { ", coming in" } else { "" });
            let r = ComboBox::from_id_salt("universe").width(170.0).selected_text(name(l.input, l.universe)).show_ui(ui, |ui| {
                for (input, u) in out.keys().map(|u| (false, *u)).chain(inp.keys().map(|u| (true, *u))) {
                    if ui.selectable_label((l.input, l.universe) == (input, u), name(input, u)).clicked() {
                        (l.input, l.universe) = (input, u);
                    }
                }
            });
            r.response.widget_info(|| WidgetInfo::labeled(Role::ComboBox, true, "Universe to watch"));
            ui.add_enabled(!l.input, Checkbox::new(&mut l.chosen, "Only the selected lights"));
        });
        if l.chosen && !l.input {
            return chosen(ui, &show, &self.selected, &out);
        }
        let values: Vec<u8> = if l.input { inp.get(&l.universe).cloned().unwrap_or_default() } else { out.get(&l.universe).map_or(vec![], |d| d.to_vec()) };
        if values.is_empty() {
            ui.label(RichText::new("No lights with a DMX address yet.").color(DIM));
            return;
        }
        let rows = values.len().div_ceil(COLS);
        let (r, p) = ui.allocate_painter(vec2(CELL.x * COLS as f32 + 34.0, CELL.y * rows as f32), Sense::hover());
        r.widget_info(|| WidgetInfo::labeled(Role::Group, true, "DMX values"));
        let from = r.rect.min + vec2(34.0, 0.0);
        for (i, v) in values.iter().enumerate() {
            let at = Rect::from_min_size(from + vec2((i % COLS) as f32, (i / COLS) as f32) * CELL, CELL).shrink(1.0);
            if i % COLS == 0 {
                p.text(at.left_center() - vec2(6.0, 0.0), Align2::RIGHT_CENTER, (i + 1).to_string(), FontId::proportional(10.0), DIM);
            }
            p.rect_filled(at, 2, FRAME);
            let mut bar = at;
            bar.max.x = at.min.x + at.width() * *v as f32 / 255.0;
            p.rect_filled(bar, 2, ACCENT.gamma_multiply(0.7));
            p.text(at.center(), Align2::CENTER_CENTER, v.to_string(), FontId::proportional(10.5), if *v > 0 { TEXT } else { DIM });
        }
        let (universe, input) = (l.universe, l.input);
        let Some(q) = r.hover_pos().map(|q| (q - from) / CELL).filter(|q| q.x >= 0.0 && q.y >= 0.0) else { return };
        let c = q.y as usize * COLS + (q.x as usize).min(COLS - 1);
        let Some(v) = values.get(c) else { return };
        let who = show.occupant(universe, c as u32, c as u32 + 1, None).filter(|_| !input);
        let what = who.map_or(String::new(), |f| format!("\n{}: {}", f.name, view::channel_name(&show, f, c as u16 - f.address)));
        r.on_hover_text_at_pointer(format!("Channel {}: {v} of 255, {:.0} %{what}", c + 1, *v as f64 / 2.55));
    }

    pub fn toggle_log(&mut self) {
        self.look.log = !self.look.log;
        self.live.log.set_on(self.look.log && !self.look.paused);
    }

    pub fn log_window(&mut self, ctx: &Context) {
        if !self.look.log {
            return;
        }
        ctx.request_repaint_after(Duration::from_millis(100));
        if let Some((turn, all)) = self.live.log.since(self.look.turn) {
            (self.look.turn, self.look.entries) = (turn, all);
        }
        let mut open = true;
        egui::Window::new("Control log").open(&mut open).collapsible(false).default_pos([330.0, 80.0]).default_size([720.0, 420.0]).show(ctx, |ui| self.log(ui));
        if !open {
            self.toggle_log();
        }
    }

    fn log(&mut self, ui: &mut Ui) {
        let l = &mut self.look;
        ui.horizontal(|ui| {
            ui.selectable_value(&mut l.kind, None, "Everything");
            for (k, name) in Kind::ALL {
                ui.selectable_value(&mut l.kind, Some(k), name);
            }
            let r = ui.add(TextEdit::singleline(&mut l.filter).hint_text("Find").desired_width(140.0));
            r.widget_info(|| WidgetInfo::labeled(Role::TextInput, true, "Find in the log"));
        });
        let mut find = None;
        let words = l.filter.to_lowercase();
        let fits = |e: &&Entry| e.kind.is_none() || (l.kind.is_none() || e.kind == l.kind) && {
            let line = e.line().to_lowercase();
            words.split_whitespace().all(|w| line.contains(w))
        };
        let shown: Vec<&Entry> = l.entries.iter().filter(fits).collect();
        ui.horizontal(|ui| {
            if ui.button(if l.paused { "Go on" } else { "Pause" }).clicked() {
                l.paused = !l.paused;
                self.live.log.set_on(!l.paused);
            }
            if ui.button("Set a mark").on_hover_text("A line, to find this moment again").clicked() {
                self.live.log.mark();
            }
            if ui.button("Clear the log").clicked() {
                self.live.log.clear();
            }
            if ui.add_enabled(!shown.is_empty(), egui::Button::new("Copy")).on_hover_text("All lines shown here").clicked() {
                ui.ctx().copy_text(shown.iter().map(|e| e.line() + "\n").collect());
            }
            if l.paused {
                ui.label(RichText::new("Paused").color(ALERT));
            }
        });
        ui.separator();
        if shown.is_empty() {
            ui.label(RichText::new(if l.entries.is_empty() { "Nothing yet. Move something on your controller, or send something from the other program." } else { "Nothing here fits. Choose Everything or empty the search." }).color(DIM));
            ui.allocate_space(ui.available_size());
            return;
        }
        ScrollArea::vertical().auto_shrink(false).stick_to_bottom(true).show_rows(ui, 18.0, shown.len(), |ui, rows| {
            for e in &shown[rows] {
                ui.horizontal(|ui| {
                    ui.set_height(18.0);
                    // Each in its place, however long the others are.
                    let mut cell = |width: f32, text: &str, color: Color32| {
                        let (r, _) = ui.allocate_exact_size(vec2(width, 18.0), Sense::hover());
                        ui.new_child(UiBuilder::new().max_rect(r).layout(Layout::left_to_right(Align::Center))).add(Label::new(RichText::new(text).color(color)).truncate());
                    };
                    cell(60.0, &e.time(), DIM);
                    let Some(kind) = e.kind else { return cell(66.0, "Mark", MARK) };
                    cell(66.0, kind.name(), DIM);
                    cell(130.0, &e.who, DIM);
                    cell(210.0, &e.what, TEXT);
                    let color = match e.came {
                        Came::Failed(_) => ALERT,
                        Came::Done(_) => TEXT,
                        Came::Nothing(_) | Came::Sent => DIM,
                    };
                    // Clips have no row in the list.
                    if let Some(b) = e.by.as_ref().filter(|b| !matches!(b.control, Control::Clip { .. })) {
                        if ui.small_button("Show").on_hover_text("Shows this assignment under MIDI and keys").clicked() {
                            find = Some(b.clone());
                        }
                    }
                    ui.add(Label::new(RichText::new(e.result()).color(color)).truncate());
                });
            }
        });
        if let Some(b) = find {
            self.find_assignment(b);
        }
    }

    pub fn find_assignment(&mut self, b: Binding) {
        if self.refuse() {
            return;
        }
        if !self.show.midi.contains(&b) {
            return self.tell("This assignment was changed or removed since then".into(), true);
        }
        if !b.set.is_empty() {
            self.midi.choose_set(Some(&b.set));
        }
        self.midi_open = true;
        self.look.found = Some((b, Instant::now()));
    }
}

/// The channels of each of these lights with their names.
fn chosen(ui: &mut Ui, show: &Show, selected: &BTreeSet<Uuid>, out: &lichtwerk_core::engine::DmxFrame) {
    let lights: Vec<&Fixture> = show.fixtures.iter().filter(|f| selected.contains(&f.id)).collect();
    if lights.is_empty() {
        ui.label(RichText::new("Select lights in the preview to see their values.").color(DIM));
        return;
    }
    ScrollArea::vertical().max_height(480.0).auto_shrink([false, true]).show(ui, |ui| {
        for f in lights {
            if f.hue.is_some() {
                ui.label(crate::theme::title(&f.name));
                ui.label(RichText::new("A Hue light, which has no DMX").color(DIM));
                continue;
            }
            ui.label(crate::theme::title(format!("{}, universe {}", f.name, f.universe)));
            let Some(dmx) = out.get(&f.universe) else { continue };
            Grid::new(f.id).num_columns(3).spacing([16.0, 2.0]).show(ui, |ui| {
                for i in 0..show.footprint(f) {
                    let at = f.address as usize + i as usize;
                    let Some(v) = dmx.get(at) else { break };
                    ui.label(RichText::new(format!("{}", at + 1)).color(DIM));
                    ui.label(view::channel_name(show, f, i));
                    ui.label(v.to_string());
                    ui.end_row();
                }
            });
            ui.add_space(6.0);
        }
    });
}
