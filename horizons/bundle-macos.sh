#!/bin/sh
# Local development bundle. Distribution signing and notarization are separate.
set -eu
cd "$(dirname "$0")"
profile=debug
case "${1:-}" in
    --release) profile=release ;;
    "") ;;
    *) echo "Usage: $0 [--release]" >&2; exit 2 ;;
esac
if [ "${HORIZONS_EVENTKIT:-1}" = 0 ]; then
    set -- "$@" --no-default-features
fi
cargo build --locked --target-dir target "$@"
contents=target/$profile/Horizons.app/Contents
mkdir -p "$contents/MacOS"
cp "target/$profile/horizons" "$contents/MacOS/Horizons.new"
mv "$contents/MacOS/Horizons.new" "$contents/MacOS/Horizons"
cat > "$contents/Info.plist" <<'PLIST'
<?xml version="1.0" encoding="UTF-8"?>
<plist version="1.0"><dict>
<key>CFBundleIdentifier</key><string>com.woodwm.horizons</string>
<key>CFBundleName</key><string>Horizons</string>
<key>CFBundleExecutable</key><string>Horizons</string>
<key>CFBundlePackageType</key><string>APPL</string>
<key>CFBundleShortVersionString</key><string>0.1.0</string>
<key>CFBundleVersion</key><string>1</string>
<key>NSHighResolutionCapable</key><true/>
</dict></plist>
PLIST
if [ "${HORIZONS_EVENTKIT:-1}" != 0 ]; then
    plutil -insert NSCalendarsFullAccessUsageDescription -string \
        "Horizons reads selected calendars to show availability beside your tasks. It does not change your calendars." \
        "$contents/Info.plist"
fi
codesign --force --sign - "$contents/.."
