//! The whole library, if you have it: `OFL_ZIP=all.zip cargo test -p lichtpult-ofl`.

use lichtpult_core::{patch::NewLights, *};
use std::{collections::BTreeMap, sync::Arc, time::Instant};

#[test]
fn every_light_of_the_library() {
    let Some(zip) = std::env::var_os("OFL_ZIP") else { return };
    let start = Instant::now();
    let found = lichtpult_ofl::read(&std::fs::read(zip).unwrap()).unwrap();
    println!("{} light types in {:?}, not read: {:#?}", found.types.len(), start.elapsed(), found.problems);
    let mut odd: Vec<String> = vec![];
    let mut resting: BTreeMap<String, usize> = BTreeMap::new();
    let mut modes = 0;
    let mut unusual = vec![];
    for p in &found.types {
        let name = format!("{} {}", p.manufacturer, p.name);
        if let Some(c) = p.comments.as_ref().and_then(|c| c.split("Not controllable yet: ").nth(1)) {
            c.trim_end_matches('.').split(", ").for_each(|c| *resting.entry(c.into()).or_default() += 1);
        }
        for (i, m) in p.modes.iter().enumerate() {
            modes += 1;
            // Every one can be the start of a type of one's own, with the same channels.
            match lichtpult_core::own::Own::read(p, i) {
                Ok(own) => {
                    let new = own.build().map(|n| n.modes[0].channels.clone()).unwrap_or_default();
                    let one = m.channels.iter().all(|c| c.beams.iter().all(|b| *b == 0));
                    let key = |c: &[Channel]| {
                        let mut all: Vec<_> = c.iter().filter(|c| !matches!(c.function, Function::Unsupported(_)))
                            .map(|c| (c.offset, format!("{:?} {:?} {:?}", c.function, if one { &[][..] } else { &c.beams[..] }, c.ranges))).collect();
                        all.sort();
                        all
                    };
                    match own.build() {
                        Err(e) => unusual.push(format!("{name} {i}: {e}")),
                        Ok(_) => assert_eq!(key(&new), key(&m.channels), "{name} {i}"),
                    }
                }
                Err(e) => unusual.push(format!("{name} {i}: {e}")),
            }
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
    let channels = || found.types.iter().flat_map(|p| &p.modes).flat_map(|m| &m.channels);
    let settings = channels().filter(|c| matches!(c.function, Function::Extra(_))).count();
    let mut told: BTreeMap<&str, usize> = BTreeMap::new();
    channels().filter(|c| c.function == Function::Command).flat_map(|c| &c.ranges).filter_map(|r| r.state.as_deref()).for_each(|s| *told.entry(s).or_default() += 1);
    println!("{settings} settings, commands {told:?}");
    let changing = found.types.iter().filter(|p| p.modes.iter().flat_map(|m| &m.channels).any(|c| c.when.is_some())).count();
    println!("{changing} light types whose programs give channels another job");
    assert!(changing > 60);
    println!("{} moving speeds", channels().filter(|c| c.function == Function::MoveSpeed).count());
    assert!(told["lampOn"] > 20 && told["lampOff"] > 20 && settings > 2000);
    println!("{modes} modes, {} odd", odd.len());
    odd.iter().for_each(|o| println!("  {o}"));
    println!("{} modes cannot be copied", unusual.len());
    unusual.iter().for_each(|o| println!("  copy: {o}"));
    assert!(unusual.len() < 10);
    let mut r: Vec<_> = resting.into_iter().collect();
    r.sort_by_key(|r| std::cmp::Reverse(r.1));
    println!("resting: {:?}", &r[..r.len().min(50)]);
    assert!(found.problems.is_empty() && found.types.len() > 600);
}
