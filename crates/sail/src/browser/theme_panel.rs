//! The new tab's palette: Sail's themes and some ready to choose, and the
//! author's own, made with a color, how strong and how light it is, how
//! much the window's shade goes down and towards which color. The whole
//! window follows the sliders as they move; the theme is kept when they
//! are let go.

use gpui::{
    AnyElement, Context, Entity, InteractiveElement, IntoElement, MouseButton, ParentElement, SharedString, StatefulInteractiveElement,
    Styled, Subscription, Window, div, hsla, linear_color_stop, linear_gradient, prelude::*, px,
};
use gpui_component::slider::{Slider, SliderEvent, SliderState};

use super::Browser;
use crate::settings::{self, CustomTheme};
use crate::style;
use crate::widgets::sized_icon;

/// A theme ready to choose: one of Sail's, by its name in the settings, or
/// one made like the author's.
#[derive(Clone, Copy)]
enum Ready {
    Sail(&'static str),
    Made(CustomTheme),
}

const fn made(hue: f32, saturation: f32, lightness: f32, gradient: f32, shift: f32) -> Ready {
    Ready::Made(CustomTheme { hue, saturation, lightness, gradient, shift })
}

const READY: [(&str, Ready); 13] = [
    ("Mezzanotte", Ready::Sail("dark")),
    ("Cielo", Ready::Sail("sky")),
    ("Chiaro", Ready::Sail("light")),
    ("Viola", made(265., 0.45, 0.14, 0.85, 20.)),
    ("Foresta", made(150., 0.35, 0.12, 0.85, 20.)),
    ("Bordeaux", made(345., 0.45, 0.13, 0.85, -10.)),
    ("Grafite", made(220., 0.06, 0.14, 0.7, 0.)),
    ("Oceano", made(195., 0.60, 0.16, 0.85, 25.)),
    ("Tramonto", made(20., 0.55, 0.16, 0.9, -40.)),
    ("Aurora", made(170., 0.50, 0.14, 0.9, 110.)),
    ("Sabbia", made(38., 0.35, 0.90, 0.5, 0.)),
    ("Menta", made(155., 0.30, 0.90, 0.5, 20.)),
    ("Lavanda", made(260., 0.35, 0.90, 0.5, 20.)),
];

/// Sail's themes as the sliders would make them, to start from.
fn as_made(theme: &str, custom: CustomTheme) -> CustomTheme {
    match theme {
        "custom" => custom,
        "sky" => CustomTheme { hue: 212., saturation: 0.58, lightness: 0.41, gradient: 0.49, shift: 2. },
        "light" => CustomTheme { hue: 218., saturation: 0.30, lightness: 0.95, gradient: 0.2, shift: 0. },
        "system" if style::is_light() => CustomTheme { hue: 218., saturation: 0.30, lightness: 0.95, gradient: 0.2, shift: 0. },
        _ => CustomTheme::default(),
    }
}

/// What a slider changes.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Knob {
    Hue,
    Saturation,
    Lightness,
    Gradient,
    Shift,
}

impl Knob {
    const ALL: [Knob; 5] = [Knob::Hue, Knob::Saturation, Knob::Lightness, Knob::Gradient, Knob::Shift];

    fn label(self) -> &'static str {
        match self {
            Knob::Hue => "Colore",
            Knob::Saturation => "Intensità",
            Knob::Lightness => "Luminosità",
            Knob::Gradient => "Sfumatura",
            Knob::Shift => "Verso",
        }
    }

    /// Its range and step, as the slider shows it.
    fn range(self) -> (f32, f32, f32) {
        match self {
            Knob::Hue => (0., 360., 1.),
            Knob::Shift => (-180., 180., 1.),
            Knob::Lightness => (2., 98., 1.),
            _ => (0., 100., 1.),
        }
    }

    /// The theme's value as the slider shows it.
    fn read(self, theme: CustomTheme) -> f32 {
        match self {
            Knob::Hue => theme.hue,
            Knob::Saturation => theme.saturation * 100.,
            Knob::Lightness => theme.lightness * 100.,
            Knob::Gradient => theme.gradient * 100.,
            Knob::Shift => theme.shift,
        }
    }

    fn write(self, theme: &mut CustomTheme, value: f32) {
        match self {
            Knob::Hue => theme.hue = value,
            Knob::Saturation => theme.saturation = value / 100.,
            Knob::Lightness => theme.lightness = value / 100.,
            Knob::Gradient => theme.gradient = value / 100.,
            Knob::Shift => theme.shift = value,
        }
    }

    fn shown(self, value: f32) -> String {
        match self {
            Knob::Hue | Knob::Shift => format!("{value:.0}°"),
            _ => format!("{value:.0}%"),
        }
    }
}

pub struct ThemePanel {
    sliders: Vec<(Knob, Entity<SliderState>)>,
    _subscriptions: Vec<Subscription>,
}

