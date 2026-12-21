use std::time::{Duration, Instant};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Limit {
    Time(u64),
    Words(usize),
    /// Free typing: no target (what you type becomes it), ends with `finish`.
    Zen,
    /// A text: ends after its last word, or earlier with `finish`.
    Text,
}

/// One second of the test, used for the results graph.
#[derive(Clone, Debug, PartialEq)]
pub struct Sample {
    pub second: u64,
    /// Cumulative WPM from the start up to the end of this second.
    pub wpm: f64,
    /// Keystrokes in this second only, as WPM.
    pub raw: f64,
    pub errors: u32,
}

#[derive(Clone, Debug)]
pub struct Stats {
    pub wpm: f64,
    pub raw: f64,
    pub accuracy: f64,
    pub consistency: f64,
    /// Characters typed in the right place (plus a finished correct word's space).
    pub correct_chars: usize,
    /// Characters typed in the wrong place.
    pub incorrect_chars: usize,
    /// Characters typed past the end of their word.
    pub extra_chars: usize,
    /// Target characters left out when moving past a word.
    pub missed_chars: usize,
    pub duration: f64,
    pub samples: Vec<Sample>,
    /// Up to five words with the most wrong keys and missed characters, most first.
    pub most_missed: Vec<(String, u32)>,
    /// Set when the run ended early for missing a `min_wpm` or `min_acc` minimum.
    pub failure: Option<Failure>,
}

/// The pace caret: a second caret moving at a steady speed from the first keystroke.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Pace {
    #[default]
    Off,
    /// The personal best for the test's settings (see `stats::best`); none on a first run.
    Pb,
    /// A fixed speed, in wpm.
    Wpm(u64),
}

impl Pace {
    /// The config file spelling, also how the settings screen shows it.
    pub fn name(self) -> String {
        match self {
            Pace::Off => "off".into(),
            Pace::Pb => "pb".into(),
            Pace::Wpm(n) => n.to_string(),
        }
    }

    /// `off`, `pb` or a speed in wpm.
    pub fn parse(s: &str) -> Option<Pace> {
        match s {
            "off" => Some(Pace::Off),
            "pb" => Some(Pace::Pb),
            n => n.parse().ok().filter(|&n| n > 0).map(Pace::Wpm),
        }
    }
}

impl<'de> serde::Deserialize<'de> for Pace {
    /// `pace = "pb"` or `pace = 80`.
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        #[derive(serde::Deserialize)]
        #[serde(untagged)]
        enum Raw {
            Wpm(i64),
            Name(String),
        }
        let pace = match Raw::deserialize(d)? {
            Raw::Wpm(n) => Pace::parse(&n.to_string()),
            Raw::Name(s) => Pace::parse(&s),
        };
        pace.ok_or_else(|| serde::de::Error::custom("pace must be \"off\", \"pb\" or a speed in wpm above 0"))
    }
}

/// What a wrong key does.
#[derive(Clone, Copy, Debug, Default, PartialEq, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Errors {
    /// The wrong letter is typed and shown; you can go back and fix it or leave it.
    #[default]
    Allow,
    /// The wrong key counts as an error but the caret waits for the right letter.
    Block,
}

impl Errors {
    pub const ALL: [Errors; 2] = [Errors::Allow, Errors::Block];

    /// The config file spelling.
    pub fn name(self) -> &'static str {
        match self {
            Errors::Allow => "allow",
            Errors::Block => "block",
        }
    }
}

/// Backspace rules.
#[derive(Clone, Copy, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Confidence {
    /// Backspace can go back into a wrong previous word.
    #[default]
    Off,
    /// Backspace stays in the current word: once past a word, it's kept.
    On,
    /// No backspace at all (ctrl+backspace included).
    Max,
}

impl Confidence {
    pub const ALL: [Confidence; 3] = [Confidence::Off, Confidence::On, Confidence::Max];

    /// The config file spelling.
    pub fn name(self) -> &'static str {
        match self {
            Confidence::Off => "off",
            Confidence::On => "on",
            Confidence::Max => "max",
        }
    }
}

/// Why a test failed a difficulty minimum.
#[derive(Clone, Debug, PartialEq)]
pub enum Failure {
    Wpm { min: u64, got: f64 },
    Accuracy { min: u64, got: f64 },
}

impl Failure {
    /// One line for the results screen.
    pub fn message(&self) -> String {
        match self {
            Failure::Wpm { min, got } => {
                format!("failed: {got:.1} wpm is under the {min} wpm minimum")
            }
            Failure::Accuracy { min, got } => {
                format!("failed: {got:.1}% accuracy is under the {min}% minimum")
            }
        }
    }
}

/// Minimums are checked once per second from this many seconds in, and at the end.
const FAIL_GRACE_SECS: u64 = 3;

/// The letter without its accent (`é` → `e`, `Ü` → `U`), keeping the case; other chars as they are.
/// shortcut: a hand-written table for the built-in languages, not Unicode decomposition; ligatures
/// (`œ`, `æ`) and `ß` stay as they are since they'd need two keys. Extend it if a user list needs more.
pub fn base_letter(c: char) -> char {
    let lower = c.to_lowercase().next().unwrap_or(c);
    let base = match lower {
        'à' | 'á' | 'â' | 'ã' | 'ä' | 'å' => 'a',
        'ç' => 'c',
        'è' | 'é' | 'ê' | 'ë' => 'e',
        'ì' | 'í' | 'î' | 'ï' => 'i',
        'ñ' => 'n',
        'ò' | 'ó' | 'ô' | 'õ' | 'ö' => 'o',
        'ù' | 'ú' | 'û' | 'ü' => 'u',
        'ý' | 'ÿ' => 'y',
        _ => return c,
    };
    if c.is_uppercase() {
        base.to_ascii_uppercase()
    } else {
        base
    }
}

/// What the pace caret follows, once the setting is resolved for a test.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Racer<'a> {
    /// A steady speed, in wpm.
    Wpm(f64),
    /// A replay of an earlier run on the same text, see `Test::ghost`: `points` cover `chars`
    /// characters, and the caret stops there once the replay is over.
    Ghost { points: &'a [u32], chars: usize },
}

