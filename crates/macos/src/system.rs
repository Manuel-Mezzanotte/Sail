//! What Sail asks of macOS for its settings: whether it is the default
//! browser, becoming it, forgetting the sites' data, the about panel.

#![allow(unused_unsafe)]

/// The window's buttons (the traffic lights) are at its top left, drawn by
/// macOS; Sail leaves room for them.
pub const WINDOW_CONTROLS_ON_LEFT: bool = true;

/// A video can go on in the sidebar, in its page made small (the page lets
/// the sidebar have the clicks).
pub const VIDEO_IN_SIDEBAR: bool = true;

/// macOS keeps one Sail and tells it what other apps open (`on_open_urls`):
/// nothing to hand over.
pub fn hand_to_running(_key: &str, _arguments: &[String]) -> bool {
    false
}

/// Nothing to hear on the Mac: macOS starts Sail once.
pub fn hear_later_starts(_key: &str, _heard: impl Fn(Vec<String>) + 'static) {}

/// The engine of the pages, as the interface names it.
pub const ENGINE: &str = "WebKit";

/// The system's own things, as the interface names them.
pub const SYSTEM_NAME: &str = "macOS";
pub const THIS_COMPUTER: &str = "questo Mac";
pub const SHOW_IN_FILES: &str = "Mostra nel Finder";
pub const PASSWORDS_KEPT: &str = "nel portachiavi del Mac";
pub const PASSWORDS_PLACE: &str = "Nel portachiavi del Mac.";
pub const ADD_SITE_APP: &str = "Aggiungi al Dock come app";

/// What Sail is, for the window «Informazioni».
pub const ABOUT: &str = "Un browser personale e leggero per il Mac, in Rust, sulle pagine di WebKit.";

use std::cell::RefCell;
use std::ffi::{CStr, c_char, c_int, c_void};
use std::ptr::NonNull;

use block2::RcBlock;
use objc2::{AnyThread, MainThreadMarker};
use objc2_app_kit::{NSApplication, NSWorkspace};
use objc2::rc::Retained;
use objc2_foundation::{NSArray, NSBundle, NSDate, NSError, NSFileManager, NSString, NSURL};
use objc2_web_kit::{WKWebsiteDataRecord, WKWebsiteDataStore};
use sail_core::MemoryPressure;

unsafe extern "C" {
    fn sysctlbyname(
        name: *const c_char,
        oldp: *mut c_void,
        oldlenp: *mut usize,
        newp: *mut c_void,
        newlen: usize,
    ) -> c_int;
}

/// How short of memory macOS says the Mac is, as it tells apps.
pub fn memory_pressure() -> MemoryPressure {
    const NAME: &CStr = c"kern.memorystatus_vm_pressure_level";
    let mut level: c_int = 0;
    let mut size = std::mem::size_of::<c_int>();
    // SAFETY: `level` has room for the int the kernel writes, and `size`
    // says so.
    let read = unsafe {
        sysctlbyname(NAME.as_ptr(), (&raw mut level).cast(), &mut size, std::ptr::null_mut(), 0)
    };
    if read == 0 {
        MemoryPressure::from_level(level)
    } else {
        MemoryPressure::Normal
    }
}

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

/// Removes one site's cookies, storage and cache from Sail's profile: the
/// records WebKit keeps under that site's name.
pub fn clear_site_data(profile: Option<&str>, site: &str, done: impl FnOnce() + 'static) {
    let Some(mtm) = MainThreadMarker::new() else { return };
    let store = profile
        .and_then(|profile| crate::mac::data_store(profile, mtm))
        .unwrap_or_else(|| unsafe { WKWebsiteDataStore::defaultDataStore(mtm) });
    let site = site.trim_start_matches("www.").to_string();
    let done = RefCell::new(Some(done));
    let kept = store.clone();
    let types = unsafe { WKWebsiteDataStore::allWebsiteDataTypes(mtm) };
    let types_again = types.clone();
    let fetched = RcBlock::new(move |records: NonNull<NSArray<WKWebsiteDataRecord>>| {
        // SAFETY: WebKit passes the array alive for the call.
        let records = unsafe { records.as_ref() };
        let matching: Vec<Retained<WKWebsiteDataRecord>> = records
            .iter()
            .filter(|record| {
                let name = unsafe { record.displayName() }.to_string();
                name == site || site.ends_with(&format!(".{name}"))
            })
            .collect();
        let done = RefCell::new(done.borrow_mut().take());
        let finished = RcBlock::new(move || {
            if let Some(done) = done.borrow_mut().take() {
                done();
            }
        });
        let matching = NSArray::from_retained_slice(&matching);
        unsafe { kept.removeDataOfTypes_forDataRecords_completionHandler(&types_again, &matching, &finished) };
    });
    unsafe { store.fetchDataRecordsOfTypes_completionHandler(&types, &fetched) };
}

/// Lets the picture-in-picture windows grow to most of their screen. They
/// belong to Sail's own process, as `PIPPanel` windows; but the window on
/// screen is the system agent's (PIPAgent), which keeps it to half the
/// screen's width whatever an app asks (30 November 2026: this limit, the
/// controller's own and its preferred maximum size sent to the agent made
/// no difference).
pub fn enlarge_pip_windows() {
    let Some(mtm) = MainThreadMarker::new() else { return };
    let app = NSApplication::sharedApplication(mtm);
    for window in app.windows().iter() {
        let class = window.class().name().to_string_lossy().to_string();
        if !class.contains("PIP") {
            continue;
        }
        let Some(screen) = window.screen() else { continue };
        let area = screen.visibleFrame().size;
        let largest = objc2_foundation::NSSize::new(area.width * 0.9, area.height * 0.9);
        window.setMaxSize(largest);
        window.setContentMaxSize(largest);
        if std::env::var_os("SAIL_DEBUG").is_some() {
            eprintln!("sail: {class} may grow to {largest:?}");
        }
    }
}

/// For trials without a mouse: Sail's picture-in-picture window's buttons
/// and lines, and its controls kept in sight (`pip-do`; see
/// `floating::debug`).
pub fn pip_debug(line: &str) {
    crate::floating::debug(line);
}

/// For trials: what the picture-in-picture windows are and what their
/// classes can do, in the log (`pip-dump`).
pub fn describe_pip() {
    use objc2::runtime::{AnyClass, AnyObject};
    let Some(mtm) = MainThreadMarker::new() else { return };
    let app = NSApplication::sharedApplication(mtm);
    let methods = |class: &AnyClass| -> Vec<String> {
        let mut names: Vec<String> = class.instance_methods().iter().map(|method| method.name().to_string()).collect();
        names.sort();
        names
    };
    for window in app.windows().iter() {
        let class = window.class().name().to_string_lossy().to_string();
        let frame = window.frame();
        eprintln!(
            "sail: pip-dump window {class} frame {:?} max {:?} content max {:?} aspect {:?} visible {}",
            frame.size,
            window.maxSize(),
            window.contentMaxSize(),
            window.contentAspectRatio(),
            window.isVisible()
        );
        if !class.contains("PIP") {
            continue;
        }
        eprintln!("sail: pip-dump {class} methods {:?}", methods(window.class()));
        fn views(view: &objc2_app_kit::NSView, depth: usize) {
            let class = view.class().name().to_string_lossy().to_string();
            eprintln!("sail: pip-dump {}{class} {:?} hidden {}", "  ".repeat(depth), view.frame().size, view.isHidden());
            for child in view.subviews().iter() {
                views(&child, depth + 1);
            }
        }
        if let Some(content) = window.contentView() {
            views(&content, 0);
        }
        if let Some(controller) = window.contentViewController() {
            let controller_class = controller.class();
            let (max, preferred, min): (objc2_foundation::NSSize, objc2_foundation::NSSize, objc2_foundation::NSSize) = unsafe {
                (objc2::msg_send![&*controller, maxSize], objc2::msg_send![&*controller, preferredMaximumSize], objc2::msg_send![&*controller, minSize])
            };
            eprintln!("sail: pip-dump controller sizes max {max:?} preferred max {preferred:?} min {min:?}");
            let describe = |constraint: *mut AnyObject| {
                let Some(constraint) = (unsafe { constraint.as_ref() }) else { return "none".to_string() };
                let description: Retained<objc2_foundation::NSString> = unsafe { objc2::msg_send![constraint, description] };
                let constant: f64 = unsafe { objc2::msg_send![constraint, constant] };
                let active: bool = unsafe { objc2::msg_send![constraint, isActive] };
                format!("{description} constant {constant} active {active}")
            };
            let width: *mut AnyObject = unsafe { objc2::msg_send![&*controller, widthConstraint] };
            let height: *mut AnyObject = unsafe { objc2::msg_send![&*controller, heightConstraint] };
            eprintln!("sail: pip-dump width constraint {}", describe(width));
            eprintln!("sail: pip-dump height constraint {}", describe(height));
            eprintln!("sail: pip-dump style mask {:?} resizable {}", window.styleMask(), window.styleMask().contains(objc2_app_kit::NSWindowStyleMask::Resizable));
            if let Some(content) = window.contentView() {
                for constraint in content.constraints().iter() {
                    let constraint: &AnyObject = &constraint;
                    eprintln!("sail: pip-dump content constraint {}", describe(constraint as *const AnyObject as *mut AnyObject));
                }
            }
            eprintln!("sail: pip-dump controller {} methods {:?}", controller_class.name().to_string_lossy(), methods(controller_class));
            let delegate: *mut AnyObject = unsafe { objc2::msg_send![&*controller, delegate] };
            if let Some(delegate) = unsafe { delegate.as_ref() } {
                eprintln!("sail: pip-dump delegate {} methods {:?}", delegate.class().name().to_string_lossy(), methods(delegate.class()));
            }
        }
    }
}

/// A drag of the real mouse on Sail's own window, from `from` to `to`
/// (points from the top left of `host`): pressed, moved in steps, let go.
/// For trials (`SAIL_DEBUG`'s `window-drag`), such as selecting text.
pub fn debug_drag(host: NonNull<c_void>, from: (f64, f64), to: (f64, f64)) {
    use objc2_app_kit::{NSEvent, NSEventModifierFlags, NSEventType, NSView};
    use objc2_foundation::NSPoint;
    if MainThreadMarker::new().is_none() {
        return;
    }
    // SAFETY: Sail passes its window's live NSView.
    let host = unsafe { host.cast::<NSView>().as_ref() };
    let Some(window) = host.window() else { return };
    let height = host.frame().size.height;
    let event = |kind, (x, y): (f64, f64)| {
        let location = host.convertPoint_toView(NSPoint::new(x, if host.isFlipped() { y } else { height - y }), None);
        NSEvent::mouseEventWithType_location_modifierFlags_timestamp_windowNumber_context_eventNumber_clickCount_pressure(
            kind,
            location,
            NSEventModifierFlags::empty(),
            objc2_foundation::NSProcessInfo::processInfo().systemUptime(),
            window.windowNumber(),
            None,
            0,
            1,
            1.,
        )
    };
    if let Some(down) = event(NSEventType::LeftMouseDown, from) {
        window.sendEvent(&down);
    }
    for step in 1..=8 {
        let t = f64::from(step) / 8.;
        let point = (from.0 + (to.0 - from.0) * t, from.1 + (to.1 - from.1) * t);
        if let Some(moved) = event(NSEventType::LeftMouseDragged, point) {
            window.sendEvent(&moved);
        }
    }
    if let Some(up) = event(NSEventType::LeftMouseUp, to) {
        window.sendEvent(&up);
    }
}

/// The share menu of macOS for an address (Messages, Mail, AirDrop,
/// Notes…), opening below `rect` (from the top left of `host`).
pub fn share(host: std::ptr::NonNull<c_void>, rect: [f64; 4], address: &str) {
    if MainThreadMarker::new().is_none() {
        return;
    }
    let Some(url) = (unsafe { NSURL::URLWithString(&NSString::from_str(address)) }) else { return };
    // SAFETY: Sail passes its window's live view.
    let view = unsafe { host.cast::<objc2_app_kit::NSView>().as_ref() };
    let items = NSArray::from_retained_slice(&[Retained::into_super(Retained::into_super(url))]);
    let picker = unsafe {
        objc2_app_kit::NSSharingServicePicker::initWithItems(objc2_app_kit::NSSharingServicePicker::alloc(), &items)
    };
    let [x, y, width, height] = rect;
    let y = if view.isFlipped() { y } else { view.bounds().size.height - y - height };
    let rect = objc2_foundation::NSRect::new(
        objc2_foundation::NSPoint::new(x, y),
        objc2_foundation::NSSize::new(width, height),
    );
    picker.showRelativeToRect_ofView_preferredEdge(rect, view, objc2_foundation::NSRectEdge::MinY);
}

thread_local! {
    static HANDOFF: RefCell<Option<Retained<objc2_foundation::NSUserActivity>>> = const { RefCell::new(None) };
}

/// Offers the page in view to the user's other devices (Handoff): the
/// iPhone shows it, ready to open in its browser. `None` stops offering.
pub fn set_handoff(address: Option<&str>) {
    let url = address.and_then(|address| unsafe { NSURL::URLWithString(&NSString::from_str(address)) });
    HANDOFF.with(|current| {
        let mut current = current.borrow_mut();
        if let Some(activity) = current.take() {
            activity.invalidate();
        }
        let Some(url) = url else { return };
        let activity = objc2_foundation::NSUserActivity::initWithActivityType(
            objc2_foundation::NSUserActivity::alloc(),
            unsafe { objc2_foundation::NSUserActivityTypeBrowsingWeb },
        );
        activity.setWebpageURL(Some(&url));
        activity.becomeCurrent();
        *current = Some(activity);
    });
}

/// Whether macOS is in dark mode.
pub fn prefers_dark() -> bool {
    let Some(mtm) = MainThreadMarker::new() else { return true };
    let app = NSApplication::sharedApplication(mtm);
    let name = app.effectiveAppearance().name().to_string();
    name.contains("Dark")
}

/// Moves a file or folder to the Trash, where the Finder can put it back.
pub fn move_to_trash(path: &std::path::Path) -> bool {
    let url = NSURL::fileURLWithPath(&NSString::from_str(&path.to_string_lossy()));
    unsafe { NSFileManager::defaultManager().trashItemAtURL_resultingItemURL_error(&url, None) }.is_ok()
}

/// The standard «Informazioni su Sail» panel, with the version from the
/// app's `Info.plist`.
pub fn show_about_panel() {
    let Some(mtm) = MainThreadMarker::new() else { return };
    let app = NSApplication::sharedApplication(mtm);
    unsafe { app.orderFrontStandardAboutPanel(None) };
}

/// «Aggiungi al Dock»: a small app in `~/Applications` named `name`, with
/// the site's icon if there is one, that opens `url` in Sail. Gives the
/// app, for the Finder to show it and the user to drag it to the Dock.
pub fn add_site_app(name: &str, site: &str, url: &str, icon: Option<&std::path::Path>) -> Option<std::path::PathBuf> {
    let home = std::env::var_os("HOME").map(std::path::PathBuf::from)?;
    let app = home.join("Applications").join(format!("{name}.app"));
    let contents = app.join("Contents");
    std::fs::create_dir_all(contents.join("MacOS")).ok()?;
    std::fs::create_dir_all(contents.join("Resources")).ok()?;
    let identifier: String = site.chars().filter(|character| character.is_ascii_alphanumeric() || *character == '.').collect();
    let plist = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n\
         <plist version=\"1.0\"><dict><key>CFBundleName</key><string>{name}</string>\
         <key>CFBundleIdentifier</key><string>com.manuelmezzanotte.sail.app.{identifier}</string>\
         <key>CFBundleExecutable</key><string>apri</string><key>CFBundlePackageType</key><string>APPL</string>\
         <key>CFBundleIconFile</key><string>icona</string></dict></plist>\n",
        name = name.replace('&', "&amp;").replace('<', "&lt;"),
    );
    std::fs::write(contents.join("Info.plist"), plist).ok()?;
    let url = url.replace('\'', "%27");
    let launcher = contents.join("MacOS/apri");
    std::fs::write(&launcher, format!("#!/bin/sh\nexec /usr/bin/open -b com.manuelmezzanotte.sail '{url}'\n")).ok()?;
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&launcher, std::fs::Permissions::from_mode(0o755)).ok()?;
    }
    if let Some(icon) = icon {
        crate::images::to_app_icon(icon, &contents.join("Resources/icona.icns"));
    }
    Some(app)
}

#[repr(C)]
struct Tm {
    sec: i32,
    min: i32,
    hour: i32,
    mday: i32,
    mon: i32,
    year: i32,
    wday: i32,
    yday: i32,
    isdst: i32,
    gmtoff: i64,
    zone: *const c_char,
}

unsafe extern "C" {
    fn localtime_r(time: *const i64, result: *mut Tm) -> *mut Tm;
}

/// A moment given in seconds since 1970, in the Mac's time zone.
pub fn local_time(seconds: i64) -> sail_core::clock::LocalTime {
    let mut tm = Tm { sec: 0, min: 0, hour: 0, mday: 1, mon: 0, year: 70, wday: 4, yday: 0, isdst: 0, gmtoff: 0, zone: std::ptr::null() };
    // SAFETY: both pointers are valid for the call; on failure `tm` keeps
    // the epoch it was given.
    unsafe { localtime_r(&seconds, &mut tm) };
    sail_core::clock::LocalTime {
        year: tm.year + 1900,
        month: (tm.mon + 1) as u32,
        day: tm.mday as u32,
        weekday: tm.wday as u32,
        hour: tm.hour as u32,
        minute: tm.min as u32,
        second: tm.sec as u32,
    }
}
