//! The extensions on Windows. WebView2 loads them from a folder
//! (`AddBrowserExtension`), but has no buttons nor popups of its own and
//! does not see Sail's tabs: Sail makes those (phase 6 of
//! `docs/PIANO-WINDOWS.md`). Until then no extension loads, and the
//! settings say so.

use std::ffi::c_void;
use std::path::{Path, PathBuf};
use std::ptr::NonNull;

use sail_core::TabId;

pub use sail_web::extensions::{Action, Asked, Extension, Reply, Request};

use crate::{Sink, WebView};

/// A window, as the extensions know it.
pub type WindowId = u64;

/// What a window tells the extensions about one of its tabs.
pub struct TabInfo<'a> {
    pub id: TabId,
    pub url: &'a str,
    pub title: &'a str,
    pub loading: bool,
    /// A favorite: always there, at the top.
    pub pinned: bool,
    pub audible: bool,
    /// `None` while the tab sleeps.
    pub web: Option<&'a WebView>,
}

/// What a window tells the extensions about itself.
pub struct WindowInfo<'a> {
    pub id: WindowId,
    /// The window's own native window.
    pub host: NonNull<c_void>,
    /// The window is the one in front, with the keyboard.
    pub focused: bool,
    /// Every tab, in the sidebar's order: favorites, then each space.
    pub tabs: Vec<TabInfo<'a>>,
    pub active: Option<TabId>,
    /// Where the window's requests go.
    pub sink: Sink,
}

const NOT_YET: &str = "Le estensioni su Windows arrivano con la fase 6.";

/// Whether this Windows can load extensions at all.
pub fn supported() -> bool {
    false
}

/// What an extension was allowed after it was installed.
pub fn granted(_id: &str) -> Vec<String> {
    Vec::new()
}

/// Takes back one of those.
pub fn revoke(_id: &str, _line: &str) {}

/// Whether an extension may read every site.
pub fn has_all_sites(_id: &str) -> bool {
    false
}

pub fn set_all_sites(_id: &str, _allowed: bool) {}

/// Whether an address is one of an extension's pages.
pub fn serves(url: &str) -> bool {
    url.starts_with("chrome-extension://")
}

/// Calls `callback` when an extension changes its buttons.
pub fn on_change(_callback: impl Fn() + 'static) {}

/// Loads the extension in `dir`.
pub fn load(_dir: &Path, _id: &str, done: impl FnOnce(Result<Extension, String>) + 'static) {
    done(Err(NOT_YET.into()));
}

pub fn unload(_id: &str) {}

/// Why an extension does not work, if Sail knows.
pub fn warning(_id: &str) -> Option<String> {
    None
}

/// Opens an extension's page of settings.
pub fn open_options(_id: &str, _host: Option<NonNull<c_void>>) {}

/// The extensions' buttons for a tab.
pub fn actions(_tab: Option<TabId>) -> Vec<Action> {
    Vec::new()
}

/// A click on an extension's button.
pub fn perform_action(_extension: &str, _tab: Option<TabId>, _host: NonNull<c_void>, _rect: [f64; 4], _beside: bool) {}

/// Where Sail keeps its data, for the apps registered with it.
pub fn set_native_folder(_folder: PathBuf) {}

/// A window says what it contains.
pub fn sync_window(_info: WindowInfo) {}

/// A window closed.
pub fn window_closed(_id: WindowId) {}
