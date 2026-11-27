//! The settings window (⌘,): a window of its own, as on every Mac app, in
//! Sail's colors. Every change is written at once and the browser windows
//! follow it.

use gpui::{
    AnyElement, AnyWindowHandle, App, AppContext, Bounds, Context, Global, InteractiveElement,
    IntoElement, ParentElement, Render, SharedString, StatefulInteractiveElement, Styled,
    Subscription, TitlebarOptions, Window, WindowBounds, WindowOptions, div, linear_color_stop,
    linear_gradient, point, prelude::*, px, size,
};
use gpui::Entity;
use gpui_component::Root;
use gpui_component::input::{Input, InputEvent, InputState};
use sail_core::SEARCH_ENGINES;
use sail_core::sites::zoom_label;

use crate::extensions::{self, Extensions};
use crate::overlay::ns_view;
use crate::services::HistoryStore;
use crate::settings::{self, AWAKE_CHOICES, SLEEP_CHOICES, Settings};
use crate::sites::{self, SiteStore};
use crate::widgets::icon;
use crate::{paths, style};

/// The open settings window, to bring it forward rather than open another.
#[derive(Default)]
struct SettingsWindow(Option<AnyWindowHandle>);

impl Global for SettingsWindow {}

/// Opens the settings, or brings them forward.
pub fn open(cx: &mut App) {
    if let Some(handle) = cx.try_global::<SettingsWindow>().and_then(|open| open.0)
        && handle.update(cx, |_, window, _| window.activate_window()).is_ok()
    {
        return;
    }
    let options = WindowOptions {
        titlebar: Some(TitlebarOptions {
            title: Some("Impostazioni".into()),
            appears_transparent: true,
            traffic_light_position: Some(point(px(16.), px(16.))),
        }),
        window_bounds: Some(WindowBounds::Windowed(Bounds::centered(
            None,
            size(px(760.), px(600.)),
            cx,
        ))),
        window_min_size: Some(size(px(620.), px(460.))),
        is_minimizable: true,
        ..Default::default()
    };
    let opened = cx.open_window(options, |window, cx| {
        let view = cx.new(|cx| SettingsView::new(window, cx));
        cx.new(|cx| Root::new(view, window, cx))
    });
    match opened {
        Ok(handle) => {
            cx.set_global(SettingsWindow(Some(handle.into())));
            cx.activate(true);
        }
        Err(error) => eprintln!("sail: could not open the settings: {error}"),
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Section {
    General,
    Privacy,
    Extensions,
    About,
}

impl Section {
    const ALL: [Section; 4] = [Section::General, Section::Privacy, Section::Extensions, Section::About];

    fn label(self) -> &'static str {
        match self {
            Section::General => "Generale",
            Section::Privacy => "Privacy e siti",
            Section::Extensions => "Estensioni",
            Section::About => "Informazioni",
        }
    }

    fn icon(self) -> &'static str {
        match self {
            Section::General => "icons/settings.svg",
            Section::Privacy => "icons/shield.svg",
            Section::Extensions => "icons/puzzle.svg",
            Section::About => "icons/info.svg",
        }
    }
}

struct SettingsView {
    section: Section,
    /// macOS opens web links with Sail.
    default_browser: bool,
    /// What the last action did, shown under it for a moment.
    notice: Option<SharedString>,
    /// The Chrome Web Store link to install from.
    store_link: Entity<InputState>,
    _subscriptions: Vec<Subscription>,
}

