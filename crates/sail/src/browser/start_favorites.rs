//! The favorites on the new tab, when the settings want them there: six
//! to a page, a sideways swipe (or the dots under them) to the next six,
//! and a + after the last to add one. They are the sidebar's favorites:
//! a click shows the favorite's tab.

use gpui::{
    AnimationExt, AnyElement, Context, InteractiveElement, IntoElement, MouseButton, MouseDownEvent, ParentElement,
    ScrollEvent, SharedString, StatefulInteractiveElement, Styled, TouchPhase, div, px,
};

use super::Browser;
use super::start::{frost, glass, glass_hover, light};
use crate::services::Favicons;
use crate::widgets::{big_site_icon, sized_icon};

/// Favorites on a page.
const PER_PAGE: usize = 6;
/// How far a swipe goes before it turns the page.
const SWIPE: f32 = 50.;

impl Browser {
    pub(super) fn render_favorite_pages(&self, cx: &mut Context<Self>) -> AnyElement {
        let favorites: Vec<(u64, String, SharedString)> = self
            .favorites()
            .map(|tab| (tab.id, tab.url.clone(), tab.label()))
            .collect();
        // The + is the last tile.
        let tiles = favorites.len() + 1;
        let pages = tiles.div_ceil(PER_PAGE).max(1);
        let page = self.home_page.min(pages - 1);
        let from = self.home_from;
        let shown: Vec<AnyElement> = (page * PER_PAGE..((page + 1) * PER_PAGE).min(tiles))
            .enumerate()
            .map(|(slot, index)| match favorites.get(index) {
                Some((id, url, label)) => self.favorite_tile(slot, *id, url, label.clone(), cx),
                None => add_tile(slot, cx),
            })
            .collect();
        let dots = (0..pages).filter(|_| pages > 1).map(|index| {
            let on = index == page;
            div()
                .id(("favorites-dot", index))
                .size(px(14.))
                .flex()
                .items_center()
                .justify_center()
                .cursor_pointer()
                .on_click(cx.listener(move |this, _, _, cx| this.turn_favorites_to(index, cx)))
                .child(div().size(px(if on { 7. } else { 6. })).rounded_full().bg(light(if on { 0.95 } else { 0.4 })))
        });
        div()
            .id("favorite-pages")
            .mt(px(22.))
            .flex()
            .flex_col()
            .items_center()
            .gap(px(10.))
            .on_scroll(cx.listener(|this, event: &ScrollEvent, _, cx| this.swipe_favorites(event, cx)))
            .child(
                div()
                    .flex()
                    .justify_center()
                    .gap(px(10.))
                    .children(shown)
                    .with_animation(("favorites-page", page), crate::motion::entrance(), move |row, delta| {
                        row.opacity(0.35 + 0.65 * delta).ml(px(from * 40. * (1. - delta)))
                    }),
            )
            .child(div().h(px(14.)).flex().gap(px(4.)).children(dots))
            .into_any_element()
    }

    fn favorite_tile(&self, slot: usize, id: u64, url: &str, label: SharedString, cx: &mut Context<Self>) -> AnyElement {
        frost(glass(div()), format!("favorite-slot-{slot}"), 14.)
            .id(("home-favorite", id as usize))
            .w(px(104.))
            .h(px(88.))
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(px(8.))
            .rounded(px(14.))
            .cursor_pointer()
            .hover(|tile| tile.bg(glass_hover()))
            .on_click(cx.listener(move |this, _, window, cx| {
                this.activate(Some(id), window, cx);
                this.focus_page(window, cx);
            }))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |this, event: &MouseDownEvent, window, cx| this.show_tab_menu(id, event.position, window, cx)),
            )
            .child(big_site_icon(Favicons::for_page(cx, url), label.clone()))
            .child(
                div()
                    .w_full()
                    .px(px(8.))
                    .text_size(px(11.5))
                    .text_color(light(0.85))
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .text_ellipsis()
                    .text_center()
                    .child(label),
            )
            .into_any_element()
    }

    /// Two fingers sideways: one page per swipe, whichever way.
    fn swipe_favorites(&mut self, event: &ScrollEvent, cx: &mut Context<Self>) {
        if event.touch_phase == TouchPhase::Started {
            self.home_swipe = 0.;
            self.home_swipe_done = false;
        }
        let delta = event.delta.pixel_delta(px(20.));
        let (across, down) = (f32::from(delta.x), f32::from(delta.y));
        if self.home_swipe_done || across.abs() <= down.abs() {
            return;
        }
        self.home_swipe += across;
        let pages = (self.favorites().count() + 1).div_ceil(PER_PAGE).max(1);
        let page = self.home_page.min(pages - 1);
        if self.home_swipe <= -SWIPE && page + 1 < pages {
            self.home_swipe_done = true;
            self.turn_favorites_to(page + 1, cx);
        } else if self.home_swipe >= SWIPE && page > 0 {
            self.home_swipe_done = true;
            self.turn_favorites_to(page - 1, cx);
        }
    }

    fn turn_favorites_to(&mut self, page: usize, cx: &mut Context<Self>) {
        if page == self.home_page {
            return;
        }
        // The new page comes in from the side it was swiped from.
        self.home_from = if page > self.home_page { 1. } else { -1. };
        self.home_page = page;
        cx.notify();
    }
}

/// The + after the favorites: a small window to add one.
fn add_tile(slot: usize, cx: &mut Context<Browser>) -> AnyElement {
    frost(glass(div()), format!("favorite-slot-{slot}"), 14.)
        .id("home-favorite-add")
        .w(px(104.))
        .h(px(88.))
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .gap(px(8.))
        .rounded(px(14.))
        .cursor_pointer()
        .hover(|tile| tile.bg(glass_hover()))
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .on_click(cx.listener(|this, _, window, cx| this.show_add_site(window, cx)))
        .child(
            div()
                .size(px(32.))
                .flex()
                .items_center()
                .justify_center()
                .rounded_full()
                .border_1()
                .border_dashed()
                .border_color(light(0.5))
                .child(sized_icon("icons/plus.svg", light(0.85), 15.)),
        )
        .child(div().text_size(px(11.5)).text_color(light(0.75)).child("Aggiungi"))
        .into_any_element()
}
