//! Changes to cues and pages. Every function leaves the show consistent.

use crate::{midi::Action, model::*};
use std::collections::{BTreeMap, BTreeSet};
use uuid::Uuid;

/// Values that belong to a single cue sit in a preset with this name start.
/// It is not in the palette. Lightkey marks its own the same way.
pub const OWN: &str = "#####";

/// Buttons snap to steps of this size.
pub const GRID: f64 = 12.0;
pub const BUTTON: [f64; 2] = [120.0, 36.0];
/// What an edit may use as the top left corner of a page.
pub const CORNER: [f64; 2] = [17.0, 7.0];
const TITLE: f64 = 24.0;
const EDGE: f64 = 4.0;

/// Do two buttons touch? Then only one of them can be on.
pub fn attached(a: &[f64; 4], b: &[f64; 4]) -> bool {
    let near = |p: f64, q: f64| (p - q).abs() < 0.5;
    // Shared length along one axis.
    let common = |i: usize| (a[i] + a[i + 2]).min(b[i] + b[i + 2]) - a[i].max(b[i]) > 0.5;
    let meet = |i: usize| near(a[i] + a[i + 2], b[i]) || near(b[i] + b[i + 2], a[i]);
    meet(0) && common(1) || meet(1) && common(0)
}

/// Gives every rect the number of its cluster of touching rects.
pub fn clusters(rects: &[[f64; 4]]) -> Vec<usize> {
    let mut cluster: Vec<usize> = (0..rects.len()).collect();
    for i in 0..rects.len() {
        for j in 0..i {
            if attached(&rects[i], &rects[j]) {
                let (from, to) = (cluster[i], cluster[j]);
                cluster.iter_mut().filter(|c| **c == from).for_each(|c| *c = to);
            }
        }
    }
    cluster
}

fn holds(r: &[f64; 4], x: f64, y: f64) -> bool {
    x >= r[0] && x <= r[0] + r[2] && y >= r[1] && y <= r[1] + r[3]
}

fn clear_of(a: &[f64; 4], b: &[f64; 4]) -> bool {
    let gap = GRID - 1.0;
    a[0] >= b[0] + b[2] + gap || b[0] >= a[0] + a[2] + gap || a[1] >= b[1] + b[3] + gap || b[1] >= a[1] + a[3] + gap
}

impl Frame {
    /// Frames always enclose their buttons.
    fn enclose(&mut self, buttons: &[Button]) {
        let [x, y, w, h] = self.rect;
        let (mut x0, mut y0, mut x1, mut y1) = (x, y, x + w, y + h);
        for b in buttons.iter().filter(|b| self.cues.contains(&b.cue)) {
            x0 = x0.min(b.rect[0] - EDGE);
            y0 = y0.min(b.rect[1] - TITLE);
            x1 = x1.max(b.rect[0] + b.rect[2] + EDGE);
            y1 = y1.max(b.rect[1] + b.rect[3] + EDGE);
        }
        self.rect = [x0, y0, x1 - x0, y1 - y0];
    }
}

impl Page {
    pub fn new(name: String) -> Page {
        Page { name, cues: vec![], frames: vec![], buttons: vec![], fade: 0.0, cuelist: vec![], groups: vec![], loops: false, priority: 5, modifiers: Default::default() }
    }

    /// A spot that touches nothing, as far left as possible.
    pub fn free_place(&self, [w, h]: [f64; 2]) -> [f64; 2] {
        let taken: Vec<[f64; 4]> = self.frames.iter().map(|f| f.rect).chain(self.buttons.iter().map(|b| b.rect)).collect();
        let right = taken.iter().map(|r| r[0] + r[2]).fold(CORNER[0], f64::max);
        let mut x = CORNER[0];
        while x < right + GRID {
            // Stay as high as a page usually is.
            for row in 0..16 {
                let y = CORNER[1] + row as f64 * GRID;
                if taken.iter().all(|t| clear_of(&[x, y, w, h], t)) {
                    return [x, y];
                }
            }
            x += GRID;
        }
        [x + GRID, CORNER[1]]
    }
}

