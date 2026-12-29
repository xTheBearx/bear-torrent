//! The transfers in the window, and the copy on disk that brings them back.

use crate::{
    engine::Engine,
    transfer::{self, Job, News, Phase, Progress, Transfer},
};
use anyhow::{ensure, Context, Result};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeSet, HashSet},
    fs,
    io::Write,
    path::{Path, PathBuf},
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

/// A folder with two files for each transfer.
pub struct Store(PathBuf);

impl Store {
    pub fn new(folder: PathBuf) -> Result<Self> {
        fs::create_dir_all(&folder)?;
        Ok(Self(folder))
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

    fn remove(&self, hash: &str) {
        let _ = fs::remove_file(self.details(hash));
        let _ = fs::remove_file(self.torrent(hash));
    }

    fn read(&self, path: &Path) -> Result<(String, Saved)> {
        let hash = path.file_stem().and_then(|s| s.to_str()).context("name")?;
        ensure!(hash.len() == 40 && hash.bytes().all(|b| b.is_ascii_hexdigit()));
        ensure!(self.torrent(hash).is_file());
        let saved: Saved = serde_json::from_slice(&fs::read(path)?)?;
        ensure!(saved.folder.is_absolute());
        Ok((hash.into(), saved))
    }

    /// Everything that can be read, in order.
    pub fn load(&self) -> Vec<Item> {
        let files = fs::read_dir(&self.0).into_iter().flatten().flatten();
        let mut all: Vec<_> = files
            .map(|e| e.path())
            .filter(|p| p.extension().is_some_and(|e| e == "json"))
            .filter_map(|p| self.read(&p).ok())
            .collect();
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
            task: None,
            hash: Some(hash),
            saved: Some(saved),
        };
        all.into_iter().map(restore).collect()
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
    pub task: Option<Transfer>,
    pub hash: Option<String>,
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
            task: None,
            hash: None,
            saved: None,
        }
    }

    pub fn start(&mut self, engine: &Engine, tell: impl FnOnce(News) + Send + 'static) {
        self.job.accepted = self.begun.then(|| self.skipped.clone());
        self.task = Some(transfer::start(engine, self.job.clone(), tell));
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
                phase: Phase::Stopped,
                status: "Stopped".into(),
                ..Default::default()
            },
        };
        if let Some(saved) = &self.saved {
            if self.task.is_none() && saved.state == State::Done {
                p.phase = Phase::Complete;
                p.status = "Download complete".into();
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

    /// Note what changed, and save what is needed to go on after a restart. `last`:
    /// the app is closing, so save the exact progress too.
    pub fn sync(&mut self, store: Option<&Store>, last: bool) -> Result<()> {
        let Some(task) = &self.task else {
            return Ok(());
        };
        let p = task.progress.borrow();
        let Some(torrent) = &p.torrent else {
            return Ok(());
        };
        self.hash.get_or_insert_with(|| torrent.hash.clone());
        self.begun |= matches!(p.phase, Phase::Active | Phase::Paused | Phase::Complete);
        if !self.begun {
            return Ok(());
        }
        let mut saved = Saved {
            order: self.id,
            title: p.title.clone(),
            folder: self.job.folder.clone(),
            skipped: self.skipped.iter().copied().collect(),
            seed: self.job.seed,
            state: match p.phase {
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
        let result = match store {
            Some(store) => store.save(&torrent.hash, &saved, &torrent.bytes),
            None => Ok(()),
        };
        // Also after an error, so that it is tried once for each change.
        self.saved = Some(saved);
        result
    }

    /// Forget it. The downloaded files stay.
    pub fn remove(self, store: Option<&Store>) {
        if let (Some(store), Some(hash), true) = (store, &self.hash, self.begun) {
            store.remove(hash);
        }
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
        fs::write(store.0.join("x.json"), "{}").unwrap();
        fs::write(store.details(&"a".repeat(40)), "{").unwrap();
        let mut items = store.load();
        let ids: Vec<_> = items.iter().map(|i| (i.id, i.should_go_on())).collect();
        assert_eq!(ids, [(1, false), (2, false), (3, true)]);
        assert_eq!(items[0].progress().phase, Phase::Stopped);
        assert_eq!(items[1].progress().phase, Phase::Complete);
        assert_eq!(items[0].progress().title, "Fake");
        assert!(items[0].skipped.contains(&7));
        let torrent = PathBuf::from(&items[2].job.input);
        assert_eq!(fs::read(&torrent).unwrap(), b"torrent");
        items.remove(2).remove(Some(&store));
        assert!(!torrent.exists());
        assert_eq!(store.load().len(), 2);
    }
}
