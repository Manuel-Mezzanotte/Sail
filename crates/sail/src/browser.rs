//! A browser window: the tabs down the side, the address bar on top of
//! them, and the page in a rounded panel.
//!
//! Each tab owns a `WKWebView` placed inside the window's own view. Only the
//! selected tab's page is shown; the others are hidden so WebKit can slow
//! them down. Pages report back through a channel that this view reads.

use std::cell::Cell;
use std::ffi::c_void;
use std::ptr::NonNull;
use std::rc::Rc;
use std::time::Duration;

use futures::StreamExt;
use futures::channel::mpsc;
use gpui::{
    App, AppContext, Bounds, Context, Entity, FocusHandle, Focusable, InteractiveElement,
    IntoElement, MouseButton, ParentElement, Pixels, Render, SharedString,
    StatefulInteractiveElement, Styled, Subscription, TitlebarOptions, Window, WindowBounds,
    WindowOptions, actions, canvas, div, linear_color_stop, linear_gradient, point, prelude::*,
    px, size, svg,
};
use gpui_component::Root;
use gpui_component::input::{Input, InputEvent, InputState};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use sail_core::{AutoPip, MediaState, TabId};
use sail_webkit::{WebEvent, WebView, focus_host};

use crate::adblock::Adblock;
use crate::style;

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
        TogglePictureInPicture
    ]
);

/// How long the video's move to picture-in-picture is given before its
/// page is hidden: hiding it at once would cut WebKit's animation short.
const PIP_SETTLE: Duration = Duration::from_millis(700);

/// Opens a window with a tab for each address, or an empty tab.
pub fn open_window(addresses: Vec<String>, cx: &mut App) {
    let bounds = Bounds::centered(None, size(px(1320.), px(860.)), cx);
    let options = WindowOptions {
        titlebar: Some(TitlebarOptions {
            title: Some("Sail".into()),
            appears_transparent: true,
            traffic_light_position: Some(point(px(16.), px(16.))),
        }),
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        window_min_size: Some(size(px(640.), px(420.))),
        ..Default::default()
    };
    let opened = cx.open_window(options, |window, cx| {
        let browser = cx.new(|cx| Browser::new(addresses, window, cx));
        cx.new(|cx| Root::new(browser, window, cx))
    });
    if let Err(error) = opened {
        eprintln!("sail: could not open the window: {error}");
    }
}

struct Tab {
    id: TabId,
    web: Rc<WebView>,
    title: String,
    url: String,
    loading: bool,
    can_go_back: bool,
    can_go_forward: bool,
    media: MediaState,
    /// Something was asked of the page; an empty new tab shows Sail's own
    /// panel instead.
    opened: bool,
}

impl Tab {
    fn label(&self) -> SharedString {
        if !self.title.is_empty() {
            return self.title.clone().into();
        }
        if !self.url.is_empty() {
            return self.url.clone().into();
        }
        "Nuova scheda".into()
    }

    /// Reads the page's title, address and history again.
    fn refresh(&mut self) {
        self.title = self.web.title().unwrap_or_default();
        if let Some(url) = self.web.url() {
            self.url = url;
        }
        self.loading = self.web.is_loading();
        self.can_go_back = self.web.can_go_back();
        self.can_go_forward = self.web.can_go_forward();
    }
}

pub struct Browser {
    /// The window's `NSView`, the parent of every page.
    host: NonNull<c_void>,
    tabs: Vec<Tab>,
    active: usize,
    next_id: TabId,
    address: Entity<InputState>,
    focus: FocusHandle,
    auto_pip: AutoPip,
    /// The window is shown and in front: the active page is in view.
    in_view: bool,
    visible: bool,
    events: mpsc::UnboundedSender<WebEvent>,
    /// Where the page panel was last laid out, for pages shown later.
    content: Rc<Cell<Option<Bounds<Pixels>>>>,
    _subscriptions: Vec<Subscription>,
}

