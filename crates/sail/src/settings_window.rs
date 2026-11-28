//! The settings window (⌘,): a window of its own, as on every Mac app, of
//! glass in Sail's colors. Each page is a column of cards: a setting's
//! name on the left, its control on the right, few words. Every change is
//! written at once and the browser windows follow it.

use gpui::{
    Action, AnyElement, AnyWindowHandle, App, AppContext, Bounds, Context, Entity, FocusHandle, Global, Hsla,
    InteractiveElement, IntoElement, MouseButton, MouseDownEvent, ParentElement, Render, SharedString,
    StatefulInteractiveElement, Styled, Subscription, TitlebarOptions, WeakEntity, Window, WindowBounds, WindowOptions,
    div, hsla, img, linear_color_stop, linear_gradient, point, prelude::*, px, size,
};
use gpui_component::Root;
use gpui_component::input::{Input, InputEvent, InputState};
use gpui_component::native_menu::NativeMenu;
use sail_core::SEARCH_ENGINES;
use sail_core::sites::zoom_label;
use serde::Deserialize;

use crate::browser::ThemeWindow;
use crate::extensions::{self, Extensions};
use crate::library::Library;
use crate::overlay::ns_view;
use crate::services::{Favicons, HistoryStore};
use crate::settings::{self, AWAKE_CHOICES, SLEEP_CHOICES, Settings};
use crate::sites::{self, SiteStore};
use crate::widgets::{icon, site_icon, sized_icon};
use crate::{paths, style};

/// A choice from one of the window's menus: `engine:google`, `sleep:15`,
/// `awake:none`, `archive:24`.
#[derive(Action, Clone, PartialEq, Deserialize)]
#[action(namespace = sail, no_json)]
struct SettingChoice(String);

/// The open settings window and its view, to bring it forward on a page
/// rather than open another.
#[derive(Default)]
struct SettingsWindow(Option<(AnyWindowHandle, WeakEntity<SettingsView>)>);

impl Global for SettingsWindow {}

/// Opens the settings, or brings them forward.
pub fn open(cx: &mut App) {
    open_at(None, cx);
}

/// Opens the settings on the new tab's page: from its button.
pub fn open_new_tab(cx: &mut App) {
    open_at(Some(Section::NewTab), cx);
}

/// For trials: the settings on a page by its name (`aspetto`, `nuova`,
/// `generale`, `schede`, `privacy`, `estensioni`, `info`).
pub fn open_page(name: &str, cx: &mut App) {
    let section = Section::ALL.into_iter().find(|section| section.label().to_lowercase().starts_with(&name.to_lowercase()));
    open_at(section.or(Some(Section::Appearance)), cx);
}

fn open_at(section: Option<Section>, cx: &mut App) {
    if let Some((handle, view)) = cx.try_global::<SettingsWindow>().and_then(|open| open.0.clone())
        && handle
            .update(cx, |_, window, cx| {
                window.activate_window();
                if let (Some(section), Some(view)) = (section, view.upgrade()) {
                    view.update(cx, |view, cx| view.show(section, cx));
                }
            })
            .is_ok()
    {
        return;
    }
    let options = WindowOptions {
        titlebar: Some(TitlebarOptions {
            title: Some("Impostazioni".into()),
            appears_transparent: true,
            traffic_light_position: Some(point(px(16.), px(16.))),
        }),
        window_bounds: Some(WindowBounds::Windowed(Bounds::centered(None, size(px(840.), px(660.)), cx))),
        window_min_size: Some(size(px(700.), px(500.))),
        is_minimizable: true,
        window_background: style::window_background(),
        ..Default::default()
    };
    let mut made: Option<WeakEntity<SettingsView>> = None;
    let opened = cx.open_window(options, |window, cx| {
        let view = cx.new(|cx| SettingsView::new(section.unwrap_or(Section::Appearance), window, cx));
        made = Some(view.downgrade());
        cx.new(|cx| Root::new(view, window, cx))
    });
    match (opened, made) {
        (Ok(handle), Some(view)) => {
            cx.set_global(SettingsWindow(Some((handle.into(), view))));
            cx.activate(true);
        }
        (Err(error), _) => eprintln!("sail: could not open the settings: {error}"),
        _ => {}
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Section {
    Appearance,
    NewTab,
    General,
    Tabs,
    Privacy,
    Extensions,
    About,
}

impl Section {
    const ALL: [Section; 7] = [
        Section::Appearance,
        Section::NewTab,
        Section::General,
        Section::Tabs,
        Section::Privacy,
        Section::Extensions,
        Section::About,
    ];

    fn label(self) -> &'static str {
        match self {
            Section::Appearance => "Aspetto",
            Section::NewTab => "Nuova scheda",
            Section::General => "Generale",
            Section::Tabs => "Schede e memoria",
            Section::Privacy => "Privacy e siti",
            Section::Extensions => "Estensioni",
            Section::About => "Informazioni",
        }
    }

    fn icon(self) -> &'static str {
        match self {
            Section::Appearance => "icons/palette.svg",
            Section::NewTab => "icons/house.svg",
            Section::General => "icons/settings.svg",
            Section::Tabs => "icons/layers.svg",
            Section::Privacy => "icons/shield.svg",
            Section::Extensions => "icons/puzzle.svg",
            Section::About => "icons/info.svg",
        }
    }

    /// The color of the little square behind its icon, as in the Mac's
    /// own settings.
    fn tint(self) -> Hsla {
        let (hue, saturation, lightness) = match self {
            Section::Appearance => (275., 0.62, 0.58),
            Section::NewTab => (205., 0.80, 0.52),
            Section::General => (220., 0.10, 0.50),
            Section::Tabs => (150., 0.55, 0.42),
            Section::Privacy => (215., 0.75, 0.55),
            Section::Extensions => (28., 0.85, 0.55),
            Section::About => (220., 0.10, 0.45),
        };
        hsla(hue / 360., saturation, lightness, 1.)
    }
}

struct SettingsView {
    section: Section,
    focus: FocusHandle,
    /// macOS opens web links with Sail.
    default_browser: bool,
    /// What the last action did, shown under the title for a moment.
    notice: Option<SharedString>,
    /// The Chrome Web Store link to install from.
    store_link: Entity<InputState>,
    /// The palette of the themes, as on the new tab.
    theme: Entity<ThemeWindow>,
    /// A favorite to add: its name and its address.
    site_name: Entity<InputState>,
    site_url: Entity<InputState>,
    /// The window's background as last set: glass or plain.
    background: Option<gpui::WindowBackgroundAppearance>,
    _subscriptions: Vec<Subscription>,
}

