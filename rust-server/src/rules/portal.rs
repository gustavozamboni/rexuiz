//! The porto's portals (`server/portal.qc`): their states (waiting,
//! in, out, broken), connecting an in-portal to an out-portal, their
//! removal, damage, lifetime, visibility, and two geometry helpers.
//! Switched by `sv_rust_portals`.
//!
//! An in-portal (red) sends what touches it to its out-portal (blue, or
//! both ways with `g_portal_bidirectional`); `aiment` is the player who
//! shot them, `enemy` the other portal once connected.

use super::{arg, ent, float, vec3};
use crate::vm::{Rule, RuleEnv, RuleRun, Vm};
use rexuiz_game::quakec::{add, bitor, dot, min, scale};

/// `VM_SOLID_NOT`, `VM_SOLID_TRIGGER`.
const SOLID_NOT: f32 = 0.0;
const SOLID_TRIGGER: f32 = 1.0;
/// `VM_EF_ADDITIVE`, `VM_EF_RED`, `VM_EF_STARDUST | VM_EF_BLUE`.
const EF_ADDITIVE: f32 = 32.0;
const EF_RED: f32 = 128.0;
const EF_STARDUST_BLUE: f32 = 2112.0;
/// `PLAYER_IS_INDEPENDENT`: a player in its own world (`clipgroup`).
const INDEPENDENT_CLIPGROUP: f32 = 1337.0;

fn done(env: &RuleEnv) -> anyhow::Result<Option<[u32; 3]>> {
    Ok(Some([env.vm.globals[0]; 3]))
}

fn truth_f(x: f32) -> bool {
    Vm::truth(x.to_bits())
}

/// The QuakeC's `x = -x` on a float, compiled as `0 - x` (so `0` stays
/// `+0`).
fn negate(x: f32) -> f32 {
    0.0 - x
}

/// The fields, globals and calls the four portal states share.
const MAKE_FIELDS: &[&str] = &["skin", "modelindex_lod0", "solid", "touch", "think", "effects", "nextthink", "takedamage", "SendFlags", "camera_transform"];
const MAKE_GLOBALS: &[&str] = &["portal_model_index", "portal_model_out_index", "portal_type", "g_portal_bidirectional", "DAMAGE_NO", "DAMAGE_YES", "time"];
const MAKE_CALLS: &[&str] = &["stdproc_nothing", "portal_touch", "portal_think", "portal_camera_transform"];

/// A portal state: its skin, model (`portal_model_out_index` when
/// `out_model`), solidity, touch and think (call keys), effects, next
/// think (`now`: this frame, else never), damage taken (`DAMAGE_YES` when
/// `damage`) and camera (call key, `None` for none). With the camera
/// portals (`portal_type`), sent again in full.
struct State {
    skin: f32,
    out_model: bool,
    solid: f32,
    touch: usize,
    think: usize,
    effects: f32,
    now: bool,
    damage: bool,
    camera: Option<usize>,
}

const F_NOTHING: usize = 0;
const F_TOUCH: usize = 1;
const F_THINK: usize = 2;
const F_CAMERA: usize = 3;

fn make(env: &mut RuleEnv, portal: u32, s: State) -> anyhow::Result<()> {
    const SKIN: usize = 0;
    const LOD0: usize = 1;
    const SOLID: usize = 2;
    const TOUCH: usize = 3;
    const THINK: usize = 4;
    const EFFECTS: usize = 5;
    const NEXTTHINK: usize = 6;
    const TAKEDAMAGE: usize = 7;
    const SEND_FLAGS: usize = 8;
    const CAMERA: usize = 9;
    const G_INDEX: usize = 0;
    const G_OUT_INDEX: usize = 1;
    const G_TYPE: usize = 2;
    const G_DAMAGE_NO: usize = 4;
    const G_DAMAGE_YES: usize = 5;
    const G_TIME: usize = 6;
    env.set_field_float(portal, SKIN, s.skin)?;
    env.set_field(portal, LOD0, env.global(if s.out_model { G_OUT_INDEX } else { G_INDEX }))?;
    env.set_field_float(portal, SOLID, s.solid)?;
    env.set_field(portal, TOUCH, env.function(s.touch))?;
    env.set_field(portal, THINK, env.function(s.think))?;
    env.set_field_float(portal, EFFECTS, s.effects)?;
    env.set_field_float(portal, NEXTTHINK, if s.now { env.global_float(G_TIME) } else { 0.0 })?;
    env.set_field(portal, TAKEDAMAGE, env.global(if s.damage { G_DAMAGE_YES } else { G_DAMAGE_NO }))?;
    if truth_f(env.global_float(G_TYPE)) {
        env.set_field_float(portal, SEND_FLAGS, bitor(env.field_float(portal, SEND_FLAGS)?, 255))?;
        env.set_field(portal, CAMERA, s.camera.map_or(0, |k| env.function(k)))?;
    }
    Ok(())
}

/// A broken portal: grey, not solid, inert (call key `F_NOTHING`).
fn broken() -> State {
    State { skin: 2.0, out_model: false, solid: SOLID_NOT, touch: F_NOTHING, think: F_NOTHING, effects: 0.0, now: false, damage: false, camera: None }
}

/// `void(entity portal) portal_make_broken_portal`: grey, not solid,
/// inert, no damage, no camera.
pub(super) const PORTAL_MAKE_BROKEN_PORTAL: Rule = Rule {
    function: "portal_make_broken_portal",
    cvar: "sv_rust_portals",
    code: 0x28afb545989f6268,
    parms: &[1],
    returns: 0,
    fields: MAKE_FIELDS,
    globals: MAKE_GLOBALS,
    calls: MAKE_CALLS,
    strings: &[],
    run: RuleRun::Acts(|env, args| {
        make(env, args[0][0], broken())?;
        done(env)
    }),
};

/// `void(entity portal) portal_make_waiting_portal`: a portal waiting for
/// its other: grey, additive, takes damage.
pub(super) const PORTAL_MAKE_WAITING_PORTAL: Rule = Rule {
    function: "portal_make_waiting_portal",
    cvar: "sv_rust_portals",
    code: 0x1aeb06b70a899a3a,
    parms: &[1],
    returns: 0,
    fields: MAKE_FIELDS,
    globals: MAKE_GLOBALS,
    calls: MAKE_CALLS,
    strings: &[],
    run: RuleRun::Acts(|env, args| {
        make(env, args[0][0], State { effects: EF_ADDITIVE, damage: true, ..broken() })?;
        done(env)
    }),
};

/// `void(entity portal) portal_make_in_portal`: the in-portal: red,
/// touched, thinking this frame (made solid when connected), no damage,
/// its camera.
pub(super) const PORTAL_MAKE_IN_PORTAL: Rule = Rule {
    function: "portal_make_in_portal",
    cvar: "sv_rust_portals",
    code: 0x5c1c69171769471a,
    parms: &[1],
    returns: 0,
    fields: MAKE_FIELDS,
    globals: MAKE_GLOBALS,
    calls: MAKE_CALLS,
    strings: &[],
    run: RuleRun::Acts(|env, args| {
        let s = State { skin: 0.0, out_model: false, solid: SOLID_NOT, touch: F_TOUCH, think: F_THINK, effects: EF_RED, now: true, damage: false, camera: Some(F_CAMERA) };
        make(env, args[0][0], s)?;
        done(env)
    }),
};

/// `void(entity portal) portal_make_out_portal`: the out-portal: blue,
/// takes damage, its camera; both ways (`g_portal_bidirectional`) its
/// own model, solid and touched, else the in-portal's model, skin 1, not
/// solid.
pub(super) const PORTAL_MAKE_OUT_PORTAL: Rule = Rule {
    function: "portal_make_out_portal",
    cvar: "sv_rust_portals",
    code: 0x93ebeac8a87567b,
    parms: &[1],
    returns: 0,
    fields: MAKE_FIELDS,
    globals: MAKE_GLOBALS,
    calls: MAKE_CALLS,
    strings: &[],
    run: RuleRun::Acts(|env, args| {
        const G_BIDIRECTIONAL: usize = 3;
        let both = truth_f(env.global_float(G_BIDIRECTIONAL));
        let s = State {
            skin: if both { 0.0 } else { 1.0 },
            out_model: both,
            solid: if both { SOLID_TRIGGER } else { SOLID_NOT },
            touch: if both { F_TOUCH } else { F_NOTHING },
            think: F_NOTHING,
            effects: EF_STARDUST_BLUE,
            now: false,
            damage: true,
            camera: Some(F_CAMERA),
        };
        make(env, args[0][0], s)?;
        done(env)
    }),
};

