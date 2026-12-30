//! Read local torrent files and normalize magnet links.

use anyhow::{bail, ensure, Result};
use librqbit::AddTorrent;
use std::{io::Read, path::PathBuf};
use url::Url;

const MAX_FILE: u64 = 16 * 1024 * 1024;

fn v1_hash(value: &str) -> Result<String> {
    // The engine only decodes uppercase base32. Hex is
    // case-insensitive.
    let hash = value[9..].to_ascii_uppercase();

    let hex = hash.len() == 40 && hash.bytes().all(|c| c.is_ascii_hexdigit());
    let base32 = hash.len() == 32
        && hash
            .bytes()
            .all(|c| c.is_ascii_alphabetic() || matches!(c, b'2'..=b'7'));
    ensure!(hex || base32, "Invalid or duplicate torrent hash");
    Ok(format!("urn:btih:{hash}"))
}

fn usable_tracker(value: &str) -> bool {
    // Skip trackers the engine cannot use, such as wss:// ones from
    // WebTorrent links. Other trackers and DHT can still find
    // peers.
    Url::parse(value).is_ok_and(|t| {
        matches!(t.scheme(), "http" | "https" | "udp") && t.host().is_some()
    })
}

fn has_prefix(value: &str, prefix: &str) -> bool {
    value
        .get(..prefix.len())
        .is_some_and(|s| s.eq_ignore_ascii_case(prefix))
}

fn torrent_hash(url: &Url) -> Result<String> {
    let mut v1 = None;
    let mut v2 = None;
    for (key, value) in url.query_pairs() {
        match key.as_ref() {
            "xt" if has_prefix(&value, "urn:btih:") => {
                ensure!(v1.is_none(), "Invalid or duplicate torrent hash");
                v1 = Some(v1_hash(&value)?);
            }
            // 1220 stands for a SHA-256 hash.
            "xt" if has_prefix(&value, "urn:btmh:1220") => {
                let hash = value[13..].to_ascii_lowercase();
                let valid = v2.is_none()
                    && hash.len() == 64
                    && hash.bytes().all(|c| c.is_ascii_hexdigit());
                v2 = Some(valid.then(|| format!("urn:btmh:1220{hash}")));
            }
            _ => {}
        }
    }
    // A torrent with both hashes is used as v1, so its v2 hash does not matter.
    let hash = match (v1, v2) {
        (Some(hash), _) | (None, Some(Some(hash))) => hash,
        (None, Some(None)) => bail!("Invalid or duplicate torrent hash"),
        (None, None) => bail!("The link has no BitTorrent hash"),
    };
    Ok(hash)
}

