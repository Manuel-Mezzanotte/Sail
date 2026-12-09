//! Sail's browser model without any interface or web engine, so it can be
//! tested on its own: what the address bar opens, when a video goes
//! picture-in-picture by itself, when a tab is put to sleep, and what is
//! remembered between launches.

pub mod adblock;
pub mod clock;
mod address;
pub mod day;
pub mod downloads;
pub mod extension_compat;
pub mod extensions;
pub mod history;
pub mod import;
pub mod keys;
pub mod links;
pub mod mcp;
pub mod native_messaging;
pub mod navigation;
pub mod note_blocks;
pub mod order;
pub mod rects;
mod pip;
pub mod session;
pub mod sites;
pub mod sleep;

use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

pub use address::{SEARCH_ENGINES, SEARCH_URL, SearchEngine, resolve, resolve_with, search_engine};
pub use pip::{AutoPip, MediaState, PLAYING_HOLDS};

/// A tab left alone this long is put to sleep: its page is closed and its
/// memory freed, and it reopens where it was when selected.
pub const SLEEP_AFTER: Duration = Duration::from_secs(15 * 60);

/// Whether a tab may sleep: not the one in view, nothing playing, and idle
/// long enough.
pub fn may_sleep(idle: Duration, selected: bool, media: MediaState) -> bool {
    may_sleep_after(idle, selected, media, Some(SLEEP_AFTER))
}

/// As [`may_sleep`], idle for `after`; with `None` no tab ever sleeps.
pub fn may_sleep_after(idle: Duration, selected: bool, media: MediaState, after: Option<Duration>) -> bool {
    after.is_some_and(|after| !selected && !media.audible && !media.pip && idle >= after)
}

/// How short of memory macOS says the Mac is.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum MemoryPressure {
    #[default]
    Normal,
    Warning,
    Critical,
}

impl MemoryPressure {
    /// From `kern.memorystatus_vm_pressure_level`: 1 normal, 2 warning,
    /// 4 critical.
    pub fn from_level(level: i32) -> Self {
        match level {
            4 => Self::Critical,
            2 => Self::Warning,
            _ => Self::Normal,
        }
    }
}

/// How long an idle background tab waits before it sleeps: the chosen wait
/// while memory is fine; at most a minute when it runs short; no wait at
/// all when it is critical. «Never» (`None`) holds when memory runs short
/// too: the author's Mac says so for hours at a time (35 checks out of 84
/// on 7 and 8 December 2026), and tabs reloading after a minute were what
/// «never» was chosen against. Only critical memory, when macOS is about
/// to end pages by itself, puts them to sleep.
pub fn sleep_wait(chosen: Option<Duration>, pressure: MemoryPressure) -> Option<Duration> {
    const SHORT: Duration = Duration::from_secs(60);
    match pressure {
        MemoryPressure::Normal => chosen,
        MemoryPressure::Warning => chosen.map(|wait| wait.min(SHORT)),
        MemoryPressure::Critical => Some(Duration::ZERO),
    }
}

/// Identifies a tab for as long as Sail runs.
pub type TabId = u64;

static NEXT_TAB: AtomicU64 = AtomicU64::new(1);

/// A tab id no other tab of any window has. Pages opened by a page
/// (`window.open`) are made inside WebKit's callback, before Sail's window
/// hears of them, so ids come from one place.
pub fn new_tab_id() -> TabId {
    NEXT_TAB.fetch_add(1, Ordering::Relaxed)
}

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

    #[test]
    fn memory_pressure_shortens_the_wait() {
        let fifteen = Some(Duration::from_secs(15 * 60));
        let minute = Some(Duration::from_secs(60));
        assert_eq!(sleep_wait(fifteen, MemoryPressure::Normal), fifteen);
        assert_eq!(sleep_wait(None, MemoryPressure::Normal), None);
        assert_eq!(sleep_wait(fifteen, MemoryPressure::Warning), minute);
        // «Never» stays never while memory only runs short.
        assert_eq!(sleep_wait(None, MemoryPressure::Warning), None);
        assert_eq!(sleep_wait(Some(Duration::from_secs(10)), MemoryPressure::Warning), Some(Duration::from_secs(10)));
        assert_eq!(sleep_wait(None, MemoryPressure::Critical), Some(Duration::ZERO));
        assert_eq!(MemoryPressure::from_level(4), MemoryPressure::Critical);
        assert_eq!(MemoryPressure::from_level(2), MemoryPressure::Warning);
        assert_eq!(MemoryPressure::from_level(1), MemoryPressure::Normal);
    }

    #[test]
    fn the_wait_before_sleeping_can_change_or_be_never() {
        let quiet = MediaState::default();
        let five = Duration::from_secs(5 * 60);
        assert!(may_sleep_after(five, false, quiet, Some(five)));
        assert!(!may_sleep_after(five, false, quiet, Some(2 * five)));
        assert!(!may_sleep_after(Duration::from_secs(100_000), false, quiet, None));
    }
}
