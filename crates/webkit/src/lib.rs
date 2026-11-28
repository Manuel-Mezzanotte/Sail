//! Sail's web pages on macOS: one `WKWebView` per tab, placed inside the
//! window that GPUI draws, and the events Sail needs back from it.
//!
//! WebKit draws and runs the pages; this crate only creates the views,
//! moves them, and passes along what they report.

#[cfg(target_os = "macos")]
pub mod dialogs;
#[cfg(target_os = "macos")]
mod downloads;
#[cfg(target_os = "macos")]
pub mod extensions;
#[cfg(target_os = "macos")]
pub mod hotkey;
#[cfg(target_os = "macos")]
mod mac;
#[cfg(target_os = "macos")]
pub mod overlays;
#[cfg(target_os = "macos")]
pub mod processes;
#[cfg(target_os = "macos")]
mod rules;
mod scripts;

/// An error's words. WebKit hands its own errors (`WKNSError`), which
/// answer NSError's methods by forwarding: objc2 checks the method in debug
/// builds and cannot see it, and stops the program. CoreFoundation's bridge
/// reads them all; every error is read this way.
pub(crate) fn error_text(error: &objc2_foundation::NSError) -> String {
    unsafe extern "C" {
        fn CFErrorCopyDescription(error: *const std::ffi::c_void) -> *mut objc2_foundation::NSString;
    }
    // SAFETY: an NSError is a CFError; the call returns a string the
    // caller owns (the Copy rule).
    let text = unsafe { CFErrorCopyDescription(std::ptr::from_ref(error).cast()) };
    unsafe { objc2::rc::Retained::from_raw(text) }.map(|text| text.to_string()).unwrap_or_default()
}
#[cfg(target_os = "macos")]
pub mod system;

#[cfg(target_os = "macos")]
pub use downloads::{Download, downloads_dir, set_ask_where, set_download_folder};
#[cfg(target_os = "macos")]
pub use mac::{
    NewPage, WebView, focus_host, forget_private_store, new_profile_id, opt_out_of_restoration, refresh_cursor,
    fetch_bytes, fetch_text, set_focus, set_navigation_options,
};
#[cfg(target_os = "macos")]
pub use rules::{RuleList, compile_rules, look_up_rules, remove_rules};

use std::cell::RefCell;
use std::fmt;
use std::rc::Rc;

use sail_core::sites::Permission;
use sail_core::{MediaState, TabId};

