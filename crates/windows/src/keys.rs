//! The keys as Windows writes them: Sail's labels say «⇧⌘K», Windows reads
//! «Ctrl+Maiusc+K» (`sail_core::keys::on_windows`).

use std::borrow::Cow;

/// The browsers' keys of Windows work too: F5 reloads, Ctrl+F5 reloads
/// without the cache, Alt with the arrows goes back and forward.
pub const BROWSER_KEYS: bool = true;

/// `text` with its shortcuts as the system writes them.
pub fn shown(text: &str) -> Cow<'_, str> {
    if text.contains(['⌘', '⌃', '⌥', '⇧']) {
        Cow::Owned(sail_core::keys::on_windows(text))
    } else {
        Cow::Borrowed(text)
    }
}
