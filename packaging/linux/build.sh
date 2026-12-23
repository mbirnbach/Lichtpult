#!/bin/sh
# Builds the packages for Linux in target/dist:
#
#   sh packaging/linux/build.sh deb appimage flatpak
#
# deb needs dpkg-dev, appimage needs APPIMAGETOOL (path of the program) and
# APPIMAGE_RUNTIME (path of its runtime), flatpak needs flatpak-builder and flathub.
#
# The packages run on systems with the same or a newer glibc than this one.
set -eu
cd "$(dirname "$0")/../.."
version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
id=org.lichtwerk.app
here=packaging/linux
dist=$PWD/target/dist
stage=$PWD/target/stage
mkdir -p "$dist"
rm -rf "$stage"

cargo build --release --locked -p lichtwerk-app -p lichtwerk-cli

# What all three have in common.
usr=$stage/common/usr
install -Dsm755 target/release/lichtwerk-app "$usr/bin/lichtwerk-app"
install -Dsm755 target/release/lichtwerk "$usr/bin/lichtwerk"
install -Dm644 $here/$id.desktop "$usr/share/applications/$id.desktop"
install -Dm644 assets/icon.png "$usr/share/icons/hicolor/512x512/apps/$id.png"
install -Dm644 assets/icon.svg "$usr/share/icons/hicolor/scalable/apps/$id.svg"
mkdir -p "$usr/share/metainfo" "$usr/share/doc/lichtwerk"
sed "s/@VERSION@/$version/; s/@DATE@/$(date -u +%F)/" $here/$id.metainfo.xml > "$usr/share/metainfo/$id.metainfo.xml"
install -m644 assets/Manrope-OFL.txt "$usr/share/doc/lichtwerk/"
python3 packaging/licenses.py "$usr/share/doc/lichtwerk/third-party-licenses.txt"

deb() {
    root=$stage/deb
    cp -a "$stage/common" "$root"
    install -Dm644 $here/70-lichtwerk.rules "$root/usr/lib/udev/rules.d/70-lichtwerk.rules"
    printf 'Lichtwerk is free software under the GNU General Public License, version 3 or later.\nOn Debian systems, its text is in /usr/share/common-licenses/GPL-3.\n' > "$root/usr/share/doc/lichtwerk/copyright"
    # The libraries the programs are linked to. The others are only looked for when they run.
    mkdir -p "$stage/shlibs/debian"
    printf 'Source: lichtwerk\n\nPackage: lichtwerk\nArchitecture: any\n' > "$stage/shlibs/debian/control"
    linked=$(cd "$stage/shlibs" && dpkg-shlibdeps -O "$root/usr/bin/lichtwerk-app" "$root/usr/bin/lichtwerk" | sed -n 's/^shlibs:Depends=//p')
    [ -n "$linked" ]
    mkdir "$root/DEBIAN"
    cat > "$root/DEBIAN/control" <<CONTROL
Package: lichtwerk
Version: $version
Architecture: $(dpkg --print-architecture)
Maintainer: Lichtwerk <mbirnbach@users.noreply.github.com>
Installed-Size: $(du -sk "$root/usr" | cut -f1)
Section: sound
Priority: optional
Depends: $linked, libegl1, libgl1, libwayland-client0, libwayland-egl1, libx11-6, libx11-xcb1, libxcursor1, libxi6, libxkbcommon0, libxkbcommon-x11-0
Recommends: libvulkan1, mesa-vulkan-drivers, xdg-desktop-portal, libsecret-tools
Description: Control stage lights over DMX
 The preview shows the stage and what every light does, before and during
 the show. Opens Lightkey projects, works with MIDI controllers and Ableton
 Live, and sends over USB interfaces, Art-Net and sACN.
CONTROL
    # Interfaces that are already plugged in work right after installing.
    cat > "$root/DEBIAN/postinst" <<'POST'
#!/bin/sh
set -e
if [ "$1" = configure ] && [ -d /run/udev ]; then
    udevadm control --reload || true
    udevadm trigger --subsystem-match=tty --action=change || true
fi
POST
    chmod 755 "$root/DEBIAN/postinst"
    dpkg-deb --root-owner-group --build "$root" "$dist/lichtwerk_${version}_$(dpkg --print-architecture).deb"
}

appimage() {
    root=$stage/Lichtwerk.AppDir
    cp -a "$stage/common" "$root"
    ln -s usr/bin/lichtwerk-app "$root/AppRun"
    ln -s usr/share/applications/$id.desktop "$root/$id.desktop"
    ln -s usr/share/icons/hicolor/512x512/apps/$id.png "$root/$id.png"
    ln -s $id.png "$root/.DirIcon"
    ARCH=$(uname -m) APPIMAGE_EXTRACT_AND_RUN=1 "$APPIMAGETOOL" --no-appstream --runtime-file "$APPIMAGE_RUNTIME" \
        "$root" "$dist/Lichtwerk-$version-linux-$(uname -m).AppImage"
}

flatpak() {
    flatpak-builder --user --force-clean --disable-rofiles-fuse --install-deps-from=flathub --state-dir=target/flatpak-builder \
        --repo=target/flatpak-repo target/flatpak-build $here/$id.yml
    command flatpak build-bundle --runtime-repo=https://dl.flathub.org/repo/flathub.flatpakrepo \
        target/flatpak-repo "$dist/Lichtwerk-$version-linux-$(uname -m).flatpak" $id
}

for kind in "$@"; do "$kind"; done
cp $here/70-lichtwerk.rules "$dist/"
ls -lh "$dist"
