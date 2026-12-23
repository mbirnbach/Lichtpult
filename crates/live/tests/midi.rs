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
    s.midi.push(Binding::new(None, control, action));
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
    let mut sent = vec![];
    for i in 0..60 {
        let at = Duration::from_secs_f64(i as f64 * 0.4 / 24.0);
        std::thread::sleep(at.saturating_sub(start.elapsed()));
        sent.push(start.elapsed().as_secs_f64());
        m.receive("DAW", &[0xf8]);
        m.receive("Other", &[0xf8]);
    }
    let bpm = live.read(|e| e.bpm);
    // A busy computer sends the clock slower than asked, so what counts is how fast it was.
    let real = 60.0 * 2.0 / (sent[48] - sent[0]);
    assert!((bpm - real).abs() < 4.0, "{bpm}, not {real}");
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
    assert!(live.apply(Command::RunCuelist { page: None, on: None }).is_err());
    live.apply(Command::Page { page: "Two".into(), fade: None }).unwrap();
    live.apply(Command::RunCuelist { page: None, on: Some(true) }).unwrap();
    assert_eq!(on(), [list[0]]);
    wait("the list to run", 1.0, || live.cuelist().is_some());
    live.apply(Command::PauseCuelist { page: None, on: None }).unwrap();
    std::thread::sleep(Duration::from_millis(350));
    assert_eq!(on(), [list[0]], "paused");
    live.apply(Command::PauseCuelist { page: None, on: None }).unwrap();
    wait("the third cue, past the skipped one", 1.0, || on() == [list[2]]);
    // No hold time: it stays. Behind the last cue the list ends.
    live.settle(Duration::from_millis(100));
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
    live.apply(Command::RunCuelist { page: None, on: None }).unwrap();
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
        steps: vec![step.clone(), step], hold: 0.3, fade: 0.0, time_scale: 1.0, beat_multiplier: None, repeat: 2,
        reversed: false, autoreverse: false, random: false, freeze_at_end: false, smooth_moves: false, even_speed: false, fade_curve: None, fade_parts: vec![],
    };
    let p = Uuid::new_v4();
    s.presets.insert(p, Preset { name: "S".into(), body: PresetBody::Sequence(seq) });
    s.cues.get_mut(&id[3]).unwrap().presets.push(p);
    let (live, _) = Live::start(Arc::new(s));
    live.apply(Command::Page { page: "Two".into(), fade: None }).unwrap();
    let start = Instant::now();
    live.apply(Command::RunCuelist { page: None, on: None }).unwrap();
    wait("the next cue", 4.0, || live.read(|e| e.active_cues()) == [id[4]]);
    // Two rounds of 0.6 seconds, not one or three.
    assert!((1.18..1.75).contains(&start.elapsed().as_secs_f64()), "{:?}", start.elapsed());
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

fn cc(cc: u8) -> Control {
    Control::Cc { channel: 1, cc, value: None }
}

#[test]
fn a_shift_button_gives_controls_a_second_job() {
    let (mut s, id) = show();
    bind(&mut s, cc(80), Action::Shift);
    bind(&mut s, note(1, 1), Action::Cue { cue: id[0], how: How::Hold });
    bind(&mut s, note(1, 1), Action::Cue { cue: id[1], how: How::Hold });
    bind(&mut s, note(1, 2), Action::Blackout);
    bind(&mut s, cc(7), Action::Master);
    bind(&mut s, cc(7), Action::Tempo { low: 60.0, high: 180.0 });
    s.midi[2].shift = true;
    s.midi[5].shift = true;
    let (live, _) = Live::start(Arc::new(s));
    let m = Midi::new(live.clone());
    let on = || live.read(|e| e.active_cues());
    let shift = |v| m.receive("Pad", &[0xb0, 80, v]);
    m.receive("Pad", &[0x90, 1, 100]);
    assert_eq!(on(), [id[0]]);
    // What went down without Shift comes up without it.
    shift(127);
    m.receive("Pad", &[0x80, 1, 0]);
    assert!(on().is_empty());
    m.receive("Pad", &[0x90, 1, 100]);
    assert_eq!(on(), [id[1]]);
    m.receive("Pad", &[0xb0, 7, 127]);
    assert_eq!(live.read(|e| (e.master, e.bpm)), (1.0, 180.0));
    // Another controller has a Shift button of its own.
    m.receive("Other", &[0xb0, 7, 0]);
    assert_eq!(live.read(|e| (e.master, e.bpm)), (0.0, 180.0));
    // A button with one job does it either way.
    m.receive("Pad", &[0x90, 2, 100]);
    assert!(live.read(|e| e.blackout));
    shift(0);
    m.receive("Pad", &[0x80, 1, 0]);
    assert!(on().is_empty());
    m.receive("Pad", &[0xb0, 7, 127]);
    assert_eq!(live.read(|e| e.master), 1.0);

    // Learning notices Shift, and does not take its button for the answer.
    m.learn(true);
    shift(127);
    assert!(m.learned().is_none());
    m.receive("Pad", &[0x90, 9, 100]);
    std::thread::sleep(Duration::from_millis(400));
    let l = m.learned().unwrap();
    assert!(l.shift && l.control == note(1, 9));
    let b = midi::binding(&live.show(), Action::Tap, l.clone()).unwrap();
    assert!(b.shift);
    let program = midi::Learned { control: Control::Program { channel: 1, program: 1 }, ..l };
    assert!(midi::binding(&live.show(), Action::Shift, program).is_err());
    live.stop();
}

