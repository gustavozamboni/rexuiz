//! The spawn functions of doors, buttons and platforms
//! (`spawnfunc_func_door`, `spawnfunc_func_button`,
//! `spawnfunc_func_plat`, `server/func.qc`): their defaults, sounds,
//! damage and keys, set up before their first frame. The door's under
//! `sv_rust_func_door`, the others under `sv_rust_func_mover`.
//!
//! The QuakeC's tests are kept as compiled: `if (self.sound1)` tests the
//! string's reference (any set string, even empty), `!= ""` its text,
//! `if (self.health)` a float not 0.

use super::{arg, ent};
use crate::vm::{Rule, RuleEnv, RuleRun, Vm};

const FIELDS: &[&str] = &[
    "t_length",
    "t_width",
    "sounds",
    "spawnflags",
    "dmg",
    "noise",
    "noise1",
    "noise2",
    "sound1",
    "sound2",
    "mangle",
    "angles",
    "classname",
    "effects",
    "mins",
    "maxs",
    "blocked",
    "speed",
    "pos1",
    "pos2",
    "origin",
    "height",
    "size",
    "delay",
    "reset",
    "health",
    "max_health",
    "use",
    "items",
    "wait",
    "lip",
    "lip_str",
    "state",
    "touch",
    "event_damage",
    "takedamage",
    "flags",
];
const T_LENGTH: usize = 0;
const T_WIDTH: usize = 1;
const SOUNDS: usize = 2;
const SPAWNFLAGS: usize = 3;
const DMG: usize = 4;
const NOISE: usize = 5;
const NOISE1: usize = 6;
const NOISE2: usize = 7;
const SOUND1: usize = 8;
const SOUND2: usize = 9;
const MANGLE: usize = 10;
const ANGLES: usize = 11;
const CLASSNAME: usize = 12;
const EFFECTS: usize = 13;
const MINS: usize = 14;
const MAXS: usize = 15;
const BLOCKED: usize = 16;
const SPEED: usize = 17;
const POS1: usize = 18;
const POS2: usize = 19;
const ORIGIN: usize = 20;
const HEIGHT: usize = 21;
const SIZE: usize = 22;
const DELAY: usize = 23;
const RESET: usize = 24;
const HEALTH: usize = 25;
const MAX_HEALTH: usize = 26;
const USE: usize = 27;
const ITEMS: usize = 28;
const WAIT: usize = 29;
const LIP: usize = 30;
const LIP_STR: usize = 31;
const STATE: usize = 32;
const TOUCH: usize = 33;
const EVENT_DAMAGE: usize = 34;
const TAKEDAMAGE: usize = 35;
const FLAGS: usize = 36;

const GLOBALS: &[&str] = &["self"];
const G_SELF: usize = 0;

const CALLS: &[&str] = &[
    "precache_sound",
    "func_moving_brush_init",
    "setsize",
    "func_generic_squish_setup",
    "func_plat_crush",
    "cvar",
    "func_plat_spawn_inside_trigger",
    "func_plat_reset",
    "entity_movedir_setup",
    "func_button_use",
    "func_button_reset",
    "func_button_damage",
    "func_button_touch",
    "func_pos_setup",
    "func_door_init",
    "func_door_rm_hack",
    "func_door_use",
    "func_door_blocked",
    "func_door_init_startopen",
    "entity_initialize",
    "func_door_touch",
    "func_doors_link",
    "func_door_reset",
];
const F_PRECACHE: usize = 0;
const F_BRUSH_INIT: usize = 1;
const F_SETSIZE: usize = 2;
const F_SQUISH: usize = 3;
const F_PLAT_CRUSH: usize = 4;
const F_CVAR: usize = 5;
const F_PLAT_TRIGGER: usize = 6;
const F_PLAT_RESET: usize = 7;
const F_MOVEDIR: usize = 8;
const F_BUTTON_USE: usize = 9;
const F_BUTTON_RESET: usize = 10;
const F_BUTTON_DAMAGE: usize = 11;
const F_BUTTON_TOUCH: usize = 12;
const F_POS_SETUP: usize = 13;
const F_DOOR_INIT: usize = 14;
const F_DOOR_RM_HACK: usize = 15;
const F_DOOR_USE: usize = 16;
const F_DOOR_BLOCKED: usize = 17;
const F_DOOR_STARTOPEN: usize = 18;
const F_INITIALIZE: usize = 19;
const F_DOOR_TOUCH: usize = 20;
const F_DOORS_LINK: usize = 21;
const F_DOOR_RESET: usize = 22;

