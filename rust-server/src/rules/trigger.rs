//! Map triggers (`server/trigger.qc`) and jump pads
//! (`server/trigger_push.qc`), switched by `sv_rust_trigger`.

use super::{arg, ent, vec3};
use crate::vm::{Rule, RuleEnv, RuleRun, Vm};
use rexuiz_game::quakec::{add, bitand, dot, scale};

/// `trigger_multiple_touch` (`server/trigger.qc`): a `trigger_multiple`
/// (or `trigger_once`) `self` touched by `other`. Unless it takes any
/// toucher (`TRIGGER_SPAWNFLAG_NOCREATUREONLY` without
/// `TRIGGER_SPAWNFLAG_PLAYERONLY`), `other` must be a living creature
/// (a player with `PLAYERONLY`) not of the trigger's team; with a
/// direction (`movedir`), `other` must face it; then, if `other` really
/// touches its brush (`trigger_exact_hit`), the trigger fires
/// (`trigger_multiple_fire`) with `other` as its `enemy` and
/// `goalentity`.
pub(super) const TRIGGER_MULTIPLE_TOUCH: Rule = Rule {
    function: "trigger_multiple_touch",
    cvar: "sv_rust_trigger",
    code: 0x17dda803c2840980,
    parms: &[],
    returns: 0,
    fields: &["spawnflags", "classname", "health", "movedir", "angles", "enemy", "goalentity", "iscreature", "team"],
    globals: &["self", "other", "v_forward"],
    calls: &["makevectors", "trigger_exact_hit", "trigger_multiple_fire"],
    strings: &[],
    run: RuleRun::Acts(|env, _| {
        const SPAWNFLAGS: usize = 0;
        const CLASSNAME: usize = 1;
        const HEALTH: usize = 2;
        const MOVEDIR: usize = 3;
        const ANGLES: usize = 4;
        const ENEMY: usize = 5;
        const GOALENTITY: usize = 6;
        const ISCREATURE: usize = 7;
        const TEAM: usize = 8;
        const G_SELF: usize = 0;
        const G_OTHER: usize = 1;
        const G_V_FORWARD: usize = 2;
        const F_MAKEVECTORS: usize = 0;
        const F_EXACT_HIT: usize = 1;
        const F_FIRE: usize = 2;
        /// `TRIGGER_SPAWNFLAG_NOCREATUREONLY`, `TRIGGER_SPAWNFLAG_PLAYERONLY`.
        const NOCREATUREONLY: i32 = 2;
        const PLAYERONLY: i32 = 4;
        let done = |env: &crate::vm::RuleEnv| Ok(Some([env.vm.globals[0]; 3]));
        let (me, other) = (env.global(G_SELF), env.global(G_OTHER));
        let flags = env.field_float(me, SPAWNFLAGS)?;
        if bitand(flags, PLAYERONLY) != 0.0 || bitand(flags, NOCREATUREONLY) == 0.0 {
            if bitand(env.field_float(me, SPAWNFLAGS)?, NOCREATUREONLY) == 0.0 {
                if !env.field_true(other, ISCREATURE)? {
                    return done(env);
                }
                let team = env.field_float(me, TEAM)?;
                if team != 0.0 && team == env.field_float(other, TEAM)? {
                    return done(env);
                }
            }
            if bitand(env.field_float(me, SPAWNFLAGS)?, PLAYERONLY) != 0.0 && !env.field_is(other, CLASSNAME, b"player")? {
                return done(env);
            }
            if env.field_float(other, HEALTH)? < 1.0 {
                return done(env);
            }
        }
        if env.field_vec(me, MOVEDIR)? != [0.0; 3] {
            env.call(F_MAKEVECTORS, &[env.field_vector(other, ANGLES)?])?;
            if dot(env.global_vec(G_V_FORWARD), env.field_vec(me, MOVEDIR)?) < 0.0 {
                return done(env);
            }
        }
        if !crate::vm::Vm::truth(env.call(F_EXACT_HIT, &[])?[0]) {
            return done(env);
        }
        let (me, other) = (env.global(G_SELF), env.global(G_OTHER));
        env.set_field(me, ENEMY, other)?;
        env.set_field(me, GOALENTITY, other)?;
        env.call(F_FIRE, &[])?;
        done(env)
    }),
};

/// `trigger_push_touch` (`server/trigger_push.qc`): a jump pad `self`
/// touched by `other`. It throws creatures (alive or frozen), dropped
/// weapons and projectiles (unless `g_trigger_push_skip_projectiles`);
/// a pad with a team refuses its own team (the QuakeC's
/// `spawnflags & 4 == 0` is `spawnflags & 0`, so the team test alone
/// counts). Once `other` really touches its brush (`trigger_exact_hit`):
/// - aimed at a target (`enemy`), the speed is computed to land there
///   (`trigger_push_calculate_velocity`, from the pad's middle with
///   `g_trigger_push_use_trigger_origin`), else the pad's own `movedir`;
/// - `other` leaves the ground and gets that speed (added over the frame
///   with `g_trigger_push_speed_nodecrease`); a creature gets the pad's
///   flash and sound (at most every 0.2 s) and loses its pusher;
/// - the target's own targets fire (not recursively), a projectile turns
///   to its new course and falls (flying ones toss, bouncing missiles
///   bounce), and a pad used once (`PUSH_ONCE`) goes away.
pub(super) const TRIGGER_PUSH_TOUCH: Rule = Rule {
    function: "trigger_push_touch",
    cvar: "sv_rust_trigger",
    code: 0x4bc52b7e844f2c7c,
    parms: &[],
    returns: 0,
    fields: &[
        "iscreature",
        "deadflag",
        "team",
        "spawnflags",
        "enemy",
        "movedir",
        "origin",
        "mins",
        "maxs",
        "height",
        "flags",
        "velocity",
        "oldvelocity",
        "pushltime",
        "noise",
        "target",
        "angles",
        "movetype",
        "gravity",
        "lastpushtime",
        "touch",
        "think",
        "nextthink",
        "classname",
    ],
    globals: &[
        "self",
        "other",
        "DEAD_FREEZE",
        "g_trigger_push_use_trigger_origin",
        "g_trigger_push_speed_nodecrease",
        "frametime",
        "time",
        "trigger_push_recursive",
        "activator",
        "g_trigger_push_skip_projectiles",
    ],
    calls: &[
        "trigger_exact_hit",
        "trigger_push_calculate_velocity",
        "particleeffectnum",
        "pointparticles",
        "vm_sound",
        "navigation_teleported",
        "trigger_use_targets",
        "vectoangles",
        "projectile_update",
        "stdproc_nothing",
        "stdproc_remove",
    ],
    strings: &["jumppad_activate", "droppedweapon"],
    run: RuleRun::Acts(trigger_push_touch),
};

