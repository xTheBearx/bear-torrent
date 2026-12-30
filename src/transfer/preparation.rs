//! Inspect the proposed files, obtain approval and prepare the engine options.

use super::{Action, Activity, Job, Progress, Torrent};
use crate::{
    engine::Engine,
    safety::{self, Risk},
    storage::Partial,
    system,
};
use anyhow::{ensure, Context, Result};
use librqbit::{storage::StorageFactoryExt, AddTorrent, AddTorrentOptions, ListOnlyResponse};
use std::{
    collections::HashSet,
    path::{Path, PathBuf},
    sync::Arc,
};
use tokio::sync::{mpsc, watch};

/// What the torrent would write, shown before anything is saved.
pub struct ReviewFile {
    /// Its number in the torrent.
    pub id: usize,
    pub name: String,
    pub len: u64,
    /// Space still needed for it.
    pub needed: u64,
    pub exists: bool,
    /// This destination cannot be used, even with overwrite permission.
    pub conflict: Option<String>,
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
    pub conflicts: usize,
    pub programs: usize,
    pub disguised: usize,
}

impl Review {
    pub fn choice(&self, skipped: &HashSet<usize>) -> Choice {
        let mut c = Choice::default();
        for f in self.files.iter().filter(|f| !skipped.contains(&f.id)) {
            c.files += 1;
            c.bytes += f.len;
            c.needed += f.needed;
            c.existing += usize::from(f.exists);
            c.conflicts += usize::from(f.conflict.is_some());
            match f.risk {
                Some(Risk::Program) => c.programs += 1,
                Some(Risk::Disguised) => c.disguised += 1,
                None => {}
            }
        }
        c
    }
}

/// Bytes a file really occupies. Unfinished downloads can be sparse.
fn used_space(meta: &std::fs::Metadata) -> u64 {
    #[cfg(unix)]
    return std::os::unix::fs::MetadataExt::blocks(meta) * 512;
    #[cfg(not(unix))]
    meta.len()
}

