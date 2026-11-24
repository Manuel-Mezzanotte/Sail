//! Peek, as Zen calls it Glance: a link clicked with ⌥ opens in a card
//! over the page, to read and close, or to keep as a tab. The card is an
//! overlay window (see `overlay.rs`) with a page of its own inside.

use std::rc::Rc;

use futures::StreamExt;
use futures::channel::mpsc;
use gpui::{
    AnimationExt, AnyWindowHandle, Context, InteractiveElement, IntoElement, MouseButton, ParentElement, Render, SharedString,
    StatefulInteractiveElement, Styled, WeakEntity, Window, canvas, div, hsla, px,
};
use sail_webkit::{WebEvent, WebView};

use crate::browser::Browser;
use crate::widgets::{icon, pretty_url};
use crate::{motion, overlay, style};

pub struct Peek {
    browser: WeakEntity<Browser>,
    /// The browser's window, to open the kept page in.
    parent: AnyWindowHandle,
    web: Option<Rc<WebView>>,
    url: String,
    title: String,
    loading: bool,
}

impl Peek {
    pub fn new(
        browser: WeakEntity<Browser>,
        parent: AnyWindowHandle,
        url: String,
        profile: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let (events, mut incoming) = mpsc::unbounded::<WebEvent>();
        let web = overlay::ns_view(window).map(|host| {
            let web = Rc::new(WebView::new(
                sail_core::new_tab_id(),
                host,
                Rc::new(move |event| {
                    let _ = events.unbounded_send(event);
                }),
                profile.as_deref(),
            ));
            web.load(&url);
            web
        });
        cx.spawn_in(window, async move |this, cx| {
            while let Some(event) = incoming.next().await {
                if this.update_in(cx, |peek, window, cx| peek.on_event(event, window, cx)).is_err() {
                    break;
                }
            }
        })
        .detach();
        Self { browser, parent, web, title: String::new(), url, loading: true }
    }

    fn on_event(&mut self, event: WebEvent, window: &mut Window, cx: &mut Context<Self>) {
        match event {
            WebEvent::Changed(_) => {
                if let Some(web) = &self.web {
                    self.title = web.title().unwrap_or_default();
                    if let Some(url) = web.url() {
                        self.url = url;
                    }
                    self.loading = web.is_loading();
                }
            }
            // A link of the glanced page, with ⌥ or ⌘, stays in the card.
            WebEvent::Peek(url) | WebEvent::OpenTab { url, .. } => {
                if let Some(web) = &self.web {
                    web.load(&url);
                }
            }
            WebEvent::CloseRequested(_) => self.close(window, cx),
            _ => {}
        }
        cx.notify();
    }

    fn close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.web = None;
        let _ = self.browser.update(cx, |browser, cx| browser.peek_closed(cx));
        window.remove_window();
    }

    /// Keeps the glanced page as a tab of the window.
    fn keep(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let url = self.url.clone();
        let browser = self.browser.clone();
        self.close(window, cx);
        let _ = self.parent.update(cx, |_, window, cx| {
            let _ = browser.update(cx, |browser, cx| browser.open_kept_peek(url, window, cx));
        });
    }
}

impl Render for Peek {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let web = self.web.clone();
        let title: SharedString = if self.title.is_empty() { pretty_url(&self.url).into() } else { self.title.clone().into() };
        div()
            .id("peek")
            .size_full()
            .relative()
            .text_color(style::text())
            .on_key_down(cx.listener(|this, event: &gpui::KeyDownEvent, window, cx| {
                if event.keystroke.key == "escape" {
                    this.close(window, cx);
                }
            }))
            // The page behind, dimmed; a click there closes the card.
            .child(
                div()
                    .id("peek-scrim")
                    .absolute()
                    .inset_0()
                    .rounded(px(10.))
                    .bg(hsla(222. / 360., 0.55, 0.03, 0.5))
                    .on_mouse_down(MouseButton::Left, cx.listener(|this, _, window, cx| this.close(window, cx))),
            )
            .child(
                div()
                    .absolute()
                    .inset_0()
                    .p(px(28.))
                    .flex()
                    .child(
                        div()
                            .id("peek-card")
                            .flex_1()
                            .flex()
                            .flex_col()
                            .rounded(px(14.))
                            .border_1()
                            .border_color(style::veil(0.10))
                            .bg(style::color(style::PANEL))
                            .shadow_2xl()
                            .overflow_hidden()
                            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                            .child(
                                div()
                                    .h(px(40.))
                                    .flex_none()
                                    .px(px(12.))
                                    .flex()
                                    .items_center()
                                    .gap(px(10.))
                                    .text_size(px(12.5))
                                    .child(
                                        div()
                                            .flex_1()
                                            .min_w_0()
                                            .overflow_hidden()
                                            .whitespace_nowrap()
                                            .text_ellipsis()
                                            .text_color(style::muted())
                                            .child(title),
                                    )
                                    .child(
                                        div()
                                            .id("peek-keep")
                                            .h(px(26.))
                                            .px(px(10.))
                                            .flex()
                                            .items_center()
                                            .rounded(px(7.))
                                            .bg(style::veil(0.07))
                                            .cursor_pointer()
                                            .hover(|button| button.bg(style::veil(0.11)))
                                            .active(|button| button.bg(style::veil(0.16)))
                                            .on_click(cx.listener(|this, _, window, cx| this.keep(window, cx)))
                                            .child("Apri in una scheda"),
                                    )
                                    .child(
                                        div()
                                            .id("peek-close")
                                            .size(px(26.))
                                            .flex()
                                            .items_center()
                                            .justify_center()
                                            .rounded(px(7.))
                                            .cursor_pointer()
                                            .hover(|button| button.bg(style::veil(0.10)))
                                            .active(|button| button.bg(style::veil(0.16)))
                                            .on_click(cx.listener(|this, _, window, cx| this.close(window, cx)))
                                            .child(icon("icons/x.svg", style::muted())),
                                    ),
                            )
                            .child(
                                canvas(
                                    move |bounds, _, _| {
                                        if let Some(web) = &web {
                                            web.set_frame(
                                                f64::from(f32::from(bounds.origin.x)),
                                                f64::from(f32::from(bounds.origin.y)),
                                                f64::from(f32::from(bounds.size.width)),
                                                f64::from(f32::from(bounds.size.height)),
                                            );
                                            web.set_visible(true);
                                        }
                                    },
                                    |_, _, _, _| {},
                                )
                                .flex_1(),
                            ),
                    )
                    .with_animation("peek-in", motion::quick_entrance(), |card, delta| {
                        card.opacity(delta).pt(px(28. + 12. * (1. - delta)))
                    }),
            )
    }
}
