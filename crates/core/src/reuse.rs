//! Using what is there once more: effects for other lights, effects kept as
//! templates, and where presets are used.

use crate::{effect::{Kind, Order}, model::*, swap::missing};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use uuid::Uuid;

/// An effect kept for reuse. It belongs to no lights: a single stand-in
/// keeps how many turns it had, so its timing fits any number of lights.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Template {
    pub id: Uuid,
    pub name: String,
    pub effect: Effect,
}

/// The effects of one light, to give them to others.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Copied {
    pub effects: Vec<Effect>,
    /// The presets they came from switch the light on, too.
    pub lit: bool,
    pub name: String,
}

impl Effect {
    /// The values it changes.
    pub fn props(&self) -> Vec<Prop> {
        match &self.shape {
            EffectShape::Position { .. } | EffectShape::Path { .. } => vec![Prop::Pan, Prop::Tilt],
            EffectShape::ColorCurve { .. } => vec![Prop::Color],
            EffectShape::Level { prop, .. } | EffectShape::Pattern { prop, .. } | EffectShape::Gradient { prop, .. } => vec![prop.clone()],
            EffectShape::Unknown { .. } => vec![],
        }
    }
}

impl Show {
    /// Can this light do what the effect does?
    pub fn can_do(&self, light: &Fixture, e: &Effect) -> bool {
        if let Some(kind) = e.kind() {
            return self.can(light, kind);
        }
        let Some((profile, mode)) = self.mode(light) else { return false };
        let has = |p: &Prop, v: &Value| missing(profile, mode, p, v).is_none();
        match &e.shape {
            EffectShape::Pattern { prop, values, .. } => values.iter().all(|v| has(prop, v)),
            EffectShape::Gradient { prop, stops } => stops.iter().all(|s| has(prop, &s.1)),
            EffectShape::Level { prop, .. } => has(prop, &Value::Num(0.5)),
            _ => false,
        }
    }

    /// The same effect for other lights, independent of the first.
    pub fn fit_effect(&self, of: &Effect, lights: &BTreeSet<Uuid>) -> Result<Effect, String> {
        let able: BTreeSet<Uuid> = self.fixtures.iter().filter(|f| lights.contains(&f.id) && self.can_do(f, of)).map(|f| f.id).collect();
        let first = self.fixtures.iter().find(|f| able.contains(&f.id)).ok_or("none of these lights can do this effect")?;
        let mut order = of.order.unwrap_or(Order { leds: of.fixtures.iter().any(|f| !f.beams.is_empty()), ..Order::default() });
        // A single strip or panel is only interesting LED by LED.
        if able.len() == 1 && of.kind() != Some(Kind::Movement) && self.pixels(first).len() > 1 {
            order.leds = true;
        }
        let mut e = of.clone();
        e.arrange(self, &able, order);
        Ok(e)
    }

    /// The effects these presets run on a light.
    pub fn effects_of(&self, light: Uuid, presets: &[Uuid]) -> Copied {
        let mut out = Copied::default();
        for p in presets.iter().filter_map(|p| self.presets.get(p)) {
            let PresetBody::Look { look, effects } = &p.body else { continue };
            let mine: Vec<_> = effects.iter().filter(|e| e.fixtures.iter().any(|f| f.id == light)).cloned().collect();
            if mine.is_empty() {
                continue;
            }
            if out.name.is_empty() {
                out.name = p.name.clone();
            }
            out.lit |= look.get(&light).is_some_and(|l| l.all.contains_key(&Prop::Dimmer) || l.beams.values().any(|b| b.contains_key(&Prop::Dimmer)));
            out.effects.extend(mine);
        }
        out
    }

    /// A new preset that does the same with other lights. Effects none of
    /// them can do are left out.
    pub fn add_copied(&mut self, from: &Copied, name: &str, lights: &BTreeSet<Uuid>) -> Result<Uuid, String> {
        let effects: Vec<Effect> = from.effects.iter().filter_map(|e| self.fit_effect(e, lights).ok()).collect();
        if effects.is_empty() {
            return Err("none of these lights can do this effect".into());
        }
        let mut p = Preset { name: name.into(), body: PresetBody::Look { look: Look::new(), effects } };
        self.tend(&mut p, &BTreeSet::new());
        if from.lit {
            self.set_lit(&mut p, true);
        }
        self.add_preset(name, p.body, None)
    }

