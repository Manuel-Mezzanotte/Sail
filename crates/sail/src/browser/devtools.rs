//! Sail's own developer tools (⌥⌘I), docked at the right of the page:
//! the console with a line to run code, the network with what the page
//! asked for and what the adblock stopped, and the site's storage. Drawn
//! by Sail; the page side is `devtools.js` in the WebKit crate, listening
//! only while the tools are open, on the tab in view.

use std::collections::{HashMap, HashSet};
use std::ops::Range;

use gpui::{
    AnyElement, AppContext, ClipboardItem, Context, Entity, Hsla, InteractiveElement, IntoElement, MouseButton,
    ParentElement, ScrollStrategy, SharedString, StatefulInteractiveElement, Styled, Subscription,
    UniformListScrollHandle, Window, div, hsla, prelude::*, px, uniform_list,
};
use gpui_component::Sizable as _;
use gpui_component::input::{Input, InputEvent, InputState, TextareaState};
use sail_core::TabId;
use sail_core::downloads::format_size;
use serde_json::Value;

use super::Browser;

mod application;
mod audit;
mod console;
mod device;
mod elements;
mod network;
mod performance;
mod security;
mod sources;

pub(in crate::browser) use device::{DeviceView, device_frame};
use crate::style;
use crate::widgets::{icon, sized_icon, tip};

