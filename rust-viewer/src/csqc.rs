//! Rexuiz's client QuakeC (`1vs1/qcsrc/client`), ported as far as the
//! connection needs it: the temporary entities numbered 100 to 134
//! (`NET_TE_CSQC_*` in `client-server/net.qh`), which the engine hands to
//! `CSQC_Parse_TempEntity` before reading them itself. Each reader below
//! takes exactly the bytes its QuakeC counterpart reads (the
//! `net_csqc_entity_temp_parsers` table of `client/net.qc`) and returns
//! what it says; drawing and sounding it is the caller's business.
//!
//! The QuakeC reads are the engine's: `net_read_byte` unsigned,
//! `net_read_short` signed, `net_read_coord` a float under DP7,
//! `net_read_int24` a signed short × 256 plus a byte, and
//! `net_read_picture` (`VM_CL_ReadPicture`) a name, a byte count and that
//! many bytes of JPEG. Where QuakeC reads inside a call's arguments
//! (`rm_bigprint`, `print_text_prepare`), gmqcc evaluates them left to
//! right, which fixes the order.

use crate::client::{Protocol, Reader};

/// `NET_TE_CSQC_FIRST` and one past the last.
pub const FIRST: i32 = 100;
pub const LAST_PLUS_ONE: i32 = 135;

/// A race message (`race_read`, the `RACE_NET_*` codes). Times stay as
/// sent, in `TIME_FACTOR` units (`TIME_DECODE` divides by it).
#[derive(Debug, Clone, PartialEq)]
pub enum Race {
    /// 0: checkpoint, time, previous best time, its holder, speed, best
    /// speed.
    HitQualifying { checkpoint: i32, time: i32, best_time: i32, best_name: String, speed: i32, best_speed: i32 },
    /// 1.
    Clear,
    /// 2, and 5 with the lap time first: next checkpoint, best time and
    /// holder.
    NextQualifying { lap_time: Option<f32>, checkpoint: i32, best_time: i32, best_name: String },
    /// 3 (`by_opponent` false) and 4: checkpoint, delta, laps delta
    /// (a byte read as -128 to 127), opponent.
    Hit { by_opponent: bool, checkpoint: i32, delta: i32, laps_delta: i32, enemy: String },
    /// 6 and 7 (`qualifying`): penalty time, reason.
    Penalty { qualifying: bool, time: i32, reason: String },
    /// Any other code reads nothing more.
    Unknown(i32),
}

