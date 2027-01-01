//! Authenticate the complete checksum file before choosing an installer.
//! The signed names bind the release to one application and version.

use super::{parse_hash, Version};

const KEY: &[u8] = include_bytes!("../../packaging/Bear-Update.der");
const FILES: [&str; 11] = [
    "windows-x64-setup.exe",
    "windows-x64.zip",
    "windows-arm64-setup.exe",
    "windows-arm64.zip",
    "linux-x64.deb",
    "linux-x64.rpm",
    "linux-x64.tar.gz",
    "linux-arm64.deb",
    "linux-arm64.rpm",
    "linux-arm64.tar.gz",
    "macos.dmg",
];

pub(super) fn checked<'a>(
    data: &'a [u8],
    signature: &[u8],
    version: Version,
) -> Option<&'a str> {
    authenticated(KEY, data, signature)?;
    let text = std::str::from_utf8(data).ok()?;
    complete(text, version).then_some(text)
}

fn complete(text: &str, version: Version) -> bool {
    let mut entries = text.split_terminator('\n');
    for suffix in FILES {
        let Some((hash, name)) =
            entries.next().and_then(|s| s.split_once("  "))
        else {
            return false;
        };
        if parse_hash(hash).is_none()
            || name != format!("bear-torrent-{version}-{suffix}")
        {
            return false;
        }
    }
    entries.next().is_none() && text.ends_with('\n')
}

fn authenticated(key: &[u8], data: &[u8], signature: &[u8]) -> Option<()> {
    use aws_lc_rs::signature::{UnparsedPublicKey, RSA_PKCS1_2048_8192_SHA256};

    UnparsedPublicKey::new(&RSA_PKCS1_2048_8192_SHA256, key)
        .verify(data, signature)
        .ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    const VERSION: Version = Version([1, 2, 3]);
    const TEST_KEY: &[u8] =
        include_bytes!("../../integration/fixtures/update-test.der");
    const SIG: &[u8] =
        include_bytes!("../../integration/fixtures/update-test.sig");

    fn example() -> String {
        let hash = "0".repeat(64);
        FILES
            .iter()
            .map(|name| format!("{hash}  bear-torrent-1.2.3-{name}\n"))
            .collect()
    }

    #[test]
    fn signature_covers_every_byte_and_requires_the_publisher() {
        let data = example();
        let bytes = data.as_bytes();
        assert_eq!(authenticated(TEST_KEY, bytes, SIG), Some(()));
        assert_eq!(checked(bytes, SIG, VERSION), None);
        assert_eq!(authenticated(TEST_KEY, bytes, &SIG[1..]), None);
        assert_eq!(authenticated(TEST_KEY, bytes, &[]), None);
        let mut changed = bytes.to_vec();
        changed[0] = b'1';
        assert_eq!(authenticated(TEST_KEY, &changed, SIG), None);
    }

    #[test]
    fn require_exact_application_version_and_package_set() {
        let text = example();
        assert!(complete(&text, VERSION));
        assert!(!complete(&text, Version([1, 2, 4])));
        for invalid in [
            text.replace("bear-torrent", "other"),
            text.replace("arm64", "x64"),
            text.replacen('0', "x", 1),
            text.trim_end().to_owned(),
            text.lines().skip(1).map(|s| format!("{s}\n")).collect(),
            format!("{text}{text}"),
        ] {
            assert!(!complete(&invalid, VERSION));
        }
    }
}
