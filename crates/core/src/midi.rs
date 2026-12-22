//! What MIDI messages do in a show. Sending and receiving is not in here.

use crate::{model::*, Modifier};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

/// Channel 16 carries Lightkey's Live Triggers, the clips it makes for Ableton Live.
pub const LIVE_TRIGGERS: u8 = 16;

/// The part of a message that says which control it is. Channels count from 1.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Control {
    Note { channel: u8, note: u8 },
    /// With `value` only that value counts, as a press.
    Cc { channel: u8, cc: u8, #[serde(default, skip_serializing_if = "Option::is_none")] value: Option<u8> },
    Program { channel: u8, program: u8 },
    Pitch { channel: u8 },
}

/// A message and what it says about its control.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Event {
    pub control: Control,
    /// 0..1: fader position, or velocity.
    pub level: f64,
    /// Controllers send 0..127, pitch wheels 0..16383.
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

impl Control {
    pub fn channel(&self) -> u8 {
        match *self {
            Control::Note { channel, .. } | Control::Cc { channel, .. } | Control::Program { channel, .. } | Control::Pitch { channel } => channel,
        }
    }

    pub fn hears(&self, e: &Event) -> bool {
        match (*self, e.control) {
            (Control::Cc { channel: a, cc: b, value: Some(v) }, Control::Cc { channel: c, cc: d, .. }) => (a, b, v as u16) == (c, d, e.raw),
            (a, b) => a == b,
        }
    }

    /// Does the message mean "down"? Messages for one value, and program
    /// changes, have no "up".
    pub fn pressed(&self, e: &Event) -> Option<bool> {
        match self {
            Control::Note { .. } => Some(e.raw > 0),
            Control::Cc { value: Some(_), .. } | Control::Program { .. } => Some(true),
            Control::Cc { .. } => Some(e.raw >= 64),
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
    /// Fader or knob from here on.
    CueLevel { cue: Uuid },
    /// `of` is the id of the [`Modifiers`].
    Modifier { of: Uuid, modifier: Modifier },
    Master,
    /// The slider that fades to the next cue of the list.
    Crossfade,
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
        matches!(self, Action::CueLevel { .. } | Action::Modifier { .. } | Action::Master | Action::Crossfade)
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
    pub input: Option<String>,
    pub control: Control,
    /// An endless knob that sends steps instead of its position.
    #[serde(default)]
    pub steps: bool,
    /// Light the button or move the fader to match.
    #[serde(default)]
    pub feedback: bool,
    pub action: Action,
}

impl Show {
    /// Adds a binding. What the control did before is replaced, unless the two
    /// are for cues on different pages and so never meet.
    pub fn bind(&mut self, new: Binding) {
        let keep: Vec<bool> = self.midi.iter().map(|b| {
            b.control != new.control || b.input != new.input || self.never_meet(&b.action, &new.action)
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

    /// Bindings whose target is gone go too.
    pub(crate) fn check_bindings(&mut self) {
        let sliders: Vec<(Uuid, Modifier)> = self.all_modifiers().flat_map(|m| m.values.keys().map(|k| (m.id, *k))).collect();
        let Show { midi, keys, cues, presets, pages, .. } = self;
        let there = |a: &Action| match a {
            Action::Cue { cue, .. } | Action::CueLevel { cue } => cues.contains_key(cue),
            Action::Preset { preset, .. } => presets.contains_key(preset),
            Action::Modifier { of, modifier } => sliders.contains(&(*of, *modifier)),
            Action::Page { page } => pages.iter().any(|p| p.name == *page),
            _ => true,
        };
        midi.retain(|b| there(&b.action));
        keys.retain(|k| there(&k.action));
    }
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
        let make = |action| Binding { input: None, control, steps: false, feedback: true, action };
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
}
