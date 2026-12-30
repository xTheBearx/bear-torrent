//! Exercise transfer lifecycle and selection using a local seed.

use super::*;
use crate::engine::{open_session, Limits};
use crate::network::{Choice as Allow, Network};
use librqbit::{AddTorrent, AddTorrentOptions, Session};
use std::{fs, num::NonZeroU32, path::Path, time::Duration};

fn job(
    input: &str,
    folder: &Path,
    seed: bool,
    peer: std::net::SocketAddr,
) -> Job {
    Job {
        input: input.into(),
        folder: folder.into(),
        seed,
        accepted: None,
        peer: Some(peer),
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 3)]
async fn loopback_transfer() -> Result<()> {
    let engine = Engine::new(Limits::default(), Allow::Any, true);
    use librqbit::{create_torrent, spawn_utils::BlockingSpawner};
    let src = tempfile::tempdir()?;
    let dst = tempfile::tempdir()?;
    let file = src.path().join("test.bin");
    let bytes: Vec<_> = (0..400_000).map(|i| (i % 251) as u8).collect();
    fs::write(&file, &bytes)?;
    let meta =
        create_torrent(&file, Default::default(), &BlockingSpawner::new(1))
            .await?;
    let metapath = src.path().join("local file.torrent");
    fs::write(&metapath, meta.as_bytes()?)?;
    let server = open_session(&Network::Any, Limits::default(), true).await?;
    let h = server
        .add_torrent(
            AddTorrent::from_bytes(meta.as_bytes()?),
            Some(AddTorrentOptions {
                overwrite: true,
                output_folder: Some(src.path().display().to_string()),
                ..Default::default()
            }),
        )
        .await?
        .into_handle()
        .unwrap();
    h.wait_until_initialized().await?;
    assert!(h.stats().finished);
    let addr = ([127, 0, 0, 1], server.listen_addr().unwrap().port()).into();
    let input = url::Url::from_file_path(metapath).unwrap().to_string();

    // Nothing is written until the review is accepted. The second pass finds
    // a damaged copy and repairs it.
    for existing in [0, 1] {
        let (control, rx) = mpsc::unbounded_channel();
        let (tx, mut updates) = watch::channel(Progress::default());
        let accept = async {
            let p = updates
                .wait_for(|p| p.phase() == Phase::Review)
                .await?
                .clone();
            let plan = p.review.unwrap();
            let all = plan.choice(&HashSet::new());
            assert_eq!((all.existing, all.bytes), (existing, 400_000));
            assert_eq!(
                (&*plan.files[0].name, plan.files[0].len),
                ("test.bin", 400_000)
            );
            assert_eq!(dst.path().join("test.bin").exists(), existing == 1);
            control.send(Action::Begin(HashSet::new()))?;
            Ok::<_, anyhow::Error>(())
        };
        let (finished, _) =
            tokio::time::timeout(Duration::from_secs(20), async {
                tokio::try_join!(
                    run(&engine, job(&input, dst.path(), false, addr), rx, &tx),
                    accept
                )
            })
            .await??;
        assert_eq!(finished, End::Complete);
        assert_eq!(tx.borrow().bytes, bytes.len() as u64);
        #[cfg(windows)]
        assert!(crate::safety::is_marked(&dst.path().join("test.bin")));
        assert_eq!(fs::read(dst.path().join("test.bin"))?, bytes);
        fs::write(dst.path().join("test.bin"), &bytes[..1000])?;
    }

    // Resolve metadata from the same peer using just the browser link.
    let other = tempfile::tempdir()?;
    let link = format!("magnet:?xt=urn:btih:{}", meta.info_hash().as_string());
    let (control, rx) = mpsc::unbounded_channel();
    let (tx, mut updates) = watch::channel(Progress::default());
    let commands = async {
        updates.wait_for(|p| p.phase() == Phase::Review).await?;
        control.send(Action::Begin(HashSet::new()))?;
        updates
            .wait_for(|p| p.activity == Activity::Seeding)
            .await?;
        control.send(Action::Pause)?;
        updates.wait_for(|p| p.phase() == Phase::Paused).await?;
        control.send(Action::Resume)?;
        updates
            .wait_for(|p| p.activity == Activity::Seeding)
            .await?;
        drop(control);
        Ok::<_, anyhow::Error>(())
    };
    let (finished, _) = tokio::time::timeout(Duration::from_secs(20), async {
        tokio::try_join!(
            run(&engine, job(&link, other.path(), true, addr), rx, &tx),
            commands
        )
    })
    .await??;
    assert_eq!(finished, End::Stopped);
    assert_eq!(fs::read(other.path().join("test.bin"))?, bytes);
    server.stop().await;
    Ok(())
}

