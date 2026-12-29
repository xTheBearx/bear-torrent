//! Keeps one window. A second start hands its links to the first and ends.

use std::{
    fs::{self, File, TryLockError},
    io::Read,
    path::{Path, PathBuf},
    time::{Duration, Instant, SystemTime},
};

const LARGEST: u64 = 256 * 1024;

/// Held by the program that owns the window.
pub struct Owner {
    _lock: File,
    inbox: PathBuf,
}

pub enum Start {
    /// This is the only one. None: the folder cannot be used, so nothing can be handed over.
    First(Option<Owner>),
    /// The links went to the one that is running.
    Passed,
    /// Another one is running but does not answer.
    Stuck,
}

/// What the user asked to open, readable from any folder.
pub fn absolute(arg: &str) -> String {
    let link = |kind: &str| {
        arg.get(..kind.len())
            .is_some_and(|s| s.eq_ignore_ascii_case(kind))
    };
    if arg.is_empty() || link("magnet:") || link("file:") {
        return arg.into();
    }
    match std::path::absolute(arg) {
        Ok(path) => path.to_string_lossy().into_owned(),
        Err(_) => arg.into(),
    }
}

pub fn start(folder: &Path, links: &[String], patience: Duration) -> Start {
    let inbox = folder.join("open");
    let lock = fs::create_dir_all(&inbox).and_then(|()| {
        File::options()
            .create(true)
            .truncate(false)
            .write(true)
            .open(folder.join("running"))
    });
    let Ok(lock) = lock else {
        return Start::First(None);
    };
    match lock.try_lock() {
        Ok(()) => {
            let owner = Owner { _lock: lock, inbox };
            owner.take(); // Left over from a start that gave up.
            Start::First(Some(owner))
        }
        Err(TryLockError::Error(_)) => Start::First(None),
        Err(TryLockError::WouldBlock) => {
            if pass(&inbox, links, patience).unwrap_or(false) {
                Start::Passed
            } else {
                Start::Stuck
            }
        }
    }
}

/// Returns whether the running program took the links.
fn pass(inbox: &Path, links: &[String], patience: Duration) -> std::io::Result<bool> {
    let now = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH);
    let name = format!(
        "{}-{}",
        now.unwrap_or_default().as_nanos(),
        std::process::id()
    );
    let part = inbox.join(&name).with_extension("part");
    let ready = inbox.join(&name).with_extension("links");
    fs::write(&part, serde_json::to_vec(links)?)?;
    fs::rename(&part, &ready)?;
    let began = Instant::now();
    while ready.exists() {
        if began.elapsed() > patience {
            // If it is gone after all, it was taken at the last moment.
            return Ok(fs::remove_file(&ready).is_err());
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    Ok(true)
}

impl Owner {
    /// Links handed over since the last call. Some with none: just show the window.
    fn take(&self) -> Option<Vec<String>> {
        let mut found: Vec<_> = fs::read_dir(&self.inbox)
            .ok()?
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.extension().is_some_and(|e| e == "links"))
            .collect();
        found.sort();
        let mut all = None;
        for path in found {
            let mut bytes = Vec::new();
            let read = File::open(&path).and_then(|f| f.take(LARGEST).read_to_end(&mut bytes));
            // Not taken unless it can be removed. Otherwise it would come back.
            if fs::remove_file(&path).is_ok() && read.is_ok() {
                let links: Vec<String> = serde_json::from_slice(&bytes).unwrap_or_default();
                all.get_or_insert_with(Vec::new).extend(links);
            }
        }
        all
    }

    /// Report what later starts hand over, until `tell` returns false.
    pub fn watch(self, tell: impl Fn(Vec<String>) -> bool + Send + 'static) {
        std::thread::spawn(move || loop {
            std::thread::sleep(Duration::from_millis(250));
            if self.take().is_some_and(|links| !tell(links)) {
                return;
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn later_starts_hand_over_their_links() {
        let dir = tempfile::tempdir().unwrap();
        let short = Duration::from_millis(300);
        let Start::First(Some(owner)) = start(dir.path(), &[], short) else {
            panic!("the first start must own the window");
        };
        // Nobody is listening yet.
        assert!(matches!(start(dir.path(), &[], short), Start::Stuck));
        assert!(owner.take().is_none(), "nothing may be left behind");

        let (tx, rx) = std::sync::mpsc::channel();
        owner.watch(move |links| tx.send(links).is_ok());
        let long = Duration::from_secs(5);
        let links = ["magnet:?xt=é".to_owned(), "b".into()];
        assert!(matches!(start(dir.path(), &links, long), Start::Passed));
        assert_eq!(rx.recv().unwrap(), links);
        assert!(matches!(start(dir.path(), &[], long), Start::Passed));
        assert!(rx.recv().unwrap().is_empty());
        // The lock goes with the owner, so the next start is the first again.
        drop(rx);
        assert!(matches!(start(dir.path(), &[], long), Start::Passed));
        std::thread::sleep(Duration::from_millis(100));
        assert!(matches!(
            start(dir.path(), &[], short),
            Start::First(Some(_))
        ));
    }

    #[test]
    fn only_paths_are_made_absolute() {
        for link in ["", "magnet:?xt=a", "MAGNET:?xt=a", "file:///a.torrent"] {
            assert_eq!(absolute(link), link);
        }
        assert!(Path::new(&absolute("a b.torrent")).is_absolute());
    }
}
