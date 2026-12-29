//! Bear Torrent patch: torrents that only have BitTorrent v2 data (BEP 52).
//!
//! The engine knows one long run of bytes cut into pieces, and a list of files that
//! covers it. A v2 torrent is described to it in that form: the files in the order of
//! the file tree, with padding between them so that each starts at a new piece. What
//! is different is kept here: the last piece of a file stops where the file does, and
//! pieces are checked with SHA-256 hash trees.

use std::{
    collections::{BTreeMap, HashMap},
    marker::PhantomData,
    sync::Arc,
};

use bencode::{DeserializeError, WithRawBytes};
use buffers::{ByteBuf, ByteBufOwned};
use bytes::Bytes;
use clone_to_owned::CloneToOwned;
use serde::de::{Error as _, IgnoredAny};
use serde_derive::Deserialize;
use sha1w::{ISha256, Sha256};

use crate::{
    Error, Id32,
    constants::CHUNK_SIZE,
    torrent_metainfo::{TorrentMetaV1, TorrentMetaV1File, TorrentMetaV1Info, TorrentMetaV1Owned},
};

pub type Hash = [u8; 32];

/// A v2 info dict can claim a huge size in a few bytes, while every piece costs memory.
/// For v1 the piece hashes, which are in the dict, set about the same limit.
const MAX_PIECES: u64 = 1 << 20;
/// The names of folders are written once, but copied for every file inside.
const MAX_PATH_BYTES: usize = 64 * 1024 * 1024;
/// The most hashes in one reply. Known clients never ask for more.
const MAX_HASHES: u32 = 512;

fn sha256(data: &[u8]) -> Hash {
    let mut h = Sha256::new();
    h.update(data);
    h.finish()
}

fn parent(left: &Hash, right: &Hash) -> Hash {
    let mut h = Sha256::new();
    h.update(left);
    h.update(right);
    h.finish()
}

/// The hash of a tree without data, which has 2^height empty blocks.
fn padding(height: u32) -> Hash {
    (0..height).fold([0; 32], |h, _| parent(&h, &h))
}

/// Every layer of a hash tree, from the given one to the root. Missing hashes at the
/// end count as `pad`.
fn tree(bottom: Vec<Hash>, mut pad: Hash) -> Vec<Vec<Hash>> {
    let mut layers = vec![bottom];
    while let Some(last) = layers.last().filter(|l| l.len() > 1) {
        let next = last
            .chunks(2)
            .map(|c| parent(&c[0], c.get(1).unwrap_or(&pad)))
            .collect();
        layers.push(next);
        pad = parent(&pad, &pad);
    }
    layers
}

/// Hashes the data of one piece.
pub struct PieceHasher {
    blocks: Vec<Hash>,
    current: Sha256,
    filled: usize,
}

impl Default for PieceHasher {
    fn default() -> Self {
        Self {
            blocks: Vec::new(),
            current: Sha256::new(),
            filled: 0,
        }
    }
}

impl PieceHasher {
    pub fn update(&mut self, mut data: &[u8]) {
        while !data.is_empty() {
            let (now, rest) = data.split_at(data.len().min(CHUNK_SIZE as usize - self.filled));
            self.current.update(now);
            self.filled += now.len();
            data = rest;
            if self.filled == CHUNK_SIZE as usize {
                self.end_block();
            }
        }
    }

    fn end_block(&mut self) {
        let done = std::mem::replace(&mut self.current, Sha256::new());
        self.blocks.push(done.finish());
        self.filled = 0;
    }

    /// The root of the smallest tree that has room for the data, and at least `blocks`.
    fn finish(mut self, blocks: usize) -> Hash {
        if self.filled > 0 {
            self.end_block();
        }
        let layers = tree(self.blocks, [0; 32]);
        let mut height = (layers.len() - 1) as u32;
        let mut root = *layers.last().and_then(|l| l.first()).unwrap_or(&[0; 32]);
        while 1usize << height < blocks {
            root = parent(&root, &padding(height));
            height += 1;
        }
        root
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct V2File {
    first_piece: u32,
    len: u64,
    root: Hash,
    /// The hash of each piece, then the layers above up to the root. Empty if the file
    /// is not larger than a piece, and until the hashes are known.
    layers: Vec<Vec<Hash>>,
}

/// What a v2 torrent has besides the v1 description of its files.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct V2Info {
    piece_length: u32,
    /// The files that have content.
    files: Vec<V2File>,
}

impl V2Info {
    fn pieces(&self, f: &V2File) -> usize {
        // Limited by MAX_PIECES.
        f.len.div_ceil(self.piece_length as u64) as usize
    }

