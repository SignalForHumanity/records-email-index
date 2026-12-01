//! Turns found headers into an index: rows, duplicates, documents, summaries, CSV and JSON.

use crate::parse::{Header, Kind, Page, bates, find_headers};
use std::collections::HashMap;

/// One input file: its name and the text of each page.
pub struct Input {
    pub name: String,
    pub pages: Vec<String>,
}

/// One row of the index.
#[derive(Debug, Clone)]
pub struct Row {
    pub id: usize,
    pub header: Header,
    pub doc: usize,
    pub file: String,
    /// Index of the input file (names can repeat).
    pub file_index: usize,
    /// 1-based page within the file.
    pub page: usize,
    /// Last page of the document this row belongs to.
    pub doc_last_page: usize,
    pub bates: String,
    /// Id of the row kept for the same sender and date-time (the first printed email,
    /// else the first quoted copy), if this one repeats it. Needs a time, not just a day.
    pub duplicate_of: Option<usize>,
}

pub struct FileStat {
    pub name: String,
    pub pages: usize,
    pub empty_pages: usize,
}

pub struct Report {
    pub files: Vec<FileStat>,
    pub rows: Vec<Row>,
    /// (sender, number of distinct emails), most first.
    pub senders: Vec<(String, usize)>,
    /// (YYYY-MM, number of distinct emails), in order.
    pub months: Vec<(String, usize)>,
}

/// The address inside `<...>` or a bare address, lowercased; else the name in lowercase letters.
pub fn sender_key(from: &str) -> String {
    if let Some(at) = from.find('@') {
        let start = from[..at]
            .rfind(|c: char| c == '<' || c.is_whitespace() || c == '"' || c == '(')
            .map_or(0, |i| i + 1);
        let end = from[at..]
            .find(|c: char| c == '>' || c.is_whitespace() || c == '"' || c == ')')
            .map_or(from.len(), |i| at + i);
        return from[start..end].to_ascii_lowercase();
    }
    from.chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect()
}

/// The address in a sender, lowercased, if there is one.
fn email_of(from: &str) -> Option<String> {
    from.contains('@').then(|| sender_key(from))
}

/// The display name of a sender (text before `<`), as lowercase letters and digits.
fn name_key(from: &str) -> String {
    let name = from.split('<').next().unwrap_or(from);
    if name.contains('@') {
        return String::new();
    }
    name.chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect()
}

/// Who sent it: the address, else an address seen with the same name elsewhere, else the name.
fn identity(from: &str, names: &HashMap<String, String>) -> String {
    if let Some(e) = email_of(from) {
        return e;
    }
    let n = name_key(from);
    names.get(&n).cloned().unwrap_or(n)
}

