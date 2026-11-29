//! What an extension is, as Sail lists it, and what it asks of a window:
//! the same on every system. Each system's crate talks to its engine's
//! extensions and gives these to the app.

use std::cell::RefCell;
use std::fmt;
use std::rc::Rc;

use sail_core::TabId;

/// An extension the engine loaded, as the settings list it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Extension {
    /// The folder it lives in, under Sail's `extensions` folder.
    pub id: String,
    pub name: String,
    pub version: String,
    pub description: String,
    /// What the engine found wrong in it, if it still loaded.
    pub problems: Vec<String>,
    /// It has a page of settings of its own.
    pub has_options: bool,
}

/// An extension's button, for the tab shown.
#[derive(Clone, Debug)]
pub struct Action {
    pub extension: String,
    /// What the button says when the pointer rests on it.
    pub label: String,
    /// A few characters over the icon, a count for instance.
    pub badge: String,
    pub enabled: bool,
    /// The icon as PNG, made for 16 points at twice the pixels.
    pub icon: Option<Rc<Vec<u8>>>,
}

/// What an extension asks of a window, or of one of its tabs.
pub enum Request {
    /// Show this tab.
    Activate(TabId),
    Close(TabId),
    /// Load an address in this tab, waking it if it sleeps.
    Load(TabId, String),
    /// Open a tab in this window, shown or not.
    Open { url: Option<String>, active: bool, opened: Reply },
    /// Open a window with these addresses, one tab each.
    OpenWindow { urls: Vec<String>, opened: Reply },
    /// Bring this window to the front.
    Focus,
    CloseWindow,
}

impl fmt::Debug for Request {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Activate(tab) => formatter.debug_tuple("Activate").field(tab).finish(),
            Self::Close(tab) => formatter.debug_tuple("Close").field(tab).finish(),
            Self::Load(tab, url) => formatter.debug_tuple("Load").field(tab).field(url).finish(),
            Self::Open { url, active, .. } => {
                formatter.debug_struct("Open").field("url", url).field("active", active).finish()
            }
            Self::OpenWindow { urls, .. } => formatter.debug_struct("OpenWindow").field("urls", urls).finish(),
            Self::Focus => formatter.write_str("Focus"),
            Self::CloseWindow => formatter.write_str("CloseWindow"),
        }
    }
}

/// A request as an event carries it: the window takes it once.
#[derive(Clone)]
pub struct Asked(Rc<RefCell<Option<Request>>>);

impl Asked {
    pub fn new(request: Request) -> Self {
        Self(Rc::new(RefCell::new(Some(request))))
    }

    pub fn take(&self) -> Option<Request> {
        self.0.borrow_mut().take()
    }
}

impl fmt::Debug for Asked {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.debug_tuple("Asked").field(&self.0.borrow()).finish()
    }
}

impl PartialEq for Asked {
    fn eq(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.0, &other.0)
    }
}

/// Takes the id of the tab or window opened, once. Dropped unanswered, it
/// tells the extension nothing opened.
pub struct Reply(Option<Box<dyn FnOnce(Option<u64>)>>);

impl Reply {
    pub fn new(reply: impl FnOnce(Option<u64>) + 'static) -> Self {
        Self(Some(Box::new(reply)))
    }

    pub fn send(mut self, id: Option<u64>) {
        if let Some(reply) = self.0.take() {
            reply(id);
        }
    }
}

impl Drop for Reply {
    fn drop(&mut self) {
        if let Some(reply) = self.0.take() {
            reply(None);
        }
    }
}
