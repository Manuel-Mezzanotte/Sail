//! A browser window: favorites and spaces down the side, the address bar on
//! top of them, and the page in a rounded panel.
//!
//! Every tab lives in one list. A tab is either a favorite (the tiles at the
//! top, shared by every space) or belongs to a space. A tab may be asleep:
//! its `WKWebView` is closed and only its address and WebKit's saved state
//! are kept, so it costs no memory until it is selected again. Pages report
//! back through a channel this view reads.

mod arc;
mod claude;
mod compact;
mod add_site;
mod day_panel;
mod bookmarks_panel;
mod note_page;
mod devtools;
mod folders;
mod interface;
mod start;
mod start_cards;
mod start_favorites;
mod theme_panel;
pub use theme_panel::{ThemeWindow, theme_sample};
mod save_password;
mod vault;
mod tools;
mod view;

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::ffi::c_void;
use std::ptr::NonNull;
use std::rc::Rc;
use std::time::{Duration, Instant};

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD as BASE64;
use futures::StreamExt;
use futures::channel::mpsc;
use gpui::{
    Action, AnyWindowHandle, App, AppContext, Bounds, ClipboardItem, Context, Entity, FocusHandle,
    Focusable, Pixels, Point, SharedString, Subscription, Task, TitlebarOptions, Window,
    WindowBounds, WindowOptions, actions, point, px, size,
};
use gpui_component::Root;
use gpui_component::input::{InputEvent, InputState};
use gpui_component::native_menu::NativeMenu;
use sail_core::session::{SavedSpace, SavedTab, SavedWindow};
use sail_core::sites::{Permission, site_of, step_zoom};
use sail_core::sleep::{AwakeTab, Where, tabs_to_sleep};
use sail_core::{AutoPip, MediaState, TabId, new_tab_id};
use platform::overlays::StatusBubble;
use platform::{NewPage, PermissionRequest, WebEvent, WebView, dialogs, focus_host};
use serde::Deserialize;

use crate::adblock::Adblock;
use crate::downloads;
use crate::find::FindBar;
use crate::library::{self, Favorite, FavoriteId, Library};
use crate::overlay::{self, Overlay};
use crate::palette::{Choice, Palette, TabEntry};
use crate::services::{Favicons, HistoryStore};
use crate::settings::Settings;
use crate::sites::{self, SiteStore};
use crate::widgets::pretty_url;

actions!(
    sail,
    [
        NewTab,
        CloseTab,
        FocusAddress,
        Reload,
        GoBack,
        GoForward,
        NextTab,
        PreviousTab,
        TogglePictureInPicture,
        ToggleFavorite,
        NewSpace,
        NextSpace,
        PreviousSpace,
        SuggestionUp,
        SuggestionDown,
        AddressEscape,
        CloseWindow,
        ZoomIn,
        ZoomOut,
        ZoomReset,
        Print,
        ReopenClosedTab,
        Find,
        FindNext,
        FindPrevious,
        ToggleSiteAdblock,
        ToggleSidebar,
        ShowHistory,
        ReloadFromOrigin,
        StopLoading,
        ToggleMute,
        DuplicateTab,
        SaveAsPdf,
        SharePage,
        ShowInspector,
        ShowWebKitInspector,
        ViewSource,
        ReopenClosedWindow,
        EndSplit,
        ShowArchive,
        ReaderMode,
        TranslatePage,
        EditBoost,
        AddToDock,
        ToggleCompactSidebar,
        ShowDownloads,
        ShowSections,
        ShowAdblock,
        ShowActivities,
        ShowNotes,
        ShowTime,
        ChooseBackdropPicture,
        GoHome,
        ToggleOutlines,
        ToggleBookmark,
        ShowBookmarks
    ]
);

/// A command of the day's panels and their menus: `filter:<list>`,
/// `priority:<id>:<n>`, `bm-move:<id>:<folder>`…
#[derive(Action, Clone, PartialEq, Deserialize)]
#[action(namespace = sail, no_json)]
pub struct DayCommand(pub String);

// What the right-click menus do, each on the item it was opened on.

#[derive(Action, Clone, PartialEq, Deserialize)]
#[action(namespace = sail, no_json)]
pub struct CloseTabById(pub TabId);

#[derive(Action, Clone, PartialEq, Deserialize)]
#[action(namespace = sail, no_json)]
pub struct ToggleFavoriteById(pub TabId);

#[derive(Action, Clone, PartialEq, Deserialize)]
#[action(namespace = sail, no_json)]
pub struct ReloadTabById(pub TabId);

#[derive(Action, Clone, PartialEq, Deserialize)]
#[action(namespace = sail, no_json)]
pub struct CopyTabAddress(pub TabId);

#[derive(Action, Clone, PartialEq, Deserialize)]
#[action(namespace = sail, no_json)]
pub struct ToggleSiteAdblockById(pub TabId);

/// A site's answer for a permission: `camera`, `microphone` or `location`;
/// `None` asks each time.
#[derive(Action, Clone, PartialEq, Deserialize)]
#[action(namespace = sail, no_json)]
pub struct SetSitePermission(pub String, pub String, pub Option<bool>);

/// ⌘1…⌘8 select that tab of the sidebar, ⌘9 the last.
#[derive(Action, Clone, PartialEq, Deserialize)]
#[action(namespace = sail, no_json)]
pub struct SelectTabNumber(pub usize);

#[derive(Action, Clone, PartialEq, Deserialize)]
#[action(namespace = sail, no_json)]
pub struct DuplicateTabById(pub TabId);

#[derive(Action, Clone, PartialEq, Deserialize)]
#[action(namespace = sail, no_json)]
pub struct CloseOtherTabsById(pub TabId);

#[derive(Action, Clone, PartialEq, Deserialize)]
#[action(namespace = sail, no_json)]
pub struct ToggleMuteById(pub TabId);

/// Turns off a tab's camera and microphone.
#[derive(Action, Clone, PartialEq, Deserialize)]
#[action(namespace = sail, no_json)]
pub struct StopCaptureById(pub TabId);

#[derive(Action, Clone, PartialEq, Deserialize)]
#[action(namespace = sail, no_json)]
pub struct MoveTabToNewWindow(pub TabId);

#[derive(Action, Clone, PartialEq, Deserialize)]
#[action(namespace = sail, no_json)]
pub struct SetSpaceColor(pub SpaceId, pub Option<String>);

/// Copies the network's chosen request: `url`, `curl`, `fetch`,
/// `headers` or `response`.
#[derive(Action, Clone, PartialEq, Deserialize)]
#[action(namespace = sail, no_json)]
pub struct CopyRequest(pub String);

/// Something done to the element chosen in the tools' tree, from its
/// menu: `copy-selector`, `edit-html`, `force-hover`, `hide`, `delete`…
#[derive(Action, Clone, PartialEq, Deserialize)]
#[action(namespace = sail, no_json)]
pub struct DomAction(pub String);

/// The extensions or the passwords Sail keeps: `extensions`, `passwords`.
#[derive(Action, Clone, PartialEq, Deserialize)]
#[action(namespace = sail, no_json)]
pub struct ShowVault(pub String);

/// How the tools have the page drawn: `print`, `reduced-motion`,
/// `contrast`, `transparency`, `vision-<kind>`.
#[derive(Action, Clone, PartialEq, Deserialize)]
#[action(namespace = sail, no_json)]
pub struct Render(pub String);

/// The page in the dark appearance, the light one, or as Sail is.
#[derive(Action, Clone, PartialEq, Deserialize)]
#[action(namespace = sail, no_json)]
pub struct SetPageScheme(pub Option<bool>);

/// Takes a site off the new tab's most visited.
#[derive(Action, Clone, PartialEq, Deserialize)]
#[action(namespace = sail, no_json)]
pub struct HideTopSite(pub String);

/// The new tab's backdrop: `sky`, `none` or `image`.
#[derive(Action, Clone, PartialEq, Deserialize)]
#[action(namespace = sail, no_json)]
pub struct SetBackdrop(pub String);

#[derive(Action, Clone, PartialEq, Deserialize)]
#[action(namespace = sail, no_json)]
pub struct SetSpaceIcon(pub SpaceId, pub Option<String>);

/// Gives a space cookies and logins of its own, or back to Sail's.
#[derive(Action, Clone, PartialEq, Deserialize)]
#[action(namespace = sail, no_json)]
pub struct ToggleSpaceProfile(pub SpaceId);

/// Puts a tab in a folder of its space, or out of the folders with `None`.
#[derive(Action, Clone, PartialEq, Deserialize)]
#[action(namespace = sail, no_json)]
pub struct MoveTabToFolder(pub TabId, pub Option<u64>);

/// A new folder in the tab's space, with the tab in it.
#[derive(Action, Clone, PartialEq, Deserialize)]
#[action(namespace = sail, no_json)]
pub struct NewFolderWithTab(pub TabId);

#[derive(Action, Clone, PartialEq, Deserialize)]
#[action(namespace = sail, no_json)]
pub struct RenameFolder(pub u64);

/// Takes a folder away; its tabs stay in the space.
#[derive(Action, Clone, PartialEq, Deserialize)]
#[action(namespace = sail, no_json)]
pub struct DeleteFolder(pub u64);

/// Fills a login form with a name and password from the keychain.
#[derive(Action, Clone, PartialEq, Deserialize)]
#[action(namespace = sail, no_json)]
pub struct FillLogin(pub TabId, pub String, pub String);

/// Shows this tab beside the one in view.
#[derive(Action, Clone, PartialEq, Deserialize)]
#[action(namespace = sail, no_json)]
pub struct SplitWithTab(pub TabId);

#[derive(Action, Clone, PartialEq, Deserialize)]
#[action(namespace = sail, no_json)]
pub struct PauseDownload(pub u64);

#[derive(Action, Clone, PartialEq, Deserialize)]
#[action(namespace = sail, no_json)]
pub struct ResumeDownload(pub u64);

/// Clears a site's cookies and data, then reloads the tab in view.
#[derive(Action, Clone, PartialEq, Deserialize)]
#[action(namespace = sail, no_json)]
pub struct ClearSiteData(pub String);

#[derive(Action, Clone, PartialEq, Deserialize)]
#[action(namespace = sail, no_json)]
pub struct MoveTabToSpace(pub TabId, pub SpaceId);

/// A tab being dragged in the sidebar.
#[derive(Clone)]
pub struct DraggedTab {
    pub id: TabId,
    pub label: SharedString,
}

/// What follows the pointer while a tab is dragged.
pub struct DragPreview {
    label: SharedString,
}

impl gpui::Render for DragPreview {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl gpui::IntoElement {
        use gpui::{ParentElement, Styled, div};
        div()
            .px(px(12.))
            .py(px(6.))
            .max_w(px(220.))
            .rounded(px(8.))
            .bg(crate::style::color(crate::style::POPOVER))
            .border_1()
            .border_color(crate::style::veil(0.12))
            .shadow_lg()
            .text_size(px(12.5))
            .text_color(crate::style::text())
            .overflow_hidden()
            .whitespace_nowrap()
            .text_ellipsis()
            .child(self.label.clone())
    }
}

impl DragPreview {
    pub fn new(label: SharedString) -> Self {
        Self { label }
    }
}

/// Where a dragged tab is let go.
#[derive(Clone, Copy)]
pub enum DropTarget {
    /// In place of another tab or favorite, which moves down.
    Before(TabId),
    /// At the top of a space.
    Space(SpaceId),
    /// Among the favorites, at the end.
    Favorites,
    /// Into a folder of the space.
    Folder(u64),
}

/// What the command bar is opened for.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum PaletteMode {
    /// ⌘T: a page in a new tab.
    NewTab,
    /// ⌘L: the tab in view, its address ready to change.
    ThisTab,
    /// ⌘Y: the pages visited, the latest first.
    History,
    /// The tabs gone to the archive.
    Archive,
    /// ⌘⇧Space from anywhere: tabs, activities, notes, downloads, history.
    Launcher,
}

#[derive(Action, Clone, PartialEq, Deserialize)]
#[action(namespace = sail, no_json)]
pub struct RenameSpace(pub SpaceId);

#[derive(Action, Clone, PartialEq, Deserialize)]
#[action(namespace = sail, no_json)]
pub struct DeleteSpace(pub SpaceId);

#[derive(Action, Clone, PartialEq, Deserialize)]
#[action(namespace = sail, no_json)]
pub struct RevealDownload(pub u64);

#[derive(Action, Clone, PartialEq, Deserialize)]
#[action(namespace = sail, no_json)]
pub struct ForgetDownload(pub u64);

/// A woken page shows this long after it finished loading, time to draw.
/// How often the time on the site in view is counted.
const SITE_TIME_TICK: Duration = Duration::from_secs(5);
/// How often the new tab's clock and counts are drawn again.
const START_REFRESH: Duration = Duration::from_secs(15);
const WAKE_PICTURE_SETTLE: Duration = Duration::from_millis(250);
/// And at the latest this long after waking, whatever happens.
const WAKE_PICTURE_AT_MOST: Duration = Duration::from_secs(4);
/// How long the video's move to picture-in-picture is given before its
/// page is hidden: hiding it at once would cut WebKit's animation short.
const PIP_SETTLE: Duration = Duration::from_millis(700);

/// A tab in Sail's own picture-in-picture window.
#[derive(Clone, Copy)]
struct FloatingTab {
    id: TabId,
    /// Sail sent it there as the tab left the user's view: it comes back
    /// when the tab is in view again. One the user sent stays.
    by_sail: bool,
    /// It was docked in the sidebar, where it goes back.
    docked: bool,
}
/// How often sleeping tabs are looked for.
const SLEEP_CHECK: Duration = Duration::from_secs(30);
/// How long Sail waits, after a window of its own gained or lost the
/// keyboard, before deciding whether the page is still in view: moving
/// between the window and its overlays makes one lose it just before the
/// other gains it.
const IN_VIEW_SETTLE: Duration = Duration::from_millis(60);
/// Closed tabs ⌘⇧T can bring back.
const CLOSED_KEPT: usize = 25;

pub type SpaceId = u64;

/// Where a tab sits in the sidebar.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Place {
    Favorite,
    Space(SpaceId),
}

pub struct Tab {
    pub id: TabId,
    pub place: Place,
    /// Which shared favorite this tab shows, for a favorite.
    pub favorite: Option<FavoriteId>,
    /// `None` while the tab is asleep.
    pub web: Option<Rc<WebView>>,
    pub title: String,
    pub url: String,
    pub loading: bool,
    pub can_go_back: bool,
    pub can_go_forward: bool,
    pub media: MediaState,
    /// How much of the page has loaded, from 0 to 1.
    pub progress: f64,
    /// The page films, or listens, now.
    pub camera: bool,
    pub microphone: bool,
    /// The page's sound is off.
    pub muted: bool,
    /// The color the site gives itself, as red, green, blue, alpha.
    pub theme: Option<[f32; 4]>,
    /// The address the site's Boost was last given to.
    boosted: String,
    /// The folder of its space it is in.
    pub folder: Option<u64>,
    /// WebKit's history and scroll position, kept while the tab sleeps.
    saved_state: Option<Vec<u8>>,
    last_active: Instant,
    /// The address last counted in the history.
    recorded: String,
    /// The tab whose page opened this one (`window.open`): closing this
    /// one, a sign-in window for instance, goes back there.
    opener: Option<TabId>,
    /// Whether the page has the blocking rules, as last set.
    blocking: Option<bool>,
    /// Requests the adblock stopped on this page, and from which hosts.
    pub blocked: u32,
    pub blocked_hosts: std::collections::BTreeMap<String, u32>,
    /// The memory its page's process used when the tab fell asleep: what
    /// sleeping gives back. 0 when unknown, a tab asleep since the start.
    pub freed: u64,
    /// When Claude last worked on it (`claude.rs`).
    claude_at: Option<Instant>,
    /// The user lent it to Claude («Dai a Claude»): Claude may use it
    /// where it is.
    pub lent: bool,
}

impl Tab {
    fn new(id: TabId, place: Place) -> Self {
        Self {
            id,
            place,
            favorite: None,
            web: None,
            title: String::new(),
            url: String::new(),
            loading: false,
            can_go_back: false,
            can_go_forward: false,
            media: MediaState::default(),
            progress: 0.,
            camera: false,
            microphone: false,
            muted: false,
            theme: None,
            boosted: String::new(),
            folder: None,
            saved_state: None,
            last_active: Instant::now(),
            recorded: String::new(),
            opener: None,
            blocking: None,
            blocked: 0,
            blocked_hosts: Default::default(),
            freed: 0,
            claude_at: None,
            lent: false,
        }
    }

    pub fn opened(&self) -> bool {
        !self.url.is_empty()
    }

    pub fn asleep(&self) -> bool {
        self.web.is_none()
    }

    pub fn label(&self) -> SharedString {
        if !self.title.is_empty() {
            return self.title.clone().into();
        }
        if let Ok(url) = url::Url::parse(&self.url)
            && let Some(host) = url.host_str()
        {
            return host.trim_start_matches("www.").to_string().into();
        }
        if !self.url.is_empty() {
            return self.url.clone().into();
        }
        "Nuova scheda".into()
    }

    /// Reads the page's title, address and history again.
    fn refresh(&mut self) {
        let Some(web) = &self.web else { return };
        self.title = web.title().unwrap_or_default();
        if let Some(url) = web.url() {
            self.url = url;
        }
        self.loading = web.is_loading();
        self.can_go_back = web.can_go_back();
        self.can_go_forward = web.can_go_forward();
        self.progress = web.progress();
        (self.camera, self.microphone) = web.capturing();
        self.theme = web.theme_color();
    }

    /// WebKit's state of the page, from the open view or kept while asleep.
    fn state(&self) -> Option<Vec<u8>> {
        self.web
            .as_ref()
            .and_then(|web| web.interaction_state())
            .or_else(|| self.saved_state.clone())
    }

    fn saved(&self) -> SavedTab {
        let state = self.state().map(|bytes| BASE64.encode(bytes));
        SavedTab {
            url: self.url.clone(),
            title: self.title.clone(),
            state,
            folder: None,
            name: None,
            icon: None,
        }
    }
}

