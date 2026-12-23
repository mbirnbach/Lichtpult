//! The list of lights as a PDF, to print and take along while hanging them.

use crate::{model::*, smart::inside};
use std::fmt::Write;

/// A4 in points.
const PAGE: (f64, f64) = (595.0, 842.0);
const EDGE: f64 = 40.0;
const ROW: f64 = 16.0;
/// Heading, where it begins and how wide it is.
const COLUMNS: [(&str, f64, f64); 5] = [("Channels", 0.0, 52.0), ("Name", 56.0, 130.0), ("Light", 192.0, 142.0), ("Mode", 340.0, 127.0), ("Note", 473.0, 42.0)];

/// As the built-in fonts of every PDF reader want it.
fn text(s: &str) -> String {
    let mut out = String::new();
    for c in s.chars() {
        match c {
            '(' | ')' | '\\' => out.extend(['\\', c]),
            ' '..='~' => out.push(c),
            '\u{a0}'..='\u{ff}' => drop(write!(out, "\\{:03o}", c as u32)),
            '–' => out.push_str("\\226"),
            '—' => out.push_str("\\227"),
            '’' => out.push_str("\\222"),
            '…' => out.push_str("\\205"),
            '€' => out.push_str("\\200"),
            _ => out.push('?'),
        }
    }
    out
}

/// About how wide this is in Helvetica, for a size of 1.
fn wide(c: char) -> f64 {
    match c {
        'i' | 'j' | 'l' | '\'' | '|' => 0.24,
        ' ' | 'f' | 't' | 'r' | 'I' | '.' | ',' | ':' | ';' | '!' | '(' | ')' | '[' | ']' | '-' | '/' => 0.33,
        'm' | 'w' | 'M' | 'W' | '@' | '%' => 0.89,
        c if c.is_uppercase() => 0.73,
        _ => 0.56,
    }
}

/// Shortened with dots if it is too long.
fn fit(s: &str, width: f64) -> String {
    if s.chars().map(wide).sum::<f64>() <= width {
        return s.into();
    }
    let mut left = width - 1.0;
    let cut: String = s.chars().take_while(|c| { left -= wide(*c); left >= 0.0 }).collect();
    format!("{}…", cut.trim_end())
}

/// One line of text, cut off at `width`.
fn write(out: &mut String, s: &str, (x, y): (f64, f64), width: f64, size: f64, bold: bool) {
    let _ = writeln!(out, "q {x} {} {width} {} re W n BT /F{} {size} Tf {x} {y} Td ({}) Tj ET Q", y - size * 0.3, size * 1.4, if bold { 2 } else { 1 }, text(&fit(s, width / size)));
}

impl Show {
    pub fn patch_sheet(&self) -> Vec<u8> {
        self.patch_sheet_in(&|s| s.into())
    }

