//! Breakable brushes (`server/func_breakable.qc`), run in Rust under
//! `sv_rust_breakables` (default 1; 0 leaves them to the QuakeC): their
//! damage and colour, breaking (debris, napalm, sound, blast, particles,
//! targets used, the broken model) and coming back, used or after their
//! respawn time; and their debris (`server/debris.qc`), under
//! `sv_rust_debris` (default 1): items, weapons or fading models thrown.
//!
//! Kept as compiled: the string tests `if (self.message)` and the like
//! are on the string reference, so an empty text that is set counts as
//! set; `self.model = ""` without `setmodel` when there is no broken
//! model; the respawn time's sum taken before `random_2()` is called.

use super::{arg, ent, qdiv, vec3};
use crate::vm::{Rule, RuleEnv, RuleRun, Vm};
use rexuiz_game::quakec::bitand;

/// What a `void` function leaves in `OFS_RETURN`.
fn void(env: &RuleEnv) -> anyhow::Result<Option<[u32; 3]>> {
    Ok(Some([env.vm.globals[0]; 3]))
}

/// `CHAN_AUTO`, `VOL_BASE`, `ATTN_NORM`.
const CHAN_AUTO: f32 = 0.0;
const VOL_BASE: f32 = f32::from_bits(0x3f33_3333);
const ATTN_NORM: f32 = 0.5;
/// `DEATH_HURTTRIGGER`.
const DEATH_HURTTRIGGER: f32 = 10003.0;
/// `VM_SOLID_NOT`, `VM_SOLID_BSP`.
const SOLID_NOT: f32 = 0.0;
const SOLID_BSP: f32 = 4.0;

/// `void(void) func_breakable_colormod`: with spawn flag 2, red below a
/// quarter of its health, white above three quarters, between the two
/// from red to yellow.
pub(super) const FUNC_BREAKABLE_COLORMOD: Rule = Rule {
    function: "func_breakable_colormod",
    cvar: "sv_rust_breakables",
    code: 0xb132abe5ed5e025,
    parms: &[],
    returns: 0,
    fields: &["spawnflags", "health", "max_health", "colormod"],
    globals: &["self"],
    calls: &[],
    strings: &[],
    run: RuleRun::Acts(|env, _| {
        let me = env.global(0);
        if bitand(env.field_float(me, 0)?, 2) == 0.0 {
            return void(env);
        }
        let h = qdiv(env.field_float(me, 1)?, env.field_float(me, 2)?);
        let c = if h < 0.25 {
            [1.0, 0.0, 0.0]
        } else if h <= 0.75 {
            // `'1 0 0' + '0 1 0' * (2 * h - 0.5)`.
            let x = 2.0 * h - 0.5;
            [1.0 + 0.0 * x, 0.0 + 1.0 * x, 0.0 + 0.0 * x]
        } else {
            [1.0; 3]
        };
        env.set_field_vec(me, 3, c)?;
        void(env)
    }),
};

/// `void(void) func_breakable_look_destroyed`: its broken model in its
/// box (set on the box's middle and floor when at the map's origin), or
/// none; not solid; the bots' waypoints relinked.
pub(super) const FUNC_BREAKABLE_LOOK_DESTROYED: Rule = Rule {
    function: "func_breakable_look_destroyed",
    cvar: "sv_rust_breakables",
    code: 0xbf1c9617f02ff3b5,
    parms: &[],
    returns: 0,
    fields: &["mdl_dead", "model", "solid", "origin", "mins", "maxs", "absmin", "absmax"],
    globals: &["self"],
    calls: &["waypoint_relink_door", "setmodel", "setsize", "setorigin"],
    strings: &[""],
    run: RuleRun::Acts(|env, _| {
        let me = env.global(0);
        let dead = env.field(me, 0)?;
        if env.vm.string(dead as i32).is_empty() {
            env.set_field(me, 1, env.string(0)[0])?;
        } else {
            let (mins, maxs) = (env.field_vector(me, 4)?, env.field_vector(me, 5)?);
            env.call(1, &[ent(me), [dead, 0, 0]])?;
            let me = env.global(0);
            env.call(2, &[ent(me), mins, maxs])?;
            let me = env.global(0);
            if env.field_vec(me, 3)? == [0.0; 3] {
                let floor = env.field_vec(me, 6)?[2];
                let (lo, hi) = (env.field_vec(me, 6)?, env.field_vec(me, 7)?);
                let middle = [(hi[0] + lo[0]) * 0.5, (hi[1] + lo[1]) * 0.5, (hi[2] + lo[2]) * 0.5];
                env.call(3, &[ent(me), vec3(middle)])?;
                let me = env.global(0);
                let mut o = env.field_vec(me, 3)?;
                o[2] = floor;
                env.set_field_vec(me, 3, o)?;
            }
        }
        let me = env.global(0);
        env.set_field_float(me, 2, SOLID_NOT)?;
        let origin = env.field_vector(me, 3)?;
        env.call(0, &[ent(me), origin])?;
        void(env)
    }),
};

