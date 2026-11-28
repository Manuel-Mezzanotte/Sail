//! An extension's page of settings. One made for a tab (`options_page`, or
//! `options_ui` with `open_in_tab`) opens in a tab; the others, as Chrome
//! shows them, in a dialog over the window, with the extension's icon and
//! name, as large as the page once it has loaded.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::ffi::c_void;
use std::ptr::NonNull;
use std::time::Duration;

use block2::RcBlock;
use dispatch2::{DispatchQueue, DispatchTime};
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, NSObject, NSObjectProtocol, ProtocolObject};
use objc2::{MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::{NSAlert, NSBox, NSBoxType, NSColor, NSModalResponse, NSTitlePosition, NSWindow};
use objc2_foundation::{NSError, NSPoint, NSRect, NSSize, NSString, NSURLRequest};
use objc2_web_kit::{
    WKNavigationAction, WKUIDelegate, WKWebExtensionContext, WKWebView, WKWebViewConfiguration, WKWindowFeatures,
};

use super::{FOLDERS, id_of, name_of, tabs};
use crate::dialogs;

/// The page's width at first, and the most it widens to for a wide page.
const WIDTH: f64 = 500.;
const WIDEST: f64 = 760.;
/// The least and the most the page is tall; a taller one scrolls.
const LEAST: f64 = 60.;
const TALLEST: f64 = 540.;
/// The page's own colour above and below it, as many pages start at their
/// top edge (in Chrome the dialog around them is that colour).
const MARGIN: f64 = 12.;
const RADIUS: f64 = 10.;
/// How often the page is measured while it loads, and for how long.
const EVERY: Duration = Duration::from_millis(50);
const TRIES: u32 = 60;
/// The page's size and colour once loaded: `width|height|colour`.
const MEASURE: &str = r#"(() => {
    if (document.readyState !== "complete") return "";
    const root = document.documentElement;
    const clear = (colour) => colour === "transparent" || /^rgba\(.*,\s*0\)$/.test(colour);
    let colour = getComputedStyle(root).backgroundColor;
    if (clear(colour) && document.body) colour = getComputedStyle(document.body).backgroundColor;
    return `${root.scrollWidth}|${root.scrollHeight}|${colour}`;
})()"#;

/// A page loading before its dialog shows. It loads already inside the
/// dialog, which shows once the page has its size.
struct Loading {
    alert: Retained<NSAlert>,
    frame: Retained<NSBox>,
    web_view: Retained<WKWebView>,
    delegate: Retained<OptionsDelegate>,
    window: Retained<NSWindow>,
    size: (f64, f64),
    colour: Option<[f64; 4]>,
    tries: u32,
}

thread_local! {
    static LOADING: RefCell<HashMap<u64, Loading>> = RefCell::default();
    static NEXT: Cell<u64> = const { Cell::new(1) };
}

