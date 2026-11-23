//! Converts filter lists and reports how many WebKit rules they give:
//! `cargo run -p sail-core --example convert --release -- list.txt …`
fn main() {
    for path in std::env::args().skip(1) {
        let text = std::fs::read_to_string(&path).expect("readable list");
        let start = std::time::Instant::now();
        let lists = sail_core::adblock::to_webkit_rules(&text);
        let rules: usize = lists.iter().map(|list| list.matches("\"trigger\"").count()).sum();
        let bytes: usize = lists.iter().map(String::len).sum();
        println!("{path}: {rules} rules in {} lists, {} KB, {:?}", lists.len(), bytes / 1024, start.elapsed());
    }
}
