//! The tools' application: what the site keeps on this Mac. Its sections
//! on the left with their counts, their contents on the right: an overview
//! (space used and allowed, the context), the storages (values written
//! again or added), the cookies (HttpOnly too), the databases opened down
//! to their records, the caches down to their answers, the service workers
//! (updated or stopped), the manifest read in full; each item deletable,
//! and the site's whole data at once at the bottom.

use gpui::{
    AnyElement, Context, Entity, InteractiveElement, IntoElement, ParentElement, SharedString, StatefulInteractiveElement, Styled, div,
    hsla, prelude::*, px,
};
use gpui_component::Sizable as _;
use gpui_component::input::{Input, InputState};
use sail_core::downloads::format_size;
use serde_json::Value;

use super::{Browser, MONO, action_link, card, chip, empty, field_size, small_badge, stat_tile};
use crate::style;
use crate::widgets::sized_icon;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Section {
    #[default]
    Overview,
    Local,
    Session,
    Cookies,
    IndexedDb,
    Caches,
    Workers,
    Manifest,
}

impl Section {
    const ALL: [Section; 8] = [
        Section::Overview,
        Section::Local,
        Section::Session,
        Section::Cookies,
        Section::IndexedDb,
        Section::Caches,
        Section::Workers,
        Section::Manifest,
    ];

    fn label(self) -> &'static str {
        match self {
            Section::Overview => "Panoramica",
            Section::Local => "Local storage",
            Section::Session => "Session storage",
            Section::Cookies => "Cookie",
            Section::IndexedDb => "IndexedDB",
            Section::Caches => "Cache",
            Section::Workers => "Service worker",
            Section::Manifest => "Manifest",
        }
    }

    fn icon(self) -> &'static str {
        match self {
            Section::Overview => "icons/gauge.svg",
            Section::Local | Section::Session => "icons/database.svg",
            Section::Cookies => "icons/cookie.svg",
            Section::IndexedDb => "icons/layers.svg",
            Section::Caches => "icons/archive.svg",
            Section::Workers => "icons/cpu.svg",
            Section::Manifest => "icons/file-text.svg",
        }
    }

    /// For trials: the sections by a short name.
    pub fn named(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|section| section.label().to_lowercase().starts_with(name))
    }
}

/// A row of a section: its name, its value, and what more to say.
#[derive(Clone, Debug)]
struct Item {
    name: String,
    value: String,
    note: String,
    /// What deletes it: for cookies, the domain and path too.
    key: Vec<String>,
}

/// A database's store.
#[derive(Clone, Debug, PartialEq)]
struct Store {
    name: String,
    key_path: String,
    auto: bool,
    indexes: Vec<String>,
    count: u64,
}

/// An answer kept in a cache.
#[derive(Clone, Debug, PartialEq)]
struct CacheEntry {
    url: String,
    method: String,
    status: u64,
    kind: String,
    size: u64,
}

#[derive(Default)]
pub struct AppData {
    section: Section,
    local: Vec<Item>,
    session: Vec<Item>,
    cookies: Vec<Item>,
    databases: Vec<Item>,
    caches: Vec<Item>,
    workers: Vec<Item>,
    manifest: String,
    manifest_data: Option<Value>,
    pub loaded: bool,
    /// The overview: the site, its space, its context.
    origin: String,
    usage: Option<u64>,
    quota: Option<u64>,
    persisted: Option<bool>,
    secure: bool,
    isolated: bool,
    /// The database or cache opened, its stores, the store opened and its
    /// records, the cache's answers.
    open: Option<String>,
    stores: Option<Vec<Store>>,
    store: Option<String>,
    records: Option<Vec<(String, String)>>,
    entries: Option<Vec<CacheEntry>>,
    /// The storage value being written (its key; empty for a new one).
    editing: Option<String>,
}

impl AppData {
    fn items(&self, section: Section) -> &[Item] {
        match section {
            Section::Local => &self.local,
            Section::Session => &self.session,
            Section::Cookies => &self.cookies,
            Section::IndexedDb => &self.databases,
            Section::Caches => &self.caches,
            Section::Workers => &self.workers,
            Section::Overview | Section::Manifest => &[],
        }
    }

