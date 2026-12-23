//! What stands and hangs around the lights: trusses, risers, people, labels.
//! Typed things rather than drawings, so that people, AI assistants and one
//! day a photo can all describe a stage in the same words.

use crate::model::{Fixture, Show};
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use std::sync::Arc;
use uuid::Uuid;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Thing {
    Stage,
    Riser,
    Truss,
    Curtain,
    Screen,
    Audience,
    Person,
    Drums,
    Keyboard,
    Speaker,
    Desk,
    Table,
    Text,
    Line,
    Round,
    Picture,
    /// Also anything a newer version knows and this one does not.
    #[serde(other)]
    Box,
}

/// Name and usual size on the plan, where lights stand 30 apart.
pub const THINGS: &[(Thing, &str, (f64, f64))] = &[
    (Thing::Stage, "Stage", (260.0, 130.0)),
    (Thing::Riser, "Riser", (70.0, 45.0)),
    (Thing::Truss, "Truss", (240.0, 7.0)),
    (Thing::Curtain, "Curtain", (240.0, 6.0)),
    (Thing::Screen, "Screen", (90.0, 5.0)),
    (Thing::Audience, "Audience", (240.0, 40.0)),
    (Thing::Person, "Person", (16.0, 12.0)),
    (Thing::Drums, "Drums", (44.0, 34.0)),
    (Thing::Keyboard, "Keyboard", (36.0, 12.0)),
    (Thing::Speaker, "Speaker", (16.0, 14.0)),
    (Thing::Desk, "Mixing desk", (40.0, 18.0)),
    (Thing::Table, "Table", (40.0, 20.0)),
    (Thing::Text, "Text", (60.0, 12.0)),
    (Thing::Line, "Line", (120.0, 2.0)),
    (Thing::Round, "Circle", (40.0, 40.0)),
    (Thing::Box, "Box", (40.0, 30.0)),
    (Thing::Picture, "Picture", (80.0, 60.0)),
];

impl Thing {
    pub fn name(self) -> &'static str {
        THINGS.iter().find(|t| t.0 == self).map_or("", |t| t.1)
    }

    fn size(self) -> (f64, f64) {
        THINGS.iter().find(|t| t.0 == self).map_or((40.0, 30.0), |t| t.2)
    }
}

/// An image file as it came. Shared, because shows are copied for every edit.
#[derive(Clone, PartialEq)]
pub struct Picture(pub Arc<Vec<u8>>);

impl std::fmt::Debug for Picture {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        write!(f, "Picture({} bytes)", self.0.len())
    }
}

impl Serialize for Picture {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        use base64::Engine;
        s.serialize_str(&base64::engine::general_purpose::STANDARD.encode(&*self.0))
    }
}

impl<'de> Deserialize<'de> for Picture {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Picture, D::Error> {
        use base64::Engine;
        let s = String::deserialize(d)?;
        base64::engine::general_purpose::STANDARD.decode(s).map(|b| Picture(Arc::new(b))).map_err(serde::de::Error::custom)
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct StageObject {
    pub id: Uuid,
    pub kind: Thing,
    /// The words of a text label.
    pub name: String,
    /// The middle, in plan units like the lights.
    pub x: f64,
    pub y: f64,
    /// Before rotation.
    pub size: (f64, f64),
    /// Counter-clockwise.
    #[serde(default)]
    pub rotation_deg: f64,
    /// Of its top, or of a truss, above the floor.
    #[serde(default)]
    pub height_m: Option<f64>,
    /// The way a bent truss or line takes, each from -0.5 to 0.5 of the size.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub line: Vec<(f64, f64)>,
    /// How wide a bent truss or line is.
    #[serde(default)]
    pub thick: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub picture: Option<Picture>,
    /// Its lines or words as red, green, blue and strength; the usual ones if
    /// missing. Of a picture only the strength counts.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<[u8; 4]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fill: Option<[u8; 4]>,
}

impl StageObject {
    /// From parts of its size to the plan.
    pub fn place(&self, (u, v): (f64, f64)) -> (f64, f64) {
        let (x, y) = (u * self.size.0, v * self.size.1);
        let (s, c) = self.rotation_deg.to_radians().sin_cos();
        (self.x + x * c - y * s, self.y + x * s + y * c)
    }

    /// From the plan to units from its middle, along its own axes.
    pub fn local(&self, (x, y): (f64, f64)) -> (f64, f64) {
        let (dx, dy) = (x - self.x, y - self.y);
        let (s, c) = self.rotation_deg.to_radians().sin_cos();
        (dx * c + dy * s, dy * c - dx * s)
    }

    pub fn corners(&self) -> [(f64, f64); 4] {
        [(-0.5, -0.5), (0.5, -0.5), (0.5, 0.5), (-0.5, 0.5)].map(|c| self.place(c))
    }