const STRINGS: &[&str] = &[
    "plats/plat1.wav",
    "plats/plat2.wav",
    "plats/medplat1.wav",
    "plats/medplat2.wav",
    "plat",
    "sv_gameplayfix_useheightforplat",
    "g_button_nowaitforever",
    "misc/menu1.wav",
    "door",
    "sv_door_default_speed",
];
const S_PLAT1: usize = 0;
const S_PLAT2: usize = 1;
const S_MEDPLAT1: usize = 2;
const S_MEDPLAT2: usize = 3;
const S_PLAT: usize = 4;
const S_USEHEIGHT: usize = 5;
const S_NOWAITFOREVER: usize = 6;
const S_MENU1: usize = 7;
const S_DOOR: usize = 8;
const S_DOOR_SPEED: usize = 9;

/// `VM_EF_LOWPRECISION` (`client-server/vm.qh`), `VM_FL_NOTARGET`
/// (`FLAG_NOTARGET`), `DAMAGE_YES` (`server/damage.qh`), `ITEM_KEY1` to
/// `3` (`client-server/item.qh`), `FUNC_STATE_BOTTOM`
/// (`server/func.qh`), `INITPRIO_SETLOCATION` and `INITPRIO_LINKDOORS`
/// (`server/entity.qh`, 6 and 7).
const EF_LOWPRECISION: i32 = 4194304;
const FL_NOTARGET: i32 = 128;
const DAMAGE_YES: f32 = 1.0;
const ITEM_KEY1: i32 = 131072;
const ITEM_KEY2: i32 = 262144;
const ITEM_KEY3: i32 = 65536;
const STATE_BOTTOM: f32 = 1.0;
const INITPRIO_SETLOCATION: f32 = 6.0;
const INITPRIO_LINKDOORS: f32 = 7.0;
/// Spawn flags: `PLAT_NO_TRIGGER` (8) and the crushing one (4) of the
/// platforms; `FUNC_DOOR_START_OPEN` (1), `FUNC_DOOR_KEY_GOLD_OR_CRUSH`
/// (8), `FUNC_DOOR_KEY_SILVER` (16), `FUNC_DOOR_KEY_BLOOD` (64) of the
/// doors (`server/func.qc`).
const PLAT_CRUSH: i32 = 4;
const PLAT_NO_TRIGGER: i32 = 8;
const DOOR_START_OPEN: i32 = 1;
const DOOR_GOLD_OR_CRUSH: i32 = 8;
const DOOR_SILVER: i32 = 16;
const DOOR_BLOOD: i32 = 64;

fn done(env: &RuleEnv) -> anyhow::Result<Option<[u32; 3]>> {
    Ok(Some([env.vm.globals[0]; 3]))
}

fn me(env: &RuleEnv) -> u32 {
    env.global(G_SELF)
}

fn flags(env: &RuleEnv, e: u32) -> anyhow::Result<i32> {
    Ok(env.field_float(e, SPAWNFLAGS)? as i32)
}

fn or_flag(env: &mut RuleEnv, e: u32, k: usize, bit: i32) -> anyhow::Result<()> {
    let v = env.field_float(e, k)? as i32 | bit;
    env.set_field_float(e, k, v as f32)
}

fn set_fn(env: &mut RuleEnv, e: u32, k: usize, call: usize) -> anyhow::Result<()> {
    let f = env.function(call);
    env.set_field(e, k, f)
}

fn set_text(env: &mut RuleEnv, e: u32, k: usize, s: usize) -> anyhow::Result<()> {
    let v = env.string(s)[0];
    env.set_field(e, k, v)
}

fn text_empty(env: &RuleEnv, e: u32, k: usize) -> anyhow::Result<bool> {
    Ok(env.vm.string(env.field(e, k)? as i32).is_empty())
}

fn cvar(env: &mut RuleEnv, s: usize) -> anyhow::Result<f32> {
    let name = env.string(s);
    Ok(f32::from_bits(env.call(F_CVAR, &[name])?[0]))
}

