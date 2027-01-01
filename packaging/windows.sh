#!/usr/bin/env bash
# Builds the Windows ZIP and installer. See sign.sh for optional signing.
# windows.sh VERSION BINARY x64|arm64 OUTPUT_FOLDER
# Needs nsis, osslsigncode and zip. Run on Linux, isolated from third-party
# code, because this script can see the signing key.
set -euo pipefail
version=$1 binary=$(realpath "$2") arch=$3 output=$(realpath "$4")
cd "$(dirname "$0")/.."
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
name="bear-torrent-$version-windows-$arch"
mkdir -p "$work/$name/integration" "$work/$name/assets/fonts"
cp "$binary" "$work/$name/bear-torrent.exe"
bash packaging/sign.sh "$work/$name/bear-torrent.exe"
cp README.md LICENSE THIRD-PARTY.txt "$work/$name/"
cp assets/fonts/OFL-*.txt "$work/$name/assets/fonts/"
cp integration/{install,uninstall}.ps1 "$work/$name/integration/"
rm -f "$output/$name.zip"
(cd "$work" && zip -qr "$output/$name.zip" "$name")

digest=$(sha256sum < "$work/$name/bear-torrent.exe" | cut -d " " -f1)
makensis -V2 -WX "-DVERSION=$version" "-DARCH=$arch" \
  "-DBINARY_SHA256=$digest" \
  "-DBINARY=$work/$name/bear-torrent.exe" \
  "-DSIGN=$PWD/packaging/sign.sh" "-DOUTPUT=$output/$name-setup.exe" \
  packaging/windows.nsi
bash packaging/sign.sh "$output/$name-setup.exe"
