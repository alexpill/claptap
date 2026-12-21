//! Personal bests, from the history.

use crate::history::Record;

/// Where a finished run stands against the earlier runs with the same settings.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Pb {
    /// No earlier run with these settings: this one is the personal best.
    First,
    /// Beat the previous best (wpm, or stratagems per minute).
    New { previous: f64 },
    /// Didn't beat it (a tie doesn't either).
    Behind { best: f64 },
}

/// Modes with personal bests. Zen has no target and text sessions have any length, so their
/// speeds don't compare; a repeated run already knew its words, and a failed run missed a minimum.
fn has_pb(r: &Record) -> bool {
    !r.repeat && !r.failed && matches!(r.mode.as_str(), "time" | "words" | "quote" | "stratagem")
}

/// Runs that compete with each other: same mode, length, word list, punctuation and numbers.
/// Quote runs compete on the same quote, whatever the length filter that picked it.
pub fn same_key(a: &Record, b: &Record) -> bool {
    let target = if a.mode == "quote" {
        a.quote.is_some() && a.quote == b.quote
    } else {
        a.mode_value == b.mode_value
    };
    has_pb(a)
        && has_pb(b)
        && a.mode == b.mode
        && target
        && a.language == b.language
        && a.punctuation == b.punctuation
        && a.numbers == b.numbers
        && a.block_errors == b.block_errors
        && a.lazy == b.lazy
        && a.confidence == b.confidence
        && a.blind == b.blind
        && a.min_wpm == b.min_wpm
        && a.min_acc == b.min_acc
}

/// The best speed among `records` with the same settings as `key`.
pub fn best(records: &[Record], key: &Record) -> Option<f64> {
    best_run(records, key).map(|r| r.wpm)
}

/// The fastest run among `records` with the same settings as `key`; the first one on a tie.
pub fn best_run<'a>(records: &'a [Record], key: &Record) -> Option<&'a Record> {
    records
        .iter()
        .filter(|r| same_key(key, r))
        .reduce(|a, b| if b.wpm > a.wpm { b } else { a })
}

/// `record` against the `previous` runs; `None` for modes without personal bests.
pub fn compare(previous: &[Record], record: &Record) -> Option<Pb> {
    if !has_pb(record) {
        return None;
    }
    Some(match best(previous, record) {
        None => Pb::First,
        Some(best) if record.wpm > best => Pb::New { previous: best },
        Some(best) => Pb::Behind { best },
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::typing::Confidence;

    fn run(mode: &str, mode_value: u64, language: &str, wpm: f64) -> Record {
        Record {
            timestamp: 0,
            mode: mode.into(),
            mode_value,
            language: language.into(),
            wpm,
            raw: wpm,
            accuracy: 100.0,
            consistency: 0.0,
            correct_chars: 0,
            incorrect_chars: 0,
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
    fn compare_against_same_settings_only() {
        let history = vec![
            run("time", 30, "english", 80.0),
            run("time", 30, "english", 85.0),
            run("time", 60, "english", 120.0),
            run("time", 30, "french", 120.0),
            run("words", 30, "english", 120.0),
            Record {
                punctuation: true,
                ..run("time", 30, "english", 120.0)
            },
            Record {
                numbers: true,
                ..run("time", 30, "english", 120.0)
            },
        ];
        let r = |wpm| run("time", 30, "english", wpm);
        assert_eq!(compare(&history, &r(90.0)), Some(Pb::New { previous: 85.0 }));
        assert_eq!(
            compare(&history, &r(85.0)),
            Some(Pb::Behind { best: 85.0 }),
            "a tie isn't a pb"
        );
        assert_eq!(compare(&history, &r(70.0)), Some(Pb::Behind { best: 85.0 }));
        assert_eq!(
            compare(&history, &run("time", 15, "english", 10.0)),
            Some(Pb::First)
        );
        assert_eq!(compare(&[], &r(10.0)), Some(Pb::First));
        let blocked = Record {
            block_errors: true,
            ..r(50.0)
        };
        assert_eq!(
            compare(&history, &blocked),
            Some(Pb::First),
            "block errors competes apart"
        );
        let lazy = Record {
            lazy: true,
            ..r(50.0)
        };
        assert_eq!(compare(&history, &lazy), Some(Pb::First), "lazy competes apart");
        let repeat = Record {
            repeat: true,
            ..r(500.0)
        };
        assert_eq!(compare(&history, &repeat), None, "a repeat sets no personal best");
        assert_eq!(best(&[repeat], &r(0.0)), None, "nor counts as one");
        let confident = Record {
            confidence: Confidence::On,
            ..r(50.0)
        };
        assert_eq!(
            compare(&history, &confident),
            Some(Pb::First),
            "confidence competes apart"
        );
        let blind = Record {
            blind: true,
            ..r(50.0)
        };
        assert_eq!(compare(&history, &blind), Some(Pb::First), "blind competes apart");
        let minimum = Record {
            min_wpm: 40,
            ..r(50.0)
        };
        assert_eq!(
            compare(&history, &minimum),
            Some(Pb::First),
            "a wpm minimum competes apart"
        );
        let minimum_acc = Record {
            min_acc: 95,
            ..r(50.0)
        };
        assert_eq!(
            compare(&history, &minimum_acc),
            Some(Pb::First),
            "an accuracy minimum competes apart"
        );
        let failed = Record {
            failed: true,
            ..r(500.0)
        };
        assert_eq!(
            compare(&history, &failed),
            None,
            "a failed run sets no personal best"
        );
        assert_eq!(best(&[failed], &r(0.0)), None, "nor counts as one");
    }

    #[test]
    fn quotes_compete_per_quote() {
        let quote = |key: &str, filter, wpm| Record {
            quote: Some(key.into()),
            ..run("quote", filter, "english", wpm)
        };
        let history = vec![quote("a", 1, 80.0), quote("b", 1, 120.0)];
        assert_eq!(
            compare(&history, &quote("a", 0, 90.0)),
            Some(Pb::New { previous: 80.0 }),
            "same quote picked by another length filter"
        );
        assert_eq!(compare(&history, &quote("c", 1, 90.0)), Some(Pb::First));
        let keyless = run("quote", 1, "english", 90.0);
        assert_eq!(
            compare(&[keyless], &run("quote", 1, "english", 50.0)),
            Some(Pb::First)
        );
    }

    #[test]
    fn zen_and_text_have_no_pb() {
        let history = vec![run("zen", 0, "", 80.0), run("text", 0, "book", 80.0)];
        assert_eq!(compare(&history, &run("zen", 0, "", 90.0)), None);
        assert_eq!(compare(&history, &run("text", 0, "book", 90.0)), None);
        assert_eq!(
            compare(&[run("stratagem", 30, "", 20.0)], &run("stratagem", 30, "", 25.0)),
            Some(Pb::New { previous: 20.0 })
        );
    }
}
