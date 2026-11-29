//! What a window does to a page beyond showing it: tabs by number, stop
//! and reload without the cache, sound, camera and microphone, duplicates,
//! a PDF of the page, sharing it, its source and WebKit's inspector.

use std::rc::Rc;

use futures::channel::oneshot;
use gpui::{Context, Window};
use sail_core::{TabId, new_tab_id};

use super::{
    Browser, CloseOtherTabsById, PauseDownload, ResumeDownload, DuplicateTab, DuplicateTabById, Place, ReloadFromOrigin,
    SaveAsPdf, SelectTabNumber, SharePage, ShowInspector, StopCaptureById, StopLoading, Tab,
    ToggleMute, ToggleMuteById, ViewSource,
};

impl Browser {
    pub(super) fn on_select_tab_number(&mut self, action: &SelectTabNumber, window: &mut Window, cx: &mut Context<Self>) {
        let order = self.visible_order();
        let index = if action.0 >= 9 { order.len().checked_sub(1) } else { action.0.checked_sub(1) };
        if let Some(&id) = index.and_then(|index| order.get(index)) {
            self.activate(Some(id), window, cx);
            self.focus_page(window, cx);
        }
    }

    pub(super) fn on_reload_from_origin(&mut self, _: &ReloadFromOrigin, _: &mut Window, _: &mut Context<Self>) {
        if let Some(web) = self.active_tab().and_then(|tab| tab.web.clone()) {
            web.reload_from_origin();
        }
    }

    pub(super) fn on_stop_loading(&mut self, _: &StopLoading, _: &mut Window, _: &mut Context<Self>) {
        if let Some(web) = self.active_tab().and_then(|tab| tab.web.clone()) {
            web.stop();
        }
    }

    pub(super) fn on_toggle_mute(&mut self, _: &ToggleMute, _: &mut Window, cx: &mut Context<Self>) {
        if let Some(id) = self.active {
            self.toggle_mute(id, cx);
        }
    }

    pub(super) fn on_toggle_mute_by_id(&mut self, action: &ToggleMuteById, _: &mut Window, cx: &mut Context<Self>) {
        self.toggle_mute(action.0, cx);
    }

    /// Silences a tab, or gives it its sound back; a tab that wakes later
    /// stays as it was.
    pub fn toggle_mute(&mut self, id: TabId, cx: &mut Context<Self>) {
        let Some(tab) = self.tab_mut(id) else { return };
        tab.muted = !tab.muted;
        if let Some(web) = &tab.web {
            web.set_muted(tab.muted);
        }
        cx.notify();
    }

    pub(super) fn on_stop_capture_by_id(&mut self, action: &StopCaptureById, _: &mut Window, _: &mut Context<Self>) {
        if let Some(web) = self.tab(action.0).and_then(|tab| tab.web.clone()) {
            web.stop_capture();
        }
    }

    pub(super) fn on_duplicate_tab(&mut self, _: &DuplicateTab, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(id) = self.active {
            self.duplicate(id, window, cx);
        }
    }

    pub(super) fn on_duplicate_tab_by_id(&mut self, action: &DuplicateTabById, window: &mut Window, cx: &mut Context<Self>) {
        self.duplicate(action.0, window, cx);
    }

    /// A copy of a tab, with its history, just below it.
    fn duplicate(&mut self, id: TabId, window: &mut Window, cx: &mut Context<Self>) {
        let Some(source) = self.tab(id) else { return };
        if !source.opened() {
            return;
        }
        let place = match source.place {
            Place::Favorite => Place::Space(self.current_space().id),
            place => place,
        };
        let mut tab = Tab::new(new_tab_id(), place);
        tab.url = source.url.clone();
        tab.title = source.title.clone();
        tab.saved_state = source.state();
        let copy = tab.id;
        let at = self.tabs.iter().position(|other| other.id == id).map_or(0, |index| index + 1);
        let at = if source.place == Place::Favorite { 0 } else { at };
        self.tabs.insert(at.min(self.tabs.len()), tab);
        self.activate(Some(copy), window, cx);
        self.focus_page(window, cx);
    }

    pub(super) fn on_close_other_tabs_by_id(&mut self, action: &CloseOtherTabsById, window: &mut Window, cx: &mut Context<Self>) {
        let Some(place) = self.tab(action.0).map(|tab| tab.place) else { return };
        let others: Vec<TabId> = self
            .tabs
            .iter()
            .filter(|tab| tab.place == place && tab.id != action.0 && tab.place != Place::Favorite)
            .map(|tab| tab.id)
            .collect();
        for id in others {
            self.close_tab(id, window, cx);
        }
        self.activate(Some(action.0), window, cx);
    }

