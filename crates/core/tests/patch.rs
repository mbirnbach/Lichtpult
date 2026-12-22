//! Patching by hand, from an empty show to DMX.

use lichtwerk_core::{patch::*, *};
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
    let own = |parts: &[Part]| Profile::from_parts("My lamp", parts, false, 540.0, 200.0);
    assert!(own(&[]).is_err());
    assert!(own(&[part("red"), part("red")]).is_err());
    assert!(own(&[part("pan_fine")]).is_err());
    assert!(own(&[part("laser")]).is_err());
    let fixed = Part { kind: "fixed".into(), value: 200 };
    let p = own(&[fixed.clone(), part("tilt"), fixed, part("dimmer")]).unwrap();
    assert_eq!((p.pan_range, p.tilt_range), (0.0, 200.0));
    let mut s = Show::default();
    s.add_lights(NewLights { profile: p, mode: 0, name: "X".into(), count: 1, pixels: 1, universe: 1, address: 4 }).unwrap();
    let d = Engine::new(Arc::new(s)).tick(0.0)[&1];
    assert_eq!((d[4], d[6], d[7]), (200, 200, 0));
    // Every kind in the list works.
    let all: Vec<Part> = PARTS.iter().map(|(k, _)| part(k)).collect();
    assert_eq!(own(&all).unwrap().modes[0].channels.len(), PARTS.len());
}
