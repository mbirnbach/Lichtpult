//! Presets from another show, lights out of use, and the printed list.

use lichtwerk_core::{feature::*, motion::Curve, patch::*, take::within, *};
use std::{collections::BTreeSet, sync::Arc};
use uuid::Uuid;

fn add(s: &mut Show, what: &str, mode: usize, name: &str, count: u16, pixels: u16) -> Vec<Uuid> {
    let profile = generic().into_iter().find(|p| p.name == what).unwrap();
    let (universe, address) = s.free_address(200);
    s.add_lights(NewLights { profile, mode, name: name.into(), count, pixels, universe, address }).unwrap()
}

fn look(lights: &[Uuid], values: &[(Prop, Value)]) -> PresetBody {
    let l = FixtureLook { all: values.iter().cloned().collect(), ..Default::default() };
    PresetBody::Look { look: lights.iter().map(|f| (*f, l.clone())).collect(), effects: vec![] }
}

/// 4 pars and 2 heads; "Red", "Beams" (heads only), "Wave" over the pars,
/// "Steps" from red to dark, "Colours" as a group with only one on.
fn theirs() -> (Show, Vec<Uuid>, Vec<Uuid>) {
    let mut s = Show::default();
    let pars = add(&mut s, "LED PAR", 7, "Par 1", 4, 1);
    let heads = add(&mut s, "Moving head", 1, "Head 1", 2, 1);
    let all: Vec<Uuid> = pars.iter().chain(&heads).copied().collect();
    let red = s.add_preset("Red", look(&all, &[(Prop::Color, Value::Rgb([1.0, 0.0, 0.0])), (Prop::Dimmer, Value::Num(1.0))]), None).unwrap();
    s.add_preset("Beams", look(&heads, &[(Prop::Pan, Value::Num(30.0))]), None).unwrap();
    let e = s.ready_effect("wave", &pars.iter().copied().collect()).unwrap();
    s.add_preset("Wave", PresetBody::Look { look: Look::new(), effects: vec![e] }, None).unwrap();
    let dark = s.add_preset("Dark", look(&[], &[]), None).unwrap();
    let mut steps = Sequence::new([red, dark]);
    steps.fade_parts = [pars[0], heads[0]].map(|l| FadePart { features: vec![], lights: vec![l], curve: Curve::fade("smooth").unwrap() }).to_vec();
    s.add_preset("Steps", PresetBody::Sequence(steps), None).unwrap();
    s.palette.retain(|n| !matches!(n, PaletteNode::Preset(p) if *p == red));
    s.palette.push(PaletteNode::Group { name: "Colours".into(), exclusive: true, children: vec![PaletteNode::Preset(red)] });
    (s, pars, heads)
}

fn named<'a>(s: &'a Show, n: &str) -> (Uuid, &'a PresetBody) {
    s.presets.iter().find(|(_, p)| p.name == n).map(|(i, p)| (*i, &p.body)).unwrap_or_else(|| panic!("no {n}"))
}

#[test]
fn presets_move_to_a_show_with_other_lights() {
    let (from, _, _) = theirs();
    let all: BTreeSet<Uuid> = from.presets.keys().copied().collect();
    let mut s = Show::default();
    let pars = add(&mut s, "LED PAR", 7, "PAR 1", 6, 1);
    let mine = s.add_preset("red", look(&pars, &[(Prop::Dimmer, Value::Num(0.1))]), None).unwrap();
    s.palette = vec![PaletteNode::Group { name: "Colours".into(), exclusive: true, children: vec![PaletteNode::Preset(mine)] }];
    let pairs = s.pair_lights(&from);
    assert_eq!(pairs.len(), 6);
    let t = s.take_presets(&from, &all, &pairs).unwrap();
    assert_eq!((t.presets, t.known, t.empty), (4, 0, 1), "nobody here can move");
    assert!(t.lost.contains("movement") || t.empty == 1);
    let (red, PresetBody::Look { look, .. }) = named(&s, "Red 2") else { panic!() };
    assert_eq!(look.len(), 6);
    let (_, PresetBody::Look { effects, .. }) = named(&s, "Wave") else { panic!() };
    assert_eq!(effects[0].lights(), pars.iter().copied().collect());
    let spread = |s: &Show| if let PresetBody::Look { effects, .. } = named(s, "Wave").1 { effects[0].spread().unwrap() } else { 0.0 };
    assert!((spread(&s) - spread(&from)).abs() < 1e-9);
    let (steps, PresetBody::Sequence(q)) = named(&s, "Steps") else { panic!() };
    assert_eq!(q.steps[0].preset, red);
    assert_eq!(q.steps.len(), 2, "a dark step stays");
    assert!(q.fade_parts.len() == 1 && !q.fade_parts[0].lights.is_empty(), "a part for heads must not become one for all");
    // It joins the group of that name.
    assert!(matches!(&s.palette[0], PaletteNode::Group { children, .. } if children.len() == 2));
    let listed = within(&s.palette);
    assert_eq!((listed.len(), listed.iter().collect::<BTreeSet<_>>().len(), s.presets.len()), (5, 5, 5));
    assert!(listed.contains(&steps));
    let mut e = Engine::new(Arc::new(s.clone()));
    e.activate_preset(steps, 0.0, 0.0);
    e.tick(0.1);
    assert_eq!(e.resolved()[&pars[5]][0].get(&Prop::Dimmer), Some(&Value::Num(1.0)));
    // Taken again there is nothing new.
    let before = s.presets.len();
    let t = s.take_presets(&from, &all, &pairs).unwrap();
    assert_eq!((t.presets, t.known, s.presets.len()), (0, 4, before));
}

