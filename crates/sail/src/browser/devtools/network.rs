//! The tools' network: every request of the page as WebKit's network side
//! tells it (real headers, status, times, also for other sites), joined
//! with what the page says (sizes and phases, the bodies of fetch and
//! XMLHttpRequest, WebSocket messages); and one request in full: headers,
//! payload, preview, response, timing, cookies and messages.

use std::collections::HashSet;
use std::ops::Range;
use std::sync::Arc;

use base64::Engine as _;
use gpui::{
    AnyElement, ClipboardItem, Context, Hsla, Image, ImageFormat, InteractiveElement, IntoElement, MouseButton,
    ParentElement, SharedString, StatefulInteractiveElement, Styled, Window, div, hsla, img, prelude::*, px,
    uniform_list,
};
use sail_core::downloads::format_size;
use platform::ResourceEvent;
use serde_json::Value;

use crate::selectable::Selectable;

use super::sources::{Highlight, code_line};
use super::{Browser, Devtools, Kind, Level, Line, MONO, Request, chip, empty, now, seconds, small_badge, tool_button};
use crate::style;
use crate::widgets::{sized_icon, tip};

/// What came back, as the tools show it.
#[derive(Clone)]
pub enum Body {
    Loading,
    Text(String),
    Image(Arc<Image>, String, usize),
    Failed(String),
}

/// A WebSocket message, or a step of its life.
#[derive(Clone, Debug)]
pub struct Frame {
    /// Sent by the page (up), received (down), or neither (open, close).
    pub outgoing: Option<bool>,
    pub data: String,
    pub at: String,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum DetailTab {
    #[default]
    Headers,
    Payload,
    Preview,
    Response,
    Timing,
    Cookies,
    Messages,
}

impl DetailTab {
    fn label(self) -> &'static str {
        match self {
            DetailTab::Headers => "Intestazioni",
            DetailTab::Payload => "Payload",
            DetailTab::Preview => "Anteprima",
            DetailTab::Response => "Risposta",
            DetailTab::Timing => "Tempi",
            DetailTab::Cookies => "Cookie",
            DetailTab::Messages => "Messaggi",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum SortBy {
    Name,
    Status,
    Size,
    Time,
}

/// The lines of the response in view, made once for each request.
pub struct ResponseView {
    pub index: usize,
    pub pretty: bool,
    pub lines: Vec<String>,
    pub lang: &'static str,
    pub widest: Option<usize>,
}

/// The phases of a request's time, as Chrome names them.
const PHASES: [(&str, f32); 6] = [
    ("In coda", 220.),
    ("Ricerca DNS", 190.),
    ("Connessione", 160.),
    ("TLS", 280.),
    ("Attesa (TTFB)", 140.),
    ("Download", 212.),
];

impl Kind {
    /// WebKit's kind of a load, as the tools sort it.
    pub(super) fn from_webkit(code: isize, url: &str) -> Self {
        match code {
            0 => Kind::Manifest,
            3 => Kind::Document,
            4 => Kind::Image,
            1 | 5 | 9 | 12 => Kind::Fetch,
            6 => Kind::Font,
            7 => Kind::Media,
            10 => Kind::Script,
            11 => Kind::Style,
            _ => Kind::of("", url),
        }
    }
}

/// The usual words for a status, as servers send them.
pub(super) fn status_text(status: u16) -> &'static str {
    match status {
        100 => "Continue",
        101 => "Switching Protocols",
        200 => "OK",
        201 => "Created",
        202 => "Accepted",
        204 => "No Content",
        206 => "Partial Content",
        301 => "Moved Permanently",
        302 => "Found",
        303 => "See Other",
        304 => "Not Modified",
        307 => "Temporary Redirect",
        308 => "Permanent Redirect",
        400 => "Bad Request",
        401 => "Unauthorized",
        403 => "Forbidden",
        404 => "Not Found",
        405 => "Method Not Allowed",
        408 => "Request Timeout",
        409 => "Conflict",
        410 => "Gone",
        413 => "Payload Too Large",
        415 => "Unsupported Media Type",
        422 => "Unprocessable Content",
        429 => "Too Many Requests",
        500 => "Internal Server Error",
        501 => "Not Implemented",
        502 => "Bad Gateway",
        503 => "Service Unavailable",
        504 => "Gateway Timeout",
        _ => "",
    }
}

pub(super) fn status_color(request: &Request) -> Hsla {
    if request.blocked || request.failed || request.status >= 400 {
        style::danger()
    } else if request.status >= 300 {
        hsla(38. / 360., 0.85, 0.60, 1.)
    } else if request.status > 0 {
        hsla(150. / 360., 0.55, 0.62, 1.)
    } else {
        style::faint_text()
    }
}

fn header<'a>(headers: &'a [(String, String)], name: &str) -> Option<&'a str> {
    headers.iter().find(|(key, _)| key.eq_ignore_ascii_case(name)).map(|(_, value)| value.as_str())
}

/// The format of a picture, from its type or its address.
fn image_format(mime: &str, url: &str) -> Option<ImageFormat> {
    let mime = mime.to_ascii_lowercase();
    let path = url.split(['?', '#']).next().unwrap_or_default().to_ascii_lowercase();
    let is = |kind: &str, extensions: &[&str]| mime.contains(kind) || extensions.iter().any(|extension| path.ends_with(extension));
    if is("png", &[".png"]) {
        Some(ImageFormat::Png)
    } else if is("jpeg", &[".jpg", ".jpeg"]) || mime.contains("jpg") {
        Some(ImageFormat::Jpeg)
    } else if is("webp", &[".webp"]) {
        Some(ImageFormat::Webp)
    } else if is("gif", &[".gif"]) {
        Some(ImageFormat::Gif)
    } else if is("svg", &[".svg"]) {
        Some(ImageFormat::Svg)
    } else if is("bmp", &[".bmp"]) {
        Some(ImageFormat::Bmp)
    } else {
        None
    }
}

/// Bytes as a body: a picture when they are one, else text.
impl std::fmt::Debug for Body {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Body::Loading => formatter.write_str("Loading"),
            Body::Text(text) => write!(formatter, "Text({} bytes)", text.len()),
            Body::Image(_, mime, length) => write!(formatter, "Image({mime}, {length})"),
            Body::Failed(error) => write!(formatter, "Failed({error})"),
        }
    }
}

fn body_of(bytes: Vec<u8>, mime: &str, url: &str) -> Body {
    match image_format(mime, url) {
        Some(format) => {
            let length = bytes.len();
            Body::Image(Arc::new(Image::from_bytes(format, bytes)), mime.to_string(), length)
        }
        None => Body::Text(String::from_utf8_lossy(&bytes).into_owned()),
    }
}

