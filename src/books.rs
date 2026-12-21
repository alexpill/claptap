//! Reading positions in text mode: `<data>/books.json`, one entry per text, keyed by a hash of
//! its words so a moved or renamed file keeps its place and an edited one starts over.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::history::Record;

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

/// Where to start `source`: its saved position, else one saved before titles and front matter
/// were left out of the typed text, moved to the same word.
pub fn resume(books: &Books, source: &crate::text::Source) -> usize {
    let words = source.words.len();
    match &source.legacy {
        Some(legacy) if !books.contains_key(&source.key) => books.get(&legacy.key).map_or(0, |e| {
            if e.position >= e.words {
                0
            } else {
                legacy.position(e.position).min(words).rem_euclid(words.max(1))
            }
        }),
        _ => position(books, &source.key, words),
    }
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

/// Sessions of one chapter, from the history.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ChapterStats {
    pub sessions: usize,
    /// Averages weighted by session length.
    pub wpm: f64,
    pub accuracy: f64,
    pub seconds: f64,
}

/// Stats per chapter of book `name` (text mode records), for `chapters` chapters.
pub fn chapter_stats(records: &[Record], name: &str, chapters: usize) -> Vec<ChapterStats> {
    let mut out = vec![ChapterStats::default(); chapters];
    for r in records.iter().filter(|r| r.mode == "text" && r.language == name) {
        let Some(s) = r.chapter.and_then(|c| out.get_mut(c)) else {
            continue;
        };
        let total = s.seconds + r.duration;
        if total > 0.0 {
            s.wpm = (s.wpm * s.seconds + r.wpm * r.duration) / total;
            s.accuracy = (s.accuracy * s.seconds + r.accuracy * r.duration) / total;
        }
        s.sessions += 1;
        s.seconds = total;
    }
    out
}

/// This book's typing speed over its sessions in the history: (wpm weighted by time, seconds).
pub fn history_speed(records: &[Record], name: &str) -> Option<(f64, f64)> {
    let (wpm_secs, secs) = records
        .iter()
        .filter(|r| r.mode == "text" && r.language == name && r.duration > 0.0)
        .fold((0.0, 0.0), |(w, s), r| (w + r.wpm * r.duration, s + r.duration));
    (secs > 0.0).then(|| (wpm_secs / secs, secs))
}

/// Sessions shorter than this don't tell a speed yet.
const MIN_SESSION_SECS: f64 = 10.0;

/// The speed to estimate the time left with: the history and the running session (wpm,
/// seconds) weighted by time; the session alone once long enough, if there is no history.
pub fn speed(history: Option<(f64, f64)>, session: (f64, f64)) -> Option<f64> {
    let session = (session.1 >= MIN_SESSION_SECS && session.0 > 0.0).then_some(session);
    let total = [history, session]
        .into_iter()
        .flatten()
        .fold((0.0, 0.0), |(w, s), (wpm, secs)| (w + wpm * secs, s + secs));
    (total.1 > 0.0 && total.0 > 0.0).then(|| total.0 / total.1)
}

/// Seconds to type `words` at `wpm` (5 characters a word, spaces included).
pub fn time_left(words: &[String], wpm: f64) -> f64 {
    let chars: usize = words.iter().map(|w| w.chars().count() + 1).sum();
    chars as f64 / 5.0 / wpm * 60.0
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Status {
    Done,
    /// Percent of the chapter typed.
    Current(usize),
    NotStarted,
}

/// Where a chapter of words `range` stands when the reading position is `position`.
pub fn status(range: std::ops::Range<usize>, position: usize) -> Status {
    if position >= range.end {
        Status::Done
    } else if position >= range.start {
        Status::Current((position - range.start) * 100 / range.len().max(1))
    } else {
        Status::NotStarted
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::typing::Confidence;

    #[test]
    fn speed_and_time_left() {
        let records = [
            record("book", Some(0), 40.0, 100.0),
            record("book", Some(1), 60.0, 300.0),
        ];
        assert_eq!(history_speed(&records, "book"), Some((55.0, 400.0)));
        assert_eq!(history_speed(&records, "other"), None);
        // A short session doesn't count yet; a long one weighs by its time.
        assert_eq!(speed(None, (80.0, 5.0)), None);
        assert_eq!(speed(Some((55.0, 400.0)), (80.0, 5.0)), Some(55.0));
        assert_eq!(speed(Some((50.0, 100.0)), (80.0, 100.0)), Some(65.0));
        assert_eq!(speed(None, (80.0, 20.0)), Some(80.0));
        // 4 words of 4 letters and their spaces: 20 characters, 4 words at 60 wpm.
        let words: Vec<String> = ["abcd"; 4].map(String::from).to_vec();
        assert_eq!(time_left(&words, 60.0), 4.0);
    }

    fn record(language: &str, chapter: Option<usize>, wpm: f64, duration: f64) -> Record {
        Record {
            timestamp: 0,
            mode: "text".into(),
            mode_value: 0,
            language: language.into(),
            wpm,
            raw: wpm,
            accuracy: 90.0,
            consistency: 0.0,
            correct_chars: 0,
            incorrect_chars: 0,
            duration,
            punctuation: false,
            numbers: false,
            chapter,
            quote: None,
            block_errors: false,
            lazy: false,
            confidence: Confidence::Off,
            blind: false,
            min_wpm: 0,
            min_acc: 0,
            failed: false,
            repeat: false,
            ghost: None,
        }
    }

    #[test]
    fn stats_by_chapter() {
        let records = [
            record("book", Some(1), 60.0, 10.0),
            record("book", Some(1), 90.0, 20.0),
            record("book", None, 10.0, 10.0),
            record("other", Some(1), 10.0, 10.0),
            record("book", Some(9), 10.0, 10.0),
        ];
        let stats = chapter_stats(&records, "book", 3);
        assert_eq!(stats[0], ChapterStats::default());
        assert_eq!(
            (stats[1].sessions, stats[1].wpm, stats[1].seconds),
            (2, 80.0, 30.0)
        );
        assert_eq!(stats[1].accuracy, 90.0);
    }

    #[test]
    fn chapter_status() {
        assert_eq!(status(10..20, 20), Status::Done);
        assert_eq!(status(10..20, 15), Status::Current(50));
        assert_eq!(status(10..20, 10), Status::Current(0));
        assert_eq!(status(10..20, 3), Status::NotStarted);
    }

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
