//! Drives the real window contents without opening a window.

use crate::app::App;
use eframe::egui::{vec2, Key, Modifiers, Pos2, Role, Vec2};
use egui_kittest::{kittest::Queryable, Harness};
use lichtwerk_core::*;
use std::{sync::Arc, time::{Duration, Instant}};
use uuid::Uuid;

fn harness(show: Show) -> (Harness<'static, Option<App>>, Arc<lichtwerk_live::Live>) {
    let mut show = Some(show);
    let mut h = Harness::builder().with_size(Vec2::new(1380.0, 860.0)).wgpu().allow_missing_glyphs().build_ui_state(
        move |ui, app: &mut Option<App>| {
            let app = app.get_or_insert_with(|| App::new(ui.ctx(), show.take().unwrap_or_default(), vec![], false));
            app.draw(ui);
        },
        None,
    );
    h.run_steps(3);
    let live = h.state().as_ref().unwrap().live();
    (h, live)
}

fn wait(what: &str, mut ok: impl FnMut() -> bool) {
    let start = Instant::now();
    while !ok() {
        assert!(start.elapsed() < Duration::from_secs(3), "{what} did not happen");
        std::thread::sleep(Duration::from_millis(10));
    }
}

fn click(h: &mut Harness<'static, Option<App>>, label: &str) {
    h.get_by_label(label).click();
    h.run_steps(3);
}

/// Two dimmers, a page with a button and a fader, one preset.
fn small() -> Show {
    let id = Uuid::from_u128;
    let ch = Channel { offset: 0, function: Function::Dimmer, beams: vec![], ranges: vec![DmxRange { from: 0, to: 255, ..Default::default() }], when: None };
    let mode = Mode { name: None, footprint: 1, channels: vec![ch] };
    let profile = Profile { id: id(1), manufacturer: "Test".into(), name: "Dimmer".into(), comments: None, pan_range: 0.0, tilt_range: 0.0, per_pixel: false, columns: 0, rings: vec![], modes: vec![mode] };
    let mut s = Show { name: "Small".into(), ..Show::default() };
    s.profiles.insert(id(1), profile);
    s.universes.push(Universe { number: 1, label: Default::default(), priority: 100, refresh_hz: Default::default() });
    for (n, x) in [(10, 0.0), (11, 50.0)] {
        s.fixtures.push(Fixture {
            id: id(n), name: format!("L{n}"), profile: id(1), mode: 0, universe: 1, address: n as u16 - 10, pixels: 1, columns: 0, ignores_master: false, disabled: false, hue: None,
            pan_limits: (None, None), tilt_limits: (None, None),
            placement: Some(Placement { x, y: 0.0, height_m: None, home_deg: 0.0, rotation_deg: 0.0, pan_inverted: false, size: (0.0, 0.0), line: vec![] }),
        });
    }
    let look = |n: u128, v: f64| {
        let f = FixtureLook { all: [(Prop::Dimmer, Value::Num(v))].into(), ..Default::default() };
        Preset { name: format!("Preset {n}"), body: PresetBody::Look { look: [(id(n), f)].into(), effects: vec![] } }
    };
    s.presets.insert(id(20), look(10, 0.5));
    s.palette.push(PaletteNode::Preset(id(20)));
    s.presets.insert(id(21), look(11, 1.0));
    for (n, name, preset) in [(30, "Half", 20), (31, "Fade", 21)] {
        s.cues.insert(id(n), Cue {
            id: id(n), name: name.into(), presets: vec![id(preset)], fade_in: 0.0, fade_out: 0.0, fade_in_curve: None, fade_out_curve: None, fade_in_parts: vec![], fade_out_parts: vec![], hold: None,
            priority: [0; 3], group: None, flash: false, sticky: false, level: 1.0, skip: false, at: None, startup: false, shutdown: false, guarded: false, modifiers: Default::default(),
        });
    }
    let button = |n, x, fader| Button { cue: id(n), rect: [x, 10.0, 110.0, 120.0], fader, vertical: fader };
    s.pages.push(Page { name: "Main".into(), cues: vec![id(30), id(31)], frames: vec![], buttons: vec![button(30, 10.0, false), button(31, 140.0, true)], fade: 0.0, cuelist: vec![], groups: vec![], loops: false, priority: 5, modifiers: Default::default() });
    s
}

fn level(live: &lichtwerk_live::Live, n: u128) -> f64 {
    live.read(|e| e.resolved().get(&Uuid::from_u128(n)).and_then(|b| b[0].get(&Prop::Dimmer)?.num())).unwrap_or(0.0)
}

#[test]
fn buttons_faders_presets_and_hand_control() {
    let (mut h, live) = harness(small());
    click(&mut h, "Half");
    wait("cue", || level(&live, 10) == 0.5);
    click(&mut h, "Half");
    wait("cue off", || level(&live, 10) == 0.0);
    click(&mut h, "Preset 10");
    wait("preset", || level(&live, 10) == 0.5);
    click(&mut h, "Preset 10");

    // A click in the middle of a fader sets it to half.
    click(&mut h, "Fade");
    wait("fader", || (level(&live, 11) - 0.5).abs() < 0.03);

    // Picking a light opens its controls.
    click(&mut h, "L10");
    h.get_by_role_and_label(Role::Slider, "Dimmer").click();
    h.run_steps(3);
    wait("dimmer by hand", || (level(&live, 10) - 0.5).abs() < 0.05);
    h.get_by_label("1 light set by hand");
    click(&mut h, "Clear");
    wait("clear", || level(&live, 10) == 0.0);

    h.key_press(Key::B);
    h.run_steps(3);
    assert!(live.read(|e| e.blackout));
}

#[test]
fn starts_without_a_show() {
    let (mut h, _) = harness(Show::default());
    h.get_by_label("No show open");
    h.get_by_label("Open a show");
    if let Ok(shots) = std::env::var("LICHTWERK_SHOTS") {
        h.render().unwrap().save(format!("{shots}/start.png")).unwrap();
    }
}

/// Pictures of edit mode, as below.
#[test]
fn draws_edit_mode() {
    let (Ok(dir), Ok(shots)) = (std::env::var("LIGHTKEY_PROJECTS"), std::env::var("LICHTWERK_SHOTS")) else { return };
    let path = std::fs::read_dir(dir).unwrap().flatten().map(|f| f.path()).find(|p| p.to_string_lossy().contains("Demo Project")).unwrap();
    let (mut h, live) = harness(crate::app::load(&path).unwrap().0);
    click(&mut h, "Edit page");
    h.render().unwrap().save(format!("{shots}/edit_page.png")).unwrap();
    click(&mut h, "Violet Dream");
    h.render().unwrap().save(format!("{shots}/edit_cue.png")).unwrap();
    let from = h.get_by_label("Zoom 10°").rect().center();
    h.hover_at(from);
    h.run_steps(1);
    h.drag_at(from);
    h.run_steps(1);
    let to = h.get_by_label("White Flash").rect().center();
    h.hover_at(to - vec2(20.0, 0.0));
    h.run_steps(2);
    h.hover_at(to);
    h.run_steps(2);
    h.render().unwrap().save(format!("{shots}/edit_drop.png")).unwrap();
    // Opening edit mode and looking around changes nothing.
    assert!(live.steps().0.is_none());
}

/// Set LIGHTKEY_PROJECTS to a folder of projects, LICHTWERK_SHOTS to one for pictures.
#[test]
fn draws_local_projects() {
    let (Ok(dir), Ok(shots)) = (std::env::var("LIGHTKEY_PROJECTS"), std::env::var("LICHTWERK_SHOTS")) else { return };
    for f in std::fs::read_dir(dir).unwrap().flatten().map(|f| f.path()).filter(|p| p.extension().is_some_and(|e| e == "lightkeyproj")) {
        let (show, _) = crate::app::load(&f).unwrap();
        let first: Vec<String> = show.pages[0].frames.iter().filter_map(|f| show.cues.get(f.cues.first()?)).map(|c| c.id.to_string()).collect();
        let lamp = show.fixtures[0].name.clone();
        let (mut h, live) = harness(show);
        for c in first {
            live.apply(lichtwerk_live::Command::Activate { cue: c, fade: Some(0.0) }).unwrap();
        }
        if let Ok(cue) = std::env::var("LICHTWERK_CUE") {
            let _ = live.apply(lichtwerk_live::Command::Activate { cue, fade: Some(0.0) });
        }
        live.settle(Duration::from_millis(400));
        h.run_steps(3);
        let stem = f.file_stem().unwrap().to_string_lossy().replace(' ', "_");
        h.render().unwrap().save(format!("{shots}/{stem}_live.png")).unwrap();
        h.get_all_by_label(&lamp).next().unwrap().click();
        h.run_steps(4);
        h.render().unwrap().save(format!("{shots}/{stem}_design.png")).unwrap();
    }
}

#[test]
fn save_a_preset_and_the_show() {
    let (mut h, live) = harness(small());
    let set = |v: f64| {
        let values = [("dimmer".to_string(), v.into())].into();
        live.apply(lichtwerk_live::Command::SetFixtures { fixtures: vec!["L10".into()], values, leds: vec![] }).unwrap();
    };
    set(0.8);
    h.run_steps(3);
    click(&mut h, "Save as preset");
    h.get_by_role_and_label(Role::TextInput, "New name").type_text("Warm");
    h.run_steps(3);
    click(&mut h, "Save preset");
    // The new preset takes over, so the light stays as it was.
    assert!(live.read(|e| e.overrides.is_empty()));
    wait("preset holds the light", || level(&live, 10) == 0.8);
    h.get_by_label("Small (not saved)");

    // Update it through its context menu.
    set(0.3);
    h.run_steps(2);
    h.get_by_label("Warm").click_secondary();
    h.run_steps(3);
    click(&mut h, "Update with values set by hand");
    assert!(live.read(|e| e.overrides.is_empty()));
    wait("updated", || level(&live, 10) == 0.3);

    let file = std::env::temp_dir().join(format!("lichtwerk-test-{}.json", Uuid::new_v4()));
    h.state_mut().as_mut().unwrap().save_to(&file);
    let (show, _) = crate::app::load(&file).unwrap();
    std::fs::remove_file(&file).unwrap();
    let PaletteNode::Preset(id) = &show.palette[0] else { panic!("preset is not first") };
    assert_eq!(show.presets[id].name, "Warm");
    h.run_steps(2);
    h.get_by_label("Small");
}

#[test]
fn unsaved_changes_are_not_lost_silently() {
    let (mut h, live) = harness(small());
    live.apply(lichtwerk_live::Command::SetFixtures { fixtures: vec!["L10".into()], values: [("dimmer".to_string(), 1.into())].into(), leds: vec![] }).unwrap();
    h.run_steps(2);
    click(&mut h, "Save as preset");
    h.get_by_role_and_label(Role::TextInput, "New name").type_text("Keep");
    h.run_steps(3);
    click(&mut h, "Save preset");
    click(&mut h, "File");
    h.get_by_label_contains("Quit").click();
    h.run_steps(3);
    h.get_by_label("Save your changes first?");
    click(&mut h, "Cancel");
    assert!(h.query_by_label("Save your changes first?").is_none());
    h.get_by_label("Small (not saved)");
}

fn drag(h: &mut Harness<'static, Option<App>>, from: Pos2, to: Pos2) {
    h.hover_at(from);
    h.run_steps(1);
    h.drag_at(from);
    h.run_steps(1);
    h.hover_at(from + (to - from) / 2.0);
    h.run_steps(2);
    h.hover_at(to);
    h.run_steps(2);
    h.drop_at(to);
    h.run_steps(4);
}

fn rect_of(live: &lichtwerk_live::Live, name: &str) -> [f64; 4] {
    let s = live.show();
    let id = s.cues.values().find(|c| c.name == name).unwrap_or_else(|| panic!("no cue {name}")).id;
    s.pages[0].buttons.iter().find(|b| b.cue == id).unwrap().rect
}

#[test]
fn build_a_cue_from_a_preset() {
    let (mut h, live) = harness(small());
    let from = h.get_by_label("Preset 10").rect().center();
    let half = h.get_by_label("Half").rect();
    // Onto the empty page: a new button, open in the inspector.
    drag(&mut h, from, half.center() + vec2(420.0, 0.0));
    assert_eq!(live.show().cues.len(), 3);
    let place = rect_of(&live, "Preset 10");
    assert!((place[0] - 5.0) % 12.0 == 0.0 && place[2] == 120.0, "{place:?}");
    h.get_by_label("Small (not saved)");

    // Typing a name is one step, however many letters.
    h.get_by_role_and_label(Role::TextInput, "Cue name").click();
    h.run_steps(2);
    h.key_press_modifiers(Modifiers::COMMAND, Key::A);
    h.run_steps(1);
    h.get_by_role_and_label(Role::TextInput, "Cue name").type_text("Warm wash");
    h.run_steps(2);
    h.key_press(Key::Enter);
    h.run_steps(3);
    rect_of(&live, "Warm wash");

    // Onto a button: into that cue. Fader "Fade" gets a second preset.
    let fade = h.get_by_role_and_label(Role::Button, "Fade").rect().center();
    drag(&mut h, from, fade);
    let count = |n: &str| live.show().cues.values().find(|c| c.name == n).unwrap().presets.len();
    assert_eq!(count("Fade"), 2);
    click(&mut h, "Remove Preset 10 from cue");
    assert_eq!(count("Fade"), 1);

    // Undo walks back through all of it, to nothing to save.
    for left in [2, 1] {
        h.key_press_modifiers(Modifiers::COMMAND, Key::Z);
        h.run_steps(3);
        assert_eq!(count("Fade"), left);
    }
    for _ in 0..2 {
        h.key_press_modifiers(Modifiers::COMMAND, Key::Z);
        h.run_steps(3);
    }
    assert_eq!(live.show().cues.len(), 2);
    h.get_by_label("Small");
    h.key_press_modifiers(Modifiers::COMMAND | Modifiers::SHIFT, Key::Z);
    h.run_steps(3);
    assert_eq!(live.show().cues.len(), 3);
}

#[test]
fn arrange_buttons() {
    let (mut h, live) = harness(small());
    click(&mut h, "Edit page");
    click(&mut h, "New button");
    let new = h.get_by_label("New cue").rect();
    let half = h.get_by_label("Half").rect();
    let before = rect_of(&live, "Half");
    // Dropped a little off, it snaps on and attaches.
    let below = half.left_bottom() + new.size() / 2.0 + vec2(3.0, 2.0);
    drag(&mut h, new.center(), below);
    let r = rect_of(&live, "New cue");
    assert!((r[1] - before[1] - before[3]).abs() < 12.0, "{r:?} {before:?}");
    // A click selects and does not switch the cue on.
    let steps = live.steps();
    click(&mut h, "Half");
    assert!(live.read(|e| e.active_cues().is_empty()));
    assert_eq!(live.steps(), steps, "looking at a cue must not change it");
    h.key_press(Key::ArrowRight);
    h.run_steps(3);
    assert_eq!(rect_of(&live, "Half")[0], before[0] + 12.0);
    h.key_press(Key::Delete);
    h.run_steps(3);
    assert!(h.query_by_label("Half").is_none());
    click(&mut h, "Done");
    click(&mut h, "New cue");
    assert_eq!(live.read(|e| e.active_cues().len()), 1);
}

#[test]
fn a_page_from_nothing() {
    let (mut h, live) = harness(Show::default());
    // Nothing but the start view while there is nothing to control.
    assert!(h.query_by_label("Design").is_none());
    click(&mut h, "Cues");
    click(&mut h, "New page");
    click(&mut h, "New list cue");
    click(&mut h, "New list cue");
    click(&mut h, "New button");
    click(&mut h, "New frame");
    let s = live.show();
    assert_eq!((s.pages[0].cuelist.len(), s.pages[0].buttons.len(), s.pages[0].frames.len()), (2, 1, 1));
    click(&mut h, "Remove frame");
    h.key_press(Key::Escape);
    h.run_steps(3);
    click(&mut h, "Delete page");
    assert!(live.show().pages.is_empty() && live.show().cues.is_empty());
    h.get_by_label("Add a page");
}

#[test]
fn assign_midi_controls() {
    let (mut h, live) = harness(small());
    let midi = h.state().as_ref().unwrap().midi();
    let assign = |h: &mut Harness<'static, Option<App>>, what: &str, messages: &[[u8; 3]]| {
        let sliders = h.query_all_by_role_and_label(Role::Slider, what).next().is_some();
        let role = if sliders { Role::Slider } else { Role::Button };
        h.get_by_role_and_label(role, what).click_secondary();
        h.run_steps(3);
        click(h, "Assign MIDI or key");
        assert!(h.query_by_label("Cancel").is_some());
        messages.iter().for_each(|m| midi.receive("Pad", m));
        std::thread::sleep(Duration::from_millis(400));
        h.run_steps(4);
        assert!(h.query_by_label("Cancel").is_none());
    };
    assign(&mut h, "Half", &[[0x90, 36, 100], [0x80, 36, 0]]);
    assign(&mut h, "Master", &[[0xb0, 7, 90], [0xb0, 7, 80]]);
    // The right click itself must not move the fader.
    assert_eq!(live.read(|e| e.master), 1.0);
    assign(&mut h, "Fade", &[[0xb0, 8, 9], [0xb0, 8, 10]]);
    assert!(live.read(|e| e.active_cues().is_empty()));
    assert_eq!(live.show().midi.len(), 3);
    midi.receive("Pad", &[0x90, 36, 100]);
    wait("cue from the pad", || level(&live, 10) == 0.5);
    midi.receive("Pad", &[0xb0, 7, 0]);
    assert_eq!(live.read(|e| e.master), 0.0);
    midi.receive("Pad", &[0xb0, 8, 127]);
    wait("fader from the pad", || level(&live, 11) == 1.0);

    // A button cannot be the master; the assignments stay as they are.
    assign(&mut h, "Master", &[[0x90, 50, 100]]);
    assert_eq!(live.show().midi.len(), 3);

    h.get_by_label("Half").click_secondary();
    h.run_steps(3);
    click(&mut h, "Remove Note 36, channel 1");
    assert_eq!(live.show().midi.len(), 2);
    live.undo(false).unwrap();
    assert_eq!(live.show().midi.len(), 3);

    // Its shortcut opens the list.
    h.key_press(Key::Escape);
    h.run_steps(3);
    h.key_press_modifiers(Modifiers::COMMAND | Modifiers::SHIFT, Key::M);
    h.run_steps(3);
    click(&mut h, "Remove Control 7, channel 1");
    assert_eq!(live.show().midi.len(), 2);
}

#[test]
fn cuelist_transport() {
    let mut s = small();
    let ids = ["Intro", "Verse"].map(|n| s.add_to_cuelist(0, None, n, vec![]).unwrap());
    s.cues.get_mut(&ids[0]).unwrap().hold = Some(30.0);
    s.cues.get_mut(&ids[0]).unwrap().fade_in = 0.0;
    let (mut h, live) = harness(s);
    let on = |id| live.read(|e| e.active_cues().contains(&id));
    click(&mut h, "Start");
    assert!(on(ids[0]));
    wait("the hold time", || live.cuelist().is_some());
    h.run_steps(2);
    click(&mut h, "Pause");
    assert!(live.cuelist().unwrap().paused);
    click(&mut h, "Resume");
    assert!(!live.cuelist().unwrap().paused);
    click(&mut h, "Go");
    assert!(on(ids[1]) && live.cuelist().is_none_or(|c| !c.paused));
    wait("the second cue", || live.cuelist().is_some_and(|c| c.cue == ids[1]));
    h.run_steps(2);
    click(&mut h, "Stop");
    assert!(!on(ids[0]) && !on(ids[1]));
}

