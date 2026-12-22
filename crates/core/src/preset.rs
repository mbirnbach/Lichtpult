//! Changes to the presets of the palette.

use crate::{effect::Kind, model::*};
use std::collections::BTreeSet;
use uuid::Uuid;

/// Takes a preset out of the palette, wherever it is.
fn forget(nodes: &mut Vec<PaletteNode>, id: Uuid) {
    nodes.retain_mut(|n| match n {
        PaletteNode::Preset(p) => *p != id,
        PaletteNode::Group { children, .. } => {
            forget(children, id);
            true
        }
    });
}

/// Puts `new` below `near`. False if `near` is not here.
fn beside(nodes: &mut Vec<PaletteNode>, near: Uuid, new: Uuid) -> bool {
    if let Some(i) = nodes.iter().position(|n| matches!(n, PaletteNode::Preset(p) if *p == near)) {
        nodes.insert(i + 1, PaletteNode::Preset(new));
        return true;
    }
    nodes.iter_mut().any(|n| match n {
        PaletteNode::Group { children, .. } => beside(children, near, new),
        PaletteNode::Preset(_) => false,
    })
}

fn check(show: &Show, name: &str, body: &PresetBody) -> Result<(), String> {
    if name.trim().is_empty() {
        return Err("give the preset a name".into());
    }
    let time = |s: f64| (0.0..=3600.0).contains(&s);
    match body {
        PresetBody::Sequence(s) => {
            for st in &s.steps {
                match show.presets.get(&st.preset).map(|p| &p.body) {
                    None => return Err("a step uses a preset that is gone".into()),
                    Some(PresetBody::Sequence(_)) => return Err("a sequence cannot be a step of a sequence".into()),
                    Some(PresetBody::Look { .. }) => {}
                }
                if !st.hold.is_none_or(time) || !st.fade.is_none_or(time) {
                    return Err("times must be between 0 and 3600 seconds".into());
                }
                if !(0.0..=1000.0).contains(&st.beats) || st.beats == 0.0 {
                    return Err("a step must last longer than 0 beats".into());
                }
            }
            crate::feature::Curves::new(&s.fade_curve, &s.fade_parts).check()?;
            s.steps.iter().filter_map(|st| st.fade_curve.as_ref()).try_for_each(|c| c.check_fade())?;
            if !time(s.hold) || !time(s.fade) {
                return Err("times must be between 0 and 3600 seconds".into());
            }
            if !(0.01..=100.0).contains(&s.time_scale) || s.beat_multiplier.is_some_and(|m| !(0.01..=1000.0).contains(&m)) {
                return Err("this speed is out of range".into());
            }
        }
        PresetBody::Look { effects, .. } => for e in effects {
            let (EffectLength::Seconds(l) | EffectLength::Beats(l)) = e.length;
            if !(0.01..=3600.0).contains(&l) {
                return Err("an effect must last between 0.01 and 3600 seconds or beats".into());
            }
            if e.fixtures.is_empty() {
                return Err("an effect needs at least one light".into());
            }
            if matches!(&e.shape, EffectShape::Pattern { values, .. } if values.is_empty()) {
                return Err("an effect needs at least one colour".into());
            }
            if e.order.is_some() {
                // Imported ones may be odd, but they play.
                match &e.shape {
                    EffectShape::Level { curve, .. } => curve.check()?,
                    EffectShape::Path { path, .. } => path.check()?,
                    _ => {}
                }
            }
        },
    }
    Ok(())
}

impl Sequence {
    pub fn new(steps: impl IntoIterator<Item = Uuid>) -> Sequence {
        Sequence {
            steps: steps.into_iter().map(Step::new).collect(),
            hold: 1.0, fade: 0.5, time_scale: 1.0, beat_multiplier: None, repeat: 0, reversed: false, autoreverse: false,
            random: false, freeze_at_end: false, smooth_moves: false, even_speed: false, fade_curve: None, fade_parts: vec![],
        }
    }
}

impl Step {
    pub fn new(preset: Uuid) -> Step {
        Step { preset, hold: None, fade: None, beats: 1.0, fade_curve: None }
    }
}

impl Show {
    /// A new preset below `near`, or at the top of the palette.
    pub fn add_preset(&mut self, name: &str, body: PresetBody, near: Option<Uuid>) -> Result<Uuid, String> {
        let name = Show::unique(name, "New preset", |n| self.presets.values().any(|p| p.name.eq_ignore_ascii_case(n)));
        check(self, &name, &body)?;
        let id = Uuid::new_v4();
        self.presets.insert(id, Preset { name, body });
        if !near.is_some_and(|n| beside(&mut self.palette, n, id)) {
            self.palette.insert(0, PaletteNode::Preset(id));
        }
        Ok(id)
    }

