//! The command bar: ⌘T and ⌘L open it over the page, to type an address
//! or a search, jump to an open tab, go back to a page from the history or
//! run one of Sail's commands. It is an overlay window (see `overlay`), so
//! it floats above the live page, which stays as it is: the field is a
//! pill of macOS's glass, the rows a card of glass under it, with the
//! activities, notes, history and downloads a click away at its foot. On
//! the new tab it opens where its search field is.

use std::cell::{Cell, RefCell};
use std::collections::HashSet;
use std::rc::Rc;

use gpui::{
    Action, AnyWindowHandle, Bounds, Context, Entity, InteractiveElement, IntoElement, MouseButton, ParentElement, Pixels, Render,
    SharedString, Styled, Subscription, WeakEntity, Window, canvas, div, prelude::*, px,
};
use gpui_component::input::{Input, InputEvent, InputState};
use sail_core::TabId;

use crate::browser::{
    AddressEscape, Browser, Find, NewSpace, PaletteMode, Print, Reload, ReopenClosedTab,
    ShowHistory, SuggestionDown, ToggleSidebar,
    SuggestionUp, ToggleFavorite, TogglePictureInPicture, ToggleSiteAdblock, ZoomIn, ZoomOut,
    ZoomReset,
};
use crate::library::NewWindow;
use crate::menus::{OpenSettings, ToggleSidebarPip};
use crate::services::{Favicons, HistoryStore};
use crate::style;
use crate::widgets::{icon, pretty_url, site_icon};

/// A card of glass: where, and how round.
type Glass = (Bounds<Pixels>, f32);

/// One kind of thing alone, from the bar's foot.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Only {
    Activities,
    Notes,
    Bookmarks,
    History,
    Downloads,
}

impl Only {
    const ALL: [Only; 5] = [Only::Activities, Only::Notes, Only::Bookmarks, Only::History, Only::Downloads];

    fn label(self) -> &'static str {
        match self {
            Only::Activities => "Attività",
            Only::Notes => "Note",
            Only::Bookmarks => "Segnalibri",
            Only::History => "Cronologia",
            Only::Downloads => "Download",
        }
    }

    fn icon(self) -> &'static str {
        match self {
            Only::Activities => "icons/list-checks.svg",
            Only::Notes => "icons/file-text.svg",
            Only::Bookmarks => "icons/bookmark.svg",
            Only::History => "icons/clock.svg",
            Only::Downloads => "icons/arrow-down-to-line.svg",
        }
    }
}

/// The bookmarks that match the words, the folder said beside them.
fn bookmark_choices(words: &[String], most: usize, cx: &gpui::App) -> Vec<Choice> {
    crate::bookmarks::all(cx)
        .into_iter()
        .filter(|bookmark| matches(words, &bookmark.title, &bookmark.url))
        .take(most)
        .map(|bookmark| Choice::Page {
            when: Some(bookmark.folder.unwrap_or_else(|| "Segnalibro".into()).into()),
            title: bookmark.title.into(),
            url: bookmark.url,
        })
        .collect()
}

/// Rows the bar shows at most, and in the history.
const MOST: usize = 9;
const MOST_HISTORY: usize = 12;
const MOST_LAUNCHER: usize = 12;

/// What a row of the bar does.
#[derive(Clone)]
pub enum Choice {
    /// Opens what was typed: an address, or a search.
    Go { url: String, title: SharedString, search: bool },
    /// Shows a tab that is already open.
    Tab { id: TabId, title: SharedString, url: String },
    /// Reopens a page from the history; `when` it was last visited.
    Page { url: String, title: SharedString, when: Option<SharedString> },
    Command(Command),
    /// An activity of the list, with when it is due.
    Activity { title: SharedString, when: Option<SharedString> },
    /// A note, opened in its editor.
    Note { path: std::path::PathBuf, title: SharedString, when: SharedString },
    /// A downloaded file, opened.
    Download { path: std::path::PathBuf, name: SharedString },
}

