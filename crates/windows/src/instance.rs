//! One Sail per data folder. A Sail started while another runs on the same
//! data (an address opened by another app, the taskbar's «Nuova finestra»)
//! hands its arguments to it and ends: Windows starts a program again for
//! each, where macOS would tell the one already open.
//!
//! The one open has a window that only hears messages, named after its
//! data folder; the arguments arrive as `WM_COPYDATA`.

use std::cell::RefCell;

use windows::Win32::Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::DataExchange::COPYDATASTRUCT;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::{
    AllowSetForegroundWindow, CreateWindowExW, DefWindowProcW, FindWindowExW, GetWindowThreadProcessId, HWND_MESSAGE,
    RegisterClassW, SendMessageW, WINDOW_EX_STYLE, WINDOW_STYLE, WM_COPYDATA, WNDCLASSW,
};
use windows::core::{HSTRING, w};

/// What marks Sail's own messages among `WM_COPYDATA`'s.
const SAIL_ARGUMENTS: usize = 0x5A11;

/// What hears a later Sail's arguments.
type Heard = Box<dyn Fn(Vec<String>)>;

thread_local! {
    static HEARD: RefCell<Option<Heard>> = RefCell::new(None);
}

fn name(key: &str) -> HSTRING {
    HSTRING::from(format!("Sail {key}"))
}

/// Hands `arguments` to the Sail already open on the data `key`, if there
/// is one; says whether it did.
pub fn hand_to_running(key: &str, arguments: &[String]) -> bool {
    // SAFETY: a window of another Sail's, found by its class and name; the
    // bytes live through the call, which waits for the answer.
    unsafe {
        let Ok(running) = FindWindowExW(Some(HWND_MESSAGE), None, w!("SailInstance"), &name(key)) else { return false };
        let mut process = 0;
        GetWindowThreadProcessId(running, Some(&mut process));
        // The one open may come forward: it was asked by the user's click.
        let _ = AllowSetForegroundWindow(process);
        let bytes = arguments.join("\0").into_bytes();
        let data = COPYDATASTRUCT { dwData: SAIL_ARGUMENTS, cbData: bytes.len() as u32, lpData: bytes.as_ptr() as *mut _ };
        SendMessageW(running, WM_COPYDATA, None, Some(LPARAM(&raw const data as isize)));
    }
    true
}

/// Hears the arguments of the Sails started later on the data `key`.
pub fn hear_later_starts(key: &str, heard: impl Fn(Vec<String>) + 'static) {
    HEARD.with_borrow_mut(|kept| *kept = Some(Box::new(heard)));
    // SAFETY: a window class and a window of Sail's own, on the main
    // thread, which hears its messages through GPUI's loop.
    unsafe {
        let Ok(module) = GetModuleHandleW(None) else { return };
        let instance = HINSTANCE(module.0);
        let class = WNDCLASSW { lpfnWndProc: Some(heard_proc), hInstance: instance, lpszClassName: w!("SailInstance"), ..Default::default() };
        RegisterClassW(&class);
        let _ = CreateWindowExW(
            WINDOW_EX_STYLE::default(),
            w!("SailInstance"),
            &name(key),
            WINDOW_STYLE::default(),
            0,
            0,
            0,
            0,
            Some(HWND_MESSAGE),
            None,
            Some(instance),
            None,
        );
    }
}

unsafe extern "system" fn heard_proc(window: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if message == WM_COPYDATA {
        // SAFETY: Windows hands the data alive for the length of the call.
        let data = unsafe { &*(lparam.0 as *const COPYDATASTRUCT) };
        if data.dwData == SAIL_ARGUMENTS {
            let bytes = if data.lpData.is_null() {
                &[][..]
            } else {
                // SAFETY: as above, `cbData` bytes at `lpData`.
                unsafe { std::slice::from_raw_parts(data.lpData as *const u8, data.cbData as usize) }
            };
            let text = String::from_utf8_lossy(bytes);
            let arguments: Vec<String> = text.split('\0').filter(|argument| !argument.is_empty()).map(str::to_string).collect();
            // A moment later: the other Sail waits for the answer.
            crate::later::later(move || {
                HEARD.with_borrow(|heard| {
                    if let Some(heard) = heard {
                        heard(arguments);
                    }
                });
            });
            return LRESULT(1);
        }
    }
    // SAFETY: every other message as Windows handles it.
    unsafe { DefWindowProcW(window, message, wparam, lparam) }
}
