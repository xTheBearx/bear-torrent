#!/usr/bin/env bash
# Install Bear Torrent and register desktop handlers for the current user.
set -eu
cd "$(dirname "$0")/.."
binary=${1:-target/release/bear-torrent}
test -x "$binary" || {
  echo "Build with cargo build --release --locked first" >&2
  exit 1
}
command -v xdg-mime >/dev/null || {
  echo "Install xdg-utils first" >&2
  exit 1
}
app="$HOME/.local/bin/bear-torrent"
apps="${XDG_DATA_HOME:-$HOME/.local/share}/applications"
case "$app" in
  *['"$`%\']*|*$'\n'*)
    echo 'Unsupported home directory character' >&2
    exit 1
    ;;
esac
install -Dm755 "$binary" "$app"
icons="${XDG_DATA_HOME:-$HOME/.local/share}/icons/hicolor/256x256/apps"
install -Dm644 packaging/bear-torrent.png "$icons/bear-torrent.png"
mkdir -p "$apps"
cat > "$apps/bear-torrent.desktop" <<DESKTOP
[Desktop Entry]
Type=Application
Name=Bear Torrent
Exec="$app" %u
Icon=bear-torrent
StartupWMClass=bear-torrent
Terminal=false
Categories=Network;FileTransfer;P2P;
MimeType=x-scheme-handler/magnet;application/x-bittorrent;
DESKTOP
if command -v update-desktop-database >/dev/null; then
  update-desktop-database "$apps"
fi
xdg-mime default bear-torrent.desktop x-scheme-handler/magnet
xdg-mime default bear-torrent.desktop application/x-bittorrent
