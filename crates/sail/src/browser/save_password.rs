//! «Salvare la password?», as Chrome's bubble: a small window of glass at
//! the top right of the page, where it covers no login form, after a page
//! sent a name and a password. It shows the site, the name and the password
//! (hidden; the eye shows it), and offers «Salva» (or «Aggiorna», when the
//! site already has another password for that name), «Non ora» and «Mai
//! per questo sito», after which Sail never asks there again. It does not
//! take the keyboard from the page.

use std::time::Duration;

use gpui::{
    AppContext, Bounds, Context, InteractiveElement, IntoElement, ParentElement, Render, SharedString, StatefulInteractiveElement, Styled,
    WeakEntity, Window, div, hsla, point, prelude::*, px,
};

use super::Browser;
use crate::services::Favicons;
use crate::widgets::{site_icon, sized_icon};
use crate::{overlay, passwords, settings, style};

const WIDTH: f32 = 340.;
const HEIGHT: f32 = 232.;
const RADIUS: f32 = 22.;
/// From the page's top right corner.
const MARGIN: f32 = 14.;
/// How long «Password salvata» stays before the window goes.
const SAVED_FOR: Duration = Duration::from_millis(1400);

/// What the user answers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Choice {
    Save,
    Later,
    Never,
}

impl Choice {
    pub fn named(name: &str) -> Option<Self> {
        match name {
            "save" | "salva" => Some(Self::Save),
            "later" | "non-ora" => Some(Self::Later),
            "never" | "mai" => Some(Self::Never),
            _ => None,
        }
    }
}

pub struct SavePasswordWindow {
    browser: WeakEntity<Browser>,
    host: String,
    user: String,
    password: String,
    /// The site keeps another password for this name.
    update: bool,
    /// The password shows, not its dots.
    shown: bool,
    /// Saved: «Password salvata» for a moment, then the window goes.
    saved: bool,
    frosted: Option<bool>,
    closed: bool,
}

impl SavePasswordWindow {
    fn new(browser: WeakEntity<Browser>, host: String, user: String, password: String, update: bool) -> Self {
        Self { browser, host, user, password, update, shown: false, saved: false, frosted: None, closed: false }
    }

    pub fn choose(&mut self, choice: Choice, window: &mut Window, cx: &mut Context<Self>) {
        if self.saved {
            return;
        }
        match choice {
            Choice::Save => {
                if passwords::save(&self.host, &self.user, &self.password) {
                    self.saved = true;
                    self.shown = false;
                    cx.notify();
                    cx.spawn_in(window, async move |this, cx| {
                        cx.background_executor().timer(SAVED_FOR).await;
                        let _ = this.update_in(cx, |this, window, cx| this.close(window, cx));
                    })
                    .detach();
                    return;
                }
            }
            Choice::Never => {
                let site = self.host.trim_start_matches("www.").to_string();
                settings::update(cx, move |settings| {
                    if !settings.never_save_passwords.contains(&site) {
                        settings.never_save_passwords.push(site);
                    }
                });
            }
            Choice::Later => {}
        }
        self.close(window, cx);
    }

    fn close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if std::mem::replace(&mut self.closed, true) {
            return;
        }
        // Not kept a moment longer than needed.
        self.password.clear();
        window.remove_window();
        // Later: the window may be the one asking (its debug command).
        let browser = self.browser.clone();
        cx.defer(move |cx| {
            if let Some(browser) = browser.upgrade() {
                browser.update(cx, |browser, cx| browser.save_password_closed(cx));
            }
        });
    }
}

