//! DMX that comes in, from a lighting desk or another program.

use super::*;
use serde::{Deserialize, Serialize};
use socket2::{Domain, Protocol, Socket, Type};
use std::{
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex, MutexGuard, PoisonError,
    },
    thread::JoinHandle,
};

/// Where DMX comes from. One universe each.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Source {
    ArtNet { universe: u16 },
    Sacn { universe: u16 },
    EspNet { universe: u16 },
    /// An interface like the DMX USB Pro. It counts as this universe.
    Usb { port: String, universe: u16 },
}

impl Source {
    pub fn name(&self) -> String {
        match self {
            Source::ArtNet { universe } => format!("Art-Net, universe {universe}"),
            Source::Sacn { universe } => format!("sACN, universe {universe}"),
            Source::EspNet { universe } => format!("ESP Net, universe {universe}"),
            Source::Usb { port, universe } => format!("USB {}, universe {universe}", port.rsplit('/').next().unwrap_or(port)),
        }
    }

    pub fn universe(&self) -> u16 {
        match self {
            Source::ArtNet { universe } | Source::Sacn { universe } | Source::EspNet { universe } | Source::Usb { universe, .. } => *universe,
        }
    }

    fn net(&self) -> Option<Net> {
        match self {
            Source::ArtNet { .. } => Some(Net::Art),
            Source::Sacn { .. } => Some(Net::Sacn),
            Source::EspNet { .. } => Some(Net::Esp),
            Source::Usb { .. } => None,
        }
    }
}

/// The protocols over the network. All universes of one share a socket, since
/// only one of several on the same port would get what is sent to us alone.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Net {
    Art,
    Sacn,
    Esp,
}

impl Net {
    fn port(self) -> u16 {
        match self {
            Net::Art => ArtNet::PORT,
            Net::Sacn => Sacn::PORT,
            Net::Esp => EspNet::PORT,
        }
    }
}

/// Gets the universe and its values from channel 1 on, as many as were sent.
pub type Sink = Arc<dyn Fn(u16, &[u8]) + Send + Sync>;

/// How it goes with a source.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Heard {
    pub problem: Option<String>,
    /// When something came in last.
    pub last: Option<Instant>,
    /// Another program listens as well, and may get it instead.
    pub shared: bool,
}

type Book = Arc<Mutex<Vec<(Source, Heard)>>>;

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