/// `precache_sound(<noise field>)` when it is set (`!= ""`).
fn precache_noise(env: &mut RuleEnv, e: u32, k: usize) -> anyhow::Result<()> {
    if !text_empty(env, e, k)? {
        let sample = env.field(e, k)?;
        env.call(F_PRECACHE, &[[sample, 0, 0]])?;
    }
    Ok(())
}

/// `func_moving_brush_init()`: false when the brush cannot be a mover
/// (the spawn function then stops).
fn brush_init(env: &mut RuleEnv) -> anyhow::Result<bool> {
    Ok(Vm::truth(env.call(F_BRUSH_INIT, &[])?[0]))
}

/// `if (!lip && lip_str == "") lip = <default>`.
fn default_lip(env: &mut RuleEnv, e: u32, lip: f32) -> anyhow::Result<()> {
    if env.field_float(e, LIP)? == 0.0 && text_empty(env, e, LIP_STR)? {
        env.set_field_float(e, LIP, lip)?;
    }
    Ok(())
}

macro_rules! spawn_rule {
    ($rule:ident, $name:literal, $code:literal, $cvar:literal, $run:ident) => {
        pub(super) const $rule: Rule = Rule {
            function: $name,
            cvar: $cvar,
            code: $code,
            parms: &[],
            returns: 0,
            fields: FIELDS,
            globals: GLOBALS,
            calls: CALLS,
            strings: STRINGS,
            run: RuleRun::Acts($run),
        };
    };
}

spawn_rule!(SPAWNFUNC_FUNC_PLAT, "spawnfunc_func_plat", 0xd0edba6ebffa19d7, "sv_rust_func_mover", spawn_plat);
/// `spawnfunc_func_plat`: a platform's defaults (`t_length` 80,
/// `t_width` 10, `sounds` 2, `speed` 150, `delay` 2, a crushing one's
/// `dmg` 10000), its sounds (`sounds` 1 the old ones, 2 or more the
/// medium ones, `sound1`/`sound2` over them) precached, its angles kept
/// in `mangle`; a mover brush (`func_moving_brush_init`, else nothing
/// more) of class `plat`, crushing what blocks it, between its top
/// (`pos1`, where it is) and its bottom (`pos2`, its height lower, or
/// its `height` with `sv_gameplayfix_useheightforplat`, plus 8); its
/// trigger unless `PLAT_NO_TRIGGER`; reset (`func_plat_reset`).
fn spawn_plat(env: &mut RuleEnv, _: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    let e = me(env);
    if env.field_float(e, T_LENGTH)? == 0.0 {
        env.set_field_float(e, T_LENGTH, 80.0)?;
    }
    if env.field_float(e, T_WIDTH)? == 0.0 {
        env.set_field_float(e, T_WIDTH, 10.0)?;
    }
    if env.field_float(e, SOUNDS)? == 0.0 {
        env.set_field_float(e, SOUNDS, 2.0)?;
    }
    if flags(env, e)? & PLAT_CRUSH != 0 {
        env.set_field_float(e, DMG, 10000.0)?;
    }
    if env.field_float(e, SOUNDS)? == 1.0 {
        set_text(env, e, NOISE, S_PLAT1)?;
        set_text(env, e, NOISE1, S_PLAT2)?;
    }
    if env.field_float(e, SOUNDS)? >= 2.0 {
        for s in [S_MEDPLAT1, S_MEDPLAT2] {
            let sample = env.string(s);
            env.call(F_PRECACHE, &[sample])?;
        }
        set_text(env, e, NOISE, S_MEDPLAT1)?;
        set_text(env, e, NOISE1, S_MEDPLAT2)?;
    }
    for (from, to) in [(SOUND1, NOISE), (SOUND2, NOISE1)] {
        let s = env.field(e, from)?;
        if Vm::truth(s) {
            env.set_field(e, to, s)?;
        }
    }
    precache_noise(env, e, NOISE)?;
    precache_noise(env, e, NOISE1)?;
    let angles = env.field_vec(e, ANGLES)?;
    env.set_field_vec(e, MANGLE, angles)?;
    env.set_field_vec(e, ANGLES, [0.0; 3])?;
    set_text(env, e, CLASSNAME, S_PLAT)?;
    if !brush_init(env)? {
        return done(env);
    }
    let e = me(env);
    or_flag(env, e, EFFECTS, EF_LOWPRECISION)?;
    let (lo, hi) = (env.field_vector(e, MINS)?, env.field_vector(e, MAXS)?);
    env.call(F_SETSIZE, &[ent(e), lo, hi])?;
    env.call(F_SQUISH, &[])?;
    let e = me(env);
    set_fn(env, e, BLOCKED, F_PLAT_CRUSH)?;
    if env.field_float(e, SPEED)? == 0.0 {
        env.set_field_float(e, SPEED, 150.0)?;
    }
    let origin = env.field_vec(e, ORIGIN)?;
    env.set_field_vec(e, POS1, origin)?;
    let use_height = cvar(env, S_USEHEIGHT)? != 0.0 && env.field_float(e, HEIGHT)? != 0.0;
    let drop = if use_height { env.field_float(e, HEIGHT)? } else { env.field_vec(e, SIZE)?[2] };
    env.set_field_vec(e, POS2, [origin[0], origin[1], origin[2] - drop + 8.0])?;
    if env.field_float(e, DELAY)? == 0.0 {
        env.set_field_float(e, DELAY, 2.0)?;
    }
    if flags(env, e)? & PLAT_NO_TRIGGER == 0 {
        env.call(F_PLAT_TRIGGER, &[])?;
    }
    let e = me(env);
    set_fn(env, e, RESET, F_PLAT_RESET)?;
    env.call(F_PLAT_RESET, &[])?;
    done(env)
}