fn trigger_push_touch(env: &mut RuleEnv, _: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    // Fields.
    const ISCREATURE: usize = 0;
    const DEADFLAG: usize = 1;
    const TEAM: usize = 2;
    const SPAWNFLAGS: usize = 3;
    const ENEMY: usize = 4;
    const MOVEDIR: usize = 5;
    const ORIGIN: usize = 6;
    const MINS: usize = 7;
    const MAXS: usize = 8;
    const HEIGHT: usize = 9;
    const FLAGS: usize = 10;
    const VELOCITY: usize = 11;
    const OLDVELOCITY: usize = 12;
    const PUSHLTIME: usize = 13;
    const NOISE: usize = 14;
    const TARGET: usize = 15;
    const ANGLES: usize = 16;
    const MOVETYPE: usize = 17;
    const GRAVITY: usize = 18;
    const LASTPUSHTIME: usize = 19;
    const TOUCH: usize = 20;
    const THINK: usize = 21;
    const NEXTTHINK: usize = 22;
    const CLASSNAME: usize = 23;
    // Globals.
    const G_SELF: usize = 0;
    const G_OTHER: usize = 1;
    const G_DEAD_FREEZE: usize = 2;
    const G_USE_TRIGGER_ORIGIN: usize = 3;
    const G_SPEED_NODECREASE: usize = 4;
    const G_FRAMETIME: usize = 5;
    const G_TIME: usize = 6;
    const G_RECURSIVE: usize = 7;
    const G_ACTIVATOR: usize = 8;
    const G_SKIP_PROJECTILES: usize = 9;
    // Functions.
    const F_EXACT_HIT: usize = 0;
    const F_CALCULATE_VELOCITY: usize = 1;
    const F_PARTICLEEFFECTNUM: usize = 2;
    const F_POINTPARTICLES: usize = 3;
    const F_SOUND: usize = 4;
    const F_NAV_TELEPORTED: usize = 5;
    const F_USE_TARGETS: usize = 6;
    const F_VECTOANGLES: usize = 7;
    const F_PROJECTILE_UPDATE: usize = 8;
    const F_NOTHING: usize = 9;
    const F_REMOVE: usize = 10;
    /// `FLAG_ONGROUND`, `FLAG_PROJECTILE`, `PUSH_ONCE`, `CHAN_AUTO`,
    /// `VOL_BASE`, `ATTN_NORM`, `VM_MOVETYPE_*`: constants the program
    /// folds.
    const FLAG_ONGROUND: i32 = 512;
    const FLAG_PROJECTILE: i32 = 32768;
    const PUSH_ONCE: i32 = 1;
    const CHAN_AUTO: f32 = 0.0;
    const VOL_BASE: f32 = 0.7;
    const ATTN_NORM: f32 = 0.5;
    const MOVETYPE_TOSS: f32 = 6.0;
    const MOVETYPE_FLY: f32 = 5.0;
    const MOVETYPE_BOUNCE: f32 = 10.0;
    const MOVETYPE_BOUNCEMISSILE: f32 = 11.0;
    let done = |env: &RuleEnv| Ok(Some([env.vm.globals[0]; 3]));
    let me = |env: &RuleEnv| env.global(G_SELF);
    let other = |env: &RuleEnv| env.global(G_OTHER);
    let middle = |env: &RuleEnv, e: u32| -> anyhow::Result<[f32; 3]> {
        Ok(add(env.field_vec(e, ORIGIN)?, scale(add(env.field_vec(e, MINS)?, env.field_vec(e, MAXS)?), 0.5)))
    };
    let projectile = |env: &RuleEnv, e: u32| -> anyhow::Result<bool> { Ok(bitand(env.field_float(e, FLAGS)?, FLAG_PROJECTILE) != 0.0) };

    if !env.field_true(other(env), ISCREATURE)?
        && !env.field_is(other(env), CLASSNAME, b"droppedweapon")?
        && (!projectile(env, other(env))? || env.global_true(G_SKIP_PROJECTILES))
    {
        return done(env);
    }
    let deadflag = env.field_float(other(env), DEADFLAG)?;
    if Vm::truth(deadflag.to_bits()) && deadflag != env.global_float(G_DEAD_FREEZE) && env.field_true(other(env), ISCREATURE)? {
        return done(env);
    }
    if env.field_true(me(env), TEAM)? && env.field_float(me(env), TEAM)? == env.field_float(other(env), TEAM)? {
        return done(env);
    }
    if !Vm::truth(env.call(F_EXACT_HIT, &[])?[0]) {
        return done(env);
    }
    let target = env.field(me(env), ENEMY)?;
    if target != 0 {
        let from = if env.global_true(G_USE_TRIGGER_ORIGIN) { middle(env, me(env))? } else { env.field_vec(other(env), ORIGIN)? };
        let to = middle(env, target)?;
        let height = env.field(me(env), HEIGHT)?;
        let movedir = env.call(F_CALCULATE_VELOCITY, &[vec3(from), vec3(to), [height, 0, 0]])?;
        env.set_field_vec(me(env), MOVEDIR, movedir.map(f32::from_bits))?;
    }
    if env.field_vec(me(env), MOVEDIR)? == [0.0; 3] {
        return done(env);
    }
    let flags = bitand(env.field_float(other(env), FLAGS)?, -1 - FLAG_ONGROUND);
    env.set_field_float(other(env), FLAGS, flags)?;
    let movedir = env.field_vec(me(env), MOVEDIR)?;
    let velocity = if env.global_true(G_SPEED_NODECREASE) {
        add(env.field_vec(other(env), VELOCITY)?, scale(movedir, env.global_float(G_FRAMETIME)))
    } else {
        movedir
    };
    env.set_field_vec(other(env), VELOCITY, velocity)?;
    if env.field_true(other(env), ISCREATURE)? {
        let velocity = env.field_vec(other(env), VELOCITY)?;
        env.set_field_vec(other(env), OLDVELOCITY, velocity)?;
        if env.field_float(me(env), PUSHLTIME)? < env.global_float(G_TIME) {
            let effect = env.call(F_PARTICLEEFFECTNUM, &[env.string(0)])?;
            let (origin, velocity) = (env.field_vector(other(env), ORIGIN)?, env.field_vector(other(env), VELOCITY)?);
            env.call(F_POINTPARTICLES, &[[effect[0], 0, 0], origin, velocity, arg(1.0)])?;
            let noise = env.field(me(env), NOISE)?;
            env.call(F_SOUND, &[ent(other(env)), arg(CHAN_AUTO), [noise, 0, 0], arg(VOL_BASE), arg(ATTN_NORM)])?;
            env.set_field_float(me(env), PUSHLTIME, env.global_float(G_TIME) + 0.2)?;
        }
        env.call(F_NAV_TELEPORTED, &[ent(other(env))])?;
        env.set_field_float(other(env), PUSHLTIME, 0.0)?;
    }
    let target = env.field(me(env), ENEMY)?;
    if env.field(target, TARGET)? != 0 && !env.global_true(G_RECURSIVE) {
        env.set_global_float(G_RECURSIVE, 1.0);
        let oldself = me(env);
        env.set_global(G_ACTIVATOR, other(env));
        env.set_global(G_SELF, env.field(oldself, ENEMY)?);
        env.call(F_USE_TARGETS, &[])?;
        env.set_global(G_SELF, oldself);
        env.set_global_float(G_RECURSIVE, 0.0);
    }
    if projectile(env, other(env))? {
        let velocity = env.field_vector(other(env), VELOCITY)?;
        let angles = env.call(F_VECTOANGLES, &[velocity])?;
        env.set_field_vec(other(env), ANGLES, angles.map(f32::from_bits))?;
        let movetype = env.field_float(other(env), MOVETYPE)?;
        let falls = if movetype == MOVETYPE_FLY {
            Some(MOVETYPE_TOSS)
        } else if movetype == MOVETYPE_BOUNCEMISSILE {
            Some(MOVETYPE_BOUNCE)
        } else {
            None
        };
        if let Some(movetype) = falls {
            env.set_field_float(other(env), MOVETYPE, movetype)?;
            env.set_field_float(other(env), GRAVITY, 1.0)?;
        }
        env.call(F_PROJECTILE_UPDATE, &[ent(other(env))])?;
    }
    env.set_field_float(other(env), LASTPUSHTIME, env.global_float(G_TIME))?;
    if bitand(env.field_float(me(env), SPAWNFLAGS)?, PUSH_ONCE) != 0.0 {
        let (nothing, remove) = (env.function(F_NOTHING), env.function(F_REMOVE));
        env.set_field(me(env), TOUCH, nothing)?;
        env.set_field(me(env), THINK, remove)?;
        env.set_field_float(me(env), NEXTTHINK, env.global_float(G_TIME))?;
    }
    done(env)
}

