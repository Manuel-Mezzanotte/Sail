//! Sail's browser model without any interface or web engine, so it can be
//! tested on its own: what the address bar opens, when a video goes
//! picture-in-picture by itself, when a tab is put to sleep, and what is
//! remembered between launches.

pub mod adblock;
mod address;
pub mod downloads;
pub mod history;
mod pip;
pub mod session;

use std::time::Duration;

pub use address::{SEARCH_URL, resolve};
pub use pip::{AutoPip, MediaState};

/// A tab left alone this long is put to sleep: its page is closed and its
/// memory freed, and it reopens where it was when selected.
pub const SLEEP_AFTER: Duration = Duration::from_secs(15 * 60);

/// Whether a tab may sleep: not the one in view, nothing playing, and idle
/// long enough.
pub fn may_sleep(idle: Duration, selected: bool, media: MediaState) -> bool {
    !selected && !media.audible && !media.pip && idle >= SLEEP_AFTER
}

/// Identifies a tab for as long as Sail runs.
pub type TabId = u64;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_idle_silent_background_tabs_sleep() {
        let idle = SLEEP_AFTER;
        let quiet = MediaState::default();
        assert!(may_sleep(idle, false, quiet));
        assert!(!may_sleep(idle, true, quiet));
        assert!(!may_sleep(idle - Duration::from_secs(1), false, quiet));
        let music = MediaState { audible: true, ..quiet };
        assert!(!may_sleep(idle, false, music));
        let pip = MediaState { pip: true, ..quiet };
        assert!(!may_sleep(idle, false, pip));
    }
}
