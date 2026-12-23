//! MIDI controllers and programs such as Ableton Live. Listens to every
//! input, and to a port of its own that other programs can send to. Lighting
//! desks come in here as well, see [`Midi::dmx`].

use crate::{elsewhere, log::{Came, Kind}, view, Command, Live};
use lichtwerk_core::{midi::*, modify::hsb, pattern::ColorModel, Modifier, PresetBody, Show};
use midir::{Ignore, MidiInput, MidiInputConnection, MidiOutput, MidiOutputConnection};
use std::{
    collections::{BTreeMap, HashMap, HashSet, VecDeque},
    sync::{Arc, Mutex},
    time::Duration,
};
use uuid::Uuid;

/// Our own ports, which other programs see. Not on Windows, which has none.
pub const OWN_INPUT: &str = "Lichtwerk Input";
pub const OWN_OUTPUT: &str = "Lichtwerk Output";

/// How long to watch a control to tell a button from a fader.
const LEARN_SECS: f64 = 0.35;
/// MIDI clock sends this many ticks per beat.
const TICKS: usize = 24;

/// A control the user operated for a new binding.
#[derive(Clone, Debug, PartialEq)]
pub struct Learned {
    pub input: String,
    pub control: Control,
    pub fader: bool,
    /// The Shift button of the controller was held.
    pub shift: bool,
    /// It has a second control for small steps.
    pub fine: bool,
}

#[derive(Default)]
struct Clock {
    input: String,
    ticks: VecDeque<f64>,
    count: usize,
    bpm: Option<f64>,
}

#[derive(Default)]
struct State {
    inputs: Vec<String>,
    problem: Option<String>,
    last: Option<(String, Event, f64)>,
    learning: Option<Vec<(String, Event, f64)>>,
    /// Was Shift held when that began?
    learning_shift: bool,
    /// Inputs whose Shift button is held.
    shift: HashSet<String>,
    /// Buttons that are down: did they go down with Shift?
    held: HashMap<(String, Control), bool>,
    /// The clips that play on each note.
    clips: HashMap<(String, u8), Vec<u8>>,
    /// The large steps of faders that have two controls.
    coarse: HashMap<(String, Control), u16>,
    /// Buttons that send control changes, while they are down.
    down: HashMap<(String, Control), bool>,
    /// What each controller shows now.
    shown: HashMap<(String, Control), Vec<Vec<u8>>>,
    /// Buttons that have a light now, and what turns it off.
    lit: HashMap<(Option<String>, Control), Vec<Vec<u8>>>,
    /// The control set in use; the show says which one comes first.
    set: Option<String>,
    /// In which set buttons went down.
    down_in: HashMap<(String, Control), String>,
    /// Where endless knobs aim: between two choices, or at something unknown.
    aimed: HashMap<(String, Control), f64>,
    /// Hue, saturation and brightness as faders set them. White has no hue,
    /// and would forget it.
    colors: HashMap<Uuid, [f64; 3]>,
    clock: Clock,
    /// The last values of each universe that comes in.
    dmx: HashMap<u16, Vec<u8>>,
    outputs: Vec<String>,
    /// What sends something, and whether it was on.
    states: Vec<(Action, bool)>,
    /// To send at once: output and message.
    waiting: Vec<(Option<String>, Vec<u8>)>,
}

pub struct Midi {
    live: Arc<Live>,
    state: Mutex<State>,
}

/// For the settings window.
#[derive(Clone, Debug, Default)]
pub struct Status {
    pub inputs: Vec<String>,
    pub outputs: Vec<String>,
    pub problem: Option<String>,
    /// Last message: input, what, and how many seconds ago.
    pub last: Option<(String, String, f64)>,
    /// Tempo of a clock that is coming in.
    pub clock: Option<f64>,
}

/// "Note 36, channel 1"
pub fn describe(c: &Control) -> String {
    if let Control::Dmx { universe, channel, value } = c {
        let at = value.map_or(String::new(), |v| format!(" at {v}"));
        return format!("DMX channel {channel}{at}, universe {universe}");
    }
    let what = match c {
        Control::Dmx { .. } => String::new(),
        Control::Note { note, .. } => format!("Note {note}"),
        Control::Cc { cc, value: None, .. } => format!("Control {cc}"),
        Control::Cc { cc, value: Some(v), .. } => format!("Control {cc} at {v}"),
        Control::Program { program, .. } => format!("Program {program}"),
        Control::Pitch { .. } => "Pitch wheel".into(),
        Control::Clip { note, velocity, .. } => format!("Clip {note}/{velocity}"),
    };
    format!("{what}, channel {}", c.channel())
}

/// A message in words, or its bytes if it is an unusual one.
fn written(bytes: &[u8]) -> String {
    match (Event::read(bytes), bytes) {
        (Some(e), _) => format!("{}: {}", describe(&e.control), e.raw),
        (_, [0xfa]) => "Clock starts".into(),
        (_, [0xfb]) => "Clock goes on".into(),
        (_, [0xfc]) => "Clock stops".into(),
        _ => {
            let more = if bytes.len() > 16 { " …" } else { "" };
            bytes.iter().take(16).map(|b| format!("{b:02x}")).collect::<Vec<_>>().join(" ") + more
        }
    }
}

/// Fits what was operated to what it should control.
pub fn binding(show: &Show, action: Action, with: Learned) -> Result<Binding, String> {
    let action = match (action, with.fader) {
        (Action::Cue { cue, .. }, true) => Action::CueLevel { cue },
        (a, true) if !a.is_level() => return Err("that is a fader or knob; use a button for this".into()),
        (a, false) => match for_button(show, a) {
            a if a.is_level() => return Err("that is a button; use a fader or knob for this".into()),
            Action::Shift if !matches!(with.control, Control::Note { .. } | Control::Cc { .. } | Control::Dmx { .. }) => return Err("Shift needs a button that can be held".into()),
            a => a,
        },
        (a, true) => a,
    };
    let dmx = matches!(with.control, Control::Dmx { .. });
    Ok(Binding { shift: with.shift && action != Action::Shift, fine: with.fine, feedback: !dmx, ..Binding::new(Some(with.input), with.control, action) })
}

/// What a button or key does for something that can also have a fader.
fn for_button(show: &Show, action: Action) -> Action {
    match action {
        Action::CueLevel { cue } => Action::Cue { cue, how: How::Toggle },
        Action::Cue { cue, .. } if show.cues.get(&cue).is_some_and(|c| c.flash) => Action::Cue { cue, how: How::Hold },
        a => a,
    }
}

/// Fits a key to what it should control.
pub fn shortcut(show: &Show, action: Action, key: String) -> Result<Shortcut, String> {
    let action = for_button(show, action);
    if action == Action::Shift {
        return Err("on the keyboard Shift works by itself; hold it while you press the key".into());
    }
    if action.is_level() {
        return Err("a key cannot move a slider; use a fader or knob for this".into());
    }
    Ok(Shortcut { key, action })
}

/// The sliders of all cues on a page that have this one.
fn on_pages(show: &Show, pages: &[usize], m: Modifier) -> Vec<Uuid> {
    let shown = pages.iter().enumerate().filter(|(i, p)| !pages[..*i].contains(p)).filter_map(|(_, p)| show.pages.get(*p));
    let cues = shown.flat_map(|p| p.cues.iter().chain(&p.cuelist));
    let mut out: Vec<Uuid> = cues.filter_map(|c| show.cues.get(c)).filter(|c| c.modifiers.values.contains_key(&m)).map(|c| c.modifiers.id).collect();
    out.dedup();
    out
}

/// Page and cues of a frame, as one reads: from the top left.
fn frame_cues(show: &Show, frame: Uuid) -> Option<(usize, Vec<Uuid>)> {
    let (i, p, f) = show.pages.iter().enumerate().flat_map(|(i, p)| p.frames.iter().map(move |f| (i, p, f))).find(|x| x.2.modifiers.id == frame)?;
    let mut cues: Vec<(f64, f64, Uuid)> = f.cues.iter().map(|c| {
        let r = p.buttons.iter().find(|b| b.cue == *c).map_or([0.0; 4], |b| b.rect);
        (r[1], r[0], *c)
    }).collect();
    cues.sort_by(|a, b| (a.0, a.1).partial_cmp(&(b.0, b.1)).unwrap_or(std::cmp::Ordering::Equal));
    Some((i, cues.into_iter().map(|c| c.2).collect()))
}

