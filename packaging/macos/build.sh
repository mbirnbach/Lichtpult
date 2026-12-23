#!/bin/sh
# Builds target/Lichtwerk.app.
#
#   sh packaging/macos/build.sh             for this Mac only, quickly
#   sh packaging/macos/build.sh universal   for Intel and Apple silicon
#
# SIGN is the name of a signing certificate ("Developer ID Application: ...").
# Without it, the app runs on this Mac only.
set -eu
cd "$(dirname "$0")/../.."
# Also for the C and C++ parts. The first macOS for Apple silicon.
export MACOSX_DEPLOYMENT_TARGET=11.0
version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
app=target/Lichtwerk.app/Contents
rm -rf target/Lichtwerk.app
mkdir -p "$app/MacOS" "$app/Resources"

if [ "${1:-}" = universal ]; then
    for t in aarch64-apple-darwin x86_64-apple-darwin; do
        cargo build --release --locked -p lichtwerk-app --target $t
    done
    lipo -create -output "$app/MacOS/lichtwerk-app" \
        target/aarch64-apple-darwin/release/lichtwerk-app target/x86_64-apple-darwin/release/lichtwerk-app
else
    cargo build --release --locked -p lichtwerk-app
    cp target/release/lichtwerk-app "$app/MacOS/"
fi
strip -x "$app/MacOS/lichtwerk-app"
cp assets/Lichtwerk.icns assets/Manrope-OFL.txt LICENSE "$app/Resources/"
python3 packaging/licenses.py "$app/Resources/Third-party licenses.txt"
cat > "$app/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
<key>CFBundleDevelopmentRegion</key><string>en</string>
<key>CFBundleLocalizations</key><array><string>en</string><string>de</string></array>
<key>CFBundleName</key><string>Lichtwerk</string>
<key>CFBundleIdentifier</key><string>org.lichtwerk.app</string>
<key>CFBundleExecutable</key><string>lichtwerk-app</string>
<key>CFBundleIconFile</key><string>Lichtwerk</string>
<key>CFBundleShortVersionString</key><string>$version</string>
<key>CFBundleVersion</key><string>$version</string>
<key>CFBundlePackageType</key><string>APPL</string>
<key>LSMinimumSystemVersion</key><string>$MACOSX_DEPLOYMENT_TARGET</string>
<key>LSApplicationCategoryType</key><string>public.app-category.music</string>
<key>NSLocalNetworkUsageDescription</key><string>Lichtwerk sends to your lights, and finds lighting desks and music programs in your network.</string>
<key>NSBonjourServices</key><array><string>_os2l._tcp</string></array>
<key>NSHighResolutionCapable</key><true/>
</dict></plist>
PLIST
if [ -n "${SIGN:-}" ]; then
    # The hardened runtime and the time stamp are what Apple asks for.
    codesign --force --options runtime --timestamp --sign "$SIGN" target/Lichtwerk.app
else
    codesign --force --sign - target/Lichtwerk.app
fi
codesign --verify --strict target/Lichtwerk.app
echo "Built target/Lichtwerk.app $version ($(lipo -archs "$app/MacOS/lichtwerk-app"))"
