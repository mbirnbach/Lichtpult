//! The running show. UI, OSC and AI all send the same [`Command`]s.

pub mod download;
pub mod library;
pub mod log;
pub mod mcp;
pub mod midi;
pub mod timecode;
// The Mac has this built in.
#[cfg_attr(target_os = "macos", allow(dead_code))]
mod announce;
pub mod os2l;
pub mod osc;
pub mod view;

use library::Library;
use lichtpult_core::{patch::LAST_UNIVERSE, *};
use lichtpult_hue::{Link, Sender};
use lichtpult_core::{feature::FEATURES, several::{between, Along}};
use lichtpult_output::Output;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value as Json};
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::{atomic::{AtomicBool, AtomicU64, Ordering}, Arc, Mutex, MutexGuard},
    thread::JoinHandle,
    time::{Duration, Instant},
};
use uuid::Uuid;

pub type BoxedOutput = Box<dyn Output + Send>;

/// Names are matched without case. Cues and fixtures can be given by id or name.
#[derive(Clone, Debug, Deserialize)]
#[serde(tag = "do", rename_all = "snake_case", deny_unknown_fields)]
pub enum Command {
    Activate { cue: String, fade: Option<f64> },
    Deactivate { cue: String, fade: Option<f64> },
    Toggle { cue: String, fade: Option<f64> },
    CueLevel { cue: String, level: f64 },
    DeactivateAll { fade: Option<f64> },
    /// Next or previous cue of a page's cuelist.
    Go { page: Option<String>, #[serde(default)] back: bool, fade: Option<f64> },
    /// Starts or stops the cuelist on show; switches if `on` is left out.
    /// Without a page, that of the main window.
    RunCuelist { page: Option<String>, on: Option<bool> },
    /// Holds the time until the next cue.
    PauseCuelist { page: Option<String>, on: Option<bool> },
    /// Fades to the next cue of the list by hand, or with `back` to the one
    /// before. The slider goes from one end to the other, then back again for
    /// the cue after. A control that can be elsewhere sets `pick_up`: it must
    /// come to an end first instead of making the lights jump.
    Crossfade { level: f64, #[serde(default)] back: bool, #[serde(default)] pick_up: bool },
    Master { level: f64 },
    Blackout { on: bool },
    Freeze { on: bool },
    /// While blind, the lights go on as they were and only the preview shows
    /// what changes. `keep` decides what becomes of it at the end.
    Blind { on: bool, #[serde(default = "yes")] keep: bool },
    /// `of` is the id of the [`Modifiers`]; `None` goes back to the start value.
    Modify { of: Uuid, modifier: Modifier, value: Option<f64> },
    /// The beat, or with `downbeat` the bar, begins now.
    Sync { downbeat: bool },
    /// Spreads a value over lights: the first gets the first of `values`, the
    /// last the last, those between something in between. `at` places the
    /// values elsewhere than in equal steps, from 0 to 1.
    Spread { fixtures: Vec<String>, what: String, values: Vec<Json>, at: Option<Vec<f64>>, #[serde(default)] along: Along },
    /// Gives lights the values of another one with `beams` LEDs, as far as they can.
    Paste { fixtures: Vec<Uuid>, look: FixtureLook, beams: u16 },
    /// Values as they are inside a show, by hand.
    SetProps { fixtures: Vec<Uuid>, props: Props, #[serde(default)] leds: Vec<usize> },
    ClearProps { fixtures: Vec<Uuid>, props: Vec<Prop> },
    Tempo { bpm: f64 },
    Tap,
    /// Only some `leds`, counted from 1, or the whole light if none are named.
    /// What the LEDs share changes for the whole light.
    SetFixtures { fixtures: Vec<String>, values: BTreeMap<String, Json>, #[serde(default)] leds: Vec<usize> },
    /// Shows another page. Cues of the old page go out and return with it.
    Page { page: String, fade: Option<f64> },
    /// By id. Presets play on top of all cues.
    TogglePreset { preset: Uuid },
    PresetOn { preset: Uuid },
    PresetOff { preset: Uuid },
    /// All fixtures if none are named.
    ClearFixtures { #[serde(default)] fixtures: Vec<String>, #[serde(default)] leds: Vec<usize> },
    /// Something a light needs to hear for a few seconds, such as a reset or
    /// `lamp_on`. Lights that do not know it are passed over.
    Tell { fixtures: Vec<String>, command: String },
}

fn yes() -> bool {
    true
}

/// How many edits can be undone.
const STEPS: usize = 50;

/// The show before an edit (or, in the redo list, after it).
struct Step {
    what: String,
    show: Arc<Show>,
    /// Values set by hand that the edit moved into the show.
    by_hand: Look,
}

#[derive(Default)]
struct Session {
    taps: Vec<f64>,
    undo: Vec<Step>,
    redo: Vec<Step>,
    page: usize,
    /// Pages shown besides, in windows of their own.
    also: Vec<usize>,
    /// One for each cuelist that runs.
    runs: Vec<Run>,
    /// Cues that are on but belong to a page that is not shown.
    waiting: BTreeSet<Uuid>,
    /// The cue of each page that time code went to last.
    timed: BTreeMap<usize, Uuid>,
    /// The end where the crossfade slider rests or came from, 0 or 1.
    end: f64,
}

impl Session {
    /// The pages that give light, the one of the main window first.
    fn pages(&self) -> Vec<usize> {
        std::iter::once(self.page).chain(self.also.iter().copied()).collect()
    }
}

/// What is on, to be brought back another time.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Snapshot {
    pub page: String,
    /// With their faders, in the order they went on.
    pub cues: Vec<(Uuid, f64)>,
    /// On, but on pages not shown.
    pub waiting: Vec<Uuid>,
    pub presets: Vec<Uuid>,
    pub modifiers: Vec<(Uuid, Modifier, f64)>,
    pub by_hand: Look,
    pub master: f64,
    pub bpm: f64,
    pub blackout: bool,
}

impl Snapshot {
    /// Nothing worth bringing back?
    pub fn is_empty(&self) -> bool {
        self.cues.is_empty() && self.waiting.is_empty() && self.presets.is_empty() && self.modifiers.is_empty()
            && self.by_hand.is_empty() && self.master == 1.0 && !self.blackout
    }
}

/// The cue of a cuelist that is on.
#[derive(Clone, Copy)]
struct Run {
    cue: Uuid,
    /// When its hold time began.
    from: f64,
    paused: Option<f64>,
}

/// For showing how a cuelist runs.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CuelistState {
    pub cue: Uuid,
    /// Seconds held so far and in all, if the cue moves on by itself.
    pub hold: Option<(f64, f64)>,
    pub paused: bool,
}

/// Beats in a bar, for finding the first beat together.
pub const BAR: f64 = 4.0;

/// Something that shares a tempo with other programs, as Ableton Link does.
pub trait BeatSource: Send {
    fn enable(&mut self, on: bool);
    /// Other programs taking part.
    fn peers(&self) -> usize;
    /// Tempo, and the beat right now.
    fn beat(&mut self) -> (f64, f64);
    /// Sets the common tempo and beat.
    fn offer(&mut self, bpm: f64, beat: f64);
    /// Is the music playing? `None` if nobody says.
    fn playing(&mut self) -> Option<bool> {
        None
    }
}

#[derive(Default)]
struct Shared {
    source: Option<Box<dyn BeatSource>>,
    on: bool,
    playing: Option<bool>,
}

impl Shared {
    /// Joins or leaves as the show says, and keeps the engine in time. Tells
    /// when the music starts or stops, if the show wants to know.
    fn follow(&mut self, e: &mut Engine, now: f64) -> Option<bool> {
        let source = self.source.as_mut()?;
        let on = e.show().link;
        if on != self.on {
            if on {
                // For the case that nobody else is there yet.
                source.offer(e.bpm, e.beat(now));
            }
            source.enable(on);
            (self.on, self.playing) = (on, None);
        }
        if !on {
            return None;
        }
        let (bpm, beat) = source.beat();
        e.follow(bpm, beat, BAR, now);
        let playing = source.playing();
        let before = std::mem::replace(&mut self.playing, playing);
        // The first answer is how things are, not a change.
        playing.filter(|p| before.is_some_and(|b| b != *p) && e.show().link_start)
    }

    fn offer(&mut self, e: &Engine, now: f64) {
        if let Some(source) = self.source.as_mut().filter(|_| self.on) {
            source.offer(e.bpm, e.beat(now));
        }
    }

    /// Other programs in the same session.
    fn peers(&self) -> usize {
        self.source.as_ref().filter(|_| self.on).map_or(0, |s| s.peers())
    }
}

struct Out {
    name: String,
    output: BoxedOutput,
    problem: Option<String>,
}

pub struct Live {
    engine: Mutex<Engine>,
    session: Mutex<Session>,
    /// What the lights get while the user works blind. Locked after both.
    blind: Mutex<Option<(Engine, Session)>>,
    /// Lights selected in the window.
    selected: Mutex<Vec<Uuid>>,
    /// Selected by a controller, for the window to take over.
    picked: Mutex<Option<Vec<Uuid>>>,
    library: Mutex<Library>,
    /// Locked after the engine.
    shared: Mutex<Shared>,
    started: Instant,
    outputs: Mutex<Vec<Out>>,
    /// Hue Bridges. Locked after the outputs.
    bridges: Mutex<Vec<(Link, Sender)>>,
    /// What DMX outputs got last.
    sent: Mutex<engine::DmxFrame>,
    pub log: log::Log,
    stop: AtomicBool,
    /// How many frames were sent.
    frames: AtomicU64,
    guard: Mutex<Guard>,
    timecode: Mutex<timecode::Timecode>,
}

/// What people may do.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Guard {
    #[default]
    Open,
    /// Everything but changing the show.
    NoEdits,
    /// Only what the Live page offers.
    LiveOnly,
}

const LOCKED: &str = "Lichtpult is locked";

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    // A panic in one client must not take the lights down.
    m.lock().unwrap_or_else(|e| e.into_inner())
}

fn unit(v: f64, what: &str) -> Result<f64, String> {
    if (0.0..=1.0).contains(&v) { Ok(v) } else { Err(format!("{what} must be between 0 and 1")) }
}

impl Live {
    /// Light types for any show. Empty until a folder is opened.
    pub fn library(&self) -> MutexGuard<'_, Library> {
        lock(&self.library)
    }

    pub fn open_library(&self, dir: &std::path::Path) {
        let l = Library::open(dir);
        *lock(&self.library) = l;
    }

    /// Starts sending at 40 frames a second.
    pub fn start(show: Arc<Show>) -> (Arc<Live>, JoinHandle<()>) {
        let live = Arc::new(Live {
            engine: Mutex::new(Engine::new(show)),
            session: Mutex::default(),
            blind: Mutex::default(),
            selected: Mutex::default(),
            picked: Mutex::default(),
            library: Mutex::default(),
            shared: Mutex::default(),
            started: Instant::now(),
            outputs: Mutex::default(),
            bridges: Mutex::default(),
            sent: Mutex::default(),
            log: log::Log::default(),
            stop: AtomicBool::new(false),
            frames: AtomicU64::new(0),
            guard: Mutex::default(),
            timecode: Mutex::default(),
        });
        let l = live.clone();
        let thread = std::thread::spawn(move || {
            let period = Duration::from_millis(25);
            let mut next = Instant::now();
            let mut sent: Vec<u16> = vec![];
            while !l.stop.load(Ordering::Relaxed) {
                // Always locked before the engine.
                let mut outs = lock(&l.outputs);
                let mut music = None;
                let mut frame = {
                    let mut e = lock(&l.engine);
                    let now = l.now();
                    music = music.or(lock(&l.shared).follow(&mut e, now));
                    let at = l.timecode().filter(|_| e.show().timecode).map(|p| p.at);
                    follow_timecode(&mut e, &mut lock(&l.session), at, now);
                    follow_cuelist(&mut e, &mut lock(&l.session), now);
                    let frame = e.tick(now);
                    match &mut *lock(&l.blind) {
                        Some((out, session)) => {
                            out.keep_time(&e);
                            follow_timecode(out, session, at, now);
                            follow_cuelist(out, session, now);
                            out.tick(now)
                        }
                        None => frame,
                    }
                };
                // A universe that is gone from the show would keep its last look.
                let now: Vec<u16> = frame.keys().copied().collect();
                for u in &sent {
                    frame.entry(*u).or_insert([0; 512]);
                }
                sent = now;
                l.emit(&mut outs, frame);
                drop(outs);
                l.frames.fetch_add(1, Ordering::SeqCst);
                if let Some(on) = music {
                    // A page without a cuelist has nothing to start.
                    let _ = l.apply(Command::RunCuelist { page: None, on: Some(on) });
                }
                next = (next + period).max(Instant::now());
                std::thread::sleep(next.saturating_duration_since(Instant::now()));
            }
            *lock(&l.shared) = Shared::default();
            let mut outs = lock(&l.outputs);
            // Channels at 0 would light some lamps again.
            if !l.lamps_off(&mut outs) {
                l.farewell(&mut outs);
            }
            // Those that send on threads of their own get to finish.
            outs.clear();
            drop(outs);
            let bridges = std::mem::take(&mut *lock(&l.bridges));
            bridges.iter().for_each(|b| b.1.stop());
        });
        (live, thread)
    }

    /// All channels at 0, so a rig is not left holding its last look.
    fn dark(&self) -> engine::DmxFrame {
        let e = lock(&self.engine);
        let inside = e.show().fixtures.iter().map(|f| f.universe).filter(|u| smart::inside(*u));
        e.show().universes.iter().map(|u| u.number).chain(inside).map(|u| (u, [0; 512])).collect()
    }

    /// Every light gets its values the way it can take them.
    fn emit(&self, outs: &mut [Out], mut frame: engine::DmxFrame) {
        let smart = frame.split_off(&(LAST_UNIVERSE + 1));
        outs.iter_mut().for_each(|o| o.send(&frame));
        *lock(&self.sent) = frame;
        if !smart.is_empty() {
            for (_, b) in lock(&self.bridges).iter_mut() {
                smart.iter().for_each(|(u, d)| { let _ = b.send(*u, d); });
            }
        }
    }

    /// The DMX that goes out right now, also if nothing is connected.
    pub fn dmx_now(&self) -> engine::DmxFrame {
        lock(&self.sent).clone()
    }

    /// The Hue Bridges and how each is doing.
    pub fn bridges(&self) -> Vec<(Link, lichtpult_hue::State)> {
        lock(&self.bridges).iter().map(|(l, s)| (l.clone(), s.state())).collect()
    }

    pub fn set_bridges(self: &Arc<Live>, links: Vec<Link>) {
        let mut all = lock(&self.bridges);
        let mut old = std::mem::take(&mut *all);
        for link in links {
            let same = old.iter().position(|o| o.0 == link).map(|i| old.remove(i));
            all.push(same.unwrap_or_else(|| {
                let (live, id) = (Arc::downgrade(self), link.id.clone());
                let spots = move || live.upgrade().map_or(vec![], |l| lichtpult_hue::spots(&l.show(), &id));
                (link.clone(), Sender::start(link, spots))
            }));
        }
        drop(all);
        // One that does not answer takes a moment to end.
        std::thread::spawn(move || old.iter().for_each(|o| o.1.stop()));
    }

    /// A Hue light blinks, so that one sees which it is.
    pub fn blink(&self, hue: &smart::Hue) {
        lock(&self.bridges).iter().filter(|b| b.0.id == hue.bridge).for_each(|b| b.1.blink(&hue.light));
    }

    /// Puts a Hue light into another room of its bridge.
    pub fn move_hue(&self, hue: &smart::Hue, room: &str) {
        lock(&self.bridges).iter().filter(|b| b.0.id == hue.bridge).for_each(|b| b.1.move_light(&hue.light, room));
    }

    /// Asks the bridges for new lights.
    pub fn look_for_hue_lights(&self) {
        lock(&self.bridges).iter().for_each(|b| b.1.look());
    }

    /// The end of a show: cues meant for it are lit for half a second, then all
    /// is dark. With such cues lights stay where those put them, so moving
    /// heads do not swing off to the end of their travel.
    fn farewell(&self, outs: &mut [Out]) {
        let show = self.show();
        let last: Vec<Uuid> = show.cues.values().filter(|c| c.shutdown).map(|c| c.id).collect();
        if last.is_empty() || outs.is_empty() && lock(&self.bridges).is_empty() {
            return self.emit(outs, self.dark());
        }
        // Nothing else that is on has a say any more.
        let mut e = Engine::new(show);
        last.iter().for_each(|c| { e.activate(*c, 0.0, Some(0.0)); });
        for i in 0..=20 {
            e.blackout = i == 20;
            let frame = e.tick(i as f64 * 0.025);
            self.emit(outs, frame);
            std::thread::sleep(Duration::from_millis(if i < 20 { 25 } else { 0 }));
        }
    }

    pub fn add_output(&self, name: String, output: BoxedOutput) {
        let mut outs = lock(&self.outputs);
        if outs.is_empty() {
            self.lamps_on();
        }
        outs.push(Out { name, output, problem: None });
    }

    /// The lights can hear us from now on, so those with lamps get them on, if
    /// the show wants that.
    fn lamps_on(&self) {
        let now = self.now();
        let mut e = lock(&self.engine);
        if e.show().lamps.on_at_start {
            let all: Vec<Uuid> = e.show().fixtures.iter().map(|f| f.id).collect();
            e.tell(&all, extra::LAMP_ON, now);
            if let Some((out, _)) = &mut *lock(&self.blind) {
                out.tell(&all, extra::LAMP_ON, now);
            }
        }
    }

    pub fn set_lamps(&self, lamps: extra::Lamps) -> Result<(), String> {
        self.edit("Change when lamps go on and off", |s| {
            s.lamps = lamps;
            Ok(())
        })
    }

    /// The very end: lamps go off, if the show wants that. The lights stay
    /// dark meanwhile. True if there were any.
    fn lamps_off(&self, outs: &mut [Out]) -> bool {
        let show = self.show();
        let lamps: Vec<Uuid> = show.fixtures.iter().filter(|f| !f.disabled && show.commands(f).iter().any(|c| c.0 == extra::LAMP_OFF)).map(|f| f.id).collect();
        if !show.lamps.off_at_end || lamps.is_empty() || outs.is_empty() {
            return false;
        }
        let mut e = Engine::new(show.clone());
        e.blackout = true;
        for f in &show.fixtures {
            e.overrides.insert(f.id, FixtureLook { all: [(Prop::Dimmer, Value::Num(0.0))].into(), ..Default::default() });
        }
        for c in show.cues.values().filter(|c| c.shutdown) {
            e.activate(c.id, 0.0, Some(0.0));
        }
        e.tell(&lamps, extra::LAMP_OFF, 0.0);
        // Those that take it in at once are done when the slowest is.
        let longest = show.fixtures.iter().flat_map(|f| show.commands(f)).filter(|c| c.0 == extra::LAMP_OFF && c.1.is_finite()).map(|c| c.1).fold(1.0, f64::max);
        let start = Instant::now();
        loop {
            let t = start.elapsed().as_secs_f64();
            let frame = e.tick(t);
            self.emit(outs, frame);
            // One more after the time is up lets go of the command.
            if t > longest {
                return true;
            }
            std::thread::sleep(Duration::from_millis(25));
        }
    }

    pub fn remove_output(&self, index: usize) {
        let mut dark = self.dark();
        dark.retain(|u, _| !smart::inside(*u));
        let mut outs = lock(&self.outputs);
        if index < outs.len() {
            let mut out = outs.remove(index);
            // The others go on while this one finishes.
            drop(outs);
            out.send(&dark);
        }
    }

    /// Name and last problem of every output.
    pub fn outputs(&self) -> Vec<(String, Option<String>)> {
        lock(&self.outputs).iter().map(|o| (o.name.clone(), o.problem.clone())).collect()
    }

    /// Opens another show. Outputs and tempo stay.
    pub fn load(&self, show: Arc<Show>) {
        // Held until the new show is in place, so no frame of the old one comes after its end.
        let mut outs = lock(&self.outputs);
        self.farewell(&mut outs);
        let mut e = lock(&self.engine);
        let mut new = Engine::new(show);
        new.set_tempo(e.bpm, self.now(), true);
        *e = new;
        if !outs.is_empty() && e.show().lamps.on_at_start {
            let (all, now): (Vec<Uuid>, f64) = (e.show().fixtures.iter().map(|f| f.id).collect(), self.now());
            e.tell(&all, extra::LAMP_ON, now);
        }
        *lock(&self.session) = Session::default();
        *lock(&self.blind) = None;
    }

    /// Changes the show between two frames. `what` names the step for undo.
    /// Nothing changes if `change` fails.
    pub fn edit<R>(&self, what: &str, change: impl FnOnce(&mut Show) -> Result<R, String>) -> Result<R, String> {
        self.change(what, |show, _| change(show), |_, _, _, _| Ok(()))
    }

    /// `after` runs with the new show in place, before the next frame.
    fn change<R>(
        &self, what: &str,
        change: impl FnOnce(&mut Show, &Engine) -> Result<R, String>,
        after: impl FnOnce(&mut Engine, &Show, &R, f64) -> Result<(), String>,
    ) -> Result<R, String> {
        self.may_edit()?;
        let now = self.now();
        let mut e = lock(&self.engine);
        let mut s = lock(&self.session);
        let old = e.show_arc();
        let mut show = Show::clone(&old);
        let r = change(&mut show, &e)?;
        let show = Arc::new(show);
        let by_hand = e.overrides.clone();
        swap(&mut e, &mut s, show.clone(), now);
        after(&mut e, &show, &r, now)?;
        let by_hand = if e.overrides.is_empty() { by_hand } else { Look::new() };
        s.redo.clear();
        s.undo.push(Step { what: what.into(), show: old, by_hand });
        if s.undo.len() > STEPS {
            s.undo.remove(0);
        }
        Ok(r)
    }

    /// Takes back the last edit, or with `redo` brings it back. Says which.
    pub fn undo(&self, redo: bool) -> Result<String, String> {
        self.may_edit()?;
        let now = self.now();
        let mut e = lock(&self.engine);
        let mut s = lock(&self.session);
        let step = if redo { s.redo.pop() } else { s.undo.pop() }
            .ok_or(if redo { "nothing to redo" } else { "nothing to undo" })?;
        let back = Step { what: step.what.clone(), show: e.show_arc(), by_hand: Look::new() };
        if redo { &mut s.undo } else { &mut s.redo }.push(back);
        swap(&mut e, &mut s, step.show, now);
        // Values that had gone into the show would otherwise be lost.
        if e.overrides.is_empty() {
            e.overrides = step.by_hand;
        }
        Ok(step.what)
    }

    pub fn guard(&self) -> Guard {
        *lock(&self.guard)
    }

    pub fn set_guard(&self, g: Guard) {
        *lock(&self.guard) = g;
    }

    pub(crate) fn may_edit(&self) -> Result<(), String> {
        if self.guard() == Guard::Open { Ok(()) } else { Err(LOCKED.into()) }
    }

    /// Is this command allowed while the app is locked?
    fn may(&self, c: &Command) -> Result<(), String> {
        use Command::*;
        let guard = self.guard();
        if guard == Guard::Open {
            return Ok(());
        }
        let design = matches!(c, Spread { .. } | Paste { .. } | SetProps { .. } | ClearProps { .. } | SetFixtures { .. } | ClearFixtures { .. }
            | TogglePreset { .. } | PresetOn { .. } | PresetOff { .. } | Tell { .. });
        if design && guard == Guard::LiveOnly {
            return Err(LOCKED.into());
        }
        let show = self.show();
        let kept = |id: Uuid| show.cues.get(&id).filter(|c| c.guarded).map(|c| &c.name);
        let cue = match c {
            Activate { cue, .. } | Deactivate { cue, .. } | Toggle { cue, .. } | CueLevel { cue, .. } => kept(find_cue(&show, cue)?),
            _ => None,
        };
        cue.map_or(Ok(()), |name| Err(format!("{LOCKED}, and {name} with it")))
    }

    /// What undo and redo would do.
    pub fn steps(&self) -> (Option<String>, Option<String>) {
        let s = lock(&self.session);
        let last = |v: &[Step]| v.last().map(|s| s.what.clone());
        (last(&s.undo), last(&s.redo))
    }

    pub fn show(&self) -> Arc<Show> {
        lock(&self.engine).show_arc()
    }

    /// Saves the values set by hand as a new preset at the top of the palette.
    /// The preset takes over from them, so the light does not change.
    pub fn save_preset(&self, name: &str) -> Result<Uuid, String> {
        let name = name.trim();
        if name.is_empty() {
            return Err("give the preset a name".into());
        }
        self.change("Save preset", |show, e| {
            let id = Uuid::new_v4();
            show.presets.insert(id, Preset { name: name.into(), body: PresetBody::Look { look: by_hand(e)?, effects: vec![] } });
            show.palette.insert(0, PaletteNode::Preset(id));
            Ok(id)
        }, hand_over)
    }

    /// Writes the values set by hand into an existing preset.
    pub fn update_preset(&self, id: Uuid) -> Result<Uuid, String> {
        self.change("Update preset", |show, e| {
            let preset = show.presets.get_mut(&id).ok_or("no such preset")?;
            let new = by_hand(e)?;
            let PresetBody::Look { look, effects } = &mut preset.body else {
                return Err(format!("{} is a sequence; update the presets in it instead", preset.name));
            };
            // An effect would hide the new value.
            if !effects.is_empty() {
                return Err(format!("{} has effects; save a new preset instead", preset.name));
            }
            merge(look, &new);
            Ok(id)
        }, hand_over)
    }

    /// A new cue on a page, as a button at `at` (or where there is room) or in
    /// the cuelist. Without `presets` it takes over what is on right now beside
    /// the cues: palette presets and values set by hand.
    pub fn new_cue(&self, page: usize, name: &str, presets: Option<Vec<Uuid>>, place: Place) -> Result<Uuid, String> {
        let mut capture = presets.is_none();
        let id = self.change("New cue", |show, e| {
            let presets = presets.unwrap_or_else(|| {
                let mut on = e.active_presets();
                if !e.overrides.is_empty() {
                    let own = Uuid::new_v4();
                    show.presets.insert(own, Preset { name: edit::OWN.into(), body: PresetBody::Look { look: e.overrides.clone(), effects: vec![] } });
                    on.push(own);
                }
                on
            });
            capture &= !presets.is_empty();
            match place {
                Place::Button(at) => show.add_button(page, name, presets, at),
                Place::List(after) => show.add_to_cuelist(page, after, name, presets),
            }
        }, |_, _, _, _| Ok(()))?;
        // The cue takes over what went into it, so the light stays.
        if capture && self.page() == page {
            let mut e = lock(&self.engine);
            let now = self.now();
            e.activate(id, now, Some(0.0));
            e.active_presets().into_iter().for_each(|p| e.deactivate_preset(p, now, 0.0));
            let by_hand = std::mem::take(&mut e.overrides);
            if let Some(step) = lock(&self.session).undo.last_mut() {
                step.by_hand = by_hand;
            }
        }
        Ok(id)
    }

    /// Writes the values set by hand into a cue. They become its own values,
    /// on top of its presets.
    pub fn update_cue(&self, id: Uuid) -> Result<(), String> {
        self.change("Update cue", |show, e| {
            let new = by_hand(e)?;
            let cue = show.cues.get_mut(&id).ok_or("no such cue")?;
            let own = cue.presets.iter().copied()
                .find(|p| show.presets.get(p).is_some_and(|x| x.name.starts_with(edit::OWN)));
            let body = own.and_then(|p| show.presets.get_mut(&p)).map(|p| &mut p.body);
            match body {
                Some(PresetBody::Look { look, effects }) if effects.is_empty() => merge(look, &new),
                _ => {
                    let own = Uuid::new_v4();
                    show.presets.insert(own, Preset { name: edit::OWN.into(), body: PresetBody::Look { look: new, effects: vec![] } });
                    cue.presets.push(own);
                }
            }
            Ok(())
        }, |e, _, _, _| {
            // Only a cue that is on can hold the light.
            if e.active_cues().contains(&id) {
                e.overrides.clear();
            }
            Ok(())
        })
    }

    /// What the lights show now, without cues that are only on while held.
    pub fn snapshot(&self) -> Snapshot {
        let e = lock(&self.engine);
        let s = lock(&self.session);
        let blind = lock(&self.blind);
        let (e, s) = blind.as_ref().map_or((&*e, &*s), |(e, s)| (e, s));
        let show = e.show();
        let mut modifiers: Vec<_> = e.moved().collect();
        modifiers.sort_by_key(|m| (m.0, m.1));
        Snapshot {
            page: show.pages.get(s.page).map(|p| p.name.clone()).unwrap_or_default(),
            cues: e.active_cues().into_iter().filter(|c| show.cues.get(c).is_some_and(|c| !c.flash))
                .map(|c| (c, e.cue_level(c).unwrap_or(1.0))).collect(),
            waiting: s.waiting.iter().copied().collect(),
            presets: e.active_presets(),
            modifiers, by_hand: e.overrides.clone(), master: e.master, bpm: e.bpm, blackout: e.blackout,
        }
    }

    /// Brings back a snapshot in place of what is on. What is gone from the
    /// show since is left out.
    pub fn restore(&self, of: &Snapshot) {
        let now = self.now();
        let mut e = lock(&self.engine);
        let mut s = lock(&self.session);
        let show = e.show_arc();
        e.active_cues().into_iter().for_each(|c| e.release(c, now, 0.0));
        e.active_presets().into_iter().for_each(|p| e.deactivate_preset(p, now, 0.0));
        s.waiting = of.waiting.iter().copied().filter(|c| show.cues.contains_key(c)).collect();
        let page = show.pages.iter().position(|p| p.name == of.page).unwrap_or(s.page);
        show_page(&mut e, &mut s, &show, page, 0.0, now);
        for (c, level) in of.cues.iter().filter(|c| show.cues.contains_key(&c.0)) {
            if elsewhere(&show, *c, &s.pages()).is_some() {
                s.waiting.insert(*c);
            } else {
                e.activate(*c, now, Some(0.0));
                e.set_level(*c, *level);
            }
        }
        for p in &of.presets {
            e.activate_preset(*p, now, 0.0);
        }
        for (id, m, v) in &of.modifiers {
            if show.all_modifiers().any(|x| x.id == *id) {
                e.set_modifier(*id, *m, Some(*v));
            }
        }
        e.overrides = of.by_hand.iter().filter(|(id, _)| show.fixtures.iter().any(|f| f.id == **id)).map(|(id, l)| (*id, l.clone())).collect();
        e.master = of.master.clamp(0.0, 1.0);
        e.blackout = of.blackout;
        if !show.link {
            e.set_tempo(of.bpm, now, false);
        }
    }

    /// Switches on the cues that are meant to be on from the start.
    pub fn startup(&self) {
        for c in self.show().cues.values().filter(|c| c.startup) {
            let _ = self.perform(Command::Activate { cue: c.id.to_string(), fade: None });
        }
    }

    /// Where the crossfade slider stands, 0..1.
    pub fn crossfader(&self) -> f64 {
        let e = lock(&self.engine);
        let end = lock(&self.session).end;
        (end - e.crossfading().unwrap_or(0.0)).abs()
    }

    /// Looks at the engine between two frames. Keep it short.
    pub fn read<R>(&self, f: impl FnOnce(&Engine) -> R) -> R {
        f(&lock(&self.engine))
    }

    /// Waits at least this long, and until everything done before has reached
    /// the lights, however slow the computer is.
    pub fn settle(&self, least: Duration) {
        let start = Instant::now();
        // The one being made now may not know yet.
        let enough = self.frames.load(Ordering::SeqCst) + 2;
        std::thread::sleep(least);
        while self.frames.load(Ordering::SeqCst) < enough && !self.stop.load(Ordering::SeqCst) && start.elapsed() < Duration::from_secs(10) {
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    pub fn is_blind(&self) -> bool {
        lock(&self.blind).is_some()
    }

    /// What a light does now, to give to others: what was set by hand, or else
    /// everything. With it, how many LEDs it has.
    pub fn copy_light(&self, id: Uuid) -> Option<(FixtureLook, u16)> {
        let e = lock(&self.engine);
        let show = e.show();
        let beams = show.beam_count(show.fixtures.iter().find(|f| f.id == id)?);
        let look = e.overrides.get(&id).cloned().or_else(|| {
            let now = e.resolved().get(&id)?;
            let first = now.first()?.clone();
            Some(if now.iter().all(|b| *b == first) {
                FixtureLook { all: first, beams: BTreeMap::new() }
            } else {
                FixtureLook { all: Props::new(), beams: now.iter().enumerate().map(|(i, b)| (i as u16, b.clone())).collect() }
            })
        })?;
        Some((look, beams))
    }

    /// The effects that a light shows right now. Values set by hand hide them.
    pub fn copy_effects(&self, id: Uuid) -> lichtpult_core::reuse::Copied {
        let e = lock(&self.engine);
        let show = e.show();
        let mut on = e.active_presets();
        on.extend(e.active_cues().iter().filter_map(|c| show.cues.get(c)).flat_map(|c| c.presets.iter().copied()));
        let mut out = show.effects_of(id, &on);
        if let Some(by_hand) = e.overrides.get(&id) {
            out.effects.retain(|e| !e.props().iter().any(|p| by_hand.all.contains_key(p)));
        }
        out
    }

    /// Gives some values of these lights back to the cues.
    pub fn release(&self, lights: &[Uuid], props: &[Prop]) {
        let mut e = lock(&self.engine);
        for id in lights {
            let Some(l) = e.overrides.get_mut(id) else { continue };
            l.all.retain(|p, _| !props.contains(p));
            l.beams.values_mut().for_each(|b| b.retain(|p, _| !props.contains(p)));
            l.beams.retain(|_, b| !b.is_empty());
            if l.is_empty() {
                e.overrides.remove(id);
            }
        }
    }

    /// Tells other programs which lights "selected" means.
    pub fn select(&self, lights: Vec<Uuid>) {
        *lock(&self.selected) = lights;
    }

    /// Selects lights from outside the window.
    pub fn pick(&self, lights: Vec<Uuid>) {
        self.select(lights.clone());
        *lock(&self.picked) = Some(lights);
    }

    pub fn picked(&self) -> Option<Vec<Uuid>> {
        lock(&self.picked).take()
    }

    pub fn selected(&self) -> Vec<Uuid> {
        lock(&self.selected).clone()
    }

    pub fn page(&self) -> usize {
        lock(&self.session).page
    }

    /// All pages on show, that of the main window first. Only their cues give light.
    pub fn pages(&self) -> Vec<usize> {
        lock(&self.session).pages()
    }

    /// Shows pages besides that of the main window. Every one brings its cues.
    pub fn show_also(&self, pages: Vec<usize>, fade: Option<f64>) {
        let mut e = lock(&self.engine);
        let mut s = lock(&self.session);
        let show = e.show_arc();
        let new = pages.iter().find(|p| !s.pages().contains(p)).and_then(|p| show.pages.get(*p));
        s.also = pages;
        settle(&mut e, &mut s, &show, fade.or(new.map(|p| p.fade)).unwrap_or(0.0), self.now());
    }

    pub fn stop(&self) {
        self.stop.store(true, Ordering::Relaxed);
    }

    pub fn stopped(&self) -> bool {
        self.stop.load(Ordering::Relaxed)
    }

    /// Tempo from outside, with a beat at `when`. Ableton Link comes first.
    pub fn beat_at(&self, bpm: f64, when: f64) {
        let mut e = lock(&self.engine);
        if !lock(&self.shared).on {
            e.set_tempo(bpm, when, true);
        }
    }

    /// Like `beat_at`, now, with the number of the beat; every fourth begins
    /// a bar. Ableton Link and MIDI clock come first.
    pub fn bar_at(&self, bpm: f64, beat: Option<f64>) {
        let mut e = lock(&self.engine);
        if lock(&self.shared).on || e.show().midi_clock {
            return;
        }
        let now = self.now();
        match beat {
            Some(b) => e.follow(bpm, b, BAR, now),
            None => e.set_tempo(bpm, now, true),
        }
    }

    /// Where the beat comes from when a show follows Ableton Link.
    pub fn share_beat(&self, source: Box<dyn BeatSource>) {
        *lock(&self.shared) = Shared { source: Some(source), ..Shared::default() };
    }

    /// How many other programs take part, if the show follows Ableton Link.
    pub fn link_peers(&self) -> Option<usize> {
        let s = lock(&self.shared);
        s.on.then(|| s.peers())
    }

    /// Follows Ableton Link instead of MIDI clock, or neither.
    pub fn set_link(&self, on: bool) -> Result<(), String> {
        if on && lock(&self.shared).source.is_none() {
            return Err("Ableton Link is not part of this version of Lichtpult".into());
        }
        self.edit("Change Ableton Link", |s| {
            s.link = on;
            s.midi_clock &= !on;
            Ok(())
        })
    }

    /// The cuelist of the page in the main window, if it runs.
    /// Cues that are on, and those that will be once their page is shown.
    pub fn cues_on(&self) -> BTreeSet<Uuid> {
        let active = lock(&self.engine).active_cues();
        active.into_iter().chain(lock(&self.session).waiting.iter().copied()).collect()
    }

    pub fn cuelist(&self) -> Option<CuelistState> {
        self.cuelist_of(self.page())
    }

    pub fn cuelist_of(&self, page: usize) -> Option<CuelistState> {
        let e = lock(&self.engine);
        let list = &e.show().pages.get(page)?.cuelist;
        let r = lock(&self.session).runs.iter().find(|r| list.contains(&r.cue)).copied()?;
        let hold = e.show().cues.get(&r.cue)?.hold;
        let now = r.paused.unwrap_or_else(|| self.now());
        Some(CuelistState { cue: r.cue, hold: hold.map(|h| ((now - r.from).clamp(0.0, h), h)), paused: r.paused.is_some() })
    }

    /// Where a song or film is that another program plays, if it does.
    pub fn timecode(&self) -> Option<timecode::Position> {
        lock(&self.timecode).now(self.now())
    }

    pub fn now(&self) -> f64 {
        self.started.elapsed().as_secs_f64()
    }

    pub fn state_json(&self) -> Json {
        let (outputs, bridges) = (self.outputs(), self.bridges());
        let e = lock(&self.engine);
        let show = e.show();
        let pages = lock(&self.session).pages();
        let mut manual: Vec<_> = show.fixtures.iter().filter(|f| e.overrides.contains_key(&f.id)).map(|f| &f.name).collect();
        manual.sort();
        json!({
            "show": show.name,
            "page": show.pages.get(pages[0]).map(|p| &p.name),
            "other_pages_on_show": pages[1..].iter().filter_map(|p| show.pages.get(*p)).map(|p| &p.name).collect::<Vec<_>>(),
            "cues_on": e.active_cues().iter().filter_map(|c| show.cues.get(c)).map(|c| json!({ "id": c.id, "name": c.name })).collect::<Vec<_>>(),
            "presets_on": e.active_presets().iter().filter_map(|p| show.presets.get(p)).map(|p| &p.name).collect::<Vec<_>>(),
            "fixtures_set_by_hand": manual,
            "master": e.master,
            "blackout": e.blackout,
            "frozen": e.is_frozen(),
            "blind": lock(&self.blind).is_some(),
            "selected_in_window": show.fixtures.iter().filter(|f| lock(&self.selected).contains(&f.id)).map(|f| &f.name).collect::<Vec<_>>(),
            "modifiers": view::modifiers(&e, &pages),
            "bpm": (e.bpm * 100.0).round() / 100.0,
            "virtualdj": show.os2l,
            "midi_sent": show.midi_out,
            "time_code": { "on": show.timecode, "now": self.timecode().map(|p| lichtpult_core::timecode::written(p.at)) },
            "ableton_link": { "on": show.link, "starts_cuelist": show.link_start, "other_programs": lock(&self.shared).peers() },
            "hue_bridges": bridges.iter().map(|(l, s)| json!({ "name": l.name, "problem": s.problem, "fast": s.fast })).collect::<Vec<_>>(),
            "outputs": outputs.iter().map(|(name, problem)| json!({ "name": name, "problem": problem })).collect::<Vec<_>>(),
        })
    }

    pub fn cues_json(&self) -> Json {
        view::cues(lock(&self.engine).show())
    }

    pub fn fixtures_json(&self) -> Json {
        let mut e = lock(&self.engine);
        // Include what was changed since the last frame.
        e.tick(self.now());
        view::fixtures(&e)
    }

    /// What a cue would look like after `seconds`, on its own and without sending it.
    pub fn preview(&self, cue: &str, seconds: f64) -> Result<Json, String> {
        let (show, bpm) = {
            let e = lock(&self.engine);
            (e.show_arc(), e.bpm)
        };
        let id = find_cue(&show, cue)?;
        let mut e = Engine::new(show);
        e.bpm = bpm;
        e.activate(id, 0.0, Some(0.0));
        e.tick(seconds.clamp(0.0, 3600.0));
        Ok(view::fixtures(&e))
    }

    pub fn apply(&self, c: Command) -> Result<String, String> {
        self.may(&c)?;
        self.perform(c)
    }

    fn perform(&self, c: Command) -> Result<String, String> {
        let now = self.now();
        let mut e = lock(&self.engine);
        let mut s = lock(&self.session);
        let show = e.show_arc();
        let name = |id: Uuid| show.cues.get(&id).map_or(String::new(), |c| c.name.clone());
        let secs = |f: Option<f64>| match f {
            Some(f) if !(0.0..=3600.0).contains(&f) => Err("fade must be between 0 and 3600 seconds".to_string()),
            f => Ok(f),
        };
        Ok(match c {
            Command::Activate { cue, fade } => {
                let (id, fade) = (find_cue(&show, &cue)?, secs(fade)?);
                if let Some(page) = elsewhere(&show, id, &s.pages()) {
                    s.waiting.insert(id);
                    return Ok(format!("{} will come on when page \"{page}\" is shown", name(id)));
                }
                e.activate(id, now, fade);
                format!("{} on", name(id))
            }
            Command::Deactivate { cue, fade } => {
                let (id, fade) = (find_cue(&show, &cue)?, secs(fade)?);
                s.waiting.remove(&id);
                e.deactivate(id, now, fade);
                if e.active_cues().contains(&id) {
                    return Err(format!("{} can only be replaced by another cue of its group", name(id)));
                }
                format!("{} off", name(id))
            }
            Command::Toggle { cue, fade } => {
                let (id, fade) = (find_cue(&show, &cue)?, secs(fade)?);
                if let Some(page) = elsewhere(&show, id, &s.pages()) {
                    if s.waiting.remove(&id) {
                        return Ok(format!("{} off", name(id)));
                    }
                    s.waiting.insert(id);
                    return Ok(format!("{} will come on when page \"{page}\" is shown", name(id)));
                }
                if e.active_cues().contains(&id) {
                    e.deactivate(id, now, fade);
                } else {
                    e.activate(id, now, fade);
                }
                format!("{} {}", name(id), if e.active_cues().contains(&id) { "on" } else { "off" })
            }
            Command::CueLevel { cue, level } => {
                let id = find_cue(&show, &cue)?;
                let level = unit(level, "level")?;
                // A fader switches its cue on as soon as it leaves zero.
                if elsewhere(&show, id, &s.pages()).is_none() && is_fader(&show, id) {
                    if level == 0.0 {
                        e.release(id, now, 0.0);
                    } else {
                        e.activate(id, now, Some(0.0));
                    }
                }
                e.set_level(id, level);
                format!("{} at {:.0} %", name(id), level * 100.0)
            }
            Command::DeactivateAll { fade } => {
                let fade = secs(fade)?;
                s.waiting.clear();
                e.active_cues().into_iter().for_each(|id| e.deactivate(id, now, fade));
                e.active_presets().into_iter().for_each(|id| e.deactivate_preset(id, now, fade.unwrap_or(0.0)));
                "all cues off".into()
            }
            Command::Go { page, back, fade } => {
                let fade = secs(fade)?;
                let list = match &page {
                    Some(p) => show.pages.iter().find(|x| x.name.eq_ignore_ascii_case(p))
                        .ok_or_else(|| format!("no page named \"{p}\""))?,
                    None => show.pages.get(s.page).filter(|p| !p.cuelist.is_empty())
                        .ok_or("the page on show has no cuelist")?,
                };
                if !s.pages().iter().any(|i| show.pages.get(*i).is_some_and(|p| p.cuelist == list.cuelist)) {
                    return Err(format!("show page \"{}\" first", list.name));
                }
                if back && !e.active_cues().iter().any(|c| list.cuelist.contains(c)) {
                    return Err("the cuelist has not started".into());
                }
                match step_cuelist(&mut e, &mut s, list, back, fade, now) {
                    Some(id) => format!("{} on", name(id)),
                    None => "the cuelist has ended".into(),
                }
            }
            Command::RunCuelist { page, on } => {
                let page = shown_list(&show, &s, page.as_deref())?;
                let active: Vec<Uuid> = e.active_cues().into_iter().filter(|c| page.cuelist.contains(c)).collect();
                match (on.unwrap_or(active.is_empty()), active.is_empty()) {
                    (true, true) => step_cuelist(&mut e, &mut s, page, false, None, now).map(|c| format!("{} on", name(c))).ok_or("every cue in the list is skipped")?,
                    (true, false) => "cuelist runs already".into(),
                    (false, _) => {
                        active.into_iter().for_each(|c| e.deactivate(c, now, None));
                        "cuelist stopped".into()
                    }
                }
            }
            Command::PauseCuelist { page, on } => {
                let at = match page.as_deref() {
                    Some(n) => show.pages.iter().position(|p| p.name.eq_ignore_ascii_case(n.trim())).ok_or_else(|| format!("no page named \"{n}\""))?,
                    None => s.page,
                };
                let list = &show.pages.get(at).filter(|p| !p.cuelist.is_empty()).ok_or("this page has no cuelist")?.cuelist;
                // Behind other pages it does not move on, but can be told to wait once it is back.
                let cue = e.active_cues().into_iter().chain(s.waiting.iter().copied()).find(|c| list.contains(c)).ok_or("the cuelist is not running")?;
                if !s.runs.iter().any(|r| r.cue == cue) {
                    s.runs.push(Run { cue, from: e.fade_end(cue).unwrap_or(now), paused: None });
                }
                let r = s.runs.iter_mut().find(|r| r.cue == cue).ok_or("the cuelist is not running")?;
                match (on.unwrap_or(r.paused.is_none()), r.paused) {
                    (true, None) => r.paused = Some(now),
                    (false, Some(since)) => {
                        r.from += now - since;
                        r.paused = None;
                    }
                    _ => {}
                }
                if r.paused.is_some() { "cuelist paused" } else { "cuelist runs" }.into()
            }
            Command::Crossfade { level, back, pick_up } => {
                let level = unit(level, "crossfade")?;
                // Not every fader reaches its ends exactly.
                let level = if level < 0.002 { 0.0 } else if level > 0.998 { 1.0 } else { level };
                if e.crossfading().is_none() {
                    let far = (level - s.end).abs();
                    if pick_up && far > 0.2 {
                        if (0.1..=0.9).contains(&level) {
                            return Ok("move the crossfade slider to one end first".into());
                        }
                        s.end = level.round();
                        return Ok("crossfade ready".into());
                    }
                    if far == 0.0 {
                        return Ok("crossfade ready".into());
                    }
                    let page = show.pages.get(s.page).filter(|p| !p.cuelist.is_empty()).ok_or("the page on show has no cuelist")?;
                    let (from, to) = neighbours(&e, page, back);
                    let from = from.ok_or("start the cuelist first")?;
                    let to = to.filter(|to| *to != from).ok_or(if back { "there is no cue before this one" } else { "there is no cue after this one" })?;
                    if !e.crossfade(from, to, now) {
                        return Err("these cues cannot fade into each other".into());
                    }
                }
                let x = (level - s.end).abs();
                e.crossfade_to(x, now);
                if x == 1.0 {
                    s.end = level;
                }
                format!("crossfade at {:.0} %", x * 100.0)
            }
            Command::Master { level } => {
                e.master = unit(level, "master")?;
                format!("master at {:.0} %", level * 100.0)
            }
            Command::Blackout { on } => {
                e.blackout = on;
                // Darkness must not wait.
                if let Some((out, _)) = &mut *lock(&self.blind) {
                    out.blackout = on;
                }
                if on { "blackout" } else { "blackout released" }.into()
            }
            Command::Freeze { on } => {
                if on != e.is_frozen() {
                    e.set_frozen(on, now);
                    if let Some((out, _)) = &mut *lock(&self.blind) {
                        out.set_frozen(on, now);
                    }
                }
                if on { "output frozen" } else { "output running" }.into()
            }
            Command::Blind { on, keep } => {
                let mut blind = lock(&self.blind);
                match (on, blind.is_some()) {
                    (true, false) => {
                        let session = Session { page: s.page, also: s.also.clone(), runs: s.runs.clone(), waiting: s.waiting.clone(), end: s.end, ..Session::default() };
                        *blind = Some((e.clone(), session));
                    }
                    (false, true) => if let Some((mut out, session)) = blind.take().filter(|_| !keep) {
                        // Changes to the show itself stay; undo is for them.
                        (s.runs, s.waiting, s.end) = (session.runs, session.waiting, session.end);
                        let page = show.pages.get(session.page).map_or(s.page, |_| session.page);
                        out.set_show(show.clone());
                        out.keep_time(&e);
                        *e = out;
                        show_page(&mut e, &mut s, &show, page, 0.0, now);
                    }
                    _ => {}
                }
                match (on, keep) {
                    (true, _) => "blind: the lights stay as they are",
                    (false, true) => "the lights show your changes",
                    (false, false) => "back to what the lights show",
                }.into()
            }
            Command::Modify { of, modifier, value } => {
                if value.is_some_and(|v| !v.is_finite()) {
                    return Err("that is not a number".into());
                }
                let to = show.all_modifiers().find(|m| m.id == of).ok_or("what this changes is gone")?;
                e.set_modifier(of, modifier, value);
                format!("{} {}", modifier.label(), modifier.show(e.modifier(to, modifier)))
            }
            Command::Sync { .. } if lock(&self.shared).peers() > 0 => return Err("The beat comes from Ableton Link.".into()),
            Command::Sync { downbeat } => {
                let bpm = e.bpm;
                if downbeat {
                    // The nearest bar begins now.
                    let beat = e.beat(now);
                    e.follow(bpm, beat - beat.rem_euclid(BAR), BAR, now);
                } else {
                    e.set_tempo(bpm, now, true);
                }
                lock(&self.shared).offer(&e, now);
                "beat set".into()
            }
            Command::Spread { fixtures, what, values, at, along } => {
                let mut ids = find_fixtures(&show, &fixtures)?;
                // Lights that cannot do it are passed over and take no place.
                ids.retain(|id| show.fixtures.iter().any(|f| f.id == *id && view::controls(&show, f).get(&what).is_some()));
                let n = values.len();
                if n < 2 {
                    return Err("give at least two values to spread between".into());
                }
                let at = at.unwrap_or_else(|| (0..n).map(|i| i as f64 / (n - 1) as f64).collect());
                if at.len() != n || at.iter().any(|a| !(0.0..=1.0).contains(a)) {
                    return Err("\"at\" needs a place from 0 to 1 for each value".into());
                }
                let values: Vec<Value> = values.iter().map(|v| match (v.as_f64(), v.as_str().and_then(view::rgb)) {
                    (Some(n), _) if what != "color" => Ok(Value::Num(n)),
                    (_, Some(c)) if what == "color" => Ok(Value::Rgb(c)),
                    _ => Err(if what == "color" { "colours must look like #ff8800" } else { "only numbers and colours can be spread" }),
                }).collect::<Result<_, _>>()?;
                let stops: Vec<_> = at.into_iter().zip(values).collect();
                let mut set = vec![];
                for (id, beam, t) in show.along(&ids, along) {
                    let Some(fx) = show.fixtures.iter().find(|f| f.id == id) else { continue };
                    let can = view::controls(&show, fx);
                    let (Some(can), Some(v)) = (can.get(&what), between(&stops, t)) else { continue };
                    let v = match v {
                        Value::Num(n) => json!(view::within(can, n)),
                        Value::Rgb(c) => json!(view::hex(c)),
                        Value::State(s) => json!(s),
                    };
                    set.push((id, beam, view::parse_values_on(&show, fx, &[(what.clone(), v)].into(), &view::now(&e, fx))?));
                }
                if set.is_empty() {
                    return Err(format!("none of these lights has \"{what}\""));
                }
                let n = set.len();
                for (id, beam, props) in set {
                    let look = e.overrides.entry(id).or_default();
                    match beam {
                        Some(b) => {
                            props.keys().for_each(|p| drop(look.all.remove(p)));
                            look.beams.entry(b).or_default().extend(props);
                        }
                        None => for_all(look, props),
                    }
                }
                format!("spread over {n}")
            }
            Command::Paste { fixtures, look, beams } => {
                let mut n = 0;
                for f in show.fixtures.iter().filter(|f| fixtures.contains(&f.id)) {
                    let fit = show.fit(&look, beams, f);
                    if fit.all.is_empty() && fit.beams.is_empty() {
                        continue;
                    }
                    n += 1;
                    let new: Look = [(f.id, fit)].into();
                    merge(&mut e.overrides, &new);
                }
                if n == 0 {
                    return Err("these lights can do none of it".into());
                }
                format!("{n} fixture(s) set")
            }
            Command::SetProps { fixtures, props, leds } => {
                if props.values().any(|v| v.num().is_some_and(|n| !n.is_finite())) {
                    return Err("that is not a number".into());
                }
                let mut set = vec![];
                for f in show.fixtures.iter().filter(|f| fixtures.contains(&f.id)) {
                    set.push((f, beams_of(&show, f, &leds)?));
                }
                let n = set.len();
                for (f, beams) in set {
                    set_part(&show, f, e.overrides.entry(f.id).or_default(), beams, props.clone());
                }
                format!("{n} fixture(s) set")
            }
            Command::ClearProps { fixtures, props } => {
                for id in fixtures {
                    if let Some(f) = e.overrides.get_mut(&id) {
                        f.all.retain(|p, _| !props.contains(p));
                        f.beams.values_mut().for_each(|b| b.retain(|p, _| !props.contains(p)));
                        if f.all.is_empty() && f.beams.values().all(|b| b.is_empty()) {
                            e.overrides.remove(&id);
                        }
                    }
                }
                "manual values cleared".into()
            }
            // The music sets the tempo then. A slip here must not change it for the band.
            Command::Tempo { .. } | Command::Tap if lock(&self.shared).peers() > 0 => {
                return Err("The tempo comes from Ableton Link. Change it in your music program.".into());
            }
            Command::Tempo { bpm } => {
                if !(20.0..=400.0).contains(&bpm) {
                    return Err("tempo must be between 20 and 400 bpm".into());
                }
                e.set_tempo(bpm, now, false);
                lock(&self.shared).offer(&e, now);
                format!("{bpm} bpm")
            }
            Command::Tap => {
                if s.taps.last().is_some_and(|t| now - t > 2.0) {
                    s.taps.clear();
                }
                s.taps.push(now);
                let from = s.taps.len().saturating_sub(8);
                s.taps.drain(..from);
                let bpm = match s.taps[..] {
                    [first, .., last] if last > first => (s.taps.len() - 1) as f64 * 60.0 / (last - first),
                    _ => e.bpm,
                };
                e.set_tempo(bpm.min(400.0), now, true);
                lock(&self.shared).offer(&e, now);
                format!("{:.1} bpm", e.bpm)
            }
            Command::Page { page, fade } => {
                let fade = secs(fade)?;
                let i = show.pages.iter().position(|p| p.name.eq_ignore_ascii_case(page.trim()))
                    .ok_or_else(|| format!("no page named \"{page}\""))?;
                if i != s.page {
                    let fade = fade.unwrap_or(show.pages[i].fade);
                    show_page(&mut e, &mut s, &show, i, fade, now);
                }
                format!("page \"{}\"", show.pages[i].name)
            }
            Command::TogglePreset { preset } => {
                if e.active_presets().contains(&preset) {
                    e.deactivate_preset(preset, now, 0.0);
                    "preset off".into()
                } else {
                    preset_on(&mut e, &show, preset, now)?
                }
            }
            Command::PresetOn { preset } => preset_on(&mut e, &show, preset, now)?,
            Command::PresetOff { preset } => {
                e.deactivate_preset(preset, now, 0.0);
                "preset off".into()
            }
            Command::SetFixtures { fixtures, values, leds } => {
                let ids = find_fixtures(&show, &fixtures)?;
                if ids.is_empty() {
                    return Err("name at least one fixture".into());
                }
                // Check everything before changing anything.
                let mut set = vec![];
                for id in &ids {
                    let fx = show.fixtures.iter().find(|f| f.id == *id).ok_or("fixture is gone")?;
                    set.push((fx, beams_of(&show, fx, &leds)?, view::parse_values_on(&show, fx, &values, &view::now(&e, fx))?));
                }
                let mut shared = BTreeSet::new();
                for (fx, beams, props) in set {
                    let whole = set_part(&show, fx, e.overrides.entry(fx.id).or_default(), beams, props);
                    shared.extend(whole.iter().filter_map(lichtpult_core::feature::Feature::of).filter_map(|x| FEATURES.iter().find(|f| f.0 == x)).map(|f| f.1));
                }
                let whole = if shared.is_empty() { String::new() } else {
                    format!("; the LEDs share {}, so that changed for the whole light", shared.into_iter().collect::<Vec<_>>().join(" and "))
                };
                format!("{} fixture(s) set{whole}", ids.len())
            }
            Command::ClearFixtures { fixtures, leds } => {
                let ids = find_fixtures(&show, &fixtures)?;
                if !leds.is_empty() {
                    for f in show.fixtures.iter().filter(|f| ids.contains(&f.id)) {
                        let beams = beams_of(&show, f, &leds)?.unwrap_or_default();
                        if let Some(l) = e.overrides.get_mut(&f.id) {
                            l.beams.retain(|b, _| !beams.contains(b));
                        }
                    }
                    e.overrides.retain(|_, l| !l.is_empty());
                } else if fixtures.is_empty() {
                    e.overrides.clear();
                } else {
                    ids.iter().for_each(|id| drop(e.overrides.remove(id)));
                }
                "manual values cleared".into()
            }
            Command::Tell { fixtures, command } => {
                let ids = find_fixtures(&show, &fixtures)?;
                if ids.is_empty() {
                    return Err("name at least one fixture".into());
                }
                let mut blind = lock(&self.blind);
                if blind.as_ref().map_or(&*e, |b| &b.0).is_frozen() {
                    return Err("the lights are frozen, so they would not hear it".into());
                }
                let known: BTreeSet<String> = show.fixtures.iter().filter(|f| ids.contains(&f.id)).flat_map(|f| show.commands(f)).map(|c| c.0).collect();
                let command = extra::find_command(known.iter().map(|s| s.as_str()), &command).ok_or_else(|| {
                    let words: Vec<&str> = known.iter().map(|c| extra::command_name(c)).collect();
                    if words.is_empty() { "these lights take no commands".to_string() } else { format!("these lights only know: {}", words.join(", ")) }
                })?.to_string();
                let (n, secs) = e.tell(&ids, &command, now);
                // While trying out unseen, the lights still have to hear it.
                if let Some((out, _)) = &mut *blind {
                    out.tell(&ids, &command, now);
                }
                if n == 0 {
                    return Err("these lights are out of use".into());
                }
                let time = if secs.is_finite() { format!(", takes {secs:.0} s") } else { String::new() };
                format!("{} sent to {n} light{}{time}", extra::command_name(&command), if n == 1 { "" } else { "s" })
            }
        })
    }
}

/// Where a new cue goes.
#[derive(Clone, Copy, Debug)]
pub enum Place {
    /// Top left corner on the page.
    Button(Option<[f64; 2]>),
    /// Below this cue, or at the end.
    List(Option<Uuid>),
}

/// The page with the cuelist that is meant, if it is on show.
fn shown_list<'a>(show: &'a Show, s: &Session, name: Option<&str>) -> Result<&'a Page, String> {
    let page = match name {
        Some(n) => {
            let i = show.pages.iter().position(|p| p.name.eq_ignore_ascii_case(n.trim())).ok_or_else(|| format!("no page named \"{n}\""))?;
            if !s.pages().contains(&i) {
                return Err(format!("show page \"{}\" first", show.pages[i].name));
            }
            i
        }
        None => s.page,
    };
    show.pages.get(page).filter(|p| !p.cuelist.is_empty()).ok_or_else(|| "the page on show has no cuelist".into())
}

/// Moves on when a cue's hold time is over, or its sequences have ended.
/// Every page on show can have a list that runs.
fn follow_cuelist(e: &mut Engine, s: &mut Session, now: f64) {
    let show = e.show_arc();
    let active = e.active_cues();
    let lists: BTreeMap<usize, Uuid> = s.pages().into_iter()
        .filter_map(|i| Some((i, show.pages.get(i)?.cuelist.iter().copied().find(|c| active.contains(c))?)))
        .collect();
    // One that is paused stays so while another page is shown.
    s.runs.retain(|r| lists.values().any(|c| *c == r.cue) || (r.paused.is_some() && (active.contains(&r.cue) || s.waiting.contains(&r.cue))));
    for (i, cue) in lists {
        let known = s.runs.iter().position(|r| r.cue == cue);
        // The slider for fading by hand belongs to the main window.
        let by_hand = i == s.page && e.crossfading().is_some();
        let run = match known {
            Some(n) if !by_hand => s.runs[n],
            _ => {
                // The hold time begins once the cue is fully in, or when the hand is done.
                let run = Run { cue, from: if by_hand { now } else { e.fade_end(cue).unwrap_or(now) }, paused: None };
                s.runs.retain(|r| r.cue != cue);
                s.runs.push(run);
                run
            }
        };
        if by_hand || run.paused.is_some() {
            continue;
        }
        let held = show.cues[&cue].hold.map(|h| run.from + h);
        let ended = e.sequences_end(cue);
        if held.into_iter().chain(ended).any(|t| now >= t) {
            step_cuelist(e, s, &show.pages[i], false, None, now);
        }
    }
}

/// Goes to the cue that belongs to a time in a song or film, also after a jump.
/// In between, cues can be switched as always.
fn follow_timecode(e: &mut Engine, s: &mut Session, at: Option<f64>, now: f64) {
    let Some(at) = at else { return s.timed.clear() };
    let show = e.show_arc();
    for i in s.pages() {
        let Some(page) = show.pages.get(i) else { continue };
        let timed = |c: &Uuid| show.cues.get(c).filter(|c| !c.skip).and_then(|c| c.at);
        let due = page.cuelist.iter().filter_map(|c| Some((*c, timed(c).filter(|t| *t <= at)?))).max_by(|a, b| a.1.total_cmp(&b.1));
        let last = s.timed.get(&i).copied();
        // Time code trembles a little. That is no way back.
        if last.and_then(|c| timed(&c)).is_some_and(|t| t > at && t - at < 0.5) {
            continue;
        }
        let Some((cue, _)) = due else {
            s.timed.remove(&i);
            continue;
        };
        let (current, _) = neighbours(e, page, false);
        let paused = s.runs.iter().any(|r| r.paused.is_some() && Some(r.cue) == current);
        if last == Some(cue) || paused || i == s.page && e.crossfading().is_some() {
            continue;
        }
        s.timed.insert(i, cue);
        if current != Some(cue) {
            go_over(e, current, cue, None, now);
        }
    }
}

/// From one cue of a list to another. The fade time is that of the one left.
fn go_over(e: &mut Engine, from: Option<Uuid>, to: Uuid, fade: Option<f64>, now: f64) {
    let show = e.show_arc();
    match from.and_then(|c| show.cues.get(&c)) {
        Some(c) => e.activate_with(to, now, fade.or(Some(c.fade_out * e.fade_scale(c.id))), c.fading_out()),
        None => e.activate(to, now, fade),
    };
}

/// Goes to the next or previous cue. Behind the last one the list ends.
/// Returns the new cue.
fn step_cuelist(e: &mut Engine, s: &mut Session, page: &Page, back: bool, fade: Option<f64>, now: f64) -> Option<Uuid> {
    let show = e.show_arc();
    let (current, next) = neighbours(e, page, back);
    // A cue's fade time is for leaving it.
    let left = current.and_then(|c| show.cues.get(&c));
    let fade = fade.or_else(|| left.map(|c| c.fade_out * e.fade_scale(c.id)));
    match (current, next) {
        (Some(c), Some(n)) if c == n => {
            // The only cue of a loop starts its time again.
            e.release(c, now, 0.0);
            e.tick(now);
            e.activate(c, now, Some(0.0));
            s.runs.retain(|r| r.cue != c);
            Some(n)
        }
        (_, Some(n)) => {
            go_over(e, current, n, fade, now);
            Some(n)
        }
        (Some(c), None) if !back => {
            e.release(c, now, fade.unwrap_or(0.0));
            None
        }
        _ => current,
    }
}

/// The cue of a list that is on, and the one that comes next.
fn neighbours(e: &Engine, page: &Page, back: bool) -> (Option<Uuid>, Option<Uuid>) {
    let show = e.show();
    let active = e.active_cues();
    let at = page.cuelist.iter().position(|c| active.contains(c));
    let n = page.cuelist.len();
    let use_it = |i: &usize| show.cues.get(&page.cuelist[*i]).is_some_and(|c| !c.skip);
    let next = match (at, back) {
        (None, false) => (0..n).find(use_it),
        (None, true) => (0..n).rev().find(use_it),
        (Some(i), false) => (i + 1..n).find(use_it).or_else(|| if page.loops { (0..=i).find(use_it) } else { None }),
        (Some(i), true) => (0..i).rev().find(use_it).or_else(|| if page.loops { (i..n).rev().find(use_it) } else { None }),
    };
    (at.map(|i| page.cuelist[i]), next.map(|i| page.cuelist[i]))
}

fn by_hand(e: &Engine) -> Result<Look, String> {
    if e.overrides.is_empty() { Err("set some lights by hand first".into()) } else { Ok(e.overrides.clone()) }
}

fn merge(look: &mut Look, new: &Look) {
    for (fixture, new) in new {
        let old = look.entry(*fixture).or_default();
        for (p, v) in &new.all {
            old.beams.values_mut().for_each(|b| drop(b.remove(p)));
            old.all.insert(p.clone(), v.clone());
        }
        for (b, new) in &new.beams {
            // The other LEDs keep what they had together.
            old.beams.entry(*b).or_default().extend(new.clone());
        }
    }
}

/// Sets the whole light, whatever its LEDs had one by one.
fn for_all(look: &mut FixtureLook, props: Props) {
    look.beams.values_mut().for_each(|b| b.retain(|p, _| !props.contains_key(p)));
    look.beams.retain(|_, b| !b.is_empty());
    look.all.extend(props);
}

/// The beams of LEDs counted from 1; `None` is the whole light.
fn beams_of(show: &Show, f: &Fixture, leds: &[usize]) -> Result<Option<Vec<u16>>, String> {
    if leds.is_empty() {
        return Ok(None);
    }
    let have = show.leds(f);
    if have.len() < 2 {
        return Err(format!("{} has no LEDs that can be set one by one", f.name));
    }
    let mut out = vec![];
    for n in leds {
        out.extend(n.checked_sub(1).and_then(|i| have.get(i)).ok_or_else(|| format!("{} has LEDs 1 to {}", f.name, have.len()))?);
    }
    Ok(Some(out))
}

/// Returns what went to the whole light although only LEDs were meant.
fn set_part(show: &Show, f: &Fixture, look: &mut FixtureLook, beams: Option<Vec<u16>>, props: Props) -> Vec<Prop> {
    match beams {
        Some(b) => show.set_leds(f, look, &b, props),
        None => {
            for_all(look, props);
            vec![]
        }
    }
}

/// A preset takes over from the values set by hand.
fn hand_over(e: &mut Engine, show: &Show, preset: &Uuid, now: f64) -> Result<(), String> {
    e.overrides.clear();
    preset_on(e, show, *preset, now).map(drop)
}

/// Puts another version of the show in place and keeps the same page on show.
fn swap(e: &mut Engine, s: &mut Session, show: Arc<Show>, now: f64) {
    let old = e.show_arc();
    e.set_show(show.clone());
    let same = old.pages.get(s.page).and_then(|p| show.pages.iter().position(|n| n.name == p.name));
    let last = show.pages.len().saturating_sub(1);
    let page = same.unwrap_or(s.page).min(last);
    s.also = s.also.iter().map(|i| old.pages.get(*i).and_then(|p| show.pages.iter().position(|n| n.name == p.name)).unwrap_or(*i).min(last)).collect();
    s.waiting.retain(|c| show.cues.contains_key(c));
    show_page(e, s, &show, page, 0.0, now);
}

fn show_page(e: &mut Engine, s: &mut Session, show: &Show, page: usize, fade: f64, now: f64) {
    s.page = page;
    settle(e, s, show, fade, now);
}

/// Cues of pages not shown go out and wait; those of the others return.
fn settle(e: &mut Engine, s: &mut Session, show: &Show, fade: f64, now: f64) {
    let pages = s.pages();
    for id in e.active_cues() {
        if elsewhere(show, id, &pages).is_some() {
            e.release(id, now, fade);
            s.waiting.insert(id);
        }
    }
    let back: Vec<Uuid> = s.waiting.iter().copied().filter(|id| elsewhere(show, *id, &pages).is_none()).collect();
    for id in back {
        s.waiting.remove(&id);
        e.activate(id, now, Some(fade));
    }
}

impl Out {
    fn send(&mut self, frame: &engine::DmxFrame) {
        self.problem = frame.iter().try_for_each(|(u, d)| self.output.send(*u, d)).err().map(|e| e.to_string());
    }
}

/// The page a cue is on, if that is not one of those shown.
fn elsewhere<'a>(show: &'a Show, cue: Uuid, pages: &[usize]) -> Option<&'a str> {
    let i = show.pages.iter().position(|p| p.cues.contains(&cue) || p.cuelist.contains(&cue))?;
    (!pages.contains(&i)).then(|| show.pages[i].name.as_str())
}

