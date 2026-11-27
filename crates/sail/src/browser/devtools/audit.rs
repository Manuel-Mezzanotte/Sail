//! The tools' checks: a quick audit of the page in three groups,
//! accessibility, search engines and good habits, each with its score;
//! every check says what to do, and the elements at fault open in the
//! elements' tree with a click.

use std::collections::HashSet;

use gpui::{
    AnyElement, Context, Hsla, InteractiveElement, IntoElement, ParentElement, SharedString, StatefulInteractiveElement,
    Styled, div, hsla, prelude::*, px,
};
use serde_json::Value;

use super::{Browser, MONO, card, chip, empty, toolbar};
use crate::style;
use crate::widgets::sized_icon;

#[derive(Clone, Debug)]
struct Check {
    group: String,
    id: String,
    title: String,
    advice: String,
    count: u64,
    /// Elements at fault: their path in the tree, and a selector.
    examples: Vec<(Option<Vec<usize>>, String)>,
}

#[derive(Default)]
pub struct Audit {
    checks: Vec<Check>,
    open: HashSet<String>,
    pub ran: bool,
}

const GROUPS: [&str; 3] = ["Accessibilità", "SEO", "Buone pratiche"];

/// The share of a group's checks that pass, from 0 to 100.
fn score(checks: &[Check], group: &str) -> u32 {
    let inside: Vec<&Check> = checks.iter().filter(|check| check.group == group).collect();
    if inside.is_empty() {
        return 0;
    }
    let passed = inside.iter().filter(|check| check.count == 0).count();
    (passed * 100 / inside.len()) as u32
}

fn score_color(score: u32) -> Hsla {
    match score {
        90..=100 => hsla(150. / 360., 0.55, 0.60, 1.),
        50..=89 => hsla(38. / 360., 0.85, 0.60, 1.),
        _ => style::danger(),
    }
}

