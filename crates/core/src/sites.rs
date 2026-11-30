//! What Sail remembers for each site, in `sites.json`: the zoom chosen for
//! its pages and the permissions given or refused once and for all.
//!
//! A site is its host without `www.`: `www.youtube.com` and `youtube.com`
//! share their zoom, as in Safari.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

/// The zoom levels ⌘+ and ⌘− step through, as Safari's.
pub const ZOOM_LEVELS: &[f64] = &[0.5, 0.75, 0.85, 1.0, 1.15, 1.25, 1.5, 1.75, 2.0, 2.5, 3.0];

/// What a page may ask to use.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Permission {
    Camera,
    Microphone,
    /// Camera and microphone asked for together, as a video call does.
    CameraAndMicrophone,
    Location,
}

impl Permission {
    /// How the question reads: «example.com vuole usare …».
    pub fn asks_for(self) -> &'static str {
        match self {
            Self::Camera => "la fotocamera",
            Self::Microphone => "il microfono",
            Self::CameraAndMicrophone => "la fotocamera e il microfono",
            Self::Location => "la tua posizione",
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Site {
    /// The page zoom; absent at 100%.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub zoom: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub camera: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub microphone: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub location: Option<bool>,
    /// `false` when ads and trackers may load on this site.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub adblock: Option<bool>,
}

impl Site {
    fn is_empty(&self) -> bool {
        *self == Self::default()
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Sites {
    sites: BTreeMap<String, Site>,
}

impl Sites {
    /// Reads `sites.json`; anything unreadable is an empty list.
    pub fn from_json(text: &str) -> Self {
        serde_json::from_str(text).unwrap_or_default()
    }

    pub fn to_json(&self) -> String {
        serde_json::to_string_pretty(self).unwrap_or_else(|_| "{}".into())
    }

    pub fn site(&self, site: &str) -> Option<&Site> {
        self.sites.get(site)
    }

    /// Every site with something remembered, in order.
    pub fn iter(&self) -> impl Iterator<Item = (&str, &Site)> {
        self.sites.iter().map(|(name, site)| (name.as_str(), site))
    }

    /// The zoom of a site's pages, 1 when none was chosen.
    pub fn zoom(&self, site: &str) -> f64 {
        self.site(site).and_then(|site| site.zoom).unwrap_or(1.0)
    }

    pub fn set_zoom(&mut self, site: &str, zoom: f64) {
        let zoom = ((zoom - 1.0).abs() > 0.001).then_some(zoom);
        self.change(site, |entry| entry.zoom = zoom);
    }

    /// The answer remembered for a permission: camera and microphone
    /// together need both.
    pub fn permission(&self, site: &str, permission: Permission) -> Option<bool> {
        let entry = self.site(site)?;
        match permission {
            Permission::Camera => entry.camera,
            Permission::Microphone => entry.microphone,
            Permission::Location => entry.location,
            Permission::CameraAndMicrophone => match (entry.camera, entry.microphone) {
                (Some(true), Some(true)) => Some(true),
                (Some(false), _) | (_, Some(false)) => Some(false),
                _ => None,
            },
        }
    }

    /// Remembers an answer, or forgets it with `None`.
    pub fn set_permission(&mut self, site: &str, permission: Permission, allowed: Option<bool>) {
        self.change(site, |entry| match permission {
            Permission::Camera => entry.camera = allowed,
            Permission::Microphone => entry.microphone = allowed,
            Permission::Location => entry.location = allowed,
            Permission::CameraAndMicrophone => {
                entry.camera = allowed;
                entry.microphone = allowed;
            }
        });
    }

    /// Whether ads and trackers are blocked on a site: everywhere, unless
    /// turned off for it.
    pub fn blocks_ads(&self, site: &str) -> bool {
        self.site(site).and_then(|site| site.adblock) != Some(false)
    }

    /// Blocks ads on a site again (`true`) or lets them load (`false`).
    pub fn set_blocks_ads(&mut self, site: &str, blocks: bool) {
        self.change(site, |entry| entry.adblock = (!blocks).then_some(false));
    }

    /// Forgets everything about a site.
    pub fn forget(&mut self, site: &str) {
        self.sites.remove(site);
    }

    fn change(&mut self, site: &str, change: impl FnOnce(&mut Site)) {
        if site.is_empty() {
            return;
        }
        let entry = self.sites.entry(site.to_string()).or_default();
        change(entry);
        if entry.is_empty() {
            self.sites.remove(site);
        }
    }
}

/// The site an address belongs to: its host without `www.`. Pages with no
/// host (`about:blank`, a file) have none.
pub fn site_of(url: &str) -> Option<String> {
    let host = url::Url::parse(url).ok()?.host_str()?.to_ascii_lowercase();
    let host = host.strip_prefix("www.").unwrap_or(&host);
    (!host.is_empty()).then(|| host.to_string())
}

/// The next zoom level above, or below, `zoom`.
pub fn step_zoom(zoom: f64, up: bool) -> f64 {
    if up {
        ZOOM_LEVELS
            .iter()
            .copied()
            .find(|level| *level > zoom + 0.001)
            .unwrap_or(*ZOOM_LEVELS.last().expect("levels"))
    } else {
        ZOOM_LEVELS
            .iter()
            .rev()
            .copied()
            .find(|level| *level < zoom - 0.001)
            .unwrap_or(ZOOM_LEVELS[0])
    }
}

/// The zoom as the window shows it, «125%».
pub fn zoom_label(zoom: f64) -> String {
    format!("{}%", (zoom * 100.).round() as i64)
}

/// Whether Sail saves and offers passwords on a page of this scheme and
/// host: only over https, where nobody on the way can read or change the
/// page; over plain http only on this Mac's own pages (for trials).
pub fn keeps_passwords(scheme: &str, host: &str) -> bool {
    let host = host.trim_start_matches('[').trim_end_matches(']');
    let local = host == "localhost" || host == "127.0.0.1" || host == "::1" || host.ends_with(".localhost");
    scheme == "https" || (scheme == "http" && local)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn passwords_only_over_https_or_on_this_mac() {
        assert!(keeps_passwords("https", "accounts.google.com"));
        assert!(!keeps_passwords("http", "accounts.google.com"));
        assert!(keeps_passwords("http", "localhost"));
        assert!(keeps_passwords("http", "[::1]"));
        assert!(keeps_passwords("http", "app.localhost"));
        assert!(!keeps_passwords("http", "192.168.1.20"));
        assert!(!keeps_passwords("file", ""));
    }

    #[test]
    fn a_site_is_its_host_without_www() {
        assert_eq!(site_of("https://www.YouTube.com/watch?v=1").as_deref(), Some("youtube.com"));
        assert_eq!(site_of("http://localhost:3000/").as_deref(), Some("localhost"));
        assert_eq!(site_of("about:blank"), None);
        assert_eq!(site_of("file:///tmp/a.html"), None);
        assert_eq!(site_of("not a url"), None);
    }

    #[test]
    fn zoom_steps_through_safaris_levels() {
        assert_eq!(step_zoom(1.0, true), 1.15);
        assert_eq!(step_zoom(1.0, false), 0.85);
        assert_eq!(step_zoom(3.0, true), 3.0);
        assert_eq!(step_zoom(0.5, false), 0.5);
        // A zoom between levels goes to the nearest one in that direction.
        assert_eq!(step_zoom(1.1, true), 1.15);
        assert_eq!(step_zoom(1.1, false), 1.0);
        assert_eq!(zoom_label(1.15), "115%");
        assert_eq!(zoom_label(0.85), "85%");
    }

    #[test]
    fn zoom_is_remembered_per_site_and_100_percent_is_forgotten() {
        let mut sites = Sites::default();
        assert_eq!(sites.zoom("a.it"), 1.0);
        sites.set_zoom("a.it", 1.25);
        assert_eq!(sites.zoom("a.it"), 1.25);
        assert_eq!(sites.zoom("b.it"), 1.0);
        sites.set_zoom("a.it", 1.0);
        assert_eq!(sites.site("a.it"), None);
        sites.set_zoom("", 2.0);
        assert_eq!(sites.iter().count(), 0);
    }

    #[test]
    fn camera_and_microphone_together_need_both() {
        let mut sites = Sites::default();
        assert_eq!(sites.permission("meet.google.com", Permission::Camera), None);
        sites.set_permission("meet.google.com", Permission::CameraAndMicrophone, Some(true));
        assert_eq!(sites.permission("meet.google.com", Permission::Camera), Some(true));
        assert_eq!(sites.permission("meet.google.com", Permission::Microphone), Some(true));
        assert_eq!(
            sites.permission("meet.google.com", Permission::CameraAndMicrophone),
            Some(true)
        );
        sites.set_permission("meet.google.com", Permission::Microphone, Some(false));
        assert_eq!(
            sites.permission("meet.google.com", Permission::CameraAndMicrophone),
            Some(false)
        );
        sites.set_permission("meet.google.com", Permission::Microphone, None);
        assert_eq!(sites.permission("meet.google.com", Permission::CameraAndMicrophone), None);
        sites.set_permission("meet.google.com", Permission::Camera, None);
        assert_eq!(sites.site("meet.google.com"), None);
    }

    #[test]
    fn adblock_can_be_turned_off_for_one_site() {
        let mut sites = Sites::default();
        assert!(sites.blocks_ads("a.it"));
        sites.set_blocks_ads("a.it", false);
        assert!(!sites.blocks_ads("a.it"));
        assert!(sites.blocks_ads("b.it"));
        sites.set_blocks_ads("a.it", true);
        assert!(sites.blocks_ads("a.it"));
        assert_eq!(sites.site("a.it"), None);
    }

    #[test]
    fn round_trips_and_survives_bad_files() {
        let mut sites = Sites::default();
        sites.set_zoom("a.it", 1.5);
        sites.set_permission("b.it", Permission::Location, Some(false));
        let json = sites.to_json();
        assert!(json.contains("\"a.it\""));
        assert!(!json.contains("camera"));
        assert_eq!(Sites::from_json(&json), sites);
        assert_eq!(Sites::from_json("not json"), Sites::default());
        sites.forget("a.it");
        assert_eq!(sites.site("a.it"), None);
    }
}
