//! The keys as the Mac writes them: Sail's labels are already written this
//! way («⇧⌘K»). The crate for Windows writes them its own way.

use std::borrow::Cow;

/// No browsers' keys of Windows on the Mac: ⌥ with the arrows moves
/// through the words of a field.
pub const BROWSER_KEYS: bool = false;

/// `text` with its shortcuts as the system writes them.
pub fn shown(text: &str) -> Cow<'_, str> {
    Cow::Borrowed(text)
}
