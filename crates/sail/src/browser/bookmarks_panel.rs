//! The bookmarks' panel (⇧⌘B): the page in view to keep, the folders that
//! open and close, the pages in them; a right click moves, renames or
//! takes away.

use gpui::{
    AnyElement, ClipboardItem, Context, InteractiveElement, IntoElement, ParentElement, SharedString,
    StatefulInteractiveElement, Styled, Window, div, prelude::*, px,
};
use gpui_component::input::Input;
use gpui_component::native_menu::NativeMenu;

use super::day_panel::{Naming, card_div, header_button};
use super::{Browser, DayCommand};
use crate::bookmarks::{self, Bookmark};
use crate::services::Favicons;
use crate::style;
use crate::widgets::{pretty_url, site_icon, sized_icon, tip};

impl Browser {
    pub(super) fn bookmarks_header(&self, cx: &mut Context<Self>) -> AnyElement {
        let title = div()
            .text_size(px(15.))
            .font_weight(gpui::FontWeight::SEMIBOLD)
            .child("Segnalibri")
            .into_any_element();
        let search = header_button("bookmarks-search", "icons/search.svg", self.day.searching)
            .tooltip(tip("Cerca"))
            .on_click(cx.listener(|this, _, window, cx| {
                this.day.searching = !this.day.searching;
                if let Some(inputs) = &this.day_inputs {
                    let search = inputs.search.clone();
                    let searching = this.day.searching;
                    search.update(cx, |search, cx| {
                        search.set_value("", window, cx);
                        if searching {
                            search.focus(window, cx);
                        }
                    });
                }
                cx.notify();
            }))
            .into_any_element();
        let folder = header_button("bookmarks-folder", "icons/folder-plus.svg", false)
            .tooltip(tip("Nuova cartella"))
            .on_click(cx.listener(|this, _, window, cx| this.ask_name(Naming::Folder(None), window, cx)))
            .into_any_element();
        self.panel_header(title, vec![search, folder], cx)
    }

