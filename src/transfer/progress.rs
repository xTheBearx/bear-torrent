//! A single activity describes the current work. Phase and command availability
//! are projections, so the UI and persistence see the same state.

use super::{Failure, Review, Torrent};
use crate::{network::Network, safety};
use anyhow::Result;
use librqbit::{TorrentStats, TorrentStatsState as State};
use std::{collections::HashSet, sync::Arc};

#[derive(Default, Clone, Copy, PartialEq, Eq, Debug)]
pub enum Phase {
    #[default]
    Finding,
    Review,
    Active,
    Paused,
    Complete,
    Stopped,
    Failed,
}

impl Phase {
    pub fn ended(self) -> bool {
        matches!(self, Self::Complete | Self::Stopped | Self::Failed)
    }
}

/// Which command should take effect once the network is available again.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Intent {
    Review,
    Run,
    Pause,
}

#[derive(Default, Debug, Clone, PartialEq, Eq)]
pub enum Activity {
    #[default]
    Finding,
    Review,
    Waiting {
        network: Option<String>,
        intent: Intent,
    },
    Starting {
        paused: bool,
    },
    Checking {
        paused: bool,
    },
    Downloading,
    Paused,
    Seeding,
    Finishing,
    Complete,
    Stopped,
    Failed(Failure),
}

impl Activity {
    pub(super) fn connecting(
        network: &Network,
        accepted: bool,
        paused: bool,
    ) -> Self {
        match network {
            Network::Missing(name) => Self::Waiting {
                network: name.as_deref().map(safety::clean),
                intent: match (accepted, paused) {
                    (false, _) => Intent::Review,
                    (true, false) => Intent::Run,
                    (true, true) => Intent::Pause,
                },
            },
            _ if accepted => Self::Starting { paused },
            _ => Self::Finding,
        }
    }

    /// A command received while waiting must not erase the waiting state.
    pub(super) fn set_paused(&mut self, requested: bool) {
        match self {
            Self::Starting { paused } => *paused = requested,
            Self::Waiting { intent, .. } if *intent != Intent::Review => {
                *intent = if requested {
                    Intent::Pause
                } else {
                    Intent::Run
                };
            }
            _ => {}
        }
    }

