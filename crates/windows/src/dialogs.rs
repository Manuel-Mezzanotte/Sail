//! Sail's own questions in Windows' dialogs, owned by the window. Each one
//! starts a moment later (`later`), outside GPUI's update, because a dialog
//! of Windows runs a message loop of its own while it waits.
//!
//! For now they are Windows' message boxes, with its own buttons; Sail's
//! own words on the buttons come with the task dialogs (phase 7 of
//! `docs/PIANO-WINDOWS.md`). «Salva con nome» is Windows' own.

use std::ffi::c_void;
use std::path::{Path, PathBuf};
use std::ptr::NonNull;

use windows::Win32::Foundation::HWND;
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance, CoTaskMemFree, IBindCtx};
use windows::Win32::UI::Shell::{FileSaveDialog, IFileSaveDialog, IShellItem, SHCreateItemFromParsingName, SIGDN_FILESYSPATH};
use windows::Win32::UI::WindowsAndMessaging::{
    IDCANCEL, IDNO, IDOK, IDYES, MB_ICONQUESTION, MB_OKCANCEL, MB_YESNO, MB_YESNOCANCEL, MESSAGEBOX_STYLE, MessageBoxW,
};
use windows::core::HSTRING;

use crate::later::later;

pub use sail_web::Answer;

/// The window a dialog belongs to.
#[derive(Clone, Copy, Debug)]
pub struct HostWindow(HWND);

/// The window of a window's own native view.
pub fn host_window(host: NonNull<c_void>) -> Option<HostWindow> {
    Some(HostWindow(crate::hwnd(host)))
}

fn message_box(window: HWND, title: &str, message: &str, style: MESSAGEBOX_STYLE) -> i32 {
    // SAFETY: the window is Sail's, and the strings live through the call.
    unsafe { MessageBoxW(Some(window), &HSTRING::from(message), &HSTRING::from(title), style) }.0
}

/// A question with one action and Annulla; `done` gets whether the action
/// was chosen.
pub fn confirm_action(window: &HostWindow, title: &str, message: &str, action: &str, done: impl FnOnce(bool) + 'static) {
    let (window, title, message) = (window.0.0 as usize, title.to_string(), format!("{message}\n\nOK: {action}"));
    later(move || done(message_box(HWND(window as *mut c_void), &title, &message, MB_OKCANCEL | MB_ICONQUESTION) == IDOK.0));
}

/// A question with up to three answers; `done` gets the one chosen, `None`
/// if the dialog was closed. With Windows' buttons the answers are said in
/// the message: Sì, No and Annulla stand for them in order.
pub fn choose_among(
    window: &HostWindow,
    title: &str,
    message: &str,
    answers: &[&str],
    done: impl FnOnce(Option<usize>) + 'static,
) {
    let buttons = ["Sì", "No", "Annulla"];
    let legend: Vec<String> =
        answers.iter().zip(buttons).map(|(answer, button)| format!("{button}: {answer}")).collect();
    let style = if answers.len() > 2 { MB_YESNOCANCEL } else { MB_YESNO };
    let (window, title, message) = (window.0.0 as usize, title.to_string(), format!("{message}\n\n{}", legend.join("\n")));
    later(move || {
        let chosen = message_box(HWND(window as *mut c_void), &title, &message, style | MB_ICONQUESTION);
        done(match chosen {
            id if id == IDYES.0 => Some(0),
            id if id == IDNO.0 => Some(1),
            id if id == IDCANCEL.0 && style == MB_YESNOCANCEL => Some(2),
            _ => None,
        });
    });
}

/// Windows' «Salva con nome», starting from `suggested` (its folder and its
/// name): the path chosen, `None` if it was closed. It waits, so it runs
/// from `later`.
pub(crate) fn save_path(owner: HWND, suggested: &Path) -> Option<PathBuf> {
    // SAFETY: Windows' own dialog, owned by Sail's window; the strings live
    // through the calls and the path it returns is freed after reading.
    unsafe {
        let dialog: IFileSaveDialog = CoCreateInstance(&FileSaveDialog, None, CLSCTX_INPROC_SERVER).ok()?;
        if let Some(name) = suggested.file_name() {
            let _ = dialog.SetFileName(&HSTRING::from(name));
        }
        if let Some(folder) = suggested.parent()
            && let Ok(item) = SHCreateItemFromParsingName::<_, _, IShellItem>(&HSTRING::from(folder), None::<&IBindCtx>)
        {
            let _ = dialog.SetFolder(&item);
        }
        dialog.Show(Some(owner)).ok()?;
        let chosen = dialog.GetResult().ok()?.GetDisplayName(SIGDN_FILESYSPATH).ok()?;
        let path = chosen.to_string().ok();
        CoTaskMemFree(Some(chosen.0 as *const c_void));
        path.map(PathBuf::from)
    }
}

/// Keeps `data` as a file, where the author says in «Salva con nome»
/// (starting from the downloads' folder, under the first free name).
pub fn save_data(window: &HostWindow, name: &str, data: Vec<u8>) {
    let suggested = free_name(&crate::downloads_dir(), name);
    let window = window.0.0 as usize;
    later(move || {
        if let Some(path) = save_path(HWND(window as *mut c_void), &suggested) {
            let _ = std::fs::write(path, data);
        }
    });
}

fn free_name(folder: &std::path::Path, name: &str) -> PathBuf {
    let name: String = name.chars().map(|c| if r#"\/:*?"<>|"#.contains(c) { '_' } else { c }).collect();
    let path = folder.join(&name);
    if !path.exists() {
        return path;
    }
    let (stem, extension) = match name.rsplit_once('.') {
        Some((stem, extension)) if !stem.is_empty() => (stem.to_string(), format!(".{extension}")),
        _ => (name.clone(), String::new()),
    };
    (1..)
        .map(|n| folder.join(format!("{stem} ({n}){extension}")))
        .find(|path| !path.exists())
        .unwrap_or(path)
}

/// Asks about a site: `allow` or `deny`. Windows' message box has no box
/// to tick, so the answer is not remembered for now.
pub fn ask(
    host: NonNull<c_void>,
    title: &str,
    message: &str,
    allow: &str,
    deny: &str,
    done: impl FnOnce(Answer) + 'static,
) {
    let window = crate::hwnd(host).0 as usize;
    let (title, message) = (title.to_string(), format!("{message}\n\nSì: {allow}\nNo: {deny}"));
    later(move || {
        let allowed = message_box(HWND(window as *mut c_void), &title, &message, MB_YESNO | MB_ICONQUESTION) == IDYES.0;
        done(Answer { allowed, remember: false });
    });
}
