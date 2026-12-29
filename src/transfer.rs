use crate::source;
use anyhow::Result;
use librqbit::{
    AddTorrent, AddTorrentOptions, AddTorrentResponse, DhtSessionConfig, ListenerOptions, Session,
    SessionOptions, TorrentStatsState as State,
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
#[derive(Default, Debug)]
pub struct Review {
    pub files: Vec<(String, u64)>,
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
        let result = run(input, folder, seed, None, rx, &tx).await;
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
    let line = text.split_whitespace().collect::<Vec<_>>().join(" ");
    format!("Transfer failed: {line}")
}

/// Bytes a file really occupies. Unfinished downloads can be sparse.
fn used_space(meta: &std::fs::Metadata) -> u64 {
    #[cfg(unix)]
    return std::os::unix::fs::MetadataExt::blocks(meta) * 512;
    #[cfg(not(unix))]
    meta.len()
}

fn review(output: &Path, files: Vec<(PathBuf, u64)>) -> Review {
    let mut r = Review {
        // The folder may not exist yet, so ask about its closest existing parent.
        free: output
            .ancestors()
            .find(|p| p.is_dir())
            .and_then(|p| fs4::available_space(p).ok()),
        ..Default::default()
    };
    for (name, len) in files {
        let mut have = 0;
        if let Ok(meta) = output.join(&name).symlink_metadata() {
            r.existing += 1;
            have = used_space(&meta).min(len);
        }
        r.total += len;
        r.needed += len - have;
        r.files.push((name.display().to_string(), len));
    }
    r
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
        s = open_session(folder, peer.is_some()) => s?,
    };
    let result = transfer(&session, torrent, seed, peer, &mut rx, tx).await;
    session.stop().await;
    result
}

async fn transfer(
    session: &Arc<Session>,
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
    let files = found
        .info
        .iter_file_details()
        .filter(|f| !f.attrs().padding)
        .map(|f| (f.filename.to_pathbuf(), f.len))
        .collect();
    let output = found.output_folder.clone();
    let plan = Arc::new(tokio::task::spawn_blocking(move || review(&output, files)).await?);
    tx.send_replace(Progress {
        phase: Phase::Review,
        title: found.info.name().unwrap_or_default().into_owned(),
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
    let mut ticks = tokio::time::interval(Duration::from_millis(450));
    loop {
        let s = handle.stats();
        if let Some(error) = s.error {
            anyhow::bail!("{error}");
        }
        let paused = matches!(s.state, State::Paused);
        let status = match s.state {
            State::Initializing { .. } => "Checking files",
            State::Paused => "Paused",
            State::Live if s.finished => "Seeding",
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
            title: handle.name().unwrap_or_default(),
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
            vec![("a".into(), 100_000), ("sub/b".into(), 50_000)],
        );
        assert_eq!((r.existing, r.total, r.files.len()), (1, 150_000, 2));
        assert_eq!(r.needed, 50_000);
        assert!(r.free.is_some());
        let missing = review(&dir.path().join("x/y"), vec![("a".into(), 10)]);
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
                assert_eq!(plan.files, [("test.bin".to_string(), 400_000)]);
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
