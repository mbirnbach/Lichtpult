use lichtwerk_core::{motion::{Curve, Path, PathKind}, *};
use std::sync::Arc;
use uuid::Uuid;

const FIX: Uuid = Uuid::from_u128(1);

fn ch(offset: u16, function: Function, ranges: Vec<DmxRange>) -> Channel {
    Channel { offset, function, beams: vec![], ranges, when: None }
}
fn full() -> Vec<DmxRange> {
    vec![DmxRange { from: 0, to: 255, ..Default::default() }]
}
fn state(from: u8, to: u8, s: &str) -> DmxRange {
    DmxRange { from, to, state: Some(s.into()), ..Default::default() }
}

/// Channels: 1 dimmer, 2-4 RGB, 5/6 pan, 7 shutter.
fn show() -> Show {
    let color = |n: &str| Function::Color(n.into());
    let profile = Profile { columns: 0,
        id: Uuid::from_u128(2),
        manufacturer: "Test".into(),
        name: "Head".into(),
        comments: None,
        pan_range: 540.0,
        tilt_range: 270.0,
        per_pixel: false,
        rings: vec![],
        modes: vec![Mode {
            name: None,
            footprint: 7,
            channels: vec![
                ch(0, Function::Dimmer, full()),
                ch(1, color("Red"), full()),
                ch(2, color("Green"), full()),
                ch(3, color("Blue"), full()),
                ch(4, Function::Pan, full()),
                ch(5, Function::PanFine, full()),
                ch(6, Function::Shutter, vec![state(0, 9, "closed"), state(10, 20, "open")]),
            ],
        }],
    };
    let mut s = Show {
        universes: vec![Universe { number: 1, label: String::new(), refresh_hz: 40.0, priority: 100 }],
        fixtures: vec![Fixture {
            id: FIX,
            name: "H1".into(),
            profile: profile.id,
            mode: 0,
            universe: 1,
            address: 10,
            pixels: 1,
            columns: 0,
            ignores_master: false, disabled: false, hue: None,
            pan_limits: (None, None),
            tilt_limits: (None, None),
            placement: None,
        }],
        ..Show::default()
    };
    s.profiles.insert(profile.id, profile);
    s
}

fn look(props: &[(Prop, Value)]) -> PresetBody {
    let f = FixtureLook { all: props.iter().cloned().collect(), ..Default::default() };
    PresetBody::Look { look: Look::from([(FIX, f)]), effects: vec![] }
}

fn add(s: &mut Show, n: u128, body: PresetBody, priority: i32, group: Option<u32>, fade: f64) -> Uuid {
    let id = Uuid::from_u128(n);
    s.presets.insert(id, Preset { name: n.to_string(), body });
    s.cues.insert(id, Cue {
        id,
        name: n.to_string(),
        presets: vec![id],
        fade_in: fade,
        fade_out: fade,
        fade_in_curve: None,
        fade_out_curve: None, fade_in_parts: vec![], fade_out_parts: vec![],
        hold: None,
        priority: [0, 0, priority],
        group,
        flash: false,
        sticky: false,
        level: 1.0,
        skip: false, at: None, startup: false, shutdown: false, guarded: false, modifiers: Default::default(),
    });
    id
}

fn dim(v: f64) -> (Prop, Value) {
    (Prop::Dimmer, Value::Num(v))
}
fn dmx(e: &mut Engine, now: f64) -> [u8; 7] {
    e.tick(now)[&1][10..17].try_into().unwrap()
}

#[test]
fn idle_is_dark_centred_and_closed() {
    let mut e = Engine::new(Arc::new(show()));
    let d = dmx(&mut e, 0.0);
    assert_eq!(d[0], 0);
    assert_eq!(u16::from_be_bytes([d[4], d[5]]), 32767);
    assert_eq!(d[6], 4);
}

#[test]
fn fades_in_and_out() {
    let mut s = show();
    let a = add(&mut s, 10, look(&[dim(1.0)]), 5, None, 2.0);
    let mut e = Engine::new(Arc::new(s));
    e.activate(a, 0.0, None);
    assert_eq!(dmx(&mut e, 1.0)[0], 127);
    assert_eq!(dmx(&mut e, 2.0)[0], 255);
    e.deactivate(a, 3.0, None);
    assert_eq!(dmx(&mut e, 4.0)[0], 127);
    assert_eq!(dmx(&mut e, 5.0)[0], 0);
    assert!(e.active_cues().is_empty());
}

