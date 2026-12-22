//! Making effects and sequences, up to the DMX they give.

use lichtwerk_core::{effect::*, patch::*, *};
use std::{collections::BTreeSet, sync::Arc};
use uuid::Uuid;

/// Lights of one generic type, in a line from left to right.
fn rig(what: &str, mode: usize, count: u16, pixels: u16) -> (Show, Vec<Uuid>) {
    let mut s = Show::default();
    let profile = generic().into_iter().find(|p| p.name == what).unwrap();
    let ids = s.add_lights(NewLights { profile, mode, name: "L1".into(), count, pixels, universe: 1, address: 0 }).unwrap();
    (s, ids)
}

fn all(ids: &[Uuid]) -> BTreeSet<Uuid> {
    ids.iter().copied().collect()
}

fn look(effects: Vec<Effect>) -> PresetBody {
    PresetBody::Look { look: Look::new(), effects }
}

/// Runs a preset and reads one property of every light at these times.
fn play(s: &Show, id: Uuid, prop: &Prop, times: &[f64]) -> Vec<Vec<Value>> {
    let mut e = Engine::new(Arc::new(s.clone()));
    e.activate_preset(id, 0.0, 0.0);
    times.iter().map(|t| {
        e.tick(*t);
        s.fixtures.iter().map(|f| e.resolved()[&f.id][0].get(prop).cloned().unwrap_or(Value::Num(-1.0))).collect()
    }).collect()
}

#[test]
fn every_ready_effect_moves() {
    for (what, mode, count, pixels) in [("LED PAR", 7, 8, 1), ("LED strip", 0, 1, 30), ("Moving head", 1, 4, 1), ("LED PAR", 7, 1, 1), ("Dimmer", 0, 2, 1)] {
        let (mut s, ids) = rig(what, mode, count, pixels);
        for r in READY {
            let Ok(e) = s.ready_effect(r.key, &all(&ids)) else { continue };
            assert_eq!(e.kind(), Some(r.kind), "{}", r.key);
            let id = s.add_preset(r.name, look(vec![e]), None).unwrap();
            let mut p = s.presets[&id].clone();
            s.tend(&mut p, &BTreeSet::new());
            if r.kind != Kind::Brightness {
                s.set_lit(&mut p, true);
            }
            s.set_preset(id, p).unwrap();
            let mut e = Engine::new(Arc::new(s.clone()));
            e.activate_preset(id, 0.0, 0.0);
            let seen: BTreeSet<Vec<u8>> = (0..80).map(|i| e.tick(i as f64 * 0.11)[&1].to_vec()).collect();
            assert!(seen.len() > 1 || (count, pixels, r.key) == (1, 1, "back_and_forth"), "{} on {count} {what} does not move", r.key);
        }
    }
    let (s, ids) = rig("Dimmer", 0, 2, 1);
    assert!(s.ready_effect("circle", &all(&ids)).unwrap_err().contains("move"));
    assert!(s.ready_effect("rainbow", &all(&ids)).unwrap_err().contains("colours"));
    assert!(s.ready_effect("nonsense", &all(&ids)).is_err());
}

#[test]
fn running_order() {
    let (mut s, ids) = rig("LED PAR", 7, 5, 1);
    let turns = |s: &Show, by, start| {
        let o = s.in_order(&all(&ids), Order { by, start, leds: false });
        ids.iter().map(|i| o.iter().find(|f| f.id == *i).unwrap().index as i32).collect::<Vec<_>>()
    };
    assert_eq!(turns(&s, By::LeftToRight, Start::End), [0, 1, 2, 3, 4]);
    assert_eq!(turns(&s, By::RightToLeft, Start::End), [4, 3, 2, 1, 0]);
    assert_eq!(turns(&s, By::LeftToRight, Start::Centre), [2, 1, 0, 1, 2]);
    assert_eq!(turns(&s, By::LeftToRight, Start::Ends), [0, 1, 2, 1, 0]);
    assert_eq!(turns(&s, By::FrontToBack, Start::End), [0; 5], "one row is one turn");
    assert_eq!(turns(&s, By::Name, Start::End), [0, 1, 2, 3, 4]);
    let mut r = turns(&s, By::Random, Start::End);
    assert_eq!(r, turns(&s, By::Random, Start::End));
    r.sort();
    assert_eq!(r, [0, 1, 2, 3, 4]);
    // Moving a light changes its turn.
    let far = s.fixtures[4].placement.clone().unwrap();
    s.place_lights(&[(ids[0], far.x + 30.0, far.y)]).unwrap();
    assert_eq!(turns(&s, By::LeftToRight, Start::End), [4, 0, 1, 2, 3]);
    let (two, ids) = rig("LED PAR", 7, 4, 1);
    let o = two.in_order(&all(&ids), Order { start: Start::Centre, ..Order::default() });
    assert_eq!(o.iter().map(|f| f.index as i32).collect::<Vec<_>>(), [1, 0, 0, 1]);
    assert_eq!(o.iter().map(|f| f.mirrored).collect::<Vec<_>>(), [true, true, false, false]);
    let (strip, ids) = rig("LED strip", 0, 1, 10);
    assert_eq!(strip.in_order(&all(&ids), Order { leds: true, ..Order::default() }).len(), 10);
}

