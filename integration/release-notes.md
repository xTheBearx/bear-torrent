Bear Torrent is a small desktop BitTorrent client for Windows, Linux and macOS. See the README for what it does and how it protects you from harmful links and torrents.

## New in 0.3.0

- One window with a list of all your transfers. Several can run at once, and they go on after a restart.
- **Downloads need a VPN by default.** Without one nothing connects, and the window says so. To download without a VPN, choose **Any network** in Settings.
- BitTorrent v2 torrents and links work.
- Choose which files to download, limit the speed, and get a notification when a download ends.
- A new window with menus, keys for every command, and a table of downloads that you can sort and filter.
- A button under **Settings → Default torrent app…** makes Bear Torrent open your magnet links and `.torrent` files.
- Versions for Macs and for ARM computers with Windows or Linux.
- Bear Torrent is now free software under the GNU GPL, version 3.

## Download

| System | File |
|---|---|
| Windows 10 and 11 | `windows-x64-setup.exe` (or the zip, to run without installing) |
| Ubuntu 22.04+, Debian 12+, Mint 21+ | `linux-x64.deb`, then `sudo apt install ./bear-torrent-*.deb` |
| Fedora | `linux-x64.rpm`, then `sudo dnf install ./bear-torrent-*.rpm` |
| Other Linux with glibc 2.35+ | `linux-x64.tar.gz`, then `bash integration/install.sh bear-torrent` in the extracted folder |
| macOS 11+ | `macos.dmg`, then drag Bear Torrent to Applications |

On a computer with an ARM processor, take the `arm64` file for Windows or Linux.

Windows and macOS may warn you the first time. The README explains how to open the app. `SHA256SUMS` lists the checksums of all downloads.