impl Devtools {
    fn by_id(&mut self, id: u64) -> Option<&mut Request> {
        self.requests.iter_mut().rev().find(|request| request.id == Some(id))
    }

    /// One of WebKit's steps of a request.
    pub(super) fn native(&mut self, event: ResourceEvent) {
        self.native = true;
        match event {
            ResourceEvent::Sent { id, url, method, kind, main_frame, headers, body, cached, at } => {
                let kind = Kind::from_webkit(kind, &url);
                let page = kind == Kind::Document && main_frame;
                if page {
                    // A new page in the tab: its requests start again.
                    if !self.preserve {
                        self.requests.clear();
                        self.selected_request = None;
                        self.response_view = None;
                    }
                    self.origin_ms = at * 1000.;
                    self.site = sail_core::sites::site_of(&url).unwrap_or_default();
                    self.dcl = None;
                    self.load = None;
                }
                let mut request = Request::new(&url, kind);
                request.id = Some(id);
                request.method = method;
                request.request_headers = headers;
                request.payload = body.filter(|body| !body.is_empty());
                request.cached = cached;
                request.sent_at = at;
                request.start = if self.origin_ms > 0. { (at * 1000. - self.origin_ms).max(0.) } else { 0. };
                self.push_request(request);
            }
            ResourceEvent::Redirected { id, status, url, headers } => {
                if let Some(request) = self.by_id(id) {
                    request.redirects.push((status, request.url.clone(), headers));
                    let moved = Request::new(&url, request.kind);
                    request.url = moved.url;
                    request.name = moved.name;
                    request.host = moved.host;
                }
            }
            ResourceEvent::Response { id, status, headers, mime, length } => {
                if let Some(request) = self.by_id(id) {
                    request.status = status;
                    request.response_headers = headers;
                    if !mime.is_empty() {
                        request.content_type = mime;
                    }
                    if request.size == 0 && length > 0 && !request.cached {
                        request.size = length as u64;
                    }
                }
            }
            ResourceEvent::Done { id, error, at } => {
                let Some(request) = self.by_id(id) else { return };
                if request.sent_at > 0. && at > request.sent_at {
                    request.duration = (at - request.sent_at) * 1000.;
                }
                if let Some(error) = &error {
                    request.failed = true;
                    request.error = error.clone();
                }
                let failed = request.failed || request.status >= 400;
                let line = failed.then(|| {
                    let what = if request.status >= 400 {
                        format!("{} ({})", request.status, status_text(request.status))
                    } else {
                        request.error.clone()
                    };
                    Line {
                        level: Level::Error,
                        text: format!("{} {} {}", request.method, request.url, what).trim().to_string(),
                        source: "Rete".into(),
                        at: now(),
                        repeat: 1,
                        ..Default::default()
                    }
                });
                if let Some(line) = line {
                    self.push_line(line);
                }
            }
        }
    }

    /// The browser's timing of a request, from the page: sizes, protocol,
    /// phases; the whole request when WebKit did not tell it (it left
    /// before the tools opened).
    pub(super) fn page_timing(&mut self, item: &Value) {
        let text = |key: &str| item.get(key).and_then(Value::as_str).unwrap_or_default().to_string();
        let number = |key: &str| item.get(key).and_then(Value::as_f64).unwrap_or_default();
        let url = text("url");
        let kind = Kind::of(&text("type"), &url);
        let known = self.requests.iter().rposition(|request| request.url == url && !request.timed && !request.blocked);
        let index = match known {
            Some(index) => index,
            // The page itself is told when it has loaded: it goes first.
            None if kind == Kind::Document && self.requests.iter().all(|request| request.kind != Kind::Document) => {
                self.requests.insert(0, Request::new(&url, kind));
                self.selected_request = self.selected_request.map(|selected| selected + 1);
                0
            }
            None => {
                self.push_request(Request::new(&url, kind));
                self.requests.len() - 1
            }
        };
        let request = &mut self.requests[index];
        request.timed = true;
        let size = number("size") as u64;
        if size > 0 {
            request.size = size;
        }
        request.body = number("body") as u64;
        let protocol = text("proto");
        if !protocol.is_empty() {
            request.protocol = protocol;
        }
        if let Some(phases) = item.get("phases").and_then(Value::as_array) {
            let mut values = [0.; 6];
            for (slot, value) in values.iter_mut().zip(phases) {
                *slot = value.as_f64().unwrap_or_default();
            }
            request.phases = Some(values);
        }
        if request.id.is_none() {
            request.start = number("start");
            request.duration = number("dur");
            let status = number("status") as u16;
            if status != 0 {
                request.status = status;
            }
        } else if request.duration == 0. {
            request.duration = number("dur");
        }
        if request.method.is_empty() {
            request.method = "GET".into();
        }
    }

    /// A fetch or an XMLHttpRequest, as the page saw it: what the script
    /// set and sent, and what came back.
    pub(super) fn page_request(&mut self, item: &Value) {
        let text = |key: &str| item.get(key).and_then(Value::as_str).unwrap_or_default().to_string();
        let number = |key: &str| item.get(key).and_then(Value::as_f64).unwrap_or_default();
        let pairs = |key: &str| -> Vec<(String, String)> {
            item.get(key)
                .and_then(Value::as_array)
                .map(|list| {
                    list.iter()
                        .filter_map(|pair| {
                            let pair = pair.as_array()?;
                            Some((pair.first()?.as_str()?.to_string(), pair.get(1)?.as_str()?.to_string()))
                        })
                        .collect()
                })
                .unwrap_or_default()
        };
        let url = text("url");
        let method = text("method");
        let known = self.requests.iter().rposition(|request| {
            request.url == url && request.method.eq_ignore_ascii_case(&method) && !request.captured && !request.blocked
        });
        let index = match known {
            Some(index) => index,
            None => {
                let mut request = Request::new(&url, Kind::Fetch);
                request.method = method.clone();
                request.start = number("start");
                request.duration = number("dur");
                self.push_request(request);
                self.requests.len() - 1
            }
        };
        let request = &mut self.requests[index];
        request.captured = true;
        request.via = text("via");
        if matches!(request.kind, Kind::Other) {
            request.kind = Kind::Fetch;
        }
        let status = number("status") as u16;
        if request.status == 0 && status != 0 {
            request.status = status;
        }
        // What the script set, beside what the browser added.
        for (name, value) in pairs("reqHeaders") {
            if header(&request.request_headers, &name).is_none() {
                request.request_headers.push((name, value));
            }
        }
        if request.payload.is_none() {
            request.payload = item.get("payload").and_then(Value::as_str).map(str::to_string).filter(|payload| !payload.is_empty());
        }
        if request.response_headers.is_empty() {
            request.response_headers = pairs("resHeaders");
        }
        if request.content_type.is_empty() {
            request.content_type = text("ctype");
        }
        if let Some(body) = item.get("body").and_then(Value::as_str) {
            let mut body = body.to_string();
            if item.get("cut").and_then(Value::as_bool).unwrap_or(false) {
                body.push_str("\n… (tagliata a 1 MB)");
            }
            request.response = Some(Body::Text(body));
        }
        if let Some(error) = item.get("error").and_then(Value::as_str) {
            request.failed = true;
            if request.error.is_empty() {
                request.error = error.to_string();
            }
        }
    }

