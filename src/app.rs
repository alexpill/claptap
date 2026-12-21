use std::path::PathBuf;
use std::sync::mpsc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use serde::{Deserialize, Serialize};

use crate::books;
use crate::config::Config;
use crate::gutenberg;
use crate::history::{self, Record};
use crate::keyboard::{Guide, LAYOUTS, Layout};
use crate::palette;
use crate::quotes::{self, Quote};
use crate::results;
use crate::settings::{self, Field, SaveError};
use crate::state::State;
use crate::stats;
use crate::stratagem::{Dir, Drill, DrillStats};
use crate::text;
use crate::theme::Theme;
use crate::typing::{Confidence, Errors, Limit, Pace, Racer, Stats, Test};
use crate::words::{self, Extras};

#[derive(Clone, Copy, Debug, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Mode {
    Time,
    Words,
    /// Free typing, no words to copy; esc ends it.
    Zen,
    /// A quote from a book (`quotes.rs`); the length is a `quotes::Length` index.
    Quote,
    Stratagem,
    /// A text file from `--text`, never from the config.
    #[serde(skip)]
    Text,
}

impl Mode {
    pub const ALL: [Mode; 5] = [Mode::Time, Mode::Words, Mode::Quote, Mode::Zen, Mode::Stratagem];

    pub fn name(self) -> &'static str {
        match self {
            Mode::Time => "time",
            Mode::Words => "words",
            Mode::Zen => "zen",
            Mode::Quote => "quote",
            Mode::Stratagem => "stratagem",
            Mode::Text => "text",
        }
    }

    fn lengths(self) -> &'static [u64] {
        match self {
            Mode::Time | Mode::Stratagem => &[15, 30, 60, 120],
            Mode::Words => &[10, 25, 50, 100],
            // Indexes into `quotes::Length::ALL`: all, short, medium, long.
            Mode::Quote => &[0, 1, 2, 3],
            Mode::Zen | Mode::Text => &[],
        }
    }

    /// No end of its own (zen) or a long one (text): esc ends it and shows the results.
    pub fn ends_on_esc(self) -> bool {
        matches!(self, Mode::Zen | Mode::Text)
    }

    /// Length items as labels: a number, or a quote length name.
    pub fn length_label(self, n: u64) -> String {
        match self {
            Mode::Quote => quotes::Length::from_value(n).name().into(),
            _ => n.to_string(),
        }
    }

    /// Picks random words from a list (and so has a language, punctuation and numbers).
    pub fn has_words(self) -> bool {
        matches!(self, Mode::Time | Mode::Words)
    }
}

pub enum Game {
    Typing(Test),
    Stratagem(Drill),
}

impl Game {
    pub fn started(&self) -> bool {
        match self {
            Game::Typing(t) => t.started(),
            Game::Stratagem(d) => d.started(),
        }
    }

    fn finished(&self) -> bool {
        match self {
            Game::Typing(t) => t.finished(),
            Game::Stratagem(d) => d.finished(),
        }
    }
}

pub enum Screen {
    Playing,
    Results(Stats),
    StratagemResults(DrillStats),
}

/// On/off items of the config bar.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Toggle {
    Punctuation,
    Numbers,
}

/// One choice in the config bar.
#[derive(Clone, Debug, PartialEq)]
pub enum Item {
    Mode(Mode),
    Length(u64),
    Toggle(Toggle),
    /// Shows the current word list; cycles to the next one.
    Lang,
    /// Cycles through keyboard layouts; highlighted while the keyboard is shown.
    Keyboard,
}

/// The finished run a repeat races: its ghost points, the characters they cover and its speed.
struct RepeatGhost {
    points: Vec<u32>,
    chars: usize,
    wpm: f64,
}

pub struct App {
    pub game: Game,
    pub screen: Screen,
    pub mode: Mode,
    /// Seconds for time and stratagem modes, word count for words mode.
    pub length: u64,
    pub lang: String,
    /// The text typed in text mode (`--text`).
    pub text: Option<text::Source>,
    /// Index in the text where this session starts (the saved reading position).
    pub text_start: usize,
    /// Where the next text session starts, set when one ends (or by `0`), applied on restart.
    text_next: Option<usize>,
    /// The quote being typed in quote mode.
    pub quote: Option<Quote>,
    /// The quote the next restart types instead of a random one (picked in the palette).
    quote_next: Option<Quote>,
    /// The current test replays the last one's words (`r` on the results screen).
    pub repeat: bool,
    /// The ghost of the finished run a repeat is racing, if any.
    repeat_ghost: Option<RepeatGhost>,
    /// Punctuation and numbers in the words; the config bar toggles them for the session.
    pub extras: Extras,
    /// Error shown in the help line (history save, bad word list).
    pub error: Option<String>,
    /// The last finished run against the personal best, shown on the results screen.
    pub pb: Option<stats::Pb>,
    /// Seconds spent in finished tests since the app started (not saved).
    pub session_time: f64,
    /// The personal best for the current test's settings, read at each restart when `pace = "pb"`.
    pace_pb: Option<f64>,
    /// The text's speed in the history (wpm, seconds), read at each restart in text mode.
    text_speed: Option<(f64, f64)>,
    /// That personal best's ghost, on a quote typed since ghosts are saved (see `Test::ghost`).
    pace_ghost: Option<Vec<u32>>,
    /// Cursor position in the config bar while it has focus.
    pub menu: Option<usize>,
    /// Keyboard layout, index into `LAYOUTS`.
    pub layout: usize,
    /// On-screen keyboard and hands guide (opt-in, `H` in normal mode cycles it).
    pub guide: Guide,
    /// Help popup open (normal mode only).
    pub help: bool,
    pub theme: Theme,
    /// Settings screen open (`,` in normal mode).
    pub settings: Option<SettingsView>,
    /// Chapter screen open.
    pub chapters: Option<ChapterView>,
    /// Command palette open.
    pub palette: Option<PaletteView>,
    recent: Vec<String>,
    /// A Gutenberg search or download running in the background.
    job: Option<mpsc::Receiver<JobDone>>,
    /// Startup values (config file + flags); the settings screen edits and saves them.
    /// Also the lengths used when switching mode, and `vim_mode`.
    pub config: Config,
    /// Where the settings screen saves; `None` doesn't save (tests).
    pub config_path: Option<PathBuf>,
    /// `config.toml` is managed elsewhere (Nix): settings last for the session only.
    pub config_read_only: bool,
    /// Config line for the last change that couldn't be saved, to copy into the config's source.
    pub unsaved: Option<String>,
    /// Where finished tests are appended; `None` doesn't save (tests).
    pub history_path: Option<PathBuf>,
    /// Where text mode keeps reading positions; `None` doesn't (tests).
    pub books_path: Option<PathBuf>,
    words_dir: Option<PathBuf>,
    langs: Vec<String>,
    list: Vec<String>,
}

/// What a command palette entry does.
#[derive(Clone, Debug, PartialEq)]
pub enum Command {
    Mode(Mode),
    Length(u64),
    Restart,
    Chapters,
    TextStart,
    Settings,
    Help,
    Quit,
    /// Opens the list of a settings field's choices.
    Choose(Field),
    /// Flips an on/off settings field.
    Flip(Field),
    /// Sets a settings field (saved like the settings screen does).
    Set(Field, String),
    /// Opens the settings screen on a text field.
    Edit(Field),
    /// Lists the books in `books_dir`.
    Books,
    /// Opens the Project Gutenberg search.
    Gutenberg,
    /// Types a text file or EPUB.
    Open(PathBuf),
    /// Searches Project Gutenberg.
    Search(String),
    /// Downloads a Project Gutenberg book, then types it.
    Download(u32),
    /// Opens the quote search.
    Quotes,
    /// Types a built-in quote: its language and key.
    Quote(String, String),
}

#[derive(Clone, Debug, PartialEq)]
pub struct PaletteEntry {
    pub label: String,
    /// Current value or key, shown dim on the right.
    pub hint: String,
    pub command: Command,
}

/// Which list the palette shows.
#[derive(Clone, Debug, PartialEq)]
pub enum PaletteList {
    Main,
    /// A settings field's choices ("theme…").
    Choices(Field),
    /// The `.epub` and `.txt` files in `books_dir`.
    Books,
    Gutenberg(GutenbergSearch),
    /// The built-in quotes of a language (index into `quotes::languages()`).
    Quotes(usize),
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct GutenbergSearch {
    /// Index into `GUTENBERG_LANGS`.
    pub lang: usize,
    /// The query `results` are for.
    pub searched: Option<String>,
    pub results: Vec<gutenberg::Hit>,
}

/// Languages `tab` cycles through in the Gutenberg search; "" is any language.
pub const GUTENBERG_LANGS: [&str; 7] = ["", "en", "fr", "de", "es", "it", "pt"];

/// Command palette (`:` in normal mode).
pub struct PaletteView {
    pub query: String,
    /// Index into the matching entries.
    pub cursor: usize,
    pub list: PaletteList,
    /// Shown under the query: "searching…", "12 books", an error.
    pub status: Option<String>,
}

/// A search or download that ran in the background.
pub enum JobDone {
    Search {
        query: String,
        result: Result<Vec<gutenberg::Hit>, String>,
    },
    Download(Result<PathBuf, String>),
}

/// Recent palette commands kept for the empty query (and in `state.json`).
const RECENT: usize = 5;

/// Characters of a quote shown in the palette's quote list; the author goes on the right.
const QUOTE_PREVIEW: usize = 44;

/// Chapter screen (`c` in normal mode, text mode with chapters).
pub struct ChapterView {
    pub cursor: usize,
    /// From the history, read when the screen opens.
    pub stats: Vec<books::ChapterStats>,
}

pub struct SettingsView {
    /// Index into `settings::fields()`.
    pub cursor: usize,
    /// Text being typed into a text field: enter keeps it, esc drops it.
    pub editing: Option<String>,
}

/// A text session's progress, see `App::text_progress`. `left` is in seconds, `None` until
/// there is a speed to go by (history or 10 s of the session).
#[derive(Clone, Debug, PartialEq)]
pub struct TextProgress {
    pub percent: usize,
    pub left: Option<f64>,
    pub chapter: Option<ChapterProgress>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ChapterProgress {
    /// From 0.
    pub index: usize,
    pub title: String,
    pub percent: usize,
    pub left: Option<f64>,
}

/// Words kept ahead of the cursor in time mode.
const TIME_MODE_BUFFER: usize = 50;
/// Words of the text before a resumed session shown above it (`App::text_context`).
const TEXT_CONTEXT: usize = 40;
/// Text and zen sessions stop their clock after this long without a key (`Test::idle_pause`).
// shortcut: fixed; make it a setting if 5 s turns out too short for slow readers.
const IDLE_PAUSE: Duration = Duration::from_secs(5);

impl App {
    /// `config` is the config file merged with command-line flags.
    pub fn new(config: &Config) -> Result<Self, String> {
        config.validate()?;
        let words_dir = config.words_dir();
        let list = words::load(&config.lang, words_dir.as_deref())?;
        let mut app = App {
            game: Game::Stratagem(Drill::new(0)),
            screen: Screen::Playing,
            mode: config.mode,
            length: 0,
            lang: config.lang.clone(),
            text: None,
            text_start: 0,
            text_next: None,
            quote: None,
            quote_next: None,
            repeat: false,
            repeat_ghost: None,
            extras: Extras {
                punctuation: config.punctuation,
                numbers: config.numbers,
            },
            error: None,
            menu: None,
            layout: Layout::by_name(&config.layout).unwrap_or(0),
            guide: config.guide,
            help: false,
            theme: config.theme()?,
            settings: None,
            chapters: None,
            palette: None,
            recent: Vec::new(),
            job: None,
            config: config.clone(),
            config_path: None,
            config_read_only: false,
            unsaved: None,
            history_path: None,
            pb: None,
            session_time: 0.0,
            pace_pb: None,
            text_speed: None,
            pace_ghost: None,
            books_path: None,
            langs: words::available(words_dir.as_deref()),
            words_dir,
            list,
        };
        app.length = app.default_length(app.mode);
        app.restart();
        if config.hands.is_some() {
            app.error = Some(
                "config.toml: `hands` is now `guide` (\"off\", \"keyboard\", \"hands\" or \"both\")".into(),
            );
        }
        Ok(app)
    }

    fn default_length(&self, mode: Mode) -> u64 {
        match mode {
            Mode::Words => self.config.words,
            Mode::Time | Mode::Stratagem => self.config.time,
            Mode::Zen | Mode::Text | Mode::Quote => 0,
        }
    }

    fn new_words(&self, n: usize, prev: Option<&str>) -> Vec<String> {
        new_words(&self.list, self.extras, &self.lang, n, prev)
    }

    /// What to remember for the next run (`state.json`); a text session keeps the mode before it.
    pub fn state(&self) -> State {
        let typing = self.mode != Mode::Text;
        State {
            mode: typing.then_some(self.mode),
            length: typing.then_some(self.length),
            lang: Some(self.lang.clone()),
            punctuation: Some(self.extras.punctuation),
            numbers: Some(self.extras.numbers),
            recent: Some(self.recent.clone()),
        }
    }

    /// Starts where the last run stopped. Values that no longer fit (a deleted word list, a
    /// length out of range) are skipped: the config's stay.
    pub fn resume(&mut self, state: &State) {
        if let Some(lang) = state.lang.as_ref().filter(|l| **l != self.lang)
            && let Ok(list) = words::load(lang, self.words_dir.as_deref())
        {
            (self.lang, self.list) = (lang.clone(), list);
        }
        if let Some(p) = state.punctuation {
            self.extras.punctuation = p;
        }
        if let Some(n) = state.numbers {
            self.extras.numbers = n;
        }
        if let Some(recent) = &state.recent {
            self.recent = recent.iter().take(RECENT).cloned().collect();
        }
        if let Some(mode) = state.mode.filter(|&m| m != Mode::Text) {
            let valid = |n: u64| match mode {
                Mode::Time | Mode::Words | Mode::Stratagem => n > 0,
                Mode::Quote => (n as usize) < quotes::Length::ALL.len(),
                Mode::Zen | Mode::Text => n == 0,
            };
            self.mode = mode;
            self.length = state
                .length
                .filter(|&n| valid(n))
                .unwrap_or(self.default_length(mode));
        }
        self.restart();
    }