struct Job {
    sources: Vec<Source>,
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl Drop for Job {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

/// Everything that is listened to.
pub struct Inputs {
    sink: Sink,
    book: Book,
    jobs: Vec<Job>,
}

/// How often a thread looks whether it should stop, and tries again.
const LOOK: Duration = Duration::from_millis(100);
const AGAIN: Duration = Duration::from_secs(2);

impl Inputs {
    pub fn new(sink: Sink) -> Inputs {
        Inputs { sink, book: Book::default(), jobs: vec![] }
    }

    pub fn sources(&self) -> Vec<Source> {
        lock(&self.book).iter().map(|s| s.0.clone()).collect()
    }

    pub fn status(&self) -> Vec<(Source, Heard)> {
        lock(&self.book).clone()
    }

    /// Listens to these and nothing else. What stays goes on undisturbed.
    pub fn set(&mut self, sources: Vec<Source>) {
        let mut wanted: Vec<Vec<Source>> = [Net::Art, Net::Sacn, Net::Esp].into_iter()
            .map(|n| sources.iter().filter(|s| s.net() == Some(n)).cloned().collect())
            .filter(|g: &Vec<Source>| !g.is_empty()).collect();
        wanted.extend(sources.iter().filter(|s| s.net().is_none()).map(|s| vec![s.clone()]));
        self.jobs.retain(|j| wanted.contains(&j.sources));
        {
            let mut book = lock(&self.book);
            *book = sources.iter().map(|s| (s.clone(), book.iter().find(|b| b.0 == *s).map(|b| b.1.clone()).unwrap_or_default())).collect();
        }
        for sources in wanted {
            if self.jobs.iter().any(|j| j.sources == sources) {
                continue;
            }
            let stop = Arc::new(AtomicBool::new(false));
            let ear = Ear { sources: sources.clone(), sink: self.sink.clone(), book: self.book.clone(), stop: stop.clone() };
            let thread = std::thread::Builder::new().name("DMX input".into()).spawn(move || ear.work()).ok();
            self.jobs.push(Job { sources, stop, thread });
        }
    }
}

struct Ear {
    sources: Vec<Source>,
    sink: Sink,
    book: Book,
    stop: Arc<AtomicBool>,
}

impl Ear {
    fn stopped(&self) -> bool {
        self.stop.load(Ordering::Relaxed)
    }

    fn note(&self, change: impl Fn(&mut Heard), of: impl Fn(&Source) -> bool) {
        lock(&self.book).iter_mut().filter(|b| self.sources.contains(&b.0) && of(&b.0)).for_each(|b| change(&mut b.1));
    }

    fn heard(&self, universe: u16, values: &[u8]) {
        if self.sources.iter().any(|s| s.universe() == universe) {
            self.note(|h| h.last = Some(Instant::now()), |s| s.universe() == universe);
            (self.sink)(universe, &values[..values.len().min(512)]);
        }
    }

    fn work(&self) {
        while !self.stopped() {
            let r = match &self.sources[0] {
                Source::Usb { port, universe } => self.usb(port, *universe),
                s => s.net().map_or(Ok(()), |n| self.net(n)),
            };
            if let Err(e) = r {
                let usb = self.sources[0].net().is_none();
                let told = match e.kind() {
                    io::ErrorKind::NotFound if usb => "Not plugged in. It goes on by itself when it is back.".to_string(),
                    io::ErrorKind::PermissionDenied | io::ErrorKind::ResourceBusy if usb => "This interface is in use already, by another program or for output.".into(),
                    io::ErrorKind::AddrInUse => "Another program keeps this protocol for itself.".into(),
                    _ => e.to_string(),
                };
                self.note(|h| h.problem = Some(told.clone()), |_| true);
                let start = Instant::now();
                while !self.stopped() && start.elapsed() < AGAIN {
                    std::thread::sleep(LOOK);
                }
            }
        }
    }

    fn net(&self, net: Net) -> io::Result<()> {
        // Asking for the port alone fails if someone has it.
        let shared = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, net.port())).is_err();
        self.note(|h| h.shared = shared, |_| true);
        let socket = listen(net.port())?;
        if net == Net::Sacn {
            for s in &self.sources {
                let [a, b] = s.universe().to_be_bytes();
                socket.join_multicast_v4(&Ipv4Addr::new(239, 255, a, b), &Ipv4Addr::UNSPECIFIED)?;
            }
        }
        self.note(|h| h.problem = None, |_| true);
        self.hear(net, &socket)
    }

    fn hear(&self, net: Net, socket: &UdpSocket) -> io::Result<()> {
        socket.set_read_timeout(Some(LOOK))?;
        let mut leads: HashMap<u16, Lead> = HashMap::new();
        let mut b = [0; 1500];
        while !self.stopped() {
            let (n, from) = match socket.recv_from(&mut b) {
                Ok(r) => r,
                // Windows reports here that something sent earlier did not arrive.
                Err(e) if matches!(e.kind(), io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut | io::ErrorKind::Interrupted | io::ErrorKind::ConnectionReset) => continue,
                Err(e) => return Err(e),
            };
            let p = &b[..n];
            if net == Net::Art && is_poll(p) {
                let own = own_address(from);
                for r in self.replies(own) {
                    let _ = socket.send_to(&r, from);
                }
                continue;
            }
            let Some(d) = (match net {
                Net::Art => read_artnet(p),
                Net::Sacn => read_sacn(p),
                Net::Esp => read_espnet(p),
            }) else { continue };
            if ours(from) {
                continue;
            }
            let who = d.sender.unwrap_or(match from {
                SocketAddr::V4(a) => a.ip().to_bits().into(),
                SocketAddr::V6(a) => a.ip().to_bits(),
            });
            if Lead::follows(&mut leads, d.universe, who, d.priority, Instant::now()) {
                self.heard(d.universe, d.values);
            }
        }
        Ok(())
    }

    /// Desks look for us, and many send only to those who answer. One answer
    /// for each universe.
    fn replies(&self, own: Ipv4Addr) -> Vec<Vec<u8>> {
        self.sources.iter().enumerate().map(|(i, s)| artnet_reply(own, i as u8 + 1, s.universe())).collect()
    }

    fn usb(&self, port: &str, universe: u16) -> io::Result<()> {
        let port = serial(port, 57_600, serialport::StopBits::One)?;
        self.note(|h| h.problem = None, |_| true);
        self.read_usb(port, universe)
    }

