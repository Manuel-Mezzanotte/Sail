//! Web extensions, through WebKit's own support (macOS 15.4 and later): one
//! controller for the whole app, attached to every page's configuration,
//! and a context for each extension loaded into it.

#![allow(unused_unsafe)]

use std::cell::RefCell;
use std::path::Path;

use block2::RcBlock;
use objc2::rc::Retained;
use objc2::runtime::AnyClass;
use objc2::{MainThreadMarker, MainThreadOnly};
use objc2_foundation::{NSError, NSString, NSURL};
use objc2_web_kit::{
    WKWebExtension, WKWebExtensionContext, WKWebExtensionContextPermissionStatus,
    WKWebExtensionController, WKWebExtensionControllerConfiguration, WKWebViewConfiguration,
};

thread_local! {
    static CONTROLLER: RefCell<Option<Retained<WKWebExtensionController>>> = const { RefCell::new(None) };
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
                WKWebExtensionController::initWithConfiguration(
                    WKWebExtensionController::alloc(mtm),
                    &configuration,
                )
            })
            .clone()
            .into()
    })
}

/// Lets the extensions reach the page made with `config`.
pub(crate) fn attach(config: &WKWebViewConfiguration, mtm: MainThreadMarker) {
    if let Some(controller) = controller(mtm) {
        unsafe { config.setWebExtensionController(Some(&controller)) };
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
    let url = NSURL::fileURLWithPath_isDirectory(&NSString::from_str(&dir.to_string_lossy()), true);
    let id = id.to_string();
    let done = RefCell::new(Some(done));
    let handler = RcBlock::new(move |extension: *mut WKWebExtension, error: *mut NSError| {
        let Some(done) = done.borrow_mut().take() else { return };
        // SAFETY: WebKit passes the extension, or an error, alive.
        let Some(extension) = (unsafe { extension.as_ref() }) else {
            let reason = unsafe { error.as_ref() }
                .map(|error| error.localizedDescription().to_string())
                .unwrap_or_else(|| "Estensione non valida.".into());
            return done(Err(reason));
        };
        done(start(&controller, extension, &id, mtm));
    });
    unsafe { WKWebExtension::extensionWithResourceBaseURL_completionHandler(&url, &handler, mtm) };
}

fn start(
    controller: &WKWebExtensionController,
    extension: &WKWebExtension,
    id: &str,
    mtm: MainThreadMarker,
) -> Result<Extension, String> {
    let _ = mtm;
    unsafe {
        let context = WKWebExtensionContext::contextForExtension(extension);
        context.setUniqueIdentifier(&NSString::from_str(id));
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
        controller
            .loadExtensionContext_error(&context)
            .map_err(|error| error.localizedDescription().to_string())?;
        let text = |value: Option<Retained<NSString>>| value.map(|value| value.to_string()).unwrap_or_default();
        Ok(Extension {
            id: id.to_string(),
            name: text(extension.displayName()),
            version: text(extension.displayVersion()),
            description: text(extension.displayDescription()),
            problems: extension
                .errors()
                .iter()
                .map(|error| error.localizedDescription().to_string())
                .collect(),
        })
    }
}

/// Takes an extension out of every page.
pub fn unload(id: &str) {
    let Some(mtm) = MainThreadMarker::new() else { return };
    let Some(controller) = controller(mtm) else { return };
    unsafe {
        for context in controller.extensionContexts().iter() {
            if context.uniqueIdentifier().to_string() == id {
                let _ = controller.unloadExtensionContext_error(&context);
            }
        }
    }
}