    /// Quote mode with this length filter (`short`...; anything else is all).
    pub fn set_quote_length(&mut self, name: &str) {
        let i = quotes::Length::ALL
            .iter()
            .position(|l| l.name() == name)
            .unwrap_or(0);
        (self.mode, self.length) = (Mode::Quote, i as u64);
        self.restart();
    }

    /// The test's settings for the results screen's "test" panel.
    pub fn test_items(&self) -> Vec<String> {
        // A quote says the length group it falls in rather than the filter it was picked with.
        let length = match (self.mode, &self.quote) {
            (Mode::Quote, Some(quote)) => quote.length().name().to_string(),
            _ => self.mode.length_label(self.length),
        };
        results::test_settings(&self.record_key(), &length)
    }

    /// Switches to text mode on `source`.
    pub fn load_text(&mut self, source: text::Source) {
        self.text_start = match &self.books_path {
            Some(path) if self.config.text_resume => books::resume(&books::read(path), &source),
            _ => 0,
        };
        self.text = Some(source);
        self.text_next = None;
        (self.mode, self.length) = (Mode::Text, 0);
        self.restart();
    }

    pub fn restart(&mut self) {
        if let Some(next) = self.text_next.take() {
            self.text_start = next;
        }
        self.game = match self.mode {
            Mode::Time => Game::Typing(Test::new(
                self.new_words(TIME_MODE_BUFFER * 2, None),
                Limit::Time(self.length),
            )),
            Mode::Words => {
                let n = self.length as usize;
                let mut words = self.new_words(n, None);
                // French marks typed as their own word can add some: the count stays the one asked.
                words.truncate(n);
                Game::Typing(Test::new(words, Limit::Words(n)))
            }
            Mode::Zen => Game::Typing(Test::zen()),
            Mode::Quote => {
                let all = quotes::load(quotes::language(&self.lang));
                let avoid = self.quote.as_ref().map(|q| q.key.as_str());
                self.quote = self
                    .quote_next
                    .take()
                    .or_else(|| quotes::pick(&all, quotes::Length::from_value(self.length), avoid).cloned());
                match &self.quote {
                    Some(q) => Game::Typing(Test::new(q.words.clone(), Limit::Words(q.words.len()))),
                    None => Game::Typing(Test::zen()),
                }
            }
            Mode::Text => Game::Typing(match &self.text {
                // Fed by chunks like time mode, so a whole book costs nothing to draw.
                Some(source) => Test::new(
                    source
                        .words
                        .iter()
                        .skip(self.text_start)
                        .take(TIME_MODE_BUFFER * 2)
                        .cloned()
                        .collect(),
                    Limit::Text,
                ),
                None => Test::zen(),
            }),
            Mode::Stratagem => Game::Stratagem(Drill::new(self.length)),
        };
        if let Game::Typing(test) = &mut self.game {
            test.block_errors = self.config.errors == Errors::Block;
            test.lazy = self.config.lazy;
            test.confidence = self.config.confidence;
            test.blind = self.config.blind;
            test.idle_pause = matches!(self.mode, Mode::Zen | Mode::Text).then_some(IDLE_PAUSE);
            test.min_wpm = if matches!(self.mode, Mode::Zen | Mode::Text) {
                0
            } else {
                self.config.min_wpm
            };
            test.min_acc = if matches!(self.mode, Mode::Zen | Mode::Text) {
                0
            } else {
                self.config.min_acc
            };
        }
        self.screen = Screen::Playing;
        self.error = None;
        self.repeat = false;
        self.repeat_ghost = None;
        self.load_pace();
        self.load_text_speed();
    }

    /// The results screen offers to type the same words again: time, words and quote modes.
    pub fn can_repeat(&self) -> bool {
        matches!(self.screen, Screen::Results(_))
            && matches!(self.mode, Mode::Time | Mode::Words | Mode::Quote)
    }

    /// Types the last test's words again. A quote is just typed again (its personal bests are
    /// per quote already); time and words runs are marked `repeat` and set no personal best.
    /// When pace isn't off, the pace caret replays the run being repeated.
    pub fn repeat(&mut self, now: Instant) {
        if !self.can_repeat() {
            return;
        }
        let (words, ghost, chars, wpm) = match (&self.screen, &self.game) {
            (Screen::Results(stats), Game::Typing(test)) => (
                (self.mode != Mode::Quote).then(|| test.words.clone()),
                test.ghost(now),
                test.ghost_span(),
                stats.wpm,
            ),
            _ => return,
        };
        if let Some(words) = words {
            self.restart();
            if let Game::Typing(test) = &mut self.game {
                test.words = words;
            }
            self.repeat = true;
        } else {
            self.quote_next = self.quote.clone();
            self.restart();
        }
        if let Some(points) = ghost {
            self.repeat_ghost = Some(RepeatGhost { points, chars, wpm });
        }
    }

    /// Reads the text's speed in the history, for the time left (`text_progress`).
    fn load_text_speed(&mut self) {
        self.text_speed = None;
        if let (Mode::Text, Some(source), Some(path)) = (self.mode, &self.text, &self.history_path)
            && let Ok((records, _)) = history::read_from(path)
        {
            self.text_speed = books::history_speed(&records, &source.name);
        }
    }

    /// Where the running text session stands: the book and, when it has some, the chapter.
    pub fn text_progress(&self, now: Instant) -> Option<TextProgress> {
        let (Mode::Text, Some(source), Game::Typing(test)) = (self.mode, &self.text, &self.game) else {
            return None;
        };
        let position = self.text_position()?.min(source.words.len());
        let speed = books::speed(self.text_speed, (test.live_wpm(now), test.elapsed(now)));
        let left = |end: usize| speed.map(|wpm| books::time_left(&source.words[position..end], wpm));
        let percent = |done: usize, total: usize| done * 100 / total.max(1);
        let chapter = self.has_chapters().then(|| {
            let i = source.chapter_at(position);
            let range = source.chapter_words(i);
            ChapterProgress {
                index: i,
                title: source.chapters[i].title.clone(),
                percent: percent(position - range.start, range.len()),
                left: left(range.end),
            }
        });
        Some(TextProgress {
            percent: percent(position, source.words.len()),
            left: left(source.words.len()),
            chapter,
        })
    }

    /// Reads the personal best the pace caret races, when `pace = "pb"`.
    fn load_pace(&mut self) {
        self.pace_pb = None;
        self.pace_ghost = None;
        if self.config.pace != Pace::Pb {
            return;
        }
        if let Some(path) = &self.history_path {
            // shortcut: reads the whole history at each restart; keep the bests in memory if it gets slow.
            if let Ok((records, _)) = history::read_from(path) {
                let best = stats::best_run(&records, &self.record_key());
                self.pace_pb = best.map(|r| r.wpm);
                self.pace_ghost = best.and_then(|r| r.ghost.clone());
            }
        }
    }

    /// The pace caret's speed for the current test, in wpm; `None` hides it. Zen has no
    /// target to pace along, stratagem rounds no words.
    pub fn pace_wpm(&self) -> Option<f64> {
        if matches!(self.mode, Mode::Zen | Mode::Stratagem) || self.config.pace == Pace::Off {
            return None;
        }
        if let Some(ghost) = &self.repeat_ghost {
            return Some(ghost.wpm);
        }
        match self.config.pace {
            Pace::Off => None,
            Pace::Pb => self.pace_pb,
            Pace::Wpm(n) => Some(n as f64),
        }
    }

    /// What the pace caret follows: a repeat's last run, the personal best's ghost when it has
    /// one, else a steady speed.
    pub fn racer(&self) -> Option<Racer<'_>> {
        let wpm = self.pace_wpm()?;
        if let Some(ghost) = &self.repeat_ghost {
            return Some(Racer::Ghost {
                points: &ghost.points,
                chars: ghost.chars,
            });
        }
        let Game::Typing(test) = &self.game else {
            return None;
        };
        Some(match (&self.config.pace, &self.pace_ghost) {
            (Pace::Pb, Some(ghost)) => Racer::Ghost {
                points: ghost,
                chars: test.text_len(),
            },
            _ => Racer::Wpm(wpm),
        })
    }

    /// What the pace caret races, for the typing panel's title: `pace 80`, `pace pb 92`,
    /// `ghost pb 92` when it replays the personal best, or `ghost last 87` for a repeat.
    pub fn pace_label(&self) -> Option<String> {
        let wpm = self.pace_wpm()?;
        if self.repeat_ghost.is_some() {
            return Some(format!("ghost last {wpm:.0}"));
        }
        Some(match self.racer()? {
            Racer::Ghost { .. } => format!("ghost pb {wpm:.0}"),
            _ if self.config.pace == Pace::Pb => format!("pace pb {wpm:.0}"),
            _ => format!("pace {wpm:.0}"),
        })
    }

    /// A record of the current test's settings, with no stats yet: what personal bests are keyed on.
    fn record_key(&self) -> Record {
        let mut record = Record {
            timestamp: 0,
            mode: self.mode.name().to_string(),
            mode_value: self.length,
            language: self.lang.clone(),
            wpm: 0.0,
            raw: 0.0,
            accuracy: 0.0,
            consistency: 0.0,
            correct_chars: 0,
            incorrect_chars: 0,
            duration: 0.0,
            punctuation: false,
            numbers: false,
            chapter: None,
            quote: None,
            ghost: None,
            block_errors: self.config.errors == Errors::Block
                && !matches!(self.mode, Mode::Zen | Mode::Stratagem),
            lazy: self.config.lazy && !matches!(self.mode, Mode::Zen | Mode::Stratagem),
            confidence: if self.mode == Mode::Stratagem {
                Confidence::Off
            } else {
                self.config.confidence
            },
            blind: self.config.blind && self.mode != Mode::Stratagem,
            min_wpm: if matches!(self.mode, Mode::Zen | Mode::Text | Mode::Stratagem) {
                0
            } else {
                self.config.min_wpm
            },
            min_acc: if matches!(self.mode, Mode::Zen | Mode::Text | Mode::Stratagem) {
                0
            } else {
                self.config.min_acc
            },
            failed: false,
            repeat: self.repeat,
        };
        match (self.mode, &self.text) {
            (m, _) if m.has_words() => {
                record.punctuation = self.extras.punctuation;
                record.numbers = self.extras.numbers;
            }
            (Mode::Quote, _) => {
                record.language = quotes::language(&self.lang).into();
                record.quote = self.quote.as_ref().map(|q| q.key.clone());
            }
            (Mode::Text, Some(source)) => {
                record.language = source.name.clone();
                record.chapter = (source.chapters.len() > 1).then(|| source.chapter_at(self.text_start));
            }
            _ => record.language = String::new(),
        }
        record
    }

    /// Config bar contents, in display order. Groups are told apart by variant.
    pub fn menu_items(&self) -> Vec<Item> {
        Mode::ALL
            .into_iter()
            .chain([Mode::Text])
            .map(Item::Mode)
            .chain(self.mode.lengths().iter().map(|&n| Item::Length(n)))
            .chain(
                [Toggle::Punctuation, Toggle::Numbers]
                    .into_iter()
                    .filter(|_| self.mode.has_words())
                    .map(Item::Toggle),
            )
            .chain((self.mode.has_words() || self.mode == Mode::Quote).then_some(Item::Lang))
            .chain((self.mode != Mode::Stratagem).then_some(Item::Keyboard))
            .collect()
    }

    pub fn is_selected(&self, item: &Item) -> bool {
        match item {
            Item::Mode(m) => *m == self.mode,
            Item::Length(n) => *n == self.length,
            Item::Toggle(Toggle::Punctuation) => self.extras.punctuation,
            Item::Toggle(Toggle::Numbers) => self.extras.numbers,
            Item::Lang => true,
            Item::Keyboard => self.guide != Guide::Off,
        }
    }

    fn select(&mut self, item: Item) {
        match item {
            // No text yet: pick a book first; opening it switches to text mode.
            Item::Mode(Mode::Text) if self.text.is_none() => {
                self.open_palette(PaletteList::Books);
                return;
            }
            Item::Mode(m) if m != self.mode => (self.mode, self.length) = (m, self.default_length(m)),
            Item::Mode(_) => {}
            Item::Length(n) => self.length = n,
            Item::Toggle(Toggle::Punctuation) => self.extras.punctuation ^= true,
            Item::Toggle(Toggle::Numbers) => self.extras.numbers ^= true,
            Item::Keyboard => {
                // Display only: keep the running test. Picking a layout also turns the guide on.
                self.layout = (self.layout + 1) % LAYOUTS.len();
                if self.guide == Guide::Off {
                    self.guide = Guide::Both;
                }
                return;
            }
            Item::Lang if self.mode == Mode::Quote => {
                // Quote languages are also built-in word lists, so `lang` stays a valid list.
                let langs: Vec<&str> = quotes::languages().collect();
                let current = quotes::language(&self.lang);
                let next = langs
                    .iter()
                    .position(|l| *l == current)
                    .map_or(0, |i| (i + 1) % langs.len());
                match words::load(langs[next], self.words_dir.as_deref()) {
                    Ok(list) => (self.lang, self.list) = (langs[next].to_string(), list),
                    Err(e) => {
                        self.error = Some(e);
                        return;
                    }
                }
            }
            Item::Lang => {
                let next = self
                    .langs
                    .iter()
                    .position(|l| *l == self.lang)
                    .map_or(0, |i| (i + 1) % self.langs.len());
                let l = self.langs[next].clone();
                match words::load(&l, self.words_dir.as_deref()) {
                    Ok(list) => (self.lang, self.list) = (l, list),
                    Err(e) => {
                        self.error = Some(e);
                        return;
                    }
                }
            }
        }
        self.restart();
    }

