//! Settings screen model: which config keys it shows, their choices, and saving one key to
//! `config.toml` without losing the rest of the file (comments, order, user themes).

use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use toml_edit::{DocumentMut, Value};

use crate::app::Mode;
use crate::config::{self, Config};
use crate::display::Caret;
use crate::keyboard::{Guide, LAYOUTS};
use crate::theme::{self, Colors};
use crate::typing::{Confidence, Errors, Pace};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Field {
    Mode,
    Time,
    Words,
    Lang,
    Punctuation,
    Numbers,
    TextResume,
    Pace,
    Errors,
    Lazy,
    Confidence,
    Blind,
    MinWpm,
    MinAcc,
    Layout,
    Guide,
    VimMode,
    Theme,
    Colors,
    WordsDir,
    BooksDir,
    LineWidth,
    Lines,
    LineSpacing,
    LiveStats,
    Caret,
    BigDigits,
}

/// Display order, by group.
pub const GROUPS: &[(&str, &[Field])] = &[
    (
        "test",
        &[
            Field::Mode,
            Field::Time,
            Field::Words,
            Field::Lang,
            Field::Punctuation,
            Field::Numbers,
            Field::TextResume,
            Field::Pace,
            Field::Errors,
            Field::Lazy,
            Field::Confidence,
            Field::Blind,
            Field::MinWpm,
            Field::MinAcc,
        ],
    ),
    ("keyboard", &[Field::Layout, Field::Guide, Field::VimMode]),
    ("look", &[Field::Theme, Field::Colors]),
    (
        "display",
        &[
            Field::LineWidth,
            Field::Lines,
            Field::LineSpacing,
            Field::LiveStats,
            Field::Caret,
            Field::BigDigits,
        ],
    ),
    ("files", &[Field::WordsDir, Field::BooksDir]),
];

pub fn fields() -> impl Iterator<Item = Field> {
    GROUPS.iter().flat_map(|(_, f)| f.iter().copied())
}

const TIMES: &[u64] = &[15, 30, 60, 120];
const WORDS: &[u64] = &[10, 25, 50, 100];
const LINE_WIDTHS: &[u64] = &[40, 60, 80, 100, 120];
const LINES: &[u64] = &[1, 2, 3, 4, 5];
const PACES: &[u64] = &[40, 60, 80, 100, 120];
const LINE_SPACINGS: &[u64] = &[0, 1, 2];
const MIN_WPMS: &[u64] = &[0, 20, 30, 40, 50, 60, 80, 100];
const MIN_ACCS: &[u64] = &[0, 80, 90, 95, 100];

