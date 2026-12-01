//! The small panels that open from the sidebar and the address field: the
//! sections (history, downloads, themes, settings…) and the adblock's count
//! for the page in view. Each is an overlay window (see `overlay`), so it
//! can spill over the page; it closes as soon as it loses the keyboard.

use gpui::{
    Action, AnimationExt, AnyElement, AnyWindowHandle, Context, FocusHandle, Focusable, Hsla, InteractiveElement,
    IntoElement, KeyDownEvent, MouseButton, ParentElement, Render, SharedString,
    StatefulInteractiveElement, Styled, Subscription, WeakEntity, Window, div, hsla, linear_color_stop,
    linear_gradient, prelude::*, px, rgb,
};

use crate::browser::{
    Browser, ShowActivities, ShowAdblock, ShowArchive, ShowDownloads, ShowHistory, ShowBookmarks, ShowNotes, ShowTime, ShowVault, ToggleSidebar,
    ToggleSiteAdblock,
};
use crate::library::NewPrivateWindow;
use crate::menus::OpenSettings;
use crate::settings::{self, Settings};
use crate::style;
use crate::widgets::{icon, sized_icon};

/// Room around the card for its shadow.
pub const MARGIN: f32 = 14.;
pub const SECTIONS_WIDTH: f32 = 264.;
pub const ADBLOCK_WIDTH: f32 = 300.;
/// The sites the adblock panel lists at most.
pub const MOST_HOSTS: usize = 8;

const ROW: f32 = 34.;
const SEPARATOR: f32 = 9.;
const THEMES_ROW: f32 = 62.;
const PADDING: f32 = 6.;
/// The adblock's count: the number and two lines under it.
const COUNT_BLOCK: f32 = 84.;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum PopoverKind {
    Sections,
    Adblock,
}

/// What the adblock panel shows, for the page in view.
#[derive(Clone, Default)]
pub struct AdblockSummary {
    /// The page's site; none on a new tab.
    pub site: Option<String>,
    /// The adblock is on in the settings.
    pub enabled: bool,
    /// And on for this site.
    pub on: bool,
    pub blocked: u32,
    /// The sites blocked, the most blocked first.
    pub hosts: Vec<(String, u32)>,
}

thread_local! {
    /// The panel open now and its window, for trials (`sections-pick`).
    static OPEN: std::cell::RefCell<Option<(WeakEntity<Popover>, AnyWindowHandle)>> = const { std::cell::RefCell::new(None) };
}

/// For trials: chooses a row of the sections' panel by its label, as a
/// click does.
pub fn pick_for_trial(label: &str, cx: &mut gpui::App) {
    let Some(section) = SECTIONS_TOP.iter().chain(SECTIONS_BOTTOM).find(|section| section.label == label) else {
        eprintln!("sail: no row «{label}» in the sections");
        return;
    };
    let action = (section.action)();
    let Some((popover, handle)) = OPEN.with(|open| open.borrow().clone()) else { return };
    let _ = handle.update(cx, |_, window, cx| {
        if let Some(popover) = popover.upgrade() {
            popover.update(cx, |popover, cx| popover.run(action, window, cx));
        }
    });
}

/// A row of the sections.
struct Section {
    icon: &'static str,
    label: &'static str,
    keys: &'static str,
    action: fn() -> Box<dyn Action>,
}

