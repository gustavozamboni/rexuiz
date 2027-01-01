//! Impulse triggers (`server/trigger_impulse.qc`: pushing towards a
//! target, accelerating or slowing, pulling or repelling around a
//! centre) and target pushers (`server/target_push.qc`). Behind
//! `sv_rust_trigger_impulse`.
//!
//! Compatibility kept from the QuakeC as compiled:
//! - a vector times two floats is `(v * a) * b`, each component on its
//!   own;
//! - `trigger_impulse_affected` asks for the client type of `other`, not
//!   of the entity it is given (the same in every call);
//! - `flags & ~FLAG_ONGROUND` is a bitwise and with -513.

use super::{arg, ent, qdiv};
use crate::vm::{Rule, RuleEnv, RuleRun, Vm};
use rexuiz_game::quakec::bitand;

/// A void function's result: the return slot left as it is.
fn void(env: &RuleEnv) -> anyhow::Result<Option<[u32; 3]>> {
    Ok(Some([env.vm.globals[0]; 3]))
}

/// `a * f` for a vector, as `MUL_VF` does.
fn scale(a: [f32; 3], f: f32) -> [f32; 3] {
    a.map(|x| x * f)
}

/// `a + b`, `a - b` for vectors.
fn add(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}
fn sub(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

/// A vector as an argument.
fn vec3(v: [f32; 3]) -> [u32; 3] {
    v.map(f32::to_bits)
}

/// `float(entity e) trigger_impulse_affected`: whether an impulse moves
/// `e`, a living creature, a projectile or a tossed entity, and for how
/// long (`trigger_impulse_frametime`): the frame of the player being
/// moved (`physics_frametime`, 0 out of its physics) when `other` is a
/// real client or a vehicle a real client drives, else the server's
/// frame.
pub(super) const TRIGGER_IMPULSE_AFFECTED: Rule = Rule {
    function: "trigger_impulse_affected",
    cvar: "sv_rust_trigger_impulse",
    code: 0x20c1b62fe84a4f71,
    parms: &[1],
    returns: 1,
    fields: &["iscreature", "flags", "movetype", "deadflag", "owner"],
    globals: &["other", "physics_current_player", "physics_frametime", "trigger_impulse_frametime", "frametime"],
    calls: &["clienttype", "player_entity"],
    strings: &[],
    run: RuleRun::Acts(|env, a| {
        const ISCREATURE: usize = 0;
        const FLAGS: usize = 1;
        const MOVETYPE: usize = 2;
        const DEADFLAG: usize = 3;
        const OWNER: usize = 4;
        /// `FLAG_PROJECTILE`, `VM_MOVETYPE_TOSS`, `VM_CLIENTTYPE_REAL`.
        const FLAG_PROJECTILE: i32 = 32768;
        const MOVETYPE_TOSS: f32 = 6.0;
        const CLIENTTYPE_REAL: f32 = 1.0;
        let no = Ok(Some([0, 0, 0]));
        let e = a[0][0];
        if !env.field_true(e, ISCREATURE)? && bitand(env.field_float(e, FLAGS)?, FLAG_PROJECTILE) == 0.0 && env.field_float(e, MOVETYPE)? != MOVETYPE_TOSS {
            return no;
        }
        if env.field_true(e, DEADFLAG)? && env.field_true(e, ISCREATURE)? {
            return no;
        }
        let other = env.global(0);
        let mut real = f32::from_bits(env.call(0, &[ent(other)])?[0]) == CLIENTTYPE_REAL;
        if !real {
            let owner = env.field(other, OWNER)?;
            if owner != 0 && env.call(1, &[ent(owner)])?[0] == other {
                let owner = env.field(env.global(0), OWNER)?;
                real = f32::from_bits(env.call(0, &[ent(owner)])?[0]) == CLIENTTYPE_REAL;
            }
        }
        if real {
            let t = if Vm::truth(env.global(1)) { env.global(2) } else { 0f32.to_bits() };
            env.set_global(3, t);
        } else {
            env.set_global(3, env.global(4));
        }
        Ok(Some([(env.global_float(3) > 0.0) as u32 as f32, 0.0, 0.0].map(f32::to_bits)))
    }),
};

/// `trigger_impulse_affected(other)` and the touch really inside the
/// brush (`trigger_exact_hit`): whether a touch acts. `affected` and
/// `exact` are the calls' places in the rule's `calls`.
fn touching(env: &mut RuleEnv, affected: usize, exact: usize) -> anyhow::Result<bool> {
    let other = env.global(1);
    Ok(Vm::truth(env.call(affected, &[ent(other)])?[0]) && Vm::truth(env.call(exact, &[])?[0]))
}

/// `void(void) trigger_impulse_touch1`: `other` pushed towards the
/// trigger's target (`enemy`) by `strength` a second, off the ground.
pub(super) const TRIGGER_IMPULSE_TOUCH1: Rule = Rule {
    function: "trigger_impulse_touch1",
    cvar: "sv_rust_trigger_impulse",
    code: 0x605074fac7dbb2da,
    parms: &[],
    returns: 0,
    fields: &["velocity", "enemy", "origin", "strength", "flags"],
    globals: &["self", "other", "trigger_impulse_frametime"],
    calls: &["trigger_impulse_affected", "trigger_exact_hit", "normalize"],
    strings: &[],
    run: RuleRun::Acts(|env, _| {
        if !touching(env, 0, 1)? {
            return void(env);
        }
        let (me, other) = (env.global(0), env.global(1));
        let to = sub(env.field_vec(env.field(me, 1)?, 2)?, env.field_vec(me, 2)?);
        let dir = env.call(2, &[vec3(to)])?.map(f32::from_bits);
        let (me, other) = (env.global(0), other);
        let push = scale(scale(dir, env.field_float(me, 3)?), env.global_float(2));
        env.set_field_vec(other, 0, add(env.field_vec(other, 0)?, push))?;
        env.set_field_float(other, 4, bitand(env.field_float(other, 4)?, -513))?;
        void(env)
    }),
};

/// `void(void) trigger_impulse_touch2`: `other`'s speed multiplied by
/// `strength` a second (1 leaves it, below slows, above speeds up).
pub(super) const TRIGGER_IMPULSE_TOUCH2: Rule = Rule {
    function: "trigger_impulse_touch2",
    cvar: "sv_rust_trigger_impulse",
    code: 0xfb279d86d3f3e1e8,
    parms: &[],
    returns: 0,
    fields: &["velocity", "strength"],
    globals: &["self", "other", "trigger_impulse_frametime"],
    calls: &["trigger_impulse_affected", "trigger_exact_hit", "pow"],
    strings: &[],
    run: RuleRun::Acts(|env, _| {
        if !touching(env, 0, 1)? {
            return void(env);
        }
        let (me, other) = (env.global(0), env.global(1));
        let f = f32::from_bits(env.call(2, &[arg(env.field_float(me, 1)?), arg(env.global_float(2))])?[0]);
        env.set_field_vec(other, 0, scale(env.field_vec(other, 0)?, f))?;
        void(env)
    }),
};

/// `void(void) trigger_impulse_touch3`: `other` pushed away from the
/// trigger's centre (pulled with a negative `strength`): the trigger's
/// sphere set again (`radius`), the push `strength` a second, or with a
/// `falloff` of 1 stronger at the centre, of 2 stronger at the edge.
pub(super) const TRIGGER_IMPULSE_TOUCH3: Rule = Rule {
    function: "trigger_impulse_touch3",
    cvar: "sv_rust_trigger_impulse",
    code: 0xe2238672d2c2bdd8,
    parms: &[],
    returns: 0,
    fields: &["origin", "mins", "maxs", "radius", "falloff", "strength", "velocity"],
    globals: &["self", "other", "trigger_impulse_frametime"],
    calls: &["trigger_impulse_affected", "trigger_exact_hit", "setsize", "vlen", "min", "normalize"],
    strings: &[],
    run: RuleRun::Acts(|env, _| {
        const ORIGIN: usize = 0;
        const MINS: usize = 1;
        const MAXS: usize = 2;
        const RADIUS: usize = 3;
        const FALLOFF: usize = 4;
        const STRENGTH: usize = 5;
        const VELOCITY: usize = 6;
        let other = env.global(1);
        if !Vm::truth(env.call(0, &[ent(other)])?[0]) {
            return void(env);
        }
        // `ENTITY_CENTER(other)`, before the exact touch.
        let other = env.global(1);
        let o = add(env.field_vec(other, ORIGIN)?, scale(add(env.field_vec(other, MINS)?, env.field_vec(other, MAXS)?), 0.5));
        if !Vm::truth(env.call(1, &[])?[0]) {
            return void(env);
        }
        let me = env.global(0);
        let radius = env.field_float(me, RADIUS)?;
        env.call(2, &[ent(me), vec3(scale([-1.0; 3], radius)), vec3(scale([1.0; 3], radius))])?;
        let me = env.global(0);
        let radius = env.field_float(me, RADIUS)?;
        let distance = env.call(3, &[vec3(sub(env.field_vec(me, ORIGIN)?, o))])?;
        let mut s = f32::from_bits(env.call(4, &[arg(radius), distance])?[0]);
        let me = env.global(0);
        let falloff = env.field_float(me, FALLOFF)?;
        s = if falloff == 1.0 {
            (1.0 - qdiv(s, env.field_float(me, RADIUS)?)) * env.field_float(me, STRENGTH)?
        } else if falloff == 2.0 {
            qdiv(s, env.field_float(me, RADIUS)?) * env.field_float(me, STRENGTH)?
        } else {
            env.field_float(me, STRENGTH)?
        };
        let other = env.global(1);
        let velocity = env.field_vec(other, VELOCITY)?;
        let dir = env.call(5, &[vec3(sub(o, env.field_vec(env.global(0), ORIGIN)?))])?.map(f32::from_bits);
        let push = scale(scale(dir, s), env.global_float(2));
        env.set_field_vec(other, VELOCITY, add(velocity, push))?;
        void(env)
    }),
};

/// `float(entity to, float sf) trigger_impulse_prediction_send`: the
/// trigger sent for the clients to predict it
/// (`NET_CSQC_TRIGGER_IMPULSE_PREDICTION`, 53): its model, origin and
/// box, its kind (1 with its target's origin, 2, or 3 with its radius
/// and falloff), its strength; `TRUE`.
pub(super) const TRIGGER_IMPULSE_PREDICTION_SEND: Rule = Rule {
    function: "trigger_impulse_prediction_send",
    cvar: "sv_rust_trigger_impulse",
    code: 0xb0d40ee1e4733404,
    parms: &[1, 1],
    returns: 1,
    fields: &["modelindex", "origin", "mins", "maxs", "touch", "enemy", "radius", "falloff", "strength"],
    globals: &["self", "MSG_ENTITY"],
    calls: &["vm_WriteByte", "vm_WriteCoord", "trigger_impulse_touch1", "trigger_impulse_touch2"],
    strings: &[],
    run: RuleRun::Acts(|env, _| {
        const MODELINDEX: usize = 0;
        const ORIGIN: usize = 1;
        const MINS: usize = 2;
        const MAXS: usize = 3;
        const TOUCH: usize = 4;
        const ENEMY: usize = 5;
        const RADIUS: usize = 6;
        const FALLOFF: usize = 7;
        const STRENGTH: usize = 8;
        let to = [env.global(1), 0, 0];
        let byte = |env: &mut RuleEnv, x: f32| env.call(0, &[to, arg(x)]).map(|_| ());
        let coord = |env: &mut RuleEnv, x: f32| env.call(1, &[to, arg(x)]).map(|_| ());
        byte(env, 53.0)?;
        let me = env.global(0);
        coord(env, env.field_float(me, MODELINDEX)?)?;
        for k in [ORIGIN, MINS, MAXS] {
            for x in env.field_vec(env.global(0), k)? {
                coord(env, x)?;
            }
        }
        let me = env.global(0);
        let touch = env.field(me, TOUCH)?;
        if touch == env.function(2) {
            byte(env, 1.0)?;
            for i in 0..3 {
                let enemy = env.field(env.global(0), ENEMY)?;
                coord(env, env.field_vec(enemy, ORIGIN)?[i])?;
            }
        } else if touch == env.function(3) {
            byte(env, 2.0)?;
        } else {
            byte(env, 3.0)?;
            coord(env, env.field_float(env.global(0), RADIUS)?)?;
            coord(env, env.field_float(env.global(0), FALLOFF)?)?;
        }
        coord(env, env.field_float(env.global(0), STRENGTH)?)?;
        // `TRUE`.
        Ok(Some([1f32.to_bits(), 0, 0]))
    }),
};

/// `void(void) trigger_impulse_finalize`: the trigger sent to the
/// clients for prediction, with `g_trigger_impulse_prediction`.
pub(super) const TRIGGER_IMPULSE_FINALIZE: Rule = Rule {
    function: "trigger_impulse_finalize",
    cvar: "sv_rust_trigger_impulse",
    code: 0xf7fbdbba7738e427,
    parms: &[],
    returns: 0,
    fields: &[],
    globals: &["self"],
    calls: &["cvar", "net_link_entity", "trigger_impulse_prediction_send"],
    strings: &["g_trigger_impulse_prediction"],
    run: RuleRun::Acts(|env, _| {
        if Vm::truth(env.call(0, &[env.string(0)])?[0]) {
            env.call(1, &[ent(env.global(0)), arg(1.0), arg(0.0), [env.function(2), 0, 0]])?;
        }
        void(env)
    }),
};

/// `void(void) trigger_impulse_find_target`: the trigger's target found
/// (the first entity of its name): it pushes towards it; without one, the
/// QuakeC's error (left to it).
pub(super) const TRIGGER_IMPULSE_FIND_TARGET: Rule = Rule {
    function: "trigger_impulse_find_target",
    cvar: "sv_rust_trigger_impulse",
    code: 0xaaef78e3c97bf790,
    parms: &[],
    returns: 0,
    fields: &["enemy", "target", "targetname", "touch"],
    globals: &["self"],
    calls: &["find", "trigger_impulse_touch1", "trigger_impulse_finalize"],
    strings: &[],
    run: RuleRun::Acts(|env, _| {
        let me = env.global(0);
        let target = env.field(me, 1)?;
        let found = env.call(0, &[ent(0), [env.field_ofs(2), 0, 0], [target, 0, 0]])?[0];
        if found == 0 {
            // "trigger_impulse: target entity not found": the entity is
            // removed with the QuakeC's error.
            return Ok(None);
        }
        let me = env.global(0);
        env.set_field(me, 0, found)?;
        env.set_field(me, 3, env.function(1))?;
        env.call(2, &[])?;
        void(env)
    }),
};

/// `void(void) spawnfunc_trigger_impulse`: a brush pushing towards its
/// target (`strength` 950 times `g_triggerimpulse_directional_multiplier`
/// by default; the target found with the others', `INITPRIO_FINDTARGET`),
/// or without one around its centre within `radius` (2000 times
/// `g_triggerimpulse_radial_multiplier`), or else multiplying speeds
/// (0.9, raised to `g_triggerimpulse_accel_power`, times
/// `g_triggerimpulse_accel_multiplier`).
pub(super) const SPAWNFUNC_TRIGGER_IMPULSE: Rule = Rule {
    function: "spawnfunc_trigger_impulse",
    cvar: "sv_rust_trigger_impulse",
    code: 0xa2dec47368677ea7,
    parms: &[],
    returns: 0,
    fields: &["target", "strength", "radius", "origin", "touch"],
    globals: &["self"],
    calls: &["trigger_solid_brush_init", "entity_initialize", "trigger_impulse_find_target", "cvar", "setorigin", "setsize", "trigger_impulse_touch3", "trigger_impulse_finalize", "pow", "trigger_impulse_touch2"],
    strings: &["g_triggerimpulse_directional_multiplier", "g_triggerimpulse_radial_multiplier", "g_triggerimpulse_accel_power", "g_triggerimpulse_accel_multiplier"],
    run: RuleRun::Acts(|env, _| {
        const TARGET: usize = 0;
        const STRENGTH: usize = 1;
        const RADIUS: usize = 2;
        const ORIGIN: usize = 3;
        const TOUCH: usize = 4;
        let cvar = |env: &mut RuleEnv, k: usize| -> anyhow::Result<f32> { Ok(f32::from_bits(env.call(3, &[env.string(k)])?[0])) };
        env.call(0, &[])?;
        let me = env.global(0);
        if !env.vm.string(env.field(me, TARGET)? as i32).is_empty() {
            if !env.field_true(me, STRENGTH)? {
                let s = 950.0 * cvar(env, 0)?;
                env.set_field_float(me, STRENGTH, s)?;
            }
            env.call(1, &[ent(me), [env.function(2), 0, 0], arg(4.0)])?;
        } else if env.field_true(me, RADIUS)? {
            if !env.field_true(me, STRENGTH)? {
                let s = 2000.0 * cvar(env, 1)?;
                env.set_field_float(me, STRENGTH, s)?;
            }
            let me = env.global(0);
            env.call(4, &[ent(me), env.field_vector(me, ORIGIN)?])?;
            let me = env.global(0);
            let radius = env.field_float(me, RADIUS)?;
            env.call(5, &[ent(me), vec3(scale([-1.0; 3], radius)), vec3(scale([1.0; 3], radius))])?;
            env.set_field(env.global(0), TOUCH, env.function(6))?;
            env.call(7, &[])?;
        } else {
            if !env.field_true(me, STRENGTH)? {
                env.set_field_float(me, STRENGTH, 0.9)?;
            }
            let strength = env.field_float(me, STRENGTH)?;
            let power = cvar(env, 2)?;
            let raised = f32::from_bits(env.call(8, &[arg(strength), arg(power)])?[0]);
            let s = raised * cvar(env, 3)?;
            env.set_field_float(env.global(0), STRENGTH, s)?;
            env.set_field(env.global(0), TOUCH, env.function(9))?;
            env.call(7, &[])?;
        }
        void(env)
    }),
};

/// `void(void) target_push_use`: the activator pushed as by a jump pad
/// (`trigger_push_touch` with it as `other`).
pub(super) const TARGET_PUSH_USE: Rule = Rule {
    function: "target_push_use",
    cvar: "sv_rust_trigger_impulse",
    code: 0xa44e63e6393adbf1,
    parms: &[],
    returns: 0,
    fields: &[],
    globals: &["other", "activator"],
    calls: &["trigger_push_touch"],
    strings: &[],
    run: RuleRun::Acts(|env, _| {
        let old = env.global(0);
        env.set_global(0, env.global(1));
        env.call(0, &[])?;
        env.set_global(0, old);
        void(env)
    }),
};

/// `void(void) spawnfunc_target_push`: a pusher used by triggers: its
/// direction from its angles when it has a speed (1000 by default),
/// times `g_target_push_speed_factor` (read once); its target found with
/// the others' (`trigger_push_findtarget`).
pub(super) const SPAWNFUNC_TARGET_PUSH: Rule = Rule {
    function: "spawnfunc_target_push",
    cvar: "sv_rust_trigger_impulse",
    code: 0x83b45e842636cc64,
    parms: &[],
    returns: 0,
    fields: &["spawnflags", "speed", "use", "movedir", "noise"],
    globals: &["self", "target_push_init_done", "g_target_push_speed_factor"],
    calls: &["cvar", "entity_movedir_setup", "target_push_use", "precache_sound", "entity_initialize", "trigger_push_findtarget"],
    strings: &["g_target_push_speed_factor"],
    run: RuleRun::Acts(|env, _| {
        const SPAWNFLAGS: usize = 0;
        const SPEED: usize = 1;
        const USE: usize = 2;
        const MOVEDIR: usize = 3;
        const NOISE: usize = 4;
        if !Vm::truth(env.global(1)) {
            env.set_global_float(1, 1.0);
            let factor = env.call(0, &[env.string(0)])?[0];
            env.set_global(2, factor);
        }
        let me = env.global(0);
        env.set_field_float(me, SPAWNFLAGS, 0.0)?;
        if env.field_true(me, SPEED)? {
            env.call(1, &[])?;
        }
        let me = env.global(0);
        env.set_field(me, USE, env.function(2))?;
        if !env.field_true(me, SPEED)? {
            env.set_field_float(me, SPEED, 1000.0)?;
        }
        let movedir = scale(scale(env.field_vec(me, MOVEDIR)?, env.field_float(me, SPEED)?), env.global_float(2));
        env.set_field_vec(me, MOVEDIR, movedir)?;
        let noise = env.field(me, NOISE)?;
        env.call(3, &[[noise, 0, 0]])?;
        let me = env.global(0);
        env.call(4, &[ent(me), [env.function(5), 0, 0], arg(4.0)])?;
        void(env)
    }),
};
