Bear Torrent @VERSION@ keeps the window responsive during slow work, tells you when something could not be saved or restored, and keeps a small local log for finding problems.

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

## What changed since 0.3.0

- **Smoother window.** Opening the download list, choosing files and looking for network adapters no longer hold up the window.
- **Safer closing.** Bear Torrent waits until the download list is saved. If saving fails, you can try again, return to the app or close without saving.
- **Clearer problems.** Downloads that cannot be restored are named instead of silently missing, and error messages say more plainly what went wrong.
- **A local log.** The Help menu can open a folder with a small diagnostics log. It holds only the kind of each error, never links, file names or addresses, and is not sent anywhere.
- **Clearer instructions.** The README explains everyday use and how the app protects you from harmful torrents.

Your settings and downloads from 0.3.0 are kept.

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
