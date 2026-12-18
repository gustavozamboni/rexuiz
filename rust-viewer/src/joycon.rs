//! Switch 2 Joy-Cons over Bluetooth LE: their buttons as keys (`JOY_ZR`,
//! ..., bound like the keyboard's) and their gyroscope as aim, like a
//! mouse. Android only for now: the Java class
//! `org.rexuiz.viewer.Joycon2` (`rust-android/java`) scans, connects and
//! subscribes, and hands each input report to [`on_report`]; this module
//! decodes them and keeps the state the game takes each frame.
//!
//! The protocol is the community's reverse engineering, cross-checked
//! between SDL's Switch 2 driver (`SDL_hidapi_switch2.c`, USB reports, one
//! byte further than these), joy2-rs (MIT) and everything-imu's notes:
//!
//! - advertising: Nintendo's company id 0x0553, manufacturer data
//!   `01 00 03 7e 05`, then 0x66 (right Joy-Con) or 0x67 (left) at index 5;
//! - service `ab7de9be-89fe-49ad-828f-118f09df7fd0`, input reports
//!   notified on `...7fd2`, commands written (without response) to
//!   `649d4ac9-8eb7-4e6c-af44-1ea54fe5f005`;
//! - input report: buttons at bytes 4 to 6, the left stick at 10, the
//!   right at 13 (12-bit pairs), the accelerometer at 0x30 (4096 per g)
//!   and the gyroscope at 0x36 (±34.8 rad/s over the i16 range), x, y, z
//!   little-endian, after the motion commands of [`init_commands`].
//!
//! Aiming does not depend on how the Joy-Con is held: turning left and
//! right is the rotation about gravity (from the accelerometer), and up
//! and down the rotation about the horizontal axis across the pointing
//! direction, a body axis the player sets by pointing the Joy-Con at the
//! ceiling and pressing Home (`joycon_calibrate`). The gyroscope's bias is
//! measured whenever the Joy-Con lies still for a second.

// The reports come from the Java class, on Android only.
#![cfg_attr(not(target_os = "android"), allow(dead_code))]

use std::sync::Mutex;
use std::time::Instant;

/// Which Joy-Con, from its advertisement; also its slot in the Java class
/// (right 0, left 1).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Side {
    Right = 0,
    Left = 1,
}

impl Side {
    /// The side a Nintendo manufacturer data block (after the company id)
    /// tells, `None` for other devices (a Pro Controller 2, a GameCube
    /// controller, another maker's).
    #[cfg_attr(not(test), allow(dead_code))]
    pub fn from_manufacturer_data(data: &[u8]) -> Option<Side> {
        if data.len() < 6 || data[..5] != [0x01, 0x00, 0x03, 0x7e, 0x05] {
            return None;
        }
        match data[5] {
            0x66 => Some(Side::Right),
            0x67 => Some(Side::Left),
            _ => None,
        }
    }

    fn from_slot(slot: i32) -> Option<Side> {
        match slot {
            0 => Some(Side::Right),
            1 => Some(Side::Left),
            _ => None,
        }
    }
}

/// The commands written after connecting, each with the milliseconds to
/// wait before it: player light 1, the motion sensors' feature mask
/// (0x2F: buttons, IMU, battery) set, then after half a second
/// activated, everything-imu's sequence validated on hardware (joy2-rs'
/// extra step 03 left the motion block empty on a real Joy-Con), then a
/// short buzz to say it is ready.
pub fn init_commands() -> Vec<(Vec<u8>, u32)> {
    let mut led = vec![0x09, 0x91, 0x00, 0x07, 0x00, 0x08, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00];
    led[8] = 0x01;
    let motion = |step: u8| vec![0x0C, 0x91, 0x01, step, 0x00, 0x04, 0x00, 0x00, 0x2F, 0x00, 0x00, 0x00];
    vec![
        (led, 50),
        (motion(0x02), 50),
        (motion(0x04), 500),
        (vec![0x0A, 0x91, 0x01, 0x02, 0x00, 0x04, 0x00, 0x00, 0x03, 0x00, 0x00, 0x00], 100),
    ]
}

/// The buttons each side reports: key name, byte, mask.
const RIGHT_BUTTONS: [(&str, usize, u8); 12] = [
    ("JOY_Y", 4, 0x01),
    ("JOY_X", 4, 0x02),
    ("JOY_B", 4, 0x04),
    ("JOY_A", 4, 0x08),
    ("JOY_RSR", 4, 0x10),
    ("JOY_RSL", 4, 0x20),
    ("JOY_R", 4, 0x40),
    ("JOY_ZR", 4, 0x80),
    ("JOY_PLUS", 5, 0x02),
    ("JOY_RSTICK", 5, 0x04),
    ("JOY_HOME", 5, 0x10),
    ("JOY_C", 5, 0x40),
];

