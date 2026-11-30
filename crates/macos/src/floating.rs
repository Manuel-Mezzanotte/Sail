//! Sail's own picture-in-picture: a window of its own, in front of every
//! app and on every desktop, as large as the user wants (macOS's own stops
//! at half the screen, and its time bar cannot be clicked). One at a time.
//!
//! The window holds a tab's page, moved out of the browser window, with
//! only its video seen (`scripts::isolate_video`: the video in the page's
//! top layer, over everything else). The controls over it are AppKit's, as
//! in macOS's own picture-in-picture: Apple's symbols, glass, the system's
//! pointers, never a web page's hover. The page only reports what its video
//! does (`pip-state`, [`set_state`]) and does what the controls ask
//! (`__sailPipDo`, `scripts::pip_agent`).
//!
//! The window never takes the keyboard nor brings Sail to the front: a
//! panel that cannot become key. Dragging the video moves it (the system's
//! window drag), its edges and corners resize it keeping the video's
//! proportions, a double click goes back to the tab.
//!
//! The page keeps one size while it is in the window ([`base`], 1280
//! points on its longer side), and the window shows it scaled to its own
//! (`stage`, a view whose bounds are that size): resizing then only scales
//! what is already drawn, at once, as macOS's own picture-in-picture. If
//! the page followed the window, WebKit would lay it out again at each
//! step and draw it a moment later, with bare edges in between.

use std::cell::{Cell, RefCell};
use std::ffi::{c_char, c_void};
use std::ptr::NonNull;
use std::rc::Rc;
use std::time::{Duration, Instant};

use block2::RcBlock;
use dispatch2::{DispatchQueue, DispatchTime};
use objc2::rc::Retained;
use objc2::runtime::{AnyClass, AnyObject, NSObject, Sel};
use objc2::{AnyThread, ClassType, DefinedClass, MainThreadMarker, MainThreadOnly, Message, define_class, msg_send, sel};
use objc2_app_kit::{
    NSAnimatablePropertyContainer, NSAnimationContext, NSAppearance, NSAppearanceCustomization, NSAppearanceNameDarkAqua,
    NSAutoresizingMaskOptions, NSBackingStoreType, NSBezierPath, NSButton, NSCellImagePosition, NSColor, NSCursor,
    NSCursorFrameResizeDirections, NSCursorFrameResizePosition, NSEvent, NSFont, NSFontWeight, NSFontWeightBold,
    NSFontWeightMedium, NSFontWeightRegular, NSFontWeightSemibold, NSGlassEffectView, NSGlassEffectViewStyle, NSGradient,
    NSGradientDrawingOptions, NSImage, NSImageScaling, NSImageSymbolConfiguration, NSPanel, NSScreen, NSShadow,
    NSTextAlignment, NSTextField, NSTrackingArea, NSTrackingAreaOptions, NSView, NSVisualEffectBlendingMode,
    NSVisualEffectMaterial, NSVisualEffectState, NSVisualEffectView, NSWindow, NSWindowButton, NSWindowCollectionBehavior,
    NSWindowStyleMask, NSWindowTitleVisibility,
};
use objc2_foundation::{NSNumber, NSPoint, NSRect, NSSize, NSString};
use objc2_web_kit::{WKContentWorld, WKFrameInfo, WKWebView};

/// The window's first width, and the least it can be.
const START_WIDTH: f64 = 480.;
const LEAST_WIDTH: f64 = 256.;
/// From the screen's bottom right corner, the first time.
const MARGIN: f64 = 20.;
/// `NSFloatingWindowLevel`.
const FLOATING_LEVEL: isize = 3;
/// How often the window follows the pointer while resized from an edge.
const RESIZE_STEP: Duration = Duration::from_millis(8);
/// The controls hide this long after the pointer last moved over the video.
const IDLE: Duration = Duration::from_millis(1800);
/// Within this distance of the window's edge, the pointer resizes it.
const EDGE: f64 = 6.;
/// The tracks' knob, at the scale of 1.
const KNOB: f64 = 11.;
/// The page's longer side while it is in the window (see [`base`]).
const BASE: f64 = 1280.;

/// What the window's buttons ask of the browser.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Ask {
    /// Back to the tab, which comes to the front.
    Back,
    /// Closed, the video paused.
    Close,
}

/// A page moving into the window, and how it goes back.
pub(crate) struct Holder {
    /// The page's frame in the browser window, holding `page`.
    pub frame_view: Retained<NSView>,
    pub page: Retained<WKWebView>,
    /// Sail's world, where its scripts run.
    pub world: Retained<WKContentWorld>,
    /// The embedded frame whose video plays, when it is not the page's.
    pub frame: Option<Retained<WKFrameInfo>>,
    /// What the buttons ask, to the browser.
    pub ask: Rc<dyn Fn(Ask)>,
    /// Puts the page back in its tab and tells the browser, for another
    /// page taking the window.
    pub give_back: Rc<dyn Fn()>,
}

/// What the page reports of its video (`pip-state`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Video {
    time: f64,
    /// Infinite live, NaN while unknown.
    duration: f64,
    /// How far it is loaded, in seconds.
    buffered: f64,
    paused: bool,
    volume: f64,
    muted: bool,
}

impl Default for Video {
    fn default() -> Self {
        Self { time: 0., duration: f64::NAN, buffered: 0., paused: false, volume: 1., muted: false }
    }
}

impl Video {
    /// `<time> <duration> <buffered> <paused> <volume> <muted>`.
    fn parse(text: &str) -> Option<Self> {
        let mut parts = text.split(' ');
        let mut number = || match parts.next()? {
            "inf" => Some(f64::INFINITY),
            "nan" => Some(f64::NAN),
            value => value.parse::<f64>().ok(),
        };
        let (time, duration, buffered, paused, volume, muted) = (number()?, number()?, number()?, number()?, number()?, number()?);
        Some(Self { time, duration, buffered, paused: paused == 1., volume, muted: muted == 1. })
    }

    fn live(&self) -> bool {
        self.duration == f64::INFINITY
    }

    fn known(&self) -> bool {
        self.duration.is_finite() && self.duration > 0.
    }

    fn played(&self) -> f64 {
        if self.known() { (self.time / self.duration).clamp(0., 1.) } else { 0. }
    }

    fn loaded(&self) -> f64 {
        if self.known() { (self.buffered / self.duration).clamp(0., 1.) } else { 0. }
    }

    /// The volume heard: none while muted.
    fn level(&self) -> f64 {
        if self.muted { 0. } else { self.volume.clamp(0., 1.) }
    }

    fn remaining(&self) -> String {
        if self.known() { format!("-{}", clock(self.duration - self.time)) } else { clock(f64::NAN) }
    }
}

/// `1:05`, `12:30`, `1:02:03`; `--:--` while unknown.
fn clock(seconds: f64) -> String {
    if !seconds.is_finite() {
        return "--:--".into();
    }
    let total = seconds.max(0.).floor() as u64;
    let (hours, minutes, seconds) = (total / 3600, total % 3600 / 60, total % 60);
    if hours > 0 { format!("{hours}:{minutes:02}:{seconds:02}") } else { format!("{minutes}:{seconds:02}") }
}

/// The edges a pointer is at, or that a resize moves.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Edges {
    left: bool,
    right: bool,
    top: bool,
    bottom: bool,
}

impl Edges {
    /// Where `point` is in `bounds` (y down, from the top), if within
    /// [`EDGE`] of a side.
    fn at(bounds: NSSize, point: NSPoint) -> Option<Self> {
        let edges = Self {
            left: point.x < EDGE,
            right: point.x > bounds.width - EDGE,
            top: point.y < EDGE,
            bottom: point.y > bounds.height - EDGE,
        };
        (edges.left || edges.right || edges.top || edges.bottom).then_some(edges)
    }

    /// The system's pointer for resizing from here.
    fn cursor(self) -> Retained<NSCursor> {
        let known = NSCursor::class().metaclass().responds_to(sel!(frameResizeCursorFromPosition:inDirections:));
        let position = match (self.top, self.bottom, self.left, self.right) {
            (true, _, true, _) => NSCursorFrameResizePosition::TopLeft,
            (true, _, _, true) => NSCursorFrameResizePosition::TopRight,
            (_, true, true, _) => NSCursorFrameResizePosition::BottomLeft,
            (_, true, _, true) => NSCursorFrameResizePosition::BottomRight,
            (true, ..) => NSCursorFrameResizePosition::Top,
            (_, true, ..) => NSCursorFrameResizePosition::Bottom,
            (_, _, true, _) => NSCursorFrameResizePosition::Left,
            _ => NSCursorFrameResizePosition::Right,
        };
        if known {
            return NSCursor::frameResizeCursorFromPosition_inDirections(position, NSCursorFrameResizeDirections::All);
        }
        // Before macOS 15.
        #[allow(deprecated)]
        if self.top || self.bottom { NSCursor::resizeUpDownCursor() } else { NSCursor::resizeLeftRightCursor() }
    }
}