impl Field {
    /// The key in `config.toml`.
    pub fn key(self) -> &'static str {
        match self {
            Field::Mode => "mode",
            Field::Time => "time",
            Field::Words => "words",
            Field::Lang => "lang",
            Field::Punctuation => "punctuation",
            Field::Numbers => "numbers",
            Field::TextResume => "text_resume",
            Field::Pace => "pace",
            Field::Errors => "errors",
            Field::Lazy => "lazy",
            Field::Confidence => "confidence",
            Field::Blind => "blind",
            Field::MinWpm => "min_wpm",
            Field::MinAcc => "min_acc",
            Field::Layout => "layout",
            Field::Guide => "guide",
            Field::VimMode => "vim_mode",
            Field::Theme => "theme",
            Field::Colors => "colors",
            Field::WordsDir => "words_dir",
            Field::BooksDir => "books_dir",
            Field::LineWidth => "line_width",
            Field::Lines => "lines",
            Field::LineSpacing => "line_spacing",
            Field::LiveStats => "live_stats",
            Field::Caret => "caret",
            Field::BigDigits => "big_digits",
        }
    }

    pub fn about(self) -> &'static str {
        match self {
            Field::Mode => "Mode at startup",
            Field::Time => "Seconds for time and stratagem modes",
            Field::Words => "Number of words for words mode",
            Field::Lang => "Word list: built-in, or <name>.txt in the word lists folder",
            Field::Punctuation => {
                "Punctuation and capitals in the words (French: space before ; : ! ?, Spanish: ¿ ¡)"
            }
            Field::Numbers => "Numbers mixed into the words",
            Field::TextResume => {
                "--text starts where you stopped on the same text (0 in normal mode: from the start)"
            }
            Field::Pace => "A second caret to race: your personal best (pb) or a fixed wpm",
            Field::Errors => "A wrong key: allow types it, block waits for the right letter",
            Field::Lazy => "Accented letters accept their base letter (e for é, c for ç)",
            Field::Confidence => {
                "Backspace: off can go back to a wrong word, on stays in it, max disables it"
            }
            Field::Blind => "Errors hidden while typing, shown on the results screen",
            Field::MinWpm => "Fail the test under this wpm (off: no minimum), checked each second from 3 s",
            Field::MinAcc => {
                "Fail the test under this accuracy % (off: no minimum), checked each second from 3 s"
            }
            Field::Layout => "Layout of the on-screen keyboard",
            Field::Guide => "Guide under the words at startup (H cycles it while typing)",
            Field::VimMode => "hjkl work as arrows (stratagem codes, option bar, this screen)",
            Field::Theme => "Colors; [themes.<name>] in config.toml adds your own",
            Field::Colors => "auto: none with NO_COLOR, exact if COLORTERM=truecolor, else 256",
            Field::WordsDir => "Folder of your own word lists; enter to edit, empty for the default",
            Field::BooksDir => {
                "Where `claptap gutenberg` downloads books; enter to edit, empty for the default"
            }
            Field::LineWidth => "Widest line of words, in columns (the terminal's width still limits it)",
            Field::Lines => "Lines of words shown while typing",
            Field::LineSpacing => "Blank lines between lines of words",
            Field::LiveStats => "Live wpm and accuracy while typing (the time left or word count stays)",
            Field::Caret => "block, bar (the terminal's own cursor, in its color) or underline",
            Field::BigDigits => "Time left and wpm in big digits above the words, when they fit",
        }
    }

    /// Typed in rather than picked from a list.
    pub fn is_text(self) -> bool {
        matches!(self, Field::WordsDir | Field::BooksDir)
    }
}

fn on_off(b: bool) -> String {
    if b { "on" } else { "off" }.into()
}

/// Minimum wpm / accuracy as shown: `off` for 0, else the number.
fn threshold(n: u64) -> String {
    if n == 0 { "off".into() } else { n.to_string() }
}

/// The value as shown on the screen.
pub fn value(c: &Config, f: Field) -> String {
    match f {
        Field::Mode => c.mode.name().into(),
        Field::Time => c.time.to_string(),
        Field::Words => c.words.to_string(),
        Field::Lang => c.lang.clone(),
        Field::Punctuation => on_off(c.punctuation),
        Field::Numbers => on_off(c.numbers),
        Field::TextResume => on_off(c.text_resume),
        Field::Pace => c.pace.name(),
        Field::Errors => c.errors.name().into(),
        Field::Lazy => on_off(c.lazy),
        Field::Confidence => c.confidence.name().into(),
        Field::Blind => on_off(c.blind),
        Field::MinWpm => threshold(c.min_wpm),
        Field::MinAcc => threshold(c.min_acc),
        Field::Layout => c.layout.clone(),
        Field::Guide => c.guide.name().into(),
        Field::VimMode => on_off(c.vim_mode),
        Field::Theme => c.theme.clone(),
        Field::Colors => c.colors.name().into(),
        Field::BooksDir => match (&c.books_dir, c.books_dir()) {
            (Some(p), _) => p.display().to_string(),
            (None, Some(default)) => format!("default ({})", tilde(&default)),
            (None, None) => "default".into(),
        },
        Field::WordsDir => match (&c.words_dir, c.words_dir()) {
            (Some(p), _) => p.display().to_string(),
            (None, Some(default)) => format!("default ({})", tilde(&default)),
            (None, None) => "default".into(),
        },
        Field::LineWidth => c.line_width.to_string(),
        Field::Lines => c.lines.to_string(),
        Field::LineSpacing => c.line_spacing.to_string(),
        Field::LiveStats => on_off(c.live_stats),
        Field::Caret => c.caret.name().into(),
        Field::BigDigits => on_off(c.big_digits),
    }
}

