//! Downloads on Windows. WebView2 decides that a response becomes a
//! download and tells Sail (`DownloadStarting`); Sail picks where the file
//! goes (or asks, with «Salva con nome»), hides WebView2's own little list,
//! and follows the download in its own panel, as on the Mac.
//!
//! A paused download stays with WebView2, which goes on with it on
//! `Resume`: what the app keeps «to go on» is only its number here.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::fmt;
use std::path::{Path, PathBuf};

use sail_core::TabId;
use webview2_com::Microsoft::Web::WebView2::Win32::*;
use webview2_com::{StateChangedEventHandler, take_pwstr};
use windows::Win32::Foundation::HWND;
use windows::core::{BOOL, HSTRING, PWSTR};

use crate::{Sink, WebEvent};

thread_local! {
    static FOLDER: RefCell<Option<PathBuf>> = const { RefCell::new(None) };
    static ASK_WHERE: Cell<bool> = const { Cell::new(false) };
    static NEXT: Cell<u64> = const { Cell::new(1) };
    /// The downloads WebView2 is still on, running or paused, with their
    /// files, by Sail's number.
    static OPERATIONS: RefCell<HashMap<u64, (ICoreWebView2DownloadOperation, PathBuf)>> = RefCell::new(HashMap::new());
}

/// A download Sail follows.
#[derive(Clone)]
pub struct Download {
    pub id: u64,
    operation: ICoreWebView2DownloadOperation,
}

impl Download {
    /// Bytes received and expected (`-1` when unknown).
    pub fn progress(&self) -> (i64, i64) {
        let (mut received, mut total) = (0, 0);
        // SAFETY: two numbers to write, as WebView2 wants.
        unsafe {
            let _ = self.operation.BytesReceived(&mut received);
            let _ = self.operation.TotalBytesToReceive(&mut total);
        }
        (received, if total > 0 { total } else { -1 })
    }

    pub fn cancel(&self) {
        // SAFETY: the download is WebView2's, still alive.
        let _ = unsafe { self.operation.Cancel() };
    }

    /// Pauses it; `done` gets what is needed to go on (a moment later, as
    /// on the Mac: the app is in the middle of an update).
    pub fn pause(&self, done: impl FnOnce(Option<Vec<u8>>) + 'static) {
        // SAFETY: as above.
        let paused = unsafe { self.operation.Pause() }.is_ok();
        let id = self.id;
        crate::later::later(move || done(paused.then(|| to_go_on(id))));
    }
}

impl fmt::Debug for Download {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.debug_struct("Download").field("id", &self.id).finish()
    }
}

impl PartialEq for Download {
    fn eq(&self, other: &Self) -> bool {
        self.id == other.id
    }
}

/// What the app keeps to go on with a paused download: its number.
fn to_go_on(id: u64) -> Vec<u8> {
    id.to_le_bytes().to_vec()
}

/// A response of the tab `tab` became a download: Sail's name in the
/// downloads' folder (or the one chosen in «Salva con nome»), followed in
/// Sail's panel instead of WebView2's.
pub(crate) fn starting(args: &ICoreWebView2DownloadStartingEventArgs, tab: TabId, owner: HWND, sink: &Sink) -> windows::core::Result<()> {
    // SAFETY: the event's arguments, alive through the handler (and
    // through the deferral, while «Salva con nome» waits).
    unsafe {
        let operation = args.DownloadOperation()?;
        args.SetHandled(true)?;
        let mut suggested = PWSTR::null();
        args.ResultFilePath(&mut suggested)?;
        let suggested = PathBuf::from(take_pwstr(suggested));
        let name = suggested.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_else(|| "download".into());
        let path = sail_core::downloads::unique_destination(&downloads_dir(), &name, taken);
        let id = NEXT.with(|next| next.replace(next.get() + 1));
        if !ASK_WHERE.with(Cell::get) {
            args.SetResultFilePath(&HSTRING::from(path.as_os_str()))?;
            follow(operation, id, tab, path, sink);
            return Ok(());
        }
        let deferral = args.GetDeferral()?;
        let (args, sink, owner) = (args.clone(), sink.clone(), owner.0 as usize);
        crate::later::later(move || {
            match crate::dialogs::save_path(HWND(owner as *mut std::ffi::c_void), &path) {
                Some(path) => {
                    let _ = args.SetResultFilePath(&HSTRING::from(path.as_os_str()));
                    follow(operation, id, tab, path, &sink);
                }
                None => {
                    let _ = args.SetCancel(true);
                }
            }
            let _ = deferral.Complete();
        });
    }
    Ok(())
}

