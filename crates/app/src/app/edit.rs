//! Edit mode of the Live view: arrange buttons, change cues, frames and pages.

use super::*;
use lichtwerk_core::{edit::{BUTTON, GRID, OWN}, modify::SPEEDS, Modifiers as Sliders};
use lichtwerk_live::Place;

/// What the inspector shows. Changes stay here until the user is done with a
/// field, so one edit is one undo step.
#[derive(Clone, PartialEq)]
pub enum Draft {
    Cue { cue: Cue, fader: Option<bool> },
    Frame { at: usize, name: String, modifiers: Sliders },
    /// Cues of the list that stand together.
    Group { id: Uuid, name: String },
    /// `loops` only if there is a cuelist.
    Page { at: usize, name: String, fade: f64, loops: Option<bool>, modifiers: Sliders },
}

impl Draft {
    fn same_thing(&self, o: &Draft) -> bool {
        match (self, o) {
            (Draft::Cue { cue: a, .. }, Draft::Cue { cue: b, .. }) => a.id == b.id,
            (Draft::Group { id: a, .. }, Draft::Group { id: b, .. }) => a == b,
            (Draft::Frame { at: a, .. }, Draft::Frame { at: b, .. }) | (Draft::Page { at: a, .. }, Draft::Page { at: b, .. }) => a == b,
            _ => false,
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
enum What { Buttons, Size(Uuid), Frame(usize), FrameSize(usize), Select }

#[derive(Default)]
pub struct Editor {
    pub on: bool,
    /// Selected cues of the page.
    pub cues: BTreeSet<Uuid>,
    pub frame: Option<usize>,
    pub group: Option<Uuid>,
    pub draft: Option<Draft>,
    /// What is being dragged, and from where on the page.
    drag: Option<(What, Pos2)>,
}

/// Page coordinates to the screen: imported pages start at 13, 7.
pub fn put(origin: Pos2, r: &[f64; 4]) -> Rect {
    Rect::from_min_size(origin + vec2(r[0] as f32 - 8.0, r[1] as f32 - 4.0), vec2(r[2] as f32, r[3] as f32))
}

fn back(origin: Pos2, p: Pos2) -> Pos2 {
    (p - origin + vec2(8.0, 4.0)).to_pos2()
}

fn step(d: f32) -> f64 {
    (d as f64 / GRID).round() * GRID
}

/// Corners of Lightkey's buttons lie on this grid.
fn on_grid(p: Pos2) -> [f64; 2] {
    [(step(p.x - 5.0) + 5.0).max(5.0), (step(p.y - 7.0) + 7.0).max(7.0)]
}


pub fn preset_name(show: &Show, p: &Uuid) -> String {
    show.presets.get(p).map_or(String::new(), |p| if p.name.starts_with(OWN) { t("Values set by hand").into() } else { p.name.clone() })
}

impl App {
    /// The selected thing as it is in the show.
    fn stored(&self, show: &Show) -> Option<Draft> {
        let at = self.live.page();
        let page = show.pages.get(at)?;
        if let Some(f) = self.editor.frame {
            return Some(Draft::Frame { at: f, name: page.frames.get(f)?.name.clone(), modifiers: page.frames[f].modifiers.clone() });
        }
        match self.editor.cues.len() {
            0 if let Some(g) = page.groups.iter().find(|g| Some(g.id) == self.editor.group) => Some(Draft::Group { id: g.id, name: g.name.clone() }),
            0 => Some(Draft::Page { at, name: page.name.clone(), fade: page.fade, loops: (!page.cuelist.is_empty()).then_some(page.loops), modifiers: page.modifiers.clone() }),
            1 => {
                let cue = show.cues.get(self.editor.cues.first()?)?.clone();
                let fader = page.buttons.iter().find(|b| b.cue == cue.id).map(|b| b.fader);
                Some(Draft::Cue { cue, fader })
            }
            _ => None,
        }
    }

    /// Takes a new version of the show from the engine, whoever made it.
    pub fn refresh(&mut self) {
        let new = self.live.show();
        if Arc::ptr_eq(&new, &self.show) {
            return;
        }
        // Keep what is being typed, but not what is out of date.
        let untouched = self.editor.draft == self.stored(&self.show);
        self.take(new);
        let show = self.show.clone();
        self.selected.retain(|l| show.fixtures.iter().any(|f| f.id == *l));
        self.patch.picked = self.patch.picked.filter(|p| show.stage.iter().any(|o| o.id == *p));
        self.editor.cues.retain(|c| show.cues.contains_key(c));
        let frames = show.pages.get(self.live.page()).map_or(0, |p| p.frames.len());
        self.editor.frame = self.editor.frame.filter(|f| *f < frames);
        if untouched {
            self.editor.draft = self.stored(&show);
        }
    }

    pub fn edited<R>(&mut self, r: Result<R, String>, done: &str) -> Option<R> {
        self.refresh();
        match r {
            Ok(r) => {
                if !done.is_empty() {
                    self.tell(done.into(), false);
                }
                Some(r)
            }
            Err(e) => {
                self.tell(e, true);
                None
            }
        }
    }

    /// Writes a finished draft into the show.
    pub fn flush(&mut self) {
        self.flush_light();
        self.flush_object();
        self.flush_preset();
        let Some(draft) = self.editor.draft.take() else { return };
        // The selection may have moved on, so compare with the thing itself.
        let r = match &draft {
            Draft::Cue { cue, fader } => {
                let page = self.show.pages.iter().position(|p| p.buttons.iter().any(|b| b.cue == cue.id));
                let old = page.and_then(|p| self.show.pages[p].buttons.iter().find(|b| b.cue == cue.id)).map(|b| b.fader);
                if self.show.cues.get(&cue.id).is_none_or(|c| c == cue) && *fader == old {
                    return;
                }
                self.live.edit("Change cue", |s| {
                    s.set_cue(cue.clone())?;
                    match (page, fader) {
                        (Some(p), Some(f)) if *fader != old => s.set_button(p, cue.id, *f),
                        _ => Ok(()),
                    }
                })
            }
            Draft::Frame { at, name, modifiers } => {
                let page = self.live.page();
                if self.show.pages.get(page).and_then(|p| p.frames.get(*at)).is_none_or(|f| f.name == *name && f.modifiers == *modifiers) {
                    return;
                }
                self.live.edit("Change frame", |s| {
                    s.rename_frame(page, *at, name)?;
                    s.set_modifiers(modifiers.clone())
                })
            }
            Draft::Group { id, name } => {
                if self.show.pages.iter().flat_map(|p| &p.groups).find(|g| g.id == *id).is_none_or(|g| g.name == *name) {
                    return;
                }
                self.live.edit("Rename group", |s| s.rename_cue_group(*id, name))
            }
            Draft::Page { at, name, fade, loops, modifiers } => {
                let loops = loops.unwrap_or(false);
                let Some(p) = self.show.pages.get(*at).filter(|p| p.name != *name || p.fade != *fade || p.loops != loops || p.modifiers != *modifiers) else { return };
                let renamed = p.name != *name;
                self.live.edit("Change page", |s| {
                    if renamed {
                        s.rename_page(*at, name)?;
                    }
                    (s.pages[*at].fade, s.pages[*at].loops) = (*fade, loops);
                    s.set_modifiers(modifiers.clone())
                })
            }
        };
        self.edited(r, "");
    }

    pub fn set_editing(&mut self, on: bool) {
        if on && self.refuse() {
            return;
        }
        self.flush();
        self.editor = Editor { on, ..Editor::default() };
        if on {
            self.tab = Tab::Live;
        }
    }

    pub fn select_cue(&mut self, id: Uuid) {
        // It can be on a page in another window.
        let page = self.show.pages.iter().position(|p| p.cues.contains(&id) || p.cuelist.contains(&id));
        if let Some(i) = page.filter(|i| *i != self.live.page() && !self.is_locked()) {
            self.run(Command::Page { page: self.show.pages[i].name.clone(), fade: None });
        }
        self.set_editing(true);
        if self.editor.on {
            self.editor.cues = [id].into();
        }
    }

    pub fn new_cue(&mut self, name: &str, presets: Option<Vec<Uuid>>, place: Place) {
        self.flush();
        if self.show.pages.is_empty() {
            let r = self.live.edit("New page", |s| Ok(s.add_page(t("Main"))));
            self.edited(r, "");
        }
        let name = if name.trim().is_empty() { t("New cue") } else { name };
        let r = self.live.new_cue(self.live.page(), name, presets, place);
        if let Some(id) = self.edited(r, "") {
            self.select_cue(id);
        }
    }

    pub fn add_to_cue(&mut self, cue: Uuid, preset: Uuid) {
        self.flush();
        let r = self.live.edit("Add preset to cue", |s| {
            let mut c = s.cues.get(&cue).ok_or(t("no such cue"))?.clone();
            if c.presets.contains(&preset) {
                return Err(tf!("{} has this preset already", c.name));
            }
            // Its own values stay on top.
            let own = c.presets.iter().position(|p| s.presets.get(p).is_some_and(|p| p.name.starts_with(OWN)));
            c.presets.insert(own.unwrap_or(c.presets.len()), preset);
            s.set_cue(c)
        });
        self.edited(r, "");
    }

    pub fn delete_selected(&mut self) {
        self.flush();
        let page = self.live.page();
        if let Some(f) = self.editor.frame.take() {
            let r = self.live.edit("Remove frame", |s| s.remove_frame(page, f));
            self.edited(r, t("Frame removed. Its buttons are still there."));
            return;
        }
        let cues: Vec<Uuid> = std::mem::take(&mut self.editor.cues).into_iter().collect();
        if cues.is_empty() {
            if let Some(g) = self.editor.group.take() {
                let r = self.live.edit("Remove group", |s| s.dissolve_cue_group(g));
                self.edited(r, t("Group removed. Its cues are still there."));
            }
            return;
        }
        let what = if cues.len() == 1 { "Delete cue".into() } else { format!("Delete {} cues", cues.len()) };
        let r = self.live.edit(&what, |s| s.remove_cues(&cues));
        self.edited(r, if cues.len() == 1 { t("Cue deleted") } else { t("Cues deleted") });
    }

    pub fn duplicate_selected(&mut self) {
        self.flush();
        let page = self.live.page();
        let cues = self.editor.cues.clone();
        if cues.is_empty() {
            return;
        }
        let r = self.live.edit("Duplicate", |s| cues.iter().map(|c| s.duplicate_cue(page, *c)).collect::<Result<_, _>>());
        if let Some(new) = self.edited(r, "") {
            self.editor.cues = new;
        }
    }

    pub fn nudge(&mut self, dx: f64, dy: f64) {
        let (page, cues, frame) = (self.live.page(), self.editor.cues.clone(), self.editor.frame);
        let Some(p) = self.show.pages.get(page) else { return };
        if let Some(f) = frame {
            let [x, y, w, h] = p.frames[f].rect;
            let r = self.live.edit("Move frame", |s| s.place_frame(page, f, [x + dx, y + dy, w, h]));
            self.edited(r, "");
            return;
        }
        let to = moved(p, &cues, dx, dy);
        if !to.is_empty() {
            let r = self.live.edit("Move", |s| s.place_buttons(page, &to));
            self.edited(r, "");
        }
    }

    /// A preset dragged from the palette onto the page. `buttons` and `rows`
    /// are where the cues are drawn.
    pub fn drop_preset(&mut self, ui: &mut Ui, origin: Pos2, pane: Rect, cues: &[(Uuid, Rect)], list: Option<Rect>) {
        let Some(preset) = DragAndDrop::payload::<Uuid>(ui.ctx()) else { return };
        let Some(at) = ui.input(|i| i.pointer.latest_pos()).filter(|p| pane.contains(*p) && ui.clip_rect().contains(*p)) else { return };
        let onto = cues.iter().rev().find(|c| c.1.contains(at));
        let in_list = list.is_some_and(|l| l.contains(at));
        let spot = on_grid(back(origin, at) - vec2(BUTTON[0] as f32, BUTTON[1] as f32) / 2.0);
        let mark = match (onto, list) {
            (Some(c), _) => c.1,
            (None, Some(l)) if in_list => Rect::from_min_max(pos2(l.left(), l.bottom() - 4.0), l.max),
            _ => put(origin, &[spot[0], spot[1], BUTTON[0], BUTTON[1]]),
        };
        ui.painter().rect_stroke(mark, 4, Stroke::new(2.0, MARK), StrokeKind::Inside);
        if !ui.input(|i| i.pointer.any_released()) {
            return;
        }
        DragAndDrop::clear_payload(ui.ctx());
        match onto {
            Some((cue, _)) => {
                self.add_to_cue(*cue, *preset);
                self.select_cue(*cue);
            }
            None => {
                let name = preset_name(&self.show, &preset);
                self.new_cue(&name, Some(vec![*preset]), if in_list { Place::List(None) } else { Place::Button(Some(spot)) });
            }
        }
    }

    /// The page with everything on it as objects to move.
    pub fn edit_page(&mut self, ui: &mut Ui) {
        let show = self.show.clone();
        let at = self.live.page();
        let Some(page) = show.pages.get(at) else { return };
        ScrollArea::both().id_salt("edit").auto_shrink(false).show(ui, |ui| {
            let origin = ui.min_rect().min;
            let mut area = Rect::from_min_size(origin, ui.available_size());
            let pointer = ui.input(|i| i.pointer.latest_pos()).map(|p| back(origin, p)).unwrap_or_default();
            let (shift, released) = ui.input(|i| (i.modifiers.shift, i.pointer.any_released()));
            // How far the drag has come, never past the corner of the page.
            let cues = self.editor.cues.clone();
            let shiftable: Vec<[f64; 4]> = match self.editor.drag {
                Some((What::Buttons, _)) => page.buttons.iter().filter(|b| cues.contains(&b.cue)).map(|b| b.rect).collect(),
                Some((What::Frame(f), _)) => page.frames.get(f).map(|f| f.rect).into_iter().collect(),
                _ => vec![],
            };
            let low = |i: usize, min: f64| shiftable.iter().map(|r| min - r[i]).fold(f64::MIN, f64::max);
            let (mut dx, mut dy) = (0.0, 0.0);
            if let Some((what, from)) = self.editor.drag {
                (dx, dy) = (step(pointer.x - from.x), step(pointer.y - from.y));
                if matches!(what, What::Buttons | What::Frame(_)) {
                    dx = dx.max((low(0, 1.0) / GRID).ceil() * GRID);
                    dy = dy.max((low(1, 7.0) / GRID).ceil() * GRID);
                }
            }
            let resized = |r: &[f64; 4]| [r[0], r[1], (r[2] + dx).max(3.0 * GRID), (r[3] + dy).max(2.0 * GRID)];
            let place = |b: &lichtwerk_core::Button| match self.editor.drag {
                Some((What::Buttons, _)) if cues.contains(&b.cue) => [b.rect[0] + dx, b.rect[1] + dy, b.rect[2], b.rect[3]],
                Some((What::Size(c), _)) if c == b.cue => resized(&b.rect),
                Some((What::Frame(f), _)) if page.frames.get(f).is_some_and(|f| f.cues.contains(&b.cue)) => [b.rect[0] + dx, b.rect[1] + dy, b.rect[2], b.rect[3]],
                _ => b.rect,
            };
            let place_frame = |i: usize, r: &[f64; 4]| match self.editor.drag {
                Some((What::Frame(f), _)) if f == i => [r[0] + dx, r[1] + dy, r[2], r[3]],
                Some((What::FrameSize(f), _)) if f == i => [r[0], r[1], (r[2] + dx).max(4.0 * GRID), (r[3] + dy).max(3.0 * GRID)],
                _ => *r,
            };
            let frames: Vec<[f64; 4]> = page.frames.iter().enumerate().map(|(i, f)| place_frame(i, &f.rect)).collect();
            let buttons: Vec<[f64; 4]> = page.buttons.iter().map(place).collect();
            for r in frames.iter().chain(&buttons) {
                area = area.union(put(origin, r).expand(24.0));
            }
            let mut start = None;
            let ground = ui.interact(area, ui.scope_id().with("ground"), Sense::click_and_drag());
            let seen = area.intersect(ui.clip_rect());
            let (gx, gy) = (origin.x + 5.0 - 8.0, origin.y + 7.0 - 4.0);
            let g = GRID as f32;
            let mut y = gy + ((seen.top() - gy) / g).ceil() * g;
            while y < seen.bottom() {
                let mut x = gx + ((seen.left() - gx) / g).ceil() * g;
                while x < seen.right() {
                    ui.painter().rect_filled(Rect::from_center_size(pos2(x, y), Vec2::splat(1.5)), 0, Color32::from_white_alpha(70));
                    x += g;
                }
                y += g;
            }
            if ground.drag_started() {
                start = Some(What::Select);
            }
            if ground.clicked() {
                (self.editor.frame, self.editor.cues) = (None, BTreeSet::new());
            }
            let spot = on_grid(pointer);
            let menu_spot = Id::unique("menu spot");
            if ground.secondary_clicked() {
                ui.data_mut(|d| d.insert_temp(menu_spot, spot));
            }
            ground.context_menu(|ui| {
                if ui.button(t("New button")).clicked() {
                    let spot = ui.data(|d| d.get_temp::<[f64; 2]>(menu_spot));
                    self.new_cue("", None, Place::Button(spot));
                }
                if ui.button(t("New frame")).clicked() {
                    self.new_frame();
                }
            });
            let handle = |ui: &mut Ui, r: Rect, id: Id| {
                let h = Rect::from_center_size(r.right_bottom() - vec2(3.0, 3.0), Vec2::splat(9.0));
                let k = ui.interact(h.expand(3.0), id, Sense::drag()).on_hover_cursor(CursorIcon::ResizeNwSe);
                ui.painter().rect(h, 2, Color32::WHITE, Stroke::new(1.0, FRAME), StrokeKind::Inside);
                k.drag_started()
            };
            for (i, (f, r)) in page.frames.iter().zip(&frames).enumerate() {
                let r = put(origin, r);
                let k = ui.interact(r, ui.scope_id().with(("frame", i)), Sense::click_and_drag());
                k.widget_info(|| WidgetInfo::selected(Role::Button, true, self.editor.frame == Some(i), tf!("Frame {}", f.name)));
                ui.painter().rect_filled(r, 7, FRAME);
                label_in(ui, Rect::from_min_size(r.min + vec2(10.0, 7.0), vec2(r.width() - 20.0, 22.0)), &f.name, TEXT, Align2::LEFT_CENTER);
                if k.clicked() || k.drag_started() || k.secondary_clicked() {
                    (self.editor.frame, self.editor.cues) = (Some(i), BTreeSet::new());
                }
                if k.drag_started() {
                    start = Some(What::Frame(i));
                }
                if self.editor.frame == Some(i) {
                    ui.painter().rect_stroke(r, 7, Stroke::new(2.0, MARK), StrokeKind::Inside);
                    if handle(ui, r, ui.scope_id().with(("frame size", i))) {
                        start = Some(What::FrameSize(i));
                    }
                }
            }
            let mut places = vec![];
            for (b, r) in page.buttons.iter().zip(&buttons) {
                let Some(cue) = show.cues.get(&b.cue) else { continue };
                let r = put(origin, r);
                places.push((b.cue, r));
                self.object(ui, r, cue, b.fader, shift, &mut start);
                if self.editor.cues.len() == 1 && self.editor.cues.contains(&b.cue) && handle(ui, r, ui.scope_id().with(("size", b.cue))) {
                    start = Some(What::Size(b.cue));
                }
            }
            let mut list = None;
            if !page.cuelist.is_empty() {
                let right = places.iter().map(|p| p.1.right()).chain(frames.iter().map(|f| put(origin, f).right())).fold(origin.x, f32::max);
                let left = right + if right > origin.x { 14.0 } else { 0.0 };
                let closed = self.closed.clone();
                for (i, row) in page.rows(|g| closed.contains(&g)).into_iter().enumerate() {
                    let line = |depth: usize| {
                        let x = depth as f32 * 14.0;
                        Rect::from_min_size(pos2(left + x, origin.y + 3.0 + i as f32 * 28.0), vec2(410.0 - x, 27.0))
                    };
                    let (cue, r) = match row {
                        Row::Cue { cue, depth } => (cue, line(depth)),
                        Row::Group { group, depth } => {
                            let r = line(depth);
                            let k = self.group_row(ui, r, group, None);
                            list = Some(list.map_or(r, |l: Rect| l.union(r)));
                            if k.clicked() {
                                if k.interact_pointer_pos().is_some_and(|p| p.x < r.left() + 24.0) {
                                    self.open_or_close(group.id);
                                } else {
                                    (self.editor.frame, self.editor.cues, self.editor.group) = (None, BTreeSet::new(), Some(group.id));
                                }
                            }
                            if self.editor.group == Some(group.id) && self.editor.cues.is_empty() && self.editor.frame.is_none() {
                                ui.painter().rect_stroke(r.shrink(0.75), 4, Stroke::new(2.0, MARK), StrokeKind::Inside);
                            }
                            continue;
                        }
                    };
                    let Some(cue) = show.cues.get(&cue) else { continue };
                    places.push((cue.id, r));
                    self.object(ui, r, cue, false, shift, &mut None);
                    label_in(ui, r.shrink2(vec2(10.0, 0.0)), &times(cue), DIM, Align2::RIGHT_CENTER);
                    list = Some(list.map_or(r, |l: Rect| l.union(r)));
                }
                list = list.map(|l| Rect::from_min_max(l.min, l.max + vec2(0.0, 40.0)));
                area = area.union(list.unwrap_or(area));
            }
            // A drag starts where the button went down, not where it was noticed.
            if let (Some(what), Some(from)) = (start, ui.input(|i| i.pointer.press_origin())) {
                self.editor.drag = Some((what, back(origin, from)));
            }
            if let Some((What::Select, from)) = self.editor.drag {
                let r = Rect::from_two_pos(from, pointer).translate(origin.to_vec2() - vec2(8.0, 4.0));
                ui.painter().rect(r, 2, MARK.gamma_multiply(0.15), Stroke::new(1.0, MARK), StrokeKind::Inside);
                let hit = places.iter().filter(|p| p.1.intersects(r)).map(|p| p.0);
                if released {
                    if !shift {
                        self.editor.cues.clear();
                    }
                    self.editor.frame = None;
                    self.editor.cues.extend(hit);
                }
            }
            self.drop_preset(ui, origin, area, &places, list);
            ui.allocate_rect(area, Sense::hover());
            if released {
                // All drawn already, so the new place shows without a jump.
                let r = match self.editor.drag.take() {
                    _ if dx == 0.0 && dy == 0.0 => return,
                    None | Some((What::Select, _)) => return,
                    Some((What::Buttons, _)) => {
                        let to = moved(page, &cues, dx, dy);
                        self.live.edit("Move", |s| s.place_buttons(at, &to))
                    }
                    Some((What::Size(c), _)) => {
                        let Some(b) = page.buttons.iter().find(|b| b.cue == c) else { return };
                        self.live.edit("Resize", |s| {
                            s.place_buttons(at, &[(c, resized(&b.rect))])?;
                            s.set_button(at, c, b.fader)
                        })
                    }
                    Some((What::Frame(f) | What::FrameSize(f), _)) => self.live.edit("Move frame", |s| s.place_frame(at, f, frames[f])),
                };
                self.edited(r, "");
            }
        });
    }

    /// A button or cuelist row that is selected instead of pressed.
    fn object(&mut self, ui: &mut Ui, r: Rect, cue: &Cue, fader: bool, shift: bool, start: &mut Option<What>) {
        let marked = self.editor.cues.contains(&cue.id);
        let k = ui.interact(r, ui.scope_id().with(("cue", cue.id)), Sense::click_and_drag());
        k.widget_info(|| WidgetInfo::selected(Role::Button, true, marked, &cue.name));
        let tall = fader && r.height() > r.width();
        paint_key(ui, r, if tall { "" } else { &cue.name }, &self.colors[&cue.id], false, k.hovered());
        if tall {
            label_in(ui, Rect::from_min_size(r.min, vec2(r.width(), 24.0)), &cue.name, TEXT, Align2::CENTER_CENTER);
        }
        if fader {
            // A knob tells faders from buttons.
            let line = if tall {
                Rect::from_center_size(pos2(r.center().x, r.bottom() - 14.0), vec2(r.width() * 0.6, 4.0))
            } else {
                Rect::from_center_size(pos2(r.right() - 14.0, r.center().y), vec2(4.0, r.height() * 0.6))
            };
            ui.painter().rect_filled(line, 2, Color32::WHITE);
        }
        if marked {
            ui.painter().rect_stroke(r.shrink(0.75), 4, Stroke::new(2.0, MARK), StrokeKind::Inside);
        }
        let choose = k.clicked() || (k.drag_started() || k.secondary_clicked()) && !marked;
        if choose {
            (self.editor.frame, self.editor.group) = (None, None);
            if !shift {
                self.editor.cues = [cue.id].into();
            } else if marked {
                self.editor.cues.remove(&cue.id);
            } else {
                self.editor.cues.insert(cue.id);
            }
        }
        if k.drag_started() {
            *start = Some(What::Buttons);
        }
        k.context_menu(|ui| {
            if ui.button(t("Duplicate")).clicked() {
                self.duplicate_selected();
            }
            if ui.button(t("Delete")).clicked() {
                self.delete_selected();
            }
            self.midi_menu(ui, Job::Cue { cue: cue.id, how: How::Toggle });
        });
    }

    /// Cues of the list under a common name.
    pub fn new_group(&mut self) {
        self.flush();
        let page = self.live.page();
        let cues: Vec<Uuid> = self.editor.cues.iter().copied().collect();
        let r = self.live.edit("New group", |s| s.group_list_cues(page, &cues, t("New group")));
        if let Some(g) = self.edited(r, "") {
            (self.editor.frame, self.editor.cues, self.editor.group) = (None, BTreeSet::new(), Some(g));
        }
    }

    pub fn new_frame(&mut self) {
        self.flush();
        let page = self.live.page();
        let list = self.show.pages.get(page).map(|p| p.cuelist.clone()).unwrap_or_default();
        let cues: Vec<Uuid> = self.editor.cues.iter().copied().filter(|c| !list.contains(c)).collect();
        let r = self.live.edit("New frame", |s| s.add_frame(page, t("New frame"), &cues));
        if let Some(f) = self.edited(r, "") {
            (self.editor.frame, self.editor.cues) = (Some(f), BTreeSet::new());
        }
    }

    pub fn inspector(&mut self, ui: &mut Ui) {
        let show = self.show.clone();
        let now = self.stored(&show);
        let same = match (&self.editor.draft, &now) {
            (Some(a), Some(b)) => a.same_thing(b),
            (None, None) => true,
            _ => false,
        };
        if !same {
            self.flush();
            self.editor.draft = self.stored(&self.show);
        }
        let mut draft = self.editor.draft.clone();
        ui.spacing_mut().scroll = style::ScrollStyle::solid();
        ScrollArea::vertical().id_salt("inspector").auto_shrink(false).show(ui, |ui| match &mut draft {
            None => {
                let n = self.editor.cues.len();
                ui.label(crate::theme::title(tf!("{n} cues selected")));
                let list = show.pages.get(self.live.page()).map_or(&[][..], |p| &p.cuelist);
                if !self.editor.cues.iter().any(|c| list.contains(c)) {
                    if ui.button(t("Put in a frame")).clicked() {
                        self.new_frame();
                    }
                } else if self.editor.cues.iter().all(|c| list.contains(c)) && ui.button(t("Put in a group")).clicked() {
                    self.new_group();
                }
                if ui.button(t("Duplicate")).clicked() {
                    self.duplicate_selected();
                }
                if ui.button(t("Delete")).clicked() {
                    self.delete_selected();
                }
            }
            Some(Draft::Group { id, name }) => {
                ui.label(crate::theme::title(t("Group of cues")));
                field(ui, t("Group name"), name);
                ui.label(RichText::new(t("Keeps the list tidy. The cues play in the same order as without it.")).color(DIM));
                ui.horizontal(|ui| {
                    for (label, down) in [(t("Up"), false), (t("Down"), true)] {
                        if ui.button(label).clicked() {
                            let r = self.live.edit("Move group", |s| s.move_cue_group(*id, down));
                            self.edited(r, "");
                        }
                    }
                    if ui.button(t("Ungroup")).clicked() {
                        self.delete_selected();
                    }
                });
            }
            Some(Draft::Frame { name, modifiers, .. }) => {
                ui.label(crate::theme::title(t("Frame")));
                field(ui, t("Frame name"), name);
                ui.label(RichText::new(t("Buttons dropped inside belong to it.")).color(DIM));
                slider_list(ui, t("All buttons in this frame follow them."), modifiers);
                if ui.button(t("Remove frame")).on_hover_text(t("Its buttons stay")).clicked() {
                    self.delete_selected();
                }
            }
            Some(Draft::Page { at, name, fade, loops, modifiers }) => {
                ui.label(crate::theme::title(t("Page")));
                field(ui, t("Page name"), name);
                seconds(ui, t("Fade when shown"), fade);
                if let Some(loops) = loops {
                    ui.checkbox(loops, t("Start the cuelist again after its last cue"));
                    slider_list(ui, t("All cues in the list follow them."), modifiers);
                }
                ui.add_space(4.0);
                ui.label(RichText::new(t("Drag presets from the palette onto the page to make buttons. Click a button to change it.")).color(DIM));
                ui.add_space(4.0);
                let at = *at;
                if ui.button(t("Delete page")).on_hover_text(t("With all its cues")).clicked() {
                    self.editor.draft = None;
                    let r = self.live.edit("Delete page", |s| s.remove_page(at));
                    self.edited(r, t("Page deleted"));
                }
            }
            Some(Draft::Cue { cue, fader }) => self.inspect_cue(ui, &show, cue, fader),
        });
        // An action above may have moved on to something else.
        if let (Some(d), Some(old)) = (draft, &self.editor.draft) {
            if d.same_thing(old) && Arc::ptr_eq(&show, &self.show) {
                self.editor.draft = Some(d);
            }
        }
        let busy = ui.input(|i| i.pointer.any_down()) || ui.ctx().egui_wants_keyboard_input();
        if !busy && self.editor.draft != self.stored(&self.show) {
            self.flush();
            self.editor.draft = self.stored(&self.show);
        }
    }

    fn inspect_cue(&mut self, ui: &mut Ui, show: &Show, cue: &mut Cue, fader: &mut Option<bool>) {
        let (on, by_hand) = self.live.read(|e| (e.active_cues().contains(&cue.id), !e.overrides.is_empty()));
        field(ui, t("Cue name"), &mut cue.name);
        let (mut hit, mut find, mut change) = (None, None, None);
        let inside = panel(FRAME).show(ui, |ui| {
            ui.set_width(ui.available_width());
            if cue.presets.is_empty() {
                ui.label(RichText::new(t("Empty. Drag presets here from the palette.")).color(DIM));
            }
            for p in &cue.presets {
                ui.horizontal(|ui| {
                    let name = preset_name(show, p);
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let x = crate::icons::cross(ui);
                        x.widget_info(|| WidgetInfo::labeled(Role::Button, true, tf!("Remove {name} from cue")));
                        if x.clicked() {
                            hit = Some(*p);
                        }
                        ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                            // Values set by hand are not in the palette.
                            if show.presets.get(p).is_none_or(|p| p.name.starts_with(OWN)) {
                                ui.add(Label::new(&name).truncate());
                                return;
                            }
                            let k = ui.add(egui::Button::new(&name).frame(false).truncate()).on_hover_text(t("Click to find it in the palette, double-click to change it"));
                            if k.double_clicked() {
                                change = Some(*p);
                            } else if k.clicked() {
                                find = Some(*p);
                            }
                        });
                    });
                });
            }
        }).response;
        if let Some(p) = hit {
            cue.presets.retain(|x| *x != p);
        }
        if let Some(p) = find {
            self.palette_open = true;
            self.seek.show(p);
        }
        if let Some(p) = change {
            self.edit_preset(p);
        }
        if let Some(preset) = DragAndDrop::payload::<Uuid>(ui.ctx()) {
            if ui.input(|i| i.pointer.latest_pos()).is_some_and(|p| inside.rect.contains(p)) {
                ui.painter().rect_stroke(inside.rect, 7, Stroke::new(2.0, MARK), StrokeKind::Inside);
                if ui.input(|i| i.pointer.any_released()) {
                    DragAndDrop::clear_payload(ui.ctx());
                    self.add_to_cue(cue.id, *preset);
                }
            }
        }
        ui.horizontal_wrapped(|ui| {
            if ui.button(if on { t("Switch off") } else { t("Switch on") }).clicked() {
                self.run(Command::Toggle { cue: cue.id.to_string(), fade: None });
            }
            if ui.add_enabled(by_hand, egui::Button::new(t("Add values set by hand"))).on_disabled_hover_text(t("Set some lights in Design first")).clicked() {
                self.flush();
                let r = self.live.update_cue(cue.id);
                self.edited(r, t("Values are in the cue now"));
            }
        });
        ui.add_space(4.0);
        if fader.is_some() {
            ui.horizontal(|ui| {
                seconds(ui, t("Fade in"), &mut cue.fade_in);
                crate::draw::fade(ui, t("How it fades in"), &mut cue.fade_in_curve, Some(crate::draw::Own { parts: &mut cue.fade_in_parts, selected: &self.selected }));
            });
            ui.horizontal(|ui| {
                seconds(ui, t("Fade out"), &mut cue.fade_out);
                crate::draw::fade(ui, t("How it fades out"), &mut cue.fade_out_curve, Some(crate::draw::Own { parts: &mut cue.fade_out_parts, selected: &self.selected }));
            });
        } else {
            ui.horizontal(|ui| {
                if seconds(ui, t("Fade"), &mut cue.fade_in) {
                    cue.fade_out = cue.fade_in;
                }
                if crate::draw::fade(ui, t("How it fades"), &mut cue.fade_out_curve, Some(crate::draw::Own { parts: &mut cue.fade_out_parts, selected: &self.selected })) {
                    cue.fade_in_curve = cue.fade_out_curve.clone();
                    cue.fade_in_parts = cue.fade_out_parts.clone();
                }
            });
            ui.horizontal(|ui| {
                let mut on = cue.hold.is_some();
                if ui.checkbox(&mut on, t("Move on by itself")).changed() {
                    cue.hold = on.then_some(5.0);
                }
                if let Some(h) = &mut cue.hold {
                    seconds(ui, t("Hold"), h);
                }
            });
            self.time_code(ui, cue);
            ui.checkbox(&mut cue.skip, t("Skip this cue"));
        }
        if let Some(fader) = fader {
            ui.horizontal(|ui| {
                ui.selectable_value(fader, false, t("Button"));
                ui.selectable_value(fader, true, t("Fader"));
            });
            if !*fader {
                ui.checkbox(&mut cue.flash, t("On only while held"));
            }
            ui.checkbox(&mut cue.startup, t("Goes on when the show opens"));
            ui.checkbox(&mut cue.shutdown, t("Lit briefly when the show closes")).on_hover_text(t("For half a second, then all goes dark. Moving heads stay where this cue puts them."));
            ui.checkbox(&mut cue.guarded, t("Not while Lichtwerk is locked")).on_hover_text(t("Nobody can switch it on or off until it is unlocked"));
        }
        if fader.is_some() && cue.group.is_some() {
            ui.label(RichText::new(t("Touches other buttons, so only one of them can be on.")).color(DIM));
            ui.checkbox(&mut cue.sticky, t("Always keep one of them on"));
        }
        ui.horizontal(|ui| {
            ui.add(DragValue::new(&mut cue.priority[2]).range(0..=9).clamp_existing_to_range(false).speed(0.05));
            ui.label(t("Priority")).on_hover_text(t("When two cues want the same light, the higher one wins"));
        });
        slider_list(ui, t("They change this cue while it runs."), &mut cue.modifiers);
        ui.horizontal(|ui| {
            if fader.is_none() {
                for (name, by) in [(t("Up"), -1), (t("Down"), 1)] {
                    if ui.button(name).clicked() {
                        let (page, id) = (self.live.page(), cue.id);
                        let r = self.live.edit("Move cue", |s| s.move_in_cuelist(page, id, by));
                        self.edited(r, "");
                    }
                }
            }
            if ui.button(t("Duplicate")).clicked() {
                self.duplicate_selected();
            }
            if ui.button(t("Delete")).clicked() {
                self.delete_selected();
            }
        });
    }
}

