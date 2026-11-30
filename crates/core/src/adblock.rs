//! Ads and trackers blocked inside the engine: WebKit's content blockers on
//! the Mac, Brave's engine checking each request on Windows (`Blocker`).
//!
//! The filter lists (EasyList and friends) are converted by Brave's
//! `adblock` crate into WebKit's content blocker rules. WebKit compiles them
//! once into its own bytecode and applies them in its network process, so
//! blocking costs the pages nothing: no script, no request seen by Sail.
//!
//! The rules that hide elements on every site (`##.ad`) are not left to
//! that conversion, which loses their exceptions: `@@||mail.google.com^
//! $generichide` (no such rules on Gmail, which they would empty) and
//! `site#@#.ad` (which it even turned into one more rule that hides). The
//! simple ones, a class or an id (96% of EasyList's), are Sail's
//! ([`GenericHides`]): the page says which classes and ids it has, and only
//! those are hidden, instead of a style sheet of 13,000 selectors in every
//! page. The others go to WebKit in a list of their own, which ends by
//! ignoring them on the sites their lists exempt (`generic_rules`).

use std::collections::{HashMap, HashSet};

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
const CONVERSION: &str = "3";

/// Converts a filter list into WebKit's rule lists, as JSON arrays ready to
/// compile. Rules WebKit cannot compile (non-ASCII text) are left out, since
/// a single bad rule would make WebKit refuse the whole list.
///
/// For the annoyance lists the rules that hide elements on **every** site
/// are left out: WebKit turns them into a style sheet with tens of
/// thousands of selectors in every page, about 160 MB more per page with
/// the two lists (measured on YouTube, 27 November 2026). Their rules for
/// named sites and the requests they block stay.
///
/// For the other lists those rules leave the conversion: the simple ones
/// are Sail's ([`GenericHides`]), the rest come last, in a list of their own
/// that knows their exceptions ([`generic_rules`]).
pub fn to_webkit_rules(source: &FilterSource, list: &str) -> Vec<String> {
    let text = if source.annoyance { list.to_string() } else { without_generic_hiding(list) };
    let mut set = FilterSet::new(true);
    set.add_filter_list(text, ParseOptions::default());
    let Ok((rules, _)) = set.into_content_blocking() else {
        return Vec::new();
    };
    let rules: Vec<String> = rules
        .iter()
        .filter(|rule| !(source.annoyance && hides_everywhere(rule)))
        .filter_map(|rule| serde_json::to_string(rule).ok())
        .filter(|rule| rule.is_ascii())
        .collect();
    let mut lists: Vec<String> = rules.chunks(MAX_RULES_PER_LIST).map(|chunk| format!("[{}]", chunk.join(","))).collect();
    if !source.annoyance
        && let Some(generic) = generic_rules(list)
    {
        lists.push(generic);
    }
    lists
}

/// One line of a filter list, as far as hiding elements goes.
#[derive(Debug, PartialEq)]
enum Line<'a> {
    /// `sites##selector`: hide, on the sites named (on every site when none
    /// is, or when all are `~` exceptions).
    Hide { sites: Vec<&'a str>, selector: &'a str },
    /// `sites#@#selector`: do not hide that selector on these sites.
    Unhide { sites: Vec<&'a str>, selector: &'a str },
    /// `@@…$generichide`: no rule that hides on every site, on these pages.
    GenericHide(Page),
    Other,
}

/// Pages a `$generichide` exception names.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Page {
    /// `||gmail.com^`: the site and its subdomains.
    Site(String),
    /// `://localhost:`: any address with this in it.
    Containing(String),
}

impl Page {
    fn matches(&self, url: &str, host: &str) -> bool {
        match self {
            Self::Site(site) => on_site(host, site),
            Self::Containing(part) => url.contains(part.as_str()),
        }
    }
}

/// Whether `host` is `site` or one of its subdomains.
fn on_site(host: &str, site: &str) -> bool {
    host == site || host.strip_suffix(site).is_some_and(|rest| rest.ends_with('.'))
}

/// The sites before `##` or `#@#`.
fn sites(text: &str) -> Vec<&str> {
    text.split(',').map(str::trim).filter(|site| !site.is_empty()).collect()
}

