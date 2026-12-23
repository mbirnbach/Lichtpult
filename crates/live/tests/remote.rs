//! OSC and AI against a running show, over real sockets on this computer.

use lichtwerk_core::*;
use lichtwerk_live::{mcp, osc, Command, Live};
use rosc::{encoder, OscMessage, OscPacket, OscType};
use serde_json::{json, Value as Json};
use std::{
    io::{Read, Write},
    net::{TcpStream, UdpSocket},
    sync::{atomic::{AtomicBool, Ordering}, Arc},
    time::{Duration, Instant},
};
use uuid::Uuid;

fn id(n: u128) -> Uuid {
    Uuid::from_u128(n)
}

/// Three dimmers in a row; two pages; the second has a cuelist.
fn show() -> Show {
    let ch = Channel { offset: 0, function: Function::Dimmer, beams: vec![], ranges: vec![DmxRange { from: 0, to: 255, ..Default::default() }] };
    let mode = Mode { name: None, footprint: 1, channels: vec![ch] };
    let mut s = Show { name: "Remote".into(), ..Show::default() };
    s.profiles.insert(id(1), Profile { id: id(1), manufacturer: "Test".into(), name: "Dimmer".into(), comments: None, columns: 0, pan_range: 0.0, tilt_range: 0.0, per_pixel: false, rings: vec![], modes: vec![mode] });
    s.universes.push(Universe { number: 1, label: Default::default(), priority: 100, refresh_hz: Default::default() });
    for i in 0..3u16 {
        s.fixtures.push(Fixture {
            id: id(10 + i as u128), name: format!("L{i}"), profile: id(1), mode: 0, universe: 1, address: i, pixels: 1, columns: 0, ignores_master: false, disabled: false, hue: None,
            pan_limits: (None, None), tilt_limits: (None, None),
            placement: Some(Placement { x: i as f64 * 10.0, y: 0.0, height_m: None, home_deg: 0.0, rotation_deg: 0.0, pan_inverted: false, size: (0.0, 0.0), line: vec![] }),
        });
        let f = FixtureLook { all: [(Prop::Dimmer, Value::Num(1.0))].into(), ..Default::default() };
        s.presets.insert(id(20 + i as u128), Preset { name: format!("P{i}"), body: PresetBody::Look { look: [(id(10 + i as u128), f)].into(), effects: vec![] } });
    }
    for (n, name, preset) in [(30, "Front Lights", 20), (31, "Back", 21), (40, "001 Intro", 21), (41, "002 Verse", 22)] {
        s.cues.insert(id(n), Cue {
            id: id(n), name: name.into(), presets: vec![id(preset)], fade_in: 0.0, fade_out: 0.0, fade_in_curve: None, fade_out_curve: None, fade_in_parts: vec![], fade_out_parts: vec![], hold: None,
            priority: [0; 3], group: (n >= 40).then_some(1), flash: false, sticky: false, level: 1.0, skip: false, startup: false, shutdown: false, guarded: false, modifiers: Default::default(),
        });
    }
    s.palette = vec![PaletteNode::Group {
        name: "Movers".into(), exclusive: true, children: vec![PaletteNode::Preset(id(20)), PaletteNode::Preset(id(21))],
    }];
    let page = |name: &str, cues: Vec<Uuid>, frames, cuelist| Page { name: name.into(), cues, frames, buttons: vec![], fade: 0.0, cuelist, groups: vec![], loops: false, priority: 5, modifiers: Default::default() };
    s.pages = vec![
        page("Main Page", vec![id(30), id(31)], vec![Frame { name: "Wash".into(), cues: vec![id(30), id(31)], rect: [0.0; 4], priority: 5, modifiers: Default::default() }], vec![]),
        page("Songs", vec![], vec![], vec![id(40), id(41)]),
    ];
    s
}

fn on(live: &Live) -> Vec<Uuid> {
    let mut v = live.read(|e| e.active_cues());
    v.sort();
    v
}

#[test]
fn lightkey_addresses() {
    let (live, _) = Live::start(Arc::new(show()));
    let run = |a: &str, args: &[OscType]| osc::handle(&live, a, args);
    run("/live/Main_Page/cue/Front_Lights/activate", &[]).unwrap();
    assert_eq!(on(&live), [id(30)]);
    run("/live/selected/frame/Wash/nextCue", &[]).unwrap();
    assert_eq!(on(&live), [id(30), id(31)]);
    assert_eq!(run("/live/*/cue/*/deactivate", &[OscType::Int(0)]), Ok(4));
    assert!(on(&live).is_empty());
    // Hidden pages wait until they are shown.
    run("/live/Songs/cue/001*/activate", &[]).unwrap();
    assert!(on(&live).is_empty());
    run("/live/Songs/select", &[OscType::Float(0.0)]).unwrap();
    assert_eq!(on(&live), [id(40)]);
    run("/live/nextCue", &[]).unwrap();
    assert_eq!(on(&live), [id(41)]);
    // A pause lasts while another page is shown, and can be given from there.
    let songs = |a: &str| run(&format!("/live/Songs/cuelist/{a}"), &[]).unwrap();
    let to = |p: &str| { run(&format!("/live/{p}/select"), &[OscType::Float(0.0)]).unwrap(); std::thread::sleep(Duration::from_millis(60)); };
    let paused = || live.cuelist().map(|c| c.paused);
    songs("pause");
    to("Main_Page");
    to("Songs");
    assert_eq!(paused(), Some(true));
    to("Main_Page");
    songs("resume");
    to("Songs");
    assert_eq!(paused(), Some(false));
    to("Main_Page");
    songs("togglePaused");
    to("Songs");
    assert_eq!(paused(), Some(true));
    run("/live/Songs/cuelist/stop", &[]).unwrap();
    assert!(on(&live).is_empty());

    let presets = || live.read(|e| e.active_presets());
    run("/palette/Movers/P0/activate", &[]).unwrap();
    assert_eq!(presets(), [id(20)]);
    // The group is exclusive.
    run("/palette//P1/toggle", &[]).unwrap();
    assert_eq!(presets(), [id(21)]);
    run("/palette/Movers///deactivate", &[]).unwrap();
    assert!(presets().is_empty());

    for bad in ["/live/Main_Page/cue/front_lights/activate", "/live/Main_Page/cue/Back/speed", "/output/nope", "/beat", "/fixture/X/overrides/dimmer", "/nope", "live", "/live/nextCue/x", "/"] {
        assert!(run(bad, &[]).is_err(), "{bad}");
    }
    live.stop();
}

#[test]
fn osc_over_udp() {
    let (live, _) = Live::start(Arc::new(show()));
    let to = osc::serve(live.clone(), ([127, 0, 0, 1], 0).into()).unwrap();
    let from = UdpSocket::bind("127.0.0.1:0").unwrap();
    from.send_to(b"garbage", to).unwrap();
    let m = OscMessage { addr: "/live/selected/cue/Back/toggle".into(), args: vec![] };
    from.send_to(&encoder::encode(&OscPacket::Message(m)).unwrap(), to).unwrap();
    let start = Instant::now();
    while on(&live) != [id(31)] {
        assert!(start.elapsed() < Duration::from_secs(3));
        std::thread::sleep(Duration::from_millis(5));
    }
    live.stop();
}

#[test]
fn osc_over_tcp() {
    let (live, _) = Live::start(Arc::new(show()));
    let to = osc::serve(live.clone(), ([127, 0, 0, 1], 0).into()).unwrap();
    let m = |a: &str| encoder::encode(&OscPacket::Message(OscMessage { addr: a.into(), args: vec![] })).unwrap();
    let until = |want: &[Uuid]| {
        let start = Instant::now();
        while on(&live) != want {
            assert!(start.elapsed() < Duration::from_secs(3), "{want:?}");
            std::thread::sleep(Duration::from_millis(5));
        }
    };
    // With a length before each, as OSC 1.0 has it, in two parts.
    let mut old = TcpStream::connect(to).unwrap();
    let back = m("/live/selected/cue/Back/toggle");
    let all = [&(back.len() as u32).to_be_bytes()[..], &back].concat();
    old.write_all(&all[..7]).unwrap();
    std::thread::sleep(Duration::from_millis(30));
    assert!(on(&live).is_empty());
    old.write_all(&all[7..]).unwrap();
    until(&[id(31)]);
    // With marks, as OSC 1.1 has it, on a second connection.
    let mut new = TcpStream::connect(to).unwrap();
    new.write_all(&[&[0xc0][..], &back, &[0xc0]].concat()).unwrap();
    until(&[]);
    // Nonsense ends only its own connection.
    let mut bad = TcpStream::connect(to).unwrap();
    bad.write_all(&[0, 0xff, 0xff, 0xff]).unwrap();
    assert!(matches!(bad.read(&mut [0; 8]), Ok(0) | Err(_)));
    old.write_all(&all).unwrap();
    until(&[id(31)]);
    live.stop();
}

#[test]
fn osc_skips_cues() {
    let mut s = show();
    let page = s.pages[0].name.replace(' ', "_");
    let list: Vec<Uuid> = ["Intro", "Verse", "End"].map(|n| s.add_to_cuelist(0, None, n, vec![]).unwrap()).to_vec();
    let (live, _) = Live::start(Arc::new(s));
    let run = |a: &str| osc::handle(&live, a, &[]);
    let skipped = || live.show().cues[&list[1]].skip;
    assert_eq!(run(&format!("/live/{page}/cue/Verse/skip")), Ok(1));
    assert_eq!(run("/live/selected/cue/Verse/skip"), Ok(1));
    assert!(skipped());
    run("/live/nextCue").unwrap();
    run("/live/nextCue").unwrap();
    assert!(on(&live).contains(&list[2]) && !on(&live).contains(&list[1]));
    run("/live/selected/cue/*/unskip").unwrap();
    assert!(!skipped());
    live.undo(false).unwrap();
    live.undo(false).unwrap();
    assert!(!skipped() && live.undo(false).is_err(), "said twice it is one change");
    for bad in ["/live/selected/cue/Nobody/skip", "/palette/*/skip", "/live/skip", "skip", "/skip"] {
        assert!(run(bad).is_err(), "{bad}");
    }
    live.stop();
}

