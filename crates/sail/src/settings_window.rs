//! The settings window (⌘,): a window of its own, of glass in Sail's
//! colors. On the left the pages, on a floating column; on the right each
//! page made of blocks to look at more than to read: pictures to choose
//! (themes, backdrops, the sidebar), a grid of the search engines with
//! their logos, cards for the browsers to import from and the extensions.
//! Every change is written at once and the browser windows follow it.

use std::cell::RefCell;
use std::collections::HashSet;
use std::path::PathBuf;

use gpui::{
    Action, AnyElement, AnyWindowHandle, App, AppContext, Bounds, Context, Entity, FocusHandle, Global, Hsla,
    InteractiveElement, IntoElement, MouseButton, MouseDownEvent, ParentElement, PathPromptOptions, Render, SharedString,
    StatefulInteractiveElement, Styled, Subscription, TitlebarOptions, WeakEntity, Window, WindowBounds, WindowOptions,
    div, hsla, img, linear_color_stop, linear_gradient, point, prelude::*, px, relative, size,
};
use gpui_component::Root;
use gpui_component::input::{Input, InputEvent, InputState};
use gpui_component::native_menu::NativeMenu;
use sail_core::SEARCH_ENGINES;
use sail_core::sites::zoom_label;
use serde::Deserialize;

use crate::browser::{ThemeWindow, theme_sample};
use crate::extensions::{self, Extensions};
use crate::library::Library;
use crate::overlay::host;
use crate::services::{Favicons, HistoryStore};
use crate::settings::{self, AWAKE_CHOICES, CustomTheme, SLEEP_CHOICES, Settings};
use crate::sites::{self, SiteStore};
use crate::widgets::{icon, site_icon, sized_icon};
use crate::{passwords, paths, style};

/// A choice from one of the window's menus: `engine:google`, `sleep:15`,
/// `awake:none`, `archive:24`, `ext-button:<id>`, `ext-remove:<id>`…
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
            traffic_light_position: Some(point(px(22.), px(22.))),
        }),
        window_bounds: Some(WindowBounds::Windowed(Bounds::centered(None, size(px(920.), px(700.)), cx))),
        window_min_size: Some(size(px(780.), px(540.))),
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
    Passwords,
    Extensions,
    Claude,
    About,
}

impl Section {
    const ALL: [Section; 9] = [
        Section::Appearance,
        Section::NewTab,
        Section::General,
        Section::Tabs,
        Section::Privacy,
        Section::Passwords,
        Section::Extensions,
        Section::Claude,
        Section::About,
    ];

    fn label(self) -> &'static str {
        match self {
            Section::Appearance => "Aspetto",
            Section::NewTab => "Nuova scheda",
            Section::General => "Generale",
            Section::Tabs => "Schede e memoria",
            Section::Privacy => "Privacy e siti",
            Section::Passwords => "Password",
            Section::Extensions => "Estensioni",
            Section::Claude => "Claude",
            Section::About => "Informazioni",
        }
    }

    /// One line under the page's title.
    fn line(self) -> &'static str {
        match self {
            Section::Appearance => "Il tema, la barra laterale, il vetro.",
            Section::NewTab => "Lo sfondo, i siti sotto la ricerca, i preferiti.",
            Section::General => "Ricerca, download, importare, il browser predefinito.",
            Section::Tabs => "Quando le schede dormono, e la memoria.",
            Section::Privacy => "Pubblicità, tracciamento, i dati dei siti.",
            Section::Passwords => "Quelle che Sail tiene per i siti, protette dal tuo Mac.",
            Section::Extensions => "Quelle installate, da accendere, spegnere o togliere.",
            Section::Claude => "Claude usa Sail come browser, con i tuoi account.",
            Section::About => "",
        }
    }

    fn icon(self) -> &'static str {
        match self {
            Section::Appearance => "icons/palette.svg",
            Section::NewTab => "icons/house.svg",
            Section::General => "icons/settings.svg",
            Section::Tabs => "icons/layers.svg",
            Section::Privacy => "icons/shield.svg",
            Section::Passwords => "icons/key-round.svg",
            Section::Extensions => "icons/puzzle.svg",
            Section::Claude => "icons/asterisk.svg",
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
            Section::Passwords => (38., 0.82, 0.50),
            Section::Extensions => (28., 0.85, 0.55),
            Section::Claude => (15., 0.62, 0.58),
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
    /// The palette of the author's theme, wide.
    theme: Entity<ThemeWindow>,
    /// A favorite to add: its name and its address.
    site_name: Entity<InputState>,
    site_url: Entity<InputState>,
    /// The window's background as last set: glass or plain.
    background: Option<gpui::WindowBackgroundAppearance>,
    /// A password shown (site, name, password), and one asked to be
    /// forgotten (a second press does).
    password_shown: Option<(String, String, String)>,
    password_forgetting: Option<(String, String)>,
    /// When the open passwords close again, already watched.
    password_watch: Option<std::time::Instant>,
    _subscriptions: Vec<Subscription>,
}

impl SettingsView {
    fn new(section: Section, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let site_name = cx.new(|cx| InputState::new(window, cx).placeholder("Nome"));
        let site_url = cx.new(|cx| InputState::new(window, cx).placeholder("Indirizzo, es. github.com"));
        let theme = cx.new(ThemeWindow::embedded);
        let subscriptions = vec![
            cx.observe_global::<Settings>(|_, cx| cx.notify()),
            cx.observe_global::<SiteStore>(|_, cx| cx.notify()),
            cx.observe_global::<Extensions>(|_, cx| cx.notify()),
            cx.observe_global::<Library>(|_, cx| cx.notify()),
            cx.observe_global::<crate::claude::ClaudeLink>(|_, cx| cx.notify()),
            cx.subscribe_in(&site_url, window, |this, _, event: &InputEvent, window, cx| {
                if let InputEvent::PressEnter { .. } = event {
                    this.add_site(window, cx);
                }
            }),
            // macOS may have changed the default browser while away.
            cx.observe_window_activation(window, |this, window, cx| {
                if window.is_window_active() {
                    this.default_browser = platform::system::is_default_browser();
                    cx.notify();
                }
            }),
        ];
        Self {
            section,
            focus: cx.focus_handle(),
            default_browser: platform::system::is_default_browser(),
            notice: None,
            theme,
            site_name,
            site_url,
            background: None,
            password_shown: None,
            password_forgetting: None,
            password_watch: None,
            _subscriptions: subscriptions,
        }
    }

