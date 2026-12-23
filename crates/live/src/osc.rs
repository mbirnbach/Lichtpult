//! OSC over UDP and TCP, with the addresses Lightkey documents in its user guide, so
//! existing QLab, TouchOSC and Ableton setups keep working.

use crate::{log::{Came, Kind}, view, Command, Live};
use lichtpult_core::*;
use rosc::{OscPacket, OscType};
use std::{collections::BTreeSet, io::{self, Read}, net::{SocketAddr, TcpListener, TcpStream, UdpSocket}, sync::Arc};
use uuid::Uuid;

/// Lightkey's default.
pub const PORT: u16 = 21600;

/// Listens in the background. Returns the bound address.
pub fn serve(live: Arc<Live>, addr: SocketAddr) -> io::Result<SocketAddr> {
    let socket = UdpSocket::bind(addr)?;
    let bound = socket.local_addr()?;
    // Most programs use UDP, so that must not fail because of TCP.
    match TcpListener::bind(bound) {
        Ok(l) => listen(live.clone(), l),
        Err(e) => eprintln!("OSC over TCP: {e}"),
    }
    std::thread::spawn(move || {
        let mut buf = [0; 65536];
        loop {
            // Errors here are about single packets, not the socket.
            let Ok((n, from)) = socket.recv_from(&mut buf) else { continue };
            read(&live, &buf[..n], from);
        }
    });
    Ok(bound)
}

/// More than any program needs, and too few to hurt.
const MOST_CLIENTS: usize = 16;
const LONGEST: usize = 65536;

fn listen(live: Arc<Live>, l: TcpListener) {
    std::thread::spawn(move || {
        let here = Arc::new(());
        for s in l.incoming() {
            // Out of file handles, this would spin.
            let Ok(s) = s else { std::thread::sleep(std::time::Duration::from_millis(50)); continue };
            if Arc::strong_count(&here) <= MOST_CLIENTS {
                let (live, here) = (live.clone(), here.clone());
                std::thread::spawn(move || {
                    let from = s.peer_addr().unwrap_or(SocketAddr::from(([0, 0, 0, 0], 0)));
                    stream(&live, s, from);
                    drop(here);
                });
            }
        }
    });
}

fn stream(live: &Live, mut s: TcpStream, from: SocketAddr) {
    let (mut buf, mut some, mut slip) = (vec![], [0; 4096], None);
    loop {
        match s.read(&mut some) {
            Ok(0) => return,
            Ok(n) => buf.extend(&some[..n]),
            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
            Err(_) => return,
        }
        let Some(all) = unpack(&mut buf, &mut slip) else { return };
        all.iter().for_each(|p| read(live, p, from));
    }
}

fn read(live: &Live, bytes: &[u8], from: SocketAddr) {
    match rosc::decoder::decode_udp(bytes) {
        Ok((_, p)) => packet(live, p, from, 0),
        Err(_) => live.log.add(Kind::Osc, || (from.to_string(), format!("{} bytes", bytes.len()), Came::Failed("this is not OSC".into()))),
    }
}

/// As people write it: address, then the values.
fn written(addr: &str, args: &[OscType]) -> String {
    args.iter().fold(addr.to_string(), |s, a| s + " " + &match a {
        OscType::String(s) => format!("\"{s}\""),
        OscType::Bool(b) => b.to_string(),
        a => number(a).map_or("?".into(), |n| ((n * 1e4).round() / 1e4).to_string()),
    })
}

/// Takes whole packets off the front. OSC 1.1 ends each with a mark (SLIP),
/// 1.0 puts its length before it, whose first byte is always 0 here. `None`
/// if this cannot be OSC.
fn unpack(buf: &mut Vec<u8>, slip: &mut Option<bool>) -> Option<Vec<Vec<u8>>> {
    const END: u8 = 0xc0;
    let mut out = vec![];
    let mut from = 0;
    if let Some(first) = buf.first() {
        let slip = *slip.get_or_insert(*first != 0);
        if slip {
            while let Some(n) = buf[from..].iter().position(|b| *b == END) {
                let mut p = vec![];
                let mut bytes = buf[from..from + n].iter();
                while let Some(b) = bytes.next() {
                    p.push(match b {
                        0xdb => match bytes.next()? { 0xdc => END, 0xdd => 0xdb, _ => return None },
                        b => *b,
                    });
                }
                from += n + 1;
                if !p.is_empty() {
                    out.push(p);
                }
            }
        } else {
            while let Some(head) = buf.get(from..from + 4) {
                let n = u32::from_be_bytes([head[0], head[1], head[2], head[3]]) as usize;
                if n > LONGEST {
                    return None;
                }
                let Some(p) = buf.get(from + 4..from + 4 + n) else { break };
                out.push(p.to_vec());
                from += 4 + n;
            }
        }
    }
    buf.drain(..from);
    (buf.len() <= LONGEST + 4).then_some(out)
}