/// A resize from the window's edges in progress: the pointer and the
/// window's frame as it began, and the edges that move.
#[derive(Clone, Copy)]
struct Resize {
    start: NSPoint,
    frame: NSRect,
    edges: Edges,
}

/// The views of the controls, all in `controls`, which fades in and out.
struct Parts {
    controls: Retained<NSView>,
    close_glass: Retained<NSView>,
    close: Retained<Button>,
    back_glass: Retained<NSView>,
    back: Retained<Button>,
    backward: Retained<Button>,
    play: Retained<Button>,
    forward: Retained<Button>,
    bar: Retained<NSView>,
    now: Retained<NSTextField>,
    left: Retained<NSTextField>,
    live: Retained<NSTextField>,
    seek: Retained<Track>,
    sound: Retained<Button>,
    pop: Retained<NSView>,
    level: Retained<Track>,
    tip_glass: Retained<NSView>,
    tip: Retained<NSTextField>,
}

struct Floating {
    panel: Retained<Panel>,
    /// Holds the page's frame at [`Floating::base`], its bounds that size:
    /// what it holds is drawn scaled to the window.
    stage: Retained<NSView>,
    frame_view: Retained<NSView>,
    /// The size the page is laid out at, from the video's proportions.
    base: Cell<NSSize>,
    overlay: Retained<Overlay>,
    parts: Parts,
    _target: Retained<Target>,
    page: Retained<WKWebView>,
    world: Retained<WKContentWorld>,
    frame: Option<Retained<WKFrameInfo>>,
    ask: Rc<dyn Fn(Ask)>,
    give_back: Rc<dyn Fn()>,
    video: Cell<Video>,
    /// The controls are in sight.
    shown: Cell<bool>,
    /// Kept in sight (`debug show`).
    pinned: Cell<bool>,
    moved_at: Cell<Instant>,
    /// The pointer is a resizing one, set by the window.
    resizing_pointer: Cell<bool>,
    /// The controls' scale for the window's size (`layout`), NaN before.
    scale: Cell<f64>,
    /// The symbols shown now: play or pause, and the speaker.
    play_symbol: Cell<&'static str>,
    sound_symbol: Cell<&'static str>,
}

thread_local! {
    static FLOATING: RefCell<Option<Floating>> = const { RefCell::new(None) };
    /// Where the window was when it last closed, for the next one.
    static LAST: Cell<Option<NSRect>> = const { Cell::new(None) };
    static RESIZE: Cell<Option<Resize>> = const { Cell::new(None) };
    /// A check whether to hide the controls is on its way.
    static HIDE_PENDING: Cell<bool> = const { Cell::new(false) };
}

/// Runs `then` with the window, if one is open. Never holds it mutably, so
/// AppKit calling back meanwhile (a resize laying the controls out) is fine.
fn with<R>(then: impl FnOnce(&Floating) -> R) -> Option<R> {
    FLOATING.with_borrow(|floating| floating.as_ref().map(then))
}

define_class!(
    /// The window: a panel that never takes the keyboard, so the app in
    /// front keeps it, as with macOS's own picture-in-picture.
    #[unsafe(super(NSPanel, NSWindow, objc2_app_kit::NSResponder, NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "SailFloatingPanel"]
    struct Panel;

    impl Panel {
        #[unsafe(method(canBecomeKeyWindow))]
        fn can_become_key(&self) -> bool {
            false
        }

        #[unsafe(method(canBecomeMainWindow))]
        fn can_become_main(&self) -> bool {
            false
        }
    }
);

define_class!(
    /// Over the page, all of it: takes every click (the page gets none),
    /// moves or resizes the window, hears the pointer even with Sail
    /// behind, lays the controls out at each size.
    #[unsafe(super(NSView, objc2_app_kit::NSResponder, NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "SailFloatingOverlay"]
    struct Overlay;

    impl Overlay {
        #[unsafe(method(isFlipped))]
        fn is_flipped(&self) -> bool {
            true
        }

        #[unsafe(method(acceptsFirstMouse:))]
        fn accepts_first_mouse(&self, _event: *mut NSEvent) -> bool {
            true
        }

        #[unsafe(method(mouseDownCanMoveWindow))]
        fn mouse_down_can_move_window(&self) -> bool {
            false
        }

        /// The buttons and the tracks while the controls are in sight;
        /// everything else is the video, which moves the window.
        #[unsafe(method(hitTest:))]
        fn hit_test(&self, point: NSPoint) -> *mut NSView {
            let me = (self as *const Self).cast_mut().cast::<NSView>();
            let hit: *mut NSView = unsafe { msg_send![super(self), hitTest: point] };
            let Some(hit) = (unsafe { hit.as_ref() }) else { return hit };
            if !with(|floating| floating.shown.get()).unwrap_or(false) {
                return me;
            }
            let mut view = Some(hit.retain());
            while let Some(current) = view {
                let any: &AnyObject = &current;
                if any.downcast_ref::<Button>().is_some() || any.downcast_ref::<Track>().is_some() {
                    return Retained::as_ptr(&current).cast_mut();
                }
                if std::ptr::eq(Retained::as_ptr(&current), me) {
                    break;
                }
                view = unsafe { current.superview() };
            }
            me
        }

        #[unsafe(method(mouseDown:))]
        fn mouse_down(&self, event: &NSEvent) {
            if event.clickCount() >= 2 {
                ask(Ask::Back);
                return;
            }
            show_controls();
            let point = self.convertPoint_fromView(event.locationInWindow(), None);
            if let Some(edges) = Edges::at(self.bounds().size, point) {
                start_resize(edges);
                return;
            }
            if let Some(window) = self.window() {
                window.performWindowDragWithEvent(event);
            }
        }

        #[unsafe(method(mouseEntered:))]
        fn mouse_entered(&self, _event: &NSEvent) {
            cursor_in_background(true);
            pointer_moved();
        }

        #[unsafe(method(mouseMoved:))]
        fn mouse_moved(&self, _event: &NSEvent) {
            pointer_moved();
        }

        #[unsafe(method(mouseExited:))]
        fn mouse_exited(&self, _event: &NSEvent) {
            pointer_left();
        }

        #[unsafe(method(setFrameSize:))]
        fn set_frame_size(&self, size: NSSize) {
            let _: () = unsafe { msg_send![super(self), setFrameSize: size] };
            layout();
        }
    }
);

define_class!(
    /// The controls' holder, which fades in and out: counting from the top,
    /// as the overlay does, so their places are the same in both.
    #[unsafe(super(NSView, objc2_app_kit::NSResponder, NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "SailFloatingControls"]
    struct Controls;

    impl Controls {
        #[unsafe(method(isFlipped))]
        fn is_flipped(&self) -> bool {
            true
        }
    }
);

define_class!(
    /// The dark fading at the top and the bottom, under the controls, as
    /// macOS's.
    #[unsafe(super(NSView, objc2_app_kit::NSResponder, NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "SailFloatingShade"]
    struct Shade;

    impl Shade {
        #[unsafe(method(isFlipped))]
        fn is_flipped(&self) -> bool {
            true
        }

        #[unsafe(method(drawRect:))]
        fn draw_rect(&self, _dirty: NSRect) {
            let bounds = self.bounds();
            let height = bounds.size.height;
            let clear = NSColor::colorWithWhite_alpha(0., 0.);
            let fade = |from: f64, to: f64, alpha: f64| {
                let dark = NSColor::colorWithWhite_alpha(0., alpha);
                if let Some(gradient) = NSGradient::initWithStartingColor_endingColor(NSGradient::alloc(), &dark, &clear) {
                    gradient.drawFromPoint_toPoint_options(
                        NSPoint::new(0., from),
                        NSPoint::new(0., to),
                        NSGradientDrawingOptions::empty(),
                    );
                }
            };
            fade(0., height * 0.3, 0.4);
            fade(height, height * 0.7, 0.45);
        }
    }
);

define_class!(
    /// A button of the controls: works at the first click, with Sail
    /// behind.
    #[unsafe(super(NSButton, objc2_app_kit::NSControl, NSView, objc2_app_kit::NSResponder, NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "SailFloatingButton"]
    struct Button;

    impl Button {
        #[unsafe(method(acceptsFirstMouse:))]
        fn accepts_first_mouse(&self, _event: *mut NSEvent) -> bool {
            true
        }

        #[unsafe(method(mouseDownCanMoveWindow))]
        fn mouse_down_can_move_window(&self) -> bool {
            false
        }
    }
);

pub struct TrackIvars {
    vertical: bool,
    /// Where the knob is: the part played, or the volume.
    value: Cell<f64>,
    /// The part loaded, behind.
    extra: Cell<f64>,
    hovered: Cell<bool>,
    held: Cell<bool>,
    scale: Cell<f64>,
}