/// `void(entity teleporter, entity destination) portal_disconnect`: two
/// portals forget each other and break.
pub(super) const PORTAL_DISCONNECT: Rule = Rule {
    function: "portal_disconnect",
    cvar: "sv_rust_portals",
    code: 0xc64807e77d312752,
    parms: &[1, 1],
    returns: 0,
    fields: &["enemy"],
    globals: &[],
    calls: &["portal_make_broken_portal"],
    strings: &[],
    run: RuleRun::Acts(|env, args| {
        let (a, b) = (args[0][0], args[1][0]);
        env.set_field(a, 0, 0)?;
        env.set_field(b, 0, 0)?;
        env.call(0, &[ent(a)])?;
        env.call(0, &[ent(b)])?;
        done(env)
    }),
};

/// `void(entity teleporter, entity destination) portal_connect`: the
/// in-portal (`teleporter`) and out-portal joined: each the other's
/// `enemy`, their transforms (the out-portal turned round, and its
/// inverse), a new shared `portal_id` (counted to a million, then from
/// 1 again), both living `g_balance_portal_lifetime` seconds; the
/// in-portal solid.
pub(super) const PORTAL_CONNECT: Rule = Rule {
    function: "portal_connect",
    cvar: "sv_rust_portals",
    code: 0xf5f0b8ae499fcec4,
    parms: &[1, 1],
    returns: 0,
    fields: &["angles", "portal_transform", "enemy", "portal_id", "nextthink", "portal_wants_to_vanish", "teleport_time", "solid"],
    globals: &["portal_counter", "time"],
    calls: &["anglestransform_invert", "anglestransform_multiply", "portal_make_in_portal", "portal_make_out_portal", "cvar"],
    strings: &["g_balance_portal_lifetime"],
    run: RuleRun::Acts(|env, args| {
        const ANGLES: usize = 0;
        const TRANSFORM: usize = 1;
        const ENEMY: usize = 2;
        const PORTAL_ID: usize = 3;
        const NEXTTHINK: usize = 4;
        const VANISH: usize = 5;
        const TELEPORT_TIME: usize = 6;
        const SOLID: usize = 7;
        const G_COUNTER: usize = 0;
        const G_TIME: usize = 1;
        let (tele, dest) = (args[0][0], args[1][0]);
        let a = add(env.field_vec(dest, ANGLES)?, [0.0, 180.0, 0.0]);
        let flip = |env: &mut RuleEnv| -> anyhow::Result<()> {
            let mut ang = env.field_vec(tele, ANGLES)?;
            ang[0] = negate(ang[0]);
            env.set_field_vec(tele, ANGLES, ang)
        };
        flip(env)?;
        let inv = env.call(0, &[vec3(env.field_vec(tele, ANGLES)?)])?;
        let t = env.call(1, &[vec3(a), inv])?;
        env.set_field_vec(tele, TRANSFORM, t.map(f32::from_bits))?;
        flip(env)?;
        env.set_field(tele, ENEMY, dest)?;
        env.set_field(dest, ENEMY, tele)?;
        let inv = env.call(0, &[vec3(env.field_vec(tele, TRANSFORM)?)])?;
        env.set_field_vec(dest, TRANSFORM, inv.map(f32::from_bits))?;
        env.call(2, &[ent(tele)])?;
        env.call(3, &[ent(dest)])?;
        if env.global_float(G_COUNTER) > 1_000_000.0 {
            env.set_global_float(G_COUNTER, 0.0);
        }
        let id = env.global_float(G_COUNTER) + 1.0;
        env.set_field_float(dest, PORTAL_ID, id)?;
        env.set_field_float(tele, PORTAL_ID, id)?;
        env.set_global_float(G_COUNTER, id);
        let lifetime = f32::from_bits(env.call(4, &[env.string(0)])?[0]);
        env.set_field_float(tele, NEXTTHINK, env.global_float(G_TIME) + lifetime)?;
        env.set_field_float(dest, NEXTTHINK, env.field_float(tele, NEXTTHINK)?)?;
        env.set_field_float(tele, VANISH, 0.0)?;
        env.set_field_float(dest, VANISH, 0.0)?;
        env.set_field_float(tele, TELEPORT_TIME, env.global_float(G_TIME))?;
        env.set_field_float(tele, SOLID, SOLID_TRIGGER)?;
        done(env)
    }),
};

/// `void(entity portal, float killed) portal_remove`: a portal and its
/// other gone (disconnected, the other removed the same way), forgotten
/// by its player; destroyed (`killed`: an explosion, then removed) or
/// broken and fading out in half a second.
pub(super) const PORTAL_REMOVE: Rule = Rule {
    function: "portal_remove",
    cvar: "sv_rust_portals",
    code: 0x97211c78ed5ecfa3,
    parms: &[1, 1],
    returns: 0,
    fields: &["enemy", "aiment", "portal_in", "portal_out", "angles", "origin"],
    globals: &["v_forward", "time"],
    calls: &["portal_disconnect", "portal_remove", "makevectors", "vm_sound", "particleeffectnum", "pointparticles", "remove", "portal_make_broken_portal", "entity_fade_setup"],
    strings: &["porto/explode.wav", "rocket_explode", "porto/expire.wav"],
    run: RuleRun::Acts(portal_remove),
};

fn portal_remove(env: &mut RuleEnv, args: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    const ENEMY: usize = 0;
    const AIMENT: usize = 1;
    const PORTAL_IN: usize = 2;
    const PORTAL_OUT: usize = 3;
    const ANGLES: usize = 4;
    const ORIGIN: usize = 5;
    const G_FORWARD: usize = 0;
    const G_TIME: usize = 1;
    const F_DISCONNECT: usize = 0;
    const F_REMOVE_PORTAL: usize = 1;
    const F_MAKEVECTORS: usize = 2;
    const F_SOUND: usize = 3;
    const F_EFFECTNUM: usize = 4;
    const F_PARTICLES: usize = 5;
    const F_REMOVE: usize = 6;
    const F_BROKEN: usize = 7;
    const F_FADE: usize = 8;
    const S_EXPLODE: usize = 0;
    const S_EFFECT: usize = 1;
    const S_EXPIRE: usize = 2;
    /// `CHAN_PROJECTILE`, `VOL_BASE`, `ATTN_NORM`.
    const CHAN_PROJECTILE: f32 = 4.0;
    const VOL_BASE: f32 = 0.7;
    const ATTN_NORM: f32 = 0.5;
    let (portal, killed) = (args[0][0], args[1]);
    let e = env.field(portal, ENEMY)?;
    if Vm::truth(e) {
        env.call(F_DISCONNECT, &[ent(portal), ent(e)])?;
        env.call(F_REMOVE_PORTAL, &[ent(e), killed])?;
    }
    for k in [PORTAL_IN, PORTAL_OUT] {
        let aiment = env.field(portal, AIMENT)?;
        if portal == env.field(aiment, k)? {
            env.set_field(env.field(portal, AIMENT)?, k, 0)?;
        }
    }
    if Vm::truth(killed[0]) {
        env.call(F_MAKEVECTORS, &[vec3(env.field_vec(portal, ANGLES)?)])?;
        env.call(F_SOUND, &[ent(portal), arg(CHAN_PROJECTILE), env.string(S_EXPLODE), arg(VOL_BASE), arg(ATTN_NORM)])?;
        let n = env.call(F_EFFECTNUM, &[env.string(S_EFFECT)])?;
        let fwd = env.global_vec(G_FORWARD);
        let at = add(env.field_vec(portal, ORIGIN)?, scale(fwd, 16.0));
        env.call(F_PARTICLES, &[n, vec3(at), vec3(scale(fwd, 1024.0)), arg(4.0)])?;
        env.call(F_REMOVE, &[ent(portal)])?;
    } else {
        env.call(F_BROKEN, &[ent(portal)])?;
        env.call(F_SOUND, &[ent(portal), arg(CHAN_PROJECTILE), env.string(S_EXPIRE), arg(VOL_BASE), arg(ATTN_NORM)])?;
        env.call(F_FADE, &[ent(portal), [env.global(G_TIME), 0, 0], arg(0.5)])?;
    }
    done(env)
}

