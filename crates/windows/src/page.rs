//! The page of each tab on Windows: a WebView2 in a child window of the
//! window GPUI draws, and the events Sail needs back from it.
//!
//! WebView2 makes its views asynchronously: first the environment (one for
//! all of Sail, its data in `WebView2` under Sail's local data), then a
//! controller for each tab. A `WebView` exists at once and keeps what it is
//! asked (the address, where it stands, whether it shows, the zoom) until
//! its controller arrives, then hands it over.
//!
//! What WebKit gives the Mac's crate and WebView2 does not (the saved
//! history of a tab, the camera in use) answers as if there were nothing;
//! the developer tools' data comes with phase 6 of `docs/PIANO-WINDOWS.md`.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::ffi::c_void;
use std::fmt;
use std::path::PathBuf;
use std::ptr::NonNull;
use std::rc::{Rc, Weak};

use sail_core::{MediaState, TabId};
use webview2_com::Microsoft::Web::WebView2::Win32::*;
use webview2_com::{
    AcceleratorKeyPressedEventHandler, AddScriptToExecuteOnDocumentCreatedCompletedHandler, CapturePreviewCompletedHandler,
    CallDevToolsProtocolMethodCompletedHandler, ClearBrowsingDataCompletedHandler, ContentLoadingEventHandler,
    ContextMenuRequestedEventHandler, CustomItemSelectedEventHandler,
    CoreWebView2EnvironmentOptions, CreateCoreWebView2ControllerCompletedHandler,
    CreateCoreWebView2EnvironmentCompletedHandler, DOMContentLoadedEventHandler, DownloadStartingEventHandler, DocumentTitleChangedEventHandler,
    ExecuteScriptCompletedHandler, HistoryChangedEventHandler, NavigationCompletedEventHandler,
    NavigationStartingEventHandler, NewWindowRequestedEventHandler, PermissionRequestedEventHandler, ProcessInfosChangedEventHandler,
    PrintToPdfCompletedHandler, ProcessFailedEventHandler, SourceChangedEventHandler, WebMessageReceivedEventHandler,
    WebResourceRequestedEventHandler, WindowCloseRequestedEventHandler, take_pwstr,
};
use windows::Win32::Foundation::{HWND, POINT, RECT};
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::Input::KeyboardAndMouse::SetFocus;
use windows::Win32::UI::Shell::SHCreateMemStream;
use windows::core::{BOOL, HSTRING, Interface, PCWSTR, PWSTR};

use sail_core::navigation::Failure;
use sail_core::sites::Permission;

use crate::{PermissionRequest, Sink, WebEvent, parse_login, parse_media, parse_message, scripts};

/// How long a navigation cut off waits for a download before its error
/// page, in milliseconds.
const CUT_OFF_WAIT: u32 = 400;

/// How long a page asked to hide waits for its capture, at most, in
/// milliseconds.
const CAPTURE_WAIT: u32 = 300;

/// The width of the tabs' pictures, in pixels.
const SNAPSHOT_WIDTH: u32 = 560;

/// How Sail's scripts reach Sail on Windows. (They share the page's own
/// world here: an isolated world comes with the developer tools' protocol.)
const POST: &str = "window.chrome.webview.postMessage";

// MARK: The environment

/// Something to do with the environment once it is ready.
type Then = Box<dyn FnOnce(&ICoreWebView2Environment)>;
type Waiting = Vec<Then>;

enum Environment {
    Starting(Waiting),
    Ready(ICoreWebView2Environment),
    Failed,
}

thread_local! {
    static ENVIRONMENT: RefCell<Option<Environment>> = const { RefCell::new(None) };
}

/// Where WebView2 keeps the sites' data: beside Sail's own trial data with
/// `SAIL_DATA_DIR`, so a trial never touches the real accesses.
fn user_data_folder() -> PathBuf {
    match std::env::var_os("SAIL_DATA_DIR") {
        Some(dir) => PathBuf::from(dir).join("WebView2"),
        None => crate::files::local_home().join("Sail").join("WebView2"),
    }
}

/// Runs `then` with the environment, once it is ready.
fn with_environment(then: impl FnOnce(&ICoreWebView2Environment) + 'static) {
    let mut then: Option<Then> = Some(Box::new(then));
    let (ready, start) = ENVIRONMENT.with_borrow_mut(|state| match state {
        Some(Environment::Ready(environment)) => (Some(environment.clone()), false),
        Some(Environment::Starting(waiting)) => {
            waiting.extend(then.take());
            (None, false)
        }
        Some(Environment::Failed) => (None, false),
        None => {
            *state = Some(Environment::Starting(then.take().into_iter().collect()));
            (None, true)
        }
    });
    if let (Some(environment), Some(then)) = (ready, then) {
        then(&environment);
    }
    if start {
        start_environment();
    }
}

/// Shows or hides the page as Sail last asked.
fn apply_visible(inner: &Inner) {
    if let Some(controller) = inner.controller.borrow().as_ref() {
        // SAFETY: a live controller.
        let _ = unsafe { controller.SetIsVisible(inner.visible.get()) };
    }
}

/// The capture for the preview is over (or took too long): a page that
/// was asked to hide meanwhile hides now.
fn captured(inner: &Inner) {
    inner.capturing.set(false);
    if inner.hide_pending.replace(false) && !inner.visible.get() {
        apply_visible(inner);
    }
}

/// What a stream in memory holds, from its start.
fn read_stream(stream: &windows::Win32::System::Com::IStream) -> Option<Vec<u8>> {
    use windows::Win32::System::Com::{STREAM_SEEK_END, STREAM_SEEK_SET};
    // SAFETY: Windows' own stream; the buffer is as large as it says.
    unsafe {
        let mut size = 0u64;
        stream.Seek(0, STREAM_SEEK_END, Some(&mut size)).ok()?;
        stream.Seek(0, STREAM_SEEK_SET, None).ok()?;
        let mut bytes = vec![0u8; usize::try_from(size).ok()?];
        let mut read = 0u32;
        stream.Read(bytes.as_mut_ptr().cast(), u32::try_from(size).ok()?, Some(&mut read)).ok().ok()?;
        bytes.truncate(read as usize);
        Some(bytes)
    }
}

