//! Sail's own picture-in-picture: a window of its own, in front of every
//! app and on every desktop, as large as the user wants (macOS's own stops
//! at half the screen, and its time bar cannot be clicked). It holds a
//! tab's page, moved out of the browser window, with its video filling it
//! (`scripts::isolate_video`) and Sail's controls over it
//! (`scripts::pip_controls`). One at a time.
//!
//! The window is a panel that never takes Sail to the front: titled (for
//! resizing from the edges and the rounded corners) but with no title or
//! buttons, its content under the bar, keeping the video's proportions.
//! The page asks to be moved (`pip-drag`): the window then follows the
//! pointer until the button is let go. A tracking area tells the page when
//! the pointer is over the window, even while Sail is not the app in front,
//! so the controls show as macOS's do.

use std::cell::{Cell, RefCell};
use std::time::{Duration, Instant};

use dispatch2::{DispatchQueue, DispatchTime};
use objc2::rc::Retained;
use objc2::runtime::NSObject;
use objc2::{AnyThread, MainThreadMarker, MainThreadOnly, Message, define_class, msg_send};
use objc2_app_kit::{
    NSAppearance, NSAppearanceCustomization, NSAppearanceNameDarkAqua, NSAutoresizingMaskOptions, NSBackingStoreType, NSColor, NSEvent,
    NSPanel, NSScreen, NSTrackingArea, NSTrackingAreaOptions, NSView, NSWindow, NSWindowButton, NSWindowCollectionBehavior,
    NSWindowStyleMask, NSWindowTitleVisibility,
};
use objc2_foundation::{NSPoint, NSRect, NSSize, NSString};
use objc2_web_kit::{WKContentWorld, WKWebView};

/// The window's first width, and the least it can be.
const START_WIDTH: f64 = 480.;
const LEAST_WIDTH: f64 = 256.;
/// From the screen's bottom right corner, the first time.
const MARGIN: f64 = 20.;
/// `NSFloatingWindowLevel`.
const FLOATING_LEVEL: isize = 3;
/// How often the window follows the pointer while dragged.
const DRAG_STEP: Duration = Duration::from_millis(8);
/// The pointer moving tells the page at most this often.
const HOVER_EVERY: Duration = Duration::from_millis(250);

/// A resize from the page's edges in progress: the pointer and the window's
/// frame as it began, and the edges that move.
#[derive(Clone, Copy)]
struct Resize {
    start: NSPoint,
    frame: NSRect,
    left: bool,
    right: bool,
    top: bool,
    bottom: bool,
}

struct Floating {
    panel: Retained<NSPanel>,
    page: Retained<WKWebView>,
    world: Retained<WKContentWorld>,
    area: Retained<NSTrackingArea>,
    _hover: Retained<Hover>,
}

thread_local! {
    static FLOATING: RefCell<Option<Floating>> = const { RefCell::new(None) };
    /// Where the window was when it last closed, for the next one.
    static LAST: Cell<Option<NSRect>> = const { Cell::new(None) };
    /// A drag in progress: the pointer and the window's origin as it began.
    static DRAG: Cell<Option<(NSPoint, NSPoint)>> = const { Cell::new(None) };
    static RESIZE: Cell<Option<Resize>> = const { Cell::new(None) };
    static LAST_HOVER: Cell<Option<Instant>> = const { Cell::new(None) };
}

define_class!(
    /// Hears the pointer coming over the window, moving on it and leaving.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "SailFloatingHover"]
    struct Hover;

    impl Hover {
        #[unsafe(method(mouseEntered:))]
        fn entered(&self, _event: &NSEvent) {
            tell_page(true);
        }

        #[unsafe(method(mouseExited:))]
        fn exited(&self, _event: &NSEvent) {
            LAST_HOVER.set(None);
            tell_page(false);
        }

        #[unsafe(method(mouseMoved:))]
        fn moved(&self, _event: &NSEvent) {
            if LAST_HOVER.get().is_some_and(|at| at.elapsed() < HOVER_EVERY) {
                return;
            }
            LAST_HOVER.set(Some(Instant::now()));
            tell_page(true);
        }
    }
);

