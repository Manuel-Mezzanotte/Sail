//! The extensions on Windows. WebView2 runs them: each profile with a live
//! page gets every extension of Sail's `extensions` folder
//! (`AddBrowserExtension`), and keeps it from one start to the next with
//! its data. What WebView2 does not have, Sail makes:
//! - the buttons, from the manifest (name and icon; WebView2 does not tell
//!   an extension's count or a changed icon);
//! - the button's popup, a small window of Sail's with a WebView2 on the
//!   extension's page, sized to its content, gone when it loses the front;
//! - the page of settings, in a window of its own, or in a tab when the
//!   extension asks for one.
//!
//! WebView2 gives an extension what its manifest asks, so there is nothing
//! to take back one by one; its own tabs API sees WebView2's pages, not
//! Sail's tabs, and nothing to tell it here.

use std::cell::{Cell, RefCell};
use std::ffi::c_void;
use std::path::{Path, PathBuf};
use std::ptr::NonNull;
use std::rc::{Rc, Weak};

use sail_core::TabId;
use webview2_com::Microsoft::Web::WebView2::Win32::*;
use webview2_com::{
    BrowserExtensionRemoveCompletedHandler, ProfileAddBrowserExtensionCompletedHandler,
    ProfileGetBrowserExtensionsCompletedHandler, take_pwstr,
};
use windows::Win32::Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::{
    DWMWA_USE_IMMERSIVE_DARK_MODE, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND, DwmSetWindowAttribute,
};
use windows::Win32::Graphics::Gdi::ClientToScreen;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::WindowsAndMessaging::{
    CS_DROPSHADOW, CreateWindowExW, DefWindowProcW, DestroyWindow, GetClientRect, RegisterClassW,
    SW_SHOW, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOZORDER, SetWindowPos, ShowWindow, WA_INACTIVE, WINDOW_EX_STYLE,
    WM_ACTIVATE, WM_CLOSE, WM_SIZE, WNDCLASSW, WS_CLIPCHILDREN, WS_EX_TOOLWINDOW, WS_OVERLAPPEDWINDOW, WS_POPUP,
};
use windows::core::{BOOL, HSTRING, Interface, PWSTR, w};

pub use sail_web::extensions::{Action, Asked, Extension, Reply, Request};

use crate::{Sink, WebEvent, WebView};

/// A window, as the extensions know it.
pub type WindowId = u64;

/// What a window tells the extensions about one of its tabs.
pub struct TabInfo<'a> {
    pub id: TabId,
    pub url: &'a str,
    pub title: &'a str,
    pub loading: bool,
    /// A favorite: always there, at the top.
    pub pinned: bool,
    pub audible: bool,
    /// `None` while the tab sleeps.
    pub web: Option<&'a WebView>,
}

/// What a window tells the extensions about itself.
pub struct WindowInfo<'a> {
    pub id: WindowId,
    /// The window's own native window.
    pub host: NonNull<c_void>,
    /// The window is the one in front, with the keyboard.
    pub focused: bool,
    /// Every tab, in the sidebar's order: favorites, then each space.
    pub tabs: Vec<TabInfo<'a>>,
    pub active: Option<TabId>,
    /// Where the window's requests go.
    pub sink: Sink,
}

/// What Sail read of an extension's manifest.
struct Manifest {
    name: String,
    version: String,
    description: String,
    /// The button's words, icon and popup page, for an extension with one.
    action: Option<ButtonInfo>,
    /// The page of settings, and whether it wants a tab.
    options: Option<(String, bool)>,
}

struct ButtonInfo {
    label: String,
    icon: Option<Rc<Vec<u8>>>,
    popup: Option<String>,
}

/// An extension Sail loaded.
struct Loaded {
    /// Its folder's name under `extensions`.
    id: String,
    dir: PathBuf,
    manifest: Manifest,
    /// WebView2's id for it, its pages' address, once a profile has it.
    engine_id: RefCell<Option<String>>,
    /// The extension in each profile, to take it out again.
    engines: RefCell<Vec<(String, ICoreWebView2BrowserExtension)>>,
    /// Why WebView2 would not load it.
    problem: RefCell<Option<String>>,
}