define_class!(
    /// A line to click and drag: the time (across) or the volume (upright).
    /// It grows under the pointer and shows its knob, as the web's
    /// players' do; drawn here, so it looks the same with Sail behind.
    #[unsafe(super(NSView, objc2_app_kit::NSResponder, NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "SailFloatingTrack"]
    #[ivars = TrackIvars]
    struct Track;

    impl Track {
        #[unsafe(method(isFlipped))]
        fn is_flipped(&self) -> bool {
            true
        }

        #[unsafe(method(acceptsFirstMouse:))]
        fn accepts_first_mouse(&self, _event: *mut NSEvent) -> bool {
            true
        }

        #[unsafe(method(mouseDownCanMoveWindow))]
        fn mouse_down_can_move_window(&self) -> bool {
            false
        }

        #[unsafe(method(drawRect:))]
        fn draw_rect(&self, _dirty: NSRect) {
            self.draw();
        }

        #[unsafe(method(mouseDown:))]
        fn mouse_down(&self, event: &NSEvent) {
            self.ivars().held.set(true);
            self.follow(event);
        }

        #[unsafe(method(mouseDragged:))]
        fn mouse_dragged(&self, event: &NSEvent) {
            self.follow(event);
        }

        #[unsafe(method(mouseUp:))]
        fn mouse_up(&self, event: &NSEvent) {
            self.follow(event);
            self.ivars().held.set(false);
            self.setNeedsDisplay(true);
            if !self.ivars().vertical && !self.ivars().hovered.get() {
                seek_pointer(None);
            }
            pointer_moved();
        }

        #[unsafe(method(mouseEntered:))]
        fn mouse_entered(&self, event: &NSEvent) {
            self.ivars().hovered.set(true);
            self.setNeedsDisplay(true);
            if !self.ivars().vertical {
                seek_pointer(Some(self.fraction_at(event)));
            }
        }

        #[unsafe(method(mouseMoved:))]
        fn mouse_moved(&self, event: &NSEvent) {
            if !self.ivars().vertical && self.ivars().hovered.get() {
                seek_pointer(Some(self.fraction_at(event)));
            }
        }

        #[unsafe(method(mouseExited:))]
        fn mouse_exited(&self, _event: &NSEvent) {
            self.ivars().hovered.set(false);
            self.setNeedsDisplay(true);
            if !self.ivars().vertical && !self.ivars().held.get() {
                seek_pointer(None);
            }
        }
    }
);

impl Track {
    fn new(mtm: MainThreadMarker, vertical: bool) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(TrackIvars {
            vertical,
            value: Cell::new(0.),
            extra: Cell::new(0.),
            hovered: Cell::new(false),
            held: Cell::new(false),
            scale: Cell::new(1.),
        });
        let this: Retained<Self> = unsafe { msg_send![super(this), initWithFrame: NSRect::ZERO] };
        let options = NSTrackingAreaOptions::MouseEnteredAndExited
            | NSTrackingAreaOptions::MouseMoved
            | NSTrackingAreaOptions::ActiveAlways
            | NSTrackingAreaOptions::InVisibleRect
            | NSTrackingAreaOptions::EnabledDuringMouseDrag;
        let area = unsafe {
            NSTrackingArea::initWithRect_options_owner_userInfo(NSTrackingArea::alloc(), NSRect::ZERO, options, Some(&this), None)
        };
        this.addTrackingArea(&area);
        this
    }

    /// The knob's room at each end.
    fn inset(&self) -> f64 {
        KNOB * self.ivars().scale.get() / 2.
    }

    /// The value at the pointer of `event`, from 0 to 1.
    fn fraction_at(&self, event: &NSEvent) -> f64 {
        let point = self.convertPoint_fromView(event.locationInWindow(), None);
        let size = self.bounds().size;
        let inset = self.inset();
        let fraction = if self.ivars().vertical {
            1. - (point.y - inset) / (size.height - 2. * inset).max(1.)
        } else {
            (point.x - inset) / (size.width - 2. * inset).max(1.)
        };
        fraction.clamp(0., 1.)
    }

    fn follow(&self, event: &NSEvent) {
        let fraction = self.fraction_at(event);
        self.ivars().value.set(fraction);
        self.setNeedsDisplay(true);
        if self.ivars().vertical {
            volume_to(fraction);
        } else {
            seek_pointer(Some(fraction));
            seek_to(fraction);
        }
    }

    fn draw(&self) {
        let ivars = self.ivars();
        let scale = ivars.scale.get();
        let size = self.bounds().size;
        let active = ivars.hovered.get() || ivars.held.get();
        let thick = if active { 5. } else { 3. } * scale;
        let inset = self.inset();
        let bar = |rect: NSRect, white: f64, alpha: f64| {
            NSColor::colorWithWhite_alpha(white, alpha).setFill();
            NSBezierPath::bezierPathWithRoundedRect_xRadius_yRadius(rect, thick / 2., thick / 2.).fill();
        };
        let knob = |center: NSPoint| {
            let radius = KNOB * scale / 2.;
            NSColor::colorWithWhite_alpha(0., 0.22).setFill();
            let ring = NSRect::new(NSPoint::new(center.x - radius - 1., center.y - radius - 0.5), NSSize::new(2. * radius + 2., 2. * radius + 2.));
            NSBezierPath::bezierPathWithOvalInRect(ring).fill();
            NSColor::whiteColor().setFill();
            let dot = NSRect::new(NSPoint::new(center.x - radius, center.y - radius), NSSize::new(2. * radius, 2. * radius));
            NSBezierPath::bezierPathWithOvalInRect(dot).fill();
        };
        if ivars.vertical {
            let length = (size.height - 2. * inset).max(0.);
            let x = (size.width - thick) / 2.;
            bar(NSRect::new(NSPoint::new(x, inset), NSSize::new(thick, length)), 1., 0.25);
            let filled = length * ivars.value.get();
            bar(NSRect::new(NSPoint::new(x, inset + length - filled), NSSize::new(thick, filled)), 1., 1.);
            knob(NSPoint::new(size.width / 2., inset + length - filled));
        } else {
            let length = (size.width - 2. * inset).max(0.);
            let y = (size.height - thick) / 2.;
            bar(NSRect::new(NSPoint::new(inset, y), NSSize::new(length, thick)), 1., 0.25);
            bar(NSRect::new(NSPoint::new(inset, y), NSSize::new(length * ivars.extra.get(), thick)), 1., 0.4);
            bar(NSRect::new(NSPoint::new(inset, y), NSSize::new(length * ivars.value.get(), thick)), 1., 1.);
            if active {
                knob(NSPoint::new(inset + length * ivars.value.get(), size.height / 2.));
            }
        }
    }
}

define_class!(
    /// Where the buttons' clicks go.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "SailFloatingTarget"]
    struct Target;

    impl Target {
        #[unsafe(method(close:))]
        fn close(&self, _sender: *mut AnyObject) {
            command("pause", 0.);
            ask(Ask::Close);
        }

        #[unsafe(method(back:))]
        fn back(&self, _sender: *mut AnyObject) {
            ask(Ask::Back);
        }

        #[unsafe(method(toggle:))]
        fn toggle(&self, _sender: *mut AnyObject) {
            command("toggle", 0.);
        }

        #[unsafe(method(backward:))]
        fn backward(&self, _sender: *mut AnyObject) {
            command("skip", -10.);
        }

        #[unsafe(method(forward:))]
        fn forward(&self, _sender: *mut AnyObject) {
            command("skip", 10.);
        }

        #[unsafe(method(mute:))]
        fn mute(&self, _sender: *mut AnyObject) {
            command("mute", 0.);
        }
    }
);

