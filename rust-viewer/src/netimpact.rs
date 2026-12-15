//! A server's impacts (`NET_TE_CSQC_EFFECT_IMPACT`, read by
//! `effect_impact_read`): what each impact type shows and plays. Most are
//! the local game's [`ImpactKind`]s; the RM types have their own effects,
//! some in the shooter's team colour.

use glam::Vec3;

use crate::weapons::ImpactKind;

/// `net_decompress_vec`'s direction (its length, from `net_log_table`,
/// is not needed: the impact normalises the force). `data` is the short
/// as read, its 16 bits taken as they are: pitch in the top 4, yaw in the
/// next 5, both in 32nds of a turn; pitch 0 is straight up, or down with
/// yaw 31. Zero for 0.
pub fn decompress_direction(data: i32) -> Vec3 {
    let data = data as u16;
    if data == 0 {
        return Vec3::ZERO;
    }
    let pitch = f32::from((data & 0xF000) >> 12);
    let yaw = f32::from((data & 0x0F80) >> 7);
    if pitch == 0.0 {
        return Vec3::new(0.0, 0.0, if yaw == 31.0 { -1.0 } else { 1.0 });
    }
    // 0.196...: a 32nd of a turn.
    let step = std::f32::consts::PI / 16.0;
    let (yaw, pitch) = (step * yaw, step * pitch - std::f32::consts::FRAC_PI_2);
    Vec3::new(yaw.cos() * pitch.cos(), yaw.sin() * pitch.cos(), -pitch.sin())
}

/// What an impact shows: the `effectinfo.txt` effect, how far off the wall
/// it starts (`org2 = org + backoff * offset`), whether it moves away at
/// `backoff * 1000`, its count, and whether the wall's normal is the
/// backoff when one is found (`trace_line` 16 units each way); else the
/// backoff is against the force.
#[derive(Debug, Clone, PartialEq)]
pub struct Look {
    pub effect: String,
    pub offset: f32,
    pub moving: bool,
    pub count: f32,
    pub wall_normal: bool,
}

/// `EFFECT_IMPACT_*` from 15: the RM types, outside [`ImpactKind`].
const RM_GRENADE: i32 = 15;
const RM_LASER: i32 = 16;
const RM_PLASMA_SHARD: i32 = 17;
const RM_PLASMA: i32 = 18;

/// The local kind of impact type `kind` (`EFFECT_IMPACT_PELLET` 1 to
/// `EFFECT_IMPACT_HOOKBOOMB` 14, and `EFFECT_IMPACT_RM_PRYAXE` 19).
fn local_kind(kind: i32) -> Option<ImpactKind> {
    Some(match kind {
        1 => ImpactKind::Pellet,
        2 => ImpactKind::Bullet,
        3 => ImpactKind::Laser,
        4 => ImpactKind::Grenade,
        5 => ImpactKind::Rocket,
        6 => ImpactKind::Hagar,
        7 => ImpactKind::Plasma,
        8 => ImpactKind::PlasmaCombo,
        9 => ImpactKind::PlasmaBall,
        10 => ImpactKind::Crylink,
        11 => ImpactKind::CrylinkBig,
        12 => ImpactKind::Fireball,
        13 => ImpactKind::Nex,
        14 => ImpactKind::HookBomb,
        19 => ImpactKind::PryAxe,
        _ => return None,
    })
}

/// `team_index_def`: the team colour's number, 1 to 4, else `default`.
fn team_index(team: i32, default: i32) -> i32 {
    match team {
        5 => 1,
        14 => 2,
        13 => 3,
        10 => 4,
        _ => default,
    }
}

