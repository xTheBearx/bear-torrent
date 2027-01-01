//! Disk review, approval and file selection regressions.

use super::*;
use std::fs;

fn wanted(id: usize, path: &str, len: u64) -> Wanted {
    Wanted {
        id,
        path: path.into(),
        len,
    }
}

#[test]
fn only_previously_reported_files_can_be_overwritten() {
    let dir = tempfile::tempdir().unwrap();
    let files = [wanted(1, "known", 1), wanted(3, "new", 1)];
    fs::write(dir.path().join("known"), b"a").unwrap();
    let initial = review(dir.path(), &files, None, None).unwrap();
    fs::write(dir.path().join("new"), b"b").unwrap();
    let recheck = |skip: HashSet<usize>| {
        review(dir.path(), &files, None, Some(&skip))
            .unwrap()
            .check_existing(&initial)
    };
    recheck([3].into()).unwrap();
    // Replacing one known file with one unknown file keeps the count
    // unchanged. The original torrent IDs must match as well.
    fs::remove_file(dir.path().join("known")).unwrap();
    let error = recheck(HashSet::new()).unwrap_err();
    assert!(error.is::<safety::Blocked>());
}

#[test]
fn transfer_limit_applies_only_to_selected_files() {
    let dir = tempfile::tempdir().unwrap();
    let files = [wanted(2, "a", 1), wanted(4, "b", 2)];
    let plan = review(dir.path(), &files, Some(1), None).unwrap();
    assert!(plan.validated_choice(&HashSet::new()).is_err());
    assert_eq!(plan.validated_choice(&[2].into()).unwrap().bytes, 2);
    assert!(plan.validated_choice(&[2, 4].into()).is_err());
}

#[tokio::test]
async fn review_requires_begin_and_stops_on_disconnect() {
    let (tx, mut rx) = mpsc::unbounded_channel();
    tx.send(Action::Pause).unwrap();
    tx.send(Action::Begin([1, 5].into())).unwrap();
    tx.send(Action::Resume).unwrap();
    drop(tx);
    assert_eq!(wait_for_choice(&mut rx).await, Some([1, 5].into()));
    assert_eq!(wait_for_choice(&mut rx).await, None);
}

fn expect(
    files: usize,
    (bytes, needed): (u64, u64),
    existing: usize,
    programs: usize,
) -> Choice {
    Choice {
        files,
        bytes,
        needed,
        existing,
        programs,
        ..Default::default()
    }
}

#[test]
fn review_counts_existing_files_and_space() {
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join("a"), vec![1; 100_000]).unwrap();
    let r = review(
        dir.path(),
        &[wanted(0, "a", 100_000), wanted(1, "sub/b.exe", 50_000)],
        None,
        None,
    )
    .unwrap();
    // Programs come first.
    assert_eq!(
        (r.files[0].risk, r.files[0].exists),
        (Some(Risk::Program), false)
    );
    assert!(r.files[1].exists);
    let choice =
        |skipped: &[usize]| r.choice(&skipped.iter().copied().collect());
    assert_eq!(choice(&[]), expect(2, (150_000, 50_000), 1, 1));
    assert_eq!(choice(&[0]), expect(1, (50_000, 50_000), 0, 1));
    assert_eq!(choice(&[1]), expect(1, (100_000, 0), 1, 0));
    assert_eq!(choice(&[0, 1]), Choice::default());
    assert!(r.free.is_some());
}

#[test]
fn missing_folder_uses_its_existing_parent() {
    let dir = tempfile::tempdir().unwrap();
    let missing =
        review(&dir.path().join("x/y"), &[wanted(0, "a", 10)], None, None)
            .unwrap();
    let all = missing.choice(&HashSet::new());
    assert_eq!((all.existing, all.needed), (0, 10));
    assert!(missing.free.is_some());
}

#[test]
fn risk_counts_include_only_selected_files() {
    let dir = tempfile::tempdir().unwrap();
    let r = review(
        dir.path(),
        &[
            wanted(0, "setup.exe", 1),
            wanted(1, "movie.mp4.exe", 2),
            wanted(2, "movie.mp4", 3),
        ],
        None,
        None,
    )
    .unwrap();
    let counts = |skipped: &[usize]| {
        let c = r.choice(&skipped.iter().copied().collect());
        (c.programs, c.disguised)
    };
    assert_eq!(counts(&[]), (1, 1));
    assert_eq!(counts(&[1]), (1, 0));
    assert_eq!(counts(&[0]), (0, 1));
    assert_eq!(counts(&[0, 1]), (0, 0));
}

#[test]
fn review_prioritizes_conflicts_without_renumbering_selected_files() {
    let dir = tempfile::tempdir().unwrap();
    fs::create_dir(dir.path().join("conflict")).unwrap();
    let files = [
        wanted(2, "document.txt", 10),
        wanted(7, "installer.exe", 20),
        wanted(11, "photo.jpg.exe", 30),
        wanted(14, "conflict", 40),
        wanted(16, "notes.txt", 50),
    ];
    let initial = review(dir.path(), &files, None, None).unwrap();
    let ids = |r: &Review| r.files.iter().map(|f| f.id).collect::<Vec<_>>();
    assert_eq!(ids(&initial), [14, 11, 7, 2, 16]);
    assert!(initial.files[0].conflict.is_some());
    let skip = HashSet::from([11, 14]);
    let checked = review(dir.path(), &files, None, Some(&skip)).unwrap();
    assert_eq!(ids(&checked), [7, 2, 16]);
    assert_eq!(checked.choice(&skip), initial.choice(&skip));
}

fn restored_job(folder: PathBuf) -> Job {
    Job {
        input: String::new(),
        folder,
        seed: false,
        accepted: Some(HashSet::new()),
        expect_files: true,
        peer: None,
    }
}

fn one_file() -> Listing {
    Listing {
        torrent: Arc::new(Torrent {
            hash: String::new(),
            bytes: Vec::new(),
        }),
        title: String::new(),
        files: Arc::new(vec![wanted(0, "set/a", 1)]),
    }
}

#[tokio::test]
async fn saved_data_that_is_gone_is_not_downloaded_again_unasked() {
    use crate::engine::Limits;
    use crate::network::Choice as Allow;
    let dir = tempfile::tempdir().unwrap();
    let engine = Engine::new(Limits::default(), Allow::Any, true);
    let mut job = restored_job(dir.path().join("gone"));
    let listing = one_file();
    let (_keep, mut rx) = mpsc::unbounded_channel();
    let tx = watch::channel(Progress::default()).0;
    let mut inspection = Inspection {
        engine: &engine,
        job: &mut job,
        paused: false,
        rx: &mut rx,
        tx: &tx,
    };
    let refused = inspection.approve(&listing).await.err().unwrap();
    assert!(refused.is::<FilesMissing>());
    // With the file back it goes on.
    fs::create_dir_all(dir.path().join("gone/set")).unwrap();
    fs::write(dir.path().join("gone/set/a"), b"a").unwrap();
    assert!(inspection.approve(&listing).await.unwrap().is_some());
}
