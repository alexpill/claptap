# claptap

A typing test for the terminal that looks like a terminal tool, not a web page.

Dense, boxed panels and braille graphs in the spirit of `btop`, built with
[ratatui](https://ratatui.rs). Type, get your WPM, accuracy and a per-second graph, and keep a
history of every run.

![claptap demo: a words test with the keyboard guide, then the results graph](docs/demo.gif)

## Features

- **Time and words modes** (15/30/60/120 s, 10/25/50/100 words) with live wpm and accuracy,
  and **zen mode**: type whatever you want, `esc` ends it
- **Quote mode**: real sentences from public-domain books (English, French, German,
  Spanish, Italian and Portuguese; short, medium or long), each checked word for word against its Project Gutenberg text
- **Book mode**: type a `.txt` or `.epub` file over as many sessions as you like, it resumes
  where you stopped; a chapter screen shows your progress and stats per chapter. Free books
  from Project Gutenberg can be searched and downloaded from the command line
- **Results with a graph**: wpm, raw, accuracy, consistency, and a braille chart of your speed
  and errors second by second
- **History and personal bests**: every finished test is appended to a plain JSONL file you
  own; the results show your best with the same settings, or a new one
- **Pace caret**: a second caret to race, moving at your personal best for the same settings
  (or the same quote) or at a fixed speed; its speed is in the typing panel's title and how far
  ahead or behind you are in the live stats. A repeat (`r` on the results screen) races the run
  being repeated as a ghost
- **Difficulty options**: confidence mode (no backspace, or no going back to a previous word),
  blind mode (errors shown only on the results screen), and minimum wpm or accuracy that fail
  the test
- **Word lists**: English, French, German, Spanish, Italian and Portuguese (200, 1k and 10k
  most common words), or your own lists
- **Punctuation and numbers**: capitals, marks, quotes and numbers mixed into the words, with
  French spacing before `; : ! ?` and Spanish `¿ ¡`
- **On-screen keyboard guide**: the next key, which finger to use and two drawn hands, for
  qwerty, azerty, qwertz, colemak, dvorak and qwerty-uk
- **Stratagem drill**: Helldivers-inspired arrow codes against the clock, with arrows or `hjkl`
- **Vim-flavored**: `esc` enters normal mode to change options without leaving the keyboard
- **Settings screen** with live preview, saved to a plain `config.toml` you can also edit by hand
- **Display options** in place of a font size: line width, lines shown, line spacing, caret
  (block, bar, underline), hidden live stats, tty-clock style big digits for the timer and wpm
- **Themes**: follows your terminal's colors by default, or gruvbox, catppuccin, nord,
  tokyonight, dracula, or your own
- **Readable without color**: errors are underlined, struck out or reversed, not only red;
  `NO_COLOR` is respected

claptap is younger than [ttyper](https://github.com/max-niederman/ttyper) or
[smassh](https://github.com/kraanzu/smassh); it focuses on a dense, btop-like look and on stats.
The [roadmap](docs/TODO.md) has what comes next: stats dashboard, code mode, book mode.

## Install

### Prebuilt binaries

Download the archive for your platform from the
[latest release](https://github.com/alexpill/claptap/releases/latest) (Linux x86_64/aarch64,
static; macOS; Windows), extract it and put `claptap` somewhere on your `PATH`.

On macOS the binary isn't signed: if it's blocked, run `xattr -d com.apple.quarantine claptap`.

### Nix

```sh
nix run github:alexpill/claptap
```

Or add the flake as an input and use `packages.<system>.default` or `overlays.default`.

### Cargo

Any Rust toolchain ≥ 1.88 works, no Nix needed:

```sh
cargo install --git https://github.com/alexpill/claptap
```

## Usage

```sh
claptap                    # 30 s test, English
claptap --time 60          # 60 s test
claptap --words 25         # type 25 words
claptap -p -n              # with punctuation (and capitals) and numbers; punct / num in the option bar
claptap --lang french_1k   # built-in: english, french, german, spanish, italian, portuguese (200 words), _1k and _10k variants
claptap --quote short      # a sentence from a book (all, short, medium, long); French with --lang french
claptap --zen              # free typing, no words to copy; esc shows the results
claptap gutenberg alice --lang fr   # search Project Gutenberg's free books (French ones here)
claptap gutenberg --get 5781 --type # download a book to your documents folder and type it
claptap --text book.epub   # type a book (.epub or .txt), resuming where you stopped; curly quotes, «», …, dashes and œ made typeable; the clock pauses after 5 s idle
claptap --stratagem        # stratagem drill: enter arrow codes against the clock
claptap --theme gruvbox    # also catppuccin, catppuccin-latte, nord, tokyonight, dracula
claptap --guide both --layout azerty   # keyboard + hands guide (--hands for short): qwerty (US, default), azerty, qwertz, colemak, dvorak, qwerty-uk
```

### Keys

| Key | Action |
|-----|--------|
| `tab` | restart |
| `r` | on the results screen: the same words again (no personal best; a quote: the same quote) |
| `ctrl+backspace` (or `ctrl+w`, `alt+backspace`) | delete the current word |
| `esc` | normal mode (orange `NORMAL` badge): the option bar gets focus; in zen mode, ends the test |
| `←→` / `hl`, `enter` | in normal mode: move, pick an option |
| `H` | in normal mode: guide under the words: off → both → keyboard → hands |
| `0` | in normal mode, text mode: back to the start of the text |
| `c` | in normal mode, text mode: chapters (progress, stats), `enter` jumps to one |
| `,` | in normal mode: settings (`↑↓`/`jk` move, `←→`/`hl`/`enter` change, saved at once) |
| `?` | in normal mode: help |
| `:` | in normal mode: command palette, every option and action by fuzzy search (`theme…` previews themes, `quote…` finds a quote by its words or author, `open book…`, `search gutenberg…`) |
| `esc` / `q` | in normal mode: back to typing (`INSERT`) / quit |
| `ctrl+c` | quit |

### On-screen keyboard

Opt-in: `H` in normal mode, `--guide` or `guide` in the config: `keyboard`, `hands` or `both`
(`--hands` is `--guide both`), each centered under the words. Below the words, a keyboard in your layout (ANSI for
qwerty/colemak/dvorak, ISO for azerty/qwertz/qwerty-uk) lights up the next key and its finger's
zone, and names the finger to use (plus shift with the other hand for capitals, backspace when the
current word has a mistake), next to two drawn hands with the finger(s) to use filled in.
The `⌨` item in the option bar cycles the layout (turning the guide on) and lights up while the guide is shown;
the language item next to it cycles the word lists the same way.

### Stratagem mode

Inspired by Helldivers: a named stratagem and its arrow code show up, enter it as fast as you can
with the arrow keys or `hjkl`. A wrong input resets the code. Finish as many as possible before
the timer runs out; you get stratagems per minute, accuracy, average time and best streak (codes
entered without a mistake in a row), plus a graph of the time each one took.

### Configuration

The settings screen (`esc` then `,`) changes everything below with a live preview, and saves
each change to the config file, keeping your comments. A read-only config (a home-manager link
into the Nix store, or a file without write permission) is never touched: changes last for the
session, and the screen shows the line to add to your config's source.

Defaults live in `~/.config/claptap/config.toml` (`~/Library/Application Support/claptap` on
macOS); every key is optional and command-line flags override them. Start from the commented
template:

```sh
claptap --print-default-config > ~/.config/claptap/config.toml
```

```toml
mode = "words"           # time, words or stratagem
time = 60                # seconds, time and stratagem modes
words = 50               # words mode
pace = "pb"              # pace caret: off, pb (your personal best) or a speed like 80
errors = "block"         # a wrong key waits for the right letter (default: allow)
lazy = true              # e is enough for é, c for ç (on a keyboard without accents)
confidence = "on"        # on: backspace stays in the current word, max: no backspace
blind = true             # errors aren't shown while typing
min_wpm = 40             # fail the test under this wpm (0 = off)
min_acc = 95             # fail the test under this accuracy % (0 = off)
lang = "french_1k"
layout = "azerty"
guide = "both"           # off, keyboard, hands or both: the guide under the words
vim_mode = false         # hjkl stop acting as arrows
words_dir = "~/typing/words"
theme = "nord"
line_width = 60          # columns of words (the terminal's width still limits it)
lines = 4                # lines of words shown while typing
line_spacing = 1         # blank lines between them
live_stats = false       # hide wpm and accuracy while typing
caret = "bar"            # block, bar or underline
big_digits = true        # time left and wpm in big digits, when the terminal is large enough
```

A terminal app can't change its font size (your terminal does it, often with `ctrl +`/`ctrl -`);
the display keys above give the same comfort. `caret = "bar"` uses the terminal's own cursor,
so it takes the terminal's cursor color rather than the theme's.

A typo or a bad value stops claptap with the line and column of the problem.

### Themes

`terminal` (the default) uses your terminal's own palette. The others paint their own background:
`gruvbox`, `catppuccin`, `catppuccin-latte` (light), `nord`, `tokyonight`, `dracula`.
Make your own in the config, starting from any of them:

```toml
theme = "mine"

[themes.mine]
base = "gruvbox"
accent = "#d3869b"
fingers = ["#d3869b", "#83a598", "#b8bb26", "#fabd2f", "#ebdbb2"]  # pinky, ring, middle, index, thumb
```

`--print-default-config` lists every color you can set. Exact colors need a truecolor terminal
(`COLORTERM=truecolor`); otherwise the nearest of the 256 standard colors is used.
`NO_COLOR` turns colors off.

### Word lists and history

Custom word lists: put whitespace-separated words in `~/.config/claptap/words/<name>.txt`
(or in `words_dir` from the config) and run `claptap --lang <name>`. A file named `english.txt` or `french.txt` replaces the built-in
list. Built-in lists come from [wordfreq](words/README.md) (CC-BY-SA 4.0).

Every finished test is appended to `~/.local/share/claptap/history.jsonl` (abandoned tests are
not saved). The results screen compares the run with your personal best from that file: same
mode, length, word list, punctuation and numbers (the same quote in quote mode, the same round
length for stratagems; zen and text runs have none).

claptap starts where you left it: the mode, length, word list and punctuation / numbers of the
last run, and the recent command palette entries, are kept in `~/.local/share/claptap/state.json`. They come before `config.toml`, and
command-line flags come before both. Delete the file to start from the config again.

## Development

Plain Rust (rustup or your distro's toolchain, ≥ 1.88):

```sh
cargo run -- --words 10
cargo test
cargo clippy --all-targets -- -D warnings
```

With Nix (optional): `nix develop` gives a shell with cargo, clippy, rustfmt and rust-analyzer.
To enter it automatically with direnv, create your own `.envrc` (it is git-ignored):

```sh
echo "use flake" > .envrc && direnv allow
```

## Contributing

Bug reports, word lists and layouts are welcome. See [CONTRIBUTING.md](CONTRIBUTING.md) and the
[roadmap](docs/TODO.md). Changes are listed in [CHANGELOG.md](CHANGELOG.md).

## License

Code: [MIT](LICENSE). Built-in word lists (`words/`): [CC-BY-SA 4.0](words/README.md), from
[wordfreq](https://github.com/rspeer/wordfreq) by Robyn Speer. Quotes (`quotes/`): public-domain
texts, from their Project Gutenberg editions.
