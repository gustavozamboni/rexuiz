//! The view's tint (DarkPlaces `V_CalcViewBlend` in view.c): a colour
//! laid over the 3D view, under the HUD, for the liquid the eyes are in,
//! the damage taken (`svc_damage`, `V_ParseDamage`) and the powerups held.
//! Its strength is scaled by `gl_polyblend` (the menu's "Tint effect", 1
//! by default, 0 to turn it off).
//!
//! Colours are DarkPlaces' 0–255 values; "percent" is its strength in
//! 255ths (DarkPlaces' own name for it, though not a percentage).
//! Not ported: the bonus flash (`bf`, which no Rexuiz server sends) and
//! `v_cshift`.

use glam::Vec3;

/// One of DarkPlaces' colour shifts (`cshift_t`).
#[derive(Debug, Clone, Copy, Default, PartialEq)]
struct Shift {
    color: Vec3,
    /// The strength, in 255ths, 0 when off.
    percent: f32,
    /// How much `percent` falls a second.
    fade: f32,
}

/// What the eyes are in, from the world's contents at the view.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Liquid {
    None,
    Water,
    Slime,
    Lava,
}

// `STAT_ITEMS` bits that DarkPlaces tints for. Rexuiz reuses Quake's
// bits: its strength is Quake's quad (blue), its speed Quake's
// invulnerability (yellow), its invisibility Quake's (grey). Quake's
// suit bit is unused by Rexuiz.
const IT_INVISIBILITY: i32 = 524_288;
const IT_INVULNERABILITY: i32 = 1_048_576;
const IT_SUIT: i32 = 2_097_152;
const IT_QUAD: i32 = 4_194_304;

/// The damage flash, which fades; the other shifts follow the view's
/// state each frame.
#[derive(Debug, Default)]
pub struct ViewBlend {
    damage: Shift,
}

impl ViewBlend {
    /// The damage flash's strength now, 0 to 150 (`r_damageblur`'s).
    pub fn damage_percent(&self) -> f32 {
        self.damage.percent
    }

    /// `V_ParseDamage`: the server's `svc_damage` with the `armor` and
    /// `blood` (health) taken. Reddest when only health was lost.
    pub fn damage(&mut self, armor: i32, blood: i32) {
        let count = (blood as f32 * 0.5 + armor as f32 * 0.5).max(10.0);
        self.damage.percent = (self.damage.percent + 3.0 * count).clamp(0.0, 150.0);
        self.damage.fade = 150.0;
        self.damage.color = if armor > blood {
            Vec3::new(200.0, 100.0, 100.0)
        } else if armor != 0 {
            Vec3::new(220.0, 50.0, 50.0)
        } else {
            Vec3::new(255.0, 0.0, 0.0)
        };
    }

    /// `V_FadeViewFlashs`: the damage flash fades over `dt` seconds.
    pub fn fade(&mut self, dt: f32) {
        if dt > 0.0 {
            self.damage.percent = (self.damage.percent - dt * self.damage.fade).max(0.0);
        }
    }

    /// The tint now: colour 0–1 and opacity 0–1 (opacity 0 for none),
    /// with the eyes in `liquid`, holding `items` (`STAT_ITEMS`), scaled
    /// by `polyblend` (`gl_polyblend`).
    pub fn color(&self, liquid: Liquid, items: i32, polyblend: f32) -> (Vec3, f32) {
        let contents = match liquid {
            Liquid::None => Shift::default(),
            Liquid::Lava => Shift { color: Vec3::new(255.0, 80.0, 0.0), percent: 75.0, fade: 0.0 },
            Liquid::Slime => Shift { color: Vec3::new(0.0, 25.0, 5.0), percent: 75.0, fade: 0.0 },
            Liquid::Water => Shift { color: Vec3::new(130.0, 80.0, 50.0), percent: 75.0, fade: 0.0 },
        };
        let powerup = |color: [f32; 3], percent| Shift { color: Vec3::from(color), percent, fade: 0.0 };
        let powerup = if items & IT_QUAD != 0 {
            powerup([0.0, 0.0, 255.0], 30.0)
        } else if items & IT_SUIT != 0 {
            powerup([0.0, 255.0, 0.0], 20.0)
        } else if items & IT_INVISIBILITY != 0 {
            powerup([100.0, 100.0, 100.0], 100.0)
        } else if items & IT_INVULNERABILITY != 0 {
            powerup([255.0, 255.0, 0.0], 30.0)
        } else {
            Shift::default()
        };
        // DarkPlaces' order: contents, damage, bonus, powerup, v_cshift.
        let mut color = Vec3::ZERO;
        let mut alpha = 0.0f32;
        for shift in [contents, self.damage, powerup] {
            let a = (shift.percent / 255.0).clamp(0.0, 1.0);
            if a > 0.0 {
                color = color.lerp(shift.color, a);
                alpha = 1.0 - (1.0 - alpha) * (1.0 - a);
            }
        }
        // Saturate the colour, so as not to blend in black.
        if alpha > 0.0 {
            color /= alpha;
        }
        let color = color.clamp(Vec3::ZERO, Vec3::splat(255.0)) / 256.0;
        (color, (alpha * polyblend).clamp(0.0, 1.0))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn damage_flashes_red_and_fades() {
        let mut b = ViewBlend::default();
        assert_eq!(b.color(Liquid::None, 0, 1.0).1, 0.0);
        // 20 health: count 10, 30 percent.
        b.damage(0, 20);
        let (c, a) = b.color(Liquid::None, 0, 1.0);
        assert!((a - 30.0 / 255.0).abs() < 1e-5);
        assert!(c.x > 0.99 && c.y == 0.0);
        // At most 150, falling 150 a second.
        b.damage(0, 200);
        b.damage(0, 200);
        b.fade(0.5);
        assert!((b.color(Liquid::None, 0, 1.0).1 - 75.0 / 255.0).abs() < 1e-5);
        b.fade(1.0);
        assert_eq!(b.color(Liquid::None, 0, 1.0).1, 0.0);
        // Armour alone: pinker.
        b.damage(30, 0);
        assert!(b.color(Liquid::None, 0, 1.0).0.y > 0.3);
    }

    #[test]
    fn liquids_and_powerups_combine_and_polyblend_scales() {
        let b = ViewBlend::default();
        let (_, water) = b.color(Liquid::Water, 0, 1.0);
        assert!((water - 75.0 / 255.0).abs() < 1e-5);
        // Strength (Quake's quad) in water: alpha combines as 1-(1-a)(1-b).
        let (c, a) = b.color(Liquid::Water, IT_QUAD, 1.0);
        let expected = 1.0 - (1.0 - 75.0 / 255.0) * (1.0 - 30.0 / 255.0);
        assert!((a - expected).abs() < 1e-5);
        assert!(c.z > c.y);
        assert_eq!(b.color(Liquid::Water, IT_QUAD, 0.0).1, 0.0);
        assert!((b.color(Liquid::None, IT_INVULNERABILITY, 0.5).1 - 15.0 / 255.0).abs() < 1e-5);
    }
}