impl Midi {
    /// Without ports; messages can be passed to [`Midi::receive`].
    pub fn new(live: Arc<Live>) -> Arc<Midi> {
        Arc::new(Midi { live, state: Mutex::default() })
    }

    /// Opens all ports and keeps looking for new ones in the background. Call
    /// it on the main thread: macOS reports new devices to the first caller.
    pub fn serve(live: Arc<Live>) -> Arc<Midi> {
        let midi = Midi::new(live);
        let _first = MidiInput::new("Lichtwerk");
        let m = midi.clone();
        std::thread::spawn(move || {
            let mut ports = Ports::default();
            let mut turn = 0u32;
            while !m.live.stopped() {
                if turn % 40 == 0 {
                    ports.scan(&m);
                }
                turn = turn.wrapping_add(1);
                m.feedback(|port, bytes, by| {
                    m.told(port, bytes, by);
                    ports.send(port, bytes);
                });
                m.announce(|port, bytes| {
                    m.told(Some(port), bytes, None);
                    ports.send(Some(port), bytes);
                });
                std::thread::sleep(Duration::from_millis(25));
            }
            m.dark(|port, bytes| ports.send(port, bytes));
            m.last_word(|port, bytes| ports.send(Some(port), bytes));
        });
        midi
    }

    /// The control set in use, empty if the show has none.
    pub fn control_set(&self) -> String {
        self.set_of(&self.live.show())
    }

    fn set_of(&self, show: &Show) -> String {
        let s = crate::lock(&self.state);
        s.set.as_ref().filter(|n| show.midi_sets.contains(n)).map_or_else(|| show.first_set().to_string(), String::clone)
    }

    /// Takes a control set in use, or without a name the one the show begins with.
    pub fn choose_set(&self, name: Option<&str>) {
        crate::lock(&self.state).set = name.map(str::to_string);
    }

    /// Another show has other controls and lights.
    pub fn new_show(&self) {
        let mut s = crate::lock(&self.state);
        s.set = None;
        s.down_in.clear();
        s.aimed.clear();
        s.colors.clear();
    }

    pub fn status(&self) -> Status {
        let now = self.live.now();
        let s = crate::lock(&self.state);
        Status {
            inputs: s.inputs.clone(),
            outputs: s.outputs.clone(),
            problem: s.problem.clone(),
            last: s.last.as_ref().map(|(p, e, t)| (p.clone(), describe(&e.control), now - t)),
            clock: s.clock.bpm.filter(|_| s.clock.ticks.back().is_some_and(|t| now - t < 1.0)),
        }
    }

    /// The next control operated is for a new binding and does nothing else.
    pub fn learn(&self, on: bool) {
        crate::lock(&self.state).learning = on.then(Vec::new);
    }

    /// What was operated since `learn(true)`, once it is clear.
    pub fn learned(&self) -> Option<Learned> {
        let now = self.live.now();
        let mut s = crate::lock(&self.state);
        let seen = s.learning.as_ref()?;
        let (input, first, start) = seen.first()?;
        if now - start < LEARN_SECS {
            return None;
        }
        let values: Vec<u16> = seen.iter().filter(|(i, e, _)| i == input && e.control == first.control).map(|e| e.1.raw).collect();
        let fader = match first.control {
            Control::Pitch { .. } => true,
            // Buttons send the ends only.
            Control::Cc { .. } => values.iter().any(|v| !matches!(v, 0 | 127)),
            Control::Dmx { .. } => values.iter().any(|v| !matches!(v, 0 | 255)),
            _ => false,
        };
        // Large and small steps come together, 32 controls apart.
        let sent = |c: Control| seen.iter().any(|(i, e, _)| i == input && e.control == c);
        let (control, fine) = match first.control {
            Control::Cc { channel, cc: cc @ 0..32, value } if fader && sent(Control::Cc { channel, cc: cc + 32, value }) => (first.control, true),
            Control::Cc { channel, cc: cc @ 32..64, value } if fader && sent(Control::Cc { channel, cc: cc - 32, value }) => (Control::Cc { channel, cc: cc - 32, value }, true),
            c => (c, false),
        };
        let r = Learned { input: input.clone(), control, fader, fine, shift: s.learning_shift };
        s.learning = None;
        Some(r)
    }

    pub fn receive(&self, input: &str, bytes: &[u8]) {
        let now = self.live.now();
        let odd = |came| self.live.log.add(Kind::Midi, || (input.into(), written(bytes), came));
        if let [b @ 0xf8..=0xff] = bytes {
            // The clock ticks 24 times a beat, which would bury all else.
            if !matches!(b, 0xf8 | 0xfe) {
                odd(Came::Nothing(if self.live.show().midi_clock { "part of the clock" } else { "the show does not follow MIDI clock" }));
            }
            return self.clock(input, *b, now);
        }
        // Time code comes a hundred times a second, so it stays out of the log.
        if let [0xf1, part] = bytes {
            return crate::lock(&self.live.timecode).quarter(input, *part, now);
        }
        match Event::read(bytes) {
            Some(e) => self.event(input, e, now),
            None => odd(Came::Nothing("Lichtwerk does not use this message")),
        }
    }

    /// Values of a universe from a lighting desk, from channel 1 on. What
    /// changed counts as operated. Where all stands when the desk is connected
    /// moves nothing.
    pub fn dmx(&self, universe: u16, values: &[u8]) {
        let now = self.live.now();
        let changed: Vec<Event> = {
            let mut s = crate::lock(&self.state);
            let last = s.dmx.entry(universe).or_default();
            let changed = last.iter().zip(values).zip(1..).filter(|((a, b), _)| a != b).map(|((_, b), c)| Event::dmx(universe, c, *b)).collect();
            // A desk may send fewer channels now and then.
            let known = last.len().min(values.len());
            last[..known].copy_from_slice(&values[..known]);
            last.extend(&values[known..]);
            changed
        };
        changed.into_iter().for_each(|e| self.event(DMX_INPUT, e, now));
    }

    /// What was sent back or to others.
    fn told(&self, to: Option<&str>, bytes: &[u8], by: Option<&Binding>) {
        self.live.log.add_by(Kind::Midi, by.cloned(), || (to.unwrap_or("all controllers").into(), written(bytes), Came::Sent));
    }

    /// The values that came in last, by universe.
    pub fn dmx_now(&self) -> BTreeMap<u16, Vec<u8>> {
        crate::lock(&self.state).dmx.iter().map(|(u, v)| (*u, v.clone())).collect()
    }

    fn event(&self, input: &str, e: Event, now: f64) {
        let mut by = None;
        let came = self.act(input, e, now, &mut by);
        let kind = if input == DMX_INPUT { Kind::Dmx } else { Kind::Midi };
        self.live.log.add_by(kind, by, || (if kind == Kind::Dmx { String::new() } else { input.into() }, format!("{}: {}", describe(&e.control), e.raw), came));
    }

