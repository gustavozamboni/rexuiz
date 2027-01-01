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

/// One buff of `RM_BUFFS_DEFS` (`client-server/rm/buffs.qh`): its bit,
/// its short name (in the settings and buff lists), its full name (shown)
/// and its colour.
#[derive(Debug, Clone, Copy)]
pub struct Def {
    pub bit: i32,
    pub name: &'static str,
    pub full_name: &'static str,
    pub color: [f32; 3],
}

/// The buffs, in their bits' order (a buff's index is its bit's).
pub const DEFS: [Def; 15] = [
    Def { bit: 1 << 0, name: "arc", full_name: "Arc", color: [0.20, 0.70, 1.00] },
    Def { bit: 1 << 1, name: "supply", full_name: "Supply", color: [0.20, 1.00, 0.20] },
    Def { bit: 1 << 2, name: "guard", full_name: "Guard", color: [0.30, 0.20, 1.00] },
    Def { bit: 1 << 3, name: "haste", full_name: "Haste", color: [1.00, 1.00, 0.20] },
    Def { bit: 1 << 4, name: "medic", full_name: "Medic", color: [1.00, 0.30, 1.00] },
    Def { bit: 1 << 5, name: "ignite", full_name: "Ignite", color: [1.00, 0.40, 0.00] },
    Def { bit: 1 << 6, name: "vampire", full_name: "Vampire", color: [1.00, 0.15, 0.00] },
    Def { bit: 1 << 7, name: "tenacity", full_name: "Tenacity", color: [0.66, 0.66, 0.73] },
    Def { bit: 1 << 8, name: "wrath", full_name: "Wrath", color: [0.55, 0.50, 1.00] },
    Def { bit: 1 << 9, name: "adept", full_name: "Adept", color: [0.57, 0.00, 1.00] },
    Def { bit: 1 << 10, name: "meodp", full_name: "Shiki", color: [0.10, 0.10, 0.10] },
    Def { bit: 1 << 11, name: "conduit", full_name: "Conduit", color: [0.50, 1.00, 0.80] },
    Def { bit: 1 << 12, name: "reaper", full_name: "Reaper", color: [0.65, 0.20, 0.00] },
    Def { bit: 1 << 13, name: "endurance", full_name: "Endurance", color: [0.83, 1.00, 0.36] },
    Def { bit: 1 << 14, name: "stealth", full_name: "Stealth", color: [0.25, 0.25, 0.25] },
];

/// `RM_BUFFS_FIRST`, `RM_BUFFS_LAST`: the buffs' lowest and highest bits.
pub const FIRST: i32 = 1;
pub const LAST: i32 = 1 << 14;

/// The buff whose bit `buff` is exactly (`rm_buffs_TypeToIndex` and the
/// other `switch`es): its index and definition.
pub fn def(buff: f32) -> Option<(usize, &'static Def)> {
    DEFS.iter().enumerate().find(|(_, d)| d.bit as f32 == buff)
}

/// `rm_buffs_NameToType`: the bit of the buff of this short name, also
/// the old names `bash` (Ignite) and `focus` (Conduit); 0 for another.
pub fn name_to_type(name: &[u8]) -> f32 {
    match DEFS.iter().find(|d| d.name.as_bytes() == name) {
        Some(d) => d.bit as f32,
        None if name == b"bash" => IGNITE as f32,
        None if name == b"focus" => CONDUIT as f32,
        None => 0.0,
    }
}

/// `rm_buffs_TypeToColor`: a buff's colour, or the mean of the colours
/// of the buffs in `buff` (summed in their bits' order, then scaled by
/// `1 / n`; QuakeC's division by zero gives 0, so no buff is black).
pub fn color(buff: f32) -> [f32; 3] {
    if let Some((_, d)) = def(buff) {
        return d.color;
    }
    let (mut c, mut n) = ([0.0f32; 3], 0.0f32);
    let mut o = FIRST as f32;
    while o <= LAST as f32 {
        if bitand(buff, o as i32) != 0.0 {
            let k = color(o);
            c = [c[0] + k[0], c[1] + k[1], c[2] + k[2]];
            n += 1.0;
        }
        o *= 2.0;
    }
    let inverse = if n != 0.0 { 1.0 / n } else { 0.0 };
    c.map(|x| x * inverse)
}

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
    fn buffs_named_and_coloured() {
        assert_eq!(DEFS[6].bit, VAMPIRE);
        assert_eq!(DEFS[13].bit, ENDURANCE);
        assert_eq!(LAST, DEFS[14].bit);
        assert_eq!(name_to_type(b"meodp"), (1 << 10) as f32);
        assert_eq!(name_to_type(b"bash"), IGNITE as f32);
        assert_eq!(name_to_type(b"Arc"), 0.0);
        assert_eq!(def(3.0).map(|(k, _)| k), None);
        assert_eq!(color(ARC as f32), [0.2, 0.7, 1.0]);
        // Two buffs: their mean; none: black.
        assert_eq!(color((ARC | 2) as f32), [(0.2f32 + 0.2) * 0.5, (0.7f32 + 1.0) * 0.5, (1.0f32 + 0.2) * 0.5]);
        assert_eq!(color(0.0), [0.0; 3]);
    }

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
