//! Patching by hand, from an empty show to DMX.

use lichtpult_core::{own::{Own, Part, PARTS}, patch::*, *};
use std::sync::Arc;
use uuid::Uuid;

fn lights(s: &mut Show, what: &str, mode: usize, name: &str, count: u16, at: Option<(u16, u16)>) -> Result<Vec<Uuid>, String> {
    let profile = generic().into_iter().find(|p| p.name == what).unwrap();
    let each = profile.modes[mode].footprint as u32;
    let (universe, address) = at.unwrap_or_else(|| s.free_address(each * count as u32));
    s.add_lights(NewLights { profile, mode, name: name.into(), count, pixels: 1, universe, address })
}

fn light(s: &Show, id: Uuid) -> Fixture {
    s.fixtures.iter().find(|f| f.id == id).unwrap().clone()
}

#[test]
fn from_nothing_to_dmx() {
    let mut s = Show::default();
    let par = lights(&mut s, "LED PAR", 7, "", 2, None).unwrap();
    let head = lights(&mut s, "Moving head", 1, "", 1, None).unwrap();
    assert_eq!(s.fixtures.iter().map(|f| (f.name.as_str(), f.address)).collect::<Vec<_>>(), [("LP1", 0), ("LP2", 6), ("MH1", 12)]);
    assert!(s.patch_problems().is_empty());
    let mut e = Engine::new(Arc::new(s));
    let dark = e.tick(0.0)[&1];
    assert_eq!(dark[..6], [0, 255, 255, 255, 255, 4], "colours wait behind a closed dimmer, strobe is off");
    let set = |p: Prop, v| [(p, v)].into_iter().collect::<Props>();
    e.overrides.insert(par[1], FixtureLook { all: [set(Prop::Dimmer, Value::Num(1.0)), set(Prop::Color, Value::Rgb([1.0, 0.5, 0.0]))].concat_props(), ..Default::default() });
    e.overrides.insert(head[0], FixtureLook { all: set(Prop::Tilt, Value::Num(135.0)), ..Default::default() });
    let d = e.tick(1.0)[&1];
    assert_eq!(d[6..12], [255, 255, 127, 0, 0, 4]);
    assert_eq!(d[12..16], [127, 255, 255, 255], "pan in the middle, tilt at its end");
}

trait Concat { fn concat_props(self) -> Props; }
impl<const N: usize> Concat for [Props; N] {
    fn concat_props(self) -> Props { self.into_iter().flatten().collect() }
}

#[test]
fn addresses_never_overlap() {
    let mut s = Show::default();
    lights(&mut s, "Dimmer", 0, "D1", 4, Some((1, 10))).unwrap();
    let e = lights(&mut s, "LED PAR", 0, "P1", 1, Some((1, 8))).unwrap_err();
    assert!(e.contains("D1") && e.contains("11"), "{e}");
    assert_eq!(s.fixtures.len(), 4);
    assert!(lights(&mut s, "LED PAR", 0, "P1", 1, Some((1, 510))).unwrap_err().contains("512"));
    assert!(lights(&mut s, "LED PAR", 0, "P1", 1, Some((0, 0))).is_err());
    // It fits before, between or after, never across.
    assert_eq!((s.free_address(10), s.free_address(11)), ((1, 0), (1, 14)));
    assert_eq!(s.free_address(499), (2, 0));
    lights(&mut s, "LED PAR", 0, "P1", 170, Some((2, 0))).unwrap();
    assert_eq!(s.universes.iter().map(|u| u.number).collect::<Vec<_>>(), [1, 2]);
    assert!(s.patch_problems().is_empty());
}

