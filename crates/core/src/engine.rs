//! Playback. Resolves every property independently through a stack of layers:
//! defaults, then active cues from low to high priority (newest wins a tie),
//! then manual overrides.

use crate::{feature::Curves, model::*, modify::{Modifier, Modifiers, Together}, motion::{spline, Path, PathKind}, pattern::{curve_color, gradient, scramble, Clock, Pattern}, render::render_fixture};
use std::{borrow::Cow, collections::{BTreeMap, HashMap}, sync::Arc};
use uuid::Uuid;

pub type DmxFrame = BTreeMap<u16, [u8; 512]>;

#[derive(Clone, Debug)]
struct Fade {
    from: Frozen,
    to: f64,
    start: f64,
    secs: f64,
    curves: Arc<Curves>,
    /// How far a slider has taken it, 0..1. Time does nothing then.
    by_hand: Option<f64>,
}

/// How far a fade was when it was cut short. With several curves that
/// differs between lights and values.
#[derive(Clone, Debug)]
struct Frozen {
    level: f64,
    of: Option<(Arc<Fade>, f64)>,
}

impl From<f64> for Frozen {
    fn from(level: f64) -> Frozen {
        Frozen { level, of: None }
    }
}

impl Frozen {
    fn at(&self, light: Uuid, p: &Prop) -> f64 {
        self.of.as_ref().map_or(self.level, |(f, when)| f.level_of(*when, light, p))
    }

    fn depth(&self) -> usize {
        self.of.as_ref().map_or(0, |(f, _)| 1 + f.from.depth())
    }
}

impl Fade {
    fn level(&self, now: f64) -> f64 {
        let x = self.gone(now).unwrap_or_else(|x| self.curves.overall(x));
        self.from.level + (self.to - self.from.level) * x
    }

    /// The same for one value of one light.
    fn level_of(&self, now: f64, light: Uuid, p: &Prop) -> f64 {
        let x = self.gone(now).unwrap_or_else(|x| self.curves.at(light, p, x));
        let from = self.from.at(light, p);
        from + (self.to - from) * x
    }

    /// How much of it is over, 0..1. `Err` if that still goes along a curve.
    fn gone(&self, now: f64) -> Result<f64, f64> {
        match self.by_hand {
            Some(x) => Ok(x),
            None if self.secs <= 0.0 || now >= self.start + self.secs => Ok(1.0),
            None => Err(((now - self.start) / self.secs).clamp(0.0, 1.0)),
        }
    }

    fn freeze(&self, now: f64) -> Frozen {
        // Someone hammering a button must not pile them up.
        let same = (self.curves.parts.is_empty() && self.from.of.is_none()) || self.done(now) || self.from.depth() > 4;
        Frozen { level: self.level(now), of: (!same).then(|| (Arc::new(self.clone()), now)) }
    }

    fn done(&self, now: f64) -> bool {
        self.by_hand.is_none() && now >= self.start + self.secs
    }
}

#[derive(Clone, Debug)]
struct Layer {
    /// A cue, or a preset if `preset` is set.
    cue: Uuid,
    preset: bool,
    priority: [i32; 3],
    order: u64,
    started: f64,
    fade: Fade,
    level: f64,
    /// Being crossfaded out by the layer with this `order`. Properties the
    /// newcomer also defines are held at the given level underneath it, so
    /// the crossfade does not dip through the defaults.
    replaced_by: Option<(u64, Frozen)>,
    /// How many seconds its sequences and effects are ahead of the clock.
    ahead: Ahead,
}

#[derive(Clone, Copy, Debug, Default)]
struct Ahead {
    sequences: f64,
    effects: f64,
    /// When it was last brought up to date.
    at: f64,
}

/// The clock a cue runs by.
#[derive(Clone, Copy)]
struct Run<'a> {
    started: f64,
    now: f64,
    ahead: Ahead,
    with: &'a Together,
}

impl Layer {
    fn leaving(&self) -> bool {
        self.fade.to == 0.0
    }
}

#[derive(Clone)]
pub struct Engine {
    show: Arc<Show>,
    layers: Vec<Layer>,
    next_order: u64,
    pub overrides: Look,
    pub master: f64,
    pub bpm: f64,
    pub blackout: bool,
    /// (time, beat) from which the beat grid is counted.
    grid: (f64, f64),
    frozen: Option<DmxFrame>,
    /// What every beam was doing in the last frame.
    resolved: BTreeMap<Uuid, Vec<Props>>,
    /// Last pan/tilt per beam. Heads stay put when a cue ends instead of
    /// swinging back, which would be visible and wears the fixture.
    held: HashMap<(Uuid, u16), Props>,
    /// Modifiers moved away from where they start, by [`Modifiers::id`].
    modified: HashMap<(Uuid, Modifier), f64>,
    /// Cues a slider is fading between: from, to.
    crossing: Option<(Uuid, Uuid)>,
    /// Commands being sent, and until when.
    told: BTreeMap<Uuid, (Value, f64)>,
}

impl Engine {
    pub fn new(show: Arc<Show>) -> Self {
        Engine {
            show,
            layers: vec![],
            next_order: 0,
            overrides: Look::new(),
            master: 1.0,
            bpm: 120.0,
            blackout: false,
            grid: (0.0, 0.0),
            frozen: None,
            resolved: BTreeMap::new(),
            held: HashMap::new(),
            modified: HashMap::new(),
            crossing: None,
            told: BTreeMap::new(),
        }
    }

    pub fn show(&self) -> &Show {
        &self.show
    }