    fn read_usb(&self, mut port: Port, universe: u16) -> io::Result<()> {
        // Send everything that comes in, not only changes.
        port.write_all(&[0x7e, 8, 1, 0, 0, 0xe7])?;
        let mut heard = vec![];
        let mut b = [0; 1024];
        while !self.stopped() {
            match port.read(&mut b) {
                // The end of the line: it was pulled out.
                Ok(0) => return Err(io::ErrorKind::NotFound.into()),
                Ok(n) => heard.extend(&b[..n]),
                Err(e) if matches!(e.kind(), io::ErrorKind::TimedOut | io::ErrorKind::Interrupted) => continue,
                Err(e) => return Err(e),
            }
            while let Some((label, body)) = next_message(&mut heard) {
                // First whether something got lost, then the start code.
                if let (5, [state, 0, values @ ..]) = (label, &body[..]) {
                    if state & 3 == 0 {
                        self.heard(universe, values);
                    }
                }
            }
        }
        Ok(())
    }
}

/// Takes the first whole message out of what an interface sent.
fn next_message(heard: &mut Vec<u8>) -> Option<(u8, Vec<u8>)> {
    loop {
        let start = heard.iter().position(|b| *b == 0x7e).unwrap_or(heard.len());
        heard.drain(..start);
        let len = u16::from_le_bytes([*heard.get(2)?, *heard.get(3)?]) as usize;
        if len <= 600 {
            let end = *heard.get(4 + len)?;
            if end == 0xe7 {
                let m = (heard[1], heard[4..4 + len].to_vec());
                heard.drain(..5 + len);
                return Some(m);
            }
        }
        // That was a value, not a beginning.
        heard.remove(0);
    }
}

/// Shares the port with other programs that listen.
fn listen(port: u16) -> io::Result<UdpSocket> {
    let s = Socket::new(Domain::IPV4, Type::DGRAM, Some(Protocol::UDP))?;
    s.set_reuse_address(true)?;
    #[cfg(unix)]
    s.set_reuse_port(true)?;
    s.set_broadcast(true)?;
    s.bind(&SocketAddr::from((Ipv4Addr::UNSPECIFIED, port)).into())?;
    Ok(s.into())
}

/// The address others reach us at.
fn own_address(from: SocketAddr) -> Ipv4Addr {
    let find = || -> io::Result<SocketAddr> {
        let s = UdpSocket::bind("0.0.0.0:0")?;
        s.connect(from)?;
        s.local_addr()
    };
    match find() {
        Ok(SocketAddr::V4(a)) => *a.ip(),
        _ => Ipv4Addr::UNSPECIFIED,
    }
}

/// Where our own outputs send from.
static OWN: Mutex<Vec<u16>> = Mutex::new(vec![]);

/// Outputs put their sockets here, so that we do not follow ourselves.
pub(crate) fn remember_own(s: &UdpSocket) {
    if let Ok(a) = s.local_addr() {
        lock(&OWN).push(a.port());
    }
}

pub(crate) fn forget_own(s: &UdpSocket) {
    if let Ok(a) = s.local_addr() {
        let mut own = lock(&OWN);
        if let Some(i) = own.iter().position(|p| *p == a.port()) {
            own.swap_remove(i);
        }
    }
}

fn ours(from: SocketAddr) -> bool {
    // Only an address of this computer can be taken.
    lock(&OWN).contains(&from.port()) && UdpSocket::bind((from.ip(), 0)).is_ok()
}

/// Who a universe is taken from, if several send it: whoever has the higher
/// priority, else whoever came first.
struct Lead {
    who: u128,
    priority: u8,
    last: Instant,
}

impl Lead {
    fn follows(all: &mut HashMap<u16, Lead>, universe: u16, who: u128, priority: u8, now: Instant) -> bool {
        let new = Lead { who, priority, last: now };
        match all.get_mut(&universe) {
            Some(l) if l.who != who && priority <= l.priority && now.saturating_duration_since(l.last) < Duration::from_millis(2500) => false,
            Some(l) => {
                *l = new;
                true
            }
            None => {
                all.insert(universe, new);
                true
            }
        }
    }
}

#[derive(Debug, PartialEq)]
struct Data<'a> {
    universe: u16,
    priority: u8,
    sender: Option<u128>,
    values: &'a [u8],
}

fn two(p: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_be_bytes([*p.get(at)?, *p.get(at + 1)?]))
}

fn is_poll(p: &[u8]) -> bool {
    p.starts_with(b"Art-Net\0\x00\x20")
}

fn read_artnet(p: &[u8]) -> Option<Data<'_>> {
    if !p.starts_with(b"Art-Net\0\x00\x50") {
        return None;
    }
    let universe = u16::from_le_bytes([*p.get(14)?, *p.get(15)? & 0x7f]);
    let len = two(p, 16)?.min(512) as usize;
    Some(Data { universe, priority: 0, sender: None, values: p.get(18..18 + len)? })
}