/// `void(void) func_breakable_look_restore`: its model back, solid as
/// at first; the bots' waypoints relinked.
pub(super) const FUNC_BREAKABLE_LOOK_RESTORE: Rule = Rule {
    function: "func_breakable_look_restore",
    cvar: "sv_rust_breakables",
    code: 0x469d477ff29715b7,
    parms: &[],
    returns: 0,
    fields: &["mdl", "solid", "oldsolid", "origin"],
    globals: &["self"],
    calls: &["setmodel", "model_setup_size", "waypoint_relink_door"],
    strings: &[],
    run: RuleRun::Acts(|env, _| {
        let me = env.global(0);
        env.call(0, &[ent(me), [env.field(me, 0)?, 0, 0]])?;
        let me = env.global(0);
        env.call(1, &[ent(me)])?;
        let me = env.global(0);
        env.set_field(me, 1, env.field(me, 2)?)?;
        let origin = env.field_vector(me, 3)?;
        env.call(2, &[ent(me), origin])?;
        void(env)
    }),
};

/// `void(entity attacker, entity inflictor) func_breakable_meodp_death`:
/// broken by a MEODP buff (all its health, `DEATH_RM_MEODP`, at its
/// point).
pub(super) const FUNC_BREAKABLE_MEODP_DEATH: Rule = Rule {
    function: "func_breakable_meodp_death",
    cvar: "sv_rust_breakables",
    code: 0x867385990e3093fc,
    parms: &[1, 1],
    returns: 0,
    fields: &["health", "meodp_point", "origin"],
    globals: &["self", "DEATH_RM_MEODP"],
    calls: &["damage"],
    strings: &[],
    run: RuleRun::Acts(|env, a| {
        let me = env.global(0);
        let health = [env.field(me, 0)?, 0, 0];
        let point = env.field(me, 1)?;
        let at = env.field_vector(point, 2)?;
        env.call(0, &[ent(me), a[1], a[0], health, [env.global(1), 0, 0], at, [0; 3]])?;
        void(env)
    }),
};

/// `void(void) func_breakable_behave_destroyed`: broken (`state` 1),
/// its health back, taking no damage, off the MEODP buff's points.
pub(super) const FUNC_BREAKABLE_BEHAVE_DESTROYED: Rule = Rule {
    function: "func_breakable_behave_destroyed",
    cvar: "sv_rust_breakables",
    code: 0x59944900379ace3f,
    parms: &[],
    returns: 0,
    fields: &["health", "max_health", "takedamage", "event_damage", "state"],
    globals: &["self", "DAMAGE_NO"],
    calls: &["func_breakable_colormod", "rm_buffs_meodp_point_detach"],
    strings: &[],
    run: RuleRun::Acts(|env, _| {
        let me = env.global(0);
        env.set_field(me, 0, env.field(me, 1)?)?;
        env.set_field(me, 2, env.global(1))?;
        env.set_field(me, 3, 0)?;
        env.set_field_float(me, 4, 1.0)?;
        env.call(0, &[])?;
        let me = env.global(0);
        env.call(1, &[ent(me)])?;
        void(env)
    }),
};

/// `void(void) func_breakable_behave_restore`: whole (`state` 0), its
/// health back, owned by no one, taking damage, at its first place, on
/// the MEODP buff's points.
pub(super) const FUNC_BREAKABLE_BEHAVE_RESTORE: Rule = Rule {
    function: "func_breakable_behave_restore",
    cvar: "sv_rust_breakables",
    code: 0x2c2fe75dffc3928c,
    parms: &[],
    returns: 0,
    fields: &["owner", "health", "max_health", "takedamage", "event_damage", "state", "spawnorigin"],
    globals: &["self", "DAMAGE_YES"],
    calls: &["func_breakable_damage", "func_breakable_colormod", "setorigin", "func_breakable_meodp_death", "rm_buffs_meodp_point_attach"],
    strings: &[],
    run: RuleRun::Acts(|env, _| {
        let me = env.global(0);
        env.set_field(me, 0, 0)?;
        env.set_field(me, 1, env.field(me, 2)?)?;
        env.set_field(me, 3, env.global(1))?;
        env.set_field(me, 4, env.function(0))?;
        env.set_field_float(me, 5, 0.0)?;
        env.call(1, &[])?;
        let me = env.global(0);
        env.call(2, &[ent(me), env.field_vector(me, 6)?])?;
        let me = env.global(0);
        env.call(4, &[ent(me), [env.function(3), 0, 0]])?;
        void(env)
    }),
};

