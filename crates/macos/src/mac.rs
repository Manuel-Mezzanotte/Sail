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

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::ffi::{CString, c_void};
use std::fmt;
use std::ptr::{NonNull, null_mut};
use std::rc::Rc;
use std::time::{Duration, Instant};

use block2::RcBlock;
use objc2::rc::Retained;
use objc2::runtime::{AnyClass, AnyObject, Bool, NSObject, NSObjectProtocol, ProtocolObject, Sel};
use objc2::{ClassType, DefinedClass, MainThreadMarker, MainThreadOnly, Message, define_class, msg_send, sel};
use objc2_app_kit::{NSEventModifierFlags, NSPrintInfo, NSResponder, NSView, NSWorkspace};
use objc2_foundation::{
    NSArray, NSData, NSDictionary, NSError, NSHTTPCookie, NSHTTPURLResponse, NSURLResponse, NSKeyValueChangeKey,
    NSKeyValueObservingOptions, NSNumber, NSObjectNSKeyValueObserverRegistration, NSPoint, NSRect,
    NSSize, NSString, NSURL, NSURLAuthenticationChallenge, NSURLAuthenticationMethodDefault,
    NSURLAuthenticationMethodHTTPBasic, NSURLAuthenticationMethodHTTPDigest,
    NSURLAuthenticationMethodNTLM, NSURLCredential, NSURLCredentialPersistence, NSURLRequest,
    NSURLSessionAuthChallengeDisposition, NSUInteger, NSUUID,
};
use objc2_web_kit::{
    WKContentWorld, WKDownload, WKFindConfiguration, WKFindResult, WKFrameInfo, WKMediaCaptureState,
    WKMediaCaptureType, WKNavigation, WKNavigationAction,
    WKNavigationActionPolicy, WKNavigationDelegate, WKNavigationResponse,
    WKNavigationResponsePolicy, WKNavigationType, WKOpenPanelParameters, WKPermissionDecision,
    WKPreferences, WKScriptMessage, WKScriptMessageHandler, WKSecurityOrigin, WKUIDelegate,
    WKUserContentController, WKUserScript, WKUserScriptInjectionTime, WKWebView,
    WKWebViewConfiguration, WKWebsiteDataStore, WKWindowFeatures,
};
use sail_core::TabId;
use sail_core::sites::Permission;

use crate::{PermissionRequest, Sink, WebEvent, dialogs, parse_login, parse_media, parse_message, scripts};
use sail_core::MediaState;

/// The view's properties Sail shows; any change is reported as
/// [`WebEvent::Changed`].
const OBSERVED: &[&str] = &[
    "title",
    "URL",
    "loading",
    "canGoBack",
    "canGoForward",
    "estimatedProgress",
    "cameraCaptureState",
    "microphoneCaptureState",
    "themeColor",
];

thread_local! {
    /// Whether links lose their tracking parameters and move to https.
    static NAVIGATION: Cell<(bool, bool)> = const { Cell::new((true, true)) };
    /// Hosts found without https, loaded as they are from then on.
    static HTTP_ONLY: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
    /// The https addresses Sail moved links to, to go back if they fail.
    static UPGRADED: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
    /// Hosts whose invalid certificate the user chose to accept, until Sail
    /// closes.
    static TRUSTED: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
    /// While the focus is on: the sites it keeps away, and until when.
    static FOCUS: RefCell<Option<(Vec<String>, String)>> = const { RefCell::new(None) };
}

/// Starts or ends the focus: pages of these sites show a quiet page
/// instead, until the time given (`16:20`).
pub fn set_focus(focus: Option<(Vec<String>, String)>) {
    FOCUS.with(|current| current.replace(focus));
}

/// The site the focus keeps away that `address` belongs to, with the time
/// the focus ends.
fn kept_away(address: &str) -> Option<(String, String)> {
    let host = host_of(address)?;
    FOCUS.with(|focus| {
        let focus = focus.borrow();
        let (sites, until) = focus.as_ref()?;
        let site = sites.iter().find(|site| sail_core::day::host_matches(&host, site))?;
        Some((site.clone(), until.clone()))
    })
}

/// Sets what Sail does to the links pages open: take the tracking
/// parameters out, and try https for plain http.
pub fn set_navigation_options(strip_tracking: bool, upgrade_https: bool) {
    NAVIGATION.with(|options| options.set((strip_tracking, upgrade_https)));
}

/// `SecTrustRef`, only passed along to `NSURLCredential`.
#[repr(C)]
struct SecTrust {
    _private: [u8; 0],
}

unsafe impl objc2::encode::RefEncode for SecTrust {
    const ENCODING_REF: objc2::encode::Encoding =
        objc2::encode::Encoding::Pointer(&objc2::encode::Encoding::Struct("__SecTrust", &[]));
}

fn host_of(address: &str) -> Option<String> {
    url::Url::parse(address).ok()?.host_str().map(str::to_string)
}

/// What Sail says it is on the Chrome Web Store: Chrome, or the store
/// shows «Passa a Chrome» instead of its install button. The button then
/// installs into Sail (`scripts::STORE_BUTTON`).
const CHROME_AGENT: &str =
    "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/134.0.0.0 Safari/537.36";

fn is_store(address: &str) -> bool {
    host_of(address).is_some_and(|host| host == "chromewebstore.google.com")
}

/// Going to the store, the page says it is Chrome; leaving it, Sail again
/// (unless another agent was chosen, as in the device view). Whether the
/// page must load again to be asked with the new agent.
fn follow_store_agent(web_view: &WKWebView, address: &str) -> bool {
    let current = unsafe { web_view.customUserAgent() }.map(|agent| agent.to_string()).unwrap_or_default();
    if is_store(address) && current.is_empty() {
        unsafe { web_view.setCustomUserAgent(Some(&NSString::from_str(CHROME_AGENT))) };
        return true;
    }
    if !is_store(address) && current == CHROME_AGENT {
        unsafe { web_view.setCustomUserAgent(None) };
        return true;
    }
    false
}

fn load_address(web_view: &WKWebView, address: &str) {
    if let Some(url) = unsafe { NSURL::URLWithString(&NSString::from_str(address)) } {
        unsafe { web_view.loadRequest(&NSURLRequest::requestWithURL(&url)) };
    }
}

/// The rounding of the page's corners, matching the panel around it.
const CORNER_RADIUS: f64 = 10.0;

pub struct DelegateIvars {
    tab: TabId,
    sink: Sink,
    /// The window's view, where pages this one opens are put too.
    host: Retained<NSView>,
    /// WebKit committed a page in this view at least once.
    committed: Cell<bool>,
    /// What each frame of the page reports of its videos, by the frame's
    /// id, with whether it is the page itself.
    frames: RefCell<HashMap<String, (bool, MediaState, Instant)>>,
    /// The embedded frame whose video is being watched, for
    /// picture-in-picture.
    watched_frame: RefCell<Option<Retained<WKFrameInfo>>>,
    /// The frame that asked for picture-in-picture (its own button), none
    /// for the page itself, and when.
    pip_request: RefCell<Option<(Option<Retained<WKFrameInfo>>, Instant)>>,
    /// The page is in Sail's picture-in-picture window, and the embedded
    /// frame whose video it shows (`WebView`'s, shared).
    floating: Rc<Cell<bool>>,
    video_frame: Rc<RefCell<Option<Retained<WKFrameInfo>>>>,
    /// Sail's page for a load that failed, and the address it stands for:
    /// WebKit keeps the last page's address, the address bar shows this.
    error_page: RefCell<Option<(Retained<WKNavigation>, String)>>,
    /// Claude works in this page (Claude's space): its dialogs answer by
    /// themselves, and what happened is kept for Claude (`notes`).
    claude: Cell<bool>,
    /// When the user last pressed the mouse or a key in the page (the
    /// view's, shared): on Claude's pages, a file panel is the user's only
    /// if they just asked for it.
    touched: Rc<Cell<Option<Instant>>>,
    /// Claude asked to accept the page's dialogs, for its current action.
    accept_dialogs: Cell<bool>,
    notes: RefCell<Vec<String>>,
}

