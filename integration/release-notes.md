Bear Torrent @VERSION@ uses less CPU when you move the pointer over Downloads
or leave transfers paused. From 0.6.1, choose **Help → Check for updates…**
or install over your current copy.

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

[Installation and browser setup](https://github.com/xTheBearx/bear-torrent/blob/v@VERSION@/README.md#installation-and-updates) · [SHA-256 checksums][checksums] · [Signature][signature]

## What changed since 0.6.1

- **Downloads** skips redraws when the pointer moves over unchanged
  content. Long lists in the default order read just the visible rows.
- **Scrolling** responds to each mouse wheel notch in one step.
  Tooltips still appear when you rest the pointer on a row.
- **Paused transfers** stop checking progress once the pause takes effect.
  A pending disk error still appears if it arrives after the pause.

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
[signature]: @DOWNLOAD@/SHA256SUMS.sig
