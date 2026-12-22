//! Real projects contain third-party data and are not in the repository.
//! Point LIGHTKEY_PROJECTS at a folder of .lightkeyproj files to check them.

use lichtwerk_core::Engine;
use std::sync::Arc;

#[test]
fn rejects_other_files() {
    assert!(lichtwerk_lightkey::import("x", b"").is_err());
    assert!(lichtwerk_lightkey::import("x", b"{\"a\": 1}").is_err());
}

#[test]
fn local_projects_import_and_play() {
    let Ok(dir) = std::env::var("LIGHTKEY_PROJECTS") else {
        eprintln!("LIGHTKEY_PROJECTS not set, skipping");
        return;
    };
    let mut seen = 0;
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.extension().is_none_or(|e| e != "lightkeyproj") {
            continue;
        }
        seen += 1;
        let read = lichtwerk_lightkey::import("test", &std::fs::read(&path).unwrap()).unwrap();
        // Not every cue has a Live Trigger, but none may get lost.
        assert!(!read.warnings.iter().any(|w| w.starts_with("MIDI")), "{path:?} {:?}", read.warnings);
        let show = read.show;
        for b in &show.midi {
            if let Some(cue) = b.action.cue() {
                assert!(show.cues.contains_key(&cue), "{path:?}");
            }
        }
        assert!(!show.fixtures.is_empty());
        assert_eq!(show.patch_problems(), Vec::<String>::new(), "{path:?}");
        assert!(show.fixtures.iter().all(|f| f.placement.is_some()));
        // Each cue belongs to exactly one place.
        let mut placed: Vec<_> = show.pages.iter().flat_map(|p| p.cues.iter().chain(&p.cuelist)).collect();
        placed.sort();
        assert_eq!(placed, show.cues.keys().collect::<Vec<_>>(), "{path:?}");
        // Editing sees the same groups and frames as the import.
        let mut same = show.clone();
        for (i, p) in show.pages.iter().enumerate() {
            same.place_buttons(i, &p.buttons.iter().map(|b| (b.cue, b.rect)).collect::<Vec<_>>()).unwrap();
            for (a, b) in p.frames.iter().zip(&same.pages[i].frames) {
                assert_eq!((&a.cues, a.rect), (&b.cues, b.rect), "{path:?} {}", a.name);
            }
        }
        assert_eq!(show.cues, same.cues, "{path:?}");
        let cues: Vec<_> = show.cues.keys().copied().collect();
        let mut e = Engine::new(Arc::new(show));
        for c in cues {
            e.activate(c, 0.0, None);
            e.tick(0.1);
            e.tick(3.7);
            e.deactivate(c, 4.0, Some(0.0));
            e.tick(4.0);
        }
    }
    assert!(seen > 0, "no projects found");
}

#[test]
fn drawings_on_the_plan_come_along() {
    let Ok(dir) = std::env::var("LIGHTKEY_PROJECTS") else { return };
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.extension().is_none_or(|e| e != "lightkeyproj") {
            continue;
        }
        let read = lichtwerk_lightkey::import("test", &std::fs::read(&path).unwrap()).unwrap();
        for o in &read.show.stage {
            println!("{:?} {:?} {:?} at {:.0},{:.0} size {:.0}x{:.0} turned {:.0} line {} picture {:?}",
                path.file_stem().unwrap(), o.kind, o.name, o.x, o.y, o.size.0, o.size.1, o.rotation_deg, o.line.len(), o.picture);
        }
        println!("{:?}", read.warnings);
        assert!(!read.show.stage.is_empty());
        for f in &read.show.fixtures {
            if let Some(t) = read.show.truss_of(f) { println!("{} hangs on {}", f.name, t.name); }
        }
    }
}

#[test]
fn fade_curves_come_along() {
    let Ok(dir) = std::env::var("LIGHTKEY_PROJECTS") else { return };
    let mut all = 0;
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.extension().is_none_or(|e| e != "lightkeyproj") {
            continue;
        }
        let read = lichtwerk_lightkey::import("test", &std::fs::read(&path).unwrap()).unwrap();
        assert!(!read.warnings.iter().any(|w| w.contains("fade curve")), "{:?}", read.warnings);
        for c in read.show.cues.values() {
            for curve in [&c.fade_in_curve, &c.fade_out_curve].into_iter().flatten() {
                curve.check_fade().unwrap();
                all += 1;
            }
        }
    }
    println!("{all} fade curves");
    assert!(all > 0);
}

