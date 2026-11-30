//! The passwords typed in pages, kept in Windows' Credential Manager: one
//! generic credential per site and name, named «Sail: <site> <name>» (the
//! name in its own field too), and filled again when the user picks them.
//! Windows keeps them encrypted for the user's account, as the Mac's
//! keychain does.

use windows::Win32::Foundation::FILETIME;
use windows::Win32::Security::Credentials::{
    CRED_FLAGS, CRED_PERSIST_LOCAL_MACHINE, CRED_TYPE_GENERIC, CREDENTIALW, CredDeleteW, CredEnumerateW, CredFree,
    CredReadW, CredWriteW,
};
use windows::core::{HSTRING, PWSTR};

const PREFIX: &str = "Sail: ";

/// Asks the PC's owner to confirm it is them before a password shows. Not
/// yet on Windows (Windows Hello will ask here): until then the answer is
/// yes, as before.
pub fn confirm_owner(_reason: &str, done: impl FnOnce(bool) + 'static) {
    done(true);
}

fn site(host: &str) -> &str {
    host.trim_start_matches("www.")
}

fn target(host: &str, user: &str) -> HSTRING {
    HSTRING::from(format!("{PREFIX}{} {user}", site(host)))
}

fn text(value: PWSTR) -> String {
    // SAFETY: Windows' own strings, ended by zero, or null.
    if value.is_null() { String::new() } else { unsafe { value.to_string() }.unwrap_or_default() }
}

/// Keeps a name and password for a site; says whether it worked.
pub fn save(host: &str, user: &str, password: &str) -> bool {
    let mut name = target(host, user).to_string().encode_utf16().chain([0]).collect::<Vec<u16>>();
    let mut account = user.encode_utf16().chain([0]).collect::<Vec<u16>>();
    let secret = password.as_bytes();
    let credential = CREDENTIALW {
        Flags: CRED_FLAGS(0),
        Type: CRED_TYPE_GENERIC,
        TargetName: PWSTR(name.as_mut_ptr()),
        CredentialBlobSize: secret.len() as u32,
        CredentialBlob: secret.as_ptr() as *mut u8,
        Persist: CRED_PERSIST_LOCAL_MACHINE,
        UserName: PWSTR(account.as_mut_ptr()),
        LastWritten: FILETIME::default(),
        ..Default::default()
    };
    // SAFETY: the credential's strings and bytes live through the call.
    unsafe { CredWriteW(&credential, 0) }.is_ok()
}

/// Every credential of Sail's whose name starts with `filter`'s words,
/// as site and name.
fn listed(filter: &str) -> Vec<(String, String)> {
    let mut found = Vec::new();
    let mut count = 0;
    let mut list = std::ptr::null_mut();
    // SAFETY: Windows writes the list and its length; it is read in its
    // bounds and freed once.
    unsafe {
        if CredEnumerateW(&HSTRING::from(filter), None, &mut count, &mut list).is_err() {
            return found;
        }
        for index in 0..count as usize {
            let credential = &**list.add(index);
            let name = text(credential.TargetName);
            let Some(rest) = name.strip_prefix(PREFIX) else { continue };
            let host = rest.split(' ').next().unwrap_or_default().to_string();
            found.push((host, text(credential.UserName)));
        }
        CredFree(list as *const _);
    }
    found
}

/// The names kept for a site.
pub fn accounts(host: &str) -> Vec<String> {
    let mut accounts: Vec<String> = listed(&format!("{PREFIX}{} *", site(host))).into_iter().map(|(_, user)| user).collect();
    accounts.sort();
    accounts.dedup();
    accounts
}

/// The password kept for a site and name.
pub fn password(host: &str, user: &str) -> Option<String> {
    let mut credential = std::ptr::null_mut::<CREDENTIALW>();
    // SAFETY: Windows writes the credential; read once, then freed.
    unsafe {
        CredReadW(&target(host, user), CRED_TYPE_GENERIC, None, &mut credential).ok()?;
        let found = &*credential;
        let bytes = std::slice::from_raw_parts(found.CredentialBlob, found.CredentialBlobSize as usize);
        let password = String::from_utf8(bytes.to_vec()).ok();
        CredFree(credential as *const _);
        password
    }
}

/// Every site and name Sail keeps a password for, by site.
pub fn all() -> Vec<(String, String)> {
    let mut all = listed(&format!("{PREFIX}*"));
    all.sort();
    all
}

/// Forgets the password kept for a site and name; says whether it worked.
pub fn forget(host: &str, user: &str) -> bool {
    // SAFETY: the name lives through the call.
    unsafe { CredDeleteW(&target(host, user), CRED_TYPE_GENERIC, None) }.is_ok()
}