impl Browser {
    /// The palette open, or closed.
    pub(super) fn toggle_theme_panel(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.theme_panel.take().is_some() {
            cx.notify();
            return;
        }
        let settings = cx.global::<settings::Settings>();
        let theme = as_made(&settings.theme, settings.custom_theme);
        let mut sliders = Vec::new();
        let mut subscriptions = Vec::new();
        for knob in Knob::ALL {
            let (min, max, step) = knob.range();
            let state = cx.new(|_| SliderState::new().min(min).max(max).step(step).default_value(knob.read(theme)));
            subscriptions.push(cx.subscribe_in(&state, window, move |this, _, event: &SliderEvent, _, cx| match event {
                SliderEvent::Change(value) => this.turn_knob(knob, value.end(), false, cx),
                SliderEvent::Release(value) => this.turn_knob(knob, value.end(), true, cx),
            }));
            sliders.push((knob, state));
        }
        self.theme_panel = Some(ThemePanel { sliders, _subscriptions: subscriptions });
        cx.notify();
    }

    /// A slider moved: the author's theme on, shown at once; kept when let go.
    fn turn_knob(&mut self, knob: Knob, value: f32, done: bool, cx: &mut Context<Self>) {
        let was_light = style::is_light();
        let change = |settings: &mut settings::Settings| {
            if settings.theme != "custom" {
                settings.custom_theme = as_made(&settings.theme, settings.custom_theme);
                settings.theme = "custom".into();
            }
            knob.write(&mut settings.custom_theme, value);
        };
        if done {
            settings::update(cx, change);
        } else {
            settings::preview(cx, change);
        }
        if done || style::is_light() != was_light {
            settings::apply_theme(cx);
        }
        cx.notify();
    }

    /// A ready theme chosen: the sliders go where it is.
    fn choose_ready(&mut self, ready: Ready, window: &mut Window, cx: &mut Context<Self>) {
        match ready {
            Ready::Sail(name) => settings::update(cx, |settings| settings.theme = name.to_string()),
            Ready::Made(theme) => settings::update(cx, |settings| {
                settings.theme = "custom".into();
                settings.custom_theme = theme;
            }),
        }
        settings::apply_theme(cx);
        let settings = cx.global::<settings::Settings>();
        let theme = as_made(&settings.theme, settings.custom_theme);
        if let Some(panel) = &self.theme_panel {
            for (knob, state) in panel.sliders.clone() {
                state.update(cx, |state, cx| state.set_value(knob.read(theme), window, cx));
            }
        }
        cx.notify();
    }

    /// For trials: a ready theme by its number.
    pub(super) fn debug_ready_theme(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        if let Some((_, ready)) = READY.get(index) {
            self.choose_ready(*ready, window, cx);
        }
    }

    /// For trials: a slider by its number, let go at a value.
    pub(super) fn debug_knob(&mut self, index: usize, value: f32, cx: &mut Context<Self>) {
        if let Some(knob) = Knob::ALL.get(index) {
            self.turn_knob(*knob, value, true, cx);
        }
    }

