use std::time::Instant;

use ratatui::Frame;
use ratatui::layout::{Alignment, Constraint, Flex, Layout, Rect};
use ratatui::style::{Color, Style, Stylize};
use ratatui::symbols::Marker;
use ratatui::text::{Line, Span};
use ratatui::widgets::{Axis, Block, BorderType, Chart, Dataset, GraphType, Padding, Paragraph};

use crate::app::{
    App, ChapterView, GUTENBERG_LANGS, Game, Item, Mode, PaletteList, PaletteView, Screen, SettingsView,
    Toggle,
};
use crate::books::{self, Status};
use crate::display::{self, BIG_HEIGHT, Caret};
use crate::graph;
use crate::keyboard::{self, FINGER_NAMES, Guide, Layout as KeyLayout};
use crate::quotes;
use crate::results;
use crate::settings;
use crate::stats::Pb;
use crate::stratagem::{self, Drill, DrillStats};
use crate::theme::Theme;
use crate::typing::{Next, Stats, Test};

/// Smallest terminal that fits the results summary and graph; the config bar can ask for more.
const MIN_WIDTH: u16 = 70;
const MIN_HEIGHT: u16 = 16;

fn panel(t: &Theme, title: &str) -> Block<'static> {
    Block::bordered()
        .border_type(BorderType::Rounded)
        .style(t.base())
        .border_style(Style::new().fg(t.dim))
        .title(Span::styled(
            format!(" {title} "),
            Style::new().fg(t.accent).bold(),
        ))
}

/// A boxed panel with one column of padding between the border and its text.
fn padded_panel(t: &Theme, title: &str) -> Block<'static> {
    panel(t, title).padding(Padding::horizontal(1))
}

pub fn draw(f: &mut Frame, app: &App, now: Instant) {
    let t = &app.theme;
    f.render_widget(Block::new().style(t.base()), f.area());
    let bar_line = config_bar(app);
    let min_width = MIN_WIDTH.max(bar_line.width() as u16);
    let area = f.area();
    if area.width < min_width || area.height < MIN_HEIGHT {
        let text = vec![
            Line::from("terminal too small".fg(t.error).bold()),
            Line::from(format!(
                "{}×{}, needs {min_width}×{MIN_HEIGHT}",
                area.width, area.height
            )),
            Line::from("ctrl+c quits".fg(t.dim)),
        ];
        let y = area.height.saturating_sub(text.len() as u16) / 2;
        let rect = Rect {
            y: area.y + y,
            height: area.height - y,
            ..area
        };
        f.render_widget(Paragraph::new(text).alignment(Alignment::Center), rect);
        return;
    }
    let [top, bar, body, help] = Layout::vertical([
        Constraint::Length(3),
        Constraint::Length(1),
        Constraint::Fill(1),
        Constraint::Length(1),
    ])
    .areas(f.area());

    let mut mode = app.mode.name().to_string();
    if !app.mode.ends_on_esc() {
        mode = format!("{mode} {}", app.mode.length_label(app.length));
    }
    if let (Mode::Text, Some(source), Some(progress)) = (app.mode, &app.text, app.text_progress(now)) {
        mode = format!("{mode} · {}", source.name);
        if let Some(c) = &progress.chapter {
            mode = format!("{mode} · ch {}/{}", c.index + 1, source.chapters.len());
        }
        mode = format!("{mode} · {}%{}", progress.percent, time_left(progress.left));
    }
    if app.mode.has_words() {
        mode = format!("{mode} · {}", app.lang);
    }
    if app.mode == Mode::Quote {
        mode = format!("{mode} · {}", quotes::language(&app.lang));
    }
    let mut top_block = panel(t, "claptap").title(Line::from(format!(" {mode} ")).right_aligned().fg(t.dim));
    if app.menu.is_some() {
        top_block = top_block.border_style(Style::new().fg(t.normal));
    }
    f.render_widget(Paragraph::new(top_line(app, now)).block(top_block), top);
    f.render_widget(Paragraph::new(bar_line).alignment(Alignment::Center), bar);

    match (&app.screen, &app.game) {
        _ if app.settings.is_some() => draw_settings(f, app, app.settings.as_ref().unwrap(), body),
        _ if app.chapters.is_some() => draw_chapters(f, app, app.chapters.as_ref().unwrap(), body),
        (Screen::Playing, Game::Typing(test)) => match app.layout {
            i if app.guide != Guide::Off && body.height >= KEYBOARD_HEIGHT + words_panel_height(app) + 2 => {
                let [words, keys] =
                    Layout::vertical([Constraint::Fill(1), Constraint::Length(KEYBOARD_HEIGHT)]).areas(body);
                draw_typing(f, app, test, words, now);
                draw_keyboard(f, t, &keyboard::LAYOUTS[i], test.next_key(), app.guide, keys);
            }
            _ => draw_typing(f, app, test, body, now),
        },
        (Screen::Playing, Game::Stratagem(drill)) => draw_stratagem(f, t, drill, body, now),
        (Screen::Results(stats), _) => draw_results(f, app, stats, body),
        (Screen::StratagemResults(stats), _) => draw_stratagem_results(f, t, stats, app.pb, body),
    }

    let vim = app.config.vim_mode;
    let keys: &[(&str, &str)] = if let Some(view) = &app.settings {
        match view.editing {
            Some(_) => &[("enter", "keep"), ("esc", "cancel")],
            None => &[
                (if vim { "↑↓ jk" } else { "↑↓" }, "move"),
                (if vim { "←→ hl" } else { "←→" }, "change"),
                ("enter", "change / edit"),
                ("esc", "back"),
            ],
        }
    } else if let Some(view) = &app.palette {
        match view.list {
            PaletteList::Gutenberg(_) => &[
                ("tab", "language"),
                ("↑↓", "move"),
                ("enter", "search / download"),
                ("esc", "back"),
            ],
            _ => &[("↑↓", "move"), ("enter", "run"), ("esc", "back")],
        }
    } else if app.chapters.is_some() {
        &[
            (if vim { "↑↓ jk" } else { "↑↓" }, "move"),
            ("enter", "type from this chapter"),
            ("esc", "back"),
        ]
    } else if app.menu.is_some() {
        &[
            (if vim { "←→ hl" } else { "←→" }, "move"),
            ("enter", "select"),
            (",", "settings"),
            (":", "commands"),
            ("?", "help"),
            ("esc", "back"),
            ("q", "quit"),
        ]
    } else {
        match (&app.screen, app.mode) {
            (Screen::Playing, Mode::Stratagem) => &[
                (
                    if app.config.vim_mode {
                        "←↓↑→ hjkl"
                    } else {
                        "←↓↑→"
                    },
                    "code",
                ),
                ("tab", "restart"),
                ("esc", "normal mode"),
                ("ctrl+c", "quit"),
            ],
            (Screen::Playing, m) if m.ends_on_esc() && app.game.started() => {
                &[("tab", "restart"), ("esc", "finish"), ("ctrl+c", "quit")]
            }
            _ if app.can_repeat() => &[
                ("tab", "next test"),
                ("r", "same words again"),
                ("esc", "normal mode"),
                ("ctrl+c", "quit"),
            ],
            _ => &[("tab", "restart"), ("esc", "normal mode"), ("ctrl+c", "quit")],
        }
    };
    let line = match &app.error {
        Some(e) => Line::from(e.clone().fg(t.error)),
        None => Line::from_iter(
            keys.iter()
                .flat_map(|(k, a)| [k.fg(t.accent), format!(" {a}  ").fg(t.dim)]),
        ),
    };
    f.render_widget(Paragraph::new(line).alignment(Alignment::Center), help);
    // Vim-style mode badge, bottom left.
    let (badge, color) = if app.menu.is_some() {
        (" NORMAL ", t.normal)
    } else {
        (" INSERT ", t.accent)
    };
    f.render_widget(
        Paragraph::new(Span::styled(badge, t.on(color).bold())),
        Rect {
            width: badge.len() as u16,
            ..help
        },
    );

    if let Some(view) = &app.palette {
        draw_palette(f, app, view, body);
    }
    if app.help {
        draw_help(f, t, f.area(), app.config.vim_mode);
    }
}

/// Rows of commands shown at once.
const PALETTE_ROWS: usize = 12;