#[test]
fn priority_beats_recency_and_recency_breaks_ties() {
    let mut s = show();
    let high = add(&mut s, 10, look(&[dim(0.2)]), 9, None, 0.0);
    let low = add(&mut s, 11, look(&[dim(1.0)]), 5, None, 0.0);
    let peer = add(&mut s, 12, look(&[dim(0.6)]), 5, None, 0.0);
    let mut e = Engine::new(Arc::new(s));
    e.activate(high, 0.0, None);
    e.activate(low, 0.0, None);
    assert_eq!(dmx(&mut e, 1.0)[0], 51);
    e.deactivate(high, 1.0, None);
    assert_eq!(dmx(&mut e, 1.0)[0], 255);
    e.activate(peer, 2.0, None);
    assert_eq!(dmx(&mut e, 2.0)[0], 153);
}

#[test]
fn grouped_cues_crossfade_without_a_dip() {
    let mut s = show();
    let red = (Prop::Color, Value::Rgb([1.0, 0.0, 0.0]));
    let a = add(&mut s, 10, look(&[dim(1.0), red]), 5, Some(1), 1.0);
    let b = add(&mut s, 11, look(&[dim(1.0)]), 5, Some(1), 1.0);
    let mut e = Engine::new(Arc::new(s));
    e.activate(a, 0.0, Some(0.0));
    e.activate(b, 1.0, None);
    let d = dmx(&mut e, 1.5);
    // Both define dimmer: stays full. Only `a` has colour, with nothing under
    // it to fade to, so it holds until `a` is gone.
    assert_eq!((d[0], d[1], d[2]), (255, 255, 0));
    assert_eq!(e.active_cues(), vec![b]);
    assert_eq!(dmx(&mut e, 2.0)[2], 255);
}

#[test]
fn overrides_win_and_master_scales_only_dimmer() {
    let mut s = show();
    let a = add(&mut s, 10, look(&[dim(0.1)]), 9, None, 0.0);
    let mut e = Engine::new(Arc::new(s));
    e.activate(a, 0.0, None);
    e.master = 0.5;
    e.overrides.entry(FIX).or_default().all.extend([dim(1.0), (Prop::Pan, Value::Num(270.0))]);
    let d = dmx(&mut e, 0.0);
    assert_eq!((d[0], d[1], d[4], d[5]), (127, 255, 255, 255));
}

#[test]
fn freeze_holds_the_frame() {
    let mut s = show();
    let a = add(&mut s, 10, look(&[dim(1.0)]), 5, None, 1.0);
    let mut e = Engine::new(Arc::new(s));
    e.activate(a, 0.0, None);
    e.set_frozen(true, 0.5);
    assert_eq!(dmx(&mut e, 9.0)[0], 127);
    e.set_frozen(false, 9.0);
    assert_eq!(dmx(&mut e, 9.0)[0], 255);
}

fn chase(s: &mut Show, f: impl Fn(&mut Sequence)) -> Uuid {
    let steps = [0.0, 1.0].iter().enumerate().map(|(i, v)| {
        let id = Uuid::from_u128(100 + i as u128);
        s.presets.insert(id, Preset { name: String::new(), body: look(&[dim(*v)]) });
        Step { preset: id, hold: None, fade: None, beats: 1.0, fade_curve: None }
    }).collect();
    let mut seq = Sequence {
        steps, hold: 1.0, fade: 1.0, time_scale: 1.0, beat_multiplier: None, repeat: 0,
        reversed: false, autoreverse: false, random: false, freeze_at_end: false, smooth_moves: false, even_speed: false, fade_curve: None, fade_parts: vec![],
    };
    f(&mut seq);
    add(s, 50, PresetBody::Sequence(seq), 5, None, 0.0)
}

#[test]
fn sequence_adds_fade_time_to_hold_time() {
    let mut s = show();
    let c = chase(&mut s, |_| {});
    let mut e = Engine::new(Arc::new(s));
    e.activate(c, 0.0, None);
    let got: Vec<u8> = [0.5, 1.5, 2.5, 3.5, 4.5].iter().map(|t| dmx(&mut e, *t)[0]).collect();
    assert_eq!(got, [0, 127, 255, 127, 0]);
}

#[test]
fn finite_sequence_stops_or_freezes() {
    for (freeze, want) in [(false, 0), (true, 255)] {
        let mut s = show();
        let c = chase(&mut s, |q| { q.repeat = 1; q.freeze_at_end = freeze });
        let mut e = Engine::new(Arc::new(s));
        e.activate(c, 0.0, None);
        assert_eq!(dmx(&mut e, 60.0)[0], want);
    }
}

