//! Light types described by hand: wheels, several heads, changes and copies.

use lichtpult_core::{own::*, patch::*, *};
use std::sync::Arc;
use uuid::Uuid;

fn parts(kinds: &str) -> Vec<Part> {
    kinds.split(' ').map(|k| match k.strip_prefix('*') { Some(k) => Part { each: true, ..Part::new(k) }, None => Part::new(k) }).collect()
}

fn own(kinds: &str) -> Own {
    Own { name: "Lamp".into(), parts: parts(kinds), ..Own::default() }
}

trait WithOnly {
    fn with_only(self, part: usize, head: u16) -> Own;
}

impl WithOnly for Own {
    fn with_only(mut self, part: usize, head: u16) -> Own {
        self.parts[part].only = vec![head];
        self
    }
}

fn put(s: &mut Show, p: &Profile, count: u16) -> Vec<Uuid> {
    let (universe, address) = s.free_address(1);
    s.add_lights(NewLights { profile: p.clone(), mode: 0, name: "L1".into(), count, pixels: 1, universe, address }).unwrap()
}

/// The DMX values of the first universe with this look on.
fn dmx(s: &Show, id: Uuid, values: &[(Prop, Value)]) -> [u8; 512] {
    let mut s = s.clone();
    let p = Uuid::new_v4();
    let look = [(id, FixtureLook { all: values.iter().cloned().collect(), ..Default::default() })].into();
    s.presets.insert(p, Preset { name: "P".into(), body: PresetBody::Look { look, effects: vec![] } });
    let mut e = Engine::new(Arc::new(s));
    e.activate_preset(p, 0.0, 0.0);
    e.tick(0.1)[&1]
}

fn state(s: &str) -> Value {
    Value::State(s.into())
}

#[test]
fn wheels_and_what_turns_them() {
    let mut o = own("dimmer color_wheel gobo gobo_turn prism prism_turn move_speed pan tilt");
    o.parts[1].slots = vec![Slot::new(0, 7, "#ffffff"), Slot::new(8, 15, "#ff0000"), Slot::new(16, 23, "#ff0000/#0000ff"), Slot::new(128, 255, "rainbowCW")];
    o.parts[2].slots = vec![Slot::new(0, 9, "open"), Slot::new(10, 19, "Stars"), Slot::new(20, 29, "shake:Stars"), Slot { falls: true, ..Slot::new(200, 255, "cycleCCW") }];
    let p = o.build().unwrap();
    let mut s = Show::default();
    let id = put(&mut s, &p, 1)[0];
    let other = |n: &str| Prop::Other(n.into());
    let d = dmx(&s, id, &[]);
    assert_eq!((d[1], d[2], d[6]), (3, 4, 4), "white, open and as fast as it can");
    let d = dmx(&s, id, &[(Prop::ColorWheel(0), state("#f01010")), (Prop::Gobo(0), state("Stars")), (other("goboRotationMode1"), state("indexed")), (other("goboAngle1"), Value::Num(360.0))]);
    assert_eq!((d[1], d[2], d[3]), (11, 14, 127), "the closest colour, the gobo and its angle");
    let d = dmx(&s, id, &[(Prop::Gobo(0), state("Stars")), (other("goboRotationMode1"), state("rotatingCW")), (other("goboRotationSpeed1"), Value::Num(2.0))]);
    assert_eq!(d[3], 128, "fastest first");
    let d = dmx(&s, id, &[(Prop::ColorWheel(0), state("rainbowCW")), (other("rainbowSpeed1"), Value::Num(1.0)), (other("prismType1"), state("Prism"))]);
    assert_eq!((d[1], d[4]), (255, 191));
    // Falling back to where it was written down.
    assert_eq!(Own::read(&p, 0).unwrap(), Own { heads: 1, ..o });
}

