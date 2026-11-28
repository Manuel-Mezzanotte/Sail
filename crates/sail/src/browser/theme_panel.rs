//! The new tab's palette, drawn as a color field: the theme's color is a
//! point dragged on the colors (across, the hue; down, from vivid to
//! grey), and with two colors the shade's bottom is a second point; under
//! it the light (from night to day) and the depth of the shade, each a
//! bar of its own colors; Sail's themes and some ready ones as round
//! samples. The whole window follows the hand; the theme is kept when it
//! lets go.

use std::cell::Cell;
use std::rc::Rc;

use gpui::{
    AnyElement, Bounds, Context, Hsla, InteractiveElement, IntoElement, MouseButton, MouseDownEvent, MouseMoveEvent, ParentElement,
    Pixels, Point, SharedString, StatefulInteractiveElement, Styled, Window, canvas, div, hsla, linear_color_stop, linear_gradient,
    prelude::*, px,
};

use super::Browser;
use crate::settings::{self, CustomTheme};
use crate::style;
use crate::widgets::sized_icon;

/// The panel's width and what is inside its margins.
const WIDTH: f32 = 312.;
const INNER: f32 = WIDTH - 2. * 18.;
const FIELD_HEIGHT: f32 = 168.;

/// A theme ready to choose: one of Sail's, by its name in the settings, or
/// one made like the author's.
#[derive(Clone, Copy)]
enum Ready {
    Sail(&'static str),
    Made(CustomTheme),
}

const fn made(hue: f32, saturation: f32, lightness: f32, gradient: f32, shift: f32, saturation2: f32) -> Ready {
    Ready::Made(CustomTheme { hue, saturation, lightness, gradient, shift, saturation2, two: shift != 0. })
}

const READY: [(&str, Ready); 14] = [
    ("Mezzanotte", Ready::Sail("dark")),
    ("Cielo", Ready::Sail("sky")),
    ("Chiaro", Ready::Sail("light")),
    ("Viola", made(265., 0.45, 0.14, 0.85, 25., 0.5)),
    ("Foresta", made(150., 0.35, 0.12, 0.85, 25., 0.4)),
    ("Bordeaux", made(345., 0.45, 0.13, 0.85, -15., 0.5)),
    ("Grafite", made(220., 0.06, 0.14, 0.7, 0., 0.06)),
    ("Oceano", made(195., 0.60, 0.16, 0.85, 25., 0.6)),
    ("Tramonto", made(20., 0.60, 0.17, 0.9, -45., 0.55)),
    ("Aurora", made(170., 0.50, 0.14, 0.9, 110., 0.5)),
    ("Ametista", made(285., 0.40, 0.18, 0.8, -60., 0.55)),
    ("Sabbia", made(38., 0.35, 0.90, 0.5, 0., 0.35)),
    ("Menta", made(155., 0.30, 0.90, 0.5, 30., 0.35)),
    ("Lavanda", made(260., 0.35, 0.90, 0.5, 40., 0.4)),
];

/// Sail's themes as the field would make them, to start from.
fn as_made(theme: &str, custom: CustomTheme) -> CustomTheme {
    let sky = CustomTheme { hue: 212., saturation: 0.58, lightness: 0.41, gradient: 0.49, shift: 2., saturation2: 0.67, two: true };
    let light = CustomTheme { hue: 218., saturation: 0.30, lightness: 0.95, gradient: 0.2, shift: 0., saturation2: 0.3, two: false };
    match theme {
        "custom" => custom,
        "sky" => sky,
        "light" => light,
        "system" if style::is_light() => light,
        _ => CustomTheme::default(),
    }
}

/// What the hand moves.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Grip {
    /// The color, or the shade's second color.
    Top,
    Bottom,
    Light,
    Depth,
}

#[derive(Default)]
pub struct ThemePanel {
    dragging: Option<Grip>,
    /// Where the field and the two bars are in the window, as last drawn.
    field: Rc<Cell<Bounds<Pixels>>>,
    light: Rc<Cell<Bounds<Pixels>>>,
    depth: Rc<Cell<Bounds<Pixels>>>,
    /// The ready theme under the pointer, named in the title.
    hovered: Option<usize>,
}