#[test]
fn fine_inverted_and_latching_controls() {
    let (mut s, id) = show();
    bind(&mut s, cc(7), Action::Master);
    bind(&mut s, cc(20), Action::Cue { cue: id[0], how: How::Toggle });
    bind(&mut s, cc(21), Action::Tempo { low: 60.0, high: 160.0 });
    bind(&mut s, Control::Cc { channel: 1, cc: 22, value: Some(5) }, Action::Cue { cue: id[1], how: How::Hold });
    s.midi[0].fine = true;
    s.midi[0].inverted = true;
    s.midi[1].latch = true;
    s.midi[2].steps = true;
    s.midi[2].speed = 5.0;
    let (live, _) = Live::start(Arc::new(s));
    let m = Midi::new(live.clone());
    let master = || live.read(|e| e.master);
    // Small steps mean nothing before the large ones.
    m.receive("X", &[0xb0, 39, 1]);
    assert_eq!(master(), 1.0);
    m.receive("X", &[0xb0, 7, 64]);
    m.receive("X", &[0xb0, 39, 1]);
    assert!((master() - (1.0 - 8193.0 / 16383.0)).abs() < 1e-9);
    m.receive("X", &[0xb0, 7, 127]);
    m.receive("X", &[0xb0, 39, 127]);
    assert_eq!(master(), 0.0);
    let on = || live.read(|e| e.active_cues());
    m.receive("X", &[0xb0, 20, 127]);
    assert_eq!(on(), [id[0]]);
    m.receive("X", &[0xb0, 20, 0]);
    assert!(on().is_empty(), "the second press sends the other message");
    live.apply(Command::Tempo { bpm: 100.0 }).unwrap();
    m.receive("X", &[0xb0, 21, 1]);
    assert_eq!(live.read(|e| e.bpm), 105.0);
    m.receive("X", &[0xb0, 21, 126]);
    assert_eq!(live.read(|e| e.bpm), 95.0);
    // One value of a control is a button, any other lets go.
    m.receive("X", &[0xb0, 22, 5]);
    assert_eq!(on(), [id[1]]);
    m.receive("X", &[0xb0, 22, 0]);
    assert!(on().is_empty());
    live.stop();

    let b = Binding { fine: true, ..Binding::new(None, cc(7), Action::Master) };
    assert_eq!(b.show(1.0), [vec![0xb0, 7, 127], vec![0xb0, 39, 127]]);
    assert_eq!(Binding { inverted: true, ..b }.show(1.0), [vec![0xb0, 7, 0], vec![0xb0, 39, 0]]);
}

#[test]
fn learns_faders_with_small_steps() {
    let (live, _) = Live::start(Arc::new(show().0));
    let m = Midi::new(live.clone());
    for messages in [[[0xb0u8, 7, 3], [0xb0, 39, 90], [0xb0, 7, 4]], [[0xb0, 39, 90], [0xb0, 7, 4], [0xb0, 39, 9]]] {
        m.learn(true);
        messages.iter().for_each(|b| m.receive("Pad", b));
        std::thread::sleep(Duration::from_millis(400));
        let l = m.learned().unwrap();
        assert_eq!((l.control, l.fine, l.fader, l.shift), (cc(7), true, true, false));
    }
    live.stop();
}