/// `void(void) func_breakable_destroyed`: looks and behaves broken.
pub(super) const FUNC_BREAKABLE_DESTROYED: Rule = Rule {
    function: "func_breakable_destroyed",
    cvar: "sv_rust_breakables",
    code: 0xa466631c523c5b94,
    parms: &[],
    returns: 0,
    fields: &[],
    globals: &[],
    calls: &["func_breakable_look_destroyed", "func_breakable_behave_destroyed"],
    strings: &[],
    run: RuleRun::Acts(|env, _| {
        env.call(0, &[])?;
        env.call(1, &[])?;
        void(env)
    }),
};

/// `void(void) func_breakable_restore`: whole again, thinking no more.
pub(super) const FUNC_BREAKABLE_RESTORE: Rule = Rule {
    function: "func_breakable_restore",
    cvar: "sv_rust_breakables",
    code: 0x42c582428943d7b2,
    parms: &[],
    returns: 0,
    fields: &["nextthink"],
    globals: &["self"],
    calls: &["func_breakable_look_restore", "func_breakable_behave_restore"],
    strings: &[],
    run: RuleRun::Acts(|env, _| {
        env.set_field_float(env.global(0), 0, 0.0)?;
        env.call(0, &[])?;
        env.call(1, &[])?;
        void(env)
    }),
};

/// `void(void) func_breakable_launch_napalm`: `napalm_count` napalm
/// flames of its owner's, its owner's team set to `napalm_color`'s
/// meanwhile. An owner that is the world is the QuakeC's (a write to
/// the world).
pub(super) const FUNC_BREAKABLE_LAUNCH_NAPALM: Rule = Rule {
    function: "func_breakable_launch_napalm",
    cvar: "sv_rust_breakables",
    code: 0xbe850d10842c8d5,
    parms: &[],
    returns: 0,
    fields: &["napalm_count", "owner", "team", "napalm_color", "origin", "velocity"],
    globals: &["self"],
    calls: &["team_from_index", "napalm_spawn", "random_spread_vector"],
    strings: &[],
    run: RuleRun::Acts(|env, _| {
        let me = env.global(0);
        let nc = env.field_float(me, 0)?;
        if nc <= 0.0 {
            return void(env);
        }
        let owner = env.field(me, 1)?;
        if owner == 0 {
            return Ok(None);
        }
        let saveteam = env.field(owner, 2)?;
        let team = env.call(0, &[[env.field(me, 3)?, 0, 0]])?[0];
        env.set_field(owner, 2, team)?;
        let mut c = 0.0f32;
        while c < nc {
            let me = env.global(0);
            let (owner, origin) = (env.field(me, 1)?, env.field_vector(me, 4)?);
            let e = env.call(1, &[ent(owner), origin, arg(3.0), arg(f32::from_bits(0x3e19_999a)), arg(DEATH_HURTTRIGGER), arg(180.0), arg(80.0), arg(20.0), arg(1.5)])?[0];
            let v = env.call(2, &[arg(70.0), arg(300.0), arg(300.0), arg(10.0)])?;
            env.set_field_vec(e, 5, v.map(f32::from_bits))?;
            c += 1.0;
        }
        let owner = env.field(env.global(0), 1)?;
        env.set_field(owner, 2, saveteam)?;
        void(env)
    }),
};