/// A share from 0 to 1 of where a point is across (or down) some bounds.
fn share(position: Point<Pixels>, bounds: Bounds<Pixels>) -> (f32, f32) {
    let across = (f32::from(position.x - bounds.origin.x) / f32::from(bounds.size.width).max(1.)).clamp(0., 1.);
    let down = (f32::from(position.y - bounds.origin.y) / f32::from(bounds.size.height).max(1.)).clamp(0., 1.);
    (across, down)
}

/// A color as the field shows it: the hue at that strength, at mid light.
fn vivid(hue: f32, saturation: f32) -> Hsla {
    hsla(hue.rem_euclid(360.) / 360., saturation.clamp(0., 1.), 0.55, 1.)
}

impl Browser {
    /// The palette open, or closed.
    pub(super) fn toggle_theme_panel(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        self.theme_panel = match self.theme_panel.take() {
            Some(_) => None,
            None => Some(ThemePanel::default()),
        };
        cx.notify();
    }

    fn theme_now(cx: &Context<Self>) -> CustomTheme {
        let settings = cx.global::<settings::Settings>();
        as_made(&settings.theme, settings.custom_theme)
    }

    /// The author's theme changed: shown at once, kept when `done`.
    fn change_theme(&mut self, change: impl FnOnce(&mut CustomTheme), done: bool, cx: &mut Context<Self>) {
        let was_light = style::is_light();
        let update = |settings: &mut settings::Settings| {
            if settings.theme != "custom" {
                settings.custom_theme = as_made(&settings.theme, settings.custom_theme);
                settings.theme = "custom".into();
            }
            change(&mut settings.custom_theme);
        };
        if done {
            settings::update(cx, update);
        } else {
            settings::preview(cx, update);
        }
        if done || style::is_light() != was_light {
            settings::apply_theme(cx);
        }
        cx.notify();
    }

    /// The hand on a grip, at a point of the window.
    fn grip_to(&mut self, grip: Grip, position: Point<Pixels>, done: bool, cx: &mut Context<Self>) {
        let Some(panel) = &self.theme_panel else { return };
        let bounds = match grip {
            Grip::Top | Grip::Bottom => panel.field.get(),
            Grip::Light => panel.light.get(),
            Grip::Depth => panel.depth.get(),
        };
        let (across, down) = share(position, bounds);
        self.change_theme(
            move |theme| match grip {
                Grip::Top => {
                    // The second color keeps its place on the field.
                    let bottom = (theme.hue + theme.shift).rem_euclid(360.);
                    theme.hue = across * 360.;
                    theme.saturation = 1. - down;
                    if theme.two {
                        theme.shift = (bottom - theme.hue + 540.).rem_euclid(360.) - 180.;
                    }
                }
                Grip::Bottom => {
                    theme.two = true;
                    theme.shift = (across * 360. - theme.hue + 540.).rem_euclid(360.) - 180.;
                    theme.saturation2 = 1. - down;
                }
                Grip::Light => theme.lightness = 0.02 + across * 0.96,
                Grip::Depth => theme.gradient = across,
            },
            done,
            cx,
        );
    }

    /// A press on the field: the nearer point comes there and follows.
    fn press_field(&mut self, position: Point<Pixels>, cx: &mut Context<Self>) {
        let Some(panel) = &self.theme_panel else { return };
        let bounds = panel.field.get();
        let theme = Self::theme_now(cx);
        let (across, down) = share(position, bounds);
        let grip = if theme.two {
            let top = (theme.hue / 360., 1. - theme.saturation);
            let bottom = ((theme.hue + theme.shift).rem_euclid(360.) / 360., 1. - theme.saturation2);
            let distance = |(x, y): (f32, f32)| (x - across).powi(2) + (y - down).powi(2);
            if distance(bottom) < distance(top) { Grip::Bottom } else { Grip::Top }
        } else {
            Grip::Top
        };
        self.press_grip(grip, position, cx);
    }

