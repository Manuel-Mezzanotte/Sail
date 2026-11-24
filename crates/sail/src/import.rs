//! Bringing in what Chrome and Arc know: Chrome's history and the links
//! of its bookmarks bar (as favorites), the tabs saved in Arc's sidebar
//! (as history). Each says what it brought, for the settings to show.

use std::path::PathBuf;

use gpui::App;

use crate::library;
use crate::services::HistoryStore;

/// Favorites brought from a bookmarks bar, at most.
const MOST_FAVORITES: usize = 12;

fn support(path: &str) -> PathBuf {
    let home = std::env::var_os("HOME").map(PathBuf::from).unwrap_or_default();
    home.join("Library/Application Support").join(path)
}

/// Chrome's history and bookmarks bar.
pub fn from_chrome(cx: &mut App) -> String {
    let profile = support("Google/Chrome/Default");
    if !profile.is_dir() {
        return "Chrome non è installato, o non ha un profilo.".into();
    }
    // Chrome locks its history while it runs: a copy can be read.
    let copy = std::env::temp_dir().join("sail-chrome-history");
    let pages = std::fs::copy(profile.join("History"), &copy)
        .ok()
        .and_then(|_| sail_core::import::chrome_history(&copy, 5000).ok())
        .unwrap_or_default();
    let _ = std::fs::remove_file(&copy);
    let imported = HistoryStore::import(cx, &pages);
    let bar = std::fs::read_to_string(profile.join("Bookmarks"))
        .map(|json| sail_core::import::chrome_bookmarks_bar(&json))
        .unwrap_or_default();
    let known: Vec<String> = cx.global::<library::Library>().favorites.iter().map(|favorite| favorite.url.clone()).collect();
    let mut favorites = 0;
    for (title, url) in bar.into_iter().filter(|(_, url)| !known.contains(url)).take(MOST_FAVORITES) {
        library::add_favorite(url, title, cx);
        favorites += 1;
    }
    cx.refresh_windows();
    format!("Da Chrome: {imported} pagine nella cronologia, {favorites} preferiti.")
}

/// The tabs kept in Arc's sidebar, into the history.
pub fn from_arc(cx: &mut App) -> String {
    let Ok(json) = std::fs::read_to_string(support("Arc/StorableSidebar.json")) else {
        return "Arc non è installato, o non ha schede salvate.".into();
    };
    let now = crate::services::now_seconds();
    let pages: Vec<(String, String, i64, i64)> = sail_core::import::arc_tabs(&json)
        .into_iter()
        .map(|(title, url)| (url, title, 1, now))
        .collect();
    let imported = HistoryStore::import(cx, &pages);
    format!("Da Arc: {imported} schede nella cronologia, da ritrovare con ⌘Y o scrivendo nella barra comandi.")
}
