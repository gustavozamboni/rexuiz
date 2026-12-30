//! A map's start (`server/world.qc`): the sounds and models every map
//! loads (`world_precache`, switched by `sv_rust_world_precache`) and
//! the world's set-up (`world_init`, switched by `sv_rust_world_init`).

use super::{arg, ent};
use crate::vm::{Rule, RuleEnv, RuleRun, Vm};

/// The calls: `precache_sound`, `precache_model`,
/// `sound_random_precache(name, 4)`.
#[derive(Clone, Copy)]
enum Load {
    Sound,
    Model,
    Random,
}
use Load::*;

const STRINGS: &[&str] = &[
    "misc/armorimpact.wav",
    "misc/bodyimpact1.wav",
    "misc/bodyimpact2.wav",
    "misc/gib.wav",
    "misc/gib_splat0",
    "misc/hit.wav",
    "misc/menu2.wav",
    "misc/hitground",
    "misc/metalhitground",
    "misc/outwater.wav",
    "misc/null.wav",
    "misc/spawn.wav",
    "misc/talk.wav",
    "misc/teleport.wav",
    "misc/poweroff.wav",
    "player/lava.wav",
    "player/slime.wav",
    "misc/jetpack_fly.wav",
    "announcer/male/electrobitch.wav",
    "announcer/male/airshot.wav",
    "announcer/male/03kills.wav",
    "announcer/male/05kills.wav",
    "announcer/male/10kills.wav",
    "announcer/male/15kills.wav",
    "announcer/male/20kills.wav",
    "announcer/male/25kills.wav",
    "announcer/male/30kills.wav",
    "announcer/male/botlike.wav",
    "announcer/male/yoda.wav",
    "announcer/male/amazing.wav",
    "announcer/male/awesome.wav",
    "announcer/male/headshot.wav",
    "announcer/male/impressive.wav",
    "announcer/robotic/prepareforbattle.wav",
    "announcer/robotic/begin.wav",
    "announcer/robotic/timeoutcalled.wav",
    "announcer/robotic/1fragleft.wav",
    "announcer/robotic/2fragsleft.wav",
    "announcer/robotic/3fragsleft.wav",
    "announcer/robotic/terminated.wav",
    "announcer/robotic/5minutesremain.wav",
    "announcer/robotic/1minuteremains.wav",
    "models/sprites/0.spr32",
    "models/sprites/1.spr32",
    "models/sprites/2.spr32",
    "models/sprites/3.spr32",
    "models/sprites/4.spr32",
    "models/sprites/5.spr32",
    "models/sprites/6.spr32",
    "models/sprites/7.spr32",
    "models/sprites/8.spr32",
    "models/sprites/9.spr32",
    "models/sprites/10.spr32",
    "announcer/robotic/1.wav",
    "announcer/robotic/2.wav",
    "announcer/robotic/3.wav",
    "announcer/robotic/4.wav",
    "announcer/robotic/5.wav",
    "announcer/robotic/6.wav",
    "announcer/robotic/7.wav",
    "announcer/robotic/8.wav",
    "announcer/robotic/9.wav",
    "announcer/robotic/10.wav",
    "weapons/weapon_switch.wav",
    "weapons/weaponpickup.wav",
    "weapons/unavailable.wav",
];

/// Each call in the QuakeC's order: its kind, its name in [`STRINGS`].
const LOADS: &[(Load, usize)] = &[
    (Sound, 0),
    (Sound, 1),
    (Sound, 2),
    (Sound, 3),
    (Random, 4),
    (Sound, 5),
    (Sound, 6),
    (Random, 7),
    (Random, 8),
    (Sound, 9),
    (Sound, 10),
    (Sound, 11),
    (Sound, 12),
    (Sound, 13),
    (Sound, 14),
    (Sound, 15),
    (Sound, 16),
    (Sound, 17),
    (Sound, 18),
    (Sound, 19),
    (Sound, 20),
    (Sound, 21),
    (Sound, 22),
    (Sound, 23),
    (Sound, 24),
    (Sound, 25),
    (Sound, 26),
    (Sound, 27),
    (Sound, 28),
    (Sound, 29),
    (Sound, 30),
    (Sound, 31),
    (Sound, 32),
    (Sound, 33),
    (Sound, 34),
    (Sound, 35),
    (Sound, 36),
    (Sound, 37),
    (Sound, 38),
    (Sound, 39),
    (Sound, 40),
    (Sound, 41),
    (Model, 42),
    (Model, 43),
    (Model, 44),
    (Model, 45),
    (Model, 46),
    (Model, 47),
    (Model, 48),
    (Model, 49),
    (Model, 50),
    (Model, 51),
    (Model, 52),
    (Sound, 53),
    (Sound, 54),
    (Sound, 55),
    (Sound, 56),
    (Sound, 57),
    (Sound, 58),
    (Sound, 59),
    (Sound, 60),
    (Sound, 61),
    (Sound, 62),
    (Sound, 63),
    (Sound, 64),
    (Sound, 65),
];

