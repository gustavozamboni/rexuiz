//! Map movers (`server/func.qc`): the shared move of doors, plats,
//! trains and the like, and the bobbing platforms, switched by
//! `sv_rust_func_move`.

use super::{ent, qdiv, vec3};
use crate::vm::{Rule, RuleEnv, RuleRun};
use rexuiz_game::quakec::{add, max, scale, sub, vlen};

/// `func_bobbing_controller_think` (`server/func.qc`): every 0.1 s, the
/// bobbing platform (`owner`) heads for its point on the sine wave of
/// its `cnt` (degrees a second) and `phase`, around `destvec` along
/// `movedir`, reaching it in 0.1 s. The sine is the QuakeC's: the
/// forward vector's `y` of `makevectors('0 a 0')`. Switched by
/// `sv_rust_func_move`.
pub(super) const FUNC_BOBBING_CONTROLLER_THINK: Rule = Rule {
    function: "func_bobbing_controller_think",
    cvar: "sv_rust_func_move",
    code: 0x18c1fd44752279b3,
    parms: &[],
    returns: 0,
    fields: &["nextthink", "owner", "cnt", "phase", "destvec", "movedir", "velocity", "origin"],
    globals: &["self", "time", "v_forward"],
    calls: &["makevectors"],
    strings: &[],
    run: RuleRun::Acts(|env, _| {
        const NEXTTHINK: usize = 0;
        const OWNER: usize = 1;
        const CNT: usize = 2;
        const PHASE: usize = 3;
        const DESTVEC: usize = 4;
        const MOVEDIR: usize = 5;
        const VELOCITY: usize = 6;
        const ORIGIN: usize = 7;
        let me = env.global(0);
        env.set_field_float(me, NEXTTHINK, env.global_float(1) + 0.1)?;
        let owner = env.field(me, OWNER)?;
        let a = env.field_float(me, NEXTTHINK)? * env.field_float(owner, CNT)? + env.field_float(owner, PHASE)? * 360.0;
        env.call(0, &[vec3(scale([0.0, 1.0, 0.0], a))])?;
        let owner = env.field(env.global(0), OWNER)?;
        let v = add(env.field_vec(owner, DESTVEC)?, scale(env.field_vec(owner, MOVEDIR)?, env.global_vec(2)[1]));
        let velocity = scale(sub(v, env.field_vec(owner, ORIGIN)?), 10.0);
        env.set_field_vec(owner, VELOCITY, velocity)?;
        Ok(Some([env.vm.globals[0]; 3]))
    }),
};

/// `func_calc_move(tdest, adest, tspeed, func)` (`server/func.qc`): the
/// mover `self` sent to `tdest` and turned to `adest` at `tspeed` units
/// (or degrees) a second, then `func` (`think1`) called by
/// `func_calc_move_done`. Who rides it (standing on it, found around its
/// middle) and the mover itself get their teleport bit flipped (no
/// client interpolation across the jump). No speed finishes at once.
/// Already there (turned too), it only thinks next tick; turning on the
/// spot takes the angle's length over the speed; moving takes at least
/// a tick (`sys_ticrate`), the turn spread over the same time. The
/// QuakeC's divisions by zero give 0 here as in its VM. Switched by
/// `sv_rust_func_move`.
pub(super) const FUNC_CALC_MOVE: Rule = Rule {
    function: "func_calc_move",
    cvar: "sv_rust_func_move",
    code: 0xdc8570d890f6bfc9,
    parms: &[3, 3, 1, 1],
    returns: 0,
    fields: &["think1", "finaldest", "v_angle", "origin", "mins", "maxs", "func_move_chain", "groundentity", "think", "angles", "velocity", "avelocity", "nextthink", "ltime"],
    globals: &["self", "sys_ticrate"],
    calls: &["vm_findradius_field", "teleport_bit_set", "func_calc_move_done", "entity_angles_normalize"],
    strings: &[],
    run: RuleRun::Acts(func_calc_move),
};