#[test]
fn change_a_light() {
    let mut s = Show::default();
    let d = lights(&mut s, "Dimmer", 0, "D09", 3, None).unwrap();
    assert_eq!(s.fixtures[1].name, "D10");
    let mut f = light(&s, d[1]);
    f.name = "d09".into();
    assert!(s.set_light(f.clone()).is_err());
    // The same address as its twin is a choice, a partial overlap is a mistake.
    f.name = "Left".into();
    f.address = 0;
    s.set_light(f.clone()).unwrap();
    assert!(s.patch_problems().is_empty());
    let p = lights(&mut s, "LED PAR", 0, "P1", 1, Some((1, 20))).unwrap();
    let mut par = light(&s, p[0]);
    par.address = 1;
    assert!(s.set_light(par.clone()).unwrap_err().contains("D11"));
    par.universe = 3;
    s.set_light(par.clone()).unwrap();
    assert!(s.universes.iter().any(|u| u.number == 3));
    par.mode = 99;
    assert!(s.set_light(par).is_err());
}

#[test]
fn places_and_strips() {
    let mut s = Show::default();
    let profile = generic().into_iter().find(|p| p.per_pixel).unwrap();
    let id = s.add_lights(NewLights { profile, mode: 0, name: String::new(), count: 1, pixels: 40, universe: 1, address: 0 }).unwrap()[0];
    assert_eq!(s.footprint(&s.fixtures[0]), 120);
    s.place_lights(&[(id, 100.0, 50.0)]).unwrap();
    let f = light(&s, id);
    let (a, b) = (s.beam_position(&f, 0).unwrap(), s.beam_position(&f, 39).unwrap());
    assert!(a.0 < 75.0 && b.0 > 125.0 && a.1 == 50.0);
    let mut f = f;
    f.placement.as_mut().unwrap().turn(90.0);
    let (a, b) = (s.beam_position(&f, 0).unwrap(), s.beam_position(&f, 39).unwrap());
    assert!((a.0 - 100.0).abs() < 1e-6 && (b.0 - 100.0).abs() < 1e-6 && a.1 < b.1);
    // New lights stand clear of the others.
    lights(&mut s, "Dimmer", 0, "", 14, None).unwrap();
    let at: Vec<_> = s.fixtures.iter().map(|f| f.placement.as_ref().map(|p| (p.x, p.y)).unwrap()).collect();
    for (i, a) in at.iter().enumerate() {
        assert!(at[i + 1..].iter().all(|b| (a.0 - b.0).hypot(a.1 - b.1) > 20.0));
    }
}

#[test]
fn removing_leaves_no_traces() {
    let mut s = Show::default();
    let d = lights(&mut s, "Dimmer", 0, "", 2, None).unwrap();
    let look = |id| (id, FixtureLook { all: [(Prop::Dimmer, Value::Num(1.0))].into(), ..Default::default() });
    let p = Uuid::new_v4();
    s.presets.insert(p, Preset { name: "Both".into(), body: PresetBody::Look { look: d.iter().copied().map(look).collect(), effects: vec![] } });
    s.remove_lights(&d[..1]);
    let PresetBody::Look { look, .. } = &s.presets[&p].body else { panic!() };
    assert_eq!((s.fixtures.len(), look.keys().collect::<Vec<_>>()), (1, vec![&d[1]]));
}

#[test]
fn describe_a_light() {
    let part = |k: &str| Part::new(k);
    let own = |parts: &[Part]| Own { name: "My lamp".into(), parts: parts.to_vec(), tilt: 200.0, ..Own::default() }.build();
    assert!(own(&[]).is_err());
    assert!(own(&[part("red"), part("red")]).is_err());
    assert!(own(&[part("pan_fine")]).is_err());
    assert!(own(&[part("laser")]).is_err());
    let fixed = Part { value: 200, ..part("fixed") };
    let p = own(&[fixed.clone(), part("tilt"), fixed, part("dimmer")]).unwrap();
    assert_eq!((p.pan_range, p.tilt_range), (0.0, 200.0));
    let mut s = Show::default();
    s.add_lights(NewLights { profile: p, mode: 0, name: "X".into(), count: 1, pixels: 1, universe: 1, address: 4 }).unwrap();
    let d = Engine::new(Arc::new(s)).tick(0.0)[&1];
    assert_eq!((d[4], d[6], d[7]), (200, 200, 0));
    // Every kind in the list works.
    let all: Vec<Part> = PARTS.iter().map(|(k, _)| Part { name: if *k == "own" { "Show".into() } else { String::new() }, ..part(k) }).collect();
    let p = own(&all).unwrap();
    assert_eq!(p.modes[0].footprint as usize, PARTS.len());
    // What was described can be read back.
    assert_eq!(Own::read(&p, 0).unwrap().parts, all);
}

