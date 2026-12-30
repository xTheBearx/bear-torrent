//! Lets a torrent be downloaded in part. The engine checks whole pieces, and a
//! piece can cover the end of one file and the start of the next. On its own
//! the engine creates every file, including those that were not chosen, to hold
//! such scraps. Here they go to one temporary file that the system removes, so
//! files that were not chosen are never created, opened or changed.

use anyhow::{Context, Result};
use librqbit::{
    storage::{
        filesystem::{FilesystemStorageFactory, OurFileExt},
        BoxStorageFactory, StorageFactory, StorageFactoryExt, TorrentStorage,
    },
    FileInfos, ManagedTorrentShared, TorrentMetadata,
};
use std::{
    collections::{HashMap, HashSet},
    fs::File,
    path::{Path, PathBuf},
    sync::Arc,
};

#[derive(Clone)]
pub struct Partial {
    /// The numbers of the chosen files in the torrent.
    pub chosen: Arc<HashSet<usize>>,
    pub folder: PathBuf,
}

/// Where the scraps of one file are kept: its first `head` bytes, then
/// everything from `tail`.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Scraps {
    head: u64,
    tail: u64,
    len: u64,
    at: u64,
}

impl Scraps {
    /// The place in the temporary file for a range of the real one.
    fn place(&self, offset: u64, len: usize) -> Result<u64> {
        let end = offset + len as u64;
        if end <= self.head {
            Ok(self.at + offset)
        } else if offset >= self.tail && end <= self.len {
            Ok(self.at + self.head + (offset - self.tail))
        } else {
            anyhow::bail!("this part was not chosen")
        }
    }
}

fn boundary_pieces(files: &FileInfos, chosen: &HashSet<usize>) -> HashSet<u32> {
    let mut pieces = HashSet::new();
    let real = |i: &usize| !files[*i].attrs.padding && files[*i].len > 0;
    for i in chosen.iter().filter(|i| real(i)) {
        // Only the ends can be shared with another file.
        pieces.insert(files[*i].piece_range.start);
        pieces.insert(files[*i].piece_range.end - 1);
    }
    pieces
}

/// Find the scraps that chosen pieces leave in other files, and their total
/// size.
fn scraps(
    files: &FileInfos,
    chosen: &HashSet<usize>,
    piece_len: u64,
) -> (HashMap<usize, Scraps>, u64) {
    let pieces = boundary_pieces(files, chosen);
    let mut found = HashMap::new();
    let mut at = 0;
    let real = |i: &usize| !files[*i].attrs.padding && files[*i].len > 0;
    for i in (0..files.len()).filter(|i| real(i) && !chosen.contains(i)) {
        let f = &files[i];
        let (first, last) = (f.piece_range.start, f.piece_range.end - 1);
        let mut s = Scraps {
            head: 0,
            tail: f.len,
            len: f.len,
            at,
        };
        if pieces.contains(&first) {
            let end = (u64::from(first) + 1) * piece_len;
            s.head = (end - f.offset_in_torrent).min(f.len);
        }
        if last != first && pieces.contains(&last) {
            s.tail = u64::from(last) * piece_len - f.offset_in_torrent;
        }
        at += s.head + (s.len - s.tail);
        found.insert(i, s);
    }
    (found, at)
}

impl StorageFactory for Partial {
    type Storage = PartialStorage;

    fn create(
        &self,
        shared: &ManagedTorrentShared,
        metadata: &TorrentMetadata,
    ) -> Result<PartialStorage> {
        let files =
            FilesystemStorageFactory::default().create(shared, metadata)?;
        Ok(PartialStorage {
            options: self.clone(),
            files: Box::new(files),
            scraps: Default::default(),
            spare: None,
        })
    }

    fn clone_box(&self) -> BoxStorageFactory {
        self.clone().boxed()
    }
}

pub struct PartialStorage {
    options: Partial,
    files: Box<dyn TorrentStorage>,
    scraps: Arc<HashMap<usize, Scraps>>,
    spare: Option<Arc<File>>,
}

impl PartialStorage {
    fn spare(
        &self,
        file: usize,
        offset: u64,
        len: usize,
    ) -> Result<(&File, u64)> {
        let at = self
            .scraps
            .get(&file)
            .context("no such file")?
            .place(offset, len)?;
        Ok((self.spare.as_ref().context("no temporary file")?, at))
    }

