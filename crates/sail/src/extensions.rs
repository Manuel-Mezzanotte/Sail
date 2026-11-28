//! The web extensions Sail loads: every folder in `extensions/` under the
//! data folder, at launch, and those installed from the Chrome Web Store
//! from the settings. WebKit runs them (see `sail_webkit::extensions`).

use std::path::{Path, PathBuf};

use futures::StreamExt;
use futures::channel::mpsc;
use gpui::{App, BorrowAppContext, Global};
use sail_core::extensions::{chrome_store_download, chrome_store_id, crx_zip_offset, incompatible};
use sail_webkit::extensions::Extension;

use crate::paths;

/// What the settings show of the extensions.
#[derive(Default)]
pub struct Extensions {
    pub loaded: Vec<Extension>,
    /// Folders that would not load, with why.
    pub failed: Vec<(String, String)>,
    /// An install in progress, or how the last one went.
    pub status: Option<String>,
}

impl Global for Extensions {}

pub fn folder() -> PathBuf {
    paths::data_subdir("extensions")
}

pub fn init(cx: &mut App) {
    cx.set_global(Extensions::default());
    if !sail_webkit::extensions::supported() {
        return;
    }
    // The apps' programs the extensions talk to: Chrome's manifests, and
    // Sail's own folder of them.
    sail_webkit::extensions::set_native_folder(paths::data_dir());
    // A button that changes (its icon, its count) is drawn again. WebKit
    // tells at any moment, even while Sail is busy: the redraw waits for
    // the next turn, once for a burst of changes.
    let (changes, mut changed) = mpsc::unbounded::<()>();
    sail_webkit::extensions::on_change(move || {
        let _ = changes.unbounded_send(());
    });
    cx.spawn(async move |cx| {
        while changed.next().await.is_some() {
            while changed.try_recv().is_ok() {}
            cx.update(|cx| cx.refresh_windows());
        }
    })
    .detach();
    // A minute after the launch, then each day, the store's extensions
    // are brought up to date.
    cx.spawn(async move |cx| {
        cx.background_executor().timer(std::time::Duration::from_secs(60)).await;
        loop {
            cx.update(check_updates);
            cx.background_executor().timer(std::time::Duration::from_secs(24 * 3600)).await;
        }
    })
    .detach();
    let Ok(entries) = std::fs::read_dir(folder()) else { return };
    let mut dirs: Vec<PathBuf> = entries
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| path.join("manifest.json").is_file())
        .collect();
    dirs.sort();
    let disabled = cx.global::<crate::settings::Settings>().disabled_extensions.clone();
    for dir in dirs {
        let id = dir.file_name().map(|name| name.to_string_lossy().to_string()).unwrap_or_default();
        if !disabled.contains(&id) {
            load(&dir, cx);
        }
    }
}

/// An installed extension, as the panel lists it: on or off.
#[derive(Clone, Debug, PartialEq)]
pub struct Listed {
    pub id: String,
    pub name: String,
    pub icon: Option<PathBuf>,
    pub on: bool,
}

/// What an extension's manifest says of its name and icon.
fn manifest_info(dir: &Path) -> (String, Option<PathBuf>) {
    let Some(manifest) = std::fs::read(dir.join("manifest.json")).ok().and_then(|bytes| serde_json::from_slice::<serde_json::Value>(&bytes).ok())
    else {
        return (String::new(), None);
    };
    let mut name = manifest.get("name").and_then(serde_json::Value::as_str).unwrap_or_default().to_string();
    // A name in the extension's own words: `__MSG_name__`.
    if let Some(key) = name.strip_prefix("__MSG_").and_then(|rest| rest.strip_suffix("__")).map(str::to_lowercase) {
        let locale = manifest.get("default_locale").and_then(serde_json::Value::as_str).unwrap_or("en");
        let messages = std::fs::read(dir.join("_locales").join(locale).join("messages.json"))
            .ok()
            .and_then(|bytes| serde_json::from_slice::<serde_json::Value>(&bytes).ok());
        if let Some(found) = messages.as_ref().and_then(serde_json::Value::as_object).and_then(|messages| {
            messages.iter().find(|(entry, _)| entry.to_lowercase() == key).and_then(|(_, value)| value.get("message")).and_then(serde_json::Value::as_str)
        }) {
            name = found.to_string();
        }
    }
    // The largest icon it has.
    let icons = manifest
        .get("icons")
        .or_else(|| manifest.get("action").and_then(|action| action.get("default_icon")))
        .or_else(|| manifest.get("browser_action").and_then(|action| action.get("default_icon")));
    let icon = match icons {
        Some(serde_json::Value::Object(sizes)) => sizes
            .iter()
            .filter_map(|(size, path)| Some((size.parse::<u32>().unwrap_or(0), path.as_str()?)))
            .max_by_key(|(size, _)| *size)
            .map(|(_, path)| dir.join(path.trim_start_matches('/'))),
        Some(serde_json::Value::String(path)) => Some(dir.join(path.trim_start_matches('/'))),
        _ => None,
    };
    (name, icon.filter(|path| path.is_file()))
}

