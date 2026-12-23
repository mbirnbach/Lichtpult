//! Keeps the lights of one bridge as they should be, on a thread of its own.

use crate::{api::{Area, Bridge, Contents, Kind, Problem}, dtls::Stream, plan::{Order, Planner, Want, EACH}, Color, Link, Look};
use lichtwerk_core::{Channel, Function, Show};
use lichtwerk_output::Output;
use std::{
    collections::BTreeMap,
    io,
    net::ToSocketAddrs,
    sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError},
    thread::JoinHandle,
    time::{Duration, Instant},
};

/// Where a light finds its values in the DMX of a show. Channels count from 0.
#[derive(Clone, Debug, PartialEq)]
pub struct Spot {
    pub light: String,
    pub kind: Kind,
    pub universe: u16,
    /// Large and small steps.
    pub level: (usize, usize),
    /// Red, green and blue, or the one of the white.
    pub color: Vec<usize>,
}

impl Spot {
    fn look(&self, frames: &BTreeMap<u16, [u8; 512]>) -> Option<Look> {
        let f = frames.get(&self.universe)?;
        let at = |c: usize| f.get(c).copied().unwrap_or(0) as f64;
        let level = (at(self.level.0) * 256.0 + at(self.level.1)) / 65535.0;
        Some(match (self.kind, &self.color[..]) {
            (Kind::Color, [r, g, b]) => Look::rgb(level, [at(*r) / 255.0, at(*g) / 255.0, at(*b) / 255.0]),
            (Kind::White { low, high }, [c]) => Look { level, color: Color::Kelvin(low + (high - low) * at(*c) / 255.0) },
            _ => Look { level, color: Color::Any },
        })
    }
}

/// The lights of a show that this bridge has.
pub fn spots(show: &Show, bridge: &str) -> Vec<Spot> {
    show.fixtures.iter().filter(|f| !f.disabled).filter_map(|f| {
        let hue = f.hue.as_ref().filter(|h| h.bridge == bridge)?;
        let (profile, mode) = show.mode(f)?;
        let at = |c: &Channel| (f.address + c.offset) as usize;
        let find = |w: Function| mode.channels.iter().find(|c| c.function == w).map(at);
        Some(Spot {
            light: hue.light.clone(),
            kind: Kind::of(profile)?,
            universe: f.universe,
            level: (find(Function::Dimmer)?, find(Function::DimmerFine)?),
            color: mode.channels.iter().filter(|c| matches!(c.function, Function::Color(_) | Function::ColorTemperature)).map(at).collect(),
        })
    }).collect()
}

/// How it goes.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct State {
    pub problem: Option<String>,
    /// It took what was sent last.
    pub works: bool,
    /// The fast stream runs.
    pub fast: bool,
    pub contents: Contents,
}

#[derive(Default)]
struct Inner {
    frames: BTreeMap<u16, [u8; 512]>,
    state: State,
    stop: bool,
    /// Lights that should blink.
    blink: Vec<String>,
    /// Lights and the rooms they should go to.
    moves: Vec<(String, String)>,
    /// Ask again which lights there are.
    look: bool,
}

type Shared = Arc<(Mutex<Inner>, Condvar)>;

fn lock(s: &Shared) -> MutexGuard<'_, Inner> {
    s.0.lock().unwrap_or_else(PoisonError::into_inner)
}

/// How often a stream sends.
const FRAME: Duration = Duration::from_millis(20);
const AGAIN: Duration = Duration::from_secs(5);
/// Where a bridge takes streams.
const PORT: u16 = 2100;

/// Clones speak to the same bridge; it ends when `stop` is called.
#[derive(Clone)]
pub struct Sender {
    shared: Shared,
    thread: Arc<Mutex<Option<JoinHandle<()>>>>,
}

impl Sender {
    /// `spots` tells which lights the show has right now.
    pub fn start(link: Link, spots: impl Fn() -> Vec<Spot> + Send + 'static) -> Sender {
        Sender::with(link, PORT, spots)
    }

    fn with(link: Link, port: u16, spots: impl Fn() -> Vec<Spot> + Send + 'static) -> Sender {
        let shared = Shared::default();
        let s = shared.clone();
        let work = Work { shared: s, bridge: Bridge::new(&link.address, &link.key), link, port, planner: Planner::default(), stream: None, again: Instant::now() };
        let thread = std::thread::Builder::new().name("Hue".into()).spawn(move || work.run(spots)).ok();
        Sender { shared, thread: Arc::new(Mutex::new(thread)) }
    }

