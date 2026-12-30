//! Doors at play (`func_door_*`, `server/func.qc`): touched, used,
//! fired, shot, going up and down, reaching the top or bottom, blocked.
//! Switched by `sv_rust_func_door`.
//!
//! The QuakeC moves `self` from door to door and back; these rules set
//! the `self` global the same way around each call, and read it again
//! after a call where the QuakeC reads it again.

use super::{arg, ent};
use crate::vm::{Rule, RuleEnv, RuleRun};

/// The fields, globals, calls and strings all the door rules share
/// (listed whole by each: an older program lacking one leaves them all
/// to the QuakeC).
const FIELDS: &[&str] = &[
    "owner",
    "enemy",
    "spawnflags",
    "state",
    "classname",
    "noise1",
    "noise2",
    "wait",
    "think",
    "nextthink",
    "ltime",
    "pos1",
    "pos2",
    "angles",
    "speed",
    "max_health",
    "takedamage",
    "health",
    "message",
    "pusher",
    "dmg",
    "deadflag",
    "origin",
    "mins",
    "maxs",
    "iscreature",
    "items",
    "attack_finished_single",
    "trigger_reverse",
    "lip",
];
const OWNER: usize = 0;
const ENEMY: usize = 1;
const SPAWNFLAGS: usize = 2;
const STATE: usize = 3;
const CLASSNAME: usize = 4;
const NOISE1: usize = 5;
const NOISE2: usize = 6;
const WAIT: usize = 7;
const THINK: usize = 8;
const NEXTTHINK: usize = 9;
const LTIME: usize = 10;
const POS1: usize = 11;
const POS2: usize = 12;
const ANGLES: usize = 13;
const SPEED: usize = 14;
const MAX_HEALTH: usize = 15;
const TAKEDAMAGE: usize = 16;
const HEALTH: usize = 17;
const MESSAGE: usize = 18;
const PUSHER: usize = 19;
const DMG: usize = 20;
const DEADFLAG: usize = 21;
const ORIGIN: usize = 22;
const MINS: usize = 23;
const MAXS: usize = 24;
const ISCREATURE: usize = 25;
const ITEMS: usize = 26;
const ATTACK_FINISHED: usize = 27;
const TRIGGER_REVERSE: usize = 28;
const LIP: usize = 29;

const GLOBALS: &[&str] = &["self", "other", "activator", "time"];
const G_SELF: usize = 0;
const G_OTHER: usize = 1;
const G_ACTIVATOR: usize = 2;
const G_TIME: usize = 3;

const CALLS: &[&str] = &[
    "vm_sound",
    "waypoint_relink_door",
    "func_calc_move",
    "func_door_hit_top",
    "func_door_hit_bottom",
    "func_door_go_up",
    "func_door_go_down",
    "func_door_rotating_go_up",
    "func_door_rotating_go_down",
    "trigger_use_targets",
    "backtrace",
    "damage",
    "item_key_apply",
    "func_door_use",
    "func_door_fire",
    "print_to_spec",
    "clienttype",
    "sound_play2",
    "print",
];
const F_SOUND: usize = 0;
const F_RELINK: usize = 1;
const F_CALC_MOVE: usize = 2;
const F_HIT_TOP: usize = 3;
const F_HIT_BOTTOM: usize = 4;
const F_GO_UP: usize = 5;
const F_GO_DOWN: usize = 6;
const F_ROT_GO_UP: usize = 7;
const F_ROT_GO_DOWN: usize = 8;
const F_USE_TARGETS: usize = 9;
const F_BACKTRACE: usize = 10;
const F_DAMAGE: usize = 11;
const F_KEY_APPLY: usize = 12;
const F_USE: usize = 13;
const F_FIRE: usize = 14;
const F_PRINT_TO_SPEC: usize = 15;
const F_CLIENTTYPE: usize = 16;
const F_SOUND_PLAY2: usize = 17;
const F_PRINT: usize = 18;

const STRINGS: &[&str] = &["door", "", "func_door_fire: self.owner != self", "player", "misc/talk.wav", "door without owner\n"];
const S_DOOR: usize = 0;
const S_EMPTY: usize = 1;
const S_NOT_OWNER: usize = 2;
const S_PLAYER: usize = 3;
const S_TALK: usize = 4;
const S_NO_OWNER: usize = 5;