fn func_calc_move(env: &mut RuleEnv, a: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    const THINK1: usize = 0;
    const FINALDEST: usize = 1;
    const V_ANGLE: usize = 2;
    const ORIGIN: usize = 3;
    const THINK: usize = 8;
    const ANGLES: usize = 9;
    const VELOCITY: usize = 10;
    const AVELOCITY: usize = 11;
    const NEXTTHINK: usize = 12;
    const LTIME: usize = 13;
    const G_SELF: usize = 0;
    const G_TICRATE: usize = 1;
    const F_DONE: usize = 2;
    const F_NORMALIZE: usize = 3;
    let (tdest, adest) = (a[0].map(f32::from_bits), a[1].map(f32::from_bits));
    let tspeed = f32::from_bits(a[2][0]);
    let me = env.global(G_SELF);
    env.set_field(me, THINK1, a[3][0])?;
    env.set_field_vec(me, FINALDEST, tdest)?;
    env.set_field_vec(me, V_ANGLE, adest)?;
    riders_teleported(env, me)?;
    if tspeed <= 0.0 {
        env.call(F_DONE, &[])?;
        return Ok(Some([env.vm.globals[0]; 3]));
    }
    let me = env.global(G_SELF);
    env.set_field(me, THINK, env.function(F_DONE))?;
    if adest != env.field_vec(me, ANGLES)? {
        env.call(F_NORMALIZE, &[ent(me), a[1]])?;
    }
    let me = env.global(G_SELF);
    let origin = env.field_vec(me, ORIGIN)?;
    let angles = env.field_vec(me, ANGLES)?;
    let traveltime = if tdest == origin {
        if angles == adest {
            env.set_field_vec(me, VELOCITY, [0.0; 3])?;
            env.set_field_vec(me, AVELOCITY, [0.0; 3])?;
            let next = env.field_float(me, LTIME)? + env.global_float(G_TICRATE);
            env.set_field_float(me, NEXTTHINK, next)?;
            return Ok(Some([env.vm.globals[0]; 3]));
        }
        let traveltime = qdiv(vlen(sub(adest, angles)), tspeed);
        env.set_field_vec(me, VELOCITY, [0.0; 3])?;
        let angles = env.field_vec(me, ANGLES)?;
        env.set_field_vec(me, AVELOCITY, scale(sub(adest, angles), qdiv(1.0, traveltime)))?;
        traveltime
    } else {
        let delta = sub(tdest, origin);
        let traveltime = max(&[qdiv(vlen(delta), tspeed), env.global_float(G_TICRATE)]);
        env.set_field_vec(me, VELOCITY, scale(delta, qdiv(1.0, traveltime)))?;
        let angles = env.field_vec(me, ANGLES)?;
        env.set_field_vec(me, AVELOCITY, scale(sub(adest, angles), qdiv(1.0, traveltime)))?;
        traveltime
    };
    let next = env.field_float(me, LTIME)? + traveltime;
    env.set_field_float(me, NEXTTHINK, next)?;
    Ok(Some([env.vm.globals[0]; 3]))
}

/// The entities standing on mover `me`, found within half its size
/// around its middle (`vm_findradius_field` chained through
/// `func_move_chain`), then `me` itself: teleport bits flipped. Fields
/// and calls as `FUNC_CALC_MOVE` lists them.
fn riders_teleported(env: &mut RuleEnv, me: u32) -> anyhow::Result<()> {
    const ORIGIN: usize = 3;
    const MINS: usize = 4;
    const MAXS: usize = 5;
    const CHAIN: usize = 6;
    const GROUNDENTITY: usize = 7;
    const F_FINDRADIUS: usize = 0;
    const F_TELEPORT_BIT: usize = 1;
    let (mins, maxs) = (env.field_vec(me, MINS)?, env.field_vec(me, MAXS)?);
    let center = add(env.field_vec(me, ORIGIN)?, scale(add(mins, maxs), 0.5));
    let radius = vlen(sub(maxs, mins)) * 0.5;
    let mut e = env.call(F_FINDRADIUS, &[vec3(center), super::arg(radius), [env.field_ofs(CHAIN), 0, 0]])?[0];
    while e != 0 {
        if env.field(e, GROUNDENTITY)? == env.global(0) {
            env.call(F_TELEPORT_BIT, &[ent(e)])?;
        }
        e = env.field(e, CHAIN)?;
    }
    let me = env.global(0);
    env.call(F_TELEPORT_BIT, &[ent(me)])?;
    Ok(())
}

