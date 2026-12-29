Bear Torrent is a small desktop BitTorrent client for Windows and Linux. See the README for what it does and how it protects you from harmful links and torrents.

## Download

| System | File |
|---|---|
| Windows 10 and 11 | `windows-x64-setup.exe` (or the zip, to run without installing) |
| Ubuntu 22.04+, Debian 12+, Mint 21+ | `linux-x64.deb`, then `sudo apt install ./bear-torrent-*.deb` |
| Fedora | `linux-x64.rpm`, then `sudo dnf install ./bear-torrent-*.rpm` |
| Other Linux with glibc 2.35+ | `linux-x64.tar.gz`, then `bash integration/install.sh bear-torrent` in the extracted folder |

The Windows files are not code-signed, so Windows may warn you the first time. `SHA256SUMS` lists the checksums of all downloads.

Version 0.1.0 did not start on Windows PCs without the Visual C++ Redistributable. Later versions do not need it.
