//! DMX outputs. Each sends one 512-channel universe at a time.

use std::{
    collections::HashMap,
    io::{self, Write},
    net::{Ipv4Addr, SocketAddr, UdpSocket},
    time::Duration,
};
use uuid::Uuid;

pub trait Output {
    fn send(&mut self, universe: u16, dmx: &[u8; 512]) -> io::Result<()>;
}

/// Art-Net 4 ArtDmx over UDP.
pub struct ArtNet {
    socket: UdpSocket,
    target: SocketAddr,
    seq: u8,
}

impl ArtNet {
    pub const PORT: u16 = 6454;

    pub fn new(target: Ipv4Addr) -> io::Result<Self> {
        let socket = UdpSocket::bind("0.0.0.0:0")?;
        socket.set_broadcast(true)?;
        Ok(ArtNet { socket, target: (target, Self::PORT).into(), seq: 0 })
    }
}

/// Universe numbers are sent as they are, like Lightkey does. Nodes that count
/// from 1 show Lichtwerk universe 1 as 2.
pub fn artnet_packet(universe: u16, seq: u8, dmx: &[u8; 512]) -> Vec<u8> {
    let port = universe & 0x7fff;
    let mut p = Vec::with_capacity(530);
    p.extend(b"Art-Net\0");
    p.extend([0x00, 0x50]); // OpDmx, little-endian
    p.extend([0, 14]); // protocol version
    p.extend([seq, 0]);
    p.extend(port.to_le_bytes());
    p.extend(512u16.to_be_bytes());
    p.extend(dmx);
    p
}

impl Output for ArtNet {
    fn send(&mut self, universe: u16, dmx: &[u8; 512]) -> io::Result<()> {
        // 0 would tell nodes to ignore the ordering.
        self.seq = if self.seq == 255 { 1 } else { self.seq + 1 };
        self.socket.send_to(&artnet_packet(universe, self.seq, dmx), self.target)?;
        Ok(())
    }
}

/// Streaming ACN (ANSI E1.31), multicast unless given a unicast target.
pub struct Sacn {
    socket: UdpSocket,
    target: Option<Ipv4Addr>,
    source: String,
    cid: Uuid,
    priority: u8,
    seq: HashMap<u16, u8>,
}

impl Sacn {
    pub const PORT: u16 = 5568;

    pub fn new(target: Option<Ipv4Addr>, source: &str, priority: u8) -> io::Result<Self> {
        let socket = UdpSocket::bind("0.0.0.0:0")?;
        socket.set_multicast_ttl_v4(8)?;
        Ok(Sacn {
            socket,
            target,
            source: source.into(),
            cid: Uuid::new_v4(),
            priority: priority.min(200),
            seq: HashMap::new(),
        })
    }
}

pub fn sacn_packet(universe: u16, seq: u8, priority: u8, source: &str, cid: Uuid, dmx: &[u8; 512]) -> Vec<u8> {
    const LEN: usize = 638;
    let flags = |from: usize| (0x7000u16 | (LEN - from) as u16).to_be_bytes();
    let mut p = Vec::with_capacity(LEN);
    // Root layer
    p.extend([0x00, 0x10, 0x00, 0x00]);
    p.extend(b"ASC-E1.17\0\0\0");
    p.extend(flags(16));
    p.extend(4u32.to_be_bytes());
    p.extend(cid.as_bytes());
    // Framing layer
    p.extend(flags(38));
    p.extend(2u32.to_be_bytes());
    let mut name = [0u8; 64];
    let mut n = source.len().min(63);
    while !source.is_char_boundary(n) {
        n -= 1;
    }
    name[..n].copy_from_slice(&source.as_bytes()[..n]);
    p.extend(name);
    p.push(priority);
    p.extend([0, 0]); // sync address
    p.push(seq);
    p.push(0); // options
    p.extend(universe.to_be_bytes());
    // DMP layer
    p.extend(flags(115));
    p.extend([0x02, 0xa1, 0x00, 0x00, 0x00, 0x01]);
    p.extend(513u16.to_be_bytes());
    p.push(0); // start code
    p.extend(dmx);
    p
}

impl Output for Sacn {
    fn send(&mut self, universe: u16, dmx: &[u8; 512]) -> io::Result<()> {
        let seq = self.seq.entry(universe).or_default();
        *seq = seq.wrapping_add(1);
        let [hi, lo] = universe.to_be_bytes();
        let ip = self.target.unwrap_or(Ipv4Addr::new(239, 255, hi, lo));
        let packet = sacn_packet(universe, *seq, self.priority, &self.source, self.cid, dmx);
        self.socket.send_to(&packet, (ip, Self::PORT))?;
        Ok(())
    }
}

/// Enttec DMX USB Pro and compatibles (DMXking ultraDMX and others).
/// One port, one universe.
pub struct EnttecPro {
    port: Box<dyn serialport::SerialPort>,
    universe: u16,
}

impl EnttecPro {
    pub fn open(path: &str, universe: u16) -> io::Result<Self> {
        // The device is a USB FIFO, so the baud rate does not matter.
        let port = serialport::new(path, 57_600).timeout(Duration::from_millis(100)).open()?;
        Ok(EnttecPro { port, universe })
    }
}

pub fn enttec_packet(dmx: &[u8; 512]) -> Vec<u8> {
    let mut p = vec![0x7e, 6];
    p.extend(513u16.to_le_bytes());
    p.push(0); // start code
    p.extend(dmx);
    p.push(0xe7);
    p
}

impl Output for EnttecPro {
    fn send(&mut self, universe: u16, dmx: &[u8; 512]) -> io::Result<()> {
        if universe != self.universe {
            return Ok(());
        }
        self.port.write_all(&enttec_packet(dmx))
    }
}

/// USB serial ports that could be a DMX interface.
pub fn serial_ports() -> Vec<(String, String)> {
    serialport::available_ports().unwrap_or_default().into_iter()
        .filter_map(|p| match p.port_type {
            serialport::SerialPortType::UsbPort(u) => {
                let name = u.product.unwrap_or_else(|| "unknown device".into());
                Some((p.port_name, format!("{name} ({:04x}:{:04x})", u.vid, u.pid)))
            }
            _ => None,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn artnet_layout() {
        let mut dmx = [0; 512];
        dmx[0] = 9;
        let p = artnet_packet(2, 7, &dmx);
        assert_eq!(p.len(), 530);
        assert_eq!(&p[..12], b"Art-Net\0\x00\x50\x00\x0e");
        assert_eq!(&p[12..19], &[7, 0, 2, 0, 2, 0, 9]);
    }

    #[test]
    fn sacn_layout() {
        let mut dmx = [0; 512];
        dmx[511] = 9;
        let p = sacn_packet(258, 3, 100, "Lichtwerk", Uuid::nil(), &dmx);
        assert_eq!(p.len(), 638);
        // Offsets from E1.31 table 4-1.
        assert_eq!(&p[16..18], &[0x72, 0x6e]);
        assert_eq!(&p[38..40], &[0x72, 0x58]);
        assert_eq!(&p[115..117], &[0x72, 0x0b]);
        assert_eq!((p[108], p[111]), (100, 3));
        assert_eq!(&p[113..115], &[1, 2]);
        assert_eq!((p[125], p[637]), (0, 9));
    }

    #[test]
    fn enttec_layout() {
        let p = enttec_packet(&[1; 512]);
        assert_eq!((p.len(), &p[..6]), (518, &[0x7e, 6, 1, 2, 0, 1][..]));
        assert_eq!(p[517], 0xe7);
    }
}
