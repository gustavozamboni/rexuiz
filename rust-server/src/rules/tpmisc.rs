//! The last pieces of teleporters (`server/teleport.qc`) and pushers
//! (`server/trigger_push.qc`, `server/push.qc`; `server/target_push.qc` is
//! in [`super::impulse`])
//! behind `sv_rust_teleport_push`, the Quake light entities
//! (`server/light.qc`) behind `sv_rust_lights`, and a numbered sound's
//! precaching (`server/sound.qc`) behind `sv_rust_sound_precache`.
//!
//! Compatibility kept from the QuakeC as compiled:
//! - `other.classname != "player"` compares the texts (`NE_S`);
//! - `trigger_push_velocity_touch` writes its result to the `velocity`
//!   of the `other` found before the call;
//! - the `CVAR_CACHE` globals are read from the cvars each time their
//!   init runs.

use super::{arg, ent, vec3};
use crate::vm::{Rule, RuleEnv, RuleRun, Vm};
use rexuiz_game::quakec::{add, bitand, bitor, scale};

/// A void function's result: the return slot left as it is.
fn void(env: &RuleEnv) -> anyhow::Result<Option<[u32; 3]>> {
    Ok(Some([env.vm.globals[0]; 3]))
}

/// A float result of a call.
fn f(v: [u32; 3]) -> f32 {
    f32::from_bits(v[0])
}

/// `VM_CLIENTTYPE_REAL`: a client with a connection.
const CLIENTTYPE_REAL: f32 = 1.0;

/// `NET_TE_CSQC_TELEPORTATION`: the temporary entity of a teleport.
const NET_TE_CSQC_TELEPORTATION: f32 = 125.0;

/// `FLAG_CLIENT`.
const FLAG_CLIENT: i32 = 8;

/// `INITPRIO_FINDTARGET`: a value of the `INITPRIO_` enum.
const INITPRIO_FINDTARGET: f32 = 4.0;

/// `VM_EF_FLAME`.
const EF_FLAME: i32 = 1024;

/// Each cvar of `strings` read into the global of the same place
/// (`CVAR_CACHE`), `cvar` the call's place.
fn cache(env: &mut RuleEnv, cvar: usize, n: usize) -> anyhow::Result<()> {
    for k in 0..n {
        let v = env.call(cvar, &[env.string(k)])?;
        env.set_global(k, v[0]);
    }
    Ok(())
}

/// `void(entity teleporter, entity to, vector to_angles)
/// teleport_teleportation_send`: a teleported real client told (a
/// `NET_TE_CSQC_TELEPORTATION` temporary entity: the teleporter's number
/// and the new pitch and yaw); each real client watching it through its
/// camera (not itself) given the new angles (`SVC_SETANGLE`).
pub(super) const TELEPORT_TELEPORTATION_SEND: Rule = Rule {
    function: "teleport_teleportation_send",
    cvar: "sv_rust_teleport_push",
    code: 0x12b15f0b62eacebb,
    parms: &[1, 1, 3],
    returns: 0,
    fields: &["flags", "clientcamera"],
    globals: &["msg_entity", "MSG_ONE", "SVC_TEMPENTITY", "SVC_SETANGLE", "client_max_count"],
    calls: &["clienttype", "vm_WriteByte", "vm_WriteCoord", "vm_WriteAngle", "vm_num_for_edict", "nextent"],
    strings: &[],
    run: RuleRun::Acts(|env, a| {
        let (teleporter, to) = (a[0][0], a[1][0]);
        let angles = a[2].map(f32::from_bits);
        if f(env.call(0, &[ent(to)])?) == CLIENTTYPE_REAL {
            env.set_global(0, to);
            let one = [env.global(1), 0, 0];
            env.call(1, &[one, [env.global(2), 0, 0]])?;
            env.call(1, &[one, arg(NET_TE_CSQC_TELEPORTATION)])?;
            let number = env.call(4, &[ent(teleporter)])?;
            env.call(2, &[one, number])?;
            env.call(2, &[one, arg(angles[0])])?;
            env.call(2, &[one, arg(angles[1])])?;
        }
        let mut e = 0;
        loop {
            e = env.call(5, &[ent(e)])?[0];
            if e == 0 || !(f(env.call(4, &[ent(e)])?) <= env.global_float(4)) {
                break;
            }
            if bitand(env.field_float(e, 0)?, FLAG_CLIENT) == 0.0 || f(env.call(0, &[ent(e)])?) != CLIENTTYPE_REAL {
                continue;
            }
            if env.field(e, 1)? == to && e != to {
                env.set_global(0, e);
                let one = [env.global(1), 0, 0];
                env.call(1, &[one, [env.global(3), 0, 0]])?;
                for x in angles {
                    env.call(3, &[one, arg(x)])?;
                }
            }
        }
        void(env)
    }),
};

