//! Running something a moment later, from Windows' own message loop: what
//! the Mac does with a sheet's completion. A dialog of Windows runs a loop
//! of its own while it waits, and GPUI must not be in the middle of an
//! update when that loop draws its windows, so dialogs start from here.

use std::cell::RefCell;
use std::collections::HashMap;

use windows::Win32::Foundation::HWND;
use windows::Win32::UI::WindowsAndMessaging::{KillTimer, SetTimer};

thread_local! {
    static WAITING: RefCell<HashMap<usize, Box<dyn FnOnce()>>> = RefCell::new(HashMap::new());
}

/// Runs `work` on the main thread once the current message is handled.
pub fn later(work: impl FnOnce() + 'static) {
    after(0, work);
}

/// Runs `work` on the main thread in `millis` milliseconds.
pub fn after(millis: u32, work: impl FnOnce() + 'static) {
    // SAFETY: a thread timer with a callback; the id it returns is the key.
    let id = unsafe { SetTimer(None, 0, millis, Some(fire)) };
    if id == 0 {
        work();
        return;
    }
    WAITING.with_borrow_mut(|waiting| waiting.insert(id, Box::new(work)));
}

unsafe extern "system" fn fire(_: HWND, _: u32, id: usize, _: u32) {
    // SAFETY: the timer is ours, and fires once.
    let _ = unsafe { KillTimer(None, id) };
    if let Some(work) = WAITING.with_borrow_mut(|waiting| waiting.remove(&id)) {
        work();
    }
}
