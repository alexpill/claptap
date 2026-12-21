mod app;
mod books;
mod config;
mod display;
mod epub;
mod graph;
mod gutenberg;
mod history;
mod keyboard;
mod palette;
mod quotes;
mod results;
mod settings;
mod state;
mod stats;
mod stratagem;
mod text;
mod theme;
mod typing;
mod ui;
mod words;

use std::time::{Duration, Instant};

use clap::Parser;
use directories::ProjectDirs;
use ratatui::crossterm::cursor::SetCursorStyle;
use ratatui::crossterm::event::{self, Event, KeyEventKind};
use ratatui::crossterm::execute;

use app::{App, Mode};
use keyboard::Guide;

/// A typing test for the terminal, with a stratagem-code drill.
///
/// Defaults come from config.toml in claptap's config directory (see --print-default-config);
/// flags override it.
#[derive(Parser)]
#[command(version)]
struct Args {
    /// Word list: built-in (english, french, german, spanish, italian, portuguese, with _1k and _10k variants) or <words_dir>/<name>.txt
    #[arg(short, long)]
    lang: Option<String>,
    /// Mix punctuation and capitals into the words
    #[arg(short, long)]
    punctuation: bool,
    /// Mix numbers into the words
    #[arg(short, long)]
    numbers: bool,
    /// Time mode: test length in seconds (also the stratagem round length)
    #[arg(short, long, conflicts_with = "words")]
    time: Option<u64>,
    /// Words mode: number of words to type
    #[arg(short, long)]
    words: Option<u64>,
    /// Quote mode: type a sentence from a public-domain book (english or french, from --lang)
    #[arg(
        short,
        long,
        value_name = "LENGTH",
        num_args = 0..=1,
        default_missing_value = "all",
        value_parser = ["all", "short", "medium", "long"],
        conflicts_with_all = ["words", "time", "stratagem", "zen"]
    )]
    quote: Option<String>,
    /// Zen mode: type freely, no words to copy, esc ends the test
    #[arg(short, long, conflicts_with_all = ["words", "time", "stratagem"])]
    zen: bool,
    /// Text mode: type a plain text file from the start; esc ends the session
    #[arg(long, value_name = "FILE", conflicts_with_all = ["words", "time", "stratagem", "zen"])]
    text: Option<std::path::PathBuf>,
    /// Stratagem mode: enter arrow codes (arrows or hjkl) against the clock
    #[arg(short, long, conflicts_with = "words")]
    stratagem: bool,
    /// Keyboard layout for the on-screen guide: qwerty (US, ANSI), azerty, qwertz, colemak, dvorak, qwerty-uk (ISO)
    #[arg(short = 'k', long)]
    layout: Option<String>,
    /// Guide under the words: off, keyboard, hands or both (H cycles it in normal mode)
    #[arg(long, value_enum)]
    guide: Option<Guide>,
    /// Show the on-screen keyboard and hands: same as --guide both
    #[arg(long, conflicts_with = "guide")]
    hands: bool,
    /// Color theme: terminal, gruvbox, catppuccin, catppuccin-latte, nord, tokyonight, dracula, or a user theme
    #[arg(long)]
    theme: Option<String>,
    /// Print a commented config.toml with the default values, then exit
    #[arg(long)]
    print_default_config: bool,
    #[command(subcommand)]
    command: Option<Command>,
}

#[derive(clap::Subcommand)]
enum Command {
    /// Search Project Gutenberg's free books, or download one (EPUB) to books_dir
    ///
    /// Searching asks gutenberg.org through curl and prints the matches with their ids;
    /// --get <ID> downloads that book to books_dir (your documents folder by default).
    Gutenberg {
        /// Words to look for in titles and authors
        #[arg(required_unless_present = "get")]
        query: Vec<String>,
        /// Only books in this language: a code like en, fr, de, es, it, pt
        #[arg(short, long)]
        lang: Option<String>,
        /// Download the book with this id (from the search results)
        #[arg(short, long, value_name = "ID", conflicts_with_all = ["query", "lang"])]
        get: Option<u32>,
        /// After --get, start typing the book
        #[arg(long = "type", requires = "get")]
        type_it: bool,
    },
}

/// Runs `claptap gutenberg`; returns a downloaded book to type, if asked for.
fn gutenberg(command: Command, config: &config::Config) -> Result<Option<std::path::PathBuf>, String> {
    let Command::Gutenberg {
        query,
        lang,
        get,
        type_it,
    } = command;
    let dir = config
        .books_dir()
        .ok_or("no folder to download to: set books_dir in config.toml")?;
    if let Some(id) = get {
        let path = gutenberg::download(id, &dir)?;
        println!("{}", path.display());
        return Ok(type_it.then_some(path));
    }
    let hits = gutenberg::search(&query.join(" "), lang.as_deref())?;
    if hits.is_empty() {
        println!("no books found");
        return Ok(None);
    }
    for hit in &hits {
        match hit.author.as_str() {
            "" => println!("{:>7}  {}", hit.id, hit.title),
            author => println!("{:>7}  {} — {author}", hit.id, hit.title),
        }
    }
    println!(
        "\nclaptap gutenberg --get <id> downloads one to {} (add --type to start typing it)",
        settings::tilde(&dir)
    );
    Ok(None)
}