/// A name already used: a file there, or one a download is still writing
/// (WebView2 writes it under another name until the end).
fn taken(path: &Path) -> bool {
    path.exists() || OPERATIONS.with_borrow(|operations| operations.values().any(|(_, kept)| kept == path))
}

/// Tells the app about a download and follows it to its end.
fn follow(operation: ICoreWebView2DownloadOperation, id: u64, tab: TabId, path: PathBuf, sink: &Sink) {
    let events = sink.clone();
    let handler = StateChangedEventHandler::create(Box::new(move |operation, _| {
        let Some(operation) = operation else { return Ok(()) };
        let mut state = COREWEBVIEW2_DOWNLOAD_STATE::default();
        // SAFETY: the download is WebView2's, alive through the handler.
        unsafe { operation.State(&mut state)? };
        if state == COREWEBVIEW2_DOWNLOAD_STATE_COMPLETED {
            forget(id);
            events(WebEvent::DownloadFinished(id));
        } else if state == COREWEBVIEW2_DOWNLOAD_STATE_INTERRUPTED {
            let mut can = BOOL::default();
            // SAFETY: as above.
            unsafe { operation.CanResume(&mut can)? };
            let resume = can.as_bool().then(|| to_go_on(id));
            if resume.is_none() {
                forget(id);
            }
            events(WebEvent::DownloadFailed { id, resume });
        }
        Ok(())
    }));
    let mut token = 0;
    // SAFETY: as above; the handler lives as long as the download.
    let _ = unsafe { operation.add_StateChanged(&handler, &mut token) };
    OPERATIONS.with_borrow_mut(|operations| operations.insert(id, (operation.clone(), path.clone())));
    sink(WebEvent::DownloadStarted { tab, download: Download { id, operation } });
    sink(WebEvent::DownloadNamed { id, path });
}

fn forget(id: u64) {
    OPERATIONS.with_borrow_mut(|operations| operations.remove(&id));
}

/// Starts a paused download again, as on the Mac: WebView2 keeps the
/// download itself, so neither the profile nor the data are needed.
pub fn resume_download(_profile: Option<&str>, _data: &[u8], id: u64, sink: Sink) {
    resume(id, &sink);
}

/// Goes on with the paused download `id`; `sink` hears it start again, or
/// stop for good when WebView2 no longer has it.
pub(crate) fn resume(id: u64, sink: &Sink) {
    let operation = OPERATIONS.with_borrow(|operations| operations.get(&id).map(|(operation, _)| operation.clone()));
    // SAFETY: the download is WebView2's, still alive.
    match operation.filter(|operation| unsafe { operation.Resume() }.is_ok()) {
        Some(operation) => sink(WebEvent::DownloadResumed(Download { id, operation })),
        None => {
            forget(id);
            sink(WebEvent::DownloadFailed { id, resume: None });
        }
    }
}

/// Where downloads go: the folder chosen in the settings, if it still
/// exists, or the user's `Download` folder.
pub fn downloads_dir() -> PathBuf {
    FOLDER
        .with_borrow(|folder| folder.clone())
        .filter(|folder| folder.is_dir())
        .unwrap_or_else(|| std::env::var_os("USERPROFILE").map(PathBuf::from).unwrap_or_default().join("Downloads"))
}

/// Whether to ask where to save each download.
pub fn set_ask_where(ask: bool) {
    ASK_WHERE.with(|kept| kept.set(ask));
}

/// The folder chosen in the settings, or `None` for the usual one.
pub fn set_download_folder(folder: Option<PathBuf>) {
    FOLDER.with_borrow_mut(|kept| *kept = folder);
}
