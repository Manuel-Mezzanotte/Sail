//! What every window shares: the favorites, and the session of all the
//! windows written together.
//!
//! Each window has its own spaces and tabs; the favorites are one list, and
//! each window keeps its own sleeping copy of each favorite's page. Adding
//! or removing a favorite in one window changes the list, and every window
//! follows it.

use std::collections::HashMap;
use std::time::Duration;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD as BASE64;
use gpui::{App, BorrowAppContext, Context, Entity, Global, WeakEntity, actions};
use sail_core::session::{SavedTab, SavedWindow, Session};

use crate::browser::{self, Browser};
use crate::paths;

actions!(sail, [NewWindow, NewPrivateWindow]);

/// How often a changed session is written down.
const SAVE_EVERY: Duration = Duration::from_secs(3);

pub type FavoriteId = u64;

#[derive(Clone, Debug)]
pub struct Favorite {
    pub id: FavoriteId,
    /// Where it reopens: its page's address, following it.
    pub url: String,
    /// Its page's title, following it.
    pub title: String,
    /// The name the author gave it, shown in place of the title.
    pub name: Option<String>,
    /// The author's picture for it, in place of the site's icon.
    pub icon: Option<std::path::PathBuf>,
}

impl Favorite {
    /// The name to show: the author's, else the page's title.
    pub fn label(&self) -> String {
        self.name.clone().filter(|name| !name.trim().is_empty()).unwrap_or_else(|| self.title.clone())
    }
}

#[derive(Default)]
pub struct Library {
    pub favorites: Vec<Favorite>,
    next_favorite: FavoriteId,
    /// The open windows, in the order they are saved.
    browsers: Vec<WeakEntity<Browser>>,
    /// Something only the library knows changed: a window closed.
    dirty: bool,
    /// The windows closed while others stayed open, the last at the end.
    closed_windows: Vec<SavedWindow>,
}

impl Global for Library {}

fn session_path() -> std::path::PathBuf {
    paths::data_dir().join("session.json")
}

pub fn init(cx: &mut App) {
    cx.set_global(Library::default());
    cx.on_action(|_: &NewWindow, cx| open_new_window(cx));
    cx.on_action(|_: &NewPrivateWindow, cx| browser::open_private_window(cx));
    cx.on_app_quit(|cx| {
        save_all(cx);
        async {}
    })
    .detach();
    cx.spawn(async move |cx| {
        loop {
            cx.background_executor().timer(SAVE_EVERY).await;
            cx.update(save_if_changed);
        }
    })
    .detach();
}

/// Opens the saved windows, as they were and where they were; the addresses
/// open as new tabs in the first one.
pub fn open_session(addresses: Vec<String>, cx: &mut App) {
    let text = std::fs::read_to_string(session_path()).unwrap_or_default();
    let session = Session::from_json(&text);
    let mut states = HashMap::new();
    {
        let library = cx.global_mut::<Library>();
        for saved in &session.favorites {
            let id = library.next_id();
            library.favorites.push(Favorite {
                id,
                url: saved.url.clone(),
                title: saved.title.clone(),
                name: saved.name.clone(),
                icon: saved.icon.clone().map(std::path::PathBuf::from),
            });
            if let Some(state) = saved.state.as_deref().and_then(|state| BASE64.decode(state).ok()) {
                states.insert(id, state);
            }
        }
    }
    let mut addresses = Some(addresses);
    for (index, window) in session.windows.into_iter().enumerate() {
        let states = if index == 0 { std::mem::take(&mut states) } else { HashMap::new() };
        browser::open_window(window, addresses.take().unwrap_or_default(), states, index, cx);
    }
}

/// Addresses macOS hands to a running Sail, such as a sign-in link another
/// app opens: they become tabs of the window in front, which comes forward
/// with the app. With no window open, a new one holds them.
/// What a Sail started later asked for (Windows starts the program again
/// for each): an entry of the taskbar's menu (`--dock-action <n>`), its
/// addresses, or else a window, in front.
pub fn open_started(arguments: Vec<String>, cx: &mut App) {
    if let Some(index) = arguments.iter().position(|argument| argument == "--dock-action") {
        if let Some(action) = arguments.get(index + 1).and_then(|action| action.parse::<usize>().ok()) {
            cx.perform_dock_menu_action(action);
        }
        return;
    }
    let addresses: Vec<String> = arguments.into_iter().filter(|argument| !argument.starts_with('-')).collect();
    if addresses.is_empty() {
        open_new_window(cx);
    } else {
        open_addresses(addresses, cx);
    }
    cx.activate(true);
}