fn read_sacn(p: &[u8]) -> Option<Data<'_>> {
    let is = |at: usize, what: &[u8]| p.get(at..at + what.len()) == Some(what);
    // Data, and within it values with the usual start code.
    if !(is(4, b"ASC-E1.17\0\0\0") && is(18, &[0, 0, 0, 4]) && is(40, &[0, 0, 0, 2]) && is(117, &[2]) && is(125, &[0])) {
        return None;
    }
    // Only a preview, or the last word of a sender.
    if p.get(112)? & 0xc0 != 0 {
        return None;
    }
    let count = (two(p, 123)?.checked_sub(1)?).min(512) as usize;
    Some(Data { universe: two(p, 113)?, priority: *p.get(108)?, sender: Some(u128::from_be_bytes(p.get(22..38)?.try_into().ok()?)), values: p.get(126..126 + count)? })
}

fn read_espnet(p: &[u8]) -> Option<Data<'_>> {
    // The usual start code, and plain values.
    if !p.starts_with(b"ESDD") || p.get(5..7)? != [0, 1] {
        return None;
    }
    let len = two(p, 7)?.min(512) as usize;
    Some(Data { universe: (*p.get(4)?).into(), priority: 0, sender: None, values: p.get(9..9 + len)? })
}

/// Says that we take in a universe.
fn artnet_reply(own: Ipv4Addr, index: u8, universe: u16) -> Vec<u8> {
    let mut p = vec![0; 239];
    let mut put = |at: usize, what: &[u8]| p[at..at + what.len()].copy_from_slice(what);
    put(0, b"Art-Net\0\x00\x21");
    put(10, &own.octets());
    put(14, &ArtNet::PORT.to_le_bytes());
    let [high, low] = universe.to_be_bytes();
    put(18, &[high & 0x7f, low >> 4]);
    put(20, &[0x00, 0xff]); // no maker's code
    put(26, b"Lichtpult");
    put(44, b"Lichtpult lighting control");
    put(108, b"#0001 [0000] ok");
    put(172, &[0, 1]);
    // One port that takes DMX from the network, and does so.
    put(174, &[0x80]);
    put(182, &[0x80]);
    put(190, &[low & 0x0f]);
    put(200, &[1]); // a controller
    put(207, &own.octets());
    put(211, &[index]);
    put(212, &[0x08]); // knows universes above 255
    p
}

#[cfg(test)]
mod tests {
    use super::*;

    type Got = Arc<Mutex<Vec<(u16, usize, u8)>>>;

    fn ear(sources: Vec<Source>) -> (Ear, Got) {
        let got = Got::default();
        let g = got.clone();
        let sink: Sink = Arc::new(move |u, v: &[u8]| lock(&g).push((u, v.len(), v[0])));
        let book = Book::default();
        *lock(&book) = sources.iter().map(|s| (s.clone(), Heard::default())).collect();
        (Ear { sources, sink, book, stop: Default::default() }, got)
    }

