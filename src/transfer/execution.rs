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
use std::{sync::Arc, time::Duration};
use tokio::sync::{mpsc, watch};

#[derive(Debug, PartialEq, Eq)]
pub(super) enum End {
    Complete,
    Stopped,
}

struct Worker<'a> {
    engine: &'a Engine,
    job: Job,
    commands: mpsc::UnboundedReceiver<Action>,
    updates: &'a watch::Sender<Progress>,
    paused: bool,
}

pub(super) async fn run_cached(
    engine: &Engine,
    job: Job,
    mut cached: Option<Arc<Torrent>>,
    commands: mpsc::UnboundedReceiver<Action>,
    updates: &watch::Sender<Progress>,
) -> Result<End> {
    let mut worker = Worker {
        engine,
        job,
        commands,
        updates,
        paused: false,
    };
    loop {
        let input = match &cached {
            Some(torrent) => AddTorrent::from_bytes(torrent.bytes.clone()),
            None => source::parse(worker.job.input.trim())?,
        };
        let mut network = engine.network();
        updates.send_modify(|p| {
            p.rates = None;
            p.review = None;
            p.started = worker.job.accepted.is_some();
            p.activity = Activity::connecting(
                &network.borrow(),
                p.started,
                worker.paused,
            );
        });
        let lease = tokio::select! {
            biased;
            _ = worker.wait_for_stop() => return Ok(End::Stopped),
            lease = engine.lease() => lease?,
        };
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
            end = worker.attempt(&lease, input, &mut added) => Some(end),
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
        if let Some(end) = end {
            return end;
        }
        if let Some(torrent) = &updates.borrow().torrent {
            cached = Some(torrent.clone());
        }
    }
}

impl Worker<'_> {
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

    async fn attempt(
        &mut self,
        lease: &Lease,
        input: AddTorrent<'static>,
        added: &mut Option<TorrentIdOrHash>,
    ) -> Result<End> {
        let session = &lease.session;
        let listing = AddTorrentOptions {
            list_only: true,
            initial_peers: self.job.peer.map(|p| vec![p]),
            ..Default::default()
        };
        let response = tokio::select! {
            biased;
            _ = self.wait_for_stop() => return Ok(End::Stopped),
            r = session.add_torrent(input, Some(listing)) => r?,
        };
        let AddTorrentResponse::ListOnly(found) = response else {
            anyhow::bail!("Missing torrent details");
        };
        let prepared = preparation::prepare(
            self.engine,
            &mut self.job,
            found,
            self.paused,
            &mut self.commands,
            self.updates,
        )
        .await?;
        let Some(prepared) = prepared else {
            return Ok(End::Stopped);
        };
        let _open = self.engine.open_files(prepared.chosen.len());
        let response = session
            .add_torrent(prepared.input, Some(prepared.options))
            .await?;
        let AddTorrentResponse::Added(id, handle) = response else {
            anyhow::bail!("this torrent is already in the list");
        };
        *added = Some(id.into());
        #[cfg(windows)]
        let mut unmarked = Some(prepared.paths);
        let mut ticks = tokio::time::interval(Duration::from_millis(450));
        loop {
            let stats = handle.stats();
            if let Some(error) = stats.error {
                return Err(EngineMessage(error).into());
            }
            // Interrupting an in-flight check in librqbit strands the verifier.
            // Apply the requested state when the handle becomes controllable.
            match (stats.state, self.paused) {
                (State::Live, true) => {
                    session.pause(&handle).await?;
                    continue;
                }
                (State::Paused, false) => {
                    session.unpause(&handle).await?;
                    continue;
                }
                _ => {}
            }
            #[cfg(windows)]
            if !matches!(stats.state, State::Initializing { .. }) {
                if let Some(files) = unmarked.take() {
                    tokio::task::spawn_blocking(move || {
                        crate::safety::mark_from_internet(&files)
                    })
                    .await?;
                }
            }
            // Do the per-file accounting outside the channel lock.
            let mut progress = self.updates.borrow().clone();
            progress.update(
                &stats,
                &prepared.chosen,
                self.paused,
                self.job.seed,
            )?;
            self.updates.send_replace(progress);
            if stats.finished && !self.job.seed {
                return Ok(End::Complete);
            }
            tokio::select! {
                _ = ticks.tick() => {},
                cmd = self.commands.recv() => match cmd {
                    None => return Ok(End::Stopped),
                    Some(Action::Pause) => self.paused = true,
                    Some(Action::Resume) => self.paused = false,
                    Some(Action::Begin(_)) => {},
                }
            }
        }
    }
}
