//! What a bridge can be asked and told.

use crate::{Color, Look};
use serde_json::{json, Value as J};
use std::{collections::HashMap, time::Duration};

pub use lichtpult_core::smart::Kind;

#[derive(Clone, Debug, PartialEq)]
pub struct Light {
    pub id: String,
    pub name: String,
    pub kind: Kind,
    /// Can the bridge reach it?
    pub there: bool,
}

/// Lights that can be told something at once.
#[derive(Clone, Debug, PartialEq)]
pub struct Group {
    pub id: String,
    pub lights: Vec<String>,
}

/// A room of the home. Each light is in one at most.
#[derive(Clone, Debug, PartialEq)]
pub struct Room {
    pub id: String,
    pub name: String,
    pub lights: Vec<String>,
}

/// Lights that take a fast stream, as set up in the Hue app.
#[derive(Clone, Debug, PartialEq)]
pub struct Area {
    pub id: String,
    pub name: String,
    /// Channels and the lights they are for. A long strip can have several.
    pub channels: Vec<(u8, String)>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Contents {
    pub lights: Vec<Light>,
    pub groups: Vec<Group>,
    pub rooms: Vec<Room>,
    pub areas: Vec<Area>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Problem {
    /// Nobody there.
    Unreachable,
    /// It does not know us (any more).
    Unlinked,
    /// Too many commands.
    Busy,
    Other(String),
}

impl std::fmt::Display for Problem {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str(match self {
            Problem::Unreachable => "The Hue Bridge does not answer. Is it on, and in the same network?",
            Problem::Unlinked => "The Hue Bridge no longer knows Lichtpult. Link it again.",
            Problem::Busy => "The Hue Bridge has too much to do.",
            Problem::Other(s) => s,
        })
    }
}

/// Talks to the bridge at an address.
#[derive(Clone)]
pub struct Bridge {
    agent: ureq::Agent,
    base: String,
    key: String,
}

/// Who a bridge is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct About {
    pub id: String,
    pub name: String,
    pub address: String,
}

/// What it gave us to come back with.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Keys {
    pub key: String,
    pub client_key: String,
}

impl Bridge {
    pub fn new(address: &str, key: &str) -> Bridge {
        // A bridge signs its certificate itself, for a name nobody can look
        // up. So the line is encrypted, but who is at the other end is not
        // proven. It never leaves the local network.
        let tls = ureq::tls::TlsConfig::builder().disable_verification(true).build();
        let agent = ureq::Agent::config_builder()
            .tls_config(tls)
            .http_status_as_error(false)
            // Nothing between us and the local network, and nowhere else.
            .proxy(None)
            .max_redirects(0)
            .timeout_global(Some(Duration::from_secs(5)))
            .build().into();
        // Tests bring their own.
        let base = if address.starts_with("http://") { address.to_string() } else { format!("https://{address}") };
        Bridge { agent, base, key: key.into() }
    }

    fn call(&self, way: &str, path: &str, body: Option<J>) -> Result<J, Problem> {
        let url = format!("{}{path}", self.base);
        let with_key = |r: ureq::http::request::Builder| r.uri(&url).header("hue-application-key", &self.key).header("content-type", "application/json");
        let request = with_key(ureq::http::Request::builder().method(way)).body(body.map_or(String::new(), |b| b.to_string())).map_err(|e| Problem::Other(e.to_string()))?;
        let mut answer = self.agent.run(request).map_err(|_| Problem::Unreachable)?;
        match answer.status().as_u16() {
            401 | 403 => return Err(Problem::Unlinked),
            429 | 503 => return Err(Problem::Busy),
            _ => {}
        }
        let status = answer.status();
        let text = answer.body_mut().with_config().limit(16 << 20).read_to_string().map_err(|_| Problem::Unreachable)?;
        let j: J = serde_json::from_str(&text).map_err(|_| Problem::Other(format!("The Hue Bridge gave an answer that makes no sense ({status}).")))?;
        // Some orders come with a warning although they work.
        if !status.is_success() {
            let what = j["errors"][0]["description"].as_str().unwrap_or("no reason given");
            return Err(Problem::Other(format!("The Hue Bridge refused: {what}")));
        }
        Ok(j)
    }

    pub fn about(address: &str) -> Result<About, Problem> {
        let j = Bridge::new(address, "").call("GET", "/api/0/config", None)?;
        let id = j["bridgeid"].as_str().ok_or(Problem::Other("There is something at this address, but no Hue Bridge.".into()))?.to_lowercase();
        Ok(About { id, name: j["name"].as_str().unwrap_or("Hue Bridge").into(), address: address.into() })
    }

