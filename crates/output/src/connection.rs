//! A connection to the lights that looks after itself: it works on a thread of
//! its own, so a slow interface holds up nobody, and it comes back when a
//! cable was pulled.

use super::*;
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError},
    thread::JoinHandle,
    time::Instant,
};

/// Where DMX goes, for connecting again after a restart.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Wire {
    ArtNet { address: Ipv4Addr },
    /// To everyone who listens if there is no address.
    Sacn { address: Option<Ipv4Addr>, priority: u8 },
    EspNet { address: Option<Ipv4Addr> },
    /// The Open Lighting Architecture; on this computer if there is no address.
    Ola { address: Option<Ipv4Addr> },
    Usb { port: String, device: Device, universe: u16 },
}

/// The families of USB interfaces, which computers cannot tell apart.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Device {
    Pro,
    /// Two outputs, for this universe and the next.
    ProTwo,
    Open,
    Eurolite,
}

impl Device {
    pub const ALL: [(Device, &'static str); 4] = [
        (Device::Pro, "DMX USB Pro and compatibles"),
        (Device::ProTwo, "DMXking with two outputs"),
        (Device::Open, "Open DMX and simple cables"),
        (Device::Eurolite, "Eurolite USB-DMX512 PRO"),
    ];

    pub fn name(self) -> &'static str {
        Self::ALL.iter().find(|d| d.0 == self).map_or("USB", |d| d.1)
    }
}

/// An open way to the lights, and what people should know about it.
pub struct Opened {
    pub output: Box<dyn Output + Send>,
    pub remark: Option<String>,
    /// Nothing breaks if one message does not get through, so there is no
    /// reason to connect again.
    pub loose: bool,
}

impl Wire {
    pub fn name(&self) -> String {
        let at = |a: &Option<Ipv4Addr>, none: &str| a.map_or(none.to_string(), |a| a.to_string());
        match self {
            Wire::ArtNet { address } => format!("Art-Net {address}"),
            Wire::Sacn { address, .. } => format!("sACN {}", at(address, "multicast")),
            Wire::EspNet { address } => format!("ESP Net {}", at(address, "to everyone")),
            Wire::Ola { address } => format!("OLA {}", at(address, "on this computer")),
            Wire::Usb { port, device, universe } => {
                let port = port.rsplit('/').next().unwrap_or(port);
                match device {
                    Device::ProTwo => format!("USB {port}, universes {universe} and {}", universe.saturating_add(1)),
                    _ => format!("USB {port}, universe {universe}"),
                }
            }
        }
    }

    pub fn open(&self) -> io::Result<Opened> {
        let plain = |output: Box<dyn Output + Send>| Ok(Opened { output, remark: None, loose: !matches!(self, Wire::Ola { .. } | Wire::Usb { .. }) });
        match self {
            Wire::ArtNet { address } => plain(Box::new(ArtNet::new(*address)?)),
            Wire::Sacn { address, priority } => plain(Box::new(Sacn::new(*address, "Lichtwerk", *priority)?)),
            Wire::EspNet { address } => plain(Box::new(EspNet::new(address.unwrap_or(Ipv4Addr::BROADCAST))?)),
            Wire::Ola { address } => plain(Box::new(Ola::new((address.unwrap_or(Ipv4Addr::LOCALHOST), Ola::PORT).into())?)),
            Wire::Usb { port, device, universe } => match device {
                Device::Pro | Device::ProTwo => {
                    let mut o = EnttecPro::open(port, *universe)?;
                    o.two = *device == Device::ProTwo;
                    let remark = (!o.answers()).then(|| "Sending, but it does not answer like a DMX USB Pro. If the lights stay dark, try another kind of interface.".into());
                    Ok(Opened { output: Box::new(o), remark, loose: false })
                }
                Device::Eurolite => plain(Box::new(EnttecPro::eurolite(port, *universe)?)),
                Device::Open => plain(Box::new(OpenDmx::open(port, *universe)?)),
            },
        }
    }
}

/// In words for people.
fn told(e: &io::Error, wire: &str) -> String {
    match e.kind() {
        io::ErrorKind::NotFound if wire.starts_with("USB") => "Not plugged in. It goes on by itself when it is back.".into(),
        io::ErrorKind::PermissionDenied if wire.starts_with("USB") => "Another program uses this interface, or you may not use it.".into(),
        io::ErrorKind::ConnectionRefused if wire.starts_with("OLA") => "OLA does not answer. Is it running?".into(),
        _ if wire.starts_with("USB") => format!("The interface does not work: {e}"),
        _ => e.to_string(),
    }
}

