use crate::{
    safety::{self, Risk},
    source,
};
use anyhow::{ensure, Context, Result};
use librqbit::{
    AddTorrent, AddTorrentOptions, AddTorrentResponse, DhtSessionConfig, ListOnlyResponse,
    ListenerOptions, Session, SessionOptions, TorrentStatsState as State,
};
use std::{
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
    pub name: String,
    pub len: u64,
    pub exists: bool,
    pub risk: Option<Risk>,
}

#[derive(Default)]
pub struct Review {
    pub files: Vec<ReviewFile>,
    pub total: u64,
    /// Files already present in the destination.
    pub existing: usize,
    /// Space still needed, and space available when the system reports it.
    pub needed: u64,
    pub free: Option<u64>,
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
    pub review: Option<Arc<Review>>,
}

pub enum Action {
    /// Accept the review. Existing files are resumed.
    Begin,
    Pause,
    Resume,
    Stop,
}

pub struct Transfer {
    pub commands: mpsc::UnboundedSender<Action>,
    pub progress: watch::Receiver<Progress>,
    pub started: Instant,
}

pub fn start(input: String, folder: PathBuf, seed: bool) -> Transfer {
    let (commands, rx) = mpsc::unbounded_channel();
    let (tx, progress) = watch::channel(Progress {
        status: "Looking for torrent details…".into(),
        ..Default::default()
    });
    tokio::spawn(async move {
        let updates = tx.clone();
        let work = tokio::spawn(async move { run(input, folder, seed, None, rx, &updates).await });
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
fn review(base: &Path, files: &[(PathBuf, u64)]) -> Result<Review> {
    let found = safety::check_disk(base, files)?;
    let mut r = Review {
        // The folder may not exist yet, so ask about its closest existing parent.
        free: base
            .ancestors()
            .find(|p| p.is_dir())
            .and_then(|p| fs4::available_space(p).ok()),
        ..Default::default()
    };
    for ((path, len), meta) in files.iter().zip(found) {
        r.existing += usize::from(meta.is_some());
        r.total += len;
        r.needed += len - meta.as_ref().map_or(0, |m| used_space(m).min(*len));
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        r.files.push(ReviewFile {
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

/// Every file the torrent would create, relative to the download folder.
fn wanted_files(found: &ListOnlyResponse, base: &Path) -> Result<Vec<(PathBuf, u64)>> {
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
    let (paths, sizes): (Vec<_>, Vec<_>) = found
        .info
        .iter_file_details()
        .filter(|f| !f.attrs().padding)
        .map(|f| {
            let parts = f.filename.iter_components().map(|c| c.into_owned());
            (root.iter().cloned().chain(parts).collect::<Vec<_>>(), f.len)
        })
        .unzip();
    safety::check_paths(&paths, cfg!(windows))?;
    #[cfg(unix)]
    safety::check_open_files(paths.len())?;
    let files = paths.iter().map(|p| p.iter().collect()).zip(sizes);
    Ok(files.collect())
}

async fn open_session(folder: PathBuf, local_only: bool) -> Result<Arc<Session>> {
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
    peer: Option<std::net::SocketAddr>,
    mut rx: mpsc::UnboundedReceiver<Action>,
    tx: &watch::Sender<Progress>,
) -> Result<bool> {
    let torrent = source::parse(input.trim())?;
    let session = tokio::select! {
        _ = rx.recv() => return Ok(false),
        s = open_session(folder.clone(), peer.is_some()) => s?,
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
        total: plan.total,
        review: Some(plan.clone()),
        ..Default::default()
    });
    loop {
        match rx.recv().await {
            Some(Action::Begin) => break,
            None | Some(Action::Stop) => return Ok(false),
            _ => {}
        }
    }

    // Time has passed since the review. Never touch a file it did not mention.
    ensure!(
        look().await??.existing <= plan.existing,
        "{}files appeared in the folder after the review. Review the torrent again.",
        safety::BLOCKED
    );
    let mut peers = found.seen_peers;
    peers.extend(peer);
    let options = AddTorrentOptions {
        overwrite: plan.existing > 0,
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
            .map(|(p, _)| folder.join(p))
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
            bytes: s.progress_bytes,
            total: s.total_bytes,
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

    #[test]
    fn review_counts_existing_files_and_space() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join("a"), vec![1; 100_000]).unwrap();
        let r = review(
            dir.path(),
            &[("a".into(), 100_000), ("sub/b.exe".into(), 50_000)],
        )
        .unwrap();
        // Programs come first.
        assert_eq!(
            (r.files[0].risk, r.files[0].exists),
            (Some(Risk::Program), false)
        );
        assert!(r.files[1].exists);
        assert_eq!((r.existing, r.total, r.files.len()), (1, 150_000, 2));
        assert_eq!(r.needed, 50_000);
        assert!(r.free.is_some());
        let missing = review(&dir.path().join("x/y"), &[("a".into(), 10)]).unwrap();
        assert_eq!((missing.existing, missing.needed), (0, 10));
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
        let server = open_session(src.path().into(), true).await?;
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
                assert_eq!((plan.existing, plan.total), (existing, 400_000));
                assert_eq!(
                    (&*plan.files[0].name, plan.files[0].len),
                    ("test.bin", 400_000)
                );
                assert_eq!(dst.path().join("test.bin").exists(), existing == 1);
                control.send(Action::Begin)?;
                Ok::<_, anyhow::Error>(())
            };
            let (finished, _) = tokio::time::timeout(Duration::from_secs(20), async {
                tokio::try_join!(
                    run(input.clone(), dst.path().into(), false, Some(addr), rx, &tx),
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
            control.send(Action::Begin)?;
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
                run(link, other.path().into(), true, Some(addr), rx, &tx),
                commands
            )
        })
        .await??;
        assert!(!finished);
        assert_eq!(fs::read(other.path().join("test.bin"))?, bytes);
        server.stop().await;
        Ok(())
    }
}
