//! What Sail remembers between launches: the favorites, shared by every
//! window, and each window with its spaces, its tabs, what was selected and
//! where it stood on screen.

use serde::{Deserialize, Serialize};

/// The name of the space a new window starts with.
pub const FIRST_SPACE: &str = "Personale";

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Session {
    /// The tiles at the top of the sidebar, the same in every window and
    /// every space.
    #[serde(default)]
    pub favorites: Vec<SavedTab>,
    #[serde(default)]
    pub windows: Vec<SavedWindow>,
    // Before Sail had several windows, the one window was written at the
    // top level. Read once, then written as `windows`.
    #[serde(default, skip_serializing)]
    spaces: Vec<SavedSpace>,
    #[serde(default, skip_serializing)]
    current_space: usize,
    #[serde(default, skip_serializing)]
    selected_favorite: Option<usize>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SavedWindow {
    #[serde(default)]
    pub spaces: Vec<SavedSpace>,
    #[serde(default)]
    pub current_space: usize,
    /// A favorite was selected last, rather than a tab of the space.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub selected_favorite: Option<usize>,
    /// Where the window stood: left, top, width, height, in points (for a
    /// maximized window, where it goes back to).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bounds: Option<[f32; 4]>,
    /// The window filled the screen (maximized, on Windows).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub maximized: bool,
    /// Its sidebar shows only icons; each window has its own. Unknown for
    /// a new window: the settings' choice.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub compact: Option<bool>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct SavedSpace {
    pub name: String,
    #[serde(default)]
    pub tabs: Vec<SavedTab>,
    /// The tab selected in this space.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub selected: Option<usize>,
    /// The space's color, as `#rrggbb`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
    /// An emoji shown for the space.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
    /// A WebKit profile of its own (cookies, logins), a UUID.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub profile: Option<String>,
    /// Claude's space, where Claude browses: one at most, in one window.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub claude: bool,
    /// The folders of the space, in order; tabs say which they are in.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub folders: Vec<SavedFolder>,
}

/// A folder of tabs, in a space.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SavedFolder {
    pub name: String,
    /// Its tabs show in the sidebar.
    #[serde(default)]
    pub open: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SavedTab {
    pub url: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub title: String,
    /// WebKit's back and forward history and scroll position, encoded.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub state: Option<String>,
    /// The folder of its space it is in, by position.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub folder: Option<usize>,
    /// A favorite's name and picture chosen by the author: they stay as
    /// its page changes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
}

impl SavedWindow {
    /// A new window: one empty space.
    pub fn empty() -> Self {
        Self {
            spaces: vec![SavedSpace {
                name: FIRST_SPACE.into(),
                tabs: Vec::new(),
                selected: None,
                ..Default::default()
            }],
            current_space: 0,
            selected_favorite: None,
            bounds: None,
            maximized: false,
            compact: None,
        }
    }

    /// Brings indexes back in range; a window always has a space.
    fn normalize(&mut self, favorites: usize) {
        if self.spaces.is_empty() {
            self.spaces = Self::empty().spaces;
        }
        self.current_space = self.current_space.min(self.spaces.len() - 1);
        if self.selected_favorite.is_some_and(|index| index >= favorites) {
            self.selected_favorite = None;
        }
        for space in &mut self.spaces {
            if space.selected.is_some_and(|index| index >= space.tabs.len()) {
                space.selected = space.tabs.len().checked_sub(1);
            }
        }
        if self
            .bounds
            .is_some_and(|[_, _, width, height]| width < 200. || height < 200.)
        {
            self.bounds = None;
        }
    }
}

impl Default for Session {
    fn default() -> Self {
        Self::new(Vec::new(), vec![SavedWindow::empty()])
    }
}

impl Session {
    pub fn new(favorites: Vec<SavedTab>, windows: Vec<SavedWindow>) -> Self {
        Self {
            favorites,
            windows,
            spaces: Vec::new(),
            current_space: 0,
            selected_favorite: None,
        }
    }

    /// Reads a saved session, in the current form or the one-window form of
    /// before. Anything unreadable gives a fresh one; there is always at
    /// least one window, and indexes out of range are brought back in.
    pub fn from_json(text: &str) -> Self {
        let mut session: Self = serde_json::from_str(text).unwrap_or_default();
        if session.windows.is_empty() && !session.spaces.is_empty() {
            session.windows.push(SavedWindow {
                spaces: std::mem::take(&mut session.spaces),
                current_space: session.current_space,
                selected_favorite: session.selected_favorite.take(),
                bounds: None,
                maximized: false,
                compact: None,
            });
        }
        if session.windows.is_empty() {
            session.windows.push(SavedWindow::empty());
        }
        let favorites = session.favorites.len();
        for window in &mut session.windows {
            window.normalize(favorites);
        }
        session
    }

    pub fn to_json(&self) -> String {
        serde_json::to_string_pretty(self).unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tab(url: &str) -> SavedTab {
        SavedTab {
            name: None,
            icon: None,
            folder: None,
            url: url.into(),
            title: String::new(),
            state: None,
        }
    }

    #[test]
    fn round_trips() {
        let session = Session::new(
            vec![tab("https://mail.google.com/")],
            vec![
                SavedWindow {
                    spaces: vec![
                        SavedSpace {
                            name: "Personale".into(),
                            tabs: vec![tab("https://a.it/"), tab("https://b.it/")],
                            selected: Some(1),
                            ..Default::default()
                        },
                        SavedSpace {
                            name: "Lavoro".into(),
                            tabs: vec![],
                            selected: None,
                            ..Default::default()
                        },
                    ],
                    current_space: 1,
                    selected_favorite: Some(0),
                    bounds: Some([100., 80., 1320., 860.]),
                    maximized: false,
                    compact: Some(true),
                },
                SavedWindow::empty(),
            ],
        );
        assert_eq!(Session::from_json(&session.to_json()), session);
    }

    #[test]
    fn the_one_window_form_becomes_the_first_window() {
        let session = Session::from_json(
            r#"{"favorites":[{"url":"https://f.it/"}],
                "spaces":[{"name":"A","tabs":[{"url":"https://a.it/"}],"selected":0},
                          {"name":"B","tabs":[]}],
                "current_space":1,"selected_favorite":0}"#,
        );
        assert_eq!(session.favorites.len(), 1);
        assert_eq!(session.windows.len(), 1);
        let window = &session.windows[0];
        assert_eq!(window.spaces.len(), 2);
        assert_eq!(window.current_space, 1);
        assert_eq!(window.selected_favorite, Some(0));
        // Written again, only the new form remains.
        let again: serde_json::Value = serde_json::from_str(&session.to_json()).unwrap();
        assert!(again.get("spaces").is_none());
        assert_eq!(again["windows"][0]["spaces"][0]["name"], "A");
    }

    #[test]
    fn unreadable_gives_one_empty_window() {
        let session = Session::from_json("not json");
        assert_eq!(session.windows.len(), 1);
        assert_eq!(session.windows[0].spaces[0].name, FIRST_SPACE);
        assert!(session.favorites.is_empty());
    }

    #[test]
    fn indexes_are_kept_in_range() {
        let session = Session::from_json(
            r#"{"windows":[{"spaces":[{"name":"A","tabs":[{"url":"https://a.it/"}],"selected":5}],
                "current_space":3,"selected_favorite":2,"bounds":[0,0,10,10]}]}"#,
        );
        let window = &session.windows[0];
        assert_eq!(window.current_space, 0);
        assert_eq!(window.selected_favorite, None);
        assert_eq!(window.spaces[0].selected, Some(0));
        assert_eq!(window.bounds, None);
    }

    #[test]
    fn a_favorites_own_name_and_picture_are_kept() {
        let mut favorite = tab("https://x.com/");
        favorite.name = Some("Il mio X".into());
        favorite.icon = Some("/tmp/x.png".into());
        let session = Session::new(vec![favorite.clone()], Vec::new());
        let back = Session::from_json(&session.to_json());
        assert_eq!(back.favorites[0], favorite);
        // Sessions written before have neither.
        let old = Session::from_json(r#"{"favorites":[{"url":"https://a.it/"}],"windows":[]}"#);
        assert_eq!((old.favorites[0].name.clone(), old.favorites[0].icon.clone()), (None, None));
    }
}