impl Loaded {
    fn extension(&self) -> Extension {
        Extension {
            id: self.id.clone(),
            name: self.manifest.name.clone(),
            version: self.manifest.version.clone(),
            description: self.manifest.description.clone(),
            problems: Vec::new(),
            has_options: self.manifest.options.is_some(),
        }
    }

    /// The address of one of its pages.
    fn page(&self, page: &str) -> Option<String> {
        let id = self.engine_id.borrow().clone()?;
        Some(format!("chrome-extension://{id}/{}", page.trim_start_matches('/')))
    }
}

/// What kind of window of an extension's is open.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Popup,
    Options,
}

/// The popup or the page of settings open now (one at a time).
struct Opened {
    window: HWND,
    kind: Kind,
    extension: String,
    web: Rc<WebView>,
}

thread_local! {
    static LOADED: RefCell<Vec<Rc<Loaded>>> = const { RefCell::new(Vec::new()) };
    /// The profiles with a live page, by name.
    static PROFILES: RefCell<Vec<(String, ICoreWebView2Profile7)>> = const { RefCell::new(Vec::new()) };
    static CHANGED: RefCell<Option<Rc<dyn Fn()>>> = const { RefCell::new(None) };
    /// Sail's windows and where their requests go, for the popups' links.
    static WINDOWS: RefCell<Vec<(WindowId, isize, Sink)>> = const { RefCell::new(Vec::new()) };
    static OPEN: RefCell<Option<Opened>> = const { RefCell::new(None) };
}

/// Whether this Windows can load extensions: WebView2 has done so since
/// its version 1.0.2210 (2023).
pub fn supported() -> bool {
    true
}

/// What an extension was allowed after it was installed: WebView2 gives
/// what the manifest asks, nothing to take back one by one.
pub fn granted(_id: &str) -> Vec<String> {
    Vec::new()
}

pub fn revoke(_id: &str, _line: &str) {}

/// Whether an extension may read every site: what its manifest asks.
pub fn has_all_sites(id: &str) -> bool {
    let Some(loaded) = find(id) else { return false };
    let Ok(text) = std::fs::read(loaded.dir.join("manifest.json")) else { return false };
    let Ok(manifest) = serde_json::from_slice::<serde_json::Value>(&text) else { return false };
    ["host_permissions", "permissions"].iter().any(|key| {
        manifest[*key].as_array().is_some_and(|list| {
            list.iter().filter_map(|value| value.as_str()).any(|value| matches!(value, "<all_urls>" | "*://*/*" | "http://*/*" | "https://*/*"))
        })
    })
}

/// WebView2 decides the sites with the manifest: nothing to change here.
pub fn set_all_sites(_id: &str, _allowed: bool) {}

/// Whether an address is one of a loaded extension's pages.
pub fn serves(url: &str) -> bool {
    let Some(rest) = url.strip_prefix("chrome-extension://") else { return false };
    let host = rest.split('/').next().unwrap_or_default();
    LOADED.with_borrow(|loaded| loaded.iter().any(|extension| extension.engine_id.borrow().as_deref() == Some(host)))
}

/// Calls `callback` when the extensions' buttons change.
pub fn on_change(callback: impl Fn() + 'static) {
    CHANGED.with_borrow_mut(|kept| *kept = Some(Rc::new(callback)));
}

fn changed() {
    if let Some(callback) = CHANGED.with_borrow(Clone::clone) {
        callback();
    }
}

fn find(id: &str) -> Option<Rc<Loaded>> {
    LOADED.with_borrow(|loaded| loaded.iter().find(|extension| extension.id == id).cloned())
}

