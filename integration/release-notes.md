Bear Torrent is a small desktop BitTorrent client for Windows and Linux. See the README for what it does and how it protects you from harmful links and torrents.

## Install

**Windows x64:** extract the zip, open PowerShell in the extracted folder and run:

```powershell
powershell -ExecutionPolicy Bypass -File .\integration\install.ps1 -Binary .\bear-torrent.exe
```

You can also just open `bear-torrent.exe`. The app is not code-signed, so Windows may warn you the first time.

**Linux x64:** needs glibc 2.35 or newer, such as Ubuntu 22.04. Extract the archive, then in the extracted folder run:

```sh
bash integration/install.sh bear-torrent
```

On older systems, build from source as described in the README. `SHA256SUMS` lists the checksums of both downloads.