    /// The layer of the hash tree where a hash covers a piece.
    pub fn piece_layer(&self) -> u32 {
        (self.piece_length / CHUNK_SIZE).ilog2()
    }

    /// The pieces that are shorter than others, because their file ends, and their sizes.
    pub(crate) fn short_pieces(&self) -> Vec<(u32, u32)> {
        let ends = self.files.iter().filter_map(|f| {
            let rest = (f.len % self.piece_length as u64) as u32;
            (rest > 0).then(|| (f.first_piece + self.pieces(f) as u32 - 1, rest))
        });
        ends.collect()
    }

    /// Compare a piece with its hash. None if there is no such piece or hash.
    pub fn check(&self, piece: u32, data: PieceHasher) -> Option<bool> {
        let next = self.files.partition_point(|f| f.first_piece <= piece);
        let f = &self.files[next.checked_sub(1)?];
        let index = (piece - f.first_piece) as usize;
        if self.pieces(f) == 1 {
            return (index == 0).then(|| data.finish(1) == f.root);
        }
        let expected = f.layers.first()?.get(index)?;
        Some(data.finish((self.piece_length / CHUNK_SIZE) as usize) == *expected)
    }

    /// The files whose piece hashes are not known, as root and number of pieces.
    /// Files with the same content share a root.
    pub fn missing(&self) -> Vec<(Hash, usize)> {
        let missing = self
            .files
            .iter()
            .filter(|f| f.layers.is_empty() && self.pieces(f) > 1)
            .map(|f| (f.root, self.pieces(f)));
        missing.collect::<HashMap<_, _>>().into_iter().collect()
    }

    /// Store the piece hashes of the files with these roots, if they are the right ones.
    pub fn set_layers<'a>(
        &mut self,
        find: impl Fn(&Hash) -> Option<&'a [u8]>,
    ) -> crate::Result<()> {
        let pad = padding(self.piece_layer());
        for i in 0..self.files.len() {
            let f = &self.files[i];
            let expected = self.pieces(f) * 32;
            if expected == 32 || !f.layers.is_empty() {
                continue;
            }
            let Some(hashes) = find(&f.root) else {
                continue;
            };
            if hashes.len() != expected {
                return Err(Error::V2PieceLayersWrongSize {
                    expected,
                    actual: hashes.len(),
                });
            }
            let hashes = hashes.chunks_exact(32).map(|h| h.try_into().unwrap());
            let layers = tree(hashes.collect(), pad);
            if layers.last().and_then(|l| l.first()) != Some(&f.root) {
                return Err(Error::V2PieceLayersRootMismatch);
            }
            self.files[i].layers = layers;
        }
        Ok(())
    }

    pub(crate) fn is_complete(&self) -> bool {
        let mut large = self.files.iter().filter(|f| self.pieces(f) > 1);
        large.all(|f| !f.layers.is_empty())
    }

    /// The bencoded "piece layers" of a torrent file.
    pub fn piece_layers(&self) -> Vec<u8> {
        let known = self
            .files
            .iter()
            .filter_map(|f| Some((f.root, f.layers.first()?)));
        let mut out = b"d".to_vec();
        for (root, layer) in known.collect::<BTreeMap<_, _>>() {
            out.extend(b"32:");
            out.extend(root);
            out.extend(format!("{}:", layer.len() * 32).bytes());
            out.extend(layer.iter().flatten());
        }
        out.push(b'e');
        out
    }

    /// Answer a request for a part of a hash tree: `length` hashes of the layer `base`,
    /// then those needed to compute the hash that is `proofs` layers further up.
    /// Only layers where a hash covers at least a piece are known.
    pub fn hashes(
        &self,
        root: &Hash,
        base: u32,
        index: u32,
        length: u32,
        proofs: u32,
    ) -> Option<Vec<u8>> {
        let mut known = self.files.iter().filter(|f| !f.layers.is_empty());
        let f = known.find(|f| f.root == *root)?;
        let start = base.checked_sub(self.piece_layer())? as usize;
        let above = (f.layers.len() - 1).checked_sub(start)? as u32;
        let end = index.checked_add(length)?;
        if !length.is_power_of_two()
            || length > MAX_HASHES
            || index % length != 0
            || end as u64 > 1 << above
            || proofs >= above
        {
            return None;
        }
        let mut out = Vec::with_capacity(length as usize * 32 + 1024);
        let mut pad = padding(base);
        out.extend((index..end).flat_map(|i| *f.layers[start].get(i as usize).unwrap_or(&pad)));
        for up in 0..=proofs {
            // The lower ones follow from the hashes that were asked for.
            if up >= length.ilog2() {
                let sibling = (index >> up) as usize ^ 1;
                out.extend(f.layers[start + up as usize].get(sibling).unwrap_or(&pad));
            }
            pad = parent(&pad, &pad);
        }
        Some(out)
    }
}

