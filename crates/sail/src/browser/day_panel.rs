//! The day's panels in the sidebar, in place of the tabs: the activities
//! written in words (⇧⌘K), the notes written formatted in place (⇧⌘E), the
//! time on each site with the focus (⇧⌘U) and the bookmarks (⇧⌘B). Each is
//! a column beside the page, with raised cards for what is written or
//! running; nothing explains itself in words.

use std::collections::HashSet;

use gpui::{
    AnimationExt, AnyElement, AppContext, Context, Entity, InteractiveElement, IntoElement, ParentElement,
    SharedString, StatefulInteractiveElement, Styled, Window, canvas, div, prelude::*, px,
};
use gpui_component::input::{Input, InputEvent, InputState, TextareaState};
use gpui_component::native_menu::NativeMenu;
use sail_core::day::{Activity, Group, Page, due_chip, due_label, duration_label, read_activity};

use super::note_page::OpenNote;
use super::{Browser, DayCommand, Tab};
use crate::services::Favicons;
use crate::widgets::{icon, site_icon, sized_icon, tip};
use crate::{day, notes, style};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum DayPanel {
    Activities,
    Notes,
    Time,
    Bookmarks,
}

impl DayPanel {
    fn title(self) -> &'static str {
        match self {
            DayPanel::Activities => "Attività",
            DayPanel::Notes => "Note",
            DayPanel::Time => "Tempo",
            DayPanel::Bookmarks => "Segnalibri",
        }
    }
}

/// A name being written in its panel: a new list of activities, a new
/// folder of bookmarks (to move one into, if any), a folder renamed.
#[derive(Clone, Debug, PartialEq)]
pub enum Naming {
    List,
    Folder(Option<u64>),
    Rename(String),
}

/// The fields the panels type into, made the first time one opens.
pub struct DayInputs {
    pub activity: Entity<InputState>,
    pub focus_site: Entity<InputState>,
    /// The search of the activities or of the bookmarks.
    pub search: Entity<InputState>,
    /// A list's or a folder's name.
    pub name: Entity<InputState>,
    /// The block of the note being written.
    pub block: Entity<TextareaState>,
}

/// What the panels remember while the window is open.
#[derive(Default)]
pub struct DayState {
    /// The list of activities shown; none for all.
    pub filter: Option<String>,
    /// The search field is out.
    pub searching: bool,
    /// The composer's choices: the priority, the page attached, the list.
    pub priority: u8,
    pub attach: bool,
    pub list: Option<String>,
    pub naming: Option<Naming>,
    /// The time of the week rather than of today.
    pub week: bool,
    /// The focus's sites are out under its card.
    pub focus_sites: bool,
    /// The note open in its panel.
    pub note: Option<OpenNote>,
    /// The bookmarks' folders closed.
    pub closed_folders: HashSet<String>,
}

impl Browser {
    /// Shows a panel of the day, or goes back to the tabs if it is shown.
    pub(super) fn toggle_day_panel(&mut self, panel: DayPanel, window: &mut Window, cx: &mut Context<Self>) {
        if self.day_panel == Some(panel) {
            self.day_panel = None;
            cx.notify();
            return;
        }
        self.show_day_panel(panel, window, cx);
    }

