//! Brings a show up to date with a newer version of its stage plan. Looks,
//! cues and everything else that Lichtpult adds stay.

use super::{mvr::{self, About, Plan, METRE}, write, write_type::{clean, mode_names}};
use lichtpult_core::{stage::StageObject, *};
use std::collections::{BTreeMap, BTreeSet};
use uuid::Uuid;

/// What can be taken over by itself.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub enum What {
    New,
    Address,
    Type,
    Place,
    Name,
    Stage,
    /// Lights that the plan no longer has.
    Gone,
    /// The same for trusses and other things.
    GoneStage,
}

impl What {
    pub const ALL: [What; 8] = [What::New, What::Address, What::Type, What::Place, What::Name, What::Stage, What::Gone, What::GoneStage];

    /// Taking things away can cost work, so that is for people to decide.
    pub fn usual(self) -> bool {
        !matches!(self, What::Gone | What::GoneStage)
    }
}

pub struct Change {
    pub what: What,
    /// In the show, or in the plan if it is new.
    id: Uuid,
    /// "Spot 3: 1.017 to 2.001"
    pub text: String,
}

/// How a show and a newer plan differ.
pub struct Update {
    plan: Plan,
    /// The show as this plan's program would see it.
    base: Plan,
    /// In the plan, by what they are in the show.
    lights: BTreeMap<Uuid, Uuid>,
    things: BTreeMap<Uuid, Uuid>,
    pub changes: Vec<Change>,
    pub notes: Vec<String>,
}

const NEAR: f64 = 0.1;

fn apart(a: f64, b: f64) -> bool {
    (a - b).abs() > NEAR
}

/// Between two directions, the short way round.
fn turn(a: f64, b: f64) -> f64 {
    (b - a + 180.0).rem_euclid(360.0) - 180.0
}

fn high(a: Option<f64>, b: Option<f64>) -> bool {
    a.zip(b).map_or(a != b, |(a, b)| (a - b).abs() > 0.015)
}

fn moved(a: &Fixture, b: &Fixture) -> bool {
    a.placement.as_ref().zip(b.placement.as_ref()).is_some_and(|(a, b)| {
        apart(a.x, b.x) || apart(a.y, b.y) || high(a.height_m, b.height_m) || turn(a.home_deg, b.home_deg).abs() > 0.5
            || turn(a.rotation_deg, b.rotation_deg).abs() > 0.5 || a.pan_inverted != b.pan_inverted
    })
}

fn differs(a: &StageObject, b: &StageObject) -> bool {
    apart(a.x, b.x) || apart(a.y, b.y) || apart(a.size.0, b.size.0) || apart(a.size.1, b.size.1)
        || turn(a.rotation_deg, b.rotation_deg).abs() > 0.5 || high(a.height_m, b.height_m) || a.name != b.name
}

/// By id, else by what `key` gives if that is unique on both sides.
fn pair<K: Ord>(ours: &[(Uuid, Option<K>)], theirs: &[(Uuid, Option<K>)], out: &mut BTreeMap<Uuid, Uuid>) {
    let taken: BTreeSet<Uuid> = out.values().copied().collect();
    let index = |list: &[(Uuid, Option<K>)], skip: &dyn Fn(&Uuid) -> bool| -> Vec<usize> { (0..list.len()).filter(|i| list[*i].1.is_some() && !skip(&list[*i].0)).collect() };
    let mine = index(ours, &|i| out.contains_key(i));
    let other = index(theirs, &|i| taken.contains(i));
    let mut found: BTreeMap<&K, (Vec<Uuid>, Vec<Uuid>)> = BTreeMap::new();
    for i in mine {
        if let Some(k) = &ours[i].1 {
            found.entry(k).or_default().0.push(ours[i].0);
        }
    }
    for i in other {
        if let Some(k) = &theirs[i].1 {
            found.entry(k).or_default().1.push(theirs[i].0);
        }
    }
    for (a, b) in found.values() {
        if let ([a], [b]) = (&a[..], &b[..]) {
            out.insert(*a, *b);
        }
    }
}

fn light(s: &Show, id: Uuid) -> Option<&Fixture> {
    s.fixtures.iter().find(|f| f.id == id)
}

