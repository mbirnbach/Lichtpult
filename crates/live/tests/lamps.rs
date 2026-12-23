//! Programs of a light's own, commands and lamps: by an assistant, over OSC,
//! and at the beginning and end of a show.

use lichtwerk_core::{extra::*, own::*, patch::NewLights, *};
use lichtwerk_live::{mcp, osc, Command, Guard, Live};
use rosc::OscType;
use serde_json::{json, Value as Json};
use std::{sync::{Arc, Mutex}, time::Duration};

/// Dimmer, program, speed, control with a lamp that needs `secs`.
fn show(secs: f64) -> Show {
    let named = |kind: &str, name: &str, slots: Vec<Slot>| Part { name: name.into(), slots, ..Part::new(kind) };
    let told = |from, to, what: &str| Slot { span: Some((secs, secs)), ..Slot::new(from, to, what) };
    let p = Own {
        name: "Spot".into(),
        parts: vec![
            Part::new("dimmer"),
            named("own", "Auto Program", vec![Slot::new(10, 19, "Program 1"), Slot { span: Some((0.0, 1.0)), ..Slot::new(100, 200, "Chase") }]),
            named("own", "Program Speed", vec![Slot::new(0, 255, "")]),
            named("command", "", vec![told(200, 209, LAMP_ON), told(210, 219, LAMP_OFF), told(250, 255, "Reset all")]),
        ],
        ..Own::default()
    }.build().unwrap();
    let mut s = Show::default();
    s.add_lights(NewLights { profile: p, mode: 0, name: "Spot 1".into(), count: 2, pixels: 1, universe: 1, address: 0 }).unwrap();
    s
}

type Seen = Arc<Mutex<Vec<[u8; 8]>>>;
struct Tape(Seen);

impl lichtwerk_output::Output for Tape {
    fn send(&mut self, _: u16, dmx: &[u8; 512]) -> std::io::Result<()> {
        self.0.lock().unwrap().push(std::array::from_fn(|i| dmx[i]));
        Ok(())
    }
}

fn a_while() {
    std::thread::sleep(Duration::from_millis(80));
}

