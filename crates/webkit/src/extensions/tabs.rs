//! The tabs and windows the extensions see. Each Sail window says what it
//! holds ([`sync_window`]). The differences become WebKit's notifications,
//! and with them `tabs.onCreated`, `onActivated`, `onUpdated` and the
//! rest. What an extension asks of a tab or a window goes back to that
//! window as a [`WebEvent::Extension`].
//!
//! WebKit can call the objects here while Sail calls WebKit. So the
//! registry is never borrowed across a call into WebKit, and the objects
//! only read it, with `try_borrow`.

#![allow(unused_unsafe)]

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::ffi::c_void;
use std::fmt;
use std::ptr::{NonNull, null_mut};
use std::rc::Rc;

use block2::{DynBlock, RcBlock};
use objc2::rc::{Retained, Weak};
use objc2::runtime::{NSObject, NSObjectProtocol, ProtocolObject};
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send};
use objc2_app_kit::{NSImage, NSView, NSWindow, NSWindowStyleMask};
use objc2_foundation::{NSArray, NSError, NSNotFound, NSPoint, NSRect, NSSize, NSString, NSUInteger, NSURL};
use objc2_web_kit::{
    WKSnapshotConfiguration, WKWebExtensionContext, WKWebExtensionController, WKWebExtensionTab,
    WKWebExtensionTabChangedProperties, WKWebExtensionTabConfiguration, WKWebExtensionWindow,
    WKWebExtensionWindowConfiguration, WKWebExtensionWindowState, WKWebView,
};
use sail_core::TabId;

use crate::{Sink, WebEvent, WebView};

/// A Sail window, as GPUI numbers it.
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
    /// The window's view.
    pub host: NonNull<c_void>,
    /// The window is the one in front, with the keyboard.
    pub focused: bool,
    /// Every tab, in the sidebar's order: favorites, then each space.
    pub tabs: Vec<TabInfo<'a>>,
    pub active: Option<TabId>,
    /// Where the window's requests go.
    pub sink: Sink,
}

/// What an extension asks of a window, or of one of its tabs.
pub enum Request {
    /// Show this tab.
    Activate(TabId),
    Close(TabId),
    /// Load an address in this tab, waking it if it sleeps.
    Load(TabId, String),
    /// Open a tab in this window, shown or not.
    Open { url: Option<String>, active: bool, opened: Reply },
    /// Open a window with these addresses, one tab each.
    OpenWindow { urls: Vec<String>, opened: Reply },
    /// Bring this window to the front.
    Focus,
    CloseWindow,
}

impl fmt::Debug for Request {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Activate(tab) => formatter.debug_tuple("Activate").field(tab).finish(),
            Self::Close(tab) => formatter.debug_tuple("Close").field(tab).finish(),
            Self::Load(tab, url) => formatter.debug_tuple("Load").field(tab).field(url).finish(),
            Self::Open { url, active, .. } => {
                formatter.debug_struct("Open").field("url", url).field("active", active).finish()
            }
            Self::OpenWindow { urls, .. } => formatter.debug_struct("OpenWindow").field("urls", urls).finish(),
            Self::Focus => formatter.write_str("Focus"),
            Self::CloseWindow => formatter.write_str("CloseWindow"),
        }
    }
}

/// A request as an event carries it: the window takes it once.
#[derive(Clone)]
pub struct Asked(Rc<RefCell<Option<Request>>>);

impl Asked {
    fn new(request: Request) -> Self {
        Self(Rc::new(RefCell::new(Some(request))))
    }

    pub fn take(&self) -> Option<Request> {
        self.0.borrow_mut().take()
    }
}

impl fmt::Debug for Asked {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.debug_tuple("Asked").field(&self.0.borrow()).finish()
    }
}

impl PartialEq for Asked {
    fn eq(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.0, &other.0)
    }
}

/// Takes the id of the tab or window opened, once. Dropped unanswered, it
/// tells the extension nothing opened.
pub struct Reply(Option<Box<dyn FnOnce(Option<u64>)>>);

impl Reply {
    fn new(reply: impl FnOnce(Option<u64>) + 'static) -> Self {
        Self(Some(Box::new(reply)))
    }

    pub fn send(mut self, id: Option<u64>) {
        if let Some(reply) = self.0.take() {
            reply(id);
        }
    }
}

