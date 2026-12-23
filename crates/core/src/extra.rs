//! What a light brings along beyond the usual: settings by a name of their own,
//! such as built-in programs, and commands it needs to hear for a few seconds,
//! such as a reset or its lamp going on.
//!
//! Settings are values like any other and can be in presets. Commands cannot.

use crate::model::*;
use serde::{Deserialize, Serialize};

pub const LAMP_ON: &str = "lampOn";
pub const LAMP_OFF: &str = "lampOff";

/// How long a command is sent if the light type does not say.
pub const HOLD: f64 = 5.0;

/// Takes a setting back to where the light has it by itself.
pub const OFF: &str = "off";

/// The value of a setting: the name of a choice, or 0..1.
pub fn choice(name: &str) -> Prop {
    Prop::Other(format!("own:{name}"))
}

/// How much of the choice, 0..1, for choices that can be more or less.
pub fn amount(name: &str) -> Prop {
    Prop::Other(format!("ownLevel:{name}"))
}

/// Only the engine answers to this. In a preset it does nothing.
pub fn command() -> Prop {
    Prop::Other("command".into())
}

/// The setting a value belongs to.
pub fn setting_of(p: &Prop) -> Option<&str> {
    match p {
        Prop::Other(s) => s.strip_prefix("own:").or_else(|| s.strip_prefix("ownLevel:")),
        _ => None,
    }
}

/// A command in words.
pub fn command_name(c: &str) -> &str {
    match c {
        LAMP_ON => "Lamp on",
        LAMP_OFF => "Lamp off",
        c => c,
    }
}

/// A setting of a light, for people to choose from.
#[derive(Clone, Debug, PartialEq)]
pub struct Setting {
    pub name: String,
    /// With whether it can be more or less. None for a plain slider.
    pub choices: Vec<(String, bool)>,
    /// Where a slider is when nobody has moved it.
    pub rest: f64,
}

impl Show {
    pub fn own_settings(&self, f: &Fixture) -> Vec<Setting> {
        let mut out: Vec<Setting> = vec![];
        for c in self.mode(f).into_iter().flat_map(|(_, m)| &m.channels) {
            let (Function::Extra(name), [rest, ranges @ ..]) = (&c.function, &c.ranges[..]) else { continue };
            if out.iter().any(|s| s.name == *name) {
                continue;
            }
            let choices = ranges.iter().filter_map(|r| Some((r.state.clone()?, r.physical.is_some()))).collect();
            let rest = ranges.first().filter(|r| r.from != r.to)
                .map_or(0.0, |r| ((rest.from as f64 - r.from as f64) / (r.to as f64 - r.from as f64)).clamp(0.0, 1.0));
            out.push(Setting { name: name.clone(), choices, rest });
        }
        out
    }

    /// Commands a light knows, with the seconds they take. Some lights have the
    /// lamp on as long as they do not hear otherwise; there "off" goes on for ever.
    pub fn commands(&self, f: &Fixture) -> Vec<(String, f64)> {
        let mut out: Vec<(String, f64)> = vec![];
        let channels = self.mode(f).into_iter().flat_map(|(_, m)| &m.channels).filter(|c| c.function == Function::Command);
        for (c, r) in channels.flat_map(|c| c.ranges.iter().map(move |r| (c, r))) {
            let Some(s) = &r.state else { continue };
            let on = c.ranges.iter().find(|r| r.state.as_deref() == Some(LAMP_ON));
            let rests_on = s == LAMP_OFF && on.is_some_and(|on| (on.from.min(on.to)..=on.from.max(on.to)).contains(&c.ranges[0].from));
            let secs = if rests_on { f64::INFINITY } else { r.physical.map_or(HOLD, |p| p.0).clamp(0.1, 30.0) };
            match out.iter_mut().find(|o| o.0 == *s) {
                Some(o) => o.1 = o.1.max(secs),
                None => out.push((s.clone(), secs)),
            }
        }
        out
    }
}

/// The command people mean by "lamp_on", "Lamp on" or "reset".
pub fn find_command<'a>(known: impl IntoIterator<Item = &'a str>, words: &str) -> Option<&'a str> {
    let plain = |s: &str| s.chars().filter(|c| c.is_alphanumeric()).collect::<String>().to_lowercase();
    let words = plain(words);
    known.into_iter().find(|c| !words.is_empty() && plain(c) == words)
}

/// What happens to lamps that can be switched, when a show begins and ends.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Lamps {
    /// On when the first connection to the lights is made.
    pub on_at_start: bool,
    /// Off when Lichtpult quits.
    pub off_at_end: bool,
}

impl Default for Lamps {
    fn default() -> Lamps {
        Lamps { on_at_start: true, off_at_end: false }
    }
}

impl Lamps {
    pub(crate) fn usual(&self) -> bool {
        *self == Lamps::default()
    }
}
