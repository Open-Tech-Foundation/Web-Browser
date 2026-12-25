//! How wide the columns of a table are: CSS Tables 3 §3.8 and §3.9. And how rows get
//! higher: §3.10.
//!
//! All sizes are in CSS pixels, and only become steps of a [`Length`] at the end.

use std::ops::Range;

use crate::Length;

/// A column.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Column {
    /// The least that its content fits in.
    pub least: f64,
    /// What it takes if there is room.
    pub most: f64,
    /// The part of the table that it wants, 1 being all. None is 0.
    pub part: f64,
    /// Whether the page gives it a length.
    pub is_fixed: bool,
    /// Whether a cell begins in it.
    pub has_cells: bool,
    /// What a cell of the first row adds to its part, if the content does not matter.
    pub more: f64,
}

/// What a cell in several columns needs.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Wide {
    pub columns: Range<usize>,
    pub least: f64,
    pub most: f64,
    pub part: f64,
    /// Whether the page gives it a width.
    pub is_fixed: bool,
}

/// Makes room for cells in several columns: those in fewer first, then from the first column
/// on. `gap` is between two columns.
pub(crate) fn widen(columns: &mut [Column], wide: &mut [Wide], gap: f64) {
    wide.sort_by_key(|cell| (cell.columns.len(), cell.columns.start));
    for cell in wide {
        let Some(columns) = columns.get_mut(cell.columns.clone()) else {
            continue;
        };
        let old = columns.to_vec();
        let count: f64 = old.iter().map(|_| 1.0).sum();
        let gaps = gap * (count - 1.0);

        // As if there were a table with these columns only.
        for (column, width) in columns.iter_mut().zip(share(&old, cell.least - gaps)) {
            column.least = column.least.max(width);
        }
        // Content does not make columns wider that have a length.
        if cell.is_fixed || old.iter().any(|column| !column.has_length()) {
            let widths = share_among(&old, cell.most - gaps, cell.is_fixed);
            for (column, width) in columns.iter_mut().zip(widths) {
                column.most = column.most.max(width);
            }
        }

        let part = cell.part - old.iter().map(|column| column.part).sum::<f64>();
        let open = || old.iter().filter(|column| column.part == 0.0);
        let all: f64 = open().map(|column| column.most).sum();
        let count: f64 = open().map(|_| 1.0).sum();
        for (column, was) in columns.iter_mut().zip(&old) {
            if part > 0.0 && was.part == 0.0 {
                let share = if all > 0.0 {
                    was.most / all
                } else {
                    1.0 / count
                };
                column.part = part * share;
            }
            column.most = column.most.max(column.least);
        }
    }
}

impl Column {
    /// A part of the table goes before a length.
    fn has_length(&self) -> bool {
        self.is_fixed && self.part == 0.0
    }
}

/// The parts of the table that columns want are no more than all of it.
pub(crate) fn limit_parts(columns: &mut [Column]) {
    let mut left = 1.0;
    for column in columns {
        column.part = column.part.min(left);
        left -= column.part;
    }
}

fn ratio(a: f64, b: f64) -> f64 {
    if b > 0.0 { a / b } else { 0.0 }
}

/// §3.9.3.2: gives columns what is left once they have all that they want. Those with a
/// length can be left out, unless there are no others.
fn spread(columns: &[Column], widths: &mut [f64], rest: f64, lengths_grow: bool) {
    if rest <= 0.0 {
        return;
    }
    let is_open = |column: &Column| !column.is_fixed && column.has_cells && column.part == 0.0;
    let rules: [&dyn Fn(&Column) -> f64; 6] = [
        &|column| if is_open(column) { column.most } else { 0.0 },
        &|column| f64::from(u8::from(is_open(column))),
        &|column| {
            if column.has_length() && lengths_grow {
                column.most
            } else {
                0.0
            }
        },
        &|column| column.part,
        &|column| f64::from(u8::from(column.has_cells)),
        &|_| 1.0,
    ];
    for weight in rules {
        let all: f64 = columns.iter().map(weight).sum();
        if all > 0.0 {
            for (width, column) in widths.iter_mut().zip(columns) {
                *width += rest * weight(column) / all;
            }
            return;
        }
    }
}