    /// The page's part, as it arrives.
    pub fn take(&mut self, data: &Value) {
        let pairs = |key: &str| -> Vec<Item> {
            data.get(key)
                .and_then(Value::as_array)
                .map(|list| {
                    list.iter()
                        .filter_map(|pair| {
                            let pair = pair.as_array()?;
                            let name = pair.first()?.as_str()?.to_string();
                            let value = pair.get(1)?.as_str()?.to_string();
                            Some(Item { key: vec![name.clone()], note: format!("{} caratteri", value.chars().count()), name, value })
                        })
                        .collect()
                })
                .unwrap_or_default()
        };
        self.local = pairs("local");
        self.session = pairs("session");
        let list = |key: &str| data.get(key).and_then(Value::as_array).cloned().unwrap_or_default();
        let text = |value: &Value, key: &str| value.get(key).and_then(Value::as_str).unwrap_or_default().to_string();
        self.databases = list("idb")
            .iter()
            .map(|db| Item {
                name: text(db, "name"),
                value: String::new(),
                note: format!("versione {}", db.get("version").and_then(Value::as_u64).unwrap_or(0)),
                key: vec![text(db, "name")],
            })
            .collect();
        self.caches = list("caches")
            .iter()
            .map(|cache| Item {
                name: text(cache, "name"),
                value: String::new(),
                note: format!("{} risposte", cache.get("count").and_then(Value::as_u64).unwrap_or(0)),
                key: vec![text(cache, "name")],
            })
            .collect();
        self.workers = list("workers")
            .iter()
            .map(|worker| Item {
                name: text(worker, "scope"),
                value: text(worker, "script"),
                note: match text(worker, "state").as_str() {
                    "activated" => "attivo".into(),
                    "installing" => "in installazione".into(),
                    "waiting" => "in attesa".into(),
                    other => other.to_string(),
                },
                key: vec![text(worker, "scope")],
            })
            .collect();
        self.manifest = text(data, "manifest");
        self.manifest_data = data.get("manifestData").cloned().filter(Value::is_object);
        self.origin = text(data, "origin");
        self.usage = data.get("usage").and_then(Value::as_u64);
        self.quota = data.get("quota").and_then(Value::as_u64);
        self.persisted = data.get("persisted").and_then(Value::as_bool);
        self.secure = data.get("secure").and_then(Value::as_bool).unwrap_or_default();
        self.isolated = data.get("isolated").and_then(Value::as_bool).unwrap_or_default();
        self.loaded = true;
    }

    /// A database's stores, from the page.
    pub fn take_stores(&mut self, item: &Value) {
        let db = item.get("db").and_then(Value::as_str).unwrap_or_default();
        if self.open.as_deref() != Some(db) {
            return;
        }
        let text = |value: &Value, key: &str| value.get(key).and_then(Value::as_str).unwrap_or_default().to_string();
        self.stores = Some(
            item.get("stores")
                .and_then(Value::as_array)
                .map(|stores| {
                    stores
                        .iter()
                        .map(|store| Store {
                            name: text(store, "name"),
                            key_path: text(store, "keyPath"),
                            auto: store.get("auto").and_then(Value::as_bool).unwrap_or_default(),
                            indexes: store
                                .get("indexes")
                                .and_then(Value::as_array)
                                .map(|list| list.iter().filter_map(|name| name.as_str().map(str::to_string)).collect())
                                .unwrap_or_default(),
                            count: store.get("count").and_then(Value::as_u64).unwrap_or_default(),
                        })
                        .collect()
                })
                .unwrap_or_default(),
        );
    }

    /// A store's records, from the page.
    pub fn take_records(&mut self, item: &Value) {
        let store = item.get("store").and_then(Value::as_str).unwrap_or_default();
        if self.store.as_deref() != Some(store) {
            return;
        }
        self.records = Some(
            item.get("records")
                .and_then(Value::as_array)
                .map(|records| {
                    records
                        .iter()
                        .filter_map(|pair| {
                            let pair = pair.as_array()?;
                            Some((pair.first()?.as_str()?.to_string(), pair.get(1)?.as_str()?.to_string()))
                        })
                        .collect()
                })
                .unwrap_or_default(),
        );
    }

    /// A cache's answers, from the page.
    pub fn take_entries(&mut self, item: &Value) {
        let name = item.get("name").and_then(Value::as_str).unwrap_or_default();
        if self.open.as_deref() != Some(name) || self.section != Section::Caches {
            return;
        }
        let text = |value: &Value, key: &str| value.get(key).and_then(Value::as_str).unwrap_or_default().to_string();
        self.entries = Some(
            item.get("entries")
                .and_then(Value::as_array)
                .map(|entries| {
                    entries
                        .iter()
                        .map(|entry| CacheEntry {
                            url: text(entry, "url"),
                            method: text(entry, "method"),
                            status: entry.get("status").and_then(Value::as_u64).unwrap_or_default(),
                            kind: text(entry, "type"),
                            size: entry.get("size").and_then(Value::as_u64).unwrap_or_default(),
                        })
                        .collect()
                })
                .unwrap_or_default(),
        );
    }

    /// Back to the section's list.
    fn close(&mut self) {
        self.open = None;
        self.stores = None;
        self.store = None;
        self.records = None;
        self.entries = None;
    }
}

fn quoted(text: &str) -> String {
    serde_json::to_string(text).unwrap_or_default()
}

impl Browser {
    pub(super) fn load_app(&mut self, cx: &mut Context<Self>) {
        let _ = self.page_call("__sailApp()".into());
        let Some(tools) = &self.devtools else { return };
        let Some(tab) = self.tab(tools.tab) else { return };
        let Some(web) = tab.web.clone() else { return };
        let host = url::Url::parse(&tab.url).ok().and_then(|url| url.host_str().map(str::to_string)).unwrap_or_default();
        let (sender, receiver) = futures::channel::oneshot::channel();
        web.cookies(&host, move |cookies| {
            let _ = sender.send(cookies);
        });
        cx.spawn(async move |this, cx| {
            let cookies = receiver.await.unwrap_or_default();
            let _ = this.update(cx, |this, cx| {
                let Some(tools) = &mut this.devtools else { return };
                tools.app.cookies = cookies
                    .into_iter()
                    .map(|cookie| {
                        let mut flags = vec![format!("{}{}", cookie.domain, cookie.path)];
                        if cookie.http_only {
                            flags.push("HttpOnly".into());
                        }
                        if cookie.secure {
                            flags.push("Secure".into());
                        }
                        flags.push(match cookie.expires {
                            Some(seconds) => {
                                let at = crate::clock::at(seconds.max(0.) as u64);
                                format!("scade il {}", sail_core::day::Date::new(at.year, at.month, at.day).short())
                            }
                            None => "di sessione".into(),
                        });
                        Item {
                            key: vec![cookie.name.clone(), cookie.domain.clone(), cookie.path.clone()],
                            name: cookie.name,
                            value: cookie.value,
                            note: flags.join(" · "),
                        }
                    })
                    .collect();
                cx.notify();
            });
        })
        .detach();
    }

