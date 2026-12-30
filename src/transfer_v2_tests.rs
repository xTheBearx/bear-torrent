//! BitTorrent v2. The torrents in testdata were made by libtorrent 2.1.3 from
//! the files below, so accepting these files as complete means that both agree
//! on every hash.

use super::*;
use crate::{
    engine::{open_session, Limits},
    network::{Choice as Allow, Network},
    source,
};
use anyhow::Context;
use librqbit::{
    AddTorrent, AddTorrentOptions, AddTorrentResponse, ListOnlyResponse,
    Session, TorrentStatsState as State,
};
use std::{
    fs,
    io::{Read, Write},
    net::{Shutdown, SocketAddr, TcpListener, TcpStream},
    path::Path,
    time::Duration,
};

const V2: &[u8] = include_bytes!("testdata/v2.torrent");
const HYBRID: &[u8] = include_bytes!("testdata/hybrid.torrent");
const LARGE: &[u8] = include_bytes!("testdata/v2-large.torrent");
const V2_LINK: &str = "magnet:?xt=urn:btmh:1220\
    61f507f8b6fd54765180cfd6009d2ee602455b8fb0e9f705b84829461e34e7a7";
const HYBRID_V2_LINK: &str = "magnet:?xt=urn:btmh:1220\
    81089591bd5a9ba7659274bc3c0a55d8843f9c5cacdae9f47c7f46221cc13e06";
const HYBRID_V1: &str = "1145386e4a5e3babd2905e6a8b27d7828025497a";
const LARGE_LINK: &str = "magnet:?xt=urn:btmh:1220\
    8b07b817cea018a4b20322522965455dd5c4f55c66d6334a426ad69035c879ea";

/// The pieces have 32 KiB.
const FILES: [(&str, usize); 8] = [
    ("a-empty", 0),
    ("b-byte", 1),
    ("c-small", 5000),
    ("d-piece", 32768),
    ("e-more", 32769),
    ("f-many", 32768 * 6),
    ("sub/g-odd", 32768 * 5 + 16384 + 777),
    ("sub/h-end", 20001),
];

fn content(file: usize) -> Vec<u8> {
    (0..FILES[file].1)
        .map(|i| (i * (file + 3) % 251) as u8)
        .collect()
}

fn write_files(base: &Path) {
    for (i, (name, _)) in FILES.iter().enumerate() {
        let path = base.join("set").join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, content(i)).unwrap();
    }
}

/// Share files that are already complete.
async fn share(
    torrent: &'static [u8],
    base: &Path,
) -> Result<(SocketAddr, Arc<Session>)> {
    let server = open_session(&Network::Any, Limits::default(), true).await?;
    // An explicit folder is used as it is, without the torrent's name.
    let set = base.join("set");
    let folder = if set.is_dir() { &set } else { base };
    let options = AddTorrentOptions {
        overwrite: true,
        output_folder: Some(folder.display().to_string()),
        ..Default::default()
    };
    let handle = server
        .add_torrent(AddTorrent::from_bytes(torrent), Some(options))
        .await?
        .into_handle()
        .unwrap();
    handle.wait_until_initialized().await?;
    assert!(handle.stats().finished, "the files do not match the hashes");
    let port = server.listen_addr().unwrap().port();
    Ok((([127, 0, 0, 1], port).into(), server))
}

/// Download the files whose name the filter accepts. Pauses at the end and
/// seeds again.
async fn download(
    input: &str,
    folder: &Path,
    peer: SocketAddr,
    want: impl Fn(&str) -> bool,
) -> Result<Choice> {
    let (control, rx) = mpsc::unbounded_channel();
    let (tx, mut updates) = watch::channel(Progress::default());
    let engine = Engine::new(Limits::default(), Allow::Any, true);
    let job = Job {
        input: input.into(),
        folder: folder.into(),
        seed: true,
        accepted: None,
        peer: Some(peer),
    };
    let work = run(&engine, job, rx, &tx);
    let commands = async move {
        let p = updates
            .wait_for(|p| p.phase() == Phase::Review)
            .await?
            .clone();
        let plan = p.review.unwrap();
        let skipped: HashSet<_> = plan
            .files
            .iter()
            .filter(|f| !want(&f.name.replace('\\', "/")))
            .map(|f| f.id)
            .collect();
        let choice = plan.choice(&skipped);
        control.send(Action::Begin(skipped))?;
        let p = updates.wait_for(|p| p.finished).await?.clone();
        // Padding is not counted.
        assert_eq!((p.bytes, p.total), (choice.bytes, choice.bytes));
        control.send(Action::Pause)?;
        updates.wait_for(|p| p.phase() == Phase::Paused).await?;
        control.send(Action::Resume)?;
        updates
            .wait_for(|p| p.activity == Activity::Seeding)
            .await?;
        drop(control);
        Ok(choice)
    };
    let both = async { tokio::try_join!(work, commands) };
    Ok(tokio::time::timeout(Duration::from_secs(30), both)
        .await??
        .1)
}

