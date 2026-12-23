//! What MIDI messages, and DMX from a lighting desk, do in a show. Sending and
//! receiving is not in here.

use crate::{model::*, Modifier};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use uuid::Uuid;

/// Channel 16 carries Lightkey's Live Triggers, the clips it makes for Ableton Live.
pub const LIVE_TRIGGERS: u8 = 16;

/// The input that DMX channels come from, whatever brings them.
pub const DMX_INPUT: &str = "DMX";

/// The part of a message that says which control it is. Channels count from 1.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Control {
    Note { channel: u8, note: u8 },
    /// With `value` only that value counts, as a press.
    Cc { channel: u8, cc: u8, #[serde(default, skip_serializing_if = "Option::is_none")] value: Option<u8> },
    Program { channel: u8, program: u8 },
    Pitch { channel: u8 },
    /// A note that also tells by its velocity which clip it comes from.
    Clip { channel: u8, note: u8, velocity: u8 },
    /// A channel of a lighting desk, 1 to 512. `value` as above.
    Dmx { universe: u16, channel: u16, #[serde(default, skip_serializing_if = "Option::is_none")] value: Option<u8> },
}

/// A message and what it says about its control.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Event {
    pub control: Control,
    /// 0..1: fader position, or velocity.
    pub level: f64,
    /// Controllers send 0..127, pitch wheels 0..16383, DMX 0..255.
    pub raw: u16,
}

impl Event {
    /// Reads a channel message; anything else is `None`.
    pub fn read(m: &[u8]) -> Option<Event> {
        let (status, a) = (*m.first()?, *m.get(1)? & 0x7f);
        let channel = (status & 0x0f) + 1;
        let b = m.get(2).copied().unwrap_or(0) & 0x7f;
        let (control, raw, top) = match status & 0xf0 {
            0x80 => (Control::Note { channel, note: a }, 0, 127),
            0x90 => (Control::Note { channel, note: a }, b as u16, 127),
            0xb0 => (Control::Cc { channel, cc: a, value: None }, b as u16, 127),
            0xc0 => (Control::Program { channel, program: a }, 127, 127),
            0xe0 => (Control::Pitch { channel }, (b as u16) << 7 | a as u16, 16383),
            _ => return None,
        };
        // Too short for its kind.
        if m.len() < 3 && status & 0xf0 != 0xc0 {
            return None;
        }
        Some(Event { control, level: raw as f64 / top as f64, raw })
    }
}

impl Event {
    pub fn dmx(universe: u16, channel: u16, value: u8) -> Event {
        Event { control: Control::Dmx { universe, channel, value: None }, level: value as f64 / 255.0, raw: value.into() }
    }
}

impl Control {
    /// Does it say where it stands, so that buttons and faders look the same?
    pub fn is_position(&self) -> bool {
        matches!(self, Control::Cc { .. } | Control::Dmx { .. })
    }

    /// The only value that counts, if there is one.
    pub fn only(&self) -> Option<u8> {
        match *self {
            Control::Cc { value, .. } | Control::Dmx { value, .. } => value,
            _ => None,
        }
    }

    /// The MIDI channel; DMX has none.
    pub fn channel(&self) -> u8 {
        match *self {
            Control::Note { channel, .. } | Control::Cc { channel, .. } | Control::Program { channel, .. } | Control::Pitch { channel } | Control::Clip { channel, .. } => channel,
            Control::Dmx { .. } => 0,
        }
    }

    pub fn hears(&self, e: &Event) -> bool {
        match (*self, e.control) {
            (Control::Cc { channel: a, cc: b, value: Some(v) }, Control::Cc { channel: c, cc: d, .. }) => (a, b, v as u16) == (c, d, e.raw),
            (Control::Dmx { universe: a, channel: b, value: Some(v) }, Control::Dmx { universe: c, channel: d, .. }) => (a, b, v as u16) == (c, d, e.raw),
            // The end of a note does not say which one it was.
            (Control::Clip { channel: a, note: b, velocity }, Control::Note { channel: c, note: d }) => (a, b) == (c, d) && (e.raw == 0 || e.raw == velocity as u16),
            (a, b) => a == b,
        }
    }

    /// Does the message mean "down"? Messages for one value, and program
    /// changes, have no "up".
    pub fn pressed(&self, e: &Event) -> Option<bool> {
        match self {
            Control::Note { .. } | Control::Clip { .. } => Some(e.raw > 0),
            Control::Cc { value: Some(_), .. } | Control::Dmx { value: Some(_), .. } | Control::Program { .. } => Some(true),
            Control::Cc { .. } => Some(e.raw >= 64),
            Control::Dmx { .. } => Some(e.raw >= 128),
            Control::Pitch { .. } => None,
        }
    }