/// `teleport_touch` (`server/teleport.qc`): a teleporter `self` touched
/// by `other`. It takes living creatures, and projectiles with
/// `g_teleport_projectiles`, no bigger than a player (`PL_MIN`..`PL_MAX`)
/// unless a player; a teleporter with a team takes only its team
/// (`spawnflags & 4`: only the others). Once `other` really touches its
/// brush (`trigger_exact_hit`), its destination is its `enemy`, else one
/// of its targets drawn by their `cnt` (`random_selection_*`); none left
/// is reported to `other`. The speed kept is limited by the
/// destination's `speed`, kept horizontal (`spawnflags & 2`) or limited
/// by `g_teleport_keep_velocity` (`_crouch` when crouching; 0 stops),
/// pointing where the destination faces. Then `teleport`, and the
/// destination's own targets fire. Switched by `sv_rust_teleport`, as
/// `teleport`.
pub(super) const TELEPORT_TOUCH: Rule = Rule {
    function: "teleport_touch",
    cvar: "sv_rust_teleport",
    code: 0x68ae16bc03d85cbb,
    parms: &[],
    returns: 0,
    fields: &["iscreature", "health", "flags", "classname", "mins", "maxs", "team", "spawnflags", "enemy", "angles", "velocity", "speed_str", "speed", "crouch", "origin", "target", "cnt", "targetname"],
    globals: &[
        "self",
        "other",
        "g_teleport_projectiles",
        "PL_MIN",
        "PL_MAX",
        "v_forward",
        "g_teleport_keep_velocity_crouch",
        "g_teleport_keep_velocity",
        "activator",
        "random_selection_chosen_ent",
    ],
    calls: &["trigger_exact_hit", "makevectors", "vlen", "max", "min", "teleport", "trigger_use_targets", "vm_sprint", "random_selection_init", "find", "random_selection_add"],
    strings: &["player", "Teleport destination vanished. Sorry... please complain to the mapper.\n"],
    run: RuleRun::Acts(teleport_touch),
};

fn teleport_touch(env: &mut RuleEnv, _: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    use rexuiz_game::quakec::{max, min, vlen};
    // Fields.
    const ISCREATURE: usize = 0;
    const HEALTH: usize = 1;
    const FLAGS: usize = 2;
    const CLASSNAME: usize = 3;
    const MINS: usize = 4;
    const MAXS: usize = 5;
    const TEAM: usize = 6;
    const SPAWNFLAGS: usize = 7;
    const ENEMY: usize = 8;
    const ANGLES: usize = 9;
    const VELOCITY: usize = 10;
    const SPEED_STR: usize = 11;
    const SPEED: usize = 12;
    const CROUCH: usize = 13;
    const ORIGIN: usize = 14;
    const TARGET: usize = 15;
    const CNT: usize = 16;
    const TARGETNAME: usize = 17;
    // Globals.
    const G_SELF: usize = 0;
    const G_OTHER: usize = 1;
    const G_TELEPORT_PROJECTILES: usize = 2;
    const G_PL_MIN: usize = 3;
    const G_PL_MAX: usize = 4;
    const G_V_FORWARD: usize = 5;
    const G_KEEP_CROUCH: usize = 6;
    const G_KEEP: usize = 7;
    const G_ACTIVATOR: usize = 8;
    const G_CHOSEN: usize = 9;
    // Functions.
    const F_EXACT_HIT: usize = 0;
    const F_MAKEVECTORS: usize = 1;
    const F_TELEPORT: usize = 5;
    const F_USE_TARGETS: usize = 6;
    const F_SPRINT: usize = 7;
    const F_SELECTION_INIT: usize = 8;
    const F_FIND: usize = 9;
    const F_SELECTION_ADD: usize = 10;
    /// `FLAG_PROJECTILE`, a constant the program folds.
    const FLAG_PROJECTILE: i32 = 32768;
    let done = |env: &RuleEnv| Ok(Some([env.vm.globals[0]; 3]));
    let me = |env: &RuleEnv| env.global(G_SELF);
    let other = |env: &RuleEnv| env.global(G_OTHER);
    if env.field_true(other(env), ISCREATURE)? && env.field_float(other(env), HEALTH)? < 1.0 {
        return done(env);
    }
    let takes = env.field_true(other(env), ISCREATURE)?
        || (env.global_true(G_TELEPORT_PROJECTILES) && bitand(env.field_float(other(env), FLAGS)?, FLAG_PROJECTILE) != 0.0);
    if !takes {
        return done(env);
    }
    if !env.field_is(other(env), CLASSNAME, b"player")? {
        let (mins, maxs) = (env.field_vec(other(env), MINS)?, env.field_vec(other(env), MAXS)?);
        let (pl_min, pl_max) = (env.global_vec(G_PL_MIN), env.global_vec(G_PL_MAX));
        if (0..3).any(|i| mins[i] < pl_min[i]) || (0..3).any(|i| maxs[i] > pl_max[i]) {
            return done(env);
        }
    }
    if env.field_true(me(env), TEAM)? {
        let others_only = if bitand(env.field_float(me(env), SPAWNFLAGS)?, 4) == 0.0 { 1.0 } else { 0.0 };
        let different = if env.field_float(me(env), TEAM)? != env.field_float(other(env), TEAM)? { 1.0 } else { 0.0 };
        if others_only == different {
            return done(env);
        }
    }
    if !Vm::truth(env.call(F_EXACT_HIT, &[])?[0]) {
        return done(env);
    }
    let e = if env.field(me(env), ENEMY)? != 0 {
        env.field(me(env), ENEMY)?
    } else {
        env.call(F_SELECTION_INIT, &[])?;
        let mut e = 0;
        loop {
            let target = env.field(me(env), TARGET)?;
            e = env.call(F_FIND, &[ent(e), [env.field_ofs(TARGETNAME), 0, 0], [target, 0, 0]])?[0];
            if e == 0 {
                break;
            }
            let cnt = env.field_float(e, CNT)?;
            let weight = if Vm::truth(cnt.to_bits()) { cnt } else { 1.0 };
            env.call(F_SELECTION_ADD, &[ent(e), arg(0.0), [0; 3], arg(weight), arg(0.0)])?;
        }
        env.global(G_CHOSEN)
    };
    if e == 0 {
        env.call(F_SPRINT, &[ent(other(env)), env.string(1)])?;
        return done(env);
    }
    let angles = env.field_vector(e, ANGLES)?;
    env.call(F_MAKEVECTORS, &[angles])?;
    let mut f = vlen(env.field_vec(other(env), VELOCITY)?);
    if !env.field_is(e, SPEED_STR, b"")? || env.field_true(me(env), SPEED)? {
        f = min(&[f, max(&[0.0, env.field_float(e, SPEED)?])]);
    }
    let keep_velocity = env.global_float(if env.field_true(other(env), CROUCH)? { G_KEEP_CROUCH } else { G_KEEP });
    if bitand(env.field_float(me(env), SPAWNFLAGS)?, 2) != 0.0 {
        let v = env.field_vec(other(env), VELOCITY)?;
        let flat = add(scale([1.0, 0.0, 0.0], v[0]), scale([0.0, 1.0, 0.0], v[1]));
        f = min(&[f, vlen(flat)]);
    } else if keep_velocity > 0.0 {
        f = min(&[keep_velocity, vlen(env.field_vec(other(env), VELOCITY)?)]);
    } else if keep_velocity == 0.0 {
        f = 0.0;
    }
    let lift = 1.0 - env.field_vec(other(env), MINS)?[2] - 24.0;
    let to = add(env.field_vec(e, ORIGIN)?, scale([0.0, 0.0, 1.0], lift));
    let to_angles = env.field_vector(e, ANGLES)?;
    let to_velocity = scale(env.global_vec(G_V_FORWARD), f);
    let (teleporter, player) = (me(env), other(env));
    env.call(F_TELEPORT, &[ent(teleporter), ent(player), vec3(to), to_angles, vec3(to_velocity), [0; 3], [0; 3], arg(10000.0)])?;
    if !env.field_is(e, TARGET, b"")? {
        let oldself = me(env);
        env.set_global(G_ACTIVATOR, other(env));
        env.set_global(G_SELF, e);
        env.call(F_USE_TARGETS, &[])?;
        env.set_global(G_SELF, oldself);
    }
    done(env)
}

