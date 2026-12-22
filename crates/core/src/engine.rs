//! Playback. Resolves every property independently through a stack of layers:
//! defaults, then active cues from low to high priority (newest wins a tie),
//! then manual overrides.

use crate::{model::*, motion::{spline, Curve, Path, PathKind}, pattern::{curve_color, gradient, scramble, Clock}, render::render_fixture};
use std::{borrow::Cow, collections::{BTreeMap, HashMap}, sync::Arc};
use uuid::Uuid;

pub type DmxFrame = BTreeMap<u16, [u8; 512]>;

#[derive(Clone, Debug)]
struct Fade {
    from: f64,
    to: f64,
    start: f64,
    secs: f64,
    curve: Option<Curve>,
}

impl Fade {
    fn level(&self, now: f64) -> f64 {
        if self.secs <= 0.0 || now >= self.start + self.secs {
            return self.to;
        }
        self.from + (self.to - self.from) * eased(&self.curve, ((now - self.start) / self.secs).clamp(0.0, 1.0))
    }
    fn done(&self, now: f64) -> bool {
        now >= self.start + self.secs
    }
}

fn eased(curve: &Option<Curve>, x: f64) -> f64 {
    curve.as_ref().map_or(x, |c| c.once(x))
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
    replaced_by: Option<(u64, f64)>,
}

