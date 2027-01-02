//! One worker per transfer. Its job and pause request live across network
//! changes. Each individual session and handle belongs to just one attempt.

use super::{
    failure::EngineMessage, preparation, Action, Activity, Job, Progress,
    Torrent,
};
use crate::{
    engine::{Engine, Lease},
    source,
};
use anyhow::Result;
use librqbit::{
    api::TorrentIdOrHash, AddTorrent, AddTorrentOptions, AddTorrentResponse,
    TorrentStatsState as State,
};
use std::{collections::HashSet, sync::Arc, time::Duration};
use tokio::sync::{mpsc, watch};

const SAMPLE_PERIOD: Duration = Duration::from_millis(450);

#[derive(Debug, PartialEq, Eq)]
pub(super) enum End {
    Complete,
    Stopped,
}

struct Download {
    handle: Arc<librqbit::ManagedTorrent>,
    chosen: HashSet<usize>,
    #[cfg(windows)]
    unmarked: Option<Vec<std::path::PathBuf>>,
}

impl Download {
    async fn sync_pause(
        &self,
        lease: &Lease,
        state: State,
        paused: bool,
    ) -> Result<bool> {
        let session = &lease.session;
        // Interrupting an in-flight check in librqbit strands the verifier.
        // Apply the requested state when the handle becomes controllable.
        match (state, paused) {
            (State::Live, true) => {
                session.pause(&self.handle).await?;
                return Ok(true);
            }
            (State::Paused, false) => {
                session.unpause(&self.handle).await?;
                return Ok(true);
            }
            _ => {}
        }
        Ok(false)
    }

    #[cfg(windows)]
    async fn mark_downloads(&mut self, state: State) -> Result<()> {
        if !matches!(state, State::Initializing { .. }) {
            if let Some(files) = self.unmarked.take() {
                tokio::task::spawn_blocking(move || {
                    crate::safety::mark_from_internet(&files)
                })
                .await?;
            }
        }
        Ok(())
    }
}

pub(super) struct Worker<'a> {
    engine: &'a Engine,
    job: Job,
    commands: mpsc::UnboundedReceiver<Action>,
    updates: &'a watch::Sender<Progress>,
    paused: bool,
}

impl<'a> Worker<'a> {
    pub(super) fn new(
        engine: &'a Engine,
        job: Job,
        commands: mpsc::UnboundedReceiver<Action>,
        updates: &'a watch::Sender<Progress>,
    ) -> Self {
        Self {
            engine,
            job,
            commands,
            updates,
            paused: false,
        }
    }

    pub(super) async fn run(
        mut self,
        mut cached: Option<Arc<Torrent>>,
    ) -> Result<End> {
        let engine = self.engine;
        loop {
            let input = match &cached {
                Some(torrent) => AddTorrent::from_bytes(torrent.bytes.clone()),
                None => source::parse(self.job.input.trim())?,
            };
            let mut network = engine.network();
            self.connecting(&network);
            let lease = tokio::select! {
                biased;
                _ = self.wait_for_stop() => return Ok(End::Stopped),
                lease = engine.lease() => lease?,
            };

            if let Some(end) =
                self.run_attempt(&mut network, &lease, input).await
            {
                return end;
            }
            if let Some(torrent) = &self.updates.borrow().torrent {
                cached = Some(torrent.clone());
            }
        }
    }

    fn connecting(&self, network: &watch::Receiver<crate::network::Network>) {
        self.updates.send_modify(|p| {
            p.rates = None;
            p.review = None;
            p.started = self.job.accepted.is_some();
            p.activity =
                Activity::connecting(&network.borrow(), p.started, self.paused);
        });
    }

    async fn run_attempt(
        &mut self,
        network: &mut watch::Receiver<crate::network::Network>,
        lease: &Lease,
        input: AddTorrent<'static>,
    ) -> Option<Result<End>> {
        let mut added = None;
        let changed = async {
            while *network.borrow_and_update() == lease.network
                && network.changed().await.is_ok()
            {}
        };
        let end = tokio::select! {
            // Check first. Errors caused by a network change do not count.
            biased;
            _ = changed => None,
            end = self.attempt(lease, input, &mut added) => Some(end),
        };
        if let Some(id) = added {
            // Network changes cancel attempt(), so cleanup must happen here.
            if lease.session.delete(id, false).await.is_err() {
                crate::diagnostics::record(
                    "Release torrent",
                    "engine cleanup failed",
                );
            }
        }
        end
    }

    /// No handle exists yet. Remember the latest command for the next
    /// handle and stop only when the sender is gone.
    async fn wait_for_stop(&mut self) {
        while let Some(command) = self.commands.recv().await {
            self.updates.send_if_modified(|p| {
                if !p.started {
                    return false;
                }
                self.paused = match command {
                    Action::Pause => true,
                    Action::Resume => false,
                    Action::Begin(_) => return false,
                };
                p.activity.set_paused(self.paused);
                true
            });
        }
    }

    async fn inspect(
        &mut self,
        lease: &Lease,
        input: AddTorrent<'static>,
    ) -> Result<Option<preparation::Prepared>> {
        let session = &lease.session;
        let listing = AddTorrentOptions {
            list_only: true,
            initial_peers: self.job.peer.map(|p| vec![p]),
            ..Default::default()
        };
        let response = tokio::select! {
            biased;
            _ = self.wait_for_stop() => return Ok(None),
            r = session.add_torrent(input, Some(listing)) => r?,
        };
        let AddTorrentResponse::ListOnly(found) = response else {
            anyhow::bail!("Missing torrent details");
        };

        preparation::Inspection {
            engine: self.engine,
            job: &mut self.job,
            paused: self.paused,
            rx: &mut self.commands,
            tx: self.updates,
        }
        .prepare(found)
        .await
    }

