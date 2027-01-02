#!/bin/sh
# Build and package the viewer for macOS, on a Mac with Xcode's tools.
#
# Usage:
#   macos.sh build TARGET OUT
#       builds for TARGET (x86_64-apple-darwin or aarch64-apple-darwin)
#       into OUT/rexuiz-viewer-TARGET; REXUIZ_BUILD and REXUIZ_BUILD_DATE
#       are passed on to the build.
#   macos.sh package BUILD INTEL APPLE OUT [APP]
#       joins the two binaries INTEL and APPLE into one for both
#       processors, OUT/rexuiz-viewer-macos-universal (the binary the
#       installed viewers update themselves with, src/update.rs), and
#       makes OUT/rexuiz-viewer-macos.dmg (Rexuiz viewer.app, to drag to
#       Applications), version 0.BUILD. The licences (licenses.py, which
#       needs cargo and python3) are in the app's Contents/Resources/licenses
#       and beside it in the disk image. The app alone also goes to
#       the folder APP, if given, as rexuiz-viewer-macos-app.tar.gz, for
#       standalone.sh.
#
# The two builds can run on two machines at once (the Viewer packages
# workflow does). The bundle is signed ad hoc, not with an Apple
# Developer ID: the first launch asks for a right click then Open (or
# "Open anyway" in Privacy & Security).
set -eu
cd "$(dirname "$0")/../.."
HERE=rust-viewer/packaging

case ${1:-} in
build)
    TARGET=$2 OUT=$3
    mkdir -p "$OUT"
    rustup target add "$TARGET"
    MACOSX_DEPLOYMENT_TARGET=11.0 cargo build --release --locked -p rexuiz-viewer --target "$TARGET"
    cp "target/$TARGET/release/rexuiz-viewer" "$OUT/rexuiz-viewer-$TARGET"
    ;;
package)
    BUILD=$2 INTEL=$3 APPLE=$4 OUT=$5 APP_OUT=${6:-}
    mkdir -p "$OUT"
    lipo -create -output "$OUT/rexuiz-viewer-macos-universal" "$INTEL" "$APPLE"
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
    # Before signing, which covers them.
    "$HERE/licenses.py" "$APP/Contents/Resources/licenses" x86_64-apple-darwin aarch64-apple-darwin
    cp -R "$APP/Contents/Resources/licenses" "$WORK/dmg/Licenses"
    codesign --force --deep --sign - "$APP"
    if [ -n "$APP_OUT" ]; then
        mkdir -p "$APP_OUT"
        # Without macOS's own attributes, which others unpack as files.
        COPYFILE_DISABLE=1 tar -czf "$APP_OUT/rexuiz-viewer-macos-app.tar.gz" -C "$WORK/dmg" "Rexuiz viewer.app"
    fi
    ln -s /Applications "$WORK/dmg/Applications"
    hdiutil create -volname "Rexuiz viewer" -srcfolder "$WORK/dmg" -ov -format UDZO "$OUT/rexuiz-viewer-macos.dmg"
    ;;
*)
    echo "usage: $0 build TARGET OUT | package BUILD INTEL APPLE OUT [APP]" >&2
    exit 1
    ;;
esac
