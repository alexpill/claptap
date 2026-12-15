//! Text mode: a plain text file typed from the start, its typography brought down to what a
//! keyboard types easily.

use std::path::Path;

/// A text to type, as words in reading order.
#[derive(Clone, Debug, PartialEq)]
pub struct Source {
    /// Shown in the top bar and saved as the record's language: the file name without extension.
    pub name: String,
    // shortcut: paragraphs are flattened, so a paragraph break looks like a space; keep their
    // start indexes and break lines in the words view when book mode needs it.
    pub words: Vec<String>,
    /// Hash of the words, the key for the saved reading position.
    pub key: String,
}

impl Source {
    pub fn new(name: String, words: Vec<String>) -> Self {
        let key = key(&words);
        Source { name, words, key }
    }
}

/// FNV-1a over the words, stable across Rust versions and platforms (unlike `DefaultHasher`).
fn key(words: &[String]) -> String {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in words.iter().flat_map(|w| w.bytes().chain([b' '])) {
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
    let words: Vec<String> = paragraphs(&normalize(&text)).into_iter().flatten().collect();
    if words.is_empty() {
        return Err(format!("{}: no text to type", path.display()));
    }
    Ok(Source::new(name, words))
}

/// Typographic characters replaced by what a keyboard types: straight quotes, `...`, `-`,
/// plain spaces, ligatures split. Accents and letters like `œ` stay.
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
