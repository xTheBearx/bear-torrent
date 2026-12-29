use crate::{
    safety::{self, Risk},
    source,
    storage::Partial,
};
use anyhow::{ensure, Context, Result};
use librqbit::{
    limits::LimitsConfig, storage::StorageFactoryExt, AddTorrent, AddTorrentOptions,
    AddTorrentResponse, DhtSessionConfig, ListOnlyResponse, ListenerOptions, Session,
    SessionOptions, TorrentStatsState as State,
};
use std::{
    collections::HashSet,
    num::NonZeroU32,
    path::{Path, PathBuf},
    sync::Arc,
    time::{Duration, Instant},
};
use tokio::sync::{mpsc, watch};

#[derive(Default, Clone, Copy, PartialEq, Eq, Debug)]
pub enum Phase {
    #[default]
    Finding,
    Review,
    Active,
    Paused,
    Complete,
    Stopped,
    Failed,
}

impl Phase {
    pub fn ended(self) -> bool {
        matches!(self, Self::Complete | Self::Stopped | Self::Failed)
    }
}

/// What the torrent would write, shown before anything is saved.
pub struct ReviewFile {
    /// Its number in the torrent.
    pub id: usize,
    pub name: String,
    pub len: u64,
    /// Space still needed for it.
    pub needed: u64,
    pub exists: bool,
    pub risk: Option<Risk>,
}

#[derive(Default)]
pub struct Review {
    pub files: Vec<ReviewFile>,
    /// Space available, when the system reports it.
    pub free: Option<u64>,
    /// The most files that this system lets the app download at once.
    pub most: Option<usize>,
}

/// What the chosen files add up to.
#[derive(Default, Clone, Copy, PartialEq, Debug)]
pub struct Choice {
    pub files: usize,
    pub bytes: u64,
    pub needed: u64,
    /// Files already present in the destination.
    pub existing: usize,
}

impl Review {
    pub fn choice(&self, skipped: &HashSet<usize>) -> Choice {
        let mut c = Choice::default();
        for f in self.files.iter().filter(|f| !skipped.contains(&f.id)) {
            c.files += 1;
            c.bytes += f.len;
            c.needed += f.needed;
            c.existing += usize::from(f.exists);
        }
        c
    }
}

/// Bytes per second. None is unlimited.
#[derive(Default, Clone, Copy, PartialEq, Debug)]
pub struct Limits {
    pub down: Option<NonZeroU32>,
    pub up: Option<NonZeroU32>,
}

#[derive(Default, Clone)]
pub struct Progress {
    pub phase: Phase,
    pub title: String,
    pub status: String,
    pub bytes: u64,
    pub total: u64,
    pub uploaded: u64,
    pub rates: String,
    pub ready: bool,
    /// Every chosen file is complete, even if it is still being shared.
    pub finished: bool,
    pub review: Option<Arc<Review>>,
}

pub enum Action {
    /// Accept the review, without these files. Existing files are resumed.
    Begin(HashSet<usize>),
    Limit(Limits),
    Pause,
    Resume,
    Stop,
}

pub struct Transfer {
    pub commands: mpsc::UnboundedSender<Action>,
    pub progress: watch::Receiver<Progress>,
    pub started: Instant,
}

/// How a download ended, for someone who is not looking at the window.
#[derive(PartialEq, Debug)]
pub enum News {
    Finished(String),
    Failed(String),
}

/// Report once, when a download that had started is complete or has failed.
async fn report(mut progress: watch::Receiver<Progress>, tell: impl FnOnce(News)) {
    let mut started = false;
    let end = progress.wait_for(|p| {
        started |= matches!(p.phase, Phase::Active | Phase::Paused);
        p.finished || p.phase.ended()
    });
    let news = match end.await {
        Ok(p) if p.finished => News::Finished(p.title.clone()),
        Ok(p) if p.phase == Phase::Failed => News::Failed(p.title.clone()),
        _ => return,
    };
    if started || matches!(news, News::Finished(_)) {
        tell(news);
    }
}

