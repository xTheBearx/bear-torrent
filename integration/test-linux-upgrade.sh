#!/usr/bin/env bash
# Exercise installation, upgrade and removal in a disposable Linux container.
set -euo pipefail
format=$1
version=$2
platform=$3
app=bear-torrent
previous=$(cat /previous/version)
old=$app-$previous-$platform
new=$app-$version-$platform
work=$(mktemp -d)
cd "$work"
cp "/previous/$old.$format" "/candidate/$new.$format" .

install_and_check() {
  case "$format" in
    deb)
      DEBIAN_FRONTEND=noninteractive apt-get install -yqq "./$1.deb"
      installed=$(dpkg-query -W -f='${Version}' "$app")
      ;;
    rpm)
      dnf install -yq "./$1.rpm"
      installed=$(rpm -q --qf '%{VERSION}' "$app")
      ;;
  esac
  test "$installed" = "$2"
  test -x "/usr/bin/$app"
  test -f "/usr/share/applications/$app.desktop"
  grep -q 'x-scheme-handler/magnet=bear-torrent.desktop' \
    /usr/share/applications/mimeinfo.cache
}

remove_and_check() {
  case "$format" in
    deb) apt-get remove -yqq "$app" ;;
    rpm) dnf remove -yq "$app" ;;
  esac
  test ! -e "/usr/bin/$app"
  test ! -e "/usr/share/applications/$app.desktop"
}

case "$format" in
  deb) apt-get update -qq ;;
  rpm) dnf install -yq tar gzip ;;
  *) exit 2 ;;
esac

install_and_check "$old" "$previous"
before=$(sha256sum "/usr/bin/$app")
install_and_check "$new" "$version"
test "$before" != "$(sha256sum "/usr/bin/$app")"
# Without a screen the program must get as far as looking for one.
(timeout 10 "$app" 2>&1 || true) | tee log
grep -qiE 'display|wayland|compositor' log

# Upgrade the per-user copy before removing the system's desktop utilities.
(
  export HOME="$work/home"
  mkdir -p "$HOME/.config" "$HOME/.local/share/bear-torrent"
  executable="$HOME/.local/bin/$app"
  desktop="$HOME/.local/share/applications/$app.desktop"
  data="$HOME/.local/share/$app/app.ron"
  tar -xzf "/previous/$old.tar.gz"
  tar -xzf "/candidate/$new.tar.gz"
  bash "$old/integration/install.sh" "$app"
  test -x "$executable"
  echo 'saved preferences' > "$data"
  bash "$new/integration/install.sh" "$app"
  test -x "$executable"
  test -f "$desktop"
  expected=$(sha256sum < "$new/$app")
  test "$expected" = "$(sha256sum < "$executable")"
  bash "$new/integration/uninstall.sh"
  test ! -e "$executable"
  test ! -e "$desktop"
  test "$(cat "$data")" = 'saved preferences'
)
remove_and_check
# A fresh install must still work after removal.
install_and_check "$new" "$version"
remove_and_check
