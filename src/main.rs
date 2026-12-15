mod app;
mod books;
mod config;
mod display;
mod epub;
mod history;
mod keyboard;
mod settings;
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
    if let Some(n) = args.time {
        config.time = n;
    }
    if let Some(n) = args.words {
        config.words = n;
    }
    config.mode = match (args.words, args.stratagem, args.time) {
        _ if args.zen => Mode::Zen,
        (Some(_), _, _) => Mode::Words,
        (None, true, _) => Mode::Stratagem,
        (None, false, Some(_)) => Mode::Time,
        (None, false, None) => config.mode,
    };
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

    app.config_path = config::path();
    app.history_path = history::path();
    app.books_path = books::path();
    if let Some(path) = &args.text {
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
