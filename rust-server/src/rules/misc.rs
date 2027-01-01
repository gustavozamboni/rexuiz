//! The map's miscellaneous entities of `server/misc.qc`: model
//! entities, entities attached to or following others, the spike
//! shooter, lightning between two points, the Quake 2 teleporter, lasers
//! (deadly or detecting), trees and explosive barrels. Behind
//! `sv_rust_misc_entities`.
//!
//! Compatibility kept from the QuakeC as compiled:
//! - `-x` is computed as `0 - x` (`-0` becomes `+0`);
//! - a vector `!=` compares each float (a NaN differs from itself);
//! - `a || b` and `a && b` short-circuit, their truth that of a float
//!   ([`Vm::truth`]); `if (s)` on a string tests the reference;
//! - `misc_laser_think`'s detector sets `activator` to the target's
//!   `pusher`, read after `self` became the target, not to the laser's.

use super::{arg, ent, vec3};
use crate::vm::{Rule, RuleEnv, RuleRun, Vm};
use rexuiz_game::quakec::{add, bitand, bitor, dot, scale, sub};

/// A void function's result: the return slot left as it is.
fn void(env: &RuleEnv) -> anyhow::Result<Option<[u32; 3]>> {
    Ok(Some([env.vm.globals[0]; 3]))
}

/// A string value as an argument.
fn s(v: u32) -> [u32; 3] {
    [v, 0, 0]
}

/// A vector result.
fn vector(v: [u32; 3]) -> [f32; 3] {
    v.map(f32::from_bits)
}

/// QuakeC's vector `!=`: any component differs (as floats).
fn differ(a: [f32; 3], b: [f32; 3]) -> bool {
    a[0] != b[0] || a[1] != b[1] || a[2] != b[2]
}

/// `VM_SOLID_NOT`, `VM_SOLID_BBOX`, `VM_SOLID_BSP`.
const SOLID_NOT: f32 = 0.0;
const SOLID_BBOX: f32 = 2.0;
const SOLID_BSP: f32 = 4.0;
/// `VM_MOVETYPE_WALK`, `VM_MOVETYPE_FLY`, `VM_MOVETYPE_FOLLOW`.
const MOVETYPE_WALK: f32 = 3.0;
const MOVETYPE_FLY: f32 = 5.0;
const MOVETYPE_FOLLOW: f32 = 12.0;
/// `INITPRIO_FINDTARGET`: a value of the `INITPRIO_` enum.
const INITPRIO_FINDTARGET: f32 = 4.0;
/// `CHAN_WEAPON`, `CHAN_TRIGGER`.
const CHAN_WEAPON: f32 = 1.0;
const CHAN_TRIGGER: f32 = 3.0;
/// `VOL_BASE`, `ATTN_NORM`.
const VOL_BASE: f32 = f32::from_bits(0x3f33_3333);
const ATTN_NORM: f32 = 0.5;
/// `PROJECTILE_BULLET_BIG`, `EFFECT_IMPACT_BULLET`, `WEAPON_UZI`:
/// values of their enums.
const PROJECTILE_BULLET_BIG: f32 = 2.0;
const EFFECT_IMPACT_BULLET: f32 = 2.0;
const WEAPON_UZI: f32 = 3.0;
/// `NET_TE_CSQC_BIGLIGHTNINGARC`, `NET_CSQC_LASER`.
const NET_TE_CSQC_BIGLIGHTNINGARC: f32 = 105.0;
const NET_CSQC_LASER: f32 = 7.0;
/// `TRACE_MOVE_NORMAL`.
const TRACE_MOVE_NORMAL: f32 = 0.0;
/// `0.1` as compiled.
const TENTH: f32 = f32::from_bits(0x3dcc_cccd);

