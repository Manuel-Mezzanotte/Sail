//! How a browser window looks: the sidebar and the page panel.

use std::sync::Arc;

use gpui::{
    AnimationExt, AnyElement, Context, CursorStyle, Image, ImageFormat, InteractiveElement,
    IntoElement, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, ParentElement, Render,
    SharedString, SpringAnimation, StatefulInteractiveElement, Styled, Window, WindowControlArea, canvas, div, img,
    linear_color_stop,
    linear_gradient, prelude::*, px,
};
use gpui_component::input::Input;
use sail_core::TabId;
use platform::extensions::Action;

use super::{
    Browser, DragPreview, DraggedTab, DropTarget, FocusAddress, GoBack, GoForward,
    NewTab, Reload, SpaceId, Tab, TogglePictureInPicture, ToggleSidebar, ZoomReset, place,
};
use sail_core::downloads::format_size;

use crate::downloads::{self, Downloads, Item, Status};
use crate::services::Favicons;
use crate::settings::{self, SIDEBAR_MAX, SIDEBAR_MIN, Settings};
use crate::style;
use crate::motion;
use crate::widgets::{big_site_icon, icon, icon_button, pretty_url, site_icon, sized_icon, tip};

/// Favorites per row.
const FAVORITE_COLUMNS: usize = 3;

