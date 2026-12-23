//! The encrypted line of the fast stream: DTLS 1.2 (RFC 6347) with a shared key
//! and the one cipher a Hue Bridge takes, TLS_PSK_WITH_AES_128_GCM_SHA256
//! (RFC 5487). Only the client's side, and only what this needs. The ciphers
//! themselves are those of `ring`.

use ring::{
    aead::{Aad, LessSafeKey, Nonce, UnboundKey, AES_128_GCM},
    digest, hmac,
    rand::{SecureRandom, SystemRandom},
};
use std::{
    collections::BTreeMap,
    io,
    net::{SocketAddr, UdpSocket},
    time::{Duration, Instant},
};

const VERSION: [u8; 2] = [0xfe, 0xfd];
const CIPHER: [u8; 2] = [0x00, 0xa8];
const CHANGE: u8 = 20;
const ALERT: u8 = 21;
const HANDSHAKE: u8 = 22;
const DATA: u8 = 23;

fn bad(what: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, what)
}

/// The function that makes keys out of secrets (RFC 5246, 5).
fn prf(secret: &[u8], label: &[u8], seed: &[u8], len: usize) -> Vec<u8> {
    let key = hmac::Key::new(hmac::HMAC_SHA256, secret);
    let seed = [label, seed].concat();
    let mut a = hmac::sign(&key, &seed);
    let mut out = vec![];
    while out.len() < len {
        out.extend(hmac::sign(&key, &[a.as_ref(), &seed].concat()).as_ref());
        a = hmac::sign(&key, a.as_ref());
    }
    out.truncate(len);
    out
}

/// One direction of the line.
struct Side {
    key: LessSafeKey,
    salt: [u8; 4],
}

impl Side {
    fn new(key: &[u8], salt: &[u8]) -> io::Result<Side> {
        let key = LessSafeKey::new(UnboundKey::new(&AES_128_GCM, key).map_err(|_| bad("odd key"))?);
        Ok(Side { key, salt: salt.try_into().map_err(|_| bad("odd key"))? })
    }

    fn nonce(&self, explicit: &[u8; 8]) -> Nonce {
        let mut n = [0; 12];
        n[..4].copy_from_slice(&self.salt);
        n[4..].copy_from_slice(explicit);
        Nonce::assume_unique_for_key(n)
    }

    /// What is signed but not hidden.
    fn head(at: &[u8; 8], kind: u8, len: usize) -> Vec<u8> {
        [&at[..], &[kind], &VERSION, &(len as u16).to_be_bytes()].concat()
    }

    fn seal(&self, at: [u8; 8], kind: u8, data: &[u8]) -> io::Result<Vec<u8>> {
        let mut d = data.to_vec();
        // The number of the message never comes twice, and so serves here too.
        self.key.seal_in_place_append_tag(self.nonce(&at), Aad::from(Side::head(&at, kind, data.len())), &mut d).map_err(|_| bad("cannot encrypt"))?;
        Ok([&at[..], &d].concat())
    }

    fn open(&self, at: [u8; 8], kind: u8, data: &[u8]) -> Option<Vec<u8>> {
        let explicit: [u8; 8] = data.get(..8)?.try_into().ok()?;
        let mut d = data[8..].to_vec();
        let len = d.len().checked_sub(16)?;
        let n = self.key.open_in_place(self.nonce(&explicit), Aad::from(Side::head(&at, kind, len)), &mut d).ok()?.len();
        d.truncate(n);
        Some(d)
    }
}

struct Record<'a> {
    kind: u8,
    /// Epoch and number.
    at: [u8; 8],
    data: &'a [u8],
}

fn records(mut p: &[u8]) -> Vec<Record<'_>> {
    let mut out = vec![];
    while p.len() >= 13 {
        let len = u16::from_be_bytes([p[11], p[12]]) as usize;
        let Some(data) = p.get(13..13 + len) else { break };
        let mut at = [0; 8];
        at.copy_from_slice(&p[3..11]);
        out.push(Record { kind: p[0], at, data });
        p = &p[13 + len..];
    }
    out
}

fn message(kind: u8, seq: u16, body: &[u8]) -> Vec<u8> {
    let len = &(body.len() as u32).to_be_bytes()[1..];
    [&[kind], len, &seq.to_be_bytes(), &[0; 3], len, body].concat()
}

/// Puts messages together that come in pieces, twice, or in the wrong order.
#[derive(Default)]
struct Inbox {
    /// Kind, the message, and which bytes of it are there.
    parts: BTreeMap<u16, (u8, Vec<u8>, Vec<bool>)>,
}