impl SettingsView {
    fn new(section: Section, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let store_link = cx.new(|cx| InputState::new(window, cx).placeholder("https://chromewebstore.google.com/detail/…"));
        let site_name = cx.new(|cx| InputState::new(window, cx).placeholder("Nome"));
        let site_url = cx.new(|cx| InputState::new(window, cx).placeholder("Indirizzo, es. github.com"));
        let theme = cx.new(ThemeWindow::embedded);
        let subscriptions = vec![
            cx.observe_global::<Settings>(|_, cx| cx.notify()),
            cx.observe_global::<SiteStore>(|_, cx| cx.notify()),
            cx.observe_global::<Extensions>(|_, cx| cx.notify()),
            cx.observe_global::<Library>(|_, cx| cx.notify()),
            cx.subscribe_in(&store_link, window, |this, _, event: &InputEvent, window, cx| {
                if let InputEvent::PressEnter { .. } = event {
                    this.install_extension(window, cx);
                }
            }),
            cx.subscribe_in(&site_url, window, |this, _, event: &InputEvent, window, cx| {
                if let InputEvent::PressEnter { .. } = event {
                    this.add_site(window, cx);
                }
            }),
            // macOS may have changed the default browser while away.
            cx.observe_window_activation(window, |this, window, cx| {
                if window.is_window_active() {
                    this.default_browser = sail_webkit::system::is_default_browser();
                    cx.notify();
                }
            }),
        ];
        Self {
            section,
            focus: cx.focus_handle(),
            default_browser: sail_webkit::system::is_default_browser(),
            notice: None,
            store_link,
            theme,
            site_name,
            site_url,
            background: None,
            _subscriptions: subscriptions,
        }
    }

    fn show(&mut self, section: Section, cx: &mut Context<Self>) {
        self.section = section;
        self.notice = None;
        cx.notify();
    }

    fn install_extension(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let link = self.store_link.read(cx).value().to_string();
        if link.trim().is_empty() {
            return;
        }
        extensions::install_from_store(&link, cx);
        self.store_link.update(cx, |input, cx| input.set_value("", window, cx));
    }

    fn remove_extension(&mut self, id: String, name: String, window: &mut Window, cx: &mut Context<Self>) {
        let message = format!("«{name}» verrà tolta da tutte le pagine e la sua cartella andrà nel Cestino.");
        self.confirm("Rimuovere l'estensione?", &message, "Rimuovi", window, cx, move |this, cx| {
            extensions::remove(&id, cx);
            this.say("Estensione rimossa.", cx);
        });
    }

    /// A site written in the favorites' fields becomes a favorite of every
    /// window, in the sidebar and on the new tab.
    fn add_site(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let written = self.site_url.read(cx).value().trim().to_string();
        let Some(url) = crate::library::site_address(&written) else {
            self.say("Scrivi un indirizzo, per esempio github.com.", cx);
            return;
        };
        let name = self.site_name.read(cx).value().trim().to_string();
        let title = if name.is_empty() { crate::widgets::pretty_url(&url) } else { name };
        crate::library::add_favorite(url, title, cx);
        self.site_name.update(cx, |input, cx| input.set_value("", window, cx));
        self.site_url.update(cx, |input, cx| input.set_value("", window, cx));
        self.say("Aggiunto ai preferiti.", cx);
    }

    /// A choice from a menu of the window.
    fn on_choice(&mut self, choice: &SettingChoice, _: &mut Window, cx: &mut Context<Self>) {
        let (key, value) = choice.0.split_once(':').unwrap_or((choice.0.as_str(), ""));
        let number = value.parse::<u32>().ok();
        let value = value.to_string();
        match key {
            "engine" => settings::update(cx, move |settings| settings.search_engine = value),
            "sleep" => settings::update(cx, move |settings| settings.sleep_after_minutes = number),
            "awake" => settings::update(cx, move |settings| settings.max_awake_tabs = number),
            "archive" => settings::update(cx, move |settings| settings.archive_after_hours = number),
            _ => {}
        }
        cx.notify();
    }

    fn say(&mut self, notice: impl Into<SharedString>, cx: &mut Context<Self>) {
        self.notice = Some(notice.into());
        cx.notify();
    }

    /// Asks before something that cannot be undone, on this window.
    fn confirm(
        &self,
        title: &str,
        message: &str,
        action: &str,
        window: &Window,
        cx: &mut Context<Self>,
        then: impl FnOnce(&mut Self, &mut Context<Self>) + 'static,
    ) {
        let Some(sheet_window) = ns_view(window).and_then(sail_webkit::dialogs::host_window) else {
            return;
        };
        let app = cx.to_async();
        let this = cx.entity().downgrade();
        sail_webkit::dialogs::confirm_action(&sheet_window, title, message, action, move |yes| {
            if yes {
                app.update(|cx| {
                    let _ = this.update(cx, then);
                });
            }
        });
    }

    fn clear_history(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let count = HistoryStore::count(cx);
        let pages = if count == 1 { "la pagina visitata".to_string() } else { format!("le {count} pagine visitate") };
        let message = format!("Sail dimenticherà {pages}. Le schede aperte restano.");
        self.confirm("Cancellare la cronologia?", &message, "Cancella", window, cx, |this, cx| {
            HistoryStore::clear(cx);
            this.say("Cronologia cancellata.", cx);
        });
    }

    fn clear_site_data(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.confirm(
            "Cancellare i dati dei siti?",
            "Cookie, accessi e dati salvati da tutti i siti verranno cancellati: dovrai accedere di nuovo ai siti.",
            "Cancella i dati",
            window,
            cx,
            |this, cx| {
                let profile = cx.global::<Settings>().profile.clone();
                let app = cx.to_async();
                let view = cx.entity().downgrade();
                sail_webkit::system::clear_website_data(profile.as_deref(), move || {
                    app.update(|cx| {
                        let _ = view.update(cx, |this, cx| this.say("Dati dei siti cancellati.", cx));
                    });
                });
                this.say("Cancellazione in corso…", cx);
            },
        );
    }