/// Are these the same light type, whoever wrote the files?
fn same_type(a: &Plan, f: &Fixture, b: &Plan, g: &Fixture) -> bool {
    let id = |p: &Plan, f: &Fixture| p.lights.get(&f.id).and_then(|a| a.light.as_ref()?.type_id);
    let name = |p: &Plan, f: &Fixture| p.show.profiles.get(&f.profile).map(|t| (clean(&t.manufacturer).to_lowercase(), clean(&t.name).to_lowercase()));
    f.profile == g.profile || id(a, f).is_some() && id(a, f) == id(b, g) || name(a, f) == name(b, g)
}

fn mode(a: Option<&About>) -> Option<String> {
    a?.light.as_ref().map(|l| clean(&l.mode))
}

/// Reads the newer plan and lists what is different. Nothing changes yet.
pub fn compare(show: &Show, bytes: &[u8]) -> Result<Update, String> {
    let ours: BTreeSet<Uuid> = show.fixtures.iter().map(|f| f.id).chain(show.stage.iter().map(|o| o.id)).collect();
    // A plan of a show that never had real sizes may choose the scale, unless
    // it came from this very show.
    let scale = |ids: &BTreeSet<Uuid>, usual: f64| match show.metre {
        Some(m) => m,
        None if ids.iter().any(|i| ours.contains(i)) => METRE,
        None => usual,
    };
    let plan = mvr::plan("", bytes, &scale)?;
    let metre = plan.show.metre.unwrap_or(METRE);
    let empty = show.fixtures.is_empty() && !show.stage.iter().any(|o| write::solid(o.kind));
    let base = if empty {
        Plan { show: Show::default(), notes: vec![], lights: BTreeMap::new() }
    } else {
        let sized = Show { metre: Some(metre), ..show.clone() };
        mvr::plan("", &write::mvr(&sized)?.0, &|_, _| metre)?
    };

    let mut lights: BTreeMap<Uuid, Uuid> = show.fixtures.iter().filter(|f| plan.lights.contains_key(&f.id)).map(|f| (f.id, f.id)).collect();
    let name = |n: &str| Some(n.trim().to_lowercase());
    let named = |s: &Show| -> Vec<_> { s.fixtures.iter().map(|f| (f.id, name(&f.name))).collect() };
    pair(&named(show), &named(&plan.show), &mut lights);
    let addressed = |s: &Show, ok: &dyn Fn(&Fixture) -> bool| -> Vec<_> {
        s.fixtures.iter().map(|f| (f.id, ok(f).then(|| (f.universe, f.address, s.footprint(f))))).collect()
    };
    pair(&addressed(show, &|f| f.hue.is_none()), &addressed(&plan.show, &|f| plan.lights.get(&f.id).is_some_and(|a| a.addressed)), &mut lights);

    let mut things: BTreeMap<Uuid, Uuid> = show.stage.iter().filter(|o| plan.show.stage.iter().any(|p| p.id == o.id)).map(|o| (o.id, o.id)).collect();
    let called = |s: &Show| -> Vec<_> { s.stage.iter().map(|o| (o.id, write::solid(o.kind).then(|| (o.kind.name(), o.name.trim().to_lowercase())))).collect() };
    pair(&called(show), &called(&plan.show), &mut things);

    let mut u = Update { notes: vec![], changes: vec![], plan, base, lights, things };
    let mut changes = vec![];
    let mut add = |what: What, id: Uuid, text: String| changes.push(Change { what, id, text });
    let place = |f: &Fixture| if f.hue.is_some() { "Philips Hue".into() } else { format!("{}.{:03}", f.universe, f.address + 1) };
    for f in &show.fixtures {
        let Some((new, was)) = u.lights.get(&f.id).and_then(|i| light(&u.plan.show, *i)).zip(light(&u.base.show, f.id)) else {
            add(What::Gone, f.id, format!("{}, {}", f.name, place(f)));
            continue;
        };
        let about = &u.plan.lights[&new.id];
        if f.hue.is_none() && about.addressed && (new.universe, new.address) != (f.universe, f.address) {
            add(What::Address, f.id, format!("{}: {} to {}", f.name, place(f), place(new)));
        }
        if f.hue.is_none() && about.light.is_some() && !(same_type(&u.plan, new, &u.base, was) && mode(Some(about)) == mode(u.base.lights.get(&f.id))) {
            let label = |s: &Show, f: &Fixture| s.profiles.get(&f.profile).map_or("?".into(), |p| format!("{}, {}", p.name, p.mode_label(f.mode)));
            add(What::Type, f.id, format!("{}: {} to {}", f.name, label(show, f), label(&u.plan.show, new)));
        }
        if moved(was, new) {
            add(What::Place, f.id, f.name.clone());
        }
        if f.name.trim() != about.name && f.name != new.name {
            add(What::Name, f.id, format!("{} to {}", f.name, new.name));
        }
    }
    let known: BTreeSet<Uuid> = u.lights.values().copied().collect();
    for f in u.plan.show.fixtures.iter().filter(|f| !known.contains(&f.id)) {
        let p = u.plan.show.profiles.get(&f.profile).map_or("", |p| &p.name);
        add(What::New, f.id, if u.plan.lights[&f.id].addressed { format!("{}, {p}, {}", f.name, place(f)) } else { format!("{}, {p}", f.name) });
    }
    for o in show.stage.iter() {
        let Some(was) = u.base.show.stage.iter().find(|p| p.id == o.id) else { continue };
        match u.things.get(&o.id).and_then(|i| u.plan.show.stage.iter().find(|p| p.id == *i)) {
            Some(new) if differs(was, new) => add(What::Stage, o.id, o.name.clone()),
            Some(_) => {}
            None => add(What::GoneStage, o.id, o.name.clone()),
        }
    }
    let known: BTreeSet<Uuid> = u.things.values().copied().collect();
    for o in u.plan.show.stage.iter().filter(|o| !known.contains(&o.id)) {
        add(What::Stage, o.id, format!("{}, new", o.name));
    }
    changes.sort_by_key(|c| c.what);
    u.changes = changes;
    u.notes = std::mem::take(&mut u.plan.notes);
    Ok(u)
}

