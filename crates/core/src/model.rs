//! The show model. Looks hold *logical* values (degrees, 0..1, RGB, Hz), never
//! raw DMX, so a show survives swapping a fixture for a different one.

use crate::{motion::{Curve, Path}, pattern::{ColorModel, Pattern}};
use crate::modify::Modifiers;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use uuid::Uuid;

/// A controllable property. Serialised as a string, so it can be a JSON key
/// and so scripts, OSC and AI clients can all use the same names.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(into = "String", from = "String")]
pub enum Prop {
    Dimmer,
    Color,
    WarmWhite,
    CoolWhite,
    Amber,
    Lime,
    Ultraviolet,
    /// Of white light, in Kelvin.
    ColorTemperature,
    /// From -1, no green, to 1.
    GreenSaturation,
    /// From 0, pure white, to 1, the full colour.
    XfadeToColor,
    /// Degrees from the centre of the pan range.
    Pan,
    /// Degrees from the centre of the tilt range.
    Tilt,
    /// Beam angle in degrees.
    Zoom,
    Focus,
    Iris,
    Frost,
    Fog,
    Shutter,
    /// Hz.
    StrobeSpeed,
    ColorWheel(u8),
    Gobo(u8),
    Other(String),
}

impl From<Prop> for String {
    fn from(p: Prop) -> String {
        use Prop::*;
        match p {
            Dimmer => "dimmer",
            Color => "color",
            WarmWhite => "warmWhite",
            CoolWhite => "coolWhite",
            Amber => "amber",
            Lime => "lime",
            Ultraviolet => "ultraviolet",
            ColorTemperature => "colorTemperature",
            GreenSaturation => "greenSaturation",
            XfadeToColor => "xfadeToColor",
            Pan => "pan",
            Tilt => "tilt",
            Zoom => "zoom",
            Focus => "focus",
            Iris => "iris",
            Frost => "frost",
            Fog => "fog",
            Shutter => "shutter",
            StrobeSpeed => "strobeSpeed",
            ColorWheel(n) => return format!("colorWheel{}", n + 1),
            Gobo(n) => return format!("gobo{}", n + 1),
            Other(s) => return s,
        }
        .into()
    }
}

