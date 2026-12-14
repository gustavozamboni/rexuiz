//! The HUD on a server: what Rexuiz's client QuakeC (`client/sbar.qc`,
//! `sbar_draw`) reads from the stats the server sends (`getstati`,
//! `getstatf`), turned into the viewer's [`crate::hud::Status`].
//!
//! Integer stats are the values themselves; a float stat travels as its
//! 32 bits (`getstatf` reads the same int as a float).

/// `VM_STAT_*` (`client/vm.qh`), the engine's stats.
pub const HEALTH: usize = 0;
pub const ARMOR: usize = 4;
pub const SHELLS: usize = 6;
pub const ITEMS: usize = 15;
/// `STAT_*` (`client-server/stat.qh`), from 32 on.
pub const WEAPONS: usize = 33;
pub const SWITCHWEAPON: usize = 34;
pub const GAMESTARTTIME: usize = 35;
pub const STRENGTH_FINISHED: usize = 36;
pub const INVINCIBLE_FINISHED: usize = 37;
pub const SPEED_FINISHED: usize = 38;
pub const INVISIBILITY_FINISHED: usize = 39;
pub const FUEL: usize = 43;
pub const BULLETS_LOADED: usize = 46;
pub const AKIMBO_FINISHED: usize = 74;
pub const WEAPONS_EXTRA: usize = 83;

/// `IT_POWERUPS`: `IT_AKIMBO | IT_FUEL | IT_INVISIBILITY | IT_INVINCIBLE
/// | IT_STRENGTH | IT_SPEED`.
const IT_POWERUPS: i32 = 64 | 128 | 524_288 | 16_384 | 4_194_304 | 1_048_576;
/// `WEAPON_LAST` (`WEAPON_MELEE`): weapons past it use the extra bits.
const WEAPON_LAST: u32 = 19;
/// `sbar_starttime` of a warmup without end.
const ENDLESS_WARMUP: f32 = -999_999.0;

/// `getstatf`.
pub fn float(stats: &[i32], n: usize) -> f32 {
    f32::from_bits(stats.get(n).copied().unwrap_or(0) as u32)
}

fn int(stats: &[i32], n: usize) -> i32 {
    stats.get(n).copied().unwrap_or(0)
}

/// Whether the stats hold weapon `id` (`weapon_register_common`: bit
/// `id - 1` of `STAT_WEAPONS`, past `WEAPON_LAST` bit `id - 20` of
/// `STAT_WEAPONS_EXTRA`).
pub fn carries(stats: &[i32], id: u32) -> bool {
    match id {
        0 => false,
        1..=WEAPON_LAST => int(stats, WEAPONS) as u32 & (1 << (id - 1)) != 0,
        _ => (id - 1 - WEAPON_LAST) < 32 && int(stats, WEAPONS_EXTRA) as u32 & (1 << (id - 1 - WEAPON_LAST)) != 0,
    }
}

