#!/usr/bin/env bash
# Builds a .deb, an .rpm and a .tar.gz for the binary's processor.
# linux.sh VERSION BINARY OUTPUT_FOLDER
set -euo pipefail
umask 022
version=$1 binary=$(realpath "$2") output=$(realpath "$3")
cd "$(dirname "$0")/.."
case "$(objdump -f "$binary")" in
  *x86-64*) arch=x64 deb=amd64 rpm=x86_64 ;;
  *aarch64*) arch=arm64 deb=arm64 rpm=aarch64 ;;
  *) echo "Unknown processor" >&2; exit 1 ;;
esac
name="bear-torrent-$version-linux-$arch"
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
root="$work/root" doc="$work/root/usr/share/doc/bear-torrent"

install -Dm755 "$binary" "$root/usr/bin/bear-torrent"
"${STRIP:-strip}" "$root/usr/bin/bear-torrent"
install -Dm644 packaging/bear-torrent.png \
  "$root/usr/share/icons/hicolor/256x256/apps/bear-torrent.png"
install -Dm644 packaging/bear-torrent.desktop \
  "$root/usr/share/applications/bear-torrent.desktop"
install -Dm644 README.md "$doc/README.md"
# Debian expects this name.
install -Dm644 LICENSE "$doc/copyright"
install -Dm644 -t "$doc" THIRD-PARTY.txt assets/fonts/OFL-*.txt

# The newest C library features the program uses decide where it can run.
glibc=$(objdump -T "$binary" | grep -oP 'GLIBC_\K[0-9.]+' | sort -V | tail -1)
summary='Small desktop BitTorrent client'

mkdir "$root/DEBIAN"
cat > "$root/DEBIAN/control" <<CONTROL
Package: bear-torrent
Version: $version
Architecture: $deb
Maintainer: Bear Torrent <noreply@github.com>
Installed-Size: $(du -sk --exclude=DEBIAN "$root" | cut -f1)
Section: net
Priority: optional
Depends: libc6 (>= $glibc), libgcc-s1, desktop-file-utils, libegl1, libgl1, \
libwayland-client0, libwayland-cursor0, libwayland-egl1, libx11-6, \
libx11-xcb1, libxcb1, libxcursor1, libxi6, libxkbcommon0, \
libxkbcommon-x11-0, libxrandr2, xdg-utils
Recommends: xdg-desktop-portal
Description: $summary
 Opens magnet links and .torrent files, shows what they contain before
 saving anything, and blocks harmful links and torrents.
CONTROL
dpkg-deb --root-owner-group -Zxz --build "$root" "$output/$name.deb"
rm -r "$root/DEBIAN"

# RPM finds the C library itself. The rest is loaded while running.
cat > "$work/bear-torrent.spec" <<SPEC
Name: bear-torrent
Version: $version
Release: 1
Summary: $summary
License: GPL-3.0-only
Requires: libEGL.so.1()(64bit), libGL.so.1()(64bit)
Requires: libwayland-client.so.0()(64bit), libwayland-cursor.so.0()(64bit), \
libwayland-egl.so.1()(64bit)
Requires: libX11.so.6()(64bit), libX11-xcb.so.1()(64bit), \
libxcb.so.1()(64bit), libXcursor.so.1()(64bit)
Requires: libXi.so.6()(64bit), libXrandr.so.2()(64bit)
Requires: libxkbcommon.so.0()(64bit), libxkbcommon-x11.so.0()(64bit), \
desktop-file-utils, xdg-utils
Recommends: xdg-desktop-portal

%description
Opens magnet links and .torrent files, shows what they contain before
saving anything, and blocks harmful links and torrents.

%install
cp -a $root/. %{buildroot}/

%files
/usr/bin/bear-torrent
/usr/share/applications/bear-torrent.desktop
/usr/share/icons/hicolor/256x256/apps/bear-torrent.png
%license /usr/share/doc/bear-torrent/copyright
%doc /usr/share/doc/bear-torrent/README.md
%license /usr/share/doc/bear-torrent/THIRD-PARTY.txt
%doc /usr/share/doc/bear-torrent/OFL-*.txt
%dir /usr/share/doc/bear-torrent
SPEC
rpmbuild --quiet -bb --target "$rpm" --define "_topdir $work/rpm" \
  --define '_build_id_links none' --define 'debug_package %{nil}' \
  --define '_binary_payload w19.zstdio' "$work/bear-torrent.spec"
cp "$work"/rpm/RPMS/$rpm/*.rpm "$output/$name.rpm"

mkdir -p "$work/$name/integration" "$work/$name/assets/fonts" \
  "$work/$name/packaging"
cp README.md LICENSE THIRD-PARTY.txt "$work/$name/"
cp packaging/bear-torrent.png "$work/$name/packaging/"
cp assets/fonts/OFL-*.txt "$work/$name/assets/fonts/"
cp integration/{install,uninstall}.sh "$work/$name/integration/"
cp "$root/usr/bin/bear-torrent" "$work/$name/"
tar -C "$work" -czf "$output/$name.tar.gz" "$name"
