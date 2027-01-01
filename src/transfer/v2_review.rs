//! Resume, review and notification regressions for v2 transfers.

use super::*;
use std::future::Future;

#[tokio::test(flavor = "multi_thread", worker_threads = 3)]
async fn review_regression_hybrid_full_selection_size() -> Result<()> {
    let src = tempfile::tempdir()?;
    write_files(src.path());
    let (addr, server) = share(HYBRID, src.path()).await?;
    let (_keep, file) = saved(HYBRID);
    let dst = tempfile::tempdir()?;
    // The existing helper asserts that completed bytes == review bytes.
    let choice = download(&file, dst.path(), addr, |_| true).await?;
    assert_eq!(choice.bytes, 468_148);
    check_files(dst.path(), |_| true);
    server.stop().await;
    Ok(())
}

async fn pause_during_check(
    mut work: std::pin::Pin<&mut impl Future<Output = Result<End>>>,
    progress: &watch::Receiver<Progress>,
    control: &mpsc::UnboundedSender<Action>,
) -> Result<()> {
    use std::future::poll_fn;
    use std::task::Poll;
    // A stale command from a multi-row selection can arrive before the
    // verifier runs. Send Pause while its task is still queued.
    tokio::time::timeout(
        Duration::from_secs(10),
        poll_fn(|cx| {
            if let Poll::Ready(result) = work.as_mut().poll(cx) {
                panic!("transfer ended before first check: {result:?}");
            }
            if !matches!(
                progress.borrow().activity,
                Activity::Checking { paused: false }
            ) {
                return Poll::Pending;
            }
            control.send(Action::Pause).unwrap();
            assert!(work.as_mut().poll(cx).is_pending());
            Poll::Ready(())
        }),
    )
    .await?;
    Ok(())
}

async fn resume_after_check(
    lease: &crate::engine::Lease,
    control: mpsc::UnboundedSender<Action>,
    mut updates: watch::Receiver<Progress>,
) -> Result<()> {
    let state = || {
        lease
            .session
            .with_torrents(|items| items.next().unwrap().1.stats().state)
    };
    updates
        .wait_for(|p| p.ready() && p.phase() == Phase::Paused)
        .await?;
    assert!(matches!(state(), State::Paused));
    control.send(Action::Resume)?;
    updates
        .wait_for(|p| p.ready() && p.phase() == Phase::Active)
        .await?;
    assert!(matches!(state(), State::Live));
    drop(control);
    Ok::<_, anyhow::Error>(())
}

#[tokio::test(flavor = "current_thread")]
async fn review_regression_pause_during_initial_check() -> Result<()> {
    let (_keep, file) = saved(LARGE);
    let dst = tempfile::tempdir()?;
    // An ordinary existing download queued for verification.
    fs::File::create(dst.path().join("large.bin"))?.set_len(16384 * 512 + 5)?;
    let job = Job {
        input: file,
        folder: dst.path().to_path_buf(),
        seed: true,
        accepted: Some(HashSet::new()),
        expect_files: false,
        peer: None,
    };
    let engine = Engine::new(Limits::default(), Allow::Any, true);
    let lease = engine.lease().await?;
    let (control, rx) = mpsc::unbounded_channel();
    let (tx, progress) = watch::channel(Progress::default());
    let mut work = Box::pin(run(&engine, job, rx, &tx));

    pause_during_check(work.as_mut(), &progress, &control).await?;
    let commands = resume_after_check(&lease, control, progress);
    let (done, _) = tokio::time::timeout(Duration::from_secs(15), async {
        tokio::try_join!(work, commands)
    })
    .await??;
    assert_eq!(done, End::Stopped);
    Ok(())
}

async fn review_wait_for(
    item: &crate::list::Item,
    ready: impl Fn(&Progress) -> bool,
) -> Result<Progress> {
    let mut updates = item.task.as_ref().unwrap().progress.clone();
    let snapshot = tokio::time::timeout(
        Duration::from_secs(12),
        updates.wait_for(|p| ready(p) || p.phase().ended()),
    )
    .await??
    .clone();
    Ok(snapshot)
}