pub fn open_addresses(addresses: Vec<String>, cx: &mut App) {
    // Sail's own links ask for something else than a page.
    let (commands, addresses): (Vec<String>, Vec<String>) =
        addresses.into_iter().partition(|address| address.starts_with("sail:"));
    for link in commands.iter().filter_map(|link| sail_core::links::parse(link)) {
        follow_link(link, cx);
    }
    if addresses.is_empty() {
        return;
    }
    let browsers = cx.global::<Library>().alive(cx);
    let in_front = cx
        .window_stack()
        .unwrap_or_default()
        .into_iter()
        .find_map(|handle| {
            browsers
                .iter()
                .find(|browser| browser.read(cx).window_handle() == handle)
                .cloned()
        })
        .or_else(|| browsers.last().cloned());
    match in_front {
        Some(browser) => {
            let handle = browser.read(cx).window_handle();
            // The keyboard goes to the new page, as for an address typed in:
            // the address bar may have kept it since the window opened.
            let opened = handle.update(cx, |_, window, cx| {
                browser.update(cx, |browser, cx| {
                    if browser.open_addresses(&addresses, window, cx) {
                        browser.focus_page(window, cx);
                    }
                });
                window.activate_window();
            });
            if opened.is_err() {
                return;
            }
        }
        None => {
            browser::open_window(SavedWindow::empty(), addresses, HashMap::new(), 0, cx);
        }
    }
    cx.activate(true);
}

/// Whether a browser window is open.
pub fn has_windows(cx: &App) -> bool {
    !cx.global::<Library>().alive(cx).is_empty()
}

/// A `sail://` link from Raycast, Alfred or Shortcuts.
fn follow_link(link: sail_core::links::SailLink, cx: &mut App) {
    use sail_core::links::SailLink;
    match link {
        SailLink::Open(url) => open_addresses(vec![url], cx),
        SailLink::Search(words) => open_addresses(vec![words], cx),
        SailLink::Space(_) | SailLink::NewTab if !has_windows(cx) => open_new_window(cx),
        SailLink::Space(name) => {
            let Some(browser) = front_browser(cx) else { return };
            let handle = browser.read(cx).window_handle();
            let _ = handle.update(cx, |_, window, cx| {
                browser.update(cx, |browser, cx| browser.show_space_named(&name, window, cx));
                window.activate_window();
            });
        }
        SailLink::NewTab => {
            let Some(browser) = front_browser(cx) else { return };
            let handle = browser.read(cx).window_handle();
            let _ = handle.update(cx, |_, window, cx| {
                browser.update(cx, |browser, cx| browser.on_new_tab(&crate::browser::NewTab, window, cx));
                window.activate_window();
            });
        }
    }
    cx.activate(true);
}

/// ⌘⇧Space from anywhere: Sail comes forward with its launcher, in the
/// window in front (a new one if none is open).
pub fn open_launcher(cx: &mut App) {
    cx.activate(true);
    if !has_windows(cx) {
        open_new_window(cx);
    }
    let Some(browser) = front_browser(cx) else { return };
    let handle = browser.read(cx).window_handle();
    let _ = handle.update(cx, |_, window, _| window.activate_window());
    // The bar opens once the window is in front: on Windows it comes forward
    // a moment later, and a bar already open would close as it does.
    cx.spawn(async move |cx| {
        let _ = handle.update(cx, |_, window, cx| {
            browser.update(cx, |browser, cx| browser.open_palette(crate::browser::PaletteMode::Launcher, window, cx));
        });
    })
    .detach();
}

/// The browser of the window in front, or of the last one opened.
pub fn front_browser(cx: &App) -> Option<Entity<Browser>> {
    let browsers = cx.global::<Library>().alive(cx);
    cx.window_stack()
        .unwrap_or_default()
        .into_iter()
        .find_map(|handle| {
            browsers
                .iter()
                .find(|browser| browser.read(cx).window_handle() == handle)
                .cloned()
        })
        .or_else(|| browsers.last().cloned())
}

