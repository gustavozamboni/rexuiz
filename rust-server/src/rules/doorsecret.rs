//! Secret doors (`func_door_secret_*`, `func_secret_*`,
//! `spawnfunc_func_door_secret`, `server/func.qc`): Quake's sliding
//! walls, which move back, then aside, wait and return. Switched by
//! `sv_rust_func_door`.

use super::{arg, ent};
use crate::vm::{Rule, RuleEnv, RuleRun, Vm};

const FIELDS: &[&str] = &[
    "health",
    "bot_attack",
    "origin",
    "oldorigin",
    "message",
    "velocity",
    "noise1",
    "noise2",
    "noise3",
    "nextthink",
    "ltime",
    "spawnflags",
    "mangle",
    "t_width",
    "t_length",
    "size",
    "dest1",
    "dest2",
    "angles",
    "speed",
    "think",
    "wait",
    "takedamage",
    "attack_finished_single",
    "iscreature",
    "dmg",
    "classname",
    "effects",
    "touch",
    "blocked",
    "use",
    "event_damage",
    "nottargeted",
    "targetname",
    "reset",
];
const HEALTH: usize = 0;
const BOT_ATTACK: usize = 1;
const ORIGIN: usize = 2;
const OLDORIGIN: usize = 3;
const MESSAGE: usize = 4;
const VELOCITY: usize = 5;
const NOISE1: usize = 6;
const NOISE2: usize = 7;
const NOISE3: usize = 8;
const NEXTTHINK: usize = 9;
const LTIME: usize = 10;
const SPAWNFLAGS: usize = 11;
const MANGLE: usize = 12;
const T_WIDTH: usize = 13;
const T_LENGTH: usize = 14;
const SIZE: usize = 15;
const DEST1: usize = 16;
const DEST2: usize = 17;
const ANGLES: usize = 18;
const SPEED: usize = 19;
const THINK: usize = 20;
const WAIT: usize = 21;
const TAKEDAMAGE: usize = 22;
const ATTACK_FINISHED: usize = 23;
const ISCREATURE: usize = 24;
const DMG: usize = 25;
const CLASSNAME: usize = 26;
const EFFECTS: usize = 27;
const TOUCH: usize = 28;
const BLOCKED: usize = 29;
const USE: usize = 30;
const EVENT_DAMAGE: usize = 31;
const NOTTARGETED: usize = 32;
const TARGETNAME: usize = 33;
const RESET: usize = 34;

const GLOBALS: &[&str] = &["self", "other", "time", "sys_ticrate", "v_forward", "v_right", "v_up"];
const G_SELF: usize = 0;
const G_OTHER: usize = 1;
const G_TIME: usize = 2;
const G_TICRATE: usize = 3;
const G_FORWARD: usize = 4;
const G_RIGHT: usize = 5;
const G_UP: usize = 6;

const CALLS: &[&str] = &[
    "vm_sound",
    "func_calc_move",
    "trigger_use_targets",
    "makevectors",
    "func_door_secret_move1",
    "func_door_secret_move2",
    "func_door_secret_move3",
    "func_door_secret_move4",
    "func_door_secret_move5",
    "func_door_secret_move6",
    "func_door_secret_done",
    "func_door_secret_use",
    "print_to_spec",
    "clienttype",
    "sound_play2",
    "setorigin",
    "stdproc_nothing",
    "func_moving_brush_init",
    "func_secret_touch",
    "func_secret_blocked",
    "func_door_secret_event_damage",
    "func_secret_reset",
];
const F_SOUND: usize = 0;
const F_CALC_MOVE: usize = 1;
const F_USE_TARGETS: usize = 2;
const F_MAKEVECTORS: usize = 3;
const F_MOVE1: usize = 4;
const F_MOVE2: usize = 5;
const F_MOVE3: usize = 6;
const F_MOVE4: usize = 7;
const F_MOVE5: usize = 8;
const F_MOVE6: usize = 9;
const F_DONE: usize = 10;
const F_USE: usize = 11;
const F_PRINT_TO_SPEC: usize = 12;
const F_CLIENTTYPE: usize = 13;
const F_PLAY2: usize = 14;
const F_SETORIGIN: usize = 15;
const F_NOTHING: usize = 16;
const F_BRUSH_INIT: usize = 17;
const F_TOUCH: usize = 18;
const F_BLOCKED: usize = 19;
const F_EVENT_DAMAGE: usize = 20;
const F_RESET: usize = 21;

