//! Effects for other lights, templates, finding presets and lights.

use lichtwerk_core::{effect::*, patch::*, pattern::Pattern, *};
use std::collections::BTreeSet;
use uuid::Uuid;

fn add(s: &mut Show, what: &str, mode: usize, name: &str, count: u16, pixels: u16) -> Vec<Uuid> {
    let profile = generic().into_iter().find(|p| p.name == what).unwrap();
    let (universe, address) = s.free_address(200);
    s.add_lights(NewLights { profile, mode, name: name.into(), count: count.into(), pixels, universe, address }).unwrap()
}

fn set(v: &[Uuid]) -> BTreeSet<Uuid> {
    v.iter().copied().collect()
}

fn near(a: Option<f64>, b: f64) -> bool {
    a.is_some_and(|a| (a - b).abs() < 1e-9)
}

#[test]
fn an_effect_fits_other_lights_and_keeps_its_timing() {
    let mut s = Show::default();
    let pars = add(&mut s, "LED PAR", 7, "Par 1", 8, 1);
    let heads = add(&mut s, "Moving head", 1, "Head 1", 4, 1);
    let strip = add(&mut s, "LED strip", 0, "Strip 1", 1, 10);
    let mut wave = s.ready_effect("wave", &set(&pars)).unwrap();
    wave.set_spread(0.5);
    let e = s.fit_effect(&wave, &set(&heads)).unwrap();
    assert_eq!(e.lights(), set(&heads));
    assert!(near(e.spread(), 0.5), "half a round over four lights as over eight");
    // A strip alone runs LED by LED.
    let e = s.fit_effect(&wave, &set(&strip)).unwrap();
    assert_eq!(e.fixtures.len(), 10);
    assert!(near(e.spread(), 0.5));
    // One streak at a time stays that.
    let run = s.ready_effect("running", &set(&pars)).unwrap();
    let EffectShape::Pattern { pattern: Pattern::Rain { length, distance, .. }, .. } = s.fit_effect(&run, &set(&heads)).unwrap().shape else { panic!() };
    assert_eq!(length + distance, 4.0);
    // Only lights that can move move.
    let circle = s.ready_effect("circle", &set(&heads)).unwrap();
    assert!(s.fit_effect(&circle, &set(&pars)).is_err());
    assert_eq!(s.fit_effect(&circle, &set(&[pars[0], heads[2]])).unwrap().lights(), set(&heads[2..3]));
    // Imported effects have no order of their own.
    let mut old = wave.clone();
    old.order = None;
    assert!(near(s.fit_effect(&old, &set(&heads)).unwrap().spread(), 0.5));
    // Zoom is no kind of its own, but not every light has one.
    if let EffectShape::Level { prop, .. } = &mut old.shape {
        *prop = Prop::Zoom;
    }
    assert!(s.fit_effect(&old, &set(&pars)).is_err());
}

#[test]
fn copied_effects_are_independent() {
    let mut s = Show::default();
    let pars = add(&mut s, "LED PAR", 7, "Par 1", 8, 1);
    let heads = add(&mut s, "Moving head", 1, "Head 1", 4, 1);
    let e = s.ready_effect("rainbow", &set(&pars)).unwrap();
    let mut p = Preset { name: "Rainbow".into(), body: PresetBody::Look { look: Look::new(), effects: vec![e] } };
    s.set_lit(&mut p, true);
    let a = s.add_preset("Rainbow", p.body, None).unwrap();
    assert!(s.effects_of(heads[0], &[a]).effects.is_empty());
    let c = s.effects_of(pars[3], &[a]);
    assert!(c.effects.len() == 1 && c.lit);
    let before = s.presets[&a].clone();
    let b = s.add_copied(&c, "Rainbow", &set(&heads)).unwrap();
    assert_eq!(s.presets[&a], before);
    assert_ne!(s.presets[&b].name, "Rainbow", "two of one name would be confusing");
    assert!(s.presets[&b].lit());
    assert_eq!(s.presets[&b].effect_lights(), set(&heads));
}

#[test]
fn templates_need_no_lights() {
    let mut s = Show::default();
    let pars = add(&mut s, "LED PAR", 7, "Par 1", 8, 1);
    let mut e = s.ready_effect("wave", &set(&pars)).unwrap();
    e.arrange(&s, &set(&pars), Order { by: By::RightToLeft, start: Start::Centre, leds: false });
    e.set_spread(0.5);
    let id = s.save_template(" Swell ", &e).unwrap();
    assert_eq!(s.templates[0].name, "Swell");
    s.save_template("swell", &e).unwrap();
    assert_ne!(s.templates[1].name.to_lowercase(), "swell");
    assert!(s.save_template(" ", &e).is_err());
    assert!(s.rename_template(id, &s.templates[1].name.clone()).is_err());
    s.rename_template(id, "Tide").unwrap();
    // Saved and opened again, after its lights were removed.
    s.remove_lights(&pars);
    let mut s: Show = serde_json::from_str(&serde_json::to_string(&s).unwrap()).unwrap();
    let new = add(&mut s, "LED PAR", 7, "New 1", 5, 1);
    let fit = s.fit_effect(&s.templates[0].effect, &set(&new)).unwrap();
    assert_eq!(fit.order, e.order);
    assert!(near(fit.spread(), 0.5));
    assert_eq!(fit.lights(), set(&new));
    s.remove_template(id).unwrap();
    assert!(s.remove_template(id).is_err() && s.templates.len() == 1);
}

#[test]
fn lights_by_typing() {
    let mut s = Show::default();
    let ids = add(&mut s, "Dimmer", 0, "X", 14, 1);
    let names = ["PL1", "PL2", "PL3", "MH1", "MH2", "MH10", "MH 12", "PR3", "PR2", "PR1", "Spot 01", "Überlicht", "2x4", "PL10"];
    for (id, n) in ids.iter().zip(names) {
        s.fixtures.iter_mut().find(|f| f.id == *id).unwrap().name = n.into();
    }
    let hits = |t: &str| {
        let mut v: Vec<&str> = s.lights_typed(t).iter().map(|id| names[ids.iter().position(|i| i == id).unwrap()]).collect();
        v.sort();
        v
    };
    // The examples of the manual, and lights with two digits.
    assert_eq!(hits("m"), ["MH 12", "MH1", "MH10", "MH2"]);
    assert_eq!(hits("mh2"), ["MH2"]);
    assert_eq!(hits("mh1"), ["MH1"]);
    assert_eq!(hits("mh12"), ["MH 12"]);
    assert_eq!(hits("PL"), ["PL1", "PL10", "PL2", "PL3"]);
    assert_eq!(hits("p1"), ["PL1", "PR1"]);
    assert_eq!(hits("spot1"), ["Spot 01"]);
    assert_eq!(hits("spot 0"), ["Spot 01"]);
    assert_eq!(hits("ü"), ["Überlicht"]);
    assert_eq!(hits("2x"), ["2x4"]);
    assert!(hits("z").is_empty() && hits(" ").is_empty());
    let order: Vec<_> = s.lights_by_name().iter().map(|id| names[ids.iter().position(|i| i == id).unwrap()]).collect();
    let at = |n| order.iter().position(|x| *x == n).unwrap();
    assert!(at("MH2") < at("MH10") && at("PL3") < at("PL10"));
}
