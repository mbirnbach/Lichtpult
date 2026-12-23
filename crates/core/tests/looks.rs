//! Single LEDs, default values, swinging gobos and fades with several curves.

use lichtpult_core::{feature::*, motion::Curve, patch::*, *};
use std::sync::Arc;
use uuid::Uuid;

const BAR: Uuid = Uuid::from_u128(77);

fn full() -> Vec<DmxRange> {
    vec![DmxRange { from: 0, to: 255, ..Default::default() }]
}

fn channel(offset: u16, function: Function, beams: &[u16]) -> Channel {
    Channel { offset, function, beams: beams.to_vec(), ranges: full(), when: None }
}

fn profile(channels: Vec<Channel>) -> Profile {
    let mode = Mode { name: None, footprint: channels.len() as u16, channels };
    Profile { id: BAR, manufacturer: "Test".into(), name: "Bar".into(), comments: None, pan_range: 0.0, tilt_range: 0.0, per_pixel: false, columns: 0, rings: vec![], modes: vec![mode] }
}

fn put(s: &mut Show, profile: Profile, pixels: u16) -> Fixture {
    let id = s.add_lights(NewLights { profile, mode: 0, name: "F".into(), count: 1, pixels, universe: 1, address: 0 }).unwrap()[0];
    s.fixtures.iter().find(|f| f.id == id).unwrap().clone()
}

/// One dimmer for all, red for the left and the right two of four beams.
fn halves() -> Profile {
    let red = || Function::Color("Red".into());
    profile(vec![channel(0, Function::Dimmer, &[]), channel(1, red(), &[0, 1]), channel(2, red(), &[2, 3])])
}

fn all(p: Prop, v: Value) -> FixtureLook {
    FixtureLook { all: [(p, v)].into(), ..Default::default() }
}

#[test]
fn leds_change_alone_or_with_those_that_share_a_channel() {
    let mut s = Show::default();
    let f = put(&mut s, halves(), 1);
    assert_eq!(s.leds(&f), [vec![0, 1], vec![2, 3]]);
    assert_eq!(s.reach(&f, &Prop::Color, &[3]), Some(vec![2, 3]));
    assert_eq!(s.reach(&f, &Prop::Dimmer, &[3]), None, "shared by all");
    let mut look = all(Prop::Color, Value::Rgb([0.0; 3]));
    let shared = s.set_leds(&f, &mut look, &[2, 3], [(Prop::Color, Value::Rgb([1.0, 0.0, 0.0])), (Prop::Dimmer, Value::Num(1.0))].into());
    assert_eq!(shared, [Prop::Dimmer]);
    let mut e = Engine::new(Arc::new(s));
    e.overrides.insert(f.id, look);
    assert_eq!(e.tick(0.0)[&1][..3], [255, 0, 255]);

    // A strip without a dimmer dims LED by LED.
    let mut s = Show::default();
    let strip = generic().into_iter().find(|p| p.name == "LED strip").unwrap();
    let f = put(&mut s, strip, 4);
    assert_eq!(s.leds(&f).len(), 4);
    let mut look = FixtureLook::default();
    assert!(s.set_leds(&f, &mut look, &[1], [(Prop::Color, Value::Rgb([0.0, 1.0, 0.0])), (Prop::Dimmer, Value::Num(1.0))].into()).is_empty());
    let mut e = Engine::new(Arc::new(s));
    e.overrides.insert(f.id, look);
    assert_eq!(e.tick(0.0)[&1][..9], [0, 0, 0, 0, 255, 0, 0, 0, 0]);

    // A plain light has nothing to pick.
    let mut s = Show::default();
    let f = put(&mut s, generic().into_iter().find(|p| p.name == "Dimmer").unwrap(), 1);
    assert!(s.leds(&f).len() < 2);
}

