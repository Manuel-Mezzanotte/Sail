//! The passwords typed in pages, kept in the Mac's keychain (one generic
//! password per site and name, under the service «Sail: <site>»), and
//! filled again when the user picks them.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;

use block2::RcBlock;
use dispatch2::DispatchQueue;
use objc2::rc::Retained;
use objc2::runtime::{AnyClass, AnyObject, Bool};
use objc2::msg_send;
use objc2_foundation::{NSError, NSString};
use security_framework::item::{ItemClass, ItemSearchOptions, Limit};
use security_framework::passwords::{delete_generic_password, get_generic_password, set_generic_password};

#[link(name = "LocalAuthentication", kind = "framework")]
unsafe extern "C" {}

/// `LAPolicyDeviceOwnerAuthentication`: Touch ID, the Apple Watch, or the
/// Mac's password when neither is there.
const DEVICE_OWNER: isize = 2;

/// A question waiting for macOS's answer: the context that asks, and what
/// runs with the answer.
type Asking = (Retained<AnyObject>, Box<dyn FnOnce(bool)>);

thread_local! {
    static NEXT: Cell<u64> = const { Cell::new(1) };
    static ASKING: RefCell<HashMap<u64, Asking>> = RefCell::default();
}

/// Asks the Mac's owner to confirm it is them, as Safari and Chrome do
/// before showing a password: Touch ID, or the Mac's password. `reason`
/// completes macOS's sentence («Sail vuole …»). `done` runs on the main
/// thread with the answer.
pub fn confirm_owner(reason: &str, done: impl FnOnce(bool) + 'static) {
    let Some(class) = AnyClass::get(c"LAContext") else { return done(false) };
    let context: Retained<AnyObject> = unsafe { msg_send![class, new] };
    let id = NEXT.with(|next| next.replace(next.get() + 1));
    // macOS answers on a thread of its own: the answer goes back to the
    // main one, where `done` waits.
    let reply = RcBlock::new(move |success: Bool, _error: *mut NSError| {
        let confirmed = success.as_bool();
        DispatchQueue::main().exec_async(move || {
            if let Some((_, done)) = ASKING.with_borrow_mut(|asking| asking.remove(&id)) {
                done(confirmed);
            }
        });
    });
    ASKING.with_borrow_mut(|asking| asking.insert(id, (context.clone(), Box::new(done))));
    let reason = NSString::from_str(reason);
    let _: () = unsafe { msg_send![&*context, evaluatePolicy: DEVICE_OWNER, localizedReason: &*reason, reply: &*reply] };
}

fn service(host: &str) -> String {
    format!("Sail: {}", host.trim_start_matches("www."))
}

/// Keeps a name and password for a site; says whether it worked.
pub fn save(host: &str, user: &str, password: &str) -> bool {
    set_generic_password(&service(host), user, password.as_bytes()).is_ok()
}

/// The names kept for a site.
pub fn accounts(host: &str) -> Vec<String> {
    let Ok(results) = ItemSearchOptions::new()
        .class(ItemClass::generic_password())
        .service(&service(host))
        .load_attributes(true)
        .limit(Limit::All)
        .search()
    else {
        return Vec::new();
    };
    let mut accounts: Vec<String> = results
        .iter()
        .filter_map(|result| result.simplify_dict())
        .filter_map(|attributes| attributes.get("acct").cloned())
        .collect();
    accounts.sort();
    accounts.dedup();
    accounts
}

/// The password kept for a site and name.
pub fn password(host: &str, user: &str) -> Option<String> {
    let bytes = get_generic_password(&service(host), user).ok()?;
    String::from_utf8(bytes).ok()
}

/// Every site and name Sail keeps a password for, by site.
pub fn all() -> Vec<(String, String)> {
    let Ok(results) = ItemSearchOptions::new().class(ItemClass::generic_password()).load_attributes(true).limit(Limit::All).search() else {
        return Vec::new();
    };
    let mut kept: Vec<(String, String)> = results
        .iter()
        .filter_map(|result| result.simplify_dict())
        .filter_map(|attributes| {
            let site = attributes.get("svce")?.strip_prefix("Sail: ")?.to_string();
            Some((site, attributes.get("acct").cloned().unwrap_or_default()))
        })
        .collect();
    kept.sort();
    kept.dedup();
    kept
}

/// Forgets the password kept for a site and name; says whether it worked.
pub fn forget(host: &str, user: &str) -> bool {
    delete_generic_password(&service(host), user).is_ok()
}
