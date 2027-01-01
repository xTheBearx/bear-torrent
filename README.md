# <img src="packaging/bear-torrent.png" width="48" alt=""> Bear Torrent

Bear Torrent is a free BitTorrent app for Windows, Linux and macOS. Open a magnet link or a `.torrent` file, choose which files to download and manage all your transfers in one window. No browser extension is needed.

**Bear Torrent waits for a VPN by default.** If you see **VPN off**, [check your connection settings](#vpn-only).

[Download](https://github.com/xTheBearx/bear-torrent/releases/latest) · [Get started](#getting-started) · [Browser setup](#firefox-and-other-browsers) · [Manage downloads](#manage-your-downloads) · [Safety](#safety-and-privacy) · [Limits](#limits)

![Bear Torrent in the dark theme](packaging/screenshot.png)

## Installation and updates

[Download the latest release](https://github.com/xTheBearx/bear-torrent/releases/latest). On Windows and Linux, choose **x64** for Intel or AMD processors and **ARM64** for ARM processors. The Mac download works on both Intel and Apple silicon.

| System | Download | How to install |
|---|---|---|
| Windows 10 or 11 | Setup (`.exe`) | Open the installer. You don't need administrator rights. |
| macOS 11 or later | Universal DMG | Open the disk image and drag **Bear Torrent** to **Applications**. |
| Ubuntu 22.04+, Debian 12+ or Linux Mint 21+ | DEB | Open the `.deb` file in your software installer and click **Install**. |
| Fedora | RPM | Open the `.rpm` file in your software installer and click **Install**. |
| Other Linux distributions with glibc 2.35+ | Linux archive (`.tar.gz`) | Extract the archive, open a terminal in the extracted folder and run `bash integration/install.sh bear-torrent`. |

For a portable Windows copy, extract the **ZIP** and open `bear-torrent.exe`. To update, see [Update Bear Torrent](#update-bear-torrent) below.

Bear Torrent signs Windows releases with a [self-signed certificate](https://github.com/xTheBearx/bear-torrent/blob/main/packaging/Bear-Windows.cer). Windows may still warn you that the publisher is unverified. Only continue if you trust the download. On a Mac, if the first launch is blocked, look for **Open Anyway** in **System Settings → Privacy & Security**.

### Update Bear Torrent

Choose **Help → Check for updates…**. If there is a newer version, click **Download and install**. Your settings, list and downloads are kept, and active downloads continue after the restart.

- **Windows setup** — Bear Torrent closes, updates and opens again.
- **DEB and RPM** — Your system asks for an administrator's password. This needs `pkexec`, which most desktops include.
- **Linux archive** — The copy in `~/.local/bin` is replaced.
- **macOS** — The disk image opens. Quit Bear Torrent, then drag the new one to **Applications**.
- **Portable copy or your own build** — Bear Torrent opens the download page.

Bear Torrent looks for updates only when you ask. It contacts GitHub through the connection you chose for downloads, so with **Only a VPN** you need to connect your VPN first. From 0.6.1, automatic installation requires a signed list of downloads for this version and a matching SHA-256 checksum. A failed check stops the update. **Help → About Bear Torrent** shows the signing certificate's fingerprint. You can cancel a download before installation starts. If Windows says the app is in use, close it before retrying.

Versions up to 0.4.1 don't have this menu item. Close them and install the new version over the old one.

## Getting started

1. Paste a magnet link into **Torrent**, click **Browse…** to choose a `.torrent` file, or drag the file onto the window.
2. Check **Save to**. The default is **Downloads → Bear Torrent**. Click **Change…** to choose another folder.
3. Click **Review torrent** or press Enter. For a magnet link, Bear Torrent contacts trackers and other participants to get the file list.
4. Check the size, free space and warnings. All files start selected. Use the top checkbox to select or clear the whole list, then choose the files you want.
5. Click **Start download**. Bear Torrent waits for this step before saving the selected files.

**Already have some of the files?** Choose the folder that contains them. If they belong to the same torrent, confirm this on the review screen and click **Resume download**. Bear Torrent checks the files and replaces any parts that don't match. For unrelated files, choose another folder or deselect the conflicting files.

**Who can download from you?** Other people sharing the torrent can receive pieces from you during a download. To keep sharing after it finishes, select **Keep seeding after completion** before reviewing the torrent. This option is off by default.

## Help

Press **F1** or open the **Help** view for the things people do most, then a topic for each part of the app. You can also [read it here](docs/HELP.md).

## VPN only

Click **VPN on** or **VPN off** at the bottom of the window to open network settings. You can also open **Settings → Settings… → Network**. Under **Connect through**, choose an option and click **OK**.

- **Only a VPN** is the default. Bear Torrent waits for a VPN before reviewing or downloading a torrent. If the VPN disconnects, active transfers wait and resume when it returns. Transfers you paused stay paused.
- **Choose a connection by name** if your VPN is running but Bear Torrent can't detect it. Transfers wait whenever that connection is unavailable.
- **Any network, even without a VPN** lets you use your regular connection. Other participants and trackers may see your IP address.

A VPN extension in your browser only covers browser traffic. Bear Torrent can't detect a VPN running on your router. It uses your system's DNS settings to look up tracker names. On Windows, VPN connections use IPv4 only.

## Firefox and other browsers

Click a magnet link and choose **Bear Torrent** or your system's default app when prompted. For a `.torrent` link, open the downloaded file in Bear Torrent.

If Firefox keeps opening a different app, go to **Settings → General → Applications**, search for **magnet** and change its action.

### Make it the default torrent app

In Bear Torrent, open **Settings → Default torrent app…** and click **Make this the default torrent app**. On Windows, select Bear Torrent for both **MAGNET** and **.torrent** if the **Default apps** page opens. If you move a portable copy, repeat this step.

## Manage your downloads

- **Find a transfer.** Sort or filter the list; the column titles also work from the keyboard. Double-click a transfer for details or right-click for available actions.
- **Pause or resume several transfers.** Select the rows you want. Group commands affect only visible selections. **Pause** also works while a transfer is checking files or waiting for the VPN.
- **Limit speeds.** Open **Settings → Settings… → Speed** to set download and upload limits for all transfers together.
- **Continue later.** Bear Torrent saves the list. When you reopen the app, it checks your files and resumes active downloads. You can retry a transfer even if the original `.torrent` file has moved.
- **Remove a transfer.** Choose **Remove from list** to keep the files on disk and clear the entry.
- **Get notifications.** If another window is active when a download finishes or fails, Bear Torrent sends a desktop notification. On Windows, use the installer for notifications. A portable copy may only flash the taskbar button.
- **Change the appearance.** Choose a theme under **View** or **Settings → Settings… → Look**. The sliding highlight stays still when your system is set to reduce motion.

**Why is the download larger than my selection?** Torrents split data into pieces. When a piece spans two files, Bear Torrent may temporarily store some data from a file you skipped. It leaves the skipped file itself untouched.

## If a download or the list needs attention

- **A transfer is missing after a restart.** If Bear Torrent cannot read a saved entry, it shows how many it skipped and loads the rest. It leaves unreadable entries in place. Check that the drive is connected and try reopening the app.
- **The downloaded files are gone.** If none of a saved transfer's files are there any more, for example on an unplugged drive, Bear Torrent does not silently download everything again. Connect the drive or put the files back, then choose **Try again**.
- **The list cannot be saved.** Bear Torrent retries while it is open. If saving fails when you quit, choose **Keep open** to return to the app or **Retry** after fixing the problem. If saving takes a long time, you can also choose **Close without saving**. Recent changes such as a pause or removal may be lost.
- **The app is waiting for a VPN.** Check your connection in network settings. If Bear Torrent cannot read the adapter list, it retries and keeps your network restriction in place.

For troubleshooting, choose **Help → Open diagnostics folder**. When a problem is recorded, `diagnostics.log` contains timestamps, operations, error categories and, after a crash, the place in the program where it stopped. It leaves out torrent names, file paths, magnet links and peer addresses. Bear Torrent keeps one previous log, `diagnostics.old.log`. Each log is limited to 256 KiB. The folder also contains personal settings and transfer records. Share only the relevant log lines if you need support.

## Uninstall

Close Bear Torrent first. Your downloads, settings and transfer list are kept.

- **Windows** — Uninstall Bear Torrent from **Settings → Apps**. For a portable copy, delete the extracted app folder.
- **macOS** — Move Bear Torrent from **Applications** to the Trash.
- **Linux** — Remove Bear Torrent in your software manager. If you installed from the archive, run `bash integration/uninstall.sh` in the extracted folder.

## Safety and privacy

**Bear Torrent does not scan files for malware.** Even a file that matches the torrent exactly can be harmful. Review the file list, deselect anything you don't want and scan unfamiliar files before opening them.

| Risk | What Bear Torrent does |
|---|---|
| Unsafe links | Checks the torrent identifier in a magnet link and keeps only that identifier and supported trackers. Rejects network paths to `.torrent` files to avoid exposing Windows login details. |
| Malformed torrents | Rejects invalid sizes, missing checksums and excessively nested torrent data. |
| Excessive resource use | Limits each torrent to 100,000 files. The 16 MiB size limit applies only to the local `.torrent` file. The files you download can be much larger. |
| Files written outside the download folder | Blocks paths that lead outside the chosen folder and refuses to write through symbolic links in the torrent's paths. |
| Conflicting or deceptive names | Rejects duplicate paths, file and folder conflicts, characters that hide or reorder text and top-level names starting with a dot. On Windows it also blocks reserved device names, drive letters and alternate data streams. |
| Accidental overwrites | Asks before reusing existing files and refuses to overwrite a file larger than the torrent specifies. Resuming can replace parts that fail verification. |
| Files that can run code | Checks file extensions and lists programs, scripts and documents that can carry macros, including `.doc` and `.xls`, first. Warns separately about disguised programs such as `photo.jpg.exe`. |
| Automatic execution | Never opens downloads automatically. Marks files as internet downloads on supported Windows drives and enables quarantine in the macOS app. |
| Corrupted downloads | Checks each downloaded piece against the torrent's checksums. |
| Abusive trackers | Uses up to 50 trackers per torrent to find other people sharing it. Limits HTTP and HTTPS replies to 2 MiB. Trackers cannot request updates more often than once a minute. |
| Requests to the local network | Allows only the standard `/announce` path for local HTTP and HTTPS trackers, including after address lookups and redirects. Other participants can still direct the app to send a BitTorrent greeting to local addresses. |
| IP address exposure | Uses a [VPN by default](#vpn-only) and pauses transfers if it disconnects. Other participants and trackers see the VPN's IP address. If you allow any network, they may see your own. |

## Limits

- Bear Torrent does not scan files for malware.
- Hybrid torrents connect to v1 peers only.
- Web seeds and WebSocket trackers are not used. File selections in magnet links are ignored.
- One torrent may hold at most 100,000 files, and a local `.torrent` file at most 16 MiB.
- On Windows, VPN connections use IPv4 only.

## More information

- [Help, as shown in the app](docs/HELP.md)
- [Building and testing](DEVELOPMENT.md)
- [Changes in each release](https://github.com/xTheBearx/bear-torrent/releases)
- [Report a problem](https://github.com/xTheBearx/bear-torrent/issues/new/choose)

## Licence

Bear Torrent is free software under the [GNU General Public License, version 3](LICENSE). It comes without any warranty. If you distribute the program, you must also offer its source code under the same license.

The modified libraries in `vendor/` retain their Apache 2.0 licenses and the bundled fonts use the SIL Open Font License. [THIRD-PARTY.txt](THIRD-PARTY.txt) holds the licences of everything the program ships from others.