/// Something a page did that Sail shows or acts on. Events arrive on the
/// main thread, from WebKit's callbacks.
#[derive(Debug, Clone, PartialEq)]
pub enum WebEvent {
    /// The title, the address, loading or the history changed: read them
    /// again from the view.
    Changed(TabId),
    /// The page's videos started, stopped or moved to picture-in-picture.
    Media(TabId, MediaState),
    /// A picture-in-picture request finished: `on` is what was asked, `done`
    /// whether a video actually moved.
    PipResult { tab: TabId, on: bool, done: bool },
    /// The picture-in-picture window's button that brings the video back to
    /// its page.
    PipReturn(TabId),
    /// A link clicked with ⌥: a glance at it over the page.
    Peek(String),
    /// «Installa in Sail» on the Chrome Web Store, with the extension's id.
    InstallExtension(String),
    /// A login form of `host` was sent with this name and password.
    LoginSent { tab: TabId, host: String, user: String, password: Secret },
    /// A login field of `host` took the keyboard, at this rectangle of the
    /// page (x, y, width, height in points).
    LoginField { tab: TabId, host: String, rect: [f64; 4] },
    /// A link asked for a new tab or window, or was clicked with ⌘.
    OpenTab { url: String, background: bool },
    /// The user clicked inside the page, so the page has the keyboard now.
    PageFocused(TabId),
    /// The page's best icon, to show on its tab.
    Icon(TabId, String),
    /// The adblock stopped one of the page's requests, to this site, at
    /// this address.
    Blocked { tab: TabId, host: String, url: String },
    /// A batch from Sail's developer tools in the page, as JSON.
    Devtools(TabId, String),
    /// The pointer moved onto a link (its address) or off every link.
    Hover(TabId, Option<String>),
    /// «Inspect Element» in the right-click menu, at this point of the
    /// page (CSS pixels): Sail's tools open on that element.
    Inspect { tab: TabId, x: f64, y: f64 },
    /// What WebKit tells Sail's tools of one of the page's requests.
    Resource(TabId, ResourceEvent),
    /// WebKit's inspector opened on this tab's page.
    InspectorOpened(TabId),
    /// A link or a response of this tab became a download.
    #[cfg(target_os = "macos")]
    DownloadStarted { tab: TabId, download: Download },
    /// The download's file was chosen.
    DownloadNamed { id: u64, path: std::path::PathBuf },
    DownloadFinished(u64),
    /// It stopped; with what WebKit needs to go on, when it can.
    DownloadFailed { id: u64, resume: Option<Vec<u8>> },
    /// A paused download started again.
    #[cfg(target_os = "macos")]
    DownloadResumed(Download),
    /// The page shows one of its sheets (an alert, a file to choose, a name
    /// and password): its tab should be the one in view.
    Attention(TabId),
    /// A page opened another (`window.open`, `target="_blank"`) that stays
    /// tied to it, so a sign-in window can answer its opener. WebKit already
    /// made the view and loads `url` in it.
    #[cfg(target_os = "macos")]
    NewPage { opener: TabId, page: NewPage, url: String },
    /// A page asks to use the camera, the microphone or the location.
    Permission(PermissionRequest),
    /// A page that another opened closed itself (`window.close()`).
    CloseRequested(TabId),
    /// The page's process ended: WebKit shows nothing until it reloads.
    Crashed(TabId),
    /// An extension asks something of the window or of one of its tabs.
    #[cfg(target_os = "macos")]
    Extension(extensions::Asked),
}

/// A page waiting to know whether it may use something. Dropping it
/// unanswered refuses.
#[derive(Clone)]
pub struct PermissionRequest {
    pub tab: TabId,
    /// The asking site, its host without `www.`.
    pub site: String,
    pub permission: Permission,
    reply: Rc<RefCell<Reply>>,
}

struct Reply(Option<Box<dyn FnOnce(bool)>>);

impl Drop for Reply {
    fn drop(&mut self) {
        if let Some(reply) = self.0.take() {
            reply(false);
        }
    }
}

impl PermissionRequest {
    pub fn new(
        tab: TabId,
        site: String,
        permission: Permission,
        reply: impl FnOnce(bool) + 'static,
    ) -> Self {
        Self {
            tab,
            site,
            permission,
            reply: Rc::new(RefCell::new(Reply(Some(Box::new(reply))))),
        }
    }

    /// Answers the page; only the first answer counts.
    pub fn answer(&self, allowed: bool) {
        let reply = self.reply.borrow_mut().0.take();
        if let Some(reply) = reply {
            reply(allowed);
        }
    }
}

impl fmt::Debug for PermissionRequest {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("PermissionRequest")
            .field("tab", &self.tab)
            .field("site", &self.site)
            .field("permission", &self.permission)
            .finish()
    }
}

impl PartialEq for PermissionRequest {
    fn eq(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.reply, &other.reply)
    }
}

/// Where a view sends its events.
pub type Sink = std::rc::Rc<dyn Fn(WebEvent)>;

