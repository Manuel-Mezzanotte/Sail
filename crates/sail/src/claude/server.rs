//! The door Sail opens for Claude's bridges: a local socket (the system
//! crate's `claude`), a thread waiting for bridges, and for each bridge one
//! thread reading its lines and one writing the answers. Lines read go to
//! the app's main thread; the app never waits on a socket.

use std::collections::HashMap;
use std::io::{BufRead, BufReader, Write};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, mpsc};

use futures::channel::mpsc::UnboundedSender;

/// What happens at the door, for the main thread.
pub enum Event {
    /// A bridge came in.
    Joined(u64),
    /// A line from a bridge.
    Line(u64, String),
    /// A bridge went away.
    Left(u64),
}

/// Each bridge's way out, and its connection, to close it.
type Clients = Arc<Mutex<HashMap<u64, (mpsc::Sender<String>, platform::claude::Stream)>>>;

pub struct Server {
    path: PathBuf,
    stopped: Arc<AtomicBool>,
    clients: Clients,
}

impl Server {
    /// Opens the door at `path`; what comes in goes to `events`.
    pub fn start(path: PathBuf, events: UnboundedSender<Event>) -> std::io::Result<Server> {
        let listener = platform::claude::listen(&path)?;
        let stopped = Arc::new(AtomicBool::new(false));
        let clients: Clients = Arc::default();
        let (stop, all) = (stopped.clone(), clients.clone());
        std::thread::Builder::new().name("sail-claude-door".into()).spawn(move || {
            let mut next = 1;
            for stream in listener.incoming() {
                if stop.load(Ordering::SeqCst) {
                    break;
                }
                let Ok(stream) = stream else { continue };
                if !platform::claude::same_user(&stream) {
                    continue;
                }
                let id = next;
                next += 1;
                let (Ok(writer), Ok(kept)) = (stream.try_clone(), stream.try_clone()) else { continue };
                let (answers, out) = mpsc::channel::<String>();
                if let Ok(mut clients) = all.lock() {
                    clients.insert(id, (answers, kept));
                }
                let _ = std::thread::Builder::new().name("sail-claude-out".into()).spawn(move || {
                    let mut writer = writer;
                    for line in out {
                        if writer.write_all(line.as_bytes()).and_then(|()| writer.write_all(b"\n")).is_err() {
                            break;
                        }
                    }
                });
                let events = events.clone();
                let _ = std::thread::Builder::new().name("sail-claude-in".into()).spawn(move || {
                    let _ = events.unbounded_send(Event::Joined(id));
                    for line in BufReader::new(stream).lines() {
                        let Ok(line) = line else { break };
                        if line.trim().is_empty() {
                            continue;
                        }
                        if events.unbounded_send(Event::Line(id, line)).is_err() {
                            break;
                        }
                    }
                    let _ = events.unbounded_send(Event::Left(id));
                });
            }
        })?;
        Ok(Server { path, stopped, clients })
    }

    /// Sends a line to a bridge, if it is still there.
    pub fn send(&self, client: u64, line: String) {
        if let Ok(clients) = self.clients.lock()
            && let Some((answers, _)) = clients.get(&client)
        {
            let _ = answers.send(line);
        }
    }

    /// Forgets a bridge that left.
    pub fn forget(&self, client: u64) {
        if let Ok(mut clients) = self.clients.lock()
            && let Some((_, stream)) = clients.remove(&client)
        {
            let _ = stream.shutdown(std::net::Shutdown::Both);
        }
    }

    /// Closes the door and every connection: the bridges see Sail leave.
    pub fn stop(&self) {
        if self.stopped.swap(true, Ordering::SeqCst) {
            return;
        }
        // The waiting thread wakes with one last knock, and sees the stop.
        let _ = platform::claude::connect(&self.path);
        platform::claude::unlisten(&self.path);
        if let Ok(mut clients) = self.clients.lock() {
            for (_, (_, stream)) in clients.drain() {
                let _ = stream.shutdown(std::net::Shutdown::Both);
            }
        }
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        self.stop();
    }
}
