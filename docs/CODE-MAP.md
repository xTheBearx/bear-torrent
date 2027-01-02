# Code map

Start here. The first table gives the files and functions to open for common
tasks. The second lists every source file; a script writes it from the files'
own descriptions. After adding, moving or redescribing a file, run
`python3 integration/code_map.py`.

## Common tasks

| Task | Start at |
|---|---|
| Pointer redraws and native window recovery | `vendor/eframe/src/native/present.rs`, `vendor/eframe/src/native/glow_integration.rs`, `integration/presentation.rs` |
| Add or change a command, menu entry or key | `src/window/commands.rs`, `src/window/view/menus.rs` |
| Change what Pause, Resume or Remove offer | `src/downloads/actions.rs` (`Offers`, `can_pause`) |
| Change the download table, sorting or selection | `src/downloads.rs`, `src/downloads/table.rs`, `src/downloads/sort.rs` |
| Change what happens during a transfer | `src/transfer/execution.rs`, `src/transfer/progress.rs` |
| Change the review of files before a download | `src/transfer/preparation.rs` |
| Block a harmful link, name or path, or flag a file type | `src/safety.rs`, `src/source.rs` |
| Change VPN and connection rules | `src/network.rs`, `src/engine.rs` |
| Change the saved list or shutdown | `src/list.rs`, `src/list/writer.rs`, `src/window/shutdown.rs` |
| Change saved preferences or restoring at start | `src/window/preferences.rs`, `src/window/lifecycle.rs` |
| Change the Settings dialog | `src/settings.rs` |
| Change colours, fonts or shared controls | `src/theme.rs`, `src/controls.rs`, `src/widgets.rs` |
| Change help text or the Help view | `docs/HELP.md`, `src/help.rs`, `src/window/help.rs` |
| Change updates | `src/update.rs`, `src/update/fetch.rs`, `src/update/install.rs` |
| Change diagnostics | `src/diagnostics.rs` |
| Change packaging or a release | `packaging/`, `.github/workflows/release.yml` |
| Change a vendored crate | `docs/VENDOR.md`, `integration/vendor.toml` |

## Source files

<!-- integration/code_map.py writes what follows. -->