/// `FUNC_STATE_*` (`server/func.qh`).
const TOP: f32 = 0.0;
const BOTTOM: f32 = 1.0;
const UP: f32 = 2.0;
const DOWN: f32 = 3.0;
/// `FUNC_DOOR_TOGGLE`, `FUNC_DOOR_PLAYER_ONLY`,
/// `FUNC_DOOR_NO_RELINK_WAYPOINTS` (`server/func.qc`); the rotating
/// doors' `BIDIR` (2) and `BIDIR_IN_DOWN` (8) spawn flags.
const TOGGLE: i32 = 32;
const PLAYER_ONLY: i32 = 128;
const NO_RELINK_WAYPOINTS: i32 = 65536;
const BIDIR: i32 = 2;
const BIDIR_IN_DOWN: i32 = 8;
/// The `lip` a rotating door keeps while it opens the other way.
const REVERSED: f32 = 666.0;
/// `CHAN_TRIGGER`, `VOL_BASE`, `ATTN_NORM` (`client-server/sound.qh`),
/// `DAMAGE_YES` (`server/damage.qh`), `DEATH_HURTTRIGGER`
/// (`client-server/death.qh`), `PRINT_CENTER`
/// (`client-server/print.qh`), `VM_CLIENTTYPE_REAL` (`server/vm.qh`).
const CHAN_TRIGGER: f32 = 3.0;
const VOL_BASE: f32 = 0.7;
const ATTN_NORM: f32 = 0.5;
const DAMAGE_YES: f32 = 1.0;
const DEATH_HURTTRIGGER: f32 = 10003.0;
const PRINT_CENTER: f32 = 0.0;
const CLIENTTYPE_REAL: f32 = 1.0;

fn done(env: &RuleEnv) -> anyhow::Result<Option<[u32; 3]>> {
    Ok(Some([env.vm.globals[0]; 3]))
}

fn flags(env: &RuleEnv, e: u32) -> anyhow::Result<i32> {
    Ok(env.field_float(e, SPAWNFLAGS)? as i32)
}

fn text_empty(env: &RuleEnv, e: u32, k: usize) -> anyhow::Result<bool> {
    Ok(env.vm.string(env.field(e, k)? as i32).is_empty())
}

fn is_text(env: &RuleEnv, e: u32, k: usize, s: usize) -> anyhow::Result<bool> {
    Ok(env.vm.string(env.field(e, k)? as i32) == env.vm.string(env.string(s)[0] as i32))
}

/// `sound(e, CHAN_TRIGGER, <noise field>, VOL_BASE, ATTN_NORM)` when the
/// noise is set.
fn noise(env: &mut RuleEnv, e: u32, k: usize) -> anyhow::Result<()> {
    if !text_empty(env, e, k)? {
        let sample = env.field(e, k)?;
        env.call(F_SOUND, &[ent(e), arg(CHAN_TRIGGER), [sample, 0, 0], arg(VOL_BASE), arg(ATTN_NORM)])?;
    }
    Ok(())
}

/// Calls `call` with `self` set to `e`, then `self` put back.
fn call_as(env: &mut RuleEnv, e: u32, call: usize) -> anyhow::Result<()> {
    let before = env.global(G_SELF);
    env.set_global(G_SELF, e);
    env.call(call, &[])?;
    env.set_global(G_SELF, before);
    Ok(())
}

/// At an end (`func_door_hit_top`, `func_door_hit_bottom`): a toggled
/// door, or one that stays (`wait` below 0), relinks the bots'
/// waypoints at both its places, unless a multivibrator drives it.
fn relinks(env: &mut RuleEnv, me: u32) -> anyhow::Result<bool> {
    let f = flags(env, me)?;
    if (f & TOGGLE != 0 || env.field_float(me, WAIT)? < 0.0) && f & NO_RELINK_WAYPOINTS == 0 {
        for pos in [POS1, POS2] {
            let at = env.field_vector(me, pos)?;
            env.call(F_RELINK, &[ent(me), at])?;
        }
        return Ok(true);
    }
    Ok(false)
}

