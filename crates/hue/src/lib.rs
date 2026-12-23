//! Philips Hue lights, through a Hue Bridge in the local network. Nothing here
//! talks to the internet.

pub mod api;
mod dtls;
mod job;
pub mod find;
mod plan;
mod sender;

pub use job::{Job, Step};
pub use sender::{spots, Sender, Spot, State};

use serde::{Deserialize, Serialize};
use std::path::Path;

/// What a light should look like.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Look {
    /// 0 is off.
    pub level: f64,
    pub color: Color,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Color {
    /// The light has none, or keeps what it has.
    #[default]
    Any,
    /// The place in the CIE 1931 colour space.
    Xy(f64, f64),
    Kelvin(f64),
}

impl Look {
    /// From red, green and blue as a light would get them, 0..1.
    pub fn rgb(level: f64, rgb: [f64; 3]) -> Look {
        let top = rgb.iter().copied().fold(0.0, f64::max);
        if top <= 0.0 {
            return Look::default();
        }
        // The brightness is apart from the colour.
        let [r, g, b] = rgb.map(|v| {
            let v = v / top;
            if v > 0.04045 { ((v + 0.055) / 1.055).powf(2.4) } else { v / 12.92 }
        });
        // A wide gamut, so that a pure red is as red as the light can do.
        let x = r * 0.664511 + g * 0.154324 + b * 0.162028;
        let y = r * 0.283881 + g * 0.668433 + b * 0.047685;
        let z = r * 0.000088 + g * 0.072310 + b * 0.986039;
        let sum = x + y + z;
        Look { level: level * top, color: Color::Xy(x / sum, y / sum) }
    }

    /// How much would be seen of the change, 0..1. Below 0.004 it is nothing.
    pub fn differs(&self, from: &Look) -> f64 {
        let level = (self.level - from.level).abs();
        if (self.level > 0.0) != (from.level > 0.0) {
            return level.max(0.5);
        }
        if self.level <= 0.0 {
            return 0.0;
        }
        let color = match (self.color, from.color) {
            (Color::Xy(a, b), Color::Xy(c, d)) => (a - c).hypot(b - d) * 2.0,
            (Color::Kelvin(a), Color::Kelvin(b)) => (a - b).abs() / 5000.0,
            (a, b) if a == b => 0.0,
            _ => 1.0,
        };
        level.max(color)
    }
}

/// How to reach a bridge that has let us in. The keys stay on this computer.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Link {
    /// Of the bridge, such as "ecb5fafffe123456".
    pub id: String,
    pub name: String,
    pub address: String,
    pub key: String,
    /// For the fast stream.
    pub client_key: String,
    /// The entertainment area that is streamed to.
    #[serde(default)]
    pub area: Option<String>,
}

/// Without the keys, so that they end up in no message.
impl std::fmt::Debug for Link {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        write!(f, "{} at {}", self.name, self.address)
    }
}

/// The bridges this computer is linked to. Nothing if the file is missing.
pub fn read_links(file: &Path) -> Vec<Link> {
    std::fs::read(file).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
}

/// Only the user may read them, since who has the keys can switch the lights.
pub fn write_links(file: &Path, links: &[Link]) -> std::io::Result<()> {
    if let Some(dir) = file.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let part = file.with_extension("part");
    let _ = std::fs::remove_file(&part);
    let mut how = std::fs::OpenOptions::new();
    how.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut how, 0o600);
    std::io::Write::write_all(&mut how.open(&part)?, &serde_json::to_vec_pretty(links)?)?;
    std::fs::rename(&part, file)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colors() {
        let at = |rgb| match Look::rgb(1.0, rgb).color {
            Color::Xy(x, y) => ((x * 1000.0).round() / 1000.0, (y * 1000.0).round() / 1000.0),
            _ => (0.0, 0.0),
        };
        assert_eq!(at([1.0, 1.0, 1.0]), (0.323, 0.329));
        assert_eq!(at([0.2, 0.2, 0.2]), (0.323, 0.329), "as white, only darker");
        let red = at([1.0, 0.0, 0.0]);
        assert!(red.0 > 0.69 && red.1 < 0.31, "{red:?}");
        assert_eq!(Look::rgb(0.5, [0.0, 0.5, 0.0]).level, 0.25);
        assert_eq!(Look::rgb(1.0, [0.0; 3]), Look::default());
    }

    #[test]
    fn keeps_links() {
        let dir = std::env::temp_dir().join(format!("lichtpult-hue-{}", std::process::id()));
        let file = dir.join("hue.json");
        assert!(read_links(&file).is_empty());
        let link = Link { id: "a".into(), name: "Home".into(), address: "10.0.0.2".into(), key: "k".into(), client_key: "c".into(), area: None };
        write_links(&file, &[link.clone()]).unwrap();
        write_links(&file, &[link.clone()]).unwrap();
        assert_eq!(read_links(&file), [link]);
        #[cfg(unix)]
        assert_eq!(std::os::unix::fs::PermissionsExt::mode(&std::fs::metadata(&file).unwrap().permissions()) & 0o777, 0o600);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn differences() {
        let red = Look::rgb(1.0, [1.0, 0.0, 0.0]);
        assert_eq!(red.differs(&red), 0.0);
        let off = |l: Look| Look { level: 0.0, ..l };
        assert_eq!(off(red).differs(&off(Look::rgb(1.0, [0.0, 0.0, 1.0]))), 0.0, "nobody sees the colour of a light that is off");
        assert!(Look { level: 0.01, ..red }.differs(&off(red)) >= 0.5, "on and off matter most");
    }
}
