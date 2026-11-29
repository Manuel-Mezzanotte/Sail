//! What Sail's developer tools ask of a page on Windows. The shared script
//! (`sail_web`'s `devtools.js`) runs in the page and posts its batches as
//! `devtools:…`, as on the Mac; the rest comes from Chromium's own
//! developer tools' protocol, which WebView2 opens to the app:
//! - the console's code, with `Runtime.evaluate` (`replMode` gives it
//!   `await` and the console's own rules);
//! - every request of the page, with its real headers, from the `Network`
//!   events;
//! - the connection and its certificate, from the `Security` events;
//! - the device view and the page's rendering, with `Emulation`.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::{Rc, Weak};

use sail_core::TabId;
use serde_json::{Value, json};
use webview2_com::Microsoft::Web::WebView2::Win32::*;
use webview2_com::{
    AddScriptToExecuteOnDocumentCreatedCompletedHandler, CallDevToolsProtocolMethodCompletedHandler,
    DevToolsProtocolEventReceivedEventHandler, ExecuteScriptCompletedHandler, GetCookiesCompletedHandler, take_pwstr,
};
use windows::core::{BOOL, HSTRING, Interface, PWSTR};

use crate::{Certificate, Cookie, ResourceEvent, Security, Sink, WebEvent, scripts};

/// How the shared script posts its batches on Windows.
const POST: &str = "window.chrome.webview.postMessage";

/// What the tools keep of a page.
pub(crate) struct Tools {
    tab: TabId,
    sink: Sink,
    on: Cell<bool>,
    /// WebView2's id for the script in each new document.
    script: RefCell<Option<String>>,
    /// The protocol's events are heard (once per page).
    listening: Cell<bool>,
    /// The page's requests by the protocol's id: Sail's number for each,
    /// and when it left, by the clock and by the protocol's own.
    requests: RefCell<HashMap<String, (u64, f64, f64)>>,
    next: Cell<u64>,
    main_frame: RefCell<String>,
    security: RefCell<Security>,
    /// The appearance and the medium the page is drawn for.
    appearance: Cell<Option<bool>>,
    media: RefCell<Option<String>>,
}

impl Tools {
    pub(crate) fn new(tab: TabId, sink: Sink) -> Rc<Self> {
        Rc::new(Self {
            tab,
            sink,
            on: Cell::new(false),
            script: RefCell::new(None),
            listening: Cell::new(false),
            requests: RefCell::new(HashMap::new()),
            next: Cell::new(1),
            main_frame: RefCell::new(String::new()),
            security: RefCell::new(Security::default()),
            appearance: Cell::new(None),
            media: RefCell::new(None),
        })
    }

    pub(crate) fn on(&self) -> bool {
        self.on.get()
    }

    pub(crate) fn security(&self) -> Security {
        self.security.borrow().clone()
    }

    /// A batch of the shared script, while the tools listen: says whether
    /// `text` was one.
    pub(crate) fn message(&self, text: &str) -> bool {
        let Some(batch) = text.strip_prefix("devtools:") else { return false };
        if self.on.get() {
            (self.sink)(WebEvent::Devtools(self.tab, batch.to_string()));
        }
        true
    }
}

/// Calls one of the protocol's methods; `done` gets its answer.
pub(crate) fn call(view: &ICoreWebView2, method: &str, parameters: Value, done: impl FnOnce(Option<Value>) + 'static) {
    let done = RefCell::new(Some(done));
    let handler = CallDevToolsProtocolMethodCompletedHandler::create(Box::new(move |result, json| {
        if let Some(done) = done.borrow_mut().take() {
            done(result.ok().and_then(|()| serde_json::from_str(&json).ok()));
        }
        Ok(())
    }));
    // SAFETY: a live view; the strings live through the call.
    let _ = unsafe { view.CallDevToolsProtocolMethod(&HSTRING::from(method), &HSTRING::from(parameters.to_string()), &handler) };
}