const STRINGS: &[&str] = &["", "misc/talk.wav", "door"];
const S_EMPTY: usize = 0;
const S_TALK: usize = 1;
const S_DOOR: usize = 2;

/// `SECRET_OPEN_ONCE`, `SECRET_1ST_LEFT`, `SECRET_1ST_DOWN`,
/// `SECRET_YES_SHOOT` (`server/func.qc`); `CHAN_TRIGGER`, `VOL_BASE`,
/// `ATTN_NORM` (`client-server/sound.qh`); `DAMAGE_YES`; `PRINT_CENTER`
/// (0), `VM_CLIENTTYPE_REAL` (1), `VM_EF_LOWPRECISION`.
const OPEN_ONCE: i32 = 1;
const FIRST_LEFT: i32 = 2;
const FIRST_DOWN: i32 = 4;
const YES_SHOOT: i32 = 16;
const CHAN_TRIGGER: f32 = 3.0;
const VOL_BASE: f32 = 0.7;
const ATTN_NORM: f32 = 0.5;
const DAMAGE_YES: f32 = 1.0;
const PRINT_CENTER: f32 = 0.0;
const CLIENTTYPE_REAL: f32 = 1.0;
const EF_LOWPRECISION: i32 = 4194304;
/// A shootable secret door's health, reset each time.
const SHOOT_HEALTH: f32 = 10000.0;

fn done(env: &RuleEnv) -> anyhow::Result<Option<[u32; 3]>> {
    Ok(Some([env.vm.globals[0]; 3]))
}

fn me(env: &RuleEnv) -> u32 {
    env.global(G_SELF)
}

fn flags(env: &RuleEnv, e: u32) -> anyhow::Result<i32> {
    Ok(env.field_float(e, SPAWNFLAGS)? as i32)
}

/// Its sound `k` on the trigger channel, if set.
fn sound(env: &mut RuleEnv, k: usize) -> anyhow::Result<()> {
    let e = me(env);
    if !env.vm.string(env.field(e, k)? as i32).is_empty() {
        let sample = env.field(e, k)?;
        env.call(F_SOUND, &[ent(e), arg(CHAN_TRIGGER), [sample, 0, 0], arg(VOL_BASE), arg(ATTN_NORM)])?;
    }
    Ok(())
}

/// `func_calc_move(<dest field>, self.angles, self.speed, then)`.
fn slide(env: &mut RuleEnv, dest: usize, then: usize) -> anyhow::Result<()> {
    let e = me(env);
    let args = [env.field_vector(e, dest)?, env.field_vector(e, ANGLES)?, [env.field(e, SPEED)?, 0, 0], [env.function(then), 0, 0]];
    env.call(F_CALC_MOVE, &args)?;
    Ok(())
}

/// A pause on its clock, then `then`.
fn pause(env: &mut RuleEnv, seconds: f32, then: usize) -> anyhow::Result<()> {
    let e = me(env);
    let at = env.field_float(e, LTIME)? + seconds;
    env.set_field_float(e, NEXTTHINK, at)?;
    let f = env.function(then);
    env.set_field(e, THINK, f)
}

fn shootable(env: &mut RuleEnv, e: u32) -> anyhow::Result<()> {
    env.set_field_float(e, HEALTH, SHOOT_HEALTH)?;
    env.set_field_float(e, TAKEDAMAGE, DAMAGE_YES)
}

/// `a * b` of two vectors (`MUL_V`), summed in the VM's order.
fn dot(a: [f32; 3], b: [f32; 3]) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

