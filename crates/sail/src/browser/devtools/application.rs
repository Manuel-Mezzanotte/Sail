//! The tools' application: what the site keeps on this Mac. Its sections
//! on the left with their counts, their contents on the right, each item
//! deletable, and the site's whole data at once at the bottom.

use gpui::{
    AnyElement, Context, InteractiveElement, IntoElement, ParentElement, SharedString, StatefulInteractiveElement,
    Styled, div, prelude::*, px,
};
use serde_json::Value;

use super::{Browser, MONO, chip, empty, small_badge};
use crate::style;
use crate::widgets::sized_icon;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Section {
    #[default]
    Local,
    Session,
    Cookies,
    IndexedDb,
    Caches,
    Workers,
    Manifest,
}

impl Section {
    const ALL: [Section; 7] =
        [Section::Local, Section::Session, Section::Cookies, Section::IndexedDb, Section::Caches, Section::Workers, Section::Manifest];

    fn label(self) -> &'static str {
        match self {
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
            Section::Local | Section::Session => "icons/database.svg",
            Section::Cookies => "icons/cookie.svg",
            Section::IndexedDb => "icons/layers.svg",
            Section::Caches => "icons/archive.svg",
            Section::Workers => "icons/cpu.svg",
            Section::Manifest => "icons/file-text.svg",
        }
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
    pub loaded: bool,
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
            Section::Manifest => &[],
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
        self.loaded = true;
    }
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
        let quoted = |text: &str| serde_json::to_string(text).unwrap_or_default();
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
            Section::Manifest => {}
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
        sail_webkit::system::clear_site_data(profile.as_deref(), &site, move || {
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

    pub(super) fn render_application(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let tools = self.devtools.as_ref().expect("open");
        let app = &tools.app;
        let section = app.section;
        let nav = Section::ALL.map(|id| {
            let chosen = section == id;
            let count = if id == Section::Manifest { usize::from(!app.manifest.is_empty()) } else { app.items(id).len() };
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
                .on_click(cx.listener(move |this, _, _, cx| {
                    if let Some(tools) = &mut this.devtools {
                        tools.app.section = id;
                    }
                    cx.notify();
                }))
                .child(sized_icon(id.icon(), if chosen { style::accent() } else { style::muted() }, 13.))
                .child(div().flex_1().text_size(px(12.)).text_color(if chosen { style::text() } else { style::muted() }).child(id.label()))
                .when(count > 0, |row| row.child(div().text_size(px(10.5)).text_color(style::faint_text()).child(SharedString::from(count.to_string()))))
        });
        let items = app.items(section).to_vec();
        let content: AnyElement = if section == Section::Manifest {
            if app.manifest.is_empty() {
                empty("La pagina non ha un manifest: non si installa come app.")
            } else {
                let opened = app.manifest.clone();
                div()
                    .p(px(14.))
                    .flex()
                    .flex_col()
                    .gap(px(8.))
                    .child(div().font_family(MONO).text_size(px(11.5)).child(SharedString::from(app.manifest.clone())))
                    .child(
                        chip("open-manifest", "Apri il manifest", false)
                            .on_click(cx.listener(move |this, _, _, cx| this.open_tab_behind(opened.clone(), cx))),
                    )
                    .into_any_element()
            }
        } else if items.is_empty() {
            empty(if app.loaded { "Vuoto." } else { "Lettura…" })
        } else {
            div()
                .flex()
                .flex_col()
                .children(items.into_iter().enumerate().map(|(index, item)| {
                    let group = SharedString::from(format!("app-item-{index}"));
                    let key = item.key.clone();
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
                                .on_click(cx.listener(move |this, _, _, cx| this.forget(section, Some(key.clone()), cx)))
                                .child(sized_icon("icons/trash.svg", style::muted(), 12.)),
                        )
                }))
                .into_any_element()
        };
        let can_clear = section != Section::Manifest && !app.items(section).is_empty();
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
                                Section::Cookies => "Dal deposito di Sail: anche quelli HttpOnly, che la pagina non vede.",
                                Section::Workers => "Annullare la registrazione ferma il worker al prossimo caricamento.",
                                _ => "Passa sopra una voce per cancellarla.",
                            })),
                    ),
            )
            .into_any_element()
    }
}