/// Command palette under the top bar: the query line, then the matching commands.
fn draw_palette(f: &mut Frame, app: &App, view: &PaletteView, area: Rect) {
    let t = &app.theme;
    let matches = app.palette_matches();
    let width = area.width.saturating_sub(4).min(72);
    let rows = matches.len().clamp(1, PALETTE_ROWS);
    let height = (rows as u16 + 4).min(area.height);
    let rect = Rect {
        x: area.x + (area.width - width) / 2,
        y: area.y,
        width,
        height,
    };
    let title = match &view.list {
        PaletteList::Main => "commands".into(),
        PaletteList::Choices(field) => format!("{}…", field.key()),
        PaletteList::Books => "open book".into(),
        PaletteList::Gutenberg(search) => match GUTENBERG_LANGS[search.lang] {
            "" => "project gutenberg · any language".into(),
            lang => format!("project gutenberg · {lang}"),
        },
        PaletteList::Quotes(lang) => format!("quotes · {}", App::quote_lang(*lang)),
    };
    let block = panel(t, &title)
        .border_style(Style::new().fg(t.normal))
        .padding(ratatui::widgets::Padding::horizontal(1));
    let inner = block.inner(rect);
    f.render_widget(ratatui::widgets::Clear, rect);
    f.render_widget(block, rect);
    let [query, status, list] =
        Layout::vertical([Constraint::Length(1), Constraint::Length(1), Constraint::Fill(1)]).areas(inner);
    let prompt = Line::from(vec![
        ":".fg(t.normal).bold(),
        view.query.clone().into(),
        Span::styled(" ", Style::new().reversed()),
    ]);
    f.render_widget(Paragraph::new(prompt), query);
    if let Some(text) = &view.status {
        f.render_widget(Paragraph::new(text.clone().fg(t.dim)), status);
    }
    let first = (view.cursor + 1).saturating_sub(list.height as usize);
    let lines: Vec<Line> = match matches.is_empty() {
        true if view.list != PaletteList::Main => Vec::new(),
        true => vec![Line::from("no matching command".fg(t.dim))],
        false => matches
            .iter()
            .enumerate()
            .skip(first)
            .take(list.height as usize)
            .map(|(i, e)| {
                let room = (list.width as usize).saturating_sub(e.label.chars().count() + 1);
                let hint: String = e.hint.chars().take(room).collect();
                let pad = room - hint.chars().count();
                let line = Line::from(vec![
                    e.label.clone().into(),
                    " ".repeat(pad + 1).into(),
                    hint.fg(t.dim),
                ]);
                if i == view.cursor {
                    line.patch_style(t.on(t.normal))
                } else {
                    line
                }
            })
            .collect(),
    };
    f.render_widget(Paragraph::new(lines), list);
}

const HELP: &[(&str, &[(&str, &str)])] = &[
    (
        "typing",
        &[
            ("tab", "restart the test"),
            ("r", "results: same words again (no personal best)"),
            ("esc", "normal mode (drops the test)"),
            ("ctrl+c", "quit"),
        ],
    ),
    ("zen, text", &[("esc", "finish the test, see the results")]),
    ("stratagem", &[("←↓↑→ / hjkl", "enter the code")]),
    (
        "normal mode",
        &[
            ("←→ / hl", "move in the option bar"),
            ("enter / space", "pick the option"),
            ("H", "guide: off, both, keyboard, hands"),
            ("0", "text mode: back to the start of the text"),
            ("c", "text mode: chapters, jump to one"),
            (":", "command palette: every option and action, fuzzy search"),
            (",", "settings (saved to config.toml)"),
            ("?", "this help"),
            ("esc", "back to typing"),
            ("q", "quit"),
        ],
    ),
];

fn draw_help(f: &mut Frame, t: &Theme, area: Rect, vim: bool) {
    let mut lines = Vec::new();
    for (section, keys) in HELP {
        if !lines.is_empty() {
            lines.push(Line::default());
        }
        lines.push(Line::from(section.fg(t.accent).bold()));
        for (key, action) in keys.iter() {
            let key = match key.split_once(" / ") {
                Some((arrows, "hl" | "hjkl")) if !vim => arrows,
                _ => key,
            };
            lines.push(Line::from(vec![format!("  {key:<15}").bold(), action.fg(t.dim)]));
        }
    }
    lines.push(Line::default());
    lines.push(Line::from("any key to close".fg(t.dim)).centered());
    let height = lines.len() as u16 + 2;
    let rect = centered(area, 56.min(area.width), height.min(area.height));
    f.render_widget(ratatui::widgets::Clear, rect);
    let block = panel(t, "help").padding(ratatui::widgets::Padding::horizontal(1));
    f.render_widget(Paragraph::new(lines).block(block), rect);
}

/// ` · ~12m left`, or nothing without an estimate.
fn time_left(secs: Option<f64>) -> String {
    secs.map_or(String::new(), |s| {
        format!(" · ~{} left", short_duration(s.max(60.0)))
    })
}

/// `4m`, `1h05` from seconds.
fn short_duration(secs: f64) -> String {
    let m = (secs / 60.0).round() as u64;
    if m < 60 {
        format!("{m}m")
    } else {
        format!("{}h{:02}", m / 60, m % 60)
    }
}

/// Chapter list of the book in text mode: progress, words and stats from the history.
fn draw_chapters(f: &mut Frame, app: &App, view: &ChapterView, area: Rect) {
    let t = &app.theme;
    let Some(source) = &app.text else { return };
    let position = app.text_position().unwrap_or(app.text_start);
    let width = area.width.saturating_sub(4).min(100);
    // Title column: what's left after the marker and the stats columns.
    const STATS: usize = 40;
    let title_width = (width as usize).saturating_sub(4 + STATS).max(10);
    let mut lines = vec![Line::from(
        format!(
            "    {:<title_width$} {:>7} {:>5} {:>5} {:>5} {:>6}",
            "chapter", "words", "runs", "wpm", "acc", "time"
        )
        .fg(t.dim),
    )];
    for (i, chapter) in source.chapters.iter().enumerate() {
        let range = source.chapter_words(i);
        let words = range.len();
        let (mark, mark_style) = match books::status(range, position) {
            Status::Done => ("✓".to_string(), Style::new().fg(t.accent)),
            Status::Current(pct) => (format!("{pct:>2}%"), Style::new().fg(t.normal).bold()),
            Status::NotStarted => (String::new(), Style::new()),
        };
        let title: String = chapter.title.chars().take(title_width).collect();
        let s = &view.stats[i];
        let stats = match s.sessions {
            0 => format!("{words:>7} {:>5} {:>5} {:>5} {:>6}", "", "", "", ""),
            n => format!(
                "{words:>7} {n:>5} {:>5.0} {:>4.0}% {:>6}",
                s.wpm,
                s.accuracy,
                short_duration(s.seconds)
            ),
        };
        let row = vec![
            Span::styled(format!("{mark:>3} "), mark_style),
            format!("{title:<title_width$}").into(),
            format!(" {stats}").fg(t.dim),
        ];
        let mut line = Line::from(row);
        if i == view.cursor {
            line = line.patch_style(t.on(t.normal));
        }
        lines.push(line);
    }
    let height = (lines.len() as u16 + 2).min(area.height);
    let rect = centered(area, width + 4, height);
    let title = format!("{} · {} chapters", source.name, source.chapters.len());
    let block = panel(t, &title).padding(ratatui::widgets::Padding::horizontal(1));
    let inner = block.inner(rect);
    // Keep the header, scroll the chapters so the cursor stays visible.
    let room = (inner.height as usize).saturating_sub(1).max(1);
    let first = (view.cursor + 1).saturating_sub(room);
    lines.drain(1..1 + first);
    f.render_widget(Paragraph::new(lines).block(block), rect);
}

