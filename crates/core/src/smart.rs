//! Lights without a DMX address: those behind a Philips Hue Bridge. The engine
//! gives them values like any others, in universes that go to no DMX output.

use crate::{model::*, patch::{NewLights, LAST_UNIVERSE}};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

/// Which light it is.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Hue {
    /// Id of the bridge.
    pub bridge: String,
    /// The bridge's id for the light.
    pub light: String,
}

/// What it can do.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Kind {
    Color,
    /// White from warm to cool, in Kelvin.
    White { low: f64, high: f64 },
    Dimmer,
    /// On and off only.
    Plug,
}

#[derive(Clone, Debug, PartialEq)]
pub struct NewHue {
    pub hue: Hue,
    pub name: String,
    pub kind: Kind,
}

const IDS: u128 = 0x4c69_6368_7477_8001 << 64;
/// Channels kept free for each.
const EACH: u16 = 8;

/// Is this universe only for ourselves?
pub fn inside(universe: u16) -> bool {
    universe > LAST_UNIVERSE
}

impl Kind {
    pub fn profile(self) -> Profile {
        let whole = |offset, function| Channel { offset, function, beams: vec![], ranges: vec![DmxRange { from: 0, to: 255, ..Default::default() }], when: None };
        let color = |c: &str| Function::Color(c.into());
        let (id, name, mut channels) = match self {
            Kind::Color => (0, "Color light", vec![whole(2, color("Red")), whole(3, color("Green")), whole(4, color("Blue"))]),
            Kind::White { low, high } => {
                let mut c = whole(2, Function::ColorTemperature);
                c.ranges[0].physical = Some((low, high));
                ((1 << 32) + ((low as u128) << 16) + high as u128, "White light", vec![c])
            }
            Kind::Dimmer => (1, "Dimmable light", vec![]),
            Kind::Plug => (2, "On and off", vec![]),
        };
        channels.push(whole(0, Function::Dimmer));
        channels.push(whole(1, Function::DimmerFine));
        channels.sort_by_key(|c| c.offset);
        Profile {
            id: Uuid::from_u128(IDS + id), manufacturer: "Philips Hue".into(), name: name.into(), comments: None,
            pan_range: 0.0, tilt_range: 0.0, per_pixel: false, columns: 0, rings: vec![],
            modes: vec![Mode { name: None, footprint: channels.len() as u16, channels }],
        }
    }

    /// None if it is an ordinary light type.
    pub fn of(p: &Profile) -> Option<Kind> {
        if p.id.as_u128() >> 64 != IDS >> 64 {
            return None;
        }
        Some(match p.id.as_u128() as u64 {
            0 => Kind::Color,
            1 => Kind::Dimmer,
            2 => Kind::Plug,
            _ => {
                let (low, high) = p.modes.first()?.channels.iter().find(|c| c.function == Function::ColorTemperature)?.ranges.first()?.physical?;
                Kind::White { low, high }
            }
        })
    }
}

impl Show {
    pub fn hue_light(&self, hue: &Hue) -> Option<&Fixture> {
        self.fixtures.iter().find(|f| f.hue.as_ref() == Some(hue))
    }

    /// Room in our own universes, except for a light that moves.
    fn inside_address(&self) -> Result<(u16, u16), String> {
        let taken: std::collections::BTreeSet<(u16, u16)> = self.fixtures.iter().filter(|f| inside(f.universe)).map(|f| (f.universe, f.address)).collect();
        (LAST_UNIVERSE + 1..=u16::MAX).flat_map(|u| (0..512 / EACH).map(move |a| (u, a * EACH)))
            .find(|a| !taken.contains(a)).ok_or("there are too many Hue lights".into())
    }

    /// Adds those that are not in the show yet, each kind in rows of its own.
    pub fn add_hue(&mut self, new: &[NewHue]) -> Result<Vec<Uuid>, String> {
        let mut ids = vec![];
        let mut new: Vec<&NewHue> = new.iter().filter(|n| self.hue_light(&n.hue).is_none()).collect();
        let rank = |n: &NewHue| n.kind.profile().id;
        new.sort_by_key(|n| rank(n));
        for some in new.chunk_by(|a, b| rank(a) == rank(b)) {
            // Somewhere for now, as if they had an address.
            let universes = self.universes.clone();
            let profile = some[0].kind.profile();
            let (universe, address) = self.free_address(profile.modes[0].footprint as u32 * some.len() as u32);
            let made = self.add_lights(NewLights { profile, mode: 0, name: "Hue light 1".into(), count: some.len() as u16, pixels: 1, universe, address })?;
            self.universes = universes;
            for (id, n) in made.iter().zip(some) {
                let place = self.inside_address()?;
                let name = n.name.trim();
                let name = if name.is_empty() { None } else { Some(self.free_name(name)) };
                let Some(f) = self.fixtures.iter_mut().find(|f| f.id == *id) else { continue };
                ((f.universe, f.address), f.hue) = (place, Some(n.hue.clone()));
                if let Some(name) = name {
                    f.name = name;
                }
            }
            ids.extend(made);
        }
        Ok(ids)
    }

    /// Another Hue light takes the place of this one, with all its presets.
    pub fn set_hue(&mut self, id: Uuid, new: &NewHue) -> Result<(), String> {
        if let Some(f) = self.hue_light(&new.hue).filter(|f| f.id != id) {
            return Err(format!("{} is this Hue light already", f.name));
        }
        let was = self.fixtures.iter().find(|f| f.id == id).ok_or("this light is gone")?.clone();
        let profile = new.kind.profile();
        if was.profile != profile.id {
            let universes = self.universes.clone();
            self.change_type(&[id], profile, 0, 1)?;
            self.universes = universes;
        }
        let place = if inside(was.universe) { (was.universe, was.address) } else { self.inside_address()? };
        if let Some(f) = self.fixtures.iter_mut().find(|f| f.id == id) {
            ((f.universe, f.address), f.hue) = (place, Some(new.hue.clone()));
        }
        Ok(())
    }
}
