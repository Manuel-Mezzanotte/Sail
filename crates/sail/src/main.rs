//! Sail, a light personal web browser for macOS and Windows.
//!
//! GPUI draws the window (tabs, address bar); each page is the system's own
//! web view (`WKWebView` on the Mac, WebView2 on Windows), placed where the
//! window leaves room for it.

// On Windows, no console window behind Sail (except while developing).
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

// The only place that knows the system: its crate becomes `platform` for
// the whole app (an `extern crate` at the root joins every module's
// prelude). Everything else writes `platform::…`.
#[cfg(target_os = "macos")]
extern crate sail_macos as platform;
#[cfg(windows)]
extern crate sail_windows as platform;

mod adblock;
mod archive;
mod backdrop;
mod bookmarks;
mod browser;
mod claude;
mod clock;
mod day;
mod debug;
mod downloads;
mod extensions;
mod find;
mod frost;
mod import;
mod library;
mod memory_log;
mod menus;
mod motion;
mod overlay;
mod notes;
mod palette;
mod passwords;
mod popover;
mod paths;
mod peek;
mod selectable;
mod services;
mod settings;
mod sky;
mod thumbs;
mod stats;
mod settings_window;
mod sites;
mod style;
mod widgets;

use futures::StreamExt;
use futures::channel::mpsc;
use gpui::{App, QuitMode};

fn main() {
    // `sail example.com "una ricerca"` opens each in its own tab.
    // Arguments macOS may add when the Finder opens the app (`-psn_…`) are
    // not addresses.
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    // `sail --mcp`: the bridge Claude starts, with no window (`claude/`).
    if arguments.iter().any(|argument| argument == "--mcp") {
        claude::run_bridge();
        return;
    }
    let addresses: Vec<String> = arguments.iter().filter(|argument| !argument.starts_with('-')).cloned().collect();
    // On Windows a Sail already open on the same data gets the arguments,
    // and this one ends (macOS keeps one Sail by itself).
    let instance = paths::data_dir().to_string_lossy().into_owned();
    if platform::system::hand_to_running(&instance, &arguments) {
        return;
    }
    let app = gpui_platform::application()
        .with_assets(gpui_kit_assets::AllAssets)
        .with_quit_mode(QuitMode::LastWindowClosed);
    // A click on the Dock icon with no browser window open, even if the
    // settings are, opens one.
    app.on_reopen(|cx| {
        if !library::has_windows(cx) {
            library::open_new_window(cx);
        }
    });
    // Links other apps open in Sail (`open -a Sail <url>`, a sign-in page)
    // arrive as an Apple event, not as arguments. GPUI hands them over
    // without the app, and on a cold start before the windows exist, so
    // they wait in a channel read once the session is open.
    let (links, mut incoming_links) = mpsc::unbounded::<Vec<String>>();
    app.on_open_urls(move |urls| {
        let _ = links.unbounded_send(urls);
    });
    app.run(move |cx: &mut App| {
        gpui_component::init(cx);
        settings::init(cx);
        settings::apply_theme(cx);
        sites::init(cx);
        passwords::init(cx);
        extensions::init(cx);
        menus::init(cx);
        adblock::init(cx);
        services::init(cx);
        archive::init(cx);
        downloads::init(cx);
        library::init(cx);
        memory_log::init(cx);
        stats::init(cx);
        day::init(cx);
        bookmarks::init(cx);
        // Claude's state before the windows: they draw Claude's space.
        claude::init(cx);
        library::open_session(addresses, cx);
        debug::init(cx);
        cx.spawn(async move |cx| {
            while let Some(urls) = incoming_links.next().await {
                cx.update(|cx| library::open_addresses(urls, cx));
            }
        })
        .detach();
        // The Sails started after this one on the same data (Windows).
        let (starts, mut later_starts) = mpsc::unbounded::<Vec<String>>();
        platform::system::hear_later_starts(&instance, move |arguments| {
            let _ = starts.unbounded_send(arguments);
        });
        cx.spawn(async move |cx| {
            while let Some(arguments) = later_starts.next().await {
                cx.update(|cx| library::open_started(arguments, cx));
            }
        })
        .detach();
        // ⌘⇧Space from any app: Sail's launcher.
        let (pressed, mut presses) = futures::channel::mpsc::unbounded::<()>();
        if !platform::hotkey::register_launcher(move || {
            let _ = pressed.unbounded_send(());
        }) {
            eprintln!("sail: {} è già usato da un'altra app: niente lanciatore", crate::widgets::keys("⌘⇧Spazio"));
        }
        cx.spawn(async move |cx| {
            while presses.next().await.is_some() {
                cx.update(library::open_launcher);
            }
        })
        .detach();
        cx.activate(true);
    });
}
