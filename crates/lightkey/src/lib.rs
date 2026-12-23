//! Imports Lightkey projects (`.lightkeyproj`).
//!
//! Written by looking at saved project files and the public user guide. See
//! docs/lightkey-format.md for what is known and what is inferred.

mod archive;
mod picture;

use archive::{number, Archive, Node};
use lichtpult_core::{effect::{By, Order, Start}, extra, feature::{Curves, FadePart, Feature}, list::CueGroup, midi::{Action, Binding, Choice, Control, How, Message, Pick, Shortcut, DMX_INPUT, LIVE_TRIGGERS}, modify::SPEEDS, motion::{Curve, Path, PathKind}, pattern::{ColorModel, Pattern}, reuse::Template, stage::{Picture, StageObject, Thing}, *};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use serde_json::Value as J;
use uuid::Uuid;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("not a readable Lightkey project: {0}")]
    Format(String),
}

pub struct Import {
    pub show: Show,
    pub app_version: Option<String>,
    /// Everything that was dropped or only partly understood.
    pub warnings: Vec<String>,
}

/// Nesting limit, so a damaged file with a reference cycle cannot recurse forever.
const MAX_DEPTH: usize = 32;

pub fn import(name: &str, bytes: &[u8]) -> Result<Import, Error> {
    let archive = Archive::parse(bytes).map_err(Error::Format)?;
    if archive.top("universes").is_none() || archive.top("fixtureProfiles").is_none() {
        return Err(Error::Format("no fixtures or universes section".into()));
    }
    let mut r = Reader { show: Show { name: name.into(), ..Show::default() }, warn: BTreeMap::new(), groups: 0, paths: HashMap::new(), sets: vec![] };
    r.profiles(&archive);
    r.universes(&archive);
    r.placements(&archive);
    r.stored(&archive);
    r.favorites(&archive);
    r.paths(&archive);
    if let Some(d) = archive.top("defaultsPreset") {
        r.show.defaults = r.store(d).0;
    }
    r.templates(&archive);
    if let Some(root) = archive.top("rootPresetGroup") {
        r.show.palette = r.palette(root, 0);
    }
    r.pages(&archive);
    r.bindings(&archive);
    Ok(Import {
        show: r.show,
        app_version: archive.top("appVersion").and_then(|v| v.str()).map(str::to_string),
        warnings: r.warn.into_iter()
            .map(|(m, n)| if n > 1 { format!("{m} ({n}x)") } else { m })
            .collect(),
    })
}

struct Reader {
    show: Show,
    warn: BTreeMap<String, usize>,
    groups: u32,
    /// Movement paths by identifier.
    paths: HashMap<String, Path>,
    /// MIDI configurations and the names of their control sets here.
    sets: Vec<(Uuid, String)>,
}

fn text(n: Node, key: &str) -> String {
    n.get(key).and_then(Node::str).unwrap_or("").to_string()
}
fn num(n: Node, key: &str) -> f64 {
    n.get(key).and_then(Node::f64).unwrap_or(0.0)
}
fn int(n: Node, key: &str) -> i64 {
    n.get(key).and_then(Node::i64).unwrap_or(0)
}
fn flag(n: Node, key: &str) -> bool {
    n.get(key).and_then(Node::bool).unwrap_or(false)
}
fn id(n: Node, key: &str) -> Option<Uuid> {
    n.get(key)?.uuid()
}
/// Negative durations mean "use the default".
fn duration(n: Node, key: &str) -> Option<f64> {
    n.get(key).and_then(Node::f64).filter(|v| *v >= 0.0)
}

/// Colours are packed as 0xRRRRGGGGBBBB.
fn unpack_rgb(v: u64) -> [f64; 3] {
    [32, 16, 0].map(|s| ((v >> s) & 0xffff) as f64 / 65535.0)
}

impl Reader {
    fn warn(&mut self, m: impl Into<String>) {
        *self.warn.entry(m.into()).or_default() += 1;
    }

    fn profiles(&mut self, a: &Archive) {
        for p in a.top("fixtureProfiles").map(Node::list).unwrap_or_default() {
            let Some(pid) = id(p, "UUID") else { continue };
            let name = text(p, "name");
            let modes = p.get("personalities").map(Node::list).unwrap_or_default().into_iter()
                .map(|m| Mode {
                    name: m.get("customName").and_then(Node::str).map(str::to_string),
                    footprint: int(m, "footprint").clamp(0, 512) as u16,
                    channels: self.channels(&name, m),
                })
                .collect();
            self.show.profiles.insert(pid, Profile {
                id: pid,
                manufacturer: text(p, "manufacturer"),
                name,
                comments: p.get("comments").and_then(Node::str).map(str::to_string),
                pan_range: num(p, "panRange"),
                tilt_range: num(p, "tiltRange"),
                per_pixel: flag(p, "flexible"),
                columns: 0,
                rings: p.get("beamLayout").and_then(|l| l.get("beamsByRing")).map(Node::list).unwrap_or_default()
                    .into_iter().filter_map(Node::f64).map(|n| n.clamp(0.0, 512.0) as u16).collect(),
                modes,
            });
        }
    }

    fn channels(&mut self, profile: &str, mode: Node) -> Vec<Channel> {
        let mut out = vec![];
        for c in mode.get("capabilities").map(Node::list).unwrap_or_default() {
            let kind = c.class().trim_start_matches("LX").trim_end_matches("Capability");
            if c.get("condition").is_some() {
                self.warn(format!("{profile}: conditional {kind} channel ignored"));
                continue;
            }
            let settings = c.get("settings").map(Node::list).unwrap_or_default();
            let params = |s: Node| -> HashMap<String, f64> {
                s.get("params").map(Node::entries).unwrap_or_default().into_iter()
                    .filter_map(|(k, v)| Some((k, v.f64()?)))
                    .collect()
            };
            let function = match kind {
                "Intensity" => Function::Dimmer,
                "IntensityFine" => Function::DimmerFine,
                "ColorComponent" => Function::Color(
                    settings.first()
                        .and_then(|s| s.get("params")?.entry("componentName")?.str())
                        .unwrap_or("").to_string(),
                ),
                "Pan" => Function::Pan,
                "PanFine" => Function::PanFine,
                "Tilt" => Function::Tilt,
                "TiltFine" => Function::TiltFine,
                "Zoom" => Function::Zoom,
                "ZoomFine" => Function::ZoomFine,
                "Focus" => Function::Focus,
                "FocusFine" => Function::FocusFine,
                "Iris" => Function::Iris,
                "IrisFine" => Function::IrisFine,
                "Frost" => Function::Frost,
                "Fog" => Function::Fog,
                "ColorTemperature" => Function::ColorTemperature,
                "GreenSaturation" => Function::GreenSaturation,
                "XfadeToColor" => Function::XfadeToColor,
                "ShutterStrobe" => Function::Shutter,
                "ColorWheel" => Function::ColorWheel(int(c, "colorWheelIndex").clamp(0, 9) as u8),
                "GoboRotation" => Function::GoboRotation(int(c, "goboWheelIndex").clamp(0, 9) as u8),
                "GoboAngle" => Function::GoboAngle(int(c, "goboWheelIndex").clamp(0, 9) as u8),
                "Prism" => Function::Prism(int(c, "prismWheelIndex").clamp(0, 9) as u8),
                "PrismRotation" => Function::PrismRotation(int(c, "prismWheelIndex").clamp(0, 9) as u8),
                "PrismAngle" => Function::PrismAngle(int(c, "prismWheelIndex").clamp(0, 9) as u8),
                "InfinitePan" => Function::InfinitePan,
                "InfiniteTilt" => Function::InfiniteTilt,
                "PanTiltSpeed" => Function::MoveSpeed,
                "Gobo" => Function::Gobo(int(c, "goboWheelIndex").clamp(0, 9) as u8),
                "GoboShake" => Function::GoboShake(int(c, "goboWheelIndex").clamp(0, 9) as u8),
                "Lamp" => Function::Command,
                // Only seen as one range without a name.
                "ColorFilter" => Function::Extra("Colour filter".into()),
                // Properties people named themselves.
                _ if !text(c, "customName").trim().is_empty() => Function::Extra(text(c, "customName").trim().into()),
                other => {
                    self.warn(format!("{profile}: {other} channel is not controllable yet"));
                    Function::Unsupported(other.to_string())
                }
            };
            let ranges: Vec<DmxRange> = settings.iter().map(|s| {
                // Bounds are archived as a pair of signed bytes.
                let bound = |k| s.get("$0").and_then(|b| b.get(k)).and_then(Node::i64).unwrap_or(0) as u8;
                let p = params(*s);
                let raw = |k| s.get("params").and_then(|d| d.entry(k));
                let turn = |d: f64| match d as i64 {
                    0 => "rotatingCW",
                    1 => "rotatingCCW",
                    _ => "bouncing",
                }.to_string();
                let state = match function {
                    Function::GoboRotation(_) | Function::PrismRotation(_) => p.get("direction").map(|d| turn(*d)),
                    Function::GoboShake(_) => Some("shaking".into()),
                    Function::Prism(_) => p.get("type").map(|t| format!("prism{t}")),
                    Function::InfinitePan | Function::InfiniteTilt => p.get("mode").map(|m| rotation(*m as i64)),
                    Function::MoveSpeed => p.get("mode").map(|m| match *m as i64 {
                        0 => "tracking".into(),
                        1 => "vector".into(),
                        n => format!("mode{n}"),
                    }),
                    Function::ColorWheel(_) if p.get("mode") == Some(&1.0) => p.get("direction")
                        .map(|d| if *d == 0.0 { "rainbowCW" } else { "rainbowCCW" }.into()),
                    Function::ColorWheel(_) => raw("color").and_then(slot_color),
                    Function::Command => raw("on").map(|v| {
                        let on = v.bool().unwrap_or_else(|| v.f64().is_some_and(|n| n != 0.0));
                        if on { extra::LAMP_ON } else { extra::LAMP_OFF }.into()
                    }),
                    Function::Extra(_) => ["name", "title", "label"].iter().find_map(|k| raw(k).and_then(Node::str)).map(String::from),
                    Function::Shutter => p.get("mode").map(|m| shutter(*m as i64)),
                    // A plain slider has no state.
                    Function::Frost => p.get("mode").filter(|m| **m != 0.0).map(|m| frost(*m as i64)),
                    // The whole wheel turns.
                    Function::Gobo(_) if p.get("mode") == Some(&3.0) => p.get("direction")
                        .map(|d| if *d == 0.0 { "cycleCW" } else { "cycleCCW" }.into()),
                    Function::Gobo(_) => raw("goboIdentifier").and_then(Node::str).map(|g| {
                        if raw("shaking").and_then(Node::bool) == Some(true) { format!("shake:{g}") } else { g.to_string() }
                    }),
                    _ => None,
                };
                DmxRange {
                    from: bound("$0"),
                    to: bound("$1"),
                    state,
                    physical: p.get("minAngle").copied().zip(p.get("maxAngle").copied())
                        .or_else(|| p.get("minSpeed").copied().zip(p.get("maxSpeed").copied()))
                        // A setting that can be more or less.
                        .or_else(|| (matches!(function, Function::Extra(_)) && raw("continuous").and_then(Node::bool) == Some(true)).then_some((0.0, 1.0))),
                }
            }).collect();
            // Such a channel rests in the middle of one of its ranges, usually the first.
            let usual = settings.iter().position(|s| s.get("params").and_then(|d| d.entry("default")).and_then(Node::bool) == Some(true));
            let ranges = match (&function, ranges.get(usual.unwrap_or(0))) {
                (Function::Command | Function::Extra(_), Some(r)) => {
                    let middle = (r.from as u16 + r.to as u16) / 2;
                    let at = if ranges.len() > 1 && r.physical.is_none() { middle as u8 } else { r.from };
                    [DmxRange { from: at, to: at, ..Default::default() }].into_iter().chain(ranges.iter().cloned()).collect()
                }
                _ => ranges,
            };
            out.push(Channel {
                offset: int(c, "channel").clamp(0, 511) as u16,
                function,
                beams: c.get("beamIndexes").map(Node::indexes).unwrap_or_default(),
                ranges, when: None
            });
        }
        out.sort_by_key(|c| c.offset);
        out
    }

    fn universes(&mut self, a: &Archive) {
        for u in a.top("universes").map(Node::list).unwrap_or_default() {
            // Input universes carry incoming DMX; they are not part of the rig.
            if u.get("direction").and_then(Node::i64) == Some(0) {
                self.warn(format!("universe {} is for a lighting desk: switch it on under Connections, DMX input", int(u, "index")));
                continue;
            }
            let number = int(u, "index").clamp(0, 63999) as u16;
            self.show.universes.push(Universe {
                number,
                label: text(u, "label"),
                refresh_hz: num(u, "refreshRate"),
                priority: int(u, "priority").clamp(0, 200) as u8,
            });
            for f in u.get("fixtures").map(Node::list).unwrap_or_default() {
                let (Some(fid), Some(profile)) = (id(f, "UUID"), id(f, "fixtureProfileUUID")) else {
                    self.warn("fixture without an id skipped");
                    continue;
                };
                let limit = |k| f.get(k).and_then(Node::f64).map(f64::to_degrees);
                let pixels = int(f, "flexWidth").clamp(1, 512) * int(f, "flexHeight").clamp(1, 512);
                self.show.fixtures.push(Fixture {
                    id: fid,
                    name: text(f, "shortName"),
                    profile,
                    mode: int(f, "personalityIndex").max(0) as usize,
                    universe: number,
                    address: int(f, "address").clamp(0, 511) as u16,
                    pixels: pixels.min(512) as u16,
                    columns: if int(f, "flexHeight") > 1 { int(f, "flexWidth").clamp(1, 512) as u16 } else { 0 },
                    ignores_master: flag(f, "ignoresMasterIntensity"),
                    disabled: false,
                    hue: None,
                    pan_limits: (limit("panLowerLimit"), limit("panUpperLimit")),
                    tilt_limits: (limit("tiltLowerLimit"), limit("tiltUpperLimit")),
                    placement: None,
                });
            }
        }
        self.show.fixtures.sort_by_key(|f| (f.universe, f.address));
    }