/// WebView2's processes working for Sail, with what each does
/// (`browser`, `renderer`, `gpu`, `utility`), as WebView2 last listed them:
/// kept here for the memory log, which reads it from another thread.
static ENGINE_PROCESSES: std::sync::Mutex<Vec<(i32, &'static str)>> = std::sync::Mutex::new(Vec::new());

pub(crate) fn engine_processes() -> Vec<(i32, &'static str)> {
    ENGINE_PROCESSES.lock().map(|list| list.clone()).unwrap_or_default()
}

/// Keeps the list of WebView2's processes, now and each time it changes.
fn follow_engine_processes(environment: &ICoreWebView2Environment) {
    let Ok(environment) = environment.cast::<ICoreWebView2Environment8>() else { return };
    list_engine_processes(&environment);
    let handler = ProcessInfosChangedEventHandler::create(Box::new(|environment, _| {
        if let Some(environment) = environment.and_then(|environment| environment.cast::<ICoreWebView2Environment8>().ok()) {
            list_engine_processes(&environment);
        }
        Ok(())
    }));
    let mut token = 0;
    // SAFETY: a live environment; the handler lives as long as Sail.
    let _ = unsafe { environment.add_ProcessInfosChanged(&handler, &mut token) };
}

fn list_engine_processes(environment: &ICoreWebView2Environment8) {
    let mut found = Vec::new();
    // SAFETY: WebView2's list, read in its bounds.
    unsafe {
        let Ok(list) = environment.GetProcessInfos() else { return };
        let mut count = 0;
        if list.Count(&mut count).is_err() {
            return;
        }
        for index in 0..count {
            let Ok(process) = list.GetValueAtIndex(index) else { continue };
            let (mut pid, mut kind) = (0, COREWEBVIEW2_PROCESS_KIND::default());
            if process.ProcessId(&mut pid).is_err() || process.Kind(&mut kind).is_err() {
                continue;
            }
            let kind = match kind {
                COREWEBVIEW2_PROCESS_KIND_BROWSER => "browser",
                COREWEBVIEW2_PROCESS_KIND_RENDERER => "renderer",
                COREWEBVIEW2_PROCESS_KIND_GPU => "gpu",
                _ => "utility",
            };
            found.push((pid, kind));
        }
    }
    if let Ok(mut list) = ENGINE_PROCESSES.lock() {
        *list = found;
    }
}

/// The environment, once it is ready.
fn ready_environment() -> Option<ICoreWebView2Environment> {
    ENVIRONMENT.with_borrow(|state| match state {
        Some(Environment::Ready(environment)) => Some(environment.clone()),
        _ => None,
    })
}

fn start_environment() {
    let options = CoreWebView2EnvironmentOptions::default();
    // SAFETY: the options are Sail's alone until they are handed over.
    unsafe {
        options.set_language("it-IT".into());
        options.set_are_browser_extensions_enabled(true);
    }
    let options: ICoreWebView2EnvironmentOptions = options.into();
    let folder = HSTRING::from(user_data_folder().as_os_str());
    let handler = CreateCoreWebView2EnvironmentCompletedHandler::create(Box::new(|result, environment| {
        let environment = result.ok().and(environment);
        let waiting = ENVIRONMENT.with_borrow_mut(|state| {
            let waiting = match state.take() {
                Some(Environment::Starting(waiting)) => waiting,
                _ => Vec::new(),
            };
            *state = Some(match &environment {
                Some(environment) => Environment::Ready(environment.clone()),
                None => Environment::Failed,
            });
            waiting
        });
        match environment {
            Some(environment) => {
                follow_engine_processes(&environment);
                for then in waiting {
                    then(&environment);
                }
            }
            None => eprintln!("sail: WebView2 non è partito (il runtime di WebView2 manca?)"),
        }
        Ok(())
    }));
    // SAFETY: the folder and the options live through the call.
    let started = unsafe { CreateCoreWebView2EnvironmentWithOptions(PCWSTR::null(), &folder, &options, &handler) };
    if let Err(error) = started {
        eprintln!("sail: WebView2 non parte: {error}");
        ENVIRONMENT.with_borrow_mut(|state| *state = Some(Environment::Failed));
    }
}

// MARK: What Sail does to the pages' addresses

thread_local! {
    /// The concentration's sites and the time it ends.
    static FOCUS: RefCell<Option<(Vec<String>, String)>> = const { RefCell::new(None) };
    /// Take the tracking parameters out, try https: as the settings say.
    static NAVIGATION: Cell<(bool, bool)> = const { Cell::new((true, true)) };
    /// Sites that did not answer on https, until Sail closes.
    static HTTP_ONLY: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
    /// Addresses Sail moved to https, to go back to http if they fail.
    static UPGRADED: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
    /// The live pages of each profile, to clear a profile's data.
    static VIEWS: RefCell<Vec<(String, Weak<Inner>)>> = const { RefCell::new(Vec::new()) };
}

fn host_of(address: &str) -> Option<String> {
    url::Url::parse(address).ok()?.host_str().map(|host| host.trim_start_matches("www.").to_string())
}

/// The site the focus keeps away that `address` belongs to, with the time
/// the focus ends.
fn kept_away(address: &str) -> Option<(String, String)> {
    let host = host_of(address)?;
    FOCUS.with_borrow(|focus| {
        let (sites, until) = focus.as_ref()?;
        let site = sites.iter().find(|site| sail_core::day::host_matches(&host, site))?;
        Some((site.clone(), until.clone()))
    })
}

/// `address` cleaned of its tracking parameters and moved to https, as the
/// settings say; `None` when it stays as it is.
fn better_address(address: &str, upgrade: bool) -> Option<String> {
    let (strip, https) = NAVIGATION.with(Cell::get);
    let mut better = if strip { sail_core::navigation::strip_tracking(address) } else { None };
    if https && upgrade {
        let current = better.clone().unwrap_or_else(|| address.to_string());
        let http_only = HTTP_ONLY.with_borrow(Clone::clone);
        if let Some(secure) = sail_core::navigation::https_upgrade(&current, &http_only) {
            UPGRADED.with_borrow_mut(|upgraded| upgraded.push(secure.clone()));
            better = Some(secure);
        }
    }
    better
}

/// What a failed navigation means for Sail's error page; `None` for the
/// ones Sail leaves alone (stopped, a sign-in to answer, a certificate,
/// whose page WebView2 shows itself with its way to go on).
fn failure_of(status: COREWEBVIEW2_WEB_ERROR_STATUS) -> Option<Failure> {
    Some(match status {
        COREWEBVIEW2_WEB_ERROR_STATUS_HOST_NAME_NOT_RESOLVED => Failure::NotFound,
        COREWEBVIEW2_WEB_ERROR_STATUS_DISCONNECTED => Failure::Offline,
        COREWEBVIEW2_WEB_ERROR_STATUS_TIMEOUT => Failure::TimedOut,
        COREWEBVIEW2_WEB_ERROR_STATUS_CANNOT_CONNECT | COREWEBVIEW2_WEB_ERROR_STATUS_SERVER_UNREACHABLE => Failure::Refused,
        COREWEBVIEW2_WEB_ERROR_STATUS_CONNECTION_ABORTED
        | COREWEBVIEW2_WEB_ERROR_STATUS_CONNECTION_RESET
        | COREWEBVIEW2_WEB_ERROR_STATUS_ERROR_HTTP_INVALID_SERVER_RESPONSE
        | COREWEBVIEW2_WEB_ERROR_STATUS_REDIRECT_FAILED
        | COREWEBVIEW2_WEB_ERROR_STATUS_UNEXPECTED_ERROR => Failure::Other,
        _ => return None,
    })
}

/// A failed navigation's status in words, for the small print of the error
/// page.
fn status_name(status: COREWEBVIEW2_WEB_ERROR_STATUS) -> &'static str {
    match status {
        COREWEBVIEW2_WEB_ERROR_STATUS_HOST_NAME_NOT_RESOLVED => "host name not resolved",
        COREWEBVIEW2_WEB_ERROR_STATUS_DISCONNECTED => "disconnected",
        COREWEBVIEW2_WEB_ERROR_STATUS_TIMEOUT => "timeout",
        COREWEBVIEW2_WEB_ERROR_STATUS_CANNOT_CONNECT => "cannot connect",
        COREWEBVIEW2_WEB_ERROR_STATUS_SERVER_UNREACHABLE => "server unreachable",
        COREWEBVIEW2_WEB_ERROR_STATUS_CONNECTION_ABORTED => "connection aborted",
        COREWEBVIEW2_WEB_ERROR_STATUS_CONNECTION_RESET => "connection reset",
        COREWEBVIEW2_WEB_ERROR_STATUS_ERROR_HTTP_INVALID_SERVER_RESPONSE => "invalid server response",
        COREWEBVIEW2_WEB_ERROR_STATUS_REDIRECT_FAILED => "redirect failed",
        _ => "unexpected error",
    }
}

/// Opens an address of another app (`mailto:`, `tel:`, `zoommtg:`…) with it.
fn open_elsewhere(address: &str) {
    use windows::Win32::UI::Shell::ShellExecuteW;
    use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
    // SAFETY: the strings live through the call.
    unsafe { ShellExecuteW(None, windows::core::w!("open"), &HSTRING::from(address), PCWSTR::null(), PCWSTR::null(), SW_SHOWNORMAL) };
}

// MARK: The view of a tab

/// What a page that opened another waits for: its new view, given back
/// through WebView2's request, then the request completed.
pub struct NewPageRequest {
    args: ICoreWebView2NewWindowRequestedEventArgs,
    deferral: ICoreWebView2Deferral,
}

/// A tab's page.
pub struct WebView {
    inner: Rc<Inner>,
}

struct Inner {
    tab: TabId,
    host: HWND,
    sink: Sink,
    controller: RefCell<Option<ICoreWebView2Controller>>,
    view: RefCell<Option<ICoreWebView2>>,
    /// The address asked before the view was ready.
    waiting_url: RefCell<Option<String>>,
    bounds: Cell<Option<RECT>>,
    visible: Cell<bool>,
    loading: Cell<bool>,
    progress: Cell<f64>,
    /// The view showed a page at least once.
    has_page: Cell<bool>,
    site_zoom: Cell<f64>,
    dock_scale: Cell<Option<f64>>,
    muted: Cell<bool>,
    /// What each frame's videos do, by the id its script picked.
    frames: RefCell<HashMap<String, MediaState>>,
    /// The profile's name and whether it is private, for the pages this
    /// one opens (they share its cookies).
    profile: (String, bool),
    /// The address of a page that failed or that the focus keeps away,
    /// shown while Sail's own page stands in for it.
    standing_in: RefCell<Option<String>>,
    /// Sail is loading its own page: the navigation that follows keeps
    /// `standing_in`.
    own_page: Cell<bool>,
    /// The page that opened this one is waiting for it to be ready.
    opener: RefCell<Option<NewPageRequest>>,
    /// WebView2's own user agent, to go back to.
    default_agent: RefCell<Option<String>>,
    /// The adblock's engines for this page's site (none: the adblock is
    /// off there).
    rules: RefCell<Vec<crate::RuleList>>,
    /// WebView2 already hands this page's requests to Sail.
    filtering: Cell<bool>,
    /// The page's own address, for the requests it makes.
    page_url: RefCell<String>,
    /// YouTube's and Twitch's scripts are wanted (the adblock is on for the
    /// site), and the ids WebView2 gave them.
    scriptlets: Cell<bool>,
    scriptlet_ids: RefCell<Vec<String>>,
    /// A navigation cut off, waiting a moment before its error page: when
    /// a response becomes a download, WebView2 cuts the navigation first
    /// and tells of the download after, and the page should stay.
    cut_off: RefCell<Option<String>>,
    /// The page is being captured for its tab's preview; it was asked to
    /// hide meanwhile.
    capturing: Cell<bool>,
    hide_pending: Cell<bool>,
    /// The window the pages this one opens go in, when not its own (an
    /// extension's popup opens them in Sail's window).
    pages_host: Cell<Option<HWND>>,
    /// What Sail's developer tools keep of the page.
    tools: Rc<crate::devtools::Tools>,
}

impl Drop for Inner {
    fn drop(&mut self) {
        if let Some(controller) = self.controller.borrow_mut().take() {
            // SAFETY: the controller is this tab's; closing it frees the page.
            let _ = unsafe { controller.Close() };
        }
    }
}

/// A page another page opened, with the view the engine already made for
/// it: it opens in a tab of its own, tied to its opener.
#[derive(Clone)]
pub struct NewPage(pub Rc<WebView>);

impl fmt::Debug for NewPage {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.debug_tuple("NewPage").field(&self.0.tab()).finish()
    }
}

impl PartialEq for NewPage {
    fn eq(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.0, &other.0)
    }
}

impl WebView {
    /// A tab's page in the window `host`, with the profile of its space:
    /// its own cookies and accesses (`private:<id>` keeps nothing on disk).
    pub fn new(tab: TabId, host: NonNull<c_void>, sink: Sink, profile: Option<&str>) -> Self {
        let profile = match profile {
            Some(profile) => match profile.strip_prefix("private:") {
                Some(id) => (id.to_string(), true),
                None => (profile.to_string(), false),
            },
            None => ("Sail".to_string(), false),
        };
        Self::make(tab, crate::hwnd(host), sink, profile, None)
    }

    /// The view of a page another page opened, in a tab of its own: made
    /// with the opener's profile and handed to WebView2's request, so the
    /// two know each other (`window.opener`).
    fn opened(tab: TabId, host: HWND, sink: Sink, profile: (String, bool), request: NewPageRequest) -> Self {
        Self::make(tab, host, sink, profile, Some(request))
    }

