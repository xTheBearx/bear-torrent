//! The transfers in the window, and the copy on disk that brings them back.

use crate::{
    diagnostics,
    engine::Engine,
    transfer::{self, Activity, Job, News, Phase, Progress, Torrent, Transfer},
};
use anyhow::{ensure, Context, Result};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeSet, HashMap, HashSet},
    fs,
    io::Write,
    path::{Path, PathBuf},
    sync::{mpsc, Arc, Mutex},
    time::{Duration, Instant},
};

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Debug)]
#[serde(rename_all = "lowercase")]
enum State {
    /// Goes on when the app opens.
    Running,
    Stopped,
    Done,
}

/// What is kept about a transfer, beside its .torrent file.
#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
struct Saved {
    /// Its place in the list.
    order: u64,
    title: String,
    folder: PathBuf,
    skipped: BTreeSet<usize>,
    seed: bool,
    state: State,
    bytes: u64,
    total: u64,
}

/// Only this worker writes the list. A slow profile drive must not block UI
/// events or hold a progress borrow that stops the transfer itself.
pub struct Store {
    files: Files,
    requests: mpsc::Sender<Request>,
    warning: Arc<Mutex<Option<String>>>,
}

enum Change {
    Save(Saved, Arc<Torrent>),
    Remove,
}

enum Request {
    Change(String, Change),
    Flush(mpsc::Sender<Result<()>>),
}

impl Store {
    pub fn new(folder: PathBuf) -> Result<Self> {
        fs::create_dir_all(&folder)?;
        fs::read_dir(&folder)?;
        let files = Files(folder);
        let (requests, incoming) = mpsc::channel();
        let warning = Arc::new(Mutex::new(None));
        let worker = files.clone();
        let status = warning.clone();
        std::thread::Builder::new()
            .name("transfer list".into())
            .spawn(move || worker.write_list(incoming, status))?;
        Ok(Self {
            files,
            requests,
            warning,
        })
    }

    fn change(&self, hash: &str, change: Change) -> Result<()> {
        self.requests
            .send(Request::Change(hash.into(), change))
            .map_err(|_| anyhow::anyhow!("the list writer stopped"))
    }

    pub fn warning(&self) -> Option<String> {
        self.warning.lock().unwrap().clone()
    }

    /// A nonblocking barrier. The writer replies with the result for *this*
    /// point in the queue, before any subsequent requests can change it.
    pub fn request_flush(&self) -> Result<mpsc::Receiver<Result<()>>> {
        let (tx, rx) = mpsc::channel();
        self.requests
            .send(Request::Flush(tx))
            .map_err(|_| anyhow::anyhow!("the list writer stopped"))?;
        Ok(rx)
    }

    /// Only called on a new store, before the first window update can write.
    pub fn restore(&self) -> Result<Restored> {
        self.files.load()
    }

    #[cfg(test)]
    pub fn flush(&self) -> Result<()> {
        self.request_flush()?
            .recv_timeout(Duration::from_secs(10))?
    }

    #[cfg(test)]
    pub fn load(&self) -> Vec<Item> {
        self.flush().unwrap();
        self.restore().unwrap().items
    }
}

/// Retain partial results and the original cause even if one row is unreadable.
#[derive(Default)]
pub struct Restored {
    pub items: Vec<Item>,
    pub skipped: usize,
    pub first_error: Option<anyhow::Error>,
}

impl Restored {
    fn skip(&mut self, error: anyhow::Error) {
        self.skipped += 1;
        diagnostics::error("restore record", &error);
        self.first_error.get_or_insert(error);
    }
}

#[derive(Clone)]
struct Files(PathBuf);

impl Files {
    fn apply(&self, hash: &str, change: &Change) -> Result<()> {
        match change {
            Change::Save(saved, torrent) => {
                self.save(hash, saved, &torrent.bytes)
            }
            Change::Remove => self.remove(hash),
        }
    }