/// A torrent file on disk. The folder must be kept.
fn saved(torrent: &[u8]) -> (tempfile::TempDir, String) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("x.torrent");
    fs::write(&path, torrent).unwrap();
    let path = path.display().to_string();
    (dir, path)
}

fn check_files(base: &Path, want: impl Fn(&str) -> bool) {
    for (i, (name, _)) in FILES.iter().enumerate() {
        let got = fs::read(base.join("set").join(name)).ok();
        assert!(got == want(name).then(|| content(i)), "{name}");
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 3)]
async fn v2_torrents_are_downloaded_repaired_and_shared() -> Result<()> {
    let src = tempfile::tempdir()?;
    write_files(src.path());
    let (addr, server) = share(V2, src.path()).await?;
    let (_keep, file) = saved(V2);
    for input in [&file, V2_LINK] {
        let dst = tempfile::tempdir()?;
        let choice = download(input, dst.path(), addr, |_| true).await?;
        assert_eq!((choice.files, choice.existing), (FILES.len(), 0));
        check_files(dst.path(), |_| true);

        // Damage the middle, the short last block and the length.
        let at = |name: &str| dst.path().join("set").join(name);
        for (i, name, byte) in
            [(5, "f-many", 32768 * 3 + 9), (7, "sub/h-end", 20000)]
        {
            let mut bytes = content(i);
            bytes[byte] ^= 1;
            fs::write(at(name), bytes)?;
        }
        fs::write(at("sub/g-odd"), &content(6)[..40_000])?;
        let choice = download(input, dst.path(), addr, |_| true).await?;
        assert_eq!(choice.existing, FILES.len());
        check_files(dst.path(), |_| true);
    }
    for some in [&["e-more"][..], &["b-byte", "sub/g-odd"], &["d-piece"]] {
        let want = |name: &str| some.iter().any(|s| name.ends_with(s));
        let dst = tempfile::tempdir()?;
        download(V2_LINK, dst.path(), addr, want).await?;
        check_files(dst.path(), want);
    }
    server.stop().await;
    Ok(())
}

/// The hashes of this file's 513 pieces need two messages.
#[tokio::test(flavor = "multi_thread", worker_threads = 3)]
async fn v2_piece_hashes_come_in_parts() -> Result<()> {
    let src = tempfile::tempdir()?;
    let bytes: Vec<_> =
        (0..16384 * 512 + 5).map(|i| (i * 3 % 251) as u8).collect();
    fs::write(src.path().join("large.bin"), &bytes)?;
    let (addr, server) = share(LARGE, src.path()).await?;
    let dst = tempfile::tempdir()?;
    download(LARGE_LINK, dst.path(), addr, |_| true).await?;
    assert!(fs::read(dst.path().join("large.bin"))? == bytes);
    server.stop().await;
    Ok(())
}

async fn list(
    input: AddTorrent<'static>,
    peer: Option<SocketAddr>,
) -> Result<ListOnlyResponse> {
    let session = open_session(&Network::Any, Limits::default(), true).await?;
    let options = AddTorrentOptions {
        list_only: true,
        initial_peers: peer.map(|p| vec![p]),
        ..Default::default()
    };
    let limit = Duration::from_secs(20);
    let found =
        tokio::time::timeout(limit, session.add_torrent(input, Some(options)))
            .await??;
    match found {
        AddTorrentResponse::ListOnly(found) => Ok(found),
        _ => anyhow::bail!("not a list"),
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 3)]
async fn hybrid_torrents_are_used_as_v1() -> Result<()> {
    let src = tempfile::tempdir()?;
    write_files(src.path());
    // Found through its v2 hash, as from a client that prefers v2.
    let v2 = V2_LINK.len() - 64;
    let hash = &HYBRID_V2_LINK[v2..v2 + 40];
    let (addr, server) = share(HYBRID, src.path()).await?;
    let (_, port) = change_messages(addr, |_| {}, Some((hash, HYBRID_V1)));
    let found = list(source::parse(HYBRID_V2_LINK)?, Some(port)).await?;
    assert_eq!(found.info_hash.as_string(), HYBRID_V1);
    assert!(found.info.info().v2.is_none());

    let (_keep, file) = saved(HYBRID);
    let link = format!("magnet:?xt=urn:btih:{HYBRID_V1}");
    for (input, peer) in [(&*file, addr), (&link, addr)] {
        let dst = tempfile::tempdir()?;
        let want = |name: &str| !name.ends_with("f-many");
        download(input, dst.path(), peer, want).await?;
        check_files(dst.path(), want);
    }
    server.stop().await;
    Ok(())
}