#[test]
fn buttons_for_frames_pages_tempo_and_selection() {
    let (mut s, id) = show();
    let frame = s.add_frame(0, "Colours", &id[..2]).unwrap();
    let frame = s.pages[0].frames[frame].modifiers.id;
    for c in [id[0], id[2]] {
        s.cues.get_mut(&c).unwrap().modifiers.values.insert(Modifier::Dimmer, 0.5);
    }
    let of = s.cues[&id[0]].modifiers.id;
    let start = |start| Action::ResetModifier { of: Some(of), modifier: Modifier::Dimmer, start };
    let jobs = [
        Action::FrameStep { frame, back: false }, Action::FrameStep { frame, back: true }, Action::FrameOff { frame },
        Action::PageStep { back: false }, Action::DoubleTempo, Action::HalfTempo, start(false), start(true),
        Action::ResetModifier { of: None, modifier: Modifier::Dimmer, start: false },
    ];
    for (i, j) in jobs.into_iter().enumerate() {
        bind(&mut s, note(1, i as u8), j);
    }
    bind(&mut s, cc(1), Action::Everywhere { modifier: Modifier::Dimmer });
    let (live, _) = Live::start(Arc::new(s));
    let m = Midi::new(live.clone());
    let hit = |n: u8| m.receive("X", &[0x90, n, 100]);
    let on = || live.read(|e| e.active_cues());
    for want in [0, 1, 0] {
        hit(0);
        assert_eq!(on(), [id[want]]);
    }
    hit(1);
    assert_eq!(on(), [id[1]]);
    hit(2);
    assert!(on().is_empty());
    live.apply(Command::Tempo { bpm: 100.0 }).unwrap();
    hit(4);
    assert_eq!(live.read(|e| e.bpm), 200.0);
    hit(5);
    assert_eq!(live.read(|e| e.bpm), 100.0);

    let show = live.show();
    let at = |c: usize| live.read(|e| e.modifier(&show.cues[&id[c]].modifiers, Modifier::Dimmer));
    m.receive("X", &[0xb0, 1, 0]);
    assert_eq!((at(0), at(2)), (0.0, 0.5), "only the page on show");
    hit(7);
    assert_eq!(at(0), 0.5);
    hit(6);
    assert_eq!(at(0), 1.0);
    hit(3);
    assert_eq!(live.page(), 1);
    hit(8);
    assert_eq!(at(2), 1.0);
    hit(3);
    assert_eq!(live.page(), 0);
    live.stop();
}

#[test]
fn clips_bring_their_page_and_end_only_themselves() {
    let (mut s, id) = show();
    let clip = |note, velocity| Control::Clip { channel: 16, note, velocity };
    bind(&mut s, clip(5, 100), Action::Cue { cue: id[0], how: How::Hold });
    bind(&mut s, clip(5, 99), Action::Cue { cue: id[1], how: How::Hold });
    bind(&mut s, clip(6, 100), Action::Cue { cue: id[3], how: How::On });
    let (live, _) = Live::start(Arc::new(s));
    let m = Midi::new(live.clone());
    let on = || live.read(|e| e.active_cues());
    live.apply(Command::Activate { cue: "A".into(), fade: None }).unwrap();
    m.receive("Live", &[0x9f, 5, 99]);
    assert_eq!(on(), [id[0], id[1]]);
    m.receive("Live", &[0x8f, 5, 0]);
    assert_eq!(on(), [id[0]], "the other cue on this note was switched on by hand");
    m.receive("Live", &[0x9f, 5, 50]);
    m.receive("Live", &[0x8f, 5, 0]);
    assert_eq!(on(), [id[0]]);
    m.receive("Live", &[0x9f, 6, 100]);
    m.receive("Live", &[0x8f, 6, 0]);
    assert_eq!((live.page(), on()), (1, vec![id[3]]));
    live.stop();
}

/// Two pages at once, as with a second window.
#[test]
fn pages_side_by_side() {
    let (mut s, id) = show();
    bind(&mut s, note(1, 5), Action::Cue { cue: id[2], how: How::Toggle });
    let two = s.pages.iter().position(|p| p.name == "Two").unwrap();
    let (live, _) = Live::start(Arc::new(s));
    let m = Midi::new(live.clone());
    let on = || live.read(|e| e.active_cues().into_iter().collect::<std::collections::BTreeSet<_>>());
    let cue = |i: usize| id[i].to_string();
    let run = |page: &str, on| live.apply(Command::RunCuelist { page: Some(page.into()), on });
    live.apply(Command::Activate { cue: cue(0), fade: None }).unwrap();
    live.apply(Command::Activate { cue: cue(2), fade: None }).unwrap();
    assert_eq!(on(), [id[0]].into(), "page Two is not on show");
    assert!(run("Two", None).unwrap_err().contains("first"));
    live.show_also(vec![two], None);
    assert_eq!((live.page(), live.pages(), on()), (0, vec![0, two], [id[0], id[2]].into()));
    m.receive("Any", &[0x90, 5, 100]);
    assert_eq!(on(), [id[0]].into(), "controllers reach the second page");
    // Its list runs without the main window going there.
    run("two", Some(true)).unwrap();
    wait("the list to run", 1.0, || live.cuelist_of(two).is_some());
    assert!(live.cuelist().is_none());
    live.apply(Command::PauseCuelist { page: Some("Two".into()), on: None }).unwrap();
    assert!(live.cuelist_of(two).unwrap().paused);
    live.settle(Duration::from_millis(80));
    assert!(live.cuelist_of(two).unwrap().paused, "it stays so");
    let state = live.state_json();
    assert_eq!((&state["page"], &state["other_pages_on_show"]), (&serde_json::json!("One"), &serde_json::json!(["Two"])));
    // The window shows the page still, also when the main one comes and goes.
    let before = on();
    live.apply(Command::Page { page: "Two".into(), fade: None }).unwrap();
    assert!(!on().contains(&id[0]));
    live.apply(Command::Page { page: "One".into(), fade: None }).unwrap();
    assert_eq!(on(), before);
    // It follows its page when another is removed, and undo leads back.
    live.edit("Delete page", |s| s.remove_page(0)).unwrap();
    assert_eq!(live.pages(), [two - 1, two - 1]);
    live.undo(false).unwrap();
    assert_eq!(live.pages()[1], two);
    live.show_also(vec![], None);
    assert_eq!(live.pages().len(), 1);
    assert!(live.cuelist_of(two).is_none() || live.page() == two);
    live.stop();
}

