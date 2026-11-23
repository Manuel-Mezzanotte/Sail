//! The `WKWebView` behind each tab, driven through objc2.
//!
//! A view is a subview of the `NSView` GPUI draws the window into, so the
//! page sits exactly where the interface leaves room for it. One delegate
//! object per view hears WebKit (navigation, new windows, the page script,
//! key-value observation of the title and address) and turns what it hears
//! into [`WebEvent`]s.

// objc2 marks some AppKit and WebKit calls safe and others not; the blocks
// stay uniform around them.
#![allow(unused_unsafe)]

use std::cell::Cell;
use std::ffi::{CString, c_void};
use std::ptr::{NonNull, null_mut};

use block2::RcBlock;
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, NSObject, NSObjectProtocol, ProtocolObject, Sel};
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::{NSEventModifierFlags, NSResponder, NSView};
use objc2_foundation::{
    NSData, NSDictionary, NSError, NSHTTPURLResponse, NSKeyValueChangeKey, NSKeyValueObservingOptions, NSNumber,
    NSObjectNSKeyValueObserverRegistration, NSPoint, NSRect, NSSize, NSString, NSURL,
    NSURLRequest, NSUUID,
};
use objc2_web_kit::{
    WKContentWorld, WKDownload, WKNavigation, WKNavigationAction, WKNavigationActionPolicy,
    WKNavigationDelegate, WKNavigationResponse, WKNavigationResponsePolicy, WKNavigationType, WKPreferences, WKScriptMessage,
    WKScriptMessageHandler, WKUIDelegate, WKUserContentController, WKUserScript,
    WKUserScriptInjectionTime, WKWebView, WKWebViewConfiguration, WKWebsiteDataStore,
    WKWindowFeatures,
};
use sail_core::TabId;

use crate::{Sink, WebEvent, parse_message, scripts};

/// The view's properties Sail shows; any change is reported as
/// [`WebEvent::Changed`].
const OBSERVED: &[&str] = &["title", "URL", "loading", "canGoBack", "canGoForward"];

/// The rounding of the page's corners, matching the panel around it.
const CORNER_RADIUS: f64 = 10.0;

pub struct DelegateIvars {
    tab: TabId,
    sink: Sink,
    /// WebKit committed a page in this view at least once.
    committed: Cell<bool>,
}