    /// How far a point is from it; 0 on it.
    pub fn distance(&self, at: (f64, f64)) -> f64 {
        let (x, y) = self.local(at);
        if self.line.len() > 1 {
            let to = |a: (f64, f64), b: (f64, f64)| {
                let (ax, ay, bx, by) = (a.0 * self.size.0, a.1 * self.size.1, b.0 * self.size.0, b.1 * self.size.1);
                let len = (bx - ax).powi(2) + (by - ay).powi(2);
                let t = if len > 0.0 { (((x - ax) * (bx - ax) + (y - ay) * (by - ay)) / len).clamp(0.0, 1.0) } else { 0.0 };
                (x - ax - t * (bx - ax)).hypot(y - ay - t * (by - ay))
            };
            let near = self.line.windows(2).map(|w| to(w[0], w[1])).fold(f64::MAX, f64::min);
            return (near - self.thick / 2.0).max(0.0);
        }
        (x.abs() - self.size.0 / 2.0).max(0.0).hypot((y.abs() - self.size.1 / 2.0).max(0.0))
    }

    /// A label is as wide as its words.
    fn fit_text(&mut self) {
        if self.kind == Thing::Text {
            let lines = self.name.lines().count().max(1) as f64;
            let long = self.name.lines().map(|l| l.chars().count()).max().unwrap_or(1).max(1);
            self.size.0 = (long as f64 * self.size.1 / lines * 0.5).max(4.0);
        }
    }

    fn check(&self) -> Result<(), String> {
        let ok = |v: f64| v.is_finite() && v.abs() <= 1e5;
        if ![self.x, self.y, self.rotation_deg].into_iter().all(ok) {
            return Err("a place needs two numbers".into());
        }
        if ![self.size.0, self.size.1].iter().all(|s| (0.5..=5000.0).contains(s)) {
            return Err("the size must be between 0.5 and 5000".into());
        }
        if self.height_m.is_some_and(|h| !(0.0..=100.0).contains(&h)) {
            return Err("the height must be from 0 to 100 m".into());
        }
        if self.name.trim().is_empty() {
            return Err(if self.kind == Thing::Text { "type a text" } else { "give it a name" }.into());
        }
        Ok(())
    }
}

/// Lights this close to a truss hang on it.
const HANGS: f64 = 8.0;
/// Things further from a light than this do not help to find it.
const NEAR: f64 = 75.0;

impl Show {
    /// Something new, at a place or where it usually stands.
    pub fn add_object(&mut self, kind: Thing, name: &str, at: Option<(f64, f64)>) -> Result<Uuid, String> {
        let taken = |n: &str| self.stage.iter().any(|o| o.name.eq_ignore_ascii_case(n));
        // Two labels may say the same.
        let name = if kind == Thing::Text && !name.trim().is_empty() { name.trim().into() } else { Show::unique(name, kind.name(), taken) };
        let spots = || self.fixtures.iter().filter_map(|f| f.placement.as_ref()).map(|p| (p.x, p.y));
        let (x0, x1) = spots().fold((f64::MAX, f64::MIN), |r, p| (r.0.min(p.0), r.1.max(p.0)));
        let (y0, y1) = spots().fold((f64::MAX, f64::MIN), |r, p| (r.0.min(p.1), r.1.max(p.1)));
        let grid = |v: f64| (v / 5.0).round() * 5.0;
        let mut size = kind.size();
        let (x, y) = at.unwrap_or(if x0 > x1 { (0.0, 0.0) } else {
            // The audience is at the bottom, the back of the stage on top.
            let y = match kind {
                Thing::Audience => y0 - 50.0,
                Thing::Desk => y0 - 90.0,
                Thing::Curtain | Thing::Screen => y1 + 25.0,
                Thing::Truss => y1,
                _ => (y0 + y1) / 2.0,
            };
            (grid((x0 + x1) / 2.0), grid(y))
        });
        if at.is_none() && x0 <= x1 && matches!(kind, Thing::Stage | Thing::Truss | Thing::Curtain | Thing::Audience) {
            size.0 = grid(x1 - x0 + 40.0).clamp(80.0, 5000.0);
            if kind == Thing::Stage {
                size.1 = grid(y1 - y0 + 60.0).clamp(80.0, 5000.0);
            }
        }
        let mut o = StageObject { id: Uuid::new_v4(), kind, name, x, y, size, rotation_deg: 0.0, height_m: None, line: vec![], thick: 0.0, picture: None, color: None, fill: None };
        o.fit_text();
        o.check()?;
        let id = o.id;
        // The floor lies under everything, risers on the floor.
        let below = match kind {
            Thing::Stage => 0,
            Thing::Riser => self.stage.iter().take_while(|o| matches!(o.kind, Thing::Stage | Thing::Riser)).count(),
            _ => self.stage.len(),
        };
        self.stage.insert(below, o);
        Ok(id)
    }

    pub fn set_object(&mut self, new: StageObject) -> Result<(), String> {
        new.check()?;
        let old = self.stage.iter_mut().find(|o| o.id == new.id).ok_or("this is not on the stage any more")?;
        let same = (&old.name, old.size, old.kind) == (&new.name, new.size, new.kind);
        *old = StageObject { name: new.name.trim().into(), ..new };
        if !same {
            old.fit_text();
        }
        Ok(())
    }

