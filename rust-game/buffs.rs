//! RocketMinsta's buffs (`server/rm/buffs.qc`): their bits and the
//! arithmetic of their effects on damage, shared by the Rust server's
//! rules. As in [`crate::health`], every result is QuakeC's, bit for bit.

use crate::quakec::{bitand, bitor};

/// The buffs' bits in `buffs` and `effective_buffs`, in the order of
/// `RM_BUFFS_DEFS` (`client-server/rm/buffs.qh`).
pub const ARC: i32 = 1;
pub const MEDIC: i32 = 1 << 4;
pub const IGNITE: i32 = 1 << 5;
pub const VAMPIRE: i32 = 1 << 6;
pub const TENACITY: i32 = 1 << 7;
pub const WRATH: i32 = 1 << 8;
pub const ADEPT: i32 = 1 << 9;
pub const CONDUIT: i32 = 1 << 11;
pub const REAPER: i32 = 1 << 12;
pub const ENDURANCE: i32 = 1 << 13;

/// `RM_BUFFS_PRESENT(p, b)`: every bit of `bits` in `buffs`.
pub fn present(buffs: f32, bits: i32) -> bool {
    bitand(buffs, bits) == bits as f32
}

/// The Endurance buff's split of `damage` (`rm_buffs_endurance_damage`):
/// `direct` of it now, `dot` of it over time. Returns both shares.
pub fn endurance_split(damage: f32, direct: f32, dot: f32) -> (f32, f32) {
    (damage * direct, damage * dot)
}

/// The Conduit buff's factors (`g_buffs_conduit_factor_*`).
#[derive(Debug, Clone, Copy)]
pub struct Conduit {
    pub heal_to_heal: f32,
    pub damage_to_heal: f32,
    pub heal_to_damage: f32,
    pub damage_to_damage: f32,
}

/// What `rm_buffs_conduit_damage` adds to the Conduit's pools of health,
/// armour and damage, from `health` and `armor` taken (or healed, when
/// `heal`).
pub fn conduit_pools(c: Conduit, health: f32, armor: f32, heal: bool) -> [f32; 3] {
    let to_heal = if heal { c.heal_to_heal } else { c.damage_to_heal };
    let to_damage = if heal { c.heal_to_damage } else { c.damage_to_damage };
    [health * to_heal, armor * to_heal, (health + armor) * to_damage]
}

/// The buffs a Reaper takes from his victim (`rm_buffs_reaper_frag`):
/// all of the victim's but the Reaper and the banned ones (`banmask`).
/// QuakeC's `~` on a float is `-1 - x`, the same bits once truncated.
pub fn reaped(victim_buffs: f32, banmask: f32) -> f32 {
    bitand(victim_buffs, !(bitor(banmask, REAPER) as i32))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn buffs_are_present_whole() {
        assert!(present((ARC | IGNITE) as f32, IGNITE));
        assert!(!present(ARC as f32, IGNITE));
        assert!(!present(ARC as f32, ARC | IGNITE));
    }

    #[test]
    fn endurance_and_conduit_shares() {
        assert_eq!(endurance_split(100.0, 0.25, 0.5), (25.0, 50.0));
        let c = Conduit { heal_to_heal: 0.5, damage_to_heal: 0.25, heal_to_damage: 2.0, damage_to_damage: 1.0 };
        assert_eq!(conduit_pools(c, 40.0, 20.0, false), [10.0, 5.0, 60.0]);
        assert_eq!(conduit_pools(c, 40.0, 20.0, true), [20.0, 10.0, 120.0]);
    }

    #[test]
    fn the_reaper_takes_all_but_banned() {
        let victim = (ARC | REAPER | VAMPIRE | MEDIC) as f32;
        assert_eq!(reaped(victim, 0.0), (ARC | VAMPIRE | MEDIC) as f32);
        assert_eq!(reaped(victim, MEDIC as f32), (ARC | VAMPIRE) as f32);
    }
}