fn packet(live: &Live, p: OscPacket, from: SocketAddr, depth: usize) {
    match p {
        OscPacket::Message(m) => {
            let r = run(live, &m.addr, &m.args);
            if let Err(e) = &r {
                eprintln!("OSC {}: {e}", m.addr);
            }
            live.log.add(Kind::Osc, || (from.to_string(), written(&m.addr, &m.args), match r {
                Ok(done) if done.is_empty() => Came::Nothing("nothing here to change"),
                Ok(done) => Came::Done(done.join(", ")),
                Err(e) => Came::Failed(e),
            }));
        }
        OscPacket::Bundle(b) if depth < 8 => b.content.into_iter().for_each(|p| packet(live, p, from, depth + 1)),
        OscPacket::Bundle(_) => {}
    }
}

/// Runs one message. Returns how many cues, presets or pages it reached.
pub fn handle(live: &Live, addr: &str, args: &[OscType]) -> Result<usize, String> {
    run(live, addr, args).map(|done| done.len())
}

/// Tells what was done.
fn run(live: &Live, addr: &str, args: &[OscType]) -> Result<Vec<String>, String> {
    if let Some((cues, what @ ("skip" | "unskip"))) = addr.rsplit_once('/') {
        return skip(live, cues, what == "skip");
    }
    let commands = {
        let (show, active) = (live.show(), live.cues_on());
        let pages = live.pages();
        let here = Here { show: &show, pages: &pages, active: &active, args };
        match addr.split('/').nth(1) {
            Some("output" | "beat") => vec![global(live, addr, here.number())?],
            Some("fixture") => fixtures(live, &here, addr)?,
            _ => plan(&here, addr)?,
        }
    };
    // One cue that refuses must not keep the others from running.
    let (mut done, mut errors) = (vec![], vec![]);
    commands.into_iter().for_each(|c| match live.apply(c) {
        Ok(s) => done.push(s),
        Err(e) => errors.push(e),
    });
    if errors.is_empty() { Ok(done) } else { Err(errors.join("; ")) }
}

/// Lets the cuelist pass over cues, or not any more.
fn skip(live: &Live, cues: &str, on: bool) -> Result<Vec<String>, String> {
    let (show, active) = live.read(|e| (e.show_arc(), e.active_cues().into_iter().collect()));
    let pages = live.pages();
    let here = Here { show: &show, pages: &pages, active: &active, args: &[] };
    // The same cues that could be switched on by this address.
    let hits: Vec<Uuid> = plan(&here, &format!("{cues}/activate"))?.iter()
        .filter_map(|c| if let Command::Activate { cue, .. } = c { cue.parse().ok() } else { None }).collect();
    if hits.is_empty() {
        return Err("address not supported".into());
    }
    // Said twice, it is no change to undo.
    if hits.iter().any(|c| show.cues.get(c).is_some_and(|c| c.skip != on)) {
        live.edit(if on { "Skip cue" } else { "Do not skip cue" }, |s| {
            hits.iter().for_each(|c| if let Some(c) = s.cues.get_mut(c) { c.skip = on });
            Ok(())
        })?;
    }
    Ok(hits.iter().filter_map(|c| show.cues.get(c)).map(|c| format!("{} {}", c.name, if on { "is skipped" } else { "is not skipped" })).collect())
}

