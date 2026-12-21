//! Results screen logic: the test's settings, personal-best wording, quote text wrapping and
//! the panel layout. `ui.rs` only colors and places what these return; unit-tested here.

use crate::display;
use crate::history::Record;
use crate::quotes::Quote;
use crate::stats::Pb;
use crate::typing::Confidence;

/// The test's settings for the results screen's "test" panel: mode and length, word list,
/// then only the options that differ from the defaults.
pub fn test_settings(record: &Record, length: &str) -> Vec<String> {
    let mode = match record.mode.as_str() {
        "time" => format!("time {length}s"),
        "words" => format!("words {length}"),
        "quote" => format!("quote {length}"),
        "stratagem" => format!("stratagem {length}s"),
        "zen" => "zen".to_string(),
        "text" => "text".to_string(),
        other => format!("{other} {length}"),
    };
    let mut items = vec![mode];
    if !record.language.is_empty() {
        items.push(record.language.clone());
    }
    if record.punctuation {
        items.push("punctuation".into());
    }
    if record.numbers {
        items.push("numbers".into());
    }
    if record.lazy {
        items.push("lazy".into());
    }
    if record.block_errors {
        items.push("block errors".into());
    }
    if record.confidence != Confidence::Off {
        items.push(format!("confidence {}", record.confidence.name()));
    }
    if record.blind {
        items.push("blind".into());
    }
    if record.min_wpm > 0 {
        items.push(format!("min {} wpm", record.min_wpm));
    }
    if record.min_acc > 0 {
        items.push(format!("min {}% acc", record.min_acc));
    }
    if record.repeat {
        items.push("repeat".into());
    }
    items
}

/// Joins `items` with `" · "` and wraps them into lines of at most `width` columns.
pub fn wrap_items(items: &[String], width: usize) -> Vec<String> {
    let width = width.max(1);
    let mut lines = Vec::new();
    let mut current = String::new();
    let mut current_len = 0;
    for item in items {
        let item_len = item.chars().count();
        let sep = if current.is_empty() { 0 } else { 3 };
        if !current.is_empty() && current_len + sep + item_len > width {
            lines.push(std::mem::take(&mut current));
            current_len = 0;
        }
        if !current.is_empty() {
            current.push_str(" · ");
            current_len += 3;
        }
        current.push_str(item);
        current_len += item_len;
    }
    if !current.is_empty() {
        lines.push(current);
    }
    lines
}

/// A quote's words wrapped into lines of at most `width` columns.
pub fn quote_lines(quote: &Quote, width: usize) -> Vec<String> {
    let lens: Vec<usize> = quote.words.iter().map(|w| w.chars().count()).collect();
    display::wrap(&lens, width.max(1), &[])
        .into_iter()
        .map(|range| quote.words[range].join(" "))
        .collect()
}

/// Tokens for the most-missed panel, at most five.
pub fn missed_items(missed: &[(String, u32)]) -> Vec<String> {
    missed
        .iter()
        .take(5)
        .map(|(word, count)| format!("{word} ×{count}"))
        .collect()
}

/// How the personal best line reads on the results screen.
#[derive(Clone, Debug, PartialEq)]
pub struct PbInfo {
    pub text: String,
    /// A new or first personal best, drawn highlighted.
    pub highlight: bool,
}

/// Personal-best wording with a signed gap to the best (or to the previous best for a new one).
pub fn pb_info(pb: Pb, unit: &str, value: f64) -> PbInfo {
    match pb {
        Pb::First => PbInfo {
            text: "★ first run with these settings: new personal best".into(),
            highlight: true,
        },
        Pb::New { previous } => PbInfo {
            text: format!(
                "★ new personal best  {:+.1} {unit} over {previous:.0}",
                value - previous
            ),
            highlight: true,
        },
        Pb::Behind { best } if value >= best => PbInfo {
            text: format!("personal best {best:.0} {unit}  (tied)"),
            highlight: false,
        },
        Pb::Behind { best } => PbInfo {
            text: format!("personal best {best:.0} {unit}  ({:+.1} {unit})", value - best),
            highlight: false,
        },
    }
}

/// The run's duration: one decimal under 10 s (`2.4s`), whole seconds under a minute (`42s`),
/// then minutes and seconds (`01:02`).
pub fn duration(seconds: f64) -> String {
    let tenths = (seconds * 10.0).round() / 10.0;
    if tenths < 10.0 {
        format!("{tenths:.1}s")
    } else if seconds.round() < 60.0 {
        format!("{seconds:.0}s")
    } else {
        let total = seconds.round() as u64;
        format!("{:02}:{:02}", total / 60, total % 60)
    }
}

