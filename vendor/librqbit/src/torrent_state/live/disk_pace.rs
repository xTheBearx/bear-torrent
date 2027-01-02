//! Bear Torrent patch: decide how a downloaded block reaches the disk.
//!
//! A block is 16 KiB and normally lands in the system's cache in microseconds.
//! Handing the worker over for each one (`block_in_place`) cost more than the
//! write and halved the download speed on a fast link. So blocks are written
//! directly while the disk answers quickly. After a slow write, such as on a
//! full cache or a network drive, the following ones hand the worker over, so
//! that other transfers keep running.

use std::{
    sync::atomic::{AtomicU32, Ordering::Relaxed},
    time::Duration,
};

/// A direct write that takes longer than this marks the disk as slow.
const SLOW: Duration = Duration::from_millis(5);
/// How many blocks are handed over after a slow write: 64 MiB of them.
const CAUTION: u32 = 4096;

#[derive(Default)]
pub(super) struct DiskPace(AtomicU32);

impl DiskPace {
    pub(super) fn is_slow(&self) -> bool {
        self.0.load(Relaxed) > 0
    }

    /// Takes note of how long one block took to write.
    pub(super) fn wrote(&self, took: Duration) {
        // Peers may overwrite each other's count. It only has to be roughly right.
        let left = self.0.load(Relaxed);
        if took > SLOW {
            self.0.store(CAUTION, Relaxed);
        } else if left > 0 {
            self.0.store(left - 1, Relaxed);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_slow_write_makes_the_next_ones_cautious_for_a_while() {
        let pace = DiskPace::default();
        pace.wrote(Duration::from_micros(20));
        assert!(!pace.is_slow());
        pace.wrote(SLOW * 2);
        for _ in 0..CAUTION {
            assert!(pace.is_slow());
            pace.wrote(Duration::from_micros(20));
        }
        assert!(!pace.is_slow());
    }
}
