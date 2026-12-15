//! EPUB input for text mode: the spine's documents in reading order, XHTML stripped to text
//! with a blank line between blocks (paragraphs, headings, list items).

use std::io::Read;
use std::path::Path;

/// Marks a chapter heading in `Book::text`: `CHAPTER` before its title, `TITLE_END` after.
pub const CHAPTER: char = '\u{1}';
pub const TITLE_END: char = '\u{2}';
/// Headings that start a chapter.
const CHAPTER_HEADINGS: &[&str] = &["h1", "h2"];

/// A book's title (from its metadata) and its text, paragraphs separated by blank lines;
/// each chapter starts with `CHAPTER`, its title, then `TITLE_END` (the title is also text).
#[derive(Debug)]
pub struct Book {
    pub title: Option<String>,
    pub text: String,
}

pub fn load(path: &Path) -> Result<Book, String> {
    let err = |e: &dyn std::fmt::Display| format!("{}: {e}", path.display());
    let file = std::fs::File::open(path).map_err(|e| err(&e))?;
    let mut zip = zip::ZipArchive::new(file).map_err(|e| err(&format!("not an EPUB ({e})")))?;
    let mut read = |name: &str| -> Result<String, String> {
        let mut entry = zip.by_name(name).map_err(|e| err(&format!("{name}: {e}")))?;
        let mut text = String::new();
        entry
            .read_to_string(&mut text)
            .map_err(|e| err(&format!("{name}: {e}")))?;
        Ok(text)
    };
    let container = read("META-INF/container.xml")?;
    let opf_path = tags(&container, "rootfile")
        .find_map(|t| attr(t, "full-path"))
        .ok_or_else(|| err(&"no rootfile in META-INF/container.xml"))?;
    let opf = read(&opf_path)?;
    let (title, hrefs) = spine(&opf);
    let mut text = String::new();
    let docs: Vec<String> = hrefs
        .iter()
        .map(|href| read(&resolve(&opf_path, href)).map(|d| html_to_text(&d)))
        .collect::<Result<_, _>>()?;
    // Without chapter headings anywhere, each document of the spine is a chapter.
    let untitled = !docs.iter().any(|d| d.contains(CHAPTER));
    for doc in docs {
        if untitled {
            text.extend([CHAPTER, TITLE_END]);
        }
        text.push_str(&doc);
        text.push_str("\n\n");
    }
    Ok(Book { title, text })
}

/// Opening tags named `name` (`<name ...>`, any namespace prefix kept as written).
fn tags<'a>(xml: &'a str, name: &'a str) -> impl Iterator<Item = &'a str> + 'a {
    xml.split('<').skip(1).filter_map(move |s| {
        let tag = s.split('>').next()?;
        let tag_name = tag.split(|c: char| c.is_whitespace() || c == '/').next()?;
        (tag_name == name).then_some(tag)
    })
}

/// The value of attribute `name` in a tag's text, quotes removed, entities decoded.
fn attr(tag: &str, name: &str) -> Option<String> {
    let mut rest = tag;
    while let Some(i) = rest.find(name) {
        let before = rest[..i].chars().last();
        let after = rest[i + name.len()..].trim_start();
        rest = &rest[i + name.len()..];
        if before.is_some_and(|c| !c.is_whitespace()) {
            continue;
        }
        let Some(value) = after.strip_prefix('=') else {
            continue;
        };
        let value = value.trim_start();
        let quote = value.chars().next().filter(|q| *q == '"' || *q == '\'')?;
        let end = value[1..].find(quote)?;
        return Some(decode_entities(&value[1..1 + end]));
    }
    None
}

/// The title and the spine's document paths (relative to the OPF), skipping non-linear items.
fn spine(opf: &str) -> (Option<String>, Vec<String>) {
    let title = opf.find("<dc:title").and_then(|i| {
        let rest = &opf[i..];
        let start = rest.find('>')? + 1;
        let end = rest.find("</dc:title>")?;
        let t = decode_entities(rest.get(start..end)?.trim());
        (!t.is_empty()).then_some(t)
    });
    let manifest: Vec<(String, String)> = tags(opf, "item")
        .filter_map(|t| Some((attr(t, "id")?, attr(t, "href")?)))
        .collect();
    let hrefs = tags(opf, "itemref")
        .filter(|t| attr(t, "linear").as_deref() != Some("no"))
        .filter_map(|t| {
            let id = attr(t, "idref")?;
            manifest.iter().find(|(i, _)| *i == id).map(|(_, h)| h.clone())
        })
        .collect();
    (title, hrefs)
}

