Bear Torrent @VERSION@ brings multiple downloads into one window, adds BitTorrent v2 support, and includes the 16 fixes from the desktop and transfer review.

**Downloads wait for a VPN by default.** If you want to use a different connection, open **Settings → Connect through** and select **Any network, even without a VPN**.

## Choose your download

| System | Intel or AMD 64-bit | ARM64 |
|---|---|---|
| Windows 10 or 11 | [Setup (x64)][win-x64] | [Setup (ARM64)][win-arm64] |
| Ubuntu 22.04+, Debian 12+, Mint 21+ | [DEB (x64)][deb-x64] | [DEB (ARM64)][deb-arm64] |
| Fedora | [RPM (x64)][rpm-x64] | [RPM (ARM64)][rpm-arm64] |
| Other Linux with glibc 2.35+ | [Archive (x64)][linux-x64] | [Archive (ARM64)][linux-arm64] |
| macOS 11+ | [Universal DMG][mac] | [Universal DMG][mac] |
| Windows portable | [ZIP (x64)][zip-x64] | [ZIP (ARM64)][zip-arm64] |

On macOS, open the disk image and drag Bear Torrent to Applications. On Linux, open the DEB or RPM in your package manager. For a Linux archive, extract it and run `bash integration/install.sh bear-torrent` inside the extracted directory.

[Installation and browser setup](https://github.com/xTheBearx/bear-torrent/blob/v@VERSION@/README.md#install) · [SHA-256 checksums][checksums]

## What changed

- Sort and filter downloads, choose individual files, limit transfer speeds and receive desktop notifications. Set Bear Torrent as your default for magnet links and torrent files from Settings.
- Bulk commands act on visible selections. Pausing a group skips files still being checked. A slow magnet lookup keeps the copy you already started.
- Resume requests survive network interruptions. Retries use saved torrent details, and conflicts in excluded files no longer block the selected files.
- The download list saves in the background and retries failed changes. Large lists take less work to refresh.
- Hybrid torrent totals exclude padding. The percentage stays below 100% until the last byte, and quick failures still trigger notifications.
- Browser links opened together reach the running window. Default-app settings refresh on return. This release also fixes macOS startup and Windows ZIP installation.

Bear Torrent is distributed under the GNU GPL, version 3.

[win-x64]: @DOWNLOAD@/bear-torrent-@VERSION@-windows-x64-setup.exe
[win-arm64]: @DOWNLOAD@/bear-torrent-@VERSION@-windows-arm64-setup.exe
[deb-x64]: @DOWNLOAD@/bear-torrent-@VERSION@-linux-x64.deb
[deb-arm64]: @DOWNLOAD@/bear-torrent-@VERSION@-linux-arm64.deb
[rpm-x64]: @DOWNLOAD@/bear-torrent-@VERSION@-linux-x64.rpm
[rpm-arm64]: @DOWNLOAD@/bear-torrent-@VERSION@-linux-arm64.rpm
[linux-x64]: @DOWNLOAD@/bear-torrent-@VERSION@-linux-x64.tar.gz
[linux-arm64]: @DOWNLOAD@/bear-torrent-@VERSION@-linux-arm64.tar.gz
[mac]: @DOWNLOAD@/bear-torrent-@VERSION@-macos.dmg
[zip-x64]: @DOWNLOAD@/bear-torrent-@VERSION@-windows-x64.zip
[zip-arm64]: @DOWNLOAD@/bear-torrent-@VERSION@-windows-arm64.zip
[checksums]: @DOWNLOAD@/SHA256SUMS
