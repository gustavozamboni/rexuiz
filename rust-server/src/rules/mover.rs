//! Buttons and platforms at play (`func_button_*`, `func_plat_*`,
//! `server/func.qc`): pressed, touched, shot, moving, at an end, reset;
//! a platform's trigger and crushing. Switched by `sv_rust_func_mover`.
//!
//! As in `door.rs`, the `self` global is set as the QuakeC sets it, and
//! read again after a call where the QuakeC reads it again.

use super::{arg, ent};
use crate::vm::{Rule, RuleEnv, RuleRun};

const FIELDS: &[&str] = &[
    "state",
    "think",
    "nextthink",
    "ltime",
    "wait",
    "enemy",
    "pos1",
    "pos2",
    "angles",
    "speed",
    "frame",
    "health",
    "max_health",
    "takedamage",
    "noise",
    "noise1",
    "spawnflags",
    "use",
    "velocity",
    "movedir",
    "iscreature",
    "owner",
    "delay",
    "dmg",
    "deadflag",
    "origin",
    "mins",
    "maxs",
    "nottargeted",
    "targetname",
    "touch",
    "movetype",
    "solid",
    "existsonlyfor",
    "absmin",
    "absmax",
    "size",
];
const STATE: usize = 0;
const THINK: usize = 1;
const NEXTTHINK: usize = 2;
const LTIME: usize = 3;
const WAIT: usize = 4;
const ENEMY: usize = 5;
const POS1: usize = 6;
const POS2: usize = 7;
const ANGLES: usize = 8;
const SPEED: usize = 9;
const FRAME: usize = 10;
const HEALTH: usize = 11;
const MAX_HEALTH: usize = 12;
const TAKEDAMAGE: usize = 13;
const NOISE: usize = 14;
const NOISE1: usize = 15;
const SPAWNFLAGS: usize = 16;
const USE: usize = 17;
const VELOCITY: usize = 18;
const MOVEDIR: usize = 19;
const ISCREATURE: usize = 20;
const OWNER: usize = 21;
const DELAY: usize = 22;
const DMG: usize = 23;
const DEADFLAG: usize = 24;
const ORIGIN: usize = 25;
const MINS: usize = 26;
const MAXS: usize = 27;
const NOTTARGETED: usize = 28;
const TARGETNAME: usize = 29;
const TOUCH: usize = 30;
const MOVETYPE: usize = 31;
const SOLID: usize = 32;
const EXISTSONLYFOR: usize = 33;
const ABSMIN: usize = 34;
const ABSMAX: usize = 35;
const SIZE: usize = 36;

const GLOBALS: &[&str] = &["self", "other", "activator", "time"];
const G_SELF: usize = 0;
const G_OTHER: usize = 1;
const G_ACTIVATOR: usize = 2;
const G_TIME: usize = 3;

const CALLS: &[&str] = &[
    "vm_sound",
    "func_calc_move",
    "trigger_use_targets",
    "func_button_wait",
    "func_button_done",
    "func_button_return",
    "func_button_fire",
    "func_plat_hit_top",
    "func_plat_hit_bottom",
    "func_plat_go_down",
    "func_plat_go_up",
    "func_plat_center_touch",
    "func_plat_use",
    "func_plat_trigger_use",
    "damage",
    "backtrace",
    "setorigin",
    "sound_stop",
    "stdproc_nothing",
    "spawn",
    "setsize",
];
const F_SOUND: usize = 0;
const F_CALC_MOVE: usize = 1;
const F_USE_TARGETS: usize = 2;
const F_BUTTON_WAIT: usize = 3;
const F_BUTTON_DONE: usize = 4;
const F_BUTTON_RETURN: usize = 5;
const F_BUTTON_FIRE: usize = 6;
const F_PLAT_HIT_TOP: usize = 7;
const F_PLAT_HIT_BOTTOM: usize = 8;
const F_PLAT_GO_DOWN: usize = 9;
const F_PLAT_GO_UP: usize = 10;
const F_PLAT_CENTER_TOUCH: usize = 11;
const F_PLAT_USE: usize = 12;
const F_PLAT_TRIGGER_USE: usize = 13;
const F_DAMAGE: usize = 14;
const F_BACKTRACE: usize = 15;
const F_SETORIGIN: usize = 16;
const F_SOUND_STOP: usize = 17;
const F_NOTHING: usize = 18;
const F_SPAWN: usize = 19;
const F_SETSIZE: usize = 20;

