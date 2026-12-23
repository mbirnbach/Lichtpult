//! Makes a service known in the local network (mDNS and DNS-SD, RFC 6762 and
//! 6763), for systems that do not come with it. Only what one service needs.

use socket2::{Domain, Protocol, Socket, Type};
use std::{
    io::Result,
    net::{Ipv4Addr, SocketAddr, SocketAddrV4, UdpSocket},
    sync::{atomic::{AtomicBool, Ordering}, Arc},
    thread::JoinHandle,
    time::{Duration, Instant},
};

const GROUP: Ipv4Addr = Ipv4Addr::new(224, 0, 0, 251);
const PORT: u16 = 5353;
const A: u16 = 1;
const PTR: u16 = 12;
const TXT: u16 = 16;
const SRV: u16 = 33;
const ANY: u16 = 255;
/// How long others may remember it, in seconds.
const KNOWN: u32 = 120;

#[derive(Clone)]
pub struct Service {
    /// What people see, up to 63 bytes.
    pub name: String,
    /// Such as `_os2l._tcp`.
    pub kind: String,
    /// The name of this computer for it, without `.local`.
    pub host: String,
    pub port: u16,
}

type Name = Vec<Vec<u8>>;

impl Service {
    fn kind(&self) -> Name {
        self.kind.split('.').chain(["local"]).map(|p| p.as_bytes().to_vec()).collect()
    }

    fn instance(&self) -> Name {
        [vec![self.name.as_bytes().to_vec()], self.kind()].concat()
    }

    fn host(&self) -> Name {
        vec![self.host.as_bytes().to_vec(), b"local".to_vec()]
    }

    /// Everything there is to know. `alone` is an answer to one program that
    /// asked by itself: it gets its question back.
    fn packet(&self, at: Ipv4Addr, known: u32, alone: Option<(u16, &[u8])>) -> Vec<u8> {
        let (id, question) = alone.unwrap_or((0, &[]));
        let mut p = id.to_be_bytes().to_vec();
        p.extend([0x84, 0, 0, alone.is_some() as u8, 0, 4, 0, 0, 0, 0]);
        p.extend(question);
        // Our own names replace what others remembered of them.
        let own: u16 = if alone.is_some() { 1 } else { 0x8001 };
        let mut record = |name: &Name, kind: u16, class: u16, data: Vec<u8>| {
            write(&mut p, name);
            p.extend(kind.to_be_bytes());
            p.extend(class.to_be_bytes());
            p.extend(known.to_be_bytes());
            p.extend((data.len() as u16).to_be_bytes());
            p.extend(data);
        };
        let mut instance = vec![];
        write(&mut instance, &self.instance());
        let mut place = [&[0; 4][..], &self.port.to_be_bytes()].concat();
        write(&mut place, &self.host());
        record(&self.kind(), PTR, 1, instance);
        record(&self.instance(), SRV, own, place);
        record(&self.instance(), TXT, own, vec![0]);
        record(&self.host(), A, own, at.octets().to_vec());
        p
    }

    /// The first question in a packet that is about us, as it stands there.
    fn asked<'a>(&self, p: &'a [u8]) -> Option<&'a [u8]> {
        let two = |at: usize| Some(u16::from_be_bytes([*p.get(at)?, *p.get(at + 1)?]));
        if two(2)? & 0x8000 != 0 {
            return None;
        }
        let mut at = 12;
        for _ in 0..two(4)? {
            let (name, end) = read(p, at)?;
            let kind = two(end)?;
            let is = |n: Name, k: &[u16]| n.len() == name.len() && n.iter().zip(&name).all(|(a, b)| a.eq_ignore_ascii_case(b)) && (kind == ANY || k.contains(&kind));
            two(end + 2)?;
            if is(self.kind(), &[PTR]) || is(self.instance(), &[SRV, TXT]) || is(self.host(), &[A]) {
                return p.get(at..end + 4);
            }
            at = end + 4;
        }
        None
    }
}

fn write(p: &mut Vec<u8>, name: &Name) {
    for part in name {
        let n = part.len().min(63);
        p.push(n as u8);
        p.extend(&part[..n]);
    }
    p.push(0);
}

/// The name at a place, and where it ends.
fn read(p: &[u8], mut at: usize) -> Option<(Name, usize)> {
    let (mut out, mut end) = (vec![], None);
    for _ in 0..128 {
        let n = *p.get(at)? as usize;
        match n {
            0 => return Some((out, end.unwrap_or(at + 1))),
            // The rest is somewhere else.
            0xc0.. => {
                end.get_or_insert(at + 2);
                at = (n & 0x3f) << 8 | *p.get(at + 1)? as usize;
            }
            64.. => return None,
            _ => {
                out.push(p.get(at + 1..at + 1 + n)?.to_vec());
                at += n + 1;
            }
        }
    }
    None
}

