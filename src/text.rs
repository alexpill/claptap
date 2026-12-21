//! Text mode: a plain text file typed from the start, its typography brought down to what a
//! keyboard types easily.

use std::path::Path;

use crate::epub::{HEADING, TOC, TocEntry};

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
    /// Words of the file that aren't typed (titles, front matter), for reading positions saved
    /// when they were: see `Legacy`.
    pub legacy: Option<Legacy>,
    /// Titles shown in the text but not typed, by word index (sorted).
    pub asides: Vec<Aside>,
}

/// A title shown in the text before word `at`, read but not typed.
#[derive(Clone, Debug, PartialEq)]
pub struct Aside {
    pub at: usize,
    pub text: String,
    /// Part or chapter title (else a section or another heading).
    pub major: bool,
}

/// The text as typed before titles and front matter were left out: its key, and the indexes
/// (in all of the file's words, sorted) of the words now left out.
#[derive(Clone, Debug, PartialEq)]
pub struct Legacy {
    pub key: String,
    pub skipped: Vec<usize>,
}

impl Legacy {
    /// A position saved under `key` as a position in the words typed now.
    pub fn position(&self, old: usize) -> usize {
        old - self.skipped.partition_point(|&s| s < old)
    }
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
            legacy: None,
            asides: Vec::new(),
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
    let (name, text, toc) = if is_epub {
        let book = crate::epub::load(path)?;
        (book.title.unwrap_or(stem), book.text, book.toc)
    } else {
        let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
        (stem, text, Vec::new())
    };
    let text = normalize(&text);
    let source = structure(name, &blocks(strip_gutenberg(&text)), &toc);
    if source.words.is_empty() {
        return Err(format!("{}: no text to type", path.display()));
    }
    Ok(source)
}

/// A paragraph of the text: to type, a heading, or where a table of contents entry points.
#[derive(Clone, Debug, PartialEq)]
enum Block {
    Para(Vec<String>),
    Heading(Vec<String>),
    Toc(usize),
}

fn blocks(text: &str) -> Vec<Block> {
    raw_paragraphs(text)
        .into_iter()
        .filter_map(|mut words| {
            if let Some(i) = words[0].strip_prefix(TOC) {
                return i.parse().ok().map(Block::Toc);
            }
            match words[0].strip_prefix(HEADING) {
                Some(first) => {
                    words[0] = first.to_string();
                    words.retain(|w| !w.is_empty());
                    Some(Block::Heading(glue_quotes(words)))
                }
                None => Some(Block::Para(glue_quotes(words))),
            }
        })
        .collect()
}

/// What a table of contents entry is to the typed text.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Role {
    /// Not the book itself (cover, contents, notes...): left out, with its sub-entries.
    Matter,
    /// Holds chapters and little text of its own (`Part one`): its text opens its first chapter.
    Part,
    Chapter,
    /// Inside a chapter: typed as part of it.
    Section,
}

/// A part holds fewer words than this before its first sub-entry.
const PART_WORDS: usize = 30;
/// Text before the first table of contents entry shorter than this is a title page.
const FRONT_WORDS: usize = 300;

/// Words of entry titles that aren't the book (`Contents`, `Notes et bibliographie`).
const MATTER_WORDS: &[&str] = &[
    "cover",
    "couverture",
    "title",
    "titlepage",
    "titre",
    "contents",
    "toc",
    "matières",
    "matieres",
    "sommaire",
    "copyright",
    "notes",
    "note",
    "bibliographie",
    "bibliography",
    "index",
    "auteur",
    "author",
    "références",
    "references",
    "colophon",
];
/// Words that can join them (`Table des matières`, `Du même auteur`).
const MATTER_FILLERS: &[&str] = &[
    "page", "de", "des", "du", "la", "le", "les", "et", "table", "même", "of", "the", "and", "by", "also",
];

/// A table of contents title that isn't the book itself: front or back matter, or the title
/// page (the book's own title).
fn is_matter(title: &str, book: &str) -> bool {
    let lower = title.to_lowercase();
    let words: Vec<&str> = lower
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .collect();
    (!words.is_empty() && fold(title) == fold(book))
        || (words.iter().any(|w| MATTER_WORDS.contains(w))
            && words
                .iter()
                .all(|w| MATTER_WORDS.contains(w) || MATTER_FILLERS.contains(w)))
}

/// Lowercase letters and digits only, to compare titles written differently.
fn fold(s: &str) -> String {
    s.chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect()
}