#[test]
fn beat_sequence_follows_the_tempo() {
    let mut s = show();
    let c = chase(&mut s, |q| { q.beat_multiplier = Some(1.0); q.fade = 0.0 });
    let mut e = Engine::new(Arc::new(s));
    e.bpm = 60.0;
    e.activate(c, 0.0, None);
    let got: Vec<u8> = [0.5, 1.5, 2.5].iter().map(|t| dmx(&mut e, *t)[0]).collect();
    assert_eq!(got, [0, 255, 0]);
}

#[test]
fn show_survives_json() {
    let mut s = show();
    chase(&mut s, |_| {});
    let j = serde_json::to_string(&s).unwrap();
    let back: Show = serde_json::from_str(&j).unwrap();
    assert_eq!(j, serde_json::to_string(&back).unwrap());
}

#[test]
fn reports_patch_problems() {
    let mut s = show();
    let mut f = s.fixtures[0].clone();
    f.address = 12;
    f.name = "H2".into();
    s.fixtures.push(f.clone());
    f.address = 510;
    f.name = "H3".into();
    s.fixtures.push(f);
    let p = s.patch_problems();
    assert_eq!(p.len(), 2, "{p:?}");
}

#[test]
fn only_the_dimmer_fades_from_nothing() {
    let mut s = show();
    let red = (Prop::Color, Value::Rgb([1.0, 0.0, 0.0]));
    let a = add(&mut s, 10, look(&[dim(1.0), red, (Prop::Pan, Value::Num(270.0))]), 5, None, 2.0);
    let mut e = Engine::new(Arc::new(s));
    e.activate(a, 0.0, None);
    let d = dmx(&mut e, 1.0);
    assert_eq!((d[0], d[1], d[2], d[4]), (127, 255, 0, 255));
}

#[test]
fn heads_stay_put_when_a_cue_ends() {
    let mut s = show();
    let a = add(&mut s, 10, look(&[dim(1.0), (Prop::Pan, Value::Num(270.0))]), 5, None, 0.0);
    let mut e = Engine::new(Arc::new(s));
    e.activate(a, 0.0, None);
    dmx(&mut e, 0.0);
    e.deactivate(a, 1.0, None);
    let d = dmx(&mut e, 2.0);
    assert_eq!((d[0], d[4]), (0, 255));
}

#[test]
fn sticky_cues_can_only_be_replaced() {
    let mut s = show();
    let a = add(&mut s, 10, look(&[dim(1.0)]), 5, Some(1), 0.0);
    let b = add(&mut s, 11, look(&[dim(0.0)]), 5, Some(1), 0.0);
    s.cues.values_mut().for_each(|c| c.sticky = true);
    let mut e = Engine::new(Arc::new(s));
    e.activate(a, 0.0, None);
    e.deactivate(a, 0.0, None);
    assert_eq!(e.active_cues(), vec![a]);
    e.activate(b, 1.0, None);
    assert_eq!(e.active_cues(), vec![b]);
}

#[test]
fn dimmers_average_within_a_cue_but_not_between_cues() {
    let mut s = show();
    let a = add(&mut s, 10, look(&[dim(1.0)]), 5, None, 0.0);
    let b = add(&mut s, 11, look(&[dim(0.0)]), 5, None, 0.0);
    let second = s.cues[&b].presets[0];
    let mut both = s.cues[&a].clone();
    both.id = Uuid::from_u128(999);
    both.presets.push(second);
    let both_id = both.id;
    s.cues.insert(both_id, both);
    let mut e = Engine::new(Arc::new(s));
    e.activate(both_id, 0.0, None);
    assert_eq!(dmx(&mut e, 0.0)[0], 127);
    e.deactivate(both_id, 0.0, Some(0.0));
    e.activate(a, 1.0, None);
    e.activate(b, 1.0, None);
    assert_eq!(dmx(&mut e, 1.0)[0], 0);
}

