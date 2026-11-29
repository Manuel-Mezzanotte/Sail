//! Sail's own pages, shown in place of a page: the same on every system.

fn escape(text: &str) -> String {
    text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
}

/// The page shown in place of a site the focus keeps away until `until`;
/// `keys` is how the system writes the Time panel's shortcut.
pub fn focus(site: &str, until: &str, keys: &str) -> String {
    format!(
        "<!doctype html><html lang=it><meta charset=utf-8><meta name=color-scheme content=dark>\
         <title>Concentrazione</title><style>\
         body{{margin:0;height:100vh;display:grid;place-items:center;background:radial-gradient(circle at 50% 35%,#1c2e55,#070b14 70%);\
         color:#dfe6f5;font:15px/1.6 -apple-system,'Segoe UI',sans-serif;text-align:center}}\
         h1{{font-weight:300;font-size:44px;letter-spacing:.32em;margin:0 0 8px;padding-left:.32em}}\
         p{{margin:4px 0;opacity:.75}}b{{font-weight:600;opacity:1}}</style>\
         <main><h1>FOCUS</h1><p><b>{site}</b> è in pausa fino alle <b>{until}</b>.</p>\
         <p>Per riaprirlo prima, termina la concentrazione nel pannello del tempo ({keys}).</p></main></html>",
        site = escape(site),
        until = escape(until),
        keys = escape(keys),
    )
}

/// `text` as it is, in a fixed-width font, instead of a page (the page's
/// source).
pub fn text(title: &str, text: &str) -> String {
    format!(
        "<!doctype html><meta charset=utf-8><meta name=color-scheme content=dark><title>{}</title>\
         <style>body{{margin:0;background:#0b1426;color:#d8deea}}pre{{margin:0;padding:20px;\
         font:12px/1.5 ui-monospace,Menlo,Consolas,monospace;white-space:pre-wrap;word-break:break-word}}</style>\
         <pre>{}</pre>",
        escape(title),
        escape(text)
    )
}

/// An article to read, in Sail's reading style. `base`, when the system
/// cannot give the page an address of its own, is where its pictures are.
pub fn article(title: &str, byline: &str, content: &str, base: Option<&str>) -> String {
    let base = base.map(|base| format!("<base href=\"{}\">", escape(base).replace('"', "&quot;"))).unwrap_or_default();
    format!(
        "<!doctype html><html lang=it><meta charset=utf-8><meta name=viewport content='width=device-width'>{base}\
         <meta name=color-scheme content='light dark'><title>{title}</title><style>\
         body{{margin:0;background:#f7f3ea;color:#222;font:20px/1.65 'New York',Georgia,serif}}\
         @media(prefers-color-scheme:dark){{body{{background:#14161c;color:#dcdfe6}}a{{color:#8fb4ff}}}}\
         main{{max-width:680px;margin:0 auto;padding:56px 28px 96px}}h1{{font:700 34px/1.2 -apple-system,'Segoe UI',sans-serif;margin:0 0 10px}}\
         .byline{{font:14px -apple-system,'Segoe UI',sans-serif;opacity:.6;margin-bottom:36px}}img,video,figure{{max-width:100%;height:auto}}\
         pre{{overflow:auto;font-size:14px}}</style><main><h1>{title}</h1><div class=byline>{byline}</div>{content}</main></html>",
        title = escape(title),
        byline = escape(byline),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pages_escape_what_they_show() {
        assert!(focus("<a>.it", "17:00", "⇧⌘U").contains("&lt;a&gt;.it"));
        assert!(text("t", "<b>").contains("<pre>&lt;b&gt;</pre>"));
        assert!(article("T", "B", "<p>x</p>", Some("https://a.it/x")).contains("<base href=\"https://a.it/x\">"));
        assert!(!article("T", "B", "<p>x</p>", None).contains("<base"));
    }
}