fn read_line(line: &str) -> Line<'_> {
    let line = line.trim();
    if line.is_empty() || line.starts_with('!') || line.starts_with('[') {
        return Line::Other;
    }
    if let Some(rule) = line.strip_prefix("@@") {
        let (pattern, options) = rule.rsplit_once('$').unwrap_or((rule, ""));
        let exempts = options.split(',').any(|option| matches!(option, "generichide" | "ghide" | "elemhide" | "ehide"));
        if !exempts || pattern.is_empty() {
            return Line::Other;
        }
        if let Some(site) = pattern.strip_prefix("||") {
            let site = site.split(['^', '/', ':', '*', '|']).next().unwrap_or_default().to_ascii_lowercase();
            return if site.is_empty() { Line::Other } else { Line::GenericHide(Page::Site(site)) };
        }
        return Line::GenericHide(Page::Containing(pattern.trim_start_matches('|').to_string()));
    }
    if let Some((before, selector)) = line.split_once("#@#") {
        return Line::Unhide { sites: sites(before), selector };
    }
    if let Some((before, selector)) = line.split_once("##") {
        // A network rule never has `##`; scriptlets and procedural rules
        // (`#$#`, `#?#`, `:-abp-…`) are not plain selectors.
        if selector.is_empty() || selector.contains(":-abp-") || selector.starts_with('+') || before.contains(['/', '$', '|']) {
            return Line::Other;
        }
        return Line::Hide { sites: sites(before), selector };
    }
    Line::Other
}

/// Whether a `##` rule hides on every site: no site, or only exceptions.
fn everywhere(sites: &[&str]) -> bool {
    sites.iter().all(|site| site.starts_with('~'))
}

/// A selector that is only a class or an id: `.banner-ad`, `#ad_top`.
fn simple(selector: &str) -> Option<(bool, &str)> {
    let (is_class, name) = match selector.as_bytes().first()? {
        b'.' => (true, &selector[1..]),
        b'#' => (false, &selector[1..]),
        _ => return None,
    };
    let plain = !name.is_empty() && name.bytes().all(|byte| byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'_');
    plain.then_some((is_class, name))
}

/// The list without what Brave's conversion gets wrong: the rules that hide
/// on every site and every `#@#` exception (which it turns into one more
/// rule that hides, on every other site).
fn without_generic_hiding(list: &str) -> String {
    let mut kept = String::with_capacity(list.len());
    for line in list.lines() {
        let drop = match read_line(line) {
            Line::Hide { sites, .. } => everywhere(&sites),
            Line::Unhide { .. } => true,
            _ => false,
        };
        if !drop {
            kept.push_str(line);
            kept.push('\n');
        }
    }
    kept
}

/// The rules of a list that hide on every site but are not a class or an id
/// (`a[href^="https://ad.doubleclick.net/"]`), for WebKit, in a list of
/// their own:
/// - each with the sites where it must not hide (`~site##…`, `site#@#…`);
/// - then a rule that ignores them all on the pages `$generichide` names.
///   It can only stand in a list of their own: it ignores every rule before
///   it in its list, and in the main list those block the ads' requests.
///
/// `None` when the list has no such rule.
fn generic_rules(list: &str) -> Option<String> {
    let mut selectors: Vec<&str> = Vec::new();
    let mut unhidden: HashMap<&str, Vec<String>> = HashMap::new();
    let mut pages: Vec<Page> = Vec::new();
    for line in list.lines() {
        match read_line(line) {
            Line::Hide { sites, selector } if everywhere(&sites) && simple(selector).is_none() => {
                selectors.push(selector);
                let entry = unhidden.entry(selector).or_default();
                entry.extend(sites.iter().map(|site| site.trim_start_matches('~').to_ascii_lowercase()));
            }
            Line::Unhide { sites, selector } => {
                let entry = unhidden.entry(selector).or_default();
                entry.extend(sites.iter().filter(|site| !site.starts_with('~')).map(|site| site.to_ascii_lowercase()));
            }
            Line::GenericHide(page) => pages.push(page),
            _ => {}
        }
    }
    if selectors.is_empty() {
        return None;
    }
    // Brave's conversion still judges which selectors WebKit can take.
    let text: String = selectors.iter().map(|selector| format!("##{selector}\n")).collect();
    let mut set = FilterSet::new(true);
    set.add_filter_list(text, ParseOptions::default());
    let (rules, _) = set.into_content_blocking().ok()?;
    let mut json: Vec<serde_json::Value> = Vec::new();
    for mut rule in rules {
        let Some(selector) = rule.action.selector.clone() else { continue };
        if let Some(sites) = unhidden.get(selector.as_str()).filter(|sites| !sites.is_empty()) {
            let mut unless: Vec<String> = sites.iter().map(|site| format!("*{site}")).collect();
            unless.sort();
            unless.dedup();
            rule.trigger.unless_domain = Some(unless);
        }
        if let Ok(value) = serde_json::to_value(&rule) {
            json.push(value);
        }
    }
    let mut sites: Vec<String> = pages
        .iter()
        .filter_map(|page| match page {
            Page::Site(site) => Some(format!("*{site}")),
            Page::Containing(_) => None,
        })
        .collect();
    sites.sort();
    sites.dedup();
    if !sites.is_empty() {
        json.push(serde_json::json!({
            "trigger": { "url-filter": ".*", "if-domain": sites },
            "action": { "type": "ignore-previous-rules" },
        }));
    }
    for page in &pages {
        if let Page::Containing(part) = page {
            json.push(serde_json::json!({
                "trigger": { "url-filter": regex_text(part) },
                "action": { "type": "ignore-previous-rules" },
            }));
        }
    }
    let text = serde_json::to_string(&json).ok()?;
    text.is_ascii().then_some(text)
}