/// Sail's commands the bar can run, found by their name.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Command {
    NewWindow,
    NewSpace,
    ReopenClosedTab,
    Find,
    Reload,
    ToggleFavorite,
    PictureInPicture,
    SidebarPip,
    ZoomIn,
    ZoomOut,
    ZoomReset,
    Print,
    SiteAdblock,
    Sidebar,
    History,
    Archive,
    Settings,
}

impl Command {
    const ALL: &[Command] = &[
        Command::NewWindow,
        Command::NewSpace,
        Command::ReopenClosedTab,
        Command::Find,
        Command::Reload,
        Command::ToggleFavorite,
        Command::PictureInPicture,
        Command::SidebarPip,
        Command::ZoomIn,
        Command::ZoomOut,
        Command::ZoomReset,
        Command::Print,
        Command::SiteAdblock,
        Command::Sidebar,
        Command::History,
        Command::Archive,
        Command::Settings,
    ];

    /// Whether the system has it: the video in the sidebar is the Mac's.
    fn available(self) -> bool {
        self != Command::SidebarPip || platform::system::VIDEO_IN_SIDEBAR
    }

    fn label(self) -> &'static str {
        match self {
            Command::NewWindow => "Nuova finestra",
            Command::NewSpace => "Nuovo spazio",
            Command::ReopenClosedTab => "Riapri scheda chiusa",
            Command::Find => "Cerca nella pagina",
            Command::Reload => "Ricarica la pagina",
            Command::ToggleFavorite => "Aggiungi o togli dai preferiti",
            Command::PictureInPicture => "Picture in picture",
            Command::SidebarPip => "Picture in picture nella barra laterale",
            Command::ZoomIn => "Ingrandisci",
            Command::ZoomOut => "Riduci",
            Command::ZoomReset => "Dimensioni reali",
            Command::Print => "Stampa",
            Command::SiteAdblock => "Adblock su questo sito: spegni o riaccendi",
            Command::Sidebar => "Barra laterale compatta o intera",
            Command::History => "Cronologia",
            Command::Archive => "Schede archiviate",
            Command::Settings => "Impostazioni",
        }
    }

    fn icon(self) -> &'static str {
        match self {
            Command::NewWindow => "icons/app-window.svg",
            Command::NewSpace => "icons/layers.svg",
            Command::ReopenClosedTab => "icons/rotate-ccw.svg",
            Command::Find => "icons/scan-search.svg",
            Command::Reload => "icons/rotate-cw.svg",
            Command::ToggleFavorite => "icons/star.svg",
            Command::PictureInPicture | Command::SidebarPip => "icons/picture-in-picture-2.svg",
            Command::ZoomIn => "icons/zoom-in.svg",
            Command::ZoomOut => "icons/zoom-out.svg",
            Command::ZoomReset => "icons/search.svg",
            Command::Print => "icons/printer.svg",
            Command::SiteAdblock => "icons/shield.svg",
            Command::Sidebar => "icons/panel-left.svg",
            Command::History => "icons/clock.svg",
            Command::Archive => "icons/archive.svg",
            Command::Settings => "icons/settings.svg",
        }
    }

    /// The action the command is; it runs where the browser window has
    /// its keys.
    pub fn action(self) -> Box<dyn Action> {
        match self {
            Command::NewWindow => Box::new(NewWindow),
            Command::NewSpace => Box::new(NewSpace),
            Command::ReopenClosedTab => Box::new(ReopenClosedTab),
            Command::Find => Box::new(Find),
            Command::Reload => Box::new(Reload),
            Command::ToggleFavorite => Box::new(ToggleFavorite),
            Command::PictureInPicture => Box::new(TogglePictureInPicture),
            Command::SidebarPip => Box::new(ToggleSidebarPip),
            Command::ZoomIn => Box::new(ZoomIn),
            Command::ZoomOut => Box::new(ZoomOut),
            Command::ZoomReset => Box::new(ZoomReset),
            Command::Print => Box::new(Print),
            Command::SiteAdblock => Box::new(ToggleSiteAdblock),
            Command::Sidebar => Box::new(ToggleSidebar),
            Command::History => Box::new(ShowHistory),
            Command::Archive => Box::new(crate::browser::ShowArchive),
            Command::Settings => Box::new(OpenSettings),
        }
    }
}