    fn placements(&mut self, a: &Archive) {
        for stage in a.top("stages").map(Node::list).unwrap_or_default() {
            for g in stage.get("groups").map(Node::list).unwrap_or_default() {
                let lights: Vec<Uuid> = g.get("members").map(Node::list).unwrap_or_default().into_iter()
                    .filter_map(|m| m.get("fixture").and_then(|f| id(f, "UUID"))).collect();
                // Shapes can be grouped as well; there is nothing to select then.
                let _ = self.show.group_lights(&lights, "");
            }
            for item in stage.get("items").map(Node::list).unwrap_or_default() {
                if item.class() != "LXFixtureStageItem" {
                    self.drawing(item);
                    continue;
                }
                let Some(fid) = item.get("fixture").and_then(|f| id(f, "UUID")) else { continue };
                let xy = item.get("center").map(Node::numbers).unwrap_or_default();
                let [x, y] = xy[..] else { continue };
                let pan_inverted = flag(item, "panInverted");
                if pan_inverted {
                    self.warn("inverted pan found; its direction is unverified, check it on the rig");
                }
                if let Some(f) = self.show.fixtures.iter_mut().find(|f| f.id == fid && f.placement.is_none()) {
                    f.disabled = flag(item, "disabled");
                    f.placement = Some(Placement {
                        x,
                        y,
                        height_m: None,
                        home_deg: num(item, "panHomeAngle").to_degrees(),
                        rotation_deg: num(item, "angle"),
                        pan_inverted,
                        size: match item.get("unrotatedSize").map(Node::numbers).unwrap_or_default()[..] {
                            [w, h] => (w, h),
                            _ => (0.0, 0.0),
                        },
                        line: item.get("splineKnots").map(Node::list).unwrap_or_default().into_iter()
                            .filter_map(|k| match k.get("NS.pointval").map(Node::numbers).unwrap_or_default()[..] {
                                [x, y] => Some((x, y)),
                                _ => None,
                            }).collect(),
                    });
                }
            }
        }
    }

    /// Lights in the storage are not in use, but keep their data.
    fn stored(&mut self, a: &Archive) {
        for item in a.top("fixtureStorageStage").and_then(|s| s.get("items")).map(Node::list).unwrap_or_default() {
            let Some(fid) = item.get("fixture").and_then(|f| id(f, "UUID")) else { continue };
            if let Some(f) = self.show.fixtures.iter_mut().find(|f| f.id == fid) {
                f.disabled = true;
            }
        }
    }

    fn favorites(&mut self, a: &Archive) {
        for c in a.top("colorFavorites").map(Node::list).unwrap_or_default() {
            let Some(packed) = c.entry("componentColor").map(Node::list).unwrap_or_default().first().and_then(|n| n.f64()) else { continue };
            let n = |k: &str| c.entry(k).and_then(Node::f64).unwrap_or(0.0);
            let mut f: Props = [
                (Prop::Color, Value::Rgb(unpack_rgb(packed as u64))), (Prop::WarmWhite, Value::Num(n("warmWhite"))),
                (Prop::CoolWhite, Value::Num(n("coolWhite"))), (Prop::Amber, Value::Num(n("amber"))), (Prop::Lime, Value::Num(n("lime"))),
                (Prop::Ultraviolet, Value::Num(n("ultraviolet"))), (Prop::GreenSaturation, Value::Num(n("greenSaturation"))),
                (Prop::XfadeToColor, Value::Num(c.entry("xfadeToColor").and_then(Node::f64).unwrap_or(1.0))),
            ].into();
            if n("colorTemperature") > 0.0 {
                f.insert(Prop::ColorTemperature, Value::Num(n("colorTemperature")));
            }
            self.show.favorites.push(f);
        }
    }

    /// Shapes, text and pictures of the plan.
    fn drawing(&mut self, item: Node) {
        let pair = |k: &str| match item.get(k).map(Node::numbers).unwrap_or_default()[..] {
            [a, b] => Some((a, b)),
            _ => None,
        };
        let (Some((x, y)), Some((w, h))) = (pair("center"), pair("unrotatedSize")) else { return };
        let thick = num(item, "strokeWidth");
        let stroke = if num(item, "strokeType") > 0.0 { Thing::Truss } else { Thing::Line };
        let mut o = StageObject {
            id: Uuid::new_v4(), kind: Thing::Box, name: String::new(), x, y, size: (w.max(1.0), h.max(1.0)), rotation_deg: num(item, "angleCCW"),
            height_m: None, line: vec![], thick: 0.0, picture: None, color: None, fill: None,
        };
        let all = item.get("opacity").and_then(Node::f64).unwrap_or(1.0);
        let paint = |c: Option<Node>, strength: &str| {
            let [r, g, b] = c.and_then(ns_color)?;
            Some([r, g, b, all * item.get(strength).and_then(Node::f64).unwrap_or(1.0)].map(|v| (v.clamp(0.0, 1.0) * 255.0).round() as u8))
        };
        // White is how Lightkey draws everything at first; that keeps our look.
        let own = |c: Option<[u8; 4]>| c.filter(|c| c[..3] != [255; 3]);
        let class = item.class().rsplit('.').next().unwrap_or("").trim_start_matches("LX").to_string();
        match class.as_str() {
            "CanvasItemGroup" => return,
            "ArcCanvasItem" => {
                let (a, b) = (num(item, "startAngle").to_radians(), num(item, "endAngle").to_radians());
                let b = if b <= a { b + std::f64::consts::TAU } else { b };
                (o.kind, o.thick) = (stroke, thick.max(1.0));
                o.line = arc(a, b);
            }
            "SplineCanvasItem" => {
                let knots: Vec<(f64, f64)> = item.get("splineKnots").map(Node::list).unwrap_or_default().into_iter()
                    .filter_map(|k| match k.get("NS.pointval").map(Node::numbers).unwrap_or_default()[..] { [x, y] => Some((x, y)), _ => None }).collect();
                o.kind = stroke;
                match knots[..] {
                    [a, b] => {
                        // A straight one is as long as it is, and turned.
                        o.size = ((b.0 - a.0).hypot(b.1 - a.1).max(1.0), thick.max(1.0));
                        o.rotation_deg += (b.1 - a.1).atan2(b.0 - a.0).to_degrees();
                    }
                    [_, _, ..] => {
                        o.thick = thick.max(1.0);
                        o.line = knots.iter().map(|k| ((k.0 - x) / o.size.0, (k.1 - y) / o.size.1)).collect();
                    }
                    _ => return,
                }
            }
            "TextCanvasItem" => {
                let words = item.get("contents").and_then(|c| c.get("NSString")).and_then(|s| s.str().or_else(|| s.get("NS.string").and_then(Node::str))).unwrap_or("");
                (o.kind, o.name) = (Thing::Text, words.trim().into());
                if o.name.is_empty() {
                    return;
                }
            }
            "ImageCanvasItem" => {
                let mut data = item.get("imageData").and_then(Node::data).unwrap_or(&[]).to_vec();
                if is_jpeg_2000(&data) {
                    data = picture::to_png(&data).unwrap_or_default();
                }
                if !(data.starts_with(b"\x89PNG") || data.starts_with(&[0xff, 0xd8])) {
                    self.warn("a picture on the plan has a format that cannot be shown yet; left out");
                    return;
                }
                (o.kind, o.picture) = (Thing::Picture, Some(Picture(std::sync::Arc::new(data))));
                o.color = Some([255, 255, 255, (all.clamp(0.0, 1.0) * 255.0).round() as u8]);
            }
            c if c.contains("Oval") || c.contains("Ellipse") => o.kind = Thing::Round,
            c if c.contains("Rect") || c.contains("Triangle") => {}
            _ => {
                self.warn(format!("a {class} on the plan is unknown; left out"));
                return;
            }
        }
        match o.kind {
            Thing::Truss | Thing::Line => o.color = own(paint(item.get("strokeColor"), "strokeOpacity")),
            Thing::Box | Thing::Round => {
                o.color = paint(item.get("strokeColor"), if thick > 0.0 { "strokeOpacity" } else { "none" }).map(|c| if thick > 0.0 { c } else { [0; 4] });
                o.fill = paint(item.get("fillColor"), "fillOpacity");
            }
            Thing::Text => {
                let look = item.get("contents").and_then(|c| c.get("NSAttributes"));
                o.color = own(paint(look.and_then(|l| l.entry("NSColor")), "none"));
            }
            _ => {}
        }
        if o.name.is_empty() {
            let n = self.show.stage.iter().filter(|p| p.kind == o.kind).count() + 1;
            o.name = if n == 1 { o.kind.name().into() } else { format!("{} {n}", o.kind.name()) };
        }
        self.show.stage.push(o);
    }

    /// Reads a preset's property store: a plist nested inside the archive.
    fn store(&mut self, preset: Node) -> (Look, Vec<Effect>) {
        let mut look = Look::new();
        let Some(bytes) = preset.get("fpStore").and_then(Node::data) else { return (look, vec![]) };
        let root = match plist::from_bytes::<plist::Value>(bytes) {
            Ok(plist::Value::Dictionary(d)) => d,
            _ => {
                self.warn("unreadable preset contents skipped");
                return (look, vec![]);
            }
        };
        let driven: BTreeSet<&str> = root.get("effects").and_then(|v| v.as_array())
            .into_iter().flatten()
            .filter_map(|e| e.as_dictionary()?.get("feature")?.as_string())
            .collect();
        let fixtures = root.get("umbrellaContainers").and_then(|v| v.as_dictionary());
        for (key, c) in fixtures.into_iter().flatten() {
            let (Ok(fid), Some(c)) = (Uuid::parse_str(key), c.as_dictionary()) else { continue };
            let mut f = FixtureLook::default();
            if let Some(d) = c.get("fixtureContainer").and_then(|v| v.as_dictionary()) {
                f.all = self.props(d);
            }
            let segments: Vec<Props> = c.get("segmentContainers").and_then(|v| v.as_array())
                .into_iter().flatten()
                .map(|s| s.as_dictionary().map(|d| self.props(d)).unwrap_or_default())
                .collect();
            self.segments(fid, segments, &mut f);
            for feature in c.get("definedFeatures").and_then(|v| v.as_array()).into_iter().flatten() {
                if let Some(name) = feature.as_string() {
                    let own = self.own_setting(name, 0.0, 0.0);
                    if own.first().is_some_and(|(p, _)| !driven.contains(name) && !f.all.contains_key(p)) {
                        f.all.extend(own);
                    }
                    fill_defaults(name, driven.contains(name), &mut f);
                }
            }
            if f != FixtureLook::default() {
                look.insert(fid, f);
            }
        }
        let effects: Vec<Effect> = root.get("effects").and_then(|v| v.as_array())
            .into_iter().flatten()
            .filter_map(|e| {
                let e = e.as_dictionary()?;
                let class = e.get("effectClass").and_then(number)? as i64;
                let feature = e.get("feature").and_then(|v| v.as_string()).unwrap_or("");
                let single = e.get("pixelOrderGranularity").and_then(number) == Some(1.0);
                let pixels = self.extent(e.get("extent")?.as_dictionary()?, single);
                Some(self.effect(class, feature, &json(e.get("pixelOrder")?, 0), pixels, &unarchive(&json(e.get("parameters")?, 0))))
            })
            .collect();
        (look, effects)
    }

    fn paths(&mut self, a: &Archive) {
        self.paths.extend(built_in_paths());
        for p in a.top("movementPaths").map(Node::list).unwrap_or_default() {
            let kind = match int(p, "interpolationMethod") {
                0 => PathKind::Line,
                2 => PathKind::Points,
                _ => PathKind::Smooth,
            };
            let points = p.get("keyPositions").map(Node::list).unwrap_or_default().into_iter()
                .map(|k| (num(k, "panAngle").to_degrees(), num(k, "tiltAngle").to_degrees()))
                .collect();
            self.paths.insert(text(p, "identifier"), Path { kind, points });
        }
    }

    /// Effects kept for reuse. They have no lights, only a running order.
    fn templates(&mut self, a: &Archive) {
        for t in a.top("effectTemplates").map(Node::list).unwrap_or_default() {
            let (name, class) = (text(t, "name"), text(t, "effectClass"));
            let class = match class.as_str() {
                "LXCurveEffect" => 3000,
                // Only the name above has been seen in a file.
                c if c.contains("Path") => 2000,
                c if c.contains("Pattern") => 1000,
                c if c.contains("Gradient") => 6000,
                _ => t.get("effectClass").and_then(Node::i64).unwrap_or(0),
            };
            let Some(params) = t.get("parameters") else {
                self.warn(format!("effect template \"{name}\" has no settings; left out"));
                continue;
            };
            let mut effect = self.effect(class, &text(t, "feature"), &J::Null, vec![], &params.json());
            if matches!(effect.shape, EffectShape::Unknown { .. }) {
                self.warn(format!("effect template \"{name}\" is of an unknown kind; left out"));
                continue;
            }
            let order = t.get("pixelOrder").map_or(J::Null, Node::json);
            effect.shuffle = order["type"].as_f64() == Some(524289.0);
            effect.order = Some(self.plain_order(&order, int(t, "pixelOrderGranularity") == 1));
            self.show.templates.push(Template { id: id(t, "UUID").unwrap_or_else(Uuid::new_v4), name, effect });
        }
    }

    /// The running order of a template, as near as ours come to it.
    fn plain_order(&mut self, order: &J, leds: bool) -> Order {
        let int = |k: &str| order[k].as_f64().unwrap_or(0.0) as i64;
        let (kind, options) = (int("type"), int("options"));
        let by = match kind {
            0 | 65536 => By::LeftToRight,
            65537 => By::RightToLeft,
            65538 => By::FrontToBack,
            65539 => By::BackToFront,
            524289 => By::Shuffle,
            k if k >> 16 == 2 && k & 0x400 != 0 => By::Name,
            _ => {
                self.warn("an effect template's running order became left to right");
                By::LeftToRight
            }
        };
        if int("blockSize") > 1 || int("repeatInterval").max(int("repeat")) > 0 {
            self.warn("an effect template's blocks and repeats were left out");
        }
        let start = if options & 0x101 != 0 { Start::Centre } else if options & 0x200 != 0 { Start::Ends } else { Start::End };
        Order { by, start, leds }
    }

    /// The fixtures or, with `single`, the groups of beams an effect runs over.
    fn extent(&mut self, extent: &plist::Dictionary, single: bool) -> Vec<(Uuid, Vec<u16>)> {
        let mut out = vec![];
        for (key, part) in extent {
            let Ok(fid) = Uuid::parse_str(key) else { continue };
            let Some(fx) = self.show.fixtures.iter().find(|f| f.id == fid) else { continue };
            let mut groups = self.show.pixels(fx);
            let ranges = part.as_dictionary().and_then(|p| p.get("specific")?.as_dictionary()?.values().next()?.as_dictionary()?.get("indexes")?.as_array());
            if let Some(ranges) = ranges {
                let ranges: Vec<(usize, usize)> = ranges.iter().filter_map(|r| {
                    let get = |k: &str| r.as_dictionary()?.get(k).and_then(number).map(|n| n.max(0.0) as usize);
                    Some((get("location")?, get("length")?))
                }).collect();
                let mut i = 0;
                groups.retain(|_| {
                    i += 1;
                    ranges.iter().any(|(at, n)| i > *at && i - 1 - at < *n)
                });
                if groups.is_empty() {
                    continue;
                }
            }
            if single && groups.len() > 1 {
                out.extend(groups.into_iter().map(|g| (fid, g)));
            } else if ranges.is_some() {
                out.push((fid, groups.concat()));
            } else {
                out.push((fid, vec![]));
            }
        }
        out
    }

