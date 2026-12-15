//! Project Gutenberg: search the official OPDS catalog and download a book's EPUB.
//! Parsing is pure and tested; the network goes through the system's `curl`.

use std::path::{Path, PathBuf};
use std::process::Command;

const SITE: &str = "https://www.gutenberg.org";

/// One search result.
#[derive(Clone, Debug, PartialEq)]
pub struct Hit {
    pub id: u32,
    pub title: String,
    pub author: String,
}

/// Search URL for `query`, limited to a language (ISO 639-1 code like `fr`) when given.
pub fn search_url(query: &str, lang: Option<&str>) -> Result<String, String> {
    let mut q = query.trim().to_string();
    if q.is_empty() {
        return Err("nothing to search for".into());
    }
    if let Some(lang) = lang {
        if !(2..=3).contains(&lang.len()) || !lang.chars().all(|c| c.is_ascii_lowercase()) {
            return Err(format!("language '{lang}' must be a code like en, fr, de"));
        }
        q.push_str(&format!(" l.{lang}"));
    }
    Ok(format!("{SITE}/ebooks/search.opds/?query={}", url_encode(&q)))
}

/// The EPUB 3 file of book `id`, with images.
pub fn epub_url(id: u32) -> String {
    format!("{SITE}/ebooks/{id}.epub3.images")
}

fn url_encode(s: &str) -> String {
    s.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => (b as char).to_string(),
            b' ' => "+".into(),
            b => format!("%{b:02X}"),
        })
        .collect()
}

/// Books in an OPDS search result (entries that aren't books, like "Authors", are skipped).
pub fn parse_results(xml: &str) -> Vec<Hit> {
    xml.split("<entry>")
        .skip(1)
        .filter_map(|entry| {
            let id = inner(entry, "id")?
                .rsplit_once("/ebooks/")?
                .1
                .strip_suffix(".opds")?
                .parse()
                .ok()?;
            Some(Hit {
                id,
                title: unescape(&inner(entry, "title")?),
                author: inner(entry, "content").map(|a| unescape(&a)).unwrap_or_default(),
            })
        })
        .collect()
}

/// Text inside `<tag ...>` ... `</tag>`.
fn inner(xml: &str, tag: &str) -> Option<String> {
    let start = xml.find(&format!("<{tag}"))?;
    let rest = &xml[start..];
    let open_end = rest.find('>')? + 1;
    let close = rest.find(&format!("</{tag}>"))?;
    Some(rest.get(open_end..close)?.trim().to_string())
}

fn unescape(s: &str) -> String {
    s.replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&apos;", "'")
        .replace("&amp;", "&")
}

/// A title without the language search results end it with: "Le grand Meaulnes (French)".
pub fn bare_title(title: &str) -> &str {
    let t = title.trim_end();
    match t.strip_suffix(')').and_then(|t| t.rfind(" (").map(|i| (t, i))) {
        Some((t, i)) if t[i + 2..].chars().all(char::is_alphabetic) => &t[..i],
        _ => t,
    }
}

/// File name for a book: its title in lowercase words joined by `-`, then its id.
pub fn file_name(title: &str, id: u32) -> String {
    let title = bare_title(title);
    let words: Vec<String> = title
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .take(8)
        .map(str::to_lowercase)
        .collect();
    match words.is_empty() {
        true => format!("gutenberg-{id}.epub"),
        false => format!("{}-{id}.epub", words.join("-")),
    }
}

// shortcut: shells out to curl (on Linux, macOS and Windows 10+) to keep TLS out of the
// dependencies; switch to `ureq` if curl turns out to be missing for users.
fn curl(url: &str, out: Option<&Path>) -> Result<Vec<u8>, String> {
    let mut cmd = Command::new("curl");
    cmd.args([
        "--fail",
        "--silent",
        "--show-error",
        "--location",
        "--max-time",
        "120",
    ])
    .args(["--user-agent", concat!("claptap/", env!("CARGO_PKG_VERSION"))]);
    if let Some(out) = out {
        cmd.arg("--output").arg(out);
    }
    let output = cmd.arg(url).output().map_err(|e| match e.kind() {
        std::io::ErrorKind::NotFound => "downloading needs curl, which isn't installed".to_string(),
        _ => format!("curl: {e}"),
    })?;
    if !output.status.success() {
        let err = String::from_utf8_lossy(&output.stderr);
        return Err(format!("{url}: {}", err.trim().trim_start_matches("curl: ")));
    }
    Ok(output.stdout)
}