/// What impact type `kind` shows for a shooter of team colour `team` (0
/// outside team games); `None` for an unknown type ("Unhandled").
pub fn look(kind: i32, team: i32) -> Option<Look> {
    let rm = |effect: String, offset: f32| Look { effect, offset, moving: false, count: 1.0, wall_normal: true };
    match kind {
        RM_GRENADE => Some(rm("RM_EXPLOSION".into(), 6.0)),
        // The laser in the team colour, else team 1; the shard team 2.
        RM_LASER | RM_PLASMA_SHARD => {
            let default = if kind == RM_LASER { 1 } else { 2 };
            Some(rm(format!("RM_HG_PLASMA_SHARD_EXPLODE_TEAM{}", team_index(team, default)), 6.0))
        }
        RM_PLASMA => Some(rm(format!("RM_HG_PLASMA_EXPLODE_TEAM{}", team_index(team, 2)), 2.0)),
        _ => {
            let k = local_kind(kind)?;
            let (effect, offset, moving) = k.effect();
            Some(Look { effect: effect.into(), offset, moving, count: k.count(), wall_normal: k.uses_wall_normal() })
        }
    }
}

/// The sound of impact type `kind` and its attenuation, played 2 units
/// off the wall unless the impact is silent; `r` is its `prandom()`.
pub fn sound(kind: i32, r: f32) -> Option<(&'static str, f32)> {
    match kind {
        RM_GRENADE => Some(("weapons/grenade_impact.wav", crate::audio::ATTN_NORM)),
        RM_LASER | RM_PLASMA_SHARD => Some(("weapons/electro_impact.wav", crate::audio::ATTN_NORM)),
        RM_PLASMA => Some(("weapons/hookbomb_impact.wav", crate::audio::ATTN_NORM)),
        _ => local_kind(kind)?.sound(r),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn forces_decompress_to_their_direction() {
        assert_eq!(decompress_direction(0), Vec3::ZERO);
        assert_eq!(decompress_direction(0x0001), Vec3::Z);
        assert_eq!(decompress_direction((31 << 7) | 1), Vec3::NEG_Z);
        // Pitch 8 (level), yaw 0: along +x; yaw 8: along +y.
        assert!((decompress_direction((8 << 12) | 5) - Vec3::X).length() < 1e-6);
        assert!((decompress_direction((8 << 12) | (8 << 7) | 5) - Vec3::Y).length() < 1e-6);
        // The short arrives signed: its bits are what count.
        // (pitch 12: 45 degrees down).
        let h = std::f32::consts::FRAC_1_SQRT_2;
        assert!((decompress_direction(((12 << 12) | 5) - 0x10000) - Vec3::new(h, 0.0, -h)).length() < 1e-6);
    }

    #[test]
    fn impact_types_show_the_client_effects() {
        // A uzi bullet: `machinegun_impact`, 2 units off, moving out.
        let bullet = look(2, 0).unwrap();
        assert_eq!((bullet.effect.as_str(), bullet.offset, bullet.moving, bullet.wall_normal), ("machinegun_impact", 2.0, true, true));
        assert_eq!(look(5, 0).unwrap().effect, "rocket_explode");
        // The nex backs off along its rail; the pry axe counts 5.
        assert!(!look(13, 0).unwrap().wall_normal);
        assert_eq!(look(19, 0).unwrap().count, 5.0);
        // RM types in the team colour, or their default team.
        assert_eq!(look(16, 14).unwrap().effect, "RM_HG_PLASMA_SHARD_EXPLODE_TEAM2");
        assert_eq!(look(16, 0).unwrap().effect, "RM_HG_PLASMA_SHARD_EXPLODE_TEAM1");
        assert_eq!(look(17, 0).unwrap().effect, "RM_HG_PLASMA_SHARD_EXPLODE_TEAM2");
        assert_eq!(look(18, 5).unwrap().effect, "RM_HG_PLASMA_EXPLODE_TEAM1");
        assert_eq!(look(0, 0), None);
        assert_eq!(look(20, 0), None);
        // Bullets ricochet one time in five.
        assert_eq!(sound(2, 0.01).map(|s| s.0), Some("weapons/ric1.wav"));
        assert_eq!(sound(2, 0.5), None);
        assert_eq!(sound(15, 0.5).map(|s| s.0), Some("weapons/grenade_impact.wav"));
    }
}
