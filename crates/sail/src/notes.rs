//! Notes in Markdown, each a file of the author's in the `notes` folder of
//! Sail's data: the list in the sidebar, the editor over the page.

use std::path::PathBuf;
use std::time::{Duration, SystemTime};

use gpui::{
    AnyWindowHandle, App, AppContext, Context, Entity, FocusHandle, InteractiveElement, IntoElement,
    KeyDownEvent, MouseButton, ParentElement, Render, SharedString, StatefulInteractiveElement, Styled,
    Subscription, Task, WeakEntity, Window, div, prelude::*, px,
};
use gpui_component::input::{InputEvent, Textarea, TextareaState};

use crate::browser::Browser;
use crate::paths;
use crate::style;
use crate::widgets::{icon, tip};

/// How long the editor waits after the last key before writing.
const SAVE_AFTER: Duration = Duration::from_millis(600);

/// A note of the folder.
#[derive(Clone, Debug)]
pub struct Note {
    pub path: PathBuf,
    pub title: String,
    /// The first words after the title.
    pub preview: String,
    pub modified: SystemTime,
}

pub fn folder() -> PathBuf {
    paths::data_subdir("notes")
}

/// The note's title: its first line, without the Markdown marks.
pub fn title_of(text: &str) -> String {
    let line = text.lines().map(str::trim).find(|line| !line.is_empty()).unwrap_or_default();
    let title = line.trim_start_matches('#').trim();
    if title.is_empty() { "Nota senza titolo".into() } else { title.chars().take(80).collect() }
}

fn preview_of(text: &str) -> String {
    text.lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .skip(1)
        .take(2)
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .take(120)
        .collect()
}

/// The notes, the last changed first.
pub fn list() -> Vec<Note> {
    let Ok(entries) = std::fs::read_dir(folder()) else { return Vec::new() };
    let mut notes: Vec<Note> = entries
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.extension().is_some_and(|extension| extension == "md"))
        .filter_map(|path| {
            let text = std::fs::read_to_string(&path).ok()?;
            // A note left empty, as a new one is before its first word.
            if text.trim().trim_start_matches('#').trim().is_empty() {
                return None;
            }
            let modified = std::fs::metadata(&path).and_then(|meta| meta.modified()).ok()?;
            Some(Note { title: title_of(&text), preview: preview_of(&text), modified, path })
        })
        .collect();
    notes.sort_by_key(|note| std::cmp::Reverse(note.modified));
    notes
}

/// A new empty note, named after now.
pub fn create() -> PathBuf {
    let now = crate::clock::now();
    let name = format!(
        "Nota {:04}-{:02}-{:02} {:02}.{:02}.{:02}.md",
        now.year, now.month, now.day, now.hour, now.minute, now.second
    );
    let path = folder().join(name);
    let _ = std::fs::write(&path, "# ");
    path
}

/// When a note was last changed, in words: «oggi 15:30», «ven 20 nov».
pub fn when(modified: SystemTime) -> String {
    let seconds = modified.duration_since(SystemTime::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or_default();
    let then = crate::clock::at(seconds);
    let now = crate::clock::now();
    let date = sail_core::day::Date::new(then.year, then.month, then.day);
    if then.day_key() == now.day_key() {
        format!("oggi {}", then.clock())
    } else {
        date.short()
    }
}

/// The editor of a note, in its window over the page.
pub struct NoteEditor {
    browser: WeakEntity<Browser>,
    parent: AnyWindowHandle,
    path: PathBuf,
    input: Entity<TextareaState>,
    focus: FocusHandle,
    /// The Markdown shown as it reads, rather than its text.
    preview: bool,
    saving: Option<Task<()>>,
    was_active: bool,
    closed: bool,
    _subscriptions: Vec<Subscription>,
}

impl NoteEditor {
    pub fn new(
        browser: WeakEntity<Browser>,
        parent: AnyWindowHandle,
        path: PathBuf,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let text = std::fs::read_to_string(&path).unwrap_or_default();
        let input = cx.new(|cx| {
            TextareaState::new(window, cx)
                .placeholder("# Titolo\n\nScrivi in Markdown…")
                .default_value(text)
        });
        let subscriptions = vec![
            cx.subscribe_in(&input, window, |this, _, event: &InputEvent, _, cx| {
                if matches!(event, InputEvent::Change) {
                    this.schedule_save(cx);
                }
            }),
            cx.observe_window_activation(window, |this, window, cx| {
                if window.is_window_active() {
                    this.was_active = true;
                } else if this.was_active {
                    this.close(false, window, cx);
                }
            }),
        ];
        input.update(cx, |input, cx| input.focus(window, cx));
        Self {
            browser,
            parent,
            path,
            input,
            focus: cx.focus_handle(),
            preview: false,
            saving: None,
            was_active: false,
            closed: false,
            _subscriptions: subscriptions,
        }
    }

    fn text(&self, cx: &App) -> String {
        self.input.read(cx).value().to_string()
    }

    fn schedule_save(&mut self, cx: &mut Context<Self>) {
        self.saving = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(SAVE_AFTER).await;
            let _ = this.update(cx, |this, cx| this.save(cx));
        }));
    }

    fn save(&mut self, cx: &mut Context<Self>) {
        self.saving = None;
        let text = self.text(cx);
        if std::fs::read_to_string(&self.path).ok().as_deref() != Some(text.as_str()) {
            let _ = paths::write_atomically(&self.path, text.as_bytes());
        }
    }

    /// Writes the note and closes; an empty note is not kept.
    fn close(&mut self, give_back: bool, window: &mut Window, cx: &mut Context<Self>) {
        if std::mem::replace(&mut self.closed, true) {
            return;
        }
        let text = self.text(cx);
        if text.trim().trim_start_matches('#').trim().is_empty() {
            let _ = std::fs::remove_file(&self.path);
        } else {
            self.save(cx);
        }
        window.remove_window();
        let browser = self.browser.clone();
        let _ = self.parent.update(cx, |_, window, cx| {
            if give_back {
                window.activate_window();
            }
            if let Some(browser) = browser.upgrade() {
                browser.update(cx, |browser, cx| browser.note_closed(cx));
            }
        });
    }

    fn delete(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // To the Trash, never gone for good.
        sail_webkit::system::move_to_trash(&self.path);
        self.input.update(cx, |input, cx| input.set_value("", window, cx));
        self.close(true, window, cx);
    }

    fn on_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let keys = &event.keystroke;
        if keys.key == "escape" {
            self.close(true, window, cx);
        } else if keys.key == "p" && keys.modifiers.platform && keys.modifiers.shift {
            self.toggle_preview(window, cx);
        }
    }

    fn toggle_preview(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.preview = !self.preview;
        if self.preview {
            self.save(cx);
            window.focus(&self.focus, cx);
        } else {
            self.input.update(cx, |input, cx| input.focus(window, cx));
        }
        cx.notify();
    }
}