    pub(super) fn render_bookmarks(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let mut rows: Vec<AnyElement> = Vec::new();
        if self.day.searching
            && let Some(inputs) = &self.day_inputs
        {
            rows.push(
                card_div()
                    .mb(px(6.))
                    .h(px(32.))
                    .px(px(10.))
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .text_size(px(13.))
                    .child(sized_icon("icons/search.svg", style::muted(), 13.))
                    .child(div().flex_1().child(Input::new(&inputs.search).appearance(false).cleanable(false)))
                    .into_any_element(),
            );
        }
        // The page in view, to keep with a click.
        if let Some(tab) = self.active_tab().filter(|tab| tab.opened())
            && tab.url.starts_with("http")
            && bookmarks::find(&tab.url, cx).is_none()
        {
            let (url, title) = (tab.url.clone(), tab.label().to_string());
            rows.push(
                card_div()
                    .id("bookmark-this")
                    .mb(px(8.))
                    .h(px(40.))
                    .px(px(10.))
                    .flex()
                    .items_center()
                    .gap(px(9.))
                    .cursor_pointer()
                    .hover(|row| row.bg(style::veil(0.10)))
                    .on_click(cx.listener(move |_, _, _, cx| bookmarks::add(&url, &title, cx)))
                    .child(sized_icon("icons/bookmark-plus.svg", style::accent(), 15.))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .text_ellipsis()
                            .text_size(px(12.5))
                            .child(SharedString::from(tab.label().to_string())),
                    )
                    .child(div().text_size(px(11.)).text_color(style::faint_text()).child(crate::widgets::keys("⇧⌘D")))
                    .into_any_element(),
            );
        }
        let words: Vec<String> = match (&self.day_inputs, self.day.searching) {
            (Some(inputs), true) => {
                inputs.search.read(cx).value().to_lowercase().split_whitespace().map(str::to_string).collect()
            }
            _ => Vec::new(),
        };
        let matches = |bookmark: &Bookmark| {
            let text = format!("{} {}", bookmark.title, bookmark.url).to_lowercase();
            words.iter().all(|word| text.contains(word))
        };
        let all: Vec<Bookmark> = bookmarks::all(cx).into_iter().filter(|bookmark| matches(bookmark)).collect();
        for folder in bookmarks::folders(cx) {
            let inside: Vec<&Bookmark> = all.iter().filter(|bookmark| bookmark.folder.as_ref() == Some(&folder)).collect();
            if !words.is_empty() && inside.is_empty() {
                continue;
            }
            // While searching every folder is open.
            let open = !words.is_empty() || !self.day.closed_folders.contains(&folder);
            rows.push(self.render_folder_row(&folder, inside.len(), open, cx));
            if open {
                for bookmark in inside {
                    rows.push(self.render_bookmark(bookmark, true, cx));
                }
            }
        }
        for bookmark in all.iter().filter(|bookmark| bookmark.folder.is_none()) {
            rows.push(self.render_bookmark(bookmark, false, cx));
        }
        rows
    }

    fn render_folder_row(&self, folder: &str, count: usize, open: bool, cx: &mut Context<Self>) -> AnyElement {
        let name = folder.to_string();
        let menu_name = folder.to_string();
        div()
            .id(SharedString::from(format!("bookmark-folder-{folder}")))
            .mt(px(2.))
            .h(px(32.))
            .px(px(6.))
            .flex()
            .items_center()
            .gap(px(7.))
            .rounded(px(8.))
            .cursor_pointer()
            .hover(|row| row.bg(style::veil(0.05)))
            .on_click(cx.listener(move |this, _, _, cx| {
                if !this.day.closed_folders.remove(&name) {
                    this.day.closed_folders.insert(name.clone());
                }
                cx.notify();
            }))
            .on_mouse_down(
                gpui::MouseButton::Right,
                cx.listener(move |this, event: &gpui::MouseDownEvent, window, cx| {
                    window.focus(&this.focus, cx);
                    NativeMenu::new()
                        .menu("Rinomina…", Box::new(DayCommand(format!("folder-rename:{menu_name}"))))
                        .menu("Togli la cartella", Box::new(DayCommand(format!("folder-remove:{menu_name}"))))
                        .show(event.position, window, cx);
                }),
            )
            .child(sized_icon(
                if open { "icons/chevron-down.svg" } else { "icons/chevron-right.svg" },
                style::faint_text(),
                12.,
            ))
            .child(sized_icon(if open { "icons/folder-open.svg" } else { "icons/folder.svg" }, style::muted(), 14.))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .text_ellipsis()
                    .text_size(px(13.))
                    .child(SharedString::from(folder.to_string())),
            )
            .child(div().text_size(px(11.)).text_color(style::faint_text()).child(SharedString::from(count.to_string())))
            .into_any_element()
    }

    fn render_bookmark(&self, bookmark: &Bookmark, inside: bool, cx: &mut Context<Self>) -> AnyElement {
        let id = bookmark.id;
        let url = bookmark.url.clone();
        let here = self.active_tab().is_some_and(|tab| tab.url.trim_end_matches('/') == bookmark.url.trim_end_matches('/'));
        div()
            .id(("bookmark", id as usize))
            .when(inside, |row| row.ml(px(18.)))
            .mt(px(1.))
            .min_h(px(34.))
            .px(px(8.))
            .py(px(4.))
            .flex()
            .items_center()
            .gap(px(9.))
            .rounded(px(8.))
            .cursor_pointer()
            .when(here, |row| row.bg(style::veil(0.08)))
            .hover(|row| row.bg(style::veil(0.05)))
            .on_click(cx.listener(move |this, _, window, cx| this.open_link(url.clone(), window, cx)))
            .on_mouse_down(
                gpui::MouseButton::Right,
                cx.listener(move |this, event: &gpui::MouseDownEvent, window, cx| {
                    this.show_bookmark_menu(id, event.position, window, cx);
                }),
            )
            .child(div().size(px(16.)).flex_none().child(site_icon(Favicons::for_page(cx, &bookmark.url), style::faint())))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .text_ellipsis()
                            .text_size(px(13.))
                            .child(SharedString::from(bookmark.title.clone())),
                    )
                    .child(
                        div()
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .text_ellipsis()
                            .text_size(px(11.))
                            .text_color(style::faint_text())
                            .child(SharedString::from(pretty_url(&bookmark.url))),
                    ),
            )
            .into_any_element()
    }

    fn show_bookmark_menu(&mut self, id: u64, position: gpui::Point<gpui::Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        let Some(bookmark) = bookmarks::get(id, cx) else { return };
        let mut folders = NativeMenu::new().menu_with_check(
            "Nessuna cartella",
            bookmark.folder.is_none(),
            Box::new(DayCommand(format!("bm-move:{id}:"))),
        );
        for folder in bookmarks::folders(cx) {
            folders = folders.menu_with_check(
                folder.clone(),
                bookmark.folder.as_ref() == Some(&folder),
                Box::new(DayCommand(format!("bm-move:{id}:{folder}"))),
            );
        }
        folders = folders.separator().menu("Nuova cartella…", Box::new(DayCommand(format!("bm-new-folder:{id}"))));
        window.focus(&self.focus, cx);
        NativeMenu::new()
            .menu("Apri in una nuova scheda", Box::new(DayCommand(format!("bm-open:{id}"))))
            .menu("Apri qui", Box::new(DayCommand(format!("bm-here:{id}"))))
            .menu("Copia l'indirizzo", Box::new(DayCommand(format!("bm-copy:{id}"))))
            .submenu("Sposta in", folders)
            .separator()
            .menu("Togli dai segnalibri", Box::new(DayCommand(format!("bm-remove:{id}"))))
            .show(position, window, cx);
    }

    /// The bookmarks' commands from their menus.
    pub(super) fn bookmark_command(&mut self, verb: &str, argument: &str, window: &mut Window, cx: &mut Context<Self>) {
        let (id, rest) = argument.split_once(':').unwrap_or((argument, ""));
        let bookmark = id.parse().ok().and_then(|id| bookmarks::get(id, cx));
        match (verb, bookmark) {
            ("bm-open", Some(bookmark)) => {
                self.open_tab(Some(bookmark.url), window, cx);
                self.focus_page(window, cx);
            }
            ("bm-here", Some(bookmark)) => self.load_url(bookmark.url, window, cx),
            ("bm-copy", Some(bookmark)) => cx.write_to_clipboard(ClipboardItem::new_string(bookmark.url)),
            ("bm-move", Some(bookmark)) => {
                bookmarks::move_to(bookmark.id, (!rest.is_empty()).then(|| rest.to_string()), cx);
            }
            ("bm-new-folder", Some(bookmark)) => self.ask_name(Naming::Folder(Some(bookmark.id)), window, cx),
            ("bm-remove", Some(bookmark)) => bookmarks::remove(bookmark.id, cx),
            ("folder-rename", _) => self.ask_name(Naming::Rename(argument.to_string()), window, cx),
            ("folder-remove", _) => bookmarks::remove_folder(argument, cx),
            _ => {}
        }
    }

    /// ⇧⌘D: keeps the page in view among the bookmarks, or lets it go.
    pub(super) fn on_toggle_bookmark(&mut self, _: &super::ToggleBookmark, _: &mut Window, cx: &mut Context<Self>) {
        let Some(tab) = self.active_tab().filter(|tab| tab.opened() && tab.url.starts_with("http")) else { return };
        let (url, title) = (tab.url.clone(), tab.label().to_string());
        bookmarks::toggle(&url, &title, cx);
        cx.notify();
    }

    /// ⇧⌘B: the bookmarks' panel.
    pub(super) fn on_show_bookmarks(&mut self, _: &super::ShowBookmarks, window: &mut Window, cx: &mut Context<Self>) {
        self.toggle_day_panel(super::day_panel::DayPanel::Bookmarks, window, cx);
    }
}