/// `world_precache()`, at each map load: the gore, misc, announcer and
/// weapon sounds and the count-down sprites, in the QuakeC's order
/// (the random sounds as `sound_random_precache(name, 4)`).
pub(super) const WORLD_PRECACHE: Rule = Rule {
    function: "world_precache",
    cvar: "sv_rust_world_precache",
    code: 0x07125cec365ec87a,
    parms: &[],
    returns: 0,
    fields: &[],
    globals: &[],
    calls: &["precache_sound", "precache_model", "sound_random_precache"],
    strings: STRINGS,
    run: RuleRun::Acts(precache),
};

fn precache(env: &mut RuleEnv, _: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    for &(load, k) in LOADS {
        let name = env.string(k);
        match load {
            Sound => env.call(0, &[name])?,
            Model => env.call(1, &[name])?,
            Random => env.call(2, &[name, arg(4.0)])?,
        };
    }
    Ok(Some([env.vm.globals[0]; 3]))
}

/// `world_init`'s calls (`server/world.qc`).
const INIT_CALLS: &[&str] = &[
    "print",
    "cvar_preinit",
    "registercvar",
    "cvar",
    "masterlist_init",
    "cvar_set",
    "strftime",
    "vm_cvar_set",
    "net_compress_vector_init",
    "nextent",
    "db_init",
    "vm_lightstyle",
    "cvar_changes_init",
    "campaign_preinit",
    "precache_model",
    "vm_strcat",
    "file_exists_image",
    "world_get_min_max",
    "dlc_init",
    "rm_init",
    "game_type_init",
    "rm_buffs_init",
    "map_mark_as_recent",
    "weapon_register_weapons",
    "world_static_init",
    "weapon_priority_update",
    "world_dynamic_init",
    "nadget_init",
    "world_precache",
    "campaign_postinit",
    "ban_init",
    "map_info_enumerate",
    "rm_game_type_vote_map_info_mask",
    "map_info_required_flags",
    "map_info_forbidden_flags",
    "map_info_filter_game_type",
    "game_type_current",
    "map_info_type_from_game_type",
    "addstat",
    "ready_nagger_init",
    "cmd_init",
    "client_init_spawn",
    "random_seed_spawn",
    "game_type_name",
    "localcmd",
    "infomessages_init",
    "defer",
    "world_end_of_time",
];
const I_PRINT: usize = 0;
const I_CVAR_PREINIT: usize = 1;
const I_REGISTERCVAR: usize = 2;
const I_CVAR: usize = 3;
const I_MASTERLIST: usize = 4;
const I_CVAR_SET: usize = 5;
const I_STRFTIME: usize = 6;
const I_VM_CVAR_SET: usize = 7;
const I_COMPRESS: usize = 8;
const I_NEXTENT: usize = 9;
const I_DB_INIT: usize = 10;
const I_LIGHTSTYLE: usize = 11;
const I_CHANGES: usize = 12;
const I_CAMPAIGN_PRE: usize = 13;
const I_PRECACHE_MODEL: usize = 14;
const I_STRCAT: usize = 15;
const I_IMAGE: usize = 16;
const I_MIN_MAX: usize = 17;
/// `dlc_init` to `nadget_init`, called in a row (18 to 27).
const I_INITS: std::ops::Range<usize> = 18..28;
const I_PRECACHE: usize = 28;
const I_CAMPAIGN_POST: usize = 29;
const I_BAN: usize = 30;
const I_ENUMERATE: usize = 31;
const I_VOTE_MASK: usize = 32;
const I_REQUIRED: usize = 33;
const I_FORBIDDEN: usize = 34;
const I_FILTER: usize = 35;
const I_TYPE_CURRENT: usize = 36;
const I_TYPE_MASK: usize = 37;
const I_ADDSTAT: usize = 38;
const I_NAGGER: usize = 39;
/// `cmd_init`, `client_init_spawn`, `random_seed_spawn` (40 to 42).
const I_LATE_INITS: std::ops::Range<usize> = 40..43;
const I_TYPE_NAME: usize = 43;
const I_LOCALCMD: usize = 44;
const I_INFOMESSAGES: usize = 45;
const I_DEFER: usize = 46;
const I_END_OF_TIME: usize = 47;