/// `void(void) teleport_init`: the teleporters' cvars cached
/// (`g_teleport_keep_velocity`, `g_teleport_keep_velocity_crouch`,
/// `g_teleport_projectiles`, `g_teleport_time`, `g_telefrags`,
/// `g_teleport_prediction`).
pub(super) const TELEPORT_INIT: Rule = Rule {
    function: "teleport_init",
    cvar: "sv_rust_teleport_push",
    code: 0xf3182f6d0b69632,
    parms: &[],
    returns: 0,
    fields: &[],
    globals: &["g_teleport_keep_velocity", "g_teleport_keep_velocity_crouch", "g_teleport_projectiles", "g_teleport_time", "g_telefrags", "g_teleport_prediction"],
    calls: &["cvar"],
    strings: &["g_teleport_keep_velocity", "g_teleport_keep_velocity_crouch", "g_teleport_projectiles", "g_teleport_time", "g_telefrags", "g_teleport_prediction"],
    run: RuleRun::Acts(|env, _| {
        cache(env, 0, 6)?;
        void(env)
    }),
};

/// `self.team = activator.team` in team games: a teleporter or pusher
/// used by someone then works for that team.
fn take_team(env: &mut RuleEnv) -> anyhow::Result<Option<[u32; 3]>> {
    if Vm::truth(env.global(2)) {
        let team = env.field(env.global(1), 0)?;
        env.set_field(env.global(0), 0, team)?;
    }
    void(env)
}

/// `void(void) teleport_use`: a used teleporter takes the team of the
/// one who used it, in team games.
pub(super) const TELEPORT_USE: Rule = Rule {
    function: "teleport_use",
    cvar: "sv_rust_teleport_push",
    code: 0xfc942d3074c4b81e,
    parms: &[],
    returns: 0,
    fields: &["team"],
    globals: &["self", "activator", "team_teams"],
    calls: &[],
    strings: &[],
    run: RuleRun::Acts(|env, _| take_team(env)),
};

/// `void(void) trigger_push_use`: a used jump pad takes the team of the
/// one who used it, in team games.
pub(super) const TRIGGER_PUSH_USE: Rule = Rule {
    function: "trigger_push_use",
    cvar: "sv_rust_teleport_push",
    code: 0xfc942d3074c4b81e,
    parms: &[],
    returns: 0,
    fields: &["team"],
    globals: &["self", "activator", "team_teams"],
    calls: &[],
    strings: &[],
    run: RuleRun::Acts(|env, _| take_team(env)),
};

