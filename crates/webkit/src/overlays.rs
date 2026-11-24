//! Windows above a Sail window's page. GPUI cannot draw over a `WKWebView`,
//! so whatever floats over the page is a window of its own, made a child of
//! Sail's window: it stays exactly above it, moves with it and never covers
//! other apps.
//!
//! The command bar is a GPUI window Sail attaches here;
//! the bubble with a link's address is a small native window that lets
//! clicks through.

#![allow(unused_unsafe)]

use std::cell::Cell;
use std::ffi::c_void;
use std::ptr::NonNull;

use objc2::rc::Retained;
use objc2::{MainThreadMarker, MainThreadOnly};
use objc2_app_kit::{
    NSBackingStoreType, NSBox, NSBoxType, NSColor, NSFont, NSImage, NSImageScaling, NSImageView, NSLineBreakMode, NSPanel,
    NSTextField, NSTitlePosition, NSView, NSWindow, NSWindowButton, NSWindowCollectionBehavior,
    NSWindowOrderingMode, NSWindowStyleMask, NSWindowTitleVisibility,
};
use objc2_foundation::{NSData, NSPoint, NSRect, NSSize, NSString};

/// The bubble's height, and the space around its text.
const BUBBLE_HEIGHT: f64 = 24.;
const BUBBLE_PADDING: f64 = 9.;
/// How far the bubble sits from the page's corner.
const BUBBLE_INSET: f64 = 6.;

fn window_of(view: NonNull<c_void>) -> Option<Retained<NSWindow>> {
    // SAFETY: Sail passes live NSViews: its windows' own views.
    let view = unsafe { view.cast::<NSView>().as_ref() };
    unsafe { view.window() }
}

/// Makes the window of `child`, one GPUI opened for an overlay, float over
/// the window of `parent`: no title, no traffic lights, no shadow, the
/// parent's level, and tied to it. GPUI opens it as a pop-up, which would
/// otherwise stay above every app and follow the user to other desktops.
/// The window keeps the frame GPUI gave it, a title bar its content runs
/// under, so GPUI's own setup of the window holds.
///
/// With `focus` it takes the keyboard, and its GPUI view gets the keys.
pub fn attach_overlay(parent: NonNull<c_void>, child: NonNull<c_void>, focus: bool) {
    let child_view = child;
    let (Some(parent), Some(child)) = (window_of(parent), window_of(child)) else {
        return;
    };
    unsafe {
        child.setTitleVisibility(NSWindowTitleVisibility::Hidden);
        child.setTitlebarAppearsTransparent(true);
        for button in [
            NSWindowButton::CloseButton,
            NSWindowButton::MiniaturizeButton,
            NSWindowButton::ZoomButton,
        ] {
            if let Some(button) = child.standardWindowButton(button) {
                button.setHidden(true);
            }
        }
        child.setLevel(parent.level());
        child.setCollectionBehavior(NSWindowCollectionBehavior::FullScreenAuxiliary);
        child.setHasShadow(false);
        parent.addChildWindow_ordered(&child, NSWindowOrderingMode::Above);
        if focus {
            child.makeKeyWindow();
            // SAFETY: Sail passes the overlay's live GPUI view.
            let view = child_view.cast::<NSView>().as_ref();
            child.makeFirstResponder(Some(view));
        }
    }
}

/// Gives the window of `host` the keyboard again, after an overlay closed.
pub fn make_key(host: NonNull<c_void>) {
    if let Some(window) = window_of(host) {
        window.makeKeyWindow();
    }
}

/// A rectangle given from the window's top left corner, in screen
/// coordinates, which start at the bottom left.
fn screen_rect(window: &NSWindow, [x, y, width, height]: [f64; 4]) -> NSRect {
    let frame = window.frame();
    NSRect::new(
        NSPoint::new(frame.origin.x + x, frame.origin.y + frame.size.height - y - height),
        NSSize::new(width, height),
    )
}

/// The address of the link under the pointer, at the bottom left of the
/// page, as Safari shows it. It never takes a click.
pub struct StatusBubble {
    host: Retained<NSView>,
    panel: Retained<NSPanel>,
    label: Retained<NSTextField>,
    shown: Cell<bool>,
}

