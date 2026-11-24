//! The pages visited, in SQLite, for the address bar's suggestions.

use std::path::Path;

use rusqlite::{Connection, OptionalExtension, params};

/// A page in the history.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Page {
    pub url: String,
    pub title: String,
    pub visits: u32,
    /// Seconds since 1970.
    pub last_visit: i64,
}

pub struct History {
    connection: Connection,
}

impl History {
    pub fn open(path: &Path) -> rusqlite::Result<Self> {
        Self::with(Connection::open(path)?)
    }

    pub fn in_memory() -> rusqlite::Result<Self> {
        Self::with(Connection::open_in_memory()?)
    }

    fn with(connection: Connection) -> rusqlite::Result<Self> {
        connection.execute_batch(
            "PRAGMA journal_mode = WAL;
             CREATE TABLE IF NOT EXISTS pages (
                 url TEXT PRIMARY KEY,
                 title TEXT NOT NULL DEFAULT '',
                 visits INTEGER NOT NULL DEFAULT 0,
                 last_visit INTEGER NOT NULL
             );
             CREATE INDEX IF NOT EXISTS pages_by_last_visit ON pages (last_visit DESC);",
        )?;
        Ok(Self { connection })
    }

    /// Pages brought from another browser: their visits and last visit,
    /// added to what Sail knows of them.
    pub fn import(&self, pages: &[(String, String, i64, i64)]) -> rusqlite::Result<usize> {
        let mut added = 0;
        let transaction = self.connection.unchecked_transaction()?;
        for (url, title, visits, last_visit) in pages {
            if !(url.starts_with("http://") || url.starts_with("https://")) {
                continue;
            }
            transaction.execute(
                "INSERT INTO pages (url, title, visits, last_visit) VALUES (?1, ?2, ?3, ?4)
                 ON CONFLICT (url) DO UPDATE SET
                     visits = visits + excluded.visits,
                     last_visit = max(last_visit, excluded.last_visit),
                     title = CASE WHEN title = '' THEN excluded.title ELSE title END",
                params![url, title, visits.max(&1), last_visit],
            )?;
            added += 1;
        }
        transaction.commit()?;
        Ok(added)
    }

    /// Counts a visit. Only web pages are kept.
    pub fn record(&self, url: &str, title: &str, now: i64) -> rusqlite::Result<()> {
        if !(url.starts_with("http://") || url.starts_with("https://")) {
            return Ok(());
        }
        self.connection.execute(
            "INSERT INTO pages (url, title, visits, last_visit) VALUES (?1, ?2, 1, ?3)
             ON CONFLICT (url) DO UPDATE SET
                 visits = visits + 1,
                 last_visit = excluded.last_visit,
                 title = CASE WHEN excluded.title = '' THEN title ELSE excluded.title END",
            params![url, title, now],
        )?;
        Ok(())
    }

    /// The page's title arrived after the visit was counted.
    pub fn set_title(&self, url: &str, title: &str) -> rusqlite::Result<()> {
        if title.is_empty() {
            return Ok(());
        }
        self.connection.execute(
            "UPDATE pages SET title = ?2 WHERE url = ?1",
            params![url, title],
        )?;
        Ok(())
    }

    pub fn get(&self, url: &str) -> rusqlite::Result<Option<Page>> {
        self.connection
            .query_row(
                "SELECT url, title, visits, last_visit FROM pages WHERE url = ?1",
                params![url],
                page,
            )
            .optional()
    }

