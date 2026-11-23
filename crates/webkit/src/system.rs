//! What Sail asks of macOS for its settings: whether it is the default
//! browser, becoming it, forgetting the sites' data, the about panel.

#![allow(unused_unsafe)]

use std::cell::RefCell;

use block2::RcBlock;
use objc2::MainThreadMarker;
use objc2_app_kit::{NSApplication, NSWorkspace};
use objc2_foundation::{NSBundle, NSDate, NSError, NSString, NSURL};
use objc2_web_kit::WKWebsiteDataStore;

/// Whether Sail runs as an app, rather than as a bare program from the
/// build: only an app can be the default browser.
pub fn is_app() -> bool {
    let bundle = NSBundle::mainBundle();
    bundle.bundleIdentifier().is_some() && bundle.bundleURL().path().is_some_and(|path| path.to_string().ends_with(".app"))
}

/// Whether macOS opens web links with this app.
pub fn is_default_browser() -> bool {
    let Some(probe) = NSURL::URLWithString(&NSString::from_str("https://example.com/")) else {
        return false;
    };
    let workspace = NSWorkspace::sharedWorkspace();
    let ours = NSBundle::mainBundle().bundleURL();
    workspace
        .URLForApplicationToOpenURL(&probe)
        .and_then(|app| app.path())
        .zip(ours.path())
        .is_some_and(|(theirs, ours)| theirs.to_string() == ours.to_string())
}

/// Asks macOS to open web links with this app. macOS asks the user to
/// confirm; `done` hears whether it changed.
pub fn become_default_browser(done: impl FnOnce(bool) + 'static) {
    let workspace = NSWorkspace::sharedWorkspace();
    let app = NSBundle::mainBundle().bundleURL();
    let done = RefCell::new(Some(done));
    let handler = RcBlock::new(move |error: *mut NSError| {
        if let Some(done) = done.borrow_mut().take() {
            done(error.is_null());
        }
    });
    // For http macOS changes the default browser as a whole, https and
    // web pages too, after asking the user once.
    unsafe {
        workspace.setDefaultApplicationAtURL_toOpenURLsWithScheme_completionHandler(
            &app,
            &NSString::from_str("http"),
            Some(&handler),
        );
    }
}

/// Forgets every site's cookies, logins, storage and cache in the profile
/// `profile` (WebKit's default one without). `done` runs once WebKit is
/// done.
pub fn clear_website_data(profile: Option<&str>, done: impl FnOnce() + 'static) {
    let Some(mtm) = MainThreadMarker::new() else { return };
    let store = profile
        .and_then(|profile| crate::mac::data_store(profile, mtm))
        .unwrap_or_else(|| unsafe { WKWebsiteDataStore::defaultDataStore(mtm) });
    let done = RefCell::new(Some(done));
    let handler = RcBlock::new(move || {
        if let Some(done) = done.borrow_mut().take() {
            done();
        }
    });
    unsafe {
        store.removeDataOfTypes_modifiedSince_completionHandler(
            &WKWebsiteDataStore::allWebsiteDataTypes(mtm),
            &NSDate::distantPast(),
            &handler,
        );
    }
}

/// The standard «Informazioni su Sail» panel, with the version from the
/// app's `Info.plist`.
pub fn show_about_panel() {
    let Some(mtm) = MainThreadMarker::new() else { return };
    let app = NSApplication::sharedApplication(mtm);
    unsafe { app.orderFrontStandardAboutPanel(None) };
}