    /// Changes a preset wherever it is used.
    pub fn set_preset(&mut self, id: Uuid, new: Preset) -> Result<(), String> {
        check(self, &new.name, &new.body)?;
        let is_step = self.preset_users(id).1 > 0;
        let old = self.presets.get_mut(&id).ok_or("there is no such preset")?;
        if is_step && matches!(new.body, PresetBody::Sequence(_)) {
            return Err("a sequence cannot be a step of a sequence".into());
        }
        *old = Preset { name: new.name.trim().into(), body: new.body };
        Ok(())
    }

    /// How many cues and how many sequences use a preset.
    pub fn preset_users(&self, id: Uuid) -> (usize, usize) {
        let steps = |p: &&Preset| matches!(&p.body, PresetBody::Sequence(s) if s.steps.iter().any(|s| s.preset == id));
        (self.cues.values().filter(|c| c.presets.contains(&id)).count(), self.presets.values().filter(steps).count())
    }

    pub fn duplicate_preset(&mut self, id: Uuid) -> Result<Uuid, String> {
        let Preset { name, body } = self.presets.get(&id).ok_or("there is no such preset")?.clone();
        self.add_preset(&name, body, Some(id))
    }

    /// Takes it out of the cues and sequences that use it, too.
    pub fn remove_preset(&mut self, id: Uuid) -> Result<(), String> {
        self.presets.remove(&id).ok_or("there is no such preset")?;
        forget(&mut self.palette, id);
        self.cues.values_mut().for_each(|c| c.presets.retain(|p| *p != id));
        for p in self.presets.values_mut() {
            if let PresetBody::Sequence(s) = &mut p.body {
                s.steps.retain(|s| s.preset != id);
            }
        }
        self.check_bindings();
        Ok(())
    }
}

impl Preset {
    /// Do its lights shine by themselves? Colour and movement alone stay dark.
    pub fn lit(&self) -> bool {
        let PresetBody::Look { look, effects } = &self.body else { return true };
        effects.iter().any(|e| e.kind() == Some(Kind::Brightness))
            || look.values().any(|l| l.all.contains_key(&Prop::Dimmer) || l.beams.values().any(|b| b.contains_key(&Prop::Dimmer)))
    }

    /// The lights its effects run on.
    pub fn effect_lights(&self) -> BTreeSet<Uuid> {
        match &self.body {
            PresetBody::Look { effects, .. } => effects.iter().flat_map(|e| e.lights()).collect(),
            PresetBody::Sequence(_) => BTreeSet::new(),
        }
    }
}

impl Show {
    /// What makes a light shine: brightness, and an open shutter if it has one.
    fn on_values(&self, id: Uuid) -> Props {
        let mut on: Props = [(Prop::Dimmer, Value::Num(1.0))].into();
        let mode = self.fixtures.iter().find(|f| f.id == id).and_then(|f| self.mode(f));
        if mode.is_some_and(|(_, m)| m.channels.iter().any(|c| c.function == Function::Shutter)) {
            on.insert(Prop::Shutter, Value::State("open".into()));
        }
        on
    }

    /// Switches the lights of its effects on in full, or leaves that to others.
    pub fn set_lit(&self, p: &mut Preset, on: bool) {
        let lights = p.effect_lights();
        let PresetBody::Look { look, .. } = &mut p.body else { return };
        for id in lights {
            let l = look.entry(id).or_default();
            let values = self.on_values(id);
            if on {
                l.all.extend(values);
            } else {
                for k in values.keys() {
                    l.all.remove(k);
                    l.beams.values_mut().for_each(|b| drop(b.remove(k)));
                }
            }
        }
        look.retain(|_, l| !l.all.is_empty() || l.beams.values().any(|b| !b.is_empty()));
    }

    /// To call after its effects changed. `before` are the lights they had.
    /// New lights shine if the old ones did, those that left go dark, and
    /// shutters open for effects on the brightness.
    pub fn tend(&self, p: &mut Preset, before: &BTreeSet<Uuid>) {
        let now = p.effect_lights();
        let PresetBody::Look { look, effects } = &mut p.body else { return };
        let lit = before.iter().filter_map(|id| look.get(id)).any(|l| l.all.contains_key(&Prop::Dimmer));
        for id in before.difference(&now) {
            // Values that somebody chose stay.
            if look.get(id).is_some_and(|l| l.beams.is_empty() && l.all.iter().all(|(k, v)| self.on_values(*id).get(k) == Some(v))) {
                look.remove(id);
            }
        }
        for id in now.difference(before).filter(|_| lit) {
            let l = look.entry(*id).or_default();
            for (k, v) in self.on_values(*id) {
                l.all.entry(k).or_insert(v);
            }
        }
        for id in effects.iter().filter(|e| e.kind() == Some(Kind::Brightness)).flat_map(|e| e.lights()) {
            if let Some(open) = self.on_values(id).remove(&Prop::Shutter) {
                look.entry(id).or_default().all.entry(Prop::Shutter).or_insert(open);
            }
        }
    }
}