impl Show {
    fn page_mut(&mut self, page: usize) -> Result<&mut Page, String> {
        self.pages.get_mut(page).ok_or_else(|| "there is no such page".into())
    }

    /// `wanted`, with a number added if `taken` says so.
    pub(crate) fn unique(wanted: &str, fallback: &str, taken: impl Fn(&str) -> bool) -> String {
        let base = if wanted.trim().is_empty() { fallback } else { wanted.trim() };
        let mut name = base.to_string();
        let mut n = 2;
        while taken(&name) {
            name = format!("{base} {n}");
            n += 1;
        }
        name
    }

    fn cue_name(&self, wanted: &str) -> String {
        Show::unique(wanted, "New cue", |n| self.cues.values().any(|c| c.name.eq_ignore_ascii_case(n)))
    }

    /// Puts touching buttons into groups. Groups that stay together keep their number.
    fn regroup(&mut self, page: usize) {
        let Some(p) = self.pages.get(page) else { return };
        let mut next = self.cues.values().filter_map(|c| c.group).max().unwrap_or(0) + 1;
        let mut used = BTreeSet::new();
        let framed: BTreeSet<Uuid> = p.frames.iter().flat_map(|f| &f.cues).copied().collect();
        let areas = p.frames.iter().map(|f| f.cues.iter().copied().collect::<BTreeSet<_>>())
            .chain([p.buttons.iter().map(|b| b.cue).filter(|c| !framed.contains(c)).collect()]);
        for area in areas {
            let buttons: Vec<&Button> = p.buttons.iter().filter(|b| area.contains(&b.cue)).collect();
            let mut members: BTreeMap<usize, Vec<Uuid>> = BTreeMap::new();
            for (b, c) in buttons.iter().zip(clusters(&buttons.iter().map(|b| b.rect).collect::<Vec<_>>())) {
                members.entry(c).or_default().push(b.cue);
            }
            for cues in members.into_values() {
                let old: Vec<(Option<u32>, bool)> = cues.iter().filter_map(|c| self.cues.get(c)).map(|c| (c.group, c.sticky)).collect();
                let group = (cues.len() > 1).then(|| {
                    old.iter().filter_map(|o| o.0).find(|g| !used.contains(g)).unwrap_or_else(|| {
                        next += 1;
                        next - 1
                    })
                });
                used.extend(group);
                let sticky = group.is_some() && old.iter().any(|o| o.0 == group && o.1);
                for c in cues {
                    if let Some(c) = self.cues.get_mut(&c) {
                        (c.group, c.sticky) = (group, sticky);
                    }
                }
            }
        }
    }

    fn insert_cue(&mut self, name: &str, presets: Vec<Uuid>, priority: [i32; 3], fade: f64) -> Uuid {
        let id = Uuid::new_v4();
        let name = self.cue_name(name);
        self.cues.insert(id, Cue {
            id, name, presets, fade_in: fade, fade_out: fade, fade_in_curve: None, fade_out_curve: None, fade_in_parts: vec![], fade_out_parts: vec![], hold: None, priority,
            group: None, flash: false, sticky: false, level: 1.0, skip: false, at: None, startup: false, shutdown: false, guarded: false, modifiers: Default::default(),
        });
        id
    }

    /// A new button. Without a place it goes where there is room.
    pub fn add_button(&mut self, page: usize, name: &str, presets: Vec<Uuid>, at: Option<[f64; 2]>) -> Result<Uuid, String> {
        let p = self.page_mut(page)?;
        let [x, y] = at.unwrap_or_else(|| p.free_place(BUTTON));
        let priority = [p.priority, 0, 5];
        let id = self.insert_cue(name, presets, priority, 0.5);
        let p = self.page_mut(page)?;
        p.cues.push(id);
        p.buttons.push(Button { cue: id, rect: [x, y, BUTTON[0], BUTTON[1]], fader: false, vertical: false });
        self.place_buttons(page, &[(id, [x, y, BUTTON[0], BUTTON[1]])])?;
        Ok(id)
    }

