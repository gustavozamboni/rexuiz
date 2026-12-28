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

/// The death types `damage` (`server/damage.qc`) treats apart
/// (`client-server/death.qh`).
pub const DEATH_HURTTRIGGER: f32 = 10003.0;
pub const DEATH_KILL: f32 = 10006.0;
pub const DEATH_TEAMCHANGE: f32 = 10009.0;
pub const DEATH_AUTOTEAMCHANGE: f32 = 10010.0;
pub const DEATH_MIRRORDAMAGE: f32 = 10014.0;
pub const DEATH_ROT: f32 = 10013.0;
pub const DEATH_FIRE: f32 = 10017.0;
pub const DEATH_RM_ENDURANCE: f32 = 10020.0;
pub const DEATH_RM_CONDUIT: f32 = 10018.0;
pub const DEATH_RM_VAMPIRE: f32 = 10019.0;
/// `DEATH_RM_ITEM`: healing from an item, silent.
pub const DEATH_RM_ITEM: f32 = 10024.0;
/// `NADGET_TRANSLOC`, `NADGET_LINKER`: the Translocator's and the Linking
/// Shell's numbers, the 5th and 7th from 100.
pub const NADGET_TRANSLOC: f32 = 104.0;
pub const NADGET_LINKER: f32 = 106.0;
/// `DEATH_FALL`, `DEATH_DROWN`, `DEATH_RM_MEODP`: more death types
/// `player_damage` (`server/player.qc`) treats apart.
pub const DEATH_FALL: f32 = 10000.0;
pub const DEATH_DROWN: f32 = 10002.0;
pub const DEATH_RM_MEODP: f32 = 10023.0;
/// `HITTYPE_NOINFO`: in `damage_radius`, no impact effect (the bit of
/// `HITTYPE_HEADSHOT`, "a trick").
pub const HITTYPE_NOINFO: i32 = 0x800;
/// `FLAG_CLIENT`: the flag of players' entities.
pub const FLAG_CLIENT: i32 = 8;
/// `HITTYPE_SECONDARY`: the bit of a weapon's secondary fire.
pub const HITTYPE_SECONDARY: i32 = 0x100;
/// `NADGET_SHIELD`: the Powershield nadget's number, the 6th from 100.
pub const NADGET_SHIELD: f32 = 105.0;
/// `RM_BUFFS_ADEPT`: the Adept buff's bit, the 10th.
pub const RM_BUFFS_ADEPT: i32 = 1 << 9;
/// `WEAPON_LASER`: the Laser's number (`common/weapon.qh`).
pub const WEAPON_LASER: f32 = 1.0;
/// The kinds of damage indicators (`RM_DAMAGE_*`, `client-server/rm.qh`).
pub const RM_DAMAGE_DEFAULT: f32 = 0.0;
pub const RM_DAMAGE_HEAL: f32 = 1.0;
pub const RM_DAMAGE_CRITICAL: f32 = 3.0;
pub const RM_DAMAGE_FRIENDLY_FIRE: f32 = 4.0;
/// Sound channels, volume and attenuation (`client-server/sound.qh`).
pub const CHAN_AUTO: f32 = 0.0;
pub const CHAN_PROJECTILE: f32 = 4.0;
pub const CHAN_PAIN: f32 = 6.0;
pub const VOL_BASE: f32 = 0.7;
pub const ATTN_NORM: f32 = 0.5;
/// `VM_CLIENTTYPE_REAL`: `clienttype` of a human player.
pub const VM_CLIENTTYPE_REAL: f32 = 1.0;
/// `VM_SOLID_CORPSE`: what a corpse is to traces.
pub const VM_SOLID_CORPSE: f32 = 5.0;
/// `DEAD_DYING`: the `deadflag` of a player dying.
pub const DEAD_DYING: f32 = 1.0;
/// `HITTYPE_HEADSHOT`, `HITTYPE_NOTEAMDAMAGE`: death type bits
/// (`client-server/hittype.qh`).
pub const HITTYPE_HEADSHOT: i32 = 0x800;
pub const HITTYPE_NOTEAMDAMAGE: i32 = 0x1000;
/// Entity flags (`client-server/flag.qh`, `vm.qh`).
pub const FLAG_GODMODE: i32 = 64;
pub const FLAG_ONGROUND: i32 = 512;
pub const FLAG_PROJECTILE: i32 = 32768;
/// `PLAYER_INDPENDENT_CLIPGROUP` (sic, `server/player.qh`): the
/// `clipgroup` of a player nobody hurts and who hurts nobody.
pub const PLAYER_INDEPENDENT_CLIPGROUP: f32 = 1337.0;
/// `IT_INVISIBILITY`: the invisibility's bit in `items`.
pub const IT_INVISIBILITY: i32 = 524288;
/// `DAMAGE_AIM`: a `takedamage` of what weapons aim at.
pub const DAMAGE_AIM: f32 = 2.0;
/// `RM_DAMAGE_NOTPLAYER`: the kind of damage indicator for hits on what
/// is not a player (`client-server/rm.qh`).
pub const RM_DAMAGE_NOTPLAYER: f32 = 2.0;

