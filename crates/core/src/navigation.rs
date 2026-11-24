//! What Sail does with an address before and after loading it: links that
//! belong to other apps, tracking parameters, the move to https, and the
//! page shown when loading fails.

use url::Url;

/// Schemes a page may load; the others (`mailto:`, `tel:`, `zoommtg:`…)
/// belong to other apps and go to macOS.
pub fn is_web_scheme(scheme: &str) -> bool {
    matches!(
        scheme,
        "http" | "https" | "file" | "about" | "data" | "blob" | "javascript" | "webkit-extension"
    )
}

/// Parameters added to links only to follow people from site to site.
const TRACKING: &[&str] = &[
    "fbclid", "gclid", "dclid", "gbraid", "wbraid", "msclkid", "mc_cid", "mc_eid", "igshid",
    "yclid", "twclid", "ttclid", "_hsenc", "_hsmi", "mkt_tok", "oly_anon_id", "oly_enc_id",
    "vero_id", "rb_clickid", "s_cid", "ref_src",
];

/// The address without its tracking parameters (`utm_*`, `fbclid`,
/// `gclid`…), or `None` when it has none.
pub fn strip_tracking(address: &str) -> Option<String> {
    let mut url = Url::parse(address).ok()?;
    if !matches!(url.scheme(), "http" | "https") || url.query().is_none() {
        return None;
    }
    let tracking = |key: &str| {
        let key = key.to_ascii_lowercase();
        key.starts_with("utm_") || TRACKING.contains(&key.as_str())
    };
    let pairs: Vec<(String, String)> = url.query_pairs().map(|(key, value)| (key.into_owned(), value.into_owned())).collect();
    if !pairs.iter().any(|(key, _)| tracking(key)) {
        return None;
    }
    let kept: Vec<&(String, String)> = pairs.iter().filter(|(key, _)| !tracking(key)).collect();
    if kept.is_empty() {
        url.set_query(None);
    } else {
        url.query_pairs_mut().clear().extend_pairs(kept.iter().map(|(key, value)| (key, value)));
    }
    Some(url.into())
}

/// The https address to try instead of an `http` one: not for local
/// addresses, plain IP addresses, or hosts known to have no https.
pub fn https_upgrade(address: &str, http_only: &[String]) -> Option<String> {
    let mut url = Url::parse(address).ok()?;
    if url.scheme() != "http" {
        return None;
    }
    let host = url.host_str()?.to_string();
    let local = host == "localhost"
        || host.ends_with(".local")
        || host.ends_with(".localhost")
        || host.ends_with(".test")
        || !host.contains('.')
        || host.parse::<std::net::IpAddr>().is_ok()
        || host.starts_with('[');
    if local || http_only.contains(&host) || url.port().is_some() {
        return None;
    }
    url.set_scheme("https").ok()?;
    Some(url.into())
}

/// The kinds of failure Sail explains.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Failure {
    Offline,
    NotFound,
    TimedOut,
    Refused,
    Certificate,
    Other,
}

impl Failure {
    /// From an error code of `NSURLErrorDomain`.
    pub fn from_code(code: i64) -> Self {
        match code {
            -1009 | -1018 | -1020 => Self::Offline,
            -1003 | -1006 => Self::NotFound,
            -1001 => Self::TimedOut,
            -1004 | -1005 => Self::Refused,
            -1206..=-1200 => Self::Certificate,
            _ => Self::Other,
        }
    }

    /// Whether the https a link was moved to may be the cause: then the
    /// plain http address is tried.
    pub fn may_be_https(self) -> bool {
        matches!(self, Self::Refused | Self::Certificate | Self::TimedOut | Self::Other)
    }
}

