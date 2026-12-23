//! Modifiers: quick changes to everything a cue, a frame of buttons or a
//! cuelist gives out, while it runs.

use crate::model::*;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use uuid::Uuid;

/// Named like Lightkey's OSC addresses.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Modifier {
    Speed,
    BeatMultiplier,
    TimeOffset,
    FadeTime,
    Dimmer,
    Hue,
    ColorTemperature,
    GreenSaturation,
    XfadeToColor,
    PanAngle,
    TiltAngle,
    Focus,
    ZoomAngle,
    IrisSize,
    FrostAmount,
    FogAmount,
}

/// Every modifier with its key and what people read.
pub const MODIFIERS: [(Modifier, &str, &str); 16] = [
    (Modifier::Speed, "speed", "Speed"),
    (Modifier::BeatMultiplier, "beatMultiplier", "Beats"),
    (Modifier::TimeOffset, "timeOffset", "Time offset"),
    (Modifier::FadeTime, "fadeTime", "Fade time"),
    (Modifier::Dimmer, "dimmer", "Dimmer"),
    (Modifier::Hue, "hue", "Hue"),
    (Modifier::ColorTemperature, "colorTemperature", "Warm or cold"),
    (Modifier::GreenSaturation, "greenSaturation", "Green"),
    (Modifier::XfadeToColor, "xfadeToColor", "White to colour"),
    (Modifier::PanAngle, "panAngle", "Pan"),
    (Modifier::TiltAngle, "tiltAngle", "Tilt"),
    (Modifier::Focus, "focus", "Focus"),
    (Modifier::ZoomAngle, "zoomAngle", "Zoom"),
    (Modifier::IrisSize, "irisSize", "Iris"),
    (Modifier::FrostAmount, "frostAmount", "Frost"),
    (Modifier::FogAmount, "fogAmount", "Fog"),
];

/// What the speed modifier can act on, with words people read. The keys are
/// also the names of the speeds a light has.
pub const SPEEDS: [(&str, &str); 13] = [
    ("sequenceSpeed", "Sequences"),
    ("effectSpeed", "Effects"),
    ("strobeSpeed", "Strobe"),
    ("shutterPulseSpeed", "Shutter pulses"),
    ("frostPulseSpeed", "Frost pulses"),
    ("goboRotationSpeed", "Gobo rotation"),
    ("goboShakeSpeed", "Gobo shake"),
    ("goboCycleSpeed", "Gobo wheel"),
    ("prismRotationSpeed", "Prism rotation"),
    ("rainbowSpeed", "Colour wheel"),
    ("vectorSpeed", "Movement speed"),
    ("infinitePanSpeed", "Endless pan"),
    ("infiniteTiltSpeed", "Endless tilt"),
];

