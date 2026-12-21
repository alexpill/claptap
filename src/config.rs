use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde::Deserialize;

use crate::app::Mode;
use crate::display::Caret;
use crate::keyboard::{Guide, LAYOUTS, Layout};
use crate::theme::{Colors, Theme, ThemeSpec};
use crate::typing::{Confidence, Errors, Pace};

/// `<config>/config.toml`. Every key is optional; command-line flags override them.
#[derive(Clone, Debug, Deserialize, PartialEq)]
#[serde(default, deny_unknown_fields)]
pub struct Config {
    pub mode: Mode,
    /// Seconds for time and stratagem modes.
    pub time: u64,
    /// Word count for words mode.
    pub words: u64,
    pub lang: String,
    /// Punctuation and capitals mixed into the words.
    pub punctuation: bool,
    /// Numbers mixed into the words.
    pub numbers: bool,
    /// Text mode starts where the last session on the same text stopped.
    pub text_resume: bool,
    /// A second caret moving at your personal best or a fixed wpm.
    pub pace: Pace,
    /// What a wrong key does: typed (allow) or refused until the right one (block).
    pub errors: Errors,
    /// Accented letters accept their base letter (`e` for `é`).
    pub lazy: bool,
    /// Backspace rules: off, on (current word only) or max (no backspace).
    pub confidence: Confidence,
    /// Errors hidden while typing, only shown on the results screen.
    pub blind: bool,
    /// Fail the test under this wpm; 0 = off.
    pub min_wpm: u64,
    /// Fail the test under this accuracy %; 0 = off.
    pub min_acc: u64,
    pub layout: String,
    /// On-screen guide under the words: off, keyboard, hands or both.
    pub guide: Guide,
    /// `hjkl` as arrows in stratagem mode and the config bar.
    pub vim_mode: bool,
    /// Folder of user word lists; `<config>/words` when unset. A leading `~` is the home dir.
    pub words_dir: Option<PathBuf>,
    /// Where downloaded books go; the documents folder when unset. A leading `~` is the home dir.
    pub books_dir: Option<PathBuf>,
    /// A built-in theme or one of `themes`.
    pub theme: String,
    pub colors: Colors,
    /// User themes, `[themes.<name>]` tables.
    pub themes: BTreeMap<String, ThemeSpec>,
    /// Widest line of words, in columns (the terminal's width still limits it).
    pub line_width: u64,
    /// Lines of words shown at once while typing.
    pub lines: u64,
    /// Blank rows between lines of words.
    pub line_spacing: u64,
    /// Live wpm and accuracy while typing.
    pub live_stats: bool,
    pub caret: Caret,
    /// Timer and wpm in big digits above the words when the terminal is large enough.
    pub big_digits: bool,
    /// Old name of `guide` (v0.1.0): `true` means `guide = "both"` when `guide` isn't set.
    /// Still read so old configs start; the app says to rename it.
    pub hands: Option<bool>,
}

impl Default for Config {
    fn default() -> Self {
        Config {
            mode: Mode::Time,
            time: 30,
            words: 25,
            lang: "english".into(),
            punctuation: false,
            numbers: false,
            text_resume: true,
            pace: Pace::Off,
            errors: Errors::Allow,
            lazy: false,
            confidence: Confidence::Off,
            blind: false,
            min_wpm: 0,
            min_acc: 0,
            layout: "qwerty".into(),
            guide: Guide::Off,
            vim_mode: true,
            words_dir: None,
            books_dir: None,
            theme: "terminal".into(),
            colors: Colors::Auto,
            themes: BTreeMap::new(),
            line_width: 80,
            lines: 3,
            line_spacing: 0,
            live_stats: true,
            caret: Caret::Block,
            big_digits: false,
            hands: None,
        }
    }
}

/// Printed by `--print-default-config`. A test checks it parses to `Config::default()`.
pub const DEFAULT: &str = r##"# claptap configuration, in config.toml in claptap's config directory
# (~/.config/claptap on Linux). Every key is optional; command-line flags override them.
# The mode, its length, lang, punctuation and numbers then follow your last run (state.json
# in the data directory, ~/.local/share/claptap): here they are the first run's values.

