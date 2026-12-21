//! Text mode: a plain text file typed from the start, its typography brought down to what a
//! keyboard types easily.

use std::path::Path;

use crate::epub::{CHAPTER, TITLE_END};

#[derive(Clone, Debug, PartialEq)]
pub struct Chapter {
    pub title: String,
    /// Index of its first word.
    pub start: usize,
}

/// A text to type, as words in reading order.
#[derive(Clone, Debug, PartialEq)]
pub struct Source {
    /// Shown in the top bar and saved as the record's language: the file name without extension.
    pub name: String,
    pub words: Vec<String>,
    /// Index of each paragraph's first word, in order (0 first).
    pub paragraphs: Vec<usize>,
    /// Chapters in order, the first starting at 0; one for a text without chapters.
    pub chapters: Vec<Chapter>,
    /// Hash of the words, the key for the saved reading position.
    pub key: String,
}

impl Source {
    /// A text in one paragraph.
    #[cfg(test)]
    pub fn new(name: String, words: Vec<String>) -> Self {
        Source::from_paragraphs(name, vec![words])
    }

    #[cfg(test)]
    pub fn from_paragraphs(name: String, paragraphs: Vec<Vec<String>>) -> Self {
        Source::from_chapters(name, vec![(String::new(), paragraphs)])
    }

    /// Chapters as (title, paragraphs); empty chapters are dropped. An empty title becomes the
    /// first paragraph when it is short (it's nearly always a heading), else the first words.
    pub fn from_chapters(name: String, chapters: Vec<(String, Vec<Vec<String>>)>) -> Self {
        let mut starts = Vec::new();
        let mut words = Vec::new();
        let mut marks = Vec::new();
        for (title, paragraphs) in chapters {
            let start = words.len();
            let first_len = paragraphs.iter().find(|p| !p.is_empty()).map_or(0, Vec::len);
            for p in paragraphs.into_iter().filter(|p| !p.is_empty()) {
                starts.push(words.len());
                words.extend(p);
            }
            if words.len() == start {
                continue;
            }
            let title = match title.split_whitespace().collect::<Vec<_>>().join(" ") {
                t if t.is_empty() && first_len <= 10 => words[start..start + first_len].join(" "),
                t if t.is_empty() => {
                    let first: Vec<&str> = words[start..].iter().take(6).map(String::as_str).collect();
                    format!("{}…", first.join(" "))
                }
                t => t,
            };
            marks.push(Chapter { title, start });
        }
        let key = key(&words);
        let words = words.iter().map(|w| typable(w)).collect();
        Source {
            name,
            words,
            paragraphs: starts,
            chapters: marks,
            key,
        }
    }

    /// Index of the chapter holding word `word`.
    pub fn chapter_at(&self, word: usize) -> usize {
        self.chapters
            .partition_point(|c| c.start <= word)
            .saturating_sub(1)
    }

    /// Words in chapter `i`.
    pub fn chapter_words(&self, i: usize) -> std::ops::Range<usize> {
        let end = self.chapters.get(i + 1).map_or(self.words.len(), |c| c.start);
        self.chapters.get(i).map_or(0, |c| c.start)..end
    }
}

/// FNV-1a over the words, stable across Rust versions and platforms (unlike `DefaultHasher`).
pub fn key(words: &[String]) -> String {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in words.iter().flat_map(|w| w.bytes().chain(*b" ")) {
        h = (h ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3);
    }
    format!("{h:016x}")
}

/// Reads and normalizes a text file, or an EPUB (`.epub`, named after its title).
pub fn load(path: &Path) -> Result<Source, String> {
    let stem = path
        .file_stem()
        .map_or_else(|| "text".into(), |s| s.to_string_lossy().into_owned());
    let is_epub = path.extension().is_some_and(|e| e.eq_ignore_ascii_case("epub"));
    let (name, text) = if is_epub {
        let book = crate::epub::load(path)?;
        (book.title.unwrap_or(stem), book.text)
    } else {
        let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
        (stem, text)
    };
    let text = normalize(&text);
    let chapters = strip_gutenberg(&text)
        .split(CHAPTER)
        .enumerate()
        .map(|(i, part)| {
            // Before the first mark there is no heading.
            let title = match part.split_once(TITLE_END) {
                Some((title, _)) if i > 0 => title,
                _ => "",
            };
            (title.to_string(), paragraphs(&part.replace(TITLE_END, "")))
        })
        .collect();
    let source = Source::from_chapters(name, chapters);
    if source.words.is_empty() {
        return Err(format!("{}: no text to type", path.display()));
    }
    Ok(source)
}

/// The book between Project Gutenberg's `*** START OF ...` and `*** END OF ...` lines, without
/// the license around it; the whole text when there are no such lines.
pub fn strip_gutenberg(text: &str) -> &str {
    let marker = |text: &str, prefix: &str| {
        let mut at = 0;
        text.split_inclusive('\n').find_map(|line| {
            let start = at;
            at += line.len();
            let t = line.trim_start();
            (t.starts_with(prefix) && t.to_ascii_uppercase().contains("GUTENBERG")).then_some((start, at))
        })
    };
    let text = marker(text, "*** START OF").map_or(text, |(_, end)| &text[end..]);
    marker(text, "*** END OF").map_or(text, |(start, _)| &text[..start])
}

