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

/// Wraps plain text on its spaces into lines of at most `width` columns.
pub fn wrap_text(text: &str, width: usize) -> Vec<String> {
    let width = width.max(1);
    let mut lines = Vec::new();
    let mut current = String::new();
    for word in text.split_whitespace() {
        let len = current.chars().count();
        if !current.is_empty() && len + 1 + word.chars().count() > width {
            lines.push(std::mem::take(&mut current));
        }
        if !current.is_empty() {
            current.push(' ');
        }
        current.push_str(word);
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

/// The run's duration: one decimal under 10 s (`2.4s`), whole seconds above (`30s`).
pub fn duration(seconds: f64) -> String {
    let tenths = (seconds * 10.0).round() / 10.0;
    if tenths < 10.0 {
        format!("{tenths:.1}s")
    } else {
        format!("{seconds:.0}s")
    }
}

/// Width of the results screen's left column: about half, clamped so the graph keeps room.
pub fn left_width(width: u16) -> u16 {
    ((u32::from(width) * 9 / 20).clamp(32, 44) as u16).min(width.saturating_sub(24))
}

/// What the results screen has to fit when planning its panels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Fit {
    /// Glyph widths of the big wpm and accuracy numbers, when they can be drawn.
    pub big_widths: Option<(u16, u16)>,
    /// A personal best or failure line goes under the compact summary.
    pub has_status: bool,
    /// Lines of the quote's credit (0 when these results aren't a quote).
    pub quote_credit_lines: u16,
    /// Wrapped lines of the quote's text (0 when it can't be shown yet).
    pub quote_text_lines: u16,
    /// Wrapped lines of the test's settings.
    pub test_lines: u16,
    /// Wrapped lines of the most-missed words; 0 hides that panel.
    pub missed_lines: u16,
}

/// Heights chosen for the results screen; 0-height panels are dropped.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Plan {
    pub big: bool,
    pub header_height: u16,
    pub main_height: u16,
    pub quote_height: u16,
    pub show_quote_text: bool,
    pub left_width: u16,
    pub chars_height: u16,
    pub test_height: u16,
    pub missed_height: u16,
}

const HEADER_BIG: u16 = 7;
const HEADER_COMPACT: u16 = 3;
/// Result panel width needed beside the two big numbers, in columns.
const RESULT_MIN_WIDTH: u16 = 18;
/// Main area kept free before giving rows to the quote panel.
const MIN_MAIN: u16 = 7;