/// Parses what the page script posts: `icon <url>`, `hover [<url>]` or
/// `focus`. `media` messages come from every frame and are added up by the
/// view's delegate first (see [`parse_media`]).
pub fn parse_message(tab: TabId, body: &str) -> Option<WebEvent> {
    let (kind, rest) = body.split_once(' ').unwrap_or((body, ""));
    match kind {
        "focus" => Some(WebEvent::PageFocused(tab)),
        "icon" if !rest.is_empty() => Some(WebEvent::Icon(tab, rest.to_string())),
        "hover" => Some(WebEvent::Hover(tab, (!rest.is_empty()).then(|| rest.to_string()))),
        "install" if rest.len() == 32 => Some(WebEvent::InstallExtension(rest.to_string())),
        _ => None,
    }
}

/// A password, which never shows in logs.
#[derive(Clone, PartialEq)]
pub struct Secret(pub String);

impl fmt::Debug for Secret {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("«nascosta»")
    }
}

/// The page's `login <user>\t<password>` and `login-field x y w h`, for
/// `host`.
pub fn parse_login(tab: TabId, host: &str, body: &str) -> Option<WebEvent> {
    if host.is_empty() {
        return None;
    }
    if let Some(rest) = body.strip_prefix("login ") {
        let (user, password) = rest.split_once('\t')?;
        return (!password.is_empty()).then(|| WebEvent::LoginSent {
            tab,
            host: host.to_string(),
            user: user.to_string(),
            password: Secret(password.to_string()),
        });
    }
    let rest = body.strip_prefix("login-field ")?;
    let numbers: Vec<f64> = rest.split(' ').filter_map(|number| number.parse().ok()).collect();
    let rect: [f64; 4] = numbers.try_into().ok()?;
    Some(WebEvent::LoginField { tab, host: host.to_string(), rect })
}

/// A frame's `media <frame> <watching> <pip> <audible> <playing>`: which
/// frame of the page it is (an id the frame's script picked), and what its
/// videos do.
pub fn parse_media(body: &str) -> Option<(String, MediaState)> {
    let rest = body.strip_prefix("media ")?;
    let mut parts = rest.split(' ');
    let frame = parts.next()?.to_string();
    let watching = parts.next()? == "1";
    let pip = parts.next()? == "1";
    let audible = parts.next()? == "1";
    let playing = parts.next() == Some("1");
    Some((
        frame,
        MediaState {
            watching,
            pip,
            audible,
            playing,
            framed: false,
        },
    ))
}