#[test]
fn handles() {
    let (mut s, ids) = rig("Moving head", 1, 4, 1);
    let mut e = s.ready_effect("circle", &all(&ids)).unwrap();
    let a = e.area().unwrap();
    assert!((a[0]).abs() < 1e-6 && (a[1] - 45.0).abs() < 1e-6 && (a[2] - 60.0).abs() < 1e-6 && (a[3] - 40.0).abs() < 1e-6);
    e.set_area([10.0, 30.0, 20.0, 10.0]);
    assert!(e.area().unwrap().iter().zip([10.0, 30.0, 20.0, 10.0]).all(|(a, b)| (a - b).abs() < 1e-6));
    e.set_spread(1.0);
    let id = s.add_preset("C", look(vec![e.clone()]), None).unwrap();
    let pan = |v: &Value| v.num().unwrap();
    let p = play(&s, id, &Prop::Pan, &[1.0]);
    assert!(pan(&p[0][0]) != pan(&p[0][1]));
    e.arrange(&s, &all(&ids[..2]), Order::default());
    assert_eq!((e.fixtures.len(), e.spread()), (2, Some(1.0)));
    e.set_spread(0.0);
    s.set_preset(id, Preset { name: "C".into(), body: look(vec![e]) }).unwrap();
    let p = play(&s, id, &Prop::Pan, &[1.0]);
    assert_eq!(p[0][0], p[0][1]);
    let mut w = s.ready_effect("wave", &all(&ids)).unwrap();
    w.set_range(0.2, 0.6);
    let (lo, hi) = w.range().unwrap();
    assert!((lo - 0.2).abs() < 1e-9 && (hi - 0.6).abs() < 1e-9);
    // The running light still lights one at a time with other lights.
    let mut r = s.ready_effect("running", &all(&ids)).unwrap();
    r.arrange(&s, &all(&ids[..3]), Order::default());
    let id = s.add_preset("R", look(vec![r]), None).unwrap();
    for t in play(&s, id, &Prop::Dimmer, &[0.1, 0.5, 0.9, 1.3, 1.7]) {
        assert_eq!(t[..3].iter().filter(|v| v.num() == Some(1.0)).count(), 1, "{t:?}");
    }
}

#[test]
fn sequences_and_presets() {
    let (mut s, ids) = rig("Dimmer", 0, 1, 1);
    let mut level = |name: &str, v: f64| {
        let l = FixtureLook { all: [(Prop::Dimmer, Value::Num(v))].into(), ..Default::default() };
        s.add_preset(name, PresetBody::Look { look: [(ids[0], l)].into(), effects: vec![] }, None).unwrap()
    };
    let (a, b) = (level("A", 1.0), level("B", 0.25));
    let mut seq = Sequence::new([a, b]);
    seq.fade = 0.0;
    let q = s.add_preset("Steps", PresetBody::Sequence(seq.clone()), Some(a)).unwrap();
    assert_eq!(s.palette.iter().map(|n| match n { PaletteNode::Preset(p) => *p, _ => panic!() }).collect::<Vec<_>>(), [b, a, q]);
    assert_eq!(play(&s, q, &Prop::Dimmer, &[0.5, 1.5, 2.5]), [[Value::Num(1.0)], [Value::Num(0.25)], [Value::Num(1.0)]]);
    // Nonsense is refused and changes nothing.
    assert!(s.set_preset(a, Preset { name: "A".into(), body: PresetBody::Sequence(seq.clone()) }).is_err());
    assert!(s.add_preset("Nested", PresetBody::Sequence(Sequence::new([q])), None).is_err());
    assert!(s.set_preset(q, Preset { name: " ".into(), body: PresetBody::Sequence(seq.clone()) }).is_err());
    seq.hold = -1.0;
    assert!(s.set_preset(q, Preset { name: "Steps".into(), body: PresetBody::Sequence(seq) }).is_err());
    let copy = s.duplicate_preset(q).unwrap();
    assert_eq!(s.presets[&copy].name, "Steps 2");
    s.add_page("Main");
    let cue = s.add_button(0, "Cue", vec![a, q], None).unwrap();
    assert_eq!(s.preset_users(a), (1, 2));
    s.remove_preset(a).unwrap();
    assert_eq!(s.cues[&cue].presets, [q]);
    assert!(matches!(&s.presets[&q].body, PresetBody::Sequence(x) if x.steps.len() == 1));
    assert_eq!(s.palette.len(), 3);
}

#[test]
fn lights_with_a_shutter_shine() {
    let (mut s, ids) = rig("LED PAR", 7, 6, 1);
    let open = |p: &Preset| match &p.body {
        PresetBody::Look { look, .. } => look.iter().filter(|(_, l)| l.all.get(&Prop::Shutter) == Some(&Value::State("open".into()))).map(|l| *l.0).collect::<BTreeSet<_>>(),
        _ => panic!(),
    };
    // Dimmer 255 behind a closed shutter is dark.
    let mut p = Preset { name: "W".into(), body: look(vec![s.ready_effect("breathe", &all(&ids[..3])).unwrap()]) };
    s.tend(&mut p, &BTreeSet::new());
    assert_eq!(open(&p), all(&ids[..3]));
    let id = s.add_preset("W", p.body, None).unwrap();
    let mut e = Engine::new(Arc::new(s.clone()));
    e.activate_preset(id, 0.0, 0.0);
    let strobe = s.mode(&s.fixtures[0]).unwrap().1.channels.iter().find(|c| c.function == Function::Shutter).unwrap().offset as usize;
    assert!(e.tick(2.0)[&1][strobe] < 10);

    // Other lights for a lit effect: they shine, the old ones go dark.
    let mut p = Preset { name: "R".into(), body: look(vec![s.ready_effect("rainbow", &all(&ids[..3])).unwrap()]) };
    s.set_lit(&mut p, true);
    let before = p.effect_lights();
    if let PresetBody::Look { effects, .. } = &mut p.body {
        effects[0].arrange(&s, &all(&ids[2..5]), Order::default());
    }
    s.tend(&mut p, &before);
    assert_eq!(open(&p), all(&ids[2..5]));
    assert!(p.lit());
    s.set_lit(&mut p, false);
    assert!(!p.lit() && open(&p).is_empty());
}
