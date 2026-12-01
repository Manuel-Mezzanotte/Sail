//! Claude in Sail: Claude (the Claude app, Claude Code) browses with Sail
//! through the Model Context Protocol, in a space of its own, with the
//! user's accounts. The plan is in `docs/PIANO-CLAUDE.md`.
//!
//! - `bridge.rs`: `sail --mcp`, the program Claude starts;
//! - `server.rs`: the door Sail opens for the bridges, only while the
//!   connection is on in the settings;
//! - `setup.rs`: Claude Code told about Sail (its server, a line in
//!   `CLAUDE.md`), and forgetting it;
//! - here: the connection's state, and each call handed to the window with
//!   Claude's space (`browser/claude.rs`).

mod bridge;
mod server;
pub mod setup;

use std::collections::BTreeMap;
use std::time::Instant;

use futures::StreamExt;
use futures::channel::mpsc;
use gpui::{App, Entity, Global};
use sail_core::mcp::{self, Message};
use serde_json::{Value, json};

pub use bridge::run as run_bridge;

use crate::browser::Browser;
use crate::library;
use crate::settings::Settings;
use server::{Event, Server};

/// Claude's space: its name and its color, Claude's orange.
pub const SPACE_NAME: &str = "Claude";
pub const COLOR: &str = "#D97757";

#[derive(Default)]
pub struct ClaudeLink {
    server: Option<Server>,
    events: Option<mpsc::UnboundedSender<Event>>,
    /// The Claude sessions connected now, by bridge, with their app's name.
    pub sessions: BTreeMap<u64, String>,
    /// Why the door could not open, for the settings.
    pub problem: Option<String>,
    /// What Claude Code knows about Sail.
    pub claude_code: setup::Status,
    /// Claude Code is being told, or made to forget.
    pub following: bool,
    /// When Claude last called a tool, and how many calls are running.
    pub last_call: Option<Instant>,
    pub calls: usize,
    /// The user stopped Claude («Ferma»): calls are refused until resumed.
    pub stopped: bool,
}

/// How long the page's ring stays lit after Claude's last call: the steps
/// of one task come seconds apart.
const LINGER: std::time::Duration = std::time::Duration::from_secs(5);

/// Claude is working in Sail now, or was a moment ago: the ring around its
/// page is lit, and «Ferma» is offered.
pub fn working(cx: &App) -> bool {
    cx.try_global::<ClaudeLink>().is_some_and(|link| {
        !link.stopped && (link.calls > 0 || link.last_call.is_some_and(|at| at.elapsed() < LINGER))
    })
}

/// Claude is stopped by the user.
pub fn stopped(cx: &App) -> bool {
    cx.try_global::<ClaudeLink>().is_some_and(|link| link.stopped)
}

/// «Ferma»: Claude's calls are refused, and its pages stop loading, until
/// the user resumes.
pub fn stop(cx: &mut App) {
    cx.global_mut::<ClaudeLink>().stopped = true;
    // Later, out of whatever window asked: it may be one of these.
    cx.defer(|cx| {
        for browser in library::browsers(cx) {
            browser.update(cx, |browser, cx| browser.stop_claude_pages(cx));
        }
    });
    cx.refresh_windows();
}

/// «Riprendi»: Claude may go on.
pub fn resume(cx: &mut App) {
    cx.global_mut::<ClaudeLink>().stopped = false;
    cx.refresh_windows();
}

impl Global for ClaudeLink {}

pub fn init(cx: &mut App) {
    let (events, mut incoming) = mpsc::unbounded();
    cx.set_global(ClaudeLink { events: Some(events), claude_code: setup::status(), ..Default::default() });
    cx.spawn(async move |cx| {
        while let Some(event) = incoming.next().await {
            cx.update(|cx| on_event(event, cx));
        }
    })
    .detach();
    follow_settings(cx);
    cx.observe_global::<Settings>(follow_settings).detach();
    // Claude Code in step with the settings, once at the start too: a
    // registration left behind, or moved with the app, is put right.
    follow_claude_code(cx);
}

/// The connection is on in the settings.
pub fn is_on(cx: &App) -> bool {
    cx.try_global::<Settings>().is_some_and(|settings| settings.claude)
}

/// The Claude sessions connected now.
pub fn sessions(cx: &App) -> Vec<String> {
    cx.try_global::<ClaudeLink>().map(|link| link.sessions.values().cloned().collect()).unwrap_or_default()
}

/// Opens or closes the door as the settings say.
fn follow_settings(cx: &mut App) {
    let on = is_on(cx);
    if on != cx.global::<ClaudeLink>().server.is_some() {
        if on {
            open_door(cx);
        } else {
            close_door(cx);
        }
    }
    follow_claude_code(cx);
}