/// How wide the columns are together, at least and at most. For a table that is as wide as
/// they are, `keeps_parts` tells whether it gets so wide that they have the parts of it that
/// they want.
pub(crate) fn total(columns: &[Column], keeps_parts: bool) -> (f64, f64) {
    let least: f64 = columns.iter().map(|column| column.least).sum();
    let mut most: f64 = columns.iter().map(|column| column.most).sum();
    if keeps_parts {
        let (mut others, mut parts) = (0.0, 0.0);
        for column in columns {
            if column.part > 0.0 {
                most = most.max(column.most / column.part);
                parts += column.part;
            } else {
                others += column.most;
            }
        }
        if others > 0.0 && parts > 0.0 {
            // If nothing is left for them, there is no end to it.
            most = most.max(others / (1.0 - parts).max(1e-6));
        }
    }
    (least, most.max(least))
}

/// §3.9.3: how wide each column is if all together are this wide.
pub(crate) fn share(columns: &[Column], all: f64) -> Vec<f64> {
    share_among(columns, all, true)
}

fn share_among(columns: &[Column], all: f64, lengths_grow: bool) -> Vec<f64> {
    let of_part = |column: &Column| (column.part * all).max(column.least);
    let guess = |level: u8| -> Vec<f64> {
        let width = |column: &Column| {
            if column.part > 0.0 {
                if level > 0 {
                    of_part(column)
                } else {
                    column.least
                }
            } else if level > 2 || level > 1 && column.is_fixed {
                column.most
            } else {
                column.least
            }
        };
        columns.iter().map(width).collect()
    };
    let mut before = guess(0);
    let mut sum: f64 = before.iter().sum();
    for level in 1..4 {
        let next = guess(level);
        let next_sum: f64 = next.iter().sum();
        if all < next_sum {
            let share = ratio(all - sum, next_sum - sum).clamp(0.0, 1.0);
            let both = before.iter().zip(&next);
            return both.map(|(a, b)| a + (b - a) * share).collect();
        }
        (before, sum) = (next, next_sum);
    }
    spread(columns, &mut before, all - sum, lengths_grow);
    before
}

/// §3.9.3.1: the same if what is in the cells does not matter. `most` is the length that the
/// page gives a column.
pub(crate) fn share_fixed(columns: &[Column], all: f64) -> Vec<f64> {
    let fixed = |column: &Column| {
        if column.has_length() {
            column.most
        } else {
            0.0
        }
    };
    let lengths: f64 = columns.iter().map(fixed).sum();
    // Parts never take from lengths.
    let of_part = |column: &Column| column.part * all + column.more;
    let of_parts: f64 = columns.iter().map(of_part).sum();
    let share = if of_parts > 0.0 {
        ((all - lengths).max(0.0) / of_parts).min(1.0)
    } else {
        0.0
    };
    let mut widths: Vec<f64> = (columns.iter())
        .map(|column| fixed(column) + of_part(column) * share)
        .collect();
    let rest = all - widths.iter().sum::<f64>();
    let is_open = |column: &Column| f64::from(u8::from(!column.is_fixed && column.part == 0.0));
    let rules: [&dyn Fn(&Column) -> f64; 4] = [&is_open, &fixed, &|column| column.part, &|_| 1.0];
    for weight in rules {
        let sum: f64 = columns.iter().map(weight).sum();
        if sum > 0.0 && rest > 0.0 {
            for (width, column) in widths.iter_mut().zip(columns) {
                *width += rest * weight(column) / sum;
            }
            break;
        }
    }
    widths
}

/// Who the rows get higher for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum For {
    /// For a cell in all of them.
    Cell,
    /// For the group of rows, or the table, that they are in.
    Whole,
}

/// A row while it is worked out how high it is.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Row {
    pub height: f64,
    /// Whether the page gives it a length.
    pub is_fixed: bool,
    /// The part that it wants of what is around it, 1 being all. None is 0.
    pub part: f64,
    /// Whether a cell begins in it that goes on in the next one.
    pub has_wide: bool,
}

/// How much of what is left a row gets, compared with others.
type Weight<'a> = dyn Fn(usize, &Row) -> f64 + 'a;

