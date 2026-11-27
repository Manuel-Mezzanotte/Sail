//! The new tab's cards of the day, under the sites: what is due today, the
//! latest notes, and the time with the focus a click away.

use gpui::{
    AnimationExt, AnyElement, Context, InteractiveElement, IntoElement, ParentElement, SharedString, StatefulInteractiveElement,
    Styled, div, px,
};
use sail_core::day::{Group, due_label, duration_label};

use super::Browser;
use super::day_panel::DayPanel;
use super::start::{glass, glass_hover, light};
use crate::widgets::sized_icon;
use crate::{day, notes, style};

/// Each card's width and height.
const CARD_WIDTH: f32 = 212.;
const CARD_HEIGHT: f32 = 148.;
/// Below this height of the page the cards would crowd the rest: they stay
/// away.
pub const ROOM_FOR_CARDS: f32 = 700.;

impl Browser {
    pub(super) fn render_cards(&self, cx: &mut Context<Self>) -> AnyElement {
        div()
            .mt(px(22.))
            .flex()
            .gap(px(10.))
            .child(self.render_today_card(cx))
            .child(self.render_notes_card(cx))
            .child(self.render_time_card(cx))
            .with_animation("cards-in", crate::motion::entrance(), |cards, delta| {
                cards.opacity(delta).mt(px(22. + 8. * (1. - delta)))
            })
            .into_any_element()
    }

    /// What is due by today, to tick off here.
    fn render_today_card(&self, cx: &mut Context<Self>) -> AnyElement {
        let now = day::now();
        let due: Vec<_> = day::activities(cx)
            .into_iter()
            .filter(|activity| matches!(activity.group(now), Group::Overdue | Group::Today))
            .take(4)
            .collect();
        let rows: Vec<AnyElement> = if due.is_empty() {
            vec![quiet("Niente per oggi.")]
        } else {
            due.into_iter()
                .map(|activity| {
                    let id = activity.id;
                    let late = activity.group(now) == Group::Overdue;
                    let when = activity.due.map(|due| due_label(due, now.date)).unwrap_or_default();
                    div()
                        .id(("card-activity", id as usize))
                        .h(px(24.))
                        .flex()
                        .items_center()
                        .gap(px(7.))
                        .child(
                            div()
                                .id(("card-check", id as usize))
                                .size(px(14.))
                                .flex_none()
                                .rounded_full()
                                .border_1()
                                .border_color(light(0.55))
                                .cursor_pointer()
                                .hover(|check| check.bg(light(0.25)))
                                .on_click(cx.listener(move |_, _, _, cx| day::toggle_activity(id, cx))),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .overflow_hidden()
                                .whitespace_nowrap()
                                .text_ellipsis()
                                .text_size(px(12.5))
                                .text_color(light(0.92))
                                .child(SharedString::from(activity.text.clone())),
                        )
                        .child(
                            div()
                                .flex_none()
                                .text_size(px(10.5))
                                .text_color(if late { style::danger() } else { light(0.6) })
                                .child(SharedString::from(when.replace("oggi ", ""))),
                        )
                        .into_any_element()
                })
                .collect()
        };
        card(
            "card-today",
            "icons/check.svg",
            "Oggi",
            rows,
            "Tutte le attività",
            cx.listener(|this, _, window, cx| this.open_day_panel(DayPanel::Activities, window, cx)),
        )
    }