    /// A WebSocket's step: opened, a message either way, closed.
    pub(super) fn socket(&mut self, item: &Value) {
        let text = |key: &str| item.get(key).and_then(Value::as_str).unwrap_or_default().to_string();
        let id = item.get("id").and_then(Value::as_u64).unwrap_or(0);
        let event = text("ev");
        if event == "new" {
            let mut request = Request::new(&text("url"), Kind::Socket);
            request.socket = Some(id);
            request.method = "GET".into();
            self.push_request(request);
            return;
        }
        let Some(request) = self.requests.iter_mut().rev().find(|request| request.socket == Some(id)) else { return };
        let frame = |outgoing, data: String| Frame { outgoing, data, at: now() };
        match event.as_str() {
            "open" => {
                request.status = 101;
                request.frames.push(frame(None, format!("Connessione aperta{}", if text("protocol").is_empty() { String::new() } else { format!(" ({})", text("protocol")) })));
            }
            "in" | "out" => {
                if request.frames.len() < 5000 {
                    request.frames.push(frame(Some(event == "out"), text("data")));
                }
            }
            "close" => {
                let code = item.get("code").and_then(Value::as_u64).unwrap_or(0);
                request.frames.push(frame(None, format!("Connessione chiusa ({code}) {}", text("reason")).trim().to_string()));
            }
            "error" => request.failed = true,
            _ => {}
        }
    }

    /// A file read again by the page. The address back when the page
    /// could not read it: Sail reads it outside the page.
    pub(super) fn body_arrived(&mut self, item: &Value) -> Option<String> {
        let url = item.get("url").and_then(Value::as_str).unwrap_or_default().to_string();
        if item.get("error").is_some() {
            return Some(url);
        }
        let mime = item.get("mime").and_then(Value::as_str).unwrap_or_default();
        let body = match item.get("b64").and_then(Value::as_str) {
            Some(encoded) => match base64::engine::general_purpose::STANDARD.decode(encoded) {
                Ok(bytes) => body_of(bytes, mime, &url),
                Err(_) => Body::Failed("immagine non leggibile".into()),
            },
            None => Body::Text(item.get("text").and_then(Value::as_str).unwrap_or_default().to_string()),
        };
        self.give_body(&url, body);
        None
    }

    fn give_body(&mut self, url: &str, body: Body) {
        for request in self.requests.iter_mut().filter(|request| request.url == url && matches!(request.response, Some(Body::Loading))) {
            request.response = Some(body.clone());
        }
        self.response_view = None;
    }

    /// The requests in the list, filtered and sorted.
    pub(super) fn network_rows(&self) -> Vec<usize> {
        let mut rows: Vec<usize> = self
            .requests
            .iter()
            .enumerate()
            .filter(|(_, request)| !self.only_blocked || request.blocked)
            .filter(|(_, request)| self.network_query.is_empty() || request.url.to_lowercase().contains(&self.network_query))
            .filter(|(_, request)| self.kind.is_none_or(|kind| request.kind == kind))
            .filter(|(_, request)| !self.third_party || self.is_third_party(request))
            .map(|(index, _)| index)
            .collect();
        if let Some((by, descending)) = self.sort {
            rows.sort_by(|a, b| {
                let (a, b) = (&self.requests[*a], &self.requests[*b]);
                let order = match by {
                    SortBy::Name => a.name.to_lowercase().cmp(&b.name.to_lowercase()),
                    SortBy::Status => a.status.cmp(&b.status),
                    SortBy::Size => a.size.cmp(&b.size),
                    SortBy::Time => a.duration.total_cmp(&b.duration),
                };
                if descending { order.reverse() } else { order }
            });
        }
        rows
    }

    pub(super) fn is_third_party(&self, request: &Request) -> bool {
        !self.site.is_empty() && sail_core::sites::site_of(&request.url).is_some_and(|site| site != self.site)
    }
}

// MARK: Copying and saving

fn quote(text: &str) -> String {
    format!("'{}'", text.replace('\'', "'\\''"))
}

/// The request as a cURL command.
pub(super) fn as_curl(request: &Request) -> String {
    let mut parts = vec![format!("curl {}", quote(&request.url))];
    if !request.method.is_empty() && request.method != "GET" {
        parts.push(format!("-X {}", request.method));
    }
    for (name, value) in &request.request_headers {
        parts.push(format!("-H {}", quote(&format!("{name}: {value}"))));
    }
    if let Some(payload) = &request.payload {
        parts.push(format!("--data-raw {}", quote(payload)));
    }
    parts.join(" \\\n  ")
}

/// The request as a call to fetch.
pub(super) fn as_fetch(request: &Request) -> String {
    let headers: serde_json::Map<String, Value> =
        request.request_headers.iter().map(|(name, value)| (name.clone(), Value::String(value.clone()))).collect();
    let mut options = serde_json::Map::new();
    options.insert("method".into(), Value::String(if request.method.is_empty() { "GET".into() } else { request.method.clone() }));
    if !headers.is_empty() {
        options.insert("headers".into(), Value::Object(headers));
    }
    if let Some(payload) = &request.payload {
        options.insert("body".into(), Value::String(payload.clone()));
    }
    format!(
        "fetch({}, {});",
        serde_json::to_string(&request.url).unwrap_or_default(),
        serde_json::to_string_pretty(&Value::Object(options)).unwrap_or_default()
    )
}

