use std::fs::{self, OpenOptions};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::typing::Confidence;

/// One finished test, stored as a line of `<data>/history.jsonl`.
///
/// Stratagem rounds (`mode = "stratagem"`) reuse the fields: `wpm` = stratagems per minute,
/// `raw` = inputs per minute, `correct_chars` = stratagems completed, `incorrect_chars` = wrong
/// inputs, `language` is empty and `consistency` is 0. Zen runs (`mode = "zen"`) have
/// `mode_value` 0 and an empty `language`; text runs (`mode = "text"`) have `mode_value` 0 and
/// the file name (without extension) as `language`. Quote runs (`mode = "quote"`) have the
/// length filter as `mode_value` (0 all, 1 short, 2 medium, 3 long), the quote language as
/// `language` and the quote's key in `quote`.
// shortcut: append-only JSONL read fully into memory; move to SQLite if history gets past ~100k runs.
#[derive(Serialize, Deserialize, Debug)]
pub struct Record {
    pub timestamp: u64,
    pub mode: String,
    pub mode_value: u64,
    pub language: String,
    pub wpm: f64,
    pub raw: f64,
    pub accuracy: f64,
    pub consistency: f64,
    pub correct_chars: usize,
    pub incorrect_chars: usize,
    pub duration: f64,
    /// Typing tests with punctuation / numbers on; left out of the line when off.
    #[serde(default, skip_serializing_if = "is_false")]
    pub punctuation: bool,
    #[serde(default, skip_serializing_if = "is_false")]
    pub numbers: bool,
    /// Text mode: the chapter (index from 0) the session started in, for books with chapters.
    // shortcut: a session running over several chapters counts for the first; split records by
    // chapter if per-chapter stats need to be exact.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub chapter: Option<usize>,
    /// Quote mode: the quote's key (hash of its words), to find earlier runs on the same quote.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub quote: Option<String>,
    /// Run with `errors = "block"`: wrong keys didn't move the caret. Left out when off.
    #[serde(default, skip_serializing_if = "is_false")]
    pub block_errors: bool,
    /// Run with `lazy = true`: accented letters accepted their base letter. Left out when off.
    #[serde(default, skip_serializing_if = "is_false")]
    pub lazy: bool,
    /// Run with `confidence = "on" | "max"`. Left out when off.
    #[serde(default, skip_serializing_if = "is_off")]
    pub confidence: Confidence,
    /// Run with `blind = true`: errors hidden while typing. Left out when off.
    #[serde(default, skip_serializing_if = "is_false")]
    pub blind: bool,
    /// Run with a minimum wpm to pass (`min_wpm`), 0 = off. Left out when off.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub min_wpm: u64,
    /// Run with a minimum accuracy to pass (`min_acc`), 0 = off. Left out when off.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub min_acc: u64,
    /// Failed a `min_wpm` or `min_acc` minimum: never a personal best. Left out when false.
    #[serde(default, skip_serializing_if = "is_false")]
    pub failed: bool,
    /// Time / words run typed again from the results screen (`r`): same words, so no personal best.
    #[serde(default, skip_serializing_if = "is_false")]
    pub repeat: bool,
    /// Quote mode: the run as a ghost to race later, see `Test::ghost`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ghost: Option<Vec<u32>>,
}

fn is_false(b: &bool) -> bool {
    !b
}

fn is_zero(n: &u64) -> bool {
    *n == 0
}

fn is_off(c: &Confidence) -> bool {
    *c == Confidence::Off
}

pub fn path() -> Option<PathBuf> {
    crate::dirs().map(|d| d.data_dir().join("history.jsonl"))
}

pub fn append(path: &Path, record: &Record) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    let mut f = OpenOptions::new()
        .create(true)
        .read(true)
        .append(true)
        .open(path)?;
    // A run cut short mid-write leaves a line without its newline: don't glue this record onto it.
    let mut last = [0u8];
    if f.seek(SeekFrom::End(0))? > 0 {
        f.seek(SeekFrom::End(-1))?;
        f.read_exact(&mut last)?;
        if last[0] != b'\n' {
            writeln!(f)?;
        }
    }
    writeln!(f, "{}", serde_json::to_string(record)?)
}

/// All records, plus how many lines were skipped because they couldn't be parsed.
/// A missing history file is an empty history.
#[expect(dead_code, reason = "read by the stats dashboard (phase 3)")]
pub fn read_all() -> std::io::Result<(Vec<Record>, usize)> {
    read_from(&path().ok_or_else(|| std::io::Error::other("no home directory"))?)
}

pub fn read_from(path: &Path) -> std::io::Result<(Vec<Record>, usize)> {
    match fs::read_to_string(path) {
        Ok(text) => Ok(parse(&text)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok((Vec::new(), 0)),
        Err(e) => Err(e),
    }
}

fn parse(text: &str) -> (Vec<Record>, usize) {
    let mut skipped = 0;
    let records = text
        .lines()
        .filter(|l| !l.trim().is_empty())
        .filter_map(|l| serde_json::from_str(l).map_err(|_| skipped += 1).ok())
        .collect();
    (records, skipped)
}

#[cfg(test)]
mod tests {
    use super::*;

    const GOOD: &str = r#"{"timestamp":1,"mode":"time","mode_value":30,"language":"english","wpm":80.0,"raw":85.0,"accuracy":97.0,"consistency":70.0,"correct_chars":200,"incorrect_chars":5,"duration":30.0}"#;

    #[test]
    fn parse_skips_bad_lines() {
        let text = format!("{GOOD}\nnot json\n\n{{\"timestamp\":2}}\n{GOOD}\n{{\"timestamp\":3,\"mo");
        let (records, skipped) = parse(&text);
        assert_eq!((records.len(), skipped), (2, 3));
    }

    #[test]
    fn difficulty_fields_are_optional_in_history() {
        let old = parse(GOOD).0.remove(0);
        assert_eq!(old.confidence, Confidence::Off);
        assert!(!old.blind && old.min_wpm == 0 && old.min_acc == 0 && !old.failed);
        let line = serde_json::to_string(&old).unwrap();
        assert!(!line.contains("confidence") && !line.contains("failed"), "{line}");
        let new = parse(r#"{"timestamp":1,"mode":"time","mode_value":30,"language":"english","wpm":80.0,"raw":85.0,"accuracy":97.0,"consistency":70.0,"correct_chars":200,"incorrect_chars":5,"duration":30.0,"confidence":"max","blind":true,"min_wpm":40,"min_acc":95,"failed":true}"#).0.remove(0);
        assert_eq!(new.confidence, Confidence::Max);
        assert!(new.blind && new.min_wpm == 40 && new.min_acc == 95 && new.failed);
    }

    #[test]
    fn append_after_truncated_line() {
        let dir = std::env::temp_dir().join(format!("claptap-test-{}", std::process::id()));
        let path = dir.join("history.jsonl");
        assert_eq!(
            read_from(&path).unwrap().0.len(),
            0,
            "missing file is empty history"
        );
        fs::create_dir_all(&dir).unwrap();
        fs::write(&path, format!("{GOOD}\n{{\"timestamp\":3,\"mo")).unwrap();
        append(&path, &parse(GOOD).0.remove(0)).unwrap();
        let (records, skipped) = read_from(&path).unwrap();
        fs::remove_dir_all(&dir).unwrap();
        assert_eq!((records.len(), skipped), (2, 1));
    }
}
