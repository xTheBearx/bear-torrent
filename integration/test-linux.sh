#!/usr/bin/env bash
# Exercise installation and removal in a temporary desktop profile.
set -eu
cd "$(dirname "$0")/.."
root=$(mktemp -d)
trap 'rm -rf "$root"' EXIT
export HOME="$root/Test User"
export XDG_DATA_HOME="$root/data"
export XDG_CONFIG_HOME="$root/config"
mkdir -p "$HOME" "$XDG_CONFIG_HOME"
unset XDG_CURRENT_DESKTOP DESKTOP_SESSION
printf '%s\n' '#!/bin/sh' \
  'printf "%s\\n" "$#" "$1" > "$HOME/args"' > "$root/mock"
chmod +x "$root/mock"
bash integration/install.sh "$root/mock"
for type in x-scheme-handler/magnet application/x-bittorrent; do
    test "$(xdg-mime query default "$type")" = bear-torrent.desktop
done
link='magnet:?xt=urn:btih:0123456789abcdef0123456789abcdef01234567'
link+='&dn=Bear%20Test'
gio launch "$XDG_DATA_HOME/applications/bear-torrent.desktop" "$link"
for i in {1..50}; do test -s "$HOME/args" && break; sleep .05; done
diff -u <(printf '1\n%s\n' "$link") "$HOME/args"

# Uninstalling removes our files and defaults and leaves other handlers alone.
test -f "$XDG_DATA_HOME/icons/hicolor/256x256/apps/bear-torrent.png"
echo 'text/plain=editor.desktop' >> "$XDG_CONFIG_HOME/mimeapps.list"
bash integration/uninstall.sh
test ! -e "$HOME/.local/bin/bear-torrent"
test ! -e "$XDG_DATA_HOME/applications/bear-torrent.desktop"
test ! -e "$XDG_DATA_HOME/icons/hicolor/256x256/apps/bear-torrent.png"
if grep bear-torrent "$XDG_CONFIG_HOME/mimeapps.list"; then exit 1; fi
grep -qx 'text/plain=editor.desktop' "$XDG_CONFIG_HOME/mimeapps.list"
