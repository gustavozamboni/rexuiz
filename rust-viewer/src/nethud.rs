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
pub const SPECSTATUS: usize = 82;
pub const WEAPONS_EXTRA: usize = 83;
/// `STAT_TIMELIMIT` (DarkPlacesRM): the time limit in minutes, a float.
pub const TIMELIMIT: usize = 236;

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
    /// The timer ([`clock`]).
    pub timer: crate::hud::Timer,
    /// Seconds left (`sbar_timeleft`) and the time limit in minutes
    /// (`sbar_timelimit`, 0: none).
    pub time_left: f32,
    pub time_limit: f32,
    /// `STAT_ITEMS`.
    pub items: i32,
}

/// Whom the view shows, from `STAT_SPECSTATUS` as `CSQC_UpdateView`
/// reads it: 0 before the server says (`sbar_hidescores`); else the low
/// byte is the entity viewed (slot + 1), bit 256 the spectator's zoom
/// button and bit 512, when the entity is yours, observing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ViewMode {
    /// The server has not said yet.
    Waiting,
    /// Flying free as an observer.
    Observing,
    /// Spectating the player of this entity.
    Following(u32),
    /// In the game, alive.
    Playing,
    /// In the game, dead (health 0 or less).
    Dead,
}

/// What the spectator note says (`spectator_note_message`) in `mode`,
/// keys named as bound by default (`+attack` the left button, `+attack2`
/// the right one, `+jump` Space); `name` is the player followed. `None`
/// while playing alive.
pub fn mode_note(mode: ViewMode, name: &str) -> Option<String> {
    match mode {
        ViewMode::Playing => None,
        ViewMode::Waiting => Some("Joining...".into()),
        ViewMode::Observing => Some("Observing\nLeft click: spectate a player  ·  Space: join".into()),
        ViewMode::Following(_) => Some(format!("Spectating {name}\nLeft click: next player  ·  Right click: observe  ·  Space: join")),
        ViewMode::Dead => Some("Dead\nLeft click: respawn".into()),
    }
}

/// The [`ViewMode`] of `stats` for your own entity `own_entity`.
pub fn view_mode(stats: &[i32], own_entity: u32) -> ViewMode {
    let spec = int(stats, SPECSTATUS);
    if spec == 0 {
        return ViewMode::Waiting;
    }
    let viewed = (spec & 255) as u32;
    if viewed != own_entity {
        ViewMode::Following(viewed)
    } else if spec & 512 != 0 {
        ViewMode::Observing
    } else if int(stats, HEALTH) <= 0 {
        ViewMode::Dead
    } else {
        ViewMode::Playing
    }
}

/// `sbar_draw`'s clock and `sbar_timer` (`sbar_increment_maptime 0`, the
/// game's default) from `STAT_GAMESTARTTIME` and `STAT_TIMELIMIT` at
/// `time`: the timer, the seconds left and the time limit. A negative
/// start time is a warmup that ends at its opposite (-999999: no end,
/// no limit). Without a limit the timer counts up from the start, 00:00
/// before it; with one it counts down, yellow under 5 minutes, red under
/// 1, without minutes in the last one, and once over counts the seconds
/// past it (`-1 - left`).
pub fn clock(stats: &[i32], time: f32) -> (crate::hud::Timer, f32, f32) {
    let mut start = float(stats, GAMESTARTTIME);
    let mut limit = float(stats, TIMELIMIT);
    let left = if start < 0.0 {
        let left = -start - time;
        limit = if start == ENDLESS_WARMUP { 0.0 } else { -start };
        start = 0.0;
        left
    } else {
        limit * 60.0 + start - time
    };
    let color = if left >= 300.0 || limit == 0.0 {
        glam::Vec3::ONE
    } else if left >= 60.0 {
        glam::Vec3::new(1.0, 1.0, 0.0)
    } else {
        glam::Vec3::new(1.0, 0.0, 0.0)
    };
    let timer = if limit == 0.0 {
        let mut t = crate::hud::Timer::elapsed(if time < start { 0.0 } else { time - start });
        t.color = color;
        t
    } else {
        let mut shown = left;
        let mut hide_minutes = false;
        if shown < 0.0 {
            shown = (-1.0 - shown).max(0.0);
        } else if shown <= 59.0 {
            hide_minutes = true;
        }
        let shown = shown.ceil();
        let minutes = (shown / 60.0).floor();
        crate::hud::Timer { minutes, seconds: shown - minutes * 60.0, hide_minutes, color }
    };
    (timer, left, limit)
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
    let (timer, time_left, time_limit) = clock(stats, time);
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
        timer,
        time_left,
        time_limit,
        items,
    }
}