/// `PLAYER_IS_INDEPENDENT(e)`.
fn independent(env: &RuleEnv, e: u32, clipgroup: usize) -> anyhow::Result<bool> {
    Ok(env.field_float(e, clipgroup)? == INDEPENDENT_CLIPGROUP)
}

/// `void(entity inflictor, entity attacker, float _damage, float
/// deathtype, vector hitloc, vector force) portal_damage`: a portal
/// (`self`) loses health to anything but the porto, unless the attacker
/// or the portal's player lives in its own world; below 0 it is
/// destroyed.
pub(super) const PORTAL_DAMAGE: Rule = Rule {
    function: "portal_damage",
    cvar: "sv_rust_portals",
    code: 0x14e3889e282badef,
    parms: &[1, 1, 1, 1, 3, 3],
    returns: 0,
    fields: &["aiment", "clipgroup", "health"],
    globals: &["self"],
    calls: &["portal_remove"],
    strings: &[],
    run: RuleRun::Acts(|env, args| {
        const AIMENT: usize = 0;
        const CLIPGROUP: usize = 1;
        const HEALTH: usize = 2;
        let (attacker, damage, deathtype) = (args[1][0], f32::from_bits(args[2][0]), f32::from_bits(args[3][0]));
        /// `WEAPON_PORTO`: the porto's own shots.
        const WEAPON_PORTO: f32 = 10.0;
        if deathtype == WEAPON_PORTO {
            return done(env);
        }
        let me = env.global(0);
        let aiment = env.field(me, AIMENT)?;
        if attacker != aiment && (independent(env, attacker, CLIPGROUP)? || independent(env, aiment, CLIPGROUP)?) {
            return done(env);
        }
        env.set_field_float(me, HEALTH, env.field_float(me, HEALTH)? - damage)?;
        if env.field_float(me, HEALTH)? < 0.0 {
            env.call(0, &[ent(me), arg(1.0)])?;
        }
        done(env)
    }),
};

/// `void(void) portal_think`: a portal's (`self`) time is up: removed,
/// not destroyed.
pub(super) const PORTAL_THINK: Rule = Rule {
    function: "portal_think",
    cvar: "sv_rust_portals",
    code: 0x7b828df65231a78,
    parms: &[],
    returns: 0,
    fields: &[],
    globals: &["self"],
    calls: &["portal_remove"],
    strings: &[],
    run: RuleRun::Acts(|env, _| {
        env.call(0, &[ent(env.global(0)), arg(0.0)])?;
        done(env)
    }),
};

/// `float(void) portal_customize`: a portal (`self`) to a client
/// (`other`, or the one a spectator watches): shown to its player, and
/// to others unless one of them lives in its own world (model 0).
/// Returns `TRUE`.
pub(super) const PORTAL_CUSTOMIZE: Rule = Rule {
    function: "portal_customize",
    cvar: "sv_rust_portals",
    code: 0xe7290ab918edc293,
    parms: &[],
    returns: 1,
    fields: &["clientcamera", "aiment", "modelindex", "modelindex_lod0", "clipgroup"],
    globals: &["other", "self"],
    calls: &[],
    strings: &[],
    run: RuleRun::Acts(|env, _| {
        const CLIENTCAMERA: usize = 0;
        const AIMENT: usize = 1;
        const MODELINDEX: usize = 2;
        const LOD0: usize = 3;
        const CLIPGROUP: usize = 4;
        let mut e = env.global(0);
        let camera = env.field(e, CLIENTCAMERA)?;
        if camera != e {
            e = camera;
        }
        let me = env.global(1);
        let aiment = env.field(me, AIMENT)?;
        let hidden = e != aiment && (independent(env, e, CLIPGROUP)? || independent(env, aiment, CLIPGROUP)?);
        env.set_field(me, MODELINDEX, if hidden { 0 } else { env.field(me, LOD0)? })?;
        Ok(float(1.0))
    }),
};

/// `float(entity own, entity portal) portal_set_in_portal`: a player's new
/// in-portal: the old one (disconnected from the out-portal) removed,
/// then connected to the out-portal if any. Returns 2.
pub(super) const PORTAL_SET_IN_PORTAL: Rule = Rule {
    function: "portal_set_in_portal",
    cvar: "sv_rust_portals",
    code: 0xff4f7050267079f0,
    parms: &[1, 1],
    returns: 1,
    fields: &["portal_in", "portal_out"],
    globals: &[],
    calls: &["portal_disconnect", "portal_remove", "portal_connect"],
    strings: &[],
    run: RuleRun::Acts(|env, args| set_portal(env, args, 0, 2.0)),
};

/// `float(entity own, entity portal) portal_set_out_portal`: the same for
/// its out-portal. Returns 1.
pub(super) const PORTAL_SET_OUT_PORTAL: Rule = Rule {
    function: "portal_set_out_portal",
    cvar: "sv_rust_portals",
    code: 0xe344363017a274f0,
    parms: &[1, 1],
    returns: 1,
    fields: &["portal_in", "portal_out"],
    globals: &[],
    calls: &["portal_disconnect", "portal_remove", "portal_connect"],
    strings: &[],
    run: RuleRun::Acts(|env, args| set_portal(env, args, 1, 1.0)),
};

/// A player's in-portal (`which` 0, field key 0) or out-portal (1) set;
/// the other one's field key is `1 - which`.
fn set_portal(env: &mut RuleEnv, args: &[[u32; 3]], which: usize, result: f32) -> anyhow::Result<Option<[u32; 3]>> {
    const PORTAL_IN: usize = 0;
    const PORTAL_OUT: usize = 1;
    const F_DISCONNECT: usize = 0;
    const F_REMOVE: usize = 1;
    const F_CONNECT: usize = 2;
    let (own, portal) = (args[0][0], args[1][0]);
    let other = 1 - which;
    if env.field_true(own, which)? {
        if env.field_true(own, other)? {
            env.call(F_DISCONNECT, &[ent(env.field(own, PORTAL_IN)?), ent(env.field(own, PORTAL_OUT)?)])?;
        }
        env.call(F_REMOVE, &[ent(env.field(own, which)?), arg(0.0)])?;
    }
    env.set_field(own, which, portal)?;
    if env.field_true(own, other)? {
        env.call(F_CONNECT, &[ent(env.field(own, PORTAL_IN)?), ent(env.field(own, PORTAL_OUT)?)])?;
    }
    Ok(float(result))
}

/// `void(void) portal_remove_later_think`: a portal (`self`) removed,
/// destroyed as its `cnt` says.
pub(super) const PORTAL_REMOVE_LATER_THINK: Rule = Rule {
    function: "portal_remove_later_think",
    cvar: "sv_rust_portals",
    code: 0x2982ef6f77b85bfc,
    parms: &[],
    returns: 0,
    fields: &["cnt"],
    globals: &["self"],
    calls: &["portal_remove"],
    strings: &[],
    run: RuleRun::Acts(|env, _| {
        let me = env.global(0);
        env.call(0, &[ent(me), [env.field(me, 0)?, 0, 0]])?;
        done(env)
    }),
};

/// `void(entity portal, float kill) portal_remove_later`: a portal broken
/// now, removed (destroyed if `kill`) at its next think, this frame.
pub(super) const PORTAL_REMOVE_LATER: Rule = Rule {
    function: "portal_remove_later",
    cvar: "sv_rust_portals",
    code: 0x67e70359b5e7ba0b,
    parms: &[1, 1],
    returns: 0,
    fields: &["cnt", "think", "nextthink"],
    globals: &["time"],
    calls: &["portal_make_broken_portal", "portal_remove_later_think"],
    strings: &[],
    run: RuleRun::Acts(|env, args| {
        let portal = args[0][0];
        env.call(0, &[ent(portal)])?;
        env.set_field(portal, 0, args[1][0])?;
        env.set_field(portal, 1, env.function(1))?;
        env.set_field_float(portal, 2, env.global_float(0))?;
        done(env)
    }),
};

/// `float(entity p, vector v) portal_player_edge_distance`: how far `p`'s
/// box reaches along `v` (its corner furthest that way, dotted with `v`).
pub(super) const PORTAL_PLAYER_EDGE_DISTANCE: Rule = Rule {
    function: "portal_player_edge_distance",
    cvar: "sv_rust_portals",
    code: 0x341982c2c159e74a,
    parms: &[1, 3],
    returns: 1,
    fields: &["mins", "maxs"],
    globals: &[],
    calls: &[],
    strings: &[],
    run: RuleRun::Acts(|env, args| {
        let p = args[0][0];
        let v = args[1].map(f32::from_bits);
        let (mins, maxs) = (env.field_vec(p, 0)?, env.field_vec(p, 1)?);
        let best = [0, 1, 2].map(|k| if v[k] < 0.0 { mins[k] } else { maxs[k] });
        Ok(float(dot(best, v)))
    }),
};

