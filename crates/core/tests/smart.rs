//! Hue lights in a show.

use lichtwerk_core::{patch::{generic, NewLights}, smart::*, *};

fn new(n: u8, kind: Kind) -> NewHue {
    NewHue { hue: Hue { bridge: "b".into(), light: format!("l{n}") }, name: format!("Lamp {n}"), kind }
}

fn show() -> (Show, Vec<uuid::Uuid>) {
    let mut s = Show::default();
    s.add_lights(NewLights { profile: generic()[1].clone(), mode: 0, name: String::new(), count: 2, pixels: 1, universe: 1, address: 0 }).unwrap();
    let white = Kind::White { low: 2000.0, high: 6000.0 };
    let ids = s.add_hue(&[new(1, Kind::Color), new(2, white), new(3, Kind::Color), new(4, Kind::Plug)]).unwrap();
    (s, ids)
}

#[test]
fn beside_lights_with_addresses() {
    let (mut s, ids) = show();
    assert_eq!(ids.len(), 4);
    assert_eq!(s.universes.len(), 1, "no DMX universe for them");
    assert_eq!(s.free_address(1), (1, 6), "and no channels");
    assert!(s.patch_problems().is_empty());
    assert_eq!(s.add_hue(&[new(1, Kind::Color)]), Ok(vec![]), "only once");
    let f = s.hue_light(&new(1, Kind::Color).hue).unwrap().clone();
    assert_eq!(f.name, "Lamp 1");
    let on = |k: Kind| Kind::of(&k.profile());
    for k in [Kind::Color, Kind::Dimmer, Kind::Plug, Kind::White { low: 2000.0, high: 6535.9 }] {
        assert_eq!(on(k), Some(k));
        assert!(k.profile().lights_up(0));
    }
    assert!(generic().iter().all(|p| Kind::of(p).is_none()));
    // It goes through a file.
    let back: Show = serde_json::from_slice(&serde_json::to_vec(&s).unwrap()).unwrap();
    assert_eq!(back.fixtures, s.fixtures);
    let err = s.set_light(Fixture { universe: 1, address: 100, ..f }).unwrap_err();
    assert!(err.contains("Hue light"), "{err}");
    assert!(s.patch_sheet().windows(11).any(|w| w == b"Philips Hue"));
}

#[test]
fn values() {
    let (s, _) = show();
    let at = |s: &Show, n| { let f = s.hue_light(&new(n, Kind::Color).hue).unwrap(); (f.id, f.universe, f.address as usize) };
    let ((color, u, c), (white, _, w)) = (at(&s, 1), at(&s, 2));
    let mut e = Engine::new(std::sync::Arc::new(s));
    let look = |p: &[(Prop, Value)]| FixtureLook { all: p.iter().cloned().collect(), ..Default::default() };
    e.overrides.insert(color, look(&[(Prop::Dimmer, Value::Num(0.5)), (Prop::Color, Value::Rgb([1.0, 0.0, 0.5]))]));
    e.overrides.insert(white, look(&[(Prop::Dimmer, Value::Num(1.0)), (Prop::ColorTemperature, Value::Num(4000.0))]));
    let frame = e.tick(0.0);
    assert!(inside(u));
    assert_eq!(frame[&u][c..c + 5], [127, 255, 255, 0, 127]);
    assert_eq!(frame[&u][w..w + 3], [255, 255, 127], "in the middle of what it can do");
}

#[test]
fn another_lamp_and_another_type() {
    let (mut s, ids) = show();
    let id = ids[0];
    let was = s.fixtures.iter().find(|f| f.id == id).unwrap().hue.clone().unwrap();
    let taken = NewHue { hue: Hue { light: if was.light == "l1" { "l3".into() } else { "l1".into() }, ..was }, ..new(1, Kind::Color) };
    assert!(s.set_hue(id, &taken).unwrap_err().contains("already"));
    s.set_hue(id, &new(9, Kind::Dimmer)).unwrap();
    let f = s.hue_light(&new(9, Kind::Dimmer).hue).unwrap();
    assert_eq!((f.id, f.name.as_str(), inside(f.universe), s.universes.len()), (id, "Lamp 1", true, 1));
    // Something with an address hangs there now, and the other way round.
    s.change_type(&[id], generic()[1].clone(), 0, 1).unwrap();
    let f = s.fixtures.iter().find(|f| f.id == id).unwrap();
    assert_eq!((f.universe, f.address, &f.hue), (1, 6, &None));
    s.set_hue(id, &new(9, Kind::Color)).unwrap();
    assert!(inside(s.fixtures.iter().find(|f| f.id == id).unwrap().universe));
    assert_eq!(s.free_address(1), (1, 6));
}
