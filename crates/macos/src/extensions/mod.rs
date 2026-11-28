//! Web extensions, through WebKit's own support (macOS 15.4 and later): one
//! controller for the whole app, attached to every page's configuration,
//! and a context for each extension loaded into it.
//!
//! The extensions see Sail's tabs and windows ([`tabs`]), show a button
//! each ([`actions`]) whose popup opens below it, and can ask for more
//! permissions, which Sail asks the user about and remembers.

#![allow(unused_unsafe)]

mod native;
mod options;
mod tabs;

pub use native::set_data_folder as set_native_folder;
pub use tabs::{Asked, Reply, Request, TabInfo, WindowId, WindowInfo, sync_window, window_closed};

use crate::error_text;
use std::cell::{Cell, RefCell};
use std::collections::{HashMap, VecDeque};
use std::ffi::c_void;
use std::path::{Path, PathBuf};
use std::ptr::{NonNull, null_mut};
use std::rc::Rc;
use std::time::{Duration, Instant};

use block2::{DynBlock, RcBlock};
use objc2::rc::Retained;
use objc2::runtime::{AnyClass, AnyObject, NSObject, NSObjectProtocol, ProtocolObject};
use objc2::{MainThreadMarker, MainThreadOnly, Message, define_class, msg_send};
use objc2_app_kit::{
    NSAppearance, NSAppearanceNameDarkAqua, NSBitmapImageFileType,
    NSBitmapImageRep, NSImage, NSPopover, NSPopoverBehavior, NSPopoverWillCloseNotification, NSView,
};
use objc2_foundation::{
    NSDate, NSDictionary, NSError, NSNotification, NSNotificationCenter, NSPoint, NSRect,
    NSRectEdge, NSSet, NSSize, NSString, NSURL,
};
use objc2_web_kit::{
    WKWebExtension, WKWebExtensionAction, WKWebExtensionContext, WKWebExtensionContextPermissionStatus,
    WKWebExtensionController, WKWebExtensionControllerConfiguration, WKWebExtensionControllerDelegate,
    WKWebExtensionMatchPattern, WKWebExtensionPermission, WKWebExtensionTab,
    WKWebExtensionTabConfiguration, WKWebExtensionWindow, WKWebExtensionWindowConfiguration,
    WKWebViewConfiguration,
};
use sail_core::TabId;

use crate::dialogs;

/// The permissions the user granted at an extension's request, kept in its
/// folder for the next launches.
const GRANTED_FILE: &str = ".sail-granted";
/// The match pattern of every site.
const ALL_URLS: &str = "<all_urls>";

/// The button a popup opens from: the window's view, the button's place
/// from the view's top left, and whether the popup goes beside it.
type Anchor = (Retained<NSView>, [f64; 4], bool);
/// An extension's icons: the change they were made at, then each tab's.
type Icons = (u64, HashMap<Option<TabId>, Option<Rc<Vec<u8>>>>);
/// A popup watched for closing, and the observer that watches it.
type Watched = (Retained<NSPopover>, Retained<ProtocolObject<dyn NSObjectProtocol>>);

thread_local! {
    static CONTROLLER: RefCell<Option<Retained<WKWebExtensionController>>> = const { RefCell::new(None) };
    /// WebKit holds its delegate weakly.
    static DELEGATE: RefCell<Option<Retained<ControllerDelegate>>> = const { RefCell::new(None) };
    /// Each extension's folder, by its id.
    static FOLDERS: RefCell<HashMap<String, PathBuf>> = RefCell::default();
    /// Where the next popup opens: the button just clicked, and whether
    /// beside it rather than below.
    static ANCHOR: RefCell<Option<Anchor>> = const { RefCell::new(None) };
    /// What Sail does when a button changes: draw the windows again.
    static ON_CHANGE: RefCell<Option<Rc<dyn Fn()>>> = const { RefCell::new(None) };
    /// The buttons' icons as PNG, by extension.
    static ICONS: RefCell<HashMap<String, Icons>> = RefCell::default();
    /// How many times each extension changed its button.
    static CHANGES: RefCell<HashMap<String, u64>> = RefCell::default();
    /// When each extension's popup last closed, by its id.
    static POPUP_CLOSED: RefCell<HashMap<String, Instant>> = RefCell::default();
    /// The popups already watched for closing.
    static WATCHED: RefCell<Vec<Watched>> = const { RefCell::new(Vec::new()) };
    static NEXT_CHANGE: Cell<u64> = const { Cell::new(1) };
}

/// An extension WebKit loaded, as the settings list it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Extension {
    /// The folder it lives in, under Sail's `extensions` folder.
    pub id: String,
    pub name: String,
    pub version: String,
    pub description: String,
    /// What WebKit found wrong in it, if it still loaded.
    pub problems: Vec<String>,
    /// It has a page of settings of its own.
    pub has_options: bool,
}

/// An extension's button, for the tab shown.
#[derive(Clone, Debug)]
pub struct Action {
    pub extension: String,
    /// What the button says when the pointer rests on it.
    pub label: String,
    /// A few characters over the icon, a count for instance.
    pub badge: String,
    pub enabled: bool,
    /// The icon as PNG, made for 16 points at twice the pixels.
    pub icon: Option<Rc<Vec<u8>>>,
}

/// Whether this macOS has WebKit's extensions.
pub fn supported() -> bool {
    AnyClass::get(c"WKWebExtensionController").is_some()
}