pub use crate::quakec::{add, bitand, bitor, scale, vlen};

/// `damage`'s head of a player, the box a hit must cross to be a head
/// shot: the middle 60 % of the player's box, from 30 % of the height
/// between the eyes and the top below the eyes, to the top. In QuakeC's
/// order of operations, so bit for bit.
pub fn head_box(origin: [f32; 3], mins: [f32; 3], maxs: [f32; 3], view_ofs: [f32; 3]) -> ([f32; 3], [f32; 3]) {
    let bottom = 1.3 * view_ofs[2] - 0.3 * maxs[2];
    let low = add(add(add(origin, scale([0.6, 0.0, 0.0], mins[0])), scale([0.0, 0.6, 0.0], mins[1])), scale([0.0, 0.0, 1.0], bottom));
    let high = add(add(add(origin, scale([0.6, 0.0, 0.0], maxs[0])), scale([0.0, 0.6, 0.0], maxs[1])), scale([0.0, 0.0, 1.0], maxs[2]));
    (low, high)
}

/// The friendly fire of a hit on a living team mate (`damage`'s team
/// rules, `g_teamdamage_threshold`, `g_mirrordamage`).
pub struct TeamHit {
    /// The attacker's `dmg_team` after the hit.
    pub dmg_team: f32,
    /// The damage mirrored back to the attacker: `mirror` times what the
    /// team damage went past the threshold, 0 below.
    pub mirrored: f32,
}

/// [`TeamHit`] of `damage` from an attacker with `dmg_team` team damage
/// so far.
pub fn team_hit(dmg_team: f32, threshold: f32, damage: f32, mirror: f32) -> TeamHit {
    let before = crate::quakec::max(&[dmg_team, threshold]);
    let after = dmg_team + damage;
    TeamHit { dmg_team: after, mirrored: if after > before { mirror * (after - before) } else { 0.0 } }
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
    fn the_head_is_the_top_of_the_middle_of_the_box() {
        // A player's box (-16 -16 -24, 16 16 45), eyes at 35, at 100 0 0.
        let (low, high) = head_box([100.0, 0.0, 0.0], [-16.0, -16.0, -24.0], [16.0, 16.0, 45.0], [0.0, 0.0, 35.0]);
        assert_eq!(low[..2], [100.0 - 9.6, -9.6]);
        assert_eq!(high[..2], [100.0 + 9.6, 9.6]);
        // 1.3 × 35 − 0.3 × 45, in floats.
        assert_eq!(low[2], 1.3f32 * 35.0 - 0.3 * 45.0);
        assert!((low[2] - 32.0).abs() < 1e-4);
        assert_eq!(high[2], 45.0);
    }

    #[test]
    fn team_damage_past_the_threshold_is_mirrored() {
        // Below the threshold: counted, nothing mirrored.
        let hit = team_hit(0.0, 10.0, 6.0, 0.5);
        assert_eq!((hit.dmg_team, hit.mirrored), (6.0, 0.0));
        // Crossing it: the part past it.
        let hit = team_hit(6.0, 10.0, 6.0, 0.5);
        assert_eq!((hit.dmg_team, hit.mirrored), (12.0, 1.0));
        // Past it: all of it.
        let hit = team_hit(12.0, 10.0, 6.0, 0.5);
        assert_eq!((hit.dmg_team, hit.mirrored), (18.0, 3.0));
    }

    #[test]
    fn float_bits_and_vectors_as_quakec() {
        assert_eq!(bitand(512.0 + 64.0 + 1.0, FLAG_GODMODE), 64.0);
        assert_eq!(bitand(577.0, !FLAG_ONGROUND), 65.0);
        assert_eq!(bitor(3.0, HITTYPE_HEADSHOT), 2051.0);
        assert_eq!(vlen([3.0, 4.0, 12.0]), 13.0);
        assert_eq!(add(scale([1.0, -2.0, 0.5], 2.0), [1.0, 1.0, 1.0]), [3.0, -3.0, 2.0]);
    }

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
