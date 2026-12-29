use anyhow::{bail, ensure, Result};
use librqbit::AddTorrent;
use std::{io::Read, path::PathBuf};
use url::Url;

const MAX_FILE: u64 = 16 * 1024 * 1024;

pub fn magnet(input: &str) -> Result<String> {
    ensure!(
        input.len() <= 32768 && !input.chars().any(char::is_control),
        "Invalid link length or control character"
    );
    let url = Url::parse(input)?;
    ensure!(
        url.scheme() == "magnet" && url.host().is_none() && url.path().is_empty(),
        "Expected magnet:?xt=urn:btih:..."
    );
    let mut clean = Url::parse("magnet:?")?;
    let mut found = false;
    for (key, value) in url.query_pairs() {
        match key.as_ref() {
            "xt" if value.starts_with("urn:btih:") => {
                let hash = &value[9..];
                ensure!(
                    !found
                        && ((hash.len() == 40 && hash.bytes().all(|c| c.is_ascii_hexdigit()))
                            || (hash.len() == 32
                                && hash
                                    .bytes()
                                    .all(|c| c.is_ascii_alphabetic() || matches!(c, b'2'..=b'7')))),
                    "Invalid or duplicate torrent hash"
                );
                clean.query_pairs_mut().append_pair("xt", &value);
                found = true;
            }
            "tr" => {
                let tracker = Url::parse(&value)?;
                ensure!(
                    matches!(tracker.scheme(), "http" | "https" | "udp")
                        && tracker.host().is_some(),
                    "Unsupported tracker"
                );
                clean.query_pairs_mut().append_pair("tr", &value);
            }
            _ => {}
        }
    }
    ensure!(found, "A BitTorrent v1 hash is required");
    Ok(clean.to_string())
}

pub fn local_path(input: &str) -> Result<PathBuf> {
    let path = if input.starts_with("file:") {
        let url = Url::parse(input)?;
        ensure!(url.host().is_none(), "Select a local file");
        url.to_file_path()
            .map_err(|_| anyhow::anyhow!("Invalid file URL"))?
    } else {
        PathBuf::from(input)
    };
    let name = path.to_string_lossy();
    ensure!(
        !name.starts_with(r"\\") && !name.starts_with("//") && !name.contains("://"),
        "Network paths are disabled"
    );
    ensure!(
        path.extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("torrent")),
        "Choose a .torrent file or paste a magnet link"
    );
    Ok(path)
}

pub fn parse(input: &str) -> Result<AddTorrent<'static>> {
    if input
        .get(..7)
        .is_some_and(|s| s.eq_ignore_ascii_case("magnet:"))
    {
        return Ok(AddTorrent::from_url(magnet(input)?));
    }
    let file = std::fs::File::open(local_path(input)?)?;
    ensure!(file.metadata()?.is_file(), "Expected a regular file");
    let mut bytes = Vec::new();
    file.take(MAX_FILE + 1).read_to_end(&mut bytes)?;
    if bytes.is_empty() || bytes.len() as u64 > MAX_FILE {
        bail!("Torrent metadata must be between 1 byte and 16 MiB");
    }
    Ok(AddTorrent::from_bytes(bytes))
}

#[cfg(test)]
mod tests {
    use super::*;
    const LINK: &str = "magnet:?xt=urn:btih:0123456789abcdef0123456789abcdef01234567";

    #[test]
    fn keeps_trackers_but_drops_external_sources() {
        let link = magnet(&format!(
            "{LINK}&tr=udp%3A%2F%2Fexample.org%3A80&xs=file:///tmp/bad"
        ))
        .unwrap();
        assert!(link.contains("example.org"));
        assert!(!link.contains("file"));
        assert_eq!(magnet(&link).unwrap(), link);
    }

    #[test]
    fn rejects_bad_input() {
        for bad in [
            "https://example.org",
            "magnet:?xt=urn:btih:abc",
            "magnet:?dn=name",
        ] {
            assert!(magnet(bad).is_err());
        }
        assert!(magnet(&format!("{LINK}&tr=file:///tmp/bad")).is_err());
        assert!(local_path("file://server/foo.torrent").is_err());
        assert!(local_path("test.torrent.exe").is_err());
        assert!(local_path("A B.TORRENT").is_ok());
    }
}