define_class!(
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "SailWebViewDelegate"]
    #[ivars = DelegateIvars]
    struct Delegate;

    unsafe impl NSObjectProtocol for Delegate {}

    unsafe impl WKNavigationDelegate for Delegate {
        /// Links of other apps go to macOS; tracking parameters go, plain
        /// http moves to https; a link clicked with ⌘ or the wheel opens
        /// in a new tab behind (in front with ⇧).
        #[unsafe(method(webView:decidePolicyForNavigationAction:decisionHandler:))]
        fn decide_policy(
            &self,
            web_view: &WKWebView,
            action: &WKNavigationAction,
            decision: &block2::DynBlock<dyn Fn(WKNavigationActionPolicy)>,
        ) {
            let policy = self.policy_for(web_view, action);
            decision.call((policy,));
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
        fn did_commit(&self, _web_view: &WKWebView, navigation: Option<&WKNavigation>) {
            self.ivars().committed.set(true);
            // Another page than Sail's error page: its address is WebKit's.
            let error_page = navigation.is_some_and(|navigation| {
                self.ivars()
                    .error_page
                    .borrow()
                    .as_ref()
                    .is_some_and(|(shown, _)| std::ptr::eq(&**shown, navigation))
            });
            if !error_page {
                self.ivars().error_page.replace(None);
            }
            // A new page: its frames report afresh.
            self.ivars().frames.borrow_mut().clear();
            self.ivars().watched_frame.replace(None);
            // Its picture-in-picture showed a frame of the page left.
            if self.ivars().floating.get() && self.ivars().video_frame.borrow().is_some() {
                self.send(WebEvent::FloatClose(self.ivars().tab));
            }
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
            web_view: &WKWebView,
            _navigation: Option<&WKNavigation>,
            error: &NSError,
        ) {
            self.failed(web_view, error);
            self.changed();
        }

        /// A server asking for a name and password (HTTP authentication).
        /// Anything else, such as a certificate check, WebKit handles.
        #[unsafe(method(webView:didReceiveAuthenticationChallenge:completionHandler:))]
        fn authenticate(
            &self,
            web_view: &WKWebView,
            challenge: &NSURLAuthenticationChallenge,
            completion: &block2::DynBlock<
                dyn Fn(NSURLSessionAuthChallengeDisposition, *mut NSURLCredential),
            >,
        ) {
            let challenge = real_challenge(challenge);
            let space = unsafe { challenge.protectionSpace() };
            let method = unsafe { space.authenticationMethod() }.to_string();
            let asks_password = unsafe {
                [
                    NSURLAuthenticationMethodHTTPBasic,
                    NSURLAuthenticationMethodHTTPDigest,
                    NSURLAuthenticationMethodNTLM,
                    NSURLAuthenticationMethodDefault,
                ]
            }
            .iter()
            .any(|known| known.to_string() == method);
            // A certificate the user chose to accept on the error page.
            let server_trust = unsafe { objc2_foundation::NSURLAuthenticationMethodServerTrust }.to_string();
            let host = unsafe { space.host() }.to_string();
            if method == server_trust && TRUSTED.with(|trusted| trusted.borrow().contains(&host)) {
                let trust: *mut SecTrust = unsafe { msg_send![&*space, serverTrust] };
                if !trust.is_null() {
                    let credential: Option<Retained<NSURLCredential>> =
                        unsafe { msg_send![NSURLCredential::class(), credentialForTrust: trust] };
                    if let Some(credential) = credential {
                        completion.call((
                            NSURLSessionAuthChallengeDisposition::UseCredential,
                            Retained::as_ptr(&credential).cast_mut(),
                        ));
                        return;
                    }
                }
            }
            let window = unsafe { web_view.window() };
            let (true, Some(window)) = (asks_password, window) else {
                completion.call((NSURLSessionAuthChallengeDisposition::PerformDefaultHandling, null_mut()));
                return;
            };
            // Claude's page: the user's names and passwords are not Claude's.
            if self.ivars().claude.get() {
                self.note(format!("{host} asked for a name and password (HTTP authentication): Sail said no. Ask the user."));
                completion.call((NSURLSessionAuthChallengeDisposition::CancelAuthenticationChallenge, null_mut()));
                return;
            }
            self.send(WebEvent::Attention(self.ivars().tab));
            let message = if unsafe { challenge.previousFailureCount() } > 0 {
                "Nome utente o password non corretti. Riprova.".to_string()
            } else {
                match unsafe { space.realm() }.map(|realm| realm.to_string()) {
                    Some(realm) if !realm.is_empty() => {
                        format!("Il sito chiede nome utente e password per «{realm}».")
                    }
                    _ => "Il sito chiede nome utente e password.".to_string(),
                }
            };
            let user = unsafe { challenge.proposedCredential() }
                .and_then(|credential| unsafe { credential.user() })
                .map(|user| user.to_string())
                .unwrap_or_default();
            let completion = completion.copy();
            dialogs::show_credentials(
                &window,
                &format!("Accedi a {host}"),
                &message,
                &user,
                move |answer| match answer {
                    Some((user, password)) => {
                        let credential = unsafe {
                            NSURLCredential::credentialWithUser_password_persistence(
                                &NSString::from_str(&user),
                                &NSString::from_str(&password),
                                NSURLCredentialPersistence::ForSession,
                            )
                        };
                        completion.call((
                            NSURLSessionAuthChallengeDisposition::UseCredential,
                            Retained::as_ptr(&credential).cast_mut(),
                        ));
                    }
                    None => completion.call((
                        NSURLSessionAuthChallengeDisposition::CancelAuthenticationChallenge,
                        null_mut(),
                    )),
                },
            );
        }

        #[unsafe(method(webViewWebContentProcessDidTerminate:))]
        fn did_terminate(&self, _web_view: &WKWebView) {
            self.send(WebEvent::Crashed(self.ivars().tab));
        }
    }

    unsafe impl WKUIDelegate for Delegate {
        /// `target="_blank"` and `window.open` get a real view, made here
        /// with WebKit's configuration, so the new page and its opener know
        /// each other: a sign-in window can answer the page that opened it.
        #[unsafe(method_id(webView:createWebViewWithConfiguration:forNavigationAction:windowFeatures:))]
        fn create_web_view(
            &self,
            _web_view: &WKWebView,
            configuration: &WKWebViewConfiguration,
            action: &WKNavigationAction,
            _features: &WKWindowFeatures,
        ) -> Option<Retained<WKWebView>> {
            self.open_page(configuration, action)
        }

        /// `window.close()` in a page another page opened.
        #[unsafe(method(webViewDidClose:))]
        fn did_close(&self, _web_view: &WKWebView) {
            self.send(WebEvent::CloseRequested(self.ivars().tab));
        }

        #[unsafe(method(webView:runJavaScriptAlertPanelWithMessage:initiatedByFrame:completionHandler:))]
        fn run_alert(
            &self,
            web_view: &WKWebView,
            message: &NSString,
            frame: &WKFrameInfo,
            completion: &block2::DynBlock<dyn Fn()>,
        ) {
            if self.ivars().claude.get() {
                self.note(format!("The page showed an alert: «{message}». Sail closed it."));
                completion.call(());
                return;
            }
            let Some(window) = (unsafe { web_view.window() }) else {
                completion.call(());
                return;
            };
            self.send(WebEvent::Attention(self.ivars().tab));
            let completion = completion.copy();
            dialogs::show_alert(&window, &page_says(frame), &message.to_string(), move || {
                completion.call(());
            });
        }

        #[unsafe(method(webView:runJavaScriptConfirmPanelWithMessage:initiatedByFrame:completionHandler:))]
        fn run_confirm(
            &self,
            web_view: &WKWebView,
            message: &NSString,
            frame: &WKFrameInfo,
            completion: &block2::DynBlock<dyn Fn(Bool)>,
        ) {
            if self.ivars().claude.get() {
                let accept = self.ivars().accept_dialogs.get();
                let answer = if accept { "OK" } else { "Cancel (to accept it, repeat the action with dialogs: accept)" };
                self.note(format!("The page asked to confirm: «{message}». Sail answered {answer}."));
                completion.call((Bool::new(accept),));
                return;
            }
            let Some(window) = (unsafe { web_view.window() }) else {
                completion.call((Bool::NO,));
                return;
            };
            self.send(WebEvent::Attention(self.ivars().tab));
            let completion = completion.copy();
            dialogs::show_confirm(&window, &page_says(frame), &message.to_string(), move |ok| {
                completion.call((Bool::new(ok),));
            });
        }

        #[unsafe(method(webView:runJavaScriptTextInputPanelWithPrompt:defaultText:initiatedByFrame:completionHandler:))]
        fn run_prompt(
            &self,
            web_view: &WKWebView,
            prompt: &NSString,
            default: Option<&NSString>,
            frame: &WKFrameInfo,
            completion: &block2::DynBlock<dyn Fn(*mut NSString)>,
        ) {
            if self.ivars().claude.get() {
                let default = default.map(|text| text.to_string()).unwrap_or_default();
                if self.ivars().accept_dialogs.get() {
                    self.note(format!("The page asked «{prompt}»: Sail answered its own suggestion, «{default}»."));
                    let text = NSString::from_str(&default);
                    completion.call((Retained::as_ptr(&text).cast_mut(),));
                } else {
                    self.note(format!("The page asked «{prompt}»: Sail cancelled it (to answer, repeat the action with dialogs: accept)."));
                    completion.call((null_mut(),));
                }
                return;
            }
            let Some(window) = (unsafe { web_view.window() }) else {
                completion.call((null_mut(),));
                return;
            };
            self.send(WebEvent::Attention(self.ivars().tab));
            let completion = completion.copy();
            let default = default.map(|text| text.to_string()).unwrap_or_default();
            dialogs::show_prompt(
                &window,
                &page_says(frame),
                &prompt.to_string(),
                &default,
                move |text| match text {
                    Some(text) => {
                        let text = NSString::from_str(&text);
                        completion.call((Retained::as_ptr(&text).cast_mut(),));
                    }
                    None => completion.call((null_mut(),)),
                },
            );
        }

        /// `<input type="file">`: the system's panel, as a sheet. On
        /// Claude's pages only when the user just pressed in the page:
        /// Claude acts with events from code, never with the real mouse or
        /// keys, so a panel it asks for is refused and Claude is told.
        #[unsafe(method(webView:runOpenPanelWithParameters:initiatedByFrame:completionHandler:))]
        fn run_open_panel(
            &self,
            web_view: &WKWebView,
            parameters: &WKOpenPanelParameters,
            _frame: &WKFrameInfo,
            completion: &block2::DynBlock<dyn Fn(*mut NSArray<NSURL>)>,
        ) {
            let asked_by_user = self.ivars().touched.get().is_some_and(|at| at.elapsed() < USER_ASKED);
            if self.ivars().claude.get() && !asked_by_user {
                self.note("The page asked for files to upload: Sail chose none, the user's files are not Claude's. Ask the user.".into());
                completion.call((null_mut(),));
                return;
            }
            let Some(window) = (unsafe { web_view.window() }) else {
                completion.call((null_mut(),));
                return;
            };
            self.send(WebEvent::Attention(self.ivars().tab));
            let completion = completion.copy();
            let (multiple, directories) =
                unsafe { (parameters.allowsMultipleSelection(), parameters.allowsDirectories()) };
            dialogs::choose_files(&window, multiple, directories, move |urls| match urls {
                Some(urls) => completion.call((Retained::as_ptr(&urls).cast_mut(),)),
                None => completion.call((null_mut(),)),
            });
        }

        /// The camera or the microphone: Sail decides, from what the user
        /// answered before or by asking.
        #[unsafe(method(webView:requestMediaCapturePermissionForOrigin:initiatedByFrame:type:decisionHandler:))]
        fn request_media_capture(
            &self,
            _web_view: &WKWebView,
            origin: &WKSecurityOrigin,
            _frame: &WKFrameInfo,
            kind: WKMediaCaptureType,
            decision: &block2::DynBlock<dyn Fn(WKPermissionDecision)>,
        ) {
            let permission = if kind == WKMediaCaptureType::Camera {
                Permission::Camera
            } else if kind == WKMediaCaptureType::Microphone {
                Permission::Microphone
            } else {
                Permission::CameraAndMicrophone
            };
            let decision = decision.copy();
            self.ask_permission(site_of_origin(origin), permission, move |allowed| {
                decision.call((grant_or_deny(allowed),));
            });
        }
    }

    unsafe impl WKScriptMessageHandler for Delegate {
        #[unsafe(method(userContentController:didReceiveScriptMessage:))]
        fn did_receive(&self, _controller: &WKUserContentController, message: &WKScriptMessage) {
            let body = unsafe { message.body() };
            let Some(text) = body.downcast_ref::<NSString>().map(|text| text.to_string()) else {
                return;
            };
            // The developer tools' batches, from the page's own world.
            if unsafe { message.name() }.to_string() == DEVTOOLS_HANDLER {
                if let Some(batch) = text.strip_prefix("devtools:") {
                    self.send(WebEvent::Devtools(self.ivars().tab, batch.to_string()));
                }
                return;
            }
            // Sail's own picture-in-picture: what its video does, and its
            // proportions.
            if let Some(state) = text.strip_prefix("pip-state ") {
                if self.ivars().floating.get() {
                    crate::floating::set_state(state);
                }
                return;
            }
            // The page's own button asked for picture-in-picture.
            if text == "pip-request" {
                let info = unsafe { message.frameInfo() };
                let frame = (!unsafe { info.isMainFrame() }).then_some(info);
                self.ivars().pip_request.replace(Some((frame, Instant::now())));
                self.send(WebEvent::FloatRequest(self.ivars().tab));
                return;
            }
            if let Some(rest) = text.strip_prefix("pip-aspect ") {
                if !self.ivars().floating.get() {
                    return;
                }
                let mut numbers = rest.split(' ').filter_map(|number| number.parse::<f64>().ok());
                if let (Some(width), Some(height)) = (numbers.next(), numbers.next()) {
                    crate::floating::set_aspect(width, height);
                }
                return;
            }
            if let Some((frame, media)) = parse_media(&text) {
                let info = unsafe { message.frameInfo() };
                let main = unsafe { info.isMainFrame() };
                // The embedded frame watched, else one that plays.
                let watched = self.ivars().watched_frame.borrow().is_some();
                if !main && (media.watching || (media.playing && !watched)) {
                    self.ivars().watched_frame.replace(Some(info));
                }
                let page = {
                    let mut frames = self.ivars().frames.borrow_mut();
                    frames.insert(frame, (main, media, Instant::now()));
                    Self::fresh(&frames)
                };
                self.send(WebEvent::Media(self.ivars().tab, page));
            } else if text.starts_with("login") {
                // The site, as WebKit knows it, never as the page says.
                let info = unsafe { message.frameInfo() };
                let origin = unsafe { info.securityOrigin() };
                let host = unsafe { origin.host() }.to_string();
                let scheme = unsafe { origin.protocol() }.to_string();
                if let Some(event) = parse_login(self.ivars().tab, &scheme, &host, &text) {
                    self.send(event);
                }
            } else if let Some(event) = parse_message(self.ivars().tab, &text) {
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

        // WebKit's private resource-load delegate (`_WKResourceLoadDelegate`),
        // set only while Sail's developer tools listen to the page.

        #[unsafe(method(webView:resourceLoad:didSendRequest:))]
        fn resource_sent(&self, _web_view: &WKWebView, info: &AnyObject, request: &NSURLRequest) {
            let id: u64 = unsafe { msg_send![info, resourceLoadID] };
            let kind: isize = unsafe { msg_send![info, resourceType] };
            let cached: bool = unsafe { msg_send![info, loadedFromCache] };
            let parent: *mut AnyObject = unsafe { msg_send![info, parentFrame] };
            let at = load_time(info);
            let url = unsafe { request.URL() }.and_then(|url| unsafe { url.absoluteString() }).map(|url| url.to_string()).unwrap_or_default();
            let method = unsafe { request.HTTPMethod() }.map(|method| method.to_string()).unwrap_or_else(|| "GET".into());
            let headers = request.allHTTPHeaderFields().map(|fields| string_pairs(&fields)).unwrap_or_default();
            let body = request.HTTPBody().map(|data| {
                let bytes = data.to_vec();
                String::from_utf8_lossy(&bytes[..bytes.len().min(1 << 20)]).into_owned()
            });
            self.send(WebEvent::Resource(
                self.ivars().tab,
                crate::ResourceEvent::Sent { id, url, method, kind, main_frame: parent.is_null(), headers, body, cached, at },
            ));
        }

        #[unsafe(method(webView:resourceLoad:didPerformHTTPRedirection:newRequest:))]
        fn resource_redirected(&self, _web_view: &WKWebView, info: &AnyObject, response: &NSURLResponse, request: &NSURLRequest) {
            let id: u64 = unsafe { msg_send![info, resourceLoadID] };
            let (status, headers) = http_parts(response);
            let url = unsafe { request.URL() }.and_then(|url| unsafe { url.absoluteString() }).map(|url| url.to_string()).unwrap_or_default();
            self.send(WebEvent::Resource(self.ivars().tab, crate::ResourceEvent::Redirected { id, status, url, headers }));
        }

        #[unsafe(method(webView:resourceLoad:didReceiveResponse:))]
        fn resource_response(&self, _web_view: &WKWebView, info: &AnyObject, response: &NSURLResponse) {
            let id: u64 = unsafe { msg_send![info, resourceLoadID] };
            let (status, headers) = http_parts(response);
            let mime = unsafe { response.MIMEType() }.map(|mime| mime.to_string()).unwrap_or_default();
            let length = unsafe { response.expectedContentLength() };
            self.send(WebEvent::Resource(self.ivars().tab, crate::ResourceEvent::Response { id, status, headers, mime, length }));
        }

        #[unsafe(method(webView:resourceLoad:didCompleteWithError:response:))]
        fn resource_done(&self, _web_view: &WKWebView, info: &AnyObject, error: Option<&NSError>, _response: Option<&NSURLResponse>) {
            let id: u64 = unsafe { msg_send![info, resourceLoadID] };
            let at = load_time(info);
            let error = error.map(crate::error_text);
            self.send(WebEvent::Resource(self.ivars().tab, crate::ResourceEvent::Done { id, error, at }));
        }

        /// WebKit's private navigation delegate call, as Safari counts the
        /// blocked ads: a content rule acted on a request of the page.
        /// Only the blocked loads are counted, not the hidden elements.
        #[unsafe(method(_webView:contentRuleListWithIdentifier:performedAction:forURL:))]
        fn rule_acted(&self, _web_view: &WKWebView, _identifier: &NSString, action: &AnyObject, url: &NSURL) {
            let can_tell: bool = unsafe { msg_send![action, respondsToSelector: sel!(blockedLoad)] };
            let blocked: bool = can_tell && unsafe { msg_send![action, blockedLoad] };
            if !blocked {
                return;
            }
            let host = unsafe { url.host() }.map(|host| host.to_string()).unwrap_or_default();
            let address = unsafe { url.absoluteString() }.map(|address| address.to_string()).unwrap_or_default();
            self.send(WebEvent::Blocked {
                tab: self.ivars().tab,
                host,
                url: address,
            });
        }

        /// WebKit's private UI delegate call for the picture-in-picture
        /// window's return button. WebKit puts the video back by itself;
        /// Sail shows its tab.
        /// WebKit's inspector opened on the page, from the menu or the
        /// right click: it gets Sail's look.
        #[unsafe(method(_webView:didAttachLocalInspector:))]
        fn did_attach_inspector(&self, _web_view: &WKWebView, _inspector: &AnyObject) {
            self.send(WebEvent::InspectorOpened(self.ivars().tab));
        }

        #[unsafe(method(_webViewFullscreenMayReturnToInline:))]
        fn may_return_to_inline(&self, _web_view: &WKWebView) {
            self.send(WebEvent::PipReturn(self.ivars().tab));
        }

        /// The location, through WebKit's private calls on macOS: without
        /// them WebKit refuses every page. Newer WebKit asks with the
        /// origin, older with the frame; whichever it has, it uses.
        #[unsafe(method(_webView:requestGeolocationPermissionForOrigin:initiatedByFrame:decisionHandler:))]
        fn request_location(
            &self,
            _web_view: &WKWebView,
            origin: &WKSecurityOrigin,
            _frame: &WKFrameInfo,
            decision: &block2::DynBlock<dyn Fn(WKPermissionDecision)>,
        ) {
            let decision = decision.copy();
            self.ask_permission(site_of_origin(origin), Permission::Location, move |allowed| {
                decision.call((grant_or_deny(allowed),));
            });
        }

        #[unsafe(method(_webView:requestGeolocationPermissionForFrame:decisionHandler:))]
        fn request_location_for_frame(
            &self,
            _web_view: &WKWebView,
            frame: &WKFrameInfo,
            decision: &block2::DynBlock<dyn Fn(Bool)>,
        ) {
            let origin = unsafe { frame.securityOrigin() };
            let decision = decision.copy();
            self.ask_permission(site_of_origin(&origin), Permission::Location, move |allowed| {
                decision.call((Bool::new(allowed),));
            });
        }
    }
);

impl Delegate {
    fn new(
        tab: TabId,
        sink: Sink,
        host: Retained<NSView>,
        floating: Rc<Cell<bool>>,
        video_frame: Rc<RefCell<Option<Retained<WKFrameInfo>>>>,
        touched: Rc<Cell<Option<Instant>>>,
        mtm: MainThreadMarker,
    ) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(DelegateIvars {
            tab,
            sink,
            host,
            committed: Cell::new(false),
            frames: RefCell::default(),
            watched_frame: RefCell::default(),
            pip_request: RefCell::default(),
            floating,
            video_frame,
            error_page: RefCell::default(),
            claude: Cell::new(false),
            touched,
            accept_dialogs: Cell::new(false),
            notes: RefCell::default(),
        });
        unsafe { msg_send![super(this), init] }
    }

    /// Something that happened to Claude's page, for Claude's next answer.
    fn note(&self, text: String) {
        self.ivars().notes.borrow_mut().push(text);
    }

    fn send(&self, event: WebEvent) {
        (self.ivars().sink)(event);
    }

    /// The page's videos from its frames' reports, the stale ones aside
    /// (`MediaState::combine_fresh`).
    fn fresh(frames: &HashMap<String, (bool, MediaState, Instant)>) -> MediaState {
        MediaState::combine_fresh(frames.values().map(|(main, media, at)| (*main, media, at.elapsed())))
    }

    /// Where the video for Sail's picture-in-picture plays: the frame that
    /// asked for it a moment ago; else the page itself, if it plays one;
    /// else the embedded frame watched. None is the page itself.
    fn video_frame(&self) -> Option<Retained<WKFrameInfo>> {
        let ivars = self.ivars();
        if let Some((frame, at)) = ivars.pip_request.borrow().as_ref()
            && at.elapsed() < Duration::from_secs(5)
        {
            return frame.clone();
        }
        let page_plays = ivars.frames.borrow().values().any(|(main, media, at)| {
            *main && (media.watching || media.playing) && at.elapsed() <= sail_core::PLAYING_HOLDS
        });
        if page_plays {
            return None;
        }
        ivars.watched_frame.borrow().clone()
    }

    /// Makes the view of a page this one opens, and hands it to Sail.
    fn open_page(
        &self,
        configuration: &WKWebViewConfiguration,
        action: &WKNavigationAction,
    ) -> Option<Retained<WKWebView>> {
        let mtm = MainThreadMarker::new()?;
        let url = request_url(action)
            .filter(|url| !url.is_empty())
            .unwrap_or_else(|| "about:blank".to_string());
        let page = WebView::build(
            sail_core::new_tab_id(),
            self.ivars().host.clone(),
            self.ivars().sink.clone(),
            configuration,
            mtm,
        );
        let view: Retained<WKWebView> = Retained::into_super(page.view.clone());
        // A page Claude's page opens is Claude's too.
        if self.ivars().claude.get() {
            page.set_claude(true);
        }
        self.send(WebEvent::NewPage {
            opener: self.ivars().tab,
            page: NewPage(Rc::new(page)),
            url,
        });
        Some(view)
    }

    fn ask_permission(&self, site: String, permission: Permission, reply: impl FnOnce(bool) + 'static) {
        let request = PermissionRequest::new(self.ivars().tab, site, permission, reply);
        self.send(WebEvent::Permission(request));
    }

    fn changed(&self) {
        self.send(WebEvent::Changed(self.ivars().tab));
    }

    fn policy_for(&self, web_view: &WKWebView, action: &WKNavigationAction) -> WKNavigationActionPolicy {
        if unsafe { action.shouldPerformDownload() } {
            return WKNavigationActionPolicy::Download;
        }
        let Some(address) = request_url(action) else { return WKNavigationActionPolicy::Allow };
        let scheme = address.split(':').next().unwrap_or_default().to_ascii_lowercase();
        // «Continua lo stesso» on the error page of a bad certificate.
        if let Some(original) = address.strip_prefix("sail-allow-certificate:") {
            if let Some(host) = host_of(original) {
                TRUSTED.with(|trusted| trusted.borrow_mut().push(host));
            }
            load_address(web_view, original);
            return WKNavigationActionPolicy::Cancel;
        }
        // mailto:, tel:, zoommtg:… belong to other apps.
        if !sail_core::navigation::is_web_scheme(&scheme) {
            if let Some(url) = unsafe { action.request().URL() } {
                let _ = NSWorkspace::sharedWorkspace().openURL(&url);
            }
            return WKNavigationActionPolicy::Cancel;
        }
        let kind = unsafe { action.navigationType() };
        let link = kind == WKNavigationType::LinkActivated;
        let flags = unsafe { action.modifierFlags() };
        let middle = unsafe { action.buttonNumber() } == 2;
        if link && flags.contains(NSEventModifierFlags::Option) && !flags.contains(NSEventModifierFlags::Command) {
            self.send(WebEvent::Peek(address));
            return WKNavigationActionPolicy::Cancel;
        }
        if link && (flags.contains(NSEventModifierFlags::Command) || middle) {
            let background = !flags.contains(NSEventModifierFlags::Shift);
            self.send(WebEvent::OpenTab { url: address, background });
            return WKNavigationActionPolicy::Cancel;
        }
        // The page's own address, asked for with a plain GET: cleaned and
        // moved to https before it loads.
        let main_frame = unsafe { action.targetFrame() }.is_some_and(|frame| unsafe { frame.isMainFrame() });
        // The store asked again as Chrome, or the next site as Sail.
        if main_frame && follow_store_agent(web_view, &address) {
            load_address(web_view, &address);
            return WKNavigationActionPolicy::Cancel;
        }
        // The focus keeps this site away: a quiet page instead.
        if main_frame
            && let Some((site, until)) = kept_away(&address)
        {
            // Under the site's address, so the tab keeps it and a reload
            // after the focus opens the site again.
            let base = unsafe { NSURL::URLWithString(&NSString::from_str(&address)) };
            unsafe { web_view.loadHTMLString_baseURL(&NSString::from_str(&sail_web::pages::focus(&site, &until, "⇧⌘U")), base.as_deref()) };
            return WKNavigationActionPolicy::Cancel;
        }
        let get = unsafe { action.request().HTTPMethod() }.is_none_or(|method| method.to_string() == "GET");
        let fresh = link || kind == WKNavigationType::Other;
        if main_frame && get && fresh {
            let (strip, upgrade) = NAVIGATION.with(Cell::get);
            let mut better = if strip { sail_core::navigation::strip_tracking(&address) } else { None };
            if upgrade {
                let http_only = HTTP_ONLY.with(|hosts| hosts.borrow().clone());
                let current = better.clone().unwrap_or_else(|| address.clone());
                if let Some(https) = sail_core::navigation::https_upgrade(&current, &http_only) {
                    UPGRADED.with(|upgraded| upgraded.borrow_mut().push(https.clone()));
                    better = Some(https);
                }
            }
            if let Some(better) = better {
                load_address(web_view, &better);
                return WKNavigationActionPolicy::Cancel;
            }
        }
        WKNavigationActionPolicy::Allow
    }

    /// A page that would not load: back to http if Sail had moved it to
    /// https, otherwise Sail's own page saying why.
    fn failed(&self, web_view: &WKWebView, error: &NSError) {
        let domain = error.domain().to_string();
        let code = error.code() as i64;
        let web_kit = domain == "WebKitErrorDomain";
        // Stopped, replaced by another page, or turned into a download.
        if (domain == "NSURLErrorDomain" && code == -999) || (web_kit && matches!(code, 102 | 203 | 204)) {
            return;
        }
        let info = error.userInfo();
        let failing = info
            .objectForKey(&NSString::from_str("NSErrorFailingURLKey"))
            .and_then(|value| value.downcast::<NSURL>().ok())
            .and_then(|url| unsafe { url.absoluteString() })
            .map(|url| url.to_string())
            .or_else(|| {
                info.objectForKey(&NSString::from_str("NSErrorFailingURLStringKey"))
                    .and_then(|value| value.downcast::<NSString>().ok())
                    .map(|value| value.to_string())
            })
            .or_else(|| unsafe { web_view.URL() }.and_then(|url| unsafe { url.absoluteString() }).map(|url| url.to_string()));
        let Some(failing) = failing else { return };
        let failure = if domain == "NSURLErrorDomain" {
            sail_core::navigation::Failure::from_code(code)
        } else {
            sail_core::navigation::Failure::Other
        };
        let upgraded = UPGRADED.with(|upgraded| {
            let mut upgraded = upgraded.borrow_mut();
            let found = upgraded.iter().position(|address| *address == failing);
            found.map(|index| upgraded.remove(index)).is_some()
        });
        if upgraded && failure.may_be_https() {
            if let Some(host) = host_of(&failing) {
                HTTP_ONLY.with(|hosts| hosts.borrow_mut().push(host));
            }
            load_address(web_view, &failing.replacen("https://", "http://", 1));
            return;
        }
        let page = sail_core::navigation::error_page(failure, &failing, &crate::error_text(error));
        if let Some(url) = unsafe { NSURL::URLWithString(&NSString::from_str(&failing)) } {
            let navigation = unsafe {
                web_view.loadSimulatedRequest_responseHTMLString(
                    &NSURLRequest::requestWithURL(&url),
                    &NSString::from_str(&page),
                )
            };
            if std::env::var_os("SAIL_DEBUG").is_some() {
                eprintln!("sail: error page for {failing} ({failure:?}), navigation {:?}", Retained::as_ptr(&navigation));
            }
            self.ivars().error_page.replace(Some((navigation, failing)));
        }
    }

    fn adopt_download(&self, download: &WKDownload) {
        // Its questions (where to save, Claude's yes) go on the window of
        // the page it came from, kept now: the page may close first.
        let window = unsafe { download.webView() }.and_then(|view| view.window());
        let claude = self.ivars().claude.get();
        if claude {
            self.note("The page started a download: it waits for the user's yes in Sail.".into());
        }
        let download = crate::Download::adopt_from(download, self.ivars().sink.clone(), window, claude);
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
    /// The tab, and where Sail's events go: «Inspect Element» opens Sail's
    /// own tools.
    tab: TabId,
    sink: Sink,
    /// Where the right click was, in the page's CSS pixels.
    menu_point: Cell<(f64, f64)>,
    /// When the user last pressed the mouse or a key here (the delegate's).
    touched: Rc<Cell<Option<Instant>>>,
}

/// How long a press of the user's counts as asking for what the page then
/// opens: WebKit's own time for a gesture to count.
const USER_ASKED: Duration = Duration::from_secs(5);

define_class!(
    /// `WKWebView`, able to let clicks through to the window behind it.
    #[unsafe(super(WKWebView, NSView, NSResponder, NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "SailPageView"]
    #[ivars = PageViewIvars]
    struct PageView;

    impl PageView {
        /// WebKit's menu of the right click, in Sail's words: what would
        /// open a window opens a tab.
        #[unsafe(method(willOpenMenu:withEvent:))]
        fn will_open_menu(&self, menu: &objc2_app_kit::NSMenu, event: &objc2_app_kit::NSEvent) {
            let _: () = unsafe { msg_send![super(self), willOpenMenu: menu, withEvent: event] };
            adjust_page_menu(self, menu);
            // Where the click was, as the page counts: its zoom undone.
            let point = self.convertPoint_fromView(event.locationInWindow(), None);
            let y = if self.isFlipped() { point.y } else { self.bounds().size.height - point.y };
            let zoom = unsafe { self.pageZoom() * self.magnification() }.max(0.01);
            self.ivars().menu_point.set((point.x / zoom, y / zoom));
            // «Inspect Element» opens Sail's tools, not WebKit's inspector.
            use objc2_app_kit::NSUserInterfaceItemIdentification;
            for item in menu.itemArray().iter() {
                if item.identifier().is_some_and(|identifier| identifier.to_string() == "WKMenuItemIdentifierInspectElement") {
                    unsafe {
                        item.setTarget(Some(self));
                        item.setAction(Some(sel!(sailInspect:)));
                    }
                }
            }
        }

        /// «Inspect Element» chosen: Sail's tools open on what was clicked.
        #[unsafe(method(sailInspect:))]
        fn sail_inspect(&self, _sender: *mut AnyObject) {
            let (x, y) = self.ivars().menu_point.get();
            (self.ivars().sink)(WebEvent::Inspect { tab: self.ivars().tab, x, y });
        }

        /// The user's press: kept, then the page's as always.
        #[unsafe(method(mouseDown:))]
        fn mouse_down(&self, event: &objc2_app_kit::NSEvent) {
            self.ivars().touched.set(Some(Instant::now()));
            let _: () = unsafe { msg_send![super(self), mouseDown: event] };
        }

        #[unsafe(method(keyDown:))]
        fn key_down(&self, event: &objc2_app_kit::NSEvent) {
            self.ivars().touched.set(Some(Instant::now()));
            let _: () = unsafe { msg_send![super(self), keyDown: event] };
        }

        #[unsafe(method(acceptsFirstMouse:))]
        fn accepts_first_mouse(&self, _event: *mut AnyObject) -> bool {
            true
        }

        /// The mouse's side buttons go back and forward, as in Safari; the
        /// others are the page's.
        #[unsafe(method(otherMouseDown:))]
        fn other_mouse_down(&self, event: &objc2_app_kit::NSEvent) {
            match event.buttonNumber() {
                3 => {
                    unsafe { self.goBack() };
                }
                4 => {
                    unsafe { self.goForward() };
                }
                _ => {
                    let _: () = unsafe { msg_send![super(self), otherMouseDown: event] };
                }
            }
        }

        #[unsafe(method(hitTest:))]
        fn hit_test(&self, point: NSPoint) -> *mut NSView {
            if self.ivars().passthrough.get() {
                return null_mut();
            }
            unsafe { msg_send![super(self), hitTest: point] }
        }
    }
);

/// Renames WebKit's «new window» items, which Sail opens as tabs, hides
/// the frame's own, and adds what the extensions offer for this page.
fn adjust_page_menu(view: &WKWebView, menu: &objc2_app_kit::NSMenu) {
    use objc2_app_kit::NSUserInterfaceItemIdentification;
    let renames = [
        ("WKMenuItemIdentifierOpenLinkInNewWindow", "Apri link in una nuova scheda"),
        ("WKMenuItemIdentifierOpenImageInNewWindow", "Apri immagine in una nuova scheda"),
        ("WKMenuItemIdentifierOpenMediaInNewWindow", "Apri video in una nuova scheda"),
    ];
    for item in menu.itemArray().iter() {
        let Some(identifier) = item.identifier().map(|identifier| identifier.to_string()) else { continue };
        if let Some((_, title)) = renames.iter().find(|(known, _)| *known == identifier) {
            item.setTitle(&NSString::from_str(title));
        }
        if identifier == "WKMenuItemIdentifierOpenFrameInNewWindow" {
            item.setHidden(true);
        }
    }
    crate::extensions::add_menu_items(view, menu);
}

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

/// The challenge itself. WebKit hands a proxy (`WKNSURLAuthenticationChallenge`,
/// an `NSProxy`) that forwards every message to it; objc2's debug checks
/// look for each method on the proxy's own class, find none and stop the
/// app. The proxy's `forwardingTargetForSelector:` gives the real one; a
/// real challenge answers nil and is used as it is.
fn real_challenge(challenge: &NSURLAuthenticationChallenge) -> Retained<NSURLAuthenticationChallenge> {
    let target: *mut NSURLAuthenticationChallenge =
        unsafe { msg_send![challenge, forwardingTargetForSelector: sel!(protectionSpace)] };
    // SAFETY: the proxy forwards to the challenge it wraps, a live object.
    unsafe { Retained::retain(target) }.unwrap_or_else(|| challenge.retain())
}

/// The site behind an origin: its host without `www.`.
fn site_of_origin(origin: &WKSecurityOrigin) -> String {
    let host = unsafe { origin.host() }.to_string().to_ascii_lowercase();
    match host.strip_prefix("www.") {
        Some(site) => site.to_string(),
        None => host,
    }
}

/// The heading of a page's alert: who is speaking.
fn page_says(frame: &WKFrameInfo) -> String {
    let origin = unsafe { frame.securityOrigin() };
    let site = site_of_origin(&origin);
    if site.is_empty() {
        "Messaggio dalla pagina".to_string()
    } else {
        format!("Messaggio da {site}")
    }
}

fn grant_or_deny(allowed: bool) -> WKPermissionDecision {
    if allowed {
        WKPermissionDecision::Grant
    } else {
        WKPermissionDecision::Deny
    }
}

/// A page another page opened, made inside WebKit's callback and handed to
/// Sail's window to keep.
#[derive(Clone)]
pub struct NewPage(pub Rc<WebView>);

impl fmt::Debug for NewPage {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.debug_tuple("NewPage").field(&self.0.tab).finish()
    }
}

impl PartialEq for NewPage {
    fn eq(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.0, &other.0)
    }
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
    frame: Rc<Cell<Option<[f64; 5]>>>,
    /// The zoom chosen for the page's site.
    site_zoom: Cell<f64>,
    /// How much smaller the page is drawn while docked in the sidebar.
    dock_scale: Cell<Option<f64>>,
    /// The zoom WebKit has now: the two above, multiplied.
    applied_zoom: Cell<f64>,
    /// Whether the ad-blocking scripts are in the page.
    scriptlets: Cell<bool>,
    /// Whether Sail's developer tools listen to the page.
    devtools: Cell<bool>,
    /// Made with an extension's configuration, for its pages.
    extension: Cell<bool>,
    /// In Sail's own picture-in-picture window, out of the browser window:
    /// nothing else moves or hides it until it comes back.
    floating: Rc<Cell<bool>>,
    /// The embedded frame whose video the window shows, if not the page's.
    video_frame: Rc<RefCell<Option<Retained<WKFrameInfo>>>>,
    /// The page's console is kept for Claude (its page, or one lent).
    claude_console: Cell<bool>,
}