impl Render for Browser {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.sync_extensions(window);
        self.follow_page_in_view(window);
        // The new tab's frost: let go while a page is in view.
        if self.active_tab().is_some_and(Tab::opened) {
            crate::frost::release(&super::start::frost_tag(cx.entity_id()));
        }
        crate::frost::drop_stale(window, cx);
        // A note open in a panel no longer shown is written and closed.
        if self.day_panel != Some(super::day_panel::DayPanel::Notes) && self.day.note.is_some() {
            self.close_note(cx);
        }
        let hidden = cx.global::<Settings>().sidebar_hidden;
        let width = self.sidebar_width_now(cx);
        let tint = if self.is_private() {
            style::hex("#6D5BA8")
        } else {
            self.current_space().color.as_deref().and_then(style::hex)
        };
        let (mut top, mut bottom) = match tint {
            Some(tint) => (style::tinted(style::DESK_TOP, tint, 0.28), style::tinted(style::DESK_BOTTOM, tint, 0.12)),
            None => (style::color(style::DESK_TOP), style::color(style::DESK_BOTTOM)),
        };
        // Glass: the desktop shows through, blurred by macOS under the
        // window, and the colors only veil it.
        let background = style::window_background();
        if self.background != Some(background) {
            window.set_background_appearance(background);
            self.background = Some(background);
        }
        if style::is_glass() {
            (top.a, bottom.a) = style::glass_cover();
        }
        let root = div()
            .id("browser")
            .track_focus(&self.focus)
            .size_full()
            .flex()
            .map(|root| match style::desk_middle() {
                // Three colors: two shades, one under the other.
                Some(mut middle) if tint.is_none() => {
                    if style::is_glass() {
                        middle.a = (top.a + bottom.a) / 2.;
                    }
                    root.relative().child(
                        div()
                            .absolute()
                            .inset_0()
                            .flex()
                            .flex_col()
                            .child(div().flex_1().bg(linear_gradient(180., linear_color_stop(top, 0.), linear_color_stop(middle, 1.))))
                            .child(div().flex_1().bg(linear_gradient(180., linear_color_stop(middle, 0.), linear_color_stop(bottom, 1.)))),
                    )
                }
                _ => root.bg(linear_gradient(180., linear_color_stop(top, 0.), linear_color_stop(bottom, 1.))),
            })
            .text_color(style::text())
            .on_action(cx.listener(Self::on_new_tab))
            .on_action(cx.listener(Self::on_close_tab))
            .on_action(cx.listener(Self::on_focus_address))
            .on_action(cx.listener(Self::on_reload))
            .on_action(cx.listener(Self::on_go_back))
            .on_action(cx.listener(Self::on_go_forward))
            // The mouse's side buttons, over Sail's own parts (the page
            // hears them itself).
            .on_mouse_down(
                MouseButton::Navigate(gpui::NavigationDirection::Back),
                cx.listener(|this, _, window, cx| this.on_go_back(&GoBack, window, cx)),
            )
            .on_mouse_down(
                MouseButton::Navigate(gpui::NavigationDirection::Forward),
                cx.listener(|this, _, window, cx| this.on_go_forward(&GoForward, window, cx)),
            )
            .on_action(cx.listener(Self::on_next_tab))
            .on_action(cx.listener(Self::on_previous_tab))
            .on_action(cx.listener(Self::on_toggle_pip))
            .on_action(cx.listener(Self::on_toggle_favorite))
            .on_action(cx.listener(Self::on_new_space))
            .on_action(cx.listener(Self::on_close_window))
            .on_action(cx.listener(Self::on_next_space))
            .on_action(cx.listener(Self::on_previous_space))
            .on_action(cx.listener(Self::on_address_escape))
            .on_action(cx.listener(Self::on_find))
            .on_action(cx.listener(Self::on_find_next))
            .on_action(cx.listener(Self::on_find_previous))
            .on_action(cx.listener(Self::on_close_tab_by_id))
            .on_action(cx.listener(Self::on_toggle_favorite_by_id))
            .on_action(cx.listener(Self::on_reload_tab_by_id))
            .on_action(cx.listener(Self::on_copy_tab_address))
            .on_action(cx.listener(Self::on_rename_space))
            .on_action(cx.listener(Self::on_delete_space))
            .on_action(cx.listener(Self::on_reveal_download))
            .on_action(cx.listener(Self::on_forget_download))
            .on_action(cx.listener(Self::on_toggle_site_adblock))
            .on_action(cx.listener(Self::on_toggle_site_adblock_by_id))
            .on_action(cx.listener(Self::on_zoom_in))
            .on_action(cx.listener(Self::on_zoom_out))
            .on_action(cx.listener(Self::on_zoom_reset))
            .on_action(cx.listener(Self::on_print))
            .on_action(cx.listener(Self::on_reopen_closed_tab))
            .on_action(cx.listener(Self::on_toggle_sidebar))
            .on_action(cx.listener(Self::on_show_history))
            .on_action(cx.listener(Self::on_move_tab_to_space))
            .on_action(cx.listener(Self::on_set_site_permission))
            .on_action(cx.listener(Self::on_move_tab_to_new_window))
            .on_action(cx.listener(Self::on_set_space_color))
            .on_action(cx.listener(Self::on_set_space_icon))
            .on_action(cx.listener(Self::on_toggle_space_profile))
            .on_action(cx.listener(Self::on_split_with_tab))
            .on_action(cx.listener(Self::on_fill_login))
            .on_action(cx.listener(Self::on_move_tab_to_folder))
            .on_action(cx.listener(Self::on_new_folder_with_tab))
            .on_action(cx.listener(Self::on_rename_folder))
            .on_action(cx.listener(Self::on_delete_folder))
            .on_action(cx.listener(Self::on_reader_mode))
            .on_action(cx.listener(Self::on_translate_page))
            .on_action(cx.listener(Self::on_edit_boost))
            .on_action(cx.listener(Self::on_add_to_dock))
            .on_action(cx.listener(Self::on_end_split))
            .on_action(cx.listener(Self::on_show_archive))
            .on_action(cx.listener(Self::on_reopen_closed_window))
            .on_action(cx.listener(Self::on_select_tab_number))
            .on_action(cx.listener(Self::on_reload_from_origin))
            .on_action(cx.listener(Self::on_stop_loading))
            .on_action(cx.listener(Self::on_toggle_mute))
            .on_action(cx.listener(Self::on_toggle_mute_by_id))
            .on_action(cx.listener(Self::on_stop_capture_by_id))
            .on_action(cx.listener(Self::on_duplicate_tab))
            .on_action(cx.listener(Self::on_duplicate_tab_by_id))
            .on_action(cx.listener(Self::on_close_other_tabs_by_id))
            .on_action(cx.listener(Self::on_save_as_pdf))
            .on_action(cx.listener(Self::on_share_page))
            .on_action(cx.listener(Self::on_show_inspector))
            .on_action(cx.listener(Self::on_view_source))
            .on_action(cx.listener(Self::on_pause_download))
            .on_action(cx.listener(Self::on_resume_download))
            .on_action(cx.listener(Self::on_clear_site_data))
            .on_action(cx.listener(Self::on_toggle_compact_sidebar))
            .on_action(cx.listener(Self::on_show_downloads))
            .on_action(cx.listener(Self::on_show_sections))
            .on_action(cx.listener(Self::on_show_adblock))
            .on_action(cx.listener(Self::on_show_activities))
            .on_action(cx.listener(Self::on_show_notes))
            .on_action(cx.listener(Self::on_show_time))
            .on_action(cx.listener(Self::on_set_backdrop))
            .on_action(cx.listener(Self::on_choose_backdrop_picture))
            .on_action(cx.listener(Self::on_go_home))
            .on_action(cx.listener(Self::on_hide_top_site))
            .on_action(cx.listener(Self::on_show_webkit_inspector))
            .on_action(cx.listener(Self::on_set_page_scheme))
            .on_action(cx.listener(Self::on_toggle_outlines))
            .on_action(cx.listener(Self::on_copy_request))
            .on_action(cx.listener(Self::on_dom_action))
            .on_action(cx.listener(Self::on_render))
            .on_action(cx.listener(Self::on_show_vault))
            .on_action(cx.listener(Self::on_day_command))
            .on_action(cx.listener(Self::on_toggle_bookmark))
            .on_action(cx.listener(Self::on_show_bookmarks))
            // Dragging the docked video out of the sidebar detaches it; a
            // press without a drag goes back to its tab. Dragging the
            // sidebar's edge resizes it.
            .on_mouse_move(cx.listener(move |this, event: &MouseMoveEvent, window, cx| {
                this.refresh_cursor(cx);
                this.follow_edge(f32::from(event.position.x), cx);
                let pressed = event.pressed_button == Some(MouseButton::Left);
                // The developer tools' edge, dragged.
                if this.devtools_resizing && pressed {
                    let width = f32::from(window.viewport_size().width);
                    this.drag_devtools_edge(f32::from(event.position.x), width, cx);
                    return;
                }
                if this.resizing.is_some() && pressed {
                    let x = f32::from(event.position.x).clamp(SIDEBAR_MIN, SIDEBAR_MAX);
                    this.resizing = Some(x);
                    cx.notify();
                    return;
                }
                if this.dock_press.is_some() && pressed && event.position.x > px(width + 8.) {
                    this.pop_out_docked(window, cx);
                }
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, event: &MouseUpEvent, window, cx| {
                    if this.devtools_resizing {
                        this.end_devtools_drag(cx);
                        return;
                    }
                    if let Some(width) = this.resizing.take() {
                        settings::update(cx, |settings| settings.sidebar_width = width);
                        cx.notify();
                        return;
                    }
                    let Some(start) = this.dock_press.take() else { return };
                    let moved = (event.position.x - start.x).abs() + (event.position.y - start.y).abs();
                    if moved < px(6.) {
                        this.return_to_docked(window, cx);
                    }
                    cx.notify();
                }),
            );
        // Sail's developer tools, drawn before the page that makes room.
        let devtools = self.render_devtools(cx);
        // 0 with the sidebar out, 1 with it away: the sidebar slides off to
        // the left while the slim bar comes down from the top, on a spring.
        let phase = self
            .sidebar_motion
            .follow(if hidden { 1. } else { 0. }, motion::SMOOTH, window)
            .clamp(0., 1.);
        // The width moves on a spring between the whole sidebar and the
        // compact one; dragging the edge follows the pointer.
        let target = self.sidebar_width(cx);
        if self.resizing.is_some() {
            self.width_motion = crate::motion::Motion::at(target);
        }
        let full = self.width_motion.follow(target, motion::SMOOTH, window);
        let whole = self.full_width(cx);
        let compact_now = full < super::compact::COMPACT_SWAP;
        // Out for a moment at the window's edge, while hidden.
        let peek = self
            .peek_motion
            .follow(if self.peeking && hidden { 1. } else { 0. }, motion::SMOOTH, window)
            .clamp(0., 1.);
        let out = (1. - phase).max(peek);
        root.flex_col()
            .when(phase > 0.001, |root| {
                root.child(
                    div()
                        .h(px(style::TOP_ROW * phase))
                        .flex_none()
                        .overflow_hidden()
                        .opacity(phase)
                        .child(
                            div()
                                .mt(px(-style::TOP_ROW * (1. - phase)))
                                .child(self.render_compact_bar(cx)),
                        ),
                )
            })
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .flex_row()
                    .when(out > 0.001, |row| {
                        row.child(
                            div()
                                .w(px(full * out))
                                .h_full()
                                .flex_none()
                                .overflow_hidden()
                                .child(
                                    div()
                                        .h_full()
                                        .ml(px(-full * (1. - out)))
                                        .opacity(1. - (1. - out) * 0.6)
                                        .child(if compact_now {
                                            self.render_compact_sidebar(cx).into_any_element()
                                        } else {
                                            self.render_sidebar(whole, cx).into_any_element()
                                        }),
                                ),
                        )
                    })
                    .child(self.render_page(phase, devtools, window.is_maximized(), cx)),
            )
    }
}