    fn make(tab: TabId, host: HWND, sink: Sink, profile: (String, bool), opener: Option<NewPageRequest>) -> Self {
        let inner = Rc::new(Inner {
            tab,
            host,
            sink: sink.clone(),
            controller: RefCell::new(None),
            view: RefCell::new(None),
            waiting_url: RefCell::new(None),
            bounds: Cell::new(None),
            visible: Cell::new(true),
            loading: Cell::new(false),
            progress: Cell::new(0.),
            has_page: Cell::new(false),
            site_zoom: Cell::new(1.),
            dock_scale: Cell::new(None),
            muted: Cell::new(false),
            frames: RefCell::new(HashMap::new()),
            profile: profile.clone(),
            standing_in: RefCell::new(None),
            own_page: Cell::new(false),
            opener: RefCell::new(opener),
            default_agent: RefCell::new(None),
            rules: RefCell::new(Vec::new()),
            filtering: Cell::new(false),
            page_url: RefCell::new(String::new()),
            scriptlets: Cell::new(true),
            scriptlet_ids: RefCell::new(Vec::new()),
            cut_off: RefCell::new(None),
            capturing: Cell::new(false),
            hide_pending: Cell::new(false),
            pages_host: Cell::new(None),
            tools: crate::devtools::Tools::new(tab, sink.clone()),
        });
        let weak = Rc::downgrade(&inner);
        with_environment(move |environment| {
            if weak.upgrade().is_none() {
                return;
            }
            if let Err(error) = create_controller(environment, host, &profile.0, profile.1, weak) {
                eprintln!("sail: la pagina non si crea: {error}");
            }
        });
        Self { inner }
    }

    /// A page of an extension (phase 6).
    pub fn extension_page(_tab: TabId, _host: NonNull<c_void>, _sink: Sink, _url: &str) -> Option<Self> {
        None
    }

    pub fn is_extension_page(&self) -> bool {
        false
    }

    pub fn tab(&self) -> TabId {
        self.inner.tab
    }

    fn view(&self) -> Option<ICoreWebView2> {
        self.inner.view.borrow().clone()
    }

    fn controller(&self) -> Option<ICoreWebView2Controller> {
        self.inner.controller.borrow().clone()
    }

    pub fn load(&self, url: &str) {
        let better = better_address(url, true);
        let url = better.as_deref().unwrap_or(url);
        match self.view() {
            // SAFETY: a live view, and the address lives through the call.
            Some(view) => {
                let _ = unsafe { view.Navigate(&HSTRING::from(url)) };
            }
            None => *self.inner.waiting_url.borrow_mut() = Some(url.to_string()),
        }
    }

    /// Where the page stands in the window, in points from its top left:
    /// WebView2 wants pixels of the window, so the points are scaled by the
    /// window's DPI.
    pub fn set_frame(&self, x: f64, y: f64, width: f64, height: f64) {
        // SAFETY: the window is Sail's.
        let scale = f64::from(unsafe { GetDpiForWindow(self.inner.host) }.max(96)) / 96.;
        let rect = RECT {
            left: (x * scale).round() as i32,
            top: (y * scale).round() as i32,
            right: ((x + width) * scale).round() as i32,
            bottom: ((y + height) * scale).round() as i32,
        };
        if self.inner.bounds.get() == Some(rect) {
            return;
        }
        self.inner.bounds.set(Some(rect));
        if let Some(controller) = self.controller() {
            // SAFETY: a live controller.
            let _ = unsafe { controller.SetBounds(rect) };
        }
    }

    /// Lets the clicks through to the window: WebView2 keeps them, which is
    /// why the video stays out of the sidebar (`system::VIDEO_IN_SIDEBAR`).
    pub fn set_passthrough(&self, _passthrough: bool) {}

    pub fn set_site_zoom(&self, zoom: f64) {
        self.inner.site_zoom.set(zoom);
        self.apply_zoom();
    }

    pub fn site_zoom(&self) -> f64 {
        self.inner.site_zoom.get()
    }

    pub fn set_dock_scale(&self, scale: Option<f64>) {
        self.inner.dock_scale.set(scale);
        self.apply_zoom();
    }

    fn apply_zoom(&self) {
        apply_zoom(&self.inner);
    }

    pub fn print(&self) {
        if let Some(view) = self.view().and_then(|view| view.cast::<ICoreWebView2_16>().ok()) {
            // SAFETY: a live view.
            let _ = unsafe { view.ShowPrintUI(COREWEBVIEW2_PRINT_DIALOG_KIND_BROWSER) };
        }
    }

    pub fn isolate_video(&self, on: bool) {
        self.run(&scripts::isolate_video(on));
    }

    pub fn toggle_playback(&self) {
        self.run(scripts::TOGGLE_PLAYBACK);
    }

    /// Finds `text` in the page, after the selection (before it with
    /// `backwards`), selecting it; `done` says whether it was found.
    pub fn find(&self, text: &str, backwards: bool, done: impl Fn(bool) + 'static) {
        let text = serde_json::to_string(text).unwrap_or_default();
        self.eval(&format!("window.find({text}, false, {backwards}, true)"), move |json| done(json.as_deref() == Some("true")));
    }

    /// How many times `text` is in the page's visible text.
    pub fn count_matches(&self, text: &str, done: impl Fn(usize) + 'static) {
        self.eval(&scripts::count_matches(text), move |json| done(json.and_then(|json| json.parse::<f64>().ok()).unwrap_or(0.) as usize));
    }

    pub fn clear_find(&self) {
        self.run(scripts::CLEAR_SELECTION);
    }

    /// Sail's own picture-in-picture is the Mac's for now: here the
    /// system's (Chromium's) one is used.
    pub fn float(&self) -> bool {
        false
    }

    pub fn unfloat(&self) {}

    pub fn float_again(&self) {}

    /// For trials on the Mac (`js`).
    pub fn debug_js(&self, _code: &str) {}

    pub fn is_floating(&self) -> bool {
        false
    }

    /// Sail's picture-in-picture is the Mac's; here nothing waits on full
    /// screen.
    pub fn is_fullscreen(&self) -> bool {
        false
    }

    /// Claude's reading scripts: not yet on Windows (phase 4 of
    /// `docs/PIANO-CLAUDE.md`).
    pub fn claude_run(&self, _body: &str, done: impl FnOnce(Result<String, String>) + 'static) {
        done(Err("Claude non legge ancora le pagine su Windows".into()));
    }

    /// Claude's picture of the page: not yet on Windows.
    pub fn claude_picture(&self, _width: f64, done: impl FnOnce(Option<(Vec<u8>, usize, usize)>) + 'static) {
        done(None);
    }

    /// Claude's page and what happens to it: not yet on Windows.
    pub fn set_claude(&self, _on: bool) {}

    pub fn keep_claude_console(&self) {}

    pub fn claude_accept_dialogs(&self, _accept: bool) {}

    pub fn claude_notes(&self) -> Vec<String> {
        Vec::new()
    }

    pub fn claude_note(&self, _text: String) {}

    pub fn claude_run_page(&self, _body: &str, done: impl FnOnce(Result<String, String>) + 'static) {
        done(Err("Claude non agisce ancora nelle pagine su Windows".into()));
    }

    /// Only the page itself reports here, never a frame gone: its last
    /// report holds (see the Mac's).
    pub fn media_now(&self) -> Option<sail_core::MediaState> {
        None
    }

    pub fn store_answer(&self, id: &str, installed: bool) {
        let id = id.replace(|c: char| !c.is_ascii_alphanumeric(), "");
        self.run(&format!("window.__sailInstalled && window.__sailInstalled('{id}', {installed})"));
    }

    /// Hides these classes and ids in the page (the adblock's rules for
    /// every site, `scripts::GENERIC_HIDE`); `stop` tells the page it need
    /// not say more.
    pub fn hide_generic(&self, classes: &[String], ids: &[String], stop: bool) {
        self.run(&scripts::generic_hide(classes, ids, stop));
    }

    /// Asks the page again for its classes and ids, after new rules.
    pub fn hide_generic_again(&self) {
        self.run(scripts::GENERIC_HIDE_AGAIN);
    }

    /// Shows or hides the page.
    pub fn set_visible(&self, visible: bool) {
        self.inner.visible.set(visible);
        // A page hidden while it is being captured may never answer: it
        // stays a moment longer, until the picture is taken.
        if !visible && self.inner.capturing.get() {
            self.inner.hide_pending.set(true);
            return;
        }
        self.inner.hide_pending.set(false);
        apply_visible(&self.inner);
    }

    /// Hides the page as a tab is left (on the Mac it fades, for the
    /// picture in picture's sake).
    pub fn fade_out(&self) {
        self.set_visible(false);
    }

    pub fn title(&self) -> Option<String> {
        let view = self.view()?;
        let mut title = PWSTR::null();
        // SAFETY: WebView2 hands a string Sail frees (`take_pwstr`).
        unsafe { view.DocumentTitle(&mut title) }.ok()?;
        Some(take_pwstr(title)).filter(|title| !title.is_empty())
    }

    /// The page's process (phase 7, with the processes of WebView2).
    pub fn process_id(&self) -> Option<i32> {
        None
    }

    pub fn has_page(&self) -> bool {
        self.inner.has_page.get()
    }

    pub fn url(&self) -> Option<String> {
        if let Some(address) = self.inner.standing_in.borrow().clone() {
            return Some(address);
        }
        let view = self.view()?;
        let mut source = PWSTR::null();
        // SAFETY: WebView2 hands a string Sail frees.
        unsafe { view.Source(&mut source) }.ok()?;
        Some(take_pwstr(source)).filter(|url| !url.is_empty() && url != "about:blank")
    }

    pub fn is_loading(&self) -> bool {
        self.inner.loading.get()
    }

    pub fn can_go_back(&self) -> bool {
        let mut can = BOOL::default();
        // SAFETY: a live view.
        self.view().is_some_and(|view| unsafe { view.CanGoBack(&mut can) }.is_ok() && can.as_bool())
    }

    pub fn can_go_forward(&self) -> bool {
        let mut can = BOOL::default();
        // SAFETY: a live view.
        self.view().is_some_and(|view| unsafe { view.CanGoForward(&mut can) }.is_ok() && can.as_bool())
    }

    pub fn go_back(&self) {
        if let Some(view) = self.view() {
            // SAFETY: a live view.
            let _ = unsafe { view.GoBack() };
        }
    }

    pub fn go_forward(&self) {
        if let Some(view) = self.view() {
            // SAFETY: a live view.
            let _ = unsafe { view.GoForward() };
        }
    }

    pub fn reload(&self) {
        if let Some(view) = self.view() {
            // SAFETY: a live view.
            let _ = unsafe { view.Reload() };
        }
    }

    pub fn stop(&self) {
        if let Some(view) = self.view() {
            // SAFETY: a live view.
            let _ = unsafe { view.Stop() };
        }
    }