impl SettingsView {
    fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let store_link = cx.new(|cx| {
            InputState::new(window, cx).placeholder("https://chromewebstore.google.com/detail/…")
        });
        let subscriptions = vec![
            cx.observe_global::<Settings>(|_, cx| cx.notify()),
            cx.observe_global::<SiteStore>(|_, cx| cx.notify()),
            cx.observe_global::<Extensions>(|_, cx| cx.notify()),
            cx.subscribe_in(&store_link, window, |this, _, event: &InputEvent, window, cx| {
                if let InputEvent::PressEnter { .. } = event {
                    this.install_extension(window, cx);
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
            section: Section::General,
            default_browser: sail_webkit::system::is_default_browser(),
            notice: None,
            store_link,
            _subscriptions: subscriptions,
        }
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
        let pages = if count == 1 {
            "la pagina visitata".to_string()
        } else {
            format!("le {count} pagine visitate")
        };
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

    fn render_general(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let settings = cx.global::<Settings>().clone();
        let engines = SEARCH_ENGINES.iter().map(|engine| {
            let id = engine.id;
            chip(
                SharedString::from(format!("engine-{id}")),
                engine.name,
                settings.search_engine == id,
                cx.listener(move |_, _, _, cx| {
                    settings::update(cx, |settings| settings.search_engine = id.to_string());
                }),
            )
        });
        let waits = SLEEP_CHOICES.iter().enumerate().map(|(index, minutes)| {
            let minutes = *minutes;
            let label = match minutes {
                Some(60) => "1 ora".to_string(),
                Some(minutes) => format!("{minutes} min"),
                None => "Mai".to_string(),
            };
            chip(
                SharedString::from(format!("sleep-{index}")),
                label,
                settings.sleep_after_minutes == minutes,
                cx.listener(move |_, _, _, cx| {
                    settings::update(cx, |settings| settings.sleep_after_minutes = minutes);
                }),
            )
        });
        let awake = AWAKE_CHOICES.iter().enumerate().map(|(index, max)| {
            let max = *max;
            let label = match max {
                Some(max) => max.to_string(),
                None => "Senza limite".to_string(),
            };
            chip(
                SharedString::from(format!("awake-{index}")),
                label,
                settings.max_awake_tabs == max,
                cx.listener(move |_, _, _, cx| {
                    settings::update(cx, |settings| settings.max_awake_tabs = max);
                }),
            )
        });
        let archive = ARCHIVE_CHOICES.iter().enumerate().map(|(index, hours)| {
            let hours = *hours;
            let label = match hours {
                Some(12) => "12 ore".to_string(),
                Some(24) => "1 giorno".to_string(),
                Some(hours) => format!("{} giorni", hours / 24),
                None => "Mai".to_string(),
            };
            chip(
                SharedString::from(format!("archive-{index}")),
                label,
                settings.archive_after_hours == hours,
                cx.listener(move |_, _, _, cx| {
                    settings::update(cx, |settings| settings.archive_after_hours = hours);
                }),
            )
        });
        let is_app = sail_webkit::system::is_app();
        let default_control = if self.default_browser {
            div()
                .flex()
                .items_center()
                .gap(px(6.))
                .text_size(px(12.5))
                .text_color(style::muted())
                .child(icon("icons/check.svg", style::accent()))
                .child("Sail è il browser predefinito")
                .into_any_element()
        } else {
            button(
                "default-browser",
                "Rendi predefinito",
                is_app,
                false,
                cx.listener(|this, _, _, cx| this.make_default_browser(cx)),
            )
            .into_any_element()
        };

        let themes = [("dark", "Mezzanotte"), ("sky", "Cielo"), ("light", "Chiaro"), ("system", "Come il sistema")].map(|(id, label)| {
            chip(
                SharedString::from(format!("theme-{id}")),
                label,
                settings.theme == id,
                cx.listener(move |_, _, _, cx| {
                    settings::update(cx, |settings| settings.theme = id.to_string());
                    settings::apply_theme(cx);
                }),
            )
        });
        let has_picture = settings.new_tab_image.as_ref().is_some_and(|path| path.exists());
        let backdrops = [("sky", "Cielo in ASCII"), ("painting", "Cielo dipinto"), ("none", "Nessuno"), ("image", "La mia immagine")]
            .into_iter()
            .filter(|(id, _)| *id != "image" || has_picture)
            .map(|(id, label)| {
                chip(
                    SharedString::from(format!("backdrop-{id}")),
                    label,
                    settings.new_tab_background == id,
                    cx.listener(move |_, _, _, cx| crate::backdrop::set(id, cx)),
                )
            })
            .collect::<Vec<_>>();
        vec![
            group(
                "Aspetto",
                vec![
                    row(
                        "Tema",
                        Some("I colori di Sail; le pagine seguono i loro."),
                        div().flex().flex_wrap().gap(px(6.)).children(themes).into_any_element(),
                        false,
                    ),
                    row(
                        "Vetro",
                        Some("La scrivania traspare sfocata dalla barra laterale, e la barra dei comandi appanna la pagina sotto."),
                        toggle(
                            "glass",
                            settings.glass,
                            cx.listener(|_, _, _, cx| {
                                settings::update(cx, |settings| settings.glass = !settings.glass);
                                settings::apply_theme(cx);
                            }),
                        )
                        .into_any_element(),
                        false,
                    ),
                    row(
                        "Sfondo della nuova scheda",
                        Some("Il cielo dell'ora tessuto di caratteri o dipinto, nessuno sfondo, o una tua immagine."),
                        div().flex().flex_wrap().gap(px(6.)).children(backdrops).child(
                            button("backdrop-choose", "Scegli un'immagine…", true, false, |_, _, cx| {
                                crate::backdrop::choose_picture(cx)
                            }),
                        )
                        .into_any_element(),
                        true,
                    ),
                ],
            ),
            group(
                "Importa",
                vec![row(
                    "Da un altro browser",
                    Some("Da Chrome la cronologia e i link della barra dei preferiti; da Arc le schede salvate, nella cronologia."),
                    div()
                        .flex()
                        .gap(px(6.))
                        .child(button("import-chrome", "Da Chrome", true, false, cx.listener(|this, _, _, cx| {
                            let said = crate::import::from_chrome(cx);
                            this.say(said, cx);
                        })))
                        .child(button("import-arc", "Da Arc", true, false, cx.listener(|this, _, _, cx| {
                            let said = crate::import::from_arc(cx);
                            this.say(said, cx);
                        })))
                        .into_any_element(),
                    false,
                )],
            ),
            group(
                "Ricerca",
                vec![row(
                    "Motore di ricerca",
                    Some("Dove vanno le ricerche scritte nella barra comandi."),
                    div().flex().flex_wrap().gap(px(6.)).children(engines).into_any_element(),
                    true,
                )],
            ),
            group(
                "Schede",
                vec![
                    row(
                        "Addormenta le schede ferme dopo",
                        Some("Una scheda che dorme libera la memoria e torna dov'era quando la riapri."),
                        div().flex().flex_wrap().gap(px(6.)).children(waits).into_any_element(),
                        true,
                    ),
                    row(
                        "Schede sveglie al massimo",
                        Some("Oltre queste, quelle usate meno di recente dormono subito. I preferiti dormono dopo 5 minuti, le schede degli altri spazi dopo 2."),
                        div().flex().flex_wrap().gap(px(6.)).children(awake).into_any_element(),
                        true,
                    ),
                    row(
                        "Registro della memoria",
                        Some("Ogni 15 minuti Sail scrive quanta memoria usa, nella cartella memory dei suoi dati."),
                        toggle(
                            "memory-log",
                            settings.memory_log,
                            cx.listener(|_, _, _, cx| {
                                settings::update(cx, |settings| settings.memory_log = !settings.memory_log);
                            }),
                        )
                        .into_any_element(),
                        true,
                    ),
                    row(
                        "Video nella barra laterale",
                        Some("Lasciando la scheda di un video, continua in basso nella barra laterale invece che nel picture in picture."),
                        toggle(
                            "pip-in-sidebar",
                            settings.pip_in_sidebar,
                            cx.listener(|_, _, _, cx| {
                                settings::update(cx, |settings| settings.pip_in_sidebar = !settings.pip_in_sidebar);
                                crate::menus::refresh(cx);
                            }),
                        )
                        .into_any_element(),
                        true,
                    ),
                    row(
                        "Archivia le schede ferme dopo",
                        Some("Le schede non aperte da tanto escono dalla barra laterale; la barra comandi le ritrova in «Schede archiviate»."),
                        div().flex().flex_wrap().gap(px(6.)).children(archive).into_any_element(),
                        true,
                    ),
                    setting_toggle(
                        "Barra laterale dal bordo",
                        "Con la barra laterale nascosta, portando il puntatore al bordo sinistro della finestra la barra esce.",
                        "reveal-edge",
                        settings.reveal_sidebar_on_edge,
                        |settings| settings.reveal_sidebar_on_edge = !settings.reveal_sidebar_on_edge,
                        cx,
                    ),
                    setting_toggle(
                        "Chiedi dove salvare i download",
                        "Altrimenti vanno nella cartella Download.",
                        "ask-download",
                        settings.ask_download_location,
                        |settings| settings.ask_download_location = !settings.ask_download_location,
                        cx,
                    ),
                ],
            ),
            group(
                "Sistema",
                vec![row(
                    "Browser predefinito",
                    Some(if is_app {
                        "I link aperti dalle altre app si aprono in Sail."
                    } else {
                        "Disponibile nell'app installata."
                    }),
                    default_control,
                    false,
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
                        Some("EasyList, EasyPrivacy ed EasyList Italia, aggiornate da sole ogni 4 giorni. Il blocco avviene in WebKit, senza costo per le pagine."),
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
                        "Le liste EasyList Cookie e Fanboy Annoyances: avvisi dei cookie, inviti alle newsletter, finestrelle delle app.",
                        "annoyances",
                        settings.block_annoyances,
                        |settings| settings.block_annoyances = !settings.block_annoyances,
                        cx,
                    ),
                    list_row(
                        "Siti dove l'adblock è spento",
                        "Si spegne per un sito dal clic destro sulla sua scheda o dalla barra comandi.",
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
                        "utm_source, fbclid, gclid e simili, aggiunti ai link solo per seguirti da un sito all'altro.",
                        "strip-tracking",
                        settings.strip_tracking,
                        |settings| settings.strip_tracking = !settings.strip_tracking,
                        cx,
                    ),
                    setting_toggle(
                        "Prova prima https",
                        "Un indirizzo http si apre in https quando il sito lo regge, altrimenti torna com'era.",
                        "upgrade-https",
                        settings.upgrade_https,
                        |settings| settings.upgrade_https = !settings.upgrade_https,
                        cx,
                    ),
                    setting_toggle(
                        "Offri di salvare le password",
                        "Le password scritte nei siti vanno nel portachiavi del Mac, e Sail le riempie la volta dopo.",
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
                    "Fotocamera, microfono e posizione decisi una volta per tutte, e lo zoom scelto per un sito.",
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
                        Some("Cookie, accessi e dati che i siti salvano su questo Mac."),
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
                            None => "Incolla il link della pagina dell'estensione e premi Installa. Riceve i permessi che chiede, come in Chrome.".to_string(),
                        }),
                        install,
                        true,
                    ),
                    row(
                        "Cartella delle estensioni",
                        Some("Anche un'estensione scompattata, in una cartella con il suo manifest.json, si carica al prossimo avvio."),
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
                    "Girano in tutte le pagine. I loro pulsanti e le finestrelle non ci sono ancora: funzionano quelle che lavorano da sole nelle pagine.",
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
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let section = self.section;
        let nav = Section::ALL.map(|candidate| {
            let current = candidate == section;
            div()
                .id(candidate.label())
                .h(px(32.))
                .px(px(10.))
                .flex()
                .items_center()
                .gap(px(9.))
                .rounded(px(8.))
                .text_size(px(13.))
                .cursor_pointer()
                .when(current, |item| item.bg(style::veil(0.10)).text_color(style::text()))
                .when(!current, |item| item.text_color(style::muted()).hover(|item| item.bg(style::veil(0.05))))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.section = candidate;
                    this.notice = None;
                    cx.notify();
                }))
                .child(icon(candidate.icon(), if current { style::text() } else { style::muted() }))
                .child(candidate.label())
        });
        let content = match section {
            Section::General => self.render_general(cx),
            Section::Privacy => self.render_privacy(cx),
            Section::Extensions => self.render_extensions(cx),
            Section::About => self.render_about(cx),
        };

        div()
            .size_full()
            .flex()
            .flex_row()
            .bg(linear_gradient(
                180.,
                linear_color_stop(style::color(style::DESK_TOP), 0.),
                linear_color_stop(style::color(style::DESK_BOTTOM), 1.),
            ))
            .text_color(style::text())
            .child(
                div()
                    .w(px(200.))
                    .h_full()
                    .flex_none()
                    .pt(px(style::TOP_ROW + 8.))
                    .px(px(10.))
                    .flex()
                    .flex_col()
                    .gap(px(2.))
                    .child(
                        div()
                            .px(px(10.))
                            .pb(px(10.))
                            .text_size(px(12.))
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .text_color(style::faint_text())
                            .child("Impostazioni"),
                    )
                    .children(nav),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .py(px(style::GAP))
                    .pr(px(style::GAP))
                    .child(
                        div()
                            .id("settings-content")
                            .size_full()
                            .rounded(px(10.))
                            .bg(style::color(style::PANEL))
                            .overflow_y_scroll()
                            .px(px(28.))
                            .py(px(24.))
                            .flex()
                            .flex_col()
                            .gap(px(18.))
                            .child(
                                div()
                                    .text_size(px(20.))
                                    .font_weight(gpui::FontWeight::SEMIBOLD)
                                    .child(section.label()),
                            )
                            .children(self.notice.clone().map(|notice| {
                                div()
                                    .px(px(12.))
                                    .py(px(8.))
                                    .rounded(px(8.))
                                    .bg(style::veil(0.06))
                                    .text_size(px(12.5))
                                    .text_color(style::muted())
                                    .child(notice)
                            }))
                            .children(content),
                    ),
            )
    }
}

// MARK: Pieces

/// A titled group of rows, on a slightly lighter card.
fn group(title: &'static str, rows: Vec<AnyElement>) -> AnyElement {
    div()
        .flex()
        .flex_col()
        .gap(px(8.))
        .child(
            div()
                .text_size(px(11.5))
                .font_weight(gpui::FontWeight::SEMIBOLD)
                .text_color(style::faint_text())
                .child(title.to_uppercase()),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .rounded(px(10.))
                .border_1()
                .border_color(style::veil(0.06))
                .bg(style::veil(0.03))
                .children(rows.into_iter().enumerate().map(|(index, row)| {
                    div()
                        .when(index > 0, |row| row.border_t_1().border_color(style::veil(0.06)))
                        .child(row)
                })),
        )
        .into_any_element()
}

/// A setting: its name, what it does, and its control, beside or below.
fn row(label: &'static str, detail: Option<&str>, control: AnyElement, below: bool) -> AnyElement {
    let text = div()
        .flex_1()
        .min_w_0()
        .flex()
        .flex_col()
        .gap(px(3.))
        .child(div().text_size(px(13.)).child(label))
        .children(detail.map(|detail| {
            div()
                .text_size(px(11.5))
                .text_color(style::faint_text())
                .child(SharedString::from(detail.to_string()))
        }));
    let base = div().px(px(14.)).py(px(12.)).flex().gap(px(12.));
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
        .px(px(14.))
        .py(px(12.))
        .flex()
        .flex_col()
        .gap(px(8.))
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(3.))
                .child(div().text_size(px(13.)).child(label))
                .child(div().text_size(px(11.5)).text_color(style::faint_text()).child(detail)),
        )
        .when(is_empty, |list| {
            list.child(div().text_size(px(12.)).text_color(style::faint_text()).child(empty))
        })
        .children(items)
        .into_any_element()
}