/// Shortens the home dir to `~` for display.
pub fn tilde(p: &Path) -> String {
    let home = directories::BaseDirs::new().map(|b| b.home_dir().to_path_buf());
    match home.and_then(|h| p.strip_prefix(h).ok().map(Path::to_path_buf)) {
        Some(rest) => format!("~/{}", rest.display()),
        None => p.display().to_string(),
    }
}

/// Values a choice field cycles through; `langs` are the available word lists.
pub fn choices(c: &Config, f: Field, langs: &[String]) -> Vec<String> {
    let numbers = |list: &[u64], current: u64| {
        let mut v = list.to_vec();
        if !v.contains(&current) {
            v.push(current);
            v.sort();
        }
        v.iter().map(u64::to_string).collect()
    };
    let thresholds = |list: &[u64], current: u64| {
        let mut v = list.to_vec();
        if !v.contains(&current) {
            v.push(current);
            v.sort();
        }
        v.iter().map(|&n| threshold(n)).collect()
    };
    match f {
        Field::Mode => Mode::ALL.iter().map(|m| m.name().into()).collect(),
        Field::Time => numbers(TIMES, c.time),
        Field::Words => numbers(WORDS, c.words),
        Field::Lang => langs.to_vec(),
        Field::Layout => LAYOUTS.iter().map(|l| l.name.into()).collect(),
        Field::Pace => {
            let wpm = match c.pace {
                Pace::Wpm(n) => n,
                _ => PACES[0],
            };
            let mut v: Vec<String> = vec!["off".into(), "pb".into()];
            v.extend(numbers(PACES, wpm));
            v
        }
        Field::LineWidth => numbers(LINE_WIDTHS, c.line_width),
        Field::Lines => numbers(LINES, c.lines),
        Field::LineSpacing => numbers(LINE_SPACINGS, c.line_spacing),
        Field::Caret => Caret::ALL.iter().map(|c| c.name().into()).collect(),
        Field::Guide => Guide::ALL.iter().map(|g| g.name().into()).collect(),
        Field::Errors => Errors::ALL.iter().map(|e| e.name().into()).collect(),
        Field::Confidence => Confidence::ALL.iter().map(|c| c.name().into()).collect(),
        Field::MinWpm => thresholds(MIN_WPMS, c.min_wpm),
        Field::MinAcc => thresholds(MIN_ACCS, c.min_acc),
        Field::Punctuation
        | Field::Numbers
        | Field::TextResume
        | Field::Lazy
        | Field::Blind
        | Field::VimMode
        | Field::LiveStats
        | Field::BigDigits => {
            vec!["off".into(), "on".into()]
        }
        Field::Theme => theme::BUILT_IN
            .iter()
            .map(|t| t.to_string())
            .chain(
                c.themes
                    .keys()
                    .filter(|k| !theme::BUILT_IN.contains(&k.as_str()))
                    .cloned(),
            )
            .collect(),
        Field::Colors => Colors::ALL.iter().map(|c| c.name().into()).collect(),
        Field::WordsDir | Field::BooksDir => vec![],
    }
}

/// Moves a choice field `step` places (wrapping). Returns false for text fields or no choices.
pub fn cycle(c: &mut Config, f: Field, step: isize, langs: &[String]) -> bool {
    let list = choices(c, f, langs);
    if list.is_empty() {
        return false;
    }
    let current = value(c, f);
    let next = match list.iter().position(|v| *v == current) {
        Some(i) => (i as isize + step).rem_euclid(list.len() as isize) as usize,
        None => 0,
    };
    set(c, f, &list[next])
}

