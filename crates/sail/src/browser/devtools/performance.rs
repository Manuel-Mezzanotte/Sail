//! The tools' performance: a live monitor of the tab (its process's CPU
//! and memory, the page's elements, listeners and frames per second, over
//! the last minute), the load's phases as one bar, the vitals with their
//! verdict, what the page weighs by kind, its structure, and how smoothly
//! it draws.

use std::collections::VecDeque;
use std::time::{Duration, Instant};

use gpui::{
    AnyElement, Context, Hsla, IntoElement, ParentElement, SharedString, Styled, div, hsla, prelude::*, px, relative,
};
use sail_core::downloads::format_size;
use serde_json::Value;

use super::{Browser, MONO, Pane, card, chip, empty, seconds, stat_tile, toolbar};
use crate::style;

/// The samples the monitor keeps: a minute, one a second.
const SAMPLES: usize = 60;

/// One second of the monitor.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Sample {
    /// Percent of one core (more than 100 with several).
    cpu: f32,
    memory: u64,
    nodes: u64,
    listeners: u64,
    fps: Option<u32>,
}

#[derive(Default)]
pub struct Perf {
    data: Option<Value>,
    /// Frames per second, and the slowest frame in milliseconds.
    pub fps: Option<(u64, u64)>,
    pub measuring: bool,
    memory: Option<u64>,
    /// The monitor runs while the pane is in view.
    live: bool,
    samples: VecDeque<Sample>,
    /// The process's time on the processors at the last reading.
    last_cpu: Option<(u64, Instant)>,
}

/// Good, to improve, poor: the thresholds Google uses for the vitals.
fn verdict(value: f64, good: f64, poor: f64) -> (Hsla, &'static str) {
    if value <= good {
        (hsla(150. / 360., 0.55, 0.60, 1.), "buono")
    } else if value <= poor {
        (hsla(38. / 360., 0.85, 0.60, 1.), "da migliorare")
    } else {
        (style::danger(), "scarso")
    }
}