/// Each table of contents entry's role, from its title, its sub-entries and its own words.
fn roles(toc: &[TocEntry], own_words: &[usize], book: &str) -> Vec<Role> {
    let mut roles: Vec<Option<Role>> = vec![None; toc.len()];
    for i in 0..toc.len() {
        if roles[i].is_some() {
            continue;
        }
        let children = toc.get(i + 1).is_some_and(|e| e.depth > toc[i].depth);
        let role = if is_matter(&toc[i].title, book) {
            Role::Matter
        } else if children && own_words[i] < PART_WORDS {
            Role::Part
        } else {
            Role::Chapter
        };
        roles[i] = Some(role);
        if role != Role::Part {
            let inner = if role == Role::Matter {
                Role::Matter
            } else {
                Role::Section
            };
            for j in i + 1..toc.len() {
                if toc[j].depth <= toc[i].depth {
                    break;
                }
                roles[j] = Some(inner);
            }
        }
    }
    roles.into_iter().map(|r| r.unwrap_or(Role::Chapter)).collect()
}

/// Chapters from the blocks: headings are never typed, nor what isn't the book (`Role`), nor
/// the paragraphs that repeat an entry's title (titles set as bold paragraphs).
fn structure(name: String, blocks: &[Block], toc: &[TocEntry]) -> Source {
    // Every word of the file in order (what was typed before), and each block's first index.
    let mut all: Vec<String> = Vec::new();
    let mut own_words = vec![0; toc.len()];
    let mut current: Option<usize> = None;
    let mut starts = Vec::with_capacity(blocks.len());
    for b in blocks {
        starts.push(all.len());
        match b {
            Block::Toc(i) => current = Some(*i).filter(|&i| i < toc.len()),
            Block::Para(w) => {
                if let Some(i) = current {
                    own_words[i] += w.len();
                }
                all.extend(w.iter().cloned());
            }
            Block::Heading(w) => all.extend(w.iter().cloned()),
        }
    }
    let roles = roles(toc, &own_words, &name);
    let has_chapters = roles.contains(&Role::Chapter);
    let front: usize = blocks
        .iter()
        .take_while(|b| !matches!(b, Block::Toc(_)))
        .map(|b| if let Block::Para(w) = b { w.len() } else { 0 })
        .sum();
    // The role of the text being read: before any entry, the front matter.
    let mut role = if has_chapters && front < FRONT_WORDS {
        Role::Matter
    } else {
        Role::Chapter
    };
    let mut title = String::new();
    let mut chapters: Vec<(String, Vec<Vec<String>>)> = vec![(String::new(), Vec::new())];
    // A part's own text (an epigraph), typed at the start of its first chapter.
    let mut pending: Vec<Vec<String>> = Vec::new();
    let mut skipped = Vec::new();
    // Words typed so far, where the next title goes.
    let mut typed = 0;
    let mut asides = Vec::new();
    // The current entry's folded title, to tell its own heading from another one.
    let mut entry = String::new();
    for (b, &start) in blocks.iter().zip(&starts) {
        match b {
            Block::Toc(i) if *i < toc.len() => {
                role = roles[*i];
                entry = fold(&toc[*i].title);
                title = entry.clone();
                if role != Role::Matter && !entry.is_empty() {
                    asides.push(Aside {
                        at: typed,
                        text: toc[*i].title.clone(),
                        major: role != Role::Section,
                    });
                }
                if role == Role::Chapter {
                    typed += pending.iter().map(Vec::len).sum::<usize>();
                    chapters.push((toc[*i].title.clone(), std::mem::take(&mut pending)));
                }
            }
            Block::Toc(_) => {}
            Block::Heading(w) => {
                skipped.extend(start..start + w.len());
                // Headings the table of contents doesn't name (`THE END`) are shown too.
                let f = fold(&w.join(" "));
                if role != Role::Matter && !f.is_empty() && !entry.contains(&f) {
                    asides.push(Aside {
                        at: typed + pending.iter().map(Vec::len).sum::<usize>(),
                        text: w.join(" "),
                        major: false,
                    });
                }
            }
            Block::Para(w) => {
                // A title set as a paragraph, maybe in several: each a piece of the entry's title.
                let f = fold(&w.join(" "));
                let repeats_title = !f.is_empty() && title.contains(&f);
                if repeats_title {
                    title = title.replacen(&f, "", 1);
                }
                if repeats_title || role == Role::Matter {
                    skipped.extend(start..start + w.len());
                } else {
                    title.clear();
                    match role {
                        Role::Part => pending.push(w.clone()),
                        _ => {
                            typed += w.len();
                            chapters.last_mut().unwrap().1.push(w.clone());
                        }
                    }
                }
            }
        }
    }
    chapters.last_mut().unwrap().1.append(&mut pending);
    let mut source = Source::from_chapters(name.clone(), chapters);
    if source.words.is_empty() {
        // Everything looked like front matter: type it all rather than nothing.
        return Source::from_chapters(name, vec![(String::new(), vec![all])]);
    }
    source.asides = asides;
    if !skipped.is_empty() {
        source.legacy = Some(Legacy {
            key: key(&all),
            skipped,
        });
    }
    source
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
    raw_paragraphs(text).into_iter().map(glue_quotes).collect()
}

