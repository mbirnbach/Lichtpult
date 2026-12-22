//! The whole library, if you have it: `OFL_ZIP=all.zip cargo test -p lichtwerk-ofl`.

use lichtwerk_core::{patch::NewLights, *};
use std::{collections::BTreeMap, sync::Arc, time::Instant};

#[test]
fn every_light_of_the_library() {
    let Some(zip) = std::env::var_os("OFL_ZIP") else { return };
    let start = Instant::now();
    let found = lichtwerk_ofl::read(&std::fs::read(zip).unwrap()).unwrap();
    println!("{} light types in {:?}, not read: {:#?}", found.types.len(), start.elapsed(), found.problems);
    let mut odd: Vec<String> = vec![];
    let mut resting: BTreeMap<String, usize> = BTreeMap::new();
    let mut modes = 0;
    for p in &found.types {
        let name = format!("{} {}", p.manufacturer, p.name);
        if let Some(c) = p.comments.as_ref().and_then(|c| c.split("Not controllable yet: ").nth(1)) {
            c.trim_end_matches('.').split(", ").for_each(|c| *resting.entry(c.into()).or_default() += 1);
        }
        for (i, m) in p.modes.iter().enumerate() {
            modes += 1;
            let mut s = Show::default();
            let id = match s.add_lights(NewLights { profile: p.clone(), mode: i, name: "L".into(), count: 1, pixels: 1, universe: 1, address: 0 }) {
                Ok(id) => id[0],
                Err(e) => { odd.push(format!("{name} {i}: cannot be added: {e}")); continue }
            };
            let mut e = Engine::new(Arc::new(s));
            let dark = e.tick(0.0)[&1];
            let on: Props = [(Prop::Dimmer, Value::Num(1.0)), (Prop::Color, Value::Rgb([1.0; 3])), (Prop::Fog, Value::Num(1.0)), (Prop::WarmWhite, Value::Num(1.0)), (Prop::CoolWhite, Value::Num(1.0)), (Prop::Amber, Value::Num(1.0)), (Prop::Ultraviolet, Value::Num(1.0))].into_iter().collect();
            e.overrides.insert(id, FixtureLook { all: on, ..Default::default() });
            let lit = e.tick(1.0)[&1];
            let light = |c: &Channel| matches!(c.function, Function::Dimmer | Function::Color(_) | Function::Fog | Function::Shutter);
            if !m.channels.iter().any(light) {
                odd.push(format!("{name} [{}]: nothing turns it on", p.mode_label(i)));
            } else if dark == lit && m.channels.iter().any(|c| matches!(c.function, Function::Dimmer | Function::Color(_))) {
                odd.push(format!("{name} [{}]: on looks like off", p.mode_label(i)));
            }
            for c in &m.channels {
                if c.function == Function::Shutter && c.ranges[0].state.as_deref().is_some_and(|s| s != "open" && s != "closed") {
                    odd.push(format!("{name} [{}]: shutter rests on {:?}", p.mode_label(i), c.ranges[0]));
                }
                if c.function == Function::Dimmer && (c.ranges[0].from.abs_diff(c.ranges[0].to) < 60 || c.ranges[0].from > 20) {
                    odd.push(format!("{name} [{}]: short dimmer {:?}", p.mode_label(i), c.ranges[0]));
                }
            }
        }
    }
    odd.dedup();
    println!("{modes} modes, {} odd", odd.len());
    odd.iter().for_each(|o| println!("  {o}"));
    let mut r: Vec<_> = resting.into_iter().collect();
    r.sort_by_key(|r| std::cmp::Reverse(r.1));
    println!("resting: {:?}", &r[..r.len().min(50)]);
    assert!(found.problems.is_empty() && found.types.len() > 600);
}
