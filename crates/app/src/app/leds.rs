//! Setting single LEDs: a close look at the selected lights, where every LED
//! can be picked.

use super::*;
use lichtpult_core::leds::{numbers, ranges};

/// Numbers of the LEDs picked, from 1, by light. Without any, the whole light is meant.
pub type Picked = BTreeMap<Uuid, BTreeSet<usize>>;

struct Close {
    id: Uuid,
    name: String,
    /// Where the LEDs are, x right and y up, and what they give.
    leds: Vec<(Vec2, f32, Color32)>,
}

fn mix(a: Color32, b: Color32, t: f32) -> Color32 {
    a.lerp_to_gamma(b, t.clamp(0.0, 1.0))
}

impl App {
    /// Selected lights whose LEDs can be set one by one, with their number.
    pub fn with_leds(&self) -> Vec<(Uuid, usize)> {
        self.show.fixtures.iter().filter(|f| self.selected.contains(&f.id))
            .map(|f| (f.id, self.show.leds(f).len())).filter(|l| l.1 > 1).collect()
    }

    /// Drops what no longer fits the selection.
    pub fn tidy_leds(&mut self) {
        if self.leds.is_none() {
            return;
        }
        let can: BTreeMap<Uuid, usize> = self.with_leds().into_iter().collect();
        if can.is_empty() || self.tab != Tab::Design || self.live_only() {
            self.leds = None;
        } else if let Some(p) = &mut self.leds {
            p.retain(|l, n| {
                n.retain(|n| can.get(l).is_some_and(|most| n <= most));
                !n.is_empty()
            });
        }
    }

    /// The lights that values are for, and which of their LEDs; no LEDs
    /// means the whole light.
    pub fn targets(&self) -> Vec<(Uuid, Vec<usize>)> {
        match &self.leds {
            Some(p) if !p.is_empty() => p.iter().map(|(l, n)| (*l, n.iter().copied().collect())).collect(),
            _ => self.show.fixtures.iter().filter(|f| self.selected.contains(&f.id)).map(|f| (f.id, vec![])).collect(),
        }
    }

    /// Beside the selection: switch to single LEDs, and pick them by number.
    pub fn led_bar(&mut self, ui: &mut Ui) {
        let can = self.with_leds();
        if can.is_empty() {
            return;
        }
        let on = self.leds.is_some();
        if ui.selectable_label(on, t("Single LEDs")).on_hover_text(t("Set the LEDs, rings or halves of these lights one by one")).clicked() {
            self.leds = if on { None } else { Some(Picked::new()) };
            self.spread = None;
        }
        let Some(picked) = &self.leds else { return };
        let mut new: Option<Picked> = None;
        let every = |want: &dyn Fn(usize, usize) -> bool| -> Picked {
            can.iter().map(|(l, n)| (*l, (1..=*n).filter(|i| want(*i, *n)).collect())).collect()
        };
        ui.menu_button(t("Pick"), |ui| {
            for (label, want) in [
                (k("All"), (|_, _| true) as fn(usize, usize) -> bool), (k("Every other, from the first"), |i, _| i % 2 == 1), (k("Every other, from the second"), |i, _| i % 2 == 0),
                (k("First half"), |i, n| i <= n.div_ceil(2)), (k("Second half"), |i, n| i > n / 2), (k("None"), |_, _| false),
            ] {
                if ui.button(t(label)).clicked() {
                    new = Some(every(&want));
                }
            }
        });
        // The same numbers on all of them, or nothing to show.
        let first = picked.values().next();
        let same = first.filter(|f| picked.len() == can.len() && picked.values().all(|n| n == *f)).map(|n| ranges(&n.iter().copied().collect::<Vec<_>>()));
        let id = Id::unique("led numbers");
        let mut text = ui.data(|d| d.get_temp::<String>(id)).unwrap_or(same.clone().unwrap_or_default());
        let hint = if picked.is_empty() || same.is_some() { "1-3, 8" } else { t("Various") };
        let r = ui.add(TextEdit::singleline(&mut text).hint_text(hint).desired_width(90.0)).on_hover_text(t("Numbers of the LEDs on every selected light, such as 1-3, 8"));
        r.widget_info(|| WidgetInfo::labeled(Role::TextInput, true, t("Numbers of the LEDs")));
        let mut wrong = None;
        if r.has_focus() {
            ui.data_mut(|d| d.insert_temp(id, text));
        } else if r.lost_focus() {
            ui.data_mut(|d| d.remove::<String>(id));
            if Some(&text) != same.as_ref() && !ui.input(|i| i.key_pressed(Key::Escape)) {
                match numbers(&text, can.iter().map(|c| c.1).max().unwrap_or(1)) {
                    Ok(n) => new = Some(every(&|i, _| n.contains(&i))),
                    Err(e) => wrong = Some(e),
                }
            }
        }
        if let Some(e) = wrong {
            self.tell(e, true);
        }
        if let Some(p) = new {
            self.leds = Some(p);
            self.tidy_leds();
        }
    }

