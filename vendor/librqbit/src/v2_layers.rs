//! Bear Torrent patch: a v2 magnet link leads to the torrent's info dict, which only has
//! one hash per file. This asks the same peer for the hashes of the pieces.

use std::collections::HashMap;

use anyhow::Context;
use librqbit_core::v2::{Hash, V2Info};
use peer_binary_protocol::HashRequest;

/// The most hashes to ask for at once. Clients refuse larger requests.
const MOST: usize = 512;
/// How many requests to have open.
const WINDOW: usize = 64;

pub(crate) struct LayerRequests {
    v2: V2Info,
    /// Files whose hashes are needed, as root and number of pieces.
    files: Vec<(Hash, usize)>,
    /// The file and piece to ask for next.
    next: (usize, usize),
    open: HashMap<HashRequest, usize>,
    /// What was received, by root.
    layers: HashMap<Hash, Vec<u8>>,
}

impl LayerRequests {
    pub fn new(v2: V2Info) -> Self {
        Self {
            files: v2.missing(),
            v2,
            next: (0, 0),
            open: HashMap::new(),
            layers: HashMap::new(),
        }
    }

    /// The next request to send, unless enough are open.
    pub fn next(&mut self) -> Option<HashRequest> {
        let (file, index) = self.next;
        let (root, pieces) = *self.files.get(file)?;
        if self.open.len() >= WINDOW {
            return None;
        }
        #[allow(clippy::cast_possible_truncation)]
        let request = HashRequest {
            root,
            base: self.v2.piece_layer(),
            index: index as u32,
            length: pieces.next_power_of_two().min(MOST) as u32,
            // The whole layer is checked in the end.
            proofs: 0,
        };
        self.open.insert(request, file);
        self.next = if index + MOST < pieces {
            (file, index + MOST)
        } else {
            (file + 1, 0)
        };
        Some(request)
    }

    pub fn receive(&mut self, request: &HashRequest, hashes: &[u8]) -> anyhow::Result<()> {
        let file = self
            .open
            .remove(request)
            .context("peer sent hashes that were not asked for")?;
        let (root, pieces) = self.files[file];
        let layer = self
            .layers
            .entry(root)
            .or_insert_with(|| vec![0; pieces * 32]);
        // The end of the last part is padding.
        let part = layer
            .chunks_mut(MOST * 32)
            .nth(request.index as usize / MOST);
        let part = part.context("bug: no such part")?;
        let hashes = hashes
            .get(..part.len())
            .context("peer sent too few hashes")?;
        part.copy_from_slice(hashes);
        Ok(())
    }

    /// True when nothing is left to ask or wait for.
    pub fn done(&self) -> bool {
        self.open.is_empty() && self.next.0 == self.files.len()
    }

    /// Check everything that was received.
    pub fn finish(mut self) -> anyhow::Result<V2Info> {
        self.v2
            .set_layers(|root| self.layers.get(root).map(|l| &l[..]))
            .context("peer sent wrong hashes")?;
        Ok(self.v2)
    }
}