impl Update {
    pub fn count(&self, what: What) -> usize {
        self.changes.iter().filter(|c| c.what == what).count()
    }

    /// Lights that are in both.
    pub fn shared(&self) -> usize {
        self.lights.len()
    }

    /// The type of a light in the plan as the show has it already.
    fn ours(&self, show: &Show, new: &Fixture) -> Option<(Uuid, usize, u16, u16)> {
        let wanted = mode(self.plan.lights.get(&new.id))?;
        show.fixtures.iter().find_map(|f| {
            let was = light(&self.base.show, f.id)?;
            let p = show.profiles.get(&f.profile)?;
            let i = mode_names(p).iter().position(|m| *m == wanted)?;
            same_type(&self.plan, new, &self.base, was).then_some((f.profile, i, f.pixels, f.columns))
        })
    }

    /// Changes the show, and tells what came of it.
    pub fn apply(&self, show: &mut Show, take: &BTreeSet<What>) -> Result<Vec<String>, String> {
        let list = |what: What| self.changes.iter().filter(move |c| c.what == what && take.contains(&what)).map(|c| c.id);
        let mut told = vec![];
        let of = |id: Uuid| self.lights.get(&id).and_then(|i| light(&self.plan.show, *i));
        show.remove_lights(&list(What::Gone).collect::<Vec<_>>());
        for id in list(What::GoneStage).collect::<Vec<_>>() {
            let _ = show.remove_object(id);
        }

        let mut lost: BTreeSet<&'static str> = BTreeSet::new();
        for id in list(What::Type) {
            let Some(new) = of(id) else { continue };
            let (profile, mode, pixels) = match self.ours(show, new) {
                Some((p, m, n, _)) => (show.profiles[&p].clone(), m, n),
                None => (self.plan.show.profiles[&new.profile].clone(), new.mode, new.pixels),
            };
            lost.extend(show.change_type(&[id], profile, mode, pixels)?.lost);
        }
        for id in list(What::Address) {
            if let Some((new, f)) = of(id).zip(show.fixtures.iter_mut().find(|f| f.id == id)) {
                (f.universe, f.address) = (new.universe, new.address);
            }
        }
        for id in list(What::Place) {
            let Some((new, was)) = of(id).zip(light(&self.base.show, id)) else { continue };
            let Some(f) = show.fixtures.iter_mut().find(|f| f.id == id) else { continue };
            let Some((new, was)) = new.placement.as_ref().zip(was.placement.as_ref()) else { continue };
            // As far as it moved in the plan, so that what only we know stays.
            let Some(p) = &mut f.placement else {
                f.placement = Some(new.clone());
                continue;
            };
            let (dx, dy, by) = (new.x - was.x, new.y - was.y, turn(was.rotation_deg, new.rotation_deg));
            let (s, c) = by.to_radians().sin_cos();
            for q in &mut p.line {
                let (x, y) = (q.0 - was.x, q.1 - was.y);
                *q = (new.x + x * c - y * s, new.y + x * s + y * c);
            }
            (p.x, p.y) = (p.x + dx, p.y + dy);
            if by.abs() > 0.5 {
                p.rotation_deg = turn(0.0, p.rotation_deg + by);
            }
            if turn(was.home_deg, new.home_deg).abs() > 0.5 {
                p.home_deg = new.home_deg;
            }
            if high(was.height_m, new.height_m) {
                p.height_m = new.height_m;
            }
            if was.pan_inverted != new.pan_inverted {
                p.pan_inverted = new.pan_inverted;
            }
        }
        for id in list(What::Name) {
            if let Some((new, f)) = of(id).zip(show.fixtures.iter_mut().find(|f| f.id == id)) {
                f.name = new.name.clone();
            }
        }
        let renamed: Vec<Uuid> = list(What::Name).collect();
        let mut later = vec![];
        let mut fresh = vec![];
        for id in list(What::New) {
            let Some(new) = light(&self.plan.show, id) else { continue };
            let mut f = new.clone();
            match self.ours(show, new) {
                Some((p, m, n, c)) => (f.profile, f.mode, f.pixels, f.columns) = (p, m, n, c),
                None => {
                    show.profiles.entry(f.profile).or_insert_with(|| self.plan.show.profiles[&f.profile].clone());
                }
            }
            fresh.push(id);
            if self.plan.lights[&id].addressed { show.fixtures.push(f) } else { later.push(f) }
        }
        for mut f in later {
            (f.universe, f.address) = show.free_address(show.footprint(&f) as u32);
            show.fixtures.push(f);
        }
        // Every light has a name of its own; the ones that were here keep theirs.
        for id in renamed.iter().chain(&fresh) {
            let Some(at) = show.fixtures.iter().position(|f| f.id == *id) else { continue };
            let name = show.fixtures[at].name.clone();
            let mut free = name.clone();
            let mut n = 2;
            while show.fixtures.iter().any(|f| f.id != *id && f.name.eq_ignore_ascii_case(&free)) {
                free = format!("{name} {n}");
                n += 1;
            }
            show.fixtures[at].name = free;
        }

        for id in list(What::Stage) {
            let new = |i: Uuid| self.plan.show.stage.iter().find(|p| p.id == i);
            let Some((o, theirs)) = show.stage.iter_mut().find(|o| o.id == id).and_then(|o| Some((o, *self.things.get(&id)?))) else {
                show.stage.extend(new(id).cloned());
                continue;
            };
            let Some((new, was)) = new(theirs).zip(self.base.show.stage.iter().find(|p| p.id == id)) else { continue };
            (o.x, o.y) = (o.x + new.x - was.x, o.y + new.y - was.y);
            if apart(was.size.0, new.size.0) || apart(was.size.1, new.size.1) {
                // The plan counts from the longer side.
                let across = turn(was.rotation_deg, o.rotation_deg).rem_euclid(180.0);
                if (across - 90.0).abs() < 45.0 {
                    (o.size, o.rotation_deg) = ((new.size.1, new.size.0), turn(0.0, new.rotation_deg + 90.0));
                } else {
                    (o.size, o.rotation_deg) = (new.size, new.rotation_deg);
                }
            } else if turn(was.rotation_deg, new.rotation_deg).abs() > 0.5 {
                o.rotation_deg = turn(0.0, o.rotation_deg + turn(was.rotation_deg, new.rotation_deg));
            }
            if high(was.height_m, new.height_m) {
                o.height_m = new.height_m;
            }
            if was.name != new.name {
                o.name = new.name.clone();
            }
        }

        let used: BTreeSet<u16> = show.fixtures.iter().filter(|f| f.hue.is_none()).map(|f| f.universe).collect();
        for n in used {
            if !show.universes.iter().any(|u| u.number == n) {
                show.universes.push(Universe { number: n, label: String::new(), refresh_hz: 40.0, priority: 100 });
            }
        }
        show.universes.sort_by_key(|u| u.number);
        // Only places in real sizes make it a plan in real sizes.
        if take.contains(&What::Place) {
            show.metre = self.plan.show.metre;
        }
        if !lost.is_empty() {
            told.push(format!("Some cues use {}, which the new light types don't have.", lost.into_iter().collect::<Vec<_>>().join(", ")));
        }
        told.extend(show.patch_problems());
        Ok(told)
    }
}
