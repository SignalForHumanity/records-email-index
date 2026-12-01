//! Command-line use of the same indexer: prints the CSV index for the given PDF or .txt files.
//! Usage: cargo run --release --example index -- response.pdf [more.pdf ...] > index.csv
fn main() {
    let files: Vec<String> = std::env::args().skip(1).collect();
    if files.is_empty() {
        eprintln!("usage: index FILE.pdf|FILE.txt ...");
        std::process::exit(2);
    }
    let mut names = Vec::new();
    let mut texts = Vec::new();
    for f in &files {
        let bytes = std::fs::read(f).unwrap_or_else(|e| panic!("{f}: {e}"));
        let text = if f.to_ascii_lowercase().ends_with(".pdf") {
            records_email_index::pdf_text(&bytes).unwrap_or_else(|e| panic!("{f}: {e}"))
        } else {
            String::from_utf8_lossy(&bytes).into_owned()
        };
        names.push(f.clone());
        texts.push(text);
    }
    let inputs: Vec<records_email_index::report::Input> = names
        .into_iter()
        .zip(texts)
        .map(|(name, t)| records_email_index::report::Input {
            name,
            pages: records_email_index::split_pages(&t),
        })
        .collect();
    let rep = records_email_index::report::build(&inputs);
    print!("{}", records_email_index::report::csv(&rep));
}