fn is_fader(show: &Show, cue: Uuid) -> bool {
    show.pages.iter().flat_map(|p| &p.buttons).any(|b| b.cue == cue && b.fader)
}

fn preset_on(e: &mut Engine, show: &Show, id: Uuid, now: f64) -> Result<String, String> {
    let name = &show.presets.get(&id).ok_or("no such preset")?.name;
    // In an exclusive group only one can be on.
    fn rivals(nodes: &[PaletteNode], id: Uuid) -> Option<Vec<Uuid>> {
        nodes.iter().find_map(|n| match n {
            PaletteNode::Group { exclusive, children, .. } => {
                let own: Vec<Uuid> = children.iter().filter_map(|c| match c { PaletteNode::Preset(p) => Some(*p), _ => None }).collect();
                if *exclusive && own.contains(&id) { Some(own) } else { rivals(children, id) }
            }
            PaletteNode::Preset(_) => None,
        })
    }
    for r in rivals(&show.palette, id).unwrap_or_default().into_iter().filter(|r| *r != id) {
        e.deactivate_preset(r, now, 0.0);
    }
    e.activate_preset(id, now, 0.0);
    Ok(format!("{name} on"))
}

pub fn find_cue(show: &Show, key: &str) -> Result<Uuid, String> {
    if let Some(c) = Uuid::parse_str(key).ok().and_then(|id| show.cues.get(&id)) {
        return Ok(c.id);
    }
    let hits: Vec<_> = show.cues.values().filter(|c| c.name.eq_ignore_ascii_case(key.trim())).collect();
    match hits[..] {
        [c] => Ok(c.id),
        [] => Err(format!("no cue named \"{key}\"")),
        _ => {
            let ids: Vec<_> = hits.iter().map(|c| format!("{} ({})", c.id, view::cue_place(show, c.id))).collect();
            Err(format!("{} cues are named \"{key}\"; use an id: {}", hits.len(), ids.join(", ")))
        }
    }
}