const SECTIONS_TOP: &[Section] = &[
    Section { icon: "icons/check.svg", label: "Attività", keys: "⇧⌘K", action: || Box::new(ShowActivities) },
    Section { icon: "icons/file-text.svg", label: "Note", keys: "⇧⌘E", action: || Box::new(ShowNotes) },
    Section { icon: "icons/moon.svg", label: "Tempo e concentrazione", keys: "⇧⌘U", action: || Box::new(ShowTime) },
    Section { icon: "icons/bookmark.svg", label: "Segnalibri", keys: "⇧⌘B", action: || Box::new(ShowBookmarks) },
    Section { icon: "icons/clock.svg", label: "Cronologia", keys: "⌘Y", action: || Box::new(ShowHistory) },
    Section {
        icon: "icons/arrow-down-to-line.svg",
        label: "Download",
        keys: "⇧⌘J",
        action: || Box::new(ShowDownloads),
    },
    Section { icon: "icons/archive.svg", label: "Schede archiviate", keys: "", action: || Box::new(ShowArchive) },
    Section { icon: "icons/shield.svg", label: "Pubblicità bloccate", keys: "", action: || Box::new(ShowAdblock) },
    Section { icon: "icons/puzzle.svg", label: "Estensioni", keys: "", action: || Box::new(ShowVault("extensions".into())) },
    Section { icon: "icons/key-round.svg", label: "Password", keys: "", action: || Box::new(ShowVault("passwords".into())) },
];

const SECTIONS_BOTTOM: &[Section] = &[
    Section {
        icon: "icons/venetian-mask.svg",
        label: "Nuova finestra privata",
        keys: "⌥⌘N",
        action: || Box::new(NewPrivateWindow),
    },
    Section { icon: "icons/settings.svg", label: "Impostazioni", keys: "⌘,", action: || Box::new(OpenSettings) },
];

/// The themes, as the sections show them: id, name, top and bottom color.
const THEMES: &[(&str, &str, u32, u32)] = &[
    ("dark", "Mezzanotte", 0x1A2A4A, 0x070B14),
    ("sky", "Cielo", 0x4A86CC, 0x173F73),
    ("light", "Chiaro", 0xF4F6FA, 0xD5DBE6),
];

/// The height of the sections' card.
pub fn sections_height() -> f32 {
    2. * PADDING + (SECTIONS_TOP.len() + 1 + SECTIONS_BOTTOM.len()) as f32 * ROW + THEMES_ROW + 3. * SEPARATOR
}

/// The height of the adblock's card for this many sites.
pub fn adblock_height(hosts: usize) -> f32 {
    let list = if hosts == 0 { 0. } else { 24. + hosts.min(MOST_HOSTS) as f32 * 26. + 6. };
    16. + 30. + COUNT_BLOCK + list + 14.
}

/// What the browser tells a panel as it opens it: the panel cannot read
/// the browser then, which is busy opening it.
pub struct Opening {
    /// The sites the adblock panel has room for.
    pub room: usize,
    pub summary: AdblockSummary,
    /// The window's sidebar shows only icons.
    pub compact: bool,
}

pub struct Popover {
    browser: WeakEntity<Browser>,
    parent: AnyWindowHandle,
    kind: PopoverKind,
    focus: FocusHandle,
    /// The sites the adblock panel has room for, counted when it opened.
    room: usize,
    /// The adblock's counts, read again each time the browser changes
    /// (never while it is busy: it opens this panel).
    summary: AdblockSummary,
    /// The window's sidebar shows only icons, likewise given and followed.
    compact: bool,
    was_active: bool,
    closed: bool,
    _subscriptions: Vec<Subscription>,
}