/// The Claude app's chat has Sail too (its own switch, under the first).
fn chat_wanted(cx: &App) -> bool {
    is_on(cx) && cx.global::<Settings>().claude_chat
}

fn open_door(cx: &mut App) {
    let path = platform::claude::socket_path(&crate::paths::data_dir());
    let Some(events) = cx.global::<ClaudeLink>().events.clone() else { return };
    let opened = Server::start(path, events);
    let link = cx.global_mut::<ClaudeLink>();
    match opened {
        Ok(server) => {
            link.server = Some(server);
            link.problem = None;
        }
        Err(error) => {
            eprintln!("sail: Claude's door did not open: {error}");
            link.problem = Some(error.to_string());
        }
    }
    cx.refresh_windows();
}

/// Closes the door; Claude's space goes, with its tabs.
fn close_door(cx: &mut App) {
    let link = cx.global_mut::<ClaudeLink>();
    if let Some(server) = link.server.take() {
        server.stop();
    }
    link.sessions.clear();
    link.problem = None;
    link.stopped = false;
    for browser in library::browsers(cx) {
        let handle = browser.read(cx).window_handle();
        let _ = handle.update(cx, |_, window, cx| {
            browser.update(cx, |browser, cx| browser.drop_claude_space(window, cx));
        });
    }
    cx.refresh_windows();
}

/// Tells Claude Code about Sail, or makes it forget, unless it is already
/// in step with the connection.
fn follow_claude_code(cx: &mut App) {
    let on = is_on(cx);
    let chat = chat_wanted(cx);
    let link = cx.global::<ClaudeLink>();
    let now = &link.claude_code;
    if link.following || (now.registered == on && now.line == on && now.chat == chat) {
        return;
    }
    tell_claude_code(cx);
}

/// Tries again, from the settings, after something went wrong.
pub fn retry(cx: &mut App) {
    if !cx.global::<ClaudeLink>().following {
        tell_claude_code(cx);
    }
}

/// Tells Claude Code in the background (it may run `claude`). Once done, a
/// switch turned meanwhile is followed too.
fn tell_claude_code(cx: &mut App) {
    let on = is_on(cx);
    cx.global_mut::<ClaudeLink>().following = true;
    cx.refresh_windows();
    let chat = chat_wanted(cx);
    let told = cx.background_executor().spawn(async move { setup::follow(on, chat) });
    cx.spawn(async move |cx| {
        let status = told.await;
        cx.update(|cx| {
            let link = cx.global_mut::<ClaudeLink>();
            link.claude_code = status;
            link.following = false;
            if is_on(cx) != on || chat_wanted(cx) != chat {
                follow_claude_code(cx);
            }
            cx.refresh_windows();
        });
    })
    .detach();
}

fn on_event(event: Event, cx: &mut App) {
    match event {
        Event::Joined(session) => {
            cx.global_mut::<ClaudeLink>().sessions.insert(session, "Claude".into());
            cx.refresh_windows();
        }
        Event::Left(session) => {
            let link = cx.global_mut::<ClaudeLink>();
            link.sessions.remove(&session);
            if let Some(server) = &link.server {
                server.forget(session);
            }
            cx.refresh_windows();
        }
        Event::Line(session, line) => on_line(session, &line, cx),
    }
}

fn on_line(session: u64, line: &str, cx: &mut App) {
    match mcp::parse(line) {
        Err(error) => send(session, error, cx),
        Ok(Message::Notification { method, params }) => {
            if method == "sail/hello" {
                let name = params.get("client").and_then(Value::as_str).unwrap_or(SPACE_NAME).to_string();
                cx.global_mut::<ClaudeLink>().sessions.insert(session, name);
                cx.refresh_windows();
            }
        }
        Ok(Message::Response) => {}
        Ok(Message::Request { id, method, params }) => match method.as_str() {
            "tools/call" => call(Reply { session, id }, &params, cx),
            "ping" => send(session, mcp::answer(&id, json!({})), cx),
            _ => send(session, mcp::error(&id, mcp::METHOD_NOT_FOUND, "Method not found"), cx),
        },
    }
}

