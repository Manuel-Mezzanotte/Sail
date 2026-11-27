//! The day's panels in the sidebar, in place of the tabs: the activities
//! written in words (⇧⌘K), the notes (⇧⌘E) and the time on each site with
//! the focus (⇧⌘U).

use std::path::PathBuf;

use gpui::{
    AnimationExt, AnyElement, AppContext, Context, Entity, InteractiveElement, IntoElement, ParentElement,
    SharedString, StatefulInteractiveElement, Styled, Window, div, prelude::*, px,
};
use gpui_component::input::{Input, InputEvent, InputState};
use sail_core::day::{Group, due_label, duration_label};

use super::{Browser, Tab};
use crate::overlay;
use crate::services::Favicons;
use crate::widgets::{icon, site_icon, sized_icon};
use crate::{day, notes, style};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum DayPanel {
    Activities,
    Notes,
    Time,
}

impl DayPanel {
    fn title(self) -> &'static str {
        match self {
            DayPanel::Activities => "Attività",
            DayPanel::Notes => "Note",
            DayPanel::Time => "Tempo",
        }
    }
}

/// The fields the panels type into, made the first time one opens.
pub struct DayInputs {
    pub activity: Entity<InputState>,
    pub focus_site: Entity<InputState>,
}

impl Browser {
    /// Shows a panel of the day, or goes back to the tabs if it is shown.
    pub(super) fn toggle_day_panel(&mut self, panel: DayPanel, window: &mut Window, cx: &mut Context<Self>) {
        if self.day_panel == Some(panel) {
            self.day_panel = None;
            cx.notify();
            return;
        }
        self.ensure_day_inputs(window, cx);
        self.downloads_open = false;
        self.day_panel = Some(panel);
        if panel == DayPanel::Notes {
            self.notes = notes::list();
        }
        // The panels need the whole sidebar.
        let settings = cx.global::<crate::settings::Settings>();
        if settings.sidebar_compact || settings.sidebar_hidden {
            crate::settings::update(cx, |settings| {
                settings.sidebar_compact = false;
                settings.sidebar_hidden = false;
            });
        }
        if panel == DayPanel::Activities
            && let Some(inputs) = &self.day_inputs
        {
            let input = inputs.activity.clone();
            input.update(cx, |input, cx| input.focus(window, cx));
        }
        cx.notify();
    }

    fn ensure_day_inputs(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.day_inputs.is_some() {
            return;
        }
        let activity = cx.new(|cx| InputState::new(window, cx).placeholder("domani alle 10 chiamare Marco"));
        let focus_site = cx.new(|cx| InputState::new(window, cx).placeholder("Aggiungi un sito, es. netflix.com"));
        let subscriptions = [
            cx.subscribe_in(&activity, window, |this, input, event: &InputEvent, window, cx| {
                if let InputEvent::PressEnter { .. } = event {
                    let text = input.read(cx).value().to_string();
                    if day::add_activity(&text, cx).is_some() {
                        input.update(cx, |input, cx| input.set_value("", window, cx));
                    }
                    this.dirty = true;
                }
            }),
            cx.subscribe_in(&focus_site, window, |_, input, event: &InputEvent, window, cx| {
                if let InputEvent::PressEnter { .. } = event {
                    let text = input.read(cx).value().to_string();
                    day::add_focus_site(&text, cx);
                    input.update(cx, |input, cx| input.set_value("", window, cx));
                }
            }),
        ];
        self.day_subscriptions.extend(subscriptions);
        self.day_inputs = Some(DayInputs { activity, focus_site });
    }