    /// Deletes one item, or a whole section with `None`.
    fn forget(&mut self, section: Section, key: Option<Vec<String>>, cx: &mut Context<Self>) {
        match section {
            Section::Cookies => {
                let Some(web) = self.devtools.as_ref().and_then(|tools| self.tab(tools.tab)).and_then(|tab| tab.web.clone()) else { return };
                let keys: Vec<Vec<String>> = match key {
                    Some(key) => vec![key],
                    None => self.devtools.as_ref().map(|tools| tools.app.cookies.iter().map(|item| item.key.clone()).collect()).unwrap_or_default(),
                };
                let weak = cx.entity().downgrade();
                let count = keys.len();
                let done = std::rc::Rc::new(std::cell::Cell::new(0));
                for key in keys {
                    let [name, domain, path] = <[String; 3]>::try_from(key).unwrap_or_default();
                    let (weak, done) = (weak.clone(), done.clone());
                    let (sender, receiver) = futures::channel::oneshot::channel::<()>();
                    web.delete_cookie(&name, &domain, &path, move || {
                        let _ = sender.send(());
                    });
                    cx.spawn(async move |_, cx| {
                        let _ = receiver.await;
                        done.set(done.get() + 1);
                        if done.get() == count {
                            let _ = weak.update(cx, |this, cx| this.load_app(cx));
                        }
                    })
                    .detach();
                }
            }
            Section::Manifest | Section::Overview => {}
            _ => {
                let kind = match section {
                    Section::Local => "local",
                    Section::Session => "session",
                    Section::IndexedDb => "idb",
                    Section::Caches => "cache",
                    _ => "worker",
                };
                let what = key.and_then(|key| key.into_iter().next()).map(|key| quoted(&key)).unwrap_or_else(|| "null".into());
                let _ = self.page_call(format!("__sailAppForget({}, {what})", quoted(kind)));
            }
        }
    }

    /// Everything the site keeps: cookies, storage, caches, databases.
    fn forget_site(&mut self, cx: &mut Context<Self>) {
        let Some(tools) = &self.devtools else { return };
        let Some(tab) = self.tab(tools.tab) else { return };
        let Some(site) = sail_core::sites::site_of(&tab.url) else { return };
        let profile = self.profile_for(tab, cx);
        let web = tab.web.clone();
        let weak = cx.entity().downgrade();
        let (sender, receiver) = futures::channel::oneshot::channel::<()>();
        platform::system::clear_site_data(profile.as_deref(), &site, move || {
            let _ = sender.send(());
        });
        cx.spawn(async move |_, cx| {
            let _ = receiver.await;
            let _ = weak.update(cx, |this, cx| {
                if let Some(web) = web {
                    web.reload();
                }
                this.load_app(cx);
            });
        })
        .detach();
    }

    /// A database opened (its stores), or a cache (its answers).
    pub(super) fn open_app_item(&mut self, name: String, cx: &mut Context<Self>) {
        let Some(tools) = &mut self.devtools else { return };
        let section = tools.app.section;
        tools.app.close();
        tools.app.open = Some(name.clone());
        let script = if section == Section::Caches { format!("__sailCache({})", quoted(&name)) } else { format!("__sailIdb({})", quoted(&name)) };
        let _ = self.page_call(script);
        cx.notify();
    }

    pub(super) fn open_store(&mut self, store: String, cx: &mut Context<Self>) {
        let Some(tools) = &mut self.devtools else { return };
        let Some(db) = tools.app.open.clone() else { return };
        tools.app.store = Some(store.clone());
        tools.app.records = None;
        let _ = self.page_call(format!("__sailIdbRecords({}, {})", quoted(&db), quoted(&store)));
        cx.notify();
    }

    /// A storage value to write: `key=value` in the field.
    fn edit_storage(&mut self, key: String, value: String, window: &mut gpui::Window, cx: &mut Context<Self>) {
        let Some(tools) = &mut self.devtools else { return };
        tools.app.editing = Some(key.clone());
        let text = if key.is_empty() { String::new() } else { format!("{key}={value}") };
        let field = tools.app_edit.clone();
        field.update(cx, |field, cx| {
            field.set_value(text, window, cx);
            field.focus(window, cx);
        });
        cx.notify();
    }

    /// Enter in the field: the value goes in the storage.
    pub(super) fn apply_app_edit(&mut self, cx: &mut Context<Self>) {
        let Some(tools) = &mut self.devtools else { return };
        let Some(old) = tools.app.editing.take() else { return };
        let kind = if tools.app.section == Section::Session { "session" } else { "local" };
        let text = tools.app_edit.read(cx).value().to_string();
        let (key, value) = text.split_once('=').map(|(key, value)| (key.trim().to_string(), value.to_string())).unwrap_or((text.trim().to_string(), String::new()));
        let _ = self.page_call(format!("__sailAppSet({}, {}, {}, {})", quoted(kind), quoted(&old), quoted(&key), quoted(&value)));
        cx.notify();
    }

