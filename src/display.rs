//! Display settings logic: word wrapping, the visible window of lines, caret styles and the
//! big digits font. `ui.rs` only colors and places what these return.

use std::ops::Range;

use serde::Deserialize;

/// How the typing position is shown.
#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum Caret {
    /// The next character in reversed video.
    #[default]
    Block,
    /// The terminal's own cursor as a thin bar before the next character (its color is the terminal's).
    Bar,
    /// The next character underlined in the accent color.
    Underline,
}

impl Caret {
    pub const ALL: [Caret; 3] = [Caret::Block, Caret::Bar, Caret::Underline];

    /// The config file spelling.
    pub fn name(self) -> &'static str {
        match self {
            Caret::Block => "block",
            Caret::Bar => "bar",
            Caret::Underline => "underline",
        }
    }
}

/// Splits words of the given lengths into lines of at most `width` columns, each word followed
/// by a space. Returns the word indices on each line; a word longer than `width` gets a line
/// of its own, and each word in `breaks` (sorted, a paragraph start) starts a new line.
pub fn wrap(lens: &[usize], width: usize, breaks: &[usize]) -> Vec<Range<usize>> {
    let mut lines = Vec::new();
    let (mut start, mut col) = (0, 0);
    for (i, len) in lens.iter().enumerate() {
        if col > 0 && (col + len > width || breaks.binary_search(&i).is_ok()) {
            lines.push(start..i);
            (start, col) = (i, 0);
        }
        col += len + 1;
    }
    lines.push(start..lens.len());
    lines
}

/// The line holding word `word`.
pub fn line_of(lines: &[Range<usize>], word: usize) -> usize {
    lines
        .iter()
        .position(|l| l.contains(&word))
        .unwrap_or(lines.len().saturating_sub(1))
}

/// First line to show so the cursor's line stays visible: one line of context above it
/// when at least 3 lines are shown, and the window never runs past the last line.
pub fn first_visible(cursor_line: usize, total: usize, visible: usize) -> usize {
    let above = usize::from(visible >= 3);
    cursor_line
        .saturating_sub(above)
        .min(total.saturating_sub(visible))
}

/// Rows taken by `lines` lines of words with `spacing` blank rows between them.
pub fn rows(lines: usize, spacing: usize) -> usize {
    (lines + lines.saturating_sub(1) * spacing).max(1)
}

/// Lines of words that fit in `available` rows: `wanted` if possible, never less than one.
pub fn fit_lines(wanted: usize, spacing: usize, available: usize) -> usize {
    (1..=wanted.max(1))
        .rev()
        .find(|&n| rows(n, spacing) <= available)
        .unwrap_or(1)
}

/// Height of the big digits.
pub const BIG_HEIGHT: usize = 5;

/// tty-clock style glyphs, 3×5 pixels (`:` is 1 wide); each pixel is two columns wide.
fn glyph(c: char) -> Option<[&'static str; BIG_HEIGHT]> {
    Some(match c {
        '0' => ["###", "#.#", "#.#", "#.#", "###"],
        '1' => ["..#", "..#", "..#", "..#", "..#"],
        '2' => ["###", "..#", "###", "#..", "###"],
        '3' => ["###", "..#", "###", "..#", "###"],
        '4' => ["#.#", "#.#", "###", "..#", "..#"],
        '5' => ["###", "#..", "###", "..#", "###"],
        '6' => ["###", "#..", "###", "#.#", "###"],
        '7' => ["###", "..#", "..#", "..#", "..#"],
        '8' => ["###", "#.#", "###", "#.#", "###"],
        '9' => ["###", "#.#", "###", "..#", "###"],
        ':' => [".", "#", ".", "#", "."],
        '/' => ["..#", "..#", ".#.", "#..", "#.."],
        _ => return None,
    })
}

/// `text` in big digits, one string per row, or `None` if it has a character without a glyph.
/// Glyphs are separated by one blank pixel.
pub fn big(text: &str) -> Option<[String; BIG_HEIGHT]> {
    let glyphs: Vec<_> = text.chars().map(glyph).collect::<Option<_>>()?;
    Some(std::array::from_fn(|row| {
        glyphs
            .iter()
            .map(|g| {
                g[row]
                    .chars()
                    .map(|p| if p == '#' { "██" } else { "  " })
                    .collect::<String>()
            })
            .collect::<Vec<_>>()
            .join("  ")
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wrap_fills_lines_up_to_width() {
        // "abc de fghi" is 11 columns: with width 10, "fghi" goes to the next line.
        assert_eq!(wrap(&[3, 2, 4, 1], 10, &[]), vec![0..2, 2..4]);
        // A word ending exactly at the width fits; its space may overflow.
        assert_eq!(wrap(&[4, 5], 10, &[]), vec![0..2]);
        // A word wider than the line gets a line of its own.
        assert_eq!(wrap(&[2, 12, 2], 10, &[]), vec![0..1, 1..2, 2..3]);
        assert_eq!(wrap(&[], 10, &[]), vec![0..0]);
        // Paragraph starts begin a line; a break on the first word or past the end changes nothing.
        assert_eq!(wrap(&[1, 1, 1, 1], 10, &[0, 2, 9]), vec![0..2, 2..4]);
    }

    #[test]
    fn cursor_line_and_window() {
        let lines = wrap(&[3; 12], 8, &[]); // two words per line, six lines
        assert_eq!(lines.len(), 6);
        assert_eq!(line_of(&lines, 0), 0);
        assert_eq!(line_of(&lines, 5), 2);
        // 3 lines: one line of context above the cursor.
        assert_eq!(first_visible(0, 6, 3), 0);
        assert_eq!(first_visible(2, 6, 3), 1);
        assert_eq!(first_visible(5, 6, 3), 3);
        // 1 or 2 lines: the cursor's line is the first one shown.
        assert_eq!(first_visible(2, 6, 1), 2);
        assert_eq!(first_visible(2, 6, 2), 2);
        assert_eq!(first_visible(5, 6, 2), 4);
        // More lines than there are words.
        assert_eq!(first_visible(1, 2, 5), 0);
    }

    #[test]
    fn rows_with_spacing_and_fitting() {
        assert_eq!(rows(3, 0), 3);
        assert_eq!(rows(3, 1), 5);
        assert_eq!(rows(3, 2), 7);
        assert_eq!(rows(1, 2), 1);
        assert_eq!(fit_lines(3, 1, 10), 3);
        assert_eq!(fit_lines(5, 1, 7), 4);
        assert_eq!(fit_lines(5, 2, 3), 1);
        assert_eq!(fit_lines(3, 0, 0), 1);
    }

    fn big_width(text: &str) -> usize {
        big(text).map_or(0, |rows| rows[0].chars().count())
    }

    #[test]
    fn big_digits_font() {
        let rows = big("10").unwrap();
        assert_eq!(rows[0], "    ██  ██████");
        assert_eq!(rows[1], "    ██  ██  ██");
        assert_eq!(rows[4], "    ██  ██████");
        assert!(rows.iter().all(|r| r.chars().count() == 14));
        assert_eq!(big_width("10"), 14);
        assert_eq!(big_width("1:05"), 6 + 2 + 2 + 2 + 6 + 2 + 6);
        assert_eq!(big_width("12/25"), 5 * 6 + 4 * 2);
        for c in "0123456789:/".chars() {
            assert!(big(&c.to_string()).is_some(), "{c}");
        }
        assert!(big("1.5").is_none());
        assert_eq!(big_width("%"), 0);
        assert_eq!(big(""), Some(Default::default()));
    }
}
