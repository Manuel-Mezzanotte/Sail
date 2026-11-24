//! Sail's own links, for Raycast, Alfred and Shortcuts:
//!
//! - `sail://open?url=<address>` opens a page (only http and https);
//! - `sail://search?q=<words>` searches with the chosen engine;
//! - `sail://space?name=<name>` shows a space of the window in front;
//! - `sail://new` opens the command bar for a new tab.

use url::Url;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SailLink {
    Open(String),
    Search(String),
    Space(String),
    NewTab,
}

/// What a `sail://` link asks, or `None` for anything else.
pub fn parse(link: &str) -> Option<SailLink> {
    let url = Url::parse(link).ok()?;
    if url.scheme() != "sail" {
        return None;
    }
    let value = |key: &str| url.query_pairs().find(|(name, _)| name == key).map(|(_, value)| value.into_owned());
    match url.host_str()? {
        "open" => {
            let address = value("url")?;
            let page = Url::parse(&address).ok()?;
            matches!(page.scheme(), "http" | "https").then_some(SailLink::Open(address))
        }
        "search" => value("q").filter(|words| !words.trim().is_empty()).map(SailLink::Search),
        "space" => value("name").map(SailLink::Space),
        "new" => Some(SailLink::NewTab),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_links_say_what_they_ask() {
        assert_eq!(parse("sail://open?url=https%3A%2F%2Fexample.com%2F"), Some(SailLink::Open("https://example.com/".into())));
        assert_eq!(parse("sail://open?url=file%3A%2F%2F%2Fetc%2Fpasswd"), None);
        assert_eq!(parse("sail://search?q=meteo%20roma"), Some(SailLink::Search("meteo roma".into())));
        assert_eq!(parse("sail://space?name=Lavoro"), Some(SailLink::Space("Lavoro".into())));
        assert_eq!(parse("sail://new"), Some(SailLink::NewTab));
        assert_eq!(parse("https://example.com/"), None);
        assert_eq!(parse("sail://delete-everything"), None);
    }
}
