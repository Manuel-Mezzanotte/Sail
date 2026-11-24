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

/// Converts a filter list into WebKit's rule lists, as JSON arrays ready to
/// compile. Rules WebKit cannot compile (non-ASCII text) are left out, since
/// a single bad rule would make WebKit refuse the whole list.
pub fn to_webkit_rules(list: &str) -> Vec<String> {
    let mut set = FilterSet::new(true);
    set.add_filter_list(list.to_string(), ParseOptions::default());
    let Ok((rules, _)) = set.into_content_blocking() else {
        return Vec::new();
    };
    let rules: Vec<String> = rules
        .iter()
        .filter_map(|rule| serde_json::to_string(rule).ok())
        .filter(|rule| rule.is_ascii())
        .collect();
    rules
        .chunks(MAX_RULES_PER_LIST)
        .map(|chunk| format!("[{}]", chunk.join(",")))
        .collect()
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
        let lists = to_webkit_rules("||ads.example.com^\nexample.org##.banner\n");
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
    fn an_empty_list_gives_no_rules() {
        let lists = to_webkit_rules("! only a comment\n");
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
