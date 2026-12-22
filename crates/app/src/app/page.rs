//! Playing the Live page from the keyboard.

use super::*;

/// What the keys act on.
#[derive(Clone, Copy, PartialEq)]
pub enum Spot { Cue(Uuid), List }

/// The nearest thing in a direction. What is rather beside than ahead does not count.
pub fn nearest<T: Copy>(from: (f64, f64), all: impl Iterator<Item = (T, (f64, f64))>, (x, y): (f64, f64)) -> Option<T> {
    all.filter_map(|(t, at)| {
        let (dx, dy) = (at.0 - from.0, at.1 - from.1);
        let (ahead, aside) = (dx * x + dy * y, (dx * y - dy * x).abs());
        (ahead > 0.5 && aside <= ahead * 1.5).then_some((ahead + aside * 2.0, t))
    }).min_by(|a, b| a.0.total_cmp(&b.0)).map(|n| n.1)
}

impl App {
    fn step_spot(&mut self, dir: (f64, f64)) {
        let Some(page) = self.show.pages.get(self.live.page()) else { return };
        let middle = |r: &[f64; 4]| (r[0] + r[2] / 2.0, r[1] + r[3] / 2.0);
        let mut all: Vec<(Spot, (f64, f64))> = page.buttons.iter().map(|b| (Spot::Cue(b.cue), middle(&b.rect))).collect();
        let now = self.spot.and_then(|s| all.iter().find(|a| a.0 == s)).map(|a| a.1);
        // The list stands to the right of everything and is as tall as the page.
        let right = page.buttons.iter().map(|b| b.rect[0] + b.rect[2]).fold(0.0, f64::max);
        if !page.cuelist.is_empty() {
            all.push((Spot::List, (right + 200.0, now.map_or(7.0, |n| n.1))));
        }
        let from = now.or_else(|| all.iter().find(|a| self.spot == Some(a.0)).map(|a| a.1));
        let next = match from {
            Some(_) if self.spot == Some(Spot::List) => {
                // Back to the topmost of the buttons beside it.
                if dir.0 < 0.0 { all.iter().filter(|a| a.0 != Spot::List).max_by(|a, b| (a.1.0 - a.1.1).total_cmp(&(b.1.0 - b.1.1))).map(|a| a.0) } else { None }
            }
            Some(from) => nearest(from, all.iter().copied().filter(|a| Some(a.0) != self.spot), dir),
            // The first button comes before the list.
            None => all.iter().min_by(|a, b| (a.0 == Spot::List, a.1.1, a.1.0).partial_cmp(&(b.0 == Spot::List, b.1.1, b.1.0)).unwrap_or(std::cmp::Ordering::Equal)).map(|a| a.0),
        };
        if next.is_some() {
            (self.spot, self.spot_moved) = (next, true);
        }
    }

    /// Arrows pick a button, Space presses it, plus and minus move a fader.
    /// Without a button, Space goes to the next cue of the list.
    pub fn page_keys(&mut self, ctx: &Context, used: &[String]) {
        let events: Vec<(Key, bool, Modifiers)> = ctx.input(|i| i.events.iter().filter_map(|e| match e {
            Event::Key { key, pressed: true, repeat, modifiers, .. } if !modifiers.command && !modifiers.ctrl => Some((*key, *repeat, *modifiers)),
            _ => None,
        }).collect());
        for (key, repeat, m) in events {
            if used.iter().any(|u| u.rsplit('+').next() == Some(key.name())) {
                continue;
            }
            match key {
                Key::ArrowLeft => self.step_spot((-1.0, 0.0)),
                Key::ArrowRight => self.step_spot((1.0, 0.0)),
                Key::ArrowUp => self.step_spot((0.0, -1.0)),
                Key::ArrowDown => self.step_spot((0.0, 1.0)),
                // Held down, it must not run through the whole list.
                Key::Space if !repeat => self.press_spot(m.shift),
                Key::Plus | Key::Equals | Key::Minus => {
                    let by = if m.alt { 0.01 } else { 0.1 } * if key == Key::Minus { -1.0 } else { 1.0 };
                    let Some(Spot::Cue(cue)) = self.spot else { continue };
                    if self.show.pages.iter().flat_map(|p| &p.buttons).any(|b| b.cue == cue && b.fader) {
                        let level = self.live.read(|e| e.cue_level(cue)).unwrap_or(0.0);
                        let level = (((level + by) * 100.0).round() / 100.0).clamp(0.0, 1.0);
                        self.run(Command::CueLevel { cue: cue.to_string(), level });
                    }
                }
                _ => {}
            }
        }
    }

    fn press_spot(&mut self, back: bool) {
        let show = self.show.clone();
        let Some(page) = show.pages.get(self.live.page()) else { return };
        match self.spot {
            Some(Spot::Cue(c)) => {
                let Some(cue) = show.cues.get(&c) else { return };
                if cue.flash {
                    // On until the key comes up.
                    let job = Job::Cue { cue: c, how: How::Hold };
                    if let Err(e) = self.midi.key(&job, true) {
                        self.tell(e, true);
                    }
                    self.keys_down.push((Key::Space, job));
                } else {
                    self.run(Command::Toggle { cue: c.to_string(), fade: None });
                }
            }
            _ if !page.cuelist.is_empty() => self.run(Command::Go { page: Some(page.name.clone()), back, fade: None }),
            _ => {}
        }
    }

    /// Marks the place the keys act on.
    pub fn mark_spot(&mut self, ui: &mut Ui, r: Rect) {
        ui.painter().rect_stroke(r.expand(2.0), 6, Stroke::new(2.0, edit::MARK), StrokeKind::Outside);
        if std::mem::take(&mut self.spot_moved) {
            ui.scroll_to_rect(r.expand(8.0), None);
        }
    }

    /// The line with the name of a group of cues. A click on the triangle opens or closes it.
    pub fn group_row(&mut self, ui: &mut Ui, r: Rect, g: &lichtwerk_core::list::CueGroup, on: Option<&str>) -> Response {
        let open = !self.closed.contains(&g.id);
        let k = ui.interact(r, ui.scope_id().with(("cue group", g.id)), Sense::click());
        k.widget_info(|| WidgetInfo::selected(Role::Button, true, open, format!("Group {}", g.name)));
        ui.painter().rect_filled(r, 4, if k.hovered() { KEY } else { FRAME });
        let c = r.left_center() + vec2(12.0, 0.0);
        let tip = if open { [vec2(-5.0, -3.0), vec2(5.0, -3.0), vec2(0.0, 4.0)] } else { [vec2(-3.0, -5.0), vec2(4.0, 0.0), vec2(-3.0, 5.0)] };
        ui.painter().add(Shape::convex_polygon(tip.map(|v| c + v).to_vec(), TEXT, Stroke::NONE));
        let inside = Rect::from_min_max(r.min + vec2(24.0, 0.0), r.max - vec2(10.0, 0.0));
        label_in(ui, inside.with_max_x(inside.right() - 150.0), &g.name, TEXT, Align2::LEFT_CENTER);
        // Closed, it still tells what is on in it.
        let (text, color) = match on.filter(|_| !open) {
            Some(name) => (name.to_string(), Color32::WHITE),
            None => (if g.cues.len() == 1 { "1 cue".into() } else { format!("{} cues", g.cues.len()) }, DIM),
        };
        label_in(ui, inside.with_min_x(inside.right() - 140.0), &text, color, Align2::RIGHT_CENTER);
        k
    }

    pub fn open_or_close(&mut self, group: Uuid) {
        if !self.closed.remove(&group) {
            self.closed.insert(group);
        }
    }
}