/// The page shown in place of one that would not load, in Sail's colors.
/// `Riprova` loads the address again; for a certificate it also offers to
/// go on, through `sail-allow-certificate:`, which Sail catches.
pub fn error_page(failure: Failure, address: &str, detail: &str) -> String {
    let host = Url::parse(address)
        .ok()
        .and_then(|url| url.host_str().map(str::to_string))
        .unwrap_or_else(|| address.to_string());
    let (title, message) = match failure {
        Failure::Offline => ("Non sei connesso a internet", "Controlla il Wi‑Fi o il cavo, poi riprova.".to_string()),
        Failure::NotFound => ("Il sito non si trova", format!("Non esiste un server con il nome «{host}». Controlla l'indirizzo.")),
        Failure::TimedOut => ("Il sito non risponde", format!("«{host}» ci sta mettendo troppo a rispondere.")),
        Failure::Refused => ("Il sito non accetta la connessione", format!("«{host}» non risponde, o ha chiuso la connessione.")),
        Failure::Certificate => ("La connessione non è sicura", format!("Il certificato di «{host}» non è valido: qualcuno potrebbe fingersi quel sito. Vai avanti solo se sai di cosa si tratta.")),
        Failure::Other => ("Impossibile aprire la pagina", format!("«{host}» non si è aperto.")),
    };
    let address_html = escape(address);
    let go_on = if failure == Failure::Certificate {
        format!(r#"<a class="secondary" href="sail-allow-certificate:{address_html}">Continua lo stesso</a>"#)
    } else {
        String::new()
    };
    format!(
        r#"<!doctype html><html lang="it"><meta charset="utf-8"><meta name="color-scheme" content="dark">
<title>{title}</title>
<style>
html{{background:#0b1426;color:#e8ecf4;font:15px -apple-system,system-ui,sans-serif;height:100%}}
body{{margin:0;height:100%;display:flex;align-items:center;justify-content:center}}
main{{max-width:460px;padding:32px;text-align:center}}
h1{{font-size:22px;font-weight:600;margin:0 0 10px}}
p{{color:#9aa6bd;line-height:1.5;margin:0 0 6px}}
.detail{{font-size:12px;color:#5f6b82;margin-top:14px}}
nav{{margin-top:26px;display:flex;gap:10px;justify-content:center}}
a{{padding:8px 18px;border-radius:9px;text-decoration:none;color:#fff;background:#3b6df0}}
a.secondary{{background:rgba(255,255,255,.08);color:#c8d0e0}}
</style>
<main><h1>{title}</h1><p>{message}</p><p class="detail">{detail}</p>
<nav><a href="{address_html}">Riprova</a>{go_on}</nav></main></html>"#,
        message = escape(&message),
        detail = escape(detail),
    )
}

fn escape(text: &str) -> String {
    text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn links_of_other_apps_leave_the_page() {
        assert!(is_web_scheme("https"));
        assert!(!is_web_scheme("mailto"));
        assert!(!is_web_scheme("zoommtg"));
    }

    #[test]
    fn tracking_parameters_go_and_the_rest_stays() {
        assert_eq!(
            strip_tracking("https://shop.it/item?id=4&utm_source=news&fbclid=abc").as_deref(),
            Some("https://shop.it/item?id=4")
        );
        assert_eq!(strip_tracking("https://a.it/?gclid=1").as_deref(), Some("https://a.it/"));
        assert_eq!(strip_tracking("https://a.it/?q=utm"), None);
        assert_eq!(strip_tracking("https://a.it/path"), None);
    }

    #[test]
    fn plain_http_moves_to_https_except_at_home() {
        assert_eq!(https_upgrade("http://example.com/a?b", &[]).as_deref(), Some("https://example.com/a?b"));
        assert_eq!(https_upgrade("http://192.168.1.1/", &[]), None);
        assert_eq!(https_upgrade("http://printer.local/", &[]), None);
        assert_eq!(https_upgrade("http://localhost:3000/", &[]), None);
        assert_eq!(https_upgrade("http://old.it/", &["old.it".into()]), None);
        assert_eq!(https_upgrade("https://example.com/", &[]), None);
    }

    #[test]
    fn the_error_page_explains_and_escapes() {
        assert_eq!(Failure::from_code(-1009), Failure::Offline);
        assert_eq!(Failure::from_code(-1202), Failure::Certificate);
        let page = error_page(Failure::Certificate, "https://bad.example/<x>", "");
        assert!(page.contains("sail-allow-certificate:https://bad.example/&lt;x&gt;"));
        assert!(!error_page(Failure::NotFound, "https://nope.example/", "").contains("Continua lo stesso"));
    }
}