    fn make_default_browser(&mut self, cx: &mut Context<Self>) {
        let app = cx.to_async();
        let view = cx.entity().downgrade();
        sail_webkit::system::become_default_browser(move |_| {
            app.update(|cx| {
                let _ = view.update(cx, |this, cx| {
                    this.default_browser = sail_webkit::system::is_default_browser();
                    cx.notify();
                });
            });
        });
    }

    // MARK: Sections

    fn render_appearance(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let settings = cx.global::<Settings>().clone();
        let system = settings.theme == "system";
        vec![
            group(
                "Tema",
                vec![
                    div().p(px(18.)).flex().justify_center().child(self.theme.clone()).into_any_element(),
                    row(
                        "Chiaro o scuro come il Mac",
                        None,
                        toggle(
                            "theme-system",
                            system,
                            cx.listener(move |_, _, _, cx| {
                                settings::update(cx, |settings| {
                                    settings.theme = if settings.theme == "system" { "dark".into() } else { "system".into() };
                                });
                                settings::apply_theme(cx);
                            }),
                        )
                        .into_any_element(),
                        false,
                    ),
                ],
            ),
            group(
                "Barra laterale",
                vec![
                    row(
                        "Solo icone",
                        None,
                        toggle(
                            "sidebar-compact",
                            settings.sidebar_compact,
                            cx.listener(|_, _, _, cx| {
                                settings::update(cx, |settings| settings.sidebar_compact = !settings.sidebar_compact);
                                cx.refresh_windows();
                            }),
                        )
                        .into_any_element(),
                        false,
                    ),
                    row(
                        "Video nella barra laterale",
                        Some("Lasciando la scheda di un video, continua in basso nella barra invece che nel picture in picture."),
                        toggle(
                            "pip-in-sidebar",
                            settings.pip_in_sidebar,
                            cx.listener(|_, _, _, cx| {
                                settings::update(cx, |settings| settings.pip_in_sidebar = !settings.pip_in_sidebar);
                                crate::menus::refresh(cx);
                            }),
                        )
                        .into_any_element(),
                        false,
                    ),
                ],
            ),
        ]
    }

    fn render_new_tab(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let settings = cx.global::<Settings>().clone();
        let sky = crate::sky::Sky::now(crate::clock::now());
        let kind = settings.new_tab_background.clone();
        let picture = settings.new_tab_image.clone().filter(|path| path.exists());
        let mut backdrops: Vec<AnyElement> = vec![
            backdrop_card(
                "backdrop-sky",
                "Cielo in ASCII",
                kind == "sky",
                crate::thumbs::get(&format!("sky-woven-{sky:?}"), move || Some(sky.bytes(true).to_vec()), cx),
                |_, _, cx| crate::backdrop::set("sky", cx),
            ),
            backdrop_card(
                "backdrop-painting",
                "Cielo dipinto",
                kind == "painting",
                crate::thumbs::get(&format!("sky-painted-{sky:?}"), move || Some(sky.bytes(false).to_vec()), cx),
                |_, _, cx| crate::backdrop::set("painting", cx),
            ),
            backdrop_card("backdrop-none", "Nessuno", kind == "none", None, |_, _, cx| crate::backdrop::set("none", cx)),
        ];
        if let Some(path) = picture {
            let key = path.display().to_string();
            backdrops.push(backdrop_card(
                "backdrop-image",
                "La mia immagine",
                kind == "image",
                crate::thumbs::get(&key, move || std::fs::read(path).ok(), cx),
                |_, _, cx| crate::backdrop::set("image", cx),
            ));
        }
        backdrops.push(
            div()
                .id("backdrop-choose")
                .w(px(BACKDROP_WIDTH))
                .flex()
                .flex_col()
                .gap(px(7.))
                .cursor_pointer()
                .on_click(|_, _, cx| crate::backdrop::choose_picture(cx))
                .child(
                    div()
                        .h(px(BACKDROP_HEIGHT))
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded(px(10.))
                        .border_1()
                        .border_dashed()
                        .border_color(style::veil(0.30))
                        .hover(|box_| box_.bg(style::veil(0.05)))
                        .child(sized_icon("icons/plus.svg", style::muted(), 18.)),
                )
                .child(div().text_size(px(12.)).text_color(style::muted()).text_center().child("Scegli un'immagine…"))
                .into_any_element(),
        );

        let favorites: Vec<AnyElement> = cx
            .global::<Library>()
            .favorites
            .clone()
            .into_iter()
            .map(|favorite| {
                let id = favorite.id;
                div()
                    .px(px(16.))
                    .py(px(9.))
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .child(div().size(px(16.)).flex_none().child(site_icon(Favicons::for_page(cx, &favorite.url), style::faint())))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .child(div().text_size(px(13.)).overflow_hidden().whitespace_nowrap().text_ellipsis().child(SharedString::from(favorite.title.clone())))
                            .child(
                                div()
                                    .text_size(px(11.))
                                    .text_color(style::faint_text())
                                    .overflow_hidden()
                                    .whitespace_nowrap()
                                    .text_ellipsis()
                                    .child(SharedString::from(crate::widgets::pretty_url(&favorite.url))),
                            ),
                    )
                    .child(
                        div()
                            .id(("forget-favorite", id as usize))
                            .size(px(24.))
                            .flex_none()
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded_full()
                            .cursor_pointer()
                            .hover(|button| button.bg(style::veil(0.10)))
                            .on_click(move |_, _, cx| crate::library::remove_favorite(id, cx))
                            .child(sized_icon("icons/x.svg", style::muted(), 12.)),
                    )
                    .into_any_element()
            })
            .collect();
        let mut favorite_rows = favorites;
        favorite_rows.push(
            div()
                .px(px(16.))
                .py(px(10.))
                .flex()
                .items_center()
                .gap(px(8.))
                .child(field(&self.site_name, 130.))
                .child(div().flex_1().min_w_0().child(field_flex(&self.site_url)))
                .child(button("add-favorite", "Aggiungi", true, false, cx.listener(|this, _, window, cx| this.add_site(window, cx))))
                .into_any_element(),
        );