impl Drop for Reply {
    fn drop(&mut self) {
        if let Some(reply) = self.0.take() {
            reply(None);
        }
    }
}

type TabReply = RcBlock<dyn Fn(*mut ProtocolObject<dyn WKWebExtensionTab>, *mut NSError)>;
type WindowReply = RcBlock<dyn Fn(*mut ProtocolObject<dyn WKWebExtensionWindow>, *mut NSError)>;

#[derive(Default)]
struct Registry {
    /// In the order they opened.
    windows: Vec<Retained<ExtensionWindow>>,
    focused: Option<WindowId>,
    tabs: HashMap<TabId, Retained<ExtensionTab>>,
    /// Tabs and windows opened for an extension, until they first sync.
    waiting_tabs: HashMap<TabId, TabReply>,
    waiting_windows: HashMap<WindowId, WindowReply>,
}

thread_local! {
    static REGISTRY: RefCell<Registry> = RefCell::default();
}

pub struct TabIvars {
    id: TabId,
    window: Cell<WindowId>,
    url: RefCell<String>,
    title: RefCell<String>,
    loading: Cell<bool>,
    pinned: Cell<bool>,
    audible: Cell<bool>,
    web: RefCell<Option<Weak<WKWebView>>>,
}

define_class!(
    /// A Sail tab, as the extensions see it.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "SailExtensionTab"]
    #[ivars = TabIvars]
    pub struct ExtensionTab;

    unsafe impl NSObjectProtocol for ExtensionTab {}

    unsafe impl WKWebExtensionTab for ExtensionTab {
        #[unsafe(method_id(windowForWebExtensionContext:))]
        fn window_for(
            &self,
            _context: &WKWebExtensionContext,
        ) -> Option<Retained<ProtocolObject<dyn WKWebExtensionWindow>>> {
            window(self.ivars().window.get()).map(ProtocolObject::from_retained)
        }

        #[unsafe(method(indexInWindowForWebExtensionContext:))]
        fn index_in_window(&self, _context: &WKWebExtensionContext) -> NSUInteger {
            let id = self.ivars().id;
            window(self.ivars().window.get())
                .and_then(|window| window.ivars().tabs.borrow().iter().position(|tab| *tab == id))
                .unwrap_or(NSNotFound as NSUInteger)
        }

        #[unsafe(method_id(webViewForWebExtensionContext:))]
        fn web_view_for(&self, _context: &WKWebExtensionContext) -> Option<Retained<WKWebView>> {
            self.web_view()
        }

        #[unsafe(method_id(titleForWebExtensionContext:))]
        fn title_for(&self, _context: &WKWebExtensionContext) -> Option<Retained<NSString>> {
            Some(NSString::from_str(&self.ivars().title.borrow()))
        }

        #[unsafe(method(isPinnedForWebExtensionContext:))]
        fn is_pinned(&self, _context: &WKWebExtensionContext) -> bool {
            self.ivars().pinned.get()
        }

        #[unsafe(method(isPlayingAudioForWebExtensionContext:))]
        fn is_playing_audio(&self, _context: &WKWebExtensionContext) -> bool {
            self.ivars().audible.get()
        }

        #[unsafe(method_id(urlForWebExtensionContext:))]
        fn url_for(&self, _context: &WKWebExtensionContext) -> Option<Retained<NSURL>> {
            self.url()
        }

        #[unsafe(method(isLoadingCompleteForWebExtensionContext:))]
        fn is_loading_complete(&self, _context: &WKWebExtensionContext) -> bool {
            !self.ivars().loading.get()
        }

        /// `tabs.captureVisibleTab`.
        #[unsafe(method(takeSnapshotUsingConfiguration:forWebExtensionContext:completionHandler:))]
        fn take_snapshot(
            &self,
            configuration: &WKSnapshotConfiguration,
            _context: &WKWebExtensionContext,
            completion: &DynBlock<dyn Fn(*mut NSImage, *mut NSError)>,
        ) {
            match self.web_view() {
                Some(web) => unsafe {
                    web.takeSnapshotWithConfiguration_completionHandler(Some(configuration), completion)
                },
                None => completion.call((null_mut(), null_mut())),
            }
        }

        #[unsafe(method(loadURL:forWebExtensionContext:completionHandler:))]
        fn load_url(
            &self,
            url: &NSURL,
            _context: &WKWebExtensionContext,
            completion: &DynBlock<dyn Fn(*mut NSError)>,
        ) {
            let address = unsafe { url.absoluteString() }.map(|url| url.to_string()).unwrap_or_default();
            self.ask(Request::Load(self.ivars().id, address));
            completion.call((null_mut(),));
        }

        #[unsafe(method(activateForWebExtensionContext:completionHandler:))]
        fn activate(&self, _context: &WKWebExtensionContext, completion: &DynBlock<dyn Fn(*mut NSError)>) {
            self.ask(Request::Activate(self.ivars().id));
            completion.call((null_mut(),));
        }

        #[unsafe(method(closeForWebExtensionContext:completionHandler:))]
        fn close(&self, _context: &WKWebExtensionContext, completion: &DynBlock<dyn Fn(*mut NSError)>) {
            self.ask(Request::Close(self.ivars().id));
            completion.call((null_mut(),));
        }
    }
);