/// Share a folder on this computer. Returns the torrent, the address and the
/// engine.
async fn share(
    folder: &Path,
    piece: u32,
) -> Result<(String, std::net::SocketAddr, Arc<Session>)> {
    use librqbit::{
        create_torrent, spawn_utils::BlockingSpawner, CreateTorrentOptions,
    };
    let options = CreateTorrentOptions {
        piece_length: Some(piece),
        ..Default::default()
    };
    let meta =
        create_torrent(folder, options, &BlockingSpawner::new(1)).await?;
    let file = folder.with_extension("torrent");
    fs::write(&file, meta.as_bytes()?)?;
    let server = open_session(&Network::Any, Limits::default(), true).await?;
    let options = AddTorrentOptions {
        overwrite: true,
        output_folder: Some(folder.display().to_string()),
        ..Default::default()
    };
    let handle = server
        .add_torrent(AddTorrent::from_bytes(meta.as_bytes()?), Some(options))
        .await?
        .into_handle()
        .unwrap();
    handle.wait_until_initialized().await?;
    assert!(handle.stats().finished);
    let addr = ([127, 0, 0, 1], server.listen_addr().unwrap().port()).into();
    Ok((file.display().to_string(), addr, server))
}

fn pattern(len: usize, step: usize) -> Vec<u8> {
    (0..len).map(|i| (i * step % 251) as u8).collect()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 3)]
async fn files_that_were_not_chosen_are_never_touched() -> Result<()> {
    let engine = Engine::new(Limits::default(), Allow::Any, true);
    let src = tempfile::tempdir()?;
    let folder = src.path().join("set");
    fs::create_dir_all(folder.join("deep"))?;
    // Every file shares a piece with the next, and one lies inside a single
    // piece.
    let sizes = [
        ("a", 50_001),
        ("b", 90_007),
        ("c", 100),
        ("deep/d", 40_000),
        ("e", 70_000),
    ];
    for (i, (name, len)) in sizes.into_iter().enumerate() {
        fs::write(folder.join(name), pattern(len, i + 3))?;
    }
    let (input, addr, server) = share(&folder, 32_768).await?;
    for wanted in [&["b"][..], &["c"], &["a", "e"], &["deep/d", "b"]] {
        let dst = tempfile::tempdir()?;
        let out = dst.path().join("set");
        // An unrelated file with the name of one that is not wanted.
        let other = if wanted.contains(&"a") { "b" } else { "a" };
        fs::create_dir_all(&out)?;
        fs::write(out.join(other), "mine")?;
        // The second pass resumes the first, and repairs a file.
        for existing in [0, wanted.len()] {
            let (control, rx) = mpsc::unbounded_channel();
            let (tx, mut updates) = watch::channel(Progress::default());
            let seed = true;
            let work =
                run(&engine, job(&input, dst.path(), seed, addr), rx, &tx);
            let commands = async {
                let p = updates
                    .wait_for(|p| p.phase() == Phase::Review)
                    .await?
                    .clone();
                let plan = p.review.unwrap();
                let skipped: HashSet<_> = plan
                    .files
                    .iter()
                    .filter(|f| {
                        !wanted.iter().any(|w| Path::new(&f.name).ends_with(w))
                    })
                    .map(|f| f.id)
                    .collect();
                assert_eq!(skipped.len(), sizes.len() - wanted.len());
                assert_eq!(plan.choice(&skipped).existing, existing);
                control.send(Action::Begin(skipped))?;
                let p = updates.wait_for(|p| p.finished).await?.clone();
                let sum = sizes.iter().filter(|(n, _)| wanted.contains(n));
                let sum = sum.map(|(_, len)| *len as u64).sum::<u64>();
                assert_eq!((p.bytes, p.total), (sum, sum));
                // The files must survive being handed over inside the engine.
                control.send(Action::Pause)?;
                updates.wait_for(|p| p.phase() == Phase::Paused).await?;
                control.send(Action::Resume)?;
                updates
                    .wait_for(|p| p.activity == Activity::Seeding)
                    .await?;
                drop(control);
                Ok::<_, anyhow::Error>(())
            };
            tokio::time::timeout(Duration::from_secs(20), async {
                tokio::try_join!(work, commands)
            })
            .await??;
            if existing == 0 {
                fs::write(out.join(wanted[0]), "damaged")?;
            }
        }
        for (name, _) in sizes {
            let got = fs::read(out.join(name)).ok();
            if wanted.contains(&name) {
                assert!(got == Some(fs::read(folder.join(name))?), "{name}");
            } else if name == other {
                assert_eq!(got.as_deref(), Some(&b"mine"[..]));
            } else {
                assert_eq!(got, None, "{name}");
            }
        }
        // No temporary file or empty folder is left behind.
        // Wine shows the mark that a file came from the internet as another
        // file.
        let count = |dir: &Path| {
            let names =
                fs::read_dir(dir).unwrap().map(|e| e.unwrap().file_name());
            names.filter(|n| !n.to_string_lossy().contains(':')).count()
        };
        assert_eq!(count(dst.path()), 1);
        let deep = usize::from(wanted.contains(&"deep/d"));
        let shallow = wanted.len() - deep;
        assert_eq!(count(&out), shallow + deep + 1);
    }
    server.stop().await;
    Ok(())
}