    pub fn state(&self) -> State {
        lock(&self.shared).state.clone()
    }

    pub fn blink(&self, light: &str) {
        lock(&self.shared).blink.push(light.into());
        self.shared.1.notify_all();
    }

    /// Puts a light into another room of the bridge.
    pub fn move_light(&self, light: &str, room: &str) {
        lock(&self.shared).moves.push((light.into(), room.into()));
        self.shared.1.notify_all();
    }

    /// Asks the bridge again which lights it has.
    pub fn look(&self) {
        lock(&self.shared).look = true;
    }

    /// Sends what is left, such as the dark at the end, and lets go.
    pub fn stop(&self) {
        lock(&self.shared).stop = true;
        self.shared.1.notify_all();
        let t = self.thread.lock().unwrap_or_else(PoisonError::into_inner).take();
        if let Some(t) = t {
            let _ = t.join();
        }
    }
}

impl Output for Sender {
    fn send(&mut self, universe: u16, dmx: &[u8; 512]) -> io::Result<()> {
        // The thread looks by itself at its own pace.
        lock(&self.shared).frames.insert(universe, *dmx);
        Ok(())
    }
}

struct Live {
    area: Area,
    stream: Stream,
    number: u8,
}

struct Work {
    shared: Shared,
    bridge: Bridge,
    link: Link,
    port: u16,
    planner: Planner,
    stream: Option<Live>,
    /// When to try the stream again.
    again: Instant,
}

impl Work {
    fn run(mut self, spots: impl Fn() -> Vec<Spot>) {
        let mut known = false;
        let mut turn = Instant::now();
        let mut ends: Option<Instant> = None;
        loop {
            let stop = {
                let pace = if self.stream.is_some() { FRAME } else { EACH };
                let s = lock(&self.shared);
                let left = pace.saturating_sub(turn.elapsed());
                let s = if ends.is_some() { drop(s); std::thread::sleep(left); lock(&self.shared) } else {
                    self.shared.1.wait_timeout_while(s, left, |s| !s.stop && s.blink.is_empty() && s.moves.is_empty()).unwrap_or_else(PoisonError::into_inner).0
                };
                s.stop
            };
            turn = Instant::now();
            // Without a bridge there is nothing to make dark.
            if stop && !known {
                break;
            }
            let ends = stop.then(|| *ends.get_or_insert(Instant::now() + Duration::from_secs(3)));
            if !known {
                match self.bridge.contents() {
                    Ok(c) => {
                        self.note(|s| (s.contents, s.problem) = (c, None));
                        known = true;
                        self.planner.forget();
                    }
                    Err(p) => {
                        self.wait(p);
                        continue;
                    }
                }
            }
            let moves = std::mem::take(&mut lock(&self.shared).moves);
            for (light, room) in &moves {
                if let Err(p) = self.bridge.move_light(light, room) {
                    self.note(|s| s.problem = Some(p.to_string()));
                }
            }
            if std::mem::take(&mut lock(&self.shared).look) || !moves.is_empty() {
                if let Ok(c) = self.bridge.contents() {
                    self.note(|s| s.contents = c);
                }
            }
            let blink = std::mem::take(&mut lock(&self.shared).blink);
            blink.iter().for_each(|l| drop(self.bridge.identify(l)));

            let mut want: Want = {
                let spots = spots();
                let s = lock(&self.shared);
                spots.iter().filter_map(|p| Some((p.light.clone(), (p.kind, p.look(&s.frames)?)))).collect()
            };
            if ends.is_none() {
                self.begin(&want);
            }
            if let Some(l) = &mut self.stream {
                l.number = l.number.wrapping_add(1);
                match l.stream.send(&packet(&l.area, l.number, &want)) {
                    Ok(()) => want.retain(|id, _| !l.area.channels.iter().any(|c| c.1 == *id)),
                    Err(_) => {
                        // Someone else took it over, or the bridge started anew.
                        self.end();
                        self.note(|s| s.problem = Some("The fast stream was cut off, perhaps by another program. Until it is back, changes are slower.".into()));
                        self.again = Instant::now() + AGAIN;
                    }
                }
            }
            // Single commands go their own pace beside a stream.
            let due = self.stream.is_none() || lock(&self.shared).state.contents.lights.is_empty() || self.slow_turn();
            let groups = lock(&self.shared).state.contents.groups.clone();
            let next = if due { self.planner.next(&want, &groups, Instant::now()) } else { None };
            let idle = next.is_none() && (due || want.is_empty());
            if let Some((order, kind, look, fade)) = next {
                let r = match &order {
                    Order::Light(id) => self.bridge.set_light(id, &look, kind, fade),
                    Order::Group(id) => self.bridge.set_group(id, &look, kind, fade),
                };
                match r {
                    Ok(()) => {
                        let fast = self.stream.is_some();
                        let wanted = self.link.area.is_some();
                        self.note(|s| {
                            s.works = true;
                            if !wanted || fast {
                                s.problem = None;
                            }
                        });
                    }
                    Err(Problem::Busy) => self.planner.failed(&order, &groups),
                    // One light that is gone must not stop the others.
                    Err(p @ Problem::Other(_)) => self.note(|s| s.problem = Some(p.to_string())),
                    Err(p) => {
                        self.planner.failed(&order, &groups);
                        self.wait(p);
                        known = false;
                        self.end();
                    }
                }
            }
            match ends {
                // A few frames more, since one can get lost.
                Some(t) if idle && self.stream.as_mut().is_none_or(|l| (0..3).all(|_| {
                    l.number = l.number.wrapping_add(1);
                    let _ = l.stream.send(&packet(&l.area, l.number, &all_dark(&l.area)));
                    std::thread::sleep(FRAME);
                    true
                })) || Instant::now() > t => break,
                _ => {}
            }
        }
        self.end();
    }