fn number(a: &OscType) -> Option<f64> {
    match a {
        OscType::Float(f) => Some(*f as f64),
        OscType::Double(f) => Some(*f),
        OscType::Int(i) => Some(*i as f64),
        OscType::Long(i) => Some(*i as f64),
        OscType::Bool(b) => Some(if *b { 1.0 } else { 0.0 }),
        OscType::String(s) => s.parse().ok(),
        _ => None,
    }
}

/// What a message meets.
struct Here<'a> {
    show: &'a Show,
    /// Those on show, that of the main window first.
    pages: &'a [usize],
    active: &'a BTreeSet<Uuid>,
    args: &'a [OscType],
}

impl Here<'_> {
    fn number(&self) -> Option<f64> {
        self.args.first().and_then(number)
    }

    fn word(&self) -> &str {
        match self.args.first() {
            Some(OscType::String(s)) => s.trim(),
            _ => "",
        }
    }

    /// A message for a modifier, if `key` names one.
    fn modify(&self, of: &Modifiers, key: &str) -> Option<Result<Command, String>> {
        let modifier = Modifier::named(key)?;
        let beats = |s: &str| match (s.strip_prefix('/'), s.strip_prefix(['x', 'X'])) {
            (Some(n), _) => n.trim().parse::<f64>().ok().filter(|n| *n > 0.0).map(|n| 1.0 / n),
            (_, Some(n)) => n.trim().parse().ok(),
            _ => None,
        };
        let value = match self.word() {
            "neutral" => Some(modifier.neutral()),
            "default" => None,
            w => match self.number().or_else(|| beats(w)) {
                Some(v) => Some(v),
                None => return Some(Err(format!("{key} needs a value"))),
            },
        };
        Some(Ok(Command::Modify { of: of.id, modifier, value }))
    }
}

/// Output and beat.
fn global(live: &Live, addr: &str, value: Option<f64>) -> Result<Command, String> {
    let (frozen, bpm) = live.read(|e| (e.is_frozen(), e.bpm));
    Ok(match addr {
        "/output/enterBlind" => Command::Blind { on: true, keep: true },
        "/output/exitBlind" => Command::Blind { on: false, keep: true },
        "/output/cancelBlind" => Command::Blind { on: false, keep: false },
        "/output/toggleBlind" => Command::Blind { on: !live.is_blind(), keep: true },
        "/output/freeze" => Command::Freeze { on: true },
        "/output/unfreeze" => Command::Freeze { on: false },
        "/output/toggleFreeze" => Command::Freeze { on: !frozen },
        "/output/master" => Command::Master { level: value.ok_or("master needs a value")? },
        "/beat/tap" => Command::Tap,
        "/beat/sync" => Command::Sync { downbeat: false },
        "/beat/syncDownbeat" => Command::Sync { downbeat: true },
        "/beat/halve" => Command::Tempo { bpm: bpm / 2.0 },
        "/beat/double" => Command::Tempo { bpm: bpm * 2.0 },
        "/beat/tempo" => Command::Tempo { bpm: value.ok_or("tempo needs a value")? },
        _ => return Err("address not supported".into()),
    })
}

/// Values set by hand.
fn fixtures(live: &Live, here: &Here, addr: &str) -> Result<Vec<Command>, String> {
    let parts: Vec<&str> = addr.split('/').skip(2).collect();
    let (name, what) = match parts[..] {
        [name, "overrides", ref what @ ..] => (name, what),
        [name, "lamp" | "command", _] => (name, &parts[1..]),
        _ => return Err("address not supported".into()),
    };
    let selected = live.selected();
    let hits: Vec<&Fixture> = here.show.fixtures.iter()
        .filter(|f| if name == "selected" { selected.contains(&f.id) } else { matches(name, &f.name) }).collect();
    if hits.is_empty() {
        return Err(if name == "selected" { "no lights are selected" } else { "no light has that name" }.into());
    }
    let ids: Vec<Uuid> = hits.iter().map(|f| f.id).collect();
    match *what {
        ["lamp", on @ ("on" | "off")] => Ok(vec![Command::Tell { fixtures: ids.iter().map(Uuid::to_string).collect(), command: format!("lamp {on}") }]),
        ["command", c] => Ok(vec![Command::Tell { fixtures: ids.iter().map(Uuid::to_string).collect(), command: c.into() }]),
        ["clear"] => Ok(vec![Command::ClearFixtures { fixtures: ids.iter().map(Uuid::to_string).collect(), leds: vec![] }]),
        [key, "clear"] => {
            let own = || hits.iter().find_map(|f| setting(here.show, f, key)).map(|s| vec![extra::choice(&s.name), extra::amount(&s.name)]);
            Ok(vec![Command::ClearProps { fixtures: ids, props: cleared(key).or_else(own).ok_or("no such property")? }])
        }
        // Wheels and colours differ from light to light.
        [key] => hits.iter().map(|f| {
            let now = live.read(|e| e.resolved().get(&f.id).and_then(|b| b.first()).cloned()).unwrap_or_default();
            Ok(Command::SetProps { fixtures: vec![f.id], props: property(here, f, &now, key)?, leds: vec![] })
        }).collect(),
        _ => Err("address not supported".into()),
    }
}

