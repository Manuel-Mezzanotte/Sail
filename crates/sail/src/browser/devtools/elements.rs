//! The tools' elements: the page's tree, opened a level at a time and kept
//! as the page changes, the element under the pointer lit in the page with
//! its boxes, the picker, finding in the tree, the menu of an element
//! (copy it, force its states, hide it, take it away, edit it as HTML),
//! and the chosen element in full below (`detail.rs`). The page side is in
//! `devtools.js` (`__sailDom…`); a node is known by its path, the child
//! indices from `<html>` (a shadow root first among its host's children).

use std::collections::{HashMap, HashSet};
use std::ops::Range;

use gpui::{
    AnyElement, ClipboardItem, Context, Hsla, InteractiveElement, IntoElement, MouseButton, MouseDownEvent, ParentElement,
    ScrollStrategy, SharedString, StatefulInteractiveElement, Styled, Window, div, hsla, prelude::*, px, uniform_list,
};
use gpui_component::Sizable as _;
use gpui_component::input::Input;
use serde_json::Value;

use super::{Browser, MONO, Pane, chip, empty, field_size, small_badge};
use crate::style;
use crate::widgets::sized_icon;

mod detail;

pub use detail::DetailTab;
use detail::{Data, Detail, Edit};

const ROW: f32 = 22.;
/// An attribute's value, at most, in the tree.
const MOST_VALUE: usize = 240;
/// Each level of the tree, further in.
const INDENT: f32 = 11.;

/// A node of the page, as its tree shows it.
#[derive(Clone, Debug, PartialEq)]
pub enum Node {
    Element {
        tag: String,
        attrs: Vec<(String, String)>,
        children: usize,
        inline: Option<String>,
        /// `flex` or `grid`, shown as a badge.
        layout: String,
        /// Hidden from the tools (Chrome's H).
        hidden: bool,
    },
    Text(String),
    Comment(String),
    /// A shadow root, open or closed.
    Shadow { mode: String, children: usize },
}

impl Node {
    fn from(value: &Value) -> Self {
        let text = |key: &str| value.get(key).and_then(Value::as_str).unwrap_or_default().to_string();
        let count = value.get("n").and_then(Value::as_u64).unwrap_or_default() as usize;
        match value.get("t").and_then(Value::as_str) {
            Some("text") => Node::Text(text("text")),
            Some("comment") => Node::Comment(text("text")),
            Some("shadow") => Node::Shadow { mode: text("text"), children: count },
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
                children: count,
                inline: value.get("inline").and_then(Value::as_str).map(str::to_string),
                layout: text("lay"),
                hidden: value.get("hid").and_then(Value::as_bool).unwrap_or_default(),
            },
        }
    }

    /// Whether it opens: an element with more than one line of text in it,
    /// a shadow root with something in it.
    fn opens(&self) -> bool {
        match self {
            Node::Element { children, inline, .. } => *children > 0 && inline.is_none(),
            Node::Shadow { children, .. } => *children > 0,
            _ => false,
        }
    }

    /// How a crumb tells it: `div#main.wide`.
    fn crumb(&self) -> String {
        match self {
            Node::Element { tag, attrs, .. } => {
                let id = attrs.iter().find(|(name, _)| name == "id").map(|(_, id)| format!("#{id}")).unwrap_or_default();
                let class = attrs
                    .iter()
                    .find(|(name, _)| name == "class")
                    .and_then(|(_, classes)| classes.split_whitespace().next().map(|class| format!(".{class}")))
                    .unwrap_or_default();
                format!("{tag}{id}{class}")
            }
            Node::Shadow { .. } => "#shadow-root".into(),
            Node::Text(_) => "#text".into(),
            Node::Comment(_) => "#comment".into(),
        }
    }

    /// Its kind, to know it again after the page changed.
    fn kind(&self) -> &str {
        match self {
            Node::Element { tag, .. } => tag,
            Node::Text(_) => "#text",
            Node::Comment(_) => "#comment",
            Node::Shadow { .. } => "#shadow",
        }
    }

    fn is_element(&self) -> bool {
        matches!(self, Node::Element { .. })
    }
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
    pub picking: bool,
    /// The tab of the chosen element in view, and what the tabs read.
    tab: DetailTab,
    data: Data,
    editing: Option<Edit>,
    /// The words found, where, and which is shown.
    searched: String,
    found: Vec<Vec<usize>>,
    found_at: usize,
    /// The page changed while the elements were out of sight.
    stale: bool,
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

    /// The node at a path, as last read.
    fn node(&self, path: &[usize]) -> Option<&Node> {
        match path.split_last() {
            None => self.root.as_ref(),
            Some((last, parent)) => self.children.get(parent)?.get(*last),
        }
    }

    /// Everything read again, the tab and its choices kept.
    pub fn clear(&mut self) {
        let tab = self.tab;
        let options = self.data.options;
        *self = Tree::default();
        self.tab = tab;
        self.data.options = options;
    }

    pub fn is_empty(&self) -> bool {
        self.root.is_none()
    }

    pub fn set_tab(&mut self, tab: DetailTab) {
        self.tab = tab;
    }

    pub fn is_editing_html(&self) -> bool {
        self.editing == Some(Edit::Html)
    }

    /// A node's children read again after the page changed: what was open
    /// or chosen under it follows its node to where it is now. True when
    /// the chosen element is among them and changed.
    fn replace_children(&mut self, path: &[usize], new: Vec<Node>) -> bool {
        let old = self.children.get(path).cloned().unwrap_or_default();
        let moves = align(&old, &new);
        let depth = path.len();
        let remap = |key: &Vec<usize>| -> Option<Vec<usize>> {
            if key.len() <= depth || key[..depth] != *path {
                return Some(key.clone());
            }
            let to = moves.get(key[depth]).copied().flatten()?;
            let mut moved = key.clone();
            moved[depth] = to;
            Some(moved)
        };
        self.children = std::mem::take(&mut self.children).into_iter().filter_map(|(key, nodes)| Some((remap(&key)?, nodes))).collect();
        self.open = std::mem::take(&mut self.open).into_iter().filter_map(|key| remap(&key)).collect();
        let mut changed = false;
        if let Some(selected) = self.selected.clone() {
            match remap(&selected) {
                Some(moved) => {
                    // The chosen one itself told anew: its details too.
                    if moved.len() == depth + 1 && moved[..depth] == *path {
                        changed = old.get(selected[depth]) != new.get(moved[depth]);
                    }
                    self.selected = Some(moved);
                }
                None => {
                    self.selected = None;
                    self.detail = None;
                    self.data.clear();
                }
            }
        }
        // The places found may have moved: Enter finds them again.
        self.found.clear();
        self.searched.clear();
        self.children.insert(path.to_vec(), new);
        changed
    }
}

