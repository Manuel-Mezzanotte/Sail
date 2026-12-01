//! The sidebar's touches in the manner of Arc and Zen: a preview of a tab
//! under the pointer, the hidden sidebar that comes out at the window's
//! edge, the new tab's page, windows reopened, tabs sent to a window.

use std::collections::HashMap;
use std::rc::Rc;
use std::time::Duration;

use futures::channel::oneshot;
use gpui::{AppContext, Context, Pixels, Point, Window, px};
use sail_core::TabId;
use sail_core::session::{SavedSpace, SavedWindow};

use super::{
    Browser, EndSplit, MoveTabToNewWindow, Place, ReopenClosedWindow, SetSpaceColor, SetSpaceIcon, ShowArchive,
    SplitWithTab, ToggleSpaceProfile, open_window,
};
use crate::settings::Settings;

/// How long the pointer rests on a tab before its preview shows.
const PREVIEW_AFTER: Duration = Duration::from_millis(450);

impl Browser {
    /// Keeps a picture of a tab's page as it is left, for its preview.
    pub(super) fn keep_preview(&mut self, id: TabId, cx: &mut Context<Self>) {
        let Some(web) = self.tab(id).and_then(|tab| tab.web.clone()) else { return };
        let (sender, receiver) = oneshot::channel();
        let sender = std::cell::RefCell::new(Some(sender));
        web.snapshot(move |png| {
            if let Some(sender) = sender.borrow_mut().take() {
                let _ = sender.send(png);
            }
        });
        cx.spawn(async move |this, cx| {
            if let Ok(Some(png)) = receiver.await {
                let _ = this.update(cx, |browser, _| {
                    browser.previews.insert(id, Rc::new(png));
                });
            }
        })
        .detach();
    }

    /// The picture of a tab's page as last left.
    pub fn preview_of(&self, id: TabId) -> Option<Rc<Vec<u8>>> {
        self.previews.get(&id).cloned()
    }

    /// The pointer came onto a tab, or left it: its preview shows after a
    /// moment beside the sidebar, and goes as the pointer leaves.
    pub fn hover_tab(&mut self, id: TabId, hovered: bool, window: &mut Window, cx: &mut Context<Self>) {
        if !hovered || self.active == Some(id) || cx.has_active_drag() {
            // Only the previewed tab's leaving hides it: coming onto a tab,
            // the one left may say so after (on Windows the pointer jumps
            // there from over the page, where the window does not see it).
            if self.previewed == Some(id) {
                self.hide_preview();
            }
            return;
        }
        let anchor = window.mouse_position();
        self.previewed = Some(id);
        self.preview_task = Some(cx.spawn_in(window, async move |this, cx| {
            cx.background_executor().timer(PREVIEW_AFTER).await;
            let _ = this.update_in(cx, |browser, _, cx| browser.show_preview(id, anchor, cx));
        }));
    }

    fn show_preview(&mut self, id: TabId, anchor: Point<Pixels>, cx: &mut Context<Self>) {
        if self.previewed != Some(id) {
            return;
        }
        let Some(tab) = self.tab(id) else { return };
        let title = tab.label().to_string();
        let png = self.previews.get(&id).cloned();
        if self.preview.is_none() {
            self.preview = platform::overlays::TabPreview::new(self.host);
        }
        let x = f64::from(f32::from(px(self.sidebar_width(cx) + 6.)));
        let y = f64::from(f32::from(anchor.y)) - 24.;
        if let Some(preview) = &self.preview {
            preview.show(&title, png.as_deref().map(|png| png.as_slice()), x, y.max(8.));
        }
    }

    pub fn hide_preview(&mut self) {
        self.previewed = None;
        self.preview_task = None;
        if let Some(preview) = &self.preview {
            preview.hide();
        }
    }

    /// With the sidebar hidden, the pointer at the window's left edge
    /// brings it out; going past it puts it away.
    pub(super) fn follow_edge(&mut self, x: f32, cx: &mut Context<Self>) {
        let settings = cx.global::<Settings>();
        if !settings.sidebar_hidden || !settings.reveal_sidebar_on_edge || self.resizing.is_some() {
            if self.peeking {
                self.peeking = false;
                cx.notify();
            }
            return;
        }
        let width = self.sidebar_width(cx);
        if !self.peeking && x <= 4. {
            self.peeking = true;
            cx.notify();
        } else if self.peeking && x > width + 24. {
            self.peeking = false;
            cx.notify();
        }
    }

    pub(super) fn on_move_tab_to_new_window(&mut self, action: &MoveTabToNewWindow, window: &mut Window, cx: &mut Context<Self>) {
        let Some(tab) = self.tab(action.0) else { return };
        if !tab.opened() {
            return;
        }
        let saved = SavedWindow {
            spaces: vec![SavedSpace {
                name: self.current_space().name.clone(),
                tabs: vec![tab.saved()],
                selected: Some(0),
                ..Default::default()
            }],
            current_space: 0,
            selected_favorite: None,
            bounds: None,
            maximized: false,
            // The new window's sidebar starts as this one's.
            compact: Some(self.compact),
        };
        self.quiet_close = true;
        self.close_tab(action.0, window, cx);
        self.quiet_close = false;
        let count = crate::library::window_count(cx);
        open_window(saved, Vec::new(), HashMap::new(), count, cx);
    }

    pub(super) fn on_reopen_closed_window(&mut self, _: &ReopenClosedWindow, _: &mut Window, cx: &mut Context<Self>) {
        crate::library::reopen_closed_window(cx);
    }
}