    /// `say` puts its words into another language.
    pub fn patch_sheet_in(&self, say: &dyn Fn(&str) -> String) -> Vec<u8> {
        let mut lights: Vec<&Fixture> = self.fixtures.iter().collect();
        lights.sort_by_key(|f| (f.universe, f.address));
        let many = |n: usize, one: &str| if n == 1 { format!("1 {one}") } else { format!("{n} {one}s") };
        let mut universes: Vec<u16> = lights.iter().map(|f| f.universe).filter(|u| !inside(*u)).collect();
        universes.dedup();

        let mut pages = vec![String::new()];
        let mut y = PAGE.1 - EDGE - 16.0;
        let name = if self.name.is_empty() { say("Lights") } else { self.name.clone() };
        write(&mut pages[0], &name, (EDGE, y), PAGE.0 - 2.0 * EDGE, 18.0, true);
        y -= 18.0;
        write(&mut pages[0], &format!("{} in {}", say(&many(lights.len(), "light")), say(&many(universes.len(), "universe"))), (EDGE, y), 400.0, 10.0, false);
        let mut current = None;
        for f in lights {
            let universe = if inside(f.universe) { u16::MAX } else { f.universe };
            let new = current != Some(universe);
            // A heading never stands alone at the bottom.
            if y - if new { 4.0 * ROW } else { ROW } < EDGE + 16.0 {
                pages.push(String::new());
                y = PAGE.1 - EDGE;
                current = None;
            }
            let Some(out) = pages.last_mut() else { break };
            if new || current.is_none() {
                y -= 1.8 * ROW;
                let label = self.universes.iter().find(|u| u.number == f.universe).map_or("", |u| u.label.trim());
                let heading = if inside(f.universe) { "Philips Hue".into() } else if label.is_empty() { say(&format!("Universe {}", f.universe)) } else { format!("{}, {label}", say(&format!("Universe {}", f.universe))) };
                write(out, &heading, (EDGE, y), 400.0, 12.0, true);
                y -= ROW;
                for (s, x, w) in COLUMNS {
                    write(out, &say(s), (EDGE + x, y), w, 9.0, true);
                }
                current = Some(universe);
            }
            let _ = writeln!(out, "0.8 G 0.5 w {EDGE} {} m {} {} l S", y - 4.5, PAGE.0 - EDGE, y - 4.5);
            y -= ROW;
            let n = self.footprint(f).max(1);
            let channels = if f.hue.is_some() { String::new() } else if n == 1 { format!("{}", f.address + 1) } else { format!("{}–{}", f.address + 1, f.address + n) };
            let (light, mode) = self.profiles.get(&f.profile).map_or(("?".into(), String::new()), |p| {
                (if p.manufacturer == "Generic" { format!("{} {}", say("Generic"), say(&p.name)) } else { format!("{} {}", p.manufacturer, p.name) }.trim().to_string(), {
                    // How many channels it has stands in the first column.
                    let label = p.mode_label(f.mode);
                    label.rsplit_once(" (").filter(|l| l.1.contains("channel")).map_or(label.clone(), |l| l.0.into())
                }.split(", ").map(say).collect::<Vec<_>>().join(", "))
            });
            let cells = [channels, f.name.clone(), light, mode, if f.disabled { say("not used") } else { String::new() }];
            for ((_, x, w), s) in COLUMNS.iter().zip(&cells) {
                write(out, s, (EDGE + x, y), *w, 9.5, false);
            }
        }
        let n = pages.len();
        for (i, p) in pages.iter_mut().enumerate() {
            write(p, &say(&format!("Page {} of {n}", i + 1)), (EDGE, EDGE - 10.0), 100.0, 8.0, false);
        }

        let mut objects = vec![
            "<< /Type /Catalog /Pages 2 0 R >>".to_string(),
            format!("<< /Type /Pages /Count {n} /Kids [{}] >>", (0..n).map(|i| format!("{} 0 R", 5 + 2 * i)).collect::<Vec<_>>().join(" ")),
        ];
        objects.extend(["Helvetica", "Helvetica-Bold"].map(|f| format!("<< /Type /Font /Subtype /Type1 /BaseFont /{f} /Encoding /WinAnsiEncoding >>")));
        for (i, p) in pages.iter().enumerate() {
            objects.push(format!("<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {} {}] /Resources << /Font << /F1 3 0 R /F2 4 0 R >> >> /Contents {} 0 R >>", PAGE.0, PAGE.1, 6 + 2 * i));
            objects.push(format!("<< /Length {} >>\nstream\n{p}endstream", p.len()));
        }
        let mut pdf = "%PDF-1.4\n".to_string();
        let mut places = vec![];
        for (i, o) in objects.iter().enumerate() {
            places.push(pdf.len());
            let _ = write!(pdf, "{} 0 obj\n{o}\nendobj\n", i + 1);
        }
        let table = pdf.len();
        let _ = write!(pdf, "xref\n0 {}\n0000000000 65535 f \n", objects.len() + 1);
        for p in places {
            let _ = write!(pdf, "{p:010} 00000 n \n");
        }
        let _ = write!(pdf, "trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{table}\n%%EOF\n", objects.len() + 1);
        pdf.into_bytes()
    }
}