    /// The palette, at the top right of the new tab, over a veil that
    /// closes it.
    pub(super) fn render_theme_panel(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let panel = self.theme_panel.as_ref()?;
        let settings = cx.global::<settings::Settings>();
        let current = settings.theme.clone();
        let theme = as_made(&current, settings.custom_theme);
        let glass = settings.glass;
        let preview = theme.style();
        let swatch = |made: CustomTheme| {
            let made = made.style();
            (made.surface(style::DESK_TOP).unwrap_or_default(), made.surface(style::DESK_BOTTOM).unwrap_or_default())
        };
        let ready: Vec<AnyElement> = READY
            .iter()
            .enumerate()
            .map(|(index, (name, ready))| {
                let ready = *ready;
                let ((top, bottom), chosen) = match ready {
                    Ready::Sail(id) => (swatch(as_made(id, settings.custom_theme)), current == id),
                    Ready::Made(made) => (swatch(made), current == "custom" && settings.custom_theme == made),
                };
                div()
                    .id(("ready-theme", index))
                    .w(px(59.))
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap(px(4.))
                    .py(px(4.))
                    .rounded(px(8.))
                    .cursor_pointer()
                    .hover(|choice| choice.bg(style::veil(0.06)))
                    .on_click(cx.listener(move |this, _, window, cx| this.choose_ready(ready, window, cx)))
                    .child(
                        div()
                            .size(px(28.))
                            .rounded_full()
                            .bg(linear_gradient(180., linear_color_stop(top, 0.), linear_color_stop(bottom, 1.)))
                            .border_2()
                            .border_color(if chosen { style::accent() } else { style::veil(0.16) }),
                    )
                    .child(div().whitespace_nowrap().text_size(px(10.)).text_color(if chosen { style::text() } else { style::muted() }).child(*name))
                    .into_any_element()
            })
            .collect();
        let rows: Vec<AnyElement> = panel
            .sliders
            .iter()
            .map(|(knob, state)| {
                let value = state.read(cx).value().end();
                let hue_strip = (*knob == Knob::Hue).then(rainbow);
                let turn_strip = (*knob == Knob::Shift).then(|| {
                    let from = hsla(theme.hue.rem_euclid(360.) / 360., 0.7, 0.55, 1.);
                    let to = hsla((theme.hue + theme.shift).rem_euclid(360.) / 360., 0.7, 0.55, 1.);
                    div()
                        .h(px(4.))
                        .rounded_full()
                        .bg(linear_gradient(90., linear_color_stop(from, 0.), linear_color_stop(to, 1.)))
                        .into_any_element()
                });
                div()
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .child(div().w(px(74.)).flex_none().text_size(px(11.5)).text_color(style::muted()).child(knob.label()))
                    .child(div().flex_1().min_w_0().flex().flex_col().gap(px(3.)).children(hue_strip).children(turn_strip).child(Slider::new(state)))
                    .child(
                        div()
                            .w(px(40.))
                            .flex_none()
                            .flex()
                            .justify_end()
                            .text_size(px(11.))
                            .text_color(style::faint_text())
                            .child(SharedString::from(knob.shown(value))),
                    )
                    .into_any_element()
            })
            .collect();
        let top = preview.surface(style::DESK_TOP).unwrap_or_default();
        let bottom = preview.surface(style::DESK_BOTTOM).unwrap_or_default();
        Some(
            div()
                .absolute()
                .inset_0()
                .child(
                    // Around the palette: a click closes it.
                    div()
                        .id("theme-panel-veil")
                        .absolute()
                        .inset_0()
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|this, _, _, cx| {
                                this.theme_panel = None;
                                cx.notify();
                            }),
                        ),
                )
                .child(
                    div()
                        .id("theme-panel")
                        .absolute()
                        .top(px(54.))
                        .right(px(14.))
                        .w(px(330.))
                        .max_h(px(640.))
                        .overflow_y_scroll()
                        .p(px(14.))
                        .flex()
                        .flex_col()
                        .gap(px(12.))
                        .rounded(px(16.))
                        .bg(style::color(style::POPOVER))
                        .border_1()
                        .border_color(style::veil(0.12))
                        .shadow_lg()
                        .text_color(style::text())
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(10.))
                                .child(
                                    div()
                                        .size(px(34.))
                                        .flex_none()
                                        .rounded(px(10.))
                                        .bg(linear_gradient(180., linear_color_stop(top, 0.), linear_color_stop(bottom, 1.)))
                                        .border_1()
                                        .border_color(style::veil(0.16)),
                                )
                                .child(
                                    div()
                                        .flex_1()
                                        .flex()
                                        .flex_col()
                                        .child(div().text_size(px(14.)).font_weight(gpui::FontWeight::SEMIBOLD).child("Tema"))
                                        .child(div().text_size(px(11.)).text_color(style::faint_text()).child(if current == "custom" {
                                            "Il tuo: muovi i cursori"
                                        } else {
                                            "Scegline uno o muovi i cursori"
                                        })),
                                )
                                .child(
                                    div()
                                        .id("theme-panel-close")
                                        .size(px(24.))
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .rounded(px(7.))
                                        .cursor_pointer()
                                        .hover(|button| button.bg(style::veil(0.08)))
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.theme_panel = None;
                                            cx.notify();
                                        }))
                                        .child(sized_icon("icons/x.svg", style::muted(), 12.)),
                                ),
                        )
                        .child(div().flex().flex_wrap().children(ready))
                        .child(div().h(px(1.)).bg(style::veil(0.08)))
                        .child(div().flex().flex_col().gap(px(10.)).children(rows))
                        .child(div().h(px(1.)).bg(style::veil(0.08)))
                        .child(
                            div()
                                .id("theme-glass")
                                .flex()
                                .items_center()
                                .gap(px(10.))
                                .cursor_pointer()
                                .on_click(cx.listener(|_, _, _, cx| {
                                    settings::update(cx, |settings| settings.glass = !settings.glass);
                                    settings::apply_theme(cx);
                                }))
                                .child(div().flex_1().flex().flex_col().child(div().text_size(px(12.)).child("Vetro")).child(
                                    div().text_size(px(10.5)).text_color(style::faint_text()).child("La scrivania sfocata dietro la barra laterale"),
                                ))
                                .child(
                                    div()
                                        .w(px(34.))
                                        .h(px(20.))
                                        .p(px(2.))
                                        .flex()
                                        .when(glass, |switch| switch.justify_end())
                                        .rounded_full()
                                        .bg(if glass { style::accent() } else { style::veil(0.14) })
                                        .child(div().size(px(16.)).rounded_full().bg(gpui::white())),
                                ),
                        ),
                )
                .into_any_element(),
        )
    }
}

/// The colors around the wheel, as a strip over the color's slider.
fn rainbow() -> AnyElement {
    let stops: Vec<f32> = (0..=6).map(|step| step as f32 * 60.).collect();
    div()
        .h(px(4.))
        .flex()
        .rounded_full()
        .overflow_hidden()
        .children(stops.windows(2).map(|pair| {
            let from = hsla(pair[0] / 360., 0.85, 0.55, 1.);
            let to = hsla((pair[1] % 360.) / 360., 0.85, 0.55, 1.);
            div().flex_1().h_full().bg(linear_gradient(90., linear_color_stop(from, 0.), linear_color_stop(to, 1.)))
        }))
        .into_any_element()
}
