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
use crate::backdrop::Backdrop;
use crate::sky::Sky;
use crate::style;
use crate::widgets::{big_site_icon, pretty_url, sized_icon, thousands};
use crate::{clock, motion, stats};

thread_local! {
    /// The new tab is drawn without a picture: the theme's colors.
    static PLAIN: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// While the new tab is drawn: its picture blurred, where the page
    /// was, and where each glass was, for the frost under them.
    static FROSTING: std::cell::RefCell<Option<Frosting>> = const { std::cell::RefCell::new(None) };
}

struct Frosting {
    /// The window's own pieces start with it.
    tag: String,
    picture: String,
    blurred: std::sync::Arc<image::RgbaImage>,
    area: Option<gpui::Bounds<gpui::Pixels>>,
    places: std::rc::Rc<std::cell::RefCell<std::collections::HashMap<String, gpui::Bounds<gpui::Pixels>>>>,
}

/// Frosted glass under an element of the new tab: the piece of the
/// blurred picture it covers, drawn at its own size and rounded as it is,
/// a neutral veil with a little light on top to read on, a little more
/// light under the pointer. Elements made with it get their layers first,
/// under what they hold.
pub(super) fn frost<E: ParentElement + Styled + InteractiveElement>(element: E, key: impl Into<String>, radius: f32) -> E {
    let key = key.into();
    FROSTING.with_borrow(|frosting| {
        let Some(frosting) = frosting else { return element };
        let places = frosting.places.clone();
        let place = places.borrow().get(&key).copied();
        let cut_key = format!("{}:{key}", frosting.tag);
        let piece = match (place, frosting.area) {
            (Some(place), Some(area)) => {
                let relative = gpui::Bounds { origin: place.origin - area.origin, size: place.size };
                crate::frost::cut(&cut_key, &frosting.picture, &frosting.blurred, relative, area.size, crate::frost::PIECE_SCALE)
            }
            _ => None,
        };
        let inner = (radius - 1.).max(0.);
        let group = SharedString::from(format!("frost-{key}"));
        let recorder_key = key.clone();
        // Under the piece nothing dark: its edges meet the sky.
        let element = if piece.is_some() { element.bg(gpui::transparent_black()).border_color(light(0.24)) } else { element };
        element
            .relative()
            .group(group.clone())
            .children(piece.map(|piece| {
                img(gpui::ImageSource::Render(piece))
                    .absolute()
                    .top_0()
                    .left_0()
                    .size_full()
                    .object_fit(gpui::ObjectFit::Fill)
                    .rounded(px(inner))
            }))
            .child(
                div()
                    .absolute()
                    .top_0()
                    .left_0()
                    .size_full()
                    .rounded(px(inner))
                    .bg(gpui::linear_gradient(
                        180.,
                        gpui::linear_color_stop(hsla(0., 0., 1., 0.10), 0.),
                        gpui::linear_color_stop(hsla(0., 0., 0., 0.16), 1.),
                    )),
            )
            .child(
                div()
                    .absolute()
                    .top_0()
                    .left_0()
                    .size_full()
                    .rounded(px(inner))
                    .invisible()
                    .bg(hsla(0., 0., 1., 0.08))
                    .group_hover(group, |light| light.visible()),
            )
            .child(
                gpui::canvas(
                    move |bounds, window, _| {
                        let old = places.borrow_mut().insert(recorder_key.clone(), bounds);
                        if old != Some(bounds) {
                            window.refresh();
                        }
                    },
                    |_, _, _, _| {},
                )
                .absolute()
                .top_0()
                .left_0()
                .size_full(),
            )
    })
}

fn plain() -> bool {
    PLAIN.with(std::cell::Cell::get)
}

/// What starts the keys of a window's pieces of frost.
pub(super) fn frost_tag(id: gpui::EntityId) -> String {
    format!("{}:", id.as_u64())
}

/// The words' color: white over a picture, the theme's text without one.
pub(super) fn light(alpha: f32) -> Hsla {
    if plain() { style::text().opacity(alpha) } else { hsla(0., 0., 1., alpha) }
}