spawn_rule!(SPAWNFUNC_FUNC_BUTTON, "spawnfunc_func_button", 0x3ed9470790a81061, "sv_rust_func_mover", spawn_button);
/// `spawnfunc_func_button`: its direction (`entity_movedir_setup`), a
/// mover brush (else nothing more), used by `func_button_use`, reset by
/// `func_button_reset`; shot (with `health`) or touched; `speed` 40,
/// `wait` 1 (forever made 0.001 with `g_button_nowaitforever`), `lip` 4
/// by default; `misc/menu1.wav` when it has `sounds` and no `noise`;
/// its places (`func_pos_setup`), not a target, reset.
fn spawn_button(env: &mut RuleEnv, _: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    env.call(F_MOVEDIR, &[])?;
    if !brush_init(env)? {
        return done(env);
    }
    let e = me(env);
    or_flag(env, e, EFFECTS, EF_LOWPRECISION)?;
    set_fn(env, e, USE, F_BUTTON_USE)?;
    set_fn(env, e, RESET, F_BUTTON_RESET)?;
    if env.field_float(e, HEALTH)? != 0.0 {
        let h = env.field(e, HEALTH)?;
        env.set_field(e, MAX_HEALTH, h)?;
        set_fn(env, e, EVENT_DAMAGE, F_BUTTON_DAMAGE)?;
        env.set_field_float(e, TAKEDAMAGE, DAMAGE_YES)?;
    } else {
        set_fn(env, e, TOUCH, F_BUTTON_TOUCH)?;
    }
    if env.field_float(e, SPEED)? == 0.0 {
        env.set_field_float(e, SPEED, 40.0)?;
    }
    if env.field_float(e, WAIT)? == 0.0 {
        env.set_field_float(e, WAIT, 1.0)?;
    }
    if env.field_float(e, WAIT)? < 0.0 && cvar(env, S_NOWAITFOREVER)? != 0.0 {
        env.set_field_float(e, WAIT, 0.001)?;
    }
    default_lip(env, e, 4.0)?;
    if env.field_float(e, SOUNDS)? > 0.0 && text_empty(env, e, NOISE)? {
        set_text(env, e, NOISE, S_MENU1)?;
    }
    precache_noise(env, e, NOISE)?;
    env.call(F_POS_SETUP, &[])?;
    let e = me(env);
    or_flag(env, e, FLAGS, FL_NOTARGET)?;
    env.call(F_BUTTON_RESET, &[])?;
    done(env)
}