/// A cue gets its time from a song that plays, and goes on by it.
#[test]
fn cues_at_a_time_code() {
    let mut s = small();
    let ids = ["Intro", "Verse"].map(|n| s.add_to_cuelist(0, None, n, vec![]).unwrap());
    let (mut h, live) = harness(s);
    let midi = h.state().as_ref().unwrap().midi();
    // Two frames at 25 a second, from 1:02:03 on.
    let song = |frame: u8| for (i, v) in [frame & 15, frame >> 4, 3, 0, 2, 0, 1, 2].into_iter().enumerate() {
        midi.receive("DAW", &[0xf1, (i as u8) << 4 | v]);
    };
    click(&mut h, "Edit page");
    click(&mut h, "Verse");
    click(&mut h, "At time code");
    assert_eq!(live.show().cues[&ids[1]].at, Some(0.0));
    assert!(h.query_by_label_contains("does not follow time code yet").is_some());
    song(10);
    h.run_steps(1);
    h.get_by_label("Now").click();
    h.run_steps(3);
    let at = |live: &lichtwerk_live::Live| live.show().cues[&ids[1]].at.unwrap();
    assert!((at(&live) - 3723.4).abs() < 0.5, "{}", at(&live));
    // Typed, and nonsense is not taken.
    for (text, want) in [("1:02:03.5", 3723.5), ("later", 3723.5), ("1:02:00", 3720.0)] {
        let field = h.get_by_role_and_label(Role::TextInput, "Time code of the cue");
        field.focus();
        h.run_steps(2);
        h.key_press_modifiers(Modifiers::COMMAND, Key::A);
        h.run_steps(1);
        h.get_by_role_and_label(Role::TextInput, "Time code of the cue").type_text(text);
        h.run_steps(2);
        h.key_press(Key::Enter);
        h.run_steps(3);
        assert_eq!(at(&live), want, "{text}");
    }
    shot(&mut h, "time_code_cue");
    click(&mut h, "Done");
    h.state_mut().as_mut().unwrap().midi_open = true;
    h.run_steps(3);
    click(&mut h, "Let cuelists follow MIDI time code");
    assert!(live.show().timecode);
    wait("the cue", || {
        song(10);
        live.cues_on().contains(&ids[1])
    });
    h.run_steps(2);
    assert!(h.query_by_label_contains("receiving 1:02:03").is_some());
    shot(&mut h, "time_code");
}

/// Pictures of the cuelist and the MIDI window, as above.
#[test]
fn draws_midi() {
    let (Ok(dir), Ok(shots)) = (std::env::var("LIGHTKEY_PROJECTS"), std::env::var("LICHTWERK_SHOTS")) else { return };
    let path = std::fs::read_dir(dir).unwrap().flatten().map(|f| f.path()).find(|p| p.to_string_lossy().contains("Demo Project")).unwrap();
    let (mut h, live) = harness(crate::app::load(&path).unwrap().0);
    let midi = h.state().as_ref().unwrap().midi();
    live.apply(lichtwerk_live::Command::Page { page: "Cuelist".into(), fade: None }).unwrap();
    let first = live.show().pages.iter().find(|p| p.name == "Cuelist").unwrap().cuelist[0];
    live.edit("Hold", |s| { s.cues.get_mut(&first).unwrap().hold = Some(4.0); Ok(()) }).unwrap();
    h.run_steps(3);
    click(&mut h, "Start");
    live.settle(Duration::from_millis(1500));
    h.run_steps(3);
    h.render().unwrap().save(format!("{shots}/cuelist.png")).unwrap();
    h.get_by_role_and_label(Role::Slider, "Master").click_secondary();
    h.run_steps(3);
    click(&mut h, "Assign MIDI or key");
    h.render().unwrap().save(format!("{shots}/midi_learn.png")).unwrap();
    [70, 80].iter().for_each(|v| midi.receive("Launch Control", &[0xb0, 7, *v]));
    std::thread::sleep(Duration::from_millis(400));
    h.run_steps(3);
    h.key_press_modifiers(Modifiers::COMMAND | Modifiers::SHIFT, Key::M);
    h.run_steps(3);
    h.get_by_label_contains("Live Triggers for Ableton Live (").click();
    h.run_steps(20);
    h.render().unwrap().save(format!("{shots}/midi_window.png")).unwrap();
    h.key_press_modifiers(Modifiers::COMMAND | Modifiers::SHIFT, Key::M);
    h.run_steps(2);
    click(&mut h, "Edit page");
    click(&mut h, "001 Intro");
    h.render().unwrap().save(format!("{shots}/cuelist_edit.png")).unwrap();
}

fn shot(h: &mut Harness<'static, Option<App>>, name: &str) {
    if let Ok(shots) = std::env::var("LICHTWERK_SHOTS") {
        h.render().unwrap().save(format!("{shots}/{name}.png")).unwrap();
    }
}

#[test]
fn patch_lights_from_nothing() {
    let (mut h, live) = harness(Show::default());
    click(&mut h, "Add lights");
    click(&mut h, "LED PAR");
    shot(&mut h, "patch_add");
    h.get_by_label("Channels 1 to 3");
    click(&mut h, "Add light");
    click(&mut h, "Moving head");
    // Behind the first light, by itself.
    h.get_by_label("Channels 4 to 10");
    click(&mut h, "Add light");
    let show = live.show();
    assert_eq!(show.fixtures.iter().map(|f| (f.name.as_str(), f.address)).collect::<Vec<_>>(), [("LP1", 0), ("MH1", 3)]);
    assert!(show.patch_problems().is_empty());

    // Drag it to the right; the other one stays.
    let place = |n: usize| live.show().fixtures[n].placement.clone().map(|p| (p.x, p.y)).unwrap();
    let (first, before) = (place(0), place(1));
    let from = h.get_by_role_and_label(Role::Button, "MH1").rect().center();
    drag(&mut h, from, from + vec2(90.0, 0.0));
    let after = place(1);
    assert!(after.0 > before.0 && after.1 == before.1 && after.0 % 5.0 == 0.0, "{before:?} {after:?}");
    assert_eq!(place(0), first);
    h.key_press(Key::ArrowUp);
    h.run_steps(3);
    assert_eq!(place(1), (after.0, after.1 + 5.0));
    shot(&mut h, "patch_light");

    // One undo step each.
    live.undo(false).unwrap();
    live.undo(false).unwrap();
    assert_eq!(place(1), before);
    h.run_steps(3);
    h.key_press(Key::Delete);
    h.run_steps(3);
    assert_eq!(live.show().fixtures.len(), 1);
    live.undo(false).unwrap();
    h.run_steps(3);

    // The new light can be used straight away.
    click(&mut h, "Design");
    click(&mut h, "LP1");
    h.get_by_role_and_label(Role::Slider, "Dimmer").click();
    h.run_steps(3);
    let id = live.show().fixtures[0].id;
    wait("light", || live.read(|e| e.resolved()[&id][0].get(&Prop::Dimmer).and_then(Value::num)).is_some_and(|v| (v - 0.5).abs() < 0.05));
}

#[test]
fn describe_a_light_type() {
    let (mut h, live) = harness(small());
    click(&mut h, "Patch");
    click(&mut h, "Describe your own");
    click(&mut h, "Add channel");
    click(&mut h, "Add channel");
    click(&mut h, "Use this light");
    h.get_by_label("Give the light type a name");
    h.get_by_role_and_label(Role::TextInput, "Light type name").type_text("Old Lamp");
    h.run_steps(3);
    shot(&mut h, "patch_own");
    click(&mut h, "Use this light");
    click(&mut h, "Add light");
    let show = live.show();
    let f = show.fixtures.last().unwrap();
    assert_eq!((show.profiles[&f.profile].name.as_str(), show.footprint(f), f.address), ("Old Lamp", 3, 2));
}

#[test]
fn draws_patch() {
    let (Ok(dir), Ok(_)) = (std::env::var("LIGHTKEY_PROJECTS"), std::env::var("LICHTWERK_SHOTS")) else { return };
    let path = std::fs::read_dir(dir).unwrap().flatten().map(|f| f.path()).find(|p| p.to_string_lossy().contains("Demo Project")).unwrap();
    let (mut h, live) = harness(crate::app::load(&path).unwrap().0);
    click(&mut h, "Patch");
    click(&mut h, "MH3");
    shot(&mut h, "patch_demo");
    h.get_by_role_and_label(Role::TextInput, "Find a light type").focus();
    h.run_steps(2);
    h.get_by_role_and_label(Role::TextInput, "Find a light type").type_text("strip");
    h.run_steps(3);
    click(&mut h, "LED strip");
    h.get_by_label("Add light");
    shot(&mut h, "patch_demo_add");
    assert!(live.steps().0.is_none(), "looking around changes nothing");
}

#[test]
fn import_light_types() {
    let (mut h, live) = harness(small());
    let file = |n: &str| std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../ofl/tests/files").join(n);
    let app = |h: &mut Harness<'static, Option<App>>, f: &dyn Fn(&mut App)| {
        f(h.state_mut().as_mut().unwrap());
        h.run_steps(3);
    };
    // Opening one goes straight on to adding that light; the show stays.
    app(&mut h, &|a| a.open(&file("panel.json")));
    h.get_by_label("Added 1 light type");
    let before = live.show().fixtures.len();
    shot(&mut h, "import_one");
    click(&mut h, "Add light");
    assert_eq!(live.show().fixtures.len(), before + 1);
    shot(&mut h, "import_panel");
    app(&mut h, &|a| a.take_types(&[file("panel.json"), file("spot.json"), file("missing.json")]));
    assert_eq!(live.library().types().len(), 2);
    h.get_by_label_contains("Added 1 light type. Could not read missing.json");

    // The maker's file, straight from its website.
    let gdtf = std::env::temp_dir().join(format!("lichtwerk-{}.gdtf", std::process::id()));
    let mut z = zip::ZipWriter::new(std::fs::File::create(&gdtf).unwrap());
    z.start_file("description.xml", zip::write::SimpleFileOptions::default()).unwrap();
    std::io::Write::write_all(&mut z, &std::fs::read(file("beam.xml")).unwrap()).unwrap();
    z.finish().unwrap();
    app(&mut h, &|a| a.open(&gdtf));
    std::fs::remove_file(&gdtf).unwrap();
    h.get_by_label("Added 1 light type");
    shot(&mut h, "import_gdtf");
    click(&mut h, "Add light");
    assert_eq!(live.show().fixtures.len(), before + 2);
    // One from the download does not replace it.
    let maker = live.library().types().iter().find(|p| p.name == "Test Beam 7").unwrap().clone();
    let download = |v| Profile { id: uuid::Builder::from_bytes([v; 16]).with_version(uuid::Version::Sha1).into_uuid(), ..(*maker).clone() };
    assert_eq!(live.library().add(vec![download(1)]), Ok(0));
    live.library().remove(maker.id).unwrap();
    live.library().add(vec![download(1)]).unwrap();
    live.library().add(vec![(*maker).clone()]).unwrap();
    assert_eq!(live.library().types().iter().filter(|p| p.name == "Test Beam 7").map(|p| p.id).collect::<Vec<_>>(), [maker.id]);

    // A whole library stays quick to use.
    let one = live.library().types()[0].clone();
    let many = (0..700).map(|n| Profile { id: Uuid::from_u128(5000 + n), manufacturer: format!("Maker {}", n % 40), name: format!("Light {n}"), ..(*one).clone() }).collect();
    live.library().add(many).unwrap();
    h.run_steps(3);
    let start = Instant::now();
    h.run_steps(20);
    println!("a frame with 700 light types: {:?}", start.elapsed() / 20);
    h.get_by_role_and_label(Role::TextInput, "Find a light type").click();
    h.run_steps(2);
    h.get_by_role_and_label(Role::TextInput, "Find a light type").type_text("maker 7 light 687");
    h.run_steps(3);
    shot(&mut h, "import_find");
    click(&mut h, "Maker 7 Light 687");
    h.get_by_label("Add light");
}

/// Hands out one light, in two halves, to whoever asks.
fn site() -> String {
    use std::io::{Read, Write};
    let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}/", l.local_addr().unwrap());
    std::thread::spawn(move || {
        let file = include_bytes!("../../ofl/tests/files/panel.json");
        for s in l.incoming() {
            let mut s = s.unwrap();
            let _ = s.read(&mut [0; 4096]);
            let _ = write!(s, "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", file.len());
            let _ = s.write_all(&file[..900]);
            std::thread::sleep(Duration::from_millis(1500));
            let _ = s.write_all(&file[900..]);
        }
    });
    url
}

#[test]
fn first_start_offers_lights() {
    let dir = std::env::temp_dir().join(format!("lichtwerk-test-{}", Uuid::new_v4()));
    let settings = dir.join("settings.json");
    let fresh = |show: Show| {
        let (mut h, live) = harness(show);
        let app = h.state_mut().as_mut().unwrap();
        app.download_from(site());
        app.welcome(Some(settings.clone()));
        h.run_steps(3);
        (h, live)
    };
    let offered = |h: &Harness<'static, Option<App>>| h.query_by_label("Welcome to Lichtwerk").is_some();

    let (mut h, live) = fresh(Show::default());
    assert!(offered(&h));
    shot(&mut h, "more_welcome");
    click(&mut h, "Download lights");
    wait("progress", || { h.run_steps(1); h.query_by_label("Downloading lights").is_some() });
    std::thread::sleep(Duration::from_millis(200));
    h.run_steps(2);
    shot(&mut h, "more_progress");
    wait("lights", || { h.run_steps(1); h.query_by_label("Your lights are ready").is_some() });
    shot(&mut h, "more_ready");
    click(&mut h, "Add my lights");
    // The cursor is in the search field already.
    h.input_mut().events.push(eframe::egui::Event::Text("panel".into()));
    h.run_steps(3);
    shot(&mut h, "more_found");
    click(&mut h, "Test Panel");
    h.get_by_label("Add light");
    assert_eq!(live.library().types().len(), 1);
    // Answered for good, also without the lights.
    assert!(!offered(&fresh(Show::default()).0));
    std::fs::remove_dir_all(&dir).unwrap();

    // Someone who opens a show wants to get on with it.
    assert!(!offered(&fresh(small()).0));

    // "Not now" counts too, and the menu still has it.
    let (mut h, _) = fresh(Show::default());
    click(&mut h, "Not now");
    assert!(!offered(&h) && !offered(&fresh(Show::default()).0));
    click(&mut h, "Add lights");
    shot(&mut h, "more_patch");
    click(&mut h, "Get more lights");
    h.get_by_role_and_label(Role::Button, "Download lights");

    // In the background, with word when it is done.
    click(&mut h, "Download lights");
    wait("progress", || { h.run_steps(1); h.query_by_label("Downloading lights").is_some() });
    click(&mut h, "Continue in the background");
    wait("word", || { h.run_steps(1); h.query_by_label("1 lights are ready in the Patch tab").is_some() });

    // No internet.
    h.state_mut().as_mut().unwrap().download_from("http://127.0.0.1:1/".into());
    click(&mut h, "Lights");
    click(&mut h, "Get more lights…");
    click(&mut h, "Download lights");
    wait("trouble", || { h.run_steps(1); h.query_by_label("That didn't work").is_some() });
    shot(&mut h, "more_failed");
    click(&mut h, "Try again");
    std::fs::remove_dir_all(&dir).unwrap();
}

fn stage_show() -> Show {
    let mut s = Show { name: "Band".into(), ..Show::default() };
    for (what, mode, name, count) in [("LED PAR", 7, "Par 1", 8), ("Moving head", 1, "Head 1", 4)] {
        let profile = lichtwerk_core::patch::generic().into_iter().find(|p| p.name == what).unwrap();
        let (universe, address) = s.free_address(128);
        s.add_lights(lichtwerk_core::patch::NewLights { profile, mode, name: name.into(), count, pixels: 1, universe, address }).unwrap();
    }
    s.add_page("Main");
    s
}

fn preset(live: &lichtwerk_live::Live, name: &str) -> Preset {
    live.show().presets.values().find(|p| p.name == name).cloned().unwrap_or_else(|| panic!("no preset {name}"))
}

fn type_in(h: &mut Harness<'static, Option<App>>, role: Role, label: &str, text: &str) {
    h.get_by_role_and_label(role, label).click();
    h.run_steps(3);
    h.key_press_modifiers(Modifiers::COMMAND, Key::A);
    h.run_steps(1);
    let nodes = h.query_all_by_role(Role::TextInput).find(|n| n.is_focused()).or_else(|| h.query_all_by_role(Role::MultilineTextInput).find(|n| n.is_focused())).or_else(|| h.get_all_by_role(Role::SpinButton).find(|n| n.is_focused())).expect("a field with the cursor");
    nodes.type_text(text);
    h.run_steps(2);
    h.key_press(Key::Enter);
    h.run_steps(4);
}

#[test]
fn make_and_change_an_effect() {
    let (mut h, live) = harness(stage_show());
    click(&mut h, "New effect");
    shot(&mut h, "effect_choose");
    click(&mut h, "Rainbow");
    // It runs at once, with the lights on, on all lights that have colours.
    let PresetBody::Look { effects, look } = preset(&live, "Rainbow").body else { panic!() };
    assert_eq!(look.len(), effects[0].lights().len());
    assert_eq!(live.read(|e| e.active_presets().len()), 1);
    let show = live.show();
    let colors = |live: &lichtwerk_live::Live| live.read(|e| show.fixtures[..8].iter().map(|f| format!("{:?}", e.resolved()[&f.id][0].get(&Prop::Color))).collect::<std::collections::BTreeSet<_>>().len());
    wait("a rainbow", || colors(&live) == 8);
    let bright = live.read(|e| crate::stage::lamps(e).iter().filter(|l| l.beams[0].0 > 0.99).count());
    assert_eq!(bright, 12);
    h.run_steps(2);
    shot(&mut h, "effect_rainbow");

    // Order, own name, one undo step each.
    h.get_by_value("Left to right").click();
    h.run_steps(3);
    click(&mut h, "Right to left");
    h.run_steps(3);
    let PresetBody::Look { effects, .. } = preset(&live, "Rainbow").body else { panic!() };
    assert_eq!(effects[0].order.map(|o| o.by), Some(lichtwerk_core::effect::By::RightToLeft));
    type_in(&mut h, Role::TextInput, "Preset name", "Big rainbow");
    preset(&live, "Big rainbow");
    type_in(&mut h, Role::SpinButton, "per round", "2.5");
    let PresetBody::Look { effects, .. } = preset(&live, "Big rainbow").body else { panic!() };
    assert_eq!(effects[0].length, EffectLength::Seconds(2.5));
    click(&mut h, "New button");
    assert_eq!(live.show().cues.len(), 1);
    live.undo(false).unwrap();
    assert_eq!(live.undo(false).unwrap(), "Change preset");
    h.run_steps(3);
    let PresetBody::Look { effects, .. } = preset(&live, "Big rainbow").body else { panic!() };
    assert_eq!(effects[0].length, EffectLength::Seconds(8.0));

    // The new button is shown on its page; the palette leads back.
    let entry = h.get_all_by_role_and_label(Role::Button, "Big rainbow").max_by(|a, b| a.rect().left().total_cmp(&b.rect().left())).unwrap();
    entry.click_secondary();
    h.run_steps(3);
    click(&mut h, "Edit preset");
    // A second effect goes into the same preset.
    click(&mut h, "Add another effect");
    click(&mut h, "Figure eight");
    let PresetBody::Look { effects, .. } = preset(&live, "Big rainbow").body else { panic!() };
    assert_eq!((effects.len(), effects[1].fixtures.len()), (2, 4));
    shot(&mut h, "effect_eight");
    click(&mut h, "Mirror left and right");
    h.run_steps(2);
    let PresetBody::Look { effects, .. } = preset(&live, "Big rainbow").body else { panic!() };
    assert!(matches!(effects[1].shape, EffectShape::Path { mirror_pan: true, .. }));
    click(&mut h, "Delete");
    assert!(live.show().presets.is_empty() && live.show().palette.is_empty());
    assert!(live.read(|e| e.active_presets().is_empty()));
    assert!(h.query_by_label("Add another effect").is_none());
}