    /// The pages matching every word typed, in the address or the title.
    /// Addresses that start with the first word come first, then the most
    /// visited, then the most recent.
    pub fn suggest(&self, text: &str, limit: usize) -> rusqlite::Result<Vec<Page>> {
        let words: Vec<String> = text
            .split_whitespace()
            .map(|word| word.to_lowercase())
            .take(6)
            .collect();
        let Some(first) = words.first() else {
            return Ok(Vec::new());
        };
        let mut sql = String::from(
            "SELECT url, title, visits, last_visit FROM pages WHERE 1",
        );
        let mut values: Vec<String> = Vec::new();
        for word in &words {
            values.push(format!("%{}%", escape_like(word)));
            let n = values.len();
            sql.push_str(&format!(
                " AND (lower(url) LIKE ?{n} ESCAPE '\\' OR lower(title) LIKE ?{n} ESCAPE '\\')"
            ));
        }
        values.push(format!("{}%", escape_like(first)));
        let prefix = values.len();
        sql.push_str(&format!(
            " ORDER BY (
                 lower(substr(url, instr(url, '://') + 3)) LIKE ?{prefix} ESCAPE '\\'
                 OR lower(substr(url, instr(url, '://') + 3)) LIKE 'www.' || ?{prefix} ESCAPE '\\'
             ) DESC, visits DESC, last_visit DESC LIMIT {limit}"
        ));
        let mut statement = self.connection.prepare(&sql)?;
        let rows = statement.query_map(rusqlite::params_from_iter(values.iter()), page)?;
        rows.collect()
    }

    /// Forgets every page.
    pub fn clear(&self) -> rusqlite::Result<()> {
        self.connection.execute("DELETE FROM pages", [])?;
        Ok(())
    }

    /// How many pages are remembered.
    pub fn count(&self) -> rusqlite::Result<u64> {
        self.connection
            .query_row("SELECT count(*) FROM pages", [], |row| row.get::<_, i64>(0))
            .map(|count| count.max(0) as u64)
    }

    /// The pages visited most, one per site, for the new tab's page.
    pub fn most_visited(&self, limit: usize) -> rusqlite::Result<Vec<Page>> {
        let mut statement = self.connection.prepare(
            "SELECT url, title, visits, last_visit FROM pages ORDER BY visits DESC, last_visit DESC LIMIT ?1",
        )?;
        let rows = statement.query_map(params![(limit * 8) as i64], page)?;
        let mut sites: Vec<String> = Vec::new();
        let mut pages = Vec::new();
        for page in rows {
            let page = page?;
            let site = url::Url::parse(&page.url)
                .ok()
                .and_then(|url| url.host_str().map(|host| host.trim_start_matches("www.").to_string()))
                .unwrap_or_default();
            if site.is_empty() || sites.contains(&site) {
                continue;
            }
            sites.push(site);
            pages.push(page);
            if pages.len() == limit {
                break;
            }
        }
        Ok(pages)
    }

    pub fn recent(&self, limit: usize) -> rusqlite::Result<Vec<Page>> {
        let mut statement = self.connection.prepare(
            "SELECT url, title, visits, last_visit FROM pages ORDER BY last_visit DESC LIMIT ?1",
        )?;
        let rows = statement.query_map(params![limit as i64], page)?;
        rows.collect()
    }
}

/// How long ago a visit was, as the history shows it: «adesso», «5 min fa»,
/// «3 ore fa», «ieri», «4 giorni fa». `now` and `then` are seconds since 1970.
pub fn ago(then: i64, now: i64) -> String {
    let seconds = (now - then).max(0);
    let minutes = seconds / 60;
    let hours = minutes / 60;
    let days = hours / 24;
    match (days, hours, minutes) {
        (0, 0, 0) => "adesso".to_string(),
        (0, 0, minutes) => format!("{minutes} min fa"),
        (0, 1, _) => "1 ora fa".to_string(),
        (0, hours, _) => format!("{hours} ore fa"),
        (1, _, _) => "ieri".to_string(),
        (days, _, _) => format!("{days} giorni fa"),
    }
}

fn page(row: &rusqlite::Row<'_>) -> rusqlite::Result<Page> {
    Ok(Page {
        url: row.get(0)?,
        title: row.get(1)?,
        visits: row.get(2)?,
        last_visit: row.get(3)?,
    })
}

