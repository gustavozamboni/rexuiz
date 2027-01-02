#!/bin/sh
# Publish the viewer as a GitHub release of gustavozamboni/rexuiz, which
# the viewers already installed find at launch (src/update.rs): the Linux
# x86_64 binary, the APK (signed by rust-android/build-apk.sh with this
# machine's key, the one installed APKs have) and
# rexuiz-viewer-version.txt, with the build number and each file's
# SHA-256.
#
# Publishing it starts the Viewer packages workflow
# (.github/workflows/viewer-packages.yml), which adds the Windows, macOS,
# AppImage, .deb and Linux aarch64 files and their lines.
#
# The build number is the commit count of the commit published, which must
# be pushed already (the release's tag, viewer-bN, points at it) with no
# uncommitted change but the submodules'. Needs gh, logged in with the
# right to publish releases there, and what build-apk.sh needs. The files
# are gathered in target/viewer-release (not in Git).
#
# DRY_RUN=1 builds and writes everything but publishes nothing.
set -eu
cd "$(dirname "$0")/.."
REPO=${REPO:-gustavozamboni/rexuiz}
BRANCH=$(git rev-parse --abbrev-ref HEAD)
COMMIT=$(git rev-parse HEAD)

if [ -n "$(git status --porcelain --ignore-submodules=all)" ]; then
    echo "error: uncommitted changes; commit them first" >&2
    exit 1
fi
if [ -z "${DRY_RUN:-}" ]; then
    git fetch -q origin "$BRANCH"
    if [ "$COMMIT" != "$(git rev-parse "origin/$BRANCH")" ]; then
        echo "error: $COMMIT is not origin/$BRANCH; push it first" >&2
        exit 1
    fi
fi

REXUIZ_BUILD=$(git rev-list --count HEAD)
# The release day, shown in the main menu with the build number.
REXUIZ_BUILD_DATE=$(date -u +%Y-%m-%d)
export REXUIZ_BUILD REXUIZ_BUILD_DATE
TAG="viewer-b$REXUIZ_BUILD"
OUT=target/viewer-release
rm -rf "$OUT" && mkdir -p "$OUT"

cargo build --release --locked -p rexuiz-viewer
rust-android/build-apk.sh
cp target/release/rexuiz-viewer "$OUT/rexuiz-viewer-linux-x86_64"
cp rust-android/build/rexuiz-viewer.apk "$OUT/rexuiz-viewer.apk"
{
    echo "build $REXUIZ_BUILD"
    (cd "$OUT" && sha256sum rexuiz-viewer-linux-x86_64 rexuiz-viewer.apk) | awk '{ print $2 " " $1 }'
} > "$OUT/rexuiz-viewer-version.txt"
cat "$OUT/rexuiz-viewer-version.txt"

# The notes: the commits since the last release.
PREVIOUS=$(git tag --list 'viewer-b*' --sort=-version:refname | head -1)
{
    echo "Rexuiz viewer, build $REXUIZ_BUILD ($BRANCH, $(git rev-parse --short HEAD))."
    echo
    echo "- Windows 10 and later: rexuiz-viewer-windows-ARCH-setup.exe (installer), or rexuiz-viewer-windows-ARCH.exe (ARCH: x86_64, or aarch64 for Arm64 PCs)"
    echo "- macOS 11 and later (Intel and Apple): rexuiz-viewer-macos.dmg; at the first launch, right click the app, then Open"
    echo "- Linux x86_64 and aarch64: rexuiz-viewer-linux-ARCH.AppImage (chmod +x, then run it), rexuiz-viewer-linux-ARCH.deb, or the bare binary rexuiz-viewer-linux-ARCH"
    echo "- Any computer, without installing or administrator rights: rexuiz-viewer-standalone-without-installing.zip (Windows, macOS and Linux together); unzip it and read README.txt"
    echo "- Android 8 and later: rexuiz-viewer.apk"
    echo
    echo "The Windows, macOS, AppImage, .deb and Linux aarch64 files are added by the Viewer packages workflow a few minutes after publication."
    echo
    echo "Installed viewers offer this update in their main menu."
    if [ -n "$PREVIOUS" ]; then
        echo
        echo "Changes since $PREVIOUS:"
        echo
        git log --format='- %s' "$PREVIOUS..HEAD" -- rust-viewer rust-assets rust-android
    fi
} > "$OUT/notes.md"

if [ -n "${DRY_RUN:-}" ]; then
    echo "dry run: $TAG not published; files in $OUT"
    exit 0
fi
# gh uploads the files to a draft and publishes it after: viewers never
# see a release whose files are missing. It is not marked latest: the
# installed viewers read the latest release's version file, and a .deb,
# AppImage, Windows or macOS viewer would find no file of its own there
# until the Viewer packages workflow has added them; its publish job
# marks the release latest once it has.
gh release create "$TAG" --repo "$REPO" --target "$COMMIT" --latest=false \
    --title "Rexuiz viewer build $REXUIZ_BUILD" --notes-file "$OUT/notes.md" \
    "$OUT/rexuiz-viewer-linux-x86_64" "$OUT/rexuiz-viewer.apk" "$OUT/rexuiz-viewer-version.txt"
git fetch -q --tags origin
echo "published $TAG"
