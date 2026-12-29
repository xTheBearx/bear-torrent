# Bear Torrent

A Rust desktop BitTorrent client for Windows and Linux. Open a magnet link from Firefox, paste one into the app, or drop a local `.torrent` file onto its window. Each window runs one transfer using [librqbit](https://github.com/ikatson/rqbit) and [egui](https://github.com/emilk/egui).

## Install from source

Use a current stable [Rust toolchain](https://rustup.rs/) and run the commands from the repository root. All builds run locally. The first build downloads dependencies.

### Windows x64

Install Visual Studio Build Tools with Desktop development with C++, a Windows SDK and CMake. Run in PowerShell as your normal user.

```powershell
cargo build --release --locked
.\integration\install.ps1
```

The script copies the application into `%LOCALAPPDATA%\Programs\Bear Torrent`, registers it for your account and opens Default apps. Choose **Bear Torrent** for **MAGNET** and **.torrent**. Existing magnet handlers remain available. You can also launch the executable directly and select it in Firefox.

### Linux

Use a graphical session with OpenGL, a file dialogue portal, and xdg-utils. Debian and Ubuntu build packages include build-essential, pkg-config and cmake.

```sh
cargo build --release --locked
bash integration/install.sh
```

This installs `~/.local/bin/bear-torrent` and a desktop entry, and sets it as your default for magnets and BitTorrent files. To keep current defaults, skip the script and open `target/release/bear-torrent` directly.

## Firefox and other browsers

1. Click a magnet link. Choose Bear Torrent or the system handler if prompted. If Firefox remembers another app, look for magnet under Settings → General → Applications and change its action.
2. For .torrent links, open the downloaded file with Bear Torrent. You can also drag the saved file into the app.
3. Review the source, choose a destination, then click **Start download**. No browser extension or local HTTP service is required.

To test just the handoff, open [the local test page](integration/check.html) from disk and click the sample link. Close the window without starting the dummy transfer.

## Transfer behavior

- BitTorrent v1 and hybrid magnets with a v1 hash are supported. The app retains the hash and HTTP, HTTPS or UDP trackers. Optional magnet parameters such as file selections and web seeds are discarded. The entire torrent is downloaded.
- The default folder is Bear Torrent under Downloads. Pick a dedicated folder for untrusted content. Local torrent metadata is limited to 16 MiB.
- Pause and resume within the same window. Stop keeps partial files. To continue later, reopen the same source, select the same folder and enable **Resume from disk**. This permits rewriting matching files. Avoid running the same download twice in one folder.
- Peers and trackers can see your IP. Pieces can upload during download. Seeding after completion is opt-in. Closing the window ends the transfer. There is no background queue.
- Only open sources you trust. Trackers can cause network requests. Downloaded files are never launched automatically.

## Local checks

```sh
cargo fmt --check
cargo test --locked
bash integration/test-linux.sh
```

The Rust tests generate a torrent, use a loopback seed with DHT disabled, compare the downloaded bytes for both inputs, and exercise pause, resume and stop while seeding. The Linux script needs gio and xdg-mime. It uses temporary settings and checks that a link reaches the handler as one argument.