/// The panel's width at first, and the narrowest and widest it gets.
pub const WIDTH: f32 = 540.;
pub const NARROWEST: f32 = 400.;
const ROW: f32 = 26.;
/// What the tools keep at most.
const MOST_LINES: usize = 2000;
const MOST_REQUESTS: usize = 3000;
const MONO: &str = "Menlo";
/// The fields' text: 12 points, as the rest of the tools (the size is
/// shrunk by 0.875 for the text).
fn field_size() -> gpui_component::Size {
    gpui_component::Size::Size(px(13.72))
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Pane {
    Elements,
    Console,
    Network,
    Sources,
    Performance,
    Application,
    Security,
    Audit,
}

impl Pane {
    const ALL: [Pane; 8] = [
        Pane::Elements,
        Pane::Console,
        Pane::Network,
        Pane::Sources,
        Pane::Performance,
        Pane::Application,
        Pane::Security,
        Pane::Audit,
    ];

    fn label(self) -> &'static str {
        match self {
            Pane::Elements => "Elementi",
            Pane::Console => "Console",
            Pane::Network => "Rete",
            Pane::Sources => "Sorgenti",
            Pane::Performance => "Prestazioni",
            Pane::Application => "Applicazione",
            Pane::Security => "Sicurezza",
            Pane::Audit => "Controlli",
        }
    }

    fn icon(self) -> &'static str {
        match self {
            Pane::Elements => "icons/code-xml.svg",
            Pane::Console => "icons/terminal.svg",
            Pane::Network => "icons/arrow-down-up.svg",
            Pane::Sources => "icons/file-code.svg",
            Pane::Performance => "icons/gauge.svg",
            Pane::Application => "icons/database.svg",
            Pane::Security => "icons/shield-check.svg",
            Pane::Audit => "icons/list-checks.svg",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Level {
    #[default]
    Log,
    Info,
    Warn,
    Error,
    Debug,
    /// What the author typed, and what it gave back.
    Input,
    Result,
    /// A new page started.
    Page,
}

impl Level {
    fn from(name: &str) -> Self {
        match name {
            "info" => Level::Info,
            "warn" => Level::Warn,
            "error" => Level::Error,
            "debug" => Level::Debug,
            _ => Level::Log,
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct Line {
    pub level: Level,
    pub text: String,
    pub source: String,
    pub at: String,
    /// The same message again right after: told once, with a count.
    pub repeat: u32,
    /// The values as the page described them: those that open, open.
    pub args: Vec<console::Arg>,
    /// How deep in console.group it was told; a group's own line, and
    /// whether its lines are folded away.
    pub depth: u32,
    pub group: bool,
    pub collapsed: bool,
    pub table: Option<console::Table>,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    Document,
    Script,
    Style,
    Image,
    Font,
    Fetch,
    Media,
    Socket,
    Manifest,
    Other,
}

impl Kind {
    const FILTERS: [(Option<Kind>, &'static str); 11] = [
        (None, "Tutto"),
        (Some(Kind::Fetch), "Fetch/XHR"),
        (Some(Kind::Document), "Documenti"),
        (Some(Kind::Script), "Script"),
        (Some(Kind::Style), "Stili"),
        (Some(Kind::Image), "Immagini"),
        (Some(Kind::Font), "Font"),
        (Some(Kind::Media), "Media"),
        (Some(Kind::Socket), "WS"),
        (Some(Kind::Manifest), "Manifest"),
        (Some(Kind::Other), "Altro"),
    ];

    /// From the browser's initiator and the address's extension.
    fn of(initiator: &str, url: &str) -> Self {
        let path = url.split(['?', '#']).next().unwrap_or_default().to_ascii_lowercase();
        let extension = path.rsplit('.').next().unwrap_or_default();
        match (initiator, extension) {
            ("document", _) => Kind::Document,
            ("fetch" | "xmlhttprequest" | "beacon", _) => Kind::Fetch,
            (_, "js" | "mjs") | ("script", _) => Kind::Script,
            (_, "css") => Kind::Style,
            (_, "png" | "jpg" | "jpeg" | "gif" | "webp" | "avif" | "svg" | "ico") | ("img" | "image", _) => Kind::Image,
            (_, "woff" | "woff2" | "ttf" | "otf") => Kind::Font,
            (_, "mp4" | "webm" | "m3u8" | "mp3" | "m4a" | "ts") | ("video" | "audio", _) => Kind::Media,
            ("link", _) => Kind::Style,
            _ => Kind::Other,
        }
    }

    fn label(self) -> &'static str {
        match self {
            Kind::Document => "doc",
            Kind::Script => "js",
            Kind::Style => "css",
            Kind::Image => "img",
            Kind::Font => "font",
            Kind::Fetch => "fetch",
            Kind::Media => "media",
            Kind::Socket => "ws",
            Kind::Manifest => "manif",
            Kind::Other => "altro",
        }
    }

    fn color(self) -> Hsla {
        let hue = match self {
            Kind::Document => 212.,
            Kind::Script => 45.,
            Kind::Style => 280.,
            Kind::Image => 150.,
            Kind::Font => 330.,
            Kind::Fetch => 190.,
            Kind::Media => 20.,
            Kind::Socket => 100.,
            Kind::Manifest => 250.,
            Kind::Other => 220.,
        };
        hsla(hue / 360., 0.70, 0.68, 1.)
    }
}

/// A redirect on a request's way: its status, from where, its headers.
pub type Redirect = (u16, String, Vec<(String, String)>);

#[derive(Clone, Debug)]
pub struct Request {
    pub url: String,
    pub name: String,
    pub host: String,
    pub kind: Kind,
    pub method: String,
    pub status: u16,
    pub size: u64,
    pub body: u64,
    /// Milliseconds from the page's start, and how long it took.
    pub start: f64,
    pub duration: f64,
    pub protocol: String,
    pub content_type: String,
    pub blocked: bool,
    pub failed: bool,
    /// WebKit's id of the load, when its network side told it.
    pub id: Option<u64>,
    /// When it left, in seconds since 1970 (WebKit's).
    pub sent_at: f64,
    pub cached: bool,
    pub error: String,
    pub request_headers: Vec<(String, String)>,
    pub response_headers: Vec<(String, String)>,
    /// What was sent with it.
    pub payload: Option<String>,
    pub response: Option<network::Body>,
    /// Queue, DNS, connection, TLS, waiting, download, in milliseconds.
    pub phases: Option<[f64; 6]>,
    /// The redirects on the way: status, from where, and their headers.
    pub redirects: Vec<Redirect>,
    /// A WebSocket's id in the page, and its messages.
    pub socket: Option<u64>,
    pub frames: Vec<network::Frame>,
    /// The page's timing joined it; the page's own view of it (fetch, XHR).
    pub timed: bool,
    pub captured: bool,
    /// `fetch` or `xhr`, for what scripts asked for.
    pub via: String,
}

impl Request {
    fn new(url: &str, kind: Kind) -> Self {
        let parsed = url::Url::parse(url).ok();
        let host = parsed.as_ref().and_then(|url| url.host_str().map(str::to_string)).unwrap_or_default();
        let name = parsed
            .as_ref()
            .and_then(|url| url.path_segments().and_then(|mut parts| parts.next_back().map(str::to_string)))
            .filter(|name| !name.is_empty())
            .or_else(|| parsed.as_ref().map(|url| url.path().to_string()))
            .unwrap_or_else(|| url.to_string());
        let query = parsed.as_ref().and_then(|url| url.query()).map(|query| format!("?{query}")).unwrap_or_default();
        Self {
            url: url.to_string(),
            name: format!("{name}{query}"),
            host,
            kind,
            method: String::new(),
            status: 0,
            size: 0,
            body: 0,
            start: 0.,
            duration: 0.,
            protocol: String::new(),
            content_type: String::new(),
            blocked: false,
            failed: false,
            id: None,
            sent_at: 0.,
            cached: false,
            error: String::new(),
            request_headers: Vec::new(),
            response_headers: Vec::new(),
            payload: None,
            response: None,
            phases: None,
            redirects: Vec::new(),
            socket: None,
            frames: Vec::new(),
            timed: false,
            captured: false,
            via: String::new(),
        }
    }
}

pub struct Devtools {
    /// The tab the tools listen to: the one in view.
    pub tab: TabId,
    pub pane: Pane,
    /// The pane last in view: when another comes, whatever the way, the
    /// page's light goes (`sync_devtools`).
    shown_pane: Pane,
    lines: Vec<Line>,
    requests: Vec<Request>,
    level: Option<Level>,
    kind: Option<Kind>,
    only_blocked: bool,
    selected_line: Option<usize>,
    selected_request: Option<usize>,
    input: Entity<InputState>,
    /// The fields that filter the console, the network and the sources.
    console_search: Entity<InputState>,
    network_search: Entity<InputState>,
    sources_search: Entity<InputState>,
    code_search: Entity<InputState>,
    /// The elements: finding in the tree, the field to write a declaration
    /// or an attribute, the element as HTML, the computed styles' filter.
    dom_search: Entity<InputState>,
    dom_edit: Entity<InputState>,
    html_edit: Entity<TextareaState>,
    computed_search: Entity<InputState>,
    /// The application: a storage value to write.
    app_edit: Entity<InputState>,
    console_query: String,
    network_query: String,
    /// The page the tools last heard of: a new one starts its lists again.
    page_url: String,
    /// The network: the tab of a request in full, the order, the filters,
    /// whether WebKit's network side speaks, when the page started (ms
    /// since 1970), its site, and its two load times.
    detail_tab: network::DetailTab,
    sort: Option<(network::SortBy, bool)>,
    third_party: bool,
    preserve: bool,
    native: bool,
    origin_ms: f64,
    site: String,
    dcl: Option<f64>,
    load: Option<f64>,
    response_view: Option<network::ResponseView>,
    pretty_response: bool,
    json_open: HashSet<String>,
    /// The console: what was typed (the arrows go back in it), the objects
    /// open in the chosen message and their properties, read from the page.
    history: Vec<String>,
    history_at: Option<usize>,
    console_open: HashSet<u64>,
    console_props: HashMap<u64, Vec<console::Arg>>,
    pub width: f32,
    console_scroll: UniformListScrollHandle,
    network_scroll: UniformListScrollHandle,
    elements_scroll: UniformListScrollHandle,
    /// The tree has the keyboard: the arrows move in it.
    tree_focus: gpui::FocusHandle,
    tree: elements::Tree,
    sources: sources::Sources,
    perf: performance::Perf,
    app: application::AppData,
    security: security::SecurityData,
    audit: audit::Audit,
    /// The device view, the page's appearance and its outlines.
    pub device: Option<DeviceView>,
    /// The fields to write a size of one's own: open, its name, width and
    /// height, told it is a phone, written wrong.
    device_form: bool,
    device_name: Entity<InputState>,
    device_width: Entity<InputState>,
    device_height: Entity<InputState>,
    device_mobile: bool,
    device_error: bool,
    page_scheme: Option<bool>,
    outlines: bool,
    /// The page drawn for print, the preferences emulated, the sight shown.
    media_print: bool,
    emulated: Vec<&'static str>,
    vision: &'static str,
    /// The page's colors turned around; which preferences it has styles for.
    inverted: bool,
    render_check: Option<Value>,
    /// A new page: what the tools draw on it is set again.
    reapply: bool,
    _subscriptions: Vec<Subscription>,
}

/// What a batch from the page asks of the tools beyond keeping it.
enum Signal {
    Nothing,
    /// The page's tree is whole: the elements can be read again.
    Ready,
    /// An element chosen with the picker, or none (Esc).
    Picked(Option<Vec<usize>>),
    /// The page could not read a source: Sail reads it.
    Fetch(String, String),
    /// The page could not read a response again: Sail reads it.
    FetchBody(String),
    /// The console's copy(): this text on the clipboard.
    Copy(String),
    /// The page's tree changed under these places.
    Dom(Vec<Vec<usize>>),
}

fn now() -> String {
    let time = crate::clock::now();
    format!("{:02}:{:02}:{:02}", time.hour, time.minute, time.second)
}

impl Devtools {
    fn console_rows(&self) -> Vec<usize> {
        // The lines of a folded group stay away, down to its end.
        let mut folded: Option<u32> = None;
        self.lines
            .iter()
            .enumerate()
            .filter(|(_, line)| {
                if let Some(depth) = folded {
                    if line.depth > depth && line.level != Level::Page {
                        return false;
                    }
                    folded = None;
                }
                if line.group && line.collapsed {
                    folded = Some(line.depth);
                }
                true
            })
            .filter(|(_, line)| self.console_query.is_empty() || line.text.to_lowercase().contains(&self.console_query))
            .filter(|(_, line)| match self.level {
                None => true,
                Some(Level::Log) => matches!(line.level, Level::Log | Level::Info | Level::Debug),
                Some(level) => line.level == level,
            })
            .map(|(index, _)| index)
            .collect()
    }

    fn push_line(&mut self, line: Line) {
        if let Some(last) = self.lines.last_mut()
            && !matches!(line.level, Level::Input | Level::Result | Level::Page)
            && last.level == line.level
            && last.text == line.text
            && last.source == line.source
        {
            last.repeat += 1;
            last.at = line.at;
            return;
        }
        if self.lines.len() >= MOST_LINES {
            self.lines.remove(0);
            self.selected_line = self.selected_line.and_then(|selected| selected.checked_sub(1));
        }
        self.lines.push(line);
        if self.level.is_none() {
            self.console_scroll.scroll_to_item(self.lines.len() - 1, ScrollStrategy::Bottom);
        }
    }

    fn push_request(&mut self, request: Request) {
        if self.requests.len() >= MOST_REQUESTS {
            self.requests.remove(0);
            self.selected_request = self.selected_request.and_then(|selected| selected.checked_sub(1));
        }
        self.requests.push(request);
    }

    /// A batch from the page: console lines and requests.
    fn take(&mut self, batch: &str) -> Signal {
        let mut signal = Signal::Nothing;
        let Ok(items) = serde_json::from_str::<Vec<Value>>(batch) else { return signal };
        let text = |item: &Value, key: &str| item.get(key).and_then(Value::as_str).unwrap_or_default().to_string();
        let number = |item: &Value, key: &str| item.get(key).and_then(Value::as_f64).unwrap_or_default();
        for item in items {
            match item.get("k").and_then(Value::as_str) {
                Some("ready") => signal = Signal::Ready,
                Some("source") => {
                    if let Some(url) = self.sources.take(text(&item, "key"), text(&item, "text"), text(&item, "error")) {
                        signal = Signal::Fetch(text(&item, "key"), url);
                    }
                }
                Some("fps") => {
                    self.perf.fps = Some((number(&item, "fps") as u64, number(&item, "worst") as u64));
                    self.perf.measuring = false;
                }
                Some("app") => {
                    if let Some(data) = item.get("data") {
                        self.app.take(data);
                    }
                }
                Some("pick") => {
                    signal = Signal::Picked(item.get("path").and_then(Value::as_array).map(|path| {
                        path.iter().filter_map(Value::as_u64).map(|index| index as usize).collect()
                    }));
                }
                Some("page") => {
                    // A new page: its requests and its tree start again.
                    // The first word from a page the tools just met is not
                    // one: what was read of it stays.
                    let url = text(&item, "url");
                    let first = self.page_url.is_empty();
                    if self.origin_ms == 0. || !self.native {
                        self.origin_ms = number(&item, "origin");
                    }
                    self.site = sail_core::sites::site_of(&url).unwrap_or_default();
                    self.page_url = url;
                    if first {
                        continue;
                    }
                    // WebKit's network side starts the list itself, when the
                    // page's own request leaves.
                    if !self.native && !self.preserve {
                        self.requests.clear();
                        self.selected_request = None;
                        self.response_view = None;
                    }
                    self.tree.clear();
                    self.reapply = true;
                    // The page's objects went with it: the values of the
                    // messages before no longer open.
                    for line in &mut self.lines {
                        for arg in &mut line.args {
                            arg.id = None;
                            arg.path = None;
                        }
                    }
                    self.console_open.clear();
                    self.console_props.clear();
                    if !self.lines.is_empty() {
                        self.push_line(Line { level: Level::Page, text: text(&item, "url"), at: now(), repeat: 1, ..Default::default() });
                    }
                }
                Some("console") => {
                    let flag = |key: &str| item.get(key).and_then(Value::as_bool).unwrap_or_default();
                    let line = Line {
                        level: Level::from(&text(&item, "level")),
                        text: text(&item, "text"),
                        source: text(&item, "src"),
                        at: now(),
                        repeat: 1,
                        args: item.get("args").and_then(Value::as_array).map(|args| args.iter().map(console::Arg::from).collect()).unwrap_or_default(),
                        depth: number(&item, "depth") as u32,
                        group: flag("group"),
                        collapsed: flag("collapsed"),
                        table: item.get("table").and_then(console::Table::from),
                    };
                    // Code run from the console that throws is told twice:
                    // as its outcome, and by the page's error event.
                    let told = self.lines.iter().rev().take(3).any(|before| before.level == Level::Error && before.text == line.text);
                    if !(line.level == Level::Error && told) {
                        self.push_line(line);
                    }
                }
                Some("console-clear") => {
                    self.lines.clear();
                    self.selected_line = None;
                    self.console_open.clear();
                    self.console_props.clear();
                    self.push_line(Line { level: Level::Info, text: "La pagina ha cancellato la console.".into(), at: now(), repeat: 1, ..Default::default() });
                }
                Some("copy") => signal = Signal::Copy(text(&item, "text")),
                Some("idb") => self.app.take_stores(&item),
                Some("idb-records") => self.app.take_records(&item),
                Some("cache") => self.app.take_entries(&item),
                Some("dom") => {
                    let paths: Vec<Vec<usize>> = item.get("paths").cloned().and_then(|paths| serde_json::from_value(paths).ok()).unwrap_or_default();
                    signal = Signal::Dom(paths);
                }
                Some("net") => self.page_timing(&item),
                Some("req") => self.page_request(&item),
                Some("ws") => self.socket(&item),
                Some("body") => {
                    if let Some(url) = self.body_arrived(&item) {
                        signal = Signal::FetchBody(url);
                    }
                }
                Some("navtiming") => {
                    self.dcl = Some(number(&item, "dcl")).filter(|time| *time > 0.);
                    self.load = Some(number(&item, "load")).filter(|time| *time > 0.);
                }
                _ => {}
            }
        }
        signal
    }
}

impl Browser {
    /// ⌥⌘I: Sail's developer tools at the right of the page, or away.
    pub(super) fn toggle_devtools(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // The page keeps no light, nor the picker, after the tools.
        self.unmark_page();
        if let Some(tools) = self.devtools.take() {
            self.reset_rendering(&tools);
            self.console_history = tools.history.clone();
            if let Some(web) = self.tab(tools.tab).and_then(|tab| tab.web.clone()) {
                web.set_devtools(false);
            }
            cx.notify();
            return;
        }
        // With no tab yet the tools wait for the first one.
        let tab = self.active.unwrap_or_default();
        let input = cx.new(|cx| InputState::new(window, cx).placeholder("Scrivi codice JavaScript e premi Invio"));
        let mut subscriptions = vec![cx.subscribe_in(&input, window, |this, input, event: &InputEvent, window, cx| {
            if let InputEvent::PressEnter { .. } = event {
                let code = input.read(cx).value().to_string();
                if !code.trim().is_empty() {
                    input.update(cx, |input, cx| input.set_value("", window, cx));
                    this.run_console(code, cx);
                }
            }
        })];
        let field = |placeholder: &'static str, window: &mut Window, cx: &mut Context<Self>| {
            cx.new(|cx| InputState::new(window, cx).placeholder(placeholder))
        };
        let console_search = field("Filtra i messaggi", window, cx);
        let network_search = field("Filtra per indirizzo", window, cx);
        let sources_search = field("Filtra i file", window, cx);
        let code_search = field("Cerca nel file", window, cx);
        let dom_search = field("Cerca: testo, selettore o XPath", window, cx);
        let dom_edit = field("Scrivi e premi Invio", window, cx);
        let computed_search = field("Filtra le proprietà", window, cx);
        let html_edit = cx.new(|cx| TextareaState::new(window, cx));
        let app_edit = field("chiave=valore", window, cx);
        let device_name = field("Nome della misura", window, cx);
        let device_width = field("Larghezza", window, cx);
        let device_height = field("Altezza", window, cx);
        for device_field in [&device_name, &device_width, &device_height] {
            subscriptions.push(cx.subscribe_in(device_field, window, |this, _, event: &InputEvent, _, cx| {
                if let InputEvent::PressEnter { .. } = event {
                    this.use_device_form(false, cx);
                }
            }));
        }
        subscriptions.push(cx.subscribe_in(&app_edit, window, |this, _, event: &InputEvent, _, cx| {
            if let InputEvent::PressEnter { .. } = event {
                this.apply_app_edit(cx);
            }
        }));
        // Enter finds (⇧ back); Enter writes in the page.
        subscriptions.push(cx.subscribe_in(&dom_search, window, |this, _, event: &InputEvent, _, cx| {
            if let InputEvent::PressEnter { shift, .. } = event {
                this.search_dom(*shift, cx);
            }
        }));
        subscriptions.push(cx.subscribe_in(&dom_edit, window, |this, _, event: &InputEvent, _, cx| {
            if let InputEvent::PressEnter { .. } = event {
                this.apply_edit(cx);
            }
        }));
        subscriptions.push(cx.subscribe_in(&computed_search, window, |_, _, event: &InputEvent, _, cx| {
            if let InputEvent::Change = event {
                cx.notify();
            }
        }));
        // Typing filters at once.
        for (search, console) in [(&console_search, true), (&network_search, false)] {
            subscriptions.push(cx.subscribe_in(search, window, move |this, input, event: &InputEvent, _, cx| {
                if let InputEvent::Change = event {
                    let query = input.read(cx).value().to_lowercase();
                    if let Some(tools) = &mut this.devtools {
                        if console {
                            tools.console_query = query;
                        } else {
                            tools.network_query = query;
                        }
                    }
                    cx.notify();
                }
            }));
        }
        for search in [&sources_search, &code_search] {
            subscriptions.push(cx.subscribe_in(search, window, |_, _, event: &InputEvent, _, cx| {
                if let InputEvent::Change = event {
                    cx.notify();
                }
            }));
        }
        let width = cx.global::<crate::settings::Settings>().devtools_width.unwrap_or(WIDTH);
        self.devtools = Some(Devtools {
            tab,
            pane: Pane::Elements,
            shown_pane: Pane::Elements,
            lines: Vec::new(),
            requests: Vec::new(),
            level: None,
            kind: None,
            only_blocked: false,
            selected_line: None,
            selected_request: None,
            input,
            console_search,
            network_search,
            sources_search,
            code_search,
            dom_search,
            dom_edit,
            html_edit,
            computed_search,
            app_edit,
            console_query: String::new(),
            network_query: String::new(),
            page_url: String::new(),
            detail_tab: network::DetailTab::default(),
            sort: None,
            third_party: false,
            preserve: false,
            native: false,
            origin_ms: 0.,
            site: String::new(),
            dcl: None,
            load: None,
            response_view: None,
            pretty_response: true,
            json_open: Default::default(),
            history: self.console_history.clone(),
            history_at: None,
            console_open: HashSet::new(),
            console_props: HashMap::new(),
            width,
            console_scroll: UniformListScrollHandle::new(),
            network_scroll: UniformListScrollHandle::new(),
            elements_scroll: UniformListScrollHandle::new(),
            tree_focus: cx.focus_handle(),
            tree: elements::Tree::default(),
            sources: sources::Sources::default(),
            perf: performance::Perf::default(),
            app: application::AppData::default(),
            security: security::SecurityData::default(),
            audit: audit::Audit::default(),
            device: None,
            device_form: false,
            device_name,
            device_width,
            device_height,
            device_mobile: false,
            device_error: false,
            page_scheme: None,
            outlines: false,
            media_print: false,
            emulated: Vec::new(),
            vision: "",
            inverted: false,
            render_check: None,
            reapply: false,
            _subscriptions: subscriptions,
        });
        self.sync_devtools(cx);
        cx.notify();
    }

    /// The tools follow the tab in view, and listen again to a tab that
    /// woke up.
    pub(super) fn sync_devtools(&mut self, cx: &mut Context<Self>) {
        // Another pane, whatever the way: nothing lit in the page, the
        // picker off.
        if let Some(tools) = &mut self.devtools
            && tools.shown_pane != tools.pane
        {
            tools.shown_pane = tools.pane;
            self.unmark_page();
        }
        let Some(active) = self.active else { return };
        let Some(tools) = &self.devtools else { return };
        if tools.tab != active {
            let old = tools.tab;
            self.unmark_page();
            if let Some(web) = self.tab(old).and_then(|tab| tab.web.clone()) {
                web.set_devtools(false);
            }
            if let Some(tools) = &mut self.devtools {
                tools.tab = active;
                tools.lines.clear();
                tools.requests.clear();
                tools.selected_line = None;
                tools.selected_request = None;
                tools.console_open.clear();
                tools.console_props.clear();
                tools.tree.clear();
                tools.page_url.clear();
                tools.sources = sources::Sources::default();
                tools.perf = performance::Perf::default();
                tools.app = application::AppData::default();
                tools.security = security::SecurityData::default();
                tools.audit = audit::Audit::default();
            }
            self.load_pane(cx);
        }
        if let Some(web) = self.tab(active).and_then(|tab| tab.web.clone())
            && !web.devtools()
        {
            web.set_devtools(true);
        }
    }

    /// A batch of the page in the tools, if they listen to its tab.
    pub(super) fn devtools_batch(&mut self, tab: TabId, batch: &str, cx: &mut Context<Self>) {
        let Some(tools) = self.devtools.as_mut().filter(|tools| tools.tab == tab) else { return };
        let signal = tools.take(batch);
        if std::mem::take(&mut tools.reapply) {
            self.apply_page_rendering();
            if self.devtools.as_ref().is_some_and(Self::rendering_changed) {
                self.check_rendering(cx);
            }
        }
        let Some(tools) = self.devtools.as_mut() else { return };
        match signal {
            Signal::Nothing => {}
            Signal::Ready => {
                // A tree already there or on its way (an inspected element
                // is being opened) stays.
                if tools.pane == Pane::Elements && tools.tree.is_empty() && !tools.tree.loading {
                    self.load_tree(cx);
                }
            }
            Signal::Picked(path) => self.reveal_node(path, cx),
            Signal::Fetch(key, url) => self.fetch_source(key, url, cx),
            Signal::FetchBody(url) => self.fetch_body_natively(url, cx),
            Signal::Copy(text) => cx.write_to_clipboard(ClipboardItem::new_string(text)),
            Signal::Dom(paths) => self.dom_changed(paths, cx),
        }
        cx.notify();
    }

    /// A request the adblock stopped, in the network list.
    pub(super) fn devtools_blocked(&mut self, tab: TabId, url: &str, cx: &mut Context<Self>) {
        if let Some(tools) = self.devtools.as_mut().filter(|tools| tools.tab == tab) {
            let mut request = Request::new(url, Kind::of("", url));
            request.blocked = true;
            tools.push_request(request);
            cx.notify();
        }
    }

    /// For trials without the mouse: `console`, `network`, `storage`, or
    /// code to run in the console.
    pub(super) fn devtools_debug(&mut self, argument: &str, window: &mut Window, cx: &mut Context<Self>) {
        let pane = match argument {
            "elements" | "" => Some(Pane::Elements),
            "console" => Some(Pane::Console),
            "network" => Some(Pane::Network),
            "sources" => Some(Pane::Sources),
            "performance" => Some(Pane::Performance),
            "application" | "storage" => Some(Pane::Application),
            "security" => Some(Pane::Security),
            "audit" => Some(Pane::Audit),
            _ => None,
        };
        match pane {
            Some(pane) => self.show_pane(pane, cx),
            None if argument == "pick" => self.toggle_picker(cx),
            None if argument == "close" => self.toggle_devtools(window, cx),
            // The network: the request with this word in its address, and a
            // tab of it.
            None if argument.starts_with("request ") => {
                let word = argument["request ".len()..].trim().to_string();
                if let Some(tools) = &mut self.devtools {
                    tools.pane = Pane::Network;
                    tools.selected_request = tools.requests.iter().rposition(|request| request.url.contains(&word));
                    tools.response_view = None;
                }
            }
            None if argument.starts_with("tab ") => {
                use network::DetailTab;
                let tab = match argument["tab ".len()..].trim() {
                    "payload" => DetailTab::Payload,
                    "preview" => DetailTab::Preview,
                    "response" => DetailTab::Response,
                    "timing" => DetailTab::Timing,
                    "cookies" => DetailTab::Cookies,
                    "messages" => DetailTab::Messages,
                    _ => DetailTab::Headers,
                };
                if let Some(tools) = &mut self.devtools {
                    tools.detail_tab = tab;
                }
            }
            // The elements' tree moved sideways by this many points.
            None if argument.starts_with("scroll-x ") => {
                let x: f32 = argument["scroll-x ".len()..].trim().parse().unwrap_or(0.);
                if let Some(tools) = &self.devtools {
                    let handle = tools.elements_scroll.0.borrow().base_handle.clone();
                    let offset = handle.offset();
                    handle.set_offset(gpui::point(px(-x), offset.y));
                }
            }
            // The console: a message chosen, by its number; a file at a line.
            None if argument.starts_with("line ") => {
                let number: usize = argument["line ".len()..].trim().parse().unwrap_or(0);
                if let Some(tools) = &mut self.devtools {
                    tools.pane = Pane::Console;
                    tools.selected_line = Some(number).filter(|number| *number < tools.lines.len());
                }
            }
            None if argument.starts_with("goto ") => {
                if let Some((url, line)) = console::source_place(argument["goto ".len()..].trim()) {
                    self.open_source_at(url, line, cx);
                }
            }
            // The elements: a tab of the chosen one, words to find, an
            // entry of its menu.
            None if argument.starts_with("dom-tab ") => {
                if let Some(tab) = elements::DetailTab::named(argument["dom-tab ".len()..].trim()) {
                    if let Some(tools) = &mut self.devtools {
                        tools.pane = Pane::Elements;
                        tools.tree.set_tab(tab);
                    }
                    self.load_detail_tab(cx);
                }
            }
            None if argument.starts_with("dom-search ") => {
                let words = argument["dom-search ".len()..].trim().to_string();
                if let Some(tools) = &self.devtools {
                    let field = tools.dom_search.clone();
                    field.update(cx, |field, cx| field.set_value(words, window, cx));
                }
                self.search_dom(false, cx);
            }
            None if argument.starts_with("dom-action ") => {
                let action = crate::browser::DomAction(argument["dom-action ".len()..].trim().to_string());
                self.on_dom_action(&action, window, cx);
            }
            // What is written in the field open below, and Enter; the first
            // declaration of this name in the styles, off or on.
            None if argument.starts_with("dom-write ") => {
                let text = argument["dom-write ".len()..].to_string();
                if let Some(tools) = &self.devtools {
                    if tools.tree.is_editing_html() {
                        let field = tools.html_edit.clone();
                        field.update(cx, |field, cx| field.set_value(text, window, cx));
                    } else {
                        let field = tools.dom_edit.clone();
                        field.update(cx, |field, cx| field.set_value(text, window, cx));
                    }
                }
                self.apply_edit(cx);
            }
            None if argument.starts_with("dom-toggle ") => {
                let name = argument["dom-toggle ".len()..].trim().to_string();
                self.toggle_first_decl(&name, cx);
            }
            // The application: a section, a database or cache opened, a store.
            None if argument.starts_with("app ") => {
                if let Some(section) = application::Section::named(argument["app ".len()..].trim()) {
                    if let Some(tools) = &mut self.devtools {
                        tools.pane = Pane::Application;
                    }
                    self.load_app(cx);
                    self.show_app_section(section, cx);
                }
            }
            None if argument.starts_with("app-open ") => self.open_app_item(argument["app-open ".len()..].trim().to_string(), cx),
            None if argument.starts_with("app-store ") => self.open_store(argument["app-store ".len()..].trim().to_string(), cx),
            // The sources: words searched in every file.
            None if argument.starts_with("sources-search ") => {
                let words = argument["sources-search ".len()..].trim().to_string();
                if let Some(tools) = &self.devtools {
                    let field = tools.code_search.clone();
                    field.update(cx, |field, cx| field.set_value(words, window, cx));
                }
                if let Some(tools) = &mut self.devtools {
                    tools.pane = Pane::Sources;
                }
                self.load_sources(cx);
                self.toggle_everywhere(cx);
            }
            None if argument.starts_with("render ") => {
                let what = crate::browser::Render(argument["render ".len()..].trim().to_string());
                self.on_render(&what, window, cx);
            }
            None if argument == "device" => self.toggle_device(cx),
            // A device of the list, by its number.
            None if argument.starts_with("device ") => {
                if let Ok(index) = argument["device ".len()..].trim().parse::<usize>() {
                    self.choose_preset(index, cx);
                }
            }
            // A size of one's own, saved: `device-own <width> <height> <name>`.
            None if argument.starts_with("device-own ") => {
                let mut words = argument["device-own ".len()..].split_whitespace();
                let (wide, high) = (words.next().unwrap_or_default().to_string(), words.next().unwrap_or_default().to_string());
                let name = words.collect::<Vec<_>>().join(" ");
                if let Some(tools) = &self.devtools {
                    let (name_field, wide_field, high_field) = (tools.device_name.clone(), tools.device_width.clone(), tools.device_height.clone());
                    name_field.update(cx, |field, cx| field.set_value(name, window, cx));
                    wide_field.update(cx, |field, cx| field.set_value(wide, window, cx));
                    high_field.update(cx, |field, cx| field.set_value(high, window, cx));
                }
                self.use_device_form(true, cx);
            }
            // The page's appearance: `dark`, `light` or `sail`.
            None if argument.starts_with("scheme ") => {
                let scheme = match argument["scheme ".len()..].trim() {
                    "dark" => Some(true),
                    "light" => Some(false),
                    _ => None,
                };
                self.on_set_page_scheme(&crate::browser::SetPageScheme(scheme), window, cx);
            }
            None if argument == "fps" => {
                let _ = self.page_call("__sailFps()".into());
            }
            None => self.run_console(argument.to_string(), cx),
        }
        cx.notify();
    }

    /// Runs one of the tools' calls in the page and gives back what it
    /// returned.
    pub(super) fn page_call(&self, script: String) -> Option<futures::channel::oneshot::Receiver<Result<String, String>>> {
        let tools = self.devtools.as_ref()?;
        let web = self.tab(tools.tab)?.web.clone()?;
        let (sender, receiver) = futures::channel::oneshot::channel();
        web.devtools_eval(&script, move |outcome| {
            let _ = sender.send(outcome);
        });
        Some(receiver)
    }

    /// Another pane in view (what the elements lit goes with the old one,
    /// in `sync_devtools`).
    fn show_pane(&mut self, pane: Pane, cx: &mut Context<Self>) {
        if let Some(tools) = &mut self.devtools {
            tools.pane = pane;
        }
        self.load_pane(cx);
        cx.notify();
    }

    /// What the pane in view needs, read when it is first shown.
    fn load_pane(&mut self, cx: &mut Context<Self>) {
        let Some(tools) = &self.devtools else { return };
        match tools.pane {
            Pane::Elements => self.show_elements(cx),
            Pane::Sources => self.load_sources(cx),
            Pane::Performance => self.load_perf(cx),
            Pane::Application => self.load_app(cx),
            Pane::Security => self.load_security(cx),
            Pane::Audit if !tools.audit.ran => self.load_audit(cx),
            _ => {}
        }
    }

    // MARK: Drawing

    pub(super) fn render_devtools(&mut self, cx: &mut Context<Self>) -> Option<AnyElement> {
        self.sync_devtools(cx);
        let tools = self.devtools.as_ref()?;
        let pane = tools.pane;
        let width = tools.width;
        let device_on = tools.device.is_some();
        let rendering_on = Self::rendering_changed(tools);
        let errors = tools.lines.iter().filter(|line| line.level == Level::Error).count();
        let warnings = tools.lines.iter().filter(|line| line.level == Level::Warn).count();
        let (sources_search, code_search) = (tools.sources_search.clone(), tools.code_search.clone());
        // The panes as icons; the one in view says its name.
        let tabs = Pane::ALL.map(|id| {
            let chosen = pane == id;
            div()
                .id(SharedString::from(format!("devtools-pane-{}", id.label())))
                .h(px(28.))
                .flex_none()
                .px(px(if chosen { 10. } else { 7. }))
                .flex()
                .items_center()
                .gap(px(6.))
                .rounded(px(8.))
                .cursor_pointer()
                .when(chosen, |tab| tab.bg(style::accent().opacity(0.18)))
                .when(!chosen, |tab| tab.hover(|tab| tab.bg(style::veil(0.07))))
                .tooltip(tip(id.label()))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.show_pane(id, cx);
                }))
                .child(sized_icon(id.icon(), if chosen { style::accent() } else { style::muted() }, 14.))
                .when(chosen, |tab| tab.child(div().text_size(px(12.5)).font_weight(gpui::FontWeight::MEDIUM).child(id.label())))
                .when(id == Pane::Console && errors > 0, |tab| tab.child(badge(errors, style::danger())))
                .when(id == Pane::Console && warnings > 0 && chosen, |tab| {
                    tab.child(badge(warnings, hsla(40. / 360., 0.85, 0.60, 1.)))
                })
        });
        let strip = self.render_rendering_strip(cx);
        let body = match pane {
            Pane::Elements => self.render_elements(cx),
            Pane::Console => self.render_console(cx),
            Pane::Network => self.render_network(cx),
            Pane::Sources => self.render_sources(sources_search, code_search, cx),
            Pane::Performance => self.render_performance(cx),
            Pane::Application => self.render_application(cx),
            Pane::Security => self.render_security(cx),
            Pane::Audit => self.render_audit(cx),
        };
        Some(
            div()
                .id("devtools")
                .relative()
                .w(px(width))
                .h_full()
                .flex_none()
                .flex()
                .flex_col()
                .border_l_1()
                .border_color(style::veil(0.09))
                .bg(style::color(style::DESK_BOTTOM))
                .text_color(style::text())
                // A press in the tools takes the keyboard from the page, as
                // in Chrome: ⌘C then copies the text selected here
                // (`selectable.rs`) and not the page's.
                // No press is stopped in here: the window's text selection
                // hears it last, after every element, and a press stopped
                // on the way never starts one.
                .capture_any_mouse_down(cx.listener(|this, _, _, _| platform::focus_host(this.host)))
                .child(
                    div()
                        .h(px(44.))
                        .flex_none()
                        .flex()
                        .items_center()
                        .gap(px(2.))
                        .pl(px(10.))
                        .pr(px(6.))
                        .border_b_1()
                        .border_color(style::veil(0.07))
                        .child(
                            div()
                                .id("devtools-panes")
                                .flex_1()
                                .min_w_0()
                                .flex()
                                .items_center()
                                .gap(px(1.))
                                .overflow_x_scroll()
                                .children(tabs),
                        )
                        .child(div().w(px(1.)).h(px(18.)).mx(px(4.)).bg(style::veil(0.10)))
                        .child(
                            tool_button("devtools-device", "icons/smartphone.svg")
                                .when(device_on, |button| button.bg(style::accent().opacity(0.18)))
                                .tooltip(tip("Vista dispositivo"))
                                .on_click(cx.listener(|this, _, _, cx| this.toggle_device(cx))),
                        )
                        .child(
                            tool_button("devtools-render", "icons/palette.svg")
                                .when(rendering_on, |button| button.bg(style::accent().opacity(0.18)))
                                .tooltip(tip("Resa della pagina"))
                                .on_mouse_down(
                                    MouseButton::Left,
                                    cx.listener(|this, event: &gpui::MouseDownEvent, window, cx| {
                                        cx.stop_propagation();
                                        this.show_render_menu(event.position, window, cx);
                                    }),
                                ),
                        )
                        .child(
                            tool_button("devtools-close", "icons/x.svg")
                                .tooltip(tip("Chiudi   ⌥⌘I"))
                                .on_click(cx.listener(|this, _, window, cx| this.toggle_devtools(window, cx))),
                        ),
                )
                .children(strip)
                .child(body)
                // The left edge: dragged, the tools get wider or narrower.
                .child(
                    div()
                        .id("devtools-edge")
                        .absolute()
                        .top_0()
                        .bottom_0()
                        .left(px(-3.))
                        .w(px(6.))
                        .cursor_col_resize()
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|this, _, _, cx| {
                                cx.stop_propagation();
                                this.devtools_resizing = true;
                                cx.notify();
                            }),
                        ),
                )
                .into_any_element(),
        )
    }

    /// The edge dragged to `x`, in a window `width` wide.
    pub(in crate::browser) fn drag_devtools_edge(&mut self, x: f32, width: f32, cx: &mut Context<Self>) {
        if let Some(tools) = &mut self.devtools {
            tools.width = (width - x - crate::style::GAP).clamp(NARROWEST, (width - 420.).max(NARROWEST));
            cx.notify();
        }
    }

    /// The drag ended: the width is kept for next time.
    pub(in crate::browser) fn end_devtools_drag(&mut self, cx: &mut Context<Self>) {
        self.devtools_resizing = false;
        if let Some(width) = self.devtools.as_ref().map(|tools| tools.width) {
            crate::settings::update(cx, |settings| settings.devtools_width = Some(width));
        }
    }

    fn render_console(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let tools = self.devtools.as_ref().expect("open");
        let rows = tools.console_rows();
        let level = tools.level;
        let filters = [(None, "Tutto"), (Some(Level::Error), "Errori"), (Some(Level::Warn), "Avvisi"), (Some(Level::Log), "Log")]
            .map(|(choice, label)| {
                chip(SharedString::from(format!("level-{label}")), label, level == choice).on_click(cx.listener(
                    move |this, _, _, cx| {
                        if let Some(tools) = &mut this.devtools {
                            tools.level = choice;
                        }
                        cx.notify();
                    },
                ))
            });
        let detail = tools.selected_line.and_then(|index| tools.lines.get(index)).cloned();
        let count = rows.len();
        let scroll = tools.console_scroll.clone();
        let input = tools.input.clone();
        div()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .child(search_bar(
                &tools.console_search,
                "Filtra i messaggi",
                clear_button("console-clear", cx.listener(|this, _, _, cx| {
                    if let Some(tools) = &mut this.devtools {
                        tools.lines.clear();
                        tools.selected_line = None;
                    }
                    cx.notify();
                })),
            ))
            .child(toolbar(filters.into_iter().map(IntoElement::into_any_element).collect(), format!("{} messaggi", tools.lines.len())))
            .child(if count == 0 {
                empty("Nessun messaggio. I console.log della pagina e i suoi errori arrivano qui da quando gli strumenti sono aperti.")
            } else {
                uniform_list(
                    "devtools-console",
                    count,
                    cx.processor(move |this: &mut Browser, range: Range<usize>, _, cx| {
                        let Some(tools) = &this.devtools else { return Vec::new() };
                        let rows = tools.console_rows();
                        range
                            .filter_map(|position| rows.get(position).copied())
                            .filter_map(|index| tools.lines.get(index).map(|line| (index, line.clone())))
                            .map(|(index, line)| console_row(index, &line, tools.selected_line == Some(index), cx))
                            .collect::<Vec<_>>()
                    }),
                )
                .track_scroll(&scroll)
                .flex_1()
                .min_h_0()
                .into_any_element()
            })
            .children(detail.map(|line| {
                let copied = line.text.clone();
                let values = self.render_values(&line, cx);
                // A value given back is its tree alone.
                let tree_alone = line.level == Level::Result && !values.is_empty();
                let tall = !values.is_empty();
                let mut lines = Vec::new();
                if !tree_alone {
                    lines.push(
                        div()
                            .font_family(MONO)
                            .text_size(px(11.5))
                            // The whole message, to select and copy a piece.
                            .child(crate::selectable::Selectable::new("console-message", line.text.chars().take(6000).collect::<String>()))
                            .into_any_element(),
                    );
                }
                lines.extend(values);
                lines.push(
                    div()
                        .flex()
                        .gap(px(8.))
                        .text_size(px(11.))
                        .text_color(style::faint_text())
                        .child(SharedString::from(line.at.clone()))
                        .child(source_link("detail-source", &line.source, cx))
                        .into_any_element(),
                );
                details_with(
                    lines,
                    vec![action_link("copy-line", "Copia", move |_, _, cx| {
                        cx.write_to_clipboard(ClipboardItem::new_string(copied.clone()));
                    })],
                    if tall { 340. } else { 220. },
                )
            }))
            .child(
                div()
                    .h(px(38.))
                    .flex_none()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .px(px(10.))
                    .border_t_1()
                    .border_color(style::veil(0.07))
                    .bg(style::veil(0.03))
                    // The arrows go back and forth in what was typed.
                    .capture_action(cx.listener(|this, _: &gpui_component::input::MoveUp, window, cx| {
                        this.console_history(true, window, cx);
                        cx.stop_propagation();
                    }))
                    .capture_action(cx.listener(|this, _: &gpui_component::input::MoveDown, window, cx| {
                        this.console_history(false, window, cx);
                        cx.stop_propagation();
                    }))
                    .child(sized_icon("icons/chevron-right.svg", style::accent(), 13.))
                    .child(
                        div()
                            .flex_1()
                            .font_family(MONO)
                            .text_size(px(12.))
                            .child(Input::new(&input).appearance(false).cleanable(false).with_size(field_size())),
                    ),
            )
            .into_any_element()
    }

    fn render_network(&mut self, cx: &mut Context<Self>) -> AnyElement {
        // A request chosen: it takes the whole pane.
        if let Some(index) = self.devtools.as_ref().and_then(|tools| tools.selected_request) {
            return self.render_request_detail(index, cx);
        }
        let tools = self.devtools.as_ref().expect("open");
        let rows = tools.network_rows();
        let kind = tools.kind;
        let only_blocked = tools.only_blocked;
        let filters: Vec<AnyElement> = Kind::FILTERS
            .iter()
            .map(|&(choice, label)| {
                chip(SharedString::from(format!("kind-{label}")), label, !only_blocked && kind == choice)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if let Some(tools) = &mut this.devtools {
                            tools.kind = choice;
                            tools.only_blocked = false;
                        }
                        cx.notify();
                    }))
                    .into_any_element()
            })
            .collect();
        let toggle = |id: &'static str, label: &'static str, on: bool, flip: fn(&mut Devtools)| {
            chip(id, label, on)
                .on_click(cx.listener(move |this, _, _, cx| {
                    if let Some(tools) = &mut this.devtools {
                        flip(tools);
                    }
                    cx.notify();
                }))
                .into_any_element()
        };
        let options = vec![
            toggle("net-blocked", "Bloccate", only_blocked, |tools| {
                tools.only_blocked = !tools.only_blocked;
                tools.kind = None;
            }),
            toggle("net-third", "Terze parti", tools.third_party, |tools| tools.third_party = !tools.third_party),
            toggle("net-preserve", "Conserva il registro", tools.preserve, |tools| tools.preserve = !tools.preserve),
            chip("net-har", "Esporta HAR", false).on_click(cx.listener(|this, _, _, _| this.export_har())).into_any_element(),
        ];
        let blocked = tools.requests.iter().filter(|request| request.blocked).count();
        let loaded: Vec<&Request> = tools.requests.iter().filter(|request| !request.blocked).collect();
        let transferred: u64 = loaded.iter().map(|request| request.size).sum();
        let resources: u64 = loaded.iter().map(|request| request.body.max(request.size)).sum();
        let finished = loaded.iter().map(|request| request.start + request.duration).fold(0., f64::max);
        let mut summary = vec![
            format!("{} richieste", loaded.len()),
            format!("{} trasferiti", format_size(transferred)),
            format!("{} di risorse", format_size(resources)),
            format!("fine {}", seconds(finished)),
        ];
        if let Some(dcl) = tools.dcl {
            summary.push(format!("DOMContentLoaded {}", seconds(dcl)));
        }
        if let Some(load) = tools.load {
            summary.push(format!("caricamento {}", seconds(load)));
        }
        if blocked > 0 {
            summary.push(format!("{blocked} bloccate"));
        }
        let shown = format!("{} di {} mostrate", rows.len(), tools.requests.len());
        let sort = tools.sort;
        let count = rows.len();
        let scroll = tools.network_scroll.clone();
        let heading = |id: &'static str, label: &'static str, by: network::SortBy, width: Option<f32>| {
            let arrow = match sort {
                Some((current, descending)) if current == by => if descending { " ↓" } else { " ↑" },
                _ => "",
            };
            div()
                .id(id)
                .when_some(width, |cell, width| cell.w(px(width)).flex_none())
                .when(width.is_none(), |cell| cell.flex_1())
                .cursor_pointer()
                .hover(|cell| cell.text_color(style::text()))
                .on_click(cx.listener(move |this, _, _, cx| {
                    if let Some(tools) = &mut this.devtools {
                        tools.sort = match tools.sort {
                            Some((current, false)) if current == by => Some((by, true)),
                            Some((current, true)) if current == by => None,
                            _ => Some((by, false)),
                        };
                    }
                    cx.notify();
                }))
                .child(SharedString::from(format!("{label}{arrow}")))
        };
        div()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .child(search_bar(
                &tools.network_search,
                "Filtra per indirizzo",
                clear_button("network-clear", cx.listener(|this, _, _, cx| {
                    if let Some(tools) = &mut this.devtools {
                        tools.requests.clear();
                        tools.selected_request = None;
                        tools.response_view = None;
                    }
                    cx.notify();
                })),
            ))
            .child(
                div()
                    .flex_none()
                    .flex()
                    .flex_col()
                    .gap(px(4.))
                    .px(px(8.))
                    .py(px(6.))
                    .border_b_1()
                    .border_color(style::veil(0.06))
                    .child(div().flex().flex_wrap().gap(px(3.)).children(filters))
                    .child(div().flex().flex_wrap().gap(px(3.)).children(options)),
            )
            // The columns: a click sorts by one, again the other way.
            .child(
                div()
                    .h(px(24.))
                    .flex_none()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .px(px(10.))
                    .border_b_1()
                    .border_color(style::veil(0.06))
                    .bg(style::veil(0.03))
                    .text_size(px(10.5))
                    .text_color(style::faint_text())
                    .child(div().w(px(38.)).flex_none().child("Tipo"))
                    .child(heading("sort-name", "Nome", network::SortBy::Name, None))
                    .child(heading("sort-status", "Stato", network::SortBy::Status, Some(46.)))
                    .child(heading("sort-size", "Dimensione", network::SortBy::Size, Some(70.)))
                    .child(heading("sort-time", "Tempo", network::SortBy::Time, Some(56.))),
            )
            .child(if count == 0 {
                empty("Nessuna richiesta. Ricarica la pagina (⌘R) per vederle tutte dall'inizio, con le loro intestazioni.")
            } else {
                uniform_list(
                    "devtools-network",
                    count,
                    cx.processor(move |this: &mut Browser, range: Range<usize>, _, cx| {
                        let Some(tools) = &this.devtools else { return Vec::new() };
                        let rows = tools.network_rows();
                        let end = tools
                            .requests
                            .iter()
                            .filter(|request| !request.blocked)
                            .map(|request| request.start + request.duration)
                            .fold(1., f64::max);
                        range
                            .filter_map(|position| rows.get(position).copied())
                            .filter_map(|index| tools.requests.get(index).map(|request| (index, request.clone())))
                            .map(|(index, request)| network_row(index, &request, end, false, cx))
                            .collect::<Vec<_>>()
                    }),
                )
                .track_scroll(&scroll)
                .flex_1()
                .min_h_0()
                .into_any_element()
            })
            // What the page loaded, in all, as Chrome says it at the bottom.
            .child(
                div()
                    .flex_none()
                    .px(px(10.))
                    .py(px(6.))
                    .border_t_1()
                    .border_color(style::veil(0.07))
                    .bg(style::veil(0.03))
                    .flex()
                    .flex_col()
                    .gap(px(2.))
                    .text_size(px(10.5))
                    .text_color(style::muted())
                    .child(SharedString::from(summary.join(" · ")))
                    .child(div().text_color(style::faint_text()).child(SharedString::from(shown))),
            )
            .into_any_element()
    }
}

