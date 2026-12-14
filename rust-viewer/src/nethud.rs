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

/// `CLIENT_VERSION_BOT` in the `cv` score field.
const CLIENT_VERSION_BOT: i32 = 7;

/// The scoreboard's rows from the server's scores (`score_player_read`,
/// labelled by `score_info_read`), the slots' names and colours, and your
/// slot (`player_localentnum - 1`): the players with a slot, in slot
/// order; a bot is one whose `cv` field says so. Accuracy is not sent to
/// other players: the best weapon column stays empty.
pub fn scoreboard(
    labels: &[String],
    rows: &std::collections::BTreeMap<u32, crate::client::PlayerScores>,
    slots: &[crate::client::Score],
    own_slot: usize,
) -> crate::scoreboard::Scores {
    let mut players: Vec<(usize, &crate::client::PlayerScores)> = rows.values().filter_map(|r| Some((r.slot?, r))).collect();
    players.sort_by_key(|(slot, _)| *slot);
    // Nobody highlighted until your row is found (connecting).
    let mut scores = crate::scoreboard::Scores { own: usize::MAX, ..crate::scoreboard::Scores::default() };
    for (slot, r) in players {
        let info = slots.get(slot);
        if slot == own_slot {
            scores.own = scores.players.len();
        }
        scores.numbers.push(slot + 1);
        scores.players.push(crate::scoreboard::Player {
            name: info.map_or_else(String::new, |i| i.name.clone()),
            colors: info.map_or(0, |i| i.colors),
            bot: r.get(labels, "cv") == CLIENT_VERSION_BOT,
            score: crate::scoreboard::Score {
                kills: r.get(labels, "kills"),
                deaths: r.get(labels, "deaths"),
                suicides: r.get(labels, "suicides"),
                score: r.get(labels, "score"),
            },
            accuracy: crate::scoreboard::Accuracy::default(),
        });
    }
    scores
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
    fn scores_become_rows() {
        use crate::client::{PlayerScores, Score};
        let labels: Vec<String> = ["team", "kills", "deaths", "suicides", "score", "cv"].map(String::from).into();
        let row = |slot: usize, fields: &[(usize, i32)]| PlayerScores { slot: Some(slot), fields: fields.iter().copied().collect() };
        let rows = [(300, row(2, &[(1, 4), (2, 1), (4, 3), (5, 7)])), (301, row(0, &[(4, -1)])), (302, PlayerScores::default())].into_iter().collect();
        let slots = vec![Score { name: "You".into(), colors: 0x11, frags: 0 }, Score::default(), Score { name: "[BOT]Eve".into(), colors: 0x22, frags: 0 }];
        let s = scoreboard(&labels, &rows, &slots, 0);
        assert_eq!((s.players.len(), s.own, s.numbers.clone()), (2, 0, vec![1, 3]));
        let eve = &s.players[1];
        assert_eq!((eve.name.as_str(), eve.colors, eve.bot), ("[BOT]Eve", 0x22, true));
        assert_eq!((eve.score.kills, eve.score.deaths, eve.score.suicides, eve.score.score), (4, 1, 0, 3));
        assert!(!s.players[0].bot);
        assert_eq!(scoreboard(&labels, &rows, &slots, 5).own, usize::MAX);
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