/// Moves the page's frame into the window, which opens where it last was,
/// or at the bottom right of the screen of `near` (the browser window).
/// A page another browser window had there goes back to its tab first.
pub(crate) fn open(holder: Holder, near: Option<&NSWindow>) -> bool {
    let Some(mtm) = MainThreadMarker::new() else { return false };
    if let Some(previous) = FLOATING.with_borrow_mut(Option::take) {
        (previous.give_back)();
        shut(previous);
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
    let panel: Retained<Panel> = unsafe {
        msg_send![
            Panel::alloc(mtm),
            initWithContentRect: content_rect,
            styleMask: style,
            backing: NSBackingStoreType::Buffered,
            defer: false
        ]
    };
    panel.setTitlebarAppearsTransparent(true);
    panel.setTitleVisibility(NSWindowTitleVisibility::Hidden);
    for button in [NSWindowButton::CloseButton, NSWindowButton::MiniaturizeButton, NSWindowButton::ZoomButton] {
        if let Some(button) = panel.standardWindowButton(button) {
            button.setHidden(true);
        }
    }
    panel.setLevel(FLOATING_LEVEL);
    // On every desktop, over the apps in full screen and with every app in
    // Stage Manager, out of ⌘`; and still, as Apple advises for such a
    // panel, instead of sliding away and back with each change of desktop.
    panel.setCollectionBehavior(
        NSWindowCollectionBehavior::CanJoinAllSpaces
            | NSWindowCollectionBehavior::CanJoinAllApplications
            | NSWindowCollectionBehavior::Stationary
            | NSWindowCollectionBehavior::FullScreenAuxiliary
            | NSWindowCollectionBehavior::IgnoresCycle,
    );
    panel.setHidesOnDeactivate(false);
    panel.setFloatingPanel(true);
    // No zoom in or out: with the page's layers in it, macOS's animation
    // stopped halfway and left the closed window on the screen.
    panel.setAnimationBehavior(objc2_app_kit::NSWindowAnimationBehavior::None);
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
    // The page at its own size on the stage, which the window scales.
    let base = base(content_rect.size.width / content_rect.size.height);
    let stage = NSView::initWithFrame(NSView::alloc(mtm), bounds);
    stage.setAutoresizingMask(fill);
    stage.setWantsLayer(true);
    content.addSubview(&stage);
    let frame_view = &holder.frame_view;
    frame_view.removeFromSuperview();
    stage.addSubview(frame_view);
    frame_view.setAutoresizingMask(NSAutoresizingMaskOptions::empty());
    frame_view.setFrame(NSRect::new(NSPoint::new(0., 0.), base));
    holder.page.setFrame(NSRect::new(NSPoint::new(0., 0.), base));
    holder.page.setAutoresizingMask(fill);
    frame_view.setHidden(false);
    frame_view.setAlphaValue(1.);
    stage.setBoundsOrigin(NSPoint::new(0., 0.));
    stage.setBoundsSize(base);

    let overlay: Retained<Overlay> = unsafe { msg_send![Overlay::alloc(mtm), initWithFrame: bounds] };
    overlay.setAutoresizingMask(fill);
    let options = NSTrackingAreaOptions::MouseEnteredAndExited
        | NSTrackingAreaOptions::MouseMoved
        | NSTrackingAreaOptions::ActiveAlways
        | NSTrackingAreaOptions::InVisibleRect;
    let area = unsafe {
        NSTrackingArea::initWithRect_options_owner_userInfo(NSTrackingArea::alloc(), bounds, options, Some(&overlay), None)
    };
    overlay.addTrackingArea(&area);
    let target: Retained<Target> = unsafe { msg_send![Target::alloc(mtm), init] };
    let parts = build(mtm, &overlay, &target);
    content.addSubview(&overlay);
    panel.orderFrontRegardless();
    FLOATING.with_borrow_mut(|floating| {
        *floating = Some(Floating {
            panel,
            stage,
            frame_view: holder.frame_view,
            base: Cell::new(base),
            overlay,
            parts,
            _target: target,
            page: holder.page,
            world: holder.world,
            frame: holder.frame,
            ask: holder.ask,
            give_back: holder.give_back,
            video: Cell::new(Video::default()),
            shown: Cell::new(false),
            pinned: Cell::new(false),
            moved_at: Cell::new(Instant::now()),
            resizing_pointer: Cell::new(false),
            scale: Cell::new(f64::NAN),
            play_symbol: Cell::new(""),
            sound_symbol: Cell::new(""),
        });
    });
    layout();
    // A moment in sight, so the controls are known; then as the pointer says.
    pointer_moved();
    true
}

/// The controls, in `overlay`, hidden.
fn build(mtm: MainThreadMarker, overlay: &Overlay, target: &Target) -> Parts {
    let fill = NSAutoresizingMaskOptions::ViewWidthSizable | NSAutoresizingMaskOptions::ViewHeightSizable;
    let bounds = overlay.bounds();
    let controls: Retained<Controls> = unsafe { msg_send![Controls::alloc(mtm), initWithFrame: bounds] };
    let controls = Retained::into_super(controls);
    controls.setAutoresizingMask(fill);
    controls.setWantsLayer(true);
    controls.setAlphaValue(0.);
    overlay.addSubview(&controls);
    let shade: Retained<Shade> = unsafe { msg_send![Shade::alloc(mtm), initWithFrame: bounds] };
    shade.setAutoresizingMask(fill);
    controls.addSubview(&shade);

    let button = |action: Sel, tip: &str| {
        let button: Retained<Button> = unsafe { msg_send![Button::alloc(mtm), initWithFrame: NSRect::ZERO] };
        button.setBordered(false);
        button.setImagePosition(NSCellImagePosition::ImageOnly);
        button.setImageScaling(NSImageScaling::ScaleNone);
        button.setContentTintColor(Some(&NSColor::whiteColor()));
        unsafe {
            button.setTarget(Some(target));
            button.setAction(Some(action));
        }
        button.setToolTip(Some(&NSString::from_str(tip)));
        button
    };
    let label = |text: &str| {
        let label = NSTextField::labelWithString(&NSString::from_str(text), mtm);
        label.setTextColor(Some(&NSColor::whiteColor()));
        label.setAlignment(NSTextAlignment::Center);
        label
    };
    // The buttons on the video itself: white, with a shadow to stand out.
    let lifted = |button: &Button| {
        let shadow = NSShadow::new();
        shadow.setShadowColor(Some(&NSColor::colorWithWhite_alpha(0., 0.55)));
        shadow.setShadowBlurRadius(6.);
        shadow.setShadowOffset(NSSize::new(0., -1.));
        button.setWantsLayer(true);
        button.setShadow(Some(&shadow));
    };

    let close_glass = glass(mtm);
    let close = button(sel!(close:), "Chiudi");
    let back_glass = glass(mtm);
    let back = button(sel!(back:), "Torna alla scheda");
    let backward = button(sel!(backward:), "Indietro di 10 secondi");
    let play = button(sel!(toggle:), "Riproduci o metti in pausa");
    let forward = button(sel!(forward:), "Avanti di 10 secondi");
    for center in [&backward, &play, &forward] {
        lifted(center);
    }
    let bar = glass(mtm);
    let now = label("0:00");
    let left = label("--:--");
    let live = label("IN DIRETTA");
    live.setHidden(true);
    let seek = Track::new(mtm, false);
    let sound = button(sel!(mute:), "Audio");
    let pop = glass(mtm);
    let level = Track::new(mtm, true);
    let tip_glass = glass(mtm);
    let tip = label("0:00");
    for view in [&*pop, &level, &tip_glass, &tip] {
        reveal(view, false);
    }
    for view in [&*close_glass, &back_glass, &bar, &pop, &tip_glass] {
        controls.addSubview(view);
    }
    for view in [&*close, &*back, &*backward, &*play, &*forward, &*sound] {
        controls.addSubview(view);
    }
    for view in [&*now, &*left, &*live, &*tip] {
        controls.addSubview(view);
    }
    controls.addSubview(&seek);
    controls.addSubview(&level);
    Parts {
        controls,
        close_glass,
        close,
        back_glass,
        back,
        backward,
        play,
        forward,
        bar,
        now,
        left,
        live,
        seek,
        sound,
        pop,
        level,
        tip_glass,
        tip,
    }
}

/// macOS's glass: the Liquid Glass of macOS 26, darkened a little so white
/// stands out on a bright video; before it, the dark vibrancy.
fn glass(mtm: MainThreadMarker) -> Retained<NSView> {
    if AnyClass::get(c"NSGlassEffectView").is_some() {
        let glass = NSGlassEffectView::new(mtm);
        glass.setStyle(NSGlassEffectViewStyle::Regular);
        glass.setTintColor(Some(&NSColor::colorWithWhite_alpha(0., 0.3)));
        return Retained::into_super(glass);
    }
    let effect = NSVisualEffectView::new(mtm);
    effect.setMaterial(NSVisualEffectMaterial::HUDWindow);
    effect.setBlendingMode(NSVisualEffectBlendingMode::WithinWindow);
    effect.setState(NSVisualEffectState::Active);
    effect.setWantsLayer(true);
    Retained::into_super(effect)
}

/// Rounds a glass from [`glass`].
fn round(view: &NSView, radius: f64) {
    if AnyClass::get(c"NSGlassEffectView").is_some()
        && let Some(glass) = view.downcast_ref::<NSGlassEffectView>()
    {
        glass.setCornerRadius(radius);
        return;
    }
    view.setWantsLayer(true);
    let layer: *mut AnyObject = unsafe { msg_send![view, layer] };
    if let Some(layer) = unsafe { layer.as_ref() } {
        let _: () = unsafe { msg_send![layer, setCornerRadius: radius] };
        let _: () = unsafe { msg_send![layer, setMasksToBounds: true] };
    }
}

/// Shows or hides a view of the controls; the glass also by its opacity,
/// so it is gone whatever way macOS draws it.
fn reveal(view: &NSView, on: bool) {
    view.setHidden(!on);
    view.setAlphaValue(if on { 1. } else { 0. });
}

/// One of Apple's symbols, at `size` points.
fn symbol(name: &str, size: f64, weight: NSFontWeight) -> Option<Retained<NSImage>> {
    let image = NSImage::imageWithSystemSymbolName_accessibilityDescription(&NSString::from_str(name), None)?;
    let configuration = NSImageSymbolConfiguration::configurationWithPointSize_weight(size, weight);
    image.imageWithSymbolConfiguration(&configuration)
}

fn set_symbol(button: &Button, name: &str, size: f64, weight: NSFontWeight) {
    if let Some(image) = symbol(name, size, weight) {
        button.setImage(Some(&image));
    }
}

/// The size the page is laid out at in the window: [`BASE`] points on its
/// longer side, at the video's proportions (`aspect`, width over height).
/// Large enough for a sharp video (the site picks its quality from it),
/// fixed so that resizing the window only scales it.
fn base(aspect: f64) -> NSSize {
    let aspect = if aspect.is_finite() && aspect > 0. { aspect } else { 16. / 9. };
    if aspect >= 1. {
        NSSize::new(BASE, (BASE / aspect).round())
    } else {
        NSSize::new((BASE * aspect).round(), BASE)
    }
}

/// The stage's bounds back to the page's size after the window changed
/// size: what it holds fills the window again, scaled.
fn fit_stage(floating: &Floating) {
    let base = floating.base.get();
    let stage = &floating.stage;
    let bounds = stage.bounds().size;
    // AppKit keeps the scale when the window resizes the stage, with a
    // rounding error: only a real difference counts.
    if (bounds.width - base.width).abs() > 0.01 || (bounds.height - base.height).abs() > 0.01 {
        stage.setBoundsOrigin(NSPoint::new(0., 0.));
        stage.setBoundsSize(base);
    }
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
    shut(floating);
}

fn shut(floating: Floating) {
    RESIZE.set(None);
    cursor_in_background(false);
    if floating.resizing_pointer.get() {
        NSCursor::arrowCursor().set();
    }
    LAST.set(Some(floating.panel.contentRectForFrameRect(floating.panel.frame())));
    floating.panel.orderOut(None);
    floating.panel.close();
}

/// The video's proportions, once the page knows them: the window keeps
/// its width and takes their height, its top edge staying.
pub(crate) fn set_aspect(width: f64, height: f64) {
    if width <= 0. || height <= 0. {
        return;
    }
    let Some(panel) = with(|floating| floating.panel.clone()) else { return };
    panel.setContentAspectRatio(NSSize::new(width, height));
    // The page laid out once more, at these proportions.
    with(|floating| {
        let base = base(width / height);
        if floating.base.replace(base) != base {
            floating.frame_view.setFrame(NSRect::new(NSPoint::new(0., 0.), base));
            fit_stage(floating);
        }
    });
    let content = panel.contentRectForFrameRect(panel.frame());
    let new_height = (content.size.width * height / width).round();
    if (new_height - content.size.height).abs() < 1. {
        return;
    }
    let top = content.origin.y + content.size.height;
    let rect = NSRect::new(NSPoint::new(content.origin.x, top - new_height), NSSize::new(content.size.width, new_height));
    panel.setFrame_display(panel.frameRectForContentRect(rect), true);
}

/// What the page reports of its video (`pip-state …`, without the word).
pub(crate) fn set_state(text: &str) {
    let Some(video) = Video::parse(text) else { return };
    with(|floating| {
        floating.video.set(video);
        let parts = &floating.parts;
        // A line held while the button is up missed its letting go: free.
        if NSEvent::pressedMouseButtons() & 1 == 0 {
            parts.seek.ivars().held.set(false);
            parts.level.ivars().held.set(false);
        }
        let seek = parts.seek.ivars();
        if !seek.held.get() {
            seek.value.set(video.played());
        }
        seek.extra.set(video.loaded());
        parts.seek.setNeedsDisplay(true);
        if !parts.level.ivars().held.get() {
            parts.level.ivars().value.set(video.level());
            parts.level.setNeedsDisplay(true);
        }
        lay_out(floating);
    });
}

/// Asks the page's video to do something (`scripts::pip_agent`).
fn command(name: &str, value: f64) {
    let Some((page, world, frame)) = with(|floating| (floating.page.clone(), floating.world.clone(), floating.frame.clone())) else {
        return;
    };
    let value = if value.is_finite() { value } else { 0. };
    let script = NSString::from_str(&format!("window.__sailPipDo && window.__sailPipDo('{name}', {value})"));
    unsafe { page.evaluateJavaScript_inFrame_inContentWorld_completionHandler(&script, frame.as_deref(), &world, None) };
}

/// Asks the browser, outside any hold on the window.
fn ask(what: Ask) {
    if let Some(ask) = with(|floating| floating.ask.clone()) {
        ask(what);
    }
}

/// The time line was clicked or dragged to `fraction`: the video goes
/// there, and the time shown follows at once.
fn seek_to(fraction: f64) {
    with(|floating| {
        let mut video = floating.video.get();
        if video.known() {
            video.time = fraction * video.duration;
            floating.video.set(video);
            lay_out(floating);
        }
    });
    command("seek", fraction);
}

/// The volume's line was clicked or dragged.
fn volume_to(level: f64) {
    with(|floating| {
        let mut video = floating.video.get();
        video.volume = level;
        video.muted = level <= 0.;
        floating.video.set(video);
        lay_out(floating);
    });
    command("volume", level);
}

/// The time under the pointer on the time line, in a bubble above it; or
/// none.
fn seek_pointer(at: Option<f64>) {
    with(|floating| {
        let parts = &floating.parts;
        let video = floating.video.get();
        let Some(fraction) = at.filter(|_| video.known()) else {
            reveal(&parts.tip, false);
            reveal(&parts.tip_glass, false);
            return;
        };
        let scale = floating.scale.get().clamp(0.7, 1.1);
        parts.tip.setStringValue(&NSString::from_str(&clock(fraction * video.duration)));
        parts.tip.sizeToFit();
        let label = parts.tip.frame().size;
        let seek = parts.seek.frame();
        let inset = KNOB * scale / 2.;
        let x = seek.origin.x + inset + fraction * (seek.size.width - 2. * inset);
        let (width, height) = (label.width + 16. * scale, label.height + 8. * scale);
        let room = floating.overlay.bounds().size.width;
        let left = (x - width / 2.).clamp(4., (room - width - 4.).max(4.));
        let top = parts.bar.frame().origin.y - 6. * scale - height;
        parts.tip_glass.setFrame(NSRect::new(NSPoint::new(left, top), NSSize::new(width, height)));
        round(&parts.tip_glass, height / 2.);
        parts.tip.setFrame(NSRect::new(
            NSPoint::new(left + (width - label.width) / 2., top + (height - label.height) / 2.),
            label,
        ));
        reveal(&parts.tip_glass, true);
        reveal(&parts.tip, true);
    });
}

/// The pointer moved over the window: the controls show, and hide again a
/// moment after it stops; at an edge it becomes the resizing pointer; over
/// the speaker the volume's line rises.
fn pointer_moved() {
    if with(|floating| floating.moved_at.set(Instant::now())).is_none() {
        return;
    }
    show_controls();
    with(|floating| {
        let Some(point) = pointer_in(&floating.overlay) else { return };
        match Edges::at(floating.overlay.bounds().size, point) {
            Some(edges) => {
                edges.cursor().set();
                floating.resizing_pointer.set(true);
            }
            None if floating.resizing_pointer.replace(false) => NSCursor::arrowCursor().set(),
            None => {}
        }
        let parts = &floating.parts;
        let volume = over_volume(floating, point) || parts.level.ivars().held.get();
        if volume == parts.pop.isHidden() {
            reveal(&parts.pop, volume);
            reveal(&parts.level, volume);
        }
    });
    schedule_hide(IDLE + Duration::from_millis(50));
}

fn pointer_left() {
    cursor_in_background(false);
    with(|floating| {
        if floating.resizing_pointer.replace(false) {
            NSCursor::arrowCursor().set();
        }
    });
    schedule_hide(Duration::from_millis(250));
}

/// The pointer in `view`'s coordinates.
fn pointer_in(view: &NSView) -> Option<NSPoint> {
    let window = view.window()?;
    let in_window = window.convertPointFromScreen(NSEvent::mouseLocation());
    Some(view.convertPoint_fromView(in_window, None))
}

/// Whether `point` is over the speaker or its line (with the gap between).
fn over_volume(floating: &Floating, point: NSPoint) -> bool {
    let parts = &floating.parts;
    let sound = parts.sound.frame();
    let pop = parts.pop.frame();
    let inside = |rect: NSRect| {
        point.x >= rect.origin.x
            && point.x <= rect.origin.x + rect.size.width
            && point.y >= rect.origin.y
            && point.y <= rect.origin.y + rect.size.height
    };
    let bridge = NSRect::new(
        NSPoint::new(pop.origin.x, pop.origin.y),
        NSSize::new(pop.size.width, sound.origin.y + sound.size.height - pop.origin.y),
    );
    inside(sound) || (!parts.pop.isHidden() && inside(bridge))
}

/// Whether `point` is over one of the controls, which stay while it is.
fn over_controls(floating: &Floating, point: NSPoint) -> bool {
    let parts = &floating.parts;
    [&*parts.close_glass, &parts.back_glass, &parts.bar, &parts.play, &parts.backward, &parts.forward]
        .into_iter()
        .chain((!parts.pop.isHidden()).then_some(&*parts.pop))
        .any(|view| {
            let rect = view.frame();
            !view.isHidden()
                && point.x >= rect.origin.x
                && point.x <= rect.origin.x + rect.size.width
                && point.y >= rect.origin.y
                && point.y <= rect.origin.y + rect.size.height
        })
}

fn schedule_hide(after: Duration) {
    if HIDE_PENDING.replace(true) {
        return;
    }
    let when = DispatchTime::try_from(after).unwrap_or(DispatchTime::NOW);
    let _ = DispatchQueue::main().after(when, maybe_hide);
}

/// The controls hide once the pointer has left the window, or has rested
/// on the video (not on a control) for a while; a button held keeps them.
fn maybe_hide() {
    HIDE_PENDING.set(false);
    enum Next {
        Hide,
        Wait(Duration),
        Nothing,
    }
    let next = with(|floating| {
        if !floating.shown.get() || floating.pinned.get() {
            return Next::Nothing;
        }
        if NSEvent::pressedMouseButtons() & 1 != 0 {
            return Next::Wait(Duration::from_millis(500));
        }
        let Some(point) = pointer_in(&floating.overlay) else { return Next::Hide };
        let size = floating.overlay.bounds().size;
        let inside = point.x >= 0. && point.y >= 0. && point.x <= size.width && point.y <= size.height;
        if !inside {
            return Next::Hide;
        }
        if over_controls(floating, point) {
            return Next::Wait(Duration::from_millis(800));
        }
        let rested = floating.moved_at.get().elapsed();
        if rested < IDLE { Next::Wait(IDLE - rested + Duration::from_millis(50)) } else { Next::Hide }
    });
    match next {
        Some(Next::Hide) => hide_controls(),
        Some(Next::Wait(after)) => schedule_hide(after),
        _ => {}
    }
}

fn show_controls() {
    let Some(Some(controls)) = with(|floating| (!floating.shown.replace(true)).then(|| floating.parts.controls.clone())) else {
        return;
    };
    fade(&controls, 1.);
}

fn hide_controls() {
    let Some(Some(controls)) = with(|floating| {
        let parts = &floating.parts;
        if parts.seek.ivars().held.get() || parts.level.ivars().held.get() {
            return None;
        }
        floating.shown.replace(false).then(|| {
            for view in [&*parts.pop, &parts.level, &parts.tip, &parts.tip_glass] {
                reveal(view, false);
            }
            parts.controls.clone()
        })
    }) else {
        return;
    };
    fade(&controls, 0.);
}

fn fade(view: &NSView, alpha: f64) {
    let view = view.retain();
    let changes = RcBlock::new(move |context: NonNull<NSAnimationContext>| {
        unsafe { context.as_ref() }.setDuration(0.2);
        view.animator().setAlphaValue(alpha);
    });
    NSAnimationContext::runAnimationGroup(&changes);
}

/// Lays the controls out for the window's size.
fn layout() {
    with(lay_out);
}

fn lay_out(floating: &Floating) {
    fit_stage(floating);
    let size = floating.overlay.bounds().size;
    let (width, height) = (size.width, size.height);
    if width < 1. || height < 1. {
        return;
    }
    // Everything grows and shrinks with the window, from a 560 × 315 one.
    // The window against a 560 × 315 one. The middle grows with it; the
    // bar and the buttons at the edges only a little, so that over a large
    // video they stay small and leave the subtitles in sight.
    let ratio = (width / 560.).min(height / 315.);
    // The first time it is NaN: always a new size.
    let previous = floating.scale.get();
    let rescaled = previous.is_nan() || (ratio - previous).abs() >= 0.01;
    floating.scale.set(ratio);
    let scale = ratio.clamp(0.62, 1.5);
    let small = ratio.clamp(0.7, 1.1);
    let parts = &floating.parts;
    let video = floating.video.get();
    let rect = |x: f64, y: f64, w: f64, h: f64| NSRect::new(NSPoint::new(x, y), NSSize::new(w, h));
    let margin = 8. * small;

    // The two round buttons at the top.
    let round_size = 28. * small;
    let close = rect(margin, margin, round_size, round_size);
    let back = rect(width - margin - round_size, margin, round_size, round_size);
    parts.close_glass.setFrame(close);
    parts.close.setFrame(close);
    parts.back_glass.setFrame(back);
    parts.back.setFrame(back);

    // The middle: −10, play or pause, +10.
    let narrow = width < 330.;
    let short = height < 170.;
    let (play_size, skip_size, gap) = (60. * scale, 46. * scale, 22. * scale);
    let middle = height / 2. - 6. * scale;
    parts.play.setFrame(rect(width / 2. - play_size / 2., middle - play_size / 2., play_size, play_size));
    parts.backward.setFrame(rect(width / 2. - play_size / 2. - gap - skip_size, middle - skip_size / 2., skip_size, skip_size));
    parts.forward.setFrame(rect(width / 2. + play_size / 2. + gap, middle - skip_size / 2., skip_size, skip_size));
    parts.play.setHidden(short);
    parts.backward.setHidden(short || narrow);
    parts.forward.setHidden(short || narrow);

    // The bar: time, line, time left (or live), speaker; thin.
    let bar_height = 26. * small;
    let bar = rect(margin, height - margin - bar_height, width - 2. * margin, bar_height);
    parts.bar.setFrame(bar);
    let font = NSFont::monospacedDigitSystemFontOfSize_weight(10.5 * small, unsafe { NSFontWeightSemibold });
    for label in [&parts.now, &parts.left, &parts.live, &parts.tip] {
        label.setFont(Some(&font));
    }
    parts.now.setStringValue(&NSString::from_str(&clock(video.time)));
    parts.left.setStringValue(&NSString::from_str(&video.remaining()));
    for label in [&parts.now, &parts.left, &parts.live] {
        label.sizeToFit();
    }
    let center_y = bar.origin.y + bar_height / 2.;
    let label_height = parts.now.frame().size.height;
    let (pad, space) = (11. * small, 8. * small);
    let sound_size = 22. * small;
    let sound_x = bar.origin.x + bar.size.width - 4. * small - sound_size;
    parts.sound.setFrame(rect(sound_x, center_y - sound_size / 2., sound_size, sound_size));
    let now_width = parts.now.frame().size.width;
    let start = bar.origin.x + pad;
    parts.now.setFrame(rect(start, center_y - label_height / 2., now_width, label_height));
    let left_width = parts.left.frame().size.width;
    let left_x = sound_x - 3. * small - left_width;
    parts.left.setFrame(rect(left_x, center_y - label_height / 2., left_width, label_height));
    let live = video.live();
    parts.left.setHidden(live || narrow);
    let line_start = start + now_width + space;
    let line_end = if live || narrow { sound_x - space } else { left_x - space };
    let line_height = 18. * small;
    parts.seek.setFrame(rect(line_start, center_y - line_height / 2., (line_end - line_start).max(0.), line_height));
    parts.seek.setHidden(live);
    parts.live.setHidden(!live);
    let live_width = parts.live.frame().size.width;
    parts.live.setFrame(rect(line_start, center_y - label_height / 2., live_width, label_height));
    parts.seek.ivars().scale.set(small);
    parts.level.ivars().scale.set(small);

    // The volume's line, above the speaker.
    let (pop_width, pop_height) = (26. * small, 104. * small);
    let pop = rect(sound_x + sound_size / 2. - pop_width / 2., bar.origin.y - 6. * small - pop_height, pop_width, pop_height);
    parts.pop.setFrame(pop);
    parts.level.setFrame(rect(pop.origin.x, pop.origin.y + 5. * small, pop.size.width, pop.size.height - 10. * small));

    // The symbols: at each new size, and the two that change with the video.
    let play_symbol = if video.paused { "play.fill" } else { "pause.fill" };
    let sound_symbol = match video.level() {
        0. => "speaker.slash.fill",
        level if level < 0.34 => "speaker.wave.1.fill",
        level if level < 0.67 => "speaker.wave.2.fill",
        _ => "speaker.wave.3.fill",
    };
    if rescaled {
        round(&parts.close_glass, round_size / 2.);
        round(&parts.back_glass, round_size / 2.);
        round(&parts.bar, bar_height / 2.);
        round(&parts.pop, pop_width / 2.);
        let (bold, medium, regular) = unsafe { (NSFontWeightBold, NSFontWeightMedium, NSFontWeightRegular) };
        set_symbol(&parts.close, "xmark", 11. * small, bold);
        set_symbol(&parts.back, "pip.exit", 12. * small, medium);
        set_symbol(&parts.backward, "gobackward.10", 27. * scale, regular);
        set_symbol(&parts.forward, "goforward.10", 27. * scale, regular);
    }
    if rescaled || floating.play_symbol.get() != play_symbol {
        floating.play_symbol.set(play_symbol);
        set_symbol(&parts.play, play_symbol, 34. * scale, unsafe { NSFontWeightRegular });
    }
    if rescaled || floating.sound_symbol.get() != sound_symbol {
        floating.sound_symbol.set(sound_symbol);
        set_symbol(&parts.sound, sound_symbol, 12. * small, unsafe { NSFontWeightMedium });
    }
}

/// Lets Sail set the pointer while another app is in front, only while the
/// pointer is over the window, as macOS's own picture-in-picture does: a
/// private switch of the window server, looked up when run.
fn cursor_in_background(on: bool) {
    type Connection = unsafe extern "C" fn() -> i32;
    type SetProperty = unsafe extern "C" fn(i32, i32, *const c_void, *const c_void) -> i32;
    unsafe extern "C" {
        fn dlsym(handle: *mut c_void, symbol: *const c_char) -> *mut c_void;
    }
    // `RTLD_DEFAULT`: every image loaded.
    let everywhere = -2isize as *mut c_void;
    let connection = unsafe { dlsym(everywhere, c"_CGSDefaultConnection".as_ptr()) };
    let set = unsafe { dlsym(everywhere, c"CGSSetConnectionProperty".as_ptr()) };
    if connection.is_null() || set.is_null() {
        return;
    }
    // SAFETY: the window server's own functions, with these signatures.
    let connection: Connection = unsafe { std::mem::transmute::<*mut c_void, Connection>(connection) };
    let set: SetProperty = unsafe { std::mem::transmute::<*mut c_void, SetProperty>(set) };
    let key = NSString::from_str("SetsCursorInBackground");
    let value = NSNumber::new_bool(on);
    unsafe {
        let id = connection();
        set(id, id, Retained::as_ptr(&key).cast(), Retained::as_ptr(&value).cast());
    }
}

/// An edge or corner was pressed: the window grows or shrinks with the
/// pointer until the button is let go, keeping the video's proportions,
/// with the opposite side or corner staying where it is.
fn start_resize(edges: Edges) {
    let Some(frame) = with(|floating| floating.panel.frame()) else { return };
    RESIZE.set(Some(Resize { start: NSEvent::mouseLocation(), frame, edges }));
    resize_step();
}

fn resize_step() {
    let Some(resize) = RESIZE.get() else { return };
    if NSEvent::pressedMouseButtons() & 1 == 0 {
        RESIZE.set(None);
        return;
    }
    if let Some(panel) = with(|floating| floating.panel.clone()) {
        let screen = panel.screen().map(|screen| screen.visibleFrame());
        panel.setFrame_display(resized(resize, NSEvent::mouseLocation(), panel.contentAspectRatio(), screen), true);
    }
    let when = DispatchTime::try_from(RESIZE_STEP).unwrap_or(DispatchTime::NOW);
    let _ = DispatchQueue::main().after(when, resize_step);
}

/// The window's frame for the pointer at `pointer` (both in screen points,
/// y up), at the proportions of `aspect`, no larger than `screen`.
fn resized(resize: Resize, pointer: NSPoint, aspect: NSSize, screen: Option<NSRect>) -> NSRect {
    let frame = resize.frame;
    let edges = resize.edges;
    let ratio = if aspect.width > 0. && aspect.height > 0. {
        aspect.width / aspect.height
    } else {
        frame.size.width / frame.size.height.max(1.)
    };
    let (dx, dy) = (pointer.x - resize.start.x, pointer.y - resize.start.y);
    let sideways = edges.left || edges.right;
    let upright = edges.top || edges.bottom;
    let by_width = frame.size.width + if edges.right { dx } else if edges.left { -dx } else { 0. };
    let by_height = (frame.size.height + if edges.top { dy } else if edges.bottom { -dy } else { 0. }) * ratio;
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
    let x = if edges.left { frame.origin.x + frame.size.width - width } else { frame.origin.x };
    let y = if edges.bottom || !upright { frame.origin.y + frame.size.height - height } else { frame.origin.y };
    NSRect::new(NSPoint::new(x, y), NSSize::new(width, height))
}

/// For trying the window without a mouse (`SAIL_DEBUG`'s `pip-do`):
/// `show [volume|tip]` keeps the controls in sight, `hide`, the buttons'
/// `toggle`, `skip <s>`, `seek <f>`, `volume <v>`, `mute`, `back`,
/// `close`, `size <width>`, `state` (in the log), `snapshot <file.png>`
/// (AppKit's drawing), `shot <file.png>` (the window as on screen, where
/// macOS allows it), and `click`, `double`, `drag` (the mouse's events).
pub(crate) fn debug(line: &str) {
    let (name, value) = line.split_once(' ').unwrap_or((line, ""));
    match name {
        "show" => {
            with(|floating| floating.pinned.set(true));
            show_controls();
            with(|floating| {
                let parts = &floating.parts;
                if value == "volume" {
                    reveal(&parts.pop, true);
                    reveal(&parts.level, true);
                }
            });
            if value == "tip" {
                seek_pointer(Some(0.4));
            }
        }
        "hide" => {
            with(|floating| floating.pinned.set(false));
            hide_controls();
        }
        "seek" => seek_to(value.parse().unwrap_or(0.)),
        "volume" => volume_to(value.parse().unwrap_or(1.)),
        "toggle" | "skip" | "mute" | "pause" => command(name, value.parse().unwrap_or(0.)),
        // The window this wide, as dragging its corner would make it.
        "size" => {
            let Some(panel) = with(|floating| floating.panel.clone()) else { return };
            let frame = panel.frame();
            let width: f64 = value.parse().unwrap_or(frame.size.width);
            let height = (width * frame.size.height / frame.size.width).round();
            let top = frame.origin.y + frame.size.height;
            panel.setFrame_display(NSRect::new(NSPoint::new(frame.origin.x + frame.size.width - width, top - height), NSSize::new(width, height)), true);
        }
        // Clicks and drags sent to the window as the mouse's would be, at
        // points from its top left: `click x y`, `double x y`, `drag x1 y1
        // x2 y2`.
        "click" | "double" | "drag" => {
            let numbers: Vec<f64> = value.split(' ').filter_map(|number| number.parse().ok()).collect();
            match (name, numbers.as_slice()) {
                ("click", [x, y]) => click(NSPoint::new(*x, *y), 1),
                ("double", [x, y]) => click(NSPoint::new(*x, *y), 2),
                ("drag", [x1, y1, x2, y2]) => drag(NSPoint::new(*x1, *y1), NSPoint::new(*x2, *y2)),
                _ => {}
            }
        }
        "shot" if !value.is_empty() => {
            if let Some(number) = with(|floating| floating.panel.windowNumber()) {
                photograph(number as u32, value);
            }
        }
        "back" => ask(Ask::Back),
        "close" => {
            command("pause", 0.);
            ask(Ask::Close);
        }
        "state" => eprintln!("sail: picture-in-picture {:?}", with(|floating| floating.video.get())),
        // Where the page is drawn: the stage's frame and bounds, the page in
        // the window, and their layers (the scale is the layers').
        "geometry" => {
            with(|floating| {
                let layer = |view: &NSView| -> String {
                    let layer: *mut AnyObject = unsafe { msg_send![view, layer] };
                    let Some(layer) = (unsafe { layer.as_ref() }) else { return "no layer".into() };
                    let frame: NSRect = unsafe { msg_send![layer, frame] };
                    let bounds: NSRect = unsafe { msg_send![layer, bounds] };
                    let transform: Transform = unsafe { msg_send![layer, transform] };
                    let sublayers: Transform = unsafe { msg_send![layer, sublayerTransform] };
                    format!(
                        "layer frame {:?} bounds {:?} scale {} sublayers {}",
                        frame.size, bounds.size, transform.0[0], sublayers.0[0]
                    )
                };
                let page_in_window = floating.page.convertRect_toView(floating.page.bounds(), None);
                eprintln!(
                    "sail: geometry stage frame {:?} bounds {:?}; {}; frame view {:?}, {}; page {:?} in window {:?}, {}",
                    floating.stage.frame().size,
                    floating.stage.bounds().size,
                    layer(&floating.stage),
                    floating.frame_view.frame().size,
                    layer(&floating.frame_view),
                    floating.page.frame().size,
                    page_in_window,
                    layer(&floating.page),
                );
            });
        }
        // The controls drawn into a picture, for trials where photos of the
        // windows are not allowed: AppKit's drawing only, so the glass and
        // the video come out empty.
        "snapshot" if !value.is_empty() => {
            with(|floating| {
                let view = &floating.overlay;
                let bounds = view.bounds();
                let Some(picture) = view.bitmapImageRepForCachingDisplayInRect(bounds) else { return };
                view.cacheDisplayInRect_toBitmapImageRep(bounds, &picture);
                let png = unsafe {
                    picture.representationUsingType_properties(
                        objc2_app_kit::NSBitmapImageFileType::PNG,
                        &objc2_foundation::NSDictionary::new(),
                    )
                };
                if let Some(png) = png {
                    png.writeToFile_atomically(&NSString::from_str(value), true);
                }
            });
        }
        _ => {}
    }
}

/// Core Animation's `CATransform3D`, read for `debug geometry`.
#[repr(C)]
#[derive(Clone, Copy)]
struct Transform([f64; 16]);

// SAFETY: sixteen doubles, as `CATransform3D` is.
unsafe impl objc2::encode::Encode for Transform {
    const ENCODING: objc2::encode::Encoding = objc2::encode::Encoding::Struct("CATransform3D", &[const { objc2::encode::Encoding::Double }; 16]);
}

/// A mouse event of `kind` at `point` of the window (from its top left).
fn synthetic(kind: objc2_app_kit::NSEventType, point: NSPoint, clicks: isize) -> Option<(Retained<Panel>, Retained<NSEvent>)> {
    let (panel, overlay) = with(|floating| (floating.panel.clone(), floating.overlay.clone()))?;
    let location = overlay.convertPoint_toView(point, None);
    thread_local! {
        static NUMBER: Cell<isize> = const { Cell::new(0) };
    }
    let number = NUMBER.with(|number| {
        number.set(number.get() + 1);
        number.get()
    });
    let now = objc2_foundation::NSProcessInfo::processInfo().systemUptime();
    let event = NSEvent::mouseEventWithType_location_modifierFlags_timestamp_windowNumber_context_eventNumber_clickCount_pressure(
        kind,
        location,
        objc2_app_kit::NSEventModifierFlags::empty(),
        now,
        panel.windowNumber(),
        None,
        number,
        clicks,
        1.,
    )?;
    Some((panel, event))
}

/// A click (two for a double click), through the window as a real one:
/// the button let go is waiting when it is pressed.
fn click(point: NSPoint, clicks: isize) {
    use objc2_app_kit::NSEventType;
    for count in 1..=clicks {
        let (Some((panel, down)), Some((_, up))) =
            (synthetic(NSEventType::LeftMouseDown, point, count), synthetic(NSEventType::LeftMouseUp, point, count))
        else {
            return;
        };
        panel.postEvent_atStart(&up, true);
        panel.sendEvent(&down);
    }
}

/// Pressed at `from`, dragged to `to`, let go there.
fn drag(from: NSPoint, to: NSPoint) {
    use objc2_app_kit::NSEventType;
    let Some((panel, down)) = synthetic(NSEventType::LeftMouseDown, from, 1) else { return };
    panel.sendEvent(&down);
    for step in 1..=5 {
        let t = f64::from(step) / 5.;
        let point = NSPoint::new(from.x + (to.x - from.x) * t, from.y + (to.y - from.y) * t);
        if let Some((_, moved)) = synthetic(NSEventType::LeftMouseDragged, point, 1) {
            panel.sendEvent(&moved);
        }
    }
    if let Some((_, up)) = synthetic(NSEventType::LeftMouseUp, to, 1) {
        panel.sendEvent(&up);
    }
}

/// The window as it is on the screen, video and glass included, in a PNG:
/// an app may photograph its own windows. With the window server's
/// `CGWindowListCreateImage`, looked up when run (the SDK now says
/// ScreenCaptureKit), and ImageIO.
fn photograph(window: u32, path: &str) {
    #[repr(C)]
    #[derive(Clone, Copy)]
    struct Rect {
        x: f64,
        y: f64,
        width: f64,
        height: f64,
    }
    type Create = unsafe extern "C" fn(Rect, u32, u32, u32) -> *const c_void;
    unsafe extern "C" {
        fn dlsym(handle: *mut c_void, symbol: *const c_char) -> *mut c_void;
    }
    #[link(name = "ImageIO", kind = "framework")]
    unsafe extern "C" {
        fn CGImageDestinationCreateWithURL(url: *const c_void, kind: *const c_void, count: usize, options: *const c_void) -> *mut c_void;
        fn CGImageDestinationAddImage(destination: *mut c_void, image: *const c_void, properties: *const c_void);
        fn CGImageDestinationFinalize(destination: *mut c_void) -> bool;
    }
    #[link(name = "CoreFoundation", kind = "framework")]
    unsafe extern "C" {
        fn CFRelease(object: *const c_void);
    }
    let create = unsafe { dlsym(-2isize as *mut c_void, c"CGWindowListCreateImage".as_ptr()) };
    if create.is_null() {
        eprintln!("sail: shot: no CGWindowListCreateImage");
        return;
    }
    // SAFETY: the window server's function, with this signature.
    let create: Create = unsafe { std::mem::transmute::<*mut c_void, Create>(create) };
    // The window alone (`IncludingWindow`), without its frame, sharp.
    let null = Rect { x: f64::INFINITY, y: f64::INFINITY, width: 0., height: 0. };
    let image = unsafe { create(null, 1 << 3, window, 1 | (1 << 3)) };
    if image.is_null() {
        eprintln!("sail: shot: no picture");
        return;
    }
    let url = objc2_foundation::NSURL::fileURLWithPath(&NSString::from_str(path));
    let kind = NSString::from_str("public.png");
    unsafe {
        let destination = CGImageDestinationCreateWithURL(Retained::as_ptr(&url).cast(), Retained::as_ptr(&kind).cast(), 1, std::ptr::null());
        if !destination.is_null() {
            CGImageDestinationAddImage(destination, image, std::ptr::null());
            let written = CGImageDestinationFinalize(destination);
            eprintln!("sail: shot {path}: {written}");
            CFRelease(destination);
        }
        CFRelease(image);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn resize(left: bool, right: bool, top: bool, bottom: bool) -> Resize {
        Resize {
            start: NSPoint::new(0., 0.),
            frame: NSRect::new(NSPoint::new(100., 100.), NSSize::new(480., 270.)),
            edges: Edges { left, right, top, bottom },
        }
    }

    const WIDE: NSSize = NSSize::new(16., 9.);

    #[test]
    fn the_bottom_right_corner_grows_keeping_the_top_left() {
        let frame = resized(resize(false, true, false, true), NSPoint::new(160., -40.), WIDE, None);
        assert_eq!((frame.size.width, frame.size.height), (640., 360.));
        assert_eq!(frame.origin.x, 100.);
        assert_eq!(frame.origin.y + frame.size.height, 370.);
    }

    #[test]
    fn the_left_edge_keeps_the_right_side_and_the_top() {
        let frame = resized(resize(true, false, false, false), NSPoint::new(-160., 0.), WIDE, None);
        assert_eq!((frame.size.width, frame.size.height), (640., 360.));
        assert_eq!(frame.origin.x + frame.size.width, 580.);
        assert_eq!(frame.origin.y + frame.size.height, 370.);
    }

    #[test]
    fn the_top_edge_keeps_the_bottom() {
        let frame = resized(resize(false, false, true, false), NSPoint::new(0., 90.), WIDE, None);
        assert_eq!((frame.size.width, frame.size.height), (640., 360.));
        assert_eq!(frame.origin.y, 100.);
    }

    #[test]
    fn it_stays_between_the_least_and_the_screen() {
        let small = resized(resize(false, true, false, false), NSPoint::new(-400., 0.), WIDE, None);
        assert_eq!(small.size.width, LEAST_WIDTH);
        let screen = NSRect::new(NSPoint::new(0., 0.), NSSize::new(1512., 900.));
        let large = resized(resize(false, true, false, false), NSPoint::new(5000., 0.), WIDE, Some(screen));
        assert_eq!((large.size.width, large.size.height), (1512., 851.));
    }

    #[test]
    fn the_edges_are_found_near_the_sides() {
        let size = NSSize::new(480., 270.);
        assert_eq!(Edges::at(size, NSPoint::new(240., 135.)), None);
        assert_eq!(Edges::at(size, NSPoint::new(2., 2.)), Some(Edges { left: true, top: true, ..Edges::default() }));
        assert_eq!(Edges::at(size, NSPoint::new(478., 135.)), Some(Edges { right: true, ..Edges::default() }));
        assert_eq!(Edges::at(size, NSPoint::new(240., 268.)), Some(Edges { bottom: true, ..Edges::default() }));
    }

    #[test]
    fn the_page_reports_its_video() {
        let video = Video::parse("75.50 3600.00 120.00 0 0.500 0").unwrap();
        assert_eq!((video.time, video.paused, video.volume, video.muted), (75.5, false, 0.5, false));
        assert!((video.played() - 75.5 / 3600.).abs() < 1e-9);
        assert_eq!(video.remaining(), "-58:44");
        let live = Video::parse("10.00 inf 0.00 1 1.000 1").unwrap();
        assert!(live.live() && live.paused && live.muted);
        assert_eq!(live.level(), 0.);
        let unknown = Video::parse("0.00 nan 0.00 1 1.000 0").unwrap();
        assert_eq!(unknown.remaining(), "--:--");
        assert_eq!(Video::parse("1 2 3"), None);
    }

    #[test]
    fn the_page_keeps_one_size_at_the_video_proportions() {
        assert_eq!(base(16. / 9.), NSSize::new(1280., 720.));
        assert_eq!(base(9. / 16.), NSSize::new(720., 1280.));
        assert_eq!(base(4. / 3.), NSSize::new(1280., 960.));
        assert_eq!(base(f64::NAN), NSSize::new(1280., 720.));
    }

    #[test]
    fn the_clock_reads_as_players_do() {
        assert_eq!(clock(5.), "0:05");
        assert_eq!(clock(750.4), "12:30");
        assert_eq!(clock(3723.), "1:02:03");
        assert_eq!(clock(f64::NAN), "--:--");
    }
}
