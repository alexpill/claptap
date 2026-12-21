//! Graph math for the results charts: round axis ticks, data → column mapping and the error
//! strip under the graph. `ui.rs` only draws what these return; unit-tested here.

/// A round step (1, 2 or 5 × 10^k) that splits `range` into about `ticks` parts.
pub fn nice_step(range: f64, ticks: usize) -> f64 {
    let raw = range.max(f64::EPSILON) / ticks.max(1) as f64;
    let magnitude = 10f64.powf(raw.log10().floor());
    let step = [1.0, 2.0, 5.0, 10.0]
        .into_iter()
        .map(|m| m * magnitude)
        .find(|&s| s >= raw)
        .unwrap_or(10.0 * magnitude);
    // Keep decimals readable: 0.1 steps at the finest.
    step.max(0.1)
}

/// Decimals needed to print multiples of `step` exactly.
fn decimals(step: f64) -> usize {
    if step >= 1.0 {
        0
    } else if step >= 0.1 - 1e-9 && (step * 10.0 - (step * 10.0).round()).abs() < 1e-9 {
        1
    } else {
        2
    }
}

/// The y axis from 0: its top (a multiple of a round step at or above `max`) and the labels of
/// every step, bottom first, for `Chart`'s evenly spaced labels.
pub fn y_axis(max: f64, ticks: usize) -> (f64, Vec<String>) {
    let max = max.max(1.0);
    let step = nice_step(max, ticks);
    let count = (max / step).ceil().max(1.0) as usize;
    let top = step * count as f64;
    let precision = decimals(step);
    let labels = (0..=count)
        .map(|i| format!("{:.precision$}", step * i as f64))
        .collect();
    (top, labels)
}

/// The column (from 0) of `x` on a graph `width` columns wide spanning `min..=max`.
pub fn column(x: f64, min: f64, max: f64, width: u16) -> u16 {
    if width <= 1 || max <= min {
        return 0;
    }
    let ratio = ((x - min) / (max - min)).clamp(0.0, 1.0);
    (ratio * f64::from(width - 1)).round() as u16
}

/// Labelled ticks under a graph of `width` columns for x from 1 to `max`: round values (and 1),
/// each at its column, dropping any that would touch the previous label.
pub fn x_ticks(max: f64, width: u16) -> Vec<(u16, String)> {
    let max = max.max(2.0);
    // About one label every 8 columns.
    let step = nice_step(max - 1.0, (usize::from(width) / 8).max(1)).max(1.0);
    let mut values = vec![1.0];
    let mut v = step;
    while v <= max + 1e-9 {
        if v > 1.0 {
            values.push(v);
        }
        v += step;
    }
    let mut ticks: Vec<(u16, String)> = Vec::new();
    // Free column after the last label placed.
    let mut free = 0u16;
    for value in values {
        let label = format!("{value:.0}");
        let col = column(value, 1.0, max, width);
        let len = label.chars().count() as u16;
        let start = col.saturating_sub(len / 2).min(width.saturating_sub(len));
        if !ticks.is_empty() && start <= free {
            continue;
        }
        free = start + len;
        ticks.push((start, label));
    }
    ticks
}

/// Errors per column of a graph `width` columns wide, from errors per second (second 1 first),
/// for x from 1 to `max`.
pub fn error_columns(errors: &[u32], max: f64, width: u16) -> Vec<u32> {
    let mut cols = vec![0; usize::from(width)];
    for (i, &count) in errors.iter().enumerate() {
        if count == 0 || cols.is_empty() {
            continue;
        }
        let col = usize::from(column((i + 1) as f64, 1.0, max.max(2.0), width));
        cols[col] += count;
    }
    cols
}

/// The bar drawn for a column with `count` errors: taller with more errors, blank for none.
pub fn error_bar(count: u32) -> char {
    match count {
        0 => ' ',
        1 => '▂',
        2 => '▄',
        3 => '▆',
        _ => '█',
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn steps_are_round() {
        assert_eq!(nice_step(140.0, 4), 50.0);
        assert_eq!(nice_step(100.0, 5), 20.0);
        assert_eq!(nice_step(61.0, 12), 10.0);
        assert_eq!(nice_step(61.0, 6), 20.0);
        assert_eq!(nice_step(9.0, 4), 5.0);
        assert_eq!(nice_step(2.4, 4), 1.0);
        assert_eq!(nice_step(0.3, 4), 0.1);
    }

    #[test]
    fn y_axis_ends_on_a_round_value_above_the_data() {
        assert_eq!(
            y_axis(138.0, 4),
            (
                150.0,
                vec!["0", "50", "100", "150"]
                    .into_iter()
                    .map(String::from)
                    .collect()
            )
        );
        assert_eq!(y_axis(150.0, 4).0, 150.0, "a max on a step stays");
        let (top, labels) = y_axis(78.0, 3);
        assert_eq!(top, 100.0);
        assert_eq!(labels, ["0", "50", "100"]);
        let (top, labels) = y_axis(2.3, 4);
        assert_eq!(top, 3.0);
        assert_eq!(labels, ["0", "1", "2", "3"]);
        assert_eq!(y_axis(0.0, 4).0, 1.0, "an empty graph still has an axis");
    }

    #[test]
    fn columns_span_the_width() {
        assert_eq!(column(1.0, 1.0, 62.0, 100), 0);
        assert_eq!(column(62.0, 1.0, 62.0, 100), 99);
        assert_eq!(column(31.5, 1.0, 62.0, 100), 50);
        assert_eq!(column(5.0, 1.0, 1.0, 100), 0, "empty range");
        assert_eq!(column(5.0, 1.0, 10.0, 1), 0);
    }

    #[test]
    fn x_ticks_are_round_and_never_touch() {
        let ticks = x_ticks(62.0, 100);
        let labels: Vec<&str> = ticks.iter().map(|(_, l)| l.as_str()).collect();
        assert_eq!(labels, ["1", "10", "20", "30", "40", "50", "60"]);
        assert_eq!(ticks[0].0, 0);
        // "60" centred on its column (59 / 61 × 99 = 95.8 → 96), so it starts at 95.
        assert_eq!(ticks[6].0, 95);
        for pair in ticks.windows(2) {
            let end = pair[0].0 + pair[0].1.len() as u16;
            assert!(pair[1].0 > end, "a gap between {pair:?}");
        }
        let short = x_ticks(5.0, 60);
        let labels: Vec<&str> = short.iter().map(|(_, l)| l.as_str()).collect();
        assert_eq!(labels, ["1", "2", "3", "4", "5"]);
        let narrow = x_ticks(62.0, 20);
        assert!(narrow.len() <= 4, "few labels on a narrow graph: {narrow:?}");
        assert!(narrow.iter().all(|(col, l)| col + l.len() as u16 <= 20));
    }

    #[test]
    fn errors_land_in_their_columns() {
        // Seconds 1 and 3 of 3, on 5 columns: columns 0 and 4.
        assert_eq!(error_columns(&[1, 0, 2], 3.0, 5), [1, 0, 0, 0, 2]);
        // More seconds than columns: counts add up.
        assert_eq!(error_columns(&[1, 1, 1, 1], 4.0, 2), [2, 2]);
        assert_eq!(error_columns(&[1], 1.0, 0), Vec::<u32>::new());
        assert_eq!(error_bar(0), ' ');
        assert_eq!(error_bar(2), '▄');
        assert_eq!(error_bar(9), '█');
    }
}
