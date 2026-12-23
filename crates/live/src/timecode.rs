//! MIDI time code: where a song or film is that another program plays.

/// Longer without news, and it has stopped.
const QUIET: f64 = 0.25;

#[derive(Default)]
pub struct Timecode {
    input: String,
    /// Eight messages make a time, each with four bits of it.
    parts: [u8; 8],
    next: u8,
    heard: Option<f64>,
    /// The time in the song, and when that was.
    at: Option<(f64, f64)>,
    fps: f64,
}

/// For showing it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Position {
    pub at: f64,
    pub fps: f64,
}

impl Timecode {
    /// A quarter of a frame has passed.
    pub fn quarter(&mut self, input: &str, data: u8, now: f64) {
        let quiet = self.heard.is_none_or(|t| now - t > QUIET);
        if self.input != input {
            // Two at once would fight.
            if !quiet {
                return;
            }
            self.input = input.into();
        }
        if quiet {
            (self.next, self.at) = (0, None);
        }
        self.heard = Some(now);
        let n = data >> 4 & 7;
        // Backwards, or a part got lost: wait for the next beginning.
        if n != self.next {
            self.next = 0;
            if n != 0 {
                return;
            }
        }
        self.parts[n as usize] = data & 15;
        self.next = (n + 1) % 8;
        if n < 7 {
            return;
        }
        let two = |i: usize| (self.parts[i] | self.parts[i + 1] << 4) as f64;
        let rate = self.parts[7] >> 1 & 3;
        let hours = (self.parts[6] | (self.parts[7] & 1) << 4) as f64;
        let (frames, seconds, minutes) = (two(0), two(2), two(4));
        self.fps = [24.0, 25.0, 30.0, 30.0][rate as usize];
        if frames >= self.fps || seconds >= 60.0 || minutes >= 60.0 || hours >= 24.0 {
            return;
        }
        // The time was that of the first part, seven quarters ago.
        let t = hours * 3600.0 + minutes * 60.0 + seconds + (frames + 1.75) / self.fps;
        self.at = Some((t, now));
    }

    /// Where the song is now, while it plays.
    pub fn now(&self, now: f64) -> Option<Position> {
        self.heard.filter(|t| now - t <= QUIET)?;
        // Backwards there is nothing new for longer.
        let (at, when) = self.at.filter(|a| now - a.1 <= QUIET)?;
        Some(Position { at: at + now - when, fps: self.fps })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The eight messages for a time.
    fn parts(h: u8, m: u8, s: u8, f: u8, rate: u8) -> [u8; 8] {
        let v = [f & 15, f >> 4, s & 15, s >> 4, m & 15, m >> 4, h & 15, h >> 4 | rate << 1];
        std::array::from_fn(|i| (i as u8) << 4 | v[i])
    }

    #[test]
    fn reads_a_running_time() {
        let mut t = Timecode::default();
        let quarter = 1.0 / 100.0;
        let mut now = 5.0;
        for p in parts(17, 59, 58, 20, 1) {
            t.quarter("A", p, now);
            now += quarter;
        }
        now -= quarter;
        let p = t.now(now).unwrap();
        assert!((p.at - (17.0 * 3600.0 + 59.0 * 60.0 + 58.0 + 0.87)).abs() < 1e-6 && p.fps == 25.0, "{p:?}");
        // It goes on between messages, and ends without them.
        assert!((t.now(now + 0.1).unwrap().at - p.at - 0.1).abs() < 1e-6);
        assert_eq!(t.now(now + 1.0), None);
        // Another program waits until the first is quiet.
        for p in parts(0, 0, 1, 0, 0) {
            t.quarter("B", p, now + 0.1);
        }
        assert!(t.now(now + 0.1).unwrap().at > 60000.0);
        for p in parts(0, 0, 1, 0, 0) {
            t.quarter("B", p, now + 1.0);
        }
        assert!((t.now(now + 1.0).unwrap().at - 1.0 - 1.75 / 24.0).abs() < 1e-6);
    }

    #[test]
    fn nonsense_and_backwards() {
        let mut t = Timecode::default();
        for p in parts(1, 2, 3, 4, 3).into_iter().rev().chain([0x7f, 0xff, 0x00, 0x00, 0x31]) {
            t.quarter("A", p, 1.0);
        }
        assert_eq!(t.now(1.0), None);
        for p in parts(31, 63, 63, 31, 1) {
            t.quarter("A", p, 1.0);
        }
        assert_eq!(t.now(1.0), None);
    }
}