const STRINGS: &[&str] = &["func_plat_crush: bad self.state\n", "func_plat_use: not in up state"];
const S_BAD_STATE: usize = 0;
const S_NOT_UP: usize = 1;

/// `FUNC_STATE_*` (`server/func.qh`), for the buttons.
const TOP: f32 = 0.0;
const BOTTOM: f32 = 1.0;
const UP: f32 = 2.0;
const DOWN: f32 = 3.0;
/// The platforms' own states (`server/func.qc` writes the numbers):
/// 1 at the top, 2 at the bottom, 3 going down, 4 going up.
const PLAT_TOP: f32 = 1.0;
const PLAT_BOTTOM: f32 = 2.0;
const PLAT_DOWN: f32 = 3.0;
const PLAT_UP: f32 = 4.0;
/// `PLAT_LOW_TRIGGER`, `PLAT_REVERSIBLE` (`server/func.qc`); the crush
/// flag (4) that kills whatever is in the way.
const LOW_TRIGGER: i32 = 1;
const REVERSIBLE: i32 = 16;
const CRUSH_KILLS: i32 = 4;
/// `CHAN_TRIGGER`, `VOL_BASE`, `ATTN_NORM` (`client-server/sound.qh`),
/// `DAMAGE_YES` (`server/damage.qh`), `DEATH_HURTTRIGGER`
/// (`client-server/death.qh`), `VM_MOVETYPE_NONE`, `VM_SOLID_TRIGGER`
/// (`server/vm.qh`).
const CHAN_TRIGGER: f32 = 3.0;
const VOL_BASE: f32 = 0.7;
const ATTN_NORM: f32 = 0.5;
const DAMAGE_YES: f32 = 1.0;
const DEATH_HURTTRIGGER: f32 = 10003.0;
const MOVETYPE_NONE: f32 = 0.0;
const SOLID_TRIGGER: f32 = 1.0;

fn done(env: &RuleEnv) -> anyhow::Result<Option<[u32; 3]>> {
    Ok(Some([env.vm.globals[0]; 3]))
}

fn flags(env: &RuleEnv, e: u32) -> anyhow::Result<i32> {
    Ok(env.field_float(e, SPAWNFLAGS)? as i32)
}

fn me(env: &RuleEnv) -> u32 {
    env.global(G_SELF)
}

/// `sound(e, CHAN_TRIGGER, <noise field>, VOL_BASE, ATTN_NORM)`.
fn sound(env: &mut RuleEnv, e: u32, k: usize) -> anyhow::Result<()> {
    let sample = env.field(e, k)?;
    env.call(F_SOUND, &[ent(e), arg(CHAN_TRIGGER), [sample, 0, 0], arg(VOL_BASE), arg(ATTN_NORM)])?;
    Ok(())
}

/// `func_calc_move(<pos field>, self.angles, self.speed, then)`.
fn calc_move(env: &mut RuleEnv, e: u32, pos: usize, then: usize) -> anyhow::Result<()> {
    let args = [env.field_vector(e, pos)?, env.field_vector(e, ANGLES)?, [env.field(e, SPEED)?, 0, 0], [env.function(then), 0, 0]];
    env.call(F_CALC_MOVE, &args)?;
    Ok(())
}

fn set_think(env: &mut RuleEnv, e: u32, think: usize) -> anyhow::Result<()> {
    let f = env.function(think);
    env.set_field(e, THINK, f)
}

/// `ENTITY_CENTER(e)` (`server/entity.qh`).
fn center(env: &RuleEnv, e: u32) -> anyhow::Result<[u32; 3]> {
    let (o, lo, hi) = (env.field_vec(e, ORIGIN)?, env.field_vec(e, MINS)?, env.field_vec(e, MAXS)?);
    let c: [f32; 3] = std::array::from_fn(|i| o[i] + (lo[i] + hi[i]) * 0.5);
    Ok(c.map(f32::to_bits))
}