    /// Words of the text typed so far, this session included (the current word isn't, until done).
    pub fn text_position(&self) -> Option<usize> {
        let (Mode::Text, Game::Typing(test)) = (self.mode, &self.game) else {
            return None;
        };
        let last = test.typed.len() - 1;
        let done = last + usize::from(test.finished() && test.typed[last] == test.words[last]);
        Some(self.text_start + done)
    }

    fn open_settings(&mut self, cursor: usize, editing: Option<String>) {
        self.config_read_only = self.config_path.as_deref().is_some_and(settings::is_read_only);
        self.settings = Some(SettingsView { cursor, editing });
    }

    /// Text mode: the next session starts at the beginning of the text.
    fn text_from_start(&mut self) {
        self.text_next = Some(0);
        self.store_text_position(0);
        self.restart();
    }

    /// The `.epub` and `.txt` files in `books_dir`, by name.
    fn book_files(&self) -> Vec<PathBuf> {
        let Some(entries) = self.config.books_dir().and_then(|d| std::fs::read_dir(d).ok()) else {
            return Vec::new();
        };
        let mut files: Vec<PathBuf> = entries
            .filter_map(|e| Some(e.ok()?.path()))
            .filter(|p| {
                p.extension()
                    .and_then(|e| e.to_str())
                    .is_some_and(|e| e.eq_ignore_ascii_case("epub") || e.eq_ignore_ascii_case("txt"))
            })
            .collect();
        files.sort();
        files
    }

    /// Every palette entry of the current list, in their natural order.
    pub fn palette_entries(&self) -> Vec<PaletteEntry> {
        let entry = |label: String, hint: String, command| PaletteEntry { label, hint, command };
        let current = |is: bool| if is { "current".to_string() } else { String::new() };
        let c = &self.config;
        let Some(view) = &self.palette else {
            return Vec::new();
        };
        match &view.list {
            PaletteList::Main => {}
            PaletteList::Choices(field) => {
                let now = settings::value(c, *field);
                return settings::choices(c, *field, &self.langs)
                    .into_iter()
                    .map(|v| entry(v.clone(), current(v == now), Command::Set(*field, v)))
                    .collect();
            }
            PaletteList::Books => {
                return self
                    .book_files()
                    .into_iter()
                    .map(|p| {
                        let name = p
                            .file_stem()
                            .map(|s| s.to_string_lossy().into_owned())
                            .unwrap_or_default();
                        let ext = p
                            .extension()
                            .map(|s| s.to_string_lossy().to_lowercase())
                            .unwrap_or_default();
                        entry(name, ext, Command::Open(p))
                    })
                    .collect();
            }
            PaletteList::Quotes(lang) => {
                let lang = Self::quote_lang(*lang);
                return quotes::load(lang)
                    .into_iter()
                    .map(|q| {
                        let author = q.source.split(',').next().unwrap_or_default();
                        let hint = format!("{author} · {}", q.length().name());
                        entry(q.preview(QUOTE_PREVIEW), hint, Command::Quote(lang.into(), q.key))
                    })
                    .collect();
            }
            PaletteList::Gutenberg(search) => {
                let query = view.query.trim();
                let lang = match GUTENBERG_LANGS[search.lang] {
                    "" => "any language".to_string(),
                    l => l.to_string(),
                };
                let mut out = Vec::new();
                if !query.is_empty() && search.searched.as_deref() != Some(query) {
                    out.push(entry(
                        format!("search \"{query}\""),
                        lang,
                        Command::Search(query.into()),
                    ));
                }
                out.extend(search.results.iter().map(|h| {
                    let title = gutenberg::bare_title(&h.title);
                    let label = match h.author.as_str() {
                        "" => title.to_string(),
                        a => format!("{title} — {a}"),
                    };
                    entry(label, h.id.to_string(), Command::Download(h.id))
                }));
                return out;
            }
        }
        let mut out = Vec::new();
        // Text mode without a text opens the book list first (`select`).
        for m in Mode::ALL.into_iter().chain([Mode::Text]) {
            out.push(entry(
                format!("mode {}", m.name()),
                current(m == self.mode),
                Command::Mode(m),
            ));
        }
        for &n in self.mode.lengths() {
            let label = format!("{} {}", self.mode.name(), self.mode.length_label(n));
            out.push(entry(label, current(n == self.length), Command::Length(n)));
        }
        out.push(entry("restart".into(), "tab".into(), Command::Restart));
        if self.has_chapters() {
            out.push(entry("chapters".into(), "c".into(), Command::Chapters));
        }
        if self.mode == Mode::Text {
            out.push(entry(
                "back to the start of the text".into(),
                "0".into(),
                Command::TextStart,
            ));
        }
        out.push(entry(
            "quote…".into(),
            quotes::language(&self.lang).into(),
            Command::Quotes,
        ));
        let books = c.books_dir().map(|d| settings::tilde(&d)).unwrap_or_default();
        out.push(entry("open book…".into(), books, Command::Books));
        out.push(entry(
            "search gutenberg…".into(),
            "free books".into(),
            Command::Gutenberg,
        ));
        // Startup mode and lengths are in the settings screen; the palette changes the running ones.
        for f in settings::fields().filter(|f| !matches!(f, Field::Mode | Field::Time | Field::Words)) {
            let value = settings::value(c, f);
            let choices = settings::choices(c, f, &self.langs);
            out.push(match () {
                _ if f.is_text() => entry(format!("{}…", f.key()), value, Command::Edit(f)),
                _ if choices == ["off", "on"] => entry(f.key().into(), value, Command::Flip(f)),
                _ => entry(format!("{}…", f.key()), value, Command::Choose(f)),
            });
        }
        out.push(entry("settings".into(), ",".into(), Command::Settings));
        out.push(entry("help".into(), "?".into(), Command::Help));
        out.push(entry("quit".into(), "q".into(), Command::Quit));
        out
    }

    /// The entries matching the query, best first (recent ones first for an empty main query).
    pub fn palette_matches(&self) -> Vec<PaletteEntry> {
        let Some(view) = &self.palette else {
            return Vec::new();
        };
        let entries = self.palette_entries();
        let labels: Vec<&str> = entries.iter().map(|e| e.label.as_str()).collect();
        let empty = view.query.trim().is_empty();
        let order = match &view.list {
            // The query is what gets searched, not a filter.
            PaletteList::Gutenberg(_) => (0..entries.len()).collect(),
            PaletteList::Main if empty => palette::recent_first(&labels, &self.recent),
            // Words anywhere in the quote or its source, not only in the preview shown.
            PaletteList::Quotes(lang) => quotes::search(&quotes::load(Self::quote_lang(*lang)), &view.query),
            _ if empty => (0..entries.len()).collect(),
            _ => palette::filter(&labels, &view.query),
        };
        order.into_iter().map(|i| entries[i].clone()).collect()
    }

    /// Opens a palette list; a choice list starts on its current value.
    fn open_palette(&mut self, list: PaletteList) {
        let status = match list {
            PaletteList::Books => Some(match self.config.books_dir() {
                Some(dir) => format!("books in {} (books_dir)", settings::tilde(&dir)),
                None => "no books folder: set books_dir".into(),
            }),
            PaletteList::Gutenberg(_) => Some("type a title or an author · tab: language".into()),
            PaletteList::Quotes(_) => Some("type words or an author · tab: language".into()),
            _ => None,
        };
        let choices = matches!(list, PaletteList::Choices(_));
        self.palette = Some(PaletteView {
            query: String::new(),
            cursor: 0,
            list,
            status,
        });
        if choices
            && let Some(cursor) = self.palette_matches().iter().position(|e| e.hint == "current")
            && let Some(view) = &mut self.palette
        {
            view.cursor = cursor;
        }
    }

    /// A quote language by its index in `quotes::languages()`.
    pub fn quote_lang(i: usize) -> &'static str {
        quotes::languages().nth(i).unwrap_or("english")
    }

    /// Types the quote with that key: switches to quote mode and to its language, and to the
    /// "all" length when the current filter wouldn't hold it, so the record stays truthful.
    fn type_quote(&mut self, lang: &str, key: &str) {
        let Some(quote) = quotes::load(lang).into_iter().find(|q| q.key == key) else {
            return;
        };
        if quotes::language(&self.lang) != lang {
            match words::load(lang, self.words_dir.as_deref()) {
                Ok(list) => (self.lang, self.list) = (lang.to_string(), list),
                Err(e) => {
                    self.error = Some(e);
                    return;
                }
            }
        }
        if self.mode != Mode::Quote {
            (self.mode, self.length) = (Mode::Quote, self.default_length(Mode::Quote));
        }
        if !quotes::Length::from_value(self.length).fits(&quote) {
            self.length = 0;
        }
        self.quote_next = Some(quote);
        self.restart();
    }

    /// The Gutenberg search, in the language of the current word list when it has one.
    fn gutenberg_search(&self) -> GutenbergSearch {
        let code = match self.lang.split('_').next().unwrap_or_default() {
            "english" => "en",
            "french" => "fr",
            "german" => "de",
            "spanish" => "es",
            "italian" => "it",
            "portuguese" => "pt",
            _ => "",
        };
        GutenbergSearch {
            lang: GUTENBERG_LANGS.iter().position(|l| *l == code).unwrap_or(0),
            ..GutenbergSearch::default()
        }
    }

    fn palette_status(&mut self, status: String) {
        if let Some(view) = &mut self.palette {
            view.status = Some(status);
        }
    }

    /// Runs `work` on a thread; `tick` hands its result to `job_done`.
    fn start_job(&mut self, work: impl FnOnce() -> JobDone + Send + 'static) {
        let (tx, rx) = mpsc::channel();
        self.job = Some(rx);
        #[cfg(not(test))]
        std::thread::spawn(move || {
            let _ = tx.send(work());
        });
        // Tests never touch the network: they hand results to `job_done` themselves.
        #[cfg(test)]
        drop((tx, work));
    }

    /// A background search or download finished.
    pub fn job_done(&mut self, done: JobDone) {
        match done {
            JobDone::Search { query, result } => {
                let Some(view) = &mut self.palette else { return };
                let PaletteList::Gutenberg(search) = &mut view.list else {
                    return;
                };
                view.status = Some(match result {
                    Ok(hits) => {
                        let status = match hits.len() {
                            0 => "no books found".to_string(),
                            n => format!("{n} books · enter downloads one into books_dir"),
                        };
                        (search.searched, search.results, view.cursor) = (Some(query), hits, 0);
                        status
                    }
                    Err(e) => e,
                });
            }
            JobDone::Download(result) => match result.and_then(|path| text::load(&path)) {
                Ok(source) => {
                    self.palette = None;
                    self.menu = None;
                    self.load_text(source);
                }
                Err(e) => self.palette_status(e),
            },
        }
    }

    /// Theme and colors lists preview the entry under the cursor; other lists show the config.
    fn palette_preview(&mut self) {
        let mut config = self.config.clone();
        if let Some(view) = &self.palette
            && let PaletteList::Choices(field @ (Field::Theme | Field::Colors)) = view.list
            && let Some(Command::Set(_, v)) =
                self.palette_matches().get(view.cursor).map(|e| e.command.clone())
        {
            settings::set(&mut config, field, &v);
        }
        if let Ok(theme) = config.theme() {
            self.theme = theme;
        }
    }

    /// Back to the main list, or closed from it; what a list was waiting for is dropped.
    fn palette_back(&mut self) {
        self.job = None;
        match self.palette.as_ref().map(|v| &v.list) {
            Some(PaletteList::Main) | None => self.palette = None,
            Some(_) => self.open_palette(PaletteList::Main),
        }
    }

    /// Returns true when the app should quit.
    fn palette_key(&mut self, key: KeyEvent) -> bool {
        let matches = self.palette_matches();
        let Some(view) = &mut self.palette else {
            return false;
        };
        let last = matches.len().saturating_sub(1);
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        match key.code {
            KeyCode::Esc => self.palette_back(),
            KeyCode::Backspace if view.query.is_empty() => self.palette_back(),
            KeyCode::Backspace => {
                view.query.pop();
                view.cursor = 0;
            }
            KeyCode::Tab | KeyCode::BackTab if matches!(view.list, PaletteList::Gutenberg(_)) => {
                if let PaletteList::Gutenberg(search) = &mut view.list {
                    let n = GUTENBERG_LANGS.len();
                    let step = if key.code == KeyCode::Tab { 1 } else { n - 1 };
                    *search = GutenbergSearch {
                        lang: (search.lang + step) % n,
                        ..GutenbergSearch::default()
                    };
                    view.cursor = 0;
                }
            }
            KeyCode::Tab | KeyCode::BackTab if matches!(view.list, PaletteList::Quotes(_)) => {
                if let PaletteList::Quotes(lang) = &mut view.list {
                    let n = quotes::languages().count();
                    let step = if key.code == KeyCode::Tab { 1 } else { n - 1 };
                    *lang = (*lang + step) % n;
                    view.cursor = 0;
                }
            }
            KeyCode::Down | KeyCode::Tab => view.cursor = (view.cursor + 1).min(last),
            KeyCode::Char('n') if ctrl => view.cursor = (view.cursor + 1).min(last),
            KeyCode::Up | KeyCode::BackTab => view.cursor = view.cursor.saturating_sub(1),
            KeyCode::Char('p') if ctrl => view.cursor = view.cursor.saturating_sub(1),
            // One search or download at a time.
            KeyCode::Enter if self.job.is_some() => {}
            KeyCode::Enter => {
                if let Some(entry) = matches.get(view.cursor).cloned() {
                    return self.run_command(entry);
                }
            }
            KeyCode::Char(c) if !ctrl => {
                view.query.push(c);
                view.cursor = 0;
            }
            _ => {}
        }
        self.palette_preview();
        false
    }