fn kind(name: &str) -> Profile {
    generic().into_iter().find(|p| p.name == name).unwrap()
}

/// A head with a colour wheel, a gobo wheel and less travel.
fn wheel_head() -> Profile {
    let mut p = Own { name: "Wheel head".into(), parts: ["dimmer", "pan", "tilt", "fixed", "fixed"].map(Part::new).to_vec(), pan: 360.0, tilt: 180.0, ..Own::default() }.build().unwrap();
    let slot = |from, to, s: &str| DmxRange { from, to, state: Some(s.into()), physical: None };
    let m = &mut p.modes[0];
    m.channels.retain(|c| c.offset < 3);
    m.channels.push(Channel { offset: 3, function: Function::ColorWheel(0), beams: vec![], ranges: vec![slot(0, 9, "#ffffff"), slot(10, 19, "#ff0000"), slot(20, 29, "#0000ff")], when: None });
    m.channels.push(Channel { offset: 4, function: Function::Gobo(0), beams: vec![], ranges: vec![slot(0, 9, "open"), slot(10, 19, "star")], when: None });
    p
}

fn preset(s: &mut Show, id: Uuid, all: &[(Prop, Value)], effects: Vec<Effect>) -> Uuid {
    let p = Uuid::new_v4();
    let look = [(id, FixtureLook { all: all.iter().cloned().collect(), ..Default::default() })].into();
    s.presets.insert(p, Preset { name: "P".into(), body: PresetBody::Look { look, effects } });
    p
}

fn body(s: &Show, p: Uuid) -> (&Look, &Vec<Effect>) {
    let PresetBody::Look { look, effects } = &s.presets[&p].body else { panic!() };
    (look, effects)
}

#[test]
fn a_stand_in_becomes_the_real_light() {
    let mut s = Show::default();
    let d = lights(&mut s, "Dimmer", 0, "", 4, None).unwrap();
    let last = lights(&mut s, "LED PAR", 0, "", 1, None).unwrap()[0];
    let p = preset(&mut s, d[0], &[(Prop::Dimmer, Value::Num(0.5))], vec![]);
    let place = |s: &Show, id| { let p = light(s, id).placement.unwrap(); (p.x, p.y) };
    let was = d.iter().map(|i| place(&s, *i)).collect::<Vec<_>>();
    // Two lights at one address go on doing the same.
    let mut twin = light(&s, d[1]);
    twin.address = 0;
    s.set_light(twin).unwrap();

    let head = kind("Moving head");
    let n = head.modes[0].footprint;
    let r = s.change_type(&d, head.clone(), 0, 1).unwrap();
    assert!(s.patch_problems().is_empty(), "{:?}", s.patch_problems());
    let at = |s: &Show, id| (light(s, id).universe, light(s, id).address);
    assert_eq!((at(&s, d[0]), at(&s, d[1])), (at(&s, d[1]), at(&s, d[0])));
    assert!(n > 4 && r.moved.len() == 4 && r.lost.is_empty(), "the PAR behind them leaves no room: {r:?}");
    assert_eq!(at(&s, last), (1, 4));
    assert_eq!(d.iter().map(|i| place(&s, *i)).collect::<Vec<_>>(), was);
    assert_eq!(light(&s, d[0]).placement.unwrap().home_deg, -90.0);
    assert_eq!(body(&s, p).0[&d[0]].all[&Prop::Dimmer], Value::Num(0.5));

    // Back to something smaller: everyone stays where they are.
    let now = d.iter().map(|i| at(&s, *i)).collect::<Vec<_>>();
    assert!(s.change_type(&d, kind("Dimmer"), 0, 1).unwrap().moved.is_empty());
    assert_eq!(d.iter().map(|i| at(&s, *i)).collect::<Vec<_>>(), now);
    assert!(s.change_type(&d, head, 99, 1).is_err());
    assert!(s.change_type(&[Uuid::new_v4()], kind("Dimmer"), 0, 1).is_err());
}