    fn press_grip(&mut self, grip: Grip, position: Point<Pixels>, cx: &mut Context<Self>) {
        if let Some(panel) = &mut self.theme_panel {
            panel.dragging = Some(grip);
        }
        self.grip_to(grip, position, false, cx);
    }

    /// The hand moves, or lets go.
    fn move_grip(&mut self, event: &MouseMoveEvent, cx: &mut Context<Self>) {
        let Some(grip) = self.theme_panel.as_ref().and_then(|panel| panel.dragging) else { return };
        if event.pressed_button == Some(MouseButton::Left) {
            self.grip_to(grip, event.position, false, cx);
        } else {
            self.let_go(event.position, cx);
        }
    }

    fn let_go(&mut self, position: Point<Pixels>, cx: &mut Context<Self>) {
        let Some(grip) = self.theme_panel.as_mut().and_then(|panel| panel.dragging.take()) else { return };
        self.grip_to(grip, position, true, cx);
    }

    /// A ready theme chosen.
    fn choose_ready(&mut self, ready: Ready, cx: &mut Context<Self>) {
        match ready {
            Ready::Sail(name) => settings::update(cx, |settings| settings.theme = name.to_string()),
            Ready::Made(theme) => settings::update(cx, |settings| {
                settings.theme = "custom".into();
                settings.custom_theme = theme;
            }),
        }
        settings::apply_theme(cx);
        cx.notify();
    }

    /// For trials: a ready theme by its number.
    pub(super) fn debug_ready_theme(&mut self, index: usize, _: &mut Window, cx: &mut Context<Self>) {
        if let Some((_, ready)) = READY.get(index) {
            self.choose_ready(*ready, cx);
        }
    }

    /// For trials: `0` the color's hue, `1` its strength, `2` the light,
    /// `3` the depth, `4` the second color's hue (degrees from the first),
    /// let go at a value.
    pub(super) fn debug_knob(&mut self, index: usize, value: f32, cx: &mut Context<Self>) {
        self.change_theme(
            |theme| match index {
                0 => theme.hue = value,
                1 => theme.saturation = value / 100.,
                2 => theme.lightness = value / 100.,
                3 => theme.gradient = value / 100.,
                _ => {
                    theme.two = true;
                    theme.shift = value;
                }
            },
            true,
            cx,
        );
    }

