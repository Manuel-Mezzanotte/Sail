//! Sail's preferences, in `settings.json`, changed from the settings
//! window (⌘,).

use std::time::Duration;

use gpui::{App, BorrowAppContext, Global};
use sail_core::{SearchEngine, search_engine};
use serde::{Deserialize, Serialize};

use crate::paths;

/// How narrow and how wide the sidebar may be dragged.
pub const SIDEBAR_MIN: f32 = 236.;
pub const SIDEBAR_MAX: f32 = 420.;

/// The waits before an idle tab sleeps the settings offer, in minutes;
/// `None` is never.
pub const SLEEP_CHOICES: &[Option<u32>] = &[Some(5), Some(15), Some(30), Some(60), None];
/// The choices for the most tabs awake at once; `None`, no limit.
pub const AWAKE_CHOICES: &[Option<u32>] = &[Some(2), Some(4), Some(6), Some(10), None];

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// A video left behind on a tab switch docks at the bottom of the
    /// sidebar, rather than going to the system's picture-in-picture.
    pub pip_in_sidebar: bool,
    /// The WebKit profile (a UUID) holding cookies, logins and site data:
    /// `~/Library/WebKit/com.manuelmezzanotte.sail/WebsiteDataStore/<profile>`.
    /// Made at the first launch.
    pub profile: Option<String>,
    /// Where searches go: an id of `sail_core::SEARCH_ENGINES`.
    pub search_engine: String,
    /// Ads and trackers are blocked, except on the sites turned off in
    /// `sites.json`.
    pub adblock: bool,
    /// Minutes before an idle tab sleeps; `None` never.
    pub sleep_after_minutes: Option<u32>,
    /// The most tabs awake at once in a window; beyond them the least
    /// recently used sleep. `None`, no limit.
    pub max_awake_tabs: Option<u32>,
    /// Every 15 minutes Sail writes down how much memory it uses, in
    /// `memory/` inside the data folder.
    pub memory_log: bool,
    /// The sidebar's width in points, dragged from its edge.
    pub sidebar_width: f32,
    /// The sidebar is hidden (⌘S): a slim bar on top takes its place.
    pub sidebar_hidden: bool,
    /// The sidebar shows only icons: the tabs' and the favorites'.
    #[serde(default)]
    pub sidebar_compact: bool,
    /// Links lose `utm_*`, `fbclid`, `gclid` and the like before loading.
    pub strip_tracking: bool,
    /// Plain http addresses are tried with https first.
    pub upgrade_https: bool,
    /// Each download asks where to save the file.
    pub ask_download_location: bool,
    /// The folder downloads go to; none for `~/Downloads`.
    pub download_folder: Option<std::path::PathBuf>,
    /// The cookie banners and other annoyances are hidden too.
    pub block_annoyances: bool,
    /// With the sidebar hidden, bringing the mouse to the window's left
    /// edge shows it for a moment.
    pub reveal_sidebar_on_edge: bool,
    /// Hours after which a tab nobody opened goes to the archive; `None`
    /// never.
    pub archive_after_hours: Option<u32>,
    /// Extensions whose button stays out of the sidebar, by id.
    pub hidden_extension_buttons: Vec<String>,
    /// Extensions turned off: installed, not loaded.
    pub disabled_extensions: Vec<String>,
    /// Sail offers to keep the passwords typed in pages, in the keychain.
    pub save_passwords: bool,
    /// Sites where Sail never offers to keep a password.
    pub never_save_passwords: Vec<String>,
    /// `dark` (Mezzanotte), `sky` (Cielo), `light`, `system` to follow
    /// macOS between the dark and the light one, or `custom` (the author's).
    pub theme: String,
    /// The author's own theme, from the new tab's palette, and the ones
    /// kept there.
    pub custom_theme: CustomTheme,
    pub saved_themes: Vec<SavedTheme>,
    /// What the new tab shows behind it: `sky`, `none`, or `image`.
    pub new_tab_background: String,
    /// How wide the developer tools are, as last dragged.
    pub devtools_width: Option<f32>,
    /// The author's own sizes for the tools' device view.
    pub devtools_devices: Vec<CustomDevice>,
    /// The sites taken off the new tab, by address.
    pub hidden_top_sites: Vec<String>,
    /// What the new tab shows under its search: `visited` (the sites
    /// visited most), `favorites` (the favorites, six to a page) or `none`.
    pub new_tab_sites: String,
    /// The favorites show at the top of the sidebar too.
    pub sidebar_favorites: bool,
    /// The picture of the author's for the new tab, copied into Sail's data.
    pub new_tab_image: Option<std::path::PathBuf>,
    /// The sites the focus keeps away; `None` for Sail's list.
    #[serde(default)]
    pub focus_sites: Option<Vec<String>>,
    /// The focus is on until then, in seconds since 1970.
    #[serde(default)]
    pub focus_until: Option<u64>,
    /// How long the focus on now lasts, in minutes, for its ring.
    #[serde(default)]
    pub focus_minutes: Option<u64>,
    /// The window is glass: the desktop shows through the sidebar,
    /// blurred by macOS, and the command bar frosts the page under it.
    pub glass: bool,
    /// Claude may browse with Sail: Sail opens its door to Claude's bridge
    /// (`sail --mcp`) and shows Claude's space (`claude/`).
    pub claude: bool,
    /// The Claude app's chat may browse with Sail too
    /// (`claude_desktop_config.json`).
    pub claude_chat: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            pip_in_sidebar: true,
            profile: None,
            search_engine: "google".into(),
            adblock: true,
            sleep_after_minutes: Some(15),
            max_awake_tabs: Some(sail_core::sleep::MAX_AWAKE as u32),
            memory_log: true,
            sidebar_width: crate::style::SIDEBAR_WIDTH,
            sidebar_hidden: false,
            sidebar_compact: false,
            strip_tracking: true,
            upgrade_https: true,
            ask_download_location: false,
            download_folder: None,
            block_annoyances: true,
            reveal_sidebar_on_edge: true,
            archive_after_hours: None,
            hidden_extension_buttons: Vec::new(),
            disabled_extensions: Vec::new(),
            save_passwords: true,
            never_save_passwords: Vec::new(),
            theme: "dark".into(),
            custom_theme: CustomTheme::default(),
            saved_themes: Vec::new(),
            glass: true,
            claude: false,
            claude_chat: false,
            focus_sites: None,
            focus_until: None,
            focus_minutes: None,
            new_tab_background: "sky".into(),
            new_tab_image: None,
            hidden_top_sites: Vec::new(),
            new_tab_sites: "visited".into(),
            sidebar_favorites: true,
            devtools_width: None,
            devtools_devices: Vec::new(),
        }
    }
}

