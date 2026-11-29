//! The page of each tab on Windows: a WebView2 in a child window of the
//! window GPUI draws, and the events Sail needs back from it.
//!
//! WebView2 makes its views asynchronously: first the environment (one for
//! all of Sail, its data in `WebView2` under Sail's local data), then a
//! controller for each tab. A `WebView` exists at once and keeps what it is
//! asked (the address, where it stands, whether it shows, the zoom) until
//! its controller arrives, then hands it over.
//!
//! What WebKit gives the Mac's crate for free and WebView2 does not (the
//! search in the page, the adblock's rules, the developer tools' data, the
//! saved history of a tab) answers as if there were nothing yet: the phases
//! of `docs/PIANO-WINDOWS.md` fill it in.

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
    AcceleratorKeyPressedEventHandler, AddScriptToExecuteOnDocumentCreatedCompletedHandler,
    ContentLoadingEventHandler, CoreWebView2EnvironmentOptions, CreateCoreWebView2ControllerCompletedHandler,
    CreateCoreWebView2EnvironmentCompletedHandler, DOMContentLoadedEventHandler, DocumentTitleChangedEventHandler,
    ExecuteScriptCompletedHandler, HistoryChangedEventHandler, NavigationCompletedEventHandler,
    NavigationStartingEventHandler, NewWindowRequestedEventHandler, ProcessFailedEventHandler,
    SourceChangedEventHandler, WebMessageReceivedEventHandler, WindowCloseRequestedEventHandler, take_pwstr,
};
use windows::Win32::Foundation::{HWND, RECT};
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::Input::KeyboardAndMouse::SetFocus;
use windows::core::{BOOL, HSTRING, Interface, PCWSTR, PWSTR};

use crate::{Sink, WebEvent, parse_login, parse_media, parse_message, scripts};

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

