//! Tolerant parsing of the dates printed in email headers.
//!
//! Handles the forms seen in printed records productions:
//! `Wednesday, August 4, 2021 3:47 PM` (Outlook), `Thu, Mar 19, 2026 at 6:16 PM`
//! (Gmail), `1/27/2020 9:13 AM`, `2021-08-04 15:47`, `Thu, 12 Aug 2021 07:35:00 -0700`
//! (RFC 2822), and OCR noise such as `11 :04 PM` or `17th`.

/// A date found in a string: sortable ISO text and the byte offset just after it.
#[derive(Debug, Clone, PartialEq)]
pub struct Found {
    /// `YYYY-MM-DD HH:MM` (24-hour) or `YYYY-MM-DD` when no time was printed.
    pub iso: String,
    /// Byte offset in the input just past the last token of the date (and time).
    pub end: usize,
    /// Byte offset of the first token of the date.
    pub start: usize,
}

struct Tok<'a> {
    s: &'a str,
    start: usize,
    end: usize,
}

fn tokens(text: &str) -> Vec<Tok<'_>> {
    let mut out = Vec::new();
    let mut start = None;
    for (i, c) in text.char_indices() {
        let sep = c.is_whitespace() || c == ',';
        match (sep, start) {
            (true, Some(s)) => {
                out.push(Tok {
                    s: &text[s..i],
                    start: s,
                    end: i,
                });
                start = None;
            }
            (false, None) => start = Some(i),
            _ => {}
        }
    }
    if let Some(s) = start {
        out.push(Tok {
            s: &text[s..],
            start: s,
            end: text.len(),
        });
    }
    out
}

fn month(t: &str) -> Option<u32> {
    let t = t.trim_end_matches('.').to_ascii_lowercase();
    if t.len() < 3 {
        return None;
    }
    const NAMES: [&str; 12] = [
        "january",
        "february",
        "march",
        "april",
        "may",
        "june",
        "july",
        "august",
        "september",
        "october",
        "november",
        "december",
    ];
    for (i, name) in NAMES.iter().enumerate() {
        if *name == t || (t.len() <= 4 && name.starts_with(&t)) || (t == "sept" && i == 8) {
            return Some(i as u32 + 1);
        }
    }
    None
}

fn day(t: &str) -> Option<u32> {
    let t = t.trim_end_matches(['.', ',']);
    let digits = t
        .strip_suffix("st")
        .or_else(|| t.strip_suffix("nd"))
        .or_else(|| t.strip_suffix("rd"))
        .or_else(|| t.strip_suffix("th"))
        .unwrap_or(t);
    if digits.is_empty() || digits.len() > 2 || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let d: u32 = digits.parse().ok()?;
    (1..=31).contains(&d).then_some(d)
}

fn year(t: &str) -> Option<i32> {
    let t = t.trim_end_matches(['.', ',']);
    if t.len() != 4 || !t.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let y: i32 = t.parse().ok()?;
    (1980..=2100).contains(&y).then_some(y)
}

fn numeric_date(t: &str) -> Option<(i32, u32, u32)> {
    let t = t.trim_end_matches(['.', ',']);
    let (parts, iso): (Vec<&str>, bool) = if t.contains('/') {
        (t.split('/').collect(), false)
    } else if t.contains('-') {
        (t.split('-').collect(), true)
    } else {
        return None;
    };
    if parts.len() != 3
        || parts
            .iter()
            .any(|p| p.is_empty() || !p.bytes().all(|b| b.is_ascii_digit()))
    {
        return None;
    }
    let n: Vec<u32> = parts.iter().map(|p| p.parse().unwrap_or(0)).collect();
    let (y, m, d) = if iso {
        if parts[0].len() != 4 {
            return None;
        }
        (n[0] as i32, n[1], n[2])
    } else {
        let y = match parts[2].len() {
            4 => n[2] as i32,
            2 => {
                if n[2] < 70 {
                    2000 + n[2] as i32
                } else {
                    1900 + n[2] as i32
                }
            }
            _ => return None,
        };
        (y, n[0], n[1])
    };
    ((1..=12).contains(&m) && (1..=31).contains(&d) && (1980..=2100).contains(&y))
        .then_some((y, m, d))
}

/// Parses `h:mm`, `h:mm:ss`, `h:mmPM`; returns (hour, minute, had_meridiem_suffix).
fn clock(t: &str) -> Option<(u32, u32, Option<bool>)> {
    let lower = t.to_ascii_lowercase();
    let (body, pm) = if let Some(b) = lower.strip_suffix("pm") {
        (b.to_string(), Some(true))
    } else if let Some(b) = lower.strip_suffix("am") {
        (b.to_string(), Some(false))
    } else {
        (lower.clone(), None)
    };
    let mut parts = body.split(':');
    let h: u32 = parts.next()?.parse().ok()?;
    let m_str = parts.next()?;
    if m_str.len() != 2 {
        return None;
    }
    let m: u32 = m_str.parse().ok()?;
    if let Some(s) = parts.next()
        && (s.len() != 2 || !s.bytes().all(|b| b.is_ascii_digit()))
    {
        return None;
    }
    if parts.next().is_some() || h > 23 || m > 59 {
        return None;
    }
    Some((h, m, pm))
}

