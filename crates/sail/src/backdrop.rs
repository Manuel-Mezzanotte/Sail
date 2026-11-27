//! What the new tab shows behind it: the sky of the hour, nothing, or a
//! picture of the author's. A chosen picture is copied into Sail's data,
//! made at most 2400 points wide with `sips` so it stays light in memory
//! (any format macOS reads, HEIC included).

use std::path::PathBuf;

use gpui::{App, PathPromptOptions};

use crate::paths;
use crate::settings::{self, Settings};

/// Pictures larger than this are made smaller when chosen.
const LARGEST: u32 = 2400;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Backdrop {
    /// The sky of the hour, woven of characters.
    Sky,
    /// The sky of the hour as painted, without the characters.
    Painting,
    /// Only the panel's color.
    Plain,
    /// The author's picture, as copied into Sail's data.
    Picture(PathBuf),
}

/// The new tab's backdrop now; a picture gone missing falls back to the
/// sky.
pub fn current(cx: &App) -> Backdrop {
    let settings = cx.global::<Settings>();
    match settings.new_tab_background.as_str() {
        "none" => Backdrop::Plain,
        "painting" => Backdrop::Painting,
        "image" => match &settings.new_tab_image {
            Some(path) if path.exists() => Backdrop::Picture(path.clone()),
            _ => Backdrop::Sky,
        },
        _ => Backdrop::Sky,
    }
}

/// `sky`, `painting`, `none` or `image` (the picture chosen before).
pub fn set(kind: &str, cx: &mut App) {
    let kind = kind.to_string();
    settings::update(cx, |settings| settings.new_tab_background = kind);
    cx.refresh_windows();
}

/// Asks for a picture, copies it and shows it on the new tab.
pub fn choose_picture(cx: &mut App) {
    let chosen = cx.prompt_for_paths(PathPromptOptions {
        files: true,
        directories: false,
        multiple: false,
        prompt: Some("Usa come sfondo".into()),
    });
    cx.spawn(async move |cx| {
        let Ok(Ok(Some(paths))) = chosen.await else { return };
        let Some(source) = paths.into_iter().next() else { return };
        cx.update(|cx| use_picture(source, cx));
    })
    .detach();
}

/// Copies the picture at `source` and shows it on the new tab.
pub fn use_picture(source: PathBuf, cx: &mut App) {
    cx.spawn(async move |cx| {
        let copied = cx
            .background_executor()
            .spawn(async move { copy_picture(&source) })
            .await;
        match copied {
            Some(path) => cx.update(|cx| {
                let old = cx.global::<Settings>().new_tab_image.clone();
                settings::update(cx, |settings| {
                    settings.new_tab_image = Some(path.clone());
                    settings.new_tab_background = "image".into();
                });
                // The picture before goes, unless it is the same file.
                if let Some(old) = old.filter(|old| *old != path) {
                    let _ = std::fs::remove_file(old);
                }
                cx.refresh_windows();
            }),
            None => eprintln!("sail: the picture could not be read"),
        }
    })
    .detach();
}

/// Copies `source` into the backgrounds folder as a JPEG of at most
/// `LARGEST` points, under a new name so GPUI does not show the old one.
fn copy_picture(source: &std::path::Path) -> Option<PathBuf> {
    let folder = paths::data_subdir("backgrounds");
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|elapsed| elapsed.as_millis())
        .unwrap_or_default();
    let target = folder.join(format!("sfondo-{stamp}.jpg"));
    // Smaller pictures stay as they are: `-Z` would enlarge them.
    let size = std::process::Command::new("/usr/bin/sips")
        .args(["-g", "pixelWidth", "-g", "pixelHeight"])
        .arg(source)
        .output()
        .ok()?;
    let largest = String::from_utf8_lossy(&size.stdout)
        .lines()
        .filter_map(|line| line.split(':').nth(1)?.trim().parse::<u32>().ok())
        .max()?;
    let mut command = std::process::Command::new("/usr/bin/sips");
    command.args(["-s", "format", "jpeg", "-s", "formatOptions", "88"]);
    if largest > LARGEST {
        command.args(["-Z", &LARGEST.to_string()]);
    }
    let done = command
        .arg(source)
        .arg("--out")
        .arg(&target)
        .output()
        .ok()?;
    (done.status.success() && target.exists()).then_some(target)
}
