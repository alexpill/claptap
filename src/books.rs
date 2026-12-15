//! Reading positions in text mode: `<data>/books.json`, one entry per text, keyed by a hash of
//! its words so a moved or renamed file keeps its place and an edited one starts over.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Entry {
    /// File name when last read, to tell entries apart by hand.
    pub name: String,
    /// Words already typed: the next session starts at this index.
    pub position: usize,
    /// Words in the text.
    pub words: usize,
}

pub type Books = BTreeMap<String, Entry>;

pub fn path() -> Option<PathBuf> {
    crate::dirs().map(|d| d.data_dir().join("books.json"))
}

/// All entries; a missing or unreadable file is no progress (never an error at startup).
pub fn read(path: &Path) -> Books {
    std::fs::read_to_string(path)
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or_default()
}

/// Where to start a text: its saved position, or 0 when there is none or the text was finished.
pub fn position(books: &Books, key: &str, words: usize) -> usize {
    books
        .get(key)
        .map_or(0, |e| e.position)
        .min(words)
        .rem_euclid(words.max(1))
}

/// Sets one entry and writes the file (through a temp file, so a crash never truncates it).
pub fn save(path: &Path, key: &str, entry: Entry) -> std::io::Result<()> {
    let mut books = read(path);
    books.insert(key.to_string(), entry);
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let tmp = path.with_extension("json.tmp");
    std::fs::write(&tmp, serde_json::to_string_pretty(&books)?)?;
    std::fs::rename(tmp, path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn save_and_resume() {
        let dir = std::env::temp_dir().join(format!("claptap-books-{}", std::process::id()));
        let path = dir.join("books.json");
        assert!(read(&path).is_empty(), "missing file");
        let entry = |position| Entry {
            name: "book".into(),
            position,
            words: 100,
        };
        save(&path, "a", entry(40)).unwrap();
        save(&path, "b", entry(7)).unwrap();
        save(&path, "a", entry(42)).unwrap();
        let books = read(&path);
        assert_eq!(books.len(), 2);
        assert_eq!(position(&books, "a", 100), 42);
        assert_eq!(position(&books, "b", 100), 7);
        assert_eq!(position(&books, "c", 100), 0, "unknown text");
        assert_eq!(position(&books, "a", 30), 0, "past the end: done, start over");
        std::fs::write(&path, "not json").unwrap();
        assert!(read(&path).is_empty(), "a broken file is no progress");
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