/// The tools start or stop listening to the page.
pub(crate) fn set_on(view: &ICoreWebView2, tools: &Rc<Tools>, on: bool) {
    if tools.on.replace(on) == on {
        return;
    }
    let script = scripts::bind_devtools(POST);
    if on {
        listen(view, tools);
        let kept = Rc::downgrade(tools);
        let added = AddScriptToExecuteOnDocumentCreatedCompletedHandler::create(Box::new(move |result, id| {
            if let (Ok(()), Some(tools)) = (result, kept.upgrade()) {
                *tools.script.borrow_mut() = Some(id);
            }
            Ok(())
        }));
        let ran = ExecuteScriptCompletedHandler::create(Box::new(|_, _| Ok(())));
        // SAFETY: a live view; the script lives through the calls.
        unsafe {
            let _ = view.AddScriptToExecuteOnDocumentCreated(&HSTRING::from(script.as_str()), &added);
            let _ = view.ExecuteScript(&HSTRING::from(script.as_str()), &ran);
        }
        for domain in ["Network.enable", "Security.enable"] {
            call(view, domain, json!({}), |_| {});
        }
        let kept = Rc::downgrade(tools);
        call(view, "Page.getFrameTree", json!({}), move |answer| {
            if let (Some(tools), Some(id)) = (kept.upgrade(), answer.as_ref().and_then(|answer| answer["frameTree"]["frame"]["id"].as_str())) {
                *tools.main_frame.borrow_mut() = id.to_string();
            }
        });
    } else {
        if let Some(id) = tools.script.borrow_mut().take() {
            // SAFETY: a live view; the id is the one WebView2 gave.
            let _ = unsafe { view.RemoveScriptToExecuteOnDocumentCreated(&HSTRING::from(id)) };
        }
        for domain in ["Network.disable", "Security.disable"] {
            call(view, domain, json!({}), |_| {});
        }
        tools.requests.borrow_mut().clear();
    }
}

/// What one of the protocol's events does with its parameters.
type Heard = fn(&Tools, &Value);

/// Hears the protocol's events for the network and the connection.
fn listen(view: &ICoreWebView2, tools: &Rc<Tools>) {
    if tools.listening.replace(true) {
        return;
    }
    let events: [(&str, Heard); 5] = [
        ("Network.requestWillBeSent", sent),
        ("Network.responseReceived", answered),
        ("Network.loadingFinished", finished),
        ("Network.loadingFailed", failed),
        ("Security.visibleSecurityStateChanged", secured),
    ];
    for (name, heard) in events {
        let kept: Weak<Tools> = Rc::downgrade(tools);
        let handler = DevToolsProtocolEventReceivedEventHandler::create(Box::new(move |_, args| {
            let (Some(tools), Some(args)) = (kept.upgrade(), args) else { return Ok(()) };
            if !tools.on.get() {
                return Ok(());
            }
            let mut json = PWSTR::null();
            // SAFETY: the event's arguments, alive through the handler.
            unsafe { args.ParameterObjectAsJson(&mut json)? };
            if let Ok(parameters) = serde_json::from_str::<Value>(&take_pwstr(json)) {
                heard(&tools, &parameters);
            }
            Ok(())
        }));
        let mut token = 0;
        // SAFETY: a live view; the handler lives as long as the page.
        unsafe {
            if let Ok(receiver) = view.GetDevToolsProtocolEventReceiver(&HSTRING::from(name)) {
                let _ = receiver.add_DevToolsProtocolEventReceived(&handler, &mut token);
            }
        }
    }
}

fn headers(value: &Value) -> Vec<(String, String)> {
    value
        .as_object()
        .map(|headers| headers.iter().map(|(name, value)| (name.clone(), value.as_str().unwrap_or_default().to_string())).collect())
        .unwrap_or_default()
}

/// The protocol's kind of request, in WebKit's numbers (`ResourceEvent`).
fn kind(name: &str) -> isize {
    match name {
        "Manifest" => 0,
        "CSPViolationReport" => 2,
        "Document" => 3,
        "Image" => 4,
        "Fetch" => 5,
        "Font" => 6,
        "Media" => 7,
        "Ping" => 9,
        "Script" => 10,
        "Stylesheet" => 11,
        "XHR" => 12,
        _ => -1,
    }
}

fn sent(tools: &Tools, event: &Value) {
    let request_id = event["requestId"].as_str().unwrap_or_default().to_string();
    let request = &event["request"];
    let url = request["url"].as_str().unwrap_or_default().to_string();
    // The same request, sent on elsewhere.
    if event["redirectResponse"].is_object() {
        let Some(id) = tools.requests.borrow().get(&request_id).map(|(id, ..)| *id) else { return };
        let response = &event["redirectResponse"];
        (tools.sink)(WebEvent::Resource(
            tools.tab,
            ResourceEvent::Redirected { id, status: response["status"].as_u64().unwrap_or(0) as u16, url, headers: headers(&response["headers"]) },
        ));
        return;
    }
    let id = tools.next.replace(tools.next.get() + 1);
    let wall = event["wallTime"].as_f64().unwrap_or_default();
    let monotonic = event["timestamp"].as_f64().unwrap_or_default();
    tools.requests.borrow_mut().insert(request_id, (id, wall, monotonic));
    let resource = event["type"].as_str().unwrap_or("Other");
    (tools.sink)(WebEvent::Resource(
        tools.tab,
        ResourceEvent::Sent {
            id,
            url,
            method: request["method"].as_str().unwrap_or("GET").to_string(),
            kind: kind(resource),
            main_frame: resource == "Document" && event["frameId"].as_str() == Some(tools.main_frame.borrow().as_str()),
            headers: headers(&request["headers"]),
            body: request["postData"].as_str().map(str::to_string),
            cached: false,
            at: wall,
        },
    ));
}

