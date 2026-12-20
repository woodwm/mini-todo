#!/usr/bin/env bash
# Package the already tested binaries without rebuilding or changing their signatures.
set -euo pipefail
src=${1:?release directory required}
dist=${2:?output directory required}
app=Bearing.app
exe=$app/Contents/MacOS/Bearing
cli=$app/Contents/MacOS/bearing-cli
codesign --verify --deep --strict "$src/$app"
for binary in "$src/$exe" "$src/$cli"; do
  test -x "$binary"
  test "$(lipo -archs "$binary")" = arm64
done

work=$(mktemp -d "${TMPDIR:-/tmp}/bearing-dmg.XXXXXX")
mounted=false
cleanup() {
  if $mounted; then hdiutil detach "$work/mount" || return; fi
  rm -rf "$work"
}
trap cleanup EXIT
mkdir -p "$work/root" "$work/mount" "$dist"
ditto "$src/$app" "$work/root/$app"
ln -s /Applications "$work/root/Applications"
size=$(( $(du -sm "$work/root" | cut -f1) * 2 + 64 ))
dmg="$work/Bearing.dmg"
hdiutil create -volname Bearing -srcfolder "$work/root" -size "${size}m" -fs HFS+ -format UDZO "$dmg"
hdiutil verify "$dmg"
hdiutil attach -readonly -nobrowse -noautoopen -mountpoint "$work/mount" "$dmg"
mounted=true
test "$(readlink "$work/mount/Applications")" = /Applications
codesign --verify --deep --strict "$work/mount/$app"
cmp "$src/$exe" "$work/mount/$exe"
cmp "$src/$cli" "$work/mount/$cli"
"$work/mount/$cli" --version
hdiutil detach "$work/mount"
mounted=false

mv "$dmg" "$dist/"