    /// `by` becomes the assignment that did it, if the log wants to know.
    fn act(&self, input: &str, e: Event, now: f64, by: &mut Option<Binding>) -> Came {
        let key = (input.to_string(), e.control);
        let show = self.live.show();
        let set = self.set_of(&show);
        // Shift comes up in any set, but goes down only where it is one.
        let is_shift = |b: &&Binding| b.action == Action::Shift && b.from(input) && b.near(&e) && (b.counts_in(&set) || b.pressed(&e) == Some(false) && !show.midi.iter().any(|o| o.action != Action::Shift && o.counts_in(&set) && o.from(input) && o.near(&e)));
        if let Some(b) = show.midi.iter().find(is_shift) {
            *by = self.live.log.is_on().then(|| b.clone());
            let mut s = crate::lock(&self.state);
            s.last = Some((input.into(), e, now));
            match (b.pressed(&e), b.latch) {
                (Some(true), true) if s.shift.contains(input) => drop(s.shift.remove(input)),
                (Some(true), _) => drop(s.shift.insert(input.into())),
                (Some(false), false) => drop(s.shift.remove(input)),
                _ => {}
            }
            return Came::Done(if s.shift.contains(input) { "Shift held" } else { "Shift let go" }.into());
        }
        let shifted = self.shifted(&show, Some(input));
        {
            let mut s = crate::lock(&self.state);
            s.last = Some((input.into(), e, now));
            if let Some(l) = &mut s.learning {
                // A release alone comes from the button used before.
                if !l.is_empty() || e.raw > 0 || !matches!(e.control, Control::Note { .. }) {
                    if l.is_empty() {
                        s.learning_shift = shifted;
                    }
                    s.learning.as_mut().into_iter().for_each(|l| l.push((input.into(), e, now)));
                }
                return Came::Nothing("being assigned");
            }
            if matches!(e.control, Control::Cc { cc: 0..32, .. }) {
                s.coarse.insert(key.clone(), e.raw);
            }
        }
        let pages = self.live.pages();
        let set = self.set_for(&show, set, &key, &e);
        let all: Vec<&Binding> = show.midi.iter().filter(|b| b.counts_in(&set) && b.from(input) && b.near(&e)).collect();
        if all.is_empty() {
            return Came::Nothing("nothing is assigned to this");
        }
        let shift = self.layer(&key, &all, &e, shifted);
        // The end of a note ends the clip that began last.
        let ended = match e.control {
            Control::Note { note, .. } if all.iter().any(|b| matches!(b.control, Control::Clip { .. })) => {
                let mut s = crate::lock(&self.state);
                let on = s.clips.entry((input.into(), note)).or_default();
                if e.raw > 0 {
                    on.push(e.raw as u8);
                    None
                } else {
                    on.pop()
                }
            }
            _ => None,
        };
        let (mut pressed, mut out_of_sight) = (false, false);
        let (mut done, mut problems) = (vec![], vec![]);
        let mut before: HashMap<Control, Option<bool>> = HashMap::new();
        for b in all.iter().filter(|b| b.shift == shift) {
            let hidden = b.action.cue().is_some_and(|c| elsewhere(&show, c, &pages).is_some());
            out_of_sight |= hidden;
            // One on show counts before one that is not.
            if self.live.log.is_on() && (by.is_none() || !hidden && done.is_empty() && problems.is_empty()) {
                *by = Some((*b).clone());
            }
            let r = if b.action.is_level() {
                if hidden { continue }
                let Some(level) = self.level(b, &key, &e) else { continue };
                // The control is where it should be, so nothing to send back.
                if !b.steps {
                    let m = b.show(level);
                    let mut s = crate::lock(&self.state);
                    s.shown.insert((input.into(), b.control), m.clone());
                    s.shown.insert((b.input.clone().unwrap_or_default(), b.control), m);
                }
                self.set(&b.action, level)
            } else {
                let mut press = b.pressed(&e);
                if let (true, Some(p)) = (e.control.is_position(), press) {
                    // A moving fader on a button must not press it again and again.
                    let before = *before.entry(b.control).or_insert_with(|| crate::lock(&self.state).down.insert((input.into(), b.control), p));
                    // One of several values can come again, and others mean nothing if it did not.
                    let again = if b.control.only().is_some() { !p && before != Some(true) } else { before == Some(p) };
                    press = press.filter(|_| !again);
                }
                if let (Control::Clip { velocity, .. }, Some(false)) = (b.control, press) {
                    press = press.filter(|_| ended == Some(velocity));
                }
                // Such a button sends one message per press, on and off in turn.
                if b.latch && !b.action.is_held() {
                    press = press.map(|_| true);
                }
                pressed |= press.is_some();
                match press {
                    Some(true) if hidden && matches!(b.control, Control::Clip { .. }) => {
                        // Clips bring their page with them.
                        let of = b.action.cue().and_then(|c| elsewhere(&show, c, &pages)).unwrap_or_default();
                        self.live.apply(Command::Page { page: of.into(), fade: None }).and_then(|_| self.press(&show, &b.action))
                    }
                    Some(true) if !hidden => self.press(&show, &b.action),
                    Some(false) => self.let_go(&b.action),
                    _ => continue,
                }
            };
            match r {
                Ok(s) => done.push(s),
                Err(problem) => {
                    eprintln!("{} {}: {problem}", describe(&b.control), e.raw);
                    problems.push(problem);
                }
            }
        }
        if !matches!(e.control, Control::Pitch { .. }) && pressed && !all.iter().any(|b| b.action.is_level()) {
            // Some controllers switch their own light, so send ours again.
            let mut s = crate::lock(&self.state);
            for b in &all {
                s.shown.remove(&(b.input.clone().unwrap_or_default(), b.control));
            }
        }
        done.retain(|d| !d.is_empty());
        if !problems.is_empty() {
            Came::Failed(problems.join(", "))
        } else if !done.is_empty() {
            Came::Done(done.join(", "))
        } else if out_of_sight {
            Came::Nothing("its cue is on another page")
        } else {
            Came::Nothing("no change")
        }
    }

    /// What a button began in one control set ends in it, also when another
    /// one was chosen meanwhile.
    fn set_for(&self, show: &Show, set: String, key: &(String, Control), e: &Event) -> String {
        if show.midi_sets.is_empty() || show.midi.iter().any(|b| b.action.is_level() && b.counts_in(&set) && b.from(&key.0) && b.near(e)) {
            return set;
        }
        let mut s = crate::lock(&self.state);
        match e.control.pressed(e) {
            Some(true) => {
                s.down_in.insert(key.clone(), set.clone());
                set
            }
            Some(false) => s.down_in.remove(key).filter(|n| show.midi_sets.contains(n)).unwrap_or(set),
            None => set,
        }
    }

    /// Is the Shift button held? On any input if none is named.
    fn shifted(&self, show: &Show, input: Option<&str>) -> bool {
        let set = self.set_of(show);
        let s = crate::lock(&self.state);
        s.shift.iter().filter(|i| input.is_none_or(|n| n == *i)).any(|i| show.midi.iter().any(|b| b.action == Action::Shift && b.counts_in(&set) && b.from(i)))
    }

    /// Which jobs of a control count now, those with Shift or the others?
    fn layer(&self, key: &(String, Control), all: &[&Binding], e: &Event, shifted: bool) -> bool {
        // Without a second job a control keeps doing its first.
        let now = shifted && all.iter().any(|b| b.shift);
        if all.iter().any(|b| b.action.is_level()) {
            return now;
        }
        let mut s = crate::lock(&self.state);
        match e.control.pressed(e) {
            Some(true) => *s.held.entry(key.clone()).or_insert(now),
            // What went down with Shift is let go with it, also when Shift came up first.
            Some(false) => s.held.remove(key).unwrap_or(now),
            None => now,
        }
    }

    /// Where a message puts what the binding controls, 0..1.
    fn level(&self, b: &Binding, key: &(String, Control), e: &Event) -> Option<f64> {
        if b.steps {
            let turn = if e.raw < 64 { e.raw as f64 } else { e.raw as f64 - 128.0 };
            let turn = turn * b.speed / 100.0 * if b.inverted { -1.0 } else { 1.0 };
            let key = (key.0.clone(), b.control);
            let Action::Property { property, lights } = &b.action else {
                return Some((self.now(&b.action, &self.live.pages()) + turn).clamp(0.0, 1.0));
            };
            let aimed = crate::lock(&self.state).aimed.get(&key).copied();
            let from = match (self.place(property, lights.as_deref()), aimed) {
                // Still at the choice it last came to: it goes on from in between.
                (Some((at, half)), Some(aim)) if (at - aim).abs() <= half => aim,
                (Some((at, _)), _) => at,
                (None, aim) => aim.unwrap_or(0.0),
            };
            // The colours are a circle.
            let to = if property == "hue" { (from + turn).rem_euclid(1.0) } else { (from + turn).clamp(0.0, 1.0) };
            crate::lock(&self.state).aimed.insert(key, to);
            return Some(to);
        }
        if !b.fine {
            return Some(b.turned(b.within(e)));
        }
        let raw = if e.control == b.control {
            e.raw << 7
        } else {
            crate::lock(&self.state).coarse.get(&(key.0.clone(), b.control))? << 7 | e.raw
        };
        Some(b.turned(raw as f64 / 16383.0))
    }