    /// Swaps in an edited version of the show. What is on stays on.
    pub fn set_show(&mut self, show: Arc<Show>) {
        self.layers.retain(|l| if l.preset { show.presets.contains_key(&l.cue) } else { show.cues.contains_key(&l.cue) });
        for l in self.layers.iter_mut().filter(|l| !l.preset && !l.leaving()) {
            l.priority = show.cues[&l.cue].priority;
        }
        self.overrides.retain(|id, _| show.fixtures.iter().any(|f| f.id == *id));
        self.show = show;
    }

    pub fn show_arc(&self) -> Arc<Show> {
        self.show.clone()
    }

    /// Beats since the grid began. Whole numbers are on the beat.
    pub fn beat(&self, now: f64) -> f64 {
        self.grid.1 + (now - self.grid.0) * self.bpm / 60.0
    }

    /// Changes the tempo without a jump. With `on_beat`, a beat falls on `now`.
    pub fn set_tempo(&mut self, bpm: f64, now: f64, on_beat: bool) {
        let beat = self.beat(now);
        self.grid = (now, if on_beat { beat.round() } else { beat });
        self.bpm = bpm.clamp(1.0, 999.0);
    }

    /// Takes tempo and beat from outside. Only the place within the bar is
    /// taken over, so that a running effect moves by half a bar at most.
    pub fn follow(&mut self, bpm: f64, beat: f64, bar: f64, now: f64) {
        let bars = ((self.beat(now) - beat) / bar).round();
        self.grid = (now, beat + bars * bar);
        self.bpm = bpm.clamp(1.0, 999.0);
    }

    /// Takes tempo and beat from another engine.
    pub fn keep_time(&mut self, of: &Engine) {
        (self.bpm, self.grid) = (of.bpm, of.grid);
    }

    /// Tells lights a command for as long as they need. Lights that do not know it are left alone; the others are
    /// counted. Says how long it takes too.
    pub fn tell(&mut self, lights: &[Uuid], command: &str, now: f64) -> (usize, f64) {
        let show = self.show.clone();
        let (mut n, mut longest) = (0, 0.0f64);
        for f in show.fixtures.iter().filter(|f| !f.disabled && lights.contains(&f.id)) {
            let Some((c, secs)) = show.commands(f).into_iter().find(|c| c.0 == command) else { continue };
            self.told.insert(f.id, (Value::State(c), now + secs));
            (n, longest) = (n + 1, longest.max(secs));
        }
        (n, longest)
    }

    /// The command a light is hearing right now.
    pub fn telling(&self, light: Uuid) -> Option<&str> {
        match self.told.get(&light) {
            Some((Value::State(s), _)) => Some(s),
            _ => None,
        }
    }

    pub fn is_frozen(&self) -> bool {
        self.frozen.is_some()
    }

    /// Logical values per beam as of the last frame.
    pub fn resolved(&self) -> &BTreeMap<Uuid, Vec<Props>> {
        &self.resolved
    }

    pub fn active_cues(&self) -> Vec<Uuid> {
        self.active(false)
    }

    /// Presets switched on by themselves, not through a cue.
    pub fn active_presets(&self) -> Vec<Uuid> {
        self.active(true)
    }

    fn active(&self, preset: bool) -> Vec<Uuid> {
        self.layers.iter().filter(|l| !l.leaving() && l.preset == preset).map(|l| l.cue).collect()
    }

    /// Lays a preset or sequence over all cues; the latest one is on top.
    pub fn activate_preset(&mut self, id: Uuid, now: f64, fade: f64) -> bool {
        if !self.show.presets.contains_key(&id) {
            return false;
        }
        let mut from = Frozen::from(0.0);
        if let Some(i) = self.layers.iter().position(|l| l.preset && l.cue == id) {
            if !self.layers[i].leaving() {
                return true;
            }
            from = self.layers.remove(i).fade.freeze(now);
        }
        self.layers.push(Layer {
            cue: id,
            preset: true,
            priority: [i32::MAX; 3],
            order: self.next_order,
            started: now,
            fade: Fade { from, to: 1.0, start: now, secs: fade.max(0.0), curves: Arc::default(), by_hand: None },
            level: 1.0,
            replaced_by: None,
            ahead: Ahead { at: now, ..Ahead::default() },
        });
        self.next_order += 1;
        true
    }

    pub fn deactivate_preset(&mut self, id: Uuid, now: f64, fade: f64) {
        self.fade_out(id, true, now, fade);
    }

    /// When the fade-in of a cue that is on ends.
    pub fn fade_end(&self, id: Uuid) -> Option<f64> {
        self.layers.iter().find(|l| !l.preset && l.cue == id && !l.leaving()).map(|l| l.fade.start + l.fade.secs)
    }

    /// When the last sequence of a cue that is on has run its course. `None`
    /// if it has none, or one that repeats forever.
    pub fn sequences_end(&self, id: Uuid) -> Option<f64> {
        let l = self.layers.iter().find(|l| !l.preset && l.cue == id && !l.leaving())?;
        let with = self.together(id);
        let ends: Option<Vec<f64>> = self.show.cues.get(&id)?.presets.iter()
            .filter_map(|p| match &self.show.presets.get(p)?.body {
                PresetBody::Sequence(s) if !s.steps.is_empty() => Some(s),
                _ => None,
            })
            .map(|s| {
                let once: f64 = (0..s.steps.len()).map(|i| self.step_secs(s, i, &with).0).sum();
                // On the way back the outer steps are not repeated.
                let back: f64 = if s.autoreverse && !s.random && s.steps.len() > 1 {
                    (1..s.steps.len() - 1).map(|i| self.step_secs(s, i, &with).0).sum()
                } else {
                    0.0
                };
                let ahead = if s.beat_multiplier.is_some() { 0.0 } else { l.ahead.sequences };
                (s.repeat > 0).then_some((once + back) * s.repeat as f64 - ahead)
            })
            .collect();
        ends?.into_iter().reduce(f64::max).map(|secs| l.started + secs)
    }

