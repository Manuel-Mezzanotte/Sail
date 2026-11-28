//! A favorite added or changed in a small window of glass over the page:
//! its picture (the site's icon, or one of the author's), its name and its
//! address; changing one, also «Elimina». From the + after the new tab's
//! favorites, their «…», the sidebar's right click and the settings.

use std::path::PathBuf;
use std::time::Instant;

use gpui::{
    AnyWindowHandle, AppContext, Bounds, Context, Entity, FocusHandle, Focusable, InteractiveElement, IntoElement,
    KeyDownEvent, ParentElement, PathPromptOptions, Render, StatefulInteractiveElement, Styled, Subscription, WeakEntity,
    Window, div, hsla, point, prelude::*, px,
};
use gpui_component::input::{Input, InputEvent, InputState};

use super::Browser;
use crate::library::FavoriteId;
use crate::services::Favicons;
use crate::widgets::{big_site_icon, sized_icon};
use crate::{overlay, style};

const WIDTH: f32 = 400.;
const HEIGHT_ADD: f32 = 284.;
const HEIGHT_EDIT: f32 = 284.;
const RADIUS: f32 = 24.;

/// The picture the window will keep.
#[derive(Clone, PartialEq)]
enum Picture {
    /// As it is now.
    Kept,
    /// The site's own icon.
    Site,
    /// A picture of the author's, chosen just now.
    Chosen(PathBuf),
}

pub struct AddSiteWindow {
    browser: WeakEntity<Browser>,
    parent: AnyWindowHandle,
    focus: FocusHandle,
    /// The favorite being changed; none when adding one.
    editing: Option<FavoriteId>,
    name: Entity<InputState>,
    address: Entity<InputState>,
    picture: Picture,
    /// The address could not be read.
    wrong: bool,
    /// macOS's panel is open to choose a picture: the window stays open.
    choosing: bool,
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
    fn new(browser: WeakEntity<Browser>, parent: AnyWindowHandle, editing: Option<FavoriteId>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let favorite = editing.and_then(|id| crate::library::favorite(id, cx));
        let (name_now, url_now) = favorite.as_ref().map(|favorite| (favorite.label(), favorite.url.clone())).unwrap_or_default();
        let name = cx.new(|cx| InputState::new(window, cx).placeholder("Nome").default_value(name_now));
        let address = cx.new(|cx| InputState::new(window, cx).placeholder("Indirizzo, es. github.com").default_value(url_now));
        let first = if editing.is_some() { name.clone() } else { address.clone() };
        first.update(cx, |input, cx| input.focus(window, cx));
        let subscriptions = vec![
            cx.observe_window_activation(window, |this, window, cx| {
                if window.is_window_active() {
                    this.was_active = true;
                } else if this.was_active && !this.choosing {
                    this.close(true, window, cx);
                }
            }),
            cx.subscribe_in(&address, window, |this, _, event: &InputEvent, window, cx| match event {
                InputEvent::PressEnter { .. } => this.save(window, cx),
                InputEvent::Change => {
                    this.wrong = false;
                    cx.notify();
                }
                _ => {}
            }),
            cx.subscribe_in(&name, window, |this, _, event: &InputEvent, window, cx| {
                if let InputEvent::PressEnter { .. } = event {
                    this.save(window, cx);
                }
            }),
        ];
        Self {
            browser,
            parent,
            focus: cx.focus_handle(),
            editing,
            name,
            address,
            picture: Picture::Kept,
            wrong: false,
            choosing: false,
            frosted: None,
            was_active: false,
            closed: false,
            _subscriptions: subscriptions,
        }
    }

    /// A picture of the author's, from macOS's panel.
    fn choose_picture(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.choosing = true;
        let chosen = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("Usa come icona".into()),
        });
        let handle = window.window_handle();
        cx.spawn(async move |this, cx| {
            let picked = chosen.await.ok().and_then(Result::ok).flatten().and_then(|paths| paths.into_iter().next());
            let _ = this.update(cx, |this, cx| {
                this.choosing = false;
                if let Some(path) = picked {
                    this.picture = Picture::Chosen(path);
                }
                cx.notify();
            });
            let _ = handle.update(cx, |_, window, _| window.activate_window());
        })
        .detach();
    }

    fn save(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let written = self.address.read(cx).value().to_string();
        let Some(url) = crate::library::site_address(&written) else {
            self.wrong = true;
            cx.notify();
            return;
        };
        let name = self.name.read(cx).value().trim().to_string();
        let id = match self.editing {
            Some(id) => id,
            None => {
                let title = if name.is_empty() { crate::widgets::pretty_url(&url) } else { name.clone() };
                crate::library::add_favorite(url.clone(), title, cx)
            }
        };
        let favorite = crate::library::favorite(id, cx);
        // A name equal to the page's title is no name of the author's.
        let name = Some(name).filter(|name| !name.is_empty() && favorite.as_ref().is_none_or(|favorite| *name != favorite.title));
        let kept_icon = favorite.and_then(|favorite| favorite.icon);
        match self.picture.clone() {
            Picture::Kept => crate::library::edit_favorite(id, name, url, kept_icon, cx),
            Picture::Site => crate::library::edit_favorite(id, name, url, None, cx),
            Picture::Chosen(path) => {
                // Made a small PNG in the background; the favorite takes it
                // when it is ready.
                let out = crate::library::favorite_icons().join(format!("{id}-{}.png", crate::services::now_seconds()));
                let work = cx.background_executor().spawn(async move {
                    std::process::Command::new("/usr/bin/sips")
                        .args(["-s", "format", "png", "-Z", "128"])
                        .arg(&path)
                        .arg("--out")
                        .arg(&out)
                        .output()
                        .is_ok_and(|output| output.status.success())
                        .then_some(out)
                });
                cx.spawn(async move |_, cx| {
                    let made = work.await;
                    cx.update(|cx| crate::library::edit_favorite(id, name, url, made.or(kept_icon), cx));
                })
                .detach();
            }
        }
        self.close(true, window, cx);
    }

    fn delete(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(id) = self.editing {
            crate::library::remove_favorite(id, cx);
        }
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

    /// The picture as it will be kept.
    fn picture_now(&self, cx: &gpui::App) -> Option<PathBuf> {
        let favorite = self.editing.and_then(|id| crate::library::favorite(id, cx));
        let site = || {
            let written = self.address.read(cx).value().to_string();
            crate::library::site_address(&written).and_then(|url| Favicons::for_page(cx, &url))
        };
        match &self.picture {
            Picture::Chosen(path) => Some(path.clone()),
            Picture::Site => site(),
            Picture::Kept => favorite.and_then(|favorite| favorite.icon).filter(|icon| icon.exists()).or_else(site),
        }
    }

    fn own_picture(&self, cx: &gpui::App) -> bool {
        match &self.picture {
            Picture::Chosen(_) => true,
            Picture::Site => false,
            Picture::Kept => self.editing.and_then(|id| crate::library::favorite(id, cx)).is_some_and(|favorite| favorite.icon.is_some()),
        }
    }
}

