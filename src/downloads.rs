//! Download list state. This module does not require a window or input events.

mod actions;
mod details;
mod presentation;
mod rows;
mod sort;
mod table;

pub use actions::{can_pause, Ask, Offers};
pub use details::details;
pub use presentation::{activity_text, title};

use crate::{list::Item, transfer::Progress};
pub use sort::Column;
use sort::{sort_rows, Direction};
use std::collections::{BTreeSet, HashSet};

pub struct Table {
    selected: BTreeSet<u64>,
    /// Where a selection with Shift begins, and where it ends.
    anchor: Option<u64>,
    cursor: Option<u64>,
    /// Default to newest first and keep that order when sort keys tie.
    sort: Option<(Column, Direction)>,
    pub filter: String,
    /// Of every column but the first, which takes the rest.
    widths: [f32; 4],
    /// The cursor moved, and must be in sight.
    follow: bool,
}

impl Default for Table {
    fn default() -> Self {
        Self {
            selected: BTreeSet::new(),
            anchor: None,
            cursor: None,
            sort: None,
            filter: String::new(),
            widths: [80., 136., 170., 100.],
            follow: false,
        }
    }
}

fn matches_filter(p: &Progress, filter: &str) -> bool {
    filter.is_empty() || title(p).to_lowercase().contains(filter)
}

impl Table {
    /// Toolbar and keyboard commands can run before the next table draw.
    /// Check visibility here too, including while a title is still changing.
    pub fn selection(&self) -> impl Fn(&Item) -> bool + '_ {
        let filter = self.filter.trim().to_lowercase();
        move |item| {
            self.selected.contains(&item.id)
                && (filter.is_empty()
                    || matches_filter(&item.progress(), &filter))
        }
    }

    /// The downloads to show, in their order.
    fn order(&self, items: &[Item]) -> Vec<(u64, Progress)> {
        let filter = self.filter.trim().to_lowercase();
        let all = items.iter().rev().map(|i| (i.id, i.progress()));
        let mut all: Vec<_> =
            all.filter(|(_, p)| matches_filter(p, &filter)).collect();
        if let Some((column, direction)) = self.sort {
            sort_rows(&mut all, column, direction);
        }
        all
    }

    fn cycle_sort(&mut self, column: Column) {
        self.sort = match self.sort {
            Some((current, Direction::Ascending)) if current == column => {
                Some((column, Direction::Descending))
            }
            Some((current, Direction::Descending)) if current == column => None,
            _ => Some((column, Direction::Ascending)),
        };
    }

    pub fn sorted_by(&self) -> Option<Column> {
        self.sort.map(|(column, _)| column)
    }

    /// As a click on the column's title.
    pub fn sort_by(&mut self, column: Column) {
        self.cycle_sort(column);
    }

    pub fn select(&mut self, id: u64) {
        self.selected = BTreeSet::from([id]);
        (self.anchor, self.cursor) = (Some(id), Some(id));
        self.follow = true;
    }

    pub fn select_all(&mut self, items: &[Item]) {
        let filter = self.filter.trim().to_lowercase();
        self.selected = items
            .iter()
            .filter(|item| {
                filter.is_empty() || matches_filter(&item.progress(), &filter)
            })
            .map(|item| item.id)
            .collect();
    }

    /// Forget hidden rows so that clearing a filter cannot bring a stale
    /// selection or Shift anchor back into a later command.
    fn retain_visible(&mut self, ids: &[u64]) {
        if self.selected.is_empty()
            && self.cursor.is_none()
            && self.anchor.is_none()
        {
            return;
        }
        let visible: HashSet<_> = ids.iter().copied().collect();
        self.selected.retain(|id| visible.contains(id));
        self.anchor = self.anchor.filter(|id| visible.contains(id));
        self.cursor = self.cursor.filter(|id| visible.contains(id));
        if self.cursor.is_none() {
            self.follow = false;
        }
    }

    fn clear_selection(&mut self) {
        self.selected.clear();
        self.anchor = None;
        self.cursor = None;
        self.follow = false;
    }

    /// A click or a key goes to this one.
    fn go(&mut self, id: u64, ids: &[u64], extend: bool, toggle: bool) {
        let at = |id: Option<u64>| ids.iter().position(|i| Some(*i) == id);
        if let (true, Some(from), Some(to)) =
            (extend, at(self.anchor), at(Some(id)))
        {
            self.selected =
                ids[from.min(to)..=from.max(to)].iter().copied().collect();
        } else if toggle {
            if !self.selected.remove(&id) {
                self.selected.insert(id);
            }
            self.anchor = Some(id);
        } else {
            self.selected = BTreeSet::from([id]);
            self.anchor = Some(id);
        }
        self.cursor = Some(id);
    }
}

