# Bear Torrent

A Rust desktop BitTorrent client for Windows, Linux and macOS. Open a magnet link from Firefox, paste one into the app, or drop a local `.torrent` file onto its window. One window holds all transfers, using [librqbit](https://github.com/ikatson/rqbit) and [egui](https://github.com/emilk/egui).

## Install

Download the file for your system from the [latest release](https://github.com/xTheBearx/bear-torrent/releases/latest). To update, install the newer version over the old one.

| System | File | How |
|---|---|---|
| Windows 10 and 11 | `…-windows-x64-setup.exe` | Open it. No administrator rights are needed. |
| Ubuntu 22.04+, Debian 12+, Mint 21+ | `…-linux-x64.deb` | `sudo apt install ./bear-torrent-*.deb` |
| Fedora | `…-linux-x64.rpm` | `sudo dnf install ./bear-torrent-*.rpm` |
| Other Linux with glibc 2.35+ | `…-linux-x64.tar.gz` | Extract, then `bash integration/install.sh bear-torrent` |
| macOS 11+, Intel and Apple chips | `…-macos.dmg` | Open it and drag Bear Torrent to Applications. |

For a computer with an ARM processor, choose the `arm64` file on Windows and Linux.

Windows and macOS may warn you, because no company vouches for the files. On a Mac, try to open the app once, then choose **Open Anyway** under System Settings → Privacy & Security. The Windows zip holds the program without an installer. Uninstall from Windows Settings, by dragging the app to the Bin on a Mac, or with `sudo apt remove bear-torrent` or `sudo dnf remove bear-torrent`. Downloads, settings and the list are kept.

### Make it the default torrent app

Bear Torrent opens magnet links and `.torrent` files if no other app does. To make it the default, choose **Settings → Default torrent app…** and click **Make this the default torrent app**. The page shows what your system does now.

On Linux and macOS that is all. Windows lets only you replace another app, so its Default apps page opens, where you choose Bear Torrent for **.torrent** and **MAGNET**. The button also works for a copy that you only unpacked. Click it again if you move that copy.

## Install from source

Use a current stable [Rust toolchain](https://rustup.rs/) and run the commands from the repository root. All builds run locally. The first build downloads dependencies.

### Windows

Install Visual Studio Build Tools with Desktop development with C++, a Windows SDK and CMake. Run in PowerShell as your normal user.

```powershell
cargo build --release --locked
.\integration\install.ps1
```

The script copies the application into `%LOCALAPPDATA%\Programs\Bear Torrent`, registers it for your account and opens Default apps. Choose **Bear Torrent** for **MAGNET** and **.torrent**. Existing magnet handlers remain available. You can also launch the executable directly and select it in Firefox.

To uninstall, close the app and run `.\integration\uninstall.ps1`. Downloads and settings are kept.

### Linux

Use a graphical session with OpenGL, a file dialogue portal, and xdg-utils. Debian and Ubuntu build packages include build-essential and cmake.

```sh
cargo build --release --locked
bash integration/install.sh
```

This installs `~/.local/bin/bear-torrent` and a desktop entry, and sets it as your default for magnets and BitTorrent files. To keep current defaults, skip the script and open `target/release/bear-torrent` directly.

To uninstall, run `bash integration/uninstall.sh`. Downloads and settings are kept.

### macOS

Install the Xcode command line tools, then build both kinds and pack them:

```sh
rustup target add x86_64-apple-darwin aarch64-apple-darwin
cargo build --release --locked --target x86_64-apple-darwin --target aarch64-apple-darwin
bash packaging/macos.sh 0.3.0 target/{x86_64,aarch64}-apple-darwin/release/bear-torrent .
```

## Firefox and other browsers

1. Click a magnet link. Choose Bear Torrent or the system handler if prompted. If Firefox remembers another app, look for magnet under Settings → General → Applications and change its action.
2. For .torrent links, open the downloaded file with Bear Torrent. You can also drag the saved file into the app.
3. Check the link, choose a destination and click **Review torrent** (or press Enter in the link box). For magnets, this contacts trackers and peers to fetch the details.
4. Check the name, files, size and free space. Untick files you do not want, then click **Start download**. Nothing is saved before this step. No browser extension or local HTTP service is required.

To test just the handoff, open [the local test page](integration/check.html) from disk and click the sample link. Remove the link without starting the dummy transfer.

## Transfer behavior

- BitTorrent v1, v2 and hybrid torrents and magnets are supported. Hybrid torrents are used as v1, so they are shared with v1 peers only. The app retains the hash and HTTP, HTTPS or UDP trackers. Other trackers, such as WebSocket ones, are skipped. Optional magnet parameters such as file selections and web seeds are discarded.
- All files are chosen unless you untick them on the review screen. The box at the top chooses all or none. If an existing file conflicts with the download, untick that file or choose a different destination. Files you leave out are never created or changed. Some data next to the chosen files is downloaded too, because torrents are checked in blocks, and is kept in a temporary file until the transfer ends.
- One window holds the list of transfers. Opening another link or file brings it to that window. Several can run at once. Bulk actions apply only to selected rows that match the current filter. Pause skips transfers that are still checking their files. Double-click a transfer for its details. Every command is in the menus with its keys, and a right click offers what fits a transfer.
- The list is saved. Transfers that were running go on when the app opens again, after checking the files on disk. Once you start a transfer, Bear Torrent keeps its torrent details for retries, even if the original file moves. If saving fails, the app shows a warning and retries. Wait for the warning to clear before closing to keep your latest changes. **Remove from list** takes a transfer off the list and keeps its files.
- Download and upload speed can be limited under **Settings**, for all transfers together.
- The default folder is Bear Torrent under Downloads. The app remembers the folder, seeding choice settings, and the size and place of the window. The theme is dark until you change it under **View** or in **Settings**. Pick a dedicated folder for untrusted content. Local torrent metadata is limited to 16 MiB.
- To add a torrent whose files you already have, choose the same folder. The review screen reports files that are already there. Tick the box to confirm that they are from an earlier download, then choose **Resume download**, which checks them and overwrites any parts that do not match.
- Peers and trackers can see the IP address of your VPN, or your own if you allow any network. Pieces can upload during download. Seeding after completion is opt-in. If a download is running, the app asks before closing.
- When a download finishes or fails while you are using another window, a desktop notification appears. On Windows this needs the setup program or the install script. Without them, only the taskbar button flashes.

## VPN only

Bear Torrent downloads only through a VPN unless you decide otherwise. It finds a connected VPN by itself. The bottom of the window shows **VPN on** or **VPN off**. Click it to change the network.

- Peers, trackers and the search for peers use only the VPN, never your normal connection.
- Without a VPN nothing connects, and a notice in the window says so. A torrent you open then waits for the VPN before you can review it.
- When the VPN stops, transfers wait. Running transfers go on when it comes back. Paused transfers stay paused unless you choose **Resume**, which also works while waiting for the VPN.

To change this, open **Settings → Settings…** and use **Connect through**:

- If your VPN is on but not found, choose it by name. This can happen with VPNs that look like a normal network card or dial-up connection, and with private networks such as Tailscale, which count as a VPN only if you choose them.
- To download without a VPN, choose **Any network, even without a VPN**. A VPN that runs in your router or browser cannot be seen by the app. The one in the router also protects this app, but the one in a browser does not.

The names of trackers are looked up the way your system is set up, so check that your VPN handles DNS. On Windows, only IPv4 is used with a VPN.

## Protection against harmful links and torrents

**Bear Torrent does not scan files for malware.** A file can match the torrent's checksums and still be harmful. Review the file list before you start, untick anything you don't want and scan unfamiliar files before opening them.

| Risk | What Bear Torrent does |
|---|---|
| Unsafe links | Keeps only a valid torrent hash and supported trackers from a magnet. Rejects network paths to `.torrent` files to avoid exposing Windows login details. |
| Malformed torrents | Rejects invalid sizes, missing checksums and excessively nested metadata. |
| Excessive resource use | Limits local `.torrent` files to 16 MiB and torrents to 100,000 files. The 16 MiB limit applies only to metadata. |
| Files written outside the download folder | Blocks paths that escape the chosen folder and refuses to write through symbolic links in the torrent's paths. |
| Conflicting or deceptive names | Rejects duplicate paths, file and folder conflicts, characters that hide or reorder text and top-level names starting with a dot. On Windows, it also blocks device names, drive letters and alternate data streams. |
| Accidental overwrites | Asks before reusing existing files and refuses to overwrite a file larger than the torrent specifies. Resuming can replace parts that fail verification. |
| Files that can run code | Lists risky extensions first and flags programs, scripts and macro-enabled documents. Warns separately about disguised programs such as `photo.jpg.exe`. |
| Automatic execution | Never launches downloaded files automatically. Marks downloads as coming from the internet on supported Windows filesystems and enables quarantine in the macOS app. |
| Corrupted downloads | Checks downloaded pieces against the hashes in the torrent. |
| Abusive trackers | Uses at most 50 trackers per torrent and caps HTTP and HTTPS replies at 2 MiB. Trackers cannot request updates more often than once a minute. |
| Requests to the local network | Allows only the plain `/announce` path for local HTTP and HTTPS trackers, including after name lookups and redirects. Peers can still direct the app to send a BitTorrent greeting to local addresses. |
| IP address exposure | Uses a [VPN by default](#vpn-only) and pauses transfers if it disconnects. Peers and trackers see the VPN's IP address. If you allow any network, they may see your own. |

## Local checks

```sh
cargo fmt --check -p bear-torrent
cargo test --locked
cargo test --locked -p librqbit-tracker-comms -p librqbit-core -p librqbit-peer-protocol --lib
bash integration/test-linux.sh
python3 integration/check-dependencies.py
```

The Rust tests generate a torrent, use a loopback seed with DHT disabled, compare the downloaded bytes for both inputs, repair a damaged file, and exercise pause, resume and stop while seeding. They download parts of a torrent and check that nothing else is touched, and measure and change a speed limit. They check that the list survives a restart and that a second start hands over its links. They also try thousands of damaged links and a set of hostile file names. BitTorrent v2 is tested with torrents made by libtorrent, with peers that send wrong data, and with a few thousand damaged torrents. The tracker tests cover endless replies and redirects into the local network. The Linux script needs gio and xdg-mime. It uses temporary settings and checks that a link reaches the handler as one argument, then checks that uninstalling cleans up.

To test the Windows ZIP layout and install script without changing file associations, run `pwsh -NoProfile -File integration/test-windows-package.ps1` with PowerShell 7. On a Mac, `cargo test --locked --test macos-open` checks that AppKit delivers both a magnet and a torrent file while the window event loop keeps its delegate. This check is included in the full Rust suite on macOS.

## Publish a release

1. Set the new version in `Cargo.toml`, run `cargo check` to update `Cargo.lock`, and merge both to `main`.
2. On GitHub, open **Actions → Release → Run workflow** on `main`.

The workflow tests and builds the app on every system, then creates the installers, tag and release. It stops if that version already exists. Edit `integration/release-notes.md` to change the release text. ARM and Mac computers use up GitHub's free minutes for private repositories faster.

### Sign the Windows files

Run this once in PowerShell on your own PC:

```powershell
powershell -ExecutionPolicy Bypass -File packaging\new-signing-key.ps1
```

It makes a personal key and guides you through storing it as two GitHub Actions secrets, `WINDOWS_CERTIFICATE` and `WINDOWS_CERTIFICATE_PASSWORD`. Never add the key to the repository itself. From then on, the workflow signs the program, setup and uninstaller. Without the secrets it leaves them unsigned.

The signature shows your name and that the file was not changed. Because you made the certificate yourself, Windows still says that it does not know the publisher, except on PCs where someone has installed the certificate. Avoiding the warning everywhere needs a certificate from a paid service, which the same two secrets accept if it comes as a `.pfx` file.

### Security of the libraries

Every Monday a workflow checks all libraries for known security problems, and GitHub emails you if it finds one. Run `python3 integration/check-dependencies.py` to check now. The crates in `vendor/` are changed copies, so update them by hand.

## License

Bear Torrent is free software under the [GNU General Public License, version 3](LICENSE). It comes without any warranty. If you give someone the program, you must also offer them its source code under the same license.

Parts made by others keep their own licenses, which allow this: the crates in `vendor/` (Apache 2.0, changes marked "Bear Torrent patch") and the fonts in `assets/fonts/` (SIL Open Font License).