/// `teleport(teleporter, player, to, to_angles, to_velocity,
/// telefragmin, telefragmax, damage)` (`server/teleport.qc`): `player`
/// moved to `to` (its view turned to `to_angles`, predicted by the
/// client with `g_teleport_prediction`, its speed set to
/// `to_velocity`), with the teleport sound and flashes at both ends (at
/// most every 0.2 s per teleporter). A living player telefrags what
/// stands there (`g_telefrags`, `teleport_death`, by the teleporter's
/// owner if any), leaves the ground and keeps its new speed as its old
/// one, pushed by that owner for `g_maxpushtime`; a projectile is marked
/// pushed.
pub(super) const TELEPORT: Rule = Rule {
    function: "teleport",
    cvar: "sv_rust_teleport",
    code: 0x6ada46daac8c72db,
    parms: &[1, 1, 3, 3, 3, 3, 3, 1],
    returns: 0,
    fields: &["owner", "pushltime", "origin", "velocity", "classname", "takedamage", "deadflag", "flags", "oldvelocity", "pusher", "lastpushtime"],
    globals: &["self", "time", "v_forward", "g_teleport_time", "g_teleport_prediction", "g_telefrags", "DEAD_NO", "g_maxpushtime"],
    calls: &["makevectors", "vm_sound", "particleeffectnum", "pointparticles", "setorigin", "teleport_origin_set", "teleport_teleportation_send", "client_view_angles_set", "teleport_death"],
    strings: &["misc/teleport.wav", "teleport"],
    run: RuleRun::Acts(teleport),
};

fn teleport(env: &mut RuleEnv, a: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    // Fields.
    const OWNER: usize = 0;
    const PUSHLTIME: usize = 1;
    const ORIGIN: usize = 2;
    const VELOCITY: usize = 3;
    const CLASSNAME: usize = 4;
    const TAKEDAMAGE: usize = 5;
    const DEADFLAG: usize = 6;
    const FLAGS: usize = 7;
    const OLDVELOCITY: usize = 8;
    const PUSHER: usize = 9;
    const LASTPUSHTIME: usize = 10;
    // Globals.
    const G_SELF: usize = 0;
    const G_TIME: usize = 1;
    const G_V_FORWARD: usize = 2;
    const G_TELEPORT_TIME: usize = 3;
    const G_PREDICTION: usize = 4;
    const G_TELEFRAGS: usize = 5;
    const G_DEAD_NO: usize = 6;
    const G_MAXPUSHTIME: usize = 7;
    // Functions.
    const F_MAKEVECTORS: usize = 0;
    const F_SOUND: usize = 1;
    const F_PARTICLEEFFECTNUM: usize = 2;
    const F_POINTPARTICLES: usize = 3;
    const F_SETORIGIN: usize = 4;
    const F_ORIGIN_SET: usize = 5;
    const F_PREDICTION_SEND: usize = 6;
    const F_VIEW_ANGLES_SET: usize = 7;
    const F_DEATH: usize = 8;
    /// `CHAN_TRIGGER`, `VOL_BASE`, `ATTN_NORM`, `FLAG_ONGROUND`,
    /// `FLAG_PROJECTILE`: constants the program folds.
    const CHAN_TRIGGER: f32 = 3.0;
    const VOL_BASE: f32 = 0.7;
    const ATTN_NORM: f32 = 0.5;
    const FLAG_ONGROUND: i32 = 512;
    const FLAG_PROJECTILE: i32 = 32768;
    let (teleporter, player) = (a[0][0], a[1][0]);
    let to = a[2];
    let telefragger = if teleporter != 0 && env.field(teleporter, OWNER)? != 0 { env.field(teleporter, OWNER)? } else { player };
    env.call(F_MAKEVECTORS, &[a[3]])?;
    let me = env.global(G_SELF);
    if env.field_float(me, PUSHLTIME)? < env.global_float(G_TIME) {
        env.call(F_SOUND, &[ent(player), arg(CHAN_TRIGGER), env.string(0), arg(VOL_BASE), arg(ATTN_NORM)])?;
        let effect = env.call(F_PARTICLEEFFECTNUM, &[env.string(1)])?;
        let origin = env.field_vector(player, ORIGIN)?;
        env.call(F_POINTPARTICLES, &[[effect[0], 0, 0], origin, [0; 3], arg(1.0)])?;
        let effect = env.call(F_PARTICLEEFFECTNUM, &[env.string(1)])?;
        let at = add(to.map(f32::from_bits), scale(env.global_vec(G_V_FORWARD), 32.0));
        env.call(F_POINTPARTICLES, &[[effect[0], 0, 0], vec3(at), [0; 3], arg(1.0)])?;
        let me = env.global(G_SELF);
        env.set_field_float(me, PUSHLTIME, env.global_float(G_TIME) + 0.2)?;
    }
    env.call(F_SETORIGIN, &[ent(player), to])?;
    env.call(F_ORIGIN_SET, &[ent(player), to, [env.global(G_TELEPORT_TIME), 0, 0]])?;
    if env.global_true(G_PREDICTION) && teleporter != 0 {
        env.call(F_PREDICTION_SEND, &[ent(teleporter), ent(player), a[3]])?;
    } else {
        env.call(F_VIEW_ANGLES_SET, &[ent(player), a[3]])?;
    }
    env.set_field_vec(player, VELOCITY, a[4].map(f32::from_bits))?;
    if env.field_is(player, CLASSNAME, b"player")? {
        if env.global_true(G_TELEFRAGS) && env.field_true(player, TAKEDAMAGE)? && env.field_float(player, DEADFLAG)? == env.global_float(G_DEAD_NO) {
            env.call(F_DEATH, &[ent(player), ent(teleporter), ent(telefragger), a[5], a[6], a[7]])?;
        }
        let flags = bitand(env.field_float(player, FLAGS)?, -1 - FLAG_ONGROUND);
        env.set_field_float(player, FLAGS, flags)?;
        let velocity = env.field_vec(player, VELOCITY)?;
        env.set_field_vec(player, OLDVELOCITY, velocity)?;
        let owner = env.field(teleporter, OWNER)?;
        if owner != 0 {
            env.set_field(player, PUSHER, owner)?;
            env.set_field_float(player, PUSHLTIME, env.global_float(G_TIME) + env.global_float(G_MAXPUSHTIME))?;
        } else {
            env.set_field_float(player, PUSHLTIME, 0.0)?;
        }
    } else if bitand(env.field_float(player, FLAGS)?, FLAG_PROJECTILE) != 0.0 {
        env.set_field_float(player, LASTPUSHTIME, env.global_float(G_TIME))?;
    }
    Ok(Some([env.vm.globals[0]; 3]))
}