        let sites = settings.new_tab_sites.clone();
        vec![
            group("Sfondo", vec![div().p(px(16.)).flex().flex_wrap().gap(px(14.)).children(backdrops).into_any_element()]),
            group(
                "Sotto la ricerca",
                vec![
                    row(
                        "Siti in evidenza",
                        None,
                        segmented(
                            &[("visited", "Più visitati"), ("favorites", "Preferiti"), ("none", "Niente")],
                            &sites,
                            |id, cx| {
                                let id = id.to_string();
                                settings::update(cx, move |settings| settings.new_tab_sites = id);
                                cx.refresh_windows();
                            },
                        )
                        .into_any_element(),
                        false,
                    ),
                    row(
                        "Preferiti anche nella barra laterale",
                        None,
                        toggle(
                            "sidebar-favorites",
                            settings.sidebar_favorites,
                            cx.listener(|_, _, _, cx| {
                                settings::update(cx, |settings| settings.sidebar_favorites = !settings.sidebar_favorites);
                                cx.refresh_windows();
                            }),
                        )
                        .into_any_element(),
                        false,
                    ),
                ],
            ),
            group("Preferiti", favorite_rows),
        ]
    }

    fn render_general(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let settings = cx.global::<Settings>().clone();
        let engine = sail_core::search_engine(&settings.search_engine).name;
        let engines: Vec<(String, String, bool)> = SEARCH_ENGINES
            .iter()
            .map(|choice| (choice.name.to_string(), format!("engine:{}", choice.id), choice.id == settings.search_engine))
            .collect();
        let is_app = sail_webkit::system::is_app();
        let default_control = if self.default_browser {
            div()
                .flex()
                .items_center()
                .gap(px(6.))
                .text_size(px(12.5))
                .text_color(style::muted())
                .child(icon("icons/check.svg", style::accent()))
                .child("Sail è il predefinito")
                .into_any_element()
        } else {
            button("default-browser", "Rendi predefinito", is_app, false, cx.listener(|this, _, _, cx| this.make_default_browser(cx)))
                .into_any_element()
        };
        vec![
            group(
                "Ricerca",
                vec![row("Motore di ricerca", None, dropdown("engine", engine.to_string(), engines, cx).into_any_element(), false)],
            ),
            group(
                "Download",
                vec![setting_toggle(
                    "Chiedi dove salvare",
                    None,
                    "ask-download",
                    settings.ask_download_location,
                    |settings| settings.ask_download_location = !settings.ask_download_location,
                    cx,
                )],
            ),
            group(
                "Importa",
                vec![row(
                    "Da un altro browser",
                    Some("Da Chrome la cronologia e la barra dei preferiti, da Arc le schede salvate."),
                    div()
                        .flex()
                        .gap(px(6.))
                        .child(button("import-chrome", "Chrome", true, false, cx.listener(|this, _, _, cx| {
                            let said = crate::import::from_chrome(cx);
                            this.say(said, cx);
                        })))
                        .child(button("import-arc", "Arc", true, false, cx.listener(|this, _, _, cx| {
                            let said = crate::import::from_arc(cx);
                            this.say(said, cx);
                        })))
                        .into_any_element(),
                    false,
                )],
            ),
            group(
                "Sistema",
                vec![row(
                    "Browser predefinito",
                    (!is_app).then_some("Solo nell'app installata."),
                    default_control,
                    false,
                )],
            ),
        ]
    }

    fn render_tabs(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let settings = cx.global::<Settings>().clone();
        let sleep_label = |minutes: Option<u32>| match minutes {
            Some(60) => "1 ora".to_string(),
            Some(minutes) => format!("{minutes} min"),
            None => "Mai".to_string(),
        };
        let awake_label = |max: Option<u32>| match max {
            Some(max) => max.to_string(),
            None => "Senza limite".to_string(),
        };
        let archive_label = |hours: Option<u32>| match hours {
            Some(12) => "12 ore".to_string(),
            Some(24) => "1 giorno".to_string(),
            Some(hours) => format!("{} giorni", hours / 24),
            None => "Mai".to_string(),
        };
        let menu = |key: &str, choices: &[Option<u32>], now: Option<u32>, label: &dyn Fn(Option<u32>) -> String| -> Vec<(String, String, bool)> {
            choices
                .iter()
                .map(|choice| {
                    let value = choice.map(|value| value.to_string()).unwrap_or_else(|| "never".into());
                    (label(*choice), format!("{key}:{value}"), *choice == now)
                })
                .collect()
        };
        let sleep = menu("sleep", SLEEP_CHOICES, settings.sleep_after_minutes, &sleep_label);
        let awake = menu("awake", AWAKE_CHOICES, settings.max_awake_tabs, &awake_label);
        let archive = menu("archive", ARCHIVE_CHOICES, settings.archive_after_hours, &archive_label);
        vec![
            group(
                "Schede ferme",
                vec![
                    row(
                        "Addormenta dopo",
                        Some("Una scheda che dorme libera la memoria e torna dov'era."),
                        dropdown("sleep", sleep_label(settings.sleep_after_minutes), sleep, cx).into_any_element(),
                        false,
                    ),
                    row(
                        "Sveglie al massimo",
                        Some("Le altre dormono subito; i preferiti dopo 5 minuti, gli altri spazi dopo 2."),
                        dropdown("awake", awake_label(settings.max_awake_tabs), awake, cx).into_any_element(),
                        false,
                    ),
                    row(
                        "Archivia dopo",
                        Some("Escono dalla barra; la barra dei comandi le ritrova."),
                        dropdown("archive", archive_label(settings.archive_after_hours), archive, cx).into_any_element(),
                        false,
                    ),
                ],
            ),
            group(
                "Memoria",
                vec![setting_toggle(
                    "Registro della memoria",
                    Some("Ogni 15 minuti, nella cartella memory dei dati."),
                    "memory-log",
                    settings.memory_log,
                    |settings| settings.memory_log = !settings.memory_log,
                    cx,
                )],
            ),
        ]
    }

    fn render_privacy(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let settings = cx.global::<Settings>().clone();
        let sites: Vec<(String, sail_core::sites::Site)> = cx
            .global::<SiteStore>()
            .0
            .iter()
            .map(|(name, site)| (name.to_string(), site.clone()))
            .collect();
        let history_count = HistoryStore::count(cx);

        let unblocked: Vec<AnyElement> = sites
            .iter()
            .filter(|(_, site)| site.adblock == Some(false))
            .map(|(name, _)| {
                let site = name.clone();
                site_row(
                    name,
                    Vec::new(),
                    button(
                        SharedString::from(format!("reblock-{name}")),
                        "Riattiva",
                        true,
                        false,
                        cx.listener(move |_, _, _, cx| {
                            let site = site.clone();
                            sites::update(cx, move |sites| sites.set_blocks_ads(&site, true));
                        }),
                    )
                    .into_any_element(),
                )
            })
            .collect();

        let remembered: Vec<AnyElement> = sites
            .iter()
            .filter(|(_, site)| {
                site.zoom.is_some() || site.camera.is_some() || site.microphone.is_some() || site.location.is_some()
            })
            .map(|(name, site)| {
                let mut tags = Vec::new();
                let answer = |allowed: bool| if allowed { "consentita" } else { "negata" };
                if let Some(allowed) = site.camera {
                    tags.push(format!("Fotocamera {}", answer(allowed)));
                }
                if let Some(allowed) = site.microphone {
                    tags.push(format!("Microfono {}", if allowed { "consentito" } else { "negato" }));
                }
                if let Some(allowed) = site.location {
                    tags.push(format!("Posizione {}", answer(allowed)));
                }
                if let Some(zoom) = site.zoom {
                    tags.push(format!("Zoom {}", zoom_label(zoom)));
                }
                let forget = name.clone();
                site_row(
                    name,
                    tags,
                    button(
                        SharedString::from(format!("forget-{name}")),
                        "Dimentica",
                        true,
                        false,
                        cx.listener(move |_, _, _, cx| {
                            let site = forget.clone();
                            sites::update(cx, move |sites| {
                                let blocks = sites.blocks_ads(&site);
                                sites.forget(&site);
                                sites.set_blocks_ads(&site, blocks);
                            });
                        }),
                    )
                    .into_any_element(),
                )
            })
            .collect();

        vec![
            group(
                "Pubblicità e traccianti",
                vec![
                    row(
                        "Blocca pubblicità e traccianti",
                        Some("EasyList, EasyPrivacy ed EasyList Italia, aggiornate ogni 4 giorni."),
                        toggle(
                            "adblock",
                            settings.adblock,
                            cx.listener(|_, _, _, cx| {
                                settings::update(cx, |settings| settings.adblock = !settings.adblock);
                            }),
                        )
                        .into_any_element(),
                        false,
                    ),
                    setting_toggle(
                        "Nascondi i banner dei cookie e i fastidi",
                        Some("Avvisi dei cookie, inviti alle newsletter, finestrelle delle app."),
                        "annoyances",
                        settings.block_annoyances,
                        |settings| settings.block_annoyances = !settings.block_annoyances,
                        cx,
                    ),
                    list_row(
                        "Siti dove l'adblock è spento",
                        "Dal clic destro sulla scheda o dallo scudo nel campo dell'indirizzo.",
                        unblocked,
                        "Nessuno",
                    ),
                ],
            ),
            group(
                "Collegamenti",
                vec![
                    setting_toggle(
                        "Togli i parametri di tracciamento",
                        Some("utm_source, fbclid, gclid e simili."),
                        "strip-tracking",
                        settings.strip_tracking,
                        |settings| settings.strip_tracking = !settings.strip_tracking,
                        cx,
                    ),
                    setting_toggle(
                        "Prova prima https",
                        Some("Torna a http se il sito non lo regge."),
                        "upgrade-https",
                        settings.upgrade_https,
                        |settings| settings.upgrade_https = !settings.upgrade_https,
                        cx,
                    ),
                    setting_toggle(
                        "Offri di salvare le password",
                        Some("Nel portachiavi del Mac."),
                        "save-passwords",
                        settings.save_passwords,
                        |settings| settings.save_passwords = !settings.save_passwords,
                        cx,
                    ),
                ],
            ),
            group(
                "Siti",
                vec![list_row(
                    "Permessi e zoom ricordati",
                    "Fotocamera, microfono, posizione e zoom.",
                    remembered,
                    "Nessun sito",
                )],
            ),
            group(
                "Dati",
                vec![
                    row(
                        "Cronologia",
                        Some(&*format!(
                            "{} nella cronologia, usate per i suggerimenti della barra comandi.",
                            if history_count == 1 { "1 pagina".to_string() } else { format!("{history_count} pagine") }
                        )),
                        button(
                            "clear-history",
                            "Cancella la cronologia",
                            history_count > 0,
                            true,
                            cx.listener(|this, _, window, cx| this.clear_history(window, cx)),
                        )
                        .into_any_element(),
                        false,
                    ),
                    row(
                        "Dati dei siti",
                        Some("Cookie, accessi e dati salvati dai siti."),
                        button(
                            "clear-site-data",
                            "Cancella i dati dei siti",
                            true,
                            true,
                            cx.listener(|this, _, window, cx| this.clear_site_data(window, cx)),
                        )
                        .into_any_element(),
                        false,
                    ),
                ],
            ),
        ]
    }

    fn render_extensions(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        if !sail_webkit::extensions::supported() {
            return vec![
                div()
                    .text_size(px(12.5))
                    .text_color(style::muted())
                    .child("Le estensioni di WebKit arrivano con macOS 15.4: con questa versione non ci sono.")
                    .into_any_element(),
            ];
        }
        let state = cx.global::<Extensions>();
        let status = state.status.clone();
        let loaded = state.loaded.clone();
        let failed = state.failed.clone();

        let mut rows: Vec<AnyElement> = loaded
            .into_iter()
            .map(|extension| {
                let mut tags = Vec::new();
                if !extension.version.is_empty() {
                    tags.push(format!("Versione {}", extension.version));
                }
                if !extension.description.is_empty() {
                    tags.push(extension.description.clone());
                }
                if !extension.problems.is_empty() {
                    tags.push(format!("{} avvisi di WebKit", extension.problems.len()));
                }
                let name = if extension.name.is_empty() { extension.id.clone() } else { extension.name.clone() };
                let (id, removed) = (extension.id.clone(), name.clone());
                let options = extension.id.clone();
                let shown = !cx.global::<Settings>().hidden_extension_buttons.contains(&extension.id);
                let everywhere = sail_webkit::extensions::has_all_sites(&extension.id);
                for line in sail_webkit::extensions::granted(&extension.id) {
                    let shown_line = line.replace("permission ", "permesso: ").replace("pattern ", "siti: ");
                    tags.push(format!("Concesso {shown_line}"));
                }
                let (button_id, sites_id) = (extension.id.clone(), extension.id.clone());
                let controls = div()
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .child(
                        div().flex().items_center().gap(px(4.)).text_size(px(11.)).text_color(style::muted())
                            .child("Pulsante")
                            .child(toggle_owned(
                                SharedString::from(format!("show-{}", extension.id)),
                                shown,
                                move |_, _, cx| {
                                    let id = button_id.clone();
                                    settings::update(cx, move |settings| {
                                        if settings.hidden_extension_buttons.contains(&id) {
                                            settings.hidden_extension_buttons.retain(|hidden| *hidden != id);
                                        } else {
                                            settings.hidden_extension_buttons.push(id);
                                        }
                                    });
                                    cx.refresh_windows();
                                },
                            )),
                    )
                    .child(
                        div().flex().items_center().gap(px(4.)).text_size(px(11.)).text_color(style::muted())
                            .child("Tutti i siti")
                            .child(toggle_owned(
                                SharedString::from(format!("sites-{}", extension.id)),
                                everywhere,
                                move |_, _, cx| {
                                    sail_webkit::extensions::set_all_sites(&sites_id, !everywhere);
                                    cx.refresh_windows();
                                },
                            )),
                    )
                    .when(extension.has_options, |controls| {
                        controls.child(button(
                            SharedString::from(format!("options-{}", extension.id)),
                            "Opzioni",
                            true,
                            false,
                            move |_, _, cx| extensions::open_options(&options, cx),
                        ))
                    })
                    .child(button(
                        SharedString::from(format!("remove-{}", extension.id)),
                        "Rimuovi",
                        true,
                        true,
                        cx.listener(move |this, _, window, cx| {
                            this.remove_extension(id.clone(), removed.clone(), window, cx)
                        }),
                    ));
                site_row(&name, tags, controls.into_any_element())
            })
            .collect();
        rows.extend(failed.into_iter().map(|(id, reason)| {
            let removed = id.clone();
            site_row(
                &id,
                vec![format!("Non caricata: {reason}")],
                button(
                    SharedString::from(format!("remove-failed-{id}")),
                    "Rimuovi",
                    true,
                    true,
                    cx.listener(move |this, _, window, cx| {
                        this.remove_extension(removed.clone(), removed.clone(), window, cx)
                    }),
                )
                .into_any_element(),
            )
        }));

        let install = div()
            .flex()
            .items_center()
            .gap(px(8.))
            .child(
                div()
                    .flex_1()
                    .h(px(30.))
                    .px(px(10.))
                    .flex()
                    .items_center()
                    .rounded(px(8.))
                    .bg(style::veil(0.06))
                    .text_size(px(12.5))
                    .child(Input::new(&self.store_link).appearance(false).cleanable(false)),
            )
            .child(button(
                "install-extension",
                "Installa",
                true,
                false,
                cx.listener(|this, _, window, cx| this.install_extension(window, cx)),
            ))
            .into_any_element();

        vec![
            group(
                "Installa",
                vec![
                    row(
                        "Dal Chrome Web Store",
                        Some(&*match &status {
                            Some(status) => status.clone(),
                            None => "Incolla il link della pagina dell'estensione.".to_string(),
                        }),
                        install,
                        true,
                    ),
                    row(
                        "Cartella delle estensioni",
                        Some("Un'estensione scompattata si carica al prossimo avvio."),
                        button(
                            "reveal-extensions",
                            "Mostra nel Finder",
                            true,
                            false,
                            cx.listener(|_, _, _, _| {
                                let _ = std::process::Command::new("/usr/bin/open").arg(extensions::folder()).status();
                            }),
                        )
                        .into_any_element(),
                        false,
                    ),
                ],
            ),
            group(
                "Installate",
                vec![list_row(
                    "Estensioni",
                    "Girano in tutte le pagine.",
                    rows,
                    "Nessuna estensione",
                )],
            ),
        ]
    }

    fn render_about(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let folder = paths::data_dir();
        let shown: SharedString = folder.to_string_lossy().replace(
            &std::env::var("HOME").unwrap_or_default(),
            "~",
        ).into();
        vec![
            div()
                .pt(px(8.))
                .pb(px(18.))
                .flex()
                .flex_col()
                .gap(px(4.))
                .child(div().text_size(px(26.)).font_weight(gpui::FontWeight::SEMIBOLD).child("Sail"))
                .child(
                    div()
                        .text_size(px(12.5))
                        .text_color(style::muted())
                        .child(format!("Versione {}", env!("CARGO_PKG_VERSION"))),
                )
                .child(
                    div()
                        .text_size(px(12.5))
                        .text_color(style::faint_text())
                        .child("Un browser personale e leggero per macOS, in Rust, sulle pagine di WebKit."),
                )
                .into_any_element(),
            group(
                "File",
                vec![row(
                    "Cartella dei dati",
                    Some(&*shown),
                    button(
                        "reveal-data",
                        "Mostra nel Finder",
                        true,
                        false,
                        cx.listener(move |_, _, _, _| {
                            let _ = std::process::Command::new("/usr/bin/open").arg(paths::data_dir()).status();
                        }),
                    )
                    .into_any_element(),
                    false,
                )],
            ),
        ]
    }
}