fn escape_like(text: &str) -> String {
    text.replace('\\', "\\\\").replace('%', "\\%").replace('_', "\\_")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn history() -> History {
        History::in_memory().unwrap()
    }

    #[test]
    fn counts_visits_and_keeps_the_last_title() {
        let history = history();
        history.record("https://a.it/", "A", 10).unwrap();
        history.record("https://a.it/", "", 20).unwrap();
        let page = history.get("https://a.it/").unwrap().unwrap();
        assert_eq!(page.visits, 2);
        assert_eq!(page.title, "A");
        assert_eq!(page.last_visit, 20);
        history.set_title("https://a.it/", "A nuovo").unwrap();
        assert_eq!(history.get("https://a.it/").unwrap().unwrap().title, "A nuovo");
    }

    #[test]
    fn visits_read_as_how_long_ago() {
        let now = 1_000_000;
        assert_eq!(ago(now - 20, now), "adesso");
        assert_eq!(ago(now - 5 * 60, now), "5 min fa");
        assert_eq!(ago(now - 60 * 60, now), "1 ora fa");
        assert_eq!(ago(now - 3 * 60 * 60, now), "3 ore fa");
        assert_eq!(ago(now - 30 * 60 * 60, now), "ieri");
        assert_eq!(ago(now - 4 * 24 * 60 * 60, now), "4 giorni fa");
        assert_eq!(ago(now + 10, now), "adesso");
    }

    #[test]
    fn clearing_forgets_every_page() {
        let history = history();
        history.record("https://a.it/", "A", 1).unwrap();
        history.record("https://b.it/", "B", 2).unwrap();
        assert_eq!(history.count().unwrap(), 2);
        history.clear().unwrap();
        assert_eq!(history.count().unwrap(), 0);
        assert!(history.recent(10).unwrap().is_empty());
    }

    #[test]
    fn keeps_only_web_pages() {
        let history = history();
        history.record("about:blank", "", 1).unwrap();
        history.record("file:///tmp/x.html", "", 1).unwrap();
        assert!(history.recent(10).unwrap().is_empty());
    }

    #[test]
    fn suggests_by_address_start_then_visits() {
        let history = history();
        history.record("https://www.youtube.com/", "YouTube", 1).unwrap();
        history.record("https://example.com/you", "Something about you", 2).unwrap();
        for time in 3..6 {
            history.record("https://example.com/you", "Something about you", time).unwrap();
        }
        let found = history.suggest("you", 5).unwrap();
        assert_eq!(found[0].url, "https://www.youtube.com/");
        assert_eq!(found[1].url, "https://example.com/you");
    }

    #[test]
    fn every_word_must_match() {
        let history = history();
        history.record("https://news.it/meteo", "Meteo Trento", 1).unwrap();
        history.record("https://news.it/sport", "Sport Trento", 1).unwrap();
        let found = history.suggest("trento meteo", 5).unwrap();
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].url, "https://news.it/meteo");
    }

    #[test]
    fn wildcards_are_plain_text() {
        let history = history();
        history.record("https://a.it/100", "cento", 1).unwrap();
        assert!(history.suggest("%", 5).unwrap().is_empty());
        assert!(history.suggest("_", 5).unwrap().is_empty());
    }

    #[test]
    fn the_most_visited_come_one_per_site() {
        let history = History::in_memory().unwrap();
        for _ in 0..3 {
            history.record("https://www.youtube.com/watch?v=1", "Video", 10).unwrap();
        }
        history.record("https://youtube.com/", "YouTube", 11).unwrap();
        history.record("https://mail.google.com/", "Gmail", 12).unwrap();
        history.record("https://mail.google.com/", "Gmail", 13).unwrap();
        let top: Vec<String> = history.most_visited(5).unwrap().into_iter().map(|page| page.url).collect();
        assert_eq!(top, ["https://www.youtube.com/watch?v=1", "https://mail.google.com/"]);
    }

    #[test]
    fn pages_from_another_browser_join_the_history() {
        let history = History::in_memory().unwrap();
        history.record("https://a.it/", "A", 5).unwrap();
        let pages = vec![
            ("https://a.it/".to_string(), "A di Chrome".to_string(), 4, 9),
            ("https://b.it/".to_string(), "B".to_string(), 2, 7),
            ("chrome://settings/".to_string(), "".to_string(), 1, 1),
        ];
        assert_eq!(history.import(&pages).unwrap(), 2);
        let a = history.get("https://a.it/").unwrap().unwrap();
        assert_eq!((a.title.as_str(), a.visits, a.last_visit), ("A", 5, 9));
        assert_eq!(history.count().unwrap(), 2);
    }

    #[test]
    fn recent_comes_newest_first() {
        let history = history();
        history.record("https://a.it/", "", 1).unwrap();
        history.record("https://b.it/", "", 2).unwrap();
        let recent = history.recent(10).unwrap();
        assert_eq!(recent[0].url, "https://b.it/");
    }
}
