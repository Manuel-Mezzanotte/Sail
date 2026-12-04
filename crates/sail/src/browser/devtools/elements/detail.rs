//! The chosen element in full, in tabs as Chrome's: the style rules that
//! reach it (their specificity, where they come from, what is overridden,
//! each declaration on and off and written again, its states forced),
//! every computed property and the rule that set it, its box, its
//! attributes (written again, or the whole element as HTML), its
//! listeners, what assistive technologies are told of it, and its
//! properties as an object.

use std::collections::{BTreeMap, HashSet};

use gpui::{
    AnyElement, Context, Entity, Hsla, InteractiveElement, IntoElement, MouseButton, MouseDownEvent, ParentElement, SharedString,
    StatefulInteractiveElement, Styled, Window, div, hsla, prelude::*, px, relative,
};
use gpui_component::Sizable as _;
use gpui_component::input::{Input, InputState, Textarea};
use serde_json::Value;

use super::super::console::{Arg, value_rows};
use super::super::{MONO, action_link, chip, field_size, small_badge};
use super::{Browser, Tree, js_path, json, name_color, tag_color, trim, value_color};
use crate::selectable::Selectable;
use crate::style;
use crate::widgets::sized_icon;

/// The chosen element's box and attributes.
#[derive(Clone, Debug, Default)]
pub struct Detail {
    pub selector: String,
    pub width: f64,
    pub height: f64,
    pub margin: [f64; 4],
    pub border: [f64; 4],
    pub padding: [f64; 4],
    pub position: String,
    pub box_sizing: String,
    pub attrs: Vec<(String, String)>,
    pub html: String,
}

fn pairs_of(value: Option<&Value>) -> Vec<(String, String)> {
    value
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
}

fn strings(value: Option<&Value>) -> Vec<String> {
    value.and_then(Value::as_array).map(|list| list.iter().filter_map(|item| item.as_str().map(str::to_string)).collect()).unwrap_or_default()
}

impl Detail {
    pub fn from(text: &str) -> Option<Self> {
        let value: Value = serde_json::from_str(text).ok()?;
        value.get("tag")?.as_str()?;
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
        Some(Self {
            selector: text("selector"),
            width: number("width"),
            height: number("height"),
            margin: sides("margin"),
            border: sides("border"),
            padding: sides("padding"),
            position: text("position"),
            box_sizing: text("boxSizing"),
            attrs: pairs_of(value.get("attrs")),
            html: text("html"),
        })
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum DetailTab {
    #[default]
    Styles,
    Computed,
    Box,
    Attributes,
    Listeners,
    Accessibility,
    Properties,
}

impl DetailTab {
    const ALL: [DetailTab; 7] = [
        DetailTab::Styles,
        DetailTab::Computed,
        DetailTab::Box,
        DetailTab::Attributes,
        DetailTab::Listeners,
        DetailTab::Accessibility,
        DetailTab::Properties,
    ];

    fn label(self) -> &'static str {
        match self {
            DetailTab::Styles => "Stili",
            DetailTab::Computed => "Calcolati",
            DetailTab::Box => "Box",
            DetailTab::Attributes => "Attributi",
            DetailTab::Listeners => "Eventi",
            DetailTab::Accessibility => "Accessibilità",
            DetailTab::Properties => "Proprietà",
        }
    }

    /// For trials: `styles`, `computed`, `box`, `attributes`, `listeners`,
    /// `a11y`, `properties`.
    pub fn named(name: &str) -> Option<Self> {
        Some(match name {
            "styles" => DetailTab::Styles,
            "computed" => DetailTab::Computed,
            "box" => DetailTab::Box,
            "attributes" => DetailTab::Attributes,
            "listeners" => DetailTab::Listeners,
            "a11y" => DetailTab::Accessibility,
            "properties" => DetailTab::Properties,
            _ => return None,
        })
    }
}

/// A declaration of a rule.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Decl {
    pub name: String,
    pub value: String,
    pub important: bool,
    /// Another declaration wins over it.
    pub overridden: bool,
    /// Turned off in the tools.
    pub disabled: bool,
}

/// A style rule that reaches the element.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Rule {
    /// The page's number for it, to change it.
    pub id: i64,
    pub selector: String,
    /// The part of the selector the element matches.
    pub part: String,
    pub specificity: [u64; 3],
    /// The file it is in, and its key in the sources.
    pub source: String,
    pub key: String,
    /// `@media …`, `@supports …` around it.
    pub context: String,
    /// From another site's sheet, read apart: it cannot be changed.
    pub read_only: bool,
    /// The element's own style attribute.
    pub inline: bool,
    pub decls: Vec<Decl>,
}

/// The element's rules, its pseudo-elements', or an ancestor's (what it
/// hands down).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Section {
    pub title: String,
    pub path: Option<Vec<usize>>,
    pub rules: Vec<Rule>,
}

fn parse_sections(value: &Value) -> Vec<Section> {
    let text = |value: &Value, key: &str| value.get(key).and_then(Value::as_str).unwrap_or_default().to_string();
    let flag = |value: &Value, key: &str| value.get(key).and_then(Value::as_bool).unwrap_or_default();
    value
        .get("sections")
        .and_then(Value::as_array)
        .map(|sections| {
            sections
                .iter()
                .map(|section| Section {
                    title: text(section, "title"),
                    path: section
                        .get("path")
                        .and_then(Value::as_array)
                        .map(|path| path.iter().filter_map(Value::as_u64).map(|index| index as usize).collect()),
                    rules: section
                        .get("rules")
                        .and_then(Value::as_array)
                        .map(|rules| {
                            rules
                                .iter()
                                .map(|rule| {
                                    let mut specificity = [0; 3];
                                    if let Some(list) = rule.get("spec").and_then(Value::as_array) {
                                        for (slot, item) in specificity.iter_mut().zip(list) {
                                            *slot = item.as_u64().unwrap_or_default();
                                        }
                                    }
                                    Rule {
                                        id: rule.get("id").and_then(Value::as_i64).unwrap_or(-1),
                                        selector: text(rule, "sel"),
                                        part: text(rule, "part"),
                                        specificity,
                                        source: text(rule, "src"),
                                        key: text(rule, "key"),
                                        context: text(rule, "ctx"),
                                        read_only: flag(rule, "ro"),
                                        inline: flag(rule, "inline"),
                                        decls: rule
                                            .get("decls")
                                            .and_then(Value::as_array)
                                            .map(|decls| {
                                                decls
                                                    .iter()
                                                    .map(|decl| Decl {
                                                        name: text(decl, "n"),
                                                        value: text(decl, "v"),
                                                        important: flag(decl, "imp"),
                                                        overridden: flag(decl, "off"),
                                                        disabled: flag(decl, "dis"),
                                                    })
                                                    .collect()
                                            })
                                            .unwrap_or_default(),
                                    }
                                })
                                .collect()
                        })
                        .unwrap_or_default(),
                })
                .collect()
        })
        .unwrap_or_default()
}