/// One of Rexuiz's temporary entities, as read.
#[derive(Debug, Clone, PartialEq)]
pub enum TempEvent {
    /// 100 `map_vote_picture_read`: vote slot and picture name.
    MapVotePicture(i32, String),
    Race(Race),
    /// 102 `particles_zcurve_read`: effect, start, then segments of end,
    /// end height change and speed (× 16), the last one flagged.
    ZCurve { effect: i32, start: [f32; 3], segments: Vec<([f32; 3], f32, f32)> },
    /// 103 `particles_nex_beam_read`: from the gun to the hit.
    NexBeam([f32; 3], [f32; 3]),
    /// 104 and 105 (`big`) `effect_lightningarc_read`.
    LightningArc { big: bool, from: [f32; 3], to: [f32; 3] },
    /// 106 `zapper_lightning_read`: team, from, to.
    ZapperLightning(i32, [f32; 3], [f32; 3]),
    /// 107 `nadget_select_read`: double nadgets, then the options of each
    /// table, space separated.
    NadgetSelect { double: bool, primary: String, secondary: String },
    /// 108 `effect_blast_read`.
    Blast([f32; 3]),
    /// 109 `radio_read`: preload the URL only, or play the file (loop,
    /// force, start time when not looping).
    Radio { url: String, play: Option<(String, bool, bool, f32)> },
    /// 110 `weapon_list_read`: show the weapon list.
    WeaponList,
    /// 111 `weapon_select_read`: the available weapon bits and extra bits.
    WeaponSelect(i32, i32),
    /// 112 `team_select_read`, 113 `main_game_over`, 118 `effect_hit_read`.
    TeamSelect,
    GameOver,
    Hit,
    /// 114 `map_list_read`: the maps, from 4 space-separated strings.
    MapList(Vec<String>),
    /// 115 `trip_net_read`: how much to add to the trip effect.
    Trip(i32),
    /// 116 `announce_print`.
    Announce(String),
    /// 117 `hint_net_read`: asked by the user, number, text.
    Hint(bool, i32, String),
    /// 119 `player_model_select_read`: current model and skin, then the
    /// allowed models, space separated.
    ModelSelect(String, i32, String),
    /// 120 `recordlist_read`: offset, chunk, text.
    RecordList(i32, i32, String),
    /// 121 `effect_impact_read`: impact type, silent, origin, force
    /// (compressed short), team.
    Impact { kind: i32, silent: bool, origin: [f32; 3], force: i32, team: i32 },
    /// 122 `casing_read`: kind (1 a shotgun shell), silent, origin,
    /// velocity (compressed short), angles in 256ths of a turn.
    Casing { kind: i32, silent: bool, origin: [f32; 3], velocity: i32, angles: [f32; 3] },
    /// 123 `gib_read`: type byte, amount (/16), origin (in 4 units, + 2),
    /// velocity (compressed short).
    Gib { kind: i32, amount: f32, origin: [f32; 3], velocity: i32 },
    /// 124 `notification_read`: type, attacker (or its text when not a
    /// client), target, death type.
    Notification { kind: i32, attacker: i32, text: Option<String>, target: i32, death_type: f32 },
    /// 125 `teleport_teleportation_read`: teleport number, new yaw-pitch.
    Teleportation(f32, f32, f32),
    /// 126 `rm_hud_flash_read`: colour, time, intensity, alpha; 127 the
    /// same in the team colour.
    HudFlash(Option<[f32; 3]>, f32, f32, f32),
    /// 128 `rm_damage_indicator_read`: type, origin, damage, armour.
    DamageIndicator(i32, [i32; 3], i32, i32),
    /// 129 `rm_damage_received_indicator_read`: damage, armour.
    DamageReceived(i32, i32),
    /// 130 `rm_game_type_vote_picture_read`.
    GameTypeVotePicture(String),
    /// 131 `rm_effect_heal_read`.
    Heal([f32; 3]),
    /// 132 `rm_bigprint_read`: two texts and a time.
    BigPrint(String, String, i32),
    /// 133 `print_read`: where (`PRINT_*`), the text and up to 6
    /// arguments for its `{1}`... places.
    Print(i32, String, Vec<String>),
    /// 134 `weapon_score_read`: weapon, shots, hits.
    WeaponScore(Vec<(i32, i32, i32)>),
}

/// `net_read_int24`.
fn int24(r: &mut Reader) -> i32 {
    r.short() * 256 + r.byte()
}

/// `net_read_picture`: the name; the JPEG bytes are skipped.
fn picture(r: &mut Reader) -> String {
    let name = r.string();
    let size = r.ushort();
    for _ in 0..size {
        r.byte();
    }
    name
}

