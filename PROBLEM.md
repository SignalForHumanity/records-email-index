---
slug: records-email-index
title: Web page that turns a public-records PDF of printed emails into a sortable index of every message (date, from, to, subject, page)
verdict: build
---

## Problem

When residents, advocates and small newsrooms ask a city, county, school
board or state agency for emails under a public-records law, the answer
usually arrives as one long PDF: hundreds or thousands of pages of emails
printed from Outlook or Gmail, one after another, often with Bates stamps
and sometimes run through OCR. Nothing in the file says where one email
ends and the next begins, who wrote what when, or which messages repeat
inside every reply chain.

Guides for requesters tell people to fix this by hand:

- Freedom to Read Project, "After the Records Arrive" (Feb 2026,
  https://www.freedomtoreadproject.org/after_the_records_arrive_turning_public_information_into_power):
  "Once the documents arrive (sometimes hundreds or even thousands of pages)
  many advocates feel overwhelmed … A spreadsheet that logs document titles,
  dates, authors, subject matter … you should be able to cite not only the
  content of a document but also its date and page number."
- Benefits Tech Advocacy Hub, "Public Records Request Guide"
  (https://www.btah.org/resources/public-records-request-guide.html):
  keep a spreadsheet of the productions ("1/25/20 email between Person A and
  Person B stating concerns …").
- Legal practice calls the same problem "unitizing" a combined PDF
  production: "if you locate one email at page 502 within a 1000+ page PDF,
  you can't tag or utilize that document as a standalone document"
  (https://natlawreview.com/article/fight-your-right-to-get-usable-data-discovery).

Typing that index by hand takes hours per hundred pages, and it is where
people give up.

## Who benefits

Community advocates (library and school-board watchdogs, tenant groups,
benefits-tech advocates), volunteer local reporters and student
journalists, and small newsrooms without e-discovery software. They would
find it through the requester guides above, MuckRock and FOI coalition
newsletters, and journalism trainings. They open one web page on any
computer or phone, choose the PDF, and get a table and a CSV. Nothing is
installed and nothing is uploaded, which matters because these files hold
other people's names and addresses.

## Existing solutions

- **DocumentCloud** (https://www.documentcloud.org): search, notes and
  add-ons, but uploading needs a verified newsroom account; a whole PDF is
  one document, and no add-on splits emails or builds a sender/date index.
- **ICIJ Datashare** (https://datashare.icij.org): free local search
  engine. It needs a Java or Docker install and treats a PDF as one
  document. It reads real .eml/.pst files, but not printed email PDFs, as
  separate messages.
- **Google Pinpoint**: search and entities across uploaded files. It needs
  a Google account and uploads the records to Google, and gives no
  per-message index.
- **E-discovery platforms** (Logikcull, Everlaw, GoldFynch, JustFOIA): they
  do unitize, but they are paid and sold to agencies and law firms.
- **PDF splitters** (PDFsam, Stirling-PDF): split by page counts or
  bookmarks, not by email header, and they extract no metadata.
- **GitHub**: kiranw/FOIA_doc_review parses agency review logs (a different
  layout). Searches for email-PDF indexing found nothing else. crates.io has
  PDF text extractors (`pdf-extract`), but nothing for this task.
- **Hand-typed spreadsheet**: what the guides recommend now.

## Why build anything

None of the free options produce what the guides ask for: one row per
email, with date, sender, recipients, subject and page number. The tools
that do it cost money and are sold to the agencies on the other side of the
request. The free search tools either need verification, an install or an
upload of sensitive records to a third party.

## Smallest useful intervention

One static page (Rust compiled to WebAssembly) that:

- reads one or more text PDFs (or .txt files) locally;
- finds every email header block in the Outlook "From/Sent/To/Subject"
  layout (including OCR output that splits labels and values into
  columns), Gmail's printed-thread layout, forwarded blocks and
  "On … wrote:" lines;
- marks each as a message that starts on the page or as an earlier message
  quoted inside a reply, and flags repeats of the same message;
- picks up Bates stamps at the foot of pages;
- shows a sortable table, sender and month counts, and a CSV download
  (with spreadsheet-formula injection escaped);
- warns when pages have no text and need OCR first.

## Success criterion

- On fixtures built from real layouts seen in published San Francisco
  Sunshine Ordinance Task Force packets (Outlook inline, Outlook split
  columns after OCR, Gmail print, forwarded and "wrote:" lines), unit
  tests recover the expected date, sender, subject and page for every
  message.
- Dates in the common forms (long Outlook, Gmail "at", numeric, RFC 2822)
  normalize to sortable ISO form.
- A 100-page real packet is indexed in the browser in a few seconds, and
  the index is ready to paste into a spreadsheet.

## Maintenance

No server and no API: GitHub Pages hosts it for free. What can break it is
new print layouts (a new Outlook or Gmail print style) and PDFs that the
`pdf-extract` crate cannot read. Both show up as missed rows, not wrong
answers, and the parser is plain heuristics with tests, so a new layout
means a fixture plus a few lines of code. It cannot do OCR. Scanned pages
must be OCR'd first (OCRmyPDF, Acrobat, macOS Preview), and the page says
so.

## Decision

Build. The need is written into the guides people follow after a records
request: "keep a spreadsheet of dates, authors and page numbers". The tools
that do this automatically are paid e-discovery products, and the free ones
either do not split printed emails or need verification, an install or an
upload. A local, single-page indexer is small, cheap to keep running, and
fits the theme's records-request part directly.

## Also considered

- records-request-deadline-calculator (due dates under each state's public records law): FI360, Realizer, GovGuard, foiatracker-app and CivicRecordsOnline already publish free calculators and tables.
- sunshine-list-raise-compare (year-over-year raises per employer from Ontario's Sunshine List, r/localgovernment 1xlup3n): sunshinelist.ca, sunshinelister.ca, ontariosunshinelist.ca and others already show raises across years and employers.
- petition-signature-precheck (check ballot-petition signers against the voter file): commercial checkers are plentiful (Petition Checker, Petition Validator, CIVIKONG), lakshbhasin/VoterValidation exists, and it means handling voter files of identifiable people.
- council-vote-history-lookup (how did the council vote on X, r/localgovernment 1vm1uo9): VoteWatching, GavelMinutes, Civic Band, Councilmatic and many AI meeting summarizers already cover it.
- google-civic-representatives-replacement (elected officials by address after Google turned the endpoint off in April 2025): Cicero, BallotReady, Who Represents Me, Open States and RevAddress already replace it.
