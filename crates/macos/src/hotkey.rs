//! A shortcut that works from every app of the Mac: ⌘⇧Space brings Sail
//! forward with its launcher. Carbon's hot keys need no accessibility
//! permission; macOS delivers them to Sail on the main thread.

use std::cell::RefCell;
use std::ffi::c_void;

#[repr(C)]
struct EventTypeSpec {
    event_class: u32,
    event_kind: u32,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct EventHotKeyId {
    signature: u32,
    id: u32,
}

type EventHandler = extern "C" fn(*mut c_void, *mut c_void, *mut c_void) -> i32;

#[link(name = "Carbon", kind = "framework")]
unsafe extern "C" {
    fn GetApplicationEventTarget() -> *mut c_void;
    fn InstallEventHandler(
        target: *mut c_void,
        handler: EventHandler,
        count: u32,
        types: *const EventTypeSpec,
        user_data: *mut c_void,
        out: *mut *mut c_void,
    ) -> i32;
    fn RegisterEventHotKey(
        key_code: u32,
        modifiers: u32,
        id: EventHotKeyId,
        target: *mut c_void,
        options: u32,
        out: *mut *mut c_void,
    ) -> i32;
}

/// `'keyb'`, and its hot key pressed.
const KEYBOARD: u32 = u32::from_be_bytes(*b"keyb");
const HOT_KEY_PRESSED: u32 = 5;
/// The space bar, and ⌘ with ⇧.
const SPACE: u32 = 49;
const COMMAND: u32 = 1 << 8;
const SHIFT: u32 = 1 << 9;

thread_local! {
    static PRESSED: RefCell<Option<Box<dyn Fn()>>> = const { RefCell::new(None) };
}

extern "C" fn on_hot_key(_: *mut c_void, _: *mut c_void, _: *mut c_void) -> i32 {
    PRESSED.with_borrow(|pressed| {
        if let Some(pressed) = pressed {
            pressed();
        }
    });
    0
}

/// Calls `pressed` when ⌘⇧Space is pressed anywhere. False when another
/// app already holds the shortcut.
pub fn register_launcher(pressed: impl Fn() + 'static) -> bool {
    PRESSED.with_borrow_mut(|slot| *slot = Some(Box::new(pressed)));
    let types = [EventTypeSpec { event_class: KEYBOARD, event_kind: HOT_KEY_PRESSED }];
    let mut handler = std::ptr::null_mut();
    let mut hot_key = std::ptr::null_mut();
    // SAFETY: plain Carbon calls on the main thread, with pointers that
    // live through them.
    unsafe {
        let target = GetApplicationEventTarget();
        if InstallEventHandler(target, on_hot_key, 1, types.as_ptr(), std::ptr::null_mut(), &mut handler) != 0 {
            return false;
        }
        let id = EventHotKeyId { signature: u32::from_be_bytes(*b"sail"), id: 1 };
        RegisterEventHotKey(SPACE, COMMAND | SHIFT, id, target, 0, &mut hot_key) == 0
    }
}
