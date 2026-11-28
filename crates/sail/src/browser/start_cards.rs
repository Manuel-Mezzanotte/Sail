//! The new tab's cards of the day, under the sites, each a number to read
//! at a glance and a line under it: the ads stopped today, what is due,
//! the time on the web, the latest notes. A click opens their panel.

use gpui::{
    AnimationExt, AnyElement, Context, InteractiveElement, IntoElement, ParentElement, SharedString, StatefulInteractiveElement,
    Styled, div, prelude::FluentBuilder, px,
};
use sail_core::day::{Group, duration_label};

use super::Browser;
use super::day_panel::DayPanel;
use super::start::{frost, glass, glass_hover, light};
use crate::widgets::{sized_icon, thousands};
use crate::{day, notes, stats, style};

/// Each card's width and height.
const CARD_WIDTH: f32 = 178.;
const CARD_HEIGHT: f32 = 136.;
/// Below this height of the page the cards would crowd the rest: they stay
/// away.
pub const ROOM_FOR_CARDS: f32 = 700.;

impl Browser {
    pub(super) fn render_cards(&self, cx: &mut Context<Self>) -> AnyElement {
        div()
            .mt(px(22.))
            .max_w(px(760.))
            .flex()
            .flex_wrap()
            .justify_center()
            .gap(px(10.))
            .child(self.render_blocked_card(cx))
            .child(self.render_today_card(cx))
            .child(self.render_time_card(cx))
            .child(self.render_notes_card(cx))
            .with_animation("cards-in", crate::motion::entrance(), |cards, delta| {
                cards.opacity(delta).mt(px(22. + 8. * (1. - delta)))
            })
            .into_any_element()
    }

    /// The ads and trackers stopped today.
    fn render_blocked_card(&self, cx: &mut Context<Self>) -> AnyElement {
        let blocked = stats::blocked_today(cx);
        card(
            "card-blocked",
            "icons/shield.svg",
            "Bloccati",
            thousands(blocked),
            if blocked == 1 { "pubblicità o tracker oggi".into() } else { "pubblicità e tracker oggi".into() },
            Vec::new(),
            None,
        )
    }

    /// What is due by today: how many, and the first to tick off here.
    fn render_today_card(&self, cx: &mut Context<Self>) -> AnyElement {
        let now = day::now();
        let due: Vec<_> = day::activities(cx)
            .into_iter()
            .filter(|activity| matches!(activity.group(now), Group::Overdue | Group::Today))
            .collect();
        let late = due.iter().filter(|activity| activity.group(now) == Group::Overdue).count();
        let line = match late {
            0 => "niente in ritardo".to_string(),
            late => format!("{late} in ritardo"),
        };
        let rows: Vec<AnyElement> = due
            .iter()
            .take(1)
            .map(|activity| {
                let id = activity.id;
                let late = activity.group(now) == Group::Overdue;
                div()
                    .id(("card-activity", id as usize))
                    .h(px(20.))
                    .flex()
                    .items_center()
                    .gap(px(7.))
                    .child(
                        div()
                            .id(("card-check", id as usize))
                            .size(px(13.))
                            .flex_none()
                            .rounded_full()
                            .border_1()
                            .border_color(if late { style::danger() } else { light(0.6) })
                            .cursor_pointer()
                            .hover(|check| check.bg(light(0.25)))
                            .on_click(cx.listener(move |_, _, _, cx| {
                                cx.stop_propagation();
                                day::toggle_activity(id, cx);
                            })),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .text_ellipsis()
                            .text_size(px(12.))
                            .text_color(light(0.92))
                            .child(SharedString::from(activity.text.clone())),
                    )
                    .into_any_element()
            })
            .collect();
        card(
            "card-today",
            "icons/list-todo.svg",
            "Oggi",
            due.len().to_string(),
            line,
            rows,
            Some(Box::new(cx.listener(|this, _, window, cx| this.open_day_panel(DayPanel::Activities, window, cx)))),
        )
    }