/// `teleport_death(player, teleporter, telefragger, telefragmin,
/// telefragmax, damage)` (`server/teleport.qc`): what `player` lands on
/// (its box, grown to `telefragmin`..`telefragmax` when they differ)
/// telefragged. Everything in reach (a radius of the longer of the box
/// corners' distances to the map's origin, as the QuakeC measures it)
/// that takes damage and overlaps the box: a living player hits living
/// players not of its team (counted in `teleport_death_hit`); a dead
/// telefragger gibs what is there; anything else (a body, a monster)
/// gibs the telefragger instead (10000 damage). The damage is of the
/// Port-O-Launch (`WEAPON_PORTO`, 10). Each next entity is read after
/// the damage, as the QuakeC does. Switched by `sv_rust_teleport`.
pub(super) const TELEPORT_DEATH: Rule = Rule {
    function: "teleport_death",
    cvar: "sv_rust_teleport",
    code: 0x52d1dbbfbfdb37bf,
    parms: &[1, 1, 1, 3, 3, 1],
    returns: 0,
    fields: &["absmin", "absmax", "origin", "takedamage", "classname", "health", "team", "chain"],
    globals: &["team_teams", "teleport_death_hit"],
    calls: &["vlen", "max", "findradius", "math_boxes_overlap", "damage"],
    strings: &["player"],
    run: RuleRun::Acts(teleport_death),
};

fn teleport_death(env: &mut RuleEnv, a: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    use rexuiz_game::quakec::{max, vlen};
    const ABSMIN: usize = 0;
    const ABSMAX: usize = 1;
    const ORIGIN: usize = 2;
    const TAKEDAMAGE: usize = 3;
    const CLASSNAME: usize = 4;
    const HEALTH: usize = 5;
    const TEAM: usize = 6;
    const CHAIN: usize = 7;
    const G_TEAM_TEAMS: usize = 0;
    const G_HIT: usize = 1;
    const F_FINDRADIUS: usize = 2;
    const F_OVERLAP: usize = 3;
    const F_DAMAGE: usize = 4;
    /// `WEAPON_PORTO`, a constant the program folds.
    const WEAPON_PORTO: f32 = 10.0;
    let (player, teleporter, telefragger) = (a[0][0], a[1][0], a[2][0]);
    let (telefragmin, telefragmax) = (a[3].map(f32::from_bits), a[4].map(f32::from_bits));
    let amount = a[5];
    let mut deathmin = env.field_vec(player, ABSMIN)?;
    let mut deathmax = env.field_vec(player, ABSMAX)?;
    if telefragmin != telefragmax {
        for i in 0..3 {
            if deathmin[i] > telefragmin[i] {
                deathmin[i] = telefragmin[i];
            }
        }
        for i in 0..3 {
            if deathmax[i] < telefragmax[i] {
                deathmax[i] = telefragmax[i];
            }
        }
    }
    let radius = max(&[vlen(deathmin), vlen(deathmax)]);
    let origin = env.field_vector(player, ORIGIN)?;
    let mut head = env.call(F_FINDRADIUS, &[origin, arg(radius)])?[0];
    while head != 0 {
        if head != player && env.field_true(head, TAKEDAMAGE)? {
            let (hmin, hmax) = (env.field_vector(head, ABSMIN)?, env.field_vector(head, ABSMAX)?);
            if Vm::truth(env.call(F_OVERLAP, &[vec3(deathmin), vec3(deathmax), hmin, hmax])?[0]) {
                let living_player = env.field_is(player, CLASSNAME, b"player")? && env.field_float(player, HEALTH)? >= 1.0;
                let hit = |target: u32, amount: [u32; 3], env: &mut RuleEnv| -> anyhow::Result<()> {
                    let at = env.field_vector(target, ORIGIN)?;
                    env.call(F_DAMAGE, &[ent(target), ent(teleporter), ent(telefragger), amount, arg(WEAPON_PORTO), at, [0; 3]])?;
                    Ok(())
                };
                if living_player {
                    if env.field_is(head, CLASSNAME, b"player")?
                        && env.field_float(head, HEALTH)? >= 1.0
                        && !(env.global_true(G_TEAM_TEAMS) && env.field_float(head, TEAM)? == env.field_float(player, TEAM)?)
                    {
                        env.set_global_float(G_HIT, env.global_float(G_HIT) + 1.0);
                        hit(head, amount, env)?;
                    }
                } else if env.field_float(telefragger, HEALTH)? < 1.0 {
                    hit(head, amount, env)?;
                } else {
                    hit(telefragger, arg(10000.0), env)?;
                }
            }
        }
        head = env.field(head, CHAIN)?;
    }
    Ok(Some([env.vm.globals[0]; 3]))
}

/// `trigger_use_targets_ex(prevent_reuse)` (`server/trigger.qc`): `self`
/// fires its targets for `activator`. With a `delay`, a `DelayedUse`
/// entity does it later instead (`trigger_delay_think`, keeping
/// `message`, `killtarget` and the four targets; seen only by the
/// activator's client, or by whom `self` is, with per-player entities).
/// Otherwise a player activator gets `message` centred (and
/// `misc/talk.wav` without `noise`), the `killtarget` entities go away,
/// then each entity named by `target` to `target4` that `self` can reach
/// (both seen by the same client, the activator's) and that has a `use`
/// is used, as `self`, with `other` and `activator` kept; with
/// `prevent_reuse` at most once a frame (`sub_target_used`, written on
/// `self` as the call leaves it). `self`, `other` and `activator` are
/// restored at the end. Switched by `sv_rust_trigger`, as
/// `trigger_use_targets`, `trigger_use_targets_prevent_reuse` and
/// `trigger_delay_think`.
pub(super) const TRIGGER_USE_TARGETS_EX: Rule = Rule {
    function: "trigger_use_targets_ex",
    cvar: "sv_rust_trigger",
    code: 0x21c2c8d8852c66cc,
    parms: &[1],
    returns: 0,
    fields: &[
        "delay",
        "classname",
        "nextthink",
        "think",
        "enemy",
        "message",
        "killtarget",
        "target",
        "target2",
        "target3",
        "target4",
        "existsonlyfor",
        "reset",
        "noise",
        "targetname",
        "use",
        "sub_target_used",
    ],
    globals: &["self", "other", "activator", "time", "entity_per_player_entities"],
    calls: &["spawn", "trigger_delay_think", "clienttype", "stdproc_remove", "print_to_spec", "sound_play2", "find", "remove"],
    strings: &["DelayedUse", "player", "", "misc/talk.wav"],
    run: RuleRun::Acts(trigger_use_targets_ex),
};

