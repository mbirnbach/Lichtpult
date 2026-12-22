//! Programs of a light's own, commands and lamps.

use lichtwerk_core::{extra::*, own::*, patch::*, *};
use std::sync::Arc;
use uuid::Uuid;

/// Dimmer, program with a speed inside, plain speed, control channel.
fn spot() -> Profile {
    let named = |kind: &str, name: &str, slots: Vec<Slot>| Part { name: name.into(), slots, ..Part::new(kind) };
    let secs = |s: Slot, n: f64| Slot { span: Some((n, n)), ..s };
    Own {
        name: "Spot".into(),
        parts: vec![
            Part::new("dimmer"),
            named("own", "Program", vec![Slot::new(10, 19, "Rainbow"), Slot { span: Some((0.0, 1.0)), ..Slot::new(100, 200, "Chase") }]),
            Part { value: 128, ..named("own", "Speed", vec![Slot { falls: true, ..Slot::new(0, 255, "") }]) },
            named("command", "", vec![secs(Slot::new(200, 209, LAMP_ON), 2.0), secs(Slot::new(210, 219, LAMP_OFF), 5.0), secs(Slot::new(250, 255, "Reset"), 3.0)]),
        ],
        ..Own::default()
    }.build().unwrap()
}

fn with(p: Profile, count: u16) -> (Show, Vec<Uuid>) {
    let mut s = Show::default();
    let ids = s.add_lights(NewLights { profile: p, mode: 0, name: "L1".into(), count, pixels: 1, universe: 1, address: 0 }).unwrap();
    (s, ids)
}

fn state(s: &str) -> Value {
    Value::State(s.into())
}

#[test]
fn programs_are_values_like_others() {
    let (s, ids) = with(spot(), 1);
    let mut e = Engine::new(Arc::new(s));
    let mut now = 0.0;
    let mut dmx = |e: &mut Engine, values: &[(Prop, Value)]| {
        e.overrides = [(ids[0], FixtureLook { all: values.iter().cloned().collect(), ..Default::default() })].into();
        now += 1.0;
        e.tick(now)[&1][..4].to_vec()
    };
    assert_eq!(dmx(&mut e, &[]), [0, 0, 128, 0], "at rest");
    assert_eq!(dmx(&mut e, &[(choice("Program"), state("Rainbow"))])[1], 14);
    assert_eq!(dmx(&mut e, &[(choice("Program"), state("Chase")), (amount("Program"), Value::Num(1.0))])[1], 200);
    assert_eq!(dmx(&mut e, &[(choice("Program"), state("Chase")), (amount("Program"), Value::Num(0.0))])[1], 100);
    assert_eq!(dmx(&mut e, &[(choice("Program"), state(OFF))])[1], 0);
    assert_eq!(dmx(&mut e, &[(choice("Program"), state("Unknown"))])[1], 0);
    assert_eq!(dmx(&mut e, &[(choice("Speed"), Value::Num(1.0))])[2], 0, "fast is at 0 on this light");
    // Commands never come from a look.
    assert_eq!(dmx(&mut e, &[(command(), state("Reset"))])[3], 0);
    let s = e.show();
    let own = s.own_settings(&s.fixtures[0]);
    assert_eq!(own[0].choices, [("Rainbow".to_string(), false), ("Chase".to_string(), true)]);
    assert!(own[1].choices.is_empty() && (own[1].rest - 0.5).abs() < 0.01);
}

#[test]
fn without_a_dimmer_a_blackout_ends_programs() {
    let o = Own { name: "Par".into(), parts: vec![Part { name: "Show".into(), slots: vec![Slot::new(100, 109, "Party")], ..Part::new("own") }], ..Own::default() };
    let (s, ids) = with(o.build().unwrap(), 1);
    let mut e = Engine::new(Arc::new(s));
    e.overrides.insert(ids[0], FixtureLook { all: [(choice("Show"), state("Party"))].into(), ..Default::default() });
    assert_eq!(e.tick(0.0)[&1][0], 104);
    e.blackout = true;
    assert_eq!(e.tick(1.0)[&1][0], 0);
}