/// Text as a regular expression that matches it as it is.
fn regex_text(text: &str) -> String {
    let mut escaped = String::with_capacity(text.len() * 2);
    for character in text.chars() {
        if "\\.*+?()[]{}|^$".contains(character) {
            escaped.push('\\');
        }
        escaped.push(character);
    }
    escaped
}

/// The rules that hide a class or an id on every site, with their
/// exceptions, for hiding in a page only what it has: the page's script
/// says which classes and ids appear, and Sail answers with the ones to
/// hide. Made from the ad lists' text (not the annoyances').
#[derive(Debug, Default)]
pub struct GenericHides {
    classes: HashSet<String>,
    ids: HashSet<String>,
    /// `site#@#.class`: the sites where a class or an id stays.
    unhidden: HashMap<String, Vec<String>>,
    /// `$generichide`: pages where nothing of this kind is hidden.
    exempt: Vec<Page>,
}

impl GenericHides {
    /// The rules of these lists.
    pub fn from_lists<'a>(lists: impl IntoIterator<Item = &'a str>) -> Self {
        let mut hides = Self::default();
        for list in lists {
            hides.add_list(list);
        }
        hides
    }

    fn add_list(&mut self, list: &str) {
        for line in list.lines() {
            match read_line(line) {
                Line::Hide { sites, selector } if everywhere(&sites) => {
                    let Some((is_class, name)) = simple(selector) else { continue };
                    if is_class {
                        self.classes.insert(name.to_string());
                    } else {
                        self.ids.insert(name.to_string());
                    }
                    if !sites.is_empty() {
                        let entry = self.unhidden.entry(selector.to_string()).or_default();
                        entry.extend(sites.iter().map(|site| site.trim_start_matches('~').to_ascii_lowercase()));
                    }
                }
                Line::Unhide { sites, selector } if simple(selector).is_some() => {
                    let entry = self.unhidden.entry(selector.to_string()).or_default();
                    if sites.is_empty() {
                        // Unhidden everywhere: as if the rule were not there.
                        entry.push(String::new());
                    }
                    entry.extend(sites.iter().filter(|site| !site.starts_with('~')).map(|site| site.to_ascii_lowercase()));
                }
                Line::GenericHide(page) => self.exempt.push(page),
                _ => {}
            }
        }
    }

    /// How many classes and ids there are to look for.
    pub fn len(&self) -> usize {
        self.classes.len() + self.ids.len()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Whether the lists exempt this page from rules of this kind.
    pub fn exempts(&self, url: &str) -> bool {
        let host = host_of(url);
        self.exempt.iter().any(|page| page.matches(url, &host))
    }

    /// Of the classes and ids a page at `url` has, the ones to hide there;
    /// `None` when the page is exempt, so it can stop looking.
    pub fn matching<'a>(
        &self,
        url: &str,
        classes: impl IntoIterator<Item = &'a str>,
        ids: impl IntoIterator<Item = &'a str>,
    ) -> Option<(Vec<String>, Vec<String>)> {
        let host = host_of(url);
        if self.exempt.iter().any(|page| page.matches(url, &host)) {
            return None;
        }
        let stays = |selector: String| {
            self.unhidden
                .get(&selector)
                .is_some_and(|sites| sites.iter().any(|site| site.is_empty() || on_site(&host, site)))
        };
        let classes = classes
            .into_iter()
            .filter(|class| self.classes.contains(*class) && !stays(format!(".{class}")))
            .map(str::to_string)
            .collect();
        let ids = ids
            .into_iter()
            .filter(|id| self.ids.contains(*id) && !stays(format!("#{id}")))
            .map(str::to_string)
            .collect();
        Some((classes, ids))
    }
}