/// Choose which modifiers get a slider on the page.
fn slider_list(ui: &mut Ui, about: &str, m: &mut Sliders) {
    ui.add_space(4.0);
    ui.label(t("Sliders")).on_hover_text(about);
    let mut gone = None;
    for k in m.values.keys().copied().collect::<Vec<_>>() {
        ui.horizontal(|ui| {
            ui.label(t(k.label()));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if crate::icons::cross(ui).clicked() {
                    gone = Some(k);
                }
                if k == Modifier::Speed {
                    ui.menu_button(t("Acts on"), |ui| {
                        for (key, label) in SPEEDS {
                            let mut on = m.speeds.as_ref().is_none_or(|s| s.contains(key));
                            if ui.checkbox(&mut on, t(label)).changed() {
                                let mut s = m.speeds.take().unwrap_or_else(|| SPEEDS.iter().map(|s| s.0.to_string()).collect());
                                if on {
                                    s.insert(key.into());
                                } else {
                                    s.remove(key);
                                }
                                m.speeds = Some(s).filter(|s| s.len() < SPEEDS.len());
                            }
                        }
                    });
                }
            });
        });
    }
    if let Some(k) = gone {
        m.values.remove(&k);
        if k == Modifier::Speed {
            m.speeds = None;
        }
    }
    ui.menu_button(t("Add slider"), |ui| {
        for (k, _, label) in MODIFIERS.into_iter().filter(|k| !m.values.contains_key(&k.0)).collect::<Vec<_>>() {
            if ui.button(t(label)).clicked() {
                m.values.insert(k, k.neutral());
            }
        }
    });
    ui.add_space(4.0);
}