const INIT_GLOBALS: &[&str] = &[
    "self",
    "world_already_spawned",
    "gettaginfo_parent",
    "gettaginfo_offset",
    "gettaginfo_forward",
    "gettaginfo_right",
    "gettaginfo_up",
    "client_max_count",
    "mapname",
    "world_min",
    "world_max",
    "player_count",
    "bot_waypoints_for_items",
    "rm_active",
    "game_type_vote_mapinfo_mask",
    "game_type",
    "world_initialized",
];
const H_SELF: usize = 0;
const H_SPAWNED: usize = 1;
const H_TAG_PARENT: usize = 2;
/// `gettaginfo_offset`, `_forward`, `_right`, `_up` (3 to 6).
const H_TAG_VECTORS: std::ops::Range<usize> = 3..7;
const H_CLIENT_MAX: usize = 7;
const H_MAPNAME: usize = 8;
const H_WORLD_MIN: usize = 9;
const H_WORLD_MAX: usize = 10;
const H_PLAYER_COUNT: usize = 11;
const H_WAYPOINTS: usize = 12;
const H_RM: usize = 13;
const H_VOTE_MASK: usize = 14;
const H_GAME_TYPE: usize = 15;
const H_INITIALIZED: usize = 16;

/// The fields `world_init` reads, writes or registers as stats.
const INIT_FIELDS: &[&str] = &[
    "mins",
    "maxs",
    "spawnflags",
    "weapons",
    "switchweapon",
    "weapon",
    "stat_map_starttime",
    "pressedkeys",
    "ammo_fuel",
    "damage_hits",
    "maxdamage_fired",
    "stat_leadlimit",
    "ammoclip",
    "ammoclipmax",
    "deadflag",
    "spectatee_status",
    "weapons_extra",
];
const W_MINS: usize = 0;
const W_MAXS: usize = 1;
const W_SPAWNFLAGS: usize = 2;

const INIT_STRINGS: &[&str] = &[
    "WARNING: world already spawned - you may have EXACTLY ONE worldspawn!",
    "_masterlist_init_done",
    "0",
    "sv_master_list_sync",
    "sv_public",
    "1",
    "date_day",
    "date_day_of_week",
    "date_month",
    "date_year",
    "",
    "%d",
    "%w",
    "%m",
    "%Y",
    "deathmatch",
    "coop",
    "m",
    "mmnmmommommnonmmonqnmmo",
    "abcdefghijklmnopqrstuvwxyzyxwvutsrqponmlkjihgfedcba",
    "mmmmmaaaaammmmmaaaaaabcdefgabcdefg",
    "mamamamamama",
    "jklmnopqrstuvwxyzyxwvutsrqponmlkj",
    "nmonqnmomnmomomno",
    "mmmaaaabcdefgmmmmaaaammmaamm",
    "mmmaaammmaaammmabcdefaaaammmmabcdefmmmaaaa",
    "aaaaaaaazzzzzzzz",
    "mmamammmmammamamaaamammma",
    "abcdefghijklmnopqrrqponmlkjihgfedcba",
    "a",
    "null",
    "gfx/",
    "_radar",
    "g_waypoints_for_items",
    "nextmap",
    "\n_sv_hook_gamestart ",
    ";",
];
const T_WARNING: usize = 0;
const T_MASTERLIST_DONE: usize = 1;
const T_ZERO: usize = 2;
const T_MASTER_SYNC: usize = 3;
const T_PUBLIC: usize = 4;
const T_ONE: usize = 5;
/// `date_day` to `date_year` (6 to 9), their `strftime` formats (11 to
/// 14).
const T_DATES: usize = 6;
const T_EMPTY: usize = 10;
const T_FORMATS: usize = 11;
const T_DEATHMATCH: usize = 15;
const T_COOP: usize = 16;
/// Light styles 0 to 11 (17 to 28), then 63's (29).
const T_STYLES: usize = 17;
const T_STYLE_63: usize = 29;
const T_NULL: usize = 30;
const T_GFX: usize = 31;
const T_RADAR: usize = 32;
const T_WAYPOINTS: usize = 33;
const T_NEXTMAP: usize = 34;
const T_HOOK: usize = 35;
const T_SEMICOLON: usize = 36;

