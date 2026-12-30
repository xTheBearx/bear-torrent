//! Validate the metadata parser against the existing local fixtures.

use super::*;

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

type Invalid = (Vec<u8>, &'static str);
fn invalid_layers() -> Vec<Invalid> {
    let layers = b"12:piece layersd32:";
    let start = V2.windows(layers.len()).position(|w| w == layers).unwrap();
    let mut wrong_layer = V2.to_vec();
    // Past the root and "64:", into the first hash.
    wrong_layer[start + layers.len() + 32 + 10] ^= 1;
    vec![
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
    ]
}

fn oversized_paths() -> Vec<u8> {
    let many: Vec<u8> = (0..100_000)
        .flat_map(|i| format!("6:{i:06}d0:d6:lengthi0eee").into_bytes())
        .collect();
    let long = [b"250:".to_vec(), vec![b'n'; 250], b"d".to_vec()].concat();

    [b"d", &*long.repeat(100), &many, &b"e".repeat(101)].concat()
}

const ONE: &[u8] =
    b"d0:d6:lengthi1e11:pieces root32:xxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxee";
fn named(name: &str) -> Vec<u8> {
    [b"d", format!("{}:{name}", name.len()).as_bytes(), ONE, b"e"].concat()
}

fn invalid_trees() -> Vec<Invalid> {
    let nested = |depth| {
        [b"d1:x".repeat(depth), b"de".to_vec(), b"e".repeat(depth)].concat()
    };
    vec![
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
        (with_tree(&oversized_paths()), "too many files"),
        (with_tree(b"de"), "at least one file"),
        (with_tree(ONE), "root must be a directory"),
        (
            with_tree(b"d1:bd0:d6:lengthi0eee1:ad0:d6:lengthi0eeee"),
            "not sorted",
        ),
        (with_tree(b"d1:ad0:d6:lengthi0ee1:xdeee"), "also a folder"),
        (with_tree(b"d1:ad0:d6:lengthi5eeee"), "pieces root"),
    ]
}

#[tokio::test(flavor = "multi_thread", worker_threads = 3)]
async fn hostile_v2_torrents_are_refused() -> Result<()> {
    assert!(list(AddTorrent::from_bytes(with_tree(&named("ok"))), None)
        .await
        .is_ok());

    for (torrent, reason) in invalid_layers().into_iter().chain(invalid_trees())
    {
        let result = list(AddTorrent::from_bytes(torrent), None).await;
        let error = result
            .err()
            .with_context(|| format!("accepted: {reason}"))?;
        assert!(format!("{error:#}").contains(reason), "{reason}: {error:#}");
    }

    Ok(())
}

fn damaged(seed: &mut u64) -> Vec<u8> {
    let mut bytes = V2.to_vec();
    for _ in 0..3 {
        *seed = seed
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        let at = (*seed >> 33) as usize % bytes.len();
        bytes[at] = b"0123456789deli:"[(*seed >> 20) as usize % 15];
    }
    bytes
}

#[tokio::test(flavor = "multi_thread", worker_threads = 3)]
async fn damaged_v2_metadata_exercises_both_parser_outcomes() -> Result<()> {
    // Any other damage may be harmless, but must not crash.
    let session = open_session(&Network::Any, Limits::default(), true).await?;
    let mut accepted = 0;
    let mut seed = 1u64;
    for _ in 0..3000 {
        let bytes = damaged(&mut seed);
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