impl ExtensionTab {
    fn new(info: &TabInfo, window: WindowId, mtm: MainThreadMarker) -> Retained<Self> {
        let tab = Self::alloc(mtm).set_ivars(TabIvars {
            id: info.id,
            window: Cell::new(window),
            url: RefCell::default(),
            title: RefCell::default(),
            loading: Cell::new(false),
            pinned: Cell::new(false),
            audible: Cell::new(false),
            web: RefCell::new(None),
        });
        let tab: Retained<Self> = unsafe { msg_send![super(tab), init] };
        tab.update(info);
        tab
    }

    /// Takes what the window says of the tab, and tells what changed.
    fn update(&self, info: &TabInfo) -> WKWebExtensionTabChangedProperties {
        let ivars = self.ivars();
        let mut changed = WKWebExtensionTabChangedProperties::None;
        if *ivars.url.borrow() != info.url {
            *ivars.url.borrow_mut() = info.url.to_string();
            changed |= WKWebExtensionTabChangedProperties::URL;
        }
        if *ivars.title.borrow() != info.title {
            *ivars.title.borrow_mut() = info.title.to_string();
            changed |= WKWebExtensionTabChangedProperties::Title;
        }
        if ivars.loading.replace(info.loading) != info.loading {
            changed |= WKWebExtensionTabChangedProperties::Loading;
        }
        if ivars.pinned.replace(info.pinned) != info.pinned {
            changed |= WKWebExtensionTabChangedProperties::Pinned;
        }
        if ivars.audible.replace(info.audible) != info.audible {
            changed |= WKWebExtensionTabChangedProperties::PlayingAudio;
        }
        let web = info.web.map(|web| web.web_view());
        let same_web = match (ivars.web.borrow().as_ref().and_then(Weak::load), web) {
            (Some(old), Some(new)) => std::ptr::eq(&*old, new),
            (None, None) => true,
            _ => false,
        };
        if !same_web {
            *ivars.web.borrow_mut() = web.map(Weak::new);
        }
        changed
    }

    fn web_view(&self) -> Option<Retained<WKWebView>> {
        self.ivars().web.borrow().as_ref().and_then(Weak::load)
    }

    fn url(&self) -> Option<Retained<NSURL>> {
        let url = self.ivars().url.borrow();
        if url.is_empty() {
            return None;
        }
        unsafe { NSURL::URLWithString(&NSString::from_str(&url)) }
    }

    fn ask(&self, request: Request) {
        if let Some(window) = window(self.ivars().window.get()) {
            window.ask(request);
        }
    }
}

pub struct WindowIvars {
    id: WindowId,
    host: RefCell<Option<Retained<NSView>>>,
    tabs: RefCell<Vec<TabId>>,
    active: Cell<Option<TabId>>,
    sink: RefCell<Option<Sink>>,
}

