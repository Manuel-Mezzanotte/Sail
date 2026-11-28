//! What Sail adds to an extension made for Chrome before WebKit loads it:
//! a script with the parts of Chrome's API that WebKit lacks
//! ([`SCRIPT`]), run first in each of the extension's pages and in its
//! background. The pages get a `<script>` at the top of their head; a
//! background service worker gets a small worker that loads the script,
//! then the extension's own.

use std::io;
use std::path::{Path, PathBuf};

use serde_json::Value;

/// The script, at the root of the extension's folder.
pub const SCRIPT_FILE: &str = "sail-compat.js";
/// The worker that starts the script, then the extension's own worker,
/// beside it.
pub const WORKER_FILE: &str = "sail-background.js";
/// The script itself.
pub const SCRIPT: &str = include_str!("extension_compat.js");

/// How deep in an extension's folder its pages are looked for.
const DEPTH: usize = 8;

/// A page with the script first in its head; `None` when it has it.
pub fn add_to_page(html: &str) -> Option<String> {
    if html.contains(SCRIPT_FILE) {
        return None;
    }
    let tag = format!("<script src=\"/{SCRIPT_FILE}\"></script>");
    // After `<head>`, or `<html>`, or the doctype: before it a page would
    // lose its standards mode.
    let at = ["<head", "<html", "<!doctype"].iter().find_map(|name| open_tag_end(html, name)).unwrap_or(0);
    Some(format!("{}{tag}{}", &html[..at], &html[at..]))
}

/// Where the first `<name …>` tag ends, its `>` included.
fn open_tag_end(html: &str, name: &str) -> Option<usize> {
    let lower = html.to_ascii_lowercase();
    let mut from = 0;
    while let Some(found) = lower[from..].find(name) {
        let start = from + found;
        let after = start + name.len();
        // `<head>` and `<head lang>`, never `<header>`.
        if lower[after..].starts_with(['>', ' ', '\t', '\n', '\r']) {
            return lower[after..].find('>').map(|end| after + end + 1);
        }
        from = after;
    }
    None
}

/// The manifest with the script added to its background, and the worker
/// to write if its background is a service worker: its path in the folder
/// and its text. `None` when there is nothing to change.
pub fn adapt_manifest(manifest: &Value) -> Option<(Value, Option<(String, String)>)> {
    let background = manifest.get("background")?;
    let mut manifest = manifest.clone();
    if let Some(worker) = background.get("service_worker").and_then(Value::as_str) {
        let worker = worker.trim_start_matches('/');
        let (folder, file) = worker.rsplit_once('/').map_or(("", worker), |(folder, file)| (folder, file));
        if file == WORKER_FILE {
            return None;
        }
        let module = background.get("type").and_then(Value::as_str) == Some("module");
        let quoted = |path: &str| serde_json::to_string(path).unwrap_or_default();
        let text = if module {
            format!("import {};\nimport {};\n", quoted(&format!("/{SCRIPT_FILE}")), quoted(&format!("./{file}")))
        } else {
            format!("importScripts({}, {});\n", quoted(&format!("/{SCRIPT_FILE}")), quoted(file))
        };
        let path = if folder.is_empty() { WORKER_FILE.to_string() } else { format!("{folder}/{WORKER_FILE}") };
        manifest["background"]["service_worker"] = Value::String(path.clone());
        return Some((manifest, Some((path, text))));
    }
    if let Some(scripts) = background.get("scripts").and_then(Value::as_array) {
        if scripts.iter().any(|script| script.as_str().is_some_and(|script| script.trim_start_matches('/') == SCRIPT_FILE)) {
            return None;
        }
        let mut scripts = scripts.clone();
        scripts.insert(0, Value::String(SCRIPT_FILE.into()));
        manifest["background"]["scripts"] = Value::Array(scripts);
        return Some((manifest, None));
    }
    None
}

/// Readies an extension's folder: the script written (again, if Sail
/// brought a new one), its pages and its background made to run it.
/// What already has it is left as it is.
pub fn prepare(dir: &Path) -> io::Result<()> {
    write_if_changed(&dir.join(SCRIPT_FILE), SCRIPT)?;
    for page in pages(dir) {
        let Ok(html) = std::fs::read_to_string(&page) else { continue };
        if let Some(html) = add_to_page(&html) {
            std::fs::write(&page, html)?;
        }
    }
    let manifest_path = dir.join("manifest.json");
    let manifest: Value = serde_json::from_slice(&std::fs::read(&manifest_path)?).map_err(io::Error::other)?;
    if let Some((manifest, worker)) = adapt_manifest(&manifest) {
        if let Some((path, text)) = worker {
            write_if_changed(&dir.join(path), &text)?;
        }
        let text = serde_json::to_string_pretty(&manifest).map_err(io::Error::other)?;
        std::fs::write(&manifest_path, text)?;
    }
    Ok(())
}

