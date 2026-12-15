# Rexuiz viewer for Android

The viewer (`../rust-viewer`) as an Android app: the same source built
as `libmain.so`, which a `NativeActivity` loads (no Java code). This
crate has its own `[workspace]` and `Cargo.lock`, so the desktop
workspace, its tests and CI do not build it.

## Target

- Android 8 (API 26) or later: AAudio, which the sound output uses.
- arm64-v8a (phones and tablets) and x86_64 (the emulator and
  Chromebooks).
- Vulkan when the phone has it, else OpenGL ES 3 (wgpu chooses).
- Landscape, either way up (`sensorLandscape`).

## Build

Needs the Android SDK (`ANDROID_HOME`, default `~/Android/Sdk`) with an
NDK, `platforms;android-35` and build-tools, plus:

```sh
cargo install cargo-ndk
rustup target add aarch64-linux-android x86_64-linux-android
./build-apk.sh                 # both ABIs
ABIS=arm64-v8a ./build-apk.sh  # phones only, faster
```

The script builds `libmain.so` with cargo-ndk, packages it with
`aapt2`, aligns it and signs it with the debug key
(`~/.android/debug.keystore`, made if missing). The APK is
`build/rexuiz-viewer.apk`; `build/` and `target/` are not in Git.

## Install and game data

```sh
adb install -r build/rexuiz-viewer.apk
```

The app's external files folder,
`/sdcard/Android/data/org.rexuiz.viewer/files`, stands for the home
directory (`android_main` in `rust-viewer/src/main.rs`), and the app
makes its `Rexuiz/data` and `.rexuiz/data` folders at its first start.
Copy the game's packages (the `*.pk3` of `Rexuiz/data`, about 1.3 GB)
into `Rexuiz/data`, over USB (a file manager on the computer shows the
phone's `Android/data/org.rexuiz.viewer/files/Rexuiz/data`) or with

```sh
adb push ~/Rexuiz/data/*.pk3 /sdcard/Android/data/org.rexuiz.viewer/files/Rexuiz/data/
```

Settings (`rexuiz-viewer.cfg`) and downloaded maps (`dlcache`) go in
`.rexuiz/data`, as on a computer.

## Differences from the desktop

- The menus are zoomed out so that a landscape screen is at least 600
  points high (the two-column menu), not below 0.6.
- Back from the background, the drawing surface is made again
  (`Gpu::recreate_surface`).

## Not yet

- Touch controls: moving, looking, firing and the weapons need a
  keyboard and mouse (a Bluetooth one works) or later a touch layout.
- Gyro aiming.
- The system navigation bar stays on screen (no immersive mode).
- Downloading the base game data from the app.

## Tested

In the emulator (Android 14, x86_64, SwiftShader Vulkan): the menus,
the public server list with pings, leaving the app and coming back, and
playing a map (aggressor) from data copied with `adb push`. Not yet on
a phone.