    pub(super) fn show_app_section(&mut self, section: Section, cx: &mut Context<Self>) {
        if let Some(tools) = &mut self.devtools {
            tools.app.section = section;
            tools.app.close();
            tools.app.editing = None;
        }
        cx.notify();
    }

    pub(super) fn render_application(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let tools = self.devtools.as_ref().expect("open");
        let app = &tools.app;
        let section = app.section;
        let nav = Section::ALL.map(|id| {
            let chosen = section == id;
            let count = match id {
                Section::Manifest => usize::from(!app.manifest.is_empty()),
                Section::Overview => 0,
                _ => app.items(id).len(),
            };
            div()
                .id(SharedString::from(format!("app-{}", id.label())))
                .h(px(28.))
                .flex_none()
                .flex()
                .items_center()
                .gap(px(8.))
                .px(px(9.))
                .rounded(px(7.))
                .cursor_pointer()
                .when(chosen, |row| row.bg(style::veil(0.10)))
                .when(!chosen, |row| row.hover(|row| row.bg(style::veil(0.05))))
                .on_click(cx.listener(move |this, _, _, cx| this.show_app_section(id, cx)))
                .child(sized_icon(id.icon(), if chosen { style::accent() } else { style::muted() }, 13.))
                .child(div().flex_1().text_size(px(12.)).text_color(if chosen { style::text() } else { style::muted() }).child(id.label()))
                .when(count > 0, |row| row.child(div().text_size(px(10.5)).text_color(style::faint_text()).child(SharedString::from(count.to_string()))))
        });
        let content: AnyElement = match section {
            Section::Overview => overview(app),
            Section::Manifest => manifest_view(app, cx),
            Section::IndexedDb if app.open.is_some() => database_view(app, cx),
            Section::Caches if app.open.is_some() => cache_view(app, cx),
            _ => items_view(app, section, &tools.app_edit, cx),
        };
        let can_clear = !matches!(section, Section::Manifest | Section::Overview) && !app.items(section).is_empty() && app.open.is_none();
        let can_add = matches!(section, Section::Local | Section::Session);
        div()
            .flex_1()
            .min_h_0()
            .flex()
            .child(
                div()
                    .w(px(160.))
                    .flex_none()
                    .h_full()
                    .flex()
                    .flex_col()
                    .gap(px(2.))
                    .p(px(6.))
                    .border_r_1()
                    .border_color(style::veil(0.07))
                    .children(nav)
                    .child(div().flex_1())
                    .child(
                        div()
                            .id("forget-site")
                            .m(px(2.))
                            .px(px(9.))
                            .py(px(7.))
                            .rounded(px(7.))
                            .bg(style::danger().opacity(0.12))
                            .hover(|button| button.bg(style::danger().opacity(0.22)))
                            .cursor_pointer()
                            .text_size(px(11.5))
                            .text_color(style::danger())
                            .on_click(cx.listener(|this, _, _, cx| this.forget_site(cx)))
                            .child("Cancella tutti i dati del sito"),
                    ),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .h(px(36.))
                            .flex_none()
                            .flex()
                            .items_center()
                            .gap(px(8.))
                            .px(px(12.))
                            .border_b_1()
                            .border_color(style::veil(0.07))
                            .child(div().flex_1().text_size(px(12.5)).font_weight(gpui::FontWeight::SEMIBOLD).child(section.label()))
                            .when(can_add, |bar| {
                                bar.child(chip("app-add", "Aggiungi", false).on_click(cx.listener(|this, _, window, cx| {
                                    this.edit_storage(String::new(), String::new(), window, cx);
                                })))
                            })
                            .child(chip("app-refresh", "Aggiorna", false).on_click(cx.listener(|this, _, _, cx| this.load_app(cx))))
                            .when(can_clear, |bar| {
                                bar.child(
                                    chip("app-clear", "Svuota", false)
                                        .on_click(cx.listener(move |this, _, _, cx| this.forget(section, None, cx))),
                                )
                            }),
                    )
                    .child(div().id("app-items").flex_1().min_h_0().overflow_y_scroll().child(content))
                    .child(
                        div()
                            .flex_none()
                            .px(px(12.))
                            .py(px(6.))
                            .border_t_1()
                            .border_color(style::veil(0.06))
                            .flex()
                            .items_center()
                            .gap(px(6.))
                            .child(small_badge("info", style::accent()))
                            .child(div().text_size(px(10.5)).text_color(style::faint_text()).child(match section {
                                Section::Overview => "Lo spazio è quello che il sito può usare su questo computer.",
                                Section::Cookies => "Dal deposito di Sail: anche quelli HttpOnly, che la pagina non vede.",
                                Section::Workers => "Annullare la registrazione ferma il worker al prossimo caricamento.",
                                Section::Local | Section::Session => "Clicca una voce per scriverla di nuovo (chiave=valore).",
                                Section::IndexedDb | Section::Caches => "Clicca per aprire; passa sopra una voce per cancellarla.",
                                Section::Manifest => "Quello che serve perché il sito si installi come app.",
                            })),
                    ),
            )
            .into_any_element()
    }
}