/// The `country` score field's two characters, the first in the low
/// byte (`IP2C_SetCountry_Internal`); empty if either is missing, as
/// `sbar_field_get` shows it.
pub fn country_code(field: i32) -> String {
    let (a, b) = ((field & 0xff) as u8, ((field >> 8) & 0xff) as u8);
    if a == 0 || b == 0 || !a.is_ascii_graphic() || !b.is_ascii_graphic() || a == b'/' || b == b'/' {
        return String::new();
    }
    [a as char, b as char].iter().collect()
}

/// `CLIENT_VERSION_BOT` in the `cv` score field.
pub const CLIENT_VERSION_BOT: i32 = 7;

/// The systems and builds a Rust server told (`rs_os`, `rs_build`, by
/// entity: slot + 1) on the scoreboard's players: a player in either is
/// a Rust viewer.
pub fn with_rust(
    scores: &mut crate::scoreboard::Scores,
    os: &std::collections::HashMap<u32, rexuiz_assets::os::Os>,
    builds: &std::collections::HashMap<u32, u32>,
) {
    for (player, number) in scores.players.iter_mut().zip(&scores.numbers) {
        let n = u32::try_from(*number).unwrap_or(0);
        player.os = os.get(&n).copied();
        let build = builds.get(&n).copied();
        player.rust = (player.os.is_some() || build.is_some()).then_some(build);
    }
}

