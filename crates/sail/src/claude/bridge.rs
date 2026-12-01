//! The bridge Claude starts: `sail --mcp`, with no window. It speaks MCP
//! with Claude on standard input and output, one JSON message per line.
//!
//! The handshake and the list of tools it answers by itself, so Claude sees
//! Sail's tools even with Sail closed. Each tool call goes to the open Sail
//! through its door (`server.rs`); with Sail closed, the bridge opens it
//! first, if the connection is on in its settings. Standard output carries
//! only messages; notes go to standard error, which Claude keeps in a log.

use std::collections::HashSet;
use std::io::{BufRead, BufReader, Write};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use sail_core::mcp::{self, Message};
use serde_json::{Value, json};

/// How long the bridge waits for a Sail it opened to open its door.
const OPENING: Duration = Duration::from_secs(25);

type Out = Arc<Mutex<std::io::Stdout>>;

pub fn run() {
    let out: Out = Arc::new(Mutex::new(std::io::stdout()));
    let data = crate::paths::data_dir();
    let path = platform::claude::socket_path(&data);
    let mut link: Option<Link> = None;
    // What Sail is told when the bridge reaches it: who is calling.
    let mut hello = mcp::notification("sail/hello", json!({ "client": "Claude" }));
    for line in std::io::stdin().lock().lines() {
        let Ok(line) = line else { break };
        if line.trim().is_empty() {
            continue;
        }
        match mcp::parse(&line) {
            Err(error) => write(&out, &error),
            Ok(Message::Response) => {}
            Ok(Message::Notification { method, .. }) => {
                // A call Claude gave up on: Sail may stop waiting for it.
                if method == "notifications/cancelled"
                    && let Some(link) = link.as_mut()
                {
                    link.send(&line);
                }
            }
            Ok(Message::Request { id, method, params }) => match method.as_str() {
                "initialize" => {
                    write(&out, &mcp::answer(&id, mcp::initialize_result(&params, env!("CARGO_PKG_VERSION"))));
                    hello = mcp::notification("sail/hello", json!({ "client": mcp::client_name(&params) }));
                    // With Sail open, it sees Claude arrive at once.
                    link = Link::open(&path, &hello, out.clone()).ok();
                }
                "ping" => write(&out, &mcp::answer(&id, json!({}))),
                "tools/list" => write(&out, &mcp::answer(&id, mcp::tools())),
                "tools/call" => {
                    if !link.as_ref().is_some_and(Link::alive) {
                        link = match reach(&path, &data, &hello, &out) {
                            Ok(reached) => Some(reached),
                            Err(why) => {
                                write(&out, &mcp::answer(&id, mcp::failure(why)));
                                continue;
                            }
                        };
                    }
                    let Some(reached) = link.as_mut() else { continue };
                    reached.expect(&id);
                    if !reached.send(&line) {
                        reached.unexpect(&id);
                        write(&out, &mcp::answer(&id, mcp::failure("Sail closed before answering.")));
                        link = None;
                    }
                }
                _ => write(&out, &mcp::error(&id, mcp::METHOD_NOT_FOUND, "Method not found")),
            },
        }
    }
}

/// One message to Claude.
fn write(out: &Out, line: &str) {
    if let Ok(mut out) = out.lock() {
        let _ = out.write_all(line.as_bytes());
        let _ = out.write_all(b"\n");
        let _ = out.flush();
    }
}

/// The open Sail, or Sail opened now: a connection, or why there is none,
/// in words for Claude.
fn reach(path: &Path, data: &Path, hello: &str, out: &Out) -> Result<Link, String> {
    if let Ok(link) = Link::open(path, hello, out.clone()) {
        return Ok(link);
    }
    if !connection_on(data) {
        return Err("Sail's connection with Claude is off. The user can turn it on in Sail: Settings, Claude.".into());
    }
    platform::claude::open_sail().map_err(|error| format!("Sail could not be opened: {error}"))?;
    let start = Instant::now();
    while start.elapsed() < OPENING {
        std::thread::sleep(Duration::from_millis(250));
        if let Ok(link) = Link::open(path, hello, out.clone()) {
            return Ok(link);
        }
    }
    Err("Sail did not answer. Is its connection with Claude on (Sail: Settings, Claude)?".into())
}

/// The connection is on in Sail's settings, read from their file: Sail is
/// closed, and a Sail that opens with it off never opens its door.
fn connection_on(data: &Path) -> bool {
    std::fs::read_to_string(data.join("settings.json"))
        .ok()
        .and_then(|text| serde_json::from_str::<Value>(&text).ok())
        .and_then(|settings| settings.get("claude").and_then(Value::as_bool))
        .unwrap_or(false)
}

/// A connection to the open Sail. A thread passes Sail's answers on to
/// Claude; when Sail goes, the calls still waiting are answered for it.
struct Link {
    stream: platform::claude::Stream,
    alive: Arc<AtomicBool>,
    /// The ids of the calls Sail has not answered yet, as JSON.
    waiting: Arc<Mutex<HashSet<String>>>,
}

impl Link {
    fn open(path: &Path, hello: &str, out: Out) -> std::io::Result<Link> {
        let stream = platform::claude::connect(path)?;
        let reader = stream.try_clone()?;
        let alive = Arc::new(AtomicBool::new(true));
        let waiting: Arc<Mutex<HashSet<String>>> = Arc::default();
        let (still, pending) = (alive.clone(), waiting.clone());
        std::thread::Builder::new().name("sail-bridge-in".into()).spawn(move || {
            for line in BufReader::new(reader).lines() {
                let Ok(line) = line else { break };
                if let Ok(message) = serde_json::from_str::<Value>(&line)
                    && let Some(id) = message.get("id")
                    && let Ok(mut pending) = pending.lock()
                {
                    pending.remove(&id.to_string());
                }
                write(&out, &line);
            }
            still.store(false, Ordering::SeqCst);
            let left: Vec<String> = pending.lock().map(|mut pending| pending.drain().collect()).unwrap_or_default();
            for id in left {
                let id: Value = serde_json::from_str(&id).unwrap_or(Value::Null);
                write(&out, &mcp::answer(&id, mcp::failure("Sail closed before answering.")));
            }
        })?;
        let mut link = Link { stream, alive, waiting };
        link.send(hello);
        Ok(link)
    }

    fn alive(&self) -> bool {
        self.alive.load(Ordering::SeqCst)
    }

    fn expect(&self, id: &Value) {
        if let Ok(mut waiting) = self.waiting.lock() {
            waiting.insert(id.to_string());
        }
    }

    fn unexpect(&self, id: &Value) {
        if let Ok(mut waiting) = self.waiting.lock() {
            waiting.remove(&id.to_string());
        }
    }

    fn send(&mut self, line: &str) -> bool {
        self.stream.write_all(line.as_bytes()).and_then(|()| self.stream.write_all(b"\n")).is_ok()
    }
}