    /// Asks to be let in. `None` until someone presses the button on the bridge.
    pub fn link(address: &str) -> Result<Option<Keys>, Problem> {
        // The part after # tells people which program it was; nothing personal.
        let j = Bridge::new(address, "").call("POST", "/api", Some(json!({ "devicetype": "lichtpult#lighting", "generateclientkey": true })))?;
        let word = |k: &str| j[0]["success"][k].as_str().map(str::to_string);
        if let Some(key) = word("username") {
            return Ok(Some(Keys { key, client_key: word("clientkey").unwrap_or_default() }));
        }
        match (j[0]["error"]["type"].as_i64(), j[0]["error"]["description"].as_str()) {
            (Some(101), _) => Ok(None),
            (_, Some(d)) => Err(Problem::Other(format!("The Hue Bridge refused: {d}"))),
            _ => Err(Problem::Other("The Hue Bridge gave an answer that makes no sense.".into())),
        }
    }

    pub fn contents(&self) -> Result<Contents, Problem> {
        Ok(contents(&self.call("GET", "/clip/v2/resource", None)?))
    }

    pub fn set_light(&self, id: &str, look: &Look, kind: Kind, fade_ms: u64) -> Result<(), Problem> {
        self.call("PUT", &format!("/clip/v2/resource/light/{id}"), Some(order(look, kind, fade_ms))).map(drop)
    }

    pub fn set_group(&self, id: &str, look: &Look, kind: Kind, fade_ms: u64) -> Result<(), Problem> {
        self.call("PUT", &format!("/clip/v2/resource/grouped_light/{id}"), Some(order(look, kind, fade_ms))).map(drop)
    }

    /// Puts a light into another room, together with others in the same lamp.
    pub fn move_light(&self, light: &str, room: &str) -> Result<(), Problem> {
        let gone = || Problem::Other("This light or room is no longer on the Hue Bridge.".into());
        let steps = moves(&self.call("GET", "/clip/v2/resource", None)?, light, room).ok_or_else(gone)?;
        let put = |id: &str, children: &J| self.call("PUT", &format!("/clip/v2/resource/room/{id}"), Some(json!({ "children": children }))).map(drop);
        for (i, (id, _, new)) in steps.iter().enumerate() {
            if let Err(p) = put(id, new) {
                // Better in the old room than in none.
                steps[..i].iter().rev().for_each(|(id, old, _)| drop(put(id, old)));
                return Err(p);
            }
        }
        Ok(())
    }

    /// The light blinks once.
    pub fn identify(&self, id: &str) -> Result<(), Problem> {
        self.call("PUT", &format!("/clip/v2/resource/light/{id}"), Some(json!({ "identify": { "action": "identify" } }))).map(drop)
    }

    /// Begins or ends taking in a stream.
    pub fn stream(&self, area: &str, on: bool) -> Result<(), Problem> {
        let action = if on { "start" } else { "stop" };
        self.call("PUT", &format!("/clip/v2/resource/entertainment_configuration/{area}"), Some(json!({ "action": action }))).map(drop)
    }
}

fn order(look: &Look, kind: Kind, fade_ms: u64) -> J {
    let on = if kind == Kind::Plug { look.level >= 0.5 } else { look.level > 0.0 };
    let mut j = json!({ "on": { "on": on } });
    if kind == Kind::Plug {
        return j;
    }
    j["dynamics"] = json!({ "duration": fade_ms });
    if on {
        let round = |v: f64| (v * 10000.0).round() / 10000.0;
        j["dimming"] = json!({ "brightness": round(look.level * 100.0).clamp(0.4, 100.0) });
        match (look.color, kind) {
            (Color::Xy(x, y), Kind::Color) => j["color"] = json!({ "xy": { "x": round(x), "y": round(y) } }),
            (Color::Kelvin(k), Kind::Color | Kind::White { .. }) => j["color_temperature"] = json!({ "mirek": (1e6 / k.max(1.0)).round().clamp(153.0, 500.0) as u16 }),
            _ => {}
        }
    }
    j
}