/// `void(void) trigger_push_velocity_touch`: a player touching a
/// velocity pad with a target: its velocity computed
/// (`trigger_push_velocity_calculate_velocity`) from its own, from the
/// pad's centre (`g_trigger_push_use_trigger_origin`) or its origin, to
/// the target's centre, with the pad's height, speed, flags and count.
pub(super) const TRIGGER_PUSH_VELOCITY_TOUCH: Rule = Rule {
    function: "trigger_push_velocity_touch",
    cvar: "sv_rust_teleport_push",
    code: 0x70ee0fcb79113437,
    parms: &[],
    returns: 0,
    fields: &["classname", "enemy", "origin", "mins", "maxs", "velocity", "height", "speed", "spawnflags", "count"],
    globals: &["self", "other", "g_trigger_push_use_trigger_origin"],
    calls: &["trigger_push_velocity_calculate_velocity"],
    strings: &["player"],
    run: RuleRun::Acts(|env, _| {
        const ENEMY: usize = 1;
        const ORIGIN: usize = 2;
        const MINS: usize = 3;
        const MAXS: usize = 4;
        const VELOCITY: usize = 5;
        let other = env.global(1);
        let classname = env.field(other, 0)?;
        if env.vm.string(classname as i32) != env.vm.string(env.string(0)[0] as i32) {
            return void(env);
        }
        let me = env.global(0);
        let tgt = env.field(me, ENEMY)?;
        if !Vm::truth(tgt) {
            return void(env);
        }
        let torg = add(env.field_vec(tgt, ORIGIN)?, scale(add(env.field_vec(tgt, MINS)?, env.field_vec(tgt, MAXS)?), 0.5));
        let velocity = env.field_vector(other, VELOCITY)?;
        let from = if Vm::truth(env.global(2)) {
            add(env.field_vec(me, ORIGIN)?, scale(add(env.field_vec(me, MINS)?, env.field_vec(me, MAXS)?), 0.5))
        } else {
            env.field_vec(other, ORIGIN)?
        };
        let (height, speed, flags, count) = (env.field(me, 6)?, env.field(me, 7)?, env.field(me, 8)?, env.field(me, 9)?);
        let v = env.call(0, &[velocity, vec3(from), vec3(torg), [height, 0, 0], [speed, 0, 0], [flags, 0, 0], [count, 0, 0]])?;
        if other == 0 {
            // A write to the world: the QuakeC stops with its error.
            return Ok(None);
        }
        env.set_field_vec(other, VELOCITY, v.map(f32::from_bits))?;
        void(env)
    }),
};

/// `void(void) spawnfunc_trigger_push_velocity`: a velocity pad: not
/// copied per player, set up as a jump pad, the trigger origin cvar
/// cached once, a solid trigger brush touched by
/// [`TRIGGER_PUSH_VELOCITY_TOUCH`], its target found once all is spawned.
pub(super) const SPAWNFUNC_TRIGGER_PUSH_VELOCITY: Rule = Rule {
    function: "spawnfunc_trigger_push_velocity",
    cvar: "sv_rust_teleport_push",
    code: 0x60fc85b22b28f6db,
    parms: &[],
    returns: 0,
    fields: &["touch"],
    globals: &["self", "entity_not_per_player", "trigger_push_velocity_init_done", "g_trigger_push_use_trigger_origin"],
    calls: &["trigger_push_init", "cvar", "trigger_solid_brush_init", "entity_initialize", "trigger_push_velocity_touch", "trigger_push_findtarget"],
    strings: &["g_trigger_push_use_trigger_origin"],
    run: RuleRun::Acts(|env, _| {
        env.set_global_float(1, 1.0);
        env.call(0, &[])?;
        if !Vm::truth(env.global(2)) {
            let v = env.call(1, &[env.string(0)])?;
            env.set_global(3, v[0]);
            env.set_global_float(2, 1.0);
        }
        env.call(2, &[])?;
        let me = env.global(0);
        env.set_field(me, 0, env.function(4))?;
        env.call(3, &[ent(me), [env.function(5), 0, 0], arg(INITPRIO_FINDTARGET)])?;
        void(env)
    }),
};