    /// Today's time on the web, and the focus.
    fn render_time_card(&self, cx: &mut Context<Self>) -> AnyElement {
        let today = day::now().date;
        let total = day::site_time(cx).total(today);
        let line = match day::focus_left(cx) {
            Some((_, _, until)) => format!("concentrazione · {until}"),
            None => "oggi sul web".to_string(),
        };
        card(
            "card-time",
            "icons/timer.svg",
            "Tempo",
            duration_label(total),
            line,
            Vec::new(),
            Some(Box::new(cx.listener(|this, _, window, cx| this.open_day_panel(DayPanel::Time, window, cx)))),
        )
    }

    /// The latest notes, a click from their page.
    fn render_notes_card(&self, cx: &mut Context<Self>) -> AnyElement {
        let rows: Vec<AnyElement> = self
            .notes
            .iter()
            .take(2)
            .enumerate()
            .map(|(index, note)| {
                let path = note.path.clone();
                div()
                    .id(("card-note", index))
                    .h(px(20.))
                    .px(px(4.))
                    .mx(px(-4.))
                    .flex()
                    .items_center()
                    .rounded(px(6.))
                    .cursor_pointer()
                    .hover(|row| row.bg(glass_hover()))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        cx.stop_propagation();
                        this.open_note(path.clone(), window, cx);
                    }))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .text_ellipsis()
                            .text_size(px(12.))
                            .text_color(light(0.92))
                            .child(SharedString::from(note.title.clone())),
                    )
                    .into_any_element()
            })
            .collect();
        let line = if self.notes.len() == 1 { "nota".to_string() } else { "note".to_string() };
        card(
            "card-notes",
            "icons/file-text.svg",
            "Note",
            self.notes.len().to_string(),
            line,
            rows,
            Some(Box::new(cx.listener(|this, _, window, cx| {
                if this.notes.is_empty() {
                    this.open_note(notes::create(), window, cx);
                } else {
                    this.open_day_panel(DayPanel::Notes, window, cx);
                }
            }))),
        )
    }

    /// Shows a panel of the day, if it is not shown already.
    fn open_day_panel(&mut self, panel: DayPanel, window: &mut gpui::Window, cx: &mut Context<Self>) {
        if self.day_panel != Some(panel) {
            self.show_day_panel(panel, window, cx);
        }
    }
}

type OnClick = Box<dyn Fn(&gpui::ClickEvent, &mut gpui::Window, &mut gpui::App) + 'static>;

/// A card of frosted glass: its name, a number, a line, and maybe a row
/// or two; a click opens what it is about.
fn card(
    id: &'static str,
    icon: &'static str,
    title: &'static str,
    number: String,
    line: String,
    rows: Vec<AnyElement>,
    on_click: Option<OnClick>,
) -> AnyElement {
    let clickable = on_click.is_some();
    frost(glass(div()), id, 16.)
        .id(id)
        .w(px(CARD_WIDTH))
        .h(px(CARD_HEIGHT))
        .p(px(13.))
        .flex()
        .flex_col()
        .rounded(px(16.))
        .when(clickable, |card| card.cursor_pointer().hover(|card| card.border_color(light(0.32))))
        .when_some(on_click, |card, on_click| card.on_click(on_click))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(6.))
                .text_size(px(11.5))
                .font_weight(gpui::FontWeight::SEMIBOLD)
                .text_color(light(0.75))
                .child(sized_icon(icon, light(0.75), 12.))
                .child(title),
        )
        .child(
            div()
                .mt(px(6.))
                .text_size(px(28.))
                .font_weight(gpui::FontWeight::LIGHT)
                .text_color(light(0.97))
                .overflow_hidden()
                .whitespace_nowrap()
                .text_ellipsis()
                .child(SharedString::from(number)),
        )
        .child(
            div()
                .text_size(px(11.))
                .text_color(light(0.7))
                .overflow_hidden()
                .whitespace_nowrap()
                .text_ellipsis()
                .child(SharedString::from(line)),
        )
        .child(div().flex_1())
        .children(rows)
        .into_any_element()
}