/// The site's space and context.
fn overview(app: &AppData) -> AnyElement {
    if !app.loaded {
        return empty("Lettura…");
    }
    let usage = app.usage.map(format_size).unwrap_or_else(|| "—".into());
    let quota = app.quota.map(format_size).unwrap_or_else(|| "—".into());
    let share = match (app.usage, app.quota) {
        (Some(usage), Some(quota)) if quota > 0 => usage as f32 / quota as f32,
        _ => 0.,
    };
    let yes = |on: bool| if on { "sì" } else { "no" };
    let counts = [
        ("Local storage", app.local.len()),
        ("Session storage", app.session.len()),
        ("Cookie", app.cookies.len()),
        ("Database", app.databases.len()),
        ("Cache", app.caches.len()),
        ("Service worker", app.workers.len()),
    ];
    div()
        .p(px(10.))
        .flex()
        .flex_col()
        .gap(px(10.))
        .child(card(
            "Spazio",
            vec![
                div()
                    .flex()
                    .items_baseline()
                    .gap(px(8.))
                    .child(div().text_size(px(24.)).font_weight(gpui::FontWeight::LIGHT).child(SharedString::from(usage)))
                    .child(div().text_size(px(11.5)).text_color(style::faint_text()).child(SharedString::from(format!("usati di {quota}"))))
                    .into_any_element(),
                div()
                    .mt(px(6.))
                    .h(px(6.))
                    .rounded_full()
                    .bg(style::veil(0.06))
                    .child(div().h_full().rounded_full().w(gpui::relative(share.clamp(0.005, 1.))).bg(style::accent()))
                    .into_any_element(),
                div()
                    .mt(px(6.))
                    .text_size(px(11.))
                    .text_color(style::faint_text())
                    .child(SharedString::from(match app.persisted {
                        Some(true) => "Persistente: il sistema non lo cancella da sé.",
                        Some(false) => "Non persistente: il sistema può liberarlo se serve spazio.",
                        None => "",
                    }))
                    .into_any_element(),
            ],
        ))
        .child(card(
            "Contesto",
            vec![
                div().flex().flex_wrap().gap(px(8.))
                    .child(stat_tile("Origine", app.origin.clone(), "il sito", style::muted()))
                    .child(stat_tile("Contesto sicuro", yes(app.secure).into(), if app.secure { "le API potenti ci sono" } else { "molte API mancano" }, if app.secure { hsla(150. / 360., 0.55, 0.60, 1.) } else { hsla(38. / 360., 0.85, 0.60, 1.) }))
                    .child(stat_tile("Isolato tra origini", yes(app.isolated).into(), "COOP e COEP", style::muted()))
                    .into_any_element(),
            ],
        ))
        .child(card(
            "Cosa tiene",
            counts
                .into_iter()
                .map(|(label, count)| {
                    div()
                        .flex()
                        .text_size(px(12.))
                        .py(px(2.))
                        .child(div().flex_1().text_color(style::muted()).child(label))
                        .child(div().font_family(MONO).child(SharedString::from(count.to_string())))
                        .into_any_element()
                })
                .collect(),
        ))
        .into_any_element()
}

fn items_view(app: &AppData, section: Section, field: &Entity<InputState>, cx: &mut Context<Browser>) -> AnyElement {
    let items = app.items(section).to_vec();
    let editable = matches!(section, Section::Local | Section::Session);
    let opens = matches!(section, Section::IndexedDb | Section::Caches);
    let mut rows: Vec<AnyElement> = Vec::new();
    if editable && app.editing.as_deref() == Some("") {
        rows.push(edit_field(field, cx));
    }
    if items.is_empty() && rows.is_empty() {
        return empty(if app.loaded { "Vuoto." } else { "Lettura…" });
    }
    for (index, item) in items.into_iter().enumerate() {
        if editable && app.editing.as_deref() == Some(item.name.as_str()) {
            rows.push(edit_field(field, cx));
            continue;
        }
        let group = SharedString::from(format!("app-item-{index}"));
        let key = item.key.clone();
        let (name, value) = (item.name.clone(), item.value.clone());
        let scope = item.name.clone();
        rows.push(
            div()
                .id(("app-item", index))
                .group(group.clone())
                .px(px(12.))
                .py(px(6.))
                .flex()
                .items_start()
                .gap(px(8.))
                .border_b_1()
                .border_color(style::veil(0.05))
                .hover(|row| row.bg(style::veil(0.03)))
                .when(editable || opens, |row| row.cursor_pointer())
                .on_click(cx.listener(move |this, _, window, cx| {
                    if editable {
                        this.edit_storage(name.clone(), value.clone(), window, cx);
                    } else if opens {
                        this.open_app_item(name.clone(), cx);
                    }
                }))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .gap(px(2.))
                        .child(
                            div()
                                .flex()
                                .gap(px(8.))
                                .font_family(MONO)
                                .text_size(px(11.5))
                                .child(div().flex_none().max_w(px(180.)).overflow_hidden().whitespace_nowrap().text_ellipsis().text_color(style::accent()).child(SharedString::from(item.name)))
                                .child(div().flex_1().min_w_0().overflow_hidden().whitespace_nowrap().text_ellipsis().child(SharedString::from(item.value.chars().take(300).collect::<String>()))),
                        )
                        .child(div().text_size(px(10.5)).text_color(style::faint_text()).child(SharedString::from(item.note))),
                )
                .when(section == Section::Workers, |row| {
                    row.child(action_link_id(
                        ("worker-update", index),
                        "Aggiorna",
                        cx.listener(move |this, _, _, _| {
                            let _ = this.page_call(format!("__sailWorkerUpdate({})", quoted(&scope)));
                        }),
                    ))
                })
                .when(opens, |row| row.child(sized_icon("icons/chevron-right.svg", style::faint_text(), 11.)))
                .child(
                    div()
                        .id(("app-forget", index))
                        .size(px(20.))
                        .flex_none()
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded(px(5.))
                        .invisible()
                        .group_hover(group, |button| button.visible())
                        .cursor_pointer()
                        .hover(|button| button.bg(style::danger().opacity(0.25)))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            cx.stop_propagation();
                            this.forget(section, Some(key.clone()), cx);
                        }))
                        .child(sized_icon("icons/trash.svg", style::muted(), 12.)),
                )
                .into_any_element(),
        );
    }
    div().flex().flex_col().children(rows).into_any_element()
}