/// A model entity's spawn function: `model_init(VM_SOLID_NOT)` (or
/// `model_client_init`).
const fn model_entity(function: &'static str, code: u64, calls: &'static [&'static str]) -> Rule {
    Rule {
        function,
        cvar: "sv_rust_misc_entities",
        code,
        parms: &[],
        returns: 0,
        fields: &[],
        globals: &[],
        calls,
        strings: &[],
        run: RuleRun::Acts(|env, _| {
            env.call(0, &[arg(SOLID_NOT)])?;
            void(env)
        }),
    }
}

/// `void(void) spawnfunc_misc_gamemodel`: a non-solid model entity.
pub(super) const SPAWNFUNC_MISC_GAMEMODEL: Rule = model_entity("spawnfunc_misc_gamemodel", 0x8dd1c0c944afe399, &["model_init"]);
/// `void(void) spawnfunc_misc_models`: the same (deprecated name).
pub(super) const SPAWNFUNC_MISC_MODELS: Rule = model_entity("spawnfunc_misc_models", 0x8dd1c0c944afe399, &["model_init"]);
/// `void(void) spawnfunc_misc_clientmodel`: a non-solid model entity
/// sent to the clients.
pub(super) const SPAWNFUNC_MISC_CLIENTMODEL: Rule = model_entity("spawnfunc_misc_clientmodel", 0x19a47f467ba1b5f3, &["model_client_init"]);

/// `void(entity e, entity to, string tag) misc_attach_sameorigin`: `e`
/// attached to `to`'s `tag` where it is: its origin and angles turned
/// into the tag's frame (its scale undone), then attached. A brush model
/// (`*`) keeps its pitch's sign the other way.
pub(super) const MISC_ATTACH_SAMEORIGIN: Rule = Rule {
    function: "misc_attach_sameorigin",
    cvar: "sv_rust_misc_entities",
    code: 0x32604fafacdffc18,
    parms: &[1, 1, 1],
    returns: 0,
    fields: &["angles", "origin", "model"],
    globals: &["v_forward", "v_right", "v_up"],
    calls: &["gettagindex", "gettaginfo", "vlen", "pow", "vm_substring", "makevectors", "vectoangles", "setattachment", "setorigin"],
    strings: &["*"],
    run: RuleRun::Acts(|env, a| {
        const ANGLES: usize = 0;
        const ORIGIN: usize = 1;
        const MODEL: usize = 2;
        let (e, to, tag) = (a[0][0], a[1][0], a[2][0]);
        let origin = env.field_vec(e, ORIGIN)?;
        let index = env.call(0, &[ent(to), s(tag)])?;
        let at = vector(env.call(1, &[ent(to), index])?);
        let org = sub(origin, at);
        let length = env.call(2, &[vec3(env.global_vec(0))])?;
        let tagscale = f32::from_bits(env.call(3, &[length, arg(-2.0)])?[0]);
        let t_forward = scale(env.global_vec(0), tagscale);
        let t_left = scale(env.global_vec(1), 0.0 - tagscale);
        let t_up = scale(env.global_vec(2), tagscale);
        env.set_field_vec(e, ORIGIN, [dot(org, t_forward), dot(org, t_left), dot(org, t_up)])?;
        let brush = |env: &mut RuleEnv| -> anyhow::Result<bool> {
            let model = env.field(e, MODEL)?;
            let first = env.call(4, &[s(model), arg(0.0), arg(1.0)])?[0];
            Ok(env.vm.string(first as i32) == env.vm.string(env.string(0)[0] as i32))
        };
        let negate_pitch = |env: &mut RuleEnv| -> anyhow::Result<()> {
            let angles = env.field_vec(e, ANGLES)?;
            env.set_field_vec(e, ANGLES, [0.0 - angles[0], angles[1], angles[2]])
        };
        if !brush(env)? {
            negate_pitch(env)?;
        }
        env.call(5, &[vec3(env.field_vec(e, ANGLES)?)])?;
        let (forward, up) = (env.global_vec(0), env.global_vec(2));
        let e_forward = [dot(forward, t_forward), dot(forward, t_left), dot(forward, t_up)];
        let e_up = [dot(up, t_forward), dot(up, t_left), dot(up, t_up)];
        let angles = env.call(6, &[vec3(e_forward), vec3(e_up)])?;
        env.set_field_vec(e, ANGLES, vector(angles))?;
        if brush(env)? {
            negate_pitch(env)?;
        }
        env.call(7, &[ent(e), ent(to), s(tag)])?;
        env.call(8, &[ent(e), vec3(env.field_vec(e, ORIGIN)?)])?;
        void(env)
    }),
};

/// `void(entity e, entity to) misc_follow_sameorigin`: `e` follows `to`
/// from where it is (`VM_MOVETYPE_FOLLOW`, its offset and turn kept).
pub(super) const MISC_FOLLOW_SAMEORIGIN: Rule = Rule {
    function: "misc_follow_sameorigin",
    cvar: "sv_rust_misc_entities",
    code: 0x9ce3a6c208d19466,
    parms: &[1, 1],
    returns: 0,
    fields: &["movetype", "aiment", "punchangle", "angles", "view_ofs", "origin", "v_angle"],
    globals: &[],
    calls: &[],
    strings: &[],
    run: RuleRun::Acts(|env, a| {
        let (e, to) = (a[0][0], a[1][0]);
        env.set_field_float(e, 0, MOVETYPE_FOLLOW)?;
        env.set_field(e, 1, to)?;
        env.set_field_vec(e, 2, env.field_vec(to, 3)?)?;
        env.set_field_vec(e, 4, sub(env.field_vec(e, 5)?, env.field_vec(to, 5)?))?;
        env.set_field_vec(e, 6, sub(env.field_vec(e, 3)?, env.field_vec(to, 3)?))?;
        void(env)
    }),
};

/// `void(void) misc_follow_init`: the `target` entity attached to
/// (`spawnflags & 1`) or following the `killtarget` one, where it is
/// unless `spawnflags & 2`; then the follow entity removed. Without
/// both, an error removes it.
pub(super) const MISC_FOLLOW_INIT: Rule = Rule {
    function: "misc_follow_init",
    cvar: "sv_rust_misc_entities",
    code: 0xf5e3fb815ffe73d5,
    parms: &[],
    returns: 0,
    fields: &["killtarget", "target", "targetname", "spawnflags", "message", "movetype", "aiment", "view_ofs", "origin", "v_angle", "angles"],
    globals: &["self"],
    calls: &["find", "vm_objerror", "setattachment", "remove", "misc_attach_sameorigin", "misc_follow_sameorigin"],
    strings: &["follow: could not find target/killtarget"],
    run: RuleRun::Acts(|env, _| {
        let me = env.global(0);
        let killtarget = env.field(me, 0)?;
        let src = env.call(0, &[ent(0), [env.field_ofs(2), 0, 0], s(killtarget)])?[0];
        let me = env.global(0);
        let target = env.field(me, 1)?;
        let dst = env.call(0, &[ent(0), [env.field_ofs(2), 0, 0], s(target)])?[0];
        if src == 0 || dst == 0 {
            env.call(1, &[env.string(0)])?;
            return void(env);
        }
        let me = env.global(0);
        let flags = env.field_float(me, 3)?;
        if bitand(flags, 1) != 0.0 {
            let tag = env.field(me, 4)?;
            if bitand(flags, 2) != 0.0 {
                env.call(2, &[ent(dst), ent(src), s(tag)])?;
            } else {
                env.call(4, &[ent(dst), ent(src), s(tag)])?;
            }
        } else if bitand(flags, 2) != 0.0 {
            env.set_field_float(dst, 5, MOVETYPE_FOLLOW)?;
            env.set_field(dst, 6, src)?;
            env.set_field_vec(dst, 7, env.field_vec(dst, 8)?)?;
            env.set_field_vec(dst, 9, env.field_vec(dst, 10)?)?;
        } else {
            env.call(5, &[ent(dst), ent(src)])?;
        }
        let me = env.global(0);
        env.call(3, &[ent(me)])?;
        void(env)
    }),
};

/// `void(void) spawnfunc_misc_follow`: [`MISC_FOLLOW_INIT`] once all is
/// spawned (`INITPRIO_FINDTARGET`).
pub(super) const SPAWNFUNC_MISC_FOLLOW: Rule = Rule {
    function: "spawnfunc_misc_follow",
    cvar: "sv_rust_misc_entities",
    code: 0x26ff3164acfc66d6,
    parms: &[],
    returns: 0,
    fields: &[],
    globals: &["self"],
    calls: &["entity_initialize", "misc_follow_init"],
    strings: &[],
    run: RuleRun::Acts(|env, _| {
        let init = env.function(1);
        env.call(0, &[ent(env.global(0)), [init, 0, 0], arg(INITPRIO_FINDTARGET)])?;
        void(env)
    }),
};

/// `void misc_spikeshooter_spike_touch(void)`: a spike touches
/// (`PROJECTILE_TOUCH`): an impact on a brush, 20 damage of the uzi
/// (pushed 20 along its flight) to what takes damage; then removed.
pub(super) const MISC_SPIKESHOOTER_SPIKE_TOUCH: Rule = Rule {
    function: "misc_spikeshooter_spike_touch",
    cvar: "sv_rust_misc_entities",
    code: 0xc6acf05cafd3ce86,
    parms: &[],
    returns: 0,
    fields: &["owner", "clipgroup", "lastpushtime", "velocity", "origin", "solid", "dmg", "takedamage"],
    globals: &["self", "other", "time", "trace_plane_normal", "trace_ent"],
    calls: &[
        "plugin_chain_projectile_touch_handle",
        "setorigin",
        "projectile_no_impact_check",
        "stdproc_remove",
        "projectile_update_next_frame",
        "normalize",
        "effect_impact",
        "damage",
        "remove",
    ],
    strings: &[],
    run: RuleRun::Acts(|env, _| {
        const VELOCITY: usize = 3;
        const ORIGIN: usize = 4;
        const SOLID: usize = 5;
        const DMG: usize = 6;
        const TAKEDAMAGE: usize = 7;
        if !super::weapons::projectile_touch(env)? {
            return void(env);
        }
        let other = env.global(1);
        if env.field_float(other, SOLID)? == SOLID_BSP {
            let me = env.global(0);
            let origin = env.field_vec(me, ORIGIN)?;
            let dmg = env.field(me, DMG)?;
            let dir = env.call(5, &[vec3(env.field_vec(me, VELOCITY)?)])?;
            let me = env.global(0);
            env.call(6, &[vec3(origin), [dmg, 0, 0], arg(0.0), arg(0.0), dir, arg(EFFECT_IMPACT_BULLET), ent(me)])?;
        }
        let other = env.global(1);
        if other != 0 && env.field_true(other, TAKEDAMAGE)? {
            let me = env.global(0);
            let origin = env.field_vec(me, ORIGIN)?;
            let dir = vector(env.call(5, &[vec3(env.field_vec(me, VELOCITY)?)])?);
            let (other, me) = (env.global(1), env.global(0));
            env.call(7, &[ent(other), ent(me), ent(0), arg(20.0), arg(WEAPON_UZI), vec3(origin), vec3(scale(dir, 20.0))])?;
        }
        let me = env.global(0);
        env.call(8, &[ent(me)])?;
        void(env)
    }),
};

/// `void misc_spikeshooter_use(void)`: a spike (a big bullet, flying at
/// 800 along `movedir`, gone after 10 s) and the uzi's sound.
pub(super) const MISC_SPIKESHOOTER_USE: Rule = Rule {
    function: "misc_spikeshooter_use",
    cvar: "sv_rust_misc_entities",
    code: 0x7b77ccd5a20fc41a,
    parms: &[],
    returns: 0,
    fields: &["origin", "velocity", "movedir", "think", "nextthink", "touch"],
    globals: &["self", "time"],
    calls: &["projectile", "projectile_setup", "stdproc_remove", "misc_spikeshooter_spike_touch", "vm_sound"],
    strings: &["weapons/uzi_fire.wav"],
    run: RuleRun::Acts(|env, _| {
        let spike = env.call(0, &[arg(1.0), arg(PROJECTILE_BULLET_BIG), arg(1.0), ent(0)])?[0];
        let me = env.global(0);
        let origin = env.field_vec(me, 0)?;
        env.call(
            1,
            &[ent(spike), vec3(origin), arg(EFFECT_IMPACT_BULLET), arg(WEAPON_UZI), arg(20.0), arg(20.0), arg(0.0), arg(20.0), arg(0.0), arg(MOVETYPE_FLY)],
        )?;
        let me = env.global(0);
        env.set_field_vec(spike, 1, scale(env.field_vec(me, 2)?, 800.0))?;
        env.set_field(spike, 3, env.function(2))?;
        env.set_field_float(spike, 4, env.global_float(1) + 10.0)?;
        env.set_field(spike, 5, env.function(3))?;
        let me = env.global(0);
        env.call(4, &[ent(me), arg(CHAN_WEAPON), env.string(0), arg(VOL_BASE), arg(ATTN_NORM)])?;
        void(env)
    }),
};

/// `void(void) spawnfunc_misc_spikeshooter`: shoots spikes along its
/// angles when used.
pub(super) const SPAWNFUNC_MISC_SPIKESHOOTER: Rule = Rule {
    function: "spawnfunc_misc_spikeshooter",
    cvar: "sv_rust_misc_entities",
    code: 0x24e4254478776d1c,
    parms: &[],
    returns: 0,
    fields: &["angles", "movedir", "use"],
    globals: &["self", "v_forward"],
    calls: &["makevectors", "normalize", "misc_spikeshooter_use", "precache_sound"],
    strings: &["weapons/uzi_fire.wav"],
    run: RuleRun::Acts(|env, _| {
        let me = env.global(0);
        env.call(0, &[vec3(env.field_vec(me, 0)?)])?;
        let dir = env.call(1, &[vec3(env.global_vec(1))])?;
        let me = env.global(0);
        env.set_field_vec(me, 1, vector(dir))?;
        env.set_field(me, 2, env.function(2))?;
        env.call(3, &[env.string(0)])?;
        void(env)
    }),
};

/// `void(void) misc_lightning_spark`: past `attack_finished_single`, the
/// sparks' sounds stopped; until then, every 0.1 s, a big lightning arc
/// from it to its `enemy` (a temporary entity to all).
pub(super) const MISC_LIGHTNING_SPARK: Rule = Rule {
    function: "misc_lightning_spark",
    cvar: "sv_rust_misc_entities",
    code: 0x683e80efa1cf1389,
    parms: &[],
    returns: 0,
    fields: &["attack_finished_single", "enemy", "nextthink", "origin"],
    globals: &["self", "time", "MSG_BROADCAST", "SVC_TEMPENTITY"],
    calls: &["sound_stop", "vm_WriteByte", "vm_WriteCoord"],
    strings: &[],
    run: RuleRun::Acts(|env, _| {
        let me = env.global(0);
        if env.global_float(1) > env.field_float(me, 0)? {
            env.call(0, &[ent(me), arg(CHAN_TRIGGER)])?;
            let enemy = env.field(env.global(0), 1)?;
            env.call(0, &[ent(enemy), arg(CHAN_TRIGGER)])?;
            return void(env);
        }
        env.set_field_float(me, 2, env.global_float(1) + TENTH)?;
        let msg = [env.global(2), 0, 0];
        env.call(1, &[msg, [env.global(3), 0, 0]])?;
        env.call(1, &[msg, arg(NET_TE_CSQC_BIGLIGHTNINGARC)])?;
        for k in 0..3 {
            let me = env.global(0);
            let x = env.field_vec(me, 3)?[k];
            env.call(2, &[msg, arg(x)])?;
        }
        for k in 0..3 {
            let enemy = env.field(env.global(0), 1)?;
            let x = env.field_vec(enemy, 3)?[k];
            env.call(2, &[msg, arg(x)])?;
        }
        void(env)
    }),
};

/// `void(void) misc_lightning_use`: unless it already sparks
/// (`nextthink`), the sparks' sound at both ends and 0.5 s of arcs.
pub(super) const MISC_LIGHTNING_USE: Rule = Rule {
    function: "misc_lightning_use",
    cvar: "sv_rust_misc_entities",
    code: 0xb974cef313971587,
    parms: &[],
    returns: 0,
    fields: &["nextthink", "enemy", "attack_finished_single"],
    globals: &["self", "time"],
    calls: &["vm_sound", "misc_lightning_spark"],
    strings: &["ambient/sparks1.ogg"],
    run: RuleRun::Acts(|env, _| {
        let me = env.global(0);
        if env.field_true(me, 0)? {
            return void(env);
        }
        env.call(0, &[ent(me), arg(CHAN_TRIGGER), env.string(0), arg(VOL_BASE), arg(ATTN_NORM)])?;
        let enemy = env.field(env.global(0), 1)?;
        env.call(0, &[ent(enemy), arg(CHAN_TRIGGER), env.string(0), arg(VOL_BASE), arg(ATTN_NORM)])?;
        let me = env.global(0);
        env.set_field_float(me, 2, env.global_float(1) + 0.5)?;
        env.call(1, &[])?;
        void(env)
    }),
};

/// `void(void) misc_lightning_findtarget`: its `enemy`, the first entity
/// named its `target`.
pub(super) const MISC_LIGHTNING_FINDTARGET: Rule = Rule {
    function: "misc_lightning_findtarget",
    cvar: "sv_rust_misc_entities",
    code: 0x4d78c6e61672ce39,
    parms: &[],
    returns: 0,
    fields: &["enemy", "target", "targetname"],
    globals: &["self"],
    calls: &["find"],
    strings: &[],
    run: RuleRun::Acts(|env, _| {
        let me = env.global(0);
        let target = env.field(me, 1)?;
        let found = env.call(0, &[ent(0), [env.field_ofs(2), 0, 0], s(target)])?[0];
        env.set_field(me, 0, found)?;
        void(env)
    }),
};

/// `void(void) spawnfunc_misc_lightning`: sparks to its target when used
/// (with the `rm_effects_v2` DLC).
pub(super) const SPAWNFUNC_MISC_LIGHTNING: Rule = Rule {
    function: "spawnfunc_misc_lightning",
    cvar: "sv_rust_misc_entities",
    code: 0xacb04b440bbc1840,
    parms: &[],
    returns: 0,
    fields: &["use", "think"],
    globals: &["self"],
    calls: &["entity_initialize", "misc_lightning_findtarget", "misc_lightning_use", "misc_lightning_spark", "precache_sound", "dlc_require"],
    strings: &["ambient/sparks1.ogg", "rm_effects_v2"],
    run: RuleRun::Acts(|env, _| {
        let init = env.function(1);
        env.call(0, &[ent(env.global(0)), [init, 0, 0], arg(INITPRIO_FINDTARGET)])?;
        let me = env.global(0);
        env.set_field(me, 0, env.function(2))?;
        env.set_field(me, 1, env.function(3))?;
        env.call(4, &[env.string(0)])?;
        env.call(5, &[env.string(1)])?;
        void(env)
    }),
};

/// `void(void) spawnfunc_misc_teleporter` (Quake 2): a teleporter
/// (`spawnfunc_trigger_teleport`) of 64 by 64 by 96, with the bomb model
/// twice as big on it.
pub(super) const SPAWNFUNC_MISC_TELEPORTER: Rule = Rule {
    function: "spawnfunc_misc_teleporter",
    cvar: "sv_rust_misc_entities",
    code: 0xc830bdeedcc11c2b,
    parms: &[],
    returns: 0,
    fields: &["scale", "origin"],
    globals: &["self"],
    calls: &["spawn", "setorigin", "setmodel", "setsize", "spawnfunc_trigger_teleport"],
    strings: &["models/ebomb.mdl"],
    run: RuleRun::Acts(|env, _| {
        let e = env.call(0, &[])?[0];
        env.set_field_float(e, 0, 2.0)?;
        let me = env.global(0);
        env.call(1, &[ent(e), vec3(env.field_vec(me, 1)?)])?;
        env.call(2, &[ent(e), env.string(0)])?;
        let me = env.global(0);
        env.call(3, &[ent(me), vec3([-32.0, -32.0, -48.0]), vec3([32.0, 32.0, 48.0])])?;
        env.call(4, &[])?;
        void(env)
    }),
};

/// `void(void) misc_laser_aim`: the laser's aim (`mangle`): its
/// target's origin (a fixed end, `spawnflags & 2`), the angles toward
/// its target, or its own angles; a change sends it again (bit 2), and
/// so does a move (bit 1, `oldorigin` kept).
pub(super) const MISC_LASER_AIM: Rule = Rule {
    function: "misc_laser_aim",
    cvar: "sv_rust_misc_entities",
    code: 0xc98dc382a6f4a735,
    parms: &[],
    returns: 0,
    fields: &["enemy", "spawnflags", "origin", "mangle", "SendFlags", "oldorigin", "angles"],
    globals: &["self"],
    calls: &["vectoangles"],
    strings: &[],
    run: RuleRun::Acts(laser_aim),
};

fn laser_aim(env: &mut RuleEnv, _: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    const ENEMY: usize = 0;
    const SPAWNFLAGS: usize = 1;
    const ORIGIN: usize = 2;
    const MANGLE: usize = 3;
    const SENDFLAGS: usize = 4;
    const OLDORIGIN: usize = 5;
    const ANGLES: usize = 6;
    let me = env.global(0);
    let resend = |env: &mut RuleEnv, me: u32, bit: i32| -> anyhow::Result<()> {
        let flags = bitor(env.field_float(me, SENDFLAGS)?, bit);
        env.set_field_float(me, SENDFLAGS, flags)
    };
    let enemy = env.field(me, ENEMY)?;
    if enemy != 0 {
        if bitand(env.field_float(me, SPAWNFLAGS)?, 2) != 0.0 {
            let at = env.field_vec(enemy, ORIGIN)?;
            if differ(at, env.field_vec(me, MANGLE)?) {
                env.set_field_vec(me, MANGLE, at)?;
                resend(env, me, 2)?;
            }
        } else {
            let to = sub(env.field_vec(enemy, ORIGIN)?, env.field_vec(me, ORIGIN)?);
            let a = vector(env.call(0, &[vec3(to)])?);
            let a = [0.0 - a[0], a[1], a[2]];
            let me = env.global(0);
            if differ(a, env.field_vec(me, MANGLE)?) {
                env.set_field_vec(me, MANGLE, a)?;
                resend(env, me, 2)?;
            }
        }
    } else {
        let angles = env.field_vec(me, ANGLES)?;
        if differ(angles, env.field_vec(me, MANGLE)?) {
            env.set_field_vec(me, MANGLE, angles)?;
            resend(env, me, 2)?;
        }
    }
    let me = env.global(0);
    let origin = env.field_vec(me, ORIGIN)?;
    if differ(origin, env.field_vec(me, OLDORIGIN)?) {
        resend(env, me, 1)?;
        env.set_field_vec(me, OLDORIGIN, origin)?;
    }
    void(env)
}

/// `void(void) misc_laser_init`: its `enemy`, the first entity named its
/// `target` (if it has one).
pub(super) const MISC_LASER_INIT: Rule = Rule {
    function: "misc_laser_init",
    cvar: "sv_rust_misc_entities",
    code: 0x5eee085544035e0e,
    parms: &[],
    returns: 0,
    fields: &["target", "enemy", "targetname"],
    globals: &["self"],
    calls: &["find"],
    strings: &[],
    run: RuleRun::Acts(|env, _| {
        let me = env.global(0);
        let target = env.field(me, 0)?;
        if !env.vm.string(target as i32).is_empty() {
            let found = env.call(0, &[ent(0), [env.field_ofs(2), 0, 0], s(target)])?[0];
            env.set_field(me, 1, found)?;
        }
        void(env)
    }),
};

/// `void(void) misc_laser_think`: every frame, while on (`state`): aimed
/// ([`MISC_LASER_AIM`]), its end its target (or 32768 toward it, or
/// along its aim); its rail hurts (`dmg` per second, all at once when
/// negative, `DEATH_HURTTRIGGER`); when its target targets something
/// (a detector), a creature entering or leaving the beam uses the
/// target's targets, once each way.
pub(super) const MISC_LASER_THINK: Rule = Rule {
    function: "misc_laser_think",
    cvar: "sv_rust_misc_entities",
    code: 0xb1384b25f5f8b1e9,
    parms: &[],
    returns: 0,
    fields: &["nextthink", "state", "enemy", "origin", "spawnflags", "mangle", "dmg", "target", "iscreature", "pusher", "count"],
    globals: &["self", "time", "v_forward", "frametime", "DEATH_HURTTRIGGER", "trace_ent", "activator"],
    calls: &["misc_laser_aim", "normalize", "makevectors", "bullet_railgun", "vm_traceline", "trigger_use_targets"],
    strings: &[],
    run: RuleRun::Acts(laser_think),
};

fn laser_think(env: &mut RuleEnv, _: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    const NEXTTHINK: usize = 0;
    const STATE: usize = 1;
    const ENEMY: usize = 2;
    const ORIGIN: usize = 3;
    const SPAWNFLAGS: usize = 4;
    const MANGLE: usize = 5;
    const DMG: usize = 6;
    const TARGET: usize = 7;
    const ISCREATURE: usize = 8;
    const PUSHER: usize = 9;
    const COUNT: usize = 10;
    const G_SELF: usize = 0;
    const G_TIME: usize = 1;
    const G_FORWARD: usize = 2;
    const G_FRAMETIME: usize = 3;
    const G_DEATH: usize = 4;
    const G_TRACE_ENT: usize = 5;
    const G_ACTIVATOR: usize = 6;
    let me = env.global(G_SELF);
    env.set_field(me, NEXTTHINK, env.global(G_TIME))?;
    if !env.field_true(me, STATE)? {
        return void(env);
    }
    env.call(0, &[])?;
    let me = env.global(G_SELF);
    let enemy = env.field(me, ENEMY)?;
    let o = if enemy != 0 {
        let o = env.field_vec(enemy, ORIGIN)?;
        if bitand(env.field_float(me, SPAWNFLAGS)?, 2) == 0.0 {
            let origin = env.field_vec(me, ORIGIN)?;
            let dir = vector(env.call(1, &[vec3(sub(o, origin))])?);
            add(env.field_vec(env.global(G_SELF), ORIGIN)?, scale(dir, 32768.0))
        } else {
            o
        }
    } else {
        env.call(2, &[vec3(env.field_vec(me, MANGLE)?)])?;
        add(env.field_vec(env.global(G_SELF), ORIGIN)?, scale(env.global_vec(G_FORWARD), 32768.0))
    };
    let me = env.global(G_SELF);
    let dmg = env.field_float(me, DMG)?;
    if Vm::truth(dmg.to_bits()) {
        let damage = if dmg < 0.0 { 100000.0 } else { dmg * env.global_float(G_FRAMETIME) };
        let origin = env.field_vec(me, ORIGIN)?;
        let death = [env.global(G_DEATH), 0, 0];
        env.call(3, &[vec3(origin), vec3(o), arg(damage), arg(0.0), arg(0.0), arg(0.0), arg(0.0), arg(0.0), death])?;
    }
    let me = env.global(G_SELF);
    let enemy = env.field(me, ENEMY)?;
    if !env.vm.string(env.field(enemy, TARGET)? as i32).is_empty() {
        let origin = env.field_vec(me, ORIGIN)?;
        env.call(4, &[vec3(origin), vec3(o), arg(TRACE_MOVE_NORMAL), ent(me)])?;
        let hit = env.global(G_TRACE_ENT);
        let me = env.global(G_SELF);
        let inside = env.field_true(hit, ISCREATURE)?;
        if inside {
            env.set_field(me, PUSHER, hit)?;
        }
        // Used once on entering (`count` 0 to 1), once on leaving.
        if inside == env.field_true(me, COUNT)? {
            return void(env);
        }
        env.set_field_float(me, COUNT, if inside { 1.0 } else { 0.0 })?;
        let enemy = env.field(me, ENEMY)?;
        env.set_global(G_SELF, enemy);
        // The target's `pusher`: `self` is the target by then.
        env.set_global(G_ACTIVATOR, env.field(enemy, PUSHER)?);
        env.call(5, &[])?;
        env.set_global(G_SELF, me);
    }
    void(env)
}

/// `float(entity to, float fl) misc_laser_send`: the laser
/// (`NET_CSQC_LASER`): its flags (`fl` without bits 5..7, then 0x80 for a
/// fixed end, 0x40 with `alpha`, 0x20 scaled), origin (1), colour,
/// alpha, scales and effect (8), end or aim (2), state (4). Returns 1.
pub(super) const MISC_LASER_SEND: Rule = Rule {
    function: "misc_laser_send",
    cvar: "sv_rust_misc_entities",
    code: 0xb18890b7b426ee7b,
    parms: &[1, 1],
    returns: 1,
    fields: &["spawnflags", "alpha", "scale", "modelscale", "origin", "colormod", "cnt", "enemy", "mangle", "state"],
    globals: &["self", "MSG_ENTITY"],
    calls: &["vm_WriteByte", "vm_WriteCoord", "vm_WriteShort", "vm_WriteAngle", "bound"],
    strings: &[],
    run: RuleRun::Acts(laser_send),
};

fn laser_send(env: &mut RuleEnv, a: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    const SPAWNFLAGS: usize = 0;
    const ALPHA: usize = 1;
    const SCALE: usize = 2;
    const MODELSCALE: usize = 3;
    const ORIGIN: usize = 4;
    const COLORMOD: usize = 5;
    const CNT: usize = 6;
    const ENEMY: usize = 7;
    const MANGLE: usize = 8;
    const STATE: usize = 9;
    const F_BYTE: usize = 0;
    const F_COORD: usize = 1;
    const F_SHORT: usize = 2;
    const F_ANGLE: usize = 3;
    const F_BOUND: usize = 4;
    let msg = [env.global(1), 0, 0];
    env.call(F_BYTE, &[msg, arg(NET_CSQC_LASER)])?;
    let fl = f32::from_bits(a[1][0]);
    let mut fl = fl - bitand(fl, 0xE0);
    let me = env.global(0);
    if bitand(env.field_float(me, SPAWNFLAGS)?, 2) != 0.0 {
        fl = bitor(fl, 0x80);
    }
    if env.field_true(me, ALPHA)? {
        fl = bitor(fl, 0x40);
    }
    if env.field_float(me, SCALE)? != 1.0 || env.field_float(me, MODELSCALE)? != 1.0 {
        fl = bitor(fl, 0x20);
    }
    env.call(F_BYTE, &[msg, arg(fl)])?;
    let me = env.global(0);
    if bitand(fl, 1) != 0.0 {
        for x in env.field_vec(me, ORIGIN)? {
            env.call(F_COORD, &[msg, arg(x)])?;
        }
    }
    if bitand(fl, 8) != 0.0 {
        for x in env.field_vec(me, COLORMOD)? {
            env.call(F_BYTE, &[msg, arg(x * 255.0)])?;
        }
        if bitand(fl, 0x40) != 0.0 {
            env.call(F_BYTE, &[msg, arg(env.field_float(me, ALPHA)? * 255.0)])?;
        }
        if bitand(fl, 0x20) != 0.0 {
            for k in [SCALE, MODELSCALE] {
                let x = env.field_float(me, k)? * 16.0;
                let b = env.call(F_BOUND, &[arg(0.0), arg(x), arg(255.0)])?;
                env.call(F_BYTE, &[msg, b])?;
            }
        }
        env.call(F_SHORT, &[msg, arg(env.field_float(me, CNT)? + 1.0)])?;
    }
    if bitand(fl, 2) != 0.0 {
        if bitand(fl, 0x80) != 0.0 {
            for k in 0..3 {
                let enemy = env.field(env.global(0), ENEMY)?;
                let x = env.field_vec(enemy, ORIGIN)?[k];
                env.call(F_COORD, &[msg, arg(x)])?;
            }
        } else {
            for k in 0..2 {
                let x = env.field_vec(env.global(0), MANGLE)?[k];
                env.call(F_ANGLE, &[msg, arg(x)])?;
            }
        }
    }
    if bitand(fl, 4) != 0.0 {
        let state = env.field_float(env.global(0), STATE)?;
        env.call(F_BYTE, &[msg, arg(state)])?;
    }
    Ok(Some([1.0f32.to_bits(), 0, 0]))
}

/// `void(void) misc_laser_use`: the laser switched (`state`), sent again
/// (bit 4) and aimed.
pub(super) const MISC_LASER_USE: Rule = Rule {
    function: "misc_laser_use",
    cvar: "sv_rust_misc_entities",
    code: 0x6327d28dc4bd942d,
    parms: &[],
    returns: 0,
    fields: &["state", "SendFlags"],
    globals: &["self"],
    calls: &["misc_laser_aim"],
    strings: &[],
    run: RuleRun::Acts(|env, _| {
        let me = env.global(0);
        let off = !env.field_true(me, 0)?;
        env.set_field_float(me, 0, if off { 1.0 } else { 0.0 })?;
        let flags = bitor(env.field_float(me, 1)?, 4);
        env.set_field_float(me, 1, flags)?;
        env.call(0, &[])?;
        void(env)
    }),
};

/// `void(void) misc_laser_reset`: on when it starts on (`spawnflags &
/// 1`), off otherwise.
pub(super) const MISC_LASER_RESET: Rule = Rule {
    function: "misc_laser_reset",
    cvar: "sv_rust_misc_entities",
    code: 0x26f4d05cc563c425,
    parms: &[],
    returns: 0,
    fields: &["spawnflags", "state"],
    globals: &["self"],
    calls: &[],
    strings: &[],
    run: RuleRun::Acts(|env, _| {
        let me = env.global(0);
        let on = bitand(env.field_float(me, 0)?, 1) != 0.0;
        env.set_field_float(me, 1, if on { 1.0 } else { 0.0 })?;
        void(env)
    }),
};

/// `void(void) spawnfunc_misc_laser`: a laser. Its effect (`cnt`): the
/// `mdl` one (`none`: none; unknown: `laser_deadly` if it hurts), or
/// `laser_deadly` when it hurts, else none (-1); red by default (without
/// `alpha`); its obituaries; scales of 1; thinking every frame, its
/// target found once all is spawned, sent to the clients; switched by
/// use when targeted, else on.
pub(super) const SPAWNFUNC_MISC_LASER: Rule = Rule {
    function: "spawnfunc_misc_laser",
    cvar: "sv_rust_misc_entities",
    code: 0x2c6ddccbeebff8ef,
    parms: &[],
    returns: 0,
    fields: &[
        "mdl",
        "cnt",
        "dmg",
        "colormod",
        "alpha",
        "message",
        "message2",
        "scale",
        "modelscale",
        "think",
        "nextthink",
        "mangle",
        "angles",
        "nottargeted",
        "targetname",
        "reset",
        "use",
        "state",
    ],
    globals: &["self", "time"],
    calls: &["particleeffectnum", "misc_laser_think", "entity_initialize", "misc_laser_init", "net_link_entity", "misc_laser_send", "misc_laser_reset", "misc_laser_use"],
    strings: &["none", "laser_deadly", "saw the light", "was pushed into a laser by"],
    run: RuleRun::Acts(spawn_laser),
};

fn spawn_laser(env: &mut RuleEnv, _: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    const MDL: usize = 0;
    const CNT: usize = 1;
    const DMG: usize = 2;
    const COLORMOD: usize = 3;
    const ALPHA: usize = 4;
    const MESSAGE: usize = 5;
    const MESSAGE2: usize = 6;
    const SCALE: usize = 7;
    const MODELSCALE: usize = 8;
    const THINK: usize = 9;
    const NEXTTHINK: usize = 10;
    const MANGLE: usize = 11;
    const ANGLES: usize = 12;
    const NOTTARGETED: usize = 13;
    const TARGETNAME: usize = 14;
    const RESET: usize = 15;
    const USE: usize = 16;
    const STATE: usize = 17;
    let me = env.global(0);
    let mdl = env.field(me, MDL)?;
    let deadly = |env: &mut RuleEnv| -> anyhow::Result<()> {
        let cnt = env.call(0, &[env.string(1)])?[0];
        env.set_field(env.global(0), CNT, cnt)
    };
    if mdl != 0 {
        if env.vm.string(mdl as i32) == env.vm.string(env.string(0)[0] as i32) {
            env.set_field_float(me, CNT, -1.0)?;
        } else {
            let cnt = env.call(0, &[s(mdl)])?[0];
            let me = env.global(0);
            env.set_field(me, CNT, cnt)?;
            if env.field_float(me, CNT)? < 0.0 && env.field_true(me, DMG)? {
                deadly(env)?;
            }
        }
    } else if !env.field_true(me, CNT)? {
        if env.field_true(me, DMG)? {
            deadly(env)?;
        } else {
            env.set_field_float(me, CNT, -1.0)?;
        }
    }
    let me = env.global(0);
    if env.field_float(me, CNT)? < 0.0 {
        env.set_field_float(me, CNT, -1.0)?;
    }
    if env.field_vec(me, COLORMOD)? == [0.0; 3] && !env.field_true(me, ALPHA)? {
        env.set_field_vec(me, COLORMOD, [1.0, 0.0, 0.0])?;
    }
    if !Vm::truth(env.field(me, MESSAGE)?) {
        env.set_field(me, MESSAGE, env.string(2)[0])?;
    }
    if !Vm::truth(env.field(me, MESSAGE2)?) {
        env.set_field(me, MESSAGE2, env.string(3)[0])?;
    }
    if !env.field_true(me, SCALE)? {
        env.set_field_float(me, SCALE, 1.0)?;
    }
    if !env.field_true(me, MODELSCALE)? {
        env.set_field_float(me, MODELSCALE, 1.0)?;
    }
    env.set_field(me, THINK, env.function(1))?;
    env.set_field(me, NEXTTHINK, env.global(1))?;
    let init = env.function(3);
    env.call(2, &[ent(me), [init, 0, 0], arg(INITPRIO_FINDTARGET)])?;
    let me = env.global(0);
    env.set_field_vec(me, MANGLE, env.field_vec(me, ANGLES)?)?;
    let send = env.function(5);
    env.call(4, &[ent(me), arg(0.0), arg(0.0), [send, 0, 0]])?;
    let me = env.global(0);
    // `TARGET_IS_TARGETED`.
    let targeted = !env.field_true(me, NOTTARGETED)? && !env.vm.string(env.field(me, TARGETNAME)? as i32).is_empty();
    if targeted {
        env.set_field(me, RESET, env.function(6))?;
        env.call(6, &[])?;
        let me = env.global(0);
        env.set_field(me, USE, env.function(7))?;
    } else {
        env.set_field_float(me, STATE, 1.0)?;
    }
    void(env)
}

/// `void(void) spawnfunc_misc_tree`: a solid tree (32 by 32 by 128)
/// dropped to the floor.
pub(super) const SPAWNFUNC_MISC_TREE: Rule = Rule {
    function: "spawnfunc_misc_tree",
    cvar: "sv_rust_misc_entities",
    code: 0xb43b3bdad27d386f,
    parms: &[],
    returns: 0,
    fields: &["solid"],
    globals: &["self"],
    calls: &["precache_model", "setmodel", "setsize", "entity_droptofloor"],
    strings: &["models/mtree01.md3"],
    run: RuleRun::Acts(|env, _| {
        env.call(0, &[env.string(0)])?;
        let me = env.global(0);
        env.call(1, &[ent(me), env.string(0)])?;
        env.set_field_float(me, 0, SOLID_BBOX)?;
        env.call(2, &[ent(me), vec3([-16.0, -16.0, 0.0]), vec3([16.0, 16.0, 128.0])])?;
        env.call(3, &[])?;
        void(env)
    }),
};

/// `void(void) spawnfunc_misc_barrel_explosive`: a breakable barrel
/// (`spawnfunc_func_breakable`): pushed by half, walking, 50 health,
/// 100 damage, a rocket's explosion; the grenade model on its side,
/// four times as big (32 by 32 by 48), dropped to the floor.
pub(super) const SPAWNFUNC_MISC_BARREL_EXPLOSIVE: Rule = Rule {
    function: "spawnfunc_misc_barrel_explosive",
    cvar: "sv_rust_misc_entities",
    code: 0xfea7f2dcf38e1dd8,
    parms: &[],
    returns: 0,
    fields: &["solid", "pushfactor", "friction", "movetype", "dmg", "health", "cnt", "angles", "scale"],
    globals: &["self"],
    calls: &["precache_model", "setmodel", "particleeffectnum", "spawnfunc_func_breakable", "setsize", "entity_droptofloor"],
    strings: &["models/grenademodel.md3", "rocket_explode"],
    run: RuleRun::Acts(|env, _| {
        env.call(0, &[env.string(0)])?;
        let me = env.global(0);
        env.call(1, &[ent(me), env.string(0)])?;
        env.set_field_float(me, 0, SOLID_BBOX)?;
        env.set_field_float(me, 1, 0.5)?;
        env.set_field_float(me, 2, 0.5)?;
        env.set_field_float(me, 3, MOVETYPE_WALK)?;
        env.set_field_float(me, 4, 100.0)?;
        env.set_field_float(me, 5, 50.0)?;
        let cnt = env.call(2, &[env.string(1)])?[0];
        env.set_field(env.global(0), 6, cnt)?;
        env.call(3, &[])?;
        let me = env.global(0);
        env.set_field_vec(me, 7, [-90.0, 0.0, 0.0])?;
        env.set_field_float(me, 8, 4.0)?;
        env.call(4, &[ent(me), vec3([-16.0, -16.0, -24.0]), vec3([16.0, 16.0, 24.0])])?;
        env.call(5, &[])?;
        void(env)
    }),
};