impl App {
    /// When a song or film from another program gets to this cue.
    fn time_code(&self, ui: &mut Ui, cue: &mut Cue) {
        let now = self.live.timecode();
        ui.horizontal(|ui| {
            let mut on = cue.at.is_some();
            if ui.checkbox(&mut on, t("At time code")).on_hover_text(t("For songs and films that another program plays")).changed() {
                cue.at = on.then(|| now.map_or(0.0, |p| p.at));
            }
            let Some(at) = &mut cue.at else { return };
            let key = ui.make_persistent_id((cue.id, "time code"));
            let mut text = ui.data(|d| d.get_temp::<String>(key)).unwrap_or_else(|| timecode::written(*at));
            let good = timecode::read(&text, now.map_or(25.0, |p| p.fps));
            let r = ui.add(TextEdit::singleline(&mut text).desired_width(96.0).text_color_opt(good.is_none().then_some(ALERT)))
                .on_hover_text(t("Hours, minutes and seconds, such as 1:02:03.5. Frames can come after another colon"));
            r.widget_info(|| WidgetInfo::labeled(Role::TextInput, true, t("Time code of the cue")));
            if r.has_focus() {
                ui.data_mut(|d| d.insert_temp(key, text));
            } else if r.lost_focus() {
                ui.data_mut(|d| d.remove::<String>(key));
                if let Some(t) = good {
                    *at = t;
                }
            }
            if ui.add_enabled(now.is_some(), egui::Button::new(tx("Now", "time code"))).on_hover_text(t("Takes the time the song is at")).on_disabled_hover_text(t("No time code is coming in")).clicked() {
                *at = now.map_or(*at, |p| (p.at * 100.0).round() / 100.0);
            }
        });
        if cue.at.is_some() && !self.show.timecode {
            ui.label(RichText::new(t("This show does not follow time code yet. Switch it on under File, MIDI and keys.")).color(ALERT));
        }
    }
}