impl Inbox {
    fn put(&mut self, mut p: &[u8]) {
        while p.len() >= 12 {
            let three = |i: usize| u32::from_be_bytes([0, p[i], p[i + 1], p[i + 2]]) as usize;
            let (kind, len, seq, from, n) = (p[0], three(1), u16::from_be_bytes([p[4], p[5]]), three(6), three(9));
            let Some(data) = p.get(12..12 + n) else { return };
            if len > 1 << 14 || from + n > len || seq > 20 {
                return;
            }
            let e = self.parts.entry(seq).or_insert_with(|| (kind, vec![0; len], vec![false; len]));
            if e.0 == kind && e.1.len() == len {
                e.1[from..from + n].copy_from_slice(data);
                e.2[from..from + n].fill(true);
            }
            p = &p[12 + n..];
        }
    }

    /// A whole message of this kind and its number.
    fn get(&self, kind: u8) -> Option<(u16, &[u8])> {
        self.parts.iter().find(|(_, p)| p.0 == kind && p.2.iter().all(|b| *b)).map(|(s, p)| (*s, &p.1[..]))
    }
}

pub struct Stream {
    socket: UdpSocket,
    out: Side,
    number: u64,
    closed: bool,
}

struct Hands<'a> {
    socket: &'a UdpSocket,
    number: u64,
    until: Instant,
    inbox: Inbox,
    /// What came encrypted before we could read it, or since.
    sealed: Vec<([u8; 8], Vec<u8>)>,
}

/// Nobody listens at that port. Windows has another word for it.
fn nobody_there(e: &io::Error) -> bool {
    matches!(e.kind(), io::ErrorKind::ConnectionRefused | io::ErrorKind::ConnectionReset)
}

impl Hands<'_> {
    fn plain(&mut self, kind: u8, data: &[u8]) -> Vec<u8> {
        self.number += 1;
        [&[kind], &VERSION[..], &(self.number - 1).to_be_bytes(), &(data.len() as u16).to_be_bytes(), data].concat()
    }

    /// Sends until what is expected has come.
    fn exchange<T>(&mut self, mut packet: impl FnMut(&mut Self) -> io::Result<Vec<u8>>, mut done: impl FnMut(&mut Self) -> io::Result<Option<T>>) -> io::Result<T> {
        let mut wait = Duration::from_millis(400);
        let mut b = vec![0; 1 << 14];
        while Instant::now() < self.until {
            let p = packet(self)?;
            // The answer to the last one can come up here, and this one stays behind.
            self.socket.send(&p).or_else(|e| if nobody_there(&e) { self.socket.send(&p) } else { Err(e) }).or_else(|e| if nobody_there(&e) { Ok(0) } else { Err(e) })?;
            let again = Instant::now() + wait;
            wait *= 2;
            while Instant::now() < again.min(self.until) {
                let left = again.min(self.until).saturating_duration_since(Instant::now()).max(Duration::from_millis(1));
                self.socket.set_read_timeout(Some(left))?;
                let n = match self.socket.recv(&mut b) {
                    Ok(n) => n,
                    Err(e) if matches!(e.kind(), io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut | io::ErrorKind::Interrupted) => continue,
                    // The other side is not ready yet. We ask again.
                    Err(e) if nobody_there(&e) => continue,
                    Err(e) => return Err(e),
                };
                for r in records(&b[..n]) {
                    match (r.kind, r.at[..2] == [0, 0]) {
                        (HANDSHAKE, true) => self.inbox.put(r.data),
                        (HANDSHAKE, false) if self.sealed.len() < 20 => self.sealed.push((r.at, r.data.to_vec())),
                        // A warning is none of our business, the rest is the end.
                        (ALERT, true) if r.data.first() == Some(&2) => {
                            return Err(io::Error::new(io::ErrorKind::ConnectionRefused, format!("refused ({})", r.data.get(1).copied().unwrap_or(0))));
                        }
                        (ALERT, false) => return Err(io::ErrorKind::ConnectionRefused.into()),
                        _ => {}
                    }
                }
                if let Some(t) = done(self)? {
                    return Ok(t);
                }
            }
        }
        Err(io::ErrorKind::TimedOut.into())
    }
}

fn hello(random: &[u8; 32], cookie: &[u8]) -> Vec<u8> {
    // No session, the cipher (and that we do not renegotiate), no compression.
    [&VERSION[..], random, &[0, cookie.len() as u8], cookie, &[0, 4], &CIPHER, &[0x00, 0xff], &[1, 0]].concat()
}

