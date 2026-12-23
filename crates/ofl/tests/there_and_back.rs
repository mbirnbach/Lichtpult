//! What we write as MVR and GDTF comes back the same. All light types of the
//! Open Fixture Library go through it if `OFL_ZIP` names the file.

use lichtpult_core::{patch::NewLights, *};
use std::collections::BTreeMap;

/// Offsets with their jobs, and what each value stands for. What channels do
/// during a built-in program is not written.
fn jobs(m: &Mode) -> BTreeMap<u16, Vec<String>> {
    let m = &Mode { channels: m.channels.iter().filter(|c| c.when.is_none()).cloned().collect(), ..m.clone() };
    // Beams that only ever act together count as one.
    let count = m.channels.iter().flat_map(|c| &c.beams).max().map_or(1, |b| b + 1);
    let mut marks: Vec<Vec<usize>> = vec![];
    let number: Vec<usize> = (0..count).map(|b| {
        let mark: Vec<usize> = m.channels.iter().enumerate().filter(|(_, c)| c.beams.len() < count as usize && c.beams.contains(&b)).map(|c| c.0).collect();
        marks.iter().position(|k| *k == mark).unwrap_or_else(|| {
            marks.push(mark);
            marks.len() - 1
        })
    }).collect();
    // As bright as they get, and gobos without the number of their slot.
    let word = |s: &str| if s.starts_with('#') { s.split('/').map(|c| {
        let v: Vec<f64> = [1, 3, 5].iter().map(|i| u8::from_str_radix(&c[*i..i + 2], 16).unwrap() as f64).collect();
        let top = v.iter().copied().fold(1.0, f64::max);
        v.iter().map(|v| if *v < top * 0.35 { '0' } else if *v < top * 0.8 { '1' } else { '2' }).collect::<String>()
    }).next().unwrap() } else { s.trim_start_matches("shake:").trim_start_matches(|c: char| c.is_ascii_digit()).trim().chars().filter(|c| c.is_alphanumeric()).collect::<String>().to_lowercase() };
    let mut out: BTreeMap<u16, Vec<String>> = BTreeMap::new();
    for c in &m.channels {
        let mut beams: Vec<usize> = c.beams.iter().map(|b| number[*b as usize]).collect();
        beams.sort_unstable();
        beams.dedup();
        if beams.len() == marks.len() {
            beams.clear();
        }
        let name = match &c.function {
            Function::Unsupported(_) => "-".into(),
            // Only some commands can be told from settings.
            Function::Extra(_) | Function::Command => "Setting".into(),
            f => format!("{f:?}"),
        };
        let slides = matches!(c.function, Function::Shutter | Function::Zoom | Function::ColorTemperature);
        let states: Vec<String> = c.ranges.iter().filter(|_| !matches!(c.function, Function::Unsupported(_))).filter_map(|r| {
            // Where ranges overlap, the first counts.
            let earlier = &c.ranges[..c.ranges.iter().position(|x| std::ptr::eq(x, r)).unwrap()];
            let free = |v: &u8| !earlier.iter().any(|e| (e.from.min(e.to)..=e.from.max(e.to)).contains(v));
            let mine: Vec<u8> = (r.from.min(r.to)..=r.from.max(r.to)).filter(free).collect();
            let (from, to) = (*mine.first()?, *mine.last()?);
            let back = r.from > r.to;
            // Backwards is the same as the other way round.
            let span = r.physical.map(|(a, b)| if back { (b, a) } else { (a, b) }).or(back.then_some((20.0, 1.0))).filter(|_| slides && from != to);
            r.state.as_ref().map(|s| format!("{} {from}-{to}{}", word(s), span.map_or(String::new(), |(a, b)| format!(" {:.0}..{:.0}", a.round(), b.round()))))
        }).collect();
        let job = format!("{name} {beams:?}");
        let list = out.entry(c.offset).or_default();
        if !matches!(c.function, Function::Unsupported(_)) && states.is_empty() {
            list.push(job.clone());
        }
        list.extend(states.into_iter().map(|s| format!("{job} {s}")));
    }
    out
}

fn one_each(types: Vec<Profile>) -> Show {
    let mut s = Show { name: "All".into(), ..Show::default() };
    let mut universe = 1;
    for p in types {
        let name = format!("L{}", s.fixtures.len());
        if s.add_lights(NewLights { profile: p, mode: 0, name, count: 1, pixels: 6, universe, address: 0 }).is_ok() {
            universe += 1;
        }
    }
    s
}

fn differences(s: &Show) -> (usize, Vec<String>) {
    let (file, _) = lichtpult_ofl::mvr(s).unwrap();
    // For looking at it with other tools.
    if let Some(dir) = std::env::var_os("LICHTPULT_PLANS") {
        std::fs::write(std::path::Path::new(&dir).join(format!("{}.mvr", s.fixtures[0].id)), &file).unwrap();
    }
    let (back, _) = lichtpult_ofl::stage("All", &file).unwrap();
    assert_eq!(s.fixtures.len(), back.fixtures.len());
    let (mut all, mut wrong) = (0, vec![]);
    for (f, g) in s.fixtures.iter().zip(&back.fixtures) {
        assert_eq!((f.id, &f.name, f.universe, f.address, s.footprint(f)), (g.id, &g.name, g.universe, g.address, back.footprint(g)), "{}", s.profiles[&f.profile].name);
        let (p, q) = (&s.profiles[&f.profile], &back.profiles[&g.profile]);
        if p.per_pixel {
            continue;
        }
        assert_eq!(p.modes.len(), q.modes.len(), "{}: {:?}", p.name, q.comments);
        for (m, n) in p.modes.iter().zip(&q.modes) {
            assert_eq!(m.footprint, n.footprint, "{}", p.name);
            let there = jobs(n);
            for (o, a) in jobs(m) {
                all += 1;
                let b = there.get(&o).cloned().unwrap_or_default();
                if a.iter().any(|a| !b.contains(a)) {
                    wrong.push(format!("{} / {:?} / {o}: {:?} -> {b:?}", p.name, m.name, a.iter().filter(|a| !b.contains(a)).collect::<Vec<_>>()));
                }
            }
        }
    }
    (all, wrong)
}

#[test]
fn the_library_comes_back() {
    let Some(zip) = std::env::var_os("OFL_ZIP") else { return };
    let found = lichtpult_ofl::read(&std::fs::read(zip).unwrap()).unwrap();
    let lights = found.types.len();
    let parts: Vec<_> = (0..8).map(|i| found.types.iter().skip(i).step_by(8).cloned().collect())
        .map(|c| std::thread::spawn(move || differences(&one_each(c)))).collect();
    let (mut all, mut wrong) = (0, vec![]);
    for (n, w) in parts.into_iter().map(|p| p.join().unwrap()) {
        all += n;
        wrong.extend(w);
    }
    println!("{lights} lights, {all} channels, {} differ", wrong.len());
    wrong.iter().for_each(|w| println!("{}", w.chars().take(420).collect::<String>()));
    assert!(wrong.len() * 100 < all, "{} of {all}", wrong.len());
}

#[test]
fn simple_lights_come_back() {
    let s = one_each(lichtpult_core::patch::generic());
    let (all, wrong) = differences(&s);
    assert!(all > 50 && wrong.is_empty(), "{all} {wrong:#?}");
}