#[test]
fn smooth_moves_pass_every_position_on_time() {
    let mut s = show();
    let pans = [-90.0, 0.0, 180.0];
    let steps = pans.iter().enumerate().map(|(i, p)| {
        let id = Uuid::from_u128(700 + i as u128);
        s.presets.insert(id, Preset { name: String::new(), body: look(&[(Prop::Pan, Value::Num(*p))]) });
        Step { preset: id, hold: None, fade: None, beats: 1.0, fade_curve: None }
    }).collect();
    let seq = Sequence {
        steps, hold: 1.0, fade: 0.0, time_scale: 1.0, beat_multiplier: None, repeat: 0,
        reversed: false, autoreverse: false, random: false, freeze_at_end: false, smooth_moves: true, even_speed: false, fade_curve: None, fade_parts: vec![],
    };
    let c = add(&mut s, 50, PresetBody::Sequence(seq), 5, None, 0.0);
    let mut e = Engine::new(Arc::new(s));
    e.activate(c, 0.0, None);
    let mut pan = |t: f64| dmx(&mut e, t)[4] as i32;
    let at: Vec<i32> = [0.0, 1.0, 2.0, 3.0].map(&mut pan).to_vec();
    assert_eq!(at, [85, 127, 213, 85]);
    assert!((86..127).contains(&pan(0.5)));
}

fn effect_cue(s: &mut Show, base: &[(Prop, Value)], index: f64, mirrored: bool, length: EffectLength, shape: EffectShape) -> Uuid {
    let PresetBody::Look { look, .. } = look(base) else { unreachable!() };
    let fixtures = vec![EffectFixture { id: FIX, beams: vec![], index, mirrored }];
    add(s, 60, PresetBody::Look { look, effects: vec![Effect { fixtures, length, shape, shuffle: false, order: None }] }, 5, None, 0.0)
}

#[test]
fn dimmer_effect_follows_the_beat_and_replaces_the_level() {
    let mut s = show();
    let curve = Curve { points: vec![(0.0, 1.0), (0.0625, 1.0), (0.0625, 0.5), (1.0, 0.5)], curved: vec![false; 3] };
    let shape = EffectShape::Level { prop: Prop::Dimmer, curve, shift: 0.0 };
    let c = effect_cue(&mut s, &[dim(1.0)], 0.0, false, EffectLength::Beats(1.0), shape);
    let mut e = Engine::new(Arc::new(s));
    e.bpm = 60.0;
    // Starts mid-beat, yet flashes on the beat.
    e.activate(c, 0.5, None);
    let got = [0.6, 1.0, 1.05, 1.1, 1.9, 2.01].map(|t| dmx(&mut e, t)[0]);
    assert_eq!(got, [127, 255, 255, 127, 127, 255]);
}

#[test]
fn movement_effect_offsets_and_mirrors() {
    let at = |index: f64, mirrored: bool, t: f64| {
        let mut s = show();
        let shape = EffectShape::Path {
            path: Path { kind: PathKind::Line, points: vec![(0.0, 0.0), (90.0, 0.0)] },
            shift: 0.25, pan_offset: 0.0, tilt_offset: 0.0, mirror_pan: true, mirror_tilt: false,
        };
        let c = effect_cue(&mut s, &[], index, mirrored, EffectLength::Seconds(4.0), shape);
        let mut e = Engine::new(Arc::new(s));
        e.activate(c, 10.0, None);
        let d = dmx(&mut e, 10.0 + t);
        (u16::from_be_bytes([d[4], d[5]]) as f64 / 65535.0 * 540.0 - 270.0).round()
    };
    assert_eq!((at(0.0, false, 1.0), at(0.0, false, 2.0)), (45.0, 90.0));
    // One place later in the order: a quarter round behind.
    assert_eq!(at(1.0, false, 3.0), 90.0);
    assert_eq!(at(0.0, true, 2.0), -90.0);
}

#[test]
fn fades_follow_their_curve() {
    use lichtwerk_core::motion::Curve;
    let mut s = Show::default();
    let profile = lichtwerk_core::patch::generic().into_iter().find(|p| p.name == "Dimmer").unwrap();
    let light = s.add_lights(lichtwerk_core::patch::NewLights { profile, mode: 0, name: "D".into(), count: 1, pixels: 1, universe: 1, address: 0 }).unwrap()[0];
    let look = |v: f64| PresetBody::Look { look: [(light, FixtureLook { all: [(Prop::Dimmer, Value::Num(v))].into(), ..Default::default() })].into(), effects: vec![] };
    let (full, dark) = (s.add_preset("Full", look(1.0), None).unwrap(), s.add_preset("Dark", look(0.0), None).unwrap());
    let id = add(&mut s, 1, look(1.0), 0, None, 2.0);
    let c = s.cues.get_mut(&id).unwrap();
    (c.fade_in_curve, c.fade_out_curve) = (Curve::fade("early"), Curve::fade("slow_start"));
    let mut q = Sequence::new([dark, full]);
    (q.hold, q.fade, q.fade_curve) = (0.0, 1.0, Curve::fade("steps"));
    let q = s.add_preset("Steps", PresetBody::Sequence(q), None).unwrap();
    let mut e = Engine::new(std::sync::Arc::new(s));
    let at = |e: &mut Engine, t: f64| e.tick(t)[&1][0] as f64 / 255.0;
    e.activate(id, 0.0, None);
    assert!((at(&mut e, 0.75) - 0.5).abs() < 0.01);
    assert_eq!(at(&mut e, 1.6), 1.0);
    e.deactivate(id, 10.0, None);
    assert!((at(&mut e, 11.0) - 0.75).abs() < 0.02);
    assert_eq!(at(&mut e, 12.1), 0.0);
    e.activate_preset(q, 20.0, 0.0);
    assert!((at(&mut e, 20.6) - 0.5).abs() < 0.01);
}