/// The stats `world_init` registers, in its order: `STAT_*`
/// (`client-server/stat.qh`, an enum from `STAT_KH_KEYS` 32), its type
/// (`STAT_INT` 2, `STAT_FLOAT` 8) and field (an [`INIT_FIELDS`] key).
/// `ready_nagger_init` runs after the fourth.
const STATS: &[(f32, f32, usize)] = &[
    (33.0, 2.0, 3),
    (34.0, 2.0, 4),
    (84.0, 2.0, 5),
    (35.0, 8.0, 6),
    (42.0, 8.0, 7),
    (43.0, 2.0, 8),
    (40.0, 2.0, 9),
    (41.0, 2.0, 10),
    (45.0, 8.0, 11),
    (46.0, 2.0, 12),
    (87.0, 2.0, 13),
    (47.0, 2.0, 14),
    (82.0, 2.0, 15),
    (83.0, 2.0, 16),
];

/// `world_init()`, the `worldspawn` of each map: only once (a warning
/// for a second one). The tag globals cleared, cvars cached; the master
/// list once if synced and public; the date cvars (local time);
/// deathmatch; the client slots counted; the light styles 0 to 11 and
/// 63; the world's box (the radar image's, or the map's); every
/// subsystem set up in the QuakeC's order, waypoints for items unless
/// the world's spawn flag 1 says not; the maps for the game type
/// filtered (the vote's mask in `rm` mode); the stats registered; the
/// game start hook; `world_end_of_time` deferred to 20000 s (time's
/// float precision).
pub(super) const WORLD_INIT: Rule = Rule {
    function: "world_init",
    cvar: "sv_rust_world_init",
    code: 0x0bc5512ecb465057,
    parms: &[],
    returns: 0,
    fields: INIT_FIELDS,
    globals: INIT_GLOBALS,
    calls: INIT_CALLS,
    strings: INIT_STRINGS,
    run: RuleRun::Acts(world_init),
};

fn cvar(env: &mut RuleEnv, k: usize) -> anyhow::Result<f32> {
    let name = env.string(k);
    Ok(f32::from_bits(env.call(I_CVAR, &[name])?[0]))
}