impl StatusBubble {
    /// A hidden bubble for the window of `host`.
    pub fn new(host: NonNull<c_void>) -> Option<Self> {
        let mtm = MainThreadMarker::new()?;
        // SAFETY: Sail passes its window's live NSView.
        let host = unsafe { Retained::retain(host.as_ptr().cast::<NSView>()) }?;
        unsafe {
            let rect = NSRect::new(NSPoint::ZERO, NSSize::new(200., BUBBLE_HEIGHT));
            let panel = NSPanel::initWithContentRect_styleMask_backing_defer(
                NSPanel::alloc(mtm),
                rect,
                NSWindowStyleMask::Borderless | NSWindowStyleMask::NonactivatingPanel,
                NSBackingStoreType::Buffered,
                false,
            );
            panel.setReleasedWhenClosed(false);
            panel.setOpaque(false);
            panel.setBackgroundColor(Some(&NSColor::clearColor()));
            panel.setHasShadow(true);
            panel.setIgnoresMouseEvents(true);
            panel.setCollectionBehavior(NSWindowCollectionBehavior::FullScreenAuxiliary);

            let card = NSBox::new(mtm);
            card.setBoxType(NSBoxType::Custom);
            card.setTitlePosition(NSTitlePosition::NoTitle);
            card.setContentViewMargins(NSSize::ZERO);
            card.setCornerRadius(7.);
            card.setBorderWidth(1.);
            card.setBorderColor(&NSColor::colorWithSRGBRed_green_blue_alpha(1., 1., 1., 0.08));
            // Sail's floating panels: #16223B.
            card.setFillColor(&NSColor::colorWithSRGBRed_green_blue_alpha(
                0x16 as f64 / 255.,
                0x22 as f64 / 255.,
                0x3B as f64 / 255.,
                0.97,
            ));
            panel.setContentView(Some(&card));

            let label = NSTextField::labelWithString(&NSString::from_str(""), mtm);
            label.setFont(Some(&NSFont::systemFontOfSize(11.5)));
            label.setTextColor(Some(&NSColor::colorWithSRGBRed_green_blue_alpha(
                0.86, 0.89, 0.95, 1.,
            )));
            label.setLineBreakMode(NSLineBreakMode::ByTruncatingMiddle);
            card.addSubview(&label);

            Some(Self {
                host,
                panel,
                label,
                shown: Cell::new(false),
            })
        }
    }

    /// Shows `text` at the bottom left of the page, whose panel is at `page`
    /// (x, y, width, height from the window's top left corner).
    pub fn show(&self, text: &str, page: [f64; 4]) {
        let Some(window) = (unsafe { self.host.window() }) else {
            return;
        };
        let [page_x, page_y, page_width, page_height] = page;
        unsafe {
            self.label.setStringValue(&NSString::from_str(text));
            self.label.sizeToFit();
            let label_size = self.label.frame().size;
            let width = (label_size.width + 2. * BUBBLE_PADDING)
                .min((page_width * 0.6).max(160.))
                .ceil();
            self.label.setFrame(NSRect::new(
                NSPoint::new(BUBBLE_PADDING, ((BUBBLE_HEIGHT - label_size.height) / 2.).floor()),
                NSSize::new(width - 2. * BUBBLE_PADDING, label_size.height),
            ));
            let rect = [
                page_x + BUBBLE_INSET,
                page_y + page_height - BUBBLE_HEIGHT - BUBBLE_INSET,
                width,
                BUBBLE_HEIGHT,
            ];
            self.panel.setFrame_display(screen_rect(&window, rect), true);
            if !self.shown.replace(true) {
                window.addChildWindow_ordered(&self.panel, NSWindowOrderingMode::Above);
            }
        }
    }

    pub fn hide(&self) {
        if !self.shown.replace(false) {
            return;
        }
        unsafe {
            if let Some(window) = self.host.window() {
                window.removeChildWindow(&self.panel);
            }
            self.panel.orderOut(None);
        }
    }
}

impl Drop for StatusBubble {
    fn drop(&mut self) {
        self.hide();
        unsafe { self.panel.close() };
    }
}

/// The preview of a tab, beside the sidebar while the pointer rests on it:
/// a picture of its page, when Sail has one, and its title.
pub struct TabPreview {
    host: Retained<NSView>,
    panel: Retained<NSPanel>,
    picture: Retained<NSImageView>,
    title: Retained<NSTextField>,
    shown: Cell<bool>,
}

/// The preview's width, and the picture's height.
const PREVIEW_WIDTH: f64 = 280.;
const PICTURE_HEIGHT: f64 = 168.;