spawn_rule!(SPAWNFUNC_FUNC_DOOR, "spawnfunc_func_door", 0xab79bd39e0f123b8, "sv_rust_func_door", spawn_door);
/// `spawnfunc_func_door`: its own setup (`func_door_init`, then
/// RocketMinsta's `func_door_rm_hack`), its direction, its health kept,
/// a mover brush (else nothing more) of class `door`; its keys from its
/// spawn flags (gold, or crushing (`dmg` 10000) when it comes back;
/// silver; blood); blocked by `func_door_blocked`; the medium sounds
/// with `sounds`; `speed` `sv_door_default_speed`, `wait` 3, `lip` 8 by
/// default; its places; opened at the start with `FUNC_DOOR_START_OPEN`
/// (`func_door_init_startopen`, once the map is set up); at the bottom,
/// touched (`func_door_touch`), linked to its neighbours
/// (`func_doors_link`) once spawned, reset by `func_door_reset`.
fn spawn_door(env: &mut RuleEnv, _: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    env.call(F_DOOR_INIT, &[])?;
    env.call(F_DOOR_RM_HACK, &[])?;
    env.call(F_MOVEDIR, &[])?;
    let e = me(env);
    let h = env.field(e, HEALTH)?;
    env.set_field(e, MAX_HEALTH, h)?;
    if !brush_init(env)? {
        return done(env);
    }
    let e = me(env);
    or_flag(env, e, EFFECTS, EF_LOWPRECISION)?;
    set_text(env, e, CLASSNAME, S_DOOR)?;
    set_fn(env, e, USE, F_DOOR_USE)?;
    if flags(env, e)? & DOOR_GOLD_OR_CRUSH != 0 {
        if env.field_float(e, WAIT)? < 0.0 {
            or_flag(env, e, ITEMS, ITEM_KEY2)?;
        } else {
            env.set_field_float(e, DMG, 10000.0)?;
        }
    }
    if flags(env, e)? & DOOR_SILVER != 0 {
        or_flag(env, e, ITEMS, ITEM_KEY1)?;
    }
    if flags(env, e)? & DOOR_BLOOD != 0 {
        or_flag(env, e, ITEMS, ITEM_KEY3)?;
    }
    env.call(F_SQUISH, &[])?;
    let e = me(env);
    set_fn(env, e, BLOCKED, F_DOOR_BLOCKED)?;
    if env.field_float(e, SOUNDS)? > 0.0 {
        set_text(env, e, NOISE2, S_MEDPLAT1)?;
        set_text(env, e, NOISE1, S_MEDPLAT2)?;
    }
    if env.field_float(e, SPEED)? == 0.0 {
        let speed = cvar(env, S_DOOR_SPEED)?;
        env.set_field_float(e, SPEED, speed)?;
    }
    if env.field_float(e, WAIT)? == 0.0 {
        env.set_field_float(e, WAIT, 3.0)?;
    }
    default_lip(env, e, 8.0)?;
    precache_noise(env, e, NOISE1)?;
    precache_noise(env, e, NOISE2)?;
    env.call(F_POS_SETUP, &[])?;
    let e = me(env);
    if flags(env, e)? & DOOR_START_OPEN != 0 {
        let f = env.function(F_DOOR_STARTOPEN);
        env.call(F_INITIALIZE, &[ent(e), [f, 0, 0], arg(INITPRIO_SETLOCATION)])?;
    }
    let e = me(env);
    env.set_field_float(e, STATE, STATE_BOTTOM)?;
    set_fn(env, e, TOUCH, F_DOOR_TOUCH)?;
    let f = env.function(F_DOORS_LINK);
    env.call(F_INITIALIZE, &[ent(e), [f, 0, 0], arg(INITPRIO_LINKDOORS)])?;
    let e = me(env);
    set_fn(env, e, RESET, F_DOOR_RESET)?;
    done(env)
}