fn edit_field(field: &Entity<InputState>, cx: &mut Context<Browser>) -> AnyElement {
    div()
        .m(px(8.))
        .h(px(28.))
        .px(px(8.))
        .flex()
        .items_center()
        .gap(px(10.))
        .rounded(px(7.))
        .bg(style::veil(0.06))
        .border_1()
        .border_color(style::accent().opacity(0.5))
        .child(div().flex_1().min_w_0().font_family(MONO).child(Input::new(field).appearance(false).cleanable(false).with_size(field_size())))
        .child(action_link("app-apply", "Salva", cx.listener(|this, _, _, cx| this.apply_app_edit(cx))))
        .child(action_link(
            "app-cancel",
            "Annulla",
            cx.listener(|this, _, _, cx| {
                if let Some(tools) = &mut this.devtools {
                    tools.app.editing = None;
                }
                cx.notify();
            }),
        ))
        .into_any_element()
}

fn action_link_id(
    id: impl Into<gpui::ElementId>,
    label: &'static str,
    on_click: impl Fn(&gpui::ClickEvent, &mut gpui::Window, &mut gpui::App) + 'static,
) -> AnyElement {
    div()
        .id(id)
        .flex_none()
        .text_size(px(11.))
        .text_color(style::accent())
        .cursor_pointer()
        .hover(|link| link.text_color(style::text()))
        .on_click(move |event, window, cx| {
            cx.stop_propagation();
            on_click(event, window, cx);
        })
        .child(label)
        .into_any_element()
}

/// The way back to a section's list.
fn back(label: String, cx: &mut Context<Browser>, to_stores: bool) -> AnyElement {
    div()
        .id("app-back")
        .px(px(12.))
        .py(px(7.))
        .flex()
        .items_center()
        .gap(px(6.))
        .cursor_pointer()
        .text_size(px(11.5))
        .text_color(style::accent())
        .hover(|link| link.text_color(style::text()))
        .on_click(cx.listener(move |this, _, _, cx| {
            if let Some(tools) = &mut this.devtools {
                if to_stores {
                    tools.app.store = None;
                    tools.app.records = None;
                } else {
                    tools.app.close();
                }
            }
            cx.notify();
        }))
        .child(sized_icon("icons/chevron-left.svg", style::accent(), 11.))
        .child(SharedString::from(label))
        .into_any_element()
}

/// A database: its stores, or a store's records.
fn database_view(app: &AppData, cx: &mut Context<Browser>) -> AnyElement {
    let db = app.open.clone().unwrap_or_default();
    if let Some(store) = &app.store {
        let rows: Vec<AnyElement> = match &app.records {
            None => vec![empty("Lettura dei record…")],
            Some(records) if records.is_empty() => vec![empty("Nessun record.")],
            Some(records) => records
                .iter()
                .map(|(key, value)| {
                    div()
                        .px(px(12.))
                        .py(px(5.))
                        .flex()
                        .gap(px(10.))
                        .border_b_1()
                        .border_color(style::veil(0.05))
                        .font_family(MONO)
                        .text_size(px(11.5))
                        .child(div().w(px(140.)).flex_none().overflow_hidden().text_ellipsis().whitespace_nowrap().text_color(style::accent()).child(SharedString::from(key.clone())))
                        .child(div().flex_1().min_w_0().child(SharedString::from(value.chars().take(600).collect::<String>())))
                        .into_any_element()
                })
                .collect(),
        };
        return div().flex().flex_col().child(back(format!("{db} · i suoi archivi"), cx, true)).child(
            div().px(px(12.)).pb(px(6.)).text_size(px(12.)).font_weight(gpui::FontWeight::SEMIBOLD).child(SharedString::from(store.clone())),
        ).children(rows).into_any_element();
    }
    let rows: Vec<AnyElement> = match &app.stores {
        None => vec![empty("Lettura del database…")],
        Some(stores) if stores.is_empty() => vec![empty("Nessun archivio.")],
        Some(stores) => stores
            .iter()
            .enumerate()
            .map(|(index, store)| {
                let name = store.name.clone();
                let mut facts = vec![format!("{} record", store.count)];
                if !store.key_path.is_empty() {
                    facts.push(format!("chiave «{}»", store.key_path));
                }
                if store.auto {
                    facts.push("chiave automatica".into());
                }
                if !store.indexes.is_empty() {
                    facts.push(format!("indici: {}", store.indexes.join(", ")));
                }
                div()
                    .id(("idb-store", index))
                    .px(px(12.))
                    .py(px(6.))
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .border_b_1()
                    .border_color(style::veil(0.05))
                    .cursor_pointer()
                    .hover(|row| row.bg(style::veil(0.03)))
                    .on_click(cx.listener(move |this, _, _, cx| this.open_store(name.clone(), cx)))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .gap(px(2.))
                            .child(div().font_family(MONO).text_size(px(11.5)).text_color(style::accent()).child(SharedString::from(store.name.clone())))
                            .child(div().text_size(px(10.5)).text_color(style::faint_text()).child(SharedString::from(facts.join(" · ")))),
                    )
                    .child(sized_icon("icons/chevron-right.svg", style::faint_text(), 11.))
                    .into_any_element()
            })
            .collect(),
    };
    div().flex().flex_col().child(back("Tutti i database".into(), cx, false)).children(rows).into_any_element()
}