impl TabPreview {
    pub fn new(host: NonNull<c_void>) -> Option<Self> {
        let mtm = MainThreadMarker::new()?;
        // SAFETY: Sail passes its window's live NSView.
        let host = unsafe { Retained::retain(host.as_ptr().cast::<NSView>()) }?;
        unsafe {
            let rect = NSRect::new(NSPoint::ZERO, NSSize::new(PREVIEW_WIDTH, PICTURE_HEIGHT + 40.));
            let panel = NSPanel::initWithContentRect_styleMask_backing_defer(
                NSPanel::alloc(mtm),
                rect,
                NSWindowStyleMask::Borderless | NSWindowStyleMask::NonactivatingPanel,
                NSBackingStoreType::Buffered,
                false,
            );
            panel.setReleasedWhenClosed(false);
            panel.setOpaque(false);
            panel.setBackgroundColor(Some(&NSColor::clearColor()));
            panel.setHasShadow(true);
            panel.setIgnoresMouseEvents(true);
            panel.setCollectionBehavior(NSWindowCollectionBehavior::FullScreenAuxiliary);
            let card = NSBox::new(mtm);
            card.setBoxType(NSBoxType::Custom);
            card.setTitlePosition(NSTitlePosition::NoTitle);
            card.setContentViewMargins(NSSize::ZERO);
            card.setCornerRadius(12.);
            card.setBorderWidth(1.);
            card.setBorderColor(&NSColor::colorWithSRGBRed_green_blue_alpha(1., 1., 1., 0.08));
            card.setFillColor(&NSColor::colorWithSRGBRed_green_blue_alpha(
                0x16 as f64 / 255.,
                0x22 as f64 / 255.,
                0x3B as f64 / 255.,
                0.98,
            ));
            panel.setContentView(Some(&card));
            let picture = NSImageView::new(mtm);
            picture.setImageScaling(NSImageScaling::ScaleProportionallyUpOrDown);
            picture.setWantsLayer(true);
            card.addSubview(&picture);
            let title = NSTextField::labelWithString(&NSString::from_str(""), mtm);
            title.setFont(Some(&NSFont::systemFontOfSize(12.)));
            title.setTextColor(Some(&NSColor::colorWithSRGBRed_green_blue_alpha(0.9, 0.92, 0.96, 1.)));
            title.setLineBreakMode(NSLineBreakMode::ByTruncatingTail);
            card.addSubview(&title);
            Some(Self { host, panel, picture, title, shown: Cell::new(false) })
        }
    }

    /// Shows the preview with its top left at `x, y` from the window's top
    /// left; without a picture only the title shows.
    pub fn show(&self, title: &str, png: Option<&[u8]>, x: f64, y: f64) {
        let Some(window) = (unsafe { self.host.window() }) else { return };
        let image = png.and_then(|png| NSImage::initWithData(objc2::AnyThread::alloc(), &NSData::with_bytes(png)));
        let picture_height = if image.is_some() { PICTURE_HEIGHT } else { 0. };
        let height = picture_height + 34.;
        unsafe {
            self.picture.setImage(image.as_deref());
            self.picture.setHidden(image.is_none());
            self.picture.setFrame(NSRect::new(
                NSPoint::new(8., 30.),
                NSSize::new(PREVIEW_WIDTH - 16., (picture_height - 8.).max(0.)),
            ));
            self.title.setStringValue(&NSString::from_str(title));
            self.title.setFrame(NSRect::new(NSPoint::new(12., 9.), NSSize::new(PREVIEW_WIDTH - 24., 16.)));
            self.panel.setFrame_display(screen_rect(&window, [x, y, PREVIEW_WIDTH, height]), true);
            if !self.shown.replace(true) {
                self.panel.setAlphaValue(0.);
                window.addChildWindow_ordered(&self.panel, NSWindowOrderingMode::Above);
                // Fades in, as the system's own previews do.
                let animator: Retained<NSPanel> = objc2::msg_send![&*self.panel, animator];
                animator.setAlphaValue(1.);
            }
        }
    }

    pub fn hide(&self) {
        if !self.shown.replace(false) {
            return;
        }
        unsafe {
            if let Some(window) = self.host.window() {
                window.removeChildWindow(&self.panel);
            }
            self.panel.orderOut(None);
        }
    }
}

impl Drop for TabPreview {
    fn drop(&mut self) {
        self.hide();
    }
}