#[test]
fn make_a_sequence() {
    let mut s = stage_show();
    let ids: Vec<Uuid> = s.fixtures.iter().map(|f| f.id).collect();
    for (name, rgb) in [("Red", [1.0, 0.0, 0.0]), ("Green", [0.0, 1.0, 0.0]), ("Blue", [0.0, 0.0, 1.0])] {
        let look = ids.iter().map(|id| (*id, FixtureLook { all: [(Prop::Dimmer, Value::Num(1.0)), (Prop::Color, Value::Rgb(rgb))].into(), ..Default::default() })).collect();
        s.add_preset(name, PresetBody::Look { look, effects: vec![] }, None).unwrap();
    }
    let (mut h, live) = harness(s);
    click(&mut h, "New sequence");
    let steps = |live: &lichtwerk_live::Live| {
        let show = live.show();
        let PresetBody::Sequence(q) = preset(live, "New sequence").body else { panic!() };
        (q.steps.iter().map(|s| show.presets[&s.preset].name.clone()).collect::<Vec<_>>().join(" "), q)
    };
    // Presets come from the palette, wherever they are dropped.
    let empty = h.get_by_role_and_label(Role::Button, "Add what is set by hand").rect().left_bottom() + vec2(60.0, 40.0);
    for name in ["Red", "Green"] {
        let from = h.get_by_role_and_label(Role::Button, name).rect().center();
        let to = empty + if name == "Red" { vec2(0.0, 0.0) } else { vec2(0.0, 30.0) };
        drag(&mut h, from, to);
        h.run_steps(3);
    }
    assert_eq!(steps(&live).0, "Red Green");
    let (from, to) = (h.get_by_role_and_label(Role::Button, "Blue").rect().center(), h.get_by_label("Step 1: Red").rect());
    drag(&mut h, from, to.center_top() + vec2(0.0, 3.0));
    h.run_steps(3);
    assert_eq!(steps(&live).0, "Blue Red Green");
    let (a, b) = (h.get_by_label("Step 1: Blue").rect().center(), h.get_by_label("Step 3: Green").rect());
    drag(&mut h, a, b.center_bottom() - vec2(0.0, 3.0));
    h.run_steps(3);
    assert_eq!(steps(&live).0, "Red Green Blue");

    // Own times, options, playing.
    type_in(&mut h, Role::SpinButton, "Hold of step 2", "3");
    let q = steps(&live).1;
    assert_eq!((q.steps[0].hold, q.steps[1].hold), (None, Some(3.0)));
    h.get_by_value("Forwards").click();
    h.run_steps(3);
    click(&mut h, "Forwards and back");
    h.run_steps(2);
    assert!(steps(&live).1.autoreverse);
    click(&mut h, "Play");
    let on = live.read(|e| e.active_presets());
    assert_eq!(live.show().presets[&on[0]].name, "New sequence");
    shot(&mut h, "sequence");
    click(&mut h, "On the beat");
    h.run_steps(2);
    assert_eq!(steps(&live).1.beat_multiplier, Some(1.0));
    shot(&mut h, "sequence_beat");
    h.get_all_by_label("Remove").next().unwrap().click();
    h.run_steps(4);
    assert_eq!(steps(&live).0, "Green Blue");

    // What is set by hand becomes a step.
    let id = live.show().fixtures[0].name.clone();
    live.apply(serde_json::from_value(serde_json::json!({ "do": "set_fixtures", "fixtures": [id], "values": { "dimmer": 0.2 } })).unwrap()).unwrap();
    h.run_steps(2);
    click(&mut h, "Add what is set by hand");
    assert_eq!(steps(&live).0, "Green Blue New sequence 3");
    assert!(live.read(|e| e.overrides.is_empty() && e.active_presets() == on));
    click(&mut h, "Done");
    assert!(h.query_by_label("Add what is set by hand").is_none());
}

#[test]
fn draws_imported_effects() {
    let (Ok(dir), Ok(_)) = (std::env::var("LIGHTKEY_PROJECTS"), std::env::var("LICHTWERK_SHOTS")) else { return };
    let path = std::fs::read_dir(dir).unwrap().flatten().map(|f| f.path()).find(|p| p.to_string_lossy().contains("Demo Project")).unwrap();
    let (mut h, live) = harness(crate::app::load(&path).unwrap().0);
    let all: Vec<Uuid> = live.show().presets.keys().copied().collect();
    for id in &all {
        h.state_mut().as_mut().unwrap().edit_preset(*id);
        h.run_steps(3);
    }
    let show = live.show();
    for (i, name) in ["Confetti", "White Chase", "Fast Movement"].iter().enumerate() {
        let Some(id) = show.presets.iter().find(|p| p.1.name == *name).map(|p| *p.0) else { continue };
        h.state_mut().as_mut().unwrap().edit_preset(id);
        h.run_steps(3);
        shot(&mut h, &format!("imported_{i}"));
    }
    assert!(live.steps().0.is_none(), "looking at presets changes nothing");
}

#[test]
fn choose_gobos_and_prisms() {
    let import = |f: &[u8]| lichtwerk_ofl::import(f, None).unwrap();
    let mut s = Show::default();
    for (name, profile, address) in [("Turner 1", import(include_bytes!("../../ofl/tests/files/turner.json")), 0), ("Spot 1", import(include_bytes!("../../ofl/tests/files/spot.json")), 100)] {
        s.add_lights(lichtwerk_core::patch::NewLights { profile, mode: 0, name: name.into(), count: 1, pixels: 1, universe: 1, address }).unwrap();
    }
    let ids: Vec<Uuid> = s.fixtures.iter().map(|f| f.id).collect();
    let (mut h, live) = harness(s);
    let hand = |id: Uuid, k: &str| live.read(|e| e.overrides.get(&id).and_then(|l| l.all.get(&Prop::from(k.to_string())).cloned()));
    let state = |s: &str| Some(Value::State(s.into()));
    click(&mut h, "Turner 1");
    // Nothing turns while the wheel is open.
    click(&mut h, "2 Star");
    assert_eq!(hand(ids[0], "gobo2"), state("2 Star"));
    click(&mut h, "3-facet");
    assert_eq!(hand(ids[0], "prismType1"), state("3-facet"));
    wait("the gobo", || live.read(|e| crate::stage::lamps(e)[0].gobo.is_some()));
    h.run_steps(3);
    let spins: Vec<_> = h.get_all_by_role_and_label(Role::Slider, "Turns per second").map(|n| n.rect()).collect();
    assert_eq!(spins.len(), 2, "one for the gobo, one for the prism");
    let r = spins[0];
    drag(&mut h, r.center(), r.right_center() - vec2(12.0, 0.0));
    h.run_steps(3);
    assert_eq!(hand(ids[0], "goboRotationMode2"), state("rotatingCW"));
    shot(&mut h, "gobo_turner");

    // Two lights with different gobos: each takes what it has.
    h.get_by_label("Spot 1").click_modifiers(Modifiers::SHIFT);
    h.run_steps(3);
    click(&mut h, "Gobo 3");
    assert_eq!((hand(ids[0], "gobo1"), hand(ids[1], "gobo1")), (None, state("Gobo 3")));
    click(&mut h, "Gobo 2");
    assert_eq!((hand(ids[0], "gobo1"), hand(ids[1], "gobo1")), (state("Gobo 2"), state("Gobo 3")));
    shot(&mut h, "gobo_two");
}

#[test]
fn draws_gobos() {
    let (Ok(dir), Ok(_)) = (std::env::var("LIGHTKEY_PROJECTS"), std::env::var("LICHTWERK_SHOTS")) else { return };
    let path = std::fs::read_dir(dir).unwrap().flatten().map(|f| f.path()).find(|p| p.to_string_lossy().contains("Demo Project")).unwrap();
    let (mut h, live) = harness(crate::app::load(&path).unwrap().0);
    let f = live.show().fixtures.iter().filter(|f| f.name.starts_with("MH")).map(|f| f.name.clone()).collect::<Vec<_>>();
    let gobos = ["builtin.symbol_40_heart2", "builtin.spiral_50", "builtin.flower_60", "builtin.circles_50_biohazard", "builtin.triangle_nested", "builtin.beams_08_circle"];
    for (f, g) in f.iter().zip(gobos) {
        live.apply(serde_json::from_value(serde_json::json!({ "do": "set_fixtures", "fixtures": [f], "values": { "dimmer": 1, "color": "#ffc040", "gobo": g } })).unwrap()).unwrap();
    }
    click(&mut h, "MH1");
    live.settle(Duration::from_millis(100));
    h.run_steps(3);
    shot(&mut h, "gobo_demo");
}

/// Where a place on the plan is on screen, going by the two lights of `small`.
fn on_screen(h: &Harness<'static, Option<App>>, x: f64, y: f64) -> Pos2 {
    let light = |n: &str| h.get_by_role_and_label(Role::Button, n).rect().center();
    let (a, b) = (light("L10"), light("L11"));
    let k = (b.x - a.x) / 50.0;
    Pos2::new(a.x + x as f32 * k, a.y - y as f32 * k)
}

#[test]
fn build_a_stage() {
    use lichtwerk_core::stage::Thing;
    let (mut h, live) = harness(small());
    click(&mut h, "Patch");
    click(&mut h, "Add to the stage");
    click(&mut h, "Riser");
    let riser = || live.show().stage[0].clone();
    assert_eq!((riser().kind, riser().name.as_str(), riser().x, riser().y), (Thing::Riser, "Riser", 25.0, 0.0));
    type_in(&mut h, Role::TextInput, "Thing name", "Drum riser");
    assert_eq!(riser().name, "Drum riser");

    // Move it, next to the lights that are in front of it.
    let (from, to) = (on_screen(&h, 25.0, 10.0), on_screen(&h, 45.0, 40.0));
    drag(&mut h, from, to);
    assert_eq!((riser().x, riser().y), (45.0, 30.0));
    // Pull the bottom right corner; the top left one stays.
    let o = riser();
    let (c, fixed) = (o.corners()[1], o.corners()[3]);
    let (from, to) = (on_screen(&h, c.0, c.1), on_screen(&h, c.0 + 20.0, c.1 - 10.0));
    drag(&mut h, from, to);
    let o = riser();
    assert_eq!((o.size.0 % 5.0, o.size.1 % 5.0, o.size.0 > 80.0, o.size.1 > 50.0), (0.0, 0.0, true, true), "{o:?}");
    assert!((o.corners()[3].0 - fixed.0).abs() < 1e-6 && (o.corners()[3].1 - fixed.1).abs() < 1e-6);
    click(&mut h, "Turn left");
    assert_eq!(riser().rotation_deg, 15.0);
    h.key_press(Key::ArrowUp);
    h.run_steps(3);
    assert_eq!(riser().y, o.y + 5.0);
    shot(&mut h, "stage_riser");
    // Colors of its own, and back to the usual ones.
    assert!(h.query_by_label("Usual colours").is_none());
    let mut red = riser();
    (red.color, red.fill) = (Some([255, 180, 120, 255]), Some([150, 40, 40, 200]));
    live.edit("Change the stage", |s| s.set_object(red)).unwrap();
    h.run_steps(3);
    shot(&mut h, "stage_colors");
    click(&mut h, "Usual colours");
    assert_eq!((riser().color, riser().fill), (None, None));
    let undone = |n: usize| (0..n).for_each(|_| { live.undo(false).unwrap(); });
    undone(4);
    h.run_steps(3);
    assert_eq!(riser(), o);

    // Lights lie on top, so they can still be picked, and moved.
    click(&mut h, "L11");
    h.get_by_role_and_label(Role::TextInput, "Light name");
    h.key_press(Key::Escape);
    h.run_steps(3);

    // The ends of a truss go where they are pulled.
    click(&mut h, "Add to the stage");
    click(&mut h, "Truss");
    let truss = || live.show().stage.iter().find(|o| o.kind == Thing::Truss).cloned().unwrap();
    let start = truss().place((-0.5, 0.0));
    let end = truss().place((0.5, 0.0));
    let (from, to) = (on_screen(&h, end.0, end.1), on_screen(&h, end.0, end.1 + 40.0));
    drag(&mut h, from, to);
    let (a, b) = (truss().place((-0.5, 0.0)), truss().place((0.5, 0.0)));
    assert!((a.0 - start.0).abs() < 1e-6 && (b.1 - end.1 - 40.0).abs() < 1e-6, "{a:?} {b:?}");
    h.key_press(Key::Delete);
    h.run_steps(3);
    assert_eq!(live.show().stage.len(), 1);

    // The list picks things too, even those below others.
    click(&mut h, "Drum riser");
    h.get_by_role_and_label(Role::TextInput, "Thing name");
    h.key_press(Key::Escape);
    h.run_steps(3);

    click(&mut h, "Add to the stage");
    click(&mut h, "Text");
    type_in(&mut h, Role::MultilineTextInput, "Words", "Bar");
    h.key_press(Key::Escape);
    h.run_steps(3);
    let text = live.show().stage.last().cloned().unwrap();
    assert_eq!((text.kind, text.name.as_str()), (Thing::Text, "Bar"));

    // On the live page a click on the stage changes nothing.
    let steps = live.steps();
    click(&mut h, "Live");
    let at = on_screen(&h, 60.0, 30.0);
    drag(&mut h, at, at + vec2(60.0, 60.0));
    assert_eq!(live.steps(), steps);
}

/// Everything there is, around some lights.
#[test]
fn draws_a_stage() {
    use lichtwerk_core::stage::Thing::*;
    let mut s = stage_show();
    let (x0, x1) = s.fixtures.iter().filter_map(|f| f.placement.as_ref()).fold((f64::MAX, f64::MIN), |r, p| (r.0.min(p.x), r.1.max(p.x)));
    let c = (x0 + x1) / 2.0;
    for f in &mut s.fixtures {
        f.placement.as_mut().unwrap().y += 60.0;
    }
    for (kind, x, y) in [(Stage, 0.0, 10.0), (Riser, 0.0, 25.0), (Drums, 0.0, 25.0), (Curtain, 0.0, 80.0), (Truss, 0.0, 60.0), (Screen, 0.0, 72.0), (Audience, 0.0, -90.0),
        (Person, 0.0, -25.0), (Person, -50.0, -15.0), (Keyboard, 65.0, 10.0), (Speaker, -115.0, -45.0), (Speaker, 115.0, -45.0), (Desk, 0.0, -130.0), (Table, 90.0, -10.0), (Round, -90.0, 20.0), (Box, -90.0, -15.0), (Text, -70.0, 45.0)] {
        s.add_object(kind, "", Some((c + x, y))).unwrap();
    }
    let (mut h, _) = harness(s);
    shot(&mut h, "stage_live");
    click(&mut h, "Patch");
    shot(&mut h, "stage_patch");
}

#[test]
fn pictures_are_checked_and_made_small() {
    assert!(crate::things::picture(vec![1, 2, 3]).is_err());
    let mut noise = image::RgbImage::new(2600, 1300);
    let mut n = 1u32;
    noise.pixels_mut().for_each(|p| { n = n.wrapping_mul(1664525).wrapping_add(1013904223); p.0 = n.to_le_bytes()[1..].try_into().unwrap(); });
    let mut png = std::io::Cursor::new(vec![]);
    noise.write_to(&mut png, image::ImageFormat::Png).unwrap();
    let (small, w, h) = crate::things::picture(png.into_inner()).unwrap();
    assert_eq!((w, h), (1600.0, 800.0));
    assert!(small.starts_with(&[0xff, 0xd8]));
}

fn double_click(h: &mut Harness<'static, Option<App>>, at: Pos2) {
    // Time runs in large steps here.
    h.ctx.options_mut(|o| o.input_options.max_double_click_delay = 1.5);
    h.hover_at(at);
    h.run_steps(20);
    for _ in 0..2 {
        h.drag_at(at);
        h.drop_at(at);
    }
    h.run_steps(8);
}

#[test]
fn draw_a_curve_and_a_path() {
    use lichtwerk_core::motion::{Curve, Path, PathKind};
    let (mut h, live) = harness(stage_show());
    click(&mut h, "New effect");
    click(&mut h, "My own curve");
    let shape = |n: usize| {
        let show = live.show();
        let p = show.presets.values().next().unwrap();
        let PresetBody::Look { effects, .. } = &p.body else { panic!() };
        effects[n].shape.clone()
    };
    let curve = || match shape(0) { EffectShape::Level { curve, .. } => curve, _ => panic!() };
    let path = || match shape(1) { EffectShape::Path { path, .. } => path, _ => panic!() };
    let spot = |h: &Harness<'static, Option<App>>, n: &str| h.get_by_label(n).rect().center();
    let start = curve();
    shot(&mut h, "draw_curve");
    // A point goes where it is dragged, as one step to undo.
    let steps = live.steps();
    let (a, b) = (spot(&h, "Curve, point 2"), spot(&h, "Curve, point 3"));
    drag(&mut h, a, a + vec2(15.0, 30.0));
    let c = curve();
    assert!(c.points[1].0 > 0.25 && c.points[1].1 < 1.0 && c.points[2] == start.points[2], "{c:?}");
    live.undo(false).unwrap();
    assert_eq!((curve(), live.steps().0), (start.clone(), steps.0));
    h.run_steps(3);
    // The line gives a new one.
    let mid = a + (b - a) / 2.0;
    drag(&mut h, mid, mid + vec2(0.0, -20.0));
    let c = curve();
    assert_eq!((c.points.len(), c.curved.len()), (6, 5));
    assert!(c.points[2].0 > 0.25 && c.points[2].0 < 0.5 && c.points[2].1 > 0.65, "{c:?}");
    let at = spot(&h, "Curve, point 3");
    double_click(&mut h, at);
    assert_eq!(curve().points, start.points);
    double_click(&mut h, mid);
    assert_eq!(curve().curved, [false, true, false, false]);
    click(&mut h, "Ready-made");
    click(&mut h, "Short flash");
    assert_eq!(curve(), Curve::shape("flash").unwrap());

    click(&mut h, "Add another effect");
    click(&mut h, "My own path");
    let start = path();
    let at = spot(&h, "Path, point 2");
    drag(&mut h, at, at + vec2(30.0, 0.0));
    assert!(path().points[1].0 > start.points[1].0 && path().points[1].1 == start.points[1].1, "{:?}", path());
    let on = {
        let (p, i) = (path(), 1);
        let (a, b) = (spot(&h, "Path, point 2"), spot(&h, "Path, point 3"));
        let k = (b.x - a.x) as f64 / (p.points[2].0 - p.points[i].0);
        let n = 400;
        let q = (0..n).map(|i| p.at(i as f64 / n as f64).unwrap())
            .min_by(|x, y| { let d = |q: &(f64, f64)| (q.0 - (p.points[1].0 + p.points[2].0) / 2.0).abs() + if q.1 < 38.0 { 99.0 } else { 0.0 }; d(x).total_cmp(&d(y)) }).unwrap();
        Pos2::new(a.x + ((q.0 - p.points[1].0) * k) as f32, a.y - ((q.1 - p.points[1].1) * k) as f32)
    };
    drag(&mut h, on, on + vec2(20.0, -20.0));
    assert_eq!(path().points.len(), 5);
    shot(&mut h, "draw_path");
    h.get_by_value("Smooth curves").click();
    h.run_steps(3);
    click(&mut h, "Straight lines");
    assert_eq!(path().kind, PathKind::Line);
    click(&mut h, "Ready-made");
    click(&mut h, "Star");
    assert_eq!(path().points.len(), Path::shape("star").unwrap().points.len());
    shot(&mut h, "draw_star");
}

#[test]
fn choose_how_a_cue_fades() {
    use lichtwerk_core::motion::Curve;
    let (mut h, live) = harness(small());
    let cue = || live.show().cues[&Uuid::from_u128(30)].clone();
    click(&mut h, "Edit page");
    click(&mut h, "Half");
    let out = h.get_by_label("How it fades out").rect();
    assert!(out.right() < 1120.0, "not cut off");
    click(&mut h, "How it fades in");
    shot(&mut h, "fade_open");
    click(&mut h, "Slow start");
    assert_eq!((cue().fade_in_curve, cue().fade_out_curve), (Curve::fade("slow_start"), None));
    // The list stays open to draw on; the ends of a fade stay.
    let at = h.get_by_label("Fade, point 3").rect().center();
    drag(&mut h, at, at - vec2(0.0, 30.0));
    let drawn = cue().fade_in_curve.unwrap();
    assert!(drawn.points[2].1 > 0.3, "{drawn:?}");
    let at = h.get_by_label("Fade, point 1").rect().center();
    drag(&mut h, at, at - vec2(0.0, 50.0));
    assert_eq!(cue().fade_in_curve, Some(drawn));
    click(&mut h, "Straight");
    assert_eq!(cue().fade_in_curve, None);
    h.key_press(Key::Escape);
    h.run_steps(3);
    assert!(h.query_by_label("Slow start").is_none());
}

#[test]
fn follow_ableton_link() {
    /// Says the same as a music program at 128 bpm would, without a network.
    struct Song(bool);
    impl lichtwerk_live::BeatSource for Song {
        fn enable(&mut self, on: bool) { self.0 = on; }
        fn peers(&self) -> usize { self.0 as usize }
        fn beat(&mut self) -> (f64, f64) { (128.0, 1.0) }
        fn offer(&mut self, _: f64, _: f64) {}
    }
    let (mut h, live) = harness(small());
    live.share_beat(Box::new(Song(false)));
    live.edit("", |s| { s.midi_clock = true; Ok(()) }).unwrap();
    click(&mut h, "Connections");
    click(&mut h, "Follow Ableton Link");
    assert!(live.show().link && !live.show().midi_clock);
    wait("the song", || live.link_peers() == Some(1) && live.read(|e| e.bpm) == 128.0);
    h.run_steps(3);
    assert!(h.query_by_label("Connected to 1 program at 128 bpm.").is_some());
    shot(&mut h, "link");
    click(&mut h, "Tap tempo");
    assert_eq!(live.read(|e| e.bpm), 128.0);
    click(&mut h, "Follow Ableton Link");
    assert!(!live.show().link);
}