fn moved(page: &Page, cues: &BTreeSet<Uuid>, dx: f64, dy: f64) -> Vec<(Uuid, [f64; 4])> {
    page.buttons.iter().filter(|b| cues.contains(&b.cue)).map(|b| (b.cue, [b.rect[0] + dx, b.rect[1] + dy, b.rect[2], b.rect[3]])).collect()
}

/// Hold and fade time of a cue in a list, for its row.
pub fn times(cue: &Cue) -> String {
    let n = |v: f64| format!("{} s", (v * 100.0).round() / 100.0);
    match (cue.skip, cue.hold) {
        (true, _) => t("skipped").into(),
        _ if cue.at.is_some() => tf!("at {}, fade {}", timecode::written(cue.at.unwrap_or(0.0)), n(cue.fade_out)),
        (_, Some(h)) => tf!("hold {}, fade {}", n(h), n(cue.fade_out)),
        _ => tf!("fade {}", n(cue.fade_out)),
    }
}

pub fn field(ui: &mut Ui, label: &str, text: &mut String) {
    let r = ui.add(TextEdit::singleline(text).hint_text(label).desired_width(f32::INFINITY));
    r.widget_info(|| WidgetInfo::labeled(Role::TextInput, true, label));
}

fn seconds(ui: &mut Ui, label: &str, v: &mut f64) -> bool {
    ui.horizontal(|ui| {
        let r = ui.add(DragValue::new(v).range(0.0..=3600.0).clamp_existing_to_range(false).speed(0.02).max_decimals(2).suffix(" s"));
        let changed = r.changed();
        r.labelled_by(ui.label(label).id);
        changed
    }).inner
}