macro_rules! mover_rule {
    ($rule:ident, $name:literal, $code:literal, $parms:expr, $run:ident) => {
        pub(super) const $rule: Rule = Rule {
            function: $name,
            cvar: "sv_rust_func_mover",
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

mover_rule!(FUNC_BUTTON_WAIT, "func_button_wait", 0x5f6d1ad66ecfeb02, &[], button_wait);
/// `func_button_wait`: pressed in, the button waits `wait` seconds (its
/// mover clock `ltime`) before `func_button_return`, uses its targets
/// as the one who pressed it (`enemy`, as `activator`) and shows its
/// pressed textures (`frame` 1).
fn button_wait(env: &mut RuleEnv, _: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    let e = me(env);
    env.set_field_float(e, STATE, TOP)?;
    let at = env.field_float(e, LTIME)? + env.field_float(e, WAIT)?;
    env.set_field_float(e, NEXTTHINK, at)?;
    set_think(env, e, F_BUTTON_RETURN)?;
    let by = env.field(e, ENEMY)?;
    env.set_global(G_ACTIVATOR, by);
    env.call(F_USE_TARGETS, &[])?;
    let e = me(env);
    env.set_field_float(e, FRAME, 1.0)?;
    done(env)
}

mover_rule!(FUNC_BUTTON_DONE, "func_button_done", 0x7ccce5f493e9480d, &[], button_done);
/// `func_button_done`: back out, at the bottom.
fn button_done(env: &mut RuleEnv, _: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    let e = me(env);
    env.set_field_float(e, STATE, BOTTOM)?;
    done(env)
}

mover_rule!(FUNC_BUTTON_RETURN, "func_button_return", 0xe321686591a86303, &[], button_return);
/// `func_button_return`: out again to `pos1` (`func_button_done` at the
/// end), its normal textures, shootable again if it has health.
fn button_return(env: &mut RuleEnv, _: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    let e = me(env);
    env.set_field_float(e, STATE, DOWN)?;
    calc_move(env, e, POS1, F_BUTTON_DONE)?;
    let e = me(env);
    env.set_field_float(e, FRAME, 0.0)?;
    if env.field_true(e, HEALTH)? {
        env.set_field_float(e, TAKEDAMAGE, DAMAGE_YES)?;
    }
    done(env)
}

mover_rule!(FUNC_BUTTON_FIRE, "func_button_fire", 0x1642f77e16bc676c, &[], button_fire);
/// `func_button_fire`: its health back and not shootable meanwhile;
/// nothing more going in; pressed in, its `wait` starts again; else its
/// sound (`noise`) and in to `pos2` (`func_button_wait` there).
fn button_fire(env: &mut RuleEnv, _: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    let e = me(env);
    let h = env.field(e, MAX_HEALTH)?;
    env.set_field(e, HEALTH, h)?;
    env.set_field_float(e, TAKEDAMAGE, 0.0)?;
    let state = env.field_float(e, STATE)?;
    if state == UP {
        return done(env);
    }
    if state == TOP {
        if env.field_float(e, WAIT)? > 0.0 {
            let at = env.field_float(e, LTIME)? + env.field_float(e, WAIT)?;
            env.set_field_float(e, NEXTTHINK, at)?;
        }
        return done(env);
    }
    if !env.vm.string(env.field(e, NOISE)? as i32).is_empty() {
        sound(env, e, NOISE)?;
    }
    env.set_field_float(e, STATE, UP)?;
    calc_move(env, e, POS2, F_BUTTON_WAIT)?;
    done(env)
}

mover_rule!(FUNC_BUTTON_RESET, "func_button_reset", 0xd18eb806857531ed, &[], button_reset);
/// `func_button_reset`: at a match's reset, out at `pos1`, still, its
/// normal textures and health, shootable if it has some.
fn button_reset(env: &mut RuleEnv, _: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    let e = me(env);
    let h = env.field(e, MAX_HEALTH)?;
    env.set_field(e, HEALTH, h)?;
    let at = env.field_vector(e, POS1)?;
    env.call(F_SETORIGIN, &[ent(e), at])?;
    let e = me(env);
    env.set_field_float(e, FRAME, 0.0)?;
    env.set_field_float(e, STATE, BOTTOM)?;
    env.set_field_vec(e, VELOCITY, [0.0; 3])?;
    set_think(env, e, F_NOTHING)?;
    if env.field_true(e, HEALTH)? {
        env.set_field_float(e, TAKEDAMAGE, DAMAGE_YES)?;
    }
    done(env)
}

mover_rule!(FUNC_BUTTON_USE, "func_button_use", 0xca5c46449fdad4c9, &[], button_use);
/// `func_button_use`: pressed by `activator`.
fn button_use(env: &mut RuleEnv, _: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    let e = me(env);
    let by = env.global(G_ACTIVATOR);
    env.set_field(e, ENEMY, by)?;
    env.call(F_BUTTON_FIRE, &[])?;
    done(env)
}

mover_rule!(FUNC_BUTTON_TOUCH, "func_button_touch", 0x7147c7a681982f80, &[], button_touch);
/// `func_button_touch`: pressed by a creature (`other`) not moving away
/// from it (its velocity against the button's `movedir`), or by its
/// owner (a projectile's shooter).
fn button_touch(env: &mut RuleEnv, _: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    let e = me(env);
    let other = env.global(G_OTHER);
    if other == 0 || !env.field_true(other, ISCREATURE)? {
        return done(env);
    }
    let (v, d) = (env.field_vec(other, VELOCITY)?, env.field_vec(e, MOVEDIR)?);
    // `other.velocity * self.movedir`, as the VM's `MUL_V` sums it.
    if v[0] * d[0] + v[1] * d[1] + v[2] * d[2] < 0.0 {
        return done(env);
    }
    env.set_field(e, ENEMY, other)?;
    let owner = env.field(other, OWNER)?;
    if owner != 0 {
        env.set_field(e, ENEMY, owner)?;
    }
    env.call(F_BUTTON_FIRE, &[])?;
    done(env)
}

mover_rule!(FUNC_BUTTON_DAMAGE, "func_button_damage", 0x1479195fb9b813f7, &[1, 1, 1, 1, 3, 3], button_damage);
/// `func_button_damage(inflictor, attacker, damage, ...)`: shot to 0 or
/// below, pressed by the attacker.
fn button_damage(env: &mut RuleEnv, a: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    let e = me(env);
    let health = env.field_float(e, HEALTH)? - f32::from_bits(a[2][0]);
    env.set_field_float(e, HEALTH, health)?;
    if health <= 0.0 {
        env.set_field(e, ENEMY, a[1][0])?;
        env.call(F_BUTTON_FIRE, &[])?;
    }
    done(env)
}

mover_rule!(FUNC_PLAT_SPAWN_INSIDE_TRIGGER, "func_plat_spawn_inside_trigger", 0xd3b896150b931f3a, &[], plat_spawn_inside_trigger);
/// `func_plat_spawn_inside_trigger`: the platform's trigger
/// (`func_plat_center_touch`), its `enemy`: its box less 25 units on
/// each side, from 8 units above its top down by its travel and 8 more
/// (only 8 high with `PLAT_LOW_TRIGGER`); 1 unit wide at its centre on
/// a side 50 units long or less.
fn plat_spawn_inside_trigger(env: &mut RuleEnv, _: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    let trigger = env.call(F_SPAWN, &[])?[0];
    let e = me(env);
    let touch = env.function(F_PLAT_CENTER_TOUCH);
    env.set_field(trigger, TOUCH, touch)?;
    env.set_field_float(trigger, MOVETYPE, MOVETYPE_NONE)?;
    env.set_field_float(trigger, SOLID, SOLID_TRIGGER)?;
    env.set_field(trigger, ENEMY, e)?;
    let only = env.field(e, EXISTSONLYFOR)?;
    env.set_field(trigger, EXISTSONLYFOR, only)?;
    let (lo, hi) = (env.field_vec(e, ABSMIN)?, env.field_vec(e, ABSMAX)?);
    let mut tmin = [lo[0] + 25.0, lo[1] + 25.0, lo[2] + 0.0];
    let mut tmax = [hi[0] - 25.0, hi[1] - 25.0, hi[2] - -8.0];
    let (p1, p2) = (env.field_vec(e, POS1)?, env.field_vec(e, POS2)?);
    tmin[2] = tmax[2] - (p1[2] - p2[2] + 8.0);
    if flags(env, e)? & LOW_TRIGGER != 0 {
        tmax[2] = tmin[2] + 8.0;
    }
    let (size, mins, maxs) = (env.field_vec(e, SIZE)?, env.field_vec(e, MINS)?, env.field_vec(e, MAXS)?);
    for i in 0..2 {
        if size[i] <= 50.0 {
            tmin[i] = (mins[i] + maxs[i]) / 2.0;
            tmax[i] = tmin[i] + 1.0;
        }
    }
    env.set_field(e, ENEMY, trigger)?;
    env.call(F_SETSIZE, &[ent(trigger), tmin.map(f32::to_bits), tmax.map(f32::to_bits)])?;
    done(env)
}

mover_rule!(FUNC_PLAT_HIT_TOP, "func_plat_hit_top", 0xc43d454b03799dba, &[], plat_hit_top);
/// `func_plat_hit_top`: its stop sound, and down 3 s later.
fn plat_hit_top(env: &mut RuleEnv, _: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    let e = me(env);
    sound(env, e, NOISE1)?;
    let e = me(env);
    env.set_field_float(e, STATE, PLAT_TOP)?;
    set_think(env, e, F_PLAT_GO_DOWN)?;
    let at = env.field_float(e, LTIME)? + 3.0;
    env.set_field_float(e, NEXTTHINK, at)?;
    done(env)
}

mover_rule!(FUNC_PLAT_HIT_BOTTOM, "func_plat_hit_bottom", 0xa1fe4afc67aa4432, &[], plat_hit_bottom);
/// `func_plat_hit_bottom`: its stop sound, at the bottom.
fn plat_hit_bottom(env: &mut RuleEnv, _: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    let e = me(env);
    sound(env, e, NOISE1)?;
    let e = me(env);
    env.set_field_float(e, STATE, PLAT_BOTTOM)?;
    done(env)
}

mover_rule!(FUNC_PLAT_GO_DOWN, "func_plat_go_down", 0x837abca605afe928, &[], plat_go_down);
/// `func_plat_go_down`: its move sound, down to `pos2`.
fn plat_go_down(env: &mut RuleEnv, _: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    let e = me(env);
    sound(env, e, NOISE)?;
    let e = me(env);
    env.set_field_float(e, STATE, PLAT_DOWN)?;
    calc_move(env, e, POS2, F_PLAT_HIT_BOTTOM)?;
    done(env)
}

mover_rule!(FUNC_PLAT_GO_UP, "func_plat_go_up", 0x504c6fbd1463b6e7, &[], plat_go_up);
/// `func_plat_go_up`: its move sound, up to `pos1`.
fn plat_go_up(env: &mut RuleEnv, _: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    let e = me(env);
    sound(env, e, NOISE)?;
    let e = me(env);
    env.set_field_float(e, STATE, PLAT_UP)?;
    calc_move(env, e, POS1, F_PLAT_HIT_TOP)?;
    done(env)
}

mover_rule!(FUNC_PLAT_CENTER_TOUCH, "func_plat_center_touch", 0x14bcf2541e21ebc5, &[], plat_center_touch);
/// `func_plat_center_touch`, `self` the platform's trigger: a living
/// creature on a platform at the bottom starts it up once the trigger's
/// `wait` is past (a reversible one's first touch sets it to `delay`
/// seconds from now); at the top, it stays a second more. `self` is
/// left on the platform, as the QuakeC leaves it.
fn plat_center_touch(env: &mut RuleEnv, _: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    let trig = me(env);
    let other = env.global(G_OTHER);
    if !env.field_true(other, ISCREATURE)? || env.field_float(other, HEALTH)? <= 0.0 {
        return done(env);
    }
    let plat = env.field(trig, ENEMY)?;
    env.set_global(G_SELF, plat);
    let state = env.field_float(plat, STATE)?;
    if state == PLAT_BOTTOM {
        let time = env.global_float(G_TIME);
        if env.field_float(trig, WAIT)? < 0.0 {
            let at = time + env.field_float(plat, DELAY)?;
            env.set_field_float(trig, WAIT, at)?;
        } else if time > env.field_float(trig, WAIT)? {
            env.call(F_PLAT_GO_UP, &[])?;
        }
    } else if state == PLAT_TOP {
        let at = env.field_float(plat, LTIME)? + 1.0;
        env.set_field_float(plat, NEXTTHINK, at)?;
    }
    done(env)
}

mover_rule!(FUNC_PLAT_TRIGGER_USE, "func_plat_trigger_use", 0x72edab2134388b69, &[], plat_trigger_use);
/// `func_plat_trigger_use`: a platform at rest up (or going up) goes
/// down, unless already set going (a `think`, not reversible); a
/// reversible one's trigger waits again (`wait` -1).
fn plat_trigger_use(env: &mut RuleEnv, _: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    let e = me(env);
    let f = flags(env, e)?;
    let state = env.field_float(e, STATE)?;
    if (env.field(e, THINK)? != 0 && f & REVERSIBLE == 0) || (state != PLAT_UP && state != PLAT_TOP) {
        return done(env);
    }
    let trigger = env.field(e, ENEMY)?;
    if f & REVERSIBLE != 0 && trigger != 0 {
        env.set_field_float(trigger, WAIT, -1.0)?;
    }
    env.call(F_PLAT_GO_DOWN, &[])?;
    done(env)
}

mover_rule!(FUNC_PLAT_CRUSH, "func_plat_crush", 0x575577c89811bff3, &[], plat_crush);
/// `func_plat_crush`, `other` in the way: with spawn flag 4 it dies
/// (10000 at its origin); else a platform that hurts (`dmg`) hurts it
/// (10000 to the dead) at its centre, then goes back the other way (a
/// backtrace if it was not moving).
fn plat_crush(env: &mut RuleEnv, _: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    let e = me(env);
    let other = env.global(G_OTHER);
    let hurtable = env.field_float(other, TAKEDAMAGE)? != 0.0;
    if flags(env, e)? & CRUSH_KILLS != 0 && hurtable {
        let at = env.field_vector(other, ORIGIN)?;
        env.call(F_DAMAGE, &[ent(other), ent(e), ent(e), arg(10000.0), arg(DEATH_HURTTRIGGER), at, [0; 3]])?;
        return done(env);
    }
    if env.field_true(e, DMG)? && hurtable {
        let amount = if env.field_float(other, DEADFLAG)? != 0.0 { 10000.0 } else { env.field_float(e, DMG)? };
        let at = center(env, other)?;
        env.call(F_DAMAGE, &[ent(other), ent(e), ent(e), arg(amount), arg(DEATH_HURTTRIGGER), at, [0; 3]])?;
    }
    let e = me(env);
    let state = env.field_float(e, STATE)?;
    if state == PLAT_UP {
        env.call(F_PLAT_GO_DOWN, &[])?;
    } else if state == PLAT_DOWN {
        env.call(F_PLAT_GO_UP, &[])?;
    } else {
        let text = env.string(S_BAD_STATE);
        env.call(F_BACKTRACE, &[text])?;
    }
    done(env)
}

mover_rule!(FUNC_PLAT_USE, "func_plat_use", 0xe1e5f04d0625ea0d, &[], plat_use);
/// `func_plat_use`: a targeted platform, used once (its `use` then does
/// nothing), goes down from the top (a backtrace if not up).
fn plat_use(env: &mut RuleEnv, _: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    let e = me(env);
    let nothing = env.function(F_NOTHING);
    env.set_field(e, USE, nothing)?;
    if env.field_float(e, STATE)? != PLAT_UP {
        let text = env.string(S_NOT_UP);
        env.call(F_BACKTRACE, &[text])?;
        return done(env);
    }
    env.call(F_PLAT_GO_DOWN, &[])?;
    done(env)
}

mover_rule!(FUNC_PLAT_RESET, "func_plat_reset", 0x4bd488a0c95e7287, &[], plat_reset);
/// `func_plat_reset`: at a match's reset, a targeted, not reversible
/// platform waits at the top for its use (`func_plat_use`); the others
/// rest at the bottom (`func_plat_trigger_use`); its trigger ready
/// (`wait` 0), still, no think, its sound stopped.
fn plat_reset(env: &mut RuleEnv, _: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    let e = me(env);
    let targeted = !env.field_true(e, NOTTARGETED)? && !env.vm.string(env.field(e, TARGETNAME)? as i32).is_empty();
    let (pos, state, use_) = if targeted && flags(env, e)? & REVERSIBLE == 0 { (POS1, PLAT_UP, F_PLAT_USE) } else { (POS2, PLAT_BOTTOM, F_PLAT_TRIGGER_USE) };
    let at = env.field_vector(e, pos)?;
    env.call(F_SETORIGIN, &[ent(e), at])?;
    let e = me(env);
    env.set_field_float(e, STATE, state)?;
    let f = env.function(use_);
    env.set_field(e, USE, f)?;
    let trigger = env.field(e, ENEMY)?;
    if trigger != 0 {
        env.set_field_float(trigger, WAIT, 0.0)?;
    }
    env.set_field_vec(e, VELOCITY, [0.0; 3])?;
    set_think(env, e, F_NOTHING)?;
    env.set_field_float(e, NEXTTHINK, 0.0)?;
    env.call(F_SOUND_STOP, &[ent(e), arg(CHAN_TRIGGER)])?;
    done(env)
}