#[test]
fn open_a_stage_plan() {
    let (mut h, live) = harness(small());
    let plan = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../ofl/tests/files/stage.mvr");
    // For the library only its light types count; the show stays.
    h.state_mut().as_mut().unwrap().take_types(&[plan.clone()]);
    h.run_steps(3);
    assert_eq!((live.show().name.as_str(), live.library().types().len()), ("Small", 2));
    h.state_mut().as_mut().unwrap().open(&plan);
    h.run_steps(3);
    let show = live.show();
    assert_eq!((show.name.as_str(), show.fixtures.len(), show.stage.len()), ("stage", 6, 3));
    shot(&mut h, "mvr");
}

#[test]
fn change_the_type_of_lights() {
    let (mut h, live) = harness(small());
    click(&mut h, "Patch");
    click(&mut h, "L10");
    click(&mut h, "Select all 2");
    click(&mut h, "Change type");
    h.get_by_label_contains("Pick the new type on the left");
    // Looking at one and leaving changes nothing.
    click(&mut h, "LED PAR");
    click(&mut h, "Cancel");
    assert!(live.steps().0.is_none());
    click(&mut h, "Change type");
    h.get_by_role_and_label(Role::TextInput, "Find a light type").focus();
    h.run_steps(2);
    h.get_by_role_and_label(Role::TextInput, "Find a light type").type_text("moving");
    h.run_steps(3);
    click(&mut h, "Moving head");
    shot(&mut h, "swap");
    h.get_by_label_contains("1 light gets a new address");
    click(&mut h, "Change");
    let show = live.show();
    assert!(show.fixtures.iter().all(|f| show.profiles[&f.profile].name == "Moving head"));
    assert!(show.patch_problems().is_empty());
    assert_eq!(show.fixtures.iter().map(|f| f.placement.as_ref().unwrap().x).collect::<Vec<_>>(), [0.0, 50.0]);
    shot(&mut h, "swapped");
    live.undo(false).unwrap();
    assert_eq!(live.show().fixtures, small().fixtures);
}

#[test]
fn shake_a_gobo_and_spin_the_wheels() {
    let profile = lichtwerk_ofl::import(include_bytes!("../../ofl/tests/files/shaker.json"), None).unwrap();
    let mut s = Show::default();
    let id = s.add_lights(lichtwerk_core::patch::NewLights { profile, mode: 0, name: "Spot".into(), count: 1, pixels: 1, universe: 1, address: 0 }).unwrap()[0];
    let (mut h, live) = harness(s);
    let hand = |k: &str| live.read(|e| e.overrides.get(&id).and_then(|l| l.all.get(&Prop::from(k.to_string())).cloned()));
    let state = |s: &str| Some(Value::State(s.into()));
    click(&mut h, "Spot");
    let slide = |h: &mut Harness<'static, Option<App>>, name: &str| {
        let r = h.get_all_by_role_and_label(Role::Slider, name).next().unwrap().rect();
        drag(h, r.center(), r.right_center() - vec2(12.0, 0.0));
        h.run_steps(3);
    };
    slide(&mut h, "Colour wheel turns per second");
    assert_eq!(hand("colorWheel1"), state("rainbowCW"));
    click(&mut h, "2 Star");
    wait("the gobo", || live.read(|e| crate::stage::lamps(e)[0].gobo.is_some()));
    h.run_steps(3);
    slide(&mut h, "Shakes per second");
    assert_eq!(hand("goboShakeMode1"), state("shaking"));
    shot(&mut h, "shake");
    slide(&mut h, "Whole wheel spin");
    assert_eq!(hand("gobo1"), state("cycleCW"));
    shot(&mut h, "wheel_spin");
}

#[test]
fn sliders_on_the_page() {
    use lichtwerk_core::Modifier;
    let (mut h, live) = harness(small());
    let sliders = || live.show().cues[&Uuid::from_u128(30)].modifiers.values.clone();
    click(&mut h, "Edit page");
    click(&mut h, "Half");
    h.get_by_label("Add slider").scroll_to_me();
    h.run_steps(30);
    click(&mut h, "Add slider");
    shot(&mut h, "add_slider");
    click(&mut h, "Hue");
    h.key_press(Key::Escape);
    h.run_steps(3);
    click(&mut h, "Done");
    assert_eq!(sliders(), [(Modifier::Hue, 0.0)].into());
    live.edit("x", |s| {
        s.cues.get_mut(&Uuid::from_u128(30)).unwrap().modifiers.values.insert(Modifier::Dimmer, 1.0);
        Ok(())
    }).unwrap();
    h.run_steps(3);
    // The slider carries the name of the cue as well.
    h.get_by_role_and_label(Role::Button, "Half").click();
    h.run_steps(3);
    wait("cue", || level(&live, 10) == 0.5);
    let bar = h.get_by_role_and_label(Role::Slider, "Dimmer of Half").rect();
    let end = Pos2::new(bar.right() - 2.0, bar.center().y);
    drag(&mut h, bar.center(), end);
    wait("brighter", || level(&live, 10) == 1.0);
    shot(&mut h, "sliders");
    // The number leads back.
    click(&mut h, "200 %");
    wait("back", || level(&live, 10) == 0.5);
    // One that another program moved shows up as long as it does something.
    let of = live.show().cues[&Uuid::from_u128(30)].modifiers.id;
    live.apply(lichtwerk_live::Command::Modify { of, modifier: Modifier::Speed, value: Some(1.5) }).unwrap();
    h.run_steps(3);
    click(&mut h, "1.50×");
    h.run_steps(3);
    assert!(h.query_by_label("1.00×").is_none());
}

#[test]
fn try_out_without_the_lights() {
    let (mut h, live) = harness(small());
    click(&mut h, "Try out");
    assert!(live.is_blind());
    click(&mut h, "Half");
    wait("cue", || level(&live, 10) == 0.5);
    shot(&mut h, "blind");
    click(&mut h, "Drop changes");
    assert!(!live.is_blind());
    wait("dropped", || level(&live, 10) == 0.0);
}

/// Two cues in a list, for the two lights of the small show.
fn listed() -> (Show, [Uuid; 2]) {
    let mut s = small();
    let looks: Vec<Uuid> = s.cues[&Uuid::from_u128(30)].presets.iter().chain(&s.cues[&Uuid::from_u128(31)].presets).copied().collect();
    let ids = [0, 1].map(|i| s.add_to_cuelist(0, None, ["Intro", "Verse"][i], vec![looks[i]]).unwrap());
    for id in ids {
        let c = s.cues.get_mut(&id).unwrap();
        (c.fade_in, c.fade_out) = (0.0, 0.0);
    }
    (s, ids)
}

#[test]
fn crossfade_by_hand() {
    let (s, ids) = listed();
    let (mut h, live) = harness(s);
    let on = || live.read(|e| e.active_cues());
    click(&mut h, "Start");
    wait("the first cue", || level(&live, 10) == 0.5);
    let slider = |h: &Harness<'static, Option<App>>| h.get_by_role_and_label(Role::Slider, "Crossfade").rect();
    let r = slider(&h);
    // A click alone does nothing.
    h.get_by_role_and_label(Role::Slider, "Crossfade").click();
    h.run_steps(3);
    assert_eq!((on(), live.crossfader()), (vec![ids[0]], 0.0));
    let from = Pos2::new(r.left() + 20.0, r.center().y);
    let half = (r.width() - 40.0) / 2.0;
    drag(&mut h, from, from + vec2(half, 0.0));
    let at = live.crossfader();
    assert!((0.3..0.7).contains(&at), "{at}");
    wait("half way", || (level(&live, 10) - 0.5 * (1.0 - at)).abs() < 0.01);
    shot(&mut h, "crossfade");
    // Far beyond the end: it is over, and does not begin again.
    drag(&mut h, from + vec2(half, 0.0), from + vec2(half * 4.0, 0.0));
    assert_eq!((on(), live.crossfader()), (vec![ids[1]], 1.0));
    wait("the first is out", || level(&live, 10) == 0.0);
}

#[test]
fn keys_for_cues() {
    let (mut h, live) = harness(small());
    let on = |n: u128| live.read(|e| e.active_cues().contains(&Uuid::from_u128(n)));
    let assign = |h: &mut Harness<'static, Option<App>>, role: Role, what: &str, m: Modifiers, key: Key| {
        h.get_by_role_and_label(role, what).click_secondary();
        h.run_steps(3);
        click(h, "Assign MIDI or key");
        h.key_press_modifiers(m, key);
        h.run_steps(4);
    };
    assign(&mut h, Role::Button, "Half", Modifiers::NONE, Key::T);
    assert!(h.query_by_label("Cancel").is_none());
    assert_eq!(live.show().keys[0].key, "T");
    assert!(live.read(|e| e.active_cues().is_empty()), "assigning is not using");
    let tempo = live.read(|e| e.bpm);
    for want in [true, false] {
        h.key_press(Key::T);
        h.run_steps(3);
        assert_eq!(on(30), want);
    }
    assert_eq!(live.read(|e| e.bpm), tempo, "the show's key comes before our own");
    // With Shift it is another key.
    h.key_press_modifiers(Modifiers::SHIFT, Key::T);
    h.run_steps(3);
    assert!(!on(30));

    // On while held.
    live.edit("x", |s| { s.keys[0].action = midi::Action::Cue { cue: Uuid::from_u128(30), how: midi::How::Hold }; Ok(()) }).unwrap();
    h.run_steps(2);
    h.key_down(Key::T);
    h.run_steps(5);
    assert!(on(30));
    h.key_up(Key::T);
    h.run_steps(3);
    assert!(!on(30));

    // Typing a name is not playing.
    click(&mut h, "Edit page");
    click(&mut h, "New page");
    h.run_steps(3);
    let field = h.get_all_by_role(Role::TextInput).next().unwrap();
    field.click();
    h.run_steps(3);
    h.key_down(Key::T);
    h.run_steps(3);
    assert!(!on(30));
    h.key_up(Key::T);
    h.key_press(Key::Escape);
    h.run_steps(3);
    live.undo(false).unwrap();

    // Some keys are taken.
    h.run_steps(3);
    click(&mut h, "Done");
    assign(&mut h, Role::Button, "Half", Modifiers::NONE, Key::Delete);
    assert!(h.query_by_label("Cancel").is_some());
    click(&mut h, "Cancel");
    h.key_press_modifiers(Modifiers::COMMAND | Modifiers::SHIFT, Key::M);
    h.run_steps(3);
    shot(&mut h, "keys");
    click(&mut h, "Remove key T");
    assert!(live.show().keys.is_empty());
}

#[test]
fn go_on_after_a_restart() {
    let dir = std::env::temp_dir().join(format!("lichtwerk-test-{}", Uuid::new_v4()));
    std::fs::create_dir_all(&dir).unwrap();
    let (file, book) = (dir.join("club.json"), dir.join("last.json"));
    let mut s = small();
    s.cues.get_mut(&Uuid::from_u128(31)).unwrap().startup = true;
    std::fs::write(&file, serde_json::to_vec(&s).unwrap()).unwrap();
    let start = |open: bool| {
        let (mut h, live) = harness(Show::default());
        let app = h.state_mut().as_mut().unwrap();
        app.remember(Some(book.clone()));
        if open {
            app.open(&file);
        }
        h.run_steps(3);
        (h, live)
    };
    let on = |live: &lichtwerk_live::Live, n: u128| live.read(|e| e.active_cues().contains(&Uuid::from_u128(n)));
    let bar = |h: &Harness<'static, Option<App>>| h.query_by_label("Bring it back").is_some();

    let (mut h, live) = start(true);
    assert!(on(&live, 31) && !bar(&h), "the first time only the startup cue");
    live.apply(lichtwerk_live::Command::Activate { cue: "Half".into(), fade: None }).unwrap();
    live.apply(lichtwerk_live::Command::Master { level: 0.6 }).unwrap();
    h.state_mut().as_mut().unwrap().quit();

    let (mut h, live) = start(false);
    click(&mut h, "Open club again");
    assert!(on(&live, 31) && !on(&live, 30), "nothing comes back unasked");
    shot(&mut h, "last_time");
    click(&mut h, "Bring it back");
    assert!(on(&live, 30) && live.read(|e| e.master) == 0.6 && !bar(&h));
    h.state_mut().as_mut().unwrap().quit();

    let (mut h, live) = start(true);
    click(&mut h, "Always");
    assert!(on(&live, 30));
    h.state_mut().as_mut().unwrap().quit();
    let (mut h, live) = start(true);
    assert!(on(&live, 30) && !bar(&h));
    h.state_mut().as_mut().unwrap().quit();

    // A damaged file is as good as none.
    std::fs::write(&book, "{").unwrap();
    let (h, live) = start(true);
    assert!(!on(&live, 30) && !bar(&h));
    drop(h);
    std::fs::remove_dir_all(&dir).unwrap();
}

/// Five colour lights in a row and a strip below.
fn row() -> (Show, Vec<Uuid>) {
    let mut s = Show { name: "Row".into(), ..Show::default() };
    let lib = patch::generic();
    let rgb = lib.iter().find(|p| !p.per_pixel && p.modes[0].channels.iter().any(|c| c.function == Function::Color("Red".into()))).unwrap();
    let mut ids = s.add_lights(patch::NewLights { profile: rgb.clone(), mode: 0, name: "P1".into(), count: 5, pixels: 1, universe: 1, address: 0 }).unwrap();
    let strip = lib.iter().find(|p| p.per_pixel).unwrap();
    ids.extend(s.add_lights(patch::NewLights { profile: strip.clone(), mode: 0, name: "Strip".into(), count: 1, pixels: 8, universe: 1, address: 100 }).unwrap());
    for (i, f) in s.fixtures.iter_mut().enumerate() {
        f.name = if i < 5 { format!("P{}", i + 1) } else { "Strip".into() };
        let p = f.placement.as_mut().unwrap();
        (p.x, p.y) = if i < 5 { (i as f64 * 30.0, 40.0) } else { (60.0, 0.0) };
    }
    (s, ids)
}

#[test]
fn groups_and_quick_selection() {
    let (s, ids) = row();
    let (mut h, live) = harness(s);
    let sorted = |mut v: Vec<Uuid>| { v.sort(); v };
    let on = || sorted(live.selected());
    click(&mut h, "P1");
    h.key_press_modifiers(Modifiers::COMMAND | Modifiers::SHIFT, Key::A);
    h.run_steps(3);
    assert_eq!(on(), sorted(ids[..5].to_vec()), "all of one type");
    click(&mut h, "P1");
    h.key_press_modifiers(Modifiers::SHIFT, Key::ArrowRight);
    h.run_steps(3);
    assert_eq!(on(), sorted(ids[..2].to_vec()));
    h.key_press_modifiers(Modifiers::COMMAND, Key::G);
    h.run_steps(3);
    assert_eq!(live.show().groups[0].name, "P");
    // A click takes the whole group, the arrow goes on from its end.
    click(&mut h, "P4");
    assert_eq!(on(), [ids[3]]);
    std::thread::sleep(Duration::from_millis(350));
    click(&mut h, "P2");
    assert_eq!(on(), sorted(ids[..2].to_vec()));
    h.key_press(Key::ArrowRight);
    h.run_steps(3);
    assert_eq!(on(), [ids[2]]);
    h.key_press(Key::ArrowDown);
    h.run_steps(3);
    assert_eq!(on(), [ids[5]]);
    click(&mut h, "Groups");
    click(&mut h, "P");
    assert_eq!(on().len(), 2);
    let field = h.get_by_label("Name of the group");
    field.focus();
    h.run_steps(2);
    h.key_press_modifiers(Modifiers::COMMAND, Key::A);
    h.get_by_label("Name of the group").type_text("Left");
    h.run_steps(2);
    h.key_press(Key::Enter);
    h.run_steps(3);
    assert_eq!(live.show().groups[0].name, "Left");
}

#[test]
fn spread_and_copy_in_the_window() {
    let (s, ids) = row();
    let (mut h, live) = harness(s);
    let value = |i: usize, p: Prop| live.read(|e| e.overrides.get(&ids[i]).and_then(|l| l.all.get(&p).cloned()));
    click(&mut h, "P1");
    h.key_press_modifiers(Modifiers::COMMAND | Modifiers::SHIFT, Key::A);
    h.run_steps(3);
    click(&mut h, "Spread");
    assert!(live.read(|e| e.overrides.is_empty()), "opening it changes nothing");
    click(&mut h, "Dimmer");
    let last = h.get_by_role_and_label(Role::Slider, "Last value").rect();
    drag(&mut h, last.left_center() + vec2(4.0, 0.0), last.right_center() - vec2(1.0, 0.0));
    let dims: Vec<f64> = (0..5).map(|i| value(i, Prop::Dimmer).unwrap().num().unwrap()).collect();
    assert!(dims[4] > 0.95 && dims.windows(2).all(|w| w[0] < w[1]) && (dims[2] - dims[4] / 2.0).abs() < 0.01, "{dims:?}");
    click(&mut h, "Outside to middle");
    assert!(value(2, Prop::Dimmer).unwrap().num() > Some(0.95) && value(4, Prop::Dimmer).unwrap().num() < Some(0.05));
    click(&mut h, "Add a value between");
    h.get_by_role_and_label(Role::Slider, "Between value");
    click(&mut h, "Swap");
    assert!(value(2, Prop::Dimmer).unwrap().num() < Some(0.05));
    // The colour of the outer lights is what a new spread starts from.
    live.apply(lichtwerk_live::Command::SetFixtures { fixtures: vec!["P1".into()], values: [("color".to_string(), serde_json::json!("#ff0000"))].into(), leds: vec![] }).unwrap();
    live.apply(lichtwerk_live::Command::SetFixtures { fixtures: vec!["P5".into()], values: [("color".to_string(), serde_json::json!("#0000ff"))].into(), leds: vec![] }).unwrap();
    live.settle(Duration::from_millis(60));
    h.run_steps(2);
    click(&mut h, "Outside to middle");
    click(&mut h, "Colour");
    click(&mut h, "Mind the gaps between lights");
    assert_eq!(value(2, Prop::Color), Some(Value::Rgb([128.0 / 255.0, 0.0, 128.0 / 255.0])));
    shot(&mut h, "spread");
    click(&mut h, "Spread");

    // Copy one light to another, with the keys of the system.
    click(&mut h, "P1");
    h.event(eframe::egui::Event::Copy);
    h.run_steps(3);
    click(&mut h, "P3");
    h.event(eframe::egui::Event::Paste("x".into()));
    h.run_steps(3);
    assert_eq!(value(2, Prop::Color), Some(Value::Rgb([1.0, 0.0, 0.0])));

    // Keep its colour, and use it on the strip.
    // The lights show it from the next frame of the engine on.
    live.settle(Duration::from_millis(60));
    h.run_steps(2);
    click(&mut h, "Add favourite");
    assert_eq!(live.show().favorites.len(), 1);
    click(&mut h, "Strip");
    shot(&mut h, "favorites");
    click(&mut h, "Favourite 1");
    assert_eq!(value(5, Prop::Color), Some(Value::Rgb([1.0, 0.0, 0.0])));
    h.get_by_label("Favourite 1").click_secondary();
    h.run_steps(3);
    click(&mut h, "Remove");
    assert!(live.show().favorites.is_empty());
}

