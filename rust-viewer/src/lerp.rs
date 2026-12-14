//! Smoothing between entity frames, as DarkPlacesRM does it with its
//! default settings: the client clock (`cl.time`) runs a little behind
//! the server's, kept between the last two server times it received
//! (`CL_NetworkTimeReceived`, `cl_nettimesyncboundmode 6`), and each
//! entity moves from its previous origin and angles to its new ones over
//! the time between their two updates (`CL_MoveLerpEntityStates`, then
//! `CL_UpdateNetworkEntity`).

use crate::entframe::NetEntity;
use glam::Vec3;

/// `EF_TELEPORT_BIT`: toggled by the server when an entity teleports, so
/// that it jumps rather than slides.
pub const EF_TELEPORT_BIT: u32 = 2_097_152;
/// `RENDER_STEP` of the entity flags: moves in steps (monsters), smoothed
/// over the time since its last move.
pub const RENDER_STEP: i32 = 1;
/// `bound(0, ..., 0.1)`: the longest time an entity's move is smoothed
/// over, seconds.
const MAX_LERP_TIME: f64 = 0.1;

/// The client clock: `cl.time` and the last two server times received,
/// `cl.mtime[0]` (newest) and `cl.mtime[1]`; seconds of server time.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Clock {
    pub time: f64,
    pub mtime: [f64; 2],
}

impl Clock {
    /// `CL_NetworkTimeReceived` for an `svc_time` of `new_time`, with the
    /// engine's defaults (`cl_nettimesyncfactor 0`,
    /// `cl_nettimesyncboundmode 6`, `cl_movevars_timescale 1`). Before the
    /// end of the sign-on (`signed_on` false) or when the time repeats,
    /// the clock jumps to it.
    pub fn received(&mut self, new_time: f64, signed_on: bool) {
        self.mtime[1] = self.mtime[0];
        self.mtime[0] = new_time;
        if !signed_on || self.mtime[1] == self.mtime[0] {
            self.time = new_time;
            self.mtime[1] = new_time;
            return;
        }
        self.mtime[1] = self.mtime[1].max(self.mtime[0] - 0.1);
        // Within the last two server times, then at most 2 ms back or 1 ms
        // ahead of where it was, towards the older one.
        self.time = bound(self.mtime[1], self.time, self.mtime[0]);
        self.time = bound(self.time - 0.002, self.mtime[1], self.time + 0.001);
    }

    /// A rendered frame of `seconds` went by (`cl.time += clframetime`).
    pub fn advance(&mut self, seconds: f64) {
        self.time += seconds;
    }
}

/// The engine's `bound(min, x, max)`: `min` wins over `max` when they
/// cross (a server time going back), where `clamp` would panic.
fn bound(min: f64, x: f64, max: f64) -> f64 {
    if x >= min {
        if x < max { x } else { max }
    } else {
        min
    }
}

/// An entity's smoothing (`entity_persistent_t`): where it moves from and
/// to, and over which stretch of the clock.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Lerp {
    pub start: f64,
    /// 0: no smoothing, the entity stands at its new place.
    pub delta: f64,
    pub old_origin: [f32; 3],
    pub old_angles: [f32; 3],
    pub new_origin: [f32; 3],
    pub new_angles: [f32; 3],
}

impl Lerp {
    /// `CL_MoveLerpEntityStates`: an update moved the entity from
    /// `previous` to `current` (both stamped with the server time of their
    /// frame); `mtime1` is the clock's `mtime[1]`. A new entity, one that
    /// teleported or changed what it is attached to jumps; one that moves
    /// in steps is smoothed over the time since its last move; the others
    /// over the time between their last two updates.
    pub fn update(&mut self, previous: &NetEntity, current: &NetEntity, mtime1: f64) {
        let jump = !previous.active
            || (previous.effects & EF_TELEPORT_BIT) != (current.effects & EF_TELEPORT_BIT)
            || previous.tag_index != current.tag_index
            || previous.tag_entity != current.tag_entity;
        if jump {
            *self = Lerp {
                start: mtime1,
                delta: 0.0,
                old_origin: current.origin,
                old_angles: current.angles,
                new_origin: current.origin,
                new_angles: current.angles,
            };
        } else if current.flags & RENDER_STEP != 0 {
            let moved = (Vec3::from(current.origin) - Vec3::from(self.new_origin)).length_squared()
                + (Vec3::from(current.angles) - Vec3::from(self.new_angles)).length_squared();
            if moved > 0.01 {
                self.delta = bound(0.0, mtime1 - self.start, MAX_LERP_TIME);
                self.start = mtime1;
                self.shift(current);
            }
        } else {
            self.start = previous.time;
            self.delta = bound(0.0, current.time - previous.time, MAX_LERP_TIME);
            self.shift(current);
        }
    }