/// The host of an address, in lowercase, without `www.` left in: what the
/// lists' sites are compared with.
fn host_of(url: &str) -> String {
    url::Url::parse(url).ok().and_then(|url| url.host_str().map(str::to_ascii_lowercase)).unwrap_or_default()
}

/// A rule that hides elements on any site, rather than on named ones.
fn hides_everywhere(rule: &adblock::content_blocking::CbRule) -> bool {
    matches!(rule.action.typ, adblock::content_blocking::CbType::CssDisplayNone)
        && rule.trigger.if_domain.as_ref().is_none_or(Vec::is_empty)
}

/// A filter list as Brave's engine, ready to check requests one by one:
/// where the system has no content blockers (Windows). It is built and
/// turned into bytes away from the window (`engine_bytes`), then made again
/// from them where it is used: the engine stays on one thread.
pub struct Blocker(adblock::Engine);

/// A filter list as the bytes of Brave's engine, built from its text. The
/// annoyance lists leave out the rules that hide elements on every site,
/// as for WebKit (`to_webkit_rules`).
pub fn engine_bytes(source: &FilterSource, list: &str) -> Vec<u8> {
    let list: String = if source.annoyance {
        // A rule like `##.banner`: hiding without a site before it.
        list.lines().filter(|line| !line.starts_with("##")).collect::<Vec<_>>().join("\n")
    } else {
        list.to_string()
    };
    let mut set = FilterSet::new(false);
    set.add_filter_list(list, ParseOptions::default());
    adblock::Engine::new_with_filter_set(set).serialize()
}

impl Blocker {
    /// The engine again, from `engine_bytes`.
    pub fn from_bytes(bytes: &[u8]) -> Option<Self> {
        let mut engine = adblock::Engine::default();
        engine.deserialize(bytes).ok()?;
        Some(Self(engine))
    }

    /// Whether the request for `url`, made by the page at `page` for a
    /// resource of this kind (`script`, `image`, `xhr`…), is blocked.
    pub fn blocks(&self, url: &str, page: &str, kind: &str) -> bool {
        adblock::request::Request::new(url, page, kind, "GET")
            .is_ok_and(|request| self.0.check_network_request(&request).should_block())
    }

    /// The CSS selectors of the elements to hide on the page at `url`, by
    /// rules for its site.
    pub fn hidden(&self, url: &str) -> Vec<String> {
        let mut selectors: Vec<String> = self.0.url_cosmetic_resources(url).hide_selectors.into_iter().collect();
        selectors.sort();
        selectors
    }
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
    fn the_engine_blocks_from_its_bytes() {
        let list = "||ads.example.com^\n@@||ads.example.com/ok.js\nexample.org##.advert\n##.everywhere\n";
        let source = FILTER_SOURCES[0];
        let blocker = Blocker::from_bytes(&engine_bytes(&source, list)).expect("the bytes make the engine again");
        assert!(blocker.blocks("https://ads.example.com/banner.js", "https://news.example.org/", "script"));
        assert!(!blocker.blocks("https://ads.example.com/ok.js", "https://news.example.org/", "script"));
        assert!(!blocker.blocks("https://cdn.example.net/app.js", "https://news.example.org/", "script"));
        assert!(blocker.hidden("https://example.org/page").contains(&".advert".to_string()));
        // An annoyance list keeps its rules for sites, not the ones for all.
        let annoyance = FILTER_SOURCES.iter().find(|source| source.annoyance).unwrap();
        let blocker = Blocker::from_bytes(&engine_bytes(annoyance, list)).unwrap();
        assert!(blocker.hidden("https://example.org/page").contains(&".advert".to_string()));
        assert!(Blocker::from_bytes(b"not an engine").is_none());
    }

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
        // In an ad list the site-wide one is Sail's, not WebKit's.
        let ads = to_webkit_rules(&FILTER_SOURCES[0], text);
        assert!(!ads.concat().contains(".cookie-banner"));
        assert!(ads[0].contains(".newsletter"));
        let hides = GenericHides::from_lists([text]);
        assert_eq!(hides.matching("https://a.it/", ["cookie-banner", "other"], []), Some((vec!["cookie-banner".into()], vec![])));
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