impl Browser {
    /// The small window to add a favorite, or to change one, over the page.
    pub(super) fn show_site_window(&mut self, editing: Option<FavoriteId>, window: &mut Window, cx: &mut Context<Self>) {
        if self.add_site.is_some() || self.add_site_closed.is_some_and(|at| at.elapsed().as_millis() < 300) {
            return;
        }
        let height = if editing.is_some() { HEIGHT_EDIT } else { HEIGHT_ADD };
        let page = self.page_rect(window, cx);
        let rect = Bounds {
            origin: point(page.left() + (page.size.width - px(WIDTH)) / 2., page.top() + page.size.height * 0.30),
            size: gpui::size(px(WIDTH), px(height)),
        };
        let browser = cx.entity().downgrade();
        let parent = self.window;
        self.add_site = overlay::open_over(window, self.host, rect, true, false, cx, move |window, cx| {
            cx.new(|cx| AddSiteWindow::new(browser, parent, editing, window, cx))
        });
        cx.notify();
    }

    pub(super) fn show_add_site(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.show_site_window(None, window, cx);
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
        let editing = self.editing.is_some();
        let label = self.name.read(cx).value().to_string();
        let picture = self.picture_now(cx);
        let own = self.own_picture(cx);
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
        let small_button = |id: &'static str, label: &'static str| {
            div()
                .id(id)
                .h(px(28.))
                .px(px(12.))
                .flex()
                .items_center()
                .rounded_full()
                .bg(style::veil(0.08))
                .cursor_pointer()
                .hover(|button| button.bg(style::veil(0.13)))
                .text_size(px(12.))
                .child(label)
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
                    .gap(px(12.))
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
                            .child(if editing { "Modifica preferito" } else { "Nuovo preferito" }),
                    )
                    // The picture, and where it comes from.
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(12.))
                            .child(
                                div()
                                    .size(px(52.))
                                    .flex_none()
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .rounded(px(14.))
                                    .bg(style::veil(0.07))
                                    .border_1()
                                    .border_color(style::veil(0.10))
                                    .child(big_site_icon(picture, label.into())),
                            )
                            .child(
                                small_button("site-picture", "Cambia icona…")
                                    .on_click(cx.listener(|this, _, window, cx| this.choose_picture(window, cx))),
                            )
                            .when(own, |row| {
                                row.child(small_button("site-picture-reset", "Icona del sito").on_click(cx.listener(|this, _, _, cx| {
                                    this.picture = Picture::Site;
                                    cx.notify();
                                })))
                            }),
                    )
                    .child(field(&self.name, false))
                    .child(field(&self.address, self.wrong))
                    .child(div().flex_1())
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(8.))
                            .when(editing, |row| {
                                row.child(
                                    div()
                                        .id("site-delete")
                                        .h(px(32.))
                                        .px(px(14.))
                                        .flex()
                                        .items_center()
                                        .gap(px(6.))
                                        .rounded_full()
                                        .cursor_pointer()
                                        .hover(|button| button.bg(style::danger().opacity(0.14)))
                                        .text_size(px(13.))
                                        .text_color(style::danger())
                                        .on_click(cx.listener(|this, _, window, cx| this.delete(window, cx)))
                                        .child(sized_icon("icons/trash.svg", style::danger(), 13.))
                                        .child("Elimina"),
                                )
                            })
                            .child(div().flex_1())
                            .child(
                                div()
                                    .id("site-cancel")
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
                                    .id("site-save")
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
                                    .on_click(cx.listener(|this, _, window, cx| this.save(window, cx)))
                                    .child(if editing { "Salva" } else { "Aggiungi" }),
                            ),
                    ),
            )
    }
}
