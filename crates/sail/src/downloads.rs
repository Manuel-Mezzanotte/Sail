//! The downloads, shared by every window: the ones in progress and the
//! recent ones, kept between launches, for the panel at the bottom of the
//! sidebar.

use std::path::{Path, PathBuf};
use std::time::Duration;

use gpui::{App, AsyncApp, Global};
use sail_webkit::Download;
use serde::{Deserialize, Serialize};

use crate::paths;

/// How many finished downloads the panel remembers.
const KEPT: usize = 30;
/// How often a download's progress is read.
const PROGRESS_EVERY: Duration = Duration::from_millis(400);

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Status {
    Running,
    /// Stopped by the user, or by the network, with a way to go on.
    Paused,
    Done,
    Failed,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Item {
    #[serde(skip)]
    pub id: u64,
    pub name: String,
    pub path: Option<PathBuf>,
    pub status: Status,
    /// Bytes received, and expected (unknown when negative).
    pub received: i64,
    pub total: i64,
    #[serde(skip)]
    handle: Option<Download>,
    /// What WebKit needs to go on with a paused download.
    #[serde(skip)]
    pub resume: Option<Vec<u8>>,
}

impl Item {
    /// From 0 to 1, when the size is known.
    pub fn fraction(&self) -> Option<f32> {
        (self.total > 0).then(|| (self.received as f32 / self.total as f32).clamp(0., 1.))
    }

    /// The file is still where it was saved.
    pub fn exists(&self) -> bool {
        self.path.as_deref().is_some_and(Path::exists)
    }
}

#[derive(Default)]
pub struct Downloads {
    /// Newest first.
    pub items: Vec<Item>,
    polling: bool,
}

impl Global for Downloads {}

pub fn init(cx: &mut App) {
    let items: Vec<Item> = std::fs::read(list_path())
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default();
    // Running downloads count up from 1; the remembered ones count down
    // from the top, so the two never share an id.
    let items = items
        .into_iter()
        .filter(|item| item.status == Status::Done)
        .enumerate()
        .map(|(index, mut item)| {
            item.id = u64::MAX - index as u64;
            item
        })
        .collect();
    cx.set_global(Downloads {
        items,
        polling: false,
    });
}

fn list_path() -> PathBuf {
    paths::data_dir().join("downloads.json")
}

impl Downloads {
    pub fn running(&self) -> impl Iterator<Item = &Item> {
        self.items.iter().filter(|item| item.status == Status::Running)
    }

    /// Progress of everything running, for the icon: `None` when idle.
    pub fn overall(&self) -> Option<f32> {
        let running: Vec<&Item> = self.running().collect();
        if running.is_empty() {
            return None;
        }
        let total: i64 = running.iter().map(|item| item.total.max(0)).sum();
        let received: i64 = running.iter().map(|item| item.received).sum();
        Some(if total > 0 { received as f32 / total as f32 } else { 0. })
    }

    fn save(&self) {
        let finished: Vec<&Item> = self
            .items
            .iter()
            .filter(|item| item.status == Status::Done)
            .take(KEPT)
            .collect();
        if let Ok(bytes) = serde_json::to_vec_pretty(&finished) {
            let _ = paths::write_atomically(&list_path(), &bytes);
        }
    }

    fn item_mut(&mut self, id: u64) -> Option<&mut Item> {
        self.items.iter_mut().find(|item| item.id == id)
    }
}

pub fn started(download: Download, cx: &mut App) {
    let downloads = cx.global_mut::<Downloads>();
    downloads.items.insert(
        0,
        Item {
            id: download.id,
            name: "Download".into(),
            path: None,
            status: Status::Running,
            received: 0,
            total: -1,
            handle: Some(download),
            resume: None,
        },
    );
    downloads.items.truncate(KEPT + 10);
    if !downloads.polling {
        downloads.polling = true;
        cx.spawn(async move |cx| poll(cx).await).detach();
    }
    cx.refresh_windows();
}

pub fn named(id: u64, path: PathBuf, cx: &mut App) {
    if let Some(item) = cx.global_mut::<Downloads>().item_mut(id) {
        item.name = path
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_else(|| "Download".into());
        item.path = Some(path);
    }
    cx.refresh_windows();
}

pub fn finished(id: u64, cx: &mut App) {
    let downloads = cx.global_mut::<Downloads>();
    if let Some(item) = downloads.item_mut(id) {
        if let Some(handle) = item.handle.take() {
            let (received, _) = handle.progress();
            item.received = received;
        }
        item.total = item.received;
        item.status = Status::Done;
        if let Some(path) = &item.path {
            mark_quarantined(path);
        }
    }
    downloads.save();
    cx.refresh_windows();
}

/// A download that stopped: paused when WebKit can go on with it.
pub fn failed(id: u64, resume: Option<Vec<u8>>, cx: &mut App) {
    if let Some(item) = cx.global_mut::<Downloads>().item_mut(id) {
        item.handle = None;
        // A pause already kept its data; a cancel has none.
        if item.status != Status::Paused {
            item.status = if resume.is_some() { Status::Paused } else { Status::Failed };
            item.resume = resume;
        }
    }
    cx.refresh_windows();
}

/// Pauses a download: WebKit stops it and hands what it needs to go on.
pub fn pause(id: u64, cx: &mut App) {
    let Some(item) = cx.global_mut::<Downloads>().item_mut(id) else { return };
    let Some(handle) = item.handle.take() else { return };
    item.status = Status::Paused;
    let app = cx.to_async();
    handle.pause(move |resume| {
        app.update(|cx| {
            if let Some(item) = cx.global_mut::<Downloads>().item_mut(id) {
                item.resume = resume;
                if item.resume.is_none() {
                    item.status = Status::Failed;
                }
            }
            cx.refresh_windows();
        });
    });
    cx.refresh_windows();
}

/// The data to go on with a paused download, taken for the resume.
pub fn take_resume(id: u64, cx: &mut App) -> Option<Vec<u8>> {
    cx.global_mut::<Downloads>().item_mut(id)?.resume.take()
}

/// A paused download running again.
pub fn resumed(download: Download, cx: &mut App) {
    let downloads = cx.global_mut::<Downloads>();
    if let Some(item) = downloads.item_mut(download.id) {
        item.status = Status::Running;
        item.handle = Some(download);
    }
    if !downloads.polling {
        downloads.polling = true;
        cx.spawn(async move |cx| poll(cx).await).detach();
    }
    cx.refresh_windows();
}

pub fn cancel(id: u64, cx: &mut App) {
    if let Some(item) = cx.global_mut::<Downloads>().item_mut(id)
        && let Some(handle) = &item.handle
    {
        handle.cancel();
    }
}

/// Takes a finished or failed download off the list; the file stays.
pub fn forget(id: u64, cx: &mut App) {
    let downloads = cx.global_mut::<Downloads>();
    downloads.items.retain(|item| item.id != id || item.status == Status::Running);
    downloads.save();
    cx.refresh_windows();
}

async fn poll(cx: &mut AsyncApp) {
    loop {
        cx.background_executor().timer(PROGRESS_EVERY).await;
        let running = cx.update_global::<Downloads, _>(|downloads, _| {
            for item in downloads.items.iter_mut() {
                if let Some(handle) = &item.handle {
                    let (received, total) = handle.progress();
                    item.received = received;
                    item.total = total;
                }
            }
            let running = downloads.running().count();
            if running == 0 {
                downloads.polling = false;
            }
            running
        });
        cx.refresh();
        if running == 0 {
            break;
        }
    }
}

/// Marks a file as downloaded from the internet, as Safari does, so macOS
/// checks it before it first opens.
fn mark_quarantined(path: &Path) {
    let seconds = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|elapsed| elapsed.as_secs())
        .unwrap_or_default();
    let _ = std::process::Command::new("/usr/bin/xattr")
        .args(["-w", "com.apple.quarantine", &format!("0081;{seconds:08x};Sail;")])
        .arg(path)
        .status();
}

/// Opens a downloaded file with its app.
pub fn open(path: &Path) {
    let _ = std::process::Command::new("/usr/bin/open").arg(path).status();
}

/// Shows a downloaded file in the Finder.
pub fn reveal(path: &Path) {
    let _ = std::process::Command::new("/usr/bin/open").arg("-R").arg(path).status();
}

pub fn open_folder() {
    let _ = std::process::Command::new("/usr/bin/open")
        .arg(sail_webkit::downloads_dir())
        .status();
}