/// An open tab, as the bar lists it.
pub struct TabEntry {
    pub id: TabId,
    pub title: SharedString,
    pub url: String,
    pub active: bool,
}

pub struct Palette {
    browser: WeakEntity<Browser>,
    parent: AnyWindowHandle,
    /// What the bar was opened for: a new tab, the tab in view, the history.
    mode: PaletteMode,
    input: Entity<InputState>,
    /// The window's open tabs, read when the bar opened.
    tabs: Vec<TabEntry>,
    choices: Vec<Choice>,
    highlighted: usize,
    /// On the new tab: where its search field is, in this window.
    anchor: Option<Bounds<Pixels>>,
    /// One kind alone, chosen at the bar's foot.
    only: Option<Only>,
    /// Where the field and the rows are, as last drawn, and the glass laid
    /// under them.
    field: Rc<Cell<Bounds<Pixels>>>,
    card: Rc<Cell<Option<Bounds<Pixels>>>>,
    glass: Rc<RefCell<Vec<Glass>>>,
    /// The window was the active one at least once: losing that closes it.
    was_active: bool,
    closed: bool,
    _subscriptions: Vec<Subscription>,
}

impl Palette {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        browser: WeakEntity<Browser>,
        parent: AnyWindowHandle,
        mode: PaletteMode,
        text: String,
        tabs: Vec<TabEntry>,
        anchor: Option<Bounds<Pixels>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(match mode {
                    PaletteMode::History => "Cerca nella cronologia",
                    PaletteMode::Archive => "Cerca nelle schede archiviate",
                    PaletteMode::Launcher => "Cerca in schede, attività, note, download e cronologia",
                    _ => "Cerca, scrivi un indirizzo o un comando",
                })
                .default_value(text)
        });
        let subscriptions = vec![
            cx.subscribe_in(&input, window, Self::on_input),
            cx.observe_window_activation(window, |this, window, cx| {
                if window.is_window_active() {
                    this.was_active = true;
                } else if this.was_active {
                    this.close(false, window, cx);
                }
            }),
        ];
        input.update(cx, |input, cx| {
            input.focus(window, cx);
            input.select_all(window, cx);
        });
        let mut palette = Self {
            browser,
            parent,
            mode,
            input,
            tabs,
            choices: Vec::new(),
            highlighted: 0,
            anchor,
            only: None,
            field: Rc::default(),
            card: Rc::default(),
            glass: Rc::default(),
            was_active: false,
            closed: false,
            _subscriptions: subscriptions,
        };
        palette.refresh(cx);
        palette
    }

    fn on_input(
        &mut self,
        _: &Entity<InputState>,
        event: &InputEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            InputEvent::Change => self.refresh(cx),
            InputEvent::PressEnter { .. } => self.choose(self.highlighted, window, cx),
            InputEvent::Focus | InputEvent::Blur => {}
        }
    }

    /// The rows for what is typed: open it, open tabs, the history, commands.
    fn refresh(&mut self, cx: &mut Context<Self>) {
        let text = self.input.read(cx).value().trim().to_string();
        let words: Vec<String> = text.to_lowercase().split_whitespace().map(str::to_string).collect();
        let tabs = &self.tabs;
        let mut choices = Vec::new();

        if let Some(only) = self.only {
            self.choices = self.only_choices(only, &text, &words, cx);
            self.highlighted = 0;
            cx.notify();
            return;
        }

        if self.mode == PaletteMode::Archive {
            let now = crate::services::now_seconds();
            self.choices = cx
                .global::<crate::archive::Archive>()
                .0
                .iter()
                .filter(|tab| matches(&words, &tab.title, &tab.url))
                .take(MOST_HISTORY)
                .map(|tab| Choice::Page {
                    title: if tab.title.is_empty() { pretty_url(&tab.url) } else { tab.title.clone() }.into(),
                    when: Some(format!("archiviata {}", sail_core::history::ago(tab.at, now)).into()),
                    url: tab.url.clone(),
                })
                .collect();
            self.highlighted = 0;
            cx.notify();
            return;
        }

        if self.mode == PaletteMode::Launcher {
            self.choices = self.launcher_choices(&text, &words, cx);
            self.highlighted = 0;
            cx.notify();
            return;
        }

        if self.mode == PaletteMode::History {
            let pages = if text.is_empty() {
                HistoryStore::recent(cx, MOST_HISTORY)
            } else {
                HistoryStore::suggest(cx, &text, MOST_HISTORY)
            };
            let now = crate::services::now_seconds();
            self.choices = pages
                .into_iter()
                .map(|page| Choice::Page {
                    title: if page.title.is_empty() { pretty_url(&page.url) } else { page.title.clone() }.into(),
                    when: Some(sail_core::history::ago(page.last_visit, now).into()),
                    url: page.url,
                })
                .collect();
            self.highlighted = 0;
            cx.notify();
            return;
        }

        if !text.is_empty()
            && let Some(url) = crate::settings::resolve(cx, &text)
        {
            let engine = cx.global::<crate::settings::Settings>().engine();
            let search = url.starts_with(engine.url);
            let title = if search {
                format!("Cerca «{text}»")
            } else {
                format!("Apri {}", pretty_url(&url))
            };
            choices.push(Choice::Go {
                url,
                title: title.into(),
                search,
            });
        }

        let matching_tabs = tabs
            .iter()
            .filter(|tab| !tab.active)
            .filter(|tab| matches(&words, &tab.title, &tab.url))
            .take(if text.is_empty() { 6 } else { 4 });
        for tab in matching_tabs {
            choices.push(Choice::Tab {
                id: tab.id,
                title: tab.title.clone(),
                url: tab.url.clone(),
            });
        }

        if !text.is_empty() {
            let open: HashSet<&str> = tabs.iter().map(|tab| tab.url.as_str()).collect();
            let kept = bookmark_choices(&words, 3, cx);
            let kept_urls: Vec<String> = kept
                .iter()
                .filter_map(|choice| match choice {
                    Choice::Page { url, .. } => Some(url.clone()),
                    _ => None,
                })
                .collect();
            choices.extend(kept);
            for page in HistoryStore::suggest(cx, &text, 6) {
                if open.contains(page.url.as_str()) || kept_urls.contains(&page.url) {
                    continue;
                }
                let title = if page.title.is_empty() { pretty_url(&page.url) } else { page.title.clone() };
                choices.push(Choice::Page {
                    url: page.url,
                    title: title.into(),
                    when: None,
                });
            }
            let commands = Command::ALL
                .iter()
                .filter(|command| command.available() && matches(&words, command.label(), ""))
                .take(3);
            for command in commands {
                choices.push(Choice::Command(*command));
            }
        }

        choices.truncate(MOST);
        self.choices = choices;
        self.highlighted = 0;
        cx.notify();
    }

    /// One kind alone: what matches the words, or the latest with none.
    fn only_choices(&self, only: Only, text: &str, words: &[String], cx: &mut Context<Self>) -> Vec<Choice> {
        match only {
            Only::Activities => {
                let now = crate::day::now();
                crate::day::activities(cx)
                    .iter()
                    .filter(|activity| !activity.done && matches(words, &activity.text, ""))
                    .take(MOST_LAUNCHER)
                    .map(|activity| Choice::Activity {
                        title: activity.text.clone().into(),
                        when: activity.due.map(|due| sail_core::day::due_label(due, now.date).into()),
                    })
                    .collect()
            }
            Only::Notes => crate::notes::list()
                .into_iter()
                .filter(|note| matches(words, &note.title, &note.preview))
                .take(MOST_LAUNCHER)
                .map(|note| Choice::Note { when: crate::notes::when(note.modified).into(), title: note.title.into(), path: note.path })
                .collect(),
            Only::Bookmarks => bookmark_choices(words, MOST_LAUNCHER, cx),
            Only::History => {
                let pages = if text.is_empty() { HistoryStore::recent(cx, MOST_HISTORY) } else { HistoryStore::suggest(cx, text, MOST_HISTORY) };
                let now = crate::services::now_seconds();
                pages
                    .into_iter()
                    .map(|page| Choice::Page {
                        title: if page.title.is_empty() { pretty_url(&page.url) } else { page.title.clone() }.into(),
                        when: Some(sail_core::history::ago(page.last_visit, now).into()),
                        url: page.url,
                    })
                    .collect()
            }
            Only::Downloads => cx
                .global::<crate::downloads::Downloads>()
                .items
                .iter()
                .filter(|item| matches(words, &item.name, ""))
                .filter_map(|item| Some(Choice::Download { path: item.path.clone()?, name: item.name.clone().into() }))
                .take(MOST_LAUNCHER)
                .collect(),
        }
    }

    /// A kind alone, or all again.
    fn set_only(&mut self, only: Option<Only>, window: &mut Window, cx: &mut Context<Self>) {
        self.only = if self.only == only { None } else { only };
        self.input.update(cx, |input, cx| input.focus(window, cx));
        self.refresh(cx);
    }

    /// What the launcher finds: open tabs, activities, notes, downloads,
    /// the history and the commands; with nothing typed, what is at hand.
    fn launcher_choices(&self, text: &str, words: &[String], cx: &mut Context<Self>) -> Vec<Choice> {
        let mut choices = Vec::new();
        if !text.is_empty()
            && let Some(url) = crate::settings::resolve(cx, text)
        {
            let search = url.starts_with(cx.global::<crate::settings::Settings>().engine().url);
            let title = if search { format!("Cerca «{text}»") } else { format!("Apri {}", pretty_url(&url)) };
            choices.push(Choice::Go { url, title: title.into(), search });
        }
        let few = if text.is_empty() { 3 } else { 4 };
        for tab in self.tabs.iter().filter(|tab| matches(words, &tab.title, &tab.url)).take(few) {
            choices.push(Choice::Tab { id: tab.id, title: tab.title.clone(), url: tab.url.clone() });
        }
        let now = crate::day::now();
        let activities = crate::day::activities(cx);
        let activities = activities
            .iter()
            .filter(|activity| !activity.done)
            .filter(|activity| {
                if text.is_empty() {
                    matches!(activity.group(now), sail_core::day::Group::Overdue | sail_core::day::Group::Today)
                } else {
                    matches(words, &activity.text, "")
                }
            })
            .take(3);
        for activity in activities {
            choices.push(Choice::Activity {
                title: activity.text.clone().into(),
                when: activity.due.map(|due| sail_core::day::due_label(due, now.date).into()),
            });
        }
        for note in crate::notes::list().into_iter().filter(|note| matches(words, &note.title, &note.preview)).take(3) {
            choices.push(Choice::Note {
                when: crate::notes::when(note.modified).into(),
                title: note.title.into(),
                path: note.path,
            });
        }
        if !text.is_empty() {
            let found: Vec<(std::path::PathBuf, String)> = cx
                .global::<crate::downloads::Downloads>()
                .items
                .iter()
                .filter(|item| matches(words, &item.name, ""))
                .filter_map(|item| Some((item.path.clone()?, item.name.clone())))
                .take(3)
                .collect();
            for (path, name) in found {
                choices.push(Choice::Download { path, name: name.into() });
            }
            choices.extend(bookmark_choices(words, 3, cx));
            let open: HashSet<&str> = self.tabs.iter().map(|tab| tab.url.as_str()).collect();
            for page in HistoryStore::suggest(cx, text, 4) {
                if open.contains(page.url.as_str()) {
                    continue;
                }
                let title = if page.title.is_empty() { pretty_url(&page.url) } else { page.title.clone() };
                choices.push(Choice::Page { url: page.url, title: title.into(), when: None });
            }
            for command in Command::ALL.iter().filter(|command| command.available() && matches(words, command.label(), "")).take(2) {
                choices.push(Choice::Command(*command));
            }
        }
        choices.truncate(MOST_LAUNCHER);
        choices
    }

    fn choose(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(choice) = self.choices.get(index).cloned() else {
            self.close(true, window, cx);
            return;
        };
        // A tab back from the archive leaves it.
        if self.mode == PaletteMode::Archive
            && let Choice::Page { url, .. } = &choice
        {
            crate::archive::remove(url, cx);
        }
        // From the history a page opens in a new tab, leaving this one be.
        let (browser, new_tab) = (self.browser.clone(), self.mode != PaletteMode::ThisTab);
        self.close(false, window, cx);
        let _ = self.parent.update(cx, |_, window, cx| {
            window.activate_window();
            if let Some(browser) = browser.upgrade() {
                browser.update(cx, |browser, cx| {
                    browser.run_palette_choice(choice, new_tab, window, cx);
                });
            }
        });
    }

    /// Closes the bar. `give_back` returns the keyboard to the page: the
    /// user dismissed the bar rather than going elsewhere.
    fn close(&mut self, give_back: bool, window: &mut Window, cx: &mut Context<Self>) {
        if std::mem::replace(&mut self.closed, true) {
            return;
        }
        window.remove_window();
        let browser = self.browser.clone();
        let _ = self.parent.update(cx, |_, window, cx| {
            if give_back {
                window.activate_window();
            }
            if let Some(browser) = browser.upgrade() {
                browser.update(cx, |browser, cx| browser.palette_closed(give_back, window, cx));
            }
        });
    }

    fn on_up(&mut self, _: &SuggestionUp, _: &mut Window, cx: &mut Context<Self>) {
        self.highlighted = self.highlighted.saturating_sub(1);
        cx.notify();
    }

    fn on_down(&mut self, _: &SuggestionDown, _: &mut Window, cx: &mut Context<Self>) {
        if !self.choices.is_empty() {
            self.highlighted = (self.highlighted + 1).min(self.choices.len() - 1);
        }
        cx.notify();
    }

    fn on_escape(&mut self, _: &AddressEscape, window: &mut Window, cx: &mut Context<Self>) {
        self.close(true, window, cx);
    }

    fn render_choice(&self, index: usize, choice: &Choice, cx: &mut Context<Self>) -> impl IntoElement {
        let (leading, title, detail, hint): (gpui::AnyElement, SharedString, Option<SharedString>, SharedString) =
            match choice {
                Choice::Go { url, title, search } => (
                    if *search {
                        icon("icons/search.svg", style::muted()).into_any_element()
                    } else {
                        site_icon(Favicons::for_page(cx, url), style::muted())
                    },
                    title.clone(),
                    None,
                    if *search { cx.global::<crate::settings::Settings>().engine().name } else { "Apri" }.into(),
                ),
                Choice::Tab { title, url, .. } => (
                    site_icon(Favicons::for_page(cx, url), style::muted()),
                    title.clone(),
                    Some(pretty_url(url).into()),
                    "Scheda aperta".into(),
                ),
                Choice::Page { url, title, when } => (
                    site_icon(Favicons::for_page(cx, url), style::muted()),
                    title.clone(),
                    Some(pretty_url(url).into()),
                    when.clone().unwrap_or_else(|| "Cronologia".into()),
                ),
                Choice::Command(command) => (
                    icon(command.icon(), style::muted()).into_any_element(),
                    command.label().into(),
                    None,
                    "Comando".into(),
                ),
                Choice::Activity { title, when } => (
                    icon("icons/check.svg", style::muted()).into_any_element(),
                    title.clone(),
                    when.clone(),
                    "Attività".into(),
                ),
                Choice::Note { title, when, .. } => (
                    icon("icons/file-text.svg", style::muted()).into_any_element(),
                    title.clone(),
                    Some(when.clone()),
                    "Nota".into(),
                ),
                Choice::Download { name, .. } => (
                    icon("icons/arrow-down-to-line.svg", style::muted()).into_any_element(),
                    name.clone(),
                    None,
                    "Download".into(),
                ),
            };
        let highlighted = index == self.highlighted;
        div()
            .id(("choice", index))
            .h(px(42.))
            .flex_none()
            .px(px(10.))
            .flex()
            .items_center()
            .gap(px(10.))
            .rounded(px(14.))
            .cursor_pointer()
            .when(highlighted, |row| row.bg(style::veil(0.10)))
            .when(!highlighted, |row| row.hover(|row| row.bg(style::veil(0.05))))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, _, window, cx| this.choose(index, window, cx)),
            )
            .child(div().size(px(18.)).flex_none().flex().items_center().justify_center().child(leading))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .overflow_hidden()
                    .child(
                        div()
                            .flex_shrink_0()
                            .max_w(px(320.))
                            .text_size(px(13.5))
                            .text_color(style::text())
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .text_ellipsis()
                            .child(title),
                    )
                    .children(detail.map(|detail| {
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_size(px(12.))
                            .text_color(style::faint_text())
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .text_ellipsis()
                            .child(detail)
                    })),
            )
            .child(
                div()
                    .flex_none()
                    .text_size(px(11.5))
                    .text_color(if highlighted { style::muted() } else { style::faint_text() })
                    .child(hint),
            )
    }
}

