//! The passwords typed in pages, kept in the Mac's keychain (one generic
//! password per site and name, under the service «Sail: <site>»), and
//! filled again when the user picks them.

use security_framework::item::{ItemClass, ItemSearchOptions, Limit};
use security_framework::passwords::{get_generic_password, set_generic_password};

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