impl Browser {
    /// With the sidebar hidden: the traffic lights, the button that brings
    /// the sidebar back, the page's buttons and its address.
    fn render_compact_bar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .id("compact-bar")
            .h(px(style::TOP_ROW))
            .flex_none()
            .flex()
            .items_center()
            .pl(px(style::lead()))
            .pr(px(style::GAP + 2.))
            .gap(px(2.))
            .on_mouse_down(MouseButton::Left, |event, window, _| {
                if event.click_count == 2 {
                    window.zoom_window();
                } else {
                    window.start_window_move();
                }
            })
            .child(self.render_sidebar_toggle(true, cx))
            .children(self.render_page_buttons(cx))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .pl(px(8.))
                    .flex()
                    .justify_center()
                    .child(div().w_full().max_w(px(560.)).child(self.render_address(cx))),
            )
            .children(self.render_extensions(false, cx))
    }

    /// The extensions' buttons, for the page in view: under the address in
    /// the sidebar (wrapping onto more rows), in a row in the slim bar.
    fn render_extensions(&self, in_sidebar: bool, cx: &mut Context<Self>) -> Option<AnyElement> {
        let hidden = &cx.global::<Settings>().hidden_extension_buttons;
        let actions: Vec<Action> = platform::extensions::actions(self.active)
            .into_iter()
            .filter(|action| !hidden.contains(&action.extension))
            .collect();
        if actions.is_empty() {
            return None;
        }
        let buttons = actions
            .into_iter()
            .map(|action| self.render_extension_button(action, in_sidebar, cx));
        let row = div().id("extensions").flex().items_center().gap(px(2.));
        Some(
            if in_sidebar {
                row.flex_wrap().mx(px(8.)).mt(px(6.)).children(buttons)
            } else {
                row.flex_none().pl(px(6.)).children(buttons)
            }
            .into_any_element(),
        )
    }

    fn render_extension_button(&self, action: Action, in_sidebar: bool, cx: &mut Context<Self>) -> AnyElement {
        let extension = action.extension.clone();
        let buttons = self.extension_buttons.clone();
        let drawn = format!("{extension}:{in_sidebar}");
        let icon_element = match &action.icon {
            Some(png) => img(Arc::new(Image::from_bytes(ImageFormat::Png, png.to_vec())))
                .size(px(16.))
                .into_any_element(),
            None => icon("icons/puzzle.svg", style::muted()).into_any_element(),
        };
        let badge = action.badge.chars().take(4).collect::<String>();
        div()
            .id(SharedString::from(format!("extension-{extension}")))
            .relative()
            .size(px(28.))
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(7.))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .when(action.enabled, |button| {
                button
                    .cursor_pointer()
                    .hover(|button| button.bg(style::veil(0.07)))
                    .on_click(cx.listener(move |this, _, _, _| this.click_extension(&extension, in_sidebar)))
            })
            .when(!action.enabled, |button| button.opacity(0.45))
            .child(icon_element)
            .when(!badge.is_empty(), |button| {
                button.child(
                    div()
                        .absolute()
                        .top(px(1.))
                        .right(px(0.))
                        .h(px(12.))
                        .min_w(px(12.))
                        .px(px(3.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded_full()
                        .bg(style::accent())
                        .text_size(px(8.5))
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .text_color(gpui::white())
                        .child(badge),
                )
            })
            // Where the button is, for its popup to open under it.
            .child(
                canvas(
                    move |bounds, _, _| {
                        buttons.borrow_mut().insert(drawn.clone(), bounds);
                    },
                    |_, _, _, _| {},
                )
                .absolute()
                .size_full(),
            )
            .into_any_element()
    }

    /// Hides the sidebar, or brings it back: the same place in both, right
    /// after the traffic lights.
    fn render_sidebar_toggle(&self, hidden: bool, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .id(if hidden { "show-sidebar" } else { "hide-sidebar" })
            .size(px(30.))
            .flex_none()
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(8.))
            .cursor_pointer()
            .hover(|button| button.bg(style::veil(0.08)))
            .active(|button| button.bg(style::veil(0.14)))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(cx.listener(|this, _, window, cx| this.on_toggle_sidebar(&ToggleSidebar, window, cx)))
            .tooltip(tip(if hidden { "Mostra la barra laterale   ⌘S" } else { "Compatta la barra laterale   ⌘S" }))
            .child(sized_icon(
                if hidden { "icons/panel-left-open.svg" } else { "icons/panel-left-close.svg" },
                style::muted(),
                18.,
            ))
    }

    fn render_sidebar(&self, width: f32, cx: &mut Context<Self>) -> impl IntoElement {
        let resizing = self.resizing.is_some();
        div()
            .relative()
            .w(px(width))
            .h_full()
            .flex()
            .flex_col()
            .flex_none()
            .child(self.render_top_row(cx))
            .child(self.render_address(cx))
            .children(self.render_extensions(true, cx))
            .child(if self.downloads_open {
                self.render_downloads(cx).into_any_element()
            } else if let Some(panel) = self.day_panel {
                self.render_day_panel(panel, cx)
            } else {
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
                    .children(self.render_space_tabs(cx))
                    // A space shown, or the tabs back from the downloads,
                    // come in from the left.
                    .with_animation(
                        SharedString::from(format!("space-{}", self.current_space().id)),
                        motion::entrance(),
                        |content, delta| content.opacity(delta).ml(px(-14. * (1. - delta))),
                    )
                    .into_any_element()
            })
            .children(self.docked.map(|_| self.render_dock(cx)))
            .child(self.render_bottom_bar(cx))
            .child(
                div()
                    .id("sidebar-edge")
                    .group("sidebar-edge")
                    .absolute()
                    .top(px(style::TOP_ROW))
                    .bottom_0()
                    .right_0()
                    .w(px(8.))
                    .flex()
                    .justify_end()
                    .cursor_col_resize()
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                            cx.stop_propagation();
                            if event.click_count == 2 {
                                this.reset_sidebar_width(cx);
                                return;
                            }
                            this.resizing = Some(width);
                            cx.notify();
                        }),
                    )
                    .child(
                        div()
                            .w(px(2.))
                            .my(px(6.))
                            .rounded_full()
                            .when(resizing, |line| line.bg(style::accent().opacity(0.7)))
                            .when(!resizing, |line| {
                                line.group_hover("sidebar-edge", |line| line.bg(style::veil(0.22)))
                            }),
                    ),
            )
            // While the edge is dragged the cursor stays the resizing one,
            // over the page too.
            .when(resizing, |sidebar| {
                sidebar.child(
                    canvas(
                        |_, _, _| {},
                        |_, _, window, _| window.set_window_cursor_style(CursorStyle::ResizeColumn),
                    )
                    .absolute()
                    .size_0(),
                )
            })
    }

    fn render_top_row(&self, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .id("top-row")
            .h(px(style::TOP_ROW))
            .flex_none()
            .flex()
            .items_center()
            .gap(px(2.))
            .pl(px(style::lead()))
            .pr(px(8.))
            .on_mouse_down(MouseButton::Left, |event, window, _| {
                if event.click_count == 2 {
                    window.zoom_window();
                } else {
                    window.start_window_move();
                }
            })
            .child(self.render_sidebar_toggle(false, cx))
            // On Windows the empty part moves the window (its buttons stay
            // clickable); the Mac moves it from the row above.
            .child(div().id("top-row-drag").flex_1().h_full().window_control_area(WindowControlArea::Drag))
            .children(self.render_page_buttons(cx))
    }

    /// Back, forward and reload, for the page shown.
    /// The last picture of the tab in view while it wakes up.
    fn waking_picture(&self) -> Option<AnyElement> {
        let id = self.waking.filter(|id| self.active == Some(*id))?;
        let png = self.preview_of(id)?;
        Some(
            img(Arc::new(Image::from_bytes(ImageFormat::Png, png.to_vec())))
                .absolute()
                .size_full()
                .object_fit(gpui::ObjectFit::Cover)
                .opacity(0.85)
                .into_any_element(),
        )
    }

    /// The tab in view whose video the user sent to Sail's picture-in-picture
    /// window: the button that brings it back.
    fn floating_placeholder(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let id = self.active.filter(|id| self.floating_tab() == Some(*id))?;
        Some(
            div()
                .absolute()
                .size_full()
                .flex()
                .items_center()
                .justify_center()
                .child(
                    div()
                        .id("floating-back")
                        .flex()
                        .items_center()
                        .gap(px(8.))
                        .h(px(36.))
                        .px(px(16.))
                        .rounded_full()
                        .bg(style::veil(0.08))
                        .border_1()
                        .border_color(style::veil(0.12))
                        .text_size(px(13.))
                        .text_color(style::text())
                        .cursor_pointer()
                        .hover(|button| button.bg(style::veil(0.14)))
                        .active(|button| button.bg(style::veil(0.2)))
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.unfloat(id, false);
                            this.focus_page(window, cx);
                            cx.notify();
                        }))
                        .child(sized_icon("icons/picture-in-picture-2.svg", style::muted(), 15.))
                        .child("Riporta qui")
                        .with_animation("floating-back-in", motion::entrance(), |button, delta| button.opacity(delta)),
                )
                .into_any_element(),
        )
    }

    fn render_page_buttons(&self, cx: &mut Context<Self>) -> [AnyElement; 4] {
        let tab = self.active_tab();
        let can_go_back = tab.is_some_and(|tab| tab.can_go_back);
        let can_go_forward = tab.is_some_and(|tab| tab.can_go_forward);
        let opened = tab.is_some_and(Tab::opened);
        let at_home = self.at_home();
        [
            // Home: a place of its own, lit while there.
            div()
                .id("home")
                .size(px(28.))
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(7.))
                .cursor_pointer()
                .when(at_home, |home| home.bg(style::accent().opacity(0.18)))
                .when(!at_home, |home| {
                    home.hover(|home| home.bg(style::veil(0.07))).active(|home| home.bg(style::veil(0.13)))
                })
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_click(cx.listener(|this, _, window, cx| this.on_go_home(&super::GoHome, window, cx)))
                .child(icon("icons/house.svg", if at_home { style::accent() } else { style::muted() }))
                .into_any_element(),
            icon_button(
                "back",
                "icons/arrow-left.svg",
                can_go_back,
                cx.listener(|this, _, window, cx| this.on_go_back(&GoBack, window, cx)),
            )
            .into_any_element(),
            icon_button(
                "forward",
                "icons/arrow-right.svg",
                can_go_forward,
                cx.listener(|this, _, window, cx| this.on_go_forward(&GoForward, window, cx)),
            )
            .into_any_element(),
            if tab.is_some_and(|tab| tab.loading) {
                icon_button(
                    "stop",
                    "icons/x.svg",
                    true,
                    cx.listener(|this, _, window, cx| this.on_stop_loading(&super::StopLoading, window, cx)),
                )
                .into_any_element()
            } else {
                icon_button(
                    "reload",
                    "icons/rotate-cw.svg",
                    opened,
                    cx.listener(|this, _, window, cx| this.on_reload(&Reload, window, cx)),
                )
                .into_any_element()
            }
            .into_any_element(),
        ]
    }

    /// The page's address; a click opens the command bar to change it.
    fn render_address(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let tab = self.active_tab().filter(|tab| tab.opened());
        let url = tab.map(|tab| tab.url.clone());
        let shown: SharedString = match &url {
            Some(url) => pretty_url(url).into(),
            None => "Cerca o scrivi un indirizzo".into(),
        };
        let secure = url.as_deref().is_some_and(|url| url.starts_with("https://"));
        let zoom = self.active_zoom();
        let zoomed = tab.is_some() && (zoom - 1.0).abs() > 0.001;
        let media = tab.map(|tab| tab.media).unwrap_or_default();
        let floating = tab.is_some_and(|tab| self.floating_tab() == Some(tab.id));
        let video = media.playing || media.watching || media.pip || floating;
        let site = tab.is_some_and(|tab| sail_core::sites::site_of(&tab.url).is_some());
        let loading = tab.filter(|tab| tab.loading).map(|tab| (tab.id, tab.progress.max(0.08) as f32));
        // The color the site gives itself tints the field, as in Safari.
        let site_color = tab.and_then(|tab| tab.theme).map(|[r, g, b, _]| gpui::Rgba { r, g, b, a: 0.28 });
        let bounds = self.address_bounds.clone();
        let shield = self.shield_bounds.clone();
        let shield_on = tab.is_some_and(|tab| super::blocks_ads(cx, &tab.url));
        let blocked = tab.map(|tab| tab.blocked).unwrap_or_default();
        // No shield drawn, nothing to open the adblock's panel under.
        if !(site && shield_on) {
            shield.set(None);
        }
        div()
            .id("address")
            .relative()
            .mx(px(10.))
            .h(px(34.))
            .flex_none()
            .flex()
            .items_center()
            .gap(px(7.))
            .px(px(10.))
            .rounded(px(9.))
            .bg(style::veil(0.07))
            .when_some(site_color, |bar, color| bar.bg(color))
            .hover(|bar| bar.bg(style::veil(0.10)))
            .cursor_pointer()
            .text_size(px(13.))
            .text_color(if url.is_some() { style::text() } else { style::faint_text() })
            .on_click(cx.listener(|this, _, window, cx| this.on_focus_address(&FocusAddress, window, cx)))
            .child(
                canvas(move |area, _, _| bounds.set(Some(area)), |_, _, _, _| {})
                    .absolute()
                    .size_full(),
            )
            // How much has loaded, a line along the bottom that grows on a
            // spring.
            .children(loading.map(|(id, progress)| {
                div()
                    .absolute()
                    .left(px(8.))
                    .right(px(8.))
                    .bottom(px(2.))
                    .h(px(2.))
                    .child(
                        div().h_full().rounded_full().bg(style::accent()).with_spring(
                            ("progress", id as usize),
                            SpringAnimation::new(motion::SMOOTH).to(progress).from(0.),
                            |line, value| line.w(gpui::relative(value.clamp(0., 1.))),
                        ),
                    )
            }))
            .children(secure.then(|| icon("icons/lock.svg", style::faint())))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .text_ellipsis()
                    .child(shown),
            )
            // The page's zoom, when it is not 100%: a click resets it.
            .when(zoomed, |bar| {
                bar.child(
                    div()
                        .id("zoom")
                        .flex_none()
                        .h(px(20.))
                        .px(px(6.))
                        .mr(px(-4.))
                        .flex()
                        .items_center()
                        .rounded(px(5.))
                        .bg(style::veil(0.08))
                        .text_size(px(11.))
                        .text_color(style::muted())
                        .cursor_pointer()
                        .hover(|pill| pill.bg(style::veil(0.14)).text_color(style::text()))
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .on_click(cx.listener(|this, _, window, cx| {
                            cx.stop_propagation();
                            this.on_zoom_reset(&ZoomReset, window, cx);
                        }))
                        .child(sail_core::sites::zoom_label(zoom))
                        .with_animation("zoom-in", motion::entrance(), |pill, delta| pill.opacity(delta)),
                )
            })
            // Picture-in-picture by hand, for the video in view.
            .when(video, |bar| {
                bar.child(
                    address_button("address-pip", "icons/picture-in-picture-2.svg", media.pip || floating)
                        .tooltip(tip("Picture in picture   ⇧⌘P"))
                        .on_click(cx.listener(|this, _, window, cx| {
                            cx.stop_propagation();
                            this.on_toggle_pip(&TogglePictureInPicture, window, cx);
                        }))
                        .with_animation("pip-in", motion::entrance(), |button, delta| button.opacity(delta)),
                )
            })
            // The page is among the bookmarks: the star takes it away.
            .when(url.as_deref().is_some_and(|url| crate::bookmarks::find(url, cx).is_some()), |bar| {
                bar.child(
                    address_button("address-bookmark", "icons/star-fill.svg", false)
                        .tooltip(tip("Nei segnalibri   ⇧⌘D"))
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .on_click(cx.listener(|this, _, window, cx| {
                            cx.stop_propagation();
                            this.on_toggle_bookmark(&super::ToggleBookmark, window, cx);
                        }))
                        .with_animation("bookmark-in", motion::entrance(), |button, delta| button.opacity(delta)),
                )
            })
            // What the adblock stopped here: a click shows it.
            .when(site && shield_on, |bar| {
                let bounds = shield.clone();
                bar.child(
                    div()
                        .id("adblock")
                        .relative()
                        .flex_none()
                        .h(px(22.))
                        .min_w(px(22.))
                        .px(px(4.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .gap(px(3.))
                        .rounded(px(6.))
                        .cursor_pointer()
                        .hover(|button| button.bg(style::veil(0.10)))
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .on_click(cx.listener(|this, _, window, cx| {
                            cx.stop_propagation();
                            this.on_show_adblock(&super::ShowAdblock, window, cx);
                        }))
                        .child(sized_icon("icons/shield.svg", if blocked > 0 { style::accent() } else { style::faint() }, 14.))
                        .when(blocked > 0, |button| {
                            button.child(
                                div()
                                    .text_size(px(10.5))
                                    .text_color(style::muted())
                                    .child(SharedString::from(if blocked > 999 { "999+".to_string() } else { blocked.to_string() })),
                            )
                        })
                        .child(
                            canvas(move |area, _, _| bounds.set(Some(area)), |_, _, _, _| {})
                                .absolute()
                                .size_full(),
                        ),
                )
            })
            // The site's own settings: adblock, permissions, zoom, data.
            .when(site, |bar| {
                bar.child(
                    address_button("site-settings", "icons/sliders-horizontal.svg", false)
                        .tooltip(tip("Impostazioni del sito"))
                        .mr(px(-5.))
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|this, event: &MouseDownEvent, window, cx| {
                                cx.stop_propagation();
                                this.show_site_menu(event.position, window, cx);
                            }),
                        ),
                )
            })
    }

    fn render_favorites(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        // The settings may keep them on the new tab only.
        if !cx.global::<Settings>().sidebar_favorites {
            return None;
        }
        let favorites: Vec<&Tab> = self.favorites().collect();
        if favorites.is_empty() {
            // While a tab is dragged, a place to make it the first favorite.
            if !cx.has_active_drag() {
                return None;
            }
            return Some(
                div()
                    .id("favorites-drop")
                    .mt(px(12.))
                    .h(px(46.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(11.))
                    .border_1()
                    .border_dashed()
                    .border_color(style::veil(0.16))
                    .text_size(px(12.))
                    .text_color(style::faint_text())
                    .drag_over::<DraggedTab>(|zone, _, _, _| zone.border_color(style::accent()).bg(style::veil(0.05)))
                    .on_drop(cx.listener(|this, dragged: &DraggedTab, window, cx| {
                        this.drop_tab(dragged.id, DropTarget::Favorites, window, cx);
                    }))
                    .child("Lascia qui per i preferiti")
                    .into_any_element(),
            );
        }
        let tile_width = (self.sidebar_width(cx) - 20. - 6. * (FAVORITE_COLUMNS as f32 - 1.))
            / FAVORITE_COLUMNS as f32;
        let tiles = favorites.iter().map(|tab| {
            let id = tab.id;
            let active = self.active == Some(id);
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
                .on_mouse_down(
                    MouseButton::Right,
                    cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                        this.show_tab_menu(id, event.position, window, cx);
                    }),
                )
                .on_drag(DraggedTab { id, label: tab.label() }, |dragged, _, _, cx| {
                    cx.new(|_| DragPreview::new(dragged.label.clone()))
                })
                .drag_over::<DraggedTab>(|tile, _, _, _| tile.border_2().border_color(style::accent()))
                .on_drop(cx.listener(move |this, dragged: &DraggedTab, window, cx| {
                    cx.stop_propagation();
                    this.drop_tab(dragged.id, DropTarget::Before(id), window, cx);
                }))
                .child(big_site_icon(Self::favorite_icon(tab, cx), Self::favorite_label(tab, cx)))
        })
        .collect::<Vec<_>>();
        Some(
            div()
                .id("favorites")
                .mt(px(12.))
                .flex()
                .flex_wrap()
                .gap(px(6.))
                .on_drop(cx.listener(|this, dragged: &DraggedTab, window, cx| {
                    this.drop_tab(dragged.id, DropTarget::Favorites, window, cx);
                }))
                .children(tiles)
                .into_any_element(),
        )
    }

    /// The space's name, a menu of the spaces; the others as dots when
    /// there are more; + for a new tab. A tab dropped here comes to it.
    fn render_space_header(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let space = self.current_space();
        let id: SpaceId = space.id;
        let renaming = self
            .renaming
            .as_ref()
            .filter(|renaming| renaming.space == id)
            .map(|renaming| renaming.input.clone());
        let pill = if space.claude { self.render_claude_pill(cx) } else { None };
        let dots = self.spaces.iter().enumerate().filter(|_| self.spaces.len() > 1).map(|(index, space)| {
            let current = index == self.current;
            let space_id = space.id;
            let lit = space.color.as_deref().and_then(style::hex).map(gpui::Hsla::from).unwrap_or(style::text());
            div()
                .id(("space", space.id as usize))
                .size(px(18.))
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(5.))
                .cursor_pointer()
                .hover(|dot| dot.bg(style::veil(0.07)))
                .on_click(cx.listener(move |this, _, window, cx| this.switch_space(index, window, cx)))
                .drag_over::<DraggedTab>(|dot, _, _, _| dot.bg(style::accent().opacity(0.35)))
                .on_drop(cx.listener(move |this, dragged: &DraggedTab, window, cx| {
                    cx.stop_propagation();
                    this.drop_tab(dragged.id, DropTarget::Space(space_id), window, cx);
                }))
                .child(match &space.icon {
                    Some(emoji) => div()
                        .text_size(px(11.))
                        .opacity(if current { 1. } else { 0.45 })
                        .child(emoji.clone())
                        .into_any_element(),
                    None => div()
                        .rounded_full()
                        .with_spring(
                            ("dot", space_id as usize),
                            SpringAnimation::new(motion::LIVELY).to(current),
                            move |dot, phase| {
                                dot.size(px(5. + 2. * phase.0.max(0.)))
                                    .bg(phase.interpolate_clamped(style::faint(), lit))
                            },
                        )
                        .into_any_element(),
                })
        });
        div()
            .id("space-header")
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                    this.show_space_menu(id, event.position, window, cx);
                }),
            )
            .drag_over::<DraggedTab>(|header, _, _, _| header.bg(style::veil(0.08)))
            .on_drop(cx.listener(|this, dragged: &DraggedTab, window, cx| {
                let space = this.current_space().id;
                this.drop_tab(dragged.id, DropTarget::Space(space), window, cx);
            }))
            .mt(px(14.))
            .mb(px(2.))
            .h(px(28.))
            .pl(px(10.))
            .pr(px(2.))
            .flex()
            .items_center()
            .gap(px(2.))
            .rounded(px(8.))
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
                    .min_w_0()
                    .flex()
                    .items_center()
                    .gap(px(4.))
                    .cursor_pointer()
                    .hover(|name| name.text_color(style::text()))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, event: &MouseDownEvent, window, cx| {
                            this.show_spaces_menu(event.position, window, cx);
                        }),
                    )
                    // Claude's space has Claude's mark, and a green dot while
                    // a Claude session is connected.
                    .children(space.claude.then(|| sized_icon("icons/asterisk.svg", claude_color(), 13.)))
                    .child(
                        div()
                            .min_w_0()
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .text_ellipsis()
                            .child(match (&space.icon, self.is_private()) {
                                (_, true) => format!("Finestra privata · {}", space.name),
                                (Some(icon), false) => format!("{icon}  {}", space.name),
                                (None, false) => space.name.clone(),
                            }),
                    )
                    .children((space.claude && !crate::claude::sessions(cx).is_empty()).then(|| {
                        div().size(px(6.)).flex_none().rounded_full().bg(style::hex("#10B981").map(gpui::Hsla::from).unwrap_or(style::accent()))
                    }))
                    .child(sized_icon("icons/chevron-down.svg", style::faint_text(), 12.))
                    .into_any_element(),
            })
            // While Claude works: «Ferma»; once stopped: «Riprendi».
            .children(pill)
            .children(dots)
            .child(
                div()
                    .id("new-tab")
                    .size(px(24.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(6.))
                    .cursor_pointer()
                    .hover(|button| button.bg(style::veil(0.08)))
                    .tooltip(tip("Nuova scheda   ⌘T"))
                    .on_click(cx.listener(|this, _, window, cx| this.on_new_tab(&NewTab, window, cx)))
                    .child(icon("icons/plus.svg", style::muted())),
            )
    }

    pub(super) fn render_tab(&self, tab: &Tab, cx: &mut Context<Self>) -> impl IntoElement {
        let id: TabId = tab.id;
        let active = self.active == Some(id);
        let group = SharedString::from(format!("tab-{id}"));
        let indicator = if tab.media.pip || self.floating_tab() == Some(id) {
            Some("icons/picture-in-picture-2.svg")
        } else if tab.muted {
            Some("icons/volume-x.svg")
        } else if tab.media.audible {
            Some("icons/volume-2.svg")
        } else {
            None
        };
        let capture = if tab.camera {
            Some("icons/video.svg")
        } else if tab.microphone {
            Some("icons/mic.svg")
        } else {
            None
        };
        div()
            .id(("tab", id as usize))
            .group(group.clone())
            .when(tab.folder.is_some(), |row| row.ml(px(16.)))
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
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                    this.show_tab_menu(id, event.position, window, cx);
                }),
            )
            .active(|row| row.bg(style::veil(0.13)))
            .on_hover(cx.listener(move |this, hovered: &bool, window, cx| this.hover_tab(id, *hovered, window, cx)))
            .on_drag(DraggedTab { id, label: tab.label() }, |dragged, _, _, cx| {
                cx.new(|_| DragPreview::new(dragged.label.clone()))
            })
            .drag_over::<DraggedTab>(|row, _, _, _| row.border_t_2().border_color(style::accent()))
            .on_drop(cx.listener(move |this, dragged: &DraggedTab, window, cx| {
                cx.stop_propagation();
                this.drop_tab(dragged.id, DropTarget::Before(id), window, cx);
            }))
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
            // Lent to Claude: Claude's mark; a click takes it back.
            .children(tab.lent.then(|| {
                tab_badge(("lent", id as usize), "icons/asterisk.svg", claude_color())
                    .tooltip(tip("Data a Claude: un clic la riprende"))
                    .on_click(cx.listener(move |this, _, _, cx| this.toggle_claude_lend(id, cx)))
            }))
            .children(capture.map(|path| {
                tab_badge(("capture", id as usize), path, style::danger())
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.on_stop_capture_by_id(&super::StopCaptureById(id), window, cx);
                    }))
            }))
            .children(indicator.map(|path| {
                tab_badge(("sound", id as usize), path, style::muted())
                    .on_click(cx.listener(move |this, _, _, cx| this.toggle_mute(id, cx)))
            }))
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
                    .cursor_pointer()
                    .hover(|close| close.bg(style::veil(0.10)))
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .on_click(cx.listener(move |this, _, window, cx| this.close_tab(id, window, cx)))
                    .child(icon("icons/x.svg", style::muted())),
            )
            .with_animation(("tab-in", id as usize), motion::entrance(), |row, delta| {
                row.opacity(delta).ml(px(-10. * (1. - delta)))
            })
    }

    /// The bottom of the sidebar: the sections, the day's panels and the
    /// downloads, each lit while it shows.
    fn render_bottom_bar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        use super::day_panel::DayPanel;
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
            .when(self.downloads_open, |button| button.bg(style::veil(0.10)))
            .hover(|button| button.bg(style::veil(0.07)))
            .tooltip(tip("Download   ⇧⌘J"))
            .on_click(cx.listener(|this, _, _, cx| {
                this.downloads_open = !this.downloads_open;
                this.day_panel = None;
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
        // The sections: history, downloads, themes, settings.
        let sections = self.sections_bounds.clone();
        let sections_button = div()
            .id("sections")
            .relative()
            .size(px(28.))
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(7.))
            .cursor_pointer()
            .when(self.popover_is(crate::popover::PopoverKind::Sections), |button| button.bg(style::veil(0.10)))
            .hover(|button| button.bg(style::veil(0.07)))
            .tooltip(tip("Sezioni"))
            .on_click(cx.listener(|this, _, window, cx| this.on_show_sections(&super::ShowSections, window, cx)))
            .child(icon("icons/layout-grid.svg", style::muted()))
            .child(
                canvas(move |area, _, _| sections.set(Some(area)), |_, _, _, _| {})
                    .absolute()
                    .size_full(),
            );
        let due = crate::day::due_now(cx);
        let panel_button = |panel: DayPanel, id: &'static str, path: &'static str, label: &'static str, badge: usize| {
            let on = self.day_panel == Some(panel);
            div()
                .id(id)
                .relative()
                .size(px(28.))
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(7.))
                .cursor_pointer()
                .when(on, |button| button.bg(style::veil(0.10)))
                .hover(|button| button.bg(style::veil(0.07)))
                .tooltip(tip(label))
                .on_click(cx.listener(move |this, _, window, cx| this.toggle_day_panel(panel, window, cx)))
                .child(icon(path, if on { style::text() } else { style::muted() }))
                .when(badge > 0, |button| {
                    button.child(
                        div()
                            .absolute()
                            .top(px(1.))
                            .right(px(0.))
                            .min_w(px(13.))
                            .h(px(13.))
                            .px(px(3.))
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded_full()
                            .bg(style::accent())
                            .text_size(px(8.5))
                            .font_weight(gpui::FontWeight::BOLD)
                            .text_color(gpui::white())
                            .child(SharedString::from(badge.min(99).to_string())),
                    )
                })
        };
        div()
            .h(px(44.))
            .flex_none()
            .flex()
            .items_center()
            .justify_between()
            .px(px(10.))
            .child(sections_button)
            .child(panel_button(DayPanel::Activities, "bottom-activities", "icons/list-todo.svg", "Attività   ⇧⌘K", due))
            .child(panel_button(DayPanel::Notes, "bottom-notes", "icons/file-text.svg", "Note   ⇧⌘E", 0))
            .child(panel_button(DayPanel::Time, "bottom-time", "icons/timer.svg", "Tempo   ⇧⌘U", 0))
            .child(panel_button(DayPanel::Bookmarks, "bottom-bookmarks", "icons/bookmark.svg", "Segnalibri   ⇧⌘B", 0))
            .child(downloads_button)
    }

    /// Recent downloads, above the bottom bar: a click opens the file.
    fn render_downloads(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let items: Vec<Item> = cx.global::<Downloads>().items.iter().take(60).cloned().collect();
        let rows = items.into_iter().map(|item| {
            let id = item.id;
            let path = item.path.clone();
            let reveal_path = item.path.clone();
            let running = item.status == Status::Running;
            let paused = item.status == Status::Paused;
            let detail: SharedString = match item.status {
                // No folder yet: it waits for the user's choice.
                Status::Running if item.path.is_none() => "In attesa…".into(),
                Status::Running => match item.fraction() {
                    Some(fraction) => format!(
                        "{} di {} · {}%",
                        format_size(item.received.max(0) as u64),
                        format_size(item.total.max(0) as u64),
                        (fraction * 100.).round()
                    ),
                    None => format_size(item.received.max(0) as u64),
                },
                Status::Paused if item.resume.is_none() => "In pausa…".into(),
                Status::Paused => match item.fraction() {
                    Some(fraction) => format!("In pausa · {}%", (fraction * 100.).round()),
                    None => "In pausa".into(),
                },
                Status::Done if !item.exists() => "Spostato o eliminato".into(),
                Status::Done => format_size(item.received.max(0) as u64),
                Status::Failed => "Non riuscito".into(),
                Status::Cancelled => "Annullato".into(),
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
                .active(|row| row.bg(style::veil(0.12)))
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
                // Pause while it runs, go on while it waits.
                .when(running || paused, |row| {
                    row.child(
                        div()
                            .id(("download-pause", id as usize))
                            .size(px(22.))
                            .flex_none()
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded(px(6.))
                            .cursor_pointer()
                            .hover(|button| button.bg(style::veil(0.10)))
                            .active(|button| button.bg(style::veil(0.16)))
                            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                            .on_click(cx.listener(move |this, _, window, cx| {
                                if running {
                                    this.on_pause_download(&super::PauseDownload(id), window, cx);
                                } else {
                                    this.on_resume_download(&super::ResumeDownload(id), window, cx);
                                }
                            }))
                            .child(icon(if running { "icons/pause.svg" } else { "icons/play.svg" }, style::muted())),
                    )
                })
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
                        .cursor_pointer()
                        .hover(|button| button.bg(style::veil(0.10)))
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .on_click(move |_, _, cx| {
                            if running || paused {
                                downloads::cancel(id, cx);
                            } else if let Some(path) = &reveal_path {
                                downloads::reveal(path);
                            }
                        })
                        .child(icon(
                            if running || paused { "icons/x.svg" } else { "icons/folder-open.svg" },
                            style::muted(),
                        )),
                )
                .on_mouse_down(
                    MouseButton::Right,
                    cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                        this.show_download_menu(id, event.position, window, cx);
                    }),
                )
        })
        .collect::<Vec<_>>();
        let empty = cx.global::<Downloads>().items.is_empty();

        div()
            .id("downloads-view")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .px(px(10.))
            .pb(px(10.))
            .flex()
            .flex_col()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(
                div()
                    .mt(px(14.))
                    .mb(px(4.))
                    .h(px(28.))
                    .flex()
                    .items_center()
                    .gap(px(4.))
                    .text_size(px(12.))
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .text_color(style::muted())
                    .child(
                        div()
                            .id("downloads-back")
                            .size(px(24.))
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded(px(6.))
                            .cursor_pointer()
                            .hover(|button| button.bg(style::veil(0.08)))
                            .active(|button| button.bg(style::veil(0.14)))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.downloads_open = false;
                                cx.notify();
                            }))
                            .child(icon("icons/chevron-left.svg", style::muted())),
                    )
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
                        .mt(px(40.))
                        .flex()
                        .flex_col()
                        .items_center()
                        .gap(px(10.))
                        .text_size(px(12.5))
                        .text_color(style::faint_text())
                        .child(sized_icon("icons/arrow-down-to-line.svg", style::faint(), 22.))
                        .child("Nessun download"),
                )
            })
            .children(rows)
            // From the right, as a page that opens over the tabs.
            .with_animation("downloads-in", motion::entrance(), |view, delta| {
                view.opacity(delta).ml(px(18. * (1. - delta)))
            })
    }

    /// The docked video and its controls, above the bottom bar.
    fn render_dock(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let tab = self.docked.and_then(|id| self.tab(id));
        let web = tab.and_then(|tab| tab.web.clone());
        let playing = tab.is_some_and(|tab| tab.media.playing);
        let title = tab.map(Tab::label).unwrap_or_default();
        let content = self.content.clone();
        let pressed = self.dock_press.is_some();
        let width = self.sidebar_width(cx) - 20.;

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

    /// On Windows: the strip above the page, which moves the window, with
    /// its buttons at the right (riduci, ingrandisci, chiudi), as Windows
    /// draws them.
    fn render_window_controls(&self, maximized: bool) -> impl IntoElement {
        let red: gpui::Hsla = style::hex("#C42B1C").map(Into::into).unwrap_or(style::veil(0.2));
        let button = |id: &'static str, icon: &'static str, area: WindowControlArea, close: bool| {
            div()
                .id(id)
                .w(px(46.))
                .h_full()
                .flex()
                .items_center()
                .justify_center()
                .window_control_area(area)
                .hover(move |button| button.bg(if close { red } else { style::veil(0.08) }))
                .child(sized_icon(icon, style::muted(), 14.))
        };
        div()
            .absolute()
            .top_0()
            .left_0()
            .right_0()
            .h(px(style::CAPTION))
            .flex()
            .flex_row()
            .child(div().id("caption-drag").flex_1().h_full().window_control_area(WindowControlArea::Drag))
            .child(button("caption-min", "icons/minus.svg", WindowControlArea::Min, false))
            .child(button(
                "caption-max",
                if maximized { "icons/copy.svg" } else { "icons/square.svg" },
                WindowControlArea::Max,
                false,
            ))
            .child(button("caption-close", "icons/x.svg", WindowControlArea::Close, true))
    }

    fn render_page(&self, phase: f32, devtools: Option<AnyElement>, maximized: bool, cx: &mut Context<Self>) -> impl IntoElement {
        let content = self.content.clone();
        let web = self.active_tab().and_then(|tab| tab.web.clone());
        let opened = self.active_tab().is_some_and(Tab::opened);
        let beside = self.split.and_then(|id| self.tab(id)).and_then(|tab| tab.web.clone());
        // The developer tools' device view: the page at a device's size.
        let device = self.devtools.as_ref().and_then(|tools| tools.device);

        let caption = style::draws_window_controls();
        // Claude is working on the page in view: its edge lights up in
        // Claude's orange, outside the page, where the page cannot reach.
        let claude_at_work = self.active.is_some_and(|id| self.claude_can_use(id)) && crate::claude::working(cx);
        div()
            .relative()
            .flex_1()
            .min_h_0()
            .min_w_0()
            .h_full()
            .pt(px(if caption { style::CAPTION } else { style::GAP * (1. - phase) }))
            .pb(px(style::GAP))
            .pl(px(style::GAP * phase))
            .pr(px(style::GAP))
            .when(caption, |column| column.child(self.render_window_controls(maximized)))
            .child(
                div()
                    .id("page")
                    .size_full()
                    .flex()
                    .flex_col()
                    .rounded(px(10.))
                    .bg(style::color(style::PANEL))
                    // The page floats: a soft shadow under it and a thread
                    // of light along its edge.
                    .shadow_lg()
                    .border_1()
                    .border_color(style::veil(if style::is_light() { 0.5 } else { 0.07 }))
                    .when(claude_at_work, |page| {
                        page.border_color(claude_color()).shadow(vec![gpui::BoxShadow {
                            color: claude_color().opacity(0.55),
                            offset: gpui::point(px(0.), px(0.)),
                            blur_radius: px(16.),
                            spread_radius: px(1.),
                            inset: false,
                        }])
                    })
                    .overflow_hidden()
                    // ⌘F: the find bar takes the top of the panel, the page
                    // the rest.
                    .children(self.find_bar())
                    // The page, and Sail's developer tools at its right.
                    .child(
                        div().flex_1().min_h_0().flex().flex_row().child(
                        div()
                            .relative()
                            .flex_1()
                            .min_w_0()
                            .h_full()
                            // Nothing open: the sky of the hour, the name and
                            // how to start.
                            .when(!opened, |area| area.child(self.render_start(cx)))
                            // A sleeping tab coming back: its last picture,
                            // until the page is drawn again.
                            .children(self.waking_picture())
                            // Its video is in Sail's picture-in-picture window.
                            .children(self.floating_placeholder(cx))
                            .children(self.render_device_bar(cx))
                            .child(
                                canvas(
                                    move |bounds, _, _| {
                                        // Side by side: the page in view on the
                                        // left, the other on the right.
                                        let (left, right) = match &beside {
                                            Some(_) => {
                                                let half = (bounds.size.width - px(style::GAP)) / 2.;
                                                let mut left = bounds;
                                                left.size.width = half;
                                                let mut right = bounds;
                                                right.origin.x += half + px(style::GAP);
                                                right.size.width = half;
                                                (left, Some(right))
                                            }
                                            None => (bounds, None),
                                        };
                                        content.set(Some(left));
                                        if let Some(web) = web {
                                            match device {
                                                Some(view) => {
                                                    let (frame, scale) = super::devtools::device_frame(view, left);
                                                    place(&web, frame);
                                                    web.set_magnification(1.);
                                                    web.set_view_scale(scale);
                                                }
                                                None => {
                                                    place(&web, left);
                                                    web.set_magnification(1.);
                                                    web.set_view_scale(1.);
                                                }
                                            }
                                        }
                                        if let (Some(web), Some(right)) = (beside, right) {
                                            place(&web, right);
                                        }
                                    },
                                    |_, _, _, _| {},
                                )
                                .absolute()
                                .size_full(),
                            ),
                        )
                        .children(devtools),
                    ),
            )
    }
}