impl Browser {
    fn new(addresses: Vec<String>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let handle = HasWindowHandle::window_handle(&*window).expect("the window has a handle");
        let RawWindowHandle::AppKit(appkit) = handle.as_raw() else {
            panic!("Sail runs on macOS");
        };
        let host = appkit.ns_view;

        let address = cx.new(|cx| InputState::new(window, cx).placeholder("Cerca o scrivi un indirizzo"));
        let (events, mut incoming) = mpsc::unbounded::<WebEvent>();
        cx.spawn_in(window, async move |this, cx| {
            while let Some(event) = incoming.next().await {
                let alive = this.update_in(cx, |this, window, cx| this.on_web_event(event, window, cx));
                if alive.is_err() {
                    break;
                }
            }
        })
        .detach();

        let subscriptions = vec![
            cx.subscribe_in(&address, window, Self::on_address_event),
            cx.observe_window_activation(window, |this, window, cx| this.update_in_view(window, cx)),
            cx.observe_global_in::<Adblock>(window, |this, _, cx| this.apply_rules(cx)),
            cx.observe_window_visibility(window, |this, visibility, window, cx| {
                this.visible = visibility.is_visible();
                this.update_in_view(window, cx);
            }),
        ];

        let mut browser = Self {
            host,
            tabs: Vec::new(),
            active: 0,
            next_id: 1,
            address,
            focus: cx.focus_handle(),
            auto_pip: AutoPip::default(),
            in_view: true,
            visible: true,
            events,
            content: Rc::default(),
            _subscriptions: subscriptions,
        };
        let urls: Vec<String> = addresses.iter().filter_map(|text| sail_core::resolve(text)).collect();
        if urls.is_empty() {
            browser.open_tab(None, window, cx);
            browser.focus_address(window, cx);
        } else {
            for url in urls {
                browser.open_tab(Some(url), window, cx);
            }
            browser.select(0, window, cx);
        }
        browser
    }

    // MARK: Tabs

    /// Opens a tab after the current one and selects it.
    fn open_tab(&mut self, url: Option<String>, window: &mut Window, cx: &mut Context<Self>) {
        let id = self.next_id;
        self.next_id += 1;
        let events = self.events.clone();
        let web = Rc::new(WebView::new(
            id,
            self.host,
            Rc::new(move |event| {
                let _ = events.unbounded_send(event);
            }),
        ));
        let mut tab = Tab {
            id,
            web,
            title: String::new(),
            url: String::new(),
            loading: false,
            can_go_back: false,
            can_go_forward: false,
            media: MediaState::default(),
            opened: false,
        };
        if let Some(url) = url {
            tab.web.load(&url);
            tab.url = url;
            tab.opened = true;
            tab.loading = true;
        }
        tab.web.set_rule_lists(&cx.global::<Adblock>().lists());
        let index = if self.tabs.is_empty() { 0 } else { self.active + 1 };
        self.tabs.insert(index, tab);
        self.select(index, window, cx);
    }

    fn select(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        if index >= self.tabs.len() {
            return;
        }
        if index != self.active
            && let Some(previous) = self.tabs.get(self.active)
        {
            self.leave(previous.id, true);
        }
        self.active = index;
        self.show_active();
        self.sync_address(window, cx);
        cx.notify();
    }

    fn close_tab(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        if index >= self.tabs.len() {
            return;
        }
        let tab = self.tabs.remove(index);
        self.auto_pip.forget(tab.id);
        drop(tab);
        if self.tabs.is_empty() {
            self.active = 0;
            self.open_tab(None, window, cx);
            self.focus_address(window, cx);
            return;
        }
        if index < self.active {
            self.active -= 1;
        } else if index == self.active {
            self.active = index.min(self.tabs.len() - 1);
            self.show_active();
            self.sync_address(window, cx);
        }
        cx.notify();
    }

    /// Puts the active page in the panel, and brings its video back if Sail
    /// sent it to picture-in-picture.
    fn show_active(&mut self) {
        let Some(tab) = self.tabs.get(self.active) else {
            return;
        };
        if let Some(bounds) = self.content.get() {
            place(&tab.web, bounds);
        }
        tab.web.set_visible(tab.opened);
        if self.auto_pip.on_return(tab.id) {
            tab.web.set_picture_in_picture(false);
        }
    }

    /// The tab left the user's view. Its video moves to picture-in-picture
    /// if someone was watching it; `hide` hides its page too, once the
    /// video has had time to move.
    fn leave(&mut self, tab: TabId, hide: bool) {
        let Some(index) = self.index_of(tab) else { return };
        let other_pip = self.tabs.iter().any(|other| other.id != tab && other.media.pip);
        let tab = &self.tabs[index];
        if self.auto_pip.on_leave(tab.id, tab.media, other_pip) {
            if hide {
                tab.web.fade_out();
            }
            tab.web.set_picture_in_picture(true);
        } else if hide {
            tab.web.set_visible(false);
        }
    }

    /// New blocking rules arrived: every page uses them from now on.
    fn apply_rules(&mut self, cx: &mut Context<Self>) {
        let lists = cx.global::<Adblock>().lists();
        for tab in &self.tabs {
            tab.web.set_rule_lists(&lists);
        }
    }