/// Where each old child is among the new ones, if still there: in order,
/// the same node, or nodes put before it, or itself taken away, or itself
/// changed in place.
fn align(old: &[Node], new: &[Node]) -> Vec<Option<usize>> {
    let mut moves = vec![None; old.len()];
    let mut next = 0;
    for (index, node) in old.iter().enumerate() {
        if next >= new.len() {
            break;
        }
        if new[next] == *node {
            moves[index] = Some(next);
            next += 1;
        } else if let Some(ahead) = new[next..].iter().take(8).position(|candidate| candidate == node) {
            moves[index] = Some(next + ahead);
            next += ahead + 1;
        } else if old.get(index + 1) == Some(&new[next]) {
            // Taken away.
        } else if new[next].kind() == node.kind() {
            moves[index] = Some(next);
            next += 1;
        }
    }
    moves
}

/// About how many points a node's row takes, to find the widest.
fn node_width(node: &Node) -> usize {
    let chars = match node {
        Node::Element { tag, attrs, inline, layout, .. } => {
            tag.len() * 2
                + 5
                + attrs.iter().map(|(name, value)| name.len() + value.chars().count().min(MOST_VALUE) + 4).sum::<usize>()
                + inline.as_ref().map(|text| text.chars().count()).unwrap_or(0)
                + if layout.is_empty() { 0 } else { 6 }
        }
        Node::Text(text) | Node::Comment(text) => text.chars().count() + 4,
        Node::Shadow { mode, .. } => mode.len() + 16,
    };
    chars * 7
}

/// A path as JavaScript reads it.
fn js_path(path: &[usize]) -> String {
    serde_json::to_string(path).unwrap_or_else(|_| "[]".into())
}

fn json(text: &str) -> String {
    serde_json::to_string(text).unwrap_or_else(|_| "\"\"".into())
}