const LEFT_BUTTONS: [(&str, usize, u8); 11] = [
    ("JOY_MINUS", 5, 0x01),
    ("JOY_LSTICK", 5, 0x08),
    ("JOY_CAPTURE", 5, 0x20),
    ("JOY_DOWN", 6, 0x01),
    ("JOY_UP", 6, 0x02),
    ("JOY_RIGHT", 6, 0x04),
    ("JOY_LEFT", 6, 0x08),
    ("JOY_LSR", 6, 0x10),
    ("JOY_LSL", 6, 0x20),
    ("JOY_L", 6, 0x40),
    ("JOY_ZL", 6, 0x80),
];

/// The stick's four directions as keys, per side: up, down, left, right.
const RIGHT_STICK: [&str; 4] = ["JOY_R_UP", "JOY_R_DOWN", "JOY_R_LEFT", "JOY_R_RIGHT"];
const LEFT_STICK: [&str; 4] = ["JOY_L_UP", "JOY_L_DOWN", "JOY_L_LEFT", "JOY_L_RIGHT"];

/// One input report, decoded.
#[derive(Debug, Clone, PartialEq)]
pub struct Report {
    /// Bytes 4 to 6, as [`RIGHT_BUTTONS`] and [`LEFT_BUTTONS`] read them.
    pub buttons: [u8; 3],
    /// The side's stick, -1 to 1, right and up positive.
    pub stick: (f32, f32),
    /// In g, body axes.
    pub accel: [f32; 3],
    /// In radians per second, body axes.
    pub gyro: [f32; 3],
}

/// The gyroscope's full scale: ±2000 degrees a second (SDL's 34.8 rad/s
/// coefficient for the usual firmware).
const GYRO_SCALE: f32 = 34.8 / i16::MAX as f32;

/// A report's fields, `None` when it is too short (before the motion
/// commands, or a short MTU).
pub fn parse(side: Side, data: &[u8]) -> Option<Report> {
    if data.len() < 0x3C {
        return None;
    }
    let i16_at = |at: usize| i16::from_le_bytes([data[at], data[at + 1]]) as f32;
    let stick_at = match side {
        Side::Right => 13,
        Side::Left => 10,
    };
    let raw_x = u16::from(data[stick_at]) | (u16::from(data[stick_at + 1] & 0x0F) << 8);
    let raw_y = u16::from(data[stick_at + 1] >> 4) | (u16::from(data[stick_at + 2]) << 4);
    // Centred near 2048, about ±1250 to the edges (factory calibration
    // varies; only thresholds use it).
    let axis = |raw: u16| ((f32::from(raw) - 2048.0) / 1250.0).clamp(-1.0, 1.0);
    Some(Report {
        buttons: [data[4], data[5], data[6]],
        stick: (axis(raw_x), axis(raw_y)),
        accel: [i16_at(0x30) / 4096.0, i16_at(0x32) / 4096.0, i16_at(0x34) / 4096.0],
        gyro: [i16_at(0x36) * GYRO_SCALE, i16_at(0x38) * GYRO_SCALE, i16_at(0x3A) * GYRO_SCALE],
    })
}

fn dot(a: [f32; 3], b: [f32; 3]) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn cross(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}

fn normalized(a: [f32; 3]) -> Option<[f32; 3]> {
    let length = dot(a, a).sqrt();
    (length > 1e-3).then(|| [a[0] / length, a[1] / length, a[2] / length])
}

/// The view's turn about gravity (yaw, left positive) and about the
/// horizontal axis across `pointing` (pitch, up positive), in radians per
/// second, from the body rates `gyro` and the body's `up` (unit, from the
/// accelerometer). No pitch while `pointing` is near vertical.
pub fn aim_rates(gyro: [f32; 3], up: [f32; 3], pointing: [f32; 3]) -> (f32, f32) {
    let yaw = dot(gyro, up);
    // Turning about p × u lifts p towards u.
    let pitch = normalized(cross(pointing, up)).filter(|_| dot(pointing, up).abs() < 0.95).map_or(0.0, |right| dot(gyro, right));
    (yaw, pitch)
}

/// How long the Joy-Con must lie still before its bias is measured, in
/// seconds, and how still (radians per second, from the current bias).
const STILL_TIME: f32 = 1.0;
const STILL_RATE: f32 = 0.06;
/// Rates below this (after the bias) count as none, against drift.
const DEAD_RATE: f32 = 0.01;

/// One Joy-Con's running state.
#[derive(Debug, Default)]
struct Pad {
    connected: bool,
    /// Reports received, the last one's length and its decoding, for
    /// the menus' readout ([`readout`]).
    reports: u64,
    length: usize,
    last: Option<Report>,
    /// The last report's bytes, and the command responses: how many and
    /// the last one, for the readout.
    raw: Vec<u8>,
    responses: u64,
    /// The first command responses (up to 8), and every button bit seen
    /// set since the connection.
    response: Vec<Vec<u8>>,
    seen: [u8; 4],
    buttons: [u8; 3],
    stick_keys: [bool; 4],
    /// Low-passed accelerometer, g.
    gravity: Option<[f32; 3]>,
    bias: [f32; 3],
    /// Sum and count of the raw rates while still, and for how long.
    still_sum: [f32; 3],
    still_count: u32,
    still_time: f32,
    /// The time between reports, averaged (BLE delivers them in bursts).
    interval: Option<f32>,
    previous: Option<Instant>,
}

