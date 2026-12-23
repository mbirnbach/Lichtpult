//! The words people see. The code has them in English, and `lang/<language>/*.json`
//! has what they are in another language, with the English words as the key.
//!
//! - `t("Save")` for fixed words
//! - `tx("Clear", "log")` where the same English words need different ones; the key is `Clear [log]`
//! - `tf!("{n} lights", …)` instead of `format!`; the translation has the same `{n}`
//! - `k("Save")` marks words in a table that are looked up later with `t`
//! - `say(&text)` for text made elsewhere, such as errors of the engine

use std::collections::HashMap;
use std::path::Path;
use std::sync::{Mutex, OnceLock};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Lang { English, German }

const GERMAN: [&str; 6] = [
    include_str!("../lang/de/frame.json"), include_str!("../lang/de/looks.json"), include_str!("../lang/de/control.json"),
    include_str!("../lang/de/lights.json"), include_str!("../lang/de/parts.json"), include_str!("../lang/de/assistant.json"),
];

#[cfg(not(test))]
static NOW: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

// Tests run side by side, each in a thread of its own.
#[cfg(test)]
thread_local! { static NOW: std::cell::Cell<bool> = const { std::cell::Cell::new(false) } }

pub fn now() -> Lang {
    #[cfg(not(test))]
    let german = NOW.load(std::sync::atomic::Ordering::Relaxed);
    #[cfg(test)]
    let german = NOW.get();
    if german { Lang::German } else { Lang::English }
}

pub fn speak(l: Lang) {
    #[cfg(not(test))]
    NOW.store(l == Lang::German, std::sync::atomic::Ordering::Relaxed);
    #[cfg(test)]
    NOW.set(l == Lang::German);
}

/// What someone chose. None goes by the computer.
pub fn chosen(settings: &Path) -> Option<Lang> {
    let j: serde_json::Value = serde_json::from_slice(&std::fs::read(settings).ok()?).ok()?;
    match j["language"].as_str()? { "de" => Some(Lang::German), "en" => Some(Lang::English), _ => None }
}

pub fn of_computer() -> Lang {
    if sys_locale::get_locale().is_some_and(|l| l.to_lowercase().starts_with("de")) { Lang::German } else { Lang::English }
}

fn words() -> &'static HashMap<&'static str, &'static str> {
    static ALL: OnceLock<HashMap<&'static str, &'static str>> = OnceLock::new();
    ALL.get_or_init(|| {
        let mut all = HashMap::new();
        for f in GERMAN {
            let part: HashMap<String, String> = serde_json::from_str(f).unwrap_or_default();
            all.extend(part.into_iter().map(|(k, v)| (&*k.leak(), &*v.leak())));
        }
        all
    })
}