fn controller(mtm: MainThreadMarker) -> Option<Retained<WKWebExtensionController>> {
    if !supported() {
        return None;
    }
    CONTROLLER.with(|controller| {
        controller
            .borrow_mut()
            .get_or_insert_with(|| unsafe {
                let configuration = WKWebExtensionControllerConfiguration::defaultConfiguration(mtm);
                let controller = WKWebExtensionController::initWithConfiguration(
                    WKWebExtensionController::alloc(mtm),
                    &configuration,
                );
                let delegate: Retained<ControllerDelegate> =
                    msg_send![super(ControllerDelegate::alloc(mtm).set_ivars(())), init];
                controller.setDelegate(Some(ProtocolObject::from_ref(&*delegate)));
                DELEGATE.with(|kept| *kept.borrow_mut() = Some(delegate));
                watch_commands();
                controller
            })
            .clone()
            .into()
    })
}

thread_local! {
    /// The watcher of the keys, for the extensions' shortcuts.
    static COMMANDS: RefCell<Option<Retained<AnyObject>>> = const { RefCell::new(None) };
}

/// The extensions' keyboard shortcuts (`commands` in their manifest): a key
/// one of them takes runs its command, whoever has the keyboard.
fn watch_commands() {
    let block = RcBlock::new(|event: NonNull<objc2_app_kit::NSEvent>| -> *mut objc2_app_kit::NSEvent {
        // SAFETY: AppKit passes the event alive for the call.
        let event_ref = unsafe { event.as_ref() };
        let taken = CONTROLLER.with(|controller| {
            controller.try_borrow().ok().and_then(|controller| {
                controller.as_ref().map(|controller| {
                    unsafe { controller.extensionContexts() }
                        .iter()
                        .any(|context| unsafe { context.performCommandForEvent(event_ref) })
                })
            })
        });
        if taken == Some(true) { null_mut() } else { event.as_ptr() }
    });
    let monitor = unsafe {
        objc2_app_kit::NSEvent::addLocalMonitorForEventsMatchingMask_handler(
            objc2_app_kit::NSEventMask::KeyDown,
            &block,
        )
    };
    COMMANDS.with(|commands| *commands.borrow_mut() = monitor);
}

/// The permissions granted to an extension at its request, as Sail keeps
/// them: `permission <name>` or `pattern <match pattern>`.
pub fn granted(id: &str) -> Vec<String> {
    let Some(dir) = FOLDERS.with(|folders| folders.borrow().get(id).cloned()) else { return Vec::new() };
    std::fs::read_to_string(dir.join(GRANTED_FILE))
        .map(|text| text.lines().filter(|line| !line.trim().is_empty()).map(str::to_string).collect())
        .unwrap_or_default()
}

/// Takes back a permission granted at the extension's request.
pub fn revoke(id: &str, line: &str) {
    let Some(context) = context(id) else { return };
    let Some(mtm) = MainThreadMarker::new() else { return };
    let unknown = WKWebExtensionContextPermissionStatus::Unknown;
    if let Some(permission) = line.strip_prefix("permission ") {
        unsafe { context.setPermissionStatus_forPermission(unknown, &NSString::from_str(permission)) };
    } else if let Some(pattern) = line.strip_prefix("pattern ")
        && let Some(pattern) = unsafe { WKWebExtensionMatchPattern::matchPatternWithString(&NSString::from_str(pattern), mtm) }
    {
        unsafe { context.setPermissionStatus_forMatchPattern(unknown, &pattern) };
    }
    let Some(dir) = FOLDERS.with(|folders| folders.borrow().get(id).cloned()) else { return };
    let kept: Vec<String> = granted(id).into_iter().filter(|kept| kept != line).collect();
    let _ = std::fs::write(dir.join(GRANTED_FILE), kept.join("\n") + "\n");
}

/// Whether the extension may read and change every site.
pub fn has_all_sites(id: &str) -> bool {
    context(id).is_some_and(|context| unsafe { context.hasAccessToAllURLs() })
}

/// Gives the extension every site, or takes that back.
pub fn set_all_sites(id: &str, allowed: bool) {
    let Some(context) = context(id) else { return };
    let line = format!("pattern {ALL_URLS}");
    if allowed {
        set_pattern(&context, ALL_URLS, WKWebExtensionContextPermissionStatus::GrantedExplicitly);
        remember(&context, [line]);
    } else {
        set_pattern(&context, ALL_URLS, WKWebExtensionContextPermissionStatus::Unknown);
        revoke(id, &line);
    }
}

/// Lets the extensions reach the page made with `config`.
pub(crate) fn attach(config: &WKWebViewConfiguration, mtm: MainThreadMarker) {
    if let Some(controller) = controller(mtm) {
        unsafe { config.setWebExtensionController(Some(&controller)) };
    }
}

/// The configuration a page of an extension needs (its options, a page it
/// opens in a tab), or `None` for any other address.
pub(crate) fn configuration_for(url: &str, mtm: MainThreadMarker) -> Option<Retained<WKWebViewConfiguration>> {
    if !url.starts_with("webkit-extension://") {
        return None;
    }
    let controller = controller(mtm)?;
    let url = unsafe { NSURL::URLWithString(&NSString::from_str(url)) }?;
    let context = unsafe { controller.extensionContextForURL(&url) }?;
    unsafe { context.webViewConfiguration() }
}

/// Whether a loaded extension serves this address.
pub fn serves(url: &str) -> bool {
    MainThreadMarker::new().is_some_and(|mtm| configuration_for(url, mtm).is_some())
}