    /// The latest notes, a click from their editor.
    fn render_notes_card(&self, cx: &mut Context<Self>) -> AnyElement {
        let mut rows: Vec<AnyElement> = self
            .notes
            .iter()
            .take(3)
            .enumerate()
            .map(|(index, note)| {
                let path = note.path.clone();
                div()
                    .id(("card-note", index))
                    .h(px(24.))
                    .px(px(4.))
                    .mx(px(-4.))
                    .flex()
                    .items_center()
                    .gap(px(7.))
                    .rounded(px(6.))
                    .cursor_pointer()
                    .hover(|row| row.bg(glass_hover()))
                    .on_click(cx.listener(move |this, _, window, cx| this.open_note(path.clone(), window, cx)))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .text_ellipsis()
                            .text_size(px(12.5))
                            .text_color(light(0.92))
                            .child(SharedString::from(note.title.clone())),
                    )
                    .child(
                        div()
                            .flex_none()
                            .text_size(px(10.5))
                            .text_color(light(0.6))
                            .child(SharedString::from(notes::when(note.modified))),
                    )
                    .into_any_element()
            })
            .collect();
        if rows.is_empty() {
            rows.push(quiet("Nessuna nota ancora."));
        }
        card(
            "card-notes",
            "icons/file-text.svg",
            "Note",
            rows,
            "Nuova nota",
            cx.listener(|this, _, window, cx| this.open_note(notes::create(), window, cx)),
        )
    }

    /// Today's time in the browser, the site most visited, and the focus.
    fn render_time_card(&self, cx: &mut Context<Self>) -> AnyElement {
        let today = day::now().date;
        let time = day::site_time(cx);
        let top = time.sites(today).into_iter().next();
        let mut rows: Vec<AnyElement> = vec![
            div()
                .text_size(px(22.))
                .font_weight(gpui::FontWeight::LIGHT)
                .text_color(light(0.95))
                .child(SharedString::from(duration_label(time.total(today))))
                .into_any_element(),
        ];
        rows.push(match top {
            Some((site, seconds)) => div()
                .overflow_hidden()
                .whitespace_nowrap()
                .text_ellipsis()
                .text_size(px(11.5))
                .text_color(light(0.65))
                .child(SharedString::from(format!("Di più: {site}, {}", duration_label(seconds))))
                .into_any_element(),
            None => quiet("Oggi nel browser."),
        });
        let (label, focus_on) = match day::focus(cx) {
            Some(until) => (format!("Concentrazione fino alle {until}"), true),
            None => ("Concentrati 25 min".to_string(), false),
        };
        card(
            "card-time",
            "icons/moon.svg",
            "Tempo",
            rows,
            label,
            cx.listener(move |this, _, window, cx| {
                if focus_on {
                    this.open_day_panel(DayPanel::Time, window, cx);
                } else {
                    day::start_focus(25, cx);
                    this.keep_focus_sites_away(cx);
                }
            }),
        )
    }

    /// Shows a panel of the day, if it is not shown already.
    fn open_day_panel(&mut self, panel: DayPanel, window: &mut gpui::Window, cx: &mut Context<Self>) {
        if self.day_panel != Some(panel) {
            self.toggle_day_panel(panel, window, cx);
        }
    }
}

/// A card: its title, its rows, and a link at the bottom.
fn card(
    id: &'static str,
    icon: &'static str,
    title: &'static str,
    rows: Vec<AnyElement>,
    link: impl Into<SharedString>,
    on_link: impl Fn(&gpui::ClickEvent, &mut gpui::Window, &mut gpui::App) + 'static,
) -> AnyElement {
    glass(div())
        .id(id)
        .w(px(CARD_WIDTH))
        .h(px(CARD_HEIGHT))
        .p(px(12.))
        .flex()
        .flex_col()
        .rounded(px(14.))
        .child(
            div()
                .mb(px(6.))
                .flex()
                .items_center()
                .gap(px(6.))
                .text_size(px(11.5))
                .font_weight(gpui::FontWeight::SEMIBOLD)
                .text_color(light(0.7))
                .child(sized_icon(icon, light(0.7), 12.))
                .child(title),
        )
        .child(div().flex_1().min_h_0().flex().flex_col().overflow_hidden().children(rows))
        .child(
            div()
                .id(SharedString::from(format!("{id}-link")))
                .text_size(px(11.5))
                .text_color(light(0.78))
                .cursor_pointer()
                .hover(|link| link.text_color(light(1.)))
                .on_click(on_link)
                .child(link.into()),
        )
        .into_any_element()
}

fn quiet(text: &'static str) -> AnyElement {
    div().text_size(px(12.)).text_color(light(0.6)).child(text).into_any_element()
}
