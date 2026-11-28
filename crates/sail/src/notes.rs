//! Notes in Markdown, each a file of the author's in the `notes` folder of
//! Sail's data; they are written in their panel (`browser/note_page.rs`).

use std::path::PathBuf;
use std::time::SystemTime;

use crate::paths;

/// A note of the folder.
#[derive(Clone, Debug)]
pub struct Note {
    pub path: PathBuf,
    pub title: String,
    /// The first words after the title.
    pub preview: String,
    pub modified: SystemTime,
}

pub fn folder() -> PathBuf {
    paths::data_subdir("notes")
}

/// The note's title: its first line, without the Markdown marks.
pub fn title_of(text: &str) -> String {
    let line = text.lines().map(str::trim).find(|line| !line.is_empty()).unwrap_or_default();
    let title = line.trim_start_matches('#').trim();
    if title.is_empty() { "Nota senza titolo".into() } else { title.chars().take(80).collect() }
}

fn preview_of(text: &str) -> String {
    text.lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .skip(1)
        .take(2)
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .take(120)
        .collect()
}

/// The notes, the last changed first.
pub fn list() -> Vec<Note> {
    let Ok(entries) = std::fs::read_dir(folder()) else { return Vec::new() };
    let mut notes: Vec<Note> = entries
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.extension().is_some_and(|extension| extension == "md"))
        .filter_map(|path| {
            let text = std::fs::read_to_string(&path).ok()?;
            // A note left empty, as a new one is before its first word.
            if text.trim().trim_start_matches('#').trim().is_empty() {
                return None;
            }
            let modified = std::fs::metadata(&path).and_then(|meta| meta.modified()).ok()?;
            Some(Note { title: title_of(&text), preview: preview_of(&text), modified, path })
        })
        .collect();
    notes.sort_by_key(|note| std::cmp::Reverse(note.modified));
    notes
}

/// A new empty note, named after now.
pub fn create() -> PathBuf {
    let now = crate::clock::now();
    let name = format!(
        "Nota {:04}-{:02}-{:02} {:02}.{:02}.{:02}.md",
        now.year, now.month, now.day, now.hour, now.minute, now.second
    );
    let path = folder().join(name);
    let _ = std::fs::write(&path, "# ");
    path
}

/// When a note was last changed, in words: «oggi 15:30», «ven 20 nov».
pub fn when(modified: SystemTime) -> String {
    let seconds = modified.duration_since(SystemTime::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or_default();
    let then = crate::clock::at(seconds);
    let now = crate::clock::now();
    let date = sail_core::day::Date::new(then.year, then.month, then.day);
    if then.day_key() == now.day_key() {
        format!("oggi {}", then.clock())
    } else {
        date.short()
    }
}
