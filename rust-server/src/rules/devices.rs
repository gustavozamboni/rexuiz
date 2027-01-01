//! Map devices: the dynamic lights (`server/dynlight.qc`), run in
//! Rust under `sv_rust_dynlights`: their spawning, switching on and
//! off (their model with them), and their sending only to clients
//! within 2000 units; and the shooters (`server/shooter.qc`), under
//! `sv_rust_shooters`: entities firing an HLAC shot, a rocket or a
//! grenade when used; and the lightning arcs, blasts, model effects
//! and shockwaves of `server/effect.qc` (`sv_rust_model_effects`). All
//! default to 1; 0 leaves them to the QuakeC.

use super::{arg, ent, qdiv, vec3};
use crate::vm::{Rule, RuleEnv, RuleRun, Vm};
use rexuiz_assets::math;
use rexuiz_game::quakec::max;

/// What a `void` function leaves in `OFS_RETURN`.
fn void(env: &RuleEnv) -> anyhow::Result<Option<[u32; 3]>> {
    Ok(Some([env.vm.globals[0]; 3]))
}

/// `vlen` (builtin 12): the length in double, rounded to single.
fn vlen(v: [f32; 3]) -> f32 {
    let v = v.map(f64::from);
    (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt() as f32
}

/// `PFLAGS_FULLDYNAMIC`.
const PFLAGS_FULLDYNAMIC: f32 = 128.0;
/// `VM_EF_NODEPTHTEST`.
const EF_NODEPTHTEST: f32 = 8192.0;

/// `float(void) dynlight_customize`: sent only to clients within
/// 2000 units.
pub(super) const DYNLIGHT_CUSTOMIZE: Rule = Rule {
    function: "dynlight_customize",
    cvar: "sv_rust_dynlights",
    code: 0xc5b164bade48cc72,
    parms: &[],
    returns: 1,
    fields: &["origin"],
    globals: &["self", "other"],
    calls: &[],
    strings: &[],
    run: RuleRun::Acts(|env, _| {
        let a = env.field_vec(env.global(0), 0)?;
        let b = env.field_vec(env.global(1), 0)?;
        let far = vlen([a[0] - b[0], a[1] - b[1], a[2] - b[2]]) > 2000.0;
        Ok(Some(arg(if far { 0.0 } else { 1.0 })))
    }),
};

/// `void(void) dynlight_on`: lit at its radius (`dmg`), its model
/// shown.
pub(super) const DYNLIGHT_ON: Rule = Rule {
    function: "dynlight_on",
    cvar: "sv_rust_dynlights",
    code: 0xd584edda7e5ba525,
    parms: &[],
    returns: 0,
    fields: &["light_lev", "dmg", "enemy", "weaponmodel"],
    globals: &["self"],
    calls: &["setmodel"],
    strings: &[],
    run: RuleRun::Acts(|env, _| {
        let me = env.global(0);
        env.set_field(me, 0, env.field(me, 1)?)?;
        let enemy = env.field(me, 2)?;
        if enemy != 0 {
            let model = env.field(me, 3)?;
            if !env.vm.string(model as i32).is_empty() {
                env.call(0, &[ent(enemy), [model, 0, 0]])?;
            }
        }
        void(env)
    }),
};

/// `void(void) dynlight_off`: out, its model hidden.
pub(super) const DYNLIGHT_OFF: Rule = Rule {
    function: "dynlight_off",
    cvar: "sv_rust_dynlights",
    code: 0xb917ca171129f332,
    parms: &[],
    returns: 0,
    fields: &["light_lev", "enemy"],
    globals: &["self"],
    calls: &["setmodel"],
    strings: &[""],
    run: RuleRun::Acts(|env, _| {
        let me = env.global(0);
        env.set_field_float(me, 0, 0.0)?;
        let enemy = env.field(me, 1)?;
        if enemy != 0 {
            env.call(0, &[ent(enemy), env.string(0)])?;
        }
        void(env)
    }),
};

/// `void(void) dynlight_use`: switched.
pub(super) const DYNLIGHT_USE: Rule = Rule {
    function: "dynlight_use",
    cvar: "sv_rust_dynlights",
    code: 0x9206fd67aeb35c99,
    parms: &[],
    returns: 0,
    fields: &["light_lev"],
    globals: &["self"],
    calls: &["dynlight_on", "dynlight_off"],
    strings: &[],
    run: RuleRun::Acts(|env, _| {
        let lit = env.field_float(env.global(0), 0)? != 0.0;
        env.call(if lit { 1 } else { 0 }, &[])?;
        void(env)
    }),
};

/// `void(void) dynlight_reset`: off if targeted by name, else on.
pub(super) const DYNLIGHT_RESET: Rule = Rule {
    function: "dynlight_reset",
    cvar: "sv_rust_dynlights",
    code: 0x9a382d63937641a7,
    parms: &[],
    returns: 0,
    fields: &["targetname"],
    globals: &["self"],
    calls: &["dynlight_off", "dynlight_on"],
    strings: &[],
    run: RuleRun::Acts(|env, _| {
        let named = !env.vm.string(env.field(env.global(0), 0)? as i32).is_empty();
        env.call(if named { 0 } else { 1 }, &[])?;
        void(env)
    }),
};

/// `void(void) spawnfunc_dynlight`: a light of radius `light_lev`
/// (200 if unset) and colour `color` (white if unset), with its model
/// (`weaponmodel`) on an entity attached to it, then reset.
pub(super) const SPAWNFUNC_DYNLIGHT: Rule = Rule {
    function: "spawnfunc_dynlight",
    cvar: "sv_rust_dynlights",
    code: 0x3510febe6ee778ab,
    parms: &[],
    returns: 0,
    fields: &["light_lev", "color", "pflags", "dmg", "use", "customizeentityforclient", "effects", "weaponmodel", "enemy", "solid", "reset"],
    globals: &["self"],
    calls: &["dynlight_use", "dynlight_customize", "precache_model", "spawn", "setattachment", "dynlight_reset"],
    strings: &[""],
    run: RuleRun::Acts(|env, _| {
        let me = env.global(0);
        if !env.field_true(me, 0)? {
            env.set_field_float(me, 0, 200.0)?;
        }
        if env.field_vec(me, 1)? == [0.0; 3] {
            env.set_field_vec(me, 1, [1.0; 3])?;
        }
        env.set_field_float(me, 2, PFLAGS_FULLDYNAMIC)?;
        env.set_field(me, 3, env.field(me, 0)?)?;
        env.set_field(me, 4, env.function(0))?;
        env.set_field(me, 5, env.function(1))?;
        env.set_field_float(me, 6, EF_NODEPTHTEST)?;
        let model = env.field(me, 7)?;
        if !env.vm.string(model as i32).is_empty() {
            env.call(2, &[[model, 0, 0]])?;
            let me = env.global(0);
            let e = env.call(3, &[])?[0];
            env.set_field(me, 8, e)?;
            let me = env.global(0);
            let e = env.field(me, 8)?;
            env.call(4, &[ent(e), ent(me), env.string(0)])?;
        }
        let me = env.global(0);
        // `VM_SOLID_NOT`.
        env.set_field_float(me, 9, 0.0)?;
        env.set_field_float(me, 0, 0.0)?;
        env.set_field(me, 10, env.function(5))?;
        env.call(5, &[])?;
        void(env)
    }),
};

// The shooters (`server/shooter.qc`), under `sv_rust_shooters`: map
// entities that fire a weapon's projectile when used, towards their
// target or along their angles.

/// `INITPRIO_FINDTARGET`.
const INITPRIO_FINDTARGET: f32 = 4.0;

/// `void(void) shooter_setup`: the shooter's target (by name), or
/// else its direction from its angles, `z` negated as `0 - z`.
pub(super) const SHOOTER_SETUP: Rule = Rule {
    function: "shooter_setup",
    cvar: "sv_rust_shooters",
    code: 0xe58fdb7c8a9f0855,
    parms: &[],
    returns: 0,
    fields: &["target", "enemy", "targetname", "angles", "movedir"],
    globals: &["self", "v_forward"],
    calls: &["find", "makevectors"],
    strings: &[],
    run: RuleRun::Acts(|env, _| {
        let me = env.global(0);
        let target = env.field(me, 0)?;
        if !env.vm.string(target as i32).is_empty() {
            let found = env.call(0, &[ent(0), [env.field_ofs(2), 0, 0], [target, 0, 0]])?[0];
            env.set_field(me, 1, found)?;
        }
        let me = env.global(0);
        if env.field(me, 1)? == 0 {
            env.call(1, &[env.field_vector(me, 3)?])?;
            let me = env.global(0);
            let forward = env.global_vec(1);
            env.set_field_vec(me, 4, forward)?;
            let mut d = env.field_vec(me, 4)?;
            d[2] = 0.0 - d[2];
            env.set_field_vec(me, 4, d)?;
        }
        void(env)
    }),
};

/// What tells the three shooters apart.
struct Shooter {
    /// Aims along `movedir` without an `enemy` (the plasma one); the
    /// others aim at their `enemy`, the world's origin without one.
    movedir_without_enemy: bool,
    /// Grenades: `g_balance_grenadelauncher_primary_bounce` (global
    /// 9) chooses the bouncing grenade, `VM_MOVETYPE_BOUNCE`,
    /// `weapon_grenadelauncher_touch2` (call 6) and
    /// `projectile_explode` (call 7).
    bounces: bool,
    projectile: f32,
    effect: f32,
    weapon: f32,
}

/// `VM_MOVETYPE_FLY`, `VM_MOVETYPE_TOSS`, `VM_MOVETYPE_BOUNCE`.
const MOVETYPE_FLY: f32 = 5.0;
const MOVETYPE_TOSS: f32 = 6.0;
const MOVETYPE_BOUNCE: f32 = 10.0;

/// A shooter's use: its muzzle flash, then a projectile of the
/// activator's, owned by no one, from the shooter's origin, with the
/// weapon's damage, speed and lifetime (globals 3 to 8).
fn shoot(env: &mut RuleEnv, s: &Shooter) -> anyhow::Result<Option<[u32; 3]>> {
    const ENEMY: usize = 0;
    const ORIGIN: usize = 1;
    const MOVEDIR: usize = 2;
    const OWNER: usize = 3;
    const VELOCITY: usize = 4;
    const TOUCH: usize = 5;
    const THINK: usize = 6;
    const NEXTTHINK: usize = 7;
    let me = env.global(0);
    let enemy = env.field(me, ENEMY)?;
    let v = if s.movedir_without_enemy && enemy == 0 {
        env.field_vec(me, MOVEDIR)?
    } else {
        let to = env.field_vec(enemy, ORIGIN)?;
        let from = env.field_vec(me, ORIGIN)?;
        math::normalize([to[0] - from[0], to[1] - from[1], to[2] - from[2]])
    };
    let effect = env.call(0, &[env.string(0)])?;
    let origin = env.field_vector(env.global(0), ORIGIN)?;
    env.call(1, &[effect, origin, vec3(v.map(|c| c * 1000.0)), arg(1.0)])?;
    let bounce = |env: &RuleEnv| s.bounces && Vm::truth(env.global(9));
    let kind = if bounce(env) { s.projectile + 1.0 } else { s.projectile };
    let activator = env.global(1);
    let missile = env.call(2, &[arg(1.0), arg(kind), arg(1.0), ent(activator)])?[0];
    env.set_field(missile, OWNER, 0)?;
    let movetype = if !s.bounces { MOVETYPE_FLY } else if bounce(env) { MOVETYPE_BOUNCE } else { MOVETYPE_TOSS };
    let origin = env.field_vector(env.global(0), ORIGIN)?;
    let g = |env: &RuleEnv, k: usize| [env.global(k), 0, 0];
    env.call(3, &[ent(missile), origin, arg(s.effect), arg(s.weapon), g(env, 3), g(env, 4), g(env, 5), g(env, 6), arg(0.0), arg(movetype)])?;
    let speed = env.global_float(7);
    env.set_field_vec(missile, VELOCITY, v.map(|c| c * speed))?;
    let touch = if bounce(env) { env.function(6) } else { env.function(4) };
    env.set_field(missile, TOUCH, touch)?;
    let think = if bounce(env) { env.function(7) } else { env.function(5) };
    env.set_field(missile, THINK, think)?;
    env.set_field_float(missile, NEXTTHINK, env.global_float(2) + env.global_float(8))?;
    void(env)
}

/// `void(void) shooter_plasma_use`: an HLAC shot.
pub(super) const SHOOTER_PLASMA_USE: Rule = Rule {
    function: "shooter_plasma_use",
    cvar: "sv_rust_shooters",
    code: 0x15aea695e57a3dd9,
    parms: &[],
    returns: 0,
    fields: &["enemy", "origin", "movedir", "owner", "velocity", "touch", "think", "nextthink"],
    globals: &["self", "activator", "time", "g_balance_hlac_primary_damage", "g_balance_hlac_primary_edgedamage", "g_balance_hlac_primary_radius", "g_balance_hlac_primary_force", "g_balance_hlac_primary_speed", "g_balance_hlac_primary_lifetime"],
    calls: &["particleeffectnum", "pointparticles", "projectile", "projectile_setup", "projectile_touch_explode", "stdproc_remove"],
    strings: &["laser_muzzleflash"],
    // `PROJECTILE_HLAC`, `EFFECT_IMPACT_LASER`, `WEAPON_HLAC`.
    run: RuleRun::Acts(|env, _| shoot(env, &Shooter { movedir_without_enemy: true, bounces: false, projectile: 14.0, effect: 3.0, weapon: 13.0 })),
};

/// `void(void) shooter_rocket_use`: a rocket.
pub(super) const SHOOTER_ROCKET_USE: Rule = Rule {
    function: "shooter_rocket_use",
    cvar: "sv_rust_shooters",
    code: 0x2124f99c89f7d7e4,
    parms: &[],
    returns: 0,
    fields: &["enemy", "origin", "movedir", "owner", "velocity", "touch", "think", "nextthink"],
    globals: &["self", "activator", "time", "g_balance_rocketlauncher_damage", "g_balance_rocketlauncher_edgedamage", "g_balance_rocketlauncher_radius", "g_balance_rocketlauncher_force", "g_balance_rocketlauncher_speed", "g_balance_rocketlauncher_lifetime"],
    calls: &["particleeffectnum", "pointparticles", "projectile", "projectile_setup", "projectile_touch_explode", "stdproc_remove"],
    strings: &["rocketlauncher_muzzleflash"],
    // `PROJECTILE_ROCKET`, `EFFECT_IMPACT_ROCKET`,
    // `WEAPON_ROCKET_LAUNCHER`.
    run: RuleRun::Acts(|env, _| shoot(env, &Shooter { movedir_without_enemy: false, bounces: false, projectile: 19.0, effect: 5.0, weapon: 9.0 })),
};

/// `void(void) shooter_grenade_use`: a grenade, bouncing or not.
pub(super) const SHOOTER_GRENADE_USE: Rule = Rule {
    function: "shooter_grenade_use",
    cvar: "sv_rust_shooters",
    code: 0x70bb01857fa29293,
    parms: &[],
    returns: 0,
    fields: &["enemy", "origin", "movedir", "owner", "velocity", "touch", "think", "nextthink"],
    globals: &["self", "activator", "time", "g_balance_grenadelauncher_primary_damage", "g_balance_grenadelauncher_primary_edgedamage", "g_balance_grenadelauncher_primary_radius", "g_balance_grenadelauncher_primary_force", "g_balance_grenadelauncher_primary_speed", "g_balance_grenadelauncher_primary_lifetime", "g_balance_grenadelauncher_primary_bounce"],
    calls: &["particleeffectnum", "pointparticles", "projectile", "projectile_setup", "projectile_touch_explode", "stdproc_remove", "weapon_grenadelauncher_touch2", "projectile_explode"],
    strings: &["grenadelauncher_muzzleflash"],
    // `PROJECTILE_GRENADE` (`+ 1` bouncing), `EFFECT_IMPACT_GRENADE`,
    // `WEAPON_GRENADE_LAUNCHER`.
    run: RuleRun::Acts(|env, _| shoot(env, &Shooter { movedir_without_enemy: false, bounces: true, projectile: 10.0, effect: 4.0, weapon: 4.0 })),
};

/// The shooters' spawn functions: their use, and their target found
/// once the map is set.
macro_rules! shooter_spawn {
    ($name:ident, $function:literal, $code:literal, $use:literal) => {
        #[doc = concat!("`void(void) ", $function, "`.")]
        pub(super) const $name: Rule = Rule {
            function: $function,
            cvar: "sv_rust_shooters",
            code: $code,
            parms: &[],
            returns: 0,
            fields: &["use"],
            globals: &["self"],
            calls: &[$use, "shooter_setup", "entity_initialize"],
            strings: &[],
            run: RuleRun::Acts(|env, _| {
                let me = env.global(0);
                env.set_field(me, 0, env.function(0))?;
                let me = env.global(0);
                env.call(2, &[ent(me), [env.function(1), 0, 0], arg(INITPRIO_FINDTARGET)])?;
                void(env)
            }),
        };
    };
}
shooter_spawn!(SPAWNFUNC_SHOOTER_PLASMA, "spawnfunc_shooter_plasma", 0xd65f634a386fc313, "shooter_plasma_use");
shooter_spawn!(SPAWNFUNC_SHOOTER_ROCKET, "spawnfunc_shooter_rocket", 0xb84982941af9ffd1, "shooter_rocket_use");
shooter_spawn!(SPAWNFUNC_SHOOTER_GRENADE, "spawnfunc_shooter_grenade", 0xeb738dac9ab8eb73, "shooter_grenade_use");

// The effects of `server/effect.qc` not run elsewhere, under
// `sv_rust_model_effects`: lightning arcs, blasts, model effects and
// shockwaves.

/// `NET_TE_CSQC_LIGHTNINGARC`, `NET_TE_CSQC_BLAST`.
const TE_CSQC_LIGHTNINGARC: f32 = 104.0;
const TE_CSQC_BLAST: f32 = 108.0;

/// A temporary entity for everyone: `SVC_TEMPENTITY` (global 1), its
/// kind, then the coordinates, each with `vm_WriteByte` (call 0) and
/// `vm_WriteCoord` (call 1) on `MSG_BROADCAST` (global 0).
fn broadcast_tempentity(env: &mut RuleEnv, kind: f32, coords: &[f32]) -> anyhow::Result<Option<[u32; 3]>> {
    let to = [env.global(0), 0, 0];
    env.call(0, &[to, [env.global(1), 0, 0]])?;
    env.call(0, &[to, arg(kind)])?;
    for &c in coords {
        env.call(1, &[to, arg(c)])?;
    }
    void(env)
}

/// `void(vector from, vector to) effect_lightningarc`.
pub(super) const EFFECT_LIGHTNINGARC: Rule = Rule {
    function: "effect_lightningarc",
    cvar: "sv_rust_model_effects",
    code: 0x8ed2b2983847480c,
    parms: &[3, 3],
    returns: 0,
    fields: &[],
    globals: &["MSG_BROADCAST", "SVC_TEMPENTITY"],
    calls: &["vm_WriteByte", "vm_WriteCoord"],
    strings: &[],
    run: RuleRun::Acts(|env, a| {
        let (from, to) = (a[0].map(f32::from_bits), a[1].map(f32::from_bits));
        broadcast_tempentity(env, TE_CSQC_LIGHTNINGARC, &[from[0], from[1], from[2], to[0], to[1], to[2]])
    }),
};

/// `void(vector loc) effect_blast`.
pub(super) const EFFECT_BLAST: Rule = Rule {
    function: "effect_blast",
    cvar: "sv_rust_model_effects",
    code: 0x4192acc71b6fe603,
    parms: &[3],
    returns: 0,
    fields: &[],
    globals: &["MSG_BROADCAST", "SVC_TEMPENTITY"],
    calls: &["vm_WriteByte", "vm_WriteCoord"],
    strings: &[],
    run: RuleRun::Acts(|env, a| {
        let at = a[0].map(f32::from_bits);
        broadcast_tempentity(env, TE_CSQC_BLAST, &at)
    }),
};

/// `void(string m, float s, float f, vector o, vector v, vector ang,
/// vector angv, float s0, float s2, float a, float t1, float t2)
/// effect_model_spawn`: a model effect for the clients (model `m`,
/// skin `s`, frame `f`, at `o`, moving and turning), its start and end
/// sizes `s0`, `s2` (a size in units over the model's largest extent,
/// or a scale if negated), its alpha, its growing and fading times;
/// its box scaled to the larger size.
pub(super) const EFFECT_MODEL_SPAWN: Rule = Rule {
    function: "effect_model_spawn",
    cvar: "sv_rust_model_effects",
    code: 0xa9a4e065b15ce2f5,
    parms: &[1, 1, 1, 3, 3, 3, 3, 1, 1, 1, 1, 1],
    returns: 0,
    fields: &["classname", "frame", "velocity", "angles", "avelocity", "alpha", "teleport_time", "fade_time", "skin", "scale", "mins", "maxs", "dmg"],
    globals: &[],
    calls: &["spawn", "setmodel", "setorigin", "setsize", "net_link_entity", "effect_model_send"],
    strings: &["modeleffect"],
    run: RuleRun::Acts(|env, a| {
        const MINS: usize = 10;
        const MAXS: usize = 11;
        let e = env.call(0, &[])?[0];
        env.set_field(e, 0, env.string(0)[0])?;
        env.call(1, &[ent(e), a[0]])?;
        env.set_field(e, 1, a[2][0])?;
        env.call(2, &[ent(e), a[3]])?;
        env.set_field_vec(e, 2, a[4].map(f32::from_bits))?;
        env.set_field_vec(e, 3, a[5].map(f32::from_bits))?;
        env.set_field_vec(e, 4, a[6].map(f32::from_bits))?;
        env.set_field(e, 5, a[9][0])?;
        env.set_field(e, 6, a[10][0])?;
        env.set_field(e, 7, a[11][0])?;
        env.set_field(e, 8, a[1][0])?;
        // A size over the largest extent, or minus a scale.
        for (size, field) in [(f32::from_bits(a[7][0]), 9), (f32::from_bits(a[8][0]), 12)] {
            let v = if size >= 0.0 {
                let (mins, maxs) = (env.field_vec(e, MINS)?, env.field_vec(e, MAXS)?);
                qdiv(size, max(&[0.0 - mins[0], 0.0 - mins[1], 0.0 - mins[2], maxs[0], maxs[1], maxs[2]]))
            } else {
                0.0 - size
            };
            env.set_field_float(e, field, v)?;
        }
        let sz = max(&[env.field_float(e, 9)?, env.field_float(e, 12)?]);
        let (mins, maxs) = (env.field_vec(e, MINS)?, env.field_vec(e, MAXS)?);
        env.call(3, &[ent(e), vec3(mins.map(|c| c * sz)), vec3(maxs.map(|c| c * sz))])?;
        // `FALSE`, a resend every 0.1 s.
        env.call(4, &[ent(e), arg(0.0), [0x3dcc_cccd, 0, 0], [env.function(5), 0, 0]])?;
        void(env)
    }),
};

/// `void(string m, vector org, float sz, float t1, float t2)
/// effect_shockwave_spawn`: a still model effect growing to `sz`,
/// opaque; it returns what `effect_model_spawn` left.
pub(super) const EFFECT_SHOCKWAVE_SPAWN: Rule = Rule {
    function: "effect_shockwave_spawn",
    cvar: "sv_rust_model_effects",
    code: 0x8222e89c5e26b328,
    parms: &[1, 3, 1, 1, 1],
    returns: 0,
    fields: &[],
    globals: &[],
    calls: &["effect_model_spawn"],
    strings: &[],
    run: RuleRun::Acts(|env, a| {
        let r = env.call(0, &[a[0], arg(0.0), arg(0.0), a[1], [0; 3], [0; 3], [0; 3], arg(0.0), a[2], arg(1.0), a[3], a[4]])?;
        Ok(Some(r))
    }),
};