#[test]
fn an_assistant_runs_programs_and_sends_commands() {
    let (live, _) = Live::start(Arc::new(show(0.3)));
    let call = |allow: bool, name: &str, a: Json| {
        let r = mcp::rpc(&live, allow, &json!({ "id": 1, "method": "tools/call", "params": { "name": name, "arguments": a } })).unwrap();
        (r["result"]["isError"].as_bool().unwrap(), r["result"]["content"][0]["text"].as_str().unwrap().to_string())
    };
    let rig = || -> Json { serde_json::from_str(&call(true, "list_fixtures", json!({})).1).unwrap() };
    let r = rig();
    assert_eq!(r[0]["controls"]["own"], json!({ "Auto Program": { "choices": ["Program 1", "Chase"], "level_for": ["Chase"] }, "Program Speed": "0..1" }));
    assert_eq!(r[0]["commands"], json!(["Lamp on", "Lamp off", "Reset all"]));
    let set = |v: Json| call(true, "set_lights", json!({ "fixtures": ["Spot 1"], "values": { "own": v } }));
    assert_eq!(set(json!({ "auto program": { "choice": "chase", "level": 0.4 }, "Program Speed": 0.7 })).0, false);
    a_while();
    assert_eq!(rig()[0]["now"]["own"], json!({ "Auto Program": { "choice": "Chase", "level": 0.4 }, "Program Speed": 0.7 }));
    assert!(!set(json!({ "Auto Program": 0.9 })).0, "only the level");
    assert!(!set(json!({ "Auto Program": "off" })).0);
    a_while();
    assert_eq!(rig()[0]["now"]["own"]["Auto Program"], "off");
    for bad in [json!({ "Laser": 1 }), json!({ "Auto Program": "Party" }), json!({ "Program Speed": 3 }), json!({ "Program Speed": "Fast" }), json!("Chase"), json!({ "Auto Program": true })] {
        let (is, text) = set(bad.clone());
        assert!(is, "{bad} {text}");
    }
    assert!(set(json!({ "Laser": 1 })).1.contains("Auto Program, Program Speed"));

    let (bad, text) = call(true, "command_lights", json!({ "fixtures": ["Spot 1"], "command": "reset_all" }));
    assert!(!bad && text.contains("Reset all sent to 1 light"), "{text}");
    a_while();
    assert_eq!((rig()[0]["now"]["hears_command"].as_str(), rig()[1]["now"]["hears_command"].as_str()), (Some("Reset all"), None));
    std::thread::sleep(Duration::from_millis(400));
    assert!(rig()[0]["now"]["hears_command"].is_null());
    let (bad, text) = call(true, "command_lights", json!({ "fixtures": ["Spot 1"], "command": "dance" }));
    assert!(bad && text.contains("Reset all, Lamp off, Lamp on"), "{text}");
    assert!(call(false, "command_lights", json!({ "fixtures": ["Spot 1"], "command": "lamp on" })).0, "looking only");
    live.set_guard(Guard::LiveOnly);
    assert!(call(true, "command_lights", json!({ "fixtures": ["Spot 1"], "command": "lamp on" })).0, "locked");
    live.set_guard(Guard::Open);
    live.apply(Command::Freeze { on: true }).unwrap();
    assert!(call(true, "command_lights", json!({ "fixtures": ["Spot 1"], "command": "lamp on" })).1.contains("frozen"));
    live.apply(Command::Freeze { on: false }).unwrap();

    assert!(!call(true, "set_global", json!({ "lamps_off_at_end": true })).0);
    assert_eq!(live.show().lamps, Lamps { on_at_start: true, off_at_end: true });
    call(true, "undo", json!({}));
    assert_eq!(live.show().lamps, Lamps::default());

    // From a manual.
    let channels = json!([{ "kind": "dimmer" }, { "kind": "own", "name": "Show", "value": 3, "does": [{ "from": 10, "to": 99, "what": "Slow", "slider": true }, { "from": 100, "to": 199, "what": "Sound" }] },
        { "kind": "command", "does": [{ "from": 200, "to": 255, "what": "Reset", "seconds": 3 }] }]);
    let (bad, text) = call(true, "describe_light_type", json!({ "name": "Party Light", "channels": channels }));
    assert!(!bad, "{text}");
    let t = live.library().types().iter().find(|t| t.name == "Party Light").cloned().unwrap();
    let c = &t.modes[0].channels;
    assert_eq!((&c[1].function, c[1].ranges[0].from, c[1].ranges[1].physical, c[1].ranges[2].physical), (&Function::Extra("Show".into()), 3, Some((0.0, 1.0)), None));
    assert_eq!(c[2].ranges[1].physical, Some((3.0, 3.0)));
    live.stop();
}

#[test]
fn addresses_as_in_lightkey() {
    let (live, _) = Live::start(Arc::new(show(5.0)));
    let run = |a: &str, v: &[OscType]| osc::handle(&live, a, v);
    let id = live.show().fixtures[0].id;
    let own = |p: Prop| live.read(|e| e.overrides.get(&id).and_then(|f| f.all.get(&p).cloned()));
    let word = |s: &str| OscType::String(s.into());
    run("/fixture/Spot_1/overrides/Auto_Program", &[word("Program_1")]).unwrap();
    assert_eq!(own(choice("Auto Program")), Some(Value::State("Program 1".into())));
    run("/fixture/Spot_1/overrides/Auto_Program", &[word("Chase"), OscType::Float(0.25)]).unwrap();
    assert_eq!((own(choice("Auto Program")), own(amount("Auto Program"))), (Some(Value::State("Chase".into())), Some(Value::Num(0.25))));
    run("/fixture/Spot_1/overrides/Program_Speed", &[OscType::Float(0.7)]).unwrap();
    assert!(own(choice("Program Speed")).is_some());
    run("/fixture/Spot_1/overrides/Auto_Program/clear", &[]).unwrap();
    assert_eq!((own(choice("Auto Program")), own(amount("Auto Program"))), (None, None));
    assert!(run("/fixture/Spot_1/overrides/Auto_Program", &[word("Party")]).is_err());

    let hears = |i: usize| live.read(|e| e.telling(live_id(e, i)).map(String::from));
    run("/fixture/Spot*/lamp/off", &[]).unwrap();
    assert_eq!((hears(0).as_deref(), hears(1).as_deref()), (Some(LAMP_OFF), Some(LAMP_OFF)));
    run("/fixture/Spot_2/command/Reset_all", &[]).unwrap();
    assert_eq!((hears(0).as_deref(), hears(1).as_deref()), (Some(LAMP_OFF), Some("Reset all")));
    assert!(run("/fixture/Spot_1/lamp/dim", &[]).is_err());
    live.stop();
}