    fn until(what: &str, mut ok: impl FnMut() -> bool) {
        let start = Instant::now();
        while !ok() {
            assert!(start.elapsed() < Duration::from_secs(5), "{what}");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    #[test]
    fn reads_what_we_send() {
        let mut dmx = [0; 512];
        (dmx[0], dmx[511]) = (7, 9);
        let p = artnet_packet(300, 1, &dmx);
        assert_eq!(read_artnet(&p), Some(Data { universe: 300, priority: 0, sender: None, values: &dmx }));
        let id = Uuid::from_u128(5);
        let p = sacn_packet(300, 1, 120, "x", id, &dmx);
        assert_eq!(read_sacn(&p), Some(Data { universe: 300, priority: 120, sender: Some(5), values: &dmx }));
        let mut preview = p.clone();
        preview[112] = 0x80;
        assert_eq!(read_sacn(&preview), None);
        let e = espnet_packet(30, &dmx).unwrap();
        assert_eq!(read_espnet(&e), Some(Data { universe: 30, priority: 0, sender: None, values: &dmx }));
    }

    #[test]
    fn rubbish_does_no_harm() {
        let whole = [artnet_packet(1, 1, &[1; 512]), sacn_packet(1, 1, 1, "x", Uuid::nil(), &[1; 512]), espnet_packet(1, &[1; 512]).unwrap()];
        for w in &whole {
            for n in 0..w.len() {
                // Cut off anywhere, or too long a length.
                let mut p = w[..n].to_vec();
                assert!(read_artnet(&p).is_none() && read_sacn(&p).is_none() && read_espnet(&p).is_none(), "{n}");
                p.iter_mut().skip(n.saturating_sub(3)).for_each(|b| *b = 255);
                let _ = (read_artnet(&p), read_sacn(&p), read_espnet(&p));
            }
        }
    }

    #[test]
    fn one_sender_leads() {
        let (mut all, t) = (HashMap::new(), Instant::now());
        let mut from = |who, priority, ms| Lead::follows(&mut all, 1, who, priority, t + Duration::from_millis(ms));
        assert!(from(1, 100, 0));
        assert!(!from(2, 100, 10), "the first stays");
        assert!(from(3, 150, 20), "more important");
        assert!(!from(1, 100, 30));
        assert!(from(1, 100, 3000), "the other is gone");
    }

    #[test]
    fn over_the_network() {
        let (ear, got) = ear(vec![Source::ArtNet { universe: 1 }, Source::ArtNet { universe: 20 }]);
        let here = UdpSocket::bind("127.0.0.1:0").unwrap();
        let to = here.local_addr().unwrap();
        let (stop, book) = (ear.stop.clone(), ear.book.clone());
        let t = std::thread::spawn(move || ear.hear(Net::Art, &here));
        let desk = UdpSocket::bind("127.0.0.1:0").unwrap();
        desk.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
        // It asks who is there, and learns of both universes.
        desk.send_to(b"Art-Net\0\x00\x20\x00\x0e\x02\x00", to).unwrap();
        let mut b = [0; 500];
        for (index, sub, low) in [(1, 0, 1), (2, 1, 4)] {
            assert_eq!(desk.recv(&mut b).unwrap(), 239);
            assert_eq!((&b[8..10], &b[10..14], b[19], b[190], b[211]), (&[0, 0x21][..], &[127, 0, 0, 1][..], sub, low, index));
        }
        // Our own output does not count, nor does a universe nobody asked for.
        let own = UdpSocket::bind("127.0.0.1:0").unwrap();
        remember_own(&own);
        own.send_to(&artnet_packet(1, 1, &[3; 512]), to).unwrap();
        desk.send_to(&artnet_packet(2, 1, &[4; 512]), to).unwrap();
        desk.send_to(&artnet_packet(20, 1, &[5; 512]), to).unwrap();
        until("the desk", || *lock(&got) == [(20, 512, 5)]);
        forget_own(&own);
        assert!(lock(&book)[0].1.last.is_none() && lock(&book)[1].1.last.is_some());
        stop.store(true, Ordering::Relaxed);
        t.join().unwrap().unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn from_an_interface() {
        let (mut far, near) = serialport::TTYPort::pair().unwrap();
        serialport::SerialPort::set_timeout(&mut far, Duration::from_secs(2)).unwrap();
        let mut near: Port = Box::new(near);
        near.set_timeout(LOOK).unwrap();
        let (ear, got) = ear(vec![Source::Usb { port: "x".into(), universe: 4 }]);
        let stop = ear.stop.clone();
        let t = std::thread::spawn(move || ear.read_usb(near, 4));
        let mut ask = [0; 6];
        far.read_exact(&mut ask).unwrap();
        assert_eq!(ask, [0x7e, 8, 1, 0, 0, 0xe7]);
        // Rubbish, a frame with something lost, a good short one in two pieces.
        far.write_all(&[1, 0x7e, 0xe7, 3]).unwrap();
        far.write_all(&[0x7e, 5, 4, 0, 1, 0, 80, 80, 0xe7]).unwrap();
        far.write_all(&[0x7e, 5, 5, 0, 0, 0, 0x7e]).unwrap();
        std::thread::sleep(Duration::from_millis(20));
        far.write_all(&[8, 0xe7, 0xe7]).unwrap();
        until("the frame", || *lock(&got) == [(4, 3, 0x7e)]);
        stop.store(true, Ordering::Relaxed);
        t.join().unwrap().unwrap();
    }

    #[test]
    fn sources_come_and_go() {
        let mut i = Inputs::new(Arc::new(|_, _| ()));
        let usb = Source::Usb { port: "/dev/no-such-interface".into(), universe: 1 };
        i.set(vec![usb.clone()]);
        until("the problem", || i.status()[0].1.problem.as_deref().is_some_and(|p| p.starts_with("Not plugged in")));
        assert_eq!(i.sources(), [usb]);
        i.set(vec![]);
        assert!(i.status().is_empty() && i.jobs.is_empty());
    }
}