fn http(to: std::net::SocketAddr, extra: &str, body: &str) -> (u16, Json) {
    let mut s = TcpStream::connect(to).unwrap();
    let host = if extra.contains("Host:") { String::new() } else { format!("Host: {to}\r\n") };
    write!(s, "POST /mcp HTTP/1.1\r\n{host}{extra}Connection: close\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}", body.len()).unwrap();
    let mut out = String::new();
    s.read_to_string(&mut out).unwrap();
    let (head, body) = out.split_once("\r\n\r\n").unwrap();
    (head.split(' ').nth(1).unwrap().parse().unwrap(), serde_json::from_str(body).unwrap_or(Json::Null))
}

#[test]
fn assistant_session() {
    let (live, _) = Live::start(Arc::new(show()));
    let allow = Arc::new(AtomicBool::new(true));
    let to = mcp::serve(live.clone(), ([127, 0, 0, 1], 0).into(), allow.clone()).unwrap();
    let rpc = |method: &str, params: Json| {
        let (code, r) = http(to, "", &json!({ "jsonrpc": "2.0", "id": 1, "method": method, "params": params }).to_string());
        assert_eq!(code, 200);
        r["result"].clone()
    };
    let call = |name: &str, args: Json| {
        let r = rpc("tools/call", json!({ "name": name, "arguments": args }));
        (r["content"][0]["text"].as_str().unwrap().to_string(), r["isError"].as_bool().unwrap())
    };
    assert_eq!(rpc("initialize", json!({ "protocolVersion": "2025-06-18" }))["protocolVersion"], "2025-06-18");
    assert_eq!(http(to, "", r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#).0, 202);
    assert_eq!(rpc("tools/list", json!({}))["tools"].as_array().unwrap().len(), 37);

    let rig: Json = serde_json::from_str(&call("list_fixtures", json!({})).0).unwrap();
    assert_eq!(rig[1]["position"]["order_in_model"], "2 of 3 from the left");
    assert_eq!(rig[1]["position"]["left_neighbour"], "L0");
    assert_eq!(rig[2]["position"]["x"], 1.0);

    // A preview does not touch the show.
    let seen: Json = serde_json::from_str(&call("preview_cue", json!({ "cue": "back" })).0).unwrap();
    assert_eq!(seen[1]["now"]["dimmer"], 1.0);
    assert!(on(&live).is_empty());

    assert!(!call("switch_cue", json!({ "cue": "Back", "on": true })).1);
    assert_eq!(on(&live), [id(31)]);
    // All or nothing.
    let (text, error) = call("set_lights", json!({ "fixtures": ["L0", "L9"], "values": { "dimmer": 1 } }));
    assert!(error && text.contains("L9"), "{text}");
    let (text, error) = call("set_lights", json!({ "fixtures": ["L0"], "values": { "dimmer": 0.5, "pan": 10 } }));
    assert!(error && text.contains("pan"), "{text}");
    assert!(live.read(|e| e.overrides.is_empty()));
    assert!(!call("set_lights", json!({ "fixtures": ["L0"], "values": { "dimmer": 0.5 } })).1);
    let rig: Json = serde_json::from_str(&call("list_fixtures", json!({})).0).unwrap();
    assert_eq!((&rig[0]["now"]["dimmer"], &rig[0]["manual"]), (&json!(0.5), &json!(true)));
    assert!(!call("clear_lights", json!({})).1);
    assert!(call("set_global", json!({ "master": 7 })).1);

    allow.store(false, Ordering::Relaxed);
    assert!(call("set_global", json!({ "blackout": true })).1);
    assert!(!call("get_state", json!({})).1);
    assert!(!live.read(|e| e.blackout));

    // Web pages cannot get in, not even through DNS rebinding.
    assert_eq!(http(to, "Origin: http://evil.example\r\n", "{}").0, 403);
    assert_eq!(http(to, "Host: evil.example\r\n", "{}").0, 403);
    assert_eq!(http(to, "", "{").0, 400);
    live.stop();
}

#[test]
fn stopping_leaves_the_rig_dark() {
    struct Spy(Arc<std::sync::Mutex<Vec<u8>>>);
    impl lichtwerk_output::Output for Spy {
        fn send(&mut self, _: u16, dmx: &[u8; 512]) -> std::io::Result<()> {
            self.0.lock().unwrap().push(dmx[0]);
            Ok(())
        }
    }
    let seen = Arc::new(std::sync::Mutex::new(vec![]));
    let (live, thread) = Live::start(Arc::new(show()));
    live.add_output("spy".into(), Box::new(Spy(seen.clone())));
    live.apply(Command::Activate { cue: "Front Lights".into(), fade: None }).unwrap();
    std::thread::sleep(Duration::from_millis(150));
    live.stop();
    thread.join().unwrap();
    let seen = seen.lock().unwrap();
    assert!(seen.contains(&255));
    assert_eq!(seen.last(), Some(&0));
}

#[test]
fn assistant_builds_cues() {
    let (live, _) = Live::start(Arc::new(show()));
    let call = |allow: bool, name: &str, a: Json| {
        let r = mcp::rpc(&live, allow, &json!({ "id": 1, "method": "tools/call", "params": { "name": name, "arguments": a } })).unwrap();
        (r["result"]["isError"].as_bool().unwrap(), r["result"]["content"][0]["text"].as_str().unwrap().to_string())
    };
    let cue = |n: &str| live.show().cues.values().find(|c| c.name == n).cloned();
    assert!(call(true, "list_presets", json!({})).1.contains("Movers"));
    // The whole assistant switch covers edits too.
    assert!(call(false, "create_cue", json!({ "name": "X" })).0);
    assert!(call(true, "create_cue", json!({ "name": "X", "presets": ["nope"] })).0);
    assert_eq!(live.show().cues.len(), 4);

    // A look set by hand becomes a cue that holds the same light.
    call(true, "set_lights", json!({ "fixtures": ["L2"], "values": { "dimmer": 0.4 } }));
    assert!(!call(true, "create_cue", json!({ "name": "Dim" })).0);
    let dim = cue("Dim").unwrap();
    assert_eq!(on(&live), [dim.id]);
    assert!(live.read(|e| e.overrides.is_empty()));
    let level = || {
        std::thread::sleep(Duration::from_millis(80));
        live.read(|e| e.resolved()[&id(12)][0].get(&Prop::Dimmer).and_then(Value::num)).unwrap_or(0.0)
    };
    assert_eq!(level(), 0.4);
    // More values go into the same own preset.
    call(true, "set_lights", json!({ "fixtures": ["L2"], "values": { "dimmer": 0.7 } }));
    assert!(!call(true, "edit_cue", json!({ "cue": "dim", "add_set_lights": true, "add_presets": ["P0"], "fade_in": 2 })).0);
    let dim = cue("Dim").unwrap();
    assert_eq!((dim.presets.len(), dim.fade_in, level()), (2, 2.0, 0.7));
    assert!(call(true, "edit_cue", json!({ "cue": "dim", "fade_in": -1 })).0);

    // Undo gives the values back instead of dropping the light.
    assert!(call(true, "undo", json!({})).1.contains("Update cue"));
    assert_eq!(level(), 0.7);
    call(true, "delete_cue", json!({ "cue": "Dim" }));
    assert!(cue("Dim").is_none() && on(&live).is_empty());
    call(true, "undo", json!({}));
    assert!(cue("Dim").is_some());
}

#[test]
fn edits_keep_the_page_on_show() {
    let (live, _) = Live::start(Arc::new(show()));
    live.apply(Command::Page { page: "Songs".into(), fade: None }).unwrap();
    live.apply(Command::Activate { cue: "001 Intro".into(), fade: None }).unwrap();
    live.edit("Delete page", |s| s.remove_page(0)).unwrap();
    assert_eq!((live.page(), on(&live)), (0, vec![id(40)]));
    live.undo(false).unwrap();
    assert_eq!((live.page(), on(&live)), (1, vec![id(40)]));
    assert_eq!(live.steps(), (None, Some("Delete page".into())));
    assert!(live.edit("Nothing", |_| Err::<(), _>("no".into())).is_err());
    assert!(live.steps().1.is_some(), "a failed edit must not drop the redo steps");
    assert!(live.undo(false).is_err());
}

#[test]
fn assistant_patches_lights() {
    let (live, _) = Live::start(Arc::new(Show::default()));
    let call = |name: &str, a: Json| {
        let r = mcp::rpc(&live, true, &json!({ "id": 1, "method": "tools/call", "params": { "name": name, "arguments": a } })).unwrap();
        (r["result"]["isError"].as_bool().unwrap(), r["result"]["content"][0]["text"].as_str().unwrap().to_string())
    };
    assert!(call("list_light_types", json!({})).1.contains("LED PAR"));
    let (bad, text) = call("add_lights", json!({ "type": "LED PAR", "mode": 1, "count": 3, "name": "P1" }));
    assert!(!bad && text.contains("P3 at 1/9"), "{text}");
    assert!(call("add_lights", json!({ "type": "Dimmer", "universe": 1, "address": 4 })).0, "taken");
    assert!(call("add_lights", json!({ "type": "Dimmer", "address": 40 })).0);
    assert!(call("add_lights", json!({ "type": "Laser" })).0);
    assert!(!call("edit_light", json!({ "light": "P2", "name": "Middle", "address": 101, "plan": [10, 90], "height_m": 3.5 })).0);
    let rig: Json = serde_json::from_str(&call("list_fixtures", json!({})).1).unwrap();
    assert_eq!((&rig[1]["dmx"]["address"], &rig[1]["position"]["plan"], &rig[1]["position"]["height_m"]), (&json!(101), &json!([10.0, 90.0]), &json!(3.5)));
    // A light from its manual, and a correction of it.
    let wheel = |stars: &str| json!([{ "kind": "dimmer" }, { "kind": "gobo", "does": [{ "from": 0, "to": 9, "what": "open" }, { "from": 10, "to": 19, "what": stars }] }, { "kind": "red", "every_head": true }]);
    let (bad, text) = call("describe_light_type", json!({ "name": "Wash 7", "heads": 3, "channels": wheel("Gobo 1") }));
    assert!(!bad && text.contains("5 channels"), "{text}");
    assert!(!call("add_lights", json!({ "type": "Wash 7", "name": "W1" })).0);
    let w = live.show().fixtures.last().unwrap().clone();
    assert_eq!((live.show().footprint(&w), live.show().beam_count(&w)), (5, 3));
    let (bad, text) = call("describe_light_type", json!({ "name": "wash 7", "heads": 3, "channels": wheel("Stars") }));
    assert!(!bad && text.starts_with("corrected"), "{text}");
    let show = live.show();
    assert_eq!(show.profiles[&w.profile].modes[0].channels[1].ranges[1].state.as_deref(), Some("Stars"));
    assert_eq!(live.library().types().iter().filter(|t| t.name.eq_ignore_ascii_case("Wash 7")).count(), 1);
    for bad in [json!({ "name": "X", "channels": [] }), json!({ "name": "X", "channels": [{ "kind": "laser" }] }), json!({ "name": "X", "channels": [{ "kind": "gobo", "does": [{ "from": 0, "to": 300, "what": "open" }] }] }), json!({ "name": "X", "channels": [{ "kind": "red", "does": [] }] })] {
        assert!(call("describe_light_type", bad).0);
    }
    call("undo", json!({}));
    call("undo", json!({}));
    assert!(!live.show().profiles.contains_key(&w.profile));
    // A broken light is left out, and comes back.
    assert!(!call("edit_light", json!({ "light": "Middle", "in_use": false })).0);
    let rig: Json = serde_json::from_str(&call("list_fixtures", json!({})).1).unwrap();
    assert!(live.show().fixtures[1].disabled && rig[1]["in_use"] == json!(false) && rig[0]["in_use"].is_null());
    assert!(!call("edit_light", json!({ "light": "Middle", "height_m": 3.5 })).0);
    assert!(live.show().fixtures[1].disabled, "only what was said changes");
    assert!(!call("edit_light", json!({ "light": "Middle", "in_use": true })).0);
    assert!(!live.show().fixtures[1].disabled);
    // Nothing of a failed change stays.
    assert!(call("edit_light", json!({ "light": "P1", "name": "X", "address": 100 })).0);
    assert_eq!(live.show().fixtures[0].name, "P1");
    // Something right behind P1, so that it has to move.
    assert!(!call("add_lights", json!({ "type": "Dimmer", "universe": 1, "address": 5 })).0);
    let (bad, text) = call("change_light_type", json!({ "fixtures": ["P1", "P3"], "type": "moving head" }));
    assert!(!bad && text.contains("P1, P3 now are") && text.contains("to be set on the lights too: P1 at"), "{text}");
    assert!(call("change_light_type", json!({ "fixtures": ["P1"], "type": "Laser" })).0);
    assert!(call("change_light_type", json!({ "fixtures": ["P1"], "type": "Dimmer", "mode": 9 })).0);
    call("undo", json!({}));
    call("undo", json!({}));
    assert_eq!(live.show().profiles.len(), 1);
    assert!(!call("remove_lights", json!({ "fixtures": ["P1", "Middle"] })).0);
    assert_eq!(live.show().fixtures.len(), 1);
    call("undo", json!({}));
    assert_eq!(live.show().fixtures.len(), 3);
    live.stop();
}

#[test]
fn a_universe_that_goes_ends_dark() {
    type Seen = Arc<std::sync::Mutex<std::collections::BTreeMap<u16, u8>>>;
    struct Spy(Seen);
    impl lichtwerk_output::Output for Spy {
        fn send(&mut self, u: u16, dmx: &[u8; 512]) -> std::io::Result<()> {
            self.0.lock().unwrap().insert(u, dmx[0]);
            Ok(())
        }
    }
    let seen = Seen::default();
    let (live, _) = Live::start(Arc::new(Show::default()));
    live.add_output("spy".into(), Box::new(Spy(seen.clone())));
    let profile = patch::generic().remove(0);
    live.edit("Add", |s| s.add_lights(patch::NewLights { profile, mode: 0, name: "D1".into(), count: 1, pixels: 1, universe: 7, address: 0 })).unwrap();
    live.apply(Command::SetFixtures { fixtures: vec!["D1".into()], values: [("dimmer".to_string(), 1.into())].into(), leds: vec![] }).unwrap();
    std::thread::sleep(Duration::from_millis(120));
    assert_eq!(seen.lock().unwrap().get(&7), Some(&255));
    live.undo(false).unwrap();
    std::thread::sleep(Duration::from_millis(120));
    assert_eq!(seen.lock().unwrap().get(&7), Some(&0));
    live.stop();
}

#[test]
fn library_stays_and_the_assistant_finds_it() {
    let dir = std::env::temp_dir().join(format!("lichtwerk-test-{}", Uuid::new_v4()));
    let (live, _) = Live::start(Arc::new(Show::default()));
    live.open_library(&dir);
    let make = |n: u128, name: &str| Profile { id: Uuid::from_u128(n), manufacturer: "Acme".into(), name: name.into(), ..patch::generic()[0].clone() };
    assert_eq!(live.library().add(vec![make(901, "Beam One"), make(902, "Wash Two"), make(901, "Beam One")]).unwrap(), 2);
    let (other, _) = Live::start(Arc::new(Show::default()));
    other.open_library(&dir);
    assert_eq!(other.library().types().iter().map(|p| p.name.clone()).collect::<Vec<_>>(), ["Beam One", "Wash Two"]);
    let call = |name: &str, a: Json| mcp::rpc(&other, true, &json!({ "id": 1, "method": "tools/call", "params": { "name": name, "arguments": a } })).unwrap()["result"].clone();
    let list = call("list_light_types", json!({ "find": "wash acme" })).to_string();
    assert!(list.contains("Acme Wash Two") && !list.contains("Beam One") && !list.contains("LED PAR"), "{list}");
    assert_eq!(call("add_lights", json!({ "type": "Acme Wash Two" }))["isError"], false);
    assert_eq!(other.show().fixtures.len(), 1);
    other.library().remove(Uuid::from_u128(901)).unwrap();
    assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1);
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn assistant_builds_effects_and_sequences() {
    let mut s = Show::default();
    for (what, mode, name) in [("LED PAR", 7, "Par1"), ("Dimmer", 0, "Lamp1")] {
        let profile = lichtwerk_core::patch::generic().into_iter().find(|p| p.name == what).unwrap();
        let (universe, address) = s.free_address(64);
        s.add_lights(lichtwerk_core::patch::NewLights { profile, mode, name: name.into(), count: 4, pixels: 1, universe, address }).unwrap();
    }
    let (live, _) = Live::start(Arc::new(s));
    let call = |name: &str, a: Json| {
        let r = mcp::rpc(&live, true, &json!({ "id": 1, "method": "tools/call", "params": { "name": name, "arguments": a } })).unwrap();
        (r["result"]["isError"].as_bool().unwrap(), r["result"]["content"][0]["text"].as_str().unwrap().to_string())
    };
    let ok = |name: &str, a: Json| {
        let r = call(name, a);
        assert!(!r.0, "{name}: {}", r.1);
        r.1
    };
    let made = |n: &str| live.show().presets.values().find(|p| p.name == n).cloned().unwrap_or_else(|| panic!("no {n}"));
    let all = json!(["Par1", "Par2", "Par3", "Par4", "Lamp1"]);
    // Lights that cannot do it are left out, and it says so.
    assert!(ok("create_effect", json!({ "effect": "color_chase", "fixtures": all, "name": "Chase", "colors": ["#ff0000", "#0000ff"], "beats": 2, "start": "centre" })).contains("left out 1"));
    let p = made("Chase");
    assert!(p.lit());
    let PresetBody::Look { effects, .. } = &p.body else { panic!() };
    assert_eq!((effects[0].fixtures.len(), &effects[0].length), (4, &EffectLength::Beats(2.0)));
    assert_eq!(effects[0].fixtures.iter().map(|f| f.index as i32).max(), Some(1));
    ok("create_effect", json!({ "effect": "wave", "fixtures": ["Lamp1", "Lamp2"], "low": 0.3 }));
    ok("edit_effect", json!({ "preset": "Wave", "seconds": 2, "offset": 0, "high": 0.8 }));
    let PresetBody::Look { effects, .. } = &made("Wave").body else { panic!() };
    let (lo, hi) = effects[0].range().unwrap();
    assert!((lo - 0.3).abs() < 1e-9 && (hi - 0.8).abs() < 1e-9 && effects[0].spread() == Some(0.0));
    ok("switch_preset", json!({ "preset": "Chase", "on": true }));
    assert_eq!(live.read(|e| e.active_presets().len()), 1);

    // Mistakes are refused, with nothing half done.
    let before = live.show();
    for (name, a) in [
        ("create_effect", json!({ "effect": "circle", "fixtures": ["Par1"] })),
        ("create_effect", json!({ "effect": "wave", "fixtures": ["Par1"], "seconds": 1, "beats": 1 })),
        ("create_effect", json!({ "effect": "wave", "fixtures": ["Par1"], "colors": ["#ffffff"] })),
        ("edit_effect", json!({ "preset": "Wave", "low": 0.9 })),
        ("edit_effect", json!({ "preset": "Wave", "seconds": 0 })),
        ("edit_effect", json!({ "preset": "Wave", "number": 0 })),
        ("edit_effect", json!({ "preset": "Wave" })),
        ("create_sequence", json!({ "name": "S", "steps": [] })),
        ("create_sequence", json!({ "name": "S", "steps": [{ "preset": "nope" }] })),
        ("edit_sequence", json!({ "preset": "Wave", "hold": 1 })),
    ] {
        assert!(call(name, a.clone()).0, "{name} took {a}");
    }
    assert!(Arc::ptr_eq(&before, &live.show()));

    ok("create_sequence", json!({ "name": "Both", "steps": [{ "preset": "Chase", "hold": 3 }, { "preset": "Wave" }], "fade": 1, "play": "back_and_forth" }));
    assert!(call("create_sequence", json!({ "name": "S", "steps": [{ "preset": "Both" }] })).0);
    ok("edit_sequence", json!({ "preset": "Both", "beats_per_step": 4, "repeat": 2, "name": "Pair" }));
    let PresetBody::Sequence(q) = made("Pair").body else { panic!() };
    assert_eq!((q.steps.len(), q.steps[0].hold, q.beat_multiplier, q.repeat, q.autoreverse), (2, Some(3.0), Some(4.0), 2, true));
    let list = ok("list_presets", json!({}));
    assert!(list.contains("beats_per_step") && list.contains("#0000ff"));
    ok("set_lights", json!({ "fixtures": ["Lamp1"], "values": { "dimmer": 0.4 } }));
    ok("save_preset", json!({ "name": "Low" }));
    ok("delete_preset", json!({ "preset": "Chase" }));
    let PresetBody::Sequence(q) = made("Pair").body else { panic!() };
    assert_eq!(q.steps.len(), 1);
    ok("undo", json!({}));
    made("Chase");
}

#[test]
fn gobos_by_name_speed_and_angle() {
    let profile = lichtwerk_ofl::import(include_bytes!("../../ofl/tests/files/turner.json"), None).unwrap();
    let mut s = Show::default();
    let spot = s.add_lights(lichtwerk_core::patch::NewLights { profile, mode: 0, name: "Spot".into(), count: 1, pixels: 1, universe: 1, address: 0 }).unwrap()[0];
    let (live, _) = Live::start(Arc::new(s));
    let set = |v: Json| {
        let r = mcp::rpc(&live, true, &json!({ "id": 1, "method": "tools/call", "params": { "name": "set_lights", "arguments": { "fixtures": ["Spot"], "values": v } } })).unwrap();
        std::thread::sleep(Duration::from_millis(80));
        (!r["result"]["isError"].as_bool().unwrap(), r["result"]["content"][0]["text"].as_str().unwrap().to_string())
    };
    let look = || live.fixtures_json().to_string();
    let hand = |k: &str| live.read(|e| e.overrides[&spot].all.get(&Prop::from(k.to_string())).cloned());
    assert!(look().contains(r#""gobo2":["open","2 Star"]"#), "{}", look());
    assert!(set(json!({ "gobo2": "2 Star", "gobo2_spin": -1.5 })).0);
    assert_eq!((hand("goboRotationMode2"), hand("goboRotationSpeed2")), (Some(Value::State("rotatingCCW".into())), Some(Value::Num(1.5))));
    assert!(look().contains(r#""gobo2_spin":-1.5"#));
    assert!(set(json!({ "gobo2_angle": 90 })).0);
    assert_eq!((hand("goboRotationMode2"), hand("goboAngle2")), (Some(Value::State("indexed".into())), Some(Value::Num(90.0))));
    assert!(set(json!({ "prism": "3-facet", "prism_spin": 0.5 })).0);
    assert!(set(json!({ "prism_spin": 0 })).0);
    // To and fro works where a prism or gobo turns both ways.
    assert!(look().contains(r#""gobo2_bounce":{"turns_per_second""#));
    assert!(set(json!({ "gobo2": "2 Star", "gobo2_bounce": 0.5 })).0);
    assert_eq!((hand("goboRotationMode2"), hand("goboRotationSpeed2")), (Some(Value::State("bouncing".into())), Some(Value::Num(0.5))));
    assert!(look().contains(r#""gobo2_bounce":0.5"#));
    assert!(!set(json!({ "gobo2_bounce": 0.5, "gobo2_spin": 1 })).0 && !set(json!({ "gobo2_bounce": 0.5, "gobo2_angle": 9 })).0);
    assert!(set(json!({ "gobo2_bounce": 0 })).0);
    assert_eq!(hand("goboRotationMode2"), Some(Value::State("stopped".into())));
    assert_eq!(hand("prismRotationMode1"), Some(Value::State("stopped".into())));
    assert!(set(json!({ "gobo2": "open", "gobo2_spin": 0, "gobo2_angle": 10 })).0);
    // What the light does not have is refused, with what it has.
    assert!(set(json!({ "gobo2": "7 Moon" })).1.contains("2 Star"));
    for bad in [json!({ "gobo_spin": 1 }), json!({ "gobo2_spin": 99 }), json!({ "gobo2_angle": 999 }), json!({ "gobo2_spin": 1, "gobo2_angle": 9 }), json!({ "gobo3": "open" })] {
        assert!(!set(bad.clone()).0, "took {bad}");
    }
}

#[test]
fn assistant_knows_the_stage() {
    let mut s = Show::default();
    let profile = patch::generic().into_iter().find(|p| p.name == "Dimmer").unwrap();
    s.add_lights(patch::NewLights { profile, mode: 0, name: "D1".into(), count: 3, pixels: 1, universe: 1, address: 0 }).unwrap();
    let ids: Vec<Uuid> = s.fixtures.iter().map(|f| f.id).collect();
    s.place_lights(&[(ids[0], 0.0, 100.0), (ids[1], 100.0, 100.0), (ids[2], 50.0, 0.0)]).unwrap();
    let (live, _) = Live::start(Arc::new(s));
    let ask = |allow: bool, name: &str, a: Json| {
        let r = mcp::rpc(&live, allow, &json!({ "id": 1, "method": "tools/call", "params": { "name": name, "arguments": a } })).unwrap()["result"].clone();
        (r["isError"].as_bool().unwrap(), r["content"][0]["text"].as_str().unwrap().to_string())
    };
    let ok = |name: &str, a: Json| {
        let (bad, text) = ask(true, name, a);
        assert!(!bad, "{name}: {text}");
        text
    };
    assert!(ask(false, "add_to_stage", json!({ "kind": "truss" })).0, "switched off");
    ok("add_to_stage", json!({ "kind": "truss", "name": "Back truss", "plan": [50, 104], "size": [140, 6], "height_m": 4 }));
    ok("add_to_stage", json!({ "kind": "drums", "plan": [0, 60] }));
    ok("add_to_stage", json!({ "kind": "audience" }));
    let rig: Json = serde_json::from_str(&ok("list_fixtures", json!({}))).unwrap();
    let at = &rig[0]["position"];
    assert_eq!((&at["hangs_on"], &at["height_m"]), (&json!("Back truss"), &json!(4.0)));
    assert_eq!(at["near"][0], json!({ "name": "Drums", "is": "further down" }));
    assert!(rig[2]["position"].get("hangs_on").is_none());
    let all: Json = serde_json::from_str(&ok("list_stage", json!({}))).unwrap();
    assert_eq!(all["things"][0]["lights"], json!(["D1", "D2"]));
    assert!(all["things"][2]["y"].as_f64().unwrap() < 0.0, "the audience is below the lights: {all}");
    for bad in [json!({ "thing": "Piano" }), json!({ "thing": "Drums", "size": [0, 4] }), json!({ "thing": "Drums", "plan": [1] }), json!({ "thing": "Drums", "kind": "picture" })] {
        assert!(ask(true, "edit_stage", bad.clone()).0, "{bad}");
    }
    ok("edit_stage", json!({ "thing": "drums", "name": "Kit", "plan": [100, 60], "rotation_deg": -90 }));
    let kit = live.show().stage.iter().find(|o| o.name == "Kit").cloned().unwrap();
    assert_eq!((kit.x, kit.rotation_deg), (100.0, 270.0));
    ok("remove_from_stage", json!({ "thing": "Kit" }));
    assert_eq!(live.show().stage.len(), 2);
    ok("undo", json!({}));
    assert_eq!(live.show().stage.len(), 3);
    live.stop();
}

#[test]
fn assistant_draws_curves_and_paths() {
    use lichtwerk_core::motion::{Curve, PathKind};
    let mut s = Show::default();
    for what in ["Dimmer", "Moving head"] {
        let profile = patch::generic().into_iter().find(|p| p.name == what).unwrap();
        let (universe, address) = s.free_address(64);
        s.add_lights(patch::NewLights { profile, mode: 0, name: format!("{}1", &what[..1]), count: 2, pixels: 1, universe, address }).unwrap();
    }
    s.pages = show().pages;
    s.pages.iter_mut().for_each(|p| (p.cues, p.frames, p.cuelist) = Default::default());
    let (live, _) = Live::start(Arc::new(s));
    let ask = |name: &str, a: Json| {
        let r = mcp::rpc(&live, true, &json!({ "id": 1, "method": "tools/call", "params": { "name": name, "arguments": a } })).unwrap()["result"].clone();
        (r["isError"].as_bool().unwrap(), r["content"][0]["text"].as_str().unwrap().to_string())
    };
    let ok = |name: &str, a: Json| {
        let (bad, text) = ask(name, a);
        assert!(!bad, "{name}: {text}");
        text
    };
    ok("create_effect", json!({ "effect": "own_curve", "fixtures": ["D1", "D2"], "name": "Pulse", "curve": [[0, 0], [0.2, 1], [1, 0]], "smooth": true }));
    ok("create_effect", json!({ "effect": "own_path", "fixtures": ["M1", "M2"], "name": "Way", "path": [[-20, 30], [20, 30], [0, 60]], "path_style": "line" }));
    let shape = |name: &str| {
        let show = live.show();
        let p = show.presets.values().find(|p| p.name == name).unwrap();
        let PresetBody::Look { effects, .. } = &p.body else { panic!() };
        effects[0].shape.clone()
    };
    assert!(matches!(shape("Pulse"), EffectShape::Level { curve, .. } if curve.points[1] == (0.2, 1.0) && curve.curved == [true, true]));
    assert!(matches!(shape("Way"), EffectShape::Path { path, .. } if path.points.len() == 3 && path.kind == PathKind::Line));
    let list = ok("list_presets", json!({}));
    assert!(list.contains("[0.2,1.0]") && list.contains("[20.0,30.0]"), "{list}");
    for bad in [
        json!({ "preset": "Pulse", "curve": [[0, 0], [1, 2]] }), json!({ "preset": "Pulse", "curve": [[0.5, 0], [1, 1]] }), json!({ "preset": "Pulse", "path": "star" }),
        json!({ "preset": "Way", "path": [[0, 0]] }), json!({ "preset": "Way", "path": "heart" }), json!({ "preset": "Way", "curve": "sine" }),
    ] {
        assert!(ask("edit_effect", bad.clone()).0, "{bad}");
    }
    ok("edit_effect", json!({ "preset": "Way", "path": "star" }));
    assert!(matches!(shape("Way"), EffectShape::Path { path, .. } if path.points.len() == 5));
    ok("create_cue", json!({ "name": "Go", "presets": ["Pulse"] }));
    ok("edit_cue", json!({ "cue": "Go", "fade_in_curve": "smooth", "fade_out_curve": [[0, 0], [0.5, 0.9], [1, 1]] }));
    let cue = || live.show().cues.values().next().unwrap().clone();
    assert_eq!((cue().fade_in_curve, cue().fade_out_curve.map(|c| c.points.len())), (Curve::fade("smooth"), Some(3)));
    assert!(ok("list_cues", json!({})).contains("\"fade_in_curve\":\"smooth\""));
    assert!(ask("edit_cue", json!({ "cue": "Go", "fade_in_curve": [[0, 0.5], [1, 1]] })).0);
    ok("edit_cue", json!({ "cue": "Go", "fade_in_curve": "straight" }));
    assert_eq!(cue().fade_in_curve, None);
    ok("create_sequence", json!({ "name": "Both", "steps": [{ "preset": "Pulse" }, { "preset": "Way" }], "fade_curve": "steps" }));
    live.stop();
}

/// In a cuelist the cue that is left says how, as it does for the time.
#[test]
fn a_cuelist_fades_as_the_cue_it_leaves() {
    use lichtwerk_core::motion::Curve;
    let mut s = show();
    let intro = s.cues.get_mut(&id(40)).unwrap();
    intro.fade_out = 600.0;
    intro.fade_out_curve = Some(Curve::straight(&[(0.0, 0.0), (0.0, 0.5), (1.0, 1.0)]));
    let (live, _) = Live::start(Arc::new(s));
    live.apply(Command::Page { page: "Songs".into(), fade: Some(0.0) }).unwrap();
    live.apply(Command::Go { page: Some("Songs".into()), back: false, fade: None }).unwrap();
    live.apply(Command::Go { page: Some("Songs".into()), back: false, fade: None }).unwrap();
    std::thread::sleep(Duration::from_millis(120));
    // Straight, the new cue would still be next to nothing.
    let level = |n: u128| live.read(|e| e.resolved()[&id(n)][0].get(&Prop::Dimmer).and_then(Value::num)).unwrap_or(0.0);
    assert!((level(12) - 0.5).abs() < 0.01 && (level(11) - 0.5).abs() < 0.01, "{} {}", level(12), level(11));
    live.stop();
}

/// Stands in for Ableton Link.
#[derive(Default)]
struct Band {
    on: bool,
    peers: usize,
    bpm: f64,
    /// Where the beat is; it stands still.
    beat: f64,
    offers: Vec<f64>,
}

struct Wire(Arc<std::sync::Mutex<Band>>);

impl lichtwerk_live::BeatSource for Wire {
    fn enable(&mut self, on: bool) {
        self.0.lock().unwrap().on = on;
    }
    fn peers(&self) -> usize {
        self.0.lock().unwrap().peers
    }
    fn beat(&mut self) -> (f64, f64) {
        let b = self.0.lock().unwrap();
        (b.bpm, b.beat)
    }
    fn offer(&mut self, bpm: f64, beat: f64) {
        let mut b = self.0.lock().unwrap();
        (b.bpm, b.beat) = (bpm, beat);
        b.offers.push(bpm);
    }
}

#[test]
fn follows_a_shared_beat() {
    let (live, _) = Live::start(Arc::new(show()));
    assert!(live.set_link(true).is_err(), "nothing to follow");
    let band = Arc::new(std::sync::Mutex::new(Band::default()));
    live.share_beat(Box::new(Wire(band.clone())));
    let frames = || std::thread::sleep(Duration::from_millis(100));
    frames();
    let on = || band.lock().unwrap().on;
    assert!(!on() && live.link_peers().is_none(), "silent until asked for");
    let offers = || band.lock().unwrap().offers.clone();
    live.apply(Command::Tempo { bpm: 100.0 }).unwrap();
    let ask = |a: Json| {
        let r = mcp::rpc(&live, true, &json!({ "id": 1, "method": "tools/call", "params": { "name": "set_global", "arguments": a } })).unwrap()["result"].clone();
        (r["isError"].as_bool().unwrap(), r["content"][0]["text"].as_str().unwrap().to_string())
    };
    assert!(!ask(json!({ "follow_link": true })).0);
    frames();
    // Alone, the tempo is still set here, and offered to others.
    assert_eq!((offers(), live.link_peers()), (vec![100.0], Some(0)));
    live.apply(Command::Tempo { bpm: 110.0 }).unwrap();
    live.beat_at(90.0, live.now());
    frames();
    assert_eq!((offers(), live.read(|e| e.bpm)), (vec![100.0, 110.0], 110.0));
    {
        let mut b = band.lock().unwrap();
        (b.peers, b.bpm, b.beat) = (1, 128.0, 1002.5);
    }
    // A busy computer takes a while, and then the beat has moved on since the last frame.
    let start = std::time::Instant::now();
    loop {
        let (bpm, beat) = live.read(|e| (e.bpm, e.beat(live.now())));
        if bpm == 128.0 && (beat.rem_euclid(4.0) - 2.5).abs() < 0.2 && beat < 10.0 { break }
        assert!(start.elapsed() < Duration::from_secs(5), "{bpm} {beat}");
        std::thread::sleep(Duration::from_millis(7));
    }
    // Nobody here changes the tempo of the music.
    assert!(live.apply(Command::Tap).is_err() && ask(json!({ "bpm": 60 })).1.contains("Ableton Link"));
    assert_eq!(offers().len(), 2);
    assert_eq!(live.state_json()["ableton_link"], json!({ "on": true, "starts_cuelist": false, "other_programs": 1 }));
    live.undo(false).unwrap();
    frames();
    assert!(!on() && live.link_peers().is_none());
    live.apply(Command::Tempo { bpm: 60.0 }).unwrap();
    live.stop();
}

#[test]
fn wheels_spin_and_shake_by_name() {
    let profile = lichtwerk_ofl::import(include_bytes!("../../ofl/tests/files/shaker.json"), None).unwrap();
    let mut s = Show::default();
    let spot = s.add_lights(lichtwerk_core::patch::NewLights { profile, mode: 0, name: "Spot".into(), count: 1, pixels: 1, universe: 1, address: 0 }).unwrap()[0];
    let (live, _) = Live::start(Arc::new(s));
    let set = |v: Json| {
        let r = mcp::rpc(&live, true, &json!({ "id": 1, "method": "tools/call", "params": { "name": "set_lights", "arguments": { "fixtures": ["Spot"], "values": v } } })).unwrap();
        std::thread::sleep(Duration::from_millis(80));
        !r["result"]["isError"].as_bool().unwrap()
    };
    let hand = |k: &str| live.read(|e| e.overrides[&spot].all.get(&Prop::from(k.to_string())).cloned());
    let look = || live.fixtures_json().to_string();
    let state = |s: &str| Some(Value::State(s.into()));
    let first = look();
    assert!(first.contains(r#""gobo":["open","2 Star","3 Dots"]"#), "the turning wheel is not a gobo: {first}");
    assert!(first.contains(r##""color":{"wheel":["#ffffff","#ff0000","#0000ff"]}"##), "{first}");
    assert!(set(json!({ "color_spin": -0.5, "gobo": "2 Star", "gobo_shake": 3 })));
    assert_eq!((hand("colorWheel1"), hand("gobo1"), hand("goboShakeMode1")), (state("rainbowCCW"), state("2 Star"), state("shaking")));
    let now = look();
    assert!(now.contains(r#""color_spin":-0.5"#) && now.contains(r#""gobo_shake":3.0"#), "{now}");
    // A colour stops the wheel, and so does 0.
    assert!(set(json!({ "color": "#ff0000", "gobo_shake": 0 })));
    assert_eq!((hand("colorWheel1"), hand("goboShakeMode1")), (state("#ff0000"), state("stopped")));
    assert!(set(json!({ "gobo_wheel_spin": 1, "color_spin": 0 })));
    assert_eq!((hand("gobo1"), hand("colorWheel1")), (state("cycleCW"), state("open")));
    assert!(look().contains(r#""gobo_wheel_spin":1.0"#));
    assert!(set(json!({ "gobo_wheel_spin": 0 })));
    assert_eq!(hand("gobo1"), state("open"));
    for bad in [json!({ "gobo_shake": 6 }).to_string().replace('6', "11"), json!({ "gobo_wheel_spin": -1 }).to_string(), json!({ "gobo2_wheel_spin": 1 }).to_string(),
        json!({ "gobo": "2 Star", "gobo_wheel_spin": 1 }).to_string(), json!({ "color": "#ff0000", "color_spin": 1 }).to_string(), json!({ "prism_shake": 1 }).to_string()] {
        assert!(!set(serde_json::from_str(&bad).unwrap()), "took {bad}");
    }
    live.stop();
}

#[test]
fn modifiers_over_osc_and_mcp() {
    let mut s = show();
    s.pages[1].name = "Songs".into();
    let (live, _) = Live::start(Arc::new(s));
    let run = |a: &str, v: OscType| osc::handle(&live, a, &[v]).unwrap();
    let word = |s: &str| OscType::String(s.into());
    let show = live.show();
    let at = |m: &Modifiers, k: Modifier| live.read(|e| e.modifier(m, k));
    let cue = &show.cues[&id(30)].modifiers;
    let frame = &show.pages[0].frames[0].modifiers;
    assert_eq!(run("/live/selected/cue/*/dimmer", OscType::Float(0.5)), 2);
    run("/live/Main_Page/frame/Wash/dimmer", OscType::Float(0.5));
    run("/live/Songs/cuelist/panAngle", OscType::Int(-30));
    assert_eq!(at(&show.pages[1].modifiers, Modifier::PanAngle), -30.0);
    live.apply(Command::Activate { cue: "Front Lights".into(), fade: None }).unwrap();
    let level = || live.read(|e| e.resolved().get(&id(10)).and_then(|b| b[0].get(&Prop::Dimmer)?.num())).unwrap_or(0.0);
    let wait = |v: f64| {
        let start = Instant::now();
        while (level() - v).abs() > 1e-6 {
            assert!(start.elapsed() < Duration::from_secs(3), "{} is not {v}", level());
            std::thread::sleep(Duration::from_millis(5));
        }
    };
    wait(0.25);
    run("/live/selected/cue/active/dimmer", word("neutral"));
    run("/live/selected/frame/Wash/dimmer", word("default"));
    wait(1.0);
    for (text, v) in [("/6", 1.0 / 6.0), ("x12", 12.0), ("neutral", 1.0)] {
        run("/live/selected/cue/Front_Lights/beatMultiplier", word(text));
        assert_eq!(at(cue, Modifier::BeatMultiplier), v);
    }
    assert!(osc::handle(&live, "/live/selected/cue/*/speed", &[word("quick")]).is_err());

    let call = |args: Json| mcp::rpc(&live, true, &json!({ "id": 1, "method": "tools/call", "params": { "name": "modify", "arguments": args } })).unwrap()["result"].clone();
    assert_eq!(call(json!({ "frame": "wash", "modifier": "speed", "value": 0.5 }))["isError"], false);
    assert_eq!(at(frame, Modifier::Speed), 0.5);
    assert!(live.steps().0.is_none(), "live changes are not edits");
    assert_eq!(live.state_json()["modifiers"], json!([{ "modifier": "speed", "value": 0.5, "frame": "Wash" }, { "modifier": "dimmer", "value": 0.5, "cue": "Back" }]));
    // A slider stays in the show and starts there.
    call(json!({ "cue": "Back", "modifier": "hue", "value": 90, "slider": true }));
    assert_eq!(live.show().cues[&id(31)].modifiers.values, [(Modifier::Hue, 90.0)].into());
    for bad in [json!({ "modifier": "speed" }), json!({ "cue": "Back", "frame": "Wash", "modifier": "speed" }), json!({ "cue": "Back", "modifier": "x" })] {
        assert_eq!(call(bad)["isError"], true);
    }
    live.stop();
}

#[test]
fn blind_changes_wait() {
    struct Tap(Arc<std::sync::Mutex<[u8; 512]>>);
    impl lichtwerk_output::Output for Tap {
        fn send(&mut self, _: u16, data: &[u8; 512]) -> std::io::Result<()> {
            *self.0.lock().unwrap() = *data;
            Ok(())
        }
    }
    let (live, _) = Live::start(Arc::new(show()));
    let sent = Arc::new(std::sync::Mutex::new([0; 512]));
    live.add_output("Test".into(), Box::new(Tap(sent.clone())));
    let lights = |want: [u8; 3], what: &str| {
        let start = Instant::now();
        while sent.lock().unwrap()[..3] != want {
            assert!(start.elapsed() < Duration::from_secs(3), "{what}: {:?}", &sent.lock().unwrap()[..3]);
            std::thread::sleep(Duration::from_millis(5));
        }
    };
    let run = |a: &str| osc::handle(&live, a, &[]).unwrap();
    run("/live/selected/cue/Front_Lights/activate");
    lights([255, 0, 0], "before");
    run("/output/enterBlind");
    run("/live/selected/cue/Front_Lights/deactivate");
    run("/live/selected/cue/Back/activate");
    std::thread::sleep(Duration::from_millis(120));
    lights([255, 0, 0], "nothing changes on stage");
    assert_eq!(on(&live), [id(31)]);
    assert_eq!(live.state_json()["blind"], true);
    // Darkness does not wait.
    live.apply(Command::Blackout { on: true }).unwrap();
    lights([0, 0, 0], "blackout");
    live.apply(Command::Blackout { on: false }).unwrap();
    run("/output/cancelBlind");
    lights([255, 0, 0], "dropped");
    assert_eq!(on(&live), [id(30)]);
    run("/output/toggleBlind");
    run("/live/selected/cue/Back/activate");
    run("/output/toggleBlind");
    lights([255, 255, 0], "taken over");
    live.stop();
}

#[test]
fn lights_output_and_beat_over_osc() {
    let mut s = show();
    let rgbw = patch::generic().into_iter().find(|p| p.modes[0].channels.iter().any(|c| c.function == Function::Color("White".into()))).unwrap();
    s.add_lights(patch::NewLights { profile: rgbw, mode: 0, name: "Par 1".into(), count: 2, pixels: 1, universe: 1, address: 100 }).unwrap();
    let (live, _) = Live::start(Arc::new(s));
    let run = |a: &str, v: &[OscType]| osc::handle(&live, a, v);
    let par = live.show().fixtures[3].id;
    let own = |p: Prop| live.read(|e| e.overrides.get(&par).and_then(|f| f.all.get(&p).cloned()));
    assert_eq!(run("/fixture/Par*/overrides/dimmer", &[OscType::Float(0.4)]), Ok(2));
    run("/fixture/Par_1/overrides/color", &[OscType::String("4b0082".into())]).unwrap();
    assert_eq!(own(Prop::Color), Some(Value::Rgb([75.0 / 255.0, 0.0, 130.0 / 255.0])));
    run("/fixture/Par_1/overrides/color", &[1.0, 0.5, 0.0].map(OscType::Float)).unwrap();
    assert_eq!(own(Prop::Color), Some(Value::Rgb([1.0, 0.5, 0.0])));
    run("/fixture/Par_1/overrides/colorTemperature", &[OscType::Int(2700)]).unwrap();
    assert!(matches!(own(Prop::Color), Some(Value::Rgb([r, _, b])) if r == 1.0 && b < 0.5));
    run("/fixture/Par_1/overrides/color/clear", &[]).unwrap();
    assert_eq!(own(Prop::Color), None);
    assert!(run("/fixture/selected/overrides/on", &[OscType::String("on".into())]).is_err());
    live.select(vec![par]);
    run("/fixture/selected/overrides/on", &[OscType::String("on".into())]).unwrap();
    assert_eq!(own(Prop::Dimmer), Some(Value::Num(1.0)));
    run("/fixture/*/overrides/clear", &[]).unwrap();
    assert!(live.read(|e| e.overrides.is_empty()));
    assert!(run("/fixture/Par_1/overrides/nonsense", &[OscType::Int(1)]).is_err());

    run("/output/master", &[OscType::Float(0.5)]).unwrap();
    run("/beat/tempo", &[OscType::Int(100)]).unwrap();
    run("/beat/double", &[]).unwrap();
    assert_eq!(live.read(|e| (e.master, e.bpm)), (0.5, 200.0));
    run("/beat/syncDownbeat", &[]).unwrap();
    let in_bar = live.read(|e| e.beat(live.now())).rem_euclid(4.0);
    assert!(in_bar < 1.0, "{in_bar}");
    live.stop();
}

#[test]
fn xfade_over_osc() {
    let (live, _) = Live::start(Arc::new(show()));
    let run = |a: &str, v: &[OscType]| osc::handle(&live, a, v);
    let slide = |v: f32| run("/live/Songs/cuelist/xfade", &[OscType::Float(v)]);
    assert!(run("/live/xfade", &[OscType::Float(0.5)]).is_err(), "no list on this page");
    run("/live/Songs/select", &[]).unwrap();
    assert!(slide(0.5).is_err(), "not started");
    run("/live/start", &[]).unwrap();
    assert_eq!(on(&live), [id(40)]);
    slide(0.5).unwrap();
    assert_eq!((on(&live), live.crossfader()), (vec![id(41)], 0.5));
    // The list does not move on by itself meanwhile, and a pause is not needed.
    std::thread::sleep(Duration::from_millis(80));
    assert_eq!(live.cuelist().map(|c| c.cue), Some(id(41)));
    slide(0.0).unwrap();
    assert_eq!(on(&live), [id(40)]);
    slide(0.7).unwrap();
    slide(1.0).unwrap();
    assert_eq!((on(&live), live.crossfader()), (vec![id(41)], 1.0));
    assert!(slide(0.8).is_err(), "the last cue");
    assert_eq!(live.crossfader(), 1.0);
    // Back to the one before, in the other direction of the slider.
    live.apply(Command::Crossfade { level: 0.4, back: true, pick_up: false }).unwrap();
    live.apply(Command::Crossfade { level: 0.0, back: true, pick_up: false }).unwrap();
    assert_eq!((on(&live), live.crossfader()), (vec![id(40)], 0.0));
    assert!(run("/live/xfade", &[]).is_err());
    live.stop();
}

#[test]
fn snapshot_and_back() {
    let mut s = show();
    s.cues.get_mut(&id(31)).unwrap().flash = true;
    let (live, _) = Live::start(Arc::new(s.clone()));
    assert!(live.snapshot().is_empty());
    let do_it = |c| live.apply(c).unwrap();
    for cue in ["Front Lights", "Back", "001 Intro"] {
        do_it(Command::Activate { cue: cue.into(), fade: None });
    }
    do_it(Command::CueLevel { cue: "Front Lights".into(), level: 0.3 });
    do_it(Command::PresetOn { preset: id(22) });
    do_it(Command::Master { level: 0.8 });
    do_it(Command::Modify { of: s.cues[&id(30)].modifiers.id, modifier: Modifier::Speed, value: Some(1.5) });
    do_it(Command::SetFixtures { fixtures: vec!["L1".into()], values: [("dimmer".to_string(), json!(0.4))].into(), leds: vec![] });
    let saved = live.snapshot();
    assert_eq!((saved.cues.clone(), saved.waiting.clone()), (vec![(id(30), 0.3)], vec![id(40)]), "a flash cue is only on while held");
    live.stop();

    // Through a file, into a show where one cue is gone.
    let text = serde_json::to_string(&saved).unwrap();
    let back: lichtwerk_live::Snapshot = serde_json::from_str(&text).unwrap();
    assert_eq!(back, saved);
    let (live, _) = Live::start(Arc::new(s.clone()));
    live.restore(&back);
    assert_eq!(live.snapshot(), saved);
    live.stop();
    s.pages[0].cues.retain(|c| *c != id(30));
    s.pages[0].frames.clear();
    s.cues.remove(&id(30));
    let (live, _) = Live::start(Arc::new(s));
    live.restore(&back);
    assert_eq!((on(&live), live.snapshot().modifiers.len(), live.read(|e| e.master)), (vec![], 0, 0.8));
    // What is on for a trial is not what the lights show.
    live.apply(Command::Blind { on: true, keep: true }).unwrap();
    live.apply(Command::Master { level: 0.1 }).unwrap();
    assert_eq!(live.snapshot().master, 0.8);
    live.stop();
}

#[test]
fn spread_group_and_paste() {
    let mut s = show();
    let strip = patch::generic().into_iter().find(|p| p.per_pixel).unwrap();
    let led = s.add_lights(patch::NewLights { profile: strip, mode: 0, name: "Strip".into(), count: 1, pixels: 5, universe: 1, address: 100 }).unwrap()[0];
    let (live, _) = Live::start(Arc::new(s));
    let call = |name: &str, args: Json| mcp::rpc(&live, true, &json!({ "id": 1, "method": "tools/call", "params": { "name": name, "arguments": args } })).unwrap()["result"].clone();
    let ok = |name: &str, args: Json| { let r = call(name, args); assert_eq!(r["isError"], false, "{r}"); };
    let hand = |id: Uuid| live.read(|e| e.overrides.get(&id).cloned()).unwrap_or_default();
    let dim = |n: u128| hand(id(n)).all.get(&Prop::Dimmer).and_then(Value::num);

    ok("group_lights", json!({ "fixtures": ["L0", "L1", "L2"], "name": "Row" }));
    ok("spread_lights", json!({ "fixtures": ["row"], "what": "dimmer", "values": [0, 1] }));
    assert_eq!([10, 11, 12].map(dim), [Some(0.0), Some(0.5), Some(1.0)]);
    ok("spread_lights", json!({ "fixtures": ["Row"], "what": "dimmer", "values": [0.2, 0.8], "along": { "mirror": true } }));
    assert_eq!([10, 11, 12].map(dim), [Some(0.2), Some(0.8), Some(0.2)]);
    assert!(call("list_fixtures", json!({}))["content"][0]["text"].as_str().unwrap().contains("\"group\":\"Row\""));

    // Down to single LEDs; lights without colour are passed over.
    ok("spread_lights", json!({ "fixtures": ["Row", "Strip"], "what": "color", "values": ["#ff0000", "#0000ff"], "along": { "each_led": true } }));
    let look = hand(led);
    assert_eq!((look.beams[&0][&Prop::Color].clone(), look.beams[&2][&Prop::Color].clone()), (Value::Rgb([1.0, 0.0, 0.0]), Value::Rgb([128.0 / 255.0, 0.0, 128.0 / 255.0])));
    // A new colour for the whole light replaces those of its LEDs.
    ok("set_lights", json!({ "fixtures": ["Strip"], "values": { "color": "#00ff00" } }));
    assert!(hand(led).beams.is_empty());

    for bad in [
        json!({ "fixtures": ["Row"], "what": "color", "values": ["#ff0000", "#0000ff"] }), json!({ "fixtures": ["Row"], "what": "dimmer", "values": [1] }),
        json!({ "fixtures": ["Row"], "what": "dimmer", "values": [0, "x"] }), json!({ "fixtures": ["Row"], "what": "dimmer", "values": [0, 1], "at": [0, 7] }),
        json!({ "fixtures": ["Nobody"], "what": "dimmer", "values": [0, 1] }),
    ] {
        assert_eq!(call("spread_lights", bad.clone())["isError"], true, "{bad}");
    }

    // What an effect or cue does can be copied, not only what was set by hand.
    live.apply(Command::ClearFixtures { fixtures: vec![], leds: vec![] }).unwrap();
    live.apply(Command::Activate { cue: "Front Lights".into(), fade: Some(0.0) }).unwrap();
    std::thread::sleep(Duration::from_millis(80));
    let (look, beams) = live.copy_light(id(10)).unwrap();
    live.apply(Command::Paste { fixtures: vec![id(12), led], look, beams }).unwrap();
    assert_eq!((dim(12), hand(led).all[&Prop::Dimmer].num()), (Some(1.0), Some(1.0)));
    ok("group_lights", json!({ "fixtures": ["L1"], "group": false }));
    assert!(live.show().groups.is_empty());
    live.stop();
}

#[test]
fn the_end_of_a_show() {
    struct Tape(Arc<std::sync::Mutex<Vec<[u8; 512]>>>);
    impl lichtwerk_output::Output for Tape {
        fn send(&mut self, _: u16, dmx: &[u8; 512]) -> std::io::Result<()> {
            self.0.lock().unwrap().push(*dmx);
            Ok(())
        }
    }
    let head = patch::generic().into_iter().find(|p| {
        let has = |f: Function| p.modes[0].channels.iter().any(|c| c.function == f);
        has(Function::Pan) && has(Function::Dimmer)
    }).unwrap();
    let at = |f: Function| head.modes[0].channels.iter().find(|c| c.function == f).unwrap().offset as usize;
    let (pan, dim) = (at(Function::Pan), at(Function::Dimmer));
    let mut s = Show::default();
    s.add_page("Main");
    let light = s.add_lights(patch::NewLights { profile: head.clone(), mode: 0, name: "Head".into(), count: 1, pixels: 1, universe: 1, address: 0 }).unwrap()[0];
    let mut look = |name: &str, dimmer: f64, pan: f64| {
        let p = Uuid::new_v4();
        let all = [(Prop::Dimmer, Value::Num(dimmer)), (Prop::Pan, Value::Num(pan))].into();
        s.presets.insert(p, Preset { name: name.into(), body: PresetBody::Look { look: [(light, FixtureLook { all, beams: Default::default() })].into(), effects: vec![] } });
        s.add_button(0, name, vec![p], None).unwrap()
    };
    let (play, home) = (look("Play", 1.0, -90.0), look("Home", 0.5, 90.0));
    s.cues.get_mut(&home).unwrap().shutdown = true;
    s.cues.get_mut(&home).unwrap().guarded = true;

    let (live, thread) = Live::start(Arc::new(s));
    let tape = Arc::new(std::sync::Mutex::new(vec![]));
    live.add_output("tape".into(), Box::new(Tape(tape.clone())));
    live.apply(Command::Activate { cue: play.to_string(), fade: Some(0.0) }).unwrap();
    std::thread::sleep(Duration::from_millis(100));
    // Another show opens: the old one ends as it should, and nothing of it comes after.
    let other = Show::clone(&live.show());
    live.load(Arc::new(other));
    let end = |from: usize| {
        let t = tape.lock().unwrap();
        let first = from + t[from..].iter().position(|f| f[dim] == 127).unwrap_or_else(|| panic!("the last cue is not lit: {:?}", t[from..].iter().map(|f| (f[dim], f[pan])).collect::<Vec<_>>()));
        let dark = first + t[first..].iter().position(|f| f[dim] == 0).unwrap();
        assert!((18..=20).contains(&(dark - first)), "for half a second: {}", dark - first);
        assert_eq!(t[dark][pan], t[first][pan], "dark, but still in place");
        assert_ne!(t[dark][pan], 0);
        assert!(t[dark..].iter().all(|f| f[dim] == 0));
        t.len()
    };
    std::thread::sleep(Duration::from_millis(60));
    let from = end(0);
    live.stop();
    thread.join().unwrap();
    end(from);

    // The lock: cues play, but not the one that is kept.
    let (live, _) = Live::start(live.show());
    let hand = || Command::SetFixtures { fixtures: vec!["Head".into()], values: [("dimmer".to_string(), json!(1))].into(), leds: vec![] };
    live.set_guard(lichtwerk_live::Guard::NoEdits);
    live.apply(Command::Toggle { cue: "Play".into(), fade: None }).unwrap();
    for c in [Command::Toggle { cue: "home".into(), fade: None }, Command::CueLevel { cue: home.to_string(), level: 1.0 }] {
        assert!(live.apply(c).unwrap_err().contains("locked"));
    }
    live.apply(hand()).unwrap();
    assert!(live.save_preset("x").is_err() && live.new_cue(0, "x", None, lichtwerk_live::Place::Button(None)).is_err());
    let r = mcp::rpc(&live, true, &json!({ "id": 1, "method": "tools/call", "params": { "name": "delete_cue", "arguments": { "cue": "Play" } } })).unwrap();
    assert!(r["result"]["isError"] == true && r.to_string().contains("locked"), "{r}");
    live.set_guard(lichtwerk_live::Guard::LiveOnly);
    assert!(live.apply(hand()).is_err());
    live.apply(Command::Master { level: 0.5 }).unwrap();
    live.set_guard(lichtwerk_live::Guard::Open);
    let r = mcp::rpc(&live, true, &json!({ "id": 1, "method": "tools/call", "params": { "name": "edit_cue", "arguments": { "cue": "Play", "at_start": true, "at_end": true } } })).unwrap();
    assert_eq!(r["result"]["isError"], false, "{r}");
    assert!(live.show().cues[&play].startup && live.show().cues[&play].shutdown);
    live.stop();
}

#[test]
fn assistant_sets_leds_defaults_and_curves() {
    let mut s = show();
    let strip = patch::generic().into_iter().find(|p| p.name == "LED strip").unwrap();
    let id = s.add_lights(patch::NewLights { profile: strip, mode: 0, name: "Strip".into(), count: 1, pixels: 6, universe: 1, address: 100 }).unwrap()[0];
    let (live, _) = Live::start(Arc::new(s));
    let ask = |name: &str, a: Json| {
        let r = mcp::rpc(&live, true, &json!({ "id": 1, "method": "tools/call", "params": { "name": name, "arguments": a } })).unwrap()["result"].clone();
        (r["isError"].as_bool().unwrap(), r["content"][0]["text"].as_str().unwrap().to_string())
    };
    let ok = |name: &str, a: Json| {
        let (bad, text) = ask(name, a);
        assert!(!bad, "{name}: {text}");
        text
    };
    assert!(ok("list_fixtures", json!({})).contains(r#""leds":{"count":6"#));
    ok("set_lights", json!({ "fixtures": ["Strip"], "leds": [1, 6], "values": { "color": "#ff0000", "dimmer": 1 } }));
    let hand = || live.read(|e| e.overrides.get(&id).cloned().unwrap_or_default());
    assert_eq!(hand().beams.keys().copied().collect::<Vec<_>>(), [0, 5]);
    assert!(hand().all.is_empty());
    ok("clear_lights", json!({ "fixtures": ["Strip"], "leds": [6] }));
    assert_eq!(hand().beams.keys().copied().collect::<Vec<_>>(), [0]);
    // A wrong number or a light without LEDs changes nothing.
    for (who, leds) in [("Strip", json!([7])), ("Strip", json!([0])), ("L0", json!([1]))] {
        assert!(ask("set_lights", json!({ "fixtures": [who], "leds": leds, "values": { "dimmer": 1 } })).0);
    }
    assert_eq!(hand().beams.len(), 1);
    ok("clear_lights", json!({}));

    ok("set_defaults", json!({ "fixtures": ["L0", "L1"], "values": { "dimmer": 0.2 } }));
    std::thread::sleep(Duration::from_millis(80));
    assert_eq!(live.read(|e| e.resolved()[&Uuid::from_u128(10)][0][&Prop::Dimmer].clone()), Value::Num(0.2));
    assert!(ok("list_fixtures", json!({})).contains(r#""own_defaults":["dimmer"]"#));
    ok("set_defaults", json!({ "fixtures": ["L0"], "reset": ["dimmer"] }));
    assert_eq!(live.show().defaults.len(), 1);
    ok("undo", json!({}));
    assert_eq!(live.show().defaults.len(), 2);
    for bad in [json!({ "fixtures": ["L0"] }), json!({ "fixtures": ["L0"], "values": { "dimmer": 2 } }), json!({ "fixtures": ["L2"], "reset": [] }), json!({ "fixtures": ["L0"], "reset": ["smell"] })] {
        assert!(ask("set_defaults", bad.clone()).0, "took {bad}");
    }

    ok("edit_cue", json!({ "cue": "Back", "own_curves": [{ "features": ["color"], "fixtures": ["L1"], "in": "steps" }, { "features": ["dimmer"], "in": "early", "out": "smooth" }] }));
    let c = live.show().cues[&Uuid::from_u128(31)].clone();
    assert_eq!((c.fade_in_parts.len(), c.fade_out_parts.len(), c.fade_in_parts[0].lights.clone()), (2, 1, vec![Uuid::from_u128(11)]));
    assert!(ok("list_cues", json!({})).contains(r#""in":"steps""#));
    assert!(ask("edit_cue", json!({ "cue": "Back", "own_curves": [{ "features": ["smell"], "in": "steps" }] })).0);
    ok("create_sequence", json!({ "name": "S", "steps": [{ "preset": "P0", "fade": 1, "fade_curve": "early" }, { "preset": "P1" }], "own_curves": [{ "features": ["dimmer"], "curve": "smooth" }] }));
    assert!(ok("list_presets", json!({})).contains(r#""curve":"smooth""#));
    live.stop();
}

#[test]
fn assistant_reuses_effects() {
    let (live, _) = Live::start(Arc::new(show()));
    let ask = |name: &str, a: Json| {
        let r = mcp::rpc(&live, true, &json!({ "id": 1, "method": "tools/call", "params": { "name": name, "arguments": a } })).unwrap()["result"].clone();
        (r["isError"].as_bool().unwrap(), r["content"][0]["text"].as_str().unwrap().to_string())
    };
    let ok = |name: &str, a: Json| {
        let (bad, text) = ask(name, a);
        assert!(!bad, "{name}: {text}");
        text
    };
    let effect = |name: &str| match live.show().presets.values().find(|p| p.name == name).map(|p| p.body.clone()) {
        Some(PresetBody::Look { effects, .. }) => effects[0].clone(),
        _ => panic!("no preset {name}"),
    };
    assert!(ask("create_effect", json!({ "template": "Swell", "fixtures": ["L0"] })).1.contains("no templates"));
    ok("create_effect", json!({ "effect": "wave", "fixtures": ["L0", "L1"], "name": "One", "seconds": 7, "offset": 0.5 }));
    ok("create_effect", json!({ "like": "One", "fixtures": ["L2"], "name": "Two" }));
    assert_eq!((effect("Two").length, effect("Two").lights()), (EffectLength::Seconds(7.0), [id(12)].into()));
    ok("edit_effect", json!({ "preset": "One", "save_template": "Swell" }));
    assert_eq!(live.show().templates.len(), 1);
    ok("create_effect", json!({ "template": "swell", "fixtures": ["L0", "L1", "L2"], "beats": 4 }));
    assert_eq!((effect("Swell").length, effect("Swell").lights().len()), (EffectLength::Beats(4.0), 3));
    assert!(ask("create_effect", json!({ "template": "Nope", "fixtures": ["L0"] })).1.contains("Swell"));
    // One source, and one that has effects.
    assert!(ask("create_effect", json!({ "fixtures": ["L0"] })).0);
    assert!(ask("create_effect", json!({ "effect": "wave", "like": "One", "fixtures": ["L0"] })).0);
    assert!(ask("create_effect", json!({ "like": "P0", "fixtures": ["L0"] })).1.contains("no effects"));
    let all: Json = serde_json::from_str(&ok("list_presets", json!({}))).unwrap();
    let p0 = all.as_array().unwrap().iter().find(|p| p["name"] == "P0").unwrap();
    assert_eq!(p0["in_cues"], json!(["Front Lights"]));
    live.stop();
}

#[test]
fn the_log_tells_what_came_of_each_message() {
    use lichtwerk_live::{log::{Came, Kind}, midi::Midi, os2l::Os2l};
    use lichtwerk_core::midi::{Action, Binding, Control};
    let mut s = Show::default();
    s.midi.push(Binding::new(None, Control::Cc { channel: 1, cc: 7, value: None }, Action::Master));
    let (live, _) = Live::start(Arc::new(s));
    let (m, o) = (Midi::new(live.clone()), Os2l::new(live.clone()));
    m.receive("Pad", &[0xb0, 7, 127]);
    assert_eq!(live.log.since(0), None, "nobody looks");
    live.log.set_on(true);
    m.receive("Pad", &[0xb0, 7, 64]);
    m.receive("Pad", &[0x90, 5, 100]);
    m.receive("Pad", &[0xf8]);
    m.receive("Pad", &[0xf0, 1, 2, 0xf7]);
    m.dmx(2, &[0, 0]);
    m.dmx(2, &[0, 9]);
    o.receive(&serde_json::json!({ "evt": "beat", "bpm": 120.0, "pos": 0 }));
    o.receive(&serde_json::json!({ "evt": "btn", "name": "Nope" }));
    // Over the network, only on this computer.
    let to = osc::serve(live.clone(), "127.0.0.1:0".parse().unwrap()).unwrap();
    let us = std::net::UdpSocket::bind("127.0.0.1:0").unwrap();
    let say = |addr: &str, args| us.send_to(&rosc::encoder::encode(&rosc::OscPacket::Message(rosc::OscMessage { addr: addr.into(), args })).unwrap(), to).unwrap();
    say("/output/master", vec![rosc::OscType::Float(0.5)]);
    say("/output/nonsense", vec![]);
    us.send_to(b"hello", to).unwrap();
    let start = std::time::Instant::now();
    let all = loop {
        let all = live.log.since(0).unwrap().1;
        if all.len() == 9 { break all }
        assert!(start.elapsed().as_secs() < 5, "{all:#?}");
        std::thread::sleep(std::time::Duration::from_millis(5));
    };
    let told: Vec<(Kind, &str)> = all.iter().map(|e| (e.kind.unwrap(), e.what.as_str())).collect();
    assert_eq!(told[..4], [(Kind::Midi, "Control 7, channel 1: 64"), (Kind::Midi, "Note 5, channel 1: 100"), (Kind::Midi, "f0 01 02 f7"), (Kind::Dmx, "DMX channel 2, universe 2: 9")]);
    assert_eq!((told[6], told[7].1, told[8].1), ((Kind::Osc, "/output/master 0.5"), "/output/nonsense", "5 bytes"));
    let good: Vec<bool> = all.iter().map(|e| matches!(e.came, Came::Done(_))).collect();
    assert_eq!(good, [true, false, false, false, true, false, true, false, false]);
    assert_eq!(all[1].came, Came::Nothing("nothing is assigned to this"));
    for i in [5, 7, 8] {
        assert!(matches!(all[i].came, Came::Failed(_)), "{:?}", all[i]);
    }
    live.stop();
}
