//! Aiming by turning the phone (Android): the gyroscope's turn rates,
//! integrated in a sensor thread, turn the view as the mouse does.
//!
//! Android's sensor axes are the device's in its natural (portrait)
//! position: x right, y up, z out of the screen, rates in radians per
//! second, positive counter-clockwise about each axis. The app is in
//! landscape either way up (`sensorLandscape`), which the accelerometer
//! tells: gravity along +x when the device's top is on the left
//! (`ROTATION_90`), along -x the other way. In the screen's frame, up is
//! then +x or -x and right -y or +y, and
//!
//! - turning about the screen's up axis turns the view left (yaw up),
//! - turning about the screen's right axis tilts the view up (pitch up),
//!
//! whatever the phone's tilt, as mobile shooters do.

// Only Android starts the sensor thread.
#![cfg_attr(not(target_os = "android"), allow(dead_code))]

use std::sync::{Mutex, OnceLock};

/// The view's turn since the last [`take`], in radians: yaw (left
/// positive) and pitch (up positive).
#[derive(Debug, Default, Clone, Copy, PartialEq)]
pub struct Turn {
    pub yaw: f32,
    pub pitch: f32,
}

/// The rates about the screen's up and right axes (radians per second)
/// from the device's `rates` (x, y, z), with `up_sign` +1 when the
/// device's top is on the left (gravity along +x), -1 the other way.
pub fn screen_rates(rates: [f32; 3], up_sign: f32) -> (f32, f32) {
    // Up = up_sign * x, right = -up_sign * y.
    (up_sign * rates[0], -up_sign * rates[1])
}

/// Which way up the landscape screen is, from the accelerometer's x
/// (metres per second squared, gravity read as +9.8 upwards): +1, -1, or
/// `previous` while the phone lies too flat to tell.
pub fn up_sign(accel_x: f32, previous: f32) -> f32 {
    if accel_x > 2.0 {
        1.0
    } else if accel_x < -2.0 {
        -1.0
    } else {
        previous
    }
}

/// The turn gathered by the sensor thread.
struct Shared {
    turn: Turn,
    up_sign: f32,
}

static SHARED: OnceLock<Mutex<Shared>> = OnceLock::new();

/// Whether aiming by turning the phone is on (`viewer_gyro`): off, the
/// sensor thread turns the sensors off, so they draw no power.
static ENABLED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(true);

/// Turn the sensors on or off ([`ENABLED`]); cheap enough for each frame.
pub fn set_enabled(on: bool) {
    ENABLED.store(on, std::sync::atomic::Ordering::Relaxed);
}

/// The turn since the last call, and none until the sensor thread runs
/// ([`start`]; never off Android).
pub fn take() -> Turn {
    SHARED.get().and_then(|s| s.lock().ok()).map(|mut s| std::mem::take(&mut s.turn)).unwrap_or_default()
}

/// Start the sensor thread once (Android with a gyroscope); `false`
/// when there is none.
pub fn start() -> bool {
    #[cfg(target_os = "android")]
    {
        if SHARED.get().is_some() {
            return true;
        }
        let _ = SHARED.set(Mutex::new(Shared { turn: Turn::default(), up_sign: 1.0 }));
        let (sender, receiver) = std::sync::mpsc::channel();
        std::thread::spawn(move || android::run(sender));
        receiver.recv().unwrap_or(false)
    }
    #[cfg(not(target_os = "android"))]
    {
        false
    }
}

#[cfg(target_os = "android")]
mod android {
    use super::*;
    use ndk_sys as sys;

    /// The rate asked for, in microseconds between events (200 Hz).
    const PERIOD_US: i32 = 5_000;

