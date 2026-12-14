//! Burning (`server/fire.qc`): damage over time, as the fireball's mines
//! and lasers set it.
//!
//! A [`Fire`] holds a damage rate and the seconds left at that rate
//! (`fire_damagepersec`, `fire_endtime - time`). Adding fire to something
//! already burning keeps the larger rate and the longer time, within the
//! total damage the two fires would do apart (`fire_add_damage`). Each
//! frame does `rate * frametime` damage (`fire_apply_damage`; `rm 0`, the
//! default, applies it every frame rather than every 0.2 s). Water and
//! slime put it out, lava does not. A burning player sets fire to living
//! players whose boxes overlap it: 0.8 times its rate for 0.9 times its
//! time left (`g_balance_firetransfer_damage`, `_time`).
//!
//! The rules here are pure: who burns, and the damage taken, are up to the
//! caller.

/// `g_balance_firetransfer_damage` and `g_balance_firetransfer_time`.
pub const TRANSFER_DAMAGE: f32 = 0.8;
pub const TRANSFER_TIME: f32 = 0.9;

/// What burns on one player.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Fire {
    /// Damage per second.
    pub rate: f32,
    /// Seconds left; 0 or less when not burning.
    pub left: f32,
}

impl Fire {
    /// `fire_is_burning`.
    pub fn burning(&self) -> bool {
        self.left > 0.0
    }

    /// `fire_add_damage` on a living player: `damage` over `seconds` (at
    /// least 0.1). Returns the damage this adds to what was burning, 0 if
    /// nothing. Dead players do not catch fire (the game's -1): callers
    /// skip them.
    pub fn add(&mut self, damage: f32, seconds: f32) -> f32 {
        let seconds = seconds.max(0.1);
        let rate = damage / seconds;
        if !self.burning() {
            *self = Fire { rate, left: seconds };
            return damage;
        }
        let (min_time, min_rate) = (self.left, self.rate);
        let (max_time, max_rate) = (min_time.max(seconds), min_rate.max(rate));
        if max_time <= min_time && max_rate <= min_rate {
            return 0.0;
        }
        let min_damage = min_rate * min_time;
        let max_damage = min_damage + damage;
        // The most damage within [min_time, max_time] x [min_rate,
        // max_rate] and no more than both fires apart.
        let (total_time, total_damage) = if max_damage >= max_time * max_rate {
            (max_time, max_time * max_rate)
        } else {
            ((max_damage / min_rate).min(max_time), max_damage)
        };
        *self = Fire { rate: total_damage / total_time, left: total_time };
        (total_damage - min_damage).max(0.0)
    }

    /// `fire_apply_damage` for a frame of `dt` seconds: the damage taken.
    pub fn tick(&mut self, dt: f32) -> f32 {
        if !self.burning() {
            return 0.0;
        }
        let damage = self.rate * dt.min(self.left);
        self.left -= dt;
        damage
    }

    /// Put out, by water or slime, or at respawn.
    pub fn put_out(&mut self) {
        self.left = 0.0;
    }

    /// The fire it passes to an overlapping living player: damage and
    /// seconds for [`Fire::add`].
    pub fn transfer(&self) -> (f32, f32) {
        let seconds = TRANSFER_TIME * self.left;
        (TRANSFER_DAMAGE * self.rate * seconds, seconds)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_fire_burns_its_damage_over_its_time() {
        let mut f = Fire::default();
        assert_eq!(f.add(100.0, 5.0), 100.0);
        let mut total = 0.0;
        for _ in 0..1000 {
            total += f.tick(0.008);
        }
        assert!((total - 100.0).abs() < 1e-2, "{total}");
        assert!(!f.burning());
        // At least 0.1 s.
        f.add(10.0, 0.0);
        assert_eq!(f, Fire { rate: 100.0, left: 0.1 });
    }

    #[test]
    fn fires_combine_without_exceeding_both_apart() {
        // Burning at 20/s for 5 s (100 left); add 40 over 0.5 s (80/s).
        let mut f = Fire { rate: 20.0, left: 5.0 };
        let added = f.add(40.0, 0.5);
        // 140 at most: at 80/s for 5 s would be 400, so the time stays
        // the longer one, 5 s, and the rate rises to 28/s.
        assert!((added - 40.0).abs() < 1e-3);
        assert!((f.rate - 28.0).abs() < 1e-4 && (f.left - 5.0).abs() < 1e-6, "{f:?}");
        // A shorter, weaker fire adds nothing.
        assert_eq!(f.add(1.0, 0.5), 0.0);
        // A hotter fire for longer than what is left replaces it.
        let mut f = Fire { rate: 10.0, left: 0.2 };
        let added = f.add(40.0, 0.5);
        assert!((f.rate - 80.0).abs() < 1e-3 && (f.left - 0.5).abs() < 1e-6, "{f:?}");
        assert!((added - 38.0).abs() < 1e-3);
    }

    #[test]
    fn a_fire_passes_on_at_a_lower_rate() {
        let f = Fire { rate: 20.0, left: 2.0 };
        let (damage, seconds) = f.transfer();
        assert!((seconds - 1.8).abs() < 1e-6 && (damage - 0.8 * 20.0 * 1.8).abs() < 1e-4);
    }
}
