//! The tools' sources: the page's HTML as it is now, its scripts and style
//! sheets, read in a viewer with line numbers and colors, laid out again
//! when they come minified, and searched line by line.

use std::collections::HashMap;
use std::ops::Range;

use gpui::{
    AnyElement, ClipboardItem, Context, Hsla, InteractiveElement, IntoElement, ParentElement, ScrollStrategy, SharedString,
    StatefulInteractiveElement, Styled, UniformListScrollHandle, div, hsla, prelude::*, px, uniform_list,
};
use gpui_component::input::InputState;
use serde_json::Value;

use super::{Browser, MONO, action_link, chip, empty, search_field, small_badge};
use crate::style;

/// A file of the page.
#[derive(Clone, Debug)]
pub struct SourceFile {
    pub key: String,
    pub url: String,
    /// `html`, `js` or `css`.
    pub kind: String,
    pub inline: bool,
    pub size: u64,
}

impl SourceFile {
    fn name(&self) -> String {
        if self.key == "document" {
            return "Pagina (HTML di adesso)".into();
        }
        if self.inline {
            let number = self.key.rsplit(':').next().unwrap_or_default();
            return if self.kind == "js" { format!("script nella pagina #{number}") } else { format!("stile nella pagina #{number}") };
        }
        let parsed = url::Url::parse(&self.url).ok();
        parsed
            .as_ref()
            .and_then(|url| url.path_segments().and_then(|mut parts| parts.next_back().map(str::to_string)))
            .filter(|name| !name.is_empty())
            .unwrap_or_else(|| self.url.clone())
    }

    fn host(&self) -> String {
        url::Url::parse(&self.url).ok().and_then(|url| url.host_str().map(str::to_string)).unwrap_or_default()
    }

    /// A file known only by its address (a message's origin): its kind
    /// from its extension, a page otherwise.
    fn from_url(url: &str) -> Option<Self> {
        if !url.starts_with("http") {
            return None;
        }
        let path = url.split(['?', '#']).next().unwrap_or_default().to_ascii_lowercase();
        let kind = if path.ends_with(".css") {
            "css"
        } else if path.ends_with(".js") || path.ends_with(".mjs") {
            "js"
        } else {
            "html"
        };
        Some(Self { key: url.to_string(), url: url.to_string(), kind: kind.into(), inline: false, size: 0 })
    }
}

/// Where to go in a file.
#[derive(Clone, Debug, PartialEq)]
enum Target {
    Line(usize),
    Words(String),
}

/// The lines in view: of which file, laid out or not, for which search.
struct View {
    key: String,
    pretty: bool,
    query: String,
    /// Line number and text.
    lines: Vec<(usize, String)>,
    total: usize,
    /// The longest line shown, which sets how far it scrolls sideways.
    widest: Option<usize>,
}

#[derive(Default)]
pub struct Sources {
    files: Vec<SourceFile>,
    selected: Option<String>,
    texts: HashMap<String, Result<String, String>>,
    pretty: bool,
    view: Option<View>,
    scroll: UniformListScrollHandle,
    /// The search goes through every file, not the one in view.
    everywhere: bool,
    /// A line to bring in sight once its file is read (or the first with
    /// these words), and the line lit.
    target: Option<(String, Target)>,
    lit: Option<usize>,
}

impl Sources {
    /// A file's text arrived from the page (or its failure).
    pub fn take(&mut self, key: String, text: String, error: String) -> Option<String> {
        if error.is_empty() {
            self.texts.insert(key, Ok(text));
            return None;
        }
        // The page could not read it: Sail tries outside the page.
        let url = self.file(&key).map(|file| file.url).filter(|url| !url.is_empty());
        if url.is_none() {
            self.texts.insert(key, Err(error));
        }
        url
    }

    pub fn fetched(&mut self, key: String, outcome: Result<String, String>) {
        self.texts.insert(key, outcome);
    }

    /// A file at a line, as a message told it: as the file is, not laid
    /// out, for the numbers to match.
    pub fn go_to(&mut self, key: String, line: usize) {
        self.pretty = false;
        self.target = Some((key, Target::Line(line)));
        self.lit = Some(line);
    }