/// Time spent typing since the app started, as `hh:mm:ss`.
pub fn session(seconds: f64) -> String {
    let total = seconds.max(0.0).round() as u64;
    format!("{:02}:{:02}:{:02}", total / 3600, total / 60 % 60, total % 60)
}

/// One column of the results' stats row: a long label, a short one for narrow terminals, the value.
pub struct Stat {
    pub label: &'static str,
    pub short: &'static str,
    pub value: String,
}

/// Gap between two columns of the stats row.
pub const STAT_GAP: usize = 2;

/// Labels for the stats row: the long ones when every column fits in `width`, else the short ones.
pub fn stat_labels(stats: &[Stat], width: usize) -> Vec<&'static str> {
    let needed = |long: bool| -> usize {
        stats
            .iter()
            .map(|s| {
                let label = if long { s.label } else { s.short };
                label.chars().count().max(s.value.chars().count())
            })
            .sum::<usize>()
            + STAT_GAP * stats.len().saturating_sub(1)
    };
    let long = needed(true) <= width;
    stats
        .iter()
        .map(|s| if long { s.label } else { s.short })
        .collect()
}

/// Widths of the bottom row's panels: (most missed, quote), borders included; 0 = no panel.
pub fn bottom_widths(width: u16, has_missed: bool, has_quote: bool) -> (u16, u16) {
    match (has_missed, has_quote) {
        (true, true) => {
            let missed = (width / 3).clamp(24, 36).min(width / 2);
            (missed, width - missed)
        }
        (true, false) => (width, 0),
        (false, true) => (0, width),
        (false, false) => (0, 0),
    }
}

/// What the results screen has to fit when planning its panels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Fit {
    /// Glyph widths of the big wpm and accuracy numbers, when they can be drawn.
    pub big_widths: Option<(u16, u16)>,
    /// Lines of the quote's credit (0 when these results aren't a quote).
    pub quote_credit_lines: u16,
    /// Wrapped lines of the quote's text (0 when it can't be shown yet).
    pub quote_text_lines: u16,
    /// Wrapped lines of the most-missed words; 0 hides that panel.
    pub missed_lines: u16,
}

/// Rows and columns chosen for the results screen; 0-height parts are dropped.
///
/// ```text
/// ╭ wpm ╮╭ graph ─────────╮   top: the score column and the graph
/// ╭ acc ╮│                │
/// ╰─────╯╰────────────────╯
/// ╭ result ───────────────╮   stats row: raw, consistency, time, chars
/// ╭ most missed ╮╭ quote ─╮   bottom: shown when there is room
/// ```
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Plan {
    /// Big wpm and accuracy digits, stacked; else one small score panel.
    pub big: bool,
    /// Width of the score column left of the graph.
    pub score_width: u16,
    pub top_height: u16,
    pub stats_height: u16,
    pub bottom_height: u16,
    pub show_missed: bool,
    pub show_quote_text: bool,
}

/// Rows of the stats row: border, labels, values, border.
pub const STATS_HEIGHT: u16 = 4;
/// Rows of the small score panel: border, wpm, accuracy, border.
pub const SCORE_SMALL_HEIGHT: u16 = 4;
/// Columns of the small score panel.
const SCORE_SMALL_WIDTH: u16 = 14;
/// Rows kept for the graph before giving any to the bottom panels.
const MIN_TOP: u16 = 8;
/// Columns kept for the graph beside the big digits.
const MIN_GRAPH_WIDTH: u16 = 30;
/// The most-missed panel never takes more rows than this, borders included.
const MAX_MISSED_HEIGHT: u16 = 4;

