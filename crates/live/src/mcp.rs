//! Lets AI assistants run the show, over the Model Context Protocol (streamable
//! HTTP, JSON replies only).

use crate::view;
use lichtpult_core::{extra::{self, Lamps}, effect::{Kind, Order, READY}, feature::{FadePart, Feature, FEATURES}, own::{self, Own, Part, Slot}, motion::{Curve, Path, PathKind, CURVES, FADES, PATHS}, patch::NewLights, modify::MODIFIERS, pattern::Pattern, stage::{Thing, THINGS}, Effect, EffectLength, EffectShape, Look, Modifier, Preset, Profile, PresetBody, Sequence, Show, Step, Value};
use crate::{find_cue, find_preset, Command, Live, Place};
use serde_json::{json, Value as Json};
use std::{io, net::SocketAddr, sync::{atomic::{AtomicBool, Ordering}, Arc}};
use tiny_http::{Header, Method, Request, Response, Server};

pub const PORT: u16 = 21680;
const MAX_BODY: usize = 1 << 20;

pub const INTRO: &str = "Lichtpult controls stage lighting. Start with list_fixtures to learn where every light hangs \
and what it can do, and list_cues for looks that already exist. Prefer existing cues; use preview_cue to see a cue \
without anyone in the room noticing. set_lights and spread_lights override cues until clear_lights; create_cue keeps such a look \
as a button, save_preset as a building block. create_effect makes rainbows, chases and movements that run by themselves, create_sequence plays presets one after the other. modify makes a running cue faster, darker or turned without changing it. undo takes back the last change to the show, whoever made it. Changes are visible to the \
audience at once: avoid blackouts, fast strobe and big jumps unless asked. Positions are on the drawn plan: x runs \
from 0 (left) to 1 (right) and y from 0 (bottom) to 1 (top), as the operator sees it. list_stage tells what stands around the lights, such as trusses, drums and the audience; if it is empty, offer to add it. Whether up means higher or \
further back depends on the drawing, and heights are unknown unless height_m is set, so do not claim to aim at an \
exact point in the room.";

/// Listens in the background. With `allow` off, tools that change something refuse.
pub fn serve(live: Arc<Live>, addr: SocketAddr, allow: Arc<AtomicBool>) -> io::Result<SocketAddr> {
    listen(addr, "/mcp".into(), move |m| rpc(&live, allow.load(Ordering::Relaxed), m))
}

/// Answers messages sent to `path` with `reply`, in the background.
pub fn listen(addr: SocketAddr, path: String, reply: impl Fn(&Json) -> Option<Json> + Send + 'static) -> io::Result<SocketAddr> {
    let server = Server::http(addr).map_err(|e| io::Error::other(e.to_string()))?;
    let bound = server.server_addr().to_ip().ok_or_else(|| io::Error::other("no address"))?;
    std::thread::spawn(move || {
        for request in server.incoming_requests() {
            answer(&path, &reply, request);
        }
    });
    Ok(bound)
}

fn answer(path: &str, reply: &dyn Fn(&Json) -> Option<Json>, mut request: Request) {
    let header = |r: &Request, name: &'static str| {
        r.headers().iter().find(|h| h.field.equiv(name)).map(|h| h.value.as_str().to_string())
    };
    // Web pages the user happens to visit must not reach the lights: browsers
    // send an Origin, and after DNS rebinding a foreign Host.
    let host = header(&request, "Host").unwrap_or_default();
    let local = ["localhost", "127.0.0.1", "[::1]"].iter()
        .any(|h| host == *h || host.strip_prefix(h).is_some_and(|p| p.starts_with(':')));
    let (code, body) = if header(&request, "Origin").is_some() || !local {
        (403, None)
    } else if request.url() != path {
        (404, None)
    } else if *request.method() != Method::Post {
        (405, None)
    } else {
        let mut text = String::new();
        let mut reader = io::Read::take(request.as_reader(), MAX_BODY as u64);
        match io::Read::read_to_string(&mut reader, &mut text).ok().and_then(|_| serde_json::from_str(&text).ok()) {
            None => (400, Some(json!({ "jsonrpc": "2.0", "id": null, "error": { "code": -32700, "message": "not valid JSON" } }))),
            Some(message) => match reply(&message) {
                Some(reply) => (200, Some(reply)),
                None => (202, None),
            },
        }
    };
    let mut response = Response::from_string(body.map_or(String::new(), |b| b.to_string())).with_status_code(code).with_chunked_threshold(usize::MAX);
    if let Ok(h) = Header::from_bytes("Content-Type", "application/json") {
        response.add_header(h);
    }
    // The client may be gone; nothing to do about it.
    let _ = request.respond(response);
}

/// One JSON-RPC message. Notifications get no answer.
pub fn rpc(live: &Live, allow: bool, m: &Json) -> Option<Json> {
    rpc_with(m, &|name, a| use_tool(live, allow, name, a))
}

/// What a tool says, as text.
pub fn use_tool(live: &Live, allow: bool, name: &str, a: &Json) -> Result<String, String> {
    call(live, allow, name, a).map(|v| match v {
        Json::String(s) => s,
        v => v.to_string(),
    })
}

/// How much a tool can upset.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Weight {
    /// Changes nothing.
    Looks,
    /// Changes lights or the show, and is easy to take back.
    Changes,
    /// Takes something away, or reaches further than one look.
    Careful,
}

pub fn weight(name: &str, a: &Json) -> Weight {
    match name {
        "list_fixtures" | "list_cues" | "get_state" | "preview_cue" | "list_presets" | "list_light_types" | "list_stage" => Weight::Looks,
        "delete_cue" | "delete_preset" | "remove_lights" | "remove_from_stage" | "change_light_type" | "command_lights" | "send_midi" | "undo" => Weight::Careful,
        "set_global" => {
            let gentle = |(k, v): (&String, &Json)| matches!(k.as_str(), "master" | "bpm") || k == "blind" && v == &json!(true);
            if a.as_object().is_some_and(|o| o.iter().all(gentle)) { Weight::Changes } else { Weight::Careful }
        }
        "switch_cue" | "show_page" | "set_lights" | "spread_lights" | "set_defaults" | "group_lights" | "modify" | "switch_preset" | "save_preset" | "create_effect"
        | "edit_effect" | "create_sequence" | "edit_sequence" | "create_cue" | "edit_cue" | "add_lights" | "describe_light_type" | "edit_light" | "add_to_stage"
        | "edit_stage" | "clear_lights" => Weight::Changes,
        _ => Weight::Careful,
    }
}

/// One message, with tools that somebody else looks after.
pub fn rpc_with(m: &Json, run: &dyn Fn(&str, &Json) -> Result<String, String>) -> Option<Json> {
    let id = m.get("id")?;
    let params = &m["params"];
    let result = match m["method"].as_str().unwrap_or("") {
        "initialize" => {
            let known = ["2025-11-25", "2025-06-18", "2025-03-26"];
            let version = params["protocolVersion"].as_str().filter(|v| known.contains(v)).unwrap_or("2025-06-18");
            Ok(json!({
                "protocolVersion": version,
                "capabilities": { "tools": {} },
                "serverInfo": { "name": "lichtpult", "version": env!("CARGO_PKG_VERSION") },
                "instructions": INTRO,
            }))
        }
        "ping" => Ok(json!({})),
        "tools/list" => Ok(json!({ "tools": tools() })),
        "tools/call" => {
            let (text, error) = match run(params["name"].as_str().unwrap_or(""), &params["arguments"]) {
                Ok(s) => (s, false),
                Err(e) => (e, true),
            };
            Ok(json!({ "content": [{ "type": "text", "text": text }], "isError": error }))
        }
        other => Err(json!({ "code": -32601, "message": format!("unknown method {other}") })),
    };
    Some(match result {
        Ok(r) => json!({ "jsonrpc": "2.0", "id": id, "result": r }),
        Err(e) => json!({ "jsonrpc": "2.0", "id": id, "error": e }),
    })
}