pub struct Space {
    pub id: SpaceId,
    pub name: String,
    /// The tab last selected in this space.
    selected: Option<TabId>,
    /// Its color (`#rrggbb`), which tints the sidebar.
    pub color: Option<String>,
    /// An emoji in place of its dot.
    pub icon: Option<String>,
    /// A WebKit profile of its own: cookies and logins apart.
    pub profile: Option<String>,
    /// Claude's space, where Claude browses (`claude.rs`).
    pub claude: bool,
    /// Its folders of tabs, in order.
    pub folders: Vec<Folder>,
}

/// A folder of tabs in a space, open or closed in the sidebar.
#[derive(Clone)]
pub struct Folder {
    pub id: u64,
    pub name: String,
    pub open: bool,
}

impl Space {
    fn named(id: SpaceId, name: String) -> Self {
        Self { id, name, selected: None, color: None, icon: None, profile: None, claude: false, folders: Vec::new() }
    }
}

/// A closed tab, as ⌘⇧T reopens it: where it was, with its history.
struct ClosedTab {
    url: String,
    title: String,
    state: Option<Vec<u8>>,
    space: SpaceId,
}

pub struct Renaming {
    pub space: SpaceId,
    pub input: Entity<InputState>,
    _subscription: Subscription,
}

thread_local! {
    /// The next window to open is private.
    static NEXT_PRIVATE: Cell<bool> = const { Cell::new(false) };
}

/// A private window: its pages leave no cookies, history or session.
pub fn open_private_window(cx: &mut App) {
    NEXT_PRIVATE.with(|next| next.set(true));
    let count = library::window_count(cx);
    open_window(SavedWindow::empty(), Vec::new(), HashMap::new(), count, cx);
    NEXT_PRIVATE.with(|next| next.set(false));
}

/// Opens a window as it was saved, plus a tab for each address. `states`
/// holds the favorites' saved pages, given to the first window only;
/// `cascade` moves a window without a saved place below the others.
pub fn open_window(
    saved: SavedWindow,
    addresses: Vec<String>,
    states: HashMap<FavoriteId, Vec<u8>>,
    cascade: usize,
    cx: &mut App,
) -> Option<AnyWindowHandle> {
    let bounds = match saved.bounds {
        Some([left, top, width, height]) => Bounds {
            origin: point(px(left), px(top)),
            size: size(px(width), px(height)),
        },
        None => {
            let mut bounds = Bounds::centered(None, size(px(1320.), px(860.)), cx);
            let offset = px(28.) * cascade.min(8) as f32;
            bounds.origin += point(offset, offset);
            bounds
        }
    };
    let options = WindowOptions {
        window_background: crate::style::window_background(),
        titlebar: Some(TitlebarOptions {
            title: Some("Sail".into()),
            appears_transparent: true,
            traffic_light_position: Some(point(px(16.), px(16.))),
        }),
        // GPUI's own way to put a window back, maximized or not: what it
        // gives with `window_bounds` (on Windows `bounds` and a window
        // reopened from it drift apart by the window's invisible border).
        window_bounds: Some(if saved.maximized { WindowBounds::Maximized(bounds) } else { WindowBounds::Windowed(bounds) }),
        window_min_size: Some(size(px(640.), px(420.))),
        ..Default::default()
    };
    let opened = cx.open_window(options, |window, cx| {
        let browser = cx.new(|cx| Browser::new(saved, addresses, states, window, cx));
        cx.new(|cx| Root::new(browser, window, cx))
    });
    match opened {
        Ok(handle) => Some(handle.into()),
        Err(error) => {
            eprintln!("sail: could not open the window: {error}");
            None
        }
    }
}

pub struct Browser {
    /// The window's `NSView`, the parent of every page.
    host: NonNull<c_void>,
    /// The window this browser fills, to reach it from outside: a link
    /// another app opens lands in the window in front.
    window: AnyWindowHandle,
    pub tabs: Vec<Tab>,
    pub spaces: Vec<Space>,
    /// The index of the space shown in the sidebar.
    pub current: usize,
    pub active: Option<TabId>,
    next_id: u64,
    pub renaming: Option<Renaming>,
    /// The command bar, while it is open.
    palette: Option<Overlay>,
    /// The find bar, while it is open, and what it last looked for.
    find: Option<Entity<FindBar>>,
    find_query: String,
    /// The address of the link under the pointer, at the page's corner.
    status: Option<StatusBubble>,
    /// The sidebar's width while its edge is being dragged.
    pub resizing: Option<f32>,
    /// Puts Sail's cursor back once the mouse rests (see `refresh_cursor`).
    cursor_refresh: Option<Task<()>>,
    /// How far the sidebar has slid away: 0 out, 1 hidden.
    pub sidebar_motion: crate::motion::Motion,
    /// Where each extension's button was drawn, for its popup.
    pub extension_buttons: Rc<RefCell<HashMap<String, Bounds<Pixels>>>>,
    /// Where the address field was drawn, for what opens from it.
    pub address_bounds: Rc<Cell<Option<Bounds<Pixels>>>>,
    /// Where the sections button and the adblock's shield were drawn, for
    /// the panels that open from them.
    pub sections_bounds: Rc<Cell<Option<Bounds<Pixels>>>>,
    pub shield_bounds: Rc<Cell<Option<Bounds<Pixels>>>>,
    /// The panel open over the window: the sections, the adblock; and
    /// which one closed last, when, so the click that closed it by leaving
    /// it does not open it again.
    pub popover: Option<Overlay>,
    popover_closed: Option<(crate::popover::PopoverKind, Instant)>,
    popover_kind: Option<crate::popover::PopoverKind>,
    /// The sidebar's width, on a spring between the full one and the
    /// compact one.
    pub width_motion: crate::motion::Motion,
    /// This window's sidebar shows only icons (⌘S): each window has its
    /// own, and new ones start as the settings say.
    pub compact: bool,
    /// The day's panel shown in the sidebar instead of the tabs.
    pub day_panel: Option<day_panel::DayPanel>,
    day_inputs: Option<day_panel::DayInputs>,
    day_subscriptions: Vec<Subscription>,
    /// What the day's panels remember: the list shown, the composer's
    /// chips, the note open, the folders closed.
    day: day_panel::DayState,
    /// The notes, as last read from their folder.
    notes: Vec<crate::notes::Note>,
    /// The new tab's palette of themes, open, and when it last closed.
    theme_panel: Option<Overlay>,
    theme_panel_closed: Option<Instant>,
    /// The extensions and passwords, open, and when they last closed.
    vault: Option<Overlay>,
    vault_closed: Option<Instant>,
    /// «Salvare la password?», open at the page's top right.
    save_password: Option<Overlay>,
    save_password_view: Option<gpui::WeakEntity<save_password::SavePasswordWindow>>,
    /// The small window adding a favorite, open, and when it last closed.
    add_site: Option<Overlay>,
    add_site_closed: Option<Instant>,
    /// The new tab's favorites: the page of six in view, the sideways
    /// swipe so far (one page per swipe) and which way the page came in.
    home_page: usize,
    home_swipe: f32,
    home_swipe_done: bool,
    home_from: f32,
    /// Where the new tab's search field is, as last drawn.
    start_search: std::rc::Rc<std::cell::Cell<Option<Bounds<Pixels>>>>,
    /// Where the new tab and each of its glasses were, as last drawn, for
    /// the frost under them.
    start_area: std::rc::Rc<std::cell::Cell<Option<Bounds<Pixels>>>>,
    start_glass: std::rc::Rc<std::cell::RefCell<HashMap<String, Bounds<Pixels>>>>,
    /// Sail's developer tools, at the right of the page.
    devtools: Option<devtools::Devtools>,
    /// Their edge is being dragged.
    devtools_resizing: bool,
    /// What was typed in their console, kept while the window is open.
    console_history: Vec<String>,
    /// The window's title as last set, and the address last handed to
    /// Handoff.
    window_title: String,
    handoff: Option<String>,
    /// Pictures of the tabs' pages as last left, for their previews.
    previews: HashMap<TabId, Rc<Vec<u8>>>,
    /// The window's background as last set: glass or plain.
    background: Option<gpui::WindowBackgroundAppearance>,
    /// A sleeping tab coming back: its last picture shows in the panel
    /// until WebKit has drawn the page again.
    pub waking: Option<TabId>,
    preview: Option<platform::overlays::TabPreview>,
    previewed: Option<TabId>,
    preview_task: Option<Task<()>>,
    /// The hidden sidebar is out for a moment, at the window's edge.
    pub peeking: bool,
    pub peek_motion: crate::motion::Motion,
    /// The tab closing goes elsewhere: not among the closed tabs.
    quiet_close: bool,
    /// What the extensions were last told of this window, as a hash.
    extensions_print: Cell<u64>,
    /// A private window's own WebKit store, which leaves nothing behind.
    pub private: Option<String>,
    /// The tab shown beside the one in view, split in two.
    pub split: Option<TabId>,
    /// A link opened over the page, to glance at (⌥-click).
    pub peek: Option<Overlay>,
    /// Whether adblock, and the annoyances' lists, were on when the rules
    /// were last applied.
    adblock_on: (bool, bool),
    /// The adblock's class and id rules the pages were last asked about.
    generic_rules: Option<*const sail_core::adblock::GenericHides>,
    /// The downloads panel at the bottom of the sidebar is open.
    pub downloads_open: bool,
    /// The tab whose video plays docked at the bottom of the sidebar.
    pub docked: Option<TabId>,
    /// Where the docked video was pressed, while the button is down: a
    /// drag out of the sidebar detaches it.
    pub dock_press: Option<gpui::Point<Pixels>>,
    focus: FocusHandle,
    auto_pip: AutoPip,
    /// The tab whose video is in Sail's own picture-in-picture window.
    floating: Option<FloatingTab>,
    /// The tab whose Sail's window the user closed: it does not open by
    /// itself again until its video plays again.
    pip_dismissed: Option<TabId>,
    /// The window is shown and in front: the active page is in view.
    in_view: bool,
    visible: bool,
    events: mpsc::UnboundedSender<WebEvent>,
    /// Where the page panel was last laid out, for pages shown later.
    content: Rc<Cell<Option<Bounds<Pixels>>>>,
    /// Where the window is on screen, to reopen it there, as GPUI gives it
    /// back (maximized, the place it returns to).
    bounds: WindowBounds,
    /// The last tabs closed, the latest at the end.
    closed: Vec<ClosedTab>,
    dirty: bool,
    _subscriptions: Vec<Subscription>,
}

impl Browser {
    fn new(
        saved: SavedWindow,
        addresses: Vec<String>,
        states: HashMap<FavoriteId, Vec<u8>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let host = crate::overlay::host(window).expect("the window has a native view");
        platform::opt_out_of_restoration(host);
        let compact = saved.compact.unwrap_or(cx.global::<Settings>().sidebar_compact);

        let (events, mut incoming) = mpsc::unbounded::<WebEvent>();
        cx.spawn_in(window, async move |this, cx| {
            while let Some(event) = incoming.next().await {
                let alive =
                    this.update_in(cx, |this, window, cx| this.on_web_event(event, window, cx));
                if alive.is_err() {
                    break;
                }
            }
        })
        .detach();
        Self::start_timers(window, cx);

        let subscriptions = vec![
            cx.observe_window_activation(window, |this, window, cx| {
                this.schedule_in_view(window, cx);
                this.sync_extensions(window);
            }),
            cx.observe_global_in::<Adblock>(window, |this, _, cx| this.apply_rules(cx)),
            cx.observe_window_visibility(window, |this, visibility, window, cx| {
                this.visible = visibility.is_visible();
                this.update_in_view(window, cx);
            }),
            cx.observe_global_in::<Library>(window, |this, window, cx| {
                this.sync_favorites(window, cx)
            }),
            cx.observe_window_bounds(window, |this, window, _| {
                this.bounds = window.window_bounds();
                this.dirty = true;
            }),
            cx.observe_global_in::<SiteStore>(window, |this, _, cx| {
                this.apply_site_zooms(cx);
                this.apply_rules(cx);
            }),
            cx.observe_global_in::<Settings>(window, |this, _, cx| {
                // Only a change of adblock touches the pages' rules.
                let settings = cx.global::<Settings>();
                let blocking = (settings.adblock, settings.block_annoyances);
                if blocking != this.adblock_on {
                    this.adblock_on = blocking;
                    this.apply_rules(cx);
                }
                cx.notify();
            }),
        ];
        let weak = cx.entity().downgrade();
        library::register(weak.clone(), cx);
        window.on_window_should_close(cx, move |_, cx| {
            if let Some(browser) = weak.upgrade() {
                browser.update(cx, |browser, cx| browser.close_overlays(cx));
                platform::extensions::window_closed(browser.read(cx).window.window_id().as_u64());
            }
            library::window_closing(&weak, cx);
            true
        });

        let mut browser = Self {
            host,
            window: Window::window_handle(window),
            tabs: Vec::new(),
            spaces: Vec::new(),
            current: 0,
            active: None,
            next_id: 1,
            renaming: None,
            palette: None,
            find: None,
            find_query: String::new(),
            status: StatusBubble::new(host),
            resizing: None,
            cursor_refresh: None,
            sidebar_motion: crate::motion::Motion::at(if cx.global::<Settings>().sidebar_hidden { 1. } else { 0. }),
            extension_buttons: Rc::default(),
            address_bounds: Rc::default(),
            sections_bounds: Rc::default(),
            shield_bounds: Rc::default(),
            popover: None,
            day_panel: None,
            day_inputs: None,
            day_subscriptions: Vec::new(),
            day: Default::default(),
            notes: crate::notes::list(),
            theme_panel: None,
            theme_panel_closed: None,
            vault: None,
            vault_closed: None,
            save_password: None,
            save_password_view: None,
            add_site: None,
            add_site_closed: None,
            home_page: 0,
            home_swipe: 0.,
            home_swipe_done: false,
            home_from: 0.,
            start_search: Default::default(),
            start_area: Default::default(),
            start_glass: Default::default(),
            devtools: None,
            devtools_resizing: false,
            console_history: Vec::new(),
            popover_closed: None,
            popover_kind: None,
            width_motion: crate::motion::Motion::at(if compact {
                compact::COMPACT_WIDTH
            } else {
                cx.global::<Settings>().sidebar_width()
            }),
            compact,
            window_title: String::new(),
            handoff: None,
            previews: HashMap::new(),
            waking: None,
            background: None,
            preview: None,
            previewed: None,
            preview_task: None,
            peeking: false,
            peek_motion: crate::motion::Motion::at(0.),
            quiet_close: false,
            extensions_print: Cell::new(0),
            private: NEXT_PRIVATE
                .with(|next| next.replace(false))
                .then(|| format!("private:{}", platform::new_profile_id())),
            split: None,
            peek: None,
            adblock_on: (cx.global::<Settings>().adblock, cx.global::<Settings>().block_annoyances),
            generic_rules: cx.global::<Adblock>().generic.as_ref().map(Rc::as_ptr),
            downloads_open: false,
            docked: None,
            dock_press: None,
            focus: cx.focus_handle(),
            auto_pip: AutoPip::default(),
            floating: None,
            pip_dismissed: None,
            in_view: true,
            visible: true,
            events,
            content: Rc::default(),
            bounds: window.window_bounds(),
            closed: Vec::new(),
            dirty: false,
            _subscriptions: subscriptions,
        };
        browser.restore(saved, states, window, cx);
        browser.open_addresses(&addresses, window, cx);
        // The window's keys and menu items act on what has GPUI's focus:
        // without it, ⌘T and the menus stay off until the first click.
        browser.focus_page(window, cx);
        browser.debug_switch(window, cx);
        browser
    }

    /// A test aid: `SAIL_DEBUG_SWITCH=4` selects the next tab after four
    /// seconds, and the next again four seconds later, to watch what happens
    /// to a playing video without touching the window.
    fn debug_switch(&self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(seconds) = std::env::var("SAIL_DEBUG_SWITCH")
            .ok()
            .and_then(|value| value.parse::<u64>().ok())
        else {
            return;
        };
        cx.spawn_in(window, async move |this, cx| {
            for _ in 0..2 {
                cx.background_executor().timer(Duration::from_secs(seconds)).await;
                let _ =
                    this.update_in(cx, |this, window, cx| this.on_next_tab(&NextTab, window, cx));
            }
        })
        .detach();
    }

