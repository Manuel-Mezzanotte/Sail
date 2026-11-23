//! How a browser window looks: the sidebar and the page panel.

use gpui::{
    AnyElement, App, ClickEvent, Context, Hsla, InteractiveElement, IntoElement, MouseButton,
    MouseDownEvent, MouseMoveEvent, MouseUpEvent,
    ParentElement, Render, SharedString, StatefulInteractiveElement, Styled, Window, canvas, div,
    img, linear_color_stop, linear_gradient, prelude::*, px, svg,
};
use gpui_component::input::Input;
use gpui_component::menu::{ContextMenuExt, PopupMenuItem};
use sail_core::TabId;

use super::{Browser, GoBack, GoForward, NewSpace, NewTab, Reload, SpaceId, Tab, ZoomReset, place};
use sail_core::downloads::format_size;

use crate::downloads::{self, Downloads, Item, Status};
use crate::services::Favicons;
use crate::style;

/// Favorites per row.
const FAVORITE_COLUMNS: usize = 3;

impl Render for Browser {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .id("browser")
            .track_focus(&self.focus)
            .size_full()
            .flex()
            .flex_row()
            .bg(linear_gradient(
                180.,
                linear_color_stop(style::color(style::DESK_TOP), 0.),
                linear_color_stop(style::color(style::DESK_BOTTOM), 1.),
            ))
            .text_color(style::text())
            .on_action(cx.listener(Self::on_new_tab))
            .on_action(cx.listener(Self::on_close_tab))
            .on_action(cx.listener(Self::on_focus_address))
            .on_action(cx.listener(Self::on_reload))
            .on_action(cx.listener(Self::on_go_back))
            .on_action(cx.listener(Self::on_go_forward))
            .on_action(cx.listener(Self::on_next_tab))
            .on_action(cx.listener(Self::on_previous_tab))
            .on_action(cx.listener(Self::on_toggle_pip))
            .on_action(cx.listener(Self::on_toggle_favorite))
            .on_action(cx.listener(Self::on_new_space))
            .on_action(cx.listener(Self::on_close_window))
            .on_action(cx.listener(Self::on_next_space))
            .on_action(cx.listener(Self::on_previous_space))
            .on_action(cx.listener(Self::on_suggestion_up))
            .on_action(cx.listener(Self::on_suggestion_down))
            .on_action(cx.listener(Self::on_address_escape))
            .on_action(cx.listener(Self::on_zoom_in))
            .on_action(cx.listener(Self::on_zoom_out))
            .on_action(cx.listener(Self::on_zoom_reset))
            .on_action(cx.listener(Self::on_print))
            .on_action(cx.listener(Self::on_reopen_closed_tab))
            // Dragging the docked video out of the sidebar detaches it; a
            // press without a drag goes back to its tab.
            .on_mouse_move(cx.listener(|this, event: &MouseMoveEvent, window, cx| {
                if this.dock_press.is_some()
                    && event.pressed_button == Some(MouseButton::Left)
                    && event.position.x > px(style::SIDEBAR_WIDTH + 8.)
                {
                    this.pop_out_docked(window, cx);
                }
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, event: &MouseUpEvent, window, cx| {
                    let Some(start) = this.dock_press.take() else { return };
                    let moved = (event.position.x - start.x).abs() + (event.position.y - start.y).abs();
                    if moved < px(6.) {
                        this.return_to_docked(window, cx);
                    }
                    cx.notify();
                }),
            )
            .child(self.render_sidebar(cx))
            .child(self.render_page())
    }
}