#[derive(Default)]
struct State {
    /// The latest of each universe, and those not sent yet.
    frames: BTreeMap<u16, [u8; 512]>,
    fresh: Vec<u16>,
    problem: Option<String>,
    opened: bool,
    stop: bool,
}

type Shared = Arc<(Mutex<State>, Condvar)>;

fn lock(s: &Shared) -> MutexGuard<'_, State> {
    s.0.lock().unwrap_or_else(PoisonError::into_inner)
}

pub struct Connection {
    shared: Shared,
    thread: Option<JoinHandle<()>>,
}

/// Before the next try, and before a simple cable needs its picture again.
const AGAIN: Duration = Duration::from_secs(2);
const REFRESH: Duration = Duration::from_millis(30);

impl Connection {
    pub fn start(wire: &Wire) -> Connection {
        let w = wire.clone();
        Self::with(wire.name(), move || w.open())
    }

    fn with(name: String, open: impl Fn() -> io::Result<Opened> + Send + 'static) -> Connection {
        let shared = Shared::default();
        let s = shared.clone();
        let thread = std::thread::Builder::new().name("DMX".into()).spawn(move || work(&s, &name, open)).ok();
        Connection { shared, thread }
    }

    /// Waits until it works or fails for the first time.
    pub fn ready(&self) -> Result<(), String> {
        let until = Instant::now() + Duration::from_secs(5);
        let mut s = lock(&self.shared);
        while !s.opened && s.problem.is_none() && Instant::now() < until {
            s = self.shared.1.wait_timeout(s, Duration::from_millis(50)).unwrap_or_else(PoisonError::into_inner).0;
        }
        if s.opened { Ok(()) } else { Err(s.problem.clone().unwrap_or("no answer".into())) }
    }
}

fn work(shared: &Shared, name: &str, open: impl Fn() -> io::Result<Opened>) {
    let mut way: Option<Opened> = None;
    let mut next = Instant::now();
    loop {
        if way.is_none() && Instant::now() >= next {
            match open() {
                Ok(o) => {
                    let mut s = lock(shared);
                    (s.opened, s.problem) = (true, o.remark.clone());
                    // Whoever just came back knows nothing yet.
                    s.fresh = s.frames.keys().copied().collect();
                    way = Some(o);
                }
                Err(e) => {
                    let mut s = lock(shared);
                    (s.opened, s.problem) = (false, Some(told(&e, name)));
                    next = Instant::now() + AGAIN;
                }
            }
            shared.1.notify_all();
        }
        let (now, stop) = {
            let mut s = lock(shared);
            let wait = match &way {
                None => next.saturating_duration_since(Instant::now()),
                Some(o) if o.output.fades() => REFRESH,
                Some(_) => Duration::from_secs(1),
            };
            let idle = |s: &State| !s.stop && (way.is_none() || s.fresh.is_empty());
            if idle(&s) {
                s = shared.1.wait_timeout_while(s, wait, |s| idle(s)).unwrap_or_else(PoisonError::into_inner).0;
            }
            if s.fresh.is_empty() && way.as_ref().is_some_and(|o| o.output.fades()) {
                s.fresh = s.frames.keys().copied().collect();
            }
            // Without a way out they wait; only the latest counts.
            let now: Vec<(u16, [u8; 512])> = if way.is_some() { std::mem::take(&mut s.fresh).into_iter().filter_map(|u| Some((u, *s.frames.get(&u)?))).collect() } else { vec![] };
            (now, s.stop)
        };
        if let Some(o) = &mut way {
            let done = now.iter().try_for_each(|(u, dmx)| o.output.send(*u, dmx));
            match done {
                Ok(()) if o.loose && !now.is_empty() => lock(shared).problem = o.remark.clone(),
                Ok(()) => {}
                Err(e) => {
                    let mut s = lock(shared);
                    s.problem = Some(told(&e, name));
                    if !o.loose {
                        (s.opened, way, next) = (false, None, Instant::now() + AGAIN);
                    }
                }
            }
        }
        if stop {
            return;
        }
    }
}

impl Output for Connection {
    fn send(&mut self, universe: u16, dmx: &[u8; 512]) -> io::Result<()> {
        let mut s = lock(&self.shared);
        s.frames.insert(universe, *dmx);
        if !s.fresh.contains(&universe) {
            s.fresh.push(universe);
        }
        self.shared.1.notify_all();
        s.problem.clone().map_or(Ok(()), |p| Err(io::Error::other(p)))
    }
}