/// Loads the extension in `dir` into every profile with a live page (the
/// others get it when their first page opens).
pub fn load(dir: &Path, id: &str, done: impl FnOnce(Result<Extension, String>) + 'static) {
    // The answer comes a moment later, as WebKit's does: the app asks from
    // the middle of an update.
    let manifest = match read_manifest(dir) {
        Ok(manifest) => manifest,
        Err(why) => return crate::later::later(move || done(Err(why))),
    };
    let loaded = Rc::new(Loaded {
        id: id.to_string(),
        dir: dir.to_path_buf(),
        manifest,
        engine_id: RefCell::new(None),
        engines: RefCell::new(Vec::new()),
        problem: RefCell::new(None),
    });
    LOADED.with_borrow_mut(|list| {
        list.retain(|extension| extension.id != id);
        list.push(loaded.clone());
    });
    let profiles = PROFILES.with_borrow(Clone::clone);
    for (name, profile) in profiles {
        add_to(&profile, &name, &loaded, None);
    }
    let extension = loaded.extension();
    crate::later::later(move || done(Ok(extension)));
    changed();
}

/// Takes the extension out of every profile; its folder stays.
pub fn unload(id: &str) {
    let Some(loaded) = find(id) else { return };
    LOADED.with_borrow_mut(|list| list.retain(|extension| extension.id != id));
    for (_, engine) in loaded.engines.take() {
        let handler = BrowserExtensionRemoveCompletedHandler::create(Box::new(|_| Ok(())));
        // SAFETY: WebView2's extension, still alive.
        let _ = unsafe { engine.Remove(&handler) };
    }
    if OPEN.with_borrow(|open| open.as_ref().is_some_and(|open| open.extension == id)) {
        close_open();
    }
    changed();
}

/// Why an extension does not work, if Sail knows.
pub fn warning(id: &str) -> Option<String> {
    let loaded = find(id)?;
    if let Some(problem) = loaded.problem.borrow().clone() {
        return Some(problem);
    }
    (loaded.manifest.action.as_ref().is_some_and(|action| action.popup.is_none()))
        .then(|| "Il suo pulsante non ha una finestrella: su Windows Sail non può avvisare l'estensione del clic.".into())
}

/// Adds `loaded` to a profile; `ready` hears when it is done.
fn add_to(profile: &ICoreWebView2Profile7, name: &str, loaded: &Rc<Loaded>, ready: Option<Rc<dyn Fn()>>) {
    let path = HSTRING::from(loaded.dir.as_os_str());
    let weak = Rc::downgrade(loaded);
    let name = name.to_string();
    let handler = ProfileAddBrowserExtensionCompletedHandler::create(Box::new(move |result, extension| {
        if let Some(loaded) = weak.upgrade() {
            match (result, extension) {
                (Ok(()), Some(extension)) => {
                    let mut id = PWSTR::null();
                    // SAFETY: the extension WebView2 just added.
                    unsafe { extension.Id(&mut id)? };
                    *loaded.engine_id.borrow_mut() = Some(take_pwstr(id));
                    loaded.engines.borrow_mut().retain(|(profile, _)| *profile != name);
                    loaded.engines.borrow_mut().push((name.clone(), extension));
                    loaded.problem.borrow_mut().take();
                }
                (Err(error), _) => {
                    eprintln!("sail: WebView2 non carica l'estensione {}: {error}", loaded.id);
                    *loaded.problem.borrow_mut() = Some(format!("WebView2 non la carica: {}", error.message()));
                }
                _ => {}
            }
            changed();
        }
        if let Some(ready) = &ready {
            ready();
        }
        Ok(())
    }));
    // SAFETY: a live profile; the path lives through the call.
    if let Err(error) = unsafe { profile.AddBrowserExtension(&path, &handler) } {
        *loaded.problem.borrow_mut() = Some(format!("WebView2 non la carica: {}", error.message()));
    }
}

