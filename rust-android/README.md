# Rexuiz viewer for Android

The viewer (`../rust-viewer`) as an Android app: the same source built
as `libmain.so`, which a `NativeActivity` loads, plus one Java class
for the Switch 2 Joy-Cons' Bluetooth LE (`java/`). This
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
NDK, `platforms;android-35` and build-tools, a JDK's `javac` (11 or
later, e.g. `sudo apt install openjdk-21-jdk-headless`; `JAVAC` picks
another; without it the APK is built without the Joy-Con support),
plus:

```sh
cargo install cargo-ndk
rustup target add aarch64-linux-android x86_64-linux-android
./build-apk.sh                 # both ABIs
ABIS=arm64-v8a ./build-apk.sh  # phones only, faster
```

The script builds `libmain.so` with cargo-ndk, compiles the Java class
and turns it into `classes.dex` with `d8`, packages them with `aapt2`,
aligns the APK and signs it with the debug key
(`~/.android/debug.keystore`, made if missing). The APK is
`build/rexuiz-viewer.apk`; `build/` and `target/` are not in Git.

## Install and game data

```sh
adb install -r build/rexuiz-viewer.apk
```

Install over the app, without uninstalling it first, or the game data
goes with it. Each APK's `versionCode` is its build number (the commit
count, or `REXUIZ_BUILD`), and Android refuses a lower one over a higher
one. The app then updates itself from the GitHub releases
(`rust-viewer/README.md`, Releases and updates).

The app's external files folder,
`/sdcard/Android/data/org.rexuiz.viewer/files`, stands for the home
directory (`android_main` in `rust-viewer/src/main.rs`), and the app
makes its `Rexuiz/data` and `.rexuiz/data` folders at its first start.