/// The glass of the things on the picture: a little darker than it, with
/// a thread of light along the edge; a veil of the theme without one.
pub(super) fn glass<E: Styled>(element: E) -> E {
    if plain() {
        return element.bg(style::veil(0.05)).border_1().border_color(style::veil(0.09));
    }
    element
        .bg(hsla(220. / 360., 0.35, 0.08, 0.34))
        .border_1()
        .border_color(light(0.16))
}

/// The darker glass under the pointer.
pub(super) fn glass_hover() -> Hsla {
    if plain() { style::veil(0.09) } else { hsla(220. / 360., 0.35, 0.08, 0.38) }
}

/// The sites on the new tab, in one row.
const MOST_SITES: usize = 6;

/// A greeting for the hour.
fn greeting(hour: u32) -> &'static str {
    match hour {
        5..=11 => "Buongiorno",
        12..=17 => "Buon pomeriggio",
        18..=22 => "Buonasera",
        _ => "Buonanotte",
    }
}

impl Browser {
    pub(super) fn render_start(&self, cx: &mut Context<Self>) -> AnyElement {
        let now = clock::now();
        let backdrop = crate::backdrop::current(cx);
        // The cards of the day only where they fit.
        let room_for_cards = self
            .content
            .get()
            .is_none_or(|page| f32::from(page.size.height) >= super::start_cards::ROOM_FOR_CARDS);
        PLAIN.with(|cell| cell.set(backdrop == Backdrop::Plain));
        // The picture blurred, for the frost under the glass.
        let blurred = match &backdrop {
            Backdrop::Sky | Backdrop::Painting => {
                let (sky, woven) = (Sky::now(now), backdrop == Backdrop::Sky);
                let key = format!("{sky:?}-{woven}");
                crate::frost::blurred(&key, move || Some(sky.bytes(woven).to_vec()), cx).map(|image| (key, image))
            }
            Backdrop::Picture(path) => {
                let (key, path) = (path.display().to_string(), path.clone());
                crate::frost::blurred(&key, move || std::fs::read(path).ok(), cx).map(|image| (key, image))
            }
            Backdrop::Plain => None,
        };
        FROSTING.with_borrow_mut(|frosting| {
            *frosting = blurred.map(|(picture, blurred)| Frosting {
                tag: frost_tag(cx.entity_id()),
                picture,
                blurred,
                area: self.start_area.get(),
                places: self.start_glass.clone(),
            });
        });
        let area = self.start_area.clone();
        let picture: Option<AnyElement> = match backdrop {
            Backdrop::Sky | Backdrop::Painting => Some(
                img(Sky::now(now).image(backdrop == Backdrop::Sky, cx))
                    .absolute()
                    .size_full()
                    .object_fit(gpui::ObjectFit::Cover)
                    .rounded(px(10.))
                    .into_any_element(),
            ),
            // The author's picture, a little darker so the words read.
            Backdrop::Picture(path) => Some(
                div()
                    .absolute()
                    .size_full()
                    .child(
                        img(path)
                            .absolute()
                            .size_full()
                            .object_fit(gpui::ObjectFit::Cover)
                            .rounded(px(10.)),
                    )
                    .child(div().absolute().size_full().rounded(px(10.)).bg(hsla(0., 0., 0., 0.18)))
                    .into_any_element(),
            ),
            Backdrop::Plain => None,
        };
        let letters = "SAIL".chars().map(|letter| {
            div()
                .text_size(px(58.))
                .font_weight(gpui::FontWeight::LIGHT)
                .text_color(light(0.96))
                .child(SharedString::from(letter.to_string()))
        });
        let start = div()
            .absolute()
            .size_full()
            .child(
                gpui::canvas(move |bounds, _, _| area.set(Some(bounds)), |_, _, _, _| {})
                    .absolute()
                    .top_0()
                    .left_0()
                    .size_full(),
            )
            .children(picture)
            .child(
                div()
                    .absolute()
                    .size_full()
                    .flex()
                    .flex_col()
                    .items_center()
                    .justify_center()
                    .pb(px(40.))
                    .child(
                        div()
                            .mb(px(4.))
                            .text_size(px(15.))
                            .text_color(light(0.78))
                            .child(greeting(now.hour)),
                    )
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
                    .children(self.render_top_sites(cx))
                    .when(room_for_cards, |column| column.child(self.render_cards(cx))),
            )
            .child(self.render_chips(cx))
            .child(self.render_backdrop_button(cx))
            .child(self.render_theme_button(cx))
            .into_any_element();
        FROSTING.with_borrow_mut(|frosting| *frosting = None);
        start
    }