    /// The message that lights the button or moves the fader.
    pub fn feedback(&self, level: f64) -> Option<Vec<u8>> {
        let v = (level.clamp(0.0, 1.0) * 127.0).round() as u8;
        Some(match *self {
            Control::Note { channel, note } => vec![0x90 | (channel - 1) & 0x0f, note, v],
            Control::Cc { channel, cc, value: None } => vec![0xb0 | (channel - 1) & 0x0f, cc, v],
            Control::Pitch { channel } => {
                let v = (level.clamp(0.0, 1.0) * 16383.0).round() as u16;
                vec![0xe0 | (channel - 1) & 0x0f, (v & 0x7f) as u8, (v >> 7) as u8]
            }
            _ => return None,
        })
    }
}

/// How a button switches something.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum How {
    Toggle,
    /// On while held.
    Hold,
    On,
    Off,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Action {
    Cue { cue: Uuid, how: How },
    Preset { preset: Uuid, how: How },
    Page { page: String },
    CuelistNext,
    CuelistBack,
    CuelistStartStop,
    CuelistPause,
    CuesOff,
    Blackout,
    Freeze,
    /// Try things out without sending them.
    Blind,
    Tap,
    /// While it is held, controls do their second job.
    Shift,
    PageStep { back: bool },
    /// The beat, or the bar, begins now.
    Sync { downbeat: bool },
    /// Twice the tempo, or half of it.
    DoubleTempo,
    HalfTempo,
    /// Gives all lights back to the cues.
    Clear,
    /// All presets that play on their own, or only the sequences among them.
    PresetsOff { sequences: bool },
    /// `frame` is the id of its [`Modifiers`](crate::Modifiers).
    FrameOff { frame: Uuid },
    FrameStep { frame: Uuid, back: bool },
    /// To where it does nothing, or with `start` to its start value. Without
    /// `of` for everything on the page on show.
    ResetModifier { of: Option<Uuid>, modifier: Modifier, #[serde(default)] start: bool },
    Select { what: Pick },
    /// Fader or knob from here on.
    CueLevel { cue: Uuid },
    /// `of` is the id of the [`Modifiers`].
    Modifier { of: Uuid, modifier: Modifier },
    /// For everything on the page on show that has this slider.
    Everywhere { modifier: Modifier },
    /// `property` as assistants call it, such as "zoom". Without `lights` for those selected.
    Property { property: String, #[serde(default)] lights: Option<Vec<Uuid>> },
    /// A button for something with choices, such as a gobo.
    Choose { property: String, to: Choice, #[serde(default)] lights: Option<Vec<Uuid>> },
    /// Other jobs for the same controls, see [`Show::midi_sets`].
    ControlSet { name: String },
    ControlSetStep { back: bool },
    /// Beats per minute at both ends.
    Tempo { low: f64, high: f64 },
    Master,
    /// The slider that fades to the next cue of the list.
    Crossfade,
}

/// Which one of several.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Choice {
    Next,
    Back,
    /// Counts from 1.
    Number(usize),
}

/// Lights a button selects.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Pick {
    All,
    None,
    Next,
    Back,
    These(Vec<Uuid>),
}

/// A key on the computer's keyboard.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Shortcut {
    /// Such as "Shift+F1".
    pub key: String,
    pub action: Action,
}

impl Action {
    pub fn is_level(&self) -> bool {
        matches!(self, Action::CueLevel { .. } | Action::Modifier { .. } | Action::Everywhere { .. } | Action::Property { .. } | Action::Tempo { .. } | Action::Master | Action::Crossfade)
    }

    /// Does letting go of the button matter?
    pub fn is_held(&self) -> bool {
        matches!(self, Action::Cue { how: How::Hold, .. } | Action::Preset { how: How::Hold, .. } | Action::Shift)
    }

    /// Should it work whichever control set is chosen, unless someone says otherwise?
    pub fn is_for_all_sets(&self) -> bool {
        matches!(self, Action::Shift | Action::ControlSet { .. } | Action::ControlSetStep { .. })
    }

