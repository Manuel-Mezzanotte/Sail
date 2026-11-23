//! Sail's browser model without any interface or web engine, so it can be
//! tested on its own: what the address bar opens and when a video goes
//! picture-in-picture by itself.

pub mod adblock;
mod address;
mod pip;

pub use address::{SEARCH_URL, resolve};
pub use pip::{AutoPip, MediaState};

/// Identifies a tab for as long as Sail runs.
pub type TabId = u64;