impl Browser {
    fn render_sidebar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .relative()
            .w(px(style::SIDEBAR_WIDTH))
            .h_full()
            .flex()
            .flex_col()
            .flex_none()
            .child(self.render_top_row(cx))
            .child(self.render_address())
            .children((!self.suggestions.is_empty()).then(|| self.render_suggestions(cx)))
            .child(
                div()
                    .id("sidebar-scroll")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .px(px(10.))
                    .pb(px(10.))
                    .flex()
                    .flex_col()
                    .children(self.render_favorites(cx))
                    .child(self.render_space_header(cx))
                    .child(self.render_new_tab_row(cx))
                    .children(self.render_tabs(cx)),
            )
            .children(self.docked.map(|_| self.render_dock(cx)))
            .child(self.render_bottom_bar(cx))
            .children(self.downloads_open.then(|| self.render_downloads(cx)))
    }

    fn render_top_row(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let tab = self.active_tab();
        let can_go_back = tab.is_some_and(|tab| tab.can_go_back);
        let can_go_forward = tab.is_some_and(|tab| tab.can_go_forward);
        let opened = tab.is_some_and(Tab::opened);
        let zoom = self.active_zoom();
        let zoomed = opened && (zoom - 1.0).abs() > 0.001;
        div()
            .id("top-row")
            .h(px(style::TOP_ROW))
            .flex_none()
            .flex()
            .items_center()
            .justify_end()
            .gap(px(2.))
            .pr(px(8.))
            .on_mouse_down(MouseButton::Left, |event, window, _| {
                if event.click_count == 2 {
                    window.zoom_window();
                } else {
                    window.start_window_move();
                }
            })
            // The page's zoom, when it is not 100%: a click resets it.
            .when(zoomed, |row| {
                row.child(
                    div()
                        .id("zoom")
                        .h(px(22.))
                        .px(px(7.))
                        .mr(px(2.))
                        .flex()
                        .items_center()
                        .rounded(px(6.))
                        .bg(style::veil(0.07))
                        .text_size(px(11.))
                        .text_color(style::muted())
                        .cursor_pointer()
                        .hover(|pill| pill.bg(style::veil(0.11)).text_color(style::text()))
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.on_zoom_reset(&ZoomReset, window, cx);
                        }))
                        .child(sail_core::sites::zoom_label(zoom)),
                )
            })
            .child(icon_button(
                "back",
                "icons/arrow-left.svg",
                can_go_back,
                cx.listener(|this, _, window, cx| this.on_go_back(&GoBack, window, cx)),
            ))
            .child(icon_button(
                "forward",
                "icons/arrow-right.svg",
                can_go_forward,
                cx.listener(|this, _, window, cx| this.on_go_forward(&GoForward, window, cx)),
            ))
            .child(icon_button(
                "reload",
                "icons/rotate-cw.svg",
                opened,
                cx.listener(|this, _, window, cx| this.on_reload(&Reload, window, cx)),
            ))
    }

    fn render_address(&self) -> impl IntoElement {
        div()
            .mx(px(10.))
            .h(px(34.))
            .flex_none()
            .flex()
            .items_center()
            .px(px(10.))
            .rounded(px(9.))
            .bg(style::veil(0.07))
            .text_size(px(13.))
            .text_color(style::text())
            .child(Input::new(&self.address).appearance(false).cleanable(false))
    }

    fn render_suggestions(&self, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .mx(px(10.))
            .mt(px(4.))
            .p(px(4.))
            .flex_none()
            .flex()
            .flex_col()
            .rounded(px(10.))
            .bg(style::veil(0.05))
            .children(self.suggestions.iter().enumerate().map(|(index, page)| {
                let url = page.url.clone();
                let highlighted = self.highlighted == Some(index);
                let title: SharedString = if page.title.is_empty() {
                    page.url.clone().into()
                } else {
                    page.title.clone().into()
                };
                let shown_url: SharedString = page
                    .url
                    .trim_start_matches("https://")
                    .trim_start_matches("http://")
                    .trim_start_matches("www.")
                    .to_string()
                    .into();
                div()
                    .id(("suggestion", index))
                    .px(px(8.))
                    .py(px(5.))
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .rounded(px(7.))
                    .cursor_pointer()
                    .when(highlighted, |row| row.bg(style::veil(0.10)))
                    .hover(|row| row.bg(style::veil(0.08)))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _, window, cx| {
                            this.load_url(url.clone(), window, cx);
                        }),
                    )
                    .child(site_icon(Favicons::for_page(cx, &page.url), style::faint()))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .child(
                                div()
                                    .text_size(px(12.5))
                                    .text_color(style::text())
                                    .overflow_hidden()
                                    .whitespace_nowrap()
                                    .text_ellipsis()
                                    .child(title),
                            )
                            .child(
                                div()
                                    .text_size(px(11.))
                                    .text_color(style::muted())
                                    .overflow_hidden()
                                    .whitespace_nowrap()
                                    .text_ellipsis()
                                    .child(shown_url),
                            ),
                    )
            }))
    }

    fn render_favorites(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let favorites: Vec<&Tab> = self.favorites().collect();
        if favorites.is_empty() {
            return None;
        }
        let tile_width = (style::SIDEBAR_WIDTH - 20. - 6. * (FAVORITE_COLUMNS as f32 - 1.))
            / FAVORITE_COLUMNS as f32;
        let tiles = favorites.iter().map(|tab| {
            let id = tab.id;
            let active = self.active == Some(id);
            let weak = cx.entity().downgrade();
            div()
                .id(("favorite", id as usize))
                .w(px(tile_width))
                .h(px(46.))
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(11.))
                .cursor_pointer()
                .bg(style::veil(if active { 0.16 } else { 0.06 }))
                .hover(|tile| tile.bg(style::veil(if active { 0.18 } else { 0.10 })))
                .when(tab.asleep() && !active, |tile| tile.opacity(0.75))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, _, window, cx| {
                        this.activate(Some(id), window, cx);
                        this.focus_page(window, cx);
                    }),
                )
                .child(big_site_icon(Favicons::for_page(cx, &tab.url), tab.label()))
                .context_menu(move |menu, _, _| {
                    let unpin = weak.clone();
                    let close = weak.clone();
                    menu.item(PopupMenuItem::new("Togli dai preferiti").on_click(
                        move |_, _, cx| {
                            let _ = unpin.update(cx, |this, cx| this.toggle_favorite(id, cx));
                        },
                    ))
                    .item(PopupMenuItem::new("Chiudi").on_click(move |_, window, cx| {
                        let _ = close.update(cx, |this, cx| this.close_tab(id, window, cx));
                    }))
                })
        });
        Some(
            div()
                .mt(px(12.))
                .flex()
                .flex_wrap()
                .gap(px(6.))
                .children(tiles)
                .into_any_element(),
        )
    }

    fn render_space_header(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let space = self.current_space();
        let id: SpaceId = space.id;
        let can_delete = self.spaces.len() > 1;
        let renaming = self
            .renaming
            .as_ref()
            .filter(|renaming| renaming.space == id)
            .map(|renaming| renaming.input.clone());
        let weak = cx.entity().downgrade();

        div()
            .id("space-header")
            .group("space-header")
            .mt(px(14.))
            .h(px(28.))
            .px(px(10.))
            .flex()
            .items_center()
            .gap(px(6.))
            .text_size(px(12.))
            .font_weight(gpui::FontWeight::SEMIBOLD)
            .text_color(style::muted())
            .child(match renaming {
                Some(input) => div()
                    .flex_1()
                    .text_color(style::text())
                    .child(Input::new(&input).appearance(false).cleanable(false))
                    .into_any_element(),
                None => div()
                    .id("space-name")
                    .flex_1()
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .text_ellipsis()
                    .on_click(cx.listener(move |this, event: &ClickEvent, window, cx| {
                        if event.click_count() == 2 {
                            this.start_rename(id, window, cx);
                        }
                    }))
                    .child(space.name.clone())
                    .into_any_element(),
            })
            .when(can_delete, |header| {
                header.child(
                    div()
                        .id("delete-space")
                        .size(px(20.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded(px(5.))
                        .invisible()
                        .group_hover("space-header", |button| button.visible())
                        .hover(|button| button.bg(style::veil(0.08)))
                        .cursor_pointer()
                        .on_click(move |_, window, cx| {
                            let _ = weak.update(cx, |this, cx| this.delete_space(id, window, cx));
                        })
                        .child(icon("icons/trash.svg", style::faint())),
                )
            })
    }

    fn render_new_tab_row(&self, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .id("new-tab")
            .h(px(32.))
            .flex_none()
            .flex()
            .items_center()
            .gap(px(8.))
            .px(px(10.))
            .rounded(px(8.))
            .text_size(px(13.))
            .text_color(style::muted())
            .hover(|row| row.bg(style::veil(0.05)))
            .cursor_pointer()
            .on_click(cx.listener(|this, _, window, cx| this.on_new_tab(&NewTab, window, cx)))
            .child(icon("icons/plus.svg", style::muted()))
            .child("Nuova scheda")
    }

    fn render_tabs(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let space = self.current_space().id;
        let tabs: Vec<&Tab> = self.space_tabs(space).collect();
        tabs.into_iter()
            .map(|tab| self.render_tab(tab, cx).into_any_element())
            .collect()
    }

    fn render_tab(&self, tab: &Tab, cx: &mut Context<Self>) -> impl IntoElement {
        let id: TabId = tab.id;
        let active = self.active == Some(id);
        let group = SharedString::from(format!("tab-{id}"));
        let indicator = if tab.media.pip {
            Some("icons/picture-in-picture-2.svg")
        } else if tab.media.audible {
            Some("icons/volume-2.svg")
        } else {
            None
        };
        let weak = cx.entity().downgrade();

        div()
            .id(("tab", id as usize))
            .group(group.clone())
            .mt(px(2.))
            .h(px(34.))
            .flex_none()
            .flex()
            .items_center()
            .gap(px(8.))
            .pl(px(10.))
            .pr(px(4.))
            .rounded(px(8.))
            .text_size(px(13.))
            .cursor_pointer()
            .when(active, |row| row.bg(style::veil(0.10)).text_color(style::text()))
            .when(!active, |row| {
                row.text_color(if tab.asleep() { style::faint_text() } else { style::muted() })
                    .hover(|row| row.bg(style::veil(0.05)))
            })
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, _, window, cx| {
                    this.activate(Some(id), window, cx);
                    if this.tab(id).is_some_and(Tab::opened) {
                        this.focus_page(window, cx);
                    }
                }),
            )
            .on_mouse_down(
                MouseButton::Middle,
                cx.listener(move |this, _, window, cx| this.close_tab(id, window, cx)),
            )
            .child(
                div()
                    .size(px(16.))
                    .flex_none()
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(site_icon(
                        Favicons::for_page(cx, &tab.url),
                        if tab.loading { style::accent() } else { style::faint() },
                    )),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .text_ellipsis()
                    .child(tab.label()),
            )
            .children(indicator.map(|path| icon(path, style::muted())))
            .child(
                div()
                    .id(("close", id as usize))
                    .size(px(22.))
                    .flex_none()
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(6.))
                    .invisible()
                    .group_hover(group, |close| close.visible())
                    .when(active, |close| close.visible())
                    .hover(|close| close.bg(style::veil(0.10)))
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .on_click(cx.listener(move |this, _, window, cx| this.close_tab(id, window, cx)))
                    .child(icon("icons/x.svg", style::muted())),
            )
            .context_menu(move |menu, _, _| {
                let pin = weak.clone();
                let close = weak.clone();
                menu.item(PopupMenuItem::new("Aggiungi ai preferiti").on_click(move |_, _, cx| {
                    let _ = pin.update(cx, |this, cx| this.toggle_favorite(id, cx));
                }))
                .item(PopupMenuItem::new("Chiudi scheda").on_click(move |_, window, cx| {
                    let _ = close.update(cx, |this, cx| this.close_tab(id, window, cx));
                }))
            })
    }

    fn render_bottom_bar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let dots = self.spaces.iter().enumerate().map(|(index, space)| {
            let current = index == self.current;
            div()
                .id(("space", space.id as usize))
                .size(px(22.))
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(6.))
                .cursor_pointer()
                .hover(|dot| dot.bg(style::veil(0.07)))
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.switch_space(index, window, cx);
                }))
                .child(
                    div()
                        .size(px(if current { 8. } else { 6. }))
                        .rounded_full()
                        .bg(if current { style::text() } else { style::faint() }),
                )
        });
        let overall = cx.global::<Downloads>().overall();
        let downloads_button = div()
            .id("downloads")
            .size(px(28.))
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(px(2.))
            .rounded(px(7.))
            .cursor_pointer()
            .when(self.downloads_open, |button| button.bg(style::veil(0.08)))
            .hover(|button| button.bg(style::veil(0.07)))
            .on_click(cx.listener(|this, _, _, cx| {
                this.downloads_open = !this.downloads_open;
                cx.notify();
            }))
            .child(icon(
                "icons/arrow-down-to-line.svg",
                if overall.is_some() { style::accent() } else { style::muted() },
            ))
            .children(overall.map(|fraction| {
                div()
                    .w(px(16.))
                    .h(px(2.))
                    .rounded_full()
                    .bg(style::veil(0.12))
                    .child(div().h_full().rounded_full().w(px(16. * fraction)).bg(style::accent()))
            }));
        div()
            .h(px(44.))
            .flex_none()
            .flex()
            .items_center()
            .px(px(12.))
            .gap(px(4.))
            .child(downloads_button)
            .child(div().flex_1())
            .children(dots)
            .child(div().flex_1())
            .child(icon_button(
                "new-space",
                "icons/plus.svg",
                true,
                cx.listener(|this, _, window, cx| this.on_new_space(&NewSpace, window, cx)),
            ))
    }

    /// Recent downloads, above the bottom bar: a click opens the file.
    fn render_downloads(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let items: Vec<Item> = cx.global::<Downloads>().items.iter().take(8).cloned().collect();
        let rows = items.into_iter().map(|item| {
            let id = item.id;
            let path = item.path.clone();
            let reveal_path = item.path.clone();
            let running = item.status == Status::Running;
            let detail: SharedString = match item.status {
                Status::Running => match item.fraction() {
                    Some(fraction) => format!(
                        "{} di {} · {}%",
                        format_size(item.received.max(0) as u64),
                        format_size(item.total.max(0) as u64),
                        (fraction * 100.).round()
                    ),
                    None => format_size(item.received.max(0) as u64),
                },
                Status::Done if !item.exists() => "Spostato o eliminato".into(),
                Status::Done => format_size(item.received.max(0) as u64),
                Status::Failed => "Non riuscito".into(),
            }
            .into();
            let group = SharedString::from(format!("download-{id}"));
            div()
                .id(("download", id as usize))
                .group(group.clone())
                .px(px(8.))
                .py(px(6.))
                .flex()
                .items_center()
                .gap(px(10.))
                .rounded(px(8.))
                .cursor_pointer()
                .hover(|row| row.bg(style::veil(0.07)))
                .on_click(move |_, _, _| {
                    if let Some(path) = &path {
                        downloads::open(path);
                    }
                })
                .child(icon(file_icon(&item.name), style::muted()))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .gap(px(1.))
                        .child(
                            div()
                                .text_size(px(12.5))
                                .text_color(style::text())
                                .overflow_hidden()
                                .whitespace_nowrap()
                                .text_ellipsis()
                                .child(item.name.clone()),
                        )
                        .child(
                            div()
                                .text_size(px(11.))
                                .text_color(if item.status == Status::Failed {
                                    style::danger()
                                } else {
                                    style::muted()
                                })
                                .child(detail),
                        )
                        .children(running.then(|| {
                            let fraction = item.fraction().unwrap_or(0.);
                            div()
                                .mt(px(3.))
                                .h(px(3.))
                                .w_full()
                                .rounded_full()
                                .bg(style::veil(0.10))
                                .child(
                                    div()
                                        .h_full()
                                        .rounded_full()
                                        .w(gpui::relative(fraction))
                                        .bg(style::accent()),
                                )
                        })),
                )
                .child(
                    div()
                        .id(("download-action", id as usize))
                        .size(px(22.))
                        .flex_none()
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded(px(6.))
                        .invisible()
                        .group_hover(group, |button| button.visible())
                        .hover(|button| button.bg(style::veil(0.10)))
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .on_click(move |_, _, cx| {
                            if running {
                                downloads::cancel(id, cx);
                            } else if let Some(path) = &reveal_path {
                                downloads::reveal(path);
                            }
                        })
                        .child(icon(
                            if running { "icons/x.svg" } else { "icons/folder-open.svg" },
                            style::muted(),
                        )),
                )
                .context_menu(move |menu, _, _| {
                    menu.item(PopupMenuItem::new("Togli dall'elenco").on_click(move |_, _, cx| {
                        downloads::forget(id, cx);
                    }))
                })
        });
        let empty = cx.global::<Downloads>().items.is_empty();

        div()
            .id("downloads-panel")
            .absolute()
            .left(px(10.))
            .right(px(10.))
            .bottom(px(48. + if self.docked.is_some() { dock_height() + 6. } else { 0. }))
            .p(px(6.))
            .flex()
            .flex_col()
            .rounded(px(12.))
            .border_1()
            .border_color(style::veil(0.08))
            .bg(style::color(style::POPOVER))
            .shadow_lg()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(
                div()
                    .px(px(8.))
                    .pt(px(4.))
                    .pb(px(6.))
                    .flex()
                    .items_center()
                    .text_size(px(12.))
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .text_color(style::muted())
                    .child(div().flex_1().child("Download"))
                    .child(
                        div()
                            .id("open-downloads-folder")
                            .px(px(6.))
                            .py(px(2.))
                            .rounded(px(5.))
                            .font_weight(gpui::FontWeight::NORMAL)
                            .cursor_pointer()
                            .hover(|link| link.bg(style::veil(0.08)).text_color(style::text()))
                            .on_click(|_, _, _| downloads::open_folder())
                            .child("Apri cartella"),
                    ),
            )
            .when(empty, |panel| {
                panel.child(
                    div()
                        .px(px(8.))
                        .py(px(10.))
                        .text_size(px(12.))
                        .text_color(style::faint_text())
                        .child("Nessun download"),
                )
            })
            .children(rows)
    }

    /// The docked video and its controls, above the bottom bar.
    fn render_dock(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let tab = self.docked.and_then(|id| self.tab(id));
        let web = tab.and_then(|tab| tab.web.clone());
        let playing = tab.is_some_and(|tab| tab.media.playing);
        let title = tab.map(Tab::label).unwrap_or_default();
        let content = self.content.clone();
        let pressed = self.dock_press.is_some();
        let width = style::SIDEBAR_WIDTH - 20.;

        div()
            .mx(px(10.))
            .mb(px(6.))
            .flex_none()
            .flex()
            .flex_col()
            .rounded(px(12.))
            .bg(style::veil(0.05))
            .child(
                div()
                    .id("dock-video")
                    .w(px(width))
                    .h(px(width * 9. / 16.))
                    .rounded(px(10.))
                    .bg(gpui::black())
                    .cursor_pointer()
                    .when(pressed, |slot| slot.border_2().border_color(style::accent()))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, event: &MouseDownEvent, _, cx| {
                            this.dock_press = Some(event.position);
                            cx.notify();
                        }),
                    )
                    .child(
                        canvas(
                            move |bounds, _, _| {
                                let Some(web) = web else { return };
                                place(&web, bounds);
                                // The page keeps the width it had in the panel,
                                // drawn smaller: no relayout, only the video shown.
                                let page_width = content
                                    .get()
                                    .map(|content| f32::from(content.size.width))
                                    .unwrap_or(1000.);
                                web.set_dock_scale(Some(
                                    (f32::from(bounds.size.width) / page_width.max(1.)).clamp(0.1, 1.) as f64,
                                ));
                            },
                            |_, _, _, _| {},
                        )
                        .size_full(),
                    ),
            )
            .child(
                div()
                    .h(px(32.))
                    .px(px(6.))
                    .flex()
                    .items_center()
                    .gap(px(2.))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .px(px(4.))
                            .text_size(px(11.5))
                            .text_color(style::muted())
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .text_ellipsis()
                            .child(title),
                    )
                    .child(icon_button(
                        "dock-play",
                        if playing { "icons/pause.svg" } else { "icons/play.svg" },
                        true,
                        cx.listener(|this, _, _, _| this.toggle_docked_playback()),
                    ))
                    .child(icon_button(
                        "dock-pop-out",
                        "icons/picture-in-picture-2.svg",
                        true,
                        cx.listener(|this, _, window, cx| this.pop_out_docked(window, cx)),
                    ))
                    .child(icon_button(
                        "dock-return",
                        "icons/maximize-2.svg",
                        true,
                        cx.listener(|this, _, window, cx| this.return_to_docked(window, cx)),
                    ))
                    .child(icon_button(
                        "dock-close",
                        "icons/x.svg",
                        true,
                        cx.listener(|this, _, _, cx| this.close_docked(cx)),
                    )),
            )
    }

    fn render_page(&self) -> impl IntoElement {
        let content = self.content.clone();
        let web = self.active_tab().and_then(|tab| tab.web.clone());
        let opened = self.active_tab().is_some_and(Tab::opened);

        div()
            .flex_1()
            .h_full()
            .min_w_0()
            .py(px(style::GAP))
            .pr(px(style::GAP))
            .child(
                div()
                    .relative()
                    .size_full()
                    .rounded(px(10.))
                    .bg(style::color(style::PANEL))
                    .overflow_hidden()
                    .when(!opened, |panel| {
                        panel
                            .flex()
                            .items_center()
                            .justify_center()
                            .text_size(px(44.))
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .text_color(style::veil(0.06))
                            .child("Sail")
                    })
                    .child(
                        canvas(
                            move |bounds, _, _| {
                                content.set(Some(bounds));
                                if let Some(web) = web {
                                    place(&web, bounds);
                                }
                            },
                            |_, _, _, _| {},
                        )
                        .absolute()
                        .size_full(),
                    ),
            )
    }
}

