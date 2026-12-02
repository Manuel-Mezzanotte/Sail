//! Native sheets on a Sail window: what a page asks (an alert, a file to
//! upload, a name and password) and what Sail asks about a page (a
//! permission). They are macOS's own windows, so they show above the page,
//! where GPUI cannot draw.

#![allow(unused_unsafe)]

use std::cell::RefCell;
use std::ffi::c_void;
use std::ptr::NonNull;

use block2::RcBlock;
use objc2::rc::Retained;
use objc2::{MainThreadMarker, MainThreadOnly, msg_send};
use objc2_app_kit::{
    NSAlert, NSAlertFirstButtonReturn, NSAppearance, NSAppearanceCustomization,
    NSAppearanceNameDarkAqua, NSControlStateValueOn, NSModalResponse, NSOpenPanel,
    NSSecureTextField, NSTextField, NSView, NSWindow,
};
use objc2_foundation::{NSArray, NSPoint, NSRect, NSSize, NSString, NSURL};
pub use sail_web::Answer;

/// `NSModalResponseOK`, which AppKit declares as a plain constant.
const MODAL_OK: NSModalResponse = 1;
/// How wide the text fields in a sheet are.
const FIELD_WIDTH: f64 = 280.;


/// The window a Sail view is in.
pub fn host_window(host: NonNull<c_void>) -> Option<Retained<NSWindow>> {
    // SAFETY: Sail passes its window's live NSView.
    let host = unsafe { host.cast::<NSView>().as_ref() };
    host.window()
}

/// A page's `alert()`: the message and OK.
pub fn show_alert(window: &NSWindow, title: &str, message: &str, done: impl FnOnce() + 'static) {
    let Some(mtm) = MainThreadMarker::new() else { return done() };
    let alert = alert(mtm, title, message, &["OK"]);
    present(&alert, window, move |_| done());
}

/// A page's `confirm()`: OK or Annulla.
pub fn show_confirm(window: &NSWindow, title: &str, message: &str, done: impl FnOnce(bool) + 'static) {
    let Some(mtm) = MainThreadMarker::new() else { return done(false) };
    let alert = alert(mtm, title, message, &["OK", "Annulla"]);
    present(&alert, window, move |response| done(response == NSAlertFirstButtonReturn));
}

/// A question with answers of its own, the first the default: `done`
/// gets the index of the one chosen, or `None`.
pub fn choose_among(
    window: &NSWindow,
    title: &str,
    message: &str,
    answers: &[&str],
    done: impl FnOnce(Option<usize>) + 'static,
) {
    let Some(mtm) = MainThreadMarker::new() else { return done(None) };
    let alert = alert(mtm, title, message, answers);
    let count = answers.len();
    present(&alert, window, move |response| {
        let chosen = usize::try_from(response - NSAlertFirstButtonReturn).ok().filter(|index| *index < count);
        done(chosen);
    });
}

/// One of Sail's questions before something that cannot be undone: the
/// action's button, red, and Annulla.
/// A question of Sail's with two answers, the first the default and
/// nothing destructive about it.
/// The alert is given back, to end it if the question no longer stands.
pub fn ask_yes_no(
    window: &NSWindow,
    title: &str,
    message: &str,
    yes: &str,
    no: &str,
    done: impl FnOnce(bool) + 'static,
) -> Option<Retained<NSAlert>> {
    let Some(mtm) = MainThreadMarker::new() else {
        done(false);
        return None;
    };
    let alert = alert(mtm, title, message, &[yes, no]);
    present(&alert, window, move |response| done(response == NSAlertFirstButtonReturn));
    Some(alert)
}

pub fn confirm_action(
    window: &NSWindow,
    title: &str,
    message: &str,
    action: &str,
    done: impl FnOnce(bool) + 'static,
) {
    let Some(mtm) = MainThreadMarker::new() else { return done(false) };
    let alert = alert(mtm, title, message, &[action, "Annulla"]);
    if let Some(button) = alert.buttons().firstObject() {
        button.setHasDestructiveAction(true);
    }
    present(&alert, window, move |response| done(response == NSAlertFirstButtonReturn));
}

/// A page's `prompt()`: a line of text, or nothing if cancelled.
pub fn show_prompt(
    window: &NSWindow,
    title: &str,
    message: &str,
    default: &str,
    done: impl FnOnce(Option<String>) + 'static,
) {
    let Some(mtm) = MainThreadMarker::new() else { return done(None) };
    let alert = alert(mtm, title, message, &["OK", "Annulla"]);
    let field = NSTextField::textFieldWithString(&NSString::from_str(default), mtm);
    field.setFrame(NSRect::new(NSPoint::ZERO, NSSize::new(FIELD_WIDTH, 24.)));
    alert.setAccessoryView(Some(&field));
    alert.window().setInitialFirstResponder(Some(&field));
    present(&alert, window, move |response| {
        done((response == NSAlertFirstButtonReturn).then(|| field.stringValue().to_string()));
    });
}