# Mode at startup: "time", "words", "quote" (a sentence from a book), "zen" (free typing,
# esc ends it) or "stratagem"
mode = "time"
# Seconds for time and stratagem modes
time = 30
# Number of words for words mode
words = 25
# Word list: built-in (english, french, german, spanish, italian, portuguese, with _1k and
# _10k variants) or <name>.txt in words_dir
lang = "english"
# Punctuation and capitals mixed into the words (French puts a space before ; : ! ?, Spanish opens with ¿ ¡)
punctuation = false
# Numbers mixed into the words
numbers = false
# --text starts where you stopped last time on the same text (0 in normal mode: from the start)
text_resume = true
# Pace caret, a second caret to race: "off", "pb" (your personal best for the same mode,
# length, word list and extras, or the same quote) or a speed in wpm, like pace = 80
pace = "off"
# A wrong key: "allow" types it (go back and fix it or leave it), "block" counts the error
# but the caret waits for the right letter. Personal bests keep the two apart.
errors = "allow"
# Lazy mode: an accented letter accepts its base letter (e for é, c for ç), for French and
# others on a keyboard without them. Personal bests keep lazy runs apart.
lazy = false
# Confidence: backspace can't go into a previous word ("on") or is disabled ("max")
confidence = "off"
# Blind mode: errors aren't shown while typing, only on the results screen
blind = false
# Fail the test under this wpm (0 = off), checked each second from 3 s and at the end
min_wpm = 0
# Fail the test under this accuracy % (0 = off), checked each second from 3 s and at the end
min_acc = 0
# Layout of the on-screen keyboard: qwerty, azerty, qwertz, colemak, dvorak, qwerty-uk
layout = "qwerty"
# Guide under the words at startup: "off", "keyboard", "hands" or "both" (H cycles them)
guide = "off"
# hjkl work as arrows in stratagem mode and in the option bar
vim_mode = true
# Folder of your own word lists (<name>.txt); default: words/ next to this file
# words_dir = "~/typing/words"
# Folder for books downloaded with `claptap gutenberg`; default: your documents folder
# books_dir = "~/Books"
# Colors: terminal (follows your terminal's palette), gruvbox, catppuccin, catppuccin-latte,
# nord, tokyonight, dracula, or one of your themes below
theme = "terminal"
# "auto" (NO_COLOR turns colors off, COLORTERM=truecolor keeps exact colors, else 256 colors),
# "truecolor", "256" or "none"
colors = "auto"

# Display: a terminal app can't change its font size (your terminal does, ctrl +/-),
# these give the same comfort.
# Widest line of words, in columns (20-500, the terminal's width still limits it)
line_width = 80
# Lines of words shown while typing (1-10)
lines = 3
# Blank lines between lines of words (0-2)
line_spacing = 0
# Live wpm and accuracy while typing (the time left or word count stays)
live_stats = true
# Caret: "block", "bar" (the terminal's own cursor) or "underline"
caret = "block"
# Time left and wpm in big digits above the words, when the terminal is large enough
big_digits = false

# Your own theme: set theme = "mine". Colors are #rrggbb, 0-255 or names (red, light-blue...);
# the ones you leave out come from `base` (a built-in theme, default terminal).
# [themes.mine]
# base = "nord"
# background = "#1c1c1c"   # "reset" keeps the terminal's background
# text = "#d0d0d0"
# accent = "#5fd7ff"       # titles, choices, wpm line
# dim = "#6c6c6c"          # borders, labels, words still to type
# error = "#ff5f5f"
# normal = "#ff8700"       # normal mode
# on_color = "#1c1c1c"     # text on accent, normal and finger colors
# key = "#d0d0d0"          # key labels on the keyboard
# target = "#ffffff"       # the next key
# fingers = ["#d787d7", "#5fafff", "#87d787", "#ffd75f", "#bcbcbc"]  # pinky, ring, middle, index, thumb
"##;

impl Config {
    /// Parses and validates a config file's text.
    pub fn parse(text: &str) -> Result<Config, String> {
        let mut config: Config = toml::from_str(text).map_err(|e| e.to_string())?;
        if config.hands == Some(true) && config.guide == Guide::Off {
            config.guide = Guide::Both;
        }
        config.validate()?;
        Ok(config)
    }

