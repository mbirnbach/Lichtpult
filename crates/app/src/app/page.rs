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
            self.spot_slider = None;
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
        let now = ctx.input(|i| i.time);
        // The page was turned, or the slider is gone.
        if self.spot_slider.is_some_and(|k| !self.page_sliders(&self.show, self.live.page()).iter().any(|s| (s.1.id, s.2) == k)) {
            (self.spot_slider, self.typed_value) = (None, None);
        }
        for (key, repeat, m) in events {
            if used.iter().any(|u| u.rsplit('+').next() == Some(key.name())) {
                continue;
            }
            if self.type_value(key, now) {
                continue;
            }
            if self.spot_slider.is_some() {
                let by = if m.shift { 0.2 } else if m.alt { 0.01 } else { 0.05 };
                match key {
                    Key::ArrowUp | Key::Plus | Key::Equals => self.push_slider(by),
                    Key::ArrowDown | Key::Minus => self.push_slider(-by),
                    Key::ArrowLeft => self.next_slider(true),
                    Key::ArrowRight | Key::Enter => self.next_slider(false),
                    Key::Escape => self.spot_slider = None,
                    Key::Space if !repeat => self.press_spot(m.shift),
                    _ => {}
                }
                continue;
            }
            match key {
                Key::Enter if !repeat => self.next_slider(false),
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
        // Nobody has to press Enter.
        if self.typed_value.as_ref().is_some_and(|t| now - t.1 > 0.8 || t.0.len() >= 3 && self.spot_slider.is_none()) {
            self.take_typed();
        }
    }

    /// Goes through the sliders of what is picked, or else all of the page.
    fn next_slider(&mut self, back: bool) {
        let show = self.show.clone();
        let of = match self.spot {
            Some(Spot::Cue(c)) => show.cues.get(&c).map(|c| c.modifiers.id),
            Some(Spot::List) => show.pages.get(self.live.page()).map(|p| p.modifiers.id),
            None => None,
        };
        let mut all: Vec<(Uuid, Modifier)> = self.page_sliders(&show, self.live.page()).iter().map(|s| (s.1.id, s.2)).collect();
        if all.is_empty() {
            return self.tell("There are no sliders on this page".into(), false);
        }
        // From one that has its own, only these. A frame has no spot itself.
        if all.iter().any(|s| Some(s.0) == of) && self.spot_slider.is_none_or(|s| Some(s.0) == of) {
            all.retain(|s| Some(s.0) == of);
        }
        let n = all.len();
        let at = all.iter().position(|s| Some(*s) == self.spot_slider);
        let next = at.map_or(0, |i| (if back { i + n - 1 } else { i + 1 }) % n);
        (self.spot_slider, self.spot_moved) = (Some(all[next]), true);
    }

    fn push_slider(&mut self, by: f64) {
        let Some((of, m)) = self.spot_slider else { return };
        let show = self.show.clone();
        let Some(v) = self.page_sliders(&show, self.live.page()).iter().find(|s| (s.1.id, s.2) == (of, m)).map(|s| self.live.read(|e| e.modifier(s.1, m))) else {
            self.spot_slider = None;
            return;
        };
        let mut new = m.at(m.place(v) + by);
        // Beats only have some places, and a small step must reach the next.
        for i in 2..=20 {
            if new != v {
                break;
            }
            new = m.at(m.place(v) + by * i as f64);
        }
        self.run(Command::Modify { of, modifier: m, value: Some(new) });
    }

    /// Collects digits for a fader or slider. True if the key was for that.
    fn type_value(&mut self, key: Key, now: f64) -> bool {
        let fader = match self.spot {
            Some(Spot::Cue(c)) => self.show.pages.iter().flat_map(|p| &p.buttons).any(|b| b.cue == c && b.fader),
            _ => false,
        };
        if self.spot_slider.is_none() && !fader {
            self.typed_value = None;
            return false;
        }
        let begun = self.typed_value.is_some();
        let c = match key {
            Key::Enter if begun => {
                self.take_typed();
                return true;
            }
            Key::Escape if begun => {
                self.typed_value = None;
                return true;
            }
            Key::Backspace if begun => {
                self.typed_value = self.typed_value.take().map(|(mut t, _)| { t.pop(); (t, now) }).filter(|t| !t.0.is_empty());
                return true;
            }
            Key::Period | Key::Comma if self.spot_slider.is_some() => '.',
            // Below zero, for sliders that go there.
            Key::Minus if !begun && self.spot_slider.is_some_and(|s| s.1.range_low() < 0.0) => '-',
            Key::Slash if !begun && self.spot_slider.is_some_and(|s| s.1 == Modifier::BeatMultiplier) => '/',
            k => match k.name().chars().next().filter(|c| k.name().len() == 1 && c.is_ascii_digit()) {
                Some(c) => c,
                None => return false,
            },
        };
        let t = self.typed_value.get_or_insert((String::new(), now));
        if t.0.len() < 6 {
            t.0.push(c);
        }
        t.1 = now;
        true
    }

    /// One digit on a fader is tens: 5 is 50 %, but 05 is 5 %.
    fn take_typed(&mut self) {
        let Some((text, _)) = self.typed_value.take() else { return };
        if let Some((of, modifier)) = self.spot_slider {
            let Some(v) = modifier.typed(&text) else { return };
            self.run(Command::Modify { of, modifier, value: Some(v) });
        } else if let (Some(Spot::Cue(cue)), Ok(n)) = (self.spot, text.parse::<f64>()) {
            let level = (if text.len() == 1 { n / 10.0 } else { n / 100.0 }).clamp(0.0, 1.0);
            self.run(Command::CueLevel { cue: cue.to_string(), level });
        }
    }

    /// What is being typed, beside the thing it is for.
    fn typed_at(&self, ui: &Ui, r: Rect) {
        if let Some((t, _)) = &self.typed_value {
            let g = ui.painter().layout_no_wrap(t.clone(), FontId::proportional(16.0), Color32::WHITE);
            let b = Rect::from_min_size(r.right_top() - vec2(g.size().x + 14.0, -4.0), g.size() + vec2(10.0, 4.0));
            ui.painter().rect_filled(b, 4, MARK.gamma_multiply(0.9));
            ui.painter().galley(b.min + vec2(5.0, 2.0), g, Color32::WHITE);
        }
    }

    /// Marks a slider the keys act on.
    pub fn mark_slider(&mut self, ui: &mut Ui, r: Rect) {
        ui.painter().rect_stroke(r.shrink(1.0), 6, Stroke::new(2.0, MARK), StrokeKind::Inside);
        self.typed_at(ui, r);
        if std::mem::take(&mut self.spot_moved) {
            ui.scroll_to_rect(r.expand(8.0), None);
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
                    self.keys_down.push((Key::Space, ViewportId::ROOT, job));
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
        ui.painter().rect_stroke(r.expand(2.0), 6, Stroke::new(2.0, MARK), StrokeKind::Outside);
        if self.spot_slider.is_some() {
            return;
        }
        self.typed_at(ui, r);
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