/// Sets a choice field to `v`, one of its `choices`. Returns false for text fields and
/// values that don't parse (nothing changes then).
pub fn set(c: &mut Config, f: Field, v: &str) -> bool {
    fn pick<T: Copy>(all: &[T], name: impl Fn(T) -> &'static str, v: &str) -> Option<T> {
        all.iter().copied().find(|x| name(*x) == v)
    }
    let on = match v {
        "on" => Some(true),
        "off" => Some(false),
        _ => None,
    };
    let done = match f {
        Field::Mode => pick(&Mode::ALL, Mode::name, v).map(|x| c.mode = x),
        Field::Time => v.parse().ok().map(|x| c.time = x),
        Field::Words => v.parse().ok().map(|x| c.words = x),
        Field::Lang => Some(v).map(|x| c.lang = x.to_string()),
        Field::Punctuation => on.map(|x| c.punctuation = x),
        Field::Numbers => on.map(|x| c.numbers = x),
        Field::TextResume => on.map(|x| c.text_resume = x),
        Field::Pace => Pace::parse(v).map(|x| c.pace = x),
        Field::Errors => pick(&Errors::ALL, Errors::name, v).map(|x| c.errors = x),
        Field::Lazy => on.map(|x| c.lazy = x),
        Field::Confidence => pick(&Confidence::ALL, Confidence::name, v).map(|x| c.confidence = x),
        Field::Blind => on.map(|x| c.blind = x),
        Field::MinWpm => parse_min(v).map(|x| c.min_wpm = x),
        Field::MinAcc => parse_min(v).map(|x| c.min_acc = x),
        Field::Layout => Some(v).map(|x| c.layout = x.to_string()),
        Field::Guide => pick(&Guide::ALL, Guide::name, v).map(|x| c.guide = x),
        Field::VimMode => on.map(|x| c.vim_mode = x),
        Field::Theme => Some(v).map(|x| c.theme = x.to_string()),
        Field::Colors => pick(&Colors::ALL, Colors::name, v).map(|x| c.colors = x),
        Field::WordsDir | Field::BooksDir => None,
        Field::LineWidth => v.parse().ok().map(|x| c.line_width = x),
        Field::Lines => v.parse().ok().map(|x| c.lines = x),
        Field::LineSpacing => v.parse().ok().map(|x| c.line_spacing = x),
        Field::LiveStats => on.map(|x| c.live_stats = x),
        Field::Caret => pick(&Caret::ALL, Caret::name, v).map(|x| c.caret = x),
        Field::BigDigits => on.map(|x| c.big_digits = x),
    };
    done.is_some()
}

/// `off` or a minimum wpm / accuracy (0).
fn parse_min(v: &str) -> Option<u64> {
    if v == "off" { Some(0) } else { v.parse().ok() }
}

/// The folder a text field holds, as set in the config (`None`: the default).
fn dir_mut(c: &mut Config, f: Field) -> Option<&mut Option<PathBuf>> {
    match f {
        Field::WordsDir => Some(&mut c.words_dir),
        Field::BooksDir => Some(&mut c.books_dir),
        _ => None,
    }
}

/// The text a text field starts with when editing it.
pub fn text_value(c: &Config, f: Field) -> String {
    let dir = match f {
        Field::WordsDir => &c.words_dir,
        Field::BooksDir => &c.books_dir,
        _ => return String::new(),
    };
    dir.as_ref().map(|p| p.display().to_string()).unwrap_or_default()
}

/// Sets a folder field from typed text; blank means the default folder.
pub fn set_text(c: &mut Config, f: Field, text: &str) {
    let text = text.trim();
    if let Some(dir) = dir_mut(c, f) {
        *dir = (!text.is_empty()).then(|| PathBuf::from(text));
    }
}

/// What to write for a field; `None` removes the key (back to the default).
fn toml_value(c: &Config, f: Field) -> Option<Value> {
    Some(match f {
        Field::Time => (c.time as i64).into(),
        Field::Words => (c.words as i64).into(),
        Field::Punctuation => c.punctuation.into(),
        Field::Numbers => c.numbers.into(),
        Field::TextResume => c.text_resume.into(),
        Field::Pace => match c.pace {
            Pace::Wpm(n) => (n as i64).into(),
            other => other.name().into(),
        },
        Field::VimMode => c.vim_mode.into(),
        Field::Lazy => c.lazy.into(),
        Field::Blind => c.blind.into(),
        Field::MinWpm => (c.min_wpm as i64).into(),
        Field::MinAcc => (c.min_acc as i64).into(),
        Field::LineWidth => (c.line_width as i64).into(),
        Field::Lines => (c.lines as i64).into(),
        Field::LineSpacing => (c.line_spacing as i64).into(),
        Field::LiveStats => c.live_stats.into(),
        Field::BigDigits => c.big_digits.into(),
        Field::WordsDir => c.words_dir.as_ref()?.display().to_string().into(),
        Field::BooksDir => c.books_dir.as_ref()?.display().to_string().into(),
        _ => value(c, f).into(),
    })
}

