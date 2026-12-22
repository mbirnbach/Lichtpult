//! Taking presets from another show, for other lights.

use crate::{effect::{natural, Kind}, model::*, swap::missing};
use std::collections::{BTreeMap, BTreeSet};
use uuid::Uuid;

/// For lights here the light over there whose part they play.
pub type Pairs = BTreeMap<Uuid, Uuid>;

/// What came of it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Taken {
    pub presets: usize,
    /// Were here already, just the same.
    pub known: usize,
    /// Did nothing with these lights.
    pub empty: usize,
    /// Used over there, but not in the lights here: "gobos".
    pub lost: BTreeSet<&'static str>,
}

/// Every preset below these nodes, in order.
pub fn within(nodes: &[PaletteNode]) -> Vec<Uuid> {
    nodes.iter().flat_map(|n| match n {
        PaletteNode::Preset(p) => vec![*p],
        PaletteNode::Group { children, .. } => within(children),
    }).collect()
}

/// The part of the palette with these presets, by their new ids.
fn pick(nodes: &[PaletteNode], new: &BTreeMap<Uuid, Uuid>) -> Vec<PaletteNode> {
    nodes.iter().filter_map(|n| match n {
        PaletteNode::Preset(p) => new.get(p).map(|p| PaletteNode::Preset(*p)),
        PaletteNode::Group { name, exclusive, children } => {
            let children = pick(children, new);
            (!children.is_empty()).then(|| PaletteNode::Group { name: name.clone(), exclusive: *exclusive, children })
        }
    }).collect()
}

fn nothing(p: &Preset) -> bool {
    matches!(&p.body, PresetBody::Look { look, effects } if look.is_empty() && effects.is_empty())
}

impl Show {
    /// A guess which light plays the part of which: the same one, else one of
    /// the same type, else one that can do the same. Lights in excess repeat.
    pub fn pair_lights(&self, from: &Show) -> Pairs {
        let kind = |s: &Show, f: &Fixture| {
            let name = s.profiles.get(&f.profile).map(|p| format!("{} {}", p.manufacturer, p.name).to_lowercase());
            (name, s.can(f, Kind::Movement), s.can(f, Kind::Colour), s.beam_count(f) > 1)
        };
        let sorted = |s: &Show| {
            let mut all: Vec<Fixture> = s.fixtures.clone();
            all.sort_by_cached_key(|f| natural(&f.name));
            all.into_iter().map(|f| (kind(s, &f), f)).collect::<Vec<_>>()
        };
        let theirs = sorted(from);
        let mut turn: BTreeMap<Vec<Uuid>, usize> = BTreeMap::new();
        let mut out = Pairs::new();
        for (k, f) in sorted(self) {
            if theirs.iter().any(|t| t.1.id == f.id) {
                out.insert(f.id, f.id);
                continue;
            }
            let tiers: [&dyn Fn(&(_, bool, bool, bool)) -> bool; 5] = [
                &|t| *t == k, &|t: &(Option<String>, bool, bool, bool)| t.0 == k.0 && k.0.is_some(), &|t| (t.1, t.2, t.3) == (k.1, k.2, k.3), &|t| t.1 == k.1, &|_| true,
            ];
            let Some(all) = tiers.iter().map(|ok| theirs.iter().filter(|t| ok(&t.0)).map(|t| t.1.id).collect::<Vec<_>>()).find(|v| !v.is_empty()) else { break };
            let n = turn.entry(all.clone()).or_default();
            out.insert(f.id, all[*n % all.len()]);
            *n += 1;
        }
        out
    }