/// The requests as a HAR file, the format every tool reads.
pub(super) fn as_har(requests: &[Request], origin_ms: f64) -> Value {
    let pairs = |headers: &[(String, String)]| -> Value {
        Value::Array(headers.iter().map(|(name, value)| serde_json::json!({ "name": name, "value": value })).collect())
    };
    let entries: Vec<Value> = requests
        .iter()
        .filter(|request| !request.blocked)
        .map(|request| {
            let started = (origin_ms + request.start) / 1000.;
            let at = crate::clock::at(started.max(0.) as u64);
            let query: Vec<Value> = url::Url::parse(&request.url)
                .map(|url| url.query_pairs().map(|(name, value)| serde_json::json!({ "name": name, "value": value })).collect())
                .unwrap_or_default();
            let text = match &request.response {
                Some(Body::Text(text)) => Some(text.clone()),
                _ => None,
            };
            serde_json::json!({
                "startedDateTime": format!("{:04}-{:02}-{:02}T{:02}:{:02}:{:02}.000Z", at.year, at.month, at.day, at.hour, at.minute, at.second),
                "time": request.duration,
                "request": {
                    "method": if request.method.is_empty() { "GET" } else { request.method.as_str() },
                    "url": request.url,
                    "httpVersion": request.protocol,
                    "headers": pairs(&request.request_headers),
                    "queryString": query,
                    "cookies": [],
                    "headersSize": -1,
                    "bodySize": request.payload.as_ref().map(|payload| payload.len() as i64).unwrap_or(0),
                    "postData": request.payload.as_ref().map(|payload| serde_json::json!({
                        "mimeType": header(&request.request_headers, "content-type").unwrap_or(""),
                        "text": payload,
                    })),
                },
                "response": {
                    "status": request.status,
                    "statusText": status_text(request.status),
                    "httpVersion": request.protocol,
                    "headers": pairs(&request.response_headers),
                    "cookies": [],
                    "content": { "size": request.body, "mimeType": request.content_type, "text": text },
                    "redirectURL": header(&request.response_headers, "location").unwrap_or(""),
                    "headersSize": -1,
                    "bodySize": request.size,
                },
                "cache": {},
                "timings": { "send": 0, "wait": request.phases.map(|phases| phases[4]).unwrap_or(request.duration), "receive": request.phases.map(|phases| phases[5]).unwrap_or(0.) },
            })
        })
        .collect();
    serde_json::json!({ "log": { "version": "1.2", "creator": { "name": "Sail", "version": env!("CARGO_PKG_VERSION") }, "entries": entries } })
}

// MARK: The browser's side

impl Browser {
    /// One of WebKit's steps of a request, for the tools listening.
    pub(in crate::browser) fn devtools_resource(&mut self, tab: sail_core::TabId, event: ResourceEvent, cx: &mut Context<Self>) {
        if let Some(tools) = self.devtools.as_mut().filter(|tools| tools.tab == tab) {
            tools.native(event);
            cx.notify();
        }
    }

    /// The response of a request that did not bring it along: read again
    /// from the browser's cache by the page, or by Sail when the page may
    /// not. Only for GET, which reading again does not change.
    fn load_response(&mut self, index: usize, cx: &mut Context<Self>) {
        let Some(tools) = &mut self.devtools else { return };
        let Some(request) = tools.requests.get_mut(index) else { return };
        if request.response.is_some() || request.blocked || !(request.method.is_empty() || request.method == "GET") || request.kind == Kind::Socket {
            return;
        }
        request.response = Some(Body::Loading);
        let url = request.url.clone();
        let quoted = serde_json::to_string(&url).unwrap_or_default();
        if self.page_call(format!("__sailFetchBody({quoted})")).is_none() {
            self.fetch_body_natively(url, cx);
        }
    }

