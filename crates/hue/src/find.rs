//! Looks for bridges in the local network (mDNS). Asks once and reads the
//! answers that come back to us alone.

use std::{
    collections::{BTreeMap, BTreeSet},
    net::{Ipv4Addr, UdpSocket},
    time::{Duration, Instant},
};

const SERVICE: &str = "_hue._tcp.local";

/// Their addresses.
pub fn find(time: Duration) -> std::io::Result<Vec<Ipv4Addr>> {
    let s = UdpSocket::bind("0.0.0.0:0")?;
    s.set_multicast_ttl_v4(1)?;
    s.set_read_timeout(Some(Duration::from_millis(100)))?;
    let mut found = BTreeSet::new();
    let (start, mut b) = (Instant::now(), [0; 9000]);
    let mut asked = 0;
    while start.elapsed() < time {
        // Twice, since such questions can get lost.
        if start.elapsed() >= Duration::from_millis(900) * asked {
            s.send_to(&question(), ("224.0.0.251", 5353))?;
            asked += 1;
        }
        if let Ok((n, from)) = s.recv_from(&mut b) {
            let own = match from.ip() {
                std::net::IpAddr::V4(a) => a,
                _ => continue,
            };
            found.extend(answers(&b[..n], own));
        }
    }
    Ok(found.into_iter().collect())
}

fn question() -> Vec<u8> {
    // One question, for names of the service.
    let mut q = vec![0, 0, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0];
    for part in SERVICE.split('.') {
        q.push(part.len() as u8);
        q.extend(part.as_bytes());
    }
    q.extend([0, 0, 12, 0, 1]);
    q
}

/// The name at a place, and where it ends.
fn name(p: &[u8], mut at: usize) -> Option<(String, usize)> {
    let (mut out, mut end, mut jumps) = (String::new(), None, 0);
    loop {
        let n = *p.get(at)? as usize;
        match n {
            0 => return Some((out, end.unwrap_or(at + 1))),
            // The rest is somewhere else.
            0xc0.. => {
                end.get_or_insert(at + 2);
                at = (n & 0x3f) << 8 | *p.get(at + 1)? as usize;
                jumps += 1;
                if jumps > 20 {
                    return None;
                }
            }
            _ => {
                if !out.is_empty() {
                    out.push('.');
                }
                out.push_str(&String::from_utf8_lossy(p.get(at + 1..at + 1 + n)?).to_lowercase());
                at += n + 1;
            }
        }
    }
}

/// Addresses of bridges in an answer that came from `from`.
fn answers(p: &[u8], from: Ipv4Addr) -> Vec<Ipv4Addr> {
    let read = || -> Option<Vec<Ipv4Addr>> {
        let two = |at: usize| Some(u16::from_be_bytes([*p.get(at)?, *p.get(at + 1)?]) as usize);
        // Only answers.
        if p.get(2)? & 0x80 == 0 {
            return None;
        }
        let mut at = 12;
        for _ in 0..two(4)? {
            at = name(p, at)?.1 + 4;
        }
        let (mut ours, mut hosts, mut all) = (false, BTreeSet::new(), BTreeMap::new());
        for _ in 0..two(6)? + two(8)? + two(10)? {
            let (n, next) = name(p, at)?;
            let (kind, len, data) = (two(next)?, two(next + 8)?, next + 10);
            let of_service = n == SERVICE || n.ends_with(&format!(".{SERVICE}"));
            ours |= of_service;
            match kind {
                1 if len == 4 => drop(all.insert(n, <[u8; 4]>::try_from(p.get(data..data + 4)?).ok()?.into())),
                33 if of_service => drop(hosts.insert(name(p, data + 6)?.0)),
                _ => {}
            }
            at = data + len;
        }
        let named: Vec<Ipv4Addr> = hosts.iter().filter_map(|h| all.get(h)).copied().collect();
        // Without an address the sender must be it.
        Some(if !ours { vec![] } else if named.is_empty() { vec![from] } else { named })
    };
    read().unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_answers() {
        let mut p = question();
        (p[2], p[7], p[11]) = (0x84, 1, 2);
        let record = |p: &mut Vec<u8>, name: &[u8], kind: u8, data: &[u8]| {
            p.extend(name);
            p.extend([0, kind, 0, 1, 0, 0, 0, 120, 0, data.len() as u8]);
            p.extend(data);
        };
        // "Hue - 1" of the service named in the question, at byte 12.
        record(&mut p, &[0xc0, 12], 12, b"\x07Hue - 1\xc0\x0c");
        let instance = p.len() as u8 - 10;
        let host = b"\x05aabbc\x05local\0";
        record(&mut p, &[0xc0, instance], 33, &[&[0, 0, 0, 0, 1, 187][..], host].concat());
        record(&mut p, host, 1, &[10, 0, 0, 7]);
        let from = Ipv4Addr::new(10, 0, 0, 9);
        assert_eq!(answers(&p, from), [Ipv4Addr::new(10, 0, 0, 7)]);
        // Cut off or twisted answers do no harm.
        for n in 0..p.len() {
            answers(&p[..n], from);
            let mut q = p.clone();
            q[n] ^= 0xff;
            answers(&q, from);
        }
        assert!(answers(&question(), from).is_empty(), "a question is no answer");
        assert_eq!(name(&[0xc0, 0], 0), None, "a name that never ends");
    }
}