fn meridiem(t: &str) -> Option<bool> {
    match t.to_ascii_lowercase().replace('.', "").as_str() {
        "pm" => Some(true),
        "am" => Some(false),
        _ => None,
    }
}

/// Reads an optional time starting at token `i`; returns (hour, minute, end offset).
fn time_at(toks: &[Tok], mut i: usize) -> Option<(u32, u32, usize)> {
    if i < toks.len() && toks[i].s.eq_ignore_ascii_case("at") {
        i += 1;
    }
    let t = toks.get(i)?;
    // OCR splits "11:04" into "11" ":04".
    let (text, mut end, mut next) = match toks.get(i + 1) {
        Some(n) if n.s.starts_with(':') && t.s.bytes().all(|b| b.is_ascii_digit()) => {
            (format!("{}{}", t.s, n.s), n.end, i + 2)
        }
        _ => (t.s.to_string(), t.end, i + 1),
    };
    let (mut h, m, pm) = clock(&text)?;
    let pm = match pm {
        Some(p) => Some(p),
        None => match toks.get(next).and_then(|n| meridiem(n.s)) {
            Some(p) => {
                end = toks[next].end;
                next += 1;
                Some(p)
            }
            None => None,
        },
    };
    let _ = next;
    match pm {
        Some(true) if h < 12 => h += 12,
        Some(false) if h == 12 => h = 0,
        Some(_) if h > 12 => return None,
        _ => {}
    }
    Some((h, m, end))
}

/// Finds the first date in `text`.
pub fn find_date(text: &str) -> Option<Found> {
    let toks = tokens(text);
    for i in 0..toks.len() {
        let mut ymd = None;
        let mut after = i;
        if let Some(m) = month(toks[i].s) {
            // Month Day Year
            if let (Some(d), Some(y)) = (
                toks.get(i + 1).and_then(|t| day(t.s)),
                toks.get(i + 2).and_then(|t| year(t.s)),
            ) {
                ymd = Some((y, m, d));
                after = i + 3;
            }
        } else if let Some(d) = day(toks[i].s) {
            // Day Month Year
            if let (Some(m), Some(y)) = (
                toks.get(i + 1).and_then(|t| month(t.s)),
                toks.get(i + 2).and_then(|t| year(t.s)),
            ) {
                ymd = Some((y, m, d));
                after = i + 3;
            }
        } else if let Some(v) = numeric_date(toks[i].s) {
            ymd = Some(v);
            after = i + 1;
        }
        let Some((y, m, d)) = ymd else { continue };
        let date = format!("{y:04}-{m:02}-{d:02}");
        let start = toks[i].start;
        return Some(match time_at(&toks, after) {
            Some((h, min, end)) => Found {
                iso: format!("{date} {h:02}:{min:02}"),
                end,
                start,
            },
            None => Found {
                iso: date,
                end: toks[after - 1].end,
                start,
            },
        });
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn iso(s: &str) -> Option<String> {
        find_date(s).map(|f| f.iso)
    }

    #[test]
    fn outlook_long_form() {
        assert_eq!(
            iso("Wednesday, August 4, 2021 3:47 PM").as_deref(),
            Some("2021-08-04 15:47")
        );
        assert_eq!(
            iso("Tuesday,  August 10,  2021  2:41:36  PM").as_deref(),
            Some("2021-08-10 14:41")
        );
    }

    #[test]
    fn ocr_noise() {
        assert_eq!(
            iso("Tuesday, August 3,  2021  11 :04  PM").as_deref(),
            Some("2021-08-03 23:04")
        );
        assert_eq!(
            iso("On Tuesday, August 17th, 2021  at 5:06 PM, X wrote:").as_deref(),
            Some("2021-08-17 17:06")
        );
    }

    #[test]
    fn gmail_form() {
        let f = find_date("Susie <s@x.com> Wed, Jan 21, 2026 at 9:54 AM").unwrap();
        assert_eq!(f.iso, "2026-01-21 09:54");
        assert_eq!(f.end, "Susie <s@x.com> Wed, Jan 21, 2026 at 9:54 AM".len());
        assert_eq!(
            iso("Thu, Mar 19, 2026 at 6:16").as_deref(),
            Some("2026-03-19 06:16")
        );
    }

    #[test]
    fn numeric_and_rfc() {
        assert_eq!(
            iso("1/27/2020 9:13 AM").as_deref(),
            Some("2020-01-27 09:13")
        );
        assert_eq!(iso("12/1/20 12:05 AM").as_deref(), Some("2020-12-01 00:05"));
        assert_eq!(iso("2021-08-04 15:47").as_deref(), Some("2021-08-04 15:47"));
        assert_eq!(
            iso("Thu, 12 Aug 2021 07:35:00 -0700").as_deref(),
            Some("2021-08-12 07:35")
        );
        assert_eq!(iso("12:00 PM 3/3/2026").as_deref(), Some("2026-03-03"));
    }

    #[test]
    fn date_without_time_and_rejects() {
        assert_eq!(iso("March 9, 2026").as_deref(), Some("2026-03-09"));
        assert_eq!(iso("SOTF, (BOS)"), None);
        assert_eq!(iso("Page 4 of 102"), None);
        assert_eq!(iso("May the 4th"), None);
        assert_eq!(iso("13/45/2020"), None);
    }
}