/// A tool called: it runs in the window with Claude's space.
fn call(reply: Reply, params: &Value, cx: &mut App) {
    let name = params.get("name").and_then(Value::as_str).unwrap_or_default().to_string();
    let arguments = params.get("arguments").filter(|arguments| arguments.is_object()).cloned().unwrap_or_else(|| json!({}));
    if !mcp::is_tool(&name) {
        let line = mcp::error(&reply.id, mcp::INVALID_PARAMS, &format!("Unknown tool: {name}"));
        return send(reply.session, line, cx);
    }
    if stopped(cx) {
        return reply.fail(
            "The user stopped you in Sail. Stop here: tell the user what you were doing and wait for them. They can let you go on from Sail.",
            cx,
        );
    }
    let link = cx.global_mut::<ClaudeLink>();
    link.last_call = Some(Instant::now());
    link.calls += 1;
    cx.refresh_windows();
    let Some(browser) = claude_browser(cx) else {
        return reply.fail("Sail has no window to work in.", cx);
    };
    // Claude's tabs, and the ones lent to it, in every window.
    if name == "tabs_context" {
        browser.update(cx, |browser, cx| {
            browser.ensure_claude_space(cx);
        });
        let mut tabs = Vec::new();
        let mut shown = false;
        for browser in library::browsers(cx) {
            let browser = browser.read(cx);
            tabs.extend(browser.claude_entries());
            shown |= browser.claude_space().is_some() && browser.claude_space_shown();
        }
        let text = serde_json::to_string_pretty(&json!({ "tabs": tabs, "space_in_view": shown })).unwrap_or_default();
        return reply.text(text, cx);
    }
    // A tab named goes to the window it is in: a lent one may be elsewhere.
    let browser = match mcp::tab_argument(&arguments) {
        Ok(Some(id)) => library::browsers(cx)
            .into_iter()
            .find(|other| other.read(cx).tab(id).is_some())
            .unwrap_or(browser),
        _ => browser,
    };
    let handle = browser.read(cx).window_handle();
    let mut waiting = Some(reply);
    let _ = handle.update(cx, |_, window, cx| {
        if let Some(reply) = waiting.take() {
            browser.update(cx, |browser, cx| browser.claude_call(&name, &arguments, reply, window, cx));
        }
    });
    if let Some(reply) = waiting {
        reply.fail("Sail's window could not be reached.", cx);
    }
}

/// The window Claude works in: the one with Claude's space; otherwise the
/// window in front, which gets it; otherwise a new window. Never a private
/// one: Claude uses the user's accounts.
fn claude_browser(cx: &mut App) -> Option<Entity<Browser>> {
    let browsers = library::browsers(cx);
    if let Some(browser) = browsers.iter().find(|browser| browser.read(cx).claude_space().is_some()) {
        return Some(browser.clone());
    }
    if let Some(front) = library::front_browser(cx).filter(|front| !front.read(cx).is_private()) {
        return Some(front);
    }
    if let Some(other) = browsers.iter().find(|browser| !browser.read(cx).is_private()) {
        return Some(other.clone());
    }
    library::open_new_window(cx);
    library::browsers(cx).into_iter().find(|browser| !browser.read(cx).is_private())
}

/// The window with Claude's space, if one has it.
pub fn space_window(cx: &App) -> Option<Entity<Browser>> {
    library::browsers(cx).into_iter().find(|browser| browser.read(cx).claude_space().is_some())
}

/// The same from inside a window: that window is left out, because GPUI
/// stops the app when an entity being updated is read.
pub fn space_window_besides(this: gpui::EntityId, cx: &App) -> Option<Entity<Browser>> {
    library::browsers(cx)
        .into_iter()
        .filter(|browser| browser.entity_id() != this)
        .find(|browser| browser.read(cx).claude_space().is_some())
}

/// Where a tool's answer goes: the session, and the call's id.
pub struct Reply {
    session: u64,
    id: Value,
}

impl Reply {
    pub fn done(self, result: Value, cx: &mut App) {
        send(self.session, mcp::answer(&self.id, result), cx);
        let link = cx.global_mut::<ClaudeLink>();
        link.calls = link.calls.saturating_sub(1);
        link.last_call = Some(Instant::now());
        // The ring goes out a while after the last answer.
        cx.refresh_windows();
        cx.spawn(async move |cx| {
            cx.background_executor().timer(LINGER + std::time::Duration::from_millis(100)).await;
            cx.update(|cx| cx.refresh_windows());
        })
        .detach();
    }

    pub fn text(self, text: impl Into<String>, cx: &mut App) {
        self.done(mcp::text_result(text), cx);
    }

    pub fn fail(self, text: impl Into<String>, cx: &mut App) {
        self.done(mcp::failure(text), cx);
    }
}

fn send(session: u64, line: String, cx: &App) {
    if let Some(server) = &cx.global::<ClaudeLink>().server {
        server.send(session, line);
    }
}