/// Settings list by group, the selected row highlighted, its description and the file below.
fn draw_settings(f: &mut Frame, app: &App, view: &SettingsView, area: Rect) {
    let t = &app.theme;
    let mut lines = Vec::new();
    let mut cursor_line = 0;
    let mut fields = settings::fields().enumerate();
    for (group, group_fields) in settings::GROUPS {
        if !lines.is_empty() {
            lines.push(Line::default());
        }
        lines.push(Line::from(group.fg(t.accent).bold()));
        for (i, field) in fields.by_ref().take(group_fields.len()) {
            let selected = i == view.cursor;
            if selected {
                cursor_line = lines.len();
            }
            let label = format!("  {:<12}", field.key());
            let value = settings::value(&app.config, field);
            let row = match (selected, &view.editing) {
                (true, Some(text)) => vec![
                    label.bold(),
                    text.clone().into(),
                    Span::styled(" ", Style::new().reversed()),
                ],
                (true, None) if field.is_text() => {
                    vec![label.bold(), Span::styled(format!(" {value} "), t.on(t.normal))]
                }
                (true, None) => vec![
                    label.bold(),
                    Span::styled(format!(" ‹ {value} › "), t.on(t.normal)),
                ],
                (false, _) => vec![label.fg(t.dim), format!(" {value}").into()],
            };
            lines.push(Line::from(row));
        }
    }
    let field = settings::fields().nth(view.cursor).unwrap();
    let status: Line = match (&app.config_path, app.config_read_only, &app.unsaved) {
        (None, _, _) => "not saved: no config directory".fg(t.dim).into(),
        (Some(p), false, _) => format!("saved to {}", settings::tilde(p)).fg(t.dim).into(),
        (Some(_), true, None) => "config.toml is read-only (managed by Nix?): changes last until you quit"
            .fg(t.dim)
            .into(),
        (Some(_), true, Some(line)) => Line::from(vec![
            "read-only config, to keep it add: ".fg(t.dim),
            line.clone().fg(t.accent).bold(),
        ]),
    };

    const FOOTER: u16 = 5;
    let width = area.width.saturating_sub(4).min(76);
    let height = (lines.len() as u16 + FOOTER + 2).min(area.height);
    let rect = centered(area, width, height);
    let block = panel(t, "settings").padding(ratatui::widgets::Padding::horizontal(1));
    let inner = block.inner(rect);
    f.render_widget(block, rect);
    let [list, _, about, file] = Layout::vertical([
        Constraint::Fill(1),
        Constraint::Length(1),
        Constraint::Length(2),
        Constraint::Length(2),
    ])
    .areas(inner);
    // Scroll so the selected row stays visible on short terminals.
    let first = cursor_line.saturating_sub((list.height as usize).saturating_sub(1));
    let shown: Vec<Line> = lines.into_iter().skip(first).collect();
    f.render_widget(Paragraph::new(shown), list);
    f.render_widget(
        Paragraph::new(field.about().fg(t.dim)).wrap(ratatui::widgets::Wrap { trim: true }),
        about,
    );
    f.render_widget(
        Paragraph::new(status).wrap(ratatui::widgets::Wrap { trim: true }),
        file,
    );
}

/// Monkeytype-style option bar: dim until focused with esc, current choices highlighted.
fn config_bar(app: &App) -> Line<'static> {
    let t = &app.theme;
    let items = app.menu_items();
    let mut spans = Vec::new();
    for (i, item) in items.iter().enumerate() {
        if i > 0 && std::mem::discriminant(item) != std::mem::discriminant(&items[i - 1]) {
            spans.push(" │ ".fg(t.dim));
        } else if i > 0 {
            spans.push(" ".into());
        }
        let label = match item {
            Item::Mode(m) => m.name().to_string(),
            Item::Length(n) => app.mode.length_label(*n),
            Item::Toggle(Toggle::Punctuation) => "punct".into(),
            Item::Toggle(Toggle::Numbers) => "num".into(),
            Item::Lang if app.mode == Mode::Quote => quotes::language(&app.lang).into(),
            Item::Lang => app.lang.clone(),
            Item::Keyboard => format!("⌨ {}", keyboard::LAYOUTS[app.layout].name),
        };
        let mut style = match (app.is_selected(item), app.menu.is_some()) {
            (true, _) => Style::new().fg(t.accent).bold(),
            (false, true) => Style::new(),
            (false, false) => Style::new().fg(t.dim),
        };
        if app.menu == Some(i) {
            style = style.patch(t.on(t.normal));
        }
        spans.push(Span::styled(label, style));
    }
    Line::from(spans)
}

fn top_line(app: &App, now: Instant) -> Line<'static> {
    let t = &app.theme;
    if !matches!(app.screen, Screen::Playing) {
        // The results show the final stats; the top bar says which test they are for.
        return Line::from(vec![" test ".fg(t.dim), app.test_items().join(" · ").fg(t.text)]);
    }
    let stat = |label: &'static str, value: String| [format!(" {label} ").fg(t.dim), value.bold()];
    let left = |elapsed: f64| format!("{:.0}s", (app.length as f64 - elapsed).max(0.0).ceil());
    let stats = match &app.game {
        Game::Typing(test) => {
            let (label, mut value) = counter(app, test, now);
            if label != "words" {
                value.push('s');
            }
            let live = app.config.live_stats.then(|| {
                let mut stats = vec![stat("wpm", format!("{:.0}", test.live_wpm(now)))];
                if !test.blind {
                    stats.push(stat("acc", format!("{:.0}%", test.live_accuracy())));
                }
                stats
                    .into_iter()
                    .flatten()
                    .chain(
                        app.racer()
                            .and_then(|racer| test.pace_gap(racer, now))
                            .filter(|_| !test.finished())
                            .into_iter()
                            .flat_map(|gap| stat("pace", format!("{gap:+}"))),
                    )
                    .collect::<Vec<_>>()
            });
            let paused = test.paused(now).then(|| " paused".fg(t.accent).bold());
            [
                live.unwrap_or_default(),
                stat(label, value).to_vec(),
                paused.into_iter().collect(),
            ]
            .concat()
        }
        Game::Stratagem(d) => [
            stat("done", d.times.len().to_string()),
            stat("streak", d.streak.to_string()),
            stat("acc", format!("{:.0}%", d.accuracy())),
            stat("left", left(d.elapsed(now))),
        ]
        .concat(),
    };
    Line::from(stats)
}

/// Time left (or words done) for the top bar and the big digits.
fn counter(app: &App, test: &Test, now: Instant) -> (&'static str, String) {
    match app.mode {
        Mode::Zen => ("time", format!("{:.0}", test.elapsed(now).floor())),
        Mode::Text => (
            "words",
            format!(
                "{}/{}",
                app.text_position().unwrap_or(0),
                app.text.as_ref().map_or(0, |s| s.words.len())
            ),
        ),
        Mode::Words | Mode::Quote => (
            "words",
            format!(
                "{}/{}",
                test.typed.len() - usize::from(!test.finished()),
                test.words.len()
            ),
        ),
        _ => (
            "left",
            format!("{:.0}", (app.length as f64 - test.elapsed(now)).max(0.0).ceil()),
        ),
    }
}

/// Height of the words panel with the configured lines and spacing, borders included.
fn words_panel_height(app: &App) -> u16 {
    display::rows(app.config.lines as usize, app.config.line_spacing as usize) as u16 + 2
}

