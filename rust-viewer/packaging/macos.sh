#!/bin/sh
# Build and package the viewer for macOS, on a Mac with Xcode's tools:
# one binary for Intel and Apple processors, in an application bundle,
# in a disk image.
#
# Usage: macos.sh BUILD OUT
# makes OUT/rexuiz-viewer-macos-universal (the binary the installed
# viewers update themselves with, src/update.rs) and
# OUT/rexuiz-viewer-macos.dmg (Rexuiz viewer.app, to drag to
# Applications). REXUIZ_BUILD and REXUIZ_BUILD_DATE are passed on to the
# build.
#
# The bundle is signed ad hoc, not with an Apple Developer ID: the first
# launch asks for a right click then Open (or "Open anyway" in Privacy &
# Security).
set -eu
BUILD=$1 OUT=$2
cd "$(dirname "$0")/../.."
HERE=rust-viewer/packaging
mkdir -p "$OUT"
for target in x86_64-apple-darwin aarch64-apple-darwin; do
    rustup target add "$target"
    MACOSX_DEPLOYMENT_TARGET=11.0 cargo build --release --locked -p rexuiz-viewer --target "$target"
done
lipo -create -output "$OUT/rexuiz-viewer-macos-universal" \
    target/x86_64-apple-darwin/release/rexuiz-viewer target/aarch64-apple-darwin/release/rexuiz-viewer
codesign --force --sign - "$OUT/rexuiz-viewer-macos-universal"

WORK=$(mktemp -d)
trap 'rm -rf "$WORK"' EXIT
APP="$WORK/dmg/Rexuiz viewer.app"
mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources"
cp "$OUT/rexuiz-viewer-macos-universal" "$APP/Contents/MacOS/rexuiz-viewer"
# The icon, from the 128-pixel logo.
ICONSET="$WORK/rexuiz-viewer.iconset"
mkdir -p "$ICONSET"
for size in 16 32 64 128; do
    sips -z $size $size rust-viewer/assets/rexuiz_icon.png --out "$ICONSET/icon_${size}x${size}.png" > /dev/null
done
cp "$ICONSET/icon_32x32.png" "$ICONSET/icon_16x16@2x.png"
cp "$ICONSET/icon_64x64.png" "$ICONSET/icon_32x32@2x.png"
rm "$ICONSET/icon_64x64.png"
iconutil -c icns "$ICONSET" -o "$APP/Contents/Resources/rexuiz-viewer.icns"
sed "s/@BUILD@/$BUILD/g" "$HERE/Info.plist" > "$APP/Contents/Info.plist"
codesign --force --deep --sign - "$APP"
ln -s /Applications "$WORK/dmg/Applications"
hdiutil create -volname "Rexuiz viewer" -srcfolder "$WORK/dmg" -ov -format UDZO "$OUT/rexuiz-viewer-macos.dmg"
