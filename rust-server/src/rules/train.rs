//! Trains (`func_train_*`, `spawnfunc_func_train`, `server/func.qc`):
//! brushes riding a chain of `path_corner`s, waiting at each. Switched
//! by `sv_rust_func_mover`.

use super::{arg, ent, vec3};
use crate::vm::{Rule, RuleEnv, RuleRun, Vm};

const FIELDS: &[&str] = &[
    "think",
    "nextthink",
    "ltime",
    "wait",
    "noise",
    "targetname",
    "target",
    "speed",
    "origin",
    "mins",
    "angles",
    "use",
    "effects",
    "dmg",
    "dmgtime",
    "dmgtime2",
];
const THINK: usize = 0;
const NEXTTHINK: usize = 1;
const LTIME: usize = 2;
const WAIT: usize = 3;
const NOISE: usize = 4;
const TARGETNAME: usize = 5;
const TARGET: usize = 6;
const SPEED: usize = 7;
const ORIGIN: usize = 8;
const MINS: usize = 9;
const ANGLES: usize = 10;
const USE: usize = 11;
const EFFECTS: usize = 12;
const DMG: usize = 13;
const DMGTIME: usize = 14;
const DMGTIME2: usize = 15;

const GLOBALS: &[&str] = &[
    "self",
    "time",
    "MSG_BROADCAST",
    "sv_gameplayfix_trainnomins",
    "sv_gameplayfix_trainnowait",
    "sv_gameplayfix_trainnoangles",
    "func_train_init_done",
];
const G_SELF: usize = 0;
const G_TIME: usize = 1;
const G_MSG_BROADCAST: usize = 2;
const G_NOMINS: usize = 3;
const G_NOWAIT: usize = 4;
const G_NOANGLES: usize = 5;
const G_INIT_DONE: usize = 6;

const CALLS: &[&str] = &[
    "func_train_next",
    "func_train_wait",
    "sound_stop_to",
    "find",
    "print",
    "teleport_origin_set",
    "func_calc_move",
    "stdproc_nothing",
    "vm_sound",
    "setorigin",
    "cvar",
    "precache_sound",
    "vm_objerror",
    "func_moving_brush_init",
    "entity_initialize",
    "func_train_find",
    "func_generic_squish_setup",
];
const F_NEXT: usize = 0;
const F_WAIT: usize = 1;
const F_SOUND_STOP_TO: usize = 2;
const F_FIND: usize = 3;
const F_PRINT: usize = 4;
const F_TELEPORT_ORIGIN_SET: usize = 5;
const F_CALC_MOVE: usize = 6;
const F_NOTHING: usize = 7;
const F_SOUND: usize = 8;
const F_SETORIGIN: usize = 9;
const F_CVAR: usize = 10;
const F_PRECACHE: usize = 11;
const F_OBJERROR: usize = 12;
const F_BRUSH_INIT: usize = 13;
const F_INITIALIZE: usize = 14;
const F_FIND_START: usize = 15;
const F_SQUISH: usize = 16;

const STRINGS: &[&str] = &[
    "func_train_next: no next target",
    "func_train_find: no init target\n",
    "func_train_find: no next target\n",
    "",
    "sv_gameplayfix_trainnomins",
    "sv_gameplayfix_trainnowait",
    "sv_gameplayfix_trainnoangles",
    "func_train without a target",
];
const S_NO_NEXT: usize = 0;
const S_NO_INIT: usize = 1;
const S_NO_NEXT_FIND: usize = 2;
const S_EMPTY: usize = 3;
const S_NOMINS: usize = 4;
const S_NO_TARGET: usize = 7;

/// `CHAN_TRIGGER`, `VOL_BASE`, `ATTN_IDLE` (`client-server/sound.qh`),
/// `VM_EF_LOWPRECISION` (`client-server/vm.qh`), `INITPRIO_SETLOCATION`
/// (`server/entity.qh`).
const CHAN_TRIGGER: f32 = 3.0;
const VOL_BASE: f32 = 0.7;
const ATTN_IDLE: f32 = 2.0;
const EF_LOWPRECISION: i32 = 4194304;
const INITPRIO_SETLOCATION: f32 = 6.0;

fn done(env: &RuleEnv) -> anyhow::Result<Option<[u32; 3]>> {
    Ok(Some([env.vm.globals[0]; 3]))
}

fn me(env: &RuleEnv) -> u32 {
    env.global(G_SELF)
}

fn text_empty(env: &RuleEnv, e: u32, k: usize) -> anyhow::Result<bool> {
    Ok(env.vm.string(env.field(e, k)? as i32).is_empty())
}