impl Browser {
    /// A login form was sent: Sail offers to keep the password, unless it
    /// already has it, the window is private, the user said never for the
    /// site, or saving is off. A new offer takes the place of an open one.
    pub(super) fn offer_to_keep(&mut self, host: String, user: String, password: String, window: &mut Window, cx: &mut Context<Self>) {
        let settings = cx.global::<settings::Settings>();
        let site = host.trim_start_matches("www.").to_string();
        if !settings.save_passwords || self.is_private() || settings.never_save_passwords.contains(&site) || settings.never_save_passwords.contains(&host) {
            return;
        }
        let kept = passwords::password(&host, &user);
        if kept.as_deref() == Some(password.as_str()) {
            return;
        }
        let update = kept.is_some();
        if let Some(open) = self.save_password.take() {
            open.close(cx);
        }
        let page = self.page_rect(window, cx);
        let rect = Bounds {
            origin: point(page.right() - px(WIDTH + MARGIN), page.top() + px(MARGIN)),
            size: gpui::size(px(WIDTH), px(HEIGHT)),
        };
        let browser = cx.entity().downgrade();
        let made = std::rc::Rc::new(std::cell::RefCell::new(None));
        let keep = made.clone();
        self.save_password = overlay::open_over(window, self.host, rect, false, false, cx, move |_, cx| {
            let view = cx.new(|_| SavePasswordWindow::new(browser, host, user, password, update));
            *keep.borrow_mut() = Some(view.downgrade());
            view
        });
        self.save_password_view = made.borrow_mut().take();
        cx.notify();
    }

    pub fn save_password_closed(&mut self, cx: &mut Context<Self>) {
        self.save_password = None;
        self.save_password_view = None;
        cx.notify();
    }

    /// The answer to the open «Salvare la password?», as a click would give
    /// it (for trials without a mouse).
    pub(super) fn answer_save_password(&mut self, choice: Choice, cx: &mut Context<Self>) {
        let (Some(open), Some(view)) = (self.save_password, self.save_password_view.clone()) else { return };
        let _ = open.handle.update(cx, |_, window, cx| {
            if let Some(view) = view.upgrade() {
                view.update(cx, |view, cx| view.choose(choice, window, cx));
            }
        });
    }
}

/// A rounded pill of a button.
fn pill(id: &'static str, label: &'static str) -> gpui::Stateful<gpui::Div> {
    div()
        .id(id)
        .h(px(32.))
        .px(px(15.))
        .flex()
        .items_center()
        .rounded_full()
        .cursor_pointer()
        .text_size(px(13.))
        .child(label)
}