impl Layer {
    fn leaving(&self) -> bool {
        self.fade.to == 0.0
    }
}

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
        let mut from = 0.0;
        if let Some(i) = self.layers.iter().position(|l| l.preset && l.cue == id) {
            if !self.layers[i].leaving() {
                return true;
            }
            from = self.layers.remove(i).fade.level(now);
        }
        self.layers.push(Layer {
            cue: id,
            preset: true,
            priority: [i32::MAX; 3],
            order: self.next_order,
            started: now,
            fade: Fade { from, to: 1.0, start: now, secs: fade.max(0.0), curve: None },
            level: 1.0,
            replaced_by: None,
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
        let ends: Option<Vec<f64>> = self.show.cues.get(&id)?.presets.iter()
            .filter_map(|p| match &self.show.presets.get(p)?.body {
                PresetBody::Sequence(s) if !s.steps.is_empty() => Some(s),
                _ => None,
            })
            .map(|s| {
                let once: f64 = (0..s.steps.len()).map(|i| self.step_secs(s, i).0).sum();
                // On the way back the outer steps are not repeated.
                let back: f64 = if s.autoreverse && !s.random && s.steps.len() > 1 {
                    (1..s.steps.len() - 1).map(|i| self.step_secs(s, i).0).sum()
                } else {
                    0.0
                };
                (s.repeat > 0).then_some((once + back) * s.repeat as f64)
            })
            .collect();
        ends?.into_iter().reduce(f64::max).map(|secs| l.started + secs)
    }

    /// Seconds a step takes, and how many of them fade into the next.
    fn step_secs(&self, s: &Sequence, i: usize) -> (f64, f64) {
        let st = &s.steps[i];
        let fade = st.fade.unwrap_or(s.fade).max(0.0);
        match s.beat_multiplier {
            Some(m) => ((st.beats * m * 60.0 / self.bpm.max(1.0)).max(0.001), fade),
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
        let curve = if preset { None } else { self.show.cues.get(&id).and_then(|c| c.fade_out_curve.clone()) };
        for l in self.layers.iter_mut().filter(|l| l.preset == preset && l.cue == id && !l.leaving()) {
            l.fade = Fade { from: l.fade.level(now), to: 0.0, start: now, secs: secs.max(0.0), curve: curve.clone() };
        }
    }

    /// Activates a cue. `fade` overrides the cue's own fade-in time.
    /// Returns false if there is no such cue.
    pub fn activate(&mut self, id: Uuid, now: f64, fade: Option<f64>) -> bool {
        let curve = self.show.cues.get(&id).and_then(|c| c.fade_in_curve.clone());
        self.activate_with(id, now, fade, curve)
    }

    /// `activate` along another curve than the cue's own.
    pub fn activate_with(&mut self, id: Uuid, now: f64, fade: Option<f64>, curve: Option<Curve>) -> bool {
        let show = self.show.clone();
        let Some(cue) = show.cues.get(&id) else { return false };
        let secs = fade.unwrap_or(cue.fade_in).max(0.0);
        let order = self.next_order;
        self.next_order += 1;

        // Re-triggering a cue that is fading out picks up from its current level.
        let mut from = 0.0;
        if let Some(i) = self.layers.iter().position(|l| !l.preset && l.cue == id) {
            if !self.layers[i].leaving() {
                return true;
            }
            from = self.layers.remove(i).fade.level(now);
        }
        for l in &mut self.layers {
            let same_group = cue.group.is_some()
                && show.cues.get(&l.cue).is_some_and(|c| c.group == cue.group);
            if same_group {
                let level = l.fade.level(now);
                let held = l.replaced_by.map_or(level, |(_, held)| held);
                l.replaced_by = Some((order, held));
                l.fade = Fade { from: level, to: 0.0, start: now, secs, curve: curve.clone() };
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
            fade: Fade { from, to: 1.0, start: now, secs, curve },
            level: cue.level,
            replaced_by: None,
        });
        true
    }

    /// Fades a cue out. Cues that must stay on until replaced are left alone.
    pub fn deactivate(&mut self, id: Uuid, now: f64, fade: Option<f64>) {
        if self.show.cues.get(&id).is_some_and(|c| c.sticky) {
            return;
        }
        let Some(secs) = self.show.cues.get(&id).map(|c| fade.unwrap_or(c.fade_out).max(0.0)) else {
            return;
        };
        self.fade_out(id, false, now, secs);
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
        self.layers.retain(|l| !(l.leaving() && l.fade.done(now)));
        if let Some(f) = &self.frozen {
            return f.clone();
        }

        let show = self.show.clone();
        self.layers.sort_by_key(|l| (l.priority, l.order));
        let looks: Vec<Look> = self.layers.iter().map(|l| self.cue_look(l, now)).collect();
        let successor: Vec<Option<usize>> = self.layers.iter()
            .map(|l| l.replaced_by.and_then(|(o, _)| self.layers.iter().position(|n| n.order == o)))
            .collect();

        let mut frame = DmxFrame::new();
        for u in &show.universes {
            frame.insert(u.number, [0; 512]);
        }
        for fx in &show.fixtures {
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
                            .and(l.replaced_by)
                            .map(|(_, held)| held);
                        l.level * held.unwrap_or_else(|| l.fade.level(now))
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
            let get = |b: u16, p: &Prop| beams.get(b as usize).and_then(|m| m.get(p));
            render_fixture(&show, fx, if self.blackout { 0.0 } else { self.master }, get, dmx);
            self.resolved.insert(fx.id, beams);
        }
        frame
    }

    fn cue_look(&self, layer: &Layer, now: f64) -> Look {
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
                PresetBody::Look { look, effects } => self.animated(look, effects, layer.started, now),
                PresetBody::Sequence(s) => Cow::Owned(self.sequence_look(s, layer.started, now)),
            };
            overlay(&mut out, &look);
            looks.push(look);
        }
        mix_presets(&mut out, &looks);
        out
    }

    fn step_look(&self, step: &Step, started: f64, now: f64) -> Option<Cow<'_, Look>> {
        match &self.show.presets.get(&step.preset)?.body {
            PresetBody::Look { look, effects } => Some(self.animated(look, effects, started, now)),
            PresetBody::Sequence(_) => None,
        }
    }

    /// A look with its effects at this moment. An effect replaces the look's
    /// own value. Several effects on one property add up; colours are laid
    /// over each other like light on a screen.
    fn animated<'a>(&self, look: &'a Look, effects: &[Effect], started: f64, now: f64) -> Cow<'a, Look> {
        let mut found: BTreeMap<(Uuid, Prop), Mixed> = BTreeMap::new();
        for e in effects {
            let (round, grid) = match e.length {
                EffectLength::Seconds(s) => ((now - started) / s.max(0.001), None),
                EffectLength::Beats(b) => (self.beat(now) / b.max(0.001), Some(self.beat(started) / b.max(0.001))),
            };
            let mut places: Vec<f64> = e.fixtures.iter().map(|f| f.index).collect();
            if e.shuffle {
                let seed = started.to_bits();
                let mut order: Vec<usize> = (0..places.len()).collect();
                order.sort_by_key(|i| scramble(seed ^ *i as u64));
                order.into_iter().enumerate().for_each(|(at, i)| places[i] = at as f64);
            }
            let count = places.iter().fold(0.0, |n: f64, i| n.max(i + 1.0));
            let sample = match &e.shape {
                EffectShape::Pattern { values, pattern, phase, .. } => {
                    Some(pattern.sampler(values, count, *phase, Clock { round, grid, secs: now - started }))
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
                        add(prop.clone(), Value::Num(curve.at(round - index * shift)));
                    }
                    EffectShape::Position { pan, tilt, mirror_pan, mirror_tilt } => {
                        let Some(fx) = self.show.fixtures.iter().find(|x| x.id == f.id) else { continue };
                        let Some((profile, _)) = self.show.mode(fx) else { continue };
                        let at = |c: &(crate::motion::Curve, f64)| c.0.at(round - index * c.1) - 0.5;
                        add(Prop::Pan, Value::Num(sign(*mirror_pan) * at(pan) * profile.pan_range));
                        add(Prop::Tilt, Value::Num(sign(*mirror_tilt) * at(tilt) * profile.tilt_range));
                    }
                    EffectShape::Path { path, shift, pan_offset, tilt_offset, mirror_pan, mirror_tilt } => {
                        let Some((pan, tilt)) = path.at(round - index * shift) else { continue };
                        add(Prop::Pan, Value::Num(sign(*mirror_pan) * (pan + index * pan_offset)));
                        add(Prop::Tilt, Value::Num(sign(*mirror_tilt) * (tilt + index * tilt_offset)));
                    }
                    EffectShape::Pattern { prop, .. } => {
                        if let Some(sample) = &sample {
                            add(prop.clone(), sample(index));
                        }
                    }
                    EffectShape::ColorCurve { model, curves } => add(Prop::Color, curve_color(*model, curves, round, index)),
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

    fn sequence_look(&self, s: &Sequence, started: f64, now: f64) -> Look {
        let n = s.steps.len();
        if n == 0 {
            return Look::new();
        }
        let beat = 60.0 / self.bpm.max(1.0);
        let timing = |i: usize| self.step_secs(s, i);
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
            _ => (now - started, s.repeat > 0),
        };
        let total: f64 = (0..pass_len as u64).map(|k| timing(index(k)).0).sum();
        if total <= 0.0 {
            return self.step_look(&s.steps[index(0)], started, now).map(Cow::into_owned).unwrap_or_default();
        }
        let mut k = 0u64;
        if !s.random {
            let passes = (t / total).floor().max(0.0);
            if finite && passes >= s.repeat as f64 {
                let last = index(pass_len as u64 - 1);
                return if s.freeze_at_end {
                    self.step_look(&s.steps[last], started, now).map(Cow::into_owned).unwrap_or_default()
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
        let mut out = self.step_blend(s, &index, &timing, k, t, finite, (started, now));
        if s.smooth_moves && !s.random && n > 1 {
            let pass = k / pass_len as u64;
            let looks: Vec<_> = (0..pass_len as u64)
                .map(|i| self.step_look(&s.steps[index(i)], started, now))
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
        (started, now): (f64, f64),
    ) -> Look {
        let n = s.steps.len();
        let pass_len = if s.autoreverse && n > 1 { 2 * n - 2 } else { n };
        let look = |k: u64| self.step_look(&s.steps[index(k)], started, now);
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
            (Some(a), Some(b)) => blend(&a, &b, eased(&s.fade_curve, x)),
            (a, b) => a.or(b).map(Cow::into_owned).unwrap_or_default(),
        }
    }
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
fn blend(a: &Look, b: &Look, t: f64) -> Look {
    let mix = |x: Option<&Value>, y: Option<&Value>| match (x, y) {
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
            if let Some(v) = mix(fa.all.get(p), fb.all.get(p)) {
                f.all.insert(p.clone(), v);
            }
        }
        for beam in fa.beams.keys().chain(fb.beams.keys()) {
            let mut props = Props::new();
            for p in fa.props(*beam).into_iter().chain(fb.props(*beam)) {
                if let Some(v) = mix(fa.get(*beam, p), fb.get(*beam, p)) {
                    props.insert(p.clone(), v);
                }
            }
            f.beams.insert(*beam, props);
        }
        out.insert(*id, f);
    }
    out
}