/// The connection's state, as the menus show it.
#[derive(Debug, Clone, PartialEq, Default)]
pub enum Status {
    /// Not asked to connect.
    #[default]
    Off,
    /// Asked Android for the Bluetooth permissions.
    Permission,
    /// Bluetooth is off.
    BluetoothOff,
    /// Location is off (Android 11 and older find no device without it).
    LocationOff,
    Searching,
    /// The given sides are connected (right, left); searching goes on
    /// while one is missing, for 30 seconds.
    Connected(bool, bool),
    /// Something failed; the text says what.
    Failed(String),
}

/// Everything the Java callbacks write and the game reads.
#[derive(Debug, Default)]
struct Tracker {
    pads: [Pad; 2],
    status: Status,
    /// The turn since the last [`take_turn`], radians: yaw, pitch; and
    /// the same since the last [`take_pointer`] (the menus' pointer).
    turn: (f32, f32),
    pointer: (f32, f32),
    /// Key changes since the last [`take_keys`].
    keys: Vec<(&'static str, bool)>,
    /// The pointing axis (body, unit) for the next reports.
    pointing: [f32; 3],
}

impl Tracker {
    fn report(&mut self, side: Side, data: &[u8], now: Instant) {
        let pad = &mut self.pads[side as usize];
        pad.reports += 1;
        pad.length = data.len();
        pad.raw = data.to_vec();
        for (seen, byte) in pad.seen.iter_mut().zip(data.iter().skip(4)) {
            *seen |= byte;
        }
        let Some(report) = parse(side, data) else { return };
        pad.last = Some(report.clone());
        let pointing = self.pointing;
        let pad = &mut self.pads[side as usize];
        pad.connected = true;
        // Buttons and stick directions that changed.
        let buttons: &[(&'static str, usize, u8)] = match side {
            Side::Right => &RIGHT_BUTTONS,
            Side::Left => &LEFT_BUTTONS,
        };
        for &(name, byte, mask) in buttons {
            let (was, is) = (pad.buttons[byte - 4] & mask != 0, report.buttons[byte - 4] & mask != 0);
            if was != is {
                self.keys.push((name, is));
            }
        }
        pad.buttons = report.buttons;
        let names = match side {
            Side::Right => RIGHT_STICK,
            Side::Left => LEFT_STICK,
        };
        let (x, y) = report.stick;
        for (n, value) in [y, -y, -x, x].into_iter().enumerate() {
            // Pressed past half way, released under a third: no flicker
            // at the threshold.
            let held = if pad.stick_keys[n] { value > 0.35 } else { value > 0.5 };
            if held != pad.stick_keys[n] {
                pad.stick_keys[n] = held;
                self.keys.push((names[n], held));
            }
        }
        // The time this report stands for.
        let gap = pad.previous.map_or(0.016, |l| now.duration_since(l).as_secs_f32()).clamp(0.002, 0.1);
        pad.previous = Some(now);
        let interval = pad.interval.map_or(gap, |i| i + 0.1 * (gap - i)).clamp(0.004, 0.05);
        pad.interval = Some(interval);
        // Gravity, smoothed over a few reports.
        let gravity = pad.gravity.map_or(report.accel, |g| std::array::from_fn(|i| g[i] + 0.1 * (report.accel[i] - g[i])));
        pad.gravity = Some(gravity);
        // The bias, measured while the Joy-Con lies still.
        let rate: [f32; 3] = std::array::from_fn(|i| report.gyro[i] - pad.bias[i]);
        if dot(rate, rate).sqrt() < STILL_RATE {
            pad.still_time += interval;
            pad.still_count += 1;
            for i in 0..3 {
                pad.still_sum[i] += report.gyro[i];
            }
            if pad.still_time >= STILL_TIME {
                pad.bias = std::array::from_fn(|i| pad.still_sum[i] / pad.still_count as f32);
            }
        } else {
            pad.still_time = 0.0;
            pad.still_count = 0;
            pad.still_sum = [0.0; 3];
        }
        let Some(up) = normalized(gravity) else { return };
        let (yaw, pitch) = aim_rates(rate, up, pointing);
        let dead = |r: f32| if r.abs() < DEAD_RATE { 0.0 } else { r };
        let (yaw, pitch) = (dead(yaw) * interval, dead(pitch) * interval);
        self.turn.0 += yaw;
        self.turn.1 += pitch;
        self.pointer.0 += yaw;
        self.pointer.1 += pitch;
    }

    fn state(&mut self, side: Option<Side>, state: i32, text: String) {
        if let (Some(side), 3) = (side, state) {
            // Disconnected: its held keys go up.
            let pad = &mut self.pads[side as usize];
            let (buttons, names): (&[(&'static str, usize, u8)], [&'static str; 4]) = match side {
                Side::Right => (&RIGHT_BUTTONS, RIGHT_STICK),
                Side::Left => (&LEFT_BUTTONS, LEFT_STICK),
            };
            for &(name, byte, mask) in buttons {
                if pad.buttons[byte - 4] & mask != 0 {
                    self.keys.push((name, false));
                }
            }
            for (n, held) in pad.stick_keys.iter().enumerate() {
                if *held {
                    self.keys.push((names[n], false));
                }
            }
            *pad = Pad::default();
        }
        let connected = (self.pads[0].connected, self.pads[1].connected);
        self.status = match state {
            // 0: searching; 1: connecting; 2: ready; 3: disconnected.
            0 | 1 if connected == (false, false) => Status::Searching,
            2 => Status::Connected(connected.0 || side == Some(Side::Right), connected.1 || side == Some(Side::Left)),
            // 4: search over.
            4 if connected == (false, false) => Status::Off,
            5 => Status::Permission,
            6 => Status::BluetoothOff,
            7 => Status::LocationOff,
            8 => Status::Failed(text),
            _ if connected != (false, false) => Status::Connected(connected.0, connected.1),
            _ => Status::Off,
        };
        if let Status::Connected(right, left) = &mut self.status {
            // A side marked ready before its first report counts too.
            *right |= side == Some(Side::Right) && state == 2;
            *left |= side == Some(Side::Left) && state == 2;
        }
    }
}

static TRACKER: Mutex<Option<Tracker>> = Mutex::new(None);

fn with<T>(f: impl FnOnce(&mut Tracker) -> T) -> T {
    let mut guard = TRACKER.lock().unwrap_or_else(|e| e.into_inner());
    f(guard.get_or_insert_with(|| Tracker { pointing: [1.0, 0.0, 0.0], ..Tracker::default() }))
}

/// An input report from the Joy-Con in `slot` (0 right, 1 left).
pub fn on_report(slot: i32, data: &[u8]) {
    if let Some(side) = Side::from_slot(slot) {
        with(|t| t.report(side, data, Instant::now()));
    }
}

/// A change of the connection, from the Java class: `slot` -1 for the
/// search as a whole, `state` as [`Tracker::state`] reads it.
pub fn on_state(slot: i32, state: i32, text: String) {
    with(|t| t.state(Side::from_slot(slot), state, text));
}

/// The turn since the last call (radians: yaw left positive, pitch up
/// positive); `pointing` is the body axis the Joy-Con points along, for
/// the reports to come.
pub fn take_turn(pointing: [f32; 3]) -> (f32, f32) {
    with(|t| {
        t.pointing = normalized(pointing).unwrap_or([1.0, 0.0, 0.0]);
        std::mem::take(&mut t.turn)
    })
}

/// The turn since the last call, as [`take_turn`] gives it but kept apart:
/// the menus move their pointer with it while the game does not aim.
pub fn take_pointer() -> (f32, f32) {
    with(|t| std::mem::take(&mut t.pointer))
}

/// The connected Joy-Cons' sticks pushed furthest up or down, -1 to 1 (up
/// positive), for the menus' scrolling; `None` with none connected.
pub fn stick_y() -> Option<f32> {
    with(|t| {
        t.pads.iter().filter(|p| p.connected).filter_map(|p| p.last.as_ref().map(|r| r.stick.1)).max_by(|a, b| a.abs().total_cmp(&b.abs()))
    })
}

/// The key changes since the last call, in order.
pub fn take_keys() -> Vec<(&'static str, bool)> {
    with(|t| std::mem::take(&mut t.keys))
}

/// The connection's state.
pub fn status() -> Status {
    with(|t| t.status.clone())
}

/// Bytes as hex, 16 to a line, each line led by its offset.
fn hex(bytes: &[u8]) -> String {
    bytes
        .chunks(16)
        .enumerate()
        .map(|(n, line)| format!("{:02X}: {}", n * 16, line.iter().map(|b| format!("{b:02X}")).collect::<Vec<_>>().join(" ")))
        .collect::<Vec<_>>()
        .join("\n")
}

/// The lines the menus show per Joy-Con that sent anything: the reports
/// (how many, their length, the last one's buttons in hex, stick,
/// accelerometer in g and gyroscope in radians per second after the
/// measured drift), the command responses, and the raw bytes.
pub fn readout() -> Vec<String> {
    with(|t| {
        let mut lines = Vec::new();
        for (p, side) in t.pads.iter().zip(["Right", "Left"]) {
            if p.reports == 0 && p.responses == 0 {
                continue;
            }
            lines.extend(describe(p, side));
            lines.push(format!("{side}: buttons seen since connecting: {:02X} {:02X} {:02X} {:02X}", p.seen[0], p.seen[1], p.seen[2], p.seen[3]));
            lines.push(format!("{side}: {} command responses:", p.responses));
            lines.extend(p.response.iter().map(|r| r.iter().take(16).map(|b| format!("{b:02X}")).collect::<Vec<_>>().join(" ")));
            if !p.raw.is_empty() {
                lines.push(hex(&p.raw));
            }
        }
        lines
    })
}

/// [`readout`]'s line for one Joy-Con's reports.
fn describe(p: &Pad, side: &str) -> Option<String> {
    (p.reports > 0).then(|| match &p.last {
                Some(r) => format!(
                    "{side}: {} reports of {} bytes · buttons {:02X} {:02X} {:02X} · stick {:+.2} {:+.2} · accel {:+.2} {:+.2} {:+.2} · gyro {:+.2} {:+.2} {:+.2}",
                    p.reports,
                    p.length,
                    r.buttons[0],
                    r.buttons[1],
                    r.buttons[2],
                    r.stick.0,
                    r.stick.1,
                    r.accel[0],
                    r.accel[1],
                    r.accel[2],
                    r.gyro[0] - p.bias[0],
                    r.gyro[1] - p.bias[1],
                    r.gyro[2] - p.bias[2],
                ),
        None => format!("{side}: {} reports of {} bytes, too short to read (60 expected)", p.reports, p.length),
    })
}

/// A command response from the Joy-Con in `slot`: kept for the readout.
pub fn on_response(slot: i32, data: &[u8]) {
    if let Some(side) = Side::from_slot(slot) {
        with(|t| {
            let pad = &mut t.pads[side as usize];
            pad.responses += 1;
            if pad.response.len() < 8 {
                pad.response.push(data.to_vec());
            }
        });
    }
}

/// The direction gravity pulls up in, in the body axes of the connected
/// Joy-Con (the right one first): pointing it at the ceiling makes this
/// the pointing axis (`joycon_calibrate`).
pub fn up() -> Option<[f32; 3]> {
    with(|t| t.pads.iter().filter(|p| p.connected).find_map(|p| p.gravity.and_then(normalized)))
}

/// Look for Joy-Cons and connect to them (Android); the state follows in
/// [`status`].
pub fn connect() {
    #[cfg(target_os = "android")]
    android::start();
    #[cfg(not(target_os = "android"))]
    with(|t| t.status = Status::Failed("Joy-Cons connect on Android only for now".into()));
}

/// The Java side: raw JNI, the class loaded through the activity's class
/// loader (a native thread's `FindClass` sees only the system's classes).
#[cfg(target_os = "android")]
pub mod android {
    use jni_sys::*;
    use std::ffi::c_void;
    use std::sync::OnceLock;

    /// The VM, the activity and the class (global references), as
    /// addresses.
    struct Java {
        vm: usize,
        activity: usize,
        class: usize,
    }

    static JAVA: OnceLock<Java> = OnceLock::new();

    /// Load `org.rexuiz.viewer.Joycon2` and register its native methods;
    /// `vm` and `activity` from android-activity. Errors are printed: the
    /// Joy-Cons are then off.
    pub fn init(vm: *mut c_void, activity: *mut c_void) {
        // SAFETY: the pointers are android-activity's, valid for the
        // process; each JNI call is checked for an exception.
        unsafe {
            let vm = vm as *mut JavaVM;
            let Some(env) = attach(vm) else { return };
            let activity = activity as jobject;
            let Some(class) = load_class(env, activity, "org.rexuiz.viewer.Joycon2") else {
                eprintln!("Joy-Con: the Java class is missing");
                return;
            };
            let methods = [
                JNINativeMethod { name: c"onReport".as_ptr() as *mut _, signature: c"(I[B)V".as_ptr() as *mut _, fnPtr: on_report as *mut c_void },
                JNINativeMethod { name: c"onResponse".as_ptr() as *mut _, signature: c"(I[B)V".as_ptr() as *mut _, fnPtr: on_response as *mut c_void },
                JNINativeMethod { name: c"onState".as_ptr() as *mut _, signature: c"(IILjava/lang/String;)V".as_ptr() as *mut _, fnPtr: on_state as *mut c_void },
            ];
            if ((**env).v1_1.RegisterNatives)(env, class, methods.as_ptr(), methods.len() as jint) != 0 || check(env) {
                eprintln!("Joy-Con: cannot register the native methods");
                return;
            }
            let activity = ((**env).v1_1.NewGlobalRef)(env, activity);
            let class = ((**env).v1_1.NewGlobalRef)(env, class);
            let _ = JAVA.set(Java { vm: vm as usize, activity: activity as usize, class: class as usize });
        }
    }

    /// The JNI environment of this thread, attaching it if needed.
    unsafe fn attach(vm: *mut JavaVM) -> Option<*mut JNIEnv> {
        let mut env: *mut c_void = std::ptr::null_mut();
        // SAFETY: `vm` is the process's VM.
        let attached = unsafe { ((**vm).v1_2.AttachCurrentThread)(vm, &mut env, std::ptr::null_mut()) };
        (attached == JNI_OK && !env.is_null()).then_some(env as *mut JNIEnv)
    }

    /// Whether an exception is pending; it is printed and cleared.
    unsafe fn check(env: *mut JNIEnv) -> bool {
        // SAFETY: `env` is this thread's.
        unsafe {
            if ((**env).v1_2.ExceptionCheck)(env) == JNI_TRUE {
                ((**env).v1_1.ExceptionDescribe)(env);
                ((**env).v1_1.ExceptionClear)(env);
                return true;
            }
        }
        false
    }

    /// `activity.getClassLoader().loadClass(name)`.
    unsafe fn load_class(env: *mut JNIEnv, activity: jobject, name: &str) -> Option<jclass> {
        // SAFETY: `env` is this thread's, `activity` a live reference.
        unsafe {
            let e = &**env;
            let activity_class = (e.v1_1.GetObjectClass)(env, activity);
            let get_loader = (e.v1_1.GetMethodID)(env, activity_class, c"getClassLoader".as_ptr(), c"()Ljava/lang/ClassLoader;".as_ptr());
            if check(env) || get_loader.is_null() {
                return None;
            }
            let loader = (e.v1_1.CallObjectMethodA)(env, activity, get_loader, std::ptr::null());
            if check(env) || loader.is_null() {
                return None;
            }
            let loader_class = (e.v1_1.GetObjectClass)(env, loader);
            let load = (e.v1_1.GetMethodID)(env, loader_class, c"loadClass".as_ptr(), c"(Ljava/lang/String;)Ljava/lang/Class;".as_ptr());
            if check(env) || load.is_null() {
                return None;
            }
            let name = std::ffi::CString::new(name).ok()?;
            let jname = (e.v1_1.NewStringUTF)(env, name.as_ptr());
            let args = [jvalue { l: jname }];
            let class = (e.v1_1.CallObjectMethodA)(env, loader, load, args.as_ptr());
            if check(env) || class.is_null() {
                return None;
            }
            Some(class as jclass)
        }
    }

    /// Call the static method `name` with signature `signature`.
    unsafe fn call_static(env: *mut JNIEnv, java: &Java, name: &std::ffi::CStr, signature: &std::ffi::CStr, args: &[jvalue]) {
        // SAFETY: `env` is this thread's; the class is a global reference.
        unsafe {
            let class = java.class as jclass;
            let method = ((**env).v1_1.GetStaticMethodID)(env, class, name.as_ptr(), signature.as_ptr());
            if check(env) || method.is_null() {
                return;
            }
            ((**env).v1_1.CallStaticVoidMethodA)(env, class, method, args.as_ptr());
            check(env);
        }
    }

    /// `Joycon2.start(activity)`: permissions, Bluetooth, then the search.
    pub fn start() {
        let Some(java) = JAVA.get() else {
            super::on_state(-1, 8, "the Joy-Con code did not load".into());
            return;
        };
        // SAFETY: from the app's thread; the references are global.
        unsafe {
            let Some(env) = attach(java.vm as *mut JavaVM) else { return };
            call_static(env, java, c"start", c"(Landroid/app/Activity;)V", &[jvalue { l: java.activity as jobject }]);
        }
    }

    /// `Updater.install(activity, path)` ([`crate::update`]): hand the
    /// APK at `path` to the package installer. Called from the update's
    /// thread, attached for the call and detached after (ART aborts on a
    /// native thread ending attached). An error says what Java answered.
    pub fn install_update(path: &std::path::Path) -> anyhow::Result<()> {
        let java = JAVA.get().ok_or_else(|| anyhow::anyhow!("the app's Java code did not load"))?;
        let vm = java.vm as *mut JavaVM;
        // SAFETY: the references are global; this thread is attached
        // here, each call checked for an exception, and detached after.
        unsafe {
            let env = attach(vm).ok_or_else(|| anyhow::anyhow!("cannot attach to the Java VM"))?;
            let result = (|| {
                let class = load_class(env, java.activity as jobject, "org.rexuiz.viewer.Updater").ok_or_else(|| anyhow::anyhow!("the updater class is missing"))?;
                let method = ((**env).v1_1.GetStaticMethodID)(env, class, c"install".as_ptr(), c"(Landroid/app/Activity;Ljava/lang/String;)Ljava/lang/String;".as_ptr());
                if check(env) || method.is_null() {
                    anyhow::bail!("the updater has no install method");
                }
                let text = std::ffi::CString::new(path.to_string_lossy().into_owned())?;
                let jpath = ((**env).v1_1.NewStringUTF)(env, text.as_ptr());
                let args = [jvalue { l: java.activity as jobject }, jvalue { l: jpath }];
                let answer = ((**env).v1_1.CallStaticObjectMethodA)(env, class, method, args.as_ptr());
                if check(env) {
                    anyhow::bail!("the installer threw an exception");
                }
                if answer.is_null() {
                    return Ok(());
                }
                let chars = ((**env).v1_1.GetStringUTFChars)(env, answer, std::ptr::null_mut());
                let message = std::ffi::CStr::from_ptr(chars).to_string_lossy().into_owned();
                ((**env).v1_1.ReleaseStringUTFChars)(env, answer, chars);
                Err(anyhow::anyhow!(message))
            })();
            ((**vm).v1_1.DetachCurrentThread)(vm);
            result
        }
    }

    /// `Haptics.vibrate(activity, ms, amplitude)` ([`crate::haptics`]),
    /// from the app's thread. Nothing when the Java code did not load.
    pub fn vibrate(ms: i32, amplitude: i32) {
        static HAPTICS: OnceLock<usize> = OnceLock::new();
        let Some(java) = JAVA.get() else { return };
        // SAFETY: from the app's thread, attached for good like the
        // Joy-Con calls; the references are global, each call checked.
        unsafe {
            let Some(env) = attach(java.vm as *mut JavaVM) else { return };
            let class = match HAPTICS.get() {
                Some(&c) => c as jclass,
                None => {
                    let Some(local) = load_class(env, java.activity as jobject, "org.rexuiz.viewer.Haptics") else { return };
                    let global = ((**env).v1_1.NewGlobalRef)(env, local);
                    let _ = HAPTICS.set(global as usize);
                    global as jclass
                }
            };
            let method = ((**env).v1_1.GetStaticMethodID)(env, class, c"vibrate".as_ptr(), c"(Landroid/app/Activity;II)V".as_ptr());
            if check(env) || method.is_null() {
                return;
            }
            let args = [jvalue { l: java.activity as jobject }, jvalue { i: ms }, jvalue { i: amplitude }];
            ((**env).v1_1.CallStaticVoidMethodA)(env, class, method, args.as_ptr());
            check(env);
        }
    }

    /// `Joycon2.send(slot, bytes, delayMs)` on the calling thread's `env`.
    unsafe fn send(env: *mut JNIEnv, slot: jint, bytes: &[u8], delay_ms: u32) {
        let Some(java) = JAVA.get() else { return };
        // SAFETY: `env` is the caller's (a Java callback's thread).
        unsafe {
            let array = ((**env).v1_1.NewByteArray)(env, bytes.len() as jsize);
            if array.is_null() || check(env) {
                return;
            }
            ((**env).v1_1.SetByteArrayRegion)(env, array, 0, bytes.len() as jsize, bytes.as_ptr() as *const jbyte);
            call_static(env, java, c"send", c"(I[BI)V", &[jvalue { i: slot }, jvalue { l: array }, jvalue { i: delay_ms as jint }]);
            ((**env).v1_1.DeleteLocalRef)(env, array);
        }
    }

    /// A Java `byte[]`'s contents; `None` after an exception.
    unsafe fn bytes(env: *mut JNIEnv, array: jbyteArray) -> Option<Vec<u8>> {
        // SAFETY: `env` is this thread's, `array` a live array.
        unsafe {
            let length = ((**env).v1_1.GetArrayLength)(env, array).max(0) as usize;
            let mut data = vec![0u8; length];
            ((**env).v1_1.GetByteArrayRegion)(env, array, 0, length as jsize, data.as_mut_ptr() as *mut jbyte);
            (!check(env)).then_some(data)
        }
    }

    /// `Joycon2.onReport(int slot, byte[] report)`.
    extern "system" fn on_report(env: *mut JNIEnv, _class: jclass, slot: jint, report: jbyteArray) {
        // SAFETY: called by the VM with this thread's `env` and a live
        // array.
        if let Some(data) = unsafe { bytes(env, report) } {
            super::on_report(slot, &data);
        }
    }

    /// `Joycon2.onResponse(int slot, byte[] response)`.
    extern "system" fn on_response(env: *mut JNIEnv, _class: jclass, slot: jint, response: jbyteArray) {
        // SAFETY: as `on_report`.
        if let Some(data) = unsafe { bytes(env, response) } {
            super::on_response(slot, &data);
        }
    }

    /// `Joycon2.onState(int slot, int state, String text)`; a Joy-Con
    /// ready (state 2) gets [`super::init_commands`].
    extern "system" fn on_state(env: *mut JNIEnv, _class: jclass, slot: jint, state: jint, text: jstring) {
        // SAFETY: as `on_report`.
        let text = unsafe {
            if text.is_null() {
                String::new()
            } else {
                let chars = ((**env).v1_1.GetStringUTFChars)(env, text, std::ptr::null_mut());
                let s = std::ffi::CStr::from_ptr(chars).to_string_lossy().into_owned();
                ((**env).v1_1.ReleaseStringUTFChars)(env, text, chars);
                s
            }
        };
        if state == 2 {
            for (bytes, delay) in super::init_commands() {
                // SAFETY: this thread's `env`.
                unsafe { send(env, slot, &bytes, delay) };
            }
        }
        super::on_state(slot, state, text);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A report with `buttons` at 4..7, the stick bytes, an accelerometer
    /// reading and gyroscope rates (raw).
    fn report(buttons: [u8; 3], stick_at: usize, stick: [u8; 3], accel: [i16; 3], gyro: [i16; 3]) -> Vec<u8> {
        let mut data = vec![0u8; 0x3C];
        data[4..7].copy_from_slice(&buttons);
        data[stick_at..stick_at + 3].copy_from_slice(&stick);
        for (i, v) in accel.iter().enumerate() {
            data[0x30 + 2 * i..0x32 + 2 * i].copy_from_slice(&v.to_le_bytes());
        }
        for (i, v) in gyro.iter().enumerate() {
            data[0x36 + 2 * i..0x38 + 2 * i].copy_from_slice(&v.to_le_bytes());
        }
        data
    }

    /// The 12-bit stick pair for `x` and `y`.
    fn stick(x: u16, y: u16) -> [u8; 3] {
        [(x & 0xFF) as u8, ((x >> 8) & 0x0F) as u8 | ((y & 0x0F) << 4) as u8, (y >> 4) as u8]
    }

    #[test]
    fn advertisements_tell_the_side() {
        assert_eq!(Side::from_manufacturer_data(&[0x01, 0x00, 0x03, 0x7e, 0x05, 0x66, 0x00]), Some(Side::Right));
        assert_eq!(Side::from_manufacturer_data(&[0x01, 0x00, 0x03, 0x7e, 0x05, 0x67]), Some(Side::Left));
        // A Pro Controller 2, another maker, too short.
        assert_eq!(Side::from_manufacturer_data(&[0x01, 0x00, 0x03, 0x7e, 0x05, 0x69]), None);
        assert_eq!(Side::from_manufacturer_data(&[0x02, 0x00, 0x03, 0x7e, 0x05, 0x66]), None);
        assert_eq!(Side::from_manufacturer_data(&[0x01, 0x00, 0x03]), None);
    }

    #[test]
    fn reports_decode() {
        let data = report([0x88, 0x10, 0x00], 13, stick(2048 + 1250, 2048), [0, 0, 4096], [940, 0, -940]);
        let r = parse(Side::Right, &data).unwrap();
        assert_eq!(r.buttons, [0x88, 0x10, 0x00]);
        assert!((r.stick.0 - 1.0).abs() < 1e-3 && r.stick.1.abs() < 1e-3);
        assert_eq!(r.accel, [0.0, 0.0, 1.0]);
        // 940 raw is about 1 rad/s.
        assert!((r.gyro[0] - 0.998).abs() < 0.01 && (r.gyro[2] + 0.998).abs() < 0.01);
        // The left stick is three bytes earlier; short reports are none.
        let left = parse(Side::Left, &report([0; 3], 10, stick(2048, 2048 - 1250), [0; 3], [0; 3])).unwrap();
        assert!((left.stick.1 + 1.0).abs() < 1e-3);
        assert_eq!(parse(Side::Right, &data[..0x30]), None);
        // The commands: the motion mask's three steps in order.
        let steps: Vec<u8> = init_commands().iter().filter(|(c, _)| c[0] == 0x0C).map(|(c, _)| c[3]).collect();
        assert_eq!(steps, [0x02, 0x04]);
    }

    #[test]
    fn aim_follows_gravity_whatever_the_grip() {
        // Up along z, pointing along x: yaw is the rate about z, pitch
        // the rate about x × z = -y.
        let (yaw, pitch) = aim_rates([0.0, -2.0, 3.0], [0.0, 0.0, 1.0], [1.0, 0.0, 0.0]);
        assert!((yaw - 3.0).abs() < 1e-6 && (pitch - 2.0).abs() < 1e-6);
        // Rolled a quarter turn (up along y): the same turns, other axes.
        let (yaw, pitch) = aim_rates([0.0, 3.0, 2.0], [0.0, 1.0, 0.0], [1.0, 0.0, 0.0]);
        assert!((yaw - 3.0).abs() < 1e-6 && (pitch - 2.0).abs() < 1e-6);
        // Pointing straight up: no pitch to tell.
        assert_eq!(aim_rates([1.0, 1.0, 1.0], [1.0, 0.0, 0.0], [1.0, 0.0, 0.0]).1, 0.0);
    }

    #[test]
    fn keys_bias_and_turns() {
        let mut t = Tracker { pointing: [1.0, 0.0, 0.0], ..Tracker::default() };
        let start = Instant::now();
        let at = |ms: u64| start + std::time::Duration::from_millis(ms);
        // ZR and A down, the stick pushed up.
        t.report(Side::Right, &report([0x88, 0, 0], 13, stick(2048, 2048 + 1000), [0, 0, 4096], [20, 0, 20]), at(0));
        let keys = std::mem::take(&mut t.keys);
        assert!(keys.contains(&("JOY_ZR", true)) && keys.contains(&("JOY_A", true)) && keys.contains(&("JOY_R_UP", true)));
        // Still, with a small bias, for over a second: the bias is
        // measured and no turn is left.
        for n in 1..=80u64 {
            t.report(Side::Right, &report([0x88, 0, 0], 13, stick(2048, 2048 + 1000), [0, 0, 4096], [20, 0, 20]), at(16 * n));
        }
        assert!(t.keys.is_empty());
        assert!((t.pads[0].bias[2] - 20.0 * GYRO_SCALE).abs() < 1e-4);
        t.turn = (0.0, 0.0);
        // Turning left at about 1 rad/s for 0.32 s.
        for n in 81..=100u64 {
            t.report(Side::Right, &report([0x88, 0, 0], 13, stick(2048, 2048 + 1000), [0, 0, 4096], [20, 0, 960]), at(16 * n));
        }
        assert!((t.turn.0 - 0.32).abs() < 0.05, "{:?}", t.turn);
        // Released, and the stick back: the keys go up; a disconnection
        // lets go of what is still held.
        t.report(Side::Right, &report([0x80, 0, 0], 13, stick(2048, 2048), [0, 0, 4096], [20, 0, 20]), at(1700));
        assert_eq!(std::mem::take(&mut t.keys), [("JOY_A", false), ("JOY_R_UP", false)]);
        t.state(Some(Side::Right), 3, String::new());
        assert_eq!(t.keys, [("JOY_ZR", false)]);
        assert_eq!(t.status, Status::Off);
    }
}