/// §3.10.5: makes rows so high that they come to `all`. `known` is the height that parts are
/// of, if there is one. The standard leaves open which rows grow, so this is what browsers do
/// and Web Platform Tests expect.
pub(crate) fn grow(rows: &mut [Row], all: f64, known: Option<f64>, what: For) {
    let sum = |rows: &[Row]| rows.iter().map(|row| row.height).sum::<f64>();
    let mut rest = all - sum(rows);
    if rest <= 0.0 {
        return;
    }
    if let Some(known) = known {
        let wants = |row: &Row| (row.part * known - row.height).max(0.0);
        let wanted: f64 = rows.iter().map(wants).sum();
        if wanted > 0.0 {
            let share = (rest / wanted).min(1.0);
            for row in rows.iter_mut() {
                row.height += wants(row) * share;
            }
            rest = all - sum(rows);
        }
    }
    let is_open = |row: &Row| !row.is_fixed && (row.part == 0.0 || known.is_none());
    let one = |is: bool| f64::from(u8::from(is));
    let are_empty = rows.iter().all(|row| row.height == 0.0);
    let count = rows.len();
    let rules: [&Weight<'_>; 6] = [
        &|at, row| one(what == For::Cell && at > 0 && row.has_wide),
        &|_, row| if is_open(row) { row.height } else { 0.0 },
        &|at, _| one(what == For::Cell && are_empty && at.saturating_add(1) == count),
        &|_, row| one(what == For::Whole && is_open(row)),
        &|_, row| row.height,
        &|_, _| 1.0,
    ];
    for weight in rules {
        let weights: Vec<f64> = (rows.iter().enumerate())
            .map(|(at, row)| weight(at, row))
            .collect();
        let sum: f64 = weights.iter().sum();
        if sum > 0.0 && rest > 0.0 {
            for (row, weight) in rows.iter_mut().zip(weights) {
                row.height += rest * weight / sum;
            }
            return;
        }
    }
}

/// The sizes in steps, so that they add up to what they are together. What is whole steps
/// already stays, so that content still fits.
pub(crate) fn in_steps(sizes: &[f64]) -> Vec<Length> {
    let step = Length::STEP.to_px();
    // Less than any step, for what calculating lost.
    let floor = |size: f64| (size / step + 1e-4).floor() * step;
    let mut rest = sizes.iter().map(|size| size - floor(*size)).sum::<f64>() / step;
    let mut steps: Vec<Length> = sizes
        .iter()
        .map(|size| Length::from_px(floor(*size)))
        .collect();
    let mut order: Vec<(usize, f64)> = (sizes.iter().enumerate())
        .map(|(at, size)| (at, size - floor(*size)))
        .collect();
    order.sort_by(|a, b| b.1.total_cmp(&a.1));
    for (at, _) in order {
        if rest < 0.5 {
            break;
        }
        if let Some(size) = steps.get_mut(at) {
            *size += Length::STEP;
        }
        rest -= 1.0;
    }
    steps
}

#[cfg(test)]
mod tests {
    use super::*;

    fn open(least: f64, most: f64) -> Column {
        Column {
            least,
            most,
            has_cells: true,
            ..Column::default()
        }
    }

    fn fixed(size: f64) -> Column {
        Column {
            is_fixed: true,
            ..open(size, size)
        }
    }

    fn part(part: f64, size: f64) -> Column {
        Column {
            part,
            ..open(size, size)
        }
    }

    #[test]
    fn columns_get_between_least_and_most() {
        let columns = [open(10.0, 30.0), open(20.0, 80.0)];
        assert_eq!(share(&columns, 30.0), [10.0, 20.0]);
        assert_eq!(share(&columns, 70.0), [20.0, 50.0]);
        assert_eq!(share(&columns, 220.0), [60.0, 160.0]);
    }

    #[test]
    fn parts_go_before_lengths_and_these_before_the_others() {
        let columns = [part(0.5, 10.0), fixed(30.0), open(20.0, 100.0)];
        assert_eq!(share(&columns, 60.0), [10.0, 30.0, 20.0]);
        assert_eq!(share(&columns, 120.0), [60.0, 30.0, 30.0]);
        assert_eq!(share(&columns, 400.0), [200.0, 30.0, 170.0]);
    }

    #[test]
    fn a_table_is_so_wide_that_parts_come_out() {
        let columns = [part(0.1, 40.0), open(30.0, 30.0)];
        assert_eq!(total(&columns, true), (70.0, 400.0));
        assert_eq!(total(&columns, false), (70.0, 70.0));
        let mut columns = [part(0.8, 10.0), part(0.8, 10.0)];
        limit_parts(&mut columns);
        assert!((columns[1].part - 0.2).abs() < 1e-9);
    }