    /// The panel in the sidebar, under its title.
    pub(super) fn render_day_panel(&self, panel: DayPanel, cx: &mut Context<Self>) -> AnyElement {
        let body = match panel {
            DayPanel::Activities => self.render_activities(cx),
            DayPanel::Notes => self.render_notes(cx),
            DayPanel::Time => self.render_time(cx),
        };
        div()
            .id("day-panel")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .px(px(10.))
            .pb(px(12.))
            .flex()
            .flex_col()
            .child(
                div()
                    .mt(px(14.))
                    .mb(px(6.))
                    .h(px(28.))
                    .flex()
                    .items_center()
                    .px(px(6.))
                    .child(
                        div()
                            .flex_1()
                            .text_size(px(15.))
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .child(panel.title()),
                    )
                    .child(
                        div()
                            .id("day-panel-close")
                            .size(px(24.))
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded(px(6.))
                            .cursor_pointer()
                            .hover(|button| button.bg(style::veil(0.08)))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.day_panel = None;
                                cx.notify();
                            }))
                            .child(icon("icons/x.svg", style::muted())),
                    ),
            )
            .children(body)
            .with_animation(
                SharedString::from(format!("day-panel-{panel:?}")),
                crate::motion::entrance(),
                |content, delta| content.opacity(delta).ml(px(-14. * (1. - delta))),
            )
            .into_any_element()
    }

    // MARK: Activities

    fn render_activities(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let mut rows: Vec<AnyElement> = Vec::new();
        if let Some(inputs) = &self.day_inputs {
            rows.push(
                div()
                    .mb(px(4.))
                    .h(px(34.))
                    .px(px(10.))
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .rounded(px(9.))
                    .bg(style::veil(0.07))
                    .text_size(px(13.))
                    .child(icon("icons/plus.svg", style::muted()))
                    .child(div().flex_1().child(Input::new(&inputs.activity).appearance(false).cleanable(false)))
                    .into_any_element(),
            );
            rows.push(
                div()
                    .px(px(6.))
                    .mb(px(6.))
                    .text_size(px(11.))
                    .text_color(style::faint_text())
                    .child("Scrivi il giorno e l'ora a parole, poi Invio.")
                    .into_any_element(),
            );
        }
        let now = day::now();
        let activities = day::activities(cx);
        if activities.is_empty() {
            rows.push(empty_note("Nessuna attività. «stasera film», «venerdì alle 9 dentista», «tra 2 ore richiamare»…"));
        }
        for group in Group::ALL {
            let inside: Vec<_> = activities.iter().filter(|activity| activity.group(now) == group).collect();
            if inside.is_empty() {
                continue;
            }
            rows.push(
                div()
                    .mt(px(10.))
                    .mb(px(2.))
                    .px(px(6.))
                    .flex()
                    .items_center()
                    .text_size(px(11.5))
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .text_color(if group == Group::Overdue { style::danger() } else { style::faint_text() })
                    .child(div().flex_1().child(group.title()))
                    .when(group == Group::Done, |title| {
                        title.child(
                            div()
                                .id("clear-done")
                                .cursor_pointer()
                                .font_weight(gpui::FontWeight::NORMAL)
                                .hover(|link| link.text_color(style::text()))
                                .on_click(cx.listener(|_, _, _, cx| day::clear_done(cx)))
                                .child("Svuota"),
                        )
                    })
                    .into_any_element(),
            );
            for activity in inside {
                let id = activity.id;
                let done = activity.done;
                let label = activity.due.map(|due| due_label(due, now.date));
                let late = group == Group::Overdue;
                let row_group = SharedString::from(format!("activity-{id}"));
                rows.push(
                    div()
                        .id(("activity", id as usize))
                        .group(row_group.clone())
                        .min_h(px(32.))
                        .px(px(6.))
                        .py(px(5.))
                        .flex()
                        .items_start()
                        .gap(px(9.))
                        .rounded(px(8.))
                        .hover(|row| row.bg(style::veil(0.05)))
                        .child(
                            div()
                                .id(("activity-check", id as usize))
                                .mt(px(1.))
                                .size(px(17.))
                                .flex_none()
                                .flex()
                                .items_center()
                                .justify_center()
                                .rounded_full()
                                .border_1()
                                .border_color(if done { style::accent() } else { style::veil(0.30) })
                                .when(done, |check| check.bg(style::accent()))
                                .cursor_pointer()
                                .hover(|check| check.border_color(style::accent()))
                                .on_click(cx.listener(move |_, _, _, cx| day::toggle_activity(id, cx)))
                                .when(done, |check| check.child(sized_icon("icons/check.svg", gpui::white(), 11.))),
                        )
                        // The words, and when under them.
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .flex()
                                .flex_col()
                                .child(
                                    div()
                                        .text_size(px(13.))
                                        .when(done, |text| text.text_color(style::faint_text()).line_through())
                                        .child(SharedString::from(activity.text.clone())),
                                )
                                .children(label.map(|label| {
                                    div()
                                        .text_size(px(11.))
                                        .text_color(if late { style::danger() } else { style::faint_text() })
                                        .child(SharedString::from(label))
                                })),
                        )
                        .child(
                            div()
                                .id(("activity-remove", id as usize))
                                .size(px(20.))
                                .flex_none()
                                .flex()
                                .items_center()
                                .justify_center()
                                .rounded(px(5.))
                                .invisible()
                                .group_hover(row_group, |button| button.visible())
                                .cursor_pointer()
                                .hover(|button| button.bg(style::veil(0.10)))
                                .on_click(cx.listener(move |_, _, _, cx| day::remove_activity(id, cx)))
                                .child(sized_icon("icons/x.svg", style::muted(), 13.)),
                        )
                        .into_any_element(),
                );
            }
        }
        rows
    }

    // MARK: Notes

    fn render_notes(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let mut rows: Vec<AnyElement> = vec![
            div()
                .id("new-note")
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
                .on_click(cx.listener(|this, _, window, cx| this.open_note(notes::create(), window, cx)))
                .child(icon("icons/plus.svg", style::muted()))
                .child("Nuova nota")
                .into_any_element(),
        ];
        if self.notes.is_empty() {
            rows.push(empty_note("Le note sono file Markdown tuoi, nella cartella «notes» di Sail."));
        }
        for (index, note) in self.notes.iter().enumerate() {
            let path = note.path.clone();
            rows.push(
                div()
                    .id(("note", index))
                    .px(px(10.))
                    .py(px(7.))
                    .flex()
                    .flex_col()
                    .gap(px(1.))
                    .rounded(px(8.))
                    .cursor_pointer()
                    .hover(|row| row.bg(style::veil(0.06)))
                    .active(|row| row.bg(style::veil(0.11)))
                    .on_click(cx.listener(move |this, _, window, cx| this.open_note(path.clone(), window, cx)))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(8.))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .overflow_hidden()
                                    .whitespace_nowrap()
                                    .text_ellipsis()
                                    .text_size(px(13.))
                                    .child(SharedString::from(note.title.clone())),
                            )
                            .child(
                                div()
                                    .flex_none()
                                    .text_size(px(11.))
                                    .text_color(style::faint_text())
                                    .child(SharedString::from(notes::when(note.modified))),
                            ),
                    )
                    .when(!note.preview.is_empty(), |row| {
                        row.child(
                            div()
                                .overflow_hidden()
                                .whitespace_nowrap()
                                .text_ellipsis()
                                .text_size(px(11.5))
                                .text_color(style::faint_text())
                                .child(SharedString::from(note.preview.clone())),
                        )
                    })
                    .into_any_element(),
            );
        }
        rows.push(
            div()
                .id("notes-folder")
                .mt(px(10.))
                .px(px(10.))
                .text_size(px(11.5))
                .text_color(style::faint_text())
                .cursor_pointer()
                .hover(|link| link.text_color(style::text()))
                .on_click(|_, _, _| crate::downloads::reveal(&notes::folder()))
                .child("Apri la cartella delle note")
                .into_any_element(),
        );
        rows
    }

    /// Opens a note in its editor over the page.
    pub fn open_note(&mut self, path: PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(open) = self.note_editor.take() {
            open.close(cx);
        }
        let page = self.page_rect(window, cx);
        let size = page.size;
        let width = f32::from(size.width).min(760.);
        let height = f32::from(size.height).min(640.);
        let rect = gpui::Bounds {
            origin: gpui::point(
                page.origin.x + (size.width - gpui::px(width)) / 2.,
                page.origin.y + (size.height - gpui::px(height)) / 2.,
            ),
            size: gpui::size(gpui::px(width), gpui::px(height)),
        };
        let browser = cx.entity().downgrade();
        let parent = self.window;
        self.note_editor = overlay::open_over(window, self.host, rect, true, false, cx, move |window, cx| {
            cx.new(|cx| notes::NoteEditor::new(browser, parent, path, window, cx))
        });
        cx.notify();
    }

    /// The editor closed: the list shows what changed.
    pub fn note_closed(&mut self, cx: &mut Context<Self>) {
        self.note_editor = None;
        self.notes = notes::list();
        cx.notify();
    }

    // MARK: Time

    fn render_time(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let today = day::now().date;
        let time = day::site_time(cx);
        let total = time.total(today);
        let week = time.week(today);
        let most = week.iter().map(|(_, seconds)| *seconds).max().unwrap_or(0).max(60);
        let letters = ["D", "L", "M", "M", "G", "V", "S"];
        let mut rows: Vec<AnyElement> = vec![
            div()
                .px(px(6.))
                .mt(px(2.))
                .flex()
                .flex_col()
                .child(div().text_size(px(11.5)).text_color(style::faint_text()).child("Oggi nel browser"))
                .child(
                    div()
                        .text_size(px(26.))
                        .font_weight(gpui::FontWeight::LIGHT)
                        .child(SharedString::from(duration_label(total))),
                )
                .into_any_element(),
            // The week: a bar for each day, today lit.
            div()
                .mt(px(10.))
                .px(px(6.))
                .h(px(70.))
                .flex()
                .items_end()
                .gap(px(6.))
                .children(week.iter().map(|(date, seconds)| {
                    let share = *seconds as f32 / most as f32;
                    let is_today = *date == today;
                    div()
                        .flex_1()
                        .h_full()
                        .flex()
                        .flex_col()
                        .justify_end()
                        .items_center()
                        .gap(px(4.))
                        .child(
                            div()
                                .w_full()
                                .h(px((52. * share).max(3.)))
                                .rounded(px(3.))
                                .bg(if is_today { style::accent() } else { style::veil(0.16) }),
                        )
                        .child(
                            div()
                                .text_size(px(10.))
                                .text_color(if is_today { style::text() } else { style::faint_text() })
                                .child(letters[date.weekday() as usize]),
                        )
                }))
                .into_any_element(),
        ];
        let sites = time.sites(today);
        let top = sites.first().map(|(_, seconds)| *seconds).unwrap_or(1).max(1);
        if sites.is_empty() {
            rows.push(empty_note("Sail conta il tempo sui siti mentre la finestra è davanti o un video suona."));
        } else {
            rows.push(section_title("Siti di oggi"));
        }
        for (index, (site, seconds)) in sites.iter().take(8).enumerate() {
            let share = *seconds as f32 / top as f32;
            rows.push(
                div()
                    .id(("site-time", index))
                    .px(px(6.))
                    .py(px(5.))
                    .flex()
                    .flex_col()
                    .gap(px(4.))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(8.))
                            .child(site_icon(Favicons::for_page(cx, &format!("https://{site}/")), style::muted()))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .overflow_hidden()
                                    .whitespace_nowrap()
                                    .text_ellipsis()
                                    .text_size(px(12.5))
                                    .child(SharedString::from(site.clone())),
                            )
                            .child(
                                div()
                                    .text_size(px(11.5))
                                    .text_color(style::muted())
                                    .child(SharedString::from(duration_label(*seconds))),
                            ),
                    )
                    .child(
                        div()
                            .h(px(3.))
                            .rounded_full()
                            .bg(style::veil(0.07))
                            .child(div().h_full().rounded_full().w(gpui::relative(share)).bg(style::accent().opacity(0.7))),
                    )
                    .into_any_element(),
            );
        }
        rows.extend(self.render_focus(cx));
        rows
    }

    fn render_focus(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let mut rows = vec![section_title("Concentrazione")];
        match day::focus(cx) {
            Some(until) => rows.push(
                div()
                    .mx(px(2.))
                    .py(px(8.))
                    .pl(px(10.))
                    .pr(px(8.))
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .rounded(px(10.))
                    .bg(style::accent().opacity(0.16))
                    .child(sized_icon("icons/moon.svg", style::accent(), 16.))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_size(px(12.5))
                            .child(SharedString::from(format!("Fino alle {until}"))),
                    )
                    .child(
                        pill("focus-end", "Termina")
                            .on_click(cx.listener(|this, _, _, cx| {
                                day::end_focus(cx);
                                this.dirty = true;
                            })),
                    )
                    .into_any_element(),
            ),
            None => rows.push(
                div()
                    .px(px(2.))
                    .flex()
                    .gap(px(6.))
                    .children([(25u64, "25 min"), (50, "50 min"), (90, "1 h 30")].map(|(minutes, label)| {
                        pill(SharedString::from(format!("focus-{minutes}")), label)
                            .flex_1()
                            .on_click(cx.listener(move |this, _, _, cx| {
                                day::start_focus(minutes, cx);
                                this.keep_focus_sites_away(cx);
                            }))
                    }))
                    .into_any_element(),
            ),
        }
        rows.push(
            div()
                .mt(px(10.))
                .px(px(6.))
                .text_size(px(11.5))
                .text_color(style::faint_text())
                .child("Siti in pausa durante la concentrazione")
                .into_any_element(),
        );
        rows.push(
            div()
                .mt(px(6.))
                .px(px(4.))
                .flex()
                .flex_wrap()
                .gap(px(5.))
                .children(day::focus_sites(cx).into_iter().map(|site| {
                    let gone = site.clone();
                    div()
                        .id(SharedString::from(format!("focus-site-{site}")))
                        .h(px(24.))
                        .pl(px(9.))
                        .pr(px(4.))
                        .flex()
                        .items_center()
                        .gap(px(4.))
                        .rounded_full()
                        .bg(style::veil(0.07))
                        .text_size(px(11.5))
                        .child(SharedString::from(site))
                        .child(
                            div()
                                .id(SharedString::from(format!("focus-site-x-{gone}")))
                                .size(px(16.))
                                .flex()
                                .items_center()
                                .justify_center()
                                .rounded_full()
                                .cursor_pointer()
                                .hover(|button| button.bg(style::veil(0.12)))
                                .on_click(cx.listener(move |_, _, _, cx| day::remove_focus_site(&gone, cx)))
                                .child(sized_icon("icons/x.svg", style::muted(), 10.)),
                        )
                }))
                .into_any_element(),
        );
        if let Some(inputs) = &self.day_inputs {
            rows.push(
                div()
                    .mt(px(8.))
                    .mx(px(2.))
                    .h(px(30.))
                    .px(px(10.))
                    .flex()
                    .items_center()
                    .rounded(px(8.))
                    .bg(style::veil(0.06))
                    .text_size(px(12.))
                    .child(div().flex_1().child(Input::new(&inputs.focus_site).appearance(false).cleanable(false)))
                    .into_any_element(),
            );
        }
        rows
    }

    /// The focus started: the tabs open on sites it keeps away show its
    /// quiet page, in every window.
    pub(super) fn keep_focus_sites_away(&mut self, cx: &mut Context<Self>) {
        let me = cx.entity();
        for browser in crate::library::browsers(cx) {
            if browser == me {
                self.reload_focus_sites(cx);
            } else {
                browser.update(cx, |browser, cx| browser.reload_focus_sites(cx));
            }
        }
    }

    fn reload_focus_sites(&mut self, cx: &mut Context<Self>) {
        let sites = day::focus_sites(cx);
        for tab in &self.tabs {
            if let Some(web) = &tab.web
                && kept_away(tab, &sites)
            {
                web.load(&tab.url);
            }
        }
    }

    /// Counts the time on the site in view: while the window is in front,
    /// or while its page plays sound.
    pub(super) fn count_site_time(&mut self, seconds: u64, window: &Window, cx: &mut Context<Self>) {
        let Some(tab) = self.active_tab().filter(|tab| tab.opened() && !tab.asleep()) else { return };
        if !window.is_window_active() && !tab.media.audible {
            return;
        }
        if self.private.is_some() {
            return;
        }
        let Some(site) = sail_core::sites::site_of(&tab.url) else { return };
        day::add_time(&site, seconds, cx);
        if self.day_panel == Some(DayPanel::Time) {
            cx.notify();
        }
    }
}