    fn from_stats(
        stats: &TorrentStats,
        paused: bool,
        seed: bool,
    ) -> Result<Self> {
        Ok(match stats.state {
            State::Initializing { .. } => Self::Checking { paused },
            State::Paused => Self::Paused,
            State::Live if stats.finished && seed => Self::Seeding,
            State::Live if stats.finished => Self::Finishing,
            State::Live => Self::Downloading,
            State::Error => anyhow::bail!("Torrent engine error"),
        })
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Rates {
    /// MiB per second.
    pub down: f64,
    pub up: f64,
    pub peers: u32,
    /// librqbit exposes its remaining time as a display value.
    pub left: Option<String>,
}

#[derive(Default, Clone)]
pub struct Progress {
    pub activity: Activity,
    pub title: String,
    pub bytes: u64,
    pub total: u64,
    pub uploaded: u64,
    pub rates: Option<Rates>,
    /// Survives terminal updates even when observers miss the active state.
    pub started: bool,
    /// Every chosen file is complete, even while paused or sharing.
    pub finished: bool,
    pub review: Option<Arc<Review>>,
    pub torrent: Option<Arc<Torrent>>,
}

impl Progress {
    pub fn phase(&self) -> Phase {
        use Activity::*;
        match &self.activity {
            Finding
            | Waiting {
                intent: Intent::Review,
                ..
            } => Phase::Finding,
            Review => Phase::Review,
            Paused
            | Starting { paused: true }
            | Checking { paused: true }
            | Waiting {
                intent: Intent::Pause,
                ..
            } => Phase::Paused,
            Downloading
            | Seeding
            | Finishing
            | Starting { paused: false }
            | Checking { paused: false }
            | Waiting {
                intent: Intent::Run,
                ..
            } => Phase::Active,
            Complete => Phase::Complete,
            Stopped => Phase::Stopped,
            Failed(_) => Phase::Failed,
        }
    }

    /// Only a running or fully paused handle accepts pause/resume immediately.
    pub fn ready(&self) -> bool {
        matches!(
            self.activity,
            Activity::Paused
                | Activity::Downloading
                | Activity::Seeding
                | Activity::Finishing
        )
    }

    /// A pause asked for now is kept, also before the engine can act on it.
    pub fn pausable(&self) -> bool {
        use Activity::*;
        self.ready() && self.activity != Paused
            || matches!(
                self.activity,
                Starting { paused: false }
                    | Checking { paused: false }
                    | Waiting {
                        intent: Intent::Run,
                        ..
                    }
            )
    }

    /// Compare the fields written by update, including exact sorting keys.
    pub(super) fn same_stats(&self, other: &Self) -> bool {
        self.activity == other.activity
            && self.bytes == other.bytes
            && self.uploaded == other.uploaded
            && self.finished == other.finished
            && self.rates == other.rates
    }

    pub(super) fn update(
        &mut self,
        stats: &TorrentStats,
        chosen: &HashSet<usize>,
        paused: bool,
        seed: bool,
    ) -> Result<()> {
        self.activity = Activity::from_stats(stats, paused, seed)?;
        // Piece totals include hybrid padding and fragments of excluded
        // files. Checked bytes are not necessarily downloaded bytes.
        self.bytes = chosen
            .iter()
            .filter_map(|id| stats.file_progress.get(*id))
            .sum();
        self.uploaded = stats.uploaded_bytes;
        self.finished = stats.finished;
        self.rates = stats.live.as_ref().map(|live| Rates {
            down: live.download_speed.mbps,
            up: live.upload_speed.mbps,
            peers: live.snapshot.peer_stats.live,
            left: live
                .time_remaining
                .as_ref()
                .filter(|_| !stats.finished)
                .map(ToString::to_string),
        });
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn phase_and_readiness_follow_the_activity() {
        use Activity::*;
        for (activity, phase, ready) in [
            (Finding, Phase::Finding, false),
            (Review, Phase::Review, false),
            (Starting { paused: false }, Phase::Active, false),
            (Starting { paused: true }, Phase::Paused, false),
            (Checking { paused: true }, Phase::Paused, false),
            (Checking { paused: false }, Phase::Active, false),
            (Downloading, Phase::Active, true),
            (Paused, Phase::Paused, true),
            (Seeding, Phase::Active, true),
            (Finishing, Phase::Active, true),
            (Complete, Phase::Complete, false),
            (Stopped, Phase::Stopped, false),
            (Failed(Failure::DiskFull), Phase::Failed, false),
        ] {
            let p = Progress {
                activity,
                ..Default::default()
            };
            assert_eq!(
                (p.phase(), p.ready()),
                (phase, ready),
                "{:?}",
                p.activity
            );
        }
    }

    fn checking_stats() -> TorrentStats {
        TorrentStats {
            state: State::Initializing { paused: false },
            file_progress: vec![],
            error: None,
            progress_bytes: 99,
            uploaded_bytes: 0,
            total_bytes: 100,
            finished: false,
            live: None,
        }
    }

    #[test]
    fn verifying_and_sharing_preserve_intent_and_selected_byte_counts() {
        let mut stats = checking_stats();
        let chosen = HashSet::from([0, 2]);
        let mut p = Progress {
            total: 40,
            started: true,
            ..Default::default()
        };
        // A new pause request must be visible before the engine can apply it.
        p.update(&stats, &chosen, true, true).unwrap();
        assert_eq!(p.activity, Activity::Checking { paused: true });
        assert_eq!(p.bytes, 0);

        stats.state = State::Paused;
        stats.file_progress = vec![10, 60, 30];
        stats.finished = true;
        p.update(&stats, &chosen, true, true).unwrap();
        assert_eq!(p.activity, Activity::Paused);
        assert!(p.finished);
        assert_eq!((p.bytes, p.total), (40, 40));

        stats.state = State::Live;
        stats.uploaded_bytes = 17;
        p.update(&stats, &chosen, false, true).unwrap();
        assert_eq!(p.activity, Activity::Seeding);
        assert_eq!(p.uploaded, 17);
        assert!(p.finished);
        p.update(&stats, &chosen, false, false).unwrap();
        assert_eq!(p.activity, Activity::Finishing);
    }

    #[test]
    fn changing_intent_does_not_invent_a_connection() {
        let network = Network::Missing(Some("office".into()));
        let mut p = Progress {
            activity: Activity::connecting(&network, false, false),
            ..Default::default()
        };
        p.activity.set_paused(true);
        assert_eq!(p.phase(), Phase::Finding);
        p.activity = Activity::connecting(&network, true, false);
        for paused in [true, false, true] {
            p.activity.set_paused(paused);
            assert_eq!(
                p.activity,
                Activity::connecting(&network, true, paused)
            );
            assert_eq!(
                p.phase(),
                if paused { Phase::Paused } else { Phase::Active }
            );
            assert!(!p.ready());
        }
    }
}
