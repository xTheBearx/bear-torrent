pub mod compact_ip;
pub mod constants;
pub mod directories;
mod error;
pub mod hash_id;
pub mod lengths;
pub mod magnet;
pub mod peer_id;
pub mod spawn_utils;
pub mod speed_estimator;
pub mod torrent_metainfo;
#[cfg(any(feature = "sha1-ring", feature = "sha1-crypto-hash"))]
pub mod v2; // Bear Torrent patch
#[cfg(not(any(feature = "sha1-ring", feature = "sha1-crypto-hash")))]
pub mod v2 {
    //! Bear Torrent patch: v2 torrents cannot be read without a hash library.
    #[derive(Debug, PartialEq, Eq)]
    pub enum V2Info {}
    impl V2Info {
        pub(crate) fn short_pieces(&self) -> Vec<(u32, u32)> {
            match *self {}
        }
        pub(crate) fn is_complete(&self) -> bool {
            match *self {}
        }
    }
}
pub use hash_id::{Id20, Id32};

pub use error::Error;
pub type Result<T> = std::result::Result<T, Error>;
