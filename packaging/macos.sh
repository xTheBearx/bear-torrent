#!/usr/bin/env bash
# Builds a disk image for Intel and Apple Macs.
# macos.sh VERSION X64_BINARY ARM64_BINARY OUTPUT_FOLDER
# Runs on macOS only.
set -euo pipefail
umask 022
version=$1 x64=$2 arm64=$3 output=$(cd "$4" && pwd)
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
app="$work/image/Bear Torrent.app/Contents"
mkdir -p "$app/MacOS" "$app/Resources"
lipo -create "$x64" "$arm64" -output "$app/MacOS/bear-torrent"
strip -x "$app/MacOS/bear-torrent"
cd "$(dirname "$0")/.."
cp packaging/bear-torrent.icns "$app/Resources/"
cp LICENSE THIRD-PARTY.txt assets/fonts/OFL-*.txt "$app/Resources/"
sed "s/@VERSION@/$version/" packaging/Info.plist > "$app/Info.plist"
plutil -lint "$app/Info.plist"
# Use "-" for ad hoc signing without an Apple developer account.
codesign --force --sign - "$work/image/Bear Torrent.app"
codesign --verify --strict "$work/image/Bear Torrent.app"
ln -s /Applications "$work/image/Applications"
hdiutil create -quiet -fs HFS+ -format UDZO -volname "Bear Torrent" \
  -srcfolder "$work/image" "$output/bear-torrent-$version-macos.dmg"