define_class!(
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "SailWebViewDelegate"]
    #[ivars = DelegateIvars]
    struct Delegate;

    unsafe impl NSObjectProtocol for Delegate {}

    unsafe impl WKNavigationDelegate for Delegate {
        /// A link clicked with ⌘ opens in a new tab instead.
        #[unsafe(method(webView:decidePolicyForNavigationAction:decisionHandler:))]
        fn decide_policy(
            &self,
            _web_view: &WKWebView,
            action: &WKNavigationAction,
            decision: &block2::DynBlock<dyn Fn(WKNavigationActionPolicy)>,
        ) {
            if unsafe { action.shouldPerformDownload() } {
                decision.call((WKNavigationActionPolicy::Download,));
                return;
            }
            let command = unsafe { action.modifierFlags() }.contains(NSEventModifierFlags::Command);
            let link = unsafe { action.navigationType() } == WKNavigationType::LinkActivated;
            if command
                && link
                && let Some(url) = request_url(action)
            {
                self.send(WebEvent::OpenTab(url));
                decision.call((WKNavigationActionPolicy::Cancel,));
                return;
            }
            decision.call((WKNavigationActionPolicy::Allow,));
        }

        /// What WebKit cannot show, or what the server marks as an
        /// attachment, is downloaded instead.
        #[unsafe(method(webView:decidePolicyForNavigationResponse:decisionHandler:))]
        fn decide_response(
            &self,
            _web_view: &WKWebView,
            response: &WKNavigationResponse,
            decision: &block2::DynBlock<dyn Fn(WKNavigationResponsePolicy)>,
        ) {
            let showable = unsafe { response.canShowMIMEType() };
            let attachment = unsafe { response.response() }
                .downcast_ref::<NSHTTPURLResponse>()
                .and_then(|http| unsafe { http.valueForHTTPHeaderField(&NSString::from_str("Content-Disposition")) })
                .is_some_and(|value| value.to_string().to_ascii_lowercase().starts_with("attachment"));
            let policy = if showable && !attachment {
                WKNavigationResponsePolicy::Allow
            } else {
                WKNavigationResponsePolicy::Download
            };
            decision.call((policy,));
        }

        #[unsafe(method(webView:navigationAction:didBecomeDownload:))]
        fn action_became_download(
            &self,
            _web_view: &WKWebView,
            _action: &WKNavigationAction,
            download: &WKDownload,
        ) {
            self.adopt_download(download);
        }

        #[unsafe(method(webView:navigationResponse:didBecomeDownload:))]
        fn response_became_download(
            &self,
            _web_view: &WKWebView,
            _response: &WKNavigationResponse,
            download: &WKDownload,
        ) {
            self.adopt_download(download);
        }

        #[unsafe(method(webView:didCommitNavigation:))]
        fn did_commit(&self, _web_view: &WKWebView, _navigation: Option<&WKNavigation>) {
            self.ivars().committed.set(true);
            self.changed();
        }

        #[unsafe(method(webView:didFinishNavigation:))]
        fn did_finish(&self, _web_view: &WKWebView, _navigation: Option<&WKNavigation>) {
            self.changed();
        }

        #[unsafe(method(webView:didFailNavigation:withError:))]
        fn did_fail(
            &self,
            _web_view: &WKWebView,
            _navigation: Option<&WKNavigation>,
            _error: &NSError,
        ) {
            self.changed();
        }

        #[unsafe(method(webView:didFailProvisionalNavigation:withError:))]
        fn did_fail_provisional(
            &self,
            _web_view: &WKWebView,
            _navigation: Option<&WKNavigation>,
            _error: &NSError,
        ) {
            self.changed();
        }
    }

    unsafe impl WKUIDelegate for Delegate {
        /// `target="_blank"` and `window.open` become a new tab; WebKit gets
        /// no view back, so the page's own request is dropped.
        #[unsafe(method_id(webView:createWebViewWithConfiguration:forNavigationAction:windowFeatures:))]
        fn create_web_view(
            &self,
            _web_view: &WKWebView,
            _configuration: &WKWebViewConfiguration,
            action: &WKNavigationAction,
            _features: &WKWindowFeatures,
        ) -> Option<Retained<WKWebView>> {
            if let Some(url) = request_url(action) {
                self.send(WebEvent::OpenTab(url));
            }
            None
        }
    }

    unsafe impl WKScriptMessageHandler for Delegate {
        #[unsafe(method(userContentController:didReceiveScriptMessage:))]
        fn did_receive(&self, _controller: &WKUserContentController, message: &WKScriptMessage) {
            let body = unsafe { message.body() };
            if let Some(text) = body.downcast_ref::<NSString>()
                && let Some(event) = parse_message(self.ivars().tab, &text.to_string())
            {
                self.send(event);
            }
        }
    }

    impl Delegate {
        #[unsafe(method(observeValueForKeyPath:ofObject:change:context:))]
        fn observe_value(
            &self,
            _key_path: Option<&NSString>,
            _object: Option<&AnyObject>,
            _change: Option<&NSDictionary<NSKeyValueChangeKey, AnyObject>>,
            _context: *mut c_void,
        ) {
            self.changed();
        }

        /// WebKit's private UI delegate call for the picture-in-picture
        /// window's return button. WebKit puts the video back by itself;
        /// Sail shows its tab.
        #[unsafe(method(_webViewFullscreenMayReturnToInline:))]
        fn may_return_to_inline(&self, _web_view: &WKWebView) {
            self.send(WebEvent::PipReturn(self.ivars().tab));
        }
    }
);

impl Delegate {
    fn new(tab: TabId, sink: Sink, mtm: MainThreadMarker) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(DelegateIvars {
            tab,
            sink,
            committed: Cell::new(false),
        });
        unsafe { msg_send![super(this), init] }
    }

    fn send(&self, event: WebEvent) {
        (self.ivars().sink)(event);
    }

    fn changed(&self) {
        self.send(WebEvent::Changed(self.ivars().tab));
    }

    fn adopt_download(&self, download: &WKDownload) {
        let download = crate::Download::adopt(download, self.ivars().sink.clone());
        self.send(WebEvent::DownloadStarted {
            tab: self.ivars().tab,
            download,
        });
    }
}

