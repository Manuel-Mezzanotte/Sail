//! Sail's own questions in Windows' dialogs, owned by the window. Each one
//! starts a moment later (`later`), outside GPUI's update, because a dialog
//! of Windows runs a message loop of its own while it waits.
//!
//! They are Windows' task dialogs, with Sail's own words on the buttons and
//! the box to remember a site's answer; Windows' message box stands in if
//! a task dialog cannot open. «Salva con nome» is Windows' own.

use std::ffi::c_void;
use std::path::{Path, PathBuf};
use std::ptr::NonNull;

use windows::Win32::Foundation::HWND;
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance, CoTaskMemFree, IBindCtx};
use windows::Win32::UI::Controls::{
    TASKDIALOG_BUTTON, TASKDIALOGCONFIG, TDF_ALLOW_DIALOG_CANCELLATION, TDF_POSITION_RELATIVE_TO_WINDOW, TaskDialogIndirect,
};
use windows::Win32::UI::Shell::{FileSaveDialog, IFileSaveDialog, IShellItem, SHCreateItemFromParsingName, SIGDN_FILESYSPATH};
use windows::Win32::UI::WindowsAndMessaging::{
    IDCANCEL, IDNO, IDOK, IDYES, MB_ICONQUESTION, MB_OKCANCEL, MB_YESNO, MB_YESNOCANCEL, MESSAGEBOX_STYLE, MessageBoxW,
};
use windows::core::{BOOL, HSTRING, PCWSTR};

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

/// The first button's number in a task dialog; the others follow.
const FIRST_BUTTON: i32 = 100;

/// A task dialog over `window`: the question, its explanation, Sail's
/// buttons, and a box to tick when `remember` names one. Gives the button
/// chosen (`None` if the dialog was closed) and the box, or `Err` when a
/// task dialog cannot open here.
fn task_dialog(window: HWND, title: &str, message: &str, buttons: &[&str], remember: Option<&str>) -> Result<(Option<usize>, bool), ()> {
    let wide = |text: &str| text.encode_utf16().chain([0]).collect::<Vec<u16>>();
    let (caption, title, message) = (wide("Sail"), wide(title), wide(message));
    let labels: Vec<Vec<u16>> = buttons.iter().map(|label| wide(label)).collect();
    let choices: Vec<TASKDIALOG_BUTTON> = labels
        .iter()
        .enumerate()
        .map(|(index, label)| TASKDIALOG_BUTTON { nButtonID: FIRST_BUTTON + index as i32, pszButtonText: PCWSTR(label.as_ptr()) })
        .collect();
    let remember = remember.map(wide);
    let config = TASKDIALOGCONFIG {
        cbSize: std::mem::size_of::<TASKDIALOGCONFIG>() as u32,
        hwndParent: window,
        dwFlags: TDF_ALLOW_DIALOG_CANCELLATION | TDF_POSITION_RELATIVE_TO_WINDOW,
        pszWindowTitle: PCWSTR(caption.as_ptr()),
        pszMainInstruction: PCWSTR(title.as_ptr()),
        pszContent: PCWSTR(message.as_ptr()),
        cButtons: choices.len() as u32,
        pButtons: choices.as_ptr(),
        nDefaultButton: FIRST_BUTTON,
        pszVerificationText: remember.as_ref().map_or(PCWSTR::null(), |text| PCWSTR(text.as_ptr())),
        ..Default::default()
    };
    let (mut chosen, mut ticked) = (0, BOOL::default());
    // SAFETY: the dialog's strings and buttons live through the call, which
    // waits for the answer; the window is Sail's.
    unsafe { TaskDialogIndirect(&config, Some(&mut chosen), None, Some(&mut ticked)) }.map_err(|_| ())?;
    let index = usize::try_from(chosen - FIRST_BUTTON).ok().filter(|index| *index < buttons.len());
    Ok((index, ticked.as_bool()))
}

/// A question with one action and Annulla; `done` gets whether the action
/// was chosen.
pub fn confirm_action(window: &HostWindow, title: &str, message: &str, action: &str, done: impl FnOnce(bool) + 'static) {
    let (window, title, message, action) = (window.0.0 as usize, title.to_string(), message.to_string(), action.to_string());
    later(move || {
        let window = HWND(window as *mut c_void);
        let chosen = match task_dialog(window, &title, &message, &[&action, "Annulla"], None) {
            Ok((chosen, _)) => chosen == Some(0),
            Err(()) => message_box(window, &title, &format!("{message}\n\nOK: {action}"), MB_OKCANCEL | MB_ICONQUESTION) == IDOK.0,
        };
        done(chosen);
    });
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
    let answers: Vec<String> = answers.iter().map(|answer| answer.to_string()).collect();
    let (window, title, message) = (window.0.0 as usize, title.to_string(), message.to_string());
    later(move || {
        let window = HWND(window as *mut c_void);
        let labels: Vec<&str> = answers.iter().map(String::as_str).collect();
        if let Ok((chosen, _)) = task_dialog(window, &title, &message, &labels, None) {
            return done(chosen);
        }
        // Windows' message box: Sì, No and Annulla stand for the answers.
        let buttons = ["Sì", "No", "Annulla"];
        let legend: Vec<String> = answers.iter().zip(buttons).map(|(answer, button)| format!("{button}: {answer}")).collect();
        let style = if answers.len() > 2 { MB_YESNOCANCEL } else { MB_YESNO };
        let chosen = message_box(window, &title, &format!("{message}\n\n{}", legend.join("\n")), style | MB_ICONQUESTION);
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

/// Asks about a site: `allow` or `deny`, and whether to remember the answer
/// for the site.
pub fn ask(
    host: NonNull<c_void>,
    title: &str,
    message: &str,
    allow: &str,
    deny: &str,
    done: impl FnOnce(Answer) + 'static,
) {
    let window = crate::hwnd(host).0 as usize;
    let (title, message, allow, deny) = (title.to_string(), message.to_string(), allow.to_string(), deny.to_string());
    later(move || {
        let window = HWND(window as *mut c_void);
        let answer = match task_dialog(window, &title, &message, &[&allow, &deny], Some("Ricorda la scelta per questo sito")) {
            Ok((chosen, remember)) => Answer { allowed: chosen == Some(0), remember: remember && chosen.is_some() },
            Err(()) => Answer {
                allowed: message_box(window, &title, &format!("{message}\n\nSì: {allow}\nNo: {deny}"), MB_YESNO | MB_ICONQUESTION) == IDYES.0,
                remember: false,
            },
        };
        done(answer);
    });
}
