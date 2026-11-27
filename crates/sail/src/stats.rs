//! Little counts shown on the new tab: the ads and trackers blocked today.
//! Kept in `stats.json`, so a restart does not start the day again.

use std::time::Duration;

use gpui::{App, Global};
use serde::{Deserialize, Serialize};

use crate::{clock, paths};

/// How often a changed count is written down.
const SAVE_EVERY: Duration = Duration::from_secs(30);

#[derive(Default, Serialize, Deserialize)]
pub struct Stats {
    /// The day the counts are for, `2026-11-27`.
    day: String,
    blocked_today: u64,
    #[serde(skip)]
    dirty: bool,
}

impl Global for Stats {}

fn path() -> std::path::PathBuf {
    paths::data_dir().join("stats.json")
}

pub fn init(cx: &mut App) {
    let stats: Stats = std::fs::read(path())
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default();
    cx.set_global(stats);
    cx.spawn(async move |cx| {
        loop {
            cx.background_executor().timer(SAVE_EVERY).await;
            cx.update(|cx| {
                let stats = cx.global_mut::<Stats>();
                if std::mem::take(&mut stats.dirty)
                    && let Ok(bytes) = serde_json::to_vec_pretty(&*stats)
                {
                    let _ = paths::write_atomically(&path(), &bytes);
                }
            });
        }
    })
    .detach();
}

impl Stats {
    /// A new day starts the counts again.
    fn roll(&mut self) {
        let today = clock::now().day_key();
        if self.day != today {
            self.day = today;
            self.blocked_today = 0;
            self.dirty = true;
        }
    }
}

/// One more request blocked by the adblock.
pub fn blocked(cx: &mut App) {
    let stats = cx.global_mut::<Stats>();
    stats.roll();
    stats.blocked_today += 1;
    stats.dirty = true;
}

/// The ads and trackers blocked today.
pub fn blocked_today(cx: &App) -> u64 {
    let stats = cx.global::<Stats>();
    if stats.day == clock::now().day_key() { stats.blocked_today } else { 0 }
}