pub fn start(
    input: String,
    folder: PathBuf,
    seed: bool,
    limits: Limits,
    tell: impl FnOnce(News) + Send + 'static,
) -> Transfer {
    let (commands, rx) = mpsc::unbounded_channel();
    let (tx, progress) = watch::channel(Progress {
        status: "Looking for torrent details…".into(),
        ..Default::default()
    });
    tokio::spawn(report(progress.clone(), tell));
    tokio::spawn(async move {
        let updates = tx.clone();
        let work =
            tokio::spawn(async move { run(input, folder, seed, limits, None, rx, &updates).await });
        // A crash in the engine must not leave the window waiting forever.
        let result = work.await.unwrap_or_else(|_| {
            Err(anyhow::anyhow!(
                "the torrent engine stopped unexpectedly. The torrent may be damaged"
            ))
        });
        tx.send_modify(|p| {
            p.ready = false;
            p.rates.clear();
            (p.phase, p.status) = match result {
                Err(e) => (Phase::Failed, explain(&format!("{e:#}"))),
                Ok(true) => (Phase::Complete, "Download complete".into()),
                Ok(false) => (Phase::Stopped, "Stopped. Files kept on disk.".into()),
            };
        });
    });
    Transfer {
        commands,
        progress,
        started: Instant::now(),
    }
}

#[cfg(test)]
impl Transfer {
    /// A transfer that only shows this state.
    pub fn fake(phase: Phase, finished: bool) -> Self {
        Transfer {
            commands: mpsc::unbounded_channel().0,
            progress: watch::channel(Progress {
                phase,
                finished,
                ..Default::default()
            })
            .1,
            started: Instant::now(),
        }
    }
}

/// Turn an engine error into one readable line.
fn explain(error: &str) -> String {
    let full = error.contains("No space left on device")
        || (cfg!(windows) && error.contains("(os error 112)"));
    if full {
        return "The disk is full. Free some space, then try again.".into();
    }
    let text = error.split("Stack backtrace:").next().unwrap_or(error);
    let line = safety::clean(text);
    if line.starts_with(safety::BLOCKED) {
        return line;
    }
    format!("Transfer failed: {line}")
}

/// Bytes a file really occupies. Unfinished downloads can be sparse.
fn used_space(meta: &std::fs::Metadata) -> u64 {
    #[cfg(unix)]
    return std::os::unix::fs::MetadataExt::blocks(meta) * 512;
    #[cfg(not(unix))]
    meta.len()
}

/// Check the files against the disk. Paths are relative to the download folder.
fn review(base: &Path, files: &[Wanted]) -> Result<Review> {
    let listed: Vec<_> = files.iter().map(|f| (f.path.clone(), f.len)).collect();
    let found = safety::check_disk(base, &listed)?;
    let mut r = Review {
        // The folder may not exist yet, so ask about its closest existing parent.
        free: base
            .ancestors()
            .find(|p| p.is_dir())
            .and_then(|p| fs4::available_space(p).ok()),
        #[cfg(unix)]
        most: Some(safety::most_open_files()),
        ..Default::default()
    };
    for (Wanted { id, path, len }, meta) in files.iter().zip(found) {
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        r.files.push(ReviewFile {
            id: *id,
            needed: len - meta.as_ref().map_or(0, |m| used_space(m).min(*len)),
            name: path.display().to_string(),
            len: *len,
            exists: meta.is_some(),
            risk: safety::risk(&name),
        });
    }
    // Put what needs attention where it will be seen.
    r.files.sort_by_key(|f| match f.risk {
        Some(Risk::Disguised) => 0,
        Some(Risk::Program) => 1,
        None => 2,
    });
    Ok(r)
}

/// A file in the torrent. The path is relative to the download folder.
struct Wanted {
    id: usize,
    path: PathBuf,
    len: u64,
}

