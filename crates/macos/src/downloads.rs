//! Downloads: WebKit hands Sail a `WKDownload`; Sail picks where it goes
//! and reports how it is doing.

#![allow(unused_unsafe)]

use std::fmt;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};

use objc2::rc::Retained;
use objc2::runtime::{AnyObject, NSObject, NSObjectProtocol, ProtocolObject};
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, Message, define_class, msg_send};
use objc2_foundation::{NSData, NSError, NSString, NSURL, NSURLResponse};
use objc2_web_kit::{WKDownload, WKDownloadDelegate};

use crate::{Sink, WebEvent};

static NEXT_DOWNLOAD: AtomicU64 = AtomicU64::new(1);

thread_local! {
    /// Each download asks where to save it, instead of going to Downloads.
    static ASK_WHERE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// The folder the author chose for downloads, if any.
    static FOLDER: std::cell::RefCell<Option<PathBuf>> = const { std::cell::RefCell::new(None) };
}

/// Whether each download should ask where to save the file.
pub fn set_ask_where(ask: bool) {
    ASK_WHERE.with(|cell| cell.set(ask));
}

/// Where downloads go: a folder of the author's, or `~/Downloads`.
pub fn set_download_folder(folder: Option<PathBuf>) {
    FOLDER.with_borrow_mut(|kept| *kept = folder);
}

pub struct DownloadIvars {
    id: u64,
    sink: Sink,
    /// A download of Claude's page: the window that asks the user first.
    asking: std::cell::RefCell<Option<Retained<objc2_app_kit::NSWindow>>>,
}

define_class!(
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "SailDownloadDelegate"]
    #[ivars = DownloadIvars]
    struct DownloadDelegate;

    unsafe impl NSObjectProtocol for DownloadDelegate {}

    unsafe impl WKDownloadDelegate for DownloadDelegate {
        #[unsafe(method(download:decideDestinationUsingResponse:suggestedFilename:completionHandler:))]
        fn decide_destination(
            &self,
            _download: &WKDownload,
            _response: &NSURLResponse,
            suggested: &NSString,
            completion: &block2::DynBlock<dyn Fn(*mut NSURL)>,
        ) {
            let path = sail_core::downloads::unique_destination(
                &downloads_dir(),
                &suggested.to_string(),
                |path| path.exists(),
            );
            let completion = completion.copy();
            if let Some(window) = self.ivars().asking.borrow_mut().take() {
                let this = self.retain();
                let name = suggested.to_string();
                crate::dialogs::ask_yes_no(
                    &window,
                    "Claude vuole scaricare un file",
                    &format!("«{name}» andrà nella cartella dei download."),
                    "Scarica",
                    "Non scaricare",
                    move |yes| {
                        if !yes {
                            completion.call((std::ptr::null_mut(),));
                        } else if ASK_WHERE.with(std::cell::Cell::get) {
                            this.ask_where(&path, completion);
                        } else {
                            this.go_to(path, &completion);
                        }
                    },
                );
                return;
            }
            if ASK_WHERE.with(std::cell::Cell::get) {
                return self.ask_where(&path, completion);
            }
            self.go_to(path, &completion);
        }

        #[unsafe(method(downloadDidFinish:))]
        fn did_finish(&self, _download: &WKDownload) {
            (self.ivars().sink)(WebEvent::DownloadFinished(self.ivars().id));
        }

        #[unsafe(method(download:didFailWithError:resumeData:))]
        fn did_fail(&self, _download: &WKDownload, _error: &NSError, resume: Option<&NSData>) {
            (self.ivars().sink)(WebEvent::DownloadFailed {
                id: self.ivars().id,
                resume: resume.map(|data| data.to_vec()),
            });
        }
    }
);

impl DownloadDelegate {
    fn go_to(&self, path: PathBuf, completion: &block2::RcBlock<dyn Fn(*mut NSURL)>) {
        let url = NSURL::fileURLWithPath(&NSString::from_str(&path.to_string_lossy()));
        (self.ivars().sink)(WebEvent::DownloadNamed {
            id: self.ivars().id,
            path,
        });
        completion.call((Retained::as_ptr(&url).cast_mut(),));
    }

