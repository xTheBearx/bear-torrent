//! Keeps one window. A second start hands its links to the first and ends.

use std::{
    fs::{self, File, TryLockError},
    io::Read,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

const LARGEST: u64 = 256 * 1024;

/// Held by the program that owns the window.
pub struct Owner {
    _lock: File,
    inbox: PathBuf,
}

pub enum Start {
    /// This is the only one. None: the folder cannot be used, so nothing can be
    /// handed over.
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
        // A second start can publish immediately after we get the lock.
        // Only the window's watcher may consume a request.
        Ok(()) => Start::First(Some(Owner { _lock: lock, inbox })),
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

/// The sender keeps a lock for the lifetime of its request. That distinguishes
/// a fresh handoff during startup from files left by an abandoned start.
fn pass(
    inbox: &Path,
    links: &[String],
    patience: Duration,
) -> std::io::Result<bool> {
    let request = tempfile::Builder::new()
        .prefix("request-")
        .tempdir_in(inbox)?;
    let path = request.path();
    let waiting = File::create(path.join("waiting"))?;
    waiting.lock()?;
    let ready = path.join("links");
    let part = path.join("part");
    fs::write(&part, serde_json::to_vec(links)?)?;
    fs::rename(part, &ready)?;
    Ok(wait_for_delivery(path, &ready, patience))
}

fn wait_for_delivery(path: &Path, ready: &Path, patience: Duration) -> bool {
    let began = Instant::now();
    loop {
        if path.join("sent").exists() {
            return true;
        }
        if path.join("failed").exists() {
            return false;
        }
        if began.elapsed() >= patience {
            // Withdraw an unclaimed request. If the watcher just claimed it,
            // give the queue operation a moment to publish its result.
            if fs::remove_file(ready).is_ok()
                || began.elapsed() >= patience + Duration::from_secs(1)
            {
                return false;
            }
        }
        std::thread::sleep(Duration::from_millis(25));
    }
}

fn watch_sender(path: &Path) -> Option<File> {
    let marker = path.join("waiting");
    let Ok(waiting) = File::options().write(true).open(&marker) else {
        return None;
    };
    match waiting.try_lock() {
        Ok(()) => {
            // The sender quit. Leave unrelated files alone.
            drop(waiting);
            let _ = fs::remove_file(path.join("links"));
            let _ = fs::remove_file(marker);
            let _ = fs::remove_dir(path);
            return None;
        }
        Err(TryLockError::WouldBlock) => {}
        Err(TryLockError::Error(_)) => return None,
    }

    Some(waiting)
}

fn deliver_one(path: &Path, tell: &impl Fn(Vec<String>) -> bool) -> bool {
    let Some(_waiting) = watch_sender(path) else {
        return true;
    };
    let claimed = path.join("delivering");
    if fs::rename(path.join("links"), &claimed).is_err() {
        return true; // Withdrawn by the sender.
    }
    let mut bytes = Vec::new();
    let read = File::open(&claimed)
        .and_then(|f| f.take(LARGEST + 1).read_to_end(&mut bytes));
    let links = read
        .ok()
        .filter(|&len| len as u64 <= LARGEST)
        .and_then(|_| serde_json::from_slice(&bytes).ok());
    let delivered = links.map(tell);
    let result = if delivered == Some(true) {
        "sent"
    } else {
        "failed"
    };
    let _ = fs::rename(claimed, path.join(result));
    delivered != Some(false)
}

impl Owner {
    fn requests(&self) -> Vec<PathBuf> {
        let Ok(entries) = fs::read_dir(&self.inbox) else {
            return Vec::new();
        };
        let mut found: Vec<_> = entries
            .flatten()
            .filter(|e| {
                e.file_name().to_string_lossy().starts_with("request-")
                    && e.file_type().is_ok_and(|t| t.is_dir())
            })
            .map(|e| e.path())
            .filter(|p| p.join("links").is_file())
            .collect();
        found.sort_by_key(|p| {
            p.join("links").metadata().and_then(|m| m.modified()).ok()
        });
        found
    }

    /// Return false if the window has closed. Acknowledgement follows
    /// enqueueing.
    fn deliver(&self, tell: &impl Fn(Vec<String>) -> bool) -> bool {
        self.requests().iter().all(|path| deliver_one(path, tell))
    }

    pub fn watch(self, tell: impl Fn(Vec<String>) -> bool + Send + 'static) {
        std::thread::spawn(move || {
            while self.deliver(&tell) {
                std::thread::sleep(Duration::from_millis(250));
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
        assert!(owner.deliver(&|_| panic!("timed out request was delivered")));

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
        assert!(matches!(start(dir.path(), &[], long), Start::Stuck));
        std::thread::sleep(Duration::from_millis(100));
        assert!(matches!(
            start(dir.path(), &[], short),
            Start::First(Some(_))
        ));
    }

    fn wait_for_new_request(inbox: &Path, stale: &Path) {
        let began = Instant::now();
        while !fs::read_dir(inbox)
            .unwrap()
            .flatten()
            .any(|e| e.path() != stale && e.path().join("links").exists())
        {
            assert!(began.elapsed() < Duration::from_secs(3));
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    #[test]
    fn startup_delivers_live_requests_and_ignores_abandoned_ones() {
        let dir = tempfile::tempdir().unwrap();
        let inbox = dir.path().join("open");
        fs::create_dir_all(&inbox).unwrap();
        let stale = inbox.join("request-stale");
        fs::create_dir(&stale).unwrap();
        fs::write(stale.join("waiting"), []).unwrap();
        fs::write(stale.join("links"), br#"["abandoned"]"#).unwrap();
        // Publish in the interval between acquiring the owner lock and
        // starting the watcher. Simulate an already queued request at startup.
        let send_to = inbox.clone();
        let sender = std::thread::spawn(move || {
            pass(&send_to, &["new.torrent".into()], Duration::from_secs(5))
                .unwrap()
        });
        wait_for_new_request(&inbox, &stale);
        let Start::First(Some(owner)) = start(dir.path(), &[], Duration::ZERO)
        else {
            panic!()
        };
        let (tx, rx) = std::sync::mpsc::channel();
        assert!(owner.deliver(&|links| tx.send(links).is_ok()));
        assert!(sender.join().unwrap());
        assert_eq!(rx.try_recv().unwrap(), ["new.torrent"]);
        assert!(owner.deliver(&|_| panic!("duplicate delivery")));
        assert!(rx.try_recv().is_err());
        assert!(!stale.exists());
    }

    #[test]
    fn only_paths_are_made_absolute() {
        for link in ["", "magnet:?xt=a", "MAGNET:?xt=a", "file:///a.torrent"] {
            assert_eq!(absolute(link), link);
        }
        assert!(Path::new(&absolute("a b.torrent")).is_absolute());
    }
}