/// By name or id. The name of a group stands for all its lights.
pub fn find_fixtures(show: &Show, keys: &[String]) -> Result<Vec<Uuid>, String> {
    let mut out = vec![];
    for k in keys {
        let one = show.fixtures.iter().find(|f| f.name.eq_ignore_ascii_case(k.trim()) || f.id.to_string() == *k).map(|f| vec![f.id]);
        let group = || show.groups.iter().find(|g| g.name.eq_ignore_ascii_case(k.trim())).map(|g| g.lights.clone());
        for id in one.or_else(group).ok_or_else(|| format!("no fixture or group named \"{k}\""))? {
            if !out.contains(&id) {
                out.push(id);
            }
        }
    }
    Ok(out)
}

/// Presets of the palette, by id or name.
pub fn find_preset(show: &Show, key: &str) -> Result<Uuid, String> {
    if let Some(id) = Uuid::parse_str(key).ok().filter(|id| show.presets.contains_key(id)) {
        return Ok(id);
    }
    let all = view::palette(show);
    let hits: Vec<_> = all.iter().filter(|(_, p)| show.presets[p].name.eq_ignore_ascii_case(key.trim())).collect();
    match hits[..] {
        [(_, id)] => Ok(*id),
        [] => Err(format!("no preset named \"{key}\"")),
        _ => {
            let ids: Vec<_> = hits.iter().map(|(folder, id)| format!("{id} ({folder})")).collect();
            Err(format!("{} presets are named \"{key}\"; use an id: {}", hits.len(), ids.join(", ")))
        }
    }
}
