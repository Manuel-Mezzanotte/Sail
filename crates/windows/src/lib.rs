//! Sail on Windows: the web pages, one WebView2 per tab placed inside the
//! window that GPUI draws, and everything else Sail asks of Windows.
//!
//! WebView2 (Edge's engine, part of Windows) draws and runs the pages; this
//! crate creates the views, moves them, and turns what they report into
//! `sail_web`'s events. The app uses it as `platform`, with the same names
//! as the crate for the Mac (`sail-macos`).
//!
//! What is not done yet answers as if there were nothing to do (no
//! extensions, no passwords kept): the phases of `docs/PIANO-WINDOWS.md`
//! fill it in.
//!
//! On any other system the crate is empty, so the whole workspace still
//! builds there.
#![cfg(windows)]

pub mod claude;
mod devtools;
pub mod dialogs;
mod downloads;
pub mod extensions;
pub mod files;
pub mod hotkey;
pub mod images;
mod instance;
pub mod keys;
mod later;
pub mod overlays;
mod page;
pub mod passwords;
pub mod processes;
mod rules;
pub mod system;

use std::ffi::c_void;
use std::ptr::NonNull;
use std::rc::Rc;

pub use downloads::{Download, downloads_dir, resume_download, set_ask_where, set_download_folder};
pub use page::{
    NewPage, WebView, fetch_bytes, fetch_text, focus_host, forget_private_store, new_profile_id, opt_out_of_restoration,
    refresh_cursor, set_focus, set_navigation_options,
};
pub use rules::{RuleList, RuleSource, compile_rules, look_up_rules, prepare_rules, remove_rules};
pub use sail_web::{
    Certificate, Cookie, PermissionRequest, ResourceEvent, Secret, Security, parse_login, parse_media,
    parse_message, scripts,
};

/// Something a page did, with Windows' own downloads, new pages and
/// extension requests.
pub type WebEvent = sail_web::WebEvent<Download, NewPage, extensions::Asked>;

/// Where a view sends its events.
pub type Sink = Rc<dyn Fn(WebEvent)>;

/// The window's own native window, from GPUI's handle: the `HWND` GPUI
/// draws in, parent of the pages and owner of Sail's dialogs and overlays.
pub fn host_of(handle: raw_window_handle::RawWindowHandle) -> Option<NonNull<c_void>> {
    match handle {
        raw_window_handle::RawWindowHandle::Win32(win32) => NonNull::new(win32.hwnd.get() as *mut c_void),
        _ => None,
    }
}

/// A native window from the pointer the app passes around.
pub(crate) fn hwnd(host: NonNull<c_void>) -> windows::Win32::Foundation::HWND {
    windows::Win32::Foundation::HWND(host.as_ptr())
}

/// A program of Windows started without a console window flashing.
pub(crate) fn quiet(program: impl AsRef<std::ffi::OsStr>) -> std::process::Command {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let mut command = std::process::Command::new(program);
    command.creation_flags(CREATE_NO_WINDOW);
    command
}

/// One of Windows' own programs, in `System32`.
pub(crate) fn system32(program: &str) -> std::path::PathBuf {
    let root = std::env::var_os("SystemRoot").unwrap_or_else(|| "C:\\Windows".into());
    std::path::PathBuf::from(root).join("System32").join(program)
}