    /// Shows a panel of the day, the whole sidebar out.
    pub(super) fn show_day_panel(&mut self, panel: DayPanel, window: &mut Window, cx: &mut Context<Self>) {
        self.ensure_day_inputs(window, cx);
        self.downloads_open = false;
        self.day_panel = Some(panel);
        self.day.searching = false;
        self.day.naming = None;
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

    pub(super) fn ensure_day_inputs(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.day_inputs.is_some() {
            return;
        }
        let activity = cx.new(|cx| InputState::new(window, cx).placeholder("Nuova attività"));
        let focus_site = cx.new(|cx| InputState::new(window, cx).placeholder("Aggiungi un sito"));
        let search = cx.new(|cx| InputState::new(window, cx).placeholder("Cerca"));
        let name = cx.new(|cx| InputState::new(window, cx).placeholder("Nome"));
        let block = cx.new(|cx| TextareaState::new(window, cx).auto_grow(1, 40));
        let subscriptions = [
            cx.subscribe_in(&activity, window, |this, input, event: &InputEvent, window, cx| match event {
                InputEvent::PressEnter { .. } => {
                    let text = input.read(cx).value().to_string();
                    this.add_composed(&text, window, cx);
                }
                // The chips under the words follow them.
                InputEvent::Change => cx.notify(),
                _ => {}
            }),
            cx.subscribe_in(&focus_site, window, |_, input, event: &InputEvent, window, cx| {
                if let InputEvent::PressEnter { .. } = event {
                    let text = input.read(cx).value().to_string();
                    day::add_focus_site(&text, cx);
                    input.update(cx, |input, cx| input.set_value("", window, cx));
                }
            }),
            cx.subscribe_in(&search, window, |_, _, event: &InputEvent, _, cx| {
                if matches!(event, InputEvent::Change) {
                    cx.notify();
                }
            }),
            cx.subscribe_in(&name, window, |this, input, event: &InputEvent, window, cx| match event {
                InputEvent::PressEnter { .. } => {
                    let text = input.read(cx).value().trim().to_string();
                    input.update(cx, |input, cx| input.set_value("", window, cx));
                    this.name_given(text, cx);
                }
                InputEvent::Blur => {
                    this.day.naming = None;
                    cx.notify();
                }
                _ => {}
            }),
            cx.subscribe_in(&block, window, |this, input, event: &InputEvent, _, cx| {
                if matches!(event, InputEvent::Change) {
                    let text = input.read(cx).value().to_string();
                    this.block_changed(text, cx);
                }
            }),
        ];
        self.day_subscriptions.extend(subscriptions);
        self.day_inputs = Some(DayInputs { activity, focus_site, search, name, block });
    }

    /// The name written for a new list or folder, or a folder renamed.
    fn name_given(&mut self, name: String, cx: &mut Context<Self>) {
        let naming = self.day.naming.take();
        if name.is_empty() {
            cx.notify();
            return;
        }
        match naming {
            Some(Naming::List) => {
                day::add_list(&name, cx);
                self.day.filter = Some(name);
            }
            Some(Naming::Folder(bookmark)) => {
                crate::bookmarks::add_folder(&name, cx);
                if let Some(id) = bookmark {
                    crate::bookmarks::move_to(id, Some(name), cx);
                }
            }
            Some(Naming::Rename(old)) => crate::bookmarks::rename_folder(&old, &name, cx),
            None => {}
        }
        cx.notify();
    }

    /// Asks for a name in the panel, in place of its title.
    pub(super) fn ask_name(&mut self, naming: Naming, window: &mut Window, cx: &mut Context<Self>) {
        self.ensure_day_inputs(window, cx);
        let Some(inputs) = &self.day_inputs else { return };
        let input = inputs.name.clone();
        let start = match &naming {
            Naming::Rename(old) => old.clone(),
            _ => String::new(),
        };
        input.update(cx, |input, cx| {
            input.set_value(start, window, cx);
            input.focus(window, cx);
        });
        self.day.naming = Some(naming);
        cx.notify();
    }

    /// The panel in the sidebar.
    pub(super) fn render_day_panel(&self, panel: DayPanel, cx: &mut Context<Self>) -> AnyElement {
        let body = match panel {
            DayPanel::Activities => self.render_activities(cx),
            DayPanel::Notes => self.render_notes(cx),
            DayPanel::Time => self.render_time(cx),
            DayPanel::Bookmarks => self.render_bookmarks(cx),
        };
        let header = match panel {
            DayPanel::Activities => self.activities_header(cx),
            DayPanel::Notes => self.notes_header(cx),
            DayPanel::Time => self.time_header(cx),
            DayPanel::Bookmarks => self.bookmarks_header(cx),
        };
        div()
            .id("day-panel")
            .flex_1()
            .min_h_0()
            .mx(px(8.))
            .mt(px(10.))
            .mb(px(4.))
            .flex()
            .flex_col()
            // A sheet of glass a little lighter than the sidebar.
            .rounded(px(16.))
            .bg(style::veil(if style::is_light() { 0.025 } else { 0.035 }))
            .border_1()
            .border_color(style::veil(0.06))
            .child(header)
            .when_some(self.render_naming(cx), |panel, naming| panel.child(naming))
            .child(
                div()
                    .id("day-panel-body")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .px(px(8.))
                    .pb(px(12.))
                    .flex()
                    .flex_col()
                    .children(body),
            )
            .with_animation(
                SharedString::from(format!("day-panel-{panel:?}")),
                crate::motion::entrance(),
                |content, delta| content.opacity(delta).ml(px(8. - 14. * (1. - delta))),
            )
            .into_any_element()
    }

    /// The header: the title, the buttons, and the cross back to the tabs.
    pub(super) fn panel_header(&self, title: AnyElement, buttons: Vec<AnyElement>, cx: &mut Context<Self>) -> AnyElement {
        div()
            .mt(px(10.))
            .mb(px(6.))
            .h(px(30.))
            .flex_none()
            .flex()
            .items_center()
            .gap(px(2.))
            .pl(px(12.))
            .pr(px(6.))
            .child(div().flex_1().min_w_0().overflow_hidden().whitespace_nowrap().child(title))
            .children(buttons)
            .child(
                header_button("day-panel-close", "icons/x.svg", false)
                    .tooltip(tip("Torna alle schede"))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.day_panel = None;
                        cx.notify();
                    })),
            )
            .into_any_element()
    }

    /// The field for a name, under the header, while one is asked.
    fn render_naming(&self, _: &mut Context<Self>) -> Option<AnyElement> {
        let naming = self.day.naming.as_ref()?;
        let inputs = self.day_inputs.as_ref()?;
        let icon_path = match naming {
            Naming::List => "icons/hash.svg",
            Naming::Folder(_) | Naming::Rename(_) => "icons/folder.svg",
        };
        Some(
            card_div()
                .mx(px(8.))
                .mb(px(6.))
                .h(px(34.))
                .px(px(10.))
                .flex()
                .items_center()
                .gap(px(8.))
                .text_size(px(13.))
                .child(sized_icon(icon_path, style::muted(), 14.))
                .child(div().flex_1().child(Input::new(&inputs.name).appearance(false).cleanable(false)))
                .into_any_element(),
        )
    }

    /// The commands of the panels' menus.
    pub(super) fn on_day_command(&mut self, action: &DayCommand, window: &mut Window, cx: &mut Context<Self>) {
        let command = action.0.as_str();
        let (verb, argument) = command.split_once(':').unwrap_or((command, ""));
        // `<id>:<rest>`
        let with_id = |argument: &str| -> Option<(u64, String)> {
            let (id, rest) = argument.split_once(':').unwrap_or((argument, ""));
            Some((id.parse().ok()?, rest.to_string()))
        };
        match verb {
            "filter" => {
                self.day.filter = (!argument.is_empty()).then(|| argument.to_string());
                self.day.list = None;
            }
            "new-list" => self.ask_name(Naming::List, window, cx),
            "remove-list" => {
                day::remove_list(argument, cx);
                if self.day.filter.as_deref() == Some(argument) {
                    self.day.filter = None;
                }
            }
            "compose-list" => self.day.list = Some(argument.to_string()),
            "priority" => {
                if let Some((id, priority)) = with_id(argument) {
                    day::set_priority(id, priority.parse().unwrap_or(0), cx);
                }
            }
            "move" => {
                if let Some((id, list)) = with_id(argument) {
                    day::set_list(id, (!list.is_empty()).then_some(list), cx);
                }
            }
            "open-page" => {
                let page = with_id(argument)
                    .and_then(|(id, _)| day::activities(cx).into_iter().find(|activity| activity.id == id))
                    .and_then(|activity| activity.page);
                if let Some(page) = page {
                    self.open_link(page.url, window, cx);
                }
            }
            "remove" => {
                if let Some((id, _)) = with_id(argument) {
                    day::remove_activity(id, cx);
                }
            }
            // A favorite's menu: change it, or take it away (by its tab).
            "fav-edit" | "fav-remove" => {
                let favorite = argument.parse::<u64>().ok().and_then(|tab| self.tab(tab)).and_then(|tab| tab.favorite);
                if let Some(favorite) = favorite {
                    if verb == "fav-edit" {
                        self.show_site_window(Some(favorite), window, cx);
                    } else {
                        crate::library::remove_favorite(favorite, cx);
                    }
                }
            }
            // A space from the menu of the space's name.
            "space" => {
                if let Ok(index) = argument.parse::<usize>() {
                    self.switch_space(index, window, cx);
                }
            }
            // Claude's space, here or in the window that has it.
            "claude-space" => self.show_claude_space(window, cx),
            // «Dai a Claude» and «Togli a Claude», from a tab's menu.
            "claude-lend" => {
                if let Ok(id) = argument.parse::<u64>() {
                    self.toggle_claude_lend(id, cx);
                }
            }
            _ => self.bookmark_command(verb, argument, window, cx),
        }
        cx.notify();
    }

    /// Opens an address from a panel: in the new tab if it is the one in
    /// view, else in a new tab.
    pub(super) fn open_link(&mut self, url: String, window: &mut Window, cx: &mut Context<Self>) {
        if self.active_tab().is_some_and(|tab| !tab.opened()) {
            self.load_url(url, window, cx);
        } else {
            self.open_tab(Some(url), window, cx);
            self.focus_page(window, cx);
        }
    }

    // MARK: Activities

    fn activities_header(&self, cx: &mut Context<Self>) -> AnyElement {
        let title: SharedString = match &self.day.filter {
            Some(list) => format!("# {list}").into(),
            None => "Attività".into(),
        };
        let title = div()
            .id("activities-title")
            .flex()
            .items_center()
            .gap(px(4.))
            .cursor_pointer()
            .text_size(px(15.))
            .font_weight(gpui::FontWeight::SEMIBOLD)
            .child(div().overflow_hidden().whitespace_nowrap().text_ellipsis().child(title))
            .child(sized_icon("icons/chevron-down.svg", style::faint_text(), 13.))
            .on_mouse_down(
                gpui::MouseButton::Left,
                cx.listener(|this, event: &gpui::MouseDownEvent, window, cx| {
                    this.show_lists_menu(event.position, window, cx);
                }),
            )
            .into_any_element();
        let searching = self.day.searching;
        let search = header_button("activities-search", "icons/search.svg", searching)
            .tooltip(tip("Cerca"))
            .on_click(cx.listener(|this, _, window, cx| this.toggle_search(window, cx)))
            .into_any_element();
        self.panel_header(title, vec![search], cx)
    }

    /// Shows or hides the search of the panel, emptied.
    fn toggle_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.day.searching = !self.day.searching;
        if let Some(inputs) = &self.day_inputs {
            let search = inputs.search.clone();
            let searching = self.day.searching;
            search.update(cx, |search, cx| {
                search.set_value("", window, cx);
                if searching {
                    search.focus(window, cx);
                }
            });
        }
        cx.notify();
    }

    /// The lists, to show one or all.
    fn show_lists_menu(&mut self, position: gpui::Point<gpui::Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        let lists = day::lists(cx);
        let mut menu = NativeMenu::new().menu_with_check(
            "Tutte le attività",
            self.day.filter.is_none(),
            Box::new(DayCommand("filter:".into())),
        );
        if !lists.is_empty() {
            menu = menu.separator();
        }
        for list in &lists {
            menu = menu.menu_with_check(
                format!("# {list}"),
                self.day.filter.as_ref() == Some(list),
                Box::new(DayCommand(format!("filter:{list}"))),
            );
        }
        menu = menu.separator().menu("Nuova lista…", Box::new(DayCommand("new-list".into())));
        if let Some(list) = &self.day.filter {
            menu = menu.menu(format!("Togli la lista «{list}»"), Box::new(DayCommand(format!("remove-list:{list}"))));
        }
        window.focus(&self.focus, cx);
        menu.show(position, window, cx);
    }

    /// The page in view, if it is one, to attach to an activity.
    fn page_in_view(&self) -> Option<Page> {
        let tab = self.active_tab().filter(|tab| tab.opened())?;
        url::Url::parse(&tab.url).ok().filter(|url| matches!(url.scheme(), "http" | "https"))?;
        Some(Page { url: tab.url.clone(), title: tab.label().to_string() })
    }

    /// Adds what the composer holds, with its chips.
    fn add_composed(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        let extras = day::Extras {
            list: self.day.list.clone().or_else(|| self.day.filter.clone()),
            priority: self.day.priority,
            page: if self.day.attach { self.page_in_view() } else { None },
        };
        if day::add_activity(text, extras, cx).is_some() {
            if let Some(inputs) = &self.day_inputs {
                inputs.activity.update(cx, |input, cx| input.set_value("", window, cx));
            }
            self.day.priority = 0;
            self.day.attach = false;
            self.day.list = None;
        }
        self.dirty = true;
        cx.notify();
    }

    fn render_activities(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let mut rows: Vec<AnyElement> = Vec::new();
        if let Some(composer) = self.render_composer(cx) {
            rows.push(composer);
        }
        let now = day::now();
        let words: Vec<String> = match (&self.day_inputs, self.day.searching) {
            (Some(inputs), true) => {
                inputs.search.read(cx).value().to_lowercase().split_whitespace().map(str::to_string).collect()
            }
            _ => Vec::new(),
        };
        let activities: Vec<Activity> = day::activities(cx)
            .into_iter()
            .filter(|activity| self.day.filter.is_none() || activity.list == self.day.filter)
            .filter(|activity| {
                let text = activity.text.to_lowercase();
                words.iter().all(|word| text.contains(word))
            })
            .collect();
        for group in Group::ALL {
            let inside: Vec<&Activity> = activities.iter().filter(|activity| activity.group(now) == group).collect();
            if inside.is_empty() {
                continue;
            }
            rows.push(
                div()
                    .mt(px(12.))
                    .mb(px(2.))
                    .px(px(6.))
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .text_size(px(11.5))
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .text_color(if group == Group::Overdue { style::danger() } else { style::faint_text() })
                    .child(group.title())
                    .child(
                        div()
                            .font_weight(gpui::FontWeight::NORMAL)
                            .text_color(style::faint_text())
                            .child(SharedString::from(inside.len().to_string())),
                    )
                    .child(div().flex_1())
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
                rows.push(self.render_activity(activity, group, now, cx));
            }
        }
        rows
    }

    /// The card where an activity is written, with what Sail read in it.
    fn render_composer(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let inputs = self.day_inputs.as_ref()?;
        let text = inputs.activity.read(cx).value().to_string();
        let now = day::now();
        let reading = read_activity(&text, now);
        let list = reading.list.clone().or_else(|| self.day.list.clone()).or_else(|| self.day.filter.clone());
        let priority = reading.priority.max(self.day.priority);
        let can_attach = self.page_in_view().is_some();
        let mut chips: Vec<AnyElement> = Vec::new();
        if let Some(due) = reading.due {
            chips.push(chip("composer-due", "icons/calendar.svg", due_chip(due, now.date), true).into_any_element());
        }
        chips.push(
            chip("composer-list", "icons/hash.svg", list.clone().unwrap_or_else(|| "Generale".into()), list.is_some())
                .on_mouse_down(
                    gpui::MouseButton::Left,
                    cx.listener(|this, event: &gpui::MouseDownEvent, window, cx| {
                        this.show_compose_lists(event.position, window, cx);
                    }),
                )
                .into_any_element(),
        );
        chips.push(
            div()
                .id("composer-priority")
                .size(px(24.))
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(7.))
                .cursor_pointer()
                .hover(|button| button.bg(style::veil(0.08)))
                .tooltip(tip("Priorità"))
                .on_click(cx.listener(|this, _, _, cx| {
                    this.day.priority = (this.day.priority + 1) % 4;
                    cx.notify();
                }))
                .child(priority_bars(priority, priority == 0))
                .into_any_element(),
        );
        if can_attach {
            let attach = self.day.attach;
            chips.push(
                div()
                    .id("composer-attach")
                    .size(px(24.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(7.))
                    .cursor_pointer()
                    .when(attach, |button| button.bg(style::accent().opacity(0.18)))
                    .hover(|button| button.bg(style::veil(0.08)))
                    .tooltip(tip(if attach { "Con questa pagina" } else { "Collega questa pagina" }))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.day.attach = !this.day.attach;
                        cx.notify();
                    }))
                    .child(sized_icon("icons/paperclip.svg", if attach { style::accent() } else { style::muted() }, 13.))
                    .into_any_element(),
            );
        }
        let ready = !text.trim().is_empty();
        let send = div()
            .id("composer-send")
            .size(px(24.))
            .flex_none()
            .flex()
            .items_center()
            .justify_center()
            .rounded_full()
            .bg(if ready { style::text() } else { style::veil(0.10) })
            .when(ready, |button| button.cursor_pointer())
            .on_click(cx.listener(move |this, _, window, cx| {
                if ready {
                    this.add_composed(&text, window, cx);
                }
            }))
            .child(sized_icon(
                "icons/arrow-up.svg",
                if ready { style::color(style::PANEL).into() } else { style::faint() },
                13.,
            ));
        Some(
            card_div()
                .mt(px(2.))
                .p(px(10.))
                .flex()
                .flex_col()
                .gap(px(8.))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(8.))
                        .text_size(px(13.))
                        .child(div().flex_1().min_w_0().child(Input::new(&inputs.activity).appearance(false).cleanable(false)))
                        .child(send),
                )
                .child(div().flex().flex_wrap().items_center().gap(px(4.)).children(chips))
                .into_any_element(),
        )
    }

    /// The lists to put the activity being written into.
    fn show_compose_lists(&mut self, position: gpui::Point<gpui::Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        let chosen = self.day.list.clone().or_else(|| self.day.filter.clone());
        let mut menu = NativeMenu::new().menu_with_check("Generale", chosen.is_none(), Box::new(DayCommand("compose-list:".into())));
        for list in day::lists(cx) {
            menu = menu.menu_with_check(
                format!("# {list}"),
                chosen.as_ref() == Some(&list),
                Box::new(DayCommand(format!("compose-list:{list}"))),
            );
        }
        menu = menu.separator().menu("Nuova lista…", Box::new(DayCommand("new-list".into())));
        window.focus(&self.focus, cx);
        menu.show(position, window, cx);
    }

    fn render_activity(&self, activity: &Activity, group: Group, now: sail_core::day::Moment, cx: &mut Context<Self>) -> AnyElement {
        let id = activity.id;
        let done = activity.done;
        let late = group == Group::Overdue;
        let row_group = SharedString::from(format!("activity-{id}"));
        let mut meta: Vec<AnyElement> = Vec::new();
        if let Some(due) = activity.due {
            meta.push(
                div()
                    .flex()
                    .items_center()
                    .gap(px(3.))
                    .text_color(if late { style::danger() } else { style::faint_text() })
                    .child(sized_icon("icons/calendar.svg", if late { style::danger() } else { style::faint_text() }, 11.))
                    .child(SharedString::from(due_label(due, now.date)))
                    .into_any_element(),
            );
        }
        if let Some(list) = activity.list.as_ref().filter(|_| self.day.filter.is_none()) {
            meta.push(div().text_color(style::faint_text()).child(SharedString::from(format!("# {list}"))).into_any_element());
        }
        if let Some(page) = &activity.page {
            let url = page.url.clone();
            meta.push(
                div()
                    .id(("activity-page", id as usize))
                    .min_w_0()
                    .flex()
                    .items_center()
                    .gap(px(4.))
                    .cursor_pointer()
                    .text_color(style::faint_text())
                    .hover(|link| link.text_color(style::text()))
                    .on_click(cx.listener(move |this, _, window, cx| this.open_link(url.clone(), window, cx)))
                    .child(site_icon(Favicons::for_page(cx, &page.url), style::faint()))
                    .child(
                        div()
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .text_ellipsis()
                            .child(SharedString::from(crate::widgets::pretty_url(&page.url))),
                    )
                    .into_any_element(),
            );
        }
        div()
            .id(("activity", id as usize))
            .group(row_group.clone())
            .min_h(px(32.))
            .px(px(6.))
            .py(px(6.))
            .flex()
            .items_start()
            .gap(px(9.))
            .rounded(px(9.))
            .hover(|row| row.bg(style::veil(0.05)))
            .on_mouse_down(
                gpui::MouseButton::Right,
                cx.listener(move |this, event: &gpui::MouseDownEvent, window, cx| {
                    this.show_activity_menu(id, event.position, window, cx);
                }),
            )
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
            // The words, and under them when, which list, which page.
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(px(2.))
                    .child(
                        div()
                            .text_size(px(13.))
                            .when(done, |text| text.text_color(style::faint_text()).line_through())
                            .child(SharedString::from(activity.text.clone())),
                    )
                    .when(!meta.is_empty(), |words| {
                        words.child(
                            div()
                                .flex()
                                .flex_wrap()
                                .items_center()
                                .gap_x(px(8.))
                                .text_size(px(11.))
                                .children(meta),
                        )
                    }),
            )
            .when(activity.priority > 0 && !done, |row| {
                row.child(div().mt(px(3.)).flex_none().child(priority_bars(activity.priority, false)))
            })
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
            .into_any_element()
    }

    /// An activity's menu: its priority, its list, its page.
    fn show_activity_menu(&mut self, id: u64, position: gpui::Point<gpui::Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        let Some(activity) = day::activities(cx).into_iter().find(|activity| activity.id == id) else { return };
        let mut priorities = NativeMenu::new();
        for (level, label) in [(0u8, "Nessuna"), (1, "Bassa"), (2, "Media"), (3, "Alta")] {
            priorities = priorities.menu_with_check(
                label,
                activity.priority == level,
                Box::new(DayCommand(format!("priority:{id}:{level}"))),
            );
        }
        let mut lists = NativeMenu::new().menu_with_check(
            "Generale",
            activity.list.is_none(),
            Box::new(DayCommand(format!("move:{id}:"))),
        );
        for list in day::lists(cx) {
            lists = lists.menu_with_check(
                format!("# {list}"),
                activity.list.as_ref() == Some(&list),
                Box::new(DayCommand(format!("move:{id}:{list}"))),
            );
        }
        let mut menu = NativeMenu::new().submenu("Priorità", priorities).submenu("Lista", lists);
        if activity.page.is_some() {
            menu = menu.menu("Apri la pagina", Box::new(DayCommand(format!("open-page:{id}"))));
        }
        menu = menu.separator().menu("Elimina", Box::new(DayCommand(format!("remove:{id}"))));
        window.focus(&self.focus, cx);
        menu.show(position, window, cx);
    }

    // MARK: Time

    fn time_header(&self, cx: &mut Context<Self>) -> AnyElement {
        let title = div()
            .text_size(px(15.))
            .font_weight(gpui::FontWeight::SEMIBOLD)
            .child(DayPanel::Time.title())
            .into_any_element();
        self.panel_header(title, Vec::new(), cx)
    }

    /// Today or the week: a switch as wide as the panel, so it fits a
    /// narrow sidebar too.
    fn time_switch(&self, cx: &mut Context<Self>) -> AnyElement {
        let week = self.day.week;
        div()
            .mx(px(4.))
            .mb(px(10.))
            .h(px(28.))
            .p(px(2.))
            .flex()
            .rounded_full()
            .bg(style::veil(0.07))
            .children([(false, "Oggi"), (true, "Settimana")].map(|(is_week, label)| {
                let chosen = week == is_week;
                div()
                    .id(SharedString::from(format!("time-{label}")))
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded_full()
                    .cursor_pointer()
                    .text_size(px(12.))
                    .when(chosen, |pill| pill.bg(style::card()).shadow_sm().text_color(style::text()))
                    .when(!chosen, |pill| pill.text_color(style::muted()).hover(|pill| pill.text_color(style::text())))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.day.week = is_week;
                        cx.notify();
                    }))
                    .child(label)
            }))
            .into_any_element()
    }

    fn render_time(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let now = day::now();
        let today = now.date;
        let time = day::site_time(cx);
        let week = self.day.week;
        let total = if week { time.week_total(today) } else { time.total(today) };
        let mut rows: Vec<AnyElement> = vec![
            self.time_switch(cx),
            div()
                .px(px(6.))
                .mt(px(2.))
                .flex()
                .flex_col()
                .child(
                    div()
                        .text_size(px(30.))
                        .font_weight(gpui::FontWeight::LIGHT)
                        .child(SharedString::from(duration_label(total))),
                )
                .child(
                    div()
                        .text_size(px(11.5))
                        .text_color(style::faint_text())
                        .child(if week { "negli ultimi sette giorni" } else { "oggi sul web" }),
                )
                .into_any_element(),
        ];
        rows.push(if week { week_chart(&time.week(today), today) } else { day_chart(&time.hours(today), now.hour) });
        rows.push(self.render_focus(cx));
        let sites = if week { time.week_sites(today) } else { time.sites(today) };
        let top = sites.first().map(|(_, seconds)| *seconds).unwrap_or(1).max(1);
        if !sites.is_empty() {
            rows.push(section_title("Siti"));
        }
        for (index, (site, seconds)) in sites.iter().take(10).enumerate() {
            let share = *seconds as f32 / top as f32;
            rows.push(
                div()
                    .id(("site-time", index))
                    .px(px(6.))
                    .py(px(5.))
                    .flex()
                    .flex_col()
                    .gap(px(5.))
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
                            .child(div().h_full().rounded_full().w(gpui::relative(share)).bg(style::text().opacity(0.55))),
                    )
                    .into_any_element(),
            );
        }
        rows
    }

    /// The focus's card: the ring that empties while it lasts, or the
    /// lengths to start one; the sites it keeps away under it.
    fn render_focus(&self, cx: &mut Context<Self>) -> AnyElement {
        let sites = day::focus_sites(cx);
        let open = self.day.focus_sites;
        // In a narrow sidebar the ring goes above its words.
        let narrow = self.full_width(cx) < 300.;
        let body = match day::focus_left(cx) {
            Some((left, whole, until)) => div()
                .flex()
                .when(narrow, |body| body.flex_col())
                .items_center()
                .gap(px(if narrow { 10. } else { 14. }))
                .child(ring(left as f32 / whole.max(1) as f32, format!("{:02}:{:02}", left / 60, left % 60)))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .when(narrow, |words| words.items_center().text_center())
                        .gap(px(2.))
                        .child(div().text_size(px(13.5)).font_weight(gpui::FontWeight::SEMIBOLD).child("Concentrazione"))
                        .child(
                            div()
                                .text_size(px(11.5))
                                .text_color(style::muted())
                                .child(SharedString::from(format!("Fino alle {until} · ferma {} siti", sites.len()))),
                        )
                        .child(
                            div().mt(px(6.)).flex().when(narrow, |row| row.justify_center()).child(
                                pill("focus-end", "Termina").on_click(cx.listener(|this, _, _, cx| {
                                    day::end_focus(cx);
                                    this.dirty = true;
                                })),
                            ),
                        ),
                )
                .into_any_element(),
            None => div()
                .flex()
                .flex_col()
                .gap(px(10.))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(8.))
                        .child(sized_icon("icons/timer.svg", style::muted(), 15.))
                        .child(div().flex_1().text_size(px(13.5)).font_weight(gpui::FontWeight::SEMIBOLD).child("Concentrazione")),
                )
                .child(div().flex().gap(px(5.)).children([(25u64, "25 min"), (50, "50 min"), (90, "1 h 30")].map(
                    |(minutes, label)| {
                        pill(SharedString::from(format!("focus-{minutes}")), label)
                            .flex_1()
                            .on_click(cx.listener(move |this, _, _, cx| {
                                day::start_focus(minutes, cx);
                                this.keep_focus_sites_away(cx);
                            }))
                    },
                )))
                .into_any_element(),
        };
        let mut card = card_div().mt(px(14.)).p(px(12.)).flex().flex_col().child(body).child(
            div()
                .id("focus-sites-toggle")
                .mt(px(10.))
                .flex()
                .items_center()
                .gap(px(4.))
                .cursor_pointer()
                .text_size(px(11.5))
                .text_color(style::faint_text())
                .hover(|link| link.text_color(style::text()))
                .on_click(cx.listener(|this, _, _, cx| {
                    this.day.focus_sites = !this.day.focus_sites;
                    cx.notify();
                }))
                .child(SharedString::from(format!("{} siti in pausa", sites.len())))
                .child(sized_icon(
                    if open { "icons/chevron-up.svg" } else { "icons/chevron-down.svg" },
                    style::faint_text(),
                    12.,
                )),
        );
        if open {
            card = card.child(
                div()
                    .mt(px(8.))
                    .flex()
                    .flex_wrap()
                    .gap(px(5.))
                    .children(sites.into_iter().map(|site| {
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
                    })),
            );
            if let Some(inputs) = &self.day_inputs {
                card = card.child(
                    div()
                        .mt(px(8.))
                        .h(px(30.))
                        .px(px(10.))
                        .flex()
                        .items_center()
                        .gap(px(6.))
                        .rounded(px(8.))
                        .bg(style::veil(0.06))
                        .text_size(px(12.))
                        .child(sized_icon("icons/plus.svg", style::faint_text(), 12.))
                        .child(div().flex_1().child(Input::new(&inputs.focus_site).appearance(false).cleanable(false))),
                );
            }
        }
        card.into_any_element()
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