/// `float(vector eorg, vector emins, vector emaxs, vector evel, vector
/// porg, vector pnorm, float psize) portal_will_hit_plane`: 1 unless the
/// box at `eorg` is wholly behind the portal's plane (by more than 1
/// unit). The velocity and size are not used.
pub(super) const PORTAL_WILL_HIT_PLANE: Rule = Rule {
    function: "portal_will_hit_plane",
    cvar: "sv_rust_portals",
    code: 0x1f345a51c5a2682,
    parms: &[3, 3, 3, 3, 3, 3, 1],
    returns: 1,
    fields: &[],
    globals: &[],
    calls: &["min"],
    strings: &[],
    run: RuleRun::Acts(|_env, args| {
        let v = |k: usize| args[k].map(f32::from_bits);
        let (eorg, emins, emaxs, porg, n) = (v(0), v(1), v(2), v(4), v(5));
        let mut dist = dot(rexuiz_game::quakec::sub(eorg, porg), n);
        for k in 0..3 {
            dist += min(&[emins[k] * n[k], emaxs[k] * n[k]]);
        }
        Ok(float(if dist < -1.0 { 0.0 } else { 1.0 }))
    }),
};

/// `vector(vector org, vector ang) portal_camera_transform`: a portal's
/// (`self`) fixed camera at its other's origin, `v_forward` and the
/// others set from its transform. Returns the origin (also in
/// `trace_endpos`).
pub(super) const PORTAL_CAMERA_TRANSFORM: Rule = Rule {
    function: "portal_camera_transform",
    cvar: "sv_rust_portals",
    code: 0x625def3a85e680e6,
    parms: &[3, 3],
    returns: 3,
    fields: &["enemy", "origin", "portal_transform"],
    globals: &["self", "trace_endpos"],
    calls: &["makevectors"],
    strings: &[],
    run: RuleRun::Acts(|env, _| {
        let me = env.global(0);
        let at = env.field_vec(env.field(me, 0)?, 1)?;
        env.set_global_vec(1, at);
        env.call(0, &[vec3(env.field_vec(me, 2)?)])?;
        let at = env.global_vec(1);
        Ok(Some(vec3(at)))
    }),
};

/// `float(entity portal) portal_find_save_origin`: where a player can
/// stand in front of a portal (16 units out, its box a player's grown by
/// 8, moved out of solid): kept in `portal_safe_origin`, the portal put
/// back. Returns 1, or 0 when there is none (the portal left moved, its
/// box grown).
pub(super) const PORTAL_FIND_SAVE_ORIGIN: Rule = Rule {
    function: "portal_find_save_origin",
    cvar: "sv_rust_portals",
    code: 0x97653beb06e656f6,
    parms: &[1],
    returns: 1,
    fields: &["origin", "mins", "maxs", "angles", "portal_safe_origin"],
    globals: &["PL_MIN", "PL_MAX", "v_forward"],
    calls: &["makevectors", "entity_move_out_of_solid_with_type", "setorigin"],
    strings: &[],
    run: RuleRun::Acts(|env, args| {
        const ORIGIN: usize = 0;
        const MINS: usize = 1;
        const MAXS: usize = 2;
        const ANGLES: usize = 3;
        const SAFE: usize = 4;
        /// `SAFERNUDGE`; `TRACE_MOVE_WORLDONLY`.
        const NUDGE: [f32; 3] = [8.0; 3];
        const MOVE_WORLDONLY: f32 = 3.0;
        let portal = args[0][0];
        let o = env.field_vec(portal, ORIGIN)?;
        env.set_field_vec(portal, MINS, rexuiz_game::quakec::sub(env.global_vec(0), NUDGE))?;
        env.set_field_vec(portal, MAXS, add(env.global_vec(1), NUDGE))?;
        let flip = |env: &mut RuleEnv| -> anyhow::Result<()> {
            let mut ang = env.field_vec(portal, ANGLES)?;
            ang[0] = negate(ang[0]);
            env.set_field_vec(portal, ANGLES, ang)
        };
        flip(env)?;
        env.call(0, &[vec3(env.field_vec(portal, ANGLES)?)])?;
        flip(env)?;
        let moved = add(env.field_vec(portal, ORIGIN)?, scale(env.global_vec(2), 16.0));
        env.set_field_vec(portal, ORIGIN, moved)?;
        if !Vm::truth(env.call(1, &[ent(portal), arg(MOVE_WORLDONLY)])?[0]) {
            return Ok(float(0.0));
        }
        env.set_field_vec(portal, SAFE, env.field_vec(portal, ORIGIN)?)?;
        env.call(2, &[ent(portal), vec3(o)])?;
        Ok(float(1.0))
    }),
};

/// `entity(entity own, vector org, vector ang) portal_spawn`: a waiting
/// portal of `own` at `org` facing `ang`, if a 96-unit cube in front of
/// it is clear (`portal_check_wire_frame_box`) and a player fits in front
/// of it: living `g_balance_portal_lifetime` seconds with
/// `g_balance_portal_health`, active after 0.1 s, networked with the
/// camera portals (`portal_type`). Returns it, or the world.
pub(super) const PORTAL_SPAWN: Rule = Rule {
    function: "portal_spawn",
    cvar: "sv_rust_portals",
    code: 0xd5364641aa14bbcb,
    parms: &[1, 3, 3],
    returns: 1,
    fields: &["classname", "aiment", "angles", "think", "nextthink", "portal_activatetime", "takedamage", "event_damage", "health", "modelindex_lod0", "modelindex", "customizeentityforclient"],
    globals: &["v_forward", "v_right", "v_up", "time", "DAMAGE_AIM", "portal_model", "portal_type"],
    calls: &[
        "makevectors",
        "portal_check_wire_frame_box",
        "spawn",
        "setorigin",
        "portal_think",
        "portal_damage",
        "cvar",
        "setmodel",
        "portal_customize",
        "portal_find_save_origin",
        "remove",
        "setsize",
        "portal_make_waiting_portal",
        "portal_send",
        "net_link_entity",
    ],
    strings: &["portal", "g_balance_portal_lifetime", "g_balance_portal_health"],
    run: RuleRun::Acts(portal_spawn),
};