impl Modifier {
    fn row(self) -> &'static (Modifier, &'static str, &'static str) {
        MODIFIERS.iter().find(|m| m.0 == self).unwrap_or(&MODIFIERS[0])
    }

    pub fn key(self) -> &'static str {
        self.row().1
    }

    pub fn label(self) -> &'static str {
        self.row().2
    }

    pub fn named(key: &str) -> Option<Modifier> {
        MODIFIERS.iter().find(|m| m.1 == key).map(|m| m.0)
    }

    /// Added to the value of the cue instead of multiplied with it.
    pub fn adds(self) -> bool {
        use Modifier::*;
        matches!(self, TimeOffset | Hue | ColorTemperature | GreenSaturation | PanAngle | TiltAngle)
    }

    /// The value that changes nothing.
    pub fn neutral(self) -> f64 {
        if self.adds() { 0.0 } else { 1.0 }
    }

    /// Ends of its slider.
    pub fn range(self) -> (f64, f64) {
        use Modifier::*;
        match self {
            BeatMultiplier => (1.0 / 12.0, 12.0),
            TimeOffset | GreenSaturation => (-1.0, 1.0),
            Hue => (0.0, 360.0),
            ColorTemperature => (-5000.0, 5000.0),
            PanAngle | TiltAngle => (-180.0, 180.0),
            XfadeToColor => (0.0, 1.0),
            _ => (0.0, 2.0),
        }
    }

    pub fn range_low(self) -> f64 {
        self.range().0
    }

    /// What somebody typed, in the unit it is shown in: "50" for half a
    /// dimmer, "1.5" for the speed, "/4" for beats four times as short.
    pub fn typed(self, text: &str) -> Option<f64> {
        use Modifier::*;
        let v = match text.strip_prefix('/') {
            Some(n) => 1.0 / n.parse::<f64>().ok().filter(|n| *n > 0.0)?,
            None => text.parse::<f64>().ok()?,
        };
        Some(self.limit(match self {
            Speed | BeatMultiplier | TimeOffset | Hue | PanAngle | TiltAngle | ColorTemperature => v,
            _ => v / 100.0,
        }))
    }

    /// The closest value it may have. Speeds and amounts go beyond the slider.
    pub fn limit(self, v: f64) -> f64 {
        let (lo, hi) = self.range();
        v.clamp(lo, if hi == 2.0 { 10.0 } else { hi })
    }

    /// Its place on the slider, 0..1. Beats go by the ratio.
    pub fn place(self, v: f64) -> f64 {
        let (lo, hi) = self.range();
        let x = if self == Modifier::BeatMultiplier { (v / lo).ln() / (hi / lo).ln() } else { (v - lo) / (hi - lo) };
        x.clamp(0.0, 1.0)
    }

    pub fn at(self, place: f64) -> f64 {
        let (lo, hi) = self.range();
        let x = place.clamp(0.0, 1.0);
        if self != Modifier::BeatMultiplier {
            return lo + (hi - lo) * x;
        }
        // Only what stays in time with the music.
        let v = lo * (hi / lo).powf(x);
        [2.0, 3.0, 4.0, 6.0, 8.0, 12.0].into_iter().flat_map(|n| [n, 1.0 / n]).fold(1.0, |best: f64, n| {
            if (n / v).ln().abs() < (best / v).ln().abs() { n } else { best }
        })
    }

    pub fn show(self, v: f64) -> String {
        use Modifier::*;
        match self {
            BeatMultiplier if v < 0.99 => format!("÷{:.0}", 1.0 / v),
            BeatMultiplier => format!("×{v:.0}"),
            Speed => format!("{v:.2}×"),
            TimeOffset => format!("{v:+.2}"),
            Hue => format!("{v:.0}°"),
            PanAngle | TiltAngle => format!("{v:+.0}°"),
            ColorTemperature => format!("{v:+.0} K"),
            GreenSaturation => format!("{:+.0} %", v * 100.0),
            _ => format!("{:.0} %", v * 100.0),
        }
    }
}

/// The modifiers of one cue, frame or cuelist.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Modifiers {
    /// What live values and MIDI controls refer to.
    pub id: Uuid,
    /// Those that have a slider, with the value they start at.
    pub values: BTreeMap<Modifier, f64>,
    /// Keys of [`SPEEDS`]; `None` is all.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub speeds: Option<BTreeSet<String>>,
}

impl Default for Modifiers {
    fn default() -> Self {
        Modifiers { id: Uuid::new_v4(), values: BTreeMap::new(), speeds: None }
    }
}

impl Modifiers {
    /// Nothing worth saving.
    pub fn is_empty(&self) -> bool {
        self.values.is_empty() && self.speeds.is_none()
    }

    /// The same for another cue.
    pub fn copy(&self) -> Modifiers {
        Modifiers { id: Uuid::new_v4(), ..self.clone() }
    }
}

impl Show {
    /// All that act on a cue: its own, its frame's, its cuelist's.
    pub fn modifiers_of(&self, cue: Uuid) -> impl Iterator<Item = &Modifiers> {
        self.cues.get(&cue).map(|c| &c.modifiers).into_iter().chain(self.pages.iter().flat_map(move |p| {
            p.frames.iter().filter(move |f| f.cues.contains(&cue)).map(|f| &f.modifiers)
                .chain(p.cuelist.contains(&cue).then_some(&p.modifiers))
        }))
    }