/// Sends what is left first, such as the dark at the end.
impl Drop for Connection {
    fn drop(&mut self) {
        lock(&self.shared).stop = true;
        self.shared.1.notify_all();
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    type Seen = Arc<Mutex<Vec<(u16, u8)>>>;

    struct Tape {
        seen: Seen,
        fails: Arc<Mutex<bool>>,
        fades: bool,
    }

    impl Output for Tape {
        fn send(&mut self, universe: u16, dmx: &[u8; 512]) -> io::Result<()> {
            if std::mem::take(&mut *self.fails.lock().unwrap()) {
                return Err(io::ErrorKind::BrokenPipe.into());
            }
            self.seen.lock().unwrap().push((universe, dmx[0]));
            Ok(())
        }

        fn fades(&self) -> bool {
            self.fades
        }
    }

    fn until(what: &str, mut ok: impl FnMut() -> bool) {
        let start = Instant::now();
        while !ok() {
            assert!(start.elapsed() < Duration::from_secs(10), "{what}");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    #[test]
    fn it_comes_back_and_ends_dark() {
        let (seen, fails, plugged) = (Seen::default(), Arc::new(Mutex::new(false)), Arc::new(Mutex::new(false)));
        let (s, f, p) = (seen.clone(), fails.clone(), plugged.clone());
        let mut c = Connection::with("USB test".into(), move || {
            if !*p.lock().unwrap() {
                return Err(io::ErrorKind::NotFound.into());
            }
            Ok(Opened { output: Box::new(Tape { seen: s.clone(), fails: f.clone(), fades: false }), remark: None, loose: false })
        });
        assert_eq!(c.ready().unwrap_err(), "Not plugged in. It goes on by itself when it is back.");
        assert!(c.send(1, &[5; 512]).is_err());
        *plugged.lock().unwrap() = true;
        // It gets what it missed, without being told again.
        until("plugged in", || *seen.lock().unwrap() == [(1, 5)]);
        until("no problem", || c.send(1, &[6; 512]).is_ok());
        *fails.lock().unwrap() = true;
        until("pulled out", || c.send(1, &[7; 512]).is_err());
        until("back", || seen.lock().unwrap().last() == Some(&(1, 7)) && c.send(1, &[7; 512]).is_ok());
        c.send(1, &[0; 512]).unwrap();
        c.send(2, &[0; 512]).unwrap();
        drop(c);
        let seen = seen.lock().unwrap();
        assert!(seen[seen.len() - 2..].iter().all(|s| s.1 == 0), "{:?}", &seen[seen.len() - 2..]);
    }

    #[test]
    fn a_lost_message_is_no_reason_to_stop() {
        let (seen, fails) = (Seen::default(), Arc::new(Mutex::new(true)));
        let (s, f) = (seen.clone(), fails.clone());
        let mut c = Connection::with("Art-Net".into(), move || Ok(Opened { output: Box::new(Tape { seen: s.clone(), fails: f.clone(), fades: false }), remark: None, loose: true }));
        c.ready().unwrap();
        let start = Instant::now();
        until("the next one", || {
            let _ = c.send(1, &[3; 512]);
            seen.lock().unwrap().len() > 1
        });
        assert!(start.elapsed() < Duration::from_secs(1));
        assert!(c.send(1, &[3; 512]).is_ok());
    }

    #[test]
    fn simple_cables_need_it_again_and_again() {
        let seen = Seen::default();
        let s = seen.clone();
        let mut c = Connection::with("USB test".into(), move || Ok(Opened { output: Box::new(Tape { seen: s.clone(), fails: Default::default(), fades: true }), remark: Some("hm".into()), loose: false }));
        c.ready().unwrap();
        assert_eq!(c.send(3, &[9; 512]).unwrap_err().to_string(), "hm");
        until("repeats", || seen.lock().unwrap().len() > 5);
        assert!(seen.lock().unwrap().iter().all(|s| *s == (3, 9)));
    }

    #[test]
    fn wires_are_kept_as_text() {
        let all = [
            Wire::ArtNet { address: Ipv4Addr::LOCALHOST }, Wire::Sacn { address: None, priority: 100 }, Wire::EspNet { address: None }, Wire::Ola { address: None },
            Wire::Usb { port: "/dev/cu.usbserial-1".into(), device: Device::ProTwo, universe: 3 },
        ];
        let text = serde_json::to_string(&all).unwrap();
        assert_eq!(serde_json::from_str::<Vec<Wire>>(&text).unwrap(), all);
        assert_eq!(all.map(|w| w.name()), ["Art-Net 127.0.0.1", "sACN multicast", "ESP Net to everyone", "OLA on this computer", "USB cu.usbserial-1, universes 3 and 4"]);
    }
}
