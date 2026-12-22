//! MIDI in and out, and cuelists that run by themselves.

use lichtwerk_core::{midi::*, *};
use lichtwerk_live::{midi::{self, Midi}, Command, Live, Place};
use std::{sync::{Arc, Mutex}, time::{Duration, Instant}};
use uuid::Uuid;

/// Buttons A and B on page One, C on page Two, and a cuelist of three on Two.
fn show() -> (Show, Vec<Uuid>) {
    let mut s = Show::default();
    s.add_page("One");
    s.add_page("Two");
    let mut ids: Vec<Uuid> = [(0, "A"), (0, "B"), (1, "C")].iter().map(|(p, n)| s.add_button(*p, n, vec![], None).unwrap()).collect();
    ids.extend(["L1", "L2", "L3"].map(|n| s.add_to_cuelist(1, None, n, vec![]).unwrap()));
    for c in s.cues.values_mut() {
        (c.fade_in, c.fade_out) = (0.0, 0.0);
    }
    (s, ids)
}

fn note(channel: u8, note: u8) -> Control {
    Control::Note { channel, note }
}

fn bind(s: &mut Show, control: Control, action: Action) {
    s.midi.push(Binding { input: None, control, steps: false, feedback: true, action });
}

fn wait(what: &str, secs: f64, mut ok: impl FnMut() -> bool) {
    let start = Instant::now();
    while !ok() {
        assert!(start.elapsed().as_secs_f64() < secs, "{what} did not happen");
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn live_triggers_from_ableton() {
    let (mut s, id) = show();
    // Both pages use the same note, as Lightkey does.
    bind(&mut s, note(16, 0), Action::Cue { cue: id[0], how: How::Hold });
    bind(&mut s, note(16, 0), Action::Cue { cue: id[2], how: How::Hold });
    bind(&mut s, note(16, 1), Action::Cue { cue: id[4], how: How::On });
    bind(&mut s, Control::Program { channel: 16, program: 1 }, Action::Page { page: "Two".into() });
    bind(&mut s, Control::Cc { channel: 16, cc: 1, value: Some(5) }, Action::CuesOff);
    let (live, _) = Live::start(Arc::new(s));
    let m = Midi::new(live.clone());
    let on = || live.read(|e| e.active_cues());
    m.receive("Any", &[0x9f, 0, 100]);
    assert_eq!(on(), [id[0]]);
    // The clip is still on when the page changes. Its end must reach the old page.
    m.receive("Any", &[0xcf, 1]);
    assert_eq!((live.page(), on().len()), (1, 0));
    m.receive("Any", &[0x8f, 0, 0]);
    m.receive("Any", &[0x9f, 0, 100]);
    assert_eq!(on(), [id[2]]);
    live.apply(Command::Page { page: "One".into(), fade: None }).unwrap();
    assert!(!on().contains(&id[0]), "the ended clip must not come back");
    live.apply(Command::Page { page: "Two".into(), fade: None }).unwrap();
    m.receive("Any", &[0x9f, 0, 0]);
    // A cuelist cue stays when its clip ends.
    m.receive("Any", &[0x9f, 1, 100]);
    m.receive("Any", &[0x8f, 1, 0]);
    assert_eq!(on(), [id[4]]);
    m.receive("Any", &[0xbf, 1, 4]);
    assert_eq!(on(), [id[4]]);
    m.receive("Any", &[0xbf, 1, 5]);
    assert!(on().is_empty());
    live.stop();
}

#[test]
fn faders_buttons_and_endless_knobs() {
    let (mut s, id) = show();
    let cc = |cc| Control::Cc { channel: 1, cc, value: None };
    bind(&mut s, cc(7), Action::Master);
    bind(&mut s, cc(8), Action::CueLevel { cue: id[0] });
    bind(&mut s, cc(9), Action::Cue { cue: id[1], how: How::Toggle });
    bind(&mut s, cc(10), Action::Master);
    s.midi[3].steps = true;
    s.set_button(0, id[0], true).unwrap();
    let (live, _) = Live::start(Arc::new(s));
    let m = Midi::new(live.clone());
    m.receive("X", &[0xb0, 7, 0]);
    assert_eq!(live.read(|e| e.master), 0.0);
    m.receive("X", &[0xb0, 10, 5]);
    m.receive("X", &[0xb0, 10, 127]);
    assert!((live.read(|e| e.master) - 0.04).abs() < 1e-9);
    m.receive("X", &[0xb0, 8, 127]);
    assert_eq!(live.read(|e| e.cue_level(id[0])), Some(1.0));
    m.receive("X", &[0xb0, 8, 0]);
    assert_eq!(live.read(|e| e.cue_level(id[0])), None);
    // A knob on a button switches once per way up.
    for v in [10, 70, 90, 127, 80, 20, 100] {
        m.receive("X", &[0xb0, 9, v]);
    }
    assert!(live.read(|e| e.active_cues().is_empty()));
    live.stop();
}

#[test]
fn learning() {
    let (s, id) = show();
    let (live, _) = Live::start(Arc::new(s));
    let m = Midi::new(live.clone());
    let learn = |messages: &[[u8; 3]]| {
        m.learn(true);
        messages.iter().for_each(|b| m.receive("Pad", b));
        assert!(m.learned().is_none(), "too early to tell");
        let mut l = None;
        wait("learning", 1.0, || { l = m.learned(); l.is_some() });
        l.unwrap()
    };
    // The release of the last button does not count.
    let button = learn(&[[0x80, 9, 0], [0x90, 36, 90], [0x80, 36, 0]]);
    assert_eq!((button.control, button.fader), (note(1, 36), false));
    let fader = learn(&[[0xb0, 7, 3], [0xb0, 7, 4]]);
    assert!(fader.fader);
    assert!(!learn(&[[0xb0, 20, 127], [0xb0, 20, 0]]).fader);
    let show = live.show();
    let cue = Action::Cue { cue: id[0], how: How::Toggle };
    assert_eq!(midi::binding(&show, cue.clone(), fader.clone()).unwrap().action, Action::CueLevel { cue: id[0] });
    assert_eq!(midi::binding(&show, Action::CueLevel { cue: id[0] }, button.clone()).unwrap().action, cue);
    assert!(midi::binding(&show, Action::Master, button).is_err());
    assert!(midi::binding(&show, Action::Tap, fader).is_err());
    live.stop();
}

#[test]
fn follows_midi_clock() {
    let (mut s, _) = show();
    s.midi_clock = true;
    let (live, _) = Live::start(Arc::new(s));
    let m = Midi::new(live.clone());
    // 150 bpm, for two and a half beats.
    let start = Instant::now();
    m.receive("DAW", &[0xfa]);
    for i in 0..60 {
        let at = Duration::from_secs_f64(i as f64 * 0.4 / 24.0);
        std::thread::sleep(at.saturating_sub(start.elapsed()));
        m.receive("DAW", &[0xf8]);
        m.receive("Other", &[0xf8]);
    }
    let bpm = live.read(|e| e.bpm);
    assert!((bpm - 150.0).abs() < 4.0, "{bpm}");
    assert!(m.status().clock.is_some());
    live.stop();
}

#[test]
fn cuelist_moves_on() {
    let (mut s, id) = show();
    let list = [id[3], id[4], id[5]];
    s.cues.get_mut(&list[0]).unwrap().hold = Some(0.2);
    s.cues.get_mut(&list[1]).unwrap().skip = true;
    let (live, _) = Live::start(Arc::new(s));
    let on = || live.read(|e| e.active_cues());
    assert!(live.apply(Command::RunCuelist { on: None }).is_err());
    live.apply(Command::Page { page: "Two".into(), fade: None }).unwrap();
    live.apply(Command::RunCuelist { on: Some(true) }).unwrap();
    assert_eq!(on(), [list[0]]);
    wait("the list to run", 1.0, || live.cuelist().is_some());
    live.apply(Command::PauseCuelist { on: None }).unwrap();
    std::thread::sleep(Duration::from_millis(350));
    assert_eq!(on(), [list[0]], "paused");
    live.apply(Command::PauseCuelist { on: None }).unwrap();
    wait("the third cue, past the skipped one", 1.0, || on() == [list[2]]);
    // No hold time: it stays. Behind the last cue the list ends.
    std::thread::sleep(Duration::from_millis(100));
    assert_eq!(on(), [list[2]]);
    live.apply(Command::Go { page: None, back: false, fade: None }).unwrap();
    assert!(on().is_empty());
    live.edit("Loop", |s| { s.pages[1].loops = true; Ok(()) }).unwrap();
    live.apply(Command::Activate { cue: "L3".into(), fade: None }).unwrap();
    live.apply(Command::Go { page: None, back: false, fade: None }).unwrap();
    assert_eq!(on(), [list[0]]);
    wait("round again", 1.0, || on() == [list[2]]);
    live.stop();
}

#[test]
fn leaving_a_cue_takes_its_own_fade_time() {
    let (mut s, id) = show();
    s.cues.get_mut(&id[3]).unwrap().fade_out = 5.0;
    let (live, _) = Live::start(Arc::new(s));
    live.apply(Command::Page { page: "Two".into(), fade: None }).unwrap();
    live.apply(Command::RunCuelist { on: None }).unwrap();
    live.apply(Command::Go { page: None, back: false, fade: None }).unwrap();
    let left = live.read(|e| e.fade_end(id[4]).unwrap()) - live.now();
    assert!((4.5..=5.0).contains(&left), "{left}");
    live.stop();
}

#[test]
fn a_cue_ends_with_its_sequence() {
    let (mut s, id) = show();
    let step = Step { preset: Uuid::nil(), hold: None, fade: None, beats: 1.0, fade_curve: None };
    let seq = Sequence {
        steps: vec![step.clone(), step], hold: 0.1, fade: 0.0, time_scale: 1.0, beat_multiplier: None, repeat: 2,
        reversed: false, autoreverse: false, random: false, freeze_at_end: false, smooth_moves: false, even_speed: false, fade_curve: None, fade_parts: vec![],
    };
    let p = Uuid::new_v4();
    s.presets.insert(p, Preset { name: "S".into(), body: PresetBody::Sequence(seq) });
    s.cues.get_mut(&id[3]).unwrap().presets.push(p);
    let (live, _) = Live::start(Arc::new(s));
    live.apply(Command::Page { page: "Two".into(), fade: None }).unwrap();
    let start = Instant::now();
    live.apply(Command::RunCuelist { on: None }).unwrap();
    wait("the next cue", 2.0, || live.read(|e| e.active_cues()) == [id[4]]);
    assert!((0.38..0.6).contains(&start.elapsed().as_secs_f64()), "{:?}", start.elapsed());
    live.stop();
}

/// Through the system's real MIDI, with a pretend controller.
#[cfg(unix)]
#[test]
fn over_real_ports() {
    use midir::{os::unix::{VirtualInput, VirtualOutput}, MidiInput, MidiOutput};
    let (s, _) = show();
    let (live, _) = Live::start(Arc::new(s));
    let name = format!("Pretend Pad {}", std::process::id());
    let got: Arc<Mutex<Vec<Vec<u8>>>> = Arc::default();
    let g = got.clone();
    // Machines without MIDI (build servers) cannot run this.
    let Some(mut keys) = MidiOutput::new("test").ok().and_then(|o| o.create_virtual(&name).ok()) else { return };
    let _lights = MidiInput::new("test").unwrap().create_virtual(&name, move |_, b, _| g.lock().unwrap().push(b.to_vec()), ()).unwrap();
    let m = Midi::serve(live.clone());
    wait("the controller to be found", 5.0, || m.status().inputs.contains(&name));
    m.learn(true);
    keys.send(&[0x90, 40, 127]).unwrap();
    keys.send(&[0x80, 40, 0]).unwrap();
    let mut l = None;
    wait("learning", 2.0, || { l = m.learned(); l.is_some() });
    let l = l.unwrap();
    assert_eq!((l.input.as_str(), l.control), (name.as_str(), note(1, 40)));
    let cue = live.new_cue(0, "New", Some(vec![]), Place::Button(None)).unwrap();
    live.edit("Assign", |s| {
        let b = midi::binding(s, Action::Cue { cue, how: How::Toggle }, l)?;
        s.bind(b);
        Ok(())
    }).unwrap();
    keys.send(&[0x90, 40, 127]).unwrap();
    wait("the cue", 1.0, || live.read(|e| e.active_cues()) == [cue]);
    wait("the light on the pad", 1.0, || got.lock().unwrap().contains(&vec![0x90, 40, 127]));
    live.stop();
    wait("the pad to go dark", 1.0, || got.lock().unwrap().last() == Some(&vec![0x90, 40, 0]));
}

#[test]
fn a_knob_for_a_modifier() {
    let (mut s, id) = show();
    let of = {
        let m = &mut s.cues.get_mut(&id[0]).unwrap().modifiers;
        m.values.insert(Modifier::Speed, 1.0);
        m.id
    };
    let knob = Control::Cc { channel: 1, cc: 20, value: None };
    bind(&mut s, knob, Action::Modifier { of, modifier: Modifier::Speed });
    let (live, _) = Live::start(Arc::new(s));
    let m = Midi::new(live.clone());
    let speed = || live.read(|e| e.modifier(&e.show().cues[&id[0]].modifiers, Modifier::Speed));
    m.receive("Any", &[0xb0, 20, 127]);
    assert_eq!(speed(), 2.0);
    m.receive("Any", &[0xb0, 20, 0]);
    assert_eq!(speed(), 0.0);
    // The control goes with the slider.
    live.edit("x", |s| s.set_modifiers(Modifiers { id: of, ..Default::default() })).unwrap();
    assert!(live.show().midi.is_empty());
    live.stop();
}

#[test]
fn a_fader_to_crossfade() {
    let (mut s, id) = show();
    let fader = Control::Cc { channel: 1, cc: 21, value: None };
    bind(&mut s, fader, Action::Crossfade);
    let list = s.pages.iter().position(|p| p.cuelist.contains(&id[4])).unwrap();
    s.add_to_cuelist(list, None, "Next", vec![]).unwrap();
    let page = s.pages[list].name.clone();
    let (live, _) = Live::start(Arc::new(s));
    live.apply(Command::Page { page, fade: None }).unwrap();
    live.apply(Command::Activate { cue: id[4].to_string(), fade: Some(0.0) }).unwrap();
    let m = Midi::new(live.clone());
    let to = |v: u8| m.receive("Any", &[0xb0, 21, v]);
    let on = || live.read(|e| e.active_cues());
    // The fader stands at the top while ours is at the bottom. It must not
    // throw the lights over when it is touched.
    for v in [70, 90, 120, 127] {
        to(v);
        assert_eq!(on(), [id[4]], "{v}");
    }
    assert_eq!(live.crossfader(), 1.0);
    to(110);
    assert_ne!(on(), [id[4]]);
    assert!(live.read(|e| e.crossfading()).is_some_and(|x| x < 0.2));
    for v in [60, 20, 0] {
        to(v);
    }
    assert_eq!((live.crossfader(), live.read(|e| e.crossfading())), (0.0, None));
    live.stop();
}