#[test]
fn defaults_lie_below_everything() {
    let mut s = Show::default();
    let f = put(&mut s, halves(), 1);
    let mut hand = all(Prop::Dimmer, Value::Num(0.4));
    hand.all.insert(Prop::Color, Value::Rgb([1.0, 0.0, 0.0]));
    assert!(s.set_defaults(&[(f.id, hand.clone())].into(), &[Feature::Zoom]).is_err(), "nothing about zoom");
    assert_eq!(s.set_defaults(&[(f.id, hand.clone())].into(), &[Feature::Dimmer]), Ok(1));
    assert_eq!(s.defaults[&f.id].all.len(), 1);
    let id = s.add_preset("Full", PresetBody::Look { look: [(f.id, all(Prop::Dimmer, Value::Num(1.0)))].into(), effects: vec![] }, None).unwrap();
    let mut e = Engine::new(Arc::new(s.clone()));
    assert_eq!(e.tick(0.0)[&1][0], 102);
    e.activate_preset(id, 0.0, 0.0);
    assert_eq!(e.tick(0.1)[&1][0], 255);
    e.deactivate_preset(id, 0.2, 0.0);
    assert_eq!(e.tick(0.3)[&1][0], 102);

    // LEDs have their own, and a value for the whole light replaces them.
    let led = FixtureLook { beams: [(2, [(Prop::Color, Value::Rgb([0.0; 3]))].into())].into(), ..Default::default() };
    s.set_defaults(&[(f.id, led)].into(), &[]).unwrap();
    assert_eq!(s.defaults[&f.id].beams.len(), 1);
    s.set_defaults(&[(f.id, hand)].into(), &[]).unwrap();
    assert!(s.defaults[&f.id].beams.is_empty());
    assert_eq!(s.reset_defaults(&[f.id], &[Feature::Color]), Ok(1));
    assert_eq!(s.reset_defaults(&[f.id], &[]), Ok(1));
    assert!(s.defaults.is_empty() && s.reset_defaults(&[f.id], &[]).is_err());
}

#[test]
fn gobos_swing_to_and_fro() {
    let state = |from, to, s: &str| DmxRange { from, to, state: Some(s.into()), physical: None };
    let spinner = |own: bool| {
        let mut p = profile(vec![channel(0, Function::Gobo(0), &[]), channel(1, Function::GoboRotation(0), &[])]);
        p.modes[0].channels[0].ranges = vec![state(0, 9, "open"), state(10, 19, "star")];
        p.modes[0].channels[1].ranges = vec![state(0, 0, "stopped"), state(1, 100, "rotatingCW"), state(101, 200, "rotatingCCW")];
        if own {
            p.modes[0].channels[1].ranges.push(state(201, 255, "bouncing"));
        }
        p
    };
    let word = |s: &str| Value::State(s.into());
    for own in [false, true] {
        let mut s = Show::default();
        let f = put(&mut s, spinner(own), 1);
        let mut e = Engine::new(Arc::new(s));
        let mut look = all(Prop::Gobo(0), word("star"));
        look.all.insert(Prop::Other("goboRotationMode1".into()), word("bouncing"));
        look.all.insert(Prop::Other("goboRotationSpeed1".into()), Value::Num(0.5));
        e.overrides.insert(f.id, look);
        // Half a turn at half a turn per second takes a second.
        let seen: Vec<u8> = [0.1, 0.9, 1.1, 1.9, 2.1].iter().map(|t| match e.tick(*t)[&1][1] { 1..=100 => 1, 101..=200 => 2, 201.. => 3, _ => 0 }).collect();
        assert_eq!(seen, if own { [3; 5] } else { [1, 1, 2, 2, 1] });
        assert_eq!(e.resolved()[&f.id][0][&Prop::Other("goboRotationMode1".into())], word("bouncing"));
    }
}

/// Two dimmers with a colour, and a cue that lights them in 2 s.
fn faded() -> (Show, [Uuid; 2], Uuid) {
    let mut s = Show::default();
    let p = profile(vec![channel(0, Function::Dimmer, &[]), channel(1, Function::Color("Red".into()), &[])]);
    let ids = s.add_lights(NewLights { profile: p, mode: 0, name: "F1".into(), count: 2, pixels: 1, universe: 1, address: 0 }).unwrap();
    let on = |v: f64| -> PresetBody {
        let mut l = all(Prop::Dimmer, Value::Num(v));
        l.all.insert(Prop::Color, Value::Rgb([v, 0.0, 0.0]));
        PresetBody::Look { look: ids.iter().map(|i| (*i, l.clone())).collect(), effects: vec![] }
    };
    let dark = s.add_preset("Dark", on(0.0), None).unwrap();
    s.defaults = match on(0.0) { PresetBody::Look { look, .. } => look, _ => unreachable!() };
    let lit = s.add_preset("Lit", on(1.0), None).unwrap();
    s.pages.push(Page { name: "P".into(), cues: vec![], frames: vec![], buttons: vec![], cuelist: vec![], groups: vec![], loops: false, fade: 0.0, priority: 0, modifiers: Default::default() });
    let cue = s.add_button(0, "Lit", vec![lit], None).unwrap();
    let c = s.cues.get_mut(&cue).unwrap();
    (c.fade_in, c.fade_out) = (2.0, 2.0);
    let _ = dark;
    (s, [ids[0], ids[1]], cue)
}

