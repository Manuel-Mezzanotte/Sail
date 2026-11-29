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

/// On Windows, the strip above the page with the window's buttons.
pub const CAPTION: f32 = 32.;

/// Where the row of Sail's buttons starts, from the window's left edge:
/// after the traffic lights on the Mac (they end at 77 points), at the
/// edge on Windows, whose buttons are at the right.
pub fn lead() -> f32 {
    if platform::system::WINDOW_CONTROLS_ON_LEFT { 86. } else { 10. }
}

/// The tint of a card laid over the system's glass, at `alpha`: where the
/// system lays no glass under the overlays (Windows, for now), the card is
/// almost opaque, or the page would show through.
pub fn glass_tint(alpha: f32) -> Rgba {
    color(POPOVER).opacity(if platform::overlays::NATIVE_GLASS { alpha } else { 0.99 })
}

/// Whether Sail draws the window's buttons itself (on Windows).
pub fn draws_window_controls() -> bool {
    !platform::system::WINDOW_CONTROLS_ON_LEFT
}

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
    /// More colors down the shade: hue and strength.
    pub more: [Option<(f32, f32)>; 2],
}

/// 0 below `from`, 1 above `to`, smooth between.
fn smooth(from: f32, to: f32, value: f32) -> f32 {
    let t = ((value - from) / (to - from)).clamp(0., 1.);
    t * t * (3. - 2. * t)
}

fn mix(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

impl Custom {
    /// Dark words on it: from one half up. Only the words change there;
    /// the colors go from night to day without a jump.
    pub fn light(self) -> bool {
        self.lightness >= 0.5
    }

    /// How far it is towards a light theme, smoothly.
    fn day(self) -> f32 {
        smooth(0.15, 0.9, self.lightness)
    }

    /// The shade's colors from the top: one, two or three.
    fn stops(self) -> Vec<(f32, f32)> {
        std::iter::once((self.hue, self.saturation)).chain(self.more.into_iter().flatten()).collect()
    }

    /// The lightness at the bottom of the shade.
    fn bottom_lightness(self) -> f32 {
        let lightness = self.lightness.clamp(0.02, 0.98);
        let drop = self.gradient.clamp(0., 1.) * (0.62 * lightness).min(0.22);
        (lightness - drop).max(0.015)
    }

    fn hsl(hue: f32, saturation: f32, lightness: f32) -> Rgba {
        hsla(hue.rem_euclid(360.) / 360., saturation.clamp(0., 1.), lightness.clamp(0., 1.), 1.).into()
    }

    /// The window's surfaces in this theme.
    pub fn surface(self, hex: u32) -> Option<Rgba> {
        let lightness = self.lightness.clamp(0.02, 0.98);
        let day = self.day();
        let stops = self.stops();
        let (hue, saturation) = stops[0];
        let (last_hue, last_saturation) = *stops.last().unwrap_or(&stops[0]);
        Some(match hex {
            DESK_TOP => Self::hsl(hue, saturation, lightness),
            DESK_BOTTOM => Self::hsl(last_hue, last_saturation, self.bottom_lightness()),
            PANEL => Self::hsl(hue, mix(saturation, saturation * 0.25, day), mix((lightness * 0.78).max(0.03), 0.985, day)),
            POPOVER => Self::hsl(hue, mix(saturation * 0.9, saturation * 0.2, day), mix((lightness + 0.05).min(0.45), 1., day)),
            _ => return None,
        })
    }

    /// With three colors, the one in the middle of the shade.
    pub fn middle(self) -> Option<Rgba> {
        let stops = self.stops();
        let (hue, saturation) = *stops.get(1).filter(|_| stops.len() == 3)?;
        Some(Self::hsl(hue, saturation, (self.lightness.clamp(0.02, 0.98) + self.bottom_lightness()) / 2.))
    }
}

/// The middle of the window's shade, when the author's theme has three colors.
pub fn desk_middle() -> Option<Rgba> {
    custom()?.middle()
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
        (0.48, 0.62)
    } else if is_sky() {
        (0.50, 0.68)
    } else {
        (0.54, 0.74)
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
        Some(custom) => hsla(custom.hue.rem_euclid(360.) / 360., mix(0.9, 0.85, custom.day()), mix(0.68, 0.48, custom.day()), 1.),
        None => hsla(212. / 360., 0.95, 0.68, 1.),
    }
}

/// A card raised over a panel, as the composer of the activities: nearly
/// white on the light themes, a lighter glass on the dark ones.
pub fn card() -> Hsla {
    if is_light() {
        let mut card: Hsla = color(PANEL).into();
        card.a = 0.86;
        card
    } else {
        veil(0.07)
    }
}

/// The thread of light along a card's edge.
pub fn card_edge() -> Hsla {
    veil(if is_light() { 0.07 } else { 0.10 })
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
        let midnight = Custom { hue: 221., saturation: 0.55, lightness: 0.13, gradient: 0.88, more: [None, None] };
        let top = midnight.surface(DESK_TOP).expect("a surface");
        let wanted = rgb(DESK_TOP);
        assert!((top.r - wanted.r).abs() < 0.03 && (top.g - wanted.g).abs() < 0.03 && (top.b - wanted.b).abs() < 0.03);
        let bottom = midnight.surface(DESK_BOTTOM).expect("a surface");
        assert!(bottom.b < top.b);
        // From one half up it is light, with a white panel.
        let sand = Custom { hue: 38., saturation: 0.35, lightness: 0.9, gradient: 0.5, more: [None, None] };
        assert!(sand.light());
        assert!(sand.surface(PANEL).expect("a surface").r > 0.95);
        assert!(midnight.surface(0x123456).is_none());
        // No jump at one half: only the words change.
        let below = Custom { lightness: 0.49, ..midnight }.surface(PANEL).expect("a surface");
        let above = Custom { lightness: 0.51, ..midnight }.surface(PANEL).expect("a surface");
        assert!((below.r - above.r).abs() < 0.05 && (below.g - above.g).abs() < 0.05);
        // Three colors: a middle one.
        let three = Custom { more: [Some((300., 0.5)), Some((20., 0.6))], ..midnight };
        assert!(three.middle().is_some());
        assert!(midnight.middle().is_none());
    }
}
