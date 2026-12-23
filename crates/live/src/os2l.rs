//! OS2L, Open Sound to Light: how VirtualDJ sends its beat and presses
//! buttons. The lighting program is the server and makes itself known by
//! Bonjour. Messages are JSON objects, one after the other without a mark
//! between them; see os2l.org.

use crate::{log::{Came, Kind}, Command, Live};
use lichtpult_core::{Os2lFrom, Show};
use serde_json::{json, Value as Json};
use std::{
    collections::{BTreeMap, BTreeSet},
    io::{ErrorKind, Read, Write},
    net::{IpAddr, Ipv4Addr, SocketAddr, TcpListener, TcpStream},
    sync::{Arc, Mutex},
    time::Duration,
};
use uuid::Uuid;

/// Tried first, for programs that need an address. The standard has none.
pub const PORT: u16 = 21601;
/// Far more than any message needs.
const LONGEST: usize = 64 * 1024;
const MOST_CLIENTS: usize = 8;

/// For the settings window.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Status {
    /// Port it listens on, if it is switched on.
    pub port: Option<u16>,
    pub clients: usize,
    /// Tempo of the beat that is coming in.
    pub bpm: Option<f64>,
    /// Other programs find it by themselves.
    pub announced: bool,
    pub problem: Option<String>,
    /// The last button, and what came of it.
    pub last: Option<Result<String, String>>,
}

#[derive(Default)]
struct State {
    status: Status,
    beat: f64,
}

pub struct Os2l {
    live: Arc<Live>,
    state: Mutex<State>,
}

struct Client {
    stream: TcpStream,
    buffer: Vec<u8>,
    /// Names with the page they were asked for with.
    asked: BTreeSet<(String, String)>,
    /// What this program knows of the cues.
    told: BTreeMap<(String, Option<String>), bool>,
}

/// Takes whole messages off the front of what has arrived.
fn messages(buffer: &mut Vec<u8>) -> Result<Vec<Json>, ()> {
    let mut all = serde_json::Deserializer::from_slice(buffer).into_iter::<Json>();
    let mut out = vec![];
    let mut bad = false;
    loop {
        match all.next() {
            Some(Ok(m)) => out.push(m),
            Some(Err(e)) => {
                bad = !e.is_eof();
                break;
            }
            None => break,
        }
    }
    let used = all.byte_offset();
    buffer.drain(..used.min(buffer.len()));
    if bad || buffer.len() > LONGEST { Err(()) } else { Ok(out) }
}

/// The cues a button means. Several of one name all count.
fn cues(show: &Show, name: &str, page: &str, here: &[usize]) -> Vec<Uuid> {
    let same = |a: &str, b: &str| a.trim().to_lowercase() == b.trim().to_lowercase();
    let mut out = vec![];
    for (i, p) in show.pages.iter().enumerate() {
        let meant = match page.trim() {
            "" | "*" => true,
            "-" => here.contains(&i),
            n => same(&p.name, n),
        };
        for c in p.cues.iter().chain(&p.cuelist).filter(|_| meant) {
            if show.cues.get(c).is_some_and(|c| same(&c.name, name)) && !out.contains(c) {
                out.push(*c);
            }
        }
    }
    out
}

impl Os2l {
    /// Without a network; messages can be passed to [`Os2l::receive`].
    pub fn new(live: Arc<Live>) -> Arc<Os2l> {
        Arc::new(Os2l { live, state: Mutex::default() })
    }

    /// Listens whenever the show asks for it. `port` 0 takes any.
    pub fn serve(live: Arc<Live>, port: u16) -> Arc<Os2l> {
        let o = Os2l::new(live);
        let me = o.clone();
        std::thread::spawn(move || me.run(port));
        o
    }

    pub fn status(&self) -> Status {
        let s = crate::lock(&self.state);
        Status { bpm: s.status.bpm.filter(|_| self.live.now() - s.beat < 4.0), ..s.status.clone() }
    }

