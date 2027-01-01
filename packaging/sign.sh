#!/usr/bin/env bash
# Sign a Windows executable and verify it against the shared Bear certificate.
# A preview can omit both secrets. Set WIN_SIGN_REQUIRED=1 for releases.
set -euo pipefail
file=${1:?Expected a Windows executable}
if [[ -z ${WINDOWS_CERTIFICATE:-} && -z ${WINDOWS_CERTIFICATE_PASSWORD:-} &&
      ${WIN_SIGN_REQUIRED:-0} == 0 ]]; then
  echo "Skipping signing for unsigned preview"
  exit 0
fi
: "${WINDOWS_CERTIFICATE:?Missing WINDOWS_CERTIFICATE}"
: "${WINDOWS_CERTIFICATE_PASSWORD:?Missing WINDOWS_CERTIFICATE_PASSWORD}"

umask 077
work=$(mktemp -d)
trap 'rm -rf -- "$work"' EXIT
base64 -d <<< "$WINDOWS_CERTIFICATE" > "$work/key.pfx"
printf %s "$WINDOWS_CERTIFICATE_PASSWORD" > "$work/password"
unset WINDOWS_CERTIFICATE WINDOWS_CERTIFICATE_PASSWORD

# Reject a different key before contacting a timestamp server.
pin=$(dirname -- "$0")/Bear-Windows.cer
openssl pkcs12 -in "$work/key.pfx" -passin "file:$work/password" \
  -clcerts -nokeys | openssl x509 -outform DER -out "$work/leaf.cer"
if ! cmp -s "$work/leaf.cer" "$pin"; then
  echo "Signing certificate does not match Bear-Windows.cer" >&2
  exit 1
fi
openssl x509 -inform DER -in "$pin" -out "$work/pin.pem"
hash=$(sha256sum < "$pin" | cut -d ' ' -f1)

# Require an RFC 3161 timestamp. Never fall back to an untimestamped signature.
for server in \
  http://timestamp.digicert.com \
  http://timestamp.sectigo.com \
  http://timestamp.globalsign.com/tsa/r6advanced1; do
  rm -f "$work/signed"
  if osslsigncode sign -pkcs12 "$work/key.pfx" -readpass "$work/password" \
    -h sha256 -n 'Bear Torrent' -ts "$server" -in "$file" \
    -out "$work/signed" >"$work/log" 2>&1; then
    osslsigncode verify -CAfile "$work/pin.pem" \
      -require-leaf-hash "sha256:$hash" -in "$work/signed"
    # Replace the input atomically, even when TMPDIR is on another volume.
    output=$(mktemp -- "$file.XXXXXX")
    trap 'rm -rf -- "$work"; rm -f -- "$output"' EXIT
    cp -- "$work/signed" "$output"
    chmod --reference="$file" "$output"
    mv -f -- "$output" "$file"
    echo "Signed $(basename "$file")"
    exit 0
  fi
done
cat "$work/log" >&2
echo "Could not sign $(basename "$file")" >&2
exit 1