#[test]
fn locked_window() {
    let (mut h, live) = harness(small());
    let file = std::env::temp_dir().join(format!("lichtwerk-lock-{}", std::process::id())).join("lock.json");
    h.state_mut().as_mut().unwrap().guarded_by(Some(file.clone()));
    click(&mut h, "Lock");
    let fill = |h: &mut Harness<'static, Option<App>>, field: &str, text: &str| {
        h.get_by_label(field).focus();
        h.run_steps(2);
        h.get_by_label(field).type_text(text);
        h.run_steps(2);
    };
    fill(&mut h, "Password (can be left empty)", "secret");
    fill(&mut h, "The same password again", "sekret");
    fill(&mut h, "Hint, in case you forget it", "the usual");
    click(&mut h, "Lock now");
    h.get_by_label("The two passwords are not the same.");
    shot(&mut h, "lock");
    h.get_by_label("The same password again").focus();
    h.run_steps(2);
    h.key_press_modifiers(Modifiers::COMMAND, Key::A);
    h.get_by_label("The same password again").type_text("secret");
    h.run_steps(2);
    click(&mut h, "Allow only the Live page");
    click(&mut h, "Lock now");
    assert!(!std::fs::read_to_string(&file).unwrap().contains("secret"), "never written down");

    // Cues still play, nothing else works.
    assert!(h.query_by_label("Patch").is_none() && h.query_by_label("Design").is_none() && h.query_by_label("Palette").is_none());
    let before = live.show();
    h.key_press_modifiers(Modifiers::COMMAND, Key::E);
    h.run_steps(3);
    assert!(h.query_by_label("Done").is_none());
    assert!(live.edit("x", |s| { s.add_page("x"); Ok(()) }).is_err() && live.undo(false).is_err());
    let set = lichtwerk_live::Command::SetFixtures { fixtures: vec!["L10".into()], values: [("dimmer".to_string(), serde_json::json!(1))].into(), leds: vec![] };
    assert!(live.apply(set.clone()).is_err());
    assert!(Arc::ptr_eq(&before, &live.show()));
    let cue = before.cues.values().next().unwrap().name.clone();
    live.apply(lichtwerk_live::Command::Activate { cue, fade: None }).unwrap();
    shot(&mut h, "locked");

    // The next start is locked as well.
    let (mut h2, live2) = harness(small());
    h2.state_mut().as_mut().unwrap().guarded_by(Some(file.clone()));
    assert_eq!(live2.guard(), lichtwerk_live::Guard::LiveOnly);

    click(&mut h, "Unlock");
    for _ in 0..3 {
        fill(&mut h, "Password", "guess");
        click(&mut h, "Unlock now");
    }
    h.get_by_label("Hint: the usual");
    assert!(live.edit("x", |_| Ok(())).is_err());
    fill(&mut h, "Password", "secret");
    h.key_press(Key::Enter);
    h.run_steps(3);
    live.apply(set).unwrap();
    click(&mut h, "Patch");
    h.state_mut().as_mut().unwrap().remove_lock();
    assert!(!file.exists());
    std::fs::remove_dir(file.parent().unwrap()).unwrap();
}

#[test]
fn unlocks_by_finger() {
    use crate::finger::Ask;
    fn answer(yes: bool, done: Box<dyn Fn() + Send>) -> Option<Ask> {
        let (send, r) = std::sync::mpsc::channel();
        send.send(yes).unwrap();
        done();
        Some(Ask::new(r, ()))
    }
    let (mut h, live) = harness(small());
    let app = |h: &mut Harness<'static, Option<App>>, yes: bool| h.state_mut().as_mut().unwrap().asks_finger(Some(if yes { |d| answer(true, d) } else { |d| answer(false, d) }));
    app(&mut h, false);
    click(&mut h, "Lock");
    shot(&mut h, "lock_finger");
    for field in ["Password (can be left empty)", "The same password again"] {
        h.get_by_label(field).focus();
        h.run_steps(2);
        h.get_by_label(field).type_text("secret");
        h.run_steps(2);
    }
    click(&mut h, "Lock now");
    assert_eq!(live.guard(), lichtwerk_live::Guard::NoEdits);
    // The wrong finger: the password still works, and it can be tried again.
    click(&mut h, "Unlock");
    assert_eq!(live.guard(), lichtwerk_live::Guard::NoEdits);
    shot(&mut h, "unlock_finger");
    app(&mut h, true);
    click(&mut h, "Use Touch ID or Apple Watch");
    assert_eq!(live.guard(), lichtwerk_live::Guard::Open);
    assert!(h.query_by_label("Password").is_none());
    // Locked again, it asks by itself.
    click(&mut h, "Lock");
    assert_eq!(live.guard(), lichtwerk_live::Guard::NoEdits);
    click(&mut h, "Unlock");
    h.run_steps(2);
    assert_eq!(live.guard(), lichtwerk_live::Guard::Open);
}

#[test]
fn page_from_the_keyboard() {
    let (mut s, _) = row();
    s.add_page("Main");
    let cues: Vec<Uuid> = (0..4).map(|i| s.add_button(0, &format!("B{i}"), vec![], Some([13.0 + 200.0 * (i % 2) as f64, 7.0 + 100.0 * (i / 2) as f64])).unwrap()).collect();
    s.cues.get_mut(&cues[1]).unwrap().flash = true;
    s.set_button(0, cues[2], true).unwrap();
    let list: Vec<Uuid> = (0..4).map(|i| s.add_to_cuelist(0, None, &format!("Song {i}"), vec![]).unwrap()).collect();
    s.group_list_cues(0, &list[1..3], "Act 1").unwrap();
    let (mut h, live) = harness(s);
    let on = || live.read(|e| e.active_cues());
    let press = |h: &mut Harness<'static, Option<App>>, k: Key| { h.key_press(k); h.run_steps(3); };
    click(&mut h, "Live");
    // With nothing picked, Space is for the list.
    press(&mut h, Key::Space);
    assert_eq!(on(), [list[0]]);
    press(&mut h, Key::Space);
    h.key_press_modifiers(Modifiers::SHIFT, Key::Space);
    h.run_steps(3);
    press(&mut h, Key::Space);
    assert_eq!(on(), [list[1]]);
    // A closed group tells what is on in it.
    click(&mut h, "Group Act 1");
    assert!(h.query_by_label("Song 1").is_none());
    press(&mut h, Key::ArrowDown);
    press(&mut h, Key::Space);
    assert!(on().contains(&cues[0]));
    press(&mut h, Key::ArrowRight);
    h.key_down(Key::Space);
    h.run_steps(3);
    assert!(on().contains(&cues[1]), "on while held");
    h.key_up(Key::Space);
    h.run_steps(3);
    assert!(!on().contains(&cues[1]));
    press(&mut h, Key::ArrowLeft);
    press(&mut h, Key::ArrowDown);
    (0..3).for_each(|_| press(&mut h, Key::Plus));
    press(&mut h, Key::Minus);
    assert_eq!(live.read(|e| e.cue_level(cues[2])), Some(0.2));
    shot(&mut h, "page_keys");
    press(&mut h, Key::ArrowRight);
    press(&mut h, Key::ArrowRight);
    press(&mut h, Key::Space);
    assert!(on().contains(&list[2]), "the list was picked");

    // Editing: cues of the list go into a group, which gets a name.
    click(&mut h, "Edit page");
    click(&mut h, "Song 0");
    h.key_down_modifiers(Modifiers::SHIFT, Key::F20);
    h.get_by_label("Song 3").click_modifiers(Modifiers::SHIFT);
    h.run_steps(3);
    click(&mut h, "Put in a group");
    let names = || live.show().pages[0].groups.iter().map(|g| g.name.clone()).collect::<Vec<_>>();
    assert_eq!(names(), ["New group", "Act 1"]);
    h.get_by_label("Group name").focus();
    h.run_steps(2);
    h.key_press_modifiers(Modifiers::COMMAND, Key::A);
    h.get_by_label("Group name").type_text("Frame songs");
    h.run_steps(2);
    shot(&mut h, "list_groups");
    click(&mut h, "Down");
    assert_eq!(names(), ["Act 1", "Frame songs"]);
    click(&mut h, "Ungroup");
    assert_eq!((names().len(), live.show().pages[0].cuelist.len()), (1, 4));
}

#[test]
fn single_leds_and_default_values() {
    let mut s = small();
    let kind = |n: &str| lichtwerk_core::patch::generic().into_iter().find(|p| p.name == n).unwrap();
    let new = |profile, name: &str, count, pixels, address| lichtwerk_core::patch::NewLights { profile, mode: 0, name: name.into(), count, pixels, universe: 1, address };
    let strips = s.add_lights(new(kind("LED strip"), "Strip 1", 2, 10, 100)).unwrap();
    s.place_lights(&[(strips[0], 0.0, 60.0), (strips[1], 0.0, 90.0)]).unwrap();
    let (mut h, live) = harness(s);
    let beams = |i: usize| -> Vec<u16> { live.read(|e| e.overrides.get(&strips[i]).map(|l| l.beams.keys().copied().collect()).unwrap_or_default()) };

    // Ordinary lights have no such button.
    click(&mut h, "L10");
    assert!(h.query_by_label("Single LEDs").is_none());
    click(&mut h, "Strip 1");
    h.key_down(Key::A);
    h.key_up(Key::A);
    click(&mut h, "Single LEDs");
    assert!(h.query_by_label("L10").is_none(), "a close look at the strip only");
    click(&mut h, "Strip 1 LED 3");
    h.get_by_role_and_label(Role::Slider, "Dimmer").click();
    h.run_steps(3);
    assert_eq!(beams(0), [2]);

    // A drag picks a range, Shift adds to it.
    let at = |h: &Harness<'static, Option<App>>, n: usize| h.get_by_label(&format!("Strip 1 LED {n}")).rect().center();
    let (a, b) = (at(&h, 5) - vec2(0.0, 40.0), at(&h, 7) + vec2(0.0, 40.0));
    drag(&mut h, a, b);
    h.get_by_role_and_label(Role::Slider, "Dimmer").click();
    h.run_steps(3);
    assert_eq!(beams(0), [2, 4, 5, 6]);
    live.settle(Duration::from_millis(60));
    h.run_steps(2);
    shot(&mut h, "leds");

    // By number.
    h.get_by_label("Numbers of the LEDs").click();
    h.run_steps(2);
    h.key_press_modifiers(Modifiers::COMMAND, Key::A);
    h.get_by_label("Numbers of the LEDs").type_text("9-10");
    h.run_steps(2);
    h.key_press(Key::Enter);
    h.run_steps(3);
    h.get_by_role_and_label(Role::Slider, "Dimmer").click();
    h.run_steps(3);
    assert_eq!(beams(0), [2, 4, 5, 6, 8, 9]);

    // Escape goes back to the plan with the strip still selected; now it is all of it.
    h.key_press(Key::Escape);
    h.run_steps(3);
    h.get_by_label("1 light selected");
    h.get_by_label("L10");
    h.get_by_role_and_label(Role::Slider, "Dimmer").click();
    h.run_steps(3);
    assert!(beams(0).is_empty() && beams(1).is_empty());

    // What is set by hand becomes the default, and stays when the hand lets go.
    click(&mut h, "L10");
    h.get_by_role_and_label(Role::Slider, "Dimmer").click();
    h.run_steps(3);
    h.get_by_role_and_label(Role::Button, "Dimmer").click();
    h.run_steps(3);
    shot(&mut h, "defaults");
    click(&mut h, "Use as default");
    live.apply(lichtwerk_live::Command::ClearFixtures { fixtures: vec![], leds: vec![] }).unwrap();
    wait("default", || (level(&live, 10) - 0.5).abs() < 0.05);
    assert!(live.read(|e| e.overrides.is_empty()));
    h.run_steps(3);
    h.get_by_role_and_label(Role::Button, "Dimmer").click();
    h.run_steps(3);
    click(&mut h, "Set to default");
    assert_eq!(live.read(|e| e.overrides.len()), 1);
    h.get_by_role_and_label(Role::Button, "Dimmer").click();
    h.run_steps(3);
    click(&mut h, "Forget default");
    assert!(live.show().defaults.is_empty());
}

#[test]
fn some_values_fade_in_their_own_way() {
    use lichtwerk_core::{feature::Feature, motion::Curve};
    let (mut h, live) = harness(small());
    let cue = || live.show().cues[&Uuid::from_u128(30)].clone();
    click(&mut h, "L11");
    click(&mut h, "Live");
    click(&mut h, "Edit page");
    click(&mut h, "Half");
    click(&mut h, "How it fades in");
    click(&mut h, "+");
    click(&mut h, "Colour");
    click(&mut h, "Slow start");
    let now = cue();
    assert_eq!(now.fade_in_curve, None);
    assert_eq!((now.fade_in_parts.len(), now.fade_in_parts[0].features.clone()), (1, vec![Feature::Dimmer, Feature::Color]));
    assert_eq!(Some(now.fade_in_parts[0].curve.clone()), Curve::fade("slow_start"));
    shot(&mut h, "fade_parts");
    click(&mut h, "All values");
    click(&mut h, "Smooth");
    assert_eq!((cue().fade_in_curve, Some(cue().fade_in_parts[0].curve.clone())), (Curve::fade("smooth"), Curve::fade("slow_start")));
    click(&mut h, "Dimmer, Colour");
    click(&mut h, "Remove");
    assert!(cue().fade_in_parts.is_empty());
}

fn picked(live: &lichtwerk_live::Live) -> Vec<String> {
    let on = live.selected();
    let mut v: Vec<String> = live.show().fixtures.iter().filter(|f| on.contains(&f.id)).map(|f| f.name.clone()).collect();
    v.sort();
    v
}

fn type_keys(h: &mut Harness<'static, Option<App>>, keys: &[Key]) {
    for k in keys {
        // As the system sends it: the key and its letter together.
        use eframe::egui::Event;
        let key = |pressed| Event::Key { key: *k, physical_key: None, pressed, repeat: false, modifiers: Modifiers::NONE };
        h.input_mut().events.extend([key(true), Event::Text(k.name().to_lowercase()), key(false)]);
        h.run_steps(2);
    }
}

#[test]
fn pick_lights_by_typing() {
    let (mut h, live) = harness(stage_show());
    click(&mut h, "Design");
    type_keys(&mut h, &[Key::H]);
    assert_eq!(picked(&live).len(), 4);
    type_keys(&mut h, &[Key::E, Key::A, Key::D, Key::Num3]);
    assert_eq!(picked(&live), ["Head 3"]);
    assert_eq!(live.selected().len(), 1);
    // After a pause a new name starts. A wrong one keeps what is selected.
    std::thread::sleep(Duration::from_millis(1300));
    type_keys(&mut h, &[Key::P, Key::Num2]);
    assert_eq!(picked(&live), ["Par 2"]);
    type_keys(&mut h, &[Key::X]);
    assert_eq!(picked(&live), ["Par 2"]);
    h.key_press_modifiers(Modifiers::CTRL, Key::Tab);
    h.run_steps(2);
    assert_eq!(picked(&live), ["Par 3"]);
    h.key_press_modifiers(Modifiers::CTRL | Modifiers::SHIFT, Key::Tab);
    h.run_steps(2);
    assert_eq!(picked(&live), ["Par 2"]);
    // No light starts with B, so this is still the blackout.
    std::thread::sleep(Duration::from_millis(1300));
    type_keys(&mut h, &[Key::B]);
    assert!(live.read(|e| e.blackout));
    type_keys(&mut h, &[Key::B]);
    // With such a light it is not, except where buttons are played.
    live.edit("Rename", |s| { s.fixtures[0].name = "Bar 1".into(); Ok(()) }).unwrap();
    h.run_steps(2);
    std::thread::sleep(Duration::from_millis(1300));
    type_keys(&mut h, &[Key::B]);
    assert_eq!(picked(&live), ["Bar 1"]);
    assert!(!live.read(|e| e.blackout));
    click(&mut h, "Live");
    std::thread::sleep(Duration::from_millis(1300));
    type_keys(&mut h, &[Key::B]);
    assert!(live.read(|e| e.blackout));
}

#[test]
fn effects_go_to_other_lights() {
    let (mut h, live) = harness(stage_show());
    let ids = |s: &str| live.show().fixtures.iter().filter(|f| f.name.starts_with(s)).map(|f| f.id).collect::<std::collections::BTreeSet<_>>();
    click(&mut h, "Design");
    type_keys(&mut h, &[Key::P]);
    click(&mut h, "New effect");
    click(&mut h, "Rainbow");
    // Copied from one light, with a fixed value beside it.
    click(&mut h, "Design");
    click(&mut h, "Par 1");
    assert_eq!(picked(&live), ["Par 1"]);
    click(&mut h, "Copy");
    std::thread::sleep(Duration::from_millis(1300));
    type_keys(&mut h, &[Key::H]);
    assert_eq!(picked(&live).len(), 4);
    click(&mut h, "Paste");
    let names: Vec<String> = live.show().presets.values().map(|p| p.name.clone()).collect();
    assert_eq!(names.len(), 2, "{names:?}");
    let new = live.show().presets.values().find(|p| p.name != "Rainbow").unwrap().clone();
    assert_eq!(new.effect_lights(), ids("Head"));
    assert_eq!(preset(&live, "Rainbow").effect_lights(), ids("Par"));
    // It runs, and nothing set by hand lies over it.
    assert_eq!(live.read(|e| e.active_presets().len()), 2);
    assert!(live.read(|e| e.overrides.values().all(|l| !l.all.contains_key(&Prop::Color))));
    let head = *ids("Head").first().unwrap();
    let color = || live.read(|e| format!("{:?}", e.resolved()[&head][0].get(&Prop::Color)));
    let first = color();
    wait("colours to move", || color() != first);
    h.run_steps(3);
    shot(&mut h, "paste_effect");

    // Kept as a template, used again, renamed and deleted.
    let id = live.show().presets.iter().find(|p| p.1.name == "Rainbow").map(|p| *p.0).unwrap();
    h.state_mut().as_mut().unwrap().edit_preset(id);
    h.run_steps(3);
    click(&mut h, "Save as template");
    h.get_by_role_and_label(Role::TextInput, "New name").type_text("My rainbow");
    h.run_steps(2);
    click(&mut h, "Save template");
    assert_eq!(live.show().templates[0].name, "My rainbow");
    click(&mut h, "New effect");
    shot(&mut h, "template");
    click(&mut h, "My rainbow");
    assert_eq!(preset(&live, "My rainbow").effect_lights(), ids("Head"));
    click(&mut h, "New effect");
    // The preset of that name is in the palette on the right.
    let of_mine = |h: &Harness<'static, Option<App>>| h.get_all_by_role_and_label(Role::Button, "My rainbow").min_by(|a, b| a.rect().left().total_cmp(&b.rect().left())).unwrap().rect().center();
    let at = of_mine(&h);
    for pressed in [true, false] {
        h.event(eframe::egui::Event::PointerMoved(at));
        h.event(eframe::egui::Event::PointerButton { pos: at, button: eframe::egui::PointerButton::Secondary, pressed, modifiers: Modifiers::NONE });
    }
    h.run_steps(3);
    h.get_all_by_label("Delete").last().unwrap().click();
    h.run_steps(3);
    assert!(live.show().templates.is_empty());
    live.undo(false).unwrap();
    assert_eq!(live.show().templates.len(), 1);
}

#[test]
fn find_presets_and_their_cues() {
    let mut s = small();
    let (free, deep) = (Uuid::from_u128(22), Uuid::from_u128(23));
    s.presets.insert(free, Preset { name: "Spare".into(), ..s.presets[&Uuid::from_u128(20)].clone() });
    s.presets.insert(deep, Preset { name: "Hidden".into(), ..s.presets[&Uuid::from_u128(20)].clone() });
    let group = |name: &str, children| PaletteNode::Group { name: name.into(), exclusive: false, children };
    s.palette.push(PaletteNode::Preset(free));
    s.palette.push(group("Outer", vec![group("Inner", vec![PaletteNode::Preset(deep)])]));
    s.cues.get_mut(&Uuid::from_u128(30)).unwrap().presets.push(deep);
    let (mut h, live) = harness(s);
    assert!(h.query_by_label("Hidden").is_none(), "its group is closed");
    // Searching opens groups, and closes them again.
    h.get_by_role_and_label(Role::TextInput, "Find a preset").click();
    h.run_steps(2);
    h.get_by_role_and_label(Role::TextInput, "Find a preset").type_text("hid");
    h.run_steps(4);
    assert!(h.query_by_label("Hidden").is_some() && h.query_by_label("Spare").is_none());
    h.key_press_modifiers(Modifiers::COMMAND, Key::A);
    h.key_press(Key::Backspace);
    h.run_steps(4);
    assert!(h.query_by_label("Hidden").is_none() && h.query_by_label("Spare").is_some());
    click(&mut h, "Unused");
    assert!(h.query_by_label("Spare").is_some() && h.query_by_label("Preset 10").is_none());
    click(&mut h, "Unused");

    // From the preset to its cue, on another page.
    live.edit("New page", |s| Ok(s.add_page("Second"))).unwrap();
    live.apply(lichtwerk_live::Command::Page { page: "Second".into(), fade: None }).unwrap();
    h.run_steps(3);
    h.get_by_role_and_label(Role::Button, "Preset 10").click_secondary();
    h.run_steps(3);
    click(&mut h, "Where it is used");
    h.run_steps(4);
    shot(&mut h, "where_used");
    click(&mut h, "Main: Half");
    h.run_steps(3);
    assert_eq!(live.page(), 0);
    h.get_by_role_and_label(Role::TextInput, "Cue name");
    // And back: its groups open and it is marked.
    click(&mut h, "Hidden");
    for _ in 0..30 {
        h.step();
    }
    assert_eq!(h.get_all_by_label("Hidden").count(), 2);
    shot(&mut h, "found_preset");
}

