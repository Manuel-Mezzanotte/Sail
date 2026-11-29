//! Commands for trying Sail without a mouse, only with `SAIL_DEBUG`: each
//! line written to `debug-commands` in the data folder runs in the window
//! in front, and the file is emptied. What happens goes to the log.
//!
//!     echo "open https://example.com" >> "$SAIL_DATA_DIR/debug-commands"

use std::time::Duration;

use gpui::App;

use crate::{library, paths};

pub fn init(cx: &mut App) {
    if std::env::var_os("SAIL_DEBUG").is_none() {
        return;
    }
    let path = paths::data_dir().join("debug-commands");
    cx.spawn(async move |cx| {
        loop {
            cx.background_executor().timer(Duration::from_millis(300)).await;
            let Ok(text) = std::fs::read_to_string(&path) else { continue };
            if text.trim().is_empty() {
                continue;
            }
            let _ = std::fs::write(&path, "");
            // Windows' editors (and PowerShell) start a UTF-8 file with a mark.
            let text = text.trim_start_matches('\u{feff}');
            for line in text.lines().map(str::trim).filter(|line| !line.is_empty()) {
                let line = line.to_string();
                cx.update(|cx| run(&line, cx));
            }
        }
    })
    .detach();
}

fn run(line: &str, cx: &mut App) {
    eprintln!("sail: debug command «{line}»");
    let Some(browser) = library::front_browser(cx) else { return };
    let handle = browser.read(cx).window_handle();
    let _ = handle.update(cx, |_, window, cx| {
        browser.update(cx, |browser, cx| browser.debug_command(line, window, cx));
    });
}