/// A setting of the light's own, its name written with "_" for spaces.
fn setting(show: &Show, f: &Fixture, key: &str) -> Option<extra::Setting> {
    show.own_settings(f).into_iter().find(|s| same(&s.name, key))
}

fn same(name: &str, word: &str) -> bool {
    name.replace(' ', "_").eq_ignore_ascii_case(&word.replace(' ', "_"))
}

fn own(here: &Here, f: &Fixture, s: &extra::Setting) -> Result<Props, String> {
    let level = |n: Option<f64>| n.filter(|n| n.is_finite()).map(|n| Value::Num(n.clamp(0.0, 1.0)));
    if s.choices.is_empty() {
        return Ok([(extra::choice(&s.name), level(here.number()).ok_or_else(|| format!("{} needs a number from 0 to 1", s.name))?)].into());
    }
    let word = here.word();
    let c = s.choices.iter().map(|c| c.0.as_str()).find(|c| same(c, word)).or((word == extra::OFF).then_some(extra::OFF))
        .ok_or_else(|| format!("{} of {} has no \"{word}\"", s.name, f.name))?;
    let mut out: Props = [(extra::choice(&s.name), Value::State(c.into()))].into();
    if let Some(v) = level(here.args.get(1).and_then(number)) {
        out.insert(extra::amount(&s.name), v);
    }
    Ok(out)
}

/// Lightkey's name for a property, where ours is another.
fn renamed(key: &str) -> &str {
    match key {
        "panAngle" => "pan",
        "tiltAngle" => "tilt",
        "zoomAngle" => "zoom",
        "irisSize" => "iris",
        "frostAmount" => "frost",
        "fogAmount" => "fog",
        "shutterState" => "shutter",
        k => k,
    }
}