fn draw_typing(f: &mut Frame, app: &App, test: &Test, area: Rect, now: Instant) {
    let (t, c) = (&app.theme, &app.config);
    let width = area.width.saturating_sub(4).min(c.line_width as u16);
    let spacing = c.line_spacing as usize;
    let visible = display::fit_lines(c.lines as usize, spacing, area.height.saturating_sub(2) as usize);
    let height = display::rows(visible, spacing) as u16 + 2;

    // Big digits above the panel, only when they fit around it.
    let big = c
        .big_digits
        .then(|| big_digits(app, test, now))
        .filter(|(lines, w)| *w <= area.width && height + (lines.len() as u16) < area.height)
        .map(|(lines, _)| lines);
    let big_height = big.as_ref().map_or(0, |b| b.len() as u16 + 1);
    // Text mode with chapters: the chapter, how far in and the time left, under the panel.
    let chapter = app
        .text_progress(now)
        .and_then(|p| p.chapter)
        .filter(|_| height + big_height < area.height);
    let info_height = u16::from(chapter.is_some());
    let group = centered(area, area.width, height + big_height + info_height);
    let [digits, _, mid, info] = Layout::vertical([
        Constraint::Length(big_height.saturating_sub(1)),
        Constraint::Length(big_height.min(1)),
        Constraint::Length(height),
        Constraint::Length(info_height),
    ])
    .areas(group);
    if let Some(c) = chapter {
        let line = Line::from(vec![
            c.title.fg(t.normal).bold(),
            format!(" · {}%{}", c.percent, time_left(c.left)).fg(t.dim),
        ]);
        f.render_widget(Paragraph::new(line).alignment(Alignment::Center), info);
    }
    if let Some(lines) = big {
        f.render_widget(Paragraph::new(lines).alignment(Alignment::Center), digits);
    }
    let [_, rect, _] = Layout::horizontal([
        Constraint::Fill(1),
        Constraint::Length(width + 4),
        Constraint::Fill(1),
    ])
    .areas(mid);

    let title = if test.started() { "typing" } else { "start typing" };
    let title = match app.pace_label() {
        Some(pace) => format!("{title} · {pace}"),
        None => title.to_string(),
    };
    let block = panel(t, &title).padding(ratatui::widgets::Padding::horizontal(1));
    let inner = block.inner(rect);
    let pace = app.racer().and_then(|racer| test.pace_position(racer, now));
    let (lines, starts, (cursor_line, cursor_col)) =
        word_lines(t, c.caret, test, pace, width as usize, &app.paragraph_breaks());
    // Text mode: titles between the lines, read but not typed.
    let (mut lines, mut cursor_line, titles) =
        with_asides(t, &app.text_asides(), lines, &starts, cursor_line, width as usize);
    // A resumed text: the end of what was typed before, above, read-only.
    let context = context_lines(t, app, width as usize);
    cursor_line += context.len();
    lines.splice(0..0, context);
    // Titles right above the caret's line stay in view when they fit.
    let first = display::first_visible(cursor_line, lines.len(), visible)
        .min(cursor_line - titles.min(visible.saturating_sub(1)));
    let mut shown = Vec::new();
    for line in lines.into_iter().skip(first).take(visible) {
        if !shown.is_empty() {
            shown.extend(std::iter::repeat_n(Line::default(), spacing));
        }
        shown.push(line);
    }
    f.render_widget(Paragraph::new(shown).block(block), rect);
    // The bar caret is the terminal's own cursor (bar-shaped by main); hidden behind menus.
    if c.caret == Caret::Bar && app.menu.is_none() && !app.help && cursor_line >= first {
        let y = inner.y + ((cursor_line - first) * (spacing + 1)) as u16;
        let x = inner.x + cursor_col as u16;
        if y < inner.bottom() && x < inner.right() {
            f.set_cursor_position((x, y));
        }
    }
}

/// `lines` (each starting at word `starts[i]`) with the titles put before the line of their word,
/// or after the last line for the text's end; the caret's line moved down accordingly, and the
/// number of title lines right above it.
fn with_asides(
    t: &Theme,
    asides: &[(usize, &crate::text::Aside)],
    lines: Vec<Line<'static>>,
    starts: &[usize],
    cursor_line: usize,
    width: usize,
) -> (Vec<Line<'static>>, usize, usize) {
    if asides.is_empty() {
        return (lines, cursor_line, 0);
    }
    let title = |a: &crate::text::Aside| -> Vec<Line<'static>> {
        let style = if a.major {
            Style::new().fg(t.accent).bold()
        } else {
            Style::new().fg(t.dim).bold()
        };
        let words: Vec<&str> = a.text.split_whitespace().collect();
        let lens: Vec<usize> = words.iter().map(|w| w.chars().count()).collect();
        display::wrap(&lens, width, &[])
            .into_iter()
            .map(|r| Line::styled(words[r].join(" "), style))
            .collect()
    };
    let (mut out, mut cursor, mut titles) = (Vec::new(), cursor_line, 0);
    let mut next = asides.iter().peekable();
    for (i, line) in lines.into_iter().enumerate() {
        while let Some((_, a)) = next.next_if(|(at, _)| *at <= starts[i]) {
            let shown = title(a);
            if i <= cursor_line {
                cursor += shown.len();
            }
            if i == cursor_line {
                titles += shown.len();
            }
            out.extend(shown);
        }
        out.push(line);
    }
    for (_, a) in next {
        out.extend(title(a));
    }
    (out, cursor, titles)
}

/// The last lines of `App::text_context`, drawn like typed words.
fn context_lines(t: &Theme, app: &App, width: usize) -> Vec<Line<'static>> {
    const KEEP: usize = 2;
    let (words, breaks) = app.text_context();
    if words.is_empty() {
        return Vec::new();
    }
    let lens: Vec<usize> = words.iter().map(|w| w.chars().count()).collect();
    let ranges = display::wrap(&lens, width, &breaks);
    let skip = ranges.len().saturating_sub(KEEP);
    ranges
        .into_iter()
        .skip(skip)
        .map(|r| Line::from(words[r].join(" ")).fg(t.text))
        .collect()
}

/// tty-clock style time left (or words done) and wpm, with small labels under them, and their width.
fn big_digits(app: &App, test: &Test, now: Instant) -> (Vec<Line<'static>>, u16) {
    let t = &app.theme;
    let mut items = vec![(counter(app, test, now), t.text)];
    if app.config.live_stats {
        items.push((("wpm", format!("{:.0}", test.live_wpm(now))), t.accent));
    }
    let drawn: Vec<_> = items
        .into_iter()
        .filter_map(|((label, value), color)| Some((label, display::big(&value)?, color)))
        .collect();
    const GAP: &str = "        ";
    let mut lines: Vec<Line> = (0..BIG_HEIGHT)
        .map(|row| {
            let spans = drawn.iter().enumerate().flat_map(|(i, (_, rows, color))| {
                let gap = if i > 0 { GAP } else { "" };
                [
                    gap.into(),
                    Span::styled(rows[row].clone(), Style::new().fg(*color)),
                ]
            });
            Line::from_iter(spans)
        })
        .collect();
    let labels = drawn.iter().enumerate().flat_map(|(i, (label, rows, _))| {
        let gap = if i > 0 { GAP } else { "" };
        let w = rows[0].chars().count();
        [gap.into(), format!("{label:^w$}").fg(t.dim)]
    });
    lines.push(Line::from_iter(labels));
    let width = lines[0].width() as u16;
    (lines, width)
}

/// The caret on a character (or the space after a word) in the chosen style.
fn caret(t: &Theme, caret: Caret, style: Style) -> Style {
    match caret {
        Caret::Block => style.reversed(),
        Caret::Underline => style.fg(t.accent).bold().underlined(),
        Caret::Bar => style,
    }
}

/// The pace caret: the colored background of the next key, so it never reads as the real caret.
fn pace_style(t: &Theme) -> Style {
    t.on(t.dim)
}