    pub(super) fn fetch_body_natively(&mut self, url: String, cx: &mut Context<Self>) {
        let (sender, receiver) = futures::channel::oneshot::channel();
        platform::fetch_bytes(&url, move |outcome| {
            let _ = sender.send(outcome);
        });
        cx.spawn(async move |this, cx| {
            let outcome = receiver.await.unwrap_or_else(|_| Err("interrotto".into()));
            let _ = this.update(cx, |this, cx| {
                if let Some(tools) = &mut this.devtools {
                    let body = match outcome {
                        Ok((bytes, mime)) => body_of(bytes, &mime, &url),
                        Err(error) => Body::Failed(error),
                    };
                    tools.give_body(&url, body);
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// The requests in a HAR file in Downloads, shown in the Finder.
    pub(super) fn export_har(&mut self) {
        let Some(tools) = &self.devtools else { return };
        let har = as_har(&tools.requests, tools.origin_ms);
        let time = crate::clock::now();
        let site = if tools.site.is_empty() { "pagina".to_string() } else { tools.site.clone() };
        let name = format!("{site}-{:04}{:02}{:02}-{:02}{:02}.har", time.year, time.month, time.day, time.hour, time.minute);
        let folder = platform::downloads_dir();
        let path = folder.join(name);
        if let Ok(text) = serde_json::to_string_pretty(&har)
            && std::fs::write(&path, text).is_ok()
        {
            crate::downloads::reveal(&path);
        }
    }

    pub(in crate::browser) fn on_copy_request(&mut self, action: &crate::browser::CopyRequest, _: &mut Window, cx: &mut Context<Self>) {
        let Some(tools) = &self.devtools else { return };
        let Some(request) = tools.selected_request.and_then(|index| tools.requests.get(index)) else { return };
        let text = match action.0.as_str() {
            "curl" => as_curl(request),
            "fetch" => as_fetch(request),
            "response" => match &request.response {
                Some(Body::Text(text)) => text.clone(),
                _ => return,
            },
            "headers" => request
                .response_headers
                .iter()
                .map(|(name, value)| format!("{name}: {value}"))
                .collect::<Vec<_>>()
                .join("\n"),
            _ => request.url.clone(),
        };
        cx.write_to_clipboard(ClipboardItem::new_string(text));
    }

    fn show_request_menu(&mut self, position: gpui::Point<gpui::Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        use gpui_component::native_menu::NativeMenu;
        use crate::browser::CopyRequest;
        let has_text = self
            .devtools
            .as_ref()
            .and_then(|tools| tools.selected_request.and_then(|index| tools.requests.get(index)))
            .is_some_and(|request| matches!(request.response, Some(Body::Text(_))));
        let menu = NativeMenu::new()
            .menu("Copia indirizzo", Box::new(CopyRequest("url".into())))
            .menu("Copia come cURL", Box::new(CopyRequest("curl".into())))
            .menu("Copia come fetch", Box::new(CopyRequest("fetch".into())))
            .menu("Copia le intestazioni della risposta", Box::new(CopyRequest("headers".into())))
            .menu_with_disabled("Copia la risposta", !has_text, Box::new(CopyRequest("response".into())));
        window.focus(&self.focus, cx);
        menu.show(position, window, cx);
    }

    // MARK: A request in full

    pub(super) fn render_request_detail(&mut self, index: usize, cx: &mut Context<Self>) -> AnyElement {
        crate::selectable::start_reading_order();
        let Some(tools) = self.devtools.as_ref() else { return empty("") };
        let Some(request) = tools.requests.get(index).cloned() else { return empty("") };
        let tab = tools.detail_tab;
        let query: Vec<(String, String)> = url::Url::parse(&request.url)
            .map(|url| url.query_pairs().map(|(name, value)| (name.into_owned(), value.into_owned())).collect())
            .unwrap_or_default();
        let has_payload = request.payload.is_some() || !query.is_empty();
        let has_cookies = header(&request.request_headers, "cookie").is_some()
            || request.response_headers.iter().any(|(name, _)| name.eq_ignore_ascii_case("set-cookie"));
        let mut tabs = vec![DetailTab::Headers];
        if has_payload {
            tabs.push(DetailTab::Payload);
        }
        if request.kind == Kind::Socket {
            tabs.push(DetailTab::Messages);
        } else {
            tabs.push(DetailTab::Preview);
            tabs.push(DetailTab::Response);
        }
        tabs.push(DetailTab::Timing);
        if has_cookies {
            tabs.push(DetailTab::Cookies);
        }
        let tab = if tabs.contains(&tab) { tab } else { DetailTab::Headers };
        if matches!(tab, DetailTab::Preview | DetailTab::Response) && request.response.is_none() {
            self.load_response(index, cx);
        }
        let tab_row: Vec<AnyElement> = tabs.into_iter().map(|id| {
            let chosen = id == tab;
            div()
                .id(SharedString::from(format!("detail-tab-{}", id.label())))
                .h(px(30.))
                .px(px(10.))
                .flex()
                .items_center()
                .cursor_pointer()
                .text_size(px(12.))
                .border_b_2()
                .border_color(if chosen { style::accent() } else { gpui::transparent_black() })
                .text_color(if chosen { style::text() } else { style::muted() })
                .hover(|tab| tab.text_color(style::text()))
                .on_click(cx.listener(move |this, _, _, cx| {
                    if let Some(tools) = &mut this.devtools {
                        tools.detail_tab = id;
                    }
                    cx.notify();
                }))
                .child(id.label())
                .into_any_element()
        }).collect();
        let body: AnyElement = match tab {
            DetailTab::Headers => headers_tab(&request),
            DetailTab::Payload => {
                let open = self.devtools.as_ref().map(|tools| tools.json_open.clone()).unwrap_or_default();
                payload_tab(&request, &query, &open, cx)
            }
            DetailTab::Preview => self.preview_tab(index, &request, cx),
            DetailTab::Response => self.response_tab(index, &request, cx),
            DetailTab::Timing => timing_tab(&request),
            DetailTab::Cookies => cookies_tab(&request),
            DetailTab::Messages => messages_tab(&request),
        };
        let opened = request.url.clone();
        div()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            // The request: back to the list, its name, its status, and
            // what can be done with it.
            .child(
                div()
                    .h(px(40.))
                    .flex_none()
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .px(px(6.))
                    .border_b_1()
                    .border_color(style::veil(0.07))
                    .child(
                        tool_button("request-back", "icons/chevron-left.svg")
                            .tooltip(tip("Tutte le richieste"))
                            .on_click(cx.listener(|this, _, _, cx| {
                                if let Some(tools) = &mut this.devtools {
                                    tools.selected_request = None;
                                }
                                cx.notify();
                            })),
                    )
                    .child(small_badge(request.kind.label(), request.kind.color()))
                    .when(!request.method.is_empty() && request.method != "GET", |bar| {
                        bar.child(small_badge(request.method.clone(), style::accent()))
                    })
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .text_ellipsis()
                            .text_size(px(12.5))
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .child(SharedString::from(request.name.clone())),
                    )
                    .child(div().size(px(7.)).flex_none().rounded_full().bg(status_color(&request)))
                    .child(div().flex_none().text_size(px(11.5)).text_color(style::muted()).child(SharedString::from(status_words(&request))))
                    .child(
                        tool_button("request-open", "icons/app-window.svg")
                            .tooltip(tip("Apri in una nuova scheda"))
                            .on_click(cx.listener(move |this, _, _, cx| this.open_tab_behind(opened.clone(), cx))),
                    )
                    .child(
                        tool_button("request-copy", "icons/copy.svg").tooltip(tip("Copia…")).on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|this, event: &gpui::MouseDownEvent, window, cx| {
                                cx.stop_propagation();
                                this.show_request_menu(event.position, window, cx);
                            }),
                        ),
                    ),
            )
            .child(
                div()
                    .id("request-tabs")
                    .flex_none()
                    .flex()
                    .px(px(4.))
                    .overflow_x_scroll()
                    .border_b_1()
                    .border_color(style::veil(0.07))
                    .children(tab_row),
            )
            .child(body)
            .into_any_element()
    }

    fn preview_tab(&mut self, index: usize, request: &Request, cx: &mut Context<Self>) -> AnyElement {
        match &request.response {
            None | Some(Body::Loading) => empty("Lettura della risposta…"),
            Some(Body::Failed(error)) => failed(error),
            Some(Body::Image(image, mime, length)) => div()
                .id("preview-image")
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .p(px(16.))
                .flex()
                .flex_col()
                .items_center()
                .gap(px(10.))
                .child(
                    div()
                        .p(px(8.))
                        .rounded(px(8.))
                        .bg(style::veil(0.05))
                        .child(img(image.clone()).max_w(px(420.)).max_h(px(420.)).object_fit(gpui::ObjectFit::Contain)),
                )
                .child(div().text_size(px(11.5)).text_color(style::muted()).child(SharedString::from(format!("{mime} · {}", format_size(*length as u64)))))
                .into_any_element(),
            Some(Body::Text(text)) => {
                let trimmed = text.trim_start();
                if (trimmed.starts_with('{') || trimmed.starts_with('['))
                    && let Ok(value) = serde_json::from_str::<Value>(trimmed)
                {
                    let open = self.devtools.as_ref().map(|tools| tools.json_open.clone()).unwrap_or_default();
                    let mut rows = Vec::new();
                    json_rows(&value, None, "$".into(), 0, &open, &mut rows, cx);
                    return div().id("preview-json").flex_1().min_h_0().overflow_y_scroll().py(px(6.)).children(rows).into_any_element();
                }
                // Not structured: the response tab says it better.
                let _ = index;
                self.response_tab(index, request, cx)
            }
        }
    }

    fn response_tab(&mut self, index: usize, request: &Request, cx: &mut Context<Self>) -> AnyElement {
        let text = match &request.response {
            None | Some(Body::Loading) => return empty("Lettura della risposta…"),
            Some(Body::Failed(error)) => return failed(error),
            Some(Body::Image(..)) => return empty("È un'immagine: la mostra l'Anteprima."),
            Some(Body::Text(text)) => text,
        };
        let Some(tools) = &mut self.devtools else { return empty("") };
        let pretty = tools.pretty_response;
        if tools.response_view.as_ref().is_none_or(|view| view.index != index || view.pretty != pretty) {
            let lang = language(&request.content_type, &request.url);
            let shown = if pretty {
                match serde_json::from_str::<Value>(text.trim()) {
                    Ok(value) => serde_json::to_string_pretty(&value).unwrap_or_else(|_| text.clone()),
                    Err(_) => super::sources::lay_out(text, lang),
                }
            } else {
                text.clone()
            };
            let lines: Vec<String> = shown.lines().take(200_000).map(|line| line.chars().take(4000).collect()).collect();
            let widest = lines.iter().enumerate().max_by_key(|(_, line)| line.chars().count()).map(|(at, _)| at);
            tools.response_view = Some(ResponseView { index, pretty, lines, lang, widest });
        }
        let view = tools.response_view.as_ref().expect("made above");
        let (count, widest, lang) = (view.lines.len(), view.widest, view.lang);
        let gutter = (count.max(1).to_string().len() as f32) * 7.5 + 14.;
        let copied = text.clone();
        div()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .child(
                div()
                    .flex_none()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .px(px(10.))
                    .py(px(5.))
                    .border_b_1()
                    .border_color(style::veil(0.05))
                    .child(div().flex_1().text_size(px(11.)).text_color(style::faint_text()).child(SharedString::from(format!(
                        "{} righe · {} · {}",
                        count,
                        format_size(text.len() as u64),
                        if request.content_type.is_empty() { "tipo sconosciuto" } else { request.content_type.as_str() }
                    ))))
                    .child(chip("response-pretty", "Impagina", pretty).on_click(cx.listener(|this, _, _, cx| {
                        if let Some(tools) = &mut this.devtools {
                            tools.pretty_response = !tools.pretty_response;
                        }
                        cx.notify();
                    })))
                    .child(super::action_link("response-copy", "Copia", move |_, _, cx| {
                        cx.write_to_clipboard(ClipboardItem::new_string(copied.clone()));
                    })),
            )
            .child(
                // Each response its own list, so a selection stays with
                // the response it was made in.
                uniform_list(
                    ("response-lines", index),
                    count,
                    cx.processor(move |this: &mut Browser, range: Range<usize>, _, _| {
                        let Some(view) = this.devtools.as_ref().and_then(|tools| tools.response_view.as_ref()) else { return Vec::new() };
                        let mut state = Highlight::default();
                        view.lines
                            .get(range.clone())
                            .unwrap_or_default()
                            .iter()
                            .enumerate()
                            .map(|(offset, line)| code_line(range.start + offset + 1, line, lang, gutter, &mut state))
                            .collect::<Vec<_>>()
                    }),
                )
                .with_horizontal_sizing_behavior(gpui::ListHorizontalSizingBehavior::Unconstrained)
                .with_width_from_item(widest)
                .flex_1()
                .min_h_0(),
            )
            .into_any_element()
    }
}

/// The language a response is colored as.
fn language(content_type: &str, url: &str) -> &'static str {
    let kind = content_type.to_ascii_lowercase();
    let path = url.split(['?', '#']).next().unwrap_or_default().to_ascii_lowercase();
    if kind.contains("css") || path.ends_with(".css") {
        "css"
    } else if kind.contains("html") || kind.contains("xml") || path.ends_with(".html") || path.ends_with(".svg") {
        "html"
    } else {
        "js"
    }
}

/// `200 OK`, `404 Not Found`, `bloccata`, `(cache)`.
fn status_words(request: &Request) -> String {
    if request.blocked {
        return "bloccata dall'adblock".into();
    }
    if request.failed && request.status == 0 {
        return if request.error.is_empty() { "non riuscita".into() } else { request.error.clone() };
    }
    if request.status == 0 {
        return "in attesa".into();
    }
    let text = status_text(request.status);
    let cached = if request.cached { " · dalla cache" } else { "" };
    format!("{} {text}{cached}", request.status).trim().to_string()
}

fn failed(error: &str) -> AnyElement {
    div()
        .p(px(16.))
        .flex()
        .flex_col()
        .gap(px(4.))
        .text_size(px(12.))
        .child(div().text_color(style::danger()).child("La risposta non si legge"))
        .child(div().text_color(style::faint_text()).child(SharedString::from(error.to_string())))
        .into_any_element()
}

// MARK: The tabs

/// A titled block of the detail: its title, and rows of name and value.
fn section(title: String, rows: Vec<AnyElement>) -> AnyElement {
    div()
        .flex()
        .flex_col()
        .pb(px(10.))
        .child(
            div()
                .px(px(12.))
                .pt(px(10.))
                .pb(px(5.))
                .text_size(px(11.))
                .font_weight(gpui::FontWeight::SEMIBOLD)
                .text_color(style::faint_text())
                .child(SharedString::from(title.to_uppercase())),
        )
        // Numbered, so the same header twice (`set-cookie`) keeps its own
        // selectable text.
        .children(rows.into_iter().enumerate().map(|(at, row)| div().id(("row", at)).child(row)))
        .into_any_element()
}

/// A row of name and value, the value wrapping; both can be selected and
/// copied (`selectable.rs`), as in Chrome.
fn pair(name: &str, value: &str, color: Option<Hsla>) -> AnyElement {
    div()
        .px(px(12.))
        .py(px(2.))
        .flex()
        .gap(px(10.))
        .font_family(MONO)
        .text_size(px(11.5))
        .child(div().w(px(150.)).flex_none().text_color(hsla(30. / 360., 0.80, 0.72, 1.)).child(Selectable::new("name", name.to_string()).in_reading_order()))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .text_color(color.unwrap_or(style::text()))
                .child(Selectable::new("value", value.chars().take(4000).collect::<String>()).in_reading_order()),
        )
        .into_any_element()
}

fn note(text: &'static str) -> AnyElement {
    div().px(px(12.)).py(px(4.)).text_size(px(11.5)).text_color(style::faint_text()).child(crate::widgets::keys(text)).into_any_element()
}

fn headers_tab(request: &Request) -> AnyElement {
    let mut general = vec![
        pair("URL", &request.url, None),
        pair("Metodo", if request.method.is_empty() { "GET" } else { &request.method }, None),
        pair("Stato", &status_words(request), Some(status_color(request))),
        pair("Tipo", if request.content_type.is_empty() { request.kind.label() } else { &request.content_type }, None),
    ];
    if !request.protocol.is_empty() {
        general.push(pair("Protocollo", &request.protocol, None));
    }
    if !request.via.is_empty() {
        general.push(pair("Iniziatore", if request.via == "xhr" { "script (XMLHttpRequest)" } else { "script (fetch)" }, None));
    }
    if let Some(policy) = header(&request.request_headers, "referer") {
        general.push(pair("Pagina d'origine", policy, None));
    }
    for (status, from, _) in &request.redirects {
        general.push(pair("Reindirizzata da", &format!("{from} ({status})"), Some(hsla(38. / 360., 0.85, 0.60, 1.))));
    }
    let mut sections = vec![section("Generale".into(), general)];
    if request.blocked {
        sections.push(note("L'adblock di Sail l'ha fermata prima che partisse: non ha intestazioni."));
    } else if request.response_headers.is_empty() && request.request_headers.is_empty() {
        sections.push(note("Intestazioni non registrate: la richiesta è partita prima che gli strumenti fossero aperti. Ricarica la pagina (⌘R) con gli strumenti aperti."));
    }
    if !request.response_headers.is_empty() {
        sections.push(section(
            format!("Intestazioni della risposta ({})", request.response_headers.len()),
            request.response_headers.iter().map(|(name, value)| pair(name, value, None)).collect(),
        ));
    }
    if !request.request_headers.is_empty() {
        let mut rows: Vec<AnyElement> = request.request_headers.iter().map(|(name, value)| pair(name, value, None)).collect();
        if header(&request.request_headers, "cookie").is_none() && !request.blocked {
            rows.push(note("I cookie li aggiunge la rete del motore dopo: qui non compaiono."));
        }
        sections.push(section(format!("Intestazioni della richiesta ({})", request.request_headers.len()), rows));
    }
    for (status, from, headers) in &request.redirects {
        if !headers.is_empty() {
            sections.push(section(format!("Risposta {status} di {from}"), headers.iter().map(|(name, value)| pair(name, value, None)).collect()));
        }
    }
    div().id("detail-headers").flex_1().min_h_0().overflow_y_scroll().children(sections).into_any_element()
}

fn payload_tab(request: &Request, query: &[(String, String)], open: &HashSet<String>, cx: &mut Context<Browser>) -> AnyElement {
    let mut sections = Vec::new();
    if !query.is_empty() {
        sections.push(section(
            format!("Parametri dell'indirizzo ({})", query.len()),
            query.iter().map(|(name, value)| pair(name, value, None)).collect(),
        ));
    }
    if let Some(payload) = &request.payload {
        let kind = header(&request.request_headers, "content-type").unwrap_or_default().to_ascii_lowercase();
        let trimmed = payload.trim_start();
        let json = (kind.contains("json") || trimmed.starts_with('{') || trimmed.starts_with('['))
            .then(|| serde_json::from_str::<Value>(trimmed).ok())
            .flatten();
        let rows: Vec<AnyElement> = if let Some(value) = json {
            let mut rows = Vec::new();
            json_rows(&value, None, "payload".into(), 0, open, &mut rows, cx);
            rows
        } else if kind.contains("x-www-form-urlencoded") {
            url::form_urlencoded::parse(payload.as_bytes()).map(|(name, value)| pair(&name, &value, None)).collect()
        } else {
            vec![
                div()
                    .px(px(12.))
                    .font_family(MONO)
                    .text_size(px(11.5))
                    .child(SharedString::from(payload.chars().take(60_000).collect::<String>()))
                    .into_any_element(),
            ]
        };
        sections.push(section(format!("Corpo della richiesta · {}", format_size(payload.len() as u64)), rows));
    }
    div().id("detail-payload").flex_1().min_h_0().overflow_y_scroll().children(sections).into_any_element()
}

fn timing_tab(request: &Request) -> AnyElement {
    let total = request.duration.max(0.);
    let mut rows: Vec<AnyElement> = vec![
        pair("Partita", &format!("{} dall'apertura della pagina", seconds(request.start)), None),
        pair("Durata", &seconds(total), None),
    ];
    if request.cached {
        rows.push(note("Arrivata dalla cache: niente rete."));
    }
    let mut sections = vec![section("Quando".into(), rows)];
    match request.phases {
        Some(phases) => {
            let sum: f64 = phases.iter().sum::<f64>().max(1.);
            let mut offset = 0.;
            let bars = PHASES.iter().zip(phases).map(|((label, hue), value)| {
                let left = (offset / sum) as f32;
                let width = ((value / sum) as f32).max(0.004);
                offset += value;
                div()
                    .px(px(12.))
                    .py(px(3.))
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .text_size(px(11.5))
                    .child(div().w(px(110.)).flex_none().text_color(style::muted()).child(*label))
                    .child(
                        div().flex_1().h(px(8.)).relative().rounded_full().bg(style::veil(0.05)).child(
                            div()
                                .absolute()
                                .top_0()
                                .bottom_0()
                                .left(gpui::relative(left.min(0.996)))
                                .w(gpui::relative(width.min(1. - left.min(0.996))))
                                .rounded_full()
                                .bg(hsla(hue / 360., 0.65, 0.62, 1.)),
                        ),
                    )
                    .child(div().w(px(64.)).flex_none().flex().justify_end().child(SharedString::from(seconds(value))))
                    .into_any_element()
            });
            sections.push(section("Fasi".into(), bars.collect()));
        }
        None => sections.push(note(
            "Le fasi (DNS, connessione, attesa, download) il browser le dice solo per il sito della pagina o per chi lo permette con Timing-Allow-Origin.",
        )),
    }
    div().id("detail-timing").flex_1().min_h_0().overflow_y_scroll().children(sections).into_any_element()
}

fn cookies_tab(request: &Request) -> AnyElement {
    let mut sections = Vec::new();
    if let Some(sent) = header(&request.request_headers, "cookie") {
        let rows = sent
            .split(';')
            .filter_map(|part| part.trim().split_once('='))
            .map(|(name, value)| pair(name, value, None))
            .collect();
        sections.push(section("Cookie inviati".into(), rows));
    }
    let received: Vec<AnyElement> = request
        .response_headers
        .iter()
        .filter(|(name, _)| name.eq_ignore_ascii_case("set-cookie"))
        .flat_map(|(_, value)| value.split('\n').map(str::to_string).collect::<Vec<_>>())
        .map(|cookie| {
            let mut parts = cookie.split(';');
            let (name, value) = parts.next().and_then(|first| first.trim().split_once('=')).unwrap_or(("", ""));
            let flags = parts.map(str::trim).collect::<Vec<_>>().join(" · ");
            div()
                .px(px(12.))
                .py(px(3.))
                .flex()
                .flex_col()
                .child(pair(name, value, None))
                .when(!flags.is_empty(), |row| {
                    row.child(div().pl(px(12.)).text_size(px(10.5)).text_color(style::faint_text()).child(SharedString::from(flags)))
                })
                .into_any_element()
        })
        .collect();
    if !received.is_empty() {
        sections.push(section("Cookie ricevuti".into(), received));
    }
    div().id("detail-cookies").flex_1().min_h_0().overflow_y_scroll().children(sections).into_any_element()
}

fn messages_tab(request: &Request) -> AnyElement {
    if request.frames.is_empty() {
        return empty("Nessun messaggio ancora. Si vedono i messaggi delle connessioni aperte da quando gli strumenti sono aperti.");
    }
    div()
        .id("detail-messages")
        .flex_1()
        .min_h_0()
        .overflow_y_scroll()
        .children(request.frames.iter().map(|frame| {
            let (mark, color) = match frame.outgoing {
                Some(true) => ("↑", hsla(150. / 360., 0.55, 0.62, 1.)),
                Some(false) => ("↓", hsla(212. / 360., 0.80, 0.70, 1.)),
                None => ("•", style::faint_text()),
            };
            div()
                .px(px(10.))
                .py(px(4.))
                .flex()
                .gap(px(8.))
                .border_b_1()
                .border_color(style::veil(0.04))
                .when(frame.outgoing == Some(true), |row| row.bg(hsla(150. / 360., 0.5, 0.5, 0.05)))
                .child(div().w(px(12.)).flex_none().text_color(color).font_weight(gpui::FontWeight::BOLD).child(mark))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .font_family(MONO)
                        .text_size(px(11.5))
                        .text_color(if frame.outgoing.is_none() { style::faint_text() } else { style::text() })
                        .child(SharedString::from(frame.data.chars().take(2000).collect::<String>())),
                )
                .child(div().flex_none().text_size(px(10.5)).text_color(style::faint_text()).child(SharedString::from(frame.at.clone())))
        }))
        .into_any_element()
}