/// `void(void) func_breakable_destroy`: broken by its owner (the
/// activator): debris thrown with `func_breakable_debrisforce`, napalm,
/// its sound, its blast (`dmg`), its particles (`cnt`, `count` of
/// them), its coming back after `respawntime` (plus a random part of
/// `respawntimejitter`), and its targets used, its message held back
/// meanwhile.
pub(super) const FUNC_BREAKABLE_DESTROY: Rule = Rule {
    function: "func_breakable_destroy",
    cvar: "sv_rust_breakables",
    code: 0xf3ab1ed9960433f8,
    parms: &[],
    returns: 0,
    fields: &["owner", "noise", "dmg", "dmg_edge", "dmg_radius", "dmg_force", "cnt", "absmin", "absmax", "count", "respawntime", "think", "nextthink", "respawntimejitter", "message"],
    globals: &["self", "activator", "func_breakable_debrisforce", "time", "other"],
    calls: &["debris_throw", "func_breakable_launch_napalm", "func_breakable_destroyed", "vm_sound", "damage_radius", "pointparticles", "func_breakable_restore", "random_2", "trigger_use_targets"],
    strings: &[""],
    run: RuleRun::Acts(|env, _| {
        const NOISE: usize = 1;
        const DMG: usize = 2;
        const CNT: usize = 6;
        const RESPAWNTIME: usize = 10;
        const MESSAGE: usize = 14;
        let me = env.global(0);
        env.set_global(1, env.field(me, 0)?);
        env.call(0, &[vec3(env.global_vec(2))])?;
        env.call(1, &[])?;
        env.call(2, &[])?;
        let me = env.global(0);
        let noise = env.field(me, NOISE)?;
        if Vm::truth(noise) {
            env.call(3, &[ent(me), arg(CHAN_AUTO), [noise, 0, 0], arg(VOL_BASE), arg(ATTN_NORM)])?;
        }
        let me = env.global(0);
        if env.field_true(me, DMG)? {
            let f = |env: &RuleEnv, k: usize| -> anyhow::Result<[u32; 3]> { Ok([env.field(me, k)?, 0, 0]) };
            let args = [ent(me), ent(env.global(1)), f(env, DMG)?, f(env, 3)?, f(env, 4)?, ent(me), f(env, 5)?, arg(0.0), arg(DEATH_HURTTRIGGER), ent(0)];
            env.call(4, &args)?;
        }
        let me = env.global(0);
        if env.field_true(me, CNT)? {
            let (lo, hi) = (env.field_vec(me, 7)?, env.field_vec(me, 8)?);
            let middle = [lo[0] * 0.5 + hi[0] * 0.5, lo[1] * 0.5 + hi[1] * 0.5, lo[2] * 0.5 + hi[2] * 0.5];
            env.call(5, &[[env.field(me, CNT)?, 0, 0], vec3(middle), [0; 3], [env.field(me, 9)?, 0, 0]])?;
        }
        let me = env.global(0);
        if env.field_true(me, RESPAWNTIME)? {
            env.set_field(me, 11, env.function(6))?;
            let at = env.global_float(3) + env.field_float(me, RESPAWNTIME)?;
            let r = f32::from_bits(env.call(7, &[])?[0]);
            let me = env.global(0);
            env.set_field_float(me, 12, at + r * env.field_float(me, 13)?)?;
        }
        let me = env.global(0);
        let old = env.field(me, MESSAGE)?;
        env.set_field(me, MESSAGE, env.string(0)[0])?;
        env.set_global(4, me);
        env.call(8, &[])?;
        let me = env.global(0);
        env.set_field(me, MESSAGE, old)?;
        void(env)
    }),
};

/// `void(entity inflictor, entity attacker, float _damage, float
/// deathtype, vector hitloc, vector force) func_breakable_damage`: not
/// when broken, nor by its own team; its marker pinged, its health
/// down, its colour, and broken below 1 (by the attacker, at the
/// explosion's moment, the force kept for the debris).
pub(super) const FUNC_BREAKABLE_DAMAGE: Rule = Rule {
    function: "func_breakable_damage",
    cvar: "sv_rust_breakables",
    code: 0xc2a20cf5cf6fc952,
    parms: &[1, 1, 1, 1, 3, 3],
    returns: 0,
    fields: &["state", "team", "sprite", "health"],
    globals: &["self", "func_breakable_debrisforce"],
    calls: &["marker_Ping", "func_breakable_colormod", "func_breakable_destroy", "damage_prepare_explosion"],
    strings: &[],
    run: RuleRun::Acts(|env, a| {
        let me = env.global(0);
        if env.field_float(me, 0)? == 1.0 {
            return void(env);
        }
        if env.field_true(me, 1)? && env.field_float(a[1][0], 1)? == env.field_float(me, 1)? {
            return void(env);
        }
        let sprite = env.field(me, 2)?;
        if sprite != 0 {
            env.call(0, &[ent(sprite)])?;
        }
        let me = env.global(0);
        env.set_field_float(me, 3, env.field_float(me, 3)? - f32::from_bits(a[2][0]))?;
        env.call(1, &[])?;
        let me = env.global(0);
        if env.field_float(me, 3)? <= 0.0 {
            env.set_global_vec(1, a[5].map(f32::from_bits));
            env.call(3, &[a[1], [env.function(2), 0, 0]])?;
        }
        void(env)
    }),
};