    /// Takes the place of the plan while single LEDs are set.
    pub fn led_view(&mut self, ui: &mut Ui) {
        let lights = self.close_up();
        let Some(mut picked) = self.leds.take() else { return };
        let (rect, area) = ui.allocate_exact_size(ui.available_size(), Sense::click_and_drag());
        let p = ui.painter_at(rect);
        let mut plan = Rect::NOTHING;
        lights.iter().flat_map(|l| &l.leds).for_each(|d| plan.extend_with(d.0.to_pos2()));
        let room = rect.shrink2(vec2(60.0, 60.0));
        let gap = lights.iter().flat_map(|l| l.leds.windows(2).map(|w| (w[0].0 - w[1].0).length())).filter(|d| *d > 1e-3).fold(f32::MAX, f32::min);
        // As large as there is room for, but a short bar must not fill the wall.
        let scale = (room.width() / plan.width().max(1e-3)).min(room.height() / plan.height().max(1e-3)).min(64.0 / gap);
        let place = |v: Vec2| rect.center() + vec2(v.x - plan.center().x, plan.center().y - v.y) * scale;
        let size = (gap * scale * 0.44).clamp(3.0, 26.0);

        let add = ui.input(|i| i.modifiers.shift || i.modifiers.command);
        let mut hit: Option<Vec<(Uuid, usize)>> = None;
        for l in &lights {
            let mut frame = Rect::NOTHING;
            for (i, (at, level, color)) in l.leds.iter().enumerate() {
                let c = place(*at);
                frame.extend_with(c);
                let on = picked.get(&l.id).is_some_and(|n| n.contains(&(i + 1)));
                let r = ui.interact(Rect::from_center_size(c, Vec2::splat(size * 2.0)), ui.scope_id().with((l.id, i)), Sense::click());
                r.widget_info(|| WidgetInfo::selected(Role::Button, true, on, format!("{} LED {}", l.name, i + 1)));
                p.circle_filled(c, size, mix(Color32::from_rgb(52, 52, 70), *color, level.sqrt()));
                if on {
                    p.circle_stroke(c, size + 1.0, Stroke::new((size * 0.16).clamp(1.5, 3.0), Color32::WHITE));
                }
                if size >= 10.0 {
                    let bright = level.sqrt() * (0.3 * color.r() as f32 + 0.6 * color.g() as f32 + 0.1 * color.b() as f32);
                    p.text(c, Align2::CENTER_CENTER, i + 1, FontId::proportional((size * 0.8).min(14.0)), if bright > 130.0 { Color32::BLACK } else { TEXT });
                }
                if r.clicked() {
                    hit = Some(vec![(l.id, i + 1)]);
                }
            }
            p.text(frame.center_top() - vec2(0.0, size + 12.0), Align2::CENTER_CENTER, &l.name, FontId::proportional(13.0), TEXT);
        }
        if area.clicked() && !add {
            picked.clear();
        }
        if area.drag_started() {
            self.drag = ui.input(|i| i.pointer.press_origin());
        }
        if let (Some(from), Some(to)) = (self.drag, ui.input(|i| i.pointer.latest_pos())) {
            let r = Rect::from_two_pos(from, to);
            p.rect(r, 2, Color32::from_white_alpha(20), Stroke::new(1.0, Color32::WHITE), StrokeKind::Inside);
            if area.drag_stopped() {
                self.drag = None;
                let r = r.expand(size * 0.5);
                if !add {
                    picked.clear();
                }
                for l in &lights {
                    let inside = l.leds.iter().enumerate().filter(|(_, d)| r.contains(place(d.0))).map(|(i, _)| i + 1);
                    picked.entry(l.id).or_default().extend(inside);
                }
            }
        }
        for (light, n) in hit.into_iter().flatten() {
            let had = picked.get(&light).is_some_and(|p| p.contains(&n));
            if !add {
                picked.clear();
            }
            let of = picked.entry(light).or_default();
            if had && add { of.remove(&n); } else { of.insert(n); }
        }
        picked.retain(|_, n| !n.is_empty());
        let hint = if picked.is_empty() { t("Click LEDs or drag over them, then set them below. Hold Shift for more.") } else { t("Values below are for these LEDs. Press Escape to go back to whole lights.") };
        p.text(rect.center_bottom() - vec2(0.0, 18.0), Align2::CENTER_CENTER, hint, FontId::proportional(13.0), DIM);
        self.leds = Some(picked);
    }

    fn close_up(&self) -> Vec<Close> {
        let show = &self.show;
        let mut below = 0.0;
        self.live.read(|e| show.fixtures.iter().filter(|f| self.selected.contains(&f.id)).filter_map(|f| {
            let leds = show.leds(f);
            if leds.len() < 2 {
                return None;
            }
            let beams = e.resolved().get(&f.id).map_or(&[][..], |b| b.as_slice());
            let mut at: Vec<Vec2> = leds.iter().filter_map(|l| {
                let of: Vec<(f64, f64)> = l.iter().filter_map(|b| show.beam_position(f, *b)).collect();
                let n = of.len() as f64;
                (n > 0.0).then(|| vec2((of.iter().map(|p| p.0).sum::<f64>() / n) as f32, (of.iter().map(|p| p.1).sum::<f64>() / n) as f32))
            }).collect();
            // Rings have the same middle, and new lights have no place yet.
            let apart = at.len() == leds.len() && at.iter().enumerate().all(|(i, a)| at[i + 1..].iter().all(|b| (*a - *b).length() > 0.05));
            if !apart {
                let from = f.placement.as_ref().map_or_else(|| {
                    below -= 20.0;
                    vec2(0.0, below)
                }, |p| vec2(p.x as f32, p.y as f32));
                at = (0..leds.len()).map(|i| from + vec2((i as f32 - (leds.len() - 1) as f32 / 2.0) * 3.0, 0.0)).collect();
            }
            let none = Props::new();
            let leds = leds.iter().zip(at).map(|(l, at)| {
                let b = l.first().and_then(|b| beams.get(*b as usize)).unwrap_or(&none);
                (at, (view::light(show, f, b) * e.master) as f32, view::color_of(b).map_or(Color32::from_rgb(255, 244, 220), |c| hex(&c)))
            }).collect();
            Some(Close { id: f.id, name: f.name.clone(), leds })
        }).collect())
    }
}
