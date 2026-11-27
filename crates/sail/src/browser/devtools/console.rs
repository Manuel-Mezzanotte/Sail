//! The tools' console, beyond its list: values as the page describes them
//! (objects opening level by level, elements a click from the tree),
//! console.table's grid, the history of what was typed, and the way from a
//! message to the line of the file it came from.

use gpui::{
    AnyElement, Context, Hsla, InteractiveElement, IntoElement, ParentElement, SharedString, StatefulInteractiveElement,
    Styled, Window, div, hsla, prelude::*, px,
};
use serde_json::Value;

use super::{Browser, Level, Line, MONO, Pane, now};

/// What the console's history keeps at most.
const MOST_HISTORY: usize = 300;
use crate::style;
use crate::widgets::sized_icon;

/// A value as the page describes it: its kind, how it reads, and the
/// number it is kept by when it can be opened.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Arg {
    /// A property's name, for the values inside an object.
    pub key: String,
    /// `string`, `number`, `object`, `array`, `function`, `element`…
    pub kind: String,
    pub text: String,
    pub id: Option<u64>,
    /// An element's place in the tree.
    pub path: Option<Vec<usize>>,
}

impl Arg {
    pub fn from(value: &Value) -> Self {
        let text = |key: &str| value.get(key).and_then(Value::as_str).unwrap_or_default().to_string();
        Self {
            key: text("k"),
            kind: text("t"),
            text: text("v"),
            id: value.get("id").and_then(Value::as_u64),
            path: value.get("path").and_then(Value::as_array).map(|path| {
                path.iter().filter_map(Value::as_u64).map(|index| index as usize).collect()
            }),
        }
    }

    pub(super) fn color(&self) -> Hsla {
        match self.kind.as_str() {
            "string" => hsla(28. / 360., 0.80, 0.72, 1.),
            "number" | "bigint" => hsla(195. / 360., 0.75, 0.72, 1.),
            "boolean" => hsla(280. / 360., 0.65, 0.78, 1.),
            "undefined" | "null" => style::faint_text(),
            "function" => hsla(330. / 360., 0.60, 0.74, 1.),
            "element" => hsla(330. / 360., 0.70, 0.75, 1.),
            "error" => style::danger(),
            _ => style::text(),
        }
    }
}

/// console.table's columns and rows.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Table {
    pub columns: Vec<String>,
    pub rows: Vec<Vec<String>>,
}

impl Table {
    pub fn from(value: &Value) -> Option<Self> {
        let strings = |list: &Value| -> Vec<String> {
            list.as_array().map(|list| list.iter().map(|cell| cell.as_str().unwrap_or_default().to_string()).collect()).unwrap_or_default()
        };
        Some(Self {
            columns: strings(value.get("cols")?),
            rows: value.get("rows")?.as_array()?.iter().map(strings).collect(),
        })
    }
}

/// A message's origin, `https://site.it/app.js:12:5`, as the file and its line.
pub fn source_place(source: &str) -> Option<(String, usize)> {
    let mut rest = source;
    // Up to two numbers at the end: the column, then the line.
    let mut numbers = Vec::new();
    for _ in 0..2 {
        match rest.rsplit_once(':') {
            Some((head, tail)) if !tail.is_empty() && tail.chars().all(|c| c.is_ascii_digit()) => {
                numbers.push(tail.parse::<usize>().ok()?);
                rest = head;
            }
            _ => break,
        }
    }
    let line = *numbers.last()?;
    rest.starts_with("http").then(|| (rest.to_string(), line))
}