/// `void(void) func_breakable_reset`: its team back, whole or, with
/// spawn flag 1, broken until used.
pub(super) const FUNC_BREAKABLE_RESET: Rule = Rule {
    function: "func_breakable_reset",
    cvar: "sv_rust_breakables",
    code: 0xb20365e6f9202660,
    parms: &[],
    returns: 0,
    fields: &["team", "team_saved", "spawnflags"],
    globals: &["self"],
    calls: &["func_breakable_look_restore", "func_breakable_behave_destroyed", "func_breakable_behave_restore"],
    strings: &[],
    run: RuleRun::Acts(|env, _| {
        let me = env.global(0);
        env.set_field(me, 0, env.field(me, 1)?)?;
        env.call(0, &[])?;
        let me = env.global(0);
        env.call(if bitand(env.field_float(me, 2)?, 1) != 0.0 { 1 } else { 2 }, &[])?;
        void(env)
    }),
};

/// `void(void) func_breakable_init`: nothing (its guard only).
pub(super) const FUNC_BREAKABLE_INIT: Rule = Rule {
    function: "func_breakable_init",
    cvar: "sv_rust_breakables",
    code: 0x13697bfbdefc911,
    parms: &[],
    returns: 0,
    fields: &[],
    globals: &[],
    calls: &[],
    strings: &[],
    run: RuleRun::Acts(|env, _| void(env)),
};

/// `void(void) spawnfunc_func_breakable`: a breakable brush, 100 health
/// and solid as a BSP by default, its particle effect (`mdl`), its
/// death messages, blast radius 150 and force 200 by default, its
/// models and sound precached, used to come back, then reset; napalm
/// ready if it throws some.
pub(super) const SPAWNFUNC_FUNC_BREAKABLE: Rule = Rule {
    function: "spawnfunc_func_breakable",
    cvar: "sv_rust_breakables",
    code: 0x8f4fcc557ddb4413,
    parms: &[],
    returns: 0,
    fields: &["health", "solid", "oldsolid", "max_health", "mdl", "cnt", "count", "message", "message2", "dmg_radius", "dmg_force", "model", "use", "mdl_dead", "noise", "team_saved", "team", "reset", "spawnorigin", "origin", "napalm_count"],
    globals: &["self"],
    calls: &["func_breakable_init", "model_movable_init", "debris_init", "particleeffectnum", "model_setup", "func_breakable_restore", "precache_model", "precache_sound", "func_breakable_reset", "napalm_init"],
    strings: &["got too close to an explosion", "was pushed into an explosion by"],
    run: RuleRun::Acts(|env, _| {
        const HEALTH: usize = 0;
        const SOLID: usize = 1;
        const MDL: usize = 4;
        const COUNT: usize = 6;
        const MESSAGE: usize = 7;
        const MESSAGE2: usize = 8;
        const MDL_DEAD: usize = 13;
        const NOISE: usize = 14;
        env.call(0, &[])?;
        env.call(1, &[])?;
        env.call(2, &[])?;
        let me = env.global(0);
        if !env.field_true(me, HEALTH)? {
            env.set_field_float(me, HEALTH, 100.0)?;
        }
        if !env.field_true(me, SOLID)? {
            env.set_field_float(me, SOLID, SOLID_BSP)?;
        }
        env.set_field(me, 2, env.field(me, SOLID)?)?;
        env.set_field(me, 3, env.field(me, HEALTH)?)?;
        let mdl = env.field(me, MDL)?;
        if !env.vm.string(mdl as i32).is_empty() {
            let n = env.call(3, &[[mdl, 0, 0]])?[0];
            env.set_field(me, 5, n)?;
        }
        let me = env.global(0);
        if env.field_float(me, COUNT)? == 0.0 {
            env.set_field_float(me, COUNT, 1.0)?;
        }
        if !Vm::truth(env.field(me, MESSAGE)?) {
            env.set_field(me, MESSAGE, env.string(0)[0])?;
        }
        if !Vm::truth(env.field(me, MESSAGE2)?) {
            env.set_field(me, MESSAGE2, env.string(1)[0])?;
        }
        if !env.field_true(me, 9)? {
            env.set_field_float(me, 9, 150.0)?;
        }
        if !env.field_true(me, 10)? {
            env.set_field_float(me, 10, 200.0)?;
        }
        env.set_field(me, MDL, env.field(me, 11)?)?;
        env.call(4, &[])?;
        let me = env.global(0);
        env.set_field(me, 12, env.function(5))?;
        let dead = env.field(me, MDL_DEAD)?;
        if Vm::truth(dead) {
            env.call(6, &[[dead, 0, 0]])?;
        }
        let me = env.global(0);
        let noise = env.field(me, NOISE)?;
        if Vm::truth(noise) {
            env.call(7, &[[noise, 0, 0]])?;
        }
        let me = env.global(0);
        env.set_field(me, 15, env.field(me, 16)?)?;
        env.set_field(me, 17, env.function(8))?;
        env.set_field_vec(me, 18, env.field_vec(me, 19)?)?;
        env.call(8, &[])?;
        let me = env.global(0);
        if env.field_float(me, 20)? > 0.0 {
            env.call(9, &[])?;
        }
        void(env)
    }),
};

