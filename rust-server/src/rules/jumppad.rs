//! The jump pads' throw (`client-server/trigger_push.qc`): the velocity
//! that lands a jump at its target, and the `trigger_push_velocity`
//! variant mixing the player's own direction and speed. Switched by
//! `sv_rust_jumppad`.
//!
//! Every step rounds as the VM does: floats in single precision, `vlen`
//! and `normalize` in double then single (the engine's builtins), `/`
//! giving 0 for a division by 0, `vec * '0 0 1'` multiplying each
//! component (so an infinity there still makes NaNs, as in the VM).

use super::{qdiv, vec3};
use crate::vm::{Rule, RuleEnv, RuleRun};
use rexuiz_assets::math::normalize;

const GLOBALS: &[&str] = &["sv_gravity", "trigger_push_calculate_velocity_flighttime", "other", "frametime"];
const G_GRAVITY: usize = 0;
const G_FLIGHTTIME: usize = 1;
const G_OTHER: usize = 2;
const G_FRAMETIME: usize = 3;

const FIELDS: &[&str] = &["velocity"];
const VELOCITY: usize = 0;

const CALLS: &[&str] = &["trigger_push_calculate_velocity"];
const F_CALCULATE: usize = 0;

/// `TRIGGER_PUSH_VELOCITY_*` spawn flags (`client-server/trigger_push.qc`).
const PLAYERDIR_XY: i32 = 1;
const ADD_XY: i32 = 2;
const PLAYERDIR_Z: i32 = 4;
const ADD_Z: i32 = 8;

fn vector(a: [u32; 3]) -> [f32; 3] {
    a.map(f32::from_bits)
}