    /// Starts a paused download again; `sink` hears it as `id`.
    pub fn resume_download(&self, _data: &[u8], id: u64, sink: Sink) {
        crate::downloads::resume(id, &sink);
    }

    /// A small picture of the page (phase 5, for the tabs' previews).
    /// A small picture of the page as it is now, as PNG, for the preview
    /// of its tab: WebView2's capture, made small.
    pub fn snapshot(&self, done: impl FnOnce(Option<Vec<u8>>) + 'static) {
        let Some(view) = self.view() else { return done(None) };
        // SAFETY: a stream in memory, Windows' own.
        let Some(stream) = (unsafe { SHCreateMemStream(None) }) else { return done(None) };
        let done = RefCell::new(Some(done));
        let written = stream.clone();
        self.inner.capturing.set(true);
        let tab = Rc::downgrade(&self.inner);
        let handler = CapturePreviewCompletedHandler::create(Box::new(move |result| {
            if let Some(inner) = tab.upgrade() {
                captured(&inner);
            }
            let picture = result.ok().and_then(|()| read_stream(&written)).and_then(|jpeg| crate::images::preview_png(&jpeg, SNAPSHOT_WIDTH));
            if let Some(done) = done.borrow_mut().take() {
                done(picture);
            }
            Ok(())
        }));
        // However it goes, a page waiting to hide hides soon.
        let tab = Rc::downgrade(&self.inner);
        crate::later::after(CAPTURE_WAIT, move || {
            if let Some(inner) = tab.upgrade() {
                captured(&inner);
            }
        });
        // SAFETY: a live view; the stream lives in the handler. If the call
        // fails the handler goes, and `done` with it, unanswered.
        let _ = unsafe { view.CapturePreview(COREWEBVIEW2_CAPTURE_PREVIEW_IMAGE_FORMAT_JPEG, &stream, &handler) };
    }

    /// The page as a PDF.
    pub fn create_pdf(&self, done: impl FnOnce(Option<Vec<u8>>) + 'static) {
        let Some(view) = self.view().and_then(|view| view.cast::<ICoreWebView2_7>().ok()) else {
            done(None);
            return;
        };
        let file = std::env::temp_dir().join(format!("sail-{}-{}.pdf", std::process::id(), self.inner.tab));
        let path = HSTRING::from(file.as_os_str());
        let handler = PrintToPdfCompletedHandler::create(Box::new(move |result, written| {
            let bytes = (result.is_ok() && written).then(|| std::fs::read(&file).ok()).flatten();
            let _ = std::fs::remove_file(&file);
            done(bytes);
            Ok(())
        }));
        // SAFETY: a live view; the path lives through the call.
        let _ = unsafe { view.PrintToPdf(&path, None, &handler) };
    }

    pub fn source(&self, done: impl FnOnce(Option<String>) + 'static) {
        self.eval("document.documentElement.outerHTML", move |json| {
            done(json.and_then(|json| serde_json::from_str::<String>(&json).ok()));
        });
    }

    /// Shows `text` as it is, in a fixed-width font, instead of a page.
    pub fn show_text(&self, title: &str, text: &str) {
        self.show_own_page(&sail_web::pages::text(title, text), None);
    }

    /// Shows one of Sail's pages in place of the page; `standing_in` is the
    /// address the tab keeps meanwhile.
    fn show_own_page(&self, html: &str, standing_in: Option<String>) {
        show_own_page(&self.inner, html, standing_in);
    }

    /// The page's article for the simplified reading: its title, author
    /// and HTML, or `None` when the page has no article.
    pub fn reader(&self, done: impl FnOnce(Option<(String, String, String)>) + 'static) {
        self.eval(&scripts::reader(), move |json| {
            // The script gives a JSON text, which WebView2 hands back quoted.
            let text = json.and_then(|json| serde_json::from_str::<String>(&json).ok());
            let article = text.and_then(|text| {
                let value: serde_json::Value = serde_json::from_str(&text).ok()?;
                let field = |name: &str| value.get(name).and_then(|field| field.as_str()).unwrap_or_default().to_string();
                Some((field("title"), field("byline"), field("content")))
            });
            done(article);
        });
    }

    /// Shows an article to read, in Sail's reading style; `base` is the
    /// page it came from, for its pictures.
    pub fn show_article(&self, title: &str, byline: &str, content: &str, base: &str) {
        self.show_own_page(&sail_web::pages::article(title, byline, content, Some(base)), None);
    }

    pub fn apply_boost(&self, css: &str, script: &str) {
        self.run(&scripts::boost(css, script));
    }

    pub fn fill_login(&self, user: &str, password: &str) {
        self.run(&scripts::fill_login(user, password));
    }

    /// Edge's own inspector, in a window of its own.
    pub fn show_inspector(&self) {
        if let Some(view) = self.view() {
            // SAFETY: a live view.
            let _ = unsafe { view.OpenDevToolsWindow() };
        }
    }

    /// Sail's developer tools start or stop listening to the page.
    pub fn set_devtools(&self, on: bool) {
        if let Some(view) = self.view() {
            crate::devtools::set_on(&view, &self.inner.tools, on);
        }
    }

    pub fn devtools(&self) -> bool {
        self.inner.tools.on()
    }

    /// Runs what was typed in the console: an expression shows its value
    /// as the console would; statements run as they are.
    pub fn devtools_eval(&self, code: &str, done: impl FnOnce(Result<String, String>) + 'static) {
        let Some(view) = self.view() else { return done(Err("la pagina non c'è ancora".into())) };
        crate::devtools::evaluate(&view, code, "__sailShow", done);
    }

    /// Runs code for the tools: its value as they describe values (JSON).
    pub fn devtools_run(&self, code: &str, done: impl FnOnce(Result<String, String>) + 'static) {
        let Some(view) = self.view() else { return done(Err("la pagina non c'è ancora".into())) };
        crate::devtools::evaluate(&view, code, "__sailDescribe", done);
    }

    /// The cookies of this page's profile whose domain matches `host`.
    pub fn cookies(&self, host: &str, done: impl FnOnce(Vec<crate::Cookie>) + 'static) {
        let Some(view) = self.view() else { return done(Vec::new()) };
        crate::devtools::cookies(&view, host, done);
    }

    pub fn style_inspector(&self, _dark: bool) -> bool {
        false
    }

    /// Loads the page again, none of it from the cache.
    pub fn reload_from_origin(&self) {
        match self.view() {
            Some(view) => crate::devtools::reload_from_origin(&view),
            None => self.reload(),
        }
    }

    /// How far the page has loaded, from 0 to 1.
    pub fn progress(&self) -> f64 {
        self.inner.progress.get()
    }

    /// Whether the page uses the camera and the microphone: WebView2 does
    /// not tell, so none.
    pub fn capturing(&self) -> (bool, bool) {
        (false, false)
    }

    pub fn stop_capture(&self) {}

    pub fn set_muted(&self, muted: bool) {
        self.inner.muted.set(muted);
        apply_muted(&self.inner);
    }

    pub fn theme_color(&self) -> Option<[f32; 4]> {
        None
    }

    /// The tab's history to keep: WebView2 cannot hand it over.
    pub fn interaction_state(&self) -> Option<Vec<u8>> {
        None
    }

    pub fn restore_interaction_state(&self, _bytes: &[u8]) {}

    /// The adblock's engines for the page.
    pub fn set_rule_lists(&self, lists: &[crate::RuleList]) {
        *self.inner.rules.borrow_mut() = lists.to_vec();
        start_filtering(&self.inner);
    }

    /// The adblock for the page's site: its engines (none when it is off
    /// there) and whether YouTube's and Twitch's scripts run, from the next
    /// document.
    pub fn set_blocking(&self, lists: &[crate::RuleList], scriptlets: bool) {
        self.set_rule_lists(lists);
        if self.inner.scriptlets.replace(scriptlets) != scriptlets {
            set_scriptlets(&self.inner);
        }
    }

    /// Gives the page the keyboard.
    pub fn focus(&self) {
        if let Some(controller) = self.controller() {
            // SAFETY: a live controller.
            let _ = unsafe { controller.MoveFocus(COREWEBVIEW2_MOVE_FOCUS_REASON_PROGRAMMATIC) };
        }
    }

    /// Sends the watched video to Windows' picture-in-picture window, or
    /// brings it back; the answer arrives as [`WebEvent::PipResult`]. The
    /// developer tools' protocol runs the script as if the user had clicked,
    /// which the window wants. (The main page only: a video in a frame of
    /// another site stays where it is.)
    pub fn set_picture_in_picture(&self, on: bool) {
        let (tab, sink) = (self.inner.tab, self.inner.sink.clone());
        let Some(view) = self.view() else {
            sink(WebEvent::PipResult { tab, on, done: false });
            return;
        };
        let parameters = serde_json::json!({
            "expression": scripts::standard_picture_in_picture(on),
            "userGesture": true,
            "awaitPromise": true,
            "returnByValue": true,
        })
        .to_string();
        let handler = CallDevToolsProtocolMethodCompletedHandler::create(Box::new(move |result, json| {
            let moved = result.is_ok()
                && serde_json::from_str::<serde_json::Value>(&json).ok().and_then(|answer| answer["result"]["value"].as_bool()).unwrap_or(false);
            sink(WebEvent::PipResult { tab, on, done: moved });
            Ok(())
        }));
        // SAFETY: a live view; the strings live through the call.
        let _ = unsafe { view.CallDevToolsProtocolMethod(windows::core::w!("Runtime.evaluate"), &HSTRING::from(parameters), &handler) };
    }

    /// The page's connection, as Chromium judged it while the tools
    /// listened.
    pub fn security(&self) -> crate::Security {
        self.inner.tools.security()
    }

    pub fn delete_cookie(&self, name: &str, domain: &str, path: &str, done: impl FnOnce() + 'static) {
        if let Some(view) = self.view() {
            crate::devtools::delete_cookie(&view, name, domain, path);
        }
        crate::later::later(done);
    }

    /// The page drawn larger or smaller, its layout as it is.
    pub fn set_magnification(&self, magnification: f64) {
        if let Some(view) = self.view() {
            crate::devtools::set_magnification(&view, magnification);
        }
    }