/// What Sail does when an extension changes its button: called on the main
/// thread, at any time, so it should only schedule a redraw.
pub fn on_change(callback: impl Fn() + 'static) {
    ON_CHANGE.with(|on_change| *on_change.borrow_mut() = Some(Rc::new(callback)));
}

fn changed(extension: &str) {
    let change = NEXT_CHANGE.with(|next| next.replace(next.get() + 1));
    CHANGES.with(|changes| changes.borrow_mut().insert(extension.to_string(), change));
    let callback = ON_CHANGE.with(|on_change| on_change.borrow().clone());
    if let Some(callback) = callback {
        callback();
    }
}

/// Loads the extension in `dir` (a folder with its `manifest.json`), grants
/// it what its manifest asks for, as Chrome does when one is installed, and
/// tells `done` what it is.
pub fn load(dir: &Path, id: &str, done: impl FnOnce(Result<Extension, String>) + 'static) {
    let Some(mtm) = MainThreadMarker::new() else { return };
    let Some(controller) = controller(mtm) else {
        return done(Err("Questa versione di macOS non ha le estensioni di WebKit (serve macOS 15.4).".into()));
    };
    FOLDERS.with(|folders| folders.borrow_mut().insert(id.to_string(), dir.to_path_buf()));
    // What WebKit lacks of Chrome's API, added to the extension's pages and
    // background before they run.
    if let Err(error) = sail_core::extension_compat::prepare(dir) {
        eprintln!("sail: extension {id}: {error}");
    }
    let url = NSURL::fileURLWithPath_isDirectory(&NSString::from_str(&dir.to_string_lossy()), true);
    let id = id.to_string();
    let dir = dir.to_path_buf();
    let done = RefCell::new(Some(done));
    let handler = RcBlock::new(move |extension: *mut WKWebExtension, error: *mut NSError| {
        let Some(done) = done.borrow_mut().take() else { return };
        // SAFETY: WebKit passes the extension, or an error, alive.
        let Some(extension) = (unsafe { extension.as_ref() }) else {
            let reason = unsafe { error.as_ref() }
                .map(error_text)
                .unwrap_or_else(|| "Estensione non valida.".into());
            return done(Err(reason));
        };
        done(start(&controller, extension, &id, &dir, mtm));
    });
    unsafe { WKWebExtension::extensionWithResourceBaseURL_completionHandler(&url, &handler, mtm) };
}

fn start(
    controller: &WKWebExtensionController,
    extension: &WKWebExtension,
    id: &str,
    dir: &Path,
    mtm: MainThreadMarker,
) -> Result<Extension, String> {
    unsafe {
        let context = WKWebExtensionContext::contextForExtension(extension);
        context.setUniqueIdentifier(&NSString::from_str(id));
        // WebKit picks a new address for the extension's pages at each
        // launch; a steady one lets their tabs open again.
        if let Some(host) = sail_core::extensions::page_host(id)
            && let Some(base) = NSURL::URLWithString(&NSString::from_str(&format!("webkit-extension://{host}/")))
            && controller.extensionContextForURL(&base).is_none()
        {
            context.setBaseURL(&base);
        }
        context.setInspectable(true);
        for permission in extension.requestedPermissions().iter() {
            context.setPermissionStatus_forPermission(
                WKWebExtensionContextPermissionStatus::GrantedExplicitly,
                &permission,
            );
        }
        for pattern in extension.allRequestedMatchPatterns().iter() {
            context.setPermissionStatus_forMatchPattern(
                WKWebExtensionContextPermissionStatus::GrantedExplicitly,
                &pattern,
            );
        }
        grant_remembered(&context, dir, mtm);
        controller
            .loadExtensionContext_error(&context)
            .map_err(|error| error_text(&error))?;
        if std::env::var_os("SAIL_DEBUG").is_some() {
            eprintln!(
                "sail: extension {id} at {}, options {:?}",
                context.baseURL().absoluteString().map(|url| url.to_string()).unwrap_or_default(),
                context.optionsPageURL().and_then(|url| url.absoluteString()).map(|url| url.to_string())
            );
        }
        let text = |value: Option<Retained<NSString>>| value.map(|value| value.to_string()).unwrap_or_default();
        Ok(Extension {
            id: id.to_string(),
            name: text(extension.displayName()),
            version: text(extension.displayVersion()),
            description: text(extension.displayDescription()),
            problems: extension
                .errors()
                .iter()
                .map(|error| error_text(&error))
                .collect(),
            has_options: context.optionsPageURL().is_some(),
        })
    }
}

/// Takes an extension out of every page.
pub fn unload(id: &str) {
    let Some(context) = context(id) else { return };
    let Some(mtm) = MainThreadMarker::new() else { return };
    let Some(controller) = controller(mtm) else { return };
    let _ = unsafe { controller.unloadExtensionContext_error(&context) };
    FOLDERS.with(|folders| folders.borrow_mut().remove(id));
    ICONS.with(|icons| icons.borrow_mut().remove(id));
    changed(id);
}

fn context(id: &str) -> Option<Retained<WKWebExtensionContext>> {
    let mtm = MainThreadMarker::new()?;
    let controller = controller(mtm)?;
    unsafe { controller.extensionContexts() }
        .iter()
        .find(|context| unsafe { context.uniqueIdentifier() }.to_string() == id)
}

fn id_of(context: &WKWebExtensionContext) -> String {
    unsafe { context.uniqueIdentifier() }.to_string()
}

