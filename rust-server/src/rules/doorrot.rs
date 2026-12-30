//! Rotating doors (`func_door_rotating_*`, `spawnfunc_func_door_rotating`,
//! `server/func.qc`): doors that turn about an axis by their angle,
//! used, touched, shot and blocked through the doors' rules
//! (`door.rs`). Switched by `sv_rust_func_door`.

use super::{arg, ent};
use crate::vm::{Rule, RuleEnv, RuleRun, Vm};

const FIELDS: &[&str] = &[
    "noise1",
    "noise2",
    "state",
    "spawnflags",
    "think",
    "nextthink",
    "ltime",
    "wait",
    "lip",
    "pos1",
    "pos2",
    "max_health",
    "takedamage",
    "health",
    "origin",
    "speed",
    "message",
    "enemy",
    "angles",
    "avelocity",
    "movedir",
    "classname",
    "use",
    "dmg",
    "blocked",
    "sounds",
    "event_damage",
    "touch",
    "reset",
];
const NOISE1: usize = 0;
const NOISE2: usize = 1;
const STATE: usize = 2;
const SPAWNFLAGS: usize = 3;
const THINK: usize = 4;
const NEXTTHINK: usize = 5;
const LTIME: usize = 6;
const WAIT: usize = 7;
const LIP: usize = 8;
const POS1: usize = 9;
const POS2: usize = 10;
const MAX_HEALTH: usize = 11;
const TAKEDAMAGE: usize = 12;
const HEALTH: usize = 13;
const ORIGIN: usize = 14;
const SPEED: usize = 15;
const MESSAGE: usize = 16;
const ENEMY: usize = 17;
const ANGLES: usize = 18;
const AVELOCITY: usize = 19;
const MOVEDIR: usize = 20;
const CLASSNAME: usize = 21;
const USE: usize = 22;
const DMG: usize = 23;
const BLOCKED: usize = 24;
const SOUNDS: usize = 25;
const EVENT_DAMAGE: usize = 26;
const TOUCH: usize = 27;
const RESET: usize = 28;

const GLOBALS: &[&str] = &["self", "activator"];
const G_SELF: usize = 0;
const G_ACTIVATOR: usize = 1;

const CALLS: &[&str] = &[
    "vm_sound",
    "func_door_rotating_go_down",
    "func_door_rotating_hit_bottom",
    "func_door_rotating_hit_top",
    "func_calc_move",
    "trigger_use_targets",
    "stdproc_nothing",
    "func_door_init",
    "func_door_rm_hack",
    "func_moving_brush_init",
    "func_door_use",
    "func_generic_squish_setup",
    "func_door_blocked",
    "precache_sound",
    "entity_initialize",
    "func_door_rotating_init_startopen",
    "func_door_damage",
    "func_door_touch",
    "func_doors_link",
    "func_door_rotating_reset",
];
const F_SOUND: usize = 0;
const F_GO_DOWN: usize = 1;
const F_HIT_BOTTOM: usize = 2;
const F_HIT_TOP: usize = 3;
const F_CALC_MOVE: usize = 4;
const F_USE_TARGETS: usize = 5;
const F_NOTHING: usize = 6;
const F_DOOR_INIT: usize = 7;
const F_RM_HACK: usize = 8;
const F_BRUSH_INIT: usize = 9;
const F_DOOR_USE: usize = 10;
const F_SQUISH: usize = 11;
const F_BLOCKED: usize = 12;
const F_PRECACHE: usize = 13;
const F_INITIALIZE: usize = 14;
const F_STARTOPEN: usize = 15;
const F_DAMAGE: usize = 16;
const F_TOUCH: usize = 17;
const F_LINK: usize = 18;
const F_RESET: usize = 19;

const STRINGS: &[&str] = &["", "door_rotating", "plats/medplat1.wav", "plats/medplat2.wav"];
const S_EMPTY: usize = 0;
const S_CLASS: usize = 1;
const S_MEDPLAT1: usize = 2;
const S_MEDPLAT2: usize = 3;

