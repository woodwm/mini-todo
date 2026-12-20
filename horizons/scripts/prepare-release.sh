#!/usr/bin/env bash
# Run on Ubuntu after the platform builds have passed. Never execute an artifact here.
set -euo pipefail
cd "$(dirname "$0")/.."
version=$(cargo metadata --locked --no-deps --format-version 1 | jq -er '.packages[] | select(.name == "bearing").version')
cli=$(cargo metadata --locked --no-deps --format-version 1 | jq -er '.packages[] | select(.name == "bearing-cli").version')
[[ "$version" == "$cli" ]] || { echo "Desktop and CLI versions differ" >&2; exit 1; }
src=${1:?provide downloaded artifact directory}
dest=${2:?provide output directory}
mkdir "$dest"
(
  cd "$src"
  sha256sum --check SHA256SUMS
  unzip -tq bearing-windows-x86_64.zip
  unzip -Z1 bearing-windows-x86_64.zip | grep -Fx bearing-desktop.exe
  unzip -Z1 bearing-windows-x86_64.zip | grep -Fx bearing.exe
  test -s Bearing.dmg
  test "$(tar -tzf bearing-cli-macos-arm64.tar.gz)" = bearing
)
cp "$src/bearing-windows-x86_64.zip" "$dest/bearing-$version-windows-x86_64.zip"
cp "$src/Bearing.dmg" "$dest/Bearing-$version.dmg"
cp "$src/bearing-cli-macos-arm64.tar.gz" "$dest/bearing-cli-$version-macos-arm64.tar.gz"
for ext in deb rpm tar.gz; do
  cp "$src/bearing-$version-ubuntu-24.04-x86_64.$ext" "$dest/bearing-$version-linux-x86_64.$ext"
done
(
  cd "$dest"
  sha256sum Bearing-*.dmg bearing-* > SHA256SUMS.txt
  sha256sum --check SHA256SUMS.txt
)
