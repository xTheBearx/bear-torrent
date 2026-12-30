#!/usr/bin/env bash
# Removes what install.sh added. Downloads and settings are kept.
set -eu
data="${XDG_DATA_HOME:-$HOME/.local/share}"
config="${XDG_CONFIG_HOME:-$HOME/.config}"
apps="$data/applications"
rm -f "$HOME/.local/bin/bear-torrent" "$apps/bear-torrent.desktop" \
  "$data/icons/hicolor/256x256/apps/bear-torrent.png"
for list in "$config/mimeapps.list" "$apps/mimeapps.list"; do
  if test -f "$list"; then
    # Drop only our entry, then the key if nothing else is left on it.
    sed -i --follow-symlinks -E \
      -e '/^(x-scheme-handler\/magnet|application\/x-bittorrent)=/{
        s/([=;])bear-torrent\.desktop(;|$)/\1/
        /=$/d
      }' "$list"
  fi
done
if command -v update-desktop-database >/dev/null && test -d "$apps"; then
  update-desktop-database "$apps"
fi
echo "Bear Torrent removed. Downloads and settings were kept."