pub struct PageViewIvars {
    /// Clicks go through the page to the window: the docked video is moved
    /// and clicked as part of Sail's sidebar.
    passthrough: Cell<bool>,
}

define_class!(
    /// `WKWebView`, able to let clicks through to the window behind it.
    #[unsafe(super(WKWebView, NSView, NSResponder, NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "SailPageView"]
    #[ivars = PageViewIvars]
    struct PageView;

    impl PageView {
        #[unsafe(method(hitTest:))]
        fn hit_test(&self, point: NSPoint) -> *mut NSView {
            if self.ivars().passthrough.get() {
                return null_mut();
            }
            unsafe { msg_send![super(self), hitTest: point] }
        }
    }
);

pub struct PageFrameIvars {
    passthrough: Cell<bool>,
}

define_class!(
    /// The page's frame in the window: a plain view that rounds the corners
    /// and holds the `WKWebView`. Rounding the web view's own layer makes
    /// macOS draw it off screen, where DRM video (Netflix) turns black after
    /// its unencrypted first seconds; a rounded parent does not.
    #[unsafe(super(NSView, NSResponder, NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "SailPageFrame"]
    #[ivars = PageFrameIvars]
    struct PageFrame;

    impl PageFrame {
        #[unsafe(method(hitTest:))]
        fn hit_test(&self, point: NSPoint) -> *mut NSView {
            if self.ivars().passthrough.get() {
                return null_mut();
            }
            unsafe { msg_send![super(self), hitTest: point] }
        }
    }
);

/// How the page's corners are rounded. `SAIL_PAGE_CORNERS` can pick another
/// way, to compare when a video turns black: `frame` (the default, as Nook
/// does), `view` (the web view's own layer, as before) or `none`.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Corners {
    Frame,
    View,
    None,
}

impl Corners {
    fn chosen() -> Self {
        match std::env::var("SAIL_PAGE_CORNERS").as_deref() {
            Ok("view") => Self::View,
            Ok("none") => Self::None,
            _ => Self::Frame,
        }
    }
}

fn request_url(action: &WKNavigationAction) -> Option<String> {
    let request = unsafe { action.request() };
    let url = unsafe { request.URL() }?;
    let text = unsafe { url.absoluteString() }?;
    Some(text.to_string())
}

/// One tab's page.
pub struct WebView {
    tab: TabId,
    view: Retained<PageView>,
    /// The rounded view the page sits in; this is what moves and hides.
    frame_view: Retained<PageFrame>,
    delegate: Retained<Delegate>,
    content: Retained<WKUserContentController>,
    world: Retained<WKContentWorld>,
    host: Retained<NSView>,
    /// The last frame set, with the host's height it was computed for.
    frame: Cell<Option<[f64; 5]>>,
    zoom: Cell<f64>,
}