/// A cache's answers.
fn cache_view(app: &AppData, cx: &mut Context<Browser>) -> AnyElement {
    let name = app.open.clone().unwrap_or_default();
    let rows: Vec<AnyElement> = match &app.entries {
        None => vec![empty("Lettura della cache…")],
        Some(entries) if entries.is_empty() => vec![empty("Nessuna risposta.")],
        Some(entries) => entries
            .iter()
            .enumerate()
            .map(|(index, entry)| {
                let group = SharedString::from(format!("cache-entry-{index}"));
                let (cache, url) = (name.clone(), entry.url.clone());
                let mut facts = vec![entry.method.clone(), entry.status.to_string()];
                if !entry.kind.is_empty() {
                    facts.push(entry.kind.split(';').next().unwrap_or_default().to_string());
                }
                if entry.size > 0 {
                    facts.push(format_size(entry.size));
                }
                div()
                    .id(("cache-entry", index))
                    .group(group.clone())
                    .px(px(12.))
                    .py(px(5.))
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .border_b_1()
                    .border_color(style::veil(0.05))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .gap(px(1.))
                            .child(div().font_family(MONO).text_size(px(11.)).overflow_hidden().whitespace_nowrap().text_ellipsis().child(SharedString::from(entry.url.clone())))
                            .child(div().text_size(px(10.5)).text_color(style::faint_text()).child(SharedString::from(facts.join(" · ")))),
                    )
                    .child(
                        div()
                            .id(("cache-forget", index))
                            .size(px(20.))
                            .flex_none()
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded(px(5.))
                            .invisible()
                            .group_hover(group, |button| button.visible())
                            .cursor_pointer()
                            .hover(|button| button.bg(style::danger().opacity(0.25)))
                            .on_click(cx.listener(move |this, _, _, _| {
                                let _ = this.page_call(format!("__sailCacheDelete({}, {})", quoted(&cache), quoted(&url)));
                            }))
                            .child(sized_icon("icons/trash.svg", style::muted(), 12.)),
                    )
                    .into_any_element()
            })
            .collect(),
    };
    div()
        .flex()
        .flex_col()
        .child(back("Tutte le cache".into(), cx, false))
        .child(div().px(px(12.)).pb(px(6.)).text_size(px(12.)).font_weight(gpui::FontWeight::SEMIBOLD).child(SharedString::from(name)))
        .children(rows)
        .into_any_element()
}