    fn effect(&mut self, class: i64, feature: &str, order: &J, pixels: Vec<(Uuid, Vec<u16>)>, params: &J) -> Effect {
        // Numbers are sometimes saved as text.
        let known = |k: &str| params[k].as_f64().or_else(|| params[k].as_str()?.parse().ok());
        let or = |k: &str, default: f64| known(k).unwrap_or(default);
        let num = |k: &str| or(k, 0.0);
        let on = |k: &str| params[k].as_bool().unwrap_or(false);
        let level = match feature {
            "Intensity" => Some(Prop::Dimmer),
            "Iris" => Some(Prop::Iris),
            "Focus" => Some(Prop::Focus),
            "Frost" => Some(Prop::Frost),
            own => self.own_setting(own, 0.0, 0.0).pop().filter(|(_, v)| matches!(v, Value::Num(_))).map(|(p, _)| p),
        };
        let sampled = if feature == "Color" { Some(Prop::Color) } else { level.clone() };
        let (mirror_pan, mirror_tilt) = (on("mirrorPan"), on("mirrorTilt"));
        let shape = match (class, feature) {
            (1000, _) => sampled.zip(pattern(params)).map(|(prop, pattern)| {
                let mut values: Vec<Value> = params["values"].as_array().into_iter().flatten().filter_map(sample).collect();
                if values.is_empty() {
                    values = if prop == Prop::Color { vec![Value::Rgb([0.0; 3]), Value::Rgb([1.0; 3])] } else { vec![Value::Num(0.0), Value::Num(1.0)] };
                }
                EffectShape::Pattern { prop, values, pattern, phase: num("phase") }
            }),
            (2000, "PanTilt") => {
                let id = params["movementPathIdentifier"].as_str().unwrap_or("");
                let path = self.paths.get(id).cloned();
                if path.is_none() {
                    self.warn(format!("movement path \"{id}\" is not known; these heads stand still"));
                }
                path.map(|path| EffectShape::Path {
                    path, shift: num("phasing"), pan_offset: num("panOffset"), tilt_offset: num("tiltOffset"),
                    mirror_pan, mirror_tilt,
                })
            }
            (3000, "PanTilt") => curve(&params["wrappedCurve0"]).zip(curve(&params["wrappedCurve1"]))
                .map(|(pan, tilt)| EffectShape::Position {
                    pan: (pan, num("shift0")), tilt: (tilt, num("shift1")), mirror_pan, mirror_tilt,
                }),
            (3000, "Color") => {
                let model = match num("colorModel") as i64 {
                    0 => ColorModel::Hsb,
                    1 => ColorModel::Rgb,
                    _ => ColorModel::Cmy,
                };
                if model != ColorModel::Hsb {
                    self.warn("colour curves in RGB or CMY are untested; compare them with Lightkey");
                }
                let part = |i: usize| Some((curve(&params[format!("wrappedCurve{i}")])?, num(&format!("shift{i}"))));
                part(0).zip(part(1)).zip(part(2)).map(|((a, b), c)| EffectShape::ColorCurve { model, curves: [a, b, c] })
            }
            (3000, _) => level.zip(curve(&params["wrappedCurve0"]))
                .map(|(prop, curve)| EffectShape::Level { prop, curve, shift: num("shift0") }),
            (6000, _) => sampled.and_then(|prop| {
                let mut stops: Vec<(f64, Value)> = params["stops"].as_object()?.iter()
                    .filter_map(|(k, v)| Some((k.parse().ok()?, sample(v)?)))
                    .collect();
                stops.sort_by(|a, b| a.0.total_cmp(&b.0));
                (!stops.is_empty()).then_some(EffectShape::Gradient { prop, stops })
            }),
            _ => None,
        };
        let seconds = known("duration").filter(|d| *d > 0.0);
        let length = if on("beatControlled") {
            EffectLength::Beats(or("beatMultiplier", 24.0).max(1.0) / 24.0)
        } else {
            // What Lightkey uses when the file does not say.
            EffectLength::Seconds(seconds.unwrap_or(if class == 1000 { 8.0 } else { 10.0 }))
        };
        let Some(shape) = shape else {
            self.warn(format!("{feature} effect kept but not played yet"));
            return Effect {
                fixtures: pixels.into_iter().map(|(id, beams)| EffectFixture { id, beams, index: 0.0, mirrored: false }).collect(),
                length,
                shape: EffectShape::Unknown { class, property: feature.into(), params: params.clone() },
                shuffle: false,
                order: None,
            };
        };
        if ["relative", "isRelative"].iter().any(|k| on(k)) {
            self.warn("relative effect played as an absolute one");
        }
        Effect { fixtures: self.order(order, pixels), length, shape, shuffle: order["type"].as_f64() == Some(524289.0), order: None }
    }

    /// Numbers the pixels of an effect in its running order. Pixels in the
    /// same place share a number.
    fn order(&mut self, order: &J, pixels: Vec<(Uuid, Vec<u16>)>) -> Vec<EffectFixture> {
        let int = |k: &str| order[k].as_f64().unwrap_or(0.0) as i64;
        let kind = int("type");
        let mut custom: HashMap<(Uuid, Option<usize>), f64> = HashMap::new();
        // Alternating: position, pixels at that position.
        for pair in order["orderedPixelRefs"].as_array().into_iter().flat_map(|a| a.chunks(2)) {
            let [at, refs] = pair else { continue };
            for r in refs.as_array().into_iter().flatten() {
                if let Some(id) = r["fixtureID"].as_str().and_then(|s| Uuid::parse_str(s).ok()) {
                    let beam = r["beamGroupIndex"].as_f64().map(|b| b as usize);
                    let at = at.as_f64().unwrap_or(0.0);
                    custom.entry((id, beam)).and_modify(|v| *v = v.min(at)).or_insert(at);
                }
            }
        }
        if !pixels.is_empty() && !matches!(kind >> 16, 1 | 2 | 3 | 8) {
            self.warn("effect with a custom direction runs from left to right");
        }
        // Names sort like people count: L2 before L10.
        let mut names: Vec<(Vec<(String, u64)>, usize)> = self.show.fixtures.iter().enumerate()
            .map(|(i, f)| (natural(&f.name), i)).collect();
        names.sort();
        let place = |id: Uuid, beams: &[u16]| -> f64 {
            // Fixtures are kept sorted by address.
            let Some(i) = self.show.fixtures.iter().position(|f| f.id == id) else { return f64::MAX };
            let f = &self.show.fixtures[i];
            let group = beams.first().and_then(|b| self.show.pixels(f).iter().position(|g| g.contains(b)));
            let of: Vec<_> = beams.iter().filter_map(|b| self.show.beam_position(f, *b)).collect();
            let (x, y) = if of.is_empty() {
                f.placement.as_ref().map_or((0.0, 0.0), |p| (p.x, p.y))
            } else {
                let n = of.len() as f64;
                (of.iter().map(|p| p.0).sum::<f64>() / n, of.iter().map(|p| p.1).sum::<f64>() / n)
            };
            let listed = |at: usize| (at * 1024 + group.unwrap_or(0)) as f64;
            let by = |at: usize| if kind & 0x400 != 0 { listed(at) } else { -listed(at) };
            match kind {
                _ if !custom.is_empty() => custom.get(&(id, group)).or_else(|| custom.get(&(id, None))).copied()
                    .or_else(|| custom.iter().filter(|(k, _)| k.0 == id).map(|(_, v)| *v).reduce(f64::min))
                    .unwrap_or(f64::MAX),
                65537 => -x,
                65538 => y,
                65539 => -y,
                _ if kind >> 16 == 2 => by(names.iter().position(|n| n.1 == i).unwrap_or(0)),
                _ if kind >> 16 == 3 => by(i),
                _ if kind >> 16 == 8 => listed(i),
                _ => x,
            }
        };
        let mut sorted: Vec<(f64, Uuid, Vec<u16>)> = pixels.into_iter().map(|(id, b)| (place(id, &b), id, b)).collect();
        sorted.sort_by(|a, b| a.0.total_cmp(&b.0).then_with(|| (a.1, &a.2).cmp(&(b.1, &b.2))));
        let mut ranks = vec![0.0f64; sorted.len()];
        for i in 1..sorted.len() {
            ranks[i] = ranks[i - 1] + if sorted[i].0 - sorted[i - 1].0 > 1e-3 { 1.0 } else { 0.0 };
        }
        let middle = ranks.last().copied().unwrap_or(0.0) / 2.0;
        let options = int("options");
        let spaced = options & 3 == 3;
        let (from_center, to_center) = (options & 256 != 0 || spaced, options & 512 != 0);
        let (block, repeat) = (int("blockSize").max(1) as f64, int("repeatInterval") as f64);
        sorted.into_iter().zip(ranks).map(|((key, id, beams), rank)| {
            let away = (rank - middle).abs();
            let index = match () {
                // Places in a custom order can leave gaps.
                _ if !custom.is_empty() => if key == f64::MAX { rank } else { key },
                _ if spaced => away,
                _ if from_center => away.floor(),
                _ if to_center => middle.floor() - away.floor(),
                _ => rank,
            };
            let index = if custom.is_empty() && !spaced { (index / block).floor() } else { index };
            let index = if custom.is_empty() && repeat > 0.0 { index % repeat } else { index };
            EffectFixture { id, beams, index, mirrored: from_center && rank < middle }
        }).collect()
    }

    /// Spreads per-segment values over beams. A segment is a set of beams that
    /// share channels, in order of their first beam.
    fn segments(&mut self, fid: Uuid, segments: Vec<Props>, out: &mut FixtureLook) {
        let Some(first) = segments.first() else { return };
        // Whole-fixture values sit in the first segment with the rest empty.
        if segments.iter().skip(1).all(|s| s == first || s.is_empty()) {
            out.all.extend(first.clone());
            return;
        }
        let Some(fx) = self.show.fixtures.iter().find(|f| f.id == fid) else { return };
        let Some((profile, _)) = self.show.mode(fx) else { return };
        let groups = self.show.pixels(fx);
        if groups.len() != segments.len() {
            let m = format!("{}: beam values for {} segments, but the mode has {}; skipped",
                profile.name, segments.len(), groups.len());
            self.warn(m);
            return;
        }
        for (beams, props) in groups.into_iter().zip(segments) {
            for b in beams {
                out.beams.insert(b, props.clone());
            }
        }
    }

    /// A property people named themselves is called after its profile, mode and
    /// channel. Its value is the number of a setting, and how much of it.
    fn own_setting(&self, key: &str, which: f64, amount: f64) -> Vec<(Prop, Value)> {
        let find = || {
            let mut parts = key.strip_prefix("custom--")?.split("--");
            let profile = self.show.profiles.get(&Uuid::parse_str(parts.next()?).ok()?)?;
            let mode = profile.modes.get(parts.next()?.parse::<usize>().ok()?)?;
            let offset = parts.next()?.parse::<u16>().ok()?;
            mode.channels.iter().find_map(|c| match &c.function {
                // The first range is where the channel rests.
                Function::Extra(name) if c.offset == offset => Some((name, c.ranges.get(which as usize + 1)?)),
                _ => None,
            })
        };
        let Some((name, r)) = find() else { return vec![] };
        let much = Value::Num(amount.clamp(0.0, 1.0));
        match &r.state {
            None => vec![(extra::choice(name), much)],
            Some(s) if r.physical.is_some() => vec![(extra::choice(name), Value::State(s.clone())), (extra::amount(name), much)],
            Some(s) => vec![(extra::choice(name), Value::State(s.clone()))],
        }
    }

    fn props(&mut self, d: &plist::Dictionary) -> Props {
        let mut out = Props::new();
        for (key, v) in d {
            let n = number(v);
            if let Some([which, amount]) = v.as_array().and_then(|a| <&[_; 2]>::try_from(&a[..]).ok()) {
                let own = self.own_setting(key, number(which).unwrap_or(0.0), number(amount).unwrap_or(0.0));
                if !own.is_empty() {
                    out.extend(own);
                    continue;
                }
            }
            let entry = match key.as_str() {
                "intensity" => n.map(|n| (Prop::Dimmer, Value::Num(n))),
                "color" => {
                    let list = v.as_array().map(Vec::as_slice).unwrap_or(&[]);
                    if list.len() > 1 {
                        self.warn("multi-part colour reduced to its first part");
                    }
                    list.first().and_then(|c| c.as_unsigned_integer())
                        .map(|c| (Prop::Color, Value::Rgb(unpack_rgb(c))))
                }
                "panAngle" => n.map(|n| (Prop::Pan, Value::Num(n.to_degrees()))),
                "tiltAngle" => n.map(|n| (Prop::Tilt, Value::Num(n.to_degrees()))),
                "zoomAngle" => n.map(|n| (Prop::Zoom, Value::Num(n))),
                "focus" => n.map(|n| (Prop::Focus, Value::Num(n))),
                "irisSize" => n.map(|n| (Prop::Iris, Value::Num(n))),
                "frostAmount" => n.map(|n| (Prop::Frost, Value::Num(n))),
                "fogAmount" => n.map(|n| (Prop::Fog, Value::Num(n))),
                "warmWhite" => n.map(|n| (Prop::WarmWhite, Value::Num(n))),
                "coolWhite" => n.map(|n| (Prop::CoolWhite, Value::Num(n))),
                "amber" => n.map(|n| (Prop::Amber, Value::Num(n))),
                "lime" => n.map(|n| (Prop::Lime, Value::Num(n))),
                "colorTemperature" => n.map(|n| (Prop::ColorTemperature, Value::Num(n))),
                "greenSaturation" => n.map(|n| (Prop::GreenSaturation, Value::Num(n))),
                "xfadeToColor" => n.map(|n| (Prop::XfadeToColor, Value::Num(n))),
                "ultraviolet" => n.map(|n| (Prop::Ultraviolet, Value::Num(n))),
                "shutterState" => n.map(|n| (Prop::Shutter, Value::State(shutter(n as i64)))),
                "strobeSpeed" => n.map(|n| (Prop::StrobeSpeed, Value::Num(n))),
                "frostState" => n.map(|n| (Prop::Other(key.clone()), Value::State(frost(n as i64)))),
                "shutterPulseSpeed" | "frostPulseSpeed" => n.map(|n| (Prop::Other(key.clone()), Value::Num(n))),
                k if wheel(k, "color").is_some() => {
                    let c = wheel_color(v);
                    if c.is_none() {
                        self.warn("unknown colour wheel setting skipped");
                    }
                    wheel(k, "color").zip(c).map(|(i, c)| (Prop::ColorWheel(i), Value::State(c)))
                }
                "infinitePanMode" | "infiniteTiltMode" => {
                    n.map(|n| (Prop::Other(key.clone()), Value::State(rotation(n as i64))))
                }
                "infinitePanSpeed" | "infiniteTiltSpeed" => n.map(|n| (Prop::Other(key.clone()), Value::Num(n))),
                k if indexed(k).is_some() => indexed(k).zip(n).map(|((base, p), n)| {
                    let v = match base {
                        "prismType" => Value::State(format!("prism{n}")),
                        "goboShakeMode" => Value::State(if n > 0.0 { "shaking" } else { "stopped" }.into()),
                        "goboRotationMode" | "prismRotationMode" => Value::State(match n as i64 {
                            3 => "bouncing".into(),
                            10 => "indexed".into(),
                            n => rotation(n),
                        }),
                        _ => Value::Num(n),
                    };
                    (p, v)
                }),
                k if wheel(k, "gobo").is_some() => wheel(k, "gobo")
                    .zip(v.as_dictionary().and_then(|d| d.get("identifier")?.as_string()))
                    .map(|(i, g)| (Prop::Gobo(i), Value::State(if g == "special.gobowheelrot" { "cycleCW" } else { g }.into()))),
                k => {
                    self.warn(format!("property '{k}' kept but not output yet"));
                    n.map(|n| (Prop::Other(k.into()), Value::Num(n)))
                }
            };
            out.extend(entry);
        }
        out
    }

