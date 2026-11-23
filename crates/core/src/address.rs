//! What the address bar opens: a web address as written, or a search.

use url::Url;

/// Where a search goes; the words are appended, encoded.
pub const SEARCH_URL: &str = "https://www.google.com/search?q=";

/// Schemes taken as they are. Anything else that parses as a URL, like
/// `localhost:3000`, is really a host with a port.
const KNOWN_SCHEMES: &[&str] = &["http", "https", "file", "about", "data"];

/// Turns what was typed into the address to open, or `None` for nothing.
pub fn resolve(input: &str) -> Option<String> {
    let text = input.trim();
    if text.is_empty() {
        return None;
    }
    if let Ok(url) = Url::parse(text)
        && KNOWN_SCHEMES.contains(&url.scheme())
    {
        return Some(url.into());
    }
    if looks_like_host(text) {
        let scheme = if is_local(text) { "http" } else { "https" };
        if let Ok(url) = Url::parse(&format!("{scheme}://{text}")) {
            return Some(url.into());
        }
    }
    let words: String = url::form_urlencoded::byte_serialize(text.as_bytes()).collect();
    Some(format!("{SEARCH_URL}{words}"))
}

/// A single word with a dot in its host part (`example.com/page`), or a
/// local address.
fn looks_like_host(text: &str) -> bool {
    if text.chars().any(char::is_whitespace) {
        return false;
    }
    if is_local(text) {
        return true;
    }
    let host = text.split(['/', '?', '#']).next().unwrap_or_default();
    let host = host.rsplit_once(':').map_or(host, |(name, port)| {
        if port.chars().all(|c| c.is_ascii_digit()) { name } else { host }
    });
    host.contains('.')
        && !host.starts_with('.')
        && !host.ends_with('.')
        && host
            .chars()
            .all(|c| c.is_alphanumeric() || c == '.' || c == '-')
}

fn is_local(text: &str) -> bool {
    let host = text.split(['/', ':', '?', '#']).next().unwrap_or_default();
    host == "localhost" || host.ends_with(".localhost") || host.starts_with("127.")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_full_addresses() {
        assert_eq!(
            resolve("https://example.com/a?b=1").as_deref(),
            Some("https://example.com/a?b=1")
        );
        assert_eq!(resolve("about:blank").as_deref(), Some("about:blank"));
    }

    #[test]
    fn adds_https_to_bare_hosts() {
        assert_eq!(resolve("example.com").as_deref(), Some("https://example.com/"));
        assert_eq!(
            resolve("  netflix.com/browse ").as_deref(),
            Some("https://netflix.com/browse")
        );
        assert_eq!(
            resolve("sub.domain.it:8443/x").as_deref(),
            Some("https://sub.domain.it:8443/x")
        );
    }

    #[test]
    fn local_addresses_use_http() {
        assert_eq!(
            resolve("localhost:3000").as_deref(),
            Some("http://localhost:3000/")
        );
        assert_eq!(
            resolve("127.0.0.1:8080/api").as_deref(),
            Some("http://127.0.0.1:8080/api")
        );
    }

    #[test]
    fn searches_everything_else() {
        assert_eq!(
            resolve("ricetta tiramisù").as_deref(),
            Some("https://www.google.com/search?q=ricetta+tiramis%C3%B9")
        );
        assert_eq!(
            resolve("rust").as_deref(),
            Some("https://www.google.com/search?q=rust")
        );
        assert_eq!(
            resolve("what is 2.5").as_deref(),
            Some("https://www.google.com/search?q=what+is+2.5")
        );
        assert_eq!(
            resolve("a&b").as_deref(),
            Some("https://www.google.com/search?q=a%26b")
        );
    }

    #[test]
    fn empty_opens_nothing() {
        assert_eq!(resolve("   "), None);
    }
}
