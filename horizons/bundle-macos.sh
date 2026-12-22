#!/bin/sh
# Local development bundle. Distribution signing and notarization are separate.
set -eu
if [ "${HORIZONS_EVENTKIT+x}" ]; then
    echo "Use BEARING_EVENTKIT instead of HORIZONS_EVENTKIT" >&2
    exit 1
fi
cd "$(dirname "$0")"
profile=debug
case "${1:-}" in
    --release) profile=release ;;
    "") ;;
    *) echo "Usage: $0 [--release]" >&2; exit 2 ;;
esac
if [ "${BEARING_EVENTKIT:-1}" = 0 ]; then
    set -- "$@" --no-default-features
fi
cargo build --locked --target-dir target -p bearing -p bearing-cli "$@"
contents=target/$profile/Bearing.app/Contents
mkdir -p "$contents/MacOS" "$contents/Resources"
cp assets/icons/Bearing.icns "$contents/Resources/Bearing.icns"
cp "target/$profile/bearing-desktop" "$contents/MacOS/Bearing.new"
mv "$contents/MacOS/Bearing.new" "$contents/MacOS/Bearing"
cp "target/$profile/bearing" "$contents/MacOS/bearing-cli.new"
mv "$contents/MacOS/bearing-cli.new" "$contents/MacOS/bearing-cli"
codesign --force --sign - "$contents/MacOS/bearing-cli"
version=$(awk -F'"' '/^version *=/ { print $2; exit }' Cargo.toml)
test -n "$version"
cat > "$contents/Info.plist" <<'PLIST'
<?xml version="1.0" encoding="UTF-8"?>
<plist version="1.0"><dict>
<key>CFBundleIdentifier</key><string>com.woodwm.horizons</string>
<key>CFBundleName</key><string>Bearing</string>
<key>CFBundleExecutable</key><string>Bearing</string>
<key>CFBundleIconFile</key><string>Bearing.icns</string>
<key>CFBundlePackageType</key><string>APPL</string>
<key>CFBundleVersion</key><string>1</string>
<key>NSHighResolutionCapable</key><true/>
</dict></plist>
PLIST
plutil -insert CFBundleShortVersionString -string "${version%%[-+]*}" "$contents/Info.plist"
if [ "${BEARING_EVENTKIT:-1}" != 0 ]; then
    plutil -insert NSCalendarsFullAccessUsageDescription -string \
        "Bearing reads selected calendars to show availability beside your tasks. It does not change your calendars." \
        "$contents/Info.plist"
fi
codesign --force --sign - "$contents/.."