    /// The page laid out at its view's size divided by `scale`, and drawn
    /// that much smaller (the tools' device view).
    pub fn set_view_scale(&self, scale: f64) {
        let (Some(view), Some(bounds)) = (self.view(), self.inner.bounds.get()) else { return };
        // SAFETY: the window is Sail's.
        let dpi = f64::from(unsafe { GetDpiForWindow(self.inner.host) }.max(96)) / 96.;
        let size = (f64::from(bounds.right - bounds.left) / dpi, f64::from(bounds.bottom - bounds.top) / dpi);
        crate::devtools::set_view_scale(&view, size, scale);
    }

    /// The user agent the page gets (the device view's), or WebView2's own.
    pub fn set_user_agent(&self, agent: Option<&str>) {
        let Some(settings) = self.view().and_then(|view| unsafe { view.Settings() }.ok()).and_then(|settings| settings.cast::<ICoreWebView2Settings2>().ok()) else {
            return;
        };
        let agent = agent.map(str::to_string).or_else(|| self.inner.default_agent.borrow().clone());
        if let Some(agent) = agent {
            // SAFETY: live settings; the text lives through the call.
            let _ = unsafe { settings.SetUserAgent(&HSTRING::from(agent)) };
        }
    }

    /// The page in the dark or the light appearance, or as Sail is.
    pub fn set_page_appearance(&self, dark: Option<bool>) {
        if let Some(view) = self.view() {
            crate::devtools::set_emulated_media(&view, &self.inner.tools, Some(dark), None);
        }
    }

    /// The page drawn for another medium (`print`), or for the screen.
    pub fn set_media_type(&self, media: Option<&str>) {
        if let Some(view) = self.view() {
            crate::devtools::set_emulated_media(&view, &self.inner.tools, None, Some(media));
        }
    }

    /// Runs one of Sail's scripts in the page, ignoring the result.
    fn run(&self, script: &str) {
        self.eval(script, |_| {});
    }

    /// The pages this one opens go in `host`'s window, not its own.
    pub(crate) fn set_pages_host(&self, host: HWND) {
        self.inner.pages_host.set(Some(host));
    }

    /// Runs a script in the page; `done` gets its result as JSON.
    pub(crate) fn eval_script(&self, script: &str, done: impl FnOnce(Option<String>) + 'static) {
        self.eval(script, done);
    }

    /// Runs a script in the page; `done` gets its result as JSON.
    fn eval(&self, script: &str, done: impl FnOnce(Option<String>) + 'static) {
        let Some(view) = self.view() else {
            done(None);
            return;
        };
        let handler = ExecuteScriptCompletedHandler::create(Box::new(move |result, json| {
            done(result.ok().map(|()| json));
            Ok(())
        }));
        // SAFETY: a live view, and the script lives through the call.
        let _ = unsafe { view.ExecuteScript(&HSTRING::from(script), &handler) };
    }
}

/// WebView2's menu of the right click, in Sail's words: what would open a
/// window opens a tab, and Edge's own tools (the QR code, sharing, Web
/// Capture) go, as on the Mac.
fn adjust_page_menu(inner: &Rc<Inner>, args: &ICoreWebView2ContextMenuRequestedEventArgs) -> windows::core::Result<()> {
    // SAFETY: the event's arguments, alive through the handler.
    unsafe {
        let target = args.ContextMenuTarget()?;
        let mut has_link = BOOL::default();
        target.HasLinkUri(&mut has_link)?;
        let link = if has_link.as_bool() {
            let mut uri = PWSTR::null();
            target.LinkUri(&mut uri)?;
            Some(take_pwstr(uri))
        } else {
            None
        };
        let items = args.MenuItems()?;
        let mut count = 0;
        items.Count(&mut count)?;
        for index in (0..count).rev() {
            let item = items.GetValueAtIndex(index)?;
            let mut name = PWSTR::null();
            item.Name(&mut name)?;
            match take_pwstr(name).as_str() {
                "createQrCode" | "share" | "webCapture" => items.RemoveValueAtIndex(index)?,
                "openLinkInNewWindow" => {
                    if let Some(new_tab) = link.as_deref().and_then(|link| new_tab_item(inner, link)) {
                        items.RemoveValueAtIndex(index)?;
                        items.InsertValueAtIndex(index, &new_tab)?;
                    }
                }
                // «Ispeziona» opens Sail's tools on what was clicked; Edge's
                // inspector stays in the menu of the page's tools.
                "inspectElement" => {
                    let mut at = POINT::default();
                    args.Location(&mut at)?;
                    if let Some(inspect) = inspect_item(inner, at) {
                        items.RemoveValueAtIndex(index)?;
                        items.InsertValueAtIndex(index, &inspect)?;
                    }
                }
                _ => {}
            }
        }
    }
    Ok(())
}

/// «Ispeziona», a menu item of Sail's: its tools open on the element at
/// `at`, in WebView2's points from the page's top left, which become the
/// page's own (its zoom undone).
fn inspect_item(inner: &Inner, at: POINT) -> Option<ICoreWebView2ContextMenuItem> {
    let environment = ready_environment()?.cast::<ICoreWebView2Environment9>().ok()?;
    // SAFETY: a live environment; the label lives through the call.
    let item = unsafe {
        environment.CreateContextMenuItem(windows::core::w!("Ispeziona"), None::<&windows::Win32::System::Com::IStream>, COREWEBVIEW2_CONTEXT_MENU_ITEM_KIND_COMMAND)
    }
    .ok()?;
    let zoom = inner.site_zoom.get().max(0.01);
    let (x, y) = (f64::from(at.x) / zoom, f64::from(at.y) / zoom);
    let (sink, tab) = (inner.sink.clone(), inner.tab);
    let chosen = CustomItemSelectedEventHandler::create(Box::new(move |_, _| {
        sink(WebEvent::Inspect { tab, x, y });
        Ok(())
    }));
    let mut token = 0;
    // SAFETY: the item is Sail's; the handler lives as long as it.
    unsafe { item.add_CustomItemSelected(&chosen, &mut token) }.ok()?;
    Some(item)
}

/// «Apri link in una nuova scheda», a menu item of Sail's.
fn new_tab_item(inner: &Inner, link: &str) -> Option<ICoreWebView2ContextMenuItem> {
    let environment = ready_environment()?.cast::<ICoreWebView2Environment9>().ok()?;
    // SAFETY: a live environment; the label lives through the call.
    let item = unsafe {
        environment.CreateContextMenuItem(
            windows::core::w!("Apri link in una nuova scheda"),
            None::<&windows::Win32::System::Com::IStream>,
            COREWEBVIEW2_CONTEXT_MENU_ITEM_KIND_COMMAND,
        )
    }
    .ok()?;
    let (sink, url) = (inner.sink.clone(), link.to_string());
    let chosen = CustomItemSelectedEventHandler::create(Box::new(move |_, _| {
        sink(WebEvent::OpenTab { url: url.clone(), background: false });
        Ok(())
    }));
    let mut token = 0;
    // SAFETY: the item is Sail's; the handler lives as long as it.
    unsafe { item.add_CustomItemSelected(&chosen, &mut token) }.ok()?;
    Some(item)
}

/// Asks WebView2 for every request the page makes, once the page has the
/// adblock's engines: the requests of its frames and workers too where
/// WebView2 can tell them.
fn start_filtering(inner: &Inner) {
    if inner.filtering.get() || inner.rules.borrow().is_empty() {
        return;
    }
    let Some(view) = inner.view.borrow().clone() else { return };
    // Only the web's own addresses: the page's `blob:` and `data:` files
    // are never blocked, and each request asked about is a trip to Sail.
    let mut added = true;
    for pattern in [windows::core::w!("http://*"), windows::core::w!("https://*")] {
        // SAFETY: a live view.
        let result = unsafe {
            match view.cast::<ICoreWebView2_22>() {
                Ok(view) => view.AddWebResourceRequestedFilterWithRequestSourceKinds(
                    pattern,
                    COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL,
                    COREWEBVIEW2_WEB_RESOURCE_REQUEST_SOURCE_KINDS_ALL,
                ),
                Err(_) => view.AddWebResourceRequestedFilter(pattern, COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL),
            }
        };
        added &= result.is_ok();
    }
    inner.filtering.set(added);
}

/// YouTube's and Twitch's scripts in the page's documents, or not, as the
/// adblock for the site says.
fn set_scriptlets(inner: &Rc<Inner>) {
    let Some(view) = inner.view.borrow().clone() else { return };
    if inner.scriptlets.get() {
        if !inner.scriptlet_ids.borrow().is_empty() {
            return;
        }
        for script in [scripts::YOUTUBE_ADS, scripts::TWITCH_ADS] {
            let tab = Rc::downgrade(inner);
            let added = AddScriptToExecuteOnDocumentCreatedCompletedHandler::create(Box::new(move |result, id| {
                if let (Ok(()), Some(inner)) = (result, tab.upgrade()) {
                    inner.scriptlet_ids.borrow_mut().push(id);
                }
                Ok(())
            }));
            // SAFETY: a live view; the script lives through the call.
            let _ = unsafe { view.AddScriptToExecuteOnDocumentCreated(&HSTRING::from(script), &added) };
        }
    } else {
        for id in inner.scriptlet_ids.borrow_mut().drain(..) {
            // SAFETY: a live view, and an id WebView2 gave.
            let _ = unsafe { view.RemoveScriptToExecuteOnDocumentCreated(&HSTRING::from(id)) };
        }
    }
}

/// The kind of a request, as Brave's engine names it.
fn request_kind(context: COREWEBVIEW2_WEB_RESOURCE_CONTEXT) -> &'static str {
    match context {
        COREWEBVIEW2_WEB_RESOURCE_CONTEXT_DOCUMENT => "sub_frame",
        COREWEBVIEW2_WEB_RESOURCE_CONTEXT_STYLESHEET => "stylesheet",
        COREWEBVIEW2_WEB_RESOURCE_CONTEXT_IMAGE => "image",
        COREWEBVIEW2_WEB_RESOURCE_CONTEXT_MEDIA => "media",
        COREWEBVIEW2_WEB_RESOURCE_CONTEXT_FONT => "font",
        COREWEBVIEW2_WEB_RESOURCE_CONTEXT_SCRIPT => "script",
        COREWEBVIEW2_WEB_RESOURCE_CONTEXT_XML_HTTP_REQUEST | COREWEBVIEW2_WEB_RESOURCE_CONTEXT_FETCH => "xhr",
        COREWEBVIEW2_WEB_RESOURCE_CONTEXT_WEBSOCKET => "websocket",
        COREWEBVIEW2_WEB_RESOURCE_CONTEXT_PING => "ping",
        COREWEBVIEW2_WEB_RESOURCE_CONTEXT_CSP_VIOLATION_REPORT => "csp_report",
        _ => "other",
    }
}