    /// Seconds a step takes, and how many of them fade into the next.
    fn step_secs(&self, s: &Sequence, i: usize, with: &Together) -> (f64, f64) {
        let st = &s.steps[i];
        let fade = st.fade.unwrap_or(s.fade).max(0.0);
        match s.beat_multiplier {
            Some(m) => ((st.beats * with.beats(m) * 60.0 / self.bpm.max(1.0)).max(0.001), fade),
            None => {
                let hold = st.hold.unwrap_or(s.hold).max(0.0);
                ((hold + fade) * s.time_scale, fade * s.time_scale)
            }
        }
    }

    /// Like `deactivate`, but also ends cues that normally stay on. For
    /// leaving a page.
    pub fn release(&mut self, id: Uuid, now: f64, fade: f64) {
        self.fade_out(id, false, now, fade);
    }

    fn fade_out(&mut self, id: Uuid, preset: bool, now: f64, secs: f64) {
        let curves = Arc::new(self.show.cues.get(&id).filter(|_| !preset).map(Cue::fading_out).unwrap_or_default());
        for l in self.layers.iter_mut().filter(|l| l.preset == preset && l.cue == id && !l.leaving()) {
            l.fade = Fade { from: l.fade.freeze(now), to: 0.0, start: now, secs: secs.max(0.0), curves: curves.clone(), by_hand: None };
        }
    }

    /// Activates a cue. `fade` overrides the cue's own fade-in time.
    /// Returns false if there is no such cue.
    pub fn activate(&mut self, id: Uuid, now: f64, fade: Option<f64>) -> bool {
        let curves = self.show.cues.get(&id).map(Cue::fading_in).unwrap_or_default();
        self.activate_with(id, now, fade, curves)
    }

    /// `activate` along other curves than the cue's own.
    pub fn activate_with(&mut self, id: Uuid, now: f64, fade: Option<f64>, curves: Curves) -> bool {
        let show = self.show.clone();
        let Some(cue) = show.cues.get(&id) else { return false };
        let secs = fade.unwrap_or_else(|| cue.fade_in * self.fade_scale(id)).max(0.0);
        let order = self.next_order;
        self.next_order += 1;
        let curves = Arc::new(curves);

        // Re-triggering a cue that is fading out picks up from its current level.
        let mut from = Frozen::from(0.0);
        if let Some(i) = self.layers.iter().position(|l| !l.preset && l.cue == id) {
            if !self.layers[i].leaving() {
                return true;
            }
            from = self.layers.remove(i).fade.freeze(now);
        }
        for l in &mut self.layers {
            let same_group = cue.group.is_some()
                && show.cues.get(&l.cue).is_some_and(|c| c.group == cue.group);
            if same_group {
                let from = l.fade.freeze(now);
                let held = l.replaced_by.take().map_or_else(|| from.clone(), |(_, held)| held);
                l.replaced_by = Some((order, held));
                l.fade = Fade { from, to: 0.0, start: now, secs, curves: curves.clone(), by_hand: None };
                // Never let the outgoing cue sit on top of its successor.
                l.priority = l.priority.min(cue.priority);
            }
        }
        self.layers.push(Layer {
            cue: id,
            preset: false,
            priority: cue.priority,
            order,
            started: now,
            fade: Fade { from, to: 1.0, start: now, secs, curves, by_hand: None },
            level: cue.level,
            replaced_by: None,
            ahead: Ahead { at: now, ..Ahead::default() },
        });
        true
    }

    fn cue_layer(&mut self, id: Uuid) -> Option<&mut Layer> {
        self.layers.iter_mut().find(|l| !l.preset && l.cue == id)
    }

    /// How far the crossfade by hand is, 0..1. `None` if there is none, or
    /// something else has taken over one of its cues.
    pub fn crossfading(&self) -> Option<f64> {
        let (_, to) = self.crossing?;
        self.layers.iter().find(|l| !l.preset && l.cue == to && !l.leaving())?.fade.by_hand
    }

    /// Begins to replace a cue by another of its group. From here on only
    /// `crossfade_to` moves the fade.
    pub fn crossfade(&mut self, from: Uuid, to: Uuid, now: f64) -> bool {
        self.settle(now);
        if from == to || !self.active_cues().contains(&from) || !self.activate_with(to, now, Some(0.0), Curves::default()) {
            return false;
        }
        let Some(order) = self.cue_layer(to).map(|l| l.order) else { return false };
        for l in self.layers.iter_mut().filter(|l| l.order == order || l.replaced_by.as_ref().is_some_and(|r| r.0 == order)) {
            l.fade.by_hand = Some(0.0);
        }
        self.crossing = Some((from, to));
        true
    }