    /// Checks values serde can't: names and ranges. The word list is checked when loaded.
    pub fn validate(&self) -> Result<(), String> {
        if Layout::by_name(&self.layout).is_none() {
            let names: Vec<_> = LAYOUTS.iter().map(|l| l.name).collect();
            return Err(format!(
                "unknown layout '{}' (available: {})",
                self.layout,
                names.join(", ")
            ));
        }
        if self.time == 0 || self.words == 0 {
            return Err("time and words must be at least 1".into());
        }
        for (key, value, range) in [
            ("line_width", self.line_width, 20..=500),
            ("lines", self.lines, 1..=10),
            ("line_spacing", self.line_spacing, 0..=2),
        ] {
            if !range.contains(&value) {
                return Err(format!(
                    "{key} must be between {} and {} (got {value})",
                    range.start(),
                    range.end()
                ));
            }
        }
        if self.min_acc > 100 {
            return Err(format!(
                "min_acc must be between 0 and 100 (got {})",
                self.min_acc
            ));
        }
        Theme::resolve(&self.theme, &self.themes)?;
        Ok(())
    }

    /// The chosen theme, adapted to the terminal (`NO_COLOR`, `COLORTERM`).
    pub fn theme(&self) -> Result<Theme, String> {
        let env = |k| std::env::var(k).ok();
        let colors = self
            .colors
            .detect(env("NO_COLOR").as_deref(), env("COLORTERM").as_deref());
        Ok(Theme::resolve(&self.theme, &self.themes)?.for_colors(colors))
    }

    /// Where user word lists are read from.
    pub fn words_dir(&self) -> Option<PathBuf> {
        match &self.words_dir {
            Some(p) => Some(home_expanded(p)),
            None => crate::dirs().map(|d| d.config_dir().join("words")),
        }
    }

    /// Where downloaded books go: `books_dir`, else the documents folder, else `<data>/books`.
    pub fn books_dir(&self) -> Option<PathBuf> {
        match &self.books_dir {
            Some(p) => Some(home_expanded(p)),
            None => directories::UserDirs::new()
                .and_then(|u| u.document_dir().map(Path::to_path_buf))
                .or_else(|| crate::dirs().map(|d| d.data_dir().join("books"))),
        }
    }
}

pub fn path() -> Option<PathBuf> {
    crate::dirs().map(|d| d.config_dir().join("config.toml"))
}

/// Reads the config file; a missing file means defaults.
pub fn load() -> Result<Config, String> {
    let Some(path) = path() else {
        return Ok(Config::default());
    };
    match std::fs::read_to_string(&path) {
        Ok(text) => Config::parse(&text).map_err(|e| format!("{}: {e}", path.display())),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Config::default()),
        Err(e) => Err(format!("{}: {e}", path.display())),
    }
}

fn home_expanded(p: &Path) -> PathBuf {
    let home = directories::BaseDirs::new().map(|b| b.home_dir().to_path_buf());
    expand_home(p, home.as_deref())
}