fn print(env: &mut RuleEnv, s: usize) -> anyhow::Result<()> {
    let text = env.string(s);
    env.call(F_PRINT, &[text])?;
    Ok(())
}

/// `find(world, <field>, value)`, the field named by `k`.
fn find_by(env: &mut RuleEnv, k: usize, value: u32) -> anyhow::Result<u32> {
    let field = env.field_ofs(k);
    Ok(env.call(F_FIND, &[[0; 3], [field, 0, 0], [value, 0, 0]])?[0])
}

/// Where the train stands at corner `targ`: the corner's origin, less
/// the train's `mins` (its corner, as Quake placed them) unless
/// `sv_gameplayfix_trainnomins`.
fn stop(env: &RuleEnv, train: u32, targ: u32) -> anyhow::Result<[f32; 3]> {
    let o = env.field_vec(targ, ORIGIN)?;
    let lo = if env.global_true(G_NOMINS) { [0.0; 3] } else { env.field_vec(train, MINS)? };
    Ok(std::array::from_fn(|i| o[i] - lo[i]))
}

/// The angles at corner `targ`: none with `sv_gameplayfix_trainnoangles`.
fn angles(env: &RuleEnv, targ: u32) -> anyhow::Result<[u32; 3]> {
    if env.global_true(G_NOANGLES) { Ok([0.0f32.to_bits(); 3]) } else { env.field_vector(targ, ANGLES) }
}