fn property(here: &Here, f: &Fixture, now: &Props, key: &str) -> Result<Props, String> {
    let amount = || here.number().filter(|n| n.is_finite()).ok_or_else(|| format!("{key} needs a number"));
    let level = || amount().map(|n| Value::Num(n.clamp(0.0, 1.0)));
    let one = |p: Prop, v: Value| Ok(Props::from([(p, v)]));
    let stem = key.trim_end_matches(|c: char| c.is_ascii_digit());
    let wheel = key[stem.len()..].parse::<u8>().ok().and_then(|n| n.checked_sub(1));
    // Places on a wheel count from 1.
    let place = |func: Function| -> Result<Value, String> {
        let n = amount()?;
        let states: Vec<String> = view::states(here.show, f, func).into_iter()
            .filter(|s| !["shake:", "cycle", "rainbow"].iter().any(|p| s.starts_with(p))).collect();
        let s = (n >= 1.0).then(|| states.get(n as usize - 1)).flatten();
        s.map(|s| Value::State(s.clone())).ok_or_else(|| format!("{} has {} places there", f.name, states.len()))
    };
    match (key, stem, wheel) {
        ("on", ..) => {
            let on = here.word().eq_ignore_ascii_case("on") || here.number().is_some_and(|n| n > 0.0);
            one(Prop::Dimmer, Value::Num(if on { 1.0 } else { 0.0 }))
        }
        ("color", ..) => {
            let parts: Vec<f64> = here.args.iter().filter_map(|a| if let OscType::String(_) = a { None } else { number(a) }).collect();
            let c = match parts[..] {
                [r, g, b] => [r, g, b].map(|v| v.clamp(0.0, 1.0)),
                _ => view::rgb(&format!("#{}", here.word().trim_start_matches('#'))).ok_or("color needs three numbers or a text such as 4b0082")?,
            };
            one(Prop::Color, Value::Rgb(c))
        }
        ("hue" | "saturation" | "brightness", ..) => {
            let old = match now.get(&Prop::Color) { Some(Value::Rgb(c)) => *c, _ => [1.0; 3] };
            let mut c = lichtpult_core::modify::hsb(old);
            c[["hue", "saturation", "brightness"].iter().position(|k| *k == key).unwrap_or(0)] = amount()?.clamp(0.0, 1.0);
            one(Prop::Color, Value::Rgb(lichtpult_core::pattern::ColorModel::Hsb.rgb(c)))
        }
        (_, "color", Some(n)) => one(Prop::ColorWheel(n), place(Function::ColorWheel(n))?),
        (_, "gobo", Some(n)) => one(Prop::Gobo(n), place(Function::Gobo(n))?),
        ("dimmer" | "warmWhite" | "coolWhite" | "amber" | "lime" | "ultraviolet" | "xfadeToColor" | "focus" | "irisSize" | "frostAmount" | "fogAmount" | "vectorSpeed", ..) => {
            one(Prop::from(renamed(key).to_string()), level()?)
        }
        ("colorTemperature", ..) => {
            let v = [("color_temperature".to_string(), serde_json::json!(amount()?))].into();
            view::parse_values(here.show, f, &v)
        }
        ("greenSaturation", ..) => one(Prop::GreenSaturation, Value::Num(amount()?.clamp(-1.0, 1.0))),
        ("panAngle" | "tiltAngle" | "zoomAngle" | "strobeSpeed" | "shutterPulseSpeed" | "frostPulseSpeed" | "infinitePanSpeed" | "infiniteTiltSpeed", ..)
        | (_, "rainbowSpeed" | "goboRotationSpeed" | "goboAngle" | "goboShakeSpeed" | "goboCycleSpeed" | "prismRotationSpeed" | "prismAngle", Some(_)) => {
            one(Prop::from(renamed(key).to_string()), Value::Num(amount()?))
        }
        ("shutterState" | "frostState" | "speedMode" | "infinitePanMode" | "infiniteTiltMode", ..) | (_, "goboRotationMode" | "goboShakeMode" | "prismRotationMode", Some(_)) => {
            // The guide of Lightkey spells one of them this way.
            let w = if here.word() == "randomPurstPulse" { "randomBurstPulse" } else { here.word() };
            if w.is_empty() { Err(format!("{key} needs a word")) } else { one(Prop::from(renamed(key).to_string()), Value::State(w.into())) }
        }
        (_, "prismType", Some(_)) => {
            let n = ["none", "", "twoFacet", "threeFacet", "fourFacet", "fiveFacet", "sixFacet", "", "eightFacet"].iter().position(|w| *w == here.word()).filter(|_| !here.word().is_empty());
            let n = n.ok_or("this prism is not supported yet")?;
            one(Prop::Other(key.into()), Value::State(if n == 0 { "open".into() } else { format!("prism{n}") }))
        }
        _ => match setting(here.show, f, key) {
            Some(s) => own(here, f, &s),
            None => Err(format!("no property \"{key}\"")),
        },
    }
}