async fn fail_after_approval(
    item: &mut crate::list::Item,
    store: &crate::list::Store,
) -> Result<()> {
    let review = review_wait_for(item, |p| p.phase() == Phase::Review).await?;
    assert_eq!(review.phase(), Phase::Review, "{:?}", review.activity);
    item.task
        .as_ref()
        .unwrap()
        .commands
        .send(Action::Begin(HashSet::new()))?;
    let mut snapshot =
        review_wait_for(item, |p| p.phase() == Phase::Complete).await?;
    assert_eq!(snapshot.phase(), Phase::Complete, "{:?}", snapshot.activity);
    item.sync(Some(store), true)?;
    // Simulate a terminal transfer failure after the user accepted the review.
    snapshot.activity = Activity::Failed(Failure::Other("Demo".into()));
    snapshot.finished = false;
    item.task.as_mut().unwrap().progress = watch::channel(snapshot).1;
    item.sync(Some(store), true)?;
    Ok(())
}

#[tokio::test(flavor = "multi_thread", worker_threads = 3)]
async fn review_regression_retry_after_source_file_moved() -> Result<()> {
    let src = tempfile::tempdir()?;
    write_files(src.path());
    let (keep, file) = saved(V2);
    let store = crate::list::Store::new(keep.path().join("records"))?;
    let engine = Engine::new(Limits::default(), Allow::Any, true);
    let job = Job {
        input: file.clone(),
        folder: src.path().into(),
        seed: false,
        accepted: None,
        expect_files: false,
        peer: None,
    };
    let mut item = crate::list::Item::new(1, job);
    item.start(&engine, |_| {});
    fail_after_approval(&mut item, &store).await?;
    fs::rename(&file, keep.path().join("moved.torrent"))?;
    let mut restored = store.load().pop().unwrap();
    assert_eq!(fs::read(&restored.job.input)?, V2);
    item.start(&engine, |_| {});
    let retry = review_wait_for(&item, |p| p.phase().ended()).await?;
    restored.start(&engine, |_| {});
    let restart = review_wait_for(&restored, |p| p.phase().ended()).await?;
    assert_eq!(retry.phase(), Phase::Complete, "{:?}", retry.activity);
    assert_eq!(restart.phase(), Phase::Complete, "{:?}", restart.activity);
    Ok(())
}

async fn pause_and_reconnect(
    engine: &Engine,
    task: &Transfer,
    rx: &mut watch::Receiver<Progress>,
) -> Result<()> {
    rx.wait_for(|p| p.activity == Activity::Seeding).await?;
    task.commands.send(Action::Pause)?;
    rx.wait_for(|p| p.phase() == Phase::Paused && p.ready())
        .await?;
    engine.choose(Allow::Adapter("test-unavailable".into()));
    rx.wait_for(|p| {
        matches!(p.activity, Activity::Waiting { .. }) && !p.ready()
    })
    .await?;
    assert_eq!(rx.borrow().phase(), Phase::Paused);
    // A reconnect first checks the files again. The paused state must
    // survive the check even though the engine is still initializing.
    engine.choose(Allow::Any);
    let paused = rx
        .wait_for(|p| p.ready() || p.phase().ended())
        .await?
        .clone();
    assert_eq!(paused.phase(), Phase::Paused, "{:?}", paused.activity);
    Ok(())
}

async fn resume_and_reconnect(
    engine: &Engine,
    task: &Transfer,
    rx: &mut watch::Receiver<Progress>,
) -> Result<()> {
    engine.choose(Allow::Adapter("test-unavailable".into()));
    rx.wait_for(|p| {
        matches!(p.activity, Activity::Waiting { .. }) && !p.ready()
    })
    .await?;
    task.commands.send(Action::Resume)?;
    rx.wait_for(|p| {
        p.phase() == Phase::Active
            && !p.ready()
            && matches!(p.activity, Activity::Waiting { .. })
    })
    .await?;
    engine.choose(Allow::Any);
    let p = rx
        .wait_for(|p| p.ready() || p.phase().ended())
        .await?
        .clone();
    assert_eq!(
        p.activity,
        Activity::Seeding,
        "Resume should take effect on reconnect"
    );
    Ok::<_, anyhow::Error>(())
}

#[tokio::test(flavor = "multi_thread", worker_threads = 3)]
async fn review_regression_resume_while_adapter_is_missing() -> Result<()> {
    let src = tempfile::tempdir()?;
    write_files(src.path());
    let (_keep, file) = saved(V2);
    let engine = Engine::new(Limits::default(), Allow::Any, true);
    let job = Job {
        input: file,
        folder: src.path().into(),
        seed: true,
        accepted: Some(HashSet::new()),
        expect_files: false,
        peer: None,
    };
    let task = start(&engine, job, |_| {});
    let mut rx = task.progress.clone();
    let work = async {
        pause_and_reconnect(&engine, &task, &mut rx).await?;
        resume_and_reconnect(&engine, &task, &mut rx).await
    };
    tokio::time::timeout(Duration::from_secs(15), work).await??;
    Ok(())
}

