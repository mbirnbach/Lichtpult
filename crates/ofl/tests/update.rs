//! A show and newer versions of its stage plan.

use lichtpult_core::{patch::{generic, NewLights}, stage::Thing, *};
use lichtpult_ofl::{compare, mvr, stage, What};
use std::collections::BTreeSet;
use uuid::Uuid;

fn add(s: &mut Show, kind: &str, pixels: u16, universe: u16, address: u16) -> Uuid {
    let profile = generic().into_iter().find(|p| p.name == kind).unwrap();
    s.add_lights(NewLights { profile, mode: 0, name: String::new(), count: 1, pixels, universe, address }).unwrap()[0]
}

fn light(s: &mut Show, id: Uuid) -> &mut Fixture {
    s.fixtures.iter_mut().find(|f| f.id == id).unwrap()
}

/// Everything there is on a plan, some of it measured.
fn rig() -> (Show, [Uuid; 5]) {
    let mut s = Show { name: "Club".into(), ..Show::default() };
    let kinds: Vec<String> = generic().iter().map(|p| p.name.clone()).collect();
    let head = kinds.iter().find(|k| generic().iter().any(|p| p.name == **k && p.pan_range > 0.0)).unwrap();
    let strip = kinds.iter().find(|k| generic().iter().any(|p| p.name == **k && p.per_pixel)).unwrap();
    let ids = [add(&mut s, head, 1, 1, 0), add(&mut s, head, 1, 1, 100), add(&mut s, "LED PAR", 1, 1, 200), add(&mut s, strip, 20, 2, 0), add(&mut s, "Dimmer", 1, 2, 300)];
    let at = [(0.0, 0.0, Some(5.0), -90.0, false), (60.0, 0.0, None, 35.0, true), (-60.0, 20.0, Some(0.2), 0.0, false), (0.0, 90.0, Some(3.0), 0.0, false), (33.0, 140.0, None, 0.0, false)];
    for (id, (x, y, h, home, back)) in ids.iter().zip(at) {
        s.place_lights(&[(*id, x, y)]).unwrap();
        let p = light(&mut s, *id).placement.as_mut().unwrap();
        (p.height_m, p.home_deg, p.pan_inverted) = (h, home, back);
    }
    light(&mut s, ids[2]).placement.as_mut().unwrap().rotation_deg = 30.0;
    for (i, kind) in [Thing::Stage, Thing::Riser, Thing::Truss, Thing::Truss, Thing::Curtain, Thing::Screen, Thing::Person, Thing::Round, Thing::Text, Thing::Line, Thing::Desk].into_iter().enumerate() {
        let id = s.add_object(kind, "", Some((i as f64 * 40.0 - 200.0, 200.0 + i as f64 * 20.0))).unwrap();
        let o = s.stage.iter_mut().find(|o| o.id == id).unwrap();
        o.rotation_deg = i as f64 * 50.0 - 170.0;
        o.height_m = (i % 2 == 0).then_some(1.0 + i as f64 / 4.0);
        if i == 3 {
            (o.line, o.thick, o.size) = (vec![(-0.5, -0.5), (0.0, 0.5), (0.5, -0.5)], 7.0, (200.0, 100.0));
        }
    }
    (s, ids)
}

fn all() -> BTreeSet<What> {
    What::ALL.into_iter().collect()
}

fn told(u: &lichtpult_ofl::Update) -> Vec<String> {
    u.changes.iter().map(|c| format!("{:?} {}", c.what, c.text)).collect()
}

/// Its own file never changes a show.
fn quiet(s: &Show) {
    let u = compare(s, &mvr(s).unwrap().0).unwrap();
    assert_eq!(told(&u), Vec::<String>::new(), "{}", s.name);
    let mut after = s.clone();
    u.apply(&mut after, &all()).unwrap();
    after.metre = s.metre;
    assert_eq!(serde_json::to_value(&after).unwrap(), serde_json::to_value(s).unwrap());
}