    /// A new cue in the cuelist, below `after` or at the end.
    pub fn add_to_cuelist(&mut self, page: usize, after: Option<Uuid>, name: &str, presets: Vec<Uuid>) -> Result<Uuid, String> {
        let list = &self.page_mut(page)?.cuelist;
        let at = after.and_then(|a| list.iter().position(|c| *c == a)).map_or(list.len(), |i| i + 1);
        let near = list.get(at.saturating_sub(1)).copied();
        let near = near.and_then(|c| self.cues.get(&c)).map(|c| (c.priority, c.group, c.fade_in));
        let next = self.cues.values().filter_map(|c| c.group).max().unwrap_or(0) + 1;
        let (priority, group, fade) = near.unwrap_or(([self.pages[page].priority, 5, 0], Some(next), 0.5));
        let id = self.insert_cue(name, presets, priority, fade);
        if let Some(c) = self.cues.get_mut(&id) {
            c.group = group;
        }
        let p = &mut self.pages[page];
        // Below a cue of a group, it belongs to that group too.
        if let Some(above) = after.filter(|a| p.cuelist.contains(a)) {
            p.groups.iter_mut().filter(|g| g.cues.contains(&above)).for_each(|g| g.cues.push(id));
        }
        p.cuelist.insert(at, id);
        p.tidy_groups();
        Ok(id)
    }

    /// Moves or resizes buttons. Where a button ends up decides its frame and
    /// which buttons it is attached to.
    pub fn place_buttons(&mut self, page: usize, to: &[(Uuid, [f64; 4])]) -> Result<(), String> {
        let p = self.pages.get_mut(page).ok_or("there is no such page")?;
        for (id, rect) in to {
            if rect.iter().any(|v| !v.is_finite()) || rect[2] < GRID || rect[3] < GRID {
                return Err("a button cannot be that small".into());
            }
            let b = p.buttons.iter_mut().find(|b| b.cue == *id).ok_or("there is no such button")?;
            b.rect = [rect[0].max(0.0), rect[1].max(0.0), rect[2], rect[3]];
            let (x, y) = (b.rect[0] + b.rect[2] / 2.0, b.rect[1] + b.rect[3] / 2.0);
            let old = p.frames.iter().position(|f| f.cues.contains(id));
            let new = p.frames.iter().position(|f| holds(&f.rect, x, y));
            if old != new {
                p.frames.iter_mut().for_each(|f| f.cues.retain(|c| c != id));
                if let Some(f) = new {
                    p.frames[f].cues.push(*id);
                }
            }
            if old != new || new.is_none() {
                let priority = new.map_or(0, |f| p.frames[f].priority);
                if let Some(c) = self.cues.get_mut(id) {
                    c.priority[1] = priority;
                }
            }
        }
        let Page { frames, buttons, .. } = p;
        frames.iter_mut().for_each(|f| f.enclose(buttons));
        self.regroup(page);
        Ok(())
    }

    /// Changes name, contents, timing and options of a cue. Its place, and so
    /// its group, stays. In a group, `sticky` counts for all.
    pub fn set_cue(&mut self, new: Cue) -> Result<(), String> {
        if new.name.trim().is_empty() {
            return Err("give the cue a name".into());
        }
        let ok = |s: f64| (0.0..=3600.0).contains(&s);
        if !ok(new.fade_in) || !ok(new.fade_out) || !new.hold.is_none_or(ok) {
            return Err("times must be between 0 and 3600 seconds".into());
        }
        if !new.at.is_none_or(|t| (0.0..crate::timecode::DAY).contains(&t)) {
            return Err("a time code is between 0:00:00 and 24:00:00".into());
        }
        new.fading_in().check()?;
        new.fading_out().check()?;
        if let Some(p) = new.presets.iter().find(|p| !self.presets.contains_key(p)) {
            return Err(format!("there is no preset {p}"));
        }
        let old = self.cues.get_mut(&new.id).ok_or("there is no such cue")?;
        let sticky = new.sticky && old.group.is_some();
        let dropped: Vec<Uuid> = old.presets.iter().copied().filter(|p| !new.presets.contains(p)).collect();
        let (group, all) = (old.group, old.sticky != sticky);
        let priority = [old.priority[0], old.priority[1], new.priority[2]];
        *old = Cue { name: new.name.trim().into(), group, sticky, priority, ..new };
        if all {
            self.cues.values_mut().filter(|c| c.group == group).for_each(|c| c.sticky = sticky);
        }
        self.drop_own(&dropped);
        Ok(())
    }

