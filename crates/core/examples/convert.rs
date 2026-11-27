//! Converts filter lists and reports how many WebKit rules they give:
//! `cargo run -p sail-core --example convert --release -- easylist.txt …`
//! A file named after one of Sail's lists (`fanboy-annoyance.txt`) is
//! converted as that list; any other as an ad list.
use sail_core::adblock::{FILTER_SOURCES, to_webkit_rules};

fn main() {
    for path in std::env::args().skip(1) {
        let text = std::fs::read_to_string(&path).expect("readable list");
        let stem = std::path::Path::new(&path).file_stem().and_then(|stem| stem.to_str()).unwrap_or_default();
        let source = FILTER_SOURCES.iter().find(|source| source.name == stem).unwrap_or(&FILTER_SOURCES[0]);
        let start = std::time::Instant::now();
        let lists = to_webkit_rules(source, &text);
        let rules: usize = lists.iter().map(|list| list.matches("\"trigger\"").count()).sum();
        let hiding: usize = lists.iter().map(|list| list.matches("css-display-none").count()).sum();
        let bytes: usize = lists.iter().map(String::len).sum();
        println!(
            "{path}: {rules} rules ({hiding} hiding) in {} lists, {} KB, {:?}",
            lists.len(),
            bytes / 1024,
            start.elapsed()
        );
    }
}
