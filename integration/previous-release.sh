#!/usr/bin/env bash
# Download only the previous release fixtures pinned for this native runner.
set -euo pipefail
platform=$1
folder=$2
version=0.6.0
base=https://github.com/xTheBearx/bear-torrent/releases/download
mkdir -p "$folder"

fetch() {
  local name="bear-torrent-$version-$platform.$1"
  local file="$folder/$name" digest
  curl --fail --silent --show-error --location --proto '=https' --retry 3 \
    -o "$file" "$base/v$version/$name"
  digest=$(shasum -a 256 < "$file")
  if [[ ${digest%% *} != "$2" ]]; then
    echo "Unexpected SHA-256 for $name" >&2
    exit 1
  fi
}

case "$platform" in
  linux-x64)
    fetch deb \
      3a4734d3fe605cf0da97e9c24e3cc9d6fcef00892929b79bf868a7311ce3699a
    fetch rpm \
      5aefe95cd8b4f1c386d3c2146d0e3c0246f78700082e5b821443bdd9573c7f0f
    fetch tar.gz \
      ba4b7f80ec7c73d9bd4d6d068496e1e77b4a7b30323ab6af0685d3e6f414fb3e
    ;;
  linux-arm64)
    fetch deb \
      b5ff15e4484d758900917ef5945fa0c399c8f82f0e1396275344589d45304902
    fetch rpm \
      d8e3066660dcd9c38bc418e54fe6b05ff6f2955d0ba88961fc07e83bef435cfd
    fetch tar.gz \
      29bb65227634080ab4e9e8d0d6f7d0de8ee5ff86d4b2eb6ec38d30c19dc476e9
    ;;
  macos)
    fetch dmg \
      a9e064f259c8c3bbd70c0d8bb8dcda6d34deb769552c7db449e5613f43b61fa0
    ;;
  *) exit 2 ;;
esac
echo "$version" > "$folder/version"