// The debris (`server/debris.qc`), under `sv_rust_debris`: what
// breakable things throw when broken (items, weapons, or models that
// fade), its defaults and the precaching of its models.

/// `VM_MOVETYPE_BOUNCE`.
const MOVETYPE_BOUNCE: f32 = 10.0;
/// `TRACE_MOVE_WORLDONLY`, `CULLTRACEMODE_NONE`, `DEBRIS_CLIPGROUP`.
const TRACE_MOVE_WORLDONLY: f32 = 3.0;
const CULLTRACEMODE_NONE: f32 = 4.0;
const DEBRIS_CLIPGROUP: f32 = 2000.0;

/// `void(void) debris_setup`: the debris defaults: bouncing, not
/// solid, thrown up at 140 give or take 70 on each axis, spinning up to
/// 600, lasting 3.5 give or take 2.5 seconds, fading in one.
pub(super) const DEBRIS_SETUP: Rule = Rule {
    function: "debris_setup",
    cvar: "sv_rust_debris",
    code: 0xb2769665aff1a481,
    parms: &[],
    returns: 0,
    fields: &["debrismovetype", "debrissolid", "debrisvelocity", "debrisvelocityjitter", "debrisavelocityjitter", "debristime", "debristimejitter", "debrisfadetime"],
    globals: &["self"],
    calls: &[],
    strings: &[],
    run: RuleRun::Acts(|env, _| {
        let me = env.global(0);
        if !env.field_true(me, 0)? {
            env.set_field_float(me, 0, MOVETYPE_BOUNCE)?;
        }
        if !env.field_true(me, 1)? {
            env.set_field_float(me, 1, SOLID_NOT)?;
        }
        for (k, v) in [(2, [0.0, 0.0, 140.0]), (3, [70.0; 3]), (4, [600.0; 3])] {
            if env.field_vec(me, k)? == [0.0; 3] {
                env.set_field_vec(me, k, v)?;
            }
        }
        for (k, v) in [(5, 3.5), (6, 2.5), (7, 1.0)] {
            if !env.field_true(me, k)? {
                env.set_field_float(me, k, v)?;
            }
        }
        void(env)
    }),
};

/// `void(string _debris) debris_precache`: each word of the list
/// precached: an item by spawning one (`noalign`) and removing it, a
/// weapon by its own precache, else a model.
pub(super) const DEBRIS_PRECACHE: Rule = Rule {
    function: "debris_precache",
    cvar: "sv_rust_debris",
    code: 0x3e1902cbb1295d99,
    parms: &[1],
    returns: 0,
    fields: &["noalign", "weapon"],
    globals: &["self"],
    calls: &["str_car", "item_spawnfunc_for", "spawn", "remove", "str_cdr", "weapon_info_by_name", "weapon_precache", "precache_model"],
    strings: &[],
    run: RuleRun::Acts(|env, a| {
        let oldself = env.global(0);
        let mut list = a[0];
        loop {
            let s = env.call(0, &[list])?;
            if env.vm.string(s[0] as i32).is_empty() {
                break;
            }
            let spawnfunc = env.call(1, &[s])?[0];
            if Vm::truth(spawnfunc) {
                let e = env.call(2, &[])?[0];
                env.set_global(0, e);
                env.set_field_float(e, 0, 1.0)?;
                env.call_function(spawnfunc as usize, &[])?;
                let me = env.global(0);
                env.call(3, &[ent(me)])?;
            } else {
                let e = env.call(5, &[s])?[0];
                if Vm::truth(e) {
                    env.call(6, &[[env.field(e, 1)?, 0, 0]])?;
                } else {
                    env.call(7, &[s])?;
                }
            }
            list = env.call(4, &[list])?;
        }
        env.set_global(0, oldself);
        void(env)
    }),
};