fn name_of(context: &WKWebExtensionContext) -> String {
    unsafe { context.webExtension().displayName() }
        .map(|name| name.to_string())
        .unwrap_or_else(|| "Un'estensione".into())
}

/// What went wrong with the app the extension talks to, if anything: macOS
/// refused to let Sail start it, for instance.
pub fn warning(id: &str) -> Option<String> {
    native::warning(id)
}

/// Tells the user, on the window in front, that an extension cannot work.
fn warn_user(id: &str, why: &str) {
    let Some(window) = tabs::focused_host().and_then(|host| host.window()) else { return };
    let name = context(id).map(|context| name_of(&context)).unwrap_or_else(|| id.to_string());
    let message = format!("{why}\n\nSail non lo avvierà più. Se l'estensione non ti serve, toglila da Impostazioni → Estensioni.");
    dialogs::show_alert(&window, &format!("«{name}» non funziona in Sail"), &message, || {});
}

/// Opens an extension's page of settings: in a dialog over the window of
/// `host`, as Chrome, or in a tab if the extension wants one.
pub fn open_options(id: &str, host: Option<NonNull<c_void>>) {
    if let Some(context) = context(id) {
        options::open(&context, host);
    }
}

/// Adds, at the end of a page's right-click menu, the items the
/// extensions offer for its tab (`contextMenus`).
pub(crate) fn add_menu_items(web_view: &objc2_web_kit::WKWebView, menu: &objc2_app_kit::NSMenu) {
    let Some(mtm) = MainThreadMarker::new() else { return };
    let Some(controller) = controller(mtm) else { return };
    let Some(tab) = tabs::tab_for_view(web_view) else { return };
    let mut first = true;
    for context in unsafe { controller.extensionContexts() }.iter() {
        let items = unsafe { context.menuItemsForTab(&tab) };
        if items.is_empty() {
            continue;
        }
        if first {
            menu.addItem(&objc2_app_kit::NSMenuItem::separatorItem(mtm));
            first = false;
        }
        for item in items.iter() {
            menu.addItem(&item);
        }
    }
}

// MARK: Buttons and popups

/// The buttons of the extensions that have one, for `tab`, by name.
pub fn actions(tab: Option<TabId>) -> Vec<Action> {
    let Some(mtm) = MainThreadMarker::new() else { return Vec::new() };
    let Some(controller) = controller(mtm) else { return Vec::new() };
    let tab_object = tab.and_then(tabs::tab_object);
    let mut actions: Vec<(String, Action)> = unsafe { controller.extensionContexts() }
        .iter()
        .filter_map(|context| {
            let action = unsafe { context.actionForTab(tab_object.as_deref()) }?;
            let extension = id_of(&context);
            let icon = icon(&extension, tab, &action);
            Some((
                name_of(&context).to_lowercase(),
                Action {
                    label: unsafe { action.label() }.to_string(),
                    badge: unsafe { action.badgeText() }.to_string(),
                    enabled: unsafe { action.isEnabled() },
                    icon,
                    extension,
                },
            ))
        })
        .collect();
    actions.sort_by(|a, b| a.0.cmp(&b.0));
    actions.into_iter().map(|(_, action)| action).collect()
}

/// The icon of an extension's button, made again only after it changed.
fn icon(extension: &str, tab: Option<TabId>, action: &WKWebExtensionAction) -> Option<Rc<Vec<u8>>> {
    let change = CHANGES.with(|changes| changes.borrow().get(extension).copied().unwrap_or(0));
    let cached = ICONS.with(|icons| {
        let icons = icons.borrow();
        let (made_at, by_tab) = icons.get(extension)?;
        if *made_at != change {
            return None;
        }
        by_tab.get(&tab).cloned()
    });
    if let Some(icon) = cached {
        return icon;
    }
    let icon = unsafe { action.iconForSize(NSSize::new(32., 32.)) }
        .and_then(|image| png(&image))
        .map(Rc::new);
    ICONS.with(|icons| {
        let mut icons = icons.borrow_mut();
        let entry = icons.entry(extension.to_string()).or_insert_with(|| (change, HashMap::new()));
        if entry.0 != change {
            *entry = (change, HashMap::new());
        }
        entry.1.insert(tab, icon.clone());
    });
    icon
}

pub(crate) fn png(image: &NSImage) -> Option<Vec<u8>> {
    let tiff = image.TIFFRepresentation()?;
    let bitmap = NSBitmapImageRep::imageRepWithData(&tiff)?;
    let png = unsafe { bitmap.representationUsingType_properties(NSBitmapImageFileType::PNG, &NSDictionary::new()) }?;
    Some(png.to_vec())
}

/// A click on an extension's button: its popup opens under `rect` (the
/// button, from the top left of the window's view `host`), or beside it
/// with `beside`, or the extension hears the click. A click while its
/// popup is open closes it.
pub fn perform_action(extension: &str, tab: Option<TabId>, host: NonNull<c_void>, rect: [f64; 4], beside: bool) {
    let Some(context) = context(extension) else { return };
    // The popup closes on the press outside it, before the click arrives:
    // a click that just closed it should not open it again.
    let just_closed = POPUP_CLOSED.with(|closed| {
        closed
            .borrow()
            .get(extension)
            .is_some_and(|at| at.elapsed() < Duration::from_millis(300))
    });
    if just_closed {
        return;
    }
    // SAFETY: Sail passes its window's live view.
    let Some(host) = (unsafe { Retained::retain(host.as_ptr().cast::<NSView>()) }) else { return };
    ANCHOR.with(|anchor| *anchor.borrow_mut() = Some((host, rect, beside)));
    let tab = tab.and_then(tabs::tab_object);
    unsafe { context.performActionForTab(tab.as_deref()) };
}

