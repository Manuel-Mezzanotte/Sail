//! The notes in their panel beside the page: the list, and a note written
//! formatted in place. Each title, paragraph, item, quote or piece of code
//! is a block (`sail_core::note_blocks`) drawn as it reads; a click shows
//! that block's Markdown to write in, Enter goes on to the next one.

use std::path::PathBuf;
use std::time::Duration;

use gpui::{
    AnyElement, Context, HighlightStyle, InteractiveElement, InteractiveText, IntoElement, ParentElement,
    SharedString, StatefulInteractiveElement, StyledText, Styled, Task, Window, div, prelude::*, px,
};
use gpui_component::input::{Backspace, Enter, Escape, MoveDown, MoveUp, Position, Textarea};
use sail_core::note_blocks::{self, Kind};

use super::Browser;
use super::day_panel::{DayPanel, header_button};
use crate::widgets::{sized_icon, tip};
use crate::{notes, paths, style};

/// How long after the last key the note is written.
const SAVE_AFTER: Duration = Duration::from_millis(600);
/// The sidebar is at least this wide while a note is open in it.
pub const NOTE_WIDTH: f32 = 340.;
const MONO: &str = "Menlo";

/// A note open in its panel.
pub struct OpenNote {
    pub path: PathBuf,
    pub blocks: Vec<String>,
    /// The block being written.
    pub editing: Option<usize>,
    /// Something was written: only then is the file written again, so a
    /// note only read keeps its own spacing.
    changed: bool,
    saving: Option<Task<()>>,
}

impl OpenNote {
    fn text(&self) -> String {
        let kept: Vec<String> = self.blocks.iter().filter(|block| !block.trim().is_empty()).cloned().collect();
        note_blocks::join(&kept)
    }
}

/// Where the caret goes in a block: at its start, at its end, or after so
/// many bytes.
#[derive(Clone, Copy)]
enum Caret {
    Start,
    End,
    At(usize),
}

/// The line and column (in UTF-16 units, as the field counts them) of a
/// byte of the text.
fn position_of(text: &str, offset: usize) -> Position {
    let before = &text[..offset.min(text.len())];
    let line = before.matches('\n').count();
    let column = before.rsplit('\n').next().unwrap_or_default().encode_utf16().count();
    Position::new(line as u32, column as u32)
}

impl Browser {
    // MARK: Header and list