    pub fn cue(&self) -> Option<Uuid> {
        match self {
            Action::Cue { cue, .. } | Action::CueLevel { cue } => Some(*cue),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Binding {
    /// Name of the MIDI input; `None` listens to all.
    #[serde(default, deserialize_with = "input_now")]
    pub input: Option<String>,
    pub control: Control,
    /// An endless knob that sends steps instead of its position.
    #[serde(default)]
    pub steps: bool,
    /// Light the button or move the fader to match.
    #[serde(default)]
    pub feedback: bool,
    /// Only while the Shift button of the controller is held.
    #[serde(default, skip_serializing_if = "is_false")]
    pub shift: bool,
    /// The other end is zero.
    #[serde(default, skip_serializing_if = "is_false")]
    pub inverted: bool,
    /// A fader with two controls, the second one, 32 further on, for small steps.
    #[serde(default, skip_serializing_if = "is_false")]
    pub fine: bool,
    /// A button that remembers its state and sends one message per press.
    #[serde(default, skip_serializing_if = "is_false")]
    pub latch: bool,
    /// A DMX fader that uses only this part of its way, such as 128 to 255.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub range: Option<[u8; 2]>,
    /// How much an endless knob does per step, in hundredths.
    #[serde(default = "one", skip_serializing_if = "is_one")]
    pub speed: f64,
    /// What a button gets instead of the usual light, while on and while off.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lit: Option<Message>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unlit: Option<Message>,
    /// The control set it belongs to. Without a name it always works.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub set: String,
    pub action: Action,
}

fn is_false(v: &bool) -> bool {
    !v
}

fn one() -> f64 {
    1.0
}

fn is_one(v: &f64) -> bool {
    *v == 1.0
}

impl Binding {
    pub fn new(input: Option<String>, control: Control, action: Action) -> Binding {
        Binding { input, control, steps: false, feedback: true, shift: false, inverted: false, fine: false, latch: false, range: None, speed: 1.0, lit: None, unlit: None, set: String::new(), action }
    }

    pub fn from(&self, input: &str) -> bool {
        self.input.as_ref().is_none_or(|i| i == input)
    }

    /// Does it work while this control set is chosen?
    pub fn counts_in(&self, set: &str) -> bool {
        self.set.is_empty() || self.set == set
    }

    /// Does the message come from this control? Also when it lets go, and for
    /// the small steps of a fine fader.
    pub fn near(&self, e: &Event) -> bool {
        match (self.control, e.control) {
            (Control::Cc { channel, cc, value: None }, Control::Cc { channel: c, cc: small, .. }) if self.fine && (channel, cc + 32) == (c, small) => true,
            (Control::Cc { channel, cc, value: Some(_) }, Control::Cc { channel: c, cc: n, .. }) => (channel, cc) == (c, n),
            (Control::Dmx { universe, channel, value: Some(_) }, Control::Dmx { universe: u, channel: c, .. }) => (universe, channel) == (u, c),
            (c, _) => c.hears(e),
        }
    }

    /// Down or up, for a button.
    pub fn pressed(&self, e: &Event) -> Option<bool> {
        match self.control.only() {
            Some(v) if e.raw != v as u16 => (self.action.is_held() || self.latch).then_some(false),
            Some(_) => Some(true),
            None => self.control.pressed(e),
        }
    }

    /// Where a DMX fader stands within its range.
    pub fn within(&self, e: &Event) -> f64 {
        match self.range {
            Some([low, high]) if low < high => ((e.raw as f64 - low as f64) / (high - low) as f64).clamp(0.0, 1.0),
            _ => e.level,
        }
    }

    /// Where the thing should go when the control stands at `level`, and back.
    pub fn turned(&self, level: f64) -> f64 {
        if self.inverted { 1.0 - level } else { level }
    }

    /// What lights the button or moves the fader. Two messages for a fine one.
    pub fn show(&self, level: f64) -> Vec<Vec<u8>> {
        if self.has_own_light() {
            return if level > 0.0 { &self.lit } else { &self.unlit }.iter().map(Message::bytes).collect();
        }
        let level = self.turned(level.clamp(0.0, 1.0));
        match self.control {
            Control::Cc { channel, cc: cc @ 0..32, value: None } if self.fine => {
                let v = (level * 16383.0).round() as u16;
                let first = 0xb0 | (channel - 1) & 0x0f;
                vec![vec![first, cc, (v >> 7) as u8], vec![first, cc + 32, (v & 0x7f) as u8]]
            }
            c => c.feedback(level).into_iter().collect(),
        }
    }
}

impl Binding {
    pub fn has_own_light(&self) -> bool {
        !self.action.is_level() && (self.lit.is_some() || self.unlit.is_some())
    }

    /// What turns the light of a button off that has nothing to do now.
    /// "Off" may have a colour of its own, so that is not the same.
    pub fn dark(&self) -> Vec<Vec<u8>> {
        if !self.has_own_light() {
            return self.show(0.0);
        }
        let mut out: Vec<Vec<u8>> = vec![];
        for m in self.unlit.iter().chain(&self.lit) {
            let m = match *m {
                Message::Note { channel, note, .. } => Message::Note { channel, note, velocity: 0 },
                Message::Cc { channel, cc, .. } => Message::Cc { channel, cc, value: 0 },
                // These have no darkness of their own.
                _ if self.unlit.as_ref() == Some(m) => m.clone(),
                _ => continue,
            }.bytes();
            if !out.contains(&m) {
                out.push(m);
            }
        }
        out
    }
}

/// What to send. Channels count from 1.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Message {
    /// Velocity 0 lets go of the note.
    Note { channel: u8, note: u8, velocity: u8 },
    Cc { channel: u8, cc: u8, value: u8 },
    Program { channel: u8, program: u8 },
    /// The bytes between F0 and F7.
    Sysex(Vec<u8>),
}

impl Message {
    pub fn check(&self) -> Result<(), String> {
        let (channel, data): (u8, &[u8]) = match self {
            Message::Note { channel, note, velocity } => (*channel, &[*note, *velocity]),
            Message::Cc { channel, cc, value } => (*channel, &[*cc, *value]),
            Message::Program { channel, program } => (*channel, &[*program]),
            Message::Sysex(b) if b.is_empty() || b.len() > 1024 => return Err("a system message has 1 to 1024 bytes".into()),
            Message::Sysex(b) => (1, b),
        };
        if !(1..=16).contains(&channel) {
            return Err("MIDI channels go from 1 to 16".into());
        }
        if data.iter().any(|b| *b > 127) {
            return Err("MIDI numbers go from 0 to 127".into());
        }
        Ok(())
    }

    pub fn bytes(&self) -> Vec<u8> {
        let on = |kind: u8, channel: u8| kind | channel.wrapping_sub(1) & 0x0f;
        match self {
            Message::Note { channel, note, velocity: 0 } => vec![on(0x80, *channel), *note & 0x7f, 0],
            Message::Note { channel, note, velocity } => vec![on(0x90, *channel), *note & 0x7f, *velocity & 0x7f],
            Message::Cc { channel, cc, value } => vec![on(0xb0, *channel), *cc & 0x7f, *value & 0x7f],
            Message::Program { channel, program } => vec![on(0xc0, *channel), *program & 0x7f],
            Message::Sysex(b) => [0xf0].into_iter().chain(b.iter().map(|b| b & 0x7f)).chain([0xf7]).collect(),
        }
    }
}

/// Sends a message whenever something goes on or off.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Sending {
    pub action: Action,
    /// Name of a MIDI output; `None` is our own port, which others can choose.
    #[serde(default)]
    pub to: Option<String>,
    #[serde(default)]
    pub on: Option<Message>,
    #[serde(default)]
    pub off: Option<Message>,
}

impl Action {
    /// Is it on or off, so that a change can send something?
    pub fn is_state(&self) -> bool {
        matches!(self, Action::Cue { .. } | Action::Preset { .. } | Action::Page { .. } | Action::CuelistStartStop | Action::Blackout | Action::Freeze | Action::Blind)
    }
}

impl Show {
    /// Replaces all that is sent.
    pub fn set_midi_out(&mut self, new: Vec<Sending>) -> Result<(), String> {
        for s in &new {
            if !s.action.is_state() {
                return Err("only something that goes on and off can send MIDI".into());
            }
            s.on.iter().chain(&s.off).try_for_each(Message::check)?;
        }
        self.midi_out = new;
        self.check_bindings();
        Ok(())
    }