fn set(s: &mut Show, cue: Uuid, m: Modifier, v: f64) -> Uuid {
    let of = &mut s.cues.get_mut(&cue).unwrap().modifiers;
    of.values.insert(m, v);
    of.id
}

#[test]
fn modifiers_change_what_a_cue_gives() {
    let mut s = show();
    let a = add(&mut s, 10, look(&[dim(0.5), (Prop::Pan, Value::Num(-90.0)), (Prop::Color, Value::Rgb([1.0, 0.0, 0.0]))]), 5, None, 2.0);
    let of = set(&mut s, a, Modifier::Dimmer, 1.0);
    let mut p = lichtwerk_core::Page::new("P".into());
    p.cues.push(a);
    p.frames.push(Frame { name: "F".into(), cues: vec![a], rect: [0.0; 4], priority: 5, modifiers: Modifiers::default() });
    let frame = p.frames[0].modifiers.id;
    s.pages.push(p);
    let mut e = Engine::new(Arc::new(s));
    // Half the fade time, then the look itself.
    e.set_modifier(of, Modifier::FadeTime, Some(0.5));
    e.activate(a, 0.0, None);
    assert_eq!(dmx(&mut e, 0.5)[0], 63);
    let now = |e: &mut Engine, p: Prop| {
        e.tick(2.0);
        e.resolved()[&FIX][0][&p].clone()
    };
    e.set_modifier(of, Modifier::Dimmer, Some(1.5));
    assert_eq!(now(&mut e, Prop::Dimmer), Value::Num(0.75));
    // Frame and cue together; never brighter than full.
    e.set_modifier(frame, Modifier::Dimmer, Some(0.5));
    assert_eq!(now(&mut e, Prop::Dimmer), Value::Num(0.375));
    e.set_modifier(frame, Modifier::Dimmer, Some(2.0));
    assert_eq!(now(&mut e, Prop::Dimmer), Value::Num(1.0));
    e.set_modifier(of, Modifier::PanAngle, Some(50.0));
    e.set_modifier(frame, Modifier::PanAngle, Some(-20.0));
    assert_eq!(now(&mut e, Prop::Pan), Value::Num(-60.0));
    e.set_modifier(frame, Modifier::Hue, Some(120.0));
    let Value::Rgb(c) = now(&mut e, Prop::Color) else { panic!() };
    assert!(c[1] > 0.999 && c[0] < 0.001, "{c:?}");
    // Back to where it starts.
    for m in [Modifier::Dimmer, Modifier::PanAngle] {
        e.set_modifier(of, m, None);
        e.set_modifier(frame, m, None);
    }
    assert_eq!(now(&mut e, Prop::Dimmer), Value::Num(0.5));
    assert_eq!(now(&mut e, Prop::Pan), Value::Num(-90.0));
}