    pub fn save_template(&mut self, name: &str, e: &Effect) -> Result<Uuid, String> {
        if name.trim().is_empty() {
            return Err("give the template a name".into());
        }
        if matches!(e.shape, EffectShape::Unknown { .. }) {
            return Err("this effect cannot be used as a template".into());
        }
        let name = Show::unique(name.trim(), "New template", |n| self.templates.iter().any(|t| t.name.eq_ignore_ascii_case(n)));
        let mut effect = e.clone();
        let last = e.fixtures.iter().fold(0.0, |n: f64, f| n.max(f.index));
        let beams = e.fixtures.iter().find(|f| !f.beams.is_empty()).map_or(vec![], |_| vec![0]);
        effect.fixtures = vec![EffectFixture { id: Uuid::nil(), beams, index: last, mirrored: false }];
        let id = Uuid::new_v4();
        self.templates.push(Template { id, name, effect });
        Ok(id)
    }

    pub fn rename_template(&mut self, id: Uuid, name: &str) -> Result<(), String> {
        let name = name.trim();
        if name.is_empty() {
            return Err("give the template a name".into());
        }
        if self.templates.iter().any(|t| t.id != id && t.name.eq_ignore_ascii_case(name)) {
            return Err(format!("there is already a template \"{name}\""));
        }
        self.templates.iter_mut().find(|t| t.id == id).ok_or("this template is gone")?.name = name.into();
        Ok(())
    }

    pub fn remove_template(&mut self, id: Uuid) -> Result<(), String> {
        let i = self.templates.iter().position(|t| t.id == id).ok_or("this template is gone")?;
        self.templates.remove(i);
        Ok(())
    }

    /// The cues a preset is in, with their page, in the order of the pages.
    pub fn cues_with(&self, preset: Uuid) -> Vec<(usize, Uuid)> {
        let holds = |c: &&Uuid| self.cues.get(c).is_some_and(|c| c.presets.contains(&preset));
        self.pages.iter().enumerate().flat_map(|(i, p)| p.cues.iter().filter(holds).map(move |c| (i, *c))).collect()
    }

    /// The sequences a preset is a step of.
    pub fn sequences_with(&self, preset: Uuid) -> Vec<Uuid> {
        self.presets.iter().filter(|(_, p)| matches!(&p.body, PresetBody::Sequence(s) if s.steps.iter().any(|s| s.preset == preset))).map(|(id, _)| *id).collect()
    }

    /// All lights in the order of their names, L2 before L10.
    pub fn lights_by_name(&self) -> Vec<Uuid> {
        let mut all: Vec<&Fixture> = self.fixtures.iter().collect();
        all.sort_by_cached_key(|f| crate::effect::natural(&f.name));
        all.iter().map(|f| f.id).collect()
    }

    /// Lights by what somebody types: "mh" is every light that starts so,
    /// "mh2" only that one, "p1" also PL1 and PR1.
    pub fn lights_typed(&self, typed: &str) -> Vec<Uuid> {
        let plain = |s: &str| s.chars().filter(|c| !c.is_whitespace()).flat_map(char::to_lowercase).collect::<String>();
        let split = |s: &str| {
            let head = s.trim_end_matches(|c: char| c.is_ascii_digit()).to_string();
            let number = s[head.len()..].trim_start_matches('0').to_string();
            (head, number)
        };
        let typed = plain(typed);
        if typed.is_empty() {
            return vec![];
        }
        let names: Vec<(Uuid, String)> = self.fixtures.iter().map(|f| (f.id, plain(&f.name))).collect();
        let pick = |ok: &dyn Fn(&str) -> bool| names.iter().filter(|n| ok(&n.1)).map(|n| n.0).collect::<Vec<_>>();
        if typed.ends_with(|c: char| c.is_ascii_digit()) {
            let (head, number) = split(&typed);
            let same = |n: &str| Some(split(n)).is_some_and(|(h, x)| x == number && !x.is_empty() && h.starts_with(&head));
            let hits = pick(&|n| n == typed);
            let hits = if hits.is_empty() { pick(&same) } else { hits };
            if !hits.is_empty() {
                return hits;
            }
        }
        pick(&|n| n.starts_with(&typed))
    }
}