impl Browser {
    /// The monitor, every second while the pane is in view.
    fn start_monitor(&mut self, cx: &mut Context<Self>) {
        let Some(tools) = &mut self.devtools else { return };
        if tools.perf.live {
            return;
        }
        tools.perf.live = true;
        tools.perf.last_cpu = None;
        let _ = self.page_call("__sailMonitor(true)".into());
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_secs(1)).await;
                let going = this.update(cx, |this, cx| this.sample_monitor(cx)).unwrap_or(false);
                if !going {
                    break;
                }
            }
        })
        .detach();
    }

    /// One reading of the monitor; false once it stops (another pane).
    fn sample_monitor(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(tools) = &self.devtools else { return false };
        if tools.pane != Pane::Performance {
            let _ = self.page_call("__sailMonitor(false)".into());
            if let Some(tools) = &mut self.devtools {
                tools.perf.live = false;
            }
            return false;
        }
        let pid = self.tab(tools.tab).and_then(|tab| tab.web.as_ref()).and_then(|web| web.process_id());
        let memory = pid.and_then(sail_webkit::processes::footprint).unwrap_or(0);
        let time = pid.and_then(sail_webkit::processes::cpu_time);
        let now = Instant::now();
        let cpu = match (time, tools.perf.last_cpu) {
            (Some(time), Some((before, at))) if time >= before => (time - before) as f64 / now.duration_since(at).as_nanos().max(1) as f64 * 100.,
            _ => 0.,
        } as f32;
        let Some(pending) = self.page_call("__sailMonitorRead()".into()) else { return false };
        if let Some(tools) = &mut self.devtools {
            tools.perf.last_cpu = time.map(|time| (time, now));
        }
        cx.spawn(async move |this, cx| {
            let page = match pending.await {
                Ok(Ok(text)) => serde_json::from_str::<Value>(&text).unwrap_or(Value::Null),
                _ => Value::Null,
            };
            let count = |key: &str| page.get(key).and_then(Value::as_u64).unwrap_or(0);
            let sample = Sample {
                cpu,
                memory,
                nodes: count("nodes"),
                listeners: count("listeners"),
                fps: page.get("fps").and_then(Value::as_u64).map(|fps| fps as u32),
            };
            let _ = this.update(cx, |this, cx| {
                let Some(tools) = &mut this.devtools else { return };
                let samples = &mut tools.perf.samples;
                samples.push_back(sample);
                while samples.len() > SAMPLES {
                    samples.pop_front();
                }
                cx.notify();
            });
        })
        .detach();
        true
    }

    pub(super) fn load_perf(&mut self, cx: &mut Context<Self>) {
        self.start_monitor(cx);
        let memory = self
            .devtools
            .as_ref()
            .and_then(|tools| self.tab(tools.tab))
            .and_then(|tab| tab.web.as_ref())
            .and_then(|web| web.process_id())
            .and_then(sail_webkit::processes::footprint);
        if let Some(tools) = &mut self.devtools {
            tools.perf.memory = memory;
        }
        let Some(pending) = self.page_call("__sailPerf()".into()) else { return };
        cx.spawn(async move |this, cx| {
            let Ok(Ok(text)) = pending.await else { return };
            let data = serde_json::from_str::<Value>(&text).ok();
            let _ = this.update(cx, |this, cx| {
                if let Some(tools) = &mut this.devtools {
                    tools.perf.data = data;
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn measure_fps(&mut self, cx: &mut Context<Self>) {
        if let Some(tools) = &mut self.devtools {
            tools.perf.measuring = true;
            tools.perf.fps = None;
        }
        let _ = self.page_call("__sailFps()".into());
        cx.notify();
    }

    pub(super) fn render_performance(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let tools = self.devtools.as_ref().expect("open");
        let perf = &tools.perf;
        let bar = toolbar(
            vec![
                chip("perf-refresh", "Aggiorna", false).on_click(cx.listener(|this, _, _, cx| this.load_perf(cx))).into_any_element(),
                chip("perf-reload", "Ricarica e misura", false)
                    .on_click(cx.listener(|this, _, _, cx| {
                        if let Some(web) = this.active_tab().and_then(|tab| tab.web.clone()) {
                            web.reload_from_origin();
                        }
                        cx.notify();
                    }))
                    .into_any_element(),
            ],
            "Misure del browser, come le vede la pagina".into(),
        );
        let monitor = monitor_card(&perf.samples);
        let Some(data) = perf.data.clone() else {
            return div().flex_1().flex().flex_col().child(bar).child(empty("Misura in corso…")).into_any_element();
        };
        let number = |value: &Value, key: &str| value.get(key).and_then(Value::as_f64);
        let mut cards: Vec<AnyElement> = vec![monitor];

        // The load, phase by phase.
        if let Some(nav) = data.get("nav").filter(|nav| !nav.is_null()) {
            let phases = [
                ("Redirect", "redirect", hsla(0., 0., 0.6, 1.)),
                ("DNS", "dns", hsla(190. / 360., 0.6, 0.6, 1.)),
                ("Connessione", "connect", hsla(170. / 360., 0.55, 0.55, 1.)),
                ("TLS", "tls", hsla(280. / 360., 0.55, 0.65, 1.)),
                ("Attesa del server", "wait", hsla(38. / 360., 0.80, 0.60, 1.)),
                ("Download", "download", hsla(212. / 360., 0.75, 0.65, 1.)),
                ("Costruzione della pagina", "dom", hsla(330. / 360., 0.60, 0.68, 1.)),
            ];
            let total: f64 = phases.iter().map(|(_, key, _)| number(nav, key).unwrap_or(0.)).sum::<f64>().max(1.);
            let load = number(nav, "load").unwrap_or(0.);
            let segments = phases.iter().filter_map(|(_, key, color)| {
                let value = number(nav, key).unwrap_or(0.);
                (value > 0.).then(|| div().h_full().w(gpui::relative((value / total) as f32)).bg(*color).into_any_element())
            });
            let legend = phases.iter().filter_map(|(label, key, color)| {
                let value = number(nav, key).unwrap_or(0.);
                (value > 0.5).then(|| {
                    div()
                        .flex()
                        .items_center()
                        .gap(px(8.))
                        .text_size(px(11.5))
                        .child(div().size(px(8.)).rounded_full().bg(*color))
                        .child(div().flex_1().text_color(style::muted()).child(*label))
                        .child(div().child(SharedString::from(seconds(value))))
                        .into_any_element()
                })
            });
            let protocol = nav.get("protocol").and_then(Value::as_str).unwrap_or_default().to_string();
            cards.push(card(
                "Caricamento",
                vec![
                    div()
                        .flex()
                        .items_baseline()
                        .gap(px(8.))
                        .child(div().text_size(px(26.)).font_weight(gpui::FontWeight::LIGHT).child(SharedString::from(seconds(load))))
                        .child(div().text_size(px(11.5)).text_color(style::faint_text()).child(SharedString::from(format!(
                            "pagina pronta · {} · {}",
                            format_size(number(nav, "transfer").unwrap_or(0.) as u64),
                            if protocol.is_empty() { "—".into() } else { protocol }
                        ))))
                        .into_any_element(),
                    div().mt(px(8.)).h(px(10.)).w_full().flex().rounded_full().overflow_hidden().bg(style::veil(0.06)).children(segments).into_any_element(),
                    div().mt(px(8.)).flex().flex_col().gap(px(3.)).children(legend).into_any_element(),
                ],
            ));
        }

        // The vitals.
        let vital = |label: &'static str, value: Option<f64>, shown: Option<String>, good: f64, poor: f64| -> AnyElement {
            match value {
                Some(value) => {
                    let (color, word) = verdict(value, good, poor);
                    stat_tile(label, shown.unwrap_or_else(|| seconds(value)), word, color)
                }
                None => stat_tile(label, "—".into(), "non disponibile", style::faint_text()),
            }
        };
        let nav = data.get("nav").cloned().unwrap_or(Value::Null);
        let cls = number(&data, "cls");
        cards.push(card(
            "Web Vitals",
            vec![
                div()
                    .flex()
                    .flex_wrap()
                    .gap(px(8.))
                    .child(vital("Primo contenuto (FCP)", number(&data, "fcp"), None, 1800., 3000.))
                    .child(vital("Contenuto più grande (LCP)", number(&data, "lcp"), None, 2500., 4000.))
                    .child(vital("Spostamenti (CLS)", cls, cls.map(|cls| format!("{cls:.3}")), 0.1, 0.25))
                    .child(vital("Risposta del server (TTFB)", number(&nav, "ttfb"), None, 800., 1800.))
                    .child(vital("Reattività (INP)", number(&data, "inp"), None, 200., 500.))
                    .child(vital("DOM pronto", number(&nav, "dcl"), None, 1500., 3500.))
                    .into_any_element(),
            ],
        ));

        // What it weighs, by kind.
        if let Some(kinds) = data.get("kinds").and_then(Value::as_object).filter(|kinds| !kinds.is_empty()) {
            let mut list: Vec<(String, u64, u64)> = kinds
                .iter()
                .map(|(kind, value)| {
                    (kind.clone(), value.get("count").and_then(Value::as_u64).unwrap_or(0), value.get("bytes").and_then(Value::as_u64).unwrap_or(0))
                })
                .collect();
            // Other sites often hide their sizes: then the count tells.
            let total: u64 = list.iter().map(|row| row.2).sum();
            let by_bytes = total > 10_000;
            list.sort_by(|a, b| if by_bytes { b.2.cmp(&a.2) } else { b.1.cmp(&a.1) });
            let heaviest = list.first().map(|row| if by_bytes { row.2 } else { row.1 }).unwrap_or(1).max(1);
            let rows = list.into_iter().map(|(kind, count, bytes)| {
                let share = if by_bytes { bytes as f32 } else { count as f32 } / heaviest as f32;
                let label = if bytes > 0 { format!("{count} · {}", format_size(bytes)) } else { format!("{count} file") };
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .text_size(px(11.5))
                    .child(div().w(px(70.)).text_color(style::muted()).child(SharedString::from(kind)))
                    .child(
                        div()
                            .flex_1()
                            .h(px(6.))
                            .rounded_full()
                            .bg(style::veil(0.05))
                            .child(div().h_full().rounded_full().w(gpui::relative(share)).bg(style::accent().opacity(0.75))),
                    )
                    .child(div().w(px(110.)).flex().justify_end().child(SharedString::from(label)))
                    .into_any_element()
            });
            let summary = if by_bytes {
                format!("{} in tutto", format_size(total))
            } else {
                "Per numero di file: gli altri siti non dicono quanto pesano".to_string()
            };
            cards.push(card(
                "Peso delle risorse",
                vec![
                    div().text_size(px(11.)).text_color(style::faint_text()).child(SharedString::from(summary)).into_any_element(),
                    div().mt(px(6.)).flex().flex_col().gap(px(5.)).children(rows).into_any_element(),
                ],
            ));
        }

        // The page's structure.
        let count = |key: &str| data.get(key).and_then(Value::as_u64).unwrap_or(0);
        let viewport = data.get("viewport").and_then(Value::as_array).cloned().unwrap_or_default();
        let nodes = count("nodes");
        cards.push(card(
            "Struttura",
            vec![
                div()
                    .flex()
                    .flex_wrap()
                    .gap(px(8.))
                    .child(stat_tile("Elementi", nodes.to_string(), if nodes > 1500 { "tanti" } else { "ok" }, if nodes > 1500 { hsla(38. / 360., 0.85, 0.60, 1.) } else { hsla(150. / 360., 0.55, 0.60, 1.) }))
                    .child(stat_tile("Profondità", count("depth").to_string(), "livelli", style::muted()))
                    .child(stat_tile("Figli al massimo", count("widest").to_string(), "in un elemento", style::muted()))
                    .child(stat_tile("Immagini", count("images").to_string(), "", style::muted()))
                    .child(stat_tile("Script", count("scripts").to_string(), "", style::muted()))
                    .child(stat_tile(
                        "Finestra",
                        format!("{} × {}", viewport.first().and_then(Value::as_f64).unwrap_or(0.), viewport.get(1).and_then(Value::as_f64).unwrap_or(0.)),
                        "punti CSS",
                        style::muted(),
                    ))
                    .into_any_element(),
            ],
        ));

        // Memory and smoothness.
        let fps = perf.fps;
        let measuring = perf.measuring;
        cards.push(card(
            "Memoria e fluidità",
            vec![
                div()
                    .flex()
                    .flex_wrap()
                    .gap(px(8.))
                    .child(match perf.memory {
                        Some(bytes) => stat_tile("Memoria della scheda", format_size(bytes), "il suo processo", style::muted()),
                        None => stat_tile("Memoria della scheda", "—".into(), "non disponibile", style::faint_text()),
                    })
                    .child(match fps {
                        Some((frames, worst)) => {
                            let (color, word) = if frames >= 55 {
                                (hsla(150. / 360., 0.55, 0.60, 1.), "fluida")
                            } else if frames >= 30 {
                                (hsla(38. / 360., 0.85, 0.60, 1.), "a scatti")
                            } else {
                                (style::danger(), "lenta")
                            };
                            stat_tile("Fotogrammi al secondo", format!("{frames}"), format!("{word} · frame più lento {worst} ms"), color)
                        }
                        None => stat_tile("Fotogrammi al secondo", if measuring { "…".into() } else { "—".into() }, "misura per 1,5 s", style::faint_text()),
                    })
                    .into_any_element(),
                chip("perf-fps", "Misura la fluidità", measuring)
                    .on_click(cx.listener(|this, _, _, cx| this.measure_fps(cx)))
                    .into_any_element(),
            ],
        ));

        div()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .child(bar)
            .child(div().id("perf-cards").flex_1().min_h_0().overflow_y_scroll().p(px(10.)).flex().flex_col().gap(px(10.)).children(cards))
            .into_any_element()
    }
}

/// The monitor: each measure now, and its last minute as bars.
fn monitor_card(samples: &VecDeque<Sample>) -> AnyElement {
    let last = samples.back().copied().unwrap_or_default();
    let series = |value: fn(&Sample) -> f32| -> Vec<f32> { samples.iter().map(value).collect() };
    let cpu = series(|sample| sample.cpu);
    let memory = series(|sample| sample.memory as f32);
    let nodes = series(|sample| sample.nodes as f32);
    let listeners = series(|sample| sample.listeners as f32);
    let fps = series(|sample| sample.fps.unwrap_or(0) as f32);
    let peak = |values: &[f32], least: f32| values.iter().copied().fold(least, f32::max);
    let rows = vec![
        monitor_row("CPU", format!("{:.0}%", last.cpu), &cpu, peak(&cpu, 100.), hsla(28. / 360., 0.85, 0.60, 1.)),
        monitor_row("Memoria", format_size(last.memory), &memory, peak(&memory, 1.) * 1.1, hsla(212. / 360., 0.75, 0.65, 1.)),
        monitor_row("Elementi", last.nodes.to_string(), &nodes, peak(&nodes, 1.) * 1.1, hsla(330. / 360., 0.60, 0.68, 1.)),
        monitor_row("Listener", last.listeners.to_string(), &listeners, peak(&listeners, 1.) * 1.1, hsla(270. / 360., 0.55, 0.70, 1.)),
        monitor_row(
            "Fotogrammi/s",
            last.fps.map(|fps| fps.to_string()).unwrap_or_else(|| "—".into()),
            &fps,
            peak(&fps, 60.),
            hsla(150. / 360., 0.55, 0.60, 1.),
        ),
    ];
    card(
        "Monitor dal vivo",
        vec![
            div()
                .text_size(px(11.))
                .text_color(style::faint_text())
                .child("Il processo della scheda e la pagina, ogni secondo, nell'ultimo minuto. Listener: da quando gli strumenti sono aperti.")
                .into_any_element(),
            div().mt(px(6.)).flex().flex_col().gap(px(6.)).children(rows).into_any_element(),
        ],
    )
}

fn monitor_row(label: &'static str, value: String, values: &[f32], most: f32, color: Hsla) -> AnyElement {
    let most = most.max(f32::EPSILON);
    let missing = SAMPLES.saturating_sub(values.len());
    let bars = (0..missing).map(|_| div().flex_1().into_any_element()).chain(values.iter().map(|value| {
        div()
            .flex_1()
            .h(relative((value / most).clamp(0.03, 1.)))
            .rounded_t(px(1.5))
            .bg(color.opacity(0.75))
            .into_any_element()
    }));
    div()
        .flex()
        .items_center()
        .gap(px(10.))
        .child(
            div()
                .w(px(104.))
                .flex_none()
                .flex()
                .flex_col()
                .child(div().text_size(px(10.5)).text_color(style::faint_text()).child(label))
                .child(div().font_family(MONO).text_size(px(13.)).child(SharedString::from(value))),
        )
        .child(div().flex_1().h(px(34.)).flex().items_end().gap(px(1.)).p(px(2.)).rounded(px(6.)).bg(style::veil(0.04)).children(bars))
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::verdict;

    #[test]
    fn judges_the_vitals() {
        assert_eq!(verdict(1200., 2500., 4000.).1, "buono");
        assert_eq!(verdict(3000., 2500., 4000.).1, "da migliorare");
        assert_eq!(verdict(5000., 2500., 4000.).1, "scarso");
    }
}
