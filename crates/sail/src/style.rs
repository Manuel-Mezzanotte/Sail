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

/// The colors a space can take, by name, as `#rrggbb`.
pub const SPACE_COLORS: &[(&str, &str)] = &[
    ("Blu", "#3B6DF0"),
    ("Viola", "#8B5CF6"),
    ("Rosa", "#EC4899"),
    ("Rosso", "#EF4444"),
    ("Arancio", "#F59E0B"),
    ("Verde", "#10B981"),
    ("Azzurro", "#06B6D4"),
    ("Grigio", "#94A3B8"),
];

/// The icons a space can take.
pub const SPACE_ICONS: &[&str] = &["🏠", "💼", "🎮", "🎵", "📚", "✈️", "🛒", "⭐", "🎬", "💡"];

/// A `#rrggbb` color as GPUI's.
pub fn hex(text: &str) -> Option<Rgba> {
    let value = u32::from_str_radix(text.trim_start_matches('#'), 16).ok()?;
    Some(color(value))
}

/// `base` with a share of `tint`, for a space's colored sidebar.
pub fn tinted(base: u32, tint: Rgba, share: f32) -> Rgba {
    let base = color(base);
    let mix = |a: f32, b: f32| a + (b - a) * share;
    Rgba { r: mix(base.r, tint.r), g: mix(base.g, tint.g), b: mix(base.b, tint.b), a: 1. }
}
/// The row with the traffic lights.
pub const TOP_ROW: f32 = 44.;

thread_local! {
    /// The light theme is on.
    static LIGHT: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// The sky theme is on: the dark one, tinted light blue.
    static SKY: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// The window is glass (see `Settings::glass`).
    static GLASS: std::cell::Cell<bool> = const { std::cell::Cell::new(true) };
}

pub fn set_glass(glass: bool) {
    GLASS.with(|cell| cell.set(glass));
}

pub fn is_glass() -> bool {
    GLASS.with(std::cell::Cell::get)
}

/// How much of the window's own color covers the blurred desktop, at the
/// top and the bottom of the window: enough to keep the text readable,
/// little enough to see the light through.
pub fn glass_cover() -> (f32, f32) {
    if is_light() {
        (0.55, 0.68)
    } else if is_sky() {
        (0.58, 0.74)
    } else {
        (0.62, 0.80)
    }
}

/// How the window's background is drawn: glass, or the plain color.
pub fn window_background() -> gpui::WindowBackgroundAppearance {
    if is_glass() {
        gpui::WindowBackgroundAppearance::Blurred
    } else {
        gpui::WindowBackgroundAppearance::Opaque
    }
}

/// Switches Sail's colors between the dark theme and the light one.
pub fn set_light(light: bool) {
    LIGHT.with(|cell| cell.set(light));
}

pub fn is_light() -> bool {
    LIGHT.with(std::cell::Cell::get)
}

/// Switches the sky theme on or off; it only changes the dark theme.
pub fn set_sky(sky: bool) {
    SKY.with(|cell| cell.set(sky));
}

pub fn is_sky() -> bool {
    !is_light() && SKY.with(std::cell::Cell::get)
}

pub fn color(hex: u32) -> Rgba {
    if is_light() {
        // The light theme's own shades for the window's surfaces.
        let light = match hex {
            DESK_TOP => 0xEEF1F6,
            DESK_BOTTOM => 0xE2E6EE,
            PANEL | POPOVER => 0xFFFFFF,
            other => other,
        };
        return rgb(light);
    }
    if is_sky() {
        // The sky's blues, the day's on top and the evening's below.
        let sky = match hex {
            DESK_TOP => 0x2C64A6,
            DESK_BOTTOM => 0x173F73,
            PANEL => 0x0F2A4D,
            POPOVER => 0x1D4373,
            other => other,
        };
        return rgb(sky);
    }
    rgb(hex)
}

pub fn text() -> Hsla {
    if is_light() { hsla(220. / 360., 0.30, 0.13, 1.) } else { hsla(220. / 360., 0.30, 0.93, 1.) }
}

pub fn muted() -> Hsla {
    if is_light() { hsla(220. / 360., 0.12, 0.38, 1.) } else { hsla(220. / 360., 0.14, 0.62, 1.) }
}

pub fn faint() -> Hsla {
    if is_light() { hsla(220. / 360., 0.12, 0.38, 0.4) } else { hsla(220. / 360., 0.14, 0.62, 0.35) }
}

/// A sleeping tab's name: readable, but quieter than the others.
pub fn faint_text() -> Hsla {
    if is_light() { hsla(220. / 360., 0.12, 0.38, 0.65) } else { hsla(220. / 360., 0.14, 0.62, 0.6) }
}

pub fn danger() -> Hsla {
    hsla(2. / 360., 0.80, 0.68, 1.)
}

pub fn accent() -> Hsla {
    hsla(212. / 360., 0.95, 0.68, 1.)
}

/// A veil over the background, light on the dark theme and dark on the
/// light one: `strength` from 0 to 1.
pub fn veil(strength: f32) -> Hsla {
    if is_light() { hsla(220. / 360., 0.3, 0.2, strength * 0.75) } else { hsla(0., 0., 1., strength) }
}