/// Shows or hides the page's controls.
fn tell_page(inside: bool) {
    FLOATING.with_borrow(|floating| {
        let Some(floating) = floating else { return };
        let script = NSString::from_str(&format!("window.__sailPipHover && window.__sailPipHover({inside})"));
        unsafe { floating.page.evaluateJavaScript_inFrame_inContentWorld_completionHandler(&script, None, &floating.world, None) };
    });
}

/// Moves `frame_view` (the page's frame, holding `page`) into the window,
/// which opens where it last was, or at the bottom right of the screen of
/// `near` (the browser window). False while another page has it (one from
/// another browser window: each window gives its own back first).
pub(crate) fn open(frame_view: &NSView, page: &WKWebView, world: &WKContentWorld, near: Option<&NSWindow>) -> bool {
    let Some(mtm) = MainThreadMarker::new() else { return false };
    if FLOATING.with_borrow(Option::is_some) {
        return false;
    }
    let Some(screen) = near.and_then(|window| window.screen()).or_else(|| NSScreen::mainScreen(mtm)) else { return false };
    let visible = screen.visibleFrame();
    let first = || {
        let height = START_WIDTH * 9. / 16.;
        NSRect::new(
            NSPoint::new(visible.origin.x + visible.size.width - START_WIDTH - MARGIN, visible.origin.y + MARGIN),
            NSSize::new(START_WIDTH, height),
        )
    };
    // The last place, if it is still on a screen.
    let content_rect = LAST.get().filter(|last| on_a_screen(*last, mtm)).unwrap_or_else(first);
    let style = NSWindowStyleMask::Titled
        | NSWindowStyleMask::Resizable
        | NSWindowStyleMask::FullSizeContentView
        | NSWindowStyleMask::NonactivatingPanel;
    let panel = NSPanel::initWithContentRect_styleMask_backing_defer(NSPanel::alloc(mtm), content_rect, style, NSBackingStoreType::Buffered, false);
    panel.setTitlebarAppearsTransparent(true);
    panel.setTitleVisibility(NSWindowTitleVisibility::Hidden);
    for button in [NSWindowButton::CloseButton, NSWindowButton::MiniaturizeButton, NSWindowButton::ZoomButton] {
        if let Some(button) = panel.standardWindowButton(button) {
            button.setHidden(true);
        }
    }
    panel.setLevel(FLOATING_LEVEL);
    panel.setCollectionBehavior(
        NSWindowCollectionBehavior::CanJoinAllSpaces
            | NSWindowCollectionBehavior::FullScreenAuxiliary
            | NSWindowCollectionBehavior::IgnoresCycle,
    );
    panel.setHidesOnDeactivate(false);
    panel.setFloatingPanel(true);
    panel.setBecomesKeyOnlyIfNeeded(true);
    unsafe { panel.setReleasedWhenClosed(false) };
    panel.setBackgroundColor(Some(&NSColor::blackColor()));
    panel.setHasShadow(true);
    panel.setContentMinSize(NSSize::new(LEAST_WIDTH, LEAST_WIDTH * 9. / 16.));
    panel.setContentAspectRatio(content_rect.size);
    panel.setAcceptsMouseMovedEvents(true);
    if let Some(dark) = NSAppearance::appearanceNamed(unsafe { NSAppearanceNameDarkAqua }) {
        panel.setAppearance(Some(&dark));
    }
    let Some(content) = panel.contentView() else { return false };
    let bounds = content.bounds();
    let fill = NSAutoresizingMaskOptions::ViewWidthSizable | NSAutoresizingMaskOptions::ViewHeightSizable;
    frame_view.removeFromSuperview();
    content.addSubview(frame_view);
    frame_view.setFrame(bounds);
    frame_view.setAutoresizingMask(fill);
    page.setFrame(NSRect::new(NSPoint::new(0., 0.), bounds.size));
    page.setAutoresizingMask(fill);
    let hover: Retained<Hover> = unsafe { msg_send![Hover::alloc(mtm), init] };
    let options = NSTrackingAreaOptions::MouseEnteredAndExited
        | NSTrackingAreaOptions::MouseMoved
        | NSTrackingAreaOptions::ActiveAlways
        | NSTrackingAreaOptions::InVisibleRect;
    let area = unsafe { NSTrackingArea::initWithRect_options_owner_userInfo(NSTrackingArea::alloc(), bounds, options, Some(&hover), None) };
    content.addTrackingArea(&area);
    panel.orderFrontRegardless();
    FLOATING.with_borrow_mut(|floating| {
        *floating = Some(Floating { panel, page: page.retain(), world: world.retain(), area, _hover: hover });
    });
    true
}

