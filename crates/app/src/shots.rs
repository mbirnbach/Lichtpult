//! Pictures and recordings for the website and the README, made by the real app with three demo rigs,
//! and the pictures of the manual in every language (`docs/manual/pictures.sh`).
//! `site/record.sh` runs the first, and `docs/pictures/make.sh` for those in the README. Nothing here is checked; the tests are in `tests.rs`.

use crate::{app::App, lang::{self, t, Lang}};
use eframe::egui::{self, Pos2, Role, Vec2};
use egui_kittest::{kittest::Queryable, Harness};
use lichtpult_core::*;
use lichtpult_live::{mcp, Live};
use serde_json::{json, Value as Json};
use std::{sync::Arc, time::{Duration, Instant}};
use uuid::Uuid;

type Window = Harness<'static, Option<App>>;

fn call(live: &Live, tool: &str, args: Json) -> String {
    let m = json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": { "name": tool, "arguments": args } });
    let r = mcp::rpc(live, true, &m).unwrap();
    let text = r["result"]["content"][0]["text"].as_str().unwrap_or_default().to_string();
    assert!(r["error"].is_null() && r["result"]["isError"] != json!(true), "{tool} {args}: {r}");
    text
}

/// How many lights, and how large the stage is in plan units (25 are a metre).
struct Rig { name: &'static str, back: usize, front: usize, floor: usize, pars: usize, strips: usize, width: f64, depth: f64, height: f64 }

const RIGS: [Rig; 3] = [
    Rig { name: "room", back: 2, front: 0, floor: 0, pars: 4, strips: 1, width: 130.0, depth: 80.0, height: 2.6 },
    Rig { name: "club", back: 8, front: 4, floor: 0, pars: 8, strips: 4, width: 380.0, depth: 120.0, height: 4.5 },
    Rig { name: "hall", back: 16, front: 12, floor: 10, pars: 24, strips: 10, width: 560.0, depth: 260.0, height: 9.0 },
];

fn build(live: &Live, r: &Rig) {
    let (w, d) = (r.width, r.depth);
    let lights = |kind: &str, mode: usize, name: &str, n: usize, y: f64, span: f64, home: f64, high: f64, leds: usize| {
        if n == 0 { return }
        let mut a = json!({ "type": kind, "mode": mode, "count": n, "name": format!("{name}1") });
        if leds > 0 { a["leds"] = json!(leds) }
        call(live, "add_lights", a);
        for i in 0..n {
            let x = if n == 1 { 0.0 } else { (i as f64 / (n - 1) as f64 - 0.5) * span };
            call(live, "edit_light", json!({ "light": format!("{name}{}", i + 1), "plan": [x, y], "height_m": high, "home_deg": home }));
        }
    };
    lights("Generic Moving head", 1, "MH", r.back, d * 0.42, w * 0.9, 270.0, r.height, 0);
    lights("Generic Moving head", 1, "FH", r.front, -d * 0.55, w * 0.8, 90.0, r.height, 0);
    lights("Generic Moving head", 1, "BH", r.floor, d * 0.2, w * 0.95, 270.0, 0.3, 0);
    lights("Generic LED PAR", 5, "PAR", r.pars, d * 0.42 + 26.0, w * 0.96, 270.0, r.height, 0);
    lights("Generic LED strip", 0, "Strip", r.strips, d * 0.42 + 50.0, w * 0.86, 0.0, 1.2, 16);
    let thing = |kind: &str, name: &str, at: [f64; 2], size: [f64; 2]| {
        call(live, "add_to_stage", json!({ "kind": kind, "name": name, "plan": at, "size": size }));
    };
    thing("stage", "Stage", [0.0, 0.0], [w, d]);
    thing("riser", "Drum riser", [0.0, d * 0.16], [70.0, 45.0]);
    thing("drums", "Drums", [0.0, d * 0.16], [44.0, 34.0]);
    thing("person", "Singer", [0.0, -d * 0.28], [16.0, 12.0]);
    thing("person", "Guitar", [-w * 0.27, -d * 0.12], [16.0, 12.0]);
    thing("person", "Bass", [w * 0.27, -d * 0.12], [16.0, 12.0]);
    thing("truss", "Back truss", [0.0, d * 0.47], [w * 1.04, 7.0]);
    if r.front > 0 { thing("truss", "Front truss", [0.0, -d * 0.55], [w, 7.0]) }
    thing("audience", "Audience", [0.0, -d * 0.55 - 34.0], [w, 26.0]);

    let named = |p: &str, n: usize| (1..=n).map(|i| format!("{p}{i}")).collect::<Vec<_>>();
    let (back, front, floor) = (named("MH", r.back), named("FH", r.front), named("BH", r.floor));
    let (pars, strips) = (named("PAR", r.pars), named("Strip", r.strips));
    let heads: Vec<String> = [&back[..], &front, &floor].concat();
    for (n, l) in [("Back heads", &back), ("Front heads", &front), ("Floor heads", &floor), ("PARs", &pars), ("Strips", &strips)] {
        if l.len() > 1 { call(live, "group_lights", json!({ "fixtures": l, "name": n })); }
    }

    // A look: what each kind of light does while it stands still.
    let set = |on: &[String], v: Json| if !on.is_empty() { call(live, "set_lights", json!({ "fixtures": on, "values": v })); };
    let spread = |on: &[String], what: &str, v: Json, mirror: bool| if on.len() > 1 {
        call(live, "spread_lights", json!({ "fixtures": on, "what": what, "values": v, "along": { "mirror": mirror } }));
    };
    let keep = |name: &str| {
        call(live, "save_preset", json!({ "name": name }));
        call(live, "switch_preset", json!({ "preset": name, "on": false }));
        call(live, "clear_lights", json!({}));
    };
    let effect = |name: &str, kind: &str, on: &[String], more: Json| {
        let mut a = json!({ "effect": kind, "fixtures": on, "name": name });
        a.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        if !on.is_empty() { call(live, "create_effect", a); }
    };

    // Heads on the floor point up; at rest they would lie flat.
    let up = |tilt: i32| {
        set(&floor, json!({ "tilt": tilt }));
        spread(&floor, "pan", json!([-70, 70]), false);
    };

    set(&back, json!({ "dimmer": 1.0, "tilt": 38 }));
    spread(&back, "pan", json!([-48, 48]), false);
    spread(&back, "color", json!(["#7a3cff", "#e0b8ff", "#7a3cff"]), false);
    set(&front, json!({ "dimmer": 0.25, "color": "#ffd9b0", "tilt": 34 }));
    set(&floor, json!({ "dimmer": 0.7, "color": "#5a2cff", "tilt": 22 }));
    spread(&floor, "pan", json!([-60, 60]), false);
    set(&pars, json!({ "dimmer": 0.55, "color": "#4a16c8" }));
    set(&strips, json!({ "dimmer": 1.0, "color": "#3a10a0" }));
    keep("Violet fan");
    set(&back, json!({ "dimmer": 0.85, "color": "#1446ff", "tilt": 24 }));
    spread(&back, "pan", json!([60, -60]), false);
    set(&front, json!({ "dimmer": 0.4, "color": "#bcd4ff", "tilt": 30 }));
    set(&floor, json!({ "dimmer": 0.5, "color": "#00a0ff", "tilt": 12 }));
    set(&pars, json!({ "dimmer": 0.6, "color": "#0418b0" }));
    set(&strips, json!({ "dimmer": 1.0, "color": "#0430d0" }));
    keep("Blue cross");
    set(&heads, json!({ "dimmer": 1.0, "color": "#ff3a10" }));
    spread(&back, "color", json!(["#ff2a00", "#ff9a20", "#ff2a00"]), false);
    set(&front, json!({ "color": "#ffb060", "dimmer": 0.5, "tilt": 32 }));
    set(&pars, json!({ "dimmer": 0.8, "color": "#c81800" }));
    up(18);
    keep("Red and gold");
    set(&heads, json!({ "dimmer": 1.0, "color": "#20ffd0" }));
    spread(&back, "color", json!(["#00ffd0", "#ffffff", "#ff20a0"]), false);
    set(&pars, json!({ "dimmer": 0.5, "color": "#0060a0" }));
    up(30);
    keep("Teal and pink");
    set(&pars, json!({ "dimmer": 0.22, "color": "#ff7a28" }));
    set(&strips, json!({ "dimmer": 1.0, "color": "#301000" }));
    let mid = r.back / 2;
    set(&back[mid - 1..=mid], json!({ "dimmer": 1.0, "color": "#ffd2a0", "tilt": 30 }));
    spread(&back[mid - 1..=mid], "pan", json!([22, -22]), false);
    if r.front > 1 {
        let m = r.front / 2;
        set(&front[m - 1..=m], json!({ "dimmer": 0.7, "color": "#ffe2c0", "tilt": 24 }));
    }
    keep("Candle");
    set(&heads, json!({ "dimmer": 1.0, "color": "#ffe9d0" }));
    spread(&back, "color", json!(["#ffb050", "#fff2dc", "#ffb050"]), false);
    set(&pars, json!({ "dimmer": 0.9, "color": "#ff9a30" }));
    up(14);
    keep("Warm white");

    let secs = |s: f64| json!({ "seconds": s });
    effect("Slow wave", "wave", &heads, json!({ "seconds": 8, "low": 0.35 }));
    effect("Strip glow", "wave", &pars, json!({ "seconds": 4, "low": 0.3 }));
    effect("Circles", "circle", &back, json!({ "seconds": 8, "offset": 1, "area": [0, 28, 70, 36] }));
    effect("Wide sweep", "sweep", &heads, json!({ "seconds": 4, "offset": 0.5, "area": [0, 30, 110, 10], "mirror": true }));
    effect("Nod", "nod", &heads, json!({ "seconds": 8, "offset": 2, "area": [0, 18, 10, 60] }));
    effect("Running light", "running", &pars, secs(2.0));
    effect("Rainbow", "rainbow", &strips, json!({ "seconds": 4, "leds": true }));
    effect("Drops", "drops", &strips, json!({ "seconds": 2, "colors": ["#200400", "#ff3000", "#ffb030"] }));
    effect("Fire", "fire", &strips, json!({ "seconds": 4 }));
    effect("Colour chase", "color_chase", &pars, json!({ "seconds": 4, "colors": ["#ffb030", "#ff2080", "#ffffff"] }));

    for (name, of) in CUES {
        call(live, "create_cue", json!({ "name": name, "presets": of, "page": "Show" }));
        call(live, "edit_cue", json!({ "cue": name, "fade_in": 1.5, "fade_out": 1.5 }));
    }
}

/// One per section of the website, in this order.
const CUES: [(&str, &[&str]); 6] = [
    ("Doors", &["Violet fan", "Slow wave"]),
    ("Verse", &["Blue cross", "Strip glow"]),
    ("Chorus", &["Red and gold", "Circles", "Drops"]),
    ("Break", &["Teal and pink", "Wide sweep", "Rainbow"]),
    ("Ballad", &["Candle"]),
    ("Encore", &["Warm white", "Nod", "Colour chase", "Rainbow"]),
];

const FPS: usize = 8;
const SECONDS: usize = 8;

/// The patch as JSON, and what the DMX channels do during each cue, frame by frame.
fn record(show: Arc<Show>, r: &Rig, dir: &str) {
    let mut universes: Vec<u16> = show.universes.iter().map(|u| u.number).collect();
    universes.sort();
    let lights: Vec<Json> = show.fixtures.iter().map(|f| {
        let p = f.placement.as_ref().unwrap();
        let kind = if f.pixels > 1 { "strip" } else if f.name.starts_with("PAR") { "par" } else { "head" };
        let at = universes.iter().position(|u| *u == f.universe).unwrap() * 512 + f.address as usize;
        json!([kind, at, (p.x * 10.0).round() / 250.0, (p.y * 10.0).round() / 250.0, p.height_m, p.home_deg])
    }).collect();
    let mut bytes: Vec<u8> = vec![];
    for (name, _) in CUES {
        let mut e = Engine::new(show.clone());
        let id = show.cues.values().find(|c| c.name == name).unwrap().id;
        e.activate(id, 0.0, Some(0.0));
        for i in 0..FPS * SECONDS {
            // One round later, so effects have settled in.
            let frame = e.tick(SECONDS as f64 + i as f64 / FPS as f64);
            for u in &universes {
                bytes.extend(frame.get(u).map_or([0; 512], |d| std::array::from_fn(|i| d[i])));
            }
        }
    }
    let info = json!({ "universes": universes.len(), "fps": FPS, "seconds": SECONDS, "cues": CUES.map(|c| c.0), "lights": lights, "stage": [r.width / 25.0, r.depth / 25.0, r.height] });
    std::fs::write(format!("{dir}/{}.json", r.name), info.to_string()).unwrap();
    std::fs::write(format!("{dir}/{}.dmx", r.name), bytes).unwrap();
}

fn window(show: Show, size: Vec2, sharp: f32, pointer: bool) -> (Window, Arc<Live>) {
    let mut show = Some(show);
    let mut h = Harness::builder().with_size(size).with_pixels_per_point(sharp).wgpu().allow_missing_glyphs().build_ui_state(
        move |ui, app: &mut Option<App>| {
            app.get_or_insert_with(|| App::new(ui.ctx(), show.take().unwrap_or_default(), vec![], false)).draw(ui);
            if let Some(at) = ui.input(|i| i.pointer.latest_pos()).filter(|_| pointer) {
                draw_pointer(ui.ctx(), at);
            }
        },
        None,
    );
    h.run_steps(3);
    let live = h.state().as_ref().unwrap().live();
    (h, live)
}

fn shot(h: &mut Window, dir: &str, name: &str) {
    std::thread::sleep(Duration::from_millis(500));
    h.hover_at(Pos2::new(1379.0, 859.0));
    h.run_steps(4);
    h.render().unwrap().save(format!("{dir}/{name}.png")).unwrap();
}

/// A Live page as someone would lay it out: whole looks, parts to mix, faders and a running order.
fn lay_out(live: &Live) {
    let parts: [(&str, &str, f64); 9] = [
        ("Fan", "Violet fan", 0.0), ("Cross", "Blue cross", 0.0), ("Teal", "Teal and pink", 0.0),
        ("Circle", "Circles", 1.0), ("Sweep", "Wide sweep", 1.0), ("Nodding", "Nod", 1.0),
        ("Strips rainbow", "Rainbow", 2.0), ("Strips fire", "Fire", 2.0), ("PAR chase", "Colour chase", 2.0),
    ];
    for (n, p, _) in parts { call(live, "create_cue", json!({ "name": n, "presets": [p], "page": "Show" })); }
    let faders = [("PARs", "Red and gold"), ("Heads", "Warm white")];
    for (n, p) in faders { call(live, "create_cue", json!({ "name": n, "presets": [p], "page": "Show" })); }
    for (n, p) in [("Walk-in", "Candle"), ("Opener", "Blue cross"), ("Opener, chorus", "Red and gold"), ("Slow song", "Candle"), ("Last song", "Teal and pink")] {
        call(live, "create_cue", json!({ "name": n, "presets": [p], "page": "Show", "in_cuelist": true }));
    }
    live.edit("Layout", |s| {
        let id = |n: &str| s.cues.values().find(|c| c.name == n).map(|c| c.id).unwrap();
        let mut at = std::collections::BTreeMap::new();
        for (i, (n, _)) in CUES.iter().enumerate() { at.insert(id(n), [0.0 + (i % 3) as f64 * 130.0, 0.0 + (i / 3) as f64 * 54.0, 130.0, 54.0]); }
        for g in 0..3 {
            for (i, p) in parts.iter().filter(|p| p.2 == g as f64).enumerate() {
                at.insert(id(p.0), [g as f64 * 133.0, 124.0 + i as f64 * 42.0, 124.0, 42.0]);
            }
        }
        let slide: Vec<Uuid> = faders.iter().map(|f| id(f.0)).collect();
        for (i, f) in slide.iter().enumerate() { at.insert(*f, [410.0 + i as f64 * 66.0, 0.0, 58.0, 250.0]); }
        // Buttons that touch replace each other. The app sees to that when someone moves them.
        let sets: Vec<Vec<Uuid>> = std::iter::once(CUES.iter().map(|c| id(c.0)).collect())
            .chain((0..3).map(|g| parts.iter().filter(|p| p.2 == g as f64).map(|p| id(p.0)).collect())).collect();
        for (n, set) in sets.iter().enumerate() {
            for c in set { s.cues.get_mut(c).unwrap().group = Some(n as u32 + 1); }
        }
        for b in &mut s.pages[0].buttons {
            if let Some(r) = at.get(&b.cue) { b.rect = [r[0] + 12.0, r[1] + 10.0, r[2], r[3]]; }
            b.fader = slide.contains(&b.cue);
            b.vertical = b.fader;
        }
        Ok(())
    }).unwrap();
}

fn blank() -> Show {
    let mut start = Show { name: "Friday at the club".into(), ..Show::default() };
    start.pages.push(Page { name: "Show".into(), cues: vec![], frames: vec![], buttons: vec![], fade: 0.0, cuelist: vec![], groups: vec![], loops: false, priority: 5, modifiers: Default::default() });
    start
}

/// Set LICHTPULT_SITE to a folder for the results.
fn make(r: &Rig) {
    let Ok(dir) = std::env::var("LICHTPULT_SITE") else { return };
    std::fs::create_dir_all(&dir).unwrap();
    let (_h, live) = window(blank(), Vec2::new(1380.0, 860.0), 2.0, false);
    build(&live, r);
    record(live.show(), r, &dir);
}

/// The three tabs, for the website and the README.
fn tabs(l: Lang) {
    let Ok(dir) = std::env::var("LICHTPULT_SITE") else { return };
    lang::speak(l);
    let dir = format!("{dir}/{}", if l == Lang::English { "en" } else { "de" });
    std::fs::create_dir_all(&dir).unwrap();
    let (mut h, live) = club(Vec2::new(1380.0, 860.0));
    let on = |c: &str, on: bool| { call(&live, "switch_cue", json!({ "cue": own(c), "on": on, "fade": 0 })); };
    on("Verse", true);
    h.get_all_by_role_and_label(Role::Button, "MH2").next().unwrap().click();
    h.run_steps(3);
    h.get_by_label(t("Patch")).click();
    shot(&mut h, &dir, "patch");
    on("Verse", false);
    on("Chorus", true);
    h.get_by_label(t("Design")).click();
    shot(&mut h, &dir, "design");
    on("Chorus", false);
    on("Doors", true);
    on("Strips rainbow", true);
    h.get_by_label(t("Live")).click();
    shot(&mut h, &dir, "live");
}

#[test]
fn website_room() { make(&RIGS[0]) }

#[test]
fn website_club() { make(&RIGS[1]) }

#[test]
fn website_hall() { make(&RIGS[2]) }

#[test]
fn website_tabs_english() { tabs(Lang::English) }

#[test]
fn website_tabs_german() { tabs(Lang::German) }

/// The window of a test has no mouse pointer of its own.
fn draw_pointer(ctx: &egui::Context, at: Pos2) {
    let p = ctx.layer_painter(egui::LayerId::new(egui::Order::Debug, egui::Id::unique("pointer")));
    let v = |x: f32, y: f32| at + Vec2::new(x, y);
    let edge = egui::Stroke::new(1.5, egui::Color32::WHITE);
    let ink = egui::Color32::BLACK;
    // The arrow in two halves, since only convex shapes are filled.
    p.add(egui::Shape::convex_polygon(vec![v(0.0, 0.0), v(0.0, 18.0), v(4.4, 14.0)], ink, egui::Stroke::NONE));
    p.add(egui::Shape::convex_polygon(vec![v(0.0, 0.0), v(4.4, 14.0), v(13.0, 13.0)], ink, egui::Stroke::NONE));
    p.add(egui::Shape::closed_line(vec![v(0.0, 0.0), v(0.0, 18.0), v(4.4, 14.0), v(13.0, 13.0)], edge));
}

/// Frames as they come, each with the time it was on show.
struct Film { h: Window, at: Pos2, frames: Vec<(image::RgbaImage, Instant)> }

impl Film {
    fn frame(&mut self) {
        if let Some(last) = self.frames.last() {
            std::thread::sleep((last.1 + Duration::from_millis(70)).saturating_duration_since(Instant::now()));
        }
        self.h.run_steps(1);
        let now = Instant::now();
        // The window of a test has a black edge.
        let f = self.h.render().unwrap();
        let f = image::imageops::crop_imm(&f, 12, 12, f.width() - 24, f.height() - 24).to_image();
        self.frames.push((f, now));
    }