// MARK: Pieces

fn console_row(index: usize, line: &Line, selected: bool, cx: &mut Context<Browser>) -> AnyElement {
    let (mark, color, tint): (&str, Hsla, Option<Hsla>) = match line.level {
        Level::Error => ("✕", style::danger(), Some(hsla(355. / 360., 0.70, 0.50, 0.10))),
        Level::Warn => ("!", hsla(40. / 360., 0.85, 0.60, 1.), Some(hsla(40. / 360., 0.80, 0.50, 0.08))),
        Level::Info => ("i", style::accent(), None),
        Level::Debug => ("·", style::faint_text(), None),
        Level::Input => ("›", style::accent(), None),
        Level::Result => ("‹", style::muted(), None),
        Level::Page => ("↻", style::muted(), Some(style::veil(0.04))),
        Level::Log => ("", style::muted(), None),
    };
    let text = if line.level == Level::Page { format!("Pagina: {}", line.text) } else { line.text.replace('\n', " ⏎ ") };
    // A value alone (what code gave back) in its own color.
    let color_of_text = match (line.level, line.args.as_slice()) {
        (Level::Error | Level::Warn, _) => color,
        (Level::Result, [arg]) => arg.color(),
        _ => style::text(),
    };
    let opens = line.table.is_some() || line.args.iter().any(|arg| arg.id.is_some() && arg.kind != "function");
    let group = line.group;
    div()
        .id(("console-line", index))
        .w_full()
        .h(px(ROW))
        .flex()
        .items_center()
        .gap(px(8.))
        .pr(px(10.))
        .pl(px(10. + line.depth.min(12) as f32 * 14.))
        .border_b_1()
        .border_color(style::veil(0.04))
        .when_some(tint, |row, tint| row.bg(tint))
        .when(selected, |row| row.bg(style::veil(0.10)))
        .hover(|row| row.bg(style::veil(0.06)))
        .cursor_pointer()
        .on_click(cx.listener(move |this, _, _, cx| {
            if let Some(tools) = &mut this.devtools {
                // A group's line folds it; the others show in full below.
                if group {
                    if let Some(line) = tools.lines.get_mut(index) {
                        line.collapsed = !line.collapsed;
                    }
                } else {
                    tools.selected_line = if tools.selected_line == Some(index) { None } else { Some(index) };
                }
            }
            cx.notify();
        }))
        .child(div().w(px(10.)).flex_none().text_size(px(11.)).font_weight(gpui::FontWeight::BOLD).text_color(color).child(mark))
        .when(group || opens, |row| {
            let open = if group { !line.collapsed } else { selected };
            row.child(sized_icon(if open { "icons/chevron-down.svg" } else { "icons/chevron-right.svg" }, style::faint_text(), 10.))
        })
        .when(line.repeat > 1, |row| {
            row.child(
                div()
                    .flex_none()
                    .min_w(px(18.))
                    .h(px(16.))
                    .px(px(5.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded_full()
                    .bg(style::veil(0.10))
                    .text_size(px(10.))
                    .text_color(style::muted())
                    .child(SharedString::from(line.repeat.to_string())),
            )
        })
        .child(
            div()
                .flex_1()
                .min_w_0()
                .overflow_hidden()
                .whitespace_nowrap()
                .text_ellipsis()
                .font_family(MONO)
                .text_size(px(11.5))
                .text_color(color_of_text)
                .when(group, |text| text.font_weight(gpui::FontWeight::SEMIBOLD))
                .child(SharedString::from(text.chars().take(400).collect::<String>())),
        )
        .when(!line.source.is_empty(), |row| row.child(source_link(("line-source", index), &line.source, cx)))
        .into_any_element()
}

/// Where a message came from, short; a click opens the file at its line.
fn source_link(id: impl Into<gpui::ElementId>, source: &str, cx: &mut Context<Browser>) -> AnyElement {
    let place = console::source_place(source);
    div()
        .id(id)
        .flex_none()
        .max_w(px(140.))
        .overflow_hidden()
        .whitespace_nowrap()
        .text_ellipsis()
        .text_size(px(10.5))
        .text_color(style::faint_text())
        .when_some(place, |link, (url, line)| {
            link.cursor_pointer().hover(|link| link.text_color(style::accent())).on_click(cx.listener(move |this, _, _, cx| {
                cx.stop_propagation();
                this.open_source_at(url.clone(), line, cx);
            }))
        })
        .child(SharedString::from(short_source(source)))
        .into_any_element()
}

fn network_row(index: usize, request: &Request, end: f64, selected: bool, cx: &mut Context<Browser>) -> AnyElement {
    let status: (String, Hsla) = if request.kind == Kind::Socket && request.status == 101 {
        ("101".into(), hsla(150. / 360., 0.55, 0.62, 1.))
    } else if request.blocked {
        ("bloccata".into(), style::danger())
    } else if request.failed || request.status >= 400 {
        (if request.status == 0 { "errore".into() } else { request.status.to_string() }, style::danger())
    } else if request.status >= 300 {
        (request.status.to_string(), style::accent())
    } else if request.status > 0 {
        (request.status.to_string(), hsla(150. / 360., 0.55, 0.62, 1.))
    } else {
        (String::new(), style::faint_text())
    };
    // Where it started and how long it took, on the page's whole time.
    let (left, span) = time_bar(request.start, request.duration, end);
    div()
        .id(("request", index))
        .w_full()
        .h(px(ROW))
        .flex()
        .items_center()
        .gap(px(8.))
        .px(px(10.))
        .border_b_1()
        .border_color(style::veil(0.04))
        .when(selected, |row| row.bg(style::veil(0.10)))
        .when(request.blocked, |row| row.opacity(0.7))
        .hover(|row| row.bg(style::veil(0.06)))
        .cursor_pointer()
        .on_click(cx.listener(move |this, _, _, cx| {
            if let Some(tools) = &mut this.devtools {
                tools.selected_request = Some(index);
                tools.response_view = None;
            }
            cx.notify();
        }))
        .child(
            div()
                .w(px(38.))
                .flex_none()
                .text_size(px(9.5))
                .font_weight(gpui::FontWeight::SEMIBOLD)
                .text_color(request.kind.color())
                .child(request.kind.label()),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .items_baseline()
                .gap(px(6.))
                .overflow_hidden()
                .when(!request.method.is_empty() && request.method != "GET", |name| {
                    name.child(small_badge(request.method.clone(), style::accent()))
                })
                .child(
                    div()
                        .flex_shrink_0()
                        .max_w(px(190.))
                        .overflow_hidden()
                        .whitespace_nowrap()
                        .text_ellipsis()
                        .text_size(px(12.))
                        .when(request.blocked, |name| name.line_through())
                        .when(request.failed || request.status >= 400, |name| name.text_color(style::danger()))
                        .child(SharedString::from(request.name.clone())),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .overflow_hidden()
                        .whitespace_nowrap()
                        .text_ellipsis()
                        .text_size(px(10.5))
                        .text_color(style::faint_text())
                        .child(SharedString::from(request.host.clone())),
                ),
        )
        .child(div().w(px(46.)).flex_none().text_size(px(11.)).text_color(status.1).child(SharedString::from(status.0)))
        .child(
            div()
                .w(px(70.))
                .flex_none()
                .overflow_hidden()
                .whitespace_nowrap()
                .text_size(px(11.))
                .text_color(if request.size == 0 { style::faint_text() } else { style::muted() })
                .child(SharedString::from(size_label(request))),
        )
        .child(
            div()
                .w(px(56.))
                .h(px(6.))
                .flex_none()
                .relative()
                .rounded_full()
                .bg(style::veil(0.05))
                .when(!request.blocked, |track| {
                    track.child(
                        div()
                            .absolute()
                            .top_0()
                            .bottom_0()
                            .left(gpui::relative(left))
                            .w(gpui::relative(span))
                            .rounded_full()
                            .bg(request.kind.color().opacity(0.8)),
                    )
                }),
        )
        .into_any_element()
}

fn badge(count: usize, color: Hsla) -> impl IntoElement {
    div()
        .h(px(15.))
        .min_w(px(15.))
        .px(px(4.))
        .flex()
        .items_center()
        .justify_center()
        .rounded_full()
        .bg(color.opacity(0.22))
        .text_size(px(10.))
        .text_color(color)
        .child(SharedString::from(if count > 99 { "99+".to_string() } else { count.to_string() }))
}

fn tool_button(id: &'static str, path: &'static str) -> gpui::Stateful<gpui::Div> {
    div()
        .id(id)
        .size(px(26.))
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(7.))
        .cursor_pointer()
        .hover(|button| button.bg(style::veil(0.08)))
        .child(icon(path, style::muted()))
}

fn chip(id: impl Into<gpui::ElementId>, label: impl Into<SharedString>, on: bool) -> gpui::Stateful<gpui::Div> {
    let label: SharedString = label.into();
    div()
        .id(id)
        .h(px(22.))
        .px(px(8.))
        .flex()
        .flex_none()
        .items_center()
        .rounded(px(6.))
        .cursor_pointer()
        .text_size(px(11.5))
        .when(on, |chip| chip.bg(style::accent().opacity(0.22)).text_color(style::text()))
        .when(!on, |chip| chip.text_color(style::muted()).hover(|chip| chip.bg(style::veil(0.06))))
        .child(label)
}

fn toolbar(filters: Vec<AnyElement>, summary: String) -> AnyElement {
    div()
        .flex_none()
        .flex()
        .flex_col()
        .gap(px(4.))
        .px(px(8.))
        .py(px(6.))
        .border_b_1()
        .border_color(style::veil(0.06))
        .child(div().flex().flex_wrap().gap(px(3.)).children(filters))
        .child(div().px(px(4.)).text_size(px(11.)).text_color(style::faint_text()).child(SharedString::from(summary)))
        .into_any_element()
}

fn empty(text: &'static str) -> AnyElement {
    div()
        .flex_1()
        .p(px(18.))
        .text_size(px(12.))
        .text_color(style::faint_text())
        .child(crate::widgets::keys(text))
        .into_any_element()
}

/// What is chosen in the list, in full, under it, at most this high.
fn details_with(lines: Vec<AnyElement>, actions: Vec<AnyElement>, most: f32) -> AnyElement {
    div()
        .id("devtools-details")
        .max_h(px(most))
        .flex_none()
        .overflow_y_scroll()
        .flex()
        .flex_col()
        .gap(px(5.))
        .p(px(12.))
        .border_t_1()
        .border_color(style::veil(0.08))
        .bg(style::veil(0.03))
        .children(lines)
        .child(div().mt(px(2.)).flex().gap(px(14.)).children(actions))
        .into_any_element()
}

fn action_link(
    id: &'static str,
    label: &'static str,
    on_click: impl Fn(&gpui::ClickEvent, &mut Window, &mut gpui::App) + 'static,
) -> AnyElement {
    div()
        .id(id)
        .text_size(px(11.5))
        .text_color(style::accent())
        .cursor_pointer()
        .hover(|link| link.text_color(style::text()))
        .on_click(on_click)
        .child(label)
        .into_any_element()
}

/// What a request weighed: what came over the network, or what it is
/// when it came from the cache (or a site that hides its timing).
fn size_label(request: &Request) -> String {
    if request.cached && !request.blocked {
        return "cache".into();
    }
    match (request.blocked, request.size, request.body) {
        (true, _, _) | (false, 0, 0) => "—".into(),
        (false, 0, body) => format!("{} cache", format_size(body)),
        (false, size, _) => format_size(size),
    }
}

/// Where a message came from, short: `app.js:12`, or the site.
fn short_source(source: &str) -> String {
    // `https://site.it/js/app.js:12:5`: the address, then line and column.
    let mut parts: Vec<&str> = source.rsplitn(3, ':').collect();
    parts.reverse();
    let (address, line) = match parts.as_slice() {
        [address, line, column] if line.parse::<u32>().is_ok() && column.parse::<u32>().is_ok() => (*address, Some(*line)),
        [address, line] if line.parse::<u32>().is_ok() => (*address, Some(*line)),
        _ => (source, None),
    };
    let parsed = url::Url::parse(address).ok();
    let file = parsed
        .as_ref()
        .and_then(|url| url.path_segments().and_then(|mut parts| parts.next_back().map(str::to_string)))
        .filter(|file| !file.is_empty())
        .or_else(|| parsed.as_ref().and_then(|url| url.host_str().map(str::to_string)))
        .unwrap_or_else(|| address.to_string());
    match line {
        Some(line) => format!("{file}:{line}"),
        None => file,
    }
}

/// A search field, with an icon.
fn search_field(input: &Entity<InputState>, _placeholder: &'static str) -> AnyElement {
    div()
        .h(px(28.))
        .flex()
        .items_center()
        .gap(px(7.))
        .px(px(9.))
        .rounded(px(8.))
        .bg(style::veil(0.06))
        .border_1()
        .border_color(style::veil(0.06))
        .text_size(px(12.))
        .child(sized_icon("icons/search.svg", style::faint_text(), 12.))
        .child(div().flex_1().child(Input::new(input).appearance(false).cleanable(true).with_size(field_size())))
        .into_any_element()
}

/// The search field at the top of a pane, with a button after it.
fn search_bar(input: &Entity<InputState>, placeholder: &'static str, trailing: AnyElement) -> AnyElement {
    div()
        .flex_none()
        .flex()
        .items_center()
        .gap(px(6.))
        .px(px(8.))
        .pt(px(8.))
        .pb(px(2.))
        .child(div().flex_1().child(search_field(input, placeholder)))
        .child(trailing)
        .into_any_element()
}

fn clear_button(id: &'static str, on_click: impl Fn(&gpui::ClickEvent, &mut Window, &mut gpui::App) + 'static) -> AnyElement {
    tool_button(id, "icons/trash.svg").tooltip(tip("Svuota")).on_click(on_click).into_any_element()
}

/// A small colored word, as a label.
fn small_badge(text: impl Into<SharedString>, color: Hsla) -> AnyElement {
    div()
        .flex_none()
        .px(px(5.))
        .h(px(16.))
        .flex()
        .items_center()
        .rounded(px(4.))
        .bg(color.opacity(0.16))
        .text_size(px(9.5))
        .font_weight(gpui::FontWeight::SEMIBOLD)
        .text_color(color)
        .child(text.into())
        .into_any_element()
}

/// A rounded card with a title, for the panes made of sections.
fn card(title: &'static str, children: Vec<AnyElement>) -> AnyElement {
    div()
        .flex_none()
        .p(px(12.))
        .flex()
        .flex_col()
        .gap(px(4.))
        .rounded(px(12.))
        .bg(style::veil(0.035))
        .border_1()
        .border_color(style::veil(0.06))
        .child(
            div()
                .mb(px(4.))
                .text_size(px(11.))
                .font_weight(gpui::FontWeight::SEMIBOLD)
                .text_color(style::faint_text())
                .child(title.to_uppercase()),
        )
        .children(children)
        .into_any_element()
}

/// A measure in a tile: its name, its value, and a word on it in color.
fn stat_tile(label: &'static str, value: String, note: impl Into<SharedString>, color: Hsla) -> AnyElement {
    div()
        .min_w(px(140.))
        .flex_1()
        .p(px(10.))
        .flex()
        .flex_col()
        .gap(px(2.))
        .rounded(px(9.))
        .bg(style::veil(0.04))
        .child(div().text_size(px(10.5)).text_color(style::faint_text()).child(label))
        .child(div().text_size(px(18.)).font_weight(gpui::FontWeight::LIGHT).child(SharedString::from(value)))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(5.))
                .text_size(px(10.5))
                .text_color(color)
                .child(div().size(px(6.)).rounded_full().bg(color))
                .child(note.into()),
        )
        .into_any_element()
}

