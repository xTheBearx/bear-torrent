//! Look for a newer release and install it, only when the user asks. The
//! connection stays on the network chosen for transfers.

mod fetch;
mod install;
mod publisher;

pub use install::{start_successor, succeed, Step, Successor};

use crate::network::Network;
use anyhow::{Context, Result};
use fetch::{Web, UNSAVED};
use install::Kind;
use std::{
    fmt,
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicU64, AtomicU8, Ordering::Relaxed},
        Arc,
    },
};
use tokio::sync::{oneshot, watch};

/// Where a person can get every release.
pub const PAGE: &str =
    "https://github.com/xTheBearx/bear-torrent/releases/latest";
const FILES: &str =
    "https://github.com/xTheBearx/bear-torrent/releases/download";

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub struct Version([u32; 3]);

impl Version {
    pub fn current() -> Self {
        Self::parse(env!("CARGO_PKG_VERSION")).expect("a valid version")
    }

    /// Exactly three plain numbers, because they become part of file names.
    fn parse(text: &str) -> Option<Self> {
        let mut parts = text.split('.');
        let mut number = || {
            let part = parts.next()?;
            let plain = part.bytes().all(|b| b.is_ascii_digit());
            let short = part == "0" || !part.starts_with('0');
            (plain && short).then(|| part.parse().ok()).flatten()
        };
        let version = [number()?, number()?, number()?];
        parts.next().is_none().then_some(Self(version))
    }
}

impl fmt::Display for Version {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let [major, minor, patch] = self.0;
        write!(f, "{major}.{minor}.{patch}")
    }
}

/// The file that updates this copy of the program.
#[derive(Clone, PartialEq, Debug)]
pub struct Package {
    kind: Kind,
    name: String,
    hash: [u8; 32],
}

#[derive(Clone, PartialEq, Debug)]
pub struct Release {
    pub version: Version,
    /// None if this copy was not installed in a way that we can update.
    pub package: Option<Package>,
}

/// How far the job is, for the window.
#[derive(Default)]
pub struct Progress {
    pub done: AtomicU64,
    /// 0 until it is known.
    pub total: AtomicU64,
    phase: AtomicU8,
}

impl Progress {
    const DOWNLOADING: u8 = 0;
    const CANCELLED: u8 = 1;
    const INSTALLING: u8 = 2;

    pub fn installing(&self) -> bool {
        self.phase.load(Relaxed) == Self::INSTALLING
    }

    /// Exactly one of Cancel and the installer can claim the completed file.
    /// The phase is the entire decision, independent of byte counters.
    pub fn cancel(&self) -> bool {
        self.phase
            .compare_exchange(
                Self::DOWNLOADING,
                Self::CANCELLED,
                Relaxed,
                Relaxed,
            )
            .is_ok()
    }

    pub(crate) fn begin_install(&self) -> Result<()> {
        self.phase
            .compare_exchange(
                Self::DOWNLOADING,
                Self::INSTALLING,
                Relaxed,
                Relaxed,
            )
            .map(|_| ())
            .map_err(|_| anyhow::anyhow!("Cancelled."))
    }
}

fn parse_hash(hex: &str) -> Option<[u8; 32]> {
    if hex.len() != 64 || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let mut hash = [0; 32];
    for (i, byte) in hash.iter_mut().enumerate() {
        *byte = u8::from_str_radix(&hex[2 * i..2 * i + 2], 16).ok()?;
    }
    Some(hash)
}

/// Find the file in a list as sha256sum writes it.
fn package(sums: &str, version: Version, kind: Kind) -> Result<Package> {
    let name = kind.file_name(version);
    let mut lines = sums.lines().filter_map(|line| line.split_once("  "));
    let hash = lines
        .find(|(_, file)| *file == name)
        .and_then(|(hash, _)| parse_hash(hash))
        .context("The latest release has no file for this system.")?;
    Ok(Package { kind, name, hash })
}

/// The page of the latest release has its version at the end.
fn version_of(page: &str) -> Result<Version> {
    page.rsplit_once("/releases/tag/v")
        .and_then(|(_, version)| Version::parse(version))
        .context("The latest release has no clear version.")
}

/// None if there is nothing newer.
pub async fn check(
    network: watch::Receiver<Network>,
) -> Result<Option<Release>> {
    // Not the API of GitHub. It answers each address only a few times an
    // hour, and everyone behind a VPN shares one.
    let mut web = Web::new(network)?;
    let version = version_of(&web.destination(PAGE).await?)?;
    if version <= Version::current() {
        return Ok(None);
    }
    // This may ask the system's package manager.
    let kind = tokio::task::spawn_blocking(Kind::find).await?;
    let package = match kind {
        None => None,
        Some(kind) => {
            let url = format!("{FILES}/v{version}/SHA256SUMS");
            let sums = web.read(&url).await?;
            let sig = web.read(&format!("{url}.sig")).await?;
            let verified = publisher::checked(&sums, &sig, version).context(
                "Could not verify the update publisher or file list.",
            )?;
            Some(package(verified, version, kind)?)
        }
    };
    Ok(Some(Release { version, package }))
}