/// Stand between two peers and change messages from the second. The message
/// starts at its type. Can also translate the hash in the greetings. Counts
/// connections.
fn change_messages(
    to: SocketAddr,
    change: impl Fn(&mut Vec<u8>) + Clone + Send + 'static,
    hashes: Option<(&str, &str)>,
) -> (Arc<std::sync::atomic::AtomicUsize>, SocketAddr) {
    let bytes = |s: &str| -> Vec<u8> {
        let hex = |i| u8::from_str_radix(&s[i..i + 2], 16).unwrap();
        (0..40).step_by(2).map(hex).collect()
    };
    let hashes = hashes.map(|(a, b)| (bytes(a), bytes(b)));
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let count = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let counter = count.clone();
    std::thread::spawn(move || {
        for a in listener.incoming() {
            counter.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            let (a, b) = (a.unwrap(), TcpStream::connect(to).unwrap());
            let (change, hashes) = (change.clone(), hashes.clone());
            std::thread::spawn(move || relay(a, b, change, hashes));
        }
    });
    (count, addr)
}

fn relay(
    mut a: TcpStream,
    mut b: TcpStream,
    change: impl Fn(&mut Vec<u8>),
    hashes: Option<(Vec<u8>, Vec<u8>)>,
) -> std::io::Result<()> {
    let mut hello = [0; 68];
    a.read_exact(&mut hello)?;
    if let Some((_, theirs)) = &hashes {
        hello[28..48].copy_from_slice(theirs);
    }
    b.write_all(&hello)?;
    b.read_exact(&mut hello)?;
    if let Some((ours, _)) = &hashes {
        hello[28..48].copy_from_slice(ours);
    }
    a.write_all(&hello)?;
    let (mut from, mut to) = (a.try_clone()?, b.try_clone()?);
    std::thread::spawn(move || {
        let _ = std::io::copy(&mut from, &mut to);
        let _ = to.shutdown(Shutdown::Both);
    });
    loop {
        let mut len = [0; 4];
        b.read_exact(&mut len)?;
        let mut message = vec![0; u32::from_be_bytes(len) as usize];
        b.read_exact(&mut message)?;
        if !message.is_empty() {
            change(&mut message);
        }
        a.write_all(&(message.len() as u32).to_be_bytes())?;
        a.write_all(&message)?;
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 3)]
async fn wrong_v2_data_from_a_peer_is_refused() -> Result<()> {
    let src = tempfile::tempdir()?;
    write_files(src.path());
    let (addr, server) = share(V2, src.path()).await?;
    let changes: [fn(&mut Vec<u8>); 6] = [
        // A wrong hash, too few, an answer to another question, and none.
        |m| {
            if m[0] == 22 {
                m[49] ^= 1;
            }
        },
        |m| {
            if m[0] == 22 {
                m.truncate(49 + 32);
            }
        },
        |m| {
            if m[0] == 22 {
                m[40] ^= 1;
            }
        },
        |m| {
            if m[0] == 22 {
                m[0] = 23;
                m.truncate(49);
            }
        },
        // A changed info dict, and one that arrives in place of the hashes.
        |m| *m.last_mut().unwrap() ^= u8::from(m[0] == 20 && m[1] == 3),
        |m| {
            if m[0] == 22 {
                *m = b"\x14\x03d8:msg_typei1e5:piecei0e10:total_sizei1eex"
                    .to_vec();
            }
        },
    ];
    for (i, change) in changes.into_iter().enumerate() {
        let (count, port) = change_messages(addr, change, None);
        let result = list(source::parse(V2_LINK)?, Some(port)).await;
        let error =
            result.err().with_context(|| format!("{i} was accepted"))?;
        // Every known peer was tried and none could help.
        assert!(format!("{error:#}").contains("exhausted"), "{i}: {error:#}");
        assert!(count.load(std::sync::atomic::Ordering::SeqCst) > 0);
    }

    // Damaged data is thrown away and asked for again.
    let first = Arc::new(std::sync::atomic::AtomicBool::new(true));
    let damage = move |m: &mut Vec<u8>| {
        if m[0] == 7 && first.swap(false, std::sync::atomic::Ordering::SeqCst) {
            m[9] ^= 1;
        }
    };
    let (count, port) = change_messages(addr, damage, None);
    let dst = tempfile::tempdir()?;
    let (_keep, file) = saved(V2);
    download(&file, dst.path(), port, |_| true).await?;
    check_files(dst.path(), |_| true);
    assert!(count.load(std::sync::atomic::Ordering::SeqCst) > 1);
    server.stop().await;
    Ok(())
}

