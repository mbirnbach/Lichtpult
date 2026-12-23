//! Times in a song or film, as music and video programs show them.

/// The end of the day, where time code starts again.
pub const DAY: f64 = 86400.0;

/// "1:02:03.5"
pub fn written(secs: f64) -> String {
    let hundredths = (secs.clamp(0.0, DAY - 0.01) * 100.0).round() as u64;
    let (s, rest) = (hundredths / 100, hundredths % 100);
    let part = if rest == 0 { String::new() } else { format!(".{rest:02}").trim_end_matches('0').to_string() };
    format!("{}:{:02}:{:02}{part}", s / 3600, s / 60 % 60, s % 60)
}

/// Seconds, from "1:02:03.5", "2:03" or, with frames at the end, "01:02:03:12".
pub fn read(text: &str, fps: f64) -> Option<f64> {
    let parts: Vec<&str> = text.trim().split([':', ';']).map(str::trim).collect();
    let whole = |s: &str| s.parse::<u32>().ok().map(f64::from);
    let below = |v: f64, end: f64| (0.0..end).contains(&v).then_some(v);
    let secs = |s: &str| s.replace(',', ".").parse::<f64>().ok().filter(|_| s.starts_with(|c: char| c.is_ascii_digit()));
    let t = match parts[..] {
        [s] => secs(s)?,
        [m, s] => whole(m)? * 60.0 + below(secs(s)?, 60.0)?,
        [h, m, s] => whole(h)? * 3600.0 + below(whole(m)?, 60.0)? * 60.0 + below(secs(s)?, 60.0)?,
        [h, m, s, f] => whole(h)? * 3600.0 + below(whole(m)?, 60.0)? * 60.0 + below(whole(s)?, 60.0)? + below(whole(f)?, fps.ceil())? / fps,
        _ => return None,
    };
    below(t, DAY)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn times_as_text() {
        for (t, s) in [("1:02:03.5", 3723.5), ("2:03", 123.0), ("7,25", 7.25), ("01:00:10:12", 3610.48), ("01:00:10;12", 3610.48), ("0:00:00", 0.0)] {
            assert_eq!(read(t, 25.0), Some(s), "{t}");
        }
        for t in ["", ":", "1:60", "1:2:3:25", "-1", "1:-2", "24:00:00", "nan", "inf", "1:2:3:4:5", "1e9"] {
            assert_eq!(read(t, 25.0), None, "{t}");
        }
        for (s, t) in [(3723.5, "1:02:03.5"), (59.999, "0:01:00"), (0.05, "0:00:00.05"), (1e9, "23:59:59.99")] {
            assert_eq!(written(s), t);
        }
    }
}
