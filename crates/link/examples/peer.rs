//! A stand-in for a music program: joins Link at a tempo and prints what it
//! hears. `cargo run -p lichtpult-link --example peer -- 128 [new tempo after 3 s]`

use lichtpult_link::Link;
use lichtpult_live::BeatSource;
use std::time::{Duration, Instant};

fn main() {
    let tempi: Vec<f64> = std::env::args().skip(1).filter_map(|a| a.parse().ok()).collect();
    let mut link = Link::default();
    link.offer(tempi.first().copied().unwrap_or(120.0), 0.0);
    link.enable(true);
    let start = Instant::now();
    let mut next = tempi.get(1);
    while start.elapsed() < Duration::from_secs(20) {
        if let Some(bpm) = next.filter(|_| start.elapsed() > Duration::from_secs(3)) {
            let beat = link.beat().1;
            link.offer(*bpm, beat);
            next = None;
        }
        let (bpm, beat) = link.beat();
        println!("{} peers, {bpm:.2} bpm, beat {beat:.2}", link.peers());
        std::thread::sleep(Duration::from_millis(500));
    }
}