    fn index_of(&self, tab: TabId) -> Option<usize> {
        self.tabs.iter().position(|candidate| candidate.id == tab)
    }

    fn active_tab(&self) -> Option<&Tab> {
        self.tabs.get(self.active)
    }

    // MARK: Window

    fn update_in_view(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let in_view = window.is_window_active() && self.visible;
        if in_view == self.in_view {
            return;
        }
        self.in_view = in_view;
        let Some(tab) = self.tabs.get(self.active) else { return };
        let id = tab.id;
        if in_view {
            if self.auto_pip.on_return(id) {
                tab.web.set_picture_in_picture(false);
            }
        } else {
            self.leave(id, false);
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
                let Some(index) = self.index_of(id) else { return };
                self.tabs[index].refresh();
                if index == self.active {
                    self.sync_address(window, cx);
                }
            }
            WebEvent::Media(id, media) => {
                let Some(index) = self.index_of(id) else { return };
                self.tabs[index].media = media;
                self.auto_pip.on_state(id, media);
            }
            WebEvent::PipResult { tab, on, done } => {
                if on && !done {
                    self.auto_pip.cancel(tab);
                }
                if on {
                    self.hide_later(tab, if done { PIP_SETTLE } else { Duration::ZERO }, window, cx);
                }
            }
            WebEvent::PipReturn(id) => {
                if let Some(index) = self.index_of(id) {
                    self.select(index, window, cx);
                }
                cx.activate(true);
                window.activate_window();
            }
            WebEvent::OpenTab(url) => self.open_tab(Some(url), window, cx),
            WebEvent::PageFocused(_) => {
                if !self.focus.is_focused(window) {
                    window.focus(&self.focus, cx);
                    self.sync_address(window, cx);
                }
            }
        }
        cx.notify();
    }

    /// Hides a page that went to picture-in-picture, unless it was selected
    /// again meanwhile.
    fn hide_later(&self, tab: TabId, delay: Duration, window: &mut Window, cx: &mut Context<Self>) {
        cx.spawn_in(window, async move |this, cx| {
            if !delay.is_zero() {
                cx.background_executor().timer(delay).await;
            }
            let _ = this.update(cx, |this, _| {
                let Some(index) = this.index_of(tab) else { return };
                if index != this.active {
                    this.tabs[index].web.set_visible(false);
                }
            });
        })
        .detach();
    }

    // MARK: Address bar

    fn on_address_event(
        &mut self,
        input: &Entity<InputState>,
        event: &InputEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            InputEvent::PressEnter { .. } => {
                let text = input.read(cx).value().to_string();
                self.navigate(&text, window, cx);
            }
            InputEvent::Focus => {
                focus_host(self.host);
                input.update(cx, |input, cx| input.select_all(window, cx));
            }
            InputEvent::Blur => self.sync_address(window, cx),
            InputEvent::Change => {}
        }
    }

    fn navigate(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(url) = sail_core::resolve(text) else {
            return;
        };
        let Some(tab) = self.tabs.get_mut(self.active) else {
            return;
        };
        tab.web.load(&url);
        tab.url = url;
        tab.title.clear();
        tab.opened = true;
        tab.loading = true;
        self.show_active();
        self.focus_page(window, cx);
        cx.notify();
    }

    /// Shows the active page's address, unless the user is typing one.
    fn sync_address(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let text = self.active_tab().map(|tab| tab.url.clone()).unwrap_or_default();
        self.address.update(cx, |input, cx| {
            if input.focus_handle(cx).is_focused(window) || input.value() == text {
                return;
            }
            input.set_value(text, window, cx);
        });
    }

    fn focus_address(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        focus_host(self.host);
        self.address.update(cx, |input, cx| {
            input.focus(window, cx);
            input.select_all(window, cx);
        });
    }

    /// Takes the keyboard from the address bar and gives it to the page.
    fn focus_page(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        window.focus(&self.focus, cx);
        if let Some(tab) = self.active_tab() {
            tab.web.focus();
        }
        self.sync_address(window, cx);
    }

    // MARK: Actions

    fn on_new_tab(&mut self, _: &NewTab, window: &mut Window, cx: &mut Context<Self>) {
        self.open_tab(None, window, cx);
        self.focus_address(window, cx);
    }

    fn on_close_tab(&mut self, _: &CloseTab, window: &mut Window, cx: &mut Context<Self>) {
        self.close_tab(self.active, window, cx);
    }

    fn on_focus_address(&mut self, _: &FocusAddress, window: &mut Window, cx: &mut Context<Self>) {
        self.focus_address(window, cx);
    }

    fn on_reload(&mut self, _: &Reload, _: &mut Window, _: &mut Context<Self>) {
        if let Some(tab) = self.active_tab().filter(|tab| tab.opened) {
            tab.web.reload();
        }
    }

    fn on_go_back(&mut self, _: &GoBack, _: &mut Window, _: &mut Context<Self>) {
        if let Some(tab) = self.active_tab() {
            tab.web.go_back();
        }
    }

    fn on_go_forward(&mut self, _: &GoForward, _: &mut Window, _: &mut Context<Self>) {
        if let Some(tab) = self.active_tab() {
            tab.web.go_forward();
        }
    }

    fn on_next_tab(&mut self, _: &NextTab, window: &mut Window, cx: &mut Context<Self>) {
        let next = (self.active + 1) % self.tabs.len().max(1);
        self.select(next, window, cx);
    }

    fn on_previous_tab(&mut self, _: &PreviousTab, window: &mut Window, cx: &mut Context<Self>) {
        let count = self.tabs.len().max(1);
        self.select((self.active + count - 1) % count, window, cx);
    }

    /// The menu's picture-in-picture: a choice of the user's, so Sail never
    /// brings it back by itself.
    fn on_toggle_pip(&mut self, _: &TogglePictureInPicture, _: &mut Window, _: &mut Context<Self>) {
        if let Some(tab) = self.tabs.get(self.active) {
            self.auto_pip.cancel(tab.id);
            tab.web.set_picture_in_picture(!tab.media.pip);
        }
    }

    // MARK: Drawing

    fn render_sidebar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let tab = self.active_tab();
        let can_go_back = tab.is_some_and(|tab| tab.can_go_back);
        let can_go_forward = tab.is_some_and(|tab| tab.can_go_forward);
        let opened = tab.is_some_and(|tab| tab.opened);
        let mut rows = Vec::with_capacity(self.tabs.len());
        for (index, tab) in self.tabs.iter().enumerate() {
            rows.push(self.render_tab(index, tab, cx).into_any_element());
        }

        div()
            .w(px(style::SIDEBAR_WIDTH))
            .h_full()
            .flex()
            .flex_col()
            .flex_none()
            .child(
                div()
                    .id("top-row")
                    .h(px(style::TOP_ROW))
                    .flex_none()
                    .flex()
                    .items_center()
                    .justify_end()
                    .gap(px(2.))
                    .pr(px(8.))
                    .on_mouse_down(MouseButton::Left, |event, window, _| {
                        if event.click_count == 2 {
                            window.zoom_window();
                        } else {
                            window.start_window_move();
                        }
                    })
                    .child(nav_button("back", "icons/arrow-left.svg", can_go_back, cx.listener(|this, _, window, cx| {
                        this.on_go_back(&GoBack, window, cx);
                    })))
                    .child(nav_button("forward", "icons/arrow-right.svg", can_go_forward, cx.listener(|this, _, window, cx| {
                        this.on_go_forward(&GoForward, window, cx);
                    })))
                    .child(nav_button("reload", "icons/rotate-cw.svg", opened, cx.listener(|this, _, window, cx| {
                        this.on_reload(&Reload, window, cx);
                    }))),
            )
            .child(
                div()
                    .mx(px(10.))
                    .h(px(34.))
                    .flex_none()
                    .flex()
                    .items_center()
                    .px(px(10.))
                    .rounded(px(9.))
                    .bg(style::veil(0.07))
                    .text_size(px(13.))
                    .text_color(style::text())
                    .child(Input::new(&self.address).appearance(false).cleanable(false)),
            )
            .child(
                div()
                    .id("new-tab")
                    .mx(px(10.))
                    .mt(px(12.))
                    .h(px(32.))
                    .flex_none()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .px(px(10.))
                    .rounded(px(8.))
                    .text_size(px(13.))
                    .text_color(style::muted())
                    .hover(|style| style.bg(style::veil(0.05)))
                    .cursor_pointer()
                    .on_click(cx.listener(|this, _, window, cx| this.on_new_tab(&NewTab, window, cx)))
                    .child(icon("icons/plus.svg", style::muted()))
                    .child("Nuova scheda"),
            )
            .child(
                div()
                    .id("tabs")
                    .flex_1()
                    .mt(px(4.))
                    .px(px(10.))
                    .pb(px(10.))
                    .flex()
                    .flex_col()
                    .gap(px(2.))
                    .overflow_y_scroll()
                    .children(rows),
            )
    }

    fn render_tab(&self, index: usize, tab: &Tab, cx: &mut Context<Self>) -> impl IntoElement {
        let active = index == self.active;
        let group = SharedString::from(format!("tab-{}", tab.id));
        let indicator = if tab.media.pip {
            Some("icons/picture-in-picture-2.svg")
        } else if tab.media.watching {
            Some("icons/volume-2.svg")
        } else {
            None
        };

        div()
            .id(("tab", tab.id as usize))
            .group(group.clone())
            .h(px(34.))
            .flex_none()
            .flex()
            .items_center()
            .gap(px(8.))
            .pl(px(10.))
            .pr(px(4.))
            .rounded(px(8.))
            .text_size(px(13.))
            .cursor_pointer()
            .when(active, |row| row.bg(style::veil(0.10)).text_color(style::text()))
            .when(!active, |row| {
                row.text_color(style::muted()).hover(|style| style.bg(style::veil(0.05)))
            })
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, _, window, cx| {
                    this.select(index, window, cx);
                    if this.tabs.get(index).is_some_and(|tab| tab.opened) {
                        this.focus_page(window, cx);
                    }
                }),
            )
            .on_mouse_down(
                MouseButton::Middle,
                cx.listener(move |this, _, window, cx| this.close_tab(index, window, cx)),
            )
            .child(
                div()
                    .size(px(16.))
                    .flex_none()
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(icon(
                        "icons/globe.svg",
                        if tab.loading { style::accent() } else { style::faint() },
                    )),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .text_ellipsis()
                    .child(tab.label()),
            )
            .children(indicator.map(|path| icon(path, style::muted())))
            .child(
                div()
                    .id(("close", tab.id as usize))
                    .size(px(22.))
                    .flex_none()
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(6.))
                    .invisible()
                    .group_hover(group, |style| style.visible())
                    .when(active, |close| close.visible())
                    .hover(|style| style.bg(style::veil(0.10)))
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .on_click(cx.listener(move |this, _, window, cx| this.close_tab(index, window, cx)))
                    .child(icon("icons/x.svg", style::muted())),
            )
    }

    fn render_page(&self) -> impl IntoElement {
        let content = self.content.clone();
        let web = self.active_tab().map(|tab| tab.web.clone());
        let opened = self.active_tab().is_some_and(|tab| tab.opened);

        div()
            .flex_1()
            .h_full()
            .min_w_0()
            .py(px(style::GAP))
            .pr(px(style::GAP))
            .child(
                div()
                    .relative()
                    .size_full()
                    .rounded(px(10.))
                    .bg(style::color(style::PANEL))
                    .overflow_hidden()
                    .when(!opened, |panel| {
                        panel
                            .flex()
                            .items_center()
                            .justify_center()
                            .text_size(px(44.))
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .text_color(style::veil(0.06))
                            .child("Sail")
                    })
                    .child(
                        canvas(
                            move |bounds, _, _| {
                                content.set(Some(bounds));
                                if let Some(web) = web {
                                    place(&web, bounds);
                                }
                            },
                            |_, _, _, _| {},
                        )
                        .absolute()
                        .size_full(),
                    ),
            )
    }
}