pub fn build(inputs: &[Input]) -> Report {
    let mut pages = Vec::new();
    let mut files = Vec::new();
    for (f, input) in inputs.iter().enumerate() {
        let mut empty = 0;
        for (n, text) in input.pages.iter().enumerate() {
            if text.trim().is_empty() {
                empty += 1;
            }
            pages.push(Page {
                file: f,
                number: n + 1,
                text: text.clone(),
            });
        }
        files.push(FileStat {
            name: input.name.clone(),
            pages: input.pages.len(),
            empty_pages: empty,
        });
    }
    // Headers per file, so a document never runs across two files.
    let mut headers = Vec::new();
    for f in 0..inputs.len() {
        let first = pages.iter().position(|p| p.file == f);
        let Some(first) = first else { continue };
        let these: Vec<Page> = pages.iter().filter(|p| p.file == f).cloned().collect();
        for mut h in find_headers(&these) {
            h.page += first;
            headers.push(h);
        }
    }

    let mut names: HashMap<String, String> = HashMap::new();
    for h in &headers {
        let n = name_key(&h.from);
        if let (Some(e), false) = (email_of(&h.from), n.is_empty()) {
            names.entry(n).or_insert(e);
        }
    }
    let mut rows: Vec<Row> = Vec::new();
    let mut ids: Vec<String> = Vec::new();
    let mut doc = 0;
    // Repeats: same sender and same minute. A day without a time is too coarse.
    let keys: Vec<Option<(String, String)>> = headers
        .iter()
        .map(|h| {
            h.date
                .as_ref()
                .filter(|d| d.len() > 10)
                .map(|d| (d.clone(), identity(&h.from, &names)))
        })
        .collect();
    // Keep the printed email over a quoted copy of it, so hiding quoted rows hides no email.
    let mut keep: HashMap<&(String, String), usize> = HashMap::new();
    for pass in [Kind::Message, Kind::Quoted] {
        for (i, (h, k)) in headers.iter().zip(&keys).enumerate() {
            if let (true, Some(k)) = (h.kind == pass, k) {
                keep.entry(k).or_insert(i + 1);
            }
        }
    }
    let duplicates: Vec<Option<usize>> = keys
        .iter()
        .enumerate()
        .map(|(i, k)| {
            k.as_ref()
                .and_then(|k| keep.get(k).copied())
                .filter(|&c| c != i + 1)
        })
        .collect();
    for (i, h) in headers.into_iter().enumerate() {
        let p = &pages[h.page];
        let starts_doc = match h.kind {
            Kind::Message => h.thread_start || h.subject.is_empty() || !is_gmail_followup(&h),
            Kind::Quoted => false,
        };
        let new_file = rows.last().is_none_or(|r| r.file_index != p.file);
        if starts_doc || new_file {
            doc += 1;
        }
        let id = i + 1;
        let duplicate_of = duplicates[i];
        ids.push(identity(&h.from, &names));
        rows.push(Row {
            id,
            doc,
            file: inputs[p.file].name.clone(),
            file_index: p.file,
            page: p.number,
            doc_last_page: p.number,
            bates: bates(&p.text).unwrap_or_default(),
            duplicate_of,
            header: h,
        });
    }
    // A document runs until the page before the next document starts (or the file ends).
    for i in 0..rows.len() {
        let file_pages = inputs[rows[i].file_index].pages.len();
        let next_start = rows[i + 1..]
            .iter()
            .find(|r| r.doc != rows[i].doc)
            .filter(|r| r.file_index == rows[i].file_index)
            .map(|r| r.page.saturating_sub(1).max(rows[i].page));
        let doc_start_page = rows
            .iter()
            .find(|r| r.doc == rows[i].doc)
            .map_or(rows[i].page, |r| r.page);
        rows[i].doc_last_page = next_start.unwrap_or(file_pages).max(doc_start_page);
    }

    let mut senders: HashMap<String, (String, usize)> = HashMap::new();
    let mut months: HashMap<String, usize> = HashMap::new();
    for (r, who) in rows.iter().zip(&ids) {
        if r.duplicate_of.is_some() {
            continue;
        }
        let e = senders
            .entry(who.clone())
            .or_insert_with(|| (r.header.from.clone(), 0));
        // Prefer a label that shows the address.
        if !e.0.contains('@') && r.header.from.contains('@') {
            e.0 = r.header.from.clone();
        }
        e.1 += 1;
        if let Some(d) = &r.header.date {
            *months.entry(d[..7].to_string()).or_default() += 1;
        }
    }
    let mut senders: Vec<(String, usize)> = senders.into_values().collect();
    senders.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
    let mut months: Vec<(String, usize)> = months.into_iter().collect();
    months.sort();
    Report {
        files,
        rows,
        senders,
        months,
    }
}

/// A later message in a Gmail thread (same subject, not the thread start) stays in the
/// thread's document; Outlook messages at the top of a page start a new one.
fn is_gmail_followup(h: &Header) -> bool {
    !h.thread_start && h.date_text.to_ascii_lowercase().contains(" at ")
}

fn kind_name(k: Kind) -> &'static str {
    match k {
        Kind::Message => "email",
        Kind::Quoted => "quoted",
    }
}

/// Quotes a CSV cell, and defuses spreadsheet formulas (`=`, `+`, `-`, `@` at the start).
fn csv_cell(s: &str) -> String {
    let s = if s.starts_with(['=', '+', '-', '@', '\t', '\r']) {
        format!("'{s}")
    } else {
        s.to_string()
    };
    if s.contains([',', '"', '\n', '\r']) {
        format!("\"{}\"", s.replace('"', "\"\""))
    } else {
        s
    }
}

pub const CSV_COLUMNS: [&str; 16] = [
    "id",
    "kind",
    "document",
    "file",
    "page",
    "document_pages",
    "bates",
    "date",
    "date_as_printed",
    "from",
    "to",
    "cc",
    "subject",
    "attachments",
    "duplicate_of",
    "sender_key",
];

fn row_cells(r: &Row) -> Vec<String> {
    let h = &r.header;
    vec![
        r.id.to_string(),
        kind_name(h.kind).to_string(),
        r.doc.to_string(),
        r.file.clone(),
        r.page.to_string(),
        if r.doc_last_page > r.page {
            format!("{}-{}", r.page, r.doc_last_page)
        } else {
            r.page.to_string()
        },
        r.bates.clone(),
        h.date.clone().unwrap_or_default(),
        h.date_text.clone(),
        h.from.clone(),
        h.to.clone(),
        h.cc.clone(),
        h.subject.clone(),
        h.attachments.clone(),
        r.duplicate_of.map(|d| d.to_string()).unwrap_or_default(),
        sender_key(&h.from),
    ]
}