/// Time code from another program, through the MIDI system of the computer.
#[test]
#[cfg(unix)]
fn time_code_through_a_port() {
    use midir::{os::unix::VirtualOutput, MidiOutput};
    let name = format!("Time code test {}", std::process::id());
    // Not every computer has a MIDI system.
    let Some(mut song) = MidiOutput::new("test").ok().and_then(|o| o.create_virtual(&name).ok()) else { return };
    let (live, _) = Live::start(Arc::new(show().0));
    let m = Midi::serve(live.clone());
    wait("the port", 10.0, || m.status().inputs.iter().any(|i| i.contains(&name)));
    // 1:02:03 at 25 frames.
    wait("the time", 5.0, || {
        [0, 0, 3, 0, 2, 0, 1, 2].iter().enumerate().for_each(|(i, v)| song.send(&[0xf1, (i as u8) << 4 | v]).unwrap());
        live.timecode().is_some_and(|p| (p.at - 3723.0).abs() < 0.5)
    });
    live.stop();
}

/// Sends time code from a time on, for a while, as a program at 25 frames does.
fn play(m: &Midi, from: f64, secs: f64) {
    let start = Instant::now();
    let first = (from * 25.0).round() as u32;
    for i in 0..(secs * 100.0) as u32 {
        std::thread::sleep(Duration::from_secs_f64(i as f64 / 100.0).saturating_sub(start.elapsed()));
        let frame = first + i / 8 * 2;
        let (f, s, min, h) = (frame % 25, frame / 25 % 60, frame / 1500 % 60, frame / 90000);
        let part = i % 8;
        let v = [f & 15, f >> 4, s & 15, s >> 4, min & 15, min >> 4, h & 15, h >> 4 | 1 << 1][part as usize];
        m.receive("DAW", &[0xf1, (part << 4 | v) as u8]);
    }
}

#[test]
fn cuelists_follow_time_code() {
    let (mut s, ids) = show();
    s.timecode = true;
    for (c, at) in [(3, 3600.0), (4, 3610.0), (5, 3620.0)] {
        s.cues.get_mut(&ids[c]).unwrap().at = Some(at);
    }
    let (live, _) = Live::start(Arc::new(s));
    let m = Midi::new(live.clone());
    let on = |c: usize| live.cues_on().contains(&ids[c]);
    live.apply(Command::Page { page: "Two".into(), fade: Some(0.0) }).unwrap();

    // Before the first cue nothing happens, then it comes on in time.
    play(&m, 3599.5, 0.3);
    assert!(live.cues_on().is_empty());
    play(&m, 3599.8, 0.5);
    assert!(on(3));
    assert!(live.timecode().is_some_and(|p| (p.at - 3600.3).abs() < 0.2));
    // A jump ahead goes past the one in between, and back again.
    play(&m, 3625.0, 0.2);
    assert!(on(5) && !on(3) && !on(4));
    play(&m, 3612.0, 0.2);
    assert!(on(4) && !on(5));
    // Someone steps on by hand. Time code leaves that until the next cue.
    live.apply(Command::Go { page: None, back: false, fade: None }).unwrap();
    play(&m, 3612.2, 0.2);
    assert!(on(5) && !on(4));
    // When the song starts again from there, its cue is back.
    std::thread::sleep(Duration::from_millis(400));
    assert_eq!(live.timecode(), None);
    assert!(on(5), "nothing changes while the song is stopped");
    play(&m, 3613.0, 0.2);
    assert!(on(4));
    // Not without the show wanting it.
    live.edit("", |s| { s.timecode = false; Ok(()) }).unwrap();
    play(&m, 3621.0, 0.2);
    assert!(on(4) && !on(5));
    live.stop();
}