/// Whether most of `rect` is on one of the screens.
fn on_a_screen(rect: NSRect, mtm: MainThreadMarker) -> bool {
    let center = NSPoint::new(rect.origin.x + rect.size.width / 2., rect.origin.y + rect.size.height / 2.);
    NSScreen::screens(mtm).iter().any(|screen| {
        let frame = screen.frame();
        center.x >= frame.origin.x
            && center.x <= frame.origin.x + frame.size.width
            && center.y >= frame.origin.y
            && center.y <= frame.origin.y + frame.size.height
    })
}

/// Closes the window holding `page`, remembering where it was. The page
/// must have been taken back first.
pub(crate) fn close(page: &WKWebView) {
    let Some(floating) = FLOATING.with_borrow_mut(|floating| floating.take_if(|floating| std::ptr::eq(&*floating.page, page))) else {
        return;
    };
    DRAG.set(None);
    RESIZE.set(None);
    if let Some(content) = floating.panel.contentView() {
        content.removeTrackingArea(&floating.area);
        LAST.set(Some(floating.panel.contentRectForFrameRect(floating.panel.frame())));
    }
    floating.panel.orderOut(None);
    floating.panel.close();
}

/// The video's proportions, once the page knows them: the window keeps
/// its width and takes their height.
pub(crate) fn set_aspect(width: f64, height: f64) {
    if width <= 0. || height <= 0. {
        return;
    }
    FLOATING.with_borrow(|floating| {
        let Some(floating) = floating else { return };
        let panel = &floating.panel;
        panel.setContentAspectRatio(NSSize::new(width, height));
        let content = panel.contentRectForFrameRect(panel.frame());
        let new_height = (content.size.width * height / width).round();
        if (new_height - content.size.height).abs() < 1. {
            return;
        }
        // The top edge stays where it is.
        let top = content.origin.y + content.size.height;
        let rect = NSRect::new(NSPoint::new(content.origin.x, top - new_height), NSSize::new(content.size.width, new_height));
        panel.setFrame_display(panel.frameRectForContentRect(rect), true);
    });
}

/// The page asked to move the window: it follows the pointer until the
/// button is let go.
pub(crate) fn start_drag() {
    let Some(origin) = FLOATING.with_borrow(|floating| floating.as_ref().map(|floating| floating.panel.frame().origin)) else { return };
    DRAG.set(Some((NSEvent::mouseLocation(), origin)));
    drag_step();
}

fn drag_step() {
    let Some((start, origin)) = DRAG.get() else { return };
    if NSEvent::pressedMouseButtons() & 1 == 0 {
        DRAG.set(None);
        return;
    }
    let pointer = NSEvent::mouseLocation();
    FLOATING.with_borrow(|floating| {
        if let Some(floating) = floating {
            floating.panel.setFrameOrigin(NSPoint::new(origin.x + pointer.x - start.x, origin.y + pointer.y - start.y));
        }
    });
    let when = DispatchTime::try_from(DRAG_STEP).unwrap_or(DispatchTime::NOW);
    let _ = DispatchQueue::main().after(when, drag_step);
}

/// The page's edge or corner was pressed (`edges`: `top`, `bottom`,
/// `left`, `right`, or two of them): the window grows or shrinks with the
/// pointer until the button is let go, keeping the video's proportions,
/// with the opposite side or corner staying where it is.
pub(crate) fn start_resize(edges: &str) {
    let Some(frame) = FLOATING.with_borrow(|floating| floating.as_ref().map(|floating| floating.panel.frame())) else { return };
    let has = |name: &str| edges.split(' ').any(|edge| edge == name);
    let resize = Resize {
        start: NSEvent::mouseLocation(),
        frame,
        left: has("left"),
        right: has("right"),
        top: has("top"),
        bottom: has("bottom"),
    };
    if !(resize.left || resize.right || resize.top || resize.bottom) {
        return;
    }
    DRAG.set(None);
    RESIZE.set(Some(resize));
    resize_step();
}

