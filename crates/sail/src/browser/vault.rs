//! What Sail keeps for the author, in a window of glass over the page:
//! the extensions (each with its icon, its name and a switch to turn it
//! off without removing it) and the passwords kept in the system's keychain
//! (each to show, copy or forget).

use std::time::Instant;

use gpui::{
    AnyElement, AnyWindowHandle, AppContext, Bounds, Context, FocusHandle, Focusable, InteractiveElement, IntoElement,
    KeyDownEvent, ParentElement, Render, SharedString, StatefulInteractiveElement, Styled, Subscription, WeakEntity, Window, div, hsla,
    img, point, prelude::*, px,
};

use super::Browser;
use crate::style;
use crate::widgets::sized_icon;
use crate::{extensions, overlay};

const WIDTH: f32 = 440.;
const HEIGHT: f32 = 520.;
const RADIUS: f32 = 26.;

/// Which list is in view.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Shelf {
    Extensions,
    Passwords,
}

impl Shelf {
    pub fn named(name: &str) -> Self {
        if name.starts_with("pass") { Shelf::Passwords } else { Shelf::Extensions }
    }
}

pub struct VaultWindow {
    browser: WeakEntity<Browser>,
    parent: AnyWindowHandle,
    focus: FocusHandle,
    shelf: Shelf,
    frosted: Option<bool>,
    was_active: bool,
    closed: bool,
    _subscriptions: Vec<Subscription>,
}

impl Focusable for VaultWindow {
    fn focus_handle(&self, _: &gpui::App) -> FocusHandle {
        self.focus.clone()
    }
}