    /// The button beside the backdrop's that opens the palette of themes.
    fn render_theme_button(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let open = self.theme_panel.is_some();
        frost(glass(div()), "theme-button", 16.)
            .id("theme-button")
            .absolute()
            .top(px(14.))
            .right(px(54.))
            .size(px(32.))
            .flex()
            .items_center()
            .justify_center()
            .rounded_full()
            .cursor_pointer()
            .when(open, |button| button.bg(glass_hover()))
            .hover(|button| button.bg(glass_hover()))
            .on_mouse_down(
                gpui::MouseButton::Left,
                cx.listener(|this, _, window, cx| {
                    cx.stop_propagation();
                    this.toggle_theme_panel(window, cx);
                }),
            )
            .child(sized_icon("icons/palette.svg", light(0.8), 15.))
    }

    /// The button in the corner that changes the backdrop.
    fn render_backdrop_button(&self, cx: &mut Context<Self>) -> impl IntoElement {
        frost(glass(div()), "backdrop-button", 16.)
            .id("backdrop-button")
            .absolute()
            .top(px(14.))
            .right(px(14.))
            .size(px(32.))
            .flex()
            .items_center()
            .justify_center()
            .rounded_full()
            .cursor_pointer()
            .hover(|button| button.bg(glass_hover()))
            .on_mouse_down(
                gpui::MouseButton::Left,
                cx.listener(|this, event: &gpui::MouseDownEvent, window, cx| {
                    cx.stop_propagation();
                    this.show_backdrop_menu(event.position, window, cx);
                }),
            )
            .child(sized_icon("icons/wallpaper.svg", light(0.8), 15.))
    }

    /// The backdrops to choose from, in a menu of macOS.
    pub fn show_backdrop_menu(
        &mut self,
        position: gpui::Point<gpui::Pixels>,
        window: &mut gpui::Window,
        cx: &mut Context<Self>,
    ) {
        use gpui_component::native_menu::NativeMenu;
        let settings = cx.global::<crate::settings::Settings>();
        let kind = settings.new_tab_background.clone();
        let has_picture = settings.new_tab_image.as_ref().is_some_and(|path| path.exists());
        let mut menu = NativeMenu::new()
            .menu_with_check("Cielo dell'ora in ASCII", kind == "sky", Box::new(super::SetBackdrop("sky".into())))
            .menu_with_check("Cielo dell'ora dipinto", kind == "painting", Box::new(super::SetBackdrop("painting".into())))
            .menu_with_check("Nessuno sfondo", kind == "none", Box::new(super::SetBackdrop("none".into())));
        if has_picture {
            menu = menu.menu_with_check("La mia immagine", kind == "image", Box::new(super::SetBackdrop("image".into())));
        }
        menu = menu.separator().menu(
            if has_picture { "Scegli un'altra immagine…" } else { "Scegli una mia immagine…" },
            Box::new(super::ChooseBackdropPicture),
        );
        window.focus(&self.focus, cx);
        menu.show(position, window, cx);
    }

    pub(super) fn on_hide_top_site(&mut self, action: &super::HideTopSite, _: &mut gpui::Window, cx: &mut Context<Self>) {
        let url = action.0.clone();
        crate::settings::update(cx, |settings| {
            if !settings.hidden_top_sites.contains(&url) {
                settings.hidden_top_sites.push(url);
            }
        });
        cx.notify();
    }

    pub(super) fn on_set_backdrop(&mut self, action: &super::SetBackdrop, _: &mut gpui::Window, cx: &mut Context<Self>) {
        crate::backdrop::set(&action.0, cx);
    }

    pub(super) fn on_choose_backdrop_picture(
        &mut self,
        _: &super::ChooseBackdropPicture,
        _: &mut gpui::Window,
        cx: &mut Context<Self>,
    ) {
        crate::backdrop::choose_picture(cx);
    }

