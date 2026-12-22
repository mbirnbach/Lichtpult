//! Ableton Link: one beat for all music programs on the network.
//!
//! This is a crate of its own because Ableton's library is under the GPL.
//! Nothing else needs it; without it Lichtwerk only lacks Link.

use lichtwerk_live::{BeatSource, BAR};
use rusty_link::{AblLink, SessionState};

#[derive(Default)]
pub struct Link {
    /// Made anew each time it is switched on. Of two sessions that meet the
    /// older one sets the tempo, and a session is as old as this. One made at
    /// the start of the program would push its tempo onto the band.
    session: Option<(AblLink, SessionState)>,
    /// What to begin with.
    first: Option<(f64, f64)>,
}

impl BeatSource for Link {
    fn enable(&mut self, on: bool) {
        self.session = None;
        if on {
            let (bpm, beat) = self.first.unwrap_or((120.0, 0.0));
            self.session = Some((AblLink::new(bpm), SessionState::new()));
            self.offer(bpm, beat);
            if let Some((link, _)) = &self.session {
                // Only listens: we never say that the music starts.
                link.enable_start_stop_sync(true);
                link.enable(true);
            }
        }
    }

    fn peers(&self) -> usize {
        self.session.as_ref().map_or(0, |s| s.0.num_peers() as usize)
    }

    fn beat(&mut self) -> (f64, f64) {
        let Some((link, state)) = &mut self.session else { return self.first.unwrap_or((120.0, 0.0)) };
        link.capture_app_session_state(state);
        (state.tempo(), state.beat_at_time(link.clock_micros(), BAR))
    }

    fn playing(&mut self) -> Option<bool> {
        let (link, state) = self.session.as_mut()?;
        link.capture_app_session_state(state);
        // A start is announced ahead, for the next bar.
        let there = link.clock_micros() >= state.time_for_is_playing();
        Some(state.is_playing() == there)
    }

    fn offer(&mut self, bpm: f64, beat: f64) {
        self.first = Some((bpm, beat));
        let Some((link, state)) = &mut self.session else { return };
        link.capture_app_session_state(state);
        let now = link.clock_micros();
        state.set_tempo(bpm, now);
        state.force_beat_at_time(beat, now, BAR);
        link.commit_app_session_state(state);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Without joining anybody: the session is never enabled.
    #[test]
    fn a_start_counts_when_its_time_has_come() {
        let mut l = Link { session: Some((AblLink::new(120.0), SessionState::new())), first: None };
        assert_eq!(l.playing(), Some(false));
        for on in [true, false] {
            let (link, state) = l.session.as_mut().unwrap();
            link.capture_app_session_state(state);
            state.set_is_playing(on, link.clock_micros() + 150_000);
            link.commit_app_session_state(state);
            assert_eq!(l.playing(), Some(!on), "announced, but not yet");
            std::thread::sleep(std::time::Duration::from_millis(200));
            assert_eq!(l.playing(), Some(on));
        }
        assert_eq!(Link::default().playing(), None);
    }
}
