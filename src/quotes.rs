//! Quote mode: real sentences from public-domain books, picked at random by length.
//!
//! `quotes/<lang>.txt` holds one quote per paragraph, its last line being the source
//! (`-- Author, Title (year) [gutenberg <id>]`); `scripts/check_quotes.py` checks every quote
//! against its Gutenberg text.

use rand::seq::IndexedRandom;

use crate::text;

const BUILT_IN: &[(&str, &str)] = &[
    ("english", include_str!("../quotes/english.txt")),
    ("french", include_str!("../quotes/french.txt")),
    ("german", include_str!("../quotes/german.txt")),
    ("italian", include_str!("../quotes/italian.txt")),
    ("portuguese", include_str!("../quotes/portuguese.txt")),
    ("spanish", include_str!("../quotes/spanish.txt")),
];

/// Most characters in a short quote, then in a medium one; longer ones are long.
const SHORT: usize = 100;
const MEDIUM: usize = 250;

/// The author, work and optional year parsed from a quote's `-- Author, Work (year)` line.
#[derive(Clone, Debug, PartialEq)]
pub struct Credit {
    /// The part before the first comma, when the source has one.
    pub author: Option<String>,
    pub work: String,
    /// A four-digit year in parentheses at the end, if the source has one.
    pub year: Option<String>,
}

impl Credit {
    /// The work with its year, when the source gave one.
    pub fn work_with_year(&self) -> String {
        match &self.year {
            Some(year) => format!("{} ({year})", self.work),
            None => self.work.clone(),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Quote {
    pub words: Vec<String>,
    /// Author and title, as shown on the results screen.
    pub source: String,
    /// `source` split into author, work and year.
    pub credit: Credit,
    /// Hash of the words, the quote's id in history (stays when the file is reordered).
    pub key: String,
}

/// Splits `Author, Work (year)` into its parts; a source without a comma has no author.
pub fn parse_credit(source: &str) -> Credit {
    let source = source.trim();
    let (rest, year) = match source.strip_suffix(')').and_then(|s| s.rsplit_once('(')) {
        Some((head, inside)) if inside.chars().count() == 4 && inside.chars().all(|c| c.is_ascii_digit()) => {
            (head.trim_end(), Some(inside.to_string()))
        }
        _ => (source, None),
    };
    let (author, work) = match rest.split_once(',') {
        Some((author, work)) => {
            let author = author.trim();
            (
                Some(author.to_string()).filter(|s| !s.is_empty()),
                work.trim().to_string(),
            )
        }
        None => (None, rest.trim().to_string()),
    };
    Credit { author, work, year }
}

impl Quote {
    fn chars(&self) -> usize {
        self.words.iter().map(|w| w.chars().count() + 1).sum::<usize>() - 1
    }

    /// The length filter it falls in (never `All`).
    pub fn length(&self) -> Length {
        [Length::Short, Length::Medium]
            .into_iter()
            .find(|l| l.fits(self))
            .unwrap_or(Length::Long)
    }

    /// Its first words, cut to about `max` characters with `…` when there is more.
    pub fn preview(&self, max: usize) -> String {
        let text = self.words.join(" ");
        if text.chars().count() <= max {
            return text;
        }
        // One more character, so a word ending right at `max` is kept.
        let cut: String = text.chars().take(max + 1).collect();
        let cut = cut.rsplit_once(' ').map_or(cut.as_str(), |(head, _)| head);
        format!("{}…", cut.trim_end_matches([',', ';', ':']))
    }
}

/// Length filter, stored as the record's `mode_value` (its index in `ALL`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Length {
    All,
    Short,
    Medium,
    Long,
}

impl Length {
    pub const ALL: [Length; 4] = [Length::All, Length::Short, Length::Medium, Length::Long];

    pub fn name(self) -> &'static str {
        match self {
            Length::All => "all",
            Length::Short => "short",
            Length::Medium => "medium",
            Length::Long => "long",
        }
    }

    /// From its index in `ALL`; anything else is `All`.
    pub fn from_value(n: u64) -> Length {
        Length::ALL.get(n as usize).copied().unwrap_or(Length::All)
    }

    pub fn fits(self, quote: &Quote) -> bool {
        let n = quote.chars();
        match self {
            Length::All => true,
            Length::Short => n <= SHORT,
            Length::Medium => n > SHORT && n <= MEDIUM,
            Length::Long => n > MEDIUM,
        }
    }
}

/// Languages with built-in quotes.
pub fn languages() -> impl Iterator<Item = &'static str> {
    BUILT_IN.iter().map(|(name, _)| *name)
}

/// The quote language for a word list: `french_1k` → `french`; english when there are none.
pub fn language(list: &str) -> &'static str {
    let base = list
        .strip_suffix("_1k")
        .or(list.strip_suffix("_10k"))
        .unwrap_or(list);
    languages().find(|l| *l == base).unwrap_or("english")
}