impl Browser {
    /// The tree from the top: `<html>`, open, with `<body>` open too; from
    /// then on the page tells what changes.
    pub(super) fn load_tree(&mut self, cx: &mut Context<Self>) {
        let Some(tools) = &mut self.devtools else { return };
        tools.tree.clear();
        tools.tree.loading = true;
        let _ = self.page_call("__sailDomWatch(true)".into());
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

    /// The elements in view again: if the page changed meanwhile, the tree
    /// is read again, open down to the element that was chosen.
    pub(super) fn show_elements(&mut self, cx: &mut Context<Self>) {
        let Some(tools) = &self.devtools else { return };
        if tools.tree.is_empty() {
            if !tools.tree.loading {
                self.load_tree(cx);
            }
            return;
        }
        if tools.tree.stale {
            let selected = tools.tree.selected.clone();
            self.load_tree(cx);
            if selected.is_some() {
                self.reveal_node(selected, cx);
            }
        }
    }

    /// «Inspect Element» at a point of the page: the tools open on the
    /// elements, with the one there chosen.
    pub(in crate::browser) fn inspect_at(&mut self, tab: sail_core::TabId, x: f64, y: f64, window: &mut Window, cx: &mut Context<Self>) {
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

    /// The keys in the tree, as in Chrome: the arrows move (right opens,
    /// left closes), H hides, ⌫ takes away, ⌘Z undoes, F2 edits as HTML.
    /// True when the key was one of them.
    fn tree_key(&mut self, keystroke: &gpui::Keystroke, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let modifiers = keystroke.modifiers;
        let plain = !modifiers.platform && !modifiers.control && !modifiers.alt;
        let selected = self.devtools.as_ref().and_then(|tools| tools.tree.selected.clone());
        match keystroke.key.as_str() {
            "z" if modifiers.platform => {
                self.undo_dom(cx);
                return true;
            }
            "h" if plain && !modifiers.shift => {
                if let Some(path) = selected {
                    self.hide_node(path, cx);
                }
                return true;
            }
            "backspace" | "delete" if plain => {
                if let Some(path) = selected {
                    self.delete_node(path, cx);
                }
                return true;
            }
            "f2" => {
                let html = self.devtools.as_ref().and_then(|tools| tools.tree.detail.as_ref().map(|detail| detail.html.clone()));
                if let Some(html) = html {
                    self.start_edit(Edit::Html, html, window, cx);
                }
                return true;
            }
            _ => {}
        }
        if !plain {
            return false;
        }
        let Some(tools) = &self.devtools else { return false };
        let rows = tools.tree.rows();
        let elements: Vec<&(Vec<usize>, usize, Node)> = rows.iter().filter(|(_, _, node)| node.is_element()).collect();
        let at = selected.as_ref().and_then(|path| elements.iter().position(|(row, _, _)| row == path));
        let target: Option<Vec<usize>> = match (keystroke.key.as_str(), at) {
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
                // To the parent element (past a shadow root).
                let mut parent = path.clone();
                loop {
                    if parent.pop().is_none() {
                        break None;
                    }
                    if tools.tree.node(&parent).is_some_and(Node::is_element) {
                        break Some(parent);
                    }
                }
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

    /// Chooses an element: it is $0 in the console, and it is told in full
    /// below. The page lights it only while the pointer is on its row, as
    /// in Chrome: a choice kept lit covered the page (the whole of it, for
    /// `body`).
    fn select_node(&mut self, path: Vec<usize>, cx: &mut Context<Self>) {
        let Some(tools) = &mut self.devtools else { return };
        if tools.tree.selected.as_ref() != Some(&path) {
            tools.tree.detail = None;
            tools.tree.data.clear();
            tools.tree.editing = None;
        }
        tools.tree.selected = Some(path.clone());
        let _ = self.page_call(format!("__sailDomChosen({})", js_path(&path)));
        self.load_detail(path, true, cx);
        cx.notify();
    }

    /// The chosen element read again, as it is now.
    pub(super) fn refresh_selected(&mut self, cx: &mut Context<Self>) {
        let Some(path) = self.devtools.as_ref().and_then(|tools| tools.tree.selected.clone()) else { return };
        self.load_detail(path, false, cx);
    }

    fn load_detail(&mut self, path: Vec<usize>, scroll: bool, cx: &mut Context<Self>) {
        let Some(detail) = self.page_call(format!("__sailDomNode({})", js_path(&path))) else { return };
        cx.spawn(async move |this, cx| {
            let Ok(Ok(text)) = detail.await else { return };
            let detail = Detail::from(&text);
            let _ = this.update(cx, |this, cx| {
                if let Some(tools) = this.devtools.as_mut().filter(|tools| tools.tree.selected.as_ref() == Some(&path)) {
                    tools.tree.detail = detail;
                    // The details take the bottom of the panel: the row
                    // stays in sight above them.
                    if scroll && let Some(row) = tools.tree.rows().iter().position(|(row, _, _)| *row == path) {
                        tools.elements_scroll.scroll_to_item(row, ScrollStrategy::Nearest);
                    }
                }
                cx.notify();
            });
        })
        .detach();
        self.load_detail_tab(cx);
    }

    /// Lights an element in the page, or none.
    fn mark_node(&self, path: Option<&[usize]>) {
        let script = match path {
            Some(path) => format!("__sailDomMark({})", js_path(path)),
            None => "__sailDomMark(null)".into(),
        };
        let _ = self.page_call(script);
    }

    /// Nothing lit in the page and the picker off: when another pane
    /// opens, and before the tools close or follow another tab.
    pub(in crate::browser) fn unmark_page(&mut self) {
        let picking = self.devtools.as_mut().is_some_and(|tools| std::mem::take(&mut tools.tree.picking));
        self.mark_node(None);
        if picking {
            let _ = self.page_call("__sailDomPick(false)".into());
        }
    }

    /// The picker: the next click in the page chooses an element.
    pub(super) fn toggle_picker(&mut self, cx: &mut Context<Self>) {
        let Some(tools) = &mut self.devtools else { return };
        tools.tree.picking = !tools.tree.picking;
        let on = tools.tree.picking;
        let _ = self.page_call(format!("__sailDomPick({on})"));
        cx.notify();
    }

    /// An element chosen in the page (or found): the tree opens down to it.
    pub(super) fn reveal_node(&mut self, path: Option<Vec<usize>>, cx: &mut Context<Self>) {
        if let Some(tools) = &mut self.devtools {
            tools.tree.picking = false;
            tools.pane = Pane::Elements;
        }
        // A tree not read yet is read now, not after: it would start again
        // without the element.
        if self.devtools.as_ref().is_some_and(|tools| tools.tree.is_empty() && !tools.tree.loading) {
            self.load_tree(cx);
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

    // MARK: The page changes

    /// The page changed under these places: those the tree shows are read
    /// again (all of it later, if the elements are out of sight).
    pub(super) fn dom_changed(&mut self, paths: Vec<Vec<usize>>, cx: &mut Context<Self>) {
        let Some(tools) = &mut self.devtools else { return };
        if tools.tree.is_empty() {
            return;
        }
        if tools.pane != Pane::Elements {
            tools.tree.stale = true;
            return;
        }
        let mut wanted: Vec<Vec<usize>> = paths.into_iter().filter(|path| tools.tree.children.contains_key(path)).collect();
        wanted.sort();
        wanted.dedup();
        // A place inside another one that changed is read with it.
        let outer: Vec<Vec<usize>> =
            wanted.iter().filter(|path| !wanted.iter().any(|other| other.len() < path.len() && path.starts_with(other))).cloned().collect();
        for path in outer {
            self.refresh_children(path, cx);
        }
    }

    fn refresh_children(&mut self, path: Vec<usize>, cx: &mut Context<Self>) {
        let Some(pending) = self.page_call(format!("__sailDomChildren({})", js_path(&path))) else { return };
        cx.spawn(async move |this, cx| {
            let Ok(Ok(text)) = pending.await else { return };
            let nodes = parse_children(&text);
            let _ = this.update(cx, |this, cx| {
                let Some(tools) = &mut this.devtools else { return };
                if !tools.tree.children.contains_key(&path) {
                    return;
                }
                if tools.tree.replace_children(&path, nodes) {
                    this.refresh_selected(cx);
                }
                cx.notify();
            });
        })
        .detach();
    }

    // MARK: Finding

    /// Enter in the field: the words found (their first place), or the next
    /// place (⇧ the one before).
    pub(super) fn search_dom(&mut self, backwards: bool, cx: &mut Context<Self>) {
        let Some(tools) = &mut self.devtools else { return };
        let query = tools.dom_search.read(cx).value().trim().to_string();
        if query.is_empty() {
            tools.tree.found.clear();
            tools.tree.searched.clear();
            cx.notify();
            return;
        }
        if query == tools.tree.searched && !tools.tree.found.is_empty() {
            let count = tools.tree.found.len();
            tools.tree.found_at = if backwards { (tools.tree.found_at + count - 1) % count } else { (tools.tree.found_at + 1) % count };
            let path = tools.tree.found[tools.tree.found_at].clone();
            self.reveal_node(Some(path), cx);
            return;
        }
        let Some(pending) = self.page_call(format!("__sailDomSearch({})", json(&query))) else { return };
        cx.spawn(async move |this, cx| {
            let Ok(Ok(text)) = pending.await else { return };
            let found: Vec<Vec<usize>> = serde_json::from_str(&text).unwrap_or_default();
            let _ = this.update(cx, |this, cx| {
                let first = found.first().cloned();
                if first.is_some() {
                    this.reveal_node(first, cx);
                }
                let Some(tools) = &mut this.devtools else { return };
                tools.tree.searched = query;
                tools.tree.found_at = 0;
                tools.tree.found = found;
                cx.notify();
            });
        })
        .detach();
    }

    fn step_search(&mut self, backwards: bool, cx: &mut Context<Self>) {
        self.search_dom(backwards, cx);
    }

    // MARK: Changing the page

    fn hide_node(&mut self, path: Vec<usize>, cx: &mut Context<Self>) {
        let Some(done) = self.page_call(format!("__sailDomHide({})", js_path(&path))) else { return };
        let parent = path[..path.len().saturating_sub(1)].to_vec();
        cx.spawn(async move |this, cx| {
            let _ = done.await;
            let _ = this.update(cx, |this, cx| {
                this.refresh_children(parent, cx);
                this.refresh_selected(cx);
            });
        })
        .detach();
    }

    fn delete_node(&mut self, path: Vec<usize>, cx: &mut Context<Self>) {
        if path.is_empty() {
            return;
        }
        let Some(done) = self.page_call(format!("__sailDomRemove({})", js_path(&path))) else { return };
        let parent = path[..path.len() - 1].to_vec();
        cx.spawn(async move |this, cx| {
            let Ok(Ok(outcome)) = done.await else { return };
            if outcome != "ok" {
                return;
            }
            let _ = this.update(cx, |this, cx| {
                // The parent chosen in its place, as the page tells the change.
                if !parent.is_empty() {
                    this.select_node(parent, cx);
                }
            });
        })
        .detach();
    }

    fn undo_dom(&mut self, cx: &mut Context<Self>) {
        let Some(done) = self.page_call("__sailDomUndo()".into()) else { return };
        let parent = self.devtools.as_ref().and_then(|tools| tools.tree.selected.clone()).map(|path| path[..path.len().saturating_sub(1)].to_vec());
        cx.spawn(async move |this, cx| {
            let _ = done.await;
            let _ = this.update(cx, |this, cx| {
                if let Some(parent) = parent {
                    this.refresh_children(parent, cx);
                }
                this.refresh_selected(cx);
            });
        })
        .detach();
    }

    /// The element as a global of the console (temp1…), shown there.
    fn store_node(&mut self, path: Vec<usize>, cx: &mut Context<Self>) {
        let Some(name) = self.page_call(format!("__sailDomStore({})", js_path(&path))) else { return };
        cx.spawn(async move |this, cx| {
            let Ok(Ok(name)) = name.await else { return };
            if name.is_empty() {
                return;
            }
            let _ = this.update(cx, |this, cx| {
                if let Some(tools) = &mut this.devtools {
                    tools.pane = Pane::Console;
                }
                this.run_console(name, cx);
            });
        })
        .detach();
    }

    // MARK: The element's menu

    pub(super) fn show_node_menu(&mut self, position: gpui::Point<gpui::Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        use gpui_component::native_menu::NativeMenu;

        use crate::browser::DomAction;
        let Some(tools) = &self.devtools else { return };
        let Some(path) = tools.tree.selected.clone() else { return };
        let element = tools.tree.node(&path).is_some_and(Node::is_element);
        let hidden = matches!(tools.tree.node(&path), Some(Node::Element { hidden: true, .. }));
        let states = tools.tree.data.states.clone();
        let action = |name: &str| -> Box<dyn gpui::Action> { Box::new(DomAction(name.to_string())) };
        let copy = NativeMenu::new()
            .menu("Selettore", action("copy-selector"))
            .menu("Percorso JS", action("copy-jspath"))
            .menu("XPath", action("copy-xpath"))
            .menu("XPath completo", action("copy-fullxpath"))
            .separator()
            .menu("Elemento (HTML)", action("copy-html"))
            .menu("HTML interno", action("copy-inner"))
            .menu("Testo", action("copy-text"))
            .menu("Stili", action("copy-styles"));
        let mut force = NativeMenu::new();
        for state in ["hover", "active", "focus", "focus-visible", "focus-within", "visited", "target"] {
            force = force.menu_with_check(format!(":{state}"), states.iter().any(|on| on == state), action(&format!("force-{state}")));
        }
        let menu = NativeMenu::new()
            .menu_with_disabled("Modifica come HTML", !element, action("edit-html"))
            .menu_with_disabled("Aggiungi attributo", !element, action("add-attr"))
            .submenu("Copia", copy)
            .separator()
            .submenu("Forza lo stato", force)
            .menu_with_disabled("Nuova regola di stile", !element, action("new-rule"))
            .separator()
            .menu_with_disabled("Mostra nella pagina", !element, action("show"))
            .menu_with_disabled(if hidden { "Mostra di nuovo" } else { "Nascondi" }, !element, action("hide"))
            .menu_with_disabled("Elimina", path.is_empty(), action("delete"))
            .separator()
            .menu("Salva come variabile globale", action("store"))
            .menu("Annulla l'ultima modifica", action("undo"));
        window.focus(&self.focus, cx);
        menu.show(position, window, cx);
    }

    pub(in crate::browser) fn on_dom_action(&mut self, action: &crate::browser::DomAction, window: &mut Window, cx: &mut Context<Self>) {
        let Some(path) = self.devtools.as_ref().and_then(|tools| tools.tree.selected.clone()) else { return };
        let what = action.0.as_str();
        let at = js_path(&path);
        if let Some(kind) = what.strip_prefix("copy-") {
            let Some(pending) = self.page_call(format!("__sailDomCopy({at}, {})", json(kind))) else { return };
            cx.spawn(async move |this, cx| {
                let Ok(Ok(text)) = pending.await else { return };
                let _ = this.update(cx, |_, cx| cx.write_to_clipboard(ClipboardItem::new_string(text)));
            })
            .detach();
            return;
        }
        if let Some(state) = what.strip_prefix("force-") {
            self.force_state(state.to_string(), cx);
            return;
        }
        match what {
            "edit-html" => {
                let html = self.devtools.as_ref().and_then(|tools| tools.tree.detail.as_ref().map(|detail| detail.html.clone()));
                self.start_edit(Edit::Html, html.unwrap_or_default(), window, cx);
            }
            "add-attr" => self.start_edit(Edit::Attr { name: String::new() }, String::new(), window, cx),
            "new-rule" => self.new_rule(cx),
            "show" => {
                let _ = self.page_call(format!("__sailDomShow({at})"));
            }
            "hide" => self.hide_node(path, cx),
            "delete" => self.delete_node(path, cx),
            "store" => self.store_node(path, cx),
            "undo" => self.undo_dom(cx),
            _ => {}
        }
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
        let selected = tree.selected.clone();
        let search = tools.dom_search.clone();
        let found = (!tree.found.is_empty()).then(|| (tree.found_at + 1, tree.found.len()));
        let searched_nothing = !tree.searched.is_empty() && tree.found.is_empty();
        let summary = match &tree.detail {
            Some(detail) => format!("{} · {} × {}", detail.selector, trim(detail.width), trim(detail.height)),
            None => "Passa sopra un elemento per vederlo nella pagina".into(),
        };
        let crumbs = selected.as_ref().map(|path| crumbs(tree, path, cx));
        let detail = self.render_detail(cx);
        let arrow = |id: &'static str, icon: &'static str, backwards: bool, cx: &mut Context<Self>| {
            div()
                .id(id)
                .size(px(20.))
                .flex()
                .flex_none()
                .items_center()
                .justify_center()
                .rounded(px(5.))
                .cursor_pointer()
                .hover(|arrow| arrow.bg(style::veil(0.08)))
                .on_click(cx.listener(move |this, _, _, cx| this.step_search(backwards, cx)))
                .child(sized_icon(icon, style::muted(), 12.))
        };
        div()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .child(
                div()
                    .flex_none()
                    .flex()
                    .flex_col()
                    .gap(px(4.))
                    .px(px(8.))
                    .py(px(6.))
                    .border_b_1()
                    .border_color(style::veil(0.06))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(6.))
                            .child(
                                chip("dom-pick", if picking { "Clicca un elemento…" } else { "Scegli nella pagina" }, picking)
                                    .on_click(cx.listener(|this, _, _, cx| this.toggle_picker(cx))),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .h(px(26.))
                                    .px(px(8.))
                                    .flex()
                                    .items_center()
                                    .gap(px(6.))
                                    .rounded(px(7.))
                                    .bg(style::veil(0.05))
                                    .child(sized_icon("icons/search.svg", style::faint_text(), 12.))
                                    .child(div().flex_1().min_w_0().child(Input::new(&search).appearance(false).cleanable(false).with_size(field_size())))
                                    .when_some(found, |field, (at, total)| {
                                        field.child(div().flex_none().text_size(px(10.5)).text_color(style::faint_text()).child(SharedString::from(format!("{at} di {total}"))))
                                    })
                                    .when(searched_nothing, |field| {
                                        field.child(div().flex_none().text_size(px(10.5)).text_color(style::faint_text()).child("nessuno"))
                                    }),
                            )
                            .child(arrow("dom-search-up", "icons/chevron-up.svg", true, cx))
                            .child(arrow("dom-search-down", "icons/chevron-down.svg", false, cx))
                            .child(
                                div()
                                    .id("dom-refresh")
                                    .size(px(22.))
                                    .flex()
                                    .flex_none()
                                    .items_center()
                                    .justify_center()
                                    .rounded(px(6.))
                                    .cursor_pointer()
                                    .hover(|button| button.bg(style::veil(0.08)))
                                    .on_click(cx.listener(|this, _, _, cx| this.load_tree(cx)))
                                    .child(sized_icon("icons/refresh-cw.svg", style::muted(), 12.)),
                            ),
                    )
                    .child(
                        div()
                            .px(px(4.))
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .text_ellipsis()
                            .text_size(px(11.))
                            .text_color(style::faint_text())
                            .child(SharedString::from(summary)),
                    ),
            )
            .child(if count == 0 {
                empty("L'albero della pagina arriva qui. Se resta vuoto, ricarica la pagina con gli strumenti aperti.")
            } else {
                div()
                    .id("dom-tree")
                    .track_focus(&tree_focus)
                    .on_key_down(cx.listener(|this, event: &gpui::KeyDownEvent, window, cx| {
                        if this.tree_key(&event.keystroke, window, cx) {
                            cx.stop_propagation();
                        }
                    }))
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .flex_col()
                    .on_hover(cx.listener(|this, hovered: &bool, _, _| {
                        // Off the tree, nothing is lit in the page.
                        if !*hovered {
                            this.mark_node(None);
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
                        .min_h_0(),
                    )
                    .into_any_element()
            })
            .children(crumbs)
            .children(detail)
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

/// The chosen element's ancestors, from the top: each a click away.
fn crumbs(tree: &Tree, path: &[usize], cx: &mut Context<Browser>) -> AnyElement {
    let mut items: Vec<(Vec<usize>, String, bool)> = (0..=path.len())
        .filter_map(|depth| {
            let prefix = path[..depth].to_vec();
            let node = tree.node(&prefix)?;
            Some((prefix, node.crumb(), node.is_element()))
        })
        .collect();
    // The last ones, when the path is long.
    let cut = items.len() > 6;
    if cut {
        items.drain(..items.len() - 6);
    }
    let last = items.len().saturating_sub(1);
    div()
        .id("dom-crumbs")
        .flex_none()
        .h(px(26.))
        .px(px(8.))
        .flex()
        .items_center()
        .gap(px(2.))
        .overflow_x_scroll()
        .border_t_1()
        .border_color(style::veil(0.06))
        .font_family(MONO)
        .text_size(px(11.))
        .when(cut, |row| row.child(div().flex_none().text_color(style::faint_text()).child("… ›")))
        .children(items.into_iter().enumerate().map(|(index, (prefix, label, element))| {
            div()
                .id(("crumb", index))
                .flex_none()
                .flex()
                .items_center()
                .gap(px(2.))
                .child(
                    div()
                        .id(("crumb-label", index))
                        .px(px(5.))
                        .py(px(2.))
                        .rounded(px(5.))
                        .whitespace_nowrap()
                        .text_color(if index == last { style::text() } else { tag_color() })
                        .when(index == last, |crumb| crumb.bg(style::accent().opacity(0.18)))
                        .when(element && index != last, |crumb| {
                            crumb.cursor_pointer().hover(|crumb| crumb.bg(style::veil(0.07))).on_click(cx.listener(move |this, _, _, cx| {
                                this.select_node(prefix.clone(), cx);
                            }))
                        })
                        .child(SharedString::from(label)),
                )
                .when(index != last, |crumb| crumb.child(div().text_color(style::faint_text()).child("›")))
        }))
        .into_any_element()
}

#[allow(clippy::too_many_arguments)]
fn node_row(row: usize, path: &[usize], depth: usize, node: &Node, open: bool, selected: bool, cx: &mut Context<Browser>) -> AnyElement {
    let opens = node.opens();
    // The row's text, colored, selectable as one line (`selectable.rs`);
    // the layout badge after it.
    let mut pieces: Vec<(String, Hsla)> = Vec::new();
    let mut badge = None;
    let piece = |text: String, color: Hsla| (text, color);
    let punctuation = style::faint_text();
    let mut hidden = false;
    match node {
        Node::Element { tag, attrs, inline, layout, hidden: is_hidden, .. } => {
            hidden = *is_hidden;
            pieces.push(piece("<".into(), punctuation));
            pieces.push(piece(tag.clone(), tag_color()));
            for (name, value) in attrs {
                pieces.push(piece(format!(" {name}"), name_color()));
                if !value.is_empty() {
                    pieces.push(piece("=\"".into(), punctuation));
                    pieces.push(piece(value.chars().take(MOST_VALUE).collect::<String>(), value_color()));
                    pieces.push(piece("\"".into(), punctuation));
                }
            }
            pieces.push(piece(">".into(), punctuation));
            match inline {
                Some(text) => {
                    pieces.push(piece(text.clone(), style::text()));
                    pieces.push(piece(format!("</{tag}>"), punctuation));
                }
                None if opens && !open => pieces.push(piece(format!("…</{tag}>"), punctuation)),
                None if !opens => pieces.push(piece(format!("</{tag}>"), punctuation)),
                None => {}
            }
            if !layout.is_empty() {
                badge = Some(div().flex_none().ml(px(6.)).child(small_badge(layout.clone(), hsla(270. / 360., 0.55, 0.72, 1.))));
            }
        }
        Node::Text(text) => pieces.push(piece(format!("\"{text}\""), style::text())),
        Node::Comment(text) => pieces.push(piece(format!("<!-- {text} -->"), hsla(150. / 360., 0.30, 0.55, 1.))),
        Node::Shadow { mode, .. } => pieces.push(piece(format!("#shadow-root ({mode})"), style::muted())),
    }
    let path = path.to_vec();
    let toggled = path.clone();
    let hovered = path.clone();
    let chosen = path.clone();
    let element = node.is_element();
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
        .when(hidden, |row| row.opacity(0.45))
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
        // The right click: the element's menu.
        .on_mouse_down(
            MouseButton::Right,
            cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                if !element {
                    return;
                }
                cx.stop_propagation();
                this.select_node(chosen.clone(), cx);
                this.show_node_menu(event.position, window, cx);
            }),
        )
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
                        .child(sized_icon(if open { "icons/chevron-down.svg" } else { "icons/chevron-right.svg" }, style::faint_text(), 10.))
                }),
        )
        .child(crate::selectable::Selectable::colored(("dom-text", row), pieces).order(row as u64))
        .children(badge)
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn element(tag: &str, class: &str) -> Node {
        Node::Element {
            tag: tag.into(),
            attrs: if class.is_empty() { Vec::new() } else { vec![("class".into(), class.into())] },
            children: 0,
            inline: None,
            layout: String::new(),
            hidden: false,
        }
    }

    #[test]
    fn reads_nodes_and_rows() {
        let html = Node::from(&serde_json::json!({"t": "el", "tag": "html", "attrs": [["lang", "it"]], "n": 2}));
        assert!(html.opens());
        let title = Node::from(&serde_json::json!({"t": "el", "tag": "title", "attrs": [], "n": 1, "inline": "Ciao", "lay": "flex"}));
        assert!(!title.opens());
        assert!(matches!(&title, Node::Element { layout, .. } if layout == "flex"));
        let shadow = Node::from(&serde_json::json!({"t": "shadow", "text": "open", "n": 2}));
        assert!(shadow.opens());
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
        assert_eq!(element("div", "a b").crumb(), "div.a");
    }

    #[test]
    fn follows_nodes_when_the_page_changes() {
        let a = element("li", "a");
        let b = element("li", "b");
        let c = element("li", "c");
        let new = element("p", "");
        // Put before: the others move on.
        assert_eq!(align(&[a.clone(), b.clone()], &[new.clone(), a.clone(), b.clone()]), vec![Some(1), Some(2)]);
        // Taken away: the rest moves back.
        assert_eq!(align(&[a.clone(), b.clone(), c.clone()], &[b.clone(), c.clone()]), vec![None, Some(0), Some(1)]);
        // Changed in place.
        assert_eq!(align(&[a.clone(), b.clone()], &[a.clone(), element("li", "x")]), vec![Some(0), Some(1)]);

        let mut tree = Tree::default();
        tree.children.insert(vec![1], vec![a.clone(), b.clone(), c.clone()]);
        tree.children.insert(vec![1, 2], vec![element("span", "")]);
        tree.open.insert(vec![1, 2]);
        tree.selected = Some(vec![1, 2, 0]);
        let changed = tree.replace_children(&[1], vec![b.clone(), c.clone()]);
        assert!(!changed);
        assert!(tree.open.contains(&vec![1, 1]));
        assert!(tree.children.contains_key(&vec![1, 1]));
        assert_eq!(tree.selected, Some(vec![1, 1, 0]));
    }
}