#[test]
fn a_plan_comes_back() {
    let (s, ids) = rig();
    let (file, notes) = mvr(&s).unwrap();
    assert_eq!(notes, ["2 lights have no height yet, so they are on the floor in the file. You can enter heights under Patch.", "Words, lines and pictures on the plan are not in the file."]);
    if let Some(dir) = std::env::var_os("LICHTPULT_SHOTS") {
        std::fs::write(std::path::Path::new(&dir).join("written.mvr"), &file).unwrap();
    }
    let (b, notes) = stage("Club", &file).unwrap();
    assert_eq!(notes, Vec::<String>::new());
    for (f, g) in s.fixtures.iter().zip(&b.fixtures) {
        let (p, q) = (f.placement.as_ref().unwrap(), g.placement.as_ref().unwrap());
        assert_eq!((f.id, &f.name, f.universe, f.address, p.pan_inverted), (g.id, &g.name, g.universe, g.address, q.pan_inverted));
        assert!((p.x - q.x).abs() < 0.01 && (p.y - q.y).abs() < 0.01 && (p.home_deg - q.home_deg).abs() < 0.1 && (p.rotation_deg - q.rotation_deg).abs() < 0.1, "{p:?} {q:?}");
        assert_eq!(p.height_m.unwrap_or(0.0), q.height_m.unwrap());
    }
    assert_eq!(b.beam_count(&b.fixtures[3]), 20);
    let kinds = |s: &Show| -> BTreeSet<String> { s.stage.iter().filter(|o| !matches!(o.kind, Thing::Text | Thing::Line)).map(|o| format!("{} {:?}", o.id, o.kind)).collect() };
    assert_eq!(kinds(&s), kinds(&b));
    let desk = |s: &Show| s.stage.iter().find(|o| o.kind == Thing::Desk).map(|o| (o.x.round(), o.y.round(), o.size.0.round(), o.height_m)).unwrap();
    assert_eq!(desk(&s), desk(&b));
    quiet(&s);
    let _ = ids;
}

#[test]
fn a_newer_plan() {
    let (s, ids) = rig();
    // Someone else goes on planning with our file.
    let mut plan = s.clone();
    let from = |s: &mut Show, id: Uuid, dx: f64, dy: f64| {
        let p = light(s, id).placement.clone().unwrap();
        s.place_lights(&[(id, p.x + dx, p.y + dy)]).unwrap();
    };
    from(&mut plan, ids[0], 25.0, 0.0);
    light(&mut plan, ids[0]).placement.as_mut().unwrap().height_m = Some(6.5);
    from(&mut plan, ids[3], 0.0, -10.0);
    (light(&mut plan, ids[1]).universe, light(&mut plan, ids[1]).address) = (3, 9);
    light(&mut plan, ids[2]).mode = 1;
    light(&mut plan, ids[4]).name = "Work light".into();
    let new = add(&mut plan, "LED PAR", 1, 4, 0);
    let truss = plan.stage.iter().position(|o| o.kind == Thing::Truss).unwrap();
    plan.stage[truss].x += 50.0;
    plan.stage[truss].size.0 *= 2.0;
    let person = plan.stage.iter().find(|o| o.kind == Thing::Person).unwrap().id;
    plan.remove_object(person).unwrap();
    let extra = plan.add_object(Thing::Box, "Dry ice", Some((-200.0, -200.0))).unwrap();
    let file = mvr(&plan).unwrap().0;

    // Meanwhile we worked on the show.
    let mut show = s.clone();
    light(&mut show, ids[0]).pan_limits = (Some(-90.0), Some(90.0));
    show.defaults.insert(ids[1], FixtureLook::default());
    let u = compare(&show, &file).unwrap();
    let list = told(&u);
    let n = |w: What| u.count(w);
    assert_eq!([n(What::New), n(What::Address), n(What::Type), n(What::Place), n(What::Name), n(What::Stage), n(What::Gone), n(What::GoneStage)], [1, 1, 1, 2, 1, 2, 0, 1], "{list:#?}");
    assert_eq!(u.shared(), 5);
    assert!(list.iter().any(|t| t.starts_with("Address ") && t.ends_with(": 1.101 to 3.010")), "{list:#?}");

    // Only the addresses.
    let mut some = show.clone();
    u.apply(&mut some, &BTreeSet::from([What::Address])).unwrap();
    assert_eq!((light(&mut some, ids[1]).universe, light(&mut some, ids[1]).address), (3, 9));
    assert!(some.universes.iter().any(|u| u.number == 3));
    light(&mut some, ids[1]).universe = 1;
    light(&mut some, ids[1]).address = 100;
    some.universes = show.universes.clone();
    assert_eq!(serde_json::to_value(&some).unwrap(), serde_json::to_value(&show).unwrap());

    let line = light(&mut show, ids[3]).placement.clone().unwrap().line;
    let usual: BTreeSet<What> = What::ALL.into_iter().filter(|w| w.usual()).collect();
    u.apply(&mut show, &usual).unwrap();
    let f = light(&mut show, ids[0]).clone();
    let p = f.placement.unwrap();
    assert_eq!((p.x.round(), p.y.round(), p.height_m, f.pan_limits), (25.0, 0.0, Some(6.5), (Some(-90.0), Some(90.0))));
    assert_eq!(light(&mut show, ids[1]).placement.as_ref().unwrap().height_m, None, "still nobody measured it");
    assert!(show.defaults.contains_key(&ids[1]));
    // The type stays ours, in another mode.
    assert_eq!((light(&mut show, ids[2]).profile, light(&mut show, ids[2]).mode), (light(&mut plan, ids[2]).profile, 1));
    assert_eq!(light(&mut show, new).profile, light(&mut plan, new).profile);
    let after = light(&mut show, ids[3]).placement.clone().unwrap().line;
    assert_eq!(after.len(), line.len());
    assert!(line.iter().zip(&after).all(|(a, b)| (a.0 - b.0).abs() < 0.01 && (a.1 - 10.0 - b.1).abs() < 0.01), "{line:?} {after:?}");
    assert_eq!(light(&mut show, ids[4]).name, "Work light");
    let o = |s: &Show, id: Uuid| s.stage.iter().find(|o| o.id == id).map(|o| (o.kind, (o.x * 10.0).round(), (o.size.0 * 10.0).round(), o.rotation_deg.round()));
    assert_eq!(o(&show, plan.stage[truss].id), o(&plan, plan.stage[truss].id));
    assert_eq!(o(&show, extra).unwrap().0, Thing::Box);
    assert!(o(&show, person).is_some(), "people decide what goes");

    // Now they are the same, but for the person.
    let u = compare(&show, &file).unwrap();
    assert_eq!(told(&u), ["GoneStage Person"]);
    u.apply(&mut show, &all()).unwrap();
    assert!(o(&show, person).is_none());
    // Lights that are gone go only if asked for.
    let mut less = plan.clone();
    less.remove_lights(&[ids[1]]);
    let u = compare(&show, &mvr(&less).unwrap().0).unwrap();
    assert_eq!((u.count(What::Gone), What::Gone.usual()), (1, false));
    u.apply(&mut show, &all()).unwrap();
    assert!(!show.fixtures.iter().any(|f| f.id == ids[1]) && !show.defaults.contains_key(&ids[1]));
}