/// Rotating and bobbing brushes: their own fields, globals, calls.
mod brushes {
    pub(super) const FIELDS: &[&str] = &[
        "noise",
        "origin",
        "speed",
        "spawnflags",
        "avelocity",
        "dmg",
        "dmgtime",
        "dmgtime2",
        "nextthink",
        "ltime",
        "think",
        "height",
        "destvec",
        "cnt",
        "movedir",
        "classname",
        "owner",
        "effects",
    ];
    pub(super) const NOISE: usize = 0;
    pub(super) const ORIGIN: usize = 1;
    pub(super) const SPEED: usize = 2;
    pub(super) const SPAWNFLAGS: usize = 3;
    pub(super) const AVELOCITY: usize = 4;
    pub(super) const DMG: usize = 5;
    pub(super) const DMGTIME: usize = 6;
    pub(super) const DMGTIME2: usize = 7;
    pub(super) const NEXTTHINK: usize = 8;
    pub(super) const LTIME: usize = 9;
    pub(super) const THINK: usize = 10;
    pub(super) const HEIGHT: usize = 11;
    pub(super) const DESTVEC: usize = 12;
    pub(super) const CNT: usize = 13;
    pub(super) const MOVEDIR: usize = 14;
    pub(super) const CLASSNAME: usize = 15;
    pub(super) const OWNER: usize = 16;
    pub(super) const EFFECTS: usize = 17;
    pub(super) const GLOBALS: &[&str] = &["self", "time", "MSG_INIT"];
    pub(super) const G_SELF: usize = 0;
    pub(super) const G_TIME: usize = 1;
    pub(super) const G_MSG_INIT: usize = 2;
    pub(super) const CALLS: &[&str] = &[
        "precache_sound",
        "ambientsound",
        "sound_to",
        "func_generic_squish_setup",
        "func_moving_brush_init",
        "stdproc_nothing",
        "spawn",
        "func_bobbing_controller_think",
    ];
    pub(super) const F_PRECACHE: usize = 0;
    pub(super) const F_AMBIENT: usize = 1;
    pub(super) const F_SOUND_TO: usize = 2;
    pub(super) const F_SQUISH: usize = 3;
    pub(super) const F_BRUSH_INIT: usize = 4;
    pub(super) const F_NOTHING: usize = 5;
    pub(super) const F_SPAWN: usize = 6;
    pub(super) const F_CONTROLLER_THINK: usize = 7;
    pub(super) const STRINGS: &[&str] = &["func_bobbing_controller"];
    /// `VOL_BASE`, `ATTN_IDLE`, `CHAN_TRIGGER`
    /// (`client-server/sound.qh`).
    pub(super) const VOL_BASE: f32 = 0.7;
    pub(super) const ATTN_IDLE: f32 = 2.0;
    pub(super) const CHAN_TRIGGER: f32 = 3.0;
    /// "Wait for targets to spawn": a think far away on the mover's clock.
    pub(super) const NEVER: f32 = 999999999.0;
}

macro_rules! brush_rule {
    ($rule:ident, $name:literal, $code:literal, $run:ident) => {
        pub(super) const $rule: Rule = Rule {
            function: $name,
            cvar: "sv_rust_func_mover",
            code: $code,
            parms: &[],
            returns: 0,
            fields: brushes::FIELDS,
            globals: brushes::GLOBALS,
            calls: brushes::CALLS,
            strings: brushes::STRINGS,
            run: RuleRun::Acts($run),
        };
    };
}

/// Hurting ones (`dmg`) without a `dmgtime` hurt every 0.25 s; their
/// last hurt now (`dmgtime2`).
fn squish_times(env: &mut RuleEnv) -> anyhow::Result<u32> {
    use brushes::*;
    env.call(F_SQUISH, &[])?;
    let e = env.global(G_SELF);
    if env.field_float(e, DMG)? != 0.0 && env.field_float(e, DMGTIME)? == 0.0 {
        env.set_field_float(e, DMGTIME, 0.25)?;
    }
    let now = env.global(G_TIME);
    env.set_field(e, DMGTIME2, now)?;
    Ok(e)
}

/// No think until far later on its clock (`ltime`), for its targets to
/// spawn.
fn wait_forever(env: &mut RuleEnv, e: u32) -> anyhow::Result<()> {
    use brushes::*;
    let at = env.field_float(e, LTIME)? + NEVER;
    env.set_field_float(e, NEXTTHINK, at)?;
    let f = env.function(F_NOTHING);
    env.set_field(e, THINK, f)
}