    /// Adds a binding. What the control did before is replaced, unless the two
    /// are for cues on different pages and so never meet.
    pub fn bind(&mut self, new: Binding) {
        let keep: Vec<bool> = self.midi.iter().map(|b| {
            b.control != new.control || b.shift != new.shift || b.input != new.input || !(new.set.is_empty() || b.counts_in(&new.set)) || self.never_meet(&b.action, &new.action)
        }).collect();
        let mut keep = keep.into_iter();
        self.midi.retain(|_| keep.next().unwrap_or(true));
        self.midi.push(new);
    }

    /// Are the two for cues on different pages?
    fn never_meet(&self, a: &Action, b: &Action) -> bool {
        let page = |a: &Action| a.cue().and_then(|c| self.pages.iter().position(|p| p.cues.contains(&c) || p.cuelist.contains(&c)));
        matches!((page(a), page(b)), (Some(a), Some(b)) if a != b)
    }

    /// Like `bind`, for a key.
    pub fn bind_key(&mut self, new: Shortcut) {
        let keep: Vec<Shortcut> = self.keys.iter().filter(|k| k.key != new.key || self.never_meet(&k.action, &new.action)).cloned().collect();
        self.keys = keep;
        self.keys.push(new);
    }

    /// The control set a show begins with.
    pub fn first_set(&self) -> &str {
        self.midi_sets.iter().find(|s| **s == self.midi_set).or(self.midi_sets.first()).map_or("", |s| s)
    }

