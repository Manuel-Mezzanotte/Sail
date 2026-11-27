//! Sail's own developer tools (⌥⌘I), docked at the right of the page:
//! the console with a line to run code, the network with what the page
//! asked for and what the adblock stopped, and the site's storage. Drawn
//! by Sail; the page side is `devtools.js` in the WebKit crate, listening
//! only while the tools are open, on the tab in view.

use std::ops::Range;

use gpui::{
    AnyElement, AppContext, ClipboardItem, Context, Entity, Hsla, InteractiveElement, IntoElement, MouseButton,
    ParentElement, ScrollStrategy, SharedString, StatefulInteractiveElement, Styled, Subscription,
    UniformListScrollHandle, Window, div, hsla, prelude::*, px, uniform_list,
};
use gpui_component::Sizable as _;
use gpui_component::input::{Input, InputEvent, InputState};
use sail_core::TabId;
use sail_core::downloads::format_size;
use serde_json::Value;

use super::Browser;

mod application;
mod audit;
mod device;
mod elements;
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

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Level {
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

#[derive(Clone, Debug)]
pub struct Line {
    pub level: Level,
    pub text: String,
    pub source: String,
    pub at: String,
    /// The same message again right after: told once, with a count.
    pub repeat: u32,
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
    Other,
}

impl Kind {
    const FILTERS: [(Option<Kind>, &'static str); 8] = [
        (None, "Tutto"),
        (Some(Kind::Document), "Documenti"),
        (Some(Kind::Script), "Script"),
        (Some(Kind::Style), "Stili"),
        (Some(Kind::Image), "Immagini"),
        (Some(Kind::Fetch), "Fetch/XHR"),
        (Some(Kind::Font), "Font"),
        (Some(Kind::Media), "Media"),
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
            Kind::Other => 220.,
        };
        hsla(hue / 360., 0.70, 0.68, 1.)
    }
}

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
        }
    }
}

pub struct Devtools {
    /// The tab the tools listen to: the one in view.
    pub tab: TabId,
    pub pane: Pane,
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
    console_query: String,
    network_query: String,
    /// The page the tools last heard of: a new one starts its lists again.
    page_url: String,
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
    page_scheme: Option<bool>,
    outlines: bool,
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
}

fn now() -> String {
    let time = crate::clock::now();
    format!("{:02}:{:02}:{:02}", time.hour, time.minute, time.second)
}

impl Devtools {
    fn console_rows(&self) -> Vec<usize> {
        self.lines
            .iter()
            .enumerate()
            .filter(|(_, line)| self.console_query.is_empty() || line.text.to_lowercase().contains(&self.console_query))
            .filter(|(_, line)| match self.level {
                None => true,
                Some(Level::Log) => matches!(line.level, Level::Log | Level::Info | Level::Debug),
                Some(level) => line.level == level,
            })
            .map(|(index, _)| index)
            .collect()
    }