/// Wraps the words into lines of at most `width` columns; returns the lines and the
/// caret's line and column. `pace` is the pace caret's (word, character), see `Test::pace_position`.
fn word_lines(
    t: &Theme,
    style_choice: Caret,
    test: &Test,
    pace: Option<(usize, usize)>,
    width: usize,
    breaks: &[usize],
) -> (Vec<Line<'static>>, Vec<usize>, (usize, usize)) {
    let current = test.typed.len() - 1;
    // A refused wrong key (`errors = "block"`) turns the caret red until the right one.
    let blocked = |style: Style| {
        if test.blocked() && !test.blind {
            style.fg(t.error).bold()
        } else {
            style
        }
    };
    let typed_chars =
        |i: usize| -> Vec<char> { test.typed.get(i).map(|t| t.chars().collect()).unwrap_or_default() };
    let lens: Vec<usize> = test
        .words
        .iter()
        .enumerate()
        .map(|(i, w)| w.chars().count().max(typed_chars(i).len()))
        .collect();
    let ranges = display::wrap(&lens, width, breaks);
    let starts = ranges.iter().map(|r| r.start).collect();
    let cursor_line = display::line_of(&ranges, current);
    let cursor_col = ranges[cursor_line]
        .clone()
        .take_while(|&i| i < current)
        .map(|i| lens[i] + 1)
        .sum::<usize>()
        + typed_chars(current).len();
    let mut lines = Vec::new();

    for range in ranges {
        let mut line = Line::default();
        for i in range {
            let target: Vec<char> = test.words[i].chars().collect();
            let typed = typed_chars(i);
            let len = lens[i];
            for j in 0..len {
                let (ch, mut style) = match (target.get(j), typed.get(j)) {
                    // Blind mode: typed letters look right, errors wait for the results screen.
                    (Some(want), Some(_)) if test.blind => (*want, Style::new().fg(t.text)),
                    (None, Some(c)) if test.blind => (*c, Style::new().fg(t.text)),
                    (Some(want), None) if test.blind => (*want, Style::new().fg(t.dim)),
                    (Some(want), Some(c)) if want == c => (*want, Style::new().fg(t.text)),
                    // Never color alone: wrong is bold + underlined, extra is struck out, missed is dim + underlined.
                    (Some(want), Some(_)) => (*want, Style::new().fg(t.error).bold().underlined()),
                    // Extra characters typed past the end of the word.
                    (None, Some(c)) => (*c, Style::new().fg(t.error).crossed_out()),
                    (Some(want), None) if i < current => (*want, Style::new().fg(t.dim).underlined()),
                    (Some(want), None) => (*want, Style::new().fg(t.dim)),
                    (None, None) => unreachable!(),
                };
                if i == current && j == typed.len() {
                    style = blocked(caret(t, style_choice, style));
                } else if pace == Some((i, j)) && j < target.len() {
                    style = style.patch(pace_style(t));
                }
                line.push_span(Span::styled(ch.to_string(), style));
            }
            let space = if i == current && typed.len() >= len {
                blocked(caret(t, style_choice, Style::new()))
            } else if pace.is_some_and(|(w, c)| w == i && c >= target.len()) {
                pace_style(t)
            } else {
                Style::new()
            };
            line.push_span(Span::styled(" ", space));
        }
        lines.push(line);
    }
    (lines, starts, (cursor_line, cursor_col))
}

fn centered(area: Rect, width: u16, height: u16) -> Rect {
    let [_, mid, _] = Layout::vertical([
        Constraint::Fill(1),
        Constraint::Length(height),
        Constraint::Fill(1),
    ])
    .areas(area);
    let [_, rect, _] = Layout::horizontal([
        Constraint::Fill(1),
        Constraint::Length(width),
        Constraint::Fill(1),
    ])
    .areas(mid);
    rect
}

fn draw_stratagem(f: &mut Frame, t: &Theme, drill: &Drill, area: Rect, now: Instant) {
    let rect = centered(area, area.width.saturating_sub(4).min(64), 9);
    let current = drill.current();
    let flash = drill.last_error.is_some_and(|t| now - t < stratagem::FLASH);
    let arrows: Vec<Span> = current
        .code
        .iter()
        .enumerate()
        .flat_map(|(i, d)| {
            let style = match (flash, i < drill.progress) {
                // Reversed so the flash reads without color, unlike the bold done arrows.
                (true, _) => Style::new().fg(t.error).bold().reversed(),
                (false, true) => Style::new().fg(t.accent).bold(),
                // Done arrows are bold + colored, pending ones dim: readable without color too.
                (false, false) => Style::new().fg(t.dim),
            };
            [Span::styled(d.arrow(), style), "   ".into()]
        })
        .collect();
    let next: Vec<&str> = drill.queue[1..]
        .iter()
        .map(|&i| stratagem::BUILTIN[i].name)
        .collect();
    let text = vec![
        Line::default(),
        Line::from(current.name.bold()),
        Line::default(),
        Line::from(arrows),
        Line::default(),
        Line::from(format!("next: {}", next.join(" · ")).fg(t.dim)),
    ];
    let title = if drill.started() {
        "stratagem"
    } else {
        "enter the code to start"
    };
    f.render_widget(
        Paragraph::new(text)
            .alignment(Alignment::Center)
            .block(panel(t, title)),
        rect,
    );
}

const KEYBOARD_HEIGHT: u16 = 9;
/// Left offset of each key row, in columns: ISO stagger with 4-column keys (tab 1.5, caps 1.75, shift 1.25).
/// ISO; on ANSI the bottom row starts one key further right (wide left shift).
const ROW_OFFSETS: [usize; 4] = [0, 6, 7, 5];
const ANSI_BOTTOM_OFFSET: usize = 9;
const ROW_PREFIX: [&str; 4] = ["", " ⇥", " ⇪", " ⇧"];
const ROW_SUFFIX: [&str; 4] = [" ⌫", "", "", "  ⇧"];
/// Columns where the space bar starts (under C on QWERTY) and its width.
const SPACE_AT: usize = 17;
const SPACE_WIDTH: usize = 19;

const FINGER_KIND: [usize; 9] = [0, 1, 2, 3, 3, 2, 1, 0, 4];
const FINGER_SHORT: [&str; 5] = ["pinky", "ring", "middle", "index", "thumb"];

fn finger_color(t: &Theme, finger: u8, vivid: bool) -> Color {
    // Same colors on both hands, from the theme's (vivid, dim) pair per finger kind.
    let (v, d) = t.fingers[FINGER_KIND[finger as usize]];
    if vivid { v } else { d }
}

/// Key cell: dim background of its finger's color, vivid when that finger is up next,
/// white for the key itself (bold too, so it never relies on color alone).
fn key_style(t: &Theme, finger: u8, active: &[u8], target: bool) -> Style {
    match (target, active.contains(&finger)) {
        (true, _) => t.on(t.target).bold(),
        (false, true) => Style::new().bg(finger_color(t, finger, true)).fg(t.on_color),
        (false, false) => Style::new().bg(finger_color(t, finger, false)).fg(t.key),
    }
}

/// The guide under the words: the board with the key hint, the hands, or both side by side;
/// centered either way.
fn draw_keyboard(f: &mut Frame, t: &Theme, layout: &KeyLayout, next: Option<Next>, guide: Guide, area: Rect) {
    let hint = next.map(|n| layout.hint(n));
    let active: &[u8] = hint.as_ref().map_or(&[], |h| &h.fingers);
    let target = hint.as_ref().and_then(|h| h.key.as_ref());
    let shift_on = target.is_some_and(|k| k.shift);

    let mut lines = Vec::new();
    for (row, keys) in layout.rows.iter().enumerate() {
        let prefix_style = if row == 3 && shift_on && active.contains(&0) {
            Style::new().fg(finger_color(t, 0, true)).bold()
        } else {
            t.dim.into()
        };
        let mut spans = vec![Span::styled(
            format!(
                "{:<w$}",
                ROW_PREFIX[row],
                w = if row == 3 && !layout.iso {
                    ANSI_BOTTOM_OFFSET
                } else {
                    ROW_OFFSETS[row]
                }
            ),
            prefix_style,
        )];
        for (col, k) in keys.chars().enumerate() {
            let is_target = target.is_some_and(|t| (t.row, t.col) == (row, col));
            let mut style = key_style(t, layout.finger(row, col), active, is_target);
            // The bumps on F and J (home row index keys).
            if row == 2 && (col == 3 || col == 6) {
                style = style.underlined();
            }
            spans.push(Span::styled(format!(" {k} "), style));
            spans.push(" ".into());
        }
        let suffix_style = match (row, next) {
            (0, Some(Next::Backspace)) => Style::new().fg(t.error).bold(),
            (3, _) if shift_on && active.contains(&7) => Style::new().fg(finger_color(t, 7, true)).bold(),
            _ => t.dim.into(),
        };
        spans.push(Span::styled(ROW_SUFFIX[row], suffix_style));
        lines.push(Line::from(spans));
    }
    let space = key_style(t, keyboard::THUMB, active, false);
    lines.push(Line::from(vec![
        " ".repeat(SPACE_AT).into(),
        Span::styled(format!("{:^SPACE_WIDTH$}", "space"), space),
    ]));
    lines.push(Line::default());

    let text = match (next, target) {
        (Some(Next::Backspace), _) => vec!["⌫ backspace".fg(t.error).bold(), "  ·  right pinky".fg(t.dim)],
        (Some(Next::Char(' ')), _) => vec!["space".bold(), "  ·  thumb".fg(t.dim)],
        (Some(Next::Char(c)), Some(k)) => {
            let mut v = vec![
                c.to_string().bold(),
                format!("  ·  {}", FINGER_NAMES[k.finger as usize]).fg(t.dim),
            ];
            if k.shift {
                v.push(format!(" + {} on ⇧", FINGER_NAMES[active[1] as usize]).fg(t.dim));
            }
            v
        }
        (Some(Next::Char(c)), None) => vec![format!("{c} is not on {}", layout.name).fg(t.dim)],
        (None, _) => vec![],
    };
    let hint = Line::from(text).centered();

    let width = |lines: &[Line]| lines.iter().map(|l| l.width()).max().unwrap_or(0) as u16;
    let board_width = width(&lines).max(hint.width() as u16);
    let hands = hands(t, active);
    let hands_width = width(&hands);
    let gap = 4;
    let (show_board, show_hands) = guide.parts(area.width, board_width, hands_width, gap);
    let mut parts = Vec::new();
    if show_board {
        lines.push(hint.clone());
        parts.push((lines, board_width));
    }
    if show_hands {
        // Alone, the hands take the key hint under them instead of only the finger's name.
        let label = if show_board { hands_label(t, active) } else { hint };
        let w = hands_width.max(label.width() as u16);
        // Padded to the same width so the block is centered as a whole, not line by line.
        let mut hands: Vec<Line> = hands
            .into_iter()
            .map(|mut l| {
                let pad = (hands_width as usize).saturating_sub(l.width());
                if pad > 0 {
                    l.push_span(" ".repeat(pad));
                }
                l.centered()
            })
            .collect();
        hands.push(label.centered());
        parts.push((hands, w));
    }
    let total = parts.iter().map(|(_, w)| w).sum::<u16>() + gap * (parts.len() as u16).saturating_sub(1);
    let rect = centered(area, (total + 4).min(area.width), KEYBOARD_HEIGHT);
    let block = panel(t, layout.name).padding(ratatui::widgets::Padding::horizontal(1));
    let inner = block.inner(rect);
    f.render_widget(block, rect);
    let constraints = parts.iter().enumerate().flat_map(|(i, (_, w))| {
        let gap = Constraint::Length(if i > 0 { gap } else { 0 });
        [gap, Constraint::Length(*w)]
    });
    let cols = Layout::horizontal(constraints).split(inner);
    for ((lines, _), col) in parts.into_iter().zip(cols.iter().skip(1).step_by(2)) {
        f.render_widget(Paragraph::new(lines), *col);
    }
}