    fn set(&self, a: &Action, level: f64) -> Result<String, String> {
        self.live.apply(match a {
            Action::CueLevel { cue } => Command::CueLevel { cue: cue.to_string(), level },
            Action::Modifier { of, modifier } => Command::Modify { of: *of, modifier: *modifier, value: Some(modifier.at(level)) },
            Action::Crossfade => Command::Crossfade { level, back: false, pick_up: true },
            Action::Tempo { low, high } => Command::Tempo { bpm: ((low + (high - low) * level) * 10.0).round() / 10.0 },
            Action::Everywhere { modifier } => return self.everywhere(*modifier, Some(modifier.at(level))),
            Action::Property { property, lights } => return self.property(property, lights.as_deref(), level),
            _ => Command::Master { level },
        })
    }

    /// Moves a slider of every cue on the pages on show that has it.
    fn everywhere(&self, modifier: Modifier, value: Option<f64>) -> Result<String, String> {
        for of in on_pages(&self.live.show(), &self.live.pages(), modifier) {
            self.live.apply(Command::Modify { of, modifier, value })?;
        }
        Ok(modifier.label().into())
    }

    /// Each light goes to the same place in what it can do.
    fn property(&self, property: &str, lights: Option<&[Uuid]>, level: f64) -> Result<String, String> {
        let show = self.live.show();
        let lights = lights.map_or_else(|| self.live.selected(), <[Uuid]>::to_vec);
        if let Some(part) = view::color_part(property) {
            return self.paint(&lights, part, level);
        }
        if view::CHOICES.contains(&property) {
            return self.pick_one(property, &lights, |_, n| Some((level * (n - 1) as f64).round() as usize));
        }
        let mut same: Vec<(f64, Vec<String>)> = vec![];
        for f in show.fixtures.iter().filter(|f| lights.contains(&f.id)) {
            let Some((lo, hi)) = view::range(&view::controls(&show, f)[property]) else { continue };
            let v = lo + (hi - lo) * level;
            match same.iter_mut().find(|s| s.0 == v) {
                Some(s) => s.1.push(f.id.to_string()),
                None => same.push((v, vec![f.id.to_string()])),
            }
        }
        for (v, fixtures) in same {
            self.live.apply(Command::SetFixtures { fixtures, values: [(property.to_string(), v.into())].into(), leds: vec![] })?;
        }
        Ok(property.into())
    }

    /// Hue, saturation and brightness of the colour lights have now.
    fn colors(&self, lights: &[Uuid]) -> Vec<(Uuid, [f64; 3], bool)> {
        let known = crate::lock(&self.state).colors.clone();
        self.live.read(|e| {
            let can = |f: &&lichtwerk_core::Fixture| lights.contains(&f.id) && !view::controls(e.show(), f)["color"].is_null();
            e.show().fixtures.iter().filter(can).map(|f| {
                let now = view::color_now(e, f).unwrap_or([1.0; 3]);
                // What a fader set counts as long as it is still there.
                match known.get(&f.id).filter(|k| view::hex(ColorModel::Hsb.rgb(**k)) == view::hex(now)) {
                    Some(k) => (f.id, *k, true),
                    None => (f.id, hsb(now), false),
                }
            }).collect()
        })
    }

    /// Changes one part of the colour of each light.
    fn paint(&self, lights: &[Uuid], part: usize, level: f64) -> Result<String, String> {
        let mut same: BTreeMap<String, Vec<String>> = BTreeMap::new();
        for (id, mut c, known) in self.colors(lights) {
            c[part] = level;
            // White has every hue, so choosing one must show something.
            if part == 0 && !known && c[1] == 0.0 {
                c[1] = 1.0;
                c[2] = if c[2] == 0.0 { 1.0 } else { c[2] };
            }
            same.entry(view::hex(ColorModel::Hsb.rgb(c))).or_default().push(id.to_string());
            crate::lock(&self.state).colors.insert(id, c);
        }
        for (color, fixtures) in same {
            self.live.apply(Command::SetFixtures { fixtures, values: [("color".to_string(), color.into())].into(), leds: vec![] })?;
        }
        Ok("colour".into())
    }

    /// Gives each light one of its choices. `which` hears what it has now and how many there are.
    fn pick_one(&self, property: &str, lights: &[Uuid], which: impl Fn(usize, usize) -> Option<usize>) -> Result<String, String> {
        let same: BTreeMap<String, Vec<Uuid>> = self.live.read(|e| {
            let mut same: BTreeMap<String, Vec<Uuid>> = BTreeMap::new();
            for f in e.show().fixtures.iter().filter(|f| lights.contains(&f.id)) {
                let all = view::choices(e.show(), f, property);
                let Some(i) = (!all.is_empty()).then(|| which(view::chosen(e, f, property, &all), all.len())).flatten() else { continue };
                if let Some(c) = all.get(i) {
                    same.entry(c.clone()).or_default().push(f.id);
                }
            }
            same
        });
        for (state, fixtures) in same {
            let props = view::choose(property, &state).ok_or("that has no choices")?;
            self.live.apply(Command::SetProps { fixtures, props, leds: vec![] })?;
        }
        Ok(property.into())
    }

    /// Where the first light that has it stands, 0..1, and how far around
    /// that still means the same.
    fn place(&self, property: &str, lights: Option<&[Uuid]>) -> Option<(f64, f64)> {
        let lights = lights.map_or_else(|| self.live.selected(), <[Uuid]>::to_vec);
        if let Some(part) = view::color_part(property) {
            return self.colors(&lights).first().map(|c| (c.1[part], 0.0));
        }
        self.live.read(|e| {
            let show = e.show();
            let mut lights = show.fixtures.iter().filter(|f| lights.contains(&f.id));
            if view::CHOICES.contains(&property) {
                return lights.find_map(|f| {
                    let all = view::choices(show, f, property);
                    let last = all.len().checked_sub(1)?.max(1) as f64;
                    Some((view::chosen(e, f, property, &all) as f64 / last, 0.5 / last + 1e-9))
                });
            }
            let (f, (lo, hi)) = lights.find_map(|f| Some((f, view::range(&view::controls(show, f)[property]).filter(|(lo, hi)| hi > lo)?)))?;
            Some((((view::standing(e, f, property)? - lo) / (hi - lo)).clamp(0.0, 1.0), 0.01))
        })
    }

    /// Does what a key is for. Cues on a page that is not shown are left alone.
    pub fn key(&self, a: &Action, down: bool) -> Result<String, String> {
        let show = self.live.show();
        match a.cue().and_then(|c| elsewhere(&show, c, &self.live.pages())) {
            _ if !down => self.let_go(a),
            Some(_) => Ok(String::new()),
            None => self.press(&show, a),
        }
    }

