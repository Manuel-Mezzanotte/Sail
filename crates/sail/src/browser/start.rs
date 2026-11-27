//! The new tab: a sky of the hour, the name, the time and the date, the
//! search, the sites visited most and, at the bottom, what Sail did today.

use gpui::{
    AnimationExt, AnyElement, Context, Hsla, InteractiveElement, IntoElement, ParentElement,
    SharedString, StatefulInteractiveElement, Styled, div, hsla, img, prelude::*, px,
};
use sail_core::downloads::format_size;

use super::{Browser, NewTab};
use crate::downloads::Downloads;
use crate::services::{Favicons, HistoryStore};
use crate::sky::Sky;
use crate::widgets::{big_site_icon, pretty_url, sized_icon};
use crate::{clock, motion, stats};

/// White, for the words over the sky.
fn light(alpha: f32) -> Hsla {
    hsla(0., 0., 1., alpha)
}

/// The glass of the things on the sky: a little darker than the sky, with
/// a thread of light along the edge.
fn glass<E: Styled>(element: E) -> E {
    element
        .bg(hsla(220. / 360., 0.35, 0.08, 0.26))
        .border_1()
        .border_color(light(0.16))
}

impl Browser {
    pub(super) fn render_start(&self, cx: &mut Context<Self>) -> AnyElement {
        let now = clock::now();
        let sky = Sky::now(now);
        let letters = "SAIL".chars().map(|letter| {
            div()
                .text_size(px(58.))
                .font_weight(gpui::FontWeight::LIGHT)
                .text_color(light(0.96))
                .child(SharedString::from(letter.to_string()))
        });
        div()
            .absolute()
            .size_full()
            .child(
                img(sky.image())
                    .absolute()
                    .size_full()
                    .object_fit(gpui::ObjectFit::Cover)
                    .rounded(px(10.)),
            )
            .child(
                div()
                    .absolute()
                    .size_full()
                    .flex()
                    .flex_col()
                    .items_center()
                    .justify_center()
                    .pb(px(40.))
                    .child(div().flex().gap(px(22.)).children(letters))
                    .child(
                        div()
                            .mt(px(6.))
                            .flex()
                            .gap(px(10.))
                            .text_size(px(16.))
                            .text_color(light(0.82))
                            .child(
                                div()
                                    .font_weight(gpui::FontWeight::SEMIBOLD)
                                    .child(SharedString::from(now.clock())),
                            )
                            .child(div().text_color(light(0.5)).child("·"))
                            .child(SharedString::from(now.date())),
                    )
                    .child(self.render_search(cx))
                    .children(self.render_top_sites(cx)),
            )
            .child(self.render_chips(cx))
            .into_any_element()
    }

    /// The search, as on the command bar: a click opens it.
    fn render_search(&self, cx: &mut Context<Self>) -> impl IntoElement {
        glass(div())
            .id("start-search")
            .mt(px(30.))
            .w(px(460.))
            .max_w_full()
            .h(px(44.))
            .px(px(16.))
            .flex()
            .items_center()
            .gap(px(10.))
            .rounded_full()
            .cursor_pointer()
            .hover(|search| search.bg(hsla(220. / 360., 0.35, 0.08, 0.36)))
            .on_click(cx.listener(|this, _, window, cx| this.on_new_tab(&NewTab, window, cx)))
            .child(sized_icon("icons/search.svg", light(0.7), 15.))
            .child(
                div()
                    .flex_1()
                    .text_size(px(14.))
                    .text_color(light(0.72))
                    .child("Cerca o apri un indirizzo"),
            )
            .child(div().text_size(px(12.)).text_color(light(0.5)).child("⌘T"))
    }

    /// The sites visited most, a click away.
    fn render_top_sites(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let pages = HistoryStore::most_visited(cx, 8);
        if pages.is_empty() {
            return None;
        }
        let tiles = pages.into_iter().enumerate().map(|(index, page)| {
            let url = page.url.clone();
            let label: SharedString =
                if page.title.is_empty() { pretty_url(&page.url).into() } else { page.title.clone().into() };
            glass(div())
                .id(("top-site", index))
                .w(px(104.))
                .h(px(88.))
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .gap(px(8.))
                .rounded(px(14.))
                .cursor_pointer()
                .hover(|tile| tile.bg(hsla(220. / 360., 0.35, 0.08, 0.38)))
                .active(|tile| tile.bg(hsla(220. / 360., 0.35, 0.08, 0.48)))
                .on_click(cx.listener(move |this, _, window, cx| this.load_url(url.clone(), window, cx)))
                .child(big_site_icon(Favicons::for_page(cx, &page.url), label.clone()))
                .child(
                    div()
                        .w_full()
                        .px(px(8.))
                        .text_size(px(11.5))
                        .text_color(light(0.8))
                        .overflow_hidden()
                        .whitespace_nowrap()
                        .text_ellipsis()
                        .text_center()
                        .child(label),
                )
                .with_animation(("top-site-in", index), motion::entrance(), |tile, delta| {
                    tile.opacity(delta).mt(px(8. * (1. - delta)))
                })
        });
        Some(
            div()
                .mt(px(22.))
                .max_w(px(470.))
                .flex()
                .flex_wrap()
                .justify_center()
                .gap(px(10.))
                .children(tiles)
                .into_any_element(),
        )
    }

    /// What Sail did today: the ads it stopped, the memory the sleeping
    /// tabs gave back, the downloads under way.
    fn render_chips(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let blocked = stats::blocked_today(cx);
        let (sleeping, freed) = self.sleeping();
        let downloading = cx.global::<Downloads>().running().count();
        let mut chips: Vec<(&'static str, String)> = vec![(
            "icons/shield.svg",
            match blocked {
                1 => "1 pubblicità o tracker bloccato oggi".to_string(),
                count => format!("{} pubblicità e tracker bloccati oggi", thousands(count)),
            },
        )];
        if sleeping > 0 {
            let tabs = if sleeping == 1 { "1 scheda dorme".to_string() } else { format!("{sleeping} schede dormono") };
            let text = if freed > 0 { format!("{tabs} · {} liberati", format_size(freed)) } else { tabs };
            chips.push(("icons/moon.svg", text));
        }
        if downloading > 0 {
            let text = if downloading == 1 {
                "1 download in corso".to_string()
            } else {
                format!("{downloading} download in corso")
            };
            chips.push(("icons/arrow-down-to-line.svg", text));
        }
        div()
            .absolute()
            .bottom(px(22.))
            .left_0()
            .right_0()
            .flex()
            .justify_center()
            .flex_wrap()
            .gap(px(8.))
            .children(chips.into_iter().map(|(icon, text)| {
                glass(div())
                    .flex()
                    .items_center()
                    .gap(px(7.))
                    .px(px(12.))
                    .py(px(6.))
                    .rounded_full()
                    .text_size(px(12.))
                    .text_color(light(0.86))
                    .child(sized_icon(icon, light(0.75), 13.))
                    .child(SharedString::from(text))
            }))
    }
}

/// `12.345`, as Italians write it.
fn thousands(count: u64) -> String {
    let digits = count.to_string();
    let mut out = String::new();
    for (index, digit) in digits.chars().enumerate() {
        if index > 0 && (digits.len() - index).is_multiple_of(3) {
            out.push('.');
        }
        out.push(digit);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::thousands;

    #[test]
    fn groups_thousands_with_dots() {
        assert_eq!(thousands(0), "0");
        assert_eq!(thousands(999), "999");
        assert_eq!(thousands(1000), "1.000");
        assert_eq!(thousands(1234567), "1.234.567");
    }
}