#[cfg(test)]
mod tests {
    use super::sort::compare_done;
    use super::*;
    use crate::transfer::{Activity, Phase};
    use std::cmp::Ordering;

    #[test]
    fn rows_are_filtered_and_sorted() {
        let phases =
            [Phase::Active, Phase::Failed, Phase::Complete, Phase::Active];
        let items: Vec<_> = (1..)
            .zip(phases)
            .map(|(id, phase)| Item::fake(id, phase, false))
            .collect();
        let mut table = Table::default();
        let ids =
            |t: &Table| t.order(&items).iter().map(|r| r.0).collect::<Vec<_>>();
        assert_eq!(ids(&table), [4, 3, 2, 1]);
        // Equal ones keep their order.
        table.cycle_sort(Column::Name);
        assert_eq!(ids(&table), [4, 3, 2, 1]);
        table.cycle_sort(Column::Name);
        assert!(matches!(
            table.sort,
            Some((Column::Name, Direction::Descending))
        ));
        table.cycle_sort(Column::Name);
        assert!(table.sort.is_none());
        table.filter = " FAK ".into();
        assert_eq!(ids(&table).len(), 4);
        table.filter = "nothing".into();
        assert!(ids(&table).is_empty());
        table.select_all(&items);
        assert!(table.selected.is_empty());
    }

    #[test]
    fn numeric_sort_orders_sizes_and_unknown_progress() {
        let item = Item::fake(1, Phase::Active, false);
        let (mut small, mut large) = (item.progress(), item.progress());
        (small.total, large.total) = (1, 2);
        let mut rows = [(2, large), (1, small)];
        sort_rows(&mut rows, Column::Size, Direction::Ascending);
        assert_eq!(rows[0].0, 1);
        let [(_, small), (_, large)] = &mut rows;
        small.activity = Activity::Finding;
        large.activity = Activity::Downloading;
        (small.bytes, large.bytes) = (1, 0);
        assert_eq!(compare_done(small, large), Ordering::Less);
    }

    #[test]
    fn shift_grows_or_shrinks_a_range_from_its_anchor() {
        let mut table = Table::default();
        let all = [4, 3, 2, 1];
        let chosen = |t: &Table| t.selected.iter().copied().collect::<Vec<_>>();
        table.go(3, &all, false, false);
        table.go(1, &all, true, false);
        assert_eq!(chosen(&table), [1, 2, 3]);
        table.go(4, &all, true, false);
        assert_eq!(chosen(&table), [3, 4]);
        table.go(3, &all, false, true);
        assert_eq!(chosen(&table), [4]);
        table.go(1, &all, false, false);
        assert_eq!(chosen(&table), [1]);
    }

    #[test]
    fn completion_order_is_exact_and_stable_at_large_sizes() {
        let download = |bytes| Progress {
            activity: Activity::Downloading,
            total: u64::MAX,
            bytes,
            ..Default::default()
        };
        let mut rows = [
            (3, download(u64::MAX)),
            (2, download(u64::MAX - 1)),
            (1, download(u64::MAX - 1)),
        ];
        sort_rows(&mut rows, Column::Done, Direction::Ascending);
        assert_eq!(rows.each_ref().map(|r| r.0), [2, 1, 3]);
        sort_rows(&mut rows, Column::Done, Direction::Descending);
        assert_eq!(rows.each_ref().map(|r| r.0), [3, 2, 1]);
    }

    #[test]
    fn speed_sort_follows_the_displayed_direction_and_keeps_ties_stable() {
        let transfer = |down, up, finished| Progress {
            rates: Some(crate::transfer::Rates {
                down,
                up,
                peers: 1,
                left: None,
            }),
            finished,
            ..Default::default()
        };
        let mut rows = [
            (4, transfer(3., 0., false)),
            (3, transfer(0., 4., true)),
            (2, transfer(0., 3., true)),
            (1, Progress::default()),
        ];
        sort_rows(&mut rows, Column::Speed, Direction::Descending);
        assert_eq!(rows.each_ref().map(|r| r.0), [3, 4, 2, 1]);
    }

    #[test]
    fn a_filtered_anchor_does_not_extend_a_later_range() {
        let mut table = Table::default();
        table.select(1);
        table.retain_visible(&[2, 3]);
        assert!(!table.follow);
        assert!(table.selected.is_empty());
        table.go(3, &[1, 2, 3], true, false);
        assert_eq!(table.selected, BTreeSet::from([3]));
        table.clear_selection();
        table.go(1, &[1, 2, 3], true, false);
        assert_eq!(table.selected, BTreeSet::from([1]));
    }
}