fn portal_spawn(env: &mut RuleEnv, args: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    const CLASSNAME: usize = 0;
    const AIMENT: usize = 1;
    const ANGLES: usize = 2;
    const THINK: usize = 3;
    const NEXTTHINK: usize = 4;
    const ACTIVATETIME: usize = 5;
    const TAKEDAMAGE: usize = 6;
    const EVENT_DAMAGE: usize = 7;
    const HEALTH: usize = 8;
    const LOD0: usize = 9;
    const MODELINDEX: usize = 10;
    const CUSTOMIZE: usize = 11;
    const G_FORWARD: usize = 0;
    const G_RIGHT: usize = 1;
    const G_UP: usize = 2;
    const G_TIME: usize = 3;
    const G_DAMAGE_AIM: usize = 4;
    const G_MODEL: usize = 5;
    const G_TYPE: usize = 6;
    const F_MAKEVECTORS: usize = 0;
    const F_CHECK: usize = 1;
    const F_SPAWN: usize = 2;
    const F_SETORIGIN: usize = 3;
    const F_THINK: usize = 4;
    const F_DAMAGE: usize = 5;
    const F_CVAR: usize = 6;
    const F_SETMODEL: usize = 7;
    const F_CUSTOMIZE: usize = 8;
    const F_SAFE: usize = 9;
    const F_REMOVE: usize = 10;
    const F_SETSIZE: usize = 11;
    const F_WAITING: usize = 12;
    const F_SEND: usize = 13;
    const F_LINK: usize = 14;
    const S_PORTAL: usize = 0;
    const S_LIFETIME: usize = 1;
    const S_HEALTH: usize = 2;
    let (own, org) = (args[0][0], args[1].map(f32::from_bits));
    let mut ang = args[2].map(f32::from_bits);
    ang[0] = negate(ang[0]);
    env.call(F_MAKEVECTORS, &[vec3(ang)])?;
    ang[0] = negate(ang[0]);
    let (f, r, u) = (env.global_vec(G_FORWARD), env.global_vec(G_RIGHT), env.global_vec(G_UP));
    let sub = rexuiz_game::quakec::sub;
    let v0 = add(sub(sub(org, scale(r, 48.0)), scale(u, 48.0)), scale(f, 16.0));
    let fits = env.call(F_CHECK, &[ent(own), vec3(v0), vec3(scale(r, 96.0)), vec3(scale(u, 96.0)), vec3(scale(f, 96.0))])?;
    if !Vm::truth(fits[0]) {
        return Ok(Some(ent(0)));
    }
    let portal = env.call(F_SPAWN, &[])?[0];
    env.set_field(portal, CLASSNAME, env.string(S_PORTAL)[0])?;
    env.set_field(portal, AIMENT, own)?;
    env.call(F_SETORIGIN, &[ent(portal), vec3(org)])?;
    env.set_field_vec(portal, ANGLES, ang)?;
    env.set_field(portal, THINK, env.function(F_THINK))?;
    env.set_field_float(portal, NEXTTHINK, 0.0)?;
    env.set_field_float(portal, ACTIVATETIME, env.global_float(G_TIME) + 0.1)?;
    env.set_field(portal, TAKEDAMAGE, env.global(G_DAMAGE_AIM))?;
    env.set_field(portal, EVENT_DAMAGE, env.function(F_DAMAGE))?;
    let lifetime = f32::from_bits(env.call(F_CVAR, &[env.string(S_LIFETIME)])?[0]);
    env.set_field_float(portal, NEXTTHINK, env.global_float(G_TIME) + lifetime)?;
    let health = env.call(F_CVAR, &[env.string(S_HEALTH)])?;
    env.set_field(portal, HEALTH, health[0])?;
    env.call(F_SETMODEL, &[ent(portal), [env.global(G_MODEL), 0, 0]])?;
    env.set_field(portal, LOD0, env.field(portal, MODELINDEX)?)?;
    env.set_field(portal, CUSTOMIZE, env.function(F_CUSTOMIZE))?;
    if !Vm::truth(env.call(F_SAFE, &[ent(portal)])?[0]) {
        env.call(F_REMOVE, &[ent(portal)])?;
        return Ok(Some(ent(0)));
    }
    env.call(F_SETSIZE, &[ent(portal), vec3([-48.0; 3]), vec3([48.0; 3])])?;
    env.call(F_WAITING, &[ent(portal)])?;
    if truth_f(env.global_float(G_TYPE)) {
        env.call(F_LINK, &[ent(portal), arg(0.0), arg(0.0), [env.function(F_SEND), 0, 0]])?;
    }
    Ok(Some(ent(portal)))
}

/// A portal of `own` where the last trace hit (`trace_endpos`), facing
/// out of the surface (`trace_plane_normal`) with `dir` up; `F_SET` (call
/// key 1) makes it the player's in- or out-portal.
fn spawn_at_trace(env: &mut RuleEnv, args: &[[u32; 3]]) -> anyhow::Result<Option<u32>> {
    const G_ENDPOS: usize = 0;
    const G_NORMAL: usize = 1;
    const F_VECTOANGLES: usize = 0;
    const F_SPAWN: usize = 2;
    let org = env.global_vec(G_ENDPOS);
    let ang = env.call(F_VECTOANGLES, &[vec3(env.global_vec(G_NORMAL)), args[1]])?;
    let portal = env.call(F_SPAWN, &[args[0], vec3(org), ang])?[0];
    Ok(Vm::truth(portal).then_some(portal))
}

/// `float(entity own, vector dir) portal_spawn_in_portal_at_trace`: an
/// in-portal where the porto's shot hit. Returns 1, or 0 when none fits.
pub(super) const PORTAL_SPAWN_IN_PORTAL_AT_TRACE: Rule = Rule {
    function: "portal_spawn_in_portal_at_trace",
    cvar: "sv_rust_portals",
    code: 0xa7ed85305589fd11,
    parms: &[1, 3],
    returns: 1,
    fields: &[],
    globals: &["trace_endpos", "trace_plane_normal"],
    calls: &["vectoangles", "portal_set_in_portal", "portal_spawn"],
    strings: &[],
    run: RuleRun::Acts(|env, args| {
        let Some(portal) = spawn_at_trace(env, args)? else { return Ok(float(0.0)) };
        env.call(1, &[args[0], ent(portal)])?;
        Ok(float(1.0))
    }),
};

/// `float(entity own, vector dir) portal_spawn_out_portal_at_trace`: an
/// out-portal there; when none fits, the player's portals cleared.
/// Returns 1, or 0.
pub(super) const PORTAL_SPAWN_OUT_PORTAL_AT_TRACE: Rule = Rule {
    function: "portal_spawn_out_portal_at_trace",
    cvar: "sv_rust_portals",
    code: 0x896c164a2b39a52d,
    parms: &[1, 3],
    returns: 1,
    fields: &[],
    globals: &["trace_endpos", "trace_plane_normal"],
    calls: &["vectoangles", "portal_set_out_portal", "portal_spawn", "portal_clear_all_portals_only"],
    strings: &[],
    run: RuleRun::Acts(|env, args| {
        let Some(portal) = spawn_at_trace(env, args)? else {
            env.call(3, &[args[0]])?;
            return Ok(float(0.0));
        };
        env.call(1, &[args[0], ent(portal)])?;
        Ok(float(1.0))
    }),
};

/// `float(entity to, float sendflags) portal_send`: a camera portal
/// (`self`): model, skin, effects (without `VM_EF_NODEPTHTEST`), origin,
/// angles; a connected in-portal adds its other's view point (4 units
/// out) and its transform (`NET_CSQC_PORTAL`). Returns `TRUE`.
pub(super) const PORTAL_SEND: Rule = Rule {
    function: "portal_send",
    cvar: "sv_rust_portals",
    code: 0xd430fe39741862bf,
    parms: &[1, 1],
    returns: 1,
    fields: &["modelindex", "skin", "effects", "origin", "angles", "enemy", "portal_transform"],
    globals: &["self", "v_forward"],
    calls: &["vm_WriteByte", "vm_WriteShort", "vm_WriteCoord", "makevectors"],
    strings: &[],
    run: RuleRun::Acts(|env, _| {
        const MODELINDEX: usize = 0;
        const SKIN: usize = 1;
        const EFFECTS: usize = 2;
        const ORIGIN: usize = 3;
        const ANGLES: usize = 4;
        const ENEMY: usize = 5;
        const TRANSFORM: usize = 6;
        const F_BYTE: usize = 0;
        const F_SHORT: usize = 1;
        const F_COORD: usize = 2;
        const F_MAKEVECTORS: usize = 3;
        /// `MSG_ENTITY`, `NET_CSQC_PORTAL`, `~VM_EF_NODEPTHTEST`.
        const MSG_ENTITY: f32 = 5.0;
        const NET_CSQC_PORTAL: f32 = 42.0;
        const NOT_NODEPTHTEST: i32 = -8193;
        let me = env.global(0);
        let w = |env: &mut RuleEnv, k: usize, v: f32| -> anyhow::Result<()> {
            env.call(k, &[arg(MSG_ENTITY), arg(v)])?;
            Ok(())
        };
        w(env, F_BYTE, NET_CSQC_PORTAL)?;
        w(env, F_SHORT, env.field_float(me, MODELINDEX)?)?;
        w(env, F_SHORT, env.field_float(me, SKIN)?)?;
        w(env, F_COORD, rexuiz_game::quakec::bitand(env.field_float(me, EFFECTS)?, NOT_NODEPTHTEST))?;
        for v in env.field_vec(me, ORIGIN)?.into_iter().chain(env.field_vec(me, ANGLES)?) {
            w(env, F_COORD, v)?;
        }
        if env.field_true(me, ENEMY)? && !env.field_true(me, SKIN)? {
            w(env, F_BYTE, 1.0)?;
            env.call(F_MAKEVECTORS, &[vec3(env.field_vec(env.field(me, ENEMY)?, ANGLES)?)])?;
            let o = add(env.field_vec(env.field(me, ENEMY)?, ORIGIN)?, scale(env.global_vec(1), 4.0));
            for v in o.into_iter().chain(env.field_vec(me, TRANSFORM)?) {
                w(env, F_COORD, v)?;
            }
        } else {
            w(env, F_BYTE, 0.0)?;
        }
        Ok(float(1.0))
    }),
};