/// A computed property: its value, whether the element's kind has it so
/// on its own, and the rule that set it.
#[derive(Clone, Debug, PartialEq)]
pub struct Computed {
    pub name: String,
    pub value: String,
    pub default: bool,
    pub from: String,
}

fn parse_computed(text: &str) -> Vec<Computed> {
    serde_json::from_str::<Vec<Value>>(text)
        .unwrap_or_default()
        .iter()
        .filter_map(|row| {
            let row = row.as_array()?;
            Some(Computed {
                name: row.first()?.as_str()?.to_string(),
                value: row.get(1)?.as_str()?.to_string(),
                default: row.get(2).and_then(Value::as_bool).unwrap_or_default(),
                from: row.get(3).and_then(Value::as_str).unwrap_or_default().to_string(),
            })
        })
        .collect()
}

/// A listener of the element or of one of its ancestors.
#[derive(Clone, Debug, PartialEq)]
pub struct Listener {
    /// The page's number for it, to take it away (none for on… handlers).
    pub id: i64,
    pub kind: String,
    pub on: String,
    pub own: bool,
    pub capture: bool,
    pub once: bool,
    pub passive: bool,
    pub source: String,
    pub code: String,
}

fn parse_listeners(text: &str) -> Vec<Listener> {
    let text_of = |value: &Value, key: &str| value.get(key).and_then(Value::as_str).unwrap_or_default().to_string();
    let flag = |value: &Value, key: &str| value.get(key).and_then(Value::as_bool).unwrap_or_default();
    serde_json::from_str::<Vec<Value>>(text)
        .unwrap_or_default()
        .iter()
        .map(|item| Listener {
            id: item.get("id").and_then(Value::as_i64).unwrap_or(-1),
            kind: text_of(item, "type"),
            on: text_of(item, "on"),
            own: flag(item, "own"),
            capture: flag(item, "capture"),
            once: flag(item, "once"),
            passive: flag(item, "passive"),
            source: text_of(item, "src"),
            code: text_of(item, "code"),
        })
        .collect()
}

/// What assistive technologies are told of the element.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct A11y {
    pub role: String,
    pub name: String,
    pub from: String,
    pub description: String,
    /// WebKit's own role and name, where it tells them.
    pub engine: (String, String),
    pub aria: Vec<(String, String)>,
    pub hidden: String,
    pub focusable: bool,
    pub states: Vec<(String, String)>,
    pub chain: Vec<(String, String)>,
}

impl A11y {
    fn from(text: &str) -> Option<Self> {
        let value: Value = serde_json::from_str(text).ok()?;
        let text = |key: &str| value.get(key).and_then(Value::as_str).unwrap_or_default().to_string();
        let engine = strings(value.get("engine"));
        Some(Self {
            role: value.get("role")?.as_str()?.to_string(),
            name: text("name"),
            from: text("from"),
            description: text("description"),
            engine: (engine.first().cloned().unwrap_or_default(), engine.get(1).cloned().unwrap_or_default()),
            aria: pairs_of(value.get("aria")),
            hidden: text("hidden"),
            focusable: value.get("focusable").and_then(Value::as_bool).unwrap_or_default(),
            states: pairs_of(value.get("states")),
            chain: pairs_of(value.get("chain")),
        })
    }
}

/// The tabs' choices, kept as the tree is read again.
#[derive(Clone, Copy, Debug, Default)]
pub struct Options {
    /// Every computed property, not only those set.
    pub all_computed: bool,
    /// The element's own listeners only, without its ancestors'.
    pub own_listeners: bool,
}

/// What the tabs read of the chosen element.
#[derive(Default)]
pub struct Data {
    pub styles: Option<Vec<Section>>,
    /// Its states forced (:hover…).
    pub states: Vec<String>,
    pub computed: Option<Vec<Computed>>,
    pub listeners: Option<Vec<Listener>>,
    pub a11y: Option<A11y>,
    pub props: Option<Arg>,
    /// Other sites' style sheets already asked of the network.
    sheets_asked: HashSet<String>,
    pub options: Options,
}

impl Data {
    /// Another element: what was read goes.
    pub fn clear(&mut self) {
        self.styles = None;
        self.states.clear();
        self.computed = None;
        self.listeners = None;
        self.a11y = None;
        self.props = None;
    }
}

/// What the field below is writing.
#[derive(Clone, Debug, PartialEq)]
pub enum Edit {
    /// A declaration of a rule (a new one when the name is empty).
    Decl { rule: i64, name: String },
    /// An attribute (a new one when the name is empty).
    Attr { name: String },
    /// The whole element.
    Html,
}

/// A color in a CSS value (`#0af`, `rgb(…)`, `rgba(…)`), for its swatch.
fn css_color(value: &str) -> Option<Hsla> {
    let lower = value.to_ascii_lowercase();
    if let Some(at) = lower.find('#') {
        let hex: String = lower[at + 1..].chars().take_while(char::is_ascii_hexdigit).collect();
        let digit = |index: usize, wide: bool| -> Option<f32> {
            let part = if wide { hex.get(index * 2..index * 2 + 2)?.to_string() } else { hex.get(index..index + 1)?.repeat(2) };
            Some(u8::from_str_radix(&part, 16).ok()? as f32 / 255.)
        };
        let (wide, alpha) = match hex.len() {
            3 => (false, false),
            4 => (false, true),
            6 => (true, false),
            8 => (true, true),
            _ => return None,
        };
        let rgba = gpui::Rgba { r: digit(0, wide)?, g: digit(1, wide)?, b: digit(2, wide)?, a: if alpha { digit(3, wide)? } else { 1. } };
        return Some(rgba.into());
    }
    let start = lower.find("rgb")?;
    let open = lower[start..].find('(')? + start;
    let close = lower[open..].find(')')? + open;
    let numbers: Vec<f32> = lower[open + 1..close]
        .split([',', ' ', '/'])
        .filter(|part| !part.is_empty())
        .filter_map(|part| match part.strip_suffix('%') {
            Some(percent) => percent.parse::<f32>().ok().map(|number| number / 100. * 255.),
            None => part.parse::<f32>().ok(),
        })
        .collect();
    if numbers.len() < 3 {
        return None;
    }
    let alpha = numbers.get(3).map(|alpha| if *alpha > 1. { alpha / 255. } else { *alpha }).unwrap_or(1.);
    Some(gpui::Rgba { r: numbers[0] / 255., g: numbers[1] / 255., b: numbers[2] / 255., a: alpha }.into())
}

fn swatch(color: Hsla) -> AnyElement {
    div()
        .flex_none()
        .size(px(10.))
        .rounded(px(2.))
        .border_1()
        .border_color(style::veil(0.35))
        .bg(color)
        .into_any_element()
}

