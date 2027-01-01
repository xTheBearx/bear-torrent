#!/usr/bin/env bash
# Sign or verify the exact legacy checksum file for one desktop release.
set -euo pipefail
mode=${1:?Expected sign or verify}
version=${2:?Expected a stable version}
dir=${3:?Expected the package directory}
[[ $mode == sign || $mode == verify ]]
part='(0|[1-9][0-9]*)'
[[ $version =~ ^$part\.$part\.$part$ ]]

umask 077
work=$(mktemp -d)
trap 'rm -rf -- "$work"' EXIT
pin=$(dirname -- "$0")/Bear-Windows.cer
if [[ $mode == sign ]]; then
  : "${WINDOWS_CERTIFICATE:?Missing WINDOWS_CERTIFICATE}"
  : "${WINDOWS_CERTIFICATE_PASSWORD:?Missing WINDOWS_CERTIFICATE_PASSWORD}"
  base64 -d <<< "$WINDOWS_CERTIFICATE" > "$work/key.pfx"
  printf %s "$WINDOWS_CERTIFICATE_PASSWORD" > "$work/password"
  unset WINDOWS_CERTIFICATE WINDOWS_CERTIFICATE_PASSWORD
  pfx=(-in "$work/key.pfx" -passin "file:$work/password")
  openssl pkcs12 "${pfx[@]}" -clcerts -nokeys |
    openssl x509 -outform DER -out "$work/leaf.cer"
  cmp "$pin" "$work/leaf.cer"
fi
openssl x509 -inform DER -in "$pin" -pubkey -noout > "$work/public.pem"
openssl rsa -RSAPublicKey_out -pubin -outform DER -out "$work/pub.der" \
  < "$work/public.pem"
cmp "$work/pub.der" "$(dirname -- "$0")/Bear-Update.der"

packages=(
  bear-torrent-"$version"-windows-{x64,arm64}{-setup.exe,.zip}
  bear-torrent-"$version"-linux-{x64,arm64}.{deb,rpm,tar.gz}
  "bear-torrent-$version-macos.dmg"
)
(
  cd "$dir"
  for name in "${packages[@]}"; do
    [[ -f $name && -s $name && ! -L $name ]] || {
      echo "Missing or invalid package $name" >&2
      exit 1
    }
  done
  sha256sum "${packages[@]}"
) > "$work/expected"
if [[ $mode == sign ]]; then
  # Keep the decrypted key in the pipe, never in the artifact directory.
  openssl pkcs12 "${pfx[@]}" -nocerts -nodes |
    openssl dgst -sha256 -sign /dev/stdin -out "$work/sig" "$work/expected"
  openssl dgst -sha256 -verify "$work/public.pem" \
    -signature "$work/sig" "$work/expected"
  cp "$work/expected" "$dir/SHA256SUMS"
  cp "$work/sig" "$dir/SHA256SUMS.sig"
else
  cmp "$work/expected" "$dir/SHA256SUMS"
  openssl dgst -sha256 -verify "$work/public.pem" \
    -signature "$dir/SHA256SUMS.sig" "$dir/SHA256SUMS"
fi