/// `float(entity teleporter, entity player) portal_teleport_player`:
/// moves `player` through `teleporter` to its other portal (`enemy`):
/// its place and velocity turned by `portal_transform`, put out of the
/// other's plane and within its 96-unit square, then traced from the
/// other's safe origin (`portal_safe_origin`) with the player's box grown
/// by `SAFENUDGE` (1 unit). A player gets its view angles turned, anything
/// else its angles; `right_vector` is turned and negated (so portals
/// chain); a carrier drops what it carries. A telefrag within a second of
/// the portals' connection is announced ("Amazing"). The portals then
/// live `g_balance_portal_lifetime` more seconds with full health.
/// Returns 1, or 0 when a portal is missing (`backtrace`) or the traces
/// start in solid (printed).
pub(super) const PORTAL_TELEPORT_PLAYER: Rule = Rule {
    function: "portal_teleport_player",
    cvar: "sv_rust_portals",
    code: 0x45dbe2d5dcc68c7e,
    parms: &[1, 1],
    returns: 1,
    fields: &[
        "enemy",
        "origin",
        "portal_transform",
        "velocity",
        "angles",
        "portal_safe_origin",
        "mins",
        "maxs",
        "classname",
        "v_angle",
        "right_vector",
        "absmin",
        "absmax",
        "teleport_time",
        "portal_wants_to_vanish",
        "nextthink",
        "health",
    ],
    globals: &["v_forward", "v_right", "v_up", "trace_startsolid", "trace_endpos", "teleport_death_hit", "time"],
    calls: &[
        "backtrace",
        "anglestransform_apply",
        "makevectors",
        "portal_player_edge_distance",
        "vm_tracebox",
        "print",
        "normalize",
        "anglestransform_apply_to_vangles",
        "anglestransform_multiply",
        "plugin_player_is_carrier",
        "plugin_player_drop_carried",
        "teleport",
        "announce",
        "cvar",
    ],
    strings: &[
        "portal_teleport_player called without other portal being set. Stop.",
        "'safe' teleport location is not safe!\n",
        "trace_endpos in solid, this can't be!\n",
        "portal_teleport_player ended up without other portal being set BEFORE TeleportPlayer. Stop.",
        "announcer/male/amazing.wav",
        "^5Amazing",
        "portal_teleport_player ended up without other portal being set AFTER TeleportPlayer. Stop.",
        "g_balance_portal_lifetime",
        "g_balance_portal_health",
    ],
    run: RuleRun::Acts(portal_teleport_player),
};

fn portal_teleport_player(env: &mut RuleEnv, args: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    const ENEMY: usize = 0;
    const ORIGIN: usize = 1;
    const TRANSFORM: usize = 2;
    const VELOCITY: usize = 3;
    const ANGLES: usize = 4;
    const SAFE_ORIGIN: usize = 5;
    const MINS: usize = 6;
    const MAXS: usize = 7;
    const CLASSNAME: usize = 8;
    const V_ANGLE: usize = 9;
    const RIGHT_VECTOR: usize = 10;
    const ABSMIN: usize = 11;
    const ABSMAX: usize = 12;
    const TELEPORT_TIME: usize = 13;
    const VANISH: usize = 14;
    const NEXTTHINK: usize = 15;
    const HEALTH: usize = 16;
    const G_FORWARD: usize = 0;
    const G_RIGHT: usize = 1;
    const G_UP: usize = 2;
    const G_STARTSOLID: usize = 3;
    const G_ENDPOS: usize = 4;
    const G_DEATH_HIT: usize = 5;
    const G_TIME: usize = 6;
    const F_BACKTRACE: usize = 0;
    const F_APPLY: usize = 1;
    const F_MAKEVECTORS: usize = 2;
    const F_EDGE: usize = 3;
    const F_TRACEBOX: usize = 4;
    const F_PRINT: usize = 5;
    const F_NORMALIZE: usize = 6;
    const F_APPLY_VANGLES: usize = 7;
    const F_MULTIPLY: usize = 8;
    const F_IS_CARRIER: usize = 9;
    const F_DROP_CARRIED: usize = 10;
    const F_TELEPORT: usize = 11;
    const F_ANNOUNCE: usize = 12;
    const F_CVAR: usize = 13;
    const S_NO_OTHER: usize = 0;
    const S_NOT_SAFE: usize = 1;
    const S_IN_SOLID: usize = 2;
    const S_NO_OTHER_BEFORE: usize = 3;
    const S_AMAZING_WAV: usize = 4;
    const S_AMAZING: usize = 5;
    const S_NO_OTHER_AFTER: usize = 6;
    const S_LIFETIME: usize = 7;
    const S_HEALTH: usize = 8;
    /// `SAFENUDGE`, `TRACE_MOVE_NOMONSTERS`, the 10000 `teleport`'s
    /// speed limit; the square's half side.
    const NUDGE: [f32; 3] = [1.0; 3];
    const MOVE_NOMONSTERS: f32 = 1.0;
    const SPEED_LIMIT: f32 = 10000.0;
    const HALF: f32 = 48.0;
    let sub = rexuiz_game::quakec::sub;
    let bound = rexuiz_game::quakec::bound;
    let (tele, player) = (args[0][0], args[1][0]);
    let fail = |env: &mut RuleEnv, s: usize, k: usize| -> anyhow::Result<Option<[u32; 3]>> {
        env.call(k, &[env.string(s)])?;
        Ok(float(0.0))
    };
    if !env.field_true(tele, ENEMY)? {
        return fail(env, S_NO_OTHER, F_BACKTRACE);
    }
    let from = env.field_vec(tele, ORIGIN)?;
    let transform = env.field_vec(tele, TRANSFORM)?;
    let mut to = env.field_vec(env.field(tele, ENEMY)?, ORIGIN)?;
    let rel = sub(env.field_vec(player, ORIGIN)?, from);
    let moved = env.call(F_APPLY, &[vec3(env.field_vec(tele, TRANSFORM)?), vec3(rel)])?;
    to = add(to, moved.map(f32::from_bits));
    let newvel = env.call(F_APPLY, &[vec3(transform), vec3(env.field_vec(player, VELOCITY)?)])?.map(f32::from_bits);
    env.call(F_MAKEVECTORS, &[vec3(env.field_vec(env.field(tele, ENEMY)?, ANGLES)?)])?;
    let other_origin = |env: &RuleEnv| -> anyhow::Result<[f32; 3]> { env.field_vec(env.field(tele, ENEMY)?, ORIGIN) };
    let shift = dot(sub(other_origin(env)?, to), env.global_vec(G_FORWARD));
    let edge = f32::from_bits(env.call(F_EDGE, &[ent(player), vec3(env.global_vec(G_FORWARD))])?[0]);
    let planeshift = shift + edge + 1.0;
    to = add(to, scale(env.global_vec(G_FORWARD), planeshift));
    let s = dot(sub(to, other_origin(env)?), env.global_vec(G_RIGHT));
    let t = dot(sub(to, other_origin(env)?), env.global_vec(G_UP));
    let (s, t) = (bound(-HALF, s, HALF), bound(-HALF, t, HALF));
    let (fwd, right, up) = (env.global_vec(G_FORWARD), env.global_vec(G_RIGHT), env.global_vec(G_UP));
    let base = other_origin(env)?;
    let along = scale(fwd, dot(sub(to, other_origin(env)?), fwd));
    to = add(add(add(base, along), scale(right, s)), scale(up, t));
    let safe = env.field_vec(env.field(tele, ENEMY)?, SAFE_ORIGIN)?;
    let step = add(to, scale(fwd, dot(sub(safe, to), fwd)));
    // Traced from `start` to `end`: the end point, plus the direction
    // back to `start` times 0 (kept: it can turn a -0 into a 0).
    let trace = |env: &mut RuleEnv, start: [f32; 3], end: [f32; 3]| -> anyhow::Result<Option<[f32; 3]>> {
        let mins = sub(env.field_vec(player, MINS)?, NUDGE);
        let maxs = add(env.field_vec(player, MAXS)?, NUDGE);
        env.call(F_TRACEBOX, &[vec3(start), vec3(mins), vec3(maxs), vec3(end), arg(MOVE_NOMONSTERS), ent(player)])?;
        if truth_f(env.global_float(G_STARTSOLID)) {
            return Ok(None);
        }
        let endpos = env.global_vec(G_ENDPOS);
        let back = env.call(F_NORMALIZE, &[vec3(sub(start, endpos))])?.map(f32::from_bits);
        Ok(Some(add(env.global_vec(G_ENDPOS), scale(back, 0.0))))
    };
    let Some(safe) = trace(env, safe, step)? else { return fail(env, S_NOT_SAFE, F_PRINT) };
    let Some(to) = trace(env, safe, to)? else { return fail(env, S_IN_SOLID, F_PRINT) };
    let ang = if env.field_is(player, CLASSNAME, b"player")? {
        let mut a = env.call(F_APPLY_VANGLES, &[vec3(transform), vec3(env.field_vec(player, V_ANGLE)?)])?.map(f32::from_bits);
        a[2] = 0.0;
        a
    } else {
        env.call(F_MULTIPLY, &[vec3(transform), vec3(env.field_vec(player, ANGLES)?)])?.map(f32::from_bits)
    };
    let right_vector = env.call(F_APPLY, &[vec3(transform), vec3(env.field_vec(player, RIGHT_VECTOR)?)])?;
    env.set_field_vec(player, RIGHT_VECTOR, scale(right_vector.map(f32::from_bits), -1.0))?;
    if Vm::truth(env.call(F_IS_CARRIER, &[ent(player)])?[0]) {
        env.call(F_DROP_CARRIED, &[ent(player)])?;
    }
    if !env.field_true(tele, ENEMY)? {
        return fail(env, S_NO_OTHER_BEFORE, F_BACKTRACE);
    }
    env.set_global_float(G_DEATH_HIT, 0.0);
    let other = env.field(tele, ENEMY)?;
    let (absmin, absmax) = (env.field_vec(other, ABSMIN)?, env.field_vec(other, ABSMAX)?);
    env.call(F_TELEPORT, &[ent(tele), ent(player), vec3(to), vec3(ang), vec3(newvel), vec3(absmin), vec3(absmax), arg(SPEED_LIMIT)])?;
    if truth_f(env.global_float(G_DEATH_HIT)) && env.global_float(G_TIME) < env.field_float(tele, TELEPORT_TIME)? + 1.0 {
        env.call(F_ANNOUNCE, &[ent(player), env.string(S_AMAZING_WAV), env.string(S_AMAZING)])?;
    }
    if !env.field_true(tele, ENEMY)? {
        return fail(env, S_NO_OTHER_AFTER, F_BACKTRACE);
    }
    env.set_field_float(tele, VANISH, 0.0)?;
    let lifetime = f32::from_bits(env.call(F_CVAR, &[env.string(S_LIFETIME)])?[0]);
    env.set_field_float(tele, NEXTTHINK, env.global_float(G_TIME) + lifetime)?;
    let health = env.call(F_CVAR, &[env.string(S_HEALTH)])?[0];
    env.set_field(tele, HEALTH, health)?;
    let health = env.call(F_CVAR, &[env.string(S_HEALTH)])?[0];
    env.set_field(env.field(tele, ENEMY)?, HEALTH, health)?;
    Ok(float(1.0))
}