fn live_id(e: &Engine, i: usize) -> uuid::Uuid {
    e.show().fixtures[i].id
}

#[test]
fn lamps_go_on_with_the_first_connection() {
    let (live, _) = Live::start(Arc::new(show(0.3)));
    let seen: Seen = Default::default();
    live.add_output("tape".into(), Box::new(Tape(seen.clone())));
    std::thread::sleep(Duration::from_millis(600));
    let n = {
        let seen = seen.lock().unwrap();
        assert_eq!((seen[1][3], seen[1][7], seen.last().unwrap()[3]), (204, 204, 0));
        seen.len()
    };
    // The next one finds them on already.
    live.add_output("tape 2".into(), Box::new(Tape(Default::default())));
    std::thread::sleep(Duration::from_millis(150));
    assert!(seen.lock().unwrap()[n..].iter().all(|d| d[3] == 0));

    let mut s = show(0.3);
    s.lamps.on_at_start = false;
    let n = seen.lock().unwrap().len();
    live.load(Arc::new(s));
    std::thread::sleep(Duration::from_millis(150));
    assert!(seen.lock().unwrap()[n..].iter().all(|d| d[3] == 0), "the show does not want it");
    live.stop();
}

#[test]
fn lamps_go_off_at_the_very_end() {
    let end = |off: bool| {
        let mut s = show(1.2);
        s.lamps = Lamps { on_at_start: false, off_at_end: off };
        let (live, thread) = Live::start(Arc::new(s));
        let seen: Seen = Default::default();
        live.add_output("tape".into(), Box::new(Tape(seen.clone())));
        live.apply(Command::SetFixtures { fixtures: vec!["Spot 1".into()], values: [("dimmer".to_string(), json!(1.0))].into(), leds: vec![] }).unwrap();
        a_while();
        let start = std::time::Instant::now();
        live.stop();
        thread.join().unwrap();
        let took = start.elapsed();
        let seen = seen.lock().unwrap().clone();
        assert!(seen.iter().any(|d| d[0] == 255));
        (seen, took)
    };
    // Both at once, to save time.
    let other = std::thread::spawn(move || end(false));
    let (seen, took) = end(true);
    let off: Vec<_> = seen.iter().filter(|d| d[3] == 214).collect();
    // A busy computer sends fewer of them.
    assert!(off.len() > 3 && took >= Duration::from_millis(1200), "for more than a second: {} in {took:?}", off.len());
    assert!(off.iter().all(|d| d[0] == 0 && d[7] == 214), "dark, and both of them");
    assert_eq!(seen.last(), Some(&[0; 8]));
    assert!(other.join().unwrap().0.iter().all(|d| d[3] == 0));
}

