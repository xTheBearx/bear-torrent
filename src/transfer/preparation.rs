//! Inspect the proposed files, obtain approval and prepare the engine options.

use super::{Action, Activity, Job, Progress, Torrent};
use crate::{
    engine::Engine,
    safety::{self, Risk},
    storage::Partial,
    system,
};
use anyhow::{ensure, Context, Result};
use librqbit::{
    storage::StorageFactoryExt, AddTorrent, AddTorrentOptions, ListOnlyResponse,
};
use std::{
    collections::HashSet,
    path::{Path, PathBuf},
    sync::Arc,
};
use tokio::sync::{mpsc, watch};

/// Saved data is gone: moved, deleted, or on a drive that is not there.
#[derive(Debug)]
pub(super) struct FilesMissing;

impl std::fmt::Display for FilesMissing {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(
            "The downloaded files are no longer in the folder. Put them back, \
             or choose Try again to download them anew.",
        )
    }
}

impl std::error::Error for FilesMissing {}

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

    /// Files can appear while the user is reviewing the proposed writes.
    /// Only allow overwrites that were visible in the original review.
    fn check_existing(&self, original: &Self) -> Result<()> {
        let known: HashSet<_> = original
            .files
            .iter()
            .filter(|f| f.exists)
            .map(|f| f.id)
            .collect();
        ensure!(
            self.files
                .iter()
                .all(|f| !f.exists || known.contains(&f.id)),
            safety::Blocked(
                "files appeared in the folder after the review. \
                 Review the torrent again."
                    .into()
            )
        );
        Ok(())
    }

    fn validated_choice(&self, skipped: &HashSet<usize>) -> Result<Choice> {
        let choice = self.choice(skipped);
        ensure!(choice.files > 0, "no files were chosen");
        ensure!(
            self.most.is_none_or(|most| choice.files <= most),
            "too many files are open. Stop another transfer first"
        );
        Ok(choice)
    }
}

/// Bytes a file really occupies. Unfinished downloads can be sparse.
fn used_space(meta: &std::fs::Metadata) -> u64 {
    #[cfg(unix)]
    return std::os::unix::fs::MetadataExt::blocks(meta) * 512;
    #[cfg(not(unix))]
    meta.len()
}

fn inspect_file(
    base: &Path,
    file: &Wanted,
    folders: &mut HashSet<PathBuf>,
    preview: bool,
) -> Result<ReviewFile> {
    let Wanted { id, path, len } = file;
    let (meta, conflict) = match safety::check_disk(base, path, *len, folders) {
        Ok(meta) => (meta, None),
        Err(e) if preview => (None, Some(safety::clean(&format!("{e:#}")))),
        Err(e) => return Err(e),
    };
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    Ok(ReviewFile {
        id: *id,
        needed: len - meta.as_ref().map_or(0, |m| used_space(m).min(*len)),
        name: path.display().to_string(),
        len: *len,
        exists: meta.is_some(),
        conflict,
        risk: safety::risk(&name),
    })
}

fn review_priority(file: &ReviewFile) -> (bool, u8) {
    (
        file.conflict.is_none(),
        match file.risk {
            Some(Risk::Disguised) => 0,
            Some(Risk::Program) => 1,
            None => 2,
        },
    )
}

fn available_space(base: &Path) -> Option<u64> {
    // Ask the closest existing parent if the folder is missing.
    base.ancestors()
        .find(|p| p.is_dir())
        .and_then(system::free_space)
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
        free: available_space(base),
        most,
        ..Default::default()
    };
    for file in files {
        // All torrent paths have already passed check_paths. Before selection
        // show conflicts on individual rows. Afterwards check only outputs,
        // aborting before the engine opens anything if any of them conflict.
        if accepted.is_some_and(|skipped| skipped.contains(&file.id)) {
            continue;
        }
        r.files.push(inspect_file(
            base,
            file,
            &mut folders,
            accepted.is_none(),
        )?);
    }
    r.files.sort_by_key(review_priority);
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

async fn wait_for_choice(
    rx: &mut mpsc::UnboundedReceiver<Action>,
) -> Option<HashSet<usize>> {
    while let Some(command) = rx.recv().await {
        if let Action::Begin(skipped) = command {
            return Some(skipped);
        }
    }
    None
}

pub(super) struct Inspection<'a> {
    pub engine: &'a Engine,
    pub job: &'a mut Job,
    pub paused: bool,
    pub rx: &'a mut mpsc::UnboundedReceiver<Action>,
    pub tx: &'a watch::Sender<Progress>,
}

struct Listing {
    torrent: Arc<Torrent>,
    title: String,
    files: Arc<Vec<Wanted>>,
}