macro_rules! door_rule {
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

door_rule!(FUNC_DOOR_HIT_TOP, "func_door_hit_top", 0x6a10e4e0d4d71845, &[], hit_top);
/// `func_door_hit_top`: at the top, its stop sound (`noise1`); a door
/// that stays relinks the waypoints, the others come down `wait` seconds
/// later (`ltime`, the mover's clock).
fn hit_top(env: &mut RuleEnv, _: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    let me = env.global(G_SELF);
    noise(env, me, NOISE1)?;
    env.set_field_float(me, STATE, TOP)?;
    if relinks(env, me)? {
        return done(env);
    }
    let down = if is_text(env, me, CLASSNAME, S_DOOR)? { F_GO_DOWN } else { F_ROT_GO_DOWN };
    let think = env.function(down);
    env.set_field(me, THINK, think)?;
    let at = env.field_float(me, LTIME)? + env.field_float(me, WAIT)?;
    env.set_field_float(me, NEXTTHINK, at)?;
    done(env)
}

door_rule!(FUNC_DOOR_HIT_BOTTOM, "func_door_hit_bottom", 0xf681e7430d122d2c, &[], hit_bottom);
/// `func_door_hit_bottom`: at the bottom, its stop sound; a door that
/// stays relinks the waypoints.
fn hit_bottom(env: &mut RuleEnv, _: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    let me = env.global(G_SELF);
    noise(env, me, NOISE1)?;
    env.set_field_float(me, STATE, BOTTOM)?;
    relinks(env, me)?;
    done(env)
}

door_rule!(FUNC_DOOR_GO_DOWN, "func_door_go_down", 0x1289d444a9b189d0, &[], go_down);
/// `func_door_go_down`: its move sound (`noise2`), shootable again with
/// its health back when it has some, then to `pos1`
/// (`func_calc_move`, `func_door_hit_bottom` at the end).
fn go_down(env: &mut RuleEnv, _: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    let me = env.global(G_SELF);
    noise(env, me, NOISE2)?;
    if env.field_true(me, MAX_HEALTH)? {
        env.set_field_float(me, TAKEDAMAGE, DAMAGE_YES)?;
        let h = env.field(me, MAX_HEALTH)?;
        env.set_field(me, HEALTH, h)?;
    }
    env.set_field_float(me, STATE, DOWN)?;
    let me = env.global(G_SELF);
    let args = [env.field_vector(me, POS1)?, env.field_vector(me, ANGLES)?, [env.field(me, SPEED)?, 0, 0], [env.function(F_HIT_BOTTOM), 0, 0]];
    env.call(F_CALC_MOVE, &args)?;
    done(env)
}

door_rule!(FUNC_DOOR_GO_UP, "func_door_go_up", 0xa55903718df808ce, &[], go_up);
/// `func_door_go_up`: nothing while going up; at the top, its `wait`
/// starts again; else its move sound, to `pos2` (`func_door_hit_top` at
/// the end), and its targets used by the one who pushed it (`pusher`,
/// as `activator`), its `message` hidden meanwhile; `pusher` cleared.
fn go_up(env: &mut RuleEnv, _: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    let me = env.global(G_SELF);
    let state = env.field_float(me, STATE)?;
    if state == UP {
        return done(env);
    }
    if state == TOP {
        if env.field_float(me, WAIT)? > 0.0 {
            let at = env.field_float(me, LTIME)? + env.field_float(me, WAIT)?;
            env.set_field_float(me, NEXTTHINK, at)?;
        }
        return done(env);
    }
    noise(env, me, NOISE2)?;
    env.set_field_float(me, STATE, UP)?;
    let args = [env.field_vector(me, POS2)?, env.field_vector(me, ANGLES)?, [env.field(me, SPEED)?, 0, 0], [env.function(F_HIT_TOP), 0, 0]];
    env.call(F_CALC_MOVE, &args)?;
    let me = env.global(G_SELF);
    let message = env.field(me, MESSAGE)?;
    env.set_field(me, MESSAGE, env.string(S_EMPTY)[0])?;
    let pusher = env.field(me, PUSHER)?;
    env.set_global(G_ACTIVATOR, pusher);
    env.call(F_USE_TARGETS, &[])?;
    let me = env.global(G_SELF);
    env.set_field(me, PUSHER, 0)?;
    env.set_field(me, MESSAGE, message)?;
    done(env)
}

door_rule!(FUNC_DOOR_FIRE, "func_door_fire", 0x09ec04d5b50836f9, &[], fire);
/// `func_door_fire`, `self` the first door of a chain (its own `owner`,
/// else a backtrace and nothing): a toggled door going up or at the top
/// sends the whole chain down; else each door of the chain goes up. A
/// rotating door (`classname` not `door`) with `BIDIR` opens the other
/// way when `other` asks (`trigger_reverse`) from the bottom, its `pos2`
/// turned and `lip` 666 kept; with `BIDIR_IN_DOWN` too, one closing
/// is not opened again from the wrong side.
fn fire(env: &mut RuleEnv, _: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    let oself = env.global(G_SELF);
    if env.field(oself, OWNER)? != oself {
        let text = env.string(S_NOT_OWNER);
        env.call(F_BACKTRACE, &[text])?;
        return done(env);
    }
    let state = env.field_float(oself, STATE)?;
    let toggle_down = flags(env, oself)? & TOGGLE != 0 && (state == UP || state == TOP);
    let starte = oself;
    let mut me = oself;
    loop {
        let door = is_text(env, me, CLASSNAME, S_DOOR)?;
        if toggle_down {
            env.call(if door { F_GO_DOWN } else { F_ROT_GO_DOWN }, &[])?;
        } else if door {
            env.call(F_GO_UP, &[])?;
        } else {
            let other = env.global(G_OTHER);
            let reverse = env.field_float(other, TRIGGER_REVERSE)?;
            if flags(env, me)? & BIDIR != 0 && reverse != 0.0 && env.field_float(me, LIP)? != REVERSED && env.field_float(me, STATE)? == BOTTOM {
                env.set_field_float(me, LIP, REVERSED)?;
                let p = env.field_vec(me, POS2)?;
                env.set_field_vec(me, POS2, p.map(|x| 0.0 - x))?;
            }
            let f = flags(env, me)?;
            let lip = env.field_float(me, LIP)?;
            let wrong_side = (lip == REVERSED && reverse == 0.0) || (lip != REVERSED && reverse != 0.0);
            if !(f & BIDIR != 0 && f & BIDIR_IN_DOWN != 0 && env.field_float(me, STATE)? == DOWN && wrong_side) {
                env.call(F_ROT_GO_UP, &[])?;
            }
        }
        // `self = self.enemy`, the global read as the QuakeC reads it.
        me = env.field(env.global(G_SELF), ENEMY)?;
        env.set_global(G_SELF, me);
        if me == starte || me == 0 {
            break;
        }
    }
    env.set_global(G_SELF, oself);
    done(env)
}

door_rule!(FUNC_DOOR_USE, "func_door_use", 0x5d7482a7886a5ecd, &[], door_use);
/// `func_door_use`: the user (`activator`) kept as `pusher`, then its
/// chain fired from its first door (`owner`); one without prints so.
fn door_use(env: &mut RuleEnv, _: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    let me = env.global(G_SELF);
    let activator = env.global(G_ACTIVATOR);
    env.set_field(me, PUSHER, activator)?;
    let owner = env.field(me, OWNER)?;
    if owner != 0 {
        call_as(env, owner, F_FIRE)?;
    } else {
        let text = env.string(S_NO_OWNER);
        env.call(F_PRINT, &[text])?;
    }
    done(env)
}

door_rule!(FUNC_DOOR_TRIGGER_TOUCH, "func_door_trigger_touch", 0x0087e7b9c8742df3, &[], trigger_touch);
/// `func_door_trigger_touch`, `self` a door's touch field: a creature
/// (`other`; only a player with `FUNC_DOOR_PLAYER_ONLY`) holding the
/// keys its door needs (`item_key_apply`) uses the door (its `owner`),
/// as `activator`.
fn trigger_touch(env: &mut RuleEnv, _: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    let me = env.global(G_SELF);
    let other = env.global(G_OTHER);
    if !env.field_true(other, ISCREATURE)? {
        return done(env);
    }
    let door = env.field(me, OWNER)?;
    if flags(env, door)? & PLAYER_ONLY != 0 && !is_text(env, other, CLASSNAME, S_PLAYER)? {
        return done(env);
    }
    if env.field_true(door, ITEMS)? && f32::from_bits(env.call(F_KEY_APPLY, &[ent(other), ent(door)])?[0]) == 0.0 {
        return done(env);
    }
    env.set_global(G_ACTIVATOR, other);
    let door = env.field(env.global(G_SELF), OWNER)?;
    call_as(env, door, F_USE)?;
    done(env)
}

door_rule!(FUNC_DOOR_DAMAGE, "func_door_damage", 0x629439aa577c9d99, &[1, 1, 1, 1, 3, 3], door_damage);
/// `func_door_damage(inflictor, attacker, damage, deathtype, hitloc,
/// force)`: a shootable door loses the damage from its `health`; at 0 or
/// below its first door (`owner`) gets its health back and is used, the
/// attacker as `activator`.
fn door_damage(env: &mut RuleEnv, a: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    let me = env.global(G_SELF);
    let health = env.field_float(me, HEALTH)? - f32::from_bits(a[2][0]);
    env.set_field_float(me, HEALTH, health)?;
    if health <= 0.0 {
        let owner = env.field(me, OWNER)?;
        let h = env.field(owner, MAX_HEALTH)?;
        env.set_field(owner, HEALTH, h)?;
        env.set_global(G_ACTIVATOR, a[1][0]);
        call_as(env, owner, F_USE)?;
    }
    done(env)
}

door_rule!(FUNC_DOOR_TOUCH, "func_door_touch", 0xba3b081106a4ba71, &[], door_touch);
/// `func_door_touch`: a creature touching a door that hurts no one,
/// with a `message`, at the bottom, is shown the message (and, a real
/// client, hears `misc/talk.wav`), at most every 2 seconds
/// (`attack_finished_single` of its first door).
fn door_touch(env: &mut RuleEnv, _: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    let me = env.global(G_SELF);
    let other = env.global(G_OTHER);
    if !env.field_true(other, ISCREATURE)? {
        return done(env);
    }
    let owner = env.field(me, OWNER)?;
    let time = env.global_float(G_TIME);
    if env.field_float(owner, ATTACK_FINISHED)? > time {
        return done(env);
    }
    env.set_field_float(owner, ATTACK_FINISHED, time + 2.0)?;
    if !env.field_true(owner, DMG)? && !text_empty(env, owner, MESSAGE)? && env.field_float(owner, STATE)? == BOTTOM {
        let (message, empty) = ([env.field(owner, MESSAGE)?, 0, 0], env.string(S_EMPTY));
        env.call(F_PRINT_TO_SPEC, &[ent(other), arg(PRINT_CENTER), message, empty, empty, empty])?;
        if f32::from_bits(env.call(F_CLIENTTYPE, &[ent(other)])?[0]) == CLIENTTYPE_REAL {
            let talk = env.string(S_TALK);
            env.call(F_SOUND_PLAY2, &[ent(other), talk])?;
        }
    }
    done(env)
}

door_rule!(FUNC_DOOR_BLOCKED, "func_door_blocked", 0x65101ff5e0d87df4, &[], blocked);
/// `func_door_blocked`, `other` in the way: a door that hurts (`dmg`)
/// deals it to `other` if it can be hurt (10000 to the dead), at its
/// centre; one that does not, and comes back (`wait` 0 or more, not
/// toggled), goes back the other way.
fn blocked(env: &mut RuleEnv, _: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    let me = env.global(G_SELF);
    let other = env.global(G_OTHER);
    if env.field_true(me, DMG)? && env.field_float(other, TAKEDAMAGE)? != 0.0 {
        let amount = if env.field_float(other, DEADFLAG)? != 0.0 { 10000.0 } else { env.field_float(me, DMG)? };
        // `ENTITY_CENTER(other)` (`server/entity.qh`).
        let (o, lo, hi) = (env.field_vec(other, ORIGIN)?, env.field_vec(other, MINS)?, env.field_vec(other, MAXS)?);
        let center: [f32; 3] = std::array::from_fn(|i| o[i] + (lo[i] + hi[i]) * 0.5);
        env.call(F_DAMAGE, &[ent(other), ent(me), ent(me), arg(amount), arg(DEATH_HURTTRIGGER), center.map(f32::to_bits), [0; 3]])?;
    }
    let me = env.global(G_SELF);
    if !env.field_true(me, DMG)? && env.field_float(me, WAIT)? >= 0.0 && flags(env, me)? & TOGGLE == 0 {
        let door = is_text(env, me, CLASSNAME, S_DOOR)?;
        let call = match (env.field_float(me, STATE)? == DOWN, door) {
            (true, true) => F_GO_UP,
            (true, false) => F_ROT_GO_UP,
            (false, true) => F_GO_DOWN,
            (false, false) => F_ROT_GO_DOWN,
        };
        env.call(call, &[])?;
    }
    done(env)
}