/// Every file the torrent could create.
fn wanted_files(found: &ListOnlyResponse, base: &Path) -> Result<Vec<Wanted>> {
    let outside = || format!("{}it would save outside the folder.", safety::BLOCKED);
    let root = found
        .output_folder
        .strip_prefix(base)
        .ok()
        .with_context(outside)?;
    let root: Vec<_> = root
        .components()
        .map(|c| c.as_os_str().to_string_lossy().into_owned())
        .collect();
    let (paths, rest): (Vec<_>, Vec<_>) = found
        .info
        .iter_file_details()
        .enumerate()
        .filter(|(_, f)| !f.attrs().padding)
        .map(|(id, f)| {
            let parts = f.filename.iter_components().map(|c| c.into_owned());
            let parts = root.iter().cloned().chain(parts).collect::<Vec<_>>();
            (parts, (id, f.len))
        })
        .unzip();
    safety::check_paths(&paths, cfg!(windows))?;
    let files = paths.iter().zip(rest).map(|(parts, (id, len))| Wanted {
        id,
        path: parts.iter().collect(),
        len,
    });
    Ok(files.collect())
}

async fn open_session(folder: PathBuf, local_only: bool, limits: Limits) -> Result<Arc<Session>> {
    let options = |ipv4_only| SessionOptions {
        dht: (!local_only).then(|| DhtSessionConfig {
            persistence: None,
            ..Default::default()
        }),
        listen: Some(ListenerOptions {
            ipv4_only,
            ..Default::default()
        }),
        disable_local_service_discovery: true,
        ratelimits: LimitsConfig {
            upload_bps: limits.up,
            download_bps: limits.down,
        },
        ipv4_only,
        ..Default::default()
    };
    match Session::new_with_opts(folder.clone(), options(false)).await {
        Ok(session) => Ok(session),
        // Some systems have IPv6 turned off.
        Err(_) => Ok(Session::new_with_opts(folder, options(true)).await?),
    }
}

async fn run(
    input: String,
    folder: PathBuf,
    seed: bool,
    limits: Limits,
    peer: Option<std::net::SocketAddr>,
    mut rx: mpsc::UnboundedReceiver<Action>,
    tx: &watch::Sender<Progress>,
) -> Result<bool> {
    let torrent = source::parse(input.trim())?;
    let session = tokio::select! {
        _ = rx.recv() => return Ok(false),
        s = open_session(folder.clone(), peer.is_some(), limits) => s?,
    };
    let result = transfer(&session, &folder, torrent, seed, peer, &mut rx, tx).await;
    session.stop().await;
    result
}