/// `void(void) debris_init`: `sv_breakable_debris` read, the defaults
/// set, the debris precached.
pub(super) const DEBRIS_INIT: Rule = Rule {
    function: "debris_init",
    cvar: "sv_rust_debris",
    code: 0xd1ed26fff53a9351,
    parms: &[],
    returns: 0,
    fields: &["debris"],
    globals: &["self", "sv_breakable_debris"],
    calls: &["cvar", "debris_setup", "debris_precache"],
    strings: &["sv_breakable_debris"],
    run: RuleRun::Acts(|env, _| {
        let v = env.call(0, &[env.string(0)])?[0];
        env.set_global(1, v);
        env.call(1, &[])?;
        let me = env.global(0);
        env.call(2, &[[env.field(me, 0)?, 0, 0]])?;
        void(env)
    }),
};

/// `void(void) debris_disable`: no model debris any more.
pub(super) const DEBRIS_DISABLE: Rule = Rule {
    function: "debris_disable",
    cvar: "sv_rust_debris",
    code: 0x563b443ba3caca5d,
    parms: &[],
    returns: 0,
    fields: &[],
    globals: &["sv_breakable_debris"],
    calls: &[],
    strings: &[],
    run: RuleRun::Acts(|env, _| {
        env.set_global_float(0, 0.0);
        void(env)
    }),
};

