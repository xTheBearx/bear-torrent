//! Snapshot only the visible progress rows in the default download list.

use super::{Item, Progress, Table};

// In the default order the item slice is already in reverse display order.
// Snapshot progress only for rows the scroll area asks us to draw.
pub(super) enum Rows<'a> {
    NewestFirst(&'a [Item]),
    Ordered(Vec<(u64, Progress)>),
}

impl<'a> Rows<'a> {
    pub(super) fn new(table: &Table, items: &'a [Item]) -> Self {
        if table.sort.is_none() && table.filter.trim().is_empty() {
            Self::NewestFirst(items)
        } else {
            Self::Ordered(table.order(items))
        }
    }

    pub(super) fn ids(&self) -> Vec<u64> {
        match self {
            Self::NewestFirst(items) => {
                items.iter().rev().map(|i| i.id).collect()
            }
            Self::Ordered(rows) => rows.iter().map(|r| r.0).collect(),
        }
    }

    pub(super) fn visit(
        &self,
        range: std::ops::Range<usize>,
        mut draw: impl FnMut(u64, &Progress),
    ) {
        match self {
            Self::NewestFirst(items) => {
                let visible =
                    items.len() - range.end..items.len() - range.start;
                for item in items[visible].iter().rev() {
                    draw(item.id, &item.progress());
                }
            }
            Self::Ordered(rows) => {
                for (id, progress) in &rows[range] {
                    draw(*id, progress);
                }
            }
        }
    }
}