impl WebView {
    /// Creates a hidden, empty page inside `host`, the `NSView` of the
    /// window. Must run on the main thread.
    ///
    /// `profile` is the identifier of the WebKit profile whose cookies,
    /// logins and site data the page uses, kept in
    /// `~/Library/WebKit/<app>/WebsiteDataStore/<profile>`; without one, or
    /// with an invalid one, WebKit's default store.
    ///
    /// # Panics
    ///
    /// Off the main thread, or if `host` is not a view.
    pub fn new(tab: TabId, host: NonNull<c_void>, sink: Sink, profile: Option<&str>) -> Self {
        let mtm = MainThreadMarker::new().expect("web views are made on the main thread");
        // SAFETY: the caller passes the window's NSView, which outlives its
        // tabs; retaining it keeps it valid for this view regardless.
        let host = unsafe { Retained::retain(host.as_ptr().cast::<NSView>()) }
            .expect("the window has a view");
        let delegate = Delegate::new(tab, sink, mtm);

        unsafe {
            let world = WKContentWorld::worldWithName(&NSString::from_str(scripts::WORLD), mtm);
            let config = WKWebViewConfiguration::new(mtm);
            if let Some(store) = profile.and_then(|profile| data_store(profile, mtm)) {
                config.setWebsiteDataStore(&store);
            }
            let preferences = config.preferences();
            configure(&preferences);
            config.setApplicationNameForUserAgent(Some(&NSString::from_str(&application_name())));

            let content = config.userContentController();
            let script = WKUserScript::initWithSource_injectionTime_forMainFrameOnly_inContentWorld(
                WKUserScript::alloc(mtm),
                &NSString::from_str(scripts::PAGE),
                WKUserScriptInjectionTime::AtDocumentStart,
                true,
                &world,
            );
            content.addUserScript(&script);
            content.addScriptMessageHandler_contentWorld_name(
                ProtocolObject::from_ref(&*delegate),
                &world,
                &NSString::from_str(scripts::HANDLER),
            );

            let view = PageView::alloc(mtm).set_ivars(PageViewIvars {
                passthrough: Cell::new(false),
            });
            let view: Retained<PageView> =
                msg_send![super(view), initWithFrame: NSRect::ZERO, configuration: &*config];
            view.setNavigationDelegate(Some(ProtocolObject::from_ref(&*delegate)));
            view.setUIDelegate(Some(ProtocolObject::from_ref(&*delegate)));
            view.setAllowsBackForwardNavigationGestures(true);
            view.setInspectable(true);
            let frame_view = PageFrame::alloc(mtm).set_ivars(PageFrameIvars {
                passthrough: Cell::new(false),
            });
            let frame_view: Retained<PageFrame> =
                msg_send![super(frame_view), initWithFrame: NSRect::ZERO];
            frame_view.setHidden(true);
            match Corners::chosen() {
                Corners::Frame => round_corners(&frame_view),
                Corners::View => round_corners(&view),
                Corners::None => {}
            }
            for key in OBSERVED {
                view.addObserver_forKeyPath_options_context(
                    &delegate,
                    &NSString::from_str(key),
                    NSKeyValueObservingOptions::New,
                    null_mut(),
                );
            }
            frame_view.addSubview(&view);
            host.addSubview(&frame_view);

            Self {
                tab,
                view,
                frame_view,
                delegate,
                content,
                world,
                host,
                frame: Cell::new(None),
                zoom: Cell::new(1.0),
            }
        }
    }

    pub fn tab(&self) -> TabId {
        self.tab
    }

    pub fn load(&self, url: &str) {
        let Some(url) = (unsafe { NSURL::URLWithString(&NSString::from_str(url)) }) else {
            return;
        };
        unsafe {
            let request = NSURLRequest::requestWithURL(&url);
            self.view.loadRequest(&request);
        }
    }

    /// Places the page at `x, y` from the window's top left corner, in
    /// points, as GPUI measures.
    pub fn set_frame(&self, x: f64, y: f64, width: f64, height: f64) {
        let host_height = unsafe { self.host.bounds() }.size.height;
        let key = [x, y, width, height, host_height];
        if self.frame.get() == Some(key) {
            return;
        }
        self.frame.set(Some(key));
        let y = if unsafe { self.host.isFlipped() } {
            y
        } else {
            host_height - y - height
        };
        unsafe {
            self.frame_view
                .setFrame(NSRect::new(NSPoint::new(x, y), NSSize::new(width, height)));
            self.view
                .setFrame(NSRect::new(NSPoint::new(0., 0.), NSSize::new(width, height)));
        }
    }

    /// Lets clicks through to the window, or gives them back to the page.
    pub fn set_passthrough(&self, passthrough: bool) {
        self.view.ivars().passthrough.set(passthrough);
        self.frame_view.ivars().passthrough.set(passthrough);
    }

    /// WebKit's page zoom: below 1 the page keeps its width in CSS pixels
    /// but is drawn smaller, so a narrow view does not relayout it.
    pub fn set_page_zoom(&self, zoom: f64) {
        if (self.zoom.get() - zoom).abs() < 0.001 {
            return;
        }
        self.zoom.set(zoom);
        let available: bool = unsafe { msg_send![&*self.view, respondsToSelector: sel!(setPageZoom:)] };
        if available {
            let _: () = unsafe { msg_send![&*self.view, setPageZoom: zoom] };
        }
    }