    /// Registers a preset or sequence and returns its id.
    fn preset(&mut self, n: Node) -> Option<Uuid> {
        let pid = id(n, "UUID")?;
        if self.show.presets.contains_key(&pid) {
            return Some(pid);
        }
        let body = if n.class() == "LXSequence" {
            let steps = n.get("childNodes").map(Node::list).unwrap_or_default().into_iter()
                .filter(|c| c.class() == "LXPreset")
                .filter_map(|c| Some(Step {
                    preset: self.preset(c)?,
                    hold: duration(c, "duration"),
                    fade: duration(c, "fadeDuration"),
                    beats: num(c, "length").max(1.0),
                    fade_curve: self.fade_curves(c, "fadeConfigurationData").all,
                }))
                .collect();
            let variable = flag(n, "hasVariableFadeTimes");
            let curves = self.fade_curves(n, "fadeConfigurationData");
            let mut seq = Sequence {
                steps,
                hold: num(n, "holdDuration").max(0.0),
                fade: num(n, "crossfadeDuration").max(0.0),
                time_scale: num(n, "speed").max(0.01),
                // Stored in 24ths of a beat, like MIDI clock.
                beat_multiplier: flag(n, "beatControlled").then(|| num(n, "beatMultiplier").max(1.0) / 24.0),
                repeat: int(n, "repeatCount").max(0) as u32,
                reversed: flag(n, "reversed"),
                autoreverse: flag(n, "autoreverses"),
                random: flag(n, "random"),
                freeze_at_end: flag(n, "freezesAtEnd"),
                smooth_moves: flag(n, "smoothesFixtureMovements"),
                even_speed: flag(n, "usesConstantFixtureMovementVelocity"),
                fade_curve: curves.all,
                fade_parts: curves.parts,
            };
            if !variable {
                seq.steps.iter_mut().for_each(|s| s.fade = None);
            }
            PresetBody::Sequence(seq)
        } else {
            let (look, effects) = self.store(n);
            PresetBody::Look { look, effects }
        };
        self.show.presets.insert(pid, Preset { name: text(n, "name"), body });
        Some(pid)
    }

    fn palette(&mut self, group: Node, depth: usize) -> Vec<PaletteNode> {
        if depth > MAX_DEPTH {
            return vec![];
        }
        let mut out = vec![];
        for c in group.get("childNodes").map(Node::list).unwrap_or_default() {
            match c.class() {
                "LXPresetGroup" => out.push(PaletteNode::Group {
                    name: text(c, "name"),
                    exclusive: flag(c, "presetsAreMutuallyExclusive"),
                    children: self.palette(c, depth + 1),
                }),
                "LXPreset" | "LXSequence" => out.extend(self.preset(c).map(PaletteNode::Preset)),
                other => self.warn(format!("unknown palette item {other} skipped")),
            }
        }
        out
    }

    fn pages(&mut self, a: &Archive) {
        for page in a.top("livePanels").map(Node::list).unwrap_or_default() {
            let prio = int(page, "priority") as i32;
            let mut p = Page { name: text(page, "name"), cues: vec![], frames: vec![], buttons: vec![], cuelist: vec![], groups: vec![], loops: false, fade: num(page, "fadeDuration").max(0.0), priority: prio, modifiers: Default::default() };
            // Buttons inside a frame are listed again at page level. Frames go
            // first so the second mention cannot replace the frame's priority.
            let mut items = page.get("items").map(Node::list).unwrap_or_default();
            items.sort_by_key(|i| i.class() != "LXCpanFrame");
            let framed: BTreeSet<Uuid> = items.iter()
                .filter_map(|i| i.get("members"))
                .flat_map(Node::list)
                .filter_map(button_cue)
                .collect();
            // Loose buttons can be attached to each other, so take them together.
            let loose: Vec<_> = items.iter().copied()
                .filter(|i| button_cue(*i).is_some_and(|c| !framed.contains(&c)))
                .collect();
            self.buttons(&loose, prio, 0, &mut p);
            for item in items {
                match item.class() {
                    "LXCpanFrame" => {
                        let members = item.get("members").map(Node::list).unwrap_or_default();
                        let from = p.cues.len();
                        self.buttons(&members, prio, int(item, "priority") as i32, &mut p);
                        p.frames.push(Frame { name: text(item, "name"), cues: p.cues[from..].to_vec(), rect: rect(item), priority: int(item, "priority") as i32, modifiers: self.modifiers(item) });
                    }
                    "LXCpanCuelist" => {
                        self.groups += 1;
                        let group = self.groups;
                        p.loops = flag(item, "loops");
                        p.modifiers = self.modifiers(item);
                        if let Some(root) = item.get("rootCueGroup") {
                            self.cuelist(root, [prio, int(item, "priority") as i32, 0], group, &mut p, 0);
                        }
                    }
                    _ => {}
                }
            }
            self.show.pages.push(p);
        }
    }

    /// Assignments of MIDI controls and keys, among them the Live Triggers for Ableton Live.
    fn bindings(&mut self, a: &Archive) {
        fn list(c: Node) -> Vec<Node> {
            c.get("bindings").map(Node::list).unwrap_or_default()
        }
        if let Some(desk) = a.top("DMXBindingsCategory") {
            let now = desk.get("currentConfiguration");
            for b in now.map(list).unwrap_or_default() {
                match self.desk(b, a) {
                    Ok(b) => self.show.midi.push(b),
                    Err(e) => self.warn(format!("DMX input binding skipped: {e}")),
                }
            }
            // These have a choice of their own, apart from that for MIDI.
            let more = desk.get("configurations").map(Node::list).unwrap_or_default();
            if more.iter().filter(|c| !list(**c).is_empty()).any(|c| id(*c, "UUID") != now.and_then(|n| id(n, "UUID"))) {
                self.warn("only the chosen configuration for DMX input was taken over");
            }
        }
        for b in a.top("keyBindingsCategory").and_then(|c| c.get("currentConfiguration")).map(list).unwrap_or_default() {
            match self.job(b, a).and_then(|action| if action.is_level() { Err("a key cannot be a fader".into()) } else { Ok(Shortcut { key: key(b)?, action }) }) {
                Ok(k) => self.show.keys.push(k),
                Err(e) => self.warn(format!("key skipped: {e}")),
            }
        }
        let Some(all) = a.top("MIDIBindingsCategory") else { return };
        let chosen = all.get("currentConfiguration").and_then(|c| id(c, "UUID"));
        // Live Triggers sit in a configuration of their own, and work with every other one.
        let own = all.get("liveBindingsConfiguration").and_then(|c| id(c, "UUID"));
        let live = |c: Node| own.is_some() && id(c, "UUID") == own || list(c).first().and_then(|b| b.get("trigger")).is_some_and(|t| int(t, "channel") == 15);
        let configs = all.get("configurations").map(Node::list).unwrap_or_default();
        let usual: Vec<Node> = configs.iter().copied().filter(|c| !live(*c)).collect();
        if usual.len() > 1 {
            for c in &usual {
                let name = Some(text(*c, "name").trim().to_string()).filter(|n| !n.is_empty()).unwrap_or("Controls".into());
                let taken = |n: &String| self.show.midi_sets.iter().any(|s| s.eq_ignore_ascii_case(n));
                let name = (1..).map(|i| if i == 1 { name.clone() } else { format!("{name} {i}") }).find(|n| !taken(n)).unwrap_or(name.clone());
                self.show.midi_sets.push(name.clone());
                self.sets.extend(id(*c, "UUID").map(|u| (u, name.clone())));
                if id(*c, "UUID") == chosen {
                    self.show.midi_set = name;
                }
            }
        }
        for c in configs {
            let set = id(c, "UUID").and_then(|u| self.sets.iter().find(|s| s.0 == u)).map(|s| s.1.clone()).unwrap_or_default();
            for b in list(c) {
                match self.binding(b, a) {
                    Ok(b) => self.show.midi.push(Binding { set: set.clone(), ..b }),
                    Err(e) => self.warn(format!("MIDI binding skipped: {e}")),
                }
            }
        }
    }

    /// What lights a button while it is on, and while it is off.
    fn own_light(t: Node, channel: u8) -> Result<(Option<Message>, Option<Message>), String> {
        let kind = int(t, "feedbackType");
        let of = |state: &str| {
            let small = |k: &str| u8::try_from(int(t, &format!("{state}Feedback{k}"))).ok().filter(|v| *v < 128).ok_or(format!("odd {k}"));
            Ok(Some(match kind {
                // In the first kind "off" is the end of the note.
                2 | 3 => Message::Note { channel, note: small("Note")?, velocity: if kind == 2 && state == "inactive" { 0 } else { small("Velocity")? } },
                4 => Message::Cc { channel, cc: small("ControllerNumber")?, value: small("ControllerValue")? },
                5 => Message::Program { channel, program: small("ProgramNumber")? },
                6 => {
                    let bytes = t.get(&format!("{state}FeedbackSysExData")).and_then(Node::data).unwrap_or_default();
                    let bytes = bytes.strip_prefix(&[0xf0]).unwrap_or(bytes);
                    let bytes = bytes.strip_suffix(&[0xf7]).unwrap_or(bytes);
                    if bytes.is_empty() {
                        return Ok(None);
                    }
                    let m = Message::Sysex(bytes.to_vec());
                    m.check()?;
                    m
                }
                _ => return Err(format!("kind {kind} is unknown")),
            }))
        };
        Ok((of("active")?, of("inactive")?))
    }

    /// A channel of a lighting desk.
    fn desk(&mut self, b: Node, a: &Archive) -> Result<Binding, String> {
        let t = b.get("trigger").ok_or("no trigger")?;
        let channel = u16::try_from(int(t, "channel") + 1).ok().filter(|c| (1..=512).contains(c)).ok_or("odd channel")?;
        let universe = u16::try_from(int(t, "universeIndex")).map_err(|_| "odd universe")?;
        // The first and last value, as bytes with a sign.
        let range = t.get("$0").ok_or("no value")?;
        let end = |k: &str| (int(range, k) & 0xff) as u8;
        let range = [end("$0"), end("$1")];
        let fader = int(t, "triggerType") == 1;
        let action = self.job(b, a)?;
        if action.is_level() != fader {
            return Err(if fader { "a fader cannot do what a button does" } else { "a button cannot move a slider" }.into());
        }
        let control = Control::Dmx { universe, channel, value: (!fader).then_some(range[0]) };
        Ok(Binding {
            feedback: false,
            inverted: flag(t, "inverted"),
            range: Some(range).filter(|r| fader && *r != [0, 255]),
            ..Binding::new(Some(DMX_INPUT.into()), control, action)
        })
    }

    fn binding(&mut self, b: Node, a: &Archive) -> Result<Binding, String> {
        let t = b.get("trigger").ok_or("no trigger")?;
        let small = |k: &str| u8::try_from(int(t, k)).ok().filter(|v| *v < 128).ok_or(format!("odd {k}"));
        let channel = small("channel")?.min(15) + 1;
        let fader = match int(t, "triggerType") {
            0 => false,
            1 | 2 => true,
            _ => return Err("unknown kind of control".into()),
        };
        let control = match int(t, "commandType") & 0xf0 {
            0x90 => Control::Note { channel, note: small("note")? },
            // Pads send 127 and then 0. Other values are buttons that share a control.
            0xb0 => Control::Cc { channel, cc: small("controllerNumber")?, value: Some(small("controllerValue")?).filter(|v| !fader && (*v != 127 || channel == LIVE_TRIGGERS)) },
            0xc0 => Control::Program { channel, program: small("programNumber")? },
            0xe0 => Control::Pitch { channel },
            c => return Err(format!("message {c:#x} is unknown")),
        };
        let action = self.job(b, a)?;
        if action.is_level() != fader {
            return Err(if fader { "a fader cannot do what a button does" } else { "a button cannot move a slider" }.into());
        }
        // 0 is the usual feedback and 1 none.
        let (lit, unlit) = match int(t, "feedbackType") {
            2.. if !fader => Reader::own_light(t, channel).unwrap_or_else(|e| {
                self.warn(format!("special light feedback of a MIDI button replaced by the usual one: {e}"));
                (None, None)
            }),
            _ => (None, None),
        };
        let input = Some(text(t, "endpointName")).filter(|n| !n.is_empty());
        let wheel = int(t, "triggerType") == 2;
        Ok(Binding {
            steps: wheel,
            speed: if wheel { (num(t, "wheelSensitivity") * 100.0).clamp(0.1, 25.0) } else { 1.0 },
            feedback: int(t, "feedbackType") != 1 && channel != LIVE_TRIGGERS,
            shift: int(t, "shift") != 0,
            inverted: flag(t, "inverted"),
            fine: flag(t, "fourteenBit") && matches!(control, Control::Cc { cc: 0..32, .. }),
            latch: flag(t, "onOff"),
            lit,
            unlit,
            ..Binding::new(input, control, action)
        })
    }

