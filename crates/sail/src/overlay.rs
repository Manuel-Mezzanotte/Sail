//! Windows over a browser window's page, such as the command bar.
//! GPUI cannot draw above a page, so each is a transparent GPUI window of
//! its own, attached to the browser window as a child (see
//! `platform::overlays`): it moves with it and never covers other apps.

use std::ffi::c_void;
use std::ptr::NonNull;

use gpui::{
    AnyWindowHandle, App, AppContext, Bounds, Entity, Pixels, Render, Styled, Window,
    WindowBackgroundAppearance, WindowBounds, WindowKind, WindowOptions,
};
use gpui_component::Root;
use raw_window_handle::HasWindowHandle;

/// A window's own native view (`NSView` on the Mac, `HWND` on Windows),
/// which holds the pages and owns the sheets and overlays.
pub fn host(window: &Window) -> Option<NonNull<c_void>> {
    platform::host_of(HasWindowHandle::window_handle(window).ok()?.as_raw())
}

/// An open overlay's window.
#[derive(Clone, Copy)]
pub struct Overlay {
    pub handle: AnyWindowHandle,
}

impl Overlay {
    pub fn close(self, cx: &mut App) {
        let _ = self.handle.update(cx, |_, window, _| window.remove_window());
    }

    pub fn is_active(self, cx: &mut App) -> bool {
        self.handle
            .update(cx, |_, window, _| window.is_window_active())
            .unwrap_or(false)
    }
}

/// Opens `view` in a window over `parent` at `rect`, given from the parent
/// window's top left corner. With `focus` it takes the keyboard.
pub fn open<V: Render + 'static>(
    parent: &Window,
    parent_host: NonNull<c_void>,
    rect: Bounds<Pixels>,
    focus: bool,
    cx: &mut App,
    build: impl FnOnce(&mut Window, &mut App) -> Entity<V> + 'static,
) -> Option<Overlay> {
    open_over(parent, parent_host, rect, focus, crate::style::is_glass(), cx, build)
}

/// Like `open`; `frosted` blurs what is under the whole window, which only
/// suits an overlay covering the page: a small panel draws its own card on
/// a clear window.
pub fn open_over<V: Render + 'static>(
    parent: &Window,
    parent_host: NonNull<c_void>,
    rect: Bounds<Pixels>,
    focus: bool,
    frosted: bool,
    cx: &mut App,
    build: impl FnOnce(&mut Window, &mut App) -> Entity<V> + 'static,
) -> Option<Overlay> {
    let bounds = Bounds {
        origin: parent.bounds().origin + rect.origin,
        size: rect.size,
    };
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        titlebar: None,
        focus,
        show: true,
        kind: WindowKind::PopUp,
        // On the browser window's screen: GPUI places a new window on the
        // main screen unless told, and the bounds are of its own screen.
        display_id: parent.display(cx).map(|display| display.id()),
        is_movable: false,
        is_resizable: false,
        is_minimizable: false,
        // With glass the page under an overlay is frosted by macOS.
        window_background: if frosted {
            WindowBackgroundAppearance::Blurred
        } else {
            WindowBackgroundAppearance::Transparent
        },
        ..Default::default()
    };
    let handle = cx
        .open_window(options, |window, cx| {
            let view = build(window, cx);
            // The theme paints the window's background; an overlay has
            // none, so the page shows through.
            cx.new(|cx| Root::new(view, window, cx).bg(gpui::transparent_black()))
        })
        .map_err(|error| eprintln!("sail: the overlay did not open: {error:#}"))
        .ok()?;
    let host = handle
        .update(cx, |_, window, _| host(window))
        .map_err(|error| eprintln!("sail: the overlay has no native window: {error:#}"))
        .ok()
        .flatten()?;
    platform::overlays::attach_overlay(parent_host, host, focus);
    Some(Overlay {
        handle: handle.into(),
    })
}

/// macOS's frosted glass under these cards of an overlay window (their
/// bounds in the window and corner radius), dark or light as Sail's
/// theme: see `platform::overlays::frost`.
pub fn frost(window: &Window, cards: &[(Bounds<Pixels>, f32)]) {
    let Some(host) = host(window) else { return };
    let regions: Vec<([f64; 4], f64)> = cards
        .iter()
        .map(|(bounds, radius)| {
            let number = |value: Pixels| f64::from(f32::from(value));
            ([number(bounds.origin.x), number(bounds.origin.y), number(bounds.size.width), number(bounds.size.height)], f64::from(*radius))
        })
        .collect();
    platform::overlays::frost(host, &regions, !crate::style::is_light());
}
