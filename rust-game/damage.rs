//! Damage rules of Rexuiz's server QuakeC that depend only on their
//! inputs: who may hurt whom (`server/team.qc`) and the buffs' changes
//! to the damage taken (`server/rm/buffs.qc`). As in [`crate::health`],
//! every result is QuakeC's, bit for bit.

/// `DEATH_SPECIAL_START`: death types from here are not weapons (falls,
/// lava, buffs…).
pub const DEATH_SPECIAL_START: f32 = 10000.0;
/// `DEATH_RM_ARC`, `DEATH_RM_IGNITE`: the Arc and Ignite buffs' damage.
pub const DEATH_RM_ARC: f32 = 10021.0;
pub const DEATH_RM_IGNITE: f32 = 10022.0;
/// `HITTYPE_SPLASH`: the bit of splash damage in a death type.
pub const HITTYPE_SPLASH: i32 = 0x200;
/// `DEATH_WEAPONMASK`: the weapon (or nadget) part of a death type.
pub const DEATH_WEAPONMASK: i32 = 0xFF;
/// `NADGET_START`, `NADGET_END`: the nadgets' numbers (`client-server/
/// nadget.qh`: 14 after `_NADGET_START` 99, compiled in as constants).
pub const NADGET_START: f32 = 100.0;
pub const NADGET_END: f32 = 113.0;
/// `RM_BUFFS_TENACITY`: the Tenacity buff's bit, the 8th of
/// `RM_BUFFS_DEFS` (`client-server/rm/buffs.qh`).
pub const RM_BUFFS_TENACITY: i32 = 1 << 7;

/// QuakeC's `&` on floats: both truncated to integers.
fn bitand(a: f32, b: i32) -> f32 {
    ((a as i32) & b) as f32
}

/// `team_is_different_teams`: in a team game (`team_teams`), entities of
/// two teams; otherwise two different entities. `entity_*` are the
/// entities' numbers, `team_*` their `team`.
pub fn different_teams(team_game: bool, entity_a: u32, team_a: f32, entity_b: u32, team_b: f32) -> bool {
    if team_game { team_a != team_b } else { entity_a != entity_b }
}

/// The Tenacity buff's takes on damage (`g_buffs_tenacity_takedamage`,
/// `_aoe`, `_self`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Tenacity {
    pub direct: f32,
    pub area: f32,
    pub own: f32,
}

/// `rm_buffs_tenacity_damage`: the damage a target with the buffs
/// `buffs` (`effective_buffs`) takes. Without Tenacity, or from a special
/// death type other than Arc and Ignite, unchanged; from oneself, the
/// `own` share; from nadgets, splash, Arc and Ignite, the `area` share;
/// else the `direct` one.
pub fn tenacity_damage(buffs: f32, own_hit: bool, damage: f32, deathtype: f32, t: Tenacity) -> f32 {
    if bitand(buffs, RM_BUFFS_TENACITY) != RM_BUFFS_TENACITY as f32 {
        return damage;
    }
    let projected = deathtype == DEATH_RM_ARC || deathtype == DEATH_RM_IGNITE;
    if deathtype >= DEATH_SPECIAL_START && !projected {
        return damage;
    }
    if own_hit {
        return damage * t.own;
    }
    let nadget = bitand(deathtype, DEATH_WEAPONMASK);
    if (nadget >= NADGET_START && nadget <= NADGET_END) || bitand(deathtype, HITTYPE_SPLASH) != 0.0 || projected {
        return damage * t.area;
    }
    damage * t.direct
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn teams_or_entities_tell_foes() {
        assert!(!different_teams(true, 3, 5.0, 4, 5.0));
        assert!(different_teams(true, 3, 5.0, 4, 14.0));
        assert!(different_teams(false, 3, 5.0, 4, 5.0));
        assert!(!different_teams(false, 3, 5.0, 3, 5.0));
    }

    #[test]
    fn tenacity_shares_by_kind_of_hit() {
        let t = Tenacity { direct: 0.5, area: 0.25, own: 0.75 };
        let buff = RM_BUFFS_TENACITY as f32;
        assert_eq!(tenacity_damage(0.0, false, 100.0, 3.0, t), 100.0);
        assert_eq!(tenacity_damage(buff, false, 100.0, 3.0, t), 50.0);
        assert_eq!(tenacity_damage(buff, true, 100.0, 3.0, t), 75.0);
        assert_eq!(tenacity_damage(buff, false, 100.0, 3.0 + 512.0, t), 25.0);
        assert_eq!(tenacity_damage(buff, false, 100.0, 105.0, t), 25.0);
        assert_eq!(tenacity_damage(buff, false, 100.0, DEATH_RM_ARC, t), 25.0);
        assert_eq!(tenacity_damage(buff, false, 100.0, 10001.0, t), 100.0);
    }
}
