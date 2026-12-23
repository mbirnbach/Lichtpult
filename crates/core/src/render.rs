//! Logical values -> DMX bytes for one fixture. The only place that knows
//! about DMX ranges.
//!
//! Defaults, scales and rounding match what Lightkey 6.0.2 sends, measured from
//! its Art-Net output (docs/lightkey-format.md).

use crate::{extra::{amount, choice, command}, model::*};

/// Shakes per second at the end of a range that does not say.
pub const SHAKES: f64 = 10.0;

fn high(frac: f64) -> u8 {
    ((frac.clamp(0.0, 1.0) * 65535.0) as u16 >> 8) as u8
}

fn low(frac: f64) -> u8 {
    ((frac.clamp(0.0, 1.0) * 65535.0) as u16 & 0xff) as u8
}

fn in_range(r: &DmxRange, frac: f64) -> u8 {
    match (r.from, r.to) {
        // A whole channel is the top half of a 16-bit value.
        (0, 255) => high(frac),
        (255, 0) => high(1.0 - frac),
        (a, b) => (a as f64 + (b as f64 - a as f64) * frac.clamp(0.0, 1.0)) as u8,
    }
}

fn centre(r: &DmxRange) -> u8 {
    in_range(r, 0.5)
}

/// Where `v` falls in the range's physical span, or in `default` if it has none.
fn scaled(r: &DmxRange, v: f64, default: (f64, f64)) -> u8 {
    let (a, b) = r.physical.unwrap_or(default);
    in_range(r, if a == b { 0.0 } else { (v - a) / (b - a) })
}

fn hex(s: &str) -> Option<[f64; 3]> {
    let n = u32::from_str_radix(s.strip_prefix('#').filter(|h| h.len() == 6)?, 16).ok()?;
    Some([16, 8, 0].map(|b| ((n >> b) & 255) as f64))
}

/// The wheel position showing `want`, or the closest one with as many colours.
fn wheel_slot<'a>(ranges: &'a [DmxRange], want: &str) -> Option<&'a DmxRange> {
    let named = |s: &str| ranges.iter().find(|r| r.state.as_deref() == Some(s));
    if let Some(r) = named(want) {
        return Some(r);
    }
    let parse = |s: &str| s.split('/').map(hex).collect::<Option<Vec<_>>>();
    let want = parse(want)?;
    ranges.iter()
        .filter_map(|r| Some((parse(r.state.as_deref()?)?, r)))
        .filter(|(c, _)| c.len() == want.len())
        .map(|(c, r)| {
            let d: f64 = c.iter().flatten().zip(want.iter().flatten()).map(|(a, b)| (a - b).powi(2)).sum();
            (d, r)
        })
        .min_by(|a, b| a.0.total_cmp(&b.0))
        .map(|(_, r)| r)
}

/// Ways to flash at random. Their speed is a share, 0..1; that of all others
/// is in flashes or pulses per second.
pub fn random_shutter(state: &str) -> bool {
    state.starts_with("random") || state == "lightningStrobe"
}

/// Pulses of the shutter or the frost, which have a speed of their own.
pub fn pulses(state: &str) -> bool {
    state.starts_with("pulse") || state == "burstPulse" || state.starts_with("random") && state.contains("Pulse")
}

/// Hertz of slow and fast where a light type says nothing about pulses.
pub const PULSES: (f64, f64) = (1.0, 10.0);