    /// Runs a palette entry. Returns true when the app should quit.
    fn run_command(&mut self, entry: PaletteEntry) -> bool {
        if self.palette.as_ref().is_some_and(|v| v.list == PaletteList::Main) {
            palette::remember(&mut self.recent, &entry.label, RECENT);
        }
        let stays_open = matches!(
            entry.command,
            Command::Choose(_)
                | Command::Books
                | Command::Gutenberg
                | Command::Quotes
                | Command::Search(_)
                | Command::Download(_)
        );
        if !stays_open {
            self.palette = None;
        }
        let back_to_typing = |app: &mut App| app.menu = None;
        match entry.command {
            Command::Mode(m) => {
                self.select(Item::Mode(m));
                back_to_typing(self);
            }
            Command::Length(n) => {
                self.select(Item::Length(n));
                back_to_typing(self);
            }
            Command::Restart => {
                self.restart();
                back_to_typing(self);
            }
            Command::Chapters => self.open_chapters(),
            Command::TextStart => {
                self.text_from_start();
                back_to_typing(self);
            }
            Command::Settings => self.open_settings(0, None),
            Command::Help => self.help = true,
            Command::Quit => return true,
            Command::Choose(f) => {
                self.open_palette(PaletteList::Choices(f));
                self.palette_preview();
            }
            Command::Flip(f) => {
                let flipped = if settings::value(&self.config, f) == "on" {
                    "off"
                } else {
                    "on"
                };
                if settings::set(&mut self.config, f, flipped) {
                    self.apply_setting(f);
                }
                back_to_typing(self);
            }
            Command::Set(f, v) => {
                if settings::set(&mut self.config, f, &v) {
                    self.apply_setting(f);
                }
                back_to_typing(self);
            }
            Command::Edit(f) => {
                let cursor = settings::fields().position(|x| x == f).unwrap_or(0);
                self.open_settings(cursor, Some(settings::text_value(&self.config, f)));
            }
            Command::Books => self.open_palette(PaletteList::Books),
            Command::Quotes => {
                let current = quotes::language(&self.lang);
                let lang = quotes::languages().position(|l| l == current).unwrap_or(0);
                self.open_palette(PaletteList::Quotes(lang));
            }
            Command::Quote(lang, key) => {
                self.type_quote(&lang, &key);
                back_to_typing(self);
            }
            Command::Gutenberg => self.open_palette(PaletteList::Gutenberg(self.gutenberg_search())),
            Command::Open(path) => match text::load(&path) {
                Ok(source) => {
                    self.load_text(source);
                    back_to_typing(self);
                }
                Err(e) => self.error = Some(e),
            },
            Command::Search(query) => {
                let lang = match self.palette.as_ref().map(|v| &v.list) {
                    Some(PaletteList::Gutenberg(s)) => GUTENBERG_LANGS[s.lang],
                    _ => "",
                };
                self.palette_status(format!("searching \"{query}\"…"));
                self.start_job(move || JobDone::Search {
                    result: gutenberg::search(&query, (!lang.is_empty()).then_some(lang)),
                    query,
                });
            }
            Command::Download(id) => match self.config.books_dir() {
                Some(dir) => {
                    self.palette_status(format!("downloading book {id} into {}…", settings::tilde(&dir)));
                    self.start_job(move || JobDone::Download(gutenberg::download(id, &dir)));
                }
                None => self.palette_status("no books folder: set books_dir".into()),
            },
        }
        false
    }

    /// Text mode on a book with more than one chapter.
    pub fn has_chapters(&self) -> bool {
        self.mode == Mode::Text && self.text.as_ref().is_some_and(|s| s.chapters.len() > 1)
    }

    /// The chapter being typed, from 0, in text mode.
    pub fn current_chapter(&self) -> Option<usize> {
        Some(self.text.as_ref()?.chapter_at(self.text_position()?))
    }

    fn open_chapters(&mut self) {
        let Some(source) = &self.text else { return };
        let records = match &self.history_path {
            Some(path) => history::read_from(path).map(|(r, _)| r).unwrap_or_default(),
            None => Vec::new(),
        };
        self.chapters = Some(ChapterView {
            cursor: self.current_chapter().unwrap_or(0),
            stats: books::chapter_stats(&records, &source.name, source.chapters.len()),
        });
    }

    fn chapters_key(&mut self, key: KeyEvent) {
        let (Some(view), Some(source)) = (&mut self.chapters, &self.text) else {
            return;
        };
        let last = source.chapters.len() - 1;
        let vim = self.config.vim_mode;
        match key.code {
            KeyCode::Esc | KeyCode::Char('c') | KeyCode::Char('q') => self.chapters = None,
            KeyCode::Down => view.cursor = (view.cursor + 1).min(last),
            KeyCode::Up => view.cursor = view.cursor.saturating_sub(1),
            KeyCode::Char('j') if vim => view.cursor = (view.cursor + 1).min(last),
            KeyCode::Char('k') if vim => view.cursor = view.cursor.saturating_sub(1),
            KeyCode::Char('g') => view.cursor = 0,
            KeyCode::Char('G') => view.cursor = last,
            KeyCode::Enter => {
                // Jump: the next session starts at this chapter, saved like any position.
                let start = source.chapters[view.cursor].start;
                self.chapters = None;
                self.menu = None;
                self.text_next = Some(start);
                self.store_text_position(start);
                self.restart();
            }
            _ => {}
        }
    }

    /// Words of the running test that start a paragraph of the text (none outside text mode).
    /// The words just before a text session's start, already typed in an earlier one, shown
    /// above it for context; with the indexes in them where a paragraph starts.
    pub fn text_context(&self) -> (&[String], Vec<usize>) {
        let (Mode::Text, Some(source)) = (self.mode, &self.text) else {
            return (&[], Vec::new());
        };
        let end = self.text_start.min(source.words.len());
        let start = end.saturating_sub(TEXT_CONTEXT);
        let breaks = source
            .paragraphs
            .iter()
            .filter(|&&p| p > start && p < end)
            .map(|p| p - start)
            .collect();
        (&source.words[start..end], breaks)
    }

    /// Titles shown among the running session's words, as (index in the test's words, title);
    /// the text's last ones (`THE END`) at the end, once the session reaches it.
    pub fn text_asides(&self) -> Vec<(usize, &text::Aside)> {
        let (Mode::Text, Some(source), Game::Typing(test)) = (self.mode, &self.text, &self.game) else {
            return Vec::new();
        };
        let end = self.text_start + test.words.len();
        let last = if end >= source.words.len() { end } else { end - 1 };
        source
            .asides
            .iter()
            .filter(|a| a.at >= self.text_start && a.at <= last)
            .map(|a| (a.at - self.text_start, a))
            .collect()
    }

    pub fn paragraph_breaks(&self) -> Vec<usize> {
        let (Mode::Text, Some(source), Game::Typing(test)) = (self.mode, &self.text, &self.game) else {
            return Vec::new();
        };
        let end = self.text_start + test.words.len();
        source
            .paragraphs
            .iter()
            .filter(|&&p| p > self.text_start && p < end)
            .map(|p| p - self.text_start)
            .collect()
    }

    /// Saves how far a running text session got, when `text_resume` is on: for quitting mid-text.
    pub fn save_text_progress(&mut self) {
        if self.game.started()
            && !self.game.finished()
            && let Some(position) = self.text_position()
        {
            self.store_text_position(position);
        }
    }

    fn store_text_position(&mut self, position: usize) {
        let (Some(path), Some(source), true) = (&self.books_path, &self.text, self.config.text_resume) else {
            return;
        };
        let entry = books::Entry {
            name: source.name.clone(),
            position,
            words: source.words.len(),
        };
        if let Err(e) = books::save(path, &source.key, entry) {
            self.error = Some(format!("reading position not saved: {e}"));
        }
    }

    fn menu_key(&mut self, key: KeyEvent, cursor: usize) -> bool {
        let last = self.menu_items().len() - 1;
        match key.code {
            KeyCode::Esc => self.menu = None,
            KeyCode::Char('q') => return true,
            KeyCode::Char('?') => self.help = true,
            KeyCode::Char('H') => self.guide = self.guide.next(),
            KeyCode::Char('c') if self.has_chapters() => self.open_chapters(),
            KeyCode::Char('0') if self.mode == Mode::Text => self.text_from_start(),
            KeyCode::Char(':') => self.open_palette(PaletteList::Main),
            KeyCode::Left => self.menu = Some(cursor.saturating_sub(1)),
            KeyCode::Right => self.menu = Some((cursor + 1).min(last)),
            KeyCode::Char('h') if self.config.vim_mode => self.menu = Some(cursor.saturating_sub(1)),
            KeyCode::Char('l') if self.config.vim_mode => self.menu = Some((cursor + 1).min(last)),
            KeyCode::Char(',') => self.open_settings(0, None),
            KeyCode::Enter | KeyCode::Char(' ') => {
                self.select(self.menu_items()[cursor].clone());
                // The item list can shrink or grow after a mode change.
                self.menu = Some(cursor.min(self.menu_items().len() - 1));
            }
            _ => {}
        }
        false
    }

    fn settings_key(&mut self, key: KeyEvent) {
        let Some(view) = &mut self.settings else {
            return;
        };
        let fields: Vec<Field> = settings::fields().collect();
        let field = fields[view.cursor];
        if let Some(text) = &mut view.editing {
            match key.code {
                KeyCode::Esc => view.editing = None,
                KeyCode::Enter => {
                    let text = view.editing.take().unwrap_or_default();
                    settings::set_text(&mut self.config, field, &text);
                    self.apply_setting(field);
                }
                KeyCode::Backspace => {
                    text.pop();
                }
                KeyCode::Char(c) => text.push(c),
                _ => {}
            }
            return;
        }
        let vim = self.config.vim_mode;
        let step = match key.code {
            KeyCode::Esc | KeyCode::Char(',') => {
                self.settings = None;
                return;
            }
            KeyCode::Up => -1,
            KeyCode::Char('k') if vim => -1,
            KeyCode::Down => 1,
            KeyCode::Char('j') if vim => 1,
            KeyCode::Left => -1,
            KeyCode::Char('h') if vim => -1,
            KeyCode::Right | KeyCode::Enter | KeyCode::Char(' ') => 1,
            KeyCode::Char('l') if vim => 1,
            _ => return,
        };
        let moving = matches!(key.code, KeyCode::Up | KeyCode::Down | KeyCode::Char('j' | 'k'));
        if moving {
            view.cursor = view.cursor.saturating_add_signed(step).min(fields.len() - 1);
        } else if field.is_text() {
            if key.code == KeyCode::Enter {
                view.editing = Some(settings::text_value(&self.config, field));
            }
        } else if settings::cycle(&mut self.config, field, step, &self.langs) {
            self.apply_setting(field);
        }
    }

    /// Makes a changed setting take effect now, then saves it.
    fn apply_setting(&mut self, field: Field) {
        let c = &self.config;
        match field {
            Field::Mode => {
                (self.mode, self.length) = (c.mode, self.default_length(c.mode));
                self.restart();
            }
            Field::Time | Field::Words => {
                if self.default_length(self.mode) != self.length {
                    self.length = self.default_length(self.mode);
                    self.restart();
                }
            }
            Field::Lang => match words::load(&c.lang, self.words_dir.as_deref()) {
                Ok(list) => {
                    (self.lang, self.list) = (c.lang.clone(), list);
                    self.restart();
                }
                Err(e) => {
                    self.config.lang = self.lang.clone();
                    self.error = Some(e);
                    return;
                }
            },
            Field::Punctuation | Field::Numbers => {
                self.extras = Extras {
                    punctuation: c.punctuation,
                    numbers: c.numbers,
                };
                self.restart();
            }
            Field::Layout => self.layout = Layout::by_name(&c.layout).unwrap_or(0),
            Field::Guide => self.guide = c.guide,
            Field::Pace => self.load_pace(),
            // Records and personal bests are kept apart by these settings: a new test.
            Field::Errors
            | Field::Lazy
            | Field::Confidence
            | Field::Blind
            | Field::MinWpm
            | Field::MinAcc => self.restart(),
            // Read from the config at each draw.
            // Read when a text is loaded.
            Field::TextResume
            | Field::VimMode
            | Field::LineWidth
            | Field::Lines
            | Field::LineSpacing
            | Field::LiveStats
            | Field::Caret
            | Field::BigDigits => {}
            Field::Theme | Field::Colors => match c.theme() {
                Ok(t) => self.theme = t,
                Err(e) => {
                    self.error = Some(e);
                    return;
                }
            },
            // Read when downloading.
            Field::BooksDir => {}
            Field::WordsDir => {
                self.words_dir = c.words_dir();
                self.langs = words::available(self.words_dir.as_deref());
            }
        }
        if let Some(path) = &self.config_path {
            match settings::save(path, &self.config, field) {
                Ok(()) => self.error = None,
                Err(SaveError::ReadOnly) => {
                    self.config_read_only = true;
                    self.unsaved = Some(settings::line(&self.config, field));
                }
                Err(SaveError::Other(e)) => self.error = Some(e),
            }
        }
    }