fn property_color() -> Hsla {
    hsla(200. / 360., 0.75, 0.74, 1.)
}

fn quiet(text: &'static str) -> AnyElement {
    div().pt(px(8.)).text_size(px(12.)).text_color(style::faint_text()).child(text).into_any_element()
}

impl Browser {
    /// What the tab in view needs of the chosen element.
    pub(in crate::browser::devtools) fn load_detail_tab(&mut self, cx: &mut Context<Self>) {
        let Some(tools) = &self.devtools else { return };
        let Some(path) = tools.tree.selected.clone() else { return };
        let at = js_path(&path);
        match tools.tree.tab {
            DetailTab::Styles => self.load_styles(path, cx),
            DetailTab::Computed => self.tree_call(format!("__sailDomComputed({at})"), path, |data, text| data.computed = Some(parse_computed(&text)), cx),
            DetailTab::Listeners => {
                self.tree_call(format!("__sailDomListeners({at})"), path, |data, text| data.listeners = Some(parse_listeners(&text)), cx)
            }
            DetailTab::Accessibility => self.tree_call(format!("__sailDomA11y({at})"), path, |data, text| data.a11y = A11y::from(&text), cx),
            DetailTab::Properties => {
                let Some(pending) = self.page_call(format!("__sailDomDescribe({at})")) else { return };
                cx.spawn(async move |this, cx| {
                    let Ok(Ok(text)) = pending.await else { return };
                    let Ok(value) = serde_json::from_str::<Value>(&text) else { return };
                    let arg = Arg::from(&value);
                    let _ = this.update(cx, |this, cx| {
                        let Some(tools) = this.devtools.as_mut().filter(|tools| tools.tree.selected.as_ref() == Some(&path)) else { return };
                        let id = arg.id;
                        tools.tree.data.props = Some(arg);
                        // Open at once, as Chrome shows them.
                        if let Some(id) = id {
                            this.toggle_object(id, cx);
                        }
                        cx.notify();
                    });
                })
                .detach();
            }
            DetailTab::Box | DetailTab::Attributes => {}
        }
    }