#[test]
fn connect_music_programs() {
    let (mut h, live) = harness(small());
    click(&mut h, "Connections");
    click(&mut h, "Let VirtualDJ set the beat and switch cues");
    assert_eq!(live.show().os2l, Os2lFrom::Here, "the network only if asked for");
    click(&mut h, "Also from other computers in the network");
    assert_eq!(live.show().os2l, Os2lFrom::Network);
    // Nothing starts without Link.
    click(&mut h, "Start and stop the cuelist with the music");
    assert!(!live.show().link_start);
    shot(&mut h, "virtualdj");
    click(&mut h, "Let VirtualDJ set the beat and switch cues");
    assert_eq!(live.show().os2l, Os2lFrom::Nobody);
    h.get_by_role_and_label(Role::Button, "Connections").click();
    h.run_steps(3);

    // A cue that sends MIDI, from its menu.
    h.get_by_role_and_label(Role::Button, "Half").click_secondary();
    h.run_steps(3);
    click(&mut h, "Send MIDI with this");
    use lichtwerk_core::midi::Message;
    let on = |live: &lichtwerk_live::Live| live.show().midi_out[0].on.clone();
    assert_eq!(on(&live), Some(Message::Note { channel: 1, note: 60, velocity: 127 }));
    let from = h.get_by_role_and_label(Role::SpinButton, "When it goes on note").rect().center();
    drag(&mut h, from, from + vec2(60.0, 0.0));
    let Some(Message::Note { note, .. }) = on(&live) else { panic!() };
    assert!(note > 62, "{note}");
    assert_eq!(live.show().midi_out[0].off, Some(Message::Note { channel: 1, note, velocity: 0 }), "no note may hang");
    shot(&mut h, "send_midi");
    live.undo(false).unwrap();
    h.run_steps(3);
    assert_eq!(on(&live), Some(Message::Note { channel: 1, note: 60, velocity: 127 }), "one drag, one step to undo");
    click(&mut h, "Stop sending with Half");
    assert!(live.show().midi_out.is_empty());
}

#[test]
fn values_from_the_keyboard() {
    let mut s = small();
    let (half, fade) = (s.pages[0].buttons[0].cue, s.pages[0].buttons[1].cue);
    let m = &mut s.cues.get_mut(&half).unwrap().modifiers;
    m.values.extend([(Modifier::Dimmer, 1.0), (Modifier::PanAngle, 0.0), (Modifier::BeatMultiplier, 1.0)]);
    let (mut h, live) = harness(s);
    let press = |h: &mut Harness<'static, Option<App>>, keys: &[Key]| for k in keys { h.key_press(*k); h.run_steps(2); };
    let pause = |h: &mut Harness<'static, Option<App>>| for _ in 0..60 { h.run_steps(2); };
    let level = || live.read(|e| e.cue_level(fade)).unwrap_or(0.0);
    let slider = |m| live.read(|e| { let s = e.show_arc(); e.modifier(&s.cues[&half].modifiers, m) });
    click(&mut h, "Live");
    // The fader: nothing happens while a number is not finished.
    press(&mut h, &[Key::ArrowDown, Key::ArrowRight, Key::Num5]);
    assert_eq!(level(), 0.0);
    pause(&mut h);
    assert_eq!(level(), 0.5, "one digit is tens");
    press(&mut h, &[Key::Num5, Key::Num5, Key::Enter]);
    assert_eq!(level(), 0.55);
    press(&mut h, &[Key::Num0, Key::Num5, Key::Enter]);
    assert_eq!(level(), 0.05);
    press(&mut h, &[Key::Num1, Key::Num0, Key::Num0]);
    assert_eq!(level(), 1.0);
    press(&mut h, &[Key::Num3, Key::Escape]);
    pause(&mut h);
    assert_eq!(level(), 1.0);
    // The sliders of a cue.
    press(&mut h, &[Key::ArrowLeft, Key::Enter]);
    press(&mut h, &[Key::ArrowDown]);
    assert!(slider(Modifier::BeatMultiplier) < 1.0, "the first is for beats");
    press(&mut h, &[Key::Slash, Key::Num4, Key::Enter]);
    assert_eq!(slider(Modifier::BeatMultiplier), 0.25);
    press(&mut h, &[Key::ArrowRight, Key::Num8, Key::Num0]);
    shot(&mut h, "typed_value");
    press(&mut h, &[Key::Enter]);
    assert_eq!(slider(Modifier::Dimmer), 0.8);
    press(&mut h, &[Key::ArrowRight, Key::Minus, Key::Num9, Key::Num0, Key::Enter]);
    assert_eq!(slider(Modifier::PanAngle), -90.0);
    press(&mut h, &[Key::ArrowRight, Key::Num1, Key::Enter]);
    assert_eq!(slider(Modifier::BeatMultiplier), 1.0, "round to the first");
    assert_eq!(level(), 1.0, "the fader kept out of it");
    // Escape goes back to the buttons.
    press(&mut h, &[Key::Escape, Key::Space]);
    assert!(live.read(|e| e.active_cues()).contains(&half));
}

#[test]
fn presets_from_another_show() {
    use lichtwerk_core::patch::{generic, NewLights};
    let kind = |n: &str| generic().into_iter().find(|p| p.name == n).unwrap();
    let make = |name: &str, count| {
        let mut s = Show { name: name.into(), ..Show::default() };
        let l = s.add_lights(NewLights { profile: kind("LED PAR"), mode: 7, name: "Par 1".into(), count, pixels: 1, universe: 1, address: 0 }).unwrap();
        (s, l)
    };
    let (mut old, l) = make("Old", 4);
    for (i, n) in ["Warm", "Cold", "Party"].iter().enumerate() {
        let look = l.iter().map(|l| (*l, FixtureLook { all: [(Prop::Dimmer, Value::Num(0.2 * (i + 1) as f64))].into(), ..Default::default() })).collect();
        old.add_preset(n, PresetBody::Look { look, effects: vec![] }, None).unwrap();
    }
    let file = std::env::temp_dir().join(format!("lichtwerk-take-{}.json", std::process::id()));
    std::fs::write(&file, serde_json::to_vec(&old).unwrap()).unwrap();
    let (new, mine) = make("New", 6);
    let (mut h, live) = harness(new);
    h.state_mut().as_mut().unwrap().take_from(&file);
    h.run_steps(3);
    let top = h.get_by_label("Cold").rect().top();
    h.run_steps(20);
    assert_eq!(h.get_by_label("Cold").rect().top(), top, "the window stands still");
    click(&mut h, "Cold");
    shot(&mut h, "take_presets");
    click(&mut h, "Take 2 presets");
    shot(&mut h, "took_presets");
    let names: std::collections::BTreeSet<String> = live.show().presets.values().map(|p| p.name.clone()).collect();
    assert_eq!(names, ["Party", "Warm"].map(String::from).into());
    assert!(h.query_by_label("Take 2 presets").is_none());
    assert!(live.show().presets.values().all(|p| matches!(&p.body, PresetBody::Look { look, .. } if look.len() == mine.len())));
    live.undo(false).unwrap();
    assert!(live.show().presets.is_empty());
    std::fs::remove_file(&file).unwrap();
    h.state_mut().as_mut().unwrap().take_from(&file);
    h.run_steps(2);
    assert!(h.query_by_label("Cancel").is_none(), "no file, no window");
}

#[test]
fn a_broken_light() {
    let (mut h, live) = harness(small());
    let id = Uuid::from_u128(10);
    let off = || live.show().fixtures[0].disabled;
    click(&mut h, "Patch");
    click(&mut h, "L10");
    click(&mut h, "Out of use");
    assert!(off());
    shot(&mut h, "out_of_use");
    // Elsewhere it cannot be picked any more.
    click(&mut h, "Design");
    assert!(live.selected().is_empty());
    click(&mut h, "L10");
    h.key_press_modifiers(Modifiers::COMMAND, Key::A);
    h.run_steps(3);
    assert_eq!(live.selected().iter().copied().collect::<Vec<_>>(), [Uuid::from_u128(11)]);
    live.apply(lichtwerk_live::Command::SetFixtures { fixtures: vec![id.to_string()], values: [("dimmer".to_string(), serde_json::json!(1.0))].into(), leds: vec![] }).unwrap();
    live.settle(Duration::from_millis(60));
    assert_eq!(level(&live, 10), 0.0);
    // Its own menu brings it back.
    h.get_by_label("L10").click_secondary();
    h.run_steps(3);
    click(&mut h, "Use again");
    assert!(!off());
    let dir = std::env::temp_dir();
    let file = h.state_mut().as_mut().unwrap().write_sheet(&dir).unwrap();
    assert!(file.ends_with("Small lights.pdf") && std::fs::read(&file).unwrap().starts_with(b"%PDF"));
    std::fs::remove_file(file).unwrap();
}

#[test]
fn describe_wheels_and_heads() {
    let (mut h, live) = harness(small());
    let ty = |h: &mut Harness<'static, Option<App>>, label: &str, text: &str| {
        h.get_by_role_and_label(Role::TextInput, label).focus();
        h.run_steps(2);
        h.key_press_modifiers(Modifiers::COMMAND, Key::A);
        h.get_by_role_and_label(Role::TextInput, label).type_text(text);
        h.run_steps(2);
    };
    let pick = |h: &mut Harness<'static, Option<App>>, channel: &str, kind: &str| {
        h.get_by_role_and_label(Role::ComboBox, channel).click();
        h.run_steps(4);
        h.get_by_role_and_label(Role::Button, kind).scroll_to_me();
        h.run_steps(20);
        h.get_by_role_and_label(Role::Button, kind).click();
        h.run_steps(4);
    };
    click(&mut h, "Patch");
    click(&mut h, "Describe your own");
    ty(&mut h, "Light type name", "Wheel Spot");
    click(&mut h, "Add channel");
    click(&mut h, "Add channel");
    pick(&mut h, "Channel 2", "Colour wheel");
    click(&mut h, "Add values to channel 2");
    click(&mut h, "Add values to channel 2");
    pick(&mut h, "Channel 3", "Gobos");
    ty(&mut h, "Channel 3, line 2: name", "Stars");
    shot(&mut h, "describe_wheels");
    click(&mut h, "Use this light");
    click(&mut h, "Add light");
    let show = live.show();
    let f = show.fixtures.last().unwrap().clone();
    let states = |s: &Show, c: usize| s.profiles[&f.profile].modes[0].channels[c].ranges.iter().map(|r| r.state.clone().unwrap()).collect::<Vec<_>>();
    assert_eq!(states(&show, 1), ["#ffffff", "#ff0000", "#ff8000", "#ffff00"]);
    assert_eq!(states(&show, 2), ["open", "Stars"]);

    // Corrected in the show and the library.
    h.key_press(Key::Escape);
    h.run_steps(3);
    h.get_by_label("Wheel Spot").click_secondary();
    h.run_steps(3);
    click(&mut h, "Change");
    ty(&mut h, "Channel 3, line 2: name", "Beams");
    click(&mut h, "Several heads or LEDs");
    click(&mut h, "Save changes");
    h.get_by_label("Say which channels every head has");
    shot(&mut h, "describe_heads");
    click(&mut h, "One lamp");
    click(&mut h, "Save changes");
    assert_eq!(states(&live.show(), 2), ["open", "Beams"]);
    let types = live.library().types();
    let mine: Vec<_> = types.iter().filter(|t| t.name == "Wheel Spot").collect();
    assert_eq!(mine.len(), 1);
    assert_eq!(mine[0].modes[0].channels[2].ranges[1].state.as_deref(), Some("Beams"));

    // A ready-made one becomes the start of another.
    let menu = |h: &mut Harness<'static, Option<App>>, light: &str| {
        h.get_by_label(light).scroll_to_me();
        h.run_steps(20);
        h.get_by_label(light).click_secondary();
        h.run_steps(3);
        h.get_by_label_contains("Copy and change");
    };
    menu(&mut h, "Moving head");
    assert!(h.query_by_label("Change").is_none(), "only one's own can be changed");
    h.key_press(Key::Escape);
    h.run_steps(3);
    menu(&mut h, "Fog machine");
    click(&mut h, "Copy and change");
    click(&mut h, "Use this light");
    assert!(live.library().types().iter().any(|t| t.name == "Fog machine copy"));
}

#[test]
fn programs_commands_and_lamps() {
    use lichtwerk_core::{extra::*, own::*};
    let named = |kind: &str, name: &str, slots: Vec<Slot>| Part { name: name.into(), slots, ..Part::new(kind) };
    let secs = |from, to, what: &str| Slot { span: Some((5.0, 5.0)), ..Slot::new(from, to, what) };
    let p = Own {
        name: "Club Spot".into(),
        parts: vec![
            Part::new("dimmer"), Part::new("red"), Part::new("green"), Part::new("blue"),
            named("own", "Auto program", vec![Slot::new(10, 19, "Rainbow"), Slot { span: Some((0.0, 1.0)), ..Slot::new(100, 200, "Chase") }, Slot::new(201, 255, "To sound")]),
            named("own", "Program speed", vec![Slot::new(0, 255, "")]),
            named("command", "", vec![secs(200, 209, LAMP_ON), secs(210, 219, LAMP_OFF), secs(250, 255, "Reset")]),
        ],
        ..Own::default()
    }.build().unwrap();
    let mut s = small();
    let spot = s.add_lights(patch::NewLights { profile: p, mode: 0, name: "Spot 1".into(), count: 1, pixels: 1, universe: 1, address: 20 }).unwrap()[0];
    let (mut h, live) = harness(s);
    let hand = |p: Prop| live.read(|e| e.overrides.get(&spot).and_then(|l| l.all.get(&p).cloned()));
    let state = |s: &str| Some(Value::State(s.into()));

    let menu = |h: &mut Harness<'static, Option<App>>, what: &str| {
        click(h, "Lights");
        click(h, what);
    };
    menu(&mut h, "Lamps off");
    assert_eq!(live.read(|e| e.telling(spot).map(String::from)).as_deref(), Some(LAMP_OFF), "all lights if none are selected");
    menu(&mut h, "Lamps on");
    assert_eq!(live.read(|e| e.telling(spot).map(String::from)).as_deref(), Some(LAMP_ON));

    click(&mut h, "Design");
    h.get_by_label("L10").click();
    h.run_steps(3);
    menu(&mut h, "Lamps off");
    h.get_by_label_contains("None of the selected lights has a lamp");
    h.get_by_label("Spot 1").click();
    h.run_steps(3);
    h.get_by_role_and_label(Role::ComboBox, "Auto program").click();
    h.run_steps(4);
    click(&mut h, "Chase");
    assert_eq!(hand(choice("Auto program")), state("Chase"));
    wait("the slider of the program", || {
        h.run_steps(1);
        h.query_by_role_and_label(Role::Slider, "Auto program: how much").is_some()
    });
    h.get_by_role_and_label(Role::Slider, "Auto program: how much").focus();
    h.run_steps(2);
    h.key_press(Key::ArrowRight);
    h.run_steps(3);
    assert!(matches!(hand(amount("Auto program")), Some(Value::Num(v)) if v > 0.5));
    h.get_by_role_and_label(Role::Slider, "Program speed").focus();
    h.run_steps(2);
    h.key_press(Key::ArrowRight);
    h.run_steps(3);
    assert!(matches!(hand(choice("Program speed")), Some(Value::Num(v)) if v > 0.0));

    // Choosing a command does nothing yet.
    h.get_by_role_and_label(Role::ComboBox, "Command").click();
    h.run_steps(4);
    click(&mut h, "Reset");
    assert_eq!(live.read(|e| e.telling(spot).map(String::from)).as_deref(), Some(LAMP_ON));
    click(&mut h, "Send");
    assert_eq!(live.read(|e| e.telling(spot).map(String::from)).as_deref(), Some("Reset"));
    h.run_steps(3);
    h.get_by_label("Reset is being sent");
    shot(&mut h, "programs");

    h.get_by_role_and_label(Role::Button, "Connections").click();
    h.run_steps(4);
    click(&mut h, "Off when Lichtwerk quits");
    assert!(live.show().lamps.off_at_end);
    shot(&mut h, "lamps");
}

#[test]
fn describe_programs_and_commands() {
    let (mut h, live) = harness(small());
    let ty = |h: &mut Harness<'static, Option<App>>, label: &str, text: &str| {
        h.get_by_role_and_label(Role::TextInput, label).focus();
        h.run_steps(2);
        h.key_press_modifiers(Modifiers::COMMAND, Key::A);
        h.get_by_role_and_label(Role::TextInput, label).type_text(text);
        h.run_steps(2);
    };
    let pick = |h: &mut Harness<'static, Option<App>>, channel: &str, kind: &str| {
        h.get_by_role_and_label(Role::ComboBox, channel).click();
        h.run_steps(4);
        h.get_by_role_and_label(Role::Button, kind).scroll_to_me();
        h.run_steps(20);
        h.get_by_role_and_label(Role::Button, kind).click();
        h.run_steps(4);
    };
    click(&mut h, "Patch");
    click(&mut h, "Describe your own");
    ty(&mut h, "Light type name", "Party Par");
    click(&mut h, "Add channel");
    click(&mut h, "Add channel");
    pick(&mut h, "Channel 2", "Program or setting");
    click(&mut h, "Use this light");
    h.get_by_label_contains("a name, as the manual calls it");
    ty(&mut h, "Channel 2 name", "Program speed");
    pick(&mut h, "Channel 3", "Lamp and reset");
    click(&mut h, "Add values to channel 3");
    shot(&mut h, "describe_programs");
    click(&mut h, "Use this light");
    let types = live.library().types();
    let c = &types.iter().find(|t| t.name == "Party Par").unwrap().modes[0].channels;
    assert_eq!((&c[1].function, &c[2].function), (&Function::Extra("Program speed".into()), &Function::Command));
    assert_eq!(c[2].ranges.iter().filter_map(|r| r.state.as_deref()).collect::<Vec<_>>(), ["lampOn", "lampOff", "Reset"]);
}

#[test]
fn second_jobs_and_clips() {
    let (mut h, live) = harness(small());
    let midi = h.state().as_ref().unwrap().midi();
    h.key_press_modifiers(Modifiers::COMMAND | Modifiers::SHIFT, Key::M);
    h.run_steps(3);
    let learn = |h: &mut Harness<'static, Option<App>>, path: &[&str], messages: &[[u8; 3]]| {
        path.iter().for_each(|p| click(h, p));
        assert!(h.query_by_label("Cancel").is_some(), "{path:?}");
        messages.iter().for_each(|m| midi.receive("Pad", m));
        std::thread::sleep(Duration::from_millis(400));
        h.run_steps(4);
        assert!(h.query_by_label("Cancel").is_none(), "{path:?}");
    };
    learn(&mut h, &["Add", "Shift button"], &[[0x90, 1, 100], [0x80, 1, 0]]);
    learn(&mut h, &["Add", "Choosing lights", "Select all lights"], &[[0x90, 2, 100], [0x80, 2, 0]]);
    learn(&mut h, &["Add", "Tempo", "Half tempo"], &[[0x90, 1, 100], [0x90, 2, 100], [0x80, 2, 0], [0x80, 1, 0]]);
    learn(&mut h, &["Add", "Tempo", "Tempo from 60 to 180 bpm"], &[[0xb0, 7, 3], [0xb0, 39, 9], [0xb0, 7, 4]]);
    let b = live.show().midi.clone();
    assert_eq!(b.iter().map(|b| (b.shift, b.fine)).collect::<Vec<_>>(), [(false, false), (false, false), (true, false), (false, true)]);
    h.get_by_label("Shift + Note 2, channel 1");
    // The window takes over what a controller selects.
    midi.receive("Pad", &[0x90, 2, 100]);
    h.run_steps(3);
    assert_eq!(live.selected().len(), live.show().fixtures.len());
    click(&mut h, "Options for Control 7, channel 1");
    click(&mut h, "Upside down");
    assert!(live.show().midi[3].inverted);
    h.get_by_label("Sends fine steps");
    shot(&mut h, "midi-options");

    let dir = std::env::temp_dir().join(format!("lichtwerk-library-{}", uuid::Uuid::new_v4()));
    h.state_mut().as_mut().unwrap().make_clips(&dir);
    h.run_steps(3);
    let cues = live.show().pages.iter().map(|p| p.cues.len() + p.cuelist.len()).sum::<usize>();
    assert_eq!(live.show().midi.len(), 4 + 5 + live.show().pages.len() + cues);
    assert!(std::fs::read_dir(dir.join("Lichtwerk")).unwrap().count() == 1);
    h.key_press(Key::Escape);
    h.run_steps(3);
    h.get_by_label("Update clips");
    shot(&mut h, "midi-clips");
    std::fs::remove_dir_all(dir).unwrap();
    live.undo(false).unwrap();
    assert_eq!(live.show().midi.len(), 4);
}