    fn show(&mut self, section: Section, cx: &mut Context<Self>) {
        self.section = section;
        self.notice = None;
        cx.notify();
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

    /// A folder for the downloads, chosen in macOS's panel.
    fn choose_download_folder(&mut self, cx: &mut Context<Self>) {
        let chosen = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some("Scegli".into()),
        });
        cx.spawn(async move |_, cx| {
            let Ok(Ok(Some(paths))) = chosen.await else { return };
            let Some(folder) = paths.into_iter().next() else { return };
            cx.update(|cx| {
                settings::update(cx, move |settings| settings.download_folder = Some(folder));
            });
        })
        .detach();
    }

    /// A choice from a menu of the window.
    fn on_choice(&mut self, choice: &SettingChoice, window: &mut Window, cx: &mut Context<Self>) {
        let (key, value) = choice.0.split_once(':').unwrap_or((choice.0.as_str(), ""));
        let number = value.parse::<u32>().ok();
        let value = value.to_string();
        match key {
            "engine" => settings::update(cx, move |settings| settings.search_engine = value),
            "sleep" => settings::update(cx, move |settings| settings.sleep_after_minutes = number),
            "awake" => settings::update(cx, move |settings| settings.max_awake_tabs = number),
            "archive" => settings::update(cx, move |settings| settings.archive_after_hours = number),
            "ext-button" => {
                settings::update(cx, move |settings| {
                    if settings.hidden_extension_buttons.contains(&value) {
                        settings.hidden_extension_buttons.retain(|hidden| *hidden != value);
                    } else {
                        settings.hidden_extension_buttons.push(value);
                    }
                });
                cx.refresh_windows();
            }
            "ext-sites" => {
                let everywhere = platform::extensions::has_all_sites(&value);
                platform::extensions::set_all_sites(&value, !everywhere);
                cx.refresh_windows();
            }
            "ext-options" => extensions::open_options(&value, host(window)),
            "ext-remove" => {
                let name = extensions::listed(cx).into_iter().find(|listed| listed.id == value).map(|listed| listed.name);
                self.remove_extension(value.clone(), name.unwrap_or(value), window, cx);
            }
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
        let Some(sheet_window) = host(window).and_then(platform::dialogs::host_window) else {
            return;
        };
        let app = cx.to_async();
        let this = cx.entity().downgrade();
        platform::dialogs::confirm_action(&sheet_window, title, message, action, move |yes| {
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
                platform::system::clear_website_data(profile.as_deref(), move || {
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
        platform::system::become_default_browser(move |_| {
            app.update(|cx| {
                let _ = view.update(cx, |this, cx| {
                    this.default_browser = platform::system::is_default_browser();
                    cx.notify();
                });
            });
        });
    }

    // MARK: Aspetto

    fn render_appearance(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let settings = cx.global::<Settings>().clone();
        let theme = settings.theme.clone();
        let custom = settings.custom_theme;
        let saved_match = settings.saved_themes.iter().any(|saved| saved.theme == custom);
        let card = |id: &'static str, label: &'static str, chosen: bool, preview: AnyElement, pick: fn(&mut Settings)| {
            choice_card(id, preview, label.into(), chosen, THEME_CARD.0, THEME_CARD.1)
                .on_click(move |_, _, cx| {
                    settings::update(cx, pick);
                    settings::apply_theme(cx);
                })
                .into_any_element()
        };
        let sample = |id: &str| theme_sample(id, CustomTheme::default());
        let mut cards: Vec<AnyElement> = vec![
            card("theme-dark", "Mezzanotte", theme == "dark", mini_window(sample("dark"), false, false), |settings| settings.theme = "dark".into()),
            card("theme-sky", "Cielo", theme == "sky", mini_window(sample("sky"), false, false), |settings| settings.theme = "sky".into()),
            card("theme-light", "Chiaro", theme == "light", mini_window(sample("light"), true, false), |settings| settings.theme = "light".into()),
            card(
                "theme-system",
                "Automatico",
                theme == "system",
                split_window(sample("dark"), sample("light"), THEME_CARD.0 - 6.),
                |settings| settings.theme = "system".into(),
            ),
            card(
                "theme-custom",
                "Il tuo",
                theme == "custom" && !saved_match,
                mini_window(theme_sample("custom", custom), custom.lightness >= 0.5, false),
                |settings| settings.theme = "custom".into(),
            ),
        ];
        for (index, saved) in settings.saved_themes.iter().enumerate() {
            let kept = saved.theme;
            let group = SharedString::from(format!("saved-theme-{index}"));
            cards.push(
                div()
                    .id(("saved-theme-wrap", index))
                    .relative()
                    .group(group.clone())
                    .child(
                        choice_card(
                            ("saved-theme", index),
                            mini_window(theme_sample("custom", kept), kept.lightness >= 0.5, false),
                            saved.name.clone().into(),
                            theme == "custom" && custom == kept,
                            THEME_CARD.0,
                            THEME_CARD.1,
                        )
                        .on_click(move |_, _, cx| {
                            settings::update(cx, move |settings| {
                                settings.custom_theme = kept;
                                settings.theme = "custom".into();
                            });
                            settings::apply_theme(cx);
                        }),
                    )
                    .child(
                        div()
                            .id(("forget-theme", index))
                            .absolute()
                            .top(px(-4.))
                            .left(px(-4.))
                            .size(px(20.))
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded_full()
                            .bg(hsla(0., 0., 0.12, 0.92))
                            .border_1()
                            .border_color(hsla(0., 0., 1., 0.25))
                            .opacity(0.)
                            .group_hover(group, |button| button.opacity(1.))
                            .cursor_pointer()
                            .on_click(move |_, _, cx| {
                                settings::update(cx, move |settings| {
                                    if index < settings.saved_themes.len() {
                                        settings.saved_themes.remove(index);
                                    }
                                });
                            })
                            .child(sized_icon("icons/x.svg", hsla(0., 0., 1., 0.9), 10.)),
                    )
                    .into_any_element(),
            );
        }
        let mut blocks = vec![section("Tema", None, div().flex().flex_wrap().gap(px(14.)).children(cards).into_any_element())];
        if theme == "custom" {
            blocks.push(section(
                "Il tuo tema",
                Some("Trascina i punti: fino a tre colori, dall'alto al basso della finestra."),
                panel(div().p(px(20.)).child(self.theme.clone()).into_any_element()),
            ));
        }
        let compact = settings.sidebar_compact;
        let sidebar_card = |id: &'static str, label: &'static str, icons_only: bool| {
            choice_card(id, mini_window(sample(if theme == "light" { "light" } else { "dark" }), theme == "light", icons_only), label.into(), compact == icons_only, SIDEBAR_CARD.0, SIDEBAR_CARD.1)
                .on_click(move |_, _, cx| {
                    // The choice for new windows, and for those open now.
                    settings::update(cx, move |settings| settings.sidebar_compact = icons_only);
                    for browser in crate::library::browsers(cx) {
                        let handle = browser.read(cx).window_handle();
                        let _ = handle.update(cx, |_, window, cx| {
                            browser.update(cx, |browser, cx| browser.set_compact(icons_only, window, cx));
                        });
                    }
                    cx.refresh_windows();
                })
                .into_any_element()
        };
        blocks.push(section(
            "Barra laterale",
            None,
            div()
                .flex()
                .gap(px(14.))
                .child(sidebar_card("sidebar-whole", "Con i nomi", false))
                .child(sidebar_card("sidebar-icons", "Solo icone", true))
                .into_any_element(),
        ));
        let mut window_rows = vec![
            row(
                "Vetro",
                Some("La scrivania traspare sfocata dalla barra laterale."),
                toggle(
                    "glass",
                    settings.glass,
                    cx.listener(|_, _, _, cx| {
                        settings::update(cx, |settings| settings.glass = !settings.glass);
                        settings::apply_theme(cx);
                    }),
                )
                .into_any_element(),
            ),
        ];
        // The video in the sidebar is the Mac's (`VIDEO_IN_SIDEBAR`).
        if platform::system::VIDEO_IN_SIDEBAR {
            window_rows.push(row(
                "Video nella barra laterale",
                Some("Lasciando la scheda di un video, continua in basso nella barra."),
                toggle(
                    "pip-in-sidebar",
                    settings.pip_in_sidebar,
                    cx.listener(|_, _, _, cx| {
                        settings::update(cx, |settings| settings.pip_in_sidebar = !settings.pip_in_sidebar);
                        crate::menus::refresh(cx);
                    }),
                )
                .into_any_element(),
            ));
        }
        blocks.push(section("Finestra", None, list_card(window_rows)));
        blocks
    }

    // MARK: Nuova scheda

    fn render_new_tab(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let settings = cx.global::<Settings>().clone();
        let sky = crate::sky::Sky::now(crate::clock::now());
        let kind = settings.new_tab_background.clone();
        let picture = settings.new_tab_image.clone().filter(|path| path.exists());
        let picture_card = |id: &'static str, label: &'static str, chosen: bool, image: Option<std::sync::Arc<gpui::RenderImage>>, set: &'static str| {
            let preview = match image {
                Some(image) => img(gpui::ImageSource::Render(image))
                    .size_full()
                    .object_fit(gpui::ObjectFit::Cover)
                    .rounded(px(PREVIEW_RADIUS))
                    .into_any_element(),
                None => mini_window(theme_sample(&settings.theme, settings.custom_theme), style::is_light(), false),
            };
            choice_card(id, preview, label.into(), chosen, BACKDROP_CARD.0, BACKDROP_CARD.1)
                .on_click(move |_, _, cx| crate::backdrop::set(set, cx))
                .into_any_element()
        };
        let mut backdrops: Vec<AnyElement> = vec![
            picture_card(
                "backdrop-sky",
                "Cielo in ASCII",
                kind == "sky",
                crate::thumbs::get(&format!("sky-woven-{sky:?}"), move || Some(sky.bytes(true).to_vec()), cx),
                "sky",
            ),
            picture_card(
                "backdrop-painting",
                "Cielo dipinto",
                kind == "painting",
                crate::thumbs::get(&format!("sky-painted-{sky:?}"), move || Some(sky.bytes(false).to_vec()), cx),
                "painting",
            ),
            picture_card("backdrop-none", "Nessuno", kind == "none", None, "none"),
        ];
        if let Some(path) = picture {
            let key = path.display().to_string();
            let image = crate::thumbs::get(&key, move || std::fs::read(path).ok(), cx);
            backdrops.push(picture_card("backdrop-image", "La mia immagine", kind == "image", image, "image"));
        }
        backdrops.push(
            choice_card(
                "backdrop-choose",
                div()
                    .size_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(PREVIEW_RADIUS))
                    .bg(style::veil(0.05))
                    .child(sized_icon("icons/image-plus.svg", style::muted(), 20.))
                    .into_any_element(),
                "Scegli un'immagine…".into(),
                false,
                BACKDROP_CARD.0,
                BACKDROP_CARD.1,
            )
            .on_click(|_, _, cx| crate::backdrop::choose_picture(cx))
            .into_any_element(),
        );

        let mut favorites: Vec<AnyElement> = cx
            .global::<Library>()
            .favorites
            .clone()
            .into_iter()
            .map(|favorite| {
                let id = favorite.id;
                div()
                    .px(px(18.))
                    .py(px(10.))
                    .flex()
                    .items_center()
                    .gap(px(12.))
                    .child(div().size(px(18.)).flex_none().child(site_icon(favorite.icon.clone().filter(|icon| icon.exists()).or_else(|| Favicons::for_page(cx, &favorite.url)), style::faint())))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .child(div().text_size(px(13.)).overflow_hidden().whitespace_nowrap().text_ellipsis().child(SharedString::from(favorite.label())))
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
                            .id(("edit-favorite", id as usize))
                            .size(px(26.))
                            .flex_none()
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded_full()
                            .cursor_pointer()
                            .hover(|button| button.bg(style::veil(0.10)))
                            .on_click(move |_, _, cx| edit_favorite_in_browser(id, cx))
                            .child(sized_icon("icons/pencil.svg", style::muted(), 12.)),
                    )
                    .child(
                        div()
                            .id(("forget-favorite", id as usize))
                            .size(px(26.))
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
        favorites.push(
            div()
                .px(px(18.))
                .py(px(12.))
                .flex()
                .items_center()
                .gap(px(8.))
                .child(field(&self.site_name, Some(140.)))
                .child(div().flex_1().min_w_0().child(field(&self.site_url, None)))
                .child(primary_button("add-favorite", "Aggiungi", cx.listener(|this, _, window, cx| this.add_site(window, cx))))
                .into_any_element(),
        );

        let sites = settings.new_tab_sites.clone();
        vec![
            section("Sfondo", None, div().flex().flex_wrap().gap(px(14.)).children(backdrops).into_any_element()),
            section(
                "Sotto la ricerca",
                None,
                list_card(vec![
                    row(
                        "Siti in evidenza",
                        None,
                        segmented(&[("visited", "Più visitati"), ("favorites", "Preferiti"), ("none", "Niente")], &sites, |id, cx| {
                            let id = id.to_string();
                            settings::update(cx, move |settings| settings.new_tab_sites = id);
                            cx.refresh_windows();
                        })
                        .into_any_element(),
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
                    ),
                ]),
            ),
            section("Preferiti", Some("Gli stessi della barra laterale."), list_card(favorites)),
        ]
    }

    // MARK: Generale

    fn render_general(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let settings = cx.global::<Settings>().clone();
        // The engines' logos: each site's own icon, fetched once.
        let engines: Vec<AnyElement> = SEARCH_ENGINES
            .iter()
            .map(|engine| {
                let home = url::Url::parse(engine.url)
                    .ok()
                    .and_then(|url| url.host_str().map(|host| format!("https://{host}/")))
                    .unwrap_or_default();
                let logo = Favicons::for_page(cx, &home);
                if logo.is_none() && !home.is_empty() {
                    Favicons::fetch(format!("{home}favicon.ico"), &home, cx);
                }
                let id = engine.id;
                let chosen = settings.search_engine == id;
                div()
                    .id(SharedString::from(format!("engine-{id}")))
                    .w(px(ENGINE_WIDTH))
                    .h(px(54.))
                    .px(px(14.))
                    .flex()
                    .items_center()
                    .gap(px(11.))
                    .rounded(px(14.))
                    .bg(style::card())
                    .border_2()
                    .border_color(if chosen { style::accent() } else { style::card_edge() })
                    .cursor_pointer()
                    .when(!chosen, |tile| tile.hover(|tile| tile.border_color(style::veil(0.22))))
                    .on_click(move |_, _, cx| settings::update(cx, move |settings| settings.search_engine = id.to_string()))
                    .child(match logo {
                        Some(logo) => img(logo).size(px(22.)).rounded(px(5.)).into_any_element(),
                        None => letter(engine.name, 22.),
                    })
                    .child(div().flex_1().text_size(px(13.5)).font_weight(gpui::FontWeight::MEDIUM).child(engine.name))
                    .when(chosen, |tile| tile.child(check_badge()))
                    .into_any_element()
            })
            .collect();

        let folder = platform::downloads_dir();
        let folder_name = folder.file_name().map(|name| name.to_string_lossy().to_string()).unwrap_or_else(|| folder.display().to_string());
        let custom_folder = settings.download_folder.is_some();
        let folder_control = div()
            .flex()
            .items_center()
            .gap(px(8.))
            .child(
                div()
                    .id("download-folder")
                    .h(px(30.))
                    .px(px(12.))
                    .flex()
                    .items_center()
                    .gap(px(7.))
                    .rounded_full()
                    .bg(style::veil(0.07))
                    .cursor_pointer()
                    .hover(|chip| chip.bg(style::veil(0.11)))
                    .on_click(move |_, _, _| crate::downloads::reveal(&folder))
                    .child(sized_icon("icons/folder.svg", style::accent(), 14.))
                    .child(div().text_size(px(12.5)).child(SharedString::from(folder_name))),
            )
            .child(button("download-choose", "Cambia…", true, false, cx.listener(|this, _, _, cx| this.choose_download_folder(cx))))
            .when(custom_folder, |control| {
                control.child(button("download-reset", "Download", true, false, |_, _, cx| {
                    settings::update(cx, |settings| settings.download_folder = None);
                }))
            });

        let apps: Vec<AnyElement> = [("Google Chrome", "chrome"), ("Microsoft Edge", "edge"), ("Arc", "arc")]
            .into_iter()
            .filter(|(name, _)| platform::files::installed_app(name).is_some())
            .map(|(name, which)| {
                let icon = app_icon(name, cx);
                div()
                    .w(px(APP_CARD))
                    .p(px(16.))
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap(px(10.))
                    .rounded(px(16.))
                    .bg(style::card())
                    .border_1()
                    .border_color(style::card_edge())
                    .child(match icon {
                        Some(icon) => img(icon).size(px(52.)).into_any_element(),
                        None => letter(name, 52.),
                    })
                    .child(div().text_size(px(13.)).font_weight(gpui::FontWeight::MEDIUM).child(name))
                    .child(button(SharedString::from(format!("import-{which}")), "Importa", true, false, cx.listener(move |this, _, _, cx| {
                        let said = match which {
                            "chrome" => crate::import::from_chrome(cx),
                            "edge" => crate::import::from_edge(cx),
                            _ => crate::import::from_arc(cx),
                        };
                        this.say(said, cx);
                    })))
                    .into_any_element()
            })
            .collect();
        let importing = if apps.is_empty() {
            quiet_card("Né Chrome, né Edge, né Arc sono installati.")
        } else {
            div().flex().gap(px(14.)).children(apps).into_any_element()
        };

        let is_app = platform::system::is_app();
        let sail_icon = app_icon("Sail", cx);
        let (title, line): (&str, &str) = if self.default_browser {
            ("Sail è il browser predefinito", "I link delle altre app si aprono qui.")
        } else if is_app {
            ("Sail non è il browser predefinito", "I link delle altre app si aprono altrove.")
        } else {
            ("Browser predefinito", "Si sceglie dall'app installata in Applicazioni.")
        };
        let default_card = panel(
            div()
                .p(px(18.))
                .flex()
                .items_center()
                .gap(px(16.))
                .child(match sail_icon {
                    Some(icon) => img(icon).size(px(54.)).into_any_element(),
                    None => letter("Sail", 54.),
                })
                .child(
                    div()
                        .flex_1()
                        .flex()
                        .flex_col()
                        .gap(px(3.))
                        .child(div().text_size(px(15.)).font_weight(gpui::FontWeight::SEMIBOLD).child(title))
                        .child(div().text_size(px(12.5)).text_color(style::muted()).child(line)),
                )
                .child(if self.default_browser {
                    div()
                        .size(px(30.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded_full()
                        .bg(hsla(145. / 360., 0.55, 0.45, 1.))
                        .child(sized_icon("icons/check.svg", gpui::white(), 16.))
                        .into_any_element()
                } else if is_app {
                    primary_button("default-browser", "Rendi predefinito", cx.listener(|this, _, _, cx| this.make_default_browser(cx))).into_any_element()
                } else {
                    div().into_any_element()
                })
                .into_any_element(),
        );

        vec![
            section("Motore di ricerca", None, div().flex().flex_wrap().gap(px(12.)).children(engines).into_any_element()),
            section(
                "Download",
                None,
                list_card(vec![
                    row("Salva in", None, folder_control.into_any_element()),
                    setting_toggle(
                        "Chiedi ogni volta dove salvare",
                        None,
                        "ask-download",
                        settings.ask_download_location,
                        |settings| settings.ask_download_location = !settings.ask_download_location,
                        cx,
                    ),
                ]),
            ),
            section("Importa da un altro browser", Some("La cronologia e i preferiti, in un clic."), importing),
            section("Browser predefinito", None, default_card),
        ]
    }

    // MARK: Schede e memoria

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
            section(
                "Schede ferme",
                None,
                list_card(vec![
                    row(
                        "Addormenta dopo",
                        Some("Una scheda che dorme libera la memoria e si ricarica quando ci torni. Con «Mai» restano tutte sveglie, preferiti compresi."),
                        dropdown("sleep", sleep_label(settings.sleep_after_minutes), sleep, cx).into_any_element(),
                    ),
                    row(
                        "Sveglie al massimo",
                        Some("Le altre dormono dopo 30 secondi; i preferiti dopo 5 minuti, gli altri spazi dopo 2. Con «Mai» non conta."),
                        dropdown("awake", awake_label(settings.max_awake_tabs), awake, cx).into_any_element(),
                    ),
                    row(
                        "Archivia dopo",
                        Some("Escono dalla barra; la barra dei comandi le ritrova."),
                        dropdown("archive", archive_label(settings.archive_after_hours), archive, cx).into_any_element(),
                    ),
                ]),
            ),
            section(
                "Memoria",
                None,
                list_card(vec![setting_toggle(
                    "Registro della memoria",
                    Some("Ogni 15 minuti, nella cartella memory dei dati."),
                    "memory-log",
                    settings.memory_log,
                    |settings| settings.memory_log = !settings.memory_log,
                    cx,
                )]),
            ),
        ]
    }

    // MARK: Password

    /// The passwords: whether Sail offers to keep them, the ones kept (behind
    /// Touch ID or the Mac's password, as Chrome and Safari), and the sites
    /// where it never asks.
    fn render_passwords(&mut self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let settings = cx.global::<Settings>().clone();
        let open = passwords::is_open(cx);
        // When they close again, the page goes back to the lock.
        if let Some(until) = passwords::closes_at(cx)
            && self.password_watch != Some(until)
        {
            self.password_watch = Some(until);
            cx.spawn(async move |this, cx| {
                cx.background_executor().timer(until.saturating_duration_since(std::time::Instant::now())).await;
                let _ = this.update(cx, |this, cx| {
                    this.password_shown = None;
                    this.password_forgetting = None;
                    cx.notify();
                });
            })
            .detach();
        }
        if !open {
            self.password_shown = None;
            self.password_forgetting = None;
        }
        let kept = passwords::all();
        let view = cx.entity().downgrade();

        let saving = group(
            "Salvataggio",
            vec![setting_toggle(
                "Offri di salvare le password",
                Some("Solo sui siti https, mai nelle finestre private."),
                "save-passwords",
                settings.save_passwords,
                |settings| settings.save_passwords = !settings.save_passwords,
                cx,
            )],
        );

        let list = if kept.is_empty() {
            quiet_card("Nessuna password salvata. Quando entri in un sito, Sail ti chiede se tenerla.")
        } else if !open {
            let count = kept.len();
            panel(
                div()
                    .px(px(24.))
                    .py(px(28.))
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap(px(10.))
                    .child(
                        div()
                            .size(px(52.))
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded_full()
                            .bg(style::accent().opacity(0.16))
                            .child(sized_icon("icons/lock.svg", style::accent(), 22.)),
                    )
                    .child(div().text_size(px(15.)).font_weight(gpui::FontWeight::SEMIBOLD).child("Le password sono protette"))
                    .child(
                        div()
                            .text_size(px(12.5))
                            .text_color(style::faint_text())
                            .child(SharedString::from(format!(
                                "{} · per vederle serve Touch ID o la password del Mac",
                                if count == 1 { "1 salvata".to_string() } else { format!("{count} salvate") }
                            ))),
                    )
                    .child(div().mt(px(6.)).child(primary_button("passwords-open", "Mostra le password", |_, _, cx| {
                        passwords::open(cx, |_| {});
                    })))
                    .into_any_element(),
            )
        } else {
            let mut rows: Vec<AnyElement> = vec![
                div()
                    .px(px(18.))
                    .py(px(10.))
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .child(sized_icon("icons/lock-open.svg", style::accent(), 15.))
                    .child(div().flex_1().text_size(px(12.5)).text_color(style::faint_text()).child("Aperte: si richiudono da sole dopo 5 minuti."))
                    .child(button("passwords-close", "Blocca", true, false, |_, _, cx| passwords::close(cx)))
                    .into_any_element(),
            ];
            rows.extend(kept.iter().enumerate().map(|(index, (site, user))| {
                let shown = self
                    .password_shown
                    .as_ref()
                    .filter(|(shown_site, shown_user, _)| shown_site == site && shown_user == user)
                    .map(|(_, _, password)| password.clone());
                let forgetting = self.password_forgetting.as_ref().is_some_and(|(at_site, at_user)| at_site == site && at_user == user);
                let (reveal, copy, forget) = ((site.clone(), user.clone()), (site.clone(), user.clone()), (site.clone(), user.clone()));
                let (reveal_view, copy_view) = (view.clone(), view.clone());
                div()
                    .px(px(18.))
                    .py(px(10.))
                    .flex()
                    .items_center()
                    .gap(px(12.))
                    .child(
                        div()
                            .size(px(32.))
                            .flex_none()
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded(px(9.))
                            .bg(style::veil(0.06))
                            .child(site_icon(Favicons::for_page(cx, &format!("https://{site}/")), style::muted())),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .gap(px(2.))
                            .child(div().overflow_hidden().whitespace_nowrap().text_ellipsis().text_size(px(13.5)).child(SharedString::from(site.clone())))
                            .child(
                                div()
                                    .overflow_hidden()
                                    .whitespace_nowrap()
                                    .text_ellipsis()
                                    .text_size(px(12.))
                                    .text_color(style::faint_text())
                                    .child(SharedString::from(if user.is_empty() { "senza nome utente".to_string() } else { user.clone() })),
                            ),
                    )
                    .child(
                        div()
                            .w(px(150.))
                            .flex_none()
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .text_ellipsis()
                            .text_size(px(12.5))
                            .when(shown.is_some(), |text| text.font_family("Menlo"))
                            .text_color(if shown.is_some() { style::text() } else { style::faint_text() })
                            .child(SharedString::from(shown.clone().unwrap_or_else(|| "••••••••••".into()))),
                    )
                    .child(
                        round_button(("password-eye", index), if shown.is_some() { "icons/eye-off.svg" } else { "icons/eye.svg" }).on_click(move |_, _, cx| {
                            let (site, user) = reveal.clone();
                            let view = reveal_view.clone();
                            passwords::open(cx, move |cx| {
                                let _ = view.update(cx, |this, cx| {
                                    let same = this.password_shown.as_ref().is_some_and(|(at_site, at_user, _)| *at_site == site && *at_user == user);
                                    this.password_shown = if same { None } else { passwords::password(&site, &user).map(|password| (site, user, password)) };
                                    cx.notify();
                                });
                            });
                        }),
                    )
                    .child(round_button(("password-copy", index), "icons/copy.svg").on_click(move |_, _, cx| {
                        let (site, user) = copy.clone();
                        let view = copy_view.clone();
                        passwords::open(cx, move |cx| {
                            if let Some(password) = passwords::password(&site, &user) {
                                cx.write_to_clipboard(gpui::ClipboardItem::new_string(password));
                                let _ = view.update(cx, |this, cx| this.say("Password copiata.", cx));
                            }
                        });
                    }))
                    .child(
                        div()
                            .id(("password-forget", index))
                            .h(px(28.))
                            .min_w(px(28.))
                            .px(px(if forgetting { 10. } else { 0. }))
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded_full()
                            .cursor_pointer()
                            .when(forgetting, |button| button.bg(style::danger().opacity(0.18)).text_size(px(11.5)).text_color(style::danger()).child("Elimina"))
                            .when(!forgetting, |button| button.hover(|button| button.bg(style::veil(0.10))).child(sized_icon("icons/trash.svg", style::muted(), 13.)))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                // A second press forgets it.
                                let (site, user) = forget.clone();
                                if this.password_forgetting.as_ref() == Some(&(site.clone(), user.clone())) {
                                    passwords::forget(&site, &user);
                                    this.password_forgetting = None;
                                    this.password_shown = None;
                                    this.say("Password eliminata.", cx);
                                } else {
                                    this.password_forgetting = Some((site, user));
                                }
                                cx.notify();
                            })),
                    )
                    .into_any_element()
            }));
            list_card(rows)
        };

        let never: Vec<AnyElement> = settings
            .never_save_passwords
            .iter()
            .map(|site| {
                let removed = site.clone();
                site_row(
                    site,
                    Vec::new(),
                    button(
                        SharedString::from(format!("never-{site}")),
                        "Togli",
                        true,
                        false,
                        cx.listener(move |_, _, _, cx| {
                            let removed = removed.clone();
                            settings::update(cx, move |settings| settings.never_save_passwords.retain(|site| *site != removed));
                        }),
                    )
                    .into_any_element(),
                )
            })
            .collect();

        vec![
            saving,
            section("Le tue password", Some(platform::system::PASSWORDS_PLACE), list),
            group("Mai salvate", vec![list_row("Siti dove Sail non chiede", "«Mai per questo sito» li mette qui.", never, "Nessun sito")]),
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
                    ),
                ],
            ),
        ]
    }

    // MARK: Estensioni

    fn render_extensions(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        if !platform::extensions::supported() {
            return vec![quiet_card("Le estensioni di WebKit arrivano con macOS 15.4: con questa versione non ci sono.")];
        }
        let state = cx.global::<Extensions>();
        let loaded = state.loaded.clone();
        let failed = state.failed.clone();
        let hidden_buttons = cx.global::<Settings>().hidden_extension_buttons.clone();
        let store = panel(
            div()
                .p(px(18.))
                .flex()
                .items_center()
                .gap(px(16.))
                .child(
                    div()
                        .size(px(48.))
                        .flex_none()
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded(px(14.))
                        .bg(Section::Extensions.tint())
                        .child(sized_icon("icons/puzzle.svg", gpui::white(), 24.)),
                )
                .child(
                    div()
                        .flex_1()
                        .flex()
                        .flex_col()
                        .gap(px(3.))
                        .child(div().text_size(px(15.)).font_weight(gpui::FontWeight::SEMIBOLD).child("Dal Chrome Web Store"))
                        .child(
                            div()
                                .text_size(px(12.5))
                                .text_color(style::muted())
                                .child("Sul sito il pulsante dell'estensione diventa «Aggiungi a Sail»."),
                        ),
                )
                .child(primary_button("open-store", "Apri il Web Store", |_, _, cx| {
                    crate::library::open_addresses(vec!["https://chromewebstore.google.com/category/extensions".into()], cx);
                }))
                .into_any_element(),
        );
        let mut rows: Vec<AnyElement> = extensions::listed(cx)
            .into_iter()
            .map(|listed| {
                let found = loaded.iter().find(|extension| extension.id == listed.id);
                let version = found.map(|extension| extension.version.clone()).unwrap_or_default();
                let has_options = found.is_some_and(|extension| extension.has_options);
                let on = listed.on;
                let id = listed.id.clone();
                let menu_id = listed.id.clone();
                let shown = !hidden_buttons.contains(&listed.id);
                let everywhere = platform::extensions::has_all_sites(&listed.id);
                let warning = extensions::warning(&listed.id);
                let usable = sail_core::extensions::incompatible(&listed.id).is_none();
                div()
                    .px(px(18.))
                    .py(px(12.))
                    .flex()
                    .items_center()
                    .gap(px(12.))
                    .child(match &listed.icon {
                        Some(path) => img(path.clone()).size(px(30.)).rounded(px(7.)).into_any_element(),
                        None => div()
                            .size(px(30.))
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded(px(7.))
                            .bg(style::veil(0.08))
                            .child(sized_icon("icons/puzzle.svg", style::muted(), 15.))
                            .into_any_element(),
                    })
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .child(div().text_size(px(13.5)).overflow_hidden().whitespace_nowrap().text_ellipsis().child(SharedString::from(listed.name.clone())))
                            .when(!version.is_empty() && warning.is_none(), |words| {
                                words.child(div().text_size(px(11.)).text_color(style::faint_text()).child(SharedString::from(format!("Versione {version}"))))
                            })
                            .when_some(warning, |words, warning| {
                                words.child(
                                    div()
                                        .pt(px(3.))
                                        .min_w_0()
                                        .flex()
                                        .items_start()
                                        .gap(px(5.))
                                        .child(div().pt(px(1.)).flex_none().child(sized_icon("icons/triangle-alert.svg", style::danger(), 12.)))
                                        .child(div().flex_1().min_w_0().text_size(px(11.5)).text_color(style::danger()).child(SharedString::from(warning))),
                                )
                            }),
                    )
                    .child(
                        div()
                            .id(SharedString::from(format!("ext-more-{}", listed.id)))
                            .size(px(28.))
                            .flex_none()
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded_full()
                            .cursor_pointer()
                            .hover(|button| button.bg(style::veil(0.10)))
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                                    let mut menu = NativeMenu::new();
                                    if has_options && usable {
                                        menu = menu.menu("Opzioni", Box::new(SettingChoice(format!("ext-options:{menu_id}"))));
                                    }
                                    menu = menu
                                        .menu_with_check("Pulsante nella barra", shown, Box::new(SettingChoice(format!("ext-button:{menu_id}"))))
                                        .menu_with_check("Su tutti i siti", everywhere, Box::new(SettingChoice(format!("ext-sites:{menu_id}"))))
                                        .separator()
                                        .menu("Rimuovi…", Box::new(SettingChoice(format!("ext-remove:{menu_id}"))));
                                    window.focus(&this.focus, cx);
                                    menu.show(event.position, window, cx);
                                }),
                            )
                            .child(sized_icon("icons/ellipsis.svg", style::muted(), 15.)),
                    )
                    .child(if usable {
                        toggle_owned(SharedString::from(format!("ext-on-{id}")), on, move |_, _, cx| {
                            extensions::set_enabled(&id, !on, cx);
                            cx.refresh_windows();
                        })
                        .into_any_element()
                    } else {
                        // One that cannot work: no switch, only the way out.
                        let name = listed.name.clone();
                        button(SharedString::from(format!("remove-unusable-{id}")), "Rimuovi", true, true, cx.listener(move |this, _, window, cx| {
                            this.remove_extension(id.clone(), name.clone(), window, cx)
                        }))
                        .into_any_element()
                    })
                    .into_any_element()
            })
            .collect();
        rows.extend(failed.into_iter().map(|(id, reason)| {
            let removed = id.clone();
            div()
                .px(px(18.))
                .py(px(12.))
                .flex()
                .items_center()
                .gap(px(12.))
                .child(sized_icon("icons/triangle-alert.svg", style::danger(), 18.))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .child(div().text_size(px(13.5)).child(SharedString::from(id.clone())))
                        .child(div().text_size(px(11.)).text_color(style::faint_text()).child(SharedString::from(format!("Non caricata: {reason}")))),
                )
                .child(button(SharedString::from(format!("remove-failed-{id}")), "Rimuovi", true, true, cx.listener(move |this, _, window, cx| {
                    this.remove_extension(removed.clone(), removed.clone(), window, cx)
                })))
                .into_any_element()
        }));
        let installed = if rows.is_empty() { quiet_card("Nessuna estensione, per ora.") } else { list_card(rows) };
        vec![
            store,
            section("Installate", None, installed),
            div()
                .flex()
                .child(button("reveal-extensions", "Cartella delle estensioni", true, false, |_, _, _| {
                    platform::files::open(&extensions::folder());
                }))
                .into_any_element(),
        ]
    }

    // MARK: Informazioni

    // MARK: Claude

    fn render_claude(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let on = crate::claude::is_on(cx);
        let link = cx.global::<crate::claude::ClaudeLink>();
        let door = link.problem.clone();
        let mut blocks = vec![list_card(vec![row(
            "Collega Sail a Claude",
            door.as_deref(),
            toggle("claude-on", on, |_, _, cx| settings::update(cx, |settings| settings.claude = !settings.claude))
                .into_any_element(),
        )])];
        if !on {
            return blocks;
        }
        let status = link.claude_code.clone();
        let (said, problem) = match (&status.problem, link.following) {
            (_, true) => ("Collegamento in corso…".to_string(), false),
            (Some(problem), false) => (problem.clone(), true),
            (None, false) if status.registered && status.line => ("Pronto: le sessioni nuove usano Sail".to_string(), false),
            (None, false) => ("Non collegato".to_string(), true),
        };
        let chat = cx.global::<Settings>().claude_chat;
        // The app reads its servers when it opens.
        let chat_said = (chat && status.chat).then(|| "Pronto dopo aver riaperto l'app Claude (⌘Q)".to_string());
        let sessions = crate::claude::sessions(cx);
        let stopped = crate::claude::stopped(cx);
        let connected = match (stopped, sessions.is_empty()) {
            (true, _) => "Fermato da te".to_string(),
            (false, true) => "Nessuna in questo momento".to_string(),
            (false, false) => sessions.join(", "),
        };
        let lit = if sessions.is_empty() { style::veil(0.18) } else { hsla(152. / 360., 0.7, 0.42, 1.) };
        blocks.push(group(
            "Collegamento",
            vec![
                row(
                    "Claude Code",
                    Some(&said),
                    if problem {
                        button("claude-retry", "Riprova", true, false, |_, _, cx| crate::claude::retry(cx)).into_any_element()
                    } else {
                        div().into_any_element()
                    },
                ),
                row(
                    "Sessioni collegate",
                    Some(&connected),
                    if stopped {
                        button("claude-resume", "Riprendi", true, false, |_, _, cx| crate::claude::resume(cx)).into_any_element()
                    } else {
                        div().size(px(8.)).rounded_full().bg(lit).into_any_element()
                    },
                ),
                row(
                    "Anche nella chat dell'app Claude",
                    chat_said.as_deref(),
                    toggle("claude-chat", chat, |_, _, cx| settings::update(cx, |settings| settings.claude_chat = !settings.claude_chat))
                        .into_any_element(),
                ),
                row(
                    "Spazio Claude",
                    None,
                    button("claude-space", "Apri", true, false, |_, _, cx| show_claude_space(cx)).into_any_element(),
                ),
            ],
        ));
        blocks
    }

    fn render_about(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let folder = paths::data_dir();
        let shown: SharedString = folder.to_string_lossy().replace(&std::env::var("HOME").unwrap_or_default(), "~").into();
        let icon = app_icon("Sail", cx);
        vec![
            div()
                .pt(px(10.))
                .pb(px(6.))
                .flex()
                .flex_col()
                .items_center()
                .gap(px(8.))
                .child(match icon {
                    Some(icon) => img(icon).size(px(96.)).into_any_element(),
                    None => letter("Sail", 96.),
                })
                .child(div().text_size(px(28.)).font_weight(gpui::FontWeight::BOLD).child("Sail"))
                .child(div().text_size(px(13.)).text_color(style::muted()).child(format!("Versione {}", env!("CARGO_PKG_VERSION"))))
                .child(
                    div()
                        .text_size(px(12.5))
                        .text_color(style::faint_text())
                        .child(platform::system::ABOUT),
                )
                .into_any_element(),
            list_card(vec![row(
                "Cartella dei dati",
                Some(&*shown),
                button("reveal-data", platform::system::SHOW_IN_FILES, true, false, |_, _, _| {
                    platform::files::open(&paths::data_dir());
                })
                .into_any_element(),
            )]),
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
                .h(px(36.))
                .px(px(8.))
                .flex()
                .items_center()
                .gap(px(10.))
                .rounded(px(11.))
                .text_size(px(13.))
                .cursor_pointer()
                .when(current, |item| item.bg(style::card()).shadow_sm().text_color(style::text()).font_weight(gpui::FontWeight::MEDIUM))
                .when(!current, |item| item.text_color(style::muted()).hover(|item| item.bg(style::veil(0.05))))
                .on_click(cx.listener(move |this, _, _, cx| this.show(candidate, cx)))
                .child(
                    div()
                        .size(px(24.))
                        .flex_none()
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded(px(7.))
                        .bg(candidate.tint())
                        .child(sized_icon(candidate.icon(), gpui::white(), 14.)),
                )
                .child(candidate.label())
        });
        let content = match section {
            Section::Appearance => self.render_appearance(cx),
            Section::NewTab => self.render_new_tab(cx),
            Section::General => self.render_general(cx),
            Section::Tabs => self.render_tabs(cx),
            Section::Privacy => self.render_privacy(cx),
            Section::Passwords => self.render_passwords(cx),
            Section::Extensions => self.render_extensions(cx),
            Section::Claude => self.render_claude(cx),
            Section::About => self.render_about(cx),
        };
        let line = section.line();

        div()
            .id("settings")
            .track_focus(&self.focus)
            .on_action(cx.listener(Self::on_choice))
            .size_full()
            .flex()
            .flex_row()
            .bg(linear_gradient(180., linear_color_stop(top, 0.), linear_color_stop(bottom, 1.)))
            .text_color(style::text())
            // The pages, on a floating column of glass.
            .child(
                div().w(px(236.)).h_full().flex_none().p(px(10.)).child(
                    div()
                        .size_full()
                        .pt(px(style::TOP_ROW + 16.))
                        .px(px(10.))
                        .flex()
                        .flex_col()
                        .gap(px(3.))
                        .rounded(px(20.))
                        .bg(style::veil(0.045))
                        .border_1()
                        .border_color(style::veil(0.07))
                        .children(nav),
                ),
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
                            .max_w(px(CONTENT))
                            .mx_auto()
                            .pt(px(style::TOP_ROW + 14.))
                            .px(px(34.))
                            .pb(px(40.))
                            .flex()
                            .flex_col()
                            .gap(px(28.))
                            .when(section != Section::About, |page| {
                                page.child(
                                    div()
                                        .flex()
                                        .flex_col()
                                        .gap(px(4.))
                                        .child(div().text_size(px(28.)).font_weight(gpui::FontWeight::BOLD).child(section.label()))
                                        .child(div().text_size(px(13.5)).text_color(style::muted()).child(line)),
                                )
                            })
                            .children(self.notice.clone().map(|notice| {
                                div()
                                    .px(px(16.))
                                    .py(px(10.))
                                    .flex()
                                    .items_center()
                                    .gap(px(8.))
                                    .rounded(px(12.))
                                    .bg(style::accent().opacity(0.14))
                                    .text_size(px(12.5))
                                    .child(sized_icon("icons/info.svg", style::accent(), 14.))
                                    .child(notice)
                            }))
                            .children(content),
                    ),
            )
    }
}