define_class!(
    /// A Sail window, as the extensions see it.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "SailExtensionWindow"]
    #[ivars = WindowIvars]
    pub struct ExtensionWindow;

    unsafe impl NSObjectProtocol for ExtensionWindow {}

    unsafe impl WKWebExtensionWindow for ExtensionWindow {
        #[unsafe(method_id(tabsForWebExtensionContext:))]
        fn tabs_for(
            &self,
            _context: &WKWebExtensionContext,
        ) -> Retained<NSArray<ProtocolObject<dyn WKWebExtensionTab>>> {
            let ids = self.ivars().tabs.borrow().clone();
            let tabs: Vec<Retained<ProtocolObject<dyn WKWebExtensionTab>>> = ids
                .into_iter()
                .filter_map(tab)
                .map(ProtocolObject::from_retained)
                .collect();
            NSArray::from_retained_slice(&tabs)
        }

        #[unsafe(method_id(activeTabForWebExtensionContext:))]
        fn active_tab_for(
            &self,
            _context: &WKWebExtensionContext,
        ) -> Option<Retained<ProtocolObject<dyn WKWebExtensionTab>>> {
            self.ivars().active.get().and_then(tab).map(ProtocolObject::from_retained)
        }

        #[unsafe(method(windowStateForWebExtensionContext:))]
        fn window_state(&self, _context: &WKWebExtensionContext) -> WKWebExtensionWindowState {
            let Some(window) = self.ns_window() else { return WKWebExtensionWindowState::Normal };
            if window.isMiniaturized() {
                WKWebExtensionWindowState::Minimized
            } else if window.styleMask().contains(NSWindowStyleMask::FullScreen) {
                WKWebExtensionWindowState::Fullscreen
            } else if window.isZoomed() {
                WKWebExtensionWindowState::Maximized
            } else {
                WKWebExtensionWindowState::Normal
            }
        }

        #[unsafe(method(frameForWebExtensionContext:))]
        fn frame_for(&self, _context: &WKWebExtensionContext) -> NSRect {
            self.ns_window().map(|window| window.frame()).unwrap_or(NULL_RECT)
        }

        #[unsafe(method(screenFrameForWebExtensionContext:))]
        fn screen_frame_for(&self, _context: &WKWebExtensionContext) -> NSRect {
            self.ns_window()
                .and_then(|window| window.screen())
                .map(|screen| screen.frame())
                .unwrap_or(NULL_RECT)
        }

        #[unsafe(method(focusForWebExtensionContext:completionHandler:))]
        fn focus(&self, _context: &WKWebExtensionContext, completion: &DynBlock<dyn Fn(*mut NSError)>) {
            self.ask(Request::Focus);
            completion.call((null_mut(),));
        }

        #[unsafe(method(closeForWebExtensionContext:completionHandler:))]
        fn close(&self, _context: &WKWebExtensionContext, completion: &DynBlock<dyn Fn(*mut NSError)>) {
            self.ask(Request::CloseWindow);
            completion.call((null_mut(),));
        }
    }
);

/// `CGRectNull`: no frame known.
const NULL_RECT: NSRect = NSRect::new(NSPoint::new(f64::INFINITY, f64::INFINITY), NSSize::new(0., 0.));

impl ExtensionWindow {
    fn new(id: WindowId, mtm: MainThreadMarker) -> Retained<Self> {
        let window = Self::alloc(mtm).set_ivars(WindowIvars {
            id,
            host: RefCell::new(None),
            tabs: RefCell::default(),
            active: Cell::new(None),
            sink: RefCell::new(None),
        });
        unsafe { msg_send![super(window), init] }
    }

    fn ns_window(&self) -> Option<Retained<NSWindow>> {
        self.ivars().host.borrow().as_ref().and_then(|host| unsafe { host.window() })
    }

    /// Sends the request to the window's browser, which acts on it later,
    /// outside WebKit's call.
    fn ask(&self, request: Request) {
        let sink = self.ivars().sink.borrow().clone();
        if let Some(sink) = sink {
            sink(WebEvent::Extension(Asked::new(request)));
        }
    }
}

fn window(id: WindowId) -> Option<Retained<ExtensionWindow>> {
    REGISTRY.with(|registry| {
        let registry = registry.try_borrow().ok()?;
        registry.windows.iter().find(|window| window.ivars().id == id).cloned()
    })
}

fn tab(id: TabId) -> Option<Retained<ExtensionTab>> {
    REGISTRY.with(|registry| registry.try_borrow().ok()?.tabs.get(&id).cloned())
}

/// The tab, as the extensions see it, once its window has synced.
pub(super) fn tab_object(id: TabId) -> Option<Retained<ProtocolObject<dyn WKWebExtensionTab>>> {
    tab(id).map(ProtocolObject::from_retained)
}