/// A folder's contents, in order.
type Entries<'a> = Vec<(&'a [u8], Node<'a>)>;

enum Node<'a> {
    File(Properties<'a>),
    Folder(Entries<'a>),
}

#[derive(Deserialize)]
struct Properties<'a> {
    length: u64,
    #[serde(borrow, rename = "pieces root")]
    root: Option<ByteBuf<'a>>,
    #[serde(borrow)]
    attr: Option<ByteBuf<'a>>,
    #[serde(borrow, rename = "symlink path")]
    symlink_path: Option<Vec<ByteBuf<'a>>>,
}

impl<'de: 'a, 'a> serde::Deserialize<'de> for Node<'a> {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        struct Visitor<'a>(PhantomData<&'a ()>);
        impl<'de: 'a, 'a> serde::de::Visitor<'de> for Visitor<'a> {
            type Value = Node<'a>;

            fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str("a file or folder")
            }

            // The parser limits the depth.
            fn visit_map<A: serde::de::MapAccess<'de>>(
                self,
                mut map: A,
            ) -> Result<Node<'a>, A::Error> {
                let mut entries: Entries<'a> = Vec::new();
                while let Some(name) = map.next_key::<&[u8]>()? {
                    if name.is_empty() {
                        let file = map.next_value()?;
                        if !entries.is_empty() || map.next_key::<IgnoredAny>()?.is_some() {
                            return Err(A::Error::custom("a file is also a folder"));
                        }
                        return Ok(Node::File(file));
                    }
                    // The order decides which piece belongs to which file.
                    if entries.last().is_some_and(|(last, _)| *last >= name) {
                        return Err(A::Error::custom("the files are not sorted"));
                    }
                    entries.push((name, map.next_value()?));
                }
                Ok(Node::Folder(entries))
            }
        }
        d.deserialize_map(Visitor(PhantomData))
    }
}

#[derive(Deserialize)]
struct Info<'a> {
    #[serde(borrow)]
    name: Option<ByteBuf<'a>>,
    #[serde(rename = "piece length")]
    piece_length: u32,
    #[serde(rename = "meta version")]
    meta_version: Option<u32>,
    #[serde(borrow, rename = "file tree")]
    tree: Node<'a>,
    #[serde(default)]
    private: bool,
}

#[derive(Deserialize)]
struct Torrent<'a> {
    #[serde(borrow)]
    announce: Option<ByteBuf<'a>>,
    #[serde(borrow, rename = "announce-list", default)]
    announce_list: Vec<Vec<ByteBuf<'a>>>,
    #[serde(borrow)]
    info: WithRawBytes<Info<'a>, ByteBuf<'a>>,
    #[serde(borrow, rename = "piece layers", default)]
    layers: HashMap<&'a [u8], &'a [u8]>,
}

/// Collects files as the engine wants them.
struct Files<'a> {
    source: &'a Bytes,
    piece_length: u32,
    offset: u64,
    path_bytes: usize,
    v1: Vec<TorrentMetaV1File<ByteBufOwned>>,
    v2: Vec<V2File>,
}

impl<'a> Files<'a> {
    fn owned(&self, slice: &[u8]) -> ByteBufOwned {
        ByteBufOwned(self.source.slice_ref(slice))
    }

    fn add_folder(&mut self, path: &mut Vec<&'a [u8]>, entries: &Entries<'a>) -> crate::Result<()> {
        for (name, node) in entries {
            if *name == b"." {
                return Err(Error::V2FileTreeDotComponent);
            }
            path.push(name);
            match node {
                Node::Folder(entries) => self.add_folder(path, entries)?,
                Node::File(file) => self.add_file(path, file)?,
            }
            path.pop();
        }
        Ok(())
    }