/// Paragraphs as words, quotes not glued yet.
fn raw_paragraphs(text: &str) -> Vec<Vec<String>> {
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

    fn entry(depth: usize, title: &str) -> TocEntry {
        TocEntry {
            depth,
            title: title.into(),
        }
    }

    #[test]
    fn book_structure_from_the_table_of_contents() {
        let toc = [
            entry(0, "My Book"),
            entry(0, "Contents"),
            entry(0, "Part One"),
            entry(1, "Chapter 1 – The Start"),
            entry(1, "Chapter 2"),
            entry(2, "A section"),
            entry(0, "Notes et bibliographie"),
            entry(1, "Chapitre 1"),
        ];
        let p = |s: &str| Block::Para(s.split(' ').map(String::from).collect());
        // Enough words for a chapter with sections, not a part.
        let long = ["w"; 30].join(" ");
        let h = |s: &str| Block::Heading(s.split(' ').map(String::from).collect());
        let blocks = vec![
            p("Front page"),
            Block::Toc(0),
            h("MY BOOK"),
            Block::Toc(1),
            p("Chapter 1, The Start"),
            Block::Toc(2),
            h("PART ONE"),
            p("Epigraph."),
            Block::Toc(3),
            // A title set as two bold paragraphs.
            p("Chapter 1 -"),
            p("The Start"),
            p("It begins."),
            Block::Toc(4),
            h("Chapter 2"),
            p(&long),
            Block::Toc(5),
            p("A section"),
            p("More."),
            Block::Toc(6),
            p("1. A note."),
            Block::Toc(7),
            p("2. Another."),
        ];
        let s = structure("My Book".into(), &blocks, &toc);
        let mut expected = vec!["Epigraph.", "It", "begins."];
        expected.extend(["w"; 30]);
        expected.push("More.");
        assert_eq!(s.words, expected, "the part's epigraph opens its first chapter");
        let titles: Vec<&str> = s.chapters.iter().map(|c| c.title.as_str()).collect();
        assert_eq!(titles, ["Chapter 1 – The Start", "Chapter 2"]);
        assert_eq!(s.chapters[1].start, 3);
        // Titles are shown where they stand, before the part's epigraph and each chapter.
        let asides: Vec<(usize, &str, bool)> = s
            .asides
            .iter()
            .map(|a| (a.at, a.text.as_str(), a.major))
            .collect();
        assert_eq!(
            asides,
            [
                (0, "Part One", true),
                (0, "Chapter 1 – The Start", true),
                (3, "Chapter 2", true),
                (33, "A section", false),
            ]
        );
        // Positions saved on all the words move to the same word.
        let all: Vec<String> = blocks
            .iter()
            .flat_map(|b| match b {
                Block::Para(w) | Block::Heading(w) => w.clone(),
                Block::Toc(_) => Vec::new(),
            })
            .collect();
        let legacy = s.legacy.unwrap();
        assert_eq!(legacy.key, key(&all));
        let at = |w: &str| all.iter().position(|x| x == w).unwrap();
        assert_eq!(legacy.position(0), 0);
        assert_eq!(legacy.position(at("Epigraph.")), 0);
        assert_eq!(legacy.position(at("begins.")), 2);
        assert_eq!(legacy.position(at("More.")), 33);
    }

    #[test]
    fn matter_titles() {
        for t in [
            "Table des matières",
            "NOTES ET BIBLIOGRAPHIE",
            "Page titre",
            "Contents",
            "the book",
        ] {
            assert!(is_matter(t, "The Book"), "{t}");
        }
        for t in [
            "Notes from Underground",
            "Chapter 1",
            "Note de l'auteur sur sa vie",
            "",
        ] {
            assert!(!is_matter(t, "The Book"), "{t}");
        }
    }

    #[test]
    fn plain_text_is_kept_whole() {
        let s = structure("t".into(), &blocks("Short.\n\nText."), &[]);
        assert_eq!(s.words, ["Short.", "Text."]);
        assert_eq!(s.legacy, None);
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
