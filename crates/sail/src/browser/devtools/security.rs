//! The tools' security: how the page arrived (https, its certificate and
//! who vouches for it), what of it came over plain http, which other
//! sites it talks to, what the adblock stopped, the site's permissions,
//! and what the page itself declares.

use std::collections::BTreeMap;

use gpui::{AnyElement, Context, Hsla, IntoElement, ParentElement, SharedString, Styled, div, hsla, prelude::*, px};
use sail_core::sites::{Permission, site_of};
use serde_json::Value;

use super::{Browser, MONO, card, chip, toolbar};
use crate::style;
use crate::widgets::sized_icon;

#[derive(Default)]
pub struct SecurityData {
    native: Option<platform::Security>,
    page: Option<Value>,
}

fn green() -> Hsla {
    hsla(150. / 360., 0.55, 0.60, 1.)
}

fn amber() -> Hsla {
    hsla(38. / 360., 0.85, 0.60, 1.)
}

/// A line of a list: a mark, words, and a value at the end.
fn fact(ok: Option<bool>, text: impl Into<SharedString>, value: impl Into<SharedString>) -> AnyElement {
    let (mark, color) = match ok {
        Some(true) => ("✓", green()),
        Some(false) => ("✕", style::danger()),
        None => ("•", style::faint_text()),
    };
    div()
        .flex()
        .items_center()
        .gap(px(8.))
        .py(px(2.))
        .text_size(px(12.))
        .child(div().w(px(12.)).flex_none().text_color(color).font_weight(gpui::FontWeight::BOLD).child(mark))
        .child(div().flex_1().min_w_0().child(text.into()))
        .child(div().flex_none().text_color(style::muted()).child(value.into()))
        .into_any_element()
}

/// The same page, its fragment aside.
fn same_page(a: &str, b: &str) -> bool {
    a.split('#').next() == b.split('#').next()
}

/// The headers that make a page safer: each there (with its value) or
/// missing, with what it is for.
fn security_headers(headers: Option<&[(String, String)]>, https: bool) -> Vec<AnyElement> {
    let Some(headers) = headers else {
        return vec![
            div()
                .text_size(px(11.5))
                .text_color(style::faint_text())
                .child("Le intestazioni della pagina si leggono quando arriva con gli strumenti aperti: ricaricala.")
                .into_any_element(),
        ];
    };
    let find = |name: &str| headers.iter().find(|(key, _)| key.eq_ignore_ascii_case(name)).map(|(_, value)| value.clone());
    let wanted: [(&str, &str, bool); 9] = [
        ("Strict-Transport-Security", "solo https d'ora in poi (HSTS)", https),
        ("Content-Security-Policy", "da dove possono venire script e altro", true),
        ("X-Content-Type-Options", "niente indovinare il tipo dei file", true),
        ("X-Frame-Options", "chi può mostrarla in un riquadro", false),
        ("Referrer-Policy", "cosa sa un sito di chi arriva da qui", true),
        ("Permissions-Policy", "fotocamera, microfono, posizione…", false),
        ("Cross-Origin-Opener-Policy", "finestre di altri siti tenute a parte", false),
        ("Cross-Origin-Embedder-Policy", "solo risorse che lo consentono", false),
        ("Cross-Origin-Resource-Policy", "chi può caricarla", false),
    ];
    let mut rows = Vec::new();
    for (name, meaning, expected) in wanted {
        let value = find(name);
        // A frame policy can also come from the CSP.
        let covered = name == "X-Frame-Options" && find("Content-Security-Policy").is_some_and(|csp| csp.contains("frame-ancestors"));
        let ok = match (&value, expected) {
            (Some(_), _) => Some(true),
            (None, true) if !covered => Some(false),
            _ => None,
        };
        rows.push(
            div()
                .py(px(3.))
                .flex()
                .flex_col()
                .gap(px(1.))
                .border_b_1()
                .border_color(style::veil(0.04))
                .child(fact(ok, name, if value.is_some() { "presente" } else if covered { "dalla CSP" } else { "assente" }))
                .child(
                    div()
                        .pl(px(20.))
                        .text_size(px(10.5))
                        .text_color(style::faint_text())
                        .overflow_hidden()
                        .whitespace_nowrap()
                        .text_ellipsis()
                        .font_family(if value.is_some() { MONO } else { ".SystemUIFont" })
                        .child(SharedString::from(value.map(|value| value.chars().take(300).collect::<String>()).unwrap_or_else(|| meaning.to_string()))),
                )
                .into_any_element(),
        );
    }
    rows
}