// MARK: Pieces

/// The page's column, at most this wide.
const CONTENT: f32 = 680.;
/// The cards to choose from: a theme, the sidebar, a backdrop (width and
/// the picture's height); an engine; a browser to import from.
const THEME_CARD: (f32, f32) = (106., 68.);
const SIDEBAR_CARD: (f32, f32) = (176., 104.);
const BACKDROP_CARD: (f32, f32) = (140., 82.);
const ENGINE_WIDTH: f32 = 194.;
const APP_CARD: f32 = 150.;

/// A block of a page: its title, a line under it if needed, what it holds.
fn section(title: &'static str, note: Option<&'static str>, content: AnyElement) -> AnyElement {
    div()
        .flex()
        .flex_col()
        .gap(px(12.))
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(2.))
                .child(div().text_size(px(15.)).font_weight(gpui::FontWeight::SEMIBOLD).child(title))
                .children(note.map(|note| div().text_size(px(12.)).text_color(style::faint_text()).child(note))),
        )
        .child(content)
        .into_any_element()
}

/// Claude's space, in the window that has it or in the one in front.
fn show_claude_space(cx: &mut App) {
    let Some(browser) = crate::claude::space_window(cx).or_else(|| crate::library::front_browser(cx)) else { return };
    let handle = browser.read(cx).window_handle();
    let _ = handle.update(cx, |_, window, cx| {
        window.activate_window();
        browser.update(cx, |browser, cx| browser.show_claude_space(window, cx));
    });
}