    fn add_file(&mut self, path: &[&[u8]], file: &Properties<'a>) -> crate::Result<()> {
        self.path_bytes += path.iter().map(|p| p.len() + 32).sum::<usize>();
        if self.path_bytes > MAX_PATH_BYTES {
            return Err(Error::V2TooManyFiles);
        }
        let piece = self.piece_length as u64;
        if file.length > 0 {
            let start = self.offset.next_multiple_of(piece);
            if start > self.offset {
                // Its name does not matter, because it is never used.
                self.v1.push(TorrentMetaV1File {
                    length: start - self.offset,
                    path: vec![ByteBufOwned(Bytes::from_static(b"padding"))],
                    attr: Some(ByteBufOwned(Bytes::from_static(b"p"))),
                    sha1: None,
                    symlink_path: None,
                });
            }
            self.offset = start
                .checked_add(file.length)
                .filter(|end| end.div_ceil(piece) <= MAX_PIECES)
                .ok_or(Error::V2TooManyPieces)?;
            self.v2.push(V2File {
                first_piece: (start / piece) as u32,
                len: file.length,
                root: file
                    .root
                    .and_then(|r| r.0.try_into().ok())
                    .ok_or(Error::V2MissingPiecesRoot)?,
                layers: Vec::new(),
            });
        }
        self.v1.push(TorrentMetaV1File {
            length: file.length,
            path: path.iter().map(|p| self.owned(p)).collect(),
            // Only the padding above may be left out of the list of files.
            attr: file
                .attr
                .filter(|a| !a.0.contains(&b'p'))
                .map(|a| self.owned(a.0)),
            sha1: None,
            symlink_path: file.symlink_path.clone_to_owned(Some(self.source)),
        });
        Ok(())
    }
}

/// Describe an info dict as if it was a v1 one.
fn convert(
    info: &Info<'_>,
    source: &Bytes,
) -> crate::Result<(TorrentMetaV1Info<ByteBufOwned>, V2Info)> {
    match info.meta_version {
        Some(2) => {}
        Some(other) => return Err(Error::V2UnsupportedMetaVersion(other)),
        None => return Err(Error::V2MissingMetaVersion),
    }
    if !info.piece_length.is_power_of_two() || info.piece_length < CHUNK_SIZE {
        return Err(Error::V2InvalidPieceLength(info.piece_length));
    }
    let Node::Folder(entries) = &info.tree else {
        return Err(Error::V2FileTreeRootIsFile);
    };
    let mut files = Files {
        source,
        piece_length: info.piece_length,
        offset: 0,
        path_bytes: 0,
        v1: Vec::new(),
        v2: Vec::new(),
    };
    files.add_folder(&mut Vec::new(), entries)?;
    let mut v1 = TorrentMetaV1Info {
        name: info.name.map(|n| files.owned(n.0)),
        piece_length: info.piece_length,
        private: info.private,
        ..Default::default()
    };
    match &**entries {
        [(name, Node::File(_))] if info.name.is_some_and(|n| n.0 == *name) => {
            let file = files.v1.pop().ok_or(Error::BadTorrentNoFiles)?;
            v1.length = Some(file.length);
            v1.attr = file.attr;
            v1.symlink_path = file.symlink_path;
        }
        _ => v1.files = Some(files.v1),
    }
    let v2 = V2Info {
        piece_length: info.piece_length,
        files: files.v2,
    };
    Ok((v1, v2))
}

/// True for an info dict without the v1 description that hybrid torrents also have.
fn is_v2_only(info: &Peek) -> bool {
    info.pieces.is_none() && info.tree.is_some()
}

#[derive(Deserialize)]
struct Peek {
    pieces: Option<IgnoredAny>,
    #[serde(rename = "file tree")]
    tree: Option<IgnoredAny>,
}