/// Remove an earlier update. It can still be in use, so failing is fine.
pub fn clean_up(folder: &Path) {
    let _ = std::fs::remove_dir_all(folder);
}

/// Everything after the user agreed.
pub struct Job {
    pub network: watch::Receiver<Network>,
    pub release: Release,
    /// Only for this.
    pub folder: PathBuf,
    pub progress: Arc<Progress>,
}

impl Job {
    async fn download(&self, package: &Package) -> Result<PathBuf> {
        clean_up(&self.folder);
        std::fs::create_dir_all(&self.folder).context(UNSAVED)?;
        let file = self.folder.join(&package.name);
        let url = format!("{FILES}/v{}/{}", self.release.version, package.name);
        let mut web = Web::new(self.network.clone())?;
        web.save(&url, &package.hash, &file, &self.progress).await?;
        Ok(file)
    }

    /// `cancel` ends it when its sender goes, but not once installing has
    /// begun.
    pub async fn run(self, cancel: oneshot::Receiver<()>) -> Result<Step> {
        let package = self.release.package.as_ref();
        let package = package.context("nothing to install")?.clone();
        let file = tokio::select! {
            biased;
            _ = cancel => anyhow::bail!("Cancelled."),
            file = self.download(&package) => file?,
        };
        self.progress.begin_install()?;
        let version = self.release.version;
        let install = move || package.kind.install(version, &file);
        tokio::task::spawn_blocking(install).await?
    }
}

/// A step for tests of the window. It is never started.
#[cfg(test)]
pub fn test_step() -> Step {
    let setup = Path::new("folder/setup");
    Kind::Setup.install(Version::current(), setup).unwrap()
}

#[cfg(test)]
pub fn test_release() -> Release {
    let version = Version::current();
    let sums = format!("{}  {}", "00".repeat(32), Kind::Deb.file_name(version));
    let package = package(&sums, version, Kind::Deb).ok();
    Release { version, package }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_plain_versions_are_understood() {
        let v = |s| Version::parse(s);
        assert!(v("0.10.0") > v("0.9.9"));
        assert!(v("1.0.0") > v("0.99.99"));
        assert_eq!(v("0.4.1").unwrap().to_string(), "0.4.1");
        for bad in [
            "",
            "1",
            "1.2",
            "1.2.3.4",
            "1.2.x",
            "01.2.3",
            "1.2.+3",
            "1..3",
            "1.2.3-rc1",
            "1.2.3/..",
            "99999999999.0.0",
        ] {
            assert_eq!(v(bad), None, "{bad}");
        }
        assert!(Version::current() >= Version([0, 4, 1]));
    }

    #[test]
    fn the_version_comes_from_the_page_of_the_release() {
        let page = |end| format!("https://github.com/a/b/releases{end}");
        let found = version_of(&page("/tag/v0.5.0")).unwrap();
        assert_eq!(found, Version([0, 5, 0]));
        for bad in ["", "/latest", "/tag/0.5.0", "/tag/v0.5.0/x", "/tag/vx"] {
            assert!(version_of(&page(bad)).is_err(), "{bad}");
        }
    }

    #[test]
    fn a_file_needs_its_own_checksum() {
        let version = Version([0, 5, 0]);
        let name = Kind::Deb.file_name(version);
        let find = |sums: &str| package(sums, version, Kind::Deb);
        let hash = "0a".repeat(32);
        let other = format!("{}  other.deb\n", "0b".repeat(32));
        let found = find(&format!("{other}{hash}  {name}\n")).unwrap();
        assert_eq!((found.hash, found.name), ([10; 32], name.clone()));
        for bad in [
            String::new(),
            other,
            format!("0a  {name}"),
            format!("{}  {name}", "zz".repeat(32)),
            format!("{hash}  {name}.old"),
        ] {
            assert!(find(&bad).is_err(), "{bad}");
        }
    }

    #[tokio::test]
    async fn nothing_connects_without_the_chosen_network() {
        for name in [None, Some("Tunnel".into())] {
            let (_keep, network) = watch::channel(Network::Missing(name));
            let error = check(network).await.unwrap_err().to_string();
            assert!(error.contains("not connected"), "{error}");
        }
    }
}
