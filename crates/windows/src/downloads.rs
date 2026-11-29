//! Downloads on Windows. WebView2 decides that a response becomes a
//! download and tells Sail (`DownloadStarting`); Sail's own list of
//! downloads comes with phase 5 of `docs/PIANO-WINDOWS.md`. Until then
//! WebView2 downloads by itself, into the folder below.

use std::cell::RefCell;
use std::fmt;
use std::path::PathBuf;

thread_local! {
    static FOLDER: RefCell<Option<PathBuf>> = const { RefCell::new(None) };
    static ASK_WHERE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// A download Sail follows.
#[derive(Clone)]
pub struct Download {
    pub id: u64,
}

impl Download {
    /// Bytes received and expected (`-1` when unknown).
    pub fn progress(&self) -> (i64, i64) {
        (0, -1)
    }

    pub fn cancel(&self) {}

    /// Pauses it; `done` gets what is needed to go on, if anything.
    pub fn pause(&self, done: impl FnOnce(Option<Vec<u8>>) + 'static) {
        done(None);
    }
}

impl fmt::Debug for Download {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.debug_struct("Download").field("id", &self.id).finish()
    }
}

impl PartialEq for Download {
    fn eq(&self, other: &Self) -> bool {
        self.id == other.id
    }
}

/// Where downloads go: the folder chosen in the settings, if it still
/// exists, or the user's `Download` folder.
pub fn downloads_dir() -> PathBuf {
    FOLDER
        .with_borrow(|folder| folder.clone())
        .filter(|folder| folder.is_dir())
        .unwrap_or_else(|| std::env::var_os("USERPROFILE").map(PathBuf::from).unwrap_or_default().join("Downloads"))
}

/// Whether to ask where to save each download.
pub fn set_ask_where(ask: bool) {
    ASK_WHERE.with(|kept| kept.set(ask));
}

/// The folder chosen in the settings, or `None` for the usual one.
pub fn set_download_folder(folder: Option<PathBuf>) {
    FOLDER.with_borrow_mut(|kept| *kept = folder);
}