/// A favorite's window, opened over the browser in front.
fn edit_favorite_in_browser(id: crate::library::FavoriteId, cx: &mut App) {
    let Some(browser) = crate::library::front_browser(cx) else { return };
    let handle = browser.read(cx).window_handle();
    let _ = handle.update(cx, |_, window, cx| {
        window.activate_window();
        browser.update(cx, |browser, cx| browser.edit_favorite(id, window, cx));
    });
}

/// A raised card.
fn panel(content: AnyElement) -> AnyElement {
    div()
        .rounded(px(16.))
        .bg(style::card())
        .border_1()
        .border_color(style::card_edge())
        .shadow_sm()
        .child(content)
        .into_any_element()
}

/// Rows on a card, a thread between them.
fn list_card(rows: Vec<AnyElement>) -> AnyElement {
    panel(
        div()
            .flex()
            .flex_col()
            .children(rows.into_iter().enumerate().map(|(index, row)| {
                div().when(index > 0, |row| row.border_t_1().border_color(style::veil(0.06))).child(row)
            }))
            .into_any_element(),
    )
}

/// A titled list of rows, as the privacy's.
fn group(title: &'static str, rows: Vec<AnyElement>) -> AnyElement {
    section(title, None, list_card(rows))
}

/// A few words on a card, where there is nothing else to show.
fn quiet_card(words: &'static str) -> AnyElement {
    panel(div().px(px(18.)).py(px(16.)).text_size(px(12.5)).text_color(style::faint_text()).child(words).into_any_element())
}