/// A profile's first page is ready: the profile gets Sail's extensions,
/// and loses the ones an earlier start left that Sail no longer has.
pub(crate) fn profile_ready(view: &ICoreWebView2, name: &str) {
    if PROFILES.with_borrow(|profiles| profiles.iter().any(|(known, _)| known == name)) {
        return;
    }
    // SAFETY: a live view; its profile, if WebView2 is new enough.
    let profile = unsafe { view.cast::<ICoreWebView2_13>().and_then(|view| view.Profile()) }
        .and_then(|profile| profile.cast::<ICoreWebView2Profile7>());
    let Ok(profile) = profile else { return };
    PROFILES.with_borrow_mut(|profiles| profiles.push((name.to_string(), profile.clone())));
    let name = name.to_string();
    let listed = ProfileGetBrowserExtensionsCompletedHandler::create(Box::new({
        let profile = profile.clone();
        move |_, list| {
            let before = list.map(|list| extensions_in(&list)).unwrap_or_default();
            let loaded = LOADED.with_borrow(Clone::clone);
            // Once every add has answered, what Sail did not add goes.
            let waiting = Rc::new(Cell::new(loaded.len()));
            let tidy: Rc<dyn Fn()> = Rc::new({
                let waiting = waiting.clone();
                move || {
                    waiting.set(waiting.get().saturating_sub(1));
                    if waiting.get() > 0 {
                        return;
                    }
                    let kept: Vec<String> = LOADED.with_borrow(|loaded| loaded.iter().filter_map(|extension| extension.engine_id.borrow().clone()).collect());
                    let all_answered = LOADED.with_borrow(|loaded| loaded.iter().all(|extension| extension.problem.borrow().is_none()));
                    if !all_answered {
                        return;
                    }
                    for (id, engine) in &before {
                        if !kept.contains(id) {
                            let handler = BrowserExtensionRemoveCompletedHandler::create(Box::new(|_| Ok(())));
                            // SAFETY: WebView2's extension, still alive.
                            let _ = unsafe { engine.Remove(&handler) };
                        }
                    }
                }
            });
            for extension in &loaded {
                add_to(&profile, &name, extension, Some(tidy.clone()));
            }
            Ok(())
        }
    }));
    // SAFETY: a live profile.
    let _ = unsafe { profile.GetBrowserExtensions(&listed) };
}

/// The extensions a profile has, with WebView2's ids.
fn extensions_in(list: &ICoreWebView2BrowserExtensionList) -> Vec<(String, ICoreWebView2BrowserExtension)> {
    let mut found = Vec::new();
    let mut count = 0;
    // SAFETY: WebView2's list, read in its bounds.
    unsafe {
        if list.Count(&mut count).is_err() {
            return found;
        }
        for index in 0..count {
            let Ok(extension) = list.GetValueAtIndex(index) else { continue };
            let mut id = PWSTR::null();
            if extension.Id(&mut id).is_ok() {
                found.push((take_pwstr(id), extension));
            }
        }
    }
    found
}

// MARK: The manifest

fn read_manifest(dir: &Path) -> Result<Manifest, String> {
    let text = std::fs::read(dir.join("manifest.json")).map_err(|_| "manca manifest.json".to_string())?;
    let manifest: serde_json::Value = serde_json::from_slice(&text).map_err(|error| format!("manifest.json non si legge: {error}"))?;
    let messages = messages(dir, manifest["default_locale"].as_str());
    let text_of = |value: &serde_json::Value| localized(value.as_str().unwrap_or_default(), &messages);
    let name = text_of(&manifest["name"]);
    let button = ["action", "browser_action", "page_action"].iter().map(|key| &manifest[*key]).find(|value| value.is_object());
    let action = button.map(|button| ButtonInfo {
        label: Some(text_of(&button["default_title"])).filter(|label| !label.is_empty()).unwrap_or_else(|| name.clone()),
        icon: icon(dir, &button["default_icon"]).or_else(|| icon(dir, &manifest["icons"])),
        popup: button["default_popup"].as_str().filter(|page| !page.is_empty()).map(str::to_string),
    });
    let options = manifest["options_ui"]["page"]
        .as_str()
        .map(|page| (page.to_string(), sail_core::extensions::options_in_tab(&manifest)))
        .or_else(|| manifest["options_page"].as_str().map(|page| (page.to_string(), true)));
    Ok(Manifest {
        name,
        version: manifest["version"].as_str().unwrap_or_default().to_string(),
        description: text_of(&manifest["description"]),
        action,
        options,
    })
}

/// The extension's words in Italian, else in its own language.
fn messages(dir: &Path, default: Option<&str>) -> serde_json::Value {
    let mut languages = vec!["it".to_string(), "it_IT".to_string()];
    if let Some(default) = default {
        languages.push(default.to_string());
    }
    languages.push("en".into());
    languages
        .iter()
        .find_map(|language| std::fs::read(dir.join("_locales").join(language).join("messages.json")).ok())
        .and_then(|text| serde_json::from_slice(&text).ok())
        .unwrap_or_default()
}

