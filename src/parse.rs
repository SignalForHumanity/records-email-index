//! Finds email headers in the text of printed email pages.

use crate::dates::find_date;

/// One page of text from an input file.
#[derive(Debug, Clone)]
pub struct Page {
    /// Index of the input file.
    pub file: usize,
    /// 1-based page number within the file.
    pub number: usize,
    pub text: String,
}

/// Whether a header starts an email in the production or is quoted inside one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// A printed email (Outlook header at the top of a page, or a message in a Gmail thread).
    Message,
    /// An earlier email quoted or forwarded inside another one.
    Quoted,
}

/// One email header found in the pages.
#[derive(Debug, Clone, PartialEq)]
pub struct Header {
    pub kind: Kind,
    /// Index into the page list where the header starts.
    pub page: usize,
    pub from: String,
    pub to: String,
    pub cc: String,
    pub subject: String,
    pub attachments: String,
    /// The date text as printed.
    pub date_text: String,
    /// Sortable date, `YYYY-MM-DD HH:MM`, if the printed date could be read.
    pub date: Option<String>,
    /// True when this header begins a new Gmail thread printout.
    pub thread_start: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Label {
    From,
    Sent,
    To,
    Cc,
    Bcc,
    Subject,
    Attachments,
    Other,
}

#[derive(Debug)]
struct Line {
    text: String,
    page: usize,
    top: bool,
}

/// Collapses runs of whitespace and trims.
fn clean(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Recognizes `Label: value` and the OCR form `value Sent:`.
fn label(line: &str) -> Option<(Label, String)> {
    let (head, rest) = line.split_once(':')?;
    let name = head.trim();
    let which = match name.to_ascii_lowercase().as_str() {
        "from" => Label::From,
        "sent" | "date" => Label::Sent,
        "to" => Label::To,
        "cc" => Label::Cc,
        "bcc" => Label::Bcc,
        "subject" | "subj" => Label::Subject,
        "attachments" | "attachment" => Label::Attachments,
        "importance" | "sensitivity" => Label::Other,
        _ => {
            // "Wednesday, August 4, 2021 3:47 PM Sent:"
            let t = line.trim_end();
            for suffix in [" Sent:", " Date:"] {
                if let Some(v) = t.strip_suffix(suffix)
                    && find_date(v).is_some()
                {
                    return Some((Label::Sent, clean(v)));
                }
            }
            return None;
        }
    };
    Some((which, clean(rest)))
}

fn is_recipient_label(l: Label) -> bool {
    matches!(l, Label::To | Label::Cc | Label::Bcc)
}

fn has_address(s: &str) -> bool {
    s.contains('@')
}

fn looks_like_filename(s: &str) -> bool {
    let last = s.rsplit(';').next().unwrap_or(s).trim();
    match last.rsplit_once('.') {
        Some((stem, ext)) => {
            !stem.is_empty()
                && (2..=5).contains(&ext.len())
                && ext.bytes().all(|b| b.is_ascii_alphanumeric())
        }
        None => false,
    }
}

#[derive(Default, Debug)]
struct Fields {
    from: Vec<String>,
    sent: Vec<String>,
    to: Vec<String>,
    cc: Vec<String>,
    subject: Vec<String>,
    attachments: Vec<String>,
}

impl Fields {
    fn slot(&mut self, l: Label) -> Option<&mut Vec<String>> {
        match l {
            Label::From => Some(&mut self.from),
            Label::Sent => Some(&mut self.sent),
            Label::To => Some(&mut self.to),
            Label::Cc | Label::Bcc => Some(&mut self.cc),
            Label::Subject => Some(&mut self.subject),
            Label::Attachments => Some(&mut self.attachments),
            Label::Other => None,
        }
    }
    fn set(&mut self, l: Label, v: &str) {
        if v.is_empty() {
            return;
        }
        if let Some(s) = self.slot(l) {
            s.push(v.to_string());
        }
    }
}

/// Assigns value lines to labels whose values were printed in a separate column.
fn assign(fields: &mut Fields, labels: &[Label], mut lines: Vec<String>) {
    if labels.is_empty() || lines.is_empty() {
        return;
    }
    let mut labels = labels.to_vec();
    if labels.len() == 1 && labels[0] == Label::From {
        // Leading OCR debris or body text: keep the line with an address, else the last.
        if let Some(pick) = lines.iter().rev().find(|l| has_address(l)).or(lines.last()) {
            fields.set(Label::From, pick);
        }
        return;
    }
    if labels.last() == Some(&Label::Attachments)
        && lines.len() >= labels.len()
        && lines.last().is_some_and(|l| looks_like_filename(l))
    {
        if let Some(a) = lines.pop() {
            fields.set(Label::Attachments, &a);
        }
        labels.pop();
    }
    let Some(&last) = labels.last() else { return };
    let absorber = if labels.contains(&Label::Subject) {
        Label::Subject
    } else {
        last
    };
    let mut extra = lines.len().saturating_sub(labels.len());
    let mut idx = 0;
    for (n, &l) in labels.iter().enumerate() {
        if idx >= lines.len() {
            break;
        }
        let mut take = vec![lines[idx].clone()];
        idx += 1;
        if is_recipient_label(l) {
            while extra > 0
                && idx < lines.len()
                && take
                    .last()
                    .is_some_and(|t| t.ends_with(';') || t.ends_with(','))
            {
                take.push(lines[idx].clone());
                idx += 1;
                extra -= 1;
            }
        }
        if l == absorber || n + 1 == labels.len() {
            while extra > 0 && idx < lines.len() {
                take.push(lines[idx].clone());
                idx += 1;
                extra -= 1;
            }
        }
        fields.set(l, &take.join(" "));
    }
}

/// Parses a header block whose first line (a `From:` label) is at `i`.
/// Returns the fields and the index of the first line after the block.
fn header_block(lines: &[Line], i: usize) -> (Fields, usize) {
    let mut f = Fields::default();
    let (_, first) = label(&lines[i].text).expect("caller checked");
    let limit = (i + 30).min(lines.len());
    if !first.is_empty() {
        // Inline form: "Label: value", with wrapped continuation lines.
        let mut cur = Label::From;
        let mut j = i;
        let mut seen_subject = false;
        let mut blanks = 0;
        let mut cont = 0;
        while j < limit {
            let t = &lines[j].text;
            if t.is_empty() {
                blanks += 1;
                if seen_subject || blanks >= 2 {
                    break;
                }
                j += 1;
                continue;
            }
            let after_blank = blanks > 0;
            blanks = 0;
            if let Some((l, v)) = label(t) {
                if l == Label::From && j != i {
                    break;
                }
                cur = l;
                cont = 0;
                seen_subject |= l == Label::Subject;
                f.set(l, &v);
            } else {
                // Wrapped values follow their label directly; after a blank line it is body text.
                if after_blank {
                    break;
                }
                cont += 1;
                if cont > 4 || cur == Label::Sent || cur == Label::Other {
                    break;
                }
                if let Some(s) = f.slot(cur) {
                    s.push(t.clone());
                }
            }
            j += 1;
        }
        // OCR shifted the Cc value onto the Subject line: "Cc:" empty, then
        // "Subject: A (X); B (Y)" followed by the real subject on its own line.
        if f.cc.is_empty() && f.subject.len() >= 2 && f.subject[0].contains(';') {
            let cc = f.subject.remove(0);
            f.cc.push(cc);
        }
        return (f, j);
    }
    // Column form: labels first, their values in a block below.
    let mut pending = Vec::new();
    let mut j = i;
    while j < limit {
        let t = &lines[j].text;
        if t.is_empty() {
            j += 1;
            continue;
        }
        match label(t) {
            Some((l, v)) if v.is_empty() => pending.push(l),
            Some((l, v)) => f.set(l, &v),
            None => break,
        }
        j += 1;
    }
    let mut values = Vec::new();
    while j < limit {
        let t = &lines[j].text;
        if t.is_empty() {
            if values.len() >= pending.len() {
                break;
            }
            j += 1;
            continue;
        }
        if let Some((l, v)) = label(t) {
            if l != Label::From && f.slot(l).is_some_and(|s| s.is_empty()) {
                f.set(l, &v);
                pending.retain(|p| *p != l);
                j += 1;
            }
            break;
        }
        values.push(t.clone());
        j += 1;
    }
    let date_pos = pending.iter().position(|l| *l == Label::Sent);
    let found = date_pos.and_then(|_| values.iter().position(|v| find_date(v).is_some()));
    match (date_pos, found) {
        (Some(dp), Some(k)) => {
            f.set(Label::Sent, &values[k]);
            let after = values.split_off(k + 1);
            values.pop();
            assign(&mut f, &pending[..dp], values);
            assign(&mut f, &pending[dp + 1..], after);
        }
        _ => {
            let rest: Vec<Label> = pending.into_iter().filter(|l| *l != Label::Sent).collect();
            assign(&mut f, &rest, values);
        }
    }
    (f, j)
}

/// Splits `Name <a@b> Date` into the sender and the date text, for Gmail message lines.
fn gmail_line(text: &str, next: Option<&str>) -> Option<(String, String)> {
    let close = text.find('>')?;
    let open = text[..close].rfind('<')?;
    if !text[open..close].contains('@') {
        return None;
    }
    let mut rest = text[close + 1..].trim().to_string();
    if let Some(n) = next
        && matches!(n.to_ascii_lowercase().as_str(), "am" | "pm")
    {
        rest = format!("{rest} {n}");
    }
    let found = find_date(&rest)?;
    if !rest[found.start..].to_ascii_lowercase().contains(" at ") && !rest.contains(':') {
        return None;
    }
    Some((clean(&text[..close + 1]), clean(&rest)))
}

fn is_count_line(t: &str) -> bool {
    let mut w = t.split_whitespace();
    matches!(
        (w.next(), w.next(), w.next()),
        (Some(n), Some("message" | "messages"), None) if n.bytes().all(|b| b.is_ascii_digit())
    )
}

fn finish(f: Fields, kind: Kind, page: usize) -> Option<Header> {
    let join = |v: &Vec<String>| clean(&v.join(" "));
    let from = join(&f.from);
    let date_text = join(&f.sent);
    let subject = join(&f.subject);
    let to = join(&f.to);
    if from.is_empty() || (date_text.is_empty() && subject.is_empty() && to.is_empty()) {
        return None;
    }
    let date = find_date(&date_text).map(|d| d.iso);
    Some(Header {
        kind,
        page,
        from,
        to,
        cc: join(&f.cc),
        subject,
        attachments: join(&f.attachments),
        date_text,
        date,
        thread_start: false,
    })
}

fn quote_marker(t: &str) -> bool {
    let l = t.to_ascii_lowercase();
    l.contains("original message") || l.contains("forwarded message") || l.ends_with("wrote:")
}

/// Finds every email header in the pages, in reading order.
pub fn find_headers(pages: &[Page]) -> Vec<Header> {
    let mut lines = Vec::new();
    for (p, page) in pages.iter().enumerate() {
        let mut nonblank = 0;
        let mut quoted_above = false;
        for raw in page.text.lines() {
            let text = clean(raw);
            let top = !text.is_empty() && nonblank < 6 && !quoted_above;
            if !text.is_empty() {
                nonblank += 1;
                quoted_above |=
                    quote_marker(&text) || matches!(label(&text), Some((Label::From, _)));
            }
            lines.push(Line { text, page: p, top });
        }
    }

    let mut out = Vec::new();
    let mut gmail_subject = String::new();
    let mut i = 0;
    while i < lines.len() {
        let t = &lines[i].text;
        // Outlook / forwarded header block.
        if matches!(label(t), Some((Label::From, _))) {
            let (f, next) = header_block(&lines, i);
            let kind = if lines[i].top {
                Kind::Message
            } else {
                Kind::Quoted
            };
            if let Some(h) = finish(f, kind, lines[i].page) {
                out.push(h);
                i = next.max(i + 1);
                continue;
            }
        }
        // "On <date>, <name> wrote:" (possibly wrapped onto the next line).
        if t.starts_with("On ") {
            let joined = match lines.get(i + 1) {
                Some(n) if !t.ends_with("wrote:") && n.text.ends_with("wrote:") => {
                    format!("{} {}", t, n.text)
                }
                _ => t.clone(),
            };
            if joined.ends_with("wrote:")
                && let Some(d) = find_date(&joined)
            {
                let who = joined[d.end..]
                    .trim_end_matches("wrote:")
                    .trim_matches(|c: char| c == ',' || c.is_whitespace());
                if !who.is_empty() {
                    out.push(Header {
                        kind: Kind::Quoted,
                        page: lines[i].page,
                        from: clean(who),
                        to: String::new(),
                        cc: String::new(),
                        subject: String::new(),
                        attachments: String::new(),
                        date_text: clean(&joined[d.start..d.end]),
                        date: Some(d.iso),
                        thread_start: false,
                    });
                }
            }
        }
        // Gmail printout: "Name <addr> Thu, Mar 19, 2026 at 6:16 PM" then "To:".
        let next = lines.get(i + 1).map(|l| l.text.as_str());
        if let Some((from, date_text)) = gmail_line(t, next) {
            let mut j = i + 1;
            if next.is_some_and(|n| matches!(n.to_ascii_lowercase().as_str(), "am" | "pm")) {
                j += 1;
            }
            let to_at = (j..(j + 2).min(lines.len()))
                .find(|&k| matches!(label(&lines[k].text), Some((Label::To, _))));
            if let Some(k) = to_at {
                // Thread title: the line above, or above an "N messages" line.
                let above: Vec<&str> = lines[i.saturating_sub(6)..i]
                    .iter()
                    .rev()
                    .map(|l| l.text.as_str())
                    .filter(|s| !s.is_empty())
                    .collect();
                let mut thread_start = false;
                let title = match above.as_slice() {
                    [count, title, ..] if is_count_line(count) => Some(*title),
                    [title, account, ..] if gmail_account(account) => Some(*title),
                    _ => None,
                };
                if let Some(title) = title {
                    gmail_subject = title.to_string();
                    thread_start = true;
                }
                let mut f = Fields::default();
                let mut cur = Label::To;
                let mut m = k;
                while m < lines.len() && m < k + 12 {
                    let lt = &lines[m].text;
                    if lt.is_empty() {
                        break;
                    }
                    match label(lt) {
                        Some((l @ (Label::To | Label::Cc | Label::Bcc), v)) => {
                            cur = l;
                            f.set(l, &v);
                        }
                        Some(_) => break,
                        None => {
                            if let Some(s) = f.slot(cur) {
                                s.push(lt.clone());
                            }
                        }
                    }
                    m += 1;
                }
                f.from.push(from);
                f.sent.push(date_text);
                f.subject.push(gmail_subject.clone());
                if let Some(mut h) = finish(f, Kind::Message, lines[i].page) {
                    h.thread_start = thread_start;
                    out.push(h);
                }
                i = m.max(i + 1);
                continue;
            }
        }
        i += 1;
    }
    out
}

/// The Gmail print account line: just `Name <addr>`.
fn gmail_account(t: &str) -> bool {
    t.ends_with('>')
        && t.contains('<')
        && t.contains('@')
        && label(t).is_none()
        && find_date(t).is_none()
}

/// Finds a Bates-style stamp (letters then at least 3 digits, e.g. `CITY_000123`)
/// on the last two non-empty lines of a page.
pub fn bates(text: &str) -> Option<String> {
    let tail: Vec<&str> = text
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .rev()
        .take(2)
        .collect();
    for line in tail {
        for tok in line.split_whitespace() {
            let letters = tok
                .bytes()
                .take_while(|b| b.is_ascii_uppercase() || *b == b'_' || *b == b'-')
                .count();
            let digits = &tok[letters..];
            if (1..=16).contains(&letters)
                && tok.as_bytes()[0].is_ascii_uppercase()
                && digits.len() >= 3
                && digits.bytes().all(|b| b.is_ascii_digit())
            {
                return Some(tok.to_string());
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pages(texts: &[&str]) -> Vec<Page> {
        texts
            .iter()
            .enumerate()
            .map(|(i, t)| Page {
                file: 0,
                number: i + 1,
                text: t.to_string(),
            })
            .collect()
    }

    #[test]
    fn outlook_inline_with_quoted_reply() {
        let p = pages(&[
            "Leger, Cheryl (BOS)\n\nFrom: Gabe Greschler <g@sfstandard.com>\nSent: Friday, March 6, 2026 5:28 PM\nTo: MayorSunshineRequests, MYR (MYR) <m@sfgov.org>;\n Other Person <o@x.org>\nCc: Burns, Sarah <s@dwt.com>\nSubject: PRA request March 6 2026\n\nHello,\nPlease send records.\n\nFrom: Susie Cagle <s@sfstandard.com>\nSent: Thursday, January 8, 2026 10:15 AM\nTo: MayorSunshineRequests <m@sfgov.org>\nSubject: Public records request re: PG&E outage\n\nbody\nCITY_000101",
        ]);
        let h = find_headers(&p);
        assert_eq!(h.len(), 2);
        assert_eq!(h[0].kind, Kind::Message);
        assert_eq!(h[0].from, "Gabe Greschler <g@sfstandard.com>");
        assert_eq!(h[0].date.as_deref(), Some("2026-03-06 17:28"));
        assert_eq!(
            h[0].to,
            "MayorSunshineRequests, MYR (MYR) <m@sfgov.org>; Other Person <o@x.org>"
        );
        assert_eq!(h[0].cc, "Burns, Sarah <s@dwt.com>");
        assert_eq!(h[0].subject, "PRA request March 6 2026");
        assert_eq!(h[1].kind, Kind::Quoted);
        assert_eq!(h[1].date.as_deref(), Some("2026-01-08 10:15"));
        assert_eq!(bates(&p[0].text).as_deref(), Some("CITY_000101"));
    }

    #[test]
    fn ocr_column_layout_with_junk_and_body_lines() {
        let p = pages(&[
            "Leger, Cheryl (BOS)\n\nFrom:\nSent:\nTo:\n\nCc:\nSubject:\n\nAttachments:\n\nDear SOTF,\nas a public communication\n Anonymoose ~ 0.. <arecordsrequestor@protonmail.com>\nTuesday, August 3, 2021 11 :04 PM\nSOTF, (BOS)\nBreed, Mayor London (MYR); Board of Supervisors, (BOS)\nSunshine Suspensions that SOTF Recommended be Terminated in June 2020 Harming\nPublic Access Right Now\nsig natu re.asc\n\nLast June, this Task Force",
        ]);
        let h = find_headers(&p);
        assert_eq!(h.len(), 1);
        let h = &h[0];
        assert_eq!(h.kind, Kind::Message);
        assert_eq!(
            h.from,
            "Anonymoose ~ 0.. <arecordsrequestor@protonmail.com>"
        );
        assert_eq!(h.date.as_deref(), Some("2021-08-03 23:04"));
        assert_eq!(h.to, "SOTF, (BOS)");
        assert_eq!(
            h.cc,
            "Breed, Mayor London (MYR); Board of Supervisors, (BOS)"
        );
        assert_eq!(
            h.subject,
            "Sunshine Suspensions that SOTF Recommended be Terminated in June 2020 Harming Public Access Right Now"
        );
        assert_eq!(h.attachments, "sig natu re.asc");
    }

    #[test]
    fn column_layout_with_inline_subject_after() {
        let p = pages(&[
            "From:\nSent:\nTo:\n I (BOS)\n Ahimsa Porter Sumchai MD <a@comcast.net>\nMonday, January 27, 2020 9:13 AM\nSOTF, (BOS)\nSubject: RE: UCSF Shipyard Review\n\nMayors office.\n\nOn January 27, 2020 at 9:07 AM \"SOTF, (BOS}\" <sotf@sfgov.org> wrote:\n\nWhich file?\nP1057",
        ]);
        let h = find_headers(&p);
        assert_eq!(h.len(), 2, "{h:#?}");
        assert_eq!(h[0].from, "Ahimsa Porter Sumchai MD <a@comcast.net>");
        assert_eq!(h[0].to, "SOTF, (BOS)");
        assert_eq!(h[0].subject, "RE: UCSF Shipyard Review");
        assert_eq!(h[0].date.as_deref(), Some("2020-01-27 09:13"));
        assert_eq!(h[1].kind, Kind::Quoted);
        assert_eq!(h[1].from, "\"SOTF, (BOS}\" <sotf@sfgov.org>");
        assert_eq!(h[1].date.as_deref(), Some("2020-01-27 09:07"));
        assert_eq!(bates(&p[0].text).as_deref(), Some("P1057"));
    }

    #[test]
    fn column_layout_with_date_label_last() {
        let p = pages(&[
            "From:\nTo:\nCc:\nSubject:\n\nDate:\n sfneighborhoods\nBruce Wolfe (Chair. SOTF. SF); SOTF. (BOS)\nCalvillo. Angela CBOS); Leger. Chervl (BOS)\nSOTF is a Legislative Body under The Brown Act;\nAdvisory Committees require Notification.\nTuesday, August 10, 2021 2:41:36 PM\n\nDear Chair",
        ]);
        let h = find_headers(&p);
        assert_eq!(h.len(), 1);
        assert_eq!(h[0].from, "sfneighborhoods");
        assert_eq!(h[0].to, "Bruce Wolfe (Chair. SOTF. SF); SOTF. (BOS)");
        assert_eq!(h[0].cc, "Calvillo. Angela CBOS); Leger. Chervl (BOS)");
        assert_eq!(
            h[0].subject,
            "SOTF is a Legislative Body under The Brown Act; Advisory Committees require Notification."
        );
        assert_eq!(h[0].date.as_deref(), Some("2021-08-10 14:41"));
    }

    #[test]
    fn ocr_trailing_sent_label_and_shifted_cc() {
        let p = pages(&[
            "Leger, Cheryl (BOS)\n\nFrom: Anonymoose ~ Q. <a@protonmail.com>\nWednesday, August 4, 2021 3:47 PM Sent:\nTo: SOTF, (BOS)\nCc:\nSubject: Boudin, Chesa (DAT); Campos, David (DAT)\nRegarding Signal as a Public Record Generally\nAttachments: Exhibits - Signal Records ABC.pdf; signature.asc\n\nDear SOTF,",
        ]);
        let h = find_headers(&p);
        assert_eq!(h.len(), 1);
        assert_eq!(h[0].date.as_deref(), Some("2021-08-04 15:47"));
        assert_eq!(h[0].cc, "Boudin, Chesa (DAT); Campos, David (DAT)");
        assert_eq!(
            h[0].subject,
            "Regarding Signal as a Public Record Generally"
        );
        assert_eq!(
            h[0].attachments,
            "Exhibits - Signal Records ABC.pdf; signature.asc"
        );
    }

    #[test]
    fn gmail_thread_with_forward() {
        let p = pages(&[
            "Gabe Greschler <g@sfstandard.com>\n\nFwd: Public records request R. 255\n\n2 messages\n\nSusie Cagle <s@sfstandard.com> Wed, Jan 21, 2026 at 9:54 AM\nTo: Gabe Greschler <g@sfstandard.com>, Han Li\n<han@sfstandard.com>\n\n---------- Forwarded message ---------\nFrom: MayorSunshineRequests, MYR (MYR) <m@sfgov.org >\nDate: Tue, Jan 20, 2026 at 6:01 PM\nSubject: RE: Public records request R. 255\nTo: Susie Cagle <s@sfstandard.com >\n\nInitial request\n\nMayorSunshineRequests, MYR (MYR) <m@sfgov.org> Thu, Mar 19, 2026 at 6:16\nPM\nTo: Gabe Greschler <g@sfstandard.com>\nCc: \"Burns, Sarah\" <s@dwt.com>\n\nDear Gabe,",
        ]);
        let h = find_headers(&p);
        assert_eq!(h.len(), 3, "{h:#?}");
        assert_eq!(h[0].kind, Kind::Message);
        assert!(h[0].thread_start);
        assert_eq!(h[0].from, "Susie Cagle <s@sfstandard.com>");
        assert_eq!(h[0].subject, "Fwd: Public records request R. 255");
        assert_eq!(
            h[0].to,
            "Gabe Greschler <g@sfstandard.com>, Han Li <han@sfstandard.com>"
        );
        assert_eq!(h[0].date.as_deref(), Some("2026-01-21 09:54"));
        assert_eq!(h[1].kind, Kind::Quoted);
        assert_eq!(h[1].subject, "RE: Public records request R. 255");
        assert_eq!(h[1].date.as_deref(), Some("2026-01-20 18:01"));
        assert_eq!(h[2].kind, Kind::Message);
        assert!(!h[2].thread_start);
        assert_eq!(h[2].subject, "Fwd: Public records request R. 255");
        assert_eq!(h[2].date.as_deref(), Some("2026-03-19 18:16"));
        assert_eq!(h[2].cc, "\"Burns, Sarah\" <s@dwt.com>");
    }

    #[test]
    fn attachments_only_column_does_not_panic() {
        let p = pages(&[
            "From: A <a@b.org>\nSent: 1/2/2026 3:04 PM\nSubject: x\n\nFrom:\nAttachments:\nfile.pdf\n",
        ]);
        let h = find_headers(&p);
        assert_eq!(h.len(), 1);
    }

    #[test]
    fn body_after_blank_line_is_not_a_recipient() {
        let p = pages(&[
            "From: A <a@x.org>\nSent: Monday, March 2, 2026 9:00 AM\nTo: B <b@x.org>\n\nHello there\nline two\n",
        ]);
        let h = find_headers(&p);
        assert_eq!(h.len(), 1);
        assert_eq!(h[0].to, "B <b@x.org>");
    }

    #[test]
    fn plain_text_mentions_are_not_headers() {
        let p = pages(&[
            "Minutes\nThe letter from: the mayor was read.\nFrom: the desk of the clerk\n\nOn the motion, members voted.",
        ]);
        assert!(find_headers(&p).is_empty());
        assert_eq!(bates("Item 7 - Page 4 of 102"), None);
    }
}
