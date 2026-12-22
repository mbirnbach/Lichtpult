//! What controllers and other programs send, and what came of it, for finding
//! out why something does not work. Only kept while someone looks.

use lichtwerk_core::midi::Binding;
use std::{
    collections::VecDeque,
    sync::{atomic::{AtomicBool, Ordering}, Mutex},
    time::{Duration, Instant},
};

/// After that the oldest go.
pub const MOST: usize = 1000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Midi,
    Osc,
    Os2l,
    Dmx,
}

impl Kind {
    pub const ALL: [(Kind, &'static str); 4] = [(Kind::Midi, "MIDI"), (Kind::Osc, "OSC"), (Kind::Os2l, "VirtualDJ"), (Kind::Dmx, "DMX input")];

    pub fn name(self) -> &'static str {
        Self::ALL.iter().find(|k| k.0 == self).map_or("", |k| k.1)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Came {
    /// It did this.
    Done(String),
    /// Nothing is wrong, but nothing happened either.
    Nothing(&'static str),
    Failed(String),
    /// We sent it.
    Sent,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    /// Since the log was opened.
    pub at: Duration,
    /// None for a mark the user made.
    pub kind: Option<Kind>,
    /// The device or program at the other end.
    pub who: String,
    pub what: String,
    pub came: Came,
    /// The assignment it went to, the first if there are several.
    pub by: Option<Binding>,
}

#[derive(Default)]
struct Kept {
    since: Option<Instant>,
    entries: VecDeque<Entry>,
    /// Goes up with every change.
    turn: u64,
}

#[derive(Default)]
pub struct Log {
    on: AtomicBool,
    kept: Mutex<Kept>,
}

impl Log {
    pub fn is_on(&self) -> bool {
        self.on.load(Ordering::Relaxed)
    }

    pub fn set_on(&self, on: bool) {
        self.on.store(on, Ordering::Relaxed);
    }

    /// `entry` gives who, what, and what came of it. It is not asked if nobody looks.
    pub fn add(&self, kind: Kind, entry: impl FnOnce() -> (String, String, Came)) {
        self.add_by(kind, None, entry);
    }

    /// Like `add`, for something that has assignments.
    pub fn add_by(&self, kind: Kind, by: Option<Binding>, entry: impl FnOnce() -> (String, String, Came)) {
        if self.is_on() {
            let (who, what, came) = entry();
            self.push(Some(kind), who, what, came, by);
        }
    }

    /// A line to find a moment again.
    pub fn mark(&self) {
        self.push(None, String::new(), String::new(), Came::Sent, None);
    }

    fn push(&self, kind: Option<Kind>, who: String, what: String, came: Came, by: Option<Binding>) {
        let mut k = crate::lock(&self.kept);
        let at = k.since.get_or_insert_with(Instant::now).elapsed();
        k.entries.push_back(Entry { at, kind, who, what, came, by });
        if k.entries.len() > MOST {
            k.entries.pop_front();
        }
        k.turn += 1;
    }

    pub fn clear(&self) {
        let mut k = crate::lock(&self.kept);
        k.entries.clear();
        k.turn += 1;
    }

    /// Everything, oldest first, if it changed since `turn`.
    pub fn since(&self, turn: u64) -> Option<(u64, Vec<Entry>)> {
        let k = crate::lock(&self.kept);
        (k.turn != turn).then(|| (k.turn, k.entries.iter().cloned().collect()))
    }
}

impl Entry {
    pub fn time(&self) -> String {
        let s = self.at.as_secs();
        format!("{}:{:02}.{:03}", s / 60, s % 60, self.at.subsec_millis())
    }

    pub fn result(&self) -> &str {
        match &self.came {
            Came::Done(s) | Came::Failed(s) => s,
            Came::Nothing(s) => s,
            Came::Sent if self.kind.is_none() => "",
            Came::Sent => "sent by Lichtwerk",
        }
    }

    /// As text, with tabs, so that a table can take it.
    pub fn line(&self) -> String {
        match self.kind {
            None => format!("{}\t--------", self.time()),
            Some(k) => format!("{}\t{}\t{}\t{}\t{}", self.time(), k.name(), self.who, self.what, self.result()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_the_newest_and_only_while_open() {
        let l = Log::default();
        l.add(Kind::Osc, || panic!("nobody looks"));
        assert_eq!(l.since(0), None);
        l.set_on(true);
        for i in 0..MOST + 5 {
            l.add(Kind::Osc, || ("a".into(), i.to_string(), Came::Nothing("x")));
        }
        let (turn, all) = l.since(0).unwrap();
        assert_eq!((all.len(), all[0].what.as_str()), (MOST, "5"));
        assert_eq!(l.since(turn), None, "nothing new");
        assert!(all[0].line().ends_with("\tOSC\ta\t5\tx"));
        l.clear();
        assert_eq!(l.since(turn).unwrap().1, []);
    }
}