#[test]
fn speed_changes_without_a_jump() {
    let mut s = show();
    for (n, v) in [(1, 0.0), (2, 1.0)] {
        add(&mut s, n, look(&[dim(v)]), 5, None, 0.0);
    }
    let step = |n: u128| Step { preset: Uuid::from_u128(n), hold: None, fade: None, beats: 1.0, fade_curve: None };
    // Ten seconds up, in a straight line.
    let body = PresetBody::Sequence(Sequence {
        steps: vec![step(1), step(2)], hold: 0.0, fade: 10.0, time_scale: 1.0, beat_multiplier: None, repeat: 1, freeze_at_end: true,
        reversed: false, autoreverse: false, random: false, smooth_moves: false, even_speed: false, fade_curve: None, fade_parts: vec![],
    });
    let q = add(&mut s, 3, body, 5, None, 0.0);
    let of = set(&mut s, q, Modifier::Speed, 1.0);
    let mut e = Engine::new(Arc::new(s));
    e.activate(q, 0.0, None);
    let level = |e: &mut Engine, now: f64| {
        e.tick(now);
        e.resolved()[&FIX][0][&Prop::Dimmer].num().unwrap()
    };
    let near = |a: f64, b: f64| assert!((a - b).abs() < 1e-9, "{a} {b}");
    near(level(&mut e, 2.0), 0.2);
    assert_eq!(e.sequences_end(q), Some(20.0));
    e.set_modifier(of, Modifier::Speed, Some(2.0));
    near(level(&mut e, 2.0), 0.2);
    near(level(&mut e, 3.0), 0.4);
    // Nothing moves at 0, and it goes on from there.
    e.set_modifier(of, Modifier::Speed, Some(0.0));
    near(level(&mut e, 100.0), 0.4);
    e.set_modifier(of, Modifier::Speed, None);
    near(level(&mut e, 101.0), 0.5);
    near(e.sequences_end(q).unwrap(), 116.0);
}

#[test]
fn speed_acts_only_on_what_it_should() {
    let mut s = show();
    let a = add(&mut s, 10, look(&[(Prop::StrobeSpeed, Value::Num(4.0)), (Prop::Other("goboRotationSpeed1".into()), Value::Num(1.0))]), 5, None, 0.0);
    set(&mut s, a, Modifier::Speed, 2.0);
    s.cues.get_mut(&a).unwrap().modifiers.speeds = Some(["goboRotationSpeed".to_string()].into());
    let saved = serde_json::to_string(&s).unwrap();
    let back: Show = serde_json::from_str(&saved).unwrap();
    assert_eq!(back.cues[&a].modifiers, s.cues[&a].modifiers);
    let mut e = Engine::new(Arc::new(back));
    e.activate(a, 0.0, None);
    e.tick(0.0);
    let p = &e.resolved()[&FIX][0];
    assert_eq!(p[&Prop::StrobeSpeed], Value::Num(4.0));
    assert_eq!(p[&Prop::Other("goboRotationSpeed1".into())], Value::Num(2.0));
}

#[test]
fn crossfade_with_a_slider() {
    let mut s = show();
    let a = add(&mut s, 10, look(&[dim(1.0)]), 5, Some(1), 4.0);
    let b = add(&mut s, 11, look(&[dim(0.2)]), 5, Some(1), 4.0);
    let c = add(&mut s, 12, look(&[dim(0.6)]), 5, Some(1), 4.0);
    let mut e = Engine::new(Arc::new(s));
    e.activate(a, 0.0, Some(0.0));
    assert!(e.crossfade(a, b, 1.0));
    e.crossfade_to(0.5, 1.0);
    // Time does nothing, however long the hand waits.
    for t in [1.0, 5.0, 500.0] {
        assert_eq!(dmx(&mut e, t)[0], 153, "{t}");
    }
    // All the way back: as if nothing had happened.
    e.crossfade_to(0.0, 501.0);
    assert_eq!((dmx(&mut e, 501.0)[0], e.active_cues(), e.crossfading()), (255, vec![a], None));
    // Through to the end.
    assert!(e.crossfade(a, b, 502.0));
    e.crossfade_to(0.9, 502.0);
    e.crossfade_to(1.0, 502.1);
    assert_eq!((dmx(&mut e, 502.1)[0], e.active_cues(), e.crossfading()), (51, vec![b], None));
    // Another cue takes over half way, and goes on from there in its own time.
    assert!(e.crossfade(b, a, 510.0));
    e.crossfade_to(0.5, 510.0);
    let before = dmx(&mut e, 510.0)[0];
    e.activate(c, 510.0, Some(2.0));
    assert_eq!((dmx(&mut e, 510.0)[0], e.crossfading()), (before, None));
    assert_eq!((dmx(&mut e, 512.1)[0], e.active_cues()), (153, vec![c]));
    // Switched off half way: nothing stays behind.
    assert!(e.crossfade(c, a, 520.0));
    e.crossfade_to(0.5, 520.0);
    e.deactivate(a, 520.0, Some(1.0));
    dmx(&mut e, 520.0);
    assert_eq!(dmx(&mut e, 521.5)[0], 0);
    assert!(!e.crossfade(a, a, 522.0) && !e.crossfade(a, b, 522.0), "nothing to fade from");
}
