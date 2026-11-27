//! Ads and trackers blocked inside WebKit itself.
//!
//! The filter lists (EasyList and friends) are converted by Brave's
//! `adblock` crate into WebKit's content blocker rules. WebKit compiles them
//! once into its own bytecode and applies them in its network process, so
//! blocking costs the pages nothing: no script, no request seen by Sail.

use adblock::lists::{FilterSet, ParseOptions};

/// A filter list Sail downloads and keeps up to date.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FilterSource {
    /// A short name, used for the cached file and WebKit's identifiers.
    pub name: &'static str,
    pub url: &'static str,
    /// Cookie banners and other annoyances, not ads: blocked only when
    /// the user wants it.
    pub annoyance: bool,
}

/// Ads, trackers, and the Italian sites EasyList does not cover.
pub const FILTER_SOURCES: &[FilterSource] = &[
    FilterSource {
        name: "easylist",
        url: "https://easylist.to/easylist/easylist.txt",
        annoyance: false,
    },
    FilterSource {
        name: "easyprivacy",
        url: "https://easylist.to/easylist/easyprivacy.txt",
        annoyance: false,
    },
    FilterSource {
        name: "easylist-italy",
        url: "https://easylist-downloads.adblockplus.org/easylistitaly.txt",
        annoyance: false,
    },
    FilterSource {
        name: "easylist-cookie",
        url: "https://secure.fanboy.co.nz/fanboy-cookiemonster.txt",
        annoyance: true,
    },
    FilterSource {
        name: "fanboy-annoyance",
        url: "https://easylist.to/easylist/fanboy-annoyance.txt",
        annoyance: true,
    },
];

/// WebKit refuses a list over 150,000 rules; this leaves room.
const MAX_RULES_PER_LIST: usize = 100_000;

/// Bumped whenever the conversion changes, so lists WebKit compiled the old
/// way are compiled again.
const CONVERSION: &str = "2";

/// Converts a filter list into WebKit's rule lists, as JSON arrays ready to
/// compile. Rules WebKit cannot compile (non-ASCII text) are left out, since
/// a single bad rule would make WebKit refuse the whole list.
///
/// For the annoyance lists the rules that hide elements on **every** site
/// are left out too: WebKit turns them into a style sheet with tens of
/// thousands of selectors in every page, about 160 MB more per page with
/// the two lists (measured on YouTube, 27 November 2026). Their rules for
/// named sites and the requests they block stay.
pub fn to_webkit_rules(source: &FilterSource, list: &str) -> Vec<String> {
    let mut set = FilterSet::new(true);
    set.add_filter_list(list.to_string(), ParseOptions::default());
    let Ok((rules, _)) = set.into_content_blocking() else {
        return Vec::new();
    };
    let rules: Vec<String> = rules
        .iter()
        .filter(|rule| !(source.annoyance && hides_everywhere(rule)))
        .filter_map(|rule| serde_json::to_string(rule).ok())
        .filter(|rule| rule.is_ascii())
        .collect();
    rules
        .chunks(MAX_RULES_PER_LIST)
        .map(|chunk| format!("[{}]", chunk.join(",")))
        .collect()
}

/// A rule that hides elements on any site, rather than on named ones.
fn hides_everywhere(rule: &adblock::content_blocking::CbRule) -> bool {
    matches!(rule.action.typ, adblock::content_blocking::CbType::CssDisplayNone)
        && rule.trigger.if_domain.as_ref().is_none_or(Vec::is_empty)
}

/// What WebKit compiled for a list: its text and the way it was converted.
pub fn list_fingerprint(source: &FilterSource, text: &str) -> String {
    fingerprint(&format!("{CONVERSION}\n{}\n{text}", source.annoyance))
}

/// A stable fingerprint of a compiled list's source, so an unchanged list is
/// never compiled twice: FNV-1a, 64 bits, in hex.
pub fn fingerprint(text: &str) -> String {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in text.bytes() {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(0x0100_0000_01b3);
    }
    format!("{hash:016x}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn network_and_element_rules_become_webkit_rules() {
        let lists = to_webkit_rules(&FILTER_SOURCES[0], "||ads.example.com^\nexample.org##.banner\n");
        assert_eq!(lists.len(), 1);
        let rules: serde_json::Value = serde_json::from_str(&lists[0]).unwrap();
        let rules = rules.as_array().unwrap();
        assert!(rules.iter().any(|rule| {
            rule["action"]["type"] == "block"
                && rule["trigger"]["url-filter"]
                    .as_str()
                    .is_some_and(|filter| filter.contains("ads\\.example\\.com"))
        }));
        assert!(rules.iter().any(|rule| {
            rule["action"]["type"] == "css-display-none" && rule["action"]["selector"] == ".banner"
        }));
    }

    #[test]
    fn annoyance_lists_hide_only_on_named_sites() {
        let annoyances = FILTER_SOURCES.iter().find(|source| source.annoyance).unwrap();
        let text = "##.cookie-banner\nexample.org##.newsletter\n||consent.example.com^\n";
        let lists = to_webkit_rules(annoyances, text);
        let rules: serde_json::Value = serde_json::from_str(&lists[0]).unwrap();
        let selectors: Vec<&str> = rules
            .as_array()
            .unwrap()
            .iter()
            .filter(|rule| rule["action"]["type"] == "css-display-none")
            .filter_map(|rule| rule["action"]["selector"].as_str())
            .collect();
        assert_eq!(selectors, [".newsletter"]);
        assert!(rules.as_array().unwrap().iter().any(|rule| rule["action"]["type"] == "block"));
        // The same rules in an ad list keep the site-wide one.
        let ads = to_webkit_rules(&FILTER_SOURCES[0], text);
        assert!(ads[0].contains(".cookie-banner"));
    }

    #[test]
    fn the_conversion_counts_in_the_fingerprint() {
        let ads = &FILTER_SOURCES[0];
        let annoyances = FILTER_SOURCES.iter().find(|source| source.annoyance).unwrap();
        assert_ne!(list_fingerprint(ads, "x"), fingerprint("x"));
        assert_ne!(list_fingerprint(ads, "x"), list_fingerprint(annoyances, "x"));
    }

    #[test]
    fn an_empty_list_gives_no_rules() {
        let lists = to_webkit_rules(&FILTER_SOURCES[0], "! only a comment\n");
        let total: usize = lists
            .iter()
            .map(|list| {
                serde_json::from_str::<serde_json::Value>(list).unwrap().as_array().unwrap().len()
            })
            .sum();
        assert_eq!(total, 0);
    }

    #[test]
    fn fingerprints_follow_the_text() {
        assert_eq!(fingerprint("a"), fingerprint("a"));
        assert_ne!(fingerprint("a"), fingerprint("b"));
        assert_eq!(fingerprint("").len(), 16);
    }
}