pub fn search(query: &str, lang: Option<&str>) -> Result<Vec<Hit>, String> {
    let body = curl(&search_url(query, lang)?, None)?;
    Ok(parse_results(&String::from_utf8_lossy(&body)))
}

/// Title of book `id`, from its catalog entry.
pub fn title(id: u32) -> Result<String, String> {
    let missing = || format!("no book {id} on Project Gutenberg");
    let body = curl(&format!("{SITE}/ebooks/{id}.opds"), None)
        .map_err(|e| if e.contains("404") { missing() } else { e })?;
    let xml = String::from_utf8_lossy(&body);
    // The feed's own title comes first; the book's is in its entry.
    xml.split("<entry>")
        .nth(1)
        .and_then(|e| inner(e, "title"))
        .map(|t| unescape(&t))
        .ok_or_else(missing)
}

/// Downloads book `id` into `dir` and returns its path. An existing file is kept, not downloaded again.
pub fn download(id: u32, dir: &Path) -> Result<PathBuf, String> {
    let path = dir.join(file_name(&title(id)?, id));
    if path.exists() {
        return Ok(path);
    }
    std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let tmp = path.with_extension("epub.part");
    let result = curl(&epub_url(id), Some(&tmp)).and_then(|_| {
        // A zip file: anything else (an error page) is not a book.
        let mut magic = [0u8; 2];
        let ok = std::fs::File::open(&tmp)
            .and_then(|mut f| std::io::Read::read_exact(&mut f, &mut magic))
            .is_ok_and(|()| magic == *b"PK");
        if !ok {
            return Err(format!("book {id} has no EPUB on Project Gutenberg"));
        }
        std::fs::rename(&tmp, &path).map_err(|e| format!("{}: {e}", path.display()))
    });
    if result.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    result.map(|()| path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn urls() {
        assert_eq!(
            search_url(" le grand meaulnes ", Some("fr")).unwrap(),
            "https://www.gutenberg.org/ebooks/search.opds/?query=le+grand+meaulnes+l.fr"
        );
        assert_eq!(
            search_url("Bjørn & co", None).unwrap(),
            "https://www.gutenberg.org/ebooks/search.opds/?query=Bj%C3%B8rn+%26+co"
        );
        assert!(search_url("  ", None).is_err());
        assert!(search_url("x", Some("French")).is_err());
        assert_eq!(epub_url(11), "https://www.gutenberg.org/ebooks/11.epub3.images");
    }

    #[test]
    fn results_from_opds() {
        let xml = r#"<feed><title>Books: meaulnes</title>
            <entry><id>https://www.gutenberg.org/ebooks/search.opds/?query=x&amp;sort_order=title</id>
            <title>Authors</title></entry>
            <entry><updated>2026</updated><id>https://www.gutenberg.org/ebooks/5781.opds</id>
            <title>Le grand Meaulnes (French)</title><content type="text">Alain-Fournier</content></entry>
            <entry><id>https://www.gutenberg.org/ebooks/79827.opds</id>
            <title>Tom &amp; Jerry</title></entry></feed>"#;
        assert_eq!(
            parse_results(xml),
            [
                Hit {
                    id: 5781,
                    title: "Le grand Meaulnes (French)".into(),
                    author: "Alain-Fournier".into()
                },
                Hit {
                    id: 79827,
                    title: "Tom & Jerry".into(),
                    author: String::new()
                },
            ]
        );
    }

    #[test]
    fn bare_titles() {
        assert_eq!(bare_title("Le grand Meaulnes (French)"), "Le grand Meaulnes");
        assert_eq!(
            bare_title("The wanderer (Le grand Meaulnes)"),
            "The wanderer (Le grand Meaulnes)"
        );
        assert_eq!(bare_title("Plain"), "Plain");
    }

    #[test]
    fn file_names() {
        assert_eq!(
            file_name("Le grand Meaulnes (French)", 5781),
            "le-grand-meaulnes-5781.epub"
        );
        assert_eq!(
            file_name("Alice's Adventures in Wonderland", 11),
            "alice-s-adventures-in-wonderland-11.epub"
        );
        // Only a one-word language is dropped, not a subtitle in brackets.
        assert_eq!(
            file_name("The wanderer :  (Le grand Meaulnes)", 1),
            "the-wanderer-le-grand-meaulnes-1.epub"
        );
        assert_eq!(file_name("Été (1, 2)", 7), "été-1-2-7.epub");
        assert_eq!(file_name("!!!", 3), "gutenberg-3.epub");
    }
}
