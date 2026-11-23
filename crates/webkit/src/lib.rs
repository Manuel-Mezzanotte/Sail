//! Sail's web pages on macOS: one `WKWebView` per tab, placed inside the
//! window that GPUI draws, and the events Sail needs back from it.
//!
//! WebKit draws and runs the pages; this crate only creates the views,
//! moves them, and passes along what they report.

#[cfg(target_os = "macos")]
mod downloads;
#[cfg(target_os = "macos")]
mod mac;
#[cfg(target_os = "macos")]
mod rules;
mod scripts;

#[cfg(target_os = "macos")]
pub use downloads::{Download, downloads_dir};
#[cfg(target_os = "macos")]
pub use mac::{WebView, focus_host, new_profile_id};
#[cfg(target_os = "macos")]
pub use rules::{RuleList, compile_rules, look_up_rules, remove_rules};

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
    /// A link asked for a new tab or window, or was clicked with ⌘.
    OpenTab(String),
    /// The user clicked inside the page, so the page has the keyboard now.
    PageFocused(TabId),
    /// The page's best icon, to show on its tab.
    Icon(TabId, String),
    /// A link or a response of this tab became a download.
    #[cfg(target_os = "macos")]
    DownloadStarted { tab: TabId, download: Download },
    /// The download's file was chosen.
    DownloadNamed { id: u64, path: std::path::PathBuf },
    DownloadFinished(u64),
    DownloadFailed(u64),
}

/// Where a view sends its events.
pub type Sink = std::rc::Rc<dyn Fn(WebEvent)>;

/// Parses what the page script posts: `media <watching> <pip> <audible> <playing>`,
/// `icon <url>` or `focus`.
pub fn parse_message(tab: TabId, body: &str) -> Option<WebEvent> {
    let (kind, rest) = body.split_once(' ').unwrap_or((body, ""));
    match kind {
        "focus" => Some(WebEvent::PageFocused(tab)),
        "icon" if !rest.is_empty() => Some(WebEvent::Icon(tab, rest.to_string())),
        "media" => {
            let mut flags = rest.split(' ');
            let watching = flags.next()? == "1";
            let pip = flags.next()? == "1";
            let audible = flags.next()? == "1";
            let playing = flags.next() == Some("1");
            Some(WebEvent::Media(
                tab,
                MediaState {
                    watching,
                    pip,
                    audible,
                    playing,
                },
            ))
        }
        _ => None,
    }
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
    fn reads_page_messages() {
        assert_eq!(
            parse_message(3, "media 1 0 1 1"),
            Some(WebEvent::Media(
                3,
                MediaState {
                    watching: true,
                    pip: false,
                    audible: true,
                    playing: true,
                }
            ))
        );
        assert_eq!(
            parse_message(3, "media 0 1 0 0"),
            Some(WebEvent::Media(
                3,
                MediaState {
                    watching: false,
                    pip: true,
                    audible: false,
                    playing: false,
                }
            ))
        );
        assert_eq!(
            parse_message(3, "icon https://a.it/i.png"),
            Some(WebEvent::Icon(3, "https://a.it/i.png".into()))
        );
        assert_eq!(parse_message(3, "icon"), None);
        assert_eq!(parse_message(3, "focus"), Some(WebEvent::PageFocused(3)));
        assert_eq!(parse_message(3, "media"), None);
        assert_eq!(parse_message(3, "other"), None);
    }
}