    /// Moves the crossfade. At 1 it is over; at 0 the old cue is back as if
    /// nothing had happened.
    pub fn crossfade_to(&mut self, x: f64, now: f64) {
        let Some((from, to)) = self.crossing.filter(|_| self.crossfading().is_some()) else { return };
        if x <= 0.0 {
            self.layers.retain(|l| l.preset || l.cue != to);
            let priority = self.show.cues.get(&from).map(|c| c.priority);
            if let Some(l) = self.cue_layer(from) {
                // It may have been on its way in.
                let secs = if l.fade.from.level < 1.0 { 0.5 } else { 0.0 };
                l.fade = Fade { from: l.fade.from.clone(), to: 1.0, start: now, secs, curves: Arc::default(), by_hand: None };
                l.replaced_by = None;
                l.priority = priority.unwrap_or(l.priority);
            }
        }
        let over = !(x > 0.0 && x < 1.0);
        for l in self.layers.iter_mut().filter(|l| l.fade.by_hand.is_some()) {
            if over {
                l.fade = Fade { from: l.fade.to.into(), to: l.fade.to, start: now, secs: 0.0, curves: Arc::default(), by_hand: None };
            } else {
                l.fade.by_hand = Some(x);
            }
        }
        if over {
            self.crossing = None;
        }
    }

    /// Another action took over a cue in the middle of a crossfade by hand.
    /// What the slider still held goes along with it.
    fn settle(&mut self, now: f64) {
        let Some((_, to)) = self.crossing.filter(|_| self.crossfading().is_none()) else { return };
        let secs = self.cue_layer(to).map_or(0.0, |l| (l.fade.start + l.fade.secs - now).max(0.0));
        for l in self.layers.iter_mut().filter(|l| l.fade.by_hand.is_some()) {
            l.fade = Fade { from: l.fade.freeze(now), to: l.fade.to, start: now, secs, curves: Arc::default(), by_hand: None };
        }
        self.crossing = None;
    }

    /// Fades a cue out. Cues that must stay on until replaced are left alone.
    pub fn deactivate(&mut self, id: Uuid, now: f64, fade: Option<f64>) {
        if self.show.cues.get(&id).is_some_and(|c| c.sticky) {
            return;
        }
        let Some(secs) = self.show.cues.get(&id).map(|c| fade.unwrap_or_else(|| c.fade_out * self.fade_scale(id)).max(0.0)) else {
            return;
        };
        self.fade_out(id, false, now, secs);
    }

    /// All modifiers of a cue as they are now.
    fn together(&self, cue: Uuid) -> Together {
        let mut out = Together::default();
        for of in self.show.modifiers_of(cue) {
            for (m, ..) in crate::modify::MODIFIERS {
                out.add(m, self.modifier(of, m), &of.speeds);
            }
        }
        out
    }

    /// How a cue's own fade times are stretched.
    pub fn fade_scale(&self, cue: Uuid) -> f64 {
        self.together(cue).get(Modifier::FadeTime)
    }

    /// Where a modifier stands.
    pub fn modifier(&self, of: &Modifiers, m: Modifier) -> f64 {
        self.modified.get(&(of.id, m)).or_else(|| of.values.get(&m)).copied().unwrap_or(m.neutral())
    }