/// The tab whose page is this view.
pub(super) fn tab_for_view(web_view: &WKWebView) -> Option<Retained<ProtocolObject<dyn WKWebExtensionTab>>> {
    REGISTRY.with(|registry| {
        let registry = registry.try_borrow().ok()?;
        registry
            .tabs
            .values()
            .find(|tab| tab.web_view().is_some_and(|view| std::ptr::eq(&*view, web_view)))
            .cloned()
            .map(ProtocolObject::from_retained)
    })
}

/// The view of the window in front, for what an extension shows.
pub(super) fn focused_host() -> Option<Retained<NSView>> {
    let focused = REGISTRY.with(|registry| {
        let registry = registry.try_borrow().ok()?;
        let id = registry.focused?;
        registry.windows.iter().find(|window| window.ivars().id == id).cloned()
    })?;
    focused.ivars().host.borrow().clone()
}

/// What WebKit is told, after the registry is let go.
enum Note {
    OpenWindow(Retained<ExtensionWindow>),
    CloseWindow(Retained<ExtensionWindow>),
    Focus(Option<Retained<ExtensionWindow>>),
    OpenTab(Retained<ExtensionTab>),
    CloseTab(Retained<ExtensionTab>, bool),
    Activate(Retained<ExtensionTab>, Option<Retained<ExtensionTab>>),
    Move(Retained<ExtensionTab>, usize, Retained<ExtensionWindow>),
    Change(Retained<ExtensionTab>, WKWebExtensionTabChangedProperties),
    TabOpened(TabReply, Retained<ExtensionTab>),
    WindowOpened(WindowReply, Retained<ExtensionWindow>),
}

impl Note {
    fn send(self, controller: &WKWebExtensionController) {
        unsafe {
            match self {
                Note::OpenWindow(window) => controller.didOpenWindow(ProtocolObject::from_ref(&*window)),
                Note::CloseWindow(window) => controller.didCloseWindow(ProtocolObject::from_ref(&*window)),
                Note::Focus(window) => {
                    controller.didFocusWindow(window.as_deref().map(ProtocolObject::from_ref));
                }
                Note::OpenTab(tab) => controller.didOpenTab(ProtocolObject::from_ref(&*tab)),
                Note::CloseTab(tab, window_closing) => {
                    controller.didCloseTab_windowIsClosing(ProtocolObject::from_ref(&*tab), window_closing);
                }
                Note::Activate(tab, previous) => controller.didActivateTab_previousActiveTab(
                    ProtocolObject::from_ref(&*tab),
                    previous.as_deref().map(ProtocolObject::from_ref),
                ),
                Note::Move(tab, from, window) => controller.didMoveTab_fromIndex_inWindow(
                    ProtocolObject::from_ref(&*tab),
                    from,
                    Some(ProtocolObject::from_ref(&*window)),
                ),
                Note::Change(tab, changed) => {
                    controller.didChangeTabProperties_forTab(changed, ProtocolObject::from_ref(&*tab));
                }
                Note::TabOpened(reply, tab) => {
                    let tab: &ProtocolObject<dyn WKWebExtensionTab> = ProtocolObject::from_ref(&*tab);
                    reply.call((tab as *const _ as *mut _, null_mut()));
                }
                Note::WindowOpened(reply, window) => {
                    let window: &ProtocolObject<dyn WKWebExtensionWindow> = ProtocolObject::from_ref(&*window);
                    reply.call((window as *const _ as *mut _, null_mut()));
                }
            }
        }
    }
}

fn send(notes: Vec<Note>) {
    let Some(mtm) = MainThreadMarker::new() else { return };
    let Some(controller) = super::controller(mtm) else { return };
    for note in notes {
        note.send(&controller);
    }
}

/// Tells the extensions what the window holds now. Cheap when nothing
/// changed: Sail calls it each time the window is drawn.
pub fn sync_window(info: WindowInfo) {
    let Some(mtm) = MainThreadMarker::new() else { return };
    if !super::supported() {
        return;
    }
    let notes = REGISTRY.with(|registry| match registry.try_borrow_mut() {
        Ok(mut registry) => registry.sync(info, mtm),
        Err(_) => Vec::new(),
    });
    send(notes);
}