fn write_if_changed(path: &Path, text: &str) -> io::Result<()> {
    if std::fs::read_to_string(path).is_ok_and(|old| old == text) {
        return Ok(());
    }
    std::fs::write(path, text)
}

/// The extension's HTML pages, outside hidden folders and `_metadata`.
fn pages(dir: &Path) -> Vec<PathBuf> {
    let mut found = Vec::new();
    let mut folders = vec![(dir.to_path_buf(), 0)];
    while let Some((folder, depth)) = folders.pop() {
        let Ok(entries) = std::fs::read_dir(&folder) else { continue };
        for entry in entries.filter_map(Result::ok) {
            let path = entry.path();
            let name = entry.file_name().to_string_lossy().to_string();
            if name.starts_with('.') || name == "_metadata" || name == "node_modules" {
                continue;
            }
            if path.is_dir() {
                if depth < DEPTH {
                    folders.push((path, depth + 1));
                }
            } else if path.extension().is_some_and(|extension| extension.eq_ignore_ascii_case("html") || extension.eq_ignore_ascii_case("htm")) {
                found.push(path);
            }
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn the_script_goes_first_in_the_head() {
        let page = "<!DOCTYPE html>\n<html>\n<header></header><HEAD lang=\"it\">\n<title>x</title>";
        let done = add_to_page(page).unwrap();
        assert!(done.starts_with("<!DOCTYPE html>\n<html>\n<header></header><HEAD lang=\"it\"><script src=\"/sail-compat.js\"></script>\n<title>"));
        assert_eq!(add_to_page(&done), None);
        let bare = add_to_page("<!doctype html><p>ciao").unwrap();
        assert!(bare.starts_with("<!doctype html><script"));
        assert!(add_to_page("<p>ciao").unwrap().starts_with("<script"));
    }

    #[test]
    fn a_service_worker_starts_with_the_script() {
        let manifest = json!({ "background": { "service_worker": "js/background.js" } });
        let (adapted, worker) = adapt_manifest(&manifest).unwrap();
        assert_eq!(adapted["background"]["service_worker"], "js/sail-background.js");
        assert_eq!(worker, Some(("js/sail-background.js".into(), "importScripts(\"/sail-compat.js\", \"background.js\");\n".into())));
        assert_eq!(adapt_manifest(&adapted), None);
        let module = json!({ "background": { "service_worker": "/bg.js", "type": "module" } });
        let (_, worker) = adapt_manifest(&module).unwrap();
        assert_eq!(worker.unwrap().1, "import \"/sail-compat.js\";\nimport \"./bg.js\";\n");
        let scripts = json!({ "background": { "scripts": ["a.js"] } });
        let (adapted, worker) = adapt_manifest(&scripts).unwrap();
        assert_eq!(adapted["background"]["scripts"], json!(["sail-compat.js", "a.js"]));
        assert_eq!(worker, None);
        assert_eq!(adapt_manifest(&adapted), None);
        assert_eq!(adapt_manifest(&json!({ "name": "x" })), None);
    }

    #[test]
    fn a_folder_is_readied_once() {
        let dir = std::env::temp_dir().join(format!("sail-compat-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("pages")).unwrap();
        std::fs::write(dir.join("manifest.json"), r#"{"name":"x","background":{"service_worker":"bg.js"}}"#).unwrap();
        std::fs::write(dir.join("pages/options.html"), "<html><head></head></html>").unwrap();
        prepare(&dir).unwrap();
        prepare(&dir).unwrap();
        assert_eq!(std::fs::read_to_string(dir.join(SCRIPT_FILE)).unwrap(), SCRIPT);
        assert_eq!(
            std::fs::read_to_string(dir.join("pages/options.html")).unwrap(),
            "<html><head><script src=\"/sail-compat.js\"></script></head></html>"
        );
        assert!(std::fs::read_to_string(dir.join("manifest.json")).unwrap().contains("\"service_worker\": \"sail-background.js\""));
        assert!(dir.join(WORKER_FILE).is_file());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