/// Everything that belongs to a property.
fn cleared(key: &str) -> Option<Vec<Prop>> {
    let stem = key.trim_end_matches(|c: char| c.is_ascii_digit());
    let n = &key[stem.len()..];
    let all = |names: &[&str]| Some(names.iter().map(|s| Prop::from(format!("{s}{n}"))).collect());
    match (stem, key) {
        ("colorWheel", _) => all(&["colorWheel", "rainbowSpeed"]),
        ("gobo" | "goboWheel", _) if !n.is_empty() => all(&["gobo", "goboRotationMode", "goboRotationSpeed", "goboAngle", "goboShakeMode", "goboShakeSpeed", "goboCycleSpeed"]),
        ("prism" | "prismWheel", _) if !n.is_empty() => all(&["prismType", "prismRotationMode", "prismRotationSpeed", "prismAngle"]),
        (_, "color") => all(&["color", "warmWhite", "coolWhite", "amber", "lime", "ultraviolet", "colorTemperature", "greenSaturation", "xfadeToColor"]),
        (_, "position" | "panTilt") => all(&["pan", "tilt", "infinitePanMode", "infinitePanSpeed", "infiniteTiltMode", "infiniteTiltSpeed"]),
        (_, "shutter" | "shutterStrobe") => all(&["shutter", "strobeSpeed", "shutterPulseSpeed"]),
        (_, "frost") => all(&["frost", "frostState", "frostPulseSpeed"]),
        (_, "speed" | "movementSpeed" | "panTiltSpeed") => all(&["speedMode", "vectorSpeed"]),
        (_, "dimmer" | "focus" | "zoom" | "iris" | "fog") => all(&[stem]),
        _ => None,
    }
}

fn plan(here: &Here, addr: &str) -> Result<Vec<Command>, String> {
    let (show, page, active, value) = (here.show, here.pages[0], here.active, here.number());
    let unknown = || "address not supported".to_string();
    let parts: Vec<&str> = addr.strip_prefix('/').ok_or_else(unknown)?.split('/').collect();
    let nothing = |v: Vec<Command>| if v.is_empty() { Err("nothing has that name".to_string()) } else { Ok(v) };
    match parts[..] {
        ["palette", ref path @ .., action] => {
            let mut hits = vec![];
            palette(show, &show.palette, path, &mut hits);
            hits.into_iter().map(|preset| Ok(match action {
                "activate" | "start" => Command::PresetOn { preset },
                "deactivate" | "stop" => Command::PresetOff { preset },
                "toggle" => Command::TogglePreset { preset },
                _ => return Err(unknown()),
            })).collect::<Result<_, _>>().and_then(nothing)
        }
        ["live", action] => cuelist(here, page, action, value),
        ["live", name, ref rest @ ..] => {
            let pages = show.pages.iter().enumerate()
                .filter(|(i, p)| if name == "selected" { *i == page } else { matches(name, &p.name) });
            let mut out = vec![];
            for (i, p) in pages {
                let framed = |n: &str| p.frames.iter().filter(|f| matches(n, &f.name)).flat_map(|f| f.cues.clone()).collect::<Vec<_>>();
                match *rest {
                    ["cuelist", key] if Modifier::named(key).is_some() => out.extend(here.modify(&p.modifiers, key).transpose()?),
                    ["frame", frame, key] if Modifier::named(key).is_some() => {
                        for f in p.frames.iter().filter(|f| matches(frame, &f.name)) {
                            out.extend(here.modify(&f.modifiers, key).transpose()?);
                        }
                    }
                    ["select"] => out.push(Command::Page { page: p.name.clone(), fade: value }),
                    ["cuelist", action] => out.extend(cuelist(here, i, action, value)?),
                    ["frame", frame, action @ ("nextCue" | "previousCue")] => {
                        let cues = framed(frame);
                        out.extend(neighbour(&cues, active, action == "previousCue").map(|cue| Command::Activate { cue: cue.to_string(), fade: value }));
                    }
                    ["frame", frame, "cue", cue, action] => cue_commands(here, &framed(frame), cue, action, &mut out)?,
                    ["cue", cue, action] => {
                        let all: Vec<Uuid> = p.cues.iter().chain(&p.cuelist).copied().collect();
                        cue_commands(here, &all, cue, action, &mut out)?;
                    }
                    _ => return Err(unknown()),
                }
            }
            nothing(out)
        }
        _ => Err(unknown()),
    }
}

