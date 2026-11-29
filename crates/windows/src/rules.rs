//! The adblock's rules on Windows. WebView2 has no content blockers like
//! WebKit's: each filter list becomes Brave's engine (`sail_core::adblock::
//! Blocker`), built away from the window, kept on disk as bytes so the next
//! start blocks from the first page, and asked about each request the pages
//! make (`page.rs`, `WebResourceRequested`).

use std::fmt;
use std::path::PathBuf;
use std::rc::Rc;

use sail_core::adblock::{Blocker, FilterSource};

/// A filter list's engine, ready for the pages.
#[derive(Clone)]
pub struct RuleList(pub(crate) Rc<Blocker>);

impl fmt::Debug for RuleList {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("RuleList")
    }
}

/// What a filter list becomes before it is loaded: its engine, as bytes.
pub type RuleSource = Vec<u8>;

/// A filter list made ready to load (away from the window: building the
/// engine takes a moment).
pub fn prepare_rules(source: &FilterSource, list: &str) -> Vec<RuleSource> {
    vec![sail_core::adblock::engine_bytes(source, list)]
}

/// Where the engines are kept: `adblock` in Sail's data, beside the lists.
fn file(identifier: &str) -> PathBuf {
    let data = match std::env::var_os("SAIL_DATA_DIR") {
        Some(dir) => PathBuf::from(dir),
        None => crate::files::data_home().join("Sail"),
    };
    let name: String = identifier.chars().filter(|c| c.is_ascii_alphanumeric() || *c == '-').collect();
    data.join("adblock").join(format!("{name}.engine"))
}

/// Loads a list's engine under `identifier`, and keeps its bytes for the
/// next start.
pub fn compile_rules(identifier: &str, bytes: &RuleSource, done: impl FnOnce(Result<RuleList, String>) + 'static) {
    let Some(blocker) = Blocker::from_bytes(bytes) else {
        done(Err("il motore dell'adblock non si carica".into()));
        return;
    };
    let path = file(identifier);
    if let Some(folder) = path.parent() {
        let _ = std::fs::create_dir_all(folder);
    }
    let _ = std::fs::write(&path, bytes);
    done(Ok(RuleList(Rc::new(blocker))));
}

/// A list loaded before, if its engine is still on disk.
pub fn look_up_rules(identifier: &str, done: impl FnOnce(Option<RuleList>) + 'static) {
    let list = std::fs::read(file(identifier)).ok().and_then(|bytes| Blocker::from_bytes(&bytes)).map(|blocker| RuleList(Rc::new(blocker)));
    done(list);
}

/// Forgets a list's engine.
pub fn remove_rules(identifier: &str) {
    let _ = std::fs::remove_file(file(identifier));
}