    pub fn modifiers_mut(&mut self, id: Uuid) -> Option<&mut Modifiers> {
        let Show { cues, pages, .. } = self;
        cues.values_mut().map(|c| &mut c.modifiers)
            .chain(pages.iter_mut().flat_map(|p| p.frames.iter_mut().map(|f| &mut f.modifiers).chain([&mut p.modifiers])))
            .find(|m| m.id == id)
    }

    /// Replaces the sliders of a cue, frame or cuelist.
    pub fn set_modifiers(&mut self, new: Modifiers) -> Result<(), String> {
        if new.values.iter().any(|(m, v)| !v.is_finite() || m.limit(*v) != *v) {
            return Err("a slider starts outside its range".into());
        }
        let old = self.modifiers_mut(new.id).ok_or("what this changes is gone")?;
        *old = new;
        self.check_bindings();
        Ok(())
    }

    pub fn all_modifiers(&self) -> impl Iterator<Item = &Modifiers> {
        self.cues.values().map(|c| &c.modifiers)
            .chain(self.pages.iter().flat_map(|p| p.frames.iter().map(|f| &f.modifiers).chain([&p.modifiers])))
    }
}

/// Everything that acts on one running cue, taken together.
#[derive(Clone, Debug, Default)]
pub struct Together {
    values: BTreeMap<Modifier, f64>,
    speeds: Vec<(f64, Option<BTreeSet<String>>)>,
}

impl Together {
    pub fn add(&mut self, m: Modifier, v: f64, speeds: &Option<BTreeSet<String>>) {
        if v == m.neutral() {
            return;
        }
        if m == Modifier::Speed {
            self.speeds.push((v, speeds.clone()));
            return;
        }
        let old = self.get(m);
        self.values.insert(m, if m.adds() { old + v } else { old * v });
    }

    pub fn get(&self, m: Modifier) -> f64 {
        self.values.get(&m).copied().unwrap_or(m.neutral())
    }

    /// `of` is a key of [`SPEEDS`].
    pub fn speed(&self, of: &str) -> f64 {
        self.speeds.iter().filter(|(_, s)| s.as_ref().is_none_or(|s| s.contains(of))).map(|s| s.0).product()
    }

    /// `beats` as set in a sequence or effect.
    pub fn beats(&self, beats: f64) -> f64 {
        match self.values.get(&Modifier::BeatMultiplier) {
            Some(m) => (beats * m).clamp(1.0 / 12.0, 12.0),
            None => beats,
        }
    }

    /// Changes the finished look of a cue.
    pub fn apply(&self, look: &mut Look) {
        if self.values.is_empty() && self.speeds.is_empty() {
            return;
        }
        for f in look.values_mut() {
            for props in std::iter::once(&mut f.all).chain(f.beams.values_mut()) {
                for (p, v) in props.iter_mut() {
                    self.value(p, v);
                }
            }
        }
    }

    fn value(&self, p: &Prop, v: &mut Value) {
        use Modifier::*;
        let (m, lo, hi) = match p {
            Prop::Color => {
                let hue = self.get(Hue);
                if let (Value::Rgb(c), true) = (v, hue != 0.0) {
                    *c = turn_hue(*c, hue / 360.0);
                }
                return;
            }
            Prop::Dimmer => (Dimmer, 0.0, 1.0),
            Prop::Pan => (PanAngle, f64::MIN, f64::MAX),
            Prop::Tilt => (TiltAngle, f64::MIN, f64::MAX),
            Prop::Focus => (Focus, 0.0, 1.0),
            Prop::Zoom => (ZoomAngle, 0.0, 360.0),
            Prop::Iris => (IrisSize, 0.0, 1.0),
            Prop::Frost => (FrostAmount, 0.0, 1.0),
            Prop::Fog => (FogAmount, 0.0, 1.0),
            Prop::ColorTemperature => (ColorTemperature, 1000.0, 20000.0),
            Prop::GreenSaturation => (GreenSaturation, -1.0, 1.0),
            Prop::XfadeToColor => (XfadeToColor, 0.0, 1.0),
            Prop::StrobeSpeed => {
                if let Value::Num(n) = v {
                    *n *= self.speed("strobeSpeed");
                }
                return;
            }
            Prop::Other(s) => {
                let key = s.trim_end_matches(|c: char| c.is_ascii_digit());
                if let (Value::Num(n), true) = (v, SPEEDS.iter().any(|s| s.0 == key)) {
                    *n *= self.speed(key);
                }
                return;
            }
            _ => return,
        };
        if let (Value::Num(n), Some(by)) = (v, self.values.get(&m)) {
            *n = if m.adds() { *n + by } else { *n * by }.clamp(lo, hi);
        }
    }
}

