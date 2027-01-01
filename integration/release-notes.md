From 0.5.0, choose **Help → Check for updates…** to get this version.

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

[Installation and browser setup](https://github.com/xTheBearx/bear-torrent/blob/v@VERSION@/README.md#installation-and-updates) · [SHA-256 checksums][checksums]

## What changed since 0.5.0

- **Missing files.** If a saved download's files are gone, Bear Torrent says so instead of quietly downloading them again. **Try again** downloads them anew. A download folder that is away, such as an unplugged drive, is remembered.
- **Pause** also works while a download checks its files or waits for the VPN.
- **Safety.** Older Office files, such as `.doc` and `.xls`, are listed first with the other files that can run code.
- **Keyboard and menus.** Column titles and widths work from the keyboard, `Esc` empties a filter or search, and the menus hold more commands. Commands that cannot be used say why.
- **Easier to read.** Long names keep their ending, error messages can be copied, and the bar above the list wraps in a narrow window.
- **Network.** Proxy settings of the computer are no longer used for trackers.

**To update from an earlier version,** close Bear Torrent and install this one over it. Your settings, list and downloads are kept.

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