/// Replace a part of the torrent file, which must be there once.
fn edited(from: &[u8], to: &[u8]) -> Vec<u8> {
    let found: Vec<_> = (0..V2.len())
        .filter(|i| V2[*i..].starts_with(from))
        .collect();
    assert_eq!(found.len(), 1, "{}", String::from_utf8_lossy(from));
    [&V2[..found[0]], to, &V2[found[0] + from.len()..]].concat()
}

/// A v2 torrent with this file tree.
fn with_tree(tree: &[u8]) -> Vec<u8> {
    let end = b"12:meta versioni2e4:name1:x12:piece lengthi16384eee";
    [b"d4:infod9:file tree", tree, end].concat()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 3)]
async fn hostile_v2_torrents_are_refused() -> Result<()> {
    let layers = b"12:piece layersd32:";
    let start = V2.windows(layers.len()).position(|w| w == layers).unwrap();
    let mut wrong_layer = V2.to_vec();
    // Past the root and "64:", into the first hash.
    wrong_layer[start + layers.len() + 32 + 10] ^= 1;
    let nested = |depth| {
        [b"d1:x".repeat(depth), b"de".to_vec(), b"e".repeat(depth)].concat()
    };
    let many: Vec<u8> = (0..100_000)
        .flat_map(|i| format!("6:{i:06}d0:d6:lengthi0eee").into_bytes())
        .collect();
    let long = [b"250:".to_vec(), vec![b'n'; 250], b"d".to_vec()].concat();
    let long_paths =
        [b"d", &*long.repeat(100), &many, &b"e".repeat(101)].concat();
    let one =
        b"d0:d6:lengthi1e11:pieces root32:xxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxee";
    let named = |name: &str| {
        [b"d", format!("{}:{name}", name.len()).as_bytes(), one, b"e"].concat()
    };
    assert!(list(AddTorrent::from_bytes(with_tree(&named("ok"))), None)
        .await
        .is_ok());

    for (torrent, reason) in [
        (wrong_layer, "root mismatch"),
        ([&V2[..start], b"e"].concat(), "missing piece_layers"),
        (
            edited(b"meta versioni2e", b"meta versioni3e"),
            "meta_version: 3",
        ),
        (
            edited(b"piece lengthi32768e", b"piece lengthi0e"),
            "piece length",
        ),
        (
            edited(b"piece lengthi32768e", b"piece lengthi32767e"),
            "piece length",
        ),
        (
            edited(b"piece lengthi32768e", b"piece lengthi65536e"),
            "wrong size",
        ),
        (
            edited(b"lengthi5000e", b"lengthi999999999999999e"),
            "too large",
        ),
        (
            edited(b"lengthi5000e", b"lengthi40000e"),
            "missing piece_layers",
        ),
        (with_tree(&named("..")), "traversal"),
        (with_tree(&named(".")), "\".\""),
        (with_tree(&named("a/b")), "separator"),
        (with_tree(&nested(100_000)), "depth"),
        (with_tree(&nested(100)), "at least one file"),
        (with_tree(&long_paths), "too many files"),
        (with_tree(b"de"), "at least one file"),
        (with_tree(&one[..]), "root must be a directory"),
        (
            with_tree(b"d1:bd0:d6:lengthi0eee1:ad0:d6:lengthi0eeee"),
            "not sorted",
        ),
        (with_tree(b"d1:ad0:d6:lengthi0ee1:xdeee"), "also a folder"),
        (with_tree(b"d1:ad0:d6:lengthi5eeee"), "pieces root"),
    ] {
        let result = list(AddTorrent::from_bytes(torrent), None).await;
        let error = result
            .err()
            .with_context(|| format!("accepted: {reason}"))?;
        assert!(format!("{error:#}").contains(reason), "{reason}: {error:#}");
    }

    Ok(())
}