async fn transfer(
    session: &Arc<Session>,
    folder: &Path,
    torrent: AddTorrent<'static>,
    seed: bool,
    peer: Option<std::net::SocketAddr>,
    rx: &mut mpsc::UnboundedReceiver<Action>,
    tx: &watch::Sender<Progress>,
) -> Result<bool> {
    let listing = AddTorrentOptions {
        list_only: true,
        initial_peers: peer.map(|p| vec![p]),
        ..Default::default()
    };
    let response = tokio::select! {
        _ = rx.recv() => return Ok(false),
        r = session.add_torrent(torrent, Some(listing)) => r?,
    };
    let AddTorrentResponse::ListOnly(found) = response else {
        anyhow::bail!("Missing torrent details");
    };
    let files = Arc::new(wanted_files(&found, folder)?);
    let look = || {
        let (folder, files) = (folder.to_path_buf(), files.clone());
        tokio::task::spawn_blocking(move || review(&folder, &files))
    };
    let plan = Arc::new(look().await??);
    tx.send_replace(Progress {
        phase: Phase::Review,
        title: safety::clean(&found.info.name().unwrap_or_default()),
        status: "Ready to start".into(),
        total: plan.choice(&HashSet::new()).bytes,
        review: Some(plan.clone()),
        ..Default::default()
    });
    let skipped = loop {
        match rx.recv().await {
            Some(Action::Begin(skipped)) => break skipped,
            None | Some(Action::Stop) => return Ok(false),
            _ => {}
        }
    };
    let choice = plan.choice(&skipped);
    ensure!(choice.files > 0, "no files were chosen");

    // Time has passed since the review. Never touch a file it did not mention.
    let known: HashSet<_> = plan
        .files
        .iter()
        .filter(|f| f.exists)
        .map(|f| f.id)
        .collect();
    ensure!(
        look()
            .await??
            .files
            .iter()
            .all(|f| !f.exists || skipped.contains(&f.id) || known.contains(&f.id)),
        "{}files appeared in the folder after the review. Review the torrent again.",
        safety::BLOCKED
    );
    let mut peers = found.seen_peers;
    peers.extend(peer);
    let chosen: HashSet<_> = files
        .iter()
        .map(|f| f.id)
        .filter(|id| !skipped.contains(id))
        .collect();
    let partial = chosen.len() < files.len();
    let options = AddTorrentOptions {
        overwrite: choice.existing > 0,
        only_files: partial.then(|| chosen.iter().copied().collect()),
        storage_factory: partial.then(|| {
            Partial {
                chosen: Arc::new(chosen.clone()),
                folder: folder.to_path_buf(),
            }
            .boxed()
        }),
        initial_peers: Some(peers),
        ..Default::default()
    };
    let handle = session
        .add_torrent(AddTorrent::from_bytes(found.torrent_bytes), Some(options))
        .await?
        .into_handle()
        .ok_or_else(|| anyhow::anyhow!("Missing torrent handle"))?;
    #[cfg(windows)]
    let mut unmarked = Some(
        files
            .iter()
            .filter(|f| chosen.contains(&f.id))
            .map(|f| folder.join(&f.path))
            .collect::<Vec<_>>(),
    );
    let mut ticks = tokio::time::interval(Duration::from_millis(450));
    loop {
        let s = handle.stats();
        if let Some(error) = s.error {
            anyhow::bail!("{error}");
        }
        let paused = matches!(s.state, State::Paused);
        #[cfg(windows)]
        if !matches!(s.state, State::Initializing { .. }) {
            if let Some(files) = unmarked.take() {
                tokio::task::spawn_blocking(move || safety::mark_from_internet(&files)).await?;
            }
        }
        let status = match s.state {
            State::Initializing { .. } => "Checking files",
            State::Paused => "Paused",
            State::Live if s.finished && seed => "Seeding",
            State::Live if s.finished => "Finishing",
            State::Live => "Downloading",
            State::Error => anyhow::bail!("Torrent engine error"),
        };
        // The engine counts whole pieces, which can reach into files that were not chosen.
        let (bytes, total) = if partial && !s.file_progress.is_empty() {
            let have = |id: &usize| s.file_progress.get(*id).copied().unwrap_or(0);
            (chosen.iter().map(have).sum(), choice.bytes)
        } else {
            (s.progress_bytes, s.total_bytes)
        };
        let rates = s.live.as_ref().map(|l| {
            let peers = l.snapshot.peer_stats.live;
            let mut text = format!(
                "Down {}    Up {}    {peers} {}",
                l.download_speed,
                l.upload_speed,
                if peers == 1 { "peer" } else { "peers" }
            );
            if let (false, Some(left)) = (s.finished, &l.time_remaining) {
                text += &format!("    {left} left");
            }
            text
        });
        tx.send_replace(Progress {
            phase: if paused { Phase::Paused } else { Phase::Active },
            title: safety::clean(&handle.name().unwrap_or_default()),
            status: status.into(),
            bytes,
            total,
            finished: s.finished,
            uploaded: s.uploaded_bytes,
            rates: rates.unwrap_or_default(),
            ready: paused || matches!(s.state, State::Live),
            review: None,
        });
        if s.finished && !seed {
            return Ok(true);
        }
        tokio::select! {
            _ = ticks.tick() => {},
            cmd = rx.recv() => match cmd {
                None | Some(Action::Stop) => return Ok(false),
                Some(Action::Limit(limits)) => {
                    session.ratelimits.set_download_bps(limits.down);
                    session.ratelimits.set_upload_bps(limits.up);
                }
                Some(Action::Pause) if !paused => session.pause(&handle).await?,
                Some(Action::Resume) if paused => session.unpause(&handle).await?,
                _ => {},
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn errors_are_one_readable_line() {
        let raw = "error writing to file 0\n\nCaused by:\n    No space left on device (os error 28)\n\nStack backtrace:\n   0: foo";
        assert!(explain(raw).starts_with("The disk is full"));
        let other = explain("bad\n\nCaused by:\n    reason\n\nStack backtrace:\n   0: foo");
        assert_eq!(other, "Transfer failed: bad Caused by: reason");
    }

    fn wanted(id: usize, path: &str, len: u64) -> Wanted {
        Wanted {
            id,
            path: path.into(),
            len,
        }
    }

    #[test]
    fn review_counts_existing_files_and_space() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join("a"), vec![1; 100_000]).unwrap();
        let r = review(
            dir.path(),
            &[wanted(0, "a", 100_000), wanted(1, "sub/b.exe", 50_000)],
        )
        .unwrap();
        // Programs come first.
        assert_eq!(
            (r.files[0].risk, r.files[0].exists),
            (Some(Risk::Program), false)
        );
        assert!(r.files[1].exists);
        let choice = |skipped: &[usize]| r.choice(&skipped.iter().copied().collect());
        let expect = |files, bytes, needed, existing| Choice {
            files,
            bytes,
            needed,
            existing,
        };
        assert_eq!(choice(&[]), expect(2, 150_000, 50_000, 1));
        assert_eq!(choice(&[0]), expect(1, 50_000, 50_000, 0));
        assert_eq!(choice(&[1]), expect(1, 100_000, 0, 1));
        assert_eq!(choice(&[0, 1]), Choice::default());
        assert!(r.free.is_some());
        let missing = review(&dir.path().join("x/y"), &[wanted(0, "a", 10)]).unwrap();
        let all = missing.choice(&HashSet::new());
        assert_eq!((all.existing, all.needed), (0, 10));
        assert!(missing.free.is_some());
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 3)]
    async fn loopback_transfer() -> Result<()> {
        use librqbit::{create_torrent, spawn_utils::BlockingSpawner};
        let src = tempfile::tempdir()?;
        let dst = tempfile::tempdir()?;
        let file = src.path().join("test.bin");
        let bytes: Vec<_> = (0..400_000).map(|i| (i % 251) as u8).collect();
        fs::write(&file, &bytes)?;
        let meta = create_torrent(&file, Default::default(), &BlockingSpawner::new(1)).await?;
        let metapath = src.path().join("local file.torrent");
        fs::write(&metapath, meta.as_bytes()?)?;
        let server = open_session(src.path().into(), true, Limits::default()).await?;
        let h = server
            .add_torrent(
                AddTorrent::from_bytes(meta.as_bytes()?),
                Some(AddTorrentOptions {
                    overwrite: true,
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
                    .wait_for(|p| p.phase == Phase::Review)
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
            let (finished, _) = tokio::time::timeout(Duration::from_secs(20), async {
                tokio::try_join!(
                    run(
                        input.clone(),
                        dst.path().into(),
                        false,
                        Limits::default(),
                        Some(addr),
                        rx,
                        &tx
                    ),
                    accept
                )
            })
            .await??;
            assert!(finished);
            assert_eq!(tx.borrow().bytes, bytes.len() as u64);
            #[cfg(windows)]
            assert!(safety::is_marked(&dst.path().join("test.bin")));
            assert_eq!(fs::read(dst.path().join("test.bin"))?, bytes);
            fs::write(dst.path().join("test.bin"), &bytes[..1000])?;
        }

        // Resolve metadata from the same peer using just the browser link.
        let other = tempfile::tempdir()?;
        let link = format!("magnet:?xt=urn:btih:{}", meta.info_hash().as_string());
        let (control, rx) = mpsc::unbounded_channel();
        let (tx, mut updates) = watch::channel(Progress::default());
        let commands = async {
            updates.wait_for(|p| p.phase == Phase::Review).await?;
            control.send(Action::Begin(HashSet::new()))?;
            updates.wait_for(|p| p.status == "Seeding").await?;
            control.send(Action::Pause)?;
            updates.wait_for(|p| p.phase == Phase::Paused).await?;
            control.send(Action::Resume)?;
            updates.wait_for(|p| p.status == "Seeding").await?;
            control.send(Action::Stop)?;
            Ok::<_, anyhow::Error>(())
        };
        let (finished, _) = tokio::time::timeout(Duration::from_secs(20), async {
            tokio::try_join!(
                run(
                    link,
                    other.path().into(),
                    true,
                    Limits::default(),
                    Some(addr),
                    rx,
                    &tx
                ),
                commands
            )
        })
        .await??;
        assert!(!finished);
        assert_eq!(fs::read(other.path().join("test.bin"))?, bytes);
        server.stop().await;
        Ok(())
    }

    /// Share a folder on this computer. Returns the torrent, the address and the engine.
    async fn share(
        folder: &Path,
        piece: u32,
    ) -> Result<(String, std::net::SocketAddr, Arc<Session>)> {
        use librqbit::{create_torrent, spawn_utils::BlockingSpawner, CreateTorrentOptions};
        let options = CreateTorrentOptions {
            piece_length: Some(piece),
            ..Default::default()
        };
        let meta = create_torrent(folder, options, &BlockingSpawner::new(1)).await?;
        let file = folder.with_extension("torrent");
        fs::write(&file, meta.as_bytes()?)?;
        let parent = folder.parent().unwrap();
        let server = open_session(parent.into(), true, Limits::default()).await?;
        let options = AddTorrentOptions {
            overwrite: true,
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
        let src = tempfile::tempdir()?;
        let folder = src.path().join("set");
        fs::create_dir_all(folder.join("deep"))?;
        // Every file shares a piece with the next, and one lies inside a single piece.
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
                let work = run(
                    input.clone(),
                    dst.path().into(),
                    seed,
                    Limits::default(),
                    Some(addr),
                    rx,
                    &tx,
                );
                let commands = async {
                    let p = updates
                        .wait_for(|p| p.phase == Phase::Review)
                        .await?
                        .clone();
                    let plan = p.review.unwrap();
                    let skipped: HashSet<_> = plan
                        .files
                        .iter()
                        .filter(|f| !wanted.iter().any(|w| Path::new(&f.name).ends_with(w)))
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
                    updates.wait_for(|p| p.phase == Phase::Paused).await?;
                    control.send(Action::Resume)?;
                    updates.wait_for(|p| p.status == "Seeding").await?;
                    control.send(Action::Stop)?;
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
            // Wine shows the mark that a file came from the internet as another file.
            let count = |dir: &Path| {
                let names = fs::read_dir(dir).unwrap().map(|e| e.unwrap().file_name());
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
        let (control, rx) = mpsc::unbounded_channel();
        let (tx, mut updates) = watch::channel(Progress::default());
        let commands = async {
            updates.wait_for(|p| p.phase == Phase::Review).await?;
            control.send(Action::Begin(HashSet::new()))?;
            updates.wait_for(|p| p.status == "Downloading").await?;
            tokio::time::sleep(Duration::from_secs(3)).await;
            // One second's worth can arrive at once at the start.
            let bytes = updates.borrow().bytes;
            assert!(bytes > 0 && bytes < 600_000, "{bytes}");
            control.send(Action::Limit(Limits::default()))?;
            let lifted = Instant::now();
            updates.wait_for(|p| p.finished).await?;
            assert!(lifted.elapsed() < Duration::from_secs(5));
            Ok::<_, anyhow::Error>(())
        };
        let work = run(input, dst.path().into(), false, slow, Some(addr), rx, &tx);
        let (finished, _) = tokio::time::timeout(Duration::from_secs(25), async {
            tokio::try_join!(work, commands)
        })
        .await??;
        assert!(finished);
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
                let task = tokio::spawn(report(rx, move |n| *save.lock().unwrap() = Some(n)));
                for (phase, finished) in steps {
                    tx.send_replace(Progress {
                        phase,
                        finished,
                        title: "T".into(),
                        ..Default::default()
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
}