/// The scoreboard's rows from the server's scores (`score_player_read`,
/// labelled by `score_info_read`), the slots' names and colours, and your
/// slot (`player_localentnum - 1`): the players with a slot, in slot
/// order; a bot is one whose `cv` field says so. Accuracy is not sent to
/// other players: the best weapon column stays empty. The `cv` and `cn`
/// columns are there when the server sends their fields; the flags are
/// in `gfx/flagicons/FLAG_SUBPATH` (`sv_ip2country_subpath`).
pub fn scoreboard(
    labels: &[String],
    flag_subpath: &str,
    rows: &std::collections::BTreeMap<u32, crate::client::PlayerScores>,
    slots: &[crate::client::Score],
    own_slot: usize,
) -> crate::scoreboard::Scores {
    let mut players: Vec<(usize, Option<&crate::client::PlayerScores>)> = rows.values().filter_map(|r| Some((r.slot?, Some(r)))).collect();
    // `sbar_scoreboard_draw`'s check for downloaders: a named slot without
    // scores is listed as a spectator.
    for (slot, info) in slots.iter().enumerate() {
        if !info.name.is_empty() && !players.iter().any(|(s, _)| *s == slot) {
            players.push((slot, None));
        }
    }
    players.sort_by_key(|(slot, _)| *slot);
    // Nobody highlighted until your row is found (connecting).
    let has = |label: &str| labels.iter().any(|l| l == label);
    let mut scores = crate::scoreboard::Scores {
        own: usize::MAX,
        hide_version: !has("cv"),
        flags: has("country").then(|| crate::scoreboard::flag_folder(flag_subpath)),
        ..crate::scoreboard::Scores::default()
    };
    let empty = crate::client::PlayerScores::default();
    for (slot, row) in players {
        let info = slots.get(slot);
        let r = row.unwrap_or(&empty);
        // `score_player_read`: a negative team is a spectator.
        let team = labels.iter().any(|l| l == "team").then(|| r.get(labels, "team"));
        if slot == own_slot {
            scores.own = scores.players.len();
        }
        scores.numbers.push(slot + 1);
        scores.players.push(crate::scoreboard::Player {
            name: info.map_or_else(String::new, |i| i.name.clone()),
            colors: info.map_or(0, |i| i.colors),
            bot: r.get(labels, "cv") == CLIENT_VERSION_BOT,
            version: Some(r.get(labels, "cv")),
            country: country_code(r.get(labels, "country")),
            score: crate::scoreboard::Score {
                kills: r.get(labels, "kills"),
                deaths: r.get(labels, "deaths"),
                suicides: r.get(labels, "suicides"),
                score: r.get(labels, "score"),
            },
            accuracy: crate::scoreboard::Accuracy::default(),
            ping: row.map(|_| info.map_or(0, |i| i.ping)),
            packet_loss: info.map_or(0, |i| i.packet_loss),
            spectator: row.is_none() || team.is_some_and(|t| t < 0),
            os: None,
            rust: None,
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
            ("STAT_SPECSTATUS", SPECSTATUS),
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
        let slots = vec![Score { name: "You".into(), colors: 0x11, ..Score::default() }, Score::default(), Score { name: "[BOT]Eve".into(), colors: 0x22, ..Score::default() }];
        let s = scoreboard(&labels, "", &rows, &slots, 0);
        assert_eq!((s.players.len(), s.own, s.numbers.clone()), (2, 0, vec![1, 3]));
        let eve = &s.players[1];
        assert_eq!((eve.name.as_str(), eve.colors, eve.bot), ("[BOT]Eve", 0x22, true));
        assert_eq!((eve.score.kills, eve.score.deaths, eve.score.suicides, eve.score.score), (4, 1, 0, 3));
        assert!(!s.players[0].bot);
        assert_eq!(scoreboard(&labels, "", &rows, &slots, 5).own, usize::MAX);
    }

    #[test]
    fn versions_and_countries_come_from_their_fields() {
        use crate::client::{PlayerScores, Score};
        // "fr" and "17" as `IP2C_SetCountry_Internal` packs them.
        let code = |c: &str| i32::from(c.as_bytes()[0]) | (i32::from(c.as_bytes()[1]) << 8);
        assert_eq!((country_code(code("fr")), country_code(code("17"))), ("fr".into(), "17".into()));
        assert_eq!((country_code(0), country_code(i32::from(b'f'))), (String::new(), String::new()));
        let labels: Vec<String> = ["score", "cv", "country"].map(String::from).into();
        let rows = [(300, PlayerScores { slot: Some(0), fields: [(1, 3), (2, code("br"))].into_iter().collect() })].into_iter().collect();
        let slots = vec![Score { name: "A".into(), ..Score::default() }];
        let s = scoreboard(&labels, "v2", &rows, &slots, 0);
        assert_eq!((s.players[0].version, s.players[0].country.as_str()), (Some(3), "br"));
        assert_eq!((s.hide_version, s.flags.as_deref()), (false, Some("gfx/flagicons/v2")));
        // `sv_clientversion_hidden 1` and `sv_ip2country 0`: no columns.
        let labels: Vec<String> = ["score", "cvhidden"].map(String::from).into();
        let s = scoreboard(&labels, "", &rows, &slots, 0);
        assert_eq!((s.hide_version, s.flags), (true, None));
        assert_eq!(crate::scoreboard::flag_picture("gfx/flagicons", "17", 1.0), "gfx/flagicons/17-18");
        assert_eq!(crate::scoreboard::flag_picture("gfx/flagicons", "", 0.0), "gfx/flagicons/xx");
    }

    #[test]
    fn spectators_and_pings_join_the_rows() {
        use crate::client::{PlayerScores, Score};
        let labels: Vec<String> = ["team", "kills", "score"].map(String::from).into();
        let row = |slot: usize, fields: &[(usize, i32)]| PlayerScores { slot: Some(slot), fields: fields.iter().copied().collect() };
        // Slot 0 plays, slot 1 has team -1, slot 2 has no scores yet,
        // slot 3 is empty.
        let rows = [(300, row(0, &[(2, 5)])), (301, row(1, &[(0, -1)]))].into_iter().collect();
        let named = |name: &str, ping: i32, loss: i32| Score { name: name.into(), ping, packet_loss: loss, ..Score::default() };
        let slots = vec![named("A", 42, 3), named("B", 0, 0), named("C", 99, 0), Score::default()];
        let s = scoreboard(&labels, "", &rows, &slots, 2);
        let got: Vec<(&str, Option<i32>, i32, bool)> = s.players.iter().map(|p| (p.name.as_str(), p.ping, p.packet_loss, p.spectator)).collect();
        assert_eq!(got, [("A", Some(42), 3, false), ("B", Some(0), 0, true), ("C", None, 0, true)]);
        assert_eq!((s.own, s.numbers.clone()), (2, vec![1, 2, 3]));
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
        assert_eq!((s.powerups, s.fuel, s.timer, s.clip), (vec![("strength", 10.0)], Some(0.0), crate::hud::Timer::elapsed(25.0), Some(0.0)));
        // Without the powerup bits, no timers.
        stats[ITEMS] = 0;
        stats[GAMESTARTTIME] = (-20.0f32).to_bits() as i32;
        stats[BULLETS_LOADED] = 0;
        let s = status(&stats, &list, 30.0);
        assert_eq!((s.powerups.len(), s.fuel, s.clip), (0, None, None));
    }

    #[test]
    fn the_spectatee_status_tells_the_view_mode() {
        let mut stats = vec![0; 256];
        stats[HEALTH] = 100;
        // Nothing yet: waiting (`sbar_hidescores`).
        assert_eq!(view_mode(&stats, 1), ViewMode::Waiting);
        stats[SPECSTATUS] = 1;
        assert_eq!(view_mode(&stats, 1), ViewMode::Playing);
        stats[SPECSTATUS] = 1 | 512;
        assert_eq!(view_mode(&stats, 1), ViewMode::Observing);
        // Another entity, the zoom bit aside: following player 3.
        stats[SPECSTATUS] = 3 | 256;
        assert_eq!(view_mode(&stats, 1), ViewMode::Following(3));
        stats[SPECSTATUS] = 1;
        stats[HEALTH] = 0;
        assert_eq!(view_mode(&stats, 1), ViewMode::Dead);
        assert_eq!(mode_note(ViewMode::Playing, ""), None);
        assert!(mode_note(ViewMode::Following(3), "Hellfire").unwrap().starts_with("Spectating Hellfire\n"));
        assert!(mode_note(ViewMode::Observing, "").unwrap().starts_with("Observing\n"));
    }

    #[test]
    fn the_timer_counts_down_a_time_limit() {
        use crate::hud::Timer;
        use glam::Vec3;
        let mut stats = vec![0i32; 256];
        let set = |stats: &mut Vec<i32>, start: f32, limit: f32| {
            stats[GAMESTARTTIME] = start.to_bits() as i32;
            stats[TIMELIMIT] = limit.to_bits() as i32;
        };
        let (yellow, red) = (Vec3::new(1.0, 1.0, 0.0), Vec3::new(1.0, 0.0, 0.0));
        // 10 minutes from 100 s: 7:00 left in white, 3:20 in yellow, the
        // last 30 s in red without minutes, then the seconds past it.
        set(&mut stats, 100.0, 10.0);
        let at = |stats: &Vec<i32>, t: f32| clock(stats, t);
        assert_eq!(at(&stats, 280.0), (Timer { minutes: 7.0, seconds: 0.0, hide_minutes: false, color: Vec3::ONE }, 420.0, 10.0));
        assert_eq!(at(&stats, 500.0).0, Timer { minutes: 3.0, seconds: 20.0, hide_minutes: false, color: yellow });
        assert_eq!(at(&stats, 670.5).0, Timer { minutes: 0.0, seconds: 30.0, hide_minutes: true, color: red });
        assert_eq!(at(&stats, 705.0).0, Timer { minutes: 0.0, seconds: 4.0, hide_minutes: false, color: red });
        // No limit: the time since the start, 00:00 before it.
        set(&mut stats, 100.0, 0.0);
        assert_eq!(at(&stats, 175.0).0, Timer::elapsed(75.0));
        assert_eq!(at(&stats, 50.0).0, Timer::elapsed(0.0));
        // An endless warmup counts up from 0; a warmup ending at 60 s
        // counts down to it.
        set(&mut stats, -999_999.0, 10.0);
        assert_eq!(at(&stats, 42.0), (Timer::elapsed(42.0), 999_957.0, 0.0));
        set(&mut stats, -60.0, 10.0);
        assert_eq!(at(&stats, 30.0).0, Timer { minutes: 0.0, seconds: 30.0, hide_minutes: true, color: red });
    }
}
