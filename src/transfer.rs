use crate::source;
use anyhow::Result;
use librqbit::{Session, SessionOptions, TorrentStatsState as State};
use std::{path::PathBuf, time::Duration};
use tokio::sync::{mpsc, watch};

#[derive(Default, Clone)]
pub struct Progress {
    pub title: String,
    pub status: String,
    pub bytes: u64,
    pub total: u64,
    pub uploaded: u64,
    pub rates: String,
    pub paused: bool,
    pub ready: bool,
    pub done: bool,
}

pub enum Action {
    Pause,
    Resume,
    Stop,
}

pub struct Transfer {
    pub commands: mpsc::UnboundedSender<Action>,
    pub progress: watch::Receiver<Progress>,
}

pub fn start(input: String, folder: PathBuf, seed: bool, recheck: bool) -> Transfer {
    let (commands, rx) = mpsc::unbounded_channel();
    let (tx, progress) = watch::channel(Progress {
        status: "Opening torrent and looking for metadata…".into(),
        ..Default::default()
    });
    tokio::spawn(async move {
        let result = run(input, folder, seed, recheck, None, rx, &tx).await;
        tx.send_modify(|p| {
            p.done = true;
            p.ready = false;
            p.rates.clear();
            p.status = match result {
                Err(e) => format!("Transfer failed: {e:#}"),
                Ok(true) => "Download complete".into(),
                Ok(false) => "Stopped. Files kept on disk.".into(),
            };
        });
    });
    Transfer { commands, progress }
}

async fn run(
    input: String,
    folder: PathBuf,
    seed: bool,
    recheck: bool,
    peer: Option<std::net::SocketAddr>,
    mut rx: mpsc::UnboundedReceiver<Action>,
    tx: &watch::Sender<Progress>,
) -> Result<bool> {
    let torrent = source::parse(input.trim())?;
    std::fs::create_dir_all(&folder)?;
    let session = tokio::select! {
        _ = rx.recv() => return Ok(false),
        s = Session::new_with_opts(folder, SessionOptions {
            disable_dht: peer.is_some(),
            disable_dht_persistence: true,
            listen_port_range: Some(42500..42600),
            ..Default::default()
        }) => s?,
    };
    let result = async {
        let response = tokio::select! {
            _ = rx.recv() => return Ok(false),
            r = session.add_torrent(torrent, Some(librqbit::AddTorrentOptions { overwrite: recheck, initial_peers: peer.map(|p| vec![p]), ..Default::default() })) => r?,
        };
        let handle = response.into_handle().ok_or_else(|| anyhow::anyhow!("Missing torrent handle"))?;
        let mut ticks = tokio::time::interval(Duration::from_millis(450));
        loop {
            let s = handle.stats();
            if let Some(error) = s.error { anyhow::bail!("{error}"); }
            let paused = matches!(s.state, State::Paused);
            let status = match s.state {
                State::Initializing => "Checking files",
                State::Paused => "Paused",
                State::Live if s.finished => "Seeding",
                State::Live => "Downloading",
                State::Error => anyhow::bail!("Torrent engine error"),
            };
            tx.send_replace(Progress {
                title: handle.name().unwrap_or_default(),
                status: status.into(),
                bytes: s.progress_bytes, total: s.total_bytes, uploaded: s.uploaded_bytes,
                rates: s.live.map(|l| format!("Down {}    Up {}", l.download_speed, l.upload_speed)).unwrap_or_default(),
                paused, ready: paused || matches!(s.state, State::Live), done: false,
            });
            if s.finished && !seed { return Ok(true); }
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
    }.await;
    session.stop().await;
    result
}

#[tokio::test(flavor = "multi_thread", worker_threads = 3)]
async fn loopback_transfer() -> Result<()> {
    use librqbit::{create_torrent, AddTorrent, AddTorrentOptions};
    use std::fs;
    let src = tempfile::tempdir()?;
    let dst = tempfile::tempdir()?;
    let file = src.path().join("test.bin");
    let bytes: Vec<_> = (0..400_000).map(|i| (i % 251) as u8).collect();
    fs::write(&file, &bytes)?;
    let meta = create_torrent(&file, Default::default()).await?;
    let metapath = src.path().join("local file.torrent");
    fs::write(&metapath, meta.as_bytes()?)?;
    let server = Session::new_with_opts(
        src.path().into(),
        SessionOptions {
            disable_dht: true,
            listen_port_range: Some(42600..42700),
            ..Default::default()
        },
    )
    .await?;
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
    let addr = ([127, 0, 0, 1], server.tcp_listen_port().unwrap()).into();
    let (_control, rx) = mpsc::unbounded_channel();
    let (tx, progress) = watch::channel(Progress::default());
    let input = url::Url::from_file_path(metapath).unwrap().to_string();
    assert!(
        tokio::time::timeout(
            Duration::from_secs(20),
            run(input, dst.path().into(), false, false, Some(addr), rx, &tx)
        )
        .await??
    );
    assert_eq!(progress.borrow().bytes, bytes.len() as u64);
    assert_eq!(fs::read(dst.path().join("test.bin"))?, bytes);
    // Resolve metadata from the same peer using just the browser link.
    let other = tempfile::tempdir()?;
    let link = format!("magnet:?xt=urn:btih:{}", meta.info_hash().as_string());
    let (control, rx) = mpsc::unbounded_channel();
    let (tx, mut updates) = watch::channel(Progress::default());
    let commands = async {
        updates.wait_for(|p| p.status == "Seeding").await?;
        control.send(Action::Pause)?;
        updates.wait_for(|p| p.paused).await?;
        control.send(Action::Resume)?;
        updates.wait_for(|p| p.status == "Seeding").await?;
        control.send(Action::Stop)?;
        Ok::<_, anyhow::Error>(())
    };
    let (finished, _) = tokio::time::timeout(Duration::from_secs(20), async {
        tokio::try_join!(
            run(link, other.path().into(), true, false, Some(addr), rx, &tx),
            commands
        )
    })
    .await??;
    assert!(!finished);
    assert_eq!(fs::read(other.path().join("test.bin"))?, bytes);
    server.stop().await;
    Ok(())
}