/// What the HUD shows, from `stats` and the server's weapons (`id`,
/// short name, from `weapon_info_read`), at `time` on the client's clock.
#[derive(Debug, Clone, PartialEq)]
pub struct NetStatus {
    pub health: f32,
    pub armor: f32,
    /// Shells, nails, rockets and cells.
    pub ammo: [f32; 4],
    /// The weapons carried, by short name, in the server's order.
    pub weapons: Vec<String>,
    /// The weapon switched to (`STAT_SWITCHWEAPON`), empty when none.
    pub current: String,
    /// `STAT_BULLETS_LOADED` when not 0, at least 0.
    pub clip: Option<f32>,
    /// Powerups and their seconds left, when `IT_POWERUPS` is set.
    pub powerups: Vec<(&'static str, f32)>,
    /// `STAT_FUEL` when a powerup bit is set.
    pub fuel: Option<f32>,
    /// Seconds since the game started (`time - sbar_starttime`); in a
    /// warmup, which the server marks with a negative start time, the
    /// seconds of warmup.
    pub elapsed: f32,
}

pub fn status(stats: &[i32], weapon_list: &[(u32, String)], time: f32) -> NetStatus {
    let items = int(stats, ITEMS);
    let switched = int(stats, SWITCHWEAPON) as u32;
    let mut powerups = Vec::new();
    let mut fuel = None;
    if items & IT_POWERUPS != 0 {
        for (name, stat) in [
            ("strength", STRENGTH_FINISHED),
            ("invincible", INVINCIBLE_FINISHED),
            ("invisibility", INVISIBILITY_FINISHED),
            ("speed", SPEED_FINISHED),
            ("akimbo", AKIMBO_FINISHED),
        ] {
            let finished = float(stats, stat);
            if finished != 0.0 {
                powerups.push((name, finished - time));
            }
        }
        fuel = Some(int(stats, FUEL) as f32);
    }
    let start = float(stats, GAMESTARTTIME);
    let elapsed = if start < 0.0 {
        // `sbar_timeleft = -sbar_starttime - time` counts down to the end
        // of a warmup; the viewer's timer counts up.
        if start == ENDLESS_WARMUP { time } else { time + start }
    } else {
        time - start
    };
    let clip = int(stats, BULLETS_LOADED);
    NetStatus {
        health: int(stats, HEALTH) as f32,
        armor: int(stats, ARMOR) as f32,
        ammo: std::array::from_fn(|i| int(stats, SHELLS + i) as f32),
        weapons: weapon_list.iter().filter(|(id, _)| carries(stats, *id)).map(|(_, n)| n.clone()).collect(),
        current: weapon_list.iter().find(|(id, _)| *id == switched).map(|(_, n)| n.clone()).unwrap_or_default(),
        clip: (clip != 0).then_some(clip.max(0) as f32),
        powerups,
        fuel,
        elapsed,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stat_numbers_follow_the_quakec() {
        // The enum of `client-server/stat.qh`, counted from its first value.
        let Ok(text) = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../1vs1/qcsrc/client-server/stat.qh")) else { return };
        let body = &text[text.find("enum {").unwrap() + 6..text.find("};").unwrap()];
        let names: Vec<&str> = body
            .lines()
            .map(|l| l.split("//").next().unwrap().trim().trim_end_matches(',').split('=').next().unwrap().trim())
            .filter(|l| !l.is_empty())
            .collect();
        let number = |name: &str| 32 + names.iter().position(|n| *n == name).unwrap();
        for (name, n) in [
            ("STAT_WEAPONS", WEAPONS),
            ("STAT_SWITCHWEAPON", SWITCHWEAPON),
            ("STAT_GAMESTARTTIME", GAMESTARTTIME),
            ("STAT_STRENGTH_FINISHED", STRENGTH_FINISHED),
            ("STAT_INVINCIBLE_FINISHED", INVINCIBLE_FINISHED),
            ("STAT_SPEED_FINISHED", SPEED_FINISHED),
            ("STAT_INVISIBILITY_FINISHED", INVISIBILITY_FINISHED),
            ("STAT_FUEL", FUEL),
            ("STAT_BULLETS_LOADED", BULLETS_LOADED),
            ("STAT_AKIMBO_FINISHED", AKIMBO_FINISHED),
            ("STAT_WEAPONS_EXTRA", WEAPONS_EXTRA),
        ] {
            assert_eq!(number(name), n, "{name}");
        }
    }

    #[test]
    fn stats_become_the_hud() {
        let mut stats = vec![0i32; 256];
        stats[HEALTH] = 150;
        stats[ARMOR] = 25;
        stats[SHELLS..SHELLS + 4].copy_from_slice(&[10, 20, 30, 40]);
        // Laser (1), shotgun (2) and an extra weapon (21).
        stats[WEAPONS] = 0b11;
        stats[WEAPONS_EXTRA] = 0b10;
        stats[SWITCHWEAPON] = 2;
        stats[ITEMS] = 4_194_304;
        stats[STRENGTH_FINISHED] = 40.0f32.to_bits() as i32;
        stats[GAMESTARTTIME] = 5.0f32.to_bits() as i32;
        stats[BULLETS_LOADED] = -1;
        let list: Vec<(u32, String)> = [(1, "laser"), (2, "shotgun"), (3, "uzi"), (21, "extra")].map(|(i, n)| (i, n.to_string())).into();
        let s = status(&stats, &list, 30.0);
        assert_eq!((s.health, s.armor, s.ammo), (150.0, 25.0, [10.0, 20.0, 30.0, 40.0]));
        assert_eq!((s.weapons, s.current.as_str()), (vec!["laser".to_string(), "shotgun".into(), "extra".into()], "shotgun"));
        assert_eq!((s.powerups, s.fuel, s.elapsed, s.clip), (vec![("strength", 10.0)], Some(0.0), 25.0, Some(0.0)));
        // Without the powerup bits, no timers; a warmup counts from its start.
        stats[ITEMS] = 0;
        stats[GAMESTARTTIME] = (-20.0f32).to_bits() as i32;
        stats[BULLETS_LOADED] = 0;
        let s = status(&stats, &list, 30.0);
        assert_eq!((s.powerups.len(), s.fuel, s.elapsed, s.clip), (0, None, 10.0, None));
    }
}
