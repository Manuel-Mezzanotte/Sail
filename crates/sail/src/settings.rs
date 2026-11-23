//! Sail's preferences, in `settings.json`, changed from the settings
//! window (⌘,).

use std::time::Duration;

use gpui::{App, BorrowAppContext, Global};
use sail_core::{SearchEngine, search_engine};
use serde::{Deserialize, Serialize};

use crate::paths;

/// How narrow and how wide the sidebar may be dragged.
pub const SIDEBAR_MIN: f32 = 200.;
pub const SIDEBAR_MAX: f32 = 420.;

/// The waits before an idle tab sleeps the settings offer, in minutes;
/// `None` is never.
pub const SLEEP_CHOICES: &[Option<u32>] = &[Some(5), Some(15), Some(30), Some(60), None];

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// A video left behind on a tab switch docks at the bottom of the
    /// sidebar, rather than going to the system's picture-in-picture.
    pub pip_in_sidebar: bool,
    /// The WebKit profile (a UUID) holding cookies, logins and site data:
    /// `~/Library/WebKit/com.manuelmezzanotte.sail/WebsiteDataStore/<profile>`.
    /// Made at the first launch.
    pub profile: Option<String>,
    /// Where searches go: an id of `sail_core::SEARCH_ENGINES`.
    pub search_engine: String,
    /// Ads and trackers are blocked, except on the sites turned off in
    /// `sites.json`.
    pub adblock: bool,
    /// Minutes before an idle tab sleeps; `None` never.
    pub sleep_after_minutes: Option<u32>,
    /// The sidebar's width in points, dragged from its edge.
    pub sidebar_width: f32,
    /// The sidebar is hidden (⌘S): a slim bar on top takes its place.
    pub sidebar_hidden: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            pip_in_sidebar: true,
            profile: None,
            search_engine: "google".into(),
            adblock: true,
            sleep_after_minutes: Some(15),
            sidebar_width: crate::style::SIDEBAR_WIDTH,
            sidebar_hidden: false,
        }
    }
}

impl Settings {
    pub fn engine(&self) -> &'static SearchEngine {
        search_engine(&self.search_engine)
    }

    /// The sidebar's width, kept within what its contents need.
    pub fn sidebar_width(&self) -> f32 {
        self.sidebar_width.clamp(SIDEBAR_MIN, SIDEBAR_MAX)
    }

    pub fn sleep_after(&self) -> Option<Duration> {
        self.sleep_after_minutes
            .map(|minutes| Duration::from_secs(u64::from(minutes) * 60))
    }
}

/// What was typed, as the address to open: a search goes to the chosen
/// engine.
pub fn resolve(cx: &App, text: &str) -> Option<String> {
    sail_core::resolve_with(text, cx.global::<Settings>().engine().url)
}

impl Global for Settings {}

fn path() -> std::path::PathBuf {
    paths::data_dir().join("settings.json")
}

pub fn init(cx: &mut App) {
    let settings: Settings = std::fs::read(path())
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default();
    let needs_profile = settings.profile.is_none();
    cx.set_global(settings);
    if needs_profile {
        update(cx, |settings| settings.profile = Some(sail_webkit::new_profile_id()));
    }
}

/// Changes the settings and writes them down; windows observing them
/// follow.
pub fn update(cx: &mut App, change: impl FnOnce(&mut Settings)) {
    cx.update_global::<Settings, _>(|settings, _| {
        change(settings);
        if let Ok(bytes) = serde_json::to_vec_pretty(settings) {
            let _ = paths::write_atomically(&path(), &bytes);
        }
    });
}