fn date(seconds: Option<f64>) -> String {
    match seconds {
        Some(seconds) => {
            let at = crate::clock::at(seconds.max(0.) as u64);
            format!("{} {}", sail_core::day::Date::new(at.year, at.month, at.day).short(), at.year)
        }
        None => "—".into(),
    }
}

impl Browser {
    pub(super) fn load_security(&mut self, cx: &mut Context<Self>) {
        let native = self.devtools.as_ref().and_then(|tools| self.tab(tools.tab)).and_then(|tab| tab.web.as_ref()).map(|web| web.security());
        if let Some(tools) = &mut self.devtools {
            tools.security.native = native;
        }
        let Some(pending) = self.page_call("__sailSecurity()".into()) else { return };
        cx.spawn(async move |this, cx| {
            let Ok(Ok(text)) = pending.await else { return };
            let page = serde_json::from_str::<Value>(&text).ok();
            let _ = this.update(cx, |this, cx| {
                if let Some(tools) = &mut this.devtools {
                    tools.security.page = page;
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn render_security(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let tools = self.devtools.as_ref().expect("open");
        let url = self.tab(tools.tab).map(|tab| tab.url.clone()).unwrap_or_default();
        let https = url.starts_with("https://");
        let site = site_of(&url).unwrap_or_default();
        let native = tools.security.native.clone().unwrap_or_default();
        let page = tools.security.page.clone().unwrap_or(Value::Null);
        let list = |key: &str| page.get(key).and_then(Value::as_array).cloned().unwrap_or_default();
        let mixed = list("mixed");

        let not_trusted = format!("{} non si fida del certificato di questo sito.", platform::system::SYSTEM_NAME);
        let (icon, color, title, line): (&str, Hsla, &str, SharedString) = if !https {
            ("icons/shield.svg", style::danger(), "Connessione non sicura", "La pagina arriva in chiaro (http): chi sta in mezzo può leggerla e cambiarla.".into())
        } else if !native.trusted && !native.chain.is_empty() {
            ("icons/shield.svg", style::danger(), "Certificato non valido", not_trusted.into())
        } else if !native.only_secure || !mixed.is_empty() {
            ("icons/shield.svg", amber(), "Sicura, con contenuti in chiaro", "La pagina è su https, ma qualcosa che carica arriva su http.".into())
        } else {
            ("icons/shield-check.svg", green(), "Connessione sicura", "Tutto arriva cifrato (https) da un sito con un certificato valido.".into())
        };
        let hero = div()
            .p(px(14.))
            .flex()
            .items_center()
            .gap(px(12.))
            .rounded(px(12.))
            .bg(color.opacity(0.12))
            .border_1()
            .border_color(color.opacity(0.30))
            .child(div().size(px(38.)).flex_none().flex().items_center().justify_center().rounded_full().bg(color.opacity(0.2)).child(sized_icon(icon, color, 20.)))
            .child(
                div()
                    .flex_1()
                    .flex()
                    .flex_col()
                    .gap(px(2.))
                    .child(div().text_size(px(14.)).font_weight(gpui::FontWeight::SEMIBOLD).child(title))
                    .child(div().text_size(px(11.5)).text_color(style::muted()).child(line))
                    .child(div().text_size(px(11.)).font_family(MONO).text_color(style::faint_text()).child(SharedString::from(site.clone()))),
            )
            .into_any_element();

        let mut cards = vec![hero];

        // The certificate and who vouches for it.
        if !native.chain.is_empty() {
            let now = crate::services::now_seconds() as f64;
            let rows = native.chain.iter().enumerate().map(|(index, certificate)| {
                let days = certificate.valid_until.map(|until| ((until - now) / 86_400.).floor() as i64);
                let role = match index {
                    0 => "Sito",
                    index if index + 1 == native.chain.len() => "Radice",
                    _ => "Intermedio",
                };
                div()
                    .pl(px(index as f32 * 14.))
                    .py(px(4.))
                    .flex()
                    .flex_col()
                    .gap(px(1.))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(8.))
                            .text_size(px(12.))
                            .child(div().text_size(px(10.)).text_color(style::faint_text()).w(px(62.)).flex_none().child(role))
                            .child(div().flex_1().min_w_0().overflow_hidden().whitespace_nowrap().text_ellipsis().child(SharedString::from(certificate.subject.clone()))),
                    )
                    .child(
                        div()
                            .pl(px(70.))
                            .text_size(px(10.5))
                            .text_color(match days {
                                Some(days) if days < 0 => style::danger(),
                                Some(days) if days < 21 => amber(),
                                _ => style::faint_text(),
                            })
                            .child(SharedString::from(format!(
                                "valido dal {} al {}{}",
                                date(certificate.valid_from),
                                date(certificate.valid_until),
                                days.map(|days| if days < 0 { " · scaduto".to_string() } else { format!(" · ancora {days} giorni") }).unwrap_or_default()
                            ))),
                    )
                    .into_any_element()
            });
            cards.push(card(
                "Certificato",
                vec![
                    fact(Some(native.trusted), format!("{} si fida della catena", platform::system::SYSTEM_NAME), if native.trusted { "sì" } else { "no" }),
                    div().mt(px(6.)).flex().flex_col().children(rows).into_any_element(),
                ],
            ));
        }

        // What the server says of the page's safety, in its answer's headers.
        let document = tools
            .requests
            .iter()
            .rev()
            .find(|request| request.kind == super::Kind::Document && !request.response_headers.is_empty() && same_page(&request.url, &url));
        cards.push(card("Intestazioni di sicurezza", security_headers(document.map(|request| request.response_headers.as_slice()), https)));

        // Plain http inside the page.
        cards.push(card(
            "Contenuti",
            vec![
                fact(Some(https), "La pagina è su https", if https { "sì" } else { "no" }),
                fact(Some(native.only_secure), "Tutto il resto arriva su https", if native.only_secure { "sì" } else { "no" }),
                fact(Some(mixed.is_empty()), "Risorse in chiaro (contenuti misti)", mixed.len().to_string()),
                fact(
                    Some(page.get("insecureForms").and_then(Value::as_u64).unwrap_or(0) == 0),
                    "Moduli che inviano in chiaro",
                    page.get("insecureForms").and_then(Value::as_u64).unwrap_or(0).to_string(),
                ),
                fact(Some(!page.get("passwordOnHttp").and_then(Value::as_bool).unwrap_or(false)), "Password chieste su una pagina in chiaro", if page.get("passwordOnHttp").and_then(Value::as_bool).unwrap_or(false) { "sì" } else { "no" }),
                div()
                    .flex()
                    .flex_col()
                    .children(mixed.iter().take(10).filter_map(Value::as_str).map(|url| {
                        div().pl(px(20.)).font_family(MONO).text_size(px(10.5)).text_color(amber()).overflow_hidden().whitespace_nowrap().text_ellipsis().child(SharedString::from(url.to_string()))
                    }))
                    .into_any_element(),
            ],
        ));

        // Who else the page talks to.
        let mut others: BTreeMap<String, (usize, usize)> = BTreeMap::new();
        for request in &tools.requests {
            if request.host.is_empty() || site_of(&request.url).as_deref() == Some(site.as_str()) {
                continue;
            }
            let entry = others.entry(request.host.clone()).or_default();
            if request.blocked {
                entry.1 += 1;
            } else {
                entry.0 += 1;
            }
        }
        let mut others: Vec<(String, (usize, usize))> = others.into_iter().collect();
        others.sort_by_key(|(_, (loaded, stopped))| std::cmp::Reverse(loaded + stopped));
        let blocked: usize = tools.requests.iter().filter(|request| request.blocked).count();
        let third = others.len();
        cards.push(card(
            "Altri siti",
            vec![
                fact(None, "Siti di terze parti contattati", third.to_string()),
                fact(Some(true), "Richieste fermate dall'adblock", blocked.to_string()),
                div()
                    .mt(px(4.))
                    .flex()
                    .flex_col()
                    .gap(px(2.))
                    .children(others.into_iter().take(14).map(|(host, (loaded, stopped))| {
                        div()
                            .flex()
                            .items_center()
                            .gap(px(8.))
                            .text_size(px(11.5))
                            .child(div().flex_1().min_w_0().overflow_hidden().whitespace_nowrap().text_ellipsis().font_family(MONO).child(SharedString::from(host)))
                            .when(loaded > 0, |row| row.child(div().text_color(style::muted()).child(SharedString::from(loaded.to_string()))))
                            .when(stopped > 0, |row| row.child(div().text_color(style::danger()).child(SharedString::from(format!("{stopped} bloccate")))))
                            .into_any_element()
                    }))
                    .into_any_element(),
                div()
                    .text_size(px(10.5))
                    .text_color(style::faint_text())
                    .child(if third == 0 { "Ricarica la pagina con gli strumenti aperti per vedere tutte le richieste." } else { "Dalle richieste viste nella Rete." })
                    .into_any_element(),
            ],
        ));

        // What the site may do on this Mac.
        let sites = &cx.global::<crate::sites::SiteStore>().0;
        let answer = |permission| match sites.permission(&site, permission) {
            None => "chiede ogni volta",
            Some(true) => "consentita",
            Some(false) => "bloccata",
        };
        let blocks_ads = sites.blocks_ads(&site);
        cards.push(card(
            "Permessi del sito in Sail",
            vec![
                fact(None, "Fotocamera", answer(Permission::Camera)),
                fact(None, "Microfono", answer(Permission::Microphone)),
                fact(None, "Posizione", answer(Permission::Location)),
                fact(Some(blocks_ads), "Adblock", if blocks_ads { "acceso" } else { "spento" }),
            ],
        ));

        // What the page declares.
        let csp = page.get("csp").and_then(Value::as_str).unwrap_or_default().to_string();
        let referrer = page.get("referrer").and_then(Value::as_str).unwrap_or_default().to_string();
        cards.push(card(
            "Cosa dichiara la pagina",
            vec![
                fact(Some(!csp.is_empty()), "Content-Security-Policy nella pagina", if csp.is_empty() { "no (può stare negli header)".to_string() } else { "sì".to_string() }),
                fact(None, "Politica del referrer", if referrer.is_empty() { "quella del browser".to_string() } else { referrer }),
                fact(None, "Iframe di altri siti", list("iframes").len().to_string()),
                fact(None, "Script di altri siti", list("externalScripts").len().to_string()),
            ],
        ));

        div()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .child(toolbar(
                vec![chip("security-refresh", "Aggiorna", false).on_click(cx.listener(|this, _, _, cx| this.load_security(cx))).into_any_element()],
                "La connessione e chi c'è dietro la pagina".into(),
            ))
            .child(div().id("security-cards").flex_1().min_h_0().overflow_y_scroll().p(px(10.)).flex().flex_col().gap(px(10.)).children(cards))
            .into_any_element()
    }
}