impl Render for SettingsView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // Glass as the browser's windows, or plain.
        let background = style::window_background();
        if self.background != Some(background) {
            window.set_background_appearance(background);
            self.background = Some(background);
        }
        let (mut top, mut bottom) = (style::color(style::DESK_TOP), style::color(style::DESK_BOTTOM));
        if style::is_glass() {
            (top.a, bottom.a) = style::glass_cover();
        }
        let section = self.section;
        let nav = Section::ALL.map(|candidate| {
            let current = candidate == section;
            div()
                .id(candidate.label())
                .h(px(34.))
                .px(px(8.))
                .flex()
                .items_center()
                .gap(px(10.))
                .rounded(px(9.))
                .text_size(px(13.))
                .cursor_pointer()
                .when(current, |item| item.bg(style::veil(0.11)).text_color(style::text()))
                .when(!current, |item| item.text_color(style::muted()).hover(|item| item.bg(style::veil(0.05))))
                .on_click(cx.listener(move |this, _, _, cx| this.show(candidate, cx)))
                .child(
                    div()
                        .size(px(22.))
                        .flex_none()
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded(px(6.))
                        .bg(candidate.tint())
                        .child(sized_icon(candidate.icon(), gpui::white(), 13.)),
                )
                .child(candidate.label())
        });
        let content = match section {
            Section::Appearance => self.render_appearance(cx),
            Section::NewTab => self.render_new_tab(cx),
            Section::General => self.render_general(cx),
            Section::Tabs => self.render_tabs(cx),
            Section::Privacy => self.render_privacy(cx),
            Section::Extensions => self.render_extensions(cx),
            Section::About => self.render_about(cx),
        };

        div()
            .id("settings")
            .track_focus(&self.focus)
            .on_action(cx.listener(Self::on_choice))
            .size_full()
            .flex()
            .flex_row()
            .bg(linear_gradient(180., linear_color_stop(top, 0.), linear_color_stop(bottom, 1.)))
            .text_color(style::text())
            // The pages, on a lighter column.
            .child(
                div()
                    .w(px(212.))
                    .h_full()
                    .flex_none()
                    .pt(px(style::TOP_ROW + 10.))
                    .px(px(12.))
                    .flex()
                    .flex_col()
                    .gap(px(2.))
                    .bg(style::veil(0.035))
                    .border_r_1()
                    .border_color(style::veil(0.06))
                    .children(nav),
            )
            .child(
                div()
                    .id("settings-content")
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .overflow_y_scroll()
                    .child(
                        div()
                            .w_full()
                            .max_w(px(640.))
                            .mx_auto()
                            .pt(px(style::TOP_ROW + 6.))
                            .px(px(30.))
                            .pb(px(36.))
                            .flex()
                            .flex_col()
                            .gap(px(22.))
                            .child(div().text_size(px(24.)).font_weight(gpui::FontWeight::BOLD).child(section.label()))
                            .children(self.notice.clone().map(|notice| {
                                div()
                                    .px(px(14.))
                                    .py(px(9.))
                                    .rounded(px(10.))
                                    .bg(style::accent().opacity(0.14))
                                    .text_size(px(12.5))
                                    .text_color(style::text())
                                    .child(notice)
                            }))
                            .children(content),
                    ),
            )
    }
}