    pub(super) fn notes_header(&self, cx: &mut Context<Self>) -> AnyElement {
        match &self.day.note {
            Some(note) => {
                let title = notes::title_of(&note.text());
                let back = div()
                    .id("note-back")
                    .flex()
                    .items_center()
                    .gap(px(2.))
                    .ml(px(-6.))
                    .min_w_0()
                    .cursor_pointer()
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.close_note(cx);
                        window.focus(&this.focus, cx);
                        cx.notify();
                    }))
                    .child(sized_icon("icons/chevron-left.svg", style::muted(), 16.))
                    .child(
                        div()
                            .min_w_0()
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .text_ellipsis()
                            .text_size(px(14.))
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .child(SharedString::from(title)),
                    )
                    .into_any_element();
                let reveal = header_button("note-reveal", "icons/folder-open.svg", false)
                    .tooltip(tip(platform::system::SHOW_IN_FILES))
                    .on_click(cx.listener(|this, _, _, _| {
                        if let Some(note) = &this.day.note {
                            crate::downloads::reveal(&note.path);
                        }
                    }))
                    .into_any_element();
                let trash = header_button("note-delete", "icons/trash.svg", false)
                    .tooltip(tip("Sposta nel Cestino"))
                    .on_click(cx.listener(|this, _, window, cx| this.delete_note(window, cx)))
                    .into_any_element();
                self.panel_header(back, vec![reveal, trash], cx)
            }
            None => {
                let title = div()
                    .text_size(px(15.))
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .child("Note")
                    .into_any_element();
                let new = header_button("new-note", "icons/plus.svg", false)
                    .tooltip(tip("Nuova nota"))
                    .on_click(cx.listener(|this, _, window, cx| this.open_note(notes::create(), window, cx)))
                    .into_any_element();
                let folder = header_button("notes-folder", "icons/folder-open.svg", false)
                    .tooltip(tip("Cartella delle note"))
                    .on_click(|_, _, _| crate::downloads::reveal(&notes::folder()))
                    .into_any_element();
                self.panel_header(title, vec![new, folder], cx)
            }
        }
    }

    pub(super) fn render_notes(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        if let Some(note) = &self.day.note {
            return self.render_note(note, cx);
        }
        self.notes
            .iter()
            .enumerate()
            .map(|(index, note)| {
                let path = note.path.clone();
                div()
                    .id(("note", index))
                    .px(px(10.))
                    .py(px(8.))
                    .flex()
                    .flex_col()
                    .gap(px(2.))
                    .rounded(px(10.))
                    .cursor_pointer()
                    .hover(|row| row.bg(style::veil(0.06)))
                    .active(|row| row.bg(style::veil(0.11)))
                    .on_click(cx.listener(move |this, _, window, cx| this.open_note(path.clone(), window, cx)))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(8.))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .overflow_hidden()
                                    .whitespace_nowrap()
                                    .text_ellipsis()
                                    .text_size(px(13.))
                                    .font_weight(gpui::FontWeight::MEDIUM)
                                    .child(SharedString::from(note.title.clone())),
                            )
                            .child(
                                div()
                                    .flex_none()
                                    .text_size(px(11.))
                                    .text_color(style::faint_text())
                                    .child(SharedString::from(notes::when(note.modified))),
                            ),
                    )
                    .when(!note.preview.is_empty(), |row| {
                        row.child(
                            div()
                                .overflow_hidden()
                                .whitespace_nowrap()
                                .text_ellipsis()
                                .text_size(px(11.5))
                                .text_color(style::faint_text())
                                .child(SharedString::from(note.preview.clone())),
                        )
                    })
                    .into_any_element()
            })
            .collect()
    }

    // MARK: Opening and closing

    /// Opens a note in its panel, beside the page.
    pub fn open_note(&mut self, path: PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        self.close_note(cx);
        if self.day_panel != Some(DayPanel::Notes) {
            self.show_day_panel(DayPanel::Notes, window, cx);
        }
        let text = std::fs::read_to_string(&path).unwrap_or_default();
        let mut blocks = note_blocks::split(&text);
        // A new note starts with its title to write.
        let empty = blocks.iter().all(|block| note_blocks::body(block).trim().is_empty());
        if blocks.is_empty() {
            blocks.push("# ".into());
        }
        self.day.note = Some(OpenNote { path, blocks, editing: None, changed: false, saving: None });
        if empty {
            self.edit_block(0, Caret::End, window, cx);
        }
        cx.notify();
    }

    /// Writes the note and goes back to the list; a note left empty is
    /// not kept.
    pub(super) fn close_note(&mut self, cx: &mut Context<Self>) {
        self.commit_block(cx);
        let Some(note) = self.day.note.take() else { return };
        let text = note.text();
        if text.trim().trim_start_matches('#').trim().is_empty() {
            let _ = std::fs::remove_file(&note.path);
        } else if note.changed {
            write_note(&note.path, &text);
        }
        self.notes = notes::list();
    }

    fn delete_note(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(note) = self.day.note.take() {
            // To the Trash, never gone for good.
            platform::system::move_to_trash(&note.path);
        }
        self.notes = notes::list();
        window.focus(&self.focus, cx);
        cx.notify();
    }

    // MARK: Writing

    /// Shows a block's Markdown in the field, to write in.
    fn edit_block(&mut self, index: usize, caret: Caret, window: &mut Window, cx: &mut Context<Self>) {
        self.commit_block(cx);
        self.ensure_day_inputs(window, cx);
        let Some(note) = &mut self.day.note else { return };
        if note.blocks.is_empty() {
            note.blocks.push(String::new());
        }
        let index = index.min(note.blocks.len() - 1);
        let text = note.blocks[index].clone();
        note.editing = Some(index);
        let Some(inputs) = &self.day_inputs else { return };
        let block = inputs.block.clone();
        block.update(cx, |block, cx| {
            block.set_value(text.clone(), window, cx);
            let offset = match caret {
                Caret::Start => 0,
                Caret::End => text.len(),
                Caret::At(offset) => offset.min(text.len()),
            };
            block.set_cursor_position(position_of(&text, offset), window, cx);
            block.focus(window, cx);
        });
        cx.notify();
    }

    /// The block written goes back among the others, drawn; written as
    /// more blocks, it becomes them, and written away, it goes.
    fn commit_block(&mut self, cx: &mut Context<Self>) {
        let text = match (&self.day.note, &self.day_inputs) {
            (Some(note), Some(inputs)) if note.editing.is_some() => inputs.block.read(cx).value().to_string(),
            _ => return,
        };
        let Some(note) = &mut self.day.note else { return };
        let Some(index) = note.editing.take() else { return };
        if index >= note.blocks.len() {
            return;
        }
        let parts = note_blocks::split(&text);
        if parts.len() == 1 && parts[0] == note.blocks[index] {
            return;
        }
        note.blocks.splice(index..=index, parts);
        if note.blocks.is_empty() {
            note.blocks.push("# ".into());
        }
        self.save_note_soon(cx);
    }

    /// The field changed: the block follows it, and the note is written
    /// a moment after the last key.
    pub(super) fn block_changed(&mut self, text: String, cx: &mut Context<Self>) {
        let Some(note) = &mut self.day.note else { return };
        let Some(index) = note.editing else { return };
        if let Some(block) = note.blocks.get_mut(index)
            && *block != text
        {
            *block = text;
            self.save_note_soon(cx);
            cx.notify();
        }
    }

    fn save_note_soon(&mut self, cx: &mut Context<Self>) {
        let Some(note) = &mut self.day.note else { return };
        note.changed = true;
        note.saving = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(SAVE_AFTER).await;
            let _ = this.update(cx, |this, _| {
                if let Some(note) = &this.day.note {
                    let text = note.text();
                    if !text.trim().trim_start_matches('#').trim().is_empty() {
                        write_note(&note.path, &text);
                    }
                }
            });
        }));
    }

    /// The block's text and the caret in it, while one is written.
    fn editing_now(&self, cx: &Context<Self>) -> Option<(usize, String, usize, bool)> {
        let index = self.day.note.as_ref()?.editing?;
        let block = self.day_inputs.as_ref()?.block.read(cx);
        let text = block.value().to_string();
        let selected = block.selected_range();
        Some((index, text, block.cursor(), selected.is_empty()))
    }

    /// Enter: a new block after this one, the same kind of item; on an
    /// empty item, the list ends. Shift-Enter and code keep the new line.
    fn note_enter(&mut self, action: &Enter, window: &mut Window, cx: &mut Context<Self>) {
        if action.shift || action.secondary {
            return;
        }
        let Some((index, text, cursor, _)) = self.editing_now(cx) else { return };
        if note_blocks::kind_of(&text) == Kind::Code {
            // Inside code a new line; after its closing fence, out of it.
            let closed = text.lines().count() > 1 && text.lines().last().is_some_and(|line| line.trim_start().starts_with("```"));
            if !(closed && cursor >= text.len()) {
                return;
            }
        }
        cx.stop_propagation();
        if note_blocks::is_empty_item(&text) {
            if let Some(note) = &mut self.day.note {
                note.blocks[index] = String::new();
            }
            self.edit_block(index, Caret::End, window, cx);
            return;
        }
        let cursor = cursor.min(text.len());
        let (head, tail) = text.split_at(cursor);
        let marker = note_blocks::continuation(&text).unwrap_or_default();
        let next = format!("{marker}{}", tail.trim_start());
        if let Some(note) = &mut self.day.note {
            note.editing = None;
            note.blocks[index] = head.trim_end().to_string();
            note.blocks.insert(index + 1, next);
        }
        self.save_note_soon(cx);
        self.edit_block(index + 1, Caret::At(marker.len()), window, cx);
    }

    /// Esc: the block is drawn again.
    fn note_escape(&mut self, _: &Escape, window: &mut Window, cx: &mut Context<Self>) {
        cx.stop_propagation();
        self.commit_block(cx);
        window.focus(&self.focus, cx);
        cx.notify();
    }

    /// Up on the first line goes to the block above.
    fn note_up(&mut self, _: &MoveUp, window: &mut Window, cx: &mut Context<Self>) {
        let Some((index, text, cursor, _)) = self.editing_now(cx) else { return };
        if index > 0 && !text[..cursor.min(text.len())].contains('\n') {
            cx.stop_propagation();
            self.edit_block(index - 1, Caret::End, window, cx);
        }
    }

    /// Down on the last line goes to the block below.
    fn note_down(&mut self, _: &MoveDown, window: &mut Window, cx: &mut Context<Self>) {
        let Some((index, text, cursor, _)) = self.editing_now(cx) else { return };
        let count = self.day.note.as_ref().map_or(0, |note| note.blocks.len());
        if index + 1 < count && !text[cursor.min(text.len())..].contains('\n') {
            cx.stop_propagation();
            self.edit_block(index + 1, Caret::Start, window, cx);
        }
    }

    /// Backspace at the start of a block joins it to the one above; an
    /// empty block goes.
    fn note_backspace(&mut self, _: &Backspace, window: &mut Window, cx: &mut Context<Self>) {
        let Some((index, text, cursor, nothing_selected)) = self.editing_now(cx) else { return };
        if cursor > 0 || !nothing_selected || index == 0 {
            return;
        }
        let Some(note) = &mut self.day.note else { return };
        let previous = note.blocks[index - 1].clone();
        if matches!(note_blocks::kind_of(&previous), Kind::Code | Kind::Rule) && !text.is_empty() {
            return;
        }
        cx.stop_propagation();
        note.editing = None;
        note.blocks.remove(index);
        let joined = if text.is_empty() { previous.clone() } else { format!("{previous}{text}") };
        note.blocks[index - 1] = joined;
        self.save_note_soon(cx);
        self.edit_block(index - 1, Caret::At(previous.len()), window, cx);
    }

    /// A click under the last block: a new paragraph there, or the empty
    /// one already there.
    fn write_at_end(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.commit_block(cx);
        let Some(note) = &mut self.day.note else { return };
        let last_empty = note.blocks.last().is_some_and(|block| note_blocks::body(block).trim().is_empty());
        if !last_empty {
            note.blocks.push(String::new());
        }
        let last = note.blocks.len() - 1;
        self.edit_block(last, Caret::End, window, cx);
    }

    fn toggle_task(&mut self, index: usize, cx: &mut Context<Self>) {
        self.commit_block(cx);
        let Some(note) = &mut self.day.note else { return };
        if let Some(block) = note.blocks.get_mut(index) {
            *block = note_blocks::toggle_task(block);
        }
        self.save_note_soon(cx);
        cx.notify();
    }

    /// For the trials: writes in a block of the open note.
    pub(super) fn debug_edit_block(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        self.edit_block(index, Caret::End, window, cx);
    }

    // MARK: Drawing

    fn render_note(&self, note: &OpenNote, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let mut rows: Vec<AnyElement> = Vec::new();
        let editing = note.editing;
        for (index, block) in note.blocks.iter().enumerate() {
            let kind = note_blocks::kind_of(block);
            if editing == Some(index) {
                rows.push(self.render_block_field(kind, cx));
                continue;
            }
            rows.push(
                div()
                    .id(("note-block", index))
                    .px(px(6.))
                    .rounded(px(6.))
                    .cursor_text()
                    .hover(|row| row.bg(style::veil(0.03)))
                    .on_click(cx.listener(move |this, _, window, cx| this.edit_block(index, Caret::End, window, cx)))
                    .child(self.render_block(index, block, kind, cx))
                    .into_any_element(),
            );
        }
        rows.push(
            div()
                .id("note-end")
                .flex_1()
                .min_h(px(120.))
                .cursor_text()
                .on_click(cx.listener(|this, _, window, cx| this.write_at_end(window, cx)))
                .into_any_element(),
        );
        rows
    }

    /// The field of the block being written, in the size it reads.
    fn render_block_field(&self, kind: Kind, cx: &mut Context<Self>) -> AnyElement {
        let Some(inputs) = &self.day_inputs else { return div().into_any_element() };
        let (size, weight) = block_type(kind);
        div()
            .mx(px(2.))
            .my(px(2.))
            .px(px(4.))
            .py(px(2.))
            .rounded(px(7.))
            .bg(style::veil(0.05))
            .border_1()
            .border_color(style::accent().opacity(0.35))
            .text_size(px(size))
            .font_weight(weight)
            .when(kind == Kind::Code, |field| field.font_family(MONO).text_size(px(12.)))
            .capture_action(cx.listener(Self::note_enter))
            .capture_action(cx.listener(Self::note_escape))
            .capture_action(cx.listener(Self::note_up))
            .capture_action(cx.listener(Self::note_down))
            .capture_action(cx.listener(Self::note_backspace))
            .child(Textarea::new(&inputs.block).appearance(false))
            .into_any_element()
    }

    /// A block as it reads.
    fn render_block(&self, index: usize, block: &str, kind: Kind, cx: &mut Context<Self>) -> AnyElement {
        let body = note_blocks::body(block);
        let (size, weight) = block_type(kind);
        match kind {
            Kind::Heading(level) => div()
                .pt(px(if level == 1 { 4. } else { 10. }))
                .pb(px(2.))
                .text_size(px(size))
                .font_weight(weight)
                .child(self.inline_text(("note-text", index), &body, cx))
                .into_any_element(),
            Kind::Paragraph => div()
                .py(px(3.))
                .text_size(px(size))
                .line_height(gpui::relative(1.45))
                .child(self.inline_text(("note-text", index), &body, cx))
                .into_any_element(),
            Kind::Bullet | Kind::Numbered(_) | Kind::Task(_) => {
                let done = kind == Kind::Task(true);
                let mark: AnyElement = match kind {
                    Kind::Task(done) => div()
                        .id(("note-check", index))
                        .mt(px(2.))
                        .size(px(15.))
                        .flex_none()
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded(px(4.))
                        .border_1()
                        .border_color(if done { style::accent() } else { style::veil(0.32) })
                        .when(done, |check| check.bg(style::accent()))
                        .cursor_pointer()
                        .on_click(cx.listener(move |this, _, _, cx| {
                            cx.stop_propagation();
                            this.toggle_task(index, cx);
                        }))
                        .when(done, |check| check.child(sized_icon("icons/check.svg", gpui::white(), 10.)))
                        .into_any_element(),
                    Kind::Numbered(number) => div()
                        .w(px(18.))
                        .flex_none()
                        .text_color(style::faint_text())
                        .child(SharedString::from(format!("{number}.")))
                        .into_any_element(),
                    _ => div()
                        .w(px(15.))
                        .h(px(19.))
                        .flex_none()
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(div().size(px(5.)).rounded_full().bg(style::text().opacity(0.7)))
                        .into_any_element(),
                };
                div()
                    .py(px(2.))
                    .flex()
                    .items_start()
                    .gap(px(8.))
                    .text_size(px(size))
                    .child(mark)
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .when(done, |text| text.text_color(style::faint_text()).line_through())
                            .child(self.inline_text(("note-text", index), &body, cx)),
                    )
                    .into_any_element()
            }
            Kind::Quote => div()
                .my(px(3.))
                .pl(px(10.))
                .border_l_2()
                .border_color(style::accent().opacity(0.55))
                .text_size(px(size))
                .italic()
                .text_color(style::muted())
                .child(self.inline_text(("note-text", index), &body, cx))
                .into_any_element(),
            Kind::Code => div()
                .my(px(4.))
                .p(px(10.))
                .rounded(px(9.))
                .bg(style::veil(0.07))
                .font_family(MONO)
                .text_size(px(12.))
                .whitespace_normal()
                .flex()
                .flex_col()
                .when_some(note_blocks::code_language(block), |code, language| {
                    code.child(
                        div()
                            .mb(px(4.))
                            .font_family(".SystemUIFont")
                            .text_size(px(10.5))
                            .text_color(style::faint_text())
                            .child(SharedString::from(language)),
                    )
                })
                .children(body.lines().map(|line| {
                    let line = if line.is_empty() { " ".to_string() } else { line.to_string() };
                    div().child(SharedString::from(line))
                }))
                .into_any_element(),
            Kind::Rule => div().my(px(10.)).h(px(1.)).bg(style::veil(0.14)).into_any_element(),
        }
    }

    /// A line's words, with bold, italic, code, struck and links drawn;
    /// a click on a link opens it.
    fn inline_text(&self, id: impl Into<gpui::ElementId>, text: &str, cx: &mut Context<Self>) -> AnyElement {
        let (plain, spans) = note_blocks::inline(text);
        let plain = if plain.is_empty() { " ".to_string() } else { plain };
        let mut highlights: Vec<(std::ops::Range<usize>, HighlightStyle)> = Vec::new();
        let mut links: Vec<(std::ops::Range<usize>, String)> = Vec::new();
        for span in spans {
            if span.range.end > plain.len() {
                continue;
            }
            let mut highlight = HighlightStyle::default();
            if span.bold {
                highlight.font_weight = Some(gpui::FontWeight::BOLD);
            }
            if span.italic {
                highlight.font_style = Some(gpui::FontStyle::Italic);
            }
            if span.code {
                highlight.background_color = Some(style::veil(0.10));
                highlight.color = Some(style::accent());
            }
            if span.strike {
                highlight.strikethrough = Some(gpui::StrikethroughStyle { thickness: px(1.), color: None });
            }
            if let Some(url) = span.link {
                highlight.color = Some(style::accent());
                highlight.underline = Some(gpui::UnderlineStyle { thickness: px(1.), color: None, wavy: false });
                links.push((span.range.clone(), url));
            }
            highlights.push((span.range, highlight));
        }
        let styled = StyledText::new(plain).with_highlights(highlights);
        if links.is_empty() {
            return styled.into_any_element();
        }
        let browser = cx.entity().downgrade();
        let ranges: Vec<std::ops::Range<usize>> = links.iter().map(|(range, _)| range.clone()).collect();
        InteractiveText::new(id, styled)
            .on_click(ranges, move |index, window, cx| {
                cx.stop_propagation();
                let Some((_, url)) = links.get(index) else { return };
                let url = url.clone();
                let _ = browser.update(cx, |browser, cx| browser.open_link(url, window, cx));
            })
            .into_any_element()
    }
}

/// The size and weight a block's words have.
fn block_type(kind: Kind) -> (f32, gpui::FontWeight) {
    match kind {
        Kind::Heading(1) => (19., gpui::FontWeight::BOLD),
        Kind::Heading(2) => (16., gpui::FontWeight::SEMIBOLD),
        Kind::Heading(_) => (14., gpui::FontWeight::SEMIBOLD),
        _ => (13.5, gpui::FontWeight::NORMAL),
    }
}

fn write_note(path: &std::path::Path, text: &str) {
    if std::fs::read_to_string(path).ok().as_deref() != Some(text) {
        let _ = paths::write_atomically(path, text.as_bytes());
    }
}
