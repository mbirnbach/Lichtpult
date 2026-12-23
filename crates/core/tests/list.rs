//! Groups of cues in a list.

use lichtpult_core::{list::Row, *};
use uuid::Uuid;

fn show(n: usize) -> (Show, Vec<Uuid>) {
    let mut s = Show::default();
    s.add_page("Main");
    let ids = (0..n).map(|i| s.add_to_cuelist(0, None, &format!("{i}"), vec![]).unwrap()).collect();
    (s, ids)
}

/// Names with brackets around groups, e.g. "0 A[1 B[2]] 3".
fn look(s: &Show) -> String {
    let p = &s.pages[0];
    let rows = p.rows(|_| false);
    let mut out = String::new();
    let mut open = 0;
    for r in &rows {
        let (d, text) = match r {
            Row::Group { group, depth } => (*depth, format!("{}[", group.name)),
            Row::Cue { cue, depth } => (*depth, s.cues[cue].name.clone()),
        };
        while open > d {
            out.push(']');
            open -= 1;
        }
        if !out.is_empty() && !out.ends_with('[') {
            out.push(' ');
        }
        out += &text;
        open = if matches!(r, Row::Group { .. }) { d + 1 } else { d };
    }
    out + &"]".repeat(open)
}

#[test]
fn groups_hold_together() {
    let (mut s, c) = show(6);
    let a = s.group_list_cues(0, &[c[1], c[3], c[2]], "A").unwrap();
    assert_eq!(look(&s), "0 A[1 2 3] 4 5");
    let b = s.group_list_cues(0, &[c[2], c[3]], "B").unwrap();
    assert_eq!(look(&s), "0 A[1 B[2 3]] 4 5");
    // Half a group cannot go into another.
    assert!(s.group_list_cues(0, &[c[3], c[4]], "").is_err());
    assert!(s.group_list_cues(0, &[], "").is_err());
    // All of A and one more: a group around it. Apart cues come together.
    let o = s.group_list_cues(0, &[c[1], c[2], c[3], c[5]], "O").unwrap();
    assert_eq!(look(&s), "0 O[A[1 B[2 3]] 5] 4");
    s.dissolve_cue_group(o).unwrap();
    assert_eq!(look(&s), "0 A[1 B[2 3]] 5 4");

    // A new cue below one in a group, and one at the end.
    let new = s.add_to_cuelist(0, Some(c[3]), "n", vec![]).unwrap();
    s.add_to_cuelist(0, None, "z", vec![]).unwrap();
    assert_eq!(look(&s), "0 A[1 B[2 3 n]] 5 4 z");
    s.remove_cues(&[new, c[2], c[3]]).unwrap();
    assert_eq!(look(&s), "0 A[1] 5 4 z", "an empty group goes");
    assert!(s.rename_cue_group(b, "x").is_err() && s.rename_cue_group(a, " ").is_err());
    s.rename_cue_group(a, "Act 1").unwrap();
    assert_eq!(s.pages[0].groups[0].name, "Act 1");
    // Closed groups show their name only, the outer one hides the inner one.
    let i = s.group_list_cues(0, &[c[1]], "same").unwrap();
    assert_eq!(s.pages[0].rows(|g| g == i).len(), 5);
}

#[test]
fn moving_in_and_out() {
    let (mut s, c) = show(4);
    let a = s.group_list_cues(0, &[c[1], c[2]], "A").unwrap();
    let mut seen = vec![];
    for _ in 0..5 {
        s.move_in_cuelist(0, c[0], 1).unwrap();
        seen.push(look(&s));
    }
    assert_eq!(seen, ["A[0 1 2] 3", "A[1 0 2] 3", "A[1 2 0] 3", "A[1 2] 0 3", "A[1 2] 3 0"]);
    s.move_in_cuelist(0, c[0], -5).unwrap();
    assert_eq!(look(&s), "0 A[1 2] 3", "and all the way back");
    s.move_cue_group(a, true).unwrap();
    assert_eq!(look(&s), "0 3 A[1 2]");
    s.move_cue_group(a, true).unwrap();
    assert_eq!(look(&s), "0 3 A[1 2]");
    // A group passes another one as a whole.
    s.group_list_cues(0, &[c[0], c[3]], "B").unwrap();
    s.move_cue_group(a, false).unwrap();
    assert_eq!(look(&s), "A[1 2] B[0 3]");
    s.move_cue_group(a, true).unwrap();
    assert_eq!(look(&s), "B[0 3] A[1 2]");
}