fn header_button(id: &'static str, path: &'static str, on: bool) -> gpui::Stateful<gpui::Div> {
    div()
        .id(id)
        .size(px(28.))
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(7.))
        .cursor_pointer()
        .when(on, |button| button.bg(style::veil(0.10)))
        .hover(|button| button.bg(style::veil(0.08)))
        .child(icon(path, if on { style::text() } else { style::muted() }))
}

impl Render for NoteEditor {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let text = self.text(cx);
        let title: SharedString = title_of(&text).into();
        let mut card = style::color(style::PANEL);
        card.a = 1.;
        div()
            .id("note-editor")
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::on_key))
            .size_full()
            .p(px(14.))
            .text_color(style::text())
            .child(
                div()
                    .size_full()
                    .flex()
                    .flex_col()
                    .rounded(px(14.))
                    .bg(card)
                    .border_1()
                    .border_color(style::veil(0.10))
                    .shadow_2xl()
                    .overflow_hidden()
                    .child(
                        div()
                            .h(px(48.))
                            .flex_none()
                            .flex()
                            .items_center()
                            .gap(px(4.))
                            .pl(px(18.))
                            .pr(px(10.))
                            .border_b_1()
                            .border_color(style::veil(0.07))
                            .child(icon("icons/file-text.svg", style::muted()))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .ml(px(6.))
                                    .overflow_hidden()
                                    .whitespace_nowrap()
                                    .text_ellipsis()
                                    .text_size(px(14.))
                                    .font_weight(gpui::FontWeight::SEMIBOLD)
                                    .child(title),
                            )
                            .child(
                                header_button("note-preview", "icons/book-open.svg", self.preview)
                                    .tooltip(tip(if self.preview { "Modifica   ⇧⌘P" } else { "Anteprima   ⇧⌘P" }))
                                    .on_click(cx.listener(|this, _, window, cx| this.toggle_preview(window, cx))),
                            )
                            .child(
                                header_button("note-reveal", "icons/folder-open.svg", false)
                                    .tooltip(tip("Mostra nel Finder"))
                                    .on_click(cx.listener(|this, _, _, _| crate::downloads::reveal(&this.path))),
                            )
                            .child(
                                header_button("note-delete", "icons/trash.svg", false)
                                    .tooltip(tip("Sposta nel Cestino"))
                                    .on_click(cx.listener(|this, _, window, cx| this.delete(window, cx))),
                            )
                            .child(
                                header_button("note-close", "icons/x.svg", false)
                                    .tooltip(tip("Chiudi   Esc"))
                                    .on_click(cx.listener(|this, _, window, cx| this.close(true, window, cx))),
                            ),
                    )
                    .child(if self.preview {
                        div()
                            .id("note-preview-body")
                            .flex_1()
                            .min_h_0()
                            .overflow_y_scroll()
                            .px(px(28.))
                            .py(px(20.))
                            .text_size(px(14.5))
                            .child(gpui_component::text::TextView::markdown("note-markdown", text))
                            .into_any_element()
                    } else {
                        div()
                            .flex_1()
                            .min_h_0()
                            .px(px(18.))
                            .py(px(12.))
                            .text_size(px(14.5))
                            .child(Textarea::new(&self.input).appearance(false).h(gpui::relative(1.)))
                            .into_any_element()
                    })
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation()),
            )
    }
}