fn answered(tools: &Tools, event: &Value) {
    let Some(id) = tools.requests.borrow().get(event["requestId"].as_str().unwrap_or_default()).map(|(id, ..)| *id) else { return };
    let response = &event["response"];
    let headers = headers(&response["headers"]);
    let length = headers
        .iter()
        .find(|(name, _)| name.eq_ignore_ascii_case("content-length"))
        .and_then(|(_, value)| value.parse::<i64>().ok())
        .unwrap_or(-1);
    (tools.sink)(WebEvent::Resource(
        tools.tab,
        ResourceEvent::Response {
            id,
            status: response["status"].as_u64().unwrap_or(0) as u16,
            headers,
            mime: response["mimeType"].as_str().unwrap_or_default().to_string(),
            length,
        },
    ));
}

/// When a request ended, by the clock: the protocol's own clock counts
/// from when it left.
fn ended_at(tools: &Tools, event: &Value) -> Option<(u64, f64)> {
    let (id, wall, monotonic) = tools.requests.borrow_mut().remove(event["requestId"].as_str().unwrap_or_default())?;
    let at = wall + (event["timestamp"].as_f64().unwrap_or(monotonic) - monotonic);
    Some((id, at))
}

fn finished(tools: &Tools, event: &Value) {
    if let Some((id, at)) = ended_at(tools, event) {
        (tools.sink)(WebEvent::Resource(tools.tab, ResourceEvent::Done { id, error: None, at }));
    }
}

fn failed(tools: &Tools, event: &Value) {
    if let Some((id, at)) = ended_at(tools, event) {
        let error = event["errorText"].as_str().unwrap_or("non riuscita").to_string();
        (tools.sink)(WebEvent::Resource(tools.tab, ResourceEvent::Done { id, error: Some(error), at }));
    }
}

/// The connection as Chromium judges it, with the site's certificate.
fn secured(tools: &Tools, event: &Value) {
    let state = &event["visibleSecurityState"];
    let secure = state["securityState"].as_str() == Some("secure");
    let certificate = &state["certificateSecurityState"];
    let mut chain = Vec::new();
    if let Some(subject) = certificate["subjectName"].as_str() {
        chain.push(Certificate {
            subject: subject.to_string(),
            valid_from: certificate["validFrom"].as_f64(),
            valid_until: certificate["validTo"].as_f64(),
        });
        if let Some(issuer) = certificate["issuer"].as_str() {
            chain.push(Certificate { subject: issuer.to_string(), valid_from: None, valid_until: None });
        }
    }
    *tools.security.borrow_mut() = Security { only_secure: secure, trusted: secure && !chain.is_empty(), chain };
}

/// Runs code in the page as the console does; `describe` names the
/// function that turns its value into text (`__sailShow` for the console's
/// line, `__sailDescribe` for the tools' JSON). Code that is not an
/// expression runs again as statements.
pub(crate) fn evaluate(view: &ICoreWebView2, code: &str, describe: &str, done: impl FnOnce(Result<String, String>) + 'static) {
    let wrapped = format!("window.{describe} ? window.{describe}(({code}\n)) : String(({code}\n))");
    let (view_again, raw) = (view.clone(), code.to_string());
    evaluate_once(view, &wrapped, move |outcome| match outcome {
        Err(error) if error.contains("SyntaxError") => evaluate_once(&view_again, &raw, done),
        outcome => done(outcome),
    });
}

fn evaluate_once(view: &ICoreWebView2, code: &str, done: impl FnOnce(Result<String, String>) + 'static) {
    let parameters = json!({ "expression": code, "replMode": true, "awaitPromise": true, "returnByValue": true, "userGesture": true });
    call(view, "Runtime.evaluate", parameters, move |answer| {
        let Some(answer) = answer else { return done(Err("la pagina non risponde".into())) };
        if let Some(exception) = answer.get("exceptionDetails") {
            let text = exception["exception"]["description"].as_str().or_else(|| exception["text"].as_str()).unwrap_or("errore");
            return done(Err(text.to_string()));
        }
        let result = &answer["result"];
        done(Ok(match &result["value"] {
            Value::String(text) => text.clone(),
            Value::Null if result["type"] == "undefined" => "undefined".into(),
            value => value.to_string(),
        }));
    });
}