    fn run(&self, port: u16) {
        let mut from = Os2lFrom::Nobody;
        let mut server: Option<(TcpListener, Option<announce::Announced>)> = None;
        let mut clients: Vec<Client> = vec![];
        let mut turn = 0u32;
        while !self.live.stopped() {
            let want = self.live.read(|e| e.show().os2l);
            // A port that was taken is tried again after a while.
            if want != from || (server.is_none() && want != Os2lFrom::Nobody && turn % 40 == 0) {
                from = want;
                clients.clear();
                server = None;
                let made = if from == Os2lFrom::Nobody { Ok(None) } else { open(from, port).map(Some) };
                let mut s = crate::lock(&self.state);
                s.status = Status::default();
                match made {
                    Ok(Some(l)) => {
                        let at = l.local_addr().map_or(0, |a| a.port());
                        let known = announce::announce(at, from == Os2lFrom::Network);
                        (s.status.port, s.status.announced) = (Some(at), known.is_some());
                        server = Some((l, known));
                    }
                    Ok(None) => {}
                    Err(e) => s.status.problem = Some(e.to_string()),
                }
            }
            turn = turn.wrapping_add(1);
            let Some((listener, _)) = &server else {
                std::thread::sleep(Duration::from_millis(100));
                continue;
            };
            while let Ok((stream, _)) = listener.accept() {
                if clients.len() < MOST_CLIENTS && stream.set_nonblocking(true).is_ok() {
                    let _ = stream.set_nodelay(true);
                    clients.push(Client { stream, buffer: vec![], asked: BTreeSet::new(), told: BTreeMap::new() });
                }
            }
            clients.retain_mut(|c| self.hear(c) && (turn % 5 != 0 || self.tell(c)));
            crate::lock(&self.state).status.clients = clients.len();
            // The beat should not come in late.
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    /// False if the program is gone or talks nonsense.
    fn hear(&self, c: &mut Client) -> bool {
        let mut some = [0; 4096];
        // A flood must not keep the others waiting.
        for _ in 0..16 {
            match c.stream.read(&mut some) {
                Ok(0) => return false,
                Ok(n) => c.buffer.extend(&some[..n]),
                Err(e) if e.kind() == ErrorKind::WouldBlock => break,
                Err(e) if e.kind() == ErrorKind::Interrupted => continue,
                Err(_) => return false,
            }
            let Ok(all) = messages(&mut c.buffer) else { return false };
            for m in all {
                if let (Some(name), Some(page)) = (m["name"].as_str(), m["page"].as_str().filter(|p| !p.is_empty())) {
                    if c.asked.len() < 1000 {
                        c.asked.insert((name.into(), page.into()));
                    }
                }
                self.receive(&m);
            }
        }
        true
    }

    /// Tells which cues are on, so that pads light up. Changes only.
    fn tell(&self, c: &mut Client) -> bool {
        let (show, active) = self.live.read(|e| (e.show_arc(), e.active_cues()));
        let here = self.live.pages();
        let mut now: BTreeMap<(String, Option<String>), bool> = BTreeMap::new();
        for cue in show.cues.values() {
            *now.entry((cue.name.clone(), None)).or_default() |= active.contains(&cue.id);
        }
        for (name, page) in &c.asked {
            let on = cues(&show, name, page, &here).iter().any(|c| active.contains(c));
            now.insert((name.clone(), Some(page.clone())), on);
        }
        let mut out = String::new();
        for ((name, page), on) in &now {
            // Off is what a program assumes of a cue it never heard of.
            if c.told.get(&(name.clone(), page.clone())).copied().unwrap_or(false) != *on {
                let mut m = json!({ "evt": "feedback", "name": name, "state": if *on { "on" } else { "off" } });
                if let Some(p) = page {
                    m["page"] = json!(p);
                }
                out += &m.to_string();
            }
        }
        c.told = now;
        // Who does not listen for so long that this is full is cut off.
        out.is_empty() || c.stream.write_all(out.as_bytes()).is_ok()
    }

    pub fn receive(&self, m: &Json) {
        let came = self.act(m);
        self.live.log.add(Kind::Os2l, || (String::new(), m.to_string(), came));
    }

    fn act(&self, m: &Json) -> Came {
        match m["evt"].as_str() {
            Some("beat") => {
                let Some(bpm) = m["bpm"].as_f64().filter(|b| (20.0..=400.0).contains(b)) else { return Came::Failed("a beat needs a tempo from 20 to 400".into()) };
                self.live.bar_at(bpm, m["pos"].as_f64().filter(|p| p.abs() < 1e9));
                let mut s = crate::lock(&self.state);
                (s.status.bpm, s.beat) = (Some(bpm), self.live.now());
                Came::Done(format!("beat at {bpm:.0} bpm"))
            }
            Some("btn") => {
                let r = self.button(m["name"].as_str().unwrap_or(""), m["page"].as_str().unwrap_or(""), m["state"].as_str());
                crate::lock(&self.state).status.last = Some(r.clone());
                r.map_or_else(Came::Failed, Came::Done)
            }
            // "cmd" has numbers that each lighting program gives its own meaning.
            _ => Came::Nothing("Lichtpult does not use this message"),
        }
    }

    fn button(&self, name: &str, page: &str, state: Option<&str>) -> Result<String, String> {
        let show = self.live.show();
        let all = cues(&show, name, page, &self.live.pages());
        if all.is_empty() {
            return Err(match page {
                "" | "*" | "-" => format!("there is no cue \"{name}\""),
                p => format!("there is no cue \"{name}\" on a page \"{p}\""),
            });
        }
        let active = self.live.read(|e| e.active_cues());
        // Some pads only ever say "on": then a second push switches off.
        let on = state != Some("off") && !all.iter().all(|c| active.contains(c));
        for c in &all {
            let cue = c.to_string();
            self.live.apply(if on { Command::Activate { cue, fade: None } } else { Command::Deactivate { cue, fade: None } })?;
        }
        Ok(format!("{name} {}", if on { "on" } else { "off" }))
    }
}

fn open(from: Os2lFrom, port: u16) -> std::io::Result<TcpListener> {
    let ip = if from == Os2lFrom::Network { Ipv4Addr::UNSPECIFIED } else { Ipv4Addr::LOCALHOST };
    let at = |p| TcpListener::bind(SocketAddr::new(IpAddr::V4(ip), p));
    let l = at(port).or_else(|_| at(0))?;
    l.set_nonblocking(true)?;
    Ok(l)
}

/// Makes the service known under its type, so that nobody has to type an
/// address. macOS has Bonjour built in.
#[cfg(target_os = "macos")]
mod announce {
    use std::{ffi::{c_char, c_void, CStr}, ptr::{null, null_mut}};

    extern "C" {
        #[allow(clippy::too_many_arguments)]
        fn DNSServiceRegister(
            service: *mut *mut c_void, flags: u32, interface: u32, name: *const c_char, kind: *const c_char, domain: *const c_char, host: *const c_char,
            port: u16, text_len: u16, text: *const c_void, reply: *const c_void, context: *mut c_void,
        ) -> i32;
        fn DNSServiceRefDeallocate(service: *mut c_void);
    }

    /// Known for as long as this lives.
    pub struct Announced(*mut c_void);

    impl Drop for Announced {
        fn drop(&mut self) {
            // SAFETY: made by DNSServiceRegister, and freed only here.
            unsafe { DNSServiceRefDeallocate(self.0) }
        }
    }

    pub fn announce(port: u16, network: bool) -> Option<Announced> {
        const NAME: &CStr = c"Lichtpult";
        const KIND: &CStr = c"_os2l._tcp";
        const HERE: &CStr = c"localhost.";
        // Others in the network do not even see a service for this computer only.
        let (interface, host) = if network { (0, null()) } else { (u32::MAX, HERE.as_ptr()) };
        let mut service = null_mut();
        // SAFETY: the texts end with a zero and live forever; without a reply
        // function the system calls nothing back.
        let e = unsafe {
            DNSServiceRegister(&mut service, 0, interface, NAME.as_ptr(), KIND.as_ptr(), null(), host, port.to_be(), 0, null(), null(), null_mut())
        };
        (e == 0).then_some(Announced(service))
    }
}

#[cfg(not(target_os = "macos"))]
mod announce {
    pub use crate::announce::Announced;

    pub fn announce(port: u16, network: bool) -> Option<Announced> {
        // Several computers can run Lichtpult.
        let mark = uuid::Uuid::new_v4().simple().to_string()[..4].to_string();
        let s = crate::announce::Service { name: format!("Lichtpult {mark}"), kind: "_os2l._tcp".into(), host: format!("lichtpult-{mark}"), port };
        crate::announce::announce(s, network).ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn takes_messages_apart() {
        let mut b = br#"{"evt":"btn","name":"a}{b"}{"evt":"beat"} {"evt":"#.to_vec();
        assert_eq!(messages(&mut b).unwrap().len(), 2);
        b.extend(br#""x"}"#);
        assert_eq!(messages(&mut b).unwrap(), [json!({ "evt": "x" })]);
        assert!(messages(&mut b).unwrap().is_empty());
        assert!(messages(&mut b"GET / HTTP/1.1".to_vec()).is_err());
        assert!(messages(&mut [b"\"".to_vec(), vec![b'a'; LONGEST + 1]].concat()).is_err());
    }
}