    /// What a button, fader or key does.
    fn job(&self, b: Node, a: &Archive) -> Result<Action, String> {
        let p = b.get("action").and_then(|x| x.get("params")).ok_or("no action")?;
        let param = |k: &str| p.entry(k);
        let word = |k: &str| param(k).and_then(Node::str).unwrap_or("").to_string();
        let how = || Ok::<How, String>(match param("activationBehavior").and_then(Node::i64).unwrap_or(0) {
            0 => How::Toggle,
            1 => How::Hold,
            2 => How::On,
            3 => How::Off,
            _ => return Err("odd behaviour".into()),
        });
        let cue = || param("cueUUID").and_then(Node::uuid).filter(|c| self.show.cues.contains_key(c)).ok_or("its cue is gone");
        let preset = |k: &str| param(k).and_then(Node::uuid).filter(|c| self.show.presets.contains_key(c)).ok_or("its preset is gone");
        let frame = || param("groupUUID").and_then(Node::uuid).map(|g| Uuid::from_u128(!g.as_u128()))
            .filter(|g| self.show.pages.iter().flat_map(|p| &p.frames).any(|f| f.modifiers.id == *g)).ok_or("its frame is gone");
        let modifier = || {
            let key = word("metaModifier");
            Modifier::named(if key == "intensity" { "dimmer" } else { &key }).ok_or(format!("slider '{key}' is unknown"))
        };
        let has = |of: Uuid, m: Modifier| match self.show.all_modifiers().any(|x| x.id == of && x.values.contains_key(&m)) {
            true => Ok(of),
            false => Err(format!("what it moves has no slider \"{}\"", m.label())),
        };
        let all_cues = word("cueUUID") == "LXAllCuesPlaceholderObject";
        let start = param("resetMode").and_then(Node::i64) == Some(1);
        Ok(match word("type").as_str() {
            "" => return Err("it has no action".into()),
            "ToggleCue" => Action::Cue { cue: cue()?, how: how()? },
            "TogglePreset" => Action::Preset { preset: preset("presetUUID")?, how: how()? },
            "ToggleSequence" => Action::Preset { preset: preset("sequenceUUID")?, how: how()? },
            "DeactivateAllPresets" => Action::PresetsOff { sequences: false },
            "StopAllSequences" => Action::PresetsOff { sequences: true },
            "SelectLivePage" => match word("livePageUUID").as_str() {
                "LXNextLivePagePlaceholderObject" => Action::PageStep { back: false },
                s if s.starts_with("LXPrev") => Action::PageStep { back: true },
                _ => {
                    let page = param("livePageUUID").and_then(Node::uuid).ok_or("no page")?;
                    let page = a.top("livePanels").map(Node::list).unwrap_or_default().into_iter().find(|n| id(*n, "UUID") == Some(page)).ok_or("its page is gone")?;
                    Action::Page { page: text(page, "name") }
                }
            },
            "StartStopCuelist" => Action::CuelistStartStop,
            "PauseResumeCuelist" => Action::CuelistPause,
            "NextCue" => Action::CuelistNext,
            "PreviousCue" => Action::CuelistBack,
            "XfadeCuelist" => Action::Crossfade,
            "DeactivateAllCues" => Action::CuesOff,
            "PreviousNextCue" => Action::FrameStep { frame: frame()?, back: param("direction").and_then(Node::i64) != Some(1) },
            "DeactivateCuesInFrame" => Action::FrameOff { frame: frame()? },
            "ChangeCueIntensity" => Action::CueLevel { cue: cue()? },
            "ChangeCueModifier" if all_cues => Action::Everywhere { modifier: modifier()? },
            "ChangeCueModifier" => Action::Modifier { of: has(self.show.cues[&cue()?].modifiers.id, modifier()?)?, modifier: modifier()? },
            "ChangeFrameModifier" => Action::Modifier { of: has(frame()?, modifier()?)?, modifier: modifier()? },
            "ResetCueModifier" if all_cues => Action::ResetModifier { of: None, modifier: modifier()?, start },
            "ResetCueModifier" => Action::ResetModifier { of: Some(has(self.show.cues[&cue()?].modifiers.id, modifier()?)?), modifier: modifier()?, start },
            "ResetFrameModifier" => Action::ResetModifier { of: Some(has(frame()?, modifier()?)?), modifier: modifier()?, start },
            "MasterIntensity" => Action::Master,
            "SetBeat" => {
                let end = |k: &str, other: f64| param(k).and_then(Node::f64).filter(|v| (20.0..=400.0).contains(v)).unwrap_or(other);
                Action::Tempo { low: end("minBPM", 40.0), high: end("maxBPM", 400.0) }
            }
            "TapBeat" => Action::Tap,
            "SyncBeat" => Action::Sync { downbeat: false },
            "SyncDownbeat" => Action::Sync { downbeat: true },
            "HalveBeat" => Action::HalfTempo,
            "DoubleBeat" => Action::DoubleTempo,
            "ClearOverrides" => Action::Clear,
            "BlindMode" => Action::Blind,
            "FreezeOutput" => Action::Freeze,
            "Shift" => Action::Shift,
            "SelectFixtures" => {
                let list = param("fixtureUUIDs").map(Node::list).unwrap_or_default();
                let special = |s: &str| list.iter().any(|n| n.str().is_some_and(|x| x.starts_with(s)));
                let these: Vec<Uuid> = list.iter().filter_map(|n| n.uuid()).filter(|u| self.show.fixtures.iter().any(|f| f.id == *u)).collect();
                Action::Select { what: match () {
                    _ if special("LXAll") => Pick::All,
                    _ if special("LXNext") => Pick::Next,
                    _ if special("LXPrev") => Pick::Back,
                    _ if list.is_empty() => Pick::None,
                    _ if these.is_empty() => return Err("its lights are gone".into()),
                    _ => Pick::These(these),
                } }
            }
            "ChangeFixtureProperty" => {
                let key = word("property");
                let property = PROPERTIES.iter().find(|p| p.0 == key).ok_or(format!("'{key}' of lights cannot be set from a controller yet"))?.1.to_string();
                let lights = param("fixtureUUIDs").map(|l| l.list().iter().filter_map(|n| n.uuid()).collect::<Vec<_>>()).filter(|l| !l.is_empty());
                match param("option") {
                    None => Action::Property { property, lights },
                    // These have other choices than ours, in an order nobody wrote down.
                    Some(o) if matches!(property.as_str(), "shutter" | "prism") && o.i64().is_some() => return Err(format!("a button for one {property} state is not supported yet")),
                    Some(o) => {
                        let to = match (o.i64(), o.str().unwrap_or("")) {
                            (Some(n), _) => Choice::Number(usize::try_from(n).map_err(|_| "odd choice")? + 1),
                            (_, s) if s.starts_with("next") => Choice::Next,
                            (_, s) if s.starts_with("prev") => Choice::Back,
                            (_, s) => return Err(format!("the choice '{s}' is unknown")),
                        };
                        Action::Choose { property, to, lights }
                    }
                }
            }
            "SelectConfiguration" => {
                if word("categoryID") != "LXMIDIBindingsCategory" {
                    return Err("only sets of MIDI controls can be chosen".into());
                }
                if self.sets.len() < 2 {
                    return Err("it chooses a set of controls, and there is only one".into());
                }
                match word("configurationUUID").as_str() {
                    "LXNextConfigurationPlaceholderObject" => Action::ControlSetStep { back: false },
                    s if s.starts_with("LXPrev") => Action::ControlSetStep { back: true },
                    _ => {
                        let to = param("configurationUUID").and_then(Node::uuid);
                        Action::ControlSet { name: self.sets.iter().find(|s| Some(s.0) == to).ok_or("its set of controls is gone")?.1.clone() }
                    }
                }
            }
            other => return Err(format!("{other} is not supported yet")),
        })
    }

    /// Buttons that touch each other are "attached": only one can be active.
    fn buttons(&mut self, items: &[Node], page: i32, frame: i32, out: &mut Page) {
        let items: Vec<_> = items.iter().copied().filter(|n| n.class() == "LXCpanButton").collect();
        let cluster = lichtpult_core::edit::clusters(&items.iter().map(|n| rect(*n)).collect::<Vec<_>>());
        let mut ids = HashMap::new();
        for (i, b) in items.iter().enumerate() {
            let Some(cue) = b.get("cue") else { continue };
            let shared = cluster.iter().filter(|c| **c == cluster[i]).count() > 1;
            let group = shared.then(|| *ids.entry(cluster[i]).or_insert_with(|| {
                self.groups += 1;
                self.groups
            }));
            let priority = [page, frame, int(cue, "priority") as i32];
            if let Some(cid) = self.cue(cue, priority, group, int(*b, "behavior") == 1, false) {
                if let Some(c) = self.show.cues.get_mut(&cid) {
                    c.sticky = shared && flag(*b, "clusterRequiresSelection");
                }
                out.cues.push(cid);
                out.buttons.push(Button { cue: cid, rect: rect(*b), fader: int(*b, "type") == 1, vertical: flag(*b, "vertical") });
            }
        }
    }

    fn cuelist(&mut self, n: Node, priority: [i32; 3], group: u32, out: &mut Page, depth: usize) {
        if depth > MAX_DEPTH {
            return;
        }
        for c in n.get("childNodes").map(Node::list).unwrap_or_default() {
            let (from, place) = (out.cuelist.len(), out.groups.len());
            if let Some(cue) = c.get("cue") {
                if let Some(id) = self.cue(cue, priority, Some(group), false, true) {
                    if let Some(new) = self.show.cues.get_mut(&id) {
                        new.skip = c.get("ticked").is_some() && !flag(c, "ticked");
                    }
                    out.cuelist.push(id);
                }
            }
            self.cuelist(c, priority, group, out, depth + 1);
            // Before the groups in it.
            if c.get("cue").is_none() && out.cuelist.len() > from {
                out.groups.insert(place, CueGroup { id: Uuid::new_v4(), name: text(c, "name"), cues: out.cuelist[from..].to_vec() });
            }
        }
    }

    /// The curve for everything, and others for some lights or properties.
    fn fade_curves(&mut self, n: Node, key: &str) -> Curves {
        let mut out = Curves::default();
        let Some(bytes) = n.get(key).and_then(Node::data) else { return out };
        let j: J = plist::from_bytes(bytes).unwrap_or_default();
        let Some(items) = j["items"].as_array() else { return out };
        for i in items {
            let words = |k: &str| -> Vec<String> { i["criteria"][k].as_array().into_iter().flatten().filter_map(|w| w.as_str().map(String::from)).collect() };
            let (names, ids) = (words("features"), words("fixtureIDs"));
            let Some(curve) = points(&i["curve"]) else {
                self.warn("unreadable fade curve replaced by a straight one");
                continue;
            };
            if names.is_empty() && ids.is_empty() {
                out.all = Some(curve);
                continue;
            }
            let mut features: Vec<Feature> = names.iter().filter_map(|n| feature(n)).collect();
            features.dedup();
            let lights: Vec<Uuid> = ids.iter().filter_map(|l| Uuid::parse_str(l).ok()).collect();
            // Naming none would mean all of them.
            if (features.is_empty() && !names.is_empty()) || (lights.is_empty() && !ids.is_empty()) {
                self.warn("a fade curve for something unknown was left out");
                continue;
            }
            out.parts.push(FadePart { features, lights, curve });
        }
        if out.all.is_none() && out.parts.is_empty() {
            self.warn("unreadable fade curve replaced by a straight one");
        }
        out
    }

    fn cue(&mut self, n: Node, priority: [i32; 3], group: Option<u32>, flash: bool, listed: bool) -> Option<Uuid> {
        let cid = id(n, "UUID")?;
        let mut presets = vec![];
        for p in n.get("presets").map(Node::list).unwrap_or_default() {
            if matches!(p.class(), "LXPreset" | "LXSequence") {
                presets.extend(self.preset(p));
            } else {
                self.warn(format!("cue content {} skipped", p.class()));
            }
        }
        // Only the ad hoc layer is unnamed to users; it goes on top.
        presets.sort_by_key(|p| self.show.presets[p].name.starts_with("#####"));
        let mut fade_in = self.fade_curves(n, "fadeInConfigurationData");
        let mut fade_out = self.fade_curves(n, "fadeOutConfigurationData");
        fade_out.all = fade_out.all.map(Curve::flipped);
        fade_out.parts.iter_mut().for_each(|p| p.curve = p.curve.clone().flipped());
        // In a cuelist there is only one fade, from cue to cue.
        if listed && n.get("fadeConfigurationData").is_some() {
            fade_in = self.fade_curves(n, "fadeConfigurationData");
            fade_out = fade_in.clone();
        }
        let (i, o) = if listed { ("fadeDuration", "fadeDuration") } else { ("fadeInDuration", "fadeOutDuration") };
        let modifiers = self.modifiers(n);
        self.show.cues.insert(cid, Cue {
            id: cid,
            name: text(n, "name"),
            presets,
            fade_in: num(n, i).max(0.0),
            fade_out: num(n, o).max(0.0),
            fade_in_curve: fade_in.all,
            fade_out_curve: fade_out.all,
            fade_in_parts: fade_in.parts,
            fade_out_parts: fade_out.parts,
            hold: if listed { duration(n, "holdDuration") } else { None },
            priority,
            group,
            flash,
            sticky: false,
            skip: false, at: None,
            // Lightkey has this for buttons only.
            startup: !listed && n.get("activateAtStartup").and_then(Node::bool).unwrap_or(false),
            shutdown: !listed && flag(n, "activateAtShutdown"),
            guarded: !listed && flag(n, "requiresUnlockedApp"),
            modifiers,
            level: n.get("intensity").and_then(Node::f64).unwrap_or(1.0).clamp(0.0, 1.0),
        });
        Some(cid)
    }
}

impl Reader {
    /// Sliders of a cue, frame or cuelist. They start where they do nothing,
    /// unless the file has a value of its own.
    fn modifiers(&mut self, n: Node) -> Modifiers {
        let start: HashMap<String, f64> = n.get("metaModifierDefaults").map(Node::entries).unwrap_or_default().into_iter()
            .filter_map(|(k, v)| Some((k, v.f64()?))).collect();
        let mut out = Modifiers::default();
        // The same with every import, so where the sliders stood can be found again.
        if let Some(of) = id(n, "UUID") {
            out.id = Uuid::from_u128(!of.as_u128());
        }
        for (key, _) in n.get("metaModifiers").map(Node::entries).unwrap_or_default() {
            let Some(m) = Modifier::named(if key == "intensity" { "dimmer" } else { &key }) else {
                self.warn(format!("slider '{key}' skipped"));
                continue;
            };
            let v = match (start.get(&key), m) {
                (None, _) => m.neutral(),
                (Some(v), Modifier::BeatMultiplier) => v / 24.0,
                (Some(v), Modifier::PanAngle | Modifier::TiltAngle) => v.to_degrees(),
                (Some(v), _) => *v,
            };
            out.values.insert(m, m.limit(v));
        }
        if out.values.contains_key(&Modifier::Speed) {
            let on: std::collections::BTreeSet<String> = n.get("activeSpeedModifiers").map(Node::list).unwrap_or_default().into_iter().filter_map(Node::str).map(str::to_string).collect();
            out.speeds = Some(on).filter(|s| !s.is_empty() && s.len() < SPEEDS.len());
        }
        out
    }
}