#[test]
fn a_show_that_knows_nothing_of_the_plan() {
    // The same rig in both, but nothing connects them except names and addresses.
    let (s, ids) = rig();
    let mut plan = s.clone();
    for f in &mut plan.fixtures {
        f.id = Uuid::new_v4();
    }
    plan.stage.iter_mut().for_each(|o| o.id = Uuid::new_v4());
    plan.fixtures[0].name = "Other".into();
    plan.fixtures[1].address = 120;
    let u = compare(&s, &mvr(&plan).unwrap().0).unwrap();
    assert_eq!((u.shared(), u.count(What::New), u.count(What::Gone), u.count(What::Name), u.count(What::Address)), (5, 0, 0, 1, 1), "{:#?}", told(&u));
    // Not a show at all yet: everything is new.
    let empty = Show::default();
    let u = compare(&empty, &mvr(&s).unwrap().0).unwrap();
    let mut made = empty.clone();
    u.apply(&mut made, &all()).unwrap();
    assert_eq!((made.fixtures.len(), made.fixtures[0].id), (5, ids[0]));
    assert!(mvr(&Show::default()).is_err() && compare(&s, b"PK").is_err());
}

#[test]
fn plans_of_other_programs_are_quiet_too() {
    let file = include_bytes!("files/stage.mvr");
    let (s, _) = stage("Tour", file).unwrap();
    let u = compare(&s, file).unwrap();
    assert_eq!(told(&u), Vec::<String>::new());
    quiet(&s);
}

#[test]
fn real_projects() {
    let Ok(dir) = std::env::var("LIGHTKEY_SHOWS") else { return };
    for f in std::fs::read_dir(dir).unwrap().flatten().filter(|f| f.path().extension().is_some_and(|e| e == "json")) {
        let s: Show = serde_json::from_slice(&std::fs::read(f.path()).unwrap()).unwrap();
        let (file, notes) = mvr(&s).unwrap();
        println!("{}: {} lights, {} bytes, {notes:?}", s.name, s.fixtures.len(), file.len());
        quiet(&s);
    }
}