    /// Whether single commands have their turn, beside the stream.
    fn slow_turn(&self) -> bool {
        self.stream.as_ref().is_some_and(|l| l.number % (EACH.as_millis() / FRAME.as_millis()) as u8 == 0)
    }

    fn note(&self, change: impl FnOnce(&mut State)) {
        change(&mut lock(&self.shared).state);
    }

    fn wait(&self, p: Problem) {
        self.note(|s| (s.problem, s.works, s.fast) = (Some(p.to_string()), false, false));
        let s = lock(&self.shared);
        drop(self.shared.1.wait_timeout_while(s, AGAIN, |s| !s.stop));
    }

    /// Starts the stream if one is wanted and it is time.
    fn begin(&mut self, want: &Want) {
        let Some(id) = self.link.area.clone().filter(|_| self.stream.is_none() && Instant::now() >= self.again) else { return };
        let area = lock(&self.shared).state.contents.areas.iter().find(|a| a.id == id).cloned();
        // Without lights of the show there it would only take them from others.
        let Some(area) = area.filter(|a| a.channels.iter().any(|c| want.contains_key(&c.1))) else { return };
        match self.open(&area) {
            Ok(stream) => {
                self.stream = Some(Live { area, stream, number: 0 });
                self.note(|s| (s.fast, s.works, s.problem) = (true, true, None));
            }
            Err(e) => {
                let _ = self.bridge.stream(&id, false);
                self.again = Instant::now() + AGAIN * 2;
                self.note(|s| s.problem = Some(format!("The fast stream does not start, so changes are slower: {e}")));
            }
        }
    }

    fn open(&self, area: &Area) -> Result<Stream, String> {
        let psk: Option<Vec<u8>> = (0..self.link.client_key.len() / 2).map(|i| u8::from_str_radix(self.link.client_key.get(2 * i..2 * i + 2)?, 16).ok()).collect();
        let psk = psk.filter(|k| !k.is_empty()).ok_or("the bridge gave no key for it; link it again")?;
        let host = self.link.address.trim_start_matches("http://");
        let host = host.split(':').next().unwrap_or(host);
        let to = (host, self.port).to_socket_addrs().ok().and_then(|mut a| a.next()).ok_or("odd address")?;
        self.bridge.stream(&area.id, true).map_err(|p| p.to_string())?;
        Stream::connect(to, self.link.key.as_bytes(), &psk).map_err(|e| match e.kind() {
            io::ErrorKind::TimedOut => "no answer".to_string(),
            _ => e.to_string(),
        })
    }

    fn end(&mut self) {
        if let Some(l) = self.stream.take() {
            drop(l.stream);
            let _ = self.bridge.stream(&l.area.id, false);
            self.planner.forget();
            self.note(|s| s.fast = false);
        }
    }
}

fn all_dark(area: &Area) -> Want {
    area.channels.iter().map(|c| (c.1.clone(), (Kind::Color, Look::default()))).collect()
}