/// The docked video and its controls, with their margin.
fn dock_height() -> f32 {
    (style::SIDEBAR_WIDTH - 20.) * 9. / 16. + 32.
}

/// An icon for a file by its extension.
fn file_icon(name: &str) -> &'static str {
    let extension = name.rsplit_once('.').map(|(_, extension)| extension.to_ascii_lowercase());
    match extension.as_deref() {
        Some("png" | "jpg" | "jpeg" | "gif" | "webp" | "heic" | "svg") => "icons/file-image.svg",
        Some("zip" | "dmg" | "gz" | "tar" | "rar" | "7z" | "pkg") => "icons/file-archive.svg",
        Some("mp4" | "mov" | "mkv" | "webm") => "icons/file-play.svg",
        Some("mp3" | "wav" | "m4a" | "flac") => "icons/file-music.svg",
        Some("pdf" | "txt" | "md" | "doc" | "docx" | "rtf" | "pages") => "icons/file-text.svg",
        _ => "icons/file.svg",
    }
}

fn icon(path: &'static str, color: Hsla) -> impl IntoElement {
    svg().path(path).size(px(15.)).flex_none().text_color(color)
}

/// A site's icon, or a globe while Sail has none.
fn site_icon(path: Option<std::path::PathBuf>, fallback: Hsla) -> AnyElement {
    match path {
        Some(path) => img(path).size(px(16.)).rounded(px(3.)).into_any_element(),
        None => icon("icons/globe.svg", fallback).into_any_element(),
    }
}

/// A favorite's icon, or its first letter.
fn big_site_icon(path: Option<std::path::PathBuf>, label: SharedString) -> AnyElement {
    match path {
        Some(path) => img(path).size(px(20.)).rounded(px(4.)).into_any_element(),
        None => div()
            .text_size(px(15.))
            .font_weight(gpui::FontWeight::SEMIBOLD)
            .text_color(style::muted())
            .child(
                label
                    .chars()
                    .next()
                    .map(|letter| letter.to_uppercase().to_string())
                    .unwrap_or_default(),
            )
            .into_any_element(),
    }
}

fn icon_button(
    id: &'static str,
    path: &'static str,
    enabled: bool,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    div()
        .id(id)
        .size(px(28.))
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(7.))
        .child(icon(path, if enabled { style::muted() } else { style::faint() }))
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .when(enabled, |button| {
            button
                .cursor_pointer()
                .hover(|button| button.bg(style::veil(0.07)))
                .on_click(on_click)
        })
}
