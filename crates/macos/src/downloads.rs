//! Downloads: WebKit hands Sail a `WKDownload`; Sail picks where it goes
//! and reports how it is doing.

#![allow(unused_unsafe)]

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::fmt;
use std::path::PathBuf;
use std::ptr::NonNull;
use std::sync::atomic::{AtomicU64, Ordering};

use objc2::rc::Retained;
use objc2::runtime::{AnyObject, NSObject, NSObjectProtocol, ProtocolObject};
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, Message, define_class, msg_send};
use objc2_app_kit::{NSApplication, NSSavePanel, NSWindow};
use block2::RcBlock;
use objc2_foundation::{NSData, NSError, NSRect, NSString, NSURL, NSURLResponse};
use objc2_web_kit::{WKDownload, WKDownloadDelegate, WKWebView, WKWebViewConfiguration};

use crate::{Sink, WebEvent};

static NEXT_DOWNLOAD: AtomicU64 = AtomicU64::new(1);

thread_local! {
    /// Each download asks where to save it, instead of going to Downloads.
    static ASK_WHERE: Cell<bool> = const { Cell::new(false) };
    /// The folder the author chose for downloads, if any.
    static FOLDER: RefCell<Option<PathBuf>> = const { RefCell::new(None) };
}

/// Whether each download should ask where to save the file.
pub fn set_ask_where(ask: bool) {
    ASK_WHERE.with(|cell| cell.set(ask));
}

/// Where downloads go: a folder of the author's, or `~/Downloads`.
pub fn set_download_folder(folder: Option<PathBuf>) {
    FOLDER.with_borrow_mut(|kept| *kept = folder);
}

thread_local! {
    /// Pages never shown, one for each profile, that start paused
    /// downloads again: the tab a download came from is often closed.
    static RESUMERS: RefCell<HashMap<String, Retained<WKWebView>>> = RefCell::default();
}

/// Starts a paused download again, in the profile it came from (`None`:
/// Sail's own); `sink` hears it as `id`. No tab is needed.
pub fn resume_download(profile: Option<&str>, data: &[u8], id: u64, sink: Sink) {
    let Some(mtm) = MainThreadMarker::new() else { return };
    let view = RESUMERS.with_borrow_mut(|views| {
        views
            .entry(profile.unwrap_or_default().to_string())
            .or_insert_with(|| unsafe {
                let config = WKWebViewConfiguration::new(mtm);
                if let Some(store) = profile.and_then(|profile| crate::mac::data_store(profile, mtm)) {
                    config.setWebsiteDataStore(&store);
                }
                WKWebView::initWithFrame_configuration(WKWebView::alloc(mtm), NSRect::ZERO, &config)
            })
            .clone()
    });
    let handler = RcBlock::new(move |download: NonNull<WKDownload>| {
        // SAFETY: WebKit passes the new download alive.
        let download = unsafe { download.as_ref() };
        let download = Download::adopt_as(download, id, sink.clone());
        sink(WebEvent::DownloadResumed(download));
    });
    unsafe { view.resumeDownloadFromResumeData_completionHandler(&NSData::with_bytes(data), &handler) };
}

thread_local! {
    /// The data each download first stopped with, by Sail's number.
    static FIRST_STOP: RefCell<HashMap<u64, Vec<u8>>> = RefCell::default();
}

/// What a stopped download goes on with: always the data of its first
/// stop. A later one keeps the `Range` of the resume before it, and the
/// system adds the length of the file on disk to that, skipping a piece of
/// the file (macOS 27); the first has no `Range`, so the system starts
/// where the file on disk ends.
fn resume_data(id: u64, data: Vec<u8>) -> Vec<u8> {
    FIRST_STOP.with_borrow_mut(|kept| kept.entry(id).or_insert(data).clone())
}

/// The download is over: nothing to go on with any more.
fn forget_stops(id: u64) {
    FIRST_STOP.with_borrow_mut(|kept| kept.remove(&id));
}

/// Lets a private window's page for resuming go with its store.
pub(crate) fn forget_resumer(profile: &str) {
    RESUMERS.with_borrow_mut(|views| views.remove(profile));
}

/// WebKit's question of where a download goes: answered with a file
/// address, or null to stop it.
type Completion = RcBlock<dyn Fn(*mut NSURL)>;

pub struct DownloadIvars {
    id: u64,
    sink: Sink,
    /// The window the download came from, where its questions are asked.
    window: RefCell<Option<Retained<NSWindow>>>,
    /// A download of Claude's page: the user says yes first.
    claude: Cell<bool>,
    /// The question waiting for the user (where to save, Claude's yes), to
    /// end it when the download is stopped meanwhile.
    question: RefCell<Option<Question>>,
    /// Stopped while a question waited: whatever the answer, no file.
    stopped: Cell<bool>,
    /// Where to save, waiting for its turn: the name Sail would pick, and
    /// WebKit's question to answer.
    save: RefCell<Option<(PathBuf, Completion)>>,
}