// MARK: JSON as a tree

/// Rows of a JSON value, its objects and arrays opening with a click.
fn json_rows(
    value: &Value,
    key: Option<&str>,
    path: String,
    depth: usize,
    open: &HashSet<String>,
    rows: &mut Vec<AnyElement>,
    cx: &mut Context<Browser>,
) {
    if rows.len() > 3000 {
        return;
    }
    let key_color = hsla(200. / 360., 0.70, 0.75, 1.);
    let label = |key: Option<&str>| key.map(|key| format!("{key}: ")).unwrap_or_default();
    let (children, summary): (Option<Vec<(String, &Value)>>, String) = match value {
        Value::Object(map) => (Some(map.iter().map(|(key, value)| (key.clone(), value)).collect()), format!("{{…}} {}", map.len())),
        Value::Array(list) => (Some(list.iter().enumerate().map(|(index, value)| (index.to_string(), value)).collect()), format!("[…] {}", list.len())),
        _ => (None, String::new()),
    };
    let is_open = depth == 0 || open.contains(&path);
    let row = div()
        .id(SharedString::from(format!("json-{path}")))
        .pl(px(10. + depth as f32 * 14.))
        .pr(px(10.))
        .min_h(px(20.))
        .flex()
        .items_center()
        .gap(px(4.))
        .font_family(MONO)
        .text_size(px(11.5));
    let row = match &children {
        Some(_) => {
            let toggled = path.clone();
            row.cursor_pointer()
                .hover(|row| row.bg(style::veil(0.04)))
                .on_click(cx.listener(move |this, _, _, cx| {
                    if let Some(tools) = &mut this.devtools
                        && !tools.json_open.remove(&toggled)
                    {
                        tools.json_open.insert(toggled.clone());
                    }
                    cx.notify();
                }))
                .child(sized_icon(if is_open { "icons/chevron-down.svg" } else { "icons/chevron-right.svg" }, style::faint_text(), 10.))
                .child(div().text_color(key_color).child(SharedString::from(label(key))))
                .child(div().text_color(style::faint_text()).child(SharedString::from(summary)))
        }
        None => {
            let (text, color) = match value {
                Value::String(text) => (format!("\"{}\"", text.chars().take(2000).collect::<String>()), hsla(28. / 360., 0.80, 0.72, 1.)),
                Value::Number(number) => (number.to_string(), hsla(195. / 360., 0.75, 0.72, 1.)),
                Value::Bool(flag) => (flag.to_string(), hsla(280. / 360., 0.65, 0.78, 1.)),
                _ => ("null".into(), style::faint_text()),
            };
            row.child(div().w(px(10.)))
                .child(div().flex_none().text_color(key_color).child(SharedString::from(label(key))))
                .child(div().min_w_0().text_color(color).child(SharedString::from(text)))
        }
    };
    rows.push(row.into_any_element());
    if let Some(children) = children
        && is_open
    {
        for (child_key, child) in children.into_iter().take(500) {
            json_rows(child, Some(&child_key), format!("{path}.{child_key}"), depth + 1, open, rows, cx);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn request() -> Request {
        let mut request = Request::new("https://api.site.it/v1/items?page=2", Kind::Fetch);
        request.method = "POST".into();
        request.request_headers = vec![("Content-Type".into(), "application/json".into()), ("X-Key".into(), "it's".into())];
        request.payload = Some("{\"a\":1}".into());
        request.status = 201;
        request
    }

    #[test]
    fn copies_as_curl_and_fetch() {
        let curl = as_curl(&request());
        assert!(curl.starts_with("curl 'https://api.site.it/v1/items?page=2'"));
        assert!(curl.contains("-X POST"));
        assert!(curl.contains("-H 'X-Key: it'\\''s'"));
        assert!(curl.contains("--data-raw '{\"a\":1}'"));
        let fetch = as_fetch(&request());
        assert!(fetch.starts_with("fetch(\"https://api.site.it/v1/items?page=2\""));
        assert!(fetch.contains("\"method\": \"POST\""));
    }

    #[test]
    fn makes_a_har() {
        let har = as_har(&[request()], 1_800_000_000_000.);
        let entry = &har["log"]["entries"][0];
        assert_eq!(entry["request"]["method"], "POST");
        assert_eq!(entry["response"]["status"], 201);
        assert_eq!(entry["request"]["queryString"][0]["name"], "page");
    }

    #[test]
    fn sorts_webkit_kinds() {
        assert_eq!(Kind::from_webkit(3, ""), Kind::Document);
        assert_eq!(Kind::from_webkit(12, ""), Kind::Fetch);
        assert_eq!(Kind::from_webkit(11, ""), Kind::Style);
        assert_eq!(Kind::from_webkit(-1, "https://a.it/x.png"), Kind::Image);
        assert_eq!(status_text(404), "Not Found");
        assert_eq!(image_format("image/webp", ""), Some(ImageFormat::Webp));
        assert_eq!(image_format("", "https://a.it/logo.svg?x=1"), Some(ImageFormat::Svg));
        assert_eq!(language("application/json", ""), "js");
    }
}