/// Known for as long as this lives.
pub struct Announced {
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl Drop for Announced {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

/// Without `network` nothing leaves this computer.
pub fn announce(service: Service, network: bool) -> Result<Announced> {
    let s = Socket::new(Domain::IPV4, Type::DGRAM, Some(Protocol::UDP))?;
    // Other programs answer for their own services at the same port.
    s.set_reuse_address(true)?;
    #[cfg(unix)]
    s.set_reuse_port(true)?;
    s.bind(&SocketAddr::from((Ipv4Addr::UNSPECIFIED, PORT)).into())?;
    s.join_multicast_v4(&GROUP, &Ipv4Addr::UNSPECIFIED)?;
    s.set_multicast_loop_v4(true)?;
    s.set_multicast_ttl_v4(if network { 255 } else { 0 })?;
    run(s.into(), service, network, Some(SocketAddrV4::new(GROUP, PORT).into()))
}

fn run(s: UdpSocket, service: Service, network: bool, group: Option<SocketAddr>) -> Result<Announced> {
    s.set_read_timeout(Some(Duration::from_millis(100)))?;
    let stop = Arc::new(AtomicBool::new(false));
    let over = stop.clone();
    let thread = std::thread::Builder::new().name("announce".into()).spawn(move || {
        let everyone = |known| {
            if let Some(group) = group {
                let _ = s.send_to(&service.packet(here(group, network), known, None), group);
            }
        };
        let (start, mut said, mut b) = (Instant::now(), 0, [0; 9000]);
        while !over.load(Ordering::Relaxed) {
            // Three times, since a packet can get lost.
            if said < 3 && start.elapsed() >= Duration::from_secs(said) {
                everyone(KNOWN);
                said += 1;
            }
            let Ok((n, from)) = s.recv_from(&mut b) else { continue };
            let Some(question) = service.asked(&b[..n]) else { continue };
            // Whoever asks from another port cannot hear the group.
            if from.port() == PORT {
                everyone(KNOWN);
            } else if network || ours(from) {
                let id = u16::from_be_bytes([b[0], b[1]]);
                let _ = s.send_to(&service.packet(here(from, network), 10, Some((id, question))), from);
            }
        }
        // Gone.
        everyone(0);
    })?;
    Ok(Announced { stop, thread: Some(thread) })
}

/// Our address as seen from there. Connecting sends nothing.
fn here(to: SocketAddr, network: bool) -> Ipv4Addr {
    let ask = || {
        let s = UdpSocket::bind("0.0.0.0:0").ok()?;
        s.connect(to).ok()?;
        match s.local_addr().ok()? {
            SocketAddr::V4(a) if !a.ip().is_unspecified() => Some(*a.ip()),
            _ => None,
        }
    };
    if network { ask().unwrap_or(Ipv4Addr::LOCALHOST) } else { Ipv4Addr::LOCALHOST }
}

/// Is the other side a program on this computer? Then both have one address.
fn ours(from: SocketAddr) -> bool {
    from.ip().is_loopback() || from.ip() == here(from, true)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn service() -> Service {
        Service { name: "Lichtpult 1a2b".into(), kind: "_os2l._tcp".into(), host: "lichtpult-1a2b".into(), port: 21601 }
    }

    fn question(name: Name, kind: u16) -> Vec<u8> {
        let mut q = vec![0x12, 0x34, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0];
        write(&mut q, &name);
        q.extend(kind.to_be_bytes());
        q.extend([0, 1]);
        q
    }

    /// Kind, time to remember it and data of each record.
    fn records(p: &[u8]) -> Vec<(u16, u32, Vec<u8>)> {
        let two = |at: usize| u16::from_be_bytes([p[at], p[at + 1]]);
        let mut at = 12;
        for _ in 0..two(4) {
            at = read(p, at).unwrap().1 + 4;
        }
        (0..two(6)).map(|_| {
            let end = read(p, at).unwrap().1;
            let data = end + 10;
            at = data + two(end + 8) as usize;
            (two(end), u32::from_be_bytes(p[end + 4..end + 8].try_into().unwrap()), p[data..at].to_vec())
        }).collect()
    }

    #[test]
    fn knows_its_questions() {
        let s = service();
        let upper = s.kind().into_iter().map(|p| p.to_ascii_uppercase()).collect();
        for (name, kind, ours) in [
            (s.kind(), PTR, true), (upper, PTR, true), (s.kind(), ANY, true), (s.kind(), A, false), (s.instance(), SRV, true), (s.host(), A, true),
            (vec![b"_hue".to_vec(), b"_tcp".to_vec(), b"local".to_vec()], PTR, false),
        ] {
            let q = question(name, kind);
            assert_eq!(s.asked(&q), ours.then_some(&q[12..]));
            // Answers of others, cut off and twisted packets do no harm.
            for n in 0..q.len() {
                s.asked(&q[..n]);
                let mut t = q.clone();
                t[n] ^= 0xff;
                s.asked(&t);
            }
            let mut answer = q.clone();
            answer[2] = 0x84;
            assert!(s.asked(&answer).is_none());
        }
        assert!(read(&[0xc0, 0], 0).is_none(), "a name that never ends");
    }

    #[test]
    fn answers_on_this_computer() {
        // Without the group: nothing here goes to the network.
        let socket = UdpSocket::bind("127.0.0.1:0").unwrap();
        let at = socket.local_addr().unwrap();
        let running = run(socket, service(), false, None).unwrap();
        let me = UdpSocket::bind("127.0.0.1:0").unwrap();
        me.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
        me.send_to(&question(service().kind(), PTR), at).unwrap();
        let mut b = [0; 2000];
        let n = me.recv(&mut b).unwrap();
        assert_eq!(b[..2], [0x12, 0x34], "the number of the question");
        let r = records(&b[..n]);
        assert_eq!(r.iter().map(|r| r.0).collect::<Vec<_>>(), [PTR, SRV, TXT, A]);
        assert_eq!(read(&r[0].2, 0).unwrap().0, service().instance());
        assert_eq!((&r[1].2[4..6], read(&r[1].2, 6).unwrap().0), (&21601u16.to_be_bytes()[..], service().host()));
        assert_eq!(r[3].2, [127, 0, 0, 1]);
        drop(running);
        assert_eq!(records(&service().packet(Ipv4Addr::LOCALHOST, 0, None))[1].1, 0, "the last word: forget it");
    }
}
