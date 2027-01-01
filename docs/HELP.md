# Bear Torrent help

The program shows this file under **Help**. Each `##` heading is a topic.

## Start here

The things people do most.

### Keys and mouse

| To | Do this |
|---|---|
| Add a magnet link | `Ctrl+L`, paste, `Enter` |
| Open a .torrent file | `Ctrl+O`, or drop it on the window |
| Pause or resume | select the download, then `Space` |
| See a download's details | double-click it |
| Find a download | `Ctrl+F` |
| Go back to the list | `Esc` |
| Make the window larger or smaller | `Ctrl` and the mouse wheel; over the help text, only that text |

### Download something

1. Connect your VPN. Without one nothing downloads.
2. Click a magnet link in your browser, or add a link or a .torrent file.
3. Choose **Review torrent**, untick what you do not want, then
   **Start download**.
4. When it is done, choose **Open folder**.

## Adding a torrent

Paste a magnet link into **Torrent**, choose a file with **Browse…**, or drop
the file on the window. **Save to** is where the files go; **Change…** picks
another folder.

**Review torrent** gets the list of files. For a magnet link, Bear Torrent asks
trackers and other people for it. Check the size, the free space and the
warnings, then choose **Start download**. Nothing is saved before that.

### Files you already have

Choose the folder that holds them. If they belong to the same torrent, say so
on the review page and choose **Resume download**. They are checked, and parts
that do not match are replaced.

### Sharing

Others can receive pieces from you while you download. To go on sharing after
it is done, tick **Keep seeding after completion** before the review. It is off
by default.

## Your downloads

- Click a column title to sort, or choose **View**, **Sort by name** and the
  like. Type in **Filter** to show only some; `Esc` empties it.
- With `Tab` you can reach a column title, or the edge of a column, which the
  arrow keys move.
- `Ctrl` or `Shift` with a click selects several. **Pause** also works while a
  download waits for the VPN or checks its files.
- **Remove from list** keeps the files on your computer.
- Right-click a download for what can be done with it.
- The list is kept. Next time, files are checked and downloads go on.

Speed limits for all downloads together are under **Settings**, **Speed**.

## VPN and network

**Only a VPN** is the default: nothing connects without one, and downloads wait
while it is off. Click **VPN on** or **VPN off** at the bottom to change it.

- **Only a VPN** waits for a VPN. Downloads you paused stay paused.
- A connection chosen by name is for a VPN that Bear Torrent does not detect.
- **Any network, even without a VPN** shows your own IP address to other
  people and trackers.

A VPN extension in your browser covers only the browser. A VPN on your router
is not detected.

## Browser setup

Click a magnet link and choose **Bear Torrent**. To make it the app that opens
them, choose **Settings**, **Default torrent app…**, then
**Make this the default torrent app**.

If Firefox keeps opening another app, go to its **Settings**, **General**,
**Applications**, search for magnet and change the action.

## Safety

Bear Torrent does **not** scan for malware. A file that matches its torrent can
still be harmful: look through the list and scan files you do not know.

- Files that can run code, older Office documents among them, are listed
  first, with a warning for disguised ones.
- Nothing is written outside the folder you chose.
- Files already there are replaced only after you agree.
- Nothing downloaded is opened by itself.

## Updates and problems

**Help**, **About Bear Torrent** shows your version and processor architecture.
**Signing details** shows the expected publisher, xTheBearx. **Copy fingerprint**
copies the SHA-256 fingerprint of the certificate used to sign release checksums
and Windows installers.

**Help**, **Check for updates…** contacts GitHub only when you ask, through the
connection you chose for transfers. **Release notes** opens that version on
GitHub in your browser, which uses its own network settings. Copies installed
without a setup or package can use that page for manual downloads.

Before installing, Bear Torrent checks the publisher's signature on the release
checksums and compares the download with its checksum. If a check fails, the
update stops. Check your chosen connection and try again later. You can cancel
until installation starts. On restart, saved active transfers resume and paused
ones stay paused.

**Help**, **Open diagnostics folder** shows the log. It holds times, operations
and kinds of error, never names, paths, links or addresses. The folder also
holds your settings and list, so share only the lines that matter.

- **No peers for a long time:** nobody may be sharing the torrent now.
- **The downloaded files are no longer in the folder:** connect the drive or
  put them back, then choose **Try again**. It downloads them anew if they are
  still not there.
- **A download is missing after a restart:** check that its drive is connected,
  then open Bear Torrent again.
- **The list cannot be saved:** it is tried again while the app is open.

## All keys

| Command | Keys |
|---|---|
| Open torrent file | `Ctrl+O` |
| Add magnet link | `Ctrl+L` |
| Quit | `Ctrl+Q` |
| Show details | `Enter` |
| Pause or resume | `Space` |
| Remove from list | `Delete` |
| Select all | `Ctrl+A` |
| Filter, or search the help | `Ctrl+F` |
| Back | `Alt+Left` |
| Forward | `Alt+Right` |
| Downloads | `Ctrl+1` |
| Add torrent | `Ctrl+2` |
| Help | `Ctrl+3` |
| How to use Bear Torrent | `F1` |
| Settings | `Ctrl+,` |
| Larger | `Ctrl++` |
| Smaller | `Ctrl+-` |
| 100 % | `Ctrl+0` |
| Back to the list | `Esc` |