pub fn dirs() -> Option<ProjectDirs> {
    ProjectDirs::from("", "", "claptap")
}

thread_local! {
    /// `CLAPTAP_SEED=<u64>` makes word and stratagem picks reproducible (demo recordings, bug reports).
    static RNG: std::cell::RefCell<rand::rngs::StdRng> = std::cell::RefCell::new(
        match std::env::var("CLAPTAP_SEED").ok().and_then(|s| s.parse().ok()) {
            Some(seed) => rand::SeedableRng::seed_from_u64(seed),
            None => rand::make_rng(),
        },
    );
}

pub fn with_rng<T>(f: impl FnOnce(&mut rand::rngs::StdRng) -> T) -> T {
    RNG.with_borrow_mut(f)
}

fn main() {
    let args = Args::parse();
    if args.print_default_config {
        print!("{}", config::DEFAULT);
        return;
    }
    let mut config = match config::load() {
        Ok(c) => c,
        Err(e) => {
            eprintln!("claptap: {e}");
            std::process::exit(2);
        }
    };
    let mut text_path = args.text.clone();
    if let Some(command) = args.command {
        match gutenberg(command, &config) {
            Ok(Some(path)) => text_path = Some(path),
            Ok(None) => return,
            Err(e) => {
                eprintln!("claptap: {e}");
                std::process::exit(1);
            }
        }
    }
    if let Some(n) = args.time {
        config.time = n;
    }
    if let Some(n) = args.words {
        config.words = n;
    }
    config.mode = match (args.words, args.stratagem, args.time) {
        _ if args.zen => Mode::Zen,
        _ if args.quote.is_some() => Mode::Quote,
        (Some(_), _, _) => Mode::Words,
        (None, true, _) => Mode::Stratagem,
        (None, false, Some(_)) => Mode::Time,
        (None, false, None) => config.mode,
    };
    let lang_flag = args.lang.is_some();
    config.lang = args.lang.unwrap_or(config.lang);
    config.punctuation |= args.punctuation;
    config.numbers |= args.numbers;
    config.layout = args.layout.unwrap_or(config.layout);
    config.guide = match (args.guide, args.hands) {
        (Some(g), _) => g,
        (None, true) => Guide::Both,
        (None, false) => config.guide,
    };
    config.theme = args.theme.unwrap_or(config.theme);
    let mut app = match App::new(&config) {
        Ok(app) => app,
        Err(e) => {
            eprintln!("claptap: {e}");
            std::process::exit(1);
        }
    };

    // Config < state < flags: the last run's choices, minus what the flags set.
    if let Some(path) = state::path() {
        let mut last = state::read(&path);
        if args.zen || args.quote.is_some() || args.words.is_some() || args.stratagem || args.time.is_some() {
            (last.mode, last.length) = (None, None);
        }
        if lang_flag {
            last.lang = None;
        }
        if args.punctuation {
            last.punctuation = None;
        }
        if args.numbers {
            last.numbers = None;
        }
        app.resume(&last);
    }
    if let Some(length) = &args.quote {
        app.set_quote_length(length);
    }
    app.config_path = config::path();
    app.history_path = history::path();
    app.books_path = books::path();
    if let Some(path) = &text_path {
        match text::load(path) {
            Ok(source) => app.load_text(source),
            Err(e) => {
                eprintln!("claptap: {e}");
                std::process::exit(1);
            }
        }
    }
    let mut terminal = ratatui::init();
    // The cursor only shows for `caret = "bar"`; other carets are drawn as styled text.
    let _ = execute!(std::io::stdout(), SetCursorStyle::SteadyBar);
    let result = run(&mut terminal, &mut app);
    // Quitting mid-text keeps the place reached.
    app.save_text_progress();
    if let Some(path) = state::path() {
        let _ = state::save(&path, app.state());
    }
    let _ = execute!(std::io::stdout(), SetCursorStyle::DefaultUserShape);
    ratatui::restore();
    if let Err(e) = result {
        eprintln!("claptap: {e}");
        std::process::exit(1);
    }
}

fn run(terminal: &mut ratatui::DefaultTerminal, app: &mut App) -> std::io::Result<()> {
    loop {
        let now = Instant::now();
        app.tick(now);
        terminal.draw(|f| ui::draw(f, app, now))?;
        // Poll with a timeout so the timer keeps moving while idle.
        if event::poll(Duration::from_millis(100))?
            && let Event::Key(key) = event::read()?
            && key.kind == KeyEventKind::Press
            && app.on_key(key, Instant::now())
        {
            return Ok(());
        }
    }
}