impl Browser {
    // MARK: Spaces

    /// `sail://space?name=…`: the space with that name, if there is one.
    pub fn show_space_named(&mut self, name: &str, window: &mut Window, cx: &mut Context<Self>) {
        let wanted = name.to_lowercase();
        if let Some(index) = self.spaces.iter().position(|space| space.name.to_lowercase() == wanted) {
            self.switch_space(index, window, cx);
        }
    }

    pub(super) fn on_set_space_color(&mut self, action: &SetSpaceColor, _: &mut Window, cx: &mut Context<Self>) {
        if let Some(space) = self.spaces.iter_mut().find(|space| space.id == action.0) {
            space.color = action.1.clone();
            self.dirty = true;
            cx.notify();
        }
    }

    pub(super) fn on_set_space_icon(&mut self, action: &SetSpaceIcon, _: &mut Window, cx: &mut Context<Self>) {
        if let Some(space) = self.spaces.iter_mut().find(|space| space.id == action.0) {
            space.icon = action.1.clone();
            self.dirty = true;
            cx.notify();
        }
    }

    /// Cookies and logins of the space's own, or Sail's again: its pages
    /// open afresh in the other store.
    pub(super) fn on_toggle_space_profile(&mut self, action: &ToggleSpaceProfile, window: &mut Window, cx: &mut Context<Self>) {
        let Some(space) = self.spaces.iter_mut().find(|space| space.id == action.0) else { return };
        space.profile = match space.profile {
            Some(_) => None,
            None => Some(platform::new_profile_id()),
        };
        let tabs: Vec<TabId> = self
            .tabs
            .iter()
            .filter(|tab| tab.place == Place::Space(action.0) && tab.web.is_some())
            .map(|tab| tab.id)
            .collect();
        let active = self.active;
        for id in tabs {
            if let Some(tab) = self.tab_mut(id) {
                tab.saved_state = None;
                tab.web = None;
            }
        }
        if let Some(active) = active {
            self.wake(active, cx);
            self.activate(Some(active), window, cx);
        }
        self.dirty = true;
        cx.notify();
    }

    // MARK: Two pages side by side

    pub(super) fn on_split_with_tab(&mut self, action: &SplitWithTab, _: &mut Window, cx: &mut Context<Self>) {
        let id = action.0;
        if self.active == Some(id) || self.tab(id).is_none() {
            return;
        }
        self.end_split(cx);
        self.split = Some(id);
        self.wake(id, cx);
        if let Some(web) = self.tab(id).and_then(|tab| tab.web.clone()) {
            web.set_visible(true);
        }
        cx.notify();
    }

    pub(super) fn on_end_split(&mut self, _: &EndSplit, _: &mut Window, cx: &mut Context<Self>) {
        self.end_split(cx);
    }

    /// Back to one page: the one beside goes behind.
    pub(super) fn end_split(&mut self, cx: &mut Context<Self>) {
        let Some(id) = self.split.take() else { return };
        if self.active != Some(id)
            && let Some(web) = self.tab(id).and_then(|tab| tab.web.clone())
        {
            web.set_visible(false);
        }
        cx.notify();
    }

    // MARK: Peek

    /// ⌥-click: the link in a card over the page.
    pub fn open_peek(&mut self, url: String, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(peek) = self.peek.take() {
            peek.close(cx);
        }
        let browser = cx.entity().downgrade();
        let parent = self.window;
        let profile = self.active_tab().and_then(|tab| self.profile_for(tab, cx));
        let rect = self.page_rect(window, cx);
        self.peek = crate::overlay::open(window, self.host, rect, true, cx, move |window, cx| {
            cx.new(|cx| crate::peek::Peek::new(browser, parent, url, profile, window, cx))
        });
    }

    pub fn peek_closed(&mut self, cx: &mut Context<Self>) {
        self.peek = None;
        platform::focus_host(self.host);
        cx.notify();
    }

    /// The glanced page, kept as a tab.
    pub fn open_kept_peek(&mut self, url: String, window: &mut Window, cx: &mut Context<Self>) {
        self.open_tab(Some(url), window, cx);
        self.focus_page(window, cx);
    }

    // MARK: Archive

    /// Tabs nobody opened for the chosen hours leave the sidebar for the
    /// archive, where the command bar finds them («Schede archiviate»).
    pub(super) fn archive_old_tabs(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(hours) = cx.global::<Settings>().archive_after_hours else { return };
        let after = Duration::from_secs(u64::from(hours) * 3600);
        let old: Vec<TabId> = self
            .tabs
            .iter()
            .filter(|tab| {
                matches!(tab.place, Place::Space(_))
                    && tab.opened()
                    && self.active != Some(tab.id)
                    && self.docked != Some(tab.id)
                    && self.split != Some(tab.id)
                    && !tab.media.playing
                    && tab.last_active.elapsed() >= after
            })
            .map(|tab| tab.id)
            .collect();
        for id in old {
            if let Some(tab) = self.tab(id) {
                crate::archive::add(&tab.url, &tab.title, cx);
            }
            self.quiet_close = true;
            self.close_tab(id, window, cx);
            self.quiet_close = false;
        }
    }

    pub(super) fn on_show_archive(&mut self, _: &ShowArchive, window: &mut Window, cx: &mut Context<Self>) {
        self.open_palette(super::PaletteMode::Archive, window, cx);
    }
}