/// A ghost has at most this many points, and fewer on short texts so a part keeps at least
/// `GHOST_PART` characters.
const GHOST_POINTS: usize = 20;
const GHOST_PART: usize = 5;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Next {
    Char(char),
    /// The current word has a mistake to erase first.
    Backspace,
}

pub struct Test {
    pub words: Vec<String>,
    /// What the user typed for each word so far; the last entry is the current word.
    pub typed: Vec<String>,
    pub limit: Limit,
    start: Option<Instant>,
    end: Option<Instant>,
    /// (seconds since start, correct) for every non-backspace keystroke.
    keystrokes: Vec<(f64, bool)>,
    /// `Errors::Block`: a wrong key is counted but not typed.
    pub block_errors: bool,
    /// The last key was a wrong one refused by `block_errors`.
    blocked: bool,
    /// Lazy mode: an accented letter accepts its base letter (`e` for `é`).
    pub lazy: bool,
    /// Backspace rules (`confidence` setting).
    pub confidence: Confidence,
    /// Blind mode: errors hidden while typing, only shown on the results screen.
    pub blind: bool,
    /// Fail the test under this wpm; 0 = off.
    pub min_wpm: u64,
    /// Fail the test under this accuracy %; 0 = off.
    pub min_acc: u64,
    /// Last whole second checked against the minimums.
    checked_sec: u64,
    /// Why the test ended early for a minimum, if it did.
    failure: Option<Failure>,
    /// (seconds since start, caret) each time a key moved the caret forward, for `ghost`.
    progress: Vec<(f64, usize)>,
    /// Wrong keys per word (fixed mistakes still count), for the results screen.
    word_errors: Vec<u32>,
    /// Text and zen sessions: after this long without a key the clock stops (`paused`), and
    /// the next key resumes it as if the break had lasted only this long.
    pub idle_pause: Option<Duration>,
    /// The last typed key, for `idle_pause`.
    last_key: Option<Instant>,
}

impl Test {
    /// A zen test: nothing to copy, every keystroke counts as correct.
    pub fn zen() -> Self {
        Test::new(vec![String::new()], Limit::Zen)
    }

    fn is_zen(&self) -> bool {
        self.limit == Limit::Zen
    }

    /// Ends a started zen or text test now; does nothing otherwise.
    pub fn finish(&mut self, now: Instant) {
        if matches!(self.limit, Limit::Zen | Limit::Text) && self.started() && !self.finished() {
            self.finish_at(self.clock(now));
        }
    }

    /// Ends the test at `at` and checks whether it missed a configured minimum.
    fn finish_at(&mut self, at: Instant) {
        self.end = Some(at);
        self.failure = self.check_min(at);
    }

    /// The failure under `min_wpm` or `min_acc`, using the run's stats at `now`. Zen has no
    /// target nor end and text sessions have any length, so minimums don't apply to them.
    fn check_min(&self, now: Instant) -> Option<Failure> {
        if matches!(self.limit, Limit::Zen | Limit::Text) {
            return None;
        }
        if self.min_wpm > 0 {
            let wpm = self.live_wpm(now);
            if wpm < self.min_wpm as f64 {
                return Some(Failure::Wpm {
                    min: self.min_wpm,
                    got: wpm,
                });
            }
        }
        if self.min_acc > 0 {
            let accuracy = self.live_accuracy();
            if accuracy < self.min_acc as f64 {
                return Some(Failure::Accuracy {
                    min: self.min_acc,
                    got: accuracy,
                });
            }
        }
        None
    }

    pub fn new(words: Vec<String>, limit: Limit) -> Self {
        Test {
            words,
            typed: vec![String::new()],
            limit,
            start: None,
            end: None,
            keystrokes: Vec::new(),
            block_errors: false,
            blocked: false,
            lazy: false,
            confidence: Confidence::Off,
            blind: false,
            min_wpm: 0,
            min_acc: 0,
            checked_sec: 0,
            failure: None,
            progress: Vec::new(),
            word_errors: vec![0],
            idle_pause: None,
            last_key: None,
        }
    }

    pub fn started(&self) -> bool {
        self.start.is_some()
    }

    pub fn finished(&self) -> bool {
        self.end.is_some()
    }

    /// The last key was wrong and refused (`block_errors`), until the right one or a backspace.
    pub fn blocked(&self) -> bool {
        self.blocked
    }

    pub fn elapsed(&self, now: Instant) -> f64 {
        match self.start {
            Some(s) => (self.end.unwrap_or(self.clock(now)) - s).as_secs_f64(),
            None => 0.0,
        }
    }

    /// `now`, or the moment the clock stopped while `paused`.
    fn clock(&self, now: Instant) -> Instant {
        match (self.idle_pause, self.last_key) {
            (Some(idle), Some(last)) => now.min(last + idle),
            _ => now,
        }
    }

    /// The clock is stopped: no key for `idle_pause` in a running session.
    pub fn paused(&self, now: Instant) -> bool {
        self.started() && !self.finished() && self.clock(now) < now
    }

    /// Moves the start forward by the idle time past `idle_pause`, so the break doesn't count.
    fn resume(&mut self, now: Instant) {
        let clock = self.clock(now);
        if let Some(start) = &mut self.start {
            *start += now - clock;
        }
        self.last_key = Some(now);
    }

    /// Ends a time-mode test once its duration is over, or fails it under a minimum during the
    /// run (checked once per second from the grace period on). Returns true if it just ended.
    pub fn tick(&mut self, now: Instant) -> bool {
        if self.finished() {
            return false;
        }
        let Some(start) = self.start else {
            return false;
        };
        if let Limit::Time(secs) = self.limit
            && now - start >= Duration::from_secs(secs)
        {
            self.finish_at(start + Duration::from_secs(secs));
            return true;
        }
        let sec = self.elapsed(now).floor() as u64;
        if sec >= FAIL_GRACE_SECS && sec > self.checked_sec {
            self.checked_sec = sec;
            if let Some(failure) = self.check_min(now) {
                self.failure = Some(failure);
                self.end = Some(now);
                return true;
            }
        }
        false
    }

