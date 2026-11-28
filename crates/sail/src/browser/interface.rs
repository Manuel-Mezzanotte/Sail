//! What Sail adds to a page: its article to read in peace, a translation,
//! the user's Boost for the site, and the site as an app of the Dock.

use std::path::PathBuf;

use futures::channel::oneshot;
use gpui::{Context, Window};
use sail_core::sites::site_of;

use super::{AddToDock, Browser, EditBoost, Place, ReaderMode, Tab, TranslatePage};
use crate::paths;

/// A site's Boost files: its style and its script.
fn boost_files(site: &str) -> (PathBuf, PathBuf) {
    let dir = paths::data_subdir("boosts");
    (dir.join(format!("{site}.css")), dir.join(format!("{site}.js")))
}

impl Browser {
    /// «Lettura semplificata»: the page's article, alone, in a new tab.
    pub(super) fn on_reader_mode(&mut self, _: &ReaderMode, window: &mut Window, cx: &mut Context<Self>) {
        let Some(tab) = self.active_tab() else { return };
        let Some(web) = tab.web.clone() else { return };
        let base = tab.url.clone();
        let (sender, receiver) = oneshot::channel();
        let sender = std::cell::RefCell::new(Some(sender));
        web.reader(move |article| {
            if let Some(sender) = sender.borrow_mut().take() {
                let _ = sender.send(article);
            }
        });
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Some((title, byline, content))) = receiver.await else { return };
            let _ = this.update_in(cx, |browser, window, cx| {
                let place = Place::Space(browser.current_space().id);
                let mut tab = Tab::new(sail_core::new_tab_id(), place);
                tab.title = title.clone();
                let id = tab.id;
                let first = browser.tabs.iter().position(|other| other.place == place).unwrap_or(browser.tabs.len());
                browser.tabs.insert(first, tab);
                browser.activate(Some(id), window, cx);
                if let Some(web) = browser.tab(id).and_then(|tab| tab.web.clone()) {
                    web.show_article(&title, &byline, &content, &base);
                }
            });
        })
        .detach();
    }

    /// «Traduci in italiano», through Google's translation of the page.
    pub(super) fn on_translate_page(&mut self, _: &TranslatePage, window: &mut Window, cx: &mut Context<Self>) {
        let Some(url) = self.active_tab().map(|tab| tab.url.clone()).filter(|url| url.starts_with("http")) else {
            return;
        };
        let encoded: String = url::form_urlencoded::byte_serialize(url.as_bytes()).collect();
        self.load_url(format!("https://translate.google.com/translate?sl=auto&tl=it&u={encoded}"), window, cx);
    }

    /// «Boost»: the site's own style and script, files the user edits;
    /// made the first time, then opened in TextEdit.
    pub(super) fn on_edit_boost(&mut self, _: &EditBoost, _: &mut Window, _: &mut Context<Self>) {
        let Some(site) = self.active_tab().and_then(|tab| site_of(&tab.url)) else { return };
        let (css, script) = boost_files(&site);
        if !css.exists() {
            let _ = std::fs::write(
                &css,
                format!("/* Boost di {site}: lo stile qui sotto vale per ogni pagina del sito.\n   Esempio: body {{ font-size: 18px; }} */\n"),
            );
        }
        if !script.exists() {
            let _ = std::fs::write(
                &script,
                format!("// Boost di {site}: questo script gira in ogni pagina del sito, quando ha finito di caricare.\n"),
            );
        }
        platform::files::edit_text(&[&css, &script]);
    }

    /// Gives a page that finished loading its site's Boost, once.
    pub(super) fn apply_boost(&mut self, id: super::TabId) {
        let Some(tab) = self.tab(id) else { return };
        if tab.loading || tab.boosted == tab.url {
            return;
        }
        let Some(site) = site_of(&tab.url) else { return };
        let (css, script) = boost_files(&site);
        let css = std::fs::read_to_string(css).unwrap_or_default();
        let script = std::fs::read_to_string(script).unwrap_or_default();
        let web = tab.web.clone();
        let url = tab.url.clone();
        if let Some(tab) = self.tab_mut(id) {
            tab.boosted = url;
        }
        let worth = |text: &str| text.lines().any(|line| {
            let line = line.trim();
            !line.is_empty() && !line.starts_with("//") && !line.starts_with("/*") && !line.ends_with("*/")
        });
        if let Some(web) = web.filter(|_| worth(&css) || worth(&script)) {
            web.apply_boost(&css, &script);
        }
    }

    /// «Aggiungi al Dock»: a small app that opens the site in Sail, with its
    /// icon, made by the system's crate; the Finder shows it, to drag to the
    /// Dock.
    pub(super) fn on_add_to_dock(&mut self, _: &AddToDock, _: &mut Window, cx: &mut Context<Self>) {
        let Some(tab) = self.active_tab().filter(|tab| tab.opened()) else { return };
        let Some(site) = site_of(&tab.url) else { return };
        let name: String = tab
            .label()
            .chars()
            .filter(|character| !matches!(character, '/' | ':' | '\\'))
            .take(40)
            .collect();
        let icon = crate::services::Favicons::for_page(cx, &tab.url);
        if let Some(app) = platform::system::add_site_app(name.trim(), &site, &tab.url, icon.as_deref()) {
            platform::files::reveal(&app);
        }
    }
}
