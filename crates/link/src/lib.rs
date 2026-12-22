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
            self.session.iter().for_each(|s| s.0.enable(true));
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
