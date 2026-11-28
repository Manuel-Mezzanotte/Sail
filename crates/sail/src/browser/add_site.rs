//! A favorite added from the new tab: the + after its favorites opens a
//! small window of glass with the site's name and address. The favorite
//! goes to every window, in the sidebar and on the new tab.

use std::time::Instant;

use gpui::{
    AnyWindowHandle, AppContext, Bounds, Context, Entity, FocusHandle, Focusable, InteractiveElement, IntoElement,
    KeyDownEvent, ParentElement, Render, StatefulInteractiveElement, Styled, Subscription, WeakEntity, Window, div, hsla,
    point, px,
};
use gpui_component::input::{Input, InputEvent, InputState};

use super::Browser;
use crate::widgets::sized_icon;
use crate::{overlay, style};

const WIDTH: f32 = 380.;
const HEIGHT: f32 = 214.;
const RADIUS: f32 = 24.;

pub struct AddSiteWindow {
    browser: WeakEntity<Browser>,
    parent: AnyWindowHandle,
    focus: FocusHandle,
    name: Entity<InputState>,
    address: Entity<InputState>,
    /// The address could not be read.
    wrong: bool,
    frosted: Option<bool>,
    was_active: bool,
    closed: bool,
    _subscriptions: Vec<Subscription>,
}

impl Focusable for AddSiteWindow {
    fn focus_handle(&self, _: &gpui::App) -> FocusHandle {
        self.focus.clone()
    }
}

impl AddSiteWindow {
    fn new(browser: WeakEntity<Browser>, parent: AnyWindowHandle, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let name = cx.new(|cx| InputState::new(window, cx).placeholder("Nome (facoltativo)"));
        let address = cx.new(|cx| InputState::new(window, cx).placeholder("Indirizzo, es. github.com"));
        address.update(cx, |input, cx| input.focus(window, cx));
        let subscriptions = vec![
            cx.observe_window_activation(window, |this, window, cx| {
                if window.is_window_active() {
                    this.was_active = true;
                } else if this.was_active {
                    this.close(true, window, cx);
                }
            }),
            cx.subscribe_in(&address, window, |this, _, event: &InputEvent, window, cx| match event {
                InputEvent::PressEnter { .. } => this.add(window, cx),
                InputEvent::Change => {
                    this.wrong = false;
                    cx.notify();
                }
                _ => {}
            }),
            cx.subscribe_in(&name, window, |this, _, event: &InputEvent, window, cx| {
                if let InputEvent::PressEnter { .. } = event {
                    this.add(window, cx);
                }
            }),
        ];
        Self {
            browser,
            parent,
            focus: cx.focus_handle(),
            name,
            address,
            wrong: false,
            frosted: None,
            was_active: false,
            closed: false,
            _subscriptions: subscriptions,
        }
    }

    fn add(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let written = self.address.read(cx).value().to_string();
        let Some(url) = crate::library::site_address(&written) else {
            self.wrong = true;
            cx.notify();
            return;
        };
        let name = self.name.read(cx).value().trim().to_string();
        let title = if name.is_empty() { crate::widgets::pretty_url(&url) } else { name };
        crate::library::add_favorite(url, title, cx);
        self.close(true, window, cx);
    }

    fn close(&mut self, give_back: bool, window: &mut Window, cx: &mut Context<Self>) {
        if std::mem::replace(&mut self.closed, true) {
            return;
        }
        window.remove_window();
        let browser = self.browser.clone();
        let _ = self.parent.update(cx, |_, window, cx| {
            if give_back {
                window.activate_window();
            }
            if let Some(browser) = browser.upgrade() {
                browser.update(cx, |browser, cx| browser.add_site_closed(cx));
            }
        });
    }
}

