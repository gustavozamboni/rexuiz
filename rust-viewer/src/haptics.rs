//! A vibration when the player is hit (Android, `viewer_vibrate`): a
//! short pulse, longer and stronger as the hit is harder, through the
//! app's Java code (`Haptics.java`). Elsewhere it does nothing.

use std::sync::Mutex;
use std::time::{Duration, Instant};

/// Hits closer together than this make one pulse: a shotgun's pellets
/// or a machine gun's bullets do not buzz without a pause.
const GAP: Duration = Duration::from_millis(120);

/// The pulse for `damage` (armour and health taken): milliseconds and
/// strength (1 to 255). 10 damage gives a light 40 ms tap, 100 or more a
/// full 150 ms jolt.
pub fn pulse(damage: f32) -> (i32, i32) {
    let d = damage.clamp(0.0, 100.0);
    let ms = 30.0 + d * 1.2;
    let amplitude = 90.0 + d * 1.65;
    (ms.round() as i32, amplitude.round() as i32)
}

/// When the last pulse started.
static LAST: Mutex<Option<Instant>> = Mutex::new(None);

/// The player took `damage`: vibrate when `enabled` and not within
/// [`GAP`] of the last pulse.
pub fn hit(damage: f32, enabled: bool) {
    if !enabled || damage <= 0.0 {
        return;
    }
    let now = Instant::now();
    let Ok(mut last) = LAST.lock() else { return };
    if last.is_some_and(|t| now.duration_since(t) < GAP) {
        return;
    }
    *last = Some(now);
    let (ms, amplitude) = pulse(damage);
    #[cfg(target_os = "android")]
    crate::joycon::android::vibrate(ms, amplitude);
    #[cfg(not(target_os = "android"))]
    let _ = (ms, amplitude);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn harder_hits_vibrate_longer_and_stronger() {
        assert_eq!(pulse(10.0), (42, 107));
        assert_eq!(pulse(100.0), (150, 255));
        assert_eq!(pulse(500.0), pulse(100.0));
        assert!(pulse(0.0).0 > 0);
    }
}
