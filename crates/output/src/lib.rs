//! DMX outputs. Each sends one 512-channel universe at a time.

mod connection;
mod input;

pub use connection::{Connection, Device, Opened, Wire};
pub use input::{Heard, Inputs, Sink, Source};

use std::{
    collections::HashMap,
    io::{self, Read, Write},
    net::{Ipv4Addr, SocketAddr, TcpStream, UdpSocket},
    time::{Duration, Instant},
};
use uuid::Uuid;

pub trait Output {
    fn send(&mut self, universe: u16, dmx: &[u8; 512]) -> io::Result<()>;

    /// Do lights lose their values if this is not sent all the time?
    fn fades(&self) -> bool {
        false
    }
}

/// One that our own inputs do not listen to.
struct OwnSocket(UdpSocket);

impl OwnSocket {
    fn new() -> io::Result<OwnSocket> {
        let s = UdpSocket::bind("0.0.0.0:0")?;
        input::remember_own(&s);
        Ok(OwnSocket(s))
    }
}

impl std::ops::Deref for OwnSocket {
    type Target = UdpSocket;

    fn deref(&self) -> &UdpSocket {
        &self.0
    }
}

impl Drop for OwnSocket {
    fn drop(&mut self) {
        input::forget_own(&self.0);
    }
}

/// Art-Net 4 ArtDmx over UDP.
pub struct ArtNet {
    socket: OwnSocket,
    target: SocketAddr,
    seq: u8,
}

impl ArtNet {
    pub const PORT: u16 = 6454;

    pub fn new(target: Ipv4Addr) -> io::Result<Self> {
        let socket = OwnSocket::new()?;
        socket.set_broadcast(true)?;
        Ok(ArtNet { socket, target: (target, Self::PORT).into(), seq: 0 })
    }
}

/// Universe numbers are sent as they are, like Lightkey does. Nodes that count
/// from 1 show Lichtpult universe 1 as 2.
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
    socket: OwnSocket,
    target: Option<Ipv4Addr>,
    source: String,
    cid: Uuid,
    priority: u8,
    seq: HashMap<u16, u8>,
}

impl Sacn {
    pub const PORT: u16 = 5568;