fn resize_step() {
    let Some(resize) = RESIZE.get() else { return };
    if NSEvent::pressedMouseButtons() & 1 == 0 {
        RESIZE.set(None);
        return;
    }
    let pointer = NSEvent::mouseLocation();
    FLOATING.with_borrow(|floating| {
        if let Some(floating) = floating {
            let panel = &floating.panel;
            let screen = panel.screen().map(|screen| screen.visibleFrame());
            panel.setFrame_display(resized(resize, pointer, panel.contentAspectRatio(), screen), true);
        }
    });
    let when = DispatchTime::try_from(DRAG_STEP).unwrap_or(DispatchTime::NOW);
    let _ = DispatchQueue::main().after(when, resize_step);
}

/// The window's frame for the pointer at `pointer` (both in screen points,
/// y up), at the proportions of `aspect`, no larger than `screen`.
fn resized(resize: Resize, pointer: NSPoint, aspect: NSSize, screen: Option<NSRect>) -> NSRect {
    let frame = resize.frame;
    let ratio = if aspect.width > 0. && aspect.height > 0. {
        aspect.width / aspect.height
    } else {
        frame.size.width / frame.size.height.max(1.)
    };
    let (dx, dy) = (pointer.x - resize.start.x, pointer.y - resize.start.y);
    let sideways = resize.left || resize.right;
    let upright = resize.top || resize.bottom;
    let by_width = frame.size.width + if resize.right { dx } else if resize.left { -dx } else { 0. };
    let by_height = (frame.size.height + if resize.top { dy } else if resize.bottom { -dy } else { 0. }) * ratio;
    let width = match (sideways, upright) {
        (true, true) => by_width.max(by_height),
        (true, false) => by_width,
        _ => by_height,
    };
    let most = screen.map_or(f64::MAX, |screen| screen.size.width.min(screen.size.height * ratio));
    let width = width.clamp(LEAST_WIDTH, most.max(LEAST_WIDTH)).round();
    let height = (width / ratio).round();
    // The side that does not move stays; an edge alone keeps the top, or
    // the left.
    let x = if resize.left { frame.origin.x + frame.size.width - width } else { frame.origin.x };
    let y = if resize.bottom || !upright { frame.origin.y + frame.size.height - height } else { frame.origin.y };
    NSRect::new(NSPoint::new(x, y), NSSize::new(width, height))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn resize(edges: [bool; 4]) -> Resize {
        let [left, right, top, bottom] = edges;
        Resize {
            start: NSPoint::new(0., 0.),
            frame: NSRect::new(NSPoint::new(100., 100.), NSSize::new(480., 270.)),
            left,
            right,
            top,
            bottom,
        }
    }

    const WIDE: NSSize = NSSize::new(16., 9.);

    #[test]
    fn the_bottom_right_corner_grows_keeping_the_top_left() {
        let frame = resized(resize([false, true, false, true]), NSPoint::new(160., -40.), WIDE, None);
        assert_eq!((frame.size.width, frame.size.height), (640., 360.));
        assert_eq!(frame.origin.x, 100.);
        assert_eq!(frame.origin.y + frame.size.height, 370.);
    }

    #[test]
    fn the_left_edge_keeps_the_right_side_and_the_top() {
        let frame = resized(resize([true, false, false, false]), NSPoint::new(-160., 0.), WIDE, None);
        assert_eq!((frame.size.width, frame.size.height), (640., 360.));
        assert_eq!(frame.origin.x + frame.size.width, 580.);
        assert_eq!(frame.origin.y + frame.size.height, 370.);
    }

    #[test]
    fn the_top_edge_keeps_the_bottom() {
        let frame = resized(resize([false, false, true, false]), NSPoint::new(0., 90.), WIDE, None);
        assert_eq!((frame.size.width, frame.size.height), (640., 360.));
        assert_eq!(frame.origin.y, 100.);
    }

    #[test]
    fn it_stays_between_the_least_and_the_screen() {
        let small = resized(resize([false, true, false, false]), NSPoint::new(-400., 0.), WIDE, None);
        assert_eq!(small.size.width, LEAST_WIDTH);
        let screen = NSRect::new(NSPoint::new(0., 0.), NSSize::new(1512., 900.));
        let large = resized(resize([false, true, false, false]), NSPoint::new(5000., 0.), WIDE, Some(screen));
        assert_eq!((large.size.width, large.size.height), (1512., 851.));
    }
}
