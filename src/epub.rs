//! EPUB input for text mode: the spine's documents in reading order, XHTML stripped to text
//! with a blank line between blocks (paragraphs, headings, list items).

use std::io::Read;
use std::path::Path;

/// A paragraph made of `TOC` and an index into `Book::toc`: where that entry points.
pub const TOC: char = '\u{1}';
/// Starts a paragraph that is a heading (`h1` to `h6`): shown as a title, never typed.
pub const HEADING: char = '\u{3}';

/// An entry of the book's table of contents; `depth` 0 is the top level.
#[derive(Clone, Debug, PartialEq)]
pub struct TocEntry {
    pub depth: usize,
    pub title: String,
}

/// A book's title (from its metadata), its text with paragraphs separated by blank lines
/// (`TOC` and `HEADING` paragraphs among them), and its table of contents. Without a usable
/// table of contents, each document of the spine gets an untitled entry.
#[derive(Debug)]
pub struct Book {
    pub title: Option<String>,
    pub text: String,
    pub toc: Vec<TocEntry>,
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
    let package = spine(&opf);
    let docs: Vec<String> = package.docs.iter().map(|href| resolve(&opf_path, href)).collect();
    // Table of contents entries as (depth, title, document, anchor), when there is one.
    let mut entries: Vec<(usize, String, String, Option<String>)> = package
        .toc
        .and_then(|(href, ncx)| {
            let toc_path = resolve(&opf_path, &href);
            let xml = read(&toc_path).ok()?;
            let parsed = if ncx { parse_ncx(&xml) } else { parse_nav(&xml) };
            Some(
                parsed
                    .into_iter()
                    .map(|(depth, title, href)| {
                        let anchor = href.split_once('#').map(|(_, a)| percent_decode(a));
                        (depth, title, resolve(&toc_path, &href), anchor)
                    })
                    .filter(|e| docs.contains(&e.2))
                    .collect(),
            )
        })
        .unwrap_or_default();
    if entries.is_empty() {
        entries = docs.iter().map(|d| (0, String::new(), d.clone(), None)).collect();
    }
    let mut text = String::new();
    for doc in &docs {
        let anchors: Vec<(Option<&str>, usize)> = entries
            .iter()
            .enumerate()
            .filter(|(_, e)| e.2 == *doc)
            .map(|(i, e)| (e.3.as_deref(), i))
            .collect();
        text.push_str(&html_to_text(&read(doc)?, &anchors));
        text.push_str("\n\n");
    }
    let toc = entries
        .into_iter()
        .map(|(depth, title, ..)| TocEntry {
            depth,
            title: title.split_whitespace().collect::<Vec<_>>().join(" "),
        })
        .collect();
    Ok(Book {
        title: package.title,
        text,
        toc,
    })
}

/// NCX `navPoint`s as (depth, title, src), in order.
fn parse_ncx(xml: &str) -> Vec<(usize, String, String)> {
    let Some(start) = xml.find("<navMap") else {
        return Vec::new();
    };
    let (mut depth, mut title, mut out) = (0usize, String::new(), Vec::new());
    for piece in xml[start..].split('<').skip(1) {
        let (tag, text) = piece.split_once('>').unwrap_or((piece, ""));
        match tag_name(tag).as_str() {
            "navpoint" if tag.starts_with('/') => depth = depth.saturating_sub(1),
            "navpoint" => {
                depth += 1;
                title.clear();
            }
            "text" if !tag.starts_with('/') => title = decode_entities(text),
            "content" => {
                if let Some(src) = attr(tag, "src") {
                    out.push((depth.saturating_sub(1), title.clone(), src));
                }
            }
            _ => {}
        }
    }
    out
}

/// EPUB 3 navigation document: the links of its `toc` nav as (depth, title, href), in order;
/// depth from the nesting of `ol` lists.
fn parse_nav(xml: &str) -> Vec<(usize, String, String)> {
    let start = xml
        .find("toc\"")
        .and_then(|i| xml[..i].rfind("<nav"))
        .or_else(|| xml.find("<nav"));
    let Some(start) = start else {
        return Vec::new();
    };
    let (mut depth, mut link, mut out) = (0usize, None::<(String, String)>, Vec::new());
    for piece in xml[start..].split('<').skip(1) {
        let (tag, text) = piece.split_once('>').unwrap_or((piece, ""));
        let closing = tag.starts_with('/');
        match tag_name(tag).as_str() {
            "nav" if closing => break,
            "ol" if closing => depth = depth.saturating_sub(1),
            "ol" => depth += 1,
            "a" if closing => {
                if let Some((href, title)) = link.take() {
                    out.push((depth.saturating_sub(1), title, href));
                }
                continue;
            }
            "a" => link = attr(tag, "href").map(|h| (h, String::new())),
            _ => {}
        }
        if let Some((_, title)) = &mut link {
            title.push_str(&decode_entities(text));
        }
    }
    out
}

