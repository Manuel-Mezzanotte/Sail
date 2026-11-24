//! The tabs nobody opened for a while, out of the sidebar but not lost:
//! the command bar lists them («Schede archiviate») and reopens them. Kept
//! in `archive.json`, the latest first.

use gpui::{App, Global};
use serde::{Deserialize, Serialize};

use crate::paths;

/// How many archived tabs are kept.
const KEPT: usize = 300;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Archived {
    pub url: String,
    pub title: String,
    /// When it was archived, in seconds since 1970.
    pub at: i64,
}

#[derive(Default)]
pub struct Archive(pub Vec<Archived>);

impl Global for Archive {}

fn path() -> std::path::PathBuf {
    paths::data_dir().join("archive.json")
}

pub fn init(cx: &mut App) {
    let tabs: Vec<Archived> = std::fs::read(path())
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default();
    cx.set_global(Archive(tabs));
}

pub fn add(url: &str, title: &str, cx: &mut App) {
    let archive = &mut cx.global_mut::<Archive>().0;
    archive.retain(|tab| tab.url != url);
    archive.insert(0, Archived { url: url.into(), title: title.into(), at: crate::services::now_seconds() });
    archive.truncate(KEPT);
    save(cx);
}

/// Takes a tab out of the archive, as it opens again.
pub fn remove(url: &str, cx: &mut App) {
    cx.global_mut::<Archive>().0.retain(|tab| tab.url != url);
    save(cx);
}

fn save(cx: &App) {
    if let Ok(bytes) = serde_json::to_vec_pretty(&cx.global::<Archive>().0) {
        let _ = paths::write_atomically(&path(), &bytes);
    }
}