pub fn t(english: &'static str) -> &'static str {
    if now() == Lang::English { return english }
    words().get(english).copied().unwrap_or(english)
}

pub fn tx(english: &'static str, about: &str) -> &'static str {
    if now() == Lang::English { return english }
    words().get(format!("{english} [{about}]").as_str()).copied().unwrap_or_else(|| t(english))
}

pub const fn k(english: &'static str) -> &'static str { english }

/// `format!` in the language of the app.
#[macro_export]
macro_rules! tf {
    ($f:literal $($rest:tt)*) => { $crate::lang::fill($f, format!($f $($rest)*)) };
}

pub fn fill(template: &'static str, english: String) -> String {
    if now() == Lang::English { return english }
    let Some(theirs) = words().get(template) else { return english };
    match holes(template, &english) {
        Some(h) => put(theirs, &h),
        None => english,
    }
}

/// Whole sentences or names from elsewhere, also with something filled in.
pub fn say(english: &str) -> String {
    if now() == Lang::English { return english.into() }
    if let Some(w) = words().get(english) { return (*w).into() }
    static SEEN: Mutex<Option<HashMap<String, String>>> = Mutex::new(None);
    let mut seen = SEEN.lock().unwrap_or_else(|e| e.into_inner());
    let seen = seen.get_or_insert_default();
    if let Some(w) = seen.get(english) { return w.clone() }
    if seen.len() > 2000 { seen.clear() }
    let w = guess(english, 3);
    seen.insert(english.into(), w.clone());
    w
}

fn guess(english: &str, deep: u8) -> String {
    if let Some(w) = words().get(english) { return (*w).into() }
    if deep == 0 { return english.into() }
    // Import notes count how often they came up: "… (3x)".
    if let Some((note, times)) = english.rsplit_once(" (").filter(|n| n.1.strip_suffix("x)").is_some_and(|n| n.parse::<u32>().is_ok())) {
        return format!("{} ({times}", guess(note, deep - 1));
    }
    // The sentence that explains most of the text.
    let best = words().iter().filter(|(k, _)| k.contains('{')).filter_map(|(k, w)| {
        let known: usize = parts(k).iter().map(|p| if let Part::Text(t) = p { t.chars().filter(|c| c.is_alphabetic()).count() } else { 0 }).sum();
        if known < 4 { return None }
        Some((known, *k, *w, holes(k, english)?))
    }).max_by_key(|b| (b.0, b.1));
    match best {
        Some((_, _, w, h)) => put(w, &h.into_iter().map(|(n, v)| (n, guess(&v, deep - 1))).collect::<Vec<_>>()),
        None => english.into(),
    }
}

#[derive(Debug, PartialEq)]
enum Part { Text(String), Hole(String) }

/// `{n:.1}` is the hole `n`; the holes without a name are 0, 1, 2…
fn parts(template: &str) -> Vec<Part> {
    let (mut out, mut text, mut count) = (vec![], String::new(), 0);
    let mut c = template.chars().peekable();
    while let Some(x) = c.next() {
        match x {
            '{' | '}' if c.peek() == Some(&x) => { c.next(); text.push(x) }
            '{' => {
                let inside: String = c.by_ref().take_while(|x| *x != '}').collect();
                let mut name = inside.split(':').next().unwrap_or_default().to_string();
                if name.is_empty() {
                    name = count.to_string();
                    count += 1;
                }
                if !text.is_empty() { out.push(Part::Text(std::mem::take(&mut text))) }
                out.push(Part::Hole(name));
            }
            x => text.push(x),
        }
    }
    if !text.is_empty() { out.push(Part::Text(text)) }
    out
}

/// What is in the holes of a finished text. None if it was made from something else.
fn holes(template: &str, done: &str) -> Option<Vec<(String, String)>> {
    let p = parts(template);
    let (mut rest, mut out) = (done, vec![]);
    let mut open: Option<&String> = None;
    for (i, x) in p.iter().enumerate() {
        match x {
            Part::Hole(n) => {
                if let Some(o) = open.replace(n) { out.push((o.clone(), String::new())) }
            }
            Part::Text(t) => {
                let last = i + 1 == p.len();
                let at = match open {
                    None => rest.starts_with(t.as_str()).then_some(0)?,
                    Some(_) if last => rest.len().checked_sub(t.len()).filter(|_| rest.ends_with(t.as_str()))?,
                    Some(_) => rest.find(t.as_str())?,
                };
                if let Some(o) = open.take() { out.push((o.clone(), rest[..at].into())) }
                rest = &rest[at + t.len()..];
            }
        }
    }
    match open {
        Some(o) => out.push((o.clone(), rest.into())),
        None if !rest.is_empty() => return None,
        None => {}
    }
    Some(out)
}

fn put(template: &str, holes: &[(String, String)]) -> String {
    parts(template).into_iter().map(|p| match p {
        Part::Text(t) => t,
        Part::Hole(n) => holes.iter().find(|h| h.0 == n).map(|h| h.1.clone()).unwrap_or_default(),
    }).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::{BTreeMap, BTreeSet};

    #[test]
    fn fills_the_holes() {
        let h = |t: &str, d: &str| holes(t, d).map(|h| h.into_iter().map(|h| h.1).collect::<Vec<_>>());
        assert_eq!(h("{n} lights in {}", "3 lights in Hall"), Some(vec!["3".into(), "Hall".into()]));
        assert_eq!(h("cannot read {}: {e}", "cannot read a: b: c"), Some(vec!["a".into(), "b: c".into()]));
        assert_eq!(h("{n} lights", "3 lamps"), None);
        assert_eq!(h("({n:.1} s)", "(2.5 s)"), Some(vec!["2.5".into()]));
        let holes = holes("{n} of {} in {}", "1 of 2 in 3").unwrap();
        assert_eq!(put("In {1}: {n} von {0} {{x}}", &holes), "In 3: 1 von 2 {x}");
    }

    /// The manual promises that bold words stand like that on the screen.
    #[test]
    fn manual_says_what_the_screen_says() {
        // Emphasis, sockets, and words of other programs and systems.
        let others = [
            "+", "AppImage", "Flatpak", "Lichtpult", "Lichtpult Input", "USB", "DMX IN", "DMX OUT", "Deutsch", "English", "Start Stop Sync",
            "Deb package", "GDTF file", "MVR files", "DMX cables", "A computer", "A way from the computer to the lights.", "Dimmer, RGB (4 channels)",
            "Applications", "More info", "Run anyway", "Yes", "address", "bold", "cue", "cuelist", "gobo", "modes", "pages", "patch", "terminator", "universe",
            "Deb-Paket", "GDTF-Datei", "MVR-Dateien", "DMX-Kabel", "Einen Computer", "Einen Weg vom Computer zu den Lampen.", "Dimmer, RGB (4 Kanäle)",
            "Programme", "Weitere Informationen", "Trotzdem ausführen", "Ja", "Fett", "Cue", "Modi", "Seiten", "Endwiderstand (Terminator)",
        ];
        let german: Vec<&str> = words().values().copied().collect();
        let english: Vec<&str> = words().keys().map(|k| k.split(" [").next().unwrap()).collect();
        let mut wrong = vec![];
        for (file, words) in [("de.md", german), ("en.md", english)] {
            let text = std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/manual").join(file)).unwrap();
            for bold in text.lines().flat_map(|l| l.split("**").skip(1).step_by(2)).filter(|b| !b.ends_with(':')) {
                for part in bold.split(" > ") {
                    let known = |w: &&str| w.trim_end_matches('…') == part.trim_end_matches('…') || (w.contains('{') && w.len() > 8 && holes(w, part).is_some());
                    if !others.contains(&part) && !words.iter().any(known) {
                        wrong.push(format!("{file}: {part}"));
                    }
                }
            }
        }
        assert!(wrong.is_empty(), "{wrong:#?}");
    }

    /// The first text literal after each `mark` in the code, and what follows it.
    fn literals(code: &str, mark: &str) -> Vec<(String, String)> {
        let mut out = vec![];
        for (at, _) in code.match_indices(mark) {
            if code[..at].chars().next_back().is_some_and(|c| c.is_alphanumeric() || c == '_') { continue }
            let rest = code[at + mark.len()..].trim_start();
            let Some(rest) = rest.strip_prefix('"') else { continue };
            let (mut text, mut c, mut end) = (String::new(), rest.char_indices().peekable(), 0);
            while let Some((i, x)) = c.next() {
                match x {
                    '"' => { end = i + 1; break }
                    '\\' => match c.next().map(|n| n.1) {
                        Some('n') => text.push('\n'),
                        Some('\n') => while c.peek().is_some_and(|n| n.1.is_whitespace()) { c.next(); },
                        Some(o) => text.push(o),
                        None => {}
                    },
                    x => text.push(x),
                }
            }
            out.push((text, rest[end..].chars().take(80).collect()));
        }
        out
    }

    fn sources(dir: &Path, all: &mut String) {
        for f in std::fs::read_dir(dir).unwrap().map(|f| f.unwrap().path()) {
            if f.is_dir() { sources(&f, all) }
            let name = f.file_name().unwrap().to_str().unwrap();
            if name.ends_with(".rs") && !["tests.rs", "shots.rs", "lang.rs"].contains(&name) {
                all.push_str(&std::fs::read_to_string(&f).unwrap());
            }
        }
    }

    /// Every word of the app is there in German, with the same things filled in.
    #[test]
    fn german_is_complete() {
        let mut code = String::new();
        sources(&Path::new(env!("CARGO_MANIFEST_DIR")).join("src"), &mut code);
        let mut wanted = BTreeSet::new();
        for mark in ["t(", "k(", "tf!("] { wanted.extend(literals(&code, mark).into_iter().map(|l| l.0)) }
        for (word, after) in literals(&code, "tx(") {
            let about = after.split('"').nth(1).unwrap_or_default();
            wanted.insert(format!("{word} [{about}]"));
        }
        let mut wrong = vec![];
        let mut all: BTreeMap<String, String> = BTreeMap::new();
        for f in GERMAN {
            for (k, w) in serde_json::from_str::<BTreeMap<String, String>>(f).expect("the file of words is JSON") {
                if all.get(&k).is_some_and(|o| *o != w) { wrong.push(format!("two ways to say {k:?}")) }
                all.insert(k, w);
            }
        }
        wrong.extend(wanted.iter().filter(|w| !all.contains_key(*w) && w.chars().any(char::is_alphabetic)).map(|w| format!("missing: {w:?}")));
        for (k, w) in &all {
            let names = |t: &str| parts(t).into_iter().filter_map(|p| if let Part::Hole(n) = p { Some(n) } else { None }).collect::<BTreeSet<_>>();
            // The plural s has a hole without a name, which other languages do not need.
            let (theirs, ours) = (names(w), names(k));
            if !theirs.is_subset(&ours) || ours.difference(&theirs).any(|n| n.parse::<u8>().is_err()) { wrong.push(format!("other holes: {k:?} and {w:?}")) }
        }
        assert!(wrong.is_empty(), "{} problems:\n{}", wrong.len(), wrong.join("\n"));
    }
}