/// Shows an action's popup below the button that asked for it, or at the
/// top of the window in front when the extension opened it itself.
fn present_popup(action: &WKWebExtensionAction, extension: &str) {
    let Some(popover) = (unsafe { action.popupPopover() }) else { return };
    let anchor = ANCHOR.with(|anchor| anchor.borrow_mut().take());
    let (view, [x, y, width, height], beside) = match anchor {
        Some(anchor) => anchor,
        None => {
            let Some(view) = tabs::focused_host() else { return };
            let width = view.bounds().size.width;
            (view, [width / 2. - 1., 8., 2., 28.], false)
        }
    };
    let flipped = view.isFlipped();
    let y = if flipped { y } else { view.bounds().size.height - y - height };
    let edge = match (beside, flipped) {
        (true, _) => NSRectEdge::MaxX,
        (false, true) => NSRectEdge::MaxY,
        (false, false) => NSRectEdge::MinY,
    };
    popover.setBehavior(NSPopoverBehavior::Transient);
    if let Some(dark) = NSAppearance::appearanceNamed(unsafe { NSAppearanceNameDarkAqua }) {
        popover.setAppearance(Some(&dark));
    }
    watch_closing(&popover, extension);
    popover.showRelativeToRect_ofView_preferredEdge(
        NSRect::new(NSPoint::new(x, y), NSSize::new(width, height)),
        &view,
        edge,
    );
}

/// Notes when the popup closes, so the click that closed it does not open
/// it again.
fn watch_closing(popover: &Retained<NSPopover>, extension: &str) {
    let watched = WATCHED.with(|watched| {
        watched
            .borrow()
            .iter()
            .any(|(other, _)| Retained::as_ptr(other) == Retained::as_ptr(popover))
    });
    if watched {
        return;
    }
    let extension = extension.to_string();
    let block = RcBlock::new(move |_: NonNull<NSNotification>| {
        POPUP_CLOSED.with(|closed| closed.borrow_mut().insert(extension.clone(), Instant::now()));
    });
    let object: &AnyObject = popover;
    let observer = unsafe {
        NSNotificationCenter::defaultCenter().addObserverForName_object_queue_usingBlock(
            Some(NSPopoverWillCloseNotification),
            Some(object),
            None,
            &block,
        )
    };
    WATCHED.with(|watched| watched.borrow_mut().push((popover.clone(), observer)));
}

// MARK: Permissions asked later

/// What a permission lets an extension do, as Sail asks about it.
fn describe_permission(permission: &str) -> String {
    match permission {
        "tabs" => "vedere le schede aperte e i loro indirizzi".into(),
        "history" => "leggere e cambiare la cronologia".into(),
        "bookmarks" => "leggere e cambiare i preferiti".into(),
        "downloads" => "gestire i download".into(),
        "cookies" => "leggere e cambiare i cookie".into(),
        "clipboardRead" => "leggere quello che copi".into(),
        "clipboardWrite" => "scrivere negli appunti".into(),
        "notifications" => "mostrare notifiche".into(),
        "webNavigation" => "vedere le pagine che apri".into(),
        "scripting" => "inserire codice nelle pagine".into(),
        "geolocation" => "conoscere la tua posizione".into(),
        other => format!("usare «{other}»"),
    }
}

fn describe_sites(hosts: &[String]) -> String {
    if hosts.iter().any(|host| host == "*") {
        return "leggere e cambiare i dati di tutti i siti".into();
    }
    let mut hosts = hosts.to_vec();
    hosts.sort();
    hosts.dedup();
    let shown: Vec<&str> = hosts.iter().take(4).map(String::as_str).collect();
    let more = hosts.len().saturating_sub(shown.len());
    let mut sites = shown.join(", ");
    if more > 0 {
        sites.push_str(&format!(" e altri {more}"));
    }
    format!("leggere e cambiare i dati su {sites}")
}

/// How the user answered a question about permissions.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Answer {
    Allow,
    /// Every site, so the extension stops asking site by site.
    Everywhere,
    Deny,
}

/// Asks the user, on the window in front, whether the extension may have
/// what it asks for; `everywhere` adds the answer for every site. No
/// window, no permission.
fn ask(context: &WKWebExtensionContext, wishes: &[String], everywhere: bool, done: impl FnOnce(Answer) + 'static) {
    let window = tabs::focused_host().and_then(|host| unsafe { host.window() });
    let Some(window) = window else { return done(Answer::Deny) };
    let title = format!("«{}» chiede altri permessi", name_of(context));
    let mut message = String::from("Vorrebbe:");
    for wish in wishes {
        message.push_str("\n• ");
        message.push_str(wish);
    }
    let buttons: &[&str] = if everywhere {
        &["Consenti", "Consenti su tutti i siti", "Non consentire"]
    } else {
        &["Consenti", "Non consentire"]
    };
    dialogs::choose_among(&window, &title, &message, buttons, move |chosen| {
        done(match chosen {
            Some(0) => Answer::Allow,
            Some(1) if everywhere => Answer::Everywhere,
            _ => Answer::Deny,
        })
    });
}