    /// The sensor loop: a looper on this thread, an event queue with the
    /// gyroscope and the accelerometer, then each gyroscope event's rates
    /// integrated over the time since the one before. Tells `ready`
    /// whether a gyroscope is there.
    pub fn run(ready: std::sync::mpsc::Sender<bool>) {
        // SAFETY: the NDK's sensor API, on this thread's own looper; the
        // queue and the sensors stay valid while the loop runs (forever).
        unsafe {
            let manager = sys::ASensorManager_getInstanceForPackage(c"org.rexuiz.viewer".as_ptr());
            let gyro = if manager.is_null() { std::ptr::null() } else { sys::ASensorManager_getDefaultSensor(manager, sys::ASENSOR_TYPE_GYROSCOPE as i32) };
            if gyro.is_null() {
                let _ = ready.send(false);
                return;
            }
            let accel = sys::ASensorManager_getDefaultSensor(manager, sys::ASENSOR_TYPE_ACCELEROMETER as i32);
            let looper = sys::ALooper_prepare(sys::ALOOPER_PREPARE_ALLOW_NON_CALLBACKS as i32);
            let queue = sys::ASensorManager_createEventQueue(manager, looper, 1, None, std::ptr::null_mut());
            if queue.is_null() || sys::ASensorEventQueue_enableSensor(queue, gyro) < 0 {
                let _ = ready.send(false);
                return;
            }
            let enable = |on: bool| {
                if on {
                    sys::ASensorEventQueue_enableSensor(queue, gyro);
                    sys::ASensorEventQueue_setEventRate(queue, gyro, PERIOD_US);
                    if !accel.is_null() && sys::ASensorEventQueue_enableSensor(queue, accel) >= 0 {
                        sys::ASensorEventQueue_setEventRate(queue, accel, 50_000);
                    }
                } else {
                    sys::ASensorEventQueue_disableSensor(queue, gyro);
                    if !accel.is_null() {
                        sys::ASensorEventQueue_disableSensor(queue, accel);
                    }
                }
            };
            enable(true);
            let mut active = true;
            let _ = ready.send(true);
            let mut events: [sys::ASensorEvent; 16] = std::mem::zeroed();
            let mut last_ns: Option<i64> = None;
            loop {
                // Off: the sensors stop, and the thread looks every quarter
                // of a second whether to start them again.
                let wanted = ENABLED.load(std::sync::atomic::Ordering::Relaxed);
                if wanted != active {
                    enable(wanted);
                    active = wanted;
                    last_ns = None;
                }
                let timeout = if active { -1 } else { 250 };
                sys::ALooper_pollOnce(timeout, std::ptr::null_mut(), std::ptr::null_mut(), std::ptr::null_mut());
                loop {
                    let n = sys::ASensorEventQueue_getEvents(queue, events.as_mut_ptr(), events.len());
                    if n <= 0 {
                        break;
                    }
                    let Some(shared) = SHARED.get() else { return };
                    let Ok(mut s) = shared.lock() else { return };
                    for e in &events[..n as usize] {
                        let v = e.__bindgen_anon_1.__bindgen_anon_1.data;
                        if e.type_ == sys::ASENSOR_TYPE_ACCELEROMETER as i32 {
                            s.up_sign = up_sign(v[0], s.up_sign);
                        } else if e.type_ == sys::ASENSOR_TYPE_GYROSCOPE as i32 {
                            // At most a tenth of a second at once, after a
                            // pause (the app in the background).
                            let dt = last_ns.map_or(0.0, |l| ((e.timestamp - l) as f32 * 1e-9).clamp(0.0, 0.1));
                            last_ns = Some(e.timestamp);
                            let (yaw, pitch) = screen_rates([v[0], v[1], v[2]], s.up_sign);
                            s.turn.yaw += yaw * dt;
                            s.turn.pitch += pitch * dt;
                        }
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rates_follow_the_landscape_side() {
        // Top on the left (ROTATION_90): screen up is the device's +x.
        // Turning left about it (positive x rate) turns the view left;
        // tilting the top edge back, about screen right (-y), looks up.
        assert_eq!(screen_rates([1.0, 0.0, 0.0], 1.0), (1.0, 0.0));
        assert_eq!(screen_rates([0.0, -1.0, 0.0], 1.0), (0.0, 1.0));
        // The other way up, the same turns read with the other signs.
        assert_eq!(screen_rates([-1.0, 0.0, 0.0], -1.0), (1.0, 0.0));
        assert_eq!(screen_rates([0.0, 1.0, 0.0], -1.0), (0.0, 1.0));
        // Turning about the screen's normal does not turn the view.
        assert_eq!(screen_rates([0.0, 0.0, 3.0], 1.0), (0.0, 0.0));
    }

    #[test]
    fn the_side_comes_from_gravity() {
        assert_eq!(up_sign(9.8, -1.0), 1.0);
        assert_eq!(up_sign(-9.8, 1.0), -1.0);
        // Lying flat: as before.
        assert_eq!(up_sign(0.5, -1.0), -1.0);
        // No sensor thread off Android: no turn.
        assert_eq!(take(), Turn::default());
    }
}
