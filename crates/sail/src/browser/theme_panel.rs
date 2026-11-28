//! The new tab's palette: a small window of frosted glass (macOS's own,
//! rounded) over the top right of the new tab. A field of colors where the
//! theme's colors are points to drag (across, the hue; down, from vivid
//! to grey), one to three down the window's shade; the light, from night
//! to day without a jump, and the shade's depth as bars of their own
//! colors; Sail's three themes and the author's kept ones; the glass.
//! The whole window follows the hand; the theme is kept when it lets go.

use std::cell::Cell;
use std::rc::Rc;
use std::time::Instant;

use gpui::{
    AnyElement, AnyWindowHandle, AppContext, Bounds, Context, FocusHandle, Focusable, Hsla, InteractiveElement, IntoElement, KeyDownEvent,
    MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, ParentElement, Pixels, Point, Render, SharedString,
    StatefulInteractiveElement, Styled, Subscription, WeakEntity, Window, canvas, div, hsla, linear_color_stop, linear_gradient,
    point, prelude::*, px,
};

use super::Browser;
use crate::overlay;
use crate::settings::{self, CustomTheme, SavedTheme};
use crate::style;
use crate::widgets::sized_icon;

/// The window's size, and what is inside its margins.
const WIDTH: f32 = 324.;
const HEIGHT: f32 = 552.;
const PADDING: f32 = 18.;
const INNER: f32 = WIDTH - 2. * PADDING;
const FIELD_HEIGHT: f32 = 172.;
const RADIUS: f32 = 26.;
/// The author's themes kept at most (two rows, with the + to keep one).
const MOST_SAVED: usize = 13;

/// Sail's three themes, by their name in the settings.
const SAIL_THEMES: [(&str, &str); 3] = [("dark", "Mezzanotte"), ("sky", "Cielo"), ("light", "Chiaro")];

/// Sail's themes as the field would make them, to start from.
fn as_made(theme: &str, custom: CustomTheme) -> CustomTheme {
    let sky = CustomTheme { hue: 212., saturation: 0.58, lightness: 0.41, gradient: 0.49, more: [Some([214., 0.67]), None] };
    let light = CustomTheme { hue: 218., saturation: 0.30, lightness: 0.95, gradient: 0.2, more: [None, None] };
    match theme {
        "custom" => custom,
        "sky" => sky,
        "light" => light,
        "system" if style::is_light() => light,
        _ => CustomTheme::default(),
    }
}

/// The theme as the window shows it now.
fn theme_now(cx: &gpui::App) -> CustomTheme {
    let settings = cx.global::<settings::Settings>();
    as_made(&settings.theme, settings.custom_theme)
}

/// The author's theme changed: shown at once (every window), kept when
/// `done`.
fn change_theme(change: impl FnOnce(&mut CustomTheme), done: bool, cx: &mut gpui::App) {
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
    } else {
        cx.refresh_windows();
    }
}

/// One of Sail's themes, or one kept, chosen.
fn choose(theme: Result<&'static str, CustomTheme>, cx: &mut gpui::App) {
    match theme {
        Ok(name) => settings::update(cx, |settings| settings.theme = name.to_string()),
        Err(theme) => settings::update(cx, |settings| {
            settings.theme = "custom".into();
            settings.custom_theme = theme;
        }),
    }
    settings::apply_theme(cx);
}

/// What the hand moves: a color (by its place), the light, the depth.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Grip {
    Color(usize),
    Light,
    Depth,
}

/// A share from 0 to 1 of where a point is across (and down) some bounds.
fn share(position: Point<Pixels>, bounds: Bounds<Pixels>) -> (f32, f32) {
    let across = (f32::from(position.x - bounds.origin.x) / f32::from(bounds.size.width).max(1.)).clamp(0., 1.);
    let down = (f32::from(position.y - bounds.origin.y) / f32::from(bounds.size.height).max(1.)).clamp(0., 1.);
    (across, down)
}

/// A color as the field shows it: the hue at that strength, at mid light.
fn vivid(hue: f32, saturation: f32) -> Hsla {
    hsla(hue.rem_euclid(360.) / 360., saturation.clamp(0., 1.), 0.55, 1.)
}

