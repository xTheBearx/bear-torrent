# Testing Bear Torrent upgrades

## Windows

Setup installs only for the current account in
`%LOCALAPPDATA%\Programs\Bear Torrent`. It stages the program, signed
uninstaller and supporting files in a dedicated setup subdirectory on the same
volume. The executable must match the SHA-256 of the copy packaged in the ZIP.
This check detects extraction errors. Publisher verification is separate.

Setup backs up every file it will replace and records when a file was absent.
It marks the operation as pending before the first rename. Each replacement
uses a same-volume Windows rename, with the executable last. Only then does
setup update the Start menu and file registrations. This rollback covers
program files. Registry and shortcut changes are outside the file transaction.

If setup reports a problem, close the application and run the installer again.
An interrupted file replacement is rolled back on the next run. Keep the
`.setup` directory until that run finishes. The installer leaves
downloads and settings alone, including on uninstall.

The in-app updater uses `/S /UPDATE`. It allows up to 30 seconds
for the previous process to exit, then starts the installed program on success.
If setup cannot complete or launch the program, it shows an error and returns
exit code 2. A plain `/S` install skips both the dialog and restart.

### Verification

Run `python3 integration/test_windows_signing.py` for offline
regression tests. Full packaging coverage needs NSIS, ZIP, MinGW, OpenSSL and
osslsigncode. PowerShell checks the hosted runner guard.

The release workflow tests both x64 and ARM64 on disposable Windows runners.
It downloads the exact 0.6.0 setup program for that processor and checks
its pinned SHA-256 before running it. The runner temporarily trusts the
repository's public signing certificate to validate the candidate installer,
installed program and uninstaller with Authenticode. Each must be signed by
that certificate and timestamped. The installer never changes certificate
trust on users' computers.

The first upgrade simulates interruption and a locked executable, checks the
old files and version, retries, compares the installed program with the ZIP,
then uninstalls. It checks VPN-only preferences, paused transfer metadata,
partial data and other apps’ magnet and torrent handlers
after failure, success and removal.
A second upgrade checks that the installer actually starts the application.
The process may subsequently exit on a runner without a graphics driver.

## Linux and macOS

The release workflow pins the previous packages in
`integration/previous-release.sh`. Debian, Ubuntu and Fedora
containers check native package versions, desktop registration, startup,
per-user archive upgrades, removal and fresh installation. The Mac job
checks the universal bundle, version and code signature before and after
copying the new bundle over the old one, exercises Finder launch and removes
the test copy.

When advancing the upgrade baseline, update the old release version and
SHA-256 pins in the download helper and the Windows test together. Verify
each digest against the published release before committing.