    /// A file where these words first are (a rule's selector), laid out
    /// for minified style sheets to read.
    pub fn go_to_text(&mut self, key: String, words: String) {
        self.pretty = true;
        self.target = Some((key, Target::Words(words)));
        self.lit = None;
    }

    /// The lines with these words in every file read: file, its name, line,
    /// text.
    fn search_all(&self, query: &str) -> Vec<(String, String, usize, String)> {
        let lower = query.to_lowercase();
        let mut found = Vec::new();
        for file in &self.files {
            let Some(Ok(text)) = self.texts.get(&file.key) else { continue };
            for (number, line) in text.lines().enumerate() {
                if line.to_lowercase().contains(&lower) {
                    let name = if file.key == "document" { "Pagina".to_string() } else { file.name() };
                    found.push((file.key.clone(), name, number + 1, line.trim().chars().take(200).collect()));
                    if found.len() >= 500 {
                        return found;
                    }
                }
            }
        }
        found
    }

    fn file(&self, key: &str) -> Option<SourceFile> {
        self.files.iter().find(|file| file.key == key).cloned().or_else(|| SourceFile::from_url(key))
    }
}

impl Browser {
    pub(super) fn load_sources(&mut self, cx: &mut Context<Self>) {
        let Some(pending) = self.page_call("__sailSources()".into()) else { return };
        cx.spawn(async move |this, cx| {
            let Ok(Ok(text)) = pending.await else { return };
            let files: Vec<SourceFile> = serde_json::from_str::<Vec<Value>>(&text)
                .unwrap_or_default()
                .iter()
                .map(|file| SourceFile {
                    key: file.get("key").and_then(Value::as_str).unwrap_or_default().to_string(),
                    url: file.get("url").and_then(Value::as_str).unwrap_or_default().to_string(),
                    kind: file.get("kind").and_then(Value::as_str).unwrap_or_default().to_string(),
                    inline: file.get("inline").and_then(Value::as_bool).unwrap_or_default(),
                    size: file.get("size").and_then(Value::as_u64).unwrap_or_default(),
                })
                .collect();
            let _ = this.update(cx, |this, cx| {
                let Some(tools) = &mut this.devtools else { return };
                tools.sources.files = files;
                if tools.sources.selected.is_none() {
                    this.open_source("document".into(), cx);
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// The search through every file: those not read yet are read.
    pub(super) fn toggle_everywhere(&mut self, cx: &mut Context<Self>) {
        let Some(tools) = &mut self.devtools else { return };
        tools.sources.everywhere = !tools.sources.everywhere;
        if tools.sources.everywhere {
            let missing: Vec<String> = tools.sources.files.iter().filter(|file| !tools.sources.texts.contains_key(&file.key)).map(|file| file.key.clone()).collect();
            for key in missing {
                let quoted = serde_json::to_string(&key).unwrap_or_default();
                let _ = self.page_call(format!("__sailSource({quoted})"));
            }
        }
        cx.notify();
    }

    pub(super) fn open_source(&mut self, key: String, cx: &mut Context<Self>) {
        let Some(tools) = &mut self.devtools else { return };
        if tools.sources.target.as_ref().is_some_and(|(target, _)| *target != key) {
            tools.sources.target = None;
            tools.sources.lit = None;
        }
        tools.sources.selected = Some(key.clone());
        if !tools.sources.texts.contains_key(&key) {
            let quoted = serde_json::to_string(&key).unwrap_or_default();
            let _ = self.page_call(format!("__sailSource({quoted})"));
        }
        cx.notify();
    }

    /// The page could not read a file: Sail reads it from the network.
    pub(super) fn fetch_source(&mut self, key: String, url: String, cx: &mut Context<Self>) {
        let (sender, receiver) = futures::channel::oneshot::channel();
        platform::fetch_text(&url, move |outcome| {
            let _ = sender.send(outcome);
        });
        cx.spawn(async move |this, cx| {
            let outcome = receiver.await.unwrap_or_else(|_| Err("interrotto".into()));
            let _ = this.update(cx, |this, cx| {
                if let Some(tools) = &mut this.devtools {
                    tools.sources.fetched(key, outcome);
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn render_sources(&mut self, search: gpui::Entity<InputState>, code_search: gpui::Entity<InputState>, cx: &mut Context<Self>) -> AnyElement {
        let filter = search.read(cx).value().to_lowercase();
        let query = code_search.read(cx).value().to_string();
        let tools = self.devtools.as_mut().expect("open");
        let sources = &mut tools.sources;
        // The lines of the file in view, made again only when it changes.
        let wanted = sources.selected.clone();
        let stale = match (&sources.view, &wanted) {
            (Some(view), Some(key)) => view.key != *key || view.pretty != sources.pretty || view.query != query,
            (None, Some(_)) => true,
            _ => false,
        };
        if stale
            && let Some(key) = &wanted
            && let Some(Ok(text)) = sources.texts.get(key)
        {
            let kind = sources.file(key).map(|file| file.kind).unwrap_or_default();
            let laid = if sources.pretty { lay_out(text, &kind) } else { text.clone() };
            let total = laid.lines().count();
            let lower = query.to_lowercase();
            let lines: Vec<(usize, String)> = laid
                .lines()
                .enumerate()
                .filter(|(_, line)| lower.is_empty() || line.to_lowercase().contains(&lower))
                .map(|(number, line)| (number + 1, line.chars().take(1200).collect::<String>()))
                .collect();
            let widest = lines
                .iter()
                .enumerate()
                .max_by_key(|(_, (_, line))| line.chars().count())
                .map(|(index, _)| index);
            sources.view = Some(View { key: key.clone(), pretty: sources.pretty, query: query.clone(), lines, total, widest });
        }
        // The line a message pointed to, in sight once its file is read.
        if let (Some((key, target)), Some(view)) = (&sources.target, &sources.view)
            && *key == view.key
        {
            let position = match target {
                Target::Line(line) => view.lines.iter().position(|(number, _)| number == line),
                Target::Words(words) => view.lines.iter().position(|(_, text)| text.contains(words.as_str())),
            };
            if let Some(position) = position {
                sources.scroll.scroll_to_item(position, ScrollStrategy::Center);
                sources.lit = view.lines.get(position).map(|(number, _)| *number);
            }
            sources.target = None;
        }

        // The page's own files first, then each site's, under its name.
        let mut listed: Vec<&SourceFile> = sources
            .files
            .iter()
            .filter(|file| filter.is_empty() || file.name().to_lowercase().contains(&filter) || file.url.to_lowercase().contains(&filter))
            .collect();
        let page_host = sources.files.first().map(SourceFile::host).unwrap_or_default();
        listed.sort_by(|a, b| {
            let rank = |file: &SourceFile| if file.key == "document" { 0 } else if file.inline || file.host() == page_host { 1 } else { 2 };
            rank(a).cmp(&rank(b)).then_with(|| a.host().cmp(&b.host()))
        });
        let mut last_host: Option<String> = None;
        let mut files: Vec<AnyElement> = Vec::new();
        for file in listed {
            let host = if file.inline || file.key == "document" { page_host.clone() } else { file.host() };
            if last_host.as_ref() != Some(&host) {
                files.push(
                    div()
                        .px(px(10.))
                        .pt(px(6.))
                        .pb(px(2.))
                        .text_size(px(10.5))
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .text_color(style::faint_text())
                        .child(SharedString::from(if host.is_empty() { "pagina".to_string() } else { host.clone() }))
                        .into_any_element(),
                );
                last_host = Some(host);
            }
            files.push({
                let key = file.key.clone();
                let chosen = sources.selected.as_ref() == Some(&file.key);
                let (label, color) = kind_badge(&file.kind);
                div()
                    .id(SharedString::from(format!("source-{}", file.key)))
                    .h(px(24.))
                    .flex_none()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .px(px(10.))
                    .rounded(px(6.))
                    .cursor_pointer()
                    .when(chosen, |row| row.bg(style::accent().opacity(0.18)))
                    .when(!chosen, |row| row.hover(|row| row.bg(style::veil(0.05))))
                    .on_click(cx.listener(move |this, _, _, cx| this.open_source(key.clone(), cx)))
                    .child(small_badge(label, color))
                    .child(
                        div()
                            .flex_shrink_0()
                            .max_w(px(220.))
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .text_ellipsis()
                            .text_size(px(12.))
                            .child(SharedString::from(file.name())),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .text_ellipsis()
                            .text_size(px(10.5))
                            .text_color(style::faint_text())
                            .child(SharedString::from(file.host())),
                    )
                    .when(file.size > 0, |row| {
                        row.child(
                            div()
                                .flex_none()
                                .text_size(px(10.5))
                                .text_color(style::faint_text())
                                .child(SharedString::from(sail_core::downloads::format_size(file.size))),
                        )
                    })
                    .into_any_element()
            });
        }

        let selected = sources.selected.clone().and_then(|key| sources.file(&key));
        let scroll = sources.scroll.clone();
        let lit = sources.lit;
        let state = sources.selected.as_ref().map(|key| sources.texts.get(key).cloned());
        let pretty = sources.pretty;
        let view_lines = sources.view.as_ref().filter(|view| Some(&view.key) == sources.selected.as_ref()).map(|view| (view.lines.len(), view.total));
        let widest = sources.view.as_ref().and_then(|view| view.widest);
        let kind = selected.as_ref().map(|file| file.kind.clone()).unwrap_or_default();
        let everywhere = sources.everywhere;
        let results = (everywhere && !query.trim().is_empty()).then(|| sources.search_all(query.trim()));
        let unread = sources.files.iter().filter(|file| !matches!(sources.texts.get(&file.key), Some(Ok(_)))).count();
        let search_row = |cx: &mut Context<Self>| {
            div()
                .flex_none()
                .px(px(8.))
                .py(px(5.))
                .flex()
                .items_center()
                .gap(px(6.))
                .child(div().flex_1().min_w_0().child(search_field(&code_search, "Cerca nel file")))
                .child(chip("source-everywhere", "In tutti i file", everywhere).on_click(cx.listener(|this, _, _, cx| this.toggle_everywhere(cx))))
        };

        let viewer: AnyElement = if let Some(results) = results {
            let count = results.len();
            div()
                .flex_1()
                .min_h_0()
                .flex()
                .flex_col()
                .child(search_row(cx))
                .child(
                    div()
                        .px(px(12.))
                        .pb(px(4.))
                        .text_size(px(10.5))
                        .text_color(style::faint_text())
                        .child(SharedString::from(format!(
                            "{count} righe trovate{}",
                            if unread > 0 { format!(" · {unread} file ancora da leggere") } else { String::new() }
                        ))),
                )
                .child(
                    div().id("source-results").flex_1().min_h_0().overflow_y_scroll().children(results.into_iter().enumerate().map(|(index, (key, name, line, text))| {
                        let opened = key.clone();
                        div()
                            .id(("source-result", index))
                            .px(px(12.))
                            .py(px(4.))
                            .flex()
                            .flex_col()
                            .gap(px(1.))
                            .border_b_1()
                            .border_color(style::veil(0.04))
                            .cursor_pointer()
                            .hover(|row| row.bg(style::veil(0.04)))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                if let Some(tools) = &mut this.devtools {
                                    tools.sources.everywhere = false;
                                    tools.sources.go_to(opened.clone(), line);
                                }
                                this.open_source(opened.clone(), cx);
                            }))
                            .child(div().text_size(px(10.5)).text_color(style::faint_text()).child(SharedString::from(format!("{name}:{line}"))))
                            .child(div().font_family(MONO).text_size(px(11.5)).overflow_hidden().whitespace_nowrap().text_ellipsis().child(SharedString::from(text)))
                    })),
                )
                .into_any_element()
        } else {
            match (selected.clone(), state) {
            (None, _) => empty("Scegli un file qui sopra."),
            (Some(_), None | Some(None)) => empty("Lettura del file…"),
            (Some(_), Some(Some(Err(error)))) => {
                div().p(px(16.)).text_size(px(12.)).text_color(style::danger()).child(SharedString::from(format!("Non si legge: {error}"))).into_any_element()
            }
            (Some(file), Some(Some(Ok(text)))) => {
                let (shown, total) = view_lines.unwrap_or((0, 0));
                let copied = text.clone();
                let opened = file.url.clone();
                let gutter = (total.max(1).to_string().len() as f32) * 7.5 + 14.;
                div()
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .flex_none()
                            .flex()
                            .items_center()
                            .gap(px(8.))
                            .px(px(10.))
                            .py(px(6.))
                            .border_b_1()
                            .border_color(style::veil(0.06))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .overflow_hidden()
                                    .whitespace_nowrap()
                                    .text_ellipsis()
                                    .text_size(px(12.))
                                    .font_weight(gpui::FontWeight::SEMIBOLD)
                                    .child(SharedString::from(file.name())),
                            )
                            .child(
                                div().text_size(px(10.5)).text_color(style::faint_text()).child(SharedString::from(if query.is_empty() {
                                    format!("{total} righe")
                                } else {
                                    format!("{shown} di {total} righe")
                                })),
                            )
                            .child(
                                chip("source-pretty", "Impagina", pretty).on_click(cx.listener(|this, _, _, cx| {
                                    if let Some(tools) = &mut this.devtools {
                                        tools.sources.pretty = !tools.sources.pretty;
                                    }
                                    cx.notify();
                                })),
                            )
                            .child(action_link("source-copy", "Copia", move |_, _, cx| {
                                cx.write_to_clipboard(ClipboardItem::new_string(copied.clone()));
                            }))
                            .when(!opened.is_empty(), |bar| {
                                bar.child(action_link(
                                    "source-open",
                                    "Apri",
                                    cx.listener(move |this, _, _, cx| this.open_tab_behind(opened.clone(), cx)),
                                ))
                            }),
                    )
                    .child(search_row(cx))
                    .child(
                        uniform_list(
                            "source-lines",
                            shown,
                            cx.processor(move |this: &mut Browser, range: Range<usize>, _, _| {
                                let Some(view) = this.devtools.as_ref().and_then(|tools| tools.sources.view.as_ref()) else { return Vec::new() };
                                let mut state = Highlight::default();
                                view.lines
                                    .get(range)
                                    .unwrap_or_default()
                                    .iter()
                                    .map(|(number, line)| {
                                        let row = code_line(*number, line, &kind, gutter, &mut state);
                                        if lit == Some(*number) {
                                            div().bg(hsla(45. / 360., 0.9, 0.55, 0.16)).child(row).into_any_element()
                                        } else {
                                            row
                                        }
                                    })
                                    .collect::<Vec<_>>()
                            }),
                        )
                        .track_scroll(&scroll)
                        .with_horizontal_sizing_behavior(gpui::ListHorizontalSizingBehavior::Unconstrained)
                        .with_width_from_item(widest)
                        .flex_1()
                        .min_h_0(),
                    )
                    .into_any_element()
            }
            }
        };

        div()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .child(div().flex_none().px(px(8.)).pt(px(8.)).pb(px(4.)).child(search_field(&search, "Filtra i file")))
            .child(
                div()
                    .id("source-files")
                    .flex_none()
                    .max_h(px(180.))
                    .overflow_y_scroll()
                    .px(px(4.))
                    .pb(px(6.))
                    .border_b_1()
                    .border_color(style::veil(0.07))
                    .flex()
                    .flex_col()
                    .children(if files.is_empty() { vec![empty("Nessun file.")] } else { files }),
            )
            .child(viewer)
            .into_any_element()
    }
}

pub(super) fn kind_badge(kind: &str) -> (&'static str, Hsla) {
    match kind {
        "html" => ("html", hsla(212. / 360., 0.70, 0.70, 1.)),
        "css" => ("css", hsla(280. / 360., 0.70, 0.72, 1.)),
        _ => ("js", hsla(45. / 360., 0.75, 0.62, 1.)),
    }
}

/// Minified code, laid out: a line after each statement and brace, with
/// indentation. Strings and comments are kept whole.
pub(super) fn lay_out(text: &str, kind: &str) -> String {
    if kind == "html" {
        return text.replace("><", ">\n<");
    }
    let mut out = String::with_capacity(text.len() + text.len() / 8);
    let mut depth: usize = 0;
    let mut quote: Option<char> = None;
    let mut chars = text.chars().peekable();
    let mut line_start = true;
    let newline = |out: &mut String, depth: usize| {
        while out.ends_with(' ') {
            out.pop();
        }
        out.push('\n');
        out.push_str(&"  ".repeat(depth));
    };
    while let Some(c) = chars.next() {
        if let Some(open) = quote {
            out.push(c);
            if c == '\\' {
                if let Some(next) = chars.next() {
                    out.push(next);
                }
            } else if c == open {
                quote = None;
            }
            continue;
        }
        match c {
            '"' | '\'' | '`' => {
                quote = Some(c);
                out.push(c);
            }
            '/' if chars.peek() == Some(&'*') => {
                out.push(c);
                let mut last = ' ';
                for next in chars.by_ref() {
                    out.push(next);
                    if last == '*' && next == '/' {
                        break;
                    }
                    last = next;
                }
            }
            '{' => {
                out.push_str(" {");
                depth += 1;
                newline(&mut out, depth);
                line_start = true;
                continue;
            }
            '}' => {
                depth = depth.saturating_sub(1);
                newline(&mut out, depth);
                out.push('}');
                if !matches!(chars.peek(), Some(')' | ',' | ';' | '.')) {
                    newline(&mut out, depth);
                    line_start = true;
                    continue;
                }
            }
            ';' => {
                out.push(';');
                newline(&mut out, depth);
                line_start = true;
                continue;
            }
            '\n' | '\r' => {
                if !line_start {
                    newline(&mut out, depth);
                    line_start = true;
                }
                continue;
            }
            ' ' | '\t' if line_start => continue,
            _ => out.push(c),
        }
        line_start = false;
    }
    out
}

/// What carries over from a line to the next while coloring: a comment
/// left open.
#[derive(Default)]
pub(super) struct Highlight {
    in_comment: bool,
}

const KEYWORDS: &[&str] = &[
    "function", "const", "let", "var", "return", "if", "else", "for", "while", "do", "switch", "case", "break",
    "continue", "class", "new", "import", "export", "from", "default", "async", "await", "try", "catch",
    "finally", "throw", "typeof", "instanceof", "in", "of", "this", "super", "extends", "yield", "delete", "void",
];
const LITERALS: &[&str] = &["true", "false", "null", "undefined", "NaN"];

/// A line of code, numbered, in colors.
pub(super) fn code_line(number: usize, line: &str, kind: &str, gutter: f32, state: &mut Highlight) -> AnyElement {
    div()
        .w_full()
        .h(px(18.))
        .flex()
        .items_center()
        .pr(px(16.))
        .whitespace_nowrap()
        .font_family(MONO)
        .text_size(px(11.5))
        .child(
            div()
                .w(px(gutter))
                .flex_none()
                .pr(px(10.))
                .flex()
                .justify_end()
                .text_color(style::faint_text())
                .child(SharedString::from(number.to_string())),
        )
        // One selectable text per line, in the line's order: a selection
        // over several lines copies them one per line.
        .child(crate::selectable::Selectable::colored(("code", number), colored(line, kind, state)).order(number as u64))
        .into_any_element()
}

/// The line cut into colored pieces.
fn colored(line: &str, kind: &str, state: &mut Highlight) -> Vec<(String, Hsla)> {
    let plain = style::text();
    let comment = hsla(150. / 360., 0.25, 0.55, 1.);
    let string = hsla(28. / 360., 0.80, 0.72, 1.);
    let number = hsla(195. / 360., 0.75, 0.72, 1.);
    let keyword = hsla(330. / 360., 0.65, 0.74, 1.);
    let property = hsla(200. / 360., 0.70, 0.75, 1.);
    let mut pieces: Vec<(String, Hsla)> = Vec::new();
    let mut push = |text: String, color: Hsla| {
        if text.is_empty() {
            return;
        }
        match pieces.last_mut() {
            Some((last, last_color)) if *last_color == color => last.push_str(&text),
            _ => pieces.push((text, color)),
        }
    };
    let chars: Vec<char> = line.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        if state.in_comment {
            let start = i;
            while i < chars.len() && !(chars[i] == '*' && chars.get(i + 1) == Some(&'/')) {
                i += 1;
            }
            if i < chars.len() {
                i += 2;
                state.in_comment = false;
            }
            push(chars[start..i.min(chars.len())].iter().collect(), comment);
            continue;
        }
        let c = chars[i];
        if c == '/' && chars.get(i + 1) == Some(&'*') {
            state.in_comment = true;
            continue;
        }
        if kind == "js" && c == '/' && chars.get(i + 1) == Some(&'/') {
            push(chars[i..].iter().collect(), comment);
            break;
        }
        if kind == "html" && c == '<' && line[line.char_indices().nth(i).map(|(at, _)| at).unwrap_or(0)..].starts_with("<!--") {
            push(chars[i..].iter().collect(), comment);
            break;
        }
        if matches!(c, '"' | '\'' | '`') {
            let start = i;
            i += 1;
            while i < chars.len() && chars[i] != c {
                if chars[i] == '\\' {
                    i += 1;
                }
                i += 1;
            }
            i = (i + 1).min(chars.len());
            push(chars[start..i].iter().collect(), string);
            continue;
        }
        if c.is_ascii_digit() {
            let start = i;
            while i < chars.len() && (chars[i].is_ascii_alphanumeric() || chars[i] == '.') {
                i += 1;
            }
            push(chars[start..i].iter().collect(), number);
            continue;
        }
        if c.is_alphabetic() || c == '_' || c == '$' || c == '-' && kind == "css" {
            let start = i;
            while i < chars.len() && (chars[i].is_alphanumeric() || matches!(chars[i], '_' | '$' | '-')) {
                i += 1;
            }
            let word: String = chars[start..i].iter().collect();
            let next = chars[i..].iter().find(|next| !next.is_whitespace());
            let color = match kind {
                "js" if KEYWORDS.contains(&word.as_str()) => keyword,
                "js" if LITERALS.contains(&word.as_str()) => number,
                "css" if next == Some(&':') => property,
                "html" if start > 0 && chars[start - 1] == '<' || start > 1 && chars[start - 1] == '/' && chars[start - 2] == '<' => keyword,
                "html" if next == Some(&'=') => property,
                _ => plain,
            };
            push(word, color);
            continue;
        }
        push(c.to_string(), if c.is_ascii_punctuation() { style::muted() } else { plain });
        i += 1;
    }
    pieces
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lays_out_minified_code() {
        let laid = lay_out("function a(){if(x){b();c()}return 1}", "js");
        assert!(laid.lines().count() >= 5, "{laid}");
        assert!(laid.contains("  b();"));
        let css = lay_out("a{color:red;margin:0}b{x:1}", "css");
        assert!(css.contains("color:red;\n"));
        // Strings stay whole.
        assert!(lay_out("x=\"a;b{c}\";", "js").contains("\"a;b{c}\""));
    }

    #[test]
    fn colors_code() {
        let mut state = Highlight::default();
        let pieces = colored("const x = \"ciao\"; // nota", "js", &mut state);
        assert!(pieces.iter().any(|(text, _)| text == "const"));
        assert!(pieces.iter().any(|(text, _)| text == "\"ciao\""));
        assert!(pieces.iter().any(|(text, _)| text.starts_with("// nota")));
        let mut state = Highlight::default();
        let _ = colored("a /* open", "css", &mut state);
        assert!(state.in_comment);
    }
}
