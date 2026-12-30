#!/usr/bin/env bash
# Signs a Windows program in place: sign.sh FILE
# The key comes from WINDOWS_CERTIFICATE (a .pfx in base64) and
# WINDOWS_CERTIFICATE_PASSWORD. Without them the file is left unsigned.
set -euo pipefail
file=$1
if [ -z "${WINDOWS_CERTIFICATE:-}" ]; then
  echo "Not signing $(basename "$file"): no key"
  exit 0
fi
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
umask 077
base64 -d <<< "$WINDOWS_CERTIFICATE" > "$work/key.pfx"
printf %s "${WINDOWS_CERTIFICATE_PASSWORD:?is missing}" > "$work/password"
# With a time stamp the signature stays valid after the certificate expires.
for server in \
  http://timestamp.digicert.com \
  http://timestamp.sectigo.com \
  http://timestamp.globalsign.com/tsa/r6advanced1; do
  rm -f "$work/signed"
  if osslsigncode sign -pkcs12 "$work/key.pfx" -readpass "$work/password" \
    -h sha256 -n 'Bear Torrent' -ts "$server" -in "$file" \
    -out "$work/signed" >"$work/log" 2>&1; then
    cat "$work/signed" > "$file"
    echo "Signed $(basename "$file")"
    exit 0
  fi
done
cat "$work/log" >&2
echo "Could not sign $(basename "$file")" >&2
exit 1
