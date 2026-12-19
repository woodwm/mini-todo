#!/bin/sh
# Local development bundle. Distribution signing and notarization are separate.
set -eu
cd "$(dirname "$0")"
cargo build --locked --target-dir target
contents=target/debug/Horizons.app/Contents
mkdir -p "$contents/MacOS"
cp target/debug/horizons "$contents/MacOS/Horizons.new"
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
codesign --force --sign - "$contents/.."