thread_local! {
    /// Questions waiting for the one on screen to be answered.
    static QUESTIONS: RefCell<VecDeque<Box<dyn FnOnce()>>> = RefCell::default();
    static ASKING: Cell<bool> = const { Cell::new(false) };
}

/// Puts a question in line. One shows at a time, and each looks again at
/// what was granted meanwhile, so the same site is not asked about twice.
fn queue(question: impl FnOnce() + 'static) {
    QUESTIONS.with(|questions| questions.borrow_mut().push_back(Box::new(question)));
    if !ASKING.get() {
        next_question();
    }
}

/// Starts the next question in line: each calls it once answered.
fn next_question() {
    let next = QUESTIONS.with(|questions| questions.borrow_mut().pop_front());
    ASKING.set(next.is_some());
    if let Some(question) = next {
        question();
    }
}

fn is_granted(status: WKWebExtensionContextPermissionStatus) -> bool {
    status == WKWebExtensionContextPermissionStatus::GrantedExplicitly
        || status == WKWebExtensionContextPermissionStatus::GrantedImplicitly
}

fn is_denied(status: WKWebExtensionContextPermissionStatus) -> bool {
    status == WKWebExtensionContextPermissionStatus::DeniedExplicitly
        || status == WKWebExtensionContextPermissionStatus::DeniedImplicitly
}

/// Splits what an extension asks for into what it already has and what is
/// still to ask about; what was refused before is left out of both.
fn sort_out<T: Message>(
    asked: Vec<Retained<T>>,
    status: impl Fn(&T) -> WKWebExtensionContextPermissionStatus,
) -> (Vec<Retained<T>>, Vec<Retained<T>>) {
    let mut granted = Vec::new();
    let mut open = Vec::new();
    for item in asked {
        let item_status = status(&item);
        if is_granted(item_status) {
            granted.push(item);
        } else if !is_denied(item_status) {
            open.push(item);
        }
    }
    (granted, open)
}

fn set_pattern(context: &WKWebExtensionContext, pattern: &str, status: WKWebExtensionContextPermissionStatus) {
    let Some(mtm) = MainThreadMarker::new() else { return };
    if let Some(pattern) = unsafe { WKWebExtensionMatchPattern::matchPatternWithString(&NSString::from_str(pattern), mtm) } {
        unsafe { context.setPermissionStatus_forMatchPattern(status, &pattern) };
    }
}

/// `permissions.request`, for permissions such as `history`.
fn ask_permissions(
    permissions: Vec<Retained<WKWebExtensionPermission>>,
    context: Retained<WKWebExtensionContext>,
    completion: RcBlock<dyn Fn(NonNull<NSSet<WKWebExtensionPermission>>, *mut NSDate)>,
) {
    queue(move || {
        let (mut allowed, open) = sort_out(permissions, |permission| unsafe {
            context.permissionStatusForPermission(permission)
        });
        let finish = move |allowed: Vec<Retained<WKWebExtensionPermission>>| {
            let set = NSSet::from_retained_slice(&allowed);
            completion.call((NonNull::from(&*set), null_mut()));
            next_question();
        };
        if open.is_empty() {
            return finish(allowed);
        }
        let names: Vec<String> = open.iter().map(|permission| permission.to_string()).collect();
        let wishes: Vec<String> = names.iter().map(|name| describe_permission(name)).collect();
        let asker = context.clone();
        ask(&asker, &wishes, false, move |answer| {
            if answer == Answer::Deny {
                for permission in &open {
                    let denied = WKWebExtensionContextPermissionStatus::DeniedExplicitly;
                    unsafe { context.setPermissionStatus_forPermission(denied, permission) };
                }
            } else {
                remember(&context, names.iter().map(|name| format!("permission {name}")));
                allowed.extend(open);
            }
            finish(allowed);
        });
    });
}

/// Access to the pages at some addresses, such as the tabs' own.
fn ask_urls(
    urls: Vec<Retained<NSURL>>,
    context: Retained<WKWebExtensionContext>,
    completion: RcBlock<dyn Fn(NonNull<NSSet<NSURL>>, *mut NSDate)>,
) {
    queue(move || {
        let (mut allowed, open) = sort_out(urls, |url| unsafe { context.permissionStatusForURL(url) });
        let finish = move |allowed: Vec<Retained<NSURL>>| {
            let set = NSSet::from_retained_slice(&allowed);
            completion.call((NonNull::from(&*set), null_mut()));
            next_question();
        };
        if open.is_empty() {
            return finish(allowed);
        }
        let mut hosts: Vec<String> = open
            .iter()
            .filter_map(|url| unsafe { url.host() })
            .map(|host| host.to_string())
            .collect();
        hosts.sort();
        hosts.dedup();
        let asker = context.clone();
        ask(&asker, &[describe_sites(&hosts)], true, move |answer| {
            let granted = WKWebExtensionContextPermissionStatus::GrantedExplicitly;
            let patterns: Vec<String> = match answer {
                Answer::Everywhere => vec![ALL_URLS.to_string()],
                _ => hosts.iter().map(|host| format!("*://{host}/*")).collect(),
            };
            if answer == Answer::Deny {
                for pattern in &patterns {
                    set_pattern(&context, pattern, WKWebExtensionContextPermissionStatus::DeniedExplicitly);
                }
            } else {
                // The whole site, not only these addresses: its other pages
                // are not asked about again.
                for pattern in &patterns {
                    set_pattern(&context, pattern, granted);
                }
                remember(&context, patterns.iter().map(|pattern| format!("pattern {pattern}")));
                allowed.extend(open);
            }
            finish(allowed);
        });
    });
}