/// A theme's shade, as a round sample shows it.
fn sample_colors(theme: CustomTheme) -> (Hsla, Hsla) {
    let made = theme.style();
    (made.surface(style::DESK_TOP).unwrap_or_default().into(), made.surface(style::DESK_BOTTOM).unwrap_or_default().into())
}

pub struct ThemeWindow {
    /// The browser it opened over, and its window; none when it lives in
    /// the settings window.
    browser: Option<WeakEntity<Browser>>,
    parent: Option<AnyWindowHandle>,
    embedded: bool,
    /// The field's and the bars' sizes: narrow in its own window, wide in
    /// the settings.
    field_width: f32,
    field_height: f32,
    bar_width: f32,
    focus: FocusHandle,
    dragging: Option<Grip>,
    /// The color last touched, the one − takes away.
    touched: usize,
    /// Where the field and the two bars are, as last drawn.
    field: Rc<Cell<Bounds<Pixels>>>,
    light: Rc<Cell<Bounds<Pixels>>>,
    depth: Rc<Cell<Bounds<Pixels>>>,
    /// The theme under the pointer, named beside its row.
    hovered: Option<SharedString>,
    /// The glass under the window, laid for a dark or a light theme.
    frosted: Option<bool>,
    was_active: bool,
    closed: bool,
    _subscriptions: Vec<Subscription>,
}

impl Focusable for ThemeWindow {
    fn focus_handle(&self, _: &gpui::App) -> FocusHandle {
        self.focus.clone()
    }
}

impl ThemeWindow {
    fn new(browser: WeakEntity<Browser>, parent: AnyWindowHandle, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        let subscriptions = vec![cx.observe_window_activation(window, |this, window, cx| {
            if window.is_window_active() {
                this.was_active = true;
            } else if this.was_active {
                this.close(true, window, cx);
            }
        })];
        Self {
            browser: Some(browser),
            parent: Some(parent),
            embedded: false,
            field_width: INNER,
            field_height: FIELD_HEIGHT,
            bar_width: INNER,
            focus,
            dragging: None,
            touched: 0,
            field: Rc::default(),
            light: Rc::default(),
            depth: Rc::default(),
            hovered: None,
            frosted: None,
            was_active: false,
            closed: false,
            _subscriptions: subscriptions,
        }
    }

    /// The palette inside the settings window: it stays open, on that
    /// window's background, with no glass of its own.
    pub fn embedded(cx: &mut Context<Self>) -> Self {
        Self {
            browser: None,
            parent: None,
            embedded: true,
            field_width: 300.,
            field_height: 184.,
            bar_width: 236.,
            focus: cx.focus_handle(),
            dragging: None,
            touched: 0,
            field: Rc::default(),
            light: Rc::default(),
            depth: Rc::default(),
            hovered: None,
            frosted: None,
            was_active: false,
            closed: false,
            _subscriptions: Vec::new(),
        }
    }

    fn close(&mut self, give_back: bool, window: &mut Window, cx: &mut Context<Self>) {
        if self.embedded || std::mem::replace(&mut self.closed, true) {
            return;
        }
        let (Some(browser), Some(parent)) = (self.browser.clone(), self.parent) else { return };
        window.remove_window();
        let browser = Some(browser);
        let _ = parent.update(cx, |_, window, cx| {
            if give_back {
                window.activate_window();
            }
            if let Some(browser) = browser.and_then(|browser| browser.upgrade()) {
                browser.update(cx, |browser, cx| browser.theme_panel_closed(cx));
            }
        });
    }

    /// The hand on a grip, at a point of the window.
    fn grip_to(&mut self, grip: Grip, position: Point<Pixels>, done: bool, cx: &mut Context<Self>) {
        let bounds = match grip {
            Grip::Color(_) => self.field.get(),
            Grip::Light => self.light.get(),
            Grip::Depth => self.depth.get(),
        };
        let (across, down) = share(position, bounds);
        change_theme(
            move |theme| match grip {
                Grip::Color(0) => {
                    theme.hue = across * 360.;
                    theme.saturation = 1. - down;
                }
                Grip::Color(index) => {
                    if let Some(color) = theme.more.iter_mut().filter(|color| color.is_some()).nth(index - 1) {
                        *color = Some([across * 360., 1. - down]);
                    }
                }
                Grip::Light => theme.lightness = 0.02 + across * 0.96,
                Grip::Depth => theme.gradient = across,
            },
            done,
            cx,
        );
        cx.notify();
    }

