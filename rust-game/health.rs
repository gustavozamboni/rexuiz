//! Health and armour arithmetic of Rexuiz's `server/player.qc`, shared by
//! the Rust server (in place of the QuakeC functions, see
//! `rust-server/src/rules.rs`) and the viewer's offline game.
//!
//! Every computation keeps QuakeC's single-precision operations in their
//! order, so that a result is bit for bit the QuakeC one: the server
//! compares them in `sv_rust_rules 2`.

use crate::quakec::{bound, max, min};

/// One way a value drifts each frame: towards `stable`, by `factor` of
/// the gap per second plus `linear` units per second, during `seconds`
/// (0 while paused). `player_calc_rot_regen`'s parameter groups.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Drift {
    pub stable: f32,
    pub factor: f32,
    pub linear: f32,
    pub seconds: f32,
}

/// `player_calc_rot_regen`: above `rot.stable` the value rots down to
/// it, below `regen.stable` it regenerates up to it (each only while its
/// `seconds` is positive), then it is cut at `limit`. Within 0.25 of the
/// stable value the proportional step snaps to it; the linear step
/// follows. `health`, `armorvalue` and the jetpack's `ammo_fuel` use it
/// every frame.
pub fn rot_regen(current: f32, regen: Drift, rot: Drift, limit: f32) -> f32 {
    let mut current = current;
    if current > rot.stable {
        if rot.seconds > 0.0 {
            // `player_calc_rot`.
            current = if current < rot.stable {
                current
            } else if current < rot.stable + 0.25 {
                rot.stable
            } else {
                max(&[rot.stable, current + (rot.stable - current) * rot.factor * rot.seconds])
            };
            current = max(&[rot.stable, current - rot.linear * rot.seconds]);
        }
    } else if current < regen.stable && regen.seconds > 0.0 {
        // `player_calc_regen`.
        current = if current > regen.stable {
            current
        } else if current > regen.stable - 0.25 {
            regen.stable
        } else {
            min(&[regen.stable, current + (regen.stable - current) * regen.factor * regen.seconds])
        };
        current = min(&[regen.stable, current + regen.linear * regen.seconds]);
    }
    if current > limit {
        current = limit;
    }
    current
}

/// `player_regen`'s seconds of drift this frame: `modifier` (a plugin's)
/// times `frametime`, while `now` is past `paused_until`, else 0. In
/// QuakeC's order: `modifier * frametime * (now > paused_until)`.
pub fn drift_seconds(modifier: f32, frametime: f32, now: f32, paused_until: f32) -> f32 {
    modifier * frametime * if now > paused_until { 1.0 } else { 0.0 }
}

/// `player_damage`'s split of `damage` between armour and health: the
/// armour takes `block` of it (`g_balance_armor_blockpercent`, times the
/// plugins' `ArmorBlockPercentMod`), at most the `armor` left and never
/// below 0; health takes the rest. Returns (`save`, `take`).
pub fn armor_split(damage: f32, block: f32, armor: f32) -> (f32, f32) {
    let save = bound(0.0, damage * block, armor);
    let take = bound(0.0, damage - save, damage);
    (save, take)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn drift(stable: f32, factor: f32, linear: f32, seconds: f32) -> Drift {
        Drift { stable, factor, linear, seconds }
    }

    #[test]
    fn health_rots_down_and_regenerates_up_to_their_stable_values() {
        let (regen, rot) = (drift(100.0, 0.1, 0.0, 1.0), drift(100.0, 0.1, 0.0, 1.0));
        assert_eq!(rot_regen(150.0, regen, rot, 200.0), 145.0);
        assert_eq!(rot_regen(50.0, regen, rot, 200.0), 55.0);
        // Close enough: snapped.
        assert_eq!(rot_regen(100.2, regen, rot, 200.0), 100.0);
        assert_eq!(rot_regen(99.8, regen, rot, 200.0), 100.0);
        // Paused: unchanged, but still cut at the limit.
        let paused = drift(100.0, 0.1, 0.0, 0.0);
        assert_eq!(rot_regen(150.0, paused, paused, 200.0), 150.0);
        assert_eq!(rot_regen(250.0, paused, paused, 200.0), 200.0);
    }

    #[test]
    fn the_linear_step_follows_and_stops_at_the_stable_value() {
        let none = drift(0.0, 0.0, 0.0, 0.0);
        assert_eq!(rot_regen(110.0, none, drift(100.0, 0.0, 4.0, 0.5), 999.0), 108.0);
        assert_eq!(rot_regen(101.0, none, drift(100.0, 0.0, 4.0, 0.5), 999.0), 100.0);
        assert_eq!(rot_regen(10.0, drift(100.0, 0.0, 4.0, 0.5), drift(200.0, 0.0, 0.0, 0.5), 999.0), 12.0);
    }

    #[test]
    fn armour_takes_its_share_while_it_lasts() {
        assert_eq!(armor_split(100.0, 0.7, 200.0), (70.0, 30.0));
        assert_eq!(armor_split(100.0, 0.7, 20.0), (20.0, 80.0));
        // Negative armour: the engine's `bound` gives its upper bound when
        // the bounds cross, so the armour "saves" -5 (and loses 5 more).
        assert_eq!(armor_split(100.0, 0.7, -5.0), (-5.0, 100.0));
        // Negative damage hurts nothing.
        assert_eq!(armor_split(-10.0, 0.7, 50.0), (0.0, 0.0));
    }
}