macro_rules! secret_rule {
    ($rule:ident, $name:literal, $code:literal, $parms:expr, $run:ident) => {
        pub(super) const $rule: Rule = Rule {
            function: $name,
            cvar: "sv_rust_func_door",
            code: $code,
            parms: $parms,
            returns: 0,
            fields: FIELDS,
            globals: GLOBALS,
            calls: CALLS,
            strings: STRINGS,
            run: RuleRun::Acts($run),
        };
    };
}

secret_rule!(FUNC_DOOR_SECRET_USE, "func_door_secret_use", 0xd2786de6c5f1fa13, &[], secret_use);
/// `func_door_secret_use`: healed (and a bot target); not while away
/// from its place (`oldorigin`). Its targets used without its message,
/// its sound, then after a tick it moves back (its width, or down with
/// `SECRET_1ST_DOWN`; to the left with `SECRET_1ST_LEFT`) along its
/// `mangle`'s axes, `t_width` and `t_length` measured once from its
/// size along them.
fn secret_use(env: &mut RuleEnv, _: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    let e = me(env);
    env.set_field_float(e, HEALTH, SHOOT_HEALTH)?;
    env.set_field_float(e, BOT_ATTACK, 1.0)?;
    if env.field_vec(e, ORIGIN)? != env.field_vec(e, OLDORIGIN)? {
        return done(env);
    }
    let saved = env.field(e, MESSAGE)?;
    let empty = env.string(S_EMPTY)[0];
    env.set_field(e, MESSAGE, empty)?;
    env.call(F_USE_TARGETS, &[])?;
    let e = me(env);
    env.set_field(e, MESSAGE, saved)?;
    env.set_field_vec(e, VELOCITY, [0.0; 3])?;
    sound(env, NOISE1)?;
    let e = me(env);
    let at = env.field_float(e, LTIME)? + env.global_float(G_TICRATE);
    env.set_field_float(e, NEXTTHINK, at)?;
    let f = flags(env, e)?;
    // 1 or -1.
    let side = 1.0 - (f & FIRST_LEFT) as f32;
    let mangle = env.field_vector(e, MANGLE)?;
    env.call(F_MAKEVECTORS, &[mangle])?;
    let e = me(env);
    let (forward, right, up) = (env.global_vec(G_FORWARD), env.global_vec(G_RIGHT), env.global_vec(G_UP));
    let size = env.field_vec(e, SIZE)?;
    if env.field_float(e, T_WIDTH)? == 0.0 {
        let w = if f & FIRST_DOWN != 0 { dot(up, size) } else { dot(right, size) };
        env.set_field_float(e, T_WIDTH, w.abs())?;
    }
    if env.field_float(e, T_LENGTH)? == 0.0 {
        env.set_field_float(e, T_LENGTH, dot(forward, size).abs())?;
    }
    let (o, width, length) = (env.field_vec(e, ORIGIN)?, env.field_float(e, T_WIDTH)?, env.field_float(e, T_LENGTH)?);
    let dest1: [f32; 3] = if f & FIRST_DOWN != 0 {
        std::array::from_fn(|i| o[i] - up[i] * width)
    } else {
        let by = width * side;
        std::array::from_fn(|i| o[i] + right[i] * by)
    };
    env.set_field_vec(e, DEST1, dest1)?;
    env.set_field_vec(e, DEST2, std::array::from_fn(|i| dest1[i] + forward[i] * length))?;
    slide(env, DEST1, F_MOVE1)?;
    sound(env, NOISE2)?;
    done(env)
}

secret_rule!(FUNC_DOOR_SECRET_MOVE1, "func_door_secret_move1", 0xa6975979b14aa3f5, &[], move1);
/// `func_door_secret_move1`: back; a second, then aside.
fn move1(env: &mut RuleEnv, _: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    pause(env, 1.0, F_MOVE2)?;
    sound(env, NOISE3)?;
    done(env)
}