/// A setting: its name, a short word on it if needed, and its control.
fn row(label: &'static str, detail: Option<&str>, control: AnyElement) -> AnyElement {
    div()
        .px(px(18.))
        .py(px(12.))
        .min_h(px(52.))
        .flex()
        .items_center()
        .gap(px(16.))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .gap(px(2.))
                .child(div().text_size(px(13.5)).child(label))
                .children(detail.map(|detail| div().text_size(px(11.5)).text_color(style::faint_text()).child(SharedString::from(detail.to_string())))),
        )
        .child(div().flex_none().child(control))
        .into_any_element()
}

/// A setting that is a list: its rows, or a word when it is empty.
fn list_row(label: &'static str, detail: &'static str, items: Vec<AnyElement>, empty: &'static str) -> AnyElement {
    let is_empty = items.is_empty();
    div()
        .px(px(18.))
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
        .px(px(12.))
        .py(px(9.))
        .flex()
        .items_center()
        .gap(px(10.))
        .rounded(px(10.))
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
                .children((!tags.is_empty()).then(|| div().text_size(px(11.)).text_color(style::faint_text()).child(SharedString::from(tags.join(" · "))))),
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
    row(label, detail, toggle(id, on, cx.listener(move |_, _, _, cx| settings::update(cx, flip))).into_any_element())
}

