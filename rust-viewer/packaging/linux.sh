#!/bin/sh
# Package a Linux build of the viewer: a .deb and an AppImage.
#
# Usage: linux.sh BINARY ARCH BUILD OUT
#   BINARY  the release binary (target/release/rexuiz-viewer)
#   ARCH    x86_64 or aarch64
#   BUILD   the build number (the .deb's version is 0.BUILD)
#   OUT     the folder the packages go to:
#           rexuiz-viewer-linux-ARCH.deb and rexuiz-viewer-linux-ARCH.AppImage
#
# Needs dpkg-deb, and appimagetool (its path in APPIMAGETOOL, default
# appimagetool; it downloads the AppImage runtime), and cargo and python3
# for the licences (licenses.py), in usr/share/doc/rexuiz-viewer. Neither package
# bundles libraries: the system's glibc (2.39 or later for builds on
# Ubuntu 24.04), ALSA and Vulkan or OpenGL drivers are used.
set -eu
BINARY=$1 ARCH=$2 BUILD=$3 OUT=$4
HERE=$(cd "$(dirname "$0")" && pwd)
ICONS="$HERE/icons"
WORK=$(mktemp -d)
trap 'rm -rf "$WORK"' EXIT
mkdir -p "$OUT"
case $ARCH in
    x86_64) DEB_ARCH=amd64 ;;
    aarch64) DEB_ARCH=arm64 ;;
    *) echo "unknown architecture $ARCH" >&2; exit 1 ;;
esac

"$HERE/licenses.py" "$WORK/licenses" "$ARCH-unknown-linux-gnu"

# The .deb: the viewer in /usr/bin, its menu entry and icon. The package
# manager updates it (the viewer does not update itself there).
DEB="$WORK/deb"
install -Dm755 "$BINARY" "$DEB/usr/bin/rexuiz-viewer"
install -Dm644 "$HERE/rexuiz-viewer.desktop" "$DEB/usr/share/applications/rexuiz-viewer.desktop"
for size in 16 24 32 48 64 128 256; do
    install -Dm644 "$ICONS/$size.png" "$DEB/usr/share/icons/hicolor/${size}x${size}/apps/rexuiz-viewer.png"
done
DOC="$DEB/usr/share/doc/rexuiz-viewer"
install -d "$DOC"
install -m644 "$WORK/licenses"/* "$DOC"
# The name Debian looks for.
mv "$DOC/LICENSING.md" "$DOC/copyright"
mkdir -p "$DEB/DEBIAN"
cat > "$DEB/DEBIAN/control" <<CONTROL
Package: rexuiz-viewer
Version: 0.$BUILD
Architecture: $DEB_ARCH
Maintainer: gustavozamboni <gustavozamboni@users.noreply.github.com>
Depends: libc6 (>= 2.39), libasound2t64 | libasound2
Recommends: mesa-vulkan-drivers | vulkan-icd
Section: games
Priority: optional
Homepage: https://github.com/gustavozamboni/rexuiz
Description: Rust client for the Rexuiz first-person shooter
 Plays on Rexuiz servers and offline, with the game data of a Rexuiz
 installation (~/Rexuiz/data) or downloaded from the menus.
CONTROL
dpkg-deb --root-owner-group --build "$DEB" "$OUT/rexuiz-viewer-linux-$ARCH.deb"

# The AppImage: one file to run anywhere; the viewer updates it in place
# (src/update.rs, through APPIMAGE).
APP="$WORK/AppDir"
install -Dm755 "$BINARY" "$APP/usr/bin/rexuiz-viewer"
install -Dm644 "$HERE/rexuiz-viewer.desktop" "$APP/rexuiz-viewer.desktop"
install -Dm644 "$ICONS/256.png" "$APP/rexuiz-viewer.png"
for size in 16 24 32 48 64 128 256; do
    install -Dm644 "$ICONS/$size.png" "$APP/usr/share/icons/hicolor/${size}x${size}/apps/rexuiz-viewer.png"
done
install -d "$APP/usr/share/doc/rexuiz-viewer"
install -m644 "$WORK/licenses"/* "$APP/usr/share/doc/rexuiz-viewer"
ln -s usr/bin/rexuiz-viewer "$APP/AppRun"
ARCH=$ARCH "${APPIMAGETOOL:-appimagetool}" --no-appstream "$APP" "$OUT/rexuiz-viewer-linux-$ARCH.AppImage"