/// `void() portal_touch`: `other` touching a connected portal (`self`).
/// Never what `plugin_portal_forbidden_for` forbids; its other portal
/// touching it removes it (and goes on). Same `portal_id`: nothing. The
/// owner, before the portal is active, pushes that time 0.1 s on. Someone
/// else's portal, or a thing someone else owns (`aiment`), with either in
/// its own world (`clipgroup` 1337): nothing. Bidirectional portals
/// (`g_portal_bidirectional`) let what moves out of them through, and
/// push it out of the other one at least at `sv_jumpvelocity`. Then what
/// will hit the portal's plane within this frame (its velocity plus this
/// frame's gravity) goes through (`portal_teleport_player`).
pub(super) const PORTAL_TOUCH: Rule = Rule {
    function: "portal_touch",
    cvar: "sv_rust_portals",
    code: 0xd3f9013c674cdcea,
    parms: &[],
    returns: 0,
    fields: &["enemy", "portal_id", "portal_activatetime", "aiment", "classname", "clipgroup", "angles", "velocity", "origin", "mins", "maxs"],
    globals: &["self", "other", "time", "g_portal_bidirectional", "v_forward", "frametime", "sv_jumpvelocity"],
    calls: &["plugin_portal_forbidden_for", "error", "portal_remove", "makevectors", "cvar", "portal_will_hit_plane", "portal_teleport_player"],
    strings: &["portal_touch called for a broken portal\n", "sv_gravity"],
    run: RuleRun::Acts(portal_touch),
};

fn portal_touch(env: &mut RuleEnv, _: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    const ENEMY: usize = 0;
    const PORTAL_ID: usize = 1;
    const ACTIVATETIME: usize = 2;
    const AIMENT: usize = 3;
    const CLASSNAME: usize = 4;
    const CLIPGROUP: usize = 5;
    const ANGLES: usize = 6;
    const VELOCITY: usize = 7;
    const ORIGIN: usize = 8;
    const MINS: usize = 9;
    const MAXS: usize = 10;
    const G_SELF: usize = 0;
    const G_OTHER: usize = 1;
    const G_TIME: usize = 2;
    const G_BIDIRECTIONAL: usize = 3;
    const G_FORWARD: usize = 4;
    const G_FRAMETIME: usize = 5;
    const G_JUMPVELOCITY: usize = 6;
    const F_FORBIDDEN: usize = 0;
    const F_ERROR: usize = 1;
    const F_REMOVE: usize = 2;
    const F_MAKEVECTORS: usize = 3;
    const F_CVAR: usize = 4;
    const F_WILL_HIT: usize = 5;
    const F_TELEPORT: usize = 6;
    const S_BROKEN: usize = 0;
    const S_GRAVITY: usize = 1;
    if Vm::truth(env.call(F_FORBIDDEN, &[ent(env.global(G_OTHER))])?[0]) {
        return Ok(Some([env.vm.globals[0]; 3]));
    }
    if !env.field_true(env.global(G_SELF), ENEMY)? {
        env.call(F_ERROR, &[env.string(S_BROKEN)])?;
    }
    if env.global(G_OTHER) == env.field(env.global(G_SELF), ENEMY)? {
        env.call(F_REMOVE, &[ent(env.global(G_SELF)), arg(0.0)])?;
    }
    let (me, other) = (env.global(G_SELF), env.global(G_OTHER));
    if env.field_float(other, PORTAL_ID)? == env.field_float(me, PORTAL_ID)? {
        return Ok(Some([env.vm.globals[0]; 3]));
    }
    if env.global_float(G_TIME) < env.field_float(me, ACTIVATETIME)? && other == env.field(me, AIMENT)? {
        env.set_field_float(me, ACTIVATETIME, env.global_float(G_TIME) + 0.1)?;
        return Ok(Some([env.vm.globals[0]; 3]));
    }
    let aiment = env.field(me, AIMENT)?;
    if other != aiment && env.field_is(other, CLASSNAME, b"player")? && (independent(env, other, CLIPGROUP)? || independent(env, aiment, CLIPGROUP)?) {
        return Ok(Some([env.vm.globals[0]; 3]));
    }
    // `makevectors` of a portal's angles, the pitch negated around it.
    let vectors = |env: &mut RuleEnv, portal: u32| -> anyhow::Result<()> {
        let mut ang = env.field_vec(portal, ANGLES)?;
        ang[0] = negate(ang[0]);
        env.set_field_vec(portal, ANGLES, ang)?;
        env.call(F_MAKEVECTORS, &[vec3(ang)])?;
        let mut ang = env.field_vec(portal, ANGLES)?;
        ang[0] = negate(ang[0]);
        env.set_field_vec(portal, ANGLES, ang)
    };
    if truth_f(env.global_float(G_BIDIRECTIONAL)) {
        vectors(env, me)?;
        if dot(env.field_vec(other, VELOCITY)?, env.global_vec(G_FORWARD)) > 0.0 {
            return Ok(Some([env.vm.globals[0]; 3]));
        }
    }
    let owner = env.field(other, AIMENT)?;
    if owner != aiment && env.field_is(owner, CLASSNAME, b"player")? && (independent(env, owner, CLIPGROUP)? || independent(env, aiment, CLIPGROUP)?) {
        return Ok(Some([env.vm.globals[0]; 3]));
    }
    vectors(env, me)?;
    let fall = scale([0.0, 0.0, -1.0], env.global_float(G_FRAMETIME));
    let gravity = f32::from_bits(env.call(F_CVAR, &[env.string(S_GRAVITY)])?[0]);
    let g = scale(fall, gravity);
    let hits = env.call(
        F_WILL_HIT,
        &[
            vec3(env.field_vec(other, ORIGIN)?),
            vec3(env.field_vec(other, MINS)?),
            vec3(env.field_vec(other, MAXS)?),
            vec3(add(env.field_vec(other, VELOCITY)?, g)),
            vec3(env.field_vec(me, ORIGIN)?),
            vec3(env.global_vec(G_FORWARD)),
            arg(env.field_vec(me, MAXS)?[0]),
        ],
    )?;
    if !Vm::truth(hits[0]) {
        return Ok(Some([env.vm.globals[0]; 3]));
    }
    env.call(F_TELEPORT, &[ent(env.global(G_SELF)), ent(env.global(G_OTHER))])?;
    if truth_f(env.global_float(G_BIDIRECTIONAL)) {
        let (me, other) = (env.global(G_SELF), env.global(G_OTHER));
        vectors(env, env.field(me, ENEMY)?)?;
        let fwd = env.global_vec(G_FORWARD);
        let jump = env.global_float(G_JUMPVELOCITY);
        if dot(env.field_vec(other, VELOCITY)?, fwd) < jump {
            let vel = env.field_vec(other, VELOCITY)?;
            let push = scale(fwd, jump - dot(env.field_vec(other, VELOCITY)?, fwd));
            env.set_field_vec(other, VELOCITY, add(vel, push))?;
        }
    }
    Ok(Some([env.vm.globals[0]; 3]))
}