/// Opens the extension's page of settings: in a dialog over the window of
/// `host` (or the window in front), or in a tab when the extension wants
/// one or there is no window for the dialog.
pub(super) fn open(context: &WKWebExtensionContext, host: Option<NonNull<c_void>>) {
    let Some(url) = (unsafe { context.optionsPageURL() }) else { return };
    let Some(address) = (unsafe { url.absoluteString() }).map(|url| url.to_string()) else { return };
    let window = host.and_then(dialogs::host_window).or_else(|| tabs::focused_host().and_then(|host| host.window()));
    let (Some(window), false, Some(mtm)) = (window, in_tab(context), MainThreadMarker::new()) else {
        return tabs::open_in_front(address);
    };
    let Some(configuration) = (unsafe { context.webViewConfiguration() }) else {
        return tabs::open_in_front(address);
    };
    let web_view = unsafe { WKWebView::initWithFrame_configuration(WKWebView::alloc(mtm), rect(WIDTH, LEAST), &configuration) };
    // macOS calls a dialog's window covered even while it shows, and WebKit
    // does not draw a page it thinks is out of sight.
    if web_view.respondsToSelector(sel!(_setWindowOcclusionDetectionEnabled:)) {
        let _: () = unsafe { msg_send![&*web_view, _setWindowOcclusionDetectionEnabled: false] };
    }
    let delegate: Retained<OptionsDelegate> = unsafe { msg_send![super(OptionsDelegate::alloc(mtm).set_ivars(())), init] };
    let frame = NSBox::new(mtm);
    frame.setBoxType(NSBoxType::Custom);
    frame.setTitlePosition(NSTitlePosition::NoTitle);
    frame.setBorderWidth(0.);
    frame.setCornerRadius(RADIUS);
    frame.setFillColor(&NSColor::clearColor());
    frame.setContentViewMargins(NSSize::new(0., MARGIN));
    frame.setContentView(Some(&web_view));
    frame.setFrameFromContentFrame(rect(WIDTH, LEAST));
    let alert = NSAlert::new(mtm);
    alert.setMessageText(&NSString::from_str(&name_of(context)));
    alert.setInformativeText(&NSString::from_str(""));
    if let Some(icon) = unsafe { context.webExtension().iconForSize(NSSize::new(64., 64.)) } {
        unsafe { alert.setIcon(Some(&icon)) };
    }
    alert.setAccessoryView(Some(&frame));
    alert.addButtonWithTitle(&NSString::from_str("Fine"));
    dialogs::dark(&alert.window());
    alert.layout();
    unsafe {
        web_view.setUIDelegate(Some(ProtocolObject::from_ref(&*delegate)));
        web_view.loadRequest(&NSURLRequest::requestWithURL(&url));
    }
    let id = NEXT.with(|next| next.replace(next.get() + 1));
    let page = Loading { alert, frame, web_view, delegate, window, size: (0., 0.), colour: None, tries: 0 };
    LOADING.with_borrow_mut(|loading| loading.insert(id, page));
    measure_later(id);
}

fn rect(width: f64, height: f64) -> NSRect {
    NSRect::new(NSPoint::new(0., 0.), NSSize::new(width, height))
}

/// Whether the extension wants its settings in a tab, as its manifest says.
fn in_tab(context: &WKWebExtensionContext) -> bool {
    let id = id_of(context);
    let Some(dir) = FOLDERS.with(|folders| folders.borrow().get(&id).cloned()) else { return true };
    std::fs::read(dir.join("manifest.json"))
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .is_none_or(|manifest| sail_core::extensions::options_in_tab(&manifest))
}

fn measure_later(id: u64) {
    let when = DispatchTime::try_from(EVERY).unwrap_or(DispatchTime::NOW);
    let _ = DispatchQueue::main().after(when, move || measure(id));
}

fn measure(id: u64) {
    let Some(web_view) = LOADING.with_borrow(|loading| loading.get(&id).map(|page| page.web_view.clone())) else { return };
    let handler = RcBlock::new(move |result: *mut AnyObject, _error: *mut NSError| {
        let text = unsafe { result.as_ref() }
            .and_then(|result| result.downcast_ref::<NSString>())
            .map(|text| text.to_string())
            .unwrap_or_default();
        let mut parts = text.splitn(3, '|');
        let mut number = || parts.next().and_then(|part| part.parse::<f64>().ok()).unwrap_or(0.);
        let size = (number(), number());
        measured(id, size, parts.next().and_then(css_colour));
    });
    unsafe { web_view.evaluateJavaScript_completionHandler(&NSString::from_str(MEASURE), Some(&handler)) };
}