    /// Returns true when the app should quit.
    pub fn on_key(&mut self, key: KeyEvent, now: Instant) -> bool {
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        if ctrl && key.code == KeyCode::Char('c') {
            return true;
        }
        if self.help {
            // Any key closes the help.
            self.help = false;
            return false;
        }
        if self.palette.is_some() {
            return self.palette_key(key);
        }
        if self.settings.is_some() {
            self.settings_key(key);
            return false;
        }
        if self.chapters.is_some() {
            self.chapters_key(key);
            return false;
        }
        if let Some(cursor) = self.menu {
            return self.menu_key(key, cursor);
        }
        match key.code {
            // Zen has no end of its own: esc finishes it, results and all.
            KeyCode::Esc if self.mode.ends_on_esc() && self.game.started() && !self.game.finished() => {
                if let Game::Typing(test) = &mut self.game {
                    test.finish(now);
                }
            }
            KeyCode::Esc => {
                // Leaving a running test for the menu abandons it.
                if self.game.started() && !self.game.finished() {
                    self.restart();
                }
                self.menu = Some(0);
            }
            KeyCode::Tab => self.restart(),
            KeyCode::Char('r') if !ctrl && self.can_repeat() => self.repeat(now),
            // Ctrl+Backspace reaches us as Ctrl+H or Ctrl+Backspace depending on the terminal; Alt+Backspace and Ctrl+W like a shell.
            KeyCode::Backspace | KeyCode::Char('h' | 'w')
                if ctrl || key.modifiers.contains(KeyModifiers::ALT) && key.code == KeyCode::Backspace =>
            {
                if let (Screen::Playing, Game::Typing(test)) = (&self.screen, &mut self.game) {
                    test.delete_word();
                }
            }
            _ if !matches!(self.screen, Screen::Playing) || ctrl => {}
            code => match &mut self.game {
                Game::Typing(test) => match code {
                    KeyCode::Backspace => test.backspace(),
                    KeyCode::Char(c) => {
                        test.type_char(c, now);
                        if self.mode == Mode::Time && test.words.len() - test.typed.len() < TIME_MODE_BUFFER {
                            let prev = test.words.last().map(String::as_str);
                            let more = new_words(&self.list, self.extras, &self.lang, TIME_MODE_BUFFER, prev);
                            test.words.extend(more);
                        }
                        if let (Mode::Text, Some(source)) = (self.mode, &self.text)
                            && test.words.len() - test.typed.len() < TIME_MODE_BUFFER
                        {
                            let from = self.text_start + test.words.len();
                            let next = source.words.iter().skip(from).take(TIME_MODE_BUFFER);
                            test.words.extend(next.cloned());
                        }
                    }
                    _ => {}
                },
                Game::Stratagem(drill) => {
                    if let Some(dir) = direction(code, self.config.vim_mode) {
                        drill.input(dir, now);
                    }
                }
            },
        }
        self.finish_if_done(now);
        false
    }

    pub fn tick(&mut self, now: Instant) {
        if let Some(job) = &self.job {
            match job.try_recv() {
                Ok(done) => {
                    self.job = None;
                    self.job_done(done);
                }
                Err(mpsc::TryRecvError::Disconnected) => self.job = None,
                Err(mpsc::TryRecvError::Empty) => {}
            }
        }
        match &mut self.game {
            Game::Typing(t) => {
                t.tick(now);
            }
            Game::Stratagem(d) => d.tick(now),
        }
        self.finish_if_done(now);
    }

    fn finish_if_done(&mut self, now: Instant) {
        if !matches!(self.screen, Screen::Playing) || !self.game.finished() {
            return;
        }
        let mut record = Record {
            timestamp: SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map_or(0, |d| d.as_secs()),
            ..self.record_key()
        };
        self.screen = match &self.game {
            Game::Typing(test) => {
                let s = test.stats(now);
                record.failed = s.failure.is_some();
                record.wpm = s.wpm;
                record.raw = s.raw;
                record.accuracy = s.accuracy;
                record.consistency = s.consistency;
                record.correct_chars = s.correct_chars;
                // Extras counted as incorrect, as in records written before they were split.
                record.incorrect_chars = s.incorrect_chars + s.extra_chars;
                record.duration = s.duration;
                self.session_time += s.duration;
                if self.mode == Mode::Quote {
                    record.ghost = test.ghost(now);
                }
                Screen::Results(s)
            }
            Game::Stratagem(drill) => {
                let s = drill.stats(now);
                // See Record docs for how stratagem rounds map onto these fields.
                record.language = String::new();
                record.wpm = s.per_minute;
                record.raw = s.inputs_per_minute;
                record.accuracy = s.accuracy;
                record.correct_chars = s.completed;
                record.incorrect_chars = s.errors as usize;
                record.duration = s.duration;
                self.session_time += s.duration;
                Screen::StratagemResults(s)
            }
        };
        self.pb = None;
        if let Some(path) = &self.history_path {
            // shortcut: reads the whole history at each run's end; keep the bests in memory if it gets slow.
            if let Ok((previous, _)) = history::read_from(path) {
                self.pb = stats::compare(&previous, &record);
            }
            self.error = history::append(path, &record)
                .err()
                .map(|e| format!("history not saved: {e}"));
        }
        // The next session (tab) goes on from here; a finished text starts over.
        if let (Some(position), Some(source)) = (self.text_position(), &self.text) {
            let next = position % source.words.len();
            self.store_text_position(next);
            self.text_next = Some(next);
        }
    }
}

/// `n` random words (or a few more, see `words::decorate`), following `prev`.
fn new_words(list: &[String], extras: Extras, lang: &str, n: usize, prev: Option<&str>) -> Vec<String> {
    let picked = words::pick(list, n);
    crate::with_rng(|rng| words::decorate(picked, prev, extras, lang, rng))
}