    fn press(&self, show: &Show, a: &Action) -> Result<String, String> {
        let run = |c| self.live.apply(c);
        match a {
            Action::Cue { cue, how } => {
                let cue = cue.to_string();
                run(match how {
                    How::Toggle => Command::Toggle { cue, fade: None },
                    How::Hold | How::On => Command::Activate { cue, fade: None },
                    How::Off => Command::Deactivate { cue, fade: None },
                })
            }
            Action::Preset { preset, how } => run(match how {
                How::Toggle => Command::TogglePreset { preset: *preset },
                How::Hold | How::On => Command::PresetOn { preset: *preset },
                How::Off => Command::PresetOff { preset: *preset },
            }),
            Action::Page { page } if show.pages.iter().any(|p| p.name == *page) => run(Command::Page { page: page.clone(), fade: None }),
            Action::Page { .. } => Err("the page is gone".into()),
            Action::CuelistNext => run(Command::Go { page: None, back: false, fade: None }),
            Action::CuelistBack => run(Command::Go { page: None, back: true, fade: None }),
            Action::CuelistStartStop => run(Command::RunCuelist { page: None, on: None }),
            Action::CuelistPause => run(Command::PauseCuelist { page: None, on: None }),
            Action::CuesOff => run(Command::DeactivateAll { fade: None }),
            Action::Blackout => run(Command::Blackout { on: !self.live.read(|e| e.blackout) }),
            Action::Freeze => run(Command::Freeze { on: !self.live.read(|e| e.is_frozen()) }),
            Action::Blind => run(Command::Blind { on: !self.live.is_blind(), keep: true }),
            Action::Tap => run(Command::Tap),
            Action::PageStep { back } => {
                let n = show.pages.len();
                let at = self.live.page() + if *back { n.max(1) - 1 } else { 1 };
                let page = show.pages.get(at % n.max(1)).ok_or("there are no pages")?;
                run(Command::Page { page: page.name.clone(), fade: None })
            }
            Action::Sync { downbeat } => run(Command::Sync { downbeat: *downbeat }),
            Action::DoubleTempo => run(Command::Tempo { bpm: self.live.read(|e| e.bpm) * 2.0 }),
            Action::HalfTempo => run(Command::Tempo { bpm: self.live.read(|e| e.bpm) / 2.0 }),
            Action::Clear => run(Command::ClearFixtures { fixtures: vec![], leds: vec![] }),
            Action::PresetsOff { sequences } => {
                let on = self.live.read(|e| e.active_presets());
                let of = |p: &Uuid| show.presets.get(p).is_some_and(|p| !*sequences || matches!(p.body, PresetBody::Sequence(_)));
                on.into_iter().filter(of).try_for_each(|preset| run(Command::PresetOff { preset }).map(drop)).map(|_| "presets off".into())
            }
            Action::FrameOff { frame } => {
                let (_, cues) = frame_cues(show, *frame).ok_or("the frame is gone")?;
                let on = self.live.read(|e| e.active_cues());
                for c in cues.iter().filter(|c| on.contains(c)) {
                    run(Command::Deactivate { cue: c.to_string(), fade: None })?;
                }
                Ok("frame off".into())
            }
            Action::FrameStep { frame, back } => {
                let (page, cues) = frame_cues(show, *frame).ok_or("the frame is gone")?;
                if !self.live.pages().contains(&page) || cues.is_empty() {
                    return Ok(String::new());
                }
                let on = self.live.read(|e| e.active_cues());
                let n = cues.len();
                let next = match (cues.iter().position(|c| on.contains(c)), back) {
                    (Some(i), false) => (i + 1) % n,
                    (Some(i), true) => (i + n - 1) % n,
                    (None, false) => 0,
                    (None, true) => n - 1,
                };
                let r = run(Command::Activate { cue: cues[next].to_string(), fade: None });
                let on = self.live.read(|e| e.active_cues());
                for c in cues.iter().filter(|c| **c != cues[next] && on.contains(c)) {
                    run(Command::Deactivate { cue: c.to_string(), fade: None })?;
                }
                r
            }
            Action::ResetModifier { of, modifier, start } => {
                let value = (!start).then(|| modifier.neutral());
                match of {
                    Some(of) => run(Command::Modify { of: *of, modifier: *modifier, value }),
                    None => self.everywhere(*modifier, value),
                }
            }
            Action::Select { what } => {
                let all = show.lights_by_name();
                let now = self.live.selected();
                let (n, at) = (all.len(), all.iter().position(|l| now.contains(l)));
                self.live.pick(match (what, at) {
                    (Pick::All, _) => all,
                    (Pick::None, _) => vec![],
                    (Pick::These(l), _) => l.clone(),
                    _ if n == 0 => vec![],
                    (Pick::Next, at) => vec![all[at.map_or(0, |i| (i + 1) % n)]],
                    (Pick::Back, at) => vec![all[at.map_or(n - 1, |i| (i + n - 1) % n)]],
                });
                Ok("lights selected".into())
            }
            Action::Choose { property, to, lights } => {
                let lights = lights.clone().unwrap_or_else(|| self.live.selected());
                self.pick_one(property, &lights, |now, n| match to {
                    Choice::Next => Some((now + 1) % n),
                    Choice::Back => Some((now + n - 1) % n),
                    Choice::Number(i) => i.checked_sub(1),
                })
            }
            Action::ControlSet { name } if show.midi_sets.contains(name) => {
                self.choose_set(Some(name));
                Ok(name.clone())
            }
            Action::ControlSet { .. } => Err("the control set is gone".into()),
            Action::ControlSetStep { back } => {
                let (all, now) = (&show.midi_sets, self.set_of(show));
                let n = all.len().max(1);
                let at = all.iter().position(|s| *s == now).unwrap_or(0) + if *back { n - 1 } else { 1 };
                self.choose_set(all.get(at % n).map(String::as_str));
                Ok(self.set_of(show))
            }
            // The rest needs a fader, and Shift is up to each controller.
            _ => Ok(String::new()),
        }
    }

    /// Works on every page, so no light hangs when the page changes meanwhile.
    fn let_go(&self, a: &Action) -> Result<String, String> {
        match a {
            // In a group that always keeps one on, the last one stays.
            Action::Cue { cue, how: How::Hold } => Ok(self.live.apply(Command::Deactivate { cue: cue.to_string(), fade: None }).unwrap_or_default()),
            Action::Preset { preset, how: How::Hold } => self.live.apply(Command::PresetOff { preset: *preset }),
            _ => Ok(String::new()),
        }
    }

    /// Where the thing a binding controls stands, 0..1.
    fn now(&self, a: &Action, pages: &[usize]) -> f64 {
        let on = |v: bool| if v { 1.0 } else { 0.0 };
        if *a == Action::Crossfade {
            return self.live.crossfader();
        }
        match a {
            Action::Property { property, lights } => return self.place(property, lights.as_deref()).map_or(0.0, |p| p.0),
            Action::Choose { property, to: Choice::Number(n), lights } => {
                let lights = lights.clone().unwrap_or_else(|| self.live.selected());
                return on(self.live.read(|e| e.show().fixtures.iter().filter(|f| lights.contains(&f.id)).find_map(|f| {
                    let all = view::choices(e.show(), f, property);
                    (!all.is_empty()).then(|| view::chosen(e, f, property, &all) + 1 == *n)
                })) == Some(true));
            }
            Action::ControlSet { name } => return on(self.control_set() == *name),
            _ => {}
        }
        if *a == Action::Blind {
            return on(self.live.is_blind());
        }
        self.live.read(|e| match a {
            Action::Cue { cue, .. } => on(e.active_cues().contains(cue)),
            Action::Preset { preset, .. } => on(e.active_presets().contains(preset)),
            Action::Page { page: name } => on(e.show().pages.get(pages[0]).is_some_and(|p| p.name == *name)),
            Action::CuelistStartStop => {
                let active = e.active_cues();
                on(e.show().pages.get(pages[0]).is_some_and(|p| p.cuelist.iter().any(|c| active.contains(c))))
            }
            Action::Blackout => on(e.blackout),
            Action::Freeze => on(e.is_frozen()),
            Action::Master => e.master,
            Action::Modifier { of, modifier } => {
                let v = e.show().all_modifiers().find(|m| m.id == *of).map(|m| e.modifier(m, *modifier));
                modifier.place(v.unwrap_or(modifier.neutral()))
            }
            Action::CueLevel { cue } => e.cue_level(*cue).unwrap_or(0.0),
            Action::Tempo { low, high } if low != high => ((e.bpm - low) / (high - low)).clamp(0.0, 1.0),
            Action::Everywhere { modifier } => {
                let first = on_pages(e.show(), pages, *modifier).into_iter().next();
                let v = first.and_then(|of| e.show().all_modifiers().find(|m| m.id == of)).map(|m| e.modifier(m, *modifier));
                modifier.place(v.unwrap_or(modifier.neutral()))
            }
            _ => 0.0,
        })
    }