    /// A command from `debug-commands` (see `debug.rs`).
    pub fn debug_command(&mut self, line: &str, window: &mut Window, cx: &mut Context<Self>) {
        let (command, argument) = line.split_once(' ').unwrap_or((line, ""));
        let argument = argument.trim().to_string();
        match command {
            "open" => {
                self.open_tab(Some(argument), window, cx);
                self.focus_page(window, cx);
            }
            "load" => self.load_url(argument, window, cx),
            "toggle-sidebar" => self.on_toggle_sidebar(&ToggleSidebar, window, cx),
            "downloads" => {
                self.downloads_open = !self.downloads_open;
                cx.notify();
            }
            "pip" => self.on_toggle_pip(&TogglePictureInPicture, window, cx),
            "pip-dump" => platform::system::describe_pip(),
            // The house: home, no tab chosen.
            "home" => self.on_go_home(&GoHome, window, cx),
            // Claude's space, as from the spaces' menu; `claude on|off`
            // turns the connection on or off, as in the settings.
            "claude-space" => self.show_claude_space(window, cx),
            // «Ferma» and «Riprendi», as from Claude's space.
            "claude-stop" => crate::claude::stop(cx),
            // «Dai a Claude» on the tab in view.
            "claude-lend" => {
                if let Some(id) = self.active {
                    self.toggle_claude_lend(id, cx);
                }
            }
            "claude-resume" => crate::claude::resume(cx),
            // The downloads, as the panel's buttons use them: `downloads`
            // writes them in the log, the others take a row's number.
            "downloads-state" => eprintln!("sail: downloads {}", downloads::trial_state(cx)),
            "download-pause" | "download-resume" | "download-cancel" => {
                if let Some(id) = argument.trim().parse().ok().and_then(|index| downloads::trial_id(index, cx)) {
                    match command {
                        "download-pause" => self.on_pause_download(&PauseDownload(id), window, cx),
                        "download-resume" => self.on_resume_download(&ResumeDownload(id), window, cx),
                        _ => downloads::cancel(id, cx),
                    }
                }
            }
            // The sections' panel, and one of its rows chosen as a click
            // does: `sections-pick Cronologia`.
            "sections-pick" => {
                self.on_show_sections(&ShowSections, window, cx);
                let label = argument.trim().to_string();
                cx.defer(move |cx| crate::popover::pick_for_trial(&label, cx));
            }
            "claude" => {
                let on = argument.trim() == "on";
                crate::settings::update(cx, move |settings| settings.claude = on);
            }
            // The picture-in-picture window's buttons and lines.
            "pip-do" => platform::system::pip_debug(&argument),
            // Code in the page in view, its result in the log.
            "js" => {
                if let Some(web) = self.active_tab().and_then(|tab| tab.web.clone()) {
                    web.debug_js(&argument);
                }
            }
            // A drag of the real mouse on Sail's own window, in points from
            // its top left (`window-drag 400 300 700 340`), and the text it
            // selected, in the log rather than in the clipboard.
            "window-drag" => {
                let numbers: Vec<f64> = argument.split_whitespace().filter_map(|number| number.parse().ok()).collect();
                if let [x1, y1, x2, y2] = numbers[..] {
                    platform::system::debug_drag(self.host, (x1, y1), (x2, y2));
                }
            }
            "selected-text" => eprintln!("sail: selected «{}»", gpui_base::TextSelection::selected_text(window, cx)),
            // A click of the real mouse on the page in view, at its CSS
            // pixels: `page-click 120 48`.
            "page-click" => {
                let mut numbers = argument.split_whitespace().filter_map(|number| number.parse::<f64>().ok());
                if let (Some(x), Some(y), Some(web)) =
                    (numbers.next(), numbers.next(), self.active_tab().and_then(|tab| tab.web.clone()))
                {
                    web.debug_click(x, y);
                }
            }
            // The buttons of Sail's picture-in-picture window.
            "float-back" | "float-close" => {
                if let Some(id) = self.floating_tab() {
                    let event = if command == "float-back" { WebEvent::FloatBack(id) } else { WebEvent::FloatClose(id) };
                    self.on_web_event(event, window, cx);
                }
            }
            // The n-th tab in the sidebar, from 0.
            "tab" => {
                if let Some(&id) = self.visible_order().get(argument.parse::<usize>().unwrap_or(0)) {
                    self.activate(Some(id), window, cx);
                }
            }
            // Every tab but the one in view sleeps now.
            "sleep-others" => {
                let others: Vec<TabId> = self
                    .tabs
                    .iter()
                    .filter(|tab| tab.web.is_some() && self.active != Some(tab.id))
                    .map(|tab| tab.id)
                    .collect();
                for id in others {
                    self.sleep(id);
                }
            }
            // An empty tab in view: the new tab's page.
            "blank" => self.open_tab(None, window, cx),
            // The new tab's backdrop: `sky`, `none`, or a picture's path.
            "backdrop" => match argument.as_str() {
                "sky" | "painting" | "none" | "image" => crate::backdrop::set(&argument, cx),
                path => crate::backdrop::use_picture(std::path::PathBuf::from(path), cx),
            },
            // The new tab's palette: open, a ready theme by number, a slider
            // (`theme-knob <number> <value>`).
            "theme-panel" => self.toggle_theme_panel(window, cx),
            "vault" => self.show_vault(vault::Shelf::named(argument.trim()), window, cx),
            // An extension on or off, or its settings: `extension <id> on|off|options`.
            "extension" => {
                let mut words = argument.split_whitespace();
                match (words.next(), words.next()) {
                    (Some(id), Some("options")) => crate::extensions::open_options(id, Some(self.host)),
                    (Some(id), Some(state)) => crate::extensions::set_enabled(id, state == "on", cx),
                    _ => {}
                }
            }
            "theme-ready" => {
                if let Ok(index) = argument.trim().parse::<usize>() {
                    self.debug_ready_theme(index, window, cx);
                }
            }
            "theme-knob" => {
                let mut words = argument.split_whitespace();
                if let (Some(Ok(index)), Some(Ok(value))) = (words.next().map(str::parse::<usize>), words.next().map(str::parse::<f32>)) {
                    self.debug_knob(index, value, cx);
                }
            }
            // Sail's developer tools: a pane to show, or code for the console.
            "devtools" => {
                if self.devtools.is_none() {
                    self.toggle_devtools(window, cx);
                }
                self.devtools_debug(&argument, window, cx);
            }
            // «Inspect Element» at a point of the page, as the right click.
            "inspect" => {
                let mut numbers = argument.split_whitespace().filter_map(|number| number.parse::<f64>().ok());
                if let (Some(tab), Some(x), Some(y)) = (self.active, numbers.next(), numbers.next()) {
                    self.inspect_at(tab, x, y, window, cx);
                }
            }
            // The launcher, as ⌘⇧Space opens it.
            "launcher" => self.open_palette(PaletteMode::Launcher, window, cx),
            // A sample of the memory log now, as its menu item writes it.
            "memory-now" => cx.defer(crate::memory_log::sample_now),
            // A new note in its editor.
            "note" => {
                let path = if argument.is_empty() { crate::notes::create() } else { crate::notes::folder().join(&argument) };
                self.open_note(path, window, cx);
            }
            // An activity written in words, as typed in its panel.
            "activity" => {
                crate::day::add_activity(&argument, Default::default(), cx);
            }
            // Words in the activities' composer, not yet added: its chips.
            "compose" => {
                self.show_day_panel(day_panel::DayPanel::Activities, window, cx);
                if let Some(inputs) = &self.day_inputs {
                    let input = inputs.activity.clone();
                    input.update(cx, |input, cx| input.set_value(argument.clone(), window, cx));
                }
            }
            // A block of the open note, to write in.
            "note-edit" => self.debug_edit_block(argument.parse().unwrap_or(0), window, cx),
            // The settings on a page: `aspetto`, `nuova`, `generale`…
            "settings" => crate::settings_window::open_page(&argument, cx),
            // «Salvare la password?» for `<host> <name> <password>`, and its
            // answer (`save`, `later`, `never`), without a mouse.
            "password-offer" => {
                let mut words = argument.splitn(3, ' ').map(str::to_string);
                if let (Some(host), Some(user), Some(password)) = (words.next(), words.next(), words.next()) {
                    self.offer_to_keep(host, user, password, window, cx);
                }
            }
            "password-answer" => {
                if let Some(choice) = save_password::Choice::named(&argument) {
                    self.answer_save_password(choice, cx);
                }
            }
            // Opens the passwords without Touch ID: only in a trial run,
            // whose passwords are fake and in its own file.
            "passwords-open" => {
                crate::passwords::open_for_trial(cx);
            }
            // An extension's page of settings, over this window.
            "ext-options" => crate::extensions::open_options(&argument, Some(self.host)),
            // The window that changes the favorite n (from 0).
            "fav-edit" => {
                let favorite = cx.global::<Library>().favorites.get(argument.parse().unwrap_or(0)).map(|favorite| favorite.id);
                if let Some(favorite) = favorite {
                    self.show_site_window(Some(favorite), window, cx);
                }
            }
            // The new tab's favorites, on this page.
            "home-page" => {
                self.home_page = argument.parse().unwrap_or(0);
                cx.notify();
            }
            // The time panel's week, or today.
            "time-week" => {
                self.day.week = argument != "off";
                cx.notify();
            }
            // The focus for these minutes, as its panel starts it.
            "focus" => {
                crate::day::start_focus(argument.parse().unwrap_or(25), cx);
                self.keep_focus_sites_away(cx);
            }
            // The command bar, to watch its window come and go.
            "palette" => self.open_palette(PaletteMode::NewTab, window, cx),
            "close-palette" => {
                if let Some(palette) = self.palette.take() {
                    palette.close(cx);
                }
            }
            // `split`: the tab after the one in view goes beside it.
            "split" => {
                let order = self.visible_order();
                let next = self.active.and_then(|active| order.iter().position(|id| *id == active));
                if let Some(&other) = next.and_then(|index| order.get(index + 1).or_else(|| order.first())) {
                    self.on_split_with_tab(&SplitWithTab(other), window, cx);
                }
            }
            "peek" => self.open_peek(argument.clone(), window, cx),
            "folder" => {
                if let Some(id) = self.active {
                    self.on_new_folder_with_tab(&NewFolderWithTab(id), window, cx);
                }
            }
            "private" => open_private_window(cx),
            "color" => {
                let space = self.current_space().id;
                self.on_set_space_color(&SetSpaceColor(space, Some(argument.clone())), window, cx);
            }
            // `action sail::NewSpace`: any action without data.
            "action" => match cx.build_action(&argument, None) {
                Ok(action) => {
                    window.focus(&self.focus, cx);
                    window.dispatch_action(action, cx);
                }
                Err(error) => eprintln!("sail: no action «{argument}»: {error}"),
            },
            _ => {}
        }
        let active = self.active_tab();
        eprintln!(
            "sail: state: {} tabs, split {:?}, peek {}, private {}, active {:?} «{}» {:?}, sidebar hidden {}, downloads {}",
            self.tabs.len(),
            self.split,
            self.peek.is_some(),
            self.private.is_some(),
            active.map(|tab| tab.id),
            active.map(|tab| tab.url.as_str()).unwrap_or(""),
            active.map(|tab| tab.media),
            cx.global::<Settings>().sidebar_hidden,
            self.downloads_open,
        );
    }