    pub fn type_char(&mut self, c: char, now: Instant) {
        if self.finished() {
            return;
        }
        self.resume(now);
        let start = *self.start.get_or_insert(now);
        let t = (now - start).as_secs_f64();
        let i = self.typed.len() - 1;

        if self.is_zen() {
            // The target follows the input, so the counts and the view work unchanged.
            if c != ' ' {
                self.typed[i].push(c);
                self.words[i].push(c);
            } else if !self.typed[i].is_empty() {
                self.typed.push(String::new());
                self.words.push(String::new());
                self.word_errors.push(0);
            } else {
                return;
            }
            self.keystrokes.push((t, true));
            return;
        }

        if c == ' ' {
            if self.typed[i].is_empty() {
                return;
            }
            let correct = self.typed[i] == self.words[i];
            self.keystrokes.push((t, correct));
            if !correct {
                self.word_errors[i] += 1;
            }
            self.blocked = self.block_errors && !correct;
            if self.blocked {
                return;
            }
            if self.typed.len() == self.words.len() {
                self.finish_at(now);
            } else {
                self.typed.push(String::new());
                self.word_errors.push(0);
                self.progress.push((t, self.caret()));
            }
            return;
        }

        let pos = self.typed[i].chars().count();
        let expected = self.words[i].chars().nth(pos);
        // Lazy mode types the accented letter itself, so the view and stats see a match.
        let c = match expected {
            Some(e) if self.lazy && e != c && base_letter(e) == c => e,
            _ => c,
        };
        let correct = expected == Some(c);
        self.keystrokes.push((t, correct));
        if !correct {
            self.word_errors[i] += 1;
        }
        self.blocked = self.block_errors && !correct;
        if self.blocked {
            return;
        }
        self.typed[i].push(c);
        self.progress.push((t, self.caret()));
        // The last word ends the test without a trailing space, like monkeytype.
        if self.typed.len() == self.words.len() && self.typed[i] == self.words[i] {
            self.finish_at(now);
        }
    }

    /// The key the user should press next, for the on-screen keyboard.
    pub fn next_key(&self) -> Option<Next> {
        if self.finished() || self.is_zen() {
            return None;
        }
        let i = self.typed.len() - 1;
        // Blind mode: hint the target letter at the typed position, without giving a mistake away.
        if self.blind {
            let pos = self.typed[i].chars().count();
            return match self.words[i].chars().nth(pos) {
                Some(c) if self.lazy => Some(Next::Char(base_letter(c))),
                Some(c) => Some(Next::Char(c)),
                None if i + 1 < self.words.len() => Some(Next::Char(' ')),
                None => None,
            };
        }
        let rest = self.words[i].strip_prefix(self.typed[i].as_str());
        match rest.map(|r| r.chars().next()) {
            None if self.confidence == Confidence::Max => None,
            None => Some(Next::Backspace),
            Some(Some(c)) if self.lazy => Some(Next::Char(base_letter(c))),
            Some(Some(c)) => Some(Next::Char(c)),
            Some(None) if i + 1 < self.words.len() => Some(Next::Char(' ')),
            Some(None) => None,
        }
    }

    pub fn backspace(&mut self) {
        if self.finished() || self.confidence == Confidence::Max {
            return;
        }
        self.blocked = false;
        let i = self.typed.len() - 1;
        if self.is_zen() {
            // Free text: back over the space into any word, unless confidence keeps us here.
            if self.typed[i].pop().is_some() {
                self.words[i].pop();
            } else if i > 0 && self.confidence != Confidence::On {
                self.typed.pop();
                self.words.pop();
                self.word_errors.truncate(self.typed.len());
            }
            return;
        }
        if self.typed[i].pop().is_none()
            && self.confidence == Confidence::Off
            && i > 0
            && self.typed[i - 1] != self.words[i - 1]
        {
            // Only allow going back into a previous word if it has mistakes.
            self.typed.pop();
            self.word_errors.truncate(self.typed.len());
        }
    }

    /// Clears the current word; on an empty word, goes back into the previous one if it has mistakes and clears it.
    pub fn delete_word(&mut self) {
        if self.finished() || self.confidence == Confidence::Max {
            return;
        }
        if self.typed.last().is_some_and(String::is_empty) {
            self.backspace();
        }
        if let Some(word) = self.typed.last_mut() {
            word.clear();
        }
        if self.is_zen()
            && let Some(word) = self.words.last_mut()
        {
            word.clear();
        }
    }

    /// Characters typed correctly, incorrectly, past the end of a word, and missed when moving
    /// past a word. A finished correct word also counts its space as correct.
    fn char_counts(&self) -> (usize, usize, usize, usize) {
        let (mut ok, mut bad, mut extra, mut missed) = (0, 0, 0, 0);
        for (i, typed) in self.typed.iter().enumerate() {
            let target: Vec<char> = self.words[i].chars().collect();
            let typed_chars: Vec<char> = typed.chars().collect();
            for (j, c) in typed_chars.iter().enumerate() {
                match target.get(j) {
                    Some(want) if want == c => ok += 1,
                    Some(_) => bad += 1,
                    None => extra += 1,
                }
            }
            if i + 1 < self.typed.len() {
                if *typed == self.words[i] {
                    ok += 1;
                }
                missed += target.len().saturating_sub(typed_chars.len());
            }
        }
        (ok, bad, extra, missed)
    }

    /// Up to five words with the most wrong keys and missed characters, most first; tied
    /// words keep their order of appearance. Repeated words are combined.
    fn most_missed(&self) -> Vec<(String, u32)> {
        let mut counts: Vec<(String, u32)> = Vec::new();
        for (i, word) in self.words.iter().enumerate() {
            if word.is_empty() || i >= self.typed.len() {
                continue;
            }
            let mut n = self.word_errors.get(i).copied().unwrap_or(0);
            if i + 1 < self.typed.len() {
                let target = word.chars().count();
                let typed = self.typed[i].chars().count();
                n += target.saturating_sub(typed) as u32;
            }
            if n == 0 {
                continue;
            }
            match counts.iter_mut().find(|(w, _)| w == word) {
                Some((_, total)) => *total += n,
                None => counts.push((word.clone(), n)),
            }
        }
        counts.sort_by_key(|(_, n)| std::cmp::Reverse(*n));
        counts.truncate(5);
        counts
    }