impl Focusable for Popover {
    fn focus_handle(&self, _: &gpui::App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Popover {
    pub fn new(
        browser: WeakEntity<Browser>,
        parent: AnyWindowHandle,
        kind: PopoverKind,
        opening: Opening,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let Opening { room, summary, compact } = opening;
        OPEN.with(|open| *open.borrow_mut() = Some((cx.entity().downgrade(), window.window_handle())));
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        let mut subscriptions = vec![cx.observe_window_activation(window, |this, window, cx| {
            if window.is_window_active() {
                this.was_active = true;
            } else if this.was_active {
                this.close(true, window, cx);
            }
        })];
        // The counts change while it is open.
        if let Some(entity) = browser.upgrade() {
            subscriptions.push(cx.observe(&entity, |this, browser, cx| {
                this.summary = browser.read(cx).adblock_summary(cx);
                this.compact = browser.read(cx).compact;
                cx.notify();
            }));
        }
        Self { browser, parent, kind, focus, room, summary, compact, was_active: false, closed: false, _subscriptions: subscriptions }
    }

    /// Closes the panel; `give_back` returns the keyboard to the window
    /// under it.
    fn close(&mut self, give_back: bool, window: &mut Window, cx: &mut Context<Self>) {
        if std::mem::replace(&mut self.closed, true) {
            return;
        }
        window.remove_window();
        let (browser, kind) = (self.browser.clone(), self.kind);
        let _ = self.parent.update(cx, |_, window, cx| {
            if give_back {
                window.activate_window();
            }
            if let Some(browser) = browser.upgrade() {
                browser.update(cx, |browser, cx| browser.popover_closed(kind, cx));
            }
        });
    }

    /// Closes the panel and does `action` in the browser window.
    fn run(&mut self, action: Box<dyn Action>, window: &mut Window, cx: &mut Context<Self>) {
        self.close(false, window, cx);
        let (browser, parent) = (self.browser.clone(), self.parent);
        let _ = parent.update(cx, |_, window, _| window.activate_window());
        // GPUI brings the window forward on its next turn. The action waits
        // for it: a window it opens (the history, the extensions) would
        // otherwise lose the keyboard to the browser window at once, and
        // close.
        cx.spawn(async move |_, cx| {
            cx.update(|cx| {
                let _ = parent.update(cx, |_, window, cx| {
                    if let Some(browser) = browser.upgrade() {
                        browser.update(cx, |browser, cx| browser.run_menu_action(action, window, cx));
                    }
                });
            });
        })
        .detach();
    }

    fn on_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if event.keystroke.key == "escape" {
            self.close(true, window, cx);
        }
    }

    fn render_sections(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let settings = cx.global::<Settings>();
        let (theme, custom) = (settings.theme.clone(), settings.custom_theme);
        // The sidebar of the window the panel opened from: each has its own.
        // Never read from the browser here: it opens this panel, and is busy.
        let compact = self.compact;
        let mut rows: Vec<AnyElement> = Vec::new();
        for (index, section) in SECTIONS_TOP.iter().enumerate() {
            rows.push(self.row(("top", index), section.icon, section.label, section.keys, false, section.action, cx));
        }
        rows.push(separator());
        rows.push(self.row(
            "compact",
            "icons/panel-left.svg",
            "Barra laterale compatta",
            "⌘S",
            compact,
            || Box::new(ToggleSidebar),
            cx,
        ));
        rows.push(separator());
        rows.push(render_themes(&theme, custom, cx));
        rows.push(separator());
        for (index, section) in SECTIONS_BOTTOM.iter().enumerate() {
            rows.push(self.row(("bottom", index), section.icon, section.label, section.keys, false, section.action, cx));
        }
        rows
    }

    #[allow(clippy::too_many_arguments)]
    fn row(
        &self,
        id: impl Into<gpui::ElementId>,
        path: &'static str,
        label: &'static str,
        keys: &'static str,
        checked: bool,
        action: fn() -> Box<dyn Action>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        div()
            .id(id)
            .h(px(ROW))
            .flex_none()
            .flex()
            .items_center()
            .gap(px(10.))
            .px(px(10.))
            .rounded(px(8.))
            .cursor_pointer()
            .hover(|row| row.bg(style::veil(0.08)))
            .active(|row| row.bg(style::veil(0.13)))
            .on_click(cx.listener(move |this, _, window, cx| this.run(action(), window, cx)))
            .child(icon(path, style::muted()))
            .child(div().flex_1().text_size(px(13.)).child(label))
            .when(checked, |row| row.child(icon("icons/check.svg", style::accent())))
            .when(!keys.is_empty(), |row| {
                row.child(div().text_size(px(11.5)).text_color(style::faint_text()).child(crate::widgets::keys(keys)))
            })
            .into_any_element()
    }

    fn render_adblock(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let summary = self.summary.clone();
        let today = crate::stats::blocked_today(cx);
        let mut rows: Vec<AnyElement> = Vec::new();
        // The title, and the switch for this site.
        rows.push(
            div()
                .h(px(30.))
                .flex()
                .items_center()
                .gap(px(8.))
                .child(sized_icon("icons/shield.svg", if summary.on { style::accent() } else { style::faint() }, 16.))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .overflow_hidden()
                        .whitespace_nowrap()
                        .text_ellipsis()
                        .text_size(px(13.))
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .child(SharedString::from(summary.site.clone().unwrap_or_else(|| "Adblock".into()))),
                )
                .when(summary.enabled && summary.site.is_some(), |row| {
                    row.child(
                        switch(summary.on)
                            .id("site-adblock")
                            .on_click(cx.listener(|this, _, window, cx| this.run(Box::new(ToggleSiteAdblock), window, cx))),
                    )
                })
                .into_any_element(),
        );
        // The count.
        let (big, small): (String, String) = if !summary.enabled {
            ("Spento".into(), "L'adblock è spento nelle impostazioni".into())
        } else if summary.site.is_none() {
            (crate::widgets::thousands(today), "pubblicità e tracker bloccati oggi".into())
        } else if !summary.on {
            ("Spento".into(), "su questo sito: si riaccende dall'interruttore".into())
        } else {
            (
                summary.blocked.to_string(),
                match summary.blocked {
                    1 => "richiesta bloccata su questa pagina".into(),
                    _ => "richieste bloccate su questa pagina".into(),
                },
            )
        };
        let today_line = (summary.site.is_some() && summary.enabled)
            .then(|| format!("{} oggi in tutto Sail", crate::widgets::thousands(today)));
        rows.push(
            div()
                .h(px(COUNT_BLOCK))
                .flex_none()
                .flex()
                .flex_col()
                .justify_center()
                .gap(px(2.))
                .child(
                    div()
                        .text_size(px(28.))
                        .line_height(px(34.))
                        .font_weight(gpui::FontWeight::LIGHT)
                        .child(big),
                )
                .child(div().text_size(px(12.)).line_height(px(16.)).text_color(style::muted()).child(small))
                .children(today_line.map(|line| {
                    div().text_size(px(11.5)).line_height(px(16.)).text_color(style::faint_text()).child(line)
                }))
                .into_any_element(),
        );
        // The sites, the most blocked first.
        let room = self.room.min(MOST_HOSTS);
        if room > 0 && !summary.hosts.is_empty() {
            rows.push(
                div()
                    .h(px(24.))
                    .flex_none()
                    .flex()
                    .items_end()
                    .pb(px(4.))
                    .text_size(px(11.))
                    .text_color(style::faint_text())
                    .child("Domini bloccati")
                    .into_any_element(),
            );
            let more = summary.hosts.len().saturating_sub(room);
            let shown = if more > 0 { room - 1 } else { room };
            for (host, count) in summary.hosts.iter().take(shown) {
                rows.push(host_row(host, &count.to_string()));
            }
            if more > 0 {
                let rest: u32 = summary.hosts.iter().skip(shown).map(|(_, count)| count).sum();
                rows.push(host_row(&format!("e altri {}", more + 1), &rest.to_string()));
            }
        }
        rows
    }
}

