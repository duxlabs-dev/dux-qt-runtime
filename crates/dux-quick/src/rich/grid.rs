//! How wide a table's columns are, as recorded from Qt.

use super::{Length, Table};

/// What `QFixed` counts in.
const UNIT: f64 = 1.0 / 64.0;

/// Room for all cells and what is around them.
pub(super) struct Frame {
    /// Left of the first column and above the first row, without padding.
    pub first: [f64; 2],
    /// Between two columns or rows.
    pub gap: f64,
    /// Right of the last column and below the last row.
    pub last: f64,
}

impl Frame {
    pub fn new(t: &Table) -> Self {
        let b = t.border;
        if !t.collapse {
            let side = 2.0 * b + t.spacing;
            return Self { first: [side; 2], gap: side, last: side };
        }
        if b == 0.0 {
            return Self { first: [0.0; 2], gap: 0.0, last: 0.0 };
        }
        let side = 2.0 * b + 0.5;
        Self { first: [side, 2.5 * b], gap: 1.0, last: side }
    }

    /// What of a table's width isn't its columns'.
    pub fn across(&self, columns: usize) -> f64 {
        self.first[0] + self.gap * columns.saturating_sub(1) as f64 + self.last
    }
}

/// `sizes` are the least and the natural width of each column, `room` what the table may take.
pub(super) fn columns(t: &Table, f: &Frame, sizes: &[[f64; 2]], room: Option<f64>) -> Vec<f64> {
    let across = f.across(sizes.len());
    let given = match (t.width, room) {
        (Some(Length::Pixels(n)), _) => Some(n),
        (Some(Length::Part(n)), Some(w)) => Some(n * w),
        _ => None,
    };
    let is_free = |i: usize| t.columns.get(i).is_none_or(Option::is_none);
    let mut widths = match room {
        None => {
            let natural = sizes.iter().enumerate().map(|(i, s)| match t.columns.get(i) {
                Some(Some(Length::Pixels(n))) => n.max(s[1]),
                _ => s[1],
            });
            natural.collect()
        }
        Some(room) => fitted(t, sizes, given.unwrap_or(room) - across),
    };
    // A table that asks for more gives it to the columns that don't.
    if let Some(w) = given {
        let more = w - across - widths.iter().sum::<f64>();
        let free = (0..widths.len()).filter(|i| is_free(*i)).count();
        if more > 0.0 {
            widths.iter_mut().enumerate().filter(|(i, _)| is_free(*i)).for_each(|(_, w)| *w += more / free as f64);
        }
    }
    // What rounding one gives or takes, the next makes good.
    let mut over = 0.0;
    for w in &mut widths {
        let whole = (*w - over + 0.5).floor();
        over = whole - *w;
        *w = whole;
    }
    widths
}

fn fitted(t: &Table, sizes: &[[f64; 2]], room: f64) -> Vec<f64> {
    let wanted = |i: usize| t.columns.get(i).copied().flatten();
    let mut widths: Vec<f64> = sizes.iter().map(|s| s[0]).collect();
    let mut left = room;
    for (i, w) in widths.iter_mut().enumerate() {
        match wanted(i) {
            Some(Length::Pixels(n)) => {
                *w = w.max(n);
                left -= *w;
            }
            None => left -= *w,
            Some(Length::Part(_)) => {}
        }
    }
    for i in 0..widths.len() {
        let Some(Length::Part(n)) = wanted(i) else { continue };
        // Qt counts the free columns after it a second time.
        let after: f64 =
            (i + 1..sizes.len()).filter(|j| !matches!(wanted(*j), Some(Length::Pixels(_)))).map(|j| sizes[j][0]).sum();
        widths[i] = (n * room).min(left - after).max(sizes[i][0]);
        left -= widths[i];
    }
    let mut open: Vec<usize> = (0..widths.len()).filter(|i| wanted(*i).is_none()).collect();
    let mut capped = false;
    while left > 0.0 && !open.is_empty() {
        let share = left / open.len() as f64;
        let before = open.len();
        open.retain(|i| {
            let more = sizes[*i][1] - widths[*i];
            if more <= share {
                widths[*i] = sizes[*i][1].ceil();
                left -= more;
            }
            more > share
        });
        if open.len() == before {
            open.iter().for_each(|i| widths[*i] += share);
            if capped {
                // Once a column has all it wants, the division leaves the first a little less than its half.
                widths[open[0]] -= UNIT;
            }
            break;
        }
        capped = true;
    }
    widths
}