/// Today hour by hour: a thin bar for each, this hour lit.
fn day_chart(hours: &[u64; 24], now: u32) -> AnyElement {
    let most = hours.iter().copied().max().unwrap_or(0).max(300);
    div()
        .mt(px(14.))
        .px(px(6.))
        .flex()
        .flex_col()
        .gap(px(5.))
        .child(
            div().h(px(64.)).flex().items_end().gap(px(2.)).children(hours.iter().enumerate().map(|(hour, seconds)| {
                let share = *seconds as f32 / most as f32;
                let lit = hour as u32 == now;
                div()
                    .flex_1()
                    .h(px((60. * share).max(2.)))
                    .rounded(px(2.))
                    .bg(if lit {
                        style::accent()
                    } else if *seconds > 0 {
                        style::text().opacity(0.38)
                    } else {
                        style::veil(0.10)
                    })
            })),
        )
        .child(
            div()
                .flex()
                .text_size(px(10.))
                .text_color(style::faint_text())
                .children(["0", "6", "12", "18"].map(|label| div().flex_1().child(label))),
        )
        .into_any_element()
}

/// The week: a bar for each day, today lit.
fn week_chart(week: &[(sail_core::day::Date, u64)], today: sail_core::day::Date) -> AnyElement {
    let letters = ["D", "L", "M", "M", "G", "V", "S"];
    let most = week.iter().map(|(_, seconds)| *seconds).max().unwrap_or(0).max(60);
    div()
        .mt(px(14.))
        .px(px(6.))
        .h(px(84.))
        .flex()
        .items_end()
        .gap(px(8.))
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
                .gap(px(5.))
                .child(div().w_full().h(px((62. * share).max(2.))).rounded(px(4.)).bg(if is_today {
                    style::accent()
                } else if *seconds > 0 {
                    style::text().opacity(0.38)
                } else {
                    style::veil(0.10)
                }))
                .child(
                    div()
                        .text_size(px(10.))
                        .text_color(if is_today { style::text() } else { style::faint_text() })
                        .child(letters[date.weekday() as usize]),
                )
        }))
        .into_any_element()
}