    #[test]
    fn wide_cells_make_columns_wider() {
        let mut columns = [open(10.0, 10.0), open(30.0, 30.0)];
        let cell = |least, most, part| Wide {
            columns: 0..2,
            least,
            most,
            part,
            is_fixed: false,
        };
        widen(&mut columns, &mut [cell(85.0, 125.0, 0.0)], 5.0);
        assert_eq!((columns[0].least, columns[1].least), (20.0, 60.0));
        assert_eq!((columns[0].most, columns[1].most), (30.0, 90.0));
        // Of a part they get what the others have not.
        let mut columns = [part(0.2, 10.0), open(30.0, 30.0)];
        widen(&mut columns, &mut [cell(0.0, 0.0, 0.5)], 0.0);
        assert!((columns[1].part - 0.3).abs() < 1e-9);
    }

    #[test]
    fn fixed_ones_do_not_look_at_content() {
        let columns = [fixed(20.0), part(0.5, 90.0), open(50.0, 90.0)];
        assert_eq!(share_fixed(&columns, 200.0), [20.0, 100.0, 80.0]);
        let columns = [fixed(20.0), fixed(10.0), part(0.1, 0.0)];
        assert_eq!(share_fixed(&columns, 300.0), [180.0, 90.0, 30.0]);
        let columns = [fixed(60.0), part(0.5, 0.0), part(0.5, 0.0)];
        assert_eq!(share_fixed(&columns, 100.0), [60.0, 20.0, 20.0]);
    }

    #[test]
    fn rows_grow_by_what_they_are() {
        let heights = |rows: &[(f64, bool, f64, bool)], all, known, what| {
            let mut rows: Vec<Row> = (rows.iter())
                .map(|&(height, is_fixed, part, has_wide)| Row {
                    height,
                    is_fixed,
                    part,
                    has_wide,
                })
                .collect();
            grow(&mut rows, all, known, what);
            rows.iter().map(|row| row.height).collect::<Vec<_>>()
        };
        let row = |height| (height, false, 0.0, false);
        let fixed = |height| (height, true, 0.0, false);
        for what in [For::Cell, For::Whole] {
            assert_eq!(
                heights(&[row(10.0), row(30.0)], 80.0, None, what),
                [20.0, 60.0]
            );
            assert_eq!(
                heights(&[fixed(10.0), row(30.0)], 80.0, None, what),
                [10.0, 70.0]
            );
            assert_eq!(
                heights(&[fixed(10.0), fixed(30.0)], 80.0, None, what),
                [20.0, 60.0]
            );
            // Never lower.
            assert_eq!(
                heights(&[row(10.0), row(30.0)], 20.0, None, what),
                [10.0, 30.0]
            );
        }
        // Parts count only if it is known of what.
        let rows = [(10.0, false, 0.5, false), row(10.0)];
        assert_eq!(heights(&rows, 80.0, Some(80.0), For::Whole), [40.0, 40.0]);
        assert_eq!(heights(&rows, 100.0, None, For::Whole), [50.0, 50.0]);
        // Empty ones.
        assert_eq!(
            heights(&[row(0.0), row(0.0)], 80.0, None, For::Cell),
            [0.0, 80.0]
        );
        assert_eq!(
            heights(&[row(0.0), row(0.0)], 80.0, None, For::Whole),
            [40.0, 40.0]
        );
        // Those in which another cell of several rows begins go first, but not the first.
        let wide = (0.0, false, 0.0, true);
        assert_eq!(
            heights(&[wide, wide, row(20.0)], 80.0, None, For::Cell),
            [0.0, 60.0, 20.0]
        );
    }

    #[test]
    fn steps_add_up() {
        let third = 100.0 / 3.0;
        let all: Length = in_steps(&[third; 3])
            .into_iter()
            .fold(Length::ZERO, |a, b| a + b);
        assert_eq!(all, Length::from_px(100.0));
        // One that is whole keeps what it has, whatever is before it.
        let sizes = in_steps(&[10.01, 20.015625, 10.01]);
        assert_eq!(sizes[1].to_px(), 20.015625);
    }
}
