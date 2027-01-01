//! Regression tests for review, progress and queue state in the window.

use super::*;
use crate::transfer::{Progress, Transfer};

fn client(dir: &std::path::Path) -> Client {
    let engine = Engine::new(Limits::default(), Choice::Any, true);
    let store = Store::new(dir.into()).unwrap();
    let mut c = Client::new(engine, Some(store), vec![], mpsc::channel().1);
    c.page = Page::List;
    c
}

fn change(item: &mut Item, change: impl FnOnce(&mut Progress)) {
    let task = item.task.as_mut().unwrap();
    let mut data = task.progress.borrow().clone();
    change(&mut data);
    task.progress = tokio::sync::watch::channel(data).1;
}

#[tokio::test]
async fn late_magnet_preserves_the_running_download() {
    let d = tempfile::tempdir().unwrap();
    let mut c = client(d.path());
    let mut early = Item::fake(1, Phase::Finding, false);
    change(&mut early, |p| p.torrent = None);
    let mut other = Item::fake(1, Phase::Active, false);
    other.id = 2;
    other.job.folder = d.path().join("chosen");
    other.skipped.insert(7);
    let (sender, receiver) = tokio::sync::mpsc::unbounded_channel();
    other.task.as_mut().unwrap().commands = sender;
    c.items = vec![early, other];
    c.update(false);
    assert!(!receiver.is_closed());
    c.page = Page::Item(1);
    c.items[0].task = Some(Transfer::fake(Phase::Review, false, 1));
    c.update(false);
    let disk = c.store.as_ref().unwrap().load();
    assert_eq!(c.items.len(), 1);
    assert_eq!(c.items[0].id, 2, "the accepted download should win");
    assert_eq!(c.items[0].progress().phase(), Phase::Active);
    assert!(!receiver.is_closed());
    assert_eq!(disk.len(), 1);
    assert_eq!(disk[0].id, 2);
    assert_eq!(c.page, Page::Item(2));
    assert_eq!(disk[0].job.folder, d.path().join("chosen"));
    assert!(disk[0].skipped.contains(&7));
    assert!(disk[0].should_go_on());
}

#[tokio::test]
async fn filtering_limits_bulk_removal_to_visible_rows() {
    let d = tempfile::tempdir().unwrap();
    let mut c = client(d.path());
    c.items = vec![
        Item::fake(1, Phase::Active, false),
        Item::fake(2, Phase::Active, false),
    ];
    change(&mut c.items[1], |p| p.title = "Other".into());
    c.update(false);
    let ctx = egui::Context::default();
    install(&ctx);
    c.run(Command::SelectAll, &ctx);
    // A shortcut can arrive before the next table draw.
    c.table.filter = "Nothing matches".into();
    assert!(c.offers().any.is_err());
    c.run(Command::Do(Ask::Remove), &ctx);
    assert_eq!(c.items.len(), 2);
    c.table.filter = "Other".into();
    let mut output = ctx.run_ui(Default::default(), |ui| c.window(ui));
    output.textures_delta.clear();
    assert_eq!(c.chosen().map(|i| i.id).collect::<Vec<_>>(), [2]);
    c.run(Command::Do(Ask::Remove), &ctx);
    assert_eq!(c.items.len(), 1);
    assert_eq!(c.items[0].id, 1);
    let disk = c.store.as_ref().unwrap().load();
    assert_eq!(disk.len(), 1);
    assert_eq!(disk[0].id, 1);
    assert!(disk[0].should_go_on());
}

#[tokio::test]
async fn bulk_pause_includes_checking_files_in_either_order() {
    let d = tempfile::tempdir().unwrap();
    let mut c = client(d.path());
    let ctx = egui::Context::default();
    for checking_first in [false, true] {
        let mut checking = Item::fake(1, Phase::Active, false);
        let mut live = Item::fake(2, Phase::Active, false);
        change(&mut checking, |p| {
            p.activity = crate::transfer::Activity::Checking { paused: false }
        });
        change(&mut live, |p| {
            p.activity = crate::transfer::Activity::Downloading
        });
        let (tx, mut checking_commands) =
            tokio::sync::mpsc::unbounded_channel();
        checking.task.as_mut().unwrap().commands = tx;
        let (tx, mut live_commands) = tokio::sync::mpsc::unbounded_channel();
        live.task.as_mut().unwrap().commands = tx;
        c.items = vec![live, checking];
        if checking_first {
            c.items.reverse();
        }
        c.table.select(1);
        c.run(Command::SelectAll, &ctx);
        assert!(c.can(Command::Run).is_ok());
        c.run(Command::Run, &ctx);
        assert!(matches!(live_commands.try_recv(), Ok(Action::Pause)));
        assert!(matches!(checking_commands.try_recv(), Ok(Action::Pause)));
    }
}