/// Hides the elements the adblock's rules name for the page's site, with a
/// style sheet: one rule per selector, so a selector WebView2 does not
/// know leaves the others alone.
fn hide_elements(inner: &Inner) {
    let page = inner.page_url.borrow().clone();
    let mut selectors: Vec<String> = inner.rules.borrow().iter().flat_map(|list| list.0.hidden(&page)).collect();
    selectors.sort();
    selectors.dedup();
    if selectors.is_empty() {
        return;
    }
    let css: String = selectors.iter().map(|selector| format!("{selector}{{display:none!important}}\n")).collect();
    let script = format!(
        "(() => {{ if (document.getElementById('sail-hide')) return; const style = document.createElement('style');          style.id = 'sail-hide'; style.textContent = {}; (document.head || document.documentElement).appendChild(style); }})();",
        serde_json::to_string(&css).unwrap_or_default()
    );
    if let Some(view) = inner.view.borrow().clone() {
        let handler = ExecuteScriptCompletedHandler::create(Box::new(|_, _| Ok(())));
        // SAFETY: a live view; the script lives through the call.
        let _ = unsafe { view.ExecuteScript(&HSTRING::from(script), &handler) };
    }
}

/// Shows one of Sail's pages in place of the page; `standing_in` is the
/// address the tab keeps meanwhile (the one that failed, the site the focus
/// keeps away).
fn show_own_page(inner: &Inner, html: &str, standing_in: Option<String>) {
    let Some(view) = inner.view.borrow().clone() else { return };
    inner.own_page.set(true);
    *inner.standing_in.borrow_mut() = standing_in;
    // SAFETY: a live view, and the page lives through the call.
    let _ = unsafe { view.NavigateToString(&HSTRING::from(html)) };
}

fn apply_zoom(inner: &Inner) {
    if let Some(controller) = inner.controller.borrow().as_ref() {
        let zoom = inner.site_zoom.get() * inner.dock_scale.get().unwrap_or(1.);
        // SAFETY: a live controller.
        let _ = unsafe { controller.SetZoomFactor(zoom) };
    }
}

fn apply_muted(inner: &Inner) {
    if let Some(view) = inner.view.borrow().as_ref().and_then(|view| view.cast::<ICoreWebView2_8>().ok()) {
        // SAFETY: a live view.
        let _ = unsafe { view.SetIsMuted(inner.muted.get()) };
    }
}

/// A script that needs the page's elements, run once they are there: what
/// the Mac does with `AtDocumentEnd`.
fn at_document_end(script: &str) -> String {
    format!(
        "(() => {{ const run = () => {{ {script} }}; \
         if (document.readyState === 'loading') document.addEventListener('DOMContentLoaded', run, {{ once: true }}); \
         else run(); }})();"
    )
}

fn create_controller(
    environment: &ICoreWebView2Environment,
    host: HWND,
    profile: &str,
    private: bool,
    weak: Weak<Inner>,
) -> windows::core::Result<()> {
    let environment: ICoreWebView2Environment10 = environment.cast()?;
    let handler = CreateCoreWebView2ControllerCompletedHandler::create(Box::new(move |result, controller| {
        let Some(controller) = result.ok().and(controller) else {
            eprintln!("sail: WebView2 non ha creato la pagina");
            return Ok(());
        };
        match weak.upgrade() {
            Some(inner) => {
                if let Err(error) = attach(&inner, controller) {
                    eprintln!("sail: la pagina non si prepara: {error}");
                }
            }
            // The tab closed before its page was ready.
            // SAFETY: the controller is ours and unused.
            None => {
                let _ = unsafe { controller.Close() };
            }
        }
        Ok(())
    }));
    // SAFETY: a live environment and window; the strings live through the
    // calls.
    unsafe {
        let options = environment.CreateCoreWebView2ControllerOptions()?;
        options.SetProfileName(&HSTRING::from(profile))?;
        options.SetIsInPrivateModeEnabled(private)?;
        environment.CreateCoreWebView2ControllerWithOptions(host, &options, &handler)
    }
}

/// The controller arrived: sets the view up, listens to it, and gives it
/// what was asked meanwhile.
fn attach(inner: &Rc<Inner>, controller: ICoreWebView2Controller) -> windows::core::Result<()> {
    // SAFETY: the controller and its view are live; the strings live
    // through the calls.
    unsafe {
        let view = controller.CoreWebView2()?;
        let settings = view.Settings()?;
        // The link's address at the bottom of the page is WebView2's own on
        // Windows; the zoom is Sail's, by site.
        settings.SetIsStatusBarEnabled(true)?;
        settings.SetIsZoomControlEnabled(false)?;
        settings.SetAreDevToolsEnabled(true)?;
        if let Ok(settings) = settings.cast::<ICoreWebView2Settings2>() {
            let mut agent = PWSTR::null();
            if settings.UserAgent(&mut agent).is_ok() {
                *inner.default_agent.borrow_mut() = Some(take_pwstr(agent));
            }
        }

        let scripts = [
            scripts::bind(scripts::PAGE, POST),
            at_document_end(&scripts::bind(&scripts::store_button(), POST)),
            at_document_end(&scripts::bind(scripts::LOGINS, POST)),
        ];
        for script in scripts {
            let added = AddScriptToExecuteOnDocumentCreatedCompletedHandler::create(Box::new(|_, _| Ok(())));
            view.AddScriptToExecuteOnDocumentCreated(&HSTRING::from(script), &added)?;
        }

        listen(inner, &controller, &view)?;

        if let Some(rect) = inner.bounds.get() {
            controller.SetBounds(rect)?;
        }
        controller.SetIsVisible(inner.visible.get())?;
        *inner.controller.borrow_mut() = Some(controller);
        *inner.view.borrow_mut() = Some(view.clone());
        apply_zoom(inner);
        apply_muted(inner);
        set_scriptlets(inner);
        start_filtering(inner);
        VIEWS.with_borrow_mut(|views| {
            views.retain(|(_, view)| view.strong_count() > 0);
            views.push((inner.profile.0.clone(), Rc::downgrade(inner)));
        });
        // The profile's first page: it gets Sail's extensions (a private
        // window runs none, as in Chrome).
        if !inner.profile.1 {
            crate::extensions::profile_ready(&view, &inner.profile.0);
        }
        // A page another one opened: WebView2 loads it into this view.
        let opener = inner.opener.borrow_mut().take();
        if let Some(request) = opener {
            request.args.SetNewWindow(&view)?;
            request.deferral.Complete()?;
        } else if let Some(url) = inner.waiting_url.borrow_mut().take() {
            view.Navigate(&HSTRING::from(url))?;
        }
    }
    inner.changed();
    Ok(())
}

impl Inner {
    fn send(&self, event: WebEvent) {
        (self.sink)(event);
    }

    fn changed(&self) {
        self.send(WebEvent::Changed(self.tab));
    }

    /// What Sail's script in the page posted: the videos of a frame, a
    /// login, the icon, the link under the pointer, a click.
    fn message(&self, text: &str, source: &str) {
        if self.tools.message(text) {
            return;
        }
        if let Some((frame, media)) = parse_media(text) {
            let page = {
                let mut frames = self.frames.borrow_mut();
                frames.insert(frame, media);
                // Only the page itself reaches Sail here, not its frames.
                MediaState::combine(frames.values().map(|media| (true, media)))
            };
            self.send(WebEvent::Media(self.tab, page));
        } else if text.starts_with("login") {
            // The site, as WebView2 knows it, never as the page says.
            let address = url::Url::parse(source).ok();
            let host = address.as_ref().and_then(|url| url.host_str().map(str::to_string)).unwrap_or_default();
            let scheme = address.as_ref().map(|url| url.scheme().to_string()).unwrap_or_default();
            if let Some(event) = parse_login(self.tab, &scheme, &host, text) {
                self.send(event);
            }
        } else if let Some(event) = parse_message(self.tab, text) {
            self.send(event);
        }
    }
}

thread_local! {
    /// Ctrl, Alt and Maiusc as the pages' keys say them: the keys go to
    /// WebView2's own window, in another process, where Windows does not
    /// tell Sail the keyboard's state; WebView2 reports the modifiers too.
    static MODIFIERS: Cell<(bool, bool, bool)> = const { Cell::new((false, false, false)) };
}

/// Notes a modifier pressed or released in the page; says whether `key`
/// was one.
fn note_modifier(key: u32, down: bool) -> bool {
    MODIFIERS.with(|modifiers| {
        let (mut control, mut alt, mut shift) = modifiers.get();
        match key {
            0x11 | 0xA2 | 0xA3 => control = down,
            0x12 | 0xA4 | 0xA5 => alt = down,
            0x10 | 0xA0 | 0xA1 => shift = down,
            _ => return false,
        }
        modifiers.set((control, alt, shift));
        true
    })
}

/// A key pressed in the page, as GPUI writes it (`ctrl-t`), when it may be
/// one of Sail's shortcuts: with Ctrl or Alt, except the page's own editing
/// (copy, paste, cut, select all, undo, redo) and Alt with the arrows (back
/// and forward in the page).
fn shortcut(key: u32) -> Option<String> {
    let (control, alt, shift) = MODIFIERS.with(Cell::get);
    if !(control || alt) {
        return None;
    }
    let name = match key {
        0x41..=0x5A | 0x30..=0x39 => char::from(key as u8).to_ascii_lowercase().to_string(),
        0x70..=0x7B => format!("f{}", key - 0x6F),
        0x09 => "tab".into(),
        0x0D => "enter".into(),
        0x20 => "space".into(),
        0x25 => "left".into(),
        0x26 => "up".into(),
        0x27 => "right".into(),
        0x28 => "down".into(),
        0xBB => "+".into(),
        0xBD => "-".into(),
        0xBC => ",".into(),
        0xBE => ".".into(),
        0xDB => "[".into(),
        0xDD => "]".into(),
        _ => return None,
    };
    let editing = control && !alt && matches!(name.as_str(), "c" | "v" | "x" | "a" | "z" | "y");
    let page_history = alt && !control && matches!(name.as_str(), "left" | "right");
    if editing || page_history {
        return None;
    }
    let mut keys: Vec<&str> = Vec::new();
    if control {
        keys.push("ctrl");
    }
    if alt {
        keys.push("alt");
    }
    if shift {
        keys.push("shift");
    }
    keys.push(&name);
    Some(keys.join("-"))
}

