//! Command palette (`:` in normal mode): fuzzy matching and the list state, independent of
//! what the commands do (see `app.rs`).

/// How well `query` matches `text`: `None` unless every query character appears in order
/// (ignoring case and spaces); higher is better. Matches at word starts and runs of consecutive
/// letters score more, so `thm` finds `theme` and `lw` finds `line_width`.
pub fn score(query: &str, text: &str) -> Option<i32> {
    let text: Vec<char> = text.chars().flat_map(char::to_lowercase).collect();
    let mut score = 0;
    let mut at = 0;
    let mut prev_match: Option<usize> = None;
    for q in query
        .chars()
        .filter(|c| !c.is_whitespace())
        .flat_map(char::to_lowercase)
    {
        let i = at + text[at..].iter().position(|&c| c == q)?;
        let word_start = i == 0 || !text[i - 1].is_alphanumeric();
        score += 1;
        if word_start {
            score += 8;
        }
        if prev_match.is_some_and(|p| p + 1 == i) {
            score += 5;
        }
        // Skipped letters cost a little, so tighter matches win.
        score -= (i - at).min(5) as i32;
        prev_match = Some(i);
        at = i + 1;
    }
    // Typing the start of a label exactly beats any scattered match.
    let query: String = query.trim().chars().flat_map(char::to_lowercase).collect();
    if !query.is_empty() && text.iter().collect::<String>().starts_with(&query) {
        score += 20;
    }
    Some(score)
}

/// Indexes of `labels` matching `query`, best first; all of them in order for an empty query.
pub fn filter<S: AsRef<str>>(labels: &[S], query: &str) -> Vec<usize> {
    let mut hits: Vec<(usize, i32)> = labels
        .iter()
        .enumerate()
        .filter_map(|(i, l)| Some((i, score(query, l.as_ref())?)))
        .collect();
    // Stable: equal scores keep the list order.
    hits.sort_by_key(|&(_, s)| std::cmp::Reverse(s));
    hits.into_iter().map(|(i, _)| i).collect()
}

/// `labels` with the recently used ones first (most recent first), for an empty query.
pub fn recent_first<S: AsRef<str>>(labels: &[S], recent: &[String]) -> Vec<usize> {
    let mut order: Vec<usize> = recent
        .iter()
        .filter_map(|r| labels.iter().position(|l| l.as_ref() == r))
        .collect();
    let rest: Vec<usize> = (0..labels.len()).filter(|i| !order.contains(i)).collect();
    order.extend(rest);
    order
}

/// Remembers `label` as the most recent command, keeping `max` of them.
pub fn remember(recent: &mut Vec<String>, label: &str, max: usize) {
    recent.retain(|r| r != label);
    recent.insert(0, label.to_string());
    recent.truncate(max);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn subsequence_or_nothing() {
        assert!(score("thm", "theme").is_some());
        assert!(score("THEME", "theme…").is_some());
        assert!(score("mode words", "mode words").is_some());
        assert_eq!(score("x", "theme"), None);
        assert_eq!(score("emht", "theme"), None, "order matters");
        assert_eq!(score("", "anything"), Some(0));
    }

    #[test]
    fn word_starts_and_runs_rank_first() {
        let labels = ["line_spacing…", "lines…", "line_width…", "live_stats"];
        assert_eq!(filter(&labels, "lw")[0], 2);
        assert_eq!(filter(&labels, "ls")[0], 0);
        assert_eq!(filter(&labels, "lines")[0], 1);
        let labels = ["restart", "theme…", "mode stratagem"];
        assert_eq!(filter(&labels, "th"), [1]);
        assert_eq!(filter(&labels, "t"), [1, 0, 2], "prefix first, then closest");
        assert_eq!(filter(&labels, ""), [0, 1, 2]);
    }

    #[test]
    fn recent_commands() {
        let labels = ["a", "b", "c", "d"];
        let mut recent = Vec::new();
        remember(&mut recent, "c", 2);
        remember(&mut recent, "a", 2);
        remember(&mut recent, "c", 2);
        remember(&mut recent, "gone", 2);
        assert_eq!(recent, ["gone", "c"]);
        assert_eq!(recent_first(&labels, &recent), [2, 0, 1, 3]);
    }
}