    /// Adds presets of another show, with the steps their sequences need.
    pub fn take_presets(&mut self, from: &Show, which: &BTreeSet<Uuid>, pairs: &Pairs) -> Result<Taken, String> {
        let mut wanted: BTreeSet<Uuid> = which.iter().copied().filter(|p| from.presets.contains_key(p)).collect();
        for p in wanted.clone() {
            if let PresetBody::Sequence(s) = &from.presets[&p].body {
                wanted.extend(s.steps.iter().map(|s| s.preset).filter(|p| from.presets.contains_key(p)));
            }
        }
        if wanted.is_empty() {
            return Err("no presets are chosen".into());
        }
        let light = |s: &Show, id: &Uuid| s.fixtures.iter().find(|f| f.id == *id).cloned();
        let pairs: Vec<(Fixture, Fixture)> = pairs.iter().filter_map(|(m, t)| light(self, m).zip(light(from, t))).collect();
        if pairs.is_empty() {
            return Err("choose at least one light".into());
        }
        let mine = |theirs: Uuid| pairs.iter().filter(move |p| p.1.id == theirs).map(|p| p.0.id);

        // The looks with our lights, in a show of their own.
        let mut work = Show { fixtures: self.fixtures.clone(), profiles: self.profiles.clone(), ..Show::default() };
        for id in &wanted {
            let p = &from.presets[id];
            let PresetBody::Look { look, effects } = &p.body else { continue };
            let look = look.iter().flat_map(|(t, l)| mine(*t).map(move |m| (m, l.clone()))).collect();
            let effects = effects.iter().map(|e| Effect {
                fixtures: e.fixtures.iter().flat_map(|f| mine(f.id).map(move |m| EffectFixture { id: m, ..f.clone() })).collect(),
                ..e.clone()
            }).collect();
            work.presets.insert(*id, Preset { name: p.name.clone(), body: PresetBody::Look { look, effects } });
        }
        let mut out = Taken::default();
        for (m, t) in &pairs {
            work.carry_over(from, t, m, &mut out.lost);
        }
        for id in &wanted {
            let Some(mut p) = work.presets.get(id).cloned() else { continue };
            let PresetBody::Look { look, effects } = &mut p.body else { continue };
            // An order follows the places of our lights.
            if let PresetBody::Look { effects: old, .. } = &from.presets[id].body {
                for (e, old) in effects.iter_mut().zip(old) {
                    e.fixtures.retain(|x| work.fixtures.iter().any(|f| f.id == x.id && work.can_do(f, old)));
                    if let Some(order) = old.order.filter(|_| !e.fixtures.is_empty()) {
                        let lights = e.lights().into_iter().collect();
                        *e = old.clone();
                        e.arrange(&work, &lights, order);
                    }
                }
            }
            effects.retain(|e| !e.fixtures.is_empty());
            for (id, l) in look.iter_mut() {
                let Some((profile, mode)) = work.fixtures.iter().find(|f| f.id == *id).and_then(|f| work.mode(f)) else { continue };
                let keep = |p: &Prop, v: &mut Value| missing(profile, mode, p, v).is_none_or(|w| w == "some positions");
                l.all.retain(keep);
                l.beams.values_mut().for_each(|b| b.retain(keep));
                l.beams.retain(|_, b| !b.is_empty());
            }
            look.retain(|_, l| !l.all.is_empty() || !l.beams.is_empty());
            work.presets.insert(*id, p);
        }

        // Looks before the sequences made of them.
        let mut ids: BTreeMap<Uuid, Uuid> = BTreeMap::new();
        let mut fresh: BTreeMap<Uuid, Uuid> = BTreeMap::new();
        let mut add = |show: &mut Show, id: Uuid, p: Preset, ids: &mut BTreeMap<Uuid, Uuid>| {
            // Its name can have got a number when it was taken before.
            let same = |q: &Preset| q.body == p.body && (q.name == p.name || q.name.strip_prefix(p.name.as_str()).is_some_and(|r| r.trim().parse::<u32>().is_ok()));
            if let Some(k) = show.presets.iter().find(|(_, q)| same(q)).map(|(k, _)| *k) {
                ids.insert(id, k);
                return false;
            }
            let name = Show::unique(&p.name, "New preset", |n| show.presets.values().any(|p| p.name.eq_ignore_ascii_case(n)));
            let new = Uuid::new_v4();
            show.presets.insert(new, Preset { name, body: p.body });
            ids.insert(id, new);
            fresh.insert(id, new);
            true
        };
        let steps: BTreeSet<Uuid> = wanted.iter().filter_map(|p| match &from.presets[p].body { PresetBody::Sequence(s) => Some(s), _ => None })
            .filter(|s| s.steps.iter().any(|s| work.presets.get(&s.preset).is_some_and(|p| !nothing(p)))).flat_map(|s| s.steps.iter().map(|s| s.preset)).collect();
        for (id, p) in std::mem::take(&mut work.presets) {
            // A dark step counts too.
            if nothing(&p) && !steps.contains(&id) {
                out.empty += 1;
            } else if add(self, id, p, &mut ids) {
                out.presets += 1;
            } else {
                out.known += 1;
            }
        }
        for id in &wanted {
            let p = &from.presets[id];
            let PresetBody::Sequence(s) = &p.body else { continue };
            let mut s = s.clone();
            if !s.steps.iter().any(|x| steps.contains(&x.preset)) {
                out.empty += 1;
                continue;
            }
            s.steps.retain_mut(|x| ids.get(&x.preset).map(|n| x.preset = *n).is_some());
            s.fade_parts.retain_mut(|f| {
                // Naming no lights would mean all of them.
                let all = f.lights.is_empty();
                f.lights = f.lights.iter().flat_map(|l| mine(*l)).collect();
                all || !f.lights.is_empty()
            });
            if add(self, *id, Preset { name: p.name.clone(), body: PresetBody::Sequence(s) }, &mut ids) {
                out.presets += 1;
            } else {
                out.known += 1;
            }
        }
        if out.presets + out.known == 0 {
            return Err("these presets do nothing that your lights can do".into());
        }

        let mut nodes = pick(&from.palette, &fresh);
        let listed = within(&nodes);
        nodes.extend(fresh.values().filter(|p| !listed.contains(p)).map(|p| PaletteNode::Preset(*p)));
        for n in nodes {
            // "Colours" goes to the "Colours" that are there.
            let home = match &n {
                PaletteNode::Group { name, exclusive, .. } => self.palette.iter_mut().find_map(|m| match m {
                    PaletteNode::Group { name: a, exclusive: b, children } if a == name && b == exclusive => Some(children),
                    _ => None,
                }),
                PaletteNode::Preset(_) => None,
            };
            match (home, n) {
                (Some(home), PaletteNode::Group { children, .. }) => home.extend(children),
                (_, n) => self.palette.push(n),
            }
        }
        Ok(out)
    }

    /// Takes lights out of use, or back in.
    pub fn set_in_use(&mut self, ids: &[Uuid], on: bool) {
        self.fixtures.iter_mut().filter(|f| ids.contains(&f.id)).for_each(|f| f.disabled = !on);
    }
}