/// `func_calc_move_done` (`server/func.qc`): the mover `self` arrived.
/// If it moved, those standing on it are carried by what is left to its
/// exact end (`finaldest`), then put back on it (a trace 8 units down,
/// or out of a solid they ended in) and it is set there and stopped; if
/// it turned, it takes its final angles (`v_angle`) and stops turning.
/// Then it stops thinking and calls what was to follow (`think1`).
/// Switched by `sv_rust_func_move`.
pub(super) const FUNC_CALC_MOVE_DONE: Rule = Rule {
    function: "func_calc_move_done",
    cvar: "sv_rust_func_move",
    code: 0x3fa71d36fc3e9632,
    parms: &[],
    returns: 0,
    fields: &["velocity", "finaldest", "origin", "mins", "maxs", "func_move_chain", "groundentity", "avelocity", "angles", "v_angle", "nextthink", "think1"],
    globals: &["self", "trace_startsolid", "trace_ent", "trace_endpos"],
    calls: &["vlen", "vm_findradius_field", "setorigin", "vm_tracebox", "entity_move_out_of_solid_with_type"],
    strings: &[],
    run: RuleRun::Acts(func_calc_move_done),
};

fn func_calc_move_done(env: &mut RuleEnv, _: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    const VELOCITY: usize = 0;
    const FINALDEST: usize = 1;
    const ORIGIN: usize = 2;
    const MINS: usize = 3;
    const MAXS: usize = 4;
    const CHAIN: usize = 5;
    const GROUNDENTITY: usize = 6;
    const AVELOCITY: usize = 7;
    const ANGLES: usize = 8;
    const V_ANGLE: usize = 9;
    const NEXTTHINK: usize = 10;
    const THINK1: usize = 11;
    const G_SELF: usize = 0;
    const G_STARTSOLID: usize = 1;
    const G_TRACE_ENT: usize = 2;
    const G_ENDPOS: usize = 3;
    const F_FINDRADIUS: usize = 1;
    const F_SETORIGIN: usize = 2;
    const F_TRACEBOX: usize = 3;
    const F_OUT_OF_SOLID: usize = 4;
    /// `TRACE_MOVE_NOMONSTERS`, a constant the program folds.
    const NOMONSTERS: f32 = 1.0;
    let me = env.global(G_SELF);
    if env.field_vec(me, VELOCITY)? != [0.0; 3] {
        let d = sub(env.field_vec(me, FINALDEST)?, env.field_vec(me, ORIGIN)?);
        let (mins, maxs) = (env.field_vec(me, MINS)?, env.field_vec(me, MAXS)?);
        let center = add(env.field_vec(me, ORIGIN)?, scale(add(mins, maxs), 0.5));
        let radius = vlen(sub(maxs, mins)) * 0.5;
        let mut e = env.call(F_FINDRADIUS, &[vec3(center), super::arg(radius), [env.field_ofs(CHAIN), 0, 0]])?[0];
        while e != 0 {
            if env.field(e, GROUNDENTITY)? == env.global(G_SELF) {
                let to = add(env.field_vec(e, ORIGIN)?, d);
                env.call(F_SETORIGIN, &[ent(e), vec3(to)])?;
                let origin = env.field_vec(e, ORIGIN)?;
                let (emins, emaxs) = (env.field_vector(e, MINS)?, env.field_vector(e, MAXS)?);
                let below = sub(origin, [0.0, 0.0, 8.0]);
                env.call(F_TRACEBOX, &[vec3(origin), emins, emaxs, vec3(below), super::arg(NOMONSTERS), ent(e)])?;
                if env.global_true(G_STARTSOLID) {
                    env.call(F_OUT_OF_SOLID, &[ent(e), super::arg(NOMONSTERS)])?;
                } else if env.global(G_TRACE_ENT) == env.global(G_SELF) {
                    let endpos = env.global_vec(G_ENDPOS);
                    env.call(F_SETORIGIN, &[ent(e), vec3(endpos)])?;
                }
            }
            e = env.field(e, CHAIN)?;
        }
        let me = env.global(G_SELF);
        let finaldest = env.field_vector(me, FINALDEST)?;
        env.call(F_SETORIGIN, &[ent(me), finaldest])?;
        env.set_field_vec(me, VELOCITY, [0.0; 3])?;
    }
    let me = env.global(G_SELF);
    if env.field_vec(me, AVELOCITY)? != [0.0; 3] {
        let v_angle = env.field_vec(me, V_ANGLE)?;
        env.set_field_vec(me, ANGLES, v_angle)?;
        env.set_field_vec(me, AVELOCITY, [0.0; 3])?;
        let origin = env.field_vector(me, ORIGIN)?;
        env.call(F_SETORIGIN, &[ent(me), origin])?;
        let me = env.global(G_SELF);
        env.set_field_vec(me, V_ANGLE, [0.0; 3])?;
        env.set_field_float(me, NEXTTHINK, -1.0)?;
    }
    let me = env.global(G_SELF);
    env.set_field_float(me, NEXTTHINK, -1.0)?;
    let think1 = env.field(me, THINK1)?;
    if think1 != 0 {
        env.call_function(think1 as usize, &[])?;
    }
    Ok(Some([env.vm.globals[0]; 3]))
}