#[test]
fn only_what_was_chosen_and_what_it_needs() {
    let (from, pars, heads) = theirs();
    let steps = [named(&from, "Steps").0].into();
    // The same show, saved under another name.
    let mut s = Show { presets: Default::default(), palette: vec![], ..from.clone() };
    let pairs = s.pair_lights(&from);
    assert!(pairs.iter().all(|(a, b)| a == b));
    assert_eq!(s.take_presets(&from, &steps, &pairs).unwrap().presets, 3);
    assert_eq!(named(&s, "Red").1, named(&from, "Red").1);
    assert_eq!(s.palette.len(), 3);
    // One light for a head and a par.
    let mut s = Show::default();
    let one = add(&mut s, "Moving head", 1, "A", 2, 1);
    let pairs = [(one[0], heads[0]), (one[1], pars[0])].into();
    assert_eq!(s.take_presets(&from, &[named(&from, "Beams").0].into(), &pairs).unwrap().presets, 1);
    let PresetBody::Look { look, .. } = named(&s, "Beams").1 else { panic!() };
    assert_eq!(look.keys().copied().collect::<Vec<_>>(), [one[0]]);
    // What cannot work changes nothing.
    let before = s.presets.len();
    assert!(s.take_presets(&from, &BTreeSet::new(), &pairs).is_err());
    assert!(s.take_presets(&from, &steps, &Default::default()).is_err());
    assert!(s.take_presets(&from, &[Uuid::nil()].into(), &pairs).is_err());
    assert_eq!(s.presets.len(), before);
}

#[test]
fn lights_find_their_like() {
    let (from, pars, heads) = theirs();
    let mut s = Show::default();
    let heads2 = add(&mut s, "Moving head", 1, "MH1", 3, 1);
    let strip = add(&mut s, "LED strip", 0, "S1", 1, 10);
    let p = s.pair_lights(&from);
    assert_eq!(heads2.iter().map(|h| p[h]).collect::<Vec<_>>(), [heads[0], heads[1], heads[0]]);
    assert!(pars.contains(&p[&strip[0]]), "colours, and it does not move");
    assert!(Show::default().pair_lights(&from).is_empty());
    assert!(s.pair_lights(&Show::default()).is_empty());
    let wave = [named(&from, "Wave").0].into();
    s.take_presets(&from, &wave, &p).unwrap();
    let PresetBody::Look { effects, .. } = named(&s, "Wave").1 else { panic!() };
    assert_eq!(effects[0].lights(), strip.iter().copied().collect(), "heads there had no part in it");
}

#[test]
fn lights_out_of_use_stay_dark() {
    let (mut s, pars, _) = theirs();
    let red = named(&s, "Red").0;
    s.set_in_use(&pars[1..2], false);
    let (u, a, n) = { let f = &s.fixtures[1]; (f.universe, f.address as usize, s.footprint(f) as usize) };
    assert_eq!(s.fixtures[1].id, pars[1]);
    let mut e = Engine::new(Arc::new(s.clone()));
    e.activate_preset(red, 0.0, 0.0);
    let f = e.tick(0.1);
    assert!(f[&u][a..a + n].iter().all(|b| *b == 0) && f[&u][..n].iter().any(|b| *b > 0));
    assert!(e.resolved()[&pars[1]].iter().all(|b| b.is_empty()));
    let text = serde_json::to_string(&s).unwrap();
    assert_eq!(text.matches("disabled").count(), 1);
    let mut s: Show = serde_json::from_str(&text).unwrap();
    s.set_in_use(&pars, true);
    assert!(s.fixtures.iter().all(|f| !f.disabled));
}

#[test]
fn list_to_print() {
    let (mut s, pars, _) = theirs();
    s.name = "Märchen (2026) \\ 夜".into();
    s.set_in_use(&pars[..1], false);
    for _ in 0..12 {
        add(&mut s, "Dimmer", 0, "Ä very long name that does not fit into its column 1", 8, 1);
    }
    let pdf = s.patch_sheet();
    let text = String::from_utf8(pdf.clone()).unwrap();
    assert!(text.is_ascii() && text.starts_with("%PDF-1.4") && text.ends_with("%%EOF\n"));
    assert!(text.contains("M\\344rchen \\(2026\\) \\\\ ?") && text.contains("not used"));
    // Every object is where the table says.
    let table = &text[text.rfind("startxref\n").map(|i| text[i + 10..].lines().next().unwrap().parse::<usize>().unwrap()).unwrap()..];
    for (i, l) in table.lines().skip(3).take_while(|l| l.ends_with("n ")).enumerate() {
        assert!(text[l[..10].parse::<usize>().unwrap()..].starts_with(&format!("{} 0 obj", i + 1)));
    }
    assert!(text.contains("Page 3 of 3"));
    if let Ok(dir) = std::env::var("LICHTWERK_SHOTS") {
        std::fs::write(format!("{dir}/lights.pdf"), &pdf).unwrap();
    }
    assert!(!Show::default().patch_sheet().is_empty());
}