    /// ⌘-click: the link opens in a tab right below the one in view, and
    /// loads there without taking the view.
    pub fn open_tab_behind(&mut self, url: String, cx: &mut Context<Self>) {
        let place = match self.active_tab().map(|tab| tab.place) {
            Some(Place::Space(space)) => Place::Space(space),
            _ => Place::Space(self.current_space().id),
        };
        let mut tab = Tab::new(new_tab_id(), place);
        tab.url = url;
        let id = tab.id;
        tab.opener = self.active;
        let at = self
            .active
            .and_then(|active| self.tabs.iter().position(|other| other.id == active && other.place == place))
            .map(|index| index + 1)
            .or_else(|| self.tabs.iter().position(|other| other.place == place))
            .unwrap_or(self.tabs.len());
        self.tabs.insert(at, tab);
        self.wake(id, cx);
        self.changed(cx);
    }

    pub(super) fn on_save_as_pdf(&mut self, _: &SaveAsPdf, _: &mut Window, _: &mut Context<Self>) {
        let Some(tab) = self.active_tab() else { return };
        let Some(web) = tab.web.clone() else { return };
        let name = format!("{}.pdf", file_name(&tab.label()));
        let host = self.host;
        web.create_pdf(move |data| {
            if let (Some(data), Some(window)) = (data, platform::dialogs::host_window(host)) {
                platform::dialogs::save_data(&window, &name, data);
            }
        });
    }

    pub(super) fn on_share_page(&mut self, _: &SharePage, _: &mut Window, _: &mut Context<Self>) {
        let Some(tab) = self.active_tab().filter(|tab| tab.opened()) else { return };
        let bounds = self.address_bounds.get();
        let rect = bounds.map_or([10., 44., 200., 34.], |bounds| {
            [
                f64::from(f32::from(bounds.origin.x)),
                f64::from(f32::from(bounds.origin.y)),
                f64::from(f32::from(bounds.size.width)),
                f64::from(f32::from(bounds.size.height)),
            ]
        });
        platform::system::share(self.host, rect, &tab.url);
    }

    /// ⌥⌘I: Sail's own developer tools.
    pub(super) fn on_show_inspector(&mut self, _: &ShowInspector, window: &mut Window, cx: &mut Context<Self>) {
        self.toggle_devtools(window, cx);
    }

    /// WebKit's inspector, with Sail's colors, for what Sail's tools do not
    /// do yet.
    pub(super) fn on_show_webkit_inspector(&mut self, _: &super::ShowWebKitInspector, _: &mut Window, cx: &mut Context<Self>) {
        if let Some(tab) = self.active_tab().filter(|tab| tab.web.is_some()) {
            let id = tab.id;
            if let Some(web) = &tab.web {
                web.show_inspector();
            }
            self.style_inspector(id, cx);
        }
    }

    /// Gives the inspector of a tab Sail's look. Its page loads a moment
    /// after it opens, and a style sheet given too early is lost: a few
    /// tries, each replacing the one before.
    pub(super) fn style_inspector(&mut self, id: TabId, cx: &mut Context<Self>) {
        let Some(web) = self.tab(id).and_then(|tab| tab.web.clone()) else { return };
        let dark = !crate::style::is_light();
        cx.spawn(async move |_, cx| {
            for wait in [0u64, 250, 700, 1500, 3000] {
                cx.background_executor().timer(std::time::Duration::from_millis(wait)).await;
                web.style_inspector(dark);
            }
        })
        .detach();
    }

    /// The page's HTML, as it is now, in a tab of its own.
    pub(super) fn on_view_source(&mut self, _: &ViewSource, window: &mut Window, cx: &mut Context<Self>) {
        let Some(tab) = self.active_tab() else { return };
        let Some(web) = tab.web.clone() else { return };
        let title = format!("Sorgente di {}", tab.label());
        let (sender, receiver) = oneshot::channel();
        let sender = std::cell::RefCell::new(Some(sender));
        web.source(move |html| {
            if let Some(sender) = sender.borrow_mut().take() {
                let _ = sender.send(html);
            }
        });
        cx.spawn_in(window, async move |this, cx| {
            if let Ok(Some(html)) = receiver.await {
                let _ = this.update_in(cx, |browser, window, cx| browser.show_text(&title, &html, window, cx));
            }
        })
        .detach();
    }

    /// A new tab showing `text` as it is, in a fixed-width font.
    fn show_text(&mut self, title: &str, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        let place = Place::Space(self.current_space().id);
        let mut tab = Tab::new(new_tab_id(), place);
        tab.title = title.to_string();
        let id = tab.id;
        let first = self.tabs.iter().position(|other| other.place == place).unwrap_or(self.tabs.len());
        self.tabs.insert(first, tab);
        self.activate(Some(id), window, cx);
        if let Some(web) = self.tab(id).and_then(|tab| tab.web.clone()) {
            web.show_text(title, text);
        }
    }
}

