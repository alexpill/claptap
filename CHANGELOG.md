# Changelog

All notable changes to this project are documented here. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/) and the project uses
[semantic versioning](https://semver.org/).

## [Unreleased]

### Fixed

- A `config.toml` from v0.1.0 with `hands = true` starts again: it means `guide = "both"`,
  the app asks to rename it, and changing the guide in the settings screen replaces it.

### Changed

- The word list blocklist is per language: `bite` and `cons` are back in the English 10k list.

### Added

- Personal bests: the results screen shows a new personal best (and by how much), or your
  best with the same mode, length, word list, punctuation and numbers. Quotes compete per
  quote, stratagem rounds per length; zen and text runs have none. Read from `history.jsonl`,
  nothing new is stored.
- Quote mode (`--quote [all|short|medium|long]`, `quote` in the option bar, `mode = "quote"`):
  type a sentence from a public-domain book, in English, French, German, Spanish, Italian or
  Portuguese (the word list's language, cycled by the language item). Each quote was checked against its Project Gutenberg text
  (`scripts/check_quotes.py`); the results show its author and title. Saved as `mode = "quote"`
  with the length filter as `mode_value` and the quote's key in a new optional `quote` field.
  `quote…` in the command palette picks one by its words or author (case and accents don't
  matter, `tab` changes the language).
- Command palette: `:` in normal mode, fuzzy search over every mode, length, setting and
  action (restart, chapters, help, quit); `theme…`, `layout…` and the like open their choices,
  themes preview while you move; recent commands come first. `open book…` lists the books in
  `books_dir`; `search gutenberg…` searches Project Gutenberg (`tab` picks the language) and
  `enter` downloads a result and starts typing it, all without leaving the app.
- Text mode (`--text <file>`): type a plain text file or an EPUB (chapters in reading order,
  named after the book's title) from the start; typographic quotes,
  `…`, dashes, non-breaking spaces and ligatures become what a keyboard types. `esc` ends the
  session; saved as `mode = "text"` with the file name as `language`. The next run on the same
  text resumes where you stopped (`books.json` next to the history, `text_resume = false` to turn
  it off, `0` in normal mode to go back to the start). Each paragraph starts a new line, and a
  Project Gutenberg book's license header and footer are skipped. EPUB chapters: `c` in normal
  mode lists them with your progress and per-chapter stats (wpm, accuracy, time) and jumps to
  one; history records get an optional `chapter` field.
- `claptap gutenberg <words> [--lang fr]` searches Project Gutenberg's free books;
  `--get <id>` downloads one (EPUB) to `books_dir` (new config key and setting, default your
  documents folder), `--type` starts typing it. Needs `curl`.
- Zen mode (`--zen`, `zen` in the option bar, `mode = "zen"`): type freely, no words to
  copy, `esc` ends the test and shows the results. Saved as `mode = "zen"`.
- Word lists for German, Spanish, Italian and Portuguese (200, 1k and 10k words).
- Punctuation and numbers: `punct` and `num` in the option bar, `--punctuation` / `-p` and
  `--numbers` / `-n`, `punctuation` and `numbers` in the config and settings screen. Capitals
  after a sentence end, `. , ? ! ; :`, quotes and brackets, numbers up to 4 digits; French puts
  a space before `; : ! ?`, Spanish opens questions and exclamations with `¿ ¡`. Saved with the result in the history.
- Config file `config.toml` in claptap's config directory (`~/.config/claptap` on Linux):
  default mode, time, words, word list, layout, keyboard guide, `vim_mode`, `words_dir`.
  Command-line flags override it; `--print-default-config` prints a commented template.
  A bad file stops claptap with the line and column of the error.
- `words_dir`: read your own word lists from any folder.
- `vim_mode = false` turns off `hjkl` as arrows (stratagem codes, option bar).
- Themes (`--theme`, `theme` in the config): `terminal` (default, unchanged look), gruvbox,
  catppuccin, catppuccin-latte, nord, tokyonight, dracula, and your own `[themes.<name>]`.
- Settings screen (`,` in normal mode): every config key, changes apply at once (live theme
  preview) and are saved to `config.toml`, keeping your comments. A read-only config (Nix store
  link, no write permission) is never overwritten: changes last for the session and the screen
  shows the line to add.
- Display settings (in the config and the settings screen's `display` group): `line_width`,
  `lines`, `line_spacing`, `live_stats`, `caret` (`block`, `bar`, `underline`) and
  `big_digits`, tty-clock style time left and wpm above the words when they fit.
- `guide = "off" | "keyboard" | "hands" | "both"` (and `--guide`): show the keyboard alone, the
  hands alone or both, centered; `H` cycles off → both → keyboard → hands. `--hands` stays as
  `--guide both`.
- `NO_COLOR` is respected; RGB themes fall back to 256 colors unless `COLORTERM` says truecolor
  (`colors` in the config overrides the detection).

### Changed

- Switching mode in the option bar uses the `time` / `words` values from the config.

## [0.1.0]

First public release.

### Added

- Typing test in time (`--time`) and words (`--words`) modes, with live wpm and accuracy.
- Results screen: wpm, raw, accuracy, consistency, chars, time, and a braille graph of wpm and
  raw speed per second with error markers.
- History of every finished test in `~/.local/share/claptap/history.jsonl`.
- In-app config bar (`esc`): mode, length, word list, keyboard layout.
- Built-in word lists from wordfreq (CC-BY-SA 4.0): `english`, `french` (200 words), plus
  `_1k` and `_10k` variants; user lists in `~/.config/claptap/words/<name>.txt`.
- Stratagem drill (`--stratagem`): enter arrow codes against the clock, with arrows or `hjkl`.
- On-screen keyboard and hands guide (`H` or `--hands`): next key, finger zones, shift and
  backspace hints. Layouts: qwerty, azerty, qwertz, colemak, dvorak (ANSI or ISO per layout),
  qwerty-uk.
- `ctrl+backspace` (also `ctrl+w`, `alt+backspace`) deletes the current word.
- Vim-style normal/insert mode badge and a `?` help popup.
- "Terminal too small" message instead of a broken layout.
- Errors are shown with underline, bold or strike-through, not only color.
- Nix flake (package, overlay, dev shell); plain cargo works without Nix.

[Unreleased]: https://github.com/alexpill/claptap/compare/v0.1.0...HEAD
[0.1.0]: https://github.com/alexpill/claptap/releases/tag/v0.1.0
