//! Ctrl+Maiusc+Spazio from any app, for the launcher: it comes with phase
//! 5 of `docs/PIANO-WINDOWS.md` (`RegisterHotKey` and a window of Sail's to
//! hear it). Until then there is no launcher on Windows.

/// Registers the launcher's keys; says whether they were free.
pub fn register_launcher(_pressed: impl Fn() + 'static) -> bool {
    false
}
