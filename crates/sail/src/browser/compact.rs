//! The compact sidebar (⇧⌘S): only icons. At the top the button that
//! brings the whole sidebar back and the search, then the space's tabs,
//! the favorites as round icons at the bottom, the sections and the
//! downloads.

use gpui::{
    AnyElement, Context, InteractiveElement, IntoElement, MouseButton, MouseDownEvent, ParentElement,
    StatefulInteractiveElement, Styled, canvas, div, prelude::*, px,
};

use super::{Browser, FocusAddress, GoBack, GoForward, NewTab, ShowDownloads, ShowSections, Tab, ToggleCompactSidebar};
use crate::downloads::Downloads;
use crate::services::Favicons;
use crate::style;
use crate::widgets::{big_site_icon, icon, site_icon, sized_icon};

/// The compact sidebar's width: the traffic lights fit in it.
pub const COMPACT_WIDTH: f32 = 86.;
/// While the width moves, under this the compact sidebar shows.
pub const COMPACT_SWAP: f32 = 150.;

/// A square button of the compact sidebar.
fn square(id: impl Into<gpui::ElementId>) -> gpui::Stateful<gpui::Div> {
    div()
        .id(id)
        .size(px(40.))
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(10.))
        .cursor_pointer()
        .hover(|button| button.bg(style::veil(0.08)))
        .active(|button| button.bg(style::veil(0.14)))
}