    pub fn copy_object(&mut self, id: Uuid) -> Result<Uuid, String> {
        let i = self.stage.iter().position(|o| o.id == id).ok_or("this is not on the stage any more")?;
        let mut o = self.stage[i].clone();
        o.id = Uuid::new_v4();
        (o.x, o.y) = (o.x + 10.0, o.y - 10.0);
        if o.kind != Thing::Text {
            o.name = Show::unique(&o.name, o.kind.name(), |n| self.stage.iter().any(|o| o.name.eq_ignore_ascii_case(n)));
        }
        let id = o.id;
        self.stage.insert(i + 1, o);
        Ok(id)
    }

    pub fn remove_object(&mut self, id: Uuid) -> Result<(), String> {
        let i = self.stage.iter().position(|o| o.id == id).ok_or("this is not on the stage any more")?;
        self.stage.remove(i);
        Ok(())
    }

    /// In front of everything else, or behind it.
    pub fn raise_object(&mut self, id: Uuid, front: bool) -> Result<(), String> {
        let i = self.stage.iter().position(|o| o.id == id).ok_or("this is not on the stage any more")?;
        let o = self.stage.remove(i);
        self.stage.insert(if front { self.stage.len() } else { 0 }, o);
        Ok(())
    }

    /// The truss a light hangs on, going by the plan.
    pub fn truss_of(&self, f: &Fixture) -> Option<&StageObject> {
        let p = f.placement.as_ref()?;
        self.stage.iter().filter(|o| o.kind == Thing::Truss).map(|o| (o.distance((p.x, p.y)), o))
            .filter(|(d, _)| *d <= HANGS).min_by(|a, b| a.0.total_cmp(&b.0)).map(|(_, o)| o)
    }

    /// The closest things that tell where a light is, nearest first.
    pub fn things_near(&self, f: &Fixture) -> Vec<(&StageObject, f64)> {
        let Some(p) = &f.placement else { return vec![] };
        let mut near: Vec<_> = self.stage.iter()
            .filter(|o| !matches!(o.kind, Thing::Truss | Thing::Stage | Thing::Line | Thing::Picture))
            .map(|o| (o, o.distance((p.x, p.y)))).filter(|(_, d)| *d <= NEAR).collect();
        near.sort_by(|a, b| a.1.total_cmp(&b.1));
        near.truncate(3);
        near
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn objects_on_the_plan() {
        let mut s = Show::default();
        let riser = s.add_object(Thing::Riser, "", None).unwrap();
        let drums = s.add_object(Thing::Drums, "Tom's drums", Some((10.0, 20.0))).unwrap();
        let floor = s.add_object(Thing::Stage, "", None).unwrap();
        let second = s.add_object(Thing::Riser, "", None).unwrap();
        assert_eq!(s.stage.iter().map(|o| o.id).collect::<Vec<_>>(), [floor, riser, second, drums]);
        assert_eq!(s.stage[2].name, "Riser 2");
        s.raise_object(floor, true).unwrap();
        assert_eq!(s.stage[3].id, floor);
        let mut o = s.stage[2].clone();
        o.size.0 = 0.0;
        assert!(s.set_object(o.clone()).is_err());
        (o.size, o.rotation_deg) = ((40.0, 10.0), 90.0);
        s.set_object(o.clone()).unwrap();
        // Turned, it is 10 wide and 40 high.
        assert_eq!((o.distance((10.0, 39.0)).round(), o.distance((25.0, 20.0)).round()), (0.0, 10.0));
        let (x, y) = o.place((0.5, 0.0));
        assert!((x - 10.0).abs() < 1e-9 && (y - 40.0).abs() < 1e-9);
        o.line = vec![(-0.5, 0.0), (0.5, 0.0)];
        o.thick = 4.0;
        assert_eq!(o.distance((15.0, 20.0)).round(), 3.0);
        let copy = s.copy_object(drums).unwrap();
        s.remove_object(drums).unwrap();
        assert!(s.remove_object(drums).is_err() && s.stage.iter().any(|o| o.id == copy));
        let before = s.stage.clone();
        let mut j = serde_json::to_value(&s).unwrap();
        assert_eq!(serde_json::from_value::<Show>(j.clone()).unwrap().stage, before);
        // Things of newer versions and shows of older ones still open.
        j["stage"][0]["kind"] = "laser_harp".into();
        assert_eq!(serde_json::from_value::<Show>(j.clone()).unwrap().stage[0].kind, Thing::Box);
        j.as_object_mut().unwrap().remove("stage");
        assert!(serde_json::from_value::<Show>(j).unwrap().stage.is_empty());
        let p = Picture(Arc::new(vec![1, 2, 3, 255]));
        assert_eq!(serde_json::from_str::<Picture>(&serde_json::to_string(&p).unwrap()).unwrap(), p);
    }
}