/// Which hand and finger is up next, under the hands.
fn hands_label(t: &Theme, active: &[u8]) -> Line<'static> {
    let label = match active.first() {
        Some(&f) if f == keyboard::THUMB => "thumb".to_string(),
        Some(&f) => format!(
            "{} · {}",
            if f < 4 { "left" } else { "right" },
            FINGER_SHORT[FINGER_KIND[f as usize]]
        ),
        None => String::new(),
    };
    Line::from(label.fg(t.dim))
}

/// Two hands drawn with box characters, fingers colored like their keys; the active ones filled.
fn hands(t: &Theme, active: &[u8]) -> Vec<Line<'static>> {
    // Fingers left to right on screen: left pinky..index, then right index..pinky.
    const HEIGHTS: [usize; 8] = [2, 3, 4, 3, 3, 4, 3, 2];
    const GAP: &str = "      ";
    let finger_cell = |finger: u8, row: usize| -> Span<'static> {
        let h = HEIGHTS[finger as usize];
        let on = active.contains(&finger);
        let glyph = match (row + h).cmp(&4) {
            std::cmp::Ordering::Less => return " ".into(),
            std::cmp::Ordering::Equal => {
                if on {
                    "▄"
                } else {
                    "╻"
                }
            }
            std::cmp::Ordering::Greater => {
                if on {
                    "█"
                } else {
                    "┃"
                }
            }
        };
        Span::styled(glyph, Style::new().fg(finger_color(t, finger, true)))
    };
    let mut lines = Vec::new();
    for row in 0..4 {
        let mut spans = Vec::new();
        for finger in 0..4u8 {
            spans.push(finger_cell(finger, row));
            spans.push(" ".into());
        }
        spans.push(format!(" {GAP} ").into());
        for finger in 4..8u8 {
            spans.push(" ".into());
            spans.push(finger_cell(finger, row));
        }
        lines.push(Line::from(spans));
    }
    let thumb = if active.contains(&keyboard::THUMB) {
        Style::new().fg(finger_color(t, keyboard::THUMB, true)).bold()
    } else {
        t.dim.into()
    };
    lines.push(Line::from("╰─┴─┴─┴─╮      ╭─┴─┴─┴─╯".fg(t.dim)));
    lines.push(Line::from(vec![
        "        ╰─ ".fg(t.dim),
        Span::styled("▂▂", thumb),
        " ─╯".fg(t.dim),
    ]));
    lines
}

/// A boxed row of label/value columns.
fn summary(f: &mut Frame, t: &Theme, title: &str, items: &[(&str, String)], area: Rect) {
    let block = panel(t, title);
    let cols = Layout::horizontal(items.iter().map(|_| Constraint::Fill(1))).split(block.inner(area));
    f.render_widget(block, area);
    for ((label, value), col) in items.iter().zip(cols.iter()) {
        let text = vec![
            Line::from(label.fg(t.dim)),
            Line::from(value.clone().fg(t.accent).bold()),
        ];
        f.render_widget(Paragraph::new(text).alignment(Alignment::Center), *col);
    }
}

/// What a graph panel draws: line series over x = 1..=`max_x`, and optionally a strip of
/// errors per x under it.
struct Graph<'a> {
    title: &'a str,
    /// (name, color) of each series, shown in the panel's top border.
    legend: Vec<(&'a str, &'a str, Color)>,
    datasets: Vec<Dataset<'a>>,
    max_x: f64,
    max_y: f64,
    /// Errors per x (x = 1 first), drawn as bars under the x axis.
    errors: Option<&'a [u32]>,
}

/// A boxed line graph with round y ticks, its legend in the top border, its own x axis with
/// round ticks, and the error strip. `Chart` only draws the plot and the y axis.
fn draw_graph(f: &mut Frame, t: &Theme, g: Graph, area: Rect) {
    let legend: Vec<Span> = g
        .legend
        .iter()
        .flat_map(|(mark, name, color)| {
            [
                Span::styled(format!(" {mark} "), Style::new().fg(*color).bold()),
                Span::styled(format!("{name} "), Style::new().fg(t.dim)),
            ]
        })
        .collect();
    let block = panel(t, g.title).title(Line::from(legend).right_aligned());
    let inner = block.inner(area);
    f.render_widget(block, area);

    // Rows under the plot: the x axis, the error strip, the x labels; dropped when cramped.
    let strip = g.errors.is_some() && inner.height >= 8;
    let below = if inner.height >= 6 {
        2 + u16::from(strip)
    } else {
        0
    };
    let [plot, axis_row, strip_row, labels_row] = Layout::vertical([
        Constraint::Fill(1),
        Constraint::Length(u16::from(below > 0)),
        Constraint::Length(u16::from(strip)),
        Constraint::Length(u16::from(below > 0)),
    ])
    .areas(inner);

    let ticks = usize::from(plot.height / 3).clamp(2, 5);
    let (top, labels) = graph::y_axis(g.max_y, ticks);
    let label_width = labels
        .iter()
        .map(|l| l.chars().count() as u16)
        .max()
        .unwrap_or(0)
        .min(plot.width / 3);
    let max_x = g.max_x.max(2.0);
    let chart = Chart::new(g.datasets)
        .style(t.base())
        .x_axis(Axis::default().bounds([1.0, max_x]))
        .y_axis(
            Axis::default()
                .bounds([0.0, top])
                .labels(labels.into_iter().map(|l| Span::from(l).fg(t.dim)))
                .fg(t.dim),
        )
        .legend_position(None);
    f.render_widget(chart, plot);
    if below == 0 {
        return;
    }

    // Same columns as the chart: labels, the y axis, then the plot.
    let graph_x = plot.x + label_width + 1;
    let graph_width = plot.right().saturating_sub(graph_x);
    let dim = Style::new().fg(t.dim);
    let axis = Line::from(vec![
        Span::raw(" ".repeat(usize::from(label_width))),
        Span::styled(format!("└{}", "─".repeat(usize::from(graph_width))), dim),
    ]);
    f.render_widget(Paragraph::new(axis), axis_row);
    if let (true, Some(errors)) = (strip, g.errors) {
        let bars: String = graph::error_columns(errors, max_x, graph_width)
            .into_iter()
            .map(graph::error_bar)
            .collect();
        let line = Line::from(vec![
            Span::styled(format!("{:>w$} ", "err", w = usize::from(label_width)), dim),
            Span::styled(bars, Style::new().fg(t.error)),
        ]);
        f.render_widget(Paragraph::new(line), strip_row);
    }
    for (col, label) in graph::x_ticks(max_x, graph_width) {
        let rect = Rect {
            x: graph_x + col,
            width: label.chars().count() as u16,
            ..labels_row
        };
        f.render_widget(Paragraph::new(Span::styled(label, dim)), rect);
    }
}

