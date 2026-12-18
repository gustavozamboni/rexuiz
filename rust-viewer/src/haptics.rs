//! The phone's vibration (Android, `viewer_vibrate`), through the app's
//! Java code (`Haptics.java`); elsewhere it does nothing:
//!
//! - when the player is hit: a pulse longer and stronger as the hit is
//!   harder ([`hit`]);
//! - when it lands hard or splashes into water: a short one, keyed on the
//!   sound the game plays for it, which the server sends online and the
//!   viewer plays offline ([`sound`]).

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

/// The pulse for one of the player's own sounds, if it is felt:
/// `misc/hitground*` and `misc/metalhitground*` (a hard landing,
/// `physics_check_ground_hook`) and `misc/outwater.wav` (into water from
/// the air).
pub fn sound_pulse(name: &str) -> Option<(i32, i32)> {
    let file = name.rsplit('/').next().unwrap_or(name);
    if file.starts_with("hitground") || file.starts_with("metalhitground") {
        Some((45, 150))
    } else if file == "outwater.wav" {
        Some((70, 90))
    } else {
        None
    }
}

/// The game played sound `name` from the player: vibrate as
/// [`sound_pulse`] says, when `enabled`.
pub fn sound(name: &str, enabled: bool) {
    if enabled && let Some((ms, amplitude)) = sound_pulse(name) {
        play(ms, amplitude);
    }
}

/// The player took `damage`: vibrate when `enabled`.
pub fn hit(damage: f32, enabled: bool) {
    if enabled && damage > 0.0 {
        let (ms, amplitude) = pulse(damage);
        play(ms, amplitude);
    }
}

/// Vibrate, unless within [`GAP`] of the last pulse.
fn play(ms: i32, amplitude: i32) {
    let now = Instant::now();
    let Ok(mut last) = LAST.lock() else { return };
    if last.is_some_and(|t| now.duration_since(t) < GAP) {
        return;
    }
    *last = Some(now);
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

    #[test]
    fn landings_and_splashes_are_felt() {
        assert!(sound_pulse("misc/hitground3.wav").is_some());
        assert!(sound_pulse("misc/metalhitground1.wav").is_some());
        assert!(sound_pulse("misc/outwater.wav").is_some());
        assert_eq!(sound_pulse("misc/footstep01.wav"), None);
    }
}