fn world_init(env: &mut RuleEnv, _: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    if env.global_true(H_SPAWNED) {
        let warning = env.string(T_WARNING);
        env.call(I_PRINT, &[warning])?;
        return Ok(Some([env.vm.globals[0]; 3]));
    }
    env.set_global_float(H_TAG_PARENT, 0.0);
    for k in H_TAG_VECTORS {
        env.set_global_vec(k, [0.0; 3]);
    }
    env.call(I_CVAR_PREINIT, &[])?;
    let (done, zero) = (env.string(T_MASTERLIST_DONE), env.string(T_ZERO));
    env.call(I_REGISTERCVAR, &[done, zero])?;
    if cvar(env, T_MASTER_SYNC)? != 0.0 && cvar(env, T_PUBLIC)? > 0.0 && cvar(env, T_MASTERLIST_DONE)? == 0.0 {
        env.call(I_MASTERLIST, &[])?;
        let (done, one) = (env.string(T_MASTERLIST_DONE), env.string(T_ONE));
        env.call(I_CVAR_SET, &[done, one])?;
    }
    let empty = env.string(T_EMPTY);
    for k in 0..4 {
        let name = env.string(T_DATES + k);
        env.call(I_REGISTERCVAR, &[name, empty])?;
    }
    for k in 0..4 {
        let format = env.string(T_FORMATS + k);
        let date = env.call(I_STRFTIME, &[arg(1.0), format])?;
        let name = env.string(T_DATES + k);
        env.call(I_CVAR_SET, &[name, date])?;
    }
    let (deathmatch, coop, one, zero) = (env.string(T_DEATHMATCH), env.string(T_COOP), env.string(T_ONE), env.string(T_ZERO));
    env.call(I_VM_CVAR_SET, &[deathmatch, one])?;
    env.call(I_VM_CVAR_SET, &[coop, zero])?;
    env.set_global_float(H_SPAWNED, 1.0);
    env.call(I_COMPRESS, &[])?;
    // The client slots: the entities before the first non-client one.
    let mut head = env.call(I_NEXTENT, &[ent(0)])?[0];
    let mut count = 0.0f32;
    env.set_global_float(H_CLIENT_MAX, 0.0);
    while Vm::truth(head) {
        count += 1.0;
        env.set_global_float(H_CLIENT_MAX, count);
        head = env.call(I_NEXTENT, &[ent(head)])?[0];
    }
    env.call(I_DB_INIT, &[])?;
    for k in 0..12 {
        let style = env.string(T_STYLES + k);
        env.call(I_LIGHTSTYLE, &[arg(k as f32), style])?;
    }
    let style = env.string(T_STYLE_63);
    env.call(I_LIGHTSTYLE, &[arg(63.0), style])?;
    env.call(I_CHANGES, &[])?;
    env.call(I_CAMPAIGN_PRE, &[])?;
    let null = env.string(T_NULL);
    env.call(I_PRECACHE_MODEL, &[null])?;
    let (gfx, map, radar) = (env.string(T_GFX), [env.global(H_MAPNAME), 0, 0], env.string(T_RADAR));
    let image = env.call(I_STRCAT, &[gfx, map, radar])?;
    let radar = Vm::truth(env.call(I_IMAGE, &[image])?[0]);
    env.call(I_MIN_MAX, &[arg(if radar { 1.0 } else { 0.0 })])?;
    let (lo, hi) = (env.global_vec(H_WORLD_MIN), env.global_vec(H_WORLD_MAX));
    env.set_field_vec(0, W_MINS, lo)?;
    env.set_field_vec(0, W_MAXS, hi)?;
    for k in I_INITS {
        if k == I_INITS.start + 4 {
            // `map_mark_as_recent(mapname)`.
            let map = env.global(H_MAPNAME);
            env.call(k, &[[map, 0, 0]])?;
        } else {
            env.call(k, &[])?;
        }
    }
    env.set_global_float(H_PLAYER_COUNT, 0.0);
    let mut waypoints = cvar(env, T_WAYPOINTS)?;
    env.set_global_float(H_WAYPOINTS, waypoints);
    // `SPAWNFLAG_NO_WAYPOINTS_FOR_ITEMS` on the world (`self`).
    if waypoints == 1.0 && env.field_float(env.global(H_SELF), W_SPAWNFLAGS)? as i32 & 1 != 0 {
        waypoints = 0.0;
        env.set_global_float(H_WAYPOINTS, waypoints);
    }
    env.call(I_PRECACHE, &[])?;
    let (nextmap, empty) = (env.string(T_NEXTMAP), env.string(T_EMPTY));
    env.call(I_CVAR_SET, &[nextmap, empty])?;
    env.call(I_CAMPAIGN_POST, &[])?;
    env.call(I_BAN, &[])?;
    env.call(I_ENUMERATE, &[])?;
    let mask = if env.global_true(H_RM) {
        env.call(I_VOTE_MASK, &[])?
    } else {
        let current = env.call(I_TYPE_CURRENT, &[])?;
        let mask = f32::from_bits(env.call(I_TYPE_MASK, &[current])?[0]);
        arg(rexuiz_game::quakec::bitor(mask, env.global_float(H_VOTE_MASK) as i32))
    };
    let required = env.call(I_REQUIRED, &[])?;
    let forbidden = env.call(I_FORBIDDEN, &[])?;
    env.call(I_FILTER, &[mask, required, forbidden, arg(1.0)])?;
    for (n, &(stat, kind, field)) in STATS.iter().enumerate() {
        let ofs = env.field_ofs(field);
        env.call(I_ADDSTAT, &[arg(stat), arg(kind), [ofs, 0, 0]])?;
        if n == 3 {
            env.call(I_NAGGER, &[])?;
        }
    }
    for k in I_LATE_INITS {
        env.call(k, &[])?;
    }
    let name = env.call(I_TYPE_NAME, &[[env.global(H_GAME_TYPE), 0, 0]])?;
    let (hook, semicolon) = (env.string(T_HOOK), env.string(T_SEMICOLON));
    env.call(I_LOCALCMD, &[hook, name, semicolon])?;
    env.set_global_float(H_INITIALIZED, 1.0);
    env.call(I_INFOMESSAGES, &[])?;
    let end = env.function(I_END_OF_TIME);
    env.call(I_DEFER, &[arg(20000.0), [end, 0, 0]])?;
    Ok(Some([env.vm.globals[0]; 3]))
}

