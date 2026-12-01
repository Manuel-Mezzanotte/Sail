//! Claude's way to the open Sail on the Mac: a Unix socket in the user's own
//! temporary folder (`/var/folders/…/T`, closed to the other accounts of the
//! Mac), how the bridge opens Sail when it is closed, and where the `claude`
//! program is.

use std::ffi::{c_char, c_int};
use std::io;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

pub use std::os::unix::net::{UnixListener as Listener, UnixStream as Stream};

unsafe extern "C" {
    fn confstr(name: c_int, buffer: *mut c_char, length: usize) -> usize;
    fn getpeereid(socket: c_int, uid: *mut u32, gid: *mut u32) -> c_int;
    fn getuid() -> u32;
}

/// `_CS_DARWIN_USER_TEMP_DIR`, from `<unistd.h>`.
const USER_TEMP_DIR: c_int = 65537;

/// The user's own temporary folder: the same for every process of the user,
/// whatever `TMPDIR` says (Claude may set its own).
fn user_temp_dir() -> PathBuf {
    let mut buffer = vec![0u8; 1024];
    // SAFETY: the buffer is as long as said; confstr writes a C string.
    let length = unsafe { confstr(USER_TEMP_DIR, buffer.as_mut_ptr().cast(), buffer.len()) };
    if length > 1 && length <= buffer.len() {
        buffer.truncate(length - 1);
        if let Ok(text) = String::from_utf8(buffer) {
            return PathBuf::from(text);
        }
    }
    std::env::temp_dir()
}

/// Where the Sail using `data_dir` waits for Claude's bridge.
pub fn socket_path(data_dir: &Path) -> PathBuf {
    user_temp_dir().join(sail_core::mcp::socket_name(&data_dir.to_string_lossy()))
}

/// Opens the door: only this account may connect. A socket left by a Sail
/// that closed badly, where nobody answers, is replaced.
pub fn listen(path: &Path) -> io::Result<Listener> {
    if path.exists() && Stream::connect(path).is_err() {
        std::fs::remove_file(path)?;
    }
    let listener = Listener::bind(path)?;
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600))?;
    Ok(listener)
}

/// Closes the door: the socket's file goes.
pub fn unlisten(path: &Path) {
    let _ = std::fs::remove_file(path);
}

pub fn connect(path: &Path) -> io::Result<Stream> {
    Stream::connect(path)
}

/// The process at the other end belongs to this user.
pub fn same_user(stream: &Stream) -> bool {
    use std::os::fd::AsRawFd;
    let (mut uid, mut gid) = (u32::MAX, u32::MAX);
    // SAFETY: a connected Unix socket and two places to write.
    let read = unsafe { getpeereid(stream.as_raw_fd(), &mut uid, &mut gid) };
    // SAFETY: always succeeds.
    read == 0 && uid == unsafe { getuid() }
}

/// Opens Sail for the bridge, behind the app in front: the app the bridge
/// belongs to, with `open -g`; a build outside an app (development) starts
/// again by itself, with the same environment (`SAIL_DATA_DIR`).
pub fn open_sail() -> io::Result<()> {
    let program = std::env::current_exe()?;
    let bundle = program
        .ancestors()
        .find(|folder| folder.extension().is_some_and(|extension| extension == "app"))
        .map(Path::to_path_buf);
    match bundle {
        Some(bundle) => {
            std::process::Command::new("/usr/bin/open").arg("-g").arg(bundle).status()?;
        }
        None => {
            std::process::Command::new(program)
                .stdin(std::process::Stdio::null())
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .spawn()?;
        }
    }
    Ok(())
}

/// The command Claude runs to reach Sail: this very program with `--mcp`.
pub fn bridge_command() -> Option<PathBuf> {
    std::env::current_exe().ok()
}

/// The `claude` program, where its installer puts it or in the usual
/// folders: an app opened from the Finder does not get the shell's `PATH`.
pub fn claude_cli() -> Option<PathBuf> {
    let home = std::env::var_os("HOME").map(PathBuf::from)?;
    let mut places = vec![
        home.join(".local/bin/claude"),
        home.join(".claude/local/claude"),
        PathBuf::from("/opt/homebrew/bin/claude"),
        PathBuf::from("/usr/local/bin/claude"),
    ];
    if let Some(path) = std::env::var_os("PATH") {
        places.extend(std::env::split_paths(&path).map(|folder| folder.join("claude")));
    }
    places.into_iter().find(|place| place.is_file())
}

/// The Claude app's own settings, where its chat finds local servers.
pub fn claude_desktop_config() -> Option<PathBuf> {
    let home = std::env::var_os("HOME").map(PathBuf::from)?;
    Some(home.join("Library/Application Support/Claude/claude_desktop_config.json"))
}

/// Where Claude Code keeps its settings: `~/.claude.json` and `~/.claude/`.
pub fn claude_home() -> Option<PathBuf> {
    std::env::var_os("HOME").map(PathBuf::from)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_socket_lives_in_the_users_own_temporary_folder() {
        let path = socket_path(Path::new("/tmp/trial"));
        assert!(path.starts_with(user_temp_dir()));
        // A Unix socket's address holds 104 bytes on the Mac.
        assert!(path.as_os_str().len() < 104, "{path:?}");
    }

    #[test]
    fn only_this_user_gets_in() {
        let folder = user_temp_dir().join(format!("sail-claude-test-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let path = folder.join("s.sock");
        let listener = listen(&path).unwrap();
        let mode = std::fs::metadata(&path).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600);
        let client = connect(&path).unwrap();
        let (server, _) = listener.accept().unwrap();
        assert!(same_user(&server));
        drop(client);
        // A socket nobody answers on is replaced.
        drop(listener);
        drop(server);
        let again = listen(&path);
        assert!(again.is_ok());
        unlisten(&path);
        assert!(!path.exists());
        let _ = std::fs::remove_dir(&folder);
    }
}