impl Render for Palette {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let size = window.viewport_size();
        // On the new tab: where its search field is, a little wider for the
        // rows; elsewhere at the top, in the middle.
        let (left, top, width) = match self.anchor {
            Some(anchor) => {
                let width = f32::from(anchor.size.width).max(560.).min(f32::from(size.width) - 32.);
                let center = f32::from(anchor.origin.x) + f32::from(anchor.size.width) / 2.;
                (center - width / 2., f32::from(anchor.origin.y) - 4., width)
            }
            None => {
                let width = (f32::from(size.width) - 64.).clamp(300., 640.);
                ((f32::from(size.width) - width) / 2., (f32::from(size.height) * 0.12).clamp(16., 110.), width)
            }
        };
        let rows: Vec<_> = self
            .choices
            .iter()
            .enumerate()
            .map(|(index, choice)| self.render_choice(index, choice, cx).into_any_element())
            .collect();
        let enter = match self.choices.get(self.highlighted) {
            Some(Choice::Tab { .. }) => "Vai alla scheda",
            Some(Choice::Go { search: true, .. }) => "Cerca",
            Some(Choice::Command(_)) => "Esegui",
            Some(Choice::Activity { .. }) => "Mostra",
            Some(_) => "Apri",
            None => "",
        };
        let only = self.only;
        // Room for the Enter hint's words beside the kinds.
        let roomy = width >= 700.;
        let filters: Vec<_> = Only::ALL
            .iter()
            .map(|&kind| {
                let on = only == Some(kind);
                div()
                    .id(SharedString::from(format!("only-{}", kind.label())))
                    .flex_none()
                    .h(px(28.))
                    .px(px(8.))
                    .flex()
                    .items_center()
                    .gap(px(5.))
                    .rounded_full()
                    .cursor_pointer()
                    .text_size(px(12.))
                    .text_color(if on { style::text() } else { style::muted() })
                    .when(on, |chip| chip.bg(style::veil(0.12)))
                    .when(!on, |chip| chip.hover(|chip| chip.bg(style::veil(0.06))))
                    .on_mouse_down(MouseButton::Left, cx.listener(move |this, _, window, cx| this.set_only(Some(kind), window, cx)))
                    .child(icon(kind.icon(), if on { style::text() } else { style::muted() }))
                    .child(kind.label())
                    .into_any_element()
            })
            .collect();
        let (field_bounds, card_bounds) = (self.field.clone(), self.card.clone());
        let (field_now, card_now, laid) = (self.field.clone(), self.card.clone(), self.glass.clone());

