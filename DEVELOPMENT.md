# Bear Torrent developer guide

For installers, browser setup and everyday use, see the [user guide](README.md#installation-and-updates).
The [code map](docs/CODE-MAP.md) shows where the code for each task is.

Bear Torrent is a Rust desktop client built with [librqbit](https://github.com/ikatson/rqbit) and [egui](https://github.com/emilk/egui). Run the commands below from the repository root with a current stable [Rust toolchain](https://rustup.rs/). The first build downloads dependencies.

## Install from source

### Windows

Install Visual Studio Build Tools with **Desktop development with C++**, a Windows SDK and CMake. Run PowerShell as your regular user.

```powershell
cargo build --release --locked
.\integration\install.ps1
```

The script copies the app to `%LOCALAPPDATA%\Programs\Bear Torrent`, registers it for your account and opens **Default apps**. Choose Bear Torrent for **MAGNET** and **.torrent**. Existing handlers remain available. To run without installing, open `target\release\bear-torrent.exe` directly.

To uninstall a scripted installation, close Bear Torrent and run `.\integration\uninstall.ps1`. Downloads and settings are kept.

### Linux

On Debian and Ubuntu, install `build-essential` and `cmake` to build the app. Use a graphical session with OpenGL, a file dialog portal and `xdg-utils`.

```sh
cargo build --release --locked
bash integration/install.sh
```

The script installs `~/.local/bin/bear-torrent` and a desktop entry. It makes Bear Torrent the default handler for magnets and torrent files. To preserve existing defaults, skip the script and run `target/release/bear-torrent` directly.

Run `bash integration/uninstall.sh` to remove a scripted installation. Downloads and settings are kept.

### macOS

Install the Xcode Command Line Tools. Build both architectures and package a universal disk image with the same deployment target as the release workflow.

```bash
export MACOSX_DEPLOYMENT_TARGET=11.0
rustup target add x86_64-apple-darwin aarch64-apple-darwin
cargo build --release --locked --target x86_64-apple-darwin --target aarch64-apple-darwin
version=$(sed -n 's/^version = "\(.*\)"$/\1/p' Cargo.toml | head -1)
bash packaging/macos.sh "$version" target/{x86_64,aarch64}-apple-darwin/release/bear-torrent .
```

Open the resulting `.dmg` and drag Bear Torrent to Applications. The packaging script combines both binaries with `lipo` and applies an ad hoc signature.

## Code organization

| Area | Responsibility |
|---|---|
| [Window](src/window.rs) | The event loop owns the client. [State](src/window/state.rs) handles the queue and duplicate ownership. [Menus](src/window/view/menus.rs) and keyboard shortcuts share the same [commands](src/window/commands.rs). |
| [Help](docs/HELP.md) | The **Help** view shows this file, built into the app. [The parser](src/help.rs) reads it and [the view](src/window/help.rs) draws it. A test holds **All keys** to the commands. |
| [Desktop work](src/window/lifecycle.rs) | [Pending](src/background.rs) delivers list restoration, native picker results and adapter scans without waiting in a frame. The engine checks the connection choice again before publishing a scan result. |
| [Transfers](src/transfer.rs) | [Preparation](src/transfer/preparation.rs) checks proposed files. The [worker](src/transfer/execution.rs) keeps the job, accepted selection and pause request across adapter changes. Each attempt owns its own engine handle. [Progress](src/transfer/progress.rs) derives phase and command availability from `Activity`. Use those types in tests. The window formats names and units. |
| [Downloads](src/downloads.rs) | Selection and filtering share a visibility rule. Sorting uses numeric values before rounding. Table layout, details, action availability and presentation are separate. |
| [Controls](src/controls.rs) | Shared buttons, fields, bars, dialogs, menus and display helpers use the same theme. |
| [Updates](src/update.rs) | The [fetcher](src/update/fetch.rs) follows the engine's network and accepts only HTTPS from GitHub. The [installer](src/update/install.rs) updates a copy the way it was installed. It finds files by their release names and `SHA256SUMS`, so keep both unchanged. The Windows setup takes `/S /UPDATE` to wait for the app to close and open it again. The [dialog](src/window/updates.rs) holds the stages. |
| [Persistence](src/list.rs) | The [list writer](src/list/writer.rs) retries only the newest pending change for each torrent. [Shutdown](src/window/shutdown.rs) requests a final save and polls its acknowledgement before closing. A failed save can be retried. |

The app distinguishes an unreadable list from an empty one and reports skipped entries while retaining their original error causes. The [diagnostic writer](src/diagnostics.rs) uses a bounded queue and rotates the log at 256 KiB. It may drop events if the queue fills or the disk is unavailable. Log only fixed operation names, error categories and the source position of a panic. Keep raw engine errors and any identifiers out of the logs.

## Source quality

Use the [Bear code quality standard][standard] and the
[shared checker][checker]. Keep **all three counts at zero**. The local
runner with `--bear-design` uses `--parsers --fail-on advisory` so a required
finding, recommendation or advisory stops the run. It uses the shared
limits without a baseline or project exceptions. Without `--bear-design`,
the runner performs the project checks only.

Keep source files at 500 lines or fewer and lines at 80 characters. Use
the checked-in `rustfmt.toml`. Aim for functions of at most 30 lines with
up to four parameters, three levels of nesting and complexity up to ten.
Extract a task with its own inputs and outcome when a function grows.
Keep related state together, such as a transfer’s selection and handles.

With a trusted Bear Design checkout alongside this project, install its
parser dependencies in your Python environment once. Then run both the
source checks and the full suite from this repository.

```sh
python3 -m pip install -r ../bear-design/tools/requirements-parsers.txt
python3 integration/check.py --bear-design ../bear-design
```

For reproducibility, use Bear Design revision `c340a82`. Add `--offline`
when Cargo dependencies are cached. The checker scans handwritten source,
tests and installation scripts. The separate inventory check covers vendored
crates. Rust import cycles and the behaviour of platform-specific installers
still need review on the relevant platform.

Keep progress painting and remove-button handling separate from row
selection in [the download table](src/downloads/table.rs). Derive connection
text and warning state from one snapshot in [the status bar](src/window/status.rs).
When editing [transfer preparation](src/transfer/preparation.rs), preserve
the disk recheck after review. A newly appeared file must never be treated
as an approved overwrite merely because the number of files stayed the same.

Use [disk review tests](src/transfer/preparation/tests.rs) for selection and
conflict rules. [Loopback tests](src/transfer/tests.rs) verify downloads
against local seeds. The [v2 fixtures](src/transfer_v2_tests.rs) share
local test data with the [metadata tests](src/transfer/v2_metadata.rs) and
[restart tests](src/transfer/v2_review.rs). Exercise a missing adapter,
cancellation and recovery when changing the transfer lifecycle.

[standard]: https://github.com/xTheBearx/bear-design/blob/c340a82/CODE_QUALITY.md
[checker]: https://github.com/xTheBearx/bear-design/blob/c340a82/CHECKS.md

## Local checks

Install Python 3.11 or later and the Rust components with `rustup component add rustfmt clippy`. Run the following from the repository root. On Windows, use `py -3` in place of `python3` and install PowerShell 7. On Linux, install `gio` and `xdg-mime`.

```sh
python3 integration/check.py
```

The command checks all eight local dependencies, runs the Python regressions, checks that the code map and
`THIRD-PARTY.txt` are current, verifies Rust formatting, runs Clippy with warnings as errors, then runs the locked Rust tests, three library suites and the desktop checks for the host. With the dependencies cached, use `python3 integration/check.py --offline`. A failed step returns a nonzero exit status. Browser handoff still needs a manual check.

To isolate a Rust failure, run the relevant step directly.

```sh
cargo fmt --check -p bear-torrent
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
cargo test --locked -p librqbit-tracker-comms -p librqbit-core -p librqbit-peer-protocol --lib
```

The tests generate torrents and download from a loopback seed with DHT disabled. They cover magnet and file input, data verification and repair, partial downloads, speed limits, seeding, pause and resume, persistence and handoff to a running instance. Other cases cover malformed links and metadata, file names, BitTorrent v2 fixtures generated by libtorrent, incorrect data from peers, tracker response limits and local redirects.

### CPU and redraw checks

The window listens for transfer, network and save-warning changes and groups
nearby updates within 40 ms. Active transfers sample statistics every 450 ms.
After a confirmed pause the worker waits for commands, network changes or
engine errors. Network availability checks and browser handoff still run
independently. A visible elapsed-time counter wakes at the next second.

In the default newest-first list, only visible rows need a progress snapshot.
Filtering and sorting still use the full list. Pointer movement resets the
half-second tooltip delay. The toolkit checks the hovered row when it wakes.
In Downloads, an ordinary vertical wheel notch moves the list by the
configured line distance in one step. Fractional and precise gestures,
horizontal input and modified wheel events keep their usual behavior.

The desktop opts into a local [eframe patch](vendor/eframe/src/native/present.rs).
The UI still handles every input, updates the system cursor, processes worker
results and runs the two passes egui schedules after motion. When the pointer
moves with no buttons held, the renderer compares the final drawing commands
with the last successful presentation. It skips clearing, drawing and swapping
only when the meshes, clipping, draw order, surface size, scale and background
agree. The same rule applies to the two follow-up passes. The renderer retains
one frame of geometry up to 4 MiB. It never copies the window pixels.

Changes to textures, button events, dragging, wheel input and changes to the
window require a fresh draw. Screenshots, multiple windows, custom paint
callbacks and external textures also bypass reuse. Keep direct OpenGL drawing
disabled while using this optimization. Run `cargo test --locked --test presentation`
to check the decision with synthetic frames.

On X11, the renderer waits until the end of the current input batch for
passive motion. This lets a simultaneous Expose event force a fresh draw.
Cover and uncover the window during a pointer sweep and verify that the
entire exposed area repaints.

Before tagging, compare locked release builds with the same window size,
graphics backend and private loopback peers. Record process CPU time, elapsed
time, frames presented and bytes transferred. Repeat at least three times.

1. Let Downloads settle with an empty list, a file review, a paused transfer
   and an idle seed. Check for periodic frames over ten seconds. Keep focus
   away from blinking carets and allow for real peer or network changes.
2. Move the pointer 40 times over two seconds across downloads in both a
   25-row and a 1,000-row history. Stop, scroll and change rows. Only the
   resting row should show its tooltip. Verify selection and sorting too.
   Scroll 16 wheel notches in two seconds. Check the distance moved,
   Ctrl-wheel zoom and that the list settles without a trail of redraws.
3. Pause and resume a download, minimize and restore, then verify the file
   and the bytes read back from the seed. Test network loss and recovery
   with the chosen adapter. Check save failures and successful retries.
4. Repeat the 40 moves within a single row of each list. Sample for
   another 250 ms. Only visible changes such as entering the row should
   present frames. Check the delayed tooltip, move to another row and
   click immediately. Cross toolbar buttons, resize, cover and uncover
   the window, then minimize and restore it. Confirm the next keyboard
   command works and the current list is visible.

### Desktop integration

| Check | How to run it | What to expect |
|---|---|---|
| Browser | Open [integration/check.html](integration/check.html) from disk and click **Open Bear Torrent**. | Confirm that the placeholder magnet reaches the app. Close it without starting a transfer. |
| Linux | Run `bash integration/test-linux.sh` with `gio` and `xdg-mime` installed. | Uses temporary settings to check installation, a magnet passed as one argument and cleanup on uninstall. |
| Windows signing | Run `python3 integration/test_windows_signing.py` on Linux. | Checks release policy, certificate identity and signing of the portable app, setup and uninstaller with a disposable key. |
| Windows ZIP | Run `pwsh -NoProfile -File integration/test-windows-package.ps1` with PowerShell 7. | Checks archive layout, executable selection and uninstaller cleanup without changing file associations. |
| macOS | Run `cargo test --locked --test macos-open` on a Mac. | Checks delivery of a magnet and a torrent file through AppKit. The full macOS test suite includes this test. |

### Torrent compatibility

The app uses hybrid torrents as v1 torrents. It retains the torrent hash and supported HTTP, HTTPS or UDP trackers from magnet links. It discards unsupported trackers such as WebSocket trackers and optional parameters such as file selections and web seeds. Browser integration uses the operating system's handlers without an extension or a local HTTP service.

## Dependencies

The [dependency check](.github/workflows/security.yml) runs on Mondays and can also be started from GitHub Actions. Run it locally with Python 3 and an internet connection.

```sh
python3 integration/check-dependencies.py
```

Follow the [patch maintenance guide](docs/VENDOR.md) for the eight crates in [vendor/](vendor/). It lists the upstream versions, the behavior each patch preserves, the tests to run and when an override can be removed. Run `python3 integration/vendor.py` for the offline inventory check alone. Use `python3 integration/vendor.py diff PATH --stat` to compare a local copy with the corresponding unpacked upstream crate.

Continuous integration runs this command on every push to `main` and every pull request. It cannot run the
Bear source checker, which is in a private repository, so run it with `--bear-design` before merging.

After adding or moving a source file run `python3 integration/code_map.py`. After changing `Cargo.lock` run
`python3 integration/third_party.py` and commit `THIRD-PARTY.txt`; every package ships it.

## Publish a release

1. Set the new `major.minor.patch` version in [Cargo.toml](Cargo.toml) and run `cargo check` to update [Cargo.lock](Cargo.lock). The status bar, the About dialog, the packages and the tag all take the version from there.
2. Update [the release notes](integration/release-notes.md). Keep the `@VERSION@` and `@DOWNLOAD@` placeholders. Merge the manifest, lockfile and notes into `main`.
3. On GitHub, open **Actions → Release → Run workflow**, select `main` and start the run.

The [release workflow](.github/workflows/release.yml) builds and tests the platform packages. The publish job checks for an existing tag and verifies that all 11 expected packages are present and nonempty. It verifies the signed checksums, fills in the release notes and publishes the tag and release for the selected commit. An existing version stops publication.

### Signed update lists

The [manifest tool](packaging/manifest.sh) signs the exact bytes of
`SHA256SUMS` with RSA PKCS#1 v1.5 and SHA-256. Only the signing step
can use the PFX. The publish job validates all 11 downloads against the
list and checks its detached signature against the pinned public key.
Run `python3 integration/release.py --assets out` on Linux with OpenSSL and
the 13 downloaded files. The tag and filenames must match this checkout.

Older clients can still read the standard two-space checksum format.
New updaters require `SHA256SUMS.sig` and the exact ordered set of
application, version, platform and architecture names. Keep this list
stable. Stage changes with a compatible client before switching formats.
Previous clients cannot retroactively verify the new signature.

To rotate keys, first ship a transition version signed with the old key
that trusts the next key too. Keep encrypted offline backups separate
from the repository. If the old key is unavailable or compromised, use a
manual upgrade with a separately verified new fingerprint. Coordinate
all three apps, update the certificate, fingerprint tests, user notices
and environment secrets, then remove the retired key from later builds.
Regenerate the public updater key from the reviewed certificate with

```sh
openssl x509 -inform DER -in packaging/Bear-Windows.cer -pubkey -noout |
  openssl rsa -RSAPublicKey_out -pubin -outform DER -out packaging/Bear-Update.der
```

See [Windows upgrade tests](docs/WINDOWS-UPGRADE.md) for the supported
upgrade path and the checks that run before publication.

### Windows signing

Bear Torrent, Bear PDF and Bear Player share the public certificate
[`packaging/Bear-Windows.cer`](packaging/Bear-Windows.cer). Bear Torrent
already uses this key. Leave its GitHub secrets in place for normal releases.
The SHA-256 fingerprint of the certificate in both Windows installers
for versions 0.6.0 and 0.6.1 is

```text
160C2F72951DE003913995F9FFCA72054886BE70D5067376BACDC0DE1D62304A
```

The certificate is self-signed, so Windows may still warn about an unknown
publisher.

For a release from `main`, only the Windows packaging step receives the
`release` environment secrets `WINDOWS_CERTIFICATE` (base64 PFX) and
`WINDOWS_CERTIFICATE_PASSWORD`. It sets `WIN_SIGN_REQUIRED=1`. The signer
checks the certificate before requesting a timestamp, then verifies each
signed program, installer and uninstaller against the public certificate.
Missing credentials, an incorrect certificate or a failed signature stop
publication. Other branches build unsigned previews. Local unsigned builds
require both secrets to be absent.

To restore the secrets, use the original PFX outside the checkout. Restrict
the GitHub `release` environment to `main`, sign in to the GitHub CLI with
permission to manage the environment secrets, then run this in PowerShell 7
from the repository root. Enter the password at the prompt.

```powershell
.\packaging\set-signing-key.ps1 -Pfx 'C:\path\Bear.pfx'
```

Use `-All` only when updating all three repositories together. Never commit
the PFX or password. Certificate rotation requires a reviewed update to the
public certificate and the expected SHA-256 in the signing tests in all three
repositories.

On Linux, `integration/check.py` includes the offline signing tests.
PowerShell 7 runs the provisioning tests with a simulated GitHub CLI. For full
coverage install `gcc-mingw-w64-x86-64-posix`, `nsis`, `openssl`,
`osslsigncode` and `zip` on Ubuntu. Tests that need unavailable tools skip
locally. CI installs them. The tests use a temporary key, omit the network
timestamp request and verify the resulting Authenticode signatures.