pub fn tools() -> Json {
    let tool = |name: &str, about: &str, props: Json, required: &[&str], reads: bool| json!({
        "name": name,
        "description": about,
        "inputSchema": { "type": "object", "properties": props, "required": required, "additionalProperties": false },
        "annotations": { "readOnlyHint": reads, "destructiveHint": matches!(name, "delete_cue" | "delete_preset" | "remove_lights" | "remove_from_stage"), "openWorldHint": false },
    });
    let names = json!({ "type": "array", "items": { "type": "string" }, "description": "Names or ids of fixtures, or names of groups" });
    let presets = json!({ "type": "array", "items": { "type": "string" }, "description": "Names or ids from list_presets" });
    let preset = json!({ "type": "string", "description": "Name or id from list_presets" });
    let with = |more: Json, base: &Json| {
        let mut all = base.clone();
        if let (Some(a), Json::Object(m)) = (all.as_object_mut(), more) {
            a.extend(m);
        }
        all
    };
    let points = json!({ "type": "array", "minItems": 2, "maxItems": 200, "items": { "type": "array", "items": { "type": "number" }, "minItems": 2, "maxItems": 2 } });
    let keys = |list: &[(&'static str, &str)]| list.iter().map(|k| k.0).collect::<Vec<_>>();
    let how = |what: &str| json!({ "description": format!("{what}: a ready-made one, or points [time, progress] from [0, 0] to [1, 1]. straight is the usual"), "oneOf": [{ "type": "string", "enum": keys(FADES) }, points] });
    let features = json!({ "type": "array", "items": { "type": "string", "enum": FEATURES.iter().map(|f| f.1).collect::<Vec<_>>() }, "description": "All if left out" });
    let leds = json!({ "type": "array", "items": { "type": "integer", "minimum": 1 }, "description": "Only these LEDs (or rings, or halves), counted from 1; `leds` in list_fixtures tells how many there are and where. The whole light if left out" });
    let effect = json!({
        "seconds": { "type": "number", "minimum": 0.05, "description": "Length of one round. Gentle movement takes 6 or more" },
        "beats": { "type": "number", "minimum": 0.125, "description": "Length of one round in beats of the tempo, instead of seconds" },
        "order": { "type": "string", "enum": ["left_to_right", "right_to_left", "front_to_back", "back_to_front", "name", "random", "shuffle"], "description": "How the lights take turns, on the plan. front is the bottom of the plan" },
        "start": { "type": "string", "enum": ["end", "centre", "ends"], "description": "Where it begins: one end, from the centre outwards, or from both ends inwards" },
        "leds": { "type": "boolean", "description": "Every LED takes its own turn instead of every light" },
        "offset": { "type": "number", "minimum": -10, "maximum": 10, "description": "Rounds between first and last light: 0 is all together" },
        "colors": { "type": "array", "items": { "type": "string" }, "minItems": 1, "description": "#rrggbb, for color_fade, color_chase, drops and fire. The first of drops and fire is the background" },
        "low": { "type": "number", "minimum": 0, "maximum": 1, "description": "Lowest brightness of wave, breathe, beat_flash, twinkle" },
        "high": { "type": "number", "minimum": 0, "maximum": 1 },
        "area": { "type": "array", "items": { "type": "number" }, "minItems": 4, "maxItems": 4, "description": "Of a movement, in degrees: middle pan, middle tilt, width, height" },
        "curve": { "description": "Your own shape of wave, breathe and other brightness effects: a list of points [time, brightness], both 0 to 1, from left to right, the first at 0 and the last at 1. Two points at the same time make a jump. Or the name of a ready-made one", "oneOf": [points, { "type": "string", "enum": keys(CURVES) }] },
        "smooth": { "type": "boolean", "description": "Round off the points of \"curve\"; default false" },
        "path": { "description": "Your own way of a movement: a list of points [pan, tilt] in degrees, which closes by itself. Or the name of a ready-made one", "oneOf": [points, { "type": "string", "enum": keys(PATHS) }] },
        "path_style": { "type": "string", "enum": ["smooth", "line", "points"], "description": "Between the points: rounded, straight, or jumping" },
        "mirror": { "type": "boolean", "description": "Lights on the left move the other way round" },
    });
    let ready = READY.iter().map(|r| format!("{} ({})", r.key, r.about)).collect::<Vec<_>>().join("; ");
    let meanings = format!("Colour wheels: \"#rrggbb\", or \"#rrggbb/#rrggbb\" for two halves. Gobos and prisms: a name, \"shake:NAME\" for a shaking gobo. Or one of these: {}",
        ["strobe", "frost", "move_speed", "color_wheel", "gobo", "gobo_turn", "prism", "command"].map(|k| format!("{k} {}", own::meanings(k).iter().map(|m| if m.0.is_empty() { "\"\" (a slider)" } else { m.0 }).collect::<Vec<_>>().join(", "))).join("; "));
    let section = json!({ "type": "object", "properties": {
        "from": { "type": "integer", "minimum": 0, "maximum": 255 },
        "to": { "type": "integer", "minimum": 0, "maximum": 255 },
        "what": { "type": "string", "description": meanings },
        "slider": { "type": "boolean", "description": "For own: these values go from less to more, such as a speed" },
        "seconds": { "type": "number", "minimum": 0.1, "maximum": 30, "description": "For command: how long to send it; default 5" },
        "falls": { "type": "boolean", "description": "From fast to slow; for move_speed from slow to fast" },
    }, "required": ["from", "to", "what"] });
    let midi = json!({ "type": "object", "description": "One of {\"note\":{\"channel\":1,\"note\":60,\"velocity\":127}} (velocity 0 lets go), {\"cc\":{\"channel\":1,\"cc\":7,\"value\":127}}, {\"program\":{\"channel\":1,\"program\":5}}, {\"sysex\":[bytes between F0 and F7]}. Channels count from 1" });
    let steps = json!({
        "type": "array", "description": "In order. Not other sequences.",
        "items": { "type": "object", "required": ["preset"], "additionalProperties": false, "properties": {
            "preset": preset, "hold": { "type": "number", "minimum": 0 }, "fade": { "type": "number", "minimum": 0 },
            "beats": { "type": "number", "exclusiveMinimum": 0, "description": "Times the length of the others, on the beat; default 1" },
            "fade_curve": { "description": "As fade_curve of the whole sequence, for a step with its own fade" },
        } },
    });
    let own = |keys: Json| json!({
        "type": "array", "description": "Other curves for some values or lights; replaces the list. The first that fits counts",
        "items": { "type": "object", "additionalProperties": false, "properties": with(keys, &json!({ "features": features, "fixtures": names })) },
    });
    let sequence = json!({
        "steps": steps,
        "hold": { "type": "number", "minimum": 0, "description": "Seconds each step stays" },
        "fade": { "type": "number", "minimum": 0, "description": "Seconds to the next step" },
        "fade_curve": how("How the steps fade into each other"),
        "own_curves": own(json!({ "curve": { "description": "As fade_curve" } })),
        "beats_per_step": { "type": "number", "minimum": 0, "description": "Steps follow the tempo instead of hold; 0 goes back to hold" },
        "repeat": { "type": "integer", "minimum": 0, "description": "Times to run; 0 is until stopped" },
        "play": { "type": "string", "enum": ["forwards", "backwards", "back_and_forth", "random"] },
        "stay_on_last": { "type": "boolean", "description": "Keep the last step after the last run" },
    });
    let fade = json!({ "type": "number", "minimum": 0, "description": "Seconds; the cue's own time if left out" });
    let kinds: Vec<Thing> = THINGS.iter().map(|t| t.0).filter(|k| *k != Thing::Picture).collect();
    let kind = json!({ "type": "string", "enum": kinds, "description": "text is a label, desk a mixing desk, round a circle" });
    let thing = json!({
        "name": { "type": "string", "description": "What people call it, or the words of a label" },
        "plan": { "type": "array", "items": { "type": "number" }, "minItems": 2, "maxItems": 2, "description": "Its middle, on the same plan as position.plan of list_fixtures: x to the right, y up, the audience usually at the bottom. New things find a usual place if left out" },
        "size": { "type": "array", "items": { "type": "number", "minimum": 0.5, "maximum": 5000 }, "minItems": 2, "maxItems": 2, "description": "Width and depth before turning; lights stand about 30 apart. The usual size if left out" },
        "rotation_deg": { "type": "number", "description": "Counter-clockwise" },
        "height_m": { "type": "number", "minimum": 0, "maximum": 100, "description": "Measured height of its top, or of a truss, above the floor. Do not guess" },
    });
    json!([
        tool("list_fixtures", "Every light: position on the plan, neighbours, what it can do, and what it is doing right now.", json!({}), &[], true),
        tool("list_cues", "Every cue by page, with its colours and contents. Cues with the same group number replace each other.", json!({}), &[], true),
        tool("get_state", "What is on now: page, cues, manual values, master, tempo, outputs.", json!({}), &[], true),
        tool("preview_cue", "What a cue would do to every light after some seconds, on its own. Changes nothing.", json!({
            "cue": { "type": "string", "description": "Name or id" },
            "seconds": { "type": "number", "minimum": 0, "description": "Time since its start; default 0" },
        }), &["cue"], true),
        tool("switch_cue", "Turn a cue on or off.", json!({
            "cue": { "type": "string", "description": "Name or id" },
            "on": { "type": "boolean" },
            "fade": fade,
        }), &["cue", "on"], false),
        tool("show_page", "Show another page. Only cues of the page on show give light; the others wait.", json!({
            "page": { "type": "string" },
        }), &["page"], false),
        tool("set_lights", "Set values on lights by hand, above all cues. All or nothing: a wrong value changes no light.", json!({
            "fixtures": names,
            "values": {
                "type": "object",
                "description": "Keys and ranges as in `controls` of list_fixtures, e.g. {\"dimmer\": 0.8, \"color\": \"#ff8800\", \"pan\": 30}. A gobo is a pattern in the beam; gobo_spin and prism_spin are turns per second, below 0 to the left, and 0 stops. gobo_angle and prism_angle hold still at an angle. gobo_shake shakes the gobo so many times a second. color_spin and gobo_wheel_spin turn the whole wheel, so all its colours or gobos pass by. gobo_bounce and prism_bounce swing to and fro, in turns per second. move_speed 1 lets a head move as fast as it can. own holds what only this kind of light has, such as its built-in programs: {\"own\": {\"Program\": \"Rainbow\", \"Program speed\": 0.4}}, {\"choice\": \"Rainbow\", \"level\": 0.4} where a choice has a level, and \"off\" to end it. What such a program looks like is not known here. On flame, spark and laser machines set it only if the operator asks for exactly that",
            },
            "leds": leds,
        }), &["fixtures", "values"], false),
        tool("command_lights", "Send lights a command they need to hear for a few seconds: lamp on, lamp off, or a reset and others from `commands` of list_fixtures. A reset moves the light through its whole range and a lamp needs minutes to cool down, so never do it during a show unless the operator asks for it.", json!({
            "fixtures": names,
            "command": { "type": "string", "description": "\"Lamp on\", \"Lamp off\" or a name from `commands`" },
        }), &["fixtures", "command"], false),
        tool("spread_lights", "Spread a value over several lights by hand: the first light gets the first value, the last light the last, and those between something in between. For colour gradients, fans of beams and brightness slopes. Lights that cannot do it are passed over.", json!({
            "fixtures": names,
            "what": { "type": "string", "enum": view::SPREADS.iter().map(|s| s.0).collect::<Vec<_>>() },
            "values": { "type": "array", "minItems": 2, "items": {}, "description": "Numbers as in `controls`, or colours like \"#ff8800\". A fan of beams is pan or tilt from e.g. -30 to 30" },
            "at": { "type": "array", "items": { "type": "number", "minimum": 0, "maximum": 1 }, "description": "Where each value belongs, 0 to 1. Equal steps if left out" },
            "along": { "type": "object", "description": "order: left_to_right (default), top_to_bottom, name or address. mirror: from the outside to the middle. reverse. by_distance: lights further apart differ more. each_led: every LED of strips and panels instead of every light", "additionalProperties": false, "properties": {
                "order": { "type": "string", "enum": ["left_to_right", "top_to_bottom", "name", "address"] },
                "mirror": { "type": "boolean" }, "reverse": { "type": "boolean" }, "by_distance": { "type": "boolean" }, "each_led": { "type": "boolean" },
            } },
        }), &["fixtures", "what", "values"], false),
        tool("set_defaults", "What lights do while no cue, preset or hand tells them anything, e.g. a head that looks forward instead of straight up. Saved in the show, for each light on its own. Values take the same words as set_lights.", json!({
            "fixtures": names,
            "values": { "type": "object" },
            "leds": leds,
            "reset": with(json!({ "description": "Go back to the original for these; an empty list means everything" }), &features),
        }), &["fixtures"], false),
        tool("group_lights", "Make a group of lights that people select together. Its name works wherever fixtures are asked for. A light has one group at most.", json!({
            "fixtures": names,
            "name": { "type": "string", "description": "Made from the names of the lights if left out" },
            "group": { "type": "boolean", "description": "false dissolves the groups of these lights" },
        }), &["fixtures"], false),
        tool("modify", "Change what a cue, a frame of buttons or a cuelist gives out while it runs, e.g. slower, darker, turned to the left. Give exactly one of cue, frame, cuelist. It does not switch anything on and does not change the show, unless slider is set.", json!({
            "cue": { "type": "string", "description": "Name or id" },
            "frame": { "type": "string", "description": "Name of a frame from list_cues" },
            "cuelist": { "type": "string", "description": "Name of the page with the cuelist" },
            "modifier": { "type": "string", "enum": MODIFIERS.iter().map(|m| m.1).collect::<Vec<_>>(), "description": "1 changes nothing for speed, beatMultiplier, fadeTime, dimmer, xfadeToColor, focus, zoomAngle, irisSize, frostAmount and fogAmount, which are multiplied; 0 for the others, which are added. A beatMultiplier of 2 is half as fast" },
            "value": { "type": "number", "description": "Back to the start value if left out. hue, panAngle and tiltAngle in degrees, colorTemperature in Kelvin, timeOffset and greenSaturation -1..1" },
            "slider": { "type": "boolean", "description": "true gives it a slider on the page that starts at value; false takes the slider away" },
        }), &["modifier"], false),
        tool("list_presets", "Every preset of the palette: the building blocks of cues.", json!({}), &[], true),
        tool("switch_preset", "Turn a preset on or off, above all cues.", json!({ "preset": preset, "on": { "type": "boolean" } }), &["preset", "on"], false),
        tool("save_preset", "Keep what set_lights holds right now as a new preset. It takes over from set_lights and stays on.", json!({ "name": { "type": "string" } }), &["name"], false),
        tool("create_effect", "Make a preset that moves by itself. It stays off; try it with switch_preset, use it in create_cue.", with(json!({
            "effect": { "type": "string", "enum": READY.iter().map(|r| r.key).collect::<Vec<_>>(), "description": ready },
            "like": { "type": "string", "description": "Instead of effect: name or id of a preset whose effects these lights get too, as a copy of their own" },
            "template": { "type": "string", "description": "Instead of effect: an effect the user kept as a template. A wrong name answers with the list" },
            "fixtures": names,
            "name": { "type": "string" },
            "add_to": { "type": "string", "description": "Name or id of a preset that gets this effect as well, instead of a new preset" },
            "light_on": { "type": "boolean", "description": "Also switch these lights on in full. Default true for a new colour or movement preset; without it something else must set their dimmer" },
        }), &effect), &["fixtures"], false),
        tool("edit_effect", "Change an effect of a preset. Only what you give changes.", with(json!({
            "preset": preset,
            "number": { "type": "integer", "minimum": 1, "description": "Which effect, if it has several; default 1" },
            "name": { "type": "string", "description": "New name of the preset" },
            "fixtures": names,
            "remove": { "type": "boolean", "description": "Take this effect out of the preset" },
            "save_template": { "type": "string", "description": "Also keep the effect under this name, to use it again with create_effect" },
        }), &effect), &["preset"], false),
        tool("create_sequence", "Make a preset that plays others one after the other. It stays off; try it with switch_preset.", with(json!({ "name": { "type": "string" } }), &sequence), &["name", "steps"], false),
        tool("edit_sequence", "Change a sequence. Only what you give changes; steps replaces all steps.", with(json!({ "preset": preset, "name": { "type": "string" } }), &sequence), &["preset"], false),
        tool("delete_preset", "Remove a preset, also from the cues and sequences that use it. undo brings it back.", json!({ "preset": preset }), &["preset"], false),
        tool("create_cue", "Add a cue. Without presets it takes over what set_lights and the palette hold right now and is switched on in their place.", json!({
            "name": { "type": "string" },
            "presets": presets,
            "page": { "type": "string", "description": "The page on show if left out" },
            "in_cuelist": { "type": "boolean", "description": "Put it at the end of the page's cuelist instead of on a button" },
        }), &["name"], false),
        tool("edit_cue", "Change a cue. Only what you give changes.", json!({
            "cue": { "type": "string", "description": "Name or id" },
            "name": { "type": "string" },
            "add_presets": presets,
            "remove_presets": presets,
            "add_set_lights": { "type": "boolean", "description": "Put the values from set_lights into the cue" },
            "fade_in": { "type": "number", "minimum": 0, "description": "Seconds" },
            "fade_out": { "type": "number", "minimum": 0, "description": "Seconds" },
            "time_code": { "type": "string", "description": "When a cuelist that follows MIDI time code goes there, such as 1:02:03.5; empty for never. Only in cuelists" },
            "at_start": { "type": "boolean", "description": "Goes on when the show opens. Only for buttons" },
            "at_end": { "type": "boolean", "description": "Lit for half a second before the show closes, so moving heads stay where it puts them. Only for buttons" },
            "fade_in_curve": how("How it fades in"),
            "fade_out_curve": how("How it fades out; in a cuelist, how it goes over to the next cue"),
            "own_curves": own(json!({ "in": { "description": "As fade_in_curve" }, "out": { "description": "As fade_out_curve" } })),
        }), &["cue"], false),
        tool("delete_cue", "Remove a cue and its button. undo brings it back.", json!({
            "cue": { "type": "string", "description": "Name or id" },
        }), &["cue"], false),
        tool("list_light_types", "Light types that add_lights can use, with their modes and the next free address.", json!({
            "find": { "type": "string", "description": "Words of the maker or model. Only the first 60 matches are listed." },
        }), &[], true),
        tool("add_lights", "Patch new lights at DMX addresses in a row. The type and mode must match the real light, so ask the operator if unsure. They stand in a line below the others unless placed with edit_light.", json!({
            "type": { "type": "string", "description": "Name from list_light_types" },
            "mode": { "type": "integer", "minimum": 0, "description": "Number of the mode; default 0" },
            "count": { "type": "integer", "minimum": 1, "maximum": 512, "description": "Default 1" },
            "name": { "type": "string", "description": "Of the first light. A number at its end counts up." },
            "universe": { "type": "integer", "minimum": 1 },
            "address": { "type": "integer", "minimum": 1, "maximum": 512, "description": "Of the first light. Needs universe too; the first free place if both are left out." },
            "leds": { "type": "integer", "minimum": 1, "maximum": 512, "description": "LEDs per strip, for types with channels per LED" },
        }), &["type"], false),
        tool("describe_light_type", "Make a light type from the channel list in the manual of a light, for lights that list_light_types does not have. With the name of a type made this way before, that one is corrected, also in the show. Then use add_lights. Take the numbers from the manual or the operator, never guess them.", json!({
            "name": { "type": "string", "description": "Maker and model" },
            "channels": { "type": "array", "minItems": 1, "description": "In the order of the manual, for one mode", "items": { "type": "object", "properties": {
                "kind": { "type": "string", "enum": lichtpult_core::own::PARTS.iter().map(|p| p.0).collect::<Vec<_>>(), "description": "own is a built-in program, its speed or another setting by name: a slider without does, else one named choice per entry. command is lamp on, lamp off and resets. fixed stays at value" },
                "value": { "type": "integer", "minimum": 0, "maximum": 255, "description": "Where fixed stays, and where own and command rest when nothing is set; default 0" },
                "name": { "type": "string", "description": "For own: what the manual calls the program or setting" },
                "every_head": { "type": "boolean", "description": "Comes once per head, one head after the other" },
                "head": { "type": "integer", "minimum": 1, "description": "Only for this head, for manuals that list red 1, red 2 and so on" },
                "does": { "type": "array", "description": "For strobe, frost, wheels, gobos, prisms, what turns them, move_speed, own and command: which values do what. The usual layout if left out.", "items": section },
            }, "required": ["kind"] } },
            "heads": { "type": "integer", "minimum": 1, "maximum": 512, "description": "Heads or LEDs with channels of their own; default 1" },
            "side_by_side": { "type": "integer", "minimum": 1, "description": "Heads per row, if they form several rows" },
            "rows_alternate": { "type": "boolean", "description": "Every second row is wired backwards" },
            "strip": { "type": "boolean", "description": "An LED strip of any length: every LED has all these channels" },
            "pan_deg": { "type": "number", "description": "Whole range, default 540" },
            "tilt_deg": { "type": "number", "description": "Whole range, default 270" },
        }), &["name", "channels"], false),
        tool("edit_light", "Change a light's name, address or place. Only what you give changes.", json!({
            "light": { "type": "string", "description": "Name or id" },
            "name": { "type": "string" },
            "mode": { "type": "integer", "minimum": 0 },
            "universe": { "type": "integer", "minimum": 1 },
            "address": { "type": "integer", "minimum": 1, "maximum": 512 },
            "plan": { "type": "array", "items": { "type": "number" }, "minItems": 2, "maxItems": 2, "description": "Place as in position.plan of list_fixtures: x to the right, y up. New lights are 30 apart." },
            "height_m": { "type": "number", "minimum": 0, "maximum": 100, "description": "Measured height above the floor" },
            "home_deg": { "type": "number", "description": "Where it points at pan 0: 0 is right, 90 is up on the plan" },
            "in_use": { "type": "boolean", "description": "false for a broken or missing light: it stays in the show, but dark" },
        }), &["light"], false),
        tool("change_light_type", "Make lights in the show another type, for example when the venue has different ones or a stand-in becomes the real light. Places, presets, cues and effects stay as far as the new type can do them. The answer tells which lights got a new address, which must then be set on the real light, and what is lost. Ask the operator for type and mode if unsure.", json!({
            "fixtures": names,
            "type": { "type": "string", "description": "Name from list_light_types" },
            "mode": { "type": "integer", "minimum": 0, "description": "Number of the mode; the first that lights up if left out" },
            "leds": { "type": "integer", "minimum": 1, "maximum": 512, "description": "LEDs per strip, for types with channels per LED; as before if left out" },
        }), &["fixtures", "type"], false),
        tool("remove_lights", "Take lights out of the show, also from its presets. undo brings them back.", json!({ "fixtures": names }), &["fixtures"], false),
        tool("list_stage", "What stands and hangs around the lights: trusses, risers, people, instruments, the audience, labels. x and y are on the same scale as the lights, so things outside of them go below 0 or above 1.", json!({}), &[], true),
        tool("add_to_stage", "Draw something on the plan. It does not touch any light.", with(json!({ "kind": kind }), &thing), &["kind"], false),
        tool("edit_stage", "Move or change something on the plan. Only what you give changes.", with(json!({ "thing": { "type": "string", "description": "Name or id from list_stage" }, "kind": kind }), &thing), &["thing"], false),
        tool("remove_from_stage", "Take something off the plan. undo brings it back.", json!({ "thing": { "type": "string", "description": "Name or id from list_stage" } }), &["thing"], false),
        tool("send_midi", "Tell another program or device over MIDI when something goes on or off. Replaces what was set for it before; without on and off it is taken away.", json!({
            "cue": { "type": "string", "description": "Name or id. Give either cue, preset, page or when" },
            "preset": preset,
            "page": { "type": "string" },
            "when": { "type": "string", "enum": ["blackout", "freeze", "cuelist"] },
            "to": { "type": "string", "description": "Name of a MIDI output. Left out it is Lichtpult's own port, which other programs can choose" },
            "on": midi, "off": midi,
        }), &[], false),
        tool("undo", "Take back the last change to the show: cues, presets, pages, lights, the stage.", json!({}), &[], false),
        tool("clear_lights", "Give lights back to the cues. All of them if none are named.", json!({ "fixtures": names, "leds": leds }), &[], false),
        tool("set_global", "Settings for the whole rig. Give one or more.", json!({
            "master": { "type": "number", "minimum": 0, "maximum": 1 },
            "blackout": { "type": "boolean" },
            "freeze": { "type": "boolean", "description": "Hold the output as it is" },
            "blind": { "type": "boolean", "description": "true: the lights go on as they are and only the operator's preview shows what changes, to try things out. false: the lights take over the changes at once" },
            "discard": { "type": "boolean", "description": "With blind false: go back to what the lights show instead" },
            "bpm": { "type": "number", "minimum": 20, "maximum": 400 },
            "lamps_on_at_start": { "type": "boolean", "description": "Lamps that can be switched go on when the lights are connected" },
            "lamps_off_at_end": { "type": "boolean", "description": "They go off when Lichtpult quits" },
            "follow_link": { "type": "boolean", "description": "Take tempo and beat from music programs like Ableton Live over Ableton Link. bpm cannot be set while another program takes part" },
        }), &[], false),
    ])
}

const OFF: &str = "The operator has switched AI control off. You can still look at the show.";

/// Changes an effect as asked. Things it does not have are refused.
fn shape(show: &lichtpult_core::Show, e: &mut Effect, a: &Json) -> Result<(), String> {
    let num = |k: &str| match &a[k] {
        Json::Null => Ok(None),
        v => v.as_f64().map(Some).ok_or_else(|| format!("\"{k}\" must be a number")),
    };
    let lights = match &a["fixtures"] {
        Json::Null => None,
        v => {
            let names: Vec<String> = serde_json::from_value(v.clone()).map_err(|_| "\"fixtures\" must be a list of names")?;
            let ids = crate::find_fixtures(show, &names)?;
            let able: std::collections::BTreeSet<_> = show.fixtures.iter()
                .filter(|f| ids.contains(&f.id) && e.kind().is_none_or(|k| show.can(f, k))).map(|f| f.id).collect();
            if able.is_empty() {
                return Err("none of these lights can do this effect".into());
            }
            Some(able)
        }
    };
    if ["order", "start", "leds"].iter().any(|k| !a[k].is_null()) || lights.as_ref().is_some_and(|l| *l != e.lights()) {
        let old = e.order.unwrap_or_default();
        let order = Order {
            by: if a["order"].is_null() { old.by } else { serde_json::from_value(a["order"].clone()).map_err(|_| "no such \"order\"")? },
            start: if a["start"].is_null() { old.start } else { serde_json::from_value(a["start"].clone()).map_err(|_| "no such \"start\"")? },
            leds: a["leds"].as_bool().unwrap_or(old.leds),
        };
        let lights = lights.unwrap_or_else(|| e.lights());
        e.arrange(show, &lights, order);
    }
    match (num("seconds")?, num("beats")?) {
        (Some(_), Some(_)) => return Err("give seconds or beats, not both".into()),
        (Some(s), _) => e.length = EffectLength::Seconds(s),
        (_, Some(b)) => e.length = EffectLength::Beats(b),
        _ => {}
    }
    if let Some(o) = num("offset")? {
        e.spread().ok_or("this effect has no \"offset\"")?;
        e.set_spread(o.clamp(-10.0, 10.0));
    }
    if let Some(new) = drawn(&a["curve"], a["smooth"].as_bool() == Some(true), Curve::shape)? {
        new.check()?;
        match &mut e.shape {
            EffectShape::Level { curve, .. } => *curve = new,
            _ => return Err("this effect has no \"curve\"; create own_curve or wave instead".into()),
        }
    } else if !a["smooth"].is_null() {
        return Err("give \"curve\" together with \"smooth\"".into());
    }
    if !a["path"].is_null() || !a["path_style"].is_null() {
        let EffectShape::Path { path, .. } = &mut e.shape else { return Err("this effect has no \"path\"; create own_path or circle instead".into()) };
        match &a["path"] {
            Json::Null => {}
            Json::String(k) => *path = Path::shape(k).ok_or_else(|| format!("no path \"{k}\""))?,
            v => path.points = serde_json::from_value(v.clone()).map_err(|_| "\"path\" must be a list of [pan, tilt]")?,
        }
        if !a["path_style"].is_null() {
            path.kind = serde_json::from_value::<PathKind>(a["path_style"].clone()).map_err(|_| "no such \"path_style\"")?;
        }
        path.check()?;
    }
    let (low, high) = (num("low")?, num("high")?);
    if low.is_some() || high.is_some() {
        let (l, h) = e.range().ok_or("this effect has no \"low\" and \"high\"")?;
        let (l, h) = (low.unwrap_or(l), high.unwrap_or(h));
        if !(0.0 <= l && l < h && h <= 1.0) {
            return Err("\"low\" must be below \"high\", both from 0 to 1".into());
        }
        e.set_range(l, h);
    }
    if !a["area"].is_null() {
        let area: [f64; 4] = serde_json::from_value(a["area"].clone()).map_err(|_| "\"area\" must be four numbers")?;
        e.area().ok_or("this effect has no \"area\"")?;
        e.set_area(area);
    }
    if let Some(m) = a["mirror"].as_bool() {
        match &mut e.shape {
            EffectShape::Path { mirror_pan, .. } | EffectShape::Position { mirror_pan, .. } => *mirror_pan = m,
            _ => return Err("only movements can be mirrored".into()),
        }
    }
    if let Some(c) = a["colors"].as_array() {
        let new = c.iter().map(|c| c.as_str().and_then(view::rgb).map(Value::Rgb).ok_or_else(|| format!("{c} is not a colour like #ff8800")))
            .collect::<Result<Vec<_>, _>>()?;
        match &mut e.shape {
            EffectShape::Pattern { values, pattern, .. } if matches!(values.first(), Some(Value::Rgb(_))) => {
                if new.len() < 2 && !matches!(pattern, Pattern::Chase { .. }) {
                    return Err("give a background and at least one more colour".into());
                }
                *values = new;
            }
            _ => return Err("this effect has no \"colors\" to choose".into()),
        }
    }
    Ok(())
}

/// A curve by name or by its points.
fn drawn(v: &Json, smooth: bool, ready: fn(&str) -> Option<Curve>) -> Result<Option<Curve>, String> {
    match v {
        Json::Null => Ok(None),
        Json::String(k) => ready(k).map(Some).ok_or_else(|| format!("there is no curve \"{k}\"")),
        v => {
            let points: Vec<(f64, f64)> = serde_json::from_value(v.clone()).map_err(|_| "a curve must be a name or a list of [x, y]")?;
            let mut c = Curve::straight(&points);
            c.curved.fill(smooth);
            Ok(Some(c))
        }
    }
}

/// As `drawn`, for a fade; a straight one is kept as none.
fn fading(v: &Json, now: &mut Option<Curve>) -> Result<(), String> {
    if let Some(c) = drawn(v, false, Curve::fade)? {
        c.check_fade()?;
        *now = Some(c).filter(|c| Some(c) != Curve::fade("straight").as_ref());
    }
    Ok(())
}

/// Curves for some values or lights, those with `key` in them.
fn own_curves(show: &lichtpult_core::Show, v: &Json, key: &str) -> Result<Option<Vec<FadePart>>, String> {
    let Some(list) = v.as_array() else { return Ok(None) };
    let mut out = vec![];
    for p in list {
        let Some(curve) = drawn(&p[key], false, Curve::fade)? else { continue };
        curve.check_fade()?;
        let list = |k: &str| if p[k].is_null() { json!([]) } else { p[k].clone() };
        let names: Vec<String> = serde_json::from_value(list("fixtures")).map_err(|_| "\"fixtures\" must be a list of names")?;
        out.push(FadePart { features: features(&list("features"))?, lights: crate::find_fixtures(show, &names)?, curve });
    }
    Ok(Some(out))
}

fn features(v: &Json) -> Result<Vec<Feature>, String> {
    serde_json::from_value(v.clone()).map_err(|_| format!("\"features\" must be a list of: {}", FEATURES.iter().map(|f| f.1).collect::<Vec<_>>().join(", ")))
}

fn timing(show: &lichtpult_core::Show, s: &mut Sequence, a: &Json) -> Result<(), String> {
    let num = |v: &Json, k: &str| match &v[k] {
        Json::Null => Ok(None),
        v => v.as_f64().map(Some).ok_or_else(|| format!("\"{k}\" must be a number")),
    };
    if let Some(steps) = a["steps"].as_array() {
        s.steps = steps.iter().map(|st| Ok(Step {
            preset: find_preset(show, st["preset"].as_str().or(st.as_str()).ok_or("every step needs a \"preset\"")?)?,
            hold: num(st, "hold")?, fade: num(st, "fade")?, beats: num(st, "beats")?.unwrap_or(1.0),
            fade_curve: { let mut c = None; fading(&st["fade_curve"], &mut c)?; c },
        })).collect::<Result<_, String>>()?;
    }
    s.hold = num(a, "hold")?.unwrap_or(s.hold);
    s.fade = num(a, "fade")?.unwrap_or(s.fade);
    fading(&a["fade_curve"], &mut s.fade_curve)?;
    if let Some(p) = own_curves(show, &a["own_curves"], "curve")? {
        s.fade_parts = p;
    }
    if let Some(b) = num(a, "beats_per_step")? {
        s.beat_multiplier = Some(b).filter(|b| *b != 0.0);
    }
    if !a["repeat"].is_null() {
        s.repeat = a["repeat"].as_u64().and_then(|n| u32::try_from(n).ok()).ok_or("\"repeat\" must be a whole number")?;
    }
    if let Some(p) = a["play"].as_str() {
        (s.reversed, s.autoreverse, s.random) = match p {
            "forwards" => (false, false, false),
            "backwards" => (true, false, false),
            "back_and_forth" => (false, true, false),
            "random" => (false, false, true),
            _ => return Err(format!("\"play\" cannot be \"{p}\"")),
        };
    }
    s.freeze_at_end = a["stay_on_last"].as_bool().unwrap_or(s.freeze_at_end);
    Ok(())
}

fn edit(live: &Live, name: &str, a: &Json) -> Result<String, String> {
    let show = live.show();
    let text = |k: &str| a[k].as_str().ok_or_else(|| format!("\"{k}\" is missing"));
    let presets = |k: &str| match &a[k] {
        Json::Null => Ok(None),
        Json::Array(v) => v.iter().map(|p| find_preset(&show, p.as_str().unwrap_or(""))).collect::<Result<Vec<_>, _>>().map(Some),
        _ => Err(format!("\"{k}\" must be a list")),
    };
    let secs = |k: &str| match &a[k] {
        Json::Null => Ok(None),
        v => v.as_f64().map(Some).ok_or_else(|| format!("\"{k}\" must be a number")),
    };
    match name {
        "create_cue" => {
            let page = match a["page"].as_str() {
                Some(p) => show.pages.iter().position(|x| x.name.eq_ignore_ascii_case(p.trim())).ok_or_else(|| format!("no page named \"{p}\""))?,
                None => live.page(),
            };
            let place = if a["in_cuelist"].as_bool() == Some(true) { Place::List(None) } else { Place::Button(None) };
            let id = live.new_cue(page, text("name")?, presets("presets")?, place)?;
            // A taken name gets a number.
            Ok(format!("created \"{}\" ({id})", live.show().cues.get(&id).map_or("", |c| &c.name)))
        }
        "edit_cue" => {
            let id = find_cue(&show, text("cue")?)?;
            let mut c = show.cues[&id].clone();
            if let Some(n) = a["name"].as_str() {
                c.name = n.into();
            }
            let gone = presets("remove_presets")?.unwrap_or_default();
            c.presets.retain(|p| !gone.contains(p));
            for p in presets("add_presets")?.unwrap_or_default() {
                if !c.presets.contains(&p) {
                    c.presets.push(p);
                }
            }
            c.fade_in = secs("fade_in")?.unwrap_or(c.fade_in);
            c.fade_out = secs("fade_out")?.unwrap_or(c.fade_out);
            if let Some(t) = a["time_code"].as_str() {
                if !show.pages.iter().any(|p| p.cuelist.contains(&id)) {
                    return Err("\"time_code\" is only for cues in a cuelist".into());
                }
                c.at = if t.trim().is_empty() { None } else {
                    let fps = live.timecode().map_or(25.0, |p| p.fps);
                    Some(lichtpult_core::timecode::read(t, fps).ok_or("write a time code like 1:02:03.5")?)
                };
            }
            fading(&a["fade_in_curve"], &mut c.fade_in_curve)?;
            for (k, to) in [("at_start", &mut c.startup), ("at_end", &mut c.shutdown)] {
                let listed = show.pages.iter().any(|p| p.cuelist.contains(&id));
                match a[k].as_bool() {
                    Some(true) if listed => return Err(format!("\"{k}\" is only for buttons")),
                    on => *to = on.unwrap_or(*to),
                }
            }
            fading(&a["fade_out_curve"], &mut c.fade_out_curve)?;
            for (k, to) in [("in", &mut c.fade_in_parts), ("out", &mut c.fade_out_parts)] {
                if let Some(p) = own_curves(&show, &a["own_curves"], k)? {
                    *to = p;
                }
            }
            let own = a["add_set_lights"].as_bool() == Some(true);
            if c != show.cues[&id] {
                live.edit("Change cue", |s| s.set_cue(c))?;
            } else if !own {
                return Err("nothing to change".into());
            }
            if own {
                live.update_cue(id)?;
            }
            Ok("cue changed".into())
        }
        "save_preset" => live.save_preset(text("name")?).map(|id| format!("saved ({id})")),
        "create_effect" => {
            let names: Vec<String> = serde_json::from_value(a["fixtures"].clone()).map_err(|_| "\"fixtures\" must be a list of names")?;
            let ids: std::collections::BTreeSet<_> = crate::find_fixtures(&show, &names)?.into_iter().collect();
            let mut source = None;
            let (mut new, title) = match (a["effect"].as_str(), a["like"].as_str(), a["template"].as_str()) {
                (Some(key), None, None) => (vec![show.ready_effect(key, &ids)?], READY.iter().find(|r| r.key == key).map_or("", |r| r.name)),
                (None, Some(p), None) => {
                    let p = &show.presets[&find_preset(&show, p)?];
                    let PresetBody::Look { effects, .. } = &p.body else { return Err("this is a sequence; name one of its steps".into()) };
                    if effects.is_empty() {
                        return Err(format!("\"{}\" has no effects", p.name));
                    }
                    let fit: Vec<Effect> = effects.iter().filter_map(|e| show.fit_effect(e, &ids).ok()).collect();
                    if fit.is_empty() {
                        return Err("none of these lights can do this effect".into());
                    }
                    source = Some(p.lit());
                    (fit, p.name.as_str())
                }
                (None, None, Some(t)) => {
                    let t = show.templates.iter().find(|x| x.name.eq_ignore_ascii_case(t.trim())).ok_or_else(|| {
                        let all: Vec<_> = show.templates.iter().map(|t| t.name.as_str()).collect();
                        if all.is_empty() { "there are no templates".to_string() } else { format!("no such template; there are: {}", all.join(", ")) }
                    })?;
                    (vec![show.fit_effect(&t.effect, &ids)?], t.name.as_str())
                }
                _ => return Err("give one of \"effect\", \"like\" and \"template\"".into()),
            };
            // Settings mean one effect.
            if new.len() == 1 {
                shape(&show, &mut new[0], a)?;
            } else if ["seconds", "beats", "order", "start", "leds", "offset", "curve", "path", "low", "high", "area", "mirror", "colors"].iter().any(|k| !a[k].is_null()) {
                return Err("this preset has several effects; copy it first, then change each with edit_effect".into());
            }
            let left = ids.len() - new.iter().flat_map(|e| e.lights()).collect::<std::collections::BTreeSet<_>>().len();
            let id = if let Some(to) = a["add_to"].as_str() {
                let id = find_preset(&show, to)?;
                let mut p = show.presets[&id].clone();
                let before = p.effect_lights();
                match &mut p.body {
                    PresetBody::Look { effects, .. } => effects.extend(new),
                    PresetBody::Sequence(_) => return Err("a sequence takes presets, not effects".into()),
                }
                show.tend(&mut p, &before);
                if let Some(on) = a["light_on"].as_bool() {
                    show.set_lit(&mut p, on);
                }
                live.edit("Add effect", |s| s.set_preset(id, p))?;
                id
            } else {
                let bright = new.iter().any(|e| e.kind() == Some(Kind::Brightness));
                let on = a["light_on"].as_bool().unwrap_or(source.unwrap_or(true) && !bright);
                let mut p = Preset { name: a["name"].as_str().unwrap_or(title).into(), body: PresetBody::Look { look: Look::new(), effects: new } };
                show.tend(&mut p, &Default::default());
                if on {
                    show.set_lit(&mut p, true);
                }
                live.edit("Add effect", |s| s.add_preset(&p.name, p.body.clone(), None))?
            };
            let note = if left > 0 { format!("; left out {left} lights that cannot do it") } else { String::new() };
            Ok(format!("\"{}\" ({id}){note}", live.show().presets.get(&id).map_or("", |p| &p.name)))
        }
        "edit_effect" => {
            let id = find_preset(&show, text("preset")?)?;
            let mut p = show.presets[&id].clone();
            let before = p.effect_lights();
            let PresetBody::Look { effects, .. } = &mut p.body else { return Err("this is a sequence; use edit_sequence".into()) };
            let at = (a["number"].as_u64().unwrap_or(1) as usize).wrapping_sub(1);
            let e = effects.get_mut(at).ok_or("this preset has no such effect")?;
            if a["remove"].as_bool() == Some(true) {
                effects.remove(at);
            } else {
                shape(&show, e, a)?;
            }
            let kept = match a["save_template"].as_str() {
                Some(_) if a["remove"].as_bool() == Some(true) => return Err("\"remove\" and \"save_template\" do not go together".into()),
                name => name.map(|n| (n.to_string(), effects[at].clone())),
            };
            show.tend(&mut p, &before);
            p.name = a["name"].as_str().unwrap_or(&p.name).into();
            if p == show.presets[&id] && kept.is_none() {
                return Err("nothing to change".into());
            }
            live.edit("Change preset", |s| {
                s.set_preset(id, p)?;
                kept.map_or(Ok(()), |(name, e)| s.save_template(&name, &e).map(drop))
            })?;
            Ok("effect changed".into())
        }
        "send_midi" => {
            use lichtpult_core::midi::{Action, How, Message, Sending};
            let action = match (a["cue"].as_str(), a["preset"].as_str(), a["page"].as_str(), a["when"].as_str()) {
                (Some(c), None, None, None) => Action::Cue { cue: find_cue(&show, c)?, how: How::Toggle },
                (None, Some(p), None, None) => Action::Preset { preset: find_preset(&show, p)?, how: How::Toggle },
                (None, None, Some(p), None) => Action::Page { page: show.pages.iter().find(|x| x.name.eq_ignore_ascii_case(p.trim())).ok_or("no such page")?.name.clone() },
                (None, None, None, Some("blackout")) => Action::Blackout,
                (None, None, None, Some("freeze")) => Action::Freeze,
                (None, None, None, Some("cuelist")) => Action::CuelistStartStop,
                _ => return Err("give one of \"cue\", \"preset\", \"page\" and \"when\"".into()),
            };
            let message = |k: &str| match &a[k] {
                Json::Null => Ok(None),
                m => serde_json::from_value::<Message>(m.clone()).map(Some).map_err(|e| format!("\"{k}\" is no MIDI message: {e}")),
            };
            let (on, off) = (message("on")?, message("off")?);
            let mut all: Vec<Sending> = show.midi_out.iter().filter(|o| match (&o.action, &action) {
                (Action::Cue { cue: x, .. }, Action::Cue { cue: y, .. }) => x != y,
                (Action::Preset { preset: x, .. }, Action::Preset { preset: y, .. }) => x != y,
                (x, y) => x != y,
            }).cloned().collect();
            let any = on.is_some() || off.is_some();
            if any {
                all.push(Sending { action, to: a["to"].as_str().map(str::to_string), on, off });
            }
            live.edit("Send MIDI", |s| s.set_midi_out(all))?;
            Ok(if any { "it will be sent from the next change on" } else { "nothing is sent for it any more" }.into())
        }
        "create_sequence" => {
            let mut s = Sequence::new([]);
            timing(&show, &mut s, a)?;
            let near = s.steps.first().ok_or("a sequence needs steps")?.preset;
            let id = live.edit("New sequence", |x| x.add_preset(text("name")?, PresetBody::Sequence(s), Some(near)))?;
            Ok(format!("created \"{}\" ({id})", live.show().presets.get(&id).map_or("", |p| &p.name)))
        }
        "edit_sequence" => {
            let id = find_preset(&show, text("preset")?)?;
            let mut p = show.presets[&id].clone();
            let PresetBody::Sequence(s) = &mut p.body else { return Err("this is not a sequence".into()) };
            timing(&show, s, a)?;
            p.name = a["name"].as_str().unwrap_or(&p.name).into();
            if p == show.presets[&id] {
                return Err("nothing to change".into());
            }
            live.edit("Change preset", |s| s.set_preset(id, p))?;
            Ok("sequence changed".into())
        }
        "delete_preset" => {
            let id = find_preset(&show, text("preset")?)?;
            live.edit("Delete preset", |s| s.remove_preset(id))?;
            Ok(format!("deleted \"{}\"", show.presets[&id].name))
        }
        "delete_cue" => {
            let id = find_cue(&show, text("cue")?)?;
            live.edit("Delete cue", |s| s.remove_cues(&[id]))?;
            Ok(format!("deleted \"{}\"", show.cues[&id].name))
        }
        "add_lights" => {
            let whole = |k: &str, default: u16| match &a[k] {
                Json::Null => Ok(default),
                v => v.as_u64().and_then(|n| u16::try_from(n).ok()).filter(|n| *n > 0).ok_or_else(|| format!("\"{k}\" must be a whole number from 1")),
            };
            let profile = find_type(live, &show, text("type")?)?;
            let mode = a["mode"].as_u64().unwrap_or(0) as usize;
            let (count, pixels) = (whole("count", 1)?, whole("leds", 1)?);
            let each = profile.modes.get(mode).ok_or("this light type has no such mode")?.footprint as u32;
            let each = if profile.per_pixel { each * pixels as u32 } else { each };
            let (universe, address) = match (a["universe"].is_null(), a["address"].is_null()) {
                (true, true) => show.free_address(each * count as u32),
                (false, false) => (whole("universe", 1)?, whole("address", 1)? - 1),
                _ => return Err("give both universe and address, or neither".into()),
            };
            let new = NewLights { profile: (*profile).clone(), mode, name: a["name"].as_str().unwrap_or("").into(), count, pixels, universe, address };
            let ids = live.edit("Add lights", |s| s.add_lights(new))?;
            let names: Vec<String> = live.show().fixtures.iter().filter(|f| ids.contains(&f.id))
                .map(|f| format!("{} at {}/{}", f.name, f.universe, f.address + 1)).collect();
            Ok(format!("added {}", names.join(", ")))
        }
        "describe_light_type" => {
            let own = described(a)?;
            let p = own.build()?;
            let known = view::light_types(&show, &live.library().types()).into_iter().find(|k| k.manufacturer == "Own" && k.name.eq_ignore_ascii_case(&p.name));
            let channels = p.mode_label(0);
            let Some(old) = known else {
                live.may_edit()?;
                live.library().add(vec![p])?;
                return Ok(format!("added \"{}\", {channels}. Use add_lights with this type", own.name.trim()));
            };
            live.may_edit()?;
            let p = Profile { id: old.id, ..p };
            let mut note = None;
            if show.profiles.contains_key(&p.id) {
                note = live.edit("Change light type", |s| s.correct_type(p.clone()))?.note();
            }
            live.library().replace(p)?;
            Ok(format!("corrected \"{}\", {channels}. {}", own.name.trim(), note.unwrap_or_default()).trim_end().into())
        }
        "edit_light" => {
            let id = crate::find_fixtures(&show, &[text("light")?.into()])?[0];
            let mut f = show.fixtures.iter().find(|f| f.id == id).cloned().ok_or("this light is gone")?;
            if let Some(n) = a["name"].as_str() {
                f.name = n.into();
            }
            let whole = |k: &str, low: u64| match &a[k] {
                Json::Null => Ok(None),
                v => v.as_u64().filter(|n| (low..=u16::MAX as u64).contains(n)).map(|n| Some(n as u16)).ok_or_else(|| format!("\"{k}\" must be a whole number from {low}")),
            };
            f.mode = whole("mode", 0)?.map_or(f.mode, |m| m as usize);
            f.universe = whole("universe", 1)?.unwrap_or(f.universe);
            f.address = whole("address", 1)?.map_or(f.address, |n| n - 1);
            f.disabled = a["in_use"].as_bool().map_or(f.disabled, |on| !on);
            let place = match &a["plan"] {
                Json::Null => None,
                v => Some(v[0].as_f64().zip(v[1].as_f64()).ok_or("\"plan\" must be two numbers")?),
            };
            let (height, home) = (secs("height_m")?, secs("home_deg")?);
            if height.is_some_and(|h| !(0.0..=100.0).contains(&h)) {
                return Err("\"height_m\" must be from 0 to 100".into());
            }
            live.edit("Change light", |s| {
                s.set_light(f)?;
                if let Some((x, y)) = place {
                    s.place_lights(&[(id, x, y)])?;
                }
                let p = s.fixtures.iter_mut().find(|f| f.id == id).and_then(|f| f.placement.as_mut());
                match p {
                    Some(p) => {
                        p.height_m = height.or(p.height_m);
                        if let Some(d) = home {
                            p.turn(d - p.home_deg);
                        }
                    }
                    None if height.is_some() || home.is_some() => return Err("give it a place with \"plan\" first".into()),
                    None => {}
                }
                Ok(())
            })?;
            Ok("changed".into())
        }
        "change_light_type" => {
            let names: Vec<String> = a["fixtures"].as_array().into_iter().flatten().filter_map(|n| n.as_str().map(String::from)).collect();
            if names.is_empty() {
                return Err("\"fixtures\" must name at least one light".into());
            }
            let ids = crate::find_fixtures(&show, &names)?;
            let profile = find_type(live, &show, text("type")?)?;
            let whole = |k: &str| match &a[k] {
                Json::Null => Ok(None),
                v => v.as_u64().and_then(|n| u16::try_from(n).ok()).map(Some).ok_or_else(|| format!("\"{k}\" must be a whole number")),
            };
            let mode = whole("mode")?.map_or_else(|| (0..profile.modes.len()).find(|m| profile.lights_up(*m)).unwrap_or(0), |m| m as usize);
            let leds = whole("leds")?.or_else(|| show.fixtures.iter().find(|f| f.id == ids[0]).map(|f| f.pixels)).unwrap_or(1);
            let done = live.edit("Change light type", |s| s.change_type(&ids, (*profile).clone(), mode, leds))?;
            let now = live.show();
            let moved: Vec<String> = now.fixtures.iter().filter(|f| done.moved.contains(&f.id))
                .map(|f| format!("{} at {}/{}", f.name, f.universe, f.address + 1)).collect();
            let mut out = format!("{} now {} {}, {}", names.join(", "), if ids.len() == 1 { "is" } else { "are" }, view::type_name(&profile), profile.mode_label(mode));
            if !moved.is_empty() {
                out += &format!(". New addresses, to be set on the lights too: {}", moved.join(", "));
            }
            if !done.lost.is_empty() {
                out += &format!(". Used in presets, but the new type cannot do it: {}", done.lost.join(", "));
            }
            Ok(out)
        }
        "remove_lights" => {
            let names: Vec<String> = a["fixtures"].as_array().into_iter().flatten().filter_map(|n| n.as_str().map(String::from)).collect();
            if names.is_empty() {
                return Err("\"fixtures\" must name at least one light".into());
            }
            let ids = crate::find_fixtures(&show, &names)?;
            live.edit("Remove lights", |s| {
                s.remove_lights(&ids);
                Ok(())
            })?;
            Ok(format!("removed {}", names.join(", ")))
        }
        "add_to_stage" | "edit_stage" => {
            let kind = match &a["kind"] {
                Json::Null => None,
                k => Some(THINGS.iter().map(|t| t.0).find(|t| json!(t) == *k && *t != Thing::Picture).ok_or("no such \"kind\"")?),
            };
            let pair = |k: &str| match &a[k] {
                Json::Null => Ok(None),
                v => v[0].as_f64().zip(v[1].as_f64()).map(Some).ok_or(format!("\"{k}\" must be two numbers")),
            };
            let (plan, size, turn, height) = (pair("plan")?, pair("size")?, secs("rotation_deg")?, secs("height_m")?);
            let new = name == "add_to_stage";
            let old = if new { None } else { Some(find_thing(&show, text("thing")?)?) };
            let id = live.edit(if new { "Add to the stage" } else { "Change the stage" }, |s| {
                let id = match old {
                    Some(id) => id,
                    None => s.add_object(kind.ok_or("\"kind\" is missing")?, a["name"].as_str().unwrap_or(""), plan)?,
                };
                let mut o = s.stage.iter().find(|o| o.id == id).cloned().ok_or("this is not on the stage any more")?;
                if !new {
                    if let Some(n) = a["name"].as_str() {
                        o.name = n.into();
                    }
                    if o.picture.is_none() {
                        o.kind = kind.unwrap_or(o.kind);
                    }
                    (o.x, o.y) = plan.unwrap_or((o.x, o.y));
                }
                o.size = size.unwrap_or(o.size);
                o.rotation_deg = turn.map_or(o.rotation_deg, |t| t.rem_euclid(360.0));
                o.height_m = height.or(o.height_m);
                s.set_object(o)?;
                Ok(id)
            })?;
            let show = live.show();
            let o = show.stage.iter().find(|o| o.id == id).ok_or("this is not on the stage any more")?;
            Ok(format!("\"{}\" is at {:.0}, {:.0}, size {:.0} x {:.0}", o.name, o.x, o.y, o.size.0, o.size.1))
        }
        "remove_from_stage" => {
            let id = find_thing(&show, text("thing")?)?;
            live.edit("Remove from the stage", |s| s.remove_object(id))?;
            Ok("removed".into())
        }
        _ => live.undo(false).map(|what| format!("undone: {what}")),
    }
}

fn find_thing(show: &Show, words: &str) -> Result<uuid::Uuid, String> {
    let words = words.trim();
    let hits: Vec<_> = show.stage.iter().filter(|o| o.id.to_string() == words || o.name.eq_ignore_ascii_case(words)).collect();
    match hits[..] {
        [o] => Ok(o.id),
        [] => Err(format!("nothing called \"{words}\" on the stage; see list_stage")),
        _ => Err(format!("several things are called \"{words}\"; use the id from list_stage")),
    }
}

fn call(live: &Live, allow: bool, name: &str, a: &Json) -> Result<Json, String> {
    let text = |k: &str| a[k].as_str().map(str::to_string).ok_or_else(|| format!("\"{k}\" is missing"));
    if matches!(name, "send_midi" | "create_cue" | "edit_cue" | "delete_cue" | "save_preset" | "create_effect" | "edit_effect" | "create_sequence" | "edit_sequence" | "delete_preset" | "undo" | "add_lights" | "describe_light_type" | "edit_light" | "change_light_type" | "remove_lights" | "add_to_stage" | "edit_stage" | "remove_from_stage") {
        return if allow { edit(live, name, a).map(Json::String) } else { Err(OFF.into()) };
    }
    let mut commands = vec![];
    match name {
        "list_fixtures" => return Ok(live.fixtures_json()),
        "list_cues" => return Ok(live.cues_json()),
        "list_stage" => return Ok(view::stage(&live.show())),
        "list_light_types" => {
            let show = live.show();
            let (universe, address) = show.free_address(1);
            let words = a["find"].as_str().unwrap_or("").to_lowercase();
            let mut found = view::light_types(&show, &live.library().types());
            found.retain(|p| {
                let name = view::type_name(p).to_lowercase();
                words.split_whitespace().all(|w| name.contains(w))
            });
            let more = found.len().saturating_sub(60);
            let types: Vec<Json> = found.iter().take(60).map(|p| json!({
                "type": view::type_name(p),
                "modes": (0..p.modes.len()).map(|i| p.mode_label(i)).collect::<Vec<_>>(),
            })).collect();
            return Ok(json!({ "types": types, "not_listed": more, "next_free": { "universe": universe, "address": address + 1 } }));
        }
        "list_presets" => return Ok(crate::view::presets(&live.show())),
        "get_state" => return Ok(live.state_json()),
        "preview_cue" => return live.preview(&text("cue")?, a["seconds"].as_f64().unwrap_or(0.0)),
        "switch_cue" => {
            let (cue, fade) = (text("cue")?, a["fade"].as_f64());
            commands.push(match a["on"].as_bool() {
                Some(true) => Command::Activate { cue, fade },
                Some(false) => Command::Deactivate { cue, fade },
                None => return Err("\"on\" is missing".into()),
            });
        }
        "switch_preset" => {
            let preset = find_preset(&live.show(), &text("preset")?)?;
            commands.push(if a["on"].as_bool().ok_or("\"on\" is missing")? { Command::PresetOn { preset } } else { Command::PresetOff { preset } });
        }
        "modify" => {
            let key = text("modifier")?;
            let modifier = Modifier::named(&key).ok_or_else(|| format!("no modifier \"{key}\""))?;
            let show = live.show();
            let of = match (a["cue"].as_str(), a["frame"].as_str(), a["cuelist"].as_str()) {
                (Some(c), None, None) => &show.cues[&find_cue(&show, c)?].modifiers,
                (None, Some(f), None) => {
                    let hits: Vec<_> = show.pages.iter().flat_map(|p| &p.frames).filter(|x| x.name.eq_ignore_ascii_case(f.trim())).collect();
                    match hits[..] {
                        [f] => &f.modifiers,
                        [] => return Err(format!("no frame named \"{f}\"")),
                        _ => return Err(format!("{} frames are named \"{f}\"; rename them first", hits.len())),
                    }
                }
                (None, None, Some(p)) => {
                    let p = show.pages.iter().find(|x| x.name.eq_ignore_ascii_case(p.trim()) && !x.cuelist.is_empty());
                    &p.ok_or("no page with a cuelist has that name")?.modifiers
                }
                _ => return Err("give one of cue, frame, cuelist".into()),
            };
            let value = a["value"].as_f64().map(|v| modifier.limit(v));
            if let Some(on) = a["slider"].as_bool() {
                if !allow {
                    return Err(OFF.into());
                }
                let mut new = of.clone();
                if on {
                    new.values.insert(modifier, value.unwrap_or(modifier.neutral()));
                } else {
                    new.values.remove(&modifier);
                }
                live.edit(if on { "Add slider" } else { "Remove slider" }, |s| s.set_modifiers(new))?;
            }
            commands.push(Command::Modify { of: of.id, modifier, value: value.filter(|_| a["slider"] != json!(true)) });
        }
        "show_page" => commands.push(Command::Page { page: text("page")?, fade: None }),
        "set_defaults" => {
            if !allow {
                return Err(OFF.into());
            }
            let show = live.show();
            let names: Vec<String> = serde_json::from_value(a["fixtures"].clone()).map_err(|_| "\"fixtures\" must be a list of names")?;
            let ids = crate::find_fixtures(&show, &names)?;
            if a["values"].is_null() == a["reset"].is_null() {
                return Err("give either values or reset".into());
            }
            let n = if a["reset"].is_null() {
                let values = serde_json::from_value(a["values"].clone()).map_err(|_| "\"values\" must be an object")?;
                let leds: Vec<usize> = if a["leds"].is_null() { vec![] } else { serde_json::from_value(a["leds"].clone()).map_err(|_| "\"leds\" must be a list of numbers")? };
                let mut look = lichtpult_core::Look::new();
                for f in show.fixtures.iter().filter(|f| ids.contains(&f.id)) {
                    let props = view::parse_values(&show, f, &values)?;
                    crate::set_part(&show, f, look.entry(f.id).or_default(), crate::beams_of(&show, f, &leds)?, props);
                }
                live.edit("Set default values", |s| s.set_defaults(&look, &[]))?
            } else {
                let about = features(&a["reset"])?;
                live.edit("Reset default values", |s| s.reset_defaults(&ids, &about))?
            };
            return Ok(Json::String(format!("changed for {n} light(s)")));
        }
        "group_lights" => {
            if !allow {
                return Err(OFF.into());
            }
            let names: Vec<String> = serde_json::from_value(a["fixtures"].clone()).map_err(|_| "\"fixtures\" must be a list of names")?;
            let ids = crate::find_fixtures(&live.show(), &names)?;
            if a["group"] == json!(false) {
                live.edit("Ungroup lights", |s| {
                    s.ungroup(&ids);
                    Ok(())
                })?;
                return Ok(Json::String("ungrouped".into()));
            }
            let name = live.edit("Group lights", |s| s.group_lights(&ids, a["name"].as_str().unwrap_or("")).map(|i| s.groups[i].name.clone()))?;
            return Ok(Json::String(format!("group \"{name}\" of {} lights", ids.len())));
        }
        "set_lights" | "clear_lights" | "spread_lights" | "command_lights" => {
            let mut c = if a.is_object() { a.clone() } else { json!({}) };
            c["do"] = json!(match name { "set_lights" => "set_fixtures", "spread_lights" => "spread", "command_lights" => "tell", _ => "clear_fixtures" });
            commands.push(serde_json::from_value(c).map_err(|e| e.to_string())?);
        }
        "set_global" => {
            let num = |k: &str| a[k].as_f64();
            commands.extend(num("master").map(|level| Command::Master { level }));
            commands.extend(num("bpm").map(|bpm| Command::Tempo { bpm }));
            commands.extend(a["blackout"].as_bool().map(|on| Command::Blackout { on }));
            commands.extend(a["freeze"].as_bool().map(|on| Command::Freeze { on }));
            commands.extend(a["blind"].as_bool().map(|on| Command::Blind { on, keep: a["discard"].as_bool() != Some(true) }));
            let (on, off) = (a["lamps_on_at_start"].as_bool(), a["lamps_off_at_end"].as_bool());
            if on.is_some() || off.is_some() {
                if !allow {
                    return Err(OFF.into());
                }
                let old = live.show().lamps;
                live.set_lamps(Lamps { on_at_start: on.unwrap_or(old.on_at_start), off_at_end: off.unwrap_or(old.off_at_end) })?;
                if commands.is_empty() && a["follow_link"].is_null() {
                    return Ok(Json::String("lamps set".into()));
                }
            }
            if let Some(on) = a["follow_link"].as_bool() {
                if !allow {
                    return Err(OFF.into());
                }
                live.set_link(on)?;
                if commands.is_empty() {
                    return Ok(Json::String(if on { "following Ableton Link" } else { "no longer following Ableton Link" }.into()));
                }
            }
            if commands.is_empty() {
                return Err("nothing to set".into());
            }
        }
        _ => return Err(format!("no tool named \"{name}\"")),
    }
    if !allow {
        return Err(OFF.into());
    }
    let done: Result<Vec<String>, String> = commands.into_iter().map(|c| live.apply(c)).collect();
    Ok(Json::String(done?.join(", ")))
}

/// A light type as describe_light_type is told it.
fn described(a: &Json) -> Result<Own, String> {
    let whole = |v: &Json, k: &str, top: u64| match &v[k] {
        Json::Null => Ok(None),
        n => n.as_u64().filter(|n| *n <= top).map(|n| Some(n as u16)).ok_or_else(|| format!("\"{k}\" must be a whole number up to {top}")),
    };
    let byte = |v: &Json, k: &str| whole(v, k, 255)?.map(|n| n as u8).ok_or_else(|| format!("\"{k}\" is missing"));
    let mut parts = vec![];
    for c in a["channels"].as_array().ok_or("\"channels\" must be a list")? {
        let mut p = Part::new(c["kind"].as_str().ok_or("every channel needs a \"kind\"")?);
        p.value = whole(c, "value", 255)?.unwrap_or(0) as u8;
        p.name = c["name"].as_str().unwrap_or("").into();
        p.only = whole(c, "head", 512)?.map(|n| n.checked_sub(1).ok_or("heads count from 1")).transpose()?.into_iter().collect();
        p.each = c["every_head"].as_bool().unwrap_or(false);
        if let Some(does) = c["does"].as_array() {
            if own::meanings(&p.kind).is_empty() {
                return Err(format!("\"does\" is not for {}", p.kind));
            }
            p.slots = does.iter().map(|s| {
                let what = s["what"].as_str().ok_or("\"what\" is missing")?;
                let span = match p.kind.as_str() {
                    "own" if s["slider"] == true && !what.is_empty() => Some((0.0, 1.0)),
                    "command" => Some(s["seconds"].as_f64().map_or((extra::HOLD, extra::HOLD), |n| (n, n))),
                    _ => None,
                };
                Ok(Slot { span, falls: s["falls"].as_bool().unwrap_or(false), ..Slot::new(byte(s, "from")?, byte(s, "to")?, what) })
            }).collect::<Result<_, String>>()?;
        }
        parts.push(p);
    }
    let def = Own::default();
    Ok(Own {
        name: a["name"].as_str().unwrap_or("").into(),
        parts,
        per_pixel: a["strip"].as_bool().unwrap_or(false),
        heads: whole(a, "heads", 512)?.unwrap_or(1).max(1),
        columns: whole(a, "side_by_side", 512)?.unwrap_or(0),
        snake: a["rows_alternate"].as_bool().unwrap_or(false),
        pan: a["pan_deg"].as_f64().unwrap_or(def.pan),
        tilt: a["tilt_deg"].as_f64().unwrap_or(def.tilt),
        ..def
    })
}

fn find_type(live: &Live, show: &Show, name: &str) -> Result<Arc<lichtpult_core::Profile>, String> {
    let name = name.trim();
    view::light_types(show, &live.library().types()).into_iter()
        .find(|p| view::type_name(p).eq_ignore_ascii_case(name) || p.name.eq_ignore_ascii_case(name))
        .ok_or_else(|| format!("no light type \"{name}\"; see list_light_types"))
}

#[cfg(test)]
#[test]
fn every_tool_has_a_weight() {
    for t in tools().as_array().unwrap() {
        let name = t["name"].as_str().unwrap();
        let (reads, destroys) = (t["annotations"]["readOnlyHint"] == true, t["annotations"]["destructiveHint"] == true);
        assert_eq!(weight(name, &json!({})) == Weight::Looks, reads, "{name}");
        assert!(!destroys || weight(name, &json!({})) == Weight::Careful, "{name}");
    }
    assert_eq!(weight("set_global", &json!({ "master": 0.5 })), Weight::Changes);
    assert_eq!(weight("set_global", &json!({ "master": 0.5, "blackout": true })), Weight::Careful);
}