    async fn attempt(
        &mut self,
        lease: &Lease,
        input: AddTorrent<'static>,
        added: &mut Option<TorrentIdOrHash>,
    ) -> Result<End> {
        let Some(prepared) = self.inspect(lease, input).await? else {
            return Ok(End::Stopped);
        };
        let session = &lease.session;
        let _open = self.engine.open_files(prepared.chosen.len());
        let response = session
            .add_torrent(prepared.input, Some(prepared.options))
            .await?;
        let AddTorrentResponse::Added(id, handle) = response else {
            anyhow::bail!("this torrent is already in the list");
        };
        *added = Some(id.into());

        let mut download = Download {
            handle,
            chosen: prepared.chosen,
            #[cfg(windows)]
            unmarked: Some(prepared.paths),
        };
        self.monitor(lease, &mut download).await
    }

    // Verification must keep reporting until a pending pause takes effect.
    // Start a fresh delay after resume to avoid a burst of missed samples.
    async fn wait_for_update(
        &mut self,
        state: State,
        paused_change: impl std::future::Future<Output = ()>,
    ) -> bool {
        tokio::select! {
            _ = paused_change, if matches!(state, State::Paused) => {},
            _ = tokio::time::sleep(SAMPLE_PERIOD),
                if !matches!(state, State::Paused) => {},
            cmd = self.commands.recv() => match cmd {
                None => return false,
                Some(Action::Pause) => self.paused = true,
                Some(Action::Resume) => self.paused = false,
                Some(Action::Begin(_)) => {},
            }
        }
        true
    }

    async fn monitor(
        &mut self,
        lease: &Lease,
        download: &mut Download,
    ) -> Result<End> {
        loop {
            let stats = download.handle.stats();
            if let Some(error) = stats.error {
                return Err(EngineMessage(error).into());
            }

            if download.sync_pause(lease, stats.state, self.paused).await? {
                continue;
            }

            #[cfg(windows)]
            download.mark_downloads(stats.state).await?;
            self.publish(&stats, &download.chosen)?;
            if stats.finished && !self.job.seed {
                return Ok(End::Complete);
            }
            // An in-flight disk error can still end a paused job.
            let changed = async {
                let _ = download.handle.wait_until_completed().await;
            };
            if !self.wait_for_update(stats.state, changed).await {
                return Ok(End::Stopped);
            }
        }
    }

    fn publish(
        &self,
        stats: &librqbit::TorrentStats,
        chosen: &HashSet<usize>,
    ) -> Result<()> {
        // Do the per-file accounting outside the channel lock.
        let mut progress = self.updates.borrow().clone();
        progress.update(stats, chosen, self.paused, self.job.seed)?;
        if !self.updates.borrow().same_stats(&progress) {
            self.updates.send_replace(progress);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{list::Item, network::Choice, transfer::Phase};
    use std::future::pending;
    use tokio::time::timeout;

    fn worker<'a>(
        engine: &'a Engine,
        updates: &'a watch::Sender<Progress>,
    ) -> (Worker<'a>, mpsc::UnboundedSender<Action>) {
        let (commands, rx) = mpsc::unbounded_channel();
        let job = Item::fake(1, Phase::Paused, false).job;
        (Worker::new(engine, job, rx, updates), commands)
    }

    #[tokio::test]
    async fn confirmed_pause_waits_for_resume_or_disconnect() {
        let engine = Engine::new(Default::default(), Choice::Any, true);
        let (tx, _rx) = watch::channel(Progress::default());
        let (mut transfer, commands) = worker(&engine, &tx);
        transfer.paused = true;
        let wait = transfer.wait_for_update(State::Paused, pending());
        assert!(timeout(SAMPLE_PERIOD * 2, wait).await.is_err());
        let failure = transfer.wait_for_update(State::Paused, async {});
        assert!(timeout(Duration::from_secs(3), failure).await.unwrap());
        assert!(transfer.paused);
        commands.send(Action::Resume).unwrap();
        let resumed = transfer.wait_for_update(State::Paused, pending());
        assert!(timeout(Duration::from_secs(3), resumed).await.unwrap());
        assert!(!transfer.paused);
        drop(commands);
        let stopped = transfer.wait_for_update(State::Paused, pending());
        assert!(!timeout(Duration::from_secs(3), stopped).await.unwrap());
    }

    #[tokio::test]
    async fn only_new_statistics_wake_observers() {
        let engine = Engine::new(Default::default(), Choice::Any, true);
        let (tx, mut rx) = watch::channel(Progress::default());
        let (transfer, _commands) = worker(&engine, &tx);
        let chosen = HashSet::from([0]);
        let mut stats = librqbit::TorrentStats {
            state: State::Live,
            file_progress: vec![0, 0],
            error: None,
            progress_bytes: 0,
            uploaded_bytes: 0,
            total_bytes: 100,
            finished: false,
            live: Some(Default::default()),
        };
        transfer.publish(&stats, &chosen).unwrap();
        assert_eq!(rx.borrow_and_update().activity, Activity::Downloading);
        stats.file_progress[1] = 10;
        transfer.publish(&stats, &chosen).unwrap();
        assert!(!rx.has_changed().unwrap());
        stats.file_progress[0] = 1;
        transfer.publish(&stats, &chosen).unwrap();
        assert!(rx.has_changed().unwrap());
        assert_eq!(rx.borrow().bytes, 1);
    }
}
