#!/bin/sh
# Build rexuiz-viewer.apk: libmain.so for arm64 phones (and x86_64, the
# emulator and Chromebooks) with cargo-ndk, packaged with aapt2, aligned
# and signed with the debug key (made in ~/.android if missing).
#
# Needs ANDROID_HOME (default ~/Android/Sdk) with an NDK, platforms;
# android-35 and build-tools; `cargo install cargo-ndk`; `rustup target
# add aarch64-linux-android x86_64-linux-android`; a JDK's javac (11 or
# later, e.g. `apt install openjdk-21-jdk-headless`; JAVAC to choose
# another) for the Joy-Con class in java/, which d8 turns into
# classes.dex. The APK and build files go in rust-android/build (not in
# Git).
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
JAVAC=${JAVAC:-javac}
# The build number (rust-viewer/src/update.rs): the commit count, unless
# REXUIZ_BUILD is given. It is the APK's versionCode too, which Android
# needs to grow from one installed APK to the next.
: "${REXUIZ_BUILD:=$(git rev-list --count HEAD)}"
# The build's day (UTC), shown in the main menu, unless given.
: "${REXUIZ_BUILD_DATE:=$(date -u +%Y-%m-%d)}"
export REXUIZ_BUILD REXUIZ_BUILD_DATE
# Without javac the APK has no Java code: everything but the Joy-Cons and
# the updates.
HASCODE=true
if ! command -v "$JAVAC" >/dev/null 2>&1; then
    echo "warning: javac not found (install openjdk-21-jdk-headless or set JAVAC): building without the Joy-Con support and the updates" >&2
    JAVAC=""
    HASCODE=false
fi

rm -rf "$OUT/apk" && mkdir -p "$OUT/apk/lib"
MANIFEST="$OUT/AndroidManifest.xml"
sed -e "s/android:hasCode=\"true\"/android:hasCode=\"$HASCODE\"/" \
    -e "s/android:versionCode=\"1\"/android:versionCode=\"$REXUIZ_BUILD\"/" \
    -e "s/android:versionName=\"0.1.0\"/android:versionName=\"0.1.0-b$REXUIZ_BUILD\"/" \
    AndroidManifest.xml > "$MANIFEST"
targets=""
for abi in $ABIS; do targets="$targets -t $abi"; done
# shellcheck disable=SC2086
cargo ndk $targets -P 26 -o "$OUT/apk/lib" build --release

# The launcher icon (res/mipmap-*, drawn by icon.py).
rm -f "$OUT/res.zip"
"$TOOLS/aapt2" compile --dir res -o "$OUT/res.zip"
"$TOOLS/aapt2" link -o "$OUT/unsigned.apk" --manifest "$MANIFEST" -I "$PLATFORM" "$OUT/res.zip"
(cd "$OUT/apk" && zip -qr ../unsigned.apk lib)
# The Java class: compiled against the platform, then dexed.
if [ -n "$JAVAC" ]; then
    rm -rf "$OUT/classes" "$OUT/dex" && mkdir -p "$OUT/classes" "$OUT/dex"
    # shellcheck disable=SC2046
    "$JAVAC" --release 11 -classpath "$PLATFORM" -d "$OUT/classes" $(find java -name '*.java')
    # shellcheck disable=SC2046
    "$TOOLS/d8" --min-api 26 --lib "$PLATFORM" --output "$OUT/dex" $(find "$OUT/classes" -name '*.class')
    (cd "$OUT/dex" && zip -q ../unsigned.apk classes.dex)
fi
"$TOOLS/zipalign" -f -p 4 "$OUT/unsigned.apk" "$OUT/aligned.apk"

KEY="$HOME/.android/debug.keystore"
if [ ! -f "$KEY" ]; then
    mkdir -p "$HOME/.android"
    keytool -genkeypair -keystore "$KEY" -storepass android -keypass android -alias androiddebugkey \
        -dname "CN=Android Debug,O=Android,C=US" -keyalg RSA -keysize 2048 -validity 10000
fi
"$TOOLS/apksigner" sign --ks "$KEY" --ks-pass pass:android --key-pass pass:android \
    --out "$OUT/rexuiz-viewer.apk" "$OUT/aligned.apk"
echo "built $OUT/rexuiz-viewer.apk (build $REXUIZ_BUILD)"