fn line<'a>(name: &'a str, color: Color, data: &'a [(f64, f64)]) -> Dataset<'a> {
    Dataset::default()
        .name(name)
        .marker(Marker::Braille)
        .graph_type(GraphType::Line)
        .fg(color)
        .data(data)
}

/// The run against the personal best with the same settings, under the summary.
fn draw_pb(f: &mut Frame, t: &Theme, pb: Option<Pb>, unit: &str, value: f64, area: Rect) {
    let Some(pb) = pb else {
        return;
    };
    let info = results::pb_info(pb, unit, value);
    let style = if info.highlight {
        Style::new().fg(t.normal).bold()
    } else {
        Style::new().fg(t.dim)
    };
    let line = Line::from(Span::styled(info.text, style));
    f.render_widget(Paragraph::new(line).alignment(Alignment::Center), area);
}

/// Small score panel left of the graph when the big digits don't fit.
fn draw_small_score(f: &mut Frame, t: &Theme, stats: &Stats, area: Rect) {
    let value = |v: String| Span::styled(v, Style::new().fg(t.accent).bold());
    let lines = vec![
        Line::from(vec![
            Span::styled("wpm ", Style::new().fg(t.dim)),
            value(format!("{:.0}", stats.wpm)),
        ]),
        Line::from(vec![
            Span::styled("acc ", Style::new().fg(t.dim)),
            value(format!("{:.0}%", stats.accuracy)),
        ]),
    ];
    f.render_widget(Paragraph::new(lines).block(padded_panel(t, "score")), area);
}

/// The stats row under the graph: dim labels over values, one column each, and the personal
/// best or failure on the bottom border.
fn draw_stats_row(f: &mut Frame, app: &App, stats: &Stats, status: Option<(String, Style)>, area: Rect) {
    let t = &app.theme;
    let stat = |label, short, value: String| results::Stat { label, short, value };
    let row = [
        stat("raw", "raw", format!("{:.0}", stats.raw)),
        stat("consistency", "cons", format!("{:.0}%", stats.consistency)),
        stat("time", "time", results::duration(stats.duration)),
        stat("session", "session", results::session(app.session_time)),
        stat("correct", "corr", stats.correct_chars.to_string()),
        stat("incorrect", "inc", stats.incorrect_chars.to_string()),
        stat("extra", "extra", stats.extra_chars.to_string()),
        stat("missed", "miss", stats.missed_chars.to_string()),
    ];
    let mut block = padded_panel(t, "result");
    if let Some((text, style)) = status {
        block = block.title_bottom(Line::from(Span::styled(format!(" {text} "), style)).centered());
    }
    let inner = block.inner(area);
    f.render_widget(block, area);
    let labels = results::stat_labels(&row, inner.width as usize);
    let cols = Layout::horizontal(
        row.iter()
            .zip(&labels)
            .map(|(s, label)| Constraint::Length(label.chars().count().max(s.value.chars().count()) as u16)),
    )
    .flex(Flex::SpaceBetween)
    .spacing(results::STAT_GAP as u16)
    .split(inner);
    for (i, ((s, label), col)) in row.iter().zip(&labels).zip(cols.iter()).enumerate() {
        // Characters: mistakes stand out in the error color, zero counts stay dim.
        let color = match i {
            5..=7 if s.value != "0" => t.error,
            5..=7 => t.dim,
            3 => t.text,
            _ => t.accent,
        };
        let text = vec![
            Line::from(label.fg(t.dim)),
            Line::from(Span::styled(s.value.clone(), Style::new().fg(color).bold())),
        ];
        f.render_widget(Paragraph::new(text), *col);
    }
}

fn draw_wpm_chart(f: &mut Frame, t: &Theme, stats: &Stats, area: Rect) {
    let wpm: Vec<(f64, f64)> = stats.samples.iter().map(|s| (s.second as f64, s.wpm)).collect();
    let raw: Vec<(f64, f64)> = stats.samples.iter().map(|s| (s.second as f64, s.raw)).collect();
    let errors: Vec<u32> = stats.samples.iter().map(|s| s.errors).collect();
    let max_y = raw.iter().chain(&wpm).map(|p| p.1).fold(0.0, f64::max);
    let graph = Graph {
        title: "wpm / second",
        legend: vec![
            ("─", "wpm", t.accent),
            ("─", "raw", t.dim),
            ("▄", "errors", t.error),
        ],
        datasets: vec![line("raw", t.dim, &raw), line("wpm", t.accent, &wpm)],
        max_x: stats.samples.len() as f64,
        max_y,
        errors: Some(&errors),
    };
    draw_graph(f, t, graph, area);
}

fn draw_results(f: &mut Frame, app: &App, stats: &Stats, area: Rect) {
    let t = &app.theme;
    let quote = app.quote.as_ref().filter(|_| app.mode == Mode::Quote);
    let missed_items = results::missed_items(&stats.most_missed);
    let (missed_w, quote_w) = results::bottom_widths(area.width, !missed_items.is_empty(), quote.is_some());
    // Borders plus one column of padding on each side.
    let missed_lines = results::wrap_items(&missed_items, missed_w.saturating_sub(4) as usize);
    let quote_text_lines = quote
        .map(|q| results::quote_lines(q, quote_w.saturating_sub(4) as usize))
        .unwrap_or_default();

    let wpm_big = display::big(&format!("{:.0}", stats.wpm));
    let acc_big = display::big(&format!("{:.0}", stats.accuracy));
    let big_widths = match (&wpm_big, &acc_big) {
        (Some(wpm), Some(acc)) => Some((wpm[0].chars().count() as u16, acc[0].chars().count() as u16)),
        _ => None,
    };
    let plan = results::plan(
        area.width,
        area.height,
        results::Fit {
            big_widths,
            quote_credit_lines: u16::from(quote.is_some()),
            quote_text_lines: quote_text_lines.len() as u16,
            missed_lines: missed_lines.len() as u16,
        },
    );

    let [top, stats_area, bottom] = Layout::vertical([
        Constraint::Length(plan.top_height),
        Constraint::Length(plan.stats_height),
        Constraint::Length(plan.bottom_height),
    ])
    .areas(area);

    let status: Option<(String, Style)> = if let Some(failure) = &stats.failure {
        Some((failure.message(), Style::new().fg(t.error).bold()))
    } else {
        app.pb.map(|pb| {
            let info = results::pb_info(pb, "wpm", stats.wpm);
            let style = if info.highlight {
                Style::new().fg(t.accent).bold()
            } else {
                Style::new().fg(t.dim)
            };
            (info.text, style)
        })
    };

    let [score, graph_area] =
        Layout::horizontal([Constraint::Length(plan.score_width), Constraint::Fill(1)]).areas(top);
    match (&wpm_big, &acc_big) {
        (Some(wpm), Some(acc)) if plan.big => {
            let big_height = display::BIG_HEIGHT as u16 + 2;
            let [wpm_area, acc_area] =
                Layout::vertical([Constraint::Length(big_height), Constraint::Length(big_height)])
                    .areas(score);
            let big_lines = |rows: &[String; display::BIG_HEIGHT], color: Color| {
                rows.iter()
                    .map(|row| Line::from(Span::styled(row.clone(), Style::new().fg(color))))
                    .collect::<Vec<_>>()
            };
            f.render_widget(
                Paragraph::new(big_lines(wpm, t.accent))
                    .alignment(Alignment::Center)
                    .block(panel(t, "wpm")),
                wpm_area,
            );
            f.render_widget(
                Paragraph::new(big_lines(acc, t.normal))
                    .alignment(Alignment::Center)
                    .block(panel(t, "acc %")),
                acc_area,
            );
        }
        _ => draw_small_score(
            f,
            t,
            stats,
            Rect {
                height: score.height.min(results::SCORE_SMALL_HEIGHT),
                ..score
            },
        ),
    }
    draw_wpm_chart(f, t, stats, graph_area);

    if plan.stats_height > 0 {
        draw_stats_row(f, app, stats, status, stats_area);
    }

    if plan.bottom_height == 0 {
        return;
    }
    let missed_w = if plan.show_missed { missed_w } else { 0 };
    let [missed_area, quote_area] =
        Layout::horizontal([Constraint::Length(missed_w), Constraint::Fill(1)]).areas(bottom);
    if plan.show_missed {
        let lines = missed_lines
            .iter()
            .map(|line| Line::from(Span::styled(line.clone(), Style::new().fg(t.text))))
            .collect::<Vec<_>>();
        f.render_widget(
            Paragraph::new(lines).block(padded_panel(t, "most missed")),
            missed_area,
        );
    }
    if let Some(quote) = quote {
        let credit = &quote.credit;
        let mut spans = Vec::new();
        if let Some(author) = &credit.author {
            spans.push(Span::styled(author.clone(), Style::new().fg(t.text)));
            spans.push(Span::styled(" · ", Style::new().fg(t.dim)));
        }
        spans.push(Span::styled(credit.work_with_year(), Style::new().fg(t.dim)));
        let mut lines = vec![Line::from(spans)];
        if plan.show_quote_text {
            // The quote panel may be wider than planned when most missed was dropped.
            let width = quote_area.width.saturating_sub(4) as usize;
            lines.extend(
                results::quote_lines(quote, width)
                    .into_iter()
                    .map(|line| Line::from(Span::styled(line, Style::new().fg(t.dim).italic()))),
            );
        }
        f.render_widget(Paragraph::new(lines).block(padded_panel(t, "quote")), quote_area);
    }
}