impl Render for SavePasswordWindow {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let dark = !style::is_light();
        if self.frosted != Some(dark) {
            self.frosted = Some(dark);
            let size = window.viewport_size();
            overlay::frost(window, &[(Bounds { origin: point(px(0.), px(0.)), size }, RADIUS)]);
        }
        let site = self.host.trim_start_matches("www.").to_string();
        let icon = Favicons::for_page(cx, &format!("https://{}/", self.host));
        let glass = div()
            .size_full()
            .rounded(px(RADIUS))
            .bg(gpui::linear_gradient(
                180.,
                gpui::linear_color_stop(style::glass_tint(if dark { 0.24 } else { 0.32 }), 0.),
                gpui::linear_color_stop(style::glass_tint(if dark { 0.42 } else { 0.50 }), 1.),
            ))
            .border_1()
            .border_color(hsla(0., 0., 1., if dark { 0.14 } else { 0.55 }))
            .text_color(style::text());
        if self.saved {
            return glass
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .gap(px(10.))
                .child(
                    div()
                        .size(px(46.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded_full()
                        .bg(style::accent().opacity(0.18))
                        .child(sized_icon("icons/check.svg", style::accent(), 22.)),
                )
                .child(div().text_size(px(15.)).font_weight(gpui::FontWeight::SEMIBOLD).child("Password salvata"))
                .child(div().text_size(px(12.)).text_color(style::muted()).child(SharedString::from(format!("Te la propongo su {site}."))))
                .into_any_element();
        }
        let dots: String = "•".repeat(self.password.chars().count().clamp(8, 14));
        let line = |icon: &'static str| {
            div().h(px(40.)).px(px(12.)).flex().items_center().gap(px(10.)).child(div().flex_none().child(sized_icon(icon, style::muted(), 14.)))
        };
        glass
            .p(px(16.))
            .flex()
            .flex_col()
            .gap(px(12.))
            // The site, and the way out.
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(11.))
                    .child(
                        div()
                            .size(px(36.))
                            .flex_none()
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded(px(11.))
                            .bg(style::veil(0.08))
                            .border_1()
                            .border_color(style::veil(0.10))
                            .child(site_icon(icon, style::muted())),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .gap(px(1.))
                            .child(
                                div()
                                    .text_size(px(14.5))
                                    .font_weight(gpui::FontWeight::SEMIBOLD)
                                    .child(if self.update { "Aggiornare la password?" } else { "Salvare la password?" }),
                            )
                            .child(div().overflow_hidden().whitespace_nowrap().text_ellipsis().text_size(px(12.)).text_color(style::muted()).child(SharedString::from(site))),
                    )
                    .child(
                        div()
                            .id("save-password-close")
                            .size(px(26.))
                            .flex_none()
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded_full()
                            .cursor_pointer()
                            .hover(|button| button.bg(style::veil(0.10)))
                            .on_click(cx.listener(|this, _, window, cx| this.choose(Choice::Later, window, cx)))
                            .child(sized_icon("icons/x.svg", style::muted(), 13.)),
                    ),
            )
            // The name and the password.
            .child(
                div()
                    .rounded(px(14.))
                    .bg(style::veil(0.06))
                    .border_1()
                    .border_color(style::veil(0.08))
                    .child(
                        line("icons/user.svg").child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .overflow_hidden()
                                .whitespace_nowrap()
                                .text_ellipsis()
                                .text_size(px(13.))
                                .when(self.user.is_empty(), |name| name.text_color(style::faint_text()))
                                .child(SharedString::from(if self.user.is_empty() { "Senza nome utente".to_string() } else { self.user.clone() })),
                        ),
                    )
                    .child(div().h(px(1.)).mx(px(12.)).bg(style::veil(0.07)))
                    .child(
                        line("icons/key-round.svg")
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .overflow_hidden()
                                    .whitespace_nowrap()
                                    .text_ellipsis()
                                    .text_size(px(13.))
                                    .when(self.shown, |text| text.font_family("Menlo"))
                                    .child(SharedString::from(if self.shown { self.password.clone() } else { dots })),
                            )
                            .child(
                                div()
                                    .id("save-password-eye")
                                    .size(px(26.))
                                    .flex_none()
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .rounded_full()
                                    .cursor_pointer()
                                    .hover(|button| button.bg(style::veil(0.10)))
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.shown = !this.shown;
                                        cx.notify();
                                    }))
                                    .child(sized_icon(if self.shown { "icons/eye-off.svg" } else { "icons/eye.svg" }, style::muted(), 13.)),
                            ),
                    ),
            )
            .child(div().flex_1())
            // The answers.
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .child(
                        pill("save-password-never", "Mai per questo sito")
                            .px(px(10.))
                            .text_size(px(12.))
                            .text_color(style::muted())
                            .hover(|button| button.bg(style::veil(0.08)).text_color(style::text()))
                            .on_click(cx.listener(|this, _, window, cx| this.choose(Choice::Never, window, cx))),
                    )
                    .child(div().flex_1())
                    .child(
                        pill("save-password-later", "Non ora")
                            .bg(style::veil(0.08))
                            .hover(|button| button.bg(style::veil(0.13)))
                            .on_click(cx.listener(|this, _, window, cx| this.choose(Choice::Later, window, cx))),
                    )
                    .child(
                        pill("save-password-save", if self.update { "Aggiorna" } else { "Salva" })
                            .bg(style::accent())
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .text_color(gpui::white())
                            .hover(|button| button.opacity(0.9))
                            .on_click(cx.listener(|this, _, window, cx| this.choose(Choice::Save, window, cx))),
                    ),
            )
            .into_any_element()
    }
}