    /// The save panel of macOS, starting from the name Sail would pick; a
    /// cancel stops the download.
    fn ask_where(&self, suggested: &std::path::Path, completion: block2::RcBlock<dyn Fn(*mut NSURL)>) {
        let Some(mtm) = MainThreadMarker::new() else { return };
        let panel = objc2_app_kit::NSSavePanel::savePanel(mtm);
        if let Some(name) = suggested.file_name() {
            panel.setNameFieldStringValue(&NSString::from_str(&name.to_string_lossy()));
        }
        let folder = NSURL::fileURLWithPath(&NSString::from_str(&downloads_dir().to_string_lossy()));
        panel.setDirectoryURL(Some(&folder));
        let this = self.retain();
        let chosen = panel.clone();
        let completion = std::cell::RefCell::new(Some(completion));
        let handler = block2::RcBlock::new(move |response: objc2_app_kit::NSModalResponse| {
            let Some(completion) = completion.borrow_mut().take() else { return };
            let path = (response == 1)
                .then(|| chosen.URL())
                .flatten()
                .and_then(|url| url.path())
                .map(|path| PathBuf::from(path.to_string()));
            match path {
                Some(path) => this.go_to(path, &completion),
                None => completion.call((std::ptr::null_mut(),)),
            }
        });
        panel.beginWithCompletionHandler(&handler);
    }
}

/// A download in progress, kept alive by whoever holds it.
#[derive(Clone)]
pub struct Download {
    pub id: u64,
    download: Retained<WKDownload>,
    _delegate: Retained<DownloadDelegate>,
}

impl Download {
    /// Takes over a download WebKit just started; with a window, the user
    /// is asked there before it goes on (a download of Claude's page).
    pub(crate) fn adopt_asking(download: &WKDownload, sink: Sink, asking: Option<Retained<objc2_app_kit::NSWindow>>) -> Self {
        let adopted = Self::adopt_as(download, NEXT_DOWNLOAD.fetch_add(1, Ordering::Relaxed), sink);
        adopted._delegate.ivars().asking.replace(asking);
        adopted
    }

    /// Takes over a download, under the number Sail knows it by: a resumed
    /// one keeps its own.
    pub(crate) fn adopt_as(download: &WKDownload, id: u64, sink: Sink) -> Self {
        let mtm = MainThreadMarker::new().expect("downloads start on the main thread");
        let delegate = DownloadDelegate::alloc(mtm).set_ivars(DownloadIvars { id, sink, asking: Default::default() });
        let delegate: Retained<DownloadDelegate> = unsafe { msg_send![super(delegate), init] };
        unsafe { download.setDelegate(Some(ProtocolObject::from_ref(&*delegate))) };
        Self {
            id,
            download: download.retain(),
            _delegate: delegate,
        }
    }

    /// Bytes received and expected; the total is unknown (−1) for some
    /// servers.
    pub fn progress(&self) -> (i64, i64) {
        unsafe {
            let progress: *mut AnyObject = msg_send![&*self.download, progress];
            let Some(progress) = progress.as_ref() else {
                return (0, -1);
            };
            let done: i64 = msg_send![progress, completedUnitCount];
            let total: i64 = msg_send![progress, totalUnitCount];
            (done, total)
        }
    }

    pub fn cancel(&self) {
        unsafe { self.download.cancel(None) };
    }

    /// Stops the download and keeps what WebKit needs to go on later.
    pub fn pause(&self, done: impl FnOnce(Option<Vec<u8>>) + 'static) {
        let done = std::cell::RefCell::new(Some(done));
        let handler = block2::RcBlock::new(move |data: *mut NSData| {
            if let Some(done) = done.borrow_mut().take() {
                // SAFETY: WebKit passes the data alive, or null.
                done(unsafe { data.as_ref() }.map(|data| data.to_vec()));
            }
        });
        unsafe { self.download.cancel(Some(&handler)) };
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

/// The folder downloads go to: the one chosen while it is there, else
/// `~/Downloads`.
pub fn downloads_dir() -> PathBuf {
    if let Some(folder) = FOLDER.with_borrow(Clone::clone).filter(|folder| folder.is_dir()) {
        return folder;
    }
    let home = std::env::var_os("HOME").map(PathBuf::from).unwrap_or_default();
    home.join("Downloads")
}