/// `__MSG_name__` as the extension says it.
fn localized(text: &str, messages: &serde_json::Value) -> String {
    let Some(key) = text.strip_prefix("__MSG_").and_then(|rest| rest.strip_suffix("__")) else { return text.to_string() };
    messages
        .as_object()
        .and_then(|messages| messages.iter().find(|(name, _)| name.eq_ignore_ascii_case(key)))
        .and_then(|(_, message)| message["message"].as_str())
        .unwrap_or(text)
        .to_string()
}

/// The icon nearest 32 pixels, as a 32-pixel PNG (16 points at twice the
/// pixels, as the buttons want).
fn icon(dir: &Path, icons: &serde_json::Value) -> Option<Rc<Vec<u8>>> {
    let path = match icons {
        serde_json::Value::String(path) => path.clone(),
        serde_json::Value::Object(sizes) => sizes
            .iter()
            .filter_map(|(size, path)| Some((size.parse::<i32>().ok()?, path.as_str()?)))
            .min_by_key(|(size, _)| if *size >= 32 { size - 32 } else { (32 - size) * 4 })?
            .1
            .to_string(),
        _ => return None,
    };
    let picture = image::open(dir.join(path.trim_start_matches('/'))).ok()?;
    let picture = picture.resize(32, 32, image::imageops::FilterType::Lanczos3);
    let mut png = Vec::new();
    picture.write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png).ok()?;
    Some(Rc::new(png))
}

// MARK: Buttons, popups, settings

/// The extensions' buttons for a tab.
pub fn actions(_tab: Option<TabId>) -> Vec<Action> {
    LOADED.with_borrow(|loaded| {
        loaded
            .iter()
            .filter_map(|extension| {
                let action = extension.manifest.action.as_ref()?;
                Some(Action {
                    extension: extension.id.clone(),
                    label: action.label.clone(),
                    badge: String::new(),
                    enabled: extension.engine_id.borrow().is_some(),
                    icon: action.icon.clone(),
                })
            })
            .collect()
    })
}

/// A click on an extension's button: its popup opens beside the button
/// (`beside`, in the sidebar) or under it; a second click closes it.
pub fn perform_action(extension: &str, _tab: Option<TabId>, host: NonNull<c_void>, rect: [f64; 4], beside: bool) {
    if OPEN.with_borrow(|open| open.as_ref().is_some_and(|open| open.kind == Kind::Popup && open.extension == extension)) {
        close_open();
        return;
    }
    let Some(loaded) = find(extension) else { return };
    let Some(url) = loaded.manifest.action.as_ref().and_then(|action| action.popup.as_deref()).and_then(|page| loaded.page(page)) else {
        return;
    };
    let [x, y, width, height] = rect;
    let at = if beside { (x + width + 6., y) } else { (x, y + height + 6.) };
    open_window(&loaded, Kind::Popup, &url, crate::hwnd(host), at, POPUP_SIZE);
}

/// Opens an extension's page of settings: in a tab when it asks for one,
/// else in a window of its own over Sail's.
pub fn open_options(id: &str, host: Option<NonNull<c_void>>) {
    let Some(loaded) = find(id) else { return };
    let Some((page, in_tab)) = loaded.manifest.options.clone() else { return };
    let Some(url) = loaded.page(&page) else { return };
    let host = host.map(crate::hwnd).or_else(|| WINDOWS.with_borrow(|windows| windows.first().map(|(_, host, _)| HWND(*host as *mut c_void))));
    let Some(host) = host else { return };
    if in_tab && let Some(sink) = sink_of(host) {
        sink(WebEvent::OpenTab { url, background: false });
        return;
    }
    // Centred over Sail's window.
    let scale = scale_of(host);
    let mut frame = RECT::default();
    // SAFETY: Sail's live window.
    let _ = unsafe { GetClientRect(host, &mut frame) };
    let (width, height) = (f64::from(frame.right) / scale, f64::from(frame.bottom) / scale);
    let at = (((width - OPTIONS_SIZE.0) / 2.).max(0.), ((height - OPTIONS_SIZE.1) / 2.).max(0.));
    open_window(&loaded, Kind::Options, &url, host, at, OPTIONS_SIZE);
}