#[test]
fn commands_last_as_long_as_the_light_needs() {
    let (s, ids) = with(spot(), 2);
    let mut e = Engine::new(Arc::new(s));
    e.blackout = true;
    assert_eq!(e.tell(&ids[..1], "Reset", 10.0), (1, 3.0));
    let at = |e: &mut Engine, t: f64| { let d = e.tick(t)[&1]; (d[3], d[7]) };
    assert_eq!(at(&mut e, 10.1), (252, 0), "a blackout does not keep it away");
    assert_eq!(e.telling(ids[0]), Some("Reset"));
    assert_eq!(at(&mut e, 12.9), (252, 0));
    assert_eq!(at(&mut e, 13.1), (0, 0));
    assert_eq!(e.telling(ids[0]), None);
    assert_eq!(e.tell(&ids, "Dance", 14.0).0, 0);
    // The later command counts.
    e.tell(&ids, LAMP_ON, 20.0);
    e.tell(&ids, LAMP_OFF, 21.0);
    assert_eq!(at(&mut e, 22.5), (214, 214));
}

/// Such as "0 to 127 on, 128 to 255 off", where letting go would light it again.
#[test]
fn a_lamp_that_rests_on_stays_off() {
    let mut p = spot();
    let r = |from, to, s: Option<&str>| DmxRange { from, to, state: s.map(String::from), physical: None };
    p.modes[0].channels[3].ranges = vec![r(63, 63, None), r(0, 127, Some(LAMP_ON)), r(128, 255, Some(LAMP_OFF))];
    let (s, ids) = with(p, 1);
    let mut e = Engine::new(Arc::new(s));
    assert_eq!(e.tick(0.0)[&1][3], 63);
    assert_eq!(e.tell(&ids, LAMP_OFF, 0.0), (1, f64::INFINITY));
    assert_eq!(e.tick(5000.0)[&1][3], 191);
    e.tell(&ids, LAMP_ON, 5000.0);
    assert_eq!(e.tick(5001.0)[&1][3], 63);
    assert_eq!(e.tick(5010.0)[&1][3], 63);
}

#[test]
fn described_changed_and_exchanged() {
    let p = spot();
    let own = Own::read(&p, 0).unwrap();
    assert_eq!(own.build().unwrap().modes[0].channels, p.modes[0].channels);
    let bad = |change: &dyn Fn(&mut Own), why: &str| {
        let mut o = own.clone();
        change(&mut o);
        let e = o.build().unwrap_err();
        assert!(e.contains(why), "{e}");
    };
    bad(&|o| o.parts[1].name = " ".into(), "a name, as the manual calls it");
    bad(&|o| o.parts[2].name = "Program".into(), "twice");
    bad(&|o| o.parts[1].slots[0].what = "".into(), "every choice needs a name");

    // A program that gets another name keeps its place in presets.
    let (mut s, ids) = with(p.clone(), 1);
    let id = Uuid::new_v4();
    let look = [(ids[0], FixtureLook { all: [(choice("Program"), state("Rainbow"))].into(), ..Default::default() })].into();
    s.presets.insert(id, Preset { name: "P".into(), body: PresetBody::Look { look, effects: vec![] } });
    let mut o = own.clone();
    o.parts[1].slots[0].what = "Colours".into();
    s.correct_type(Profile { id: p.id, ..o.build().unwrap() }).unwrap();
    let now = |s: &Show| match &s.presets[&id].body { PresetBody::Look { look, .. } => look[&ids[0]].all[&choice("Program")].clone(), _ => unreachable!() };
    assert_eq!(now(&s), state("Colours"));
    // Another light without it: it is said, not lost in silence.
    let other = generic().into_iter().find(|p| p.name.contains("Dimmer")).unwrap();
    let lost = s.change_type(&ids, other, 0, 1).unwrap().lost;
    assert!(format!("{lost:?}").contains("programs and settings"), "{lost:?}");
}