/// Picks which panels fit, dropping the quote text, the most-missed panel, the quote panel
/// and finally the big score header as the terminal gets smaller.
pub fn plan(width: u16, height: u16, fit: Fit) -> Plan {
    let big = fit.big_widths.is_some_and(|(wpm, acc)| {
        height >= 17
            && wpm
                .saturating_add(2)
                .saturating_add(acc.saturating_add(2))
                .saturating_add(RESULT_MIN_WIDTH)
                <= width
    });
    let header_height = if big {
        HEADER_BIG
    } else {
        HEADER_COMPACT + u16::from(fit.has_status)
    };
    let remaining = height.saturating_sub(header_height);

    let mut quote_height = 0;
    let mut show_quote_text = false;
    if fit.quote_credit_lines > 0 {
        let credits = fit.quote_credit_lines + 2;
        let natural = credits + fit.quote_text_lines;
        let available = remaining.saturating_sub(MIN_MAIN);
        if available >= natural {
            quote_height = natural;
            show_quote_text = true;
        } else if available >= credits {
            quote_height = credits;
        }
    }
    let main_height = remaining.saturating_sub(quote_height);
    let left_width = left_width(width);

    let mut chars_height = 0;
    let mut test_height = 0;
    let mut missed_height = 0;
    if main_height >= 4 {
        chars_height = 4;
        let mut rows = main_height - chars_height;
        if rows >= 3 {
            // Each panel is only as tall as its content so the graph keeps the height;
            // leftover rows under the panels stay empty.
            test_height = (fit.test_lines.max(1) + 2).min(rows);
            rows -= test_height;
            let wanted = if fit.missed_lines > 0 {
                (fit.missed_lines + 2).min(4)
            } else {
                0
            };
            if wanted > 0 && rows >= 3 {
                missed_height = wanted.min(rows);
            }
        }
    }

    Plan {
        big,
        header_height,
        main_height,
        quote_height,
        show_quote_text,
        left_width,
        chars_height,
        test_height,
        missed_height,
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
    fn wrapping_items_and_text() {
        let items = ["time 30s".to_string(), "english".to_string()];
        assert_eq!(wrap_items(&items, 20), ["time 30s · english"]);
        assert_eq!(wrap_items(&items, 12), ["time 30s", "english"]);
        assert_eq!(wrap_items(&[], 20), Vec::<String>::new());
        assert_eq!(wrap_text("hello world foo", 10), ["hello", "world foo"]);
        assert_eq!(wrap_text("", 10), Vec::<String>::new());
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
    fn duration_shows_tenths_under_ten_seconds() {
        assert_eq!(duration(0.0), "0.0s");
        assert_eq!(duration(2.44), "2.4s");
        assert_eq!(duration(9.9), "9.9s");
        assert_eq!(duration(9.96), "10s", "rounds up to whole seconds");
        assert_eq!(duration(10.0), "10s");
        assert_eq!(duration(30.0), "30s");
    }

    #[test]
    fn layout_degrades_by_priority() {
        let fit = Fit {
            big_widths: Some((14, 14)),
            has_status: true,
            quote_credit_lines: 0,
            quote_text_lines: 0,
            test_lines: 1,
            missed_lines: 1,
        };
        let wide = plan(80, 19, fit);
        assert!(wide.big);
        assert_eq!(wide.header_height, HEADER_BIG);
        assert_eq!(wide.main_height, 12);
        assert_eq!(wide.left_width, 36);
        assert_eq!(
            (wide.chars_height, wide.test_height, wide.missed_height),
            (4, 3, 3),
            "panels are only as tall as their content"
        );

        let many_test_lines = plan(80, 19, Fit { test_lines: 4, ..fit });
        assert_eq!(
            (
                many_test_lines.chars_height,
                many_test_lines.test_height,
                many_test_lines.missed_height
            ),
            (4, 6, 0),
            "a longer test panel leaves no room for most missed"
        );

        let small = plan(80, 11, fit);
        assert!(!small.big, "no room for the big header");
        assert_eq!(small.header_height, 4);
        assert_eq!(small.main_height, 7);
        assert_eq!(
            (small.chars_height, small.test_height, small.missed_height),
            (4, 3, 0),
            "most missed dropped first"
        );

        let quote = Fit {
            quote_credit_lines: 1,
            quote_text_lines: 1,
            missed_lines: 0,
            ..fit
        };
        let quoted = plan(80, 19, quote);
        assert_eq!(quoted.quote_height, 4, "a short quote's text fits");
        assert!(quoted.show_quote_text);
        assert_eq!(quoted.main_height, 8);
        let long = plan(
            80,
            19,
            Fit {
                quote_text_lines: 3,
                ..quote
            },
        );
        assert_eq!(long.quote_height, 3, "credits fit, long text is dropped");
        assert!(!long.show_quote_text);
        assert_eq!(long.main_height, 9);
        let tall = plan(
            80,
            24,
            Fit {
                quote_text_lines: 3,
                ..quote
            },
        );
        assert_eq!(tall.quote_height, 6);
        assert!(tall.show_quote_text);
        assert_eq!(tall.main_height, 11);
        let tiny = plan(80, 11, quote);
        assert_eq!(tiny.quote_height, 0, "quote panel dropped on tiny terminals");
        assert_eq!(tiny.main_height, 7);

        let narrow = plan(70, 19, fit);
        assert!(narrow.big, "three-digit big numbers still fit in 70 columns");
        assert_eq!(narrow.left_width, 32);
        let huge = plan(120, 30, fit);
        assert_eq!(huge.left_width, 44);
        let four_digits = Fit {
            big_widths: Some((30, 22)),
            ..fit
        };
        assert!(!plan(70, 19, four_digits).big, "falls back when too wide");
    }
}
