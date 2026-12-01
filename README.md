# Records email index

**Open the page: https://signalforhumanity.github.io/records-email-index/**

When you ask a city, county, school board or state agency for emails under a
public-records law, the answer often comes back as one long PDF: hundreds of
printed emails one after another, with nothing to say where each one starts,
who wrote it or when. Records-request guides tell advocates to build an index
spreadsheet by hand, with date, author, subject and page for every document. This page builds
that index for you.

Choose the PDF (or several). You get:

- one row per email: **date, from, to, cc, subject, attachments, PDF page**
  and the **Bates stamp** printed at the foot of the page, if there is one;
- earlier emails **quoted inside replies and forwards**, marked as such (often
  the only copy you receive);
- **repeats** (the same sender and minute appearing again in later reply
  chains) flagged, so counts are not inflated. When an email is printed on its
  own and also quoted elsewhere, the printed one is kept and the quoted copies
  are marked as repeats;
- who wrote the most, and emails per month;
- a **CSV download** that opens in Excel, LibreOffice or Google Sheets;
- a warning when pages have no text (scanned images that need OCR).

**Your files never leave your device.** Everything runs in your browser, in
WebAssembly compiled from the Rust code here. There is no server, account,
upload, tracking or analytics. After the page has loaded once, it also works
offline.

Why this exists, and what else was considered: [PROBLEM.md](PROBLEM.md).

## Who it is for

Residents, advocates, volunteer and student reporters, and small newsrooms
who receive email productions and do not have the e-discovery software the
agencies use. You need no installation and no technical skills, and it works
on a phone.

## Usage

1. Open the page and choose one or more PDF files (or drop them on the box).
2. Read the summary, then use the table: search by name, address or subject,
   click a heading to sort, and switch quoted emails and repeats on or off.
3. Click **Download CSV** and keep the spreadsheet next to the PDF. Each row
   gives the page, so you can check the original before quoting it.

CSV columns: `id, kind (email|quoted), document, file, page, document_pages,
bates, date (YYYY-MM-DD HH:MM), date_as_printed, from, to, cc, subject,
attachments, duplicate_of, sender_key`. Cells that start with `= + - @` get
a leading `'` so spreadsheets do not run them as formulas.

### Command line

The same code runs from a terminal:

```sh
cargo run --release --example index -- response.pdf [more.pdf notes.txt] > index.csv
```

`.txt` input is read as text, with form-feed characters separating pages.
That is the output of `pdftotext` and most OCR tools.

## What it recognizes

- Outlook and Exchange print headers (`From:`, `Sent:`/`Date:`, `To:`, `Cc:`,
  `Subject:`, `Attachments:`), including the OCR'd form where the labels sit
  in one column and the values come out as a separate block below.
- Gmail's printed threads (`Name <address>  Thu, Mar 19, 2026 at 6:16 PM`,
  then `To:`), using the thread title as the subject.
- Forwarded and `-----Original Message-----` blocks, and `On <date>, <name>
  wrote:` lines.
- Dates in long Outlook form, Gmail's "at" form, US numeric (`1/27/2020 9:13 AM`,
  read as month/day, so day-first dates such as `03/02/2026` meaning 3 February are misread),
  ISO and RFC 2822, tolerating OCR noise such as `11 :04 PM` or `17th`.
- Bates-style stamps (`CITY_000123`, `P1057`) on the last two lines of a page.

An **email** row is a header at the top of a page (or a message in a printed
Gmail thread) and starts a new "document". A **quoted** row is a header
further down a page, inside another email.

## Limitations

- **No OCR.** Pages that are pictures (scans, or redactions flattened into
  images) have no text to read. Run OCR first, for example with the free
  [OCRmyPDF](https://ocrmypdf.readthedocs.io/), "Recognize Text" in Adobe
  Acrobat, or a scanner app, and then open the new file.
- Rows come from heuristics, not from the original messages. OCR errors and
  unusual layouts can put a value in the wrong column, miss a header or merge
  two. The page number is there so you can check every row against the
  original.
- Repeats are matched on sender and minute only. Two different emails from
  the same person in the same minute would be merged in the counts (both rows
  stay in the table). Headers whose date has no time (for example `On 3/2/26,
  Bob wrote:`) are never marked as repeats.
- It does not read `.msg`, `.pst` or `.mbox` files. If you received those,
  a mail program or [ICIJ Datashare](https://datashare.icij.org/) reads them
  directly.
- Very large PDFs (thousands of pages) can take a minute or more on a phone.
  If the PDF reader fails on a file, reload the page and try "Print to PDF"
  on that file first.
- It does not give legal advice about records law, exemptions or deadlines.

## Data

There are no data sources. The page works only on files you choose. The
parsing rules were developed against public San Francisco Sunshine Ordinance
Task Force agenda packets, which include printed and OCR'd email chains. The
test fixtures reproduce those layouts with made-up content.

## Building

```sh
cargo test                 # unit tests, no network
/forge/web-build.sh        # or: cargo build --lib --release --target wasm32-unknown-unknown
                           #     wasm-bindgen --target web --out-dir docs/pkg target/wasm32-unknown-unknown/release/records_email_index.wasm
                           #     cp -R web/. docs/
```

The page source is in `web/`. `docs/` is generated from it for GitHub Pages.
PDF text comes from the [`pdf-extract`](https://crates.io/crates/pdf-extract)
crate. The rest is plain Rust in `src/`: `dates.rs` (date reading),
`parse.rs` (header finding) and `report.rs` (rows, repeats, CSV).

Source: https://github.com/SignalForHumanity/records-email-index

## License

MIT OR Apache-2.0, at your option.