pub fn magnet(input: &str) -> Result<String> {
    ensure!(
        input.len() <= 32768 && !input.chars().any(char::is_control),
        "Invalid link length or control character"
    );
    let url = Url::parse(input)?;
    ensure!(
        url.scheme() == "magnet"
            && url.host().is_none()
            && url.path().is_empty(),
        "Expected magnet:?xt=urn:btih:..."
    );
    let hash = torrent_hash(&url)?;
    let mut clean = Url::parse("magnet:?")?;
    clean.query_pairs_mut().append_pair("xt", &hash);
    for (key, tracker) in url.query_pairs() {
        if key == "tr" && usable_tracker(&tracker) {
            clean.query_pairs_mut().append_pair("tr", &tracker);
        }
    }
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
    // Opening a network path can send the user's Windows login to a stranger.
    // Windows accepts either slash, and \??\ as a longer spelling.
    let slashes = name.replace('\\', "/");
    ensure!(
        !slashes.starts_with("//")
            && !slashes.starts_with("/??/")
            && !name.contains("://"),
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
    const LINK: &str =
        "magnet:?xt=urn:btih:0123456789abcdef0123456789abcdef01234567";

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
    fn skips_unusable_trackers() {
        let link = magnet(&format!(
            "{LINK}&tr=wss%3A%2F%2Fweb.example&tr=&tr=host%3A80\
             &tr=file:///tmp/bad&tr=udp%3A%2F%2Fgood.example%3A80"
        ))
        .unwrap();
        assert_eq!(link.matches("tr=").count(), 1);
        assert!(link.contains("good.example"));
    }

    #[test]
    fn accepts_hash_spellings_the_engine_understands() {
        for hash in [
            "urn:btih:aerukz4jvpg66ajdivtytk6n54asgrlh",
            "URN:BTIH:AERUKZ4JVPG66AJDIVTYTK6N54ASGRLH",
            "URN:BTIH:0123456789ABCDEF0123456789abcdef01234567",
        ] {
            let link = magnet(&format!("magnet:?xt={hash}")).unwrap();
            let parsed = librqbit::Magnet::parse(&link).unwrap();
            assert_eq!(
                parsed.as_id20().unwrap().as_string(),
                "0123456789abcdef0123456789abcdef01234567"
            );
        }
    }

    #[test]
    fn a_v2_hash_is_used_when_there_is_no_v1_hash() {
        let hash = "0123456789abcdef".repeat(4);
        let v2 = format!("xt=urn:btmh:1220{hash}");
        for link in [
            format!("magnet:?{v2}&dn=x"),
            format!(
                "magnet:?{}",
                v2.to_ascii_uppercase().replace("XT=", "xt=")
            ),
        ] {
            let clean = magnet(&link).unwrap();
            assert_eq!(magnet(&clean).unwrap(), clean);
            let parsed = librqbit::Magnet::parse(&clean).unwrap();
            assert_eq!(parsed.as_id32().unwrap().as_string(), hash);
            assert!(parsed.as_id20().is_none());
        }
    }

    #[test]
    fn hybrid_links_use_v1_even_with_damaged_v2() {
        let hash = "0123456789abcdef".repeat(4);
        let v2 = format!("xt=urn:btmh:1220{hash}");
        // In either order, and even if the v2 hash is damaged.
        for both in [
            format!("{LINK}&{v2}"),
            format!("magnet:?{v2}&{}", &LINK[8..]),
            format!("{LINK}&xt=urn:btmh:1220abc"),
        ] {
            assert_eq!(magnet(&both).unwrap(), magnet(LINK).unwrap());
        }
    }

    #[test]
    fn invalid_v2_links_are_rejected() {
        let hash = "0123456789abcdef".repeat(4);
        let v2 = format!("xt=urn:btmh:1220{hash}");
        for bad in [
            format!("magnet:?{v2}0"),
            format!("magnet:?{}", &v2[..v2.len() - 1]),
            format!("magnet:?{}", v2.replace("01", "0g")),
            format!("magnet:?{v2}&{v2}"),
            format!("magnet:?xt=urn:btmh:1114{hash}"),
            format!("magnet:?xt=urn:btmh:1220{}", "a".repeat(56)),
        ] {
            assert!(magnet(&bad).is_err(), "{bad}");
        }
    }

    const BITS: &[&str] = &[
        "%",
        "%00",
        "%0a",
        "\0",
        "\n",
        "é",
        "\u{202e}",
        "&",
        "=",
        "#",
        "?",
        "//",
        "@",
        ":",
        "xt=",
        "urn:btih:",
        "&tr=http://[::1]:99999/",
        "&tr=javascript:x",
        "magnet:",
        " ",
    ];
    fn verify_clean(link: &str, text: &str) {
        assert_eq!(magnet(link).unwrap(), link);
        assert!(librqbit::Magnet::parse(link).unwrap().as_id20().is_some());
        for (key, value) in Url::parse(link).unwrap().query_pairs() {
            match &*key {
                "xt" => {}
                "tr" => {
                    assert!(Url::parse(&value).unwrap().host().is_some())
                }
                other => panic!("{other} was kept from {text:?}"),
            }
        }
    }

    /// Damage good links in many ways. None may crash the parser, and whatever
    /// it accepts must be a clean link that the engine reads the same way.
    #[test]
    fn mangled_links_are_refused_or_cleaned() {
        let base = format!(
            "{LINK}&dn=a%20b&tr=udp%3A%2F%2Fexample.org%3A80&xs=http://x&so=1"
        );
        let mut seed = 1u64;
        let mut next = |n: usize| {
            seed = seed
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            (seed >> 33) as usize % n
        };
        let mut accepted = 0;
        for _ in 0..20_000 {
            let mut chars: Vec<char> = base.chars().collect();
            for _ in 0..=next(3) {
                let at = next(chars.len());
                let end = (at + next(12)).min(chars.len());
                let bit = BITS[next(BITS.len())];
                chars.splice(at..end, bit.chars());
            }
            let text: String = chars.into_iter().collect();
            let _ = parse(&text);
            let Ok(link) = magnet(&text) else { continue };
            accepted += 1;
            verify_clean(&link, &text);
        }
        assert!(accepted > 1000);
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
        for bad in [
            "file://server/foo.torrent",
            "file:/%2Fserver/foo.torrent",
            "file:///%5C%5Cserver/foo.torrent",
            r"\\server\share\foo.torrent",
            r"\/server\share\foo.torrent",
            r"/\server/share/foo.torrent",
            r"\\?\UNC\server\share\foo.torrent",
            r"\??\UNC\server\share\foo.torrent",
            "https://example.org/foo.torrent",
        ] {
            assert!(local_path(bad).is_err(), "{bad}");
        }
        assert!(local_path("test.torrent.exe").is_err());
        assert!(local_path("A B.TORRENT").is_ok());
    }
}