/// A server asking for a name and password: both, or nothing if cancelled.
pub fn show_credentials(
    window: &NSWindow,
    title: &str,
    message: &str,
    user: &str,
    done: impl FnOnce(Option<(String, String)>) + 'static,
) {
    let Some(mtm) = MainThreadMarker::new() else { return done(None) };
    let alert = alert(mtm, title, message, &["Accedi", "Annulla"]);
    let fields: Retained<NSView> = unsafe {
        msg_send![NSView::alloc(mtm), initWithFrame: NSRect::new(NSPoint::ZERO, NSSize::new(FIELD_WIDTH, 56.))]
    };
    let name = NSTextField::textFieldWithString(&NSString::from_str(user), mtm);
    name.setFrame(NSRect::new(NSPoint::new(0., 32.), NSSize::new(FIELD_WIDTH, 24.)));
    name.setPlaceholderString(Some(&NSString::from_str("Nome utente")));
    let password: Retained<NSSecureTextField> = unsafe {
        msg_send![
            NSSecureTextField::alloc(mtm),
            initWithFrame: NSRect::new(NSPoint::ZERO, NSSize::new(FIELD_WIDTH, 24.))
        ]
    };
    password.setPlaceholderString(Some(&NSString::from_str("Password")));
    unsafe {
        fields.addSubview(&name);
        fields.addSubview(&password);
        name.setNextKeyView(Some(&password));
    }
    alert.setAccessoryView(Some(&fields));
    let first: &NSView = if user.is_empty() { &name } else { &password };
    alert.window().setInitialFirstResponder(Some(first));
    present(&alert, window, move |response| {
        done((response == NSAlertFirstButtonReturn).then(|| {
            (name.stringValue().to_string(), password.stringValue().to_string())
        }));
    });
}

/// One of Sail's questions about a site, with a box to remember the
/// answer.
pub fn ask(
    host: NonNull<c_void>,
    title: &str,
    message: &str,
    allow: &str,
    deny: &str,
    done: impl FnOnce(Answer) + 'static,
) {
    let (Some(mtm), Some(window)) = (MainThreadMarker::new(), host_window(host)) else {
        return done(Answer {
            allowed: false,
            remember: false,
        });
    };
    let alert = alert(mtm, title, message, &[allow, deny]);
    alert.setShowsSuppressionButton(true);
    if let Some(remember) = alert.suppressionButton() {
        remember.setTitle(&NSString::from_str("Ricorda la scelta per questo sito"));
    }
    let asked = alert.clone();
    present(&alert, &window, move |response| {
        let remember = asked
            .suppressionButton()
            .is_some_and(|button| button.state() == NSControlStateValueOn);
        done(Answer {
            allowed: response == NSAlertFirstButtonReturn,
            remember,
        });
    });
}

/// The files a page's `<input type="file">` asks for, as WebKit takes
/// them, or nothing if cancelled.
pub fn choose_files(
    window: &NSWindow,
    multiple: bool,
    directories: bool,
    done: impl FnOnce(Option<Retained<NSArray<NSURL>>>) + 'static,
) {
    let Some(mtm) = MainThreadMarker::new() else { return done(None) };
    let panel = NSOpenPanel::openPanel(mtm);
    panel.setCanChooseFiles(true);
    panel.setCanChooseDirectories(directories);
    panel.setAllowsMultipleSelection(multiple);
    dark(&panel);
    let chosen = panel.clone();
    let handler = RcBlock::new(once(move |response: NSModalResponse| {
        done((response == MODAL_OK).then(|| chosen.URLs()));
    }));
    panel.beginSheetModalForWindow_completionHandler(window, &handler);
}

/// Asks where to save `data`, as a sheet on `window`, and writes it there.
pub fn save_data(window: &NSWindow, name: &str, data: Vec<u8>) {
    let Some(mtm) = MainThreadMarker::new() else { return };
    let panel = objc2_app_kit::NSSavePanel::savePanel(mtm);
    panel.setNameFieldStringValue(&NSString::from_str(name));
    dark(&panel);
    let chosen = panel.clone();
    let data = RefCell::new(Some(data));
    let handler = RcBlock::new(once(move |response: NSModalResponse| {
        if response != MODAL_OK {
            return;
        }
        let path = chosen.URL().and_then(|url| url.path()).map(|path| path.to_string());
        if let (Some(path), Some(data)) = (path, data.borrow_mut().take()) {
            let _ = std::fs::write(path, data);
        }
    }));
    panel.beginSheetModalForWindow_completionHandler(window, &handler);
}

fn alert(mtm: MainThreadMarker, title: &str, message: &str, buttons: &[&str]) -> Retained<NSAlert> {
    let alert = NSAlert::new(mtm);
    alert.setMessageText(&NSString::from_str(title));
    alert.setInformativeText(&NSString::from_str(message));
    for button in buttons {
        alert.addButtonWithTitle(&NSString::from_str(button));
    }
    dark(&alert.window());
    alert
}

/// Sail is dark whatever the system's appearance; its sheets follow.
pub(crate) fn dark(window: &NSWindow) {
    if let Some(appearance) = NSAppearance::appearanceNamed(unsafe { NSAppearanceNameDarkAqua }) {
        window.setAppearance(Some(&appearance));
    }
}

fn present(alert: &NSAlert, window: &NSWindow, done: impl FnOnce(NSModalResponse) + 'static) {
    let handler = RcBlock::new(once(done));
    alert.beginSheetModalForWindow_completionHandler(window, Some(&handler));
}

/// A block AppKit may call more than once, running `done` the first time.
fn once<A>(done: impl FnOnce(A) + 'static) -> impl Fn(A) + 'static {
    let done = RefCell::new(Some(done));
    move |value| {
        if let Some(done) = done.borrow_mut().take() {
            done(value);
        }
    }
}
