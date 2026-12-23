//! Clips for Ableton Live: short MIDI files that switch cues when they play.
//!
//! Each clip is one note. 128 notes are too few for a big show, so its
//! velocity says which clip it is as well. A program that imports MIDI files
//! keeps both; it can lose program changes, so those are not used.

use crate::{midi::*, *};
use std::collections::{BTreeMap, BTreeSet};

/// Ticks per beat in the files.
const TICKS: u32 = 96;
/// Written into every file, so that ours can be told from others.
const MARK: &[u8] = b"Made by Lichtpult";

pub struct Clip {
    /// The page, or "Actions".
    pub folder: String,
    pub name: String,
    note: u8,
    velocity: u8,
}

impl Show {
    /// One clip for every cue, page and cuelist action. What has one already
    /// keeps its note, so sets that use the clips stay right.
    pub fn make_clips(&mut self) -> Vec<Clip> {
        let mut jobs: Vec<(String, String, Action)> = vec![];
        for (name, a) in [("Next cue", Action::CuelistNext), ("Previous cue", Action::CuelistBack), ("Start or stop the cuelist", Action::CuelistStartStop), ("Pause the cuelist", Action::CuelistPause), ("All cues off", Action::CuesOff)] {
            jobs.push(("Actions".into(), name.into(), a));
        }
        for p in &self.pages {
            jobs.push((p.name.clone(), format!("Show page {}", p.name), Action::Page { page: p.name.clone() }));
            // A button is on as long as its clip; a cue in a list until the next one.
            let cues = p.cues.iter().map(|c| (c, How::Hold)).chain(p.cuelist.iter().map(|c| (c, How::On)));
            for (n, (c, how)) in cues.enumerate().filter(|(_, (c, _))| !self.no_clips.contains(c)) {
                if let Some(cue) = self.cues.get(c) {
                    let name = if how == How::On { format!("{:03} {}", n + 1 - p.cues.len(), cue.name) } else { cue.name.clone() };
                    jobs.push((p.name.clone(), name, Action::Cue { cue: *c, how }));
                }
            }
        }
        let mut have: Vec<(Action, u8, u8)> = self.midi.iter().filter_map(|b| match b.control {
            Control::Clip { channel: LIVE_TRIGGERS, note, velocity } => Some((b.action.clone(), note, velocity)),
            _ => None,
        }).collect();
        // Notes that clips from Lightkey use mean something else.
        let taken: BTreeSet<u8> = self.midi.iter().filter_map(|b| match b.control {
            Control::Note { channel: LIVE_TRIGGERS, note } => Some(note),
            _ => None,
        }).collect();
        let used: BTreeSet<(u8, u8)> = have.iter().map(|h| (h.2, h.1)).collect();
        // Different notes as long as there are any, so that clips can overlap.
        let mut free = (1..=100u8).rev().flat_map(|v| (0..128u8).map(move |n| (v, n))).filter(|(v, n)| !taken.contains(n) && !used.contains(&(*v, *n)));
        let mut out = vec![];
        for (folder, name, action) in jobs {
            let known = have.iter().find(|h| h.0 == action).map(|h| (h.2, h.1));
            let Some((velocity, note)) = known.or_else(|| {
                let (velocity, note) = free.next()?;
                self.midi.push(Binding { feedback: false, ..Binding::new(None, Control::Clip { channel: LIVE_TRIGGERS, note, velocity }, action.clone()) });
                have.push((action, note, velocity));
                Some((velocity, note))
            }) else { break };
            out.push(Clip { folder, name, note, velocity });
        }
        out
    }
}

impl Clip {
    /// A MIDI file one bar long.
    pub fn file(&self) -> Vec<u8> {
        let ch = LIVE_TRIGGERS - 1;
        let mut t = vec![];
        for (kind, text) in [(3, self.name.as_bytes()), (1, MARK)] {
            t.extend([0, 0xff, kind]);
            number(&mut t, text.len() as u32);
            t.extend(text);
        }
        t.extend([0, 0x90 | ch, self.note, self.velocity]);
        number(&mut t, 4 * TICKS);
        t.extend([0x80 | ch, self.note, 0, 0, 0xff, 0x2f, 0]);
        let mut out = b"MThd\0\0\0\x06\0\0\0\x01".to_vec();
        out.extend((TICKS as u16).to_be_bytes());
        out.extend(b"MTrk");
        out.extend((t.len() as u32).to_be_bytes());
        out.extend(t);
        out
    }
}