impl Render for Popover {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (card_bg, rows) = match self.kind {
            PopoverKind::Sections => (style::POPOVER, self.render_sections(cx)),
            PopoverKind::Adblock => (style::POPOVER, self.render_adblock(cx)),
        };
        let mut bg: gpui::Rgba = style::color(card_bg);
        bg.a = 1.;
        div()
            .id("popover")
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::on_key))
            .size_full()
            .p(px(MARGIN))
            .text_color(style::text())
            .child(
                div()
                    .size_full()
                    .flex()
                    .flex_col()
                    .when(self.kind == PopoverKind::Sections, |card| card.p(px(PADDING)))
                    .when(self.kind == PopoverKind::Adblock, |card| card.px(px(16.)).pt(px(16.)).pb(px(14.)))
                    .rounded(px(12.))
                    .bg(bg)
                    .border_1()
                    .border_color(style::veil(if style::is_light() { 0.12 } else { 0.10 }))
                    .shadow_lg()
                    .overflow_hidden()
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .children(rows)
                    .with_animation("popover-in", crate::motion::quick_entrance(), |card, delta| {
                        card.opacity(delta).mt(px(4. * (1. - delta)))
                    }),
            )
    }
}

fn separator() -> AnyElement {
    div()
        .h(px(SEPARATOR))
        .flex_none()
        .flex()
        .items_center()
        .px(px(8.))
        .child(div().w_full().h(px(1.)).bg(style::veil(0.08)))
        .into_any_element()
}