#[test]
fn conflicts_block_start_even_after_confirming_overwrite() {
    let mut choice = crate::transfer::Choice {
        files: 2,
        existing: 1,
        conflicts: 1,
        ..Default::default()
    };
    assert!(review_block(&choice, None, true).is_some());
    choice.conflicts = 0;
    assert!(review_block(&choice, None, false).is_some());
    assert!(review_block(&choice, None, true).is_none());
}

#[test]
fn duplicate_lookup_is_linear_for_distinct_rows() {
    use std::cell::Cell;
    use std::hash::{Hash, Hasher};
    #[derive(Clone, Copy)]
    struct Key<'a>(u64, &'a Cell<usize>);
    impl PartialEq for Key<'_> {
        fn eq(&self, other: &Self) -> bool {
            self.1.set(self.1.get() + 1);
            self.0 == other.0
        }
    }

    impl Eq for Key<'_> {}
    impl Hash for Key<'_> {
        fn hash<H: Hasher>(&self, h: &mut H) {
            self.0.hash(h);
        }
    }
    // Count comparisons, independent of timer precision and machine load.
    // Allow collisions, but never a full search for each of 5,000 rows.
    let comparisons = Cell::new(0);
    let rows = (0..5_000).map(|id| (Key(id, &comparisons), id, true));
    assert!(duplicates(rows).is_empty());
    assert!(comparisons.get() < 5_000 * 10);
}

#[test]
fn accepted_download_wins_over_pending_duplicates() {
    let rows = [
        ("a", 1, false),
        ("a", 2, false),
        ("a", 3, true),
        ("b", 4, true),
        ("b", 5, false),
    ];
    let replaced = duplicates(rows.into_iter());
    assert_eq!(replaced, HashMap::from([(1, 3), (2, 3), (5, 4)]));
}

#[tokio::test]
async fn retry_failed_pause_save_on_exit() {
    let d = tempfile::tempdir().unwrap();
    let dir = d.path().join("transfers");
    let backup = d.path().join("backup");
    let mut c = client(&dir);
    c.items = vec![Item::fake(1, Phase::Active, false)];
    c.update(false);
    assert!(c.store.as_ref().unwrap().load()[0].should_go_on());
    std::fs::rename(&dir, &backup).unwrap();
    change(&mut c.items[0], |p| {
        p.activity = crate::transfer::Activity::Paused
    });
    c.update(false);
    assert!(c.store.as_ref().unwrap().flush().is_err());
    assert!(c.list_warning().is_some());
    std::fs::rename(&backup, &dir).unwrap();
    c.update(true);
    c.store.as_ref().unwrap().flush().unwrap();
    assert!(c.list_warning().is_none());
    let disk = c.store.as_ref().unwrap().load();
    assert_eq!(disk.len(), 1);
    assert!(
        !disk[0].should_go_on(),
        "a pause must survive a recovered storage outage"
    );
}

#[tokio::test]
async fn failed_removal_is_visible_or_retried() {
    let d = tempfile::tempdir().unwrap();
    let dir = d.path().join("transfers");
    let backup = d.path().join("backup");
    let mut c = client(&dir);
    c.items = vec![Item::fake(1, Phase::Active, false)];
    c.update(false);
    c.store.as_ref().unwrap().flush().unwrap();
    std::fs::rename(&dir, &backup).unwrap();
    c.remove(1);
    assert!(c.store.as_ref().unwrap().flush().is_err());
    assert!(c.list_warning().is_some());
    std::fs::rename(&backup, &dir).unwrap();
    c.update(true);
    c.store.as_ref().unwrap().flush().unwrap();
    assert!(c.list_warning().is_none());
    assert!(c.store.as_ref().unwrap().load().is_empty());
}