/// A ring that empties as the time passes, with the time left inside.
fn ring(share: f32, label: String) -> AnyElement {
    const SIZE: f32 = 68.;
    const WIDTH: f32 = 5.;
    let share = share.clamp(0., 1.);
    div()
        .relative()
        .size(px(SIZE))
        .flex_none()
        .child(
            canvas(
                |_, _, _| {},
                move |bounds, _, window, _| {
                    let center = bounds.center();
                    let radius = SIZE / 2. - WIDTH / 2. - 1.;
                    let point = |turn: f32| {
                        let angle = turn * std::f32::consts::TAU - std::f32::consts::FRAC_PI_2;
                        gpui::point(center.x + px(radius * angle.cos()), center.y + px(radius * angle.sin()))
                    };
                    let radii = gpui::point(px(radius), px(radius));
                    // The whole ring, faint: two halves.
                    let mut track = gpui::PathBuilder::stroke(px(WIDTH));
                    track.move_to(point(0.));
                    track.arc_to(radii, px(0.), false, true, point(0.5));
                    track.arc_to(radii, px(0.), false, true, point(0.9999));
                    if let Ok(path) = track.build() {
                        window.paint_path(path, style::veil(0.12));
                    }
                    if share > 0.001 {
                        let mut left = gpui::PathBuilder::stroke(px(WIDTH));
                        left.move_to(point(0.));
                        if share > 0.5 {
                            left.arc_to(radii, px(0.), false, true, point(0.5));
                        }
                        left.arc_to(radii, px(0.), false, true, point(share.min(0.9999)));
                        if let Ok(path) = left.build() {
                            window.paint_path(path, style::accent());
                        }
                    }
                },
            )
            .absolute()
            .size_full(),
        )
        .child(
            div()
                .absolute()
                .size_full()
                .flex()
                .items_center()
                .justify_center()
                .text_size(px(15.))
                .font_weight(gpui::FontWeight::SEMIBOLD)
                .child(SharedString::from(label)),
        )
        .into_any_element()
}