/// The popup's first size, and the largest it grows to, in points.
const POPUP_SIZE: (f64, f64) = (360., 480.);
const POPUP_LARGEST: (f64, f64) = (800., 600.);
/// The window of settings' size, in points.
const OPTIONS_SIZE: (f64, f64) = (780., 600.);

fn scale_of(window: HWND) -> f64 {
    // SAFETY: a live window.
    f64::from(unsafe { GetDpiForWindow(window) }.max(96)) / 96.
}

/// Where a window's requests go.
fn sink_of(host: HWND) -> Option<Sink> {
    WINDOWS.with_borrow(|windows| windows.iter().find(|(_, window, _)| *window == host.0 as isize).map(|(_, _, sink)| sink.clone()))
}

/// Opens an extension's page in a window of Sail's, owned by `host`, its
/// top left at `at` points from `host`'s.
fn open_window(loaded: &Loaded, kind: Kind, url: &str, host: HWND, at: (f64, f64), size: (f64, f64)) {
    close_open();
    let scale = scale_of(host);
    let mut origin = POINT { x: (at.0 * scale) as i32, y: (at.1 * scale) as i32 };
    // SAFETY: a window class and a window of Sail's own, owned by Sail's
    // window, on the main thread.
    let window = unsafe {
        let _ = ClientToScreen(host, &mut origin);
        let Ok(module) = GetModuleHandleW(None) else { return };
        let instance = HINSTANCE(module.0);
        let class = WNDCLASSW {
            style: CS_DROPSHADOW,
            lpfnWndProc: Some(window_proc),
            hInstance: instance,
            lpszClassName: w!("SailExtensionWindow"),
            ..Default::default()
        };
        RegisterClassW(&class);
        let (style, extended, title) = match kind {
            Kind::Popup => (WS_POPUP | WS_CLIPCHILDREN, WS_EX_TOOLWINDOW, HSTRING::new()),
            Kind::Options => (WS_OVERLAPPEDWINDOW | WS_CLIPCHILDREN, WINDOW_EX_STYLE::default(), HSTRING::from(loaded.manifest.name.as_str())),
        };
        let Ok(window) = CreateWindowExW(
            extended,
            w!("SailExtensionWindow"),
            &title,
            style,
            origin.x,
            origin.y,
            (size.0 * scale) as i32,
            (size.1 * scale) as i32,
            Some(host),
            None,
            Some(instance),
            None,
        ) else {
            return;
        };
        let round = DWMWCP_ROUND;
        let _ = DwmSetWindowAttribute(window, DWMWA_WINDOW_CORNER_PREFERENCE, (&raw const round).cast(), std::mem::size_of_val(&round) as u32);
        let dark = BOOL::from(crate::system::prefers_dark());
        let _ = DwmSetWindowAttribute(window, DWMWA_USE_IMMERSIVE_DARK_MODE, (&raw const dark).cast(), std::mem::size_of_val(&dark) as u32);
        window
    };
    let tab = sail_core::new_tab_id();
    let fitted = Rc::new(Cell::new(kind == Kind::Options));
    let forward = sink_of(host);
    let opened_web: Rc<RefCell<Weak<WebView>>> = Rc::new(RefCell::new(Weak::new()));
    let sink: Sink = Rc::new({
        let opened_web = opened_web.clone();
        move |event| match event {
            WebEvent::CloseRequested(closing) if closing == tab => crate::later::later(close_open),
            WebEvent::Changed(changed) if changed == tab => {
                if let Some(web) = opened_web.borrow().upgrade()
                    && !web.is_loading()
                    && web.has_page()
                    && !fitted.replace(true)
                {
                    fit_popup(&web, window);
                }
            }
            other => {
                // A page the popup opens takes the front, as in Chrome: the
                // popup goes.
                if kind == Kind::Popup && matches!(other, WebEvent::NewPage { .. } | WebEvent::OpenTab { .. }) {
                    crate::later::later(close_open);
                }
                if let Some(forward) = &forward {
                    forward(other);
                }
            }
        }
    });
    let Some(host_of_page) = NonNull::new(window.0) else { return };
    let web = Rc::new(WebView::new(tab, host_of_page, sink, None));
    web.set_pages_host(host);
    *opened_web.borrow_mut() = Rc::downgrade(&web);
    web.set_frame(0., 0., size.0, size.1);
    web.load(url);
    OPEN.with_borrow_mut(|open| *open = Some(Opened { window, kind, extension: loaded.id.clone(), web: web.clone() }));
    // SAFETY: Sail's own window, just made.
    let _ = unsafe { ShowWindow(window, SW_SHOW) };
    web.focus();
}