impl Listing {
    fn new(found: &ListOnlyResponse) -> Result<Self> {
        let torrent = Arc::new(Torrent {
            hash: found.info_hash.as_string(),
            bytes: found.torrent_bytes.to_vec(),
        });
        let title = safety::clean(&found.info.name().unwrap_or_default());
        let files = Arc::new(wanted_files(found)?);
        Ok(Self {
            torrent,
            title,
            files,
        })
    }
}

impl Inspection<'_> {
    async fn look(
        &self,
        listing: &Listing,
        accepted: Option<HashSet<usize>>,
    ) -> Result<Review> {
        let folder = self.job.folder.clone();
        let files = listing.files.clone();
        let most = self.engine.most_files();
        tokio::task::spawn_blocking(move || {
            review(&folder, &files, most, accepted.as_ref())
        })
        .await?
    }

    /// A download with saved data must still find some of its files.
    fn check_saved(&mut self, plan: &Review) -> Result<()> {
        let found = plan.files.iter().any(|f| f.exists);
        ensure!(!self.job.expect_files || found, FilesMissing);
        self.job.expect_files = false;
        Ok(())
    }

    async fn approve(
        &mut self,
        listing: &Listing,
    ) -> Result<Option<Arc<Review>>> {
        let plan =
            Arc::new(self.look(listing, self.job.accepted.clone()).await?);
        if self.job.accepted.is_some() {
            self.check_saved(&plan)?;
            return Ok(Some(plan));
        }
        self.tx.send_replace(Progress {
            activity: Activity::Review,
            title: listing.title.clone(),
            total: plan.choice(&HashSet::new()).bytes,
            review: Some(plan.clone()),
            torrent: Some(listing.torrent.clone()),
            ..Default::default()
        });
        let Some(skipped) = wait_for_choice(self.rx).await else {
            return Ok(None);
        };

        let checked = self.look(listing, Some(skipped.clone())).await?;
        checked.check_existing(&plan)?;
        self.job.accepted = Some(skipped);
        Ok(Some(Arc::new(checked)))
    }

    fn start(&self, listing: Listing, bytes: u64) -> Arc<Vec<Wanted>> {
        let paused = self.paused;
        let Listing {
            title,
            torrent,
            files,
        } = listing;
        self.tx.send_modify(|p| {
            p.started = true;
            p.activity = Activity::Starting { paused };
            p.review = None;
            p.total = bytes;
            p.title = title;
            p.torrent = Some(torrent);
        });
        files
    }

    /// None means the user stopped the transfer while reviewing the files.
    pub(super) async fn prepare(
        mut self,
        mut found: ListOnlyResponse,
    ) -> Result<Option<Prepared>> {
        let listing = Listing::new(&found)?;
        let Some(plan) = self.approve(&listing).await? else {
            return Ok(None);
        };
        let skipped = self
            .job
            .accepted
            .as_ref()
            .context("missing file selection")?;
        let choice = plan.validated_choice(skipped)?;
        let files = self.start(listing, choice.bytes);
        let chosen: HashSet<_> = files
            .iter()
            .map(|f| f.id)
            .filter(|id| !skipped.contains(id))
            .collect();

        let partial = chosen.len() < files.len();
        let options = self.options(&mut found, &chosen, &choice, partial)?;
        Ok(Some(self.build(found, options, chosen, &files)))
    }

    fn build(
        &self,
        found: ListOnlyResponse,
        options: AddTorrentOptions,
        chosen: HashSet<usize>,
        _files: &[Wanted],
    ) -> Prepared {
        Prepared {
            input: AddTorrent::from_bytes(found.torrent_bytes),
            options,
            #[cfg(windows)]
            paths: _files
                .iter()
                .filter(|f| chosen.contains(&f.id))
                .map(|f| self.job.folder.join(&f.path))
                .collect(),
            chosen,
        }
    }

    fn output_folder(&self, found: &ListOnlyResponse) -> Result<String> {
        let output = self.job.folder.join(&found.output_folder);
        Ok(output
            .to_str()
            .context(
                "the folder's name contains characters that cannot be used",
            )?
            .into())
    }

    fn options(
        &self,
        found: &mut ListOnlyResponse,
        chosen: &HashSet<usize>,
        choice: &Choice,
        partial: bool,
    ) -> Result<AddTorrentOptions> {
        let folder = &self.job.folder;
        let mut peers = std::mem::take(&mut found.seen_peers);
        peers.extend(self.job.peer);
        Ok(AddTorrentOptions {
            paused: self.paused,
            overwrite: choice.existing > 0,
            output_folder: Some(self.output_folder(found)?),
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
        })
    }
}

#[cfg(test)]
mod tests;