/// `FUNC_STATE_*` (`server/func.qh`), `FUNC_DOOR_TOGGLE` and
/// `FUNC_DOOR_START_OPEN` (`server/func.qc`), the lip value that marks
/// a door opened the other way (666), `CHAN_TRIGGER`, `VOL_BASE`,
/// `ATTN_NORM` (`client-server/sound.qh`), `DAMAGE_YES`,
/// `INITPRIO_SETLOCATION` and `INITPRIO_LINKDOORS` (6, 7).
const TOP: f32 = 0.0;
const BOTTOM: f32 = 1.0;
const UP: f32 = 2.0;
const DOWN: f32 = 3.0;
const TOGGLE: i32 = 32;
const START_OPEN: i32 = 1;
const REVERSED: f32 = 666.0;
const CHAN_TRIGGER: f32 = 3.0;
const VOL_BASE: f32 = 0.7;
const ATTN_NORM: f32 = 0.5;
const DAMAGE_YES: f32 = 1.0;
const INITPRIO_SETLOCATION: f32 = 6.0;
const INITPRIO_LINKDOORS: f32 = 7.0;

fn done(env: &RuleEnv) -> anyhow::Result<Option<[u32; 3]>> {
    Ok(Some([env.vm.globals[0]; 3]))
}

fn me(env: &RuleEnv) -> u32 {
    env.global(G_SELF)
}

fn text_empty(env: &RuleEnv, e: u32, k: usize) -> anyhow::Result<bool> {
    Ok(env.vm.string(env.field(e, k)? as i32).is_empty())
}

/// Its sound `k` on the trigger channel, if set.
fn sound(env: &mut RuleEnv, e: u32, k: usize) -> anyhow::Result<()> {
    if !text_empty(env, e, k)? {
        let sample = env.field(e, k)?;
        env.call(F_SOUND, &[ent(e), arg(CHAN_TRIGGER), [sample, 0, 0], arg(VOL_BASE), arg(ATTN_NORM)])?;
    }
    Ok(())
}

/// `func_calc_move(self.origin, <angles field>, self.speed, then)`: a
/// turn in place.
fn turn(env: &mut RuleEnv, e: u32, angles: usize, then: usize) -> anyhow::Result<()> {
    let args = [env.field_vector(e, ORIGIN)?, env.field_vector(e, angles)?, [env.field(e, SPEED)?, 0, 0], [env.function(then), 0, 0]];
    env.call(F_CALC_MOVE, &args)?;
    Ok(())
}

fn set_fn(env: &mut RuleEnv, e: u32, k: usize, f: usize) -> anyhow::Result<()> {
    let v = env.function(f);
    env.set_field(e, k, v)
}