/// How round the pictures inside a choice are: GPUI clips only to
/// rectangles, so each picture rounds its own corners, one point less
/// than its frame.
const PREVIEW_RADIUS: f32 = 9.;

/// A choice shown by its picture: a ring of the accent and a tick when it
/// is the chosen one.
fn choice_card(
    id: impl Into<gpui::ElementId>,
    preview: AnyElement,
    label: SharedString,
    chosen: bool,
    width: f32,
    height: f32,
) -> gpui::Stateful<gpui::Div> {
    div()
        .id(id)
        .w(px(width))
        .flex()
        .flex_col()
        .gap(px(8.))
        .cursor_pointer()
        .child(
            div()
                .relative()
                .h(px(height + 6.))
                .p(px(3.))
                .rounded(px(14.))
                .border_2()
                .border_color(if chosen { style::accent() } else { gpui::transparent_black() })
                .child(
                    div()
                        .size_full()
                        .rounded(px(10.))
                        .overflow_hidden()
                        .border_1()
                        .border_color(style::veil(0.10))
                        .child(preview),
                )
                .when(chosen, |picture| picture.child(div().absolute().top(px(8.)).right(px(8.)).child(check_badge()))),
        )
        .child(
            div()
                .text_size(px(12.5))
                .text_center()
                .overflow_hidden()
                .whitespace_nowrap()
                .text_ellipsis()
                .when(chosen, |words| words.text_color(style::text()).font_weight(gpui::FontWeight::MEDIUM))
                .when(!chosen, |words| words.text_color(style::muted()))
                .child(label),
        )
}