/// Read a torrent file that only has v2 data. None if it is another kind.
pub fn torrent_from_bytes(bytes: &Bytes) -> Result<Option<TorrentMetaV1Owned>, DeserializeError> {
    #[derive(Deserialize)]
    struct Outer {
        info: Peek,
    }
    if !bencode::from_bytes::<Outer>(bytes).is_ok_and(|t| is_v2_only(&t.info)) {
        return Ok(None);
    }
    let t: Torrent<'_> = bencode::from_bytes(bytes).map_err(|e| e.into_kind())?;
    let read = || {
        let (mut info, mut v2) = convert(&t.info.data, bytes)?;
        v2.set_layers(|root| t.layers.get(&root[..]).copied())?;
        info.v2 = Some(Arc::new(v2));
        Ok::<_, Error>(info)
    };
    let raw_bytes = t.info.raw_bytes.clone_to_owned(Some(bytes));
    Ok(Some(TorrentMetaV1 {
        announce: t.announce.clone_to_owned(Some(bytes)),
        announce_list: t.announce_list.clone_to_owned(Some(bytes)),
        info: WithRawBytes {
            data: read().map_err(DeserializeError::custom)?,
            raw_bytes,
        },
        comment: None,
        created_by: None,
        encoding: None,
        publisher: None,
        publisher_url: None,
        creation_date: None,
        info_hash: info_hash(t.info.raw_bytes.0).truncate_for_dht(),
    }))
}

/// Read an info dict that only has v2 data. None if it is another kind.
/// The hashes of the pieces are not in it, and need to be added.
pub fn info_from_bytes(
    bytes: &Bytes,
) -> Result<Option<(TorrentMetaV1Info<ByteBufOwned>, V2Info)>, DeserializeError> {
    if !bencode::from_bytes::<Peek>(bytes).is_ok_and(|i| is_v2_only(&i)) {
        return Ok(None);
    }
    let info: Info<'_> = bencode::from_bytes(bytes).map_err(|e| e.into_kind())?;
    convert(&info, bytes)
        .map(Some)
        .map_err(DeserializeError::custom)
}

pub fn info_hash(info: &[u8]) -> Id32 {
    Id32::new(sha256(info))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A file of 32 KiB pieces, without its piece hashes, and those hashes.
    fn file(pieces: usize) -> (V2Info, Vec<u8>) {
        let hashes: Vec<Hash> = (0..pieces).map(|i| sha256(&i.to_be_bytes())).collect();
        let layers = tree(hashes.clone(), padding(1));
        let v2 = V2Info {
            piece_length: 32768,
            files: vec![V2File {
                first_piece: 0,
                len: pieces as u64 * 32768 - 5,
                root: layers.last().unwrap()[0],
                layers: Vec::new(),
            }],
        };
        (v2, hashes.concat())
    }

    #[test]
    fn hashes_prove_that_they_belong_to_the_file() {
        for pieces in [2, 3, 8, 13] {
            let (mut v2, layer) = file(pieces);
            let root = v2.files[0].root;
            assert_eq!(v2.hashes(&root, 1, 0, 2, 0), None);
            v2.set_layers(|_| Some(&layer)).unwrap();
            let height = pieces.next_power_of_two().ilog2();
            for part in 0..=height {
                let length = 1u32 << part;
                for index in (0..1 << height).step_by(length as usize) {
                    let got = v2.hashes(&root, 1, index, length, height - 1).unwrap();
                    let got: Vec<Hash> = got.chunks(32).map(|h| h.try_into().unwrap()).collect();
                    let (asked, proofs) = got.split_at(length as usize);
                    let mut hash = tree(asked.to_vec(), [0; 32]).last().unwrap()[0];
                    for (i, proof) in proofs.iter().enumerate() {
                        hash = if index >> (part as usize + i) & 1 == 0 {
                            parent(&hash, proof)
                        } else {
                            parent(proof, &hash)
                        };
                    }
                    assert_eq!(hash, root, "{pieces} {index} {length}");
                }
            }
            let most = u32::MAX;
            for (base, index, length, proofs) in [
                (0, 0, 2, 0),
                (1, 0, 0, 0),
                (1, 0, 3, 0),
                (1, 1, 2, 0),
                (1, 32, 2, 0),
                (1, 0, 1024, 0),
                (1, most, 1, 0),
                (1, 1 << 31, 1 << 31, most),
                (most, 0, 2, 0),
                (1, 0, 2, height),
            ] {
                assert_eq!(v2.hashes(&root, base, index, length, proofs), None);
            }
            assert_eq!(v2.hashes(&[1; 32], 1, 0, 2, 0), None);
        }
    }

    #[test]
    fn short_data_is_hashed_without_padding() {
        let mut hasher = PieceHasher::default();
        hasher.update(b"ab");
        hasher.update(b"c");
        assert_eq!(hasher.finish(1), sha256(b"abc"));
        let mut hasher = PieceHasher::default();
        hasher.update(b"abc");
        let first = parent(&sha256(b"abc"), &[0; 32]);
        assert_eq!(hasher.finish(4), parent(&first, &padding(1)));
    }
}