#[tokio::test(flavor = "multi_thread", worker_threads = 3)]
async fn damaged_v2_metadata_exercises_both_parser_outcomes() -> Result<()> {
    // Any other damage may be harmless, but must not crash.
    let session = open_session(&Network::Any, Limits::default(), true).await?;
    let mut accepted = 0;
    let mut seed = 1u64;
    for _ in 0..3000 {
        let mut bytes = V2.to_vec();
        for _ in 0..3 {
            seed = seed
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            let at = (seed >> 33) as usize % bytes.len();
            bytes[at] = b"0123456789deli:"[(seed >> 20) as usize % 15];
        }
        let options = AddTorrentOptions {
            list_only: true,
            ..Default::default()
        };
        // With list_only nothing is searched for or written.
        if session
            .add_torrent(AddTorrent::from_bytes(bytes), Some(options))
            .await
            .is_ok()
        {
            accepted += 1;
        }
    }
    // Both ways out were tested.
    assert!((1..3000).contains(&accepted), "{accepted}");
    Ok(())
}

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

#[tokio::test(flavor = "current_thread")]
async fn review_regression_pause_during_initial_check() -> Result<()> {
    use std::future::{poll_fn, Future};
    use std::task::Poll;

    let (_keep, file) = saved(LARGE);
    let dst = tempfile::tempdir()?;
    // An ordinary existing download queued for verification.
    fs::File::create(dst.path().join("large.bin"))?.set_len(16384 * 512 + 5)?;
    let job = Job {
        input: file,
        folder: dst.path().to_path_buf(),
        seed: true,
        accepted: Some(HashSet::new()),
        peer: None,
    };
    let engine = Engine::new(Limits::default(), Allow::Any, true);
    let lease = engine.lease().await?;
    let (control, rx) = mpsc::unbounded_channel();
    let (tx, progress) = watch::channel(Progress::default());
    let mut work = Box::pin(run(&engine, job, rx, &tx));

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
    let state = || {
        lease
            .session
            .with_torrents(|items| items.next().unwrap().1.stats().state)
    };
    let commands = async move {
        let mut updates = progress;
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
    };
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
        peer: None,
    };
    let mut item = crate::list::Item::new(1, job);
    item.start(&engine, |_| {});
    let review = review_wait_for(&item, |p| p.phase() == Phase::Review).await?;
    assert_eq!(review.phase(), Phase::Review, "{:?}", review.activity);
    item.task
        .as_ref()
        .unwrap()
        .commands
        .send(Action::Begin(HashSet::new()))?;
    let mut snapshot =
        review_wait_for(&item, |p| p.phase() == Phase::Complete).await?;
    assert_eq!(snapshot.phase(), Phase::Complete, "{:?}", snapshot.activity);
    item.sync(Some(&store), true)?;
    // Simulate a terminal transfer failure after the user accepted the review.
    snapshot.activity = Activity::Failed(Failure::Other("Demo".into()));
    snapshot.finished = false;
    item.task.as_mut().unwrap().progress = watch::channel(snapshot).1;
    item.sync(Some(&store), true)?;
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
        peer: None,
    };
    let task = start(&engine, job, |_| {});
    let mut rx = task.progress.clone();
    let work = async {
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
    };
    tokio::time::timeout(Duration::from_secs(15), work).await??;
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
        peer: None,
    };
    let task = start(&engine, job.clone(), |_| {});
    let mut rx = task.progress.clone();
    let work = async {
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
        fs::write(src.path().join("set/b-byte"), b"other user file")?;
        let task = start(
            &engine,
            Job {
                accepted: Some(HashSet::from([skip])),
                ..job.clone()
            },
            |_| {},
        );
        let mut again = task.progress.clone();
        let result = again.wait_for(|p| p.phase().ended()).await?.clone();
        assert_eq!(result.phase(), Phase::Complete, "{:?}", result.activity);

        // A new review identifies the conflict so the user can exclude it.
        // The transfer must still reject an attempt to include that file.
        for (skipped, expected) in [
            (HashSet::new(), Phase::Failed),
            (HashSet::from([skip]), Phase::Complete),
        ] {
            let task = start(&engine, job.clone(), |_| {});
            let mut updates = task.progress.clone();
            let review = updates
                .wait_for(|p| p.phase() == Phase::Review)
                .await?
                .review
                .clone()
                .unwrap();
            assert_eq!(review.files[0].id, skip);
            assert!(review.files[0].conflict.is_some());
            assert_eq!(
                review.choice(&skipped).conflicts,
                usize::from(skipped.is_empty())
            );
            task.commands.send(Action::Begin(skipped))?;
            let result = updates.wait_for(|p| p.phase().ended()).await?.clone();
            assert_eq!(result.phase(), expected, "{:?}", result.activity);
        }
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