fn listen(inner: &Rc<Inner>, controller: &ICoreWebView2Controller, view: &ICoreWebView2) -> windows::core::Result<()> {
    let mut token = 0i64;
    let weak = Rc::downgrade(inner);
    // SAFETY: the view and the controller are live; each handler holds the
    // tab weakly, so a closed tab hears nothing.
    unsafe {
        let tab = weak.clone();
        view.add_NavigationStarting(
            &NavigationStartingEventHandler::create(Box::new(move |view, args| {
                let (Some(inner), Some(view), Some(args)) = (tab.upgrade(), view, args) else { return Ok(()) };
                if inner.own_page.replace(false) {
                    // Sail's own page: the tab keeps the address it stands in for.
                } else {
                    let mut uri = PWSTR::null();
                    args.Uri(&mut uri)?;
                    let address = take_pwstr(uri);
                    let scheme = address.split(':').next().unwrap_or_default().to_ascii_lowercase();
                    // mailto:, tel:, zoommtg:… belong to other apps; the
                    // extensions' pages are WebView2's own.
                    if !sail_core::navigation::is_web_scheme(&scheme) && scheme != "chrome-extension" {
                        args.SetCancel(true)?;
                        open_elsewhere(&address);
                        return Ok(());
                    }
                    // The focus keeps this site away: a quiet page instead,
                    // the tab keeping the site's address for later.
                    if let Some((site, until)) = kept_away(&address) {
                        args.SetCancel(true)?;
                        let keys = crate::keys::shown("⇧⌘U");
                        show_own_page(&inner, &sail_web::pages::focus(&site, &until, &keys), Some(address));
                        return Ok(());
                    }
                    // A link clicked: its tracking parameters out first.
                    let mut user = BOOL::default();
                    args.IsUserInitiated(&mut user)?;
                    if user.as_bool()
                        && let Some(better) = better_address(&address, false)
                    {
                        args.SetCancel(true)?;
                        view.Navigate(&HSTRING::from(better))?;
                        return Ok(());
                    }
                    inner.standing_in.borrow_mut().take();
                    *inner.page_url.borrow_mut() = address;
                }
                inner.loading.set(true);
                inner.progress.set(0.1);
                inner.frames.borrow_mut().clear();
                inner.changed();
                Ok(())
            })),
            &mut token,
        )?;
        let tab = weak.clone();
        view.add_ContentLoading(
            &ContentLoadingEventHandler::create(Box::new(move |_, _| {
                if let Some(inner) = tab.upgrade() {
                    inner.has_page.set(true);
                    inner.progress.set(0.4);
                    inner.changed();
                }
                Ok(())
            })),
            &mut token,
        )?;
        if let Ok(view2) = view.cast::<ICoreWebView2_2>() {
            let tab = weak.clone();
            view2.add_DOMContentLoaded(
                &DOMContentLoadedEventHandler::create(Box::new(move |_, _| {
                    if let Some(inner) = tab.upgrade() {
                        inner.progress.set(0.8);
                        hide_elements(&inner);
                        inner.changed();
                    }
                    Ok(())
                })),
                &mut token,
            )?;
        }
        let tab = weak.clone();
        view.add_NavigationCompleted(
            &NavigationCompletedEventHandler::create(Box::new(move |view, args| {
                let Some(inner) = tab.upgrade() else { return Ok(()) };
                inner.loading.set(false);
                inner.progress.set(1.);
                inner.has_page.set(true);
                if let (Some(view), Some(args)) = (view, args) {
                    let mut success = BOOL::default();
                    args.IsSuccess(&mut success)?;
                    let mut status = COREWEBVIEW2_WEB_ERROR_STATUS::default();
                    args.WebErrorStatus(&mut status)?;
                    if !success.as_bool()
                        && let Some(failure) = failure_of(status)
                    {
                        let mut source = PWSTR::null();
                        view.Source(&mut source)?;
                        let failing = take_pwstr(source);
                        // Moved to https by Sail and refused there: plain http.
                        let upgraded = UPGRADED.with_borrow_mut(|upgraded| {
                            let found = upgraded.iter().position(|address| *address == failing);
                            found.map(|index| upgraded.remove(index)).is_some()
                        });
                        if upgraded && failure.may_be_https() {
                            if let Some(host) = host_of(&failing) {
                                HTTP_ONLY.with_borrow_mut(|hosts| hosts.push(host));
                            }
                            view.Navigate(&HSTRING::from(failing.replacen("https://", "http://", 1)))?;
                        } else if !failing.is_empty() {
                            let page = sail_core::navigation::error_page(failure, &failing, &format!("WebView2: {}", status_name(status)));
                            if status == COREWEBVIEW2_WEB_ERROR_STATUS_CONNECTION_ABORTED {
                                // Perhaps a download: its page a moment later.
                                *inner.cut_off.borrow_mut() = Some(failing.clone());
                                let tab = Rc::downgrade(&inner);
                                crate::later::after(CUT_OFF_WAIT, move || {
                                    let Some(inner) = tab.upgrade() else { return };
                                    if inner.cut_off.borrow_mut().take().as_deref() == Some(failing.as_str()) {
                                        show_own_page(&inner, &page, Some(failing));
                                    }
                                });
                            } else {
                                show_own_page(&inner, &page, Some(failing));
                            }
                        }
                    }
                }
                inner.changed();
                Ok(())
            })),
            &mut token,
        )?;
        let tab = weak.clone();
        view.add_SourceChanged(
            &SourceChangedEventHandler::create(Box::new(move |view, _| {
                if let Some(inner) = tab.upgrade() {
                    if let Some(view) = view {
                        let mut source = PWSTR::null();
                        if view.Source(&mut source).is_ok() {
                            *inner.page_url.borrow_mut() = take_pwstr(source);
                        }
                    }
                    inner.changed();
                }
                Ok(())
            })),
            &mut token,
        )?;
        // The adblock: each request the page makes, asked of the engines of
        // its site; a blocked one gets an empty answer and is counted.
        let tab = weak.clone();
        view.add_WebResourceRequested(
            &WebResourceRequestedEventHandler::create(Box::new(move |_, args| {
                let (Some(inner), Some(args)) = (tab.upgrade(), args) else { return Ok(()) };
                if inner.rules.borrow().is_empty() {
                    return Ok(());
                }
                let mut context = COREWEBVIEW2_WEB_RESOURCE_CONTEXT::default();
                args.ResourceContext(&mut context)?;
                let mut uri = PWSTR::null();
                args.Request()?.Uri(&mut uri)?;
                let url = take_pwstr(uri);
                let page = inner.page_url.borrow().clone();
                // The page itself is never blocked; a frame in it may be.
                if url == page || !url.starts_with("http") {
                    return Ok(());
                }
                let kind = request_kind(context);
                let blocked = inner.rules.borrow().iter().any(|list| list.0.blocks(&url, &page, kind));
                if !blocked {
                    return Ok(());
                }
                if let Some(environment) = ready_environment() {
                    let response = environment.CreateWebResourceResponse(None, 403, windows::core::w!("Blocked"), windows::core::w!(""))?;
                    args.SetResponse(&response)?;
                    let host = url::Url::parse(&url).ok().and_then(|url| url.host_str().map(str::to_string)).unwrap_or_default();
                    inner.send(WebEvent::Blocked { tab: inner.tab, host, url });
                }
                Ok(())
            })),
            &mut token,
        )?;
        let tab = weak.clone();
        view.add_HistoryChanged(
            &HistoryChangedEventHandler::create(Box::new(move |_, _| {
                if let Some(inner) = tab.upgrade() {
                    inner.changed();
                }
                Ok(())
            })),
            &mut token,
        )?;
        let tab = weak.clone();
        view.add_DocumentTitleChanged(
            &DocumentTitleChangedEventHandler::create(Box::new(move |_, _| {
                if let Some(inner) = tab.upgrade() {
                    inner.changed();
                }
                Ok(())
            })),
            &mut token,
        )?;
        let tab = weak.clone();
        view.add_WebMessageReceived(
            &WebMessageReceivedEventHandler::create(Box::new(move |_, args| {
                let (Some(inner), Some(args)) = (tab.upgrade(), args) else { return Ok(()) };
                let mut text = PWSTR::null();
                if args.TryGetWebMessageAsString(&mut text).is_err() {
                    return Ok(());
                }
                let text = take_pwstr(text);
                let mut source = PWSTR::null();
                let _ = args.Source(&mut source);
                inner.message(&text, &take_pwstr(source));
                Ok(())
            })),
            &mut token,
        )?;
        // A page that opens another (`target="_blank"`, `window.open`): a
        // tab of its own that knows its opener, so a sign-in window can
        // answer it. A link clicked with Ctrl opens behind (with Maiusc in
        // front), as a plain tab.
        let tab = weak.clone();
        view.add_NewWindowRequested(
            &NewWindowRequestedEventHandler::create(Box::new(move |_, args| {
                let (Some(inner), Some(args)) = (tab.upgrade(), args) else { return Ok(()) };
                let mut uri = PWSTR::null();
                let _ = args.Uri(&mut uri);
                let url = take_pwstr(uri);
                let (control, _, shift) = MODIFIERS.with(Cell::get);
                let mut user = BOOL::default();
                args.IsUserInitiated(&mut user)?;
                if control && user.as_bool() && !url.is_empty() {
                    args.SetHandled(true)?;
                    inner.send(WebEvent::OpenTab { url, background: !shift });
                    return Ok(());
                }
                let deferral = args.GetDeferral()?;
                let page = WebView::opened(
                    sail_core::new_tab_id(),
                    inner.pages_host.get().unwrap_or(inner.host),
                    inner.sink.clone(),
                    inner.profile.clone(),
                    NewPageRequest { args: args.clone(), deferral },
                );
                inner.send(WebEvent::NewPage { opener: inner.tab, page: NewPage(Rc::new(page)), url });
                Ok(())
            })),
            &mut token,
        )?;
        // Camera, microphone and position: asked of Sail, which remembers
        // the answer by site; anything else as WebView2 asks it.
        let tab = weak.clone();
        view.add_PermissionRequested(
            &PermissionRequestedEventHandler::create(Box::new(move |_, args| {
                let (Some(inner), Some(args)) = (tab.upgrade(), args) else { return Ok(()) };
                let mut kind = COREWEBVIEW2_PERMISSION_KIND::default();
                args.PermissionKind(&mut kind)?;
                let permission = match kind {
                    COREWEBVIEW2_PERMISSION_KIND_CAMERA => Permission::Camera,
                    COREWEBVIEW2_PERMISSION_KIND_MICROPHONE => Permission::Microphone,
                    COREWEBVIEW2_PERMISSION_KIND_GEOLOCATION => Permission::Location,
                    _ => return Ok(()),
                };
                let mut uri = PWSTR::null();
                args.Uri(&mut uri)?;
                let Some(site) = host_of(&take_pwstr(uri)) else { return Ok(()) };
                let deferral = args.GetDeferral()?;
                let request = PermissionRequest::new(inner.tab, site, permission, move |allowed| {
                    let state = if allowed { COREWEBVIEW2_PERMISSION_STATE_ALLOW } else { COREWEBVIEW2_PERMISSION_STATE_DENY };
                    // The request is WebView2's, still waiting.
                    let _ = args.SetState(state);
                    let _ = deferral.Complete();
                });
                inner.send(WebEvent::Permission(request));
                Ok(())
            })),
            &mut token,
        )?;
        let tab = weak.clone();
        view.add_ProcessFailed(
            &ProcessFailedEventHandler::create(Box::new(move |_, _| {
                if let Some(inner) = tab.upgrade() {
                    inner.send(WebEvent::Crashed(inner.tab));
                }
                Ok(())
            })),
            &mut token,
        )?;
        let tab = weak.clone();
        view.add_WindowCloseRequested(
            &WindowCloseRequestedEventHandler::create(Box::new(move |_, _| {
                if let Some(inner) = tab.upgrade() {
                    inner.send(WebEvent::CloseRequested(inner.tab));
                }
                Ok(())
            })),
            &mut token,
        )?;
        // The menu of the right click, in Sail's words.
        if let Ok(view11) = view.cast::<ICoreWebView2_11>() {
            let tab = weak.clone();
            view11.add_ContextMenuRequested(
                &ContextMenuRequestedEventHandler::create(Box::new(move |_, args| {
                    let (Some(inner), Some(args)) = (tab.upgrade(), args) else { return Ok(()) };
                    adjust_page_menu(&inner, &args)
                })),
                &mut token,
            )?;
        }
        // A response that becomes a download goes to Sail's panel.
        if let Ok(view4) = view.cast::<ICoreWebView2_4>() {
            let tab = weak.clone();
            view4.add_DownloadStarting(
                &DownloadStartingEventHandler::create(Box::new(move |_, args| {
                    let (Some(inner), Some(args)) = (tab.upgrade(), args) else { return Ok(()) };
                    // The navigation it ends was no failure: the page stays,
                    // and its requests still come from its address.
                    if inner.cut_off.borrow_mut().take().is_some()
                        && let Some(view) = inner.view.borrow().clone()
                    {
                        let mut source = PWSTR::null();
                        view.Source(&mut source)?;
                        *inner.page_url.borrow_mut() = take_pwstr(source);
                    }
                    if let Err(error) = crate::downloads::starting(&args, inner.tab, inner.host, &inner.sink) {
                        eprintln!("sail: il download non parte: {error}");
                    }
                    Ok(())
                })),
                &mut token,
            )?;
        }
        // Sail's shortcuts while the page has the keyboard: WebView2 hears
        // the keys first, so the ones that may be Sail's go to the window,
        // which runs them as GPUI would.
        let tab = weak.clone();
        controller.add_AcceleratorKeyPressed(
            &AcceleratorKeyPressedEventHandler::create(Box::new(move |_, args| {
                let (Some(inner), Some(args)) = (tab.upgrade(), args) else { return Ok(()) };
                let mut kind = COREWEBVIEW2_KEY_EVENT_KIND::default();
                args.KeyEventKind(&mut kind)?;
                let down = kind == COREWEBVIEW2_KEY_EVENT_KIND_KEY_DOWN || kind == COREWEBVIEW2_KEY_EVENT_KIND_SYSTEM_KEY_DOWN;
                let mut key = 0u32;
                args.VirtualKey(&mut key)?;
                if note_modifier(key, down) {
                    return Ok(());
                }
                if let Some(keystroke) = shortcut(key).filter(|_| down) {
                    args.SetHandled(true)?;
                    inner.send(WebEvent::Keystroke(keystroke));
                }
                Ok(())
            })),
            &mut token,
        )?;
    }
    Ok(())
}