    /// The palette, at the top right of the new tab, over a veil that
    /// closes it.
    pub(super) fn render_theme_panel(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let panel = self.theme_panel.as_ref()?;
        let settings = cx.global::<settings::Settings>();
        let current = settings.theme.clone();
        let saved = settings.custom_theme;
        let glass = settings.glass;
        let theme = as_made(&current, saved);
        let made = theme.style();
        let light = made.light();
        let chosen = READY.iter().position(|(_, ready)| match ready {
            Ready::Sail(id) => current == *id,
            Ready::Made(made) => current == "custom" && saved == *made,
        });
        let title = match panel.hovered.or(chosen) {
            Some(index) => READY[index].0.to_string(),
            None => "Il tuo tema".into(),
        };

        // The ready themes, round samples of their shade.
        let samples: Vec<AnyElement> = READY
            .iter()
            .enumerate()
            .map(|(index, (_, ready))| {
                let ready = *ready;
                let sample = match ready {
                    Ready::Sail(id) => as_made(id, saved).style(),
                    Ready::Made(theme) => theme.style(),
                };
                let top: Hsla = sample.surface(style::DESK_TOP).unwrap_or_default().into();
                let bottom: Hsla = sample.surface(style::DESK_BOTTOM).unwrap_or_default().into();
                let on = chosen == Some(index);
                div()
                    .id(("ready-theme", index))
                    .size(px(30.))
                    .p(px(2.))
                    .rounded_full()
                    .border_2()
                    .border_color(if on { style::accent() } else { gpui::transparent_black() })
                    .cursor_pointer()
                    .on_hover(cx.listener(move |this, inside: &bool, _, cx| {
                        if let Some(panel) = &mut this.theme_panel {
                            panel.hovered = if *inside { Some(index) } else { panel.hovered.filter(|hovered| *hovered != index) };
                        }
                        cx.notify();
                    }))
                    .on_click(cx.listener(move |this, _, _, cx| this.choose_ready(ready, cx)))
                    .child(
                        div()
                            .size_full()
                            .rounded_full()
                            .bg(linear_gradient(160., linear_color_stop(top, 0.), linear_color_stop(bottom, 1.)))
                            .border_1()
                            .border_color(hsla(0., 0., 1., 0.14)),
                    )
                    .into_any_element()
            })
            .collect();

        // The field: the hues across, from vivid to grey down, a fine grid
        // of dots, and the points.
        let rainbow = (0..6).map(|step| {
            let from = vivid(step as f32 * 60., 0.9);
            let to = vivid((step + 1) as f32 * 60., 0.9);
            div().flex_1().h_full().bg(linear_gradient(90., linear_color_stop(from, 0.), linear_color_stop(to, 1.)))
        });
        let cell = INNER / 13.;
        let dots = (0..(13 * 8))
            .map(|_| div().size(px(cell)).flex().items_center().justify_center().child(div().size(px(2.)).rounded_full().bg(hsla(0., 0., 1., 0.22))));
        let point = |hue: f32, saturation: f32, size: f32| {
            let x = hue.rem_euclid(360.) / 360. * INNER - size / 2.;
            let y = (1. - saturation.clamp(0., 1.)) * FIELD_HEIGHT - size / 2.;
            // A white ring with a thin dark edge: seen on any color.
            div()
                .absolute()
                .left(px(x.clamp(-size / 2., INNER - size / 2.)))
                .top(px(y.clamp(-size / 2., FIELD_HEIGHT - size / 2.)))
                .size(px(size))
                .p(px(1.))
                .rounded_full()
                .bg(hsla(0., 0., 0., 0.35))
                .shadow_md()
                .child(div().size_full().rounded_full().bg(vivid(hue, saturation)).border_3().border_color(gpui::white()))
        };
        let pill = |id: &'static str, icon: &'static str, label: &'static str, on: bool| {
            let ink = if on { hsla(0., 0., 0.1, 1.) } else { hsla(0., 0., 1., 0.95) };
            div()
                .id(id)
                .h(px(26.))
                .px(px(10.))
                .flex()
                .items_center()
                .gap(px(6.))
                .rounded_full()
                .bg(if on { hsla(0., 0., 1., 0.92) } else { hsla(0., 0., 0., 0.42) })
                .text_size(px(11.))
                .text_color(ink)
                .cursor_pointer()
                .hover(|pill| pill.opacity(0.9))
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .child(sized_icon(icon, ink, 12.))
                .child(label)
        };
        let field_bounds = panel.field.clone();
        let field = div()
            .id("theme-field")
            .relative()
            .w(px(INNER))
            .h(px(FIELD_HEIGHT))
            .rounded(px(18.))
            .overflow_hidden()
            .border_1()
            .border_color(hsla(0., 0., 1., 0.12))
            .cursor_crosshair()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, event: &MouseDownEvent, _, cx| {
                    cx.stop_propagation();
                    this.press_field(event.position, cx);
                }),
            )
            .child(div().absolute().inset_0().flex().children(rainbow))
            .child(div().absolute().inset_0().bg(linear_gradient(
                180.,
                linear_color_stop(hsla(0., 0., 0.55, 0.), 0.),
                linear_color_stop(hsla(0., 0., 0.55, 1.), 1.),
            )))
            .child(div().absolute().inset_0().flex().flex_wrap().children(dots))
            .child(canvas(move |bounds, _, _| field_bounds.set(bounds), |_, _, _, _| {}).absolute().size_full())
            .children(theme.two.then(|| point(theme.hue + theme.shift, theme.saturation2, 18.)))
            .child(point(theme.hue, theme.saturation, 24.))
            .child(
                div()
                    .absolute()
                    .left(px(10.))
                    .right(px(10.))
                    .bottom(px(10.))
                    .flex()
                    .justify_between()
                    .child(
                        pill("theme-mode", if light { "icons/sun.svg" } else { "icons/moon.svg" }, if light { "Chiaro" } else { "Scuro" }, false)
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.change_theme(|theme| theme.lightness = if theme.lightness >= 0.5 { 0.13 } else { 0.92 }, true, cx);
                            })),
                    )
                    .child(pill("theme-two", "icons/blend.svg", "Due colori", theme.two).on_click(cx.listener(|this, _, _, cx| {
                        this.change_theme(
                            |theme| {
                                theme.two = !theme.two;
                                if theme.two && theme.shift == 0. {
                                    theme.shift = 40.;
                                    theme.saturation2 = theme.saturation;
                                }
                            },
                            true,
                            cx,
                        );
                    }))),
            );

        let hue = theme.hue.rem_euclid(360.) / 360.;
        let flat = CustomTheme { gradient: 0., ..theme }.style();
        let deep = CustomTheme { gradient: 1., ..theme }.style();
        let light_bar = bar(
            Bar {
                id: "theme-light",
                label: "Luminosità",
                value: format!("{:.0}%", theme.lightness * 100.),
                at: (theme.lightness - 0.02) / 0.96,
                from: hsla(hue, theme.saturation, 0.04, 1.),
                middle: Some(hsla(hue, theme.saturation, 0.5, 1.)),
                to: hsla(hue, theme.saturation * 0.4, 0.97, 1.),
                bounds: panel.light.clone(),
                grip: Grip::Light,
            },
            cx,
        );
        let depth_bar = bar(
            Bar {
                id: "theme-depth",
                label: "Profondità della sfumatura",
                value: format!("{:.0}%", theme.gradient * 100.),
                at: theme.gradient,
                from: flat.surface(style::DESK_BOTTOM).unwrap_or_default().into(),
                middle: None,
                to: deep.surface(style::DESK_BOTTOM).unwrap_or_default().into(),
                bounds: panel.depth.clone(),
                grip: Grip::Depth,
            },
            cx,
        );

        let top: Hsla = made.surface(style::DESK_TOP).unwrap_or_default().into();
        let bottom: Hsla = made.surface(style::DESK_BOTTOM).unwrap_or_default().into();
        Some(
            div()
                .absolute()
                .inset_0()
                .on_mouse_move(cx.listener(|this, event: &MouseMoveEvent, _, cx| this.move_grip(event, cx)))
                .on_mouse_up(MouseButton::Left, cx.listener(|this, event: &gpui::MouseUpEvent, _, cx| this.let_go(event.position, cx)))
                .child(
                    // Around the palette: a press closes it.
                    div().id("theme-panel-veil").absolute().inset_0().on_mouse_down(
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
                        .top(px(56.))
                        .right(px(14.))
                        .w(px(WIDTH))
                        .p(px(18.))
                        .flex()
                        .flex_col()
                        .gap(px(16.))
                        .rounded(px(24.))
                        .bg(style::color(style::POPOVER))
                        .border_1()
                        .border_color(hsla(0., 0., 1., if light { 0.6 } else { 0.10 }))
                        .shadow_2xl()
                        .text_color(style::text())
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(12.))
                                .child(
                                    div()
                                        .size(px(36.))
                                        .flex_none()
                                        .rounded(px(11.))
                                        .bg(linear_gradient(160., linear_color_stop(top, 0.), linear_color_stop(bottom, 1.)))
                                        .border_1()
                                        .border_color(hsla(0., 0., 1., 0.16))
                                        .shadow_sm(),
                                )
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .flex()
                                        .flex_col()
                                        .child(div().text_size(px(15.)).font_weight(gpui::FontWeight::SEMIBOLD).child("Tema"))
                                        .child(div().text_size(px(11.5)).text_color(style::faint_text()).child(SharedString::from(title))),
                                )
                                .child(
                                    div()
                                        .id("theme-panel-close")
                                        .size(px(26.))
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .rounded_full()
                                        .cursor_pointer()
                                        .hover(|button| button.bg(style::veil(0.08)))
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.theme_panel = None;
                                            cx.notify();
                                        }))
                                        .child(sized_icon("icons/x.svg", style::muted(), 12.)),
                                ),
                        )
                        .child(field)
                        .child(light_bar)
                        .child(depth_bar)
                        .child(div().flex().flex_wrap().gap(px(10.)).children(samples))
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
                                .child(sized_icon("icons/sparkles.svg", style::muted(), 14.))
                                .child(
                                    div()
                                        .flex_1()
                                        .flex()
                                        .flex_col()
                                        .child(div().text_size(px(12.)).child("Vetro"))
                                        .child(div().text_size(px(10.5)).text_color(style::faint_text()).child("La scrivania sfocata dietro la barra")),
                                )
                                .child(
                                    div()
                                        .w(px(36.))
                                        .h(px(22.))
                                        .p(px(2.))
                                        .flex()
                                        .when(glass, |switch| switch.justify_end())
                                        .rounded_full()
                                        .bg(if glass { style::accent() } else { style::veil(0.16) })
                                        .child(div().size(px(18.)).rounded_full().bg(gpui::white()).shadow_sm()),
                                ),
                        ),
                )
                .into_any_element(),
        )
    }
}