    /// Adds a set of jobs for the same controls, empty or like another one.
    /// The first time, what there is becomes a set too.
    pub fn add_control_set(&mut self, name: &str, like: Option<&str>) -> Result<(), String> {
        let name = self.set_name(name, None)?;
        if self.midi_sets.is_empty() {
            let first = if name.eq_ignore_ascii_case("Standard") { "Standard 1" } else { "Standard" };
            self.midi_sets.push(first.into());
            self.midi_set = first.into();
            // Clips work in every set, and so does the way back.
            for b in self.midi.iter_mut().filter(|b| b.control.channel() != LIVE_TRIGGERS && !b.action.is_for_all_sets()) {
                b.set = first.into();
            }
        }
        if let Some(like) = like {
            let more: Vec<Binding> = self.midi.iter().filter(|b| !b.set.is_empty() && b.set == like).map(|b| Binding { set: name.clone(), ..b.clone() }).collect();
            self.midi.extend(more);
        }
        self.midi_sets.push(name);
        Ok(())
    }

    pub fn rename_control_set(&mut self, old: &str, new: &str) -> Result<(), String> {
        let new = self.set_name(new, Some(old))?;
        *self.midi_sets.iter_mut().find(|s| *s == old).ok_or("the control set is gone")? = new.clone();
        if self.midi_set == old {
            self.midi_set = new.clone();
        }
        self.midi.iter_mut().filter(|b| b.set == old).for_each(|b| b.set = new.clone());
        for a in self.midi.iter_mut().map(|b| &mut b.action).chain(self.keys.iter_mut().map(|k| &mut k.action)) {
            if let Action::ControlSet { name } = a {
                if name == old {
                    *name = new.clone();
                }
            }
        }
        Ok(())
    }

    /// Takes away a set and all its assignments. The last one stays.
    pub fn remove_control_set(&mut self, name: &str) -> Result<(), String> {
        if self.midi_sets.len() < 2 {
            return Err("the last control set stays".into());
        }
        let at = self.midi_sets.iter().position(|s| s == name).ok_or("the control set is gone")?;
        self.midi_sets.remove(at);
        self.midi.retain(|b| b.set != name);
        self.check_bindings();
        Ok(())
    }

    /// A control set for other shows, as a file. Those have other ids, so the
    /// names of all it needs go with it. Without sets it is all there is.
    pub fn write_controls(&self, set: &str) -> Vec<u8> {
        let midi: Vec<&Binding> = self.midi.iter().filter(|b| b.counts_in(set) && b.control.channel() != LIVE_TRIGGERS).collect();
        let text = serde_json::to_string(&midi).unwrap_or_default();
        let names: BTreeMap<Uuid, String> = self.names().into_iter().filter(|(id, _)| text.contains(&id.to_string())).collect();
        let name = if set.is_empty() { "Controls" } else { set };
        serde_json::to_vec_pretty(&Controls { lichtpult_controls: 1, name: name.into(), midi: serde_json::to_value(&midi).unwrap_or_default(), names }).unwrap_or_default()
    }