    /// Lights buttons and moves motor faders. Sends changes only.
    fn feedback(&self, mut send: impl FnMut(Option<&str>, &[u8], Option<&Binding>)) {
        let (show, pages) = (self.live.show(), self.live.pages());
        let set = self.set_of(&show);
        let mut want: BTreeMap<(Option<String>, String), (&Binding, bool, f64)> = BTreeMap::new();
        let any_shift = show.midi.iter().any(|b| b.shift);
        for b in show.midi.iter().filter(|b| b.feedback && b.counts_in(&set)) {
            let shifted = (any_shift || b.action == Action::Shift) && self.shifted(&show, b.input.as_deref());
            // With Shift held, a control shows its second job if it has one.
            let second = || show.midi.iter().any(|o| o.shift && o.counts_in(&set) && o.control == b.control && (o.input == b.input || o.input.is_none() || b.input.is_none()));
            if b.shift != (shifted && (b.shift || second())) {
                continue;
            }
            // One button can have a job on each page.
            let hidden = b.action.cue().is_some_and(|c| elsewhere(&show, c, &pages).is_some());
            let level = match b.action {
                Action::Shift if shifted => 1.0,
                _ if hidden => 0.0,
                _ => self.now(&b.action, &pages),
            };
            // What is on show counts before what is not, which may have other colours.
            let w = want.entry((b.input.clone(), describe(&b.control))).or_insert((b, !hidden, level));
            if (!hidden, level) > (w.1, w.2) {
                *w = (b, !hidden, level);
            }
        }
        let mut out = vec![];
        {
            let mut s = crate::lock(&self.state);
            // Buttons without a job now, such as in another control set, go dark.
            let lit = want.iter().filter(|(_, (b, ..))| !b.action.is_level()).map(|((input, _), (b, ..))| ((input.clone(), b.control), b.dark())).collect();
            let gone: Vec<_> = std::mem::replace(&mut s.lit, lit).into_iter()
                .filter(|((i, c), _)| !want.contains_key(&(i.clone(), describe(c)))).collect();
            for ((input, control), m) in gone {
                s.shown.remove(&(input.clone().unwrap_or_default(), control));
                out.extend(m.into_iter().map(|m| (input.clone(), m, None)));
            }
            for ((input, _), (b, visible, level)) in want {
                let m = if visible || b.action.is_level() { b.show(level) } else { b.dark() };
                let key = (input.clone().unwrap_or_default(), b.control);
                if s.shown.get(&key) != Some(&m) {
                    s.shown.insert(key, m.clone());
                    out.extend(m.into_iter().map(|m| (input.clone(), m, Some(b))));
                }
            }
        }
        for (input, m, by) in out {
            send(input.as_deref(), &m, by);
        }
    }

    /// Sends what the show wants others to know, when something goes on or
    /// off. How things are when a show opens is no news.
    pub fn announce(&self, mut send: impl FnMut(&str, &[u8])) {
        let (show, pages) = (self.live.show(), self.live.pages());
        let mut states: Vec<(Action, bool)> = vec![];
        for o in &show.midi_out {
            if !states.iter().any(|s| s.0 == o.action) {
                states.push((o.action.clone(), self.now(&o.action, &pages) > 0.0));
            }
        }
        let (before, mut out) = {
            let mut s = crate::lock(&self.state);
            (std::mem::replace(&mut s.states, states.clone()), std::mem::take(&mut s.waiting))
        };
        let changed = |a: &Action| {
            let on = states.iter().find(|s| s.0 == *a)?.1;
            (before.iter().find(|s| s.0 == *a)?.1 != on).then_some(on)
        };
        // First what ends, then what begins: both may use the same note.
        for turn in [false, true] {
            for o in show.midi_out.iter().filter(|o| changed(&o.action) == Some(turn)) {
                out.extend(if turn { &o.on } else { &o.off }.iter().map(|m| (o.to.clone(), m.bytes())));
            }
        }
        for (to, m) in out {
            send(to.as_deref().unwrap_or(OWN_INPUT), &m);
        }
    }

    /// So that no note hangs when the program ends.
    fn last_word(&self, mut send: impl FnMut(&str, &[u8])) {
        let on = std::mem::take(&mut crate::lock(&self.state).states);
        for o in &self.live.show().midi_out {
            if let Some(m) = o.off.as_ref().filter(|_| on.iter().any(|s| s.1 && s.0 == o.action)) {
                send(o.to.as_deref().unwrap_or(OWN_INPUT), &m.bytes());
            }
        }
    }

    /// Sends a message right away, to try it out.
    pub fn send(&self, to: Option<&str>, m: &Message) -> Result<(), String> {
        m.check()?;
        crate::lock(&self.state).waiting.push((to.map(str::to_string), m.bytes()));
        Ok(())
    }

    /// Everything lit goes dark, except faders, which stay where they are.
    fn dark(&self, mut send: impl FnMut(Option<&str>, &[u8])) {
        let show = self.live.show();
        let set = self.set_of(&show);
        for b in show.midi.iter().filter(|b| b.feedback && b.counts_in(&set) && !b.action.is_level()) {
            for m in b.dark() {
                send(b.input.as_deref(), &m);
            }
        }
    }

    fn clock(&self, input: &str, byte: u8, now: f64) {
        let mut s = crate::lock(&self.state);
        let c = &mut s.clock;
        let quiet = c.ticks.back().is_none_or(|t| now - t > 1.0);
        if c.input != input && !quiet {
            // Two clocks at once would fight.
            return;
        }
        if c.input != input || quiet {
            *c = Clock { input: input.into(), ..Clock::default() };
        }
        match byte {
            // Start: the next tick is a beat.
            0xfa => c.count = 0,
            0xf8 => {
                c.ticks.push_back(now);
                if c.ticks.len() > 4 * TICKS + 1 {
                    c.ticks.pop_front();
                }
                let beat = c.count % TICKS == 0;
                c.count += 1;
                let n = c.ticks.len() - 1;
                if !beat || n < TICKS {
                    return;
                }
                let bpm = 60.0 * n as f64 / TICKS as f64 / (now - c.ticks[0]);
                if !(20.0..=400.0).contains(&bpm) {
                    return;
                }
                c.bpm = Some(bpm);
                drop(s);
                if self.live.show().midi_clock {
                    self.live.beat_at(bpm, now);
                }
            }
            _ => {}
        }
    }
}

/// Passes time on the main thread of a program without a window. macOS only
/// reports new MIDI devices while that thread listens; a window does it anyway.
pub fn idle(time: Duration) {
    let start = std::time::Instant::now();
    #[cfg(target_os = "macos")]
    {
        use core_foundation::runloop::{kCFRunLoopDefaultMode, CFRunLoop};
        CFRunLoop::run_in_mode(unsafe { kCFRunLoopDefaultMode }, time, false);
    }
    // Returns at once if there is nothing to listen to.
    std::thread::sleep(time.saturating_sub(start.elapsed()));
}

/// ALSA adds port numbers that change every time.
fn tidy(name: &str) -> String {
    match name.rsplit_once(' ') {
        Some((n, tail)) if tail.contains(':') && tail.chars().all(|c| c.is_ascii_digit() || c == ':') => n.into(),
        _ => name.into(),
    }
}

/// Names of the ports in a list, made unique, without our own.
fn names(all: impl Iterator<Item = String>) -> Vec<Option<String>> {
    let mut seen: HashMap<String, usize> = HashMap::new();
    all.map(|n| {
        let n = tidy(&n);
        if n.contains(OWN_INPUT) || n.contains(OWN_OUTPUT) {
            return None;
        }
        let count = seen.entry(n.clone()).or_insert(0);
        *count += 1;
        Some(if *count > 1 { format!("{n} ({count})") } else { n })
    }).collect()
}

#[derive(Default)]
struct Ports {
    inputs: BTreeMap<String, MidiInputConnection<()>>,
    outputs: BTreeMap<String, MidiOutputConnection>,
    own_input: Option<MidiInputConnection<()>>,
    own_output: Option<MidiOutputConnection>,
}