    fn chosen_files(&self, metadata: &TorrentMetadata) -> TorrentMetadata {
        // The engine's own storage leaves padding files alone, so call the
        // others that.
        let mut file_infos = metadata.file_infos.clone();
        for (i, file) in file_infos.iter_mut().enumerate() {
            file.attrs.padding |= !self.options.chosen.contains(&i);
        }
        TorrentMetadata {
            info: metadata.info.clone(),
            torrent_bytes: metadata.torrent_bytes.clone(),
            info_bytes: metadata.info_bytes.clone(),
            file_infos,
        }
    }
}

impl TorrentStorage for PartialStorage {
    fn init(
        &mut self,
        shared: &ManagedTorrentShared,
        metadata: &TorrentMetadata,
    ) -> Result<()> {
        let chosen = self.chosen_files(metadata);
        self.files.init(shared, &chosen)?;
        let piece_len = metadata.info.lengths().default_piece_length();
        let (found, size) = scraps(
            &metadata.file_infos,
            &self.options.chosen,
            u64::from(piece_len),
        );
        if size > 0 {
            let spare = tempfile::tempfile_in(&self.options.folder)
                .context("error creating a temporary file")?;
            spare.set_len(size)?;
            self.spare = Some(Arc::new(spare));
        }
        self.scraps = Arc::new(found);
        Ok(())
    }

    fn pread_exact(
        &self,
        file: usize,
        offset: u64,
        buf: &mut [u8],
    ) -> Result<()> {
        if self.options.chosen.contains(&file) {
            return self.files.pread_exact(file, offset, buf);
        }
        let (spare, at) = self.spare(file, offset, buf.len())?;
        spare.pread_exact(at, buf)
    }

    fn pwrite_all(&self, file: usize, offset: u64, buf: &[u8]) -> Result<()> {
        if self.options.chosen.contains(&file) {
            return self.files.pwrite_all(file, offset, buf);
        }
        // The engine writes nothing to a file that ends where a block starts.
        if buf.is_empty() {
            return Ok(());
        }
        let (spare, at) = self.spare(file, offset, buf.len())?;
        spare.pwrite_all(at, buf)
    }

    fn remove_file(&self, file: usize, name: &Path) -> Result<()> {
        if self.options.chosen.contains(&file) {
            return self.files.remove_file(file, name);
        }
        Ok(())
    }

    fn remove_directory_if_empty(&self, path: &Path) -> Result<()> {
        self.files.remove_directory_if_empty(path)
    }

    fn ensure_file_length(&self, file: usize, len: u64) -> Result<()> {
        if self.options.chosen.contains(&file) {
            return self.files.ensure_file_length(file, len);
        }
        Ok(())
    }

    fn take(&self) -> Result<Box<dyn TorrentStorage>> {
        Ok(Box::new(Self {
            options: self.options.clone(),
            files: self.files.take()?,
            scraps: self.scraps.clone(),
            spare: self.spare.clone(),
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use librqbit::file_info::FileInfo;

    fn files(lens: &[u64], piece: u64) -> FileInfos {
        let mut at = 0;
        lens.iter()
            .map(|len| {
                let start = at;
                at += len;
                FileInfo {
                    relative_filename: "x".into(),
                    offset_in_torrent: start,
                    piece_range: (start / piece) as u32
                        ..at.div_ceil(piece) as u32,
                    attrs: Default::default(),
                    len: *len,
                }
            })
            .collect()
    }

    #[test]
    fn scraps_cover_only_shared_pieces() {
        // Pieces of 10: file 1 covers 5..45 and shares a piece at each end.
        let all = files(&[5, 40, 8, 100], 10);
        let (found, size) = scraps(&all, &HashSet::from([0, 2]), 10);
        let one = found[&1];
        assert_eq!((one.head, one.tail), (5, 35));
        assert_eq!(one.place(0, 5).unwrap(), one.at);
        assert_eq!(one.place(35, 5).unwrap(), one.at + 5);
        assert!(one.place(4, 2).is_err());
        assert!(one.place(20, 1).is_err());
        assert!(one.place(39, 2).is_err());
        // File 3 starts at 53, inside the last piece of file 2.
        let three = found[&3];
        assert_eq!((three.head, three.tail, three.at), (7, 100, one.at + 10));
        assert_eq!(size, 17);
    }

    #[test]
    fn small_files_inside_one_piece_are_kept_whole() {
        let all = files(&[3, 0, 3, 3], 10);
        let (found, size) = scraps(&all, &HashSet::from([2]), 10);
        assert_eq!((found[&0].head, found[&3].head, size), (3, 3, 6));
        assert!(!found.contains_key(&1));
        assert_eq!(scraps(&all, &HashSet::from([1]), 10).1, 0);
    }
}