fn trigger_use_targets_ex(env: &mut RuleEnv, a: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    const DELAY: usize = 0;
    const CLASSNAME: usize = 1;
    const NEXTTHINK: usize = 2;
    const THINK: usize = 3;
    const ENEMY: usize = 4;
    const MESSAGE: usize = 5;
    const KILLTARGET: usize = 6;
    const TARGET: usize = 7;
    const EXISTSONLYFOR: usize = 11;
    const RESET: usize = 12;
    const NOISE: usize = 13;
    const TARGETNAME: usize = 14;
    const USE: usize = 15;
    const SUB_TARGET_USED: usize = 16;
    const G_SELF: usize = 0;
    const G_OTHER: usize = 1;
    const G_ACTIVATOR: usize = 2;
    const G_TIME: usize = 3;
    const G_PER_PLAYER: usize = 4;
    const F_SPAWN: usize = 0;
    const F_DELAY_THINK: usize = 1;
    const F_CLIENTTYPE: usize = 2;
    const F_REMOVE_LATER: usize = 3;
    const F_PRINT_TO_SPEC: usize = 4;
    const F_SOUND_PLAY2: usize = 5;
    const F_FIND: usize = 6;
    const F_REMOVE: usize = 7;
    /// `VM_CLIENTTYPE_NOTACLIENT` and `PRINT_CENTER`: constants the
    /// program folds.
    const NOTACLIENT: f32 = 3.0;
    const PRINT_CENTER: f32 = 0.0;
    let prevent_reuse = Vm::truth(a[0][0]);
    let me = env.global(G_SELF);
    if env.field_true(me, DELAY)? {
        let t = env.call(F_SPAWN, &[])?[0];
        env.set_field(t, CLASSNAME, env.string(0)[0])?;
        env.set_field_float(t, NEXTTHINK, env.global_float(G_TIME) + env.field_float(me, DELAY)?)?;
        env.set_field(t, THINK, env.function(F_DELAY_THINK))?;
        env.set_field(t, ENEMY, env.global(G_ACTIVATOR))?;
        // `message`, `killtarget` and the four targets, in this order.
        for k in MESSAGE..=TARGET + 3 {
            let s = env.field(me, k)?;
            env.set_field(t, k, s)?;
        }
        if env.global_true(G_PER_PLAYER) {
            let activator = env.global(G_ACTIVATOR);
            let kind = f32::from_bits(env.call(F_CLIENTTYPE, &[ent(activator)])?[0]);
            let only = if kind != NOTACLIENT { activator } else { env.field(me, EXISTSONLYFOR)? };
            env.set_field(t, EXISTSONLYFOR, only)?;
        }
        env.set_field(t, RESET, env.function(F_REMOVE_LATER))?;
        return Ok(Some([env.vm.globals[0]; 3]));
    }
    let activator = env.global(G_ACTIVATOR);
    if env.field_is(activator, CLASSNAME, b"player")? && !env.field_is(me, MESSAGE, b"")? {
        let message = env.field(me, MESSAGE)?;
        let empty = env.string(2);
        env.call(F_PRINT_TO_SPEC, &[ent(activator), arg(PRINT_CENTER), [message, 0, 0], empty, empty, empty])?;
        if env.field(env.global(G_SELF), NOISE)? == 0 {
            let activator = env.global(G_ACTIVATOR);
            env.call(F_SOUND_PLAY2, &[ent(activator), env.string(3)])?;
        }
    }
    let me = env.global(G_SELF);
    let killtarget = env.field(me, KILLTARGET)?;
    if !env.field_is(me, KILLTARGET, b"")? {
        let mut t = 0;
        loop {
            t = env.call(F_FIND, &[ent(t), [env.field_ofs(TARGETNAME), 0, 0], [killtarget, 0, 0]])?[0];
            if t == 0 {
                break;
            }
            env.call(F_REMOVE, &[ent(t)])?;
        }
    }
    let act = env.global(G_ACTIVATOR);
    let stemp = env.global(G_SELF);
    let otemp = env.global(G_OTHER);
    for i in 0..4 {
        let s = env.field(stemp, TARGET + i)?;
        if env.field_is(stemp, TARGET + i, b"")? {
            continue;
        }
        let mut t = 0;
        loop {
            t = env.call(F_FIND, &[ent(t), [env.field_ofs(TARGETNAME), 0, 0], [s, 0, 0]])?[0];
            if t == 0 {
                break;
            }
            let only = env.field(t, EXISTSONLYFOR)?;
            if only != 0 {
                let mine = env.field(stemp, EXISTSONLYFOR)?;
                if mine != 0 && only != mine {
                    continue;
                }
                if act != only {
                    continue;
                }
            }
            let usable = env.field(t, USE)? != 0;
            if usable && (env.field_float(t, SUB_TARGET_USED)? != env.global_float(G_TIME) || !prevent_reuse) {
                env.set_global(G_SELF, t);
                env.set_global(G_OTHER, otemp);
                env.set_global(G_ACTIVATOR, act);
                let use_fn = env.field(t, USE)?;
                env.call_function(use_fn as usize, &[])?;
                if prevent_reuse {
                    let me = env.global(G_SELF);
                    env.set_field_float(me, SUB_TARGET_USED, env.global_float(G_TIME))?;
                }
            }
        }
    }
    env.set_global(G_ACTIVATOR, act);
    env.set_global(G_SELF, stemp);
    env.set_global(G_OTHER, otemp);
    Ok(Some([env.vm.globals[0]; 3]))
}

/// `trigger_use_targets` (`server/trigger.qc`):
/// `trigger_use_targets_ex(FALSE)`, at most 32 deep (deeper, it prints
/// who called and stops; the QuakeC prints `other`'s details again for
/// the activator's, kept). Switched by `sv_rust_trigger`.
pub(super) const TRIGGER_USE_TARGETS: Rule = Rule {
    function: "trigger_use_targets",
    cvar: "sv_rust_trigger",
    code: 0xdf7946fb4ee1f869,
    parms: &[],
    returns: 0,
    fields: &["classname", "netname", "targetname", "target"],
    globals: &["trigger_use_targets_depth", "self", "other"],
    calls: &["print", "trigger_use_targets_ex"],
    strings: &[
        "------------------------------------------------------\n",
        "trigger_use_targets: too much recursive calls, aborted\n",
        "    self.classname=",
        "    self.netname=",
        "    self.targetname=",
        "    self.target=",
        "    other.classname=",
        "    other.netname=",
        "    other.targetname=",
        "    other.target=",
        "    activator.classname=",
        "    activator.netname=",
        "    activator.targetname=",
        "    activator.target=",
        "\n",
    ],
    run: RuleRun::Acts(|env, _| {
        const G_DEPTH: usize = 0;
        const G_SELF: usize = 1;
        const G_OTHER: usize = 2;
        const F_PRINT: usize = 0;
        const F_EX: usize = 1;
        if env.global_float(G_DEPTH) > 32.0 {
            env.call(F_PRINT, &[env.string(0)])?;
            env.call(F_PRINT, &[env.string(1)])?;
            // Each line: its label, the field (on `self` for the first
            // four, on `other` for the rest), a newline.
            for line in 0..12 {
                let e = env.global(if line < 4 { G_SELF } else { G_OTHER });
                let value = env.field(e, line % 4)?;
                env.call(F_PRINT, &[env.string(2 + line), [value, 0, 0], env.string(14)])?;
            }
            env.call(F_PRINT, &[env.string(0)])?;
            return Ok(Some([env.vm.globals[0]; 3]));
        }
        env.set_global_float(G_DEPTH, env.global_float(G_DEPTH) + 1.0);
        env.call(F_EX, &[arg(0.0)])?;
        env.set_global_float(G_DEPTH, env.global_float(G_DEPTH) - 1.0);
        Ok(Some([env.vm.globals[0]; 3]))
    }),
};

