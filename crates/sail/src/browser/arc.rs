//! The sidebar's touches in the manner of Arc and Zen: a preview of a tab
//! under the pointer, the hidden sidebar that comes out at the window's
//! edge, the new tab's page, windows reopened, tabs sent to a window.

use std::collections::HashMap;
use std::rc::Rc;
use std::time::Duration;

use futures::channel::oneshot;
use gpui::{Context, Pixels, Point, Window, px};
use sail_core::TabId;
use sail_core::session::{SavedSpace, SavedWindow};

use super::{Browser, MoveTabToNewWindow, ReopenClosedWindow, open_window};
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

    /// The pointer came onto a tab, or left it: its preview shows after a
    /// moment beside the sidebar, and goes as the pointer leaves.
    pub fn hover_tab(&mut self, id: TabId, hovered: bool, window: &mut Window, cx: &mut Context<Self>) {
        if !hovered || self.active == Some(id) || cx.has_active_drag() {
            if self.previewed == Some(id) || !hovered {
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
            self.preview = sail_webkit::overlays::TabPreview::new(self.host);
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
            }],
            current_space: 0,
            selected_favorite: None,
            bounds: None,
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
