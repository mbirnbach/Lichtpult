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