    fn write_list(
        &self,
        incoming: mpsc::Receiver<Request>,
        warning: Arc<Mutex<Option<String>>>,
    ) {
        const RETRY: Duration = Duration::from_secs(2);
        let mut pending = HashMap::<String, Change>::new();
        let mut retry_at = Instant::now() + RETRY;
        loop {
            let request = if pending.is_empty() {
                incoming
                    .recv()
                    .map_err(|_| mpsc::RecvTimeoutError::Disconnected)
            } else {
                incoming.recv_timeout(
                    retry_at.saturating_duration_since(Instant::now()),
                )
            };
            let mut flushed = None;
            let mut error = None;
            match request {
                Ok(Request::Change(hash, change)) => {
                    // Never retry a failed save after a newer remove (or vice
                    // versa).
                    pending.remove(&hash);
                    if let Err(e) = self.apply(&hash, &change) {
                        if pending.is_empty() {
                            retry_at = Instant::now() + RETRY;
                        }
                        pending.insert(hash, change);
                        error = Some(e);
                    }
                }
                Ok(Request::Flush(done)) => flushed = Some(done),
                Err(mpsc::RecvTimeoutError::Timeout) => {}
                Err(mpsc::RecvTimeoutError::Disconnected) => break,
            }
            if flushed.is_some()
                || (!pending.is_empty() && Instant::now() >= retry_at)
            {
                pending.retain(|hash, change| match self.apply(hash, change) {
                    Ok(()) => false,
                    Err(e) => {
                        error = Some(e);
                        true
                    }
                });
                retry_at = Instant::now() + RETRY;
            }
            let mut warning = warning.lock().unwrap();
            if pending.is_empty() {
                *warning = None;
            } else if let Some(error) = error {
                let message = format!("{error:#}");
                if warning.as_ref() != Some(&message) {
                    diagnostics::error("save list", &error);
                }
                *warning = Some(message);
            }
            if let Some(done) = flushed {
                let result = match warning.as_deref() {
                    Some(message) => Err(anyhow::anyhow!("{message}")),
                    None => Ok(()),
                };
                let _ = done.send(result);
            }
        }
    }

    fn torrent(&self, hash: &str) -> PathBuf {
        self.0.join(format!("{hash}.torrent"))
    }

    fn details(&self, hash: &str) -> PathBuf {
        self.0.join(format!("{hash}.json"))
    }

    /// Never leaves half a file, even if the computer stops now.
    fn write(&self, path: &Path, bytes: &[u8]) -> Result<()> {
        let mut file = tempfile::NamedTempFile::new_in(&self.0)?;
        file.write_all(bytes)?;
        file.as_file().sync_all()?;
        file.persist(path)?;
        Ok(())
    }

    fn save(&self, hash: &str, saved: &Saved, torrent: &[u8]) -> Result<()> {
        let path = self.torrent(hash);
        if !path.exists() {
            self.write(&path, torrent)?;
        }
        self.write(&self.details(hash), &serde_json::to_vec_pretty(saved)?)
    }

    fn remove(&self, hash: &str) -> Result<()> {
        for path in [self.details(hash), self.torrent(hash)] {
            match fs::remove_file(path) {
                // A missing directory can indicate a disconnected drive.
                Err(e)
                    if e.kind() == std::io::ErrorKind::NotFound
                        && self.0.is_dir() => {}
                result => result?,
            }
        }
        Ok(())
    }

    fn read(&self, path: &Path) -> Result<(String, Saved)> {
        let hash = path.file_stem().and_then(|s| s.to_str()).context("name")?;
        ensure!(
            hash.len() == 40 && hash.bytes().all(|b| b.is_ascii_hexdigit()),
            "Invalid record name."
        );
        let meta = self
            .torrent(hash)
            .metadata()
            .context("Cannot read the saved torrent")?;
        ensure!(meta.is_file(), "The saved torrent is not a file.");
        let bytes = fs::read(path).context("Cannot read the saved record")?;
        let saved: Saved =
            serde_json::from_slice(&bytes).context("Invalid saved record")?;
        ensure!(saved.folder.is_absolute(), "Invalid download folder.");
        Ok((hash.into(), saved))
    }

    fn load(&self) -> Result<Restored> {
        let mut report = Restored::default();
        let mut all = Vec::new();
        for entry in
            fs::read_dir(&self.0).context("Cannot open the download list")?
        {
            let path = match entry {
                Ok(entry) => entry.path(),
                Err(error) => {
                    report.skip(error.into());
                    continue;
                }
            };
            if path.extension().is_some_and(|e| e == "json") {
                match self.read(&path) {
                    Ok(record) => all.push(record),
                    Err(error) => report.skip(error),
                }
            }
        }
        all.sort_by_key(|(_, s)| s.order);
        let restore = |(hash, saved): (String, Saved)| Item {
            id: saved.order,
            job: Job {
                input: self.torrent(&hash).display().to_string(),
                folder: saved.folder.clone(),
                seed: saved.seed,
                accepted: None,
                peer: None,
            },
            skipped: saved.skipped.iter().copied().collect(),
            overwrite: true,
            begun: true,
            accepted_torrent: None,
            task: None,
            hash: Some(hash),
            saved: Some(saved),
        };
        report.items = all.into_iter().map(restore).collect();
        Ok(report)
    }
}

