//! The tools' elements: the page's tree, opened a level at a time, the
//! element under the pointer lit in the page, the picker, and the chosen
//! element's box, styles and attributes. The page side is in
//! `devtools.js` (`__sailDom…`); a node is known by its path, the child
//! indices from `<html>`.

use std::collections::{HashMap, HashSet};
use std::ops::Range;

use gpui::{
    AnyElement, ClipboardItem, Context, Hsla, InteractiveElement, IntoElement, ParentElement, ScrollStrategy,
    SharedString, StatefulInteractiveElement, Styled, div, hsla, prelude::*, px, uniform_list,
};
use serde_json::Value;

use super::{Browser, MONO, Pane, action_link, chip, empty, toolbar};
use crate::style;
use crate::widgets::sized_icon;

const ROW: f32 = 22.;
/// An attribute's value, at most, in the tree.
const MOST_VALUE: usize = 240;
/// Each level of the tree, further in.
const INDENT: f32 = 11.;

/// A node of the page, as its tree shows it.
#[derive(Clone, Debug, PartialEq)]
pub enum Node {
    Element { tag: String, attrs: Vec<(String, String)>, children: usize, inline: Option<String> },
    Text(String),
    Comment(String),
}

impl Node {
    fn from(value: &Value) -> Self {
        let text = |key: &str| value.get(key).and_then(Value::as_str).unwrap_or_default().to_string();
        match value.get("t").and_then(Value::as_str) {
            Some("text") => Node::Text(text("text")),
            Some("comment") => Node::Comment(text("text")),
            _ => Node::Element {
                tag: text("tag"),
                attrs: value
                    .get("attrs")
                    .and_then(Value::as_array)
                    .map(|attrs| {
                        attrs
                            .iter()
                            .filter_map(|pair| {
                                let pair = pair.as_array()?;
                                Some((pair.first()?.as_str()?.to_string(), pair.get(1)?.as_str()?.to_string()))
                            })
                            .collect()
                    })
                    .unwrap_or_default(),
                children: value.get("n").and_then(Value::as_u64).unwrap_or_default() as usize,
                inline: value.get("inline").and_then(Value::as_str).map(str::to_string),
            },
        }
    }

    /// Whether it opens: an element with more than one line of text in it.
    fn opens(&self) -> bool {
        matches!(self, Node::Element { children, inline, .. } if *children > 0 && inline.is_none())
    }
}

/// The chosen element, in full.
#[derive(Clone, Debug, Default)]
pub struct Detail {
    pub tag: String,
    pub id: String,
    pub classes: String,
    pub selector: String,
    pub width: f64,
    pub height: f64,
    pub margin: [f64; 4],
    pub border: [f64; 4],
    pub padding: [f64; 4],
    pub styles: Vec<(String, String)>,
    pub attrs: Vec<(String, String)>,
    pub html: String,
}