        div()
            .id("palette")
            .size_full()
            .relative()
            .text_color(style::text())
            .on_action(cx.listener(Self::on_up))
            .on_action(cx.listener(Self::on_down))
            .on_action(cx.listener(Self::on_escape))
            // The page stays as it is; a click on it gives up.
            .child(
                div()
                    .id("scrim")
                    .absolute()
                    .inset_0()
                    .on_mouse_down(MouseButton::Left, cx.listener(|this, _, window, cx| this.close(true, window, cx))),
            )
            .child(
                div()
                    .absolute()
                    .top(px(top))
                    .left(px(left))
                    .w(px(width))
                    .flex()
                    .flex_col()
                    .gap(px(8.))
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    // The field: a pill of glass.
                    .child(
                        div()
                            .id("palette-field")
                            .relative()
                            .h(px(52.))
                            .px(px(18.))
                            .flex()
                            .items_center()
                            .gap(px(12.))
                            .rounded_full()
                            .bg(style::glass_tint(0.32))
                            .border_1()
                            .border_color(style::veil(0.16))
                            .text_size(px(16.))
                            .child(canvas(move |bounds, _, _| field_bounds.set(bounds), |_, _, _, _| {}).absolute().top_0().left_0().size_full())
                            .child(icon("icons/search.svg", style::muted()))
                            .child(div().flex_1().child(Input::new(&self.input).appearance(false).cleanable(false))),
                    )
                    // The rows, and the kinds at the foot: a card of glass.
                    .child(
                            div()
                                .id("palette-card")
                                .relative()
                                .flex()
                                .flex_col()
                                .rounded(px(22.))
                                .bg(style::glass_tint(0.38))
                                .border_1()
                                .border_color(style::veil(0.14))
                                .child(canvas(move |bounds, _, _| card_bounds.set(Some(bounds)), |_, _, _, _| {}).absolute().top_0().left_0().size_full())
                                .when(!rows.is_empty(), |card| card.child(div().p(px(6.)).flex().flex_col().gap(px(2.)).children(rows)))
                                .when(self.choices.is_empty() && self.only.is_some(), |card| {
                                    card.child(div().px(px(18.)).py(px(14.)).text_size(px(12.5)).text_color(style::faint_text()).child("Niente qui."))
                                })
                                .child(
                                    div()
                                        .h(px(44.))
                                        .px(px(8.))
                                        .flex()
                                        .items_center()
                                        .gap(px(2.))
                                        .border_t_1()
                                        .border_color(style::veil(0.08))
                                        // The kinds take what is left, and never push
                                        // the Enter hint out of the card.
                                        .child(div().flex_1().min_w_0().overflow_hidden().flex().items_center().gap(px(2.)).children(filters))
                                        .when(!enter.is_empty(), |foot| {
                                            foot.child(
                                                div()
                                                    .flex_none()
                                                    .h(px(28.))
                                                    .px(px(if roomy { 10. } else { 8. }))
                                                    .flex()
                                                    .items_center()
                                                    .gap(px(8.))
                                                    .rounded_full()
                                                    .bg(style::veil(0.08))
                                                    .text_size(px(12.))
                                                    .text_color(style::muted())
                                                    // A narrow bar says only the key.
                                                    .when(roomy, |hint| hint.child(enter))
                                                    .child(icon("icons/corner-down-left.svg", style::faint_text())),
                                            )
                                        }),
                                ),
                        ),
            )
            // Once laid out: macOS's glass under the field and the card,
            // laid again only when they moved or grew.
            .child(
                canvas(
                    move |_, window, _| {
                        let mut cards = vec![(field_now.get(), 26.)];
                        if let Some(card) = card_now.get() {
                            cards.push((card, 22.));
                        }
                        if *laid.borrow() != cards {
                            crate::overlay::frost(window, &cards);
                            *laid.borrow_mut() = cards;
                        }
                    },
                    |_, _, _, _| {},
                )
                .absolute()
                .size_0(),
            )
    }
}

/// Whether every typed word is in the title or the address.
fn matches(words: &[String], title: &str, url: &str) -> bool {
    let title = title.to_lowercase();
    let url = url.to_lowercase();
    words.iter().all(|word| title.contains(word.as_str()) || url.contains(word.as_str()))
}

#[cfg(test)]
mod tests {
    use super::matches;

    #[test]
    fn every_word_must_match_the_title_or_the_address() {
        let words = |text: &str| text.split_whitespace().map(str::to_string).collect::<Vec<_>>();
        assert!(matches(&words("tube"), "YouTube", "https://youtube.com/"));
        assert!(matches(&words("mail google"), "Posta", "https://mail.google.com/"));
        assert!(!matches(&words("mail github"), "Posta", "https://mail.google.com/"));
        assert!(matches(&[], "qualsiasi", ""));
    }
}