/// What controllers can set on lights: Lightkey's name and ours.
const PROPERTIES: [(&str, &str); 30] = [
    ("hue", "hue"), ("saturation", "saturation"), ("brightness", "brightness"), ("color0", "color_wheel"), ("lime", "lime"),
    ("gobo0", "gobo"), ("gobo1", "gobo2"), ("gobo2", "gobo3"), ("prismType0", "prism"), ("shutterState", "shutter"),
    ("dimmer", "dimmer"), ("panAngle", "pan"), ("tiltAngle", "tilt"), ("zoomAngle", "zoom"), ("focus", "focus"), ("irisSize", "iris"),
    ("frostAmount", "frost"), ("fogAmount", "fog"), ("vectorSpeed", "move_speed"), ("strobeSpeed", "strobe_hz"), ("shutterPulseSpeed", "pulse_hz"),
    ("frostState", "frost_pulse"), ("frostPulseSpeed", "frost_pulse_hz"), ("colorTemperature", "color_temperature"),
    ("greenSaturation", "green"), ("xfadeToColor", "white_to_color"), ("warmWhite", "warm_white"), ("coolWhite", "cool_white"), ("amber", "amber"), ("ultraviolet", "uv"),
];

/// The key of a shortcut, by the name it has in a show.
fn key(b: Node) -> Result<String, String> {
    let s = b.get("trigger").and_then(|t| t.get("shortcut")).ok_or("no key")?;
    let of = |k: &str| s.get(k).or_else(|| s.entry(k));
    let flags = of("modifierFlags").and_then(Node::i64).unwrap_or(0);
    if flags & (1 << 18 | 1 << 20) != 0 {
        return Err("keys with Ctrl or Cmd belong to the menus here".into());
    }
    let c = of("charactersIgnoringModifiers").and_then(Node::str).and_then(|s| s.chars().next()).ok_or("no key")?;
    // With Shift a digit is another character, so the place on the keyboard counts.
    let digit = [29, 18, 19, 20, 21, 23, 22, 26, 28, 25].iter().position(|k| of("keyCode").and_then(Node::i64) == Some(*k));
    let name = match (c, digit) {
        (_, Some(d)) => d.to_string(),
        ('a'..='z' | 'A'..='Z', _) => c.to_ascii_uppercase().to_string(),
        ('\u{f704}'..='\u{f717}', _) => format!("F{}", c as u32 - 0xf703),
        (' ', _) => "Space".into(),
        ('\r', _) => "Enter".into(),
        (',' | '<', _) => "Comma".into(),
        ('.' | '>', _) => "Period".into(),
        ('-', _) => "Minus".into(),
        ('+', _) => "Plus".into(),
        _ => return Err(format!("the key {c:?} cannot be used here")),
    };
    Ok(format!("{}{}{name}", if flags & (1 << 19) != 0 { "Alt+" } else { "" }, if flags & (1 << 17) != 0 { "Shift+" } else { "" }))
}

fn button_cue(n: Node) -> Option<Uuid> {
    id(n.get("cue")?, "UUID")
}

/// x, y, width, height.
fn rect(n: Node) -> [f64; 4] {
    n.get("rect").map(Node::numbers).and_then(|r| r.try_into().ok()).unwrap_or_default()
}

/// A preset lists a property as defined but leaves the value out when it is
/// zero, closed or open. Without this, "dimmer at 0 %" would mean "not set".
fn fill_defaults(feature: &str, has_effect: bool, f: &mut FixtureLook) {
    let mut fill = |p: Prop, v: Value| {
        let set = f.all.contains_key(&p) || f.beams.values().any(|b| b.contains_key(&p));
        if !set {
            f.all.insert(p, v);
        }
        set
    };
    match feature {
        "Intensity" => drop(fill(Prop::Dimmer, Value::Num(0.0))),
        "Shutter" => drop(fill(Prop::Shutter, Value::State("closed".into()))),
        // An effect defines the property by itself.
        "PanTilt" if !has_effect => {
            fill(Prop::Pan, Value::Num(0.0));
            fill(Prop::Tilt, Value::Num(0.0));
        }
        _ => {
            if let Some(n) = wheel(feature, "ColorWheel") {
                fill(Prop::ColorWheel(n), Value::State("open".into()));
            } else if let Some(n) = wheel(feature, "GoboWheel") {
                fill(Prop::Gobo(n), Value::State("open".into()));
            }
        }
    }
}

/// What a property of Lightkey is about.
fn feature(name: &str) -> Option<Feature> {
    Some(match name {
        "Intensity" => Feature::Dimmer,
        "Shutter" => Feature::Shutter,
        "PanTilt" | "Speed" => Feature::Position,
        "Zoom" => Feature::Zoom,
        "Focus" => Feature::Focus,
        "Iris" => Feature::Iris,
        "Frost" => Feature::Frost,
        "Fog" => Feature::Fog,
        n if n.starts_with("Gobo") => Feature::Gobo,
        n if n.starts_with("Prism") => Feature::Prism,
        n if n.starts_with("Color") || n == "GreenSaturation" => Feature::Color,
        _ => return None,
    })
}

fn rotation(mode: i64) -> String {
    match mode {
        0 => "stopped".into(),
        1 => "rotatingCW".into(),
        2 => "rotatingCCW".into(),
        n => format!("mode{n}"),
    }
}

/// Per-wheel keys count from 0 in files; property names count from 1.
fn indexed(key: &str) -> Option<(&'static str, Prop)> {
    ["goboRotationMode", "goboRotationSpeed", "goboAngle", "prismAngle", "prismType", "prismRotationMode", "prismRotationSpeed", "rainbowSpeed",
        "goboShakeMode", "goboShakeSpeed", "goboCycleSpeed"]
        .into_iter()
        .find_map(|base| Some((base, Prop::Other(format!("{base}{}", wheel(key, base)? + 1)))))
}

/// A wheel position's colour in the notation of `DmxRange::state`.
fn slot_color(c: Node) -> Option<String> {
    let one = |c: Node| match c.get("Cmps")?.data()? {
        [r, g, b] => Some(format!("#{r:02x}{g:02x}{b:02x}")),
        _ => None,
    };
    match c.get("leftColor") {
        Some(left) => Some(format!("{}/{}", one(left)?, one(c.get("rightColor")?)?)),
        None => one(c),
    }
}

fn frost(mode: i64) -> String {
    match mode {
        0 => "linear".into(),
        1 => "pulseIncreasing".into(),
        2 => "pulseDecreasing".into(),
        10 => "off".into(),
        11 => "on".into(),
        n => format!("mode{n}"),
    }
}

fn shutter(mode: i64) -> String {
    match mode {
        0 => "closed".into(),
        1 => "open".into(),
        2 => "strobe".into(),
        3 => "pulseOpening".into(),
        4 => "pulseClosing".into(),
        5 => "pulseAlternating".into(),
        6 => "burstPulse".into(),
        9 => "syncStrobe".into(),
        10 => "randomStrobe".into(),
        19 => "randomSyncStrobe".into(),
        20 => "lightningStrobe".into(),
        23 => "randomPulseOpening".into(),
        24 => "randomPulseClosing".into(),
        25 => "randomPulseAlternating".into(),
        26 => "randomBurstPulse".into(),
        // Unknown modes still pair a preset with the right range by number.
        n => format!("mode{n}"),
    }
}

/// "gobo0" -> 0, but not "goboRotationMode0".
fn wheel(key: &str, prefix: &str) -> Option<u8> {
    key.strip_prefix(prefix)?.parse().ok()
}

/// `{component: {_0: [packed]}}`, `{split: {_0: [left, right]}}` or
/// `{dynamic: {_0: {rainbowCW: {}}}}`.
fn wheel_color(v: &plist::Value) -> Option<String> {
    fn inner<'a>(v: &'a plist::Value, k: &str) -> Option<&'a plist::Value> {
        v.as_dictionary()?.get(k)?.as_dictionary()?.get("_0")
    }
    let one = |v: &plist::Value| {
        let [r, g, b] = unpack_rgb(inner(v, "component")?.as_array()?.first()?.as_unsigned_integer()?)
            .map(|c| (c * 255.0).round() as u8);
        Some(format!("#{r:02x}{g:02x}{b:02x}"))
    };
    if let Some(d) = inner(v, "dynamic") {
        return d.as_dictionary()?.keys().next().cloned();
    }
    match inner(v, "split").map(|s| s.as_array()) {
        Some(Some(halves)) if halves.len() == 2 => Some(format!("{}/{}", one(&halves[0])?, one(&halves[1])?)),
        Some(_) => None,
        None => one(v),
    }
}

/// Plain JSON copy of a plist value; nested plists are unpacked.
/// Lightkey's own paths, by the numbers a project calls them. Read from copies
/// saved in a project. The first is the default: an effect leaves its name out.
fn built_in_paths() -> Vec<(String, Path)> {
    use PathKind::{Line, Points, Smooth};
    let small = vec![(0.0, 90.0), (60.0, 30.0), (-60.0, 30.0)];
    [
        ("", Line, small.clone()),
        ("builtin.010", Line, small),
        ("builtin.011", Smooth, vec![(90.0, 30.0), (0.0, 90.0), (-90.0, 30.0)]),
        ("builtin.020", Line, vec![(45.0, 90.0), (45.0, 45.0), (-45.0, 45.0), (-45.0, 90.0)]),
        ("builtin.022", Smooth, vec![(60.0, 45.0), (60.0, 90.0), (0.0, 90.0), (-60.0, 90.0), (-60.0, 45.0)]),
        ("builtin.040", Line, vec![(90.0, 45.0), (90.0, -45.0)]),
        ("builtin.042", Line, vec![(0.0, 45.0), (0.0, -45.0)]),
        ("builtin.044", Line, vec![(-45.0, 60.0), (45.0, 60.0)]),
        ("builtin.060", Smooth, vec![(45.0, 120.0), (-45.0, 120.0), (45.0, 45.0), (-45.0, 45.0)]),
        ("builtin.065", Smooth, vec![(60.0, 130.0), (-60.0, 130.0), (60.0, 80.0), (-60.0, 80.0), (60.0, 30.0), (-60.0, 30.0), (60.0, 55.0), (-60.0, 55.0), (60.0, 105.0), (-60.0, 105.0)]),
        ("builtin.070", Smooth, vec![(-45.0, 30.0), (-30.0, 80.0), (45.0, 30.0), (30.0, 80.0)]),
        ("builtin.080", Smooth, vec![(45.0, 90.0), (45.0, -90.0), (-45.0, 90.0), (-45.0, -90.0)]),
        ("builtin.085", Smooth, vec![(70.0, 110.0), (70.0, 30.0), (0.0, 110.0), (-70.0, 30.0), (-70.0, 110.0), (0.0, 30.0)]),
        ("builtin.086", Smooth, vec![(80.0, 30.0), (65.0, 110.0), (50.0, 30.0), (35.0, 110.0), (20.0, 30.0), (-20.0, 30.0), (-35.0, 110.0), (-50.0, 30.0), (-65.0, 110.0), (-80.0, 30.0), (0.0, 110.0)]),
        ("builtin.300", Points, vec![(60.0, 90.0), (70.0, 40.0), (-30.0, 50.0), (-70.0, 0.0), (10.0, 40.0), (-60.0, 80.0), (0.0, 70.0), (90.0, 10.0), (-80.0, 90.0), (60.0, 60.0), (40.0, 60.0), (-70.0, 30.0), (-30.0, 90.0), (90.0, 70.0)]),
    ].into_iter().map(|(id, kind, points)| (id.to_string(), Path { kind, points })).collect()
}

/// A colour of the Mac: numbers as text, grey or red, green and blue.
fn ns_color(c: Node) -> Option<[f64; 3]> {
    let numbers = |k: &str| -> Option<Vec<f64>> {
        let text = std::str::from_utf8(c.get(k)?.data()?).ok()?;
        text.trim_end_matches('\0').split_whitespace().map(|n| n.parse().ok()).collect()
    };
    match (numbers("NSRGB").as_deref(), numbers("NSWhite").as_deref()) {
        (Some([r, g, b, ..]), _) => Some([*r, *g, *b]),
        (_, Some([w, ..])) => Some([*w; 3]),
        _ => None,
    }
}

/// As a file of its own or as the bare picture in it.
fn is_jpeg_2000(data: &[u8]) -> bool {
    data.starts_with(b"\0\0\0\x0cjP  ") || data.starts_with(&[0xff, 0x4f, 0xff, 0x51])
}

/// An arc as parts of its size. The size holds only the quarters of the
/// ellipse that the arc touches: an arch is as high as half of it.
fn arc(a: f64, b: f64) -> Vec<(f64, f64)> {
    use std::f64::consts::FRAC_PI_2;
    let quarters = ((a / FRAC_PI_2 + 1e-9).floor() as i64)..=((b / FRAC_PI_2 - 1e-9).ceil() as i64);
    let ends = |f: &dyn Fn(f64) -> f64| quarters.clone().map(|q| f(q as f64 * FRAC_PI_2)).fold((f64::MAX, f64::MIN), |r, v| (r.0.min(v), r.1.max(v)));
    let ((x0, x1), (y0, y1)) = (ends(&f64::cos), ends(&f64::sin));
    (0..=48).map(|i| a + (b - a) * i as f64 / 48.0)
        .map(|t| ((t.cos() - x0) / (x1 - x0).max(1e-6) - 0.5, (t.sin() - y0) / (y1 - y0).max(1e-6) - 0.5)).collect()
}

/// Replaces the references of an archive converted by `json` with their targets.
fn unarchive(j: &J) -> J {
    fn go(j: &J, objects: &[J], depth: usize) -> J {
        if depth > MAX_DEPTH {
            return J::Null;
        }
        match j {
            J::Object(o) => {
                if let Some(target) = o.get("ref").and_then(J::as_u64) {
                    return objects.get(target as usize).map_or(J::Null, |t| go(t, objects, depth + 1));
                }
                if let (Some(J::Array(k)), Some(J::Array(v))) = (o.get("NS.keys"), o.get("NS.objects")) {
                    return J::Object(k.iter().zip(v)
                        .filter_map(|(k, v)| {
                            let k = go(k, objects, depth + 1);
                            let k = k.as_str().map(str::to_string).or_else(|| Some(k.as_f64()?.to_string()))?;
                            Some((k, go(v, objects, depth + 1)))
                        })
                        .collect());
                }
                if let Some(J::Array(v)) = o.get("NS.objects") {
                    return J::Array(v.iter().map(|v| go(v, objects, depth + 1)).collect());
                }
                if o.contains_key("$objects") {
                    return unarchive(j);
                }
                J::Object(o.iter().filter(|(k, _)| *k != "$class").map(|(k, v)| (k.clone(), go(v, objects, depth + 1))).collect())
            }
            J::Array(a) => J::Array(a.iter().map(|v| go(v, objects, depth + 1)).collect()),
            _ => j.clone(),
        }
    }
    match j["$objects"].as_array() {
        Some(objects) => go(&j["$top"]["root"], objects, 0),
        None => j.clone(),
    }
}