// MARK: Free functions

/// The sites the concentration keeps away, and when it ends; `None` when
/// it is over.
pub fn set_focus(focus: Option<(Vec<String>, String)>) {
    FOCUS.with_borrow_mut(|current| *current = focus);
}

/// Sets what Sail does to the addresses: take the tracking parameters out,
/// and try https for plain http.
pub fn set_navigation_options(strip_tracking: bool, upgrade_https: bool) {
    NAVIGATION.with(|options| options.set((strip_tracking, upgrade_https)));
}

/// Forgets a profile's data (`None`: Sail's own): of one site, or of all.
/// WebView2 reaches a profile through one of its live pages; with none
/// open there is nothing it can clear now.
pub(crate) fn clear_data(profile: Option<&str>, site: Option<&str>, done: impl FnOnce() + 'static) {
    let name = profile.map(|profile| profile.strip_prefix("private:").unwrap_or(profile)).unwrap_or("Sail").to_string();
    let view = VIEWS.with_borrow(|views| {
        views.iter().filter(|(profile, _)| *profile == name).find_map(|(_, view)| view.upgrade()).and_then(|inner| inner.view.borrow().clone())
    });
    let Some(view) = view else {
        done();
        return;
    };
    match site {
        Some(site) => {
            // Every origin of the site, with and without www, and its cookies.
            let origins: Vec<String> = ["https://", "http://", "https://www.", "http://www."].iter().map(|scheme| format!("{scheme}{site}")).collect();
            for origin in origins {
                let parameters = serde_json::json!({ "origin": origin, "storageTypes": "all" }).to_string();
                let handler = CallDevToolsProtocolMethodCompletedHandler::create(Box::new(|_, _| Ok(())));
                // SAFETY: a live view; the strings live through the call.
                let _ = unsafe { view.CallDevToolsProtocolMethod(windows::core::w!("Storage.clearDataForOrigin"), &HSTRING::from(parameters), &handler) };
            }
            done();
        }
        None => {
            let profile = view.cast::<ICoreWebView2_13>().ok().and_then(|view| unsafe { view.Profile() }.ok()).and_then(|profile| profile.cast::<ICoreWebView2Profile2>().ok());
            let Some(profile) = profile else {
                done();
                return;
            };
            let done = RefCell::new(Some(done));
            let handler = ClearBrowsingDataCompletedHandler::create(Box::new(move |_| {
                if let Some(done) = done.borrow_mut().take() {
                    done();
                }
                Ok(())
            }));
            // SAFETY: a live profile.
            let _ = unsafe { profile.ClearBrowsingDataAll(&handler) };
        }
    }
}

/// Reads a text from the web, outside the pages, with Windows' curl.
pub fn fetch_text(address: &str, done: impl FnOnce(Result<String, String>) + Send + 'static) {
    let address = address.to_string();
    std::thread::spawn(move || {
        let output = crate::quiet(crate::system32("curl.exe")).args(["-fsSL", "--max-time", "30", &address]).output();
        done(match output {
            Ok(output) if output.status.success() => Ok(String::from_utf8_lossy(&output.stdout).into_owned()),
            Ok(_) => Err("La richiesta non è riuscita.".into()),
            Err(error) => Err(error.to_string()),
        });
    });
}

/// Reads bytes from the web, with their type, outside the pages.
pub fn fetch_bytes(address: &str, done: impl FnOnce(Result<(Vec<u8>, String), String>) + Send + 'static) {
    let address = address.to_string();
    std::thread::spawn(move || {
        let file = std::env::temp_dir().join(format!("sail-fetch-{}", std::process::id()));
        let output = crate::quiet(crate::system32("curl.exe"))
            .args(["-fsSL", "--max-time", "30", "-w", "%{content_type}", "-o"])
            .arg(&file)
            .arg(&address)
            .output();
        let result = match output {
            Ok(output) if output.status.success() => std::fs::read(&file)
                .map(|bytes| (bytes, String::from_utf8_lossy(&output.stdout).into_owned()))
                .map_err(|error| error.to_string()),
            Ok(_) => Err("La richiesta non è riuscita.".into()),
            Err(error) => Err(error.to_string()),
        };
        let _ = std::fs::remove_file(&file);
        done(result);
    });
}

/// A private window's data lives in memory and goes with it.
pub fn forget_private_store(_profile: &str) {}

/// A new profile identifier.
pub fn new_profile_id() -> String {
    windows::core::GUID::new().map(|guid| format!("{guid:?}").to_lowercase()).unwrap_or_else(|_| {
        let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|t| t.as_nanos()).unwrap_or(0);
        format!("{nanos:032x}")
    })
}

/// Windows does not reopen windows by itself.
pub fn opt_out_of_restoration(_host: NonNull<c_void>) {}

/// Gives the window's own native window the keyboard again, for GPUI's
/// fields.
pub fn focus_host(host: NonNull<c_void>) {
    // SAFETY: the window is Sail's.
    let _ = unsafe { SetFocus(Some(crate::hwnd(host))) };
}

/// The pointer over the pages is WebView2's own.
pub fn refresh_cursor(_host: NonNull<c_void>) {}
