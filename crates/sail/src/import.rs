//! Bringing in what Chrome, Edge and Arc know: the history and the links of
//! the bookmarks bar of Chrome and of Edge (the same kind of profile, as
//! favorites), the tabs saved in Arc's sidebar (as history). Each says what
//! it brought, for the settings to show.

use gpui::App;

use crate::library;
use crate::services::HistoryStore;

/// Favorites brought from a bookmarks bar, at most.
const MOST_FAVORITES: usize = 12;

/// Chrome's history and bookmarks bar.
pub fn from_chrome(cx: &mut App) -> String {
    from_chromium("Chrome", &platform::files::chrome_profile(), cx)
}

/// Edge's history and bookmarks bar.
pub fn from_edge(cx: &mut App) -> String {
    from_chromium("Edge", &platform::files::edge_profile(), cx)
}

/// The history and bookmarks bar of a browser made on Chromium, from its
/// profile's folder.
fn from_chromium(name: &str, profile: &std::path::Path, cx: &mut App) -> String {
    if !profile.is_dir() {
        return format!("{name} non è installato, o non ha un profilo.");
    }
    // The browser locks its history while it runs: a copy can be read.
    let copy = std::env::temp_dir().join("sail-chromium-history");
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
    format!("Da {name}: {imported} pagine nella cronologia, {favorites} preferiti.")
}

/// The tabs kept in Arc's sidebar, into the history.
pub fn from_arc(cx: &mut App) -> String {
    let Ok(json) = std::fs::read_to_string(platform::files::arc_sidebar()) else {
        return "Arc non è installato, o non ha schede salvate.".into();
    };
    let now = crate::services::now_seconds();
    let pages: Vec<(String, String, i64, i64)> = sail_core::import::arc_tabs(&json)
        .into_iter()
        .map(|(title, url)| (url, title, 1, now))
        .collect();
    let imported = HistoryStore::import(cx, &pages);
    crate::widgets::keys(&format!("Da Arc: {imported} schede nella cronologia, da ritrovare con ⌘Y o scrivendo nella barra comandi.")).to_string()
}
