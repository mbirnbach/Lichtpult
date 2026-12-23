//! Groups, spreading and copying between lights.

use lichtpult_core::{patch::{generic, NewLights}, several::{Along, Order}, *};
use uuid::Uuid;

fn light(what: impl Fn(&Function) -> bool) -> Profile {
    generic().into_iter().find(|p| p.modes[0].channels.iter().any(|c| what(&c.function))).unwrap()
}

/// Four lights: A1 and A2 above each other on the left, A3 in the middle, A10 far right.
fn show() -> (Show, Vec<Uuid>) {
    let mut s = Show::default();
    let rgb = light(|f| *f == Function::Color("Red".into()));
    let ids = s.add_lights(NewLights { profile: rgb, mode: 0, name: "A".into(), count: 4, pixels: 1, universe: 1, address: 0 }).unwrap();
    for (f, (name, x, y)) in s.fixtures.iter_mut().zip([("A1", 0.0, 0.0), ("A2", 0.2, 50.0), ("A3", 40.0, 50.0), ("A10", 200.0, 0.0)]) {
        f.name = name.into();
        let p = f.placement.as_mut().unwrap();
        (p.x, p.y) = (x, y);
    }
    (s, ids)
}

#[test]
fn places_along_the_lights() {
    let (s, ids) = show();
    let at = |how: Along| ids.iter().map(|id| s.along(&ids, how).iter().find(|a| a.0 == *id).unwrap().2).collect::<Vec<_>>();
    let how = Along::default();
    // The two on the left are one step, though not quite in line.
    assert_eq!(at(how), [0.0, 0.0, 0.5, 1.0]);
    assert_eq!(at(Along { reverse: true, ..how }), [1.0, 1.0, 0.5, 0.0]);
    assert_eq!(at(Along { mirror: true, ..how }), [0.0, 0.0, 1.0, 0.0]);
    assert!((at(Along { by_distance: true, ..how })[2] - 0.2).abs() < 0.01);
    assert_eq!(at(Along { order: Order::TopToBottom, ..how }), [1.0, 0.0, 0.0, 1.0]);
    assert_eq!(at(Along { order: Order::Name, ..how })[3], 1.0, "A10 comes after A3");
    assert_eq!(s.along(&ids[..1], how)[0].2, 0.0);
    assert!(s.along(&[], how).is_empty());
}

#[test]
fn groups_keep_their_promise() {
    let (mut s, ids) = show();
    assert!(s.group_lights(&ids[..1], "").is_err());
    s.group_lights(&ids[..3], "").unwrap();
    assert_eq!(s.groups[0].name, "A", "named after its lights");
    // A light has one group. One light alone is none.
    s.group_lights(&ids[1..], "Rest").unwrap();
    assert_eq!(s.groups.iter().map(|g| (g.name.as_str(), g.lights.len())).collect::<Vec<_>>(), [("Rest", 3)]);
    assert!(s.group_lights(&ids[..1], "rest").is_err());
    s.remove_lights(&ids[1..2]);
    assert_eq!(s.groups[0].lights, ids[2..]);
    s.ungroup(&ids[2..3]);
    assert!(s.groups.is_empty());
}

#[test]
fn values_fit_other_lights() {
    let (mut s, _) = show();
    let dimmer = light(|f| *f == Function::Dimmer);
    assert!(!dimmer.modes[0].channels.iter().any(|c| matches!(c.function, Function::Color(_))));
    let one = s.add_lights(NewLights { profile: dimmer, mode: 0, name: "D".into(), count: 1, pixels: 1, universe: 1, address: 100 }).unwrap()[0];
    let to = |s: &Show, id| s.fixtures.iter().find(|f| f.id == id).unwrap().clone();
    let look = FixtureLook {
        all: [(Prop::Dimmer, Value::Num(0.5)), (Prop::Color, Value::Rgb([1.0, 0.0, 0.0])), (Prop::Pan, Value::Num(90.0)), (Prop::Amber, Value::Num(0.0))].into(),
        ..Default::default()
    };
    assert_eq!(s.fit(&look, 1, &to(&s, one)).all, [(Prop::Dimmer, Value::Num(0.5))].into());

    // A strip twice as long shows the same picture; a lamp its beginning.
    let strip = generic().into_iter().find(|p| p.per_pixel).unwrap();
    let long = s.add_lights(NewLights { profile: strip, mode: 0, name: "S".into(), count: 1, pixels: 8, universe: 1, address: 200 }).unwrap()[0];
    let c = |r| (Prop::Color, Value::Rgb([r, 0.0, 0.0]));
    let look = FixtureLook { all: Props::new(), beams: (0..4).map(|b| (b, [c(b as f64 / 4.0)].into())).collect() };
    let fit = s.fit(&look, 4, &to(&s, long));
    assert_eq!((0..8).map(|b| fit.beams[&b][&Prop::Color].clone()).collect::<Vec<_>>(), [0, 0, 1, 1, 2, 2, 3, 3].map(|b| c(b as f64 / 4.0).1));
    let red = to(&s, s.fixtures[0].id);
    assert_eq!(s.fit(&look, 4, &red).all, [c(0.0)].into());
}