/// `permissions.request` for sites, as match patterns.
fn ask_patterns(
    patterns: Vec<Retained<WKWebExtensionMatchPattern>>,
    context: Retained<WKWebExtensionContext>,
    completion: RcBlock<dyn Fn(NonNull<NSSet<WKWebExtensionMatchPattern>>, *mut NSDate)>,
) {
    queue(move || {
        let (mut allowed, open) = sort_out(patterns, |pattern| unsafe {
            context.permissionStatusForMatchPattern(pattern)
        });
        let finish = move |allowed: Vec<Retained<WKWebExtensionMatchPattern>>| {
            let set = NSSet::from_retained_slice(&allowed);
            completion.call((NonNull::from(&*set), null_mut()));
            next_question();
        };
        if open.is_empty() {
            return finish(allowed);
        }
        let hosts: Vec<String> = open.iter().map(|pattern| pattern_host(pattern)).collect();
        let everywhere = !hosts.iter().any(|host| host == "*");
        let strings: Vec<String> = open.iter().map(|pattern| unsafe { pattern.string() }.to_string()).collect();
        let asker = context.clone();
        ask(&asker, &[describe_sites(&hosts)], everywhere, move |answer| {
            match answer {
                Answer::Deny => {
                    for pattern in &open {
                        let denied = WKWebExtensionContextPermissionStatus::DeniedExplicitly;
                        unsafe { context.setPermissionStatus_forMatchPattern(denied, pattern) };
                    }
                }
                Answer::Everywhere => {
                    set_pattern(&context, ALL_URLS, WKWebExtensionContextPermissionStatus::GrantedExplicitly);
                    remember(&context, [format!("pattern {ALL_URLS}")]);
                    allowed.extend(open);
                }
                Answer::Allow => {
                    remember(&context, strings.into_iter().map(|pattern| format!("pattern {pattern}")));
                    allowed.extend(open);
                }
            }
            finish(allowed);
        });
    });
}

/// Adds the granted permissions to the extension's folder, for the next
/// launches.
fn remember(context: &WKWebExtensionContext, lines: impl IntoIterator<Item = String>) {
    let id = id_of(context);
    let Some(dir) = FOLDERS.with(|folders| folders.borrow().get(&id).cloned()) else { return };
    let path = dir.join(GRANTED_FILE);
    let mut kept: Vec<String> = std::fs::read_to_string(&path)
        .map(|text| text.lines().map(str::to_string).collect())
        .unwrap_or_default();
    for line in lines {
        if !kept.contains(&line) {
            kept.push(line);
        }
    }
    let _ = std::fs::write(&path, kept.join("\n") + "\n");
}

/// Grants again what the user granted the extension at earlier launches.
fn grant_remembered(context: &WKWebExtensionContext, dir: &Path, mtm: MainThreadMarker) {
    let Ok(text) = std::fs::read_to_string(dir.join(GRANTED_FILE)) else { return };
    for line in text.lines() {
        let granted = WKWebExtensionContextPermissionStatus::GrantedExplicitly;
        if let Some(permission) = line.strip_prefix("permission ") {
            unsafe { context.setPermissionStatus_forPermission(granted, &NSString::from_str(permission)) };
        } else if let Some(pattern) = line.strip_prefix("pattern ")
            && let Some(pattern) =
                unsafe { WKWebExtensionMatchPattern::matchPatternWithString(&NSString::from_str(pattern), mtm) }
        {
            unsafe { context.setPermissionStatus_forMatchPattern(granted, &pattern) };
        }
    }
}

fn pattern_host(pattern: &WKWebExtensionMatchPattern) -> String {
    unsafe {
        if pattern.matchesAllURLs() || pattern.matchesAllHosts() {
            return "*".into();
        }
        pattern.host().map(|host| host.to_string()).unwrap_or_default()
    }
}

