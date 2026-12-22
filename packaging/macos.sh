#!/bin/sh
# Builds target/Lichtwerk.app, signed for this computer only.
set -eu
cd "$(dirname "$0")/.."
cargo build --release -p lichtwerk-app
version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
app=target/Lichtwerk.app/Contents
mkdir -p "$app/MacOS" "$app/Resources"
cp target/release/lichtwerk-app "$app/MacOS/"
cp assets/Lichtwerk.icns assets/Manrope-OFL.txt LICENSE "$app/Resources/"
cat > "$app/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
<key>CFBundleName</key><string>Lichtwerk</string>
<key>CFBundleIdentifier</key><string>org.lichtwerk.app</string>
<key>CFBundleExecutable</key><string>lichtwerk-app</string>
<key>CFBundleIconFile</key><string>Lichtwerk</string>
<key>CFBundleShortVersionString</key><string>$version</string>
<key>CFBundleVersion</key><string>$version</string>
<key>CFBundlePackageType</key><string>APPL</string>
<key>NSLocalNetworkUsageDescription</key><string>Lichtwerk sends to your lights, and finds lighting desks and music programs in your network.</string>
<key>NSBonjourServices</key><array><string>_os2l._tcp</string></array>
<key>NSHighResolutionCapable</key><true/>
</dict></plist>
PLIST
codesign --force --sign - target/Lichtwerk.app
echo "Built target/Lichtwerk.app"