/// The small show with a second page: a button, one that flashes, and a list.
fn two_pages() -> Show {
    let mut s = small();
    let preset = Uuid::from_u128(21);
    let page = s.add_page("Band");
    s.add_button(page, "Warm", vec![preset], None).unwrap();
    let hit = s.add_button(page, "Hit", vec![preset], None).unwrap();
    for name in ["Song 1", "Song 2"] {
        s.add_to_cuelist(page, None, name, vec![preset]).unwrap();
    }
    for c in s.cues.values_mut() {
        (c.fade_in, c.fade_out) = (0.0, 0.0);
    }
    s.cues.get_mut(&hit).unwrap().flash = true;
    s
}

#[test]
fn a_second_live_window() {
    let (mut h, live) = harness(two_pages());
    let on = || live.read(|e| {
        let mut v: Vec<String> = e.active_cues().iter().map(|c| e.show().cues[c].name.clone()).collect();
        v.sort();
        v
    });
    click(&mut h, "Half");
    assert!(h.query_by_label("Warm").is_none());
    h.state_mut().as_mut().unwrap().new_live_window();
    h.run_steps(4);
    // It shows the page that was not on show yet; the main window stays.
    assert_eq!(live.pages(), [0, 1]);
    shot(&mut h, "second_live");
    click(&mut h, "Warm");
    assert_eq!(on(), ["Half", "Warm"]);
    // Held down there, it lasts as long as the finger does.
    let hit = h.get_by_label("Hit").rect().center();
    h.hover_at(hit);
    h.drag_at(hit);
    h.run_steps(3);
    assert_eq!(on(), ["Half", "Hit", "Warm"]);
    h.drop_at(hit);
    h.run_steps(3);
    assert_eq!(on(), ["Half", "Warm"]);
    // Its cuelist runs by itself.
    click(&mut h, "Start");
    assert_eq!(on(), ["Half", "Song 1", "Warm"]);
    assert_eq!(live.page(), 0);
    // Another page there takes the light of the first with it.
    click(&mut h, "Main in window 2");
    assert_eq!((live.pages(), on()), (vec![0, 0], vec!["Half".to_string()]));
    click(&mut h, "Band in window 2");
    assert_eq!(on(), ["Half", "Song 1", "Warm"]);
    // Closed, it is as if one left the page.
    let ctx = h.ctx.clone();
    let app = h.state_mut().as_mut().unwrap();
    app.close_front(&ctx);
    assert_eq!(live.pages(), [0, 1], "the main window is in front here and stays");
    app.close_window(0);
    h.run_steps(3);
    assert_eq!((live.pages(), on()), (vec![0], vec!["Half".to_string()]));
    assert!(h.query_by_label("Warm").is_none());
}

