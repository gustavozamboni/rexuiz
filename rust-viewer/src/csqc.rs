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
/// sent, in `TIME_FACTOR` units (`TIME_DECODE` divides by it): 100 per
/// second before Rexuiz's game code of 2026-12-18, 125 since (shown with
/// three decimals). The message does not say which, so a time is only
/// decoded knowing the server's version. Code 4 is no longer sent since
/// then (`RACE_NET_UNUSED`), but older servers still send it. From
/// 2026-12-19 (`3e2dba1f`, `017348e9`), codes 3 and 5 carry less
/// ([`Race::Checkpoint`], [`Race::SpectatorStart`]); nothing in the
/// message says so: [`EntityState::short_race`] tells.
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
    /// 3 from 2026-12-19 (`RACE_NET_CHECKPOINT_HIT_RACE`): the
    /// checkpoint reached.
    Checkpoint(i32),
    /// 5 from 2026-12-19 (`RACE_NET_SPECTATOR_INIT_QUALIFYING`): when
    /// the player followed started, as the server's time.
    SpectatorStart(f32),
    /// Any other code reads nothing more.
    Unknown(i32),
}

/// One of Rexuiz's temporary entities, as read.
#[derive(Debug, Clone, PartialEq)]
pub enum TempEvent {
    /// 100 `map_vote_picture_read`: vote slot, picture name and its JPEG
    /// bytes (the server's answer to `cmd mv_getpic SLOT`).
    MapVotePicture(i32, String, Vec<u8>),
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

/// `net_read_picture`: the name and the JPEG bytes.
fn picture(r: &mut Reader) -> (String, Vec<u8>) {
    let name = r.string();
    let size = r.ushort();
    let bytes = (0..size).map(|_| r.byte() as u8).collect();
    (name, bytes)
}

/// `CSQC_Parse_TempEntity` for a type of 100 to 134 already read.
/// `short_race`: [`EntityState::short_race`].
pub fn read_temp(kind: i32, r: &mut Reader, p: Protocol, short_race: bool) -> Option<TempEvent> {
    let v = |r: &mut Reader| r.vector(p);
    Some(match kind {
        100 => {
            let slot = r.byte();
            let (name, jpeg) = picture(r);
            TempEvent::MapVotePicture(slot, name, jpeg)
        }
        101 => TempEvent::Race(match r.byte() {
            0 => hit_qualifying(r),
            1 => Race::Clear,
            3 if short_race => Race::Checkpoint(r.byte()),
            5 if short_race => Race::SpectatorStart(r.coord(p)),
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
        130 => TempEvent::GameTypeVotePicture(picture(r).0),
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

/// The client QuakeC's entity types (`NET_CSQC_*`, from 1), by number.
pub const KINDS: [&str; 54] = [
    "", "ENTCS", "SCORES_INFO", "SCORES", "TEAMSCORES", "POINTPARTICLES", "RAINSNOW", "LASER", "NAGGER",
    "WAYPOINT", "RADARLINK", "PROJECTILE", "INIT", "MAPVOTE", "RANDOMSEED", "MODEL", "MODELEFFECT", "PHYSICS",
    "MENU", "PROGRESSBAR", "PHYSICS_SPIDERBOT", "PHYSICS_AIRCRAFT", "PHYSICS_CAR", "PHYSICS_JETPACK",
    "PHYSICS_HOOK", "GAMESTATUS", "LOCATION_REQUEST", "DLC_LIST", "ZAPPER_SHIELD", "ZAPPER", "DMG_INDICATOR",
    "WARPZONE_TELEPORTED", "WARPZONE", "FUNC_CAMERA", "NOTE", "HOOK", "CTF_STATE", "LMS_SPHERE", "ICE",
    "3RDVIEW", "SHOOTINGRANGE", "PORTO", "PORTAL", "CHESS_INFO", "RACE_RECORDS", "TELEPORT_PREDICTION",
    "TRIGGER_PUSH_PREDICTION", "RM_FLAK_CHARGE_INDICATOR", "RM_GAME_TYPE_VOTE", "RM_BUFFMODEL",
    "RM_EFFECT_HEAL_EMITTER", "UNUSED", "PIN_CODE_REQUEST", "TRIGGER_IMPULSE_PREDICTION",
];

/// `SCORE_FILEDS_MAX`, `SCORE_TEAM_FIELDS_MAX` (`client-server/score.qh`).
const SCORE_FIELDS_MAX: usize = 20;
const SCORE_TEAM_FIELDS_MAX: usize = 2;
/// `MAP_VOTE_COUNT`, `GAME_MENU_ITEMS_COUNT_MAX`.
const MAP_VOTE_COUNT: i32 = 10;
const GAME_MENU_ITEMS_COUNT_MAX: usize = 16;

/// A value an entity reader took, under the QuakeC name it went to.
#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    Int(i32),
    Float(f32),
    Vector([f32; 3]),
    Text(String),
}

/// What one `CSQC_Ent_Update` read: the type and, in order, each value
/// with the name of the field or global the QuakeC stored it in (indexed
/// names such as `scores[3]` for arrays).
#[derive(Debug, Clone, PartialEq)]
pub struct Entity {
    pub kind: i32,
    pub fields: Vec<(String, Value)>,
}

impl Entity {
    /// The last value stored under `name`.
    #[cfg_attr(not(test), allow(dead_code))]
    pub fn get(&self, name: &str) -> Option<&Value> {
        self.fields.iter().rev().find(|(n, _)| n == name).map(|(_, v)| v)
    }

    /// The type's name (`NET_CSQC_` left out).
    pub fn kind_name(&self) -> &'static str {
        KINDS.get(self.kind as usize).copied().unwrap_or("?")
    }
}

/// One entry of `svc_csqcentities` (`CSQC_ReadEntities`).
#[derive(Debug, Clone, PartialEq)]
pub enum EntityMessage {
    /// The entity left (`CSQC_Ent_Remove`).
    Remove(u32),
    /// The entity changed; `new` when the client did not have it.
    Update { number: u32, new: bool, entity: Entity },
}

/// The client QuakeC's state the entity readers need across messages:
/// the player count (`maxclients`, for `ready_read`), the map vote's
/// count, mask and detail flag (`map_vote_*`), and which entities exist
/// with their type.
#[derive(Debug, Clone, Default)]
pub struct EntityState {
    pub max_clients: i32,
    map_vote_count: i32,
    map_vote_mask: i32,
    map_vote_detail: bool,
    /// The entities the client has, with their type (`enttype`).
    known: std::collections::HashMap<u32, i32>,
    /// The server sends the race messages of Rexuiz 2026-12-19 on
    /// (codes 3 and 5 shorter: [`Race`]). No version says so: its INIT
    /// entity's weapon list of 2026-12-24 on ([`WeaponInfo`]) does;
    /// false before that list arrives and for an older one. A server
    /// built from 2026-12-19 to 12-23 is read as the older one.
    pub short_race: bool,
}

impl EntityState {
    /// The state of a client QuakeC just started on a server of
    /// `max_clients` slots.
    pub fn new(max_clients: i32) -> Self {
        Self { max_clients, ..Self::default() }
    }
}

/// A reader that records each value under its name.
struct Rec<'r, 'a> {
    r: &'r mut Reader<'a>,
    p: Protocol,
    out: Vec<(String, Value)>,
}

impl Rec<'_, '_> {
    fn put(&mut self, name: impl Into<String>, v: Value) {
        self.out.push((name.into(), v));
    }
    fn byte(&mut self, name: &str) -> i32 {
        let v = self.r.byte();
        self.put(name, Value::Int(v));
        v
    }
    fn char(&mut self, name: &str) -> i32 {
        let v = self.r.char();
        self.put(name, Value::Int(v));
        v
    }
    fn short(&mut self, name: &str) -> i32 {
        let v = self.r.short();
        self.put(name, Value::Int(v));
        v
    }
    fn int24(&mut self, name: &str) -> i32 {
        let v = int24(self.r);
        self.put(name, Value::Int(v));
        v
    }
    fn coord(&mut self, name: &str) -> f32 {
        let v = self.r.coord(self.p);
        self.put(name, Value::Float(v));
        v
    }
    fn angle(&mut self, name: &str) -> f32 {
        let v = self.r.angle(self.p);
        self.put(name, Value::Float(v));
        v
    }
    fn vector(&mut self, name: &str) -> [f32; 3] {
        let v = self.r.vector(self.p);
        self.put(name, Value::Vector(v));
        v
    }
    fn angles(&mut self, name: &str) -> [f32; 3] {
        let v = [self.r.angle(self.p), self.r.angle(self.p), self.r.angle(self.p)];
        self.put(name, Value::Vector(v));
        v
    }
    fn string(&mut self, name: &str) -> String {
        let v = self.r.string();
        self.put(name, Value::Text(v.clone()));
        v
    }
    /// `n` coordinates under one name, as a vector when 3.
    fn coords(&mut self, name: &str, n: usize) {
        for i in 0..n {
            self.coord(&format!("{name}[{i}]"));
        }
    }
}

/// `CSQC_ReadEntities`: a list of entity numbers, each followed by its
/// update unless the high bit marks a removal, ended by 0 (or a bad read).
/// Returns the entries read, or `None` where one could not be read (an
/// unknown type, as the QuakeC's `error`).
pub fn read_entities(r: &mut Reader, p: Protocol, state: &mut EntityState) -> Option<Vec<EntityMessage>> {
    let mut out = Vec::new();
    loop {
        let n = r.ushort();
        if n == 0 || r.bad {
            return Some(out);
        }
        let number = n & 0x7fff;
        if n & 0x8000 != 0 {
            // A removal of an entity the client does not have is ignored.
            if state.known.remove(&number).is_some() {
                out.push(EntityMessage::Remove(number));
            }
            continue;
        }
        let entity = read_entity(r, p, state)?;
        // A type change resets the entity: it counts as new.
        let new = state.known.insert(number, entity.kind) != Some(entity.kind);
        out.push(EntityMessage::Update { number, new, entity });
    }
}

/// `CSQC_Ent_Update` (`net_csqc_entity_update`): the type byte, then the
/// type's reader.
fn read_entity(r: &mut Reader, p: Protocol, st: &mut EntityState) -> Option<Entity> {
    let kind = r.byte();
    let mut e = Rec { r, p, out: Vec::new() };
    match kind {
        1 => {
            // player_info_read
            let f = e.byte("sendflags");
            if f & 1 != 0 {
                e.byte("sv_entnum");
                e.short("shownames_entnum");
            }
            if f & 64 != 0 {
                if f & 2 != 0 {
                    e.short("origin_x");
                    e.short("origin_y");
                }
                if f & 4 != 0 {
                    e.short("origin_z");
                    e.short("angles_y");
                }
            }
            if f & 8 != 0 {
                e.short("maxs_z");
            }
            if f & 128 != 0 && f & 16 != 0 {
                e.byte("health");
                e.byte("armorvalue");
            }
        }
        2 => {
            // score_info_read
            e.byte("game_type");
            for i in 0..SCORE_FIELDS_MAX {
                e.string(&format!("scores_label[{i}]"));
                e.byte(&format!("scores_flags[{i}]"));
            }
            for i in 0..SCORE_TEAM_FIELDS_MAX {
                e.string(&format!("teamscores_label[{i}]"));
                e.byte(&format!("teamscores_flags[{i}]"));
            }
        }
        3 => {
            // score_player_read: the slot + 1, the width of the flags,
            // then the fields whose bit is set, 24 bits or a char each.
            e.byte("sv_entnum");
            let l = e.byte("flag_width");
            let (n, sf, lf) = match l {
                4 => (SCORE_FIELDS_MAX, e.coord("sendflags") as i64, e.coord("longflags") as i64),
                2 => (16, e.short("sendflags") as i64, e.short("longflags") as i64),
                _ => (8, e.byte("sendflags") as i64, e.byte("longflags") as i64),
            };
            for i in 0..n {
                let bit = 1i64 << i;
                if sf & bit != 0 {
                    if lf & bit != 0 { e.int24(&format!("scores[{i}]")) } else { e.char(&format!("scores[{i}]")) };
                }
            }
        }
        4 => {
            // score_team_read (SCORE_TEAM_FIELDS_MAX <= 8: byte flags)
            e.byte("team");
            let sf = e.byte("sendflags");
            let lf = e.byte("longflags");
            for i in 0..SCORE_TEAM_FIELDS_MAX {
                if sf & (1 << i) != 0 {
                    if lf & (1 << i) != 0 { e.int24(&format!("teamscores[{i}]")) } else { e.char(&format!("teamscores[{i}]")) };
                }
            }
        }
        5 => {
            // particles_point_read
            let f = e.byte("sendflags");
            if f & 2 != 0 {
                e.coord("impulse");
            }
            if f & 4 != 0 {
                e.vector("origin");
            }
            if f & 1 != 0 {
                let model = e.short("modelindex");
                if f & 0x80 != 0 {
                    if model != 0 {
                        e.vector("mins");
                    }
                    e.vector("maxs");
                }
                e.short("cnt");
                if f & 0x20 != 0 {
                    e.short("velocity");
                    e.short("movedir");
                }
                if f & 0x40 != 0 {
                    e.short("waterlevel");
                    e.byte("count");
                }
                if !e.string("noise").is_empty() {
                    e.byte("atten");
                    e.byte("volume");
                }
                if !e.string("bgmscript").is_empty() {
                    for n in ["bgmscriptattack", "bgmscriptdecay", "bgmscriptsustain", "bgmscriptrelease"] {
                        e.byte(n);
                    }
                }
            }
        }
        6 => {
            // particles_rain_or_snow_read
            e.byte("impulse");
            e.vector("origin");
            e.vector("maxs");
            e.short("velocity");
            e.short("count");
            e.byte("glow_color");
        }
        7 => {
            // laser_read
            let f = e.byte("sendflags");
            if f & 1 != 0 {
                e.vector("origin");
            }
            if f & 8 != 0 {
                for n in ["colormod_x", "colormod_y", "colormod_z"] {
                    e.byte(n);
                }
                if f & 0x40 != 0 {
                    e.byte("alpha");
                }
                if f & 0x20 != 0 {
                    e.byte("scale");
                    e.byte("modelscale");
                }
                e.short("cnt");
            }
            if f & 2 != 0 {
                if f & 0x80 != 0 {
                    e.vector("velocity");
                } else {
                    e.angle("angles_x");
                    e.angle("angles_y");
                }
            }
            if f & 4 != 0 {
                e.byte("state");
            }
        }
        8 => {
            // ready_read: a byte per 8 player slots.
            if e.byte("nags") & 1 != 0 {
                let mut i = 1;
                while i <= st.max_clients {
                    e.byte(&format!("ready[{}]", i - 1));
                    i += 8;
                }
            }
        }
        9 => {
            // marker_read
            let f = e.byte("sendflags");
            if f & 0x80 != 0 {
                let t = e.byte("health");
                if t >= 192 {
                    e.byte("build_time_low");
                }
            }
            if f & 64 != 0 {
                e.vector("origin");
            }
            if f & 1 != 0 {
                e.byte("team");
            }
            for (bit, name) in [(2, "netname"), (4, "netname2"), (8, "netname3")] {
                if f & bit != 0 {
                    e.string(name);
                }
            }
            if f & 16 != 0 {
                e.coord("lifetime");
                e.coord("fadetime");
                e.short("maxdistance");
                e.byte("hideflags");
            }
            if f & 32 != 0 {
                e.byte("radar_icon");
                for c in ["radar_color", "text_color1", "text_color2", "text_color3"] {
                    for i in 0..3 {
                        e.byte(&format!("{c}[{i}]"));
                    }
                }
            }
        }
        10 => {
            // radar_link_read
            let f = e.byte("sendflags");
            if f & 1 != 0 {
                e.vector("origin");
            }
            if f & 2 != 0 {
                e.vector("velocity");
            }
            if f & 4 != 0 {
                e.byte("team");
            }
        }
        11 => {
            // projectile_read
            let f = e.byte("sendflags");
            if f & 1 != 0 {
                e.vector("origin");
                if f & 128 != 0 {
                    e.vector("velocity");
                    e.coord("gravity");
                } else if f & 32 != 0 {
                    e.coord("teleport_time");
                    e.vector("teleport_origin");
                }
            }
            if f & 2 != 0 {
                e.byte("cnt");
                if f & 16 != 0 {
                    e.char("team");
                }
            }
            if f & 4 != 0 {
                e.vector("server_angles");
            }
        }
        12 => main_init_read(&mut e, st)?,
        13 => {
            // map_vote_read
            let sf = e.byte("sendflags");
            if sf & 1 != 0 {
                // map_vote_init
                e.string("map_vote_gametype");
                st.map_vote_count = e.byte("map_vote_count").min(MAP_VOTE_COUNT);
                e.byte("map_vote_abstain");
                st.map_vote_detail = e.byte("map_vote_detail") != 0;
                e.coord("map_vote_timeout");
                st.map_vote_mask = if st.map_vote_count <= 8 { e.byte("map_vote_maps_mask") } else { e.short("map_vote_maps_mask") };
                for i in 0..st.map_vote_count {
                    if st.map_vote_mask & (1 << i) != 0 {
                        e.string(&format!("map_vote_maps[{i}]"));
                        e.string(&format!("map_vote_pics[{i}]"));
                        e.string(&format!("map_vote_paks[{i}]"));
                    }
                }
            }
            if sf & 2 != 0 {
                st.map_vote_mask = if st.map_vote_count <= 8 { e.byte("map_vote_maps_mask") } else { e.short("map_vote_maps_mask") };
            }
            if sf & 4 != 0 {
                for i in 0..st.map_vote_count {
                    if st.map_vote_mask & (1 << i) != 0 && st.map_vote_detail {
                        e.byte(&format!("map_vote_votes[{i}]"));
                    }
                }
                e.byte("map_vote_ownvote");
            }
        }
        14 => {
            e.short("prandom_seed");
        }
        15 => {
            // model_read
            let f = e.byte("sendflags");
            if f & 1 != 0 && f & 0x40 != 0 {
                e.short("colormap");
            }
            if f & 2 != 0 {
                e.vector("origin");
            }
            if f & 4 != 0 && f & 0x10 != 0 {
                e.angles("angles");
            }
            if f & 8 != 0 {
                e.short("modelindex");
                e.byte("solid");
                e.coord("alpha");
                e.coord("scale");
                if f & 0x20 != 0 {
                    e.vector("mins");
                    e.vector("maxs");
                }
                if !e.string("bgmscript").is_empty() {
                    for n in ["bgmscriptattack", "bgmscriptdecay", "bgmscriptsustain", "bgmscriptrelease"] {
                        e.byte(n);
                    }
                    e.vector("movedir");
                    e.byte("lip");
                }
            }
        }
        16 => {
            // effect_model_read
            let f = e.byte("sendflags");
            e.short("modelindex");
            e.byte("skin");
            e.byte("frame");
            e.vector("origin");
            if f & 1 != 0 {
                e.vector("velocity");
            }
            if f & 2 != 0 {
                e.angles("angles");
            }
            if f & 4 != 0 {
                e.angles("avelocity");
            }
            e.short("scale1");
            e.short("scale2");
            e.byte("lifetime");
            e.byte("fadetime");
            e.byte("alpha");
        }
        17 => physics_read(&mut e),
        18 => {
            // menu_read
            let f = e.byte("sendflags");
            if f & 8 != 0 {
                e.string("netname");
            }
            if f & 4 != 0 {
                e.coord("timeout");
            }
            if f & 2 != 0 {
                e.string("message");
            }
            if f & 1 != 0 {
                let n = e.byte("cnt");
                for i in 0..n.max(0) {
                    e.string(&format!("items[{i}]"));
                }
            }
        }
        19 => {
            // progressbar_read
            let f = e.byte("sendflags");
            e.byte("progress");
            if f & 2 != 0 {
                e.string("netname");
            }
        }
        20..=22 => {
            // physics_spiderbot_read, _aircraft_read, _car_read
            let f = e.short("sendflags");
            if f & 1 != 0 {
                e.coord("vehicle_adjust_view_up");
                e.coord("vehicle_adjust_view_back");
                e.coord("vehicle_adjust_view_start_offs");
                e.vector("mins");
                e.vector("maxs");
                // The spiderbot sends 7 settings, the aircraft and car 5.
                e.coords("settings", if kind == 20 { 7 } else { 5 });
                e.short("physics_player_ent");
                if kind == 22 {
                    e.byte("g_vehicle_car_align");
                }
            }
            if f & 2 != 0 {
                e.vector("start_angles");
                e.vector("start_origin");
                e.vector("start_velocity");
            }
        }
        23 => {
            // jetpack_read
            e.coords("jetpack", 5);
            e.byte("g_jetpack_hook_button");
        }
        24 => {
            // hook_physics_read
            e.coords("grapplehook", 8);
        }
        25 => {
            // game_status_read
            let f = e.byte("sendflags");
            if f & 1 != 0 {
                e.string("message");
                for i in 1..=3 {
                    e.string(&format!("arg{i}"));
                }
            }
            if f & 2 != 0 {
                e.byte("alpha");
            }
        }
        26 => {
            if e.byte("sendflags") & 1 != 0 {
                e.string("netname");
            }
        }
        27 => {
            // dlc_read
            let f = e.byte("sendflags");
            if f & 1 != 0 {
                e.string("dlc_repos");
            }
            if f & 2 != 0 {
                e.string("dlc_list");
                e.string("dlc_extra_pk3_list");
            }
            if f & 8 != 0 {
                e.string("dlc_sounds");
            }
        }
        28 | 29 => {
            // zapper_read
            let sf = e.byte("sendflags");
            if sf & 1 != 0 {
                if sf & 16 != 0 {
                    e.byte("team");
                } else {
                    e.byte("sv_entnum");
                }
            }
            if sf & 2 != 0 {
                e.vector("enemy.origin");
            }
            if sf & 4 != 0 {
                e.vector("origin");
            }
            if sf & 32 != 0 {
                e.vector("zapper_shotorg");
            }
        }
        30 => {
            // damage_indicator_read
            e.byte("cnt");
            for n in ["origin_x", "origin_y", "origin_z"] {
                e.short(n);
            }
        }
        31 => {
            // warpzone_teleported_read
            e.vector("origin");
            e.coord("angles_x");
            e.coord("angles_y");
            e.coord("entnum");
        }
        32 => {
            // warpzone_read
            e.vector("origin");
            e.short("modelindex");
            e.vector("mins");
            e.vector("maxs");
            e.byte("scale");
            e.vector("enemy.oldorigin");
            e.vector("enemy.avelocity");
            e.vector("oldorigin");
            e.vector("avelocity");
            e.coord("sv_entnum");
        }
        33 => {
            // func_camera_read
            e.vector("origin");
            e.short("modelindex");
            e.vector("mins");
            e.vector("maxs");
            e.byte("scale");
            e.vector("oldorigin");
            e.vector("avelocity");
            e.byte("cnt");
            e.byte("solid");
        }
        34 => {
            // note_read: print_text_prepare of four strings.
            for n in ["message", "arg1", "arg2", "arg3"] {
                e.string(n);
            }
        }
        35 => {
            // hook_read
            let f = e.byte("sendflags");
            if f & 1 != 0 {
                e.byte("sv_entnum");
            }
            if f & 2 != 0 {
                for n in ["hook_shootorg_x", "hook_shootorg_y", "hook_shootorg_z"] {
                    e.char(n);
                }
            }
            if f & 4 != 0 {
                e.vector("origin");
            }
            if f & 8 != 0 {
                e.vector("enemy.origin");
            }
            if f & 16 != 0 {
                e.coord("hook_pull_length");
            }
        }
        36 => {
            for n in ["ctf_state_shielded", "ctf_state_red", "ctf_state_blue"] {
                e.byte(n);
            }
        }
        37 => {
            // lms_sphere_read
            let f = e.byte("sendflags");
            if f & 1 != 0 {
                e.short("modelindex");
                e.coord("cnt");
            }
            if f & 2 != 0 {
                e.coord("scale");
            }
            if f & 4 != 0 {
                for n in ["colormod_x", "colormod_y", "colormod_z"] {
                    e.byte(n);
                }
            }
            if f & 8 != 0 {
                e.byte("alpha");
            }
            if f & 16 != 0 {
                e.vector("origin");
            }
            if f & 32 != 0 {
                e.vector("angles");
            }
        }
        38 => {
            // ice_read
            let f = e.byte("sendflags");
            if f & 1 != 0 {
                e.short("modelindex");
                for n in ["colormod_x", "colormod_y", "colormod_z"] {
                    e.byte(n);
                }
                e.coord("scale");
                e.vector("iorigin1");
                e.byte("skin");
            }
            if f & 2 != 0 {
                e.byte("alpha");
            }
        }
        39 => {
            // thirdview_read
            e.short("back");
            e.short("up");
            e.coord("time");
        }
        40 => {
            e.coord("shootingrange_round_start");
            e.short("shootingrange_round_time");
        }
        41 => {}
        42 => {
            // portal_read
            e.short("modelindex");
            e.short("skin");
            e.coord("effects");
            e.vector("origin");
            e.vector("angles");
            if e.byte("has_camera") != 0 {
                e.vector("oldorigin");
                e.vector("view_ofs");
            }
        }
        43 => {
            // chess_info_read
            let f = e.byte("sendflags");
            if f & 1 != 0 {
                e.coord("chess_timer_white");
            }
            if f & 2 != 0 {
                e.coord("chess_timer_black");
            }
            if f & 8 != 0 {
                let mut i = 0;
                while e.byte(&format!("piece[{i}].skin")) > 0 {
                    for n in ["x", "y", "team"] {
                        e.byte(&format!("piece[{i}].{n}"));
                    }
                    i += 1;
                }
            }
        }
        44 => {
            // race_records_read
            for i in 0..10 {
                e.coord(&format!("race_records_time[{i}]"));
                e.short(&format!("race_records_speed[{i}]"));
                e.string(&format!("race_records_name[{i}]"));
            }
        }
        45 => {
            // teleport_prediction_read
            e.coord("sv_entnum");
            e.coord("modelindex");
            e.vector("origin");
            e.vector("mins");
            e.vector("maxs");
            e.coord("cnt");
            e.vector("movedir");
            e.coord("iorigin1_x");
            e.coord("iorigin1_y");
            e.coord("g_teleport_keep_velocity");
            e.coord("g_teleport_keep_velocity_crouch");
            e.coord("g_teleport_time");
        }
        46 => {
            // trigger_push_prediction_read
            e.coord("modelindex");
            e.vector("origin");
            e.vector("mins");
            e.vector("maxs");
            e.vector("movedir");
            e.coord("cnt");
            if e.byte("state") != 0 {
                e.vector("iorigin1");
            }
            e.coord("trigger_push_use_trigger_origin");
        }
        47 => {
            // rm_flak_charge_indicator_read
            let sf = e.byte("sendflags");
            if sf & 1 != 0 {
                e.coord("spread");
                e.coord("spread_mod");
                e.coord("charge_speed");
            }
            if sf & 2 != 0 {
                e.coord("charge");
                e.vector("shotorg");
            }
        }
        48 => {
            // rm_game_type_vote_read
            let sf = e.byte("sendflags");
            if sf & 1 != 0 {
                e.coord("timeout");
                e.string("map");
                e.string("map_pic");
                e.string("pakfile");
                for i in 0..10 {
                    e.byte(&format!("types[{i}]"));
                }
            }
            if sf & 2 != 0 {
                for i in 0..10 {
                    e.byte(&format!("votes[{i}]"));
                }
            }
        }
        49 => {
            // rm_buffs_model_read
            let sf = e.byte("sendflags");
            if sf & 1 != 0 {
                e.byte("sv_entnum");
            }
            if sf & 2 != 0 {
                e.byte("buff_active");
            }
            if sf & 4 != 0 {
                e.coord("buff");
            }
            if sf & 8 != 0 {
                e.vector("origin");
            }
            if sf & 16 != 0 {
                e.byte("team");
            }
        }
        50 => {
            for n in ["origin_x", "origin_y", "origin_z"] {
                e.int24(n);
            }
        }
        52 => {
            e.coord("cnt");
        }
        53 => {
            // trigger_impulse_prediction_read
            e.coord("modelindex");
            e.vector("origin");
            e.vector("mins");
            e.vector("maxs");
            match e.byte("cnt") {
                1 => {
                    e.vector("iorigin1");
                }
                2 => {}
                _ => {
                    e.coord("radius");
                    e.coord("falloff");
                }
            }
            e.coord("strength");
        }
        // 0, NET_CSQC_UNUSED and past the end: "unknown entity type".
        _ => return None,
    }
    Some(Entity { kind, fields: e.out })
}

/// The weapon list formats of `weapon_info_send`, newest first.
#[derive(Debug, Clone, Copy, PartialEq)]
enum WeaponInfo {
    /// Rexuiz 2026-12-26 on: the four low-ammo levels and the warning
    /// mode, then each weapon's ammunition type as an int24.
    Warning,
    /// Rexuiz 2026-12-24 (`a668b73f`, "low ammo"): the four levels
    /// without the warning mode, types as int24.
    Levels,
    /// Before: no levels, types as coordinates.
    Old,
}

impl WeaponInfo {
    /// The level bytes before the list.
    fn levels(self) -> usize {
        match self {
            Self::Warning => 5,
            Self::Levels => 4,
            Self::Old => 0,
        }
    }
}

/// Whether the weapon list at `r` reads as `format`: at least one
/// weapon, each named like a weapon (`shotgun`: lowercase letters,
/// digits, `_` or `-`) with an ammunition type that is none or ammo
/// flags only (`weapon_register`'s `ammotype`: `IT_FUEL`, `IT_SHELLS`,
/// `IT_NAILS`, `IT_ROCKETS`, `IT_CELLS`), ended by a 0, nothing read past
/// the end of the message. The type tells the formats apart: a list read
/// one byte off takes a name's letter into it.
fn weapon_info_fits(mut r: Reader, p: Protocol, format: WeaponInfo) -> bool {
    const AMMO: i32 = 128 | 256 | 512 | 1024 | 2048;
    for _ in 0..format.levels() {
        r.byte();
    }
    for count in 0..=255 {
        let id = r.byte();
        if r.bad || id < 0 {
            return false;
        }
        if id == 0 {
            return count > 0;
        }
        r.byte();
        let items = match format {
            WeaponInfo::Old => r.coord(p) as i32,
            _ => int24(&mut r),
        };
        let name = r.string();
        r.short();
        let named = !name.is_empty() && name.len() <= 32 && name.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_' || b == b'-');
        if r.bad || !named || items & !AMMO != 0 {
            return false;
        }
    }
    false
}

/// `main_init_read` (`NET_CSQC_INIT`), with `weapon_info_read`,
/// `vote_commands_read`, `game_menu_read` and `projectile_info_read`.
fn main_init_read(e: &mut Rec, st: &mut EntityState) -> Option<()> {
    let sf = e.short("sendflags");
    if sf & 1 != 0 {
        // Rexuiz 2026-12 (`weapon_info_send`) puts the low-ammo levels
        // (and from the 26th the warning mode) first and sends the
        // ammunition types as int24; before, as coordinates. No version
        // tells them apart: the newest format that reads as a list of
        // weapons is taken ([`weapon_info_fits`]).
        let format = [WeaponInfo::Warning, WeaponInfo::Levels, WeaponInfo::Old]
            .into_iter()
            .find(|&f| weapon_info_fits(e.r.clone(), e.p, f))
            .unwrap_or(WeaponInfo::Old);
        let new = format != WeaponInfo::Old;
        st.short_race = new;
        let names = ["weapon_ammo_shells_low", "weapon_ammo_rockets_low", "weapon_ammo_cells_low", "weapon_ammo_bullets_low", "weapon_ammo_warning"];
        for n in &names[..format.levels()] {
            e.byte(n);
        }
        let mut i = 0;
        while e.byte(&format!("weapon[{i}].id")) > 0 {
            e.byte(&format!("weapon[{i}].impulse"));
            if new {
                e.int24(&format!("weapon[{i}].items"));
            } else {
                e.coord(&format!("weapon[{i}].items"));
            }
            e.string(&format!("weapon[{i}].netname"));
            e.short(&format!("weapon[{i}].health"));
            i += 1;
        }
    }
    if sf & 2 != 0 {
        e.byte("flags");
        e.vector("world_min");
        e.vector("world_max");
        e.string("sv_ip2country_subpath");
        e.short("player_localnum");
    }
    if sf & 4 != 0 {
        e.string("fog_settings");
    }
    if sf & 8 != 0 {
        e.string("vote_commands");
    }
    if sf & 16 != 0 {
        for i in 0..GAME_MENU_ITEMS_COUNT_MAX {
            if e.string(&format!("game_menu_items[{i}]")).is_empty() {
                break;
            }
            e.string(&format!("game_menu_commands[{i}]"));
        }
    }
    if sf & 32 != 0 {
        e.byte("team_teams");
        e.byte("_teams_available");
    }
    if sf & 64 != 0 {
        let highest = e.byte("projectile_highest");
        for i in 0..highest.max(0) {
            match e.byte(&format!("projectile_info_type[{i}]")) {
                0 | 2 | 3 => {}
                1 | 4 | 5 => {
                    e.coord(&format!("projectile_info_sizes[{i}]"));
                }
                // "Invalid ProjInfo type".
                _ => return None,
            }
        }
    }
    if sf & 128 != 0 {
        e.string("map_description");
        e.string("server_motd");
    }
    if sf & 256 != 0 {
        e.coord("sbar_armor_block_percentage");
        e.coord("sbar_health_nice");
    }
    if sf & 512 != 0 && e.byte("rm_active") != 0 {
        for n in ["main_hostname", "main_motd", "main_profile", "main_rexuiz_info"] {
            e.string(n);
        }
        e.coord("g_buffs_enabled");
    }
    Some(())
}

/// `physics_read` (`NET_CSQC_PHYSICS`): the movement settings and the
/// player's movement state for prediction.
fn physics_read(e: &mut Rec) {
    let f = e.short("sendflags");
    let f2 = if f & 16384 != 0 { e.byte("sendflags2") } else { 0 };
    if f & 1 != 0 {
        for n in [
            "sv_stepheight", "g_stepairslowdown", "sv_gravity", "sv_maxairspeed", "sv_maxspeed", "sv_friction",
            "sv_accelerate", "sv_airaccelerate", "sv_airaccel_sideways_friction", "sv_airaccel_qw", "sv_stopspeed",
            "sv_airstopaccelerate", "sv_airstrafeaccelerate", "sv_maxairstrafespeed", "sv_aircontrol",
            "sv_warsowbunny_turnaccel", "sv_warsowbunny_airforwardaccel", "sv_warsowbunny_accel",
            "sv_warsowbunny_topspeed", "sv_warsowbunny_backtosideratio", "sv_jumpvelocity", "sv_waterjumpvelocity",
            "g_skimming_time", "g_waterfriction", "g_wateraccelerate", "g_maxwaterspeed",
        ] {
            e.coord(n);
        }
        // The switches travel as a float: its integer bits.
        let switches = e.coord("switches") as i64;
        let switches2 = e.byte("switches2");
        let (walljump, dodging, dodging_frozen) = (switches & 32 != 0, switches & 64 != 0, switches & 128 != 0);
        let (sideview, topview, doublejump) = (switches & 2097152 != 0, switches & 4194304 != 0, switches & 8388608 != 0);
        if walljump {
            for n in [
                "g_walljump_delay", "g_walljump_delay_other_plane", "g_walljump_force", "g_walljump_velocity_xy_factor",
                "g_walljump_velocity_z_factor", "g_walljump_velocity_reflection", "g_walljump_other_plane_cos",
            ] {
                e.coord(n);
            }
        }
        if dodging || dodging_frozen {
            for n in ["g_dodging_horiz_speed", "g_dodging_up_speed", "g_dodging_delay", "g_dodging_frozen_delay", "g_dodging_frozen_factor"] {
                e.coord(n);
            }
        }
        if sideview {
            e.short("g_sideview_up");
        }
        if topview {
            e.short("g_topview_angles_x");
            e.short("g_topview_angles_y");
        }
        if switches2 & 4 != 0 {
            e.coord("g_climb_height");
            e.coord("g_climb_speed");
        }
        if doublejump {
            e.coord("g_doublejump_speed");
        }
    }
    if f & 2 != 0 {
        for n in ["crouch_mins", "crouch_maxs", "stand_mins", "stand_maxs", "crouch_view_ofs", "stand_view_ofs"] {
            e.vector(n);
        }
    }
    if f & 4 != 0 {
        e.vector("physics_start_origin");
        e.vector("pmove_velocity");
        e.coord("physics_start_flags");
        if f & 32 != 0 && f & 64 != 0 {
            e.coord("physics_ladder_speed");
            e.coord("physics_ladder_watertype");
            e.coord("physics_ladder_top");
        }
        if f & 128 != 0 {
            e.vector("physics_start_ladder_normal");
        }
        if f & 512 != 0 {
            e.coord("physics_maxspeedmod");
            e.coord("physics_jump_velocity_factor");
        }
        if f & 1024 != 0 {
            e.byte("physics_movetype");
        }
        if f & 2048 != 0 {
            e.coord("physics_gravity_factor");
        }
        if f & 4096 != 0 {
            e.coord("physics_start_teleport_time");
        }
        if f & 8192 != 0 {
            e.coord("physics_lastwj");
        }
        if f2 & 4 != 0 {
            let d = e.byte("dodging_flags");
            for (bit, n) in [(1, "last_dodging"), (2, "last_FORWARD_KEY_time"), (4, "last_BACKWARD_KEY_time"), (8, "last_LEFT_KEY_time"), (16, "last_RIGHT_KEY_time")] {
                if d & bit != 0 {
                    e.coord(n);
                }
            }
        }
        if f2 & 8 != 0 {
            e.coord("physics_start_frametime_accumulator");
        }
        if f2 & 16 != 0 {
            e.coord("physics_start_nofriction_time");
        }
        if f & 32768 != 0 {
            e.coord("ground_ent");
            e.vector("physics_ground_origin");
            e.byte("ground_teleport_bit");
            e.vector("physics_ground_angles");
        }
        if f2 & 1 != 0 {
            e.coord("physics_skimming_start");
        }
        if f2 & 2 != 0 {
            e.coord("physics_cpmdoublejump_time_start");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::client::Writer;

    /// The INIT entity's weapon list, sendflags 1, in the 2026-12 format
    /// (`new`) or the older one.
    fn weapon_info(format: WeaponInfo) -> Vec<u8> {
        let p = Protocol::Dp7;
        let mut w = Writer::default();
        w.short(1);
        for level in &[5, 8, 10, 10, 2][..format.levels()] {
            w.byte(*level);
        }
        for (id, name, items) in [(1, "laser", 0), (2, "shotgun", 256), (3, "uzi", 512)] {
            w.byte(id);
            w.byte(id);
            if format == WeaponInfo::Old {
                w.coord(items as f32, p);
            } else {
                w.short(items >> 8);
                w.byte(items & 255);
            }
            w.string(name);
            w.short(1);
        }
        w.byte(0);
        w.0
    }

    #[test]
    fn every_weapon_list_format_is_read() {
        let formats = [WeaponInfo::Warning, WeaponInfo::Levels, WeaponInfo::Old];
        for format in formats {
            let data = weapon_info(format);
            for other in formats {
                assert_eq!(weapon_info_fits(Reader::new(&data[2..]), Protocol::Dp7, other), other == format, "{format:?} read as {other:?}");
            }
            let mut r = Reader::new(&data);
            let mut e = Rec { r: &mut r, p: Protocol::Dp7, out: Vec::new() };
            let mut st = EntityState::default();
            main_init_read(&mut e, &mut st).unwrap();
            assert_eq!(st.short_race, format != WeaponInfo::Old);
            let entity = Entity { kind: 0, fields: e.out };
            assert!(r.done() && !r.bad);
            assert_eq!(entity.get("weapon[0].netname"), Some(&Value::Text("laser".into())));
            assert_eq!(entity.get("weapon[2].netname"), Some(&Value::Text("uzi".into())));
            assert_eq!(entity.get("weapon_ammo_warning").is_some(), format == WeaponInfo::Warning);
            assert_eq!(entity.get("weapon_ammo_bullets_low").is_some(), format != WeaponInfo::Old);
            if format != WeaponInfo::Old {
                assert_eq!(entity.get("weapon[2].items"), Some(&Value::Int(512)));
                assert_eq!(entity.get("weapon_ammo_rockets_low"), Some(&Value::Int(8)));
            }
        }
        // The start of a real 2026-12-24 server's list (no warning byte):
        // read five bytes off, the laser's type would take its `l`.
        let real = [0, 0, 0, 0, 1, 1, 0, 0, 0, b'l', b'a', b's', b'e', b'r', 0, 0, 0, 2, 2, 1, 0, 0, b's', b'h', b'o', b't', b'g', b'u', b'n', 0, 1, 0, 0];
        assert!(!weapon_info_fits(Reader::new(&real), Protocol::Dp7, WeaponInfo::Warning));
        assert!(weapon_info_fits(Reader::new(&real), Protocol::Dp7, WeaponInfo::Levels));
    }

    fn read(kind: i32, w: &Writer) -> (Option<TempEvent>, bool) {
        read_from(kind, w, false)
    }

    /// [`read`] from a server with the race messages of 2026-12-19 on
    /// or not (`short_race`).
    fn read_from(kind: i32, w: &Writer, short_race: bool) -> (Option<TempEvent>, bool) {
        let mut r = Reader::new(&w.0);
        let e = read_temp(kind, &mut r, Protocol::Dp7, short_race);
        (e, r.done() && !r.bad)
    }

    #[test]
    fn entity_numbers_follow_the_type_list() {
        assert_eq!(KINDS[1], "ENTCS");
        assert_eq!(KINDS[11], "PROJECTILE");
        assert_eq!(KINDS[17], "PHYSICS");
        assert_eq!(KINDS[49], "RM_BUFFMODEL");
        assert_eq!(KINDS[53], "TRIGGER_IMPULSE_PREDICTION");
    }

    #[test]
    fn entities_update_and_go_and_a_list_ends_at_zero() {
        let mut st = EntityState { max_clients: 16, ..Default::default() };
        let mut w = Writer::default();
        // Entity 5: a projectile with its origin and kind.
        w.short(5);
        w.byte(11);
        w.byte(1 | 2);
        for c in [1.0, 2.0, 3.0] {
            w.float(c);
        }
        w.byte(3);
        // Entity 6: ready flags for 16 slots, 2 bytes.
        w.short(6);
        w.byte(8);
        w.byte(1);
        w.byte(0xff);
        w.byte(0x01);
        // Entity 5 leaves.
        w.short(0x8000u32 as i32 | 5);
        w.short(0);
        let mut r = Reader::new(&w.0);
        let list = read_entities(&mut r, Protocol::Dp7, &mut st).unwrap();
        assert!(r.done() && !r.bad);
        let EntityMessage::Update { number: 5, new: true, entity } = &list[0] else { panic!("{list:?}") };
        assert_eq!((entity.kind_name(), entity.get("origin"), entity.get("cnt")), ("PROJECTILE", Some(&Value::Vector([1.0, 2.0, 3.0])), Some(&Value::Int(3))));
        let EntityMessage::Update { entity: ready, .. } = &list[1] else { panic!() };
        assert_eq!(ready.get("ready[8]"), Some(&Value::Int(1)));
        assert_eq!(list[2], EntityMessage::Remove(5));
        // An unknown type cannot be read past.
        let mut r = Reader::new(&[7, 0, 51]);
        assert_eq!(read_entities(&mut r, Protocol::Dp7, &mut st), None);
    }

    #[test]
    fn a_map_vote_remembers_its_maps_for_later_updates() {
        let mut st = EntityState::default();
        let mut w = Writer::default();
        w.short(9);
        w.byte(13);
        w.byte(1);
        w.string("dm");
        w.byte(3);
        w.byte(0);
        w.byte(1);
        w.float(30.0);
        w.byte(0b101);
        for m in ["a", "b"] {
            w.string(m);
            w.string("");
            w.string("");
        }
        // Then votes alone: one per listed map, then our own.
        w.short(9);
        w.byte(13);
        w.byte(4);
        w.byte(2);
        w.byte(1);
        w.byte(0);
        w.short(0);
        let mut r = Reader::new(&w.0);
        let list = read_entities(&mut r, Protocol::Dp7, &mut st).unwrap();
        assert!(r.done() && !r.bad && list.len() == 2);
        let EntityMessage::Update { new: false, entity, .. } = &list[1] else { panic!() };
        assert_eq!((entity.get("map_vote_votes[0]"), entity.get("map_vote_votes[2]")), (Some(&Value::Int(2)), Some(&Value::Int(1))));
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
        // A picture keeps its JPEG bytes.
        let mut w = Writer::default();
        w.byte(3);
        w.string("maps/a");
        w.short(4);
        w.0.extend_from_slice(&[1, 2, 3, 4]);
        assert_eq!(read(100, &w), (Some(TempEvent::MapVotePicture(3, "maps/a".into(), vec![1, 2, 3, 4])), true));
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
        // A checkpoint reached, from a server of 2026-12-19 on: the
        // checkpoint alone; the older layout would read past the end.
        let mut w = Writer::default();
        w.byte(3);
        w.byte(2);
        assert_eq!(read_from(101, &w, true), (Some(TempEvent::Race(Race::Checkpoint(2))), true));
        assert!(!read_from(101, &w, false).1);
        // A spectator's start time, then the older checkpoint layout.
        let mut w = Writer::default();
        w.byte(5);
        w.float(12.5);
        assert_eq!(read_from(101, &w, true), (Some(TempEvent::Race(Race::SpectatorStart(12.5))), true));
        let mut w = Writer::default();
        w.byte(3);
        w.byte(2);
        // An int24: a short of the high bits, then the low byte.
        w.short(0);
        w.byte(10);
        w.byte(255);
        w.string("bot");
        assert_eq!(read_from(101, &w, false), (Some(TempEvent::Race(Race::Hit { by_opponent: false, checkpoint: 2, delta: 10, laps_delta: -1, enemy: "bot".into() })), true));
        assert_eq!(read(99, &Writer::default()).0, None);
    }
}