async fn skip_and_restart(engine: &Engine, job: &Job) -> Result<usize> {
    let task = start(engine, job.clone(), |_| {});
    let mut rx = task.progress.clone();
    let p = rx.wait_for(|p| p.phase() == Phase::Review).await?.clone();
    let skip = p
        .review
        .unwrap()
        .files
        .iter()
        .find(|f| f.name.ends_with("b-byte"))
        .unwrap()
        .id;
    task.commands.send(Action::Begin(HashSet::from([skip])))?;
    let p = rx.wait_for(|p| p.phase().ended()).await?.clone();
    assert_eq!(p.phase(), Phase::Complete, "{:?}", p.activity);
    fs::write(job.folder.join("set/b-byte"), b"other user file")?;
    let task = start(
        engine,
        Job {
            accepted: Some(HashSet::from([skip])),
            ..job.clone()
        },
        |_| {},
    );
    let mut again = task.progress.clone();
    let result = again.wait_for(|p| p.phase().ended()).await?.clone();
    assert_eq!(result.phase(), Phase::Complete, "{:?}", result.activity);
    Ok(skip)
}

async fn review_conflicting_file(
    engine: &Engine,
    job: &Job,
    skip: usize,
) -> Result<()> {
    // A new review identifies the conflict so the user can exclude it.
    // The transfer must still reject an attempt to include that file.
    for (skipped, expected) in [
        (HashSet::new(), Phase::Failed),
        (HashSet::from([skip]), Phase::Complete),
    ] {
        let task = start(engine, job.clone(), |_| {});
        let mut updates = task.progress.clone();
        let review = updates
            .wait_for(|p| p.phase() == Phase::Review)
            .await?
            .review
            .clone()
            .unwrap();
        assert_eq!(review.files[0].id, skip);
        assert!(review.files[0].conflict.is_some());
        let conflicts = review.choice(&skipped).conflicts;
        assert_eq!(conflicts, usize::from(skipped.is_empty()));
        task.commands.send(Action::Begin(skipped))?;
        let result = updates.wait_for(|p| p.phase().ended()).await?.clone();
        assert_eq!(result.phase(), expected, "{:?}", result.activity);
    }
    Ok(())
}

#[tokio::test(flavor = "multi_thread", worker_threads = 3)]
async fn review_regression_skipped_file_does_not_block_restart() -> Result<()> {
    let src = tempfile::tempdir()?;
    write_files(src.path());
    let (_keep, file) = saved(V2);
    let engine = Engine::new(Limits::default(), Allow::Any, true);
    let job = Job {
        input: file.clone(),
        folder: src.path().into(),
        seed: false,
        accepted: None,
        expect_files: false,
        peer: None,
    };
    let work = async {
        let skip = skip_and_restart(&engine, &job).await?;
        review_conflicting_file(&engine, &job, skip).await?;
        assert_eq!(
            fs::read(src.path().join("set/b-byte"))?,
            b"other user file"
        );
        Ok::<_, anyhow::Error>(())
    };
    tokio::time::timeout(Duration::from_secs(15), work).await??;
    Ok(())
}

#[tokio::test(flavor = "current_thread")]
async fn review_regression_quick_failure_notification() {
    let (tx, rx) = watch::channel(Progress::default());
    let (notify, result) = tokio::sync::oneshot::channel();
    let reporter = tokio::spawn(report(rx, move |news| {
        let _ = notify.send(news);
    }));
    tokio::task::yield_now().await;
    // Two updates before the observer gets CPU time. An immediate write error
    // can arrive in the same executor turn as the initial file check.
    tx.send_replace(Progress {
        activity: Activity::Downloading,
        started: true,
        title: "Demo".into(),
        ..Default::default()
    });
    finish(&tx, Err(anyhow::anyhow!("disk write failed")));
    drop(tx);
    reporter.await.unwrap();
    let notice = result.await.ok();
    assert_eq!(notice, Some(News::Failed("Demo".into())));
}
