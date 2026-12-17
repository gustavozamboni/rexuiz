//! The opacity of the motion and damage blur (DarkPlaces `R_BlendView`,
//! gl_rmain.c): how much of the last frame is laid over the new one
//! ([`crate::upscale::Upscale::blur`]).
//!
//! - `r_motionblur` (0, off; the menu's 0 to 1, 0.5 recommended) grows
//!   with the speed between `r_motionblur_velocityfactor_minspeed` (400)
//!   and `_maxspeed` (800) units/s, times `_velocityfactor` (1), plus the
//!   turning, `|‖angles‖ − ‖last angles‖| × 10` degrees a frame between
//!   `r_motionblur_mousefactor_minspeed` (0) and `_maxspeed` (50), times
//!   `_mousefactor` (2). That goal is averaged over
//!   `r_motionblur_averaging` (0.1 s), then at least
//!   `r_motionblur_minblur` (0.5) of it is kept.
//! - `r_damageblur` (0, off) grows with the damage flash's strength
//!   ([`crate::blend::ViewBlend::damage_percent`]).
//! - The opacity is `1 − exp(−(motion × factor / 80 + damage × percent /
//!   1600) / frame time)`, varied by ±`r_motionblur_randomize` (0.1)
//!   against ghosting, at most `r_motionblur_maxblur` (0.9).
//!
//! The speed is the view's, from its motion between frames (DarkPlaces
//! takes `cl.movement_velocity`, the predicted player's).

use glam::Vec3;

/// The blur's settings.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Params {
    /// `r_motionblur`.
    pub motion: f32,
    /// `r_damageblur`.
    pub damage: f32,
}

impl Params {
    /// Whether any blur is on (the ghost texture is then kept).
    pub fn active(&self) -> bool {
        self.motion > 0.0 || self.damage > 0.0
    }
}

/// The averaged factor and the last view, between frames.
#[derive(Debug, Clone)]
pub struct MotionBlur {
    average: f32,
    last: Option<(Vec3, Vec3)>,
    seed: u32,
}

impl Default for MotionBlur {
    fn default() -> Self {
        Self { average: 0.0, last: None, seed: 0x1234_5678 }
    }
}

impl MotionBlur {
    /// The opacity for a frame of `dt` seconds with the eyes at `origin`
    /// and the view's `angles` in degrees (pitch, yaw, roll), the damage
    /// flash at `damage_percent` (0–150); `None` when no blur is on.
    pub fn alpha(&mut self, p: &Params, dt: f32, origin: Vec3, angles: Vec3, damage_percent: f32) -> Option<f32> {
        if !p.active() {
            self.last = None;
            return None;
        }
        let dt = dt.max(0.0001);
        let (speed, turn) = match self.last {
            Some((o, a)) => ((origin - o).length() / dt, (angles.length() - a.length()).abs() * 10.0),
            None => (0.0, 0.0),
        };
        self.last = Some((origin, angles));
        let velocity = ((speed - 400.0) / 400.0).clamp(0.0, 1.0);
        let mouse = (turn / 50.0).clamp(0.0, 1.0);
        let goal = velocity + mouse * 2.0;
        let k = (dt / 0.1).clamp(0.0, 1.0);
        self.average = self.average * (1.0 - k) + goal * k;
        let factor = self.average * 0.5 + 0.5;
        let alpha = 1.0 - (-(p.motion * factor / 80.0 + p.damage * damage_percent / 1600.0) / dt).exp();
        let jitter = 0.9 + 0.2 * self.random();
        Some((alpha * jitter).clamp(0.0, 0.9))
    }

    /// A number in `[0, 1)` (xorshift).
    fn random(&mut self) -> f32 {
        self.seed ^= self.seed << 13;
        self.seed ^= self.seed >> 17;
        self.seed ^= self.seed << 5;
        (self.seed >> 8) as f32 / (1u32 << 24) as f32
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn off_without_blur_and_stronger_when_moving() {
        let mut b = MotionBlur::default();
        let off = Params { motion: 0.0, damage: 0.0 };
        assert_eq!(b.alpha(&off, 0.008, Vec3::ZERO, Vec3::ZERO, 0.0), None);
        // Standing still at 125 fps with r_motionblur 0.5: the minimum
        // blur, 1 - exp(-0.5 × 0.5 / 80 / 0.008) ≈ 0.32, ±10 %.
        let p = Params { motion: 0.5, damage: 0.0 };
        let still = b.alpha(&p, 0.008, Vec3::ZERO, Vec3::ZERO, 0.0).unwrap();
        assert!((0.32 * 0.9 - 0.01..0.32 * 1.1 + 0.01).contains(&still), "{still}");
        // Running at 800 units/s for a while: up to the 0.9 cap.
        let mut at = Vec3::ZERO;
        let mut fast = 0.0;
        for _ in 0..100 {
            at.x += 800.0 * 0.008;
            fast = b.alpha(&p, 0.008, at, Vec3::ZERO, 0.0).unwrap();
        }
        assert!(fast > still * 1.3, "{fast} {still}");
        assert!(fast <= 0.9);
    }

    #[test]
    fn damage_blurs_alone() {
        let mut b = MotionBlur::default();
        let p = Params { motion: 0.0, damage: 0.5 };
        assert_eq!(b.alpha(&p, 0.008, Vec3::ZERO, Vec3::ZERO, 0.0), Some(0.0));
        assert!(b.alpha(&p, 0.008, Vec3::ZERO, Vec3::ZERO, 150.0).unwrap() > 0.5);
    }
}