#[test]
fn windows_come_back_with_their_show() {
    let dir = std::env::temp_dir().join(format!("lichtwerk-test-{}", Uuid::new_v4()));
    std::fs::create_dir_all(&dir).unwrap();
    let (file, other, book) = (dir.join("club.json"), dir.join("other.json"), dir.join("last.json"));
    std::fs::write(&file, serde_json::to_vec(&two_pages()).unwrap()).unwrap();
    std::fs::write(&other, serde_json::to_vec(&small()).unwrap()).unwrap();
    let (mut h, _) = harness(Show::default());
    let app = h.state_mut().as_mut().unwrap();
    app.remember(Some(book.clone()));
    app.open(&file);
    app.new_live_window();
    app.toggle_preview_window();
    h.run_steps(4);
    shot(&mut h, "preview_window");
    assert_eq!(h.state().as_ref().unwrap().kept_windows().len(), 2);
    h.state_mut().as_mut().unwrap().quit();

    let (mut h, live) = harness(Show::default());
    let app = h.state_mut().as_mut().unwrap();
    app.remember(Some(book.clone()));
    app.open(&other);
    assert!(app.kept_windows().is_empty(), "they belong to the other show");
    app.open(&file);
    assert_eq!((app.kept_windows().len(), live.pages()), (2, vec![0, 1]));
    h.run_steps(3);
    // The preview alone goes; its place says nothing about pages.
    let app = h.state_mut().as_mut().unwrap();
    app.toggle_preview_window();
    assert_eq!((app.kept_windows().len(), live.pages()), (1, vec![0, 1]));
    app.close_window(0);
    app.quit();
    let (mut h, live) = harness(Show::default());
    let app = h.state_mut().as_mut().unwrap();
    app.remember(Some(book));
    app.open(&file);
    assert!(app.kept_windows().is_empty() && live.pages().len() == 1);
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn midi_control_sets_own_colours_and_clips() {
    use lichtwerk_core::midi::{Action, Binding, Choice, Control, Message};
    let mut s = two_pages();
    let head = patch::generic().into_iter().find(|p| p.name == "Moving head").unwrap();
    let ids = s.add_lights(patch::NewLights { profile: head, mode: 0, name: String::new(), count: 1, pixels: 1, universe: 1, address: 100 }).unwrap();
    let note = |note| Control::Note { channel: 1, note };
    s.bind(Binding::new(None, note(1), Action::Blackout));
    s.bind(Binding::new(None, note(2), Action::Freeze));
    let gobo = Action::Choose { property: "gobo".into(), to: Choice::Next, lights: Some(ids) };
    s.bind(Binding::new(None, note(3), gobo));
    s.make_clips();
    let clips = s.make_clips().len();
    let (mut h, live) = harness(s);
    let midi = h.state().as_ref().unwrap().midi();
    h.key_press_modifiers(Modifiers::COMMAND | Modifiers::SHIFT, Key::M);
    h.run_steps(3);
    // Colours of its own for one button.
    click(&mut h, "Options for Note 1, channel 1");
    click(&mut h, "Own colours for this button");
    h.get_by_label("While on velocity, 0 lets go of the note").focus();
    h.run_steps(2);
    shot(&mut h, "midi_own_colours");
    assert_eq!(live.show().midi[0].lit, Some(Message::Note { channel: 1, note: 1, velocity: 127 }));
    click(&mut h, "Own colours for this button");
    assert_eq!((live.show().midi[0].lit.clone(), live.show().midi[0].unlit.clone()), (None, None));
    h.key_press(Key::Escape);
    h.run_steps(3);
    // A second set of jobs for the same buttons.
    click(&mut h, "Control sets");
    click(&mut h, "New control set");
    h.get_by_label("New name").type_text("Encore");
    h.run_steps(2);
    shot(&mut h, "midi_new_set");
    click(&mut h, "Add control set");
    assert_eq!((live.show().midi_sets.clone(), midi.control_set()), (vec!["Standard".to_string(), "Encore".into()], "Encore".to_string()));
    assert!(h.query_by_label("Note 1, channel 1").is_none(), "nothing is in the new set yet");
    midi.receive("Pad", &[0x90, 1, 100]);
    assert!(!live.read(|e| e.blackout));
    click(&mut h, "Add");
    click(&mut h, "Changing the control set");
    shot(&mut h, "midi_sets");
    click(&mut h, "Next control set");
    midi.receive("Pad", &[0x90, 9, 100]);
    wait("learning", || { h.run_steps(1); live.show().midi.iter().any(|b| b.action == Action::ControlSetStep { back: false }) });
    assert_eq!(live.show().midi.last().unwrap().set, "", "the way back works everywhere");
    midi.receive("Pad", &[0x90, 9, 0]);
    midi.receive("Pad", &[0x90, 9, 100]);
    h.run_steps(3);
    assert_eq!(midi.control_set(), "Standard");
    h.get_by_label("Note 1, channel 1");
    shot(&mut h, "midi_standard");
    // What faders and buttons can do to the lights there are.
    click(&mut h, "Add");
    click(&mut h, "Faders for the selected lights");
    h.get_by_label("Pan of the lights");
    assert!(h.query_by_label("Prism of the lights").is_none());
    shot(&mut h, "midi_faders");
    h.key_press(Key::Escape);
    h.run_steps(3);
    click(&mut h, "Control sets");
    click(&mut h, "Delete Standard");
    assert_eq!((live.show().midi_sets.clone(), midi.control_set()), (vec!["Encore".to_string()], "Encore".to_string()));
    live.undo(false).unwrap();
    h.run_steps(3);
    assert_eq!(live.show().midi_sets.len(), 2);
    // A cue without a clip.
    h.key_press_modifiers(Modifiers::COMMAND | Modifiers::SHIFT, Key::M);
    live.apply(lichtwerk_live::Command::Page { page: "Band".into(), fade: None }).unwrap();
    h.run_steps(3);
    h.get_by_label("Warm").click_secondary();
    h.run_steps(3);
    click(&mut h, "Make no clip for Ableton");
    assert_eq!(live.show().no_clips.len(), 1);
    assert_eq!((*live.show()).clone().make_clips().len(), clips - 1);
    h.get_by_label("Warm").click_secondary();
    h.run_steps(3);
    shot(&mut h, "midi_no_clip");
    click(&mut h, "Make a clip for Ableton again");
    assert!(live.show().no_clips.is_empty());
}

#[test]
fn a_newer_stage_plan() {
    let mut show = small();
    let dimmer = lichtwerk_core::patch::generic().into_iter().find(|p| p.name == "Dimmer").unwrap();
    show.add_lights(lichtwerk_core::patch::NewLights { profile: dimmer, mode: 0, name: "Work light".into(), count: 1, pixels: 1, universe: 3, address: 0 }).unwrap();
    let (mut h, live) = harness(show);
    let file = std::env::temp_dir().join(format!("lichtwerk plan {}.mvr", Uuid::new_v4()));
    let app = |h: &mut Harness<Option<App>>, f: &dyn Fn(&mut App)| {
        f(h.state_mut().as_mut().unwrap());
        h.run_steps(3);
    };
    app(&mut h, &|a| a.write_plan_to(&file));
    shot(&mut h, "wrote_plan");
    click(&mut h, "OK");
    app(&mut h, &|a| a.update_from(&file));
    assert!(h.query_by_label("Update show").is_none(), "nothing is new in it");
    // Somebody moves a light, gives another one an address and adds one.
    let mut plan = (*live.show()).clone();
    plan.fixtures[0].placement.as_mut().unwrap().x += 100.0;
    plan.fixtures[1].universe = 5;
    let gone = plan.fixtures[2].id;
    plan.remove_lights(&[gone]);
    let profile = lichtwerk_core::patch::generic().into_iter().find(|p| p.name == "LED PAR").unwrap();
    let new = plan.add_lights(lichtwerk_core::patch::NewLights { profile, mode: 1, name: "Fill".into(), count: 1, pixels: 1, universe: 6, address: 0 }).unwrap()[0];
    std::fs::write(&file, lichtwerk_ofl::mvr(&plan).unwrap().0).unwrap();
    let before = live.show();
    app(&mut h, &|a| a.update_from(&file));
    h.run_steps(5);
    shot(&mut h, "newer_plan");
    click(&mut h, "Move 1 light on the plan");
    click(&mut h, "Update show");
    shot(&mut h, "updated_plan");
    let show = live.show();
    assert_eq!(show.fixtures[0].placement, before.fixtures[0].placement, "not ticked any more");
    assert_eq!(show.fixtures[1].universe, 5);
    assert!([gone, new].iter().all(|i| show.fixtures.iter().any(|f| f.id == *i)));
    live.undo(false).unwrap();
    assert_eq!(live.show().fixtures.len(), before.fixtures.len());
    std::fs::remove_file(&file).unwrap();
}

#[test]
fn connections_are_remembered() {
    let dir = std::env::temp_dir().join(format!("lichtwerk-test-{}", Uuid::new_v4()));
    std::fs::create_dir_all(&dir).unwrap();
    let book = dir.join("last.json");
    let (mut h, live) = harness(small());
    h.state_mut().as_mut().unwrap().remember(Some(book.clone()));
    click(&mut h, "Connections");
    // Interfaces that are not there, so nothing real gets anything.
    h.state_mut().as_mut().unwrap().ports = vec![("/dev/none-1".into(), "FT232R USB UART (0403:6001)".into()), ("/dev/none-2".into(), "DMX USB PRO (0403:6001)".into())];
    click(&mut h, "USB");
    click(&mut h, "USB interface");
    click(&mut h, "FT232R USB UART (0403:6001), /dev/none-1");
    h.run_steps(3);
    assert!(h.query_by_label_contains("Enttec Open DMX USB and cheap cables").is_some(), "guessed from the chip");
    shot(&mut h, "connections_usb");
    click(&mut h, "Connect");
    wait("the word that it is missing", || live.outputs().iter().any(|o| o.1.as_deref().is_some_and(|p| p.starts_with("Not plugged in"))));
    click(&mut h, "Connect");
    assert_eq!(live.outputs().len(), 1, "not twice");
    click(&mut h, "OLA");
    shot(&mut h, "connections_ola");
    h.state_mut().as_mut().unwrap().quit();

    let (mut h, live) = harness(small());
    h.state_mut().as_mut().unwrap().remember(Some(book.clone()));
    assert_eq!(live.outputs().iter().map(|o| o.0.as_str()).collect::<Vec<_>>(), ["USB none-1, universe 1"]);
    click(&mut h, "Connections");
    click(&mut h, "Disconnect");
    assert!(live.outputs().is_empty());
    let (mut h, live) = harness(small());
    h.state_mut().as_mut().unwrap().remember(Some(book));
    assert!(live.outputs().is_empty());
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_desk_controls_the_show() {
    use lichtwerk_output::Source;
    let dir = std::env::temp_dir().join(format!("lichtwerk-test-{}", Uuid::new_v4()));
    std::fs::create_dir_all(&dir).unwrap();
    let book = dir.join("last.json");
    let (mut h, live) = harness(small());
    h.state_mut().as_mut().unwrap().remember(Some(book.clone()));
    click(&mut h, "Connections");
    // An interface that is not there, so that nothing real is listened to.
    h.state_mut().as_mut().unwrap().ports = vec![("/dev/none-2".into(), "DMX USB PRO (0403:6001)".into()), ("/dev/none-1".into(), "FT232R USB UART (0403:6001)".into())];
    click(&mut h, "Where DMX comes from");
    assert!(h.query_by_label("FT232R USB UART (0403:6001)").is_none(), "a simple cable cannot listen");
    click(&mut h, "DMX USB PRO (0403:6001)");
    click(&mut h, "Listen");
    let desk = Source::Usb { port: "/dev/none-2".into(), universe: 1 };
    assert_eq!(h.state().as_ref().unwrap().dmx_in.sources(), [desk.clone()]);
    wait("the word that it is missing", || h.state().as_ref().unwrap().dmx_in.status()[0].1.problem.is_some());
    h.run_steps(3);
    assert!(h.query_by_label_contains("Not plugged in").is_some());
    shot(&mut h, "dmx_input");
    h.get_by_role_and_label(Role::Button, "Connections").click();
    h.run_steps(3);

    // The master learns a fader of the desk.
    let app = h.state_mut().as_mut().unwrap();
    let midi = app.midi();
    midi.dmx(1, &[0; 8]);
    app.learn(lichtwerk_core::midi::Action::Master);
    h.run_steps(3);
    assert!(h.query_by_label("Move a fader or knob on your MIDI controller or lighting desk.").is_some());
    for v in [10, 40, 90] {
        midi.dmx(1, &[0, 0, v]);
    }
    std::thread::sleep(Duration::from_millis(400));
    h.run_steps(3);
    midi.dmx(1, &[0, 0, 255]);
    midi.dmx(1, &[0, 0, 51]);
    assert!((live.read(|e| e.master) - 0.2).abs() < 1e-9);
    h.state_mut().as_mut().unwrap().midi_open = true;
    h.run_steps(3);
    assert!(h.query_by_label("DMX channel 3, universe 1").is_some());
    click(&mut h, "Options for DMX channel 3, universe 1");
    assert!(h.query_by_label("Move the fader on the controller").is_none());
    shot(&mut h, "dmx_controls");

    let (mut h, _) = harness(small());
    h.state_mut().as_mut().unwrap().remember(Some(book));
    assert_eq!(h.state().as_ref().unwrap().dmx_in.sources(), [desk]);
    click(&mut h, "Connections");
    click(&mut h, "Remove USB none-2, universe 1");
    assert!(h.state().as_ref().unwrap().dmx_in.sources().is_empty());
    std::fs::remove_dir_all(&dir).unwrap();
}

/// A Hue Bridge on this computer: a colour lamp, a white one, one that is
/// away, and an entertainment area. It notes the orders it gets.
fn hue_bridge() -> (String, Arc<std::sync::Mutex<Vec<String>>>) {
    let s = tiny_http::Server::http("127.0.0.1:0").unwrap();
    let at = format!("http://{}", s.server_addr());
    let told = Arc::new(std::sync::Mutex::new(vec![]));
    let t = told.clone();
    std::thread::spawn(move || {
        let mut asked = 0;
        for mut r in s.incoming_requests() {
            let mut body = String::new();
            let _ = r.as_reader().read_to_string(&mut body);
            let answer = match r.url() {
                "/api/0/config" => r#"{"name":"Living room","bridgeid":"ECB5FAFFFE000001"}"#.to_string(),
                "/api" => {
                    asked += 1;
                    if asked < 2 { r#"[{"error":{"type":101,"description":"link button not pressed"}}]"#.into() } else { r#"[{"success":{"username":"me","clientkey":"00"}}]"#.into() }
                }
                "/clip/v2/resource" => serde_json::json!({ "data": [
                    { "type": "light", "id": "l1", "owner": { "rid": "d1" }, "metadata": { "name": "Sofa" }, "color": {}, "dimming": {} },
                    { "type": "light", "id": "l2", "owner": { "rid": "d2" }, "metadata": { "name": "Desk" }, "color_temperature": {}, "dimming": {} },
                    { "type": "light", "id": "l3", "owner": { "rid": "d3" }, "metadata": { "name": "Shelf" }, "color": {}, "dimming": {} },
                    { "type": "room", "id": "r1", "metadata": { "name": "Lounge" }, "children": [{ "rid": "d1", "rtype": "device" }, { "rid": "d2", "rtype": "device" }] },
                    { "type": "room", "id": "r2", "metadata": { "name": "Attic" }, "children": [] },
                    { "type": "zigbee_connectivity", "id": "z", "owner": { "rid": "d3" }, "status": "connectivity_issue" },
                    { "type": "entertainment_configuration", "id": "a1", "metadata": { "name": "Stage" }, "channels": [] },
                ] }).to_string(),
                url => {
                    t.lock().unwrap().push(format!("{url} {body}"));
                    r#"{"data":[]}"#.into()
                }
            };
            let _ = r.respond(tiny_http::Response::from_string(answer));
        }
    });
    (at, told)
}

#[test]
fn hue_lights_from_link_to_light() {
    let dir = std::env::temp_dir().join(format!("lichtwerk-hue-app-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let (at, told) = hue_bridge();
    let (mut h, live) = harness(small());
    h.state_mut().as_mut().unwrap().remember(Some(dir.join("last.json")));
    click(&mut h, "Patch");
    click(&mut h, "Philips Hue lights");
    h.get_by_label("Address of the Hue Bridge").focus();
    h.run_steps(1);
    h.get_by_label("Address of the Hue Bridge").type_text(&at);
    h.run_steps(3);
    shot(&mut h, "hue_link");
    click(&mut h, "Link");
    wait("the request to press", || { h.run_steps(1); h.query_by_label_contains("press the round button").is_some() });
    shot(&mut h, "hue_press");
    wait("the lights", || { h.run_steps(1); h.query_by_label("Add all 3").is_some() });
    shot(&mut h, "hue_lights");
    click(&mut h, "Add Sofa");
    assert_eq!(live.show().fixtures.len(), 3);
    // Its own form offers the lamps instead of an address.
    h.state_mut().as_mut().unwrap().hue.open = false;
    h.run_steps(3);
    shot(&mut h, "hue_form");
    h.get_by_label("Hue light");
    assert!(h.query_by_label("Address").is_none());
    click(&mut h, "Hue lights");
    wait("the others", || { h.run_steps(1); h.query_by_label("Add all 2").is_some() });
    click(&mut h, "Add all 2");
    let show = live.show();
    assert_eq!((show.fixtures.len(), show.universes.len()), (5, 1));
    shot(&mut h, "hue_added");
    click(&mut h, "Blink Desk");
    wait("the blink", || told.lock().unwrap().iter().any(|t| t.contains("/light/l2") && t.contains("identify")));

    // To another room.
    h.get_by_label("Room of Shelf").click();
    h.run_steps(3);
    shot(&mut h, "hue_rooms");
    click(&mut h, "Attic");
    wait("the room", || told.lock().unwrap().iter().any(|t| t.contains("/room/r2") && t.contains("\"d3\"")));
    assert!(!told.lock().unwrap().iter().any(|t| t.contains("/room/r1")), "it was in no room before");

    // A value set by hand gets to the lamp.
    live.apply(lichtwerk_live::Command::SetFixtures { fixtures: vec!["Sofa".into()], values: [("dimmer".to_string(), 1.0.into()), ("color".to_string(), "#ff0000".into())].into(), leds: vec![] }).unwrap();
    wait("red", || told.lock().unwrap().iter().any(|t| t.contains("/light/l1") && t.contains("\"on\":true") && t.contains("\"brightness\":100.0")));

    // The link is kept apart, and there again next time.
    let kept = std::fs::read_to_string(dir.join("hue.json")).unwrap();
    assert!(kept.contains("\"key\": \"me\"") && !std::fs::read_to_string(dir.join("last.json")).unwrap_or_default().contains("\"me\""));
    let (mut h, live) = harness(Show::default());
    h.state_mut().as_mut().unwrap().remember(Some(dir.join("last.json")));
    assert_eq!(live.bridges()[0].0.name, "Living room");
    click(&mut h, "Connections");
    click(&mut h, "Hue lights");
    wait("the bridge", || { h.run_steps(1); h.query_by_label("Unlink").is_some() });
    click(&mut h, "Unlink");
    assert!(live.bridges().is_empty());
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn watch_the_dmx() {
    let (mut h, live) = harness(small());
    live.apply(lichtwerk_live::Command::SetFixtures { fixtures: vec!["L10".into()], values: [("dimmer".to_string(), 0.5.into())].into(), leds: vec![] }).unwrap();
    wait("the values", || live.dmx_now().get(&1).is_some_and(|d| d[0] > 100));
    h.state_mut().as_mut().unwrap().look.monitor = true;
    h.run_steps(3);
    // The first channel; the table says whose it is.
    let at = h.get_by_label("DMX values").rect().min + Vec2::new(45.0, 8.0);
    h.hover_at(at);
    std::thread::sleep(Duration::from_millis(600));
    h.run_steps(5);
    assert!(h.query_by_label_contains("L10: Brightness").is_some(), "tells whose channel it is");
    shot(&mut h, "dmx_monitor");
    // What a desk sends can be watched as well.
    h.state_mut().as_mut().unwrap().midi().dmx(3, &[7; 24]);
    h.run_steps(3);
    click(&mut h, "Universe to watch");
    click(&mut h, "Universe 3, coming in");
    assert!(h.query_by_label("Universe to watch").is_some());
    shot(&mut h, "dmx_monitor_in");
    click(&mut h, "Universe to watch");
    click(&mut h, "Universe 1");
    click(&mut h, "Only the selected lights");
    assert!(h.query_by_label_contains("Select lights in the preview").is_some());
    h.key_press_modifiers(Modifiers::COMMAND, Key::A);
    h.run_steps(3);
    assert!(h.query_by_label("L11, universe 1").is_some());
    shot(&mut h, "dmx_monitor_lights");
}

#[test]
fn the_control_log() {
    let (mut h, live) = harness(small());
    let midi = h.state().as_ref().unwrap().midi();
    live.edit("t", |s| {
        s.midi.push(lichtwerk_core::midi::Binding::new(None, lichtwerk_core::midi::Control::Note { channel: 1, note: 36 }, lichtwerk_core::midi::Action::Cue { cue: Uuid::from_u128(30), how: lichtwerk_core::midi::How::Toggle }));
        Ok(())
    }).unwrap();
    h.state_mut().as_mut().unwrap().toggle_log();
    h.run_steps(3);
    assert!(h.query_by_label_contains("Nothing yet").is_some());
    midi.receive("Launchpad", &[0x90, 36, 100]);
    midi.receive("Launchpad", &[0x90, 40, 100]);
    h.run_steps(3);
    assert!(h.query_by_label("Half on").is_some());
    // From there to the assignment.
    click(&mut h, "Show");
    assert!(h.state().as_ref().unwrap().midi_open);
    h.run_steps(3);
    shot(&mut h, "control_log_found");
    h.state_mut().as_mut().unwrap().midi_open = false;
    h.run_steps(3);
    click(&mut h, "Set a mark");
    midi.dmx(1, &[0]);
    midi.dmx(1, &[9]);
    h.run_steps(3);
    shot(&mut h, "control_log");
    h.get_all_by_label("OSC").next().unwrap().click();
    h.run_steps(3);
    assert!(h.query_by_label("Half on").is_none() && h.query_by_label("Mark").is_some());
    click(&mut h, "Everything");
    h.get_by_label("Find in the log").click();
    h.run_steps(2);
    h.get_by_label("Find in the log").type_text("half");
    h.run_steps(3);
    assert!(h.query_by_label("Half on").is_some() && h.query_by_label("nothing is assigned to this").is_none());
    click(&mut h, "Pause");
    let n = live.log.since(0).unwrap().1.len();
    midi.receive("Launchpad", &[0x90, 36, 100]);
    assert_eq!(live.log.since(0).unwrap().1.len(), n);
    click(&mut h, "Go on");
    click(&mut h, "Clear the log");
    assert!(h.query_by_label_contains("Nothing yet").is_some());
    h.state_mut().as_mut().unwrap().toggle_log();
    assert!(!live.log.is_on());
}

#[test]
fn controls_as_a_file() {
    let file = std::env::temp_dir().join(format!("lichtwerk-test-{}.json", Uuid::new_v4()));
    let (mut h, live) = harness(small());
    live.edit("t", |s| {
        s.midi.push(lichtwerk_core::midi::Binding::new(None, lichtwerk_core::midi::Control::Note { channel: 1, note: 36 }, lichtwerk_core::midi::Action::Cue { cue: Uuid::from_u128(30), how: lichtwerk_core::midi::How::Toggle }));
        Ok(())
    }).unwrap();
    h.run_steps(3);
    h.state_mut().as_mut().unwrap().write_controls(&file);
    let mut other = small();
    other.cues.clear();
    other.pages.clear();
    let (mut h2, live2) = harness(other);
    h2.state_mut().as_mut().unwrap().read_controls(&file);
    assert_eq!((live2.show().midi.len(), live2.show().midi_sets.len()), (0, 2));
    h.state_mut().as_mut().unwrap().read_controls(&file);
    assert_eq!(live.show().midi.iter().map(|b| b.set.as_str()).collect::<Vec<_>>(), ["Standard", "Controls"]);
    h.state_mut().as_mut().unwrap().midi_open = true;
    h.run_steps(3);
    shot(&mut h, "controls_file");
    std::fs::write(&file, "x").unwrap();
    h.state_mut().as_mut().unwrap().read_controls(&file);
    h.run_steps(3);
    assert!(h.query_by_label_contains("no file with controls").is_some());
    std::fs::remove_file(&file).unwrap();
}

#[test]
fn pages_side_by_side() {
    let dir = std::env::temp_dir().join(format!("lichtwerk-test-{}", Uuid::new_v4()));
    std::fs::create_dir_all(&dir).unwrap();
    let (file, book) = (dir.join("club.json"), dir.join("last.json"));
    std::fs::write(&file, serde_json::to_vec(&two_pages()).unwrap()).unwrap();
    let (mut h, live) = harness(Show::default());
    let app = h.state_mut().as_mut().unwrap();
    app.remember(Some(book.clone()));
    app.open(&file);
    app.split_window(None, 2);
    h.run_steps(3);
    assert_eq!(live.pages(), [0, 1]);
    click(&mut h, "Half");
    click(&mut h, "Warm");
    assert_eq!(live.read(|e| e.active_cues().len()), 2, "both give light");
    shot(&mut h, "side_by_side");
    // The same page twice does no harm.
    click(&mut h, "Page 2");
    click(&mut h, "Main");
    assert_eq!((live.pages(), live.read(|e| e.active_cues().len())), (vec![0, 0], 1));
    assert_eq!(h.get_all_by_label("Half").count(), 2);
    click(&mut h, "Page 1");
    click(&mut h, "Band");
    assert_eq!(live.pages(), [1, 0]);

    // A window beside it keeps its own pages, whatever happens to the main one.
    let app = h.state_mut().as_mut().unwrap();
    app.new_live_window();
    app.split_window(Some(0), 3);
    assert_eq!(live.pages(), [1, 0, 1, 1, 1]);
    app.split_window(None, 4);
    assert_eq!(live.pages(), [1, 0, 1, 1, 1, 1, 1]);
    app.split_window(None, 1);
    assert_eq!(live.pages(), [1, 1, 1, 1]);
    app.split_window(Some(0), 2);
    app.split_window(None, 2);
    assert_eq!(live.pages(), [1, 0, 1, 1]);
    h.run_steps(3);
    click(&mut h, "Page 2 in window 2");
    h.get_all_by_label("Main").last().unwrap().click();
    h.run_steps(3);
    assert_eq!(live.pages(), [1, 0, 1, 0]);
    shot(&mut h, "side_by_side_window");
    h.state_mut().as_mut().unwrap().quit();

    let (mut h, live) = harness(Show::default());
    let app = h.state_mut().as_mut().unwrap();
    app.remember(Some(book));
    app.open(&file);
    assert_eq!(live.pages()[1..], [0, 1, 0]);
    app.close_window(0);
    assert_eq!(live.pages()[1..], [0]);
    // To edit, the page needs the room.
    h.run_steps(3);
    click(&mut h, "Edit page");
    assert!(h.query_by_label("Page 2").is_none());
    shot(&mut h, "side_by_side_edit");
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn pulses_and_their_speed() {
    use lichtwerk_core::own::*;
    let mut p = Own { name: "Beam".into(), parts: ["dimmer", "strobe", "frost"].map(Part::new).into(), ..Own::default() };
    p.parts[1].slots = vec![Slot::new(0, 9, "open"), Slot::new(10, 99, "strobe"), Slot::new(100, 199, "pulseOpening"), Slot::new(200, 255, "randomStrobe")];
    p.parts[2].slots = vec![Slot::new(0, 99, ""), Slot::new(100, 199, "pulseIncreasing"), Slot::new(200, 255, "pulseDecreasing")];
    let mut s = small();
    let beam = s.add_lights(patch::NewLights { profile: p.build().unwrap(), mode: 0, name: "Beam 1".into(), count: 1, pixels: 1, universe: 1, address: 20 }).unwrap()[0];
    let (mut h, live) = harness(s);
    let hand = |p: Prop| live.read(|e| e.overrides.get(&beam).and_then(|l| l.all.get(&p).cloned()));
    let other = |s: &str| Prop::Other(s.into());
    let settle = |h: &mut Harness<'static, Option<App>>| {
        live.settle(Duration::from_millis(60));
        h.run_steps(3);
    };
    let right = |h: &mut Harness<'static, Option<App>>, slider: &str| {
        h.get_by_role_and_label(Role::Slider, slider).focus();
        h.run_steps(2);
        h.key_press(Key::ArrowRight);
        h.run_steps(3);
    };
    click(&mut h, "Design");
    h.get_by_label("Beam 1").click();
    h.run_steps(3);
    assert!(h.query_by_role_and_label(Role::Slider, "Pulse speed").is_none() && h.query_by_role_and_label(Role::Slider, "Frost pulse speed").is_none(), "only when something pulses");
    for (now, to) in [("Closed", "Pulse, opening"), ("No pulse", "Pulse, falling")] {
        h.get_by_value(now).click();
        h.run_steps(4);
        click(&mut h, to);
        settle(&mut h);
    }
    right(&mut h, "Pulse speed");
    right(&mut h, "Frost pulse speed");
    assert!(matches!(hand(other("shutterPulseSpeed")), Some(Value::Num(v)) if v > 1.0));
    assert!(matches!(hand(other("frostPulseSpeed")), Some(Value::Num(v)) if v > 1.0));
    assert_eq!(hand(other("frostState")), Some(Value::State("pulseDecreasing".into())));
    settle(&mut h);
    shot(&mut h, "pulses");
    h.get_by_value("Pulse, opening").click();
    h.run_steps(4);
    click(&mut h, "Random strobe");
    settle(&mut h);
    h.get_by_role_and_label(Role::Slider, "Speed");
    right(&mut h, "Frost");
    assert_eq!(hand(other("frostState")), Some(Value::State("linear".into())), "the slider ends the pulse");
}

/// Goes through the app in German, also with things that come from the engine.
#[test]
fn speaks_german() {
    use crate::lang::{say, speak, t, Lang};
    speak(Lang::German);
    let dir = std::env::temp_dir().join(format!("lichtwerk-test-{}", Uuid::new_v4()));
    let settings = dir.join("settings.json");
    let (mut h, live) = harness(stage_show());
    h.state_mut().as_mut().unwrap().welcome(Some(settings.clone()));
    // Narrow windows are where long words hurt, and no step may push things around.
    let palette = |h: &Harness<'static, Option<App>>| h.get_by_label("Neuer Effekt").rect();
    click(&mut h, "Neuer Effekt");
    click(&mut h, "Regenbogen");
    let before = palette(&h);
    click(&mut h, "Neue Sequenz");
    h.run_steps(20);
    assert_eq!(palette(&h).width(), before.width(), "the palette keeps its width");
    let names: Vec<String> = live.show().presets.values().map(|p| p.name.clone()).collect();
    assert!(names.contains(&"Regenbogen".into()) && names.contains(&"Neue Sequenz".into()), "{names:?}");
    shot(&mut h, "german_sequence");
    for tab in ["Design", "Live", "Patch"] {
        click(&mut h, tab);
        shot(&mut h, &format!("german_{tab}"));
    }
    // Sentences from elsewhere, with names in them and counted.
    let e = live.edit("x", |s| { let i = s.fixtures[0].id; s.group_lights(&[i], "") }).unwrap_err();
    assert_ne!(say(&e), e);
    let twice = say(&format!("{e} (3x)"));
    assert_eq!(twice, format!("{} (3x)", say(&e)));
    assert_eq!(t("Clear"), "Zurücksetzen");
    let sheet = live.show().patch_sheet_in(&|s| say(s));
    assert!(sheet.windows(12).any(|w| w == b"(Universum 1"), "the printed list too");
    // Back to English at once, and still after a restart.
    click(&mut h, "Ansicht");
    click(&mut h, "English");
    h.get_by_label("New effect");
    assert_eq!(crate::lang::chosen(&settings), Some(Lang::English));
    click(&mut h, "View");
    click(&mut h, "Deutsch");
    assert_eq!(crate::lang::chosen(&settings), Some(Lang::German));
    std::fs::remove_dir_all(&dir).unwrap();
}

/// An AI service that gives these answers.
pub fn pretend_ai(answers: Vec<serde_json::Value>) -> String {
    let server = tiny_http::Server::http("127.0.0.1:0").unwrap();
    let at = server.server_addr().to_ip().unwrap();
    std::thread::spawn(move || {
        let mut answers = answers.into_iter();
        for r in server.incoming_requests() {
            let body = if r.url().ends_with("/models") {
                serde_json::json!({ "data": [{ "id": "small-model", "created": 1 }, { "id": "large-model", "created": 2 }] }).to_string()
            } else {
                let Some(d) = answers.next() else { return };
                let end = if d["tool_calls"].is_null() { "stop" } else { "tool_calls" };
                format!("data: {}\n\ndata: [DONE]\n\n", serde_json::json!({ "choices": [{ "delta": d, "finish_reason": end }] }))
            };
            let _ = r.respond(tiny_http::Response::from_string(body));
        }
    });
    format!("http://{at}/v1")
}

pub fn ai_uses(tool: &str, args: serde_json::Value) -> serde_json::Value {
    serde_json::json!({ "tool_calls": [{ "index": 0, "id": "c1", "function": { "name": tool, "arguments": args.to_string() } }] })
}

/// Lets things happen on the other side, and draws.
pub fn sees(h: &mut Harness<'static, Option<App>>, label: &str) {
    let start = Instant::now();
    while h.query_by_label_contains(label).is_none() {
        if start.elapsed() > Duration::from_secs(5) {
            if let Ok(shots) = std::env::var("LICHTWERK_SHOTS") {
                h.render().unwrap().save(format!("{shots}/missing.png")).unwrap();
            }
            panic!("no \"{label}\"");
        }
        std::thread::sleep(Duration::from_millis(10));
        h.run_steps(1);
    }
    h.run_steps(2);
}

#[test]
fn chats_with_an_assistant() {
    let shot = |h: &mut Harness<'static, Option<App>>, name: &str| if let Ok(shots) = std::env::var("LICHTWERK_SHOTS") {
        h.render().unwrap().save(format!("{shots}/{name}.png")).unwrap();
    };
    let dir = std::env::temp_dir().join(format!("lichtwerk-assistant-{}", Uuid::new_v4()));
    let file = dir.join("assistant.json");
    let (mut h, live) = harness(small());
    h.state_mut().as_mut().unwrap().remember_assistant(Some(file.clone()));
    let at = pretend_ai(vec![
        ai_uses("switch_cue", serde_json::json!({ "cue": "Half", "on": true })),
        serde_json::json!({ "content": "**Half** is on now:\n- L10 at 50 %\n- L11 is off" }),
        ai_uses("delete_cue", serde_json::json!({ "cue": "Half" })),
        serde_json::json!({ "content": "Then it stays." }),
    ]);

    // Nothing is connected yet.
    click(&mut h, "Assistant");
    h.get_by_label("With a key of your own");
    shot(&mut h, "assistant_setup");
    h.get_by_label("Another service").scroll_to_me();
    h.run_steps(3);
    click(&mut h, "Another service");
    h.get_by_label("Address, such as https://example.com/v1").click();
    h.run_steps(2);
    h.get_by_label("Address, such as https://example.com/v1").type_text("http://example.com/v1");
    h.run_steps(2);
    h.get_by_label("Key, if it needs one").click();
    h.run_steps(2);
    h.get_by_label("Key, if it needs one").type_text("secret");
    h.run_steps(2);
    click(&mut h, "Connect");
    h.get_by_label_contains("has to start with https://");
    shot(&mut h, "assistant_key");
    let field = h.get_by_label("Address, such as https://example.com/v1");
    field.click();
    h.run_steps(2);
    h.key_press_modifiers(Modifiers::COMMAND, Key::A);
    h.run_steps(2);
    h.get_by_label("Address, such as https://example.com/v1").type_text(&at);
    h.run_steps(2);
    click(&mut h, "Connect");
    sees(&mut h, "Stays on this computer");

    // The key is in no file of ours.
    let kept = std::fs::read_to_string(&file).unwrap();
    assert!(kept.contains("large-model") && !kept.contains("secret"), "{kept}");
    click(&mut h, "Model");
    click(&mut h, "small-model");

    // A letter typed here is no shortcut.
    h.get_by_label("Write to the assistant").click();
    h.run_steps(2);
    h.get_by_label("Write to the assistant").type_text("Blue, please");
    h.run_steps(2);
    h.key_press(Key::Enter);
    sees(&mut h, "Don't allow");
    assert!(!live.read(|e| e.blackout));
    assert_eq!(level(&live, 10), 0.0);
    h.get_by_label("Switch on Half");
    shot(&mut h, "assistant_asks");
    click(&mut h, "Allow");
    sees(&mut h, "L10 at 50");
    wait("cue", || level(&live, 10) == 0.5);
    shot(&mut h, "assistant_answer");

    h.get_by_label("Write to the assistant").type_text("Delete it");
    h.run_steps(2);
    click(&mut h, "Send");
    sees(&mut h, "Don't allow");
    click(&mut h, "Don't allow");
    sees(&mut h, "Then it stays.");
    h.get_by_label("Delete the cue Half: not allowed");
    assert!(live.show().cues.contains_key(&Uuid::from_u128(30)));

    click(&mut h, "New chat");
    h.get_by_label("What can my lights do?");
    // Nobody chats while the window is locked.
    live.set_guard(lichtwerk_live::Guard::NoEdits);
    h.run_steps(3);
    assert!(h.query_by_label("Write to the assistant").is_none());
    live.set_guard(lichtwerk_live::Guard::Open);
    h.run_steps(3);

    // Without a service it asks for one again.
    click(&mut h, "Model");
    click(&mut h, "Change service…");
    click(&mut h, "Disconnect 127.0.0.1");
    assert!(!std::fs::read_to_string(&file).unwrap().contains("127.0.0.1"));
    h.get_by_label("With a key of your own");
    click(&mut h, "Close the assistant");
    assert!(h.query_by_label("With a key of your own").is_none());
    std::fs::remove_dir_all(&dir).unwrap();
}