/// `void(string debrisname, vector force) debris_launch`: one piece of
/// debris: an item (dropped) or a weapon (dropped) at the middle of the
/// breakable thing, or, with `sv_breakable_debris`, a model (a name
/// with a slash or a dot) somewhere in its box, out of the world's
/// solid (or above the box; else none), spinning and fading; thrown
/// with the breakable thing's speed and its jitter, plus the force
/// times `debrisdamageforcescale`.
pub(super) const DEBRIS_LAUNCH: Rule = Rule {
    function: "debris_launch",
    cvar: "sv_rust_debris",
    code: 0x2240a183aec9926f,
    parms: &[1, 3],
    returns: 0,
    fields: &[
        "absmin", "absmax", "classname", "weapon", "velocity", "debrisvelocity", "debrisvelocityjitter", "debrisdamageforcescale", "culltracemode", "mins", "maxs", "origin", "movetype",
        "debrismovetype", "solid", "debrissolid", "skin", "debrisskin", "colormap", "owner", "avelocity", "debrisavelocityjitter", "clipgroup", "damageforcescale", "reset", "debristime",
        "debristimejitter", "debrisfadetime",
    ],
    globals: &["self", "sv_breakable_debris", "time"],
    calls: &[
        "spawn", "vm_strstrofs", "item_spawnfunc_for", "setorigin", "weapon_info_by_name", "weapon_defaultspawnfunc", "remove", "random", "setmodel", "entity_move_out_of_solid_with_type", "stdproc_remove",
        "random_2", "entity_fade_setup",
    ],
    strings: &["/", "droppeditem", "droppedweapon", "."],
    run: RuleRun::Acts(|env, a| {
        const ABSMIN: usize = 0;
        const ABSMAX: usize = 1;
        const CLASSNAME: usize = 2;
        const VELOCITY: usize = 4;
        const MINS: usize = 9;
        const MAXS: usize = 10;
        const ORIGIN: usize = 11;
        let (name, force) = (a[0], a[1].map(f32::from_bits));
        let dbr = env.call(0, &[])?[0];
        let haveslash = f32::from_bits(env.call(1, &[name, env.string(0), arg(0.0)])?[0]) >= 0.0;
        let middle = |env: &RuleEnv| -> anyhow::Result<[f32; 3]> {
            let me = env.global(0);
            let (lo, hi) = (env.field_vec(me, ABSMIN)?, env.field_vec(me, ABSMAX)?);
            Ok([(lo[0] + hi[0]) * 0.5, (lo[1] + hi[1]) * 0.5, (lo[2] + hi[2]) * 0.5])
        };
        let spawnfunc = if haveslash { 0 } else { env.call(2, &[name])?[0] };
        let weapon = if haveslash || Vm::truth(spawnfunc) { 0 } else { env.call(4, &[name])?[0] };
        if Vm::truth(spawnfunc) || Vm::truth(weapon) {
            let at = middle(env)?;
            env.call(3, &[ent(dbr), vec3(at)])?;
            let oldself = env.global(0);
            env.set_global(0, dbr);
            if Vm::truth(spawnfunc) {
                env.set_field(dbr, CLASSNAME, env.string(1)[0])?;
                env.call_function(spawnfunc as usize, &[])?;
            } else {
                env.set_field(dbr, CLASSNAME, env.string(2)[0])?;
                env.call(5, &[[env.field(weapon, 3)?, 0, 0]])?;
            }
            env.set_global(0, oldself);
        } else if Vm::truth(env.global(1)) {
            if !haveslash && f32::from_bits(env.call(1, &[name, env.string(3), arg(0.0)])?[0]) < 0.0 {
                env.call(6, &[ent(dbr)])?;
                return void(env);
            }
            let me = env.global(0);
            let mut o = env.field_vec(me, ABSMIN)?;
            for axis in 0..3 {
                let r = f32::from_bits(env.call(7, &[])?[0]);
                let me = env.global(0);
                let d = env.field_vec(me, ABSMAX)?[axis] - env.field_vec(me, ABSMIN)?[axis];
                let mut unit = [0.0f32; 3];
                unit[axis] = 1.0;
                let term = unit.map(|c| c * r).map(|c| c * d);
                o = [o[0] + term[0], o[1] + term[1], o[2] + term[2]];
            }
            env.call(3, &[ent(dbr), vec3(o)])?;
            env.call(8, &[ent(dbr), name])?;
            if !Vm::truth(env.call(9, &[ent(dbr), arg(TRACE_MOVE_WORLDONLY)])?[0]) {
                let me = env.global(0);
                let origin = env.field_vec(dbr, ORIGIN)?;
                // `origin - '0 0 1' * mins_z + '0 0 1' * self.maxs_z`.
                let (low, high) = (env.field_vec(dbr, MINS)?[2], env.field_vec(me, MAXS)?[2]);
                let down = [0.0f32, 0.0, 1.0].map(|c| c * low);
                let up = [0.0f32, 0.0, 1.0].map(|c| c * high);
                let at = [origin[0] - down[0] + up[0], origin[1] - down[1] + up[1], origin[2] - down[2] + up[2]];
                env.call(3, &[ent(dbr), vec3(at)])?;
                if !Vm::truth(env.call(9, &[ent(dbr), arg(TRACE_MOVE_WORLDONLY)])?[0]) {
                    env.call(6, &[ent(dbr)])?;
                    return void(env);
                }
            }
            let me = env.global(0);
            env.set_field(dbr, 12, env.field(me, 13)?)?;
            env.set_field(dbr, 14, env.field(me, 15)?)?;
            env.set_field(dbr, 16, env.field(me, 17)?)?;
            env.set_field(dbr, 18, env.field(me, 18)?)?;
            env.set_field(dbr, 19, me)?;
            for axis in 0..3 {
                let r = f32::from_bits(env.call(7, &[])?[0]);
                let me = env.global(0);
                let mut v = env.field_vec(dbr, 20)?;
                v[axis] = r * env.field_vec(me, 21)?[axis];
                env.set_field_vec(dbr, 20, v)?;
            }
            env.set_field_float(dbr, 22, DEBRIS_CLIPGROUP)?;
            let me = env.global(0);
            env.set_field(dbr, 23, env.field(me, 7)?)?;
            env.set_field(dbr, 24, env.function(10))?;
            let start = env.global_float(2) + env.field_float(me, 25)?;
            let r = f32::from_bits(env.call(11, &[])?[0]);
            let me = env.global(0);
            let until = start + r * env.field_float(me, 26)?;
            env.call(12, &[ent(dbr), arg(until), [env.field(me, 27)?, 0, 0]])?;
        }
        for axis in 0..3 {
            let me = env.global(0);
            let base = env.field_vec(me, 5)?[axis];
            let jitter = env.field_vec(me, 6)?[axis];
            let r = f32::from_bits(env.call(11, &[])?[0]);
            let mut v = env.field_vec(dbr, VELOCITY)?;
            v[axis] = base + jitter * r;
            env.set_field_vec(dbr, VELOCITY, v)?;
        }
        let me = env.global(0);
        let scale = env.field_float(me, 7)?;
        let v = env.field_vec(dbr, VELOCITY)?;
        env.set_field_vec(dbr, VELOCITY, [v[0] + force[0] * scale, v[1] + force[1] * scale, v[2] + force[2] * scale])?;
        env.set_field_float(dbr, 8, CULLTRACEMODE_NONE)?;
        void(env)
    }),
};