/// The page's cookies whose domain matches `host`.
pub(crate) fn cookies(view: &ICoreWebView2, host: &str, done: impl FnOnce(Vec<Cookie>) + 'static) {
    let host = host.trim_start_matches("www.").to_string();
    // SAFETY: a live view.
    let Ok(manager) = (unsafe { view.cast::<ICoreWebView2_2>().and_then(|view| view.CookieManager()) }) else { return done(Vec::new()) };
    let done = RefCell::new(Some(done));
    let handler = GetCookiesCompletedHandler::create(Box::new(move |_, list| {
        let Some(done) = done.borrow_mut().take() else { return Ok(()) };
        let mut found = Vec::new();
        if let Some(list) = list {
            let mut count = 0;
            // SAFETY: WebView2's list, read in its bounds.
            unsafe {
                list.Count(&mut count)?;
                for index in 0..count {
                    let Ok(cookie) = list.GetValueAtIndex(index) else { continue };
                    let text = |read: &dyn Fn(*mut PWSTR) -> windows::core::Result<()>| {
                        let mut value = PWSTR::null();
                        read(&mut value).map(|()| take_pwstr(value)).unwrap_or_default()
                    };
                    let domain = text(&|value| cookie.Domain(value));
                    let bare = domain.trim_start_matches('.');
                    if !(host == bare || host.ends_with(&format!(".{bare}")) || bare.ends_with(&format!(".{host}"))) {
                        continue;
                    }
                    let (mut session, mut secure, mut http_only, mut expires) = (BOOL::default(), BOOL::default(), BOOL::default(), 0.);
                    let _ = cookie.IsSession(&mut session);
                    let _ = cookie.IsSecure(&mut secure);
                    let _ = cookie.IsHttpOnly(&mut http_only);
                    let _ = cookie.Expires(&mut expires);
                    found.push(Cookie {
                        name: text(&|value| cookie.Name(value)),
                        value: text(&|value| cookie.Value(value)),
                        domain,
                        path: text(&|value| cookie.Path(value)),
                        expires: (!session.as_bool()).then_some(expires),
                        secure: secure.as_bool(),
                        http_only: http_only.as_bool(),
                    });
                }
            }
        }
        done(found);
        Ok(())
    }));
    // SAFETY: a live manager; every cookie of the profile, filtered above.
    let _ = unsafe { manager.GetCookies(&HSTRING::new(), &handler) };
}

/// Forgets one cookie.
pub(crate) fn delete_cookie(view: &ICoreWebView2, name: &str, domain: &str, path: &str) {
    // SAFETY: a live view; the strings live through the call.
    unsafe {
        if let Ok(manager) = view.cast::<ICoreWebView2_2>().and_then(|view| view.CookieManager()) {
            let _ = manager.DeleteCookiesWithDomainAndPath(&HSTRING::from(name), &HSTRING::from(domain), &HSTRING::from(path));
        }
    }
}

/// The page drawn larger or smaller, its layout as it is.
pub(crate) fn set_magnification(view: &ICoreWebView2, magnification: f64) {
    call(view, "Emulation.setPageScaleFactor", json!({ "pageScaleFactor": magnification }), |_| {});
}

/// The page laid out at `size` (the view's, in points) divided by `scale`,
/// and drawn that much smaller: a desktop's width in less room.
pub(crate) fn set_view_scale(view: &ICoreWebView2, size: (f64, f64), scale: f64) {
    let scale = scale.clamp(0.05, 1.);
    if (scale - 1.).abs() < 0.0005 {
        call(view, "Emulation.clearDeviceMetricsOverride", json!({}), |_| {});
        return;
    }
    let parameters = json!({
        "width": (size.0 / scale).round() as i64,
        "height": (size.1 / scale).round() as i64,
        "deviceScaleFactor": 0,
        "mobile": false,
        "scale": scale,
    });
    call(view, "Emulation.setDeviceMetricsOverride", parameters, |_| {});
}

/// The page drawn for a medium and an appearance, as the tools ask.
pub(crate) fn set_emulated_media(view: &ICoreWebView2, tools: &Tools, appearance: Option<Option<bool>>, media: Option<Option<&str>>) {
    if let Some(appearance) = appearance {
        tools.appearance.set(appearance);
    }
    if let Some(media) = media {
        *tools.media.borrow_mut() = media.map(str::to_string);
    }
    let scheme = match tools.appearance.get() {
        Some(true) => "dark",
        Some(false) => "light",
        None => "",
    };
    let parameters = json!({
        "media": tools.media.borrow().clone().unwrap_or_default(),
        "features": [{ "name": "prefers-color-scheme", "value": scheme }],
    });
    call(view, "Emulation.setEmulatedMedia", parameters, |_| {});
}

/// Loads the page again, none of it from the cache.
pub(crate) fn reload_from_origin(view: &ICoreWebView2) {
    call(view, "Page.reload", json!({ "ignoreCache": true }), |_| {});
}