/// The three themes as little skies to pick.
fn render_themes(current: &str, custom: settings::CustomTheme, cx: &mut Context<Popover>) -> AnyElement {
    // The author's own, after Sail's three.
    let made = custom.style();
    let own = (
        "custom",
        "Tuo",
        u32::from(made.surface(style::DESK_TOP).unwrap_or_default()),
        u32::from(made.surface(style::DESK_BOTTOM).unwrap_or_default()),
    );
    let current = if current == "system" {
        if style::is_light() { "light" } else { "dark" }
    } else {
        current
    };
    div()
        .h(px(THEMES_ROW))
        .flex_none()
        .flex()
        .items_center()
        .px(px(4.))
        .children(THEMES.iter().copied().chain(std::iter::once(own)).map(|(id, name, top, bottom)| {
            let chosen = current == id;
            div()
                .id(SharedString::from(format!("theme-{id}")))
                .flex_1()
                .h_full()
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .gap(px(5.))
                .rounded(px(8.))
                .cursor_pointer()
                .hover(|choice| choice.bg(style::veil(0.06)))
                .on_click(cx.listener(move |_, _, _, cx| {
                    settings::update(cx, |settings| settings.theme = id.to_string());
                    settings::apply_theme(cx);
                }))
                .child(
                    div()
                        .size(px(26.))
                        .rounded_full()
                        .bg(linear_gradient(
                            180.,
                            linear_color_stop(rgb(top), 0.),
                            linear_color_stop(rgb(bottom), 1.),
                        ))
                        .border_2()
                        .border_color(if chosen { style::accent() } else { style::veil(0.14) }),
                )
                .child(
                    div()
                        .text_size(px(11.))
                        .text_color(if chosen { style::text() } else { style::muted() })
                        .child(name),
                )
        }))
        .into_any_element()
}

fn host_row(host: &str, count: &str) -> AnyElement {
    div()
        .h(px(26.))
        .flex_none()
        .flex()
        .items_center()
        .gap(px(8.))
        .text_size(px(12.5))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .overflow_hidden()
                .whitespace_nowrap()
                .text_ellipsis()
                .child(SharedString::from(host.to_string())),
        )
        .child(
            div()
                .px(px(7.))
                .h(px(18.))
                .flex()
                .items_center()
                .rounded_full()
                .bg(style::veil(0.07))
                .text_size(px(11.))
                .text_color(style::muted())
                .child(SharedString::from(count.to_string())),
        )
        .into_any_element()
}

/// An on/off switch.
fn switch(on: bool) -> gpui::Div {
    let track: Hsla = if on { style::accent() } else { style::veil(0.18) };
    div()
        .w(px(34.))
        .h(px(20.))
        .flex_none()
        .flex()
        .items_center()
        .px(px(2.))
        .rounded_full()
        .cursor_pointer()
        .bg(track)
        .when(on, |track| track.justify_end())
        .child(div().size(px(16.)).rounded_full().bg(hsla(0., 0., 1., 1.)).shadow_sm())
}
