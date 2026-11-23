//! Sail's colors and sizes: the midnight blue of the old Sail, a continuous
//! background with a gentle shade, and the page as a rounded panel.

use gpui::{Hsla, Rgba, hsla, rgb};

/// The window's background, top and bottom of its shade.
pub const DESK_TOP: u32 = 0x0F1B33;
pub const DESK_BOTTOM: u32 = 0x070B14;
/// Behind a page that has not loaded anything.
pub const PANEL: u32 = 0x0B1426;
/// Panels floating over the sidebar.
pub const POPOVER: u32 = 0x16223B;

pub const SIDEBAR_WIDTH: f32 = 248.;
/// Space around the page panel.
pub const GAP: f32 = 8.;
/// The row with the traffic lights.
pub const TOP_ROW: f32 = 44.;

pub fn color(hex: u32) -> Rgba {
    rgb(hex)
}

pub fn text() -> Hsla {
    hsla(220. / 360., 0.30, 0.93, 1.)
}

pub fn muted() -> Hsla {
    hsla(220. / 360., 0.14, 0.62, 1.)
}

pub fn faint() -> Hsla {
    hsla(220. / 360., 0.14, 0.62, 0.35)
}

/// A sleeping tab's name: readable, but quieter than the others.
pub fn faint_text() -> Hsla {
    hsla(220. / 360., 0.14, 0.62, 0.6)
}

pub fn danger() -> Hsla {
    hsla(2. / 360., 0.80, 0.68, 1.)
}

pub fn accent() -> Hsla {
    hsla(212. / 360., 0.95, 0.68, 1.)
}

/// A light veil over the background: `strength` from 0 to 1.
pub fn veil(strength: f32) -> Hsla {
    hsla(0., 0., 1., strength)
}