/// The built-in quotes of `lang` (see `language`).
pub fn load(lang: &str) -> Vec<Quote> {
    BUILT_IN
        .iter()
        .find(|(name, _)| *name == lang)
        .map_or_else(Vec::new, |(_, text)| parse(text))
}

/// Quotes of a file: paragraphs whose last line starts with `-- `; `#` lines are comments.
/// Lines of a quote (verse) are joined with spaces, typography normalized like text mode.
pub fn parse(file: &str) -> Vec<Quote> {
    entries(file)
        .into_iter()
        .filter_map(|lines| {
            let (last, body) = lines.split_last()?;
            let source = last.strip_prefix("-- ")?;
            let source = source.split(" [").next().unwrap_or(source).trim().to_string();
            let words = text::paragraphs(&text::normalize(&body.join("\n"))).concat();
            (!words.is_empty()).then(|| Quote {
                key: text::key(&words),
                words,
                credit: parse_credit(&source),
                source,
            })
        })
        .collect()
}

/// Paragraphs as their trimmed lines, comments left out. Line by line, so CRLF files (a Windows
/// checkout) split the same.
fn entries(file: &str) -> Vec<Vec<&str>> {
    let mut out = vec![Vec::new()];
    for line in file.lines().map(str::trim) {
        match out.last_mut() {
            Some(current) if line.is_empty() && !current.is_empty() => out.push(Vec::new()),
            Some(current) if !line.is_empty() && !line.starts_with('#') => current.push(line),
            _ => {}
        }
    }
    out.retain(|e| !e.is_empty());
    out
}

/// Indexes of the quotes whose text or source holds every word of `query`, in file order.
/// Case and accents don't matter: `goethe faust`, `naufragar`, `cancao` all find theirs.
pub fn search(quotes: &[Quote], query: &str) -> Vec<usize> {
    let terms: Vec<String> = query.split_whitespace().map(fold).collect();
    quotes
        .iter()
        .enumerate()
        .filter(|(_, q)| {
            let hay = fold(&format!("{} {}", q.words.join(" "), q.source));
            terms.iter().all(|t| hay.contains(t.as_str()))
        })
        .map(|(i, _)| i)
        .collect()
}

/// Lowercase without the accents of the built-in languages (`Übermenschen` → `ubermenschen`).
fn fold(text: &str) -> String {
    text.to_lowercase()
        .chars()
        .map(|c| match c {
            '’' => '\'',
            c => crate::typing::base_letter(c),
        })
        .collect()
}

/// A random quote of that length, other than the one with key `avoid` when there is a choice.
pub fn pick<'a>(quotes: &'a [Quote], length: Length, avoid: Option<&str>) -> Option<&'a Quote> {
    let fits: Vec<&Quote> = quotes.iter().filter(|q| length.fits(q)).collect();
    let others: Vec<&Quote> = fits
        .iter()
        .copied()
        .filter(|q| Some(q.key.as_str()) != avoid)
        .collect();
    let from = if others.is_empty() { fits } else { others };
    crate::with_rng(|rng| from.choose(rng).copied())
}

#[cfg(test)]
mod tests {
    use super::*;

    const FILE: &str = "# comment\n\nTo be, or not to be,\nthat is the question:\n-- Shakespeare, Hamlet [gutenberg 1524]\n\n« Tous pour un, un pour tous. »\n-- Dumas, Les Trois Mousquetaires\n\nno source line\n";

    #[test]
    fn parses_quotes_and_sources() {
        let q = parse(FILE);
        assert_eq!(q.len(), 2, "comment and entry without a source are skipped");
        assert_eq!(q[0].words.join(" "), "To be, or not to be, that is the question:");
        assert_eq!(q[0].source, "Shakespeare, Hamlet");
        assert_eq!(q[0].credit.author.as_deref(), Some("Shakespeare"));
        assert_eq!(q[0].credit.work, "Hamlet");
        assert_eq!(q[0].credit.year, None);
        assert_eq!(q[1].words.join(" "), "\"Tous pour un, un pour tous.\"");
        assert_eq!(q[1].source, "Dumas, Les Trois Mousquetaires");
        assert_eq!(q[1].credit.author.as_deref(), Some("Dumas"));
        assert_eq!(q[1].credit.work, "Les Trois Mousquetaires");
        assert_ne!(q[0].key, q[1].key);
        assert_eq!(parse(&FILE.replace('\n', "\r\n")), q, "CRLF (Windows checkout)");
    }