// MARK: Pieces

/// A backdrop's picture and size, on the new tab's page.
const BACKDROP_WIDTH: f32 = 120.;
const BACKDROP_HEIGHT: f32 = 70.;

/// A backdrop to choose: its small picture (or the theme's colors), its
/// name, a ring of the accent when chosen.
fn backdrop_card(
    id: &'static str,
    label: &'static str,
    chosen: bool,
    picture: Option<std::sync::Arc<gpui::RenderImage>>,
    on_click: impl Fn(&gpui::ClickEvent, &mut Window, &mut App) + 'static,
) -> AnyElement {
    let preview = match picture {
        Some(picture) => img(gpui::ImageSource::Render(picture))
            .size_full()
            .object_fit(gpui::ObjectFit::Cover)
            .rounded(px(8.))
            .into_any_element(),
        None => div()
            .size_full()
            .rounded(px(8.))
            .bg(linear_gradient(
                180.,
                linear_color_stop(style::color(style::DESK_TOP), 0.),
                linear_color_stop(style::color(style::DESK_BOTTOM), 1.),
            ))
            .into_any_element(),
    };
    div()
        .id(id)
        .w(px(BACKDROP_WIDTH))
        .flex()
        .flex_col()
        .gap(px(7.))
        .cursor_pointer()
        .on_click(on_click)
        .child(
            div()
                .h(px(BACKDROP_HEIGHT))
                .p(px(2.))
                .rounded(px(10.))
                .border_2()
                .border_color(if chosen { style::accent() } else { style::veil(0.10) })
                .child(preview),
        )
        .child(
            div()
                .text_size(px(12.))
                .text_center()
                .text_color(if chosen { style::text() } else { style::muted() })
                .child(label),
        )
        .into_any_element()
}