/// `trigger_use_targets_prevent_reuse` (`server/trigger.qc`):
/// `trigger_use_targets_ex(TRUE)`. Switched by `sv_rust_trigger`.
pub(super) const TRIGGER_USE_TARGETS_PREVENT_REUSE: Rule = Rule {
    function: "trigger_use_targets_prevent_reuse",
    cvar: "sv_rust_trigger",
    code: 0xc6df1d50d411a12f,
    parms: &[],
    returns: 0,
    fields: &[],
    globals: &[],
    calls: &["trigger_use_targets_ex"],
    strings: &[],
    run: RuleRun::Acts(|env, _| {
        env.call(0, &[arg(1.0)])?;
        Ok(Some([env.vm.globals[0]; 3]))
    }),
};

/// `trigger_delay_think` (`server/trigger.qc`): a `DelayedUse` entity
/// `self` firing its targets for its activator (`enemy`), then gone.
/// Switched by `sv_rust_trigger`.
pub(super) const TRIGGER_DELAY_THINK: Rule = Rule {
    function: "trigger_delay_think",
    cvar: "sv_rust_trigger",
    code: 0x56b7f3c8834ddb12,
    parms: &[],
    returns: 0,
    fields: &["enemy"],
    globals: &["self", "activator"],
    calls: &["trigger_use_targets", "remove"],
    strings: &[],
    run: RuleRun::Acts(|env, _| {
        let enemy = env.field(env.global(0), 0)?;
        env.set_global(1, enemy);
        env.call(0, &[])?;
        let me = env.global(0);
        env.call(1, &[ent(me)])?;
        Ok(Some([env.vm.globals[0]; 3]))
    }),
};

pub(super) const TRIGGER_HURT_TOUCH: Rule = Rule {
    function: "trigger_hurt_touch",
    cvar: "sv_rust_trigger",
    code: 0xfdc406a4307b8761,
    parms: &[],
    returns: 0,
    fields: &["takedamage", "flags", "triggerhurttime", "dmg", "origin"],
    globals: &["self", "other", "time", "g_trigger_hurt_interval"],
    calls: &["trigger_exact_hit", "damage"],
    strings: &[],
    run: RuleRun::Acts(trigger_hurt_touch),
};

/// `trigger_hurt_touch` (`server/trigger.qc`): `other`, hurtable, not a
/// projectile, last hurt by a trigger before now, and really in its
/// brush (`trigger_exact_hit`), takes the trigger's `dmg` at its origin
/// (`DEATH_HURTTRIGGER`), not again for `g_trigger_hurt_interval`
/// seconds.
fn trigger_hurt_touch(env: &mut RuleEnv, _: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    const TAKEDAMAGE: usize = 0;
    const FLAGS: usize = 1;
    const TRIGGERHURTTIME: usize = 2;
    const DMG: usize = 3;
    const ORIGIN: usize = 4;
    const G_SELF: usize = 0;
    const G_OTHER: usize = 1;
    const G_TIME: usize = 2;
    const G_INTERVAL: usize = 3;
    const F_EXACT_HIT: usize = 0;
    const F_DAMAGE: usize = 1;
    /// `FLAG_PROJECTILE` (`client-server/flag.qh`), `DEATH_HURTTRIGGER`
    /// (`client-server/death.qh`).
    const FLAG_PROJECTILE: i32 = 32768;
    const DEATH_HURTTRIGGER: f32 = 10003.0;
    let other = env.global(G_OTHER);
    let time = env.global_float(G_TIME);
    if env.field_true(other, TAKEDAMAGE)? && env.field_float(other, FLAGS)? as i32 & FLAG_PROJECTILE == 0 && env.field_float(other, TRIGGERHURTTIME)? < time {
        if !Vm::truth(env.call(F_EXACT_HIT, &[])?[0]) {
            return Ok(Some([env.vm.globals[0]; 3]));
        }
        let (me, other) = (env.global(G_SELF), env.global(G_OTHER));
        let next = env.global_float(G_TIME) + env.global_float(G_INTERVAL);
        env.set_field_float(other, TRIGGERHURTTIME, next)?;
        let (dmg, at) = (env.field_float(me, DMG)?, env.field_vector(other, ORIGIN)?);
        env.call(F_DAMAGE, &[ent(other), ent(me), ent(me), arg(dmg), arg(DEATH_HURTTRIGGER), at, [0; 3]])?;
    }
    Ok(Some([env.vm.globals[0]; 3]))
}

pub(super) const TELEPORT_FINDTARGET: Rule = Rule {
    function: "teleport_findtarget",
    cvar: "sv_rust_teleport",
    code: 0xd8b8024b7f3b647b,
    parms: &[],
    returns: 0,
    fields: &["targetname", "target", "movetype", "origin", "enemy", "dest", "touch", "modelindex"],
    globals: &["self", "g_teleport_prediction"],
    calls: &["find", "waypoint_spawnforteleporter", "teleport_touch", "net_link_entity", "teleport_prediction_send"],
    strings: &[],
    run: RuleRun::Acts(teleport_findtarget),
};