    /// Where the pace caret is: (word, character in it), the word's length meaning the space
    /// after it. `None` before the first keystroke, once finished, or past the last word.
    pub fn pace_position(&self, racer: Racer, now: Instant) -> Option<(usize, usize)> {
        if self.finished() {
            return None;
        }
        let mut chars = self.pace_chars(racer, now)?;
        for (i, word) in self.words.iter().enumerate() {
            let len = word.chars().count();
            if chars < len || (chars == len && i + 1 < self.words.len()) {
                return Some((i, chars));
            }
            chars -= (len + 1).min(chars);
        }
        None
    }

    /// Characters, spaces included, the pace caret has gone through since the first keystroke.
    fn pace_chars(&self, racer: Racer, now: Instant) -> Option<usize> {
        if !self.started() || self.is_zen() {
            return None;
        }
        let secs = self.elapsed(now);
        Some(match racer {
            // Same unit as `wpm()`: five characters, spaces included, per word.
            Racer::Wpm(wpm) => (wpm * 5.0 / 60.0 * secs) as usize,
            Racer::Ghost { points, chars } => ghost_at(points, chars, secs),
        })
    }

    /// How many characters the caret is ahead of (positive) or behind (negative) the pace caret.
    /// Mistakes count as progress, like the caret's place on the screen.
    pub fn pace_gap(&self, racer: Racer, now: Instant) -> Option<i64> {
        let pace = self.pace_chars(racer, now)?;
        Some(self.caret() as i64 - pace as i64)
    }

    /// The caret's place in the text: characters, spaces included, before it.
    fn caret(&self) -> usize {
        let current = self.typed.len() - 1;
        let done: usize = self.words[..current].iter().map(|w| w.chars().count() + 1).sum();
        done + self.typed[current].chars().count()
    }

    /// The whole text's length, spaces between words included.
    pub fn text_len(&self) -> usize {
        self.words.iter().map(|w| w.chars().count() + 1).sum::<usize>() - 1
    }

    /// Characters a ghost (see `ghost`) covers: the whole text, or what was typed when the run
    /// stopped before its end (time mode, a failed minimum).
    pub fn ghost_span(&self) -> usize {
        if matches!(self.limit, Limit::Time(_)) || self.failure.is_some() {
            self.caret().min(self.text_len())
        } else {
            self.text_len()
        }
    }

    /// This finished run as a ghost to race later on the same text: the covered text (see
    /// `ghost_span`) is cut into equal parts (`GHOST_POINTS` at most, `GHOST_PART` characters
    /// at least), and each point is when the caret first got through a part, in milliseconds
    /// since the first keystroke. The last point is the run's duration, so the replay ends with
    /// the run; in between it's approximate, the pace caret goes straight from one point to the
    /// next.
    pub fn ghost(&self, now: Instant) -> Option<Vec<u32>> {
        if !self.finished() || self.is_zen() {
            return None;
        }
        let total = self.ghost_span();
        let n = (total / GHOST_PART).clamp(1, GHOST_POINTS);
        let ms = |secs: f64| (secs * 1000.0).round() as u32;
        let mut points: Vec<u32> = (1..n)
            .map(|k| {
                let mark = (k * total).div_ceil(n);
                let t = self.progress.iter().find(|p| p.1 >= mark).map_or(0.0, |p| p.0);
                ms(t)
            })
            .collect();
        points.push(ms(self.elapsed(now)));
        Some(points)
    }

    pub fn live_wpm(&self, now: Instant) -> f64 {
        wpm(self.char_counts().0, self.elapsed(now))
    }

    pub fn live_accuracy(&self) -> f64 {
        accuracy(&self.keystrokes)
    }

    pub fn stats(&self, now: Instant) -> Stats {
        let duration = self.elapsed(now);
        let (correct_chars, incorrect_chars, extra_chars, missed_chars) = self.char_counts();
        let seconds = duration.ceil().max(1.0) as u64;
        let mut samples = Vec::new();
        for s in 1..=seconds {
            let (lo, hi) = ((s - 1) as f64, s as f64);
            let upto = self.keystrokes.iter().filter(|k| k.0 < hi);
            let in_sec: Vec<_> = self.keystrokes.iter().filter(|k| k.0 >= lo && k.0 < hi).collect();
            // The last second may be partial.
            let span = (duration.min(hi) - lo).max(0.001);
            samples.push(Sample {
                second: s,
                wpm: wpm(upto.filter(|k| k.1).count(), duration.min(hi)),
                raw: wpm(in_sec.len(), span),
                errors: in_sec.iter().filter(|k| !k.1).count() as u32,
            });
        }
        Stats {
            wpm: wpm(correct_chars, duration),
            raw: wpm(self.keystrokes.len(), duration),
            accuracy: accuracy(&self.keystrokes),
            consistency: consistency(&samples.iter().map(|s| s.raw).collect::<Vec<_>>()),
            correct_chars,
            incorrect_chars,
            extra_chars,
            missed_chars,
            duration,
            samples,
            most_missed: self.most_missed(),
            failure: self.failure.clone(),
        }
    }
}

/// Where a ghost (see `Test::ghost`) is after `secs`, covering `chars` characters.
fn ghost_at(points: &[u32], chars: usize, secs: f64) -> usize {
    let n = points.len() as f64;
    let ms = secs * 1000.0;
    let Some(k) = points.iter().position(|&p| ms < p as f64) else {
        return chars;
    };
    let (from, to) = (if k == 0 { 0.0 } else { points[k - 1] as f64 }, points[k] as f64);
    let part = chars as f64 / n;
    (part * (k as f64 + (ms - from) / (to - from))) as usize
}

fn wpm(chars: usize, secs: f64) -> f64 {
    if secs <= 0.0 {
        return 0.0;
    }
    chars as f64 / 5.0 * 60.0 / secs
}

fn accuracy(keys: &[(f64, bool)]) -> f64 {
    if keys.is_empty() {
        return 100.0;
    }
    keys.iter().filter(|k| k.1).count() as f64 * 100.0 / keys.len() as f64
}

