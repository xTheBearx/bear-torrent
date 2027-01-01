//! Public transfer commands, progress and worker lifetime.

mod execution;
mod failure;
mod preparation;
mod progress;

use crate::engine::Engine;
use anyhow::Result;
use execution::{End, Worker};

pub use failure::Failure;
pub use preparation::{Choice, Review, ReviewFile};
pub use progress::{Activity, Phase, Progress, Rates};
use std::{collections::HashSet, path::PathBuf, sync::Arc, time::Instant};
use tokio::sync::{mpsc, watch};

/// What is needed to start the same transfer again later.
pub struct Torrent {
    pub hash: String,
    /// The contents of its .torrent file.
    pub bytes: Vec<u8>,
}

/// A transfer to run.
#[derive(Clone)]
pub struct Job {
    /// A magnet link or the path of a .torrent file.
    pub input: String,
    pub folder: PathBuf,
    pub seed: bool,
    /// The files to leave out, if the user has already accepted the review.
    pub accepted: Option<HashSet<usize>>,
    /// Data was saved before. If none of it is there, stop and say so.
    pub expect_files: bool,
    /// For tests: a known peer.
    pub peer: Option<std::net::SocketAddr>,
}

/// Dropping the sender stops the transfer.
pub enum Action {
    /// Accept the review, without these files. Existing files are resumed.
    Begin(HashSet<usize>),
    Pause,
    Resume,
}

pub struct Transfer {
    pub commands: mpsc::UnboundedSender<Action>,
    pub progress: watch::Receiver<Progress>,
    pub started: Instant,
}

/// How a download ended, for someone who is not looking at the window.
#[derive(PartialEq, Debug)]
pub enum News {
    Finished(String),
    Failed(String),
}

/// Report once, when a download that had started is complete or has failed.
async fn report(
    mut progress: watch::Receiver<Progress>,
    tell: impl FnOnce(News),
) {
    let news =
        match progress.wait_for(|p| p.finished || p.phase().ended()).await {
            Ok(p) if p.finished => News::Finished(p.title.clone()),
            Ok(p) if p.phase() == Phase::Failed && p.started => {
                News::Failed(p.title.clone())
            }
            _ => return,
        };
    tell(news);
}

#[cfg(test)]
pub fn start(
    engine: &Engine,
    job: Job,
    tell: impl FnOnce(News) + Send + 'static,
) -> Transfer {
    start_cached(engine, job, None, tell)
}

fn initial_progress(job: &Job) -> Progress {
    Progress {
        started: job.accepted.is_some(),
        activity: if job.accepted.is_some() {
            Activity::Starting { paused: false }
        } else {
            Activity::Finding
        },
        ..Default::default()
    }
}

pub fn start_cached(
    engine: &Engine,
    job: Job,
    cached: Option<Arc<Torrent>>,
    tell: impl FnOnce(News) + Send + 'static,
) -> Transfer {
    let (commands, rx) = mpsc::unbounded_channel();
    let (tx, progress) = watch::channel(initial_progress(&job));
    tokio::spawn(report(progress.clone(), tell));
    let engine = engine.clone();
    tokio::spawn(async move {
        let updates = tx.clone();
        let work = tokio::spawn(async move {
            Worker::new(&engine, job, rx, &updates).run(cached).await
        });
        // Retain the JoinError so a worker failure has a distinct diagnosis.
        finish(&tx, work.await.unwrap_or_else(|e| Err(e.into())));
    });
    Transfer {
        commands,
        progress,
        started: Instant::now(),
    }
}

fn finish(tx: &watch::Sender<Progress>, result: Result<End>) {
    let activity = match result {
        Err(error) => {
            let failure = Failure::classify(&error);
            crate::diagnostics::record("Transfer", failure.category());
            Activity::Failed(failure)
        }
        Ok(End::Complete) => Activity::Complete,
        Ok(End::Stopped) => Activity::Stopped,
    };
    tx.send_modify(|p| {
        p.rates = None;
        p.review = None;
        p.activity = activity;
    });
}

#[cfg(test)]
impl Activity {
    fn sample(phase: Phase, finished: bool) -> Self {
        match phase {
            Phase::Finding => Self::Finding,
            Phase::Review => Self::Review,
            Phase::Active if finished => Self::Seeding,
            Phase::Active => Self::Downloading,
            Phase::Paused => Self::Paused,
            Phase::Complete => Self::Complete,
            Phase::Stopped => Self::Stopped,
            Phase::Failed => {
                Self::Failed(Failure::Other("Test failure".into()))
            }
        }
    }
}

#[cfg(test)]
impl Transfer {
    /// A transfer that only shows this state.
    pub fn fake(phase: Phase, finished: bool, id: u64) -> Self {
        Transfer {
            commands: mpsc::unbounded_channel().0,
            progress: watch::channel(Progress {
                activity: Activity::sample(phase, finished),
                started: matches!(
                    phase,
                    Phase::Active | Phase::Paused | Phase::Complete
                ),
                finished,
                title: "Fake".into(),
                torrent: Some(Arc::new(Torrent {
                    hash: format!("{id:040x}"),
                    bytes: b"torrent".to_vec(),
                })),
                ..Default::default()
            })
            .1,
            started: Instant::now(),
        }
    }
}

#[cfg(test)]
async fn run(
    engine: &Engine,
    job: Job,
    rx: mpsc::UnboundedReceiver<Action>,
    tx: &watch::Sender<Progress>,
) -> Result<End> {
    Worker::new(engine, job, rx, tx).run(None).await
}

#[cfg(test)]
mod tests;

#[cfg(test)]
#[path = "transfer_v2_tests.rs"]
mod v2_tests;