    fn rest(&mut self, seconds: f32) {
        let end = Instant::now() + Duration::from_secs_f32(seconds);
        while Instant::now() < end {
            self.frame();
        }
    }

    /// As a hand moves: slow, fast, slow.
    fn go(&mut self, to: Pos2, seconds: f32) {
        let (from, start) = (self.at, Instant::now());
        loop {
            let t = (start.elapsed().as_secs_f32() / seconds).min(1.0);
            self.at = from + (to - from) * (t * t * (3.0 - 2.0 * t));
            self.h.hover_at(self.at);
            self.frame();
            if t >= 1.0 { return }
        }
    }

    fn click(&mut self) {
        self.h.drag_at(self.at);
        self.frame();
        self.h.drop_at(self.at);
        self.frame();
    }

    fn button(&self, name: &str) -> Pos2 {
        let at = self.h.get_all_by_role_and_label(Role::Button, name).next().unwrap().rect().center();
        at
    }

    fn save(self, dir: &str, name: &str) {
        let dir = format!("{dir}/{name}");
        std::fs::create_dir_all(&dir).unwrap();
        let mut list = String::new();
        for (i, (f, t)) in self.frames.iter().enumerate() {
            // PPM, because packing them takes far longer than filming.
            let mut b = format!("P6\n{} {}\n255\n", f.width(), f.height()).into_bytes();
            b.extend(f.pixels().flat_map(|p| [p.0[0], p.0[1], p.0[2]]));
            std::fs::write(format!("{dir}/{i:04}.ppm"), b).unwrap();
            let ms = self.frames.get(i + 1).map_or(80, |n| (n.1 - *t).as_millis());
            list += &format!("-d {ms} {i:04}.ppm\n");
        }
        std::fs::write(format!("{dir}/list.txt"), list).unwrap();
    }
}

fn film() -> (Film, Arc<Live>) {
    let (mut h, live) = window(blank(), Vec2::new(1240.0, 800.0), 1.5, true);
    build(&live, &RIGS[1]);
    lay_out(&live);
    call(&live, "switch_cue", json!({ "cue": "Doors", "on": true, "fade": 0 }));
    h.run_steps(3);
    let at = Pos2::new(700.0, 420.0);
    h.hover_at(at);
    (Film { h, at, frames: vec![] }, live)
}

/// Set LICHTPULT_README to a folder for the results.
#[test]
fn readme_live() {
    let Ok(dir) = std::env::var("LICHTPULT_README") else { return };
    let (mut f, _live) = film();
    f.h.get_by_label("Live").click();
    f.h.run_steps(3);
    f.rest(0.6);
    for cue in ["Verse", "Chorus", "Break", "Doors"] {
        let to = f.button(cue);
        f.go(to, 0.7);
        f.click();
        f.rest(2.3);
    }
    f.save(&dir, "live");
}

#[test]
fn readme_colour() {
    let Ok(dir) = std::env::var("LICHTPULT_README") else { return };
    let (mut f, _live) = film();
    f.h.get_by_label("Design").click();
    f.h.run_steps(3);
    f.rest(0.6);
    let light = f.button("MH4");
    f.go(light, 0.8);
    f.click();
    f.rest(0.5);
    let round = |r: egui::Rect, turn: f32, far: f32| r.center() + Vec2::angled(turn * std::f32::consts::TAU) * r.width().min(r.height()) * far;
    let disc = f.h.get_by_label("Colour disc").rect();
    f.go(round(disc, 0.55, 0.3), 0.7);
    f.h.drag_at(f.at);
    for i in 1..=12 { f.go(round(disc, 0.55 + i as f32 * 0.075, 0.36), 0.2); }
    f.h.drop_at(f.at);
    f.rest(0.4);
    let area = f.h.get_by_role_and_label(Role::Group, "Position").rect();
    f.go(round(area, 0.25, 0.1), 0.7);
    f.h.drag_at(f.at);
    for i in 1..=12 { f.go(round(area, 0.25 + i as f32 / 12.0, 0.25), 0.2); }
    f.h.drop_at(f.at);
    f.rest(1.0);
    f.save(&dir, "colour");
}

/// What the demo show has in it, for pictures in German.
const NAMES: &[(&str, &str)] = &[
    ("Friday at the club", "Freitag im Club"), ("Show", "Show"), ("Violet fan", "Violetter Fächer"), ("Blue cross", "Blaues Kreuz"),
    ("Red and gold", "Rot und Gold"), ("Teal and pink", "Türkis und Pink"), ("Candle", "Kerzenlicht"), ("Warm white", "Warmweiß"),
    ("Slow wave", "Langsame Welle"), ("Strip glow", "Glühen"), ("Circles", "Kreise"), ("Wide sweep", "Weiter Schwenk"), ("Nod", "Nicken"),
    ("Running light", "Lauflicht"), ("Rainbow", "Regenbogen"), ("Drops", "Tropfen"), ("Fire", "Feuer"), ("Colour chase", "Farblauf"),
    ("Doors", "Einlass"), ("Verse", "Strophe"), ("Chorus", "Refrain"), ("Break", "Break"), ("Ballad", "Ballade"), ("Encore", "Zugabe"),
    ("Fan", "Fächer"), ("Cross", "Kreuz"), ("Teal", "Türkis"), ("Circle", "Kreis"), ("Sweep", "Schwenk"), ("Nodding", "Nicken"),
    ("Strips rainbow", "Leisten Regenbogen"), ("Strips fire", "Leisten Feuer"), ("PAR chase", "PARs Farblauf"), ("PARs", "PARs"), ("Heads", "Köpfe"),
    ("Walk-in", "Auftritt"), ("Opener", "Erster Song"), ("Opener, chorus", "Erster Song, Refrain"), ("Slow song", "Ruhiger Song"), ("Last song", "Letzter Song"),
    ("Stage", "Bühne"), ("Drum riser", "Podest"), ("Drums", "Schlagzeug"), ("Singer", "Gesang"), ("Guitar", "Gitarre"), ("Bass", "Bass"),
    ("Back truss", "Hintere Traverse"), ("Front truss", "Vordere Traverse"), ("Audience", "Publikum"), ("Colours", "Farben"),
    ("Back heads", "Köpfe hinten"), ("Front heads", "Köpfe vorne"), ("Floor heads", "Köpfe am Boden"), ("Strips", "Leisten"),
];

fn own(name: &str) -> &str {
    if lang::now() == Lang::English { return name }
    NAMES.iter().find(|n| n.0 == name).unwrap_or_else(|| panic!("no German for {name}")).1
}

fn in_german(j: &mut Json) {
    match j {
        Json::Object(o) => for (key, v) in o.iter_mut() {
            match v {
                Json::String(s) if key == "name" || key == "label" => if let Some(n) = NAMES.iter().find(|n| n.0 == s) { *s = n.1.into() },
                v => in_german(v),
            }
        },
        Json::Array(a) => a.iter_mut().for_each(in_german),
        _ => {}
    }
}

fn press(h: &mut Window, label: &str) {
    h.get_all_by_label(label).next().unwrap().click();
    h.run_steps(4);
}

/// The whole window, or only what is explained, so that it can be read on paper too.
enum Of { All, Tabs, Window(&'static str, f32) }

fn picture(h: &mut Window, name: &str, of: Of) {
    let dir = format!("{}/{}", std::env::var("LICHTPULT_MANUAL").unwrap(), if lang::now() == Lang::English { "en" } else { "de" });
    std::fs::create_dir_all(&dir).unwrap();
    std::thread::sleep(Duration::from_millis(400));
    // The pointer goes to the edge, which is cut off.
    let end = h.ctx.content_rect().max - Vec2::splat(1.0);
    h.hover_at(end);
    h.run_steps(4);
    let f = h.render().unwrap();
    let r = match of {
        Of::Window(w, tall) => {
            let r = h.ctx.memory(|m| m.area_rect(egui::Id::unique(w))).unwrap_or_else(|| panic!("no window {w}"));
            egui::Rect::from_min_max(r.min, Pos2::new(r.max.x, r.max.y.min(r.min.y + tall)))
        }
        // From the master to where the tabs end.
        Of::Tabs => {
            let left = h.get_all_by_label("Master").next().unwrap().rect();
            let r = h.query_by_role_and_label(Role::TextInput, t("Find a preset")).or_else(|| h.query_by_label(t("Presets of the show appear here."))).map_or(f.width() as f32 / 2.0 - 8.0, |n| n.rect().min.x - 20.0);
            egui::Rect::from_min_max(Pos2::new(8.0, left.min.y - 10.0), Pos2::new(r, f.height() as f32 / 2.0 - 8.0))
        }
        Of::All => egui::Rect::from_min_size(Pos2::new(8.0, 8.0), Vec2::new(f.width() as f32 / 2.0 - 16.0, f.height() as f32 / 2.0 - 16.0)),
    };
    let r = r * 2.0;
    image::imageops::crop_imm(&f, r.min.x as u32, r.min.y as u32, r.width() as u32, r.height() as u32).to_image().save(format!("{dir}/{name}.png")).unwrap();
}

fn club(size: Vec2) -> (Window, Arc<Live>) {
    let (mut h, live) = window(blank(), size, 2.0, false);
    build(&live, &RIGS[1]);
    lay_out(&live);
    if lang::now() == Lang::German {
        let mut j = serde_json::to_value(&*live.show()).unwrap();
        in_german(&mut j);
        live.load(Arc::new(serde_json::from_value(j).unwrap()));
    }
    h.run_steps(4);
    (h, live)
}

fn put_in(h: &mut Window, field: &str, value: &str) {
    h.get_all_by_role_and_label(Role::SpinButton, field).next().unwrap().click();
    h.run_steps(3);
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    h.run_steps(1);
    h.get_all_by_role(Role::SpinButton).find(|n| n.is_focused()).unwrap().type_text(value);
    h.run_steps(2);
    h.key_press(egui::Key::Enter);
    h.run_steps(4);
}

/// Set LICHTPULT_MANUAL to a folder for the results.
fn manual(l: Lang) {
    if std::env::var("LICHTPULT_MANUAL").is_err() { return }
    lang::speak(l);
    let size = Vec2::new(1180.0, 760.0);
    let wide = Vec2::new(1400.0, 800.0);
    let (mut h, _) = window(Show::default(), Vec2::new(1180.0, 600.0), 2.0, false);
    picture(&mut h, "start", Of::All);
    let (mut h, _) = window(Show::default(), size, 2.0, false);
    press(&mut h, t("Add lights"));
    press(&mut h, "LED PAR");
    h.get_all_by_role(Role::ComboBox).next().unwrap().click();
    h.run_steps(4);
    let mode = if l == Lang::English { "Dimmer, RGB (4 channels)" } else { "Dimmer, RGB (4 Kanäle)" };
    press(&mut h, mode);
    put_in(&mut h, t("How many"), "4");
    picture(&mut h, "add-lights", Of::Tabs);
    press(&mut h, t("Connections"));
    // An interface that is not there, so nothing real gets anything.
    h.state_mut().as_mut().unwrap().ports = vec![("/dev/none-1".into(), "DMX USB PRO (0403:6001)".into())];
    press(&mut h, "USB");
    press(&mut h, t("USB interface"));
    press(&mut h, "DMX USB PRO (0403:6001), /dev/none-1");
    picture(&mut h, "connections", Of::Window("Connections", 264.0));

    let (mut h, live) = club(size);
    let on = |c: &str, on: bool| { call(&live, "switch_cue", json!({ "cue": own(c), "on": on, "fade": 0 })); };
    on("Doors", true);
    on("Strips rainbow", true);
    press(&mut h, t("Live"));
    picture(&mut h, "window", Of::All);

    let (mut h, live) = club(wide);
    let on = |c: &str, on: bool| { call(&live, "switch_cue", json!({ "cue": own(c), "on": on, "fade": 0 })); };
    on("Chorus", true);
    press(&mut h, t("Design"));
    h.get_all_by_role_and_label(Role::Button, "MH2").next().unwrap().click();
    picture(&mut h, "design", Of::All);
    press(&mut h, t("Patch"));
    picture(&mut h, "patch", Of::All);
    h.key_press(egui::Key::Escape);
    h.run_steps(2);
    on("Chorus", false);
    h.get_all_by_role_and_label(Role::Button, own("Back truss")).last().unwrap().click();
    h.run_steps(4);
    picture(&mut h, "stage-things", Of::All);
    h.key_press(egui::Key::Escape);
    h.run_steps(2);

    press(&mut h, t("Design"));
    press(&mut h, t("New effect"));
    picture(&mut h, "effect", Of::Tabs);
    press(&mut h, t("My own curve"));
    press(&mut h, t("Ready-made"));
    h.key_press(egui::Key::Escape);
    h.run_steps(2);
    picture(&mut h, "curve", Of::Tabs);
    press(&mut h, t("Done"));
    call(&live, "undo", json!({}));

    let steps: Vec<Json> = ["Blue cross", "Violet fan", "Teal and pink"].iter().map(|p| json!({ "preset": own(p) })).collect();
    let name = if l == Lang::English { "Slow colours" } else { "Ruhige Farben" };
    call(&live, "create_sequence", json!({ "name": name, "steps": steps, "hold": 8, "fade": 4 }));
    call(&live, "switch_preset", json!({ "preset": name, "on": true }));
    let id = *live.show().presets.iter().find(|p| p.1.name == name).unwrap().0;
    h.run_steps(2);
    h.state_mut().as_mut().unwrap().edit_preset(id);
    h.run_steps(4);
    picture(&mut h, "sequence", Of::Tabs);
    press(&mut h, t("Done"));
    call(&live, "switch_preset", json!({ "preset": name, "on": false }));

    press(&mut h, t("Live"));
    press(&mut h, t("Edit page"));
    press(&mut h, own("Chorus"));
    picture(&mut h, "edit-page", Of::Tabs);
    press(&mut h, t("Done"));

    use lichtpult_core::midi::{Action, Binding, Control, How};
    let of = |n: &str| live.show().cues.values().find(|c| c.name == own(n)).unwrap().id;
    let pad = Some("Launchpad Mini".to_string());
    let faders = Some("nanoKONTROL2".to_string());
    let cc = |cc| Control::Cc { channel: 1, cc, value: None };
    let note = |note| Control::Note { channel: 1, note };
    let mut all: Vec<Binding> = ["Doors", "Verse", "Chorus", "Break"].iter().enumerate().map(|(i, c)| Binding::new(pad.clone(), note(36 + i as u8), Action::Cue { cue: of(c), how: How::Toggle })).collect();
    all.push(Binding::new(pad.clone(), note(48), Action::Blackout));
    all.push(Binding::new(faders.clone(), cc(0), Action::CueLevel { cue: of("PARs") }));
    all.push(Binding::new(faders.clone(), cc(7), Action::Master));
    live.edit("MIDI", |s| { s.midi = all.clone(); Ok(()) }).unwrap();
    let midi = h.state().as_ref().unwrap().midi();
    h.run_steps(3);
    h.key_press_modifiers(egui::Modifiers::COMMAND | egui::Modifiers::SHIFT, egui::Key::M);
    h.run_steps(5);
    picture(&mut h, "midi", Of::Window("MIDI and keys", 410.0));
    h.key_press_modifiers(egui::Modifiers::COMMAND | egui::Modifiers::SHIFT, egui::Key::M);
    h.run_steps(2);
    h.state_mut().as_mut().unwrap().toggle_log();
    h.run_steps(2);
    for m in [[0x90, 37, 100], [0x80, 37, 0], [0x90, 38, 100], [0x80, 38, 0], [0xb0, 7, 96], [0x90, 60, 100]] {
        midi.receive(if m[0] == 0xb0 { "nanoKONTROL2" } else { "Launchpad Mini" }, &m);
        std::thread::sleep(Duration::from_millis(60));
    }
    picture(&mut h, "control-log", Of::Window("Control log", 300.0));
    h.state_mut().as_mut().unwrap().toggle_log();

    let (mut h, live) = club(wide);
    call(&live, "switch_cue", json!({ "cue": own("Verse"), "on": true, "fade": 0 }));
    let at = crate::tests::pretend_ai(vec![crate::tests::ai_uses("list_cues", json!({})), crate::tests::ai_uses("switch_cue", json!({ "cue": own("Chorus"), "on": true }))]);
    let file = std::env::temp_dir().join(format!("lichtpult-assistant-{}.json", uuid::Uuid::new_v4()));
    let service = json!({ "id": "ollama", "name": "Ollama", "kind": "open_ai", "address": at, "model": "qwen3:32b", "models": ["qwen3:32b"] });
    std::fs::write(&file, json!({ "open": true, "services": [service], "chosen": "ollama" }).to_string()).unwrap();
    h.state_mut().as_mut().unwrap().remember_assistant(Some(file.clone()));
    press(&mut h, t("Live"));
    h.get_by_label(t("Write to the assistant")).click();
    h.run_steps(2);
    h.get_by_label(t("Write to the assistant")).type_text(if l == Lang::English { "The chorus is coming. Which cue fits?" } else { "Gleich kommt der Refrain. Welcher Cue passt?" });
    h.run_steps(2);
    press(&mut h, t("Send"));
    crate::tests::sees(&mut h, t("Don't allow"));
    picture(&mut h, "assistant", Of::All);
    let _ = std::fs::remove_file(file);

    let (mut h, live) = club(size);
    // A page with nothing but the list.
    live.edit("List", |s| { s.pages[0].buttons.clear(); s.pages[0].name = if l == Lang::English { "Friday" } else { "Freitag" }.into(); Ok(()) }).unwrap();
    press(&mut h, t("Live"));
    press(&mut h, t("Start"));
    press(&mut h, t("Go"));
    picture(&mut h, "cuelist", Of::Tabs);
}

#[test]
fn manual_english() { manual(Lang::English) }

#[test]
fn manual_german() { manual(Lang::German) }