/// A titled group of rows, on a card.
fn group(title: &'static str, rows: Vec<AnyElement>) -> AnyElement {
    div()
        .flex()
        .flex_col()
        .gap(px(8.))
        .child(
            div()
                .pl(px(4.))
                .text_size(px(12.5))
                .font_weight(gpui::FontWeight::SEMIBOLD)
                .text_color(style::muted())
                .child(title),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .rounded(px(12.))
                .bg(style::card())
                .border_1()
                .border_color(style::card_edge())
                .children(rows.into_iter().enumerate().map(|(index, row)| {
                    div().when(index > 0, |row| row.border_t_1().border_color(style::veil(0.06))).child(row)
                })),
        )
        .into_any_element()
}

/// A setting: its name, a short word on it if needed, and its control,
/// beside or below.
fn row(label: &'static str, detail: Option<&str>, control: AnyElement, below: bool) -> AnyElement {
    let text = div()
        .flex_1()
        .min_w_0()
        .flex()
        .flex_col()
        .gap(px(2.))
        .child(div().text_size(px(13.5)).child(label))
        .children(detail.map(|detail| {
            div().text_size(px(11.5)).text_color(style::faint_text()).child(SharedString::from(detail.to_string()))
        }));
    let base = div().px(px(16.)).py(px(11.)).min_h(px(48.)).flex().gap(px(14.));
    if below {
        base.flex_col().child(text).child(control).into_any_element()
    } else {
        base.items_center().child(text).child(div().flex_none().child(control)).into_any_element()
    }
}

/// A setting that is a list: its rows, or a word when it is empty.
fn list_row(label: &'static str, detail: &'static str, items: Vec<AnyElement>, empty: &'static str) -> AnyElement {
    let is_empty = items.is_empty();
    div()
        .px(px(16.))
        .py(px(12.))
        .flex()
        .flex_col()
        .gap(px(8.))
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(2.))
                .child(div().text_size(px(13.5)).child(label))
                .child(div().text_size(px(11.5)).text_color(style::faint_text()).child(detail)),
        )
        .when(is_empty, |list| list.child(div().text_size(px(12.)).text_color(style::faint_text()).child(empty)))
        .children(items)
        .into_any_element()
}