fn curve(j: &J) -> Option<Curve> {
    points(&j["curveData"])
}

fn points(data: &J) -> Option<Curve> {
    let points: Vec<(f64, f64)> = data["controlPoints"].as_array()?.iter()
        .map(|p| Some((p["x"].as_f64()?, p["y"].as_f64()?)))
        .collect::<Option<_>>()?;
    let curved = data["segmentTypes"].as_array().into_iter().flatten().map(|t| t.get("curved").is_some()).collect();
    (points.len() > 1).then_some(Curve { points, curved })
}

/// One sample of a pattern: a level, or a colour in bytes.
fn sample(j: &J) -> Option<Value> {
    if let Some(n) = j.as_f64() {
        return Some(Value::Num(n));
    }
    let c: Vec<f64> = j["color"]["Cmps"].as_array()?.iter().filter_map(J::as_f64).collect();
    Some(Value::Rgb([*c.first()?, *c.get(1)?, *c.get(2)?].map(|v| v / 255.0)))
}

/// `None` for patterns we do not know. Missing parameters take Lightkey's defaults.
fn pattern(p: &J) -> Option<Pattern> {
    let or = |k: &str, default: f64| p[k].as_f64().or_else(|| p[k].as_str()?.parse().ok()).unwrap_or(default);
    let on = |k: &str| p[k].as_bool().unwrap_or(false);
    Some(match or("pattern", 1000.0) as i64 {
        1000 => Pattern::Chase {
            shift: or("chaseShift", 1.0), delay: or("chaseDelay", 0.0),
            smooth: or("chaseSmoothness", 0.0), steps: or("chaseStepsPerValue", 1.0),
        },
        1050 => Pattern::Scanner {
            length: or("scannerLength", 5.0).max(1.0), overshoot: or("scannerOvershoot", 0.0),
            fringe: or("scannerSmoothness", 0.0), noise: or("scannerNoise", 0.0),
        },
        1070 => Pattern::YoYo { center: or("yoYoCenter", 0.5), steepness: or("yoYoSteepness", 1.0) },
        1100 => Pattern::Fill,
        3000 => Pattern::Rain {
            length: or("rainLength", 5.0).max(1.0), distance: or("rainDistance", 5.0).max(0.0),
            fringe: or("rainSmoothness", 1.0), noise: or("rainNoise", 0.0),
        },
        3005 => Pattern::Meteor {
            length: or("meteorLength", 2.0).max(1.0), distance: or("meteorDistance", 10.0).max(0.0), trail: or("meteorTrail", 0.5),
        },
        4000 => Pattern::Fire { speed: or("fireSpeed", 0.5), cooling: or("fireCooling", 0.5), sparking: or("fireSparking", 0.5) },
        4500 => Pattern::Jellyfish {
            count: or("jellyfishCount", 10.0), size: or("jellyfishSize", 0.5), speed: or("jellyfishSpeed", 0.5),
            fringe: or("jellyfishSmoothness", 1.0), palette: on("jellyfishUseValuesAsPalette"),
        },
        5000 => Pattern::Snakes {
            length: (or("snakesMinLength", 5.0), or("snakesMaxLength", 20.0)),
            distance: (or("snakesMinDistance", 2.0), or("snakesMaxDistance", 8.0)),
            speed: or("snakesSpeed", 0.5), fringe: or("snakesSmoothness", 0.0), noise: or("snakesNoise", 0.0),
        },
        _ => return None,
    })
}

/// Splits a name into words and numbers, so L2 sorts before L10.
fn natural(name: &str) -> Vec<(String, u64)> {
    let mut out: Vec<(String, u64)> = vec![(String::new(), 0)];
    let mut digits = false;
    for c in name.to_lowercase().chars() {
        if let Some(d) = c.to_digit(10) {
            let last = out.last_mut().expect("never empty");
            last.1 = last.1.saturating_mul(10).saturating_add(d as u64);
            digits = true;
        } else {
            if std::mem::take(&mut digits) {
                out.push((String::new(), 0));
            }
            out.last_mut().expect("never empty").0.push(c);
        }
    }
    out
}