impl Browser {
    /// Runs what was typed, and shows what it gave back as a value that
    /// opens.
    pub(super) fn run_console(&mut self, code: String, cx: &mut Context<Self>) {
        let Some(tools) = &mut self.devtools else { return };
        let tab = tools.tab;
        if tools.history.last() != Some(&code) {
            tools.history.push(code.clone());
            if tools.history.len() > MOST_HISTORY {
                tools.history.remove(0);
            }
        }
        tools.history_at = None;
        tools.push_line(Line { level: Level::Input, text: code.clone(), at: now(), repeat: 1, ..Default::default() });
        let Some(web) = self.tab(tab).and_then(|tab| tab.web.clone()) else { return };
        // The console's own words ($, $$, copy…), where the page has none.
        let _ = self.page_call("__sailConsoleApi()".into());
        let (sender, receiver) = futures::channel::oneshot::channel();
        web.devtools_run(&code, move |outcome| {
            let _ = sender.send(outcome);
        });
        cx.spawn(async move |this, cx| {
            let Ok(outcome) = receiver.await else { return };
            // What the code told the console comes before what it gave
            // back: the page sends it on hearing the code is done.
            let done = this.update(cx, |this, _| this.page_call("__sailConsoleDone()".into())).ok().flatten();
            if let Some(done) = done {
                let _ = done.await;
            }
            let _ = this.update(cx, |this, cx| {
                let Some(tools) = this.devtools.as_mut().filter(|tools| tools.tab == tab) else { return };
                let line = match outcome {
                    Ok(text) => match serde_json::from_str::<Value>(&text).ok().filter(|value| value.get("t").is_some()) {
                        Some(value) => {
                            let arg = Arg::from(&value);
                            Line { level: Level::Result, text: arg.text.clone(), args: vec![arg], at: now(), repeat: 1, ..Default::default() }
                        }
                        None => Line { level: Level::Result, text, at: now(), repeat: 1, ..Default::default() },
                    },
                    Err(error) => Line { level: Level::Error, text: error, at: now(), repeat: 1, ..Default::default() },
                };
                let opens = line.args.first().and_then(|arg| arg.id.filter(|_| arg.kind != "function"));
                tools.push_line(line);
                // A value that opens is shown open at once.
                if let Some(id) = opens {
                    tools.selected_line = tools.lines.len().checked_sub(1);
                    this.toggle_object(id, cx);
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    /// The arrows in the console's field: what was typed before, and after.
    pub(super) fn console_history(&mut self, older: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(tools) = &mut self.devtools else { return };
        if tools.history.is_empty() {
            return;
        }
        let at = match (tools.history_at, older) {
            (None, true) => Some(tools.history.len() - 1),
            (None, false) => None,
            (Some(at), true) => Some(at.saturating_sub(1)),
            (Some(at), false) => (at + 1 < tools.history.len()).then_some(at + 1),
        };
        tools.history_at = at;
        let text = at.map(|at| tools.history[at].clone()).unwrap_or_default();
        let input = tools.input.clone();
        input.update(cx, |input, cx| input.set_value(text, window, cx));
        cx.notify();
    }

    /// Opens an object's properties, read from the page the first time.
    pub(super) fn toggle_object(&mut self, id: u64, cx: &mut Context<Self>) {
        let Some(tools) = &mut self.devtools else { return };
        if !tools.console_open.remove(&id) {
            tools.console_open.insert(id);
        }
        if tools.console_props.contains_key(&id) {
            cx.notify();
            return;
        }
        let Some(pending) = self.page_call(format!("__sailProps({id})")) else { return };
        cx.spawn(async move |this, cx| {
            let Ok(Ok(text)) = pending.await else { return };
            let props: Vec<Arg> = serde_json::from_str::<Vec<Value>>(&text).unwrap_or_default().iter().map(Arg::from).collect();
            let _ = this.update(cx, |this, cx| {
                if let Some(tools) = &mut this.devtools {
                    tools.console_props.insert(id, props);
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    /// A message's file, at its line, in the sources.
    pub(super) fn open_source_at(&mut self, url: String, line: usize, cx: &mut Context<Self>) {
        if let Some(tools) = &mut self.devtools {
            tools.pane = Pane::Sources;
            tools.sources.go_to(url.clone(), line);
        }
        self.load_sources(cx);
        self.open_source(url, cx);
    }

    /// The values of the chosen message, as trees that open.
    pub(super) fn render_values(&self, line: &Line, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let Some(tools) = &self.devtools else { return Vec::new() };
        let mut rows = Vec::new();
        for arg in line.args.iter().filter(|arg| arg.id.is_some()) {
            value_rows(arg, 0, tools, &mut rows, cx);
        }
        if let Some(table) = &line.table {
            rows.push(table_grid(table));
        }
        rows
    }
}

pub(super) fn value_rows(arg: &Arg, depth: usize, tools: &super::Devtools, rows: &mut Vec<AnyElement>, cx: &mut Context<Browser>) {
    if rows.len() > 1500 || depth > 12 {
        return;
    }
    let open = arg.id.is_some_and(|id| tools.console_open.contains(&id));
    let key_color = hsla(200. / 360., 0.70, 0.75, 1.);
    let id = arg.id;
    let path = arg.path.clone();
    let row = div()
        .id(SharedString::from(format!("value-{}-{}-{}", depth, arg.key, arg.id.unwrap_or(0))))
        .pl(px(depth as f32 * 14.))
        .min_h(px(20.))
        .flex()
        .items_center()
        .gap(px(4.))
        .font_family(MONO)
        .text_size(px(11.5))
        .when(id.is_some(), |row| {
            row.cursor_pointer().hover(|row| row.bg(style::veil(0.04))).on_click(cx.listener(move |this, _, _, cx| {
                if let Some(id) = id {
                    this.toggle_object(id, cx);
                }
            }))
        })
        .child(div().w(px(12.)).flex_none().when(id.is_some(), |mark| {
            mark.child(sized_icon(if open { "icons/chevron-down.svg" } else { "icons/chevron-right.svg" }, style::faint_text(), 10.))
        }))
        .when(!arg.key.is_empty(), |row| {
            row.child(div().flex_none().text_color(if arg.key.starts_with("[[") { style::faint_text() } else { key_color }).child(SharedString::from(format!("{}:", arg.key))))
        })
        .child(div().min_w_0().overflow_hidden().whitespace_nowrap().text_ellipsis().text_color(arg.color()).child(SharedString::from(arg.text.chars().take(300).collect::<String>())))
        .when_some(path, |row, path| {
            let path = std::rc::Rc::new(path);
            row.child(
                div()
                    .id(SharedString::from(format!("reveal-{}", arg.id.unwrap_or(0))))
                    .flex_none()
                    .ml(px(6.))
                    .text_size(px(10.5))
                    .text_color(style::accent())
                    .cursor_pointer()
                    .hover(|link| link.text_color(style::text()))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        cx.stop_propagation();
                        this.reveal_node(Some((*path).clone()), cx);
                    }))
                    .child("Rivela negli Elementi"),
            )
        });
    rows.push(row.into_any_element());
    if let Some(id) = arg.id
        && open
    {
        match tools.console_props.get(&id) {
            Some(props) => {
                for prop in props {
                    value_rows(prop, depth + 1, tools, rows, cx);
                }
            }
            None => rows.push(div().pl(px((depth + 1) as f32 * 14. + 16.)).text_size(px(11.)).text_color(style::faint_text()).child("…").into_any_element()),
        }
    }
}

fn table_grid(table: &Table) -> AnyElement {
    let cell = |text: String, head: bool| {
        div()
            .w(px(110.))
            .flex_none()
            .px(px(6.))
            .py(px(3.))
            .border_r_1()
            .border_color(style::veil(0.06))
            .overflow_hidden()
            .whitespace_nowrap()
            .text_ellipsis()
            .when(head, |cell| cell.font_weight(gpui::FontWeight::SEMIBOLD).text_color(style::muted()))
            .child(SharedString::from(text))
    };
    div()
        .id("console-table")
        .mt(px(4.))
        .overflow_x_scroll()
        .flex()
        .flex_col()
        .font_family(MONO)
        .text_size(px(11.))
        .border_1()
        .border_color(style::veil(0.08))
        .rounded(px(6.))
        .child(div().flex().bg(style::veil(0.05)).children(table.columns.iter().map(|column| cell(column.clone(), true))))
        .children(table.rows.iter().enumerate().map(|(index, row)| {
            div()
                .flex()
                .border_t_1()
                .border_color(style::veil(0.05))
                .when(index % 2 == 1, |row| row.bg(style::veil(0.025)))
                .children(row.iter().map(|value| cell(value.clone(), false)))
        }))
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_values_and_places() {
        let arg = Arg::from(&serde_json::json!({ "t": "object", "v": "{a: 1}", "id": 7, "k": "dentro" }));
        assert_eq!(arg.id, Some(7));
        assert_eq!(arg.key, "dentro");
        let element = Arg::from(&serde_json::json!({ "t": "element", "v": "<div>", "id": 3, "path": [1, 0, 2] }));
        assert_eq!(element.path, Some(vec![1, 0, 2]));
        assert_eq!(source_place("https://a.it/js/app.js:12:5"), Some(("https://a.it/js/app.js".into(), 12)));
        assert_eq!(source_place("https://a.it/app.js:40"), Some(("https://a.it/app.js".into(), 40)));
        assert_eq!(source_place("load.php:3"), None);
        assert_eq!(source_place("https://a.it:8080/app.js:3:1"), Some(("https://a.it:8080/app.js".into(), 3)));
        assert_eq!(source_place("https://a.it:8080/app.js"), None);
        let table = Table::from(&serde_json::json!({ "cols": ["(indice)", "a"], "rows": [["0", "1"], ["1", "2"]] })).expect("a table");
        assert_eq!(table.rows.len(), 2);
    }
}