    /// Every modifier moved away from where it starts.
    pub fn moved(&self) -> impl Iterator<Item = (Uuid, Modifier, f64)> + '_ {
        self.modified.iter().map(|((of, m), v)| (*of, *m, *v))
    }

    /// Moves a modifier; `None` puts it back where it starts.
    pub fn set_modifier(&mut self, of: Uuid, m: Modifier, v: Option<f64>) {
        match v {
            Some(v) => drop(self.modified.insert((of, m), m.limit(v))),
            None => drop(self.modified.remove(&(of, m))),
        }
    }

    /// Fader position of a cue that is on.
    pub fn cue_level(&self, id: Uuid) -> Option<f64> {
        self.layers.iter().find(|l| !l.preset && l.cue == id && !l.leaving()).map(|l| l.level)
    }

    /// Sets a cue's fader, 0..1.
    pub fn set_level(&mut self, id: Uuid, level: f64) {
        for l in self.layers.iter_mut().filter(|l| l.cue == id) {
            l.level = level.clamp(0.0, 1.0);
        }
    }

    pub fn set_frozen(&mut self, frozen: bool, now: f64) {
        self.frozen = if frozen { Some(self.tick(now)) } else { None };
    }

    /// Renders one frame. Every universe with a fixture is present.
    pub fn tick(&mut self, now: f64) -> DmxFrame {
        self.settle(now);
        self.told.retain(|_, t| now < t.1);
        self.layers.retain(|l| !(l.leaving() && l.fade.done(now)));
        if let Some(f) = &self.frozen {
            return f.clone();
        }

        let show = self.show.clone();
        self.layers.sort_by_key(|l| (l.priority, l.order));
        let with: Vec<Together> = self.layers.iter().map(|l| if l.preset { Together::default() } else { self.together(l.cue) }).collect();
        for (l, with) in self.layers.iter_mut().zip(&with) {
            // Time already gone by keeps the speed it had.
            let gone = (now - l.ahead.at).max(0.0);
            l.ahead.sequences += gone * (with.speed("sequenceSpeed") - 1.0);
            l.ahead.effects += gone * (with.speed("effectSpeed") - 1.0);
            l.ahead.at = now;
        }
        let looks: Vec<Look> = self.layers.iter().zip(&with).map(|(l, with)| self.cue_look(l, now, with)).collect();
        let successor: Vec<Option<usize>> = self.layers.iter()
            .map(|l| l.replaced_by.as_ref().and_then(|(o, _)| self.layers.iter().position(|n| n.order == *o)))
            .collect();

        let command = crate::extra::command();
        let mut frame = DmxFrame::new();
        for u in &show.universes {
            frame.insert(u.number, [0; 512]);
        }
        for fx in &show.fixtures {
            if fx.disabled {
                frame.entry(fx.universe).or_insert([0; 512]);
                self.resolved.insert(fx.id, vec![Props::new(); show.beam_count(fx) as usize]);
                continue;
            }
            let beams: Vec<Props> = (0..show.beam_count(fx)).map(|beam| {
                let mut out = Props::new();
                let mut put = |look: Option<&FixtureLook>, level: &dyn Fn(&Prop) -> f64| {
                    let Some(look) = look else { return };
                    for p in look.props(beam) {
                        let Some(v) = look.get(beam, p) else { continue };
                        let t = level(p);
                        if t <= 0.0 {
                            continue;
                        }
                        // With nothing underneath, only the dimmer fades. The
                        // rest applies in full, so a light comes up already in
                        // position and colour.
                        let v = match out.get(p) {
                            Some(b) => Value::lerp(b, v, t),
                            None if *p == Prop::Dimmer => Value::lerp(&Value::Num(0.0), v, t),
                            None => v.clone(),
                        };
                        out.insert(p.clone(), v);
                    }
                };
                put(show.defaults.get(&fx.id), &|_| 1.0);
                for (i, l) in self.layers.iter().enumerate() {
                    put(looks[i].get(&fx.id), &|p| {
                        let held = successor[i]
                            .filter(|&s| looks[s].get(&fx.id).is_some_and(|x| x.get(beam, p).is_some()))
                            .and(l.replaced_by.as_ref())
                            .map(|(_, held)| held.at(fx.id, p));
                        l.level * held.unwrap_or_else(|| l.fade.level_of(now, fx.id, p))
                    });
                }
                put(self.overrides.get(&fx.id), &|_| 1.0);
                let held = self.held.entry((fx.id, beam)).or_default();
                for p in [Prop::Pan, Prop::Tilt] {
                    match (out.get(&p), held.get(&p)) {
                        (Some(v), _) => drop(held.insert(p, v.clone())),
                        (None, Some(v)) => drop(out.insert(p, v.clone())),
                        (None, None) => {}
                    }
                }
                out
            }).collect();

            let dmx = frame.entry(fx.universe).or_insert([0; 512]);
            let swung = swing(&show, fx, &beams, now);
            let told = self.told.get(&fx.id).map(|t| &t.0);
            let get = |b: u16, p: &Prop| if *p == command { told } else { swung.get(b as usize).and_then(|m| m.get(p)) };
            render_fixture(&show, fx, if self.blackout { 0.0 } else { self.master }, get, dmx);
            self.resolved.insert(fx.id, beams);
        }
        frame
    }

    fn cue_look(&self, layer: &Layer, now: f64, with: &Together) -> Look {
        let run = Run { started: layer.started, now, ahead: layer.ahead, with };
        let mut out = Look::new();
        let presets = match self.show.cues.get(&layer.cue) {
            _ if layer.preset => std::slice::from_ref(&layer.cue),
            Some(cue) => &cue.presets,
            None => return out,
        };
        let mut looks = vec![];
        for id in presets {
            let Some(preset) = self.show.presets.get(id) else { continue };
            let look = match &preset.body {
                PresetBody::Look { look, effects } => self.animated(look, effects, run),
                PresetBody::Sequence(s) => Cow::Owned(self.sequence_look(s, run)),
            };
            overlay(&mut out, &look);
            looks.push(look);
        }
        mix_presets(&mut out, &looks);
        with.apply(&mut out);
        out
    }

    fn step_look(&self, step: &Step, run: Run) -> Option<Cow<'_, Look>> {
        match &self.show.presets.get(&step.preset)?.body {
            PresetBody::Look { look, effects } => Some(self.animated(look, effects, run)),
            PresetBody::Sequence(_) => None,
        }
    }

    /// A look with its effects at this moment. An effect replaces the look's
    /// own value. Several effects on one property add up; colours are laid
    /// over each other like light on a screen.
    fn animated<'a>(&self, look: &'a Look, effects: &[Effect], run: Run) -> Cow<'a, Look> {
        let Run { started, now, .. } = run;
        let quick = now + run.ahead.effects;
        let offset = run.with.get(Modifier::TimeOffset);
        let mut found: BTreeMap<(Uuid, Prop), Mixed> = BTreeMap::new();
        for e in effects {
            let (round, grid) = match e.length {
                EffectLength::Seconds(s) => ((quick - started) / s.max(0.001), None),
                EffectLength::Beats(b) => {
                    let b = run.with.beats(b);
                    (self.beat(now) / b.max(0.001), Some(self.beat(started) / b.max(0.001)))
                }
            };
            let mut places: Vec<f64> = e.fixtures.iter().map(|f| f.index).collect();
            if e.shuffle {
                let seed = started.to_bits();
                let mut order: Vec<usize> = (0..places.len()).collect();
                order.sort_by_key(|i| scramble(seed ^ *i as u64));
                order.into_iter().enumerate().for_each(|(at, i)| places[i] = at as f64);
            }
            let count = places.iter().fold(0.0, |n: f64, i| n.max(i + 1.0));
            let mut shape = Cow::Borrowed(&e.shape);
            if let (EffectShape::Pattern { pattern: Pattern::Chase { .. }, .. }, true) = (&e.shape, offset != 0.0) {
                if let EffectShape::Pattern { pattern: Pattern::Chase { shift, .. }, .. } = shape.to_mut() {
                    *shift += offset;
                }
            }
            let sample = match &*shape {
                EffectShape::Pattern { values, pattern, phase, .. } => {
                    Some(pattern.sampler(values, count, *phase, Clock { round, grid, secs: quick - started }))
                }
                _ => None,
            };
            for (f, &index) in e.fixtures.iter().zip(&places) {
                let mut add = |p: Prop, v: Value| {
                    let to = found.entry((f.id, p)).or_default();
                    if f.beams.is_empty() {
                        screen(&mut to.all, &v);
                    }
                    for b in &f.beams {
                        screen(to.beams.entry(*b).or_default(), &v);
                    }
                };
                let sign = |mirror: bool| if mirror && f.mirrored { -1.0 } else { 1.0 };
                match &e.shape {
                    EffectShape::Level { prop, curve, shift } => {
                        add(prop.clone(), Value::Num(curve.at(round - index * (shift + offset))));
                    }
                    EffectShape::Position { pan, tilt, mirror_pan, mirror_tilt } => {
                        let Some(fx) = self.show.fixtures.iter().find(|x| x.id == f.id) else { continue };
                        let Some((profile, _)) = self.show.mode(fx) else { continue };
                        let at = |c: &(crate::motion::Curve, f64)| c.0.at(round - index * (c.1 + offset)) - 0.5;
                        add(Prop::Pan, Value::Num(sign(*mirror_pan) * at(pan) * profile.pan_range));
                        add(Prop::Tilt, Value::Num(sign(*mirror_tilt) * at(tilt) * profile.tilt_range));
                    }
                    EffectShape::Path { path, shift, pan_offset, tilt_offset, mirror_pan, mirror_tilt } => {
                        let Some((pan, tilt)) = path.at(round - index * (shift + offset)) else { continue };
                        add(Prop::Pan, Value::Num(sign(*mirror_pan) * (pan + index * pan_offset)));
                        add(Prop::Tilt, Value::Num(sign(*mirror_tilt) * (tilt + index * tilt_offset)));
                    }
                    EffectShape::Pattern { prop, .. } => {
                        if let Some(sample) = &sample {
                            add(prop.clone(), sample(index));
                        }
                    }
                    EffectShape::ColorCurve { model, curves } => {
                        // Their own offsets are taken off in there.
                        add(Prop::Color, curve_color(*model, curves, round - index * offset, index));
                    }
                    EffectShape::Gradient { prop, stops } => {
                        if let Some(v) = gradient(stops, index) {
                            add(prop.clone(), v);
                        }
                    }
                    EffectShape::Unknown { .. } => {}
                }
            }
        }
        if found.is_empty() {
            return Cow::Borrowed(look);
        }
        let mut out = look.clone();
        for ((id, p), mixed) in found {
            let fit = |v: Value| match v {
                Value::Num(n) if !matches!(p, Prop::Pan | Prop::Tilt) => Value::Num(n.clamp(0.0, 1.0)),
                v => v,
            };
            let f = out.entry(id).or_default();
            if let Some(all) = &mixed.all {
                f.beams.values_mut().for_each(|b| drop(b.remove(&p)));
                f.all.insert(p.clone(), fit(all.clone()));
            }
            for (beam, mut v) in mixed.beams {
                if let Some(all) = &mixed.all {
                    screen(&mut v, all);
                }
                if let Some(v) = v {
                    f.beams.entry(beam).or_default().insert(p.clone(), fit(v));
                }
            }
        }
        Cow::Owned(out)
    }

    fn sequence_look(&self, s: &Sequence, run: Run) -> Look {
        let Run { started, now, .. } = run;
        let n = s.steps.len();
        if n == 0 {
            return Look::new();
        }
        let beat = 60.0 / self.bpm.max(1.0);
        let timing = |i: usize| self.step_secs(s, i, run.with);
        let pass_len = if s.autoreverse && n > 1 { 2 * n - 2 } else { n };
        let index = |k: u64| -> usize {
            if s.random {
                return (scramble(k) % n as u64) as usize;
            }
            let i = (k % pass_len as u64) as usize;
            let i = if i < n { i } else { pass_len - i };
            if s.reversed { n - 1 - i } else { i }
        };

        // Beat sequences align to the shared grid, so equal ones run together.
        let (mut t, finite) = match s.beat_multiplier {
            Some(_) if s.repeat == 0 => (self.beat(now) * beat, false),
            Some(_) => (now - started, true),
            None => (now + run.ahead.sequences - started, s.repeat > 0),
        };
        let total: f64 = (0..pass_len as u64).map(|k| timing(index(k)).0).sum();
        if total <= 0.0 {
            return self.step_look(&s.steps[index(0)], run).map(Cow::into_owned).unwrap_or_default();
        }
        let mut k = 0u64;
        if !s.random {
            let passes = (t / total).floor().max(0.0);
            if finite && passes >= s.repeat as f64 {
                let last = index(pass_len as u64 - 1);
                return if s.freeze_at_end {
                    self.step_look(&s.steps[last], run).map(Cow::into_owned).unwrap_or_default()
                } else {
                    Look::new()
                };
            }
            t -= passes * total;
            k = passes as u64 * pass_len as u64;
        } else {
            // Durations vary with the draw, so estimate: use the mean step.
            let mean = total / pass_len as f64;
            let steps = (t / mean).floor().max(0.0);
            if finite && steps >= s.repeat as f64 * n as f64 && !s.freeze_at_end {
                return Look::new();
            }
            k += steps as u64;
            t -= steps * mean;
        }
        while !s.random && t >= timing(index(k)).0 {
            let len = timing(index(k)).0;
            if len <= 0.0 && t <= 0.0 {
                break;
            }
            t -= len;
            k += 1;
        }

        let (len, _) = timing(index(k));
        let mut out = self.step_blend(s, &index, &timing, k, t, finite, run);
        if s.smooth_moves && !s.random && n > 1 {
            let pass = k / pass_len as u64;
            let looks: Vec<_> = (0..pass_len as u64)
                .map(|i| self.step_look(&s.steps[index(i)], run))
                .collect();
            if s.even_speed && !finite {
                let before: f64 = (0..k % pass_len as u64).map(|i| timing(index(i)).0).sum();
                even_moves(&mut out, &looks, (before + t) / total);
            } else {
                let last = finite.then(|| s.repeat as i64 * pass_len as i64 - 1);
                let at = |d: i64| {
                    let i = pass as i64 * pass_len as i64 + (k % pass_len as u64) as i64 + d;
                    let i = last.map_or(i, |l| i.clamp(0, l));
                    i.rem_euclid(pass_len as i64)
                };
                let near = [-1, 0, 1, 2].map(at);
                let span = |i: i64| timing(index(i as u64)).0;
                smooth_moves(&mut out, near.map(|i| looks[i as usize].as_deref()), [span(near[0]), len, span(near[2])], t / len);
            }
        }
        out
    }

    #[allow(clippy::too_many_arguments)]
    /// Step `k` at `t` seconds, including the fade to or from its neighbour.
    fn step_blend(
        &self,
        s: &Sequence,
        index: &dyn Fn(u64) -> usize,
        timing: &dyn Fn(usize) -> (f64, f64),
        k: u64,
        t: f64,
        finite: bool,
        run: Run,
    ) -> Look {
        let n = s.steps.len();
        let pass_len = if s.autoreverse && n > 1 { 2 * n - 2 } else { n };
        let look = |k: u64| self.step_look(&s.steps[index(k)], run);
        let cur = look(k);
        let (len, fade) = timing(index(k));
        // On the clock a step fades into its successor at its end. On the beat
        // the change starts on the beat, so it fades in from its predecessor.
        let (a, b, x) = if s.beat_multiplier.is_some() {
            if k == 0 || fade <= 0.0 || t >= fade {
                return cur.map(Cow::into_owned).unwrap_or_default();
            }
            (look(k - 1), cur, t / fade)
        } else {
            let last = finite && k + 1 >= s.repeat as u64 * pass_len as u64;
            if fade <= 0.0 || t < len - fade || last {
                return cur.map(Cow::into_owned).unwrap_or_default();
            }
            (cur, look(k + 1), (t - (len - fade)) / fade)
        };
        match (a, b) {
            (Some(a), Some(b)) => {
                let own = &s.steps[index(k)];
                let curves = match (&own.fade_curve, own.fade) {
                    (Some(c), Some(_)) => Curves { all: Some(c.clone()), parts: vec![] },
                    _ => Curves::new(&s.fade_curve, &s.fade_parts),
                };
                blend(&a, &b, &|light, p| curves.at(light, p, x))
            }
            (a, b) => a.or(b).map(Cow::into_owned).unwrap_or_default(),
        }
    }
}

