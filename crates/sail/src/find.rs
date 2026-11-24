//! The find bar (⌘F): a strip at the top of the page panel, as Safari's
//! find banner. WebKit finds, selects and flashes each match; the bar
//! counts them and steps through them with Return, ⇧Return, ⌘G and ⌘⇧G.
//!
//! It lives in the browser window rather than in an overlay window: the
//! keyboard stays in the window, and GPUI draws a small child window only
//! once (see the handoff).

use gpui::{
    AnimationExt,
    Context, Entity, InteractiveElement, IntoElement, MouseButton, ParentElement, Render,
    SharedString, Styled, Subscription, WeakEntity, Window, div,
    prelude::*, px,
};
use gpui_component::input::{Input, InputEvent, InputState};

use crate::browser::{AddressEscape, Browser};
use crate::style;
use crate::widgets::icon;

/// The strip's height, which the page gives up while it shows.
pub const HEIGHT: f32 = 44.;

pub struct FindBar {
    browser: WeakEntity<Browser>,
    input: Entity<InputState>,
    /// Matches in the page, once counted.
    count: Option<usize>,
    /// Whether WebKit found the text, once it answered.
    found: Option<bool>,
    _subscriptions: Vec<Subscription>,
}

impl FindBar {
    pub fn new(
        browser: WeakEntity<Browser>,
        query: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("Cerca nella pagina")
                .default_value(query)
        });
        let subscriptions = vec![cx.subscribe_in(&input, window, Self::on_input)];
        Self {
            browser,
            input,
            count: None,
            found: None,
            _subscriptions: subscriptions,
        }
    }

    /// Takes the keyboard, the text selected, for a new ⌘F.
    pub fn focus(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.input.update(cx, |input, cx| {
            input.focus(window, cx);
            input.select_all(window, cx);
        });
    }

    fn on_input(
        &mut self,
        _: &Entity<InputState>,
        event: &InputEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            InputEvent::Change => self.search(false, true, window, cx),
            InputEvent::PressEnter { shift, .. } => self.search(*shift, false, window, cx),
            InputEvent::Focus | InputEvent::Blur => {}
        }
    }

    /// Finds the text in the bar; `fresh` starts again from the top, as
    /// when the text changed.
    fn search(&mut self, backwards: bool, fresh: bool, _: &mut Window, cx: &mut Context<Self>) {
        let text = self.input.read(cx).value().to_string();
        if text.trim().is_empty() {
            self.count = None;
            self.found = None;
        }
        cx.notify();
        if let Some(browser) = self.browser.upgrade() {
            browser.update(cx, |browser, cx| browser.find_in_page(text, backwards, fresh, cx));
        }
    }

    /// What the page answered for the text in the bar.
    pub fn show_result(&mut self, found: Option<bool>, count: Option<usize>, cx: &mut Context<Self>) {
        if found.is_some() {
            self.found = found;
        }
        if count.is_some() {
            self.count = count;
        }
        cx.notify();
    }

    fn close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(browser) = self.browser.upgrade() {
            browser.update(cx, |browser, cx| browser.close_find(true, window, cx));
        }
    }

    fn status(&self) -> Option<SharedString> {
        match (self.found, self.count) {
            (Some(false), _) | (_, Some(0)) => Some("Nessun risultato".into()),
            (_, Some(1)) => Some("1 risultato".into()),
            (_, Some(count)) => Some(format!("{count} risultati").into()),
            _ => None,
        }
    }
}

impl Render for FindBar {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let status = self.status();
        let nothing = self.found == Some(false) || self.count == Some(0);
        let button = |id: &'static str, path: &'static str| {
            div()
                .id(id)
                .size(px(26.))
                .flex_none()
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(7.))
                .cursor_pointer()
                .hover(|button| button.bg(style::veil(0.08)))
                .active(|button| button.bg(style::veil(0.14)))
                .child(icon(path, style::muted()))
        };
        div()
            .h(px(HEIGHT))
            .flex_none()
            .pl(px(14.))
            .pr(px(8.))
            .flex()
            .items_center()
            .gap(px(6.))
            .border_b_1()
            .border_color(style::veil(0.07))
            .bg(style::color(style::POPOVER))
            .text_size(px(13.))
            .text_color(style::text())
            .on_action(cx.listener(|this, _: &AddressEscape, window, cx| this.close(window, cx)))
            .child(icon("icons/search.svg", style::muted()))
            .child(
                div()
                    .w(px(280.))
                    .flex_none()
                    .h(px(28.))
                    .px(px(8.))
                    .flex()
                    .items_center()
                    .rounded(px(7.))
                    .bg(style::veil(0.07))
                    .child(Input::new(&self.input).appearance(false).cleanable(false)),
            )
            .children(status.map(|status| {
                div()
                    .flex_none()
                    .ml(px(4.))
                    .text_size(px(11.5))
                    .text_color(if nothing { style::danger() } else { style::faint_text() })
                    .child(status)
            }))
            .child(div().flex_1())
            .child(
                button("find-previous", "icons/chevron-up.svg").on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, _, window, cx| this.search(true, false, window, cx)),
                ),
            )
            .child(
                button("find-next", "icons/chevron-down.svg").on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, _, window, cx| this.search(false, false, window, cx)),
                ),
            )
            .child(
                button("find-close", "icons/x.svg").on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, _, window, cx| this.close(window, cx)),
                ),
            )
            // It opens downwards, pushing the page.
            .with_animation("find-in", crate::motion::quick_entrance(), |bar, delta| {
                bar.h(px(HEIGHT * delta)).opacity(delta).overflow_hidden()
            })
    }
}