/// Rooms with what is in them before and after a light moved, first those it leaves.
fn moves(all: &J, light: &str, to: &str) -> Option<Vec<(String, J, J)>> {
    let items = || all["data"].as_array().into_iter().flatten();
    let device = items().find(|i| i["type"] == "light" && i["id"] == light)?["owner"]["rid"].as_str()?;
    let is = |c: &J| c["rid"] == device;
    let mut out = vec![];
    for r in items().filter(|r| r["type"] == "room") {
        let (id, old) = (r["id"].as_str()?, r["children"].as_array().cloned().unwrap_or_default());
        let mut new = old.clone();
        if id == to {
            if !old.iter().any(is) {
                new.push(json!({ "rid": device, "rtype": "device" }));
            }
            out.push((id.to_string(), json!(old), json!(new)));
        } else if old.iter().any(is) {
            new.retain(|c| !is(c));
            out.insert(0, (id.to_string(), json!(old), json!(new)));
        }
    }
    out.iter().any(|r| r.0 == to).then(|| { out.retain(|r| r.1 != r.2); out })
}

fn contents(all: &J) -> Contents {
    let items = |kind: &'static str| all["data"].as_array().into_iter().flatten().filter(move |i| i["type"] == kind);
    let id = |i: &J| i["id"].as_str().unwrap_or_default().to_string();
    let owner = |i: &J| i["owner"]["rid"].as_str().unwrap_or_default().to_string();
    let name = |i: &J| i["metadata"]["name"].as_str().or(i["name"].as_str()).unwrap_or("Unnamed").to_string();
    let away: Vec<String> = items("zigbee_connectivity").filter(|z| z["status"].as_str().is_some_and(|s| s != "connected")).map(owner).collect();
    // Lights belong to devices, and so do the parts that take a stream.
    let mut by_device: HashMap<String, Vec<String>> = HashMap::new();
    items("light").for_each(|l| by_device.entry(owner(l)).or_default().push(id(l)));
    let mut lights: Vec<Light> = items("light").map(|l| {
        let mirek = |k: &str| l["color_temperature"]["mirek_schema"][k].as_f64().filter(|m| *m > 0.0);
        let kind = if l["color"].is_object() {
            Kind::Color
        } else if l["color_temperature"].is_object() {
            Kind::White { low: 1e6 / mirek("mirek_maximum").unwrap_or(454.0), high: 1e6 / mirek("mirek_minimum").unwrap_or(153.0) }
        } else if l["dimming"].is_object() {
            Kind::Dimmer
        } else {
            Kind::Plug
        };
        Light { id: id(l), name: name(l), kind, there: !away.contains(&owner(l)) }
    }).collect();
    lights.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()).then(a.id.cmp(&b.id)));
    let refs = |list: &J, kind: &str| -> Vec<String> {
        list.as_array().into_iter().flatten().filter(|r| r["rtype"] == kind).filter_map(|r| r["rid"].as_str()).map(str::to_string).collect()
    };
    let groups = items("room").chain(items("zone")).chain(items("bridge_home")).filter_map(|g| {
        let mut lights = refs(&g["children"], "light");
        lights.extend(refs(&g["children"], "device").iter().filter_map(|d| by_device.get(d)).flatten().cloned());
        // Those of the whole home are rooms.
        for room in refs(&g["children"], "room") {
            let children = items("room").find(|r| id(r) == room).map(|r| refs(&r["children"], "device")).unwrap_or_default();
            lights.extend(children.iter().filter_map(|d| by_device.get(d)).flatten().cloned());
        }
        lights.sort();
        lights.dedup();
        Some(Group { id: refs(&g["services"], "grouped_light").into_iter().next()?, lights }).filter(|g| !g.lights.is_empty())
    }).collect();
    let mut rooms: Vec<Room> = items("room").map(|r| Room {
        id: id(r),
        name: name(r),
        lights: refs(&r["children"], "device").iter().filter_map(|d| by_device.get(d)).flatten().cloned().collect(),
    }).collect();
    rooms.sort_by_key(|r| r.name.to_lowercase());
    let taker: HashMap<String, String> = items("entertainment").filter_map(|e| Some((id(e), by_device.get(&owner(e))?.first()?.clone()))).collect();
    let areas = items("entertainment_configuration").map(|a| Area {
        id: id(a),
        name: name(a),
        channels: a["channels"].as_array().into_iter().flatten().filter_map(|c| {
            let member = c["members"][0]["service"]["rid"].as_str()?;
            Some((u8::try_from(c["channel_id"].as_u64()?).ok()?, taker.get(member)?.clone()))
        }).collect(),
    }).collect();
    Contents { lights, groups, rooms, areas }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// A home with a colour bulb, a white one, a plug, and an area for the bulb.
    pub fn home() -> J {
        let of = |kind: &str, id: &str, owner: &str, more: J| {
            let mut j = json!({ "type": kind, "id": id, "owner": { "rid": owner, "rtype": "device" } });
            more.as_object().unwrap().iter().for_each(|(k, v)| j[k] = v.clone());
            j
        };
        let r = |rtype: &str, rid: &str| json!({ "rtype": rtype, "rid": rid });
        json!({ "errors": [], "data": [
            of("light", "l1", "d1", json!({ "metadata": { "name": "Sofa" }, "color": { "xy": {} }, "color_temperature": {}, "dimming": {} })),
            of("light", "l2", "d2", json!({ "metadata": { "name": "Desk" }, "color_temperature": { "mirek_schema": { "mirek_minimum": 200, "mirek_maximum": 500 } }, "dimming": {} })),
            of("light", "l3", "d3", json!({ "metadata": { "name": "Plug" } })),
            of("zigbee_connectivity", "z", "d3", json!({ "status": "connectivity_issue" })),
            of("entertainment", "e1", "d1", json!({})),
            { "type": "room", "id": "r1", "children": [r("device", "d1"), r("device", "d2")], "services": [r("grouped_light", "g1")] },
            { "type": "bridge_home", "id": "h", "children": [r("room", "r1"), r("device", "d3")], "services": [r("grouped_light", "g0")] },
            { "type": "entertainment_configuration", "id": "0a0b0c0d-0000-4000-8000-000000000001", "metadata": { "name": "TV" }, "channels": [
                { "channel_id": 0, "members": [{ "service": r("entertainment", "e1") }] },
                { "channel_id": 1, "members": [{ "service": r("entertainment", "gone") }] },
            ] },
        ] })
    }

    #[test]
    fn reads_a_home() {
        let c = contents(&home());
        let light = |id: &str, name: &str, kind, there| Light { id: id.into(), name: name.into(), kind, there };
        assert_eq!(c.lights, [light("l2", "Desk", Kind::White { low: 2000.0, high: 5000.0 }, true), light("l3", "Plug", Kind::Plug, false), light("l1", "Sofa", Kind::Color, true)]);
        let group = |id: &str, l: &[&str]| Group { id: id.into(), lights: l.iter().map(|s| s.to_string()).collect() };
        assert_eq!(c.groups, [group("g1", &["l1", "l2"]), group("g0", &["l1", "l2", "l3"])]);
        assert_eq!((c.areas.len(), &c.areas[0].name[..], &c.areas[0].channels), (1, "TV", &vec![(0, "l1".to_string())]));
        assert_eq!(contents(&json!({ "odd": 1 })), Contents::default());
    }

    #[test]
    fn moves_between_rooms() {
        let mut h = home();
        let room = json!({ "type": "room", "id": "r2", "metadata": { "name": "Attic" }, "children": [], "services": [] });
        h["data"].as_array_mut().unwrap().push(room);
        let c = contents(&h);
        let names: Vec<_> = c.rooms.iter().map(|r| (&r.name[..], r.lights.len())).collect();
        assert_eq!(names, [("Attic", 0), ("Unnamed", 2)]);
        let device = |d: &str| json!({ "rid": d, "rtype": "device" });
        // It leaves before it arrives, and the others stay.
        let m = moves(&h, "l1", "r2").unwrap();
        assert_eq!(m.iter().map(|m| (&m.0[..], &m.2)).collect::<Vec<_>>(), [("r1", &json!([device("d2")])), ("r2", &json!([device("d1")]))]);
        // One without a room so far, one that is there already, and nonsense.
        assert_eq!(moves(&h, "l3", "r2").unwrap().len(), 1);
        assert!(moves(&h, "l1", "r1").unwrap().is_empty());
        assert!(moves(&h, "l1", "gone").is_none() && moves(&h, "gone", "r2").is_none());
    }

    #[test]
    fn orders() {
        let red = Look { level: 0.5, color: Color::Xy(0.7, 0.3) };
        assert_eq!(order(&red, Kind::Color, 200), json!({ "on": { "on": true }, "dimming": { "brightness": 50.0 }, "color": { "xy": { "x": 0.7, "y": 0.3 } }, "dynamics": { "duration": 200 } }));
        assert_eq!(order(&Look { level: 1.0, color: Color::Kelvin(2000.0) }, Kind::White { low: 0.0, high: 0.0 }, 0)["color_temperature"]["mirek"], 500);
        assert_eq!(order(&Look::default(), Kind::Color, 100), json!({ "on": { "on": false }, "dynamics": { "duration": 100 } }));
        assert_eq!(order(&Look { level: 0.4, ..red }, Kind::Plug, 100), json!({ "on": { "on": false } }));
    }
}