#[test]
fn several_heads() {
    // A bar: master dimmer, four RGB heads, strobe.
    let mut o = own("dimmer *red *green *blue strobe");
    o.heads = 4;
    assert_eq!(o.offsets(), [(0, 0), (1, 3), (2, 3), (3, 3), (13, 0)]);
    let p = o.build().unwrap();
    assert_eq!((p.modes[0].footprint, p.columns), (14, 0));
    let mut s = Show::default();
    let id = put(&mut s, &p, 2)[0];
    assert_eq!((s.beam_count(&s.fixtures[0]), s.fixtures[1].address), (4, 14));
    let mut look = FixtureLook { all: [(Prop::Dimmer, Value::Num(1.0)), (Prop::Color, Value::Rgb([0.0; 3]))].into(), ..Default::default() };
    look.beams.insert(2, [(Prop::Color, Value::Rgb([0.0, 1.0, 0.0]))].into());
    let q = Uuid::new_v4();
    s.presets.insert(q, Preset { name: "P".into(), body: PresetBody::Look { look: [(id, look)].into(), effects: vec![] } });
    let mut e = Engine::new(Arc::new(s));
    e.activate_preset(q, 0.0, 0.0);
    let d = e.tick(0.1)[&1];
    assert_eq!(d[..14], [255, 0, 0, 0, 0, 0, 0, 0, 255, 0, 0, 0, 0, 4]);

    // Colour by colour instead of head by head.
    let mut o = own("red red green green blue blue");
    o.heads = 2;
    o.parts.iter_mut().enumerate().for_each(|(i, p)| p.only = vec![i as u16 % 2]);
    let p = o.build().unwrap();
    assert_eq!(p.modes[0].channels.iter().map(|c| c.beams[0]).collect::<Vec<_>>(), [0, 1, 0, 1, 0, 1]);
    assert_eq!(Own::read(&p, 0).unwrap(), o);

    // A panel of 3 by 3, wired to and fro.
    let mut panel = own("*red *green *blue");
    (panel.heads, panel.columns, panel.snake) = (9, 3, true);
    let p = panel.build().unwrap();
    let beams: Vec<u16> = p.modes[0].channels.iter().step_by(3).map(|c| c.beams[0]).collect();
    assert_eq!(beams, [0, 1, 2, 5, 4, 3, 6, 7, 8]);
    assert_eq!(Own::read(&p, 0).unwrap(), panel);
    // A last row that is not full stays inside the light.
    (panel.heads, panel.columns) = (8, 3);
    let mut b: Vec<u16> = panel.build().unwrap().modes[0].channels.iter().step_by(3).map(|c| c.beams[0]).collect();
    b.sort();
    assert_eq!(b, (0..8).collect::<Vec<_>>());
    panel.snake = false;
    assert_eq!(Own::read(&panel.build().unwrap(), 0).unwrap(), panel);
}

#[test]
fn mistakes_are_named() {
    let bad = |o: Own, part: &str| { let e = o.build().unwrap_err(); assert!(e.contains(part), "{e}"); };
    let wheel = |slots: Vec<Slot>| { let mut o = own("dimmer color_wheel"); o.parts[1].slots = slots; o };
    bad(wheel(vec![]), "which values");
    bad(wheel(vec![Slot::new(0, 9, "red")]), "0 to 9");
    bad(wheel(vec![Slot::new(0, 9, "#ff0000"), Slot::new(5, 20, "#00ff00")]), "overlap");
    bad(wheel(vec![Slot::new(9, 0, "#ff0000")]), "wrong way");
    bad(own("gobo_turn"), "needs a channel");
    bad(own("zoom_fine"), "main channel");
    bad(Own { heads: 4, ..own("dimmer") }, "every head");
    bad(Own { heads: 2, ..own("*red green") }.with_only(1, 2), "no head 3");
    bad(Own { heads: 4, ..own("dimmer *dimmer") }, "stays at 255");
    bad(Own { heads: 200, ..own("*red *green *blue") }, "600");
    bad(Own { name: " ".into(), ..own("dimmer") }, "name");
    // One click after the other makes a usual wheel.
    let mut p = Part::new("color_wheel");
    (0..30).for_each(|_| p.add_slot());
    assert_eq!((p.slots[2].from, p.slots[2].to, p.slots.last().unwrap().to), (20, 29, 255));
}

#[test]
fn a_correction_reaches_the_show() {
    let mut o = own("dimmer gobo");
    let first = o.build().unwrap();
    let mut s = Show::default();
    let ids = put(&mut s, &first, 3);
    let look = ids.iter().map(|i| (*i, FixtureLook { all: [(Prop::Gobo(0), state("Gobo 1")), (Prop::Dimmer, Value::Num(1.0))].into(), ..Default::default() })).collect();
    s.add_preset("P", PresetBody::Look { look, effects: vec![] }, None).unwrap();
    // The gobo gets its real name, and a channel was missing in front.
    o.parts[1].slots[1].what = "Stars".into();
    o.parts.insert(0, Part::new("strobe"));
    let new = Profile { id: first.id, ..o.build().unwrap() };
    let done = s.correct_type(new).unwrap();
    assert_eq!(done.moved.len(), 1, "only the one in the middle is in the way");
    assert!(done.lost.is_empty() && s.patch_problems().is_empty() && s.profiles.len() == 1);
    let PresetBody::Look { look, .. } = &s.presets.values().next().unwrap().body else { panic!() };
    assert!(ids.iter().all(|i| look[i].all[&Prop::Gobo(0)] == state("Stars")));
    assert!(s.fixtures.iter().all(|f| s.footprint(f) == 3));
    // A type the show does not have changes nothing.
    assert_eq!(s.correct_type(own("dimmer").build().unwrap()).unwrap(), Default::default());
    assert_eq!(s.profiles.len(), 1);
}