/// Is this a file of ours, which can be replaced?
pub fn is_ours(file: &[u8]) -> bool {
    file.starts_with(b"MThd") && file.windows(MARK.len()).any(|w| w == MARK)
}

/// Seven bits per byte, as MIDI files have it.
fn number(out: &mut Vec<u8>, n: u32) {
    for i in (1..4).rev() {
        if n >> (7 * i) > 0 {
            out.push((n >> (7 * i)) as u8 & 0x7f | 0x80);
        }
    }
    out.push(n as u8 & 0x7f);
}

/// Where every clip goes: folder, file, content. No two are the same, and all
/// are names every system takes.
pub fn files(clips: &[Clip]) -> BTreeMap<(String, String), Vec<u8>> {
    let mut seen: BTreeSet<String> = BTreeSet::new();
    let mut out = BTreeMap::new();
    for c in clips {
        let (folder, name) = (file_name(&c.folder), file_name(&c.name));
        // Some systems do not tell "a" from "A".
        let free = (1..).map(|n| if n == 1 { name.clone() } else { format!("{name} ({n})") })
            .find(|n| seen.insert(format!("{folder}/{n}").to_lowercase())).unwrap_or(name);
        out.insert((folder, format!("{free}.mid")), c.file());
    }
    out
}

pub fn file_name(s: &str) -> String {
    let s: String = s.chars().map(|c| if c.is_control() || "/\\:*?\"<>|".contains(c) { '-' } else { c }).take(80).collect();
    let s = s.trim().trim_matches('.').trim();
    if s.is_empty() { "Unnamed".into() } else { s.into() }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_in_midi_files() {
        for (n, want) in [(0, vec![0]), (127, vec![0x7f]), (128, vec![0x81, 0]), (384, vec![0x83, 0]), (0x4000, vec![0x81, 0x80, 0])] {
            let mut out = vec![];
            number(&mut out, n);
            assert_eq!(out, want);
        }
    }

    #[test]
    fn clips_keep_their_notes() {
        let mut s = Show::default();
        s.add_page("One");
        s.add_page("one: two/");
        let a = s.add_button(0, "Red", vec![], None).unwrap();
        let b = s.add_button(0, "RED: a", vec![], None).unwrap();
        s.add_button(0, "red- a", vec![], None).unwrap();
        s.add_to_cuelist(1, None, "Intro", vec![]).unwrap();
        // From Lightkey.
        s.bind(Binding::new(None, Control::Note { channel: 16, note: 0 }, Action::Cue { cue: a, how: How::Hold }));
        let first = files(&s.make_clips());
        let names: Vec<String> = first.keys().map(|(f, n)| format!("{f}/{n}")).collect();
        assert_eq!(names.len(), 5 + 2 + 4);
        for n in ["One/Red.mid", "One/RED- a.mid", "One/red- a (2).mid", "one- two-/001 Intro.mid", "Actions/Next cue.mid"] {
            assert!(names.contains(&n.to_string()), "{n} {names:?}");
        }
        assert!(first.values().all(|f| is_ours(f)) && !is_ours(b"MThd something"));
        assert!(!s.midi.iter().any(|b| matches!(b.control, Control::Clip { note: 0, .. })));
        let n = s.midi.len();
        assert_eq!(files(&s.make_clips()), first);
        assert_eq!(s.midi.len(), n);
        // Left out it has no clip, and later the same one again.
        s.no_clips.insert(b);
        assert_eq!(files(&s.make_clips()).len(), first.len() - 1);
        s.no_clips.clear();
        assert_eq!(files(&s.make_clips()), first);
        s.no_clips.insert(b);
        s.remove_cues(&[b]).unwrap();
        assert!(s.no_clips.is_empty());
        s.add_button(0, "Blue", vec![], None).unwrap();
        let after = files(&s.make_clips());
        assert_eq!(after[&("One".to_string(), "Red.mid".to_string())], first[&("One".to_string(), "Red.mid".to_string())]);
    }

    #[test]
    fn more_clips_than_notes() {
        let mut s = Show::default();
        s.add_page("One");
        for i in 0..300 {
            s.add_button(0, &format!("C{i}"), vec![], None).unwrap();
        }
        let clips = s.make_clips();
        let all: BTreeSet<(u8, u8)> = clips.iter().map(|c| (c.note, c.velocity)).collect();
        assert_eq!((clips.len(), all.len()), (306, 306));
        assert_eq!(clips[..128].iter().map(|c| c.note).collect::<BTreeSet<_>>().len(), 128);
    }
}