/// A bar of its own colors with a round grip.
struct Bar {
    id: &'static str,
    label: &'static str,
    value: String,
    /// Where the grip is, from 0 to 1.
    at: f32,
    from: Hsla,
    middle: Option<Hsla>,
    to: Hsla,
    bounds: Rc<Cell<Bounds<Pixels>>>,
    grip: Grip,
}

fn bar(bar: Bar, cx: &mut Context<Browser>) -> AnyElement {
    let Bar { id, label, value, at, from, middle, to, bounds, grip } = bar;
    let track = match middle {
        Some(middle) => div()
            .size_full()
            .flex()
            .child(div().flex_1().h_full().bg(linear_gradient(90., linear_color_stop(from, 0.), linear_color_stop(middle, 1.))))
            .child(div().flex_1().h_full().bg(linear_gradient(90., linear_color_stop(middle, 0.), linear_color_stop(to, 1.)))),
        None => div().size_full().bg(linear_gradient(90., linear_color_stop(from, 0.), linear_color_stop(to, 1.))),
    };
    div()
        .flex()
        .flex_col()
        .gap(px(8.))
        .child(
            div()
                .flex()
                .justify_between()
                .text_size(px(11.5))
                .child(div().text_color(style::muted()).child(label))
                .child(div().text_color(style::faint_text()).child(SharedString::from(value))),
        )
        .child(
            div()
                .id(id)
                .relative()
                .w(px(INNER))
                .h(px(14.))
                .cursor_pointer()
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                        cx.stop_propagation();
                        this.press_grip(grip, event.position, cx);
                    }),
                )
                .child(div().absolute().inset_0().rounded_full().overflow_hidden().border_1().border_color(hsla(0., 0., 1., 0.10)).child(track))
                .child(canvas(move |area, _, _| bounds.set(area), |_, _, _, _| {}).absolute().size_full())
                .child(
                    div()
                        .absolute()
                        .top(px(-3.))
                        .left(px((at.clamp(0., 1.) * INNER - 10.).clamp(-2., INNER - 18.)))
                        .size(px(20.))
                        .rounded_full()
                        .bg(gpui::white())
                        .border_1()
                        .border_color(hsla(0., 0., 0., 0.15))
                        .shadow_md(),
                ),
        )
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_field() {
        let bounds = Bounds { origin: Point { x: px(100.), y: px(50.) }, size: gpui::size(px(200.), px(100.)) };
        assert_eq!(share(Point { x: px(200.), y: px(100.) }, bounds), (0.5, 0.5));
        assert_eq!(share(Point { x: px(0.), y: px(500.) }, bounds), (0., 1.));
        // Sail's themes start where they are.
        assert!((as_made("sky", CustomTheme::default()).hue - 212.).abs() < 0.1);
        assert!(READY.iter().all(|(name, _)| !name.is_empty()));
    }
}