fn json(v: &plist::Value, depth: usize) -> serde_json::Value {
    if depth > MAX_DEPTH {
        return J::Null;
    }
    match v {
        plist::Value::Array(a) => J::Array(a.iter().map(|v| json(v, depth + 1)).collect()),
        plist::Value::Dictionary(d) => J::Object(d.iter().map(|(k, v)| (k.clone(), json(v, depth + 1))).collect()),
        // Colours are a few plain bytes, anything longer is another plist.
        plist::Value::Data(b) if b.len() <= 16 => J::Array(b.iter().map(|b| (*b).into()).collect()),
        plist::Value::Data(b) => plist::from_bytes::<plist::Value>(b).map_or(J::Null, |v| json(&v, depth + 1)),
        plist::Value::Uid(u) => serde_json::json!({ "ref": u.get() }),
        plist::Value::String(s) => J::String(s.clone()),
        plist::Value::Boolean(b) => J::Bool(*b),
        v => number(v).and_then(serde_json::Number::from_f64).map_or(J::Null, J::Number),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn reader(xs: &[f64]) -> (Reader, Vec<Uuid>) {
        let ids: Vec<Uuid> = (1..=xs.len() as u128).map(Uuid::from_u128).collect();
        let fixtures = ids.iter().zip(xs).map(|(id, x)| Fixture {
            id: *id,
            name: String::new(),
            profile: Uuid::nil(),
            mode: 0,
            universe: 1,
            address: 0,
            pixels: 1,
            columns: 0,
            ignores_master: false, disabled: false, hue: None,
            pan_limits: (None, None),
            tilt_limits: (None, None),
            placement: Some(Placement { x: *x, y: 0.0, height_m: None, home_deg: 0.0, rotation_deg: 0.0, pan_inverted: false, size: (0.0, 0.0), line: vec![] }),
        }).collect();
        let show = Show { fixtures, ..Show::default() };
        (Reader { show, warn: BTreeMap::new(), groups: 0, paths: HashMap::new(), sets: vec![] }, ids)
    }

    #[test]
    fn templates_stored_lights_and_curves() {
        use serde_json::json;
        let (mut r, lights) = reader(&[10.0, 20.0, 30.0]);
        let line = json!({ "controlPoints": [{ "x": 0, "y": 0 }, { "x": 0.25, "y": 1 }, { "x": 1, "y": 1 }], "segmentTypes": [{ "straight": {} }, { "straight": {} }] });
        let template = |name: &str, class: &str, order: J, leds: u8| json!({
            "name": name, "effectClass": class, "feature": "Intensity", "pixelOrder": order, "pixelOrderGranularity": leds,
            "parameters": { "NS.keys": ["duration", "wrappedCurve0", "shift0"], "NS.objects": [5, { "curveData": line }, 0.25] },
        });
        let top = json!({
            "fixtureStorageStage": { "items": { "NS.objects": [{ "fixture": { "UUID": lights[2].to_string() } }] } },
            "effectTemplates": { "NS.objects": [
                template("Swell", "LXCurveEffect", json!({ "type": 65537, "options": 0, "blockSize": 1 }), 1),
                template("Plain", "LXCurveEffect", json!("$null"), 0),
                template("Odd", "LXSomethingNew", json!("$null"), 0),
            ] },
        });
        let a = archive(&top);
        r.stored(&a);
        assert_eq!(r.show.fixtures.iter().map(|f| f.disabled).collect::<Vec<_>>(), [false, false, true]);
        r.templates(&a);
        let t = &r.show.templates;
        assert_eq!(t.iter().map(|t| t.name.as_str()).collect::<Vec<_>>(), ["Swell", "Plain"]);
        assert_eq!(t[0].effect.order, Some(Order { by: By::RightToLeft, start: Start::End, leds: true }));
        assert_eq!(t[1].effect.order, Some(Order::default()));
        assert_eq!(t[0].effect.length, EffectLength::Seconds(5.0));
        // What is set from light to light stays, however many get the effect.
        let mut e = t[1].effect.clone();
        e.arrange(&r.show, &lights.iter().copied().collect(), Order::default());
        let EffectShape::Level { shift, curve, .. } = &e.shape else { panic!("{:?}", e.shape) };
        assert_eq!((*shift, curve.points[1], e.fixtures.len()), (0.25, (0.25, 1.0), 3));
        assert_eq!(r.warn.keys().filter(|w| w.contains("Odd")).count(), 1);
        assert!(!r.warn.keys().any(|w| w.contains("direction")));

        // One fade from cue to cue, for a cue in a list and for a step.
        let data = json!({ "items": [{ "criteria": { "features": [], "fixtureIDs": [] }, "curve": line },
            { "criteria": { "features": ["Speed", "PanTilt"], "fixtureIDs": [] }, "curve": line }] });
        let top = json!({ "cue": { "UUID": Uuid::from_u128(70).to_string(), "name": "One", "fadeDuration": 2, "fadeConfigurationData": { "DATA": data } } });
        let a = archive(&top);
        let id = r.cue(a.top("cue").unwrap(), [0; 3], None, false, true).unwrap();
        let c = &r.show.cues[&id];
        assert_eq!(c.fade_in_curve.as_ref().unwrap().points[1], (0.25, 1.0));
        assert_eq!((&c.fade_in_curve, &c.fade_in_parts), (&c.fade_out_curve, &c.fade_out_parts));
        assert_eq!(c.fade_out_parts[0].features, [Feature::Position]);
    }

    #[test]
    fn turning_gobos() {
        let (mut r, _) = reader(&[]);
        let mut store = plist::Dictionary::new();
        for (k, v) in [("goboRotationMode0", 3), ("prismRotationMode0", 10), ("prismAngle0", 90)] {
            store.insert(k.into(), v.into());
        }
        let p = r.props(&store);
        let get = |k: &str| p[&Prop::Other(k.into())].clone();
        assert_eq!((get("goboRotationMode1"), get("prismRotationMode1")), (Value::State("bouncing".into()), Value::State("indexed".into())));
        assert_eq!(get("prismAngle1"), Value::Num(90.0));
        assert!(r.warn.is_empty());
    }

    /// As Lightkey 6 saved it for a laser: sound mode, pattern 142 and 10 % to one side.
    #[test]
    fn settings_people_named() {
        let (mut r, _) = reader(&[]);
        let range = |from, to, state: Option<&str>, more: bool| DmxRange { from, to, state: state.map(String::from), physical: more.then_some((0.0, 1.0)) };
        let channel = |offset, name: &str, ranges| Channel { offset, function: Function::Extra(name.into()), beams: vec![], ranges, when: None };
        let channels = vec![
            Channel { offset: 0, function: Function::Dimmer, beams: vec![], ranges: vec![range(0, 255, None, false)], when: None },
            channel(1, "Pattern", vec![range(0, 0, None, false), range(0, 255, None, true)]),
            channel(2, "X", vec![range(5, 5, None, false), range(0, 10, Some("Middle"), false), range(11, 255, Some("Aside"), true)]),
        ];
        let id = Uuid::from_u128(7);
        r.show.profiles.insert(id, Profile {
            id, manufacturer: String::new(), name: "Laser".into(), comments: None, pan_range: 0.0, tilt_range: 0.0, per_pixel: false,
            columns: 0, rings: vec![], modes: vec![Mode { name: None, footprint: 3, channels }],
        });
        let key = |c: u16| format!("custom--{}--0--{c}", id.to_string().to_uppercase());
        let pair = |a: i64, b: f64| plist::Value::Array(vec![a.into(), b.into()]);
        let mut d = plist::Dictionary::new();
        d.insert(key(1), pair(0, 0.5583));
        d.insert(key(2), pair(1, 0.1));
        let p = r.props(&d);
        assert_eq!(p.get(&extra::choice("Pattern")), Some(&Value::Num(0.5583)));
        assert_eq!(p.get(&extra::choice("X")), Some(&Value::State("Aside".into())));
        assert_eq!(p.get(&extra::amount("X")), Some(&Value::Num(0.1)));
        assert_eq!(p.len(), 3);
        // The first setting has no "how much"; the dimmer and other lights are not meant.
        assert_eq!(r.own_setting(&key(2), 0.0, 0.0), [(extra::choice("X"), Value::State("Middle".into()))]);
        assert!(r.own_setting(&key(0), 0.0, 0.0).is_empty() && r.own_setting(&key(2), 9.0, 0.0).is_empty());
        assert!(r.own_setting("custom--x--0--1", 0.0, 0.0).is_empty() && r.warn.is_empty());
    }

    #[test]
    fn built_in_paths_are_complete() {
        let paths = built_in_paths();
        // Fourteen, and the default once more without its name.
        assert_eq!(paths.len(), 15);
        paths.iter().for_each(|(id, p)| p.check().unwrap_or_else(|e| panic!("{id}: {e}")));
        assert_eq!(paths[0].1.points, paths[1].1.points);
        assert!(paths.iter().skip(1).all(|(id, _)| id.starts_with("builtin.")));
    }

    #[test]
    fn arches_are_as_high_as_in_lightkey() {
        let near = |a: (f64, f64), b: (f64, f64)| (a.0 - b.0).abs() < 0.01 && (a.1 - b.1).abs() < 0.01;
        // The outer arch of the demo project ends at -103.6 of -1 to -119.
        let l = arc(7.531f64.to_radians(), 172.334f64.to_radians());
        assert!(near(l[0], (0.4957, 0.131 - 0.5)) && near(l[24], (0.0, 0.5)), "{l:?}");
        // A whole one fills its box.
        let l = arc(0.0, std::f64::consts::TAU);
        assert!(near(l[0], (0.5, 0.0)) && near(l[12], (0.0, 0.5)) && near(l[36], (0.0, -0.5)));
    }

    /// An archive with everything written in place. `DATA` marks a plist in a plist.
    fn archive(top: &J) -> Archive {
        use plist::Value as P;
        fn plain(v: &J) -> P {
            match v {
                J::Object(o) if o.contains_key("DATA") => {
                    let mut b = vec![];
                    plain(&o["DATA"]).to_writer_xml(&mut b).unwrap();
                    P::Data(b)
                }
                J::Object(o) => P::Dictionary(o.iter().map(|(k, v)| (k.clone(), plain(v))).collect()),
                J::Array(a) => P::Array(a.iter().map(plain).collect()),
                J::String(s) => match Uuid::parse_str(s) {
                    Ok(u) => P::Dictionary([("NS.uuidbytes".to_string(), P::Data(u.as_bytes().to_vec()))].into_iter().collect()),
                    Err(_) => P::String(s.clone()),
                },
                J::Bool(b) => P::Boolean(*b),
                v => P::Real(v.as_f64().unwrap()),
            }
        }
        let root: plist::Dictionary = [("$objects".to_string(), P::Array(vec![P::String("$null".into())])), ("$top".to_string(), plain(top))].into_iter().collect();
        let mut file = vec![];
        P::Dictionary(root).to_writer_xml(&mut file).unwrap();
        Archive::parse(&file).unwrap()
    }

    #[test]
    fn effect_order() {
        let (mut r, ids) = reader(&[30.0, 10.0, 20.0, 40.0]);
        // Numbers arrive as floats from `json`.
        let mut get = |o: J| -> Vec<(u128, f64, bool)> {
            r.order(&o, ids.iter().map(|id| (*id, vec![])).collect()).iter().map(|f| (f.id.as_u128(), f.index, f.mirrored)).collect()
        };
        assert_eq!(get(serde_json::json!({ "type": 65536.0 })),
            [(2, 0.0, false), (3, 1.0, false), (1, 2.0, false), (4, 3.0, false)]);
        assert_eq!(get(serde_json::json!({ "type": 65536.0, "options": 259.0 })),
            [(2, 1.5, true), (3, 0.5, true), (1, 0.5, false), (4, 1.5, false)]);
        let custom = serde_json::json!({ "type": 524288.0, "orderedPixelRefs": [
            1.0, [{ "fixtureID": ids[0].to_string() }], 0.0, [{ "fixtureID": ids[3].to_string() }],
            2.0, [{ "fixtureID": ids[1].to_string() }], 5.0, [{ "fixtureID": ids[2].to_string() }]] });
        assert_eq!(get(custom), [(4, 0.0, false), (1, 1.0, false), (2, 2.0, false), (3, 5.0, false)]);
        assert!(r.warn.is_empty());
    }

    /// Three strips of two pixels, L8 low and left, L9 above L10 on the right.
    /// The places are what Lightkey 6.0.2 gave the same pixels.
    #[test]
    fn pixel_order() {
        let (mut r, ids) = reader(&[115.0, 115.0, 100.0]);
        let mode = Mode { name: None, footprint: 3, channels: vec![] };
        r.show.profiles.insert(Uuid::nil(), Profile { columns: 0,
            id: Uuid::nil(), manufacturer: String::new(), name: String::new(), comments: None,
            pan_range: 0.0, tilt_range: 0.0, per_pixel: true, rings: vec![], modes: vec![mode],
        });
        for (f, (name, address, x, top)) in r.show.fixtures.iter_mut().zip([("L9", 0, 115.0, 50.0), ("L10", 6, 115.0, 9.0), ("L8", 12, 100.0, 9.0)]) {
            (f.name, f.address, f.pixels) = (name.into(), address, 2);
            f.placement.as_mut().unwrap().line = vec![(x, top), (x, top - 41.0)];
        }
        let pixels: Vec<(Uuid, Vec<u16>)> = [2, 0, 1].iter().flat_map(|i| [(ids[*i], vec![0]), (ids[*i], vec![1])]).collect();
        // L8, L9, L10 with two pixels each.
        let mut get = |o: J| -> Vec<i64> {
            let got = r.order(&o, pixels.clone());
            pixels.iter().map(|p| got.iter().find(|f| (f.id, &f.beams) == (p.0, &p.1)).unwrap().index as i64).collect()
        };
        for (kind, want) in [
            (0x20400, [0, 1, 2, 3, 4, 5]), (0x20800, [5, 4, 3, 2, 1, 0]), (0x30400, [4, 5, 0, 1, 2, 3]), (0x30800, [1, 0, 5, 4, 3, 2]),
            (65536, [0, 0, 1, 1, 1, 1]), (65537, [1, 1, 0, 0, 0, 0]), (65538, [1, 0, 3, 2, 1, 0]), (65539, [2, 3, 0, 1, 2, 3]),
        ] {
            assert_eq!(get(serde_json::json!({ "type": kind as f64 })), want, "{kind:#x}");
        }
        assert_eq!(get(serde_json::json!({ "type": 65539.0, "blockSize": 2.0 })), [1, 1, 0, 0, 1, 1]);
        assert_eq!(get(serde_json::json!({ "type": 132096.0, "options": 256.0 })), [2, 1, 0, 0, 1, 2]);
        assert_eq!(get(serde_json::json!({ "type": 132096.0, "options": 512.0 })), [0, 1, 2, 2, 1, 0]);
    }

    /// The way Lightkey 4 writes them, seen in a project with one of each kind.
    #[test]
    fn midi_and_keys() {
        use serde_json::json;
        let binding = |trigger: J, params: J| {
            let (keys, values): (Vec<J>, Vec<J>) = params.as_object().unwrap().iter().map(|(k, v)| (J::from(k.as_str()), v.clone())).unzip();
            json!({ "trigger": trigger, "action": { "params": { "NS.keys": keys, "NS.objects": values } } })
        };
        let (mut r, lights) = reader(&[1.0, 2.0]);
        r.show.add_page("One");
        let c = r.show.add_button(0, "Red", vec![], None).unwrap();
        let of = r.show.cues[&c].modifiers.id;
        r.show.cues.get_mut(&c).unwrap().modifiers.values.insert(Modifier::Speed, 1.0);
        let (cue, all) = (c.to_string(), "LXAllCuesPlaceholderObject");
        let cc = |kind: u8, n: u8| json!({ "triggerType": kind, "commandType": 191, "channel": 0, "controllerNumber": n, "controllerValue": 10, "feedbackType": 0 });
        let with = |mut t: J, k: &str, v: J| { t[k] = v; t };
        let pad = |v: u8| with(cc(0, 80), "controllerValue", json!(v));
        let midi = [
            binding(with(with(with(cc(1, 7), "fourteenBit", json!(true)), "inverted", json!(true)), "shift", json!(1)), json!({ "type": "MasterIntensity" })),
            binding(with(cc(2, 27), "wheelSensitivity", json!(0.03)), json!({ "type": "ChangeCueModifier", "cueUUID": cue, "metaModifier": "speed" })),
            binding(with(cc(1, 26), "feedbackType", json!(1)), json!({ "type": "SetBeat", "minBPM": 60, "maxBPM": 180 })),
            binding(json!({ "triggerType": 1, "commandType": 239, "channel": 2 }), json!({ "type": "ChangeCueModifier", "cueUUID": all, "metaModifier": "intensity" })),
            binding(with(pad(127), "onOff", json!(true)), json!({ "type": "ToggleCue", "cueUUID": cue, "activationBehavior": 1 })),
            binding(pad(5), json!({ "type": "ResetCueModifier", "cueUUID": cue, "metaModifier": "speed", "resetMode": 1 })),
            binding(pad(127), json!({ "type": "Shift" })),
            binding(cc(1, 25), json!({ "type": "ChangeFixtureProperty", "property": "zoomAngle" })),
            // These cannot come along.
            binding(cc(1, 28), json!({ "type": "ChangeCueModifier", "cueUUID": cue, "metaModifier": "hue" })),
            binding(cc(1, 29), json!({ "type": "TapBeat" })),
            binding(pad(127), json!({ "type": "SelectConfiguration" })),
        ];
        let own = |kind: u8, on: &[(&str, u8)], off: &[(&str, u8)]| {
            let mut t = json!({ "triggerType": 0, "commandType": 159, "channel": 0, "note": 50 + kind, "feedbackType": kind });
            for (state, all) in [("active", on), ("inactive", off)] {
                all.iter().for_each(|(k, v)| t[format!("{state}Feedback{k}")] = json!(v));
            }
            t
        };
        let set = |to: String| json!({ "type": "SelectConfiguration", "categoryID": "LXMIDIBindingsCategory", "configurationUUID": to });
        let second = [
            binding(own(2, &[("Note", 52), ("Velocity", 21)], &[("Note", 52), ("Velocity", 9)]), json!({ "type": "ChangeFixtureProperty", "property": "color0", "option": 2 })),
            binding(own(3, &[("Note", 53), ("Velocity", 5)], &[("Note", 53), ("Velocity", 9)]), json!({ "type": "ChangeFixtureProperty", "property": "gobo0", "option": "previousGobo" })),
            binding(own(4, &[("ControllerNumber", 7), ("ControllerValue", 5)], &[("ControllerNumber", 7), ("ControllerValue", 1)]), set("LXPreviousConfigurationPlaceholderObject".into())),
            binding(own(5, &[("ProgramNumber", 3)], &[("ProgramNumber", 4)]), set(Uuid::from_u128(9).to_string())),
            binding(cc(1, 40), json!({ "type": "ChangeFixtureProperty", "property": "hue" })),
        ];
        let stroke = |c: &str, code: u8, flags: u32| json!({ "triggerType": 0, "shortcut": { "charactersIgnoringModifiers": c, "keyCode": code, "modifierFlags": flags } });
        let keys = [
            binding(stroke("k", 40, 0), json!({ "type": "SelectFixtures", "fixtureUUIDs": ["LXAllFixturesPlaceholderObject"] })),
            binding(stroke("L", 37, 1 << 17), json!({ "type": "SelectFixtures", "fixtureUUIDs": [lights[1].to_string()] })),
            binding(stroke("!", 18, 1 << 17), json!({ "type": "TapBeat" })),
            binding(stroke("\u{f708}", 96, 1 << 19), json!({ "type": "SelectLivePage", "livePageUUID": "LXNextLivePagePlaceholderObject" })),
            binding(stroke("s", 1, 1 << 20), json!({ "type": "TapBeat" })),
        ];
        let named = |id: u128, name: &str, b: &[J]| json!({ "UUID": Uuid::from_u128(id).to_string(), "name": name, "bindings": b });
        let config = |b: &[J]| named(9, "Default", b);
        let top = json!({
            "MIDIBindingsCategory": { "currentConfiguration": config(&[]), "configurations": [config(&midi), named(10, "default", &second)] },
            "keyBindingsCategory": { "currentConfiguration": config(&keys) },
        });
        r.bindings(&archive(&top));

        let cc = |cc, value| Control::Cc { channel: 1, cc, value };
        assert_eq!((r.show.midi_sets.clone(), r.show.first_set()), (vec!["Default".to_string(), "default 2".into()], "Default"));
        let note = |note, velocity| Some(Message::Note { channel: 1, note, velocity });
        let program = |program| Some(Message::Program { channel: 1, program });
        let value = |value| Some(Message::Cc { channel: 1, cc: 7, value });
        let new = |n, a, lit, unlit| Binding { set: "default 2".into(), lit, unlit, ..Binding::new(None, Control::Note { channel: 1, note: n }, a) };
        let choose = |property: &str, to| Action::Choose { property: property.into(), to, lights: None };
        assert_eq!(r.show.midi.split_off(8), [
            new(52, choose("color_wheel", Choice::Number(3)), note(52, 21), note(52, 0)),
            new(53, choose("gobo", Choice::Back), note(53, 5), note(53, 9)),
            new(54, Action::ControlSetStep { back: true }, value(5), value(1)),
            new(55, Action::ControlSet { name: "Default".into() }, program(3), program(4)),
            Binding { set: "default 2".into(), ..Binding::new(None, cc(40, None), Action::Property { property: "hue".into(), lights: None }) },
        ]);
        let new = |c, a| Binding { set: "Default".into(), ..Binding::new(None, c, a) };
        assert_eq!(r.show.midi, [
            Binding { fine: true, inverted: true, shift: true, ..new(cc(7, None), Action::Master) },
            Binding { steps: true, speed: 3.0, ..new(cc(27, None), Action::Modifier { of, modifier: Modifier::Speed }) },
            Binding { feedback: false, ..new(cc(26, None), Action::Tempo { low: 60.0, high: 180.0 }) },
            new(Control::Pitch { channel: 3 }, Action::Everywhere { modifier: Modifier::Dimmer }),
            Binding { latch: true, ..new(cc(80, None), Action::Cue { cue: c, how: How::Hold }) },
            new(cc(80, Some(5)), Action::ResetModifier { of: Some(of), modifier: Modifier::Speed, start: true }),
            new(cc(80, None), Action::Shift),
            new(cc(25, None), Action::Property { property: "zoom".into(), lights: None }),
        ]);
        let key = |k: &str, action| Shortcut { key: k.into(), action };
        assert_eq!(r.show.keys, [
            key("K", Action::Select { what: Pick::All }),
            key("Shift+L", Action::Select { what: Pick::These(vec![lights[1]]) }),
            key("Shift+1", Action::Tap),
            key("Alt+F5", Action::PageStep { back: false }),
        ]);
        assert_eq!(r.warn.len(), 4, "{:?}", r.warn);
    }

    #[test]
    fn a_lighting_desk() {
        use serde_json::json;
        let (mut r, _) = reader(&[1.0]);
        // Bytes with a sign, as Lightkey 6 saves them.
        let on = |kind: u8, channel: u16, from: i32, to: i32, more: bool, action: &str| json!({
            "trigger": { "triggerType": kind, "channel": channel, "universeIndex": 2, "inverted": more, "$0": { "$0": from, "$1": to, "NS.count": 2 } },
            "action": { "params": { "NS.keys": ["type"], "NS.objects": [action] } },
        });
        let now = json!({ "UUID": Uuid::from_u128(1).to_string(), "bindings": [
            on(0, 2, 4, 4, false, "FreezeOutput"), on(1, 1, 0, -1, true, "MasterIntensity"), on(1, 511, -128, -1, false, "MasterIntensity"), on(0, 512, 0, 0, false, "FreezeOutput"),
        ] });
        r.bindings(&archive(&json!({ "DMXBindingsCategory": { "currentConfiguration": now, "configurations": [now] } })));
        let new = |channel, value, action| Binding { feedback: false, ..Binding::new(Some("DMX".into()), Control::Dmx { universe: 2, channel, value }, action) };
        assert_eq!(r.show.midi, [
            new(3, Some(4), Action::Freeze),
            Binding { inverted: true, ..new(2, None, Action::Master) },
            Binding { range: Some([128, 255]), ..new(512, None, Action::Master) },
        ]);
        assert_eq!(r.warn.len(), 1, "{:?}", r.warn);
    }
}