/// How much an activity matters: three bars, lit up to its priority.
pub(super) fn priority_bars(priority: u8, quiet: bool) -> AnyElement {
    let color = match priority {
        3 => style::danger(),
        2 => gpui::hsla(32. / 360., 0.9, 0.6, 1.),
        _ => style::muted(),
    };
    div()
        .h(px(11.))
        .flex()
        .items_end()
        .gap(px(1.5))
        .children((1..=3u8).map(|level| {
            div()
                .w(px(2.5))
                .h(px(3. + 3. * f32::from(level)))
                .rounded(px(1.))
                .bg(if !quiet && level <= priority { color } else { style::veil(0.22) })
        }))
        .into_any_element()
}

/// A raised card in a panel.
pub(super) fn card_div() -> gpui::Div {
    div().rounded(px(14.)).bg(style::card()).border_1().border_color(style::card_edge()).shadow_sm()
}

/// A chip of the composer: an icon and a few words, lit when it says
/// something chosen.
fn chip(id: &'static str, icon_path: &'static str, label: impl Into<SharedString>, lit: bool) -> gpui::Stateful<gpui::Div> {
    let color = if lit { style::accent() } else { style::muted() };
    div()
        .id(id)
        .h(px(24.))
        .max_w(px(120.))
        .px(px(8.))
        .flex()
        .items_center()
        .gap(px(4.))
        .rounded(px(7.))
        .cursor_pointer()
        .bg(if lit { style::accent().opacity(0.14) } else { style::veil(0.06) })
        .hover(|chip| chip.bg(style::veil(0.10)))
        .text_size(px(11.5))
        .text_color(color)
        .child(sized_icon(icon_path, color, 12.))
        .child(div().overflow_hidden().whitespace_nowrap().text_ellipsis().child(label.into()))
}

/// A button of a panel's header.
pub(super) fn header_button(id: &'static str, path: &'static str, on: bool) -> gpui::Stateful<gpui::Div> {
    div()
        .id(id)
        .size(px(26.))
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(7.))
        .cursor_pointer()
        .when(on, |button| button.bg(style::veil(0.10)))
        .hover(|button| button.bg(style::veil(0.08)))
        .child(icon(path, if on { style::text() } else { style::muted() }))
}

pub(super) fn section_title(text: &'static str) -> AnyElement {
    div()
        .mt(px(16.))
        .mb(px(4.))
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
        .min_w_0()
        .overflow_hidden()
        .whitespace_nowrap()
        .h(px(28.))
        .px(px(8.))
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