/// The moving head of the demo project has every gobo twice, still and shaking.
#[test]
fn gobos_shake() {
    use lichtwerk_core::*;
    let Some(dir) = std::env::var_os("LIGHTKEY_PROJECTS") else { return };
    let Some(path) = std::fs::read_dir(dir).unwrap().flatten().map(|f| f.path()).find(|p| p.to_string_lossy().contains("Demo Project")) else { return };
    let show = lichtwerk_lightkey::import("Demo", &std::fs::read(path).unwrap()).unwrap().show;
    let f = show.fixtures.iter().find(|f| show.mode(f).is_some_and(|(_, m)| m.channels.iter().any(|c| c.function == Function::Gobo(0)))).unwrap().clone();
    let mut e = Engine::new(std::sync::Arc::new(show));
    let mut gobo = |more: &[(&str, Value)]| {
        let all = more.iter().map(|(k, v)| (Prop::from(k.to_string()), v.clone())).collect();
        e.overrides.insert(f.id, FixtureLook { all, ..Default::default() });
        e.tick(0.0)[&f.universe][f.address as usize + 10]
    };
    let state = |s: &str| Value::State(s.into());
    let heart = ("gobo1", state("builtin.symbol_40_heart2"));
    assert_eq!(gobo(&[heart.clone()]), 87);
    let shaking = gobo(&[heart, ("goboShakeMode1", state("shaking")), ("goboShakeSpeed1", Value::Num(10.0))]);
    assert_eq!(shaking, 207);
    assert!(gobo(&[("gobo1", state("cycleCW"))]) >= 240);
}

#[test]
fn sliders_come_along() {
    let Ok(dir) = std::env::var("LIGHTKEY_PROJECTS") else { return };
    let path = std::fs::read_dir(dir).unwrap().flatten().map(|f| f.path()).find(|p| p.to_string_lossy().contains("Demo Project")).unwrap();
    let show = lichtwerk_lightkey::import("demo", &std::fs::read(path).unwrap()).unwrap().show;
    use lichtwerk_core::Modifier::*;
    let of: Vec<_> = show.all_modifiers().filter(|m| !m.values.is_empty()).collect();
    let all: std::collections::BTreeSet<_> = of.iter().flat_map(|m| m.values.keys().copied()).collect();
    assert_eq!(all, [Speed, BeatMultiplier, FadeTime, Dimmer, Hue].into());
    // They start where they change nothing.
    assert!(of.iter().all(|m| m.values.iter().all(|(k, v)| *v == k.neutral())));
}

#[test]
fn cues_for_the_start() {
    let Ok(dir) = std::env::var("LIGHTKEY_PROJECTS") else { return };
    for (name, n) in [("Demo Project", 5), ("Effects Showcase", 3)] {
        let path = std::fs::read_dir(&dir).unwrap().flatten().map(|f| f.path()).find(|p| p.to_string_lossy().contains(name)).unwrap();
        let read = || lichtwerk_lightkey::import("x", &std::fs::read(&path).unwrap()).unwrap().show;
        let show = read();
        assert_eq!(show.cues.values().filter(|c| c.startup).count(), n, "{name}");
        // What was on can be found again after the next import.
        let ids = |s: &lichtwerk_core::Show| s.cues.values().map(|c| c.modifiers.id).chain(s.pages.iter().flat_map(|p| p.frames.iter().map(|f| f.modifiers.id))).collect::<Vec<_>>();
        assert_eq!(ids(&show), ids(&read()));
        let unique: std::collections::BTreeSet<_> = ids(&show).into_iter().collect();
        assert_eq!(unique.len(), ids(&show).len());
    }
}

