# Bear Torrent

A Rust desktop BitTorrent client for Windows and Linux. Open a magnet link from Firefox, paste one into the app, or drop a local `.torrent` file onto its window. Each window runs one transfer using [librqbit](https://github.com/ikatson/rqbit) and [egui](https://github.com/emilk/egui).

## Install

Download the file for your system from the [latest release](https://github.com/xTheBearx/bear-torrent/releases/latest). To update, install the newer version over the old one.

| System | File | How |
|---|---|---|
| Windows 10 and 11 | `…-windows-x64-setup.exe` | Open it. No administrator rights are needed. |
| Ubuntu 22.04+, Debian 12+, Mint 21+ | `…-linux-x64.deb` | `sudo apt install ./bear-torrent-*.deb` |
| Fedora | `…-linux-x64.rpm` | `sudo dnf install ./bear-torrent-*.rpm` |
| Other Linux with glibc 2.35+ | `…-linux-x64.tar.gz` | Extract, then `bash integration/install.sh bear-torrent` |

The Windows files are not code-signed, so Windows may warn you. The zip holds the program without an installer. Uninstall from Windows Settings, or with `sudo apt remove bear-torrent` or `sudo dnf remove bear-torrent`. Downloads and settings are kept.

Bear Torrent opens magnet links and `.torrent` files if no other app does. Otherwise, choose Bear Torrent under Default apps on Windows, or run `xdg-mime default bear-torrent.desktop x-scheme-handler/magnet` on Linux.

## Install from source

Use a current stable [Rust toolchain](https://rustup.rs/) and run the commands from the repository root. All builds run locally. The first build downloads dependencies.

### Windows x64

Install Visual Studio Build Tools with Desktop development with C++, a Windows SDK and CMake. Run in PowerShell as your normal user.

```powershell
cargo build --release --locked
.\integration\install.ps1
```

The script copies the application into `%LOCALAPPDATA%\Programs\Bear Torrent`, registers it for your account and opens Default apps. Choose **Bear Torrent** for **MAGNET** and **.torrent**. Existing magnet handlers remain available. You can also launch the executable directly and select it in Firefox.

To uninstall, close the app and run `.\integration\uninstall.ps1`. Downloads and settings are kept.

### Linux

Use a graphical session with OpenGL, a file dialogue portal, and xdg-utils. Debian and Ubuntu build packages include build-essential, pkg-config, cmake and libdbus-1-dev. Fedora calls the last one dbus-devel.

```sh
cargo build --release --locked
bash integration/install.sh
```

This installs `~/.local/bin/bear-torrent` and a desktop entry, and sets it as your default for magnets and BitTorrent files. To keep current defaults, skip the script and open `target/release/bear-torrent` directly.

To uninstall, run `bash integration/uninstall.sh`. Downloads and settings are kept.

## Firefox and other browsers

1. Click a magnet link. Choose Bear Torrent or the system handler if prompted. If Firefox remembers another app, look for magnet under Settings → General → Applications and change its action.
2. For .torrent links, open the downloaded file with Bear Torrent. You can also drag the saved file into the app.
3. Check the link, choose a destination and click **Review torrent** (or press Enter in the link box). For magnets, this contacts trackers and peers to fetch the details.
4. Check the name, files, size and free space. Untick files you do not want, then click **Start download**. Nothing is saved before this step. No browser extension or local HTTP service is required.

To test just the handoff, open [the local test page](integration/check.html) from disk and click the sample link. Close the window without starting the dummy transfer.

## Transfer behavior

- BitTorrent v1 and hybrid magnets with a v1 hash are supported. The app retains the hash and HTTP, HTTPS or UDP trackers. Other trackers, such as WebSocket ones, are skipped. Optional magnet parameters such as file selections and web seeds are discarded.
- All files are chosen unless you untick them on the review screen. The box at the top chooses all or none. Files you leave out are never created or changed. Some data next to the chosen files is downloaded too, because torrents are checked in blocks, and is kept in a temporary file until the transfer ends. The choice is not remembered after the window closes.
- Download and upload speed can be limited before or during a transfer. The limits are remembered, and apply to each window separately.
- The default folder is Bear Torrent under Downloads. The app remembers the folder, seeding choice, speed limits and theme. The theme is dark until you change it under **Theme**. Pick a dedicated folder for untrusted content. Local torrent metadata is limited to 16 MiB.
- Pause and resume within the same window. Stop keeps partial files. To continue later, reopen the same source and select the same folder. The review screen reports files that are already there. Tick the box to confirm that they are from an earlier download, then choose **Resume download**, which checks them and overwrites any parts that do not match. Avoid running the same download twice in one folder.
- Peers and trackers can see your IP. Pieces can upload during download. Seeding after completion is opt-in. Closing the window ends the transfer. There is no background queue. If a download is not finished, the app asks before closing.
- When a download finishes or fails while you are using another window, a desktop notification appears. On Windows this needs the setup program or the install script. Without them, only the taskbar button flashes.

## Protection against harmful links and torrents

A torrent is written by a stranger. Bear Torrent refuses or limits these before anything is saved:

- **Links:** only a valid v1 hash and usable trackers are kept from a magnet. Torrent files on network paths are refused, because opening one can send your Windows login to its owner.
- **Damaged torrents:** impossible sizes, missing checksums and oversized or deeply nested files are refused.
- **File names:** names that leave the chosen folder, hide characters, reverse text, clash with each other, or start with a dot at the top level are refused. On Windows, so are device names, drive letters and hidden streams.
- **Your files:** the app does not write through links, does not replace a file larger than the torrent's own, and asks before changing any file that is already there.
- **Programs:** the review lists files that can run code first, and warns about ones disguised as something else, such as `photo.jpg.exe`. On Windows, downloads are marked as coming from the internet so that Windows can warn you. Nothing is launched automatically.
- **Trackers:** at most 50 are used. Replies are limited to 2 MiB and requests to one a minute. Addresses on your own computer or network only receive a plain `/announce` request, including after a redirect or name lookup.

The app cannot tell whether a program or document is safe, so scan files that you do not trust. Peers can still direct the app to connect to other addresses, including on your network, but only with a BitTorrent greeting. Your IP address is visible to peers and trackers. Use a VPN if that matters to you.

## Local checks

```sh
cargo fmt --check -p bear-torrent
cargo test --locked
cargo test --locked -p librqbit-tracker-comms --lib
bash integration/test-linux.sh
```

The Rust tests generate a torrent, use a loopback seed with DHT disabled, compare the downloaded bytes for both inputs, repair a damaged file, and exercise pause, resume and stop while seeding. They download parts of a torrent and check that nothing else is touched, and measure and change a speed limit. They also try thousands of damaged links and a set of hostile file names. The tracker tests cover endless replies and redirects into the local network. The Linux script needs gio and xdg-mime. It uses temporary settings and checks that a link reaches the handler as one argument, then checks that uninstalling cleans up.

## Publish a release

1. Set the new version in `Cargo.toml`, run `cargo check` to update `Cargo.lock`, and merge both to `main`.
2. On GitHub, open **Actions → Release → Run workflow** on `main`.

The workflow tests and builds the app on Windows and Linux, then creates the installers, tag and release. It stops if that version already exists. Edit `integration/release-notes.md` to change the release text.