pub struct Item {
    pub id: u64,
    pub job: Job,
    /// Files in the torrent that the user does not want.
    pub skipped: HashSet<usize>,
    /// The user agreed to replace files that are already there.
    pub overwrite: bool,
    /// It got past the review, so it can go on without another.
    begun: bool,
    accepted_torrent: Option<Arc<Torrent>>,
    pub task: Option<Transfer>,
    pub hash: Option<String>,
    /// Last snapshot submitted. The writer owns retries until it is durable.
    saved: Option<Saved>,
}

impl Item {
    pub fn new(id: u64, job: Job) -> Self {
        Self {
            id,
            job,
            skipped: HashSet::new(),
            overwrite: false,
            begun: false,
            accepted_torrent: None,
            task: None,
            hash: None,
            saved: None,
        }
    }

    pub fn start(
        &mut self,
        engine: &Engine,
        tell: impl FnOnce(News) + Send + 'static,
    ) {
        self.observe();
        self.job.accepted = self.begun.then(|| self.skipped.clone());
        self.task = Some(transfer::start_cached(
            engine,
            self.job.clone(),
            self.accepted_torrent.clone(),
            tell,
        ));
    }

    /// Restored, and it was running when the app closed.
    pub fn should_go_on(&self) -> bool {
        self.task.is_none()
            && self
                .saved
                .as_ref()
                .is_some_and(|s| s.state == State::Running)
    }

    /// What to show, filled in from the last time while it is not known yet.
    pub fn progress(&self) -> Progress {
        let mut p = match &self.task {
            Some(task) => task.progress.borrow().clone(),
            None => Progress {
                activity: Activity::Stopped,
                ..Default::default()
            },
        };
        if let Some(saved) = &self.saved {
            if self.task.is_none() && saved.state == State::Done {
                p.activity = Activity::Complete;
                p.finished = true;
            }
            if p.title.is_empty() {
                p.title = saved.title.clone();
            }
            if p.total == 0 {
                (p.bytes, p.total) = (saved.bytes, saved.total);
            }
        }
        p
    }

    /// Learn identities before the window chooses which duplicate to keep.
    pub fn observe(&mut self) -> bool {
        if let Some(task) = &self.task {
            let p = task.progress.borrow();
            if let Some(torrent) = &p.torrent {
                self.hash.get_or_insert_with(|| torrent.hash.clone());
                self.begun |= p.started
                    || matches!(
                        p.phase(),
                        Phase::Active | Phase::Paused | Phase::Complete
                    );
                if self.begun && self.accepted_torrent.is_none() {
                    self.accepted_torrent = Some(torrent.clone());
                }
            }
        }
        self.begun
    }

    /// Save state changes, and exact progress when closing.
    pub fn sync(&mut self, store: Option<&Store>, last: bool) -> Result<()> {
        if !self.observe() {
            return Ok(());
        }
        let (Some(task), Some(torrent)) = (&self.task, &self.accepted_torrent)
        else {
            return Ok(());
        };
        let p = task.progress.borrow();
        if p.torrent.is_none() {
            return Ok(());
        }
        let mut saved = Saved {
            order: self.id,
            title: p.title.clone(),
            folder: self.job.folder.clone(),
            skipped: self.skipped.iter().copied().collect(),
            seed: self.job.seed,
            state: match p.phase() {
                Phase::Active => State::Running,
                Phase::Complete => State::Done,
                _ => State::Stopped,
            },
            bytes: p.bytes,
            total: p.total,
        };
        let exact = saved.bytes;
        if let (false, Some(old)) = (last, &self.saved) {
            saved.bytes = old.bytes;
        }
        if self.saved.as_ref() == Some(&saved) {
            return Ok(());
        }
        saved.bytes = exact;
        drop(p);
        if let Some(store) = store {
            store.change(
                &torrent.hash,
                Change::Save(saved.clone(), torrent.clone()),
            )?;
        }
        self.saved = Some(saved);
        Ok(())
    }

    /// Forget it. The downloaded files stay.
    pub fn remove(self, store: Option<&Store>) -> Result<()> {
        if let (Some(store), Some(hash), true) = (store, &self.hash, self.begun)
        {
            store.change(hash, Change::Remove)?;
        }
        Ok(())
    }
}

