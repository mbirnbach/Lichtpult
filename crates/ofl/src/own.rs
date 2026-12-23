//! Channels, and parts of channels, that mean something only to one kind of
//! light: built-in programs and their speed, modes, resets, lamps.

use super::*;
use lichtpult_core::extra::{HOLD, LAMP_OFF, LAMP_ON};

type Job = (Function, Vec<DmxRange>);

fn text<'a>(c: &Cap<'a>, key: &str) -> Option<&'a str> {
    c.j[key].as_str().map(str::trim).filter(|s| !s.is_empty())
}

/// "ColorFade" to "Color fade"
fn words(s: &str) -> String {
    let mut out = String::new();
    for c in s.chars() {
        if c.is_uppercase() && !out.is_empty() {
            out.push(' ');
            out.extend(c.to_lowercase());
        } else {
            out.push(c);
        }
    }
    out
}

/// What the file calls a range of values.
fn name(c: &Cap) -> Option<String> {
    let mut list: Vec<String> = vec![];
    if let Some(e) = text(c, "effectName").map(String::from).or(text(c, "effectPreset").or(text(c, "shutterEffect")).map(words)) {
        list.push(e);
    }
    if let Some(s) = text(c, "comment").filter(|s| !list.iter().any(|l| l.eq_ignore_ascii_case(s))) {
        list.push(s.into());
    }
    if list.is_empty() {
        list.extend(["parameter", "speed", "duration", "time", "soundSensitivity", "fogType", "angle"].iter().find_map(|k| match &c.j[*k] {
            Json::String(s) => Some(s.trim().to_string()),
            Json::Number(n) => Some(n.to_string()),
            _ => None,
        }).filter(|s| !s.is_empty()));
    }
    if c.j["soundControlled"] == true && !list.iter().any(|l| ["sound", "music", "audio"].iter().any(|w| l.to_lowercase().contains(w))) {
        list.push("to sound".into());
    }
    (!list.is_empty()).then(|| list.join(", "))
}

/// Seconds, from "5s" or "500ms".
fn seconds(v: &Json) -> Option<f64> {
    let s = v.as_str()?.trim();
    let (n, by) = match s.strip_suffix("ms") {
        Some(n) => (n, 0.001),
        None => (s.strip_suffix('s')?, 1.0),
    };
    n.trim().parse::<f64>().ok().map(|n| n * by).filter(|n| *n > 0.0)
}

/// Something to be told once, not a state to be in.
fn command(c: &Cap) -> Option<String> {
    if !matches!(c.kind, "Maintenance" | "Generic" | "Effect") {
        return None;
    }
    let called = name(c)?;
    let low = called.to_lowercase();
    let list: Vec<&str> = low.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).collect();
    let pair = |ends: &[&str]| list.windows(2).any(|w| w[0] == "lamp" && ends.contains(&w[1]) || w[1] == "lamp" && ends.contains(&w[0]));
    // A range that does both cannot be told apart.
    match (pair(&["on", "strike", "ignite", "ignition"]), pair(&["off", "douse"])) {
        (true, false) => return Some(LAMP_ON.into()),
        (false, true) => return Some(LAMP_OFF.into()),
        _ => {}
    }
    let once = list.iter().any(|w| matches!(*w, "reset" | "resets" | "resetting" | "reboot" | "restart" | "recalibrate" | "recalibration"));
    (once || seconds(&c.j["hold"]).is_some()).then_some(called)
}

/// From less to more, if the range has two ends that differ.
fn slope(c: &Cap) -> Option<(u8, u8)> {
    if c.from == c.to {
        return None;
    }
    c.j.as_object()?.keys().filter_map(|k| k.strip_suffix("Start")).find_map(|k| match span(c.j, k) {
        Some((a, b)) if a != b => Some(if a.size() > b.size() { (c.to, c.from) } else { (c.from, c.to) }),
        _ => None,
    })
}

/// A number behind every name that is there already.
fn single(mut name: String, taken: &[DmxRange]) -> String {
    let is = |n: &str| taken.iter().any(|r| r.state.as_deref() == Some(n));
    if is(&name) {
        name = (2..).map(|i| format!("{name} {i}")).find(|n| !is(n)).unwrap_or(name);
    }
    name
}