/// `void() portal_init`: the portals' models, at each porto's setup.
/// With `g_portal_type` or `g_portal_bidirectional` (cached in its
/// global): the camera models (blue out-portals both ways), networked
/// (`portal_type` 1) and the "portalwithcamera" DLC required; else the
/// plain model (`portal_type` 0). Both precached and their model indexes
/// kept (`portal_model_index`, `portal_model_out_index`).
///
/// Compatibility: `portal_init_done` is never set, so this runs at every
/// call, as in QuakeC.
pub(super) const PORTAL_INIT: Rule = Rule {
    function: "portal_init",
    cvar: "sv_rust_portals",
    code: 0xffe50b56f4caefdc,
    parms: &[],
    returns: 0,
    fields: &["modelindex"],
    globals: &["portal_init_done", "g_portal_bidirectional", "portal_model", "portal_model_out", "portal_type", "portal_model_index", "portal_model_out_index"],
    calls: &["cvar", "dlc_require", "spawn", "precache_model", "setmodel", "remove"],
    strings: &[
        "g_portal_bidirectional",
        "g_portal_type",
        "models/portalwithcamera.md3",
        "models/portalwithcamera_blue.md3",
        "portalwithcamera",
        "models/portal.md3",
    ],
    run: RuleRun::Acts(|env, _| {
        const MODELINDEX: usize = 0;
        const G_DONE: usize = 0;
        const G_BIDIRECTIONAL: usize = 1;
        const G_MODEL: usize = 2;
        const G_MODEL_OUT: usize = 3;
        const G_TYPE: usize = 4;
        const G_INDEX: usize = 5;
        const G_OUT_INDEX: usize = 6;
        const F_CVAR: usize = 0;
        const F_DLC: usize = 1;
        const F_SPAWN: usize = 2;
        const F_PRECACHE: usize = 3;
        const F_SETMODEL: usize = 4;
        const F_REMOVE: usize = 5;
        const S_BIDIRECTIONAL: usize = 0;
        const S_TYPE: usize = 1;
        const S_CAMERA: usize = 2;
        const S_CAMERA_BLUE: usize = 3;
        const S_DLC: usize = 4;
        const S_PLAIN: usize = 5;
        if truth_f(env.global_float(G_DONE)) {
            return Ok(Some([env.vm.globals[0]; 3]));
        }
        let both = env.call(F_CVAR, &[env.string(S_BIDIRECTIONAL)])?[0];
        env.set_global(G_BIDIRECTIONAL, both);
        let typed = f32::from_bits(env.call(F_CVAR, &[env.string(S_TYPE)])?[0]);
        if truth_f(typed) || truth_f(env.global_float(G_BIDIRECTIONAL)) {
            env.set_global(G_MODEL, env.string(S_CAMERA)[0]);
            let out = if truth_f(env.global_float(G_BIDIRECTIONAL)) { env.string(S_CAMERA_BLUE)[0] } else { env.global(G_MODEL) };
            env.set_global(G_MODEL_OUT, out);
            env.set_global_float(G_TYPE, 1.0);
            env.call(F_DLC, &[env.string(S_DLC)])?;
        } else {
            env.set_global(G_MODEL, env.string(S_PLAIN)[0]);
            env.set_global(G_MODEL_OUT, env.string(S_PLAIN)[0]);
            env.set_global_float(G_TYPE, 0.0);
        }
        let e = env.call(F_SPAWN, &[])?[0];
        for (model, index) in [(G_MODEL, G_INDEX), (G_MODEL_OUT, G_OUT_INDEX)] {
            env.call(F_PRECACHE, &[[env.global(model), 0, 0]])?;
            env.call(F_SETMODEL, &[ent(e), [env.global(model), 0, 0]])?;
            env.set_global(index, env.field(e, MODELINDEX)?);
        }
        env.call(F_REMOVE, &[ent(e)])?;
        Ok(Some([env.vm.globals[0]; 3]))
    }),
};

/// `float(entity forent, vector v0, vector dvx, vector dvy, vector dvz)
/// portal_check_wire_frame_box`: whether the box from `v0` along the
/// three edges is free for a portal: `v0` not in solid, none of the four
/// corners of its `dvx`-`dvy` face in water, slime or lava, and none of
/// its twelve edges blocked (lines ignoring monsters, `forent` skipped).
/// Returns 1 or 0. The corners are summed left to right, as in QuakeC
/// (`v0 + dvy + dvx` is not `v0 + dvx + dvy` to the last bit).
pub(super) const PORTAL_CHECK_WIRE_FRAME_BOX: Rule = Rule {
    function: "portal_check_wire_frame_box",
    cvar: "sv_rust_portals",
    code: 0x86a38911b3b7944e,
    parms: &[1, 3, 3, 3, 3],
    returns: 1,
    fields: &[],
    globals: &["trace_startsolid", "trace_fraction"],
    calls: &["vm_traceline", "pointcontents"],
    strings: &[],
    run: RuleRun::Acts(|env, args| {
        const G_STARTSOLID: usize = 0;
        const G_FRACTION: usize = 1;
        const F_TRACELINE: usize = 0;
        const F_POINTCONTENTS: usize = 1;
        /// `CONTENT_WATER`, `CONTENT_SLIME`, `CONTENT_LAVA`.
        const LIQUIDS: [f32; 3] = [-3.0, -4.0, -5.0];
        let forent = args[0][0];
        let v = |k: usize| args[k].map(f32::from_bits);
        let (v0, dx, dy, dz) = (v(1), v(2), v(3), v(4));
        let line = |env: &mut RuleEnv, a: [f32; 3], b: [f32; 3]| -> anyhow::Result<()> {
            env.call(F_TRACELINE, &[vec3(a), vec3(b), arg(1.0), ent(forent)])?;
            Ok(())
        };
        line(env, v0, v0)?;
        if truth_f(env.global_float(G_STARTSOLID)) {
            return Ok(float(0.0));
        }
        for p in [v0, add(v0, dx), add(v0, dy), add(add(v0, dy), dx)] {
            let content = f32::from_bits(env.call(F_POINTCONTENTS, &[vec3(p)])?[0]);
            if LIQUIDS.contains(&content) {
                return Ok(float(0.0));
            }
        }
        let all = add(add(add(v0, dx), dy), dz);
        let edges = [
            (v0, add(v0, dx)),
            (v0, add(v0, dy)),
            (v0, add(v0, dz)),
            (add(v0, dx), add(add(v0, dx), dy)),
            (add(v0, dx), add(add(v0, dx), dz)),
            (add(v0, dy), add(add(v0, dy), dx)),
            (add(v0, dy), add(add(v0, dy), dz)),
            (add(v0, dz), add(add(v0, dz), dx)),
            (add(v0, dz), add(add(v0, dz), dy)),
            (add(add(v0, dx), dy), all),
            (add(add(v0, dx), dz), all),
            (add(add(v0, dy), dz), all),
        ];
        for (a, b) in edges {
            line(env, a, b)?;
            if env.global_float(G_FRACTION) < 1.0 {
                return Ok(float(0.0));
            }
        }
        Ok(float(1.0))
    }),
};
