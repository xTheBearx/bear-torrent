//! Single writer for the download list. Keep only the newest failed
//! operation per hash and retry it until a flush succeeds.

use super::{diagnostics, Change, Files, Request};
use anyhow::Result;
use std::{
    collections::HashMap,
    sync::mpsc,
    time::{Duration, Instant},
};
use tokio::sync::watch;

const RETRY: Duration = Duration::from_secs(2);
type Barrier = mpsc::Sender<Result<()>>;

struct Writer<'a> {
    files: &'a Files,
    pending: HashMap<String, Change>,
    retry_at: Instant,
    warning: watch::Sender<Option<String>>,
}

impl Files {
    fn apply(&self, hash: &str, change: &Change) -> Result<()> {
        match change {
            Change::Save(saved, torrent) => {
                self.save(hash, saved, &torrent.bytes)
            }
            Change::Remove => self.remove(hash),
        }
    }

    pub(super) fn write_list(
        &self,
        incoming: mpsc::Receiver<Request>,
        warning: watch::Sender<Option<String>>,
    ) {
        let mut writer = Writer {
            files: self,
            pending: HashMap::new(),
            retry_at: Instant::now() + RETRY,
            warning,
        };
        loop {
            match writer.next(&incoming) {
                Ok(request) => writer.process(Some(request)),
                Err(mpsc::RecvTimeoutError::Timeout) => writer.process(None),
                Err(mpsc::RecvTimeoutError::Disconnected) => break,
            }
        }
    }
}

impl Writer<'_> {
    fn next(
        &self,
        incoming: &mpsc::Receiver<Request>,
    ) -> Result<Request, mpsc::RecvTimeoutError> {
        if self.pending.is_empty() {
            incoming
                .recv()
                .map_err(|_| mpsc::RecvTimeoutError::Disconnected)
        } else {
            incoming.recv_timeout(
                self.retry_at.saturating_duration_since(Instant::now()),
            )
        }
    }

    fn process(&mut self, request: Option<Request>) {
        let mut flushed = None;
        let mut error = match request {
            Some(Request::Change(hash, change)) => {
                self.change(hash, change).err()
            }
            Some(Request::Flush(done)) => {
                flushed = Some(done);
                None
            }
            None => None,
        };
        if flushed.is_some()
            || (!self.pending.is_empty() && Instant::now() >= self.retry_at)
        {
            self.pending.retain(|hash, change| {
                match self.files.apply(hash, change) {
                    Ok(()) => false,
                    Err(e) => {
                        error = Some(e);
                        true
                    }
                }
            });
            self.retry_at = Instant::now() + RETRY;
        }

        self.report(error, flushed);
    }

    fn change(&mut self, hash: String, change: Change) -> Result<()> {
        // Newer requests supersede a failed save or delete for this hash.
        self.pending.remove(&hash);
        if let Err(e) = self.files.apply(&hash, &change) {
            if self.pending.is_empty() {
                self.retry_at = Instant::now() + RETRY;
            }
            self.pending.insert(hash, change);
            return Err(e);
        }
        Ok(())
    }

    fn report(&self, error: Option<anyhow::Error>, flushed: Option<Barrier>) {
        if self.pending.is_empty() {
            self.warning.send_if_modified(|old| old.take().is_some());
        } else if let Some(error) = error {
            let message = format!("{error:#}");
            if self.warning.borrow().as_ref() != Some(&message) {
                diagnostics::error("save list", &error);
                self.warning.send_replace(Some(message));
            }
        }
        if let Some(done) = flushed {
            let result = match self.warning.borrow().as_deref() {
                Some(message) => Err(anyhow::anyhow!("{message}")),
                None => Ok(()),
            };
            let _ = done.send(result);
        }
    }
}
