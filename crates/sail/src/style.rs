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
    /// The author's own theme is on.
    static CUSTOM: std::cell::Cell<Option<Custom>> = const { std::cell::Cell::new(None) };
}

/// A theme of the author's (see `settings::CustomTheme`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Custom {
    pub hue: f32,
    pub saturation: f32,
    pub lightness: f32,
    pub gradient: f32,
    /// The bottom's color: degrees from the top's, and its strength.
    pub shift: f32,
    pub saturation2: f32,
}

impl Custom {
    pub fn light(self) -> bool {
        self.lightness >= 0.5
    }

    /// The window's surfaces in this theme.
    pub fn surface(self, hex: u32) -> Option<Rgba> {
        let hue = self.hue.rem_euclid(360.) / 360.;
        let turned = (self.hue + self.shift).rem_euclid(360.) / 360.;
        let (saturation, lightness, gradient) = (self.saturation.clamp(0., 1.), self.lightness.clamp(0.02, 0.98), self.gradient.clamp(0., 1.));
        let saturation2 = self.saturation2.clamp(0., 1.);
        let light = self.light();
        let color = match hex {
            DESK_TOP => hsla(hue, saturation, lightness, 1.),
            DESK_BOTTOM if light => hsla(turned, saturation2, (lightness - gradient * 0.2).max(0.3), 1.),
            DESK_BOTTOM => hsla(turned, saturation2, lightness * (1. - gradient * 0.7), 1.),
            PANEL if light => hsla(hue, saturation * 0.25, 0.99, 1.),
            PANEL => hsla(hue, saturation, (lightness * 0.78).max(0.03), 1.),
            POPOVER if light => hsla(hue, saturation * 0.2, 1., 1.),
            POPOVER => hsla(hue, saturation * 0.9, (lightness + 0.05).min(0.45), 1.),
            _ => return None,
        };
        Some(color.into())
    }
}

pub fn set_custom(custom: Option<Custom>) {
    CUSTOM.with(|cell| cell.set(custom));
}

pub fn custom() -> Option<Custom> {
    CUSTOM.with(std::cell::Cell::get)
}

/// The hue of the words and the veils: the theme's own, or Sail's blue.
fn base_hue() -> f32 {
    custom().map(|custom| custom.hue.rem_euclid(360.)).unwrap_or(220.) / 360.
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
    if let Some(color) = custom().and_then(|custom| custom.surface(hex)) {
        return color;
    }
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
    let hue = base_hue();
    if is_light() { hsla(hue, 0.30, 0.13, 1.) } else { hsla(hue, 0.30, 0.93, 1.) }
}

pub fn muted() -> Hsla {
    let hue = base_hue();
    if is_light() { hsla(hue, 0.12, 0.38, 1.) } else { hsla(hue, 0.14, 0.62, 1.) }
}

pub fn faint() -> Hsla {
    let hue = base_hue();
    if is_light() { hsla(hue, 0.12, 0.38, 0.4) } else { hsla(hue, 0.14, 0.62, 0.35) }
}

/// A sleeping tab's name: readable, but quieter than the others.
pub fn faint_text() -> Hsla {
    let hue = base_hue();
    if is_light() { hsla(hue, 0.12, 0.38, 0.65) } else { hsla(hue, 0.14, 0.62, 0.6) }
}

pub fn danger() -> Hsla {
    hsla(2. / 360., 0.80, 0.68, 1.)
}

/// The color of what is chosen: Sail's blue, or the author's theme's own
/// color, always vivid enough to see.
pub fn accent() -> Hsla {
    match custom() {
        Some(custom) if custom.light() => hsla(custom.hue.rem_euclid(360.) / 360., 0.85, 0.48, 1.),
        Some(custom) => hsla(custom.hue.rem_euclid(360.) / 360., 0.90, 0.68, 1.),
        None => hsla(212. / 360., 0.95, 0.68, 1.),
    }
}

/// A veil over the background, light on the dark theme and dark on the
/// light one: `strength` from 0 to 1.
pub fn veil(strength: f32) -> Hsla {
    if is_light() { hsla(base_hue(), 0.3, 0.2, strength * 0.75) } else { hsla(0., 0., 1., strength) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn makes_the_authors_theme() {
        // Mezzanotte's numbers give back about its colors.
        let midnight = Custom { hue: 221., saturation: 0.55, lightness: 0.13, gradient: 0.88, shift: 0., saturation2: 0.5 };
        let top = midnight.surface(DESK_TOP).expect("a surface");
        let wanted = rgb(DESK_TOP);
        assert!((top.r - wanted.r).abs() < 0.03 && (top.g - wanted.g).abs() < 0.03 && (top.b - wanted.b).abs() < 0.03);
        let bottom = midnight.surface(DESK_BOTTOM).expect("a surface");
        assert!(bottom.b < top.b);
        // From one half up it is light, with a white panel.
        let sand = Custom { hue: 38., saturation: 0.35, lightness: 0.9, gradient: 0.5, shift: 0., saturation2: 0.35 };
        assert!(sand.light());
        assert!(sand.surface(PANEL).expect("a surface").r > 0.95);
        assert!(midnight.surface(0x123456).is_none());
    }
}