/// A question a download waits on: Claude's yes, a sheet on the window;
/// where to save, macOS's save panel (as a sheet it answered «Save» by
/// itself at once, on macOS 27); or its turn for that panel.
enum Question {
    Sheet { window: Retained<NSWindow>, sheet: Retained<NSWindow> },
    Panel(Retained<NSSavePanel>),
    Queued,
}

thread_local! {
    /// Downloads waiting to ask where to save: one panel at a time, the
    /// others after it, in order.
    static SAVE_QUEUE: RefCell<std::collections::VecDeque<Retained<DownloadDelegate>>> = RefCell::default();
    /// Whether a save panel is open now.
    static SAVE_OPEN: Cell<bool> = const { Cell::new(false) };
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
            if self.ivars().stopped.get() {
                return completion.call((std::ptr::null_mut(),));
            }
            if self.ivars().claude.get()
                && let Some(window) = self.asking_window()
            {
                let this = self.retain();
                let name = suggested.to_string();
                let alert = crate::dialogs::ask_yes_no(
                    &window,
                    "Claude vuole scaricare un file",
                    &format!("«{name}» andrà nella cartella dei download."),
                    "Scarica",
                    "Non scaricare",
                    move |yes| {
                        this.ivars().question.replace(None);
                        if !yes || this.ivars().stopped.get() {
                            completion.call((std::ptr::null_mut(),));
                        } else if ASK_WHERE.with(Cell::get) {
                            this.ask_where(&path, completion);
                        } else {
                            this.go_to(path, &completion);
                        }
                    },
                );
                if let Some(alert) = alert {
                    self.ivars().question.replace(Some(Question::Sheet { window, sheet: alert.window() }));
                }
                return;
            }
            if ASK_WHERE.with(Cell::get) {
                return self.ask_where(&path, completion);
            }
            self.go_to(path, &completion);
        }

        #[unsafe(method(downloadDidFinish:))]
        fn did_finish(&self, _download: &WKDownload) {
            forget_stops(self.ivars().id);
            (self.ivars().sink)(WebEvent::DownloadFinished(self.ivars().id));
        }

        #[unsafe(method(download:didFailWithError:resumeData:))]
        fn did_fail(&self, _download: &WKDownload, _error: &NSError, resume: Option<&NSData>) {
            let id = self.ivars().id;
            let resume = resume.map(|data| resume_data(id, data.to_vec()));
            if resume.is_none() {
                forget_stops(id);
            }
            (self.ivars().sink)(WebEvent::DownloadFailed { id, resume });
        }
    }
);

impl DownloadDelegate {
    fn go_to(&self, path: PathBuf, completion: &Completion) {
        let url = NSURL::fileURLWithPath(&NSString::from_str(&path.to_string_lossy()));
        (self.ivars().sink)(WebEvent::DownloadNamed {
            id: self.ivars().id,
            path,
        });
        completion.call((Retained::as_ptr(&url).cast_mut(),));
    }

    /// Where to ask: the window the download came from, still open, or the
    /// app's window in front.
    fn asking_window(&self) -> Option<Retained<NSWindow>> {
        let kept = self.ivars().window.borrow().clone().filter(|window| window.isVisible());
        kept.or_else(|| {
            let mtm = MainThreadMarker::new()?;
            let app = NSApplication::sharedApplication(mtm);
            app.keyWindow().or_else(|| app.mainWindow())
        })
    }

    /// macOS's save panel, starting from the name Sail would pick: now, or
    /// after the panel open for another download. A cancel stops it.
    fn ask_where(&self, suggested: &std::path::Path, completion: Completion) {
        self.ivars().save.replace(Some((suggested.to_path_buf(), completion)));
        self.ivars().question.replace(Some(Question::Queued));
        SAVE_QUEUE.with_borrow_mut(|queue| queue.push_back(self.retain()));
        next_save_panel();
    }