impl VaultWindow {
    fn new(browser: WeakEntity<Browser>, parent: AnyWindowHandle, shelf: Shelf, window: &mut Window, cx: &mut Context<Self>) -> Self {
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
            browser,
            parent,
            focus,
            shelf,
            frosted: None,
            was_active: false,
            closed: false,
            _subscriptions: subscriptions,
        }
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
                browser.update(cx, |browser, cx| browser.vault_closed(cx));
            }
        });
    }

    fn show_shelf(&mut self, shelf: Shelf, cx: &mut Context<Self>) {
        self.shelf = shelf;
        cx.notify();
    }

    fn render_extensions(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let listed = extensions::listed(cx);
        if listed.is_empty() {
            return vec![quiet("Nessuna estensione. Si installano dal Chrome Web Store, dalle impostazioni.")];
        }
        listed
            .into_iter()
            .enumerate()
            .map(|(index, extension)| {
                let (id, on) = (extension.id.clone(), extension.on);
                let icon: AnyElement = match extension.icon {
                    Some(path) => img(path).size(px(34.)).rounded(px(9.)).into_any_element(),
                    None => div()
                        .size(px(34.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded(px(9.))
                        .bg(style::veil(0.10))
                        .child(sized_icon("icons/puzzle.svg", style::muted(), 16.))
                        .into_any_element(),
                };
                row(index)
                    .child(div().flex_none().when(!on, |icon| icon.opacity(0.5)).child(icon))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .text_ellipsis()
                            .text_size(px(14.))
                            .text_color(if on { style::text() } else { style::muted() })
                            .child(SharedString::from(extension.name)),
                    )
                    .child(
                        switch(("extension-switch", index), on).on_click(cx.listener(move |_, _, _, cx| {
                            extensions::set_enabled(&id, !on, cx);
                            cx.notify();
                        })),
                    )
                    .into_any_element()
            })
            .collect()
    }

    /// The passwords are not shown here any more: they live in the
    /// settings, behind Touch ID or the Mac's password.
    fn render_passwords(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        vec![
            div()
                .p(px(24.))
                .flex()
                .flex_col()
                .items_center()
                .gap(px(10.))
                .child(
                    div()
                        .size(px(46.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded_full()
                        .bg(style::accent().opacity(0.16))
                        .child(sized_icon("icons/lock.svg", style::accent(), 20.)),
                )
                .child(div().text_size(px(14.5)).font_weight(gpui::FontWeight::SEMIBOLD).child("Le password sono protette"))
                .child(div().text_size(px(12.)).text_color(style::faint_text()).child(format!("{} salvate, nelle impostazioni.", crate::passwords::all().len())))
                .child(
                    div()
                        .id("vault-open-passwords")
                        .mt(px(4.))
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
                        .on_click(cx.listener(|_, _, _, cx| crate::settings_window::open_page("password", cx)))
                        .child("Apri le password"),
                )
                .into_any_element(),
        ]
    }
}

/// A row of a list.
fn row(index: usize) -> gpui::Stateful<gpui::Div> {
    div()
        .id(("vault-row", index))
        .min_h(px(56.))
        .px(px(14.))
        .flex()
        .items_center()
        .gap(px(12.))
        .border_b_1()
        .border_color(style::veil(0.07))
}

/// A switch, as Zephium's and macOS's.
fn switch(id: impl Into<gpui::ElementId>, on: bool) -> gpui::Stateful<gpui::Div> {
    div()
        .id(id)
        .flex_none()
        .w(px(44.))
        .h(px(26.))
        .p(px(3.))
        .flex()
        .when(on, |switch| switch.justify_end())
        .rounded_full()
        .cursor_pointer()
        .bg(if on { style::accent() } else { style::veil(0.18) })
        .child(div().size(px(20.)).rounded_full().bg(gpui::white()).shadow_sm())
}

fn quiet(text: impl Into<gpui::SharedString>) -> AnyElement {
    let text: gpui::SharedString = text.into();
    div().p(px(18.)).text_size(px(12.5)).text_color(style::faint_text()).child(text).into_any_element()
}

impl Browser {
    /// The extensions or the passwords, in a window of glass over the page.
    pub(super) fn show_vault(&mut self, shelf: Shelf, window: &mut Window, cx: &mut Context<Self>) {
        if self.vault.is_some() || self.vault_closed.is_some_and(|at| at.elapsed().as_millis() < 300) {
            return;
        }
        let page = self.page_rect(window, cx);
        let rect = Bounds {
            origin: point(page.left() + (page.size.width - px(WIDTH)) / 2., page.top() + px(80.)),
            size: gpui::size(px(WIDTH), px(HEIGHT)),
        };
        let browser = cx.entity().downgrade();
        let parent = self.window;
        self.vault = overlay::open_over(window, self.host, rect, true, false, cx, move |window, cx| {
            cx.new(|cx| VaultWindow::new(browser, parent, shelf, window, cx))
        });
        cx.notify();
    }

    pub fn vault_closed(&mut self, cx: &mut Context<Self>) {
        self.vault = None;
        self.vault_closed = Some(Instant::now());
        cx.notify();
    }

    pub(in crate::browser) fn on_show_vault(&mut self, action: &super::ShowVault, window: &mut Window, cx: &mut Context<Self>) {
        self.show_vault(Shelf::named(&action.0), window, cx);
    }
}

impl Render for VaultWindow {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let dark = !style::is_light();
        if self.frosted != Some(dark) {
            self.frosted = Some(dark);
            let size = window.viewport_size();
            overlay::frost(window, &[(Bounds { origin: point(px(0.), px(0.)), size }, RADIUS)]);
        }
        let shelf = self.shelf;
        let rows = match shelf {
            Shelf::Extensions => self.render_extensions(cx),
            Shelf::Passwords => self.render_passwords(cx),
        };
        let tab = |id: &'static str, label: &'static str, which: Shelf, cx: &mut Context<Self>| {
            let on = shelf == which;
            div()
                .id(id)
                .flex_1()
                .h(px(30.))
                .flex()
                .items_center()
                .justify_center()
                .rounded_full()
                .cursor_pointer()
                .text_size(px(12.5))
                .text_color(if on { style::text() } else { style::muted() })
                .when(on, |tab| tab.bg(style::veil(0.14)).shadow_sm())
                .on_click(cx.listener(move |this, _, _, cx| this.show_shelf(which, cx)))
                .child(label)
        };
        div()
            .id("vault")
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
                    .p(px(14.))
                    .flex()
                    .flex_col()
                    .gap(px(10.))
                    .rounded(px(RADIUS))
                    .bg(gpui::linear_gradient(
                        180.,
                        gpui::linear_color_stop(style::glass_tint(if dark { 0.22 } else { 0.30 }), 0.),
                        gpui::linear_color_stop(style::glass_tint(if dark { 0.40 } else { 0.48 }), 1.),
                    ))
                    .border_1()
                    .border_color(hsla(0., 0., 1., if dark { 0.14 } else { 0.55 }))
                    .text_color(style::text())
                    .child(
                        div()
                            .p(px(3.))
                            .flex()
                            .gap(px(3.))
                            .rounded_full()
                            .bg(style::veil(0.06))
                            .child(tab("vault-extensions", "Estensioni", Shelf::Extensions, cx))
                            .child(tab("vault-passwords", "Password", Shelf::Passwords, cx)),
                    )
                    .child(
                        div()
                            .id("vault-list")
                            .flex_1()
                            .min_h_0()
                            .overflow_y_scroll()
                            .rounded(px(18.))
                            .bg(style::veil(0.04))
                            .children(rows),
                    )
                    .child(div().px(px(6.)).text_size(px(11.)).text_color(style::faint_text()).child(match shelf {
                        Shelf::Extensions => "Spenta, un'estensione resta installata ma non entra nelle pagine.".to_string(),
                        Shelf::Passwords => "Per vederle serve Touch ID o la password del Mac.".to_string(),
                    })),
            )
    }
}
