//! What Sail remembers for each site, shared by every window and written
//! to `sites.json`: the zoom and the permissions answered once and for all.

use gpui::{App, BorrowAppContext, Global};
use sail_core::sites::{Permission, Sites, site_of};

use crate::paths;

pub struct SiteStore(pub Sites);

impl Global for SiteStore {}

fn path() -> std::path::PathBuf {
    paths::data_dir().join("sites.json")
}

pub fn init(cx: &mut App) {
    let text = std::fs::read_to_string(path()).unwrap_or_default();
    cx.set_global(SiteStore(Sites::from_json(&text)));
}

/// Changes the list and writes it down; windows observing it follow.
pub fn update(cx: &mut App, change: impl FnOnce(&mut Sites)) {
    cx.update_global::<SiteStore, _>(|store, _| {
        change(&mut store.0);
        if let Err(error) = paths::write_atomically(&path(), store.0.to_json().as_bytes()) {
            eprintln!("sail: the sites could not be saved: {error}");
        }
    });
}

/// The zoom of the page at `url`.
pub fn zoom_for(cx: &App, url: &str) -> f64 {
    site_of(url).map_or(1.0, |site| cx.global::<SiteStore>().0.zoom(&site))
}

pub fn permission(cx: &App, site: &str, permission: Permission) -> Option<bool> {
    cx.global::<SiteStore>().0.permission(site, permission)
}