    /// A press on the field: the nearest color comes there and follows.
    fn press_field(&mut self, position: Point<Pixels>, cx: &mut Context<Self>) {
        let (across, down) = share(position, self.field.get());
        let colors = theme_now(cx).colors();
        let nearest = colors
            .iter()
            .enumerate()
            .min_by(|(_, a), (_, b)| {
                let distance = |[hue, saturation]: [f32; 2]| (hue / 360. - across).powi(2) + ((1. - saturation) - down).powi(2);
                distance(**a).total_cmp(&distance(**b))
            })
            .map(|(index, _)| index)
            .unwrap_or(0);
        self.press(Grip::Color(nearest), position, cx);
    }

    fn press(&mut self, grip: Grip, position: Point<Pixels>, cx: &mut Context<Self>) {
        self.dragging = Some(grip);
        if let Grip::Color(index) = grip {
            self.touched = index;
        }
        self.grip_to(grip, position, false, cx);
    }

    fn on_move(&mut self, event: &MouseMoveEvent, _: &mut Window, cx: &mut Context<Self>) {
        let Some(grip) = self.dragging else { return };
        if event.pressed_button == Some(MouseButton::Left) {
            self.grip_to(grip, event.position, false, cx);
        } else {
            self.let_go(event.position, cx);
        }
    }

    fn let_go(&mut self, position: Point<Pixels>, cx: &mut Context<Self>) {
        if let Some(grip) = self.dragging.take() {
            self.grip_to(grip, position, true, cx);
        }
    }

    /// One more color down the shade (three at most), a little further on.
    fn add_color(&mut self, cx: &mut Context<Self>) {
        let count = theme_now(cx).colors().len();
        if count >= 3 {
            return;
        }
        change_theme(
            |theme| {
                let last = *theme.colors().last().unwrap_or(&[theme.hue, theme.saturation]);
                if let Some(slot) = theme.more.iter_mut().find(|color| color.is_none()) {
                    *slot = Some([(last[0] + 45.).rem_euclid(360.), last[1]]);
                }
            },
            true,
            cx,
        );
        self.touched = count;
        cx.notify();
    }

    /// The color last touched taken away (never the first).
    fn remove_color(&mut self, cx: &mut Context<Self>) {
        let touched = self.touched;
        change_theme(
            |theme| {
                let count = theme.colors().len();
                let index = if touched > 0 && touched < count { touched } else { count - 1 };
                if index == 0 {
                    return;
                }
                let mut rest: Vec<[f32; 2]> = theme.more.into_iter().flatten().collect();
                rest.remove(index - 1);
                theme.more = [rest.first().copied(), rest.get(1).copied()];
            },
            true,
            cx,
        );
        self.touched = 0;
        cx.notify();
    }

    /// The theme in view kept among the author's, with the next name.
    fn keep_theme(&mut self, cx: &mut Context<Self>) {
        let theme = theme_now(cx);
        settings::update(cx, |settings| {
            if settings.saved_themes.iter().any(|saved| saved.theme == theme) || settings.saved_themes.len() >= MOST_SAVED {
                return;
            }
            let mut number = settings.saved_themes.len() + 1;
            while settings.saved_themes.iter().any(|saved| saved.name == format!("Tema {number}")) {
                number += 1;
            }
            settings.saved_themes.push(SavedTheme { name: format!("Tema {number}"), theme });
        });
        cx.notify();
    }

    fn forget_theme(&mut self, index: usize, cx: &mut Context<Self>) {
        settings::update(cx, |settings| {
            if index < settings.saved_themes.len() {
                settings.saved_themes.remove(index);
            }
        });
        self.hovered = None;
        cx.notify();
    }

    fn hover(&mut self, name: SharedString, inside: bool, cx: &mut Context<Self>) {
        if inside {
            self.hovered = Some(name);
        } else if self.hovered.as_ref() == Some(&name) {
            self.hovered = None;
        }
        cx.notify();
    }
}