/// `CSQC_Parse_TempEntity` for a type of 100 to 134 already read.
pub fn read_temp(kind: i32, r: &mut Reader, p: Protocol) -> Option<TempEvent> {
    let v = |r: &mut Reader| r.vector(p);
    Some(match kind {
        100 => {
            let slot = r.byte();
            TempEvent::MapVotePicture(slot, picture(r))
        }
        101 => TempEvent::Race(match r.byte() {
            0 => hit_qualifying(r),
            1 => Race::Clear,
            c @ (2 | 5) => {
                let lap_time = (c == 5).then(|| r.coord(p));
                let checkpoint = r.byte();
                let best_time = int24(r);
                Race::NextQualifying { lap_time, checkpoint, best_time, best_name: r.string() }
            }
            c @ (3 | 4) => {
                let checkpoint = r.byte();
                let delta = int24(r);
                let laps = r.byte();
                let laps_delta = if laps >= 128 { laps - 256 } else { laps };
                Race::Hit { by_opponent: c == 4, checkpoint, delta, laps_delta, enemy: r.string() }
            }
            c @ (6 | 7) => {
                let time = r.short();
                Race::Penalty { qualifying: c == 7, time, reason: r.string() }
            }
            c => Race::Unknown(c),
        }),
        102 => {
            let effect = r.short();
            let start = v(r);
            let mut segments = Vec::new();
            loop {
                let end = v(r);
                let dz = r.coord(p);
                let speed = r.short();
                segments.push((end, dz, 16.0 * (speed & 0x7fff) as f32));
                // The high bit marks the last one; a bad read ends it too.
                if speed & 0x8000 != 0 || r.bad {
                    break;
                }
            }
            TempEvent::ZCurve { effect, start, segments }
        }
        103 => {
            let from = v(r);
            TempEvent::NexBeam(from, v(r))
        }
        104 | 105 => {
            let from = v(r);
            TempEvent::LightningArc { big: kind == 105, from, to: v(r) }
        }
        106 => {
            let team = r.byte();
            let from = v(r);
            TempEvent::ZapperLightning(team, from, v(r))
        }
        107 => {
            // `g_nadgets_double` stays set once a server sent it; here the
            // byte of this message decides.
            let double = r.byte() != 0;
            let primary = r.string();
            let secondary = if double { r.string() } else { String::new() };
            TempEvent::NadgetSelect { double, primary, secondary }
        }
        108 => TempEvent::Blast(v(r)),
        109 => {
            let preload = r.byte() != 0;
            let url = r.string();
            let play = if preload {
                None
            } else {
                let file = r.string();
                let flags = r.byte();
                let looping = flags & 1 != 0;
                let start = if looping { 0.0 } else { r.coord(p) };
                Some((file, looping, flags & 2 != 0, start))
            };
            TempEvent::Radio { url, play }
        }
        110 => TempEvent::WeaponList,
        111 => {
            let available = int24(r);
            TempEvent::WeaponSelect(available, int24(r))
        }
        112 => TempEvent::TeamSelect,
        113 => TempEvent::GameOver,
        114 => {
            // `CMD_LSMAPS_REPLY_STRINGS_COUNT` strings of names.
            let mut maps = Vec::new();
            for _ in 0..4 {
                maps.extend(r.string().split(' ').filter(|m| !m.is_empty()).map(str::to_string));
            }
            TempEvent::MapList(maps)
        }
        115 => TempEvent::Trip(r.byte()),
        116 => TempEvent::Announce(r.string()),
        117 => {
            let user = r.byte() != 0;
            let number = r.byte();
            TempEvent::Hint(user, number, r.string())
        }
        118 => TempEvent::Hit,
        119 => {
            let model = r.string();
            let skin = r.byte();
            TempEvent::ModelSelect(model, skin, r.string())
        }
        120 => {
            let offset = r.byte();
            let chunk = r.byte();
            TempEvent::RecordList(offset, chunk, r.string())
        }
        121 => {
            let t = r.short();
            let origin = v(r);
            let force = r.short();
            TempEvent::Impact { kind: t & 0x7fff, silent: t & 0x8000 != 0, origin, force, team: r.byte() }
        }
        122 => {
            let state = r.byte();
            let origin = v(r);
            let velocity = r.short();
            let angles = [0; 3].map(|_| r.byte() as f32 * 360.0 / 256.0);
            TempEvent::Casing { kind: state & 0x7f, silent: state & 0x80 != 0, origin, velocity, angles }
        }
        123 => {
            let kind = r.byte();
            let amount = r.byte() as f32 / 16.0;
            let origin = [0; 3].map(|_| (r.short() * 4 + 2) as f32);
            TempEvent::Gib { kind, amount, origin, velocity: r.short() }
        }
        124 => {
            let t = r.byte();
            let (attacker, text) = if t & 64 != 0 { (0, Some(r.string())) } else { (r.short(), None) };
            let target = r.short();
            TempEvent::Notification { kind: t & 63, attacker, text, target, death_type: r.coord(p) }
        }
        125 => {
            let teleport = r.coord(p);
            let pitch = r.coord(p);
            TempEvent::Teleportation(teleport, pitch, r.coord(p))
        }
        126 | 127 => {
            let colour = (kind == 126).then(|| v(r));
            let time = r.coord(p);
            let intensity = r.coord(p);
            TempEvent::HudFlash(colour, time, intensity, r.coord(p))
        }
        128 => {
            let t = r.byte();
            let origin = [0; 3].map(|_| r.short());
            let damage = r.short();
            TempEvent::DamageIndicator(t, origin, damage, r.short())
        }
        129 => {
            let damage = r.short();
            TempEvent::DamageReceived(damage, r.short())
        }
        130 => TempEvent::GameTypeVotePicture(picture(r)),
        131 => TempEvent::Heal(v(r)),
        132 => {
            let a = r.string();
            let b = r.string();
            TempEvent::BigPrint(a, b, r.short())
        }
        133 => {
            let t = r.byte();
            let text = r.string();
            // The high four bits: how many arguments, 6 at most read.
            let count = ((t >> 4) as usize).min(6);
            let args = (0..count).map(|_| r.string()).collect();
            TempEvent::Print(t & 15, text, args)
        }
        134 => {
            let mut scores = Vec::new();
            loop {
                let w = r.byte();
                // 0 ends the list; a bad read gives -1 and ends it too.
                if w <= 0 {
                    break;
                }
                let fired = r.short();
                scores.push((w, fired, r.short()));
            }
            TempEvent::WeaponScore(scores)
        }
        _ => return None,
    })
}

