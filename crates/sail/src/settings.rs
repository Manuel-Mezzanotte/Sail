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
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            pip_in_sidebar: true,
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
    cx.set_global(settings);
}

pub fn update(cx: &mut App, change: impl FnOnce(&mut Settings)) {
    let settings = cx.global_mut::<Settings>();
    change(settings);
    if let Ok(bytes) = serde_json::to_vec_pretty(settings) {
        let _ = paths::write_atomically(&path(), &bytes);
    }
}