/// The popup made as large as its page wants, within bounds.
fn fit_popup(web: &WebView, window: HWND) {
    const MEASURE: &str = "(() => { const root = document.documentElement; const width = root.style.width; \
        root.style.width = 'max-content'; const box = root.getBoundingClientRect(); \
        const size = [Math.ceil(box.width), Math.ceil(Math.max(box.height, document.body ? document.body.scrollHeight : 0))]; \
        root.style.width = width; return size; })()";
    web.eval_script(MEASURE, move |json| {
        let Some(size) = json.and_then(|json| serde_json::from_str::<[f64; 2]>(&json).ok()) else { return };
        let still_open = OPEN.with_borrow(|open| open.as_ref().is_some_and(|open| open.window == window));
        if !still_open {
            return;
        }
        let width = size[0].clamp(25., POPUP_LARGEST.0);
        let height = size[1].clamp(25., POPUP_LARGEST.1);
        let scale = scale_of(window);
        // SAFETY: Sail's own window, still open.
        let _ = unsafe {
            SetWindowPos(window, None, 0, 0, (width * scale) as i32, (height * scale) as i32, SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE)
        };
    });
}

/// Closes the popup or the page of settings open now.
fn close_open() {
    let Some(open) = OPEN.with_borrow_mut(Option::take) else { return };
    drop(open.web);
    // SAFETY: Sail's own window, no longer used.
    let _ = unsafe { DestroyWindow(open.window) };
}

unsafe extern "system" fn window_proc(window: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    let ours = |kind: Option<Kind>| {
        OPEN.with_borrow(|open| open.as_ref().is_some_and(|open| open.window == window && kind.is_none_or(|kind| open.kind == kind)))
    };
    match message {
        // The popup goes when something else takes the front.
        WM_ACTIVATE if (wparam.0 & 0xFFFF) as u32 == WA_INACTIVE && ours(Some(Kind::Popup)) => {
            crate::later::later(close_open);
        }
        WM_SIZE if ours(None) => {
            let mut frame = RECT::default();
            // SAFETY: Sail's own window.
            let _ = unsafe { GetClientRect(window, &mut frame) };
            let scale = scale_of(window);
            let web = OPEN.with_borrow(|open| open.as_ref().map(|open| open.web.clone()));
            if let Some(web) = web {
                web.set_frame(0., 0., f64::from(frame.right) / scale, f64::from(frame.bottom) / scale);
            }
        }
        WM_CLOSE if ours(None) => {
            crate::later::later(close_open);
            return LRESULT(0);
        }
        _ => {}
    }
    // SAFETY: every message as Windows handles it.
    unsafe { DefWindowProcW(window, message, wparam, lparam) }
}

/// Where Sail keeps its data, for the apps registered with it: the native
/// messaging of WebView2's extensions is not open to apps yet.
pub fn set_native_folder(_folder: PathBuf) {}

/// A window says what it contains: Sail keeps where its requests go, for
/// the links its extensions' popups open.
pub fn sync_window(info: WindowInfo) {
    let host = info.host.as_ptr() as isize;
    WINDOWS.with_borrow_mut(|windows| {
        windows.retain(|(id, _, _)| *id != info.id);
        if info.focused {
            windows.insert(0, (info.id, host, info.sink.clone()));
        } else {
            windows.push((info.id, host, info.sink.clone()));
        }
    });
}

/// A window closed.
pub fn window_closed(id: WindowId) {
    WINDOWS.with_borrow_mut(|windows| windows.retain(|(window, _, _)| *window != id));
}
