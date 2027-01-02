//! Bear Torrent patch: how many blocks to keep requested from one peer.

use std::time::{Duration, Instant};

/// Requested from every peer that accepts this many, however slow it is.
const FLOOR: usize = 128;
/// Assumed of a peer that has not said how many requests it accepts.
const UNSTATED: usize = 500;
/// The most requested from one peer, which is 32 MiB of blocks.
pub(super) const CEILING: usize = 2000;
/// How often the window is sized to the peer's speed.
const REVIEW: Duration = Duration::from_millis(500);
/// How much of a peer's speed to keep requested, as in libtorrent.
const QUEUE_SECONDS: f64 = 3.0;

/// A fixed number of outstanding requests caps the speed of a fast peer that is far
/// away, so the number follows the speed of the peer.
pub(super) struct RequestWindow {
    size: usize,
    limit: usize,
    arrived: usize,
    since: Instant,
}

impl RequestWindow {
    /// `most` is the limit of this engine, before the peer states its own.
    pub(super) fn new(most: usize, now: Instant) -> Self {
        let limit = most.min(UNSTATED);
        Self {
            size: limit.min(FLOOR),
            limit,
            arrived: 0,
            since: now,
        }
    }

    pub(super) fn size(&self) -> usize {
        self.size
    }

    /// The peer stated how many requests it accepts. True if the window changed.
    pub(super) fn set_limit(&mut self, limit: usize) -> bool {
        self.limit = limit;
        let size = self.size.max(FLOOR).min(limit);
        std::mem::replace(&mut self.size, size) != size
    }

    /// Counts a block that was asked for and came. True if the window changed.
    pub(super) fn block_arrived(&mut self, now: Instant) -> bool {
        self.arrived += 1;
        let elapsed = now.duration_since(self.since);
        if elapsed < REVIEW {
            return false;
        }
        let wanted = (self.arrived as f64 * QUEUE_SECONDS
            / elapsed.as_secs_f64()) as usize;
        self.arrived = 0;
        self.since = now;
        let size = wanted.clamp(self.limit.min(FLOOR), self.limit);
        std::mem::replace(&mut self.size, size) != size
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn after(window: &mut RequestWindow, blocks: usize, now: Instant) -> usize {
        window.arrived = blocks - 1;
        window.block_arrived(now);
        window.size()
    }

    #[test]
    fn the_window_follows_the_peer_speed_within_its_limits() {
        let start = Instant::now();
        let second = |n| start + Duration::from_secs(n);
        let mut window = RequestWindow::new(CEILING, start);
        assert_eq!(window.size(), FLOOR);
        assert_eq!(after(&mut window, 1000, second(1)), UNSTATED);
        assert!(!window.set_limit(CEILING));
        assert_eq!(after(&mut window, 400, second(2)), 1200);
        assert_eq!(after(&mut window, 5000, second(3)), CEILING);
        assert_eq!(after(&mut window, 1, second(4)), FLOOR);
        assert!(window.set_limit(32));
        assert_eq!(window.size(), 32);
        assert_eq!(after(&mut window, 1000, second(5)), 32);
    }
}