fn draw_stratagem_results(f: &mut Frame, t: &Theme, stats: &DrillStats, pb: Option<Pb>, area: Rect) {
    let [top, pb_area, bottom] = Layout::vertical([
        Constraint::Length(4),
        Constraint::Length(u16::from(pb.is_some())),
        Constraint::Fill(1),
    ])
    .areas(area);
    draw_pb(f, t, pb, "per min", stats.per_minute, pb_area);
    summary(
        f,
        t,
        "result",
        &[
            ("done", stats.completed.to_string()),
            ("per min", format!("{:.1}", stats.per_minute)),
            ("acc", format!("{:.0}%", stats.accuracy)),
            ("avg", format!("{:.2}s", stats.avg_time)),
            ("best streak", stats.best_streak.to_string()),
            ("time", format!("{:.0}s", stats.duration)),
        ],
        top,
    );
    let times: Vec<(f64, f64)> = stats
        .times
        .iter()
        .enumerate()
        .map(|(i, t)| ((i + 1) as f64, *t))
        .collect();
    let max_y = times.iter().map(|p| p.1).fold(0.0, f64::max);
    let graph = Graph {
        title: "seconds / stratagem",
        legend: vec![("─", "seconds", t.accent)],
        datasets: vec![line("seconds", t.accent, &times)],
        max_x: times.len() as f64,
        max_y,
        errors: None,
    };
    draw_graph(f, t, graph, bottom);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Config;
    use crate::quotes::{Credit, Quote};
    use crate::typing::Sample;
    use ratatui::Terminal;
    use ratatui::backend::TestBackend;

    fn stats() -> Stats {
        Stats {
            wpm: 82.0,
            raw: 88.0,
            accuracy: 97.0,
            consistency: 74.0,
            correct_chars: 200,
            incorrect_chars: 5,
            extra_chars: 2,
            missed_chars: 1,
            duration: 2.44,
            samples: vec![Sample {
                second: 1,
                wpm: 80.0,
                raw: 85.0,
                errors: 0,
            }],
            most_missed: vec![("alpha".to_string(), 2)],
            failure: None,
        }
    }

    fn results_app(quote: Option<Quote>) -> App {
        let config = Config {
            mode: Mode::Words,
            words: 10,
            ..Config::default()
        };
        let mut app = App::new(&config).unwrap();
        if let Some(quote) = quote {
            app.mode = Mode::Quote;
            app.quote = Some(quote);
        }
        app.screen = Screen::Results(stats());
        app
    }

    fn render(app: &App) -> Vec<String> {
        let mut terminal = Terminal::new(TestBackend::new(100, 30)).unwrap();
        terminal.draw(|f| draw(f, app, Instant::now())).unwrap();
        let buffer = terminal.backend().buffer();
        (0..buffer.area.height)
            .map(|y| {
                (0..buffer.area.width)
                    .map(|x| buffer[(x, y)].symbol())
                    .collect::<String>()
            })
            .collect()
    }

    /// The row showing `text` inside a panel, with the border and padding before it.
    fn row<'a>(rows: &'a [String], text: &str) -> &'a str {
        let padded = format!("│ {text}");
        rows.iter()
            .find(|row| row.contains(&padded))
            .unwrap_or_else(|| panic!("no padded row with {text:?} in {rows:#?}"))
    }

    /// A border, then one column of padding, then the text.
    fn assert_padded(row: &str, text: &str) {
        assert!(
            row.contains(&format!("│ {text}")),
            "{text:?} row is padded: {row:?}"
        );
    }

    #[test]
    fn results_put_the_graph_beside_the_score_and_the_stats_under_it() {
        let rows = render(&results_app(None));
        // 100×30: big wpm over big accuracy, the graph beside them.
        let graph = rows
            .iter()
            .position(|row| row.contains(" wpm / second "))
            .unwrap();
        assert!(
            rows[graph].starts_with("╭ wpm "),
            "score column left of the graph"
        );
        assert!(rows.iter().any(|row| row.starts_with("╭ acc % ")));
        // One stats row under the graph: labels over values.
        let stats = rows.iter().position(|row| row.contains("╭ result ")).unwrap();
        assert!(stats > graph);
        let labels = &rows[stats + 1];
        for label in [
            "raw",
            "consistency",
            "time",
            "session",
            "correct",
            "incorrect",
            "missed",
        ] {
            assert!(labels.contains(label), "{label} in {labels:?}");
        }
        assert_padded(labels, "raw");
        assert!(rows[stats + 2].contains("2.4s"));
        // Most missed under the stats row; the top bar names the finished test.
        assert_padded(row(&rows, "alpha ×2"), "alpha ×2");
        assert!(rows[stats + 4].starts_with("╭ most missed"));
        assert!(rows[1].contains("test words 10"), "top bar: {:?}", rows[1]);
    }

    #[test]
    fn graph_has_its_legend_in_the_border_and_errors_under_the_axis() {
        let rows = render(&results_app(None));
        let top = rows.iter().find(|row| row.contains(" wpm / second ")).unwrap();
        assert!(
            top.contains("─ wpm  ─ raw  ▄ errors"),
            "legend in the border: {top:?}"
        );
        let axis = rows.iter().position(|row| row.contains("└──")).unwrap();
        assert!(rows[axis + 1].contains("err"), "error strip under the axis");
        assert!(
            rows[axis + 2].contains(" 1 "),
            "x labels under the strip: {:?}",
            rows[axis + 2]
        );
    }

    #[test]
    fn quote_credit_is_one_line_with_the_text_below() {
        let quote = Quote {
            words: ["to", "be", "or", "not"].map(String::from).to_vec(),
            source: "Voltaire, Candide (1759)".into(),
            credit: Credit {
                author: Some("Voltaire".into()),
                work: "Candide".into(),
                year: Some("1759".into()),
            },
            key: "quote".into(),
        };
        let rows = render(&results_app(Some(quote)));
        assert_padded(
            row(&rows, "Voltaire · Candide (1759)"),
            "Voltaire · Candide (1759)",
        );
        assert!(rows.iter().any(|row| row.contains("to be or not")));
        assert!(
            rows[1].contains("test quote short"),
            "the quote's own length group, not the `all` filter: {:?}",
            rows[1]
        );
    }
}