impl Browser {
    /// The palette open over the new tab's top right, or closed.
    pub(super) fn toggle_theme_panel(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.theme_panel.take().is_some() {
            cx.notify();
            return;
        }
        // A press on the button that just closed it (by taking the
        // keyboard away) does not open it again.
        if self.theme_panel_closed.is_some_and(|at| at.elapsed().as_millis() < 300) {
            return;
        }
        let page = self.page_rect(window, cx);
        let rect = Bounds {
            origin: point(page.right() - px(WIDTH + 14.), page.top() + px(56.)),
            size: gpui::size(px(WIDTH), px(HEIGHT)),
        };
        let browser = cx.entity().downgrade();
        let parent = self.window;
        self.theme_panel =
            overlay::open_over(window, self.host, rect, true, false, cx, move |window, cx| cx.new(|cx| ThemeWindow::new(browser, parent, window, cx)));
        cx.notify();
    }

    pub fn theme_panel_closed(&mut self, cx: &mut Context<Self>) {
        self.theme_panel = None;
        self.theme_panel_closed = Some(Instant::now());
        cx.notify();
    }

    /// For trials: Sail's theme by its number (0–2), or a kept one after.
    pub(super) fn debug_ready_theme(&mut self, index: usize, _: &mut Window, cx: &mut Context<Self>) {
        match SAIL_THEMES.get(index) {
            Some((name, _)) => choose(Ok(name), cx),
            None => {
                let saved = cx.global::<settings::Settings>().saved_themes.get(index - SAIL_THEMES.len()).map(|saved| saved.theme);
                if let Some(theme) = saved {
                    choose(Err(theme), cx);
                }
            }
        }
        cx.notify();
    }

    /// For trials: `0` the first color's hue, `1` its strength, `2` the
    /// light, `3` the depth, `4`/`5` the second/third color's hue (added if
    /// missing), `6` keeps the theme, let go at a value.
    pub(super) fn debug_knob(&mut self, index: usize, value: f32, cx: &mut Context<Self>) {
        if index == 6 {
            let theme = theme_now(cx);
            settings::update(cx, |settings| {
                let number = settings.saved_themes.len() + 1;
                settings.saved_themes.push(SavedTheme { name: format!("Tema {number}"), theme });
            });
            cx.notify();
            return;
        }
        change_theme(
            |theme| match index {
                0 => theme.hue = value,
                1 => theme.saturation = value / 100.,
                2 => theme.lightness = value / 100.,
                3 => theme.gradient = value / 100.,
                more => {
                    let slot = (more - 4).min(1);
                    let strength = theme.saturation;
                    theme.more[slot] = Some([value, theme.more[slot].map(|[_, saturation]| saturation).unwrap_or(strength)]);
                }
            },
            true,
            cx,
        );
        cx.notify();
    }
}

impl Render for ThemeWindow {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.render_palette(window, cx)
    }
}