/// Turns a colour on the colour circle. Brightness and saturation stay.
fn turn_hue(c: [f64; 3], by: f64) -> [f64; 3] {
    let [h, s, b] = hsb(c);
    if s == 0.0 { c } else { crate::pattern::ColorModel::Hsb.rgb([(h + by).rem_euclid(1.0), s, b]) }
}

/// Hue, saturation and brightness, each 0..1.
pub fn hsb([r, g, b]: [f64; 3]) -> [f64; 3] {
    let (hi, lo) = (r.max(g).max(b), r.min(g).min(b));
    let d = hi - lo;
    if d <= 0.0 {
        return [0.0, 0.0, hi];
    }
    let sixths = if hi == r { (g - b) / d } else if hi == g { 2.0 + (b - r) / d } else { 4.0 + (r - g) / d };
    [(sixths / 6.0).rem_euclid(1.0), d / hi, hi]
}

/// The colour of white light at `kelvin`, brightest part at 1.
pub fn white(kelvin: f64) -> [f64; 3] {
    // Tanner Helland's fit of black body colours.
    let t = kelvin.clamp(1000.0, 40000.0) / 100.0;
    let r = if t <= 66.0 { 255.0 } else { 329.698727446 * (t - 60.0).powf(-0.1332047592) };
    let g = if t <= 66.0 { 99.4708025861 * t.ln() - 161.1195681661 } else { 288.1221695283 * (t - 60.0).powf(-0.0755148492) };
    let b = if t >= 66.0 { 255.0 } else if t <= 19.0 { 0.0 } else { 138.5177312231 * (t - 10.0).ln() - 305.0447927307 };
    let c = [r, g, b].map(|v: f64| v.clamp(0.0, 255.0));
    let top = c.iter().copied().fold(1.0, f64::max);
    c.map(|v| v / top)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hue_goes_round() {
        let near = |a: [f64; 3], b: [f64; 3]| assert!(a.iter().zip(b).all(|(a, b)| (a - b).abs() < 1e-9), "{a:?} {b:?}");
        near(turn_hue([1.0, 0.0, 0.0], 1.0 / 3.0), [0.0, 1.0, 0.0]);
        near(turn_hue([0.0, 0.0, 0.5], 1.0 / 3.0), [0.5, 0.0, 0.0]);
        near(turn_hue([0.2, 0.8, 0.5], 1.0), [0.2, 0.8, 0.5]);
        near(turn_hue([0.4; 3], 0.5), [0.4; 3]);
    }

    #[test]
    fn sliders_have_a_neutral_place() {
        for (m, key, _) in MODIFIERS {
            assert!((m.at(m.place(m.neutral())) - m.neutral()).abs() < 1e-9, "{key}");
            assert_eq!(serde_json::to_string(&m).unwrap(), format!("\"{key}\""));
        }
        assert_eq!(Modifier::BeatMultiplier.show(Modifier::BeatMultiplier.at(0.0)), "÷12");
        assert_eq!(Modifier::BeatMultiplier.at(0.64), 2.0);
    }

    #[test]
    fn white_goes_from_orange_to_blue() {
        let [warm, day, cold] = [2700.0, 6600.0, 12000.0].map(white);
        assert!(warm[0] == 1.0 && warm[2] < 0.5 && warm[1] > warm[2]);
        assert!(day.iter().all(|v| *v > 0.95), "{day:?}");
        assert!(cold[2] == 1.0 && cold[0] < 0.85);
    }
}