    fn shift(&mut self, current: &NetEntity) {
        self.old_origin = self.new_origin;
        self.old_angles = self.new_angles;
        self.new_origin = current.origin;
        self.new_angles = current.angles;
    }

    /// Where the entity is drawn at `time` (`CL_UpdateNetworkEntity`,
    /// `cl_lerpexcess 0`): along the way while within the stretch, the
    /// angles blended through their forward and up vectors (which keeps
    /// clear of the poles' singularity); at the new place after it.
    pub fn at(&self, time: f64) -> ([f32; 3], [f32; 3]) {
        if self.delta > 0.0 {
            let lerp = (time - self.start) / self.delta;
            if lerp < 1.0 {
                let t = lerp.max(0.0) as f32;
                let origin = Vec3::from(self.old_origin).lerp(Vec3::from(self.new_origin), t);
                let (f0, _, u0) = crate::portals::angle_vectors(self.old_angles.into());
                let (f1, _, u1) = crate::portals::angle_vectors(self.new_angles.into());
                let angles = angles_from_vectors(f0 * (1.0 - t) + f1 * t, u0 * (1.0 - t) + u1 * t);
                return (origin.into(), angles.into());
            }
        }
        (self.new_origin, self.new_angles)
    }
}

/// `AnglesFromVectors` without the pitch flipped: degrees from 0 to 360,
/// pitch down positive as `AngleVectors` takes it.
fn angles_from_vectors(forward: Vec3, up: Vec3) -> Vec3 {
    let flipped = crate::portals::vectoangles2(forward, Some(up));
    Vec3::new((-flipped.x).rem_euclid(360.0), flipped.y, flipped.z)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_clock_stays_between_the_last_two_server_times() {
        let mut c = Clock::default();
        // Before the sign-on ends, it jumps.
        c.received(10.0, false);
        assert_eq!(c, Clock { time: 10.0, mtime: [10.0, 10.0] });
        c.received(10.05, true);
        // 1 ms ahead at most, towards the older time.
        assert_eq!((c.mtime, c.time), ([10.05, 10.0], 10.0));
        c.advance(0.03);
        c.received(10.1, true);
        assert!((c.time - 10.05).abs() < 1e-9, "{c:?}");
        // A long gap: the older time is held 0.1 s back.
        c.received(11.0, true);
        assert!((c.mtime[1] - 10.9).abs() < 1e-9 && (c.time - 10.9).abs() < 1e-9, "{c:?}");
        // A time going back does not panic.
        c.received(5.0, true);
        assert_eq!(c.time, 11.0);
    }

    #[test]
    fn entities_slide_between_updates_and_jump_when_teleported() {
        let at = |o: [f32; 3], t: f64| NetEntity { active: true, origin: o, time: t, ..NetEntity::default() };
        let mut l = Lerp::default();
        l.update(&NetEntity::default(), &at([0.0; 3], 1.0), 1.0);
        assert_eq!(l.at(1.0).0, [0.0; 3]);
        l.update(&at([0.0; 3], 1.0), &at([100.0, 0.0, 0.0], 1.05), 1.0);
        assert_eq!((l.start, l.delta), (1.0, 0.050000000000000044));
        assert!((l.at(1.025).0[0] - 50.0).abs() < 1e-3);
        assert_eq!(l.at(1.2).0, [100.0, 0.0, 0.0]);
        // Before the stretch it stays at the old place.
        assert_eq!(l.at(0.5).0, [0.0; 3]);
        let teleported = NetEntity { effects: EF_TELEPORT_BIT, ..at([500.0, 0.0, 0.0], 1.1) };
        l.update(&at([100.0, 0.0, 0.0], 1.05), &teleported, 1.05);
        assert_eq!((l.delta, l.at(1.06).0), (0.0, [500.0, 0.0, 0.0]));
    }

    #[test]
    fn angles_blend_through_their_vectors() {
        let mut l = Lerp { delta: 1.0, old_angles: [0.0, 10.0, 0.0], new_angles: [0.0, 30.0, 0.0], ..Lerp::default() };
        let (_, a) = l.at(0.5);
        assert!((a[1] - 20.0).abs() < 1e-3 && a[0].abs() < 1e-3, "{a:?}");
        // Across 0: 350 to 10 goes through 0.
        l.old_angles = [0.0, 350.0, 0.0];
        l.new_angles = [0.0, 10.0, 0.0];
        let (_, a) = l.at(0.5);
        assert!(a[1].abs() < 1e-3 || (a[1] - 360.0).abs() < 1e-3, "{a:?}");
        // A pitch down stays down.
        l.old_angles = [20.0, 0.0, 0.0];
        l.new_angles = [20.0, 0.0, 0.0];
        assert!((l.at(0.5).1[0] - 20.0).abs() < 1e-3);
    }
}