impl Stream {
    pub fn connect(to: SocketAddr, identity: &[u8], psk: &[u8]) -> io::Result<Stream> {
        let socket = UdpSocket::bind("0.0.0.0:0")?;
        socket.connect(to)?;
        let mut random = [0; 32];
        SystemRandom::new().fill(&mut random).map_err(|_| bad("no random numbers"))?;
        let mut h = Hands { socket: &socket, number: 0, until: Instant::now() + Duration::from_secs(5), inbox: Inbox::default(), sealed: vec![] };

        // The first hello only gets a cookie, which proves our address.
        let first = message(1, 0, &hello(&random, &[]));
        let cookie = h.exchange(|h| Ok(h.plain(HANDSHAKE, &first)), |h| {
            if h.inbox.get(2).is_some() {
                return Ok(Some(None));
            }
            let Some((_, m)) = h.inbox.get(3) else { return Ok(None) };
            let len = *m.get(2).ok_or(bad("odd cookie"))? as usize;
            Ok(Some(Some(m.get(3..3 + len).ok_or(bad("odd cookie"))?.to_vec())))
        })?;
        let (ours, seq) = match &cookie {
            Some(c) => {
                h.inbox = Inbox::default();
                (message(1, 1, &hello(&random, c)), 2)
            }
            None => (first, 1),
        };
        // The server's hello, perhaps a hint which key to take, and its end.
        let whole = |h: &mut Hands| -> io::Result<Option<(Vec<u8>, [u8; 32])>> {
            let (Some((a, server)), Some((z, _))) = (h.inbox.get(2), h.inbox.get(14)) else { return Ok(None) };
            let id = *server.get(34).ok_or(bad("odd hello"))? as usize;
            if server.get(35 + id..37 + id) != Some(&CIPHER[..]) {
                return Err(bad("it wants another cipher"));
            }
            let theirs = server[2..34].try_into().map_err(|_| bad("odd hello"))?;
            let mut said = vec![];
            for s in a..=z {
                match h.inbox.parts.get(&s) {
                    Some((k, m, there)) if there.iter().all(|t| *t) => said.extend(message(*k, s, m)),
                    _ => return Ok(None),
                }
            }
            Ok(Some((said, theirs)))
        };
        let (said, theirs) = match whole(&mut h)? {
            Some(w) => w,
            None => h.exchange(|h| Ok(h.plain(HANDSHAKE, &ours)), whole)?,
        };

        // Both sides now make the same keys.
        let len = (psk.len() as u16).to_be_bytes();
        let secret = [&len[..], &vec![0; psk.len()], &len, psk].concat();
        let master = prf(&secret, b"master secret", &[random, theirs].concat(), 48);
        let keys = prf(&master, b"key expansion", &[theirs, random].concat(), 40);
        let (out, back) = (Side::new(&keys[..16], &keys[32..36])?, Side::new(&keys[16..32], &keys[36..40])?);
        let who = message(16, seq, &[&(identity.len() as u16).to_be_bytes()[..], identity].concat());
        let mut all = [ours, said, who.clone()].concat();
        let hash = |m: &[u8]| digest::digest(&digest::SHA256, m);
        let finished = message(20, seq + 1, &prf(&master, b"client finished", hash(&all).as_ref(), 12));
        all.extend(&finished);
        let answer = prf(&master, b"server finished", hash(&all).as_ref(), 12);
        let mut number = 0;
        h.sealed.clear();
        h.exchange(|h| {
            let mut p = h.plain(HANDSHAKE, &who);
            p.extend(h.plain(CHANGE, &[1]));
            p.extend(sealed(&out, &mut number, HANDSHAKE, &finished)?);
            Ok(p)
        }, |h| {
            for (at, data) in h.sealed.drain(..) {
                // Only someone with the same key can say this.
                if let Some(m) = back.open(at, HANDSHAKE, &data) {
                    if m.first() == Some(&20) {
                        return if m.get(12..) == Some(&answer[..]) { Ok(Some(())) } else { Err(bad("the keys do not match")) };
                    }
                }
            }
            Ok(None)
        })?;
        socket.set_nonblocking(true)?;
        Ok(Stream { socket, out, number, closed: false })
    }

    pub fn send(&mut self, data: &[u8]) -> io::Result<()> {
        // The only thing it ever says is that it is over.
        let mut b = [0; 2000];
        while let Ok(n) = self.socket.recv(&mut b) {
            if records(&b[..n]).iter().any(|r| r.kind == ALERT) {
                self.closed = true;
                return Err(io::ErrorKind::ConnectionAborted.into());
            }
        }
        let p = sealed(&self.out, &mut self.number, DATA, data)?;
        match self.socket.send(&p) {
            // The next one comes soon.
            Err(e) if e.kind() == io::ErrorKind::WouldBlock => Ok(()),
            r => r.map(drop),
        }
    }
}

/// A record of the time after the keys are made.
fn sealed(out: &Side, number: &mut u64, kind: u8, data: &[u8]) -> io::Result<Vec<u8>> {
    let mut at = number.to_be_bytes();
    at[..2].copy_from_slice(&[0, 1]);
    *number += 1;
    let d = out.seal(at, kind, data)?;
    Ok([&[kind], &VERSION[..], &at, &(d.len() as u16).to_be_bytes(), &d].concat())
}