/// The window closed, and its tabs with it.
pub fn window_closed(id: WindowId) {
    let notes = REGISTRY.with(|registry| {
        let Ok(mut registry) = registry.try_borrow_mut() else { return Vec::new() };
        let Some(index) = registry.windows.iter().position(|window| window.ivars().id == id) else {
            return Vec::new();
        };
        let window = registry.windows.remove(index);
        let mut notes = Vec::new();
        for tab in window.ivars().tabs.borrow().iter() {
            if let Some(tab) = registry.tabs.remove(tab) {
                notes.push(Note::CloseTab(tab, true));
            }
        }
        if registry.focused == Some(id) {
            registry.focused = None;
            notes.push(Note::Focus(None));
        }
        notes.push(Note::CloseWindow(window));
        notes
    });
    send(notes);
}

impl Registry {
    fn sync(&mut self, info: WindowInfo, mtm: MainThreadMarker) -> Vec<Note> {
        let mut notes = Vec::new();
        let window = match self.windows.iter().find(|window| window.ivars().id == info.id) {
            Some(window) => window.clone(),
            None => {
                let window = ExtensionWindow::new(info.id, mtm);
                self.windows.push(window.clone());
                notes.push(Note::OpenWindow(window.clone()));
                window
            }
        };
        let ivars = window.ivars();
        if ivars.host.borrow().as_ref().map(|host| Retained::as_ptr(host).cast::<c_void>())
            != Some(info.host.as_ptr().cast_const())
        {
            // SAFETY: the window passes its own live view.
            *ivars.host.borrow_mut() = unsafe { Retained::retain(info.host.as_ptr().cast::<NSView>()) };
        }
        *ivars.sink.borrow_mut() = Some(info.sink.clone());

        let old: Vec<TabId> = ivars.tabs.borrow().clone();
        let new: Vec<TabId> = info.tabs.iter().map(|tab| tab.id).collect();
        for id in old.iter().filter(|id| !new.contains(id)) {
            let here = self.tabs.get(id).is_some_and(|tab| tab.ivars().window.get() == info.id);
            if here && let Some(tab) = self.tabs.remove(id) {
                notes.push(Note::CloseTab(tab, false));
            }
        }
        for tab_info in &info.tabs {
            match self.tabs.get(&tab_info.id) {
                Some(tab) => {
                    tab.ivars().window.set(info.id);
                    let changed = tab.update(tab_info);
                    if !changed.is_empty() {
                        notes.push(Note::Change(tab.clone(), changed));
                    }
                }
                None => {
                    let tab = ExtensionTab::new(tab_info, info.id, mtm);
                    self.tabs.insert(tab_info.id, tab.clone());
                    notes.push(Note::OpenTab(tab));
                }
            }
        }
        // A tab dragged to another place: those out of the longest run
        // kept in order moved; the others only shifted.
        let kept_old: Vec<TabId> = old.iter().filter(|id| new.contains(id)).copied().collect();
        let kept_new: Vec<TabId> = new.iter().filter(|id| old.contains(id)).copied().collect();
        if kept_old != kept_new {
            let stayed = sail_core::order::longest_common_run(&kept_old, &kept_new);
            for id in kept_new.iter().filter(|id| !stayed.contains(id)) {
                let from = old.iter().position(|old| old == id).unwrap_or(0);
                if let Some(tab) = self.tabs.get(id) {
                    notes.push(Note::Move(tab.clone(), from, window.clone()));
                }
            }
        }
        *ivars.tabs.borrow_mut() = new.clone();

        let previous = ivars.active.replace(info.active);
        if previous != info.active
            && let Some(active) = info.active.and_then(|id| self.tabs.get(&id))
        {
            let previous = previous.and_then(|id| self.tabs.get(&id)).cloned();
            notes.push(Note::Activate(active.clone(), previous));
        }

        if info.focused && self.focused != Some(info.id) {
            self.focused = Some(info.id);
            notes.push(Note::Focus(Some(window.clone())));
        } else if !info.focused && self.focused == Some(info.id) {
            self.focused = None;
            notes.push(Note::Focus(None));
        }

        for id in &new {
            if let Some(reply) = self.waiting_tabs.remove(id)
                && let Some(tab) = self.tabs.get(id)
            {
                notes.push(Note::TabOpened(reply, tab.clone()));
            }
        }
        if let Some(reply) = self.waiting_windows.remove(&info.id) {
            notes.push(Note::WindowOpened(reply, window));
        }
        notes
    }
}