The APK holds no game data (it would weigh 430 MB). When no map is
found, the main menu offers **Download the game data**: the 12 base
packages (`data/*.pk3`, 430 MB) from the Rexuiz launcher's mirrors,
the same files and checks as the official launcher
(`rust-viewer/src/gamedata.rs`, see the viewer's README). It starts on
a tap only, not over a phone's data plan without asking; a failed
download can be tried again and resumes the files already there.

Instead, the packages can be copied into `Rexuiz/data`, over USB (a
file manager on the computer shows the phone's
`Android/data/org.rexuiz.viewer/files/Rexuiz/data`) or with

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
- When Android destroys the activity, the process ends: winit 0.30
  only logs it, and android-activity would hold Android's main thread
  until `android_main` returns (the app hung, then "isn't responding").
  A log hook (`DestroyWatch` in `main.rs`) catches winit's warning
  (winit logs with `tracing`, whose `log` feature passes it on). The
  manifest's `configChanges` lists every change the app takes in place,
  so that a rotation or a keyboard plugged in does not restart it.
- The process ends when `android_main` returns (Quit, an error):
  Android keeps a process after its activity, and the next launch would
  call `android_main` in it again, where winit cannot make a second
  event loop ("EventLoop can't be recreated"); the app did not open
  until Android killed the process.

## Menus by touch

The menus work by touch alone: a tap clicks, a drag scrolls a list.
A tap on a text field (the address, the filter, the player's name)
brings up the phone's on-screen keyboard (winit asks Android for it);
while a field has the focus, the menus are laid out in the top 45% of
the screen, above a landscape keyboard (Android does not tell a
full-screen app how much the keyboard covers; `visible_height` in
`main.rs` uses it when it does), and the field is scrolled into view.
Back closes the game menu and returns to the game.

## Controls

A keyboard (Bluetooth or USB) moves and fires, with the same binds as
on a computer, and the phone's gyroscope aims; there are no on-screen
buttons.

- The game takes the input as soon as it shows, and again when its menu
  closes (no click to give).
- The Back button does what Esc does: the game menu, the chat line, the
  console.
- Without a mouse, firing gets keys too: Alt fires (`+attack`) and C is
  the secondary fire (`+attack2`), on Android only. A mouse still works.
- Gyro aiming (`rust-viewer/src/gyro.rs`): turning the phone left turns
  the view left, and tilting its top edge back looks up, whichever way
  up the landscape screen is (the accelerometer tells). Settings, in
  Player:

  | cvar | default | meaning |
  | --- | --- | --- |
  | `viewer_gyro` | 1 | aim with the gyroscope; 0 turns it off |
  | `viewer_gyro_sensitivity` | 1 | view turn per phone turn (0.1 to 10) |
  | `viewer_gyro_invert` | 0 | 1: tilting back looks down |

  The rates are read at 200 Hz in a thread of their own, summed, and
  applied each frame while the game has the input. With `viewer_gyro`
  at 0 the sensors are turned off, to save the battery.
- Vibration (`rust-viewer/src/haptics.rs`, `Haptics.java`), one pulse
  at most every 0.12 s (pellets, bullets):
  - when hit: from a 40 ms tap for 10 damage to a full 150 ms jolt for
    100. The same hits as the red flash: the server's `svc_damage`
    online, the armour and health lost offline;
  - on a hard landing and on a jump into water: a short pulse, on the
    game's own sounds for them (`misc/hitground*`, `misc/outwater.wav`),
    which the server sends online and the viewer plays offline.

  `viewer_vibrate` (1, "Vibrate when hit" in Player) at 0 turns it all
  off. It needs the `VIBRATE` permission, given at install.

## Switch 2 Joy-Cons

A Switch 2 Joy-Con (Bluetooth LE) aims with its gyroscope and plays
with its buttons and stick: in Player, press Connect, then the small
pairing button on the Joy-Con's rail. Android asks for Nearby devices
(12 and later) or Location (11 and older, where Location must also be
on) the first time. The search lasts 30 seconds and connects a right and
a left Joy-Con. Switch 1 Joy-Cons are not supported: their motion
sensors need commands Android does not let an app send without root.

- Aim: turning the Joy-Con left or right turns the view, lifting its tip
  looks up, however it is held (gravity tells which way is up). It
  points along its rail by default; to hold it another way, point the
  end you aim with at the ceiling and press Home. The gyroscope's drift
  is measured whenever the Joy-Con lies still for a second.
- Plus or Minus opens and closes the game menu. Home sets the aim. The
  other buttons are keys named `JOY_ZR`, `JOY_A`, ..., `JOY_R_UP` (a
  stick direction), bound in Controls like the keyboard's (click the
  command, press the button). Defaults (Android; version 3 of the
  binds adds them to older settings where the button is still free):

  | Joy-Con | buttons |
  | --- | --- |
  | right | ZR fire, R secondary fire, A jump, B crouch, X/Y next/previous weapon, stick press reload, C zoom, stick moves |
  | left | ZL secondary fire, L zoom, d-pad up/down weapons, left last weapon, right reload, stick press walk faster, Capture scores, stick moves |

  | cvar | default | meaning |
  | --- | --- | --- |
  | `viewer_joycon_sensitivity` | 1 | view turn per Joy-Con turn (0.1 to 10) |
  | `viewer_joycon_invert` | 0 | 1: lifting the tip looks down |
  | `viewer_joycon_axis` | "1 0 0" | the body axis it points along (x y z); Home sets it |
  | `viewer_joycon_pointer` | 1 | the menu pointer's speed (0.1 to 10) |

- In the menus the Joy-Con is a mouse: turning it moves a pointer
  (slow turns finely, fast ones across the screen; it holds still for a
  fifth of a second as a button goes down), ZR or A clicks and the stick
  scrolls. Player shows what it sends (reports, latched buttons, command
  responses, raw bytes), to try one without a game.

  Not connecting leaves everything as before.
- How it works: `java/org/rexuiz/viewer/Joycon2.java` scans for
  Nintendo's advertisement, connects, raises the MTU and subscribes to
  the input reports; `rust-viewer/src/joycon.rs` registers its native
  methods (JNI), sends the motion sensors' start commands and decodes
  the reports (the protocol notes are in its header). It never sends the
  pairing command (0x15), which can leave a Joy-Con unusable.

## Not yet

- The system navigation bar stays on screen (no immersive mode).
- The Joy-Cons have not been tried on a phone yet: the decoding and the
  aiming are unit-tested from the published protocol notes.

## Tested

In the emulator (Android 14, x86_64, SwiftShader Vulkan):

- the menus, the public server list with pings, and leaving the app and
  coming back;
- from a fresh install: the download panel, the download (430 MB), then
  the maps listed and aggressor played;
- taps, drag scrolling of the map list, the on-screen keyboard coming
  up for the address and name fields with the menu laid out above it,
  and typing into them (key events);
- a cold start (the rotation to landscape no longer restarts the
  activity), and the process ending when Android removes the task;
- the W key, the gyroscope (rates set with `adb emu sensor set
  gyroscope`: yaw and pitch), Back opening and closing the game menu,
  and the gyro after it.

Not yet on a phone: a real gyroscope's axes and feel, a USB or
Bluetooth keyboard, and taps on the on-screen keyboard (the headless
emulator gives the keyboard a touch region that does not match where it
draws it in landscape, so its taps reach the app; injected key events
type fine).