fn cue_commands(
    here: &Here, among: &[Uuid], name: &str, action: &str, out: &mut Vec<Command>,
) -> Result<(), String> {
    let (show, active, value) = (here.show, here.active, here.number());
    for id in among {
        let hit = if name == "active" { active.contains(id) } else { show.cues.get(id).is_some_and(|c| matches(name, &c.name)) };
        if !hit {
            continue;
        }
        if let Some(c) = show.cues.get(id).and_then(|c| here.modify(&c.modifiers, action)) {
            out.push(c?);
            continue;
        }
        let (cue, fade) = (id.to_string(), value);
        out.push(match action {
            "activate" => Command::Activate { cue, fade },
            // "Everything off" also names cues that are already off.
            "deactivate" => Command::Deactivate { cue, fade },
            "toggle" => Command::Toggle { cue, fade },
            "intensity" => Command::CueLevel { cue, level: value.ok_or("intensity needs a value")? },
            _ => return Err(format!("\"{action}\" is not supported yet")),
        });
    }
    Ok(())
}

fn cuelist(here: &Here, at: usize, action: &str, fade: Option<f64>) -> Result<Vec<Command>, String> {
    let (show, active, main) = (here.show, here.active, at == here.pages[0]);
    let list = show.pages.get(at).map(|p| &p.cuelist).filter(|l| !l.is_empty()).ok_or("this page has no cuelist")?;
    let on = |cue: Uuid| Command::Activate { cue: cue.to_string(), fade };
    let current = list.iter().find(|c| active.contains(c)).copied();
    // Pages on show have the full transport, others only what can wait.
    if here.pages.contains(&at) {
        let page = (!main).then(|| show.pages[at].name.clone());
        return Ok(vec![match action {
            "nextCue" | "previousCue" => Command::Go { page, back: action == "previousCue", fade },
            "start" => Command::RunCuelist { page, on: Some(true) },
            "stop" => Command::RunCuelist { page, on: Some(false) },
            "toggle" => Command::RunCuelist { page, on: None },
            "pause" => Command::PauseCuelist { page, on: Some(true) },
            "resume" => Command::PauseCuelist { page, on: Some(false) },
            "togglePaused" => Command::PauseCuelist { page, on: None },
            "xfade" if !main => return Err("only the cuelist in the main window can be faded by hand".into()),
            "xfade" => Command::Crossfade { level: fade.ok_or("xfade needs a value")?, back: false, pick_up: false },
            _ => return Err(format!("\"{action}\" is not supported yet")),
        }]);
    }
    let stop = current.map(|cue| Command::Deactivate { cue: cue.to_string(), fade });
    Ok(match action {
        "nextCue" | "previousCue" => neighbour(list, active, action == "previousCue").map(on),
        "start" if current.is_some() => None,
        "start" => Some(on(list[0])),
        "stop" => stop,
        "toggle" => stop.or(Some(on(list[0]))),
        "pause" | "resume" | "togglePaused" => current.map(|_| Command::PauseCuelist {
            page: Some(show.pages[at].name.clone()),
            on: match action { "pause" => Some(true), "resume" => Some(false), _ => None },
        }),
        _ => return Err(format!("\"{action}\" is not supported yet")),
    }.into_iter().collect())
}

fn neighbour(cues: &[Uuid], active: &BTreeSet<Uuid>, back: bool) -> Option<Uuid> {
    match (cues.iter().position(|c| active.contains(c)), back) {
        (Some(i), true) => cues.get(i.checked_sub(1)?).copied(),
        (Some(i), false) => cues.get(i + 1).copied(),
        (None, back) => if back { cues.last() } else { cues.first() }.copied(),
    }
}

/// `path` is what is left of the address; an empty part comes from `//` and
/// looks at every level below.
fn palette(show: &Show, nodes: &[PaletteNode], path: &[&str], hits: &mut Vec<Uuid>) {
    let [first, rest @ ..] = path else { return };
    let name = |n: &PaletteNode| match n {
        PaletteNode::Group { name, .. } => name.clone(),
        PaletteNode::Preset(p) => show.presets.get(p).map_or(String::new(), |p| p.name.clone()),
    };
    for n in nodes {
        if first.is_empty() {
            // `//` at the end means everything below.
            let any = rest.is_empty() || rest.iter().all(|r| r.is_empty());
            palette(show, std::slice::from_ref(n), if any { &["*"] } else { rest }, hits);
            if let PaletteNode::Group { children, .. } = n {
                palette(show, children, path, hits);
            }
        } else if matches(first, &name(n)) {
            match n {
                PaletteNode::Preset(p) if rest.is_empty() && !hits.contains(p) => hits.push(*p),
                PaletteNode::Group { children, .. } if !rest.is_empty() => palette(show, children, rest, hits),
                _ => {}
            }
        }
    }
}

