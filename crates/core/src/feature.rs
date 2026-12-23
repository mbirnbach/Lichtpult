//! What a value is about, and what follows from it: values lights fall back
//! to, and fades that take another way for some lights or values.

use crate::{model::*, motion::Curve};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Feature {
    Dimmer,
    Shutter,
    Color,
    Position,
    Zoom,
    Focus,
    Iris,
    Frost,
    Fog,
    Gobo,
    Prism,
    /// Settings only this kind of light has.
    Own,
}

/// With the words for people.
pub const FEATURES: [(Feature, &str, &str); 12] = [
    (Feature::Dimmer, "dimmer", "Dimmer"), (Feature::Shutter, "shutter", "Shutter"), (Feature::Color, "color", "Colour"),
    (Feature::Position, "position", "Position"), (Feature::Zoom, "zoom", "Zoom"), (Feature::Focus, "focus", "Focus"),
    (Feature::Iris, "iris", "Iris"), (Feature::Frost, "frost", "Frost"), (Feature::Fog, "fog", "Fog"),
    (Feature::Gobo, "gobo", "Gobos"), (Feature::Prism, "prism", "Prism"),
    (Feature::Own, "own", "Programs and settings"),
];

impl Feature {
    pub fn of(p: &Prop) -> Option<Feature> {
        Some(match p {
            Prop::Dimmer => Feature::Dimmer,
            Prop::Shutter | Prop::StrobeSpeed => Feature::Shutter,
            Prop::Color | Prop::WarmWhite | Prop::CoolWhite | Prop::Amber | Prop::Lime | Prop::Ultraviolet
                | Prop::ColorTemperature | Prop::GreenSaturation | Prop::XfadeToColor | Prop::ColorWheel(_) => Feature::Color,
            Prop::Pan | Prop::Tilt => Feature::Position,
            Prop::Zoom => Feature::Zoom,
            Prop::Focus => Feature::Focus,
            Prop::Iris => Feature::Iris,
            Prop::Frost => Feature::Frost,
            Prop::Fog => Feature::Fog,
            Prop::Gobo(_) => Feature::Gobo,
            Prop::Other(s) if s.starts_with("gobo") => Feature::Gobo,
            Prop::Other(s) if s.starts_with("prism") => Feature::Prism,
            Prop::Other(s) if s.starts_with("rainbow") => Feature::Color,
            Prop::Other(s) if s.starts_with("shutter") => Feature::Shutter,
            Prop::Other(s) if s.starts_with("frost") => Feature::Frost,
            Prop::Other(s) if s.starts_with("infinite") || s == "speedMode" || s == "vectorSpeed" => Feature::Position,
            p if crate::extra::setting_of(p).is_some() => Feature::Own,
            Prop::Other(_) => return None,
        })
    }
}

/// Another way to fade for some values or lights. Naming none means all.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct FadePart {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub features: Vec<Feature>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub lights: Vec<Uuid>,
    pub curve: Curve,
}

impl FadePart {
    fn fits(&self, light: Uuid, p: &Prop) -> bool {
        (self.lights.is_empty() || self.lights.contains(&light))
            && (self.features.is_empty() || Feature::of(p).is_some_and(|f| self.features.contains(&f)))
    }
}

/// How a fade runs, 0..1 over 0..1. Straight where nothing else is said.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Curves {
    pub all: Option<Curve>,
    /// The first that fits counts.
    pub parts: Vec<FadePart>,
}

impl Curves {
    pub fn new(all: &Option<Curve>, parts: &[FadePart]) -> Curves {
        Curves { all: all.clone(), parts: parts.to_vec() }
    }

    pub fn overall(&self, x: f64) -> f64 {
        self.all.as_ref().map_or(x, |c| c.once(x))
    }

    pub fn at(&self, light: Uuid, p: &Prop, x: f64) -> f64 {
        self.parts.iter().find(|f| f.fits(light, p)).map_or_else(|| self.overall(x), |f| f.curve.once(x))
    }

    pub fn check(&self) -> Result<(), String> {
        self.all.iter().chain(self.parts.iter().map(|p| &p.curve)).try_for_each(Curve::check_fade)
    }
}

impl Cue {
    pub fn fading_in(&self) -> Curves {
        Curves::new(&self.fade_in_curve, &self.fade_in_parts)
    }

    pub fn fading_out(&self) -> Curves {
        Curves::new(&self.fade_out_curve, &self.fade_out_parts)
    }
}

fn about(p: &Prop, features: &[Feature]) -> bool {
    features.is_empty() || Feature::of(p).is_some_and(|f| features.contains(&f))
}

/// The part of a light's values that is about these features; all if none are named.
pub fn part(look: &FixtureLook, features: &[Feature]) -> FixtureLook {
    let some = |p: &Props| -> Props { p.iter().filter(|(p, _)| about(p, features)).map(|(p, v)| (p.clone(), v.clone())).collect() };
    FixtureLook {
        all: some(&look.all),
        beams: look.beams.iter().map(|(b, p)| (*b, some(p))).filter(|b| !b.1.is_empty()).collect(),
    }
}

impl FixtureLook {
    pub fn is_empty(&self) -> bool {
        self.all.is_empty() && self.beams.values().all(|b| b.is_empty())
    }
}

impl Show {
    /// Lights do this whenever nothing else tells them what to do.
    pub fn set_defaults(&mut self, look: &Look, features: &[Feature]) -> Result<usize, String> {
        let mut n = 0;
        for (id, new) in look {
            let new = part(new, features);
            if new.is_empty() || !self.fixtures.iter().any(|f| f.id == *id) {
                continue;
            }
            let old = self.defaults.entry(*id).or_default();
            let named: Vec<Prop> = new.all.keys().chain(new.beams.values().flat_map(|b| b.keys())).cloned().collect();
            old.all.retain(|p, _| !named.contains(p));
            old.beams.values_mut().for_each(|b| b.retain(|p, _| !named.contains(p)));
            old.beams.retain(|_, b| !b.is_empty());
            old.all.extend(new.all);
            for (b, props) in new.beams {
                old.beams.entry(b).or_default().extend(props);
            }
            n += 1;
        }
        if n == 0 { Err("set the lights by hand first".into()) } else { Ok(n) }
    }

    /// Back to what a light does out of the box.
    pub fn reset_defaults(&mut self, lights: &[Uuid], features: &[Feature]) -> Result<usize, String> {
        let mut n = 0;
        for id in lights {
            let Some(old) = self.defaults.get_mut(id).filter(|o| !part(o, features).is_empty()) else { continue };
            old.all.retain(|p, _| !about(p, features));
            old.beams.values_mut().for_each(|b| b.retain(|p, _| !about(p, features)));
            old.beams.retain(|_, b| !b.is_empty());
            n += 1;
        }
        self.defaults.retain(|_, l| !l.is_empty());
        if n == 0 { Err("these lights have no default values of their own".into()) } else { Ok(n) }
    }
}
