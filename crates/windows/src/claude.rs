//! Claude's way to the open Sail: not yet on Windows. There it will be a
//! named pipe (phase 4 of `docs/PIANO-CLAUDE.md`); until then the door stays
//! shut and the settings say so.

use std::io;
use std::path::{Path, PathBuf};

/// A connection to Claude's bridge.
pub struct Stream;

/// Sail's door for Claude's bridge.
pub struct Listener;

impl io::Read for Stream {
    fn read(&mut self, _: &mut [u8]) -> io::Result<usize> {
        Err(unsupported())
    }
}

impl io::Write for Stream {
    fn write(&mut self, _: &[u8]) -> io::Result<usize> {
        Err(unsupported())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl Stream {
    pub fn try_clone(&self) -> io::Result<Stream> {
        Err(unsupported())
    }

    pub fn shutdown(&self, _: std::net::Shutdown) -> io::Result<()> {
        Ok(())
    }
}

impl Listener {
    pub fn incoming(&self) -> std::iter::Empty<io::Result<Stream>> {
        std::iter::empty()
    }
}

fn unsupported() -> io::Error {
    io::Error::new(io::ErrorKind::Unsupported, "Claude non si collega ancora a Sail su Windows")
}

pub fn socket_path(data_dir: &Path) -> PathBuf {
    data_dir.join("claude")
}

pub fn listen(_: &Path) -> io::Result<Listener> {
    Err(unsupported())
}

pub fn unlisten(_: &Path) {}

pub fn connect(_: &Path) -> io::Result<Stream> {
    Err(unsupported())
}

pub fn same_user(_: &Stream) -> bool {
    false
}

pub fn open_sail() -> io::Result<()> {
    Err(unsupported())
}

pub fn bridge_command() -> Option<PathBuf> {
    std::env::current_exe().ok()
}

pub fn claude_cli() -> Option<PathBuf> {
    None
}

pub fn claude_desktop_config() -> Option<PathBuf> {
    None
}

pub fn claude_home() -> Option<PathBuf> {
    std::env::var_os("USERPROFILE").map(PathBuf::from)
}