/// Check the files against the disk. Paths are relative to the download folder.
fn review(
    base: &Path,
    files: &[Wanted],
    most: Option<usize>,
    accepted: Option<&HashSet<usize>>,
) -> Result<Review> {
    let mut folders = HashSet::new();
    let mut r = Review {
        // The folder may not exist yet, so ask about its closest existing parent.
        free: base
            .ancestors()
            .find(|p| p.is_dir())
            .and_then(system::free_space),
        most,
        ..Default::default()
    };
    for Wanted { id, path, len } in files {
        // All torrent paths have already passed check_paths. Before selection
        // show conflicts on individual rows. Afterwards check only outputs,
        // aborting before the engine opens anything if any of them conflict.
        if accepted.is_some_and(|skipped| skipped.contains(id)) {
            continue;
        }
        let (meta, conflict) = match safety::check_disk(base, path, *len, &mut folders) {
            Ok(meta) => (meta, None),
            Err(e) if accepted.is_none() => (None, Some(safety::clean(&format!("{e:#}")))),
            Err(e) => return Err(e),
        };
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        r.files.push(ReviewFile {
            id: *id,
            needed: len - meta.as_ref().map_or(0, |m| used_space(m).min(*len)),
            name: path.display().to_string(),
            len: *len,
            exists: meta.is_some(),
            conflict,
            risk: safety::risk(&name),
        });
    }
    // Put what needs attention where it will be seen.
    r.files.sort_by_key(|f| {
        (
            f.conflict.is_none(),
            match f.risk {
                Some(Risk::Disguised) => 0,
                Some(Risk::Program) => 1,
                None => 2,
            },
        )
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
fn wanted_files(found: &ListOnlyResponse) -> Result<Vec<Wanted>> {
    // The torrent's own folder, below the one that the user chose.
    let root: Vec<_> = found
        .output_folder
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

pub(super) struct Prepared {
    pub input: AddTorrent<'static>,
    pub options: AddTorrentOptions,
    pub chosen: HashSet<usize>,
    #[cfg(windows)]
    pub paths: Vec<PathBuf>,
}

/// None means the user stopped the transfer while reviewing the files.
pub(super) async fn prepare(
    engine: &Engine,
    job: &mut Job,
    found: ListOnlyResponse,
    paused: bool,
    rx: &mut mpsc::UnboundedReceiver<Action>,
    tx: &watch::Sender<Progress>,
) -> Result<Option<Prepared>> {
    let folder = &job.folder;
    let torrent = Arc::new(Torrent {
        hash: found.info_hash.as_string(),
        bytes: found.torrent_bytes.to_vec(),
    });
    let title = safety::clean(&found.info.name().unwrap_or_default());
    let files = Arc::new(wanted_files(&found)?);
    let look = |accepted: Option<HashSet<usize>>| {
        let (folder, files) = (folder.to_path_buf(), files.clone());
        let most = engine.most_files();
        tokio::task::spawn_blocking(move || review(&folder, &files, most, accepted.as_ref()))
    };
    let mut plan = Arc::new(look(job.accepted.clone()).await??);
    let skipped = match &job.accepted {
        Some(skipped) => skipped.clone(),
        None => {
            tx.send_replace(Progress {
                activity: Activity::Review,
                title: title.clone(),
                total: plan.choice(&HashSet::new()).bytes,
                review: Some(plan.clone()),
                torrent: Some(torrent.clone()),
                ..Default::default()
            });
            let skipped = loop {
                match rx.recv().await {
                    Some(Action::Begin(skipped)) => break skipped,
                    None => return Ok(None),
                    _ => {}
                }
            };
            // Time has passed since the review. Never touch a file it did not mention.
            let known: HashSet<_> = plan
                .files
                .iter()
                .filter(|f| f.exists)
                .map(|f| f.id)
                .collect();
            plan = Arc::new(look(Some(skipped.clone())).await??);
            ensure!(
                plan.files
                    .iter()
                    .all(|f| !f.exists || known.contains(&f.id)),
                safety::Blocked(
                    "files appeared in the folder after the review. Review the torrent again."
                        .into()
                )
            );
            job.accepted = Some(skipped.clone());
            skipped
        }
    };
    let choice = plan.choice(&skipped);
    ensure!(choice.files > 0, "no files were chosen");
    ensure!(
        plan.most.is_none_or(|most| choice.files <= most),
        "too many files are open. Stop another transfer first"
    );
    tx.send_modify(|p| {
        p.started = true;
        p.activity = Activity::Starting { paused };
        p.review = None;
        p.total = choice.bytes;
        p.title = title;
        p.torrent = Some(torrent);
    });
    let mut peers = found.seen_peers;
    peers.extend(job.peer);
    let chosen: HashSet<_> = files
        .iter()
        .map(|f| f.id)
        .filter(|id| !skipped.contains(id))
        .collect();
    let partial = chosen.len() < files.len();
    let output = folder.join(&found.output_folder);
    let options = AddTorrentOptions {
        paused,
        overwrite: choice.existing > 0,
        output_folder: Some(
            output
                .to_str()
                .context("the folder's name contains characters that cannot be used")?
                .into(),
        ),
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
    Ok(Some(Prepared {
        input: AddTorrent::from_bytes(found.torrent_bytes),
        options,
        #[cfg(windows)]
        paths: files
            .iter()
            .filter(|f| chosen.contains(&f.id))
            .map(|f| folder.join(&f.path))
            .collect(),
        chosen,
    }))
}

#[cfg(test)]
mod tests {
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
        let choice = |skipped: &[usize]| r.choice(&skipped.iter().copied().collect());
        let expect = |files, bytes, needed, existing, programs| Choice {
            files,
            bytes,
            needed,
            existing,
            programs,
            ..Default::default()
        };
        assert_eq!(choice(&[]), expect(2, 150_000, 50_000, 1, 1));
        assert_eq!(choice(&[0]), expect(1, 50_000, 50_000, 0, 1));
        assert_eq!(choice(&[1]), expect(1, 100_000, 0, 1, 0));
        assert_eq!(choice(&[0, 1]), Choice::default());
        assert!(r.free.is_some());
        let missing = review(&dir.path().join("x/y"), &[wanted(0, "a", 10)], None, None).unwrap();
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
}
