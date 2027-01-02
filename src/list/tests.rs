//! Persistence, restart and write serialization regressions.

use super::*;

#[test]
fn a_stalled_writer_does_not_block_ui_updates_or_removal() {
    let dir = tempfile::tempdir().unwrap();
    // Hold the queue without starting its consumer. Neither UI operation
    // should touch the profile or wait for the writer to catch up.
    let (requests, pending) = mpsc::channel();
    let store = Store {
        files: Files(dir.path().into()),
        requests,
        warning: watch::channel(None).1,
    };
    let mut item = Item::fake(1, Phase::Active, false);
    item.sync(Some(&store), false).unwrap();
    item.sync(Some(&store), false).unwrap();
    item.remove(Some(&store)).unwrap();
    assert!(dir.path().read_dir().unwrap().next().is_none());
    assert!(matches!(
        pending.try_recv(),
        Ok(Request::Change(_, Change::Save(..)))
    ));
    assert!(matches!(
        pending.try_recv(),
        Ok(Request::Change(_, Change::Remove))
    ));
    assert!(pending.try_recv().is_err());
}

fn assert_paused_replacement(store: &Store) {
    let loaded = store.load();
    assert_eq!(loaded.len(), 1);
    assert_eq!(loaded[0].id, 2);
    assert!(!loaded[0].should_go_on());
}

#[test]
fn a_new_action_supersedes_failed_writes_and_deletions() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("list");
    let offline = dir.path().join("offline");
    let store = Store::new(path.clone()).unwrap();
    let mut old = Item::fake(1, Phase::Active, false);
    old.sync(Some(&store), false).unwrap();
    store.flush().unwrap();
    fs::rename(&path, &offline).unwrap();
    old.remove(Some(&store)).unwrap();
    assert!(store.flush().is_err());
    let mut replacement = Item::fake(1, Phase::Paused, false);
    replacement.id = 2;
    replacement.sync(Some(&store), false).unwrap();
    assert!(store.flush().is_err());
    fs::rename(&offline, &path).unwrap();
    store.flush().unwrap();
    assert_paused_replacement(&store);
    fs::rename(&path, &offline).unwrap();
    let mut active = Item::fake(1, Phase::Active, false);
    active.sync(Some(&store), false).unwrap();
    assert!(store.flush().is_err());
    active.remove(Some(&store)).unwrap();
    assert!(store.flush().is_err());
    fs::rename(&offline, &path).unwrap();
    store.flush().unwrap();
    assert!(store.load().is_empty());
}

#[test]
fn restoration_keeps_read_errors_distinct_from_an_empty_list() {
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path().join("records");
    let store = Store::new(path.clone()).unwrap();
    assert!(store.restore().unwrap().first_error.is_none());
    let hash = "b".repeat(40);
    fs::write(store.files.details(&hash), "{").unwrap();
    fs::write(store.files.torrent(&hash), "data").unwrap();
    let report = store.restore().unwrap();
    assert_eq!(report.skipped, 1);
    assert!(report.first_error.unwrap().is::<serde_json::Error>());
    fs::rename(path, tmp.path().join("offline")).unwrap();
    assert!(store.restore().err().unwrap().is::<std::io::Error>());
}

fn populate(store: &Store) {
    for (id, phase, state) in [
        (3, Phase::Active, State::Running),
        (1, Phase::Paused, State::Stopped),
        (2, Phase::Complete, State::Done),
        (4, Phase::Review, State::Stopped),
    ] {
        let mut item = Item::fake(id, phase, false);
        item.skipped.insert(7);
        item.sync(Some(store), false).unwrap();
        assert_eq!(item.hash.as_deref(), Some(&*format!("{id:040x}")));
        assert!(!item.should_go_on());
        assert_eq!(
            item.saved.as_ref().map(|s| s.state),
            (id != 4).then_some(state)
        );
    }
}

#[test]
fn the_list_survives_a_restart() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::new(dir.path().join("list")).unwrap();
    populate(&store); // Damaged and foreign files are left out.
    fs::write(store.files.0.join("x.json"), "{}").unwrap();
    fs::write(store.files.details(&"a".repeat(40)), "{").unwrap();
    store.flush().unwrap();
    let restored = store.restore().unwrap();
    assert_eq!(restored.skipped, 2);
    assert!(restored.first_error.is_some());
    let mut items = restored.items;
    let ids: Vec<_> = items.iter().map(|i| (i.id, i.should_go_on())).collect();
    assert_eq!(ids, [(1, false), (2, false), (3, true)]);
    assert_eq!(items[0].progress().phase(), Phase::Stopped);
    assert_eq!(items[1].progress().phase(), Phase::Complete);
    assert_eq!(items[0].progress().title, "Fake");
    assert!(items[0].skipped.contains(&7));
    let torrent = PathBuf::from(&items[2].job.input);
    assert_eq!(fs::read(&torrent).unwrap(), b"torrent");
    items.remove(2).remove(Some(&store)).unwrap();
    store.flush().unwrap();
    assert!(!torrent.exists());
    assert_eq!(store.load().len(), 2);
}

#[test]
fn a_successful_write_cannot_hide_another_hash_waiting_for_retry() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::new(dir.path().into()).unwrap();
    let mut warnings = store.warnings();
    // Block just one destination with a directory, even on a writable disk.
    let blocked = store.files.details(&format!("{:040x}", 1));
    fs::create_dir(&blocked).unwrap();
    Item::fake(1, Phase::Active, false)
        .sync(Some(&store), false)
        .unwrap();
    Item::fake(2, Phase::Paused, false)
        .sync(Some(&store), false)
        .unwrap();
    assert!(store.flush().is_err());
    assert!(store.warning().is_some());
    assert!(warnings.has_changed().unwrap());
    assert!(warnings.borrow_and_update().is_some());
    assert!(store.files.details(&format!("{:040x}", 2)).is_file());
    fs::remove_dir(blocked).unwrap();
    store.flush().unwrap();
    assert!(store.warning().is_none());
    assert!(warnings.has_changed().unwrap());
    assert!(warnings.borrow_and_update().is_none());
    let restored = store.load();
    assert!(!warnings.has_changed().unwrap());
    assert_eq!(restored.len(), 2);
    assert!(restored[0].should_go_on());
    assert!(!restored[1].should_go_on());
}