/// The page is shown once its size stays the same between two looks, or
/// after a while even if it does not; a page wider than the dialog widens
/// it first.
fn measured(id: u64, (width, height): (f64, f64), colour: Option<[f64; 4]>) {
    let ready = LOADING.with_borrow_mut(|loading| {
        let page = loading.get_mut(&id)?;
        page.tries += 1;
        let steady = height > 0. && (width, height) == page.size;
        page.size = (width, height);
        page.colour = colour;
        let shown = page.web_view.frame().size.width;
        if steady && width > shown + 1. && shown < WIDEST {
            page.frame.setFrameFromContentFrame(rect(width.min(WIDEST), LEAST));
            page.size = (0., 0.);
            return Some(false);
        }
        Some(steady || page.tries >= TRIES)
    });
    match ready {
        Some(true) => present(id),
        Some(false) => measure_later(id),
        None => {}
    }
}

fn present(id: u64) {
    let Some(page) = LOADING.with_borrow_mut(|loading| loading.remove(&id)) else { return };
    let width = page.web_view.frame().size.width;
    // A page that never said its size gets room to scroll.
    let height = if page.size.1 > 0. { page.size.1.clamp(LEAST, TALLEST) } else { TALLEST };
    match page.colour {
        Some([red, green, blue, alpha]) => {
            page.frame.setFillColor(&NSColor::colorWithSRGBRed_green_blue_alpha(red, green, blue, alpha));
        }
        // A page without a colour of its own has no margin.
        None => page.frame.setContentViewMargins(NSSize::new(0., 0.)),
    }
    page.frame.setFrameFromContentFrame(rect(width, height));
    page.alert.layout();
    // The page and its delegate live as long as the dialog.
    let kept = RefCell::new(Some((page.web_view, page.delegate, page.frame)));
    let handler = RcBlock::new(move |_: NSModalResponse| {
        kept.borrow_mut().take();
    });
    page.alert.beginSheetModalForWindow_completionHandler(&page.window, Some(&handler));
}

/// A colour as CSS writes it (`rgb(41, 42, 45)`, `rgba(0, 0, 0, 0.5)`), from
/// 0 to 1; none for a colour that does not show.
fn css_colour(text: &str) -> Option<[f64; 4]> {
    let inside = text.trim().strip_prefix("rgba(").or_else(|| text.trim().strip_prefix("rgb("))?.strip_suffix(')')?;
    let numbers: Vec<f64> = inside.split([',', ' ', '/']).filter(|part| !part.is_empty()).map(|part| part.parse().ok()).collect::<Option<_>>()?;
    let [red, green, blue] = [numbers.first()?, numbers.get(1)?, numbers.get(2)?].map(|value| value / 255.);
    let alpha = numbers.get(3).copied().unwrap_or(1.);
    (alpha > 0.).then_some([red, green, blue, alpha])
}

define_class!(
    /// The settings page's links that open a new page open it in a tab.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "SailOptionsDelegate"]
    struct OptionsDelegate;

    unsafe impl NSObjectProtocol for OptionsDelegate {}

    unsafe impl WKUIDelegate for OptionsDelegate {
        #[unsafe(method_id(webView:createWebViewWithConfiguration:forNavigationAction:windowFeatures:))]
        fn create_web_view(
            &self,
            _web_view: &WKWebView,
            _configuration: &WKWebViewConfiguration,
            action: &WKNavigationAction,
            _features: &WKWindowFeatures,
        ) -> Option<Retained<WKWebView>> {
            let url = unsafe { action.request().URL() }.and_then(|url| unsafe { url.absoluteString() });
            if let Some(url) = url {
                tabs::open_in_front(url.to_string());
            }
            None
        }
    }
);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn css_colours_are_read() {
        assert_eq!(css_colour("rgb(255, 0, 51)"), Some([1., 0., 0.2, 1.]));
        assert_eq!(css_colour("rgba(0, 0, 0, 0.5)"), Some([0., 0., 0., 0.5]));
        assert_eq!(css_colour("rgba(0, 0, 0, 0)"), None);
        assert_eq!(css_colour("transparent"), None);
        assert_eq!(css_colour("color(srgb 1 0 0)"), None);
    }
}