/// Picks which panels fit: the graph keeps at least `MIN_TOP` rows, then the bottom row drops
/// the quote text, then the most-missed words, then the quote credit; the big digits need
/// enough rows beside the graph.
pub fn plan(width: u16, height: u16, fit: Fit) -> Plan {
    let stats_height = if height >= SCORE_SMALL_HEIGHT + STATS_HEIGHT {
        STATS_HEIGHT
    } else {
        0
    };
    let remaining = height.saturating_sub(stats_height);

    let missed = (fit.missed_lines + 2).min(MAX_MISSED_HEIGHT);
    let has_missed = fit.missed_lines > 0;
    let has_quote = fit.quote_credit_lines > 0;
    let quote_full = fit.quote_credit_lines + fit.quote_text_lines + 2;
    let quote_credit = fit.quote_credit_lines + 2;
    // (bottom height, most missed shown, quote text shown), best first.
    let options = [(has_missed, true), (has_missed, false), (false, false)].map(|(show_missed, text)| {
        let quote = if !has_quote {
            0
        } else if text {
            quote_full
        } else {
            quote_credit
        };
        let missed = if show_missed { missed } else { 0 };
        (quote.max(missed), show_missed, text && has_quote)
    });
    let (bottom_height, show_missed, show_quote_text) = options
        .into_iter()
        .filter(|&(h, _, _)| h > 0)
        .find(|&(h, _, _)| remaining.saturating_sub(h) >= MIN_TOP)
        .unwrap_or((0, false, false));
    let top_height = remaining - bottom_height;

    let big_width = fit.big_widths.map(|(wpm, acc)| wpm.max(acc) + 2);
    let big = big_width.is_some_and(|w| {
        top_height >= 2 * (crate::display::BIG_HEIGHT as u16 + 2) && w + MIN_GRAPH_WIDTH <= width
    });
    let score_width = match big_width {
        Some(w) if big => w,
        _ => SCORE_SMALL_WIDTH,
    };

    Plan {
        big,
        score_width,
        top_height,
        stats_height,
        bottom_height,
        show_missed,
        show_quote_text,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::quotes::Credit;

    fn record(mode: &str, mode_value: u64, language: &str) -> Record {
        Record {
            timestamp: 0,
            mode: mode.into(),
            mode_value,
            language: language.into(),
            wpm: 80.0,
            raw: 85.0,
            accuracy: 97.0,
            consistency: 70.0,
            correct_chars: 200,
            incorrect_chars: 5,
            duration: 30.0,
            punctuation: false,
            numbers: false,
            chapter: None,
            quote: None,
            block_errors: false,
            lazy: false,
            confidence: Confidence::Off,
            blind: false,
            min_wpm: 0,
            min_acc: 0,
            failed: false,
            repeat: false,
            ghost: None,
        }
    }

    #[test]
    fn test_panel_shows_base_and_only_non_default_options() {
        assert_eq!(
            test_settings(&record("time", 30, "english"), "30"),
            ["time 30s", "english"]
        );
        assert_eq!(
            test_settings(&record("words", 25, "french_1k"), "25"),
            ["words 25", "french_1k"]
        );
        assert_eq!(
            test_settings(&record("quote", 1, "french"), "short"),
            ["quote short", "french"]
        );
        assert_eq!(
            test_settings(&record("zen", 0, ""), "0"),
            ["zen"],
            "zen has no word list"
        );
        assert_eq!(
            test_settings(&record("text", 0, "moby-dick"), "0"),
            ["text", "moby-dick"]
        );
        let mut r = record("time", 30, "english");
        r.punctuation = true;
        r.numbers = true;
        r.lazy = true;
        r.block_errors = true;
        r.confidence = Confidence::Max;
        r.blind = true;
        r.min_wpm = 40;
        r.min_acc = 95;
        r.repeat = true;
        assert_eq!(
            test_settings(&r, "30"),
            [
                "time 30s",
                "english",
                "punctuation",
                "numbers",
                "lazy",
                "block errors",
                "confidence max",
                "blind",
                "min 40 wpm",
                "min 95% acc",
                "repeat",
            ]
        );
    }

    #[test]
    fn wrapping_items() {
        let items = ["time 30s".to_string(), "english".to_string()];
        assert_eq!(wrap_items(&items, 20), ["time 30s · english"]);
        assert_eq!(wrap_items(&items, 12), ["time 30s", "english"]);
        assert_eq!(wrap_items(&[], 20), Vec::<String>::new());
    }

    #[test]
    fn quote_text_is_wrapped_by_words() {
        let quote = Quote {
            words: ["one", "two", "three", "four"].map(String::from).to_vec(),
            source: String::new(),
            credit: Credit {
                author: None,
                work: String::new(),
                year: None,
            },
            key: String::new(),
        };
        assert_eq!(quote_lines(&quote, 9), ["one two", "three", "four"]);
        assert_eq!(
            quote_lines(&quote, 40),
            ["one two three four"],
            "one line when it fits"
        );
    }

    #[test]
    fn missed_tokens_and_pb_wording() {
        let missed = vec![("alpha".to_string(), 3), ("beta".to_string(), 2)];
        assert_eq!(missed_items(&missed), ["alpha ×3", "beta ×2"]);
        let many: Vec<(String, u32)> = (0..7).map(|i| (i.to_string(), 1)).collect();
        assert_eq!(missed_items(&many).len(), 5);
        assert!(!pb_info(Pb::First, "wpm", 90.0).text.is_empty());
        assert!(pb_info(Pb::First, "wpm", 90.0).highlight);
        let new = pb_info(Pb::New { previous: 80.0 }, "wpm", 83.2);
        assert_eq!(new.text, "★ new personal best  +3.2 wpm over 80");
        assert!(new.highlight);
        let behind = pb_info(Pb::Behind { best: 90.0 }, "wpm", 84.9);
        assert_eq!(behind.text, "personal best 90 wpm  (-5.1 wpm)");
        assert!(!behind.highlight);
        let tied = pb_info(Pb::Behind { best: 90.0 }, "wpm", 90.0);
        assert_eq!(tied.text, "personal best 90 wpm  (tied)");
    }

    #[test]
    fn durations_and_session_time() {
        assert_eq!(duration(0.0), "0.0s");
        assert_eq!(duration(2.44), "2.4s");
        assert_eq!(duration(9.9), "9.9s");
        assert_eq!(duration(9.96), "10s", "rounds up to whole seconds");
        assert_eq!(duration(30.0), "30s");
        assert_eq!(duration(59.4), "59s");
        assert_eq!(duration(59.6), "01:00", "minutes from 60 s up");
        assert_eq!(duration(62.0), "01:02");
        assert_eq!(duration(605.0), "10:05");
        assert_eq!(session(0.0), "00:00:00");
        assert_eq!(session(62.4), "00:01:02");
        assert_eq!(session(3725.0), "01:02:05");
    }

    #[test]
    fn stats_row_shortens_its_labels_when_narrow() {
        let stats = [
            Stat {
                label: "consistency",
                short: "cons",
                value: "57%".into(),
            },
            Stat {
                label: "incorrect",
                short: "inc",
                value: "5".into(),
            },
        ];
        // 11 + 2 + 9 columns with the long labels.
        assert_eq!(stat_labels(&stats, 22), ["consistency", "incorrect"]);
        assert_eq!(stat_labels(&stats, 21), ["cons", "inc"]);
    }

    #[test]
    fn bottom_row_splits_between_missed_and_quote() {
        assert_eq!(bottom_widths(120, true, true), (36, 84));
        assert_eq!(bottom_widths(80, true, true), (26, 54));
        assert_eq!(bottom_widths(70, true, true), (24, 46));
        assert_eq!(bottom_widths(80, true, false), (80, 0));
        assert_eq!(bottom_widths(80, false, true), (0, 80));
    }

    #[test]
    fn layout_degrades_by_priority() {
        let fit = Fit {
            big_widths: Some((14, 14)),
            quote_credit_lines: 1,
            quote_text_lines: 2,
            missed_lines: 1,
        };
        // 130×36 terminal: 31 rows for the results.
        let roomy = plan(130, 31, fit);
        assert!(roomy.big);
        assert_eq!(roomy.score_width, 16);
        assert_eq!(roomy.stats_height, STATS_HEIGHT);
        assert_eq!(roomy.bottom_height, 5, "credit and two lines of quote text");
        assert!(roomy.show_missed && roomy.show_quote_text);
        assert_eq!(roomy.top_height, 22);

        // 100×30: 25 rows, still room for everything.
        let medium = plan(100, 25, fit);
        assert!(medium.big && medium.show_quote_text);
        assert_eq!(medium.top_height, 16);

        // 80×24: 19 rows; the graph keeps 8, the quote text goes first.
        let small = plan(
            80,
            19,
            Fit {
                quote_text_lines: 6,
                ..fit
            },
        );
        assert!(!small.show_quote_text, "quote text dropped first");
        assert!(small.show_missed);
        assert_eq!(small.bottom_height, 3);
        assert_eq!(small.top_height, 12);
        assert!(!small.big, "big digits need 14 rows beside the graph");
        assert_eq!(small.score_width, 14);

        let no_quote = Fit {
            quote_credit_lines: 0,
            quote_text_lines: 0,
            missed_lines: 3,
            ..fit
        };
        assert_eq!(plan(80, 19, no_quote).bottom_height, MAX_MISSED_HEIGHT);

        let tiny = plan(70, 11, fit);
        assert_eq!(tiny.bottom_height, 0, "bottom row dropped on tiny terminals");
        assert_eq!((tiny.top_height, tiny.stats_height), (7, STATS_HEIGHT));

        let nothing = Fit {
            quote_credit_lines: 0,
            quote_text_lines: 0,
            missed_lines: 0,
            ..fit
        };
        let bare = plan(80, 19, nothing);
        assert_eq!((bare.bottom_height, bare.top_height), (0, 15));

        let four_digits = Fit {
            big_widths: Some((30, 22)),
            ..fit
        };
        assert!(plan(62, 31, four_digits).big);
        assert!(!plan(61, 31, four_digits).big, "the graph keeps its width");
    }
}