    pub fn set_button(&mut self, page: usize, cue: Uuid, fader: bool) -> Result<(), String> {
        let b = self.page_mut(page)?.buttons.iter_mut().find(|b| b.cue == cue).ok_or("there is no such button")?;
        b.fader = fader;
        b.vertical = b.rect[3] > b.rect[2];
        Ok(())
    }

    /// Own values nobody uses any more.
    fn drop_own(&mut self, presets: &[Uuid]) {
        for p in presets {
            let own = self.presets.get(p).is_some_and(|x| x.name.starts_with(OWN));
            if own && !self.cues.values().any(|c| c.presets.contains(p)) {
                self.presets.remove(p);
            }
        }
    }

    pub fn remove_cues(&mut self, ids: &[Uuid]) -> Result<(), String> {
        if let Some(id) = ids.iter().find(|i| !self.cues.contains_key(i)) {
            return Err(format!("there is no cue {id}"));
        }
        let mut presets = vec![];
        for id in ids {
            presets.extend(self.cues.remove(id).into_iter().flat_map(|c| c.presets));
        }
        for p in &mut self.pages {
            p.cues.retain(|c| !ids.contains(c));
            p.cuelist.retain(|c| !ids.contains(c));
            p.tidy_groups();
            p.buttons.retain(|b| !ids.contains(&b.cue));
            p.frames.iter_mut().for_each(|f| f.cues.retain(|c| !ids.contains(c)));
        }
        self.drop_own(&presets);
        self.check_bindings();
        (0..self.pages.len()).for_each(|p| self.regroup(p));
        Ok(())
    }

    /// An independent copy: a button beside the others, or the next cue of the list.
    pub fn duplicate_cue(&mut self, page: usize, id: Uuid) -> Result<Uuid, String> {
        let old = self.cues.get(&id).ok_or("there is no such cue")?.clone();
        let presets = old.presets.iter().map(|p| match self.presets.get(p) {
            Some(x) if x.name.starts_with(OWN) => {
                let (copy, new) = (x.clone(), Uuid::new_v4());
                self.presets.insert(new, copy);
                new
            }
            _ => *p,
        }).collect();
        let button = self.page_mut(page)?.buttons.iter().find(|b| b.cue == id).cloned();
        let new = match &button {
            None => self.add_to_cuelist(page, Some(id), &old.name, presets)?,
            Some(b) => {
                let [x, y] = self.pages[page].free_place([b.rect[2], b.rect[3]]);
                let new = self.add_button(page, &old.name, presets, Some([x, y]))?;
                if let Some(n) = self.pages[page].buttons.iter_mut().find(|n| n.cue == new) {
                    (n.fader, n.vertical) = (b.fader, b.vertical);
                }
                self.place_buttons(page, &[(new, [x, y, b.rect[2], b.rect[3]])])?;
                new
            }
        };
        if let Some(c) = self.cues.get_mut(&new) {
            (c.fade_in, c.fade_out, c.hold, c.flash, c.level) = (old.fade_in, old.fade_out, old.hold, old.flash, old.level);
            (c.fade_in_curve, c.fade_out_curve) = (old.fade_in_curve, old.fade_out_curve);
            (c.fade_in_parts, c.fade_out_parts) = (old.fade_in_parts, old.fade_out_parts);
            c.priority[2] = old.priority[2];
            c.modifiers = old.modifiers.copy();
            (c.shutdown, c.guarded) = (old.shutdown, old.guarded);
        }
        Ok(new)
    }