brush_rule!(SPAWNFUNC_FUNC_ROTATING, "spawnfunc_func_rotating", 0xcaf95717998f7d70, spawn_rotating);
/// `spawnfunc_func_rotating` (`server/func.qc`): its sound played where
/// it stands (`ambientsound`, `ATTN_IDLE`); turning at `speed` (100 by
/// default) degrees a second about z (roll with spawn flag 4, pitch
/// with 8, as the QuakeC sets them); squishing what blocks it; a mover
/// brush (else nothing more), not rounded (angles would jump).
fn spawn_rotating(env: &mut RuleEnv, _: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    use brushes::*;
    let e = env.global(G_SELF);
    if !env.vm.string(env.field(e, NOISE)? as i32).is_empty() {
        let noise = env.field(e, NOISE)?;
        env.call(F_PRECACHE, &[[noise, 0, 0]])?;
        let e = env.global(G_SELF);
        let (at, noise) = (env.field_vector(e, ORIGIN)?, env.field(e, NOISE)?);
        env.call(F_AMBIENT, &[at, [noise, 0, 0], arg(VOL_BASE), arg(ATTN_IDLE)])?;
    }
    let e = env.global(G_SELF);
    if env.field_float(e, SPEED)? == 0.0 {
        env.set_field_float(e, SPEED, 100.0)?;
    }
    let speed = env.field_float(e, SPEED)?;
    let f = env.field_float(e, SPAWNFLAGS)? as i32;
    let axis = if f & 4 != 0 { [0.0, 0.0, 1.0] } else if f & 8 != 0 { [1.0, 0.0, 0.0] } else { [0.0, 1.0, 0.0] };
    // `'0 0 1' * speed`: each component, so a negative speed gives -0.
    env.set_field_vec(e, AVELOCITY, axis.map(|c: f32| c * speed))?;
    squish_times(env)?;
    if !Vm::truth(env.call(F_BRUSH_INIT, &[])?[0]) {
        return done(env);
    }
    let e = env.global(G_SELF);
    wait_forever(env, e)?;
    done(env)
}

brush_rule!(SPAWNFUNC_FUNC_BOBBING, "spawnfunc_func_bobbing", 0xa9b0294623e528b8, spawn_bobbing);
/// `spawnfunc_func_bobbing` (`server/func.qc`): its sound looped to
/// those joining (`sound_to(MSG_INIT, ...)`); a cycle of `speed`
/// seconds (4 by default, `cnt` its degrees a second) around where it
/// stands (`destvec`), `height` (32) up and down along z (x with spawn
/// flag 1, y with 2); squishing what blocks it; a mover brush (else
/// nothing more) moved by a `func_bobbing_controller` from a second on,
/// rounded on the wire (`VM_EF_LOWPRECISION`).
fn spawn_bobbing(env: &mut RuleEnv, _: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    use brushes::*;
    let e = env.global(G_SELF);
    if !env.vm.string(env.field(e, NOISE)? as i32).is_empty() {
        let noise = env.field(e, NOISE)?;
        env.call(F_PRECACHE, &[[noise, 0, 0]])?;
        let e = env.global(G_SELF);
        let (dest, noise) = (env.global(G_MSG_INIT), env.field(e, NOISE)?);
        env.call(F_SOUND_TO, &[[dest, 0, 0], ent(e), arg(CHAN_TRIGGER), [noise, 0, 0], arg(VOL_BASE), arg(ATTN_IDLE)])?;
    }
    let e = env.global(G_SELF);
    if env.field_float(e, SPEED)? == 0.0 {
        env.set_field_float(e, SPEED, 4.0)?;
    }
    if env.field_float(e, HEIGHT)? == 0.0 {
        env.set_field_float(e, HEIGHT, 32.0)?;
    }
    let origin = env.field_vec(e, ORIGIN)?;
    env.set_field_vec(e, DESTVEC, origin)?;
    let cnt = super::qdiv(360.0, env.field_float(e, SPEED)?);
    env.set_field_float(e, CNT, cnt)?;
    let e = squish_times(env)?;
    let height = env.field_float(e, HEIGHT)?;
    let f = env.field_float(e, SPAWNFLAGS)? as i32;
    let axis = if f & 1 != 0 { [1.0, 0.0, 0.0] } else if f & 2 != 0 { [0.0, 1.0, 0.0] } else { [0.0, 0.0, 1.0] };
    env.set_field_vec(e, MOVEDIR, axis.map(|c: f32| c * height))?;
    if !Vm::truth(env.call(F_BRUSH_INIT, &[])?[0]) {
        return done(env);
    }
    let controller = env.call(F_SPAWN, &[])?[0];
    let e = env.global(G_SELF);
    let name = env.string(0)[0];
    env.set_field(controller, CLASSNAME, name)?;
    env.set_field(controller, OWNER, e)?;
    let next = env.global_float(G_TIME) + 1.0;
    env.set_field_float(controller, NEXTTHINK, next)?;
    let think = env.function(F_CONTROLLER_THINK);
    env.set_field(controller, THINK, think)?;
    wait_forever(env, e)?;
    let effects = env.field_float(e, EFFECTS)? as i32 | EF_LOWPRECISION;
    env.set_field_float(e, EFFECTS, effects as f32)?;
    done(env)
}