/// `func_doors_link` (`server/func.qc`), run once a map's entities are
/// spawned, with `self` a door (`func_door`): the doors of its class
/// that touch it (their boxes overlap, the chain followed from door to
/// door through `find`) linked into a loop through `enemy`, the first
/// (`starte`) their `owner`, taking the others' `health`, `items`,
/// `targetname` (when targeted) and `message`. An untargeted chain with
/// no health gets one touch field (`func_spawn_field`) over all their
/// boxes, given to `starte`'s owner. A chain targeted by a
/// `trigger_multivibrator` keeps its waypoints
/// (`FUNC_DOOR_NO_RELINK_WAYPOINTS`); an untargeted one with health, or
/// with no key and `g_door_shootable`, can be shot (`func_door_damage`).
/// A door already linked is left alone; one that is not to be linked
/// (`FUNC_DOOR_DONT_LINK`, `sv_gameplayfix_dontlinkdoors`) is its own
/// loop, with the same rules alone. `self` is left on the last door the
/// chain went through, as the QuakeC leaves it. Switched by
/// `sv_rust_func_move`.
pub(super) const FUNC_DOORS_LINK: Rule = Rule {
    function: "func_doors_link",
    cvar: "sv_rust_func_move",
    code: 0x39999a2017fe0fb0,
    parms: &[],
    returns: 0,
    fields: &["enemy", "owner", "spawnflags", "targetname", "target", "nottargeted", "classname", "health", "items", "takedamage", "event_damage", "trigger_field", "absmin", "absmax", "message"],
    globals: &["self"],
    calls: &["cvar", "find", "func_door_damage", "func_spawn_field"],
    strings: &["sv_gameplayfix_dontlinkdoors", "trigger_multivibrator", "g_door_shootable"],
    run: RuleRun::Acts(func_doors_link),
};