/// Sets one top-level key in a config file's text, keeping everything else as it was,
/// including a comment at the end of that key's line.
pub fn set_key(text: &str, key: &str, value: Option<Value>) -> Result<String, String> {
    let mut doc: DocumentMut = text.parse().map_err(|e: toml_edit::TomlError| e.to_string())?;
    match value {
        None => {
            doc.remove(key);
        }
        Some(mut v) => {
            if let Some(old) = doc.get(key).and_then(|i| i.as_value()) {
                *v.decor_mut() = old.decor().clone();
            }
            doc[key] = toml_edit::Item::Value(v);
        }
    }
    Ok(doc.to_string())
}

#[derive(Debug, PartialEq)]
pub enum SaveError {
    /// Declarative config (home-manager symlink into the Nix store, no write permission):
    /// never overwritten, the change only lasts for this session.
    ReadOnly,
    Other(String),
}

/// A config the user manages elsewhere: a link into the Nix store, or a file without write permission.
pub fn is_read_only(path: &Path) -> bool {
    let in_nix_store =
        path.is_symlink() && std::fs::canonicalize(path).is_ok_and(|p| p.starts_with("/nix/store"));
    in_nix_store || std::fs::metadata(path).is_ok_and(|m| m.permissions().readonly())
}

/// The config line that keeps field `f`'s current value, to copy into a read-only config's source.
pub fn line(c: &Config, f: Field) -> String {
    match toml_value(c, f) {
        Some(v) => set_key("", f.key(), Some(v))
            .unwrap_or_default()
            .trim()
            .to_string(),
        None => format!("remove {}", f.key()),
    }
}

