#!/bin/sh
# Build rexuiz-viewer.apk: libmain.so for arm64 phones (and x86_64, the
# emulator and Chromebooks) with cargo-ndk, packaged with aapt2, aligned
# and signed with the debug key (made in ~/.android if missing).
#
# Needs ANDROID_HOME (default ~/Android/Sdk) with an NDK, platforms;
# android-35 and build-tools; `cargo install cargo-ndk`; `rustup target
# add aarch64-linux-android x86_64-linux-android`. The APK and build
# files go in rust-android/build (not in Git).
set -eu
cd "$(dirname "$0")"
: "${ANDROID_HOME:=$HOME/Android/Sdk}"
export ANDROID_HOME
NDK=$(ls -d "$ANDROID_HOME"/ndk/* | sort -V | tail -1)
export ANDROID_NDK_HOME="$NDK"
TOOLS=$(ls -d "$ANDROID_HOME"/build-tools/* | sort -V | tail -1)
PLATFORM="$ANDROID_HOME/platforms/android-35/android.jar"
OUT=build
ABIS=${ABIS:-"arm64-v8a x86_64"}

rm -rf "$OUT/apk" && mkdir -p "$OUT/apk/lib"
targets=""
for abi in $ABIS; do targets="$targets -t $abi"; done
# shellcheck disable=SC2086
cargo ndk $targets -P 26 -o "$OUT/apk/lib" build --release

"$TOOLS/aapt2" link -o "$OUT/unsigned.apk" --manifest AndroidManifest.xml -I "$PLATFORM"
(cd "$OUT/apk" && zip -qr ../unsigned.apk lib)
"$TOOLS/zipalign" -f -p 4 "$OUT/unsigned.apk" "$OUT/aligned.apk"

KEY="$HOME/.android/debug.keystore"
if [ ! -f "$KEY" ]; then
    mkdir -p "$HOME/.android"
    keytool -genkeypair -keystore "$KEY" -storepass android -keypass android -alias androiddebugkey \
        -dname "CN=Android Debug,O=Android,C=US" -keyalg RSA -keysize 2048 -validity 10000
fi
"$TOOLS/apksigner" sign --ks "$KEY" --ks-pass pass:android --key-pass pass:android \
    --out "$OUT/rexuiz-viewer.apk" "$OUT/aligned.apk"
echo "built $OUT/rexuiz-viewer.apk"
