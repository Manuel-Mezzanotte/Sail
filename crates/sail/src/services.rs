//! What every window shares: the history and the sites' icons.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use gpui::{App, Global};
use sail_core::history::{History, Page};

use crate::paths;

pub fn init(cx: &mut App) {
    let history = History::open(&paths::data_dir().join("history.sqlite"))
        .map_err(|error| eprintln!("sail: the history could not open: {error}"))
        .ok();
    cx.set_global(HistoryStore(history));
    cx.set_global(Favicons::load(paths::data_subdir("favicons")));
}

// MARK: History

pub struct HistoryStore(Option<History>);

impl Global for HistoryStore {}

impl HistoryStore {
    pub fn record(cx: &App, url: &str, title: &str) {
        if let Some(history) = &cx.global::<Self>().0 {
            let _ = history.record(url, title, now());
        }
    }

    pub fn set_title(cx: &App, url: &str, title: &str) {
        if let Some(history) = &cx.global::<Self>().0 {
            let _ = history.set_title(url, title);
        }
    }

    pub fn suggest(cx: &App, text: &str, limit: usize) -> Vec<Page> {
        cx.global::<Self>()
            .0
            .as_ref()
            .and_then(|history| history.suggest(text, limit).ok())
            .unwrap_or_default()
    }

    /// The pages visited last, the latest first.
    /// Pages from another browser; how many joined.
    pub fn import(cx: &App, pages: &[(String, String, i64, i64)]) -> usize {
        cx.global::<Self>()
            .0
            .as_ref()
            .and_then(|history| history.import(pages).ok())
            .unwrap_or(0)
    }

    pub fn most_visited(cx: &App, limit: usize) -> Vec<Page> {
        cx.global::<Self>()
            .0
            .as_ref()
            .and_then(|history| history.most_visited(limit).ok())
            .unwrap_or_default()
    }

    pub fn recent(cx: &App, limit: usize) -> Vec<Page> {
        cx.global::<Self>()
            .0
            .as_ref()
            .and_then(|history| history.recent(limit).ok())
            .unwrap_or_default()
    }

    /// How many pages the history remembers.
    pub fn count(cx: &App) -> u64 {
        cx.global::<Self>()
            .0
            .as_ref()
            .and_then(|history| history.count().ok())
            .unwrap_or(0)
    }

    /// Forgets every page visited.
    pub fn clear(cx: &App) {
        if let Some(history) = &cx.global::<Self>().0
            && let Err(error) = history.clear()
        {
            eprintln!("sail: the history could not be cleared: {error}");
        }
    }
}

/// Seconds since 1970, as the history counts them.
pub fn now_seconds() -> i64 {
    now()
}

fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|elapsed| elapsed.as_secs() as i64)
        .unwrap_or_default()
}

// MARK: Icons

/// Each site's icon, downloaded once and kept as a small PNG.
pub struct Favicons {
    dir: PathBuf,
    known: HashMap<String, PathBuf>,
    /// Being downloaded, or failed during this run: not asked again.
    tried: HashSet<String>,
}

impl Global for Favicons {}

impl Favicons {
    fn load(dir: PathBuf) -> Self {
        let mut known = HashMap::new();
        if let Ok(entries) = std::fs::read_dir(&dir) {
            for entry in entries.flatten() {
                let path = entry.path();
                if path.extension().is_some_and(|extension| extension == "png")
                    && let Some(host) = path.file_stem().and_then(|stem| stem.to_str())
                {
                    known.insert(host.to_string(), path.clone());
                }
            }
        }
        Self {
            dir,
            known,
            tried: HashSet::new(),
        }
    }

    /// The icon for a page's site, if Sail has it.
    pub fn for_page(cx: &App, page_url: &str) -> Option<PathBuf> {
        let host = host_key(page_url)?;
        cx.global::<Self>().known.get(&host).cloned()
    }

    /// Downloads a site's icon the first time it is seen.
    pub fn fetch(icon_url: String, page_url: &str, cx: &mut App) {
        let Some(host) = host_key(page_url) else { return };
        let favicons = cx.global_mut::<Self>();
        if favicons.known.contains_key(&host) || !favicons.tried.insert(host.clone()) {
            return;
        }
        let path = favicons.dir.join(format!("{host}.png"));
        cx.spawn(async move |cx| {
            let saved = cx
                .background_executor()
                .spawn({
                    let path = path.clone();
                    async move { download_icon(&icon_url, &path) }
                })
                .await;
            if saved {
                cx.update_global::<Self, _>(|favicons, _| {
                    favicons.known.insert(host, path);
                });
                cx.refresh();
            }
        })
        .detach();
    }
}

impl Favicons {
    /// A site's icon drawn by its own page (`icon-png`), already a 64-pixel
    /// PNG: kept unless the site has one.
    pub fn store(png: &[u8], page_url: &str, cx: &mut App) {
        let Some(host) = host_key(page_url) else { return };
        if !png.starts_with(b"\x89PNG\r\n\x1a\n") {
            return;
        }
        let favicons = cx.global_mut::<Self>();
        if favicons.known.contains_key(&host) {
            return;
        }
        let path = favicons.dir.join(format!("{host}.png"));
        if crate::paths::write_atomically(&path, png).is_ok() {
            favicons.known.insert(host, path);
            cx.refresh_windows();
        }
    }
}

/// The site part of an address, safe as a file name: `www.` is dropped so
/// both forms share an icon.
fn host_key(url: &str) -> Option<String> {
    let host = url::Url::parse(url).ok()?.host_str()?.to_lowercase();
    let host = host.strip_prefix("www.").unwrap_or(&host).to_string();
    host.chars()
        .all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '-')
        .then_some(host)
}

/// Downloads the icon and makes it a 64-pixel PNG, from any format the
/// sites use (ICO, PNG, JPEG).
fn download_icon(url: &str, path: &Path) -> bool {
    let raw = path.with_extension("download");
    let converted = platform::files::download(url, &raw, 15, Some(2_000_000)) && platform::images::to_png(&raw, path, 64);
    let _ = std::fs::remove_file(&raw);
    converted
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hosts_share_an_icon_with_and_without_www() {
        assert_eq!(host_key("https://www.youtube.com/watch?v=1").as_deref(), Some("youtube.com"));
        assert_eq!(host_key("https://youtube.com/").as_deref(), Some("youtube.com"));
        assert_eq!(host_key("about:blank"), None);
    }
}
