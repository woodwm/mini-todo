#!/usr/bin/env bash
# Run only on a trusted release runner, after checking the package manifest.
set -euo pipefail
key_file=${1:?provide the pinned public key file}
manifest=${2:?provide the checksum manifest}
key=$(tr -d '\r\n' < "$key_file")
if [[ -z "$key" && -z "${BEARING_UPDATE_SIGNING_KEY:-}" ]]; then
  echo "No update key pinned. Publishing checksums without a signature."
  exit 0
fi
[[ "$key" =~ ^[0-9a-f]{64}$ ]] || { echo "Invalid update public key" >&2; exit 1; }
: "${BEARING_UPDATE_SIGNING_KEY:?Missing Ed25519 release signing key}"
test -s "$manifest"
# Keep the PEM in memory. Only the public key and signature go to disk.
public=$(mktemp)
trap 'rm -f "$public"' EXIT
openssl pkey -in <(printf '%s\n' "$BEARING_UPDATE_SIGNING_KEY") -pubout -outform DER -out "$public"
# Ed25519 SubjectPublicKeyInfo prefix followed by the raw 32-byte key.
[[ "$(od -An -v -tx1 "$public" | tr -d ' \n')" == "302a300506032b6570032100$key" ]] || {
  echo "Release key does not match the pinned Ed25519 public key" >&2
  exit 1
}
openssl pkeyutl -sign -rawin -inkey <(printf '%s\n' "$BEARING_UPDATE_SIGNING_KEY") \
  -in "$manifest" -out "$manifest.sig"
openssl pkeyutl -verify -rawin -pubin -keyform DER -inkey "$public" \
  -in "$manifest" -sigfile "$manifest.sig"