fn expand_home(path: &Path, home: Option<&Path>) -> PathBuf {
    match (path.strip_prefix("~"), home) {
        (Ok(rest), Some(home)) => home.join(rest),
        _ => path.to_path_buf(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_text_matches_defaults() {
        assert_eq!(Config::parse(DEFAULT).unwrap(), Config::default());
        assert_eq!(Config::parse("").unwrap(), Config::default());
    }

    #[test]
    fn partial_config_keeps_other_defaults() {
        let c = Config::parse("mode = \"words\"\nwords = 50\nvim_mode = false").unwrap();
        assert_eq!((c.mode, c.words, c.vim_mode), (Mode::Words, 50, false));
        assert_eq!(c.time, 30);
    }

    #[test]
    fn old_hands_key_still_works() {
        let c = Config::parse("hands = true").unwrap();
        assert_eq!((c.guide, c.hands), (Guide::Both, Some(true)));
        assert_eq!(Config::parse("hands = false").unwrap().guide, Guide::Off);
        let both = Config::parse("hands = true\nguide = \"keyboard\"").unwrap();
        assert_eq!(both.guide, Guide::Keyboard, "guide wins");
    }

    #[test]
    fn bad_config_is_an_error_not_a_panic() {
        let unknown = Config::parse("lnag = \"french\"").unwrap_err();
        assert!(unknown.contains("unknown field `lnag`"), "{unknown}");
        let bad_mode = Config::parse("mode = \"marathon\"").unwrap_err();
        assert!(bad_mode.contains("unknown variant `marathon`"), "{bad_mode}");
        let bad_type = Config::parse("time = \"60\"").unwrap_err();
        assert!(bad_type.contains("line 1"), "{bad_type}");
        assert!(Config::parse("layout = \"bepo\"").unwrap_err().contains("azerty"));
        assert!(Config::parse("words = 0").is_err());
        assert!(Config::parse("time = -5").is_err());
        assert!(Config::parse("not toml at all").is_err());
    }

    #[test]
    fn pace_is_a_name_or_a_speed() {
        assert_eq!(Config::parse("pace = \"pb\"").unwrap().pace, Pace::Pb);
        assert_eq!(Config::parse("pace = 80").unwrap().pace, Pace::Wpm(80));
        assert_eq!(Config::parse("pace = \"off\"").unwrap().pace, Pace::Off);
        for bad in ["pace = 0", "pace = \"fast\"", "pace = -5"] {
            let e = Config::parse(bad).unwrap_err();
            assert!(e.contains("pace must be"), "{bad}: {e}");
        }
    }

    #[test]
    fn difficulty_options() {
        let c = Config::parse("confidence = \"max\"\nblind = true\nmin_wpm = 40\nmin_acc = 95").unwrap();
        assert_eq!(
            (c.confidence, c.blind, c.min_wpm, c.min_acc),
            (Confidence::Max, true, 40, 95)
        );
        assert!(Config::parse("confidence = \"high\"").is_err());
        let bad = Config::parse("min_acc = 120").unwrap_err();
        assert_eq!(bad, "min_acc must be between 0 and 100 (got 120)");
        assert!(Config::parse("min_acc = -5").is_err());
    }

    #[test]
    fn display_settings() {
        let c = Config::parse("line_width = 60\nlines = 1\nline_spacing = 2\ncaret = \"bar\"").unwrap();
        assert_eq!((c.line_width, c.lines, c.line_spacing), (60, 1, 2));
        assert_eq!(c.caret, Caret::Bar);
        let narrow = Config::parse("line_width = 10").unwrap_err();
        assert_eq!(narrow, "line_width must be between 20 and 500 (got 10)");
        assert!(Config::parse("lines = 0").is_err());
        assert!(Config::parse("lines = 11").is_err());
        assert!(Config::parse("line_spacing = 3").is_err());
        assert!(
            Config::parse("caret = \"beam\"")
                .unwrap_err()
                .contains("underline")
        );
    }

    #[test]
    fn user_themes_from_toml() {
        let c = Config::parse(
            "theme = \"mine\"\ncolors = \"256\"\n[themes.mine]\nbase = \"gruvbox\"\naccent = \"red\"",
        )
        .unwrap();
        assert_eq!(c.colors, Colors::Indexed);
        let t = Theme::resolve(&c.theme, &c.themes).unwrap();
        assert_eq!(t.accent, ratatui::style::Color::Red);
        let typo = Config::parse("[themes.mine]\naccnet = \"red\"").unwrap_err();
        assert!(typo.contains("unknown field `accnet`"), "{typo}");
        let bad = Config::parse("theme = \"mine\"\n[themes.mine]\ntext = \"nope\"").unwrap_err();
        assert!(bad.contains("theme 'mine': text"), "{bad}");
        assert!(Config::parse("theme = \"solarized\"").is_err());
        assert!(Config::parse("colors = \"16\"").is_err());
    }

    #[test]
    fn words_dir_expands_home() {
        let home = Path::new("/home/me");
        assert_eq!(
            expand_home(Path::new("~/lists"), Some(home)),
            Path::new("/home/me/lists")
        );
        assert_eq!(
            expand_home(Path::new("/srv/lists"), Some(home)),
            Path::new("/srv/lists")
        );
        assert_eq!(expand_home(Path::new("~/x"), None), Path::new("~/x"));
        // Only a whole `~` component is the home dir.
        assert_eq!(expand_home(Path::new("~bob/x"), Some(home)), Path::new("~bob/x"));
    }
}
