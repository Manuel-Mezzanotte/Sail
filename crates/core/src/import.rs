//! What other browsers know, brought into Sail: Chrome's history and the
//! links of its bookmarks bar, and the tabs saved in Arc's sidebar.

use std::path::Path;

use rusqlite::{Connection, OpenFlags};
use serde_json::Value;

/// Chrome counts time in microseconds since 1601.
const CHROME_EPOCH_OFFSET: i64 = 11_644_473_600;

/// A page from Chrome's `History` database: address, title, visits, and
/// last visit in seconds since 1970. Read from a copy: Chrome locks its
/// own while it runs.
pub fn chrome_history(copy: &Path, limit: usize) -> rusqlite::Result<Vec<(String, String, i64, i64)>> {
    let connection = Connection::open_with_flags(copy, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    let mut statement = connection.prepare(
        "SELECT url, title, visit_count, last_visit_time FROM urls ORDER BY last_visit_time DESC LIMIT ?1",
    )?;
    let rows = statement.query_map([limit as i64], |row| {
        let time: i64 = row.get(3)?;
        Ok((row.get(0)?, row.get(1)?, row.get(2)?, time / 1_000_000 - CHROME_EPOCH_OFFSET))
    })?;
    rows.collect()
}

/// The links on Chrome's bookmarks bar, in order, from its `Bookmarks`
/// file: titles and addresses, without the folders.
pub fn chrome_bookmarks_bar(json: &str) -> Vec<(String, String)> {
    let Ok(value) = serde_json::from_str::<Value>(json) else { return Vec::new() };
    value["roots"]["bookmark_bar"]["children"]
        .as_array()
        .map(|children| {
            children
                .iter()
                .filter(|child| child["type"] == "url")
                .filter_map(|child| Some((child["name"].as_str()?.to_string(), child["url"].as_str()?.to_string())))
                .collect()
        })
        .unwrap_or_default()
}

/// Every tab Arc keeps in `StorableSidebar.json`: titles and addresses,
/// each address once.
pub fn arc_tabs(json: &str) -> Vec<(String, String)> {
    let Ok(value) = serde_json::from_str::<Value>(json) else { return Vec::new() };
    let mut tabs: Vec<(String, String)> = Vec::new();
    walk(&value, &mut tabs);
    tabs
}

fn walk(value: &Value, tabs: &mut Vec<(String, String)>) {
    match value {
        Value::Object(map) => {
            if let Some(url) = map.get("savedURL").and_then(Value::as_str)
                && (url.starts_with("https://") || url.starts_with("http://"))
                && !tabs.iter().any(|(_, known)| known == url)
            {
                let title = map.get("savedTitle").and_then(Value::as_str).unwrap_or_default();
                tabs.push((title.to_string(), url.to_string()));
            }
            map.values().for_each(|value| walk(value, tabs));
        }
        Value::Array(values) => values.iter().for_each(|value| walk(value, tabs)),
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_bookmarks_bar_gives_its_links() {
        let json = r#"{"roots":{"bookmark_bar":{"children":[
            {"type":"url","name":"Posta","url":"https://mail.google.com/"},
            {"type":"folder","name":"Lavoro","children":[]},
            {"type":"url","name":"YouTube","url":"https://youtube.com/"}]}}}"#;
        assert_eq!(
            chrome_bookmarks_bar(json),
            [("Posta".into(), "https://mail.google.com/".into()), ("YouTube".into(), "https://youtube.com/".into())]
        );
        assert!(chrome_bookmarks_bar("not json").is_empty());
    }

    #[test]
    fn arcs_tabs_come_once_each() {
        let json = r#"{"sidebar":{"containers":[{"items":[
            {"data":{"tab":{"savedURL":"https://a.it/","savedTitle":"A"}}},
            {"data":{"tab":{"savedURL":"https://a.it/","savedTitle":"A again"}}},
            {"data":{"tab":{"savedURL":"arc://settings","savedTitle":"S"}}},
            {"data":{"tab":{"savedURL":"https://b.it/","savedTitle":"B"}}}]}]}}"#;
        assert_eq!(arc_tabs(json), [("A".into(), "https://a.it/".into()), ("B".into(), "https://b.it/".into())]);
    }
}
