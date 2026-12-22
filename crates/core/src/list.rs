//! Groups of cues in a cuelist. They keep a long list tidy and do not change
//! the order it plays in.

use crate::model::*;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

/// Cues that follow each other in the list. Groups can lie inside others, but
/// never overlap by half. The outer one comes first in [`Page::groups`].
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CueGroup {
    pub id: Uuid,
    pub name: String,
    pub cues: Vec<Uuid>,
}

/// One line of the list as people see it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Row<'a> {
    Group { group: &'a CueGroup, depth: usize },
    Cue { cue: Uuid, depth: usize },
}

impl Page {
    /// Groups around a cue, the outer ones first.
    pub fn groups_of(&self, cue: Uuid) -> impl Iterator<Item = &CueGroup> {
        self.groups.iter().filter(move |g| g.cues.contains(&cue))
    }

    /// The list with its groups. `closed` ones show only their name.
    pub fn rows(&self, closed: impl Fn(Uuid) -> bool) -> Vec<Row<'_>> {
        let mut out = vec![];
        for &cue in &self.cuelist {
            let mut depth = 0;
            let mut hidden = false;
            for group in self.groups_of(cue) {
                if hidden {
                    break;
                }
                if group.cues.first() == Some(&cue) {
                    out.push(Row::Group { group, depth });
                }
                hidden = closed(group.id);
                depth += 1;
            }
            if !hidden {
                out.push(Row::Cue { cue, depth });
            }
        }
        out
    }

    /// Puts everything in the order of the list, outer groups first, and drops empty groups.
    pub(crate) fn tidy_groups(&mut self) {
        let at = |c: &Uuid| self.cuelist.iter().position(|x| x == c);
        for g in &mut self.groups {
            g.cues.retain(|c| at(c).is_some());
            g.cues.sort_by_key(at);
        }
        self.groups.retain(|g| !g.cues.is_empty());
        // Stable, so of two groups with the same cues the outer one stays outside.
        self.groups.sort_by_key(|g| (g.cues.first().and_then(at), std::cmp::Reverse(g.cues.len())));
    }
}

impl Show {
    /// Puts cues of a list together under a name. They come together where the
    /// first of them is.
    pub fn group_list_cues(&mut self, page: usize, cues: &[Uuid], name: &str) -> Result<Uuid, String> {
        let p = self.pages.get_mut(page).ok_or("no such page")?;
        let chosen: Vec<Uuid> = p.cuelist.iter().copied().filter(|c| cues.contains(c)).collect();
        let first = *chosen.first().ok_or("select cues of the list first")?;
        for g in &p.groups {
            let inside = g.cues.iter().filter(|c| chosen.contains(c)).count();
            if inside > 0 && inside < g.cues.len() && inside < chosen.len() {
                return Err(format!("\"{}\" would be torn apart: take all of it, or only cues in it", g.name));
            }
        }
        let name = Show::unique(name, "New group", |n| p.groups.iter().any(|g| g.name.eq_ignore_ascii_case(n)));
        let at = p.cuelist.iter().position(|c| *c == first).unwrap_or(0);
        p.cuelist.retain(|c| !chosen.contains(c));
        p.cuelist.splice(at..at, chosen.iter().copied());
        let id = Uuid::new_v4();
        // Around groups of the same cues.
        p.groups.insert(0, CueGroup { id, name, cues: chosen });
        p.tidy_groups();
        Ok(id)
    }

    fn cue_group(&mut self, group: Uuid) -> Result<(&mut Page, usize), String> {
        self.pages.iter_mut().find_map(|p| p.groups.iter().position(|g| g.id == group).map(|i| (p, i))).ok_or("the group is gone".into())
    }

    pub fn rename_cue_group(&mut self, group: Uuid, name: &str) -> Result<(), String> {
        if name.trim().is_empty() {
            return Err("give the group a name".into());
        }
        let (p, i) = self.cue_group(group)?;
        p.groups[i].name = name.trim().into();
        Ok(())
    }

    /// The cues stay.
    pub fn dissolve_cue_group(&mut self, group: Uuid) -> Result<(), String> {
        let (p, i) = self.cue_group(group)?;
        p.groups.remove(i);
        Ok(())
    }

    /// Moves a cue up (negative) or down in its cuelist, step by step. On the
    /// way it goes into groups and out of them again.
    pub fn move_in_cuelist(&mut self, page: usize, id: Uuid, by: isize) -> Result<(), String> {
        let p = self.pages.get_mut(page).ok_or("no such page")?;
        if !p.cuelist.contains(&id) {
            return Err("the cue is not in this cuelist".into());
        }
        for _ in 0..by.unsigned_abs().min(2 * p.cuelist.len()) {
            step(p, &[id], None, by > 0);
        }
        Ok(())
    }

    /// Moves a whole group past what is above or below it.
    pub fn move_cue_group(&mut self, group: Uuid, down: bool) -> Result<(), String> {
        let (p, i) = self.cue_group(group)?;
        let cues = p.groups[i].cues.clone();
        step(p, &cues, Some(group), down);
        Ok(())
    }
}

/// One step for a cue, or for all cues of a group.
fn step(p: &mut Page, block: &[Uuid], group: Option<Uuid>, down: bool) {
    let at = |p: &Page, c: Uuid| p.cuelist.iter().position(|x| *x == c).unwrap_or(0);
    let (lo, hi) = (at(p, block[0]), at(p, block[block.len() - 1]));
    // The innermost group around it, and is it at the edge of that?
    let own = p.groups.iter().position(|g| Some(g.id) == group).unwrap_or(p.groups.len());
    let around = p.groups[..own].iter().rposition(|g| g.cues.contains(&block[0]));
    if let Some(g) = around {
        let edge = if down { p.groups[g].cues.last() == block.last() } else { p.groups[g].cues.first() == block.first() };
        if edge {
            p.groups[g].cues.retain(|c| !block.contains(c));
            return p.tidy_groups();
        }
    }
    let Some(next) = (if down { p.cuelist.get(hi + 1) } else { lo.checked_sub(1).map(|i| &p.cuelist[i]) }).copied() else { return };
    // What comes next is a cue or a whole group beside it.
    let beside = p.groups.iter().position(|g| g.cues.contains(&next) && !g.cues.contains(&block[0]));
    match beside {
        Some(g) if group.is_none() => p.groups[g].cues.extend(block),
        _ => {
            let over = beside.map_or(1, |g| p.groups[g].cues.len());
            let moved: Vec<Uuid> = p.cuelist.drain(lo..=hi).collect();
            let to = if down { lo + over } else { lo - over };
            p.cuelist.splice(to..to, moved);
        }
    }
    p.tidy_groups();
}