    /// Adds the control set of such a file. Tells its name, and how many of
    /// its controls are for something this show does not have.
    pub fn read_controls(&mut self, file: &[u8]) -> Result<(String, usize), String> {
        let c: Controls = serde_json::from_slice(file).map_err(|_| "this is no file with controls from Lichtpult")?;
        if c.lichtpult_controls > 1 {
            return Err("this file is from a newer version of Lichtpult".into());
        }
        let ours = self.names();
        let by_name: BTreeMap<&str, Uuid> = ours.iter().rev().map(|(id, n)| (n.as_str(), *id)).collect();
        let known: BTreeSet<Uuid> = ours.iter().map(|o| o.0).collect();
        // The same show knows them by their ids, others by their names.
        let find = |id: Uuid| if known.contains(&id) { Some(id) } else {
            let name = c.names.get(&id)?.as_str();
            // Better the same cue on another page than none.
            let page = name.rfind(" on ").map_or(name.len(), |i| i + 4);
            by_name.get(name).copied().or_else(|| ours.iter().find(|o| page < name.len() && o.1.starts_with(&name[..page])).map(|o| o.0))
        };
        let list = c.midi.as_array().ok_or("this file is damaged")?;
        let new: Vec<Binding> = list.iter().filter_map(|b| serde_json::from_value(translated(b, &find)?).ok()).collect();
        let base = if c.name.trim().is_empty() { "Controls" } else { c.name.trim() };
        let name = std::iter::once(base.to_string()).chain((2..).map(|n| format!("{base} {n}")))
            .find(|n| self.set_name(n, None).is_ok()).ok_or("a control set needs a name")?;
        self.add_control_set(&name, None)?;
        let before = self.midi.len();
        let mut same = 0;
        for b in new {
            let b = Binding { set: if b.set.is_empty() && b.action.is_for_all_sets() { String::new() } else { name.clone() }, ..b };
            if self.midi.contains(&b) { same += 1 } else { self.midi.push(b) }
        }
        self.check_bindings();
        let added = self.midi.len().saturating_sub(before) + same;
        Ok((name, list.len().saturating_sub(added)))
    }

    /// Everything a control can be for, in words that mean the same in another
    /// show. The first of several with one name counts.
    fn names(&self) -> Vec<(Uuid, String)> {
        let mut out: Vec<(Uuid, String)> = vec![];
        for p in &self.pages {
            out.push((p.modifiers.id, format!("sliders of page {}", p.name)));
            out.extend(p.frames.iter().map(|f| (f.modifiers.id, format!("frame {}", f.name))));
            for c in p.cues.iter().chain(&p.cuelist).filter_map(|c| self.cues.get(c)) {
                // On which page it is tells apart cues of one name.
                out.push((c.id, format!("cue {} on {}", c.name, p.name)));
                out.push((c.modifiers.id, format!("sliders of cue {} on {}", c.name, p.name)));
            }
        }
        out.extend(self.presets.iter().map(|(id, p)| (*id, format!("preset {}", p.name))));
        out.extend(self.fixtures.iter().map(|f| (f.id, format!("light {}", f.name))));
        out
    }

    fn set_name(&self, name: &str, old: Option<&str>) -> Result<String, String> {
        let name = name.trim();
        if name.is_empty() {
            return Err("a control set needs a name".into());
        }
        if self.midi_sets.iter().any(|s| Some(s.as_str()) != old && s.eq_ignore_ascii_case(name)) {
            return Err(format!("there is a control set \"{name}\" already"));
        }
        Ok(name.into())
    }