    /// Makes the playing video fill the page, or puts the page back as it
    /// was: the docked video in the sidebar is the whole page, shrunk.
    pub fn isolate_video(&self, on: bool) {
        self.run(&scripts::isolate_video(on));
    }

    pub fn toggle_playback(&self) {
        self.run(scripts::TOGGLE_PLAYBACK);
    }

    /// Runs one of Sail's scripts in its own world, ignoring the result.
    fn run(&self, script: &str) {
        unsafe {
            self.view.evaluateJavaScript_inFrame_inContentWorld_completionHandler(
                &NSString::from_str(script),
                None,
                &self.world,
                None,
            );
        }
    }

    /// Shows or hides the page. A hidden page is one WebKit may slow down.
    pub fn set_visible(&self, visible: bool) {
        unsafe {
            self.frame_view.setAlphaValue(1.0);
            self.frame_view.setHidden(!visible);
        }
    }

    /// Makes the page invisible while WebKit still counts it as shown, so a
    /// video can leave for picture-in-picture before the page is hidden.
    pub fn fade_out(&self) {
        unsafe { self.frame_view.setAlphaValue(0.0) };
    }

    pub fn title(&self) -> Option<String> {
        let title = unsafe { self.view.title() }?.to_string();
        (!title.trim().is_empty()).then_some(title)
    }

    /// Whether the view ever showed a page: a tab opened only to download
    /// a file never does.
    pub fn has_page(&self) -> bool {
        self.delegate.ivars().committed.get()
    }

    pub fn url(&self) -> Option<String> {
        let url = unsafe { self.view.URL() }?;
        Some(unsafe { url.absoluteString() }?.to_string())
    }

    pub fn is_loading(&self) -> bool {
        unsafe { self.view.isLoading() }
    }

    pub fn can_go_back(&self) -> bool {
        unsafe { self.view.canGoBack() }
    }

    pub fn can_go_forward(&self) -> bool {
        unsafe { self.view.canGoForward() }
    }

    pub fn go_back(&self) {
        unsafe { self.view.goBack() };
    }

    pub fn go_forward(&self) {
        unsafe { self.view.goForward() };
    }

    pub fn reload(&self) {
        unsafe { self.view.reload() };
    }

    pub fn stop(&self) {
        unsafe { self.view.stopLoading() };
    }

    /// WebKit's own record of the page: its back and forward history and
    /// where it was scrolled, to reopen it later exactly there.
    pub fn interaction_state(&self) -> Option<Vec<u8>> {
        let state = unsafe { self.view.interactionState() }?;
        let data = state.downcast_ref::<NSData>()?;
        Some(data.to_vec())
    }

    /// Reopens a page from [`Self::interaction_state`]; WebKit loads it.
    pub fn restore_interaction_state(&self, bytes: &[u8]) {
        let data = NSData::with_bytes(bytes);
        unsafe { self.view.setInteractionState(Some(&data)) };
    }

    /// Replaces the blocking rules applied to this page. WebKit applies them
    /// from the next request on.
    pub fn set_rule_lists(&self, lists: &[crate::RuleList]) {
        unsafe {
            self.content.removeAllContentRuleLists();
            for list in lists {
                self.content.addContentRuleList(&list.0);
            }
        }
    }

    /// Gives the page the keyboard.
    pub fn focus(&self) {
        unsafe {
            if let Some(window) = self.view.window() {
                window.makeFirstResponder(Some(&self.view));
            }
        }
    }

    /// Sends the watched video to picture-in-picture, or brings it back.
    /// The answer arrives as [`WebEvent::PipResult`].
    pub fn set_picture_in_picture(&self, on: bool) {
        let tab = self.tab;
        let sink = self.delegate.ivars().sink.clone();
        let done = RcBlock::new(move |result: *mut AnyObject, _error: *mut NSError| {
            // SAFETY: WebKit passes the script's result or null.
            let moved = unsafe { result.as_ref() }
                .and_then(|result| result.downcast_ref::<NSNumber>())
                .is_some_and(|number| number.as_bool());
            sink(WebEvent::PipResult {
                tab,
                on,
                done: moved,
            });
        });
        unsafe {
            self.view
                .evaluateJavaScript_inFrame_inContentWorld_completionHandler(
                    &NSString::from_str(&scripts::picture_in_picture(on)),
                    None,
                    &self.world,
                    Some(&done),
                );
        }
    }
}