/// The manifest read in full, and whether the site can be installed.
fn manifest_view(app: &AppData, cx: &mut Context<Browser>) -> AnyElement {
    if app.manifest.is_empty() {
        return empty("La pagina non ha un manifest: non si installa come app.");
    }
    let opened = app.manifest.clone();
    let open = chip("open-manifest", "Apri il manifest", false).on_click(cx.listener(move |this, _, _, cx| this.open_tab_behind(opened.clone(), cx)));
    let Some(data) = &app.manifest_data else {
        return div()
            .p(px(14.))
            .flex()
            .flex_col()
            .gap(px(8.))
            .child(div().font_family(MONO).text_size(px(11.5)).child(SharedString::from(app.manifest.clone())))
            .child(div().text_size(px(11.5)).text_color(style::faint_text()).child("Il manifest non si legge come JSON."))
            .child(open)
            .into_any_element();
    };
    let text = |key: &str| data.get(key).and_then(Value::as_str).unwrap_or_default().to_string();
    let icons: Vec<(String, String, String)> = data
        .get("icons")
        .and_then(Value::as_array)
        .map(|icons| {
            icons
                .iter()
                .map(|icon| {
                    let field = |key: &str| icon.get(key).and_then(Value::as_str).unwrap_or_default().to_string();
                    (field("src"), field("sizes"), field("purpose"))
                })
                .collect()
        })
        .unwrap_or_default();
    let largest = icons
        .iter()
        .flat_map(|(_, sizes, _)| sizes.split_whitespace().filter_map(|size| size.split('x').next()?.parse::<u32>().ok()).collect::<Vec<_>>())
        .max()
        .unwrap_or(0);
    let display = text("display");
    let checks = [
        (!text("name").is_empty() || !text("short_name").is_empty(), "Ha un nome"),
        (!text("start_url").is_empty(), "Ha un indirizzo di partenza"),
        (matches!(display.as_str(), "standalone" | "fullscreen" | "minimal-ui"), "Si apre come app (display)"),
        (largest >= 192, "Un'icona di almeno 192 px"),
        (largest >= 512, "Un'icona di almeno 512 px"),
        (app.secure, "Su una connessione sicura"),
        (!app.workers.is_empty(), "Un service worker registrato"),
    ];
    let row = |label: &'static str, value: String| -> AnyElement {
        div()
            .py(px(3.))
            .flex()
            .gap(px(10.))
            .border_b_1()
            .border_color(style::veil(0.04))
            .text_size(px(11.5))
            .child(div().w(px(120.)).flex_none().text_color(style::faint_text()).child(label))
            .child(div().flex_1().min_w_0().font_family(MONO).child(SharedString::from(if value.is_empty() { "—".to_string() } else { value })))
            .into_any_element()
    };
    let color_row = |label: &'static str, value: String| -> AnyElement {
        div()
            .py(px(3.))
            .flex()
            .items_center()
            .gap(px(10.))
            .border_b_1()
            .border_color(style::veil(0.04))
            .text_size(px(11.5))
            .child(div().w(px(120.)).flex_none().text_color(style::faint_text()).child(label))
            .children(css_hex(&value).map(|color| div().size(px(11.)).rounded(px(3.)).border_1().border_color(style::veil(0.3)).bg(color)))
            .child(div().font_family(MONO).child(SharedString::from(if value.is_empty() { "—".to_string() } else { value })))
            .into_any_element()
    };
    div()
        .p(px(10.))
        .flex()
        .flex_col()
        .gap(px(10.))
        .child(card(
            "Installabile",
            checks
                .into_iter()
                .map(|(ok, label)| {
                    div()
                        .flex()
                        .items_center()
                        .gap(px(8.))
                        .py(px(1.))
                        .text_size(px(12.))
                        .child(div().w(px(12.)).text_color(if ok { hsla(150. / 360., 0.55, 0.60, 1.) } else { style::danger() }).child(if ok { "✓" } else { "✕" }))
                        .child(label)
                        .into_any_element()
                })
                .collect(),
        ))
        .child(card(
            "Identità",
            vec![
                row("name", text("name")),
                row("short_name", text("short_name")),
                row("description", text("description")),
                row("start_url", text("start_url")),
                row("scope", text("scope")),
                row("display", display.clone()),
                row("orientation", text("orientation")),
                color_row("theme_color", text("theme_color")),
                color_row("background_color", text("background_color")),
            ],
        ))
        .child(card(
            "Icone",
            if icons.is_empty() {
                vec![div().text_size(px(11.5)).text_color(style::faint_text()).child("Nessuna icona.").into_any_element()]
            } else {
                icons
                    .into_iter()
                    .map(|(src, sizes, purpose)| {
                        div()
                            .py(px(2.))
                            .flex()
                            .gap(px(8.))
                            .text_size(px(11.))
                            .child(div().w(px(80.)).flex_none().font_family(MONO).child(SharedString::from(sizes)))
                            .child(div().flex_1().min_w_0().overflow_hidden().whitespace_nowrap().text_ellipsis().font_family(MONO).text_color(style::muted()).child(SharedString::from(src)))
                            .when(!purpose.is_empty(), |line| line.child(small_badge(purpose, style::faint_text())))
                            .into_any_element()
                    })
                    .collect()
            },
        ))
        .child(open)
        .into_any_element()
}

/// `#rgb` or `#rrggbb`, for a swatch.
fn css_hex(value: &str) -> Option<gpui::Hsla> {
    let hex = value.trim().strip_prefix('#')?;
    let full = match hex.len() {
        3 => hex.chars().flat_map(|c| [c, c]).collect::<String>(),
        6 => hex.to_string(),
        _ => return None,
    };
    let number = u32::from_str_radix(&full, 16).ok()?;
    Some(gpui::rgb(number).into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_application() {
        let mut app = AppData::default();
        app.take(&serde_json::json!({"local": [["a", "1"]], "usage": 2048, "quota": 1_000_000, "secure": true, "origin": "https://a.it",
            "manifest": "https://a.it/m.json", "manifestData": {"name": "A", "icons": [{"src": "i.png", "sizes": "512x512"}]}}));
        assert_eq!(app.local.len(), 1);
        assert_eq!(app.usage, Some(2048));
        assert!(app.manifest_data.is_some());
        app.open = Some("db".into());
        app.take_stores(&serde_json::json!({"db": "db", "stores": [{"name": "s", "keyPath": "id", "auto": false, "indexes": ["by"], "count": 3}]}));
        assert_eq!(app.stores.as_ref().map(Vec::len), Some(1));
        app.store = Some("s".into());
        app.take_records(&serde_json::json!({"db": "db", "store": "s", "records": [["1", "{a: 1}"]]}));
        assert_eq!(app.records.as_ref().map(Vec::len), Some(1));
        assert!(css_hex("#0af").is_some());
        assert_eq!(Section::named("index"), Some(Section::IndexedDb));
    }
}