/// A site in a list, with what is remembered about it.
fn site_row(name: &str, tags: Vec<String>, control: AnyElement) -> AnyElement {
    div()
        .px(px(10.))
        .py(px(8.))
        .flex()
        .items_center()
        .gap(px(10.))
        .rounded(px(9.))
        .bg(style::veil(0.04))
        .child(icon("icons/globe.svg", style::faint()))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .gap(px(2.))
                .child(div().text_size(px(12.5)).child(SharedString::from(name.to_string())))
                .children((!tags.is_empty()).then(|| {
                    div().text_size(px(11.)).text_color(style::faint_text()).child(SharedString::from(tags.join(" · ")))
                })),
        )
        .child(control)
        .into_any_element()
}

/// The hours after which an idle tab goes to the archive.
const ARCHIVE_CHOICES: &[Option<u32>] = &[None, Some(12), Some(24), Some(72), Some(168)];

/// A row with an on and off switch for one setting.
fn setting_toggle(
    label: &'static str,
    detail: Option<&'static str>,
    id: &'static str,
    on: bool,
    flip: fn(&mut Settings),
    cx: &mut Context<SettingsView>,
) -> AnyElement {
    row(label, detail, toggle(id, on, cx.listener(move |_, _, _, cx| settings::update(cx, flip))).into_any_element(), false)
}

/// A few choices side by side, the chosen one raised.
fn segmented(
    choices: &[(&'static str, &'static str)],
    chosen: &str,
    choose: impl Fn(&str, &mut App) + Clone + 'static,
) -> impl IntoElement {
    div()
        .h(px(30.))
        .p(px(2.))
        .flex()
        .rounded_full()
        .bg(style::veil(0.08))
        .children(choices.iter().map(|(id, label)| {
            let on = *id == chosen;
            let choose = choose.clone();
            let id = *id;
            div()
                .id(SharedString::from(format!("segment-{id}")))
                .h_full()
                .px(px(12.))
                .flex()
                .items_center()
                .rounded_full()
                .cursor_pointer()
                .text_size(px(12.5))
                .when(on, |segment| segment.bg(style::color(style::POPOVER)).shadow_sm().text_color(style::text()))
                .when(!on, |segment| segment.text_color(style::muted()).hover(|segment| segment.text_color(style::text())))
                .on_click(move |_, _, cx| choose(id, cx))
                .child(*label)
        }))
}

/// The value chosen, a click away from a menu of the others.
fn dropdown(
    id: &'static str,
    value: String,
    choices: Vec<(String, String, bool)>,
    cx: &mut Context<SettingsView>,
) -> impl IntoElement {
    div()
        .id(id)
        .h(px(28.))
        .pl(px(12.))
        .pr(px(8.))
        .flex()
        .items_center()
        .gap(px(6.))
        .rounded_full()
        .bg(style::veil(0.08))
        .cursor_pointer()
        .hover(|button| button.bg(style::veil(0.12)))
        .text_size(px(12.5))
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                let mut menu = NativeMenu::new();
                for (label, command, checked) in &choices {
                    menu = menu.menu_with_check(label.clone(), *checked, Box::new(SettingChoice(command.clone())));
                }
                window.focus(&this.focus, cx);
                menu.show(event.position, window, cx);
            }),
        )
        .child(SharedString::from(value))
        .child(sized_icon("icons/chevrons-up-down.svg", style::faint_text(), 12.))
}

/// A field of the window, so wide.
fn field(input: &Entity<InputState>, width: f32) -> impl IntoElement {
    div()
        .w(px(width))
        .h(px(30.))
        .px(px(10.))
        .flex()
        .items_center()
        .rounded(px(8.))
        .bg(style::veil(0.07))
        .text_size(px(12.5))
        .child(Input::new(input).appearance(false).cleanable(false))
}

/// A field that takes the room left.
fn field_flex(input: &Entity<InputState>) -> impl IntoElement {
    div()
        .w_full()
        .h(px(30.))
        .px(px(10.))
        .flex()
        .items_center()
        .rounded(px(8.))
        .bg(style::veil(0.07))
        .text_size(px(12.5))
        .child(Input::new(input).appearance(false).cleanable(false))
}

fn toggle_owned(id: SharedString, on: bool, on_click: impl Fn(&gpui::ClickEvent, &mut Window, &mut App) + 'static) -> impl IntoElement {
    div()
        .id(id)
        .w(px(32.))
        .h(px(18.))
        .flex_none()
        .p(px(2.))
        .flex()
        .items_center()
        .when(on, |track| track.justify_end().bg(style::accent()))
        .when(!on, |track| track.justify_start().bg(style::veil(0.18)))
        .rounded_full()
        .cursor_pointer()
        .on_click(on_click)
        .child(div().size(px(14.)).rounded_full().bg(gpui::white()).shadow_sm())
}

fn toggle(id: &'static str, on: bool, on_click: impl Fn(&gpui::ClickEvent, &mut Window, &mut App) + 'static) -> impl IntoElement {
    div()
        .id(id)
        .w(px(40.))
        .h(px(24.))
        .flex_none()
        .p(px(2.))
        .flex()
        .items_center()
        .when(on, |track| track.justify_end().bg(style::accent()))
        .when(!on, |track| track.justify_start().bg(style::veil(0.18)))
        .rounded_full()
        .cursor_pointer()
        .on_click(on_click)
        .child(div().size(px(20.)).rounded_full().bg(gpui::white()).shadow_sm())
}

fn button(
    id: impl Into<gpui::ElementId>,
    label: &'static str,
    enabled: bool,
    danger: bool,
    on_click: impl Fn(&gpui::ClickEvent, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    let color = if danger { style::danger() } else { style::text() };
    div()
        .id(id)
        .flex_none()
        .h(px(28.))
        .px(px(14.))
        .flex()
        .items_center()
        .rounded_full()
        .bg(style::veil(0.08))
        .text_size(px(12.5))
        .when(enabled, |button| button.text_color(color).cursor_pointer().hover(|button| button.bg(style::veil(0.13))).on_click(on_click))
        .when(!enabled, |button| button.text_color(style::faint_text()))
        .child(label)
}
