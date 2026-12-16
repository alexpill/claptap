//! What the last session used, so the next one starts the same: `<data>/state.json`.
//!
//! Read at startup between the config file and the command-line flags (config < state < flags),
//! written on quit. Every field is optional: a missing, old or unreadable file changes nothing.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::app::Mode;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct State {
    /// Never `text`: a text needs its file, which `--text` gives.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mode: Option<Mode>,
    /// Seconds, word count or quote length index, as in `App::length`; only read with `mode`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub length: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub lang: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub punctuation: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub numbers: Option<bool>,
    /// Recent command palette entries, most recent first (labels; ones that no longer exist are
    /// skipped when the palette lists them).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub recent: Option<Vec<String>>,
}

impl State {
    /// This state with the fields `newer` has replaced (`None` keeps the old value).
    pub fn merged(self, newer: State) -> State {
        State {
            mode: newer.mode.or(self.mode),
            // A length belongs to its mode: never mix a new mode with an old length.
            length: if newer.mode.is_some() {
                newer.length
            } else {
                self.length
            },
            lang: newer.lang.or(self.lang),
            punctuation: newer.punctuation.or(self.punctuation),
            numbers: newer.numbers.or(self.numbers),
            recent: newer.recent.or(self.recent),
        }
    }
}

pub fn path() -> Option<PathBuf> {
    crate::dirs().map(|d| d.data_dir().join("state.json"))
}

/// The saved state; a missing or unreadable file is an empty one (never an error at startup).
pub fn read(path: &Path) -> State {
    std::fs::read_to_string(path)
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or_default()
}

/// Merges `state` into the saved one and writes it (through a temp file, so a crash never
/// truncates it).
pub fn save(path: &Path, state: State) -> std::io::Result<()> {
    let state = read(path).merged(state);
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let tmp = path.with_extension("json.tmp");
    std::fs::write(&tmp, serde_json::to_string_pretty(&state)?)?;
    std::fs::rename(tmp, path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn merge_keeps_length_with_its_mode() {
        let old = State {
            mode: Some(Mode::Words),
            length: Some(50),
            lang: Some("french".into()),
            punctuation: Some(true),
            numbers: None,
            recent: Some(vec!["restart".into()]),
        };
        // A text session: no mode, so the words mode and its length stay.
        let text = State {
            lang: Some("english".into()),
            ..State::default()
        };
        let merged = old.clone().merged(text);
        assert_eq!((merged.mode, merged.length), (Some(Mode::Words), Some(50)));
        assert_eq!(merged.lang.as_deref(), Some("english"));
        assert_eq!(merged.punctuation, Some(true));
        assert_eq!(merged.recent, Some(vec!["restart".into()]));
        // Zen has no length: the old one goes with the old mode.
        let zen = State {
            mode: Some(Mode::Zen),
            ..State::default()
        };
        assert_eq!(old.merged(zen).length, None);
    }

    #[test]
    fn read_tolerates_missing_bad_and_partial_files() {
        let dir = std::env::temp_dir().join(format!("claptap-state-{}", std::process::id()));
        let path = dir.join("state.json");
        assert_eq!(read(&path), State::default());
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(&path, "not json").unwrap();
        assert_eq!(read(&path), State::default());
        std::fs::write(&path, r#"{"mode":"quote","unknown":1}"#).unwrap();
        assert_eq!(read(&path).mode, Some(Mode::Quote));
        // A mode that can't come back (text, or one from a newer version) drops the whole file:
        // starting from the config is fine.
        std::fs::write(&path, r#"{"mode":"text","lang":"french"}"#).unwrap();
        assert_eq!(read(&path), State::default());

        save(
            &path,
            State {
                lang: Some("german".into()),
                ..State::default()
            },
        )
        .unwrap();
        save(
            &path,
            State {
                numbers: Some(true),
                ..State::default()
            },
        )
        .unwrap();
        save(
            &path,
            State {
                recent: Some(vec!["theme…".into(), "quit".into()]),
                ..State::default()
            },
        )
        .unwrap();
        let saved = read(&path);
        assert_eq!(saved.lang.as_deref(), Some("german"));
        assert_eq!(saved.numbers, Some(true));
        assert_eq!(saved.recent, Some(vec!["theme…".into(), "quit".into()]));
        std::fs::remove_dir_all(dir).unwrap();
    }
}
