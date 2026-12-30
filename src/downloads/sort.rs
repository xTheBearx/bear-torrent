//! Stable, full-precision sorting independent of selection and layout.

use super::{
    activity_text,
    presentation::{completion, row_speed},
    title,
};
use crate::transfer::Progress;
use std::cmp::{Ordering, Reverse};

#[derive(Clone, Copy, PartialEq, Debug)]
pub(super) enum Column {
    Name,
    Size,
    Done,
    State,
    Speed,
}

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Direction {
    Ascending,
    Descending,
}

/// Compare ratios before rounding. Even one missing byte must sort before 100%.
pub(super) fn compare_done(a: &Progress, b: &Progress) -> Ordering {
    match (completion(a), completion(b)) {
        (Some((done_a, size_a)), Some((done_b, size_b))) => {
            let left = u128::from(done_a) * u128::from(size_b);
            let right = u128::from(done_b) * u128::from(size_a);
            left.cmp(&right)
        }
        (None, Some(_)) => Ordering::Less,
        (Some(_), None) => Ordering::Greater,
        (None, None) => Ordering::Equal,
    }
}

// Format a title or state at most once per row, even when many rows tie.
fn text(
    rows: &mut [(u64, Progress)],
    direction: Direction,
    key: fn(&Progress) -> String,
) {
    match direction {
        Direction::Ascending => rows.sort_by_cached_key(|(_, p)| key(p)),
        Direction::Descending => {
            rows.sort_by_cached_key(|(_, p)| Reverse(key(p)))
        }
    }
}

pub(super) fn sort_rows(
    rows: &mut [(u64, Progress)],
    column: Column,
    direction: Direction,
) {
    let numeric =
        |rows: &mut [(u64, Progress)],
         compare: fn(&Progress, &Progress) -> Ordering| {
            rows.sort_by(|(_, a), (_, b)| match direction {
                Direction::Ascending => compare(a, b),
                Direction::Descending => compare(b, a),
            });
        };
    match column {
        Column::Name => text(rows, direction, |p| title(p).to_lowercase()),
        Column::State => text(rows, direction, activity_text),
        Column::Size => numeric(rows, |a, b| a.total.cmp(&b.total)),
        Column::Done => numeric(rows, compare_done),
        Column::Speed => numeric(rows, |a, b| {
            row_speed(a)
                .unwrap_or(-1.)
                .total_cmp(&row_speed(b).unwrap_or(-1.))
        }),
    }
}