secret_rule!(FUNC_DOOR_SECRET_MOVE2, "func_door_secret_move2", 0xdc0f2eb3806d1ca7, &[], move2);
/// `func_door_secret_move2`: aside to `dest2`.
fn move2(env: &mut RuleEnv, _: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    sound(env, NOISE2)?;
    slide(env, DEST2, F_MOVE3)?;
    done(env)
}

secret_rule!(FUNC_DOOR_SECRET_MOVE3, "func_door_secret_move3", 0xb91b7cff6a5ef15f, &[], move3);
/// `func_door_secret_move3`: open; back after its `wait` unless it
/// opens once.
fn move3(env: &mut RuleEnv, _: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    sound(env, NOISE3)?;
    let e = me(env);
    if flags(env, e)? & OPEN_ONCE == 0 {
        let wait = env.field_float(e, WAIT)?;
        pause(env, wait, F_MOVE4)?;
    }
    done(env)
}

secret_rule!(FUNC_DOOR_SECRET_MOVE4, "func_door_secret_move4", 0x297dc907a2934e5a, &[], move4);
/// `func_door_secret_move4`: aside back to `dest1`.
fn move4(env: &mut RuleEnv, _: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    sound(env, NOISE2)?;
    slide(env, DEST1, F_MOVE5)?;
    done(env)
}

secret_rule!(FUNC_DOOR_SECRET_MOVE5, "func_door_secret_move5", 0x7894dac8a1f07d79, &[], move5);
/// `func_door_secret_move5`: a second, then forward.
fn move5(env: &mut RuleEnv, _: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    pause(env, 1.0, F_MOVE6)?;
    sound(env, NOISE3)?;
    done(env)
}

secret_rule!(FUNC_DOOR_SECRET_MOVE6, "func_door_secret_move6", 0x345f89dba547c536, &[], move6);
/// `func_door_secret_move6`: forward to its place (`oldorigin`).
fn move6(env: &mut RuleEnv, _: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    sound(env, NOISE2)?;
    slide(env, OLDORIGIN, F_DONE)?;
    done(env)
}

secret_rule!(FUNC_DOOR_SECRET_DONE, "func_door_secret_done", 0x2863accc3ddfbd39, &[], secret_done);
/// `func_door_secret_done`: closed, shootable again with
/// `SECRET_YES_SHOOT`.
fn secret_done(env: &mut RuleEnv, _: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    let e = me(env);
    if flags(env, e)? & YES_SHOOT != 0 {
        shootable(env, e)?;
    }
    sound(env, NOISE3)?;
    done(env)
}

secret_rule!(FUNC_SECRET_BLOCKED, "func_secret_blocked", 0x63f6a4d74502e932, &[], secret_blocked);
/// `func_secret_blocked`: at most each half second, nothing more (its
/// time noted).
fn secret_blocked(env: &mut RuleEnv, _: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    let e = me(env);
    let time = env.global_float(G_TIME);
    if time < env.field_float(e, ATTACK_FINISHED)? {
        return done(env);
    }
    env.set_field_float(e, ATTACK_FINISHED, time + 0.5)?;
    done(env)
}

secret_rule!(FUNC_SECRET_TOUCH, "func_secret_touch", 0x9d48973622f50968, &[], secret_touch);
/// `func_secret_touch`: a creature touching it, at most every 2 s, gets
/// its message centred (and the talk sound, a real player).
fn secret_touch(env: &mut RuleEnv, _: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    let (e, other) = (me(env), env.global(G_OTHER));
    if !env.field_true(other, ISCREATURE)? {
        return done(env);
    }
    let time = env.global_float(G_TIME);
    if env.field_float(e, ATTACK_FINISHED)? > time {
        return done(env);
    }
    env.set_field_float(e, ATTACK_FINISHED, time + 2.0)?;
    let message = env.field(e, MESSAGE)?;
    if Vm::truth(message) {
        let empty = env.string(S_EMPTY);
        env.call(F_PRINT_TO_SPEC, &[ent(other), arg(PRINT_CENTER), [message, 0, 0], empty, empty, empty])?;
        if f32::from_bits(env.call(F_CLIENTTYPE, &[ent(other)])?[0]) == CLIENTTYPE_REAL {
            let talk = env.string(S_TALK);
            env.call(F_PLAY2, &[ent(other), talk])?;
        }
    }
    done(env)
}