impl From<String> for Prop {
    fn from(s: String) -> Prop {
        use Prop::*;
        let wheel = |prefix: &str| {
            s.strip_prefix(prefix)
                .and_then(|n| n.parse::<u8>().ok())
                .and_then(|n| n.checked_sub(1))
        };
        match s.as_str() {
            "dimmer" => Dimmer,
            "color" => Color,
            "warmWhite" => WarmWhite,
            "coolWhite" => CoolWhite,
            "amber" => Amber,
            "lime" => Lime,
            "ultraviolet" => Ultraviolet,
            "colorTemperature" => ColorTemperature,
            "greenSaturation" => GreenSaturation,
            "xfadeToColor" => XfadeToColor,
            "pan" => Pan,
            "tilt" => Tilt,
            "zoom" => Zoom,
            "focus" => Focus,
            "iris" => Iris,
            "frost" => Frost,
            "fog" => Fog,
            "shutter" => Shutter,
            "strobeSpeed" => StrobeSpeed,
            _ => {
                if let Some(n) = wheel("colorWheel") {
                    ColorWheel(n)
                } else if let Some(n) = wheel("gobo") {
                    Gobo(n)
                } else {
                    Other(s)
                }
            }
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Value {
    Num(f64),
    Rgb([f64; 3]),
    /// A named state such as a gobo id or shutter mode. Not fadeable.
    State(String),
}

impl Value {
    pub fn num(&self) -> Option<f64> {
        match self {
            Value::Num(n) => Some(*n),
            _ => None,
        }
    }

    /// Fades between values. Discrete values switch at the halfway point.
    pub fn lerp(a: &Value, b: &Value, t: f64) -> Value {
        match (a, b) {
            (Value::Num(a), Value::Num(b)) => Value::Num(a + (b - a) * t),
            (Value::Rgb(a), Value::Rgb(b)) => {
                Value::Rgb(std::array::from_fn(|i| a[i] + (b[i] - a[i]) * t))
            }
            _ => if t < 0.5 { a.clone() } else { b.clone() },
        }
    }
}

pub type Props = BTreeMap<Prop, Value>;

/// Values for one fixture. Per-beam values win over whole-fixture ones.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct FixtureLook {
    pub all: Props,
    pub beams: BTreeMap<u16, Props>,
}

impl FixtureLook {
    pub fn get(&self, beam: u16, prop: &Prop) -> Option<&Value> {
        self.beams
            .get(&beam)
            .and_then(|b| b.get(prop))
            .or_else(|| self.all.get(prop))
    }

    /// Every property this look defines for a beam.
    pub fn props(&self, beam: u16) -> BTreeSet<&Prop> {
        let beam = self.beams.get(&beam).into_iter().flat_map(|b| b.keys());
        self.all.keys().chain(beam).collect()
    }
}

/// A partial state: only what is defined takes part in the output.
pub type Look = BTreeMap<Uuid, FixtureLook>;

// ---- fixtures ------------------------------------------------------------

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Function {
    Dimmer,
    DimmerFine,
    /// Component name, e.g. "Red" or "CoolWhite".
    Color(String),
    /// Its ranges are in Kelvin.
    ColorTemperature,
    GreenSaturation,
    XfadeToColor,
    Pan,
    PanFine,
    Tilt,
    TiltFine,
    Zoom,
    ZoomFine,
    Focus,
    FocusFine,
    Iris,
    IrisFine,
    Frost,
    Fog,
    Shutter,
    ColorWheel(u8),
    Gobo(u8),
    GoboRotation(u8),
    GoboAngle(u8),
    /// Shakes whatever gobo is in, on a channel apart from the wheel.
    GoboShake(u8),
    Prism(u8),
    PrismRotation(u8),
    PrismAngle(u8),
    InfinitePan,
    InfiniteTilt,
    MoveSpeed,
    /// A setting by a name of its own, such as a built-in program. The first
    /// range is where it rests. Then come choices by their names, which can be
    /// more or less if they have a physical span, or one slider without a name.
    Extra(String),
    /// What the light can be told for a few seconds. The first range is where
    /// the channel rests, the others are commands; their physical span is the
    /// time to hold them in seconds.
    Command,
    /// Known to exist but not driven yet; parked at its first DMX range.
    Unsupported(String),
}

/// A DMX value range and what it means. `from` may exceed `to`.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct DmxRange {
    pub from: u8,
    pub to: u8,
    /// State selected by this range: shutter mode, gobo id, or wheel colour
    /// as "#rrggbb" ("#rrggbb/#rrggbb" for a split position). "shake:x" is
    /// gobo x shaking; "rainbowCW" and "cycleCW" turn a whole colour or gobo
    /// wheel, "CCW" the other way.
    pub state: Option<String>,
    /// Physical value at `from` and `to`, e.g. zoom degrees or Hz.
    pub physical: Option<(f64, f64)>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Channel {
    /// Zero-based offset within the fixture (or within the pixel).
    pub offset: u16,
    pub function: Function,
    /// Beams it affects; empty means all.
    #[serde(default)]
    pub beams: Vec<u16>,
    pub ranges: Vec<DmxRange>,
    /// It has this job only then, instead of those it has always.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub when: Option<When>,
}

/// While a setting of the light is one of these choices, such as a program
/// that makes the dimmer its speed.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct When {
    pub setting: String,
    pub choices: Vec<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Mode {
    pub name: Option<String>,
    pub footprint: u16,
    pub channels: Vec<Channel>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Profile {
    pub id: Uuid,
    pub manufacturer: String,
    pub name: String,
    pub comments: Option<String>,
    /// Total travel in degrees; 0 for static fixtures.
    pub pan_range: f64,
    pub tilt_range: f64,
    /// The channel layout repeats for every pixel (LED strips, matrices).
    pub per_pixel: bool,
    /// Beams per row if they form several rows; else 0.
    #[serde(default)]
    pub columns: u16,
    /// Beams per ring from the middle outwards, for round lamps whose beams
    /// can differ.
    #[serde(default)]
    pub rings: Vec<u16>,
    pub modes: Vec<Mode>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Fixture {
    pub id: Uuid,
    pub name: String,
    pub profile: Uuid,
    pub mode: usize,
    pub universe: u16,
    /// Zero-based. Displayed one-based.
    pub address: u16,
    pub pixels: u16,
    /// Pixels per row of a matrix; 0 for a single row.
    #[serde(default)]
    pub columns: u16,
    pub ignores_master: bool,
    /// Out of use for now: all its channels are 0.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub disabled: bool,
    /// A smart light instead of one with a DMX address.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hue: Option<crate::smart::Hue>,
    pub pan_limits: (Option<f64>, Option<f64>),
    pub tilt_limits: (Option<f64>, Option<f64>),
    pub placement: Option<Placement>,
}

/// Where a fixture is. `x`/`y` are plan units with y up. Imported shows have
/// no height, so `height_m` stays `None` until someone measures it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Placement {
    pub x: f64,
    pub y: f64,
    pub height_m: Option<f64>,
    /// Where the fixture points at pan 0: 0 = +x, counter-clockwise, degrees.
    pub home_deg: f64,
    pub rotation_deg: f64,
    pub pan_inverted: bool,
    /// Size on the plan, before rotation.
    #[serde(default)]
    pub size: (f64, f64),
    /// The line an LED strip follows, from its first pixel to its last.
    #[serde(default)]
    pub line: Vec<(f64, f64)>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Universe {
    pub number: u16,
    pub label: String,
    pub refresh_hz: f64,
    pub priority: u8,
}

// ---- playback content ----------------------------------------------------

/// A looping change of one property across fixtures.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Effect {
    pub fixtures: Vec<EffectFixture>,
    /// Length of one round.
    pub length: EffectLength,
    pub shape: EffectShape,
    /// Draw a new random order at every start.
    #[serde(default)]
    pub shuffle: bool,
    /// Where the places in `fixtures` came from, if chosen here.
    #[serde(default)]
    pub order: Option<crate::effect::Order>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct EffectFixture {
    pub id: Uuid,
    /// The beams that act as one pixel; empty means the whole fixture.
    #[serde(default)]
    pub beams: Vec<u16>,
    /// Place in the running order; the time offset counts in these.
    pub index: f64,
    /// On the side whose pan or tilt is mirrored.
    pub mirrored: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum EffectLength {
    /// From the moment the cue starts.
    Seconds(f64),
    /// On the shared beat grid.
    Beats(f64),
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum EffectShape {
    /// 0..1 for dimmer, iris, focus and frost.
    Level { prop: Prop, curve: Curve, shift: f64 },
    /// 0..1 across the whole pan and tilt range. `shift` is in rounds per index.
    Position { pan: (Curve, f64), tilt: (Curve, f64), mirror_pan: bool, mirror_tilt: bool },
    Path { path: Path, shift: f64, pan_offset: f64, tilt_offset: f64, mirror_pan: bool, mirror_tilt: bool },
    /// Levels or colours moving over the pixels. `phase` is in rounds.
    Pattern { prop: Prop, values: Vec<Value>, pattern: Pattern, phase: f64 },
    /// `shift` is in rounds per index, one per component.
    ColorCurve { model: ColorModel, curves: [(Curve, f64); 3] },
    /// A standing gradient. Stops are (index, value), sorted.
    Gradient { prop: Prop, stops: Vec<(f64, Value)> },
    /// Kept from an import, but not played.
    Unknown { class: i64, property: String, params: serde_json::Value },
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Step {
    pub preset: Uuid,
    /// `None` uses the sequence default.
    pub hold: Option<f64>,
    pub fade: Option<f64>,
    pub beats: f64,
    /// For a step with its own `fade`; `None` fades like the sequence.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fade_curve: Option<crate::motion::Curve>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Sequence {
    pub steps: Vec<Step>,
    pub hold: f64,
    pub fade: f64,
    /// Multiplies hold and fade times, so larger is slower.
    pub time_scale: f64,
    /// Beats per step unit; `None` runs on the clock.
    pub beat_multiplier: Option<f64>,
    /// 0 repeats forever.
    pub repeat: u32,
    pub reversed: bool,
    pub autoreverse: bool,
    pub random: bool,
    pub freeze_at_end: bool,
    /// Pan and tilt follow one curve through all steps instead of holding.
    pub smooth_moves: bool,
    /// With `smooth_moves`: steps are reached by distance, not by their times.
    pub even_speed: bool,
    /// How steps fade into each other, from 0 to 1; `None` is straight.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fade_curve: Option<crate::motion::Curve>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub fade_parts: Vec<crate::feature::FadePart>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum PresetBody {
    Look { look: Look, effects: Vec<Effect> },
    Sequence(Sequence),
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Preset {
    pub name: String,
    pub body: PresetBody,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum PaletteNode {
    Group { name: String, exclusive: bool, children: Vec<PaletteNode> },
    Preset(Uuid),
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Cue {
    pub id: Uuid,
    pub name: String,
    pub presets: Vec<Uuid>,
    pub fade_in: f64,
    pub fade_out: f64,
    /// Progress of the fade from 0 to 1, also for fading out; `None` is straight.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fade_in_curve: Option<crate::motion::Curve>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fade_out_curve: Option<crate::motion::Curve>,
    /// Other curves for some lights or values.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub fade_in_parts: Vec<crate::feature::FadePart>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub fade_out_parts: Vec<crate::feature::FadePart>,
    pub hold: Option<f64>,
    /// Page, then frame or cuelist, then button. Compared in that order.
    pub priority: [i32; 3],
    /// Cues sharing a group replace each other with a crossfade.
    pub group: Option<u32>,
    pub flash: bool,
    /// One cue of the group is always on: it can be replaced, not switched off.
    pub sticky: bool,
    pub level: f64,
    /// The time code at which a cuelist goes there, in seconds.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub at: Option<f64>,
    /// A cuelist passes over it.
    #[serde(default)]
    pub skip: bool,
    /// Goes on when the show is opened.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub startup: bool,
    /// Lit for a moment before the show is closed, to leave lights in place.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub shutdown: bool,
    /// Cannot be switched while the app is locked.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub guarded: bool,
    #[serde(default, skip_serializing_if = "Modifiers::is_empty")]
    pub modifiers: Modifiers,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Page {
    pub name: String,
    /// All cues with a button, framed or not.
    pub cues: Vec<Uuid>,
    pub frames: Vec<Frame>,
    /// Where the buttons are, one per entry in `cues`.
    pub buttons: Vec<Button>,
    /// Seconds to fade when switching to this page.
    pub fade: f64,
    /// Cuelist order, if the page has a cuelist.
    pub cuelist: Vec<Uuid>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub groups: Vec<crate::list::CueGroup>,
    /// The cuelist starts again after its last cue.
    #[serde(default)]
    pub loops: bool,
    /// Goes into the priority of cues added later.
    #[serde(default = "middle")]
    pub priority: i32,
    /// They act on the cuelist.
    #[serde(default, skip_serializing_if = "Modifiers::is_empty")]
    pub modifiers: Modifiers,
}

fn middle() -> i32 {
    5
}

/// A named group of buttons on a page.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Frame {
    pub name: String,
    pub cues: Vec<Uuid>,
    /// x, y, width, height on the page, y down.
    pub rect: [f64; 4],
    #[serde(default = "middle")]
    pub priority: i32,
    #[serde(default, skip_serializing_if = "Modifiers::is_empty")]
    pub modifiers: Modifiers,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Button {
    pub cue: Uuid,
    pub rect: [f64; 4],
    /// Sets the cue's level instead of switching it.
    pub fader: bool,
    pub vertical: bool,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Show {
    pub name: String,
    pub universes: Vec<Universe>,
    pub profiles: BTreeMap<Uuid, Profile>,
    pub fixtures: Vec<Fixture>,
    pub defaults: Look,
    pub presets: BTreeMap<Uuid, Preset>,
    pub palette: Vec<PaletteNode>,
    pub cues: BTreeMap<Uuid, Cue>,
    pub pages: Vec<Page>,
    #[serde(default)]
    pub midi: Vec<crate::midi::Binding>,
    /// Several sets of jobs for the same controls, one of them at a time. None
    /// as long as one is enough.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub midi_sets: Vec<String>,
    /// The one the show begins with.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub midi_set: String,
    /// Cues that get no clip for Ableton Live.
    #[serde(default, skip_serializing_if = "std::collections::BTreeSet::is_empty")]
    pub no_clips: std::collections::BTreeSet<Uuid>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub keys: Vec<crate::midi::Shortcut>,
    /// Take the tempo from MIDI clock.
    #[serde(default)]
    pub midi_clock: bool,
    /// Cuelists follow MIDI time code.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub timecode: bool,
    /// Follow the tempo and beat of music programs over Ableton Link.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub link: bool,
    /// Start and stop the cuelist when they do.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub link_start: bool,
    /// Listen to VirtualDJ and others that speak OS2L.
    #[serde(default, skip_serializing_if = "Os2lFrom::is_nobody")]
    pub os2l: Os2lFrom,
    /// Messages to other programs and devices.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub midi_out: Vec<crate::midi::Sending>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub groups: Vec<crate::several::LightGroup>,
    /// Colours for quick use, with everything that goes into them.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub favorites: Vec<Props>,
    /// Effects kept for reuse.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub templates: Vec<crate::reuse::Template>,
    #[serde(default, skip_serializing_if = "crate::extra::Lamps::usual")]
    pub lamps: crate::extra::Lamps,
    /// What stands and hangs around the lights, from back to front.
    #[serde(default)]
    pub stage: Vec<crate::stage::StageObject>,
    /// How many plan units a metre has, if a plan with real sizes said so.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub metre: Option<f64>,
}

/// Whose OS2L messages count.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Os2lFrom {
    #[default]
    Nobody,
    /// Programs on this computer.
    Here,
    Network,
}

impl Os2lFrom {
    fn is_nobody(&self) -> bool {
        *self == Os2lFrom::Nobody
    }
}

impl Show {
    pub fn mode(&self, f: &Fixture) -> Option<(&Profile, &Mode)> {
        let p = self.profiles.get(&f.profile)?;
        Some((p, p.modes.get(f.mode)?))
    }

    /// DMX channels the fixture occupies.
    pub fn footprint(&self, f: &Fixture) -> u16 {
        self.mode(f).map_or(0, |(p, m)| {
            if p.per_pixel { m.footprint.saturating_mul(f.pixels) } else { m.footprint }
        })
    }

    /// Independently addressable beams.
    pub fn beam_count(&self, f: &Fixture) -> u16 {
        self.mode(f).map_or(1, |(p, m)| {
            if p.per_pixel {
                f.pixels.max(1)
            } else {
                let max = m.channels.iter().flat_map(|c| c.beams.iter()).max();
                max.map_or(1, |b| b.saturating_add(1))
            }
        })
    }

    /// Sets of beams that share channels and so can only change together, in
    /// order of their first beam.
    pub fn pixels(&self, f: &Fixture) -> Vec<Vec<u16>> {
        match self.mode(f) {
            Some((p, _)) if p.per_pixel => (0..f.pixels).map(|b| vec![b]).collect(),
            Some((_, m)) => {
                let set: BTreeSet<_> = m.channels.iter().map(|c| c.beams.clone()).filter(|b| !b.is_empty()).collect();
                set.into_iter().collect()
            }
            None => vec![],
        }
    }

    /// Where a beam is on the plan. `None` until the fixture is placed.
    pub fn beam_position(&self, f: &Fixture, beam: u16) -> Option<(f64, f64)> {
        let p = f.placement.as_ref()?;
        let count = self.beam_count(f).max(1);
        let part = |i: u16, n: u16| (i as f64 + 0.5) / n.max(1) as f64;
        if p.line.len() > 1 && f.columns == 0 {
            let len = |a: (f64, f64), b: (f64, f64)| (b.0 - a.0).hypot(b.1 - a.1);
            let total: f64 = p.line.windows(2).map(|w| len(w[0], w[1])).sum();
            let mut left = part(beam, count) * total;
            for w in p.line.windows(2) {
                let l = len(w[0], w[1]);
                if left <= l && l > 0.0 {
                    let t = left / l;
                    return Some((w[0].0 + (w[1].0 - w[0].0) * t, w[0].1 + (w[1].1 - w[0].1) * t));
                }
                left -= l;
            }
            return p.line.last().copied();
        }
        let rings = self.profiles.get(&f.profile).map(|p| p.rings.as_slice()).unwrap_or_default();
        let (dx, dy) = if f.columns > 0 {
            let rows = count.div_ceil(f.columns);
            ((part(beam % f.columns, f.columns) - 0.5) * p.size.0, (0.5 - part(beam / f.columns, rows)) * p.size.1)
        } else if !rings.is_empty() {
            let outer = rings.iter().rposition(|n| *n > 0).unwrap_or(0).max(1);
            let mut first = 0;
            let ring = rings.iter().position(|n| {
                first += n;
                beam < first
            });
            let Some(ring) = ring else { return Some((p.x, p.y)) };
            // Rings start at the top and run clockwise.
            let turn = (beam + rings[ring] - first) as f64 / rings[ring] as f64 * std::f64::consts::TAU;
            let r = ring as f64 / (outer as f64 + 0.5) / 2.0;
            (turn.sin() * r * p.size.0, turn.cos() * r * p.size.1)
        } else if count > 1 {
            ((part(beam, count) - 0.5) * p.size.0, 0.0)
        } else {
            (0.0, 0.0)
        };
        let (s, c) = p.rotation_deg.to_radians().sin_cos();
        Some((p.x + dx * c - dy * s, p.y + dx * s + dy * c))
    }

    /// Patch mistakes worth telling the user about.
    pub fn patch_problems(&self) -> Vec<String> {
        let mut out = vec![];
        let mut spans: Vec<(u16, u32, u32, &Fixture)> = vec![];
        for f in &self.fixtures {
            if self.mode(f).is_none() {
                out.push(format!("{}: fixture profile or mode is missing", f.name));
                continue;
            }
            let end = f.address as u32 + self.footprint(f) as u32;
            if end > 512 {
                out.push(format!("{}: runs past channel 512 (ends at {end})", f.name));
            }
            spans.push((f.universe, f.address as u32, end, f));
        }
        for (i, a) in spans.iter().enumerate() {
            for b in &spans[i + 1..] {
                // Same profile, mode and address is a deliberate double patch.
                let twin = a.1 == b.1 && a.3.profile == b.3.profile && a.3.mode == b.3.mode;
                if a.0 == b.0 && a.1 < b.2 && b.1 < a.2 && !twin {
                    out.push(format!("{} and {} overlap in universe {}", a.3.name, b.3.name, a.0));
                }
            }
        }
        out
    }
}
