//! Fetches the light types of the Open Fixture Library, only when asked to.

use crate::Live;
use std::{
    io::Read,
    sync::{atomic::{AtomicBool, Ordering}, Arc, Mutex},
    time::Duration,
};

pub const URL: &str = "https://open-fixture-library.org/download.ofl";
/// The site does not say how much it sends; this is what it was in 2026.
const USUAL: usize = 3_300_000;
const LARGEST: usize = 100 << 20;

#[derive(Clone, Debug, PartialEq)]
pub enum State {
    /// How far, 0 to 1.
    Loading(f32),
    /// How many lights the download held.
    Done(usize),
    Cancelled,
    Failed(String),
}

/// Runs on its own; the lights and the window carry on.
pub struct Download {
    state: Arc<Mutex<State>>,
    cancel: Arc<AtomicBool>,
}

impl Download {
    pub fn start(live: Arc<Live>, url: &str) -> Download {
        let d = Download { state: Arc::new(Mutex::new(State::Loading(0.0))), cancel: Default::default() };
        let (state, cancel, url) = (d.state.clone(), d.cancel.clone(), url.to_string());
        std::thread::spawn(move || {
            let step = |v: f32| *lock(&state) = State::Loading(v);
            let end = match run(&live, &url, &cancel, &step) {
                Ok(Some(n)) => State::Done(n),
                Ok(None) => State::Cancelled,
                Err(e) => State::Failed(e),
            };
            *lock(&state) = end;
        });
        d
    }

    pub fn state(&self) -> State {
        lock(&self.state).clone()
    }

    /// Lights that are in the library already stay there.
    pub fn cancel(&self) {
        self.cancel.store(true, Ordering::Relaxed);
    }
}

fn lock(m: &Mutex<State>) -> std::sync::MutexGuard<'_, State> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

fn run(live: &Live, url: &str, cancel: &AtomicBool, step: &dyn Fn(f32)) -> Result<Option<usize>, String> {
    let offline = "Could not reach the light library. Check the internet connection and try again.";
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_connect(Some(Duration::from_secs(15)))
        .timeout_global(Some(Duration::from_secs(600)))
        .build().into();
    let answer = agent.get(url).call().map_err(|e| match e {
        ureq::Error::StatusCode(_) => "The light library is not available right now. Try again later.".to_string(),
        _ => offline.to_string(),
    })?;
    let size = answer.body().content_length().map_or(USUAL, |n| n as usize).max(1);
    let mut body = answer.into_body().into_reader();
    let (mut data, mut part) = (vec![], vec![0; 32 << 10]);
    loop {
        if cancel.load(Ordering::Relaxed) {
            return Ok(None);
        }
        match body.read(&mut part) {
            Ok(0) => break,
            Ok(n) => data.extend_from_slice(&part[..n]),
            Err(_) => return Err("The connection was lost during the download. Try again.".into()),
        }
        if data.len() > LARGEST {
            return Err("The download is far larger than expected, so it was stopped.".into());
        }
        step((data.len() as f32 / size as f32).min(1.0) * 0.8);
    }
    let types = lichtpult_ofl::read(&data).map_err(|_| "The download could not be read. Try again later, or look for a newer version of Lichtpult.")?.types;
    let total = types.len();
    let mut done = 0;
    // In small steps, so that others can use the library in between.
    for some in types.chunks(20) {
        if cancel.load(Ordering::Relaxed) {
            return Ok(None);
        }
        live.library().add(some.to_vec()).map_err(|e| format!("The lights are here, but {e}"))?;
        done += some.len();
        step(0.8 + 0.2 * done as f32 / total as f32);
    }
    Ok(Some(total))
}