macro_rules! rot_rule {
    ($rule:ident, $name:literal, $code:literal, $run:ident) => {
        pub(super) const $rule: Rule = Rule {
            function: $name,
            cvar: "sv_rust_func_door",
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

rot_rule!(FUNC_DOOR_ROTATING_HIT_TOP, "func_door_rotating_hit_top", 0x7f841abb823f027b, hit_top);
/// `func_door_rotating_hit_top`: open, its stop sound; back after its
/// `wait` unless it toggles.
fn hit_top(env: &mut RuleEnv, _: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    let e = me(env);
    sound(env, e, NOISE1)?;
    let e = me(env);
    env.set_field_float(e, STATE, TOP)?;
    if env.field_float(e, SPAWNFLAGS)? as i32 & TOGGLE != 0 {
        return done(env);
    }
    set_fn(env, e, THINK, F_GO_DOWN)?;
    let at = env.field_float(e, LTIME)? + env.field_float(e, WAIT)?;
    env.set_field_float(e, NEXTTHINK, at)?;
    done(env)
}

rot_rule!(FUNC_DOOR_ROTATING_HIT_BOTTOM, "func_door_rotating_hit_bottom", 0x60f4cac6fca2f5ed, hit_bottom);
/// `func_door_rotating_hit_bottom`: closed, its stop sound; a door that
/// opened the other way (`lip` 666) has its open angles turned back.
fn hit_bottom(env: &mut RuleEnv, _: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    let e = me(env);
    sound(env, e, NOISE1)?;
    let e = me(env);
    if env.field_float(e, LIP)? == REVERSED {
        // `'0 0 0' - pos2`: 0 - 0 is +0, not -0.
        let p = env.field_vec(e, POS2)?;
        env.set_field_vec(e, POS2, p.map(|c| 0.0 - c))?;
        env.set_field_float(e, LIP, 0.0)?;
    }
    env.set_field_float(e, STATE, BOTTOM)?;
    done(env)
}

rot_rule!(FUNC_DOOR_ROTATING_GO_DOWN, "func_door_rotating_go_down", 0x0b7d2025c442e5ab, go_down);
/// `func_door_rotating_go_down`: its moving sound, shootable again with
/// its health back if it had some, turning closed (`pos1`).
fn go_down(env: &mut RuleEnv, _: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    let e = me(env);
    sound(env, e, NOISE2)?;
    let e = me(env);
    if env.field_float(e, MAX_HEALTH)? != 0.0 {
        env.set_field_float(e, TAKEDAMAGE, DAMAGE_YES)?;
        let h = env.field(e, MAX_HEALTH)?;
        env.set_field(e, HEALTH, h)?;
    }
    env.set_field_float(e, STATE, DOWN)?;
    turn(env, e, POS1, F_HIT_BOTTOM)?;
    done(env)
}

rot_rule!(FUNC_DOOR_ROTATING_GO_UP, "func_door_rotating_go_up", 0x472df9f5836358d3, go_up);
/// `func_door_rotating_go_up`: nothing more while opening; open, its
/// wait starts again; else its moving sound, turning open (`pos2`),
/// using its targets as its opener (`enemy`) without its message.
fn go_up(env: &mut RuleEnv, _: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    let e = me(env);
    let state = env.field_float(e, STATE)?;
    if state == UP {
        return done(env);
    }
    if state == TOP {
        let at = env.field_float(e, LTIME)? + env.field_float(e, WAIT)?;
        env.set_field_float(e, NEXTTHINK, at)?;
        return done(env);
    }
    sound(env, e, NOISE2)?;
    let e = me(env);
    env.set_field_float(e, STATE, UP)?;
    turn(env, e, POS2, F_HIT_TOP)?;
    let e = me(env);
    let old = env.field(e, MESSAGE)?;
    let empty = env.string(S_EMPTY)[0];
    env.set_field(e, MESSAGE, empty)?;
    let by = env.field(e, ENEMY)?;
    env.set_global(G_ACTIVATOR, by);
    env.call(F_USE_TARGETS, &[])?;
    let e = me(env);
    env.set_field(e, MESSAGE, old)?;
    done(env)
}

rot_rule!(FUNC_DOOR_ROTATING_RESET, "func_door_rotating_reset", 0x200c4a89eead7c6d, reset);
/// `func_door_rotating_reset`: at a match's reset, closed and still.
fn reset(env: &mut RuleEnv, _: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    let e = me(env);
    let closed = env.field_vec(e, POS1)?;
    env.set_field_vec(e, ANGLES, closed)?;
    env.set_field_vec(e, AVELOCITY, [0.0; 3])?;
    env.set_field_float(e, STATE, BOTTOM)?;
    set_fn(env, e, THINK, F_NOTHING)?;
    done(env)
}

rot_rule!(FUNC_DOOR_ROTATING_INIT_STARTOPEN, "func_door_rotating_init_startopen", 0x16df49e1c4a4a11d, init_startopen);
/// `func_door_rotating_init_startopen`: one that starts open, its open
/// and closed angles swapped.
fn init_startopen(env: &mut RuleEnv, _: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    let e = me(env);
    let dir = env.field_vec(e, MOVEDIR)?;
    env.set_field_vec(e, ANGLES, dir)?;
    env.set_field_vec(e, POS2, [0.0; 3])?;
    env.set_field_vec(e, POS1, dir)?;
    done(env)
}

rot_rule!(SPAWNFUNC_FUNC_DOOR_ROTATING, "spawnfunc_func_door_rotating", 0xa917df4cbe4b8386, spawn);
/// `spawnfunc_func_door_rotating`: the doors' setup; turning about z
/// (x with spawn flag 64, y with 128, as the QuakeC sets `movedir`) by
/// its yaw (90 by default); its health kept; a mover brush (else
/// nothing more) of class `door_rotating`, used as a door, crushing
/// with spawn flag 8, blocked as a door; the medium sounds with
/// `sounds`; `speed` 50, `wait` 1 by default; closed at no angle, open
/// at its turn; opened at the start with `FUNC_DOOR_START_OPEN`; at the
/// bottom, shootable with health, touched as a door, linked to its
/// neighbours once spawned, reset by `func_door_rotating_reset`.
fn spawn(env: &mut RuleEnv, _: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    env.call(F_DOOR_INIT, &[])?;
    env.call(F_RM_HACK, &[])?;
    let e = me(env);
    let flags = env.field_float(e, SPAWNFLAGS)? as i32;
    let axis = if flags & 64 != 0 { [0.0, 0.0, 1.0] } else if flags & 128 != 0 { [1.0, 0.0, 0.0] } else { [0.0, 1.0, 0.0] };
    let mut angles = env.field_vec(e, ANGLES)?;
    if angles[1] == 0.0 {
        angles[1] = 90.0;
        env.set_field_vec(e, ANGLES, angles)?;
    }
    // `movedir * angles_y`: each component, so -0 where the axis is 0
    // and the angle below 0.
    env.set_field_vec(e, MOVEDIR, axis.map(|c: f32| c * angles[1]))?;
    env.set_field_vec(e, ANGLES, [0.0; 3])?;
    let h = env.field(e, HEALTH)?;
    env.set_field(e, MAX_HEALTH, h)?;
    if !Vm::truth(env.call(F_BRUSH_INIT, &[])?[0]) {
        return done(env);
    }
    let e = me(env);
    let class = env.string(S_CLASS)[0];
    env.set_field(e, CLASSNAME, class)?;
    set_fn(env, e, USE, F_DOOR_USE)?;
    if env.field_float(e, SPAWNFLAGS)? as i32 & 8 != 0 {
        env.set_field_float(e, DMG, 10000.0)?;
    }
    env.call(F_SQUISH, &[])?;
    let e = me(env);
    set_fn(env, e, BLOCKED, F_BLOCKED)?;
    if env.field_float(e, SOUNDS)? > 0.0 {
        let (s2, s1) = (env.string(S_MEDPLAT1)[0], env.string(S_MEDPLAT2)[0]);
        env.set_field(e, NOISE2, s2)?;
        env.set_field(e, NOISE1, s1)?;
    }
    for k in [NOISE1, NOISE2] {
        if !text_empty(env, e, k)? {
            let sample = env.field(e, k)?;
            env.call(F_PRECACHE, &[[sample, 0, 0]])?;
        }
    }
    let e = me(env);
    if env.field_float(e, SPEED)? == 0.0 {
        env.set_field_float(e, SPEED, 50.0)?;
    }
    if env.field_float(e, WAIT)? == 0.0 {
        env.set_field_float(e, WAIT, 1.0)?;
    }
    env.set_field_float(e, LIP, 0.0)?;
    env.set_field_vec(e, POS1, [0.0; 3])?;
    let dir = env.field_vec(e, MOVEDIR)?;
    env.set_field_vec(e, POS2, dir)?;
    if env.field_float(e, SPAWNFLAGS)? as i32 & START_OPEN != 0 {
        let f = env.function(F_STARTOPEN);
        env.call(F_INITIALIZE, &[ent(e), [f, 0, 0], arg(INITPRIO_SETLOCATION)])?;
    }
    let e = me(env);
    env.set_field_float(e, STATE, BOTTOM)?;
    if env.field_float(e, HEALTH)? != 0.0 {
        env.set_field_float(e, TAKEDAMAGE, DAMAGE_YES)?;
        set_fn(env, e, EVENT_DAMAGE, F_DAMAGE)?;
    }
    set_fn(env, e, TOUCH, F_TOUCH)?;
    let f = env.function(F_LINK);
    env.call(F_INITIALIZE, &[ent(e), [f, 0, 0], arg(INITPRIO_LINKDOORS)])?;
    let e = me(env);
    set_fn(env, e, RESET, F_RESET)?;
    done(env)
}