/// Typographic characters replaced by what a keyboard types: straight quotes, `...`, `-`,
/// plain spaces, typographic ligatures split. Accents stay; `œ` is split later by `typable`.
// shortcut: always on; add an option to keep typographic characters when someone asks.
pub fn normalize(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '‘' | '’' | '‚' | '‛' | '′' => out.push('\''),
            '“' | '”' | '„' | '‟' | '″' | '«' | '»' => out.push('"'),
            '…' => out.push_str("..."),
            '‐' | '‑' | '‒' | '–' | '—' | '―' | '−' => out.push('-'),
            'ﬀ' => out.push_str("ff"),
            'ﬁ' => out.push_str("fi"),
            'ﬂ' => out.push_str("fl"),
            'ﬃ' => out.push_str("ffi"),
            'ﬄ' => out.push_str("ffl"),
            'ﬅ' | 'ﬆ' => out.push_str("st"),
            // Soft hyphen, zero-width characters, byte order mark.
            '\u{ad}' | '\u{200b}' | '\u{200c}' | '\u{200d}' | '\u{2060}' | '\u{feff}' => {}
            '\r' => {}
            '\n' => out.push('\n'),
            c if c.is_whitespace() => out.push(' '),
            c => out.push(c),
        }
    }
    out
}

/// A word as a keyboard types it, after `normalize`: `œ` and `æ` as two letters (hardly any
/// keyboard has them and nearly nobody types them), the rarer quote marks `ʼ ‹ ›` straight.
/// A capital is `Oe` before a lowercase letter (`Œuvre`), `OE` otherwise (`ŒUVRE`).
/// Applied after `key`, so reading positions saved before it still match.
// shortcut: always on, word lists included; bépo users can type `œ`, make it optional if asked.
pub fn typable(word: &str) -> String {
    if !word.contains(['œ', 'Œ', 'æ', 'Æ', 'ʼ', '‹', '›']) {
        return word.to_string();
    }
    let mut out = String::with_capacity(word.len() + 4);
    let mut chars = word.chars().peekable();
    while let Some(c) = chars.next() {
        let lower_next = chars.peek().is_some_and(|n| n.is_lowercase());
        match c {
            'œ' => out.push_str("oe"),
            'æ' => out.push_str("ae"),
            'Œ' => out.push_str(if lower_next { "Oe" } else { "OE" }),
            'Æ' => out.push_str(if lower_next { "Ae" } else { "AE" }),
            'ʼ' => out.push('\''),
            '‹' | '›' => out.push('"'),
            c => out.push(c),
        }
    }
    out
}

/// Paragraphs (separated by blank lines) as words; line breaks inside a paragraph are spaces,
/// like hard-wrapped text files. A quote mark left alone by French spacing (`« mot »`) is glued
/// to its word.
pub fn paragraphs(text: &str) -> Vec<Vec<String>> {
    let mut out: Vec<Vec<String>> = Vec::new();
    let mut current: Vec<String> = Vec::new();
    for line in text.lines() {
        if line.trim().is_empty() {
            if !current.is_empty() {
                out.push(std::mem::take(&mut current));
            }
            continue;
        }
        current.extend(line.split_whitespace().map(str::to_string));
    }
    if !current.is_empty() {
        out.push(current);
    }
    for words in &mut out {
        *words = glue_quotes(std::mem::take(words));
    }
    out
}