secret_rule!(FUNC_SECRET_RESET, "func_secret_reset", 0x5f3350eb82f4edf3, &[], secret_reset);
/// `func_secret_reset`: back in its place, still, shootable with
/// `SECRET_YES_SHOOT`.
fn secret_reset(env: &mut RuleEnv, _: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    let e = me(env);
    if flags(env, e)? & YES_SHOOT != 0 {
        shootable(env, e)?;
    }
    let at = env.field_vector(e, OLDORIGIN)?;
    env.call(F_SETORIGIN, &[ent(e), at])?;
    let e = me(env);
    let f = env.function(F_NOTHING);
    env.set_field(e, THINK, f)?;
    done(env)
}

secret_rule!(FUNC_DOOR_SECRET_EVENT_DAMAGE, "func_door_secret_event_damage", 0x1ad0acab460c13ce, &[1, 1, 1, 1, 3, 3], secret_event_damage);
/// `func_door_secret_event_damage`: shot, it opens.
fn secret_event_damage(env: &mut RuleEnv, _: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    env.call(F_USE, &[])?;
    done(env)
}

secret_rule!(SPAWNFUNC_FUNC_DOOR_SECRET, "spawnfunc_func_door_secret", 0xa4fa1f680ff68920, &[], spawn_secret);
/// `spawnfunc_func_door_secret`: squishing by 2 by default, its angles
/// kept in `mangle`, of class `door`; a mover brush (else nothing more),
/// rounded on the wire, touched, blocked and used as a secret door,
/// `speed` 50; one nothing targets is shootable (10000 health); its
/// place kept (`oldorigin`), `wait` 5 by default, reset.
fn spawn_secret(env: &mut RuleEnv, _: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    let e = me(env);
    if env.field_float(e, DMG)? == 0.0 {
        env.set_field_float(e, DMG, 2.0)?;
    }
    let angles = env.field_vec(e, ANGLES)?;
    env.set_field_vec(e, MANGLE, angles)?;
    env.set_field_vec(e, ANGLES, [0.0; 3])?;
    let class = env.string(S_DOOR)[0];
    env.set_field(e, CLASSNAME, class)?;
    if !Vm::truth(env.call(F_BRUSH_INIT, &[])?[0]) {
        return done(env);
    }
    let e = me(env);
    let effects = env.field_float(e, EFFECTS)? as i32 | EF_LOWPRECISION;
    env.set_field_float(e, EFFECTS, effects as f32)?;
    for (k, f) in [(TOUCH, F_TOUCH), (BLOCKED, F_BLOCKED)] {
        let v = env.function(f);
        env.set_field(e, k, v)?;
    }
    env.set_field_float(e, SPEED, 50.0)?;
    let v = env.function(F_USE);
    env.set_field(e, USE, v)?;
    let targeted = !env.field_true(e, NOTTARGETED)? && !env.vm.string(env.field(e, TARGETNAME)? as i32).is_empty();
    if !targeted {
        let f = flags(env, e)? | YES_SHOOT;
        env.set_field_float(e, SPAWNFLAGS, f as f32)?;
    }
    if flags(env, e)? & YES_SHOOT != 0 {
        shootable(env, e)?;
        let v = env.function(F_EVENT_DAMAGE);
        env.set_field(e, EVENT_DAMAGE, v)?;
    }
    let o = env.field_vec(e, ORIGIN)?;
    env.set_field_vec(e, OLDORIGIN, o)?;
    if env.field_float(e, WAIT)? == 0.0 {
        env.set_field_float(e, WAIT, 5.0)?;
    }
    let v = env.function(F_RESET);
    env.set_field(e, RESET, v)?;
    env.call(F_RESET, &[])?;
    done(env)
}
