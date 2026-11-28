//! The bookmarks: pages kept to come back to, in folders, apart from the
//! favorites (the tabs pinned at the top of the sidebar). Shared by every
//! window and kept in `bookmarks.json`.

use gpui::{App, Global};
use serde::{Deserialize, Serialize};

use crate::paths;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Bookmark {
    pub id: u64,
    pub url: String,
    pub title: String,
    /// The folder it is in; none at the top.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub folder: Option<String>,
    /// When it was kept, in seconds since 1970.
    #[serde(default)]
    pub added: i64,
}

#[derive(Default, Serialize, Deserialize)]
pub struct Bookmarks {
    next_id: u64,
    list: Vec<Bookmark>,
    /// The folders, in their order, even while empty.
    #[serde(default)]
    folders: Vec<String>,
}

impl Global for Bookmarks {}

fn path() -> std::path::PathBuf {
    paths::data_dir().join("bookmarks.json")
}

pub fn init(cx: &mut App) {
    let bookmarks: Bookmarks = std::fs::read(path())
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default();
    cx.set_global(bookmarks);
}

/// Writes them down and redraws the windows.
fn changed(cx: &mut App) {
    if let Ok(bytes) = serde_json::to_vec_pretty(cx.global::<Bookmarks>()) {
        let _ = paths::write_atomically(&path(), &bytes);
    }
    cx.refresh_windows();
}

/// The same page, with or without the last slash.
fn same_page(a: &str, b: &str) -> bool {
    a.trim_end_matches('/') == b.trim_end_matches('/')
}

pub fn all(cx: &App) -> Vec<Bookmark> {
    cx.global::<Bookmarks>().list.clone()
}

/// The folders: those made, and those the bookmarks name.
pub fn folders(cx: &App) -> Vec<String> {
    let bookmarks = cx.global::<Bookmarks>();
    let mut folders = bookmarks.folders.clone();
    for folder in bookmarks.list.iter().filter_map(|bookmark| bookmark.folder.as_ref()) {
        if !folders.contains(folder) {
            folders.push(folder.clone());
        }
    }
    folders
}

pub fn find(url: &str, cx: &App) -> Option<Bookmark> {
    cx.global::<Bookmarks>().list.iter().find(|bookmark| same_page(&bookmark.url, url)).cloned()
}

pub fn get(id: u64, cx: &App) -> Option<Bookmark> {
    cx.global::<Bookmarks>().list.iter().find(|bookmark| bookmark.id == id).cloned()
}

/// Keeps a page, if it is not kept already.
pub fn add(url: &str, title: &str, cx: &mut App) {
    if find(url, cx).is_some() {
        return;
    }
    let bookmarks = cx.global_mut::<Bookmarks>();
    bookmarks.next_id += 1;
    let title = if title.trim().is_empty() { url.to_string() } else { title.trim().to_string() };
    bookmarks.list.push(Bookmark {
        id: bookmarks.next_id,
        url: url.to_string(),
        title,
        folder: None,
        added: crate::services::now_seconds(),
    });
    changed(cx);
}

/// Keeps the page, or lets it go if it was kept: whether it is kept now.
pub fn toggle(url: &str, title: &str, cx: &mut App) -> bool {
    match find(url, cx) {
        Some(bookmark) => {
            remove(bookmark.id, cx);
            false
        }
        None => {
            add(url, title, cx);
            true
        }
    }
}

pub fn remove(id: u64, cx: &mut App) {
    cx.global_mut::<Bookmarks>().list.retain(|bookmark| bookmark.id != id);
    changed(cx);
}

pub fn move_to(id: u64, folder: Option<String>, cx: &mut App) {
    if let Some(bookmark) = cx.global_mut::<Bookmarks>().list.iter_mut().find(|bookmark| bookmark.id == id) {
        bookmark.folder = folder;
    }
    changed(cx);
}

pub fn add_folder(name: &str, cx: &mut App) {
    let name = name.trim().to_string();
    let bookmarks = cx.global_mut::<Bookmarks>();
    if !name.is_empty() && !bookmarks.folders.contains(&name) {
        bookmarks.folders.push(name);
    }
    changed(cx);
}

pub fn rename_folder(old: &str, new: &str, cx: &mut App) {
    let new = new.trim().to_string();
    if new.is_empty() || new == old {
        return;
    }
    let bookmarks = cx.global_mut::<Bookmarks>();
    for folder in bookmarks.folders.iter_mut().filter(|folder| *folder == old) {
        *folder = new.clone();
    }
    bookmarks.folders.dedup();
    for bookmark in bookmarks.list.iter_mut().filter(|bookmark| bookmark.folder.as_deref() == Some(old)) {
        bookmark.folder = Some(new.clone());
    }
    changed(cx);
}

/// Takes a folder away; its bookmarks go to the top.
pub fn remove_folder(name: &str, cx: &mut App) {
    let bookmarks = cx.global_mut::<Bookmarks>();
    bookmarks.folders.retain(|folder| folder != name);
    for bookmark in bookmarks.list.iter_mut().filter(|bookmark| bookmark.folder.as_deref() == Some(name)) {
        bookmark.folder = None;
    }
    changed(cx);
}

#[cfg(test)]
mod tests {
    use super::same_page;

    #[test]
    fn a_page_is_the_same_with_its_last_slash() {
        assert!(same_page("https://sail.app/", "https://sail.app"));
        assert!(!same_page("https://sail.app/a", "https://sail.app"));
    }
}