/// `RACE_NET_CHECKPOINT_HIT_QUALIFYING`.
fn hit_qualifying(r: &mut Reader) -> Race {
    let checkpoint = r.byte();
    let time = int24(r);
    let best_time = int24(r);
    let best_name = r.string();
    let speed = r.short();
    Race::HitQualifying { checkpoint, time, best_time, best_name, speed, best_speed: r.short() }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::client::Writer;

    fn read(kind: i32, w: &Writer) -> (Option<TempEvent>, bool) {
        let mut r = Reader::new(&w.0);
        let e = read_temp(kind, &mut r, Protocol::Dp7);
        (e, r.done() && !r.bad)
    }

    #[test]
    fn a_print_reads_its_arguments_from_the_high_bits() {
        let mut w = Writer::default();
        w.byte(2 << 4 | 1);
        w.string("{1} fragged {2}");
        w.string("a");
        w.string("b");
        assert_eq!(read(133, &w), (Some(TempEvent::Print(1, "{1} fragged {2}".into(), vec!["a".into(), "b".into()])), true));
    }

    #[test]
    fn readers_take_exactly_their_bytes() {
        // A notification from a client: type, attacker, target, death type.
        let mut w = Writer::default();
        w.byte(1);
        w.short(2);
        w.short(3);
        w.float(10.0);
        assert_eq!(read(124, &w), (Some(TempEvent::Notification { kind: 1, attacker: 2, text: None, target: 3, death_type: 10.0 }), true));
        // A z-curve of two segments, the second flagged last.
        let mut w = Writer::default();
        w.short(7);
        for _ in 0..3 {
            w.float(0.0);
        }
        for last in [false, true] {
            for _ in 0..4 {
                w.float(1.0);
            }
            w.short(if last { 0x8000u32 as i32 | 2 } else { 2 });
        }
        let (e, exact) = read(102, &w);
        let Some(TempEvent::ZCurve { segments, .. }) = e else { panic!() };
        assert!(exact && segments.len() == 2 && segments[0].2 == 32.0);
        // A picture skips its JPEG bytes.
        let mut w = Writer::default();
        w.byte(3);
        w.string("maps/a");
        w.short(4);
        w.0.extend_from_slice(&[1, 2, 3, 4]);
        assert_eq!(read(100, &w), (Some(TempEvent::MapVotePicture(3, "maps/a".into())), true));
        // Weapon scores end at a 0 weapon.
        let mut w = Writer::default();
        for (wep, fired, hits) in [(3, 10, 4), (5, 2, 2)] {
            w.byte(wep);
            w.short(fired);
            w.short(hits);
        }
        w.byte(0);
        assert_eq!(read(134, &w), (Some(TempEvent::WeaponScore(vec![(3, 10, 4), (5, 2, 2)])), true));
        // A big print: two strings then a short, left to right.
        let mut w = Writer::default();
        w.string("a");
        w.string("b");
        w.short(5);
        assert_eq!(read(132, &w), (Some(TempEvent::BigPrint("a".into(), "b".into(), 5)), true));
        // A race penalty.
        let mut w = Writer::default();
        w.byte(7);
        w.short(-3);
        w.string("cut");
        assert_eq!(read(101, &w), (Some(TempEvent::Race(Race::Penalty { qualifying: true, time: -3, reason: "cut".into() })), true));
        assert_eq!(read(99, &Writer::default()).0, None);
    }
}