| File | What it holds |
|---|---|
| `build.rs` | Embed the Bear Torrent icon in Windows executables. |
| `integration/check-dependencies.py` | Look for known security problems in the libraries Bear Torrent uses. |
| `integration/check.py` | Run the same checks locally from any directory. |
| `integration/code_map.py` | Write the list of source files at the end of docs/CODE-MAP.md. |
| `integration/disk_pace.rs` | Runs the tests of one engine patch. |
| `integration/install.ps1` | Install Bear Torrent and register Windows handlers for the current user. |
| `integration/install.sh` | Install Bear Torrent and register desktop handlers for the current user. |
| `integration/presentation.rs` | Check the exact decision used by the desktop renderer before a swap. |
| `integration/previous-release.sh` | Download only the previous release fixtures pinned for this native runner. |
| `integration/release.py` | Check version and download contracts before building or publishing. |
| `integration/request_window.rs` | Runs the tests of one engine patch. |
| `integration/test-linux-upgrade.sh` | Exercise installation, upgrade and removal in a disposable Linux container. |
| `integration/test-linux.sh` | Exercise installation and removal in a temporary desktop profile. |
| `integration/test-macos.rs` | Run on the main thread with `cargo test --test macos-open`. |
| `integration/test-windows-package.ps1` | Run with pwsh on any desktop. |
| `integration/test-windows-upgrade.ps1` | Exercise signed upgrades on a clean, disposable Windows release runner. |
| `integration/test_checks.py` | Offline tests for local checks, vendor patches and dependency reports. |
| `integration/test_manifest.py` | Exercise the release signer with a temporary, unrelated identity. |
| `integration/test_windows_signing.py` | Exercise Windows release signing offline, using only a disposable PFX. |
| `integration/third_party.py` | Write THIRD-PARTY.txt, the licences of what the program ships from others. |
| `integration/uninstall.ps1` | Removes what install.ps1 added. |
| `integration/uninstall.sh` | Removes what install.sh added. |
| `integration/unpack-windows.ps1` | Extract the portable archive once. |
| `integration/vendor.py` | Check Cargo overrides and compare them with unpacked upstream crates. |
| `packaging/linux.sh` | Builds a .deb, an .rpm and a .tar.gz for the binary's processor. |
| `packaging/macos.sh` | Builds a disk image for Intel and Apple Macs. |
| `packaging/manifest.sh` | Sign or verify the exact legacy checksum file for one desktop release. |
| `packaging/set-signing-key.ps1` | Configure GitHub release secrets using the original Bear Torrent PFX. |
| `packaging/sign.sh` | Sign a Windows executable and verify it against the shared Bear certificate. |
| `packaging/test-signing-key.ps1` | Exercise release provisioning offline with a temporary key and a fake CLI. |
| `packaging/windows.nsi` | Windows setup program. |
| `packaging/windows.sh` | Builds the Windows ZIP and installer. |
| `src/background.rs` | One result delivered to the event loop. |
| `src/controls.rs` | Shared presentation helpers and controls for every page. |
| `src/controls/bars.rs` | Toolbars, view switching and status bar actions. |
| `src/controls/buttons.rs` | Commands, including actions with asynchronous feedback. |
| `src/controls/dialogs.rs` | Modal dialogs, action buttons and default activation. |
| `src/controls/display.rs` | Readouts, progress bars and compact tables. |
| `src/controls/fields.rs` | Text entry, checkboxes and selectors. |
| `src/controls/menus.rs` | Menu containers, command rows and separators. |
| `src/dbus.rs` | Asks a Linux desktop to show a notification, over D-Bus. |
| `src/default_app.rs` | Asks the system to open magnet links and .torrent files with Bear Torrent. |
| `src/default_app/windows.rs` | Windows file and protocol registrations for portable installations. |
| `src/diagnostics.rs` | Bounded, best-effort local diagnostics. |
| `src/downloads.rs` | Download list state. |
| `src/downloads/actions.rs` | Selection-wide commands. |
| `src/downloads/details.rs` | The page for a single download. |
| `src/downloads/presentation.rs` | Localized words and units stay on the window side of the transfer channel. |
| `src/downloads/rows.rs` | Snapshot only the visible progress rows in the default download list. |
| `src/downloads/sort.rs` | Stable, full-precision sorting independent of selection and layout. |
| `src/downloads/table.rs` | Download table layout, painting and input handling. |
| `src/downloads/table/header.rs` | The column titles, their widths, and the button that removes a row. |
| `src/downloads/table/tests.rs` | Download selection, layout and display regressions. |
| `src/downloads/table/tests/pointer.rs` | Check which row lights up and owns the remove button after movement. |
| `src/engine.rs` | One torrent engine for every transfer. |
| `src/help.rs` | The help text, read from `docs/HELP.md`: topics made of a few kinds of block. |
| `src/instance.rs` | Keeps one window. |
| `src/list.rs` | The transfers in the window, and the copy on disk that brings them back. |
| `src/list/tests.rs` | Persistence, restart and write serialization regressions. |
| `src/list/writer.rs` | Single writer for the download list. |
| `src/macos.rs` | AppKit sends files and links to the running app through its delegate. |
| `src/main.rs` | Initialize the desktop runtime and route launch requests. |
| `src/motion.rs` | Whether the system asks for less motion. |
| `src/network.rs` | The network adapters that transfers can be limited to. |
| `src/notify.rs` | Tells the user how a download ended while they are doing something else. |
| `src/safety.rs` | Checks on what a torrent wants to write. |
| `src/safety/tests.rs` | Tests of the checks on names, files and programs. |
| `src/settings.rs` | The settings window. |
| `src/settings/default_app.rs` | Keep the default-app check responsive across focus changes. |
| `src/source.rs` | Read local torrent files and normalize magnet links. |
| `src/storage.rs` | Lets a torrent be downloaded in part. |
| `src/system.rs` | Small questions to the system: the Downloads folder and the free space on a disk. |
| `src/theme.rs` | The look: every color and size of the window, in a dark and a light theme. |
| `src/transfer.rs` | Public transfer commands, progress and worker lifetime. |
| `src/transfer/execution.rs` | One worker per transfer. |
| `src/transfer/failure.rs` | Classify the error before building a message. |
| `src/transfer/preparation.rs` | Inspect the proposed files, obtain approval and prepare the engine options. |
| `src/transfer/preparation/tests.rs` | Disk review, approval and file selection regressions. |
| `src/transfer/progress.rs` | A single activity describes the current work. |
| `src/transfer/tests.rs` | Exercise transfer lifecycle and selection using a local seed. |
| `src/transfer/v2_metadata.rs` | Validate the metadata parser against the existing local fixtures. |
| `src/transfer/v2_review.rs` | Resume, review and notification regressions for v2 transfers. |
| `src/transfer_v2_tests.rs` | BitTorrent v2. |
| `src/update.rs` | Look for a newer release and install it, only when the user asks. |
| `src/update/fetch.rs` | Read from GitHub over HTTPS, only through the chosen network. |
| `src/update/fetch/tests.rs` | Downloads from a small server on this computer. |
| `src/update/install.rs` | How this copy was installed, and the same way to update it. |
| `src/update/publisher.rs` | Authenticate the complete checksum file before choosing an installer. |
| `src/widgets.rs` | Pieces of the window that show or change one thing. |
| `src/window.rs` | Desktop application state and the eframe event loop. |
| `src/window/commands.rs` | Command dispatch, selection and keyboard handling. |
| `src/window/dialogs.rs` | Modal UI for settings, help and exit confirmation. |
| `src/window/form_commands.rs` | The commands of the add page, the review and the order of the list. |
| `src/window/help.rs` | The help view: search and topics at the left, the chosen topic beside them. |
| `src/window/help/tests.rs` | The help view and its list of keys. |
| `src/window/keys.rs` | Keyboard shortcuts, Esc and zoom. |
| `src/window/lifecycle.rs` | Desktop jobs. |
| `src/window/preferences.rs` | Read and write the window preferences. |
| `src/window/redraw.rs` | Wake the window when a worker publishes a change. |
| `src/window/release.rs` | Build and publisher details shared by About and Updates. |
| `src/window/review_regression.rs` | Regression tests for review, progress and queue state in the window. |
| `src/window/shutdown.rs` | Close only after the writer acknowledges the final snapshot or the user opts out. |
| `src/window/state.rs` | Queue, duplicate ownership and persistence of the download list. |
| `src/window/status.rs` | Derive the network indicator and draw the main window status bar. |
| `src/window/tests.rs` | Exercise desktop commands and rendering with temporary storage. |
| `src/window/updates.rs` | The dialog that looks for an update, fetches it and hands over to it. |
| `src/window/updates/tests.rs` | Every stage of the dialog, without a connection. |
| `src/window/view.rs` | Page rendering, menus, status and download review. |
| `src/window/view/menus.rs` | Desktop navigation and application menu commands. |
| `src/window/wheel.rs` | Apply discrete wheel notches without animating the download list. |
| `src/window/wheel/tests.rs` | Verify discrete wheel distances, gesture routing and redraw deadlines. |