#[test]
fn ready_made_types_can_be_copied() {
    for p in generic() {
        for m in 0..p.modes.len() {
            let o = Own::read(&p, m).unwrap();
            let back = o.build().unwrap();
            assert_eq!((&back.modes[0].channels, back.per_pixel), (&p.modes[m].channels, p.per_pixel), "{}", p.name);
        }
    }
    // What has no words here stays as it is, also with two on one channel.
    let mut p = own("dimmer fixed").build().unwrap();
    let r = |a, b| vec![DmxRange { from: a, to: b, ..Default::default() }];
    p.modes[0].channels[1] = Channel { offset: 1, function: Function::GreenSaturation, beams: vec![], ranges: r(0, 100), when: None };
    p.modes[0].channels.push(Channel { offset: 1, function: Function::Frost, beams: vec![], ranges: r(101, 255), when: None });
    let o = Own::read(&p, 0).unwrap();
    assert_eq!((o.parts[1].kind.as_str(), &o.build().unwrap().modes[0].channels), (KEPT, &p.modes[0].channels));
}

#[test]
fn pulses_of_frost_and_shutter() {
    let mut o = own("dimmer strobe frost");
    o.parts[1].slots = vec![
        Slot::new(0, 9, "open"), Slot::new(10, 19, "closed"), Slot::new(20, 40, "strobe"), Slot::new(50, 60, "randomStrobe"), Slot::new(70, 80, "burstPulse"),
        Slot { span: Some((0.5, 4.5)), ..Slot::new(90, 130, "pulseOpening") }, Slot { falls: true, ..Slot::new(140, 150, "randomPulseClosing") },
    ];
    o.parts[2].slots = vec![Slot::new(0, 100, ""), Slot::new(101, 110, "off"), Slot { falls: true, ..Slot::new(120, 129, "pulseIncreasing") }, Slot::new(130, 220, "pulseDecreasing")];
    let p = o.build().unwrap();
    assert_eq!(Own::read(&p, 0).unwrap(), Own { heads: 1, ..o });
    let mut s = Show::default();
    let id = put(&mut s, &p, 1)[0];
    let other = |n: &str| Prop::Other(n.into());
    let shutter = |to: &str, of: Prop, v: f64| dmx(&s, id, &[(Prop::Shutter, state(to)), (of, Value::Num(v))])[1];
    let speed = || other("shutterPulseSpeed");
    assert_eq!([0.0, 0.5, 1.0, 7.0].map(|v| shutter("randomStrobe", Prop::StrobeSpeed, v)), [50, 55, 60, 60], "at random, speed is a share");
    assert_eq!([0.0, 1.0].map(|v| shutter("randomSyncStrobe", Prop::StrobeSpeed, v)), [50, 60], "the closest there is");
    assert_eq!([1.0, 10.0].map(|v| shutter("burstPulse", speed(), v)), [70, 80]);
    assert_eq!([0.5, 2.5, 4.5].map(|v| shutter("pulseOpening", speed(), v)), [90, 110, 130]);
    assert_eq!([0.0, 1.0].map(|v| shutter("randomPulseClosing", speed(), v)), [150, 140], "fast first");

    let frost = |more: &[(Prop, Value)]| dmx(&s, id, more)[2];
    let way = |w: &str| (other("frostState"), state(w));
    let hz = |v: f64| (other("frostPulseSpeed"), Value::Num(v));
    let half = (Prop::Frost, Value::Num(0.5));
    assert_eq!((frost(&[]), frost(&[half.clone()]), frost(&[half.clone(), way("linear")])), (0, 50, 50));
    assert_eq!((frost(&[half.clone(), way("off")]), frost(&[half.clone(), way("on")])), (105, 100));
    assert_eq!((frost(&[half.clone(), way("pulseDecreasing")]), frost(&[way("pulseDecreasing"), hz(10.0)])), (130, 220));
    assert_eq!((frost(&[way("pulseIncreasing"), hz(1.0)]), frost(&[way("pulseIncreasing"), hz(10.0)])), (129, 120));

    // A filter that only goes in and out follows the slider too.
    let mut o = own("dimmer frost");
    o.parts[1].slots = vec![Slot::new(0, 99, "off"), Slot::new(100, 255, "on")];
    let id = put(&mut s, &o.build().unwrap(), 1)[0];
    let first = s.fixtures.iter().find(|f| f.id == id).unwrap().address as usize;
    let frost = |v: f64| dmx(&s, id, &[(Prop::Frost, Value::Num(v))])[first + 1];
    assert_eq!((frost(0.2), frost(0.8)), (49, 177));
}