#[test]
fn pulses_have_a_speed() {
    let mut p = Own { name: "Beam".into(), parts: ["dimmer", "strobe", "frost"].map(Part::new).into(), ..Own::default() };
    p.parts[1].slots = vec![
        Slot::new(0, 9, "open"), Slot::new(10, 49, "strobe"), Slot::new(50, 99, "pulseOpening"), Slot::new(100, 149, "burstPulse"),
        Slot::new(150, 199, "randomStrobe"), Slot::new(200, 255, "randomPulseOpening"),
    ];
    p.parts[2].slots = vec![Slot::new(0, 99, ""), Slot { span: Some((0.5, 5.0)), ..Slot::new(100, 199, "pulseIncreasing") }, Slot::new(200, 255, "pulseDecreasing")];
    let mut s = show(5.0);
    s.add_lights(NewLights { profile: p.build().unwrap(), mode: 0, name: "Beam".into(), count: 1, pixels: 1, universe: 1, address: 20 }).unwrap();
    let (live, _) = Live::start(Arc::new(s));
    let set = |v: Json| live.apply(Command::SetFixtures { fixtures: vec!["Beam".into()], values: serde_json::from_value(v).unwrap(), leds: vec![] });
    let now = || {
        std::thread::sleep(Duration::from_millis(60));
        let r = mcp::rpc(&live, true, &json!({ "id": 1, "method": "tools/call", "params": { "name": "list_fixtures", "arguments": {} } })).unwrap();
        let all: Json = serde_json::from_str(r["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
        all[2]["now"].clone()
    };
    set(json!({ "pulse_hz": 3 })).unwrap();
    let v = now();
    assert_eq!((v["shutter"].as_str(), v["pulse_hz"].as_f64()), (Some("pulseOpening"), Some(3.0)), "the first one that pulses {v}");
    set(json!({ "shutter": "burstPulse" })).unwrap();
    set(json!({ "pulse_hz": 8 })).unwrap();
    let v = now();
    assert_eq!((v["shutter"].as_str(), v["pulse_hz"].as_f64()), (Some("burstPulse"), Some(8.0)), "it stays what it is {v}");
    set(json!({ "random_speed": 0.25 })).unwrap();
    let v = now();
    assert_eq!((v["shutter"].as_str(), v["random_speed"].as_f64()), (Some("randomStrobe"), Some(0.25)), "{v}");
    set(json!({ "random_speed": 0.75, "shutter": "randomPulseOpening" })).unwrap();
    let v = now();
    assert_eq!((v["shutter"].as_str(), v["random_speed"].as_f64()), (Some("randomPulseOpening"), Some(0.75)), "{v}");
    set(json!({ "shutter": "open", "pulse_hz": 4 })).unwrap();
    assert!(now()["shutter"].is_null(), "what is asked for wins");

    set(json!({ "frost_pulse_hz": 0.5 })).unwrap();
    let v = now();
    assert_eq!((v["frost_pulse"].as_str(), v["frost_pulse_hz"].as_f64()), (Some("pulseIncreasing"), Some(0.5)), "{v}");
    set(json!({ "frost_pulse": "pulseDecreasing" })).unwrap();
    assert_eq!(now()["frost_pulse"], "pulseDecreasing");
    set(json!({ "frost": 0.4 })).unwrap();
    assert!(now()["frost_pulse"].is_null(), "the slider ends it");
    for bad in [json!({ "frost_pulse_hz": 11 }), json!({ "pulse_hz": 0 }), json!({ "random_speed": 2 }), json!({ "frost_pulse": "up" })] {
        assert!(set(bad).is_err());
    }

    let run = |a: &str, v: OscType| osc::handle(&live, a, &[v]).unwrap();
    run("/fixture/Beam/overrides/frostState", OscType::String("pulseDecreasing".into()));
    run("/fixture/Beam/overrides/frostPulseSpeed", OscType::Float(2.0));
    run("/fixture/Beam/overrides/shutterState", OscType::String("randomPulseOpening".into()));
    run("/fixture/Beam/overrides/shutterPulseSpeed", OscType::Float(0.5));
    let v = now();
    assert_eq!((v["frost_pulse"].as_str(), v["frost_pulse_hz"].as_f64(), v["random_speed"].as_f64()), (Some("pulseDecreasing"), Some(2.0), Some(0.5)), "{v}");
    osc::handle(&live, "/fixture/Beam/overrides/frost/clear", &[]).unwrap();
    assert!(now()["frost_pulse"].is_null());
    live.stop();
}