    /// Frames buttons that are not in a frame yet; without any, adds an empty frame.
    pub fn add_frame(&mut self, page: usize, name: &str, cues: &[Uuid]) -> Result<usize, String> {
        let p = self.page_mut(page)?;
        if p.frames.iter().any(|f| f.cues.iter().any(|c| cues.contains(c))) {
            return Err("some of these buttons are in a frame already".into());
        }
        let name = Show::unique(name, "New frame", |n| p.frames.iter().any(|f| f.name.eq_ignore_ascii_case(n)));
        let first = p.buttons.iter().find(|b| cues.contains(&b.cue)).map(|b| b.rect);
        let rect = first.unwrap_or_else(|| {
            let [x, y] = p.free_place([129.0, 137.0]);
            [x - EDGE, y, 129.0, 137.0]
        });
        let mut f = Frame { name, cues: cues.to_vec(), rect, priority: 5, modifiers: Default::default() };
        f.enclose(&p.buttons);
        p.frames.push(f);
        let at = p.frames.len() - 1;
        for c in cues {
            if let Some(c) = self.cues.get_mut(c) {
                c.priority[1] = 5;
            }
        }
        self.regroup(page);
        Ok(at)
    }

    /// Moves a frame with everything in it. Its size never cuts off a button.
    pub fn place_frame(&mut self, page: usize, frame: usize, rect: [f64; 4]) -> Result<(), String> {
        let Page { frames, buttons, .. } = self.page_mut(page)?;
        let f = frames.get_mut(frame).ok_or("there is no such frame")?;
        let rect = [rect[0].max(0.0), rect[1].max(0.0), rect[2].max(4.0 * GRID), rect[3].max(3.0 * GRID)];
        for b in buttons.iter_mut().filter(|b| f.cues.contains(&b.cue)) {
            b.rect[0] += rect[0] - f.rect[0];
            b.rect[1] += rect[1] - f.rect[1];
        }
        f.rect = rect;
        f.enclose(buttons);
        self.regroup(page);
        Ok(())
    }

    pub fn rename_frame(&mut self, page: usize, frame: usize, name: &str) -> Result<(), String> {
        self.page_mut(page)?.frames.get_mut(frame).ok_or("there is no such frame")?.name = name.trim().into();
        Ok(())
    }

    /// Takes the frame away and leaves its buttons.
    pub fn remove_frame(&mut self, page: usize, frame: usize) -> Result<(), String> {
        let p = self.page_mut(page)?;
        if frame >= p.frames.len() {
            return Err("there is no such frame".into());
        }
        for c in p.frames.remove(frame).cues {
            if let Some(c) = self.cues.get_mut(&c) {
                c.priority[1] = 0;
            }
        }
        self.regroup(page);
        Ok(())
    }

    pub fn add_page(&mut self, name: &str) -> usize {
        let name = Show::unique(name, "New page", |n| self.pages.iter().any(|p| p.name.eq_ignore_ascii_case(n)));
        self.pages.push(Page::new(name));
        self.pages.len() - 1
    }

    pub fn rename_page(&mut self, page: usize, name: &str) -> Result<(), String> {
        let name = name.trim();
        if name.is_empty() {
            return Err("give the page a name".into());
        }
        if self.pages.iter().enumerate().any(|(i, p)| i != page && p.name.eq_ignore_ascii_case(name)) {
            return Err(format!("there is a page \"{name}\" already"));
        }
        let old = std::mem::replace(&mut self.page_mut(page)?.name, name.into());
        for a in self.midi.iter_mut().map(|b| &mut b.action).chain(self.keys.iter_mut().map(|k| &mut k.action)).chain(self.midi_out.iter_mut().map(|o| &mut o.action)) {
            if let Action::Page { page } = a {
                if *page == old {
                    *page = name.into();
                }
            }
        }
        Ok(())
    }

    /// Takes the page and all its cues away.
    pub fn remove_page(&mut self, page: usize) -> Result<(), String> {
        let p = self.page_mut(page)?;
        let cues: Vec<Uuid> = p.cues.iter().chain(&p.cuelist).copied().collect();
        self.remove_cues(&cues)?;
        self.pages.remove(page);
        self.check_bindings();
        Ok(())
    }
}