/// Gobos and prisms that swing to and fro. Few lights can do that alone, so
/// the others are told to turn one way, then the other, half a turn each.
fn swing<'a>(show: &Show, f: &Fixture, beams: &'a [Props], now: f64) -> Cow<'a, [Props]> {
    let swings = |v: &Value| matches!(v, Value::State(s) if s == "bouncing");
    if !beams.iter().any(|b| b.values().any(swings)) {
        return Cow::Borrowed(beams);
    }
    let mut out = beams.to_vec();
    let channels = show.mode(f).map_or(&[][..], |(_, m)| &m.channels);
    for (word, n) in [("gobo", 0), ("gobo", 1), ("gobo", 2), ("prism", 0), ("prism", 1)] {
        let turns = if word == "gobo" { Function::GoboRotation(n) } else { Function::PrismRotation(n) };
        let alone = channels.iter().any(|c| c.function == turns && c.ranges.iter().any(|r| r.state.as_deref() == Some("bouncing")));
        let prop = |what: &str| Prop::Other(format!("{word}Rotation{what}{}", n + 1));
        for b in out.iter_mut().filter(|b| !alone && b.get(&prop("Mode")).is_some_and(swings)) {
            let speed = b.get(&prop("Speed")).and_then(Value::num).unwrap_or(0.5);
            let way = match (now * speed * 2.0).floor() as i64 {
                _ if speed <= 0.0 => "stopped",
                n if n % 2 == 0 => "rotatingCW",
                _ => "rotatingCCW",
            };
            b.insert(prop("Mode"), Value::State(way.into()));
        }
    }
    Cow::Owned(out)
}