    fn start_timers(window: &mut Window, cx: &mut Context<Self>) {
        cx.spawn_in(window, async move |this, cx| {
            loop {
                cx.background_executor().timer(SLEEP_CHECK).await;
                let alive = this.update_in(cx, |this, window, cx| {
                    this.put_idle_tabs_to_sleep(cx);
                    this.archive_old_tabs(window, cx);
                });
                if alive.is_err() {
                    break;
                }
            }
        })
        .detach();
        // The time on the site in view, for the time panel.
        cx.spawn_in(window, async move |this, cx| {
            loop {
                cx.background_executor().timer(SITE_TIME_TICK).await;
                let alive = this.update_in(cx, |this, window, cx| {
                    this.count_site_time(SITE_TIME_TICK.as_secs(), window, cx);
                });
                if alive.is_err() {
                    break;
                }
            }
        })
        .detach();
        // The new tab's clock and counts, kept current while it shows.
        cx.spawn_in(window, async move |this, cx| {
            loop {
                cx.background_executor().timer(START_REFRESH).await;
                let alive = this.update(cx, |this, cx| {
                    if !this.active_tab().is_some_and(Tab::opened) {
                        // The notes may have changed outside Sail.
                        this.notes = crate::notes::list();
                        cx.notify();
                    }
                });
                if alive.is_err() {
                    break;
                }
            }
        })
        .detach();
        // The focus's ring, a second at a time while the time panel shows.
        cx.spawn_in(window, async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_secs(1)).await;
                let alive = this.update(cx, |this, cx| {
                    if this.day_panel == Some(day_panel::DayPanel::Time) && crate::day::focus(cx).is_some() {
                        cx.notify();
                    }
                });
                if alive.is_err() {
                    break;
                }
            }
        })
        .detach();
    }

    // MARK: Looking up

    fn next_id(&mut self) -> u64 {
        let id = self.next_id;
        self.next_id += 1;
        id
    }

    pub fn tab(&self, id: TabId) -> Option<&Tab> {
        self.tabs.iter().find(|tab| tab.id == id)
    }

    fn tab_mut(&mut self, id: TabId) -> Option<&mut Tab> {
        self.tabs.iter_mut().find(|tab| tab.id == id)
    }

    pub fn active_tab(&self) -> Option<&Tab> {
        self.active.and_then(|id| self.tab(id))
    }

    pub fn current_space(&self) -> &Space {
        &self.spaces[self.current]
    }

    pub fn favorites(&self) -> impl Iterator<Item = &Tab> {
        self.tabs.iter().filter(|tab| tab.place == Place::Favorite)
    }

    pub fn space_tabs(&self, space: SpaceId) -> impl Iterator<Item = &Tab> {
        self.tabs
            .iter()
            .filter(move |tab| tab.place == Place::Space(space))
    }

    fn space_index(&self, space: SpaceId) -> Option<usize> {
        self.spaces.iter().position(|candidate| candidate.id == space)
    }

    // MARK: Session

    /// Rebuilds the window from its saved form. Every tab starts asleep
    /// except the selected one.
    fn restore(
        &mut self,
        saved: SavedWindow,
        mut states: HashMap<FavoriteId, Vec<u8>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let favorites = cx.global::<Library>().favorites.clone();
        let mut favorite_tabs = Vec::new();
        for favorite in &favorites {
            favorite_tabs.push(self.add_favorite_tab(favorite, states.remove(&favorite.id)));
        }
        let mut selected = saved
            .selected_favorite
            .and_then(|index| favorite_tabs.get(index).copied());
        let claude_on = cx.global::<Settings>().claude;
        let mut current = 0;
        for (index, saved_space) in saved.spaces.iter().enumerate() {
            // Claude's space comes back only with Claude's connection on.
            if saved_space.claude && !claude_on {
                continue;
            }
            let space = self.next_id();
            let folders: Vec<Folder> = saved_space
                .folders
                .iter()
                .map(|folder| Folder { id: self.next_id(), name: folder.name.clone(), open: folder.open })
                .collect();
            let mut tabs = Vec::new();
            for saved in &saved_space.tabs {
                let id = self.add_saved(saved, Place::Space(space));
                let folder = saved.folder.and_then(|index| folders.get(index)).map(|folder| folder.id);
                if let Some(tab) = self.tab_mut(id) {
                    tab.folder = folder;
                }
                tabs.push(id);
            }
            let space_selected = saved_space.selected.and_then(|index| tabs.get(index).copied());
            self.spaces.push(Space {
                selected: space_selected,
                color: saved_space.color.clone(),
                icon: saved_space.icon.clone(),
                profile: saved_space.profile.clone(),
                claude: saved_space.claude,
                folders,
                ..Space::named(space, saved_space.name.clone())
            });
            if index == saved.current_space {
                current = self.spaces.len() - 1;
                if selected.is_none() {
                    selected = space_selected;
                }
            }
        }
        if self.spaces.is_empty() {
            let id = self.next_id();
            self.spaces.push(Space::named(id, sail_core::session::FIRST_SPACE.into()));
        }
        self.current = current.min(self.spaces.len() - 1);
        if selected.is_some() {
            self.activate(selected, window, cx);
        }
        self.dirty = false;
    }

    /// A tab from the saved session, asleep until it is selected.
    fn add_saved(&mut self, saved: &SavedTab, place: Place) -> TabId {
        let id = new_tab_id();
        let mut tab = Tab::new(id, place);
        tab.url = saved.url.clone();
        tab.title = saved.title.clone();
        tab.recorded = saved.url.clone();
        tab.saved_state = saved
            .state
            .as_deref()
            .and_then(|state| BASE64.decode(state).ok());
        self.tabs.push(tab);
        id
    }

    /// This window's sleeping copy of a shared favorite.
    fn add_favorite_tab(&mut self, favorite: &Favorite, state: Option<Vec<u8>>) -> TabId {
        let id = new_tab_id();
        let mut tab = Tab::new(id, Place::Favorite);
        tab.favorite = Some(favorite.id);
        tab.url = favorite.url.clone();
        tab.title = favorite.title.clone();
        tab.recorded = favorite.url.clone();
        tab.saved_state = state;
        let after_favorites = self
            .tabs
            .iter()
            .rposition(|other| other.place == Place::Favorite)
            .map_or(0, |last| last + 1);
        self.tabs.insert(after_favorites, tab);
        id
    }

    /// Follows the shared favorites: copies for new ones, none for removed
    /// ones, and the shared order.
    fn sync_favorites(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let favorites = cx.global::<Library>().favorites.clone();
        let gone: Vec<TabId> = self
            .favorites()
            .filter(|tab| {
                tab.favorite
                    .is_none_or(|id| !favorites.iter().any(|favorite| favorite.id == id))
            })
            .map(|tab| tab.id)
            .collect();
        for id in gone {
            if self.active == Some(id) {
                let next = self.current_space().selected;
                self.activate(next, window, cx);
            }
            if self.docked == Some(id) {
                self.docked = None;
            }
            self.auto_pip.forget(id);
            self.forget_floating(id);
            self.tabs.retain(|tab| tab.id != id);
        }
        for favorite in &favorites {
            if !self.favorites().any(|tab| tab.favorite == Some(favorite.id)) {
                self.add_favorite_tab(favorite, None);
            }
        }
        let order = |tab: &Tab| {
            favorites
                .iter()
                .position(|favorite| Some(favorite.id) == tab.favorite)
                .unwrap_or(usize::MAX)
        };
        let (mut shared, others): (Vec<Tab>, Vec<Tab>) =
            std::mem::take(&mut self.tabs).into_iter().partition(|tab| tab.place == Place::Favorite);
        shared.sort_by_key(order);
        self.tabs = shared.into_iter().chain(others).collect();
        cx.notify();
    }

    /// This window as the session keeps it.
    pub fn window_session(&self, cx: &App) -> SavedWindow {
        let favorites = &cx.global::<Library>().favorites;
        let selected_favorite = self
            .active_tab()
            .and_then(|tab| tab.favorite)
            .and_then(|id| favorites.iter().position(|favorite| favorite.id == id));
        SavedWindow {
            spaces: self
                .spaces
                .iter()
                .map(|space| {
                    let tabs: Vec<&Tab> = self.space_tabs(space.id).collect();
                    SavedSpace {
                        name: space.name.clone(),
                        selected: space
                            .selected
                            .and_then(|selected| tabs.iter().position(|tab| tab.id == selected)),
                        tabs: tabs
                            .iter()
                            .map(|tab| SavedTab {
                                folder: tab.folder.and_then(|id| space.folders.iter().position(|folder| folder.id == id)),
                                ..tab.saved()
                            })
                            .collect(),
                        folders: space
                            .folders
                            .iter()
                            .map(|folder| sail_core::session::SavedFolder { name: folder.name.clone(), open: folder.open })
                            .collect(),
                        color: space.color.clone(),
                        icon: space.icon.clone(),
                        profile: space.profile.clone(),
                        claude: space.claude,
                    }
                })
                .collect(),
            current_space: self.current,
            selected_favorite,
            compact: Some(self.compact),
            bounds: {
                let place = self.bounds.get_bounds();
                Some([
                    f32::from(place.origin.x),
                    f32::from(place.origin.y),
                    f32::from(place.size.width),
                    f32::from(place.size.height),
                ])
            },
            maximized: matches!(self.bounds, WindowBounds::Maximized(_)),
        }
    }

    /// The saved page of a shared favorite, if this window opened it.
    pub fn favorite_state(&self, favorite: FavoriteId) -> Option<Vec<u8>> {
        self.favorites()
            .find(|tab| tab.favorite == Some(favorite))
            .and_then(Tab::state)
    }

    /// Whether something changed since the session was last written.
    pub fn take_dirty(&mut self) -> bool {
        std::mem::take(&mut self.dirty)
    }

    fn changed(&mut self, cx: &mut Context<Self>) {
        self.dirty = true;
        cx.notify();
    }

    // MARK: Waking and sleeping

    /// Gives a sleeping tab its page back, where it was.
    fn wake(&mut self, id: TabId, cx: &mut Context<Self>) {
        let host = self.host;
        let events = self.events.clone();
        let Some(tab) = self.tab(id) else { return };
        if tab.web.is_some() {
            return;
        }
        let profile = self.profile_for(tab, cx);
        let blocking = blocks_ads(cx, &tab.url);
        let picture = tab.opened() && self.previews.contains_key(&id);
        let claude = self.is_claude_tab(id);
        let rules = if blocking { adblock_lists(cx) } else { Vec::new() };
        let Some(tab) = self.tab_mut(id) else { return };
        tab.blocking = Some(blocking);
        tab.freed = 0;
        let sink: platform::Sink = Rc::new(move |event| {
            let _ = events.unbounded_send(event);
        });
        let web = Rc::new(
            WebView::extension_page(id, host, sink.clone(), &tab.url)
                .unwrap_or_else(|| WebView::new(id, host, sink, profile.as_deref())),
        );
        web.set_blocking(&rules, blocking);
        web.set_site_zoom(sites::zoom_for(cx, &tab.url));
        if tab.muted {
            web.set_muted(true);
        }
        // Claude's page: before it loads, so its first document is too.
        if claude {
            web.set_claude(true);
        }
        // An extension's page opens afresh: its history is not worth the
        // risk of a state saved before the extension could serve it.
        if is_extension_page(&tab.url) {
            tab.saved_state = None;
        }
        if let Some(state) = tab.saved_state.take() {
            web.restore_interaction_state(&state);
            tab.loading = true;
        } else if tab.opened() {
            web.load(&tab.url);
            tab.loading = true;
        }
        tab.web = Some(web);
        if picture {
            self.waking = Some(id);
            // Whatever WebKit says, the page shows after a few seconds.
            cx.spawn(async move |this, cx| {
                cx.background_executor().timer(WAKE_PICTURE_AT_MOST).await;
                let _ = this.update(cx, |browser, cx| browser.reveal_woken(id, cx));
            })
            .detach();
        }
    }

    /// The woken page is drawn: it takes the place of its picture.
    fn reveal_woken(&mut self, id: TabId, cx: &mut Context<Self>) {
        if self.waking != Some(id) {
            return;
        }
        self.waking = None;
        if self.active == Some(id) {
            self.show_active();
        }
        cx.notify();
    }

    /// Where a tab's cookies and logins live: the private window's own
    /// store, the space's profile, or Sail's.
    fn profile_for(&self, tab: &Tab, cx: &App) -> Option<String> {
        if let Some(private) = &self.private {
            return Some(private.clone());
        }
        let space = match tab.place {
            Place::Space(space) => self.spaces.iter().find(|other| other.id == space),
            Place::Favorite => None,
        };
        space
            .and_then(|space| space.profile.clone())
            .or_else(|| cx.global::<Settings>().profile.clone())
    }

    pub fn is_private(&self) -> bool {
        self.private.is_some()
    }

    /// Closes a tab's page and keeps what is needed to reopen it.
    fn sleep(&mut self, id: TabId) {
        if self.active == Some(id) {
            return;
        }
        self.auto_pip.forget(id);
        self.forget_floating(id);
        if self.docked == Some(id) {
            self.docked = None;
        }
        // What the page's process holds now; nothing when another awake
        // tab shares the process, which then stays.
        let pid = self.tab(id).and_then(|tab| tab.web.as_ref()).and_then(|web| web.process_id());
        let shared = pid.is_some_and(|pid| {
            self.tabs.iter().any(|other| {
                other.id != id && other.web.as_ref().and_then(|web| web.process_id()) == Some(pid)
            })
        });
        let freed = match pid {
            Some(pid) if !shared => platform::processes::footprint(pid).unwrap_or_default(),
            _ => 0,
        };
        let Some(tab) = self.tab_mut(id) else { return };
        let Some(web) = tab.web.take() else { return };
        tab.saved_state = web.interaction_state();
        tab.loading = false;
        tab.media = MediaState::default();
        tab.freed = freed;
    }

    /// The tabs asleep, and the memory they gave back by sleeping.
    pub fn sleeping(&self) -> (usize, u64) {
        self.tabs
            .iter()
            .filter(|tab| tab.asleep() && tab.opened())
            .fold((0, 0), |(count, freed), tab| (count + 1, freed + tab.freed))
    }

    /// This window's tabs, for the memory log.
    pub fn memory_tabs(&self) -> Vec<crate::memory_log::TabSample> {
        self.tabs
            .iter()
            .map(|tab| crate::memory_log::TabSample {
                site: url::Url::parse(&tab.url)
                    .ok()
                    .and_then(|url| url.host_str().map(|host| host.trim_start_matches("www.").to_string()))
                    .unwrap_or_default(),
                awake: tab.web.is_some(),
                shown: self.in_sight(tab.id),
                favorite: tab.place == Place::Favorite,
                playing: tab.media.audible,
                pid: tab.web.as_ref().and_then(|web| web.process_id()),
            })
            .collect()
    }

    fn put_idle_tabs_to_sleep(&mut self, cx: &mut Context<Self>) {
        let now = Instant::now();
        let mut rule = cx.global::<Settings>().sleep_rule();
        // Memory running short shortens the wait, whatever was chosen.
        rule.after = sail_core::sleep_wait(rule.after, platform::system::memory_pressure());
        let space = self.current_space().id;
        let awake: Vec<AwakeTab> = self
            .tabs
            .iter()
            .filter(|tab| tab.web.is_some())
            .map(|tab| AwakeTab {
                id: tab.id,
                idle: now.duration_since(tab.last_active),
                shown: self.in_sight(tab.id),
                media: tab.media,
                place: match tab.place {
                    Place::Favorite => Where::Favorite,
                    Place::Space(id) if id == space => Where::ThisSpace,
                    Place::Space(_) => Where::OtherSpace,
                },
                busy: tab.claude_at.is_some_and(|at| now.duration_since(at) < sail_core::sleep::CLAUDE_HOLDS),
            })
            .collect();
        let sleepy = tabs_to_sleep(&awake, rule);
        if sleepy.is_empty() {
            return;
        }
        for id in sleepy {
            self.sleep(id);
        }
        cx.notify();
    }

    // MARK: Tabs

    pub fn window_handle(&self) -> AnyWindowHandle {
        self.window
    }

    /// Opens each address or search in a new tab of the current space; the
    /// last one is selected. Says whether any tab opened.
    pub fn open_addresses(
        &mut self,
        addresses: &[String],
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let mut opened = false;
        let urls: Vec<String> = addresses
            .iter()
            .filter_map(|text| crate::settings::resolve(cx, text))
            .collect();
        for url in urls {
            self.open_tab(Some(url), window, cx);
            opened = true;
        }
        opened
    }

    /// Opens a tab at the top of the current space and selects it.
    fn open_tab(&mut self, url: Option<String>, window: &mut Window, cx: &mut Context<Self>) {
        let space = self.current_space().id;
        let mut tab = Tab::new(new_tab_id(), Place::Space(space));
        if let Some(url) = url {
            tab.url = url;
        }
        self.insert_tab(tab, window, cx);
    }

    /// Puts a tab at the top of its space and selects it.
    fn insert_tab(&mut self, tab: Tab, window: &mut Window, cx: &mut Context<Self>) {
        let id = tab.id;
        let first = self
            .tabs
            .iter()
            .position(|other| other.place == tab.place)
            .unwrap_or(self.tabs.len());
        self.tabs.insert(first, tab);
        self.activate(Some(id), window, cx);
    }

    /// Keeps a page another page opened, in its opener's space.
    fn adopt_page(
        &mut self,
        opener: TabId,
        page: NewPage,
        url: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let web = page.0;
        if self.is_claude_tab(opener) {
            return self.claude_adopt(opener, web, url, window, cx);
        }
        let space = match self.tab(opener).map(|tab| tab.place) {
            Some(Place::Space(space)) => space,
            _ => self.current_space().id,
        };
        let mut tab = Tab::new(web.tab(), Place::Space(space));
        tab.url = url;
        tab.loading = true;
        tab.opener = Some(opener);
        let blocking = blocks_ads(cx, &tab.url);
        web.set_blocking(&if blocking { adblock_lists(cx) } else { Vec::new() }, blocking);
        tab.blocking = Some(blocking);
        web.set_site_zoom(sites::zoom_for(cx, &tab.url));
        tab.web = Some(web);
        self.insert_tab(tab, window, cx);
        self.focus_page(window, cx);
    }

    /// ⌘⇧T: the last closed tab, back in its space with its history.
    fn reopen_closed_tab(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(closed) = self.closed.pop() else { return };
        let space = if self.space_index(closed.space).is_some() {
            closed.space
        } else {
            self.current_space().id
        };
        let mut tab = Tab::new(new_tab_id(), Place::Space(space));
        tab.recorded = closed.url.clone();
        tab.url = closed.url;
        tab.title = closed.title;
        tab.saved_state = closed.state;
        self.insert_tab(tab, window, cx);
        self.focus_page(window, cx);
    }

    /// Selects a tab, or none. The tab left behind may send its video to
    /// picture-in-picture.
    pub fn activate(&mut self, id: Option<TabId>, window: &mut Window, cx: &mut Context<Self>) {
        // Going to the tab whose video Sail sent to its window brings the
        // video back; one the user sent stays until they bring it back.
        if let Some(floating) = self.floating
            && Some(floating.id) == id
            && floating.by_sail
        {
            self.unfloat(floating.id, false);
        }
        // Leaving a tab still waking: its picture has no more use.
        if self.waking.is_some() && self.waking != id {
            self.waking = None;
        }
        if let Some(split) = self.split
            && id != self.active
        {
            if id == Some(split) {
                // The page beside comes to the left, the other goes right.
                self.split = self.active;
                self.active = id;
                self.changed(cx);
                return;
            }
            self.end_split(cx);
        }
        if let Some(previous) = self.active
            && Some(previous) != id
        {
            // What was found, and the link under the pointer, belonged to
            // the page left behind.
            self.close_find(false, window, cx);
            if let Some(status) = &self.status {
                status.hide();
            }
            self.keep_preview(previous, cx);
            self.leave(previous, true, cx);
            if let Some(tab) = self.tab_mut(previous) {
                tab.last_active = Instant::now();
            }
        }
        self.active = id;
        if let Some(id) = id {
            if self.docked == Some(id) {
                self.undock(id);
            }
            self.wake(id, cx);
            let place = self.tab(id).map(|tab| tab.place);
            if let Some(Place::Space(space)) = place
                && let Some(index) = self.space_index(space)
            {
                self.current = index;
                self.spaces[index].selected = Some(id);
            }
            if let Some(tab) = self.tab_mut(id) {
                tab.last_active = Instant::now();
            }
        }
        self.show_active();
        self.changed(cx);
    }

    fn close_tab(&mut self, id: TabId, window: &mut Window, cx: &mut Context<Self>) {
        let Some(index) = self.tabs.iter().position(|tab| tab.id == id) else {
            return;
        };
        let place = self.tabs[index].place;
        let was_active = self.active == Some(id);

        // A favorite stays: closing it only puts it to sleep.
        if place == Place::Favorite {
            if was_active {
                let next = self.current_space().selected;
                self.activate(next, window, cx);
            }
            self.sleep(id);
            self.changed(cx);
            return;
        }

        let siblings: Vec<TabId> = self
            .tabs
            .iter()
            .filter(|tab| tab.place == place)
            .map(|tab| tab.id)
            .collect();
        let position = siblings.iter().position(|sibling| *sibling == id).unwrap_or(0);
        // A page another opened goes back to its opener, as a sign-in
        // window does when it is done.
        let opener = self.tabs[index]
            .opener
            .filter(|opener| self.tab(*opener).is_some());
        let next = opener.or_else(|| {
            siblings
                .get(position + 1)
                .or_else(|| position.checked_sub(1).and_then(|previous| siblings.get(previous)))
                .copied()
        });

        if let (Place::Space(space), true, false) = (place, self.tabs[index].opened(), self.quiet_close) {
            let tab = &self.tabs[index];
            self.closed.push(ClosedTab {
                url: tab.url.clone(),
                title: tab.title.clone(),
                state: tab.state(),
                space,
            });
            if self.closed.len() > CLOSED_KEPT {
                self.closed.remove(0);
            }
        }
        self.auto_pip.forget(id);
        self.forget_floating(id);
        if self.docked == Some(id) {
            self.docked = None;
        }
        for space in &mut self.spaces {
            if space.selected == Some(id) {
                space.selected = None;
            }
        }
        self.tabs.remove(index);
        self.previews.remove(&id);
        if self.previewed == Some(id) {
            self.hide_preview();
        }
        if was_active {
            self.active = None;
            self.activate(next, window, cx);
        }
        self.changed(cx);
    }

    /// Moves a tab to the favorites, or a favorite back to the space. The
    /// shared list changes, and every window follows it.
    fn toggle_favorite(&mut self, id: TabId, cx: &mut Context<Self>) {
        let Some(index) = self.tabs.iter().position(|tab| tab.id == id) else {
            return;
        };
        let mut tab = self.tabs.remove(index);
        let space = self.current_space().id;
        if let Some(favorite) = tab.favorite.take() {
            tab.place = Place::Space(space);
            let first = self
                .tabs
                .iter()
                .position(|other| other.place == Place::Space(space))
                .unwrap_or(self.tabs.len());
            self.tabs.insert(first, tab);
            if self.active == Some(id) {
                self.spaces[self.current].selected = Some(id);
            }
            library::remove_favorite(favorite, cx);
        } else {
            for space in &mut self.spaces {
                if space.selected == Some(id) {
                    space.selected = None;
                }
            }
            tab.favorite = Some(library::add_favorite(tab.url.clone(), tab.title.clone(), cx));
            tab.place = Place::Favorite;
            let after_favorites = self
                .tabs
                .iter()
                .rposition(|other| other.place == Place::Favorite)
                .map_or(0, |last| last + 1);
            self.tabs.insert(after_favorites, tab);
        }
        self.changed(cx);
    }

    /// Puts the active page in the panel, and brings its video back if Sail
    /// sent it to picture-in-picture.
    fn show_active(&mut self) {
        let Some(id) = self.active else { return };
        let bounds = self.content.get();
        let Some(tab) = self.tab(id) else { return };
        let Some(web) = tab.web.clone() else { return };
        if let Some(bounds) = bounds {
            place(&web, bounds);
        }
        // A woken page stays hidden behind its picture until drawn.
        web.set_visible(tab.opened() && self.waking != Some(id));
        if self.auto_pip.on_return(id) {
            web.set_picture_in_picture(false);
        }
    }

    /// The tab left the user's view. Its video moves to picture-in-picture
    /// if someone was watching it; `hide` hides its page too, once the
    /// video has had time to move.
    fn leave(&mut self, id: TabId, hide: bool, cx: &mut Context<Self>) {
        // Its video is in Sail's window already.
        if self.floating_tab() == Some(id) {
            return;
        }
        // In full screen the page is in WebKit's window, not in the tab.
        if self.tab(id).and_then(|tab| tab.web.as_ref()).is_some_and(|web| web.is_fullscreen()) {
            return;
        }
        let other_pip = self.floating.is_some() || self.tabs.iter().any(|other| other.id != id && other.media.pip);
        let Some(tab) = self.tab_mut(id) else { return };
        let Some(web) = tab.web.clone() else { return };
        // What the page does now, not what it last said: a frame gone
        // while its video played no longer counts (`media_now`).
        if let Some(now) = web.media_now() {
            tab.media = now;
        }
        let media = tab.media;
        let dismissed = self.pip_dismissed == Some(id);
        // Leaving for another tab, the video can stay in sight in the
        // sidebar instead of the system's window.
        if hide
            && platform::system::VIDEO_IN_SIDEBAR
            && cx.global::<Settings>().pip_in_sidebar
            && !cx.global::<Settings>().sidebar_hidden
            && !self.compact
            && self.docked.is_none()
            && self.auto_pip.entered().is_none()
            && media.watching
            && !media.framed
            && !media.pip
            && !other_pip
        {
            self.dock(id);
            return;
        }
        if !dismissed && self.auto_pip.on_leave(id, media, other_pip) {
            // Sail's own window, where there is one; else the system's.
            if self.float(id, true) {
                self.auto_pip.cancel(id);
                return;
            }
            if hide {
                web.fade_out();
            }
            web.set_picture_in_picture(true);
        } else if hide {
            web.set_visible(false);
        }
    }

    // MARK: Docked video

    /// Shrinks a tab's page into the slot at the bottom of the sidebar,
    /// with its video filling it. The view is placed when the sidebar draws.
    fn dock(&mut self, id: TabId) {
        let Some(web) = self.tab(id).and_then(|tab| tab.web.clone()) else {
            return;
        };
        web.set_passthrough(true);
        web.isolate_video(true);
        web.set_visible(true);
        self.docked = Some(id);
    }

    /// Puts the docked page back as it was; hidden, unless it is the tab
    /// being shown.
    fn undock(&mut self, id: TabId) {
        if self.docked != Some(id) {
            return;
        }
        self.docked = None;
        self.dock_press = None;
        let Some(web) = self.tab(id).and_then(|tab| tab.web.clone()) else {
            return;
        };
        web.isolate_video(false);
        web.set_dock_scale(None);
        web.set_passthrough(false);
        if self.active != Some(id) {
            web.set_visible(false);
        }
    }

    /// The docked video leaves for a picture-in-picture window, which the
    /// user can put anywhere: Sail's own, else the system's.
    pub fn pop_out_docked(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(id) = self.docked else { return };
        self.dock_press = None;
        if self.float(id, false) {
            cx.notify();
            return;
        }
        if let Some(web) = self.tab(id).and_then(|tab| tab.web.clone()) {
            web.set_picture_in_picture(true);
        }
        cx.spawn_in(window, async move |this, cx| {
            cx.background_executor().timer(PIP_SETTLE).await;
            let _ = this.update(cx, |this, cx| {
                this.undock(id);
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    /// Back to the docked video's tab.
    pub fn return_to_docked(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(id) = self.docked {
            self.activate(Some(id), window, cx);
            self.focus_page(window, cx);
        }
    }

    /// Pauses the docked video and lets its page go.
    pub fn close_docked(&mut self, cx: &mut Context<Self>) {
        let Some(id) = self.docked else { return };
        if let Some(tab) = self.tab(id)
            && let Some(web) = tab.web.clone()
            && tab.media.playing
        {
            web.toggle_playback();
        }
        self.undock(id);
        cx.notify();
    }

    pub fn toggle_docked_playback(&mut self) {
        if let Some(web) = self.docked.and_then(|id| self.tab(id)).and_then(|tab| tab.web.clone()) {
            web.toggle_playback();
        }
    }

    // MARK: Sail's picture-in-picture

    pub fn floating_tab(&self) -> Option<TabId> {
        self.floating.map(|floating| floating.id)
    }

    /// Whether the tab's page is in sight: in the panel, beside it, docked
    /// in the sidebar or in Sail's picture-in-picture window.
    fn in_sight(&self, id: TabId) -> bool {
        self.active == Some(id) || self.split == Some(id) || self.docked == Some(id) || self.floating_tab() == Some(id)
    }

    /// Moves a tab's video into Sail's own picture-in-picture window (as
    /// large as the user wants, its time bar usable); `by_sail` when Sail
    /// does it by itself. False where there is none, for the system's:
    /// a video in another site's frame, another window's video in it, or
    /// Windows.
    fn float(&mut self, id: TabId, by_sail: bool) -> bool {
        let Some(tab) = self.tab(id) else { return false };
        let Some(web) = tab.web.clone() else { return false };
        if tab.media.pip {
            return false;
        }
        if let Some(other) = self.floating_tab()
            && other != id
        {
            self.unfloat(other, true);
        }
        let docked = self.docked == Some(id);
        if docked {
            self.undock(id);
        }
        if !web.float() {
            if docked {
                self.dock(id);
            }
            return false;
        }
        self.floating = Some(FloatingTab { id, by_sail, docked });
        true
    }

    /// Brings the floating video back to its page: shown if the tab is in
    /// view, back in the sidebar if it was docked there (`redock`), else
    /// hidden with its tab.
    fn unfloat(&mut self, id: TabId, redock: bool) {
        let Some(floating) = self.floating.filter(|floating| floating.id == id) else { return };
        self.floating = None;
        let Some(web) = self.tab(id).and_then(|tab| tab.web.clone()) else { return };
        web.unfloat();
        if self.active == Some(id) {
            self.show_active();
        } else if self.split == Some(id) {
            web.set_visible(true);
        } else if redock && floating.docked && self.docked.is_none() {
            self.dock(id);
        }
    }

    /// The tab is closing or going to sleep: its page leaves the window.
    fn forget_floating(&mut self, id: TabId) {
        if self.floating_tab() == Some(id) {
            self.floating = None;
            if let Some(web) = self.tab(id).and_then(|tab| tab.web.clone()) {
                web.unfloat();
            }
        }
    }

    /// New blocking rules arrived: every open page uses them from now on.
    /// New blocking rules, or a change of where ads are blocked: every open
    /// page gets the rules its site should have, from its next request on.
    fn apply_rules(&mut self, cx: &mut Context<Self>) {
        let lists = adblock_lists(cx);
        let generic = cx.global::<Adblock>().generic.as_ref().map(Rc::as_ptr);
        let new_generic = generic != self.generic_rules;
        self.generic_rules = generic;
        for tab in &mut self.tabs {
            let Some(web) = &tab.web else { continue };
            let blocking = blocks_ads(cx, &tab.url);
            web.set_blocking(if blocking { &lists } else { &[] }, blocking);
            tab.blocking = Some(blocking);
            // New rules for classes and ids: the page says again what it has.
            if new_generic && blocking {
                web.hide_generic_again();
            }
        }
    }

    /// A page said which classes and ids appeared in it: the adblock hides
    /// those its rules name, unless the site is exempt or not blocked.
    fn hide_generic(&mut self, id: TabId, url: &str, classes: &[String], ids: &[String], cx: &mut Context<Self>) {
        let Some(web) = self.tab(id).and_then(|tab| tab.web.clone()) else { return };
        if !blocks_ads(cx, url) {
            web.hide_generic(&[], &[], true);
            return;
        }
        // Not read yet: the page is asked again when the rules arrive.
        let Some(generic) = cx.global::<Adblock>().generic.clone() else { return };
        match generic.matching(url, classes.iter().map(String::as_str), ids.iter().map(String::as_str)) {
            None => web.hide_generic(&[], &[], true),
            Some((classes, ids)) if !classes.is_empty() || !ids.is_empty() => web.hide_generic(&classes, &ids, false),
            Some(_) => {}
        }
    }

    /// A page that moved to another site gets that site's blocking.
    fn follow_site_rules(&mut self, id: TabId, cx: &mut Context<Self>) {
        let Some(tab) = self.tab(id) else { return };
        let Some(web) = tab.web.clone() else { return };
        let blocking = blocks_ads(cx, &tab.url);
        if tab.blocking == Some(blocking) {
            return;
        }
        let lists = if blocking { adblock_lists(cx) } else { Vec::new() };
        web.set_blocking(&lists, blocking);
        if let Some(tab) = self.tab_mut(id) {
            tab.blocking = Some(blocking);
        }
    }

    /// Lets ads load on the site in view, or blocks them again, and reloads
    /// the page so the change shows.
    fn toggle_site_adblock(&mut self, id: TabId, cx: &mut Context<Self>) {
        let Some(tab) = self.tab(id) else { return };
        let Some(site) = site_of(&tab.url) else { return };
        let web = tab.web.clone();
        let blocks = cx.global::<SiteStore>().0.blocks_ads(&site);
        sites::update(cx, |sites| sites.set_blocks_ads(&site, !blocks));
        if let Some(tab) = self.tab_mut(id) {
            tab.blocked = 0;
            tab.blocked_hosts.clear();
        }
        self.apply_rules(cx);
        if let Some(web) = web {
            web.reload();
        }
    }

    fn on_toggle_site_adblock(&mut self, _: &ToggleSiteAdblock, _: &mut Window, cx: &mut Context<Self>) {
        if let Some(id) = self.active {
            self.toggle_site_adblock(id, cx);
        }
    }

    fn on_toggle_site_adblock_by_id(
        &mut self,
        action: &ToggleSiteAdblockById,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.toggle_site_adblock(action.0, cx);
    }

    // MARK: Spaces

    fn switch_space(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        if index >= self.spaces.len() {
            return;
        }
        self.current = index;
        let space = &self.spaces[index];
        let target = space
            .selected
            .filter(|selected| self.tab(*selected).is_some())
            .or_else(|| self.space_tabs(space.id).next().map(|tab| tab.id));
        self.activate(target, window, cx);
    }

    fn new_space(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let id = self.next_id();
        let name = format!("Spazio {}", self.spaces.len() + 1);
        self.spaces.push(Space::named(id, name));
        self.switch_space(self.spaces.len() - 1, window, cx);
        self.start_rename(id, window, cx);
    }

    fn delete_space(&mut self, id: SpaceId, window: &mut Window, cx: &mut Context<Self>) {
        if self.spaces.len() <= 1 {
            return;
        }
        let Some(index) = self.space_index(id) else { return };
        let closing: Vec<TabId> = self.space_tabs(id).map(|tab| tab.id).collect();
        for tab in &closing {
            self.auto_pip.forget(*tab);
            self.forget_floating(*tab);
        }
        if self.docked.is_some_and(|docked| closing.contains(&docked)) {
            self.docked = None;
        }
        let active_closing = self.active.is_some_and(|active| closing.contains(&active));
        self.tabs.retain(|tab| tab.place != Place::Space(id));
        self.spaces.remove(index);
        if active_closing {
            self.active = None;
        }
        let next = index.min(self.spaces.len() - 1);
        self.switch_space(next, window, cx);
    }

    pub fn start_rename(&mut self, id: SpaceId, window: &mut Window, cx: &mut Context<Self>) {
        let name = self
            .spaces
            .iter()
            .find(|space| space.id == id)
            .map(|space| space.name.clone())
            .or_else(|| {
                self.spaces
                    .iter()
                    .flat_map(|space| space.folders.iter())
                    .find(|folder| folder.id == id)
                    .map(|folder| folder.name.clone())
            });
        let Some(name) = name else { return };
        let input = cx.new(|cx| InputState::new(window, cx).default_value(name));
        let subscription = cx.subscribe_in(&input, window, move |this, input, event, window, cx| {
            match event {
                InputEvent::PressEnter { .. } | InputEvent::Blur => {
                    let name = input.read(cx).value().trim().to_string();
                    this.finish_rename(id, name, window, cx);
                }
                InputEvent::Change | InputEvent::Focus => {}
            }
        });
        input.update(cx, |input, cx| {
            input.focus(window, cx);
            input.select_all(window, cx);
        });
        focus_host(self.host);
        self.renaming = Some(Renaming {
            space: id,
            input,
            _subscription: subscription,
        });
        cx.notify();
    }

    fn finish_rename(&mut self, id: SpaceId, name: String, window: &mut Window, cx: &mut Context<Self>) {
        if self.renaming.as_ref().is_none_or(|renaming| renaming.space != id) {
            return;
        }
        self.renaming = None;
        if !name.is_empty() {
            if let Some(space) = self.spaces.iter_mut().find(|space| space.id == id) {
                space.name = name;
            } else if let Some(folder) = self.spaces.iter_mut().flat_map(|space| space.folders.iter_mut()).find(|folder| folder.id == id) {
                folder.name = name;
            }
        }
        window.focus(&self.focus, cx);
        self.changed(cx);
    }

    // MARK: Window

    /// Decides again, a moment from now, whether the page is in view: one
    /// of Sail's windows gained or lost the keyboard.
    pub fn schedule_in_view(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        cx.spawn_in(window, async move |this, cx| {
            cx.background_executor().timer(IN_VIEW_SETTLE).await;
            let _ = this.update_in(cx, |this, window, cx| this.update_in_view(window, cx));
        })
        .detach();
    }

    /// The page is in view while any of the window can be seen: covered by
    /// another window, minimized, on another desktop, it is not. Losing
    /// the keyboard is not enough: a click on another screen, or another
    /// app beside Sail, leaves the video in sight.
    fn update_in_view(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let overlay_active = self.palette.is_some_and(|palette| palette.is_active(cx));
        if !window.is_window_active()
            && !overlay_active
            && let Some(status) = &self.status
        {
            status.hide();
        }
        let in_view = self.visible;
        if in_view == self.in_view {
            return;
        }
        self.in_view = in_view;
        // The active page and the docked video both leave the user's view;
        // only one can have the system's window, the active page first.
        // Back in view: the video Sail sent out as the window left it.
        if in_view
            && let Some(floating) = self.floating
            && floating.by_sail
            && (self.active == Some(floating.id) || floating.docked)
        {
            self.unfloat(floating.id, true);
        }
        // A page of this window gone to full screen took the window out of
        // view: the user watches it there, nothing leaves for a window.
        let fullscreen = self.tabs.iter().any(|tab| tab.web.as_ref().is_some_and(|web| web.is_fullscreen()));
        let watched: Vec<TabId> = self.active.into_iter().chain(self.docked).collect();
        for id in watched {
            if !in_view && fullscreen {
                continue;
            }
            if in_view {
                if self.auto_pip.on_return(id)
                    && let Some(web) = self.tab(id).and_then(|tab| tab.web.clone())
                {
                    web.set_picture_in_picture(false);
                }
            } else {
                self.leave(id, false, cx);
            }
        }
        cx.notify();
    }

    // MARK: Pages

    fn on_web_event(&mut self, event: WebEvent, window: &mut Window, cx: &mut Context<Self>) {
        if std::env::var_os("SAIL_DEBUG").is_some() {
            eprintln!("sail: {event:?}");
        }
        match event {
            WebEvent::Changed(id) => {
                // The woken page finished loading: a moment for WebKit to
                // draw it, then it replaces the picture. (Committed is too
                // early: the page is still blank then.)
                if self.waking == Some(id)
                    && self
                        .tab(id)
                        .and_then(|tab| tab.web.as_ref())
                        .is_some_and(|web| web.has_page() && !web.is_loading())
                {
                    cx.spawn(async move |this, cx| {
                        cx.background_executor().timer(WAKE_PICTURE_SETTLE).await;
                        let _ = this.update(cx, |browser, cx| browser.reveal_woken(id, cx));
                    })
                    .detach();
                }
                let Some(tab) = self.tab_mut(id) else { return };
                let title_before = tab.title.clone();
                let site_before = site_of(&tab.url);
                tab.refresh();
                // Another site, another count of what was blocked.
                if site_of(&tab.url) != site_before {
                    tab.blocked = 0;
                    tab.blocked_hosts.clear();
                }
                let (url, title) = (tab.url.clone(), tab.title.clone());
                let claude_tab = self.is_claude_tab(id);
                let Some(tab) = self.tab_mut(id) else { return };
                if url != tab.recorded && !tab.loading {
                    tab.recorded = url.clone();
                    // Claude's browsing stays out of the user's history.
                    if self.private.is_none() && !claude_tab {
                        HistoryStore::record(cx, &url, &title);
                    }
                } else if title != title_before && url == tab.recorded {
                    HistoryStore::set_title(cx, &url, &title);
                }
                // A page that moved to another site takes that site's zoom
                // and blocking.
                if let Some(web) = self.tab(id).and_then(|tab| tab.web.clone()) {
                    web.set_site_zoom(sites::zoom_for(cx, &url));
                }
                self.follow_site_rules(id, cx);
                self.apply_boost(id);
                let favorite = self.tab(id).and_then(|tab| tab.favorite);
                if let Some(favorite) = favorite
                    && !url.is_empty()
                {
                    library::update_favorite(favorite, &url, &title, cx);
                }
                // A new document in the floating window: the video and the
                // controls take their places again.
                if self.floating_tab() == Some(id)
                    && let Some(web) = self.tab(id).and_then(|tab| tab.web.clone())
                    && !web.is_loading()
                {
                    web.float_again();
                }
                self.dirty = true;
            }
            WebEvent::Media(id, media) => {
                if let Some(tab) = self.tab_mut(id) {
                    let was_playing = tab.media.playing;
                    tab.media = media;
                    // Playing again: the window may open by itself again.
                    if !was_playing && media.playing && self.pip_dismissed == Some(id) {
                        self.pip_dismissed = None;
                    }
                }
                self.auto_pip.on_state(id, media);
            }
            WebEvent::PipResult { tab, on, done } => {
                if on && !done {
                    self.auto_pip.cancel(tab);
                }
                if on && done {
                    // The window macOS opens for it, once it is there.
                    cx.spawn(async move |_, cx| {
                        for wait in [300, 900] {
                            cx.background_executor().timer(Duration::from_millis(wait)).await;
                            cx.update(|_| platform::system::enlarge_pip_windows());
                        }
                    })
                    .detach();
                }
                if on {
                    let delay = if done { PIP_SETTLE } else { Duration::ZERO };
                    self.hide_later(tab, delay, window, cx);
                }
            }
            WebEvent::PipReturn(id) => {
                self.activate(Some(id), window, cx);
                cx.activate(true);
                window.activate_window();
            }
            WebEvent::FloatBack(id) => {
                self.unfloat(id, false);
                self.activate(Some(id), window, cx);
                cx.activate(true);
                window.activate_window();
                self.focus_page(window, cx);
            }
            WebEvent::FloatClose(id) => {
                // Closed (its ×, no video found, or taken by another
                // window): not again by itself until the video plays.
                if self.floating_tab() == Some(id) {
                    self.pip_dismissed = Some(id);
                }
                self.unfloat(id, false);
                cx.notify();
            }
            // The page's own button: Sail's window, or back from it.
            WebEvent::FloatRequest(id) => {
                if self.floating_tab() == Some(id) {
                    self.unfloat(id, false);
                } else if !self.float(id, false)
                    && let Some(web) = self.tab(id).and_then(|tab| tab.web.clone())
                {
                    web.set_picture_in_picture(true);
                }
                cx.notify();
            }
            WebEvent::Peek(url) => self.open_peek(url, window, cx),
            WebEvent::InstallExtension(id) => crate::extensions::install_from_store(&id, cx),
            WebEvent::LoginSent { host, user, password, .. } => self.offer_to_keep(host, user, password.0, window, cx),
            WebEvent::LoginField { tab, host, rect } => self.offer_logins(tab, host, rect, window, cx),
            WebEvent::OpenTab { url, background } => {
                if background {
                    self.open_tab_behind(url, cx);
                } else {
                    self.open_tab(Some(url), window, cx);
                }
            }
            WebEvent::PageFocused(_) => {
                if !self.focus.is_focused(window) && self.renaming.is_none() {
                    window.focus(&self.focus, cx);
                }
            }
            WebEvent::Hover(id, url) => self.show_link(id, url),
            WebEvent::InspectorOpened(id) => self.style_inspector(id, cx),
            // A shortcut the engine heard first (Windows), run as GPUI would
            // have, once this update is over.
            WebEvent::Keystroke(keys) => {
                if let Ok(keystroke) = gpui::Keystroke::parse_with_os(&keys, cx.platform_info().os) {
                    window.defer(cx, move |window, cx| {
                        window.dispatch_keystroke(keystroke, cx);
                    });
                }
            }
            WebEvent::Inspect { tab, x, y } => self.inspect_at(tab, x, y, window, cx),
            WebEvent::Resource(tab, event) => self.devtools_resource(tab, event, cx),
            WebEvent::Devtools(id, batch) => self.devtools_batch(id, &batch, cx),
            WebEvent::HideScan { tab, url, classes, ids } => self.hide_generic(tab, &url, &classes, &ids, cx),
            WebEvent::Blocked { tab, host, url } => {
                crate::stats::blocked(cx);
                self.devtools_blocked(tab, &url, cx);
                if let Some(tab) = self.tab_mut(tab) {
                    tab.blocked += 1;
                    *tab.blocked_hosts.entry(host).or_default() += 1;
                }
            }
            WebEvent::Icon(id, icon) => {
                if let Some(tab) = self.tab(id) {
                    let page = tab.url.clone();
                    Favicons::fetch(icon, &page, cx);
                }
            }
            WebEvent::IconPng(id, png) => {
                if let Some(tab) = self.tab(id)
                    && let Ok(png) = BASE64.decode(png.as_bytes())
                {
                    let page = tab.url.clone();
                    Favicons::store(&png, &page, cx);
                }
            }
            WebEvent::DownloadStarted { tab, download } => {
                let profile = self.tab(tab).and_then(|tab| self.profile_for(tab, cx));
                downloads::started(download, profile, cx);
                // Claude's downloads ask the user on the window; the
                // sidebar stays as it is.
                let claude = self.is_claude_tab(tab);
                self.downloads_open |= !claude;
                self.quiet_close = claude;
                // A tab opened only for the file has nothing to show.
                let empty = self.tab(tab).is_some_and(|tab| {
                    tab.place != Place::Favorite
                        && tab.web.as_ref().is_some_and(|web| !web.has_page())
                });
                if empty {
                    self.close_tab(tab, window, cx);
                }
                self.quiet_close = false;
            }
            WebEvent::DownloadNamed { id, path } => downloads::named(id, path, cx),
            WebEvent::DownloadFinished(id) => downloads::finished(id, cx),
            WebEvent::DownloadFailed { id, resume } => downloads::failed(id, resume, cx),
            WebEvent::DownloadResumed(download) => downloads::resumed(download, cx),
            WebEvent::Attention(id) => {
                // Claude's pages never come in front of the user by themselves.
                if self.active != Some(id) && self.tab(id).is_some() && !self.is_claude_tab(id) {
                    self.activate(Some(id), window, cx);
                }
            }
            WebEvent::NewPage { opener, page, url } => {
                self.adopt_page(opener, page, url, window, cx);
            }
            WebEvent::Permission(request) => self.on_permission(request, window, cx),
            WebEvent::CloseRequested(id) => self.close_tab(id, window, cx),
            WebEvent::Crashed(id) => {
                if let Some(web) = self.tab(id).and_then(|tab| tab.web.clone()) {
                    web.reload();
                }
            }
            WebEvent::Extension(asked) => {
                if let Some(request) = asked.take() {
                    self.on_extension_request(request, window, cx);
                }
            }
        }
        cx.notify();
    }

    /// A page asks for the camera, the microphone or the location: the
    /// answer given once and for all, or a question on its tab.
    fn on_permission(&mut self, request: PermissionRequest, window: &mut Window, cx: &mut Context<Self>) {
        // Claude's pages get no camera, microphone or location, and ask
        // the user nothing.
        if self.is_claude_tab(request.tab) {
            if let Some(web) = self.tab(request.tab).and_then(|tab| tab.web.clone()) {
                web.claude_note(format!("The page asked for {}: Sail said no; Claude's tabs never get it.", request.permission.asks_for()));
            }
            request.answer(false);
            return;
        }
        if let Some(allowed) = sites::permission(cx, &request.site, request.permission) {
            request.answer(allowed);
            return;
        }
        if self.active != Some(request.tab) && self.tab(request.tab).is_some() {
            self.activate(Some(request.tab), window, cx);
        }
        let site = if request.site.is_empty() {
            "Questa pagina".to_string()
        } else {
            request.site.clone()
        };
        let title = format!("{site} vuole usare {}", request.permission.asks_for());
        let app = cx.to_async();
        dialogs::ask(
            self.host,
            &title,
            "Consentilo solo ai siti di cui ti fidi.",
            "Consenti",
            "Non consentire",
            move |answer| {
                request.answer(answer.allowed);
                if answer.remember {
                    app.update(|cx| {
                        sites::update(cx, |sites| {
                            sites.set_permission(&request.site, request.permission, Some(answer.allowed));
                        });
                    });
                }
            },
        );
    }

    // MARK: Zoom and printing

    /// The zoom of the page in view.
    pub fn active_zoom(&self) -> f64 {
        self.active_tab()
            .and_then(|tab| tab.web.as_ref())
            .map_or(1.0, |web| web.site_zoom())
    }

    /// Every open page takes its site's zoom, after a change in any window.
    fn apply_site_zooms(&mut self, cx: &mut Context<Self>) {
        for tab in &self.tabs {
            if let Some(web) = &tab.web {
                web.set_site_zoom(sites::zoom_for(cx, &tab.url));
            }
        }
        cx.notify();
    }

    fn change_zoom(&mut self, change: impl FnOnce(f64) -> f64, cx: &mut Context<Self>) {
        let Some(site) = self.active_tab().and_then(|tab| site_of(&tab.url)) else {
            return;
        };
        let zoom = change(cx.global::<SiteStore>().0.zoom(&site));
        sites::update(cx, |sites| sites.set_zoom(&site, zoom));
    }

    pub fn on_zoom_in(&mut self, _: &ZoomIn, _: &mut Window, cx: &mut Context<Self>) {
        self.change_zoom(|zoom| step_zoom(zoom, true), cx);
    }

    pub fn on_zoom_out(&mut self, _: &ZoomOut, _: &mut Window, cx: &mut Context<Self>) {
        self.change_zoom(|zoom| step_zoom(zoom, false), cx);
    }

    pub fn on_zoom_reset(&mut self, _: &ZoomReset, _: &mut Window, cx: &mut Context<Self>) {
        self.change_zoom(|_| 1.0, cx);
    }

    fn on_print(&mut self, _: &Print, _: &mut Window, _: &mut Context<Self>) {
        if let Some(web) = self.active_tab().and_then(|tab| tab.web.clone()) {
            web.print();
        }
    }

    fn on_reopen_closed_tab(&mut self, _: &ReopenClosedTab, window: &mut Window, cx: &mut Context<Self>) {
        self.reopen_closed_tab(window, cx);
    }

    /// Hides a page that went to picture-in-picture, unless it was selected
    /// again meanwhile.
    fn hide_later(&self, id: TabId, delay: Duration, window: &mut Window, cx: &mut Context<Self>) {
        cx.spawn_in(window, async move |this, cx| {
            if !delay.is_zero() {
                cx.background_executor().timer(delay).await;
            }
            let _ = this.update(cx, |this, _| {
                if this.active != Some(id)
                    && this.docked != Some(id)
                    && let Some(web) = this.tab(id).and_then(|tab| tab.web.clone())
                {
                    web.set_visible(false);
                }
            });
        })
        .detach();
    }

    // MARK: Command bar

    /// Where the page panel is in the window, the overlays' frame.
    fn page_rect(&self, window: &Window, cx: &App) -> Bounds<Pixels> {
        self.content.get().unwrap_or_else(|| {
            let size = window.viewport_size();
            Bounds {
                origin: point(px(self.sidebar_width_now(cx)), px(crate::style::GAP)),
                size: gpui::size(
                    size.width - px(self.sidebar_width_now(cx) + crate::style::GAP),
                    size.height - px(2. * crate::style::GAP),
                ),
            }
        })
    }

    /// Opens the command bar over the page: for a new tab (⌘T), or for the
    /// tab in view with its address ready to change (⌘L).
    pub fn open_palette(&mut self, mode: PaletteMode, window: &mut Window, cx: &mut Context<Self>) {
        if self.palette.is_some() {
            return;
        }
        let text = match mode {
            PaletteMode::ThisTab => self.active_tab().map(|tab| tab.url.clone()).unwrap_or_default(),
            PaletteMode::NewTab | PaletteMode::History | PaletteMode::Archive | PaletteMode::Launcher => String::new(),
        };
        let browser = cx.entity().downgrade();
        let parent = self.window;
        let rect = self.page_rect(window, cx);
        // The bar is made while this window is being updated: it gets the
        // tabs now, rather than reading them back.
        let tabs = self.palette_tabs();
        // On the new tab the bar opens where its search field is.
        let on_start = !self.active_tab().is_some_and(Tab::opened);
        let anchor = self.start_search.get().filter(|_| on_start && mode == PaletteMode::NewTab).map(|field| Bounds {
            origin: point(field.origin.x - rect.origin.x, field.origin.y - rect.origin.y),
            size: field.size,
        });
        // The page stays as it is: the bar lays macOS's glass under itself.
        self.palette = overlay::open_over(window, self.host, rect, true, false, cx, move |window, cx| {
            cx.new(|cx| Palette::new(browser, parent, mode, text, tabs, anchor, window, cx))
        });
        cx.notify();
    }

    /// The command bar closed; `give_back` returns the keyboard to the page.
    pub fn palette_closed(&mut self, give_back: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.palette = None;
        if give_back && self.active_tab().is_some_and(Tab::opened) {
            self.focus_page(window, cx);
        }
        self.schedule_in_view(window, cx);
        cx.notify();
    }

    /// This window's open tabs for the command bar, the most recent first.
    pub fn palette_tabs(&self) -> Vec<TabEntry> {
        let mut tabs: Vec<&Tab> = self.tabs.iter().filter(|tab| tab.opened()).collect();
        tabs.sort_by_key(|tab| std::cmp::Reverse(tab.last_active));
        tabs.into_iter()
            .map(|tab| TabEntry {
                id: tab.id,
                title: tab.label(),
                url: tab.url.clone(),
                active: self.active == Some(tab.id),
            })
            .collect()
    }

    /// Does what was chosen in the command bar.
    pub fn run_palette_choice(
        &mut self,
        choice: Choice,
        new_tab: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match choice {
            Choice::Go { url, .. } | Choice::Page { url, .. } => {
                if new_tab || self.active.is_none() {
                    self.open_tab(Some(url), window, cx);
                    self.focus_page(window, cx);
                } else {
                    self.load_url(url, window, cx);
                }
            }
            Choice::Tab { id, .. } => {
                self.activate(Some(id), window, cx);
                self.focus_page(window, cx);
            }
            Choice::Command(command) => {
                self.focus_page(window, cx);
                window.dispatch_action(command.action(), cx);
            }
            Choice::Activity { .. } => {
                if self.day_panel != Some(day_panel::DayPanel::Activities) {
                    self.toggle_day_panel(day_panel::DayPanel::Activities, window, cx);
                }
            }
            Choice::Note { path, .. } => self.open_note(path, window, cx),
            Choice::Download { path, .. } => downloads::open(&path),
        }
    }

    // MARK: Find in page

    /// ⌘F: the find bar at the top of the page, or back to it if open.
    fn open_find(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.active_tab().is_some_and(|tab| tab.web.is_some()) {
            return;
        }
        let bar = match &self.find {
            Some(bar) => bar.clone(),
            None => {
                let browser = cx.entity().downgrade();
                let query = self.find_query.clone();
                let bar = cx.new(|cx| FindBar::new(browser, query, window, cx));
                self.find = Some(bar.clone());
                bar
            }
        };
        // The keyboard leaves the page for GPUI's field.
        focus_host(self.host);
        bar.update(cx, |bar, cx| bar.focus(window, cx));
        cx.notify();
    }

    /// Closes the find bar and clears what it found; `give_back` returns
    /// the keyboard to the page.
    pub fn close_find(&mut self, give_back: bool, window: &mut Window, cx: &mut Context<Self>) {
        if self.find.take().is_none() {
            return;
        }
        if let Some(web) = self.active_tab().and_then(|tab| tab.web.clone()) {
            web.clear_find();
        }
        if give_back {
            self.focus_page(window, cx);
        }
        cx.notify();
    }

    /// Finds `text` in the page in view and tells the find bar what came of
    /// it; `fresh` starts from the top.
    pub fn find_in_page(&mut self, text: String, backwards: bool, fresh: bool, cx: &mut Context<Self>) {
        self.find_query = text.clone();
        let Some(web) = self.active_tab().and_then(|tab| tab.web.clone()) else { return };
        if text.trim().is_empty() {
            web.clear_find();
            return;
        }
        let Some(bar) = &self.find else { return };
        if fresh {
            web.clear_find();
        }
        let app = cx.to_async();
        let found_bar = bar.downgrade();
        let found_app = app.clone();
        web.find(&text, backwards, move |found| {
            found_app.update(|cx| {
                let _ = found_bar.update(cx, |bar, cx| bar.show_result(Some(found), None, cx));
            });
        });
        let count_bar = bar.downgrade();
        web.count_matches(&text, move |count| {
            app.update(|cx| {
                let _ = count_bar.update(cx, |bar, cx| bar.show_result(None, Some(count), cx));
            });
        });
    }

    fn on_find(&mut self, _: &Find, window: &mut Window, cx: &mut Context<Self>) {
        self.open_find(window, cx);
    }

    fn on_find_next(&mut self, _: &FindNext, window: &mut Window, cx: &mut Context<Self>) {
        self.step_find(false, window, cx);
    }

    fn on_find_previous(&mut self, _: &FindPrevious, window: &mut Window, cx: &mut Context<Self>) {
        self.step_find(true, window, cx);
    }

    /// ⌘G and ⌘⇧G: the next or previous match of the last search.
    fn step_find(&mut self, backwards: bool, window: &mut Window, cx: &mut Context<Self>) {
        if self.find.is_none() {
            self.open_find(window, cx);
        }
        let query = self.find_query.clone();
        if !query.trim().is_empty() {
            self.find_in_page(query, backwards, false, cx);
        }
    }

    /// The find bar, for the page panel to show above the page.
    pub fn find_bar(&self) -> Option<Entity<FindBar>> {
        self.find.clone()
    }

    /// Closes the command bar and the find bar with the window.
    fn close_overlays(&mut self, cx: &mut Context<Self>) {
        if let Some(palette) = self.palette.take() {
            palette.close(cx);
        }
        if let Some(status) = &self.status {
            status.hide();
        }
    }

    /// The link under the pointer in the page in view, at its corner.
    fn show_link(&self, id: TabId, url: Option<String>) {
        let Some(status) = &self.status else { return };
        match (url, self.content.get()) {
            (Some(url), Some(page)) if self.active == Some(id) && self.in_view => status.show(
                &pretty_url(&url),
                [
                    f64::from(page.origin.x),
                    f64::from(page.origin.y),
                    f64::from(page.size.width),
                    f64::from(page.size.height),
                ],
            ),
            _ => status.hide(),
        }
    }

    // MARK: Moving tabs

    /// Lets a dragged tab go: in place of another, at the top of a space,
    /// or among the favorites.
    pub fn drop_tab(&mut self, id: TabId, target: DropTarget, window: &mut Window, cx: &mut Context<Self>) {
        let Some(was_favorite) = self.tab(id).map(|tab| tab.place == Place::Favorite) else {
            return;
        };
        match target {
            DropTarget::Before(other) if other == id => return,
            DropTarget::Favorites => {
                if !was_favorite {
                    self.toggle_favorite(id, cx);
                }
            }
            DropTarget::Before(other) => match self.tab(other).map(|tab| tab.place) {
                Some(Place::Favorite) => {
                    if !was_favorite {
                        self.toggle_favorite(id, cx);
                    }
                    let favorite = self.tab(id).and_then(|tab| tab.favorite);
                    let before = self.tab(other).and_then(|tab| tab.favorite);
                    if let Some(favorite) = favorite {
                        library::move_favorite(favorite, before, cx);
                    }
                }
                Some(Place::Space(space)) => self.move_into_space(id, space, Some(other), cx),
                None => return,
            },
            DropTarget::Space(space) => self.move_into_space(id, space, None, cx),
            DropTarget::Folder(folder) => {
                let space = self.spaces.iter().find(|space| space.folders.iter().any(|other| other.id == folder)).map(|space| space.id);
                if let Some(space) = space {
                    self.move_into_space(id, space, None, cx);
                    self.put_in_folder(id, Some(folder), cx);
                }
            }
        }
        self.follow_active(window, cx);
        self.changed(cx);
    }

    fn on_move_tab_to_space(&mut self, action: &MoveTabToSpace, window: &mut Window, cx: &mut Context<Self>) {
        self.drop_tab(action.0, DropTarget::Space(action.1), window, cx);
    }

    /// Puts a tab in a space, before `before` or at its top. A favorite
    /// leaves the shared favorites, as when unpinned.
    fn move_into_space(&mut self, id: TabId, space: SpaceId, before: Option<TabId>, cx: &mut Context<Self>) {
        let Some(index) = self.tabs.iter().position(|tab| tab.id == id) else { return };
        let mut tab = self.tabs.remove(index);
        let favorite = if tab.place == Place::Favorite { tab.favorite.take() } else { None };
        if tab.place != Place::Space(space) {
            tab.folder = None;
        }
        tab.place = Place::Space(space);
        for other in &mut self.spaces {
            if other.id != space && other.selected == Some(id) {
                other.selected = None;
            }
        }
        let at = sail_core::order::landing(
            &self.tabs,
            |other| Some(other.id) == before,
            |other| other.place == Place::Space(space),
        );
        self.tabs.insert(at, tab);
        if let Some(favorite) = favorite {
            library::remove_favorite(favorite, cx);
        }
    }

    /// The tab in view moved to another space: the sidebar follows it.
    fn follow_active(&mut self, _: &mut Window, _: &mut Context<Self>) {
        let Some(Place::Space(space)) = self.active_tab().map(|tab| tab.place) else {
            return;
        };
        if let Some(index) = self.space_index(space) {
            self.current = index;
            self.spaces[index].selected = self.active;
        }
    }

    // MARK: Sidebar

    /// The sidebar's width now: while its edge is dragged, where the
    /// pointer is; otherwise the settings'; none when it is hidden.
    pub fn sidebar_width_now(&self, cx: &App) -> f32 {
        if cx.global::<Settings>().sidebar_hidden { 0. } else { self.sidebar_width(cx) }
    }

    /// The sidebar's width when it is out, hidden or not.
    pub fn sidebar_width(&self, cx: &App) -> f32 {
        if self.compact {
            return compact::COMPACT_WIDTH;
        }
        self.full_width(cx)
    }

    /// The whole sidebar's width: as dragged or set, wider while a note
    /// is written in it.
    pub fn full_width(&self, cx: &App) -> f32 {
        let width = self.resizing.unwrap_or_else(|| cx.global::<Settings>().sidebar_width());
        if self.day_panel == Some(day_panel::DayPanel::Notes) && self.day.note.is_some() {
            width.max(note_page::NOTE_WIDTH)
        } else {
            width
        }
    }

    // MARK: The site's settings

    /// The button in the address field: the site's adblock, permissions,
    /// zoom and data, in a menu of macOS.
    pub fn show_site_menu(&mut self, position: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        let Some(tab) = self.active_tab() else { return };
        let Some(site) = site_of(&tab.url) else { return };
        let (id, media) = (tab.id, tab.media);
        window.focus(&self.focus, cx);
        let sites = &cx.global::<SiteStore>().0;
        let mut menu = NativeMenu::new()
            .menu_with_icon_disabled(site.clone(), menu_icon("icons/globe.svg"), true, Box::new(ReloadTabById(id)))
            .separator();
        if cx.global::<Settings>().adblock {
            menu = menu.menu_with_check(
                "Adblock su questo sito",
                sites.blocks_ads(&site),
                Box::new(ToggleSiteAdblockById(id)),
            );
        }
        for (label, key, permission) in [
            ("Fotocamera", "camera", Permission::Camera),
            ("Microfono", "microphone", Permission::Microphone),
            ("Posizione", "location", Permission::Location),
        ] {
            let answer = sites.permission(&site, permission);
            let shown = match answer {
                None => "chiedi",
                Some(true) => "consentita",
                Some(false) => "bloccata",
            };
            let choice = |allowed| Box::new(SetSitePermission(site.clone(), key.into(), allowed));
            let answers = NativeMenu::new()
                .menu_with_check("Chiedi ogni volta", answer.is_none(), choice(None))
                .menu_with_check("Consenti", answer == Some(true), choice(Some(true)))
                .menu_with_check("Blocca", answer == Some(false), choice(Some(false)));
            menu = menu.submenu(format!("{label}: {shown}"), answers);
        }
        let zoom = self.active_zoom();
        menu = menu
            .separator()
            .submenu(
                format!("Zoom: {}", sail_core::sites::zoom_label(zoom)),
                NativeMenu::new()
                    .menu("Ingrandisci", Box::new(ZoomIn))
                    .menu("Riduci", Box::new(ZoomOut))
                    .menu_with_disabled("Dimensioni reali", (zoom - 1.).abs() < 0.001, Box::new(ZoomReset)),
            );
        let floating = self.floating_tab() == Some(id);
        if media.watching || media.pip || floating {
            menu = menu.menu_with_check("Picture in picture", media.pip || floating, Box::new(TogglePictureInPicture));
        }
        menu.separator()
            .menu_with_icon("Lettura semplificata", menu_icon("icons/book-open.svg"), Box::new(ReaderMode))
            .menu_with_icon("Traduci in italiano", menu_icon("icons/languages.svg"), Box::new(TranslatePage))
            .menu_with_icon("Boost per questo sito…", menu_icon("icons/paintbrush.svg"), Box::new(EditBoost))
            .menu_with_icon(platform::system::ADD_SITE_APP, menu_icon("icons/app-window.svg"), Box::new(AddToDock))
            .separator()
            .menu_with_icon("Copia indirizzo", menu_icon("icons/copy.svg"), Box::new(CopyTabAddress(id)))
            .menu_with_icon("Cancella cookie e dati del sito", menu_icon("icons/cookie.svg"), Box::new(ClearSiteData(site)))
            .separator()
            .menu_with_icon("Impostazioni dei siti…", menu_icon("icons/settings-2.svg"), Box::new(crate::menus::OpenSettings))
            .show(position, window, cx);
    }

    fn on_set_site_permission(&mut self, action: &SetSitePermission, _: &mut Window, cx: &mut Context<Self>) {
        let SetSitePermission(site, key, allowed) = action.clone();
        let permission = match key.as_str() {
            "camera" => Permission::Camera,
            "microphone" => Permission::Microphone,
            "location" => Permission::Location,
            _ => return,
        };
        sites::update(cx, |sites| sites.set_permission(&site, permission, allowed));
    }

    fn on_clear_site_data(&mut self, action: &ClearSiteData, _: &mut Window, cx: &mut Context<Self>) {
        let site = action.0.clone();
        let profile = cx.global::<Settings>().profile.clone();
        let web = self.active_tab().and_then(|tab| tab.web.clone());
        platform::system::clear_site_data(profile.as_deref(), &site, move || {
            if let Some(web) = web {
                web.reload();
            }
        });
    }

    /// Shows Sail's cursor again where the mouse is outside the pages: at
    /// once, and when the mouse has rested a moment, after a page's late
    /// change of cursor has arrived.
    pub fn refresh_cursor(&mut self, cx: &mut Context<Self>) {
        platform::refresh_cursor(self.host);
        self.cursor_refresh = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_millis(150)).await;
            let _ = this.update(cx, |this, _| platform::refresh_cursor(this.host));
        }));
    }

    /// The sidebar's width when nobody drags its edge.
    pub fn reset_sidebar_width(&mut self, cx: &mut Context<Self>) {
        self.resizing = None;
        crate::settings::update(cx, |settings| settings.sidebar_width = crate::style::SIDEBAR_WIDTH);
        cx.notify();
    }

    /// ⇧⌘H: home, the new tab with its backdrop: an empty tab of the
    /// space if there is one, else a new one, without the command bar.
    /// Home is a place of its own, not a tab: no tab is chosen, the start
    /// page shows, and the house is lit (`at_home`). A tab chosen leaves it.
    pub(super) fn on_go_home(&mut self, _: &GoHome, window: &mut Window, cx: &mut Context<Self>) {
        if self.at_home() {
            return;
        }
        self.activate(None, window, cx);
        // Back in this space later: home again, not the tab left.
        self.spaces[self.current].selected = None;
        window.focus(&self.focus, cx);
        cx.notify();
    }

    /// At home: no tab chosen, the start page in view.
    pub(super) fn at_home(&self) -> bool {
        self.active.is_none()
    }

    /// ⌘S: the sidebar never goes away any more; closing it leaves the
    /// compact one, with only icons.
    fn on_toggle_sidebar(&mut self, _: &ToggleSidebar, window: &mut Window, cx: &mut Context<Self>) {
        self.on_toggle_compact_sidebar(&ToggleCompactSidebar, window, cx);
    }

    /// ⌘S: this window's sidebar with only icons, or whole again; the
    /// other windows stay as they are.
    pub(super) fn on_toggle_compact_sidebar(&mut self, _: &ToggleCompactSidebar, window: &mut Window, cx: &mut Context<Self>) {
        self.set_compact(!self.compact, window, cx);
    }

    /// This window's sidebar with only icons, or whole.
    pub fn set_compact(&mut self, compact: bool, window: &mut Window, cx: &mut Context<Self>) {
        // A video docked in the sidebar would not fit.
        if compact && self.docked.is_some() {
            self.pop_out_docked(window, cx);
        }
        if compact {
            self.downloads_open = false;
        }
        self.compact = compact;
        self.changed(cx);
        cx.notify();
    }

    /// ⇧⌘J: the downloads in the sidebar, whole for them.
    pub(super) fn on_show_downloads(&mut self, _: &ShowDownloads, _: &mut Window, cx: &mut Context<Self>) {
        if self.compact {
            self.compact = false;
            self.changed(cx);
            self.downloads_open = true;
        } else {
            self.downloads_open = !self.downloads_open;
        }
        self.day_panel = None;
        cx.notify();
    }

    /// ⇧⌘K, ⇧⌘E, ⇧⌘U: the activities, the notes, the time.
    pub(super) fn on_show_activities(&mut self, _: &ShowActivities, window: &mut Window, cx: &mut Context<Self>) {
        self.toggle_day_panel(day_panel::DayPanel::Activities, window, cx);
    }

    pub(super) fn on_show_notes(&mut self, _: &ShowNotes, window: &mut Window, cx: &mut Context<Self>) {
        self.toggle_day_panel(day_panel::DayPanel::Notes, window, cx);
    }

    pub(super) fn on_show_time(&mut self, _: &ShowTime, window: &mut Window, cx: &mut Context<Self>) {
        self.toggle_day_panel(day_panel::DayPanel::Time, window, cx);
    }

    // MARK: Panels

    /// The sections: history, downloads, themes, settings. From the button
    /// at the bottom of the sidebar.
    pub(super) fn on_show_sections(&mut self, _: &ShowSections, window: &mut Window, cx: &mut Context<Self>) {
        use crate::popover::{PopoverKind, SECTIONS_WIDTH, sections_height};
        self.open_popover(PopoverKind::Sections, SECTIONS_WIDTH, sections_height(), 0, window, cx);
    }

    /// What the adblock stopped on the page in view, and from where.
    pub(super) fn on_show_adblock(&mut self, _: &ShowAdblock, window: &mut Window, cx: &mut Context<Self>) {
        use crate::popover::{ADBLOCK_WIDTH, MOST_HOSTS, PopoverKind, adblock_height};
        let hosts = self.adblock_summary(cx).hosts.len().min(MOST_HOSTS);
        self.open_popover(PopoverKind::Adblock, ADBLOCK_WIDTH, adblock_height(hosts), hosts, window, cx);
    }

    fn open_popover(
        &mut self,
        kind: crate::popover::PopoverKind,
        width: f32,
        height: f32,
        room: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        use crate::popover::{MARGIN, Popover, PopoverKind};
        if let Some(open) = self.popover.take() {
            open.close(cx);
        }
        if self
            .popover_closed
            .is_some_and(|(closed, at)| closed == kind && at.elapsed() < Duration::from_millis(300))
        {
            return;
        }
        let beside = self.compact;
        let viewport = window.viewport_size();
        let (vw, vh) = (f32::from(viewport.width), f32::from(viewport.height));
        // From the shield in the address field: under it, its right edge
        // on the shield's. From the sections button, or anything in the
        // compact sidebar: beside it, or above it.
        let shield = self.shield_bounds.get().filter(|_| kind == PopoverKind::Adblock && !beside);
        let anchor = shield.or_else(|| self.sections_bounds.get());
        let (x, y) = match (anchor, shield.is_some()) {
            (Some(area), true) => (f32::from(area.right()) - width + 6., f32::from(area.bottom()) + 6.),
            (Some(area), false) if beside => (f32::from(area.right()) + 10., f32::from(area.bottom()) - height),
            (Some(area), false) => (f32::from(area.left()) - 4., f32::from(area.top()) - height - 8.),
            (None, _) => (self.sidebar_width_now(cx) + 16., 16.),
        };
        let x = x.clamp(8., (vw - width - 8.).max(8.));
        let y = y.clamp(8., (vh - height - 8.).max(8.));
        let rect = Bounds {
            origin: point(px(x - MARGIN), px(y - MARGIN)),
            size: gpui::size(px(width + 2. * MARGIN), px(height + 2. * MARGIN)),
        };
        let browser = cx.entity().downgrade();
        let parent = self.window;
        let opening = crate::popover::Opening { room, summary: self.adblock_summary(cx), compact: self.compact };
        self.popover_kind = Some(kind);
        self.popover = overlay::open_over(window, self.host, rect, true, false, cx, move |window, cx| {
            cx.new(|cx| Popover::new(browser, parent, kind, opening, window, cx))
        });
        cx.notify();
    }

    /// Whether this panel is open.
    pub fn popover_is(&self, kind: crate::popover::PopoverKind) -> bool {
        self.popover.is_some() && self.popover_kind == Some(kind)
    }

    /// A panel closed.
    pub fn popover_closed(&mut self, kind: crate::popover::PopoverKind, cx: &mut Context<Self>) {
        self.popover = None;
        self.popover_closed = Some((kind, Instant::now()));
        cx.notify();
    }

    /// A row of a panel: its action, where this window has its keys.
    pub fn run_menu_action(&mut self, action: Box<dyn gpui::Action>, window: &mut Window, cx: &mut Context<Self>) {
        // A row may open another panel: this one is gone already.
        self.popover_closed = None;
        window.focus(&self.focus, cx);
        window.dispatch_action(action, cx);
    }

    /// What the adblock did on the page in view.
    pub fn adblock_summary(&self, cx: &App) -> crate::popover::AdblockSummary {
        let tab = self.active_tab().filter(|tab| tab.opened());
        let site = tab.and_then(|tab| site_of(&tab.url));
        let mut hosts: Vec<(String, u32)> = tab
            .map(|tab| tab.blocked_hosts.iter().map(|(host, count)| (host.clone(), *count)).collect())
            .unwrap_or_default();
        hosts.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
        crate::popover::AdblockSummary {
            on: tab.is_some_and(|tab| blocks_ads(cx, &tab.url)),
            enabled: cx.global::<Settings>().adblock,
            blocked: tab.map(|tab| tab.blocked).unwrap_or_default(),
            hosts,
            site,
        }
    }

    /// ⌘Y: the command bar with the pages visited.
    fn on_show_history(&mut self, _: &ShowHistory, window: &mut Window, cx: &mut Context<Self>) {
        self.open_palette(PaletteMode::History, window, cx);
    }

    // MARK: Right-click menus

    /// The menu of a tab or a favorite, as macOS draws it: it can spill
    /// over the page, which GPUI's own menus cannot.
    pub fn show_tab_menu(&mut self, id: TabId, position: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        let Some(tab) = self.tab(id) else { return };
        let favorite = tab.place == Place::Favorite;
        let opened = tab.opened();
        // The chosen item is dispatched from what has GPUI's focus.
        window.focus(&self.focus, cx);
        let site = site_of(&tab.url);
        let mut menu = NativeMenu::new();
        let muted = tab.muted;
        if opened {
            menu = menu
                .menu("Ricarica", Box::new(ReloadTabById(id)))
                .menu("Duplica", Box::new(DuplicateTabById(id)))
                .menu("Copia indirizzo", Box::new(CopyTabAddress(id)))
                .menu(if muted { "Riattiva l'audio" } else { "Silenzia" }, Box::new(ToggleMuteById(id)))
                .separator();
        }
        if let Some(site) = site
            && cx.global::<Settings>().adblock
        {
            let label = if cx.global::<SiteStore>().0.blocks_ads(&site) {
                "Disattiva l'adblock su questo sito"
            } else {
                "Riattiva l'adblock su questo sito"
            };
            menu = menu.menu(label, Box::new(ToggleSiteAdblockById(id))).separator();
        }
        let others: Vec<(SpaceId, String)> = self
            .spaces
            .iter()
            .filter(|space| tab_space(self.tab(id)) != Some(space.id))
            .map(|space| (space.id, space.name.clone()))
            .collect();
        // A page of the user's that Claude may use, where it is.
        if crate::claude::is_on(cx) && !self.is_private() && opened && !self.is_claude_tab(id) {
            let lent = self.tab(id).is_some_and(|tab| tab.lent);
            menu = menu
                .menu(if lent { "Togli a Claude" } else { "Dai a Claude" }, Box::new(DayCommand(format!("claude-lend:{id}"))))
                .separator();
        }
        if !others.is_empty() {
            let mut spaces = NativeMenu::new();
            for (space, name) in others {
                spaces = spaces.menu(name, Box::new(MoveTabToSpace(id, space)));
            }
            menu = menu.submenu("Sposta in", spaces);
        }
        if let Some(Place::Space(space)) = self.tab(id).map(|tab| tab.place)
            && let Some(space) = self.spaces.iter().find(|other| other.id == space)
        {
            let current = self.tab(id).and_then(|tab| tab.folder);
            let mut folders = NativeMenu::new().menu("Nuova cartella con questa scheda", Box::new(NewFolderWithTab(id)));
            if !space.folders.is_empty() {
                folders = folders.separator();
                for folder in &space.folders {
                    folders = folders.menu_with_check(folder.name.clone(), current == Some(folder.id), Box::new(MoveTabToFolder(id, Some(folder.id))));
                }
                folders = folders.separator().menu_with_disabled("Fuori dalle cartelle", current.is_none(), Box::new(MoveTabToFolder(id, None)));
            }
            menu = menu.submenu("Cartella", folders);
        }
        if favorite {
            menu = menu.menu("Modifica preferito…", Box::new(DayCommand(format!("fav-edit:{id}"))));
        }
        menu.menu(
            if favorite { "Togli dai preferiti" } else { "Aggiungi ai preferiti" },
            Box::new(ToggleFavoriteById(id)),
        )
        .separator()
        .menu(if favorite { "Addormenta" } else { "Chiudi scheda" }, Box::new(CloseTabById(id)))
        .menu_with_disabled("Sposta in una nuova finestra", favorite || !opened, Box::new(MoveTabToNewWindow(id)))
        .menu_with_disabled(
            if self.split == Some(id) { "Esci dalla vista affiancata" } else { "Affianca alla scheda in vista" },
            self.active == Some(id) && self.split.is_none(),
            if self.split == Some(id) { Box::new(EndSplit) } else { Box::new(SplitWithTab(id)) },
        )
        .menu_with_disabled("Chiudi le altre schede", favorite, Box::new(CloseOtherTabsById(id)))
        .show(position, window, cx);
    }

    pub fn show_space_menu(&mut self, id: SpaceId, position: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        window.focus(&self.focus, cx);
        self.space_settings_menu(id, NativeMenu::new()).show(position, window, cx);
    }

    /// The spaces to go to, a new one, and this one's settings: from the
    /// space's name at the top of the sidebar.
    pub fn show_spaces_menu(&mut self, position: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        window.focus(&self.focus, cx);
        let mut menu = NativeMenu::new();
        for (index, space) in self.spaces.iter().enumerate() {
            if space.claude {
                continue;
            }
            let label = match &space.icon {
                Some(icon) => format!("{icon}  {}", space.name),
                None => space.name.clone(),
            };
            menu = menu.menu_with_check(label, index == self.current, Box::new(DayCommand(format!("space:{index}"))));
        }
        // Claude's space, last, while Claude may browse with Sail (and
        // never in a private window: Claude uses the user's accounts).
        if crate::claude::is_on(cx) && !self.is_private() {
            let here = self.current_space().claude;
            let label = self.spaces.iter().find(|space| space.claude).map_or(crate::claude::SPACE_NAME.to_string(), |space| space.name.clone());
            menu = menu.menu_with_check(label, here, Box::new(DayCommand("claude-space".into())));
        }
        menu = menu.separator().menu("Nuovo spazio", Box::new(NewSpace)).separator();
        let id = self.current_space().id;
        self.space_settings_menu(id, menu).show(position, window, cx);
    }

    /// A space's settings, added to a menu.
    fn space_settings_menu(&self, id: SpaceId, menu: NativeMenu) -> NativeMenu {
        let space = self.spaces.iter().find(|space| space.id == id);
        let color = space.and_then(|space| space.color.clone());
        let emoji = space.and_then(|space| space.icon.clone());
        let own_profile = space.is_some_and(|space| space.profile.is_some());
        let mut colors = NativeMenu::new().menu_with_check("Nessuno", color.is_none(), Box::new(SetSpaceColor(id, None)));
        for (name, hex) in crate::style::SPACE_COLORS {
            colors = colors.menu_with_check(*name, color.as_deref() == Some(*hex), Box::new(SetSpaceColor(id, Some((*hex).into()))));
        }
        let mut icons = NativeMenu::new().menu_with_check("Nessuna", emoji.is_none(), Box::new(SetSpaceIcon(id, None)));
        for icon in crate::style::SPACE_ICONS {
            icons = icons.menu_with_check(*icon, emoji.as_deref() == Some(*icon), Box::new(SetSpaceIcon(id, Some((*icon).into()))));
        }
        let menu = menu
            .menu("Rinomina spazio", Box::new(RenameSpace(id)))
            .submenu("Colore", colors)
            .submenu("Icona", icons)
            .menu_with_check("Cookie e accessi separati", own_profile, Box::new(ToggleSpaceProfile(id)));
        if self.spaces.len() > 1 {
            menu.separator().menu("Elimina spazio", Box::new(DeleteSpace(id)))
        } else {
            menu
        }
    }

    pub fn show_download_menu(&mut self, id: u64, position: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        window.focus(&self.focus, cx);
        NativeMenu::new()
            .menu(platform::system::SHOW_IN_FILES, Box::new(RevealDownload(id)))
            .separator()
            .menu("Togli dall'elenco", Box::new(ForgetDownload(id)))
            .show(position, window, cx);
    }

    fn on_close_tab_by_id(&mut self, action: &CloseTabById, window: &mut Window, cx: &mut Context<Self>) {
        self.close_tab(action.0, window, cx);
    }

    fn on_toggle_favorite_by_id(&mut self, action: &ToggleFavoriteById, _: &mut Window, cx: &mut Context<Self>) {
        self.toggle_favorite(action.0, cx);
    }

    fn on_reload_tab_by_id(&mut self, action: &ReloadTabById, _: &mut Window, cx: &mut Context<Self>) {
        let id = action.0;
        match self.tab(id).and_then(|tab| tab.web.clone()) {
            Some(web) => web.reload(),
            None => self.wake(id, cx),
        }
    }

    fn on_copy_tab_address(&mut self, action: &CopyTabAddress, _: &mut Window, cx: &mut Context<Self>) {
        if let Some(tab) = self.tab(action.0) {
            cx.write_to_clipboard(ClipboardItem::new_string(tab.url.clone()));
        }
    }

    fn on_rename_space(&mut self, action: &RenameSpace, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(index) = self.space_index(action.0) {
            if index != self.current {
                self.switch_space(index, window, cx);
            }
            self.start_rename(action.0, window, cx);
        }
    }

    fn on_delete_space(&mut self, action: &DeleteSpace, window: &mut Window, cx: &mut Context<Self>) {
        self.delete_space(action.0, window, cx);
    }

    fn on_reveal_download(&mut self, action: &RevealDownload, _: &mut Window, cx: &mut Context<Self>) {
        let path = cx
            .global::<downloads::Downloads>()
            .items
            .iter()
            .find(|item| item.id == action.0)
            .and_then(|item| item.path.clone());
        if let Some(path) = path {
            downloads::reveal(&path);
        }
    }

    fn on_forget_download(&mut self, action: &ForgetDownload, _: &mut Window, cx: &mut Context<Self>) {
        downloads::forget(action.0, cx);
    }

    /// Opens an address in the active tab, or in a new tab if none.
    pub fn load_url(&mut self, url: String, window: &mut Window, cx: &mut Context<Self>) {
        let Some(id) = self.active else {
            self.open_tab(Some(url), window, cx);
            self.focus_page(window, cx);
            return;
        };
        self.navigate(id, url, cx);
        self.show_active();
        self.focus_page(window, cx);
        self.changed(cx);
    }

    /// Loads `url` in a tab, waking it. A page of an extension needs a view
    /// of its own: going to one, or leaving one, makes a new view.
    fn navigate(&mut self, id: TabId, url: String, cx: &mut Context<Self>) {
        let swap = self
            .tab(id)
            .is_some_and(|tab| tab.web.is_some() && is_extension_page(&tab.url) != is_extension_page(&url));
        if swap && let Some(tab) = self.tab_mut(id) {
            tab.web = None;
            tab.saved_state = None;
            tab.url = url.clone();
            self.wake(id, cx);
        } else {
            self.wake(id, cx);
            if let Some(tab) = self.tab_mut(id) {
                tab.url = url.clone();
                if let Some(web) = &tab.web {
                    web.load(&url);
                }
            }
        }
        if let Some(tab) = self.tab_mut(id) {
            tab.title.clear();
            tab.loading = true;
        }
    }

    // MARK: Extensions

    /// A tab on an extension's page that woke before the extension loaded
    /// shows nothing: once the extension is there, it gets its view.
    pub fn revive_extension_pages(&mut self, cx: &mut Context<Self>) {
        let stale: Vec<TabId> = self
            .tabs
            .iter()
            .filter(|tab| {
                is_extension_page(&tab.url)
                    && tab.web.as_ref().is_some_and(|web| !web.is_extension_page())
                    && platform::extensions::serves(&tab.url)
            })
            .map(|tab| tab.id)
            .collect();
        if stale.is_empty() {
            return;
        }
        for id in stale {
            if let Some(tab) = self.tab_mut(id) {
                tab.web = None;
                tab.saved_state = None;
            }
            self.wake(id, cx);
        }
        self.show_active();
    }

    /// Tells the extensions what this window holds: each time it is drawn,
    /// and when it comes to the front or leaves it.
    pub fn sync_extensions(&self, window: &Window) {
        if !platform::extensions::supported() {
            return;
        }
        fn info(tab: &Tab, pinned: bool) -> platform::extensions::TabInfo<'_> {
            platform::extensions::TabInfo {
                id: tab.id,
                url: &tab.url,
                title: &tab.title,
                loading: tab.loading,
                pinned,
                audible: tab.media.audible,
                web: tab.web.as_deref(),
            }
        }
        let mut tabs: Vec<_> = self.favorites().map(|tab| info(tab, true)).collect();
        for space in &self.spaces {
            tabs.extend(self.space_tabs(space.id).map(|tab| info(tab, false)));
        }
        // Drawn often, it changes rarely: the same picture is not sent again.
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        for tab in &tabs {
            std::hash::Hash::hash(&(tab.id, tab.url, tab.title, tab.loading, tab.pinned, tab.audible), &mut hasher);
            std::hash::Hash::hash(&tab.web.map(|web| web as *const WebView as usize), &mut hasher);
        }
        std::hash::Hash::hash(&(self.active, window.is_window_active()), &mut hasher);
        let print = std::hash::Hasher::finish(&hasher);
        if self.extensions_print.replace(print) == print {
            return;
        }
        let events = self.events.clone();
        platform::extensions::sync_window(platform::extensions::WindowInfo {
            id: self.window.window_id().as_u64(),
            host: self.host,
            focused: window.is_window_active(),
            tabs,
            active: self.active,
            sink: Rc::new(move |event| {
                let _ = events.unbounded_send(event);
            }),
        });
    }

    /// A click on an extension's button: its popup opens beside it in the
    /// sidebar, under it in the slim bar.
    pub fn click_extension(&mut self, extension: &str, beside: bool) {
        let bounds = self.extension_buttons.borrow().get(&format!("{extension}:{beside}")).copied();
        let rect = bounds
            .map(|bounds| {
                [
                    f64::from(f32::from(bounds.origin.x)),
                    f64::from(f32::from(bounds.origin.y)),
                    f64::from(f32::from(bounds.size.width)),
                    f64::from(f32::from(bounds.size.height)),
                ]
            })
            .unwrap_or([0., 0., 28., 28.]);
        platform::extensions::perform_action(extension, self.active, self.host, rect, beside);
    }

    /// What an extension asks of this window or of one of its tabs.
    fn on_extension_request(
        &mut self,
        request: platform::extensions::Request,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        use platform::extensions::Request;
        match request {
            Request::Activate(id) => {
                if self.tab(id).is_some() {
                    self.activate(Some(id), window, cx);
                }
            }
            Request::Close(id) => self.close_tab(id, window, cx),
            Request::Load(id, url) => {
                if self.active == Some(id) {
                    self.load_url(url, window, cx);
                } else if self.tab(id).is_some() {
                    // A page behind the one in view loads hidden.
                    self.navigate(id, url, cx);
                    self.changed(cx);
                }
            }
            Request::Open { url, active, opened } => {
                let space = self.current_space().id;
                let mut tab = Tab::new(new_tab_id(), Place::Space(space));
                let id = tab.id;
                tab.url = url.unwrap_or_default();
                if active {
                    self.insert_tab(tab, window, cx);
                    self.focus_page(window, cx);
                } else {
                    // Behind the one in view, but loading, as in Chrome: the
                    // extension may want to work in it right away.
                    let first = self
                        .tabs
                        .iter()
                        .position(|other| other.place == tab.place)
                        .unwrap_or(self.tabs.len());
                    let opened = tab.opened();
                    self.tabs.insert(first, tab);
                    if opened {
                        self.wake(id, cx);
                    }
                    self.changed(cx);
                }
                self.sync_extensions(window);
                opened.send(Some(id));
            }
            Request::OpenWindow { urls, opened } => {
                let count = library::window_count(cx);
                let handle = open_window(SavedWindow::empty(), urls, HashMap::new(), count, cx);
                opened.send(handle.map(|handle| handle.window_id().as_u64()));
            }
            Request::Focus => {
                cx.activate(true);
                window.activate_window();
            }
            Request::CloseWindow => self.on_close_window(&CloseWindow, window, cx),
        }
    }

    /// Gives the page in view the keyboard.
    pub fn focus_page(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        window.focus(&self.focus, cx);
        if let Some(web) = self.active_tab().and_then(|tab| tab.web.clone()) {
            web.focus();
        }
    }

    // MARK: Actions

    /// ⌘T: the command bar, for a page in a new tab.
    pub fn on_new_tab(&mut self, _: &NewTab, window: &mut Window, cx: &mut Context<Self>) {
        self.open_palette(PaletteMode::NewTab, window, cx);
    }

    fn on_close_tab(&mut self, _: &CloseTab, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(id) = self.active {
            self.close_tab(id, window, cx);
        }
    }

    /// ⌘L: the command bar, with the address of the page in view.
    pub fn on_focus_address(&mut self, _: &FocusAddress, window: &mut Window, cx: &mut Context<Self>) {
        self.open_palette(PaletteMode::ThisTab, window, cx);
    }

    fn on_reload(&mut self, _: &Reload, _: &mut Window, _: &mut Context<Self>) {
        if let Some(web) = self.active_tab().and_then(|tab| tab.web.clone()) {
            web.reload();
        }
    }

    fn on_go_back(&mut self, _: &GoBack, _: &mut Window, _: &mut Context<Self>) {
        if let Some(web) = self.active_tab().and_then(|tab| tab.web.clone()) {
            web.go_back();
        }
    }

    fn on_go_forward(&mut self, _: &GoForward, _: &mut Window, _: &mut Context<Self>) {
        if let Some(web) = self.active_tab().and_then(|tab| tab.web.clone()) {
            web.go_forward();
        }
    }

    /// The tabs in sidebar order: favorites, then the current space.
    fn visible_order(&self) -> Vec<TabId> {
        let space = self.current_space().id;
        self.favorites()
            .chain(self.space_tabs(space))
            .map(|tab| tab.id)
            .collect()
    }

    fn step_tab(&mut self, step: isize, window: &mut Window, cx: &mut Context<Self>) {
        let order = self.visible_order();
        if order.is_empty() {
            return;
        }
        let position = self
            .active
            .and_then(|active| order.iter().position(|id| *id == active));
        let count = order.len() as isize;
        let next = match position {
            Some(position) => (position as isize + step).rem_euclid(count),
            None if step > 0 => 0,
            None => count - 1,
        };
        self.activate(Some(order[next as usize]), window, cx);
    }

    fn on_next_tab(&mut self, _: &NextTab, window: &mut Window, cx: &mut Context<Self>) {
        self.step_tab(1, window, cx);
    }

    fn on_previous_tab(&mut self, _: &PreviousTab, window: &mut Window, cx: &mut Context<Self>) {
        self.step_tab(-1, window, cx);
    }

    /// The menu's picture-in-picture: a choice of the user's, so Sail never
    /// brings it back by itself.
    fn on_toggle_pip(&mut self, _: &TogglePictureInPicture, _: &mut Window, cx: &mut Context<Self>) {
        let Some(tab) = self.active_tab() else { return };
        let (id, pip) = (tab.id, tab.media.pip);
        let Some(web) = tab.web.clone() else { return };
        self.auto_pip.cancel(id);
        if self.floating_tab() == Some(id) {
            self.unfloat(id, false);
        } else if pip || !self.float(id, false) {
            web.set_picture_in_picture(!pip);
        }
        cx.notify();
    }

    fn on_toggle_favorite(&mut self, _: &ToggleFavorite, _: &mut Window, cx: &mut Context<Self>) {
        if let Some(id) = self.active {
            self.toggle_favorite(id, cx);
        }
    }

    fn on_close_window(&mut self, _: &CloseWindow, window: &mut Window, cx: &mut Context<Self>) {
        platform::extensions::window_closed(self.window.window_id().as_u64());
        library::window_closing(&cx.entity().downgrade(), cx);
        window.remove_window();
    }

    fn on_new_space(&mut self, _: &NewSpace, window: &mut Window, cx: &mut Context<Self>) {
        self.new_space(window, cx);
    }

    fn on_next_space(&mut self, _: &NextSpace, window: &mut Window, cx: &mut Context<Self>) {
        let next = (self.current + 1) % self.spaces.len();
        self.switch_space(next, window, cx);
    }

    fn on_previous_space(&mut self, _: &PreviousSpace, window: &mut Window, cx: &mut Context<Self>) {
        let count = self.spaces.len();
        self.switch_space((self.current + count - 1) % count, window, cx);
    }

    fn on_address_escape(&mut self, _: &AddressEscape, window: &mut Window, cx: &mut Context<Self>) {
        // Escape while renaming a space keeps its old name.
        if self.renaming.take().is_some() {
            window.focus(&self.focus, cx);
            cx.notify();
            return;
        }
        if self.active_tab().is_some_and(Tab::opened) {
            self.focus_page(window, cx);
        }
        cx.notify();
    }
}