fn late() -> Curve {
    Curve::straight(&[(0.0, 0.0), (0.5, 0.0), (1.0, 1.0)])
}

#[test]
fn some_values_and_lights_fade_in_their_own_way() {
    let (mut s, [_, second], cue) = faded();
    let c = s.cues.get_mut(&cue).unwrap();
    c.fade_in_parts = vec![
        FadePart { features: vec![Feature::Dimmer], lights: vec![second], curve: late() },
        FadePart { features: vec![Feature::Color], lights: vec![], curve: Curve::fade("early").unwrap() },
    ];
    let mut e = Engine::new(Arc::new(s));
    e.activate(cue, 0.0, None);
    // First: dimmer straight, colour early. Second: dimmer late.
    let at = |e: &mut Engine, t: f64| { let d = e.tick(t); [d[&1][0], d[&1][1], d[&1][2], d[&1][3]] };
    assert_eq!(at(&mut e, 0.75), [95, 127, 0, 127]);
    assert_eq!(at(&mut e, 1.5), [191, 255, 127, 255]);

    // Turned round in the middle, nothing jumps.
    e.deactivate(cue, 1.5, None);
    assert_eq!(at(&mut e, 1.5), [191, 255, 127, 255]);
    let mid = at(&mut e, 2.5);
    e.activate(cue, 2.5, None);
    assert_eq!(at(&mut e, 2.5), mid);
    assert_eq!(at(&mut e, 4.6), [255; 4]);

    // Someone hammers the button.
    let mut t = 5.0;
    for _ in 0..500 {
        e.deactivate(cue, t, None);
        e.activate(cue, t + 0.01, None);
        t += 0.02;
        e.tick(t);
    }
    assert_eq!(at(&mut e, t + 3.0), [255; 4]);
}

#[test]
fn bad_curves_are_refused() {
    let (mut s, _, cue) = faded();
    let mut c = s.cues[&cue].clone();
    c.fade_out_parts = vec![FadePart { features: vec![], lights: vec![], curve: Curve::straight(&[(0.0, 0.5), (1.0, 1.0)]) }];
    assert!(s.set_cue(c).is_err());
}

#[test]
fn a_step_can_have_its_own_curve() {
    let (mut s, ..) = faded();
    let id = |n: &str| *s.presets.iter().find(|p| p.1.name == n).unwrap().0;
    let mut q = Sequence::new([id("Dark"), id("Lit")]);
    (q.hold, q.fade) = (0.0, 1.0);
    let body = q.clone();
    let plain = s.add_preset("Plain", PresetBody::Sequence(body), None).unwrap();
    q.fade_parts = vec![FadePart { features: vec![Feature::Color], lights: vec![], curve: late() }];
    let parts = s.add_preset("Parts", PresetBody::Sequence(q.clone()), None).unwrap();
    // Without a time of its own the step goes with the rest.
    q.steps[0].fade_curve = Some(Curve::fade("early").unwrap());
    let same = s.add_preset("Same", PresetBody::Sequence(q.clone()), None).unwrap();
    q.steps[0].fade = Some(1.0);
    let own = s.add_preset("Own", PresetBody::Sequence(q), None).unwrap();
    let at = |id: Uuid| {
        let mut e = Engine::new(Arc::new(s.clone()));
        e.activate_preset(id, 0.0, 0.0);
        let d = e.tick(0.375);
        [d[&1][0], d[&1][1]]
    };
    assert_eq!([plain, parts, same, own].map(at), [[95, 95], [95, 0], [95, 0], [127, 127]]);
}

#[test]
fn old_shows_still_open_and_new_ones_come_back() {
    let (mut s, [first, _], cue) = faded();
    let before = serde_json::to_string(&s).unwrap();
    assert!(!before.contains("fade_in_parts") && !before.contains("fade_parts"));
    s.cues.get_mut(&cue).unwrap().fade_in_parts = vec![FadePart { features: vec![Feature::Position], lights: vec![first], curve: late() }];
    let back: Show = serde_json::from_str(&serde_json::to_string(&s).unwrap()).unwrap();
    assert_eq!(back.cues[&cue].fade_in_parts, s.cues[&cue].fade_in_parts);
}