    /// Opens this download's save panel, in front.
    fn open_save_panel(&self) {
        let Some(mtm) = MainThreadMarker::new() else { return };
        let Some((suggested, completion)) = self.ivars().save.borrow_mut().take() else {
            return next_save_panel();
        };
        let panel = NSSavePanel::savePanel(mtm);
        if let Some(name) = suggested.file_name() {
            panel.setNameFieldStringValue(&NSString::from_str(&name.to_string_lossy()));
        }
        let folder = NSURL::fileURLWithPath(&NSString::from_str(&downloads_dir().to_string_lossy()));
        panel.setDirectoryURL(Some(&folder));
        let this = self.retain();
        let chosen = panel.clone();
        let completion = RefCell::new(Some(completion));
        let handler = block2::RcBlock::new(move |response: objc2_app_kit::NSModalResponse| {
            let Some(completion) = completion.borrow_mut().take() else { return };
            this.ivars().question.replace(None);
            let path = (response == 1 && !this.ivars().stopped.get())
                .then(|| chosen.URL())
                .flatten()
                .and_then(|url| url.path())
                .map(|path| PathBuf::from(path.to_string()));
            match path {
                Some(path) => this.go_to(path, &completion),
                None => completion.call((std::ptr::null_mut(),)),
            }
            SAVE_OPEN.set(false);
            next_save_panel();
        });
        SAVE_OPEN.set(true);
        self.ivars().question.replace(Some(Question::Panel(panel.clone())));
        // In front of the app, and the app in front: a panel behind the
        // windows leaves the download waiting unseen.
        NSApplication::sharedApplication(mtm).activate();
        panel.beginWithCompletionHandler(&handler);
        panel.makeKeyAndOrderFront(None);
    }

    /// The download is stopped while a question waits: the question goes,
    /// and its answer, whatever it is, stops the download. Whether there
    /// was one.
    fn end_question(&self) -> bool {
        self.ivars().stopped.set(true);
        let Some(question) = self.ivars().question.borrow_mut().take() else { return false };
        match question {
            Question::Sheet { window, sheet } => window.endSheet_returnCode(&sheet, objc2_app_kit::NSModalResponseCancel),
            // SAFETY: the panel is alive, and cancelling it is its own button.
            Question::Panel(panel) => unsafe { panel.cancel(None) },
            // Its turn had not come: out of the queue, and no file.
            Question::Queued => {
                SAVE_QUEUE.with_borrow_mut(|queue| queue.retain(|waiting| !std::ptr::eq(&**waiting, self)));
                if let Some((_, completion)) = self.ivars().save.borrow_mut().take() {
                    completion.call((std::ptr::null_mut(),));
                }
            }
        }
        true
    }
}

/// The next save panel, if none is open.
fn next_save_panel() {
    if SAVE_OPEN.get() {
        return;
    }
    if let Some(next) = SAVE_QUEUE.with_borrow_mut(std::collections::VecDeque::pop_front) {
        next.open_save_panel();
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
    /// Takes over a download WebKit just started, from a page of `window`;
    /// a download of Claude's page asks the user first.
    pub(crate) fn adopt_from(download: &WKDownload, sink: Sink, window: Option<Retained<NSWindow>>, claude: bool) -> Self {
        let adopted = Self::adopt_as(download, NEXT_DOWNLOAD.fetch_add(1, Ordering::Relaxed), sink);
        adopted._delegate.ivars().window.replace(window);
        adopted._delegate.ivars().claude.set(claude);
        adopted
    }

    /// Takes over a download, under the number Sail knows it by: a resumed
    /// one keeps its own.
    pub(crate) fn adopt_as(download: &WKDownload, id: u64, sink: Sink) -> Self {
        let mtm = MainThreadMarker::new().expect("downloads start on the main thread");
        let delegate = DownloadDelegate::alloc(mtm).set_ivars(DownloadIvars {
            id,
            sink,
            window: RefCell::default(),
            claude: Cell::new(false),
            question: RefCell::default(),
            stopped: Cell::new(false),
            save: RefCell::default(),
        });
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

    /// Stops the download for good. One still waiting for an answer (where
    /// to save, Claude's yes) loses its question, which stops it.
    pub fn cancel(&self) {
        forget_stops(self.id);
        if self._delegate.end_question() {
            return;
        }
        unsafe { self.download.cancel(None) };
    }

    /// Stops the download and keeps what WebKit needs to go on later. One
    /// still waiting for an answer has nothing to go on with: it stops for
    /// good. WebKit may answer within the call: `done` must not count on
    /// running later.
    pub fn pause(&self, done: impl FnOnce(Option<Vec<u8>>) + 'static) {
        if self._delegate.end_question() {
            return done(None);
        }
        let id = self.id;
        let done = RefCell::new(Some(done));
        let handler = block2::RcBlock::new(move |data: *mut NSData| {
            if let Some(done) = done.borrow_mut().take() {
                // SAFETY: WebKit passes the data alive, or null.
                done(unsafe { data.as_ref() }.map(|data| resume_data(id, data.to_vec())));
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
