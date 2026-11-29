//! The windows over the page: GPUI's own windows (the command bar, the
//! panels), owned by Sail's window so they stay over it and leave the
//! taskbar alone. The link's bubble and the tabs' preview, native on the
//! Mac, come with phase 5 of `docs/PIANO-WINDOWS.md`.

use std::ffi::c_void;
use std::ptr::NonNull;

use windows::Win32::UI::Input::KeyboardAndMouse::SetFocus;
use windows::Win32::UI::WindowsAndMessaging::{GWLP_HWNDPARENT, SetForegroundWindow, SetWindowLongPtrW};

/// No glass of the system under the overlays yet: their cards paint
/// themselves almost opaque.
pub const NATIVE_GLASS: bool = false;

/// Makes `child` (a GPUI window) belong to `parent`, Sail's window: it
/// stays over it and goes with it when it is minimized.
pub fn attach_overlay(parent: NonNull<c_void>, child: NonNull<c_void>, focus: bool) {
    let (parent, child) = (crate::hwnd(parent), crate::hwnd(child));
    // SAFETY: both are live windows of Sail's. GPUI has already given the
    // overlay the keyboard when it asked for it.
    unsafe {
        SetWindowLongPtrW(child, GWLP_HWNDPARENT, parent.0 as isize);
    }
    let _ = focus;
}

/// The frosted glass under an overlay's cards: Windows' own blur comes with
/// GPUI's window background, so nothing to add here yet.
pub fn frost(_host: NonNull<c_void>, _regions: &[([f64; 4], f64)], _dark: bool) {}

/// Gives an overlay the keyboard.
pub fn make_key(host: NonNull<c_void>) {
    let window = crate::hwnd(host);
    // SAFETY: a live window of Sail's.
    unsafe {
        let _ = SetForegroundWindow(window);
        let _ = SetFocus(Some(window));
    }
}

/// The address of the link under the pointer, at the bottom of the page.
pub struct StatusBubble;

impl StatusBubble {
    pub fn new(_host: NonNull<c_void>) -> Option<Self> {
        None
    }

    pub fn show(&self, _text: &str, _page: [f64; 4]) {}

    pub fn hide(&self) {}
}

/// A tab's picture beside the sidebar, under the pointer.
pub struct TabPreview;

impl TabPreview {
    pub fn new(_host: NonNull<c_void>) -> Option<Self> {
        None
    }

    pub fn show(&self, _title: &str, _png: Option<&[u8]>, _x: f64, _y: f64) {}

    pub fn hide(&self) {}
}
