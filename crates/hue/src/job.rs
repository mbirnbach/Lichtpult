//! Finding and linking a bridge in the background, step by step.

use crate::{api::{About, Bridge}, find, Link};
use std::{
    sync::{atomic::{AtomicBool, Ordering}, Arc, Mutex, PoisonError},
    time::{Duration, Instant},
};

/// So long people have to get to the bridge.
const WALK: Duration = Duration::from_secs(120);

#[derive(Clone, Debug, PartialEq)]
pub enum Step {
    Looking,
    Found(Vec<About>),
    /// Someone has to press the button on this one.
    Press(About),
    Linked(Link),
    Failed(String),
}

pub struct Job {
    step: Arc<Mutex<Step>>,
    stop: Arc<AtomicBool>,
}

impl Job {
    fn run(first: Step, work: impl FnOnce(&dyn Fn(Step), &AtomicBool) -> Step + Send + 'static) -> Job {
        let job = Job { step: Arc::new(Mutex::new(first)), stop: Arc::default() };
        let (step, stop) = (job.step.clone(), job.stop.clone());
        std::thread::spawn(move || {
            let set = |s| *step.lock().unwrap_or_else(PoisonError::into_inner) = s;
            set(work(&set, &stop));
        });
        job
    }

    /// Looks for bridges in the local network.
    pub fn find() -> Job {
        Job::run(Step::Looking, |_, _| match find::find(Duration::from_secs(3)) {
            Ok(all) => Step::Found(all.iter().filter_map(|a| Bridge::about(&a.to_string()).ok()).collect()),
            Err(e) => Step::Failed(format!("Cannot look for bridges: {e}")),
        })
    }

    /// Links to the one at this address, as soon as its button is pressed.
    pub fn link(address: String) -> Job {
        Job::run(Step::Looking, move |set, stop| {
            let about = match Bridge::about(&address) {
                Ok(a) => a,
                Err(e) => return Step::Failed(e.to_string()),
            };
            set(Step::Press(about.clone()));
            let start = Instant::now();
            while start.elapsed() < WALK && !stop.load(Ordering::Relaxed) {
                match Bridge::link(&address) {
                    Ok(Some(k)) => {
                        return Step::Linked(Link { id: about.id, name: about.name, address, key: k.key, client_key: k.client_key, area: None });
                    }
                    Ok(None) => {}
                    Err(e) => return Step::Failed(e.to_string()),
                }
                std::thread::sleep(Duration::from_secs(1));
            }
            Step::Failed("Nobody pressed the button on the Hue Bridge. Try again.".into())
        })
    }

    pub fn step(&self) -> Step {
        self.step.lock().unwrap_or_else(PoisonError::into_inner).clone()
    }
}

impl Drop for Job {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}