    const LIST: &str = "\
! a comment
##.ad-banner
###top_ad
##a[href^=\"https://ad.example.net/\"]
~shop.example##.promo-box
example.org#@#.ad-banner
news.example##.sidebar-ad
other.example#@#.sidebar-ad
||ads.example.com^
@@||mail.google.com^$generichide
@@://localhost:$generichide
";

    #[test]
    fn simple_hiding_is_saild_own_and_keeps_its_exceptions() {
        let hides = GenericHides::from_lists([LIST]);
        assert_eq!(hides.len(), 3);
        let classes = ["ad-banner", "promo-box", "sidebar-ad", "nothing"];
        assert_eq!(
            hides.matching("https://www.news.it/a", classes, ["top_ad", "main"]),
            Some((vec!["ad-banner".into(), "promo-box".into()], vec!["top_ad".into()]))
        );
        // `example.org#@#.ad-banner`, also on its subdomains.
        assert_eq!(hides.matching("https://m.example.org/", classes, []), Some((vec!["promo-box".into()], vec![])));
        // `~shop.example##.promo-box`.
        assert_eq!(hides.matching("https://shop.example/", classes, []), Some((vec!["ad-banner".into()], vec![])));
        // `$generichide`: Gmail and local pages hide nothing of this kind.
        assert_eq!(hides.matching("https://mail.google.com/mail/u/0/", classes, ["top_ad"]), None);
        assert!(hides.exempts("http://localhost:8000/"));
        assert!(!hides.exempts("https://notmail.google.com.evil.it/"));
    }

    #[test]
    fn generic_rules_leave_webkit_but_for_their_own_list() {
        let lists = to_webkit_rules(&FILTER_SOURCES[0], LIST);
        assert_eq!(lists.len(), 2);
        let main: serde_json::Value = serde_json::from_str(&lists[0]).unwrap();
        let selectors: Vec<&str> =
            main.as_array().unwrap().iter().filter_map(|rule| rule["action"]["selector"].as_str()).collect();
        // Only the site's own rule; no `#@#` turned into one more rule.
        assert_eq!(selectors, [".sidebar-ad"]);
        assert!(main[0]["trigger"]["if-domain"].is_array() || main.as_array().unwrap().iter().any(|rule| rule["action"]["type"] == "block"));
        let generic: serde_json::Value = serde_json::from_str(&lists[1]).unwrap();
        let generic = generic.as_array().unwrap();
        assert_eq!(generic[0]["action"]["selector"], "a[href^=\"https://ad.example.net/\"]");
        assert_eq!(generic[1]["action"]["type"], "ignore-previous-rules");
        assert_eq!(generic[1]["trigger"]["if-domain"], serde_json::json!(["*mail.google.com"]));
        assert_eq!(generic[2]["trigger"]["url-filter"], "://localhost:");
        // An annoyance list keeps its old way.
        let annoyances = FILTER_SOURCES.iter().find(|source| source.annoyance).unwrap();
        assert_eq!(to_webkit_rules(annoyances, LIST).len(), 1);
    }

    #[test]
    fn lines_are_read_as_the_lists_mean_them() {
        assert_eq!(read_line("##.ad"), Line::Hide { sites: vec![], selector: ".ad" });
        assert_eq!(read_line("a.com,~b.a.com##div > .ad"), Line::Hide { sites: vec!["a.com", "~b.a.com"], selector: "div > .ad" });
        assert_eq!(read_line("a.com#@#.ad"), Line::Unhide { sites: vec!["a.com"], selector: ".ad" });
        assert_eq!(read_line("@@||gmail.com^$generichide"), Line::GenericHide(Page::Site("gmail.com".into())));
        assert_eq!(read_line("@@||x.com^$document"), Line::Other);
        assert_eq!(read_line("a.com#$#abort-on-property-read x"), Line::Other);
        assert_eq!(read_line("a.com#?#div:-abp-has(.ad)"), Line::Other);
        assert_eq!(simple(".ad-top_1"), Some((true, "ad-top_1")));
        assert_eq!(simple("#ad"), Some((false, "ad")));
        assert_eq!(simple(".ad > div"), None);
        assert_eq!(regex_text("://192.168."), "://192\\.168\\.");
    }

    #[test]
    fn fingerprints_follow_the_text() {
        assert_eq!(fingerprint("a"), fingerprint("a"));
        assert_ne!(fingerprint("a"), fingerprint("b"));
        assert_eq!(fingerprint("").len(), 16);
    }
}