impl ThemeWindow {
    fn render_palette(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let dark = !style::is_light();
        // macOS's glass under the whole window, laid again when the theme
        // turns from dark to light.
        if !self.embedded && self.frosted != Some(dark) {
            self.frosted = Some(dark);
            let size = window.viewport_size();
            overlay::frost(window, &[(Bounds { origin: point(px(0.), px(0.)), size }, RADIUS)]);
        }
        let settings = cx.global::<settings::Settings>();
        let current = settings.theme.clone();
        let custom = settings.custom_theme;
        let saved_themes = settings.saved_themes.clone();
        let glass = settings.glass;
        let theme = as_made(&current, custom);
        let colors = theme.colors();
        let light = theme.style().light();

        // The field: the hues across, from vivid to grey down, a fine
        // grid of dots, the colors as points.
        let rainbow = (0..6).map(|step| {
            let from = vivid(step as f32 * 60., 0.9);
            let to = vivid((step + 1) as f32 * 60., 0.9);
            div()
                .flex_1()
                .h_full()
                .when(step == 0, |segment| segment.rounded_l(px(20.)))
                .when(step == 5, |segment| segment.rounded_r(px(20.)))
                .bg(linear_gradient(90., linear_color_stop(from, 0.), linear_color_stop(to, 1.)))
        });
        let (field_width, field_height) = (self.field_width, self.field_height);
        let cell = (field_width - 24.) / 12.;
        let rows = ((field_height - 24.) / cell).floor().max(1.) as usize;
        let dots = (0..(12 * rows))
            .map(|_| div().size(px(cell)).flex().items_center().justify_center().child(div().size(px(2.)).rounded_full().bg(hsla(0., 0., 1., 0.25))));
        let points: Vec<AnyElement> = colors
            .iter()
            .enumerate()
            .rev()
            .map(|(index, [hue, saturation])| {
                let size = if index == 0 { 26. } else { 20. };
                let x = (hue.rem_euclid(360.) / 360. * field_width - size / 2.).clamp(-size / 2. + 6., field_width - size / 2. - 6.);
                let y = ((1. - saturation.clamp(0., 1.)) * field_height - size / 2.).clamp(-size / 2. + 6., field_height - size / 2. - 6.);
                let touched = self.touched == index && colors.len() > 1;
                div()
                    .absolute()
                    .left(px(x))
                    .top(px(y))
                    .size(px(size))
                    .p(px(1.))
                    .rounded_full()
                    .bg(hsla(0., 0., 0., 0.35))
                    .shadow_md()
                    .child(
                        div()
                            .size_full()
                            .rounded_full()
                            .bg(vivid(*hue, *saturation))
                            .border(px(if touched { 4. } else { 3. }))
                            .border_color(gpui::white()),
                    )
                    .into_any_element()
            })
            .collect();
        let round_button = |id: &'static str, icon: &'static str| {
            div()
                .id(id)
                .size(px(28.))
                .flex()
                .items_center()
                .justify_center()
                .rounded_full()
                .bg(hsla(0., 0., 0., 0.42))
                .border_1()
                .border_color(hsla(0., 0., 1., 0.18))
                .cursor_pointer()
                .hover(|button| button.bg(hsla(0., 0., 0., 0.55)))
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .child(sized_icon(icon, hsla(0., 0., 1., 0.95), 13.))
        };
        let field_bounds = self.field.clone();
        let field = div()
            .id("theme-field")
            .relative()
            .flex_none()
            .w(px(field_width))
            .h(px(field_height))
            .cursor_crosshair()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, event: &MouseDownEvent, _, cx| {
                    cx.stop_propagation();
                    this.press_field(event.position, cx);
                }),
            )
            .child(div().absolute().inset_0().flex().children(rainbow))
            .child(div().absolute().inset_0().rounded(px(20.)).bg(linear_gradient(
                180.,
                linear_color_stop(hsla(0., 0., 0.55, 0.), 0.),
                linear_color_stop(hsla(0., 0., 0.55, 1.), 1.),
            )))
            .child(div().absolute().inset_0().p(px(12.)).flex().flex_wrap().children(dots))
            .child(div().absolute().inset_0().rounded(px(20.)).border_1().border_color(hsla(0., 0., 1., 0.16)))
            .child(canvas(move |bounds, _, _| field_bounds.set(bounds), |_, _, _, _| {}).absolute().top_0().left_0().size_full())
            .children(points)
            .child(
                div()
                    .absolute()
                    .left(px(10.))
                    .right(px(10.))
                    .bottom(px(10.))
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .child(
                        div()
                            .id("theme-mode")
                            .h(px(28.))
                            .px(px(11.))
                            .flex()
                            .items_center()
                            .gap(px(6.))
                            .rounded_full()
                            .bg(hsla(0., 0., 0., 0.42))
                            .border_1()
                            .border_color(hsla(0., 0., 1., 0.18))
                            .text_size(px(11.5))
                            .text_color(hsla(0., 0., 1., 0.95))
                            .cursor_pointer()
                            .hover(|pill| pill.bg(hsla(0., 0., 0., 0.55)))
                            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                            .on_click(cx.listener(|_, _, _, cx| {
                                change_theme(|theme| theme.lightness = if theme.lightness >= 0.5 { 0.13 } else { 0.92 }, true, cx);
                                cx.notify();
                            }))
                            .child(sized_icon(if light { "icons/sun.svg" } else { "icons/moon.svg" }, hsla(0., 0., 1., 0.95), 12.))
                            .child(if light { "Chiaro" } else { "Scuro" }),
                    )
                    .child(div().flex_1())
                    .when(colors.len() > 1, |row| {
                        row.child(round_button("theme-less", "icons/minus.svg").on_click(cx.listener(|this, _, _, cx| this.remove_color(cx))))
                    })
                    .when(colors.len() < 3, |row| {
                        row.child(round_button("theme-more", "icons/plus.svg").on_click(cx.listener(|this, _, _, cx| this.add_color(cx))))
                    }),
            );

        // The light and the depth: bars of their own colors.
        let hue = theme.hue.rem_euclid(360.) / 360.;
        let flat = CustomTheme { gradient: 0., ..theme }.style();
        let deep = CustomTheme { gradient: 1., ..theme }.style();
        let light_bar = bar(
            Bar {
                id: "theme-light",
                width: self.bar_width,
                label: "Luminosità",
                value: format!("{:.0}%", theme.lightness * 100.),
                at: (theme.lightness - 0.02) / 0.96,
                stops: vec![hsla(hue, theme.saturation, 0.04, 1.), hsla(hue, theme.saturation, 0.5, 1.), hsla(hue, theme.saturation * 0.4, 0.97, 1.)],
                bounds: self.light.clone(),
                grip: Grip::Light,
            },
            cx,
        );
        let depth_bar = bar(
            Bar {
                id: "theme-depth",
                width: self.bar_width,
                label: "Profondità della sfumatura",
                value: format!("{:.0}%", theme.gradient * 100.),
                at: theme.gradient,
                stops: vec![flat.surface(style::DESK_BOTTOM).unwrap_or_default().into(), deep.surface(style::DESK_BOTTOM).unwrap_or_default().into()],
                bounds: self.depth.clone(),
                grip: Grip::Depth,
            },
            cx,
        );

        // Sail's themes, then the author's, with + to keep the one in view.
        let sample = |id: SharedString, (top, bottom): (Hsla, Hsla), on: bool| {
            div()
                .id(id)
                .size(px(32.))
                .p(px(2.))
                .rounded_full()
                .border_2()
                .border_color(if on { style::accent() } else { gpui::transparent_black() })
                .cursor_pointer()
                .child(
                    div()
                        .size_full()
                        .rounded_full()
                        .bg(linear_gradient(160., linear_color_stop(top, 0.), linear_color_stop(bottom, 1.)))
                        .border_1()
                        .border_color(hsla(0., 0., 1., 0.16)),
                )
        };
        let sail_samples: Vec<AnyElement> = SAIL_THEMES
            .iter()
            .map(|(id, name)| {
                let (id, name) = (*id, SharedString::from(*name));
                sample(SharedString::from(format!("sail-theme-{id}")), sample_colors(as_made(id, CustomTheme::default())), current == id)
                    .on_hover(cx.listener(move |this, inside: &bool, _, cx| this.hover(name.clone(), *inside, cx)))
                    .on_click(cx.listener(move |_, _, _, cx| {
                        choose(Ok(id), cx);
                        cx.notify();
                    }))
                    .into_any_element()
            })
            .collect();
        let mut own: Vec<AnyElement> = saved_themes
            .iter()
            .enumerate()
            .map(|(index, saved)| {
                let name = SharedString::from(saved.name.clone());
                let theme = saved.theme;
                let group = SharedString::from(format!("own-theme-{index}"));
                div()
                    .id(("own-theme-wrap", index))
                    .group(group.clone())
                    .relative()
                    .child(
                        sample(group.clone(), sample_colors(theme), current == "custom" && custom == theme)
                            .on_hover(cx.listener(move |this, inside: &bool, _, cx| this.hover(name.clone(), *inside, cx)))
                            .on_click(cx.listener(move |_, _, _, cx| {
                                choose(Err(theme), cx);
                                cx.notify();
                            })),
                    )
                    .child(
                        div()
                            .id(("own-theme-forget", index))
                            .absolute()
                            .top(px(-3.))
                            .right(px(-3.))
                            .size(px(15.))
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded_full()
                            .bg(hsla(0., 0., 0.12, 0.9))
                            .border_1()
                            .border_color(hsla(0., 0., 1., 0.25))
                            .opacity(0.)
                            .group_hover(group, |button| button.opacity(1.))
                            .cursor_pointer()
                            .on_click(cx.listener(move |this, _, _, cx| this.forget_theme(index, cx)))
                            .child(sized_icon("icons/x.svg", hsla(0., 0., 1., 0.9), 8.)),
                    )
                    .into_any_element()
            })
            .collect();
        if saved_themes.len() < MOST_SAVED {
            own.push(
                div()
                    .id("keep-theme")
                    .size(px(32.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded_full()
                    .border_1()
                    .border_dashed()
                    .border_color(style::veil(0.35))
                    .cursor_pointer()
                    .hover(|button| button.bg(style::veil(0.08)))
                    .on_hover(cx.listener(|this, inside: &bool, _, cx| this.hover("Tieni il tema di adesso".into(), *inside, cx)))
                    .on_click(cx.listener(|this, _, _, cx| this.keep_theme(cx)))
                    .child(sized_icon("icons/plus.svg", style::muted(), 13.))
                    .into_any_element(),
            );
        }
        if self.embedded {
            let saved = saved_themes.len();
            let kept = saved_themes.iter().any(|saved| saved.theme == theme);
            return div()
                .id("theme-window")
                .track_focus(&self.focus)
                .flex()
                .gap(px(28.))
                .items_start()
                .on_mouse_move(cx.listener(Self::on_move))
                .on_mouse_up(MouseButton::Left, cx.listener(|this, event: &MouseUpEvent, _, cx| this.let_go(event.position, cx)))
                .text_color(style::text())
                .child(field)
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .pt(px(4.))
                        .flex()
                        .flex_col()
                        .gap(px(20.))
                        .child(light_bar)
                        .child(depth_bar)
                        .when(saved < MOST_SAVED && !kept, |column| {
                            column.child(
                                div().flex().child(
                                    div()
                                        .id("keep-theme")
                                        .h(px(30.))
                                        .px(px(14.))
                                        .flex()
                                        .items_center()
                                        .gap(px(7.))
                                        .rounded_full()
                                        .bg(style::veil(0.08))
                                        .cursor_pointer()
                                        .hover(|button| button.bg(style::veil(0.13)))
                                        .text_size(px(12.5))
                                        .on_click(cx.listener(|this, _, _, cx| this.keep_theme(cx)))
                                        .child(sized_icon("icons/bookmark-plus.svg", style::muted(), 13.))
                                        .child("Tieni tra i tuoi temi"),
                                ),
                            )
                        }),
                )
                .into_any_element();
        }
        let hovered = self.hovered.clone();
        let label = |text: &'static str| div().text_size(px(11.)).font_weight(gpui::FontWeight::MEDIUM).text_color(style::faint_text()).child(text);

        div()
            .id("theme-window")
            .track_focus(&self.focus)
            .when(self.embedded, |root| root.w(px(WIDTH)).h(px(HEIGHT)).flex_none())
            .when(!self.embedded, |root| root.size_full())
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                if event.keystroke.key == "escape" {
                    this.close(true, window, cx);
                }
            }))
            .on_mouse_move(cx.listener(Self::on_move))
            .on_mouse_up(MouseButton::Left, cx.listener(|this, event: &MouseUpEvent, _, cx| this.let_go(event.position, cx)))
            .child(
                div()
                    .size_full()
                    .p(px(PADDING))
                    .flex()
                    .flex_col()
                    .gap(px(16.))
                    .rounded(px(RADIUS))
                    // The theme's color over the glass, a little deeper at the bottom.
                    .bg(linear_gradient(
                        180.,
                        linear_color_stop(style::color(style::POPOVER).opacity(if dark { 0.22 } else { 0.30 }), 0.),
                        linear_color_stop(style::color(style::POPOVER).opacity(if dark { 0.40 } else { 0.48 }), 1.),
                    ))
                    .border_1()
                    .border_color(hsla(0., 0., 1., if dark { 0.14 } else { 0.55 }))
                    .text_color(style::text())
                    .child(field)
                    .child(light_bar)
                    .child(depth_bar)
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(8.))
                            .child(
                                div()
                                    .flex()
                                    .justify_between()
                                    .child(label("Temi"))
                                    .children(hovered.map(|name| div().text_size(px(11.)).text_color(style::muted()).child(name))),
                            )
                            .child(div().flex().gap(px(9.)).children(sail_samples))
                            .child(div().mt(px(4.)).child(label("I tuoi")))
                            .child(div().flex().flex_wrap().gap(px(9.)).children(own)),
                    )
                    .child(div().flex_1())
                    .child(
                        div()
                            .id("theme-glass")
                            .flex()
                            .items_center()
                            .gap(px(10.))
                            .pt(px(12.))
                            .border_t_1()
                            .border_color(style::veil(0.08))
                            .cursor_pointer()
                            .on_click(cx.listener(|_, _, _, cx| {
                                settings::update(cx, |settings| settings.glass = !settings.glass);
                                settings::apply_theme(cx);
                            }))
                            .child(
                                div()
                                    .flex_1()
                                    .flex()
                                    .flex_col()
                                    .child(div().text_size(px(12.5)).child("Vetro"))
                                    .child(div().text_size(px(10.5)).text_color(style::faint_text()).child("La scrivania sfocata dietro la barra")),
                            )
                            .child(
                                div()
                                    .w(px(38.))
                                    .h(px(22.))
                                    .p(px(2.))
                                    .flex()
                                    .when(glass, |switch| switch.justify_end())
                                    .rounded_full()
                                    .bg(if glass { style::accent() } else { style::veil(0.18) })
                                    .child(div().size(px(18.)).rounded_full().bg(gpui::white()).shadow_sm()),
                            ),
                    ),
            )
            .into_any_element()
    }
}