#[test]
fn groups_and_favorites_come_along() {
    let Ok(dir) = std::env::var("LIGHTKEY_PROJECTS") else { return };
    for f in std::fs::read_dir(dir).unwrap().flatten().map(|f| f.path()).filter(|p| p.extension().is_some_and(|e| e == "lightkeyproj")) {
        let show = lichtwerk_lightkey::import("x", &std::fs::read(&f).unwrap()).unwrap().show;
        assert_eq!((show.groups.len(), show.favorites.len()), (3, 9), "{f:?}");
        assert!(show.groups.iter().all(|g| g.lights.len() > 1 && !g.name.is_empty()));
        use lichtwerk_core::{Prop, Value};
        assert_eq!(show.favorites[0][&Prop::Color], Value::Rgb([1.0; 3]));
        assert_eq!(show.favorites[1][&Prop::Color], Value::Rgb([1.0, 0.0, 0.0]));
    }
}

#[test]
fn cues_know_the_end_and_the_lock() {
    let Ok(dir) = std::env::var("LIGHTKEY_PROJECTS") else { return };
    for f in std::fs::read_dir(dir).unwrap().flatten().map(|f| f.path()).filter(|p| p.extension().is_some_and(|e| e == "lightkeyproj")) {
        let mut root: plist::Value = plist::from_bytes(&std::fs::read(&f).unwrap()).unwrap();
        // No project at hand uses them, so switch both on for every cue.
        for o in root.as_dictionary_mut().unwrap()["$objects".into()].as_array_mut().unwrap() {
            if let Some(d) = o.as_dictionary_mut().filter(|d| d.contains_key("activateAtShutdown")) {
                d.insert("activateAtShutdown".into(), true.into());
                d.insert("requiresUnlockedApp".into(), true.into());
            }
        }
        let mut bytes = vec![];
        root.to_writer_binary(&mut bytes).unwrap();
        let show = lichtwerk_lightkey::import("x", &bytes).unwrap().show;
        let listed = |c: &uuid::Uuid| show.pages.iter().any(|p| p.cuelist.contains(c));
        assert!(show.cues.values().all(|c| c.shutdown == !listed(&c.id) && c.guarded == !listed(&c.id)));
        assert!(show.pages.iter().all(|p| p.groups.is_empty()), "the list has no groups");
    }
}

/// Presets of a Lightkey project for a small rig of other lights.
#[test]
fn presets_of_local_projects_fit_other_lights() {
    let Ok(dir) = std::env::var("LIGHTKEY_PROJECTS") else { return };
    use lichtwerk_core::{patch::{generic, NewLights}, Show};
    for path in std::fs::read_dir(dir).unwrap().map(|e| e.unwrap().path()).filter(|p| p.extension().is_some_and(|e| e == "lightkeyproj")) {
        let from = lichtwerk_lightkey::import("test", &std::fs::read(&path).unwrap()).unwrap().show;
        let mut s = Show::default();
        for (n, mode) in [("LED PAR", 7), ("Moving head", 1)] {
            let profile = generic().into_iter().find(|p| p.name == n).unwrap();
            let (universe, address) = s.free_address(200);
            s.add_lights(NewLights { profile, mode, name: format!("{n} 1"), count: 4, pixels: 1, universe, address }).unwrap();
        }
        let (pairs, all) = (s.pair_lights(&from), from.presets.keys().copied().collect());
        let t = s.take_presets(&from, &all, &pairs).unwrap();
        println!("{t:?}");
        assert_eq!(t.presets + t.known + t.empty, from.presets.len(), "{path:?}");
        assert!(t.presets > from.presets.len() / 2, "{t:?}");
        let ids: std::collections::BTreeSet<_> = s.fixtures.iter().map(|f| f.id).collect();
        let presets: Vec<_> = s.presets.keys().copied().collect();
        let text = serde_json::to_string(&s.presets).unwrap();
        assert!(from.fixtures.iter().all(|f| !text.contains(&f.id.to_string())), "no light of the other show is left");
        let mut e = Engine::new(Arc::new(s));
        for p in presets {
            e.activate_preset(p, 0.0, 0.0);
            e.tick(0.7);
            assert!(e.resolved().keys().all(|f| ids.contains(f)));
            e.deactivate_preset(p, 1.0, 0.0);
        }
    }
}