/// A tag's name, lowercase, without `/` or namespace prefix (`ncx:navPoint` → `navpoint`).
fn tag_name(tag: &str) -> String {
    let name = tag
        .trim_start_matches('/')
        .split(|c: char| c.is_whitespace() || c == '/')
        .next()
        .unwrap_or_default();
    name.rsplit(':').next().unwrap_or_default().to_ascii_lowercase()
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

/// What the OPF says about the book.
struct Package {
    title: Option<String>,
    /// The spine's document paths (relative to the OPF), skipping non-linear items.
    docs: Vec<String>,
    /// The table of contents' path and whether it is an NCX (else an EPUB 3 nav document).
    toc: Option<(String, bool)>,
}

fn spine(opf: &str) -> Package {
    let title = opf.find("<dc:title").and_then(|i| {
        let rest = &opf[i..];
        let start = rest.find('>')? + 1;
        let end = rest.find("</dc:title>")?;
        let t = decode_entities(rest.get(start..end)?.trim());
        (!t.is_empty()).then_some(t)
    });
    let items: Vec<&str> = tags(opf, "item").collect();
    let manifest: Vec<(String, String)> = items
        .iter()
        .filter_map(|t| Some((attr(t, "id")?, attr(t, "href")?)))
        .collect();
    let docs = tags(opf, "itemref")
        .filter(|t| attr(t, "linear").as_deref() != Some("no"))
        .filter_map(|t| {
            let id = attr(t, "idref")?;
            manifest.iter().find(|(i, _)| *i == id).map(|(_, h)| h.clone())
        })
        .collect();
    // The NCX is more common and lists the same entries; the nav document otherwise.
    let ncx = items
        .iter()
        .find(|t| attr(t, "media-type").as_deref() == Some("application/x-dtbncx+xml"))
        .and_then(|t| attr(t, "href"))
        .map(|h| (h, true));
    let nav = || {
        items
            .iter()
            .find(|t| attr(t, "properties").is_some_and(|p| p.split_whitespace().any(|p| p == "nav")))
            .and_then(|t| attr(t, "href"))
            .map(|h| (h, false))
    };
    Package {
        title,
        docs,
        toc: ncx.or_else(nav),
    }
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
/// Footnote calls are left out (see `is_note_call`). Headings become one `HEADING` paragraph each; `anchors` are table of contents entries
/// (element id, or the document's start for `None`) put as `TOC` paragraphs where they point.
// shortcut: a hand-written scanner, not an XML parser; good enough for EPUB XHTML, switch to a
// real parser (quick-xml) if books show up that it reads wrong.
pub fn html_to_text(html: &str, anchors: &[(Option<&str>, usize)]) -> String {
    let marker = |i: usize| format!("\n\n{TOC}{i}\n\n");
    let mut out: String = anchors
        .iter()
        .filter(|a| a.0.is_none())
        .map(|a| marker(a.1))
        .collect();
    // Where the open heading starts: an anchor inside it goes before it.
    let mut heading: Option<usize> = None;
    // Inside a link to an anchor, inside `<sup>`, inside a link marked as a note reference.
    let (mut in_anchor_link, mut sup_depth, mut in_noteref) = (false, 0usize, false);
    let mut rest = html;
    while let Some(lt) = rest.find('<') {
        let text = decode_entities(&rest[..lt]);
        let note_call = in_noteref || ((in_anchor_link || sup_depth > 0) && is_note_call(&text));
        if !note_call {
            push_text(&mut out, &text);
        }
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
        match (name.as_str(), closing) {
            ("a", false) if !self_closing => {
                in_anchor_link = attr(tag, "href").is_some_and(|h| h.contains('#'));
                in_noteref = ["epub:type", "role"]
                    .iter()
                    .any(|a| attr(tag, a).is_some_and(|v| v.contains("noteref")));
            }
            ("a", true) => (in_anchor_link, in_noteref) = (false, false),
            ("sup", false) if !self_closing => sup_depth += 1,
            ("sup", true) => sup_depth = sup_depth.saturating_sub(1),
            _ => {}
        }
        if !closing && !self_closing && SKIPPED.contains(&name.as_str()) {
            let end = format!("</{name}");
            let lower = rest.to_ascii_lowercase();
            rest = lower
                .find(&end)
                .and_then(|i| rest[i..].find('>').map(|j| &rest[i + j + 1..]))
                .unwrap_or("");
            continue;
        }
        if !closing && let Some(id) = attr(tag, "id").or_else(|| attr(tag, "name")) {
            for (_, i) in anchors.iter().filter(|a| a.0 == Some(id.as_str())) {
                let at = heading.unwrap_or(out.len());
                let m = marker(*i);
                out.insert_str(at, &m);
                if let Some(h) = &mut heading {
                    *h += m.len();
                }
            }
        }
        let is_heading =
            name.len() == 2 && name.starts_with('h') && matches!(name.as_bytes()[1], b'1'..=b'6');
        if is_heading && !self_closing {
            out.push_str("\n\n");
            heading = if closing {
                None
            } else {
                let at = out.len();
                out.push(HEADING);
                Some(at)
            };
            continue;
        }
        if BLOCKS.contains(&name.as_str()) {
            out.push_str(if heading.is_some() { " " } else { "\n\n" });
        }
    }
    push_text(&mut out, &decode_entities(rest));
    out
}

/// A footnote call's text: `1`, `12`, `*`, `†`, `[3]`, `(4)`. Only looked at inside a `<sup>` or
/// a link to an anchor, so `1<sup>er</sup>` and `XIX<sup>e</sup>` stay.
fn is_note_call(text: &str) -> bool {
    let call = text.trim();
    !call.is_empty()
        && call.chars().count() <= 6
        && call.chars().any(|c| !"[]()".contains(c))
        && call.chars().all(|c| c.is_ascii_digit() || "*†‡[]()".contains(c))
}

fn push_text(out: &mut String, text: &str) {
    for c in text.chars() {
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
            <h1 id="t">Chapter&#160;1</h1><!-- a <p> comment -->
            <p>It was a <em>dark</em>
            and stormy night&hellip;</p><p>Tom &amp; Jerry&#x2019;s<br/>end</p>
            <script type="x">var x = "<p>";</script></body></html>"#;
        let paragraphs = crate::text::paragraphs(&html_to_text(html, &[(Some("t"), 0), (None, 1)]));
        assert_eq!(
            paragraphs,
            vec![
                vec!["\u{1}1"],
                vec!["\u{1}0"],
                vec!["\u{3}Chapter", "1"],
                vec!["It", "was", "a", "dark", "and", "stormy", "night…"],
                vec!["Tom", "&", "Jerry’s"],
                vec!["end"],
            ]
        );
    }

    #[test]
    fn footnote_calls_are_left_out() {
        let html = r##"<p>Jean-Jacques <a href="031.html#a642"><span class="t1">Rousseau</span><span class="t2">1</span></a></p>
            <p>Dit<sup><a href="#n2">2</a></sup> et<a href="#n3">[3]</a> ici<sup>*</sup>.</p>
            <p>Vu<a epub:type="noteref" href="n.xhtml#x">note iv</a> au XIX<sup>e</sup> le 1<sup>er</sup>,
            page <a href="p.xhtml">12</a>, chapitre <a href="#c">IV</a>.</p>"##;
        assert_eq!(
            crate::text::paragraphs(&html_to_text(html, &[])),
            vec![
                vec!["Jean-Jacques", "Rousseau"],
                vec!["Dit", "et", "ici."],
                vec!["Vu", "au", "XIXe", "le", "1er,", "page", "12,", "chapitre", "IV."],
            ]
        );
    }

    #[test]
    fn table_of_contents() {
        let ncx = r#"<ncx><docTitle><text>Book</text></docTitle><navMap>
            <navPoint id="a"><navLabel><text>Part &amp; One</text></navLabel><content src="p1.xhtml"/>
              <navPoint id="b"><navLabel><text>Chapter 1</text></navLabel><content src="c1.xhtml#x"/></navPoint>
            </navPoint>
            <navPoint id="c"><navLabel><text>Notes</text></navLabel><content src="n.xhtml"/></navPoint>
            </navMap></ncx>"#;
        let expected = vec![
            (0, "Part & One".to_string(), "p1.xhtml".to_string()),
            (1, "Chapter 1".into(), "c1.xhtml#x".into()),
            (0, "Notes".into(), "n.xhtml".into()),
        ];
        assert_eq!(parse_ncx(ncx), expected);
        let nav = r#"<html><body><nav epub:type="landmarks"><ol><li><a href="x.xhtml">Cover</a></li></ol></nav>
            <nav epub:type="toc" id="toc"><ol><li><a href="p1.xhtml">Part <em>&amp;</em> One</a>
            <ol><li><a href="c1.xhtml#x">Chapter 1</a></li></ol></li>
            <li><a href="n.xhtml">Notes</a></li></ol></nav></body></html>"#;
        assert_eq!(parse_nav(nav), expected);
    }

    #[test]
    fn anchors_in_a_heading_go_before_it() {
        let html = r#"<h2><a id="c2"/>CHAPTER II.<br/>The Pool</h2><p>Text</p>"#;
        assert_eq!(
            crate::text::paragraphs(&html_to_text(html, &[(Some("c2"), 4)])),
            vec![
                vec!["\u{1}4"],
                vec!["\u{3}CHAPTER", "II.", "The", "Pool"],
                vec!["Text"]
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
        let package = spine(opf);
        assert_eq!(package.title.as_deref(), Some("Le Grand & Meaulnes"));
        assert_eq!(package.docs, ["text/ch1.xhtml", "text/ch%202.xhtml"]);
        assert_eq!(package.toc, None);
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
        let words: Vec<String> = crate::text::paragraphs(&book.text).concat();
        assert_eq!(words, ["\u{1}0", "\u{3}One", "First.", "\u{1}1", "Second."]);
        // No table of contents: an untitled entry per document.
        assert_eq!(book.toc.len(), 2);
        std::fs::write(dir.join("bad.epub"), "not a zip").unwrap();
        assert!(load(&dir.join("bad.epub")).unwrap_err().contains("not an EPUB"));
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
