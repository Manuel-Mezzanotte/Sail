//! A shortcut that works from every program of Windows: Ctrl+Maiusc+Spazio
//! brings Sail forward with its launcher. Windows tells a window of Sail's
//! own (`RegisterHotKey`): one that only hears messages, never shown.

use std::cell::RefCell;

use windows::Win32::Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Input::KeyboardAndMouse::{MOD_CONTROL, MOD_NOREPEAT, MOD_SHIFT, RegisterHotKey, VK_SPACE};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, HWND_MESSAGE, RegisterClassW, WINDOW_EX_STYLE, WINDOW_STYLE, WM_HOTKEY, WNDCLASSW,
};
use windows::core::w;

thread_local! {
    static PRESSED: RefCell<Option<Box<dyn Fn()>>> = RefCell::new(None);
}

/// The launcher's number among Sail's shortcuts.
const LAUNCHER: i32 = 1;

/// Registers the launcher's keys; says whether they were free.
pub fn register_launcher(pressed: impl Fn() + 'static) -> bool {
    // SAFETY: a window class and a window of Sail's own, on the main
    // thread, which hears the shortcut through GPUI's message loop.
    unsafe {
        let Ok(module) = GetModuleHandleW(None) else { return false };
        let instance = HINSTANCE(module.0);
        let class = WNDCLASSW { lpfnWndProc: Some(heard), hInstance: instance, lpszClassName: w!("SailHotKey"), ..Default::default() };
        RegisterClassW(&class);
        let Ok(window) = CreateWindowExW(
            WINDOW_EX_STYLE::default(),
            w!("SailHotKey"),
            w!(""),
            WINDOW_STYLE::default(),
            0,
            0,
            0,
            0,
            Some(HWND_MESSAGE),
            None,
            Some(instance),
            None,
        ) else {
            return false;
        };
        if RegisterHotKey(Some(window), LAUNCHER, MOD_CONTROL | MOD_SHIFT | MOD_NOREPEAT, u32::from(VK_SPACE.0)).is_err() {
            return false;
        }
    }
    PRESSED.with_borrow_mut(|kept| *kept = Some(Box::new(pressed)));
    true
}

unsafe extern "system" fn heard(window: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if message == WM_HOTKEY && wparam.0 == LAUNCHER as usize {
        PRESSED.with_borrow(|pressed| {
            if let Some(pressed) = pressed {
                pressed();
            }
        });
        return LRESULT(0);
    }
    // SAFETY: every other message as Windows handles it.
    unsafe { DefWindowProcW(window, message, wparam, lparam) }
}
