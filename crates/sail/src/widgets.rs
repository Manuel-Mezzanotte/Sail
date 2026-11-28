//! Small pieces of Sail's interface shared by the window and its
//! overlays: icons, site icons and icon buttons.

use gpui::{
    AnyElement, App, ClickEvent, Hsla, InteractiveElement, IntoElement, MouseButton,
    ParentElement, SharedString, StatefulInteractiveElement, Styled, Window, div, img,
    prelude::*, px, svg,
};

use crate::style;

pub(crate) fn icon(path: &'static str, color: Hsla) -> impl IntoElement {
    sized_icon(path, color, 15.)
}

pub(crate) fn sized_icon(path: &'static str, color: Hsla, size: f32) -> impl IntoElement {
    svg().path(path).size(px(size)).flex_none().text_color(color)
}

/// A site's icon, or a globe while Sail has none.
pub(crate) fn site_icon(path: Option<std::path::PathBuf>, fallback: Hsla) -> AnyElement {
    match path {
        Some(path) => img(path).size(px(16.)).rounded(px(3.)).into_any_element(),
        None => icon("icons/globe.svg", fallback).into_any_element(),
    }
}

/// A favorite's icon, or its first letter.
pub(crate) fn big_site_icon(path: Option<std::path::PathBuf>, label: SharedString) -> AnyElement {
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

pub(crate) fn icon_button(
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
                .active(|button| button.bg(style::veil(0.13)))
                .on_click(on_click)
        })
        .when_some(tip_for(id), |button, text| button.tooltip(tip(text)))
}

/// What a button of Sail does, and its keys, by its id.
fn tip_for(id: &str) -> Option<&'static str> {
    Some(match id {
        "back" => "Indietro   ⌘[",
        "forward" => "Avanti   ⌘]",
        "reload" => "Ricarica   ⌘R",
        "stop" => "Interrompi   ⌘.",
        "new-space" => "Nuovo spazio   ⇧⌘N",
        "dock-play" => "Riproduci o metti in pausa",
        "dock-pop-out" => "Picture in picture",
        "dock-return" => "Torna alla scheda",
        "dock-close" => "Chiudi il video",
        _ => return None,
    })
}

/// A tooltip with `text`, as gpui-component draws them, its shortcuts as
/// the system writes them.
pub(crate) fn tip(text: impl Into<SharedString>) -> impl Fn(&mut Window, &mut App) -> gpui::AnyView + 'static {
    let text = keys(&text.into());
    move |window, cx| gpui_component::tooltip::Tooltip::new(text.clone()).build(window, cx)
}

/// A text with its shortcuts as the system writes them: Sail's labels
/// say «⇧⌘K», which Windows reads «Ctrl+Maiusc+K».
pub(crate) fn keys(text: &str) -> SharedString {
    SharedString::from(platform::keys::shown(text).into_owned())
}

/// An address as Sail shows it: without `https://` and `www.`, and
/// without the last slash of a bare site.
pub(crate) fn pretty_url(url: &str) -> String {
    let short = url
        .strip_prefix("https://")
        .unwrap_or(url)
        .trim_start_matches("www.");
    let short = match short.split_once('/') {
        Some((host, "")) => host,
        _ => short,
    };
    short.to_string()
}

/// `12.345`, as Italians write it.
pub(crate) fn thousands(count: u64) -> String {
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
    use super::pretty_url;

    #[test]
    fn addresses_lose_the_noise() {
        assert_eq!(pretty_url("https://www.youtube.com/"), "youtube.com");
        assert_eq!(pretty_url("https://a.it/b/c?d=1"), "a.it/b/c?d=1");
        assert_eq!(pretty_url("http://localhost:3000/"), "http://localhost:3000/");
        assert_eq!(pretty_url("file:///tmp/a.html"), "file:///tmp/a.html");
    }
}
