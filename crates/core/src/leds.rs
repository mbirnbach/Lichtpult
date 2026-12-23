//! The parts of a light that can shine by themselves: the LEDs of a strip or
//! panel, the rings of a head, the halves of a bar.

use crate::model::*;

/// Colours beside those a mixed colour is made from.
const EXTRA: [(&str, Prop); 5] = [
    ("WarmWhite", Prop::WarmWhite), ("CoolWhite", Prop::CoolWhite), ("Amber", Prop::Amber), ("Lime", Prop::Lime), ("Ultraviolet", Prop::Ultraviolet),
];

/// Does this channel give out that value?
fn drives(f: &Function, p: &Prop, has_dimmer: bool) -> bool {
    match (f, p) {
        (Function::Dimmer, Prop::Dimmer) => true,
        // Without a dimmer the colours do the dimming.
        (Function::Color(_), Prop::Dimmer) => !has_dimmer,
        (Function::Color(c), Prop::Color) => !EXTRA.iter().any(|e| e.0 == c),
        (Function::Color(c), p) => EXTRA.iter().any(|e| e.0 == c && e.1 == *p),
        (Function::ColorWheel(a), Prop::ColorWheel(b)) => a == b,
        (Function::Shutter, Prop::Shutter | Prop::StrobeSpeed) => true,
        (Function::Shutter, Prop::Other(s)) => s == "shutterPulseSpeed",
        (Function::Pan, Prop::Pan) | (Function::Tilt, Prop::Tilt) => true,
        (Function::Extra(n), p) => crate::extra::setting_of(p) == Some(n),
        _ => false,
    }
}

impl Show {
    /// Sets of beams that can only change together, in order. A light that
    /// is the same all over has one or none.
    pub fn leds(&self, f: &Fixture) -> Vec<Vec<u16>> {
        let Some((profile, mode)) = self.mode(f) else { return vec![] };
        if profile.per_pixel {
            return (0..f.pixels).map(|b| vec![b]).collect();
        }
        let mut parts: Vec<(Vec<usize>, Vec<u16>)> = vec![];
        for b in 0..self.beam_count(f) {
            let own: Vec<usize> = mode.channels.iter().enumerate()
                .filter(|(_, c)| c.beams.contains(&b) && matches!(c.function, Function::Dimmer | Function::Color(_) | Function::ColorWheel(_) | Function::Shutter | Function::Pan | Function::Tilt))
                .map(|(i, _)| i).collect();
            match parts.iter_mut().find(|p| p.0 == own) {
                _ if own.is_empty() => {}
                Some(p) => p.1.push(b),
                None => parts.push((own, vec![b])),
            }
        }
        parts.into_iter().map(|p| p.1).collect()
    }

    /// The beams that change when these get a value; `None` if it is always
    /// the whole light.
    pub fn reach(&self, f: &Fixture, p: &Prop, beams: &[u16]) -> Option<Vec<u16>> {
        let (profile, mode) = self.mode(f)?;
        let has_dimmer = mode.channels.iter().any(|c| c.function == Function::Dimmer);
        let mut with = mode.channels.iter().filter(|c| drives(&c.function, p, has_dimmer)).peekable();
        with.peek()?;
        if profile.per_pixel {
            return Some(beams.to_vec());
        }
        let mut out: Vec<u16> = vec![];
        for c in with {
            if c.beams.is_empty() {
                return None;
            }
            if c.beams.iter().any(|b| beams.contains(b)) {
                out.extend(&c.beams);
            }
        }
        out.sort();
        out.dedup();
        let all = self.beam_count(f) as usize;
        (out.len() < all || beams.len() >= all).then_some(out)
    }

    /// Gives some LEDs of a light values. What the LEDs share goes to the
    /// whole light and is returned.
    pub fn set_leds(&self, f: &Fixture, look: &mut FixtureLook, beams: &[u16], props: Props) -> Vec<Prop> {
        let mut shared = vec![];
        for (p, v) in props {
            match self.reach(f, &p, beams) {
                Some(reach) => reach.into_iter().for_each(|b| drop(look.beams.entry(b).or_default().insert(p.clone(), v.clone()))),
                None => {
                    look.beams.values_mut().for_each(|b| drop(b.remove(&p)));
                    look.all.insert(p.clone(), v);
                    shared.push(p);
                }
            }
        }
        look.beams.retain(|_, b| !b.is_empty());
        shared
    }
}

/// Reads "1-3, 8" as numbers from 1 to `most`.
pub fn numbers(text: &str, most: usize) -> Result<Vec<usize>, String> {
    let mut out = vec![];
    for part in text.split([',', ';', ' ']).map(str::trim).filter(|p| !p.is_empty()) {
        let (a, b) = part.split_once(['-', '–']).unwrap_or((part, part));
        let n = |s: &str| s.trim().parse::<usize>().ok().filter(|n| (1..=most).contains(n))
            .ok_or_else(|| format!("write numbers from 1 to {most}, such as 1-3, 8"));
        let (a, b) = (n(a)?, n(b)?);
        out.extend(a.min(b)..=a.max(b));
    }
    out.sort();
    out.dedup();
    Ok(out)
}

/// The other way round: "1-3, 8".
pub fn ranges(numbers: &[usize]) -> String {
    let mut out: Vec<(usize, usize)> = vec![];
    for n in numbers {
        match out.last_mut() {
            Some(l) if l.1 + 1 == *n => l.1 = *n,
            _ => out.push((*n, *n)),
        }
    }
    out.iter().map(|(a, b)| if a == b { a.to_string() } else { format!("{a}-{b}") }).collect::<Vec<_>>().join(", ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn written_numbers() {
        assert_eq!(numbers("1-3, 8 10–9", 10).unwrap(), [1, 2, 3, 8, 9, 10]);
        assert!(numbers("", 10).unwrap().is_empty());
        assert!(numbers("0", 10).is_err() && numbers("11", 10).is_err() && numbers("a", 10).is_err() && numbers("-", 10).is_err());
        assert_eq!(ranges(&[1, 2, 3, 8, 10, 11]), "1-3, 8, 10-11");
    }
}