/// `href` relative to the OPF's folder, `..` resolved and `%xx` decoded, without its `#fragment`.
fn resolve(opf_path: &str, href: &str) -> String {
    let href = href.split('#').next().unwrap_or_default();
    let mut parts: Vec<&str> = opf_path.split('/').collect();
    parts.pop();
    for part in href.split('/') {
        match part {
            "." | "" => {}
            ".." => {
                parts.pop();
            }
            p => parts.push(p),
        }
    }
    percent_decode(&parts.join("/"))
}

fn percent_decode(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        let hex = bytes.get(i + 1..i + 3).and_then(|h| std::str::from_utf8(h).ok());
        match (bytes[i], hex.and_then(|h| u8::from_str_radix(h, 16).ok())) {
            (b'%', Some(b)) => {
                out.push(b);
                i += 3;
            }
            (b, _) => {
                out.push(b);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Tags that end a paragraph.
const BLOCKS: &[&str] = &[
    "p",
    "div",
    "br",
    "h1",
    "h2",
    "h3",
    "h4",
    "h5",
    "h6",
    "li",
    "blockquote",
    "section",
    "article",
    "tr",
    "hr",
    "dd",
    "dt",
    "pre",
    "figcaption",
    "aside",
    "header",
    "footer",
    "table",
    "ul",
    "ol",
];
/// Tags whose content isn't text to type.
const SKIPPED: &[&str] = &["head", "script", "style", "svg", "math"];

/// XHTML to plain text: a blank line after each block, other line breaks become spaces.
// shortcut: a hand-written scanner, not an XML parser; good enough for EPUB XHTML, switch to a
// real parser (quick-xml) if books show up that it reads wrong.
pub fn html_to_text(html: &str) -> String {
    let mut out = String::new();
    let mut rest = html;
    while let Some(lt) = rest.find('<') {
        push_text(&mut out, &rest[..lt]);
        rest = &rest[lt..];
        if let Some(comment) = rest.strip_prefix("<!--") {
            rest = comment.find("-->").map_or("", |i| &comment[i + 3..]);
            continue;
        }
        let Some(gt) = rest.find('>') else {
            rest = "";
            break;
        };
        let tag = &rest[1..gt];
        rest = &rest[gt + 1..];
        let closing = tag.starts_with('/');
        let name = tag
            .trim_start_matches('/')
            .split(|c: char| c.is_whitespace() || c == '/')
            .next()
            .unwrap_or_default()
            .to_ascii_lowercase();
        let self_closing = tag.ends_with('/');
        if !closing && !self_closing && SKIPPED.contains(&name.as_str()) {
            let end = format!("</{name}");
            let lower = rest.to_ascii_lowercase();
            rest = lower
                .find(&end)
                .and_then(|i| rest[i..].find('>').map(|j| &rest[i + j + 1..]))
                .unwrap_or("");
            continue;
        }
        if BLOCKS.contains(&name.as_str()) {
            out.push_str("\n\n");
        }
        if CHAPTER_HEADINGS.contains(&name.as_str()) && !self_closing {
            out.push(if closing { TITLE_END } else { CHAPTER });
        }
    }
    push_text(&mut out, rest);
    out
}

fn push_text(out: &mut String, text: &str) {
    for c in decode_entities(text).chars() {
        out.push(if c == '\n' || c == '\r' { ' ' } else { c });
    }
}

fn decode_entities(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(amp) = rest.find('&') {
        out.push_str(&rest[..amp]);
        rest = &rest[amp..];
        let decoded = rest.find(';').filter(|&i| i <= 10).and_then(|semi| {
            let name = &rest[1..semi];
            let c = match name {
                "amp" => '&',
                "lt" => '<',
                "gt" => '>',
                "quot" => '"',
                "apos" => '\'',
                "nbsp" => '\u{a0}',
                "hellip" => '…',
                "mdash" => '—',
                "ndash" => '–',
                "lsquo" => '‘',
                "rsquo" => '’',
                "ldquo" => '“',
                "rdquo" => '”',
                "laquo" => '«',
                "raquo" => '»',
                n => {
                    let code = match n.strip_prefix("#x").or_else(|| n.strip_prefix("#X")) {
                        Some(hex) => u32::from_str_radix(hex, 16).ok(),
                        None => n.strip_prefix('#').and_then(|d| d.parse().ok()),
                    };
                    char::from_u32(code?)?
                }
            };
            Some((c, semi))
        });
        match decoded {
            Some((c, semi)) => {
                out.push(c);
                rest = &rest[semi + 1..];
            }
            None => {
                out.push('&');
                rest = &rest[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    #[test]
    fn html_blocks_become_paragraphs() {
        let html = r#"<?xml version="1.0"?><!DOCTYPE html><html><head><title>No</title>
            <style>p { color: red }</style></head><body>
            <h1 class="t">Chapter&#160;1</h1><!-- a <p> comment -->
            <p>It was a <em>dark</em>
            and stormy night&hellip;</p><p>Tom &amp; Jerry&#x2019;s<br/>end</p>
            <script type="x">var x = "<p>";</script></body></html>"#;
        let paragraphs = crate::text::paragraphs(&html_to_text(html).replace([CHAPTER, TITLE_END], ""));
        assert_eq!(
            paragraphs,
            vec![
                vec!["Chapter", "1"],
                vec!["It", "was", "a", "dark", "and", "stormy", "night…"],
                vec!["Tom", "&", "Jerry’s"],
                vec!["end"],
            ]
        );
    }

    #[test]
    fn entities() {
        assert_eq!(
            decode_entities("a &lt;b&gt; &#65;&#x42; &unknown; & c"),
            "a <b> AB &unknown; & c"
        );
    }

    #[test]
    fn opf_spine_in_order() {
        let opf = r#"<package><metadata><dc:title id="t">Le Grand &amp; Meaulnes</dc:title></metadata>
            <manifest><item id="c2" href="text/ch%202.xhtml" media-type="application/xhtml+xml"/>
            <item href="text/ch1.xhtml" id="c1" media-type="application/xhtml+xml"/>
            <item id="cover" href="cover.xhtml"/><item id="css" href="style.css"/></manifest>
            <spine toc="ncx"><itemref idref="cover" linear="no"/><itemref idref="c1"/>
            <itemref idref="c2" /></spine></package>"#;
        let (title, hrefs) = spine(opf);
        assert_eq!(title.as_deref(), Some("Le Grand & Meaulnes"));
        assert_eq!(hrefs, ["text/ch1.xhtml", "text/ch%202.xhtml"]);
        assert_eq!(
            resolve("OEBPS/content.opf", "text/ch%202.xhtml#p3"),
            "OEBPS/text/ch 2.xhtml"
        );
        assert_eq!(resolve("content.opf", "../x/./a.xhtml"), "x/a.xhtml");
        // `id` must not match inside `idref` or `xml:id`-like names.
        assert_eq!(attr(r#"itemref idref="a" id="b""#, "id").as_deref(), Some("b"));
    }

    /// A minimal EPUB written with stored (uncompressed) entries.
    fn write_epub(path: &Path, files: &[(&str, &str)]) {
        let mut zip = zip::ZipWriter::new(std::fs::File::create(path).unwrap());
        let options =
            zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
        for (name, body) in files {
            zip.start_file(*name, options).unwrap();
            zip.write_all(body.as_bytes()).unwrap();
        }
        zip.finish().unwrap();
    }

    #[test]
    fn load_reads_the_spine() {
        let dir = std::env::temp_dir().join(format!("claptap-epub-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("book.epub");
        write_epub(
            &path,
            &[
                ("mimetype", "application/epub+zip"),
                (
                    "META-INF/container.xml",
                    r#"<container><rootfiles><rootfile full-path="OEBPS/content.opf" media-type="application/oebps-package+xml"/></rootfiles></container>"#,
                ),
                (
                    "OEBPS/content.opf",
                    r#"<package><metadata><dc:title>Book</dc:title></metadata><manifest>
                    <item id="a" href="a.xhtml"/><item id="b" href="b.xhtml"/></manifest>
                    <spine><itemref idref="b"/><itemref idref="a"/></spine></package>"#,
                ),
                ("OEBPS/a.xhtml", "<html><body><p>Second.</p></body></html>"),
                (
                    "OEBPS/b.xhtml",
                    "<html><body><h1>One</h1><p>First.</p></body></html>",
                ),
            ],
        );
        let book = load(&path).unwrap();
        assert_eq!(book.title.as_deref(), Some("Book"));
        let words: Vec<String> =
            crate::text::paragraphs(&book.text.replace([CHAPTER, TITLE_END], "")).concat();
        assert_eq!(words, ["One", "First.", "Second."]);
        assert_eq!(
            book.text.matches(CHAPTER).count(),
            1,
            "the h1 is the only chapter mark"
        );
        std::fs::write(dir.join("bad.epub"), "not a zip").unwrap();
        assert!(load(&dir.join("bad.epub")).unwrap_err().contains("not an EPUB"));
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