/// A theme of the author's: its color (hue, 0–360, and strength, 0–1),
/// how light (0–1: light words on it below one half, dark ones above),
/// how much the window's shade goes down (0–1), and up to two more colors
/// down the shade (hue and strength), the last at the bottom.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct CustomTheme {
    pub hue: f32,
    pub saturation: f32,
    pub lightness: f32,
    pub gradient: f32,
    pub more: [Option<[f32; 2]>; 2],
}

impl Default for CustomTheme {
    /// Mezzanotte's, to start from.
    fn default() -> Self {
        Self { hue: 221., saturation: 0.55, lightness: 0.13, gradient: 0.88, more: [None, None] }
    }
}

impl CustomTheme {
    pub fn style(self) -> crate::style::Custom {
        crate::style::Custom {
            hue: self.hue,
            saturation: self.saturation,
            lightness: self.lightness,
            gradient: self.gradient,
            more: self.more.map(|color| color.map(|[hue, saturation]| (hue, saturation))),
        }
    }

    /// Its colors, the first and the others.
    pub fn colors(self) -> Vec<[f32; 2]> {
        std::iter::once([self.hue, self.saturation]).chain(self.more.into_iter().flatten()).collect()
    }
}

/// A theme the author kept, by its name.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SavedTheme {
    pub name: String,
    pub theme: CustomTheme,
}