impl Drop for WebView {
    fn drop(&mut self) {
        unsafe {
            for key in OBSERVED {
                self.view
                    .removeObserver_forKeyPath(&self.delegate, &NSString::from_str(key));
            }
            // The controller holds the delegate and the view holds the
            // controller: without this neither would ever be freed.
            self.content.removeAllScriptMessageHandlers();
            self.view.setNavigationDelegate(None);
            self.view.setUIDelegate(None);
            self.view.stopLoading();
            self.view.removeFromSuperview();
            self.frame_view.removeFromSuperview();
        }
    }
}

/// The WebKit profile with this identifier, a UUID.
fn data_store(profile: &str, mtm: MainThreadMarker) -> Option<Retained<WKWebsiteDataStore>> {
    let uuid = NSUUID::from_string(&NSString::from_str(profile))?;
    Some(unsafe { WKWebsiteDataStore::dataStoreForIdentifier(&uuid, mtm) })
}

/// A new profile identifier.
pub fn new_profile_id() -> String {
    NSUUID::new().UUIDString().to_string().to_lowercase()
}

/// Gives the window's own view the keyboard again, for GPUI's fields.
pub fn focus_host(host: NonNull<c_void>) {
    // SAFETY: the caller passes the window's live NSView.
    let host = unsafe { host.cast::<NSView>().as_ref() };
    unsafe {
        if let Some(window) = host.window() {
            window.makeFirstResponder(Some(host));
        }
    }
}

/// The settings every page gets. Picture-in-picture and the inspector are
/// private switches on macOS, set through key-value coding only where this
/// WebKit still has them: a missing key would throw.
fn configure(preferences: &WKPreferences) {
    set_private_preference(preferences, "allowsPictureInPictureMediaPlayback");
    set_private_preference(preferences, "developerExtrasEnabled");
    let element_fullscreen = sel!(setElementFullscreenEnabled:);
    let available: bool = unsafe { msg_send![preferences, respondsToSelector: element_fullscreen] };
    if available {
        let _: () = unsafe { msg_send![preferences, setElementFullscreenEnabled: true] };
    }
}

fn set_private_preference(preferences: &WKPreferences, key: &str) {
    let mut chars = key.chars();
    let Some(first) = chars.next() else { return };
    let setter = format!("_set{}{}:", first.to_ascii_uppercase(), chars.as_str());
    let Ok(setter) = CString::new(setter) else { return };
    let setter = Sel::register(&setter);
    let available: bool = unsafe { msg_send![preferences, respondsToSelector: setter] };
    if !available {
        return;
    }
    let value = NSNumber::new_bool(true);
    let key = NSString::from_str(key);
    let _: () = unsafe { msg_send![preferences, setValue: &*value, forKey: &*key] };
}

fn round_corners(view: &NSView) {
    unsafe {
        view.setWantsLayer(true);
        let layer: *mut AnyObject = msg_send![view, layer];
        if let Some(layer) = layer.as_ref() {
            let _: () = msg_send![layer, setCornerRadius: CORNER_RADIUS];
            let _: () = msg_send![layer, setMasksToBounds: true];
            // The rounding Apple uses for windows and Safari's own views.
            let continuous = NSString::from_str("continuous");
            let can_curve: bool = msg_send![layer, respondsToSelector: sel!(setCornerCurve:)];
            if can_curve {
                let _: () = msg_send![layer, setCornerCurve: &*continuous];
            }
        }
    }
}

/// What follows WebKit's own user agent: the installed Safari's version, as
/// Safari writes it. Sites that check for Safari then treat Sail as Safari.
fn application_name() -> String {
    let plist = std::fs::read_to_string("/Applications/Safari.app/Contents/Info.plist")
        .unwrap_or_default();
    let version = crate::safari_version(&plist).unwrap_or_else(|| "26.0".to_string());
    format!("Version/{version} Safari/605.1.15")
}