/// Arrow keys, plus hjkl in vim mode.
fn direction(code: KeyCode, vim: bool) -> Option<Dir> {
    match code {
        KeyCode::Up => Some(Dir::Up),
        KeyCode::Down => Some(Dir::Down),
        KeyCode::Left => Some(Dir::Left),
        KeyCode::Right => Some(Dir::Right),
        KeyCode::Char('k') if vim => Some(Dir::Up),
        KeyCode::Char('j') if vim => Some(Dir::Down),
        KeyCode::Char('h') if vim => Some(Dir::Left),
        KeyCode::Char('l') if vim => Some(Dir::Right),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::Colors;
    use ratatui::crossterm::event::KeyEvent;

    fn press(app: &mut App, code: KeyCode) -> bool {
        app.on_key(KeyEvent::from(code), Instant::now())
    }

    fn app(mode: Mode, length: u64) -> App {
        let (time, words) = match mode {
            Mode::Words => (30, length),
            _ => (length, 25),
        };
        let config = Config {
            mode,
            time,
            words,
            ..Config::default()
        };
        App::new(&config).unwrap()
    }

    #[test]
    fn menu_switches_mode_and_length() {
        let mut app = app(Mode::Time, 30);
        press(&mut app, KeyCode::Esc);
        assert_eq!(app.menu, Some(0));
        // Cursor to "words", select it: defaults to 25 words.
        press(&mut app, KeyCode::Char('l'));
        press(&mut app, KeyCode::Enter);
        assert_eq!((app.mode, app.length), (Mode::Words, 25));
        let Game::Typing(test) = &app.game else { panic!() };
        assert_eq!(test.words.len(), 25);
        // Skip "quote", "zen", "stratagem" and "text", then the first word count.
        for _ in 0..5 {
            press(&mut app, KeyCode::Right);
        }
        press(&mut app, KeyCode::Char(' '));
        assert_eq!(app.length, 10);
        // H cycles the guide; the last item cycles the layout and shows it, without restarting.
        press(&mut app, KeyCode::Char('H'));
        assert_eq!(app.guide, Guide::Both);
        for _ in 0..3 {
            press(&mut app, KeyCode::Char('H'));
        }
        assert_eq!(app.guide, Guide::Off);
        for _ in 0..20 {
            press(&mut app, KeyCode::Right);
        }
        press(&mut app, KeyCode::Enter);
        assert_eq!((app.layout, app.guide), (1, Guide::Both));
        // The item before it cycles the word list.
        press(&mut app, KeyCode::Left);
        press(&mut app, KeyCode::Enter);
        assert_eq!(app.lang, "english_1k");
        // ? opens the help, any key closes it without acting.
        press(&mut app, KeyCode::Char('?'));
        assert!(app.help);
        assert!(!press(&mut app, KeyCode::Char('q')));
        assert!(!app.help);
        // Esc closes the menu, q is then typed, not quit.
        press(&mut app, KeyCode::Esc);
        assert!(!press(&mut app, KeyCode::Char('q')));
        let Game::Typing(test) = &app.game else { panic!() };
        assert_eq!(test.typed[0], "q");
    }

    #[test]
    fn toggles_add_punctuation_and_numbers() {
        let mut app = app(Mode::Words, 100);
        let typing = |app: &App| match &app.game {
            Game::Typing(t) => t.words.clone(),
            Game::Stratagem(_) => panic!(),
        };
        assert!(typing(&app).iter().all(|w| w.chars().all(char::is_lowercase)));
        // Cursor to the first toggle: 6 modes, 4 lengths.
        press(&mut app, KeyCode::Esc);
        for _ in 0..10 {
            press(&mut app, KeyCode::Right);
        }
        assert_eq!(app.menu_items()[10], Item::Toggle(Toggle::Punctuation));
        press(&mut app, KeyCode::Enter);
        press(&mut app, KeyCode::Right);
        press(&mut app, KeyCode::Enter);
        assert_eq!(
            app.extras,
            Extras {
                punctuation: true,
                numbers: true
            }
        );
        let words = typing(&app);
        assert_eq!(words.len(), 100);
        assert!(
            words[0]
                .trim_start_matches(['"', '('])
                .starts_with(|c: char| c.is_uppercase() || c.is_ascii_digit())
        );
        assert!(
            words
                .iter()
                .any(|w| w.ends_with(['.', ',', '!', '?', ';', ':', '"', ')']))
        );
        // Toggling off again gives plain words; stratagem mode has no toggles.
        press(&mut app, KeyCode::Enter);
        press(&mut app, KeyCode::Left);
        press(&mut app, KeyCode::Enter);
        assert!(typing(&app).iter().all(|w| w.chars().all(char::is_lowercase)));
        assert!(app.menu_items().contains(&Item::Toggle(Toggle::Numbers)));
        app.select(Item::Mode(Mode::Stratagem));
        assert!(!app.menu_items().iter().any(|i| matches!(i, Item::Toggle(_))));
    }

    #[test]
    fn resume_restores_the_last_run_and_skips_what_no_longer_fits() {
        let mut app = app(Mode::Time, 30);
        app.resume(&State {
            mode: Some(Mode::Words),
            length: Some(50),
            lang: Some("french".into()),
            punctuation: Some(true),
            numbers: None,
            recent: Some((0..9).map(|i| i.to_string()).collect()),
        });
        assert_eq!(
            (app.mode, app.length, app.lang.as_str()),
            (Mode::Words, 50, "french")
        );
        assert_eq!(app.recent, ["0", "1", "2", "3", "4"]);
        assert!(app.extras.punctuation && !app.extras.numbers);
        let Game::Typing(test) = &app.game else { panic!() };
        assert_eq!(test.words.len(), 50);
        assert_eq!(app.state().mode, Some(Mode::Words));
        // A deleted list and a quote length out of range: the current lang and the default length.
        app.resume(&State {
            mode: Some(Mode::Quote),
            length: Some(9),
            lang: Some("no_such_list".into()),
            ..State::default()
        });
        assert_eq!(
            (app.mode, app.length, app.lang.as_str()),
            (Mode::Quote, 0, "french")
        );
        // A text session doesn't replace the remembered mode.
        app.mode = Mode::Text;
        assert_eq!((app.state().mode, app.state().length), (None, None));
    }

    #[test]
    fn quote_mode_types_a_quote_and_saves_its_key() {
        let dir = std::env::temp_dir().join(format!("claptap-quote-{}", std::process::id()));
        let path = dir.join("history.jsonl");
        let mut app = app(Mode::Time, 30);
        app.history_path = Some(path.clone());
        app.set_quote_length("short");
        let quote = app.quote.clone().unwrap();
        let Game::Typing(test) = &app.game else { panic!() };
        assert_eq!(test.words, quote.words);
        assert!(quote.words.join(" ").chars().count() <= 100);
        let items = app.menu_items();
        let labels: Vec<String> = items
            .iter()
            .filter_map(|i| match i {
                Item::Length(n) => Some(app.mode.length_label(*n)),
                _ => None,
            })
            .collect();
        assert_eq!(labels, ["all", "short", "medium", "long"]);
        assert!(items.contains(&Item::Lang) && !items.contains(&Item::Toggle(Toggle::Punctuation)));
        for c in quote.words.join(" ").chars() {
            press(&mut app, KeyCode::Char(c));
        }
        assert!(
            matches!(app.screen, Screen::Results(_)),
            "ends after the last word"
        );
        let (records, _) = history::read_from(&path).unwrap();
        std::fs::remove_dir_all(&dir).unwrap();
        let r = &records[0];
        assert_eq!(
            (r.mode.as_str(), r.mode_value, r.language.as_str()),
            ("quote", 1, "english")
        );
        assert_eq!(r.quote.as_deref(), Some(quote.key.as_str()));
        assert_eq!(r.accuracy, 100.0);
        // Tab: another quote of the same length.
        press(&mut app, KeyCode::Tab);
        assert_ne!(app.quote.as_ref().unwrap().key, quote.key);
    }

    #[test]
    fn quote_language_follows_the_word_list_and_cycles() {
        let mut app = app(Mode::Time, 30);
        app.lang = "french_1k".into();
        app.select(Item::Mode(Mode::Quote));
        assert_eq!(app.length, 0, "all lengths by default");
        let french = quotes::load("french");
        assert!(french.contains(app.quote.as_ref().unwrap()));
        app.select(Item::Lang);
        assert_eq!(app.lang, "german");
        assert!(quotes::load("german").contains(app.quote.as_ref().unwrap()));
        for lang in ["italian", "portuguese", "spanish", "english", "french"] {
            app.select(Item::Lang);
            assert_eq!(app.lang, lang);
        }
    }

    #[test]
    fn palette_quote_search_types_the_chosen_quote() {
        let mut app = app(Mode::Words, 10);
        app.lang = "french_1k".into();
        app.length = 0;
        app.open_palette(PaletteList::Main);
        for c in "quote".chars() {
            press(&mut app, KeyCode::Char(c));
        }
        assert_eq!(app.palette_matches()[0].command, Command::Quotes);
        press(&mut app, KeyCode::Enter);
        assert_eq!(
            app.palette.as_ref().map(|v| v.list.clone()),
            Some(PaletteList::Quotes(1)),
            "opens on the word list's language"
        );
        // tab: next language; words deep in the quote match, not only the preview shown.
        press(&mut app, KeyCode::Tab);
        press(&mut app, KeyCode::Tab);
        assert_eq!(App::quote_lang(3), "italian");
        for c in "naufragar".chars() {
            press(&mut app, KeyCode::Char(c));
        }
        let matches = app.palette_matches();
        assert_eq!(matches.len(), 1);
        assert!(matches[0].hint.starts_with("Giacomo Leopardi · "));
        press(&mut app, KeyCode::Enter);
        assert!(app.palette.is_none());
        assert_eq!((app.mode, app.lang.as_str()), (Mode::Quote, "italian"));
        let quote = app.quote.clone().unwrap();
        assert!(quote.words.iter().any(|w| w == "naufragar"));
        assert!(quotes::Length::from_value(app.length).fits(&quote));
        // A restart picks at random again.
        app.restart();
        assert_ne!(app.quote, Some(quote));
    }

    #[test]
    fn zen_ends_on_esc_and_is_saved() {
        let dir = std::env::temp_dir().join(format!("claptap-zen-{}", std::process::id()));
        let path = dir.join("history.jsonl");
        let mut app = app(Mode::Zen, 30);
        app.history_path = Some(path.clone());
        assert_eq!(
            app.menu_items().len(),
            7,
            "6 modes and the keyboard, no lengths or words"
        );
        // Esc before typing opens the menu as usual.
        press(&mut app, KeyCode::Esc);
        assert!(app.menu.is_some());
        press(&mut app, KeyCode::Esc);
        for c in "free text".chars() {
            press(&mut app, KeyCode::Char(c));
        }
        // Tab abandons: nothing saved.
        press(&mut app, KeyCode::Tab);
        assert!(!app.game.started());
        for c in "free text".chars() {
            press(&mut app, KeyCode::Char(c));
        }
        press(&mut app, KeyCode::Esc);
        assert!(matches!(app.screen, Screen::Results(_)));
        assert!(app.menu.is_none());
        let (records, _) = history::read_from(&path).unwrap();
        std::fs::remove_dir_all(&dir).unwrap();
        assert_eq!(records.len(), 1);
        let r = &records[0];
        assert_eq!(
            (r.mode.as_str(), r.mode_value, r.language.as_str()),
            ("zen", 0, "")
        );
        assert_eq!((r.correct_chars, r.accuracy), (9, 100.0));
    }

    #[test]
    fn text_mode_types_the_file_in_order() {
        let dir = std::env::temp_dir().join(format!("claptap-textmode-{}", std::process::id()));
        let path = dir.join("history.jsonl");
        let mut app = app(Mode::Time, 30);
        app.history_path = Some(path.clone());
        // Without a text, the menu's text item opens the book list.
        app.select(Item::Mode(Mode::Text));
        assert!(
            app.palette
                .as_ref()
                .is_some_and(|p| matches!(p.list, PaletteList::Books))
        );
        assert_eq!(app.mode, Mode::Time);
        app.palette = None;
        let words: Vec<String> = (0..250).map(|i| format!("w{i}")).collect();
        let paragraphs = vec![words[..120].to_vec(), words[120..].to_vec()];
        app.load_text(text::Source::from_paragraphs("book".into(), paragraphs));
        assert_eq!(app.mode, Mode::Text);
        assert_eq!(
            app.paragraph_breaks(),
            Vec::<usize>::new(),
            "120 isn't loaded yet"
        );
        assert!(app.menu_items().contains(&Item::Mode(Mode::Text)));
        let current = |app: &App| match &app.game {
            Game::Typing(t) => (t.words.clone(), t.typed.len()),
            Game::Stratagem(_) => panic!(),
        };
        assert_eq!(current(&app).0.len(), 100, "first chunk only");
        // Type the whole text: chunks follow in order, the last word ends it.
        for (i, w) in words.iter().enumerate() {
            for c in w.chars() {
                press(&mut app, KeyCode::Char(c));
            }
            if i + 1 < words.len() {
                press(&mut app, KeyCode::Char(' '));
            }
        }
        assert!(matches!(app.screen, Screen::Results(_)));
        assert_eq!(current(&app).0, words);
        assert_eq!(app.paragraph_breaks(), vec![120]);
        // Switching mode and back starts over; esc ends a started text early and saves it.
        app.select(Item::Mode(Mode::Zen));
        app.select(Item::Mode(Mode::Text));
        press(&mut app, KeyCode::Char('w'));
        press(&mut app, KeyCode::Esc);
        assert!(matches!(app.screen, Screen::Results(_)));
        let (records, _) = history::read_from(&path).unwrap();
        std::fs::remove_dir_all(&dir).unwrap();
        assert_eq!(records.len(), 2);
        assert!(records.iter().all(|r| r.mode == "text" && r.language == "book"));
    }

    #[test]
    fn text_progress_per_book_and_chapter() {
        let mut app = app(Mode::Time, 30);
        let words = |n: usize, w: &str| vec![(0..n).map(|_| w.to_string()).collect::<Vec<_>>()];
        app.load_text(text::Source::from_chapters(
            "book".into(),
            vec![
                ("One".into(), words(10, "abcd")),
                ("Two".into(), words(30, "abcd")),
            ],
        ));
        for _ in 0..15 {
            for c in "abcd ".chars() {
                press(&mut app, KeyCode::Char(c));
            }
        }
        let now = Instant::now();
        let p = app.text_progress(now).unwrap();
        assert_eq!((p.percent, p.left), (37, None), "no speed yet");
        let ch = p.chapter.unwrap();
        assert_eq!((ch.index, ch.title.as_str(), ch.percent), (1, "Two", 16));
        // At 60 wpm, a 4-letter word and its space take a second.
        app.text_speed = Some((60.0, 600.0));
        let p = app.text_progress(now).unwrap();
        assert_eq!(p.left, Some(25.0));
        assert_eq!(p.chapter.unwrap().left, Some(25.0));
    }

    #[test]
    fn text_asides_follow_the_session() {
        let mut app = app(Mode::Time, 30);
        let mut source = text::Source::new("book".into(), vec!["a".into(), "b".into(), "c".into()]);
        let aside = |at: usize, text: &str| text::Aside {
            at,
            text: text.into(),
            major: true,
        };
        source.asides = vec![aside(0, "One"), aside(2, "Two"), aside(3, "The end")];
        app.load_text(source);
        let shown = |app: &App| {
            app.text_asides()
                .iter()
                .map(|(i, a)| (*i, a.text.clone()))
                .collect::<Vec<_>>()
        };
        // The whole text is loaded: the last title comes after the last word.
        assert_eq!(
            shown(&app),
            [(0, "One".into()), (2, "Two".into()), (3, "The end".into())]
        );
        // A session from word 2 shows the titles from there, at their index in it.
        app.text_start = 2;
        app.restart();
        assert_eq!(shown(&app), [(0, "Two".into()), (1, "The end".into())]);
    }

    #[test]
    fn text_mode_resumes_where_it_stopped() {
        let dir = std::env::temp_dir().join(format!("claptap-resume-{}", std::process::id()));
        let words: Vec<String> = (0..30).map(|i| format!("w{i}")).collect();
        let source = || text::Source::new("book".into(), words.clone());
        let new_app = || {
            let mut app = app(Mode::Time, 30);
            app.books_path = Some(dir.join("books.json"));
            app.load_text(source());
            app
        };
        let type_words = |app: &mut App, n: usize| {
            for _ in 0..n {
                let Game::Typing(t) = &app.game else { panic!() };
                let w = t.words[t.typed.len() - 1].clone();
                for c in w.chars().chain([' ']) {
                    press(app, KeyCode::Char(c));
                }
            }
        };
        let first = |app: &App| match &app.game {
            Game::Typing(t) => t.words[0].clone(),
            Game::Stratagem(_) => panic!(),
        };
        // Session 1: 5 words and half of the 6th, then esc: the 6th is typed again next time.
        let mut app = new_app();
        type_words(&mut app, 5);
        press(&mut app, KeyCode::Char('w'));
        press(&mut app, KeyCode::Esc);
        assert_eq!(app.text_position(), Some(5));
        // Tab goes on from there.
        press(&mut app, KeyCode::Tab);
        assert_eq!((app.text_start, first(&app)), (5, "w5".into()));
        // The words typed before are shown above, for context.
        let (context, breaks) = app.text_context();
        assert_eq!(context, &["w0", "w1", "w2", "w3", "w4"]);
        assert!(breaks.is_empty());
        // Session 2 quits mid-text (ctrl+c): saved too, and a new run picks it up.
        type_words(&mut app, 3);
        app.save_text_progress();
        let mut app = new_app();
        assert_eq!(first(&app), "w8");
        // `0` in normal mode goes back to the start, for this run and the next.
        press(&mut app, KeyCode::Esc);
        press(&mut app, KeyCode::Char('0'));
        assert_eq!(first(&app), "w0");
        assert_eq!(first(&new_app()), "w0");
        // Finishing the text starts it over.
        let mut app = new_app();
        type_words(&mut app, 29);
        for c in "w29".chars() {
            press(&mut app, KeyCode::Char(c));
        }
        assert!(app.game.finished());
        assert_eq!(app.text_position(), Some(30));
        assert_eq!(first(&new_app()), "w0");
        // text_resume = false: nothing read or written.
        let mut app = new_app();
        type_words(&mut app, 4);
        press(&mut app, KeyCode::Esc);
        let mut off = app_without_resume(&dir);
        off.load_text(source());
        assert_eq!(first(&off), "w0");
        type_words(&mut off, 2);
        press(&mut off, KeyCode::Esc);
        off.save_text_progress();
        assert_eq!(first(&new_app()), "w4");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    fn app_without_resume(dir: &std::path::Path) -> App {
        let mut app = app(Mode::Time, 30);
        app.books_path = Some(dir.join("books.json"));
        app.config.text_resume = false;
        app
    }

    #[test]
    fn chapters_screen_jumps_and_records_the_chapter() {
        let dir = std::env::temp_dir().join(format!("claptap-chapters-{}", std::process::id()));
        let mut app = app(Mode::Time, 30);
        app.history_path = Some(dir.join("history.jsonl"));
        app.books_path = Some(dir.join("books.json"));
        let words = |n: usize, p: &str| vec![(0..n).map(|i| format!("{p}{i}")).collect::<Vec<_>>()];
        app.load_text(text::Source::from_chapters(
            "book".into(),
            vec![
                ("One".into(), words(5, "a")),
                ("Two".into(), words(5, "b")),
                ("Three".into(), words(5, "c")),
            ],
        ));
        assert!(app.has_chapters());
        assert_eq!(app.current_chapter(), Some(0));
        // c only works in normal mode; it opens on the current chapter.
        press(&mut app, KeyCode::Esc);
        press(&mut app, KeyCode::Char('c'));
        assert_eq!(app.chapters.as_ref().map(|v| v.cursor), Some(0));
        press(&mut app, KeyCode::Char('j'));
        press(&mut app, KeyCode::Char('j'));
        press(&mut app, KeyCode::Char('j'));
        assert_eq!(
            app.chapters.as_ref().map(|v| v.cursor),
            Some(2),
            "stops at the last"
        );
        press(&mut app, KeyCode::Char('k'));
        press(&mut app, KeyCode::Enter);
        assert!(app.chapters.is_none() && app.menu.is_none(), "back to typing");
        let Game::Typing(test) = &app.game else { panic!() };
        assert_eq!(test.words[0], "b0");
        assert_eq!(app.current_chapter(), Some(1));
        // A session is recorded with the chapter it started in, and shows in the stats.
        for c in "b0 b1".chars() {
            press(&mut app, KeyCode::Char(c));
        }
        press(&mut app, KeyCode::Esc);
        let (records, _) = history::read_from(&dir.join("history.jsonl")).unwrap();
        assert_eq!(records[0].chapter, Some(1));
        press(&mut app, KeyCode::Esc);
        press(&mut app, KeyCode::Char('c'));
        let view = app.chapters.as_ref().unwrap();
        assert_eq!((view.cursor, view.stats[1].sessions), (1, 1));
        press(&mut app, KeyCode::Esc);
        assert!(app.chapters.is_none());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn palette_text_mode_without_text_opens_books() {
        let mut app = app(Mode::Time, 30);
        app.open_palette(PaletteList::Main);
        for c in "mode text".chars() {
            press(&mut app, KeyCode::Char(c));
        }
        assert_eq!(app.palette_matches()[0].command, Command::Mode(Mode::Text));
        press(&mut app, KeyCode::Enter);
        assert!(
            app.palette
                .as_ref()
                .is_some_and(|p| matches!(p.list, PaletteList::Books))
        );
        assert_eq!(app.mode, Mode::Time, "the mode changes once a book is opened");
    }

    #[test]
    fn command_palette() {
        let mut app = app(Mode::Time, 30);
        let typing = |app: &mut App, text: &str| {
            for c in text.chars() {
                press(app, KeyCode::Char(c));
            }
        };
        // `:` while typing is just a character; the palette is a normal-mode command.
        press(&mut app, KeyCode::Char(':'));
        assert!(app.palette.is_none());
        press(&mut app, KeyCode::Tab);
        let open = |app: &mut App| {
            press(app, KeyCode::Esc);
            press(app, KeyCode::Char(':'));
            assert!(app.palette.is_some());
        };
        open(&mut app);
        typing(&mut app, "mode words");
        assert_eq!(app.palette_matches()[0].command, Command::Mode(Mode::Words));
        press(&mut app, KeyCode::Enter);
        assert_eq!(app.mode, Mode::Words);
        assert!(app.palette.is_none() && app.menu.is_none(), "back to typing");
        open(&mut app);
        typing(&mut app, "words 50");
        press(&mut app, KeyCode::Enter);
        assert_eq!(app.length, 50);
        // Empty query: the last commands first.
        open(&mut app);
        let first: Vec<String> = app
            .palette_matches()
            .iter()
            .take(2)
            .map(|e| e.label.clone())
            .collect();
        assert_eq!(first, ["words 50", "mode words"]);
        // On/off fields flip in place.
        typing(&mut app, "punct");
        press(&mut app, KeyCode::Enter);
        assert!(app.extras.punctuation && app.config.punctuation);
        // "theme…" lists the themes on the current one; moving previews, esc goes back and restores.
        open(&mut app);
        typing(&mut app, "thm");
        assert_eq!(app.palette_matches()[0].command, Command::Choose(Field::Theme));
        press(&mut app, KeyCode::Enter);
        let view = app.palette.as_ref().unwrap();
        assert_eq!(
            (&view.list, view.cursor),
            (&PaletteList::Choices(Field::Theme), 0),
            "terminal is current"
        );
        let before = app.theme.clone();
        press(&mut app, KeyCode::Down);
        assert_ne!(app.theme, before, "preview");
        press(&mut app, KeyCode::Esc);
        assert_eq!(app.palette.as_ref().unwrap().list, PaletteList::Main);
        assert_eq!(app.theme, before, "restored");
        // Pick one for real.
        typing(&mut app, "theme");
        press(&mut app, KeyCode::Enter);
        typing(&mut app, "nord");
        press(&mut app, KeyCode::Enter);
        assert_eq!(app.config.theme, "nord");
        // No match: enter does nothing; backspace on an empty query closes.
        open(&mut app);
        typing(&mut app, "zzzz");
        assert!(app.palette_matches().is_empty());
        press(&mut app, KeyCode::Enter);
        assert!(app.palette.is_some());
        for _ in 0..5 {
            press(&mut app, KeyCode::Backspace);
        }
        assert!(app.palette.is_none() && app.menu.is_some());
        // Text fields open the settings screen, editing.
        press(&mut app, KeyCode::Char(':'));
        typing(&mut app, "books_dir");
        press(&mut app, KeyCode::Enter);
        assert!(app.settings.as_ref().is_some_and(|s| s.editing.is_some()));
        press(&mut app, KeyCode::Esc);
        press(&mut app, KeyCode::Esc);
        // Quit.
        press(&mut app, KeyCode::Char(':'));
        typing(&mut app, "quit");
        assert!(press(&mut app, KeyCode::Enter));
    }

    #[test]
    fn palette_books_and_gutenberg() {
        let dir = std::env::temp_dir().join(format!("claptap-palette-books-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("short story.txt"), "Once upon a time.").unwrap();
        std::fs::write(dir.join("notes.md"), "not a book").unwrap();
        let mut app = app(Mode::Time, 30);
        app.config.books_dir = Some(dir.clone());
        app.config.lang = "french".into();
        app.lang = "french".into();
        let typing = |app: &mut App, text: &str| {
            for c in text.chars() {
                press(app, KeyCode::Char(c));
            }
        };
        let labels = |app: &App| {
            app.palette_matches()
                .into_iter()
                .map(|e| e.label)
                .collect::<Vec<_>>()
        };
        // open book…: the .txt and .epub files of books_dir.
        press(&mut app, KeyCode::Esc);
        press(&mut app, KeyCode::Char(':'));
        typing(&mut app, "open book");
        press(&mut app, KeyCode::Enter);
        assert_eq!(labels(&app), ["short story"]);
        press(&mut app, KeyCode::Enter);
        assert_eq!(
            (app.mode, app.palette.is_none(), app.menu),
            (Mode::Text, true, None)
        );
        // search gutenberg…: in the word list's language, tab changes it.
        press(&mut app, KeyCode::Esc);
        press(&mut app, KeyCode::Char(':'));
        typing(&mut app, "gutenberg");
        press(&mut app, KeyCode::Enter);
        let search = |app: &App| match &app.palette.as_ref().unwrap().list {
            PaletteList::Gutenberg(s) => s.clone(),
            _ => panic!(),
        };
        assert_eq!(GUTENBERG_LANGS[search(&app).lang], "fr");
        press(&mut app, KeyCode::Tab);
        assert_eq!(GUTENBERG_LANGS[search(&app).lang], "de");
        press(&mut app, KeyCode::BackTab);
        assert!(labels(&app).is_empty(), "nothing typed yet");
        typing(&mut app, "verne");
        assert_eq!(labels(&app), ["search \"verne\""]);
        press(&mut app, KeyCode::Enter);
        assert!(app.job.is_some(), "searching in the background");
        assert!(
            app.palette
                .as_ref()
                .unwrap()
                .status
                .as_deref()
                .unwrap()
                .starts_with("searching")
        );
        let hit = |id, title: &str| gutenberg::Hit {
            id,
            title: title.into(),
            author: "Jules Verne".into(),
        };
        app.job = None;
        app.job_done(JobDone::Search {
            query: "verne".into(),
            result: Ok(vec![
                hit(5097, "Vingt mille lieues"),
                hit(4791, "Voyage au centre de la terre"),
            ]),
        });
        assert_eq!(
            labels(&app),
            [
                "Vingt mille lieues — Jules Verne",
                "Voyage au centre de la terre — Jules Verne"
            ]
        );
        // Typing again offers a new search first.
        typing(&mut app, " lune");
        assert_eq!(labels(&app)[0], "search \"verne lune\"");
        for _ in 0..5 {
            press(&mut app, KeyCode::Backspace);
        }
        press(&mut app, KeyCode::Down);
        press(&mut app, KeyCode::Enter);
        assert!(
            app.palette
                .as_ref()
                .unwrap()
                .status
                .as_deref()
                .unwrap()
                .starts_with("downloading book 4791")
        );
        // A failed download is shown, the palette stays.
        app.job = None;
        app.job_done(JobDone::Download(Err("no book 4791 on Project Gutenberg".into())));
        assert_eq!(
            app.palette.as_ref().unwrap().status.as_deref(),
            Some("no book 4791 on Project Gutenberg")
        );
        // A downloaded book is typed right away.
        let book = dir.join("voyage.txt");
        std::fs::write(&book, "Le voyage commence.").unwrap();
        app.job_done(JobDone::Download(Ok(book)));
        assert!(app.palette.is_none());
        assert_eq!(app.text.as_ref().unwrap().name, "voyage");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn esc_abandons_running_test() {
        let mut app = app(Mode::Words, 10);
        press(&mut app, KeyCode::Char('a'));
        press(&mut app, KeyCode::Esc);
        assert!(!app.game.started());
        assert!(press(&mut app, KeyCode::Char('q')));
    }

    #[test]
    fn only_finished_tests_are_saved() {
        let dir = std::env::temp_dir().join(format!("claptap-history-{}", std::process::id()));
        let path = dir.join("history.jsonl");
        let mut app = app(Mode::Words, 10);
        app.history_path = Some(path.clone());
        let type_word = |app: &mut App| {
            let Game::Typing(test) = &app.game else { panic!() };
            let word = test.words[test.typed.len() - 1].clone();
            for c in word.chars() {
                press(app, KeyCode::Char(c));
            }
        };
        // Abandoned with Tab, then with Esc: nothing written.
        type_word(&mut app);
        press(&mut app, KeyCode::Tab);
        type_word(&mut app);
        press(&mut app, KeyCode::Esc);
        press(&mut app, KeyCode::Esc);
        assert!(!path.exists());
        // A finished test is one line.
        for i in 0..10 {
            type_word(&mut app);
            if i < 9 {
                press(&mut app, KeyCode::Char(' '));
            }
        }
        assert!(matches!(app.screen, Screen::Results(_)));
        assert_eq!(app.pb, Some(stats::Pb::First));
        let (records, skipped) = history::read_from(&path).unwrap();
        assert_eq!((records.len(), skipped), (1, 0));
        assert_eq!((records[0].mode.as_str(), records[0].mode_value), ("words", 10));
        // The second run compares with the first one.
        press(&mut app, KeyCode::Tab);
        for i in 0..10 {
            type_word(&mut app);
            if i < 9 {
                press(&mut app, KeyCode::Char(' '));
            }
        }
        std::fs::remove_dir_all(&dir).unwrap();
        assert!(matches!(
            app.pb,
            Some(stats::Pb::New { .. } | stats::Pb::Behind { .. })
        ));
    }

    #[test]
    fn pace_follows_the_setting_and_the_personal_best() {
        let dir = std::env::temp_dir().join(format!("claptap-pace-{}", std::process::id()));
        let path = dir.join("history.jsonl");
        let mut app = app(Mode::Time, 30);
        app.history_path = Some(path.clone());
        assert_eq!(app.pace_wpm(), None, "off by default");
        app.config.pace = Pace::Wpm(80);
        assert_eq!(app.pace_wpm(), Some(80.0));
        assert_eq!(app.pace_label().as_deref(), Some("pace 80"));
        let run = |mode_value, wpm| Record {
            wpm,
            mode_value,
            ..app.record_key()
        };
        for record in [run(30, 70.0), run(30, 90.0), run(60, 120.0)] {
            history::append(&path, &record).unwrap();
        }
        settings::set(&mut app.config, Field::Pace, "pb");
        app.apply_setting(Field::Pace);
        assert_eq!(app.pace_wpm(), Some(90.0), "best of the same length");
        assert_eq!(app.pace_label().as_deref(), Some("pace pb 90"));
        app.length = 15;
        app.restart();
        assert_eq!(app.pace_wpm(), None, "no run with these settings yet");
        assert_eq!(app.pace_label(), None);
        app.mode = Mode::Zen;
        app.config.pace = Pace::Wpm(80);
        assert_eq!(app.pace_wpm(), None, "nothing to pace along in zen");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn quote_runs_leave_a_ghost_to_race() {
        let dir = std::env::temp_dir().join(format!("claptap-ghost-{}", std::process::id()));
        let path = dir.join("history.jsonl");
        let mut app = app(Mode::Time, 30);
        app.history_path = Some(path.clone());
        app.select(Item::Mode(Mode::Quote));
        let Game::Typing(test) = &app.game else { panic!() };
        for c in test.words.join(" ").chars() {
            press(&mut app, KeyCode::Char(c));
        }
        assert!(matches!(app.screen, Screen::Results(_)));
        let (records, _) = history::read_from(&path).unwrap();
        let ghost = records[0].ghost.as_ref().expect("a ghost on quote runs");
        assert!((1..=20).contains(&ghost.len()));
        app.config.pace = Pace::Pb;
        app.quote_next = app.quote.clone();
        app.restart();
        assert!(matches!(app.racer(), Some(Racer::Ghost { .. })));
        assert!(app.pace_label().unwrap().starts_with("ghost pb "));
        // Other modes have no ghost: the pb races at its average speed.
        app.mode = Mode::Words;
        app.length = 1;
        app.restart();
        let Game::Typing(test) = &app.game else { panic!() };
        for c in test.words[0].clone().chars() {
            press(&mut app, KeyCode::Char(c));
        }
        let (records, _) = history::read_from(&path).unwrap();
        assert_eq!(records[1].ghost, None);
        app.restart();
        assert!(matches!(app.racer(), Some(Racer::Wpm(_))));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn block_errors_reaches_the_test_and_the_record() {
        let dir = std::env::temp_dir().join(format!("claptap-block-{}", std::process::id()));
        let path = dir.join("history.jsonl");
        let mut app = app(Mode::Words, 1);
        app.history_path = Some(path.clone());
        settings::set(&mut app.config, Field::Errors, "block");
        app.apply_setting(Field::Errors);
        let Game::Typing(test) = &app.game else { panic!() };
        let word = test.words[0].clone();
        let wrong = if word.starts_with('#') { '%' } else { '#' };
        press(&mut app, KeyCode::Char(wrong));
        let Game::Typing(test) = &app.game else { panic!() };
        assert_eq!(test.typed, vec![""], "the wrong key isn't typed");
        for c in word.chars() {
            press(&mut app, KeyCode::Char(c));
        }
        assert!(matches!(app.screen, Screen::Results(_)));
        let (records, _) = history::read_from(&path).unwrap();
        std::fs::remove_dir_all(&dir).unwrap();
        assert!(records[0].block_errors);
        assert!(records[0].accuracy < 100.0);
    }

    #[test]
    fn repeat_types_the_same_words_without_a_pb() {
        let dir = std::env::temp_dir().join(format!("claptap-repeat-{}", std::process::id()));
        let path = dir.join("history.jsonl");
        let mut app = app(Mode::Words, 2);
        app.history_path = Some(path.clone());
        press(&mut app, KeyCode::Char('r'));
        assert!(!app.repeat, "nothing to repeat while typing");
        let type_all = |app: &mut App| {
            let Game::Typing(test) = &app.game else { panic!() };
            let text = test.words.join(" ");
            for c in text.chars() {
                press(app, KeyCode::Char(c));
            }
        };
        type_all(&mut app);
        assert!(matches!(app.screen, Screen::Results(_)));
        assert!(app.can_repeat());
        let Game::Typing(test) = &app.game else { panic!() };
        let words = test.words.clone();
        press(&mut app, KeyCode::Char('r'));
        assert!(matches!(app.screen, Screen::Playing));
        assert!(app.repeat);
        let Game::Typing(test) = &app.game else { panic!() };
        assert_eq!(test.words, words);
        type_all(&mut app);
        assert_eq!(app.pb, None, "a repeat sets no personal best");
        press(&mut app, KeyCode::Tab);
        assert!(!app.repeat, "tab is a new test");
        let (records, _) = history::read_from(&path).unwrap();
        std::fs::remove_dir_all(&dir).unwrap();
        assert_eq!(
            records.iter().map(|r| r.repeat).collect::<Vec<_>>(),
            [false, true]
        );
    }

    #[test]
    fn repeat_on_a_quote_types_it_again() {
        let mut app = app(Mode::Quote, 30);
        let first = app.quote.clone();
        assert!(first.is_some());
        let Game::Typing(test) = &app.game else { panic!() };
        let text = test.words.join(" ");
        for c in text.chars() {
            press(&mut app, KeyCode::Char(c));
        }
        app.config.pace = Pace::Wpm(80);
        press(&mut app, KeyCode::Char('r'));
        assert_eq!(app.quote, first);
        assert!(!app.repeat, "quote personal bests are per quote already");
        assert!(
            matches!(app.racer(), Some(Racer::Ghost { .. })),
            "a quote repeat still races the run being repeated"
        );
        assert!(app.pace_label().unwrap().starts_with("ghost last "));
    }

    #[test]
    fn repeat_races_the_run_being_repeated() {
        let mut app = app(Mode::Words, 2);
        app.config.pace = Pace::Wpm(80);
        let start = Instant::now();
        let at = |ms| start + std::time::Duration::from_millis(ms);
        let key = |app: &mut App, c: char, now| {
            app.on_key(KeyEvent::from(KeyCode::Char(c)), now);
        };
        let text = match &app.game {
            Game::Typing(test) => test.words.join(" "),
            _ => panic!(),
        };
        for (i, c) in text.chars().enumerate() {
            key(&mut app, c, at(i as u64 * 100));
        }
        assert!(matches!(app.screen, Screen::Results(_)));
        let (ghost_a, chars_a, wpm_a) = match (&app.game, &app.screen) {
            (Game::Typing(test), Screen::Results(stats)) => {
                (test.ghost(at(10_000)).unwrap(), test.ghost_span(), stats.wpm)
            }
            _ => panic!(),
        };
        key(&mut app, 'r', at(10_000));
        assert!(app.repeat && matches!(app.screen, Screen::Playing));
        assert_eq!(
            app.racer(),
            Some(Racer::Ghost {
                points: ghost_a.as_slice(),
                chars: chars_a
            }),
            "a repeat races its ghost whatever pace says"
        );
        assert_eq!(
            app.pace_wpm(),
            Some(wpm_a),
            "the ghost's speed is the repeated run's"
        );
        assert_eq!(app.pace_label(), Some(format!("ghost last {wpm_a:.0}")));
        // Finish the repeat slower: pressing r again races the latest run, not the first.
        for (i, c) in text.chars().enumerate() {
            key(&mut app, c, at(20_000 + i as u64 * 250));
        }
        let (ghost_b, chars_b, wpm_b) = match (&app.game, &app.screen) {
            (Game::Typing(test), Screen::Results(stats)) => {
                (test.ghost(at(40_000)).unwrap(), test.ghost_span(), stats.wpm)
            }
            _ => panic!(),
        };
        assert_ne!(ghost_b, ghost_a);
        key(&mut app, 'r', at(40_000));
        assert_eq!(
            app.racer(),
            Some(Racer::Ghost {
                points: ghost_b.as_slice(),
                chars: chars_b
            })
        );
        assert_eq!(app.pace_label(), Some(format!("ghost last {wpm_b:.0}")));
        // Pace off still hides the caret, and turning it back on restores the repeat's ghost.
        app.config.pace = Pace::Off;
        assert_eq!(app.racer(), None);
        assert_eq!(app.pace_label(), None);
        app.config.pace = Pace::Pb;
        assert_eq!(
            app.racer(),
            Some(Racer::Ghost {
                points: ghost_b.as_slice(),
                chars: chars_b
            })
        );
        assert_eq!(app.pace_label(), Some(format!("ghost last {wpm_b:.0}")));
    }

    #[test]
    fn repeat_in_time_mode_replays_words_and_ghost_stops() {
        let mut app = app(Mode::Time, 10);
        app.config.pace = Pace::Wpm(80);
        let start = Instant::now();
        let at = |ms| start + std::time::Duration::from_millis(ms);
        let (words, typed) = match &app.game {
            Game::Typing(test) => (
                test.words.clone(),
                format!("{} {}", test.words[0], test.words[1].chars().next().unwrap()),
            ),
            _ => panic!(),
        };
        for (i, c) in typed.chars().enumerate() {
            app.on_key(KeyEvent::from(KeyCode::Char(c)), at(i as u64 * 100));
        }
        app.tick(at(10_000));
        assert!(matches!(app.screen, Screen::Results(_)));
        let (ghost, span, text_len) = match &app.game {
            Game::Typing(test) => (
                test.ghost(at(10_000)).unwrap(),
                test.ghost_span(),
                test.text_len(),
            ),
            _ => panic!(),
        };
        assert_eq!(span, typed.chars().count(), "the ghost covers what was typed");
        assert!(span < text_len);
        app.on_key(KeyEvent::from(KeyCode::Char('r')), at(10_000));
        assert!(app.repeat && matches!(app.screen, Screen::Playing));
        assert_eq!(
            app.racer(),
            Some(Racer::Ghost {
                points: ghost.as_slice(),
                chars: span
            })
        );
        let Game::Typing(test) = &mut app.game else {
            panic!()
        };
        assert_eq!(test.words, words, "the repeat replays the generated words");
        let first = test.words[0].chars().next().unwrap();
        app.on_key(KeyEvent::from(KeyCode::Char(first)), at(10_000));
        let Game::Typing(test) = &app.game else { panic!() };
        let racer = app.racer().unwrap();
        assert_eq!(
            test.pace_position(racer, at(25_000)),
            Some((1, 1)),
            "after the ghost's end the caret stops where the run stopped"
        );
    }

    #[test]
    fn lazy_reaches_the_test_and_the_record() {
        let dir = std::env::temp_dir().join(format!("claptap-lazy-{}", std::process::id()));
        let path = dir.join("history.jsonl");
        let mut app = app(Mode::Words, 1);
        app.history_path = Some(path.clone());
        settings::set(&mut app.config, Field::Lazy, "on");
        app.apply_setting(Field::Lazy);
        let Game::Typing(test) = &mut app.game else {
            panic!()
        };
        assert!(test.lazy);
        test.words = vec!["été".into()];
        for c in "ete".chars() {
            press(&mut app, KeyCode::Char(c));
        }
        assert!(matches!(app.screen, Screen::Results(_)));
        let (records, _) = history::read_from(&path).unwrap();
        std::fs::remove_dir_all(&dir).unwrap();
        assert!(records[0].lazy);
        assert_eq!(records[0].accuracy, 100.0);
    }

    #[test]
    fn difficulty_options_reach_the_test_and_the_record() {
        let dir = std::env::temp_dir().join(format!("claptap-difficulty-{}", std::process::id()));
        let path = dir.join("history.jsonl");
        let mut app = app(Mode::Words, 1);
        app.history_path = Some(path.clone());
        settings::set(&mut app.config, Field::Confidence, "max");
        app.apply_setting(Field::Confidence);
        settings::set(&mut app.config, Field::Blind, "on");
        app.apply_setting(Field::Blind);
        settings::set(&mut app.config, Field::MinWpm, "10");
        app.apply_setting(Field::MinWpm);
        settings::set(&mut app.config, Field::MinAcc, "50");
        app.apply_setting(Field::MinAcc);
        let Game::Typing(test) = &app.game else { panic!() };
        assert_eq!(test.confidence, Confidence::Max);
        assert!(test.blind && test.min_wpm == 10 && test.min_acc == 50);
        let word = test.words[0].clone();
        for c in word.chars() {
            press(&mut app, KeyCode::Char(c));
        }
        assert!(matches!(app.screen, Screen::Results(_)));
        let (records, _) = history::read_from(&path).unwrap();
        std::fs::remove_dir_all(&dir).unwrap();
        let r = &records[0];
        assert_eq!(r.confidence, Confidence::Max);
        assert!(r.blind && r.min_wpm == 10 && r.min_acc == 50 && !r.failed);
    }

    #[test]
    fn failed_run_is_saved_without_a_personal_best() {
        let dir = std::env::temp_dir().join(format!("claptap-failed-{}", std::process::id()));
        let path = dir.join("history.jsonl");
        let mut app = app(Mode::Words, 1);
        app.history_path = Some(path.clone());
        settings::set(&mut app.config, Field::MinAcc, "100");
        app.apply_setting(Field::MinAcc);
        let Game::Typing(test) = &app.game else { panic!() };
        let word = test.words[0].clone();
        let wrong = if word.starts_with('#') { '%' } else { '#' };
        press(&mut app, KeyCode::Char(wrong));
        press(&mut app, KeyCode::Backspace);
        for c in word.chars() {
            press(&mut app, KeyCode::Char(c));
        }
        let Screen::Results(stats) = &app.screen else {
            panic!("failed run shows its results")
        };
        assert!(
            matches!(
                stats.failure,
                Some(crate::typing::Failure::Accuracy { min: 100, .. })
            ),
            "{:?}",
            stats.failure
        );
        assert_eq!(app.pb, None, "a failed run sets no personal best");
        let (records, _) = history::read_from(&path).unwrap();
        std::fs::remove_dir_all(&dir).unwrap();
        assert!(records[0].failed);
        assert_eq!(records[0].min_acc, 100);
    }

    #[test]
    fn ctrl_backspace_deletes_word() {
        let mut app = app(Mode::Words, 10);
        press(&mut app, KeyCode::Char('a'));
        press(&mut app, KeyCode::Char('b'));
        app.on_key(
            KeyEvent::new(KeyCode::Char('h'), KeyModifiers::CONTROL),
            Instant::now(),
        );
        let Game::Typing(test) = &app.game else { panic!() };
        assert_eq!(test.typed, vec![""]);
    }

    #[test]
    fn config_sets_mode_lengths_and_vim_keys() {
        let config = Config {
            time: 60,
            words: 50,
            vim_mode: false,
            ..Config::default()
        };
        let mut app = App::new(&config).unwrap();
        assert_eq!((app.mode, app.length), (Mode::Time, 60));
        press(&mut app, KeyCode::Esc);
        // Without vim mode, `l` doesn't move the cursor; arrows do.
        press(&mut app, KeyCode::Char('l'));
        assert_eq!(app.menu, Some(0));
        press(&mut app, KeyCode::Right);
        press(&mut app, KeyCode::Enter);
        assert_eq!((app.mode, app.length), (Mode::Words, 50));
        for _ in 0..3 {
            press(&mut app, KeyCode::Right);
        }
        press(&mut app, KeyCode::Enter);
        assert_eq!((app.mode, app.length), (Mode::Stratagem, 60));
        // hjkl are not directions either.
        press(&mut app, KeyCode::Esc);
        for c in "hjkl".chars() {
            press(&mut app, KeyCode::Char(c));
        }
        let Game::Stratagem(drill) = &app.game else {
            panic!()
        };
        assert!(!drill.started());
    }

    #[test]
    fn settings_screen_applies_and_saves() {
        let dir = std::env::temp_dir().join(format!("claptap-settings-{}", std::process::id()));
        let path = dir.join("claptap").join("config.toml");
        let mut app = app(Mode::Time, 30);
        app.config_path = Some(path.clone());
        press(&mut app, KeyCode::Esc);
        press(&mut app, KeyCode::Char(','));
        assert!(app.settings.is_some());
        // First row is mode: change it, the running test follows.
        press(&mut app, KeyCode::Char('l'));
        assert_eq!((app.mode, app.length), (Mode::Words, 25));
        // Down to theme.
        let theme = settings::fields().position(|f| f == Field::Theme).unwrap();
        for _ in 0..theme {
            press(&mut app, KeyCode::Char('j'));
        }
        press(&mut app, KeyCode::Enter);
        assert_eq!(app.config.theme, "gruvbox");
        assert_eq!(
            app.theme,
            Theme::built_in("gruvbox")
                .unwrap()
                .for_colors(Colors::Auto.detect(
                    std::env::var("NO_COLOR").ok().as_deref(),
                    std::env::var("COLORTERM").ok().as_deref(),
                ))
        );
        // The words folder is just above the last row (books folder): enter edits, typing goes
        // into the text.
        for _ in 0..30 {
            press(&mut app, KeyCode::Down);
        }
        press(&mut app, KeyCode::Up);
        press(&mut app, KeyCode::Enter);
        for c in "/tmp/lists".chars() {
            press(&mut app, KeyCode::Char(c));
        }
        press(&mut app, KeyCode::Enter);
        assert_eq!(
            app.config.words_dir.as_deref(),
            Some(std::path::Path::new("/tmp/lists"))
        );
        assert_eq!(app.error, None);
        // The file was created from the template and holds the three changes.
        let saved = crate::config::Config::parse(&std::fs::read_to_string(&path).unwrap()).unwrap();
        assert_eq!(saved.mode, Mode::Words);
        assert_eq!(saved.theme, "gruvbox");
        assert_eq!(saved.words_dir, app.config.words_dir);
        // Esc leaves settings, back to the option bar.
        press(&mut app, KeyCode::Esc);
        assert!(app.settings.is_none() && app.menu.is_some());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn stratagem_mode_takes_arrows_and_hjkl() {
        let mut app = app(Mode::Stratagem, 30);
        assert!(
            !app.menu_items()
                .iter()
                .any(|i| matches!(i, Item::Lang | Item::Keyboard))
        );
        let Game::Stratagem(drill) = &app.game else {
            panic!()
        };
        let code = drill.current().code;
        for (i, dir) in code.iter().enumerate() {
            let key = match (dir, i % 2) {
                (Dir::Up, 0) => KeyCode::Up,
                (Dir::Up, _) => KeyCode::Char('k'),
                (Dir::Down, 0) => KeyCode::Down,
                (Dir::Down, _) => KeyCode::Char('j'),
                (Dir::Left, 0) => KeyCode::Left,
                (Dir::Left, _) => KeyCode::Char('h'),
                (Dir::Right, 0) => KeyCode::Right,
                (Dir::Right, _) => KeyCode::Char('l'),
            };
            press(&mut app, key);
        }
        let Game::Stratagem(drill) = &app.game else {
            panic!()
        };
        assert_eq!(drill.times.len(), 1);
    }
}
