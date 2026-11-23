//! What Sail remembers between launches: the favorites, the spaces with
//! their tabs, and which tab was selected.

use serde::{Deserialize, Serialize};

/// The name of the space a new Sail starts with.
pub const FIRST_SPACE: &str = "Personale";

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Session {
    /// The tiles at the top of the sidebar, the same in every space.
    #[serde(default)]
    pub favorites: Vec<SavedTab>,
    #[serde(default)]
    pub spaces: Vec<SavedSpace>,
    #[serde(default)]
    pub current_space: usize,
    /// A favorite was selected last, rather than a tab of the space.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub selected_favorite: Option<usize>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SavedSpace {
    pub name: String,
    #[serde(default)]
    pub tabs: Vec<SavedTab>,
    /// The tab selected in this space.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub selected: Option<usize>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SavedTab {
    pub url: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub title: String,
    /// WebKit's back and forward history and scroll position, encoded.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub state: Option<String>,
}

impl Default for Session {
    fn default() -> Self {
        Self {
            favorites: Vec::new(),
            spaces: vec![SavedSpace {
                name: FIRST_SPACE.into(),
                tabs: Vec::new(),
                selected: None,
            }],
            current_space: 0,
            selected_favorite: None,
        }
    }
}

impl Session {
    /// Reads a saved session; anything unreadable gives a fresh one, and
    /// indexes out of range are brought back in.
    pub fn from_json(text: &str) -> Self {
        let mut session: Self = serde_json::from_str(text).unwrap_or_default();
        if session.spaces.is_empty() {
            session.spaces = Self::default().spaces;
        }
        session.current_space = session.current_space.min(session.spaces.len() - 1);
        if session
            .selected_favorite
            .is_some_and(|index| index >= session.favorites.len())
        {
            session.selected_favorite = None;
        }
        for space in &mut session.spaces {
            if space.selected.is_some_and(|index| index >= space.tabs.len()) {
                space.selected = space.tabs.len().checked_sub(1);
            }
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
            url: url.into(),
            title: String::new(),
            state: None,
        }
    }

    #[test]
    fn round_trips() {
        let session = Session {
            favorites: vec![tab("https://mail.google.com/")],
            spaces: vec![
                SavedSpace {
                    name: "Personale".into(),
                    tabs: vec![tab("https://a.it/"), tab("https://b.it/")],
                    selected: Some(1),
                },
                SavedSpace {
                    name: "Lavoro".into(),
                    tabs: vec![],
                    selected: None,
                },
            ],
            current_space: 1,
            selected_favorite: Some(0),
        };
        assert_eq!(Session::from_json(&session.to_json()), session);
    }

    #[test]
    fn unreadable_gives_one_empty_space() {
        let session = Session::from_json("not json");
        assert_eq!(session.spaces.len(), 1);
        assert_eq!(session.spaces[0].name, FIRST_SPACE);
        assert!(session.favorites.is_empty());
    }

    #[test]
    fn indexes_are_kept_in_range() {
        let session = Session::from_json(
            r#"{"spaces":[{"name":"A","tabs":[{"url":"https://a.it/"}],"selected":5}],
                "current_space":3,"selected_favorite":2}"#,
        );
        assert_eq!(session.current_space, 0);
        assert_eq!(session.selected_favorite, None);
        assert_eq!(session.spaces[0].selected, Some(0));
    }
}