/// OSC address pattern against a name. Underscores in the pattern stand for spaces.
fn matches(pattern: &str, name: &str) -> bool {
    fn go(p: &[char], n: &[char]) -> bool {
        let Some(&c) = p.first() else { return n.is_empty() };
        let until = |end: char| p.iter().position(|x| *x == end);
        match c {
            '*' => {
                let rest = &p[p.iter().take_while(|c| **c == '*').count()..];
                (0..=n.len()).any(|i| go(rest, &n[i..]))
            }
            '?' => !n.is_empty() && go(&p[1..], &n[1..]),
            '[' if until(']').is_some() => {
                let end = until(']').unwrap_or(0);
                let (not, set) = match &p[1..end] { ['!', set @ ..] => (true, set), set => (false, set) };
                let Some(x) = n.first() else { return false };
                let mut hit = false;
                let mut i = 0;
                while i < set.len() {
                    if set.get(i + 1) == Some(&'-') && i + 2 < set.len() {
                        hit |= (set[i]..=set[i + 2]).contains(x);
                        i += 3;
                    } else {
                        hit |= set[i] == *x;
                        i += 1;
                    }
                }
                hit != not && go(&p[end + 1..], &n[1..])
            }
            '{' if until('}').is_some() => {
                let end = until('}').unwrap_or(0);
                p[1..end].split(|c| *c == ',').any(|alt| {
                    n.len() >= alt.len() && alt.iter().zip(n).all(|(a, b)| same(*a, *b)) && go(&p[end + 1..], &n[alt.len()..])
                })
            }
            _ => n.first().is_some_and(|x| same(c, *x)) && go(&p[1..], &n[1..]),
        }
    }
    fn same(p: char, n: char) -> bool {
        p == n || p == '_' && n == ' '
    }
    // Long patterns full of stars would take forever to try.
    if pattern.len() > 200 || pattern.matches('*').count() > 6 {
        return false;
    }
    go(&pattern.chars().collect::<Vec<_>>(), &name.chars().collect::<Vec<_>>())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn packets_from_a_stream() {
        let mut slip = None;
        let mut b = b"\xc0/a\0\0\xc0/b\xdb\xdc\xdb\xdd\xc0/c".to_vec();
        assert_eq!(unpack(&mut b, &mut slip).unwrap(), [b"/a\0\0".to_vec(), b"/b\xc0\xdb".to_vec()]);
        b.push(0xc0);
        assert_eq!(unpack(&mut b, &mut slip).unwrap(), [b"/c".to_vec()]);
        let mut slip = None;
        let mut b = b"\0\0\0\x02/a\0\0\0\x02/".to_vec();
        assert_eq!(unpack(&mut b, &mut slip).unwrap(), [b"/a".to_vec()]);
        b.push(b'b');
        assert_eq!(unpack(&mut b, &mut slip).unwrap(), [b"/b".to_vec()]);
        assert!(unpack(&mut b"\0\xff\xff\xff".to_vec(), &mut None).is_none(), "far too long");
        assert!(unpack(&mut vec![b'/'; LONGEST + 5], &mut None).is_none());
        assert!(unpack(&mut b"/a\xdb\xc0".to_vec(), &mut None).is_none());
    }

    #[test]
    fn patterns_from_the_guide() {
        for (p, n) in [
            ("Front_Lights_On", "Front Lights On"), ("071*", "071 Intro"), ("Fab_[46]", "Fab 6"), ("Fab_[4-6]", "Fab 5"),
            ("Fab_[!4-6]", "Fab 7"), ("Fab_{Four,Six}", "Fab Six"), ("*", ""), ("F?b", "Fab"), ("a_b", "a_b"),
        ] {
            assert!(matches(p, n), "{p} {n}");
        }
        for (p, n) in [("red", "Red"), ("Fab_[4-6]", "Fab 7"), ("Fab_[!4-6]", "Fab 5"), ("Fab_{Four,Six}", "Fab Five"), ("Re", "Red"), ("[", "a")] {
            assert!(!matches(p, n), "{p} {n}");
        }
    }
}