impl Browser {
    pub(super) fn render_compact_sidebar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let space = self.current_space().id;
        let tabs: Vec<&Tab> = self.space_tabs(space).collect();
        let favorites: Vec<&Tab> = if cx.global::<crate::settings::Settings>().sidebar_favorites {
            self.favorites().collect()
        } else {
            Vec::new()
        };
        let downloading = cx.global::<Downloads>().overall().is_some();
        let sections = self.sections_bounds.clone();
        let at_home = self.at_home();
        let (can_go_back, can_go_forward) =
            self.active_tab().map_or((false, false), |tab| (tab.can_go_back, tab.can_go_forward));
        // Back and forward, side by side: lit only where there is a way.
        let arrow = |id: &'static str, path: &'static str, enabled: bool| {
            div()
                .id(id)
                .w(px(36.))
                .h(px(30.))
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(9.))
                .child(sized_icon(path, if enabled { style::muted() } else { style::faint() }, 16.))
                .when(enabled, |button| {
                    button
                        .cursor_pointer()
                        .hover(|button| button.bg(style::veil(0.08)))
                        .active(|button| button.bg(style::veil(0.14)))
                })
        };
        div()
            .w(px(COMPACT_WIDTH))
            .h_full()
            .flex()
            .flex_col()
            .items_center()
            .flex_none()
            // The traffic lights' row, to move the window.
            .child(
                div()
                    .id("compact-top")
                    .w_full()
                    .h(px(style::TOP_ROW))
                    .flex_none()
                    .window_control_area(gpui::WindowControlArea::Drag)
                    .on_mouse_down(MouseButton::Left, |event, window, _| {
                        if event.click_count == 2 {
                            window.zoom_window();
                        } else {
                            window.start_window_move();
                        }
                    }),
            )
            .child(
                square("compact-expand")
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.on_toggle_compact_sidebar(&ToggleCompactSidebar, window, cx)
                    }))
                    .child(sized_icon("icons/panel-left-open.svg", style::muted(), 18.)),
            )
            .child(
                square("compact-search")
                    .on_click(cx.listener(|this, _, window, cx| this.on_focus_address(&FocusAddress, window, cx)))
                    .child(sized_icon("icons/search.svg", style::muted(), 17.)),
            )
            .child(
                square("compact-home")
                    .when(at_home, |home| home.bg(style::accent().opacity(0.18)))
                    .on_click(cx.listener(|this, _, window, cx| this.on_go_home(&super::GoHome, window, cx)))
                    .child(sized_icon("icons/house.svg", if at_home { style::accent() } else { style::muted() }, 17.)),
            )
            // With the sidebar closed the page's arrows are here, so a mouse
            // can go back without opening it.
            .child(
                div()
                    .mt(px(2.))
                    .flex()
                    .gap(px(4.))
                    .flex_none()
                    .child(arrow("compact-back", "icons/arrow-left.svg", can_go_back).when(can_go_back, |button| {
                        button.on_click(cx.listener(|this, _, window, cx| this.on_go_back(&GoBack, window, cx)))
                    }))
                    .child(arrow("compact-forward", "icons/arrow-right.svg", can_go_forward).when(can_go_forward, |button| {
                        button.on_click(cx.listener(|this, _, window, cx| this.on_go_forward(&GoForward, window, cx)))
                    })),
            )
            .child(div().my(px(8.)).w(px(28.)).h(px(1.)).flex_none().bg(style::veil(0.10)))
            .child(
                square("compact-new-tab")
                    .on_click(cx.listener(|this, _, window, cx| this.on_new_tab(&NewTab, window, cx)))
                    .child(icon("icons/plus.svg", style::muted())),
            )
            .child(
                div()
                    .id("compact-tabs")
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .overflow_y_scroll()
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap(px(4.))
                    .py(px(4.))
                    .children(tabs.into_iter().map(|tab| self.render_compact_tab(tab, cx))),
            )
            // The favorites, round, at the bottom.
            .when(!favorites.is_empty(), |sidebar| {
                sidebar
                    .child(div().mb(px(8.)).w(px(28.)).h(px(1.)).flex_none().bg(style::veil(0.10)))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .items_center()
                            .gap(px(6.))
                            .children(favorites.into_iter().map(|tab| self.render_round_favorite(tab, cx))),
                    )
            })
            .child(
                div()
                    .h(px(52.))
                    .flex_none()
                    .flex()
                    .items_center()
                    .gap(px(2.))
                    .child(
                        div()
                            .id("compact-sections")
                            .relative()
                            .size(px(30.))
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded(px(8.))
                            .cursor_pointer()
                            .hover(|button| button.bg(style::veil(0.08)))
                            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                            .on_click(cx.listener(|this, _, window, cx| this.on_show_sections(&ShowSections, window, cx)))
                            .child(icon("icons/layout-grid.svg", style::muted()))
                            .child(
                                canvas(move |area, _, _| sections.set(Some(area)), |_, _, _, _| {})
                                    .absolute()
                                    .size_full(),
                            ),
                    )
                    .child(
                        div()
                            .id("compact-downloads")
                            .size(px(30.))
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded(px(8.))
                            .cursor_pointer()
                            .hover(|button| button.bg(style::veil(0.08)))
                            .on_click(cx.listener(|this, _, window, cx| this.on_show_downloads(&ShowDownloads, window, cx)))
                            .child(icon(
                                "icons/arrow-down-to-line.svg",
                                if downloading { style::accent() } else { style::muted() },
                            )),
                    ),
            )
    }

    /// A tab as its site's icon, lit when in view.
    fn render_compact_tab(&self, tab: &Tab, cx: &mut Context<Self>) -> AnyElement {
        let id = tab.id;
        let active = self.active == Some(id);
        let group = gpui::SharedString::from(format!("compact-tab-{id}"));
        square(("compact-tab", id as usize))
            .group(group.clone())
            .relative()
            .when(active, |button| button.bg(style::veil(0.14)))
            .when(tab.asleep() && !active, |button| button.opacity(0.6))
            // The tab's picture beside the sidebar: a tooltip would fall
            // under the page.
            .on_hover(cx.listener(move |this, hovered: &bool, window, cx| this.hover_tab(id, *hovered, window, cx)))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, _, window, cx| {
                    this.activate(Some(id), window, cx);
                    this.focus_page(window, cx);
                }),
            )
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                    this.show_tab_menu(id, event.position, window, cx);
                }),
            )
            .child(if tab.opened() {
                site_icon(Favicons::for_page(cx, &tab.url), style::muted())
            } else {
                icon("icons/globe.svg", style::faint()).into_any_element()
            })
            // A little x in the corner, under the pointer: the tab closes.
            .child(
                div()
                    .id(("compact-close", id as usize))
                    .absolute()
                    .top(px(-3.))
                    .right(px(-3.))
                    .size(px(16.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded_full()
                    .bg(style::color(style::POPOVER))
                    .border_1()
                    .border_color(style::veil(0.16))
                    .invisible()
                    .group_hover(group, |button| button.visible())
                    .cursor_pointer()
                    .hover(|button| button.bg(style::danger()))
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .on_click(cx.listener(move |this, _, window, cx| {
                        cx.stop_propagation();
                        this.hover_tab(id, false, window, cx);
                        this.close_tab(id, window, cx);
                    }))
                    .child(sized_icon("icons/x.svg", style::text(), 9.)),
            )
            // The sound playing, as a small dot.
            .when(tab.media.audible, |button| {
                button.child(
                    div()
                        .absolute()
                        .top(px(6.))
                        .right(px(6.))
                        .size(px(6.))
                        .rounded_full()
                        .bg(style::accent()),
                )
            })
            .into_any_element()
    }

    /// A favorite as a round icon.
    fn render_round_favorite(&self, tab: &Tab, cx: &mut Context<Self>) -> AnyElement {
        let id = tab.id;
        let active = self.active == Some(id);
        div()
            .id(("round-favorite", id as usize))
            .size(px(38.))
            .flex_none()
            .flex()
            .items_center()
            .justify_center()
            .rounded_full()
            .cursor_pointer()
            .bg(style::veil(if active { 0.18 } else { 0.07 }))
            .when(active, |button| button.border_1().border_color(style::veil(0.25)))
            .hover(|button| button.bg(style::veil(if active { 0.20 } else { 0.12 })))
            .when(tab.asleep() && !active, |button| button.opacity(0.75))
            .on_hover(cx.listener(move |this, hovered: &bool, window, cx| this.hover_tab(id, *hovered, window, cx)))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, _, window, cx| {
                    this.activate(Some(id), window, cx);
                    this.focus_page(window, cx);
                }),
            )
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                    this.show_tab_menu(id, event.position, window, cx);
                }),
            )
            .child(big_site_icon(Self::favorite_icon(tab, cx), Self::favorite_label(tab, cx)))
            .into_any_element()
    }
}