    /// A call about the chosen element, whose answer goes in what the tabs
    /// read (if it is still the one chosen).
    fn tree_call(&mut self, script: String, path: Vec<usize>, apply: impl FnOnce(&mut Data, String) + 'static, cx: &mut Context<Self>) {
        let Some(pending) = self.page_call(script) else { return };
        cx.spawn(async move |this, cx| {
            let Ok(Ok(text)) = pending.await else { return };
            let _ = this.update(cx, |this, cx| {
                if let Some(tools) = this.devtools.as_mut().filter(|tools| tools.tree.selected.as_ref() == Some(&path)) {
                    apply(&mut tools.tree.data, text);
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn load_styles(&mut self, path: Vec<usize>, cx: &mut Context<Self>) {
        let Some(pending) = self.page_call(format!("__sailDomRules({})", js_path(&path))) else { return };
        cx.spawn(async move |this, cx| {
            let Ok(Ok(text)) = pending.await else { return };
            let Ok(value) = serde_json::from_str::<Value>(&text) else { return };
            let sections = parse_sections(&value);
            let states = strings(value.get("states"));
            let missing = strings(value.get("missing"));
            let _ = this.update(cx, |this, cx| {
                let Some(tools) = this.devtools.as_mut().filter(|tools| tools.tree.selected.as_ref() == Some(&path)) else { return };
                tools.tree.data.styles = Some(sections);
                tools.tree.data.states = states;
                let asked = &mut tools.tree.data.sheets_asked;
                let new: Vec<String> = missing.into_iter().filter(|href| asked.insert(href.clone())).collect();
                if !new.is_empty() {
                    this.fetch_sheets(new, path, cx);
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Other sites' style sheets, which the page cannot read: Sail reads
    /// them and hands them in, then the rules are read again.
    fn fetch_sheets(&mut self, hrefs: Vec<String>, path: Vec<usize>, cx: &mut Context<Self>) {
        let total = hrefs.len();
        let (sender, mut receiver) = futures::channel::mpsc::unbounded::<(String, Result<String, String>)>();
        for href in hrefs {
            let sender = sender.clone();
            let address = href.clone();
            platform::fetch_text(&address, move |outcome| {
                let _ = sender.unbounded_send((href, outcome));
            });
        }
        cx.spawn(async move |this, cx| {
            use futures::StreamExt as _;
            for _ in 0..total {
                let Some((href, outcome)) = receiver.next().await else { break };
                if let Ok(text) = outcome {
                    let _ = this.update(cx, |this, _| {
                        let _ = this.page_call(format!("__sailDomAddSheet({}, {})", json(&href), json(&text)));
                    });
                }
            }
            let _ = this.update(cx, |this, cx| {
                if this.devtools.as_ref().is_some_and(|tools| tools.tree.selected.as_ref() == Some(&path)) {
                    this.load_styles(path, cx);
                }
            });
        })
        .detach();
    }

    /// A call that changes the page, then the chosen element read again.
    fn change_then_refresh(&mut self, script: String, cx: &mut Context<Self>) {
        let Some(done) = self.page_call(script) else { return };
        cx.spawn(async move |this, cx| {
            let _ = done.await;
            let _ = this.update(cx, |this, cx| this.refresh_selected(cx));
        })
        .detach();
    }

    fn toggle_decl(&mut self, rule: i64, name: String, on: bool, cx: &mut Context<Self>) {
        self.change_then_refresh(format!("__sailDomToggle({rule}, {}, {on})", json(&name)), cx);
    }

    /// For trials: the first declaration of this name, off or on.
    pub(in crate::browser::devtools) fn toggle_first_decl(&mut self, name: &str, cx: &mut Context<Self>) {
        let found = self.devtools.as_ref().and_then(|tools| {
            tools.tree.data.styles.as_ref()?.iter().flat_map(|section| &section.rules).find_map(|rule| {
                let decl = rule.decls.iter().find(|decl| decl.name == name)?;
                Some((rule.id, decl.disabled))
            })
        });
        if let Some((rule, disabled)) = found {
            self.toggle_decl(rule, name.to_string(), disabled, cx);
        }
    }

    /// The field below opens on something to write: a declaration, an
    /// attribute, the element as HTML.
    pub(super) fn start_edit(&mut self, edit: Edit, text: String, window: &mut Window, cx: &mut Context<Self>) {
        let Some(tools) = &mut self.devtools else { return };
        tools.tree.tab = match edit {
            Edit::Decl { .. } => DetailTab::Styles,
            Edit::Attr { .. } | Edit::Html => DetailTab::Attributes,
        };
        let html = edit == Edit::Html;
        tools.tree.editing = Some(edit);
        if html {
            let field = tools.html_edit.clone();
            field.update(cx, |field, cx| {
                field.set_value(text, window, cx);
                field.focus(window, cx);
            });
        } else {
            let field = tools.dom_edit.clone();
            field.update(cx, |field, cx| {
                field.set_value(text, window, cx);
                field.focus(window, cx);
            });
        }
        cx.notify();
    }

    /// Enter (or Applica): what was written goes in the page.
    pub(in crate::browser) fn apply_edit(&mut self, cx: &mut Context<Self>) {
        let Some(tools) = &mut self.devtools else { return };
        let Some(edit) = tools.tree.editing.take() else { return };
        let Some(path) = tools.tree.selected.clone() else { return };
        let text = match edit {
            Edit::Html => tools.html_edit.read(cx).value().to_string(),
            _ => tools.dom_edit.read(cx).value().to_string(),
        };
        let script = match &edit {
            Edit::Decl { rule, name } => format!("__sailDomSetDecl({rule}, {}, {})", json(name), json(&text)),
            Edit::Attr { name } => format!("__sailDomSetAttr({}, {}, {})", js_path(&path), json(name), json(&text)),
            Edit::Html => format!("__sailDomSetHTML({}, {})", js_path(&path), json(&text)),
        };
        self.change_then_refresh(script, cx);
        cx.notify();
    }

    fn cancel_edit(&mut self, cx: &mut Context<Self>) {
        if let Some(tools) = &mut self.devtools {
            tools.tree.editing = None;
        }
        cx.notify();
    }

    /// :hover and the others, forced on the element or let go.
    pub(super) fn force_state(&mut self, state: String, cx: &mut Context<Self>) {
        let Some(tools) = &self.devtools else { return };
        let Some(path) = tools.tree.selected.clone() else { return };
        let on = !tools.tree.data.states.contains(&state);
        self.change_then_refresh(format!("__sailDomForce({}, {}, {on})", js_path(&path), json(&state)), cx);
    }

    /// A rule of its own for the element, to write in.
    pub(super) fn new_rule(&mut self, cx: &mut Context<Self>) {
        let Some(path) = self.devtools.as_ref().and_then(|tools| tools.tree.selected.clone()) else { return };
        if let Some(tools) = &mut self.devtools {
            tools.tree.tab = DetailTab::Styles;
        }
        self.change_then_refresh(format!("__sailDomNewRule({})", js_path(&path)), cx);
    }

    fn remove_attr(&mut self, name: String, cx: &mut Context<Self>) {
        let Some(path) = self.devtools.as_ref().and_then(|tools| tools.tree.selected.clone()) else { return };
        self.change_then_refresh(format!("__sailDomSetAttr({}, {}, \"\")", js_path(&path), json(&name)), cx);
    }

    fn remove_listener(&mut self, id: i64, cx: &mut Context<Self>) {
        self.change_then_refresh(format!("__sailDomRemoveListener({id})"), cx);
    }

    /// A rule's file in the sources, where its selector is.
    fn open_rule_source(&mut self, key: String, selector: String, cx: &mut Context<Self>) {
        if let Some(tools) = &mut self.devtools {
            tools.pane = super::super::Pane::Sources;
            tools.sources.go_to_text(key.clone(), selector);
        }
        self.load_sources(cx);
        self.open_source(key, cx);
    }

    // MARK: Drawing

    /// The chosen element in full, under the tree.
    pub(super) fn render_detail(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        crate::selectable::start_reading_order();
        let tools = self.devtools.as_ref()?;
        let tree = &tools.tree;
        tree.selected.as_ref()?;
        let tab = tree.tab;
        let tabs: Vec<AnyElement> = DetailTab::ALL
            .iter()
            .map(|&choice| {
                chip(SharedString::from(format!("detail-{}", choice.label())), choice.label(), tab == choice)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if let Some(tools) = &mut this.devtools {
                            tools.tree.tab = choice;
                        }
                        this.load_detail_tab(cx);
                        cx.notify();
                    }))
                    .into_any_element()
            })
            .collect();
        let body: AnyElement = match (tab, &tree.detail) {
            (_, None) => quiet("Lettura dell'elemento…"),
            (DetailTab::Styles, _) => styles_tab(tree, &tools.dom_edit, cx),
            (DetailTab::Computed, _) => computed_tab(tree, &tools.computed_search, cx),
            (DetailTab::Box, Some(detail)) => box_model(detail),
            (DetailTab::Attributes, Some(detail)) => attributes_tab(tree, detail, &tools.dom_edit, &tools.html_edit, cx),
            (DetailTab::Listeners, _) => listeners_tab(tree, cx),
            (DetailTab::Accessibility, _) => accessibility_tab(tree),
            (DetailTab::Properties, _) => {
                let mut rows = Vec::new();
                match &tree.data.props {
                    Some(arg) => value_rows(arg, 0, tools, &mut rows, cx),
                    None => rows.push(quiet("Lettura delle proprietà…")),
                }
                div().pt(px(4.)).flex().flex_col().children(rows).into_any_element()
            }
        };
        Some(
            div()
                .id("dom-detail")
                .h(relative(0.5))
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
                        .gap(px(2.))
                        .px(px(8.))
                        .py(px(6.))
                        .child(div().id("detail-tabs").flex_1().min_w_0().flex().gap(px(2.)).overflow_x_scroll().children(tabs))
                        .child(
                            div()
                                .id("detail-menu")
                                .size(px(22.))
                                .flex()
                                .flex_none()
                                .items_center()
                                .justify_center()
                                .rounded(px(6.))
                                .cursor_pointer()
                                .hover(|button| button.bg(style::veil(0.08)))
                                .on_mouse_down(
                                    MouseButton::Left,
                                    cx.listener(|this, event: &MouseDownEvent, window, cx| {
                                        cx.stop_propagation();
                                        this.show_node_menu(event.position, window, cx);
                                    }),
                                )
                                .child(sized_icon("icons/ellipsis.svg", style::muted(), 13.)),
                        ),
                )
                .child(div().id("dom-detail-body").flex_1().min_h_0().overflow_y_scroll().px(px(12.)).pb(px(14.)).child(body))
                .into_any_element(),
        )
    }
}

/// The field to write in, with its two links.
fn edit_row(field: &Entity<InputState>, indent: f32, cx: &mut Context<Browser>) -> AnyElement {
    div()
        .my(px(3.))
        .ml(px(indent))
        .h(px(26.))
        .px(px(6.))
        .flex()
        .items_center()
        .gap(px(10.))
        .rounded(px(6.))
        .bg(style::veil(0.06))
        .border_1()
        .border_color(style::accent().opacity(0.5))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .font_family(MONO)
                .child(Input::new(field).appearance(false).cleanable(false).with_size(field_size())),
        )
        .child(action_link("edit-apply", "Applica", cx.listener(|this, _, _, cx| this.apply_edit(cx))))
        .child(action_link("edit-cancel", "Annulla", cx.listener(|this, _, _, cx| this.cancel_edit(cx))))
        .into_any_element()
}

fn styles_tab(tree: &Tree, field: &Entity<InputState>, cx: &mut Context<Browser>) -> AnyElement {
    let Some(sections) = &tree.data.styles else { return quiet("Lettura delle regole…") };
    let states = &tree.data.states;
    let forced: Vec<AnyElement> = ["hover", "active", "focus", "focus-visible", "focus-within", "visited"]
        .into_iter()
        .map(|state| {
            let on = states.iter().any(|forced| forced == state);
            chip(SharedString::from(format!("force-{state}")), state_label(state), on)
                .on_click(cx.listener(move |this, _, _, cx| this.force_state(state.to_string(), cx)))
                .into_any_element()
        })
        .collect();
    let mut blocks: Vec<AnyElement> = vec![
        div()
            .pt(px(2.))
            .pb(px(6.))
            .flex()
            .flex_wrap()
            .items_center()
            .gap(px(3.))
            .children(forced)
            .child(div().flex_1())
            .child(action_link("new-rule", "+ Nuova regola", cx.listener(|this, _, _, cx| this.new_rule(cx))))
            .into_any_element(),
    ];
    for (section_index, section) in sections.iter().enumerate() {
        if !section.title.is_empty() {
            let path = section.path.clone();
            blocks.push(
                div()
                    .id(("section", section_index))
                    .mt(px(10.))
                    .mb(px(2.))
                    .text_size(px(11.))
                    .text_color(style::faint_text())
                    .when_some(path, |title, path| {
                        title.cursor_pointer().hover(|title| title.text_color(style::accent())).on_click(cx.listener(move |this, _, _, cx| {
                            this.reveal_node(Some(path.clone()), cx);
                        }))
                    })
                    .child(SharedString::from(section.title.clone()))
                    .into_any_element(),
            );
        }
        for (rule_index, rule) in section.rules.iter().enumerate() {
            // The element's own style shows only with something in it, or
            // as the place to write.
            blocks.push(rule_block(rule, (section_index, rule_index), tree.editing.as_ref(), field, cx));
        }
    }
    div().flex().flex_col().children(blocks).into_any_element()
}

fn state_label(state: &'static str) -> &'static str {
    match state {
        "hover" => ":hover",
        "active" => ":active",
        "focus" => ":focus",
        "focus-visible" => ":focus-visible",
        "focus-within" => ":focus-within",
        _ => ":visited",
    }
}

fn rule_block(rule: &Rule, index: (usize, usize), editing: Option<&Edit>, field: &Entity<InputState>, cx: &mut Context<Browser>) -> AnyElement {
    let id = rule.id;
    let read_only = rule.read_only;
    // The selector's parts, the one matched in full color.
    let parts: Vec<String> = rule.selector.split(',').map(|part| part.trim().to_string()).collect();
    let several = parts.len() > 1;
    let mut selector: Vec<AnyElement> = Vec::new();
    for (position, part) in parts.iter().enumerate() {
        let matched = !several || *part == rule.part;
        selector.push(
            div()
                .flex_none()
                .text_color(if matched { style::text() } else { style::faint_text() })
                .child(SharedString::from(if position + 1 < parts.len() { format!("{part},") } else { part.clone() }))
                .into_any_element(),
        );
    }
    let source = (!rule.source.is_empty()).then(|| {
        let key = rule.key.clone();
        let first = rule.part.clone();
        div()
            .id(("rule-source", index.0 * 1000 + index.1))
            .flex_none()
            .max_w(px(160.))
            .overflow_hidden()
            .whitespace_nowrap()
            .text_ellipsis()
            .text_size(px(10.5))
            .text_color(style::faint_text())
            .when(!key.is_empty(), |link| {
                link.cursor_pointer()
                    .hover(|link| link.text_color(style::accent()))
                    .on_click(cx.listener(move |this, _, _, cx| this.open_rule_source(key.clone(), first.clone(), cx)))
            })
            .child(SharedString::from(rule.source.clone()))
    });
    let editing_here = |name: &str| matches!(editing, Some(Edit::Decl { rule, name: edited }) if *rule == id && edited == name);
    let mut lines: Vec<AnyElement> = Vec::new();
    for (decl_index, decl) in rule.decls.iter().enumerate() {
        if editing_here(&decl.name) {
            lines.push(edit_row(field, 14., cx));
            continue;
        }
        lines.push(decl_row(rule, decl, (index.0, index.1, decl_index), cx));
    }
    if editing_here("") {
        lines.push(edit_row(field, 14., cx));
    }
    div()
        .py(px(5.))
        .border_b_1()
        .border_color(style::veil(0.05))
        .flex()
        .flex_col()
        .font_family(MONO)
        .text_size(px(11.5))
        .when(!rule.context.is_empty(), |block| {
            block.child(div().text_size(px(10.5)).text_color(style::faint_text()).child(SharedString::from(rule.context.clone())))
        })
        .child(
            div()
                .min_h(px(20.))
                .flex()
                .items_center()
                .gap(px(6.))
                .child(div().flex_1().min_w_0().flex().flex_wrap().gap(px(4.)).children(selector).child(div().text_color(style::faint_text()).child("{")))
                .when(!rule.inline, |header| {
                    let [a, b, c] = rule.specificity;
                    header.child(small_badge(format!("{a},{b},{c}"), style::faint_text()))
                })
                .when(read_only, |header| header.child(sized_icon("icons/lock.svg", style::faint_text(), 10.)))
                .children(source),
        )
        .children(lines)
        .child(
            div()
                .h(px(18.))
                .flex()
                .items_center()
                .gap(px(10.))
                .child(div().text_color(style::faint_text()).child("}"))
                .when(!read_only, |closing| {
                    closing.child(
                        div()
                            .id(("add-decl", index.0 * 1000 + index.1))
                            .font_family(".SystemUIFont")
                            .text_size(px(10.5))
                            .text_color(style::faint_text())
                            .cursor_pointer()
                            .hover(|link| link.text_color(style::accent()))
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.start_edit(Edit::Decl { rule: id, name: String::new() }, String::new(), window, cx);
                            }))
                            .child("+ proprietà"),
                    )
                }),
        )
        .into_any_element()
}

fn decl_row(rule: &Rule, decl: &Decl, index: (usize, usize, usize), cx: &mut Context<Browser>) -> AnyElement {
    let id = rule.id;
    let read_only = rule.read_only;
    let name = decl.name.clone();
    let enabled = !decl.disabled;
    let written = format!("{}: {}{}", decl.name, decl.value, if decl.important { " !important" } else { "" });
    let faded = decl.overridden || decl.disabled;
    let key = (index.0 * 1000 + index.1) * 1000 + index.2;
    let group = SharedString::from(format!("decl-{key}"));
    let edited = name.clone();
    div()
        .id(("decl", key))
        .group(group.clone())
        .min_h(px(19.))
        .pl(px(2.))
        .flex()
        .items_center()
        .gap(px(5.))
        .child(
            // On and off, seen on the line's hover (always when off).
            div()
                .id(("decl-toggle", key))
                .size(px(12.))
                .flex_none()
                .flex()
                .items_center()
                .justify_center()
                .when(enabled, |toggle| toggle.opacity(0.).group_hover(group.clone(), |toggle| toggle.opacity(1.)))
                .when(!read_only, |toggle| {
                    toggle.cursor_pointer().on_click(cx.listener(move |this, _, _, cx| {
                        cx.stop_propagation();
                        this.toggle_decl(id, name.clone(), !enabled, cx);
                    }))
                })
                .child(sized_icon(if enabled { "icons/square-check.svg" } else { "icons/square.svg" }, style::muted(), 11.)),
        )
        .child(
            div()
                .id(("decl-text", key))
                .flex_1()
                .min_w_0()
                .flex()
                .flex_wrap()
                .items_center()
                .when(faded, |text| text.line_through().opacity(0.5))
                .when(!read_only, |text| {
                    text.cursor_text().on_click(cx.listener(move |this, _, window, cx| {
                        // A drag that selected text is not a click to edit.
                        if gpui_base::TextSelection::has_selection(window, cx) {
                            return;
                        }
                        this.start_edit(Edit::Decl { rule: id, name: edited.clone() }, written.clone(), window, cx);
                    }))
                })
                .child(div().flex_none().text_color(property_color()).child(Selectable::new("name", decl.name.clone()).in_reading_order()))
                .child(div().flex_none().text_color(style::faint_text()).mr(px(5.)).child(":"))
                .children(css_color(&decl.value).map(|color| div().mr(px(4.)).child(swatch(color))))
                .child(div().min_w_0().text_color(style::text()).child(Selectable::new("value", decl.value.clone()).in_reading_order()))
                .when(decl.important, |text| text.child(div().ml(px(5.)).text_color(style::danger()).child("!important")))
                .child(div().text_color(style::faint_text()).child(";")),
        )
        .into_any_element()
}

fn computed_tab(tree: &Tree, search: &Entity<InputState>, cx: &mut Context<Browser>) -> AnyElement {
    let Some(computed) = &tree.data.computed else { return quiet("Lettura degli stili calcolati…") };
    let all = tree.data.options.all_computed;
    let query = search.read(cx).value().to_lowercase();
    let shown: Vec<&Computed> = computed
        .iter()
        .filter(|row| all || !row.default || !row.from.is_empty())
        .filter(|row| query.is_empty() || row.name.contains(&query) || row.value.to_lowercase().contains(&query))
        .collect();
    let count = shown.len();
    div()
        .flex()
        .flex_col()
        .child(
            div()
                .pt(px(2.))
                .pb(px(6.))
                .flex()
                .items_center()
                .gap(px(6.))
                .child(div().flex_1().min_w_0().child(super::super::search_field(search, "Filtra le proprietà")))
                .child(chip("computed-all", "Tutte", all).on_click(cx.listener(|this, _, _, cx| {
                    if let Some(tools) = &mut this.devtools {
                        tools.tree.data.options.all_computed = !tools.tree.data.options.all_computed;
                    }
                    cx.notify();
                })))
                .child(div().flex_none().text_size(px(10.5)).text_color(style::faint_text()).child(SharedString::from(count.to_string()))),
        )
        .children(shown.into_iter().enumerate().map(|(at, row)| {
            div()
                .id(("computed", at))
                .py(px(3.))
                .border_b_1()
                .border_color(style::veil(0.04))
                .flex()
                .flex_col()
                .font_family(MONO)
                .text_size(px(11.5))
                .child(
                    div()
                        .flex()
                        .flex_wrap()
                        .items_center()
                        .gap(px(4.))
                        .child(div().flex_none().text_color(property_color()).child(Selectable::new("name", row.name.clone()).in_reading_order()))
                        .child(div().flex_none().text_color(style::faint_text()).mr(px(2.)).child(":"))
                        .children(css_color(&row.value).filter(|_| row.name.contains("color") || row.name.starts_with("fill") || row.name.starts_with("stroke")).map(swatch))
                        .child(
                            div()
                                .min_w_0()
                                .text_color(if row.default { style::muted() } else { style::text() })
                                .child(Selectable::new("value", row.value.chars().take(400).collect::<String>()).in_reading_order()),
                        ),
                )
                .when(!row.from.is_empty(), |line| {
                    line.child(
                        div()
                            .pl(px(12.))
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .text_ellipsis()
                            .text_size(px(10.5))
                            .text_color(style::faint_text())
                            .child(SharedString::from(format!("↳ {}", row.from))),
                    )
                })
        }))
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
    let content_width = detail.width - detail.border[1] - detail.border[3] - detail.padding[1] - detail.padding[3];
    let content_height = detail.height - detail.border[0] - detail.border[2] - detail.padding[0] - detail.padding[2];
    let content = div()
        .px(px(14.))
        .py(px(8.))
        .rounded(px(4.))
        .bg(hsla(212. / 360., 0.70, 0.60, 0.25))
        .text_size(px(11.))
        .child(SharedString::from(format!("{} × {}", trim(content_width.max(0.)), trim(content_height.max(0.)))))
        .into_any_element();
    let padding = layer("padding", detail.padding, hsla(150. / 360., 0.55, 0.50, 0.16), content);
    let border = layer("border", detail.border, hsla(48. / 360., 0.80, 0.55, 0.14), padding);
    let margin = layer("margin", detail.margin, hsla(25. / 360., 0.85, 0.55, 0.14), border);
    let fact = |label: &'static str, value: String| {
        div()
            .flex()
            .gap(px(8.))
            .text_size(px(11.))
            .child(div().w(px(90.)).flex_none().text_color(style::faint_text()).child(label))
            .child(div().font_family(MONO).child(SharedString::from(value)))
    };
    div()
        .pt(px(4.))
        .flex()
        .flex_col()
        .items_center()
        .gap(px(12.))
        .child(margin)
        .child(
            div()
                .w_full()
                .flex()
                .flex_col()
                .gap(px(3.))
                .child(fact("Dimensioni", format!("{} × {}", trim(detail.width), trim(detail.height))))
                .child(fact("position", detail.position.clone()))
                .child(fact("box-sizing", detail.box_sizing.clone())),
        )
        .into_any_element()
}

fn attributes_tab(
    tree: &Tree,
    detail: &Detail,
    field: &Entity<InputState>,
    html_field: &Entity<gpui_component::input::TextareaState>,
    cx: &mut Context<Browser>,
) -> AnyElement {
    if tree.editing == Some(Edit::Html) {
        return div()
            .pt(px(4.))
            .flex()
            .flex_col()
            .gap(px(8.))
            .child(div().text_size(px(11.)).text_color(style::faint_text()).child(crate::widgets::keys("L'elemento come HTML: Applica lo mette nella pagina al suo posto (⌘Z annulla).")))
            .child(
                div()
                    .h(px(190.))
                    .rounded(px(6.))
                    .border_1()
                    .border_color(style::accent().opacity(0.5))
                    .bg(style::veil(0.05))
                    .font_family(MONO)
                    .text_size(px(11.5))
                    .child(Textarea::new(html_field).appearance(false).h(px(190.))),
            )
            .child(
                div()
                    .flex()
                    .gap(px(14.))
                    .child(action_link("html-apply", "Applica", cx.listener(|this, _, _, cx| this.apply_edit(cx))))
                    .child(action_link("html-cancel", "Annulla", cx.listener(|this, _, _, cx| this.cancel_edit(cx)))),
            )
            .into_any_element();
    }
    let editing_name = match &tree.editing {
        Some(Edit::Attr { name }) => Some(name.clone()),
        _ => None,
    };
    let mut rows: Vec<AnyElement> = Vec::new();
    for (index, (name, value)) in detail.attrs.iter().enumerate() {
        if editing_name.as_deref() == Some(name.as_str()) {
            rows.push(edit_row(field, 0., cx));
            continue;
        }
        let edited = name.clone();
        let removed = name.clone();
        let written = format!("{name}=\"{value}\"");
        rows.push(
            div()
                .id(("attr", index))
                .group(SharedString::from(format!("attr-{index}")))
                .py(px(3.))
                .flex()
                .items_start()
                .gap(px(10.))
                .border_b_1()
                .border_color(style::veil(0.04))
                .font_family(MONO)
                .text_size(px(11.5))
                .child(
                    div()
                        .id(("attr-text", index))
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .gap(px(10.))
                        .cursor_text()
                        .on_click(cx.listener(move |this, _, window, cx| {
                            // A drag that selected text is not a click to edit.
                            if gpui_base::TextSelection::has_selection(window, cx) {
                                return;
                            }
                            this.start_edit(Edit::Attr { name: edited.clone() }, written.clone(), window, cx);
                        }))
                        .child(div().w(px(130.)).flex_none().overflow_hidden().whitespace_nowrap().text_color(name_color()).child(Selectable::new("name", name.clone()).in_reading_order()))
                        .child(div().flex_1().min_w_0().text_color(value_color()).child(Selectable::new("value", value.chars().take(800).collect::<String>()).in_reading_order())),
                )
                .child(
                    div()
                        .id(("attr-remove", index))
                        .flex_none()
                        .opacity(0.)
                        .group_hover(SharedString::from(format!("attr-{index}")), |button| button.opacity(1.))
                        .cursor_pointer()
                        .on_click(cx.listener(move |this, _, _, cx| this.remove_attr(removed.clone(), cx)))
                        .child(sized_icon("icons/x.svg", style::faint_text(), 11.)),
                )
                .into_any_element(),
        );
    }
    if editing_name.as_deref() == Some("") {
        rows.push(edit_row(field, 0., cx));
    }
    if rows.is_empty() {
        rows.push(quiet("Nessun attributo."));
    }
    let html = detail.html.clone();
    div()
        .pt(px(2.))
        .flex()
        .flex_col()
        .children(rows)
        .child(
            div()
                .mt(px(8.))
                .flex()
                .gap(px(14.))
                .child(action_link(
                    "attr-add",
                    "+ Aggiungi attributo",
                    cx.listener(|this, _, window, cx| this.start_edit(Edit::Attr { name: String::new() }, String::new(), window, cx)),
                ))
                .child(action_link("attr-html", "Modifica come HTML", cx.listener(move |this, _, window, cx| this.start_edit(Edit::Html, html.clone(), window, cx)))),
        )
        .into_any_element()
}

fn listeners_tab(tree: &Tree, cx: &mut Context<Browser>) -> AnyElement {
    let Some(listeners) = &tree.data.listeners else { return quiet("Lettura dei listener…") };
    let own_only = tree.data.options.own_listeners;
    let mut groups: BTreeMap<&str, Vec<&Listener>> = BTreeMap::new();
    for listener in listeners.iter().filter(|listener| !own_only || listener.own) {
        groups.entry(listener.kind.as_str()).or_default().push(listener);
    }
    let mut blocks: Vec<AnyElement> = vec![
        div()
            .pt(px(2.))
            .pb(px(6.))
            .flex()
            .items_center()
            .gap(px(6.))
            .child(chip("listeners-own", "Solo dell'elemento", own_only).on_click(cx.listener(|this, _, _, cx| {
                if let Some(tools) = &mut this.devtools {
                    tools.tree.data.options.own_listeners = !tools.tree.data.options.own_listeners;
                }
                cx.notify();
            })))
            .child(div().flex_1())
            .child(div().text_size(px(10.5)).text_color(style::faint_text()).child(SharedString::from(format!("{} eventi", groups.len()))))
            .into_any_element(),
    ];
    if groups.is_empty() {
        blocks.push(quiet("Nessun listener. Quelli aggiunti prima che gli strumenti si aprissero si vedono ricaricando la pagina con gli strumenti aperti."));
        blocks.push(
            div()
                .pt(px(8.))
                .child(action_link(
                    "listeners-reload",
                    "Ricarica la pagina",
                    cx.listener(|this, _, _, _| {
                        if let Some(web) = this.active_tab().and_then(|tab| tab.web.clone()) {
                            web.reload();
                        }
                    }),
                ))
                .into_any_element(),
        );
    }
    let mut key: usize = 0;
    for (kind, list) in groups {
        blocks.push(
            div()
                .mt(px(6.))
                .flex()
                .items_center()
                .gap(px(6.))
                .child(div().font_family(MONO).text_size(px(12.)).font_weight(gpui::FontWeight::SEMIBOLD).child(SharedString::from(kind.to_string())))
                .child(small_badge(list.len().to_string(), style::faint_text()))
                .into_any_element(),
        );
        for listener in list {
            key += 1;
            let id = listener.id;
            let place = super::super::console::source_place(&listener.source);
            let flags: Vec<&str> = [(listener.capture, "capture"), (listener.once, "once"), (listener.passive, "passive")]
                .into_iter()
                .filter_map(|(on, label)| on.then_some(label))
                .collect();
            blocks.push(
                div()
                    .ml(px(8.))
                    .py(px(4.))
                    .border_b_1()
                    .border_color(style::veil(0.04))
                    .flex()
                    .flex_col()
                    .gap(px(2.))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(6.))
                            .text_size(px(11.))
                            .child(div().font_family(MONO).text_color(if listener.own { tag_color() } else { style::muted() }).child(SharedString::from(listener.on.clone())))
                            .children(flags.into_iter().map(|flag| small_badge(flag, style::faint_text())))
                            .child(div().flex_1())
                            .child(
                                div()
                                    .id(("listener-source", key))
                                    .max_w(px(150.))
                                    .overflow_hidden()
                                    .whitespace_nowrap()
                                    .text_ellipsis()
                                    .text_size(px(10.5))
                                    .text_color(style::faint_text())
                                    .when_some(place, |link, (url, line)| {
                                        link.cursor_pointer()
                                            .hover(|link| link.text_color(style::accent()))
                                            .on_click(cx.listener(move |this, _, _, cx| this.open_source_at(url.clone(), line, cx)))
                                    })
                                    .child(SharedString::from(super::super::short_source(&listener.source))),
                            )
                            .when(id >= 0, |row| {
                                row.child(action_link_owned(("listener-remove", key), "Rimuovi", cx.listener(move |this, _, _, cx| this.remove_listener(id, cx))))
                            }),
                    )
                    .child(
                        div()
                            .font_family(MONO)
                            .text_size(px(10.5))
                            .text_color(style::faint_text())
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .text_ellipsis()
                            .child(SharedString::from(listener.code.clone())),
                    )
                    .into_any_element(),
            );
        }
    }
    div().flex().flex_col().children(blocks).into_any_element()
}

fn action_link_owned(
    id: impl Into<gpui::ElementId>,
    label: &'static str,
    on_click: impl Fn(&gpui::ClickEvent, &mut Window, &mut gpui::App) + 'static,
) -> AnyElement {
    div()
        .id(id)
        .flex_none()
        .text_size(px(11.))
        .text_color(style::accent())
        .cursor_pointer()
        .hover(|link| link.text_color(style::text()))
        .on_click(on_click)
        .child(label)
        .into_any_element()
}

fn accessibility_tab(tree: &Tree) -> AnyElement {
    let Some(a11y) = &tree.data.a11y else { return quiet("Lettura dell'accessibilità…") };
    let fact = |label: gpui::SharedString, value: AnyElement| {
        div()
            .py(px(4.))
            .flex()
            .items_start()
            .gap(px(10.))
            .border_b_1()
            .border_color(style::veil(0.04))
            .text_size(px(11.5))
            .child(div().w(px(110.)).flex_none().text_color(style::faint_text()).child(label))
            .child(div().flex_1().min_w_0().child(value))
            .into_any_element()
    };
    let text = |value: String, color: Hsla| div().text_color(color).child(SharedString::from(value)).into_any_element();
    let mut rows = vec![
        fact("Ruolo".into(), text(a11y.role.clone(), tag_color())),
        fact(
            "Nome".into(),
            if a11y.name.is_empty() {
                text("nessuno".into(), style::faint_text())
            } else {
                div()
                    .flex()
                    .flex_wrap()
                    .gap(px(6.))
                    .child(div().child(SharedString::from(format!("«{}»", a11y.name))))
                    .child(div().text_color(style::faint_text()).child(SharedString::from(format!("da {}", a11y.from))))
                    .into_any_element()
            },
        ),
    ];
    if !a11y.description.is_empty() {
        rows.push(fact("Descrizione".into(), text(a11y.description.clone(), style::text())));
    }
    rows.push(fact("Focalizzabile".into(), text(if a11y.focusable { "sì".into() } else { "no".into() }, style::text())));
    rows.push(fact(
        "Nascosto".into(),
        if a11y.hidden.is_empty() { text("no".into(), style::text()) } else { text(format!("sì, da {}", a11y.hidden), hsla(40. / 360., 0.85, 0.60, 1.)) },
    ));
    for (label, value) in &a11y.states {
        rows.push(fact("Stato".into(), text(format!("{label}: {value}"), style::text())));
    }
    for (name, value) in &a11y.aria {
        rows.push(fact(
            "ARIA".into(),
            div()
                .font_family(MONO)
                .flex()
                .gap(px(6.))
                .child(div().text_color(name_color()).child(SharedString::from(name.clone())))
                .child(div().text_color(value_color()).child(SharedString::from(format!("\"{value}\""))))
                .into_any_element(),
        ));
    }
    if !a11y.engine.0.is_empty() || !a11y.engine.1.is_empty() {
        rows.push(fact(format!("Per {}", platform::system::ENGINE).into(), text(format!("{} «{}»", a11y.engine.0, a11y.engine.1), style::muted())));
    }
    if !a11y.chain.is_empty() {
        let chain = a11y
            .chain
            .iter()
            .map(|(role, name)| if name.is_empty() { role.clone() } else { format!("{role} «{name}»") })
            .collect::<Vec<_>>()
            .join(" › ");
        rows.push(fact("Dentro".into(), text(chain, style::muted())));
    }
    div()
        .flex()
        .flex_col()
        .children(rows)
        .child(div().pt(px(8.)).text_size(px(10.5)).text_color(style::faint_text()).child("Ruolo e nome calcolati da Sail con le regole ARIA."))
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_rules_and_colors() {
        let value = serde_json::json!({"sections": [{"title": "", "rules": [
            {"id": 0, "sel": "element.style", "spec": [1, 0, 0], "inline": true, "decls": []},
            {"id": 1, "sel": "a, .x p", "part": ".x p", "spec": [0, 1, 1], "src": "app.css", "key": "https://a.it/app.css",
             "ctx": "@media (min-width: 600px)", "decls": [{"n": "color", "v": "red", "imp": true}, {"n": "margin", "v": "0px", "off": true}]}
        ]}, {"title": "Ereditato da body", "path": [1], "rules": []}], "missing": [], "states": ["hover"]});
        let sections = parse_sections(&value);
        assert_eq!(sections.len(), 2);
        assert_eq!(sections[0].rules[1].specificity, [0, 1, 1]);
        assert!(sections[0].rules[1].decls[0].important);
        assert!(sections[0].rules[1].decls[1].overridden);
        assert_eq!(sections[1].path, Some(vec![1]));
        assert!(css_color("1px solid #fff").is_some());
        assert!(css_color("rgba(0, 0, 0, 0.5)").is_some_and(|color| (color.a - 0.5).abs() < 0.01));
        assert!(css_color("rgb(10 20 30 / 50%)").is_some());
        assert!(css_color("auto").is_none());
        let computed = parse_computed(r#"[["color", "rgb(0, 0, 0)", true, ""], ["display", "flex", false, ".x · app.css"]]"#);
        assert_eq!(computed[1].from, ".x · app.css");
        let a11y = A11y::from(r#"{"role": "button", "name": "Invia", "from": "contenuto", "aria": [["aria-pressed", "true"]], "focusable": true, "states": [], "chain": [["navigation", "Menu"]], "engine": ["", ""]}"#)
            .expect("a11y");
        assert_eq!(a11y.chain[0].0, "navigation");
    }
}