impl Ports {
    fn listen(midi: &Arc<Midi>, name: &str) -> impl FnMut(u64, &[u8], &mut ()) + Send + 'static {
        let (m, name) = (midi.clone(), name.to_string());
        move |_, bytes, _| m.receive(&name, bytes)
    }

    /// The system's MIDI service can refuse while it starts, so this is tried
    /// with every scan until both ports are there.
    #[cfg(unix)]
    fn open_own(&mut self, midi: &Arc<Midi>) {
        use midir::os::unix::{VirtualInput, VirtualOutput};
        if self.own_input.is_none() {
            if let Ok(mut i) = MidiInput::new("Lichtwerk") {
                i.ignore(Ignore::SysexAndActiveSense);
                self.own_input = i.create_virtual(OWN_INPUT, Ports::listen(midi, OWN_INPUT), ()).ok();
            }
        }
        if self.own_output.is_none() {
            self.own_output = MidiOutput::new("Lichtwerk").ok().and_then(|o| o.create_virtual(OWN_OUTPUT).ok());
        }
    }

    #[cfg(not(unix))]
    fn open_own(&mut self, _: &Arc<Midi>) {}

    /// Connects what is new and lets go of what was unplugged.
    fn scan(&mut self, midi: &Arc<Midi>) {
        let list = match MidiInput::new("Lichtwerk") {
            Ok(l) => l,
            Err(e) => {
                crate::lock(&midi.state).problem = Some(e.to_string());
                return;
            }
        };
        self.open_own(midi);
        let ports = list.ports();
        let found = names(ports.iter().map(|p| list.port_name(p).unwrap_or_default()));
        self.inputs.retain(|n, _| found.iter().flatten().any(|f| f == n));
        for (port, name) in ports.iter().zip(&found) {
            let Some(name) = name.as_ref().filter(|n| !self.inputs.contains_key(*n)) else { continue };
            let Ok(mut i) = MidiInput::new("Lichtwerk") else { continue };
            i.ignore(Ignore::SysexAndActiveSense);
            if let Ok(c) = i.connect(port, "in", Ports::listen(midi, name), ()) {
                self.inputs.insert(name.clone(), c);
            }
        }
        if let Ok(list) = MidiOutput::new("Lichtwerk") {
            let ports = list.ports();
            let found = names(ports.iter().map(|p| list.port_name(p).unwrap_or_default()));
            self.outputs.retain(|n, _| found.iter().flatten().any(|f| f == n));
            for (port, name) in ports.iter().zip(&found) {
                let Some(name) = name.as_ref().filter(|n| !self.outputs.contains_key(*n)) else { continue };
                if let Some(c) = MidiOutput::new("Lichtwerk").ok().and_then(|o| o.connect(port, "out").ok()) {
                    self.outputs.insert(name.clone(), c);
                    // It was dark when it was plugged in.
                    crate::lock(&midi.state).shown.retain(|(i, _), _| i != name);
                }
            }
        }
        let mut s = crate::lock(&midi.state);
        s.problem = None;
        s.inputs = self.inputs.keys().cloned().collect();
        s.outputs = self.outputs.keys().cloned().collect();
        s.inputs.extend(self.own_input.is_some().then(|| OWN_INPUT.to_string()));
    }

    /// To the controller a binding belongs to, or to all.
    fn send(&mut self, input: Option<&str>, bytes: &[u8]) {
        if input.is_none_or(|i| i == OWN_INPUT) {
            if let Some(o) = &mut self.own_output {
                let _ = o.send(bytes);
            }
        }
        for (name, o) in &mut self.outputs {
            if input.is_none_or(|i| i == name) {
                let _ = o.send(bytes);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn port_names() {
        let n = names(["Pad:Pad MIDI 1 20:0", "Mix", "Mix", "Lichtwerk Output", "K 1:2x"].iter().map(|s| s.to_string()));
        assert_eq!(n, [Some("Pad:Pad MIDI 1".into()), Some("Mix".into()), Some("Mix (2)".into()), None, Some("K 1:2x".into())]);
    }

    /// Two lights of any colour and a head with wheels, all with ids in that order.
    fn lights() -> (Show, Vec<Uuid>) {
        use lichtwerk_core::{own::{Own, Part}, *};
        let mut s = Show::default();
        s.add_page("One");
        let mut head = Own { name: "Head".into(), parts: ["dimmer", "pan", "tilt", "fixed", "fixed"].map(Part::new).to_vec(), pan: 360.0, tilt: 180.0, ..Own::default() }.build().unwrap();
        let ranges = |all: &[&str]| all.iter().enumerate().map(|(i, s)| DmxRange { from: i as u8 * 10, to: i as u8 * 10 + 9, state: Some(s.to_string()), physical: None }).collect();
        let m = &mut head.modes[0];
        m.channels.retain(|c| c.offset < 3);
        m.channels.push(Channel { offset: 3, function: Function::ColorWheel(0), beams: vec![], ranges: ranges(&["#ffffff", "#ff0000", "#00ff00", "#0000ff"]), when: None });
        m.channels.push(Channel { offset: 4, function: Function::Gobo(0), beams: vec![], ranges: ranges(&["open", "star", "dots"]), when: None });
        let rgb = patch::generic().into_iter().find(|p| p.modes[0].channels.iter().any(|c| c.function == Function::Color("Red".into())) && !p.per_pixel).unwrap();
        let mut ids = vec![];
        for (profile, count, address) in [(rgb, 2, 1), (head, 1, 100)] {
            ids.extend(s.add_lights(patch::NewLights { profile, mode: 0, name: String::new(), count, pixels: 1, universe: 1, address }).unwrap());
        }
        (s, ids)
    }

    fn cc(cc: u8) -> Control {
        Control::Cc { channel: 1, cc, value: None }
    }

    fn note(note: u8) -> Control {
        Control::Note { channel: 1, note }
    }

    #[test]
    fn faders_for_colours_and_wheels() {
        let (mut s, id) = lights();
        let fader = |p: &str, l: &[Uuid]| Action::Property { property: p.into(), lights: Some(l.to_vec()) };
        for (n, a) in [(1, fader("hue", &id)), (2, fader("saturation", &id[..2])), (3, fader("brightness", &id[..2])), (4, fader("color_wheel", &id)), (5, fader("gobo", &id)), (6, fader("hue", &id)), (7, fader("gobo", &id)), (8, fader("focus", &id))] {
            s.midi.push(Binding { steps: matches!(n, 6 | 7), ..Binding::new(None, cc(n), a) });
        }
        let choose = |property: &str, to| Action::Choose { property: property.into(), to, lights: Some(id.clone()) };
        for (n, a) in [(1, choose("gobo", Choice::Next)), (2, choose("gobo", Choice::Back)), (3, choose("color_wheel", Choice::Number(3))), (4, choose("gobo", Choice::Number(9)))] {
            s.midi.push(Binding::new(None, note(n), a));
        }
        let (live, _) = Live::start(Arc::new(s));
        let m = Midi::new(live.clone());
        let to = |n: u8, v: u8| m.receive("Pad", &[0xb0, n, v]);
        let press = |n: u8| m.receive("Pad", &[0x90, n, 100]);
        // The frame that shows it comes a moment later, on a busy computer much later.
        struct Count(Arc<std::sync::atomic::AtomicUsize>);
        impl lichtwerk_output::Output for Count {
            fn send(&mut self, _: u16, _: &[u8; 512]) -> std::io::Result<()> {
                self.0.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                Ok(())
            }
        }
        let frames = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        live.add_output("count".into(), Box::new(Count(frames.clone())));
        let next_frame = || {
            let (n, start) = (frames.load(std::sync::atomic::Ordering::SeqCst), std::time::Instant::now());
            while frames.load(std::sync::atomic::Ordering::SeqCst) < n + 2 {
                assert!(start.elapsed() < Duration::from_secs(10), "no frames");
                std::thread::sleep(Duration::from_millis(5));
            }
        };
        let now = |i: usize, what: &str| { next_frame(); live.read(|e| view::live_values(e, &e.show().fixtures.iter().find(|f| f.id == id[i]).unwrap().clone())[what].as_str().unwrap_or("").to_string()) };
        // White has no hue, so the first touch makes it strong. A wheel goes to the nearest.
        to(1, 0);
        assert_eq!((now(0, "color"), now(1, "color"), now(2, "color")), ("#ff0000".into(), "#ff0000".into(), "#ff0000".into()));
        to(1, 85);
        let blue = now(0, "color");
        assert!(blue.ends_with("ff"), "{blue}");
        // Pale, and strong again: still the same colour.
        to(2, 0);
        assert_eq!(now(0, "color"), "#ffffff");
        to(2, 127);
        assert_eq!(now(0, "color"), blue);
        to(3, 0);
        assert_eq!(now(1, "color"), "#000000");
        to(3, 127);
        assert_eq!(now(1, "color"), blue);
        // The whole way is shared out among the choices.
        for (v, want) in [(0, "#ffffff"), (40, "#ff0000"), (85, "#00ff00"), (127, "#0000ff")] {
            to(4, v);
            assert_eq!(now(2, "color"), want);
            assert!((m.place("color_wheel", Some(&id)).unwrap().0 - v as f64 / 127.0).abs() < 0.03);
        }
        for (v, want) in [(127, "dots"), (60, "star"), (0, "")] {
            to(5, v);
            assert_eq!(now(2, "gobo"), want);
        }
        // An endless knob gets there in small steps, and back.
        for _ in 0..30 {
            to(7, 1);
        }
        assert_eq!(now(2, "gobo"), "star");
        for _ in 0..30 {
            to(7, 127);
        }
        assert_eq!(now(2, "gobo"), "");
        // Around the circle of colours it never ends.
        to(1, 0);
        for _ in 0..67 {
            to(6, 127);
        }
        assert!((m.place("hue", Some(&id)).unwrap().0 - 0.33).abs() < 1e-6);
        // Buttons take one, or the next one, around the wheel.
        for (n, want) in [(1, "star"), (1, "dots"), (1, ""), (2, "dots"), (4, "dots")] {
            press(n);
            assert_eq!(now(2, "gobo"), want);
        }
        press(3);
        assert_eq!(now(2, "color"), "#00ff00");
        assert_eq!(m.now(&choose("color_wheel", Choice::Number(3)), &[0]), 1.0);
        assert_eq!(m.now(&choose("color_wheel", Choice::Number(2)), &[0]), 0.0);
        // What no light has does no harm.
        to(8, 60);
        assert_eq!(m.now(&fader("focus", &id), &[0]), 0.0);
        live.stop();
    }

    #[test]
    fn own_lights_and_control_sets() {
        let mut s = Show::default();
        s.add_page("One");
        s.add_page("Two");
        let [a, b] = [0, 1].map(|p| s.add_button(p, "x", vec![], None).unwrap());
        let cue = |cue| Action::Cue { cue, how: How::Hold };
        let velocity = |v| Some(Message::Note { channel: 1, note: 5, velocity: v });
        s.bind(Binding { lit: velocity(21), unlit: velocity(7), ..Binding::new(None, note(5), cue(a)) });
        s.bind(Binding { lit: velocity(60), unlit: velocity(61), ..Binding::new(None, note(5), cue(b)) });
        s.bind(Binding::new(None, note(6), Action::Freeze));
        s.bind(Binding::new(None, note(9), Action::ControlSetStep { back: false }));
        s.add_control_set("Encore", None).unwrap();
        s.bind(Binding { set: "Encore".into(), ..Binding::new(None, note(5), Action::Blackout) });
        s.bind(Binding::new(None, note(8), Action::ControlSet { name: "Encore".into() }));
        let (live, _) = Live::start(Arc::new(s));
        let m = Midi::new(live.clone());
        let on = || live.read(|e| e.active_cues());
        let press = |n: u8, v: u8| m.receive("Pad", &[0x90, n, v]);
        let sent = |n: u8| {
            let mut out = vec![];
            m.feedback(|_, b, _| out.push(b.to_vec()));
            out.retain(|b| b[1] == n);
            out
        };
        live.log.set_on(true);
        m.feedback(|to, b, by| m.told(to, b, by));
        let told: Vec<_> = live.log.since(0).unwrap().1.into_iter().filter(|e| e.what.contains('5') || e.by.is_some()).collect();
        assert!(!told.is_empty() && told.iter().all(|e| e.by.is_some()), "the log leads to the assignment");
        live.log.set_on(false);
        crate::lock(&m.state).shown.clear();
        assert_eq!(sent(5), [[0x90, 5, 7]]);
        press(5, 100);
        assert_eq!((on(), sent(5)), (vec![a], vec![vec![0x90, 5, 21]]));
        // Another set while the button is down: what it began still ends.
        press(8, 100);
        assert_eq!(m.control_set(), "Encore");
        assert_eq!(sent(5), [[0x90, 5, 0]]);
        press(5, 0);
        assert!(on().is_empty() && !live.read(|e| e.blackout));
        press(5, 100);
        assert!(live.read(|e| e.blackout) && on().is_empty());
        assert_eq!(sent(5), [[0x90, 5, 127]]);
        // The other one has no job here, and its light went out.
        press(6, 100);
        assert!(!live.read(|e| e.is_frozen()));
        press(9, 100);
        assert_eq!(m.control_set(), "Standard");
        assert_eq!(sent(5), [[0x90, 5, 7]]);
        // Each page has its own colours, and one without the cue none at all.
        live.apply(Command::Page { page: "Two".into(), fade: None }).unwrap();
        assert_eq!(sent(5), [[0x90, 5, 61]]);
        live.edit("x", |s| { let gone = cue(b); s.midi.retain(|b| b.action != gone); Ok(()) }).unwrap();
        assert_eq!(sent(5), [[0x80, 5, 0]]);
        live.edit("x", |s| { s.midi.retain(|b| b.control != note(5)); Ok(()) }).unwrap();
        assert_eq!(sent(5), [[0x80, 5, 0]]);
        assert!(sent(5).is_empty());
        // A show that is opened begins with its own set.
        m.choose_set(Some("Encore"));
        m.new_show();
        assert_eq!(m.control_set(), "Standard");
        live.stop();
    }

    #[test]
    fn a_lighting_desk() {
        let live = Live::start(Arc::new(lights().0)).0;
        let midi = Midi::new(live.clone());
        let send = |c: usize, v: u8| {
            let mut dmx = [0; 512];
            dmx[c - 1] = v;
            midi.dmx(3, &dmx);
        };
        let learn = |action: Action, values: &[u8], c: usize| {
            midi.learn(true);
            values.iter().for_each(|v| send(c, *v));
            std::thread::sleep(Duration::from_secs_f64(LEARN_SECS + 0.05));
            binding(&live.show(), action, midi.learned().unwrap())
        };
        send(1, 0);
        let fader = learn(Action::Master, &[3, 9, 20], 5).unwrap();
        assert_eq!((fader.control, fader.feedback), (Control::Dmx { universe: 3, channel: 5, value: None }, false));
        assert_eq!(describe(&fader.control), "DMX channel 5, universe 3");
        send(5, 0);
        assert!(learn(Action::Master, &[255], 6).is_err(), "a button");
        send(6, 0);
        let button = learn(Action::Blackout, &[255], 7).unwrap();
        send(7, 0);
        live.edit("", |s| {
            s.bind(fader);
            s.bind(button);
            Ok(())
        }).unwrap();
        let on = || live.read(|e| e.blackout);
        send(5, 51);
        assert!((live.read(|e| e.master) - 0.2).abs() < 1e-9);
        // Down once, though it sends all the way up.
        for v in [100, 200, 255] {
            send(7, v);
        }
        assert!(on());
        send(7, 0);
        assert!(on());
        send(7, 255);
        assert!(!on());
        // Another universe is another desk, and where it stands at first moves nothing.
        midi.dmx(4, &[255; 512]);
        let master = live.read(|e| e.master);
        midi.dmx(5, &[200; 24]);
        assert_eq!(live.read(|e| e.master), master);
        live.edit("", |s| {
            s.midi.iter_mut().filter(|b| b.action.is_level()).for_each(|b| b.range = Some([100, 200]));
            Ok(())
        }).unwrap();
        for (v, level) in [(90, 0.0), (150, 0.5), (255, 1.0)] {
            send(5, v);
            assert_eq!(live.read(|e| e.master), level);
        }
        // Only the value that counts.
        live.edit("", |s| {
            s.bind(Binding::new(None, Control::Dmx { universe: 3, channel: 9, value: Some(40) }, Action::Blackout));
            Ok(())
        }).unwrap();
        send(9, 39);
        assert!(!on());
        send(9, 40);
        assert!(on());
        live.stop();
    }
}