    /// Bindings whose target is gone go too.
    pub(crate) fn check_bindings(&mut self) {
        let sliders: Vec<(Uuid, Modifier)> = self.all_modifiers().flat_map(|m| m.values.keys().map(|k| (m.id, *k))).collect();
        let frames: Vec<Uuid> = self.pages.iter().flat_map(|p| &p.frames).map(|f| f.modifiers.id).collect();
        let Show { midi, midi_out, midi_sets, no_clips, keys, cues, presets, pages, .. } = self;
        let there = |a: &Action| match a {
            Action::Cue { cue, .. } | Action::CueLevel { cue } => cues.contains_key(cue),
            Action::Preset { preset, .. } => presets.contains_key(preset),
            Action::FrameOff { frame } | Action::FrameStep { frame, .. } => frames.contains(frame),
            Action::Modifier { of, modifier } | Action::ResetModifier { of: Some(of), modifier, .. } => sliders.contains(&(*of, *modifier)),
            Action::Page { page } => pages.iter().any(|p| p.name == *page),
            Action::ControlSet { name } => midi_sets.contains(name),
            _ => true,
        };
        no_clips.retain(|c| cues.contains_key(c));
        midi.retain(|b| there(&b.action));
        keys.retain(|k| there(&k.action));
        midi_out.retain(|o| there(&o.action));
    }
}

/// Our own input had another name until 0.2.0.
fn input_now<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<String>, D::Error> {
    let name = Option::<String>::deserialize(d)?;
    Ok(name.map(|n| if n == "Lichtwerk Input" { "Lichtpult Input".into() } else { n }))
}

/// A control set as a file.
#[derive(Serialize, Deserialize)]
struct Controls {
    /// The version, which also tells it from other files.
    #[serde(alias = "lichtwerk_controls")]
    lichtpult_controls: u32,
    name: String,
    midi: serde_json::Value,
    #[serde(default)]
    names: BTreeMap<Uuid, String>,
}

/// With the ids of this show. None if something is missing; of a list the rest
/// is enough.
fn translated(v: &serde_json::Value, find: &impl Fn(Uuid) -> Option<Uuid>) -> Option<serde_json::Value> {
    use serde_json::Value as J;
    Some(match v {
        J::String(s) => match Uuid::parse_str(s) {
            Ok(id) => find(id)?.to_string().into(),
            Err(_) => v.clone(),
        },
        J::Array(a) => {
            let some: Vec<J> = a.iter().filter_map(|x| translated(x, find)).collect();
            if some.is_empty() && !a.is_empty() {
                return None;
            }
            J::Array(some)
        }
        J::Object(o) => J::Object(o.iter().map(|(k, x)| Some((k.clone(), translated(x, find)?))).collect::<Option<_>>()?),
        _ => v.clone(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_messages() {
        let note = Event::read(&[0x9f, 6, 100]).unwrap();
        assert_eq!(note.control, Control::Note { channel: 16, note: 6 });
        assert_eq!(note.control.pressed(&note), Some(true));
        // Many devices send "note on" with velocity 0 for a release.
        for m in [[0x90, 6, 0], [0x80, 6, 64]] {
            let e = Event::read(&m).unwrap();
            assert_eq!(e.control.pressed(&e), Some(false));
        }
        let only = Control::Cc { channel: 16, cc: 1, value: Some(3) };
        assert!(only.hears(&Event::read(&[0xbf, 1, 3]).unwrap()));
        assert!(!only.hears(&Event::read(&[0xbf, 1, 4]).unwrap()));
        assert_eq!(Event::read(&[0xe0, 0x7f, 0x7f]).unwrap().level, 1.0);
        for junk in [&[][..], &[0x90], &[0x90, 1], &[0xf8], &[0xf0, 1, 2], &[5, 5, 5]] {
            assert!(Event::read(junk).is_none(), "{junk:?}");
        }
        for (c, l) in [(note.control, 1.0), (Control::Pitch { channel: 2 }, 0.25), (Control::Cc { channel: 1, cc: 7, value: None }, 0.5)] {
            let back = Event::read(&c.feedback(l).unwrap()).unwrap();
            assert!(back.control == c && (back.level - l).abs() < 0.01);
        }
    }

    #[test]
    fn one_control_one_job_per_page() {
        let mut s = Show::default();
        s.add_page("A");
        s.add_page("B");
        let [a, b] = [0, 1].map(|p| s.add_button(p, "x", vec![], None).unwrap());
        let control = Control::Note { channel: 1, note: 1 };
        let make = |action| Binding::new(None, control, action);
        s.bind(make(Action::Cue { cue: a, how: How::Toggle }));
        s.bind(make(Action::Cue { cue: b, how: How::Toggle }));
        assert_eq!(s.midi.len(), 2);
        s.bind(make(Action::Cue { cue: b, how: How::Hold }));
        assert_eq!(s.midi.len(), 2);
        s.bind(make(Action::Page { page: "B".into() }));
        assert_eq!(s.midi.len(), 1);
        s.rename_page(1, "C").unwrap();
        assert_eq!(s.midi[0].action, Action::Page { page: "C".into() });
        s.remove_page(1).unwrap();
        assert!(s.midi.is_empty());
    }

    #[test]
    fn controls_for_another_show() {
        let show = |cues: &[&str]| {
            let mut s = Show::default();
            s.add_page("Main");
            for c in cues {
                s.add_to_cuelist(0, None, c, vec![]).unwrap();
            }
            s
        };
        let id = |s: &Show, n: &str| *s.cues.iter().find(|c| c.1.name == n).unwrap().0;
        let mut a = show(&["Red", "Blue", "Only here"]);
        for (note, c) in [(1, "Red"), (2, "Blue"), (3, "Only here")] {
            a.midi.push(Binding::new(None, Control::Note { channel: 1, note }, Action::Cue { cue: id(&a, c), how: How::Toggle }));
        }
        a.midi.push(Binding::new(None, Control::Note { channel: 1, note: 9 }, Action::Shift));
        a.midi.push(Binding::new(None, Control::Note { channel: LIVE_TRIGGERS, note: 9 }, Action::Tap));
        let file = a.write_controls("");

        let mut b = show(&["Blue", "Red"]);
        assert_eq!(b.read_controls(&file), Ok(("Controls".into(), 1)));
        let ours: Vec<&Binding> = b.midi.iter().filter(|b| b.set == "Controls").collect();
        assert_eq!(ours.iter().map(|b| b.action.cue().unwrap()).collect::<Vec<_>>(), [id(&b, "Red"), id(&b, "Blue")]);
        assert_eq!(b.midi.len(), 3, "and Shift, but no clips");
        // Again is a set of its own, but Shift is there once.
        assert_eq!(b.read_controls(&file), Ok(("Controls 2".into(), 1)));
        assert_eq!((b.midi.len(), b.midi_sets.len()), (5, 3));
        // Back into its own show, all find what they are for.
        assert_eq!(a.read_controls(&file).unwrap().1, 0);
        // Files from before the program had its name.
        let old = String::from_utf8(file).unwrap().replace("lichtpult_controls", "lichtwerk_controls").replace("\"input\": null", "\"input\": \"Lichtwerk Input\"");
        assert_eq!(b.read_controls(old.as_bytes()).unwrap(), ("Controls 3".into(), 1));
        assert_eq!(b.midi.last().unwrap().input.as_deref(), Some("Lichtpult Input"));
        for bad in [&b"{}"[..], b"junk", br#"{"lichtpult_controls":2,"name":"x","midi":[]}"#, br#"{"lichtpult_controls":1,"name":"x","midi":7}"#] {
            assert!(b.read_controls(bad).is_err());
        }
    }

    #[test]
    fn control_sets() {
        let mut s = Show::default();
        let control = Control::Note { channel: 1, note: 1 };
        let make = |set: &str, action| Binding { set: set.into(), ..Binding::new(None, control, action) };
        s.bind(make("", Action::Blackout));
        s.bind(Binding::new(None, Control::Note { channel: 1, note: 2 }, Action::Shift));
        s.bind(Binding::new(None, Control::Note { channel: LIVE_TRIGGERS, note: 2 }, Action::Tap));
        assert_eq!(s.first_set(), "");
        s.add_control_set("Encore", None).unwrap();
        assert_eq!((s.first_set(), s.midi_sets.len()), ("Standard", 2));
        assert_eq!(s.midi.iter().map(|b| b.set.as_str()).collect::<Vec<_>>(), ["Standard", "", ""]);
        // The same control does something else in the other set.
        s.bind(make("Encore", Action::Freeze));
        assert_eq!(s.midi.len(), 4);
        s.add_control_set("Copy", Some("Encore")).unwrap();
        assert_eq!(s.midi.last(), Some(&make("Copy", Action::Freeze)));
        assert!(s.add_control_set(" copy ", None).is_err() && s.add_control_set(" ", None).is_err());
        s.midi.push(Binding::new(None, Control::Note { channel: 1, note: 9 }, Action::ControlSet { name: "Copy".into() }));
        s.rename_control_set("Copy", "Late").unwrap();
        assert!(s.midi.iter().any(|b| b.set == "Late") && s.midi.iter().any(|b| b.action == Action::ControlSet { name: "Late".into() }));
        s.remove_control_set("Late").unwrap();
        assert_eq!(s.midi.len(), 4);
        // One for all sets takes the control everywhere.
        s.bind(make("", Action::Tap));
        assert_eq!(s.midi.len(), 3);
        s.remove_control_set("Standard").unwrap();
        assert_eq!(s.first_set(), "Encore");
        assert!(s.remove_control_set("Encore").is_err());
    }

    #[test]
    fn lights_of_ones_own() {
        let note = |note, velocity| Message::Note { channel: 1, note, velocity };
        let b = Binding::new(None, Control::Note { channel: 1, note: 5 }, Action::Blackout);
        let own = Binding { lit: Some(note(5, 21)), unlit: Some(note(5, 7)), ..b.clone() };
        assert_eq!((own.show(1.0), own.show(0.0), own.dark()), (vec![vec![0x90, 5, 21]], vec![vec![0x90, 5, 7]], vec![vec![0x80, 5, 0]]));
        assert_eq!(b.dark(), [vec![0x90, 5, 0]]);
        let other = Binding { lit: Some(Message::Program { channel: 1, program: 3 }), unlit: Some(Message::Cc { channel: 2, cc: 9, value: 4 }), ..b };
        assert_eq!(other.dark(), [vec![0xb1, 9, 0]]);
        // Old shows know nothing of it, and new ones do not mention it.
        let text = serde_json::to_string(&Binding { lit: None, unlit: None, ..other }).unwrap();
        assert!(!text.contains("lit") && !text.contains("set"), "{text}");
    }
}