    /// The search, as on the command bar: a click opens it.
    fn render_search(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let place = self.start_search.clone();
        // The bar opens in its place: under it, it stays out of sight.
        let covered = self.palette.is_some();
        frost(glass(div()), "start-search", 26.)
            .id("start-search")
            .relative()
            .when(covered, |search| search.opacity(0.))
            .mt(px(30.))
            .w(px(560.))
            .max_w_full()
            .h(px(52.))
            .px(px(18.))
            .flex()
            .items_center()
            .gap(px(12.))
            .rounded_full()
            .cursor_pointer()
            .hover(|search| search.bg(glass_hover()))
            .on_click(cx.listener(|this, _, window, cx| this.on_new_tab(&NewTab, window, cx)))
            // Where it is: the bar opens there.
            .child(gpui::canvas(move |bounds, _, _| place.set(Some(bounds)), |_, _, _, _| {}).absolute().top_0().left_0().size_full())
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
        // The sites the author took away stay away.
        let hidden = cx.global::<crate::settings::Settings>().hidden_top_sites.clone();
        let pages: Vec<_> = HistoryStore::most_visited(cx, MOST_SITES + hidden.len())
            .into_iter()
            .filter(|page| !hidden.contains(&page.url))
            .take(MOST_SITES)
            .collect();
        if pages.is_empty() {
            return None;
        }
        let tiles = pages.into_iter().enumerate().map(|(index, page)| {
            let url = page.url.clone();
            let label: SharedString =
                if page.title.is_empty() { pretty_url(&page.url).into() } else { page.title.clone().into() };
            frost(glass(div()), format!("top-site-{index}"), 14.)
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
                .hover(|tile| tile.bg(glass_hover()))
                .active(|tile| tile.bg(glass_hover()))
                .on_click({
                    let url = url.clone();
                    cx.listener(move |this, _, window, cx| this.load_url(url.clone(), window, cx))
                })
                // A right click takes the site off the new tab.
                .on_mouse_down(
                    gpui::MouseButton::Right,
                    cx.listener(move |this, event: &gpui::MouseDownEvent, window, cx| {
                        use gpui_component::native_menu::NativeMenu;
                        window.focus(&this.focus, cx);
                        NativeMenu::new()
                            .menu("Togli dalla nuova scheda", Box::new(super::HideTopSite(url.clone())))
                            .show(event.position, window, cx);
                    }),
                )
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
                .max_w(px(680.))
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
        // The card «Bloccati» says it, when the cards show.
        let cards = self
            .content
            .get()
            .is_none_or(|page| f32::from(page.size.height) >= super::start_cards::ROOM_FOR_CARDS);
        let mut chips: Vec<(&'static str, String)> = Vec::new();
        if !cards {
            chips.push((
                "icons/shield.svg",
                match blocked {
                    1 => "1 pubblicità o tracker bloccato oggi".to_string(),
                    count => format!("{} pubblicità e tracker bloccati oggi", thousands(count)),
                },
            ));
        }
        if sleeping > 0 {
            let tabs = if sleeping == 1 { "1 scheda dorme".to_string() } else { format!("{sleeping} schede dormono") };
            let text = if freed > 0 { format!("{tabs} · {} liberati", format_size(freed)) } else { tabs };
            chips.push(("icons/moon.svg", text));
        }
        // The card «Oggi» already says it, when the cards show.
        let due = crate::day::due_now(cx);
        if due > 0 && !cards {
            let text = if due == 1 { "1 attività per oggi".to_string() } else { format!("{due} attività per oggi") };
            chips.push(("icons/check.svg", text));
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
            .children(chips.into_iter().enumerate().map(|(index, (icon, text))| {
                frost(glass(div()), format!("chip-{index}"), 14.)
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

#[cfg(test)]
mod tests {
    use crate::widgets::thousands;

    #[test]
    fn groups_thousands_with_dots() {
        assert_eq!(thousands(0), "0");
        assert_eq!(thousands(999), "999");
        assert_eq!(thousands(1000), "1.000");
        assert_eq!(thousands(1234567), "1.234.567");
    }
}