/// Brings a page back from Sail's picture-in-picture into its browser
/// window, hidden until it is placed and shown again. The window keeps one,
/// so that another page taking it gives this one back first.
#[derive(Clone)]
struct Lander {
    view: Retained<PageView>,
    frame_view: Retained<PageFrame>,
    host: Retained<NSView>,
    world: Retained<WKContentWorld>,
    floating: Rc<Cell<bool>>,
    video_frame: Rc<RefCell<Option<Retained<WKFrameInfo>>>>,
    placed: Rc<Cell<Option<[f64; 5]>>>,
}

impl Lander {
    fn land(&self) {
        if !self.floating.replace(false) {
            return;
        }
        let frame = self.video_frame.borrow_mut().take();
        unsafe {
            self.view.evaluateJavaScript_inFrame_inContentWorld_completionHandler(
                &NSString::from_str(&bound(&scripts::pip_off())),
                frame.as_deref(),
                &self.world,
                None,
            );
            if frame.is_some() {
                self.view.evaluateJavaScript_inFrame_inContentWorld_completionHandler(
                    &NSString::from_str(&scripts::isolate_frame(false)),
                    None,
                    &self.world,
                    None,
                );
            }
            self.frame_view.removeFromSuperview();
            self.frame_view.setAutoresizingMask(objc2_app_kit::NSAutoresizingMaskOptions::empty());
            self.view.setAutoresizingMask(objc2_app_kit::NSAutoresizingMaskOptions::empty());
            self.frame_view.setHidden(true);
            self.host.addSubview(&self.frame_view);
        }
        self.placed.set(None);
        crate::floating::close(&self.view);
        pages_moved(&self.host);
    }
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
        unsafe {
            let config = WKWebViewConfiguration::new(mtm);
            if let Some(store) = profile.and_then(|profile| data_store(profile, mtm)) {
                config.setWebsiteDataStore(&store);
            }
            let preferences = config.preferences();
            configure(&preferences);
            config.setApplicationNameForUserAgent(Some(&NSString::from_str(&application_name())));
            crate::extensions::attach(&config, mtm);
            Self::build(tab, host, sink, &config, mtm)
        }
    }

    /// A page of an extension (its settings, a page it opens), which needs
    /// the extension's own configuration; `None` for any other address.
    pub fn extension_page(tab: TabId, host: NonNull<c_void>, sink: Sink, url: &str) -> Option<Self> {
        let mtm = MainThreadMarker::new()?;
        let config = crate::extensions::configuration_for(url, mtm);
        if std::env::var_os("SAIL_DEBUG").is_some() && url.starts_with("webkit-extension://") {
            eprintln!("sail: extension page {url}: {}", if config.is_some() { "its own view" } else { "no extension yet" });
        }
        let config = config?;
        // SAFETY: as in `new`.
        let host = unsafe { Retained::retain(host.as_ptr().cast::<NSView>()) }?;
        unsafe {
            configure(&config.preferences());
            config.setApplicationNameForUserAgent(Some(&NSString::from_str(&application_name())));
        }
        let web = Self::build(tab, host, sink, &config, mtm);
        web.extension.set(true);
        Some(web)
    }

    /// Whether this view was made for an extension's pages.
    pub fn is_extension_page(&self) -> bool {
        self.extension.get()
    }

    /// The `WKWebView` itself, for the extensions.
    pub(crate) fn web_view(&self) -> &WKWebView {
        &self.view
    }

    /// A page made with `config`, inside `host`: Sail's script and its
    /// handler, the delegate, the rounded frame.
    fn build(
        tab: TabId,
        host: Retained<NSView>,
        sink: Sink,
        config: &WKWebViewConfiguration,
        mtm: MainThreadMarker,
    ) -> Self {
        keep_cursor_rects_off_pages();
        let floating = Rc::new(Cell::new(false));
        let video_frame = Rc::new(RefCell::new(None));
        let touched = Rc::new(Cell::new(None));
        let delegate = Delegate::new(tab, sink.clone(), host.clone(), floating.clone(), video_frame.clone(), touched.clone(), mtm);
        unsafe {
            let world = WKContentWorld::worldWithName(&NSString::from_str(scripts::WORLD), mtm);
            // A page opened by another comes with its opener's
            // configuration, whose controller already has Sail's handler:
            // every page gets a controller of its own.
            let content = WKUserContentController::new(mtm);
            config.setUserContentController(&content);
            add_user_scripts(&content, &world, true, mtm);
            content.addScriptMessageHandler_contentWorld_name(
                ProtocolObject::from_ref(&*delegate),
                &world,
                &NSString::from_str(scripts::HANDLER),
            );

            let view = PageView::alloc(mtm).set_ivars(PageViewIvars {
                passthrough: Cell::new(false),
                tab,
                sink,
                menu_point: Cell::new((0., 0.)),
                touched,
            });
            let view: Retained<PageView> =
                msg_send![super(view), initWithFrame: NSRect::ZERO, configuration: config];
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
                frame: Rc::new(Cell::new(None)),
                site_zoom: Cell::new(1.0),
                dock_scale: Cell::new(None),
                applied_zoom: Cell::new(1.0),
                scriptlets: Cell::new(true),
                devtools: Cell::new(false),
                extension: Cell::new(false),
                floating,
                video_frame,
                claude_console: Cell::new(false),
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
        if self.floating.get() {
            return;
        }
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
        pages_moved(&self.host);
    }

    /// Lets clicks through to the window, or gives them back to the page.
    pub fn set_passthrough(&self, passthrough: bool) {
        self.view.ivars().passthrough.set(passthrough);
        self.frame_view.ivars().passthrough.set(passthrough);
        pages_moved(&self.host);
    }

    /// The zoom chosen for the page's site (⌘+, ⌘−).
    pub fn set_site_zoom(&self, zoom: f64) {
        self.site_zoom.set(zoom);
        self.apply_zoom();
    }

    pub fn site_zoom(&self) -> f64 {
        self.site_zoom.get()
    }

    /// Draws the page smaller while it is docked in the sidebar, or as
    /// usual again with `None`. The page keeps its width in CSS pixels, so a
    /// narrow view does not relayout it.
    pub fn set_dock_scale(&self, scale: Option<f64>) {
        self.dock_scale.set(scale);
        self.apply_zoom();
    }

    /// WebKit's page zoom is the site's zoom, shrunk further when docked.
    fn apply_zoom(&self) {
        let zoom = self.site_zoom.get() * self.dock_scale.get().unwrap_or(1.0);
        if (self.applied_zoom.get() - zoom).abs() < 0.001 {
            return;
        }
        self.applied_zoom.set(zoom);
        let available: bool = unsafe { msg_send![&*self.view, respondsToSelector: sel!(setPageZoom:)] };
        if available {
            let _: () = unsafe { msg_send![&*self.view, setPageZoom: zoom] };
        }
    }

    /// The system's print panel for the page, as a sheet.
    pub fn print(&self) {
        let Some(window) = (unsafe { self.view.window() }) else {
            return;
        };
        unsafe {
            let info = NSPrintInfo::sharedPrintInfo();
            let operation = self.view.printOperationWithPrintInfo(&info);
            operation.setShowsPrintPanel(true);
            operation.setShowsProgressPanel(true);
            // WebKit's print view starts with no size, and prints blank
            // pages until it has the page's.
            if let Some(view) = operation.view() {
                view.setFrame(self.view.bounds());
            }
            operation.runOperationModalForWindow_delegate_didRunSelector_contextInfo(
                &window,
                None,
                None,
                null_mut(),
            );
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

    /// Finds `text` in the page after the current match, or before it:
    /// WebKit selects it, scrolls to it and flashes it. `done` hears whether
    /// it was found.
    pub fn find(&self, text: &str, backwards: bool, done: impl Fn(bool) + 'static) {
        let Some(mtm) = MainThreadMarker::new() else { return };
        unsafe {
            let configuration = WKFindConfiguration::new(mtm);
            configuration.setBackwards(backwards);
            configuration.setCaseSensitive(false);
            configuration.setWraps(true);
            let handler = RcBlock::new(move |result: NonNull<WKFindResult>| {
                // SAFETY: WebKit passes a live result.
                done(unsafe { result.as_ref().matchFound() });
            });
            self.view.findString_withConfiguration_completionHandler(
                &NSString::from_str(text),
                Some(&configuration),
                &handler,
            );
        }
    }

    /// How many times `text` appears in the page's text.
    pub fn count_matches(&self, text: &str, done: impl Fn(usize) + 'static) {
        let handler = RcBlock::new(move |result: *mut AnyObject, _error: *mut NSError| {
            // SAFETY: WebKit passes the script's result or null.
            let count = unsafe { result.as_ref() }
                .and_then(|result| result.downcast_ref::<NSNumber>())
                .map_or(0, |number| number.as_usize());
            done(count);
        });
        unsafe {
            self.view.evaluateJavaScript_inFrame_inContentWorld_completionHandler(
                &NSString::from_str(&scripts::count_matches(text)),
                None,
                &self.world,
                Some(&handler),
            );
        }
    }

    /// Takes away the selection a search left.
    pub fn clear_find(&self) {
        self.run(scripts::CLEAR_SELECTION);
    }

    /// Tells the Chrome Web Store's page how an install went, for its
    /// button.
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
        if self.floating.get() {
            return;
        }
        unsafe {
            self.frame_view.setAlphaValue(1.0);
            self.frame_view.setHidden(!visible);
        }
        pages_moved(&self.host);
    }

    /// Makes the page invisible while WebKit still counts it as shown, so a
    /// video can leave for picture-in-picture before the page is hidden.
    pub fn fade_out(&self) {
        if self.floating.get() {
            return;
        }
        unsafe { self.frame_view.setAlphaValue(0.0) };
    }

    /// Moves the page into Sail's own picture-in-picture window (see
    /// `floating`), with only its video seen, and the window's controls
    /// talking to it. A video in an embedded frame: the top page holds that
    /// frame over itself, the frame holds its video. False if the window
    /// could not open.
    pub fn float(&self) -> bool {
        if self.floating.get() {
            return true;
        }
        // In full screen WebKit has moved the page to its own window and
        // left a placeholder («click to exit full screen») in the tab:
        // taking the page would show that, and size the page wrongly in the
        // full screen window.
        if self.is_fullscreen() {
            return false;
        }
        let frame = self.delegate.video_frame();
        let tab = self.tab;
        let sink = self.delegate.ivars().sink.clone();
        let asking = sink.clone();
        let ask: Rc<dyn Fn(crate::floating::Ask)> = Rc::new(move |what| {
            asking(match what {
                crate::floating::Ask::Back => WebEvent::FloatBack(tab),
                crate::floating::Ask::Close => WebEvent::FloatClose(tab),
            });
        });
        let lander = self.lander();
        let give_back: Rc<dyn Fn()> = Rc::new(move || {
            lander.land();
            sink(WebEvent::FloatClose(tab));
        });
        let holder = crate::floating::Holder {
            frame_view: Retained::into_super(self.frame_view.clone()),
            page: Retained::into_super(self.view.clone()),
            world: self.world.clone(),
            frame: frame.clone(),
            ask,
            give_back,
        };
        let near = self.host.window();
        if !crate::floating::open(holder, near.as_deref()) {
            return false;
        }
        self.floating.set(true);
        self.video_frame.replace(frame.clone());
        match frame {
            None => self.run(&bound(&scripts::pip_on(false))),
            Some(frame) => {
                // The top page listens for the frame first, then the frame
                // takes its video and says so.
                let (view, world) = (self.view.clone(), self.world.clone());
                let script = NSString::from_str(&bound(&scripts::pip_on(true)));
                let then = RcBlock::new(move |_result: *mut AnyObject, _error: *mut NSError| unsafe {
                    view.evaluateJavaScript_inFrame_inContentWorld_completionHandler(&script, Some(&frame), &world, None);
                });
                unsafe {
                    self.view.evaluateJavaScript_inFrame_inContentWorld_completionHandler(
                        &NSString::from_str(&scripts::isolate_frame(true)),
                        None,
                        &self.world,
                        Some(&then),
                    );
                }
            }
        }
        pages_moved(&self.host);
        true
    }

    /// Brings the page back from Sail's picture-in-picture into the browser
    /// window, hidden until it is placed and shown again.
    pub fn unfloat(&self) {
        self.lander().land();
    }

    /// The floating page changed: a new document gets the video's place
    /// and the agent again (nothing happens on a page that has them).
    pub fn float_again(&self) {
        if !self.floating.get() {
            return;
        }
        let frame = self.video_frame.borrow().clone();
        match frame {
            None => self.run(&bound(&scripts::pip_on(false))),
            Some(frame) => {
                self.run(&scripts::isolate_frame(true));
                let script = NSString::from_str(&bound(&scripts::pip_on(true)));
                unsafe { self.view.evaluateJavaScript_inFrame_inContentWorld_completionHandler(&script, Some(&frame), &self.world, None) };
            }
        }
    }

    fn lander(&self) -> Lander {
        Lander {
            view: self.view.clone(),
            frame_view: self.frame_view.clone(),
            host: self.host.clone(),
            world: self.world.clone(),
            floating: self.floating.clone(),
            video_frame: self.video_frame.clone(),
            placed: self.frame.clone(),
        }
    }

    /// Runs `code` in the page's own world and writes what it gives in the
    /// log: for trying pages without a mouse (`SAIL_DEBUG`'s `js`).
    pub fn debug_js(&self, code: &str) {
        let done = RcBlock::new(|result: *mut AnyObject, error: *mut NSError| {
            let result = unsafe { result.as_ref() }.map(|result| {
                let text: Retained<NSString> = unsafe { msg_send![result, description] };
                text.to_string()
            });
            let error = unsafe { error.as_ref() }.map(|error| unsafe { error.localizedDescription() }.to_string());
            eprintln!("sail: js → {result:?} {error:?}");
        });
        unsafe {
            self.view.evaluateJavaScript_inFrame_inContentWorld_completionHandler(
                &NSString::from_str(code),
                None,
                &WKContentWorld::pageWorld(MainThreadMarker::from(&*self.view)),
                Some(&done),
            );
        }
    }

    /// A click of the real mouse at `x`, `y` of the page (its CSS pixels,
    /// from the top left), through the window as the user's: for trials
    /// (`SAIL_DEBUG`'s `page-click`).
    pub fn debug_click(&self, x: f64, y: f64) {
        use objc2_app_kit::{NSEvent, NSEventModifierFlags, NSEventType};
        let Some(window) = (unsafe { self.view.window() }) else { return };
        let zoom = unsafe { self.view.pageZoom() * self.view.magnification() }.max(0.01);
        let height = self.view.bounds().size.height;
        let y = if self.view.isFlipped() { y * zoom } else { height - y * zoom };
        let location = self.view.convertPoint_toView(NSPoint::new(x * zoom, y), None);
        let now = objc2_foundation::NSProcessInfo::processInfo().systemUptime();
        let event = |kind| {
            NSEvent::mouseEventWithType_location_modifierFlags_timestamp_windowNumber_context_eventNumber_clickCount_pressure(
                kind,
                location,
                NSEventModifierFlags::empty(),
                now,
                window.windowNumber(),
                None,
                0,
                1,
                1.,
            )
        };
        // The button let go waits in the queue, as when a hand clicks.
        if let (Some(down), Some(up)) = (event(NSEventType::LeftMouseDown), event(NSEventType::LeftMouseUp)) {
            window.postEvent_atStart(&up, true);
            window.sendEvent(&down);
        }
    }

    pub fn is_floating(&self) -> bool {
        self.floating.get()
    }

    /// What the page's videos are doing now, as its frames last said and
    /// still say (a frame silent too long no longer counts): for deciding
    /// at once, rather than from the last report.
    pub fn media_now(&self) -> Option<MediaState> {
        Some(Delegate::fresh(&self.delegate.ivars().frames.borrow()))
    }

    /// An element of the page is in full screen (WebKit's window), or on
    /// its way in or out.
    pub fn is_fullscreen(&self) -> bool {
        let known: bool = unsafe { msg_send![&*self.view, respondsToSelector: sel!(fullscreenState)] };
        known && unsafe { self.view.fullscreenState() } != objc2_web_kit::WKFullscreenState::NotInFullscreen
    }

    pub fn title(&self) -> Option<String> {
        let title = unsafe { self.view.title() }?.to_string();
        (!title.trim().is_empty()).then_some(title)
    }

    /// The process that runs this page (`com.apple.WebKit.WebContent`),
    /// from WebKit's private `_webProcessIdentifier`, where it exists; 0
    /// while there is none.
    pub fn process_id(&self) -> Option<i32> {
        let available: bool = unsafe { msg_send![&*self.view, respondsToSelector: sel!(_webProcessIdentifier)] };
        if !available {
            return None;
        }
        let pid: i32 = unsafe { msg_send![&*self.view, _webProcessIdentifier] };
        (pid > 0).then_some(pid)
    }

    /// Whether the view ever showed a page: a tab opened only to download
    /// a file never does.
    pub fn has_page(&self) -> bool {
        self.delegate.ivars().committed.get()
    }

    pub fn url(&self) -> Option<String> {
        if let Some((_, failed)) = self.delegate.ivars().error_page.borrow().as_ref() {
            return Some(failed.clone());
        }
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

    /// A small picture of the page as it is now, as PNG, for the preview
    /// of its tab.
    pub fn snapshot(&self, done: impl FnOnce(Option<Vec<u8>>) + 'static) {
        let Some(mtm) = MainThreadMarker::new() else { return done(None) };
        let configuration = unsafe { objc2_web_kit::WKSnapshotConfiguration::new(mtm) };
        unsafe { configuration.setSnapshotWidth(Some(&NSNumber::new_f64(560.))) };
        let done = RefCell::new(Some(done));
        let handler = RcBlock::new(move |image: *mut objc2_app_kit::NSImage, _error: *mut NSError| {
            if let Some(done) = done.borrow_mut().take() {
                // SAFETY: WebKit passes the image alive, or null.
                done(unsafe { image.as_ref() }.and_then(crate::extensions::png));
            }
        });
        unsafe { self.view.takeSnapshotWithConfiguration_completionHandler(Some(&configuration), &handler) };
    }

    /// Claude works in this page (Claude's space): its dialogs answer by
    /// themselves, nothing comes in front of the user, its downloads wait
    /// for the user's yes, and its console is kept for Claude from the next
    /// document on.
    pub fn set_claude(&self, on: bool) {
        if self.delegate.ivars().claude.replace(on) == on {
            return;
        }
        if on {
            self.keep_claude_console();
        }
    }

    /// The page's console is kept for Claude from its next document on: a
    /// page of Claude's, or one the user lent to Claude.
    pub fn keep_claude_console(&self) {
        if self.claude_console.replace(true) {
            return;
        }
        if let Some(mtm) = MainThreadMarker::new() {
            self.add_claude_console(mtm);
        }
    }

    /// The console's keeper (scripts rebuilt for other reasons get it back).
    fn add_claude_console(&self, mtm: MainThreadMarker) {
        if !self.claude_console.get() {
            return;
        }
        unsafe {
            let script = WKUserScript::initWithSource_injectionTime_forMainFrameOnly_inContentWorld(
                WKUserScript::alloc(mtm),
                &NSString::from_str(scripts::CLAUDE_CONSOLE),
                WKUserScriptInjectionTime::AtDocumentStart,
                true,
                &WKContentWorld::pageWorld(mtm),
            );
            self.content.addUserScript(&script);
        }
    }

    /// How the page's dialogs are answered while Claude acts: accepted, or
    /// cancelled.
    pub fn claude_accept_dialogs(&self, accept: bool) {
        self.delegate.ivars().accept_dialogs.set(accept);
    }

    /// What happened to Claude's page since Claude last heard: dialogs
    /// answered, files and passwords refused, downloads waiting.
    pub fn claude_notes(&self) -> Vec<String> {
        self.delegate.ivars().notes.borrow_mut().drain(..).collect()
    }

    /// Something for Claude to hear with its next answer.
    pub fn claude_note(&self, text: String) {
        self.delegate.note(text);
    }

    /// Claude's code in the page's own world (`scripts::claude_javascript`,
    /// the console, the requests), giving back the string it returns.
    pub fn claude_run_page(&self, body: &str, done: impl FnOnce(Result<String, String>) + 'static) {
        let Some(mtm) = MainThreadMarker::new() else { return done(Err("not on the main thread".into())) };
        let done = RefCell::new(Some(done));
        let handler = RcBlock::new(move |result: *mut AnyObject, error: *mut NSError| {
            if let Some(done) = done.borrow_mut().take() {
                done(eval_outcome_described(result, error));
            }
        });
        unsafe {
            self.view.callAsyncJavaScript_arguments_inFrame_inContentWorld_completionHandler(
                &NSString::from_str(body),
                None,
                None,
                &WKContentWorld::pageWorld(mtm),
                Some(&handler),
            )
        };
    }

    /// Runs one of Claude's reading scripts (`scripts::claude_…`) in Sail's
    /// world, where the page cannot change what it reads, and gives back the
    /// string it returns.
    pub fn claude_run(&self, body: &str, done: impl FnOnce(Result<String, String>) + 'static) {
        let done = RefCell::new(Some(done));
        let handler = RcBlock::new(move |result: *mut AnyObject, error: *mut NSError| {
            if let Some(done) = done.borrow_mut().take() {
                done(eval_outcome_described(result, error));
            }
        });
        unsafe {
            self.view.callAsyncJavaScript_arguments_inFrame_inContentWorld_completionHandler(
                &NSString::from_str(body),
                None,
                None,
                &self.world,
                Some(&handler),
            )
        };
    }

    /// A picture of the visible page for Claude, about `width` pixels wide
    /// (its height follows), as JPEG with its size in pixels.
    pub fn claude_picture(&self, width: f64, done: impl FnOnce(Option<(Vec<u8>, usize, usize)>) + 'static) {
        let Some(mtm) = MainThreadMarker::new() else { return done(None) };
        // WebKit draws the snapshot at the screen's scale: half the width
        // in points gives the pixels asked for on a Retina screen.
        let scale = self.view.window().map_or(2., |window| window.backingScaleFactor()).max(1.);
        let configuration = unsafe { objc2_web_kit::WKSnapshotConfiguration::new(mtm) };
        unsafe { configuration.setSnapshotWidth(Some(&NSNumber::new_f64((width / scale).max(1.)))) };
        let done = RefCell::new(Some(done));
        let handler = RcBlock::new(move |image: *mut objc2_app_kit::NSImage, _error: *mut NSError| {
            if let Some(done) = done.borrow_mut().take() {
                // SAFETY: WebKit passes the image alive, or null.
                done(unsafe { image.as_ref() }.and_then(jpeg));
            }
        });
        unsafe { self.view.takeSnapshotWithConfiguration_completionHandler(Some(&configuration), &handler) };
    }

    /// The whole page as a PDF, for «Salva come PDF».
    pub fn create_pdf(&self, done: impl FnOnce(Option<Vec<u8>>) + 'static) {
        let done = RefCell::new(Some(done));
        let handler = RcBlock::new(move |data: *mut NSData, _error: *mut NSError| {
            if let Some(done) = done.borrow_mut().take() {
                // SAFETY: WebKit passes the data alive, or null.
                done(unsafe { data.as_ref() }.map(|data| data.to_vec()));
            }
        });
        unsafe { self.view.createPDFWithConfiguration_completionHandler(None, &handler) };
    }

    /// The page's HTML as it is now, for «Mostra sorgente».
    pub fn source(&self, done: impl FnOnce(Option<String>) + 'static) {
        let done = RefCell::new(Some(done));
        let handler = RcBlock::new(move |result: *mut AnyObject, _error: *mut NSError| {
            if let Some(done) = done.borrow_mut().take() {
                // SAFETY: WebKit passes the result alive, or null.
                let text = unsafe { result.as_ref() }
                    .and_then(|result| result.downcast_ref::<NSString>())
                    .map(|text| text.to_string());
                done(text);
            }
        });
        unsafe {
            self.view.evaluateJavaScript_completionHandler(
                &NSString::from_str("document.documentElement.outerHTML"),
                Some(&handler),
            )
        };
    }

    /// Shows `text` as it is, in a fixed-width font, instead of a page.
    pub fn show_text(&self, title: &str, text: &str) {
        let html = sail_web::pages::text(title, text);
        unsafe { self.view.loadHTMLString_baseURL(&NSString::from_str(&html), None) };
    }

    /// The page's article for the simplified reading: its title, author
    /// and HTML, or `None` when the page has no article.
    pub fn reader(&self, done: impl FnOnce(Option<(String, String, String)>) + 'static) {
        let done = RefCell::new(Some(done));
        let handler = RcBlock::new(move |result: *mut AnyObject, _error: *mut NSError| {
            let Some(done) = done.borrow_mut().take() else { return };
            // SAFETY: WebKit passes the result alive, or null.
            let json = unsafe { result.as_ref() }
                .and_then(|result| result.downcast_ref::<NSString>())
                .map(|text| text.to_string());
            let article = json.and_then(|json| {
                let value: serde_json::Value = serde_json::from_str(&json).ok()?;
                let field = |name: &str| value.get(name).and_then(|field| field.as_str()).unwrap_or_default().to_string();
                Some((field("title"), field("byline"), field("content")))
            });
            done(article);
        });
        unsafe {
            self.view.evaluateJavaScript_inFrame_inContentWorld_completionHandler(
                &NSString::from_str(&scripts::reader()),
                None,
                &self.world,
                Some(&handler),
            )
        };
    }

    /// Shows an article to read, in Sail's reading style; `base` is the
    /// page it came from, for its pictures.
    pub fn show_article(&self, title: &str, byline: &str, content: &str, base: &str) {
        let html = sail_web::pages::article(title, byline, content, None);
        let base = unsafe { NSURL::URLWithString(&NSString::from_str(base)) };
        unsafe { self.view.loadHTMLString_baseURL(&NSString::from_str(&html), base.as_deref()) };
    }

    /// Gives the page its site's Boost: style and script of the user's.
    pub fn apply_boost(&self, css: &str, script: &str) {
        unsafe {
            self.view.evaluateJavaScript_inFrame_inContentWorld_completionHandler(
                &NSString::from_str(&scripts::boost(css, script)),
                None,
                &WKContentWorld::pageWorld(MainThreadMarker::from(&*self.view)),
                None,
            )
        };
    }

    /// Fills the page's login form with a name and password Sail kept.
    pub fn fill_login(&self, user: &str, password: &str) {
        let Some(mtm) = MainThreadMarker::new() else { return };
        let _ = mtm;
        unsafe {
            self.view.evaluateJavaScript_inFrame_inContentWorld_completionHandler(
                &NSString::from_str(&scripts::fill_login(user, password)),
                None,
                &self.world,
                None,
            )
        };
    }

    /// WebKit's inspector for the page.
    pub fn show_inspector(&self) {
        let inspector: *mut AnyObject = unsafe { msg_send![&*self.view, _inspector] };
        if let Some(inspector) = unsafe { inspector.as_ref() } {
            let _: () = unsafe { msg_send![inspector, show] };
        }
    }

    /// Sail's developer tools listen to this page, or stop: a script in
    /// the page's own world sends the console and the requests, through a
    /// handler that exists only meanwhile. The script stays until the
    /// next page; without the handler it sends nothing.
    pub fn set_devtools(&self, on: bool) {
        if self.devtools.replace(on) == on {
            return;
        }
        let Some(mtm) = MainThreadMarker::new() else { return };
        let page = unsafe { WKContentWorld::pageWorld(mtm) };
        let name = NSString::from_str(DEVTOOLS_HANDLER);
        unsafe {
            // Every request, with its real headers, while the tools listen.
            let resource_delegate: *const Delegate = if on { &*self.delegate } else { std::ptr::null() };
            let can_listen: bool = msg_send![&*self.view, respondsToSelector: sel!(_setResourceLoadDelegate:)];
            if can_listen {
                let _: () = msg_send![&*self.view, _setResourceLoadDelegate: resource_delegate];
            }
            if on {
                self.content.addScriptMessageHandler_contentWorld_name(
                    ProtocolObject::from_ref(&*self.delegate),
                    &page,
                    &name,
                );
                let script = WKUserScript::initWithSource_injectionTime_forMainFrameOnly_inContentWorld(
                    WKUserScript::alloc(mtm),
                    &NSString::from_str(&devtools_script()),
                    WKUserScriptInjectionTime::AtDocumentStart,
                    true,
                    &page,
                );
                self.content.addUserScript(&script);
                self.view.evaluateJavaScript_inFrame_inContentWorld_completionHandler(
                    &NSString::from_str(&devtools_script()),
                    None,
                    &page,
                    None,
                );
            } else {
                self.content.removeScriptMessageHandlerForName_contentWorld(&name, &page);
                self.content.removeAllUserScripts();
                add_user_scripts(&self.content, &self.world, self.scriptlets.get(), mtm);
                self.add_claude_console(mtm);
            }
        }
    }

    pub fn devtools(&self) -> bool {
        self.devtools.get()
    }

    /// Runs what was typed in the console, in the page's world: an
    /// expression shows its value as the console would; statements run
    /// as they are.
    pub fn devtools_eval(&self, code: &str, done: impl FnOnce(Result<String, String>) + 'static) {
        let shown = format!("window.__sailShow ? window.__sailShow(({code}\n)) : String(({code}\n))");
        self.devtools_eval_raw(&shown, code, done);
    }

    /// Runs `wrapped`; when it is not an expression, `code` as statements.
    fn devtools_eval_raw(&self, wrapped: &str, code: &str, done: impl FnOnce(Result<String, String>) + 'static) {
        let Some(mtm) = MainThreadMarker::new() else { return };
        let view = self.view.clone();
        let raw = code.to_string();
        let shown = wrapped.to_string();
        let done = Rc::new(RefCell::new(Some(done)));
        let run = move |script: &str, retry: Option<String>| {
            let done = done.clone();
            let view_again = view.clone();
            let handler = RcBlock::new(move |result: *mut AnyObject, error: *mut NSError| {
                let error = unsafe { error.as_ref() }.map(|error| {
                    let info = unsafe { error.userInfo() };
                    let message = info
                        .objectForKey(&NSString::from_str("WKJavaScriptExceptionMessage"))
                        .and_then(|message| message.downcast::<NSString>().ok())
                        .map(|message| message.to_string());
                    message.unwrap_or_else(|| crate::error_text(error))
                });
                // Not an expression: the same code as statements.
                if let (Some(error), Some(raw)) = (&error, &retry)
                    && error.contains("SyntaxError")
                {
                    let done = done.clone();
                    let handler = RcBlock::new(move |result: *mut AnyObject, error: *mut NSError| {
                        let Some(done) = done.borrow_mut().take() else { return };
                        done(eval_outcome(result, error));
                    });
                    unsafe {
                        view_again.evaluateJavaScript_inFrame_inContentWorld_completionHandler(
                            &NSString::from_str(raw),
                            None,
                            &WKContentWorld::pageWorld(MainThreadMarker::from(&*view_again)),
                            Some(&handler),
                        )
                    };
                    return;
                }
                let Some(done) = done.borrow_mut().take() else { return };
                done(match error {
                    Some(error) => Err(error),
                    None => eval_outcome(result, std::ptr::null_mut()),
                });
            });
            unsafe {
                view.evaluateJavaScript_inFrame_inContentWorld_completionHandler(
                    &NSString::from_str(script),
                    None,
                    &WKContentWorld::pageWorld(mtm),
                    Some(&handler),
                )
            };
        };
        run(&shown, Some(raw));
    }

    /// Runs what was typed in the console: the value it gives, told as
    /// Sail's tools describe values (JSON), or as text when the code was
    /// statements. Code with `await` runs as an async function.
    pub fn devtools_run(&self, code: &str, done: impl FnOnce(Result<String, String>) + 'static) {
        let Some(mtm) = MainThreadMarker::new() else { return };
        if code.contains("await") {
            let body = format!(
                "const value = await (async () => {{ return ({code}\n); }})();\nreturn window.__sailDescribe ? __sailDescribe(value) : String(value);"
            );
            let raw = code.to_string();
            let view = self.view.clone();
            let done = Rc::new(RefCell::new(Some(done)));
            let again = done.clone();
            let handler = RcBlock::new(move |result: *mut AnyObject, error: *mut NSError| {
                let is_syntax = unsafe { error.as_ref() }.is_some_and(|error| {
                    let info = unsafe { error.userInfo() };
                    info.objectForKey(&NSString::from_str("WKJavaScriptExceptionMessage"))
                        .and_then(|message| message.downcast::<NSString>().ok())
                        .is_some_and(|message| message.to_string().contains("SyntaxError"))
                });
                if is_syntax {
                    // Statements: they run as they are.
                    let again = again.clone();
                    let handler = RcBlock::new(move |result: *mut AnyObject, error: *mut NSError| {
                        if let Some(done) = again.borrow_mut().take() {
                            done(eval_outcome(result, error));
                        }
                    });
                    unsafe {
                        view.callAsyncJavaScript_arguments_inFrame_inContentWorld_completionHandler(
                            &NSString::from_str(&raw),
                            None,
                            None,
                            &WKContentWorld::pageWorld(MainThreadMarker::from(&*view)),
                            Some(&handler),
                        )
                    };
                    return;
                }
                if let Some(done) = done.borrow_mut().take() {
                    done(eval_outcome(result, error));
                }
            });
            unsafe {
                self.view.callAsyncJavaScript_arguments_inFrame_inContentWorld_completionHandler(
                    &NSString::from_str(&body),
                    None,
                    None,
                    &WKContentWorld::pageWorld(mtm),
                    Some(&handler),
                )
            };
            return;
        }
        let described = format!("window.__sailDescribe ? __sailDescribe(({code}\n)) : String(({code}\n))");
        self.devtools_eval_raw(&described, code, done);
    }

    /// The cookies of this page's store whose domain matches `host`.
    pub fn cookies(&self, host: &str, done: impl FnOnce(Vec<crate::Cookie>) + 'static) {
        let host = host.trim_start_matches("www.").to_string();
        let done = RefCell::new(Some(done));
        let handler = RcBlock::new(move |cookies: NonNull<NSArray<NSHTTPCookie>>| {
            let Some(done) = done.borrow_mut().take() else { return };
            let cookies = unsafe { cookies.as_ref() };
            let list = cookies
                .iter()
                .filter_map(|cookie| {
                    let domain = unsafe { cookie.domain() }.to_string();
                    let bare = domain.trim_start_matches('.');
                    let matches = host == bare || host.ends_with(&format!(".{bare}")) || bare.ends_with(&format!(".{host}"));
                    matches.then(|| crate::Cookie {
                        name: unsafe { cookie.name() }.to_string(),
                        value: unsafe { cookie.value() }.to_string(),
                        domain,
                        path: unsafe { cookie.path() }.to_string(),
                        expires: unsafe { cookie.expiresDate() }.map(|date| date.timeIntervalSince1970()),
                        secure: unsafe { cookie.isSecure() },
                        http_only: unsafe { cookie.isHTTPOnly() },
                    })
                })
                .collect();
            done(list);
        });
        unsafe {
            let store = self.view.configuration().websiteDataStore().httpCookieStore();
            store.getAllCookies(&handler);
        }
    }

    /// Gives WebKit's inspector of this page Sail's look: a style sheet
    /// laid over its own, the midnight one while Sail is `dark`. False
    /// while the inspector is not there (or WebKit does not say where its
    /// view is).
    pub fn style_inspector(&self, dark: bool) -> bool {
        let css = if dark {
            concat!(include_str!("inspector-dark.css"), include_str!("inspector.css"))
        } else {
            include_str!("inspector.css")
        };
        let inspector: *mut AnyObject = unsafe { msg_send![&*self.view, _inspector] };
        let Some(inspector) = (unsafe { inspector.as_ref() }) else { return false };
        let can_tell: bool = unsafe { msg_send![inspector, respondsToSelector: sel!(inspectorWebView)] };
        if !can_tell {
            return false;
        }
        let view: *mut WKWebView = unsafe { msg_send![inspector, inspectorWebView] };
        let Some(view) = (unsafe { view.as_ref() }) else { return false };
        let css = serde_json::to_string(css).unwrap_or_default();
        let script = format!(
            "(()=>{{let s=document.getElementById('sail-theme');if(!s){{s=document.createElement('style');\
             s.id='sail-theme';(document.head||document.documentElement).appendChild(s);}}s.textContent={css};}})();"
        );
        unsafe { view.evaluateJavaScript_completionHandler(&NSString::from_str(&script), None) };
        true
    }

    /// ⌘⇧R: the page again, without what is cached.
    pub fn reload_from_origin(&self) {
        unsafe { self.view.reloadFromOrigin() };
    }

    /// How much of the page has loaded, from 0 to 1.
    pub fn progress(&self) -> f64 {
        unsafe { self.view.estimatedProgress() }
    }

    /// Whether the page films or listens now.
    pub fn capturing(&self) -> (bool, bool) {
        let active = |state: WKMediaCaptureState| state == WKMediaCaptureState::Active;
        unsafe { (active(self.view.cameraCaptureState()), active(self.view.microphoneCaptureState())) }
    }

    /// Turns the page's camera and microphone off.
    pub fn stop_capture(&self) {
        unsafe {
            self.view.setCameraCaptureState_completionHandler(WKMediaCaptureState::None, None);
            self.view.setMicrophoneCaptureState_completionHandler(WKMediaCaptureState::None, None);
        }
    }

    /// Silences the page, or gives it its sound back, through WebKit's
    /// private switch where this WebKit has it.
    pub fn set_muted(&self, muted: bool) {
        let available: bool = unsafe { msg_send![&*self.view, respondsToSelector: sel!(_setPageMuted:)] };
        if available {
            // `_WKMediaAudioMuted`.
            let state: NSUInteger = if muted { 1 } else { 0 };
            let _: () = unsafe { msg_send![&*self.view, _setPageMuted: state] };
        }
    }

    /// The color the site gives itself (`<meta name="theme-color">`), as
    /// red, green, blue and alpha from 0 to 1.
    pub fn theme_color(&self) -> Option<[f32; 4]> {
        let color = unsafe { self.view.themeColor() }?;
        let color = unsafe { color.colorUsingColorSpace(&objc2_app_kit::NSColorSpace::sRGBColorSpace()) }?;
        Some([
            color.redComponent() as f32,
            color.greenComponent() as f32,
            color.blueComponent() as f32,
            color.alphaComponent() as f32,
        ])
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

    /// The blocking for the page's site: the rule lists, and the scripts
    /// that block what rules cannot (YouTube's ads), on or off. The scripts
    /// change from the next document on.
    pub fn set_blocking(&self, lists: &[crate::RuleList], scriptlets: bool) {
        self.set_rule_lists(lists);
        if self.scriptlets.replace(scriptlets) != scriptlets
            && let Some(mtm) = MainThreadMarker::new()
        {
            unsafe { self.content.removeAllUserScripts() };
            add_user_scripts(&self.content, &self.world, scriptlets, mtm);
            self.add_claude_console(mtm);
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
    /// The page itself is tried first, then the embedded frame playing the
    /// watched video, if any.
    pub fn set_picture_in_picture(&self, on: bool) {
        let tab = self.tab;
        let sink = self.delegate.ivars().sink.clone();
        let script = NSString::from_str(&scripts::picture_in_picture(on));
        let frame = self.delegate.ivars().watched_frame.borrow().clone();
        let (view, world, retry) = (self.view.clone(), self.world.clone(), script.clone());
        let report = move |moved: bool| sink(WebEvent::PipResult { tab, on, done: moved });
        let report = Rc::new(report);
        let in_frame = report.clone();
        let done = RcBlock::new(move |result: *mut AnyObject, _error: *mut NSError| {
            if moved_a_video(result) {
                return report(true);
            }
            let Some(frame) = &frame else { return report(false) };
            let in_frame = in_frame.clone();
            let framed = RcBlock::new(move |result: *mut AnyObject, _error: *mut NSError| {
                in_frame(moved_a_video(result));
            });
            unsafe {
                view.evaluateJavaScript_inFrame_inContentWorld_completionHandler(
                    &retry,
                    Some(frame),
                    &world,
                    Some(&framed),
                );
            }
        });
        unsafe {
            self.view
                .evaluateJavaScript_inFrame_inContentWorld_completionHandler(
                    &script,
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
            if self.floating.get() {
                crate::floating::close(&self.view);
            }
            self.view.removeFromSuperview();
            self.frame_view.removeFromSuperview();
        }
    }
}

/// Whether a picture-in-picture script answered that a video moved.
fn moved_a_video(result: *mut AnyObject) -> bool {
    // SAFETY: WebKit passes the script's result or null.
    unsafe { result.as_ref() }
        .and_then(|result| result.downcast_ref::<NSNumber>())
        .is_some_and(|number| number.as_bool())
}

/// One of Sail's scripts, posting to its message handler in Sail's world.
fn bound(script: &str) -> String {
    scripts::bind(script, "window.webkit.messageHandlers.sail.postMessage")
}

/// The developer tools' script, posting to their handler while it exists.
fn devtools_script() -> String {
    scripts::bind_devtools("window.webkit?.messageHandlers?.sailDevtools?.postMessage")
}

/// Sail's script in every frame, in its own world; with `scriptlets`, the
/// ones that block ads in the page's world too.
fn add_user_scripts(
    content: &WKUserContentController,
    world: &WKContentWorld,
    scriptlets: bool,
    mtm: MainThreadMarker,
) {
    unsafe {
        let page = WKUserScript::initWithSource_injectionTime_forMainFrameOnly_inContentWorld(
            WKUserScript::alloc(mtm),
            &NSString::from_str(&bound(scripts::PAGE)),
            WKUserScriptInjectionTime::AtDocumentStart,
            false,
            world,
        );
        content.addUserScript(&page);
        let redirect = WKUserScript::initWithSource_injectionTime_forMainFrameOnly_inContentWorld(
            WKUserScript::alloc(mtm),
            &NSString::from_str(scripts::PIP_REDIRECT),
            WKUserScriptInjectionTime::AtDocumentStart,
            false,
            &WKContentWorld::pageWorld(mtm),
        );
        content.addUserScript(&redirect);
        let hide = WKUserScript::initWithSource_injectionTime_forMainFrameOnly_inContentWorld(
            WKUserScript::alloc(mtm),
            &NSString::from_str(&bound(scripts::GENERIC_HIDE)),
            WKUserScriptInjectionTime::AtDocumentStart,
            true,
            world,
        );
        content.addUserScript(&hide);
        let store = WKUserScript::initWithSource_injectionTime_forMainFrameOnly_inContentWorld(
            WKUserScript::alloc(mtm),
            &NSString::from_str(&bound(&scripts::store_button())),
            WKUserScriptInjectionTime::AtDocumentEnd,
            true,
            world,
        );
        content.addUserScript(&store);
        let logins = WKUserScript::initWithSource_injectionTime_forMainFrameOnly_inContentWorld(
            WKUserScript::alloc(mtm),
            &NSString::from_str(&bound(scripts::LOGINS)),
            WKUserScriptInjectionTime::AtDocumentEnd,
            true,
            world,
        );
        content.addUserScript(&logins);
        if scriptlets {
            let youtube = WKUserScript::initWithSource_injectionTime_forMainFrameOnly_inContentWorld(
                WKUserScript::alloc(mtm),
                &NSString::from_str(scripts::YOUTUBE_ADS),
                WKUserScriptInjectionTime::AtDocumentStart,
                true,
                &WKContentWorld::pageWorld(mtm),
            );
            content.addUserScript(&youtube);
            let twitch = WKUserScript::initWithSource_injectionTime_forMainFrameOnly_inContentWorld(
                WKUserScript::alloc(mtm),
                &NSString::from_str(scripts::TWITCH_ADS),
                WKUserScriptInjectionTime::AtDocumentStart,
                false,
                &WKContentWorld::pageWorld(mtm),
            );
            content.addUserScript(&twitch);
        }
    }
}

// MARK: Developer tools, natively

#[link(name = "Security", kind = "framework")]
unsafe extern "C" {
    fn SecTrustCopyCertificateChain(trust: *const c_void) -> *const c_void;
    fn SecTrustEvaluateWithError(trust: *const c_void, error: *mut *const c_void) -> bool;
    fn SecCertificateCopySubjectSummary(certificate: *const c_void) -> *const c_void;
    fn SecCertificateCopyNotValidAfterDate(certificate: *const c_void) -> *const c_void;
    fn SecCertificateCopyNotValidBeforeDate(certificate: *const c_void) -> *const c_void;
}

#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    fn CFRelease(object: *const c_void);
    fn CFArrayGetCount(array: *const c_void) -> isize;
    fn CFArrayGetValueAtIndex(array: *const c_void, index: isize) -> *const c_void;
    fn CFDateGetAbsoluteTime(date: *const c_void) -> f64;
}

/// Seconds between 1970 and 2001, where Core Foundation counts from.
const SINCE_2001: f64 = 978_307_200.;

/// A CFString as text, released after.
unsafe fn cf_text(string: *const c_void) -> String {
    if string.is_null() {
        return String::new();
    }
    // SAFETY: CFString is toll-free bridged with NSString.
    let text = unsafe { &*(string as *const NSString) }.to_string();
    unsafe { CFRelease(string) };
    text
}

/// A CFDate as seconds since 1970, released after.
unsafe fn cf_date(date: *const c_void) -> Option<f64> {
    if date.is_null() {
        return None;
    }
    let seconds = unsafe { CFDateGetAbsoluteTime(date) } + SINCE_2001;
    unsafe { CFRelease(date) };
    Some(seconds)
}

impl WebView {
    /// The connection of the page in view, for the tools' security pane.
    pub fn security(&self) -> crate::Security {
        let mut security = crate::Security {
            only_secure: unsafe { self.view.hasOnlySecureContent() },
            ..Default::default()
        };
        let trust: *const SecTrust = unsafe { msg_send![&*self.view, serverTrust] };
        let trust = trust.cast::<c_void>();
        if trust.is_null() {
            return security;
        }
        unsafe {
            security.trusted = SecTrustEvaluateWithError(trust, std::ptr::null_mut());
            let chain = SecTrustCopyCertificateChain(trust);
            if !chain.is_null() {
                for index in 0..CFArrayGetCount(chain) {
                    let certificate = CFArrayGetValueAtIndex(chain, index);
                    security.chain.push(crate::Certificate {
                        subject: cf_text(SecCertificateCopySubjectSummary(certificate)),
                        valid_from: cf_date(SecCertificateCopyNotValidBeforeDate(certificate)),
                        valid_until: cf_date(SecCertificateCopyNotValidAfterDate(certificate)),
                    });
                }
                CFRelease(chain);
            }
        }
        security
    }

    /// Deletes a cookie of this page's store, then calls `done`.
    pub fn delete_cookie(&self, name: &str, domain: &str, path: &str, done: impl FnOnce() + 'static) {
        let (name, domain, path) = (name.to_string(), domain.to_string(), path.to_string());
        let store = unsafe { self.view.configuration().websiteDataStore().httpCookieStore() };
        let store_again = store.clone();
        let done = Rc::new(RefCell::new(Some(done)));
        let handler = RcBlock::new(move |cookies: NonNull<NSArray<NSHTTPCookie>>| {
            let cookies = unsafe { cookies.as_ref() };
            let found = cookies.iter().find(|cookie| unsafe {
                cookie.name().to_string() == name && cookie.domain().to_string() == domain && cookie.path().to_string() == path
            });
            let done = done.clone();
            let finished = RcBlock::new(move || {
                if let Some(done) = done.borrow_mut().take() {
                    done();
                }
            });
            match found {
                Some(cookie) => unsafe { store_again.deleteCookie_completionHandler(&cookie, Some(&finished)) },
                None => finished.call(()),
            }
        });
        unsafe { store.getAllCookies(&handler) };
    }

    /// The page drawn smaller or larger without changing its layout width
    /// by hand: the tools' device view lays it out at a phone's width.
    pub fn set_magnification(&self, magnification: f64) {
        unsafe {
            if (self.view.magnification() - magnification).abs() > 0.001 {
                self.view.setMagnification(magnification);
            }
        }
    }

    /// The page laid out at its view's size divided by `scale`, and drawn
    /// that much smaller: the tools' device view shows a desktop's width
    /// in less room. WebKit's private `_viewScale`, with the layout size
    /// computed from it (`_WKLayoutModeDynamicSizeComputedFromViewScale`),
    /// as Safari's responsive design mode; the magnification only zooms
    /// the drawing, the layout stays the view's.
    pub fn set_view_scale(&self, scale: f64) {
        let scale = scale.clamp(0.05, 1.);
        let can_scale: bool = unsafe { msg_send![&*self.view, respondsToSelector: sel!(_setViewScale:)] };
        let can_lay_out: bool = unsafe { msg_send![&*self.view, respondsToSelector: sel!(_setLayoutMode:)] };
        if !can_scale || !can_lay_out {
            self.set_magnification(scale);
            return;
        }
        let current: f64 = unsafe { msg_send![&*self.view, _viewScale] };
        if (current - scale).abs() < 0.0005 {
            return;
        }
        // 0: the view's size; 2: computed from the view scale.
        let mode: isize = if (scale - 1.).abs() < 0.0005 { 0 } else { 2 };
        unsafe {
            let _: () = msg_send![&*self.view, _setLayoutMode: mode];
            let _: () = msg_send![&*self.view, _setViewScale: scale];
        }
    }

    /// What the page is told the browser is; `None` for Sail's own.
    pub fn set_user_agent(&self, agent: Option<&str>) {
        unsafe { self.view.setCustomUserAgent(agent.map(NSString::from_str).as_deref()) };
    }

    /// The page in the dark or the light appearance, or as Sail is.
    pub fn set_page_appearance(&self, dark: Option<bool>) {
        use objc2_app_kit::{NSAppearance, NSAppearanceCustomization, NSAppearanceNameAqua, NSAppearanceNameDarkAqua};
        let appearance = dark.and_then(|dark| {
            NSAppearance::appearanceNamed(unsafe { if dark { NSAppearanceNameDarkAqua } else { NSAppearanceNameAqua } })
        });
        self.view.setAppearance(appearance.as_deref());
    }

    /// The page drawn for another medium (`print`), or for the screen.
    pub fn set_media_type(&self, media: Option<&str>) {
        let media = media.map(NSString::from_str);
        unsafe { self.view.setMediaType(media.as_deref()) };
    }
}

/// Reads an address's text outside the page, where the page may not
/// (another site that does not allow it). `done` is called on another
/// thread.
pub fn fetch_text(address: &str, done: impl FnOnce(Result<String, String>) + Send + 'static) {
    let Some(url) = (unsafe { NSURL::URLWithString(&NSString::from_str(address)) }) else {
        done(Err("indirizzo non valido".into()));
        return;
    };
    let done = std::sync::Mutex::new(Some(done));
    let handler = RcBlock::new(move |data: *mut NSData, _response: *mut NSURLResponse, error: *mut NSError| {
        let Some(done) = done.lock().ok().and_then(|mut done| done.take()) else { return };
        if let Some(error) = unsafe { error.as_ref() } {
            done(Err(crate::error_text(error)));
            return;
        }
        let bytes = unsafe { data.as_ref() }.map(|data| data.to_vec()).unwrap_or_default();
        done(Ok(String::from_utf8_lossy(&bytes).into_owned()));
    });
    unsafe {
        let task = objc2_foundation::NSURLSession::sharedSession().dataTaskWithURL_completionHandler(&url, &handler);
        task.resume();
    }
}

/// When a resource-load step happened, in seconds since 1970.
fn load_time(info: &AnyObject) -> f64 {
    let date: Option<Retained<objc2_foundation::NSDate>> = unsafe { msg_send![info, eventTimestamp] };
    date.map(|date| date.timeIntervalSince1970()).unwrap_or_default()
}

/// A string dictionary as pairs, sorted by name.
fn string_pairs(fields: &NSDictionary<NSString, NSString>) -> Vec<(String, String)> {
    let (keys, values) = fields.to_vecs();
    let mut pairs: Vec<(String, String)> = keys.iter().zip(values.iter()).map(|(key, value)| (key.to_string(), value.to_string())).collect();
    pairs.sort_by_key(|pair| pair.0.to_lowercase());
    pairs
}

/// The status and headers of an HTTP response (none for other kinds).
fn http_parts(response: &NSURLResponse) -> (u16, Vec<(String, String)>) {
    let Some(http) = response.downcast_ref::<NSHTTPURLResponse>() else { return (0, Vec::new()) };
    let status = unsafe { http.statusCode() } as u16;
    let fields = unsafe { http.allHeaderFields() };
    let (keys, values) = fields.to_vecs();
    let mut headers: Vec<(String, String)> = keys
        .iter()
        .zip(values.iter())
        .filter_map(|(key, value)| Some((key.downcast_ref::<NSString>()?.to_string(), value.downcast_ref::<NSString>()?.to_string())))
        .collect();
    headers.sort_by_key(|pair| pair.0.to_lowercase());
    (status, headers)
}

/// Reads an address's bytes outside the page, with its MIME type. `done`
/// is called on another thread.
pub fn fetch_bytes(address: &str, done: impl FnOnce(Result<(Vec<u8>, String), String>) + Send + 'static) {
    let Some(url) = (unsafe { NSURL::URLWithString(&NSString::from_str(address)) }) else {
        done(Err("indirizzo non valido".into()));
        return;
    };
    let done = std::sync::Mutex::new(Some(done));
    let handler = RcBlock::new(move |data: *mut NSData, response: *mut NSURLResponse, error: *mut NSError| {
        let Some(done) = done.lock().ok().and_then(|mut done| done.take()) else { return };
        if let Some(error) = unsafe { error.as_ref() } {
            done(Err(crate::error_text(error)));
            return;
        }
        let mime = unsafe { response.as_ref() }.and_then(|response| unsafe { response.MIMEType() }).map(|mime| mime.to_string()).unwrap_or_default();
        let bytes = unsafe { data.as_ref() }.map(|data| data.to_vec()).unwrap_or_default();
        done(Ok((bytes, mime)));
    });
    unsafe {
        let task = objc2_foundation::NSURLSession::sharedSession().dataTaskWithURL_completionHandler(&url, &handler);
        task.resume();
    }
}

/// The handler Sail's developer tools listen on, in the page's world.
const DEVTOOLS_HANDLER: &str = "sailDevtools";

/// What JavaScript gave back, as text: a string as it is, anything else
/// as Foundation describes it.
/// An image as JPEG, with its size in pixels.
fn jpeg(image: &objc2_app_kit::NSImage) -> Option<(Vec<u8>, usize, usize)> {
    let tiff = image.TIFFRepresentation()?;
    let bitmap = objc2_app_kit::NSBitmapImageRep::imageRepWithData(&tiff)?;
    let (width, height) = (bitmap.pixelsWide(), bitmap.pixelsHigh());
    let key = NSString::from_str("NSImageCompressionFactor");
    let quality = NSNumber::new_f64(0.8);
    let properties = NSDictionary::<NSString, AnyObject>::from_slices(&[&*key], &[&*quality as &AnyObject]);
    let data = unsafe { bitmap.representationUsingType_properties(objc2_app_kit::NSBitmapImageFileType::JPEG, &properties) }?;
    Some((data.to_vec(), width.max(0) as usize, height.max(0) as usize))
}

/// As `eval_outcome`, with the page's own exception message when it threw.
fn eval_outcome_described(result: *mut AnyObject, error: *mut NSError) -> Result<String, String> {
    if let Some(error) = unsafe { error.as_ref() } {
        let info = unsafe { error.userInfo() };
        let message = info
            .objectForKey(&NSString::from_str("WKJavaScriptExceptionMessage"))
            .and_then(|message| message.downcast::<NSString>().ok())
            .map(|message| message.to_string());
        return Err(message.unwrap_or_else(|| crate::error_text(error)));
    }
    eval_outcome(result, std::ptr::null_mut())
}

fn eval_outcome(result: *mut AnyObject, error: *mut NSError) -> Result<String, String> {
    if let Some(error) = unsafe { error.as_ref() } {
        return Err(crate::error_text(error));
    }
    let Some(result) = (unsafe { result.as_ref() }) else { return Ok("undefined".into()) };
    if let Some(text) = result.downcast_ref::<NSString>() {
        return Ok(text.to_string());
    }
    let description: Retained<NSString> = unsafe { msg_send![result, description] };
    Ok(description.to_string())
}

thread_local! {
    /// The stores of private windows, by name, which keep nothing on disk.
    static PRIVATE_STORES: RefCell<HashMap<String, Retained<WKWebsiteDataStore>>> = RefCell::default();
}

/// The WebKit profile with this identifier, a UUID; `private:<name>` is a
/// private window's store, in memory only, shared by its tabs.
pub(crate) fn data_store(profile: &str, mtm: MainThreadMarker) -> Option<Retained<WKWebsiteDataStore>> {
    if profile.starts_with("private:") {
        let store = PRIVATE_STORES.with(|stores| {
            stores
                .borrow_mut()
                .entry(profile.to_string())
                .or_insert_with(|| unsafe { WKWebsiteDataStore::nonPersistentDataStore(mtm) })
                .clone()
        });
        return Some(store);
    }
    let uuid = NSUUID::from_string(&NSString::from_str(profile))?;
    Some(unsafe { WKWebsiteDataStore::dataStoreForIdentifier(&uuid, mtm) })
}

/// Lets a private window's store go once the window closed.
pub fn forget_private_store(profile: &str) {
    PRIVATE_STORES.with(|stores| stores.borrow_mut().remove(profile));
    crate::downloads::forget_resumer(profile);
}

/// A new profile identifier.
pub fn new_profile_id() -> String {
    NSUUID::new().UUIDString().to_string().to_lowercase()
}

/// Keeps macOS from saving and reopening the window itself: Sail reopens
/// its own session, and after a crash macOS would otherwise ask whether to
/// reopen windows Sail is about to restore anyway.
pub fn opt_out_of_restoration(host: NonNull<c_void>) {
    // SAFETY: the caller passes the window's live NSView.
    let host = unsafe { host.cast::<NSView>().as_ref() };
    if let Some(window) = unsafe { host.window() } {
        unsafe { window.setRestorable(false) };
    }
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

/// Shows Sail's own cursor again wherever no page is under the mouse.
///
/// A page sets its cursor straight on the screen, and its last change can
/// arrive after the mouse has left it. GPUI only rebuilds the cursor when
/// the cursor it chose changes. Over a button it chose before, the page's
/// arrow would stay. Rebuilding the window's cursor rectangles puts GPUI's
/// cursor back.
pub fn refresh_cursor(host: NonNull<c_void>) {
    // SAFETY: the caller passes the window's live NSView.
    let host = unsafe { host.cast::<NSView>().as_ref() };
    let Some(window) = (unsafe { host.window() }) else { return };
    let point = unsafe { host.convertPoint_fromView(window.mouseLocationOutsideOfEventStream(), None) };
    let over_page = page_frames(host).into_iter().any(|frame| contains(frame, point));
    if !over_page {
        unsafe { window.invalidateCursorRectsForView(host) };
    }
}

/// The pages shown in the window's view that take their own clicks (not
/// the docked video, which is part of the sidebar), where they stand.
fn page_frames(host: &NSView) -> Vec<NSRect> {
    unsafe { host.subviews() }
        .iter()
        .filter(|view| view.isKindOfClass(PageFrame::class()) && !view.isHidden())
        .filter(|view| {
            // SAFETY: the class was just checked.
            let frame = unsafe { &*(Retained::as_ptr(view).cast::<PageFrame>()) };
            !frame.ivars().passthrough.get()
        })
        .map(|view| view.frame())
        .collect()
}

/// Tells AppKit the pages moved, so the cursor rectangles follow them.
fn pages_moved(host: &NSView) {
    if let Some(window) = unsafe { host.window() } {
        unsafe { window.invalidateCursorRectsForView(host) };
    }
}

/// AppKit's `addCursorRect:cursor:` of `NSView`, kept by
/// `keep_cursor_rects_off_pages`.
static NSVIEW_ADD_CURSOR_RECT: std::sync::OnceLock<usize> = std::sync::OnceLock::new();

/// GPUI lays a single cursor rectangle over its whole view, pages included.
/// AppKit then keeps GPUI's arrow over the pages, and WebKit's own cursor
/// (the hand over a link, the I-beam over text) never shows. Sail adds
/// GPUI's view its own `addCursorRect:cursor:`, which leaves the pages
/// out, so over a page WebKit decides.
fn keep_cursor_rects_off_pages() {
    NSVIEW_ADD_CURSOR_RECT.get_or_init(|| {
        let selector = sel!(addCursorRect:cursor:);
        let Some(gpui_view) = AnyClass::get(c"GPUIView") else { return 0 };
        let Some(method) = NSView::class().instance_method(selector) else { return 0 };
        let original = method.implementation() as usize;
        unsafe {
            let types = objc2::ffi::method_getTypeEncoding(method);
            let ours: unsafe extern "C-unwind" fn(&NSView, Sel, NSRect, *mut AnyObject) = add_cursor_rect;
            objc2::ffi::class_addMethod(
                (gpui_view as *const AnyClass).cast_mut(),
                selector,
                std::mem::transmute::<unsafe extern "C-unwind" fn(&NSView, Sel, NSRect, *mut AnyObject), objc2::runtime::Imp>(ours),
                types,
            );
        }
        original
    });
}

unsafe extern "C-unwind" fn add_cursor_rect(this: &NSView, selector: Sel, rect: NSRect, cursor: *mut AnyObject) {
    let Some(&original) = NSVIEW_ADD_CURSOR_RECT.get().filter(|original| **original != 0) else { return };
    // SAFETY: the address is NSView's own implementation of this selector.
    let original: unsafe extern "C-unwind" fn(&NSView, Sel, NSRect, *mut AnyObject) =
        unsafe { std::mem::transmute(original) };
    let corners = |rect: NSRect| [rect.origin.x, rect.origin.y, rect.size.width, rect.size.height];
    let holes: Vec<[f64; 4]> = page_frames(this).into_iter().map(corners).collect();
    for [x, y, width, height] in sail_core::rects::subtract(corners(rect), &holes) {
        let piece = NSRect::new(NSPoint::new(x, y), NSSize::new(width, height));
        unsafe { original(this, selector, piece, cursor) };
    }
}

fn contains(rect: NSRect, point: NSPoint) -> bool {
    point.x >= rect.origin.x
        && point.x < rect.origin.x + rect.size.width
        && point.y >= rect.origin.y
        && point.y < rect.origin.y + rect.size.height
}

/// The settings every page gets. Picture-in-picture and the inspector are
/// private switches on macOS, set through key-value coding only where this
/// WebKit still has them: a missing key would throw.
fn configure(preferences: &WKPreferences) {
    // Picture-in-picture is Sail's own (`floating`): the system's is off,
    // and the pages' buttons ask for Sail's (`scripts::PIP_REDIRECT`).
    set_private_preference(preferences, "allowsPictureInPictureMediaPlayback", false);
    set_private_preference(preferences, "developerExtrasEnabled", true);
    let element_fullscreen = sel!(setElementFullscreenEnabled:);
    let available: bool = unsafe { msg_send![preferences, respondsToSelector: element_fullscreen] };
    if available {
        let _: () = unsafe { msg_send![preferences, setElementFullscreenEnabled: true] };
    }
}

fn set_private_preference(preferences: &WKPreferences, key: &str, on: bool) {
    let mut chars = key.chars();
    let Some(first) = chars.next() else { return };
    let setter = format!("_set{}{}:", first.to_ascii_uppercase(), chars.as_str());
    let Ok(setter) = CString::new(setter) else { return };
    let setter = Sel::register(&setter);
    let available: bool = unsafe { msg_send![preferences, respondsToSelector: setter] };
    if !available {
        return;
    }
    let value = NSNumber::new_bool(on);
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