fn empty_note(text: &'static str) -> AnyElement {
    div()
        .px(px(8.))
        .py(px(10.))
        .text_size(px(12.))
        .text_color(style::faint_text())
        .child(text)
        .into_any_element()
}

fn section_title(text: &'static str) -> AnyElement {
    div()
        .mt(px(16.))
        .mb(px(6.))
        .px(px(6.))
        .text_size(px(11.5))
        .font_weight(gpui::FontWeight::SEMIBOLD)
        .text_color(style::faint_text())
        .child(text)
        .into_any_element()
}

fn pill(id: impl Into<gpui::ElementId>, label: &'static str) -> gpui::Stateful<gpui::Div> {
    div()
        .id(id)
        .h(px(28.))
        .px(px(10.))
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(8.))
        .bg(style::veil(0.08))
        .cursor_pointer()
        .hover(|pill| pill.bg(style::veil(0.13)))
        .active(|pill| pill.bg(style::veil(0.18)))
        .text_size(px(12.))
        .child(label)
}

/// Whether a tab is on a site the focus keeps away.
fn kept_away(tab: &Tab, sites: &[String]) -> bool {
    url::Url::parse(&tab.url)
        .ok()
        .and_then(|url| url.host_str().map(str::to_string))
        .is_some_and(|host| sites.iter().any(|site| sail_core::day::host_matches(&host, site)))
}
