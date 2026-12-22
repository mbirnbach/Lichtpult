//! Which light gets the next command. A bridge takes about ten a second for
//! single lights and one for a group, so the most visible change goes first.

use crate::{api::{Group, Kind}, Look};
use std::{collections::{BTreeMap, HashMap}, time::{Duration, Instant}};

pub const EACH: Duration = Duration::from_millis(100);
const GROUPS: Duration = Duration::from_secs(1);
/// Less than this nobody sees.
const SEEN: f64 = 0.004;
/// From so many lights on, one command for all is better.
const MANY: usize = 5;

#[derive(Clone, Debug, PartialEq)]
pub enum Order {
    Light(String),
    Group(String),
}

pub type Want = BTreeMap<String, (Kind, Look)>;

#[derive(Default)]
pub struct Planner {
    sent: HashMap<String, (Look, Instant)>,
    group: Option<Instant>,
}

impl Planner {
    /// What to send now, and in how many milliseconds the light gets there.
    pub fn next(&mut self, want: &Want, groups: &[Group], now: Instant) -> Option<(Order, Kind, Look, u64)> {
        self.sent.retain(|id, _| want.contains_key(id));
        let gain = |id: &String, look: &Look| self.sent.get(id).map_or(1.0, |(s, _)| look.differs(s));
        let open: Vec<(&String, &(Kind, Look), f64)> = want.iter().map(|(id, w)| (id, w, gain(id, &w.1))).filter(|o| o.2 > SEEN).collect();
        if open.len() >= MANY && self.group.is_none_or(|t| now.saturating_duration_since(t) >= GROUPS) {
            let same = |g: &&Group| {
                let mut all = g.lights.iter().map(|l| want.get(l));
                // All of its lights must be ours, or others would change as well.
                let Some(Some(first)) = all.next() else { return false };
                all.all(|w| w.is_some_and(|w| w.0 == first.0 && w.1.differs(&first.1) <= SEEN))
                    && open.iter().filter(|o| g.lights.contains(o.0)).count() >= MANY
            };
            if let Some(g) = groups.iter().filter(same).max_by_key(|g| g.lights.len()) {
                let (kind, look) = want[&g.lights[0]];
                g.lights.iter().for_each(|l| { self.sent.insert(l.clone(), (look, now)); });
                self.group = Some(now);
                return Some((Order::Group(g.id.clone()), kind, look, 200));
            }
        }
        // Those that waited long get their turn too.
        let weight = |id: &String, gain: f64| gain * self.sent.get(id).map_or(1e6, |(_, t)| now.saturating_duration_since(*t).as_secs_f64() + 0.1);
        let (id, (kind, look), _) = open.iter().max_by(|a, b| weight(a.0, a.2).total_cmp(&weight(b.0, b.2)))?;
        self.sent.insert(id.to_string(), (*look, now));
        // Until its next turn it moves by itself, so that a fade has no steps.
        Some((Order::Light(id.to_string()), *kind, *look, open.len() as u64 * EACH.as_millis() as u64))
    }

    /// It did not get there.
    pub fn failed(&mut self, order: &Order, groups: &[Group]) {
        match order {
            Order::Light(id) => { self.sent.remove(id); }
            Order::Group(id) => groups.iter().filter(|g| g.id == *id).flat_map(|g| &g.lights).for_each(|l| { self.sent.remove(l); }),
        }
    }

    /// Nothing is known any more, such as after a stream.
    pub fn forget(&mut self) {
        self.sent.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn look(level: f64) -> (Kind, Look) {
        (Kind::Dimmer, Look { level, ..Look::default() })
    }

    #[test]
    fn everyone_gets_a_turn() {
        let (mut p, t) = (Planner::default(), Instant::now());
        let mut want: Want = ["a", "b", "c"].map(|l| (l.to_string(), look(0.0))).into();
        let mut told = vec![];
        while let Some((Order::Light(l), ..)) = p.next(&want, &[], t) {
            told.push(l);
        }
        assert_eq!(told.len(), 3, "all are told once, then it is quiet");
        // A long fade of all, 30 commands in 3 seconds.
        let mut count = HashMap::new();
        for i in 1..=30 {
            want.values_mut().for_each(|w| w.1.level = i as f64 / 30.0);
            let Some((Order::Light(l), _, _, fade)) = p.next(&want, &[], t + EACH * i) else { panic!() };
            assert_eq!(fade, 300);
            *count.entry(l).or_insert(0) += 1;
        }
        assert!(count.values().all(|n| (9..=11).contains(n)), "{count:?}");
        let mut last = vec![];
        while let Some((_, _, l, _)) = p.next(&want, &[], t + EACH * 31) {
            last.push(l.level);
        }
        assert_eq!(last, [1.0; 2], "all arrive");
    }

    #[test]
    fn a_room_at_once() {
        let (mut p, t) = (Planner::default(), Instant::now());
        let ids: Vec<String> = (0..6).map(|i| i.to_string()).collect();
        let mut want: Want = ids.iter().map(|l| (l.clone(), look(1.0))).collect();
        let room = Group { id: "room".into(), lights: ids.clone() };
        let home = Group { id: "home".into(), lights: ids.iter().cloned().chain(["not ours".into()]).collect() };
        let groups = [home, room];
        assert_eq!(p.next(&want, &groups, t).unwrap().0, Order::Group("room".into()));
        assert_eq!(p.next(&want, &groups, t), None);
        p.failed(&Order::Group("room".into()), &groups);
        assert!(matches!(p.next(&want, &groups, t).unwrap().0, Order::Light(_)), "one group a second");
        want.insert("0".into(), look(0.2));
        assert!(matches!(p.next(&want, &groups, t + GROUPS).unwrap().0, Order::Light(_)), "not all the same");
    }
}