/// Every installed extension, on or off, by name.
pub fn listed(cx: &App) -> Vec<Listed> {
    let disabled = &cx.global::<crate::settings::Settings>().disabled_extensions;
    let loaded = &cx.global::<Extensions>().loaded;
    let Ok(entries) = std::fs::read_dir(folder()) else { return Vec::new() };
    let mut list: Vec<Listed> = entries
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| path.join("manifest.json").is_file())
        .map(|dir| {
            let id = dir.file_name().map(|name| name.to_string_lossy().to_string()).unwrap_or_default();
            let (written, icon) = manifest_info(&dir);
            let name = loaded.iter().find(|extension| extension.id == id).map(|extension| extension.name.clone()).filter(|name| !name.is_empty()).unwrap_or(written);
            Listed { on: !disabled.contains(&id), name: if name.is_empty() { id.clone() } else { name }, icon, id }
        })
        .collect();
    list.sort_by_key(|extension| extension.name.to_lowercase());
    list
}

/// An extension turned on (loaded into the pages again) or off (taken out
/// of them, its folder kept).
pub fn set_enabled(id: &str, on: bool, cx: &mut App) {
    crate::settings::update(cx, |settings| {
        settings.disabled_extensions.retain(|disabled| disabled != id);
        if !on {
            settings.disabled_extensions.push(id.to_string());
        }
    });
    if on {
        load(&folder().join(id), cx);
    } else {
        sail_webkit::extensions::unload(id);
        cx.update_global::<Extensions, _>(|extensions, _| extensions.loaded.retain(|extension| extension.id != id));
        cx.refresh_windows();
    }
}

/// Loads one extension folder and records how it went. One known not to
/// work in Sail stays out: the settings say why.
fn load(dir: &Path, cx: &mut App) {
    let id = dir
        .file_name()
        .map(|name| name.to_string_lossy().to_string())
        .unwrap_or_default();
    if incompatible(&id).is_some() {
        return;
    }
    let app = cx.to_async();
    sail_webkit::extensions::load(dir, &id.clone(), move |result| {
        app.update(|cx| {
            cx.update_global::<Extensions, _>(|extensions, _| {
                extensions.loaded.retain(|extension| extension.id != id);
                extensions.failed.retain(|(failed, _)| *failed != id);
                match result {
                    Ok(extension) => extensions.loaded.push(extension),
                    Err(reason) => extensions.failed.push((id, reason)),
                }
            });
            // Its button, if it has one, shows in every window, and a tab
            // already on one of its pages gets the view to show it.
            crate::library::for_each_browser(cx, |browser, cx| browser.revive_extension_pages(cx));
            cx.refresh_windows();
        });
    });
}

/// Installs the extension a Chrome Web Store link (or id) names: the
/// download and the unpacking happen in the background, then WebKit loads
/// it into every page.
pub fn install_from_store(text: &str, cx: &mut App) {
    let Some(id) = chrome_store_id(text) else {
        set_status("Non è un link del Chrome Web Store.", cx);
        return;
    };
    if let Some(why) = incompatible(&id) {
        set_status(&format!("Non funziona in Sail: {why}"), cx);
        for browser in crate::library::browsers(cx) {
            browser.update(cx, |browser, _| browser.tell_store(&id, false));
        }
        return;
    }
    set_status("Scaricamento in corso…", cx);
    let dir = folder().join(&id);
    cx.spawn(async move |cx| {
        let unpacked = cx
            .background_executor()
            .spawn({
                let (id, dir) = (id.clone(), dir.clone());
                async move { download_and_unpack(&id, &dir) }
            })
            .await;
        cx.update(|cx| {
            let installed = unpacked.is_ok();
            match unpacked {
                Ok(()) => {
                    set_status("Installata.", cx);
                    load(&dir, cx);
                }
                Err(reason) => set_status(&reason, cx),
            }
            // The store's pages say so on their button.
            for browser in crate::library::browsers(cx) {
                browser.update(cx, |browser, _| browser.tell_store(&id, installed));
            }
        });
    })
    .detach();
}

fn set_status(status: &str, cx: &mut App) {
    cx.update_global::<Extensions, _>(|extensions, _| extensions.status = Some(status.to_string()));
}