/// A small round tick of the accent.
fn check_badge() -> AnyElement {
    div()
        .size(px(18.))
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .rounded_full()
        .bg(style::accent())
        .shadow_sm()
        .child(sized_icon("icons/check.svg", gpui::white(), 11.))
        .into_any_element()
}

/// A little window in a theme's colors: the sidebar (with names, or only
/// icons) and a page beside it.
fn mini_window((top, bottom): (Hsla, Hsla), light: bool, icons_only: bool) -> AnyElement {
    let ink = if light { hsla(220. / 360., 0.25, 0.25, 0.35) } else { hsla(0., 0., 1., 0.42) };
    let page_ink = hsla(220. / 360., 0.15, 0.55, 0.45);
    div()
        .size_full()
        .p(px(5.))
        .flex()
        .gap(px(5.))
        .rounded(px(PREVIEW_RADIUS))
        .bg(linear_gradient(180., linear_color_stop(top, 0.), linear_color_stop(bottom, 1.)))
        .child(
            div()
                .w(relative(if icons_only { 0.10 } else { 0.27 }))
                .h_full()
                .pt(px(10.))
                .flex()
                .flex_col()
                .gap(px(4.))
                .items_center()
                .children((0..5).map(|index| {
                    if icons_only {
                        div().size(px(5.)).rounded_full().bg(ink)
                    } else {
                        div().w(relative(if index == 0 { 1. } else { 0.85 })).h(px(3.)).rounded_full().bg(ink)
                    }
                })),
        )
        .child(
            div()
                .flex_1()
                .h_full()
                .rounded(px(5.))
                .bg(hsla(0., 0., 0.98, 0.96))
                .p(px(6.))
                .flex()
                .flex_col()
                .gap(px(4.))
                .child(div().w(relative(0.5)).h(px(4.)).rounded_full().bg(page_ink))
                .child(div().w(relative(0.8)).h(px(3.)).rounded_full().bg(page_ink.opacity(0.6)))
                .child(div().w(relative(0.65)).h(px(3.)).rounded_full().bg(page_ink.opacity(0.6))),
        )
        .into_any_element()
}