impl Browser {
    pub(super) fn load_audit(&mut self, cx: &mut Context<Self>) {
        let Some(pending) = self.page_call("__sailAudit()".into()) else { return };
        cx.spawn(async move |this, cx| {
            let Ok(Ok(text)) = pending.await else { return };
            let checks: Vec<Check> = serde_json::from_str::<Vec<Value>>(&text)
                .unwrap_or_default()
                .iter()
                .map(|check| {
                    let text = |key: &str| check.get(key).and_then(Value::as_str).unwrap_or_default().to_string();
                    Check {
                        group: text("group"),
                        id: text("id"),
                        title: text("title"),
                        advice: text("advice"),
                        count: check.get("count").and_then(Value::as_u64).unwrap_or(0),
                        examples: check
                            .get("examples")
                            .and_then(Value::as_array)
                            .map(|list| {
                                list.iter()
                                    .map(|example| {
                                        let path = example.get("path").and_then(Value::as_array).map(|path| {
                                            path.iter().filter_map(Value::as_u64).map(|index| index as usize).collect()
                                        });
                                        (path, example.get("label").and_then(Value::as_str).unwrap_or_default().to_string())
                                    })
                                    .collect()
                            })
                            .unwrap_or_default(),
                    }
                })
                .collect();
            let _ = this.update(cx, |this, cx| {
                if let Some(tools) = &mut this.devtools {
                    tools.audit.checks = checks;
                    tools.audit.ran = true;
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn render_audit(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let tools = self.devtools.as_ref().expect("open");
        let audit = &tools.audit;
        let bar = toolbar(
            vec![chip("audit-run", "Esegui di nuovo", false).on_click(cx.listener(|this, _, _, cx| this.load_audit(cx))).into_any_element()],
            "Controlli veloci sulla pagina com'è adesso".into(),
        );
        if !audit.ran {
            return div().flex_1().flex().flex_col().child(bar).child(empty("Controllo in corso…")).into_any_element();
        }
        // The three scores.
        let scores = GROUPS.map(|group| {
            let value = score(&audit.checks, group);
            let color = score_color(value);
            div()
                .flex_1()
                .flex()
                .flex_col()
                .items_center()
                .gap(px(6.))
                .py(px(10.))
                .rounded(px(10.))
                .bg(style::veil(0.04))
                .child(
                    div()
                        .size(px(54.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded_full()
                        .border_3()
                        .border_color(color)
                        .bg(color.opacity(0.10))
                        .text_size(px(17.))
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .text_color(color)
                        .child(SharedString::from(value.to_string())),
                )
                .child(div().text_size(px(11.5)).text_color(style::muted()).child(group))
        });
        let mut cards: Vec<AnyElement> = vec![div().flex().gap(px(8.)).children(scores).into_any_element()];
        for group in GROUPS {
            let mut checks: Vec<Check> = audit.checks.iter().filter(|check| check.group == group).cloned().collect();
            // What fails first.
            checks.sort_by_key(|check| check.count == 0);
            let rows: Vec<AnyElement> = checks
                .into_iter()
                .map(|check| {
                    let passed = check.count == 0;
                    let open = audit.open.contains(&check.id);
                    let id = check.id.clone();
                    let (mark, color) = if passed { ("✓", hsla(150. / 360., 0.55, 0.60, 1.)) } else { ("✕", style::danger()) };
                    div()
                        .flex()
                        .flex_col()
                        .border_b_1()
                        .border_color(style::veil(0.05))
                        .child(
                            div()
                                .id(SharedString::from(format!("check-{}", check.id)))
                                .py(px(6.))
                                .flex()
                                .items_center()
                                .gap(px(8.))
                                .cursor_pointer()
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    if let Some(tools) = &mut this.devtools
                                        && !tools.audit.open.remove(&id)
                                    {
                                        tools.audit.open.insert(id.clone());
                                    }
                                    cx.notify();
                                }))
                                .child(div().w(px(12.)).flex_none().text_color(color).font_weight(gpui::FontWeight::BOLD).text_size(px(12.)).child(mark))
                                .child(div().flex_1().text_size(px(12.)).child(SharedString::from(check.title.clone())))
                                .when(!passed && check.count > 1, |row| {
                                    row.child(div().text_size(px(10.5)).px(px(6.)).rounded_full().bg(style::danger().opacity(0.18)).text_color(style::danger()).child(SharedString::from(check.count.to_string())))
                                })
                                .child(sized_icon(if open { "icons/chevron-up.svg" } else { "icons/chevron-down.svg" }, style::faint_text(), 11.)),
                        )
                        .when(open, |row| {
                            row.child(
                                div()
                                    .pl(px(20.))
                                    .pb(px(8.))
                                    .flex()
                                    .flex_col()
                                    .gap(px(3.))
                                    .child(div().text_size(px(11.5)).text_color(style::muted()).child(SharedString::from(check.advice.clone())))
                                    .children(check.examples.iter().enumerate().map(|(index, (path, label))| {
                                        let path = path.clone();
                                        div()
                                            .id(SharedString::from(format!("check-{}-{index}", check.id)))
                                            .font_family(MONO)
                                            .text_size(px(10.5))
                                            .text_color(style::accent())
                                            .overflow_hidden()
                                            .whitespace_nowrap()
                                            .text_ellipsis()
                                            .cursor_pointer()
                                            .hover(|link| link.text_color(style::text()))
                                            .on_click(cx.listener(move |this, _, _, cx| this.reveal_node(path.clone(), cx)))
                                            .child(SharedString::from(label.clone()))
                                    })),
                            )
                        })
                        .into_any_element()
                })
                .collect();
            cards.push(card(group, rows));
        }
        div()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .child(bar)
            .child(div().id("audit-cards").flex_1().min_h_0().overflow_y_scroll().p(px(10.)).flex().flex_col().gap(px(10.)).children(cards))
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scores_a_group() {
        let check = |group: &str, count| Check {
            group: group.into(),
            id: String::new(),
            title: String::new(),
            advice: String::new(),
            count,
            examples: Vec::new(),
        };
        let checks = vec![check("SEO", 0), check("SEO", 0), check("SEO", 3), check("SEO", 0)];
        assert_eq!(score(&checks, "SEO"), 75);
        assert_eq!(score(&checks, "Accessibilità"), 0);
    }
}