/// One picture for the lights of an area. Those the show does not have are left out.
fn packet(area: &Area, number: u8, want: &Want) -> Vec<u8> {
    // Version 2, colours as places in the colour space with a brightness.
    let mut p = [&b"HueStream\x02\x00"[..], &[number, 0, 0, 1, 0], area.id.as_bytes()].concat();
    for (channel, light) in area.channels.iter().take(20) {
        let Some((_, look)) = want.get(light) else { continue };
        let (x, y) = match look.color {
            Color::Xy(x, y) => (x, y),
            Color::Kelvin(k) => kelvin(k),
            Color::Any => (0.3227, 0.3290),
        };
        p.push(*channel);
        for v in [x, y, look.level] {
            p.extend(((v.clamp(0.0, 1.0) * 65535.0).round() as u16).to_be_bytes());
        }
    }
    p
}

/// Where a white of this warmth is (Kim's approximation of the Planckian locus).
fn kelvin(k: f64) -> (f64, f64) {
    let k = k.clamp(1667.0, 25000.0);
    let (a, b, c) = (1e9 / k.powi(3), 1e6 / k.powi(2), 1e3 / k);
    let x = if k <= 4000.0 { -0.2661239 * a - 0.2343589 * b + 0.8776956 * c + 0.179910 } else { -3.0258469 * a + 2.1070379 * b + 0.2226347 * c + 0.240390 };
    let y = if k <= 2222.0 {
        -1.1063814 * x.powi(3) - 1.34811020 * x.powi(2) + 2.18555832 * x - 0.20219683
    } else if k <= 4000.0 {
        -0.9549476 * x.powi(3) - 1.37418593 * x.powi(2) + 2.09137015 * x - 0.16748867
    } else {
        3.0817580 * x.powi(3) - 5.87338670 * x.powi(2) + 3.75112997 * x - 0.37001483
    };
    (x, y)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value as J;

    type Told = Arc<Mutex<Vec<(String, String, J)>>>;

    /// A bridge on this computer that writes down what it is told.
    fn bridge() -> (String, Told) {
        let s = tiny_http::Server::http("127.0.0.1:0").unwrap();
        let at = format!("http://{}", s.server_addr());
        let told = Told::default();
        let t = told.clone();
        std::thread::spawn(move || {
            let mut presses = 0;
            for mut r in s.incoming_requests() {
                let mut body = String::new();
                let _ = r.as_reader().read_to_string(&mut body);
                let (way, path) = (r.method().to_string(), r.url().to_string());
                let known = r.headers().iter().any(|h| h.field.equiv("hue-application-key") && h.value == "me");
                let answer = match path.as_str() {
                    "/api/0/config" => r#"{"name":"Home","bridgeid":"ECB5FAFFFE000001"}"#.to_string(),
                    "/api" => {
                        presses += 1;
                        if presses < 2 { r#"[{"error":{"type":101,"description":"link button not pressed"}}]"#.into() } else { r#"[{"success":{"username":"me","clientkey":"000102030405060708090a0b0c0d0e0f"}}]"#.into() }
                    }
                    _ if !known => "{}".into(),
                    "/clip/v2/resource" => crate::api::tests::home().to_string(),
                    _ => r#"{"data":[],"errors":[]}"#.into(),
                };
                if way == "PUT" {
                    t.lock().unwrap().push((way, path, serde_json::from_str(&body).unwrap_or_default()));
                }
                let code = if known || r.url().starts_with("/api") { 200 } else { 403 };
                let _ = r.respond(tiny_http::Response::from_string(answer).with_status_code(code));
            }
        });
        (at, told)
    }

    fn until(what: &str, mut ok: impl FnMut() -> bool) {
        let start = Instant::now();
        while !ok() {
            assert!(start.elapsed() < Duration::from_secs(8), "{what}");
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    fn link(address: &str, key: &str) -> Link {
        Link { id: "ecb5fafffe000001".into(), name: "Home".into(), address: address.into(), key: key.into(), client_key: "000102030405060708090a0b0c0d0e0f".into(), area: None }
    }

    fn spots() -> Vec<Spot> {
        vec![
            Spot { light: "l1".into(), kind: Kind::Color, universe: 9, level: (0, 1), color: vec![2, 3, 4] },
            Spot { light: "l2".into(), kind: Kind::White { low: 2000.0, high: 5000.0 }, universe: 9, level: (5, 6), color: vec![7] },
        ]
    }

    fn frame(level: u8) -> [u8; 512] {
        let mut f = [0; 512];
        f[..8].copy_from_slice(&[level, level, 255, 0, 0, level, level, 0]);
        f
    }

    #[test]
    fn links_with_the_button() {
        let (at, _) = bridge();
        assert_eq!(Bridge::about(&at).unwrap().id, "ecb5fafffe000001");
        assert_eq!(Bridge::link(&at), Ok(None));
        assert_eq!(Bridge::link(&at).unwrap().unwrap().key, "me");
        assert_eq!(Bridge::new(&at, "stranger").contents(), Err(Problem::Unlinked));
        assert_eq!(Bridge::about("http://127.0.0.1:1"), Err(Problem::Unreachable));
    }

    #[test]
    fn single_commands() {
        let (at, told) = bridge();
        let mut s = Sender::with(link(&at, "me"), 1, spots);
        s.send(9, &frame(255)).unwrap();
        until("both lights", || told.lock().unwrap().len() == 2);
        until("works", || s.state().works && s.state().problem.is_none());
        std::thread::sleep(Duration::from_millis(400));
        {
            let mut t = told.lock().unwrap();
            assert_eq!(t.len(), 2, "then it is quiet");
            t.sort_by(|a, b| a.1.cmp(&b.1));
            assert_eq!(t[0].1, "/clip/v2/resource/light/l1");
            assert!(t[0].2["color"]["xy"]["x"].as_f64().unwrap() > 0.69);
            assert_eq!(t[1].2["color_temperature"]["mirek"], 500);
            t.clear();
        }
        s.send(9, &frame(0)).unwrap();
        s.stop();
        let t = told.lock().unwrap();
        assert_eq!(t.len(), 2);
        assert!(t.iter().all(|o| o.2["on"]["on"] == false), "dark at the end");
    }

    #[test]
    fn a_bridge_that_forgot_us() {
        let (at, _) = bridge();
        let s = Sender::with(link(&at, "old"), 1, spots);
        until("the word", || s.state().problem.is_some_and(|p| p.contains("Link it again")));
        let start = Instant::now();
        s.stop();
        assert!(start.elapsed() < Duration::from_secs(2));
    }

    #[test]
    fn the_fast_stream() {
        let port = std::net::UdpSocket::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
        let Some(mut server) = crate::dtls::tests::openssl(port, "000102030405060708090a0b0c0d0e0f") else {
            eprintln!("not tested: OpenSSL is not installed");
            return;
        };
        let (at, told) = bridge();
        let mut l = link(&at, "me");
        l.area = Some("0a0b0c0d-0000-4000-8000-000000000001".into());
        let mut s = Sender::with(l, port, spots);
        s.send(9, &frame(255)).unwrap();
        until("the stream", || s.state().fast);
        // A busy computer sleeps longer than asked, so its own pace is what counts.
        let start = Instant::now();
        let mut pace = 0;
        while start.elapsed() < Duration::from_millis(600) {
            std::thread::sleep(FRAME);
            pace += 1;
        }
        s.send(9, &frame(0)).unwrap();
        s.stop();
        std::thread::sleep(Duration::from_millis(200));
        let _ = server.kill();
        let mut got = vec![];
        io::Read::read_to_end(&mut server.stdout.take().unwrap(), &mut got).unwrap();
        let _ = server.wait();
        // Each picture: 52 bytes of head and one light of 7.
        let all: Vec<&[u8]> = got.chunks(59).filter(|c| c.starts_with(b"HueStream")).collect();
        assert!((pace * 2 / 3..=45).contains(&all.len()), "{} pictures in 0.6 s, where {pace} are possible", all.len());
        assert_eq!((all[1][9], all[1][14], &all[1][16..52], all[1][52]), (2, 1, &b"0a0b0c0d-0000-4000-8000-000000000001"[..], 0));
        assert_eq!(all[1][57..59], [255, 255]);
        assert_eq!(all.last().unwrap()[57..59], [0, 0], "dark at the end");
        let t = told.lock().unwrap();
        let actions: Vec<&J> = t.iter().filter(|o| o.1.contains("entertainment")).map(|o| &o.2["action"]).collect();
        assert_eq!(actions, ["start", "stop"]);
        assert!(t.iter().any(|o| o.1.ends_with("/l2")) && !t.iter().any(|o| o.1.ends_with("/l1")), "the other light gets single commands");
    }

    #[test]
    fn whites() {
        let (x, y) = kelvin(6500.0);
        assert!((x - 0.3135).abs() < 0.002 && (y - 0.3237).abs() < 0.002, "{x} {y}");
        let (x, y) = kelvin(2000.0);
        assert!((x - 0.5267).abs() < 0.002 && (y - 0.4133).abs() < 0.002, "{x} {y}");
    }
}
