//! Sail's few preferences, in `settings.json`.

use gpui::{App, Global};
use serde::{Deserialize, Serialize};

use crate::paths;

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
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            pip_in_sidebar: true,
            profile: None,
        }
    }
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

pub fn update(cx: &mut App, change: impl FnOnce(&mut Settings)) {
    let settings = cx.global_mut::<Settings>();
    change(settings);
    if let Ok(bytes) = serde_json::to_vec_pretty(settings) {
        let _ = paths::write_atomically(&path(), &bytes);
    }
}