/// Downloads the `.crx`, takes the ZIP out of it and unpacks it into `dir`,
/// with curl and ditto, both part of macOS.
fn download_and_unpack(id: &str, dir: &Path) -> Result<(), String> {
    let work = std::env::temp_dir().join(format!("sail-extension-{id}"));
    let _ = std::fs::create_dir_all(&work);
    let crx = work.join("extension.crx");
    let fetched = std::process::Command::new("/usr/bin/curl")
        .args(["-fsL", "--max-time", "60", "--max-filesize", "100000000", "-o"])
        .arg(&crx)
        .arg(chrome_store_download(id))
        .status()
        .is_ok_and(|status| status.success());
    if !fetched {
        return Err("Lo scaricamento non è riuscito.".into());
    }
    let bytes = std::fs::read(&crx).map_err(|error| error.to_string())?;
    let offset = crx_zip_offset(&bytes).ok_or("Il file scaricato non è un'estensione.")?;
    let zip = work.join("extension.zip");
    std::fs::write(&zip, &bytes[offset..]).map_err(|error| error.to_string())?;
    let _ = std::fs::create_dir_all(dir);
    let unpacked = std::process::Command::new("/usr/bin/ditto")
        .args(["-x", "-k"])
        .arg(&zip)
        .arg(dir)
        .status()
        .is_ok_and(|status| status.success());
    let _ = std::fs::remove_file(&crx);
    let _ = std::fs::remove_file(&zip);
    let _ = std::fs::remove_dir(&work);
    if unpacked && dir.join("manifest.json").is_file() {
        Ok(())
    } else {
        Err("L'estensione non si è aperta.".into())
    }
}

/// Opens an extension's page of settings: in a dialog over the window of
/// `host`, or in a tab if the extension wants one.
pub fn open_options(id: &str, host: Option<std::ptr::NonNull<std::ffi::c_void>>) {
    sail_webkit::extensions::open_options(id, host);
}

/// The version in an extension folder's manifest.
fn version_in(dir: &Path) -> Option<String> {
    let manifest: serde_json::Value = serde_json::from_slice(&std::fs::read(dir.join("manifest.json")).ok()?).ok()?;
    manifest.get("version")?.as_str().map(str::to_string)
}

/// Downloads each extension that came from the store again, in the
/// background; one with a new version replaces the old and loads again.
/// What the user granted it stays.
fn check_updates(cx: &mut App) {
    let ids: Vec<String> = cx
        .global::<Extensions>()
        .loaded
        .iter()
        .map(|extension| extension.id.clone())
        .filter(|id| chrome_store_id(id).as_deref() == Some(id.as_str()))
        .collect();
    for id in ids {
        let dir = folder().join(&id);
        let fresh = std::env::temp_dir().join(format!("sail-update-{id}"));
        cx.spawn(async move |cx| {
            let updated = cx
                .background_executor()
                .spawn({
                    let (id, dir, fresh) = (id.clone(), dir.clone(), fresh.clone());
                    async move {
                        let _ = std::fs::remove_dir_all(&fresh);
                        download_and_unpack(&id, &fresh).ok()?;
                        let (old, new) = (version_in(&dir), version_in(&fresh));
                        if new.is_none() || old == new {
                            let _ = std::fs::remove_dir_all(&fresh);
                            return None;
                        }
                        // The permissions granted stay with the new version.
                        let _ = std::fs::copy(dir.join(".sail-granted"), fresh.join(".sail-granted"));
                        let old_copy = dir.with_extension("old");
                        std::fs::rename(&dir, &old_copy).ok()?;
                        if std::fs::rename(&fresh, &dir).is_err() {
                            let _ = std::fs::rename(&old_copy, &dir);
                            return None;
                        }
                        let _ = std::fs::remove_dir_all(&old_copy);
                        new
                    }
                })
                .await;
            if let Some(version) = updated {
                cx.update(|cx| {
                    eprintln!("sail: extension {id} updated to {version}");
                    sail_webkit::extensions::unload(&id);
                    load(&folder().join(&id), cx);
                });
            }
        })
        .detach();
    }
}

/// Why an installed extension does not work, if Sail knows: one that
/// cannot work in Sail, or whose app macOS would not let Sail start.
pub fn warning(id: &str) -> Option<String> {
    incompatible(id).map(|why| format!("Non funziona in Sail: {why}")).or_else(|| sail_webkit::extensions::warning(id))
}

/// Takes an extension out of the pages and moves its folder to the Trash.
pub fn remove(id: &str, cx: &mut App) {
    sail_webkit::extensions::unload(id);
    // The Trash, not a deletion: the Finder can put it back.
    sail_webkit::system::move_to_trash(&folder().join(id));
    cx.update_global::<Extensions, _>(|extensions, _| {
        extensions.loaded.retain(|extension| extension.id != id);
        extensions.failed.retain(|(failed, _)| failed != id);
    });
}