pub fn csv(rep: &Report) -> String {
    let mut out = CSV_COLUMNS.join(",");
    out.push_str("\r\n");
    for r in &rep.rows {
        let cells: Vec<String> = row_cells(r).iter().map(|c| csv_cell(c)).collect();
        out.push_str(&cells.join(","));
        out.push_str("\r\n");
    }
    out
}

fn js(s: &str) -> String {
    let mut o = String::with_capacity(s.len() + 2);
    o.push('"');
    for c in s.chars() {
        match c {
            '"' => o.push_str("\\\""),
            '\\' => o.push_str("\\\\"),
            '\n' => o.push_str("\\n"),
            '\r' => o.push_str("\\r"),
            '\t' => o.push_str("\\t"),
            '<' => o.push_str("\\u003c"),
            c if (c as u32) < 0x20 => o.push_str(&format!("\\u{:04x}", c as u32)),
            c => o.push(c),
        }
    }
    o.push('"');
    o
}

/// The whole report as JSON for the web page; rows are arrays in `CSV_COLUMNS` order.
pub fn json(rep: &Report) -> String {
    let files: Vec<String> = rep
        .files
        .iter()
        .map(|f| {
            format!(
                "{{\"name\":{},\"pages\":{},\"empty_pages\":{}}}",
                js(&f.name),
                f.pages,
                f.empty_pages
            )
        })
        .collect();
    let rows: Vec<String> = rep
        .rows
        .iter()
        .map(|r| {
            let cells: Vec<String> = row_cells(r).iter().map(|c| js(c)).collect();
            format!("[{}]", cells.join(","))
        })
        .collect();
    let pairs = |v: &[(String, usize)]| -> String {
        v.iter()
            .map(|(k, n)| format!("[{},{}]", js(k), n))
            .collect::<Vec<_>>()
            .join(",")
    };
    let unique = rep.rows.iter().filter(|r| r.duplicate_of.is_none()).count();
    let undated = rep.rows.iter().filter(|r| r.header.date.is_none()).count();
    let docs = rep.rows.last().map_or(0, |r| r.doc);
    format!(
        "{{\"files\":[{}],\"columns\":[{}],\"rows\":[{}],\"senders\":[{}],\"months\":[{}],\"totals\":{{\"rows\":{},\"unique\":{},\"undated\":{},\"documents\":{}}},\"csv\":{}}}",
        files.join(","),
        CSV_COLUMNS.map(js).join(","),
        rows.join(","),
        pairs(&rep.senders),
        pairs(&rep.months),
        rep.rows.len(),
        unique,
        undated,
        docs,
        js(&csv(rep))
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn outlook(from: &str, sent: &str, subject: &str, body: &str) -> String {
        format!(
            "From: {from}\nSent: {sent}\nTo: Clerk <clerk@town.gov>\nSubject: {subject}\n\n{body}"
        )
    }

    fn sample() -> Vec<Input> {
        vec![
            Input {
                name: "response.pdf".into(),
                pages: vec![
                    outlook(
                        "Ann Lee <ann@x.org>",
                        "Monday, March 2, 2026 9:00 AM",
                        "=Budget question",
                        "Hi,\n\nFrom: Bob Roe <BOB@town.gov>\nSent: Friday, February 27, 2026 4:00 PM\nTo: Ann Lee <ann@x.org>\nSubject: Budget\n\nold text\nTOWN000001",
                    ),
                    "continued text\nTOWN000002".into(),
                    "   ".into(),
                    outlook(
                        "Bob Roe <bob@town.gov>",
                        "Friday, February 27, 2026 4:00 PM",
                        "Budget",
                        "old text\nTOWN000004",
                    ),
                ],
            },
            Input {
                name: "second.txt".into(),
                pages: vec![outlook(
                    "Ann Lee <ann@x.org>",
                    "April 1, 2026 10:00 AM",
                    "Follow-up, \"urgent\"",
                    "text",
                )],
            },
        ]
    }

    #[test]
    fn rows_docs_duplicates_and_pages() {
        let rep = build(&sample());
        assert_eq!(rep.rows.len(), 4);
        let r = &rep.rows;
        assert_eq!((r[0].doc, r[0].page, r[0].doc_last_page), (1, 1, 3));
        assert_eq!(r[0].bates, "TOWN000001");
        assert_eq!(r[1].header.kind, Kind::Quoted);
        assert_eq!(r[1].doc, 1);
        assert_eq!((r[2].doc, r[2].page, r[2].doc_last_page), (2, 4, 4));
        assert_eq!(
            r[1].duplicate_of,
            Some(3),
            "same sender (case-insensitive) and time"
        );
        assert_eq!((r[3].doc, r[3].file.as_str()), (3, "second.txt"));
        assert_eq!(rep.files[0].empty_pages, 1);
        assert_eq!(rep.senders[0], ("Ann Lee <ann@x.org>".to_string(), 2));
        assert_eq!(rep.senders[1].1, 1);
        assert_eq!(
            rep.months,
            vec![
                ("2026-02".to_string(), 1),
                ("2026-03".to_string(), 1),
                ("2026-04".to_string(), 1)
            ]
        );
    }

    #[test]
    fn csv_is_safe_and_quoted() {
        let out = csv(&build(&sample()));
        let lines: Vec<&str> = out.split("\r\n").collect();
        assert_eq!(lines[0], CSV_COLUMNS.join(","));
        assert!(lines[1].contains(",'=Budget question,"), "{}", lines[1]);
        assert!(lines[1].contains(",1-3,TOWN000001,2026-03-02 09:00,"));
        assert!(lines[4].contains("\"Follow-up, \"\"urgent\"\"\""));
        assert_eq!(out.matches("\r\n").count(), 5);
    }

    #[test]
    fn json_escapes_and_counts() {
        let j = json(&build(&sample()));
        assert!(j.contains("\"totals\":{\"rows\":4,\"unique\":3,\"undated\":0,\"documents\":3}"));
        assert!(j.contains("\\\"urgent\\\""));
        assert!(!j.contains("<ann@x.org>") && j.contains("\\u003cann@x.org>"));
    }

    #[test]
    fn same_input_twice_gives_same_unique_count() {
        let mut twice = sample();
        twice.extend(sample().into_iter().map(|mut i| {
            i.name = format!("copy-{}", i.name);
            i
        }));
        let once = build(&sample());
        let rep = build(&twice);
        let unique = |r: &Report| r.rows.iter().filter(|x| x.duplicate_of.is_none()).count();
        assert_eq!(unique(&once), unique(&rep));
        assert_eq!(rep.senders, once.senders);
    }

    #[test]
    fn printed_email_is_kept_over_its_quoted_copy() {
        // The quoted copy comes first; hiding quoted rows and repeats must not hide
        // the email that was printed on its own page.
        let rep = build(&sample());
        let r = &rep.rows;
        assert_eq!(r[1].header.kind, Kind::Quoted);
        assert_eq!(r[1].duplicate_of, Some(3));
        assert_eq!(r[2].header.kind, Kind::Message);
        assert_eq!(r[2].duplicate_of, None);
    }

    #[test]
    fn dates_without_time_are_not_repeats() {
        let text = "From: Ann <ann@x.org>\nSent: March 9, 2026 9:00 AM\nTo: Bob <bob@x.org>\nSubject: Re: Park\n\nok\n\nOn 3/2/26, Bob <bob@x.org> wrote:\n> first\n\nOn 3/2/26, Bob <bob@x.org> wrote:\n> second\n";
        let rep = build(&[Input {
            name: "a.txt".into(),
            pages: vec![text.into()],
        }]);
        assert_eq!(rep.rows.len(), 3);
        assert!(rep.rows.iter().all(|r| r.duplicate_of.is_none()));
    }

    #[test]
    fn files_with_the_same_name_are_kept_apart() {
        let page = |s: &str| outlook("Ann <ann@x.org>", s, "Hi", "x");
        let rep = build(&[
            Input {
                name: "response.pdf".into(),
                pages: vec![page("April 1, 2026 10:00 AM")],
            },
            Input {
                name: "response.pdf".into(),
                pages: vec![
                    "On April 2, 2026 at 9:00 AM, Bob <bob@x.org> wrote:\nx".into(),
                    "more".into(),
                    "more".into(),
                ],
            },
        ]);
        assert_eq!(rep.rows.len(), 2);
        assert_eq!(rep.rows[1].doc, 2, "a new file starts a new document");
        assert_eq!(rep.rows[1].doc_last_page, 3);
    }

    #[test]
    fn sender_keys() {
        assert_eq!(sender_key("Bob Roe <BOB@Town.gov>"), "bob@town.gov");
        assert_eq!(sender_key("x@y.org"), "x@y.org");
        assert_eq!(sender_key("SOTF, (BOS)"), "sotfbos");
        let mut names = HashMap::new();
        names.insert("gabegreschler".to_string(), "g@s.com".to_string());
        assert_eq!(identity("'Gabe Greschler'", &names), "g@s.com");
        assert_eq!(identity("Gabe Greschler <G@s.com>", &names), "g@s.com");
        assert_eq!(identity("Other One", &names), "otherone");
    }
}