/// `void(void) push_init`: the pushing movers' cvars cached
/// (`g_push_damage`, `g_push_damage_speed`, `g_push_trampledamage`,
/// `g_push_trampledamage_speed`).
pub(super) const PUSH_INIT: Rule = Rule {
    function: "push_init",
    cvar: "sv_rust_teleport_push",
    code: 0x1db54a6cceb97df8,
    parms: &[],
    returns: 0,
    fields: &[],
    globals: &["g_push_damage", "g_push_damage_speed", "g_push_trampledamage", "g_push_trampledamage_speed"],
    calls: &["cvar"],
    strings: &["g_push_damage", "g_push_damage_speed", "g_push_trampledamage", "g_push_trampledamage_speed"],
    run: RuleRun::Acts(|env, _| {
        cache(env, 0, 4)?;
        void(env)
    }),
};

/// `void(void) spawnfunc_light`: a Quake light, removed (lights are in
/// the map's lightmaps).
pub(super) const SPAWNFUNC_LIGHT: Rule = Rule {
    function: "spawnfunc_light",
    cvar: "sv_rust_lights",
    code: 0xa593073047e671e2,
    parms: &[],
    returns: 0,
    fields: &[],
    globals: &["self"],
    calls: &["remove"],
    strings: &[],
    run: RuleRun::Acts(|env, _| {
        env.call(0, &[ent(env.global(0))])?;
        void(env)
    }),
};

/// `void(void) spawnfunc_light_torch_small_walltorch`: a Quake torch,
/// shown as the tesla turret's head.
pub(super) const SPAWNFUNC_LIGHT_TORCH_SMALL_WALLTORCH: Rule = Rule {
    function: "spawnfunc_light_torch_small_walltorch",
    cvar: "sv_rust_lights",
    code: 0x45f034ad1b7bb142,
    parms: &[],
    returns: 0,
    fields: &[],
    globals: &["self"],
    calls: &["precache_model", "setmodel"],
    strings: &["models/turrets/tesla_head.md3"],
    run: RuleRun::Acts(|env, _| {
        env.call(0, &[env.string(0)])?;
        env.call(1, &[ent(env.global(0)), env.string(0)])?;
        void(env)
    }),
};

/// `void(void) spawnfunc_light_flame_large_yellow`: a Quake flame: no
/// model (`"null"`), the engine's flame effect.
pub(super) const SPAWNFUNC_LIGHT_FLAME_LARGE_YELLOW: Rule = Rule {
    function: "spawnfunc_light_flame_large_yellow",
    cvar: "sv_rust_lights",
    code: 0x9fe5aadde61d6e52,
    parms: &[],
    returns: 0,
    fields: &["effects"],
    globals: &["self"],
    calls: &["setmodel"],
    strings: &["null"],
    run: RuleRun::Acts(|env, _| {
        env.call(0, &[ent(env.global(0)), env.string(0)])?;
        let me = env.global(0);
        let effects = bitor(env.field_float(me, 0)?, EF_FLAME);
        env.set_field_float(me, 0, effects)?;
        void(env)
    }),
};

/// `void(string s, float n) sound_random_precache`: the sounds of a
/// numbered set precached: `s.wav` alone when `n` is below 1, else
/// `s1.wav` to `sn.wav`.
pub(super) const SOUND_RANDOM_PRECACHE: Rule = Rule {
    function: "sound_random_precache",
    cvar: "sv_rust_sound_precache",
    code: 0xed3178b7ab80b75,
    parms: &[1, 1],
    returns: 0,
    fields: &[],
    globals: &[],
    calls: &["vm_strcat", "precache_sound", "vm_ftos"],
    strings: &[".wav"],
    run: RuleRun::Acts(|env, a| {
        let (s, n) = (a[0][0], f32::from_bits(a[1][0]));
        if n < 1.0 {
            let name = env.call(0, &[[s, 0, 0], env.string(0)])?;
            env.call(1, &[name])?;
            return void(env);
        }
        let mut i = 1.0f32;
        while i <= n {
            let number = env.call(2, &[arg(i)])?;
            let name = env.call(0, &[[s, 0, 0], number, env.string(0)])?;
            env.call(1, &[name])?;
            i += 1.0;
        }
        void(env)
    }),
};