    pub fn new(target: Option<Ipv4Addr>, source: &str, priority: u8) -> io::Result<Self> {
        let socket = OwnSocket::new()?;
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

/// ESP Net, for nodes from Enttec and Zero 88. Universe numbers go out as they
/// are, as with Art-Net.
pub struct EspNet {
    socket: OwnSocket,
    target: SocketAddr,
}

impl EspNet {
    pub const PORT: u16 = 3333;

    pub fn new(target: Ipv4Addr) -> io::Result<Self> {
        let socket = OwnSocket::new()?;
        socket.set_broadcast(true)?;
        Ok(EspNet { socket, target: (target, Self::PORT).into() })
    }
}

/// None if ESP Net has no such universe.
pub fn espnet_packet(universe: u16, dmx: &[u8; 512]) -> Option<Vec<u8>> {
    let mut p = b"ESDD".to_vec();
    p.push(u8::try_from(universe).ok()?);
    p.extend([0, 1]); // start code, plain values
    p.extend(512u16.to_be_bytes());
    p.extend(dmx);
    Some(p)
}

impl Output for EspNet {
    fn send(&mut self, universe: u16, dmx: &[u8; 512]) -> io::Result<()> {
        // Universes beyond the last are for other outputs.
        if let Some(p) = espnet_packet(universe, dmx) {
            self.socket.send_to(&p, self.target)?;
        }
        Ok(())
    }
}

/// The Open Lighting Architecture, which knows many more interfaces. Its
/// universes must be set up there.
pub struct Ola {
    stream: TcpStream,
    id: u32,
}

impl Ola {
    pub const PORT: u16 = 9010;

    pub fn new(target: SocketAddr) -> io::Result<Self> {
        let stream = TcpStream::connect_timeout(&target, Duration::from_secs(1))?;
        stream.set_nodelay(true)?;
        stream.set_write_timeout(Some(Duration::from_millis(500)))?;
        stream.set_nonblocking(false)?;
        Ok(Ola { stream, id: 0 })
    }
}

/// A message without an answer, as protocol buffers: kind, number, name and
/// what goes with it.
pub fn ola_packet(universe: u16, id: u32, dmx: &[u8; 512]) -> Vec<u8> {
    fn number(mut v: u32, out: &mut Vec<u8>) {
        while v > 127 {
            out.push(v as u8 | 128);
            v >>= 7;
        }
        out.push(v as u8);
    }
    let bytes = |tag: u8, data: &[u8], out: &mut Vec<u8>| {
        out.push(tag);
        number(data.len() as u32, out);
        out.extend(data);
    };
    let mut data = vec![0x08];
    number(universe.into(), &mut data);
    bytes(0x12, dmx, &mut data);
    let mut message = vec![0x08, 10, 0x10];
    number(id, &mut message);
    bytes(0x1a, b"StreamDmxData", &mut message);
    bytes(0x22, &data, &mut message);
    // Version 1 and the length, in the order of the computer.
    let mut p = (1 << 28 | message.len() as u32).to_ne_bytes().to_vec();
    p.extend(message);
    p
}

impl Output for Ola {
    fn send(&mut self, universe: u16, dmx: &[u8; 512]) -> io::Result<()> {
        self.id = self.id.wrapping_add(1);
        self.stream.write_all(&ola_packet(universe, self.id, dmx))
    }
}

type Port = Box<dyn serialport::SerialPort>;

fn serial(path: &str, baud: u32, stop: serialport::StopBits) -> io::Result<Port> {
    // Some systems have another word for a device that is gone.
    let gone = |e: serialport::Error| if e.kind() == serialport::ErrorKind::NoDevice { io::ErrorKind::NotFound.into() } else { io::Error::from(e) };
    serialport::new(path, baud).stop_bits(stop).timeout(Duration::from_millis(100)).open().map_err(gone)
}

/// Enttec DMX USB Pro and compatibles (DMXking ultraDMX and others).
pub struct EnttecPro {
    port: Port,
    universe: u16,
    /// Also the next universe, on a second output as DMXking has it.
    two: bool,
}

impl EnttecPro {
    pub fn open(path: &str, universe: u16) -> io::Result<Self> {
        // The device is a USB FIFO, so the baud rate does not matter.
        Ok(EnttecPro { port: serial(path, 57_600, serialport::StopBits::One)?, universe, two: false })
    }

    /// Eurolite's take the same messages, but over a real serial line in the
    /// MK2. A second stop bit is a short rest for those that need only one.
    pub fn eurolite(path: &str, universe: u16) -> io::Result<Self> {
        Ok(EnttecPro { port: serial(path, 250_000, serialport::StopBits::Two)?, universe, two: false })
    }

    /// Asks for its serial number, which simple cables do not know.
    fn answers(&mut self) -> bool {
        const ASK: [u8; 5] = [0x7e, 10, 0, 0, 0xe7];
        if self.port.write_all(&ASK).is_err() {
            return false;
        }
        let (start, mut heard) = (Instant::now(), Vec::<u8>::new());
        while start.elapsed() < Duration::from_millis(400) {
            let mut b = [0; 64];
            match self.port.read(&mut b) {
                Ok(n) => heard.extend(&b[..n]),
                Err(e) if matches!(e.kind(), io::ErrorKind::TimedOut | io::ErrorKind::Interrupted) => {}
                Err(_) => return false,
            }
            if heard.windows(2).any(|w| w == [0x7e, 10]) {
                return true;
            }
        }
        false
    }
}

/// Label 6 is the only output, 100 and 101 are the first and second of two.
pub fn enttec_packet(label: u8, dmx: &[u8; 512]) -> Vec<u8> {
    let mut p = vec![0x7e, label];
    p.extend(513u16.to_le_bytes());
    p.push(0); // start code
    p.extend(dmx);
    p.push(0xe7);
    p
}

impl Output for EnttecPro {
    fn send(&mut self, universe: u16, dmx: &[u8; 512]) -> io::Result<()> {
        let label = match universe.checked_sub(self.universe) {
            Some(0) if self.two => 100,
            Some(0) => 6,
            Some(1) if self.two => 101,
            _ => return Ok(()),
        };
        self.port.write_all(&enttec_packet(label, dmx))
    }
}

/// Enttec Open DMX USB and other cables without a processor. The computer
/// makes the DMX signal itself, all the time.
pub struct OpenDmx {
    port: Port,
    universe: u16,
    sent: Option<Instant>,
}

impl OpenDmx {
    pub fn open(path: &str, universe: u16) -> io::Result<Self> {
        let mut port = serial(path, 250_000, serialport::StopBits::Two)?;
        // Switches the cable to sending. Those without such a switch do not mind.
        let _ = port.write_request_to_send(false);
        Ok(OpenDmx { port, universe, sent: None })
    }
}

/// 513 values of 11 bits take 22.6 ms. The chip may still be busy with the
/// end when the computer thinks all is done, and a break then would cut it off.
const FRAME: Duration = Duration::from_millis(27);

impl Output for OpenDmx {
    fn send(&mut self, universe: u16, dmx: &[u8; 512]) -> io::Result<()> {
        if universe != self.universe {
            return Ok(());
        }
        if let Some(t) = self.sent {
            std::thread::sleep(FRAME.saturating_sub(t.elapsed()));
        }
        self.port.set_break()?;
        std::thread::sleep(Duration::from_micros(120));
        self.port.clear_break()?;
        std::thread::sleep(Duration::from_micros(20));
        let mut p = [0; 513];
        p[1..].copy_from_slice(dmx);
        self.sent = Some(Instant::now());
        self.port.write_all(&p)
    }

    fn fades(&self) -> bool {
        true
    }
}

/// The last values must be out before the cable is let go.
impl Drop for OpenDmx {
    fn drop(&mut self) {
        if let Some(t) = self.sent {
            std::thread::sleep(FRAME.saturating_sub(t.elapsed()));
        }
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
        // macOS lists each twice, and this one waits for a phone call.
        .filter(|p| !p.0.starts_with("/dev/tty."))
        .collect()
}

/// The likely kind of an interface, from what `serial_ports` says about it.
pub fn likely(about: &str) -> Device {
    let about = about.to_lowercase();
    let has = |w: &str| about.contains(w);
    if has("04d8:fa63") || has("eurolite") {
        Device::Eurolite
    } else if has("0403:") && !has("pro") && !has("ultradmx") && !has("dmxking") && !has("tri") {
        // The bare chip of simple cables. Eurolite's MK2 has the same without a
        // name of its own, so the window has a hint about it.
        Device::Open
    } else {
        Device::Pro
    }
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
        let p = sacn_packet(258, 3, 100, "Lichtpult", Uuid::nil(), &dmx);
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
        let p = enttec_packet(6, &[1; 512]);
        assert_eq!((p.len(), &p[..6]), (518, &[0x7e, 6, 1, 2, 0, 1][..]));
        assert_eq!(p[517], 0xe7);
    }

    #[test]
    fn espnet_layout() {
        let p = espnet_packet(3, &[7; 512]).unwrap();
        assert_eq!((p.len(), &p[..10]), (521, &b"ESDD\x03\x00\x01\x02\x00\x07"[..]));
        assert!(espnet_packet(256, &[0; 512]).is_none());
    }

    #[test]
    fn ola_gets_it() {
        let server = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let mut o = Ola::new(server.local_addr().unwrap()).unwrap();
        o.send(300, &[4; 512]).unwrap();
        let mut s = server.accept().unwrap().0;
        let mut head = [0; 4];
        s.read_exact(&mut head).unwrap();
        let head = u32::from_ne_bytes(head);
        assert_eq!(head >> 28, 1);
        let mut m = vec![0; (head & 0xfff_ffff) as usize];
        s.read_exact(&mut m).unwrap();
        // Stream request, number 1, its name, then 518 bytes: universe 300 and 512 values.
        assert_eq!(&m[..4], [0x08, 10, 0x10, 1]);
        assert_eq!(&m[4..19], b"\x1a\x0dStreamDmxData");
        assert_eq!(&m[19..28], [0x22, 0x86, 0x04, 0x08, 0xac, 0x02, 0x12, 0x80, 0x04]);
        assert_eq!((m.len(), m[28], m[539]), (540, 4, 4));
        assert!(Ola::new("127.0.0.1:1".parse().unwrap()).is_err());
    }

    /// Two ends of a line without any hardware.
    #[cfg(unix)]
    fn line() -> (Port, serialport::TTYPort) {
        let (mut far, near) = serialport::TTYPort::pair().unwrap();
        serialport::SerialPort::set_timeout(&mut far, Duration::from_secs(2)).unwrap();
        let mut near: Port = Box::new(near);
        near.set_timeout(Duration::from_millis(100)).unwrap();
        (near, far)
    }

    #[cfg(unix)]
    #[test]
    fn interfaces_on_a_line() {
        let (port, mut far) = line();
        let t = std::thread::spawn(move || {
            let mut ask = [0; 5];
            far.read_exact(&mut ask).unwrap();
            assert_eq!(ask, [0x7e, 10, 0, 0, 0xe7]);
            far.write_all(&[0x7e, 10, 4, 0, 1, 2, 3, 4, 0xe7]).unwrap();
            let mut got = vec![0; 2 * 518];
            far.read_exact(&mut got).unwrap();
            (got[1], got[5], got[518 + 1], got[518 + 5])
        });
        let mut o = EnttecPro { port, universe: 2, two: true };
        assert!(o.answers());
        for (u, v) in [(1, 9), (2, 5), (3, 6), (4, 9)] {
            o.send(u, &[v; 512]).unwrap();
        }
        assert_eq!(t.join().unwrap(), (100, 5, 101, 6));

        let (port, _far) = line();
        assert!(!EnttecPro { port, universe: 1, two: false }.answers(), "nobody there");
    }

    #[cfg(unix)]
    #[test]
    fn a_simple_cable() {
        let (port, mut far) = line();
        let t = std::thread::spawn(move || {
            let mut got = vec![0; 3 * 513];
            far.read_exact(&mut got).unwrap();
            got
        });
        let mut o = OpenDmx { port, universe: 1, sent: None };
        let start = Instant::now();
        for v in [1, 2, 3] {
            o.send(2, &[9; 512]).unwrap();
            o.send(1, &[v; 512]).unwrap();
        }
        assert!(start.elapsed() >= 2 * FRAME, "faster than the line");
        let got = t.join().unwrap();
        assert_eq!([0, 1, 513, 514, 1026, 1027].map(|i| got[i]), [0, 1, 0, 2, 0, 3]);
    }

    #[test]
    fn likely_kinds() {
        let of = |a: &str| likely(a);
        assert_eq!([of("DMX USB PRO (0403:6001)"), of("ultraDMX2 PRO (0403:6001)"), of("FT232R USB UART (0403:6001)"), of("Eurolite DMX512 Pro (04d8:fa63)"), of("unknown device (1234:5678)")],
            [Device::Pro, Device::Pro, Device::Open, Device::Eurolite, Device::Pro]);
    }

    #[test]
    fn a_missing_interface() {
        let e = Connection::start(&Wire::Usb { port: "/dev/no-such-interface".into(), device: Device::Open, universe: 1 }).ready().unwrap_err();
        assert!(e.starts_with("Not plugged in"), "{e}");
    }
}
