#!/bin/sh
# Puts target/Lichtpult.app into a disk image in target/dist.
#
# SIGN     the name of a signing certificate, as for build.sh
# NOTARY   arguments for `xcrun notarytool` that say who we are. With them, Apple
#          checks the app and the image, so they open without a warning.
#
# Needs dmgbuild: pip install dmgbuild==1.6.5
set -eu
cd "$(dirname "$0")/../.."
version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
kind=$(lipo -archs target/Lichtpult.app/Contents/MacOS/lichtpult-app | sed 's/.* .*/universal/')
dmg="target/dist/Lichtpult-$version-macos-$kind.dmg"
mkdir -p target/dist
rm -f "$dmg"

notarize() {
    # Also exits with 0 when Apple says no, so its answer is read.
    # shellcheck disable=SC2086
    xcrun notarytool submit "$1" $NOTARY --wait --timeout 30m --output-format json > target/notary.json
    cat target/notary.json; echo
    if ! grep -q '"status" *: *"Accepted"' target/notary.json; then
        id=$(sed -n 's/.*"id" *: *"\([^"]*\)".*/\1/p' target/notary.json | head -1)
        # shellcheck disable=SC2086
        xcrun notarytool log "$id" $NOTARY
        exit 1
    fi
}

# The app gets its own ticket, so it also opens without internet once copied.
if [ -n "${NOTARY:-}" ]; then
    ditto -c -k --keepParent target/Lichtpult.app target/notary.zip
    notarize target/notary.zip
    xcrun stapler staple target/Lichtpult.app
fi
python3 -m dmgbuild -s packaging/macos/dmg.py Lichtpult "$dmg"
if [ -n "${SIGN:-}" ]; then
    codesign --force --timestamp --sign "$SIGN" "$dmg"
fi
if [ -n "${NOTARY:-}" ]; then
    notarize "$dmg"
    xcrun stapler staple "$dmg"
    spctl --assess --type open --context context:primary-signature --verbose "$dmg"
fi
echo "Built $dmg"