/// Presets of one cue that set the same dimmer are averaged, and an open
/// shutter beats a closed one. Everything else: the later preset wins.
fn mix_presets(out: &mut Look, looks: &[Cow<Look>]) {
    let open = Value::State("open".into());
    for (id, f) in out.iter_mut() {
        let sources: Vec<&FixtureLook> = looks.iter().filter_map(|l| l.get(id)).collect();
        if sources.len() < 2 {
            continue;
        }
        let mix = |p: &Prop, get: &dyn Fn(&FixtureLook) -> Option<Value>| -> Option<Value> {
            let v: Vec<Value> = sources.iter().filter_map(|s| get(s)).collect();
            if v.len() < 2 {
                return None;
            }
            match p {
                Prop::Dimmer => Some(Value::Num(v.iter().filter_map(Value::num).sum::<f64>() / v.len() as f64)),
                _ => v.contains(&open).then(|| open.clone()),
            }
        };
        for p in [Prop::Dimmer, Prop::Shutter] {
            let beams: Vec<u16> = sources.iter()
                .flat_map(|s| s.beams.iter().filter(|(_, b)| b.contains_key(&p)).map(|(b, _)| *b))
                .collect();
            if let Some(v) = mix(&p, &|s| s.all.get(&p).cloned()) {
                f.all.insert(p.clone(), v);
            }
            for b in beams {
                if let Some(v) = mix(&p, &|s| s.get(b, &p).cloned()) {
                    f.beams.entry(b).or_default().insert(p.clone(), v);
                }
            }
        }
    }
}