/// Writes a fixture into `dmx`. `value(beam, prop)` returns the resolved value.
pub fn render_fixture<'a>(
    show: &Show,
    fixture: &Fixture,
    master: f64,
    value: impl Fn(u16, &Prop) -> Option<&'a Value>,
    dmx: &mut [u8; 512],
) {
    let Some((profile, mode)) = show.mode(fixture) else { return };
    let master = if fixture.ignores_master { 1.0 } else { master };
    // Some programs give channels another job. In a blackout no program runs,
    // as nothing else could make the light dark.
    let changes = mode.channels.iter().any(|c| c.when.is_some());
    let decides = |n: &str| changes && mode.channels.iter().any(|c| c.when.as_ref().is_some_and(|w| w.setting == n));
    let repeats = if profile.per_pixel { fixture.pixels } else { 1 };

    for pixel in 0..repeats {
        // Several functions can share a channel (gobo angle and rotation).
        // Driven functions beat parked ones.
        let mut driven = vec![false; mode.footprint as usize];
        for ch in &mode.channels {
            let beam = if profile.per_pixel { pixel } else { ch.beams.first().copied().unwrap_or(0) };
            let holds = |w: &When| master > 0.0 && matches!(value(beam, &choice(&w.setting)), Some(Value::State(s)) if w.choices.contains(s));
            let counts = |c: &Channel| !changes || match &c.when {
                Some(w) => holds(w),
                None => !mode.channels.iter().any(|o| o.offset == c.offset && o.when.as_ref().is_some_and(holds)),
            };
            if !counts(ch) {
                continue;
            }
            let has = |f: Function| mode.channels.iter().any(|c| c.function == f && counts(c));
            let has_dimmer = has(Function::Dimmer);
            let num = |p: Prop, default: f64| value(beam, &p).and_then(Value::num).unwrap_or(default);
            let state = |p: Prop| match value(beam, &p) {
                Some(Value::State(s)) => Some(s.as_str()),
                _ => None,
            };
            let numbered = |name: &str, n: u8| Prop::Other(format!("{name}{}", n + 1));
            let first = ch.ranges.first();
            let named = |s: &str| ch.ranges.iter().find(|r| r.state.as_deref() == Some(s));
            let whole = |x: f64| first.map(|r| in_range(r, x));
            // Coarse/fine pairs share one 16-bit number.
            let wide = |x: f64, fine: Function| if has(fine) { Some(high(x)) } else { whole(x) };

            let dimmer = || (num(Prop::Dimmer, 0.0) * master).clamp(0.0, 1.0);
            let angle = |a: f64, range: f64, limits: (Option<f64>, Option<f64>)| {
                let a = a.max(limits.0.unwrap_or(f64::MIN)).min(limits.1.unwrap_or(f64::MAX));
                if range > 0.0 { 0.5 + a / range } else { 0.5 }
            };
            let pan = || angle(num(Prop::Pan, 0.0), profile.pan_range, fixture.pan_limits);
            // Unset, a head rests level with its base rather than straight up.
            let tilt = || angle(num(Prop::Tilt, 90.0), profile.tilt_range, fixture.tilt_limits);
            let zoom = || {
                let range = mode.channels.iter()
                    .filter(|c| c.function == Function::Zoom)
                    .find_map(|c| c.ranges.first()?.physical);
                match (value(beam, &Prop::Zoom).and_then(Value::num), range) {
                    (Some(z), Some((a, b))) if a != b => (z - a) / (b - a),
                    _ => 1.0,
                }
            };
            let wheel_open = |f: Function, p: Prop| {
                let ranges = mode.channels.iter().find(|c| c.function == f).map(|c| &c.ranges);
                match (ranges, state(p)) {
                    (Some(r), Some(s)) => !r.iter().any(|r| r.state.as_deref() == Some(s)),
                    _ => true,
                }
            };
            let spin = |mode: Option<&str>, speed: f64, max: f64| {
                mode.and_then(named).map(|r| scaled(r, speed, (0.0, max)))
            };

            let out = match &ch.function {
                Function::Dimmer => wide(dimmer(), Function::DimmerFine),
                Function::DimmerFine => Some(low(dimmer())),
                Function::Pan => wide(pan(), Function::PanFine),
                Function::PanFine => Some(low(pan())),
                Function::Tilt => wide(tilt(), Function::TiltFine),
                Function::TiltFine => Some(low(tilt())),
                Function::Zoom => wide(zoom(), Function::ZoomFine),
                Function::ZoomFine => Some(low(zoom())),
                Function::Focus => wide(num(Prop::Focus, 0.5), Function::FocusFine),
                Function::FocusFine => Some(low(num(Prop::Focus, 0.5))),
                Function::Iris => wide(num(Prop::Iris, 1.0), Function::IrisFine),
                Function::IrisFine => Some(low(num(Prop::Iris, 1.0))),
                Function::Frost => {
                    let now = state(Prop::Other("frostState".into()));
                    let amount = match now {
                        Some("off") => 0.0,
                        Some("on") => 1.0,
                        _ => num(Prop::Frost, 0.0),
                    };
                    let speed = num(Prop::Other("frostPulseSpeed".into()), 1.0);
                    now.filter(|s| pulses(s)).and_then(named).map(|r| scaled(r, speed, PULSES))
                        .or_else(|| now.filter(|s| matches!(*s, "on" | "off")).and_then(named).map(centre))
                        .or_else(|| ch.ranges.iter().find(|r| r.state.is_none()).map(|r| in_range(r, amount)))
                        .or_else(|| named(if amount >= 0.5 { "on" } else { "off" }).map(centre))
                        .or_else(|| whole(0.0))
                }
                Function::Fog => whole(num(Prop::Fog, 0.0)),
                // Unset, white is daylight and colours are full.
                Function::ColorTemperature => first.map(|r| scaled(r, num(Prop::ColorTemperature, 5600.0), (2700.0, 6500.0))),
                Function::GreenSaturation => first.map(|r| scaled(r, num(Prop::GreenSaturation, 0.0), (-1.0, 1.0))),
                Function::XfadeToColor => whole(num(Prop::XfadeToColor, 1.0)),
                Function::Color(name) => {
                    let rgb = match value(beam, &Prop::Color) {
                        Some(Value::Rgb(c)) => *c,
                        _ => [1.0; 3],
                    };
                    let level = match name.as_str() {
                        "Red" => rgb[0],
                        "Green" => rgb[1],
                        "Blue" => rgb[2],
                        "Cyan" => 1.0 - rgb[0],
                        "Magenta" => 1.0 - rgb[1],
                        "Yellow" => 1.0 - rgb[2],
                        "White" => rgb[0].min(rgb[1]).min(rgb[2]),
                        "WarmWhite" => num(Prop::WarmWhite, 0.0),
                        "CoolWhite" => num(Prop::CoolWhite, 0.0),
                        "Amber" => num(Prop::Amber, 0.0),
                        "Lime" => num(Prop::Lime, 0.0),
                        "Ultraviolet" => num(Prop::Ultraviolet, 0.0),
                        _ => 0.0,
                    };
                    // Without a dimmer channel the emitters do the dimming.
                    let subtractive = matches!(name.as_str(), "Cyan" | "Magenta" | "Yellow");
                    whole(if has_dimmer || subtractive { level } else { level * dimmer() })
                }
                Function::Shutter => match state(Prop::Shutter) {
                    Some(s @ ("strobe" | "syncStrobe")) => named(s)
                        .or_else(|| named("strobe"))
                        .map(|r| scaled(r, num(Prop::StrobeSpeed, 0.0), (0.0, 20.0))),
                    Some(s) if random_shutter(s) => {
                        let speed = if pulses(s) { Prop::Other("shutterPulseSpeed".into()) } else { Prop::StrobeSpeed };
                        named(s).or_else(|| named("randomStrobe").filter(|_| s == "randomSyncStrobe")).map(|r| in_range(r, num(speed, 1.0)))
                    }
                    Some(s) if pulses(s) => named(s).map(|r| scaled(r, num(Prop::Other("shutterPulseSpeed".into()), 1.0), PULSES)),
                    Some(s @ ("open" | "closed")) => named(s).map(centre),
                    Some(s) => named(s).map(|r| in_range(r, 0.0)),
                    None => None,
                }.or_else(|| first.map(centre)),
                Function::ColorWheel(n) => match state(Prop::ColorWheel(*n)) {
                    Some(s) if s.starts_with("rainbow") => {
                        named(s).map(|r| scaled(r, num(numbered("rainbowSpeed", *n), 0.0), (0.0, 1.0)))
                    }
                    Some(s) => wheel_slot(&ch.ranges, s).map(centre),
                    None => None,
                }.or_else(|| first.map(centre)),
                Function::Gobo(n) => {
                    let gobo = state(Prop::Gobo(*n));
                    let shakes = state(numbered("goboShakeMode", *n)) == Some("shaking");
                    let shaking = gobo.filter(|_| shakes).and_then(|g| named(&format!("shake:{g}")));
                    let speed = value(beam, &numbered("goboCycleSpeed", *n)).and_then(Value::num);
                    match (gobo, speed) {
                        _ if shaking.is_some() => shaking.map(|r| scaled(r, num(numbered("goboShakeSpeed", *n), 1.0), (0.0, SHAKES))),
                        (Some(g), Some(v)) if g.starts_with("cycle") => named(g).map(|r| scaled(r, v, (0.0, 1.0))),
                        (Some(g), _) => named(g).map(centre),
                        _ => None,
                    }.or_else(|| first.map(centre))
                }
                Function::GoboShake(n) => {
                    let shakes = state(numbered("goboShakeMode", *n)) == Some("shaking") && !wheel_open(Function::Gobo(*n), Prop::Gobo(*n));
                    named("shaking").filter(|_| shakes)
                        .map(|r| scaled(r, num(numbered("goboShakeSpeed", *n), 1.0), (0.0, SHAKES)))
                        .or_else(|| named("stopped").map(centre))
                }
                Function::GoboRotation(n) | Function::GoboAngle(n) => {
                    let open = wheel_open(Function::Gobo(*n), Prop::Gobo(*n));
                    let rotation = state(numbered("goboRotationMode", *n)).filter(|_| !open);
                    match (&ch.function, rotation) {
                        (Function::GoboAngle(_), Some("indexed")) => {
                            first.map(|r| scaled(r, num(numbered("goboAngle", *n), 0.0), (0.0, 360.0)))
                        }
                        (Function::GoboRotation(_), None | Some("stopped" | "indexed")) => named("stopped").map(centre),
                        (Function::GoboRotation(_), Some(m)) => {
                            spin(Some(m), num(numbered("goboRotationSpeed", *n), 0.0), 2.0)
                        }
                        _ => None,
                    }
                }
                Function::Prism(n) => state(numbered("prismType", *n)).and_then(named).or(first).map(centre),
                Function::PrismRotation(n) | Function::PrismAngle(n) => {
                    let open = wheel_open(Function::Prism(*n), numbered("prismType", *n));
                    let rotation = state(numbered("prismRotationMode", *n)).filter(|_| !open);
                    match (&ch.function, rotation) {
                        (Function::PrismAngle(_), Some("indexed")) => {
                            first.map(|r| scaled(r, num(numbered("prismAngle", *n), 0.0), (0.0, 360.0)))
                        }
                        (Function::PrismRotation(_), Some("indexed")) => named("stopped").map(centre),
                        (Function::PrismRotation(_), None | Some("stopped")) if named("stopped").is_some() => named("stopped").map(centre),
                        (Function::PrismRotation(_), Some(m)) => {
                            spin(Some(m), num(numbered("prismRotationSpeed", *n), 0.0), 2.0)
                        }
                        (Function::PrismRotation(_), None) => first.map(|r| in_range(r, 0.0)),
                        _ => None,
                    }
                }
                Function::InfinitePan | Function::InfiniteTilt => {
                    let axis = if ch.function == Function::InfinitePan { "infinitePan" } else { "infiniteTilt" };
                    let m = state(Prop::Other(format!("{axis}Mode"))).filter(|m| *m != "stopped");
                    spin(m, num(Prop::Other(format!("{axis}Speed")), 0.0), 1.0).or_else(|| first.map(centre))
                }
                Function::MoveSpeed => match state(Prop::Other("speedMode".into())) {
                    Some("vector") => named("vector")
                        .map(|r| in_range(r, 1.0 - num(Prop::Other("vectorSpeed".into()), 0.0))),
                    _ => first.map(centre),
                },
                // A light without a dimmer must go dark in a blackout, whatever its program does.
                Function::Extra(n) if master <= 0.0 && (!has_dimmer || decides(n)) => None,
                Function::Extra(n) => match value(beam, &choice(n)) {
                    Some(Value::State(s)) => named(s).map(|r| if r.physical.is_some() { in_range(r, num(amount(n), 0.5)) } else { centre(r) }),
                    Some(Value::Num(v)) => ch.ranges.get(1).filter(|r| r.state.is_none()).map(|r| in_range(r, *v)),
                    _ => None,
                },
                Function::Command => state(command()).and_then(named).map(centre),
                Function::Unsupported(_) => None,
            };

            let Some(slot) = driven.get_mut(ch.offset as usize) else { continue };
            if *slot {
                continue;
            }
            let addr = fixture.address as usize
                + pixel as usize * mode.footprint as usize
                + ch.offset as usize;
            if let Some(d) = dmx.get_mut(addr) {
                *slot = out.is_some();
                match (out, &ch.function, &ch.ranges[..]) {
                    (Some(v), ..) => *d = v,
                    // The angle half of the pair decides where it rests.
                    (None, Function::GoboRotation(_) | Function::PrismRotation(_) | Function::GoboShake(_), _) => {}
                    // Selectors rest on their first choice, sliders at the bottom.
                    (None, Function::Unsupported(_) | Function::Extra(_) | Function::Command, [r, _, ..]) => *d = centre(r),
                    (None, _, [r, ..]) => *d = r.from,
                    (None, _, []) => *d = 0,
                }
            }
        }
    }
}