    #[test]
    fn parses_credit_author_work_and_year() {
        let c = parse_credit("Jane Austen, Pride and Prejudice (1813)");
        assert_eq!(c.author.as_deref(), Some("Jane Austen"));
        assert_eq!(c.work, "Pride and Prejudice");
        assert_eq!(c.year.as_deref(), Some("1813"));
        assert_eq!(c.work_with_year(), "Pride and Prejudice (1813)");
        let c = parse_credit("Dante Alighieri, Divina Commedia, Inferno I (1321)");
        assert_eq!(c.author.as_deref(), Some("Dante Alighieri"));
        assert_eq!(c.work, "Divina Commedia, Inferno I");
        assert_eq!(c.year.as_deref(), Some("1321"));
        let c = parse_credit("Fernando Pessoa (Álvaro de Campos), Opiário (1915)");
        assert_eq!(c.author.as_deref(), Some("Fernando Pessoa (Álvaro de Campos)"));
        assert_eq!(c.work, "Opiário");
        assert_eq!(c.year.as_deref(), Some("1915"));
        let c = parse_credit("The Declaration of Independence (1776)");
        assert_eq!(c.author, None);
        assert_eq!(c.work, "The Declaration of Independence");
        assert_eq!(c.year.as_deref(), Some("1776"));
        let c = parse_credit("Shakespeare, Hamlet");
        assert_eq!(c.author.as_deref(), Some("Shakespeare"));
        assert_eq!(c.work, "Hamlet");
        assert_eq!(c.year, None);
        assert_eq!(c.work_with_year(), "Hamlet");
    }

    #[test]
    fn built_in_quotes_parse_cleanly() {
        for lang in languages() {
            let file = BUILT_IN.iter().find(|(n, _)| *n == lang).unwrap().1;
            let quotes = load(lang);
            assert_eq!(
                quotes.len(),
                entries(file).len(),
                "{lang}: an entry has no source line"
            );
            for l in [Length::Short, Length::Medium, Length::Long] {
                assert!(quotes.iter().any(|q| l.fits(q)), "{lang}: no {} quote", l.name());
            }
            for q in &quotes {
                assert!(!q.source.contains('['), "{lang}: {}", q.source);
                assert!(q.words.iter().all(|w| !w.contains(char::is_whitespace)));
            }
        }
    }

    #[test]
    fn length_buckets() {
        let quote = |n: usize| Quote {
            words: vec!["x".repeat(n)],
            source: String::new(),
            credit: Credit {
                author: None,
                work: String::new(),
                year: None,
            },
            key: String::new(),
        };
        assert!(Length::Short.fits(&quote(100)));
        assert!(Length::Medium.fits(&quote(101)));
        assert!(Length::Medium.fits(&quote(250)));
        assert!(Length::Long.fits(&quote(251)));
        assert!(Length::ALL.iter().all(|l| Length::from_value(*l as u64) == *l));
        assert_eq!(Length::from_value(9), Length::All);
    }

    #[test]
    fn language_of_a_word_list() {
        assert_eq!(language("french_1k"), "french");
        assert_eq!(language("english_10k"), "english");
        assert_eq!(language("german_10k"), "german");
        assert_eq!(language("spanish"), "spanish");
        assert_eq!(language("my_list"), "english");
    }

    #[test]
    fn search_by_words_or_author_ignoring_case_and_accents() {
        let quotes = parse(
            "Être ou ne pas être.\n-- Shakespeare, Hamlet\n\nÜber allen Gipfeln ist Ruh.\n-- Goethe, Wandrers Nachtlied",
        );
        assert_eq!(search(&quotes, "etre"), [0]);
        assert_eq!(search(&quotes, "GOETHE"), [1]);
        assert_eq!(search(&quotes, "uber ruh"), [1], "every word must match");
        assert_eq!(search(&quotes, "hamlet ruh"), Vec::<usize>::new());
        assert_eq!(search(&quotes, "  "), [0, 1], "an empty query keeps them all");
    }

    #[test]
    fn length_and_preview() {
        let quotes = load("italian");
        let inferno = &quotes[0];
        assert_eq!(inferno.length(), Length::Medium);
        assert_eq!(inferno.preview(200), inferno.words.join(" "));
        assert_eq!(inferno.preview(30), "Nel mezzo del cammin di nostra…");
        assert_eq!(quotes[1].length(), Length::Long);
        assert!(load("english").iter().all(|q| q.length().fits(q)));
    }

    #[test]
    fn pick_avoids_the_last_quote() {
        let quotes = load("english");
        let short: Vec<&Quote> = quotes.iter().filter(|q| Length::Short.fits(q)).collect();
        let first = short[0].key.clone();
        for _ in 0..20 {
            let q = pick(&quotes, Length::Short, Some(&first)).unwrap();
            assert!(Length::Short.fits(q));
            assert_ne!(q.key, first);
        }
        let one = &quotes[..1];
        assert_eq!(
            pick(one, Length::All, Some(&one[0].key)),
            Some(&one[0]),
            "only choice"
        );
        assert_eq!(pick(&[], Length::All, None), None);
    }
}