/// Safari's version from its `Info.plist`, written as XML.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
fn safari_version(plist: &str) -> Option<String> {
    let after = plist.split("<key>CFBundleShortVersionString</key>").nth(1)?;
    let start = after.find("<string>")? + "<string>".len();
    let end = after[start..].find("</string>")?;
    let version = after[start..start + end].trim();
    (!version.is_empty()).then(|| version.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_safaris_version() {
        let plist = "<dict>\n\t<key>CFBundleName</key>\n\t<string>Safari</string>\n\t<key>CFBundleShortVersionString</key>\n\t<string>27.2</string>\n</dict>";
        assert_eq!(safari_version(plist).as_deref(), Some("27.2"));
        assert_eq!(safari_version("binary"), None);
    }

    #[test]
    fn a_permission_is_answered_once_and_refused_if_forgotten() {
        let answers = Rc::new(RefCell::new(Vec::new()));
        let record = |answers: &Rc<RefCell<Vec<bool>>>| {
            let answers = answers.clone();
            move |allowed| answers.borrow_mut().push(allowed)
        };
        let request = PermissionRequest::new(1, "a.it".into(), Permission::Camera, record(&answers));
        let copy = request.clone();
        request.answer(true);
        copy.answer(false);
        drop((request, copy));
        assert_eq!(*answers.borrow(), vec![true]);

        let forgotten = PermissionRequest::new(1, "a.it".into(), Permission::Camera, record(&answers));
        let copy = forgotten.clone();
        drop(forgotten);
        assert_eq!(*answers.borrow(), vec![true], "a copy still holds the question");
        drop(copy);
        assert_eq!(*answers.borrow(), vec![true, false]);
    }

    #[test]
    fn logins_carry_the_site_webkit_gives() {
        match parse_login(3, "accounts.example.com", "login anna@example.com\tsegreta") {
            Some(WebEvent::LoginSent { tab, host, user, password }) => {
                assert_eq!((tab, host.as_str(), user.as_str(), password.0.as_str()), (3, "accounts.example.com", "anna@example.com", "segreta"));
                assert_eq!(format!("{:?}", Secret("x".into())), "«nascosta»");
            }
            other => panic!("{other:?}"),
        }
        assert!(parse_login(3, "a.it", "login anna\t").is_none());
        assert!(parse_login(3, "", "login a\tb").is_none());
        assert!(matches!(parse_login(1, "a.it", "login-field 10 20 200 30"), Some(WebEvent::LoginField { rect: [10., 20., 200., 30.], .. })));
    }

    #[test]
    fn reads_page_messages() {
        assert_eq!(
            parse_media("media f1 1 0 1 1"),
            Some((
                "f1".into(),
                MediaState {
                    watching: true,
                    pip: false,
                    audible: true,
                    playing: true,
                    framed: false,
                }
            ))
        );
        assert_eq!(
            parse_media("media f2 0 1 0 0").map(|(_, media)| media.pip),
            Some(true)
        );
        assert_eq!(parse_media("media"), None);
        assert_eq!(parse_message(3, "media f1 1 0 1 1"), None);
        assert_eq!(
            parse_message(3, "icon https://a.it/i.png"),
            Some(WebEvent::Icon(3, "https://a.it/i.png".into()))
        );
        assert_eq!(parse_message(3, "icon"), None);
        assert_eq!(
            parse_message(3, "hover https://a.it/x"),
            Some(WebEvent::Hover(3, Some("https://a.it/x".into())))
        );
        assert_eq!(parse_message(3, "hover"), Some(WebEvent::Hover(3, None)));
        assert_eq!(parse_message(3, "focus"), Some(WebEvent::PageFocused(3)));
        assert_eq!(parse_message(3, "other"), None);
    }
}

/// A cookie of a site, for Sail's developer tools.
#[derive(Clone, Debug)]
pub struct Cookie {
    pub name: String,
    pub value: String,
    pub domain: String,
    pub path: String,
    /// Seconds since 1970; `None` for a cookie of the session.
    pub expires: Option<f64>,
    pub secure: bool,
    pub http_only: bool,
}

/// The page's connection, for Sail's developer tools.
#[derive(Clone, Debug, Default)]
pub struct Security {
    /// Every part of the page came over https.
    pub only_secure: bool,
    /// The certificate chain is trusted.
    pub trusted: bool,
    /// The site's certificate first, then who vouches for it.
    pub chain: Vec<Certificate>,
}

#[derive(Clone, Debug, Default)]
pub struct Certificate {
    pub subject: String,
    /// Seconds since 1970.
    pub valid_from: Option<f64>,
    pub valid_until: Option<f64>,
}

/// A step of a request of the page, from WebKit's network side: every
/// request, of every site, with its real headers.
#[derive(Clone, Debug, PartialEq)]
pub enum ResourceEvent {
    Sent {
        id: u64,
        url: String,
        method: String,
        /// WebKit's kind: 0 manifest, 1 beacon, 2 CSP report, 3 document,
        /// 4 image, 5 fetch, 6 font, 7 media, 8 object, 9 ping, 10 script,
        /// 11 style sheet, 12 XMLHttpRequest, 13 XSLT, -1 other.
        kind: isize,
        /// The page itself, not a frame in it.
        main_frame: bool,
        headers: Vec<(String, String)>,
        body: Option<String>,
        cached: bool,
        /// Seconds since 1970.
        at: f64,
    },
    Redirected { id: u64, status: u16, url: String, headers: Vec<(String, String)> },
    Response { id: u64, status: u16, headers: Vec<(String, String)>, mime: String, length: i64 },
    Done { id: u64, error: Option<String>, at: f64 },
}