impl Browser {
    /// A login form was sent: Sail offers to keep the password, unless it
    /// already has it, the window is private, or the user said never.
    pub(super) fn offer_to_keep(&mut self, host: String, user: String, password: String, cx: &mut Context<Self>) {
        let settings = cx.global::<crate::settings::Settings>();
        if !settings.save_passwords || self.is_private() || settings.never_save_passwords.contains(&host) {
            return;
        }
        if platform::passwords::password(&host, &user).as_deref() == Some(password.as_str()) {
            return;
        }
        let Some(window) = platform::dialogs::host_window(self.host) else { return };
        let title = format!("Salvare la password per {host}?");
        let message = if user.is_empty() {
            format!("Sail la tiene {} e te la propone la prossima volta.", platform::system::PASSWORDS_KEPT)
        } else {
            format!("Per «{user}». Sail la tiene {} e te la propone la prossima volta.", platform::system::PASSWORDS_KEPT)
        };
        let app = cx.to_async();
        platform::dialogs::choose_among(&window, &title, &message, &["Salva", "Non ora", "Mai per questo sito"], move |chosen| {
            match chosen {
                Some(0) => {
                    platform::passwords::save(&host, &user, &password);
                }
                Some(2) => app.update(|cx| {
                    crate::settings::update(cx, |settings| settings.never_save_passwords.push(host));
                }),
                _ => {}
            }
        });
    }

    /// A login field took the keyboard: the names kept for the site, in a
    /// menu below it.
    pub(super) fn offer_logins(&mut self, tab: TabId, host: String, rect: [f64; 4], window: &mut Window, cx: &mut Context<Self>) {
        if self.active != Some(tab) {
            return;
        }
        let accounts = platform::passwords::accounts(&host);
        if accounts.is_empty() {
            return;
        }
        let Some(page) = self.content.get() else { return };
        let position = gpui::point(
            page.origin.x + gpui::px(rect[0] as f32),
            page.origin.y + gpui::px((rect[1] + rect[3]) as f32 + 4.),
        );
        let mut menu = gpui_component::native_menu::NativeMenu::new();
        for user in accounts {
            let label = if user.is_empty() { "Riempi la password".to_string() } else { format!("Riempi con {user}") };
            menu = menu.menu(label, Box::new(super::FillLogin(tab, host.clone(), user)));
        }
        window.focus(&self.focus, cx);
        menu.show(position, window, cx);
    }

    pub(super) fn on_fill_login(&mut self, action: &super::FillLogin, window: &mut Window, cx: &mut Context<Self>) {
        let super::FillLogin(tab, host, user) = action;
        let Some(password) = platform::passwords::password(host, user) else { return };
        if let Some(web) = self.tab(*tab).and_then(|tab| tab.web.clone()) {
            web.fill_login(user, &password);
            web.focus();
        }
        let _ = (window, cx);
    }

    /// The window's title is the page's, for Mission Control and the
    /// Window menu; the page is offered to the other devices (Handoff).
    pub(super) fn follow_page_in_view(&mut self, window: &mut Window) {
        let tab = self.active_tab();
        let title = tab.filter(|tab| tab.opened()).map(|tab| tab.label().to_string()).unwrap_or_else(|| "Sail".into());
        let web_page = tab
            .map(|tab| tab.url.clone())
            .filter(|url| url.starts_with("https://") || url.starts_with("http://"));
        if title != self.window_title {
            window.set_window_title(&title);
            self.window_title = title;
        }
        let handoff = web_page.filter(|_| window.is_window_active());
        if handoff != self.handoff {
            platform::system::set_handoff(handoff.as_deref());
            self.handoff = handoff;
        }
    }

    pub(super) fn on_pause_download(&mut self, action: &PauseDownload, _: &mut Window, cx: &mut Context<Self>) {
        crate::downloads::pause(action.0, cx);
    }

    /// Goes on with a paused download, through any page of this window:
    /// WebKit needs a view to start it again.
    pub(super) fn on_resume_download(&mut self, action: &ResumeDownload, _: &mut Window, cx: &mut Context<Self>) {
        let web = self.active_tab().and_then(|tab| tab.web.clone()).or_else(|| self.tabs.iter().find_map(|tab| tab.web.clone()));
        let Some(web) = web else { return };
        let Some(resume) = crate::downloads::take_resume(action.0, cx) else { return };
        let events = self.events.clone();
        web.resume_download(&resume, action.0, Rc::new(move |event| {
            let _ = events.unbounded_send(event);
        }));
    }
}

/// A file name from a page's title: no slashes or colons.
fn file_name(title: &str) -> String {
    let name: String = title
        .chars()
        .map(|character| if matches!(character, '/' | ':' | '\\') { '-' } else { character })
        .collect();
    let name = name.trim();
    if name.is_empty() { "Pagina".into() } else { name.chars().take(80).collect() }
}