#[cfg(test)]
impl Item {
    pub fn fake(id: u64, phase: Phase, finished: bool) -> Self {
        let job = Job {
            input: "a.torrent".into(),
            folder: std::env::temp_dir(),
            seed: false,
            accepted: None,
            peer: None,
        };
        let mut item = Self::new(id, job);
        item.task = Some(Transfer::fake(phase, finished, id));
        item
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_stalled_writer_does_not_block_ui_updates_or_removal() {
        let dir = tempfile::tempdir().unwrap();
        // Hold the queue without starting its consumer. Neither UI operation
        // should touch the profile or wait for the writer to catch up.
        let (requests, pending) = mpsc::channel();
        let store = Store {
            files: Files(dir.path().into()),
            requests,
            warning: Arc::default(),
        };
        let mut item = Item::fake(1, Phase::Active, false);
        item.sync(Some(&store), false).unwrap();
        item.sync(Some(&store), false).unwrap();
        item.remove(Some(&store)).unwrap();
        assert!(dir.path().read_dir().unwrap().next().is_none());
        assert!(matches!(
            pending.try_recv(),
            Ok(Request::Change(_, Change::Save(..)))
        ));
        assert!(matches!(
            pending.try_recv(),
            Ok(Request::Change(_, Change::Remove))
        ));
        assert!(pending.try_recv().is_err());
    }

    #[test]
    fn a_new_action_supersedes_failed_writes_and_deletions() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("list");
        let offline = dir.path().join("offline");
        let store = Store::new(path.clone()).unwrap();
        let mut old = Item::fake(1, Phase::Active, false);
        old.sync(Some(&store), false).unwrap();
        store.flush().unwrap();
        fs::rename(&path, &offline).unwrap();
        old.remove(Some(&store)).unwrap();
        assert!(store.flush().is_err());
        let mut replacement = Item::fake(1, Phase::Paused, false);
        replacement.id = 2;
        replacement.sync(Some(&store), false).unwrap();
        assert!(store.flush().is_err());
        fs::rename(&offline, &path).unwrap();
        store.flush().unwrap();
        let loaded = store.load();
        assert_eq!(loaded.len(), 1);
        assert_eq!(loaded[0].id, 2);
        assert!(!loaded[0].should_go_on());

        fs::rename(&path, &offline).unwrap();
        let mut active = Item::fake(1, Phase::Active, false);
        active.sync(Some(&store), false).unwrap();
        assert!(store.flush().is_err());
        active.remove(Some(&store)).unwrap();
        assert!(store.flush().is_err());
        fs::rename(&offline, &path).unwrap();
        store.flush().unwrap();
        assert!(store.load().is_empty());
    }

    #[test]
    fn restoration_keeps_read_errors_distinct_from_an_empty_list() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("records");
        let store = Store::new(path.clone()).unwrap();
        assert!(store.restore().unwrap().first_error.is_none());
        let hash = "b".repeat(40);
        fs::write(store.files.details(&hash), "{").unwrap();
        fs::write(store.files.torrent(&hash), "data").unwrap();
        let report = store.restore().unwrap();
        assert_eq!(report.skipped, 1);
        assert!(report.first_error.unwrap().is::<serde_json::Error>());
        fs::rename(path, tmp.path().join("offline")).unwrap();
        assert!(store.restore().err().unwrap().is::<std::io::Error>());
    }

    #[test]
    fn the_list_survives_a_restart() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::new(dir.path().join("list")).unwrap();
        for (id, phase, state) in [
            (3, Phase::Active, State::Running),
            (1, Phase::Paused, State::Stopped),
            (2, Phase::Complete, State::Done),
            (4, Phase::Review, State::Stopped),
        ] {
            let mut item = Item::fake(id, phase, false);
            item.skipped.insert(7);
            item.sync(Some(&store), false).unwrap();
            assert_eq!(item.hash.as_deref(), Some(&*format!("{id:040x}")));
            assert!(!item.should_go_on());
            assert_eq!(
                item.saved.as_ref().map(|s| s.state),
                (id != 4).then_some(state)
            );
        }
        // Damaged and foreign files are left out.
        fs::write(store.files.0.join("x.json"), "{}").unwrap();
        fs::write(store.files.details(&"a".repeat(40)), "{").unwrap();
        store.flush().unwrap();
        let restored = store.restore().unwrap();
        assert_eq!(restored.skipped, 2);
        assert!(restored.first_error.is_some());
        let mut items = restored.items;
        let ids: Vec<_> =
            items.iter().map(|i| (i.id, i.should_go_on())).collect();
        assert_eq!(ids, [(1, false), (2, false), (3, true)]);
        assert_eq!(items[0].progress().phase(), Phase::Stopped);
        assert_eq!(items[1].progress().phase(), Phase::Complete);
        assert_eq!(items[0].progress().title, "Fake");
        assert!(items[0].skipped.contains(&7));
        let torrent = PathBuf::from(&items[2].job.input);
        assert_eq!(fs::read(&torrent).unwrap(), b"torrent");
        items.remove(2).remove(Some(&store)).unwrap();
        store.flush().unwrap();
        assert!(!torrent.exists());
        assert_eq!(store.load().len(), 2);
    }
}