impl Browser {
    /// The small window to add a favorite, over the new tab.
    pub(super) fn show_add_site(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.add_site.is_some() || self.add_site_closed.is_some_and(|at| at.elapsed().as_millis() < 300) {
            return;
        }
        let page = self.page_rect(window, cx);
        let rect = Bounds {
            origin: point(page.left() + (page.size.width - px(WIDTH)) / 2., page.top() + page.size.height * 0.36),
            size: gpui::size(px(WIDTH), px(HEIGHT)),
        };
        let browser = cx.entity().downgrade();
        let parent = self.window;
        self.add_site = overlay::open_over(window, self.host, rect, true, false, cx, move |window, cx| {
            cx.new(|cx| AddSiteWindow::new(browser, parent, window, cx))
        });
        cx.notify();
    }

    pub fn add_site_closed(&mut self, cx: &mut Context<Self>) {
        self.add_site = None;
        self.add_site_closed = Some(Instant::now());
        cx.notify();
    }
}

impl Render for AddSiteWindow {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let dark = !style::is_light();
        if self.frosted != Some(dark) {
            self.frosted = Some(dark);
            let size = window.viewport_size();
            overlay::frost(window, &[(Bounds { origin: point(px(0.), px(0.)), size }, RADIUS)]);
        }
        let field = |input: &Entity<InputState>, wrong: bool| {
            div()
                .h(px(38.))
                .px(px(14.))
                .flex()
                .items_center()
                .rounded_full()
                .bg(style::veil(0.07))
                .border_1()
                .border_color(if wrong { style::danger() } else { style::veil(0.08) })
                .text_size(px(13.5))
                .child(Input::new(input).appearance(false).cleanable(false))
        };
        div()
            .id("add-site")
            .track_focus(&self.focus)
            .size_full()
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                if event.keystroke.key == "escape" {
                    this.close(true, window, cx);
                }
            }))
            .child(
                div()
                    .size_full()
                    .p(px(18.))
                    .flex()
                    .flex_col()
                    .gap(px(10.))
                    .rounded(px(RADIUS))
                    .bg(gpui::linear_gradient(
                        180.,
                        gpui::linear_color_stop(style::color(style::POPOVER).opacity(if dark { 0.22 } else { 0.30 }), 0.),
                        gpui::linear_color_stop(style::color(style::POPOVER).opacity(if dark { 0.40 } else { 0.48 }), 1.),
                    ))
                    .border_1()
                    .border_color(hsla(0., 0., 1., if dark { 0.14 } else { 0.55 }))
                    .text_color(style::text())
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(8.))
                            .text_size(px(15.))
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .child(sized_icon("icons/star.svg", style::accent(), 15.))
                            .child("Nuovo preferito"),
                    )
                    .child(field(&self.name, false))
                    .child(field(&self.address, self.wrong))
                    .child(
                        div()
                            .mt(px(2.))
                            .flex()
                            .justify_end()
                            .gap(px(8.))
                            .child(
                                div()
                                    .id("add-site-cancel")
                                    .h(px(32.))
                                    .px(px(16.))
                                    .flex()
                                    .items_center()
                                    .rounded_full()
                                    .bg(style::veil(0.08))
                                    .cursor_pointer()
                                    .hover(|button| button.bg(style::veil(0.13)))
                                    .text_size(px(13.))
                                    .on_click(cx.listener(|this, _, window, cx| this.close(true, window, cx)))
                                    .child("Annulla"),
                            )
                            .child(
                                div()
                                    .id("add-site-add")
                                    .h(px(32.))
                                    .px(px(16.))
                                    .flex()
                                    .items_center()
                                    .rounded_full()
                                    .bg(style::accent())
                                    .cursor_pointer()
                                    .hover(|button| button.opacity(0.9))
                                    .text_size(px(13.))
                                    .font_weight(gpui::FontWeight::SEMIBOLD)
                                    .text_color(gpui::white())
                                    .on_click(cx.listener(|this, _, window, cx| this.add(window, cx)))
                                    .child("Aggiungi"),
                            ),
                    ),
            )
    }
}