impl Drop for Stream {
    fn drop(&mut self) {
        if !self.closed {
            if let Ok(p) = sealed(&self.out, &mut self.number, ALERT, &[1, 0]) {
                let _ = self.socket.send(&p);
            }
        }
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::{io::Read, process::{Child, Command, Stdio}};

    #[test]
    fn makes_the_known_keys() {
        // A published example for the PRF with SHA-256.
        let hex = |s: &str| (0..s.len() / 2).map(|i| u8::from_str_radix(&s[2 * i..2 * i + 2], 16).unwrap()).collect::<Vec<_>>();
        let out = prf(&hex("9bbe436ba940f017b17652849a71db35"), b"test label", &hex("a0ba9f936cda311827a6f796ffd5198c"), 100);
        assert_eq!(out[..16], hex("e3f229ba727be17b8d122620557cd453"));
    }

    #[test]
    fn pieces_in_any_order() {
        let mut i = Inbox::default();
        let m = message(2, 3, &[1, 2, 3, 4]);
        let piece = |from: usize, n: usize| {
            let mut p = m[..12].to_vec();
            (p[8], p[11]) = (from as u8, n as u8);
            p.extend(&m[12 + from..12 + from + n]);
            p
        };
        i.put(&piece(2, 2));
        assert_eq!(i.get(2), None);
        i.put(&[piece(2, 2), piece(0, 2)].concat());
        assert_eq!(i.get(2), Some((3, &[1, 2, 3, 4][..])));
        i.put(&[2, 0, 0, 1, 0, 0, 0, 0, 9, 0, 0, 1, 7]);
        i.put(&[255; 30]);
    }

    /// OpenSSL as the other side, on this computer. None if it is not there.
    pub fn openssl(port: u16, psk: &str) -> Option<Child> {
        let program = ["/opt/homebrew/bin/openssl", "/usr/local/bin/openssl", "openssl"].into_iter().find(|p| {
            // The one that comes with macOS knows no DTLS with a shared key.
            Command::new(p).arg("version").output().is_ok_and(|o| o.stdout.starts_with(b"OpenSSL"))
        })?;
        let mut child = Command::new(program)
            .args(["s_server", "-dtls1_2", "-listen", "-accept", &format!("127.0.0.1:{port}"), "-nocert", "-psk", psk, "-psk_identity", "me", "-cipher", "PSK-AES128-GCM-SHA256", "-quiet"])
            .stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().ok()?;
        // On Windows it waits for its input before it looks at the network, so it gets some.
        #[cfg(windows)]
        if let Some(mut input) = child.stdin.take() {
            std::thread::spawn(move || while std::io::Write::write_all(&mut input, b"\n").is_ok() {
                std::thread::sleep(Duration::from_millis(20));
            });
        }
        #[cfg(not(windows))]
        let _ = &mut child;
        std::thread::sleep(Duration::from_millis(500));
        Some(child)
    }

    #[test]
    fn openssl_understands() {
        let port = UdpSocket::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
        let to = SocketAddr::from(([127, 0, 0, 1], port));
        let Some(mut server) = openssl(port, "000102030405060708090a0b0c0d0e0f") else {
            eprintln!("not tested: OpenSSL is not installed");
            return;
        };
        let key: Vec<u8> = (0..16).collect();
        let r = Stream::connect(to, b"me", &key).and_then(|mut s| (0..3).try_for_each(|i| s.send(format!("message {i}\n").as_bytes())));
        std::thread::sleep(Duration::from_millis(300));
        let _ = server.kill();
        let mut got = String::new();
        server.stdout.take().unwrap().read_to_string(&mut got).unwrap();
        let _ = server.wait();
        r.unwrap();
        assert!(got.contains("message 0\nmessage 1\nmessage 2\n"), "{got:?}");
    }

    #[test]
    fn waits_for_one_that_is_late() {
        let port = UdpSocket::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
        let key: Vec<u8> = (0..16).collect();
        let early = std::thread::spawn(move || Stream::connect(SocketAddr::from(([127, 0, 0, 1], port)), b"me", &key).map(drop));
        std::thread::sleep(Duration::from_millis(500));
        assert!(!early.is_finished(), "gave up although there is time");
        let Some(mut server) = openssl(port, "000102030405060708090a0b0c0d0e0f") else { return };
        let r = early.join().unwrap();
        let _ = server.kill();
        let _ = server.wait();
        r.unwrap();
    }

    #[test]
    fn a_wrong_key_is_noticed() {
        let port = UdpSocket::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
        let Some(mut server) = openssl(port, "000102030405060708090a0b0c0d0e0f") else { return };
        let r = Stream::connect(SocketAddr::from(([127, 0, 0, 1], port)), b"me", &[9; 16]);
        let _ = server.kill();
        let _ = server.wait();
        assert!(r.is_err());
    }
}