impl Focusable for Browser {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

/// Whether the page at `url` gets the blocking rules: adblock is on, and
/// not turned off for its site.
pub(super) fn blocks_ads(cx: &App, url: &str) -> bool {
    cx.global::<Settings>().adblock
        && site_of(url).is_none_or(|site| cx.global::<SiteStore>().0.blocks_ads(&site))
}

/// The space a tab is in, if it is not a favorite.
/// An icon for an item of a macOS menu, from Sail's icons.
fn menu_icon(path: &'static str) -> gpui_component::Icon {
    gpui_component::Icon::empty().path(path)
}

/// The blocking rules every page gets, with the annoyances' when chosen.
fn adblock_lists(cx: &App) -> Vec<platform::RuleList> {
    cx.global::<Adblock>().lists_for(cx.global::<Settings>().block_annoyances)
}

/// A page of an extension, which needs the extension's own view.
fn is_extension_page(url: &str) -> bool {
    url.starts_with("webkit-extension://")
}

fn tab_space(tab: Option<&Tab>) -> Option<SpaceId> {
    match tab?.place {
        Place::Space(space) => Some(space),
        Place::Favorite => None,
    }
}

/// Puts a page over the panel GPUI laid out for it.
fn place(web: &WebView, bounds: Bounds<Pixels>) {
    web.set_frame(
        f64::from(bounds.origin.x),
        f64::from(bounds.origin.y),
        f64::from(bounds.size.width),
        f64::from(bounds.size.height),
    );
}

impl Browser {
    /// From the settings: the window that changes a favorite, over this
    /// browser.
    pub fn edit_favorite(&mut self, id: crate::library::FavoriteId, window: &mut Window, cx: &mut Context<Self>) {
        self.show_site_window(Some(id), window, cx);
    }