/// A site in a list, with what is remembered about it.
fn site_row(name: &str, tags: Vec<String>, control: AnyElement) -> AnyElement {
    div()
        .px(px(10.))
        .py(px(7.))
        .flex()
        .items_center()
        .gap(px(10.))
        .rounded(px(8.))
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
                    div()
                        .text_size(px(11.))
                        .text_color(style::faint_text())
                        .child(SharedString::from(tags.join(" · ")))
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
    detail: &'static str,
    id: &'static str,
    on: bool,
    flip: fn(&mut Settings),
    cx: &mut Context<SettingsView>,
) -> AnyElement {
    row(
        label,
        Some(detail),
        toggle(id, on, cx.listener(move |_, _, _, cx| settings::update(cx, flip))).into_any_element(),
        false,
    )
}

fn chip(
    id: impl Into<gpui::ElementId>,
    label: impl Into<SharedString>,
    selected: bool,
    on_click: impl Fn(&gpui::ClickEvent, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    div()
        .id(id)
        .h(px(28.))
        .px(px(12.))
        .flex()
        .items_center()
        .rounded(px(8.))
        .text_size(px(12.5))
        .cursor_pointer()
        .when(selected, |chip| {
            chip.bg(style::accent().opacity(0.22))
                .border_1()
                .border_color(style::accent().opacity(0.55))
                .text_color(style::text())
        })
        .when(!selected, |chip| {
            chip.bg(style::veil(0.05))
                .border_1()
                .border_color(style::veil(0.06))
                .text_color(style::muted())
                .hover(|chip| chip.bg(style::veil(0.08)))
        })
        .on_click(on_click)
        .child(label.into())
}

fn toggle_owned(
    id: SharedString,
    on: bool,
    on_click: impl Fn(&gpui::ClickEvent, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    div()
        .id(id)
        .w(px(32.))
        .h(px(18.))
        .flex_none()
        .p(px(2.))
        .flex()
        .items_center()
        .when(on, |track| track.justify_end().bg(style::accent()))
        .when(!on, |track| track.justify_start().bg(style::veil(0.14)))
        .rounded_full()
        .cursor_pointer()
        .on_click(on_click)
        .child(div().size(px(14.)).rounded_full().bg(gpui::white()).shadow_sm())
}

fn toggle(
    id: &'static str,
    on: bool,
    on_click: impl Fn(&gpui::ClickEvent, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    div()
        .id(id)
        .w(px(38.))
        .h(px(22.))
        .flex_none()
        .p(px(2.))
        .flex()
        .items_center()
        .when(on, |track| track.justify_end().bg(style::accent()))
        .when(!on, |track| track.justify_start().bg(style::veil(0.14)))
        .rounded_full()
        .cursor_pointer()
        .on_click(on_click)
        .child(div().size(px(18.)).rounded_full().bg(gpui::white()).shadow_sm())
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
        .h(px(28.))
        .px(px(12.))
        .flex()
        .items_center()
        .rounded(px(8.))
        .border_1()
        .border_color(style::veil(0.08))
        .bg(style::veil(0.06))
        .text_size(px(12.5))
        .when(enabled, |button| {
            button
                .text_color(color)
                .cursor_pointer()
                .hover(|button| button.bg(style::veil(0.10)))
                .on_click(on_click)
        })
        .when(!enabled, |button| button.text_color(style::faint_text()))
        .child(label)
}