/// What `made` leaves open on a channel. If that is nothing at all, it is
/// the whole channel.
pub(super) fn jobs(f: &Slot, made: &[Job]) -> Vec<Job> {
    if f.fine > 0 {
        return vec![];
    }
    let all = caps(f.j);
    let v = default_of(f.j);
    let rest = || range(v, v, None, None);
    let mut told = vec![rest()];
    for c in &all {
        if let Some(n) = command(c) {
            // The same command twice is still one command.
            if !told.iter().any(|r| r.state.as_ref() == Some(&n)) {
                let secs = seconds(&c.j["hold"]).unwrap_or(HOLD);
                told.push(range(c.from, c.to, Some(n), Some((secs, secs))));
            }
        }
    }
    let wheel = made.iter().any(|m| matches!(m.0, Function::ColorWheel(_)));
    let open = |c: &&Cap| command(c).is_none() && match c.kind {
        "NoFunction" => false,
        _ if made.is_empty() => true,
        "Effect" => true,
        "ColorPreset" => !wheel,
        // The shutter has no word for a strobe that listens.
        "ShutterStrobe" => c.j["soundControlled"] == true,
        _ => false,
    };
    let own: Vec<&Cap> = all.iter().filter(open).collect();
    let mut settings = vec![rest()];
    match own[..] {
        [c] if all.len() == 1 => {
            let (from, to) = slope(c).unwrap_or((c.from, c.to));
            settings.push(range(from, to, None, None));
        }
        _ => for c in own {
            let n = single(name(c).unwrap_or_else(|| words(c.kind)), &settings);
            let s = slope(c);
            let (from, to) = s.unwrap_or((c.from, c.to));
            settings.push(range(from, to, Some(n), s.map(|_| (0.0, 1.0))));
        },
    }
    let title = if f.beams.is_empty() { f.name.trim() } else { f.name.trim_end_matches(|c: char| c.is_ascii_digit() || c == ' ') };
    let title = if title.is_empty() { "Setting" } else { title };
    let mut out = vec![];
    // While a command is sent, nothing else has a say on its channel.
    if told.len() > 1 {
        out.push((Function::Command, told));
    }
    if settings.len() > 1 {
        out.push((Function::Extra(title.into()), settings));
    }
    out
}

/// Does the channel do nothing anyone would set without its programs?
pub(super) fn only(f: &Slot) -> bool {
    f.fine == 0 && caps(f.j).iter().all(|c| matches!(c.kind, "NoFunction" | "Effect" | "EffectSpeed" | "EffectDuration" | "EffectParameter"
        | "SoundSensitivity" | "Speed" | "Time" | "Generic" | "Maintenance"))
}

/// Two channels of one light can have the same name.
pub(super) fn tell_apart(channels: &mut [Channel]) {
    for i in 0..channels.len() {
        let (before, rest) = channels.split_at_mut(i);
        let Some(Channel { function: Function::Extra(name), beams, .. }) = rest.first_mut() else { continue };
        let taken = |n: &str| before.iter().any(|c| matches!(&c.function, Function::Extra(o) if o == n)
            && (c.beams.is_empty() || beams.is_empty() || c.beams.iter().any(|b| beams.contains(b))));
        if taken(name) {
            let free = (2..).map(|k| format!("{name} {k}")).find(|n| !taken(n));
            *name = free.unwrap_or_default();
        }
    }
}

/// How fast a head may move: its fast end first.
pub(super) fn move_speed(caps: &[Cap]) -> Option<Job> {
    let c = caps.iter().filter(|c| c.kind == "PanTiltSpeed" && c.len() > 1).max_by_key(|c| c.len())?;
    let (a, b) = match (span(c.j, "speed"), span(c.j, "duration")) {
        (Some((a, b)), _) => (a.size(), b.size()),
        // The longer it takes, the slower it is.
        (_, Some((a, b))) => (-a.size(), -b.size()),
        _ => return None,
    };
    if a == b {
        return None;
    }
    let (fast, slow) = if a > b { (c.from, c.to) } else { (c.to, c.from) };
    Some((Function::MoveSpeed, vec![range(fast, fast, Some("tracking".into()), None), range(fast, slow, Some("vector".into()), None)]))
}