/// `"` alone becomes part of the next word when it opens a quote, of the previous one when it
/// closes it.
fn glue_quotes(words: Vec<String>) -> Vec<String> {
    let mut out: Vec<String> = Vec::with_capacity(words.len());
    let mut open = false;
    let mut pending = String::new();
    for w in words {
        // A closing mark can carry the punctuation after it: `» .` is typed `".`.
        let closing = open && w.starts_with('"') && w[1..].chars().all(|c| c.is_ascii_punctuation());
        if let (true, Some(prev)) = (closing, out.last_mut()) {
            prev.push_str(&w);
            open = false;
            continue;
        }
        if w == "\"" {
            pending.push('"');
            open = true;
            continue;
        }
        open ^= w.matches('"').count() % 2 == 1;
        out.push(std::mem::take(&mut pending) + &w);
    }
    if !pending.is_empty() {
        out.push(pending);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn typography_becomes_plain() {
        assert_eq!(
            normalize("L’été… “quoted” — a\u{a0}b\u{202f}! ﬁne\u{ad}ly\r\n"),
            "L'été... \"quoted\" - a b ! finely\n"
        );
        assert_eq!(normalize("œuvre Ça"), "œuvre Ça");
    }

    #[test]
    fn ligatures_and_rare_quotes_become_typable() {
        assert_eq!(typable("cœur"), "coeur");
        assert_eq!(typable("Œuvre"), "Oeuvre");
        assert_eq!(typable("ŒUVRE"), "OEUVRE");
        assert_eq!(typable("Lætitia"), "Laetitia");
        assert_eq!(typable("‹ilʼs›"), "\"il's\"");
        assert_eq!(typable("Ça"), "Ça");
        // The key is the one of the text as it was, so saved positions still match.
        let s = Source::new("x".into(), vec!["sœur".into()]);
        assert_eq!(s.words, ["soeur"]);
        assert_eq!(s.key, key(&["sœur".to_string()]));
    }

    #[test]
    fn paragraphs_split_on_blank_lines() {
        let text = "One two\nthree.\n\n  \nFour\n\n";
        assert_eq!(paragraphs(text), vec![vec!["One", "two", "three."], vec!["Four"]]);
        assert!(paragraphs("\n \n").is_empty());
    }

    #[test]
    fn french_quotes_glue_to_words() {
        let words = &paragraphs(&normalize("Il dit : « Bonjour à tous » puis « non ».\n"))[0];
        assert_eq!(
            words,
            &["Il", "dit", ":", "\"Bonjour", "à", "tous\"", "puis", "\"non\"."]
        );
        // Already glued quotes are left as they are.
        assert_eq!(paragraphs("\"a b\" c")[0], ["\"a", "b\"", "c"]);
    }

    #[test]
    fn gutenberg_license_is_skipped() {
        let text = "The Project Gutenberg eBook of X\nlicense\n*** START OF THE PROJECT GUTENBERG EBOOK X ***\n\nChapter 1\n\nText.\n\n*** END OF THE PROJECT GUTENBERG EBOOK X ***\nmore license\n";
        assert_eq!(strip_gutenberg(text), "\nChapter 1\n\nText.\n\n");
        // Other `***` lines (scene breaks) are not markers.
        assert_eq!(
            strip_gutenberg("a\n*** START OF act two\nb"),
            "a\n*** START OF act two\nb"
        );
    }

    #[test]
    fn chapters() {
        let p = |s: &str| paragraphs(s);
        let s = Source::from_chapters(
            "x".into(),
            vec![
                (
                    String::new(),
                    p("Title page of the book here and more words, twelve in all"),
                ),
                ("  Chapter\n One ".into(), p("Chapter One\n\nIt began.")),
                ("Empty".into(), vec![]),
                ("Two".into(), p("Two\n\nEnd.")),
            ],
        );
        let titles: Vec<&str> = s.chapters.iter().map(|c| c.title.as_str()).collect();
        assert_eq!(titles, ["Title page of the book here…", "Chapter One", "Two"]);
        assert_eq!(
            s.chapters.iter().map(|c| c.start).collect::<Vec<_>>(),
            [0, 12, 16]
        );
        assert_eq!(
            (
                s.chapter_at(0),
                s.chapter_at(12),
                s.chapter_at(15),
                s.chapter_at(99)
            ),
            (0, 1, 1, 2)
        );
        assert_eq!((s.chapter_words(1), s.chapter_words(2)), (12..16, 16..18));
        // Untitled, but a short first paragraph: that's the heading.
        let s = Source::from_chapters(
            "x".into(),
            vec![(String::new(), p("1 - VOUS AVEZ DIT BONHEUR ?\n\nLe texte."))],
        );
        assert_eq!(s.chapters[0].title, "1 - VOUS AVEZ DIT BONHEUR ?");
    }

    #[test]
    fn paragraph_starts() {
        let s = Source::from_paragraphs(
            "x".into(),
            vec![vec!["a".into(), "b".into()], vec![], vec!["c".into()]],
        );
        assert_eq!((s.words.len(), s.paragraphs.clone()), (3, vec![0, 2]));
        assert_eq!(
            s.key,
            Source::new("y".into(), s.words.clone()).key,
            "key ignores paragraphs"
        );
    }

    #[test]
    fn load_reads_and_names() {
        let dir = std::env::temp_dir().join(format!("claptap-text-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("my book.txt");
        std::fs::write(&path, "Hello\n\nworld…").unwrap();
        let empty = dir.join("empty.txt");
        std::fs::write(&empty, " \n").unwrap();
        let source = load(&path).unwrap();
        assert_eq!(
            (source.name.as_str(), source.words.clone()),
            ("my book", vec!["Hello".into(), "world...".into()])
        );
        assert!(load(&empty).unwrap_err().contains("no text"));
        // Same words, same key, whatever the file; other words, other key.
        std::fs::write(dir.join("moved.txt"), "Hello\nworld…\n").unwrap();
        assert_eq!(load(&dir.join("moved.txt")).unwrap().key, source.key);
        assert_ne!(Source::new("x".into(), vec!["Hello".into()]).key, source.key);
        assert_eq!(key(&[]), "cbf29ce484222325");
        assert!(load(&dir.join("missing.txt")).is_err());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
