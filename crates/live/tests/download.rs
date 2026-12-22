//! Downloads from a pretend site on this computer.

use lichtwerk_core::Show;
use lichtwerk_live::{download::{Download, State}, Live};
use std::{io::{Read, Write}, net::TcpListener, sync::Arc, time::{Duration, Instant}};

const PANEL: &str = include_str!("../../ofl/tests/files/panel.json");

/// Answers one request with these pieces, pausing between them.
fn site(head: String, pieces: Vec<Vec<u8>>, pause: u64) -> String {
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}/download", l.local_addr().unwrap());
    std::thread::spawn(move || {
        let (mut s, _) = l.accept().unwrap();
        let _ = s.read(&mut [0; 4096]);
        let _ = s.write_all(head.as_bytes());
        for p in pieces {
            if s.write_all(&p).is_err() {
                return;
            }
            std::thread::sleep(Duration::from_millis(pause));
        }
    });
    url
}

fn end(d: &Download) -> State {
    let start = Instant::now();
    loop {
        match d.state() {
            State::Loading(v) => assert!((0.0..=1.0).contains(&v)),
            s => return s,
        }
        assert!(start.elapsed() < Duration::from_secs(20), "it never ends");
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn head(n: usize) -> String {
    format!("HTTP/1.1 200 OK\r\nContent-Length: {n}\r\nConnection: close\r\n\r\n")
}

fn live() -> Arc<Live> {
    Live::start(Arc::new(Show::default())).0
}

#[test]
fn lights_arrive() {
    let l = live();
    let halves = PANEL.as_bytes().chunks(700).map(<[u8]>::to_vec).collect();
    assert_eq!(end(&Download::start(l.clone(), &site(head(PANEL.len()), halves, 5))), State::Done(1));
    // Once more: no doubles. This time the site does not tell the size.
    let bare = "HTTP/1.1 200 OK\r\nConnection: close\r\n\r\n".to_string();
    assert_eq!(end(&Download::start(l.clone(), &site(bare, vec![PANEL.into()], 0))), State::Done(1));
    assert_eq!(l.library().types().len(), 1);
}

#[test]
fn trouble_is_told_plainly() {
    let l = live();
    let fails = |url: &str, word: &str| match end(&Download::start(l.clone(), url)) {
        State::Failed(e) => assert!(e.contains(word), "{e}"),
        s => panic!("{s:?}"),
    };
    fails("http://127.0.0.1:1/download", "internet connection");
    fails(&site("HTTP/1.1 503 Busy\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".into(), vec![], 0), "not available");
    fails(&site(head(PANEL.len()), vec![PANEL.as_bytes()[..500].into()], 0), "connection was lost");
    fails(&site(head(5), vec![b"hello".to_vec()], 0), "could not be read");
    assert!(l.library().types().is_empty());
}

#[test]
fn cancelling() {
    let l = live();
    let d = Download::start(l.clone(), &site(head(100_000), vec![vec![b' '; 1000]; 100], 20));
    std::thread::sleep(Duration::from_millis(100));
    d.cancel();
    assert_eq!(end(&d), State::Cancelled);
    assert!(l.library().types().is_empty());
}

/// The real thing: `OFL_DOWNLOAD=1 cargo test -p lichtwerk-live --test download`.
#[test]
fn from_the_real_site() {
    if std::env::var_os("OFL_DOWNLOAD").is_none() {
        return;
    }
    let dir = std::env::temp_dir().join(format!("lichtwerk-test-{}", uuid::Uuid::new_v4()));
    let l = live();
    l.open_library(&dir);
    let start = Instant::now();
    let State::Done(n) = end(&Download::start(l.clone(), lichtwerk_live::download::URL)) else { panic!() };
    println!("{n} lights in {:?}", start.elapsed());
    let start = Instant::now();
    let again = live();
    again.open_library(&dir);
    println!("opened again in {:?}", start.elapsed());
    assert_eq!((n > 600, again.library().types().len()), (true, l.library().types().len()));
    std::fs::remove_dir_all(dir).unwrap();
}