/// Half a dark little window, half a light one: as the Mac decides.
fn split_window(dark: (Hsla, Hsla), light: (Hsla, Hsla), width: f32) -> AnyElement {
    div()
        .relative()
        .size_full()
        .child(mini_window(dark, false, false))
        .child(
            div()
                .absolute()
                .top_0()
                .bottom_0()
                .right_0()
                .w(px(width / 2.))
                .overflow_hidden()
                .child(div().absolute().top_0().right_0().w(px(width)).h_full().child(mini_window(light, true, false))),
        )
        .into_any_element()
}

/// A name's first letter on a tile, where no picture is to be had.
fn letter(name: &str, size: f32) -> AnyElement {
    div()
        .size(px(size))
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(size * 0.24))
        .bg(style::accent().opacity(0.85))
        .text_size(px(size * 0.5))
        .font_weight(gpui::FontWeight::BOLD)
        .text_color(gpui::white())
        .child(SharedString::from(name.chars().next().unwrap_or('?').to_string()))
        .into_any_element()
}

/// A few choices side by side, the chosen one raised.
fn segmented(
    choices: &[(&'static str, &'static str)],
    chosen: &str,
    choose: impl Fn(&str, &mut App) + Clone + 'static,
) -> impl IntoElement {
    div()
        .h(px(32.))
        .p(px(3.))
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
                .px(px(13.))
                .flex()
                .items_center()
                .rounded_full()
                .cursor_pointer()
                .text_size(px(12.5))
                .when(on, |segment| segment.bg(style::accent()).shadow_sm().text_color(gpui::white()).font_weight(gpui::FontWeight::MEDIUM))
                .when(!on, |segment| segment.text_color(style::muted()).hover(|segment| segment.text_color(style::text())))
                .on_click(move |_, _, cx| choose(id, cx))
                .child(*label)
        }))
}

/// The value chosen, a click away from a menu of the others.
fn dropdown(id: &'static str, value: String, choices: Vec<(String, String, bool)>, cx: &mut Context<SettingsView>) -> impl IntoElement {
    div()
        .id(id)
        .h(px(30.))
        .pl(px(13.))
        .pr(px(9.))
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

/// A field of the window: so wide, or what is left.
fn field(input: &Entity<InputState>, width: Option<f32>) -> impl IntoElement {
    div()
        .when_some(width, |field, width| field.w(px(width)))
        .when(width.is_none(), |field| field.w_full())
        .h(px(34.))
        .px(px(12.))
        .flex()
        .items_center()
        .rounded(px(10.))
        .bg(style::veil(0.07))
        .border_1()
        .border_color(style::veil(0.06))
        .text_size(px(13.))
        .child(Input::new(input).appearance(false).cleanable(false))
}

fn toggle_owned(id: SharedString, on: bool, on_click: impl Fn(&gpui::ClickEvent, &mut Window, &mut App) + 'static) -> impl IntoElement {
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

fn toggle(id: &'static str, on: bool, on_click: impl Fn(&gpui::ClickEvent, &mut Window, &mut App) + 'static) -> impl IntoElement {
    toggle_owned(SharedString::from(id), on, on_click)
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
        .h(px(30.))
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

/// A round button with an icon, for a row's small actions.
fn round_button(id: impl Into<gpui::ElementId>, icon: &'static str) -> gpui::Stateful<gpui::Div> {
    div()
        .id(id)
        .size(px(28.))
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .rounded_full()
        .cursor_pointer()
        .hover(|button| button.bg(style::veil(0.10)))
        .child(sized_icon(icon, style::muted(), 13.))
}

/// The button that does the page's main thing, in the accent.
fn primary_button(id: &'static str, label: &'static str, on_click: impl Fn(&gpui::ClickEvent, &mut Window, &mut App) + 'static) -> impl IntoElement {
    div()
        .id(id)
        .flex_none()
        .h(px(32.))
        .px(px(16.))
        .flex()
        .items_center()
        .rounded_full()
        .bg(style::accent())
        .text_size(px(12.5))
        .font_weight(gpui::FontWeight::SEMIBOLD)
        .text_color(gpui::white())
        .cursor_pointer()
        .hover(|button| button.opacity(0.9))
        .on_click(on_click)
        .child(label)
}

thread_local! {
    /// The apps whose icon is being made, or failed.
    static APP_ICONS_TRIED: RefCell<HashSet<String>> = RefCell::new(HashSet::new());
}

/// An installed app's icon (`Google Chrome`, `Arc`, `Sail`) as a small PNG
/// in Sail's data, made once in the background; none while it is made.
fn app_icon(app: &str, cx: &mut App) -> Option<PathBuf> {
    let name: String = app.chars().filter(|c| c.is_ascii_alphanumeric()).collect();
    let out = paths::data_subdir("app-icons").join(format!("{name}.png"));
    if out.exists() {
        return Some(out);
    }
    let app = platform::files::installed_app(app)?;
    if !APP_ICONS_TRIED.with_borrow_mut(|tried| tried.insert(name)) {
        return None;
    }
    let work = cx.background_executor().spawn({
        let out = out.clone();
        async move { platform::images::app_icon(&app, &out) }
    });
    cx.spawn(async move |cx| {
        if work.await {
            cx.update(|cx| cx.refresh_windows());
        }
    })
    .detach();
    None
}

