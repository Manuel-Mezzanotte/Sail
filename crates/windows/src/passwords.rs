//! The passwords typed in pages. On Windows they will be kept in the
//! Credential Manager, under «Sail: <site>» as on the Mac (phase 7 of
//! `docs/PIANO-WINDOWS.md`); until then Sail keeps none.

/// Keeps a name and password for a site; says whether it worked.
pub fn save(_host: &str, _user: &str, _password: &str) -> bool {
    false
}

/// The names kept for a site.
pub fn accounts(_host: &str) -> Vec<String> {
    Vec::new()
}

/// The password kept for a site and name.
pub fn password(_host: &str, _user: &str) -> Option<String> {
    None
}

/// Every site and name Sail keeps a password for, by site.
pub fn all() -> Vec<(String, String)> {
    Vec::new()
}

/// Forgets the password kept for a site and name; says whether it worked.
pub fn forget(_host: &str, _user: &str) -> bool {
    false
}