define_class!(
    /// What Sail answers WebKit about its windows, its tabs, the popups and
    /// the permissions the extensions ask for later.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "SailExtensionsDelegate"]
    struct ControllerDelegate;

    unsafe impl NSObjectProtocol for ControllerDelegate {}

    unsafe impl WKWebExtensionControllerDelegate for ControllerDelegate {
        #[unsafe(method_id(webExtensionController:openWindowsForExtensionContext:))]
        fn open_windows(
            &self,
            _controller: &WKWebExtensionController,
            _context: &WKWebExtensionContext,
        ) -> Retained<objc2_foundation::NSArray<ProtocolObject<dyn WKWebExtensionWindow>>> {
            tabs::open_windows()
        }

        #[unsafe(method_id(webExtensionController:focusedWindowForExtensionContext:))]
        fn focused_window(
            &self,
            _controller: &WKWebExtensionController,
            _context: &WKWebExtensionContext,
        ) -> Option<Retained<ProtocolObject<dyn WKWebExtensionWindow>>> {
            tabs::focused_window()
        }

        #[unsafe(method(webExtensionController:openNewTabUsingConfiguration:forExtensionContext:completionHandler:))]
        fn open_new_tab(
            &self,
            _controller: &WKWebExtensionController,
            configuration: &WKWebExtensionTabConfiguration,
            _context: &WKWebExtensionContext,
            completion: &DynBlock<dyn Fn(*mut ProtocolObject<dyn WKWebExtensionTab>, *mut NSError)>,
        ) {
            tabs::open_tab(configuration, completion.copy());
        }

        #[unsafe(method(webExtensionController:openNewWindowUsingConfiguration:forExtensionContext:completionHandler:))]
        fn open_new_window(
            &self,
            _controller: &WKWebExtensionController,
            configuration: &WKWebExtensionWindowConfiguration,
            _context: &WKWebExtensionContext,
            completion: &DynBlock<dyn Fn(*mut ProtocolObject<dyn WKWebExtensionWindow>, *mut NSError)>,
        ) {
            tabs::open_window(configuration, completion.copy());
        }

        #[unsafe(method(webExtensionController:promptForPermissions:inTab:forExtensionContext:completionHandler:))]
        fn prompt_for_permissions(
            &self,
            _controller: &WKWebExtensionController,
            permissions: &NSSet<WKWebExtensionPermission>,
            _tab: Option<&ProtocolObject<dyn WKWebExtensionTab>>,
            context: &WKWebExtensionContext,
            completion: &DynBlock<dyn Fn(NonNull<NSSet<WKWebExtensionPermission>>, *mut NSDate)>,
        ) {
            ask_permissions(permissions.iter().collect(), context.retain(), completion.copy());
        }

        #[unsafe(method(webExtensionController:promptForPermissionToAccessURLs:inTab:forExtensionContext:completionHandler:))]
        fn prompt_for_urls(
            &self,
            _controller: &WKWebExtensionController,
            urls: &NSSet<NSURL>,
            _tab: Option<&ProtocolObject<dyn WKWebExtensionTab>>,
            context: &WKWebExtensionContext,
            completion: &DynBlock<dyn Fn(NonNull<NSSet<NSURL>>, *mut NSDate)>,
        ) {
            ask_urls(urls.iter().collect(), context.retain(), completion.copy());
        }

        #[unsafe(method(webExtensionController:promptForPermissionMatchPatterns:inTab:forExtensionContext:completionHandler:))]
        fn prompt_for_patterns(
            &self,
            _controller: &WKWebExtensionController,
            patterns: &NSSet<WKWebExtensionMatchPattern>,
            _tab: Option<&ProtocolObject<dyn WKWebExtensionTab>>,
            context: &WKWebExtensionContext,
            completion: &DynBlock<dyn Fn(NonNull<NSSet<WKWebExtensionMatchPattern>>, *mut NSDate)>,
        ) {
            ask_patterns(patterns.iter().collect(), context.retain(), completion.copy());
        }

        #[unsafe(method(webExtensionController:didUpdateAction:forExtensionContext:))]
        fn did_update_action(
            &self,
            _controller: &WKWebExtensionController,
            _action: &WKWebExtensionAction,
            context: &WKWebExtensionContext,
        ) {
            changed(&id_of(context));
        }

        /// `runtime.sendNativeMessage`: to the app the extension names.
        #[unsafe(method(webExtensionController:sendMessage:toApplicationWithIdentifier:forExtensionContext:replyHandler:))]
        fn send_native_message(
            &self,
            _controller: &WKWebExtensionController,
            message: &AnyObject,
            application: Option<&NSString>,
            context: &WKWebExtensionContext,
            reply: &DynBlock<dyn Fn(*mut AnyObject, *mut NSError)>,
        ) {
            native::send(message, application, &id_of(context), reply);
        }

        /// `runtime.connectNative`: a connection to the app that stays.
        #[unsafe(method(webExtensionController:connectUsingMessagePort:forExtensionContext:completionHandler:))]
        fn connect_native(
            &self,
            _controller: &WKWebExtensionController,
            port: &objc2_web_kit::WKWebExtensionMessagePort,
            context: &WKWebExtensionContext,
            completion: &DynBlock<dyn Fn(*mut NSError)>,
        ) {
            native::connect(port, &id_of(context), completion);
        }

        /// `runtime.openOptionsPage`.
        #[unsafe(method(webExtensionController:openOptionsPageForExtensionContext:completionHandler:))]
        fn open_options_page(
            &self,
            _controller: &WKWebExtensionController,
            context: &WKWebExtensionContext,
            completion: &DynBlock<dyn Fn(*mut NSError)>,
        ) {
            options::open(context, None);
            completion.call((null_mut(),));
        }

        #[unsafe(method(webExtensionController:presentPopupForAction:forExtensionContext:completionHandler:))]
        fn present_popup_for_action(
            &self,
            _controller: &WKWebExtensionController,
            action: &WKWebExtensionAction,
            context: &WKWebExtensionContext,
            completion: &DynBlock<dyn Fn(*mut NSError)>,
        ) {
            present_popup(action, &id_of(context));
            completion.call((null_mut(),));
        }
    }
);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_sites_asked_for_are_named_briefly() {
        assert_eq!(describe_sites(&["*".into()]), "leggere e cambiare i dati di tutti i siti");
        assert_eq!(
            describe_sites(&["b.com".into(), "a.com".into(), "a.com".into()]),
            "leggere e cambiare i dati su a.com, b.com"
        );
        let many: Vec<String> = (1..=6).map(|n| format!("{n}.it")).collect();
        assert_eq!(describe_sites(&many), "leggere e cambiare i dati su 1.it, 2.it, 3.it, 4.it e altri 2");
        assert_eq!(describe_permission("tabs"), "vedere le schede aperte e i loro indirizzi");
        assert_eq!(describe_permission("alarms"), "usare «alarms»");
    }
}
