use lichtwerk_core::{edit::{attached, OWN}, *};
use uuid::Uuid;

fn show() -> Show {
    let mut s = Show::default();
    s.add_page("Main");
    for n in 1..4u128 {
        s.presets.insert(Uuid::from_u128(n), Preset { name: format!("P{n}"), body: PresetBody::Look { look: Default::default(), effects: vec![] } });
    }
    s
}

fn rect(s: &Show, c: Uuid) -> [f64; 4] {
    s.pages[0].buttons.iter().find(|b| b.cue == c).unwrap().rect
}

#[test]
fn touching_buttons_form_a_group() {
    let mut s = show();
    let [a, b, c] = ["A", "B", "C"].map(|n| s.add_button(0, n, vec![], None).unwrap());
    // New buttons keep their distance.
    assert!(s.cues.values().all(|c| c.group.is_none()));
    let r = rect(&s, a);
    s.place_buttons(0, &[(b, [r[0], r[1] + r[3], r[2], r[3]])]).unwrap();
    assert!(attached(&rect(&s, a), &rect(&s, b)));
    let group = s.cues[&a].group;
    assert!(group.is_some() && s.cues[&b].group == group && s.cues[&c].group.is_none());

    // "Always one on" counts for the whole group, also for a later member.
    let mut cue = s.cues[&a].clone();
    cue.sticky = true;
    s.set_cue(cue).unwrap();
    assert!(s.cues[&b].sticky);
    s.place_buttons(0, &[(c, [r[0], r[1] + 2.0 * r[3], r[2], r[3]])]).unwrap();
    assert!(s.cues[&c].group == group && s.cues[&c].sticky);
    // Pulling out the middle one splits it; nobody is left alone in a group.
    s.place_buttons(0, &[(b, [600.0, 7.0, 120.0, 36.0])]).unwrap();
    assert!(s.cues.values().all(|c| c.group.is_none() && !c.sticky));
}

#[test]
fn frames_hold_their_buttons() {
    let mut s = show();
    let a = s.add_button(0, "A", vec![], None).unwrap();
    let b = s.add_button(0, "B", vec![], Some([400.0, 100.0])).unwrap();
    s.pages[0].priority = 3;
    let f = s.add_frame(0, "", &[a]).unwrap();
    assert_eq!((s.pages[0].frames[f].name.as_str(), s.cues[&a].priority), ("New frame", [5, 5, 5]));
    assert!(s.add_frame(0, "", &[a]).is_err());
    // Touching across a frame's edge does not attach.
    let r = rect(&s, a);
    s.pages[0].frames[f].rect[2] = 400.0;
    s.place_buttons(0, &[(b, [r[0] + 200.0, r[1], 120.0, 36.0])]).unwrap();
    assert_eq!(s.pages[0].frames[f].cues, [a, b]);
    // The frame takes its buttons along, and cannot shrink below them.
    let old = s.pages[0].frames[f].rect;
    s.place_frame(0, f, [old[0] + 48.0, old[1] + 12.0, 10.0, 10.0]).unwrap();
    assert_eq!(rect(&s, a)[0], r[0] + 48.0);
    let fr = s.pages[0].frames[f].rect;
    assert!(fr[0] + fr[2] >= rect(&s, b)[0] + 120.0);
    // Dragged out again.
    s.place_buttons(0, &[(b, [900.0, 7.0, 120.0, 36.0])]).unwrap();
    assert_eq!((s.pages[0].frames[f].cues.clone(), s.cues[&b].priority[1]), (vec![a], 0));
    s.remove_frame(0, f).unwrap();
    assert!(s.cues.contains_key(&a) && s.pages[0].frames.is_empty());
}

#[test]
fn own_values_go_with_their_cue() {
    let mut s = show();
    let own = Uuid::from_u128(9);
    s.presets.insert(own, Preset { name: OWN.into(), body: PresetBody::Look { look: Default::default(), effects: vec![] } });
    let p = Uuid::from_u128(1);
    let a = s.add_button(0, "A", vec![p, own], None).unwrap();
    let b = s.duplicate_cue(0, a).unwrap();
    assert_eq!(s.cues[&b].name, "A 2");
    assert!(s.cues[&b].presets[0] == p && s.cues[&b].presets[1] != own);
    s.remove_cues(&[a]).unwrap();
    assert!(!s.presets.contains_key(&own) && s.presets.contains_key(&p));
    let mut c = s.cues[&b].clone();
    let copy = c.presets.pop().unwrap();
    s.set_cue(c.clone()).unwrap();
    assert!(!s.presets.contains_key(&copy));
    c.fade_in = f64::NAN;
    assert!(s.set_cue(c.clone()).is_err());
    c.fade_in = 1.0;
    c.presets.push(own);
    assert!(s.set_cue(c).is_err());
}

#[test]
fn cuelists_and_pages() {
    let mut s = show();
    let a = s.add_to_cuelist(0, None, "A", vec![]).unwrap();
    let c = s.add_to_cuelist(0, None, "C", vec![]).unwrap();
    let b = s.add_to_cuelist(0, Some(a), "B", vec![]).unwrap();
    assert_eq!(s.pages[0].cuelist, [a, b, c]);
    assert!(s.cues[&a].group.is_some() && s.cues.values().all(|x| x.group == s.cues[&a].group));
    s.move_in_cuelist(0, c, -1).unwrap();
    s.move_in_cuelist(0, a, -5).unwrap();
    assert_eq!(s.pages[0].cuelist, [a, c, b]);
    // Buttons on the same page never join the list's group.
    s.add_button(0, "D", vec![], None).unwrap();
    assert_eq!(s.cues.values().filter(|x| x.group.is_none()).count(), 1);
    assert_eq!(s.add_page("main"), 1);
    assert_eq!(s.pages[1].name, "main 2");
    assert!(s.rename_page(1, "MAIN").is_err());
    s.remove_page(0).unwrap();
    assert!(s.cues.is_empty() && s.pages.len() == 1);
    assert!(s.remove_page(4).is_err() && s.add_button(4, "", vec![], None).is_err());
}
