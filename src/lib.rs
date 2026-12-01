//! Index printed emails in public-records PDFs: one row per email with date, sender,
//! recipients, subject and page. Logic is plain Rust; the `wasm_bindgen` layer is thin.

pub mod dates;
pub mod parse;
pub mod report;

use wasm_bindgen::prelude::*;

/// Page separator used between pages of extracted text (form feed).
pub const PAGE_BREAK: char = '\u{000C}';

/// Extracts the text of each page of a PDF, pages joined by form feeds.
pub fn pdf_text(bytes: &[u8]) -> Result<String, String> {
    if !bytes.starts_with(b"%PDF")
        && !bytes[..bytes.len().min(1024)]
            .windows(4)
            .any(|w| w == b"%PDF")
    {
        return Err("This file does not look like a PDF.".into());
    }
    let pages = pdf_extract::extract_text_from_mem_by_pages(bytes)
        .map_err(|e| format!("Could not read this PDF: {e}"))?;
    Ok(pages.join(&PAGE_BREAK.to_string()))
}

/// Splits text into pages at form feeds.
pub fn split_pages(text: &str) -> Vec<String> {
    text.split(PAGE_BREAK).map(str::to_string).collect()
}

/// Builds the report JSON from file names and their page texts (form-feed separated).
pub fn report_json(names: &[String], texts: &[String]) -> String {
    let inputs: Vec<report::Input> = names
        .iter()
        .zip(texts)
        .map(|(n, t)| report::Input {
            name: n.clone(),
            pages: split_pages(t),
        })
        .collect();
    report::json(&report::build(&inputs))
}

/// Browser entry: PDF bytes in, page texts (form-feed separated) out.
#[wasm_bindgen]
pub fn extract_pdf_text(bytes: &[u8]) -> Result<String, String> {
    pdf_text(bytes)
}

/// Browser entry: file names and page texts in, report JSON (including CSV) out.
#[wasm_bindgen]
pub fn build_report(names: Vec<String>, texts: Vec<String>) -> String {
    report_json(&names, &texts)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_non_pdf() {
        assert!(pdf_text(b"hello").is_err());
    }

    #[test]
    fn text_input_round_trip() {
        let t =
            "From: A <a@b.org>\nSent: 1/2/2026 3:04 PM\nTo: C\nSubject: Hi\n\nx\u{000C}page two";
        let j = report_json(&["a.txt".into()], &[t.into()]);
        assert!(j.contains("\"pages\":2"));
        assert!(j.contains("2026-01-02 15:04"));
    }
}