impl Focusable for Browser {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for Browser {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .id("browser")
            .track_focus(&self.focus)
            .size_full()
            .flex()
            .flex_row()
            .bg(linear_gradient(
                180.,
                linear_color_stop(style::color(style::DESK_TOP), 0.),
                linear_color_stop(style::color(style::DESK_BOTTOM), 1.),
            ))
            .text_color(style::text())
            .on_action(cx.listener(Self::on_new_tab))
            .on_action(cx.listener(Self::on_close_tab))
            .on_action(cx.listener(Self::on_focus_address))
            .on_action(cx.listener(Self::on_reload))
            .on_action(cx.listener(Self::on_go_back))
            .on_action(cx.listener(Self::on_go_forward))
            .on_action(cx.listener(Self::on_next_tab))
            .on_action(cx.listener(Self::on_previous_tab))
            .on_action(cx.listener(Self::on_toggle_pip))
            .child(self.render_sidebar(cx))
            .child(self.render_page())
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

fn icon(path: &'static str, color: gpui::Hsla) -> impl IntoElement {
    svg().path(path).size(px(15.)).flex_none().text_color(color)
}

fn nav_button(
    id: &'static str,
    path: &'static str,
    enabled: bool,
    on_click: impl Fn(&gpui::ClickEvent, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    div()
        .id(id)
        .size(px(28.))
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(7.))
        .child(icon(path, if enabled { style::muted() } else { style::faint() }))
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .when(enabled, |button| {
            button
                .cursor_pointer()
                .hover(|style| style.bg(style::veil(0.07)))
                .on_click(on_click)
        })
}