/// 100 minus the coefficient of variation of per-second raw speed, clamped to 0..=100.
fn consistency(raw: &[f64]) -> f64 {
    let n = raw.len() as f64;
    let mean = raw.iter().sum::<f64>() / n.max(1.0);
    if mean == 0.0 {
        return 0.0;
    }
    let sd = (raw.iter().map(|r| (r - mean).powi(2)).sum::<f64>() / n).sqrt();
    (100.0 - sd / mean * 100.0).clamp(0.0, 100.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test(words: &[&str], limit: Limit) -> Test {
        Test::new(words.iter().map(|w| w.to_string()).collect(), limit)
    }

    fn type_str(t: &mut Test, s: &str, start: Instant, step_ms: u64) {
        for (i, c) in s.chars().enumerate() {
            t.type_char(c, start + Duration::from_millis(step_ms * i as u64));
        }
    }

    #[test]
    fn idle_pause_stops_the_clock() {
        let mut t = test(&["ab", "cd", "ef"], Limit::Text);
        t.idle_pause = Some(Duration::from_secs(5));
        let start = Instant::now();
        type_str(&mut t, "ab ", start, 1000);
        let at = |s: u64| start + Duration::from_secs(s);
        assert!(!t.paused(at(4)));
        assert_eq!(t.elapsed(at(4)), 4.0);
        // Keys at 0, 1 and 2 s: the clock stops at 7 s.
        assert!(t.paused(at(8)));
        assert_eq!(t.elapsed(at(60)), 7.0, "stopped 5 s after the last key");
        // The next key resumes it: the break counts as 5 s.
        t.type_char('c', at(60));
        assert!(!t.paused(at(60)));
        assert_eq!(t.elapsed(at(61)), 8.0);
        assert_eq!(t.keystrokes.last().unwrap().0, 7.0);
        t.finish(at(100));
        assert_eq!(
            t.elapsed(at(200)),
            12.0,
            "esc during a pause doesn't count the pause"
        );
    }

    #[test]
    fn pace_position_moves_at_the_given_speed() {
        let mut t = test(&["hello", "world"], Limit::Words(2));
        let start = Instant::now();
        let at = |ms| start + Duration::from_millis(ms);
        assert_eq!(t.pace_position(Racer::Wpm(60.0), start), None, "not started");
        t.type_char('h', start);
        // 60 wpm = 5 characters a second.
        assert_eq!(t.pace_position(Racer::Wpm(60.0), at(0)), Some((0, 0)));
        assert_eq!(t.pace_position(Racer::Wpm(60.0), at(900)), Some((0, 4)));
        assert_eq!(
            t.pace_position(Racer::Wpm(60.0), at(1000)),
            Some((0, 5)),
            "the space"
        );
        assert_eq!(t.pace_position(Racer::Wpm(60.0), at(1200)), Some((1, 0)));
        assert_eq!(t.pace_position(Racer::Wpm(60.0), at(2100)), Some((1, 4)));
        assert_eq!(
            t.pace_position(Racer::Wpm(60.0), at(2200)),
            None,
            "past the last word"
        );
        assert_eq!(t.pace_position(Racer::Wpm(120.0), at(1100)), None);
        type_str(&mut t, "ello world", at(10), 10);
        assert_eq!(t.pace_position(Racer::Wpm(60.0), at(200)), None, "finished");
    }

    #[test]
    fn pace_gap_counts_characters_ahead_or_behind() {
        let mut t = test(&["hello", "world"], Limit::Words(2));
        let start = Instant::now();
        let at = |ms| start + Duration::from_millis(ms);
        assert_eq!(t.pace_gap(Racer::Wpm(60.0), start), None, "not started");
        // 7 characters (with the space) in 0.6 s against 5 a second: 4 ahead.
        type_str(&mut t, "hello w", start, 100);
        assert_eq!(t.pace_gap(Racer::Wpm(60.0), at(600)), Some(4));
        assert_eq!(t.pace_gap(Racer::Wpm(60.0), at(2000)), Some(-3));
        // A mistake still moves the caret.
        t.type_char('x', at(2000));
        assert_eq!(t.pace_gap(Racer::Wpm(60.0), at(2000)), Some(-2));
    }

    #[test]
    fn ghost_marks_when_the_caret_got_through_each_part() {
        // 4 words of 4 letters: 19 characters, so 3 parts (at least 5 characters each).
        let mut t = test(&["abcd", "efgh", "ijkl", "mnop"], Limit::Words(4));
        let start = Instant::now();
        let at = |ms| start + Duration::from_millis(ms);
        assert_eq!(t.ghost(start), None, "not finished");
        // Parts end at characters 7 and 13. A mistake fixed later doesn't move the marks.
        type_str(&mut t, "abcd efx", start, 100);
        t.backspace();
        type_str(&mut t, "gh ijkl mnop", at(1000), 200);
        assert_eq!(t.ghost(at(5000)), Some(vec![600, 2000, 3200]));
        assert_eq!(test(&["ab"], Limit::Words(1)).ghost(start), None);
        let mut short = test(&["ab"], Limit::Words(1));
        type_str(&mut short, "ab", start, 300);
        assert_eq!(short.ghost(at(300)), Some(vec![300]), "one point on a short text");
    }

    #[test]
    fn ghost_replays_the_run() {
        let mut t = test(&["abcd", "efgh", "ijkl", "mnop"], Limit::Words(4));
        let start = Instant::now();
        let at = |ms| start + Duration::from_millis(ms);
        t.type_char('a', start);
        // Parts of 19 / 3 characters: 6.33 in the first second, then 6.33 more in 3 s.
        let ghost = Racer::Ghost {
            points: &[1000, 4000, 4500],
            chars: 19,
        };
        assert_eq!(t.pace_chars(ghost, at(500)), Some(3));
        assert_eq!(t.pace_chars(ghost, at(1000)), Some(6));
        assert_eq!(t.pace_chars(ghost, at(2500)), Some(9));
        assert_eq!(t.pace_chars(ghost, at(4500)), Some(19), "ends with the run");
        assert_eq!(t.pace_position(ghost, at(2500)), Some((1, 4)));
        assert_eq!(t.pace_position(ghost, at(9000)), None, "past the last word");
        assert_eq!(t.pace_gap(ghost, at(1000)), Some(-5));
    }

    #[test]
    fn time_ghost_covers_only_the_typed_part_and_stops() {
        let mut t = test(&["abcd", "efgh", "ijkl"], Limit::Time(10));
        let start = Instant::now();
        let at = |ms| start + Duration::from_millis(ms);
        type_str(&mut t, "abcd e", start, 100);
        assert!(t.tick(at(10_000)));
        assert_eq!(t.ghost_span(), 6, "what was typed, not the whole text");
        let ghost = t.ghost(at(10_000)).unwrap();
        assert_eq!(ghost, vec![10_000]);
        // The repeat replays the same words; its ghost stops where the first run stopped.
        let mut repeat = test(&["abcd", "efgh", "ijkl"], Limit::Time(10));
        repeat.type_char('a', start);
        let racer = Racer::Ghost {
            points: &ghost,
            chars: t.ghost_span(),
        };
        assert_eq!(repeat.pace_position(racer, at(5000)), Some((0, 3)));
        assert_eq!(repeat.pace_position(racer, at(10_000)), Some((1, 1)));
        assert_eq!(
            repeat.pace_position(racer, at(60_000)),
            Some((1, 1)),
            "after the ghost's end the caret stops"
        );
        // A run that failed a minimum stopped early too: its ghost covers what was typed.
        let mut t = test(&["abcd", "efgh", "ijkl"], Limit::Words(3));
        t.min_wpm = 1000;
        type_str(&mut t, "abc", start, 100);
        assert!(t.tick(at(3000)));
        assert_eq!(t.ghost_span(), 3);
    }

    #[test]
    fn blocked_errors_wait_for_the_right_key() {
        let mut t = test(&["ab", "cd"], Limit::Words(2));
        t.block_errors = true;
        let start = Instant::now();
        type_str(&mut t, "axb", start, 100);
        assert_eq!(t.typed, vec!["ab"]);
        assert!(!t.blocked(), "the right key clears it");
        // A space before the word is done is refused too, and so is a letter past its end.
        t.type_char('e', start);
        assert!(t.blocked());
        assert_eq!(
            t.next_key(),
            Some(Next::Char(' ')),
            "the hint keeps the expected key"
        );
        type_str(&mut t, " cd", start, 100);
        assert!(t.finished());
        let s = t.stats(start + Duration::from_millis(400));
        assert_eq!((s.correct_chars, s.incorrect_chars), (5, 0));
        assert!(
            (s.accuracy - 5.0 * 100.0 / 7.0).abs() < 1e-9,
            "refused keys count against accuracy"
        );

        let mut t = test(&["ab", "cd"], Limit::Words(2));
        t.block_errors = true;
        type_str(&mut t, "a ", start, 10);
        assert_eq!(t.typed, vec!["a"], "space refused in an unfinished word");
        assert!(t.blocked());
        t.backspace();
        assert!(!t.blocked());
    }

    #[test]
    fn base_letters() {
        assert_eq!(base_letter('é'), 'e');
        assert_eq!(base_letter('Ü'), 'U');
        assert_eq!(base_letter('ç'), 'c');
        assert_eq!(base_letter('œ'), 'œ');
        assert_eq!(base_letter('x'), 'x');
    }

    #[test]
    fn lazy_mode_accepts_base_letters() {
        let mut t = test(&["été", "Ça"], Limit::Words(2));
        t.lazy = true;
        let start = Instant::now();
        assert_eq!(
            t.next_key(),
            Some(Next::Char('e')),
            "the hint shows the key to press"
        );
        type_str(&mut t, "ete Ca", start, 100);
        assert!(t.finished());
        assert_eq!(t.typed, vec!["été", "Ça"], "the accented letters are typed");
        let s = t.stats(start + Duration::from_secs(1));
        assert_eq!(s.accuracy, 100.0);

        // The accented letter itself still works, and a wrong base letter is still wrong.
        let mut t = test(&["été"], Limit::Words(1));
        t.lazy = true;
        type_str(&mut t, "éa", start, 100);
        assert_eq!(t.typed, vec!["éa"]);

        // Off: the base letter is a mistake.
        let mut t = test(&["été"], Limit::Words(1));
        type_str(&mut t, "e", start, 100);
        assert_eq!(t.typed, vec!["e"]);
        assert!(t.stats(start + Duration::from_secs(1)).accuracy < 100.0);
    }

    #[test]
    fn confidence_limits_backspace() {
        let start = Instant::now();
        // On: backspace stays in the current word, even when the previous one has mistakes.
        let mut t = test(&["ab", "cd", "ef"], Limit::Words(3));
        t.confidence = Confidence::On;
        type_str(&mut t, "ax c", start, 10);
        t.backspace();
        assert_eq!(t.typed, vec!["ax", ""]);
        t.backspace();
        assert_eq!(t.typed, vec!["ax", ""], "can't go back to the previous word");
        t.delete_word();
        assert_eq!(t.typed, vec!["ax", ""], "nor clear it with ctrl+backspace");
        // Off: backspace goes back into a wrong previous word (see errors_and_backspace).
        // Max: no backspace at all, and no backspace hint.
        let mut t = test(&["ab", "cd"], Limit::Words(2));
        t.confidence = Confidence::Max;
        type_str(&mut t, "ax", start, 10);
        assert_eq!(t.next_key(), None);
        t.backspace();
        t.delete_word();
        assert_eq!(t.typed, vec!["ax"]);
        // Zen: on stays in the current word, max does nothing either.
        let mut t = Test::zen();
        t.confidence = Confidence::On;
        type_str(&mut t, "ab cd", start, 10);
        t.backspace();
        assert_eq!(t.typed, vec!["ab", "c"]);
        t.backspace();
        t.backspace();
        assert_eq!(t.typed, vec!["ab", ""]);
        let mut t = Test::zen();
        t.confidence = Confidence::Max;
        type_str(&mut t, "ab", start, 10);
        t.backspace();
        t.delete_word();
        assert_eq!(t.typed, vec!["ab"]);
    }

    #[test]
    fn blind_mode_still_counts_errors() {
        let mut t = test(&["ab", "cd"], Limit::Words(2));
        t.blind = true;
        let start = Instant::now();
        t.type_char('x', start);
        assert_eq!(
            t.next_key(),
            Some(Next::Char('b')),
            "the hint doesn't reveal the mistake"
        );
        t.type_char('b', start);
        assert_eq!(t.next_key(), Some(Next::Char(' ')), "past the word: space");
        t.backspace();
        t.backspace();
        t.type_char('a', start);
        assert_eq!(t.next_key(), Some(Next::Char('b')));
        type_str(&mut t, "b cd", start, 10);
        assert!(t.finished());
        let s = t.stats(start + Duration::from_millis(100));
        assert!(s.accuracy < 100.0, "errors show on the results screen");
        assert!(s.failure.is_none());
        // A weak-keyboard accented letter hints its base letter in lazy mode too.
        let mut t = test(&["aé"], Limit::Words(1));
        t.blind = true;
        t.lazy = true;
        t.type_char('x', start);
        assert_eq!(t.next_key(), Some(Next::Char('e')));
    }

    #[test]
    fn fails_under_a_minimum_after_the_grace_period() {
        let start = Instant::now();
        let at = |ms| start + Duration::from_millis(ms);
        let mut t = test(&["hello"], Limit::Time(30));
        t.min_wpm = 50;
        t.type_char('h', start);
        assert!(!t.tick(at(2999)), "no check in the first seconds");
        assert!(t.tick(at(3000)));
        assert!(t.finished());
        let s = t.stats(at(9000));
        assert!(
            matches!(s.failure, Some(Failure::Wpm { min: 50, .. })),
            "{:?}",
            s.failure
        );
        assert_eq!(s.duration, 3.0);
        assert!(s.failure.as_ref().unwrap().message().contains("50 wpm minimum"));
        assert!(!t.tick(at(4000)), "already finished");

        let mut t = test(&["hello"], Limit::Time(30));
        t.min_acc = 90;
        t.type_char('x', start);
        assert!(t.tick(at(3000)));
        assert!(matches!(
            t.stats(at(3000)).failure,
            Some(Failure::Accuracy { min: 90, .. })
        ));

        // Zen and text sessions have no target end: minimums don't fail them.
        for limit in [Limit::Zen, Limit::Text] {
            let mut t = if limit == Limit::Zen {
                Test::zen()
            } else {
                test(&["hello", "world"], Limit::Text)
            };
            t.min_wpm = 50;
            t.min_acc = 100;
            t.type_char('x', start);
            assert!(!t.tick(at(5000)), "{limit:?}");
            t.finish(at(5000));
            assert!(t.finished(), "{limit:?}");
            assert!(t.stats(at(5000)).failure.is_none(), "{limit:?}");
        }
    }

    #[test]
    fn checks_minimums_at_the_end_too() {
        let start = Instant::now();
        let at = |ms| start + Duration::from_millis(ms);
        // A quick words test fails at the end, before the grace period would check.
        let mut t = test(&["ab"], Limit::Words(1));
        t.min_wpm = 10_000;
        t.type_char('a', start);
        assert!(!t.finished());
        t.type_char('b', at(100));
        assert!(t.finished());
        let s = t.stats(at(100));
        assert!(matches!(s.failure, Some(Failure::Wpm { min: 10_000, .. })));
        // Accuracy at the end: a mistake fixed with backspace still counts.
        let mut t = test(&["ab"], Limit::Words(1));
        t.min_acc = 100;
        t.type_char('x', start);
        t.backspace();
        t.type_char('a', at(10));
        t.type_char('b', at(20));
        assert!(t.finished());
        assert!(matches!(
            t.stats(at(20)).failure,
            Some(Failure::Accuracy { min: 100, .. })
        ));
        // Meeting the minimums passes.
        let mut t = test(&["ab"], Limit::Words(1));
        t.min_wpm = 10;
        t.min_acc = 100;
        t.type_char('a', start);
        t.type_char('b', at(100));
        assert!(t.finished());
        assert!(t.stats(at(100)).failure.is_none());
    }

    #[test]
    fn pace_parse() {
        assert_eq!(Pace::parse("off"), Some(Pace::Off));
        assert_eq!(Pace::parse("pb"), Some(Pace::Pb));
        assert_eq!(Pace::parse("80"), Some(Pace::Wpm(80)));
        assert_eq!(Pace::parse("0"), None);
        assert_eq!(Pace::parse("fast"), None);
        assert_eq!(Pace::Wpm(80).name(), "80");
    }

    #[test]
    fn perfect_words_test() {
        let mut t = test(&["hello", "world"], Limit::Words(2));
        let start = Instant::now();
        // 11 keystrokes, 100ms apart: last one at 1.0s.
        type_str(&mut t, "hello world", start, 100);
        assert!(t.finished());
        let s = t.stats(start + Duration::from_secs(5));
        assert_eq!(s.duration, 1.0);
        assert_eq!(s.correct_chars, 11);
        assert_eq!(s.accuracy, 100.0);
        assert!((s.wpm - 132.0).abs() < 1e-9);
    }

    #[test]
    fn errors_and_backspace() {
        let mut t = test(&["ab", "cd"], Limit::Words(2));
        let start = Instant::now();
        type_str(&mut t, "ax ", start, 10);
        assert_eq!(t.typed, vec!["ax", ""]);
        // Back into the wrong word, fix it.
        t.backspace();
        t.backspace();
        assert_eq!(t.typed, vec!["a"]);
        type_str(&mut t, "b cd", start + Duration::from_millis(100), 10);
        assert!(t.finished());
        let s = t.stats(start);
        assert_eq!(s.incorrect_chars, 0);
        assert!(s.accuracy < 100.0);
    }

    #[test]
    fn cannot_go_back_into_correct_word() {
        let mut t = test(&["ab", "cd"], Limit::Words(2));
        type_str(&mut t, "ab ", Instant::now(), 10);
        t.backspace();
        assert_eq!(t.typed, vec!["ab", ""]);
    }

    #[test]
    fn delete_word() {
        let mut t = test(&["ab", "cd", "ef"], Limit::Words(3));
        type_str(&mut t, "ab cx", Instant::now(), 10);
        t.delete_word();
        assert_eq!(t.typed, vec!["ab", ""]);
        // The previous word is correct: stay on the empty word.
        t.delete_word();
        assert_eq!(t.typed, vec!["ab", ""]);
        type_str(&mut t, "cx ", Instant::now(), 10);
        // Empty word after a wrong one: go back and clear it.
        t.delete_word();
        assert_eq!(t.typed, vec!["ab", ""]);
    }

    #[test]
    fn next_key_follows_input() {
        let mut t = test(&["ab", "c"], Limit::Words(2));
        let now = Instant::now();
        assert_eq!(t.next_key(), Some(Next::Char('a')));
        t.type_char('a', now);
        t.type_char('b', now);
        assert_eq!(t.next_key(), Some(Next::Char(' ')));
        t.type_char('x', now);
        assert_eq!(t.next_key(), Some(Next::Backspace));
        t.backspace();
        t.type_char(' ', now);
        assert_eq!(t.next_key(), Some(Next::Char('c')));
        t.type_char('c', now);
        assert_eq!(t.next_key(), None);
    }

    #[test]
    fn time_limit_ends_test() {
        let mut t = test(&["a", "b", "c"], Limit::Time(15));
        let start = Instant::now();
        t.type_char('a', start);
        assert!(!t.tick(start + Duration::from_secs(14)));
        assert!(t.tick(start + Duration::from_secs(16)));
        assert_eq!(t.elapsed(start + Duration::from_secs(99)), 15.0);
        assert_eq!(t.stats(start).samples.len(), 15);
    }

    #[test]
    fn zen_types_freely_and_ends_on_finish() {
        let mut t = Test::zen();
        let start = Instant::now();
        t.finish(start);
        assert!(!t.finished(), "nothing typed yet");
        // Leading and double spaces are ignored, like in other modes.
        type_str(&mut t, " helo  wor", start, 100);
        assert_eq!(t.next_key(), None);
        for _ in 0..4 {
            t.backspace();
        }
        assert_eq!(t.typed, vec!["helo"], "back over the space into a word");
        t.backspace();
        type_str(&mut t, "lo world", start + Duration::from_millis(1000), 100);
        t.delete_word();
        assert_eq!(
            (t.typed.clone(), t.words.clone()),
            (
                vec!["hello".into(), String::new()],
                vec!["hello".into(), String::new()]
            )
        );
        t.delete_word();
        assert_eq!(t.typed, vec![""]);
        type_str(&mut t, "hi you", start + Duration::from_millis(2000), 100);
        assert!(!t.tick(start + Duration::from_secs(3600)), "no time limit");
        t.finish(start + Duration::from_millis(2500));
        assert!(t.finished());
        t.type_char('x', start + Duration::from_secs(3));
        assert_eq!(t.typed, vec!["hi", "you"]);
        let s = t.stats(start);
        assert_eq!((s.correct_chars, s.incorrect_chars, s.accuracy), (6, 0, 100.0));
        assert_eq!(s.duration, 2.5);
    }

    #[test]
    fn text_ends_at_the_end_or_on_finish() {
        let start = Instant::now();
        let mut t = test(&["a", "b"], Limit::Text);
        type_str(&mut t, "a b", start, 100);
        assert!(t.finished());
        let mut t = test(&["a", "b"], Limit::Text);
        type_str(&mut t, "a ", start, 100);
        t.finish(start + Duration::from_secs(1));
        assert!(t.finished());
        assert_eq!(t.stats(start).correct_chars, 2);
        // Words mode doesn't end by hand.
        let mut t = test(&["a", "b"], Limit::Words(2));
        type_str(&mut t, "a ", start, 100);
        t.finish(start + Duration::from_secs(1));
        assert!(!t.finished());
    }

    #[test]
    fn chars_split_correct_incorrect_extra_missed() {
        let start = Instant::now();
        // Word 0 "abcd" typed "abx": a, b correct, x incorrect, d missed; word 1 "ef" exact.
        let mut t = test(&["abcd", "ef"], Limit::Words(2));
        type_str(&mut t, "abx ef", start, 10);
        assert!(t.finished());
        let s = t.stats(start + Duration::from_secs(1));
        assert_eq!(
            (s.correct_chars, s.incorrect_chars, s.extra_chars, s.missed_chars),
            (4, 1, 0, 1)
        );

        // Extra characters past the end of a word.
        let mut t = test(&["ab", "cd"], Limit::Words(2));
        type_str(&mut t, "abc cd", start, 10);
        assert!(t.finished());
        let s = t.stats(start + Duration::from_secs(1));
        assert_eq!(
            (s.correct_chars, s.incorrect_chars, s.extra_chars, s.missed_chars),
            (4, 0, 1, 0)
        );

        // A perfect run counts its finished word's space as a correct character.
        let mut t = test(&["ab", "cd"], Limit::Words(2));
        type_str(&mut t, "ab cd", start, 10);
        assert!(t.finished());
        let s = t.stats(start + Duration::from_secs(1));
        assert_eq!(
            (s.correct_chars, s.incorrect_chars, s.extra_chars, s.missed_chars),
            (5, 0, 0, 0)
        );
    }

    #[test]
    fn most_missed_words_count_wrong_keys_and_skipped_letters() {
        let start = Instant::now();
        // "on " on "once": wrong space + missed "ce" = 3; "twq " on "two": q + wrong space = 2.
        let mut t = test(&["once", "two"], Limit::Words(2));
        type_str(&mut t, "on twq ", start, 10);
        assert!(t.finished());
        let s = t.stats(start + Duration::from_secs(1));
        assert_eq!(s.most_missed, vec![("once".into(), 3), ("two".into(), 2)]);

        // Fixed mistakes still count for the word.
        let mut t = test(&["ab"], Limit::Words(1));
        type_str(&mut t, "x", start, 10);
        t.backspace();
        type_str(&mut t, "ab", start + Duration::from_millis(100), 10);
        assert!(t.finished());
        let s = t.stats(start + Duration::from_secs(1));
        assert_eq!(s.most_missed, vec![("ab".into(), 1)]);
    }

    #[test]
    fn consistency_bounds() {
        assert_eq!(consistency(&[50.0, 50.0, 50.0]), 100.0);
        assert_eq!(consistency(&[]), 0.0);
        assert!(consistency(&[10.0, 90.0]) < 50.0);
    }
}
