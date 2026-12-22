//! Music programs: VirtualDJ over OS2L, MIDI that is sent, starting with Link.

use lichtwerk_core::{midi::*, *};
use lichtwerk_live::{mcp, midi::{Midi, OWN_INPUT}, os2l::Os2l, BeatSource, Command, Live};
use serde_json::{json, Value as Json};
use std::{io::{Read, Write}, net::TcpStream, sync::{Arc, Mutex}, time::{Duration, Instant}};
use uuid::Uuid;

/// "Red" on both pages, "Blue" on the first, two cues in the list of the second.
fn show() -> (Show, Vec<Uuid>) {
    let mut s = Show::default();
    s.add_page("One");
    s.add_page("Two");
    let mut ids: Vec<Uuid> = [(0, "Red"), (0, "Blue"), (1, "Green")].iter().map(|(p, n)| s.add_button(*p, n, vec![], None).unwrap()).collect();
    ids.extend(["L1", "L2"].map(|n| s.add_to_cuelist(1, None, n, vec![]).unwrap()));
    s.cues.get_mut(&ids[2]).unwrap().name = "Red".into();
    s.cues.values_mut().for_each(|c| (c.fade_in, c.fade_out) = (0.0, 0.0));
    (s, ids)
}

fn wait(what: &str, mut ok: impl FnMut() -> bool) {
    let start = Instant::now();
    while !ok() {
        assert!(start.elapsed() < Duration::from_secs(4), "{what} did not happen");
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn on(live: &Live, id: Uuid) -> bool {
    live.read(|e| e.active_cues().contains(&id))
}

#[test]
fn virtualdj_over_a_real_connection() {
    let (mut s, id) = show();
    let (live, _) = Live::start(Arc::new(s.clone()));
    let os2l = Os2l::serve(live.clone(), 0);
    std::thread::sleep(Duration::from_millis(150));
    assert_eq!(os2l.status().port, None, "closed until the show asks for it");
    live.edit("", |s| { s.os2l = Os2lFrom::Here; Ok(()) }).unwrap();
    wait("listening", || os2l.status().port.is_some());
    #[cfg(target_os = "macos")]
    assert!(os2l.status().announced);
    let connect = || TcpStream::connect(("127.0.0.1", os2l.status().port.unwrap())).unwrap();
    let mut dj = connect();
    dj.set_read_timeout(Some(Duration::from_millis(100))).unwrap();
    // Messages without a mark between them, one cut in half.
    dj.write_all(br#"{"evt":"btn","name":"blue","state":"on"}{"evt":"beat","change":false,"pos":42,"bpm":126.5}{"evt":"b"#).unwrap();
    wait("Blue", || on(&live, id[1]));
    wait("the beat", || live.read(|e| e.bpm) == 126.5);
    let at = live.read(|e| e.beat(live.now())).rem_euclid(4.0);
    assert!((1.9..2.6).contains(&at), "beat 42 is the third of its bar, not {at}");
    assert_eq!(os2l.status().bpm, Some(126.5));
    // Counted at the end of the turn that read the messages.
    wait("one client", || os2l.status().clients == 1);
    dj.write_all(br#"tn","name":"Blue","state":"off"}"#).unwrap();
    wait("Blue off", || !on(&live, id[1]));
    // What happens elsewhere lights the pads.
    live.apply(Command::Activate { cue: id[1].to_string(), fade: None }).unwrap();
    let mut heard = String::new();
    wait("feedback", || {
        let mut b = [0; 4096];
        if let Ok(n) = dj.read(&mut b) { heard += std::str::from_utf8(&b[..n]).unwrap(); }
        heard.ends_with(r#"{"evt":"feedback","name":"Blue","state":"on"}"#)
    });
    // Nonsense ends one connection, not the others.
    let mut web = connect();
    web.write_all(b"GET / HTTP/1.1\r\n\r\n").unwrap();
    web.set_read_timeout(Some(Duration::from_secs(3))).unwrap();
    assert!(matches!(web.read(&mut [0; 64]), Ok(0) | Err(_)));
    dj.write_all(br#"{"evt":"btn","name":"Blue","state":"off"}"#).unwrap();
    wait("Blue off again", || !on(&live, id[1]));
    // Switched off, it lets go of everything.
    live.edit("", |s| { s.os2l = Os2lFrom::Nobody; Ok(()) }).unwrap();
    wait("closed", || os2l.status().port.is_none());
    s.os2l = Os2lFrom::Here;
    let again: Show = serde_json::from_str(&serde_json::to_string(&s).unwrap()).unwrap();
    assert_eq!(again.os2l, Os2lFrom::Here);
    live.stop();
}

#[test]
fn which_cue_a_button_means() {
    let (s, id) = show();
    let (live, _) = Live::start(Arc::new(s));
    let o = Os2l::new(live.clone());
    let press = |m: Json| {
        o.receive(&m);
        o.status().last.unwrap()
    };
    // Programs that only ever say "on" switch on and off by turns.
    press(json!({ "evt": "btn", "name": "Blue", "state": "on" })).unwrap();
    assert!(on(&live, id[1]));
    press(json!({ "evt": "btn", "name": "Blue", "state": "on" })).unwrap();
    assert!(!on(&live, id[1]));
    // With a page only that one, "-" is the page on show.
    press(json!({ "evt": "btn", "name": "Red", "page": "-", "state": "on" })).unwrap();
    assert!(on(&live, id[0]) && !on(&live, id[2]));
    press(json!({ "evt": "btn", "name": "Red", "page": "one", "state": "off" })).unwrap();
    assert!(!on(&live, id[0]));
    assert!(press(json!({ "evt": "btn", "name": "Blue", "page": "Two", "state": "on" })).unwrap_err().contains("Two"));
    assert!(press(json!({ "evt": "btn", "state": "on" })).is_err());
    // Odd values change nothing.
    let bpm = live.read(|e| e.bpm);
    for m in [json!({ "evt": "beat", "bpm": 0 }), json!({ "evt": "beat", "bpm": "x", "pos": 1 }), json!({ "evt": "cmd", "id": 1, "param": 50 }), json!([1]), json!(null)] {
        o.receive(&m);
    }
    assert_eq!(live.read(|e| e.bpm), bpm);
    // MIDI clock comes first if the show takes it.
    live.edit("", |s| { s.midi_clock = true; Ok(()) }).unwrap();
    o.receive(&json!({ "evt": "beat", "bpm": 99.0, "pos": 1 }));
    assert_eq!(live.read(|e| e.bpm), bpm);
    live.stop();
}

#[test]
fn cues_send_midi() {
    let (mut s, id) = show();
    let note = |note, velocity| Some(Message::Note { channel: 2, note, velocity });
    let cue = |i: usize| Action::Cue { cue: id[i], how: How::Toggle };
    let all = vec![
        Sending { action: cue(0), to: None, on: note(60, 100), off: note(60, 0) },
        Sending { action: cue(1), to: Some("Synth".into()), on: Some(Message::Sysex(vec![1, 2])), off: None },
        Sending { action: Action::Page { page: "Two".into() }, to: None, on: Some(Message::Program { channel: 1, program: 5 }), off: None },
    ];
    s.set_midi_out(all.clone()).unwrap();
    for bad in [Message::Note { channel: 0, note: 1, velocity: 1 }, Message::Cc { channel: 1, cc: 128, value: 0 }, Message::Sysex(vec![])] {
        assert!(s.set_midi_out(vec![Sending { on: Some(bad), ..all[0].clone() }]).is_err());
    }
    assert!(s.set_midi_out(vec![Sending { action: Action::Master, ..all[0].clone() }]).is_err());
    let (live, _) = Live::start(Arc::new(s));
    live.apply(Command::Activate { cue: id[0].to_string(), fade: None }).unwrap();
    let midi = Midi::new(live.clone());
    let sent = || {
        let mut out = vec![];
        midi.announce(|to, m| out.push((to.to_string(), m.to_vec())));
        out
    };
    assert!(sent().is_empty(), "what is on already is no news");
    live.apply(Command::Toggle { cue: id[0].to_string(), fade: None }).unwrap();
    live.apply(Command::Toggle { cue: id[1].to_string(), fade: None }).unwrap();
    assert_eq!(sent(), [(OWN_INPUT.to_string(), vec![0x81, 60, 0]), ("Synth".into(), vec![0xf0, 1, 2, 0xf7])]);
    assert!(sent().is_empty());
    // Renaming a page keeps its message.
    live.edit("", |s| s.rename_page(1, "Second")).unwrap();
    sent();
    live.apply(Command::Page { page: "Second".into(), fade: None }).unwrap();
    assert_eq!(sent(), [(OWN_INPUT.to_string(), vec![0xc0, 5])]);
    midi.send(Some("Synth"), &Message::Cc { channel: 16, cc: 7, value: 9 }).unwrap();
    assert_eq!(sent(), [("Synth".to_string(), vec![0xbf, 7, 9])]);
    // A cue that is gone sends nothing any more.
    live.edit("", |s| s.remove_cues(&[id[0]])).unwrap();
    assert_eq!(live.show().midi_out.len(), 2);

    let ask = |a: Json| {
        let r = mcp::rpc(&live, true, &json!({ "id": 1, "method": "tools/call", "params": { "name": "send_midi", "arguments": a } })).unwrap()["result"].clone();
        (!r["isError"].as_bool().unwrap(), r["content"][0]["text"].as_str().unwrap().to_string())
    };
    let r = ask(json!({ "cue": "Blue", "on": { "cc": { "channel": 1, "cc": 7, "value": 127 } } }));
    assert!(r.0, "{}", r.1);
    assert_eq!(live.show().midi_out.len(), 2, "it takes the place of the old one");
    assert!(!ask(json!({ "cue": "Blue", "on": { "note": { "channel": 17, "note": 1, "velocity": 1 } } })).0);
    assert!(!ask(json!({ "cue": "Blue", "when": "blackout" })).0);
    assert!(ask(json!({ "cue": "Blue" })).0);
    assert_eq!(live.show().midi_out.len(), 1);
    live.stop();
}

#[test]
fn the_cuelist_starts_with_the_music() {
    struct Song(Arc<Mutex<bool>>);
    impl BeatSource for Song {
        fn enable(&mut self, _: bool) {}
        fn peers(&self) -> usize { 1 }
        fn beat(&mut self) -> (f64, f64) { (128.0, 0.0) }
        fn offer(&mut self, _: f64, _: f64) {}
        fn playing(&mut self) -> Option<bool> { Some(*self.0.lock().unwrap()) }
    }
    let (s, id) = show();
    let playing = Arc::new(Mutex::new(true));
    let play = |on| *playing.lock().unwrap() = on;
    let rest = || std::thread::sleep(Duration::from_millis(120));
    let (live, _) = Live::start(Arc::new(s));
    live.share_beat(Box::new(Song(playing.clone())));
    live.apply(Command::Page { page: "Two".into(), fade: None }).unwrap();
    live.set_link(true).unwrap();
    live.edit("", |s| { s.link_start = true; Ok(()) }).unwrap();
    rest();
    assert!(!on(&live, id[3]), "music that plays already starts nothing");
    play(false);
    rest();
    play(true);
    wait("the first cue", || on(&live, id[3]));
    play(false);
    wait("the end", || !on(&live, id[3]));
    // Only if the show wants it, and without harm on a page without a list.
    live.edit("", |s| { s.link_start = false; Ok(()) }).unwrap();
    play(true);
    rest();
    assert!(!on(&live, id[3]));
    play(false);
    rest();
    live.edit("", |s| { s.link_start = true; Ok(()) }).unwrap();
    live.apply(Command::Page { page: "One".into(), fade: None }).unwrap();
    play(true);
    rest();
    assert!(live.read(|e| e.active_cues().is_empty()));
    live.stop();
}