/// Moves pan and tilt along one curve from the second to the third look; the
/// outer two shape the bends. `spans` are the seconds between the looks.
fn smooth_moves(out: &mut Look, looks: [Option<&Look>; 4], spans: [f64; 3], x: f64) {
    let [before, Some(from), Some(to), after] = looks else { return };
    for (id, f) in from {
        let Some(g) = to.get(id) else { continue };
        for beam in beams_of(&[f, g]) {
            for p in [Prop::Pan, Prop::Tilt] {
                let num = |l: Option<&Look>| position(l?.get(id)?, beam, &p);
                let (Some(b), Some(c)) = (num(Some(from)), num(Some(to))) else { continue };
                let (a, d) = (num(before).unwrap_or(b), num(after).unwrap_or(c));
                set_position(out, *id, beam, p, spline([a, b, c, d], spans, x));
            }
        }
    }
}

/// Moves each head along its own closed path through all steps.
fn even_moves(out: &mut Look, looks: &[Option<Cow<Look>>], u: f64) {
    let Some(Some(first)) = looks.first() else { return };
    for (id, f) in first.iter() {
        let all: Option<Vec<&FixtureLook>> = looks.iter().map(|l| l.as_ref()?.get(id)).collect();
        let Some(all) = all else { continue };
        for beam in beams_of(&[f]) {
            let points: Option<Vec<(f64, f64)>> = all.iter()
                .map(|l| Some((position(l, beam, &Prop::Pan)?, position(l, beam, &Prop::Tilt)?)))
                .collect();
            let Some(points) = points else { continue };
            if let Some((pan, tilt)) = (Path { kind: PathKind::Smooth, points }).at(u) {
                set_position(out, *id, beam, Prop::Pan, pan);
                set_position(out, *id, beam, Prop::Tilt, tilt);
            }
        }
    }
}

/// The whole fixture (`None`), then every beam with values of its own.
fn beams_of(looks: &[&FixtureLook]) -> Vec<Option<u16>> {
    std::iter::once(None).chain(looks.iter().flat_map(|l| l.beams.keys()).map(|b| Some(*b))).collect()
}

fn position(l: &FixtureLook, beam: Option<u16>, p: &Prop) -> Option<f64> {
    match beam {
        Some(b) => l.get(b, p),
        None => l.all.get(p),
    }.and_then(Value::num)
}

fn set_position(out: &mut Look, id: Uuid, beam: Option<u16>, p: Prop, v: f64) {
    let look = out.entry(id).or_default();
    match beam {
        Some(b) => look.beams.entry(b).or_default(),
        None => &mut look.all,
    }.insert(p, Value::Num(v));
}

/// What the effects of one property come to.
#[derive(Default)]
struct Mixed {
    all: Option<Value>,
    beams: BTreeMap<u16, Option<Value>>,
}

fn screen(to: &mut Option<Value>, v: &Value) {
    *to = Some(match (to.take(), v) {
        (Some(Value::Num(a)), Value::Num(b)) => Value::Num(a + b),
        (Some(Value::Rgb(a)), Value::Rgb(b)) => Value::Rgb(std::array::from_fn(|i| 1.0 - (1.0 - a[i]) * (1.0 - b[i]))),
        _ => v.clone(),
    });
}

/// Lays `top` over `base`; a whole-fixture value replaces per-beam ones.
fn overlay(base: &mut Look, top: &Look) {
    for (id, f) in top {
        let b = base.entry(*id).or_default();
        for (p, v) in &f.all {
            for beam in b.beams.values_mut() {
                beam.remove(p);
            }
            b.all.insert(p.clone(), v.clone());
        }
        for (beam, props) in &f.beams {
            b.beams.entry(*beam).or_default().extend(props.clone());
        }
    }
}

/// Crossfades two looks. Properties only one side defines switch halfway.
/// `at` tells how far a value of a light has gone from `a` to `b`.
fn blend(a: &Look, b: &Look, at: &dyn Fn(Uuid, &Prop) -> f64) -> Look {
    let mix = |t: f64, x: Option<&Value>, y: Option<&Value>| match (x, y) {
        (Some(x), Some(y)) => Some(Value::lerp(x, y, t)),
        (Some(x), None) if t < 0.5 => Some(x.clone()),
        (None, Some(y)) if t >= 0.5 => Some(y.clone()),
        _ => None,
    };
    let empty = FixtureLook::default();
    let mut out = Look::new();
    for id in a.keys().chain(b.keys()) {
        if out.contains_key(id) {
            continue;
        }
        let (fa, fb) = (a.get(id).unwrap_or(&empty), b.get(id).unwrap_or(&empty));
        let mut f = FixtureLook::default();
        for p in fa.all.keys().chain(fb.all.keys()) {
            if let Some(v) = mix(at(*id, p), fa.all.get(p), fb.all.get(p)) {
                f.all.insert(p.clone(), v);
            }
        }
        for beam in fa.beams.keys().chain(fb.beams.keys()) {
            let mut props = Props::new();
            for p in fa.props(*beam).into_iter().chain(fb.props(*beam)) {
                if let Some(v) = mix(at(*id, p), fa.get(*beam, p), fb.get(*beam, p)) {
                    props.insert(p.clone(), v);
                }
            }
            f.beams.insert(*beam, props);
        }
        out.insert(*id, f);
    }
    out
}