/// `teleport_findtarget` (`server/teleport.qc`), once the map is
/// spawned: each destination named by the teleporter's `target` that
/// does not move gets a bot waypoint; with one destination, it is the
/// teleporter's `enemy` (and `dest` its origin), else `enemy` is none
/// and each use picks one; touchable now, and predicted by clients with
/// `g_teleport_prediction` (one fixed destination, a model). Without a
/// destination it is left to the QuakeC, which prints its error.
fn teleport_findtarget(env: &mut RuleEnv, _: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    const TARGETNAME: usize = 0;
    const TARGET: usize = 1;
    const MOVETYPE: usize = 2;
    const ORIGIN: usize = 3;
    const ENEMY: usize = 4;
    const DEST: usize = 5;
    const TOUCH: usize = 6;
    const MODELINDEX: usize = 7;
    const G_SELF: usize = 0;
    const G_PREDICTION: usize = 1;
    const F_FIND: usize = 0;
    const F_WAYPOINT: usize = 1;
    const F_TOUCH: usize = 2;
    const F_NET_LINK: usize = 3;
    const F_PREDICTION_SEND: usize = 4;
    /// `VM_MOVETYPE_NONE` (`server/vm.qh`).
    const MOVETYPE_NONE: f32 = 0.0;
    let name_field = env.field_ofs(TARGETNAME);
    let find = |env: &mut RuleEnv, from: u32| -> anyhow::Result<u32> {
        let target = env.field(env.global(G_SELF), TARGET)?;
        Ok(env.call(F_FIND, &[ent(from), [name_field, 0, 0], [target, 0, 0]])?[0])
    };
    if find(env, 0)? == 0 {
        return Ok(None);
    }
    let mut n = 0;
    let mut e = 0;
    loop {
        e = find(env, e)?;
        if e == 0 {
            break;
        }
        n += 1;
        if env.field_float(e, MOVETYPE)? == MOVETYPE_NONE {
            let at = env.field_vector(e, ORIGIN)?;
            env.call(F_WAYPOINT, &[ent(env.global(G_SELF)), at, arg(0.0)])?;
        }
    }
    let me = if n == 1 {
        // `find(e, ...)` after the loop, `e` being the world again.
        let first = find(env, e)?;
        let me = env.global(G_SELF);
        env.set_field(me, ENEMY, first)?;
        let at = env.field_vec(first, ORIGIN)?;
        env.set_field_vec(me, DEST, at)?;
        me
    } else {
        let me = env.global(G_SELF);
        env.set_field(me, ENEMY, 0)?;
        me
    };
    let touch = env.function(F_TOUCH);
    env.set_field(me, TOUCH, touch)?;
    let enemy = env.field(me, ENEMY)?;
    if env.global_true(G_PREDICTION) && enemy != 0 && env.field_float(enemy, MOVETYPE)? == MOVETYPE_NONE && env.field_true(me, MODELINDEX)? {
        let send = env.function(F_PREDICTION_SEND);
        env.call(F_NET_LINK, &[ent(me), arg(1.0), arg(0.0), [send, 0, 0]])?;
    }
    Ok(Some([env.vm.globals[0]; 3]))
}

/// `spawnfunc_trigger_multiple` (`server/trigger.qc`): a trigger that
/// fires each time it is touched (or shot, with health), after `wait`
/// seconds (`g_trigger_wait_default` when 0; never again when negative
/// and `g_trigger_negative_wait_is_never`, as 999999). Without a
/// `noise`, `sounds` 1 to 3 pick one, precached. With health it takes
/// damage and is solid as a box (`spawnflags` `TRIGGER_SPAWNFLAG_NOTOUCH`
/// then aborts the entity); otherwise it is touched unless that flag is
/// set. Switched by `sv_rust_trigger`.
pub(super) const SPAWNFUNC_TRIGGER_MULTIPLE: Rule = Rule {
    function: "spawnfunc_trigger_multiple",
    cvar: "sv_rust_trigger",
    code: 0x593a0b624060128f,
    parms: &[],
    returns: 0,
    fields: &["reset", "noise", "sounds", "wait", "use", "team_saved", "team", "health", "spawnflags", "max_health", "event_damage", "takedamage", "solid", "touch", "origin"],
    globals: &["self", "TRIGGER_SPAWNFLAG_NOTOUCH", "DAMAGE_YES"],
    calls: &["trigger_multiple_reset", "precache_sound", "cvar", "trigger_multiple_use", "trigger_solid_brush_init", "vm_objerror", "trigger_multiple_eventdamage", "setorigin", "trigger_multiple_touch"],
    strings: &["misc/strength_respawn.wav", "misc/talk.wav", "misc/menu1.wav", "g_trigger_wait_default", "g_trigger_negative_wait_is_never", "health and notouch don't make sense\n"],
    run: RuleRun::Acts(spawnfunc_trigger_multiple),
};

/// `void(void)`.
fn spawnfunc_trigger_multiple(env: &mut RuleEnv, _: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    const RESET: usize = 0;
    const NOISE: usize = 1;
    const SOUNDS: usize = 2;
    const WAIT: usize = 3;
    const USE: usize = 4;
    const TEAM_SAVED: usize = 5;
    const TEAM: usize = 6;
    const HEALTH: usize = 7;
    const SPAWNFLAGS: usize = 8;
    const MAX_HEALTH: usize = 9;
    const EVENT_DAMAGE: usize = 10;
    const TAKEDAMAGE: usize = 11;
    const SOLID: usize = 12;
    const TOUCH: usize = 13;
    const ORIGIN: usize = 14;
    const G_NOTOUCH: usize = 1;
    const G_DAMAGE_YES: usize = 2;
    const F_RESET: usize = 0;
    const F_PRECACHE_SOUND: usize = 1;
    const F_CVAR: usize = 2;
    const F_USE: usize = 3;
    const F_BRUSH_INIT: usize = 4;
    const F_OBJERROR: usize = 5;
    const F_EVENTDAMAGE: usize = 6;
    const F_SETORIGIN: usize = 7;
    const F_TOUCH: usize = 8;
    let me = env.global(0);
    env.set_field(me, RESET, env.function(F_RESET))?;
    if env.field_is(me, NOISE, b"")? {
        let k = match env.field_float(me, SOUNDS)? {
            1.0 => Some(0),
            2.0 => Some(1),
            3.0 => Some(2),
            _ => None,
        };
        if let Some(k) = k {
            env.set_field(me, NOISE, env.string(k)[0])?;
        }
    }
    if !env.field_is(me, NOISE, b"")? {
        let noise = env.field(me, NOISE)?;
        env.call(F_PRECACHE_SOUND, &[[noise, 0, 0]])?;
    }
    let me = env.global(0);
    if env.field_float(me, WAIT)? == 0.0 {
        let name = env.string(3);
        let wait = env.call(F_CVAR, &[name])?[0];
        env.set_field(me, WAIT, wait)?;
    }
    if env.field_float(me, WAIT)? < 0.0 {
        let name = env.string(4);
        if f32::from_bits(env.call(F_CVAR, &[name])?[0]) != 0.0 {
            env.set_field_float(me, WAIT, 999999.0)?;
        }
    }
    env.set_field(me, USE, env.function(F_USE))?;
    env.call(F_BRUSH_INIT, &[])?;
    let me = env.global(0);
    let team = env.field(me, TEAM)?;
    env.set_field(me, TEAM_SAVED, team)?;
    let notouch = bitand(env.field_float(me, SPAWNFLAGS)?, env.global_float(G_NOTOUCH) as i32) != 0.0;
    if env.field_float(me, HEALTH)? != 0.0 {
        if notouch {
            let text = env.string(5);
            env.call(F_OBJERROR, &[text])?;
            return Ok(Some([env.vm.globals[0]; 3]));
        }
        let health = env.field(me, HEALTH)?;
        env.set_field(me, MAX_HEALTH, health)?;
        env.set_field(me, EVENT_DAMAGE, env.function(F_EVENTDAMAGE))?;
        env.set_field(me, TAKEDAMAGE, env.global(G_DAMAGE_YES))?;
        // `VM_SOLID_BBOX`.
        env.set_field_float(me, SOLID, 2.0)?;
        let origin = env.field_vector(me, ORIGIN)?;
        env.call(F_SETORIGIN, &[ent(me), origin])?;
    } else if !notouch {
        env.set_field(me, TOUCH, env.function(F_TOUCH))?;
        let origin = env.field_vector(me, ORIGIN)?;
        env.call(F_SETORIGIN, &[ent(me), origin])?;
    }
    Ok(Some([env.vm.globals[0]; 3]))
}