/// The colors of a theme's window, top and bottom, as its sample shows
/// them: for the settings' cards.
pub fn theme_sample(theme: &str, custom: CustomTheme) -> (Hsla, Hsla) {
    sample_colors(as_made(theme, custom))
}

/// A bar of its own colors with a round grip.
struct Bar {
    id: &'static str,
    width: f32,
    label: &'static str,
    value: String,
    /// Where the grip is, from 0 to 1.
    at: f32,
    stops: Vec<Hsla>,
    bounds: Rc<Cell<Bounds<Pixels>>>,
    grip: Grip,
}

fn bar(bar: Bar, cx: &mut Context<ThemeWindow>) -> AnyElement {
    let Bar { id, width, label, value, at, stops, bounds, grip } = bar;
    let parts = stops.len().saturating_sub(1).max(1);
    let segments: Vec<AnyElement> = stops
        .windows(2)
        .enumerate()
        .map(|(index, pair)| {
            div()
                .flex_1()
                .h_full()
                .when(index == 0, |segment| segment.rounded_l(px(7.)))
                .when(index + 1 == parts, |segment| segment.rounded_r(px(7.)))
                .bg(linear_gradient(90., linear_color_stop(pair[0], 0.), linear_color_stop(pair[1], 1.)))
                .into_any_element()
        })
        .collect();
    div()
        .flex()
        .flex_col()
        .gap(px(9.))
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
                .w(px(width))
                .h(px(14.))
                .cursor_pointer()
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                        cx.stop_propagation();
                        this.press(grip, event.position, cx);
                    }),
                )
                .child(div().absolute().inset_0().flex().children(segments))
                .child(div().absolute().inset_0().rounded(px(7.)).border_1().border_color(hsla(0., 0., 1., 0.14)))
                .child(canvas(move |area, _, _| bounds.set(area), |_, _, _, _| {}).absolute().top_0().left_0().size_full())
                .child(
                    div()
                        .absolute()
                        .top(px(-4.))
                        .left(px((at.clamp(0., 1.) * width - 11.).clamp(-3., width - 19.)))
                        .size(px(22.))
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
        let three = CustomTheme { more: [Some([10., 0.5]), Some([20., 0.6])], ..CustomTheme::default() };
        assert_eq!(three.colors().len(), 3);
    }
}