/// Where a request's bar starts and how wide it is, as shares of the
/// page's whole time; never past the end, and never too thin to see.
fn time_bar(start: f64, duration: f64, end: f64) -> (f32, f32) {
    let end = if end.is_finite() && end > 0. { end } else { 1. };
    let span = (duration / end).clamp(0.012, 1.);
    let left = (start / end).clamp(0., 1. - span);
    (left as f32, span as f32)
}

/// `320 ms`, `1,24 s`.
fn seconds(milliseconds: f64) -> String {
    if milliseconds < 1000. {
        format!("{} ms", milliseconds.round() as u64)
    } else {
        format!("{:.2} s", milliseconds / 1000.).replace('.', ",")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tells_the_kind_of_a_request() {
        assert_eq!(Kind::of("script", "https://a.it/x"), Kind::Script);
        assert_eq!(Kind::of("other", "https://a.it/app.js?v=2"), Kind::Script);
        assert_eq!(Kind::of("link", "https://a.it/style.css"), Kind::Style);
        assert_eq!(Kind::of("img", "https://a.it/p"), Kind::Image);
        assert_eq!(Kind::of("css", "https://a.it/font.woff2"), Kind::Font);
        assert_eq!(Kind::of("fetch", "https://a.it/api"), Kind::Fetch);
        assert_eq!(Kind::of("document", "https://a.it/"), Kind::Document);
        // A request with no time, last of all, keeps a thin bar at the end.
        let (left, span) = time_bar(500., 0., 500.);
        assert!(left + span <= 1.0001 && span > 0.);
        let (left, span) = time_bar(0., 0., 0.);
        assert!(left >= 0. && span > 0.);
        assert_eq!(seconds(320.4), "320 ms");
        assert_eq!(seconds(1240.), "1,24 s");
        assert_eq!(short_source("https://a.it/js/app.js:12:5"), "app.js:12");
        assert_eq!(short_source("https://www.corriere.it/:1:51"), "www.corriere.it:1");
    }

    #[test]
    fn names_a_request_by_its_last_part() {
        let request = Request::new("https://cdn.site.it/js/app.min.js?v=3", Kind::Script);
        assert_eq!(request.name, "app.min.js?v=3");
        assert_eq!(request.host, "cdn.site.it");
    }
}