#[test]
fn colours_change_between_mixing_and_wheels() {
    let mut s = Show::default();
    let id = lights(&mut s, "Moving head", 1, "", 1, None).unwrap()[0];
    let mix = light(&s, id);
    let (mode, was) = (mix.mode, s.profiles[&mix.profile].clone());
    let red = Value::Rgb([0.9, 0.1, 0.0]);
    let p = preset(&mut s, id, &[(Prop::Dimmer, Value::Num(1.0)), (Prop::Color, red), (Prop::Pan, Value::Num(200.0)), (Prop::Zoom, Value::Num(20.0))], vec![]);
    let r = s.change_type(&[id], wheel_head(), 0, 1).unwrap();
    assert_eq!(r.lost, ["some positions", "zoom"], "200 of 180 degrees");
    let look = &body(&s, p).0[&id].all;
    assert_eq!((look.get(&Prop::ColorWheel(0)), look.get(&Prop::Color)), (Some(&Value::State("#e61a00".into())), None));
    let mut e = Engine::new(Arc::new(s.clone()));
    e.overrides.insert(id, body(&s, p).0[&id].clone());
    let f = light(&s, id);
    assert_eq!(e.tick(0.0)[&1][f.address as usize + 3], 14, "the closest is the red slot");

    let p = preset(&mut s, id, &[(Prop::ColorWheel(0), Value::State("#0000ff".into())), (Prop::Gobo(0), Value::State("star".into()))], vec![]);
    assert!(s.change_type(&[id], was, mode, 1).unwrap().lost.contains(&"gobos"));
    let look = &body(&s, p).0[&id].all;
    assert_eq!((&look[&Prop::Color], &look[&Prop::Gobo(0)]), (&Value::Rgb([0.0, 0.0, 1.0]), &Value::State("star".into())), "kept for changing back");
}

#[test]
fn leds_keep_their_part_of_the_light() {
    let mut s = Show::default();
    let strip = kind("LED strip");
    let id = s.add_lights(NewLights { profile: strip.clone(), mode: 0, name: String::new(), count: 1, pixels: 10, universe: 1, address: 0 }).unwrap()[0];
    let run = s.ready_effect("running", &[id].into()).unwrap();
    assert_eq!(run.fixtures.len(), 10);
    // As imports have it, without a rule to make it again.
    let loose = Effect { order: None, ..run.clone() };
    let p = preset(&mut s, id, &[], vec![run, loose]);
    let PresetBody::Look { look, .. } = &mut s.presets.get_mut(&p).unwrap().body else { panic!() };
    look.get_mut(&id).unwrap().beams = (0..10).map(|b| (b, [(Prop::Dimmer, Value::Num(b as f64))].into())).collect();
    let mut f = light(&s, id);
    f.placement.as_mut().unwrap().turn(90.0);
    let line = f.placement.as_ref().unwrap().line.clone();
    s.set_light(f).unwrap();

    s.change_type(&[id], strip.clone(), 0, 20).unwrap();
    let (look, fx) = body(&s, p);
    let level = |l: &Look, b: u16| l[&id].beams[&b][&Prop::Dimmer].num().unwrap();
    assert_eq!((look[&id].beams.len(), level(look, 0), level(look, 1), level(look, 19)), (20, 0.0, 0.0, 9.0));
    assert_eq!((fx[0].fixtures.len(), fx[1].fixtures.len()), (20, 20));
    assert_eq!((fx[1].fixtures[0].index, fx[1].fixtures[19].index), (0.0, 9.0));
    assert_eq!(light(&s, id).placement.unwrap().line.len(), line.len());

    s.change_type(&[id], kind("LED PAR"), 0, 1).unwrap();
    let (look, fx) = body(&s, p);
    assert!(look[&id].beams.is_empty() && look[&id].all[&Prop::Dimmer] == Value::Num(5.0));
    assert!(fx.iter().all(|e| e.fixtures.len() == 1 && e.fixtures[0].beams.is_empty()), "{fx:?}");
    assert!(light(&s, id).placement.unwrap().line.is_empty());
    Engine::new(Arc::new(s)).tick(1.0);
}