/// A small button on a tab row: its sound, its camera.
fn tab_badge(id: (&'static str, usize), path: &'static str, color: gpui::Hsla) -> gpui::Stateful<gpui::Div> {
    div()
        .id(id)
        .flex_none()
        .size(px(20.))
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(5.))
        .cursor_pointer()
        .hover(|button| button.bg(style::veil(0.10)))
        .active(|button| button.bg(style::veil(0.16)))
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .child(icon(path, color))
}

/// A small button inside the address field; `on` shows it lit.
fn address_button(id: &'static str, path: &'static str, on: bool) -> gpui::Stateful<gpui::Div> {
    div()
        .id(id)
        .flex_none()
        .size(px(24.))
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(6.))
        .cursor_pointer()
        .when(on, |button| button.bg(style::accent().opacity(0.25)))
        .hover(|button| button.bg(style::veil(0.12)))
        .active(|button| button.bg(style::veil(0.18)))
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .child(icon(path, if on { style::text() } else { style::muted() }))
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

impl Browser {
    /// «Ferma» while Claude works, «Riprendi» once the user stopped it.
    fn render_claude_pill(&self, cx: &mut Context<Self>) -> Option<gpui::AnyElement> {
        let stopped = crate::claude::stopped(cx);
        if !stopped && !crate::claude::working(cx) {
            return None;
        }
        let (label, tip_text) = if stopped { ("Riprendi", "Claude può continuare") } else { ("Ferma", "Ferma Claude") };
        Some(
            div()
                .id("claude-stop")
                .flex_none()
                .h(px(20.))
                .px(px(8.))
                .flex()
                .items_center()
                .rounded_full()
                .text_size(px(11.))
                .font_weight(gpui::FontWeight::SEMIBOLD)
                .when(!stopped, |pill| pill.bg(claude_color()).text_color(gpui::white()))
                .when(stopped, |pill| pill.bg(style::veil(0.10)).text_color(style::text()))
                .cursor_pointer()
                .hover(|pill| pill.opacity(0.85))
                .tooltip(tip(tip_text))
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_click(move |_, _, cx| {
                    if stopped {
                        crate::claude::resume(cx);
                    } else {
                        crate::claude::stop(cx);
                    }
                })
                .child(label)
                .into_any_element(),
        )
    }
}

/// Claude's orange, for its space.
fn claude_color() -> gpui::Hsla {
    style::hex(crate::claude::COLOR).map(gpui::Hsla::from).unwrap_or(style::accent())
}