#[tokio::test(flavor = "multi_thread", worker_threads = 3)]
async fn speed_limits_apply_and_can_change() -> Result<()> {
    let src = tempfile::tempdir()?;
    let folder = src.path().join("big");
    fs::create_dir(&folder)?;
    fs::write(folder.join("x"), pattern(1_500_000, 7))?;
    fs::write(folder.join("y"), "small")?;
    let (input, addr, server) = share(&folder, 32_768).await?;
    let dst = tempfile::tempdir()?;
    let slow = Limits {
        down: NonZeroU32::new(100 * 1024),
        up: None,
    };
    let engine = Engine::new(slow, Allow::Any, true);
    let (control, rx) = mpsc::unbounded_channel();
    let (tx, mut updates) = watch::channel(Progress::default());
    let commands = async {
        updates.wait_for(|p| p.phase() == Phase::Review).await?;
        control.send(Action::Begin(HashSet::new()))?;
        updates
            .wait_for(|p| p.activity == Activity::Downloading)
            .await?;
        tokio::time::sleep(Duration::from_secs(3)).await;
        // One second's worth can arrive at once at the start.
        let bytes = updates.borrow().bytes;
        assert!(bytes > 0 && bytes < 600_000, "{bytes}");
        engine.set_limits(Limits::default());
        let lifted = Instant::now();
        updates.wait_for(|p| p.finished).await?;
        assert!(lifted.elapsed() < Duration::from_secs(5));
        Ok::<_, anyhow::Error>(())
    };
    let work = run(&engine, job(&input, dst.path(), false, addr), rx, &tx);
    let (finished, _) = tokio::time::timeout(Duration::from_secs(25), async {
        tokio::try_join!(work, commands)
    })
    .await??;
    assert_eq!(finished, End::Complete);
    server.stop().await;
    Ok(())
}

#[tokio::test]
async fn news_is_told_once_a_download_ends() {
    let told = |steps: &[(Phase, bool)]| {
        let (tx, rx) = watch::channel(Progress::default());
        let news = Arc::new(std::sync::Mutex::new(None));
        let (save, steps) = (news.clone(), steps.to_vec());
        async move {
            let task = tokio::spawn(report(rx, move |n| {
                *save.lock().unwrap() = Some(n)
            }));
            for (phase, finished) in steps {
                tx.send_modify(|p| {
                    p.started |= matches!(phase, Phase::Active | Phase::Paused);
                    p.activity = Activity::sample(phase, finished);
                    p.finished = finished;
                    p.title = "T".into();
                });
                tokio::task::yield_now().await;
            }
            drop(tx);
            task.await.unwrap();
            let told = news.lock().unwrap().take();
            told
        }
    };
    use Phase::*;
    let done = Some(News::Finished("T".into()));
    assert_eq!(told(&[(Active, false), (Complete, true)]).await, done);
    // Told when seeding begins, not when it stops.
    assert_eq!(told(&[(Active, false), (Active, true)]).await, done);
    let failed = Some(News::Failed("T".into()));
    assert_eq!(told(&[(Active, false), (Failed, false)]).await, failed);
    assert_eq!(told(&[(Review, false), (Failed, false)]).await, None);
    assert_eq!(told(&[(Active, false), (Stopped, false)]).await, None);
}