/// `void(void)`.
fn func_doors_link(env: &mut RuleEnv, _: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    const ENEMY: usize = 0;
    const OWNER: usize = 1;
    const SPAWNFLAGS: usize = 2;
    const TARGETNAME: usize = 3;
    const TARGET: usize = 4;
    const NOTTARGETED: usize = 5;
    const CLASSNAME: usize = 6;
    const HEALTH: usize = 7;
    const ITEMS: usize = 8;
    const TAKEDAMAGE: usize = 9;
    const EVENT_DAMAGE: usize = 10;
    const TRIGGER_FIELD: usize = 11;
    const ABSMIN: usize = 12;
    const ABSMAX: usize = 13;
    const MESSAGE: usize = 14;
    const G_SELF: usize = 0;
    const F_CVAR: usize = 0;
    const F_FIND: usize = 1;
    const F_DOOR_DAMAGE: usize = 2;
    const F_SPAWN_FIELD: usize = 3;
    const S_DONTLINK: usize = 0;
    const S_MULTIVIBRATOR: usize = 1;
    const S_SHOOTABLE: usize = 2;
    /// `FUNC_DOOR_DONT_LINK`, `FUNC_DOOR_NO_RELINK_WAYPOINTS`
    /// (`server/func.qc`), `DAMAGE_YES` (`server/damage.qh`).
    const DONT_LINK: i32 = 4;
    const NO_RELINK_WAYPOINTS: i32 = 65536;
    const DAMAGE_YES: f32 = 1.0;
    let done = |env: &RuleEnv| Ok(Some([env.vm.globals[0]; 3]));
    let text_empty = |env: &RuleEnv, e: u32, k: usize| -> anyhow::Result<bool> { Ok(env.vm.string(env.field(e, k)? as i32).is_empty()) };
    // `TARGET_IS_TARGETED(e)` (`server/target.qh`).
    let targeted = |env: &RuleEnv, e: u32| -> anyhow::Result<bool> { Ok(!env.field_true(e, NOTTARGETED)? && !text_empty(env, e, TARGETNAME)?) };
    let cvar = |env: &mut RuleEnv, k: usize| -> anyhow::Result<f32> {
        let name = env.string(k);
        Ok(f32::from_bits(env.call(F_CVAR, &[name])?[0]))
    };
    let find = |env: &mut RuleEnv, from: u32, field: usize, text: u32| -> anyhow::Result<u32> {
        let ofs = env.field_ofs(field);
        Ok(env.call(F_FIND, &[ent(from), [ofs, 0, 0], [text, 0, 0]])?[0])
    };
    // A door aimed at by a `trigger_multivibrator`.
    let by_multivibrator = |env: &mut RuleEnv, e: u32| -> anyhow::Result<bool> {
        let name = env.field(e, TARGETNAME)?;
        let by = find(env, 0, TARGET, name)?;
        Ok(by != 0 && env.vm.string(env.field(by, CLASSNAME)? as i32) == env.vm.string(env.string(S_MULTIVIBRATOR)[0] as i32))
    };
    let add_flag = |env: &mut RuleEnv, e: u32, flag: i32| -> anyhow::Result<()> {
        let flags = env.field_float(e, SPAWNFLAGS)? as i32 | flag;
        env.set_field_float(e, SPAWNFLAGS, flags as f32)
    };
    let shootable = |env: &mut RuleEnv, e: u32| -> anyhow::Result<()> {
        env.set_field_float(e, TAKEDAMAGE, DAMAGE_YES)?;
        let damage = env.function(F_DOOR_DAMAGE);
        env.set_field(e, EVENT_DAMAGE, damage)
    };
    let mut me = env.global(G_SELF);
    if env.field(me, ENEMY)? != 0 {
        return done(env);
    }
    if env.field_float(me, SPAWNFLAGS)? as i32 & DONT_LINK != 0 || cvar(env, S_DONTLINK)? != 0.0 {
        env.set_field(me, ENEMY, me)?;
        env.set_field(me, OWNER, me)?;
        if targeted(env, me)? {
            if by_multivibrator(env, me)? {
                add_flag(env, me, NO_RELINK_WAYPOINTS)?;
            }
            return done(env);
        }
        if env.field_true(me, HEALTH)? || (!env.field_true(me, ITEMS)? && cvar(env, S_SHOOTABLE)? != 0.0) {
            shootable(env, me)?;
        }
        if env.field_true(me, HEALTH)? {
            return done(env);
        }
        let (lo, hi) = (env.field_vector(me, ABSMIN)?, env.field_vector(me, ABSMAX)?);
        let field = env.call(F_SPAWN_FIELD, &[lo, hi])?[0];
        env.set_field(me, TRIGGER_FIELD, field)?;
        return done(env);
    }
    let mut cmins = env.field_vec(me, ABSMIN)?;
    let mut cmaxs = env.field_vec(me, ABSMAX)?;
    let starte = me;
    let mut t = me;
    loop {
        if env.field(me, OWNER)? != starte {
            env.set_field(me, OWNER, starte)?;
            if env.field_true(me, HEALTH)? {
                let v = env.field(me, HEALTH)?;
                env.set_field(starte, HEALTH, v)?;
            }
            if env.field_true(me, ITEMS)? {
                let v = env.field(me, ITEMS)?;
                env.set_field(starte, ITEMS, v)?;
            }
            if targeted(env, me)? {
                let v = env.field(me, TARGETNAME)?;
                env.set_field(starte, TARGETNAME, v)?;
            }
            if !text_empty(env, me, MESSAGE)? {
                let v = env.field(me, MESSAGE)?;
                env.set_field(starte, MESSAGE, v)?;
            }
        }
        let class = env.field(me, CLASSNAME)?;
        t = find(env, t, CLASSNAME, class)?;
        if t == 0 {
            env.set_field(me, ENEMY, starte)?;
            me = env.field(me, OWNER)?;
            env.set_global(G_SELF, me);
            if env.field_true(me, HEALTH)? || targeted(env, me)? {
                break;
            }
            let to = env.field(me, OWNER)?;
            let field = env.call(F_SPAWN_FIELD, &[cmins.map(f32::to_bits), cmaxs.map(f32::to_bits)])?[0];
            env.set_field(to, TRIGGER_FIELD, field)?;
            break;
        }
        // `func_doors_touching(self, t)`: the boxes overlap (or touch).
        let (amin, amax) = (env.field_vec(me, ABSMIN)?, env.field_vec(me, ABSMAX)?);
        let (bmin, bmax) = (env.field_vec(t, ABSMIN)?, env.field_vec(t, ABSMAX)?);
        if (0..3).all(|i| amin[i] <= bmax[i] && amax[i] >= bmin[i]) {
            if env.field(t, ENEMY)? != 0 {
                continue;
            }
            env.set_field(me, ENEMY, t)?;
            me = t;
            env.set_global(G_SELF, me);
            for i in 0..3 {
                if bmin[i] < cmins[i] {
                    cmins[i] = bmin[i];
                }
                if bmax[i] > cmaxs[i] {
                    cmaxs[i] = bmax[i];
                }
            }
        }
    }
    if !text_empty(env, starte, TARGETNAME)? && !env.field_true(starte, NOTTARGETED)? && by_multivibrator(env, starte)? {
        add_flag(env, starte, NO_RELINK_WAYPOINTS)?;
        let mut t = env.field(starte, ENEMY)?;
        while t != starte {
            add_flag(env, t, NO_RELINK_WAYPOINTS)?;
            t = env.field(t, ENEMY)?;
        }
    }
    if (text_empty(env, starte, TARGETNAME)? || env.field_true(starte, NOTTARGETED)?)
        && (env.field_float(starte, HEALTH)? > 0.0 || (!env.field_true(starte, ITEMS)? && cvar(env, S_SHOOTABLE)? != 0.0))
    {
        let mut t = starte;
        loop {
            shootable(env, t)?;
            t = env.field(t, ENEMY)?;
            if t == starte {
                break;
            }
        }
    }
    done(env)
}