macro_rules! train_rule {
    ($rule:ident, $name:literal, $code:literal, $run:ident) => {
        pub(super) const $rule: Rule = Rule {
            function: $name,
            cvar: "sv_rust_func_mover",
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

train_rule!(FUNC_TRAIN_WAIT, "func_train_wait", 0x5058149d15eae99b, train_wait);
/// `func_train_wait`: at a corner, on again after its `wait`; its sound
/// stopped (unreliably: it starts again soon).
fn train_wait(env: &mut RuleEnv, _: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    let e = me(env);
    let next = env.function(F_NEXT);
    env.set_field(e, THINK, next)?;
    let at = env.field_float(e, LTIME)? + env.field_float(e, WAIT)?;
    env.set_field_float(e, NEXTTHINK, at)?;
    if !text_empty(env, e, NOISE)? {
        let to = env.global(G_MSG_BROADCAST);
        env.call(F_SOUND_STOP_TO, &[[to, 0, 0], ent(e), arg(CHAN_TRIGGER)])?;
    }
    done(env)
}

train_rule!(FUNC_TRAIN_NEXT, "func_train_next", 0x6337ea7dd8c4671b, train_next);
/// `func_train_next`: on to the next corner (its `target`), waiting
/// there its `wait` (0.1 by default; below 0, stopping there: until used
/// again if it is targeted, else going on), at the corner's `speed` or
/// its own (100 if both are below 0). A speed below 0 jumps there
/// (`teleport_origin_set`) and on. Its moving sound. A chain's end is
/// printed.
fn train_next(env: &mut RuleEnv, _: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    let e = me(env);
    let target = env.field(e, TARGET)?;
    let targ = find_by(env, TARGETNAME, target)?;
    let e = me(env);
    let next = env.field(targ, TARGET)?;
    env.set_field(e, TARGET, next)?;
    if text_empty(env, e, TARGET)? {
        print(env, S_NO_NEXT)?;
        return done(env);
    }
    let wait = env.field(targ, WAIT)?;
    env.set_field(e, WAIT, wait)?;
    if env.field_float(e, WAIT)? == 0.0 {
        env.set_field_float(e, WAIT, 0.1)?;
    }
    let (corner, own) = (env.field_float(targ, SPEED)?, env.field_float(e, SPEED)?);
    let speed = if corner < 0.0 && own < 0.0 {
        100.0
    } else if corner != 0.0 {
        corner
    } else {
        own
    };
    let dest = stop(env, e, targ)?;
    if speed < 0.0 {
        env.call(F_TELEPORT_ORIGIN_SET, &[ent(e), vec3(dest), arg(0.0)])?;
        env.call(F_NEXT, &[])?;
        return done(env);
    }
    let then = if env.field_float(e, WAIT)? < 0.0 {
        if !text_empty(env, e, TARGETNAME)? && !env.global_true(G_NOWAIT) { F_NOTHING } else { F_NEXT }
    } else {
        F_WAIT
    };
    let (angles, then) = (angles(env, targ)?, env.function(then));
    env.call(F_CALC_MOVE, &[vec3(dest), angles, arg(speed), [then, 0, 0]])?;
    let e = me(env);
    if !text_empty(env, e, NOISE)? {
        let noise = env.field(e, NOISE)?;
        env.call(F_SOUND, &[ent(e), arg(CHAN_TRIGGER), [noise, 0, 0], arg(VOL_BASE), arg(ATTN_IDLE)])?;
    }
    done(env)
}

train_rule!(FUNC_TRAIN_FIND, "func_train_find", 0xe9bc2ce3add39506, train_find);
/// `func_train_find`, once the map is spawned: the train put at its
/// first corner (with its angles) and heading for the next; started by
/// its use if something targets it (unless
/// `sv_gameplayfix_trainnowait`), else a second later and untargeted. A
/// missing corner is printed.
fn train_find(env: &mut RuleEnv, _: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    let e = me(env);
    let target = env.field(e, TARGET)?;
    let targ = find_by(env, TARGETNAME, target)?;
    let e = me(env);
    if targ == 0 || text_empty(env, e, TARGET)? {
        print(env, S_NO_INIT)?;
        return done(env);
    }
    let next = env.field(targ, TARGET)?;
    env.set_field(e, TARGET, next)?;
    let at = stop(env, e, targ)?;
    env.call(F_SETORIGIN, &[ent(e), vec3(at)])?;
    let e = me(env);
    let a = angles(env, targ)?;
    env.set_field_vec(e, ANGLES, a.map(f32::from_bits))?;
    if text_empty(env, e, TARGET)? {
        print(env, S_NO_NEXT_FIND)?;
        return done(env);
    }
    let targeted = !text_empty(env, e, TARGETNAME)? && {
        let name = env.field(e, TARGETNAME)?;
        find_by(env, TARGET, name)? != 0
    } && !env.global_true(G_NOWAIT);
    let e = me(env);
    if targeted {
        let f = env.function(F_NEXT);
        env.set_field(e, USE, f)?;
    } else {
        let empty = env.string(S_EMPTY)[0];
        env.set_field(e, TARGETNAME, empty)?;
        let at = env.field_float(e, LTIME)? + 1.0;
        env.set_field_float(e, NEXTTHINK, at)?;
        let f = env.function(F_NEXT);
        env.set_field(e, THINK, f)?;
    }
    done(env)
}

train_rule!(SPAWNFUNC_FUNC_TRAIN, "spawnfunc_func_train", 0x9ca581ad8329c87f, spawn_train);
/// `spawnfunc_func_train`: the first reads the trains' settings
/// (`sv_gameplayfix_trainnomins`, `_trainnowait`, `_trainnoangles`); its
/// sound loaded; aborted without a target; `speed` 100 by default; a
/// mover brush (else nothing more), rounded on the wire, put on its path
/// once the map is spawned (`func_train_find`); squishing what blocks
/// it, every 0.25 s by default.
fn spawn_train(env: &mut RuleEnv, _: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    if !env.global_true(G_INIT_DONE) {
        for k in 0..3 {
            let name = env.string(S_NOMINS + k);
            let v = env.call(F_CVAR, &[name])?[0];
            env.set_global(G_NOMINS + k, v);
        }
        env.set_global_float(G_INIT_DONE, 1.0);
    }
    let e = me(env);
    if !text_empty(env, e, NOISE)? {
        let noise = env.field(e, NOISE)?;
        env.call(F_PRECACHE, &[[noise, 0, 0]])?;
    }
    let e = me(env);
    if text_empty(env, e, TARGET)? {
        let text = env.string(S_NO_TARGET);
        env.call(F_OBJERROR, &[text])?;
        return done(env);
    }
    if env.field_float(e, SPEED)? == 0.0 {
        env.set_field_float(e, SPEED, 100.0)?;
    }
    if !Vm::truth(env.call(F_BRUSH_INIT, &[])?[0]) {
        return done(env);
    }
    let e = me(env);
    let effects = env.field_float(e, EFFECTS)? as i32 | EF_LOWPRECISION;
    env.set_field_float(e, EFFECTS, effects as f32)?;
    let find = env.function(F_FIND_START);
    env.call(F_INITIALIZE, &[ent(e), [find, 0, 0], arg(INITPRIO_SETLOCATION)])?;
    env.call(F_SQUISH, &[])?;
    let e = me(env);
    if env.field_float(e, DMG)? != 0.0 && env.field_float(e, DMGTIME)? == 0.0 {
        env.set_field_float(e, DMGTIME, 0.25)?;
    }
    let now = env.global(G_TIME);
    env.set_field(e, DMGTIME2, now)?;
    done(env)
}