/// The browsers of every open window.
pub fn browsers(cx: &App) -> Vec<Entity<Browser>> {
    cx.global::<Library>().alive(cx)
}

/// How many browser windows are open.
pub fn window_count(cx: &App) -> usize {
    cx.global::<Library>().alive(cx).len()
}

/// Runs `act` on the browser of every open window.
pub fn for_each_browser(cx: &mut App, act: impl Fn(&mut Browser, &mut Context<Browser>)) {
    for browser in cx.global::<Library>().alive(cx) {
        browser.update(cx, |browser, cx| act(browser, cx));
    }
}

/// A new window with one empty space and the shared favorites.
pub fn open_new_window(cx: &mut App) {
    let count = cx.global::<Library>().alive(cx).len();
    browser::open_window(SavedWindow::empty(), Vec::new(), HashMap::new(), count, cx);
}

impl Library {
    fn next_id(&mut self) -> FavoriteId {
        self.next_favorite += 1;
        self.next_favorite
    }

    fn alive(&self, cx: &App) -> Vec<Entity<Browser>> {
        let _ = cx;
        self.browsers.iter().filter_map(WeakEntity::upgrade).collect()
    }
}

pub fn register(browser: WeakEntity<Browser>, cx: &mut App) {
    cx.global_mut::<Library>().browsers.push(browser);
}

/// A window is closing. The last one is written down as it is, since Sail
/// quits after it; any other simply leaves the session.
pub fn window_closing(browser: &WeakEntity<Browser>, cx: &mut App) {
    let others = cx
        .global::<Library>()
        .alive(cx)
        .iter()
        .filter(|other| other.downgrade() != *browser)
        .count();
    if others == 0 {
        save_all(cx);
        return;
    }
    // A private window leaves nothing: no reopening, no store.
    let private = browser.upgrade().and_then(|browser| browser.read(cx).private.clone());
    if let Some(private) = &private {
        platform::forget_private_store(private);
    }
    let saved = browser
        .upgrade()
        .filter(|_| private.is_none())
        .map(|browser| browser.read(cx).window_session(cx));
    let library = cx.global_mut::<Library>();
    library.browsers.retain(|other| other != browser);
    library.dirty = true;
    if let Some(saved) = saved {
        library.closed_windows.push(saved);
        if library.closed_windows.len() > 5 {
            library.closed_windows.remove(0);
        }
    }
}

/// «Riapri finestra chiusa»: the last window closed, as it was.
pub fn reopen_closed_window(cx: &mut App) {
    let Some(saved) = cx.global_mut::<Library>().closed_windows.pop() else { return };
    let count = window_count(cx);
    browser::open_window(saved, Vec::new(), HashMap::new(), count, cx);
}

/// Adds a favorite for every window; returns its id.
pub fn add_favorite(url: String, title: String, cx: &mut App) -> FavoriteId {
    cx.update_global::<Library, _>(|library, _| {
        let id = library.next_id();
        library.favorites.push(Favorite { id, url, title, name: None, icon: None });
        library.dirty = true;
        id
    })
}

/// Moves a favorite before another, or to the end; every window follows.
pub fn move_favorite(id: FavoriteId, before: Option<FavoriteId>, cx: &mut App) {
    cx.update_global::<Library, _>(|library, _| {
        let Some(from) = library.favorites.iter().position(|favorite| favorite.id == id) else {
            return;
        };
        let favorite = library.favorites.remove(from);
        let to = before
            .and_then(|before| library.favorites.iter().position(|favorite| favorite.id == before))
            .unwrap_or(library.favorites.len());
        library.favorites.insert(to, favorite);
        library.dirty = true;
    });
}

pub fn favorite(id: FavoriteId, cx: &App) -> Option<Favorite> {
    cx.global::<Library>().favorites.iter().find(|favorite| favorite.id == id).cloned()
}