/// Writes field `f` of `c` to the config file, creating it from the commented template if needed.
pub fn save(path: &Path, c: &Config, f: Field) -> Result<(), SaveError> {
    if is_read_only(path) {
        return Err(SaveError::ReadOnly);
    }
    let err = |e: std::io::Error| match e.kind() {
        ErrorKind::PermissionDenied | ErrorKind::ReadOnlyFilesystem => SaveError::ReadOnly,
        _ => SaveError::Other(format!("{}: {e}", path.display())),
    };
    let text = match std::fs::read_to_string(path) {
        Ok(t) => t,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => config::DEFAULT.to_string(),
        Err(e) => return Err(err(e)),
    };
    // Saving the guide replaces the old `hands` key it came from.
    let text = match f {
        Field::Guide => set_key(&text, "hands", None).unwrap_or(text),
        _ => text,
    };
    let text = set_key(&text, f.key(), toml_value(c, f)).map_err(|e| {
        SaveError::Other(format!(
            "{} not saved, the file has an error: {e}",
            path.display()
        ))
    })?;
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(err)?;
    }
    std::fs::write(path, text).map_err(err)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cycling_wraps_and_keeps_odd_values() {
        let mut c = Config::default();
        assert!(cycle(&mut c, Field::Mode, -1, &[]));
        assert_eq!(c.mode, Mode::Stratagem);
        assert!(cycle(&mut c, Field::Mode, -1, &[]));
        assert_eq!(c.mode, Mode::Zen);
        assert!(cycle(&mut c, Field::Mode, 1, &[]));
        assert!(cycle(&mut c, Field::Mode, 1, &[]));
        assert_eq!(c.mode, Mode::Time);
        // A value from the config file that isn't a preset is cycled from in order,
        // then only the presets remain.
        c.time = 45;
        cycle(&mut c, Field::Time, 1, &[]);
        assert_eq!(c.time, 60);
        cycle(&mut c, Field::Time, -1, &[]);
        assert_eq!(c.time, 30);
        cycle(&mut c, Field::Guide, 1, &[]);
        assert_eq!(c.guide, Guide::Keyboard);
        let langs = vec!["english".to_string(), "mine".to_string()];
        cycle(&mut c, Field::Lang, 1, &langs);
        assert_eq!(c.lang, "mine");
        cycle(&mut c, Field::Colors, -1, &[]);
        assert_eq!(c.colors, Colors::None);
        assert!(!cycle(&mut c, Field::WordsDir, 1, &[]));
    }

    #[test]
    fn display_fields_cycle() {
        let mut c = Config::default();
        cycle(&mut c, Field::LineWidth, 1, &[]);
        assert_eq!(c.line_width, 100);
        cycle(&mut c, Field::Lines, -1, &[]);
        assert_eq!(c.lines, 2);
        cycle(&mut c, Field::LineSpacing, -1, &[]);
        assert_eq!(c.line_spacing, 2);
        cycle(&mut c, Field::LiveStats, 1, &[]);
        assert!(!c.live_stats);
        cycle(&mut c, Field::Caret, 1, &[]);
        assert_eq!(c.caret, Caret::Bar);
        cycle(&mut c, Field::BigDigits, 1, &[]);
        assert!(c.big_digits);
        // A width from the config file that isn't a preset stays reachable.
        c.line_width = 72;
        cycle(&mut c, Field::LineWidth, 1, &[]);
        assert_eq!(c.line_width, 80);
        cycle(&mut c, Field::LineWidth, -1, &[]);
        assert_eq!(c.line_width, 60);
    }

    #[test]
    fn pace_cycles_through_off_pb_and_speeds() {
        let mut c = Config::default();
        cycle(&mut c, Field::Pace, 1, &[]);
        assert_eq!(c.pace, Pace::Pb);
        cycle(&mut c, Field::Pace, 1, &[]);
        assert_eq!(c.pace, Pace::Wpm(40));
        cycle(&mut c, Field::Pace, -2, &[]);
        assert_eq!(c.pace, Pace::Off);
        // A speed from the config file that isn't a preset stays reachable.
        c.pace = Pace::Wpm(95);
        c.errors = Errors::Block;
        cycle(&mut c, Field::Pace, 1, &[]);
        assert_eq!(c.pace, Pace::Wpm(100));
        cycle(&mut c, Field::Pace, -1, &[]);
        assert_eq!(c.pace, Pace::Wpm(80));
        assert_eq!(line(&c, Field::Pace), "pace = 80");
        c.pace = Pace::Pb;
        assert_eq!(line(&c, Field::Pace), "pace = \"pb\"");
    }

    #[test]
    fn difficulty_fields_cycle() {
        let mut c = Config::default();
        assert_eq!(value(&c, Field::Confidence), "off");
        assert_eq!(value(&c, Field::MinWpm), "off");
        cycle(&mut c, Field::Confidence, 1, &[]);
        assert_eq!(c.confidence, Confidence::On);
        cycle(&mut c, Field::Confidence, 1, &[]);
        assert_eq!(c.confidence, Confidence::Max);
        cycle(&mut c, Field::Confidence, 1, &[]);
        assert_eq!(c.confidence, Confidence::Off);
        cycle(&mut c, Field::Blind, 1, &[]);
        assert!(c.blind);
        cycle(&mut c, Field::MinWpm, 1, &[]);
        assert_eq!(c.min_wpm, 20);
        assert_eq!(value(&c, Field::MinWpm), "20");
        cycle(&mut c, Field::MinWpm, -1, &[]);
        assert_eq!(c.min_wpm, 0);
        cycle(&mut c, Field::MinAcc, 1, &[]);
        assert_eq!(c.min_acc, 80);
        assert_eq!(line(&c, Field::MinAcc), "min_acc = 80");
        assert_eq!(line(&c, Field::Blind), "blind = true");
        // An accuracy from the config file that isn't a preset stays reachable.
        c.min_acc = 93;
        cycle(&mut c, Field::MinAcc, 1, &[]);
        assert_eq!(c.min_acc, 95);
        cycle(&mut c, Field::MinAcc, -1, &[]);
        assert_eq!(c.min_acc, 90);
    }

    #[test]
    fn user_themes_are_choices() {
        let mut c = Config::parse("[themes.mine]\nbase = \"nord\"").unwrap();
        c.theme = "dracula".into();
        cycle(&mut c, Field::Theme, 1, &[]);
        assert_eq!(c.theme, "mine");
        cycle(&mut c, Field::Theme, 1, &[]);
        assert_eq!(c.theme, "terminal");
    }

    #[test]
    fn every_field_saves_to_a_valid_config() {
        let mut c = Config::parse("[themes.mine]\nbase = \"nord\"").unwrap();
        c.mode = Mode::Words;
        c.time = 45;
        c.theme = "mine".into();
        c.colors = Colors::Indexed;
        c.guide = Guide::Hands;
        c.line_width = 100;
        c.lines = 5;
        c.line_spacing = 1;
        c.live_stats = false;
        c.caret = Caret::Underline;
        c.big_digits = true;
        c.lazy = true;
        c.confidence = Confidence::Max;
        c.blind = true;
        c.min_wpm = 45;
        c.min_acc = 95;
        c.pace = Pace::Wpm(95);
        set_text(&mut c, Field::WordsDir, " ~/my lists ");
        set_text(&mut c, Field::BooksDir, "~/Books");
        let mut text = config::DEFAULT.to_string() + "[themes.mine]\nbase = \"nord\"\n";
        for f in fields() {
            text = set_key(&text, f.key(), toml_value(&c, f)).unwrap();
        }
        assert_eq!(Config::parse(&text).unwrap(), c);
        set_text(&mut c, Field::WordsDir, "");
        let text = set_key(&text, "words_dir", toml_value(&c, Field::WordsDir)).unwrap();
        assert_eq!(Config::parse(&text).unwrap(), c);
    }

    #[test]
    fn saving_the_guide_drops_old_hands() {
        let dir = std::env::temp_dir().join(format!("claptap-hands-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("config.toml");
        std::fs::write(&path, "time = 60\nhands = true\n").unwrap();
        let c = Config::parse(&std::fs::read_to_string(&path).unwrap()).unwrap();
        save(&path, &c, Field::Time).unwrap();
        assert!(
            std::fs::read_to_string(&path).unwrap().contains("hands"),
            "other keys keep it"
        );
        save(&path, &c, Field::Guide).unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(
            !text.contains("hands") && text.contains("guide = \"both\""),
            "{text}"
        );
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn read_only_config_is_never_written() {
        let dir = std::env::temp_dir().join(format!("claptap-ro-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("config.toml");
        std::fs::write(&path, "time = 60\n").unwrap();
        let mut perms = std::fs::metadata(&path).unwrap().permissions();
        perms.set_readonly(true);
        std::fs::set_permissions(&path, perms.clone()).unwrap();
        let c = Config {
            theme: "nord".into(),
            ..Config::default()
        };
        assert!(is_read_only(&path));
        assert_eq!(save(&path, &c, Field::Theme), Err(SaveError::ReadOnly));
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "time = 60\n");
        assert_eq!(line(&c, Field::Theme), "theme = \"nord\"");
        assert_eq!(line(&c, Field::Guide), "guide = \"off\"");
        assert_eq!(line(&c, Field::WordsDir), "remove words_dir");
        #[allow(clippy::permissions_set_readonly_false)]
        perms.set_readonly(false);
        std::fs::set_permissions(&path, perms).unwrap();
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn set_key_keeps_comments_and_tables() {
        let text = "# my config\nmode = \"time\"  # startup mode\n\n[themes.mine]\naccent = \"red\"\n";
        let out = set_key(text, "mode", Some("words".into())).unwrap();
        assert_eq!(
            out,
            "# my config\nmode = \"words\"  # startup mode\n\n[themes.mine]\naccent = \"red\"\n"
        );
        // A new key goes with the other top-level keys, before the tables.
        let out = set_key(text, "time", Some(60.into())).unwrap();
        assert!(
            out.find("time = 60").unwrap() < out.find("[themes.mine]").unwrap(),
            "{out}"
        );
        assert!(Config::parse(&out).is_ok());
        let out = set_key(&out, "time", None).unwrap();
        assert_eq!(out, text);
        assert!(set_key("mode = ", "mode", None).is_err());
    }
}
