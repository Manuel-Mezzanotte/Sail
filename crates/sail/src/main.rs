//! Sail, a light personal web browser for macOS.
//!
//! GPUI draws the window (tabs, address bar); each page is the system's
//! `WKWebView`, placed where the window leaves room for it.

mod adblock;
mod browser;
mod downloads;
mod library;
mod menus;
mod paths;
mod services;
mod settings;
mod style;

use gpui::{App, QuitMode};

fn main() {
    // `sail example.com "una ricerca"` opens each in its own tab.
    // Arguments macOS may add when the Finder opens the app (`-psn_…`) are
    // not addresses.
    let addresses: Vec<String> = std::env::args()
        .skip(1)
        .filter(|argument| !argument.starts_with('-'))
        .collect();
    let app = gpui_platform::application()
        .with_assets(gpui_kit_assets::AllAssets)
        .with_quit_mode(QuitMode::LastWindowClosed);
    app.on_reopen(|cx| {
        if cx.windows().is_empty() {
            library::open_new_window(cx);
        }
    });
    app.run(move |cx: &mut App| {
        gpui_component::init(cx);
        gpui_component::Theme::change(gpui_component::ThemeMode::Dark, None, cx);
        settings::init(cx);
        menus::init(cx);
        adblock::init(cx);
        services::init(cx);
        downloads::init(cx);
        library::init(cx);
        library::open_session(addresses, cx);
        cx.activate(true);
    });
}