/// The windows, the one in front first, as WebKit wants them.
pub(super) fn open_windows() -> Retained<NSArray<ProtocolObject<dyn WKWebExtensionWindow>>> {
    let windows = REGISTRY.with(|registry| {
        let Ok(registry) = registry.try_borrow() else { return Vec::new() };
        let mut windows = registry.windows.clone();
        if let Some(focused) = registry.focused
            && let Some(index) = windows.iter().position(|window| window.ivars().id == focused)
        {
            let window = windows.remove(index);
            windows.insert(0, window);
        }
        windows
    });
    let windows: Vec<Retained<ProtocolObject<dyn WKWebExtensionWindow>>> =
        windows.into_iter().map(ProtocolObject::from_retained).collect();
    NSArray::from_retained_slice(&windows)
}

pub(super) fn focused_window() -> Option<Retained<ProtocolObject<dyn WKWebExtensionWindow>>> {
    REGISTRY.with(|registry| {
        let registry = registry.try_borrow().ok()?;
        let focused = registry.focused?;
        registry
            .windows
            .iter()
            .find(|window| window.ivars().id == focused)
            .cloned()
            .map(ProtocolObject::from_retained)
    })
}

/// The window an extension named, or else the one in front, or the first.
fn target_window(asked: Option<&ProtocolObject<dyn WKWebExtensionWindow>>) -> Option<Retained<ExtensionWindow>> {
    REGISTRY.with(|registry| {
        let registry = registry.try_borrow().ok()?;
        let named = asked.and_then(|asked| {
            let asked = (asked as *const ProtocolObject<dyn WKWebExtensionWindow>).cast::<c_void>();
            registry
                .windows
                .iter()
                .find(|window| Retained::as_ptr(window).cast::<c_void>() == asked)
        });
        let focused = || {
            registry
                .focused
                .and_then(|focused| registry.windows.iter().find(|window| window.ivars().id == focused))
        };
        named.or_else(focused).or_else(|| registry.windows.first()).cloned()
    })
}

/// Opens a page in a tab of the window in front, and brings it forward.
pub(super) fn open_in_front(url: String) {
    let Some(window) = target_window(None) else { return };
    window.ask(Request::Open { url: Some(url), active: true, opened: Reply::new(|_| {}) });
    window.ask(Request::Focus);
}

/// `tabs.create`, and the options page.
pub(super) fn open_tab(configuration: &WKWebExtensionTabConfiguration, reply: TabReply) {
    let asked = unsafe { configuration.window() };
    let Some(window) = target_window(asked.as_deref()) else {
        return reply.call((null_mut(), null_mut()));
    };
    let url = unsafe { configuration.url() }
        .and_then(|url| unsafe { url.absoluteString() })
        .map(|url| url.to_string());
    let active = unsafe { configuration.shouldBeActive() };
    let opened = Reply::new(move |id| match id {
        Some(id) => wait_for_tab(id, reply),
        None => reply.call((null_mut(), null_mut())),
    });
    window.ask(Request::Open { url, active, opened });
}

/// `windows.create`.
pub(super) fn open_window(configuration: &WKWebExtensionWindowConfiguration, reply: WindowReply) {
    let Some(window) = target_window(None) else {
        return reply.call((null_mut(), null_mut()));
    };
    let urls = unsafe { configuration.tabURLs() }
        .iter()
        .filter_map(|url| unsafe { url.absoluteString() })
        .map(|url| url.to_string())
        .collect();
    let opened = Reply::new(move |id| match id {
        Some(id) => wait_for_window(id, reply),
        None => reply.call((null_mut(), null_mut())),
    });
    window.ask(Request::OpenWindow { urls, opened });
}

fn wait_for_tab(id: TabId, reply: TabReply) {
    if let Some(tab) = tab(id) {
        return send(vec![Note::TabOpened(reply, tab)]);
    }
    REGISTRY.with(|registry| {
        if let Ok(mut registry) = registry.try_borrow_mut() {
            registry.waiting_tabs.insert(id, reply);
        }
    });
}

fn wait_for_window(id: WindowId, reply: WindowReply) {
    if let Some(window) = window(id) {
        return send(vec![Note::WindowOpened(reply, window)]);
    }
    REGISTRY.with(|registry| {
        if let Ok(mut registry) = registry.try_borrow_mut() {
            registry.waiting_windows.insert(id, reply);
        }
    });
}