// MARK: The view of a tab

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
/// it (phase 3 of `docs/PIANO-WINDOWS.md`: for now such pages open in a new
/// tab of their own).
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
        let inner = Rc::new(Inner {
            tab,
            host: crate::hwnd(host),
            sink,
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
        });
        let (private, name) = match profile {
            Some(profile) => match profile.strip_prefix("private:") {
                Some(id) => (true, id.to_string()),
                None => (false, profile.to_string()),
            },
            None => (false, "Sail".to_string()),
        };
        let weak = Rc::downgrade(&inner);
        with_environment(move |environment| {
            let Some(host) = weak.upgrade().map(|inner| inner.host) else { return };
            if let Err(error) = create_controller(environment, host, &name, private, weak) {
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

    /// Lets the clicks through to GPUI (the docked video, phase 5).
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

    /// The search in the page (phase 3).
    pub fn find(&self, _text: &str, _backwards: bool, done: impl Fn(bool) + 'static) {
        done(false);
    }

    pub fn count_matches(&self, _text: &str, done: impl Fn(usize) + 'static) {
        done(0);
    }

    pub fn clear_find(&self) {}

    pub fn store_answer(&self, id: &str, installed: bool) {
        let id = id.replace(|c: char| !c.is_ascii_alphanumeric(), "");
        self.run(&format!("window.__sailInstalled && window.__sailInstalled('{id}', {installed})"));
    }

    /// Shows or hides the page.
    pub fn set_visible(&self, visible: bool) {
        self.inner.visible.set(visible);
        if let Some(controller) = self.controller() {
            // SAFETY: a live controller.
            let _ = unsafe { controller.SetIsVisible(visible) };
        }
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

    /// Goes on with a paused download (phase 5).
    pub fn resume_download(&self, _data: &[u8], _id: u64, _sink: Sink) {}

    /// A small picture of the page (phase 5, for the tabs' previews).
    pub fn snapshot(&self, done: impl FnOnce(Option<Vec<u8>>) + 'static) {
        done(None);
    }

    /// The page as a PDF (phase 3).
    pub fn create_pdf(&self, done: impl FnOnce(Option<Vec<u8>>) + 'static) {
        done(None);
    }

    pub fn source(&self, done: impl FnOnce(Option<String>) + 'static) {
        self.eval("document.documentElement.outerHTML", move |json| {
            done(json.and_then(|json| serde_json::from_str::<String>(&json).ok()));
        });
    }

    /// Shows `text` as it is, in a fixed-width font, instead of a page.
    pub fn show_text(&self, title: &str, text: &str) {
        let escape = |text: &str| text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;");
        let html = format!(
            "<!doctype html><meta charset=utf-8><meta name=color-scheme content=dark><title>{}</title>\
             <style>body{{margin:0;background:#0b1426;color:#d8deea}}pre{{margin:0;padding:20px;\
             font:12px/1.5 ui-monospace,Consolas,monospace;white-space:pre-wrap;word-break:break-word}}</style>\
             <pre>{}</pre>",
            escape(title),
            escape(text)
        );
        if let Some(view) = self.view() {
            // SAFETY: a live view, and the page lives through the call.
            let _ = unsafe { view.NavigateToString(&HSTRING::from(html)) };
        }
    }

    /// The simplified reading (phase 3).
    pub fn reader(&self, done: impl FnOnce(Option<(String, String, String)>) + 'static) {
        done(None);
    }

    pub fn show_article(&self, _title: &str, _byline: &str, _content: &str, _base: &str) {}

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

    /// Sail's developer tools (phase 6).
    pub fn set_devtools(&self, _on: bool) {}

    pub fn devtools(&self) -> bool {
        false
    }

    pub fn devtools_eval(&self, _code: &str, done: impl FnOnce(Result<String, String>) + 'static) {
        done(Err("Gli strumenti su Windows arrivano con la fase 6.".into()));
    }

    pub fn devtools_run(&self, _code: &str, done: impl FnOnce(Result<String, String>) + 'static) {
        done(Err("Gli strumenti su Windows arrivano con la fase 6.".into()));
    }

    pub fn cookies(&self, _host: &str, done: impl FnOnce(Vec<crate::Cookie>) + 'static) {
        done(Vec::new());
    }

    pub fn style_inspector(&self, _dark: bool) -> bool {
        false
    }

    /// Loads the page again without the cache (phase 3: for now as Reload).
    pub fn reload_from_origin(&self) {
        self.reload();
    }

    /// How far the page has loaded, from 0 to 1.
    pub fn progress(&self) -> f64 {
        self.inner.progress.get()
    }

    /// Whether the page uses the camera and the microphone (phase 3).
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

    /// The adblock's rules (phase 4).
    pub fn set_rule_lists(&self, _lists: &[crate::RuleList]) {}

    pub fn set_blocking(&self, _lists: &[crate::RuleList], _scriptlets: bool) {}

    /// Gives the page the keyboard.
    pub fn focus(&self) {
        if let Some(controller) = self.controller() {
            // SAFETY: a live controller.
            let _ = unsafe { controller.MoveFocus(COREWEBVIEW2_MOVE_FOCUS_REASON_PROGRAMMATIC) };
        }
    }

    /// The picture in picture (phase 5).
    pub fn set_picture_in_picture(&self, _on: bool) {}

    pub fn security(&self) -> crate::Security {
        crate::Security::default()
    }

    pub fn delete_cookie(&self, _name: &str, _domain: &str, _path: &str, done: impl FnOnce() + 'static) {
        done();
    }

    /// The device view and the page's rendering (phase 6).
    pub fn set_magnification(&self, _magnification: f64) {}

    pub fn set_view_scale(&self, _scale: f64) {}

    pub fn set_user_agent(&self, _agent: Option<&str>) {}

    pub fn set_page_appearance(&self, _dark: Option<bool>) {}

    pub fn set_media_type(&self, _media: Option<&str>) {}

    /// Runs one of Sail's scripts in the page, ignoring the result.
    fn run(&self, script: &str) {
        self.eval(script, |_| {});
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
        // Sail shows the link's address, the zoom and the menus itself.
        settings.SetIsStatusBarEnabled(false)?;
        settings.SetIsZoomControlEnabled(false)?;
        settings.SetAreDevToolsEnabled(true)?;

        let scripts = [
            scripts::bind(scripts::PAGE, POST),
            at_document_end(&scripts::bind(&scripts::store_button(), POST)),
            at_document_end(&scripts::bind(scripts::LOGINS, POST)),
            scripts::YOUTUBE_ADS.to_string(),
            scripts::TWITCH_ADS.to_string(),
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
        let waiting = inner.waiting_url.borrow_mut().take();
        if let Some(url) = waiting {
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
            let host = url::Url::parse(source).ok().and_then(|url| url.host_str().map(str::to_string)).unwrap_or_default();
            if let Some(event) = parse_login(self.tab, &host, text) {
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
            &NavigationStartingEventHandler::create(Box::new(move |_, _| {
                if let Some(inner) = tab.upgrade() {
                    inner.loading.set(true);
                    inner.progress.set(0.1);
                    inner.frames.borrow_mut().clear();
                    inner.changed();
                }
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
                        inner.changed();
                    }
                    Ok(())
                })),
                &mut token,
            )?;
        }
        let tab = weak.clone();
        view.add_NavigationCompleted(
            &NavigationCompletedEventHandler::create(Box::new(move |_, _| {
                if let Some(inner) = tab.upgrade() {
                    inner.loading.set(false);
                    inner.progress.set(1.);
                    inner.has_page.set(true);
                    inner.changed();
                }
                Ok(())
            })),
            &mut token,
        )?;
        let tab = weak.clone();
        view.add_SourceChanged(
            &SourceChangedEventHandler::create(Box::new(move |_, _| {
                if let Some(inner) = tab.upgrade() {
                    inner.changed();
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
        // A page that opens another (`target="_blank"`, `window.open`): for
        // now a tab of its own, without `window.opener` (phase 3).
        let tab = weak.clone();
        view.add_NewWindowRequested(
            &NewWindowRequestedEventHandler::create(Box::new(move |_, args| {
                let (Some(inner), Some(args)) = (tab.upgrade(), args) else { return Ok(()) };
                let mut uri = PWSTR::null();
                let _ = args.Uri(&mut uri);
                let url = take_pwstr(uri);
                args.SetHandled(true)?;
                if !url.is_empty() {
                    inner.send(WebEvent::OpenTab { url, background: false });
                }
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

/// The concentration's sites, kept away while it lasts (phase 3).
pub fn set_focus(_focus: Option<(Vec<String>, String)>) {}

/// Tracking parameters taken away and https first (phase 3).
pub fn set_navigation_options(_strip_tracking: bool, _upgrade_https: bool) {}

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