impl Detail {
    fn from(text: &str) -> Option<Self> {
        let value: Value = serde_json::from_str(text).ok()?;
        let tag = value.get("tag")?.as_str()?.to_string();
        let text = |key: &str| value.get(key).and_then(Value::as_str).unwrap_or_default().to_string();
        let number = |key: &str| value.get(key).and_then(Value::as_f64).unwrap_or_default();
        let sides = |key: &str| {
            let mut out = [0.; 4];
            if let Some(list) = value.get(key).and_then(Value::as_array) {
                for (slot, item) in out.iter_mut().zip(list) {
                    *slot = item.as_f64().unwrap_or_default();
                }
            }
            out
        };
        let pairs = |key: &str| {
            value
                .get(key)
                .and_then(Value::as_array)
                .map(|list| {
                    list.iter()
                        .filter_map(|pair| {
                            let pair = pair.as_array()?;
                            Some((pair.first()?.as_str()?.to_string(), pair.get(1)?.as_str()?.to_string()))
                        })
                        .collect()
                })
                .unwrap_or_default()
        };
        Some(Self {
            tag,
            id: text("id"),
            classes: text("classes"),
            selector: text("selector"),
            width: number("width"),
            height: number("height"),
            margin: sides("margin"),
            border: sides("border"),
            padding: sides("padding"),
            styles: pairs("styles"),
            attrs: pairs("attrs"),
            html: text("html"),
        })
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum DetailTab {
    #[default]
    Box,
    Styles,
    Attributes,
}

/// What the tools know of the page's tree.
#[derive(Default)]
pub struct Tree {
    /// The root is on its way.
    pub loading: bool,
    root: Option<Node>,
    children: HashMap<Vec<usize>, Vec<Node>>,
    open: HashSet<Vec<usize>>,
    pub selected: Option<Vec<usize>>,
    detail: Option<Detail>,
    tab: DetailTab,
    pub picking: bool,
}

impl Tree {
    /// The rows in view: each open node's children under it.
    fn rows(&self) -> Vec<(Vec<usize>, usize, Node)> {
        let mut rows = Vec::new();
        if let Some(root) = &self.root {
            self.walk(Vec::new(), 0, root, &mut rows);
        }
        rows
    }

    fn walk(&self, path: Vec<usize>, depth: usize, node: &Node, rows: &mut Vec<(Vec<usize>, usize, Node)>) {
        rows.push((path.clone(), depth, node.clone()));
        if !self.open.contains(&path) {
            return;
        }
        if let Some(children) = self.children.get(&path) {
            for (index, child) in children.iter().enumerate() {
                let mut child_path = path.clone();
                child_path.push(index);
                self.walk(child_path, depth + 1, child, rows);
            }
        }
    }

    pub fn clear(&mut self) {
        *self = Tree::default();
    }

    pub fn is_empty(&self) -> bool {
        self.root.is_none()
    }
}

/// About how many points a node's row takes, to find the widest.
fn node_width(node: &Node) -> usize {
    let chars = match node {
        Node::Element { tag, attrs, inline, .. } => {
            tag.len() * 2
                + 5
                + attrs.iter().map(|(name, value)| name.len() + value.chars().count().min(MOST_VALUE) + 4).sum::<usize>()
                + inline.as_ref().map(|text| text.chars().count()).unwrap_or(0)
        }
        Node::Text(text) | Node::Comment(text) => text.chars().count() + 4,
    };
    chars * 7
}

/// A path as JavaScript reads it.
fn js_path(path: &[usize]) -> String {
    serde_json::to_string(path).unwrap_or_else(|_| "[]".into())
}

impl Browser {
    /// The tree from the top: `<html>`, open, with `<body>` open too.
    pub(super) fn load_tree(&mut self, cx: &mut Context<Self>) {
        let Some(tools) = &mut self.devtools else { return };
        tools.tree.clear();
        tools.tree.loading = true;
        let Some(root) = self.page_call("__sailDomRoot()".into()) else { return };
        cx.spawn(async move |this, cx| {
            let Ok(Ok(text)) = root.await else { return };
            let Ok(value) = serde_json::from_str::<Value>(&text) else { return };
            let node = Node::from(&value);
            let children = this
                .update(cx, |this, _| {
                    if let Some(tools) = &mut this.devtools {
                        tools.tree.root = Some(node);
                        tools.tree.loading = false;
                        tools.tree.open.insert(Vec::new());
                    }
                    this.page_call("__sailDomChildren([])".into())
                })
                .ok()
                .flatten();
            let Some(children) = children else { return };
            let Ok(Ok(text)) = children.await else { return };
            let nodes = parse_children(&text);
            let body = nodes.iter().position(|node| matches!(node, Node::Element { tag, .. } if tag == "body"));
            let _ = this.update(cx, |this, cx| {
                if let Some(tools) = &mut this.devtools {
                    tools.tree.children.insert(Vec::new(), nodes);
                }
                if let Some(body) = body {
                    this.open_node(vec![body], cx);
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// «Inspect Element» at a point of the page: the tools open on the
    /// elements, with the one there chosen.
    pub(in crate::browser) fn inspect_at(&mut self, tab: sail_core::TabId, x: f64, y: f64, window: &mut gpui::Window, cx: &mut Context<Self>) {
        if self.active != Some(tab) {
            self.activate(Some(tab), window, cx);
        }
        let Some(web) = self.tab(tab).and_then(|tab| tab.web.clone()) else { return };
        // The element is found before the tools open: they make the page
        // narrower, and it moves.
        web.set_devtools(true);
        let (sender, found) = futures::channel::oneshot::channel();
        web.devtools_eval(&format!("__sailDomPathAt({x}, {y})"), move |outcome| {
            let _ = sender.send(outcome);
        });
        if self.devtools.is_none() {
            self.toggle_devtools(window, cx);
        }
        if let Some(tools) = &mut self.devtools {
            tools.pane = Pane::Elements;
        }
        if self.devtools.as_ref().is_some_and(|tools| tools.tree.is_empty() && !tools.tree.loading) {
            self.load_tree(cx);
        }
        cx.spawn(async move |this, cx| {
            let Ok(Ok(text)) = found.await else { return };
            let path: Option<Vec<usize>> = serde_json::from_str(&text).ok().flatten();
            let _ = this.update(cx, |this, cx| this.reveal_node(path, cx));
        })
        .detach();
        cx.notify();
    }

    /// Opens a node, loading its children the first time.
    fn open_node(&mut self, path: Vec<usize>, cx: &mut Context<Self>) {
        let Some(tools) = &mut self.devtools else { return };
        tools.tree.open.insert(path.clone());
        if tools.tree.children.contains_key(&path) {
            cx.notify();
            return;
        }
        let Some(children) = self.page_call(format!("__sailDomChildren({})", js_path(&path))) else { return };
        cx.spawn(async move |this, cx| {
            let Ok(Ok(text)) = children.await else { return };
            let nodes = parse_children(&text);
            let _ = this.update(cx, |this, cx| {
                if let Some(tools) = &mut this.devtools {
                    tools.tree.children.insert(path, nodes);
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn toggle_node(&mut self, path: Vec<usize>, cx: &mut Context<Self>) {
        let open = self.devtools.as_ref().is_some_and(|tools| tools.tree.open.contains(&path));
        if open {
            if let Some(tools) = &mut self.devtools {
                tools.tree.open.remove(&path);
            }
            cx.notify();
        } else {
            self.open_node(path, cx);
        }
    }

    /// The arrows in the tree, as in Chrome: up and down to the element
    /// before or after, right to open (then into it), left to close (then
    /// to its parent). True when the key was one of them.
    fn tree_key(&mut self, key: &str, cx: &mut Context<Self>) -> bool {
        let Some(tools) = &self.devtools else { return false };
        let rows = tools.tree.rows();
        let elements: Vec<&(Vec<usize>, usize, Node)> = rows.iter().filter(|(_, _, node)| matches!(node, Node::Element { .. })).collect();
        let selected = tools.tree.selected.clone();
        let at = selected.as_ref().and_then(|path| elements.iter().position(|(row, _, _)| row == path));
        let target: Option<Vec<usize>> = match (key, at) {
            ("down", None) | ("up", None) => elements.first().map(|(path, _, _)| path.clone()),
            ("down", Some(at)) => elements.get(at + 1).map(|(path, _, _)| path.clone()),
            ("up", Some(at)) => at.checked_sub(1).and_then(|at| elements.get(at)).map(|(path, _, _)| path.clone()),
            ("right", Some(at)) => {
                let (path, _, node) = elements[at];
                if node.opens() && !tools.tree.open.contains(path) {
                    let path = path.clone();
                    self.open_node(path, cx);
                    return true;
                }
                elements.get(at + 1).filter(|(child, _, _)| child.len() > path.len()).map(|(child, _, _)| child.clone())
            }
            ("left", Some(at)) => {
                let (path, _, _) = elements[at];
                if tools.tree.open.contains(path) {
                    let path = path.clone();
                    if let Some(tools) = &mut self.devtools {
                        tools.tree.open.remove(&path);
                    }
                    cx.notify();
                    return true;
                }
                (!path.is_empty()).then(|| path[..path.len() - 1].to_vec())
            }
            _ => return false,
        };
        if let Some(target) = target {
            if let Some(row) = rows.iter().position(|(row, _, _)| *row == target) {
                tools.elements_scroll.scroll_to_item(row, ScrollStrategy::Nearest);
            }
            self.select_node(target, cx);
        }
        true
    }

    /// Chooses an element: it is lit in the page and told in full below.
    fn select_node(&mut self, path: Vec<usize>, cx: &mut Context<Self>) {
        let Some(tools) = &mut self.devtools else { return };
        tools.tree.selected = Some(path.clone());
        tools.tree.detail = None;
        self.mark_node(Some(&path));
        // The element chosen is $0 in the console.
        let _ = self.page_call(format!("__sailDomChosen({})", js_path(&path)));
        let Some(detail) = self.page_call(format!("__sailDomNode({})", js_path(&path))) else { return };
        cx.spawn(async move |this, cx| {
            let Ok(Ok(text)) = detail.await else { return };
            let detail = Detail::from(&text);
            let _ = this.update(cx, |this, cx| {
                if let Some(tools) = this.devtools.as_mut().filter(|tools| tools.tree.selected.as_ref() == Some(&path)) {
                    tools.tree.detail = detail;
                    // The details take the bottom of the panel: the row
                    // stays in sight above them.
                    if let Some(row) = tools.tree.rows().iter().position(|(row, _, _)| *row == path) {
                        tools.elements_scroll.scroll_to_item(row, ScrollStrategy::Nearest);
                    }
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    /// Lights an element in the page, or none.
    fn mark_node(&self, path: Option<&[usize]>) {
        let script = match path {
            Some(path) => format!("__sailDomMark({})", js_path(path)),
            None => "__sailDomMark(null)".into(),
        };
        let _ = self.page_call(script);
    }

    /// The picker: the next click in the page chooses an element.
    pub(super) fn toggle_picker(&mut self, cx: &mut Context<Self>) {
        let Some(tools) = &mut self.devtools else { return };
        tools.tree.picking = !tools.tree.picking;
        let on = tools.tree.picking;
        let _ = self.page_call(format!("__sailDomPick({on})"));
        cx.notify();
    }

    /// An element chosen in the page: the tree opens down to it.
    pub(super) fn reveal_node(&mut self, path: Option<Vec<usize>>, cx: &mut Context<Self>) {
        if let Some(tools) = &mut self.devtools {
            tools.tree.picking = false;
            tools.pane = Pane::Elements;
        }
        let Some(path) = path else {
            cx.notify();
            return;
        };
        cx.spawn(async move |this, cx| {
            // Each level on the way, loaded if needed.
            for depth in 0..path.len() {
                let prefix = path[..depth].to_vec();
                let pending = this
                    .update(cx, |this, _| {
                        let tools = this.devtools.as_mut()?;
                        tools.tree.open.insert(prefix.clone());
                        if tools.tree.children.contains_key(&prefix) {
                            None
                        } else {
                            this.page_call(format!("__sailDomChildren({})", js_path(&prefix)))
                        }
                    })
                    .ok()
                    .flatten();
                if let Some(pending) = pending {
                    let Ok(Ok(text)) = pending.await else { return };
                    let nodes = parse_children(&text);
                    let _ = this.update(cx, |this, _| {
                        if let Some(tools) = &mut this.devtools {
                            tools.tree.children.insert(prefix, nodes);
                        }
                    });
                }
            }
            let _ = this.update(cx, |this, cx| {
                this.select_node(path.clone(), cx);
                if let Some(tools) = &this.devtools
                    && let Some(row) = tools.tree.rows().iter().position(|(row, _, _)| *row == path)
                {
                    tools.elements_scroll.scroll_to_item(row, ScrollStrategy::Center);
                }
            });
        })
        .detach();
    }

    // MARK: Drawing

    pub(super) fn render_elements(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let tools = self.devtools.as_ref().expect("open");
        let tree = &tools.tree;
        let all_rows = tree.rows();
        let count = all_rows.len();
        // The widest row sets how far the tree scrolls sideways.
        let widest = all_rows
            .iter()
            .enumerate()
            .max_by_key(|(_, (_, depth, node))| depth * INDENT as usize + node_width(node))
            .map(|(index, _)| index);
        let tree_focus = tools.tree_focus.clone();
        let picking = tree.picking;
        let scroll = tools.elements_scroll.clone();
        let detail = tree.detail.clone();
        let tab = tree.tab;
        let selected = tree.selected.clone();
        let tools_row = vec![
            chip("dom-pick", if picking { "Clicca un elemento…" } else { "Scegli nella pagina" }, picking)
                .on_click(cx.listener(|this, _, _, cx| this.toggle_picker(cx)))
                .into_any_element(),
            chip("dom-refresh", "Aggiorna", false)
                .on_click(cx.listener(|this, _, _, cx| this.load_tree(cx)))
                .into_any_element(),
        ];
        let summary = match &detail {
            Some(detail) => format!("{} · {} × {}", detail.selector, trim(detail.width), trim(detail.height)),
            None => "Passa sopra un elemento per vederlo nella pagina".into(),
        };
        div()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .child(toolbar(tools_row, summary))
            .child(if count == 0 {
                empty("L'albero della pagina arriva qui. Se resta vuoto, ricarica la pagina con gli strumenti aperti.")
            } else {
                div()
                    .id("dom-tree")
                    .track_focus(&tree_focus)
                    .on_key_down(cx.listener(|this, event: &gpui::KeyDownEvent, _, cx| {
                        if this.tree_key(&event.keystroke.key, cx) {
                            cx.stop_propagation();
                        }
                    }))
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .flex_col()
                    .on_hover(cx.listener(|this, hovered: &bool, _, _| {
                        // Off the tree, the page shows the chosen one again.
                        if !*hovered {
                            let selected = this.devtools.as_ref().and_then(|tools| tools.tree.selected.clone());
                            this.mark_node(selected.as_deref());
                        }
                    }))
                    .child(
                uniform_list(
                    "devtools-elements",
                    count,
                    cx.processor(move |this: &mut Browser, range: Range<usize>, _, cx| {
                        let Some(tools) = &this.devtools else { return Vec::new() };
                        let rows = tools.tree.rows();
                        let selected = tools.tree.selected.clone();
                        let open = tools.tree.open.clone();
                        rows.get(range.clone())
                            .unwrap_or_default()
                            .iter()
                            .enumerate()
                            .map(|(offset, (path, depth, node))| {
                                let row = range.start + offset;
                                node_row(row, path, *depth, node, open.contains(path), selected.as_ref() == Some(path), cx)
                            })
                            .collect::<Vec<_>>()
                    }),
                )
                .track_scroll(&scroll)
                .with_horizontal_sizing_behavior(gpui::ListHorizontalSizingBehavior::Unconstrained)
                .with_width_from_item(widest)
                .flex_1()
                .min_h_0()
                    )
                .into_any_element()
            })
            .children(detail.zip(selected).map(|(detail, path)| render_detail(&detail, tab, path, cx)))
            .into_any_element()
    }
}

fn parse_children(text: &str) -> Vec<Node> {
    serde_json::from_str::<Vec<Value>>(text)
        .map(|list| list.iter().map(Node::from).collect())
        .unwrap_or_default()
}

/// `12`, `12.5`.
fn trim(number: f64) -> String {
    if (number - number.round()).abs() < 0.05 { format!("{}", number.round() as i64) } else { format!("{number:.1}") }
}

// The colors of the tree's parts.
fn tag_color() -> Hsla {
    hsla(330. / 360., 0.70, 0.75, 1.)
}
fn name_color() -> Hsla {
    hsla(30. / 360., 0.80, 0.72, 1.)
}
fn value_color() -> Hsla {
    hsla(200. / 360., 0.70, 0.75, 1.)
}

fn piece(text: impl Into<SharedString>, color: Hsla) -> AnyElement {
    div().flex_none().text_color(color).child(text.into()).into_any_element()
}

#[allow(clippy::too_many_arguments)]
fn node_row(
    row: usize,
    path: &[usize],
    depth: usize,
    node: &Node,
    open: bool,
    selected: bool,
    cx: &mut Context<Browser>,
) -> AnyElement {
    let opens = node.opens();
    let mut pieces: Vec<AnyElement> = Vec::new();
    let punctuation = style::faint_text();
    match node {
        Node::Element { tag, attrs, inline, .. } => {
            pieces.push(piece("<", punctuation));
            pieces.push(piece(tag.clone(), tag_color()));
            for (name, value) in attrs {
                pieces.push(piece(format!(" {name}"), name_color()));
                if !value.is_empty() {
                    pieces.push(piece("=\"", punctuation));
                    pieces.push(piece(value.chars().take(MOST_VALUE).collect::<String>(), value_color()));
                    pieces.push(piece("\"", punctuation));
                }
            }
            pieces.push(piece(">", punctuation));
            match inline {
                Some(text) => {
                    pieces.push(piece(text.clone(), style::text()));
                    pieces.push(piece(format!("</{tag}>"), punctuation));
                }
                None if opens && !open => pieces.push(piece(format!("…</{tag}>"), punctuation)),
                None if !opens => pieces.push(piece(format!("</{tag}>"), punctuation)),
                None => {}
            }
        }
        Node::Text(text) => pieces.push(piece(format!("\"{text}\""), style::text())),
        Node::Comment(text) => pieces.push(piece(format!("<!-- {text} -->"), hsla(150. / 360., 0.30, 0.55, 1.))),
    }
    let path = path.to_vec();
    let toggled = path.clone();
    let hovered = path.clone();
    let element = matches!(node, Node::Element { .. });
    div()
        .id(("dom-row", row))
        .w_full()
        .h(px(ROW))
        .flex()
        .items_center()
        .pl(px(6. + depth as f32 * INDENT))
        .pr(px(16.))
        .whitespace_nowrap()
        .font_family(MONO)
        .text_size(px(11.5))
        .cursor_pointer()
        .when(selected, |row| row.bg(style::accent().opacity(0.20)))
        .when(!selected, |row| row.hover(|row| row.bg(style::veil(0.06))))
        .on_hover(cx.listener(move |this, inside: &bool, _, _| {
            if *inside && element {
                this.mark_node(Some(&hovered));
            }
        }))
        .on_click(cx.listener(move |this, _, window, cx| {
            if let Some(tools) = &this.devtools {
                window.focus(&tools.tree_focus, cx);
            }
            if element {
                this.select_node(path.clone(), cx);
            }
        }))
        .child(
            div()
                .id(("dom-toggle", row))
                .w(px(14.))
                .h_full()
                .flex_none()
                .flex()
                .items_center()
                .when(opens, |toggle| {
                    toggle
                        .on_click(cx.listener(move |this, _, _, cx| {
                            cx.stop_propagation();
                            this.toggle_node(toggled.clone(), cx);
                        }))
                        .child(sized_icon(
                            if open { "icons/chevron-down.svg" } else { "icons/chevron-right.svg" },
                            style::faint_text(),
                            10.,
                        ))
                }),
        )
        .children(pieces)
        .into_any_element()
}

fn render_detail(detail: &Detail, tab: DetailTab, path: Vec<usize>, cx: &mut Context<Browser>) -> AnyElement {
    let tabs = [(DetailTab::Box, "Box"), (DetailTab::Styles, "Stili"), (DetailTab::Attributes, "Attributi")].map(
        |(id, label)| {
            chip(SharedString::from(format!("detail-{label}")), label, tab == id).on_click(cx.listener(move |this, _, _, cx| {
                if let Some(tools) = &mut this.devtools {
                    tools.tree.tab = id;
                }
                cx.notify();
            }))
        },
    );
    let body: AnyElement = match tab {
        DetailTab::Box => box_model(detail),
        DetailTab::Styles => pairs(&detail.styles, "Nessuno stile particolare."),
        DetailTab::Attributes => pairs(&detail.attrs, "Nessun attributo."),
    };
    let selector = detail.selector.clone();
    let html = detail.html.clone();
    div()
        .id("dom-detail")
        .h(px(270.))
        .flex_none()
        .flex()
        .flex_col()
        .border_t_1()
        .border_color(style::veil(0.08))
        .bg(style::veil(0.03))
        .child(
            div()
                .flex_none()
                .flex()
                .items_center()
                .gap(px(3.))
                .px(px(8.))
                .py(px(6.))
                .children(tabs)
                .child(div().flex_1())
                .child(action_link("copy-selector", "Selettore", move |_, _, cx| {
                    cx.write_to_clipboard(ClipboardItem::new_string(selector.clone()));
                }))
                .child(div().w(px(10.)))
                .child(action_link("copy-html", "HTML", move |_, _, cx| {
                    cx.write_to_clipboard(ClipboardItem::new_string(html.clone()));
                }))
                .child(div().w(px(10.)))
                .child(action_link(
                    "show-node",
                    "Mostra",
                    cx.listener(move |this, _, _, _| {
                        let _ = this.page_call(format!("__sailDomShow({})", js_path(&path)));
                    }),
                )),
        )
        .child(div().id("dom-detail-body").flex_1().min_h_0().overflow_y_scroll().px(px(12.)).pb(px(12.)).child(body))
        .into_any_element()
}

/// The box model: margin, border, padding around the content, as boxes
/// one inside the other with their sizes on each side.
fn box_model(detail: &Detail) -> AnyElement {
    fn layer(label: &'static str, sides: [f64; 4], tint: Hsla, inner: AnyElement) -> AnyElement {
        let value = |number: f64| -> SharedString { if number == 0. { "–".into() } else { trim(number).into() } };
        div()
            .relative()
            .flex()
            .flex_col()
            .items_center()
            .px(px(4.))
            .py(px(2.))
            .rounded(px(6.))
            .bg(tint)
            .border_1()
            .border_color(hsla(tint.h, tint.s, tint.l, 0.35))
            .text_size(px(10.5))
            .child(
                div()
                    .w_full()
                    .flex()
                    .child(div().flex_none().text_size(px(9.5)).text_color(style::faint_text()).child(label))
                    .child(div().flex_1().flex().justify_center().child(value(sides[0])))
                    .child(div().w(px(36.))),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .child(div().w(px(26.)).flex().justify_center().child(value(sides[3])))
                    .child(inner)
                    .child(div().w(px(26.)).flex().justify_center().child(value(sides[1]))),
            )
            .child(div().child(value(sides[2])))
            .into_any_element()
    }
    let content = div()
        .px(px(14.))
        .py(px(8.))
        .rounded(px(4.))
        .bg(hsla(212. / 360., 0.70, 0.60, 0.25))
        .text_size(px(11.))
        .child(SharedString::from(format!("{} × {}", trim(detail.width), trim(detail.height))))
        .into_any_element();
    let padding = layer("padding", detail.padding, hsla(150. / 360., 0.55, 0.50, 0.16), content);
    let border = layer("border", detail.border, hsla(48. / 360., 0.80, 0.55, 0.14), padding);
    let margin = layer("margin", detail.margin, hsla(25. / 360., 0.85, 0.55, 0.14), border);
    div()
        .pt(px(4.))
        .flex()
        .flex_col()
        .items_center()
        .gap(px(10.))
        .child(margin)
        .child(
            div()
                .font_family(MONO)
                .text_size(px(11.))
                .text_color(style::muted())
                .child(SharedString::from(
                    format!(
                        "<{}{}{}>",
                        detail.tag,
                        if detail.id.is_empty() { String::new() } else { format!(" id=\"{}\"", detail.id) },
                        if detail.classes.is_empty() { String::new() } else { format!(" class=\"{}\"", detail.classes) }
                    )
                    .chars()
                    .take(160)
                    .collect::<String>(),
                )),
        )
        .into_any_element()
}

fn pairs(rows: &[(String, String)], nothing: &'static str) -> AnyElement {
    if rows.is_empty() {
        return div().pt(px(6.)).text_size(px(12.)).text_color(style::faint_text()).child(nothing).into_any_element();
    }
    div()
        .pt(px(2.))
        .flex()
        .flex_col()
        .children(rows.iter().map(|(name, value)| {
            div()
                .py(px(3.))
                .flex()
                .gap(px(10.))
                .border_b_1()
                .border_color(style::veil(0.04))
                .font_family(MONO)
                .text_size(px(11.5))
                .child(div().w(px(150.)).flex_none().overflow_hidden().text_ellipsis().whitespace_nowrap().text_color(name_color()).child(SharedString::from(name.clone())))
                .child(div().flex_1().min_w_0().child(SharedString::from(value.chars().take(600).collect::<String>())))
        }))
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_nodes_and_rows() {
        let html = Node::from(&serde_json::json!({"t": "el", "tag": "html", "attrs": [["lang", "it"]], "n": 2}));
        assert!(html.opens());
        let title = Node::from(&serde_json::json!({"t": "el", "tag": "title", "attrs": [], "n": 1, "inline": "Ciao"}));
        assert!(!title.opens());
        let mut tree = Tree { root: Some(html), ..Default::default() };
        tree.open.insert(Vec::new());
        tree.children.insert(Vec::new(), vec![title, Node::Text("testo".into())]);
        let rows = tree.rows();
        assert_eq!(rows.len(), 3);
        assert_eq!(rows[2].0, vec![1]);
        assert_eq!(rows[2].1, 1);
        assert_eq!(js_path(&[0, 3]), "[0,3]");
        assert_eq!(trim(12.0), "12");
        assert_eq!(trim(12.25), "12.2");
    }

    #[test]
    fn reads_a_detail() {
        let detail = Detail::from(r##"{"tag":"div","id":"x","classes":"a b","selector":"#x","width":100,"height":20.5,
            "margin":[1,2,3,4],"border":[0,0,0,0],"padding":[8,8,8,8],"styles":[["display","flex"]],"attrs":[["id","x"]],"html":"<div id=\"x\"></div>"}"##)
        .expect("a detail");
        assert_eq!(detail.margin, [1., 2., 3., 4.]);
        assert_eq!(detail.styles[0].1, "flex");
    }
}