/// A size of the author's for the device view: its name, width and
/// height in CSS points, and whether the page is told it is a phone.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CustomDevice {
    pub name: String,
    pub width: u32,
    pub height: u32,
    #[serde(default)]
    pub mobile: bool,
}

impl Settings {
    pub fn engine(&self) -> &'static SearchEngine {
        search_engine(&self.search_engine)
    }

    /// The sidebar's width, kept within what its contents need.
    pub fn sidebar_width(&self) -> f32 {
        self.sidebar_width.clamp(SIDEBAR_MIN, SIDEBAR_MAX)
    }

    /// How eagerly tabs sleep, before memory pressure is counted.
    pub fn sleep_rule(&self) -> sail_core::sleep::SleepRule {
        sail_core::sleep::SleepRule {
            after: self.sleep_after(),
            max_awake: self.max_awake_tabs.map(|max| max.max(1) as usize),
        }
    }

    pub fn sleep_after(&self) -> Option<Duration> {
        self.sleep_after_minutes
            .map(|minutes| Duration::from_secs(u64::from(minutes) * 60))
    }
}

/// What was typed, as the address to open: a search goes to the chosen
/// engine.
pub fn resolve(cx: &App, text: &str) -> Option<String> {
    sail_core::resolve_with(text, cx.global::<Settings>().engine().url)
}

impl Global for Settings {}

/// gpui-component's own theme (fields, menus) follows Sail's.
pub fn apply_theme(cx: &mut App) {
    let mode = if crate::style::is_light() { gpui_component::ThemeMode::Light } else { gpui_component::ThemeMode::Dark };
    gpui_component::Theme::change(mode, None, cx);
    cx.refresh_windows();
}

/// What WebKit's side needs to know of the settings.
fn apply(settings: &Settings) {
    let custom = settings.theme == "custom";
    let light = match settings.theme.as_str() {
        "light" => true,
        "system" => !platform::system::prefers_dark(),
        "custom" => settings.custom_theme.lightness >= 0.5,
        _ => false,
    };
    crate::style::set_light(light);
    crate::style::set_sky(settings.theme == "sky");
    crate::style::set_custom(custom.then(|| settings.custom_theme.style()));
    crate::style::set_glass(settings.glass);
    platform::set_navigation_options(settings.strip_tracking, settings.upgrade_https);
    platform::set_ask_where(settings.ask_download_location);
    platform::set_download_folder(settings.download_folder.clone());
}

fn path() -> std::path::PathBuf {
    paths::data_dir().join("settings.json")
}

pub fn init(cx: &mut App) {
    let settings: Settings = std::fs::read(path())
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default();
    let mut settings = settings;
    // The sidebar no longer hides: hidden before, it is compact now.
    if settings.sidebar_hidden {
        settings.sidebar_hidden = false;
        settings.sidebar_compact = true;
    }
    let needs_profile = settings.profile.is_none();
    apply(&settings);
    cx.set_global(settings);
    if needs_profile {
        update(cx, |settings| settings.profile = Some(platform::new_profile_id()));
    }
}

/// Changes the settings and writes them down; windows observing them
/// follow.
/// A change shown at once but not written yet (a slider being dragged);
/// `update` writes it.
pub fn preview(cx: &mut App, change: impl FnOnce(&mut Settings)) {
    cx.update_global::<Settings, _>(|settings, _| {
        change(settings);
        apply(settings);
    });
}

pub fn update(cx: &mut App, change: impl FnOnce(&mut Settings)) {
    cx.update_global::<Settings, _>(|settings, _| {
        change(settings);
        apply(settings);
        if let Ok(bytes) = serde_json::to_vec_pretty(settings) {
            let _ = paths::write_atomically(&path(), &bytes);
        }
    });
}