    /// A favorite's address changed in its settings: its tab goes there.
    pub fn favorite_moved(&mut self, id: crate::library::FavoriteId, url: &str, cx: &mut Context<Self>) {
        let Some(tab) = self.tabs.iter().find(|tab| tab.favorite == Some(id)).map(|tab| (tab.id, tab.opened())) else { return };
        match tab {
            (tab, true) => self.navigate(tab, url.to_string(), cx),
            (tab, false) => {
                if let Some(tab) = self.tab_mut(tab) {
                    tab.url = url.to_string();
                }
            }
        }
        cx.notify();
    }

    /// A favorite's picture: the author's own, else its site's icon.
    pub(super) fn favorite_icon(tab: &Tab, cx: &App) -> Option<std::path::PathBuf> {
        tab.favorite
            .and_then(|id| crate::library::favorite(id, cx))
            .and_then(|favorite| favorite.icon)
            .filter(|icon| icon.exists())
            .or_else(|| Favicons::for_page(cx, &tab.url))
    }

    /// A favorite's name: the author's, else its page's title.
    pub(super) fn favorite_label(tab: &Tab, cx: &App) -> SharedString {
        tab.favorite
            .and_then(|id| crate::library::favorite(id, cx))
            .and_then(|favorite| favorite.name)
            .filter(|name| !name.trim().is_empty())
            .map(SharedString::from)
            .unwrap_or_else(|| tab.label())
    }

    /// An extension asked from the Chrome Web Store is in (or not): its
    /// pages say so on their button.
    pub fn tell_store(&self, id: &str, installed: bool) {
        for tab in self.tabs.iter().filter(|tab| tab.url.contains("chromewebstore.google.com")) {
            if let Some(web) = &tab.web {
                web.store_answer(id, installed);
            }
        }
    }
}