/// `vlen` (builtin 12): the length in double, rounded to single.
fn vlen(v: [f32; 3]) -> f32 {
    let v = v.map(f64::from);
    (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt() as f32
}

/// `v - s * '0 0 1'`, component by component as the VM computes it.
fn minus_up(v: [f32; 3], s: f32) -> [f32; 3] {
    [v[0] - s * 0.0, v[1] - s * 0.0, v[2] - s * 1.0]
}

/// `max(a, b)` of two (`VM_max`): `a` only if above `b`.
fn max2(a: f32, b: f32) -> f32 {
    rexuiz_game::quakec::max(&[a, b])
}

/// The throw from `org` to `torg` peaking `ht` above the higher of the
/// two (raised to the drop plus `sv_gravity * 0.05`), and its flight
/// time (rising plus falling). Gravity 0 gives zero times and speeds.
pub(super) fn calculate_velocity(org: [f32; 3], torg: [f32; 3], ht: f32, gravity: f32) -> ([f32; 3], f32) {
    let ht = max2(ht, org[2] - torg[2] + gravity * 0.05);
    let zdist = torg[2] - org[2] + ht;
    let to: [f32; 3] = std::array::from_fn(|i| torg[i] - org[i]);
    let sdist = vlen(minus_up(to, zdist.abs()));
    let sdir = normalize(minus_up(to, zdist));
    let t1 = qdiv(zdist, 0.5 * gravity).sqrt();
    let t2 = qdiv(ht, 0.5 * gravity).sqrt();
    let vz = if torg[2] > org[2] { t1 * gravity } else { t2 * gravity };
    let flighttime = t1 + t2;
    let vs = qdiv(sdist, flighttime);
    let v = [sdir[0] * vs + vz * 0.0, sdir[1] * vs + vz * 0.0, sdir[2] * vs + vz * 1.0];
    (v, flighttime)
}

pub(super) const TRIGGER_PUSH_CALCULATE_VELOCITY: Rule = Rule {
    function: "trigger_push_calculate_velocity",
    cvar: "sv_rust_jumppad",
    code: 0xb813be0a7e99a14f,
    parms: &[3, 3, 1],
    returns: 3,
    fields: &[],
    globals: GLOBALS,
    calls: &[],
    strings: &[],
    run: RuleRun::Acts(push_calculate_velocity),
};

/// `trigger_push_calculate_velocity(org, torg, ht)`: the throw, its
/// flight time left in `trigger_push_calculate_velocity_flighttime`.
fn push_calculate_velocity(env: &mut RuleEnv, a: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    let gravity = env.global_float(G_GRAVITY);
    let (v, t) = calculate_velocity(vector(a[0]), vector(a[1]), f32::from_bits(a[2][0]), gravity);
    env.set_global_float(G_FLIGHTTIME, t);
    Ok(Some(vec3(v)))
}

pub(super) const TRIGGER_PUSH_VELOCITY_CALCULATE_VELOCITY: Rule = Rule {
    function: "trigger_push_velocity_calculate_velocity",
    cvar: "sv_rust_jumppad",
    code: 0x04ddcea7286973a9,
    parms: &[3, 3, 3, 1, 1, 1, 1],
    returns: 3,
    fields: FIELDS,
    globals: GLOBALS,
    calls: CALLS,
    strings: &[],
    run: RuleRun::Acts(push_velocity_calculate_velocity),
};

/// `trigger_push_velocity_calculate_velocity(ov, org, torg, ht, speed,
/// spawnflags, count)`: the new velocity of one at `ov`. Across, its
/// own direction at `speed` (`PLAYERDIR_XY`) or the throw's; up,
/// `count` (`PLAYERDIR_Z`) or the throw's; each added over a frame
/// (`ADD_XY`, `ADD_Z`, the latter to `other`'s up speed) or set.
fn push_velocity_calculate_velocity(env: &mut RuleEnv, a: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    let mut ov = vector(a[0]);
    let f = |k: usize| f32::from_bits(a[k][0]);
    let (speed, flags, count) = (f(4), f(5) as i32, f(6));
    let throw = |env: &mut RuleEnv| -> anyhow::Result<[f32; 3]> { Ok(vector(env.call(F_CALCULATE, &[a[1], a[2], a[3]])?)) };
    let xy = if flags & PLAYERDIR_XY != 0 {
        let n = normalize([ov[0], ov[1], 0.0]);
        n.map(|c| speed * c)
    } else {
        throw(env)?
    };
    let z = if flags & PLAYERDIR_Z != 0 { count * 1.0 } else { throw(env)?[2] };
    let frametime = env.global_float(G_FRAMETIME);
    if flags & ADD_XY != 0 {
        ov[0] += xy[0] * frametime;
        ov[1] += xy[1] * frametime;
    } else {
        ov[0] = xy[0];
        ov[1] = xy[1];
    }
    ov[2] = if flags & ADD_Z != 0 {
        let other = env.global(G_OTHER);
        env.field_vec(other, VELOCITY)?[2] + z * frametime
    } else {
        z
    };
    Ok(Some(vec3(ov)))
}

pub(super) const TRIGGER_PUSH_FINDTARGET: Rule = Rule {
    function: "trigger_push_findtarget",
    cvar: "sv_rust_jumppad",
    code: 0x54c3526a36dfbacc,
    parms: &[],
    returns: 0,
    fields: &["absmin", "absmax", "target", "targetname", "enemy", "origin", "movedir", "mins", "maxs", "height", "solid", "velocity", "dest", "movetype", "modelindex"],
    globals: &["self", "PL_MIN", "PL_MAX", "trigger_push_calculate_velocity_flighttime", "trace_endpos", "g_trigger_push_prediction"],
    calls: &[
        "find",
        "cvar",
        "trigger_push_calculate_velocity",
        "spawn",
        "setorigin",
        "setsize",
        "vm_tracetoss",
        "remove",
        "waypoint_spawnforteleporter",
        "net_link_entity",
        "trigger_push_prediction_send",
    ],
    strings: &["sv_jumppads_target_adjust_height"],
    run: RuleRun::Acts(push_findtarget),
};

/// `trigger_push_findtarget` (`server/trigger_push.qc`), once the map
/// is spawned: a jump pad with a `target` finds it (its `enemy`, raised
/// by `sv_jumppads_target_adjust_height`), and its throw (`movedir`)
/// from a typical start (its middle, a player's height above its top)
/// to the target's centre; a touchable one also lands a test body there
/// (`vm_tracetoss`) for a bot waypoint at the landing (`dest`). Clients
/// predict it with `g_trigger_push_prediction` (a target that does not
/// move, a model). A missing target is left to the QuakeC, which aborts
/// the entity.
fn push_findtarget(env: &mut RuleEnv, _: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    const ABSMIN: usize = 0;
    const ABSMAX: usize = 1;
    const TARGET: usize = 2;
    const TARGETNAME: usize = 3;
    const ENEMY: usize = 4;
    const ORIGIN: usize = 5;
    const MOVEDIR: usize = 6;
    const MINS: usize = 7;
    const MAXS: usize = 8;
    const HEIGHT: usize = 9;
    const SOLID: usize = 10;
    const PUSHED_VELOCITY: usize = 11;
    const DEST: usize = 12;
    const MOVETYPE: usize = 13;
    const MODELINDEX: usize = 14;
    const G_SELF: usize = 0;
    const G_PL_MIN: usize = 1;
    const G_PL_MAX: usize = 2;
    const G_FLIGHT: usize = 3;
    const G_TRACE_ENDPOS: usize = 4;
    const G_PREDICTION: usize = 5;
    const F_FIND: usize = 0;
    const F_CVAR: usize = 1;
    const F_THROW: usize = 2;
    const F_SPAWN: usize = 3;
    const F_SETORIGIN: usize = 4;
    const F_SETSIZE: usize = 5;
    const F_TRACETOSS: usize = 6;
    const F_REMOVE: usize = 7;
    const F_WAYPOINT: usize = 8;
    const F_NET_LINK: usize = 9;
    const F_PREDICTION_SEND: usize = 10;
    const S_ADJUST: usize = 0;
    /// `VM_SOLID_TRIGGER`, `VM_MOVETYPE_NONE` (`server/vm.qh`).
    const SOLID_TRIGGER: f32 = 1.0;
    const MOVETYPE_NONE: f32 = 0.0;
    let me = env.global(G_SELF);
    let (lo, hi) = (env.field_vec(me, ABSMIN)?, env.field_vec(me, ABSMAX)?);
    let mut org: [f32; 3] = std::array::from_fn(|i| (lo[i] + hi[i]) * 0.5);
    org[2] = hi[2] - env.global_vec(G_PL_MIN)[2];
    let target = env.field(me, TARGET)?;
    if !env.vm.string(target as i32).is_empty() {
        let name_field = env.field_ofs(TARGETNAME);
        let tgt = env.call(F_FIND, &[[0; 3], [name_field, 0, 0], [target, 0, 0]])?[0];
        if tgt == 0 {
            return Ok(None);
        }
        env.set_field(me, ENEMY, tgt)?;
        let name = env.string(S_ADJUST);
        let raise = f32::from_bits(env.call(F_CVAR, &[name])?[0]);
        let o = env.field_vec(tgt, ORIGIN)?;
        env.set_field_vec(tgt, ORIGIN, [o[0] + raise * 0.0, o[1] + raise * 0.0, o[2] + raise * 1.0])?;
        let me = env.global(G_SELF);
        let tgt = env.field(me, ENEMY)?;
        let (o, tlo, thi) = (env.field_vec(tgt, ORIGIN)?, env.field_vec(tgt, MINS)?, env.field_vec(tgt, MAXS)?);
        let torg: [f32; 3] = std::array::from_fn(|i| o[i] + (tlo[i] + thi[i]) * 0.5);
        let height = env.field(me, HEIGHT)?;
        let v = env.call(F_THROW, &[vec3(org), vec3(torg), [height, 0, 0]])?;
        let me = env.global(G_SELF);
        env.set_field_vec(me, MOVEDIR, vector(v))?;
        let flighttime = env.global(G_FLIGHT);
        if env.field_float(me, SOLID)? == SOLID_TRIGGER {
            let e = env.call(F_SPAWN, &[])?[0];
            env.call(F_SETORIGIN, &[[e, 0, 0], vec3(org)])?;
            let (pmin, pmax) = (vec3(env.global_vec(G_PL_MIN)), vec3(env.global_vec(G_PL_MAX)));
            env.call(F_SETSIZE, &[[e, 0, 0], pmin, pmax])?;
            let me = env.global(G_SELF);
            let push = env.field_vector(me, MOVEDIR)?;
            env.set_field_vec(e, PUSHED_VELOCITY, vector(push))?;
            env.call(F_TRACETOSS, &[[e, 0, 0], [e, 0, 0]])?;
            let end = vec3(env.global_vec(G_TRACE_ENDPOS));
            let me = env.global(G_SELF);
            env.set_field_vec(me, DEST, vector(end))?;
            env.call(F_REMOVE, &[[e, 0, 0]])?;
            let me = env.global(G_SELF);
            let dest = env.field_vector(me, DEST)?;
            env.call(F_WAYPOINT, &[[me, 0, 0], dest, [flighttime, 0, 0]])?;
        }
    }
    let me = env.global(G_SELF);
    let enemy = env.field(me, ENEMY)?;
    if env.global_true(G_PREDICTION) && enemy != 0 && env.field_float(enemy, MOVETYPE)? == MOVETYPE_NONE && env.field_true(me, MODELINDEX)? {
        let send = env.function(F_PREDICTION_SEND);
        env.call(F_NET_LINK, &[[me, 0, 0], [1.0f32.to_bits(), 0, 0], [0; 3], [send, 0, 0]])?;
    }
    Ok(Some([env.vm.globals[0]; 3]))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A throw up 100 units and across 300 under gravity 800, peaking
    /// 50 above the target: rising `sqrt(150 / 400)`, falling
    /// `sqrt(50 / 400)`. As in the QuakeC, the "across" part keeps the
    /// height left after the climb (`'300 0 -50'`): its length over the
    /// flight time, along its direction, plus the climb's speed.
    #[test]
    fn throws_up_to_the_target() {
        let (v, t) = calculate_velocity([0.0; 3], [300.0, 0.0, 100.0], 50.0, 800.0);
        let (t1, t2) = ((150.0f32 / 400.0).sqrt(), (50.0f32 / 400.0).sqrt());
        assert_eq!(t, t1 + t2);
        let across = [300.0, 0.0, -50.0];
        let (dir, vs) = (normalize(across), qdiv(vlen(across), t1 + t2));
        assert_eq!(v, [dir[0] * vs, 0.0, dir[2] * vs + t1 * 800.0]);
        assert!(v[0] > 0.0 && v[2] > 0.0);
    }

    /// Gravity 0: the VM's division by 0 gives 0, so no throw at all
    /// (where Rust's would give infinities).
    #[test]
    fn no_gravity_no_throw() {
        let (v, t) = calculate_velocity([0.0; 3], [300.0, 0.0, 100.0], 50.0, 0.0);
        assert_eq!((v, t), ([0.0; 3], 0.0));
    }
}