    fn network_rows(&self) -> Vec<usize> {
        self.requests
            .iter()
            .enumerate()
            .filter(|(_, request)| !self.only_blocked || request.blocked)
            .filter(|(_, request)| self.network_query.is_empty() || request.url.to_lowercase().contains(&self.network_query))
            .filter(|(_, request)| self.kind.is_none_or(|kind| request.kind == kind))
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
                    self.page_url = url;
                    if first {
                        continue;
                    }
                    self.requests.clear();
                    self.selected_request = None;
                    self.tree.clear();
                    if !self.lines.is_empty() {
                        self.push_line(Line { level: Level::Page, text: text(&item, "url"), source: String::new(), at: now(), repeat: 1 });
                    }
                }
                Some("console") => {
                    let line = Line {
                        level: Level::from(&text(&item, "level")),
                        text: text(&item, "text"),
                        source: text(&item, "src"),
                        at: now(),
                        repeat: 1,
                    };
                    // Code run from the console that throws is told twice:
                    // as its outcome, and by the page's error event.
                    let told = self.lines.iter().rev().take(3).any(|before| before.level == Level::Error && before.text == line.text);
                    if !(line.level == Level::Error && told) {
                        self.push_line(line);
                    }
                }
                Some("net") => {
                    let url = text(&item, "url");
                    let kind = Kind::of(&text(&item, "type"), &url);
                    let first_document =
                        kind == Kind::Document && self.requests.iter().all(|request| request.kind != Kind::Document);
                    // The same address told by fetch first: the timing joins it.
                    let known = self
                        .requests
                        .iter_mut()
                        .rev()
                        .take(200)
                        .find(|request| request.url == url && request.duration == 0. && !request.blocked);
                    let request = match known {
                        Some(request) => request,
                        // The page itself is told when it has loaded: it
                        // goes first, where it started.
                        None if first_document => {
                            self.requests.insert(0, Request::new(&url, kind));
                            self.selected_request = self.selected_request.map(|selected| selected + 1);
                            &mut self.requests[0]
                        }
                        None => {
                            self.push_request(Request::new(&url, kind));
                            self.requests.last_mut().expect("just pushed")
                        }
                    };
                    request.start = number(&item, "start");
                    request.duration = number(&item, "dur");
                    request.size = number(&item, "size") as u64;
                    request.body = number(&item, "body") as u64;
                    request.protocol = text(&item, "proto");
                    let status = number(&item, "status") as u16;
                    if status != 0 {
                        request.status = status;
                    }
                    if request.method.is_empty() {
                        request.method = "GET".into();
                    }
                }
                Some("req") => {
                    let url = text(&item, "url");
                    let known = self
                        .requests
                        .iter_mut()
                        .rev()
                        .take(200)
                        .find(|request| request.url == url && request.content_type.is_empty() && !request.blocked);
                    let request = match known {
                        Some(request) => request,
                        None => {
                            self.push_request(Request::new(&url, Kind::Fetch));
                            self.requests.last_mut().expect("just pushed")
                        }
                    };
                    request.method = text(&item, "method");
                    request.status = number(&item, "status") as u16;
                    request.content_type = text(&item, "ctype");
                    request.failed = item.get("error").is_some();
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
        if let Some(tools) = self.devtools.take() {
            self.reset_rendering(&tools);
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
            console_query: String::new(),
            network_query: String::new(),
            page_url: String::new(),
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
            page_scheme: None,
            outlines: false,
            _subscriptions: subscriptions,
        });
        self.sync_devtools(cx);
        cx.notify();
    }

    /// The tools follow the tab in view, and listen again to a tab that
    /// woke up.
    pub(super) fn sync_devtools(&mut self, cx: &mut Context<Self>) {
        let Some(active) = self.active else { return };
        let Some(tools) = &self.devtools else { return };
        if tools.tab != active {
            let old = tools.tab;
            if let Some(web) = self.tab(old).and_then(|tab| tab.web.clone()) {
                web.set_devtools(false);
            }
            if let Some(tools) = &mut self.devtools {
                tools.tab = active;
                tools.lines.clear();
                tools.requests.clear();
                tools.selected_line = None;
                tools.selected_request = None;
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
        match tools.take(batch) {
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
    pub(super) fn devtools_debug(&mut self, argument: &str, cx: &mut Context<Self>) {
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
            Some(pane) => {
                if let Some(tools) = &mut self.devtools {
                    tools.pane = pane;
                }
                self.load_pane(cx);
            }
            None if argument == "pick" => self.toggle_picker(cx),
            // The elements' tree moved sideways by this many points.
            None if argument.starts_with("scroll-x ") => {
                let x: f32 = argument["scroll-x ".len()..].trim().parse().unwrap_or(0.);
                if let Some(tools) = &self.devtools {
                    let handle = tools.elements_scroll.0.borrow().base_handle.clone();
                    let offset = handle.offset();
                    handle.set_offset(gpui::point(px(-x), offset.y));
                }
            }
            None if argument == "device" => self.toggle_device(cx),
            None if argument == "fps" => {
                let _ = self.page_call("__sailFps()".into());
            }
            None => self.run_console(argument.to_string(), cx),
        }
        cx.notify();
    }

    /// Runs what was typed in the page, and shows what it gave back.
    fn run_console(&mut self, code: String, cx: &mut Context<Self>) {
        let Some(tools) = &mut self.devtools else { return };
        let tab = tools.tab;
        tools.push_line(Line { level: Level::Input, text: code.clone(), source: String::new(), at: now(), repeat: 1 });
        let Some(web) = self.tab(tab).and_then(|tab| tab.web.clone()) else { return };
        let (sender, receiver) = futures::channel::oneshot::channel();
        web.devtools_eval(&code, move |outcome| {
            let _ = sender.send(outcome);
        });
        cx.spawn(async move |this, cx| {
            let Ok(outcome) = receiver.await else { return };
            let _ = this.update(cx, |this, cx| {
                if let Some(tools) = this.devtools.as_mut().filter(|tools| tools.tab == tab) {
                    let (level, text) = match outcome {
                        Ok(text) => (Level::Result, text),
                        Err(error) => (Level::Error, error),
                    };
                    tools.push_line(Line { level, text, source: String::new(), at: now(), repeat: 1 });
                    cx.notify();
                }
            });
        })
        .detach();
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

    /// What the pane in view needs, read when it is first shown.
    fn load_pane(&mut self, cx: &mut Context<Self>) {
        let Some(tools) = &self.devtools else { return };
        match tools.pane {
            Pane::Elements if tools.tree.is_empty() => self.load_tree(cx),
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
                    if let Some(tools) = &mut this.devtools {
                        tools.pane = id;
                    }
                    this.load_pane(cx);
                    cx.notify();
                }))
                .child(sized_icon(id.icon(), if chosen { style::accent() } else { style::muted() }, 14.))
                .when(chosen, |tab| tab.child(div().text_size(px(12.5)).font_weight(gpui::FontWeight::MEDIUM).child(id.label())))
                .when(id == Pane::Console && errors > 0, |tab| tab.child(badge(errors, style::danger())))
                .when(id == Pane::Console && warnings > 0 && chosen, |tab| {
                    tab.child(badge(warnings, hsla(40. / 360., 0.85, 0.60, 1.)))
                })
        });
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
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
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
                details(
                    vec![
                        div()
                            .font_family(MONO)
                            .text_size(px(11.5))
                            .child(SharedString::from(line.text.chars().take(6000).collect::<String>()))
                            .into_any_element(),
                        div()
                            .text_size(px(11.))
                            .text_color(style::faint_text())
                            .child(SharedString::from(format!("{} {}", line.at, line.source)))
                            .into_any_element(),
                    ],
                    vec![action_link("copy-line", "Copia", move |_, _, cx| {
                        cx.write_to_clipboard(ClipboardItem::new_string(copied.clone()));
                    })],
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
        let tools = self.devtools.as_ref().expect("open");
        let rows = tools.network_rows();
        let kind = tools.kind;
        let only_blocked = tools.only_blocked;
        let mut filters: Vec<AnyElement> = Kind::FILTERS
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
        let blocked = tools.requests.iter().filter(|request| request.blocked).count();
        filters.push(
            chip("kind-blocked", "Bloccate", only_blocked)
                .on_click(cx.listener(|this, _, _, cx| {
                    if let Some(tools) = &mut this.devtools {
                        tools.only_blocked = !tools.only_blocked;
                        tools.kind = None;
                    }
                    cx.notify();
                }))
                .into_any_element(),
        );
        let loaded = tools.requests.iter().filter(|request| !request.blocked);
        let total: u64 = loaded.clone().map(|request| request.size).sum();
        let finished = loaded.map(|request| request.start + request.duration).fold(0., f64::max);
        let summary = format!(
            "{} richieste · {} · {} bloccate · {}",
            tools.requests.len() - blocked,
            format_size(total),
            blocked,
            seconds(finished)
        );
        let detail = tools.selected_request.and_then(|index| tools.requests.get(index)).cloned();
        let count = rows.len();
        let scroll = tools.network_scroll.clone();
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
                    }
                    cx.notify();
                })),
            ))
            .child(toolbar(filters, summary))
            // The columns.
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
                    .child(div().flex_1().child("Nome"))
                    .child(div().w(px(46.)).flex_none().child("Stato"))
                    .child(div().w(px(70.)).flex_none().child("Dimensione"))
                    .child(div().w(px(56.)).flex_none().child("Tempo")),
            )
            .child(if count == 0 {
                empty("Nessuna richiesta. Ricarica la pagina (⌘R) per vederle tutte dall'inizio.")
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
                            .map(|(index, request)| network_row(index, &request, end, tools.selected_request == Some(index), cx))
                            .collect::<Vec<_>>()
                    }),
                )
                .track_scroll(&scroll)
                .flex_1()
                .min_h_0()
                .into_any_element()
            })
            .children(detail.map(|request| {
                let copied = request.url.clone();
                let opened = request.url.clone();
                let mut facts = vec![(
                    "Stato",
                    if request.blocked {
                        "Bloccata dall'adblock".to_string()
                    } else if request.failed {
                        "Non riuscita".to_string()
                    } else if request.status == 0 {
                        "—".to_string()
                    } else {
                        request.status.to_string()
                    },
                )];
                if !request.method.is_empty() {
                    facts.push(("Metodo", request.method.clone()));
                }
                facts.push(("Tipo", if request.content_type.is_empty() { request.kind.label().to_string() } else { request.content_type.clone() }));
                if !request.blocked {
                    facts.push(("Dimensione", format!("{} trasferiti · {} decompressi", format_size(request.size), format_size(request.body))));
                    facts.push(("Tempo", format!("da {} per {}", seconds(request.start), seconds(request.duration))));
                }
                if !request.protocol.is_empty() {
                    facts.push(("Protocollo", request.protocol.clone()));
                }
                let mut lines: Vec<AnyElement> = vec![
                    div()
                        .font_family(MONO)
                        .text_size(px(11.))
                        .child(SharedString::from(request.url.clone()))
                        .into_any_element(),
                ];
                lines.extend(facts.into_iter().map(|(name, value)| {
                    div()
                        .flex()
                        .gap(px(8.))
                        .text_size(px(11.5))
                        .child(div().w(px(78.)).flex_none().text_color(style::faint_text()).child(name))
                        .child(div().flex_1().min_w_0().child(SharedString::from(value)))
                        .into_any_element()
                }));
                details(
                    lines,
                    vec![
                        action_link("copy-url", "Copia indirizzo", move |_, _, cx| {
                            cx.write_to_clipboard(ClipboardItem::new_string(copied.clone()));
                        }),
                        action_link(
                            "open-url",
                            "Apri in una nuova scheda",
                            cx.listener(move |this, _, _, cx| this.open_tab_behind(opened.clone(), cx)),
                        ),
                    ],
                )
            }))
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
    div()
        .id(("console-line", index))
        .w_full()
        .h(px(ROW))
        .flex()
        .items_center()
        .gap(px(8.))
        .px(px(10.))
        .border_b_1()
        .border_color(style::veil(0.04))
        .when_some(tint, |row, tint| row.bg(tint))
        .when(selected, |row| row.bg(style::veil(0.10)))
        .hover(|row| row.bg(style::veil(0.06)))
        .cursor_pointer()
        .on_click(cx.listener(move |this, _, _, cx| {
            if let Some(tools) = &mut this.devtools {
                tools.selected_line = if tools.selected_line == Some(index) { None } else { Some(index) };
            }
            cx.notify();
        }))
        .child(div().w(px(10.)).flex_none().text_size(px(11.)).font_weight(gpui::FontWeight::BOLD).text_color(color).child(mark))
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
                .text_color(if matches!(line.level, Level::Error | Level::Warn) { color } else { style::text() })
                .child(SharedString::from(text.chars().take(400).collect::<String>())),
        )
        .when(!line.source.is_empty(), |row| {
            let source = short_source(&line.source);
            row.child(
                div()
                    .flex_none()
                    .max_w(px(120.))
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .text_ellipsis()
                    .text_size(px(10.5))
                    .text_color(style::faint_text())
                    .child(SharedString::from(source)),
            )
        })
        .into_any_element()
}

fn network_row(index: usize, request: &Request, end: f64, selected: bool, cx: &mut Context<Browser>) -> AnyElement {
    let status: (String, Hsla) = if request.blocked {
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
                tools.selected_request = if tools.selected_request == Some(index) { None } else { Some(index) };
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
                .child(
                    div()
                        .flex_shrink_0()
                        .max_w(px(190.))
                        .overflow_hidden()
                        .whitespace_nowrap()
                        .text_ellipsis()
                        .text_size(px(12.))
                        .when(request.blocked, |name| name.line_through())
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

fn chip(id: impl Into<gpui::ElementId>, label: &'static str, on: bool) -> gpui::Stateful<gpui::Div> {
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
        .child(text)
        .into_any_element()
}

/// What is chosen in the list, in full, under it.
fn details(lines: Vec<AnyElement>, actions: Vec<AnyElement>) -> AnyElement {
    div()
        .id("devtools-details")
        .max_h(px(220.))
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
fn small_badge(text: &'static str, color: Hsla) -> AnyElement {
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
        .child(text)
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
