//! Sail on macOS: the web pages, one `WKWebView` per tab placed inside the
//! window that GPUI draws, and everything else Sail asks of the Mac.
//!
//! WebKit draws and runs the pages; this crate creates the views, moves
//! them, and turns what they report into `sail_web`'s events. The app uses
//! it as `platform`, the same name as the crate for Windows.
//!
//! On any other system the crate is empty, so the whole workspace still
//! builds there.
#![cfg(target_os = "macos")]

pub mod claude;
pub mod dialogs;
mod downloads;
pub mod extensions;
pub mod files;
mod floating;
pub mod hotkey;
pub mod images;
pub mod keys;
mod mac;
pub mod overlays;
pub mod passwords;
pub mod processes;
mod rules;
pub mod system;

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

pub use downloads::{Download, downloads_dir, resume_download, set_ask_where, set_download_folder};
pub use mac::{
    NewPage, WebView, focus_host, forget_private_store, new_profile_id, opt_out_of_restoration, refresh_cursor,
    fetch_bytes, fetch_text, set_focus, set_navigation_options,
};
pub use rules::{RuleList, RuleSource, compile_rules, look_up_rules, prepare_rules, remove_rules};

use std::rc::Rc;

pub use sail_web::{
    Certificate, Cookie, PermissionRequest, ResourceEvent, Secret, Security, parse_login, parse_media,
    parse_message, scripts,
};

/// The window's own view, from GPUI's handle: the `NSView` GPUI draws in,
/// which holds the pages and owns Sail's sheets and overlays.
pub fn host_of(handle: raw_window_handle::RawWindowHandle) -> Option<std::ptr::NonNull<std::ffi::c_void>> {
    match handle {
        raw_window_handle::RawWindowHandle::AppKit(appkit) => Some(appkit.ns_view),
        _ => None,
    }
}

/// Something a page did, with the Mac's own downloads, new pages and
/// extension requests.
pub type WebEvent = sail_web::WebEvent<Download, NewPage, extensions::Asked>;

/// Where a view sends its events.
pub type Sink = Rc<dyn Fn(WebEvent)>;

/// Safari's version from its `Info.plist`, written as XML.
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
}