/// The author changed a favorite: its name, its address, its picture. Every
/// window's tab of it goes to the new address.
pub fn edit_favorite(id: FavoriteId, name: Option<String>, url: String, icon: Option<std::path::PathBuf>, cx: &mut App) {
    let mut moved = false;
    let mut old_icon = None;
    cx.update_global::<Library, _>(|library, _| {
        if let Some(favorite) = library.favorites.iter_mut().find(|favorite| favorite.id == id) {
            moved = favorite.url != url;
            if favorite.icon != icon {
                old_icon = favorite.icon.take();
            }
            favorite.name = name.filter(|name| !name.trim().is_empty());
            favorite.url = url.clone();
            favorite.icon = icon;
        }
        library.dirty = true;
    });
    // A picture of the author's no longer used goes.
    if let Some(old) = old_icon.filter(|old| old.starts_with(favorite_icons())) {
        let _ = std::fs::remove_file(old);
    }
    if moved {
        for browser in browsers(cx) {
            browser.update(cx, |browser, cx| browser.favorite_moved(id, &url, cx));
        }
    }
    cx.refresh_windows();
}

/// Where the author's pictures for favorites are kept.
pub fn favorite_icons() -> std::path::PathBuf {
    paths::data_subdir("favorite-icons")
}

/// What was written for a favorite, as an address: `github.com` becomes
/// `https://github.com/`; words that are no site give nothing.
pub fn site_address(written: &str) -> Option<String> {
    let written = written.trim();
    if written.is_empty() || written.contains(char::is_whitespace) {
        return None;
    }
    let with_scheme = if written.contains("://") { written.to_string() } else { format!("https://{written}") };
    let url = url::Url::parse(&with_scheme).ok()?;
    let host = url.host_str()?;
    (host.contains('.') || host == "localhost").then(|| url.to_string())
}

pub fn remove_favorite(id: FavoriteId, cx: &mut App) {
    cx.update_global::<Library, _>(|library, _| {
        library.favorites.retain(|favorite| favorite.id != id);
        library.dirty = true;
    });
}

/// A favorite's page went elsewhere: that is the address it reopens on.
pub fn update_favorite(id: FavoriteId, url: &str, title: &str, cx: &mut App) {
    let library = cx.global::<Library>();
    let changed = library
        .favorites
        .iter()
        .any(|favorite| favorite.id == id && (favorite.url != url || favorite.title != title));
    if !changed {
        return;
    }
    cx.update_global::<Library, _>(|library, _| {
        if let Some(favorite) = library.favorites.iter_mut().find(|favorite| favorite.id == id) {
            favorite.url = url.to_string();
            favorite.title = title.to_string();
        }
        library.dirty = true;
    });
}

fn save_if_changed(cx: &mut App) {
    let library_dirty = std::mem::take(&mut cx.global_mut::<Library>().dirty);
    let browsers = cx.global::<Library>().alive(cx);
    let mut dirty = library_dirty;
    for browser in &browsers {
        dirty |= browser.update(cx, |browser, _| browser.take_dirty());
    }
    if dirty {
        save_all(cx);
    }
}

/// Writes the favorites and every open window. With no window open nothing
/// is written: the last window was saved as it closed.
pub fn save_all(cx: &mut App) {
    let browsers = cx.global::<Library>().alive(cx);
    if browsers.is_empty() {
        return;
    }
    let favorites = cx
        .global::<Library>()
        .favorites
        .iter()
        .map(|favorite| SavedTab {
            folder: None,
            name: favorite.name.clone(),
            icon: favorite.icon.as_ref().map(|icon| icon.display().to_string()),
            url: favorite.url.clone(),
            title: favorite.title.clone(),
            state: browsers
                .iter()
                .find_map(|browser| browser.read(cx).favorite_state(favorite.id))
                .map(|bytes| BASE64.encode(bytes)),
        })
        .collect();
    let windows = browsers
        .iter()
        .filter(|browser| !browser.read(cx).is_private())
        .map(|browser| browser.read(cx).window_session(cx))
        .collect();
    let json = Session::new(favorites, windows).to_json();
    if let Err(error) = paths::write_atomically(&session_path(), json.as_bytes()) {
        eprintln!("sail: the session could not be saved: {error}");
    }
}

#[cfg(test)]
mod tests {
    use super::site_address;

    #[test]
    fn a_written_site_becomes_an_address() {
        assert_eq!(site_address("github.com").as_deref(), Some("https://github.com/"));
        assert_eq!(site_address(" https://x.com/home ").as_deref(), Some("https://x.com/home"));
        assert_eq!(site_address("due parole"), None);
        assert_eq!(site_address("parola"), None);
        assert_eq!(site_address(""), None);
    }
}
