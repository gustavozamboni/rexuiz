//! The player physics shared by the server and the client QuakeC
//! (`client-server/physics.qc`), as the server runs it.

use super::{arg, ent, float, qdiv, vec3};
use crate::vm::{Rule, RuleEnv, RuleRun, Vm};
use rexuiz_assets::math::normalize;
use rexuiz_game::quakec::{add, bitand, bitor, dot, max, min, scale, sub, vlen};

/// `physics_update_status` (`client-server/physics.qc`), at the start of
/// each move of `self`: how deep it stands in water, lava or slime (feet,
/// waist, eyes), then the ground under it (a trace 1/8 unit down, after
/// `physics_unstuck` when stuck and not noclipping). It stands on a floor
/// within 0.01 of the trace, steep at most about 45 degrees, unless it
/// moves away from it (a double jump allowing); a slick floor makes it
/// slide (`g_slicksurfaces_levitation`: levitate), a landing fast starts
/// skimming (`g_skimming_time`), a sky surface hurts
/// (`g_steponskydamage`). Its speed into the ground is taken off, unless
/// that ground is a trigger or a corpse. Then the CPMA double jump's
/// timer and the time without friction run down. Switched by
/// `sv_rust_physics_status`.
pub(super) const PHYSICS_UPDATE_STATUS: Rule = Rule {
    function: "physics_update_status",
    cvar: "sv_rust_physics_status",
    code: 0xb795b2202ea0f29d,
    parms: &[],
    returns: 0,
    fields: &["origin", "mins", "maxs", "view_ofs", "solid", "groundentity"],
    globals: &[
        "self",
        "physics_flags",
        "physics_lastflags",
        "physics_waterlevel",
        "physics_watertype",
        "FLAG_ONGROUND_OR_SLICK_OR_CLIMB",
        "FLAG_ONGROUND_OR_SLICK",
        "Q3SURFACEFLAG_SLICK",
        "Q3SURFACEFLAG_SKY",
        "trace_startsolid",
        "trace_dpstartcontents",
        "trace_fraction",
        "trace_plane_normal",
        "trace_dphitq3surfaceflags",
        "trace_ent",
        "physics_velocity",
        "physics_groundvelocity_dotproduct",
        "physics_have_doubjejump",
        "g_doublejump_nopogostick",
        "physics_ground_normal",
        "g_slicksurfaces_levitation",
        "g_skimming_time",
        "sv_jumpvelocity",
        "physics_skimming",
        "g_steponskydamage",
        "g_cpmdoublejump",
        "physics_cpmdoublejump_time",
        "frametime",
        "physics_nofriction",
    ],
    calls: &["pointcontents", "vm_tracebox", "physics_unstuck", "physics_in_nodrop", "physics_step_on_sky", "physics_impact"],
    strings: &[],
    run: RuleRun::Acts(physics_update_status),
};

/// `void(void)`.
fn physics_update_status(env: &mut RuleEnv, _: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    // Fields.
    const ORIGIN: usize = 0;
    const MINS: usize = 1;
    const MAXS: usize = 2;
    const VIEW_OFS: usize = 3;
    const SOLID: usize = 4;
    const GROUNDENTITY: usize = 5;
    // Globals.
    const G_SELF: usize = 0;
    const G_FLAGS: usize = 1;
    const G_LASTFLAGS: usize = 2;
    const G_WATERLEVEL: usize = 3;
    const G_WATERTYPE: usize = 4;
    const G_ONGROUND_OR_SLICK_OR_CLIMB: usize = 5;
    const G_ONGROUND_OR_SLICK: usize = 6;
    const G_SURF_SLICK: usize = 7;
    const G_SURF_SKY: usize = 8;
    const G_TRACE_STARTSOLID: usize = 9;
    const G_TRACE_DPSTARTCONTENTS: usize = 10;
    const G_TRACE_FRACTION: usize = 11;
    const G_TRACE_PLANE_NORMAL: usize = 12;
    const G_TRACE_Q3SURFACEFLAGS: usize = 13;
    const G_TRACE_ENT: usize = 14;
    const G_VELOCITY: usize = 15;
    const G_GROUND_DOT: usize = 16;
    const G_HAVE_DOUBLEJUMP: usize = 17;
    const G_DOUBLEJUMP_NOPOGOSTICK: usize = 18;
    const G_GROUND_NORMAL: usize = 19;
    const G_SLICK_LEVITATION: usize = 20;
    const G_SKIMMING_TIME: usize = 21;
    const G_JUMPVELOCITY: usize = 22;
    const G_SKIMMING: usize = 23;
    const G_STEPONSKYDAMAGE: usize = 24;
    const G_CPMDOUBLEJUMP: usize = 25;
    const G_CPMDOUBLEJUMP_TIME: usize = 26;
    const G_FRAMETIME: usize = 27;
    const G_NOFRICTION: usize = 28;
    // Functions.
    const F_POINTCONTENTS: usize = 0;
    const F_TRACEBOX: usize = 1;
    const F_UNSTUCK: usize = 2;
    const F_IN_NODROP: usize = 3;
    const F_STEP_ON_SKY: usize = 4;
    const F_IMPACT: usize = 5;
    // `CONTENT_*`, `VM_WATERLEVEL_*`, `FLAG_*`, `VM_DPCONTENTS_NODROP`,
    // `VM_SOLID_*`, `TRACE_MOVE_NORMAL`: constants the program folds.
    const CONTENT_WATER: f32 = -3.0;
    const CONTENT_SLIME: f32 = -4.0;
    const CONTENT_LAVA: f32 = -5.0;
    const WATERLEVEL_NONE: f32 = 0.0;
    const WATERLEVEL_WETFEET: f32 = 1.0;
    const WATERLEVEL_SWIMMING: f32 = 2.0;
    const WATERLEVEL_SUBMERGED: f32 = 3.0;
    const FLAG_SWIM: i32 = 2;
    const FLAG_ONGROUND: i32 = 512;
    const FLAG_JUMPRELEASED: i32 = 4096;
    const FLAG_SLICK: i32 = 524288;
    const FLAG_DOUBLEJUMP: i32 = 2097152;
    const DPCONTENTS_NODROP: i32 = 128;
    const SOLID_NOT: f32 = 0.0;
    const SOLID_TRIGGER: f32 = 1.0;
    const SOLID_CORPSE: f32 = 5.0;
    const MOVE_NORMAL: f32 = 0.0;
    let truth = |x: f32| Vm::truth(x.to_bits());
    let done = |env: &RuleEnv| Ok(Some([env.vm.globals[0]; 3]));
    let me = |env: &RuleEnv| env.global(G_SELF);
    let flags = |env: &RuleEnv| env.global_float(G_FLAGS);
    let liquid = |c: f32| c == CONTENT_WATER || c == CONTENT_LAVA || c == CONTENT_SLIME;

    env.set_global(G_LASTFLAGS, env.global(G_FLAGS));
    // How deep in a liquid: feet, waist, eyes.
    let mut origin1 = env.field_vec(me(env), ORIGIN)?;
    origin1[2] += env.field_vec(me(env), MINS)?[2] + 1.0;
    env.set_global_float(G_WATERLEVEL, WATERLEVEL_NONE);
    let mask = -1.0 - env.global_float(G_ONGROUND_OR_SLICK_OR_CLIMB);
    env.set_global_float(G_FLAGS, bitand(flags(env), mask as i32));
    let contents = |env: &mut RuleEnv, at: [f32; 3]| -> anyhow::Result<f32> { Ok(f32::from_bits(env.call(F_POINTCONTENTS, &[vec3(at)])?[0])) };
    let mut thepoint = contents(env, origin1)?;
    // The `||` itself first, then the contents.
    env.set_global_float(G_WATERTYPE, if liquid(thepoint) { 1.0 } else { 0.0 });
    if env.global_true(G_WATERTYPE) {
        env.set_global_float(G_WATERTYPE, thepoint);
        env.set_global_float(G_WATERLEVEL, WATERLEVEL_WETFEET);
        let (o, mins, maxs) = (env.field_vec(me(env), ORIGIN)?, env.field_vec(me(env), MINS)?, env.field_vec(me(env), MAXS)?);
        origin1[2] = o[2] + (mins[2] + maxs[2]) * 0.5;
        thepoint = contents(env, origin1)?;
        if liquid(thepoint) {
            env.set_global_float(G_WATERLEVEL, WATERLEVEL_SWIMMING);
            origin1[2] = env.field_vec(me(env), ORIGIN)?[2] + env.field_vec(me(env), VIEW_OFS)?[2];
            thepoint = contents(env, origin1)?;
            if liquid(thepoint) {
                env.set_global_float(G_WATERLEVEL, WATERLEVEL_SUBMERGED);
            }
        }
    }
    // The ground: 1/8 unit down.
    let down = |env: &mut RuleEnv| -> anyhow::Result<()> {
        let (o, mins, maxs) = (env.field_vec(me(env), ORIGIN)?, env.field_vec(me(env), MINS)?, env.field_vec(me(env), MAXS)?);
        let end = sub(env.field_vec(me(env), ORIGIN)?, [0.0, 0.0, 0.125]);
        env.call(F_TRACEBOX, &[vec3(o), vec3(mins), vec3(maxs), vec3(end), arg(MOVE_NORMAL), ent(me(env))])?;
        Ok(())
    };
    down(env)?;
    if env.global_true(G_TRACE_STARTSOLID) && !truth(bitand(flags(env), FLAG_SWIM)) && env.field_float(me(env), SOLID)? != SOLID_NOT {
        env.call(F_UNSTUCK, &[])?;
        down(env)?;
    }
    if truth(bitand(env.global_float(G_TRACE_DPSTARTCONTENTS), DPCONTENTS_NODROP)) {
        env.call(F_IN_NODROP, &[])?;
    }
    if env.global_float(G_WATERLEVEL) >= WATERLEVEL_SWIMMING {
        return done(env);
    }
    let normal = |env: &RuleEnv| env.global_vec(G_TRACE_PLANE_NORMAL);
    let mut standing = env.global_float(G_TRACE_FRACTION) <= 0.01 && normal(env)[2] > 0.7;
    if standing {
        let into = dot(env.global_vec(G_VELOCITY), normal(env));
        env.set_global_float(G_GROUND_DOT, into);
        standing = into <= 0.0
            || (env.global_true(G_HAVE_DOUBLEJUMP) && (!env.global_true(G_DOUBLEJUMP_NOPOGOSTICK) || truth(bitand(flags(env), FLAG_JUMPRELEASED))));
    }
    if standing {
        env.set_global_vec(G_GROUND_NORMAL, normal(env));
        env.set_global_float(G_FLAGS, bitand(flags(env), !FLAG_DOUBLEJUMP));
        let surface = env.global_float(G_TRACE_Q3SURFACEFLAGS);
        if truth(bitand(surface, env.global_float(G_SURF_SLICK) as i32)) {
            let on = if env.global_true(G_SLICK_LEVITATION) { FLAG_SLICK } else { env.global_float(G_ONGROUND_OR_SLICK) as i32 };
            env.set_global_float(G_FLAGS, bitor(flags(env), on));
        } else {
            env.set_global_float(G_FLAGS, bitor(flags(env), FLAG_ONGROUND));
        }
        if env.global_true(G_SKIMMING_TIME)
            && !truth(bitand(env.global_float(G_LASTFLAGS), FLAG_ONGROUND))
            && truth(bitand(flags(env), FLAG_ONGROUND))
            && env.global_vec(G_VELOCITY)[2] < -0.125 * env.global_float(G_JUMPVELOCITY)
        {
            env.set_global(G_SKIMMING, env.global(G_SKIMMING_TIME));
        }
        // A sky surface stepped on: usually a mistake of the map.
        if truth(bitand(env.global_float(G_TRACE_Q3SURFACEFLAGS), env.global_float(G_SURF_SKY) as i32)) && env.global_true(G_STEPONSKYDAMAGE) {
            env.call(F_STEP_ON_SKY, &[])?;
            let mask = -1.0 - env.global_float(G_ONGROUND_OR_SLICK);
            env.set_global_float(G_FLAGS, bitand(flags(env), mask as i32));
        }
        let ground = env.global(G_TRACE_ENT);
        env.set_field(me(env), GROUNDENTITY, ground)?;
        env.call(F_IMPACT, &[])?;
        // The trace as `physics_impact` left it.
        let into = env.global_float(G_GROUND_DOT);
        if into < 0.0 {
            let hit = env.global(G_TRACE_ENT);
            let solid = |env: &RuleEnv| env.field_float(hit, SOLID);
            if !Vm::truth(hit) || (solid(env)? > SOLID_TRIGGER && solid(env)? < SOLID_CORPSE) {
                let v = sub(env.global_vec(G_VELOCITY), scale(normal(env), into));
                env.set_global_vec(G_VELOCITY, v);
            }
        }
    } else if env.global_float(G_SKIMMING) > 0.0 && env.global_float(G_TRACE_FRACTION) <= 0.01 {
        let n = normal(env);
        let v = sub(env.global_vec(G_VELOCITY), scale(n, dot(env.global_vec(G_VELOCITY), n)));
        env.set_global_vec(G_VELOCITY, v);
    }
    if env.global_true(G_CPMDOUBLEJUMP) {
        if env.global_float(G_CPMDOUBLEJUMP_TIME) > 0.0 {
            let t = env.global_float(G_CPMDOUBLEJUMP_TIME) - env.global_float(G_FRAMETIME);
            env.set_global_float(G_CPMDOUBLEJUMP_TIME, t);
        }
        let on = env.global_float(G_ONGROUND_OR_SLICK) as i32;
        if truth(bitand(env.global_float(G_LASTFLAGS), on)) && truth(bitand(flags(env), on)) {
            env.set_global_float(G_CPMDOUBLEJUMP_TIME, 0.0);
        }
    }
    if env.global_true(G_NOFRICTION) {
        // `max(0, left)`: DarkPlaces' keeps the first unless the second is larger.
        let left = env.global_float(G_NOFRICTION) - env.global_float(G_FRAMETIME);
        env.set_global_float(G_NOFRICTION, if 0.0 > left { 0.0 } else { left });
    }
    done(env)
}

/// `physics_accelerate(wishdir, wishspeed, wishspeed0, accel, accelqw,
/// sidefric)` (`client-server/physics.qc`): `physics_velocity` sped up
/// towards `wishdir` (a unit vector) up to `wishspeed` units per second,
/// `accel` per second relative to `wishspeed0` (`wishspeed` itself with
/// `sv_gameplayfix_q2airaccelerate`). `accelqw` from 0 to 1 shares the
/// speed added between QuakeWorld's capped way (1) and an uncapped one
/// (0). The speed across `wishdir` shrinks by `sidefric` per second per
/// unit of `wishspeed`; a negative `sidefric` never lets it shrink below
/// what keeps the old speed. The vertical speed is kept. Switched by
/// `sv_rust_physics_accelerate`, with the next two.
pub(super) const PHYSICS_ACCELERATE: Rule = Rule {
    function: "physics_accelerate",
    cvar: "sv_rust_physics_accelerate",
    code: 0x2faadad3182f5567,
    parms: &[3, 1, 1, 1, 1, 1],
    returns: 0,
    fields: &[],
    globals: &["physics_velocity", "sv_gameplayfix_q2airaccelerate", "frametime"],
    calls: &[],
    strings: &[],
    run: RuleRun::Acts(physics_accelerate),
};

/// QuakeC's `float * '0 0 1'`: zeros of the sign of `f`'s products.
fn up(f: f32) -> [f32; 3] {
    scale([0.0, 0.0, 1.0], f)
}

/// `void(vector, float, float, float, float, float)`.
fn physics_accelerate(env: &mut RuleEnv, args: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    const G_VELOCITY: usize = 0;
    const G_Q2AIRACCELERATE: usize = 1;
    const G_FRAMETIME: usize = 2;
    let wishdir = args[0].map(f32::from_bits);
    let [wishspeed, mut wishspeed0, accel, accelqw, sidefric] = [1, 2, 3, 4, 5].map(|k| f32::from_bits(args[k][0]));
    let frametime = env.global_float(G_FRAMETIME);
    if env.global_true(G_Q2AIRACCELERATE) {
        wishspeed0 = wishspeed;
    }
    let velocity = env.global_vec(G_VELOCITY);
    let savespeed = dot(velocity, velocity);
    let mut vel_straight = dot(velocity, wishdir);
    let vel_z = velocity[2];
    let mut vel_perpend = sub(sub(velocity, scale(wishdir, vel_straight)), up(vel_z));
    let addspeed = wishspeed - vel_straight;
    if addspeed > 0.0 {
        vel_straight += min(&[addspeed, accel * frametime * wishspeed0]) * accelqw;
    }
    if wishspeed > 0.0 {
        vel_straight += min(&[wishspeed, accel * frametime * wishspeed0]) * (1.0 - accelqw);
    }
    let across = dot(vel_perpend, vel_perpend);
    // `&&` on floats: `NaN` is true, either zero false.
    if sidefric < 0.0 && across != 0.0 {
        let f = 1.0 + frametime * wishspeed * sidefric;
        let fmin = qdiv(savespeed - vel_straight * vel_straight, dot(vel_perpend, vel_perpend));
        vel_perpend = if fmin <= 0.0 { scale(vel_perpend, f) } else { scale(vel_perpend, min(&[1.0, max(&[fmin, f])])) };
    } else {
        vel_perpend = scale(vel_perpend, 1.0 - frametime * wishspeed * sidefric);
    }
    env.set_global_vec(G_VELOCITY, add(add(scale(wishdir, vel_straight), up(vel_z)), vel_perpend));
    Ok(Some([env.vm.globals[0]; 3]))
}

/// `physics_air_accelerate(wishdir, wishspeed)`
/// (`client-server/physics.qc`): Warsow's bunny hopping in the air
/// (`sv_warsowbunny_*`). Faster than now asked: up to
/// `sv_warsowbunny_airforwardaccel` times `sv_maxspeed` more per
/// second; otherwise at least `sv_maxspeed`, more by
/// `sv_warsowbunny_accel` the further from `sv_warsowbunny_topspeed`.
/// The horizontal speed turns towards that by at most
/// `sv_warsowbunny_turnaccel` times `sv_maxspeed` per second, backwards
/// turns cut by `sv_warsowbunny_backtosideratio` (below 1). Nothing
/// when `wishspeed` is 0.
pub(super) const PHYSICS_AIR_ACCELERATE: Rule = Rule {
    function: "physics_air_accelerate",
    cvar: "sv_rust_physics_accelerate",
    code: 0xc3676fbea5d7d7f0,
    parms: &[3, 1],
    returns: 0,
    fields: &[],
    globals: &[
        "physics_velocity",
        "frametime",
        "sv_maxspeed",
        "sv_warsowbunny_airforwardaccel",
        "sv_warsowbunny_topspeed",
        "sv_warsowbunny_accel",
        "sv_warsowbunny_turnaccel",
        "sv_warsowbunny_backtosideratio",
    ],
    calls: &[],
    strings: &[],
    run: RuleRun::Acts(physics_air_accelerate),
};

/// `void(vector, float)`.
fn physics_air_accelerate(env: &mut RuleEnv, args: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    const G_VELOCITY: usize = 0;
    const G_FRAMETIME: usize = 1;
    const G_MAXSPEED: usize = 2;
    const G_AIRFORWARDACCEL: usize = 3;
    const G_TOPSPEED: usize = 4;
    const G_ACCEL: usize = 5;
    const G_TURNACCEL: usize = 6;
    const G_BACKTOSIDERATIO: usize = 7;
    let done = |env: &RuleEnv| Ok(Some([env.vm.globals[0]; 3]));
    let wishdir = args[0].map(f32::from_bits);
    let mut wishspeed = f32::from_bits(args[1][0]);
    if wishspeed == 0.0 {
        return done(env);
    }
    let [frametime, maxspeed] = [G_FRAMETIME, G_MAXSPEED].map(|k| env.global_float(k));
    let mut curvel = env.global_vec(G_VELOCITY);
    curvel[2] = 0.0;
    let curspeed = vlen(curvel);
    if wishspeed > curspeed * 1.01 {
        wishspeed = min(&[wishspeed, curspeed + env.global_float(G_AIRFORWARDACCEL) * maxspeed * frametime]);
    } else {
        let topspeed = env.global_float(G_TOPSPEED);
        let f = max(&[0.0, qdiv(topspeed - curspeed, topspeed - maxspeed)]);
        wishspeed = max(&[curspeed, maxspeed]) + env.global_float(G_ACCEL) * f * maxspeed * frametime;
    }
    let wishvel = scale(wishdir, wishspeed);
    let mut acceldir = sub(wishvel, curvel);
    let addspeed = vlen(acceldir);
    acceldir = normalize(acceldir);
    let accelspeed = min(&[addspeed, env.global_float(G_TURNACCEL) * maxspeed * frametime]);
    let ratio = env.global_float(G_BACKTOSIDERATIO);
    if ratio < 1.0 {
        let curdir = normalize(curvel);
        let d = dot(acceldir, curdir);
        if d < 0.0 {
            acceldir = sub(acceldir, scale(curdir, (1.0 - ratio) * d));
        }
    }
    let v = add(env.global_vec(G_VELOCITY), scale(acceldir, accelspeed));
    env.set_global_vec(G_VELOCITY, v);
    done(env)
}

/// `physics_aircontrol(wishdir, wishspeed)` (`client-server/physics.qc`):
/// CPMA's air control, only when moving straight forward or backward. The
/// horizontal speed turns towards `wishdir` by 32 times `sv_aircontrol`
/// times the square of the cosine between them per second, only when
/// that cosine is positive; the horizontal and vertical speeds are kept.
/// `wishspeed` is unused.
pub(super) const PHYSICS_AIRCONTROL: Rule = Rule {
    function: "physics_aircontrol",
    cvar: "sv_rust_physics_accelerate",
    code: 0x3556bd75a6375ce7,
    parms: &[3, 1],
    returns: 0,
    fields: &[],
    globals: &["physics_velocity", "physics_movement", "sv_aircontrol", "frametime"],
    calls: &[],
    strings: &[],
    run: RuleRun::Acts(physics_aircontrol),
};

/// `void(vector, float)`.
fn physics_aircontrol(env: &mut RuleEnv, args: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    const G_VELOCITY: usize = 0;
    const G_MOVEMENT: usize = 1;
    const G_AIRCONTROL: usize = 2;
    const G_FRAMETIME: usize = 3;
    let wishdir = args[0].map(f32::from_bits);
    let movement = env.global_vec(G_MOVEMENT);
    if movement[0] == 0.0 || movement[1] != 0.0 {
        return Ok(Some([env.vm.globals[0]; 3]));
    }
    let mut velocity = env.global_vec(G_VELOCITY);
    let zspeed = velocity[2];
    velocity[2] = 0.0;
    let xyspeed = vlen(velocity);
    velocity = normalize(velocity);
    let d = dot(velocity, wishdir);
    let k = 32.0 * (env.global_float(G_AIRCONTROL) * d * d * env.global_float(G_FRAMETIME));
    if d > 0.0 {
        velocity = normalize(add(scale(velocity, xyspeed), scale(wishdir, k)));
    }
    velocity = scale(velocity, xyspeed);
    velocity[2] = zspeed;
    env.set_global_vec(G_VELOCITY, velocity);
    Ok(Some([env.vm.globals[0]; 3]))
}

/// `physics_move` (`client-server/physics.qc`): `self` moved by
/// `physics_velocity` over the frame, sliding along what it hits, in at
/// most 8 traces (half the gravity taken before, half after). On the
/// way: whatever it hits is touched (`physics_impact`), an entity that
/// stops being solid there is passed through (the same trace again);
/// a floor (normal above 0.7) becomes its ground; a ladder's normal is
/// kept; landing fast starts skimming. On a ground, a sloped plane
/// within 1/32 of a vertical one is taken for a stair's riser. A wall
/// (a normal within 0.01 of horizontal) is stepped up `sv_stepheight`
/// when the move goes on above it and finds a floor there
/// (`g_steponslope`: any; in the air slowed by `g_stepairslowdown`), or
/// climbed (`g_climb`, facing it, below `g_climb_speed`, not crouching)
/// when a crouched box fits on top within `g_climb_height`. Blocked
/// twice, the speed follows the crease of the two planes, or bounces a
/// little off the same plane. Then `g_velocity_rounding` rounds the
/// speed, and `g_overbounce` reflects a fast fall 1/4 unit above a
/// floor (playing `sv_overbounce_sound`). Switched by
/// `sv_rust_physics_move`.
pub(super) const PHYSICS_MOVE: Rule = Rule {
    function: "physics_move",
    cvar: "sv_rust_physics_move",
    code: 0xa444174c678660c3,
    parms: &[],
    returns: 0,
    fields: &["origin", "mins", "maxs", "groundentity", "solid", "angles", "crouch_mins", "crouch_maxs"],
    globals: &[
        "self",
        "physics_velocity",
        "physics_gravity_factor",
        "sv_gravity",
        "frametime",
        "physics_skimming_velocity",
        "trace_endpos",
        "trace_fraction",
        "trace_plane_normal",
        "trace_ent",
        "physics_flags",
        "g_skimming_time",
        "physics_lastflags",
        "sv_jumpvelocity",
        "physics_skimming",
        "trace_startsolid",
        "sv_stepheight",
        "g_steponslope",
        "g_stepairslowdown",
        "g_climb",
        "g_climb_speed",
        "physics_crouch",
        "v_forward",
        "g_climb_height",
        "sv_friction",
        "trace_dphitq3surfaceflags",
        "Q3SURFACEFLAG_LADDER",
        "physics_ladder_normal",
        "g_velocity_rounding",
        "g_overbounce",
        "FLAG_ONGROUND_OR_SLICK",
        "physics_button_jump",
        "sv_overbounce_sound",
    ],
    calls: &["vm_tracebox", "physics_impact", "wasfreed", "physics_check_ground_hook", "makevectors", "math_cross", "setorigin", "player_sound"],
    strings: &[],
    run: RuleRun::Acts(physics_move),
};

/// `void(void)`.
fn physics_move(env: &mut RuleEnv, _: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    // Fields.
    const ORIGIN: usize = 0;
    const MINS: usize = 1;
    const MAXS: usize = 2;
    const GROUNDENTITY: usize = 3;
    const SOLID: usize = 4;
    const ANGLES: usize = 5;
    const CROUCH_MINS: usize = 6;
    const CROUCH_MAXS: usize = 7;
    // Globals.
    const G_SELF: usize = 0;
    const G_VELOCITY: usize = 1;
    const G_GRAVITY_FACTOR: usize = 2;
    const G_GRAVITY: usize = 3;
    const G_FRAMETIME: usize = 4;
    const G_SKIMMING_VELOCITY: usize = 5;
    const G_TRACE_ENDPOS: usize = 6;
    const G_TRACE_FRACTION: usize = 7;
    const G_TRACE_PLANE_NORMAL: usize = 8;
    const G_TRACE_ENT: usize = 9;
    const G_FLAGS: usize = 10;
    const G_SKIMMING_TIME: usize = 11;
    const G_LASTFLAGS: usize = 12;
    const G_JUMPVELOCITY: usize = 13;
    const G_SKIMMING: usize = 14;
    const G_TRACE_STARTSOLID: usize = 15;
    const G_STEPHEIGHT: usize = 16;
    const G_STEPONSLOPE: usize = 17;
    const G_STEPAIRSLOWDOWN: usize = 18;
    const G_CLIMB: usize = 19;
    const G_CLIMB_SPEED: usize = 20;
    const G_CROUCH: usize = 21;
    const G_V_FORWARD: usize = 22;
    const G_CLIMB_HEIGHT: usize = 23;
    const G_FRICTION: usize = 24;
    const G_TRACE_Q3SURFACEFLAGS: usize = 25;
    const G_SURF_LADDER: usize = 26;
    const G_LADDER_NORMAL: usize = 27;
    const G_VELOCITY_ROUNDING: usize = 28;
    const G_OVERBOUNCE: usize = 29;
    const G_ONGROUND_OR_SLICK: usize = 30;
    const G_BUTTON_JUMP: usize = 31;
    const G_OVERBOUNCE_SOUND: usize = 32;
    // Functions.
    const F_TRACEBOX: usize = 0;
    const F_IMPACT: usize = 1;
    const F_WASFREED: usize = 2;
    const F_GROUND_HOOK: usize = 3;
    const F_MAKEVECTORS: usize = 4;
    const F_CROSS: usize = 5;
    const F_SETORIGIN: usize = 6;
    const F_PLAYER_SOUND: usize = 7;
    // `FLAG_ONGROUND`, `FLAG_CLIMB`, `VM_SOLID_*`, `TRACE_MOVE_NORMAL`,
    // `CHAN_PLAYER`, `VOL_BASE`, `ATTN_NORM`: constants the program folds.
    const FLAG_ONGROUND: i32 = 512;
    const FLAG_CLIMB: i32 = 1048576;
    const SOLID_TRIGGER: f32 = 1.0;
    const SOLID_CORPSE: f32 = 5.0;
    const MOVE_NORMAL: f32 = 0.0;
    const CHAN_PLAYER: f32 = 7.0;
    const VOL_BASE: f32 = 0.7;
    const ATTN_NORM: f32 = 0.5;
    let truth = |x: f32| Vm::truth(x.to_bits());
    let me = |env: &RuleEnv| env.global(G_SELF);
    let field = |env: &RuleEnv, k: usize| env.field_vec(me(env), k);
    let velocity = |env: &RuleEnv| env.global_vec(G_VELOCITY);
    let flags = |env: &RuleEnv| env.global_float(G_FLAGS);
    let on_ground = |env: &RuleEnv| truth(bitand(env.global_float(G_FLAGS), FLAG_ONGROUND));
    let trace = |env: &mut RuleEnv, start: [f32; 3], mins: [f32; 3], maxs: [f32; 3], end: [f32; 3]| -> anyhow::Result<()> {
        env.call(F_TRACEBOX, &[vec3(start), vec3(mins), vec3(maxs), vec3(end), arg(MOVE_NORMAL), ent(me(env))])?;
        Ok(())
    };
    let traced = |env: &RuleEnv| (env.global_vec(G_TRACE_ENDPOS), env.global_float(G_TRACE_FRACTION), env.global_vec(G_TRACE_PLANE_NORMAL));

    let mut blocked_prev = 0.0f32;
    let mut prev_plane_normal = [0.0f32; 3];
    let frametime = env.global_float(G_FRAMETIME);
    let halfgrav = env.global_float(G_GRAVITY_FACTOR) * env.global_float(G_GRAVITY) * frametime * 0.5;
    let mut v = velocity(env);
    v[2] -= halfgrav;
    env.set_global_vec(G_VELOCITY, v);
    env.set_global_vec(G_SKIMMING_VELOCITY, v);
    let (mut bump, mut t) = (0.0f32, frametime);
    // `!= '0 0 0'`: either zero is zero, `NaN` differs.
    while bump < 8.0 && velocity(env).iter().any(|&c| c != 0.0) {
        let neworigin = add(field(env, ORIGIN)?, scale(velocity(env), t));
        let (o, mins, maxs) = (field(env, ORIGIN)?, field(env, MINS)?, field(env, MAXS)?);
        trace(env, o, mins, maxs, neworigin)?;
        let (mut trace1_endpos, mut trace1_fraction, mut trace1_plane_normal) = traced(env);
        if trace1_fraction < 1.0 {
            env.call(F_IMPACT, &[])?;
            let hit = env.global(G_TRACE_ENT);
            if Vm::truth(hit) {
                // Not solid any more after the impact: the same move again.
                let freed = Vm::truth(env.call(F_WASFREED, &[ent(hit)])?[0]);
                let solid = |env: &RuleEnv| env.field_float(env.global(G_TRACE_ENT), SOLID);
                if freed || solid(env)? <= SOLID_TRIGGER || solid(env)? == SOLID_CORPSE {
                    bump += 1.0;
                    continue;
                }
                if trace1_plane_normal[2] > 0.7 {
                    env.set_field(me(env), GROUNDENTITY, env.global(G_TRACE_ENT))?;
                    // Exact flags on the next frame; this one for the engine.
                    env.set_global_float(G_FLAGS, bitor(flags(env), FLAG_ONGROUND));
                    env.call(F_GROUND_HOOK, &[])?;
                }
            } else if truth(bitand(env.global_float(G_TRACE_Q3SURFACEFLAGS), env.global_float(G_SURF_LADDER) as i32)) {
                env.set_global_vec(G_LADDER_NORMAL, env.global_vec(G_TRACE_PLANE_NORMAL));
            }
            if env.global_true(G_SKIMMING_TIME)
                && !truth(bitand(env.global_float(G_LASTFLAGS), FLAG_ONGROUND))
                && trace1_plane_normal[2] > 0.7
                && velocity(env)[2] < -0.125 * env.global_float(G_JUMPVELOCITY)
            {
                if !env.global_true(G_SKIMMING) {
                    let v = velocity(env);
                    env.set_global_vec(G_SKIMMING_VELOCITY, sub(v, scale(trace1_plane_normal, dot(trace1_plane_normal, v))));
                }
                let left = env.global_float(G_SKIMMING_TIME) + t * (1.0 - env.global_float(G_TRACE_FRACTION));
                env.set_global_float(G_SKIMMING, left);
            }
            // A slope within 1/32 of a stair's riser, on the ground: the
            // riser.
            if trace1_plane_normal[2] > 0.0 && trace1_plane_normal[2] < 1.0 && on_ground(env) && field(env, MINS)?[2] + 0.03125 < field(env, MAXS)?[2] {
                let (o, mins, maxs) = (field(env, ORIGIN)?, field(env, MINS)?, field(env, MAXS)?);
                trace(env, o, add(mins, [0.0, 0.0, 0.03125]), maxs, neworigin)?;
                let (endpos, fraction, normal) = traced(env);
                if normal[2] == 0.0 && vlen(sub(trace1_endpos, endpos)) < 0.03125 {
                    (trace1_endpos, trace1_fraction, trace1_plane_normal) = (endpos, fraction, normal);
                }
            }
            // A wall or a step: the move goes on higher first.
            if trace1_plane_normal[2] < 0.01 && trace1_plane_normal[2] > -0.01 {
                t -= t * trace1_fraction;
                trace1_fraction = 0.0;
                let mut currentorigin2 = trace1_endpos;
                currentorigin2[2] += env.global_float(G_STEPHEIGHT);
                let mut neworigin2 = add(trace1_endpos, scale(velocity(env), t));
                neworigin2[2] = currentorigin2[2];
                let (mins, maxs) = (field(env, MINS)?, field(env, MAXS)?);
                trace(env, currentorigin2, mins, maxs, neworigin2)?;
                let (_, trace2_fraction, trace2_plane_normal) = traced(env);
                if !env.global_true(G_TRACE_STARTSOLID) {
                    if trace2_fraction > 0.0 {
                        // Then down from there.
                        let endpos = env.global_vec(G_TRACE_ENDPOS);
                        neworigin2 = endpos;
                        neworigin2[2] = trace1_endpos[2];
                        let (mins, maxs) = (field(env, MINS)?, field(env, MAXS)?);
                        trace(env, endpos, mins, maxs, neworigin2)?;
                        let normal = env.global_vec(G_TRACE_PLANE_NORMAL);
                        // A zero normal: sometimes the engine's.
                        if env.global_true(G_STEPONSLOPE) || normal[2] > 0.7 || normal == [0.0; 3] || on_ground(env) {
                            trace1_fraction = trace2_fraction;
                            trace1_plane_normal = trace2_plane_normal;
                            trace1_endpos = env.global_vec(G_TRACE_ENDPOS);
                            if !on_ground(env) {
                                let slow = 1.0 - env.global_float(G_TRACE_FRACTION) * env.global_float(G_STEPAIRSLOWDOWN);
                                env.set_global_vec(G_VELOCITY, scale(velocity(env), slow));
                            }
                        }
                    } else if env.global_true(G_CLIMB) && !on_ground(env) && velocity(env)[2] < env.global_float(G_CLIMB_SPEED) && !env.global_true(G_CROUCH) {
                        let angles = field(env, ANGLES)?;
                        env.call(F_MAKEVECTORS, &[vec3(angles)])?;
                        if dot(trace1_plane_normal, env.global_vec(G_V_FORWARD)) < -0.5 && dot(trace1_plane_normal, velocity(env)) < 0.0 {
                            currentorigin2 = trace1_endpos;
                            currentorigin2[2] += env.global_float(G_CLIMB_HEIGHT);
                            let (mins, maxs) = (field(env, MINS)?, field(env, MAXS)?);
                            trace(env, trace1_endpos, mins, maxs, currentorigin2)?;
                            if env.global_vec(G_TRACE_ENDPOS)[2] - trace1_endpos[2] > env.global_float(G_STEPHEIGHT) {
                                neworigin2 = sub(currentorigin2, scale(scale(trace1_plane_normal, field(env, MAXS)?[0]), 0.5));
                                let (cmins, cmaxs) = (field(env, CROUCH_MINS)?, field(env, CROUCH_MAXS)?);
                                trace(env, currentorigin2, cmins, cmaxs, neworigin2)?;
                                if env.global_float(G_TRACE_FRACTION) == 1.0 {
                                    currentorigin2 = env.global_vec(G_TRACE_ENDPOS);
                                    neworigin2[2] = trace1_endpos[2];
                                    let (mins, maxs) = (field(env, MINS)?, field(env, MAXS)?);
                                    trace(env, currentorigin2, mins, maxs, neworigin2)?;
                                    if env.global_vec(G_TRACE_PLANE_NORMAL)[2] > 0.7 {
                                        let mut v = velocity(env);
                                        v[2] = max(&[v[2], env.global_float(G_CLIMB_SPEED)]);
                                        env.set_global_vec(G_VELOCITY, v);
                                        let slow = |env: &RuleEnv| 1.0 - frametime * env.global_float(G_FRICTION);
                                        v[0] *= slow(env);
                                        v[1] *= slow(env);
                                        env.set_global_vec(G_VELOCITY, v);
                                        env.set_global_float(G_FLAGS, bitor(flags(env), FLAG_CLIMB));
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
        // Moved at all?
        if trace1_endpos == field(env, ORIGIN)? {
            if truth(blocked_prev) {
                if dot(prev_plane_normal, trace1_plane_normal) < 0.0 {
                    // Along the crease.
                    let crease = env.call(F_CROSS, &[vec3(prev_plane_normal), vec3(trace1_plane_normal)])?.map(f32::from_bits);
                    trace1_plane_normal = normalize(crease);
                    let v = velocity(env);
                    env.set_global_vec(G_VELOCITY, scale(trace1_plane_normal, dot(v, trace1_plane_normal)));
                    trace1_plane_normal = [0.0; 3];
                } else if prev_plane_normal == trace1_plane_normal {
                    // The same plane: a little bounce off it.
                    let f = dot(velocity(env), trace1_plane_normal);
                    if f < 0.001 && f > -0.001 {
                        let v = velocity(env);
                        env.set_global_vec(G_VELOCITY, add(v, scale(trace1_plane_normal, 0.0001 * vlen(v))));
                        trace1_plane_normal = [0.0; 3];
                    }
                }
            }
            blocked_prev += 1.0;
            prev_plane_normal = trace1_plane_normal;
        } else {
            env.call(F_SETORIGIN, &[ent(me(env)), vec3(trace1_endpos)])?;
            blocked_prev = 0.0;
        }
        // All the way?
        if trace1_fraction == 1.0 {
            break;
        }
        t -= t * trace1_fraction;
        let v = velocity(env);
        env.set_global_vec(G_VELOCITY, sub(v, scale(trace1_plane_normal, dot(v, trace1_plane_normal))));
        bump += 1.0;
    }
    if env.global_float(G_SKIMMING) > 0.0 {
        env.set_global_vec(G_VELOCITY, env.global_vec(G_SKIMMING_VELOCITY));
        let left = env.global_float(G_SKIMMING) - frametime;
        env.set_global_float(G_SKIMMING, if left < 0.0 { 0.0 } else { left });
    }
    let mut v = velocity(env);
    v[2] -= halfgrav;
    if env.global_true(G_VELOCITY_ROUNDING) {
        v = v.map(|c| (c + 0.5).floor());
    }
    env.set_global_vec(G_VELOCITY, v);
    let done = |env: &RuleEnv| Ok(Some([env.vm.globals[0]; 3]));
    if !env.global_true(G_OVERBOUNCE) || truth(bitand(flags(env), env.global_float(G_ONGROUND_OR_SLICK) as i32)) || env.global_true(G_BUTTON_JUMP) {
        return done(env);
    }
    // `0 - sv_jumpvelocity` as compiled.
    if velocity(env)[2] < 0.0 - env.global_float(G_JUMPVELOCITY) {
        let (o, mins, maxs) = (field(env, ORIGIN)?, field(env, MINS)?, field(env, MAXS)?);
        let end = sub(field(env, ORIGIN)?, [0.0, 0.0, 0.25]);
        trace(env, o, mins, maxs, end)?;
        let (_, fraction, normal) = traced(env);
        if fraction < 1.0 && fraction > 0.0 && dot(velocity(env), normal) < 0.0 && normal[2] > 0.7 {
            let v = velocity(env);
            let f = dot(v, normal);
            let reflected = sub(v, scale(scale(normal, f), 1.001));
            env.set_global_vec(G_VELOCITY, scale(normalize(reflected), vlen(v)));
            let sound = env.global(G_OVERBOUNCE_SOUND);
            if !env.vm.string(sound as i32).is_empty() {
                env.call(F_PLAYER_SOUND, &[ent(me(env)), arg(CHAN_PLAYER), [sound, 0, 0], arg(VOL_BASE), arg(ATTN_NORM)])?;
            }
        }
    }
    done(env)
}

/// `physics_player_touch_wall` (`client-server/physics.qc`): the normal of
/// a wall `self` can jump off (`g_walljump`), or `'0 0 0'`. Traces 10
/// units out with the box raised by `sv_stepheight` (not hitting
/// players): ahead along the horizontal speed first, if any, then east,
/// west, north and south. A wall is nearly vertical (normal below 0.2
/// upward), not `NOIMPACT`, and when the last wall jump is recent
/// (`lastwj`) far enough from its plane (`g_walljump_other_plane_cos`).
/// Switched by `sv_rust_physics_jump`, with the next three.
pub(super) const PHYSICS_PLAYER_TOUCH_WALL: Rule = Rule {
    function: "physics_player_touch_wall",
    cvar: "sv_rust_physics_jump",
    code: 0x1d8539430984fa03,
    parms: &[],
    returns: 3,
    fields: &["origin", "mins", "maxs", "lastwj", "lastwjplane"],
    globals: &[
        "self",
        "sv_stepheight",
        "physics_velocity",
        "trace_fraction",
        "trace_plane_normal",
        "trace_dphitq3surfaceflags",
        "Q3SURFACEFLAG_NOIMPACT",
        "g_walljump_other_plane_cos",
    ],
    calls: &["vm_tracebox"],
    strings: &[],
    run: RuleRun::Acts(physics_player_touch_wall),
};

/// `vector(void)`.
fn physics_player_touch_wall(env: &mut RuleEnv, _: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    const ORIGIN: usize = 0;
    const MINS: usize = 1;
    const MAXS: usize = 2;
    const LASTWJ: usize = 3;
    const LASTWJPLANE: usize = 4;
    const G_SELF: usize = 0;
    const G_STEPHEIGHT: usize = 1;
    const G_VELOCITY: usize = 2;
    const G_TRACE_FRACTION: usize = 3;
    const G_TRACE_PLANE_NORMAL: usize = 4;
    const G_TRACE_Q3SURFACEFLAGS: usize = 5;
    const G_SURF_NOIMPACT: usize = 6;
    const G_OTHER_PLANE_COS: usize = 7;
    const F_TRACEBOX: usize = 0;
    const MOVE_NOMONSTERS: f32 = 1.0;
    let max_normal = 0.2f32;
    let me = env.global(G_SELF);
    let start = env.field_vec(me, ORIGIN)?;
    let mut mins = env.field_vec(me, MINS)?;
    mins[2] += env.global_float(G_STEPHEIGHT);
    let v = env.global_vec(G_VELOCITY);
    let ahead = (Vm::truth(v[0].to_bits()) || Vm::truth(v[1].to_bits())).then(|| add(start, scale(normalize(sub(v, scale([0.0, 0.0, 1.0], v[2]))), 10.0)));
    let around = [[10.0, 0.0, 0.0], [-10.0, 0.0, 0.0], [0.0, 10.0, 0.0], [0.0, -10.0, 0.0]].map(|d| add(start, d));
    for end in ahead.into_iter().chain(around) {
        let maxs = env.field_vec(me, MAXS)?;
        env.call(F_TRACEBOX, &[vec3(start), vec3(mins), vec3(maxs), vec3(end), arg(MOVE_NOMONSTERS), ent(me)])?;
        let normal = env.global_vec(G_TRACE_PLANE_NORMAL);
        if env.global_float(G_TRACE_FRACTION) < 1.0
            && normal[2] < max_normal
            && !Vm::truth(bitand(env.global_float(G_TRACE_Q3SURFACEFLAGS), env.global_float(G_SURF_NOIMPACT) as i32).to_bits())
            && (env.field_float(me, LASTWJ)? <= 0.0 || dot(env.field_vec(me, LASTWJPLANE)?, normal) <= env.global_float(G_OTHER_PLANE_COS))
        {
            return Ok(Some(vec3(normal)));
        }
    }
    Ok(Some(vec3([0.0; 3])))
}

/// `physics_player_jump` (`client-server/physics.qc`), `self` holding
/// jump: nothing swimming, unable to jump (`physics_cantjump`) or neither
/// walking kind of move. In the air: a wall jump off a wall near
/// (`g_walljump*`, its smoke and sound), then a double jump
/// (`g_doublejump`, once until the ground, only after letting go of jump
/// and going up at less than half a jump). On the ground (a slick one
/// with `g_slicksurfaces_allowjump`), only after letting go of jump
/// unless `sv_pogostick`: CPMA's quick double jump
/// (`g_cpmdoublejump`, 1.3704 jumps), a jump not lowering the speed up
/// (`g_jumpvelocity_nodecrease`, `g_jumpvelocity_noincrease`), or one
/// added to it; the jump mods of the plugins apply. It leaves the
/// ground, and `physics_on_jump_hook` animates it.
pub(super) const PHYSICS_PLAYER_JUMP: Rule = Rule {
    function: "physics_player_jump",
    cvar: "sv_rust_physics_jump",
    code: 0x222ac40bb3bef3c8,
    parms: &[],
    returns: 0,
    fields: &["lastwj", "lastwjplane", "oldvelocity", "origin", "playersound_jump"],
    globals: &[
        "self",
        "physics_waterlevel",
        "physics_cantjump",
        "physics_movetype",
        "g_walljump",
        "physics_flags",
        "g_doublejump",
        "FLAG_ONGROUND_OR_SLICK",
        "g_slicksurfaces_allowjump",
        "sv_pogostick",
        "g_cpmdoublejump",
        "physics_cpmdoublejump_time",
        "g_doublejump_nopogostick",
        "physics_groundvelocity_dotproduct",
        "sv_jumpvelocity",
        "physics_velocity",
        "g_jumpvelocity_nodecrease",
        "g_jumpvelocity_noincrease",
        "g_doublejump_speed",
        "g_walljump_delay_other_plane",
        "g_walljump_delay",
        "g_walljump_other_plane_cos",
        "g_walljump_velocity_reflection",
        "g_walljump_force",
        "g_walljump_velocity_xy_factor",
        "g_walljump_velocity_z_factor",
        "physics_crouch",
        "trace_endpos",
        "g_walljump_smokeparticle_num",
    ],
    calls: &[
        "physics_on_jump_hook",
        "physics_jump_velocity_mod",
        "particleeffectnum",
        "pointparticles",
        "sound_random_by_str",
        "player_sound",
        "physics_player_touch_wall",
    ],
    strings: &["smoke_ring"],
    run: RuleRun::Acts(physics_player_jump),
};

/// `void(void)`.
fn physics_player_jump(env: &mut RuleEnv, _: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    // Fields.
    const LASTWJ: usize = 0;
    const LASTWJPLANE: usize = 1;
    const OLDVELOCITY: usize = 2;
    const ORIGIN: usize = 3;
    const PLAYERSOUND_JUMP: usize = 4;
    // Globals.
    const G_SELF: usize = 0;
    const G_WATERLEVEL: usize = 1;
    const G_CANTJUMP: usize = 2;
    const G_MOVETYPE: usize = 3;
    const G_WALLJUMP: usize = 4;
    const G_FLAGS: usize = 5;
    const G_DOUBLEJUMP: usize = 6;
    const G_ONGROUND_OR_SLICK: usize = 7;
    const G_SLICK_ALLOWJUMP: usize = 8;
    const G_POGOSTICK: usize = 9;
    const G_CPMDOUBLEJUMP: usize = 10;
    const G_CPMDOUBLEJUMP_TIME: usize = 11;
    const G_DOUBLEJUMP_NOPOGOSTICK: usize = 12;
    const G_GROUND_DOT: usize = 13;
    const G_JUMPVELOCITY: usize = 14;
    const G_VELOCITY: usize = 15;
    const G_NODECREASE: usize = 16;
    const G_NOINCREASE: usize = 17;
    const G_DOUBLEJUMP_SPEED: usize = 18;
    const G_WJ_DELAY_OTHER_PLANE: usize = 19;
    const G_WJ_DELAY: usize = 20;
    const G_WJ_OTHER_PLANE_COS: usize = 21;
    const G_WJ_REFLECTION: usize = 22;
    const G_WJ_FORCE: usize = 23;
    const G_WJ_XY_FACTOR: usize = 24;
    const G_WJ_Z_FACTOR: usize = 25;
    const G_CROUCH: usize = 26;
    const G_TRACE_ENDPOS: usize = 27;
    const G_WJ_SMOKE_NUM: usize = 28;
    // Functions.
    const F_ON_JUMP_HOOK: usize = 0;
    const F_JUMP_VELOCITY_MOD: usize = 1;
    const F_PARTICLEEFFECTNUM: usize = 2;
    const F_POINTPARTICLES: usize = 3;
    const F_SOUND_RANDOM_BY_STR: usize = 4;
    const F_PLAYER_SOUND: usize = 5;
    const F_TOUCH_WALL: usize = 6;
    const S_SMOKE_RING: usize = 0;
    // `VM_WATERLEVEL_SWIMMING`, `VM_MOVETYPE_*`, `FLAG_*`, `CHAN_PLAYER`,
    // `VOL_BASE`, `ATTN_NORM`: constants the program folds.
    const WATERLEVEL_SWIMMING: f32 = 2.0;
    const MOVETYPE_WALK: f32 = 3.0;
    const MOVETYPE_QCWALK: f32 = 128.0;
    const FLAG_ONGROUND: i32 = 512;
    const FLAG_JUMPRELEASED: i32 = 4096;
    const FLAG_SLICK: i32 = 524288;
    const FLAG_DOUBLEJUMP: i32 = 2097152;
    const CHAN_PLAYER: f32 = 7.0;
    const VOL_BASE: f32 = 0.7;
    const ATTN_NORM: f32 = 0.5;
    let truth = |x: f32| Vm::truth(x.to_bits());
    let done = |env: &RuleEnv| Ok(Some([env.vm.globals[0]; 3]));
    let me = |env: &RuleEnv| env.global(G_SELF);
    let flags = |env: &RuleEnv| env.global_float(G_FLAGS);
    let has = |env: &RuleEnv, bits: i32| truth(bitand(env.global_float(G_FLAGS), bits));
    let velocity = |env: &RuleEnv| env.global_vec(G_VELOCITY);
    let set_z = |env: &mut RuleEnv, z: f32| {
        let mut v = env.global_vec(G_VELOCITY);
        v[2] = z;
        env.set_global_vec(G_VELOCITY, v);
    };
    // The jump's smoke at `at` towards `dir`, and its sound.
    let smoke_and_sound = |env: &mut RuleEnv, at: [f32; 3], dir: [f32; 3], count: f32| -> anyhow::Result<()> {
        let effect = env.call(F_PARTICLEEFFECTNUM, &[env.string(S_SMOKE_RING)])?;
        env.call(F_POINTPARTICLES, &[[effect[0], 0, 0], vec3(at), vec3(dir), arg(count)])?;
        let sounds = env.field(me(env), PLAYERSOUND_JUMP)?;
        let sound = env.call(F_SOUND_RANDOM_BY_STR, &[[sounds, 0, 0]])?;
        env.call(F_PLAYER_SOUND, &[ent(me(env)), arg(CHAN_PLAYER), [sound[0], 0, 0], arg(VOL_BASE), arg(ATTN_NORM)])?;
        Ok(())
    };

    if env.global_float(G_WATERLEVEL) >= WATERLEVEL_SWIMMING || env.global_true(G_CANTJUMP) {
        return done(env);
    }
    let movetype = env.global_float(G_MOVETYPE);
    if movetype != MOVETYPE_WALK && movetype != MOVETYPE_QCWALK {
        return done(env);
    }
    if env.global_true(G_WALLJUMP) && !has(env, FLAG_ONGROUND) {
        let lastwj = env.field_float(me(env), LASTWJ)?;
        let other = env.global_float(G_WJ_DELAY_OTHER_PLANE);
        let latest = if truth(other) { env.global_float(G_WJ_DELAY) - other } else { 0.0 };
        if lastwj <= latest {
            let plane = env.call(F_TOUCH_WALL, &[])?.map(f32::from_bits);
            // `!= '0 0 0'`: either zero is zero, `NaN` differs.
            if plane.iter().any(|&c| c != 0.0)
                && (env.field_float(me(env), LASTWJ)? <= 0.0 || dot(env.field_vec(me(env), LASTWJPLANE)?, plane) <= env.global_float(G_WJ_OTHER_PLANE_COS))
            {
                env.set_field_float(me(env), LASTWJ, env.global_float(G_WJ_DELAY))?;
                env.set_field_vec(me(env), LASTWJPLANE, plane)?;
                let v = velocity(env);
                let mut v = sub(v, scale(scale(plane, dot(v, plane)), env.global_float(G_WJ_REFLECTION)));
                let (force, xy) = (env.global_float(G_WJ_FORCE), env.global_float(G_WJ_XY_FACTOR));
                v[0] = qdiv(v[0] + plane[0] * force, xy);
                v[1] = qdiv(v[1] + plane[1] * force, xy);
                v[2] = env.global_float(G_JUMPVELOCITY) * env.global_float(G_WJ_Z_FACTOR);
                if env.global_true(G_CROUCH) {
                    v[2] *= -1.0;
                }
                env.set_global_vec(G_VELOCITY, v);
                let (at, count) = (env.global_vec(G_TRACE_ENDPOS), env.global_float(G_WJ_SMOKE_NUM));
                smoke_and_sound(env, at, plane, count)?;
            }
        }
    }
    if env.global_true(G_DOUBLEJUMP)
        && !has(env, FLAG_DOUBLEJUMP)
        && has(env, FLAG_JUMPRELEASED)
        && !has(env, FLAG_ONGROUND)
        && velocity(env)[2] < env.global_float(G_JUMPVELOCITY) * 0.5
    {
        env.set_global_float(G_FLAGS, bitor(flags(env), FLAG_DOUBLEJUMP));
        set_z(env, env.global_float(G_DOUBLEJUMP_SPEED));
        let mut old = env.field_vec(me(env), OLDVELOCITY)?;
        old[2] = velocity(env)[2];
        env.set_field_vec(me(env), OLDVELOCITY, old)?;
        let at = env.field_vec(me(env), ORIGIN)?;
        smoke_and_sound(env, at, [0.0, 0.0, 1.0], 10.0)?;
    }
    if !has(env, env.global_float(G_ONGROUND_OR_SLICK) as i32)
        || (has(env, FLAG_SLICK) && !env.global_true(G_SLICK_ALLOWJUMP))
        || (!env.global_true(G_POGOSTICK) && !has(env, FLAG_JUMPRELEASED))
    {
        return done(env);
    }
    let jumpvelocity = |env: &RuleEnv| env.global_float(G_JUMPVELOCITY);
    let mod_ = |env: &mut RuleEnv| -> anyhow::Result<f32> { Ok(f32::from_bits(env.call(F_JUMP_VELOCITY_MOD, &[])?[0])) };
    if env.global_true(G_CPMDOUBLEJUMP)
        && env.global_float(G_CPMDOUBLEJUMP_TIME) > 0.0
        && (!env.global_true(G_DOUBLEJUMP_NOPOGOSTICK) || has(env, FLAG_JUMPRELEASED))
    {
        let f = jumpvelocity(env) * 1.3704;
        let z = velocity(env)[2];
        set_z(env, if env.global_float(G_GROUND_DOT) > 0.0 { max(&[f, z]) } else { max(&[f, z + f]) });
    } else if env.global_true(G_NODECREASE) {
        let f = jumpvelocity(env) * mod_(env)?;
        let z = velocity(env)[2];
        if env.global_true(G_NOINCREASE) {
            set_z(env, f);
        } else {
            set_z(env, max(&[f, if env.global_float(G_GROUND_DOT) <= 0.0 { z + f } else { z }]));
        }
    } else {
        let f = jumpvelocity(env) * mod_(env)?;
        set_z(env, velocity(env)[2] + f);
    }
    env.set_global_float(G_CPMDOUBLEJUMP_TIME, 0.4);
    let mask = -1.0 - env.global_float(G_ONGROUND_OR_SLICK);
    env.set_global_float(G_FLAGS, bitand(flags(env), mask as i32));
    env.set_global_float(G_FLAGS, bitand(flags(env), !FLAG_JUMPRELEASED));
    env.call(F_ON_JUMP_HOOK, &[])?;
    done(env)
}

/// `physics_check_water_jump` (`client-server/physics.qc`), swimming:
/// a wall 24 units ahead at the waist (a 2-unit box, not hitting
/// players) and none at the eyes (the top of the box) makes `self` jump
/// out of the water at `sv_waterjumpvelocity`, pushed against the wall
/// (`movedir`) for up to 2 s (`physics_teleport_time`), its jump button
/// to be let go first.
pub(super) const PHYSICS_CHECK_WATER_JUMP: Rule = Rule {
    function: "physics_check_water_jump",
    cvar: "sv_rust_physics_jump",
    code: 0x8d258929f249376a,
    parms: &[],
    returns: 0,
    fields: &["angles", "origin", "mins", "maxs", "movedir"],
    globals: &["self", "v_forward", "trace_fraction", "trace_plane_normal", "physics_flags", "physics_velocity", "sv_waterjumpvelocity", "physics_teleport_time"],
    calls: &["makevectors", "vm_tracebox", "vm_traceline", "physics_check_water_jump_hook"],
    strings: &[],
    run: RuleRun::Acts(physics_check_water_jump),
};

/// `void(void)`.
fn physics_check_water_jump(env: &mut RuleEnv, _: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    const ANGLES: usize = 0;
    const ORIGIN: usize = 1;
    const MINS: usize = 2;
    const MAXS: usize = 3;
    const MOVEDIR: usize = 4;
    const G_SELF: usize = 0;
    const G_V_FORWARD: usize = 1;
    const G_TRACE_FRACTION: usize = 2;
    const G_TRACE_PLANE_NORMAL: usize = 3;
    const G_FLAGS: usize = 4;
    const G_VELOCITY: usize = 5;
    const G_WATERJUMPVELOCITY: usize = 6;
    const G_TELEPORT_TIME: usize = 7;
    const F_MAKEVECTORS: usize = 0;
    const F_TRACEBOX: usize = 1;
    const F_TRACELINE: usize = 2;
    const F_HOOK: usize = 3;
    // `TRUE` (no monsters), `FLAG_WATERJUMP`, `FLAG_JUMPRELEASED`.
    const NOMONSTERS: f32 = 1.0;
    const FLAG_WATERJUMP: i32 = 2048;
    const FLAG_JUMPRELEASED: i32 = 4096;
    let done = |env: &RuleEnv| Ok(Some([env.vm.globals[0]; 3]));
    let me = env.global(G_SELF);
    let angles = env.field_vec(me, ANGLES)?;
    env.call(F_MAKEVECTORS, &[vec3(angles)])?;
    let mut start = env.field_vec(me, ORIGIN)?;
    start[2] += (env.field_vec(me, MINS)?[2] + env.field_vec(me, MAXS)?[2]) * 0.5;
    let mut forward = env.global_vec(G_V_FORWARD);
    forward[2] = 0.0;
    // The QuakeC normalizes it and drops the result.
    env.set_global_vec(G_V_FORWARD, forward);
    let end = add(start, scale(forward, 24.0));
    env.call(F_TRACEBOX, &[vec3(start), vec3([-1.0; 3]), vec3([1.0; 3]), vec3(end), arg(NOMONSTERS), ent(me)])?;
    if env.global_float(G_TRACE_FRACTION) < 1.0 {
        start[2] = env.field_vec(me, ORIGIN)?[2] + env.field_vec(me, MAXS)?[2];
        let end = add(start, scale(env.global_vec(G_V_FORWARD), 24.0));
        env.set_field_vec(me, MOVEDIR, scale(env.global_vec(G_TRACE_PLANE_NORMAL), -50.0))?;
        env.call(F_TRACELINE, &[vec3(start), vec3(end), arg(NOMONSTERS), ent(me)])?;
        if env.global_float(G_TRACE_FRACTION) == 1.0 {
            env.set_global_float(G_FLAGS, bitor(env.global_float(G_FLAGS), FLAG_WATERJUMP));
            let mut v = env.global_vec(G_VELOCITY);
            v[2] = env.global_float(G_WATERJUMPVELOCITY);
            env.set_global_vec(G_VELOCITY, v);
            env.set_global_float(G_FLAGS, bitand(env.global_float(G_FLAGS), !FLAG_JUMPRELEASED));
            env.set_global_float(G_TELEPORT_TIME, 2.0);
            env.call(F_HOOK, &[])?;
        }
    }
    done(env)
}

/// `physics_check_ladder_surface` (`client-server/physics.qc`): whether
/// `self`, alive, still touches the ladder surface it last hit (a trace
/// of the world only, by `physics_ladder_normal` into it), keeping that
/// surface's normal; otherwise the normal is cleared.
pub(super) const PHYSICS_CHECK_LADDER_SURFACE: Rule = Rule {
    function: "physics_check_ladder_surface",
    cvar: "sv_rust_physics_jump",
    code: 0xe1b79ad5b427156c,
    parms: &[],
    returns: 1,
    fields: &["origin", "mins", "maxs"],
    globals: &["self", "physics_deadflag", "physics_ladder_normal", "trace_fraction", "trace_dphitq3surfaceflags", "Q3SURFACEFLAG_LADDER", "trace_plane_normal"],
    calls: &["vm_tracebox"],
    strings: &[],
    run: RuleRun::Acts(physics_check_ladder_surface),
};

/// `float(void)`.
fn physics_check_ladder_surface(env: &mut RuleEnv, _: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    const ORIGIN: usize = 0;
    const MINS: usize = 1;
    const MAXS: usize = 2;
    const G_SELF: usize = 0;
    const G_DEADFLAG: usize = 1;
    const G_LADDER_NORMAL: usize = 2;
    const G_TRACE_FRACTION: usize = 3;
    const G_TRACE_Q3SURFACEFLAGS: usize = 4;
    const G_SURF_LADDER: usize = 5;
    const G_TRACE_PLANE_NORMAL: usize = 6;
    const F_TRACEBOX: usize = 0;
    const MOVE_WORLDONLY: f32 = 3.0;
    if !env.global_true(G_DEADFLAG) {
        let me = env.global(G_SELF);
        let (o, mins, maxs) = (env.field_vec(me, ORIGIN)?, env.field_vec(me, MINS)?, env.field_vec(me, MAXS)?);
        let end = sub(env.field_vec(me, ORIGIN)?, env.global_vec(G_LADDER_NORMAL));
        env.call(F_TRACEBOX, &[vec3(o), vec3(mins), vec3(maxs), vec3(end), arg(MOVE_WORLDONLY), ent(me)])?;
        if env.global_float(G_TRACE_FRACTION) < 1.0 && Vm::truth(bitand(env.global_float(G_TRACE_Q3SURFACEFLAGS), env.global_float(G_SURF_LADDER) as i32).to_bits()) {
            env.set_global_vec(G_LADDER_NORMAL, env.global_vec(G_TRACE_PLANE_NORMAL));
            return Ok(float(1.0));
        }
    }
    env.set_global_vec(G_LADDER_NORMAL, [0.0; 3]);
    Ok(float(0.0))
}

/// `physics_impact` (`client-server/physics.qc`): what `self`'s move hit
/// (`trace_ent`) is touched. `self` takes `physics_velocity` and its own
/// `touch` runs first (`other` the entity hit); then the entity's
/// `touch` runs with `other` the mover, seeing the mover's speed before
/// the clip while skimming (`physics_skimming_velocity`), the trace's
/// contents and surface flags cleared and its normal turned towards the
/// mover. A speed the touch changed becomes the move's own (and its
/// skimming speed). `other`, `trace_ent`, `trace_fraction` and
/// `trace_plane_normal` are put back for the move; `self` after the
/// first touch too. Switched by `sv_rust_physics_impact`.
pub(super) const PHYSICS_IMPACT: Rule = Rule {
    function: "physics_impact",
    cvar: "sv_rust_physics_impact",
    code: 0x4043d2035f3184f2,
    parms: &[],
    returns: 0,
    fields: &["velocity", "touch"],
    globals: &[
        "self",
        "other",
        "trace_ent",
        "trace_fraction",
        "trace_plane_normal",
        "physics_velocity",
        "physics_skimming",
        "physics_skimming_velocity",
        "trace_dpstartcontents",
        "trace_dphitcontents",
        "trace_dphitq3surfaceflags",
    ],
    calls: &[],
    strings: &[],
    run: RuleRun::Acts(physics_impact),
};

/// `void(void)`.
fn physics_impact(env: &mut RuleEnv, _: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    const VELOCITY: usize = 0;
    const TOUCH: usize = 1;
    const G_SELF: usize = 0;
    const G_OTHER: usize = 1;
    const G_TRACE_ENT: usize = 2;
    const G_TRACE_FRACTION: usize = 3;
    const G_TRACE_PLANE_NORMAL: usize = 4;
    const G_VELOCITY: usize = 5;
    const G_SKIMMING: usize = 6;
    const G_SKIMMING_VELOCITY: usize = 7;
    const G_STARTCONTENTS: usize = 8;
    const G_HITCONTENTS: usize = 9;
    const G_Q3SURFACEFLAGS: usize = 10;
    let done = Ok(Some([env.vm.globals[0]; 3]));
    if !Vm::truth(env.global(G_TRACE_ENT)) {
        return done;
    }
    env.set_field_vec(env.global(G_SELF), VELOCITY, env.global_vec(G_VELOCITY))?;
    let touch = env.field(env.global(G_SELF), TOUCH)?;
    if Vm::truth(touch) {
        let (oldother, oldself) = (env.global(G_OTHER), env.global(G_SELF));
        env.set_global(G_OTHER, env.global(G_TRACE_ENT));
        env.call_function(touch as usize, &[])?;
        env.set_global(G_OTHER, oldother);
        env.set_global(G_SELF, oldself);
    }
    // The touch may have traced: `trace_ent` as it left it.
    if !Vm::truth(env.field(env.global(G_TRACE_ENT), TOUCH)?) {
        return done;
    }
    let oldself = env.global(G_SELF);
    let oldtrace_ent = env.global(G_TRACE_ENT);
    let oldtrace_fraction = env.global(G_TRACE_FRACTION);
    let oldother = env.global(G_OTHER);
    let old_normal = env.global_vec(G_TRACE_PLANE_NORMAL);
    let velocity = if env.global_float(G_SKIMMING) > 0.0 { G_SKIMMING_VELOCITY } else { G_VELOCITY };
    env.set_field_vec(oldself, VELOCITY, env.global_vec(velocity))?;
    env.set_global(G_SELF, oldtrace_ent);
    env.set_global_float(G_STARTCONTENTS, 0.0);
    env.set_global_float(G_HITCONTENTS, 0.0);
    env.set_global_float(G_Q3SURFACEFLAGS, 0.0);
    // `-v` compiles to `'0 0 0' - v`: a 0 stays +0.
    env.set_global_vec(G_TRACE_PLANE_NORMAL, old_normal.map(|c| 0.0 - c));
    env.set_global(G_OTHER, oldself);
    let touch = env.field(env.global(G_SELF), TOUCH)?;
    env.call_function(touch as usize, &[])?;
    env.set_global(G_SELF, oldself);
    let after = env.field_vec(oldself, VELOCITY)?;
    if env.global_vec(G_VELOCITY) != after {
        env.set_global_vec(G_VELOCITY, after);
        env.set_global_vec(G_SKIMMING_VELOCITY, after);
    }
    env.set_global(G_OTHER, oldother);
    env.set_global_vec(G_TRACE_PLANE_NORMAL, old_normal);
    env.set_global(G_TRACE_ENT, oldtrace_ent);
    env.set_global(G_TRACE_FRACTION, oldtrace_fraction);
    done
}

/// `push_touch` (`server/push.qc`): a pusher (`self`, a player or a
/// solid entity moving into `other`) shoves what it touches. Its speed
/// is scaled by `other.pushfactor` over twice its own (at most 1) less
/// what `other` already moves away along it; nothing happens when
/// neither moves towards the other through the plane hit, when both are
/// triggers, or when the factor is 0 and `other` cannot be hurt.
/// Landing on top (`trace_plane_normal` straight up) only pushes down
/// and uses `g_push_trampledamage*`, otherwise `g_push_damage*`: above
/// the damage speed (divided by the unclamped factor) and with damage
/// set, `other` takes damage in proportion (`DEATH_FALL`, by the
/// pusher's owner when a player owns it) instead of the push. Switched
/// by `sv_rust_push_touch`.
pub(super) const PUSH_TOUCH: Rule = Rule {
    function: "push_touch",
    cvar: "sv_rust_push_touch",
    code: 0x2a464796b431788a,
    parms: &[],
    returns: 0,
    fields: &["pushfactor", "takedamage", "solid", "velocity", "owner", "classname", "origin"],
    globals: &[
        "self",
        "other",
        "trace_plane_normal",
        "g_push_trampledamage",
        "g_push_trampledamage_speed",
        "g_push_damage",
        "g_push_damage_speed",
    ],
    calls: &["damage"],
    strings: &[],
    run: RuleRun::Acts(push_touch),
};

/// `void(void)`.
fn push_touch(env: &mut RuleEnv, _: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    const PUSHFACTOR: usize = 0;
    const TAKEDAMAGE: usize = 1;
    const SOLID: usize = 2;
    const VELOCITY: usize = 3;
    const OWNER: usize = 4;
    const CLASSNAME: usize = 5;
    const ORIGIN: usize = 6;
    const G_SELF: usize = 0;
    const G_OTHER: usize = 1;
    const G_NORMAL: usize = 2;
    const G_TRAMPLEDAMAGE: usize = 3;
    const G_TRAMPLEDAMAGE_SPEED: usize = 4;
    const G_DAMAGE: usize = 5;
    const G_DAMAGE_SPEED: usize = 6;
    const F_DAMAGE: usize = 0;
    /// `VM_SOLID_TRIGGER`, `DEATH_FALL`.
    const SOLID_TRIGGER: f32 = 1.0;
    const DEATH_FALL: f32 = 10000.0;
    let done = Ok(Some([env.vm.globals[0]; 3]));
    let (me, other) = (env.global(G_SELF), env.global(G_OTHER));
    if !Vm::truth(other) {
        return done;
    }
    let pushfactor_nomin = env.field_float(other, PUSHFACTOR)? * qdiv(0.5, env.field_float(me, PUSHFACTOR)?);
    let pushfactor = min(&[1.0, pushfactor_nomin]);
    if !(pushfactor > 0.0) && !env.field_true(other, TAKEDAMAGE)? {
        return done;
    }
    if env.field_float(me, SOLID)? == SOLID_TRIGGER && env.field_float(other, SOLID)? == SOLID_TRIGGER {
        return done;
    }
    let normal = env.global_vec(G_NORMAL);
    let velocity_norm = normalize(env.field_vec(me, VELOCITY)?);
    if dot(velocity_norm, normal) >= 0.0 {
        return done;
    }
    let along = max(&[0.0, dot(velocity_norm, env.field_vec(other, VELOCITY)?)]);
    let mut push_velocity = sub(scale(env.field_vec(me, VELOCITY)?, pushfactor), scale(velocity_norm, along));
    if dot(normalize(push_velocity), normal) >= 0.0 {
        return done;
    }
    let (damage, damage_speed) = if normal == [0.0, 0.0, 1.0] {
        push_velocity[0] = 0.0;
        push_velocity[1] = 0.0;
        (env.global_float(G_TRAMPLEDAMAGE), env.global_float(G_TRAMPLEDAMAGE_SPEED))
    } else {
        (env.global_float(G_DAMAGE), env.global_float(G_DAMAGE_SPEED))
    };
    let push_speed = vlen(push_velocity);
    if push_speed > damage_speed && damage > 0.0 && env.field_true(other, TAKEDAMAGE)? {
        let owner = env.field(me, OWNER)?;
        let attacker = if env.field_is(owner, CLASSNAME, b"player")? { owner } else { me };
        let amount = damage * qdiv(push_speed, qdiv(damage_speed, pushfactor_nomin));
        let origin = env.field_vector(other, ORIGIN)?;
        env.call(F_DAMAGE, &[ent(other), ent(me), ent(attacker), arg(amount), arg(DEATH_FALL), origin, vec3(push_velocity)])?;
    } else {
        let v = add(env.field_vec(other, VELOCITY)?, push_velocity);
        env.set_field_vec(other, VELOCITY, v)?;
    }
    done
}

/// `math_boxes_overlap` (`client-server/math.qc`): whether the box from
/// `m1` to `m2` meets the one from `m3` to `m4` (touching counts), 1 or
/// 0. Switched by `sv_rust_boxes_overlap`.
pub(super) const MATH_BOXES_OVERLAP: Rule = Rule {
    function: "math_boxes_overlap",
    cvar: "sv_rust_boxes_overlap",
    code: 0x84fd8be973d55389,
    parms: &[3, 3, 3, 3],
    returns: 1,
    fields: &[],
    globals: &[],
    calls: &[],
    strings: &[],
    run: RuleRun::Acts(math_boxes_overlap),
};

/// `float(vector m1, vector m2, vector m3, vector m4)`.
fn math_boxes_overlap(_: &mut RuleEnv, args: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    let [m1, m2, m3, m4] = [0, 1, 2, 3].map(|k| args[k].map(f32::from_bits));
    let hit = (0..3).all(|i| m2[i] >= m3[i] && m1[i] <= m4[i]);
    Ok(float(if hit { 1.0 } else { 0.0 }))
}

/// `physics_is_flying` (`server/physics.qc`): 1 when `e` is neither on
/// the ground nor on a slick floor (`FLAG_ONGROUND_OR_SLICK`) nor in
/// water, else 0. Switched by `sv_rust_physics_is_flying`.
pub(super) const PHYSICS_IS_FLYING: Rule = Rule {
    function: "physics_is_flying",
    cvar: "sv_rust_physics_is_flying",
    code: 0xda5d7099be85f84f,
    parms: &[1],
    returns: 1,
    fields: &["flags", "waterlevel"],
    globals: &["FLAG_ONGROUND_OR_SLICK"],
    calls: &[],
    strings: &[],
    run: RuleRun::Acts(physics_is_flying),
};

/// `float(entity e)`.
fn physics_is_flying(env: &mut RuleEnv, args: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    const FLAGS: usize = 0;
    const WATERLEVEL: usize = 1;
    const G_ONGROUND_OR_SLICK: usize = 0;
    let e = args[0][0];
    if bitand(env.field_float(e, FLAGS)?, env.global_float(G_ONGROUND_OR_SLICK) as i32) != 0.0 {
        return Ok(float(0.0));
    }
    if env.field_true(e, WATERLEVEL)? {
        return Ok(float(0.0));
    }
    Ok(float(1.0))
}

/// `physics_abilities_start` (`server/physics.qc`): a player whose
/// physics profile (`self.player_physic`) has `abilities` gets them for
/// its move: `g_dodging` from bit 2, `g_walljump` from bit 1,
/// `g_doublejump` and (as in the QuakeC) `g_climb` from bit 4, the
/// settings saved for `physics_abilities_end`. Switched by
/// `sv_rust_physics_abilities`.
pub(super) const PHYSICS_ABILITIES_START: Rule = Rule {
    function: "physics_abilities_start",
    cvar: "sv_rust_physics_abilities",
    code: 0xe34eb8e353363716,
    parms: &[],
    returns: 0,
    fields: &["player_physic", "abilities"],
    globals: &[
        "self",
        "g_dodging",
        "g_walljump",
        "g_doublejump",
        "g_climb",
        "physics_abilities_dodging_save",
        "physics_abilities_walljump_save",
        "physics_abilities_doublejump_save",
        "physics_abilities_climb_save",
        "physics_abilities_saved",
    ],
    calls: &[],
    strings: &[],
    run: RuleRun::Acts(physics_abilities_start),
};

/// The settings [`PHYSICS_ABILITIES_START`] and [`PHYSICS_ABILITIES_END`]
/// swap, by their place in `globals`, then each one's save.
const ABILITY_SETTINGS: [(usize, usize); 4] = [(1, 5), (2, 6), (3, 7), (4, 8)];

/// `void(void)`.
fn physics_abilities_start(env: &mut RuleEnv, _: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    const PLAYER_PHYSIC: usize = 0;
    const ABILITIES: usize = 1;
    const G_SELF: usize = 0;
    const G_SAVED: usize = 9;
    /// `PHYSICS_ABILITY_WALLJUMP`, `_DODGING`, `_DOUBLEJUMP` (also read
    /// for climbing).
    const BITS: [i32; 4] = [2, 1, 4, 4];
    let profile = env.field(env.global(G_SELF), PLAYER_PHYSIC)?;
    let a = env.field_float(profile, ABILITIES)?;
    if a != 0.0 {
        for ((setting, save), bit) in ABILITY_SETTINGS.into_iter().zip(BITS) {
            env.set_global(save, env.global(setting));
            env.set_global_float(setting, bitand(a, bit));
        }
        env.set_global_float(G_SAVED, 1.0);
    }
    Ok(Some([env.vm.globals[0]; 3]))
}

/// `physics_abilities_end` (`server/physics.qc`): the settings
/// [`PHYSICS_ABILITIES_START`] changed put back. Switched by
/// `sv_rust_physics_abilities`.
pub(super) const PHYSICS_ABILITIES_END: Rule = Rule {
    function: "physics_abilities_end",
    cvar: "sv_rust_physics_abilities",
    code: 0x073a2f77f1dae259,
    parms: &[],
    returns: 0,
    fields: &[],
    globals: PHYSICS_ABILITIES_START.globals,
    calls: &[],
    strings: &[],
    run: RuleRun::Acts(physics_abilities_end),
};

/// `void(void)`.
fn physics_abilities_end(env: &mut RuleEnv, _: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    const G_SAVED: usize = 9;
    if env.global_float(G_SAVED) != 0.0 {
        env.set_global_float(G_SAVED, 0.0);
        for (setting, save) in ABILITY_SETTINGS {
            env.set_global(setting, env.global(save));
        }
    }
    Ok(Some([env.vm.globals[0]; 3]))
}

/// `NE_V`: whether two vectors differ in a component, as floats (a NaN
/// always differs, -0 equals 0).
fn vectors_differ(a: [f32; 3], b: [f32; 3]) -> bool {
    a[0] != b[0] || a[1] != b[1] || a[2] != b[2]
}

/// `physics_set_sizes` (`server/physics.qc`): player `pl`'s box
/// standing and crouched; a change is sent with its physics
/// (`player_physic.SendFlags` bit 2); `pl` takes the box of the crouch
/// of `self` (as in the QuakeC, not `pl`'s). Switched by
/// `sv_rust_physics_sizes`.
pub(super) const PHYSICS_SET_SIZES: Rule = Rule {
    function: "physics_set_sizes",
    cvar: "sv_rust_physics_sizes",
    code: 0xc4e39c32264ccce0,
    parms: &[1, 3, 3, 3, 3],
    returns: 0,
    fields: &["stand_mins", "crouch_mins", "stand_maxs", "crouch_maxs", "player_physic", "SendFlags", "crouch"],
    globals: &["self"],
    calls: &["setsize"],
    strings: &[],
    run: RuleRun::Acts(physics_set_sizes),
};

/// `void(entity pl, vector _stand_mins, vector _stand_maxs, vector
/// _crouch_mins, vector _crouch_maxs)`.
fn physics_set_sizes(env: &mut RuleEnv, args: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    const STAND_MINS: usize = 0;
    const CROUCH_MINS: usize = 1;
    const STAND_MAXS: usize = 2;
    const CROUCH_MAXS: usize = 3;
    const PLAYER_PHYSIC: usize = 4;
    const SENDFLAGS: usize = 5;
    const CROUCH: usize = 6;
    const G_SELF: usize = 0;
    const F_SETSIZE: usize = 0;
    let pl = args[0][0];
    let v = |a: [u32; 3]| a.map(f32::from_bits);
    // (field, new value), in the QuakeC's order of comparison.
    let sizes = [(STAND_MINS, args[1]), (CROUCH_MINS, args[3]), (STAND_MAXS, args[2]), (CROUCH_MAXS, args[4])];
    let mut changed = false;
    for (field, new) in sizes {
        if vectors_differ(env.field_vec(pl, field)?, v(new)) {
            changed = true;
            break;
        }
    }
    if changed {
        for (field, new) in sizes {
            env.set_field_vec(pl, field, v(new))?;
        }
        physics_send(env, pl, (PLAYER_PHYSIC, SENDFLAGS), 2)?;
    }
    let (mins, maxs) = if env.field_true(env.global(G_SELF), CROUCH)? { (CROUCH_MINS, CROUCH_MAXS) } else { (STAND_MINS, STAND_MAXS) };
    let (mins, maxs) = (env.field_vector(pl, mins)?, env.field_vector(pl, maxs)?);
    env.call(F_SETSIZE, &[ent(pl), mins, maxs])?;
    Ok(Some([env.vm.globals[0]; 3]))
}

/// `pl.player_physic.SendFlags |= bits`, when `pl` has one.
fn physics_send(env: &mut RuleEnv, pl: u32, (player_physic, sendflags): (usize, usize), bits: i32) -> anyhow::Result<()> {
    let physic = env.field(pl, player_physic)?;
    if Vm::truth(physic) {
        let flags = bitor(env.field_float(physic, sendflags)?, bits);
        env.set_field_float(physic, sendflags, flags)?;
    }
    Ok(())
}

/// `physics_set_view_offsets` (`server/physics.qc`): player `pl`'s eye
/// standing and crouched, a change sent as `physics_set_sizes` does;
/// `pl.view_ofs` the one of `self`'s crouch. Switched by
/// `sv_rust_physics_sizes`.
pub(super) const PHYSICS_SET_VIEW_OFFSETS: Rule = Rule {
    function: "physics_set_view_offsets",
    cvar: "sv_rust_physics_sizes",
    code: 0xeb6a6c44a518b904,
    parms: &[1, 3, 3],
    returns: 0,
    fields: &["stand_view_ofs", "crouch_view_ofs", "player_physic", "SendFlags", "crouch", "view_ofs"],
    globals: &["self"],
    calls: &[],
    strings: &[],
    run: RuleRun::Acts(physics_set_view_offsets),
};

/// `void(entity pl, vector _stand_view_ofs, vector _crouch_view_ofs)`.
fn physics_set_view_offsets(env: &mut RuleEnv, args: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    const STAND: usize = 0;
    const CROUCH_VIEW: usize = 1;
    const PLAYER_PHYSIC: usize = 2;
    const SENDFLAGS: usize = 3;
    const CROUCH: usize = 4;
    const VIEW_OFS: usize = 5;
    const G_SELF: usize = 0;
    let pl = args[0][0];
    let v = |a: [u32; 3]| a.map(f32::from_bits);
    if vectors_differ(env.field_vec(pl, STAND)?, v(args[1])) || vectors_differ(env.field_vec(pl, CROUCH_VIEW)?, v(args[2])) {
        env.set_field_vec(pl, STAND, v(args[1]))?;
        env.set_field_vec(pl, CROUCH_VIEW, v(args[2]))?;
        physics_send(env, pl, (PLAYER_PHYSIC, SENDFLAGS), 2)?;
    }
    let from = if env.field_true(env.global(G_SELF), CROUCH)? { CROUCH_VIEW } else { STAND };
    let eye = env.field_vec(pl, from)?;
    env.set_field_vec(pl, VIEW_OFS, eye)?;
    Ok(Some([env.vm.globals[0]; 3]))
}

/// `physics_clear` (`server/physics.qc`): player `pl`'s water level,
/// teleport and friction times, CPMA double jump and last dodge
/// forgotten. Switched by `sv_rust_physics_sizes`.
pub(super) const PHYSICS_CLEAR: Rule = Rule {
    function: "physics_clear",
    cvar: "sv_rust_physics_sizes",
    code: 0x036e732444c9de46,
    parms: &[1],
    returns: 0,
    fields: &["waterlevel", "teleport_time", "physics_nofriction_time", "cpmdoublejump", "last_dodging_time"],
    globals: &[],
    calls: &[],
    strings: &[],
    run: RuleRun::Acts(physics_clear),
};

/// `void(entity pl)`.
fn physics_clear(env: &mut RuleEnv, args: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    for field in 0..5 {
        env.set_field_float(args[0][0], field, 0.0)?;
    }
    Ok(Some([env.vm.globals[0]; 3]))
}

/// `physics_mark_as_teleported` (`server/physics.qc`): player `pl`'s
/// teleport sent with its physics (`SendFlags` bit 4096); the player
/// moving now (`physics_current_player`) starts its frame from there;
/// with a time `tptime`, friction stops that long
/// (`g_nofriction_cpm_hacks`) or the teleport counts that long, for the
/// moving player in the move's globals, for another in its fields.
/// Switched by `sv_rust_physics_sizes`.
pub(super) const PHYSICS_MARK_AS_TELEPORTED: Rule = Rule {
    function: "physics_mark_as_teleported",
    cvar: "sv_rust_physics_sizes",
    code: 0x73162de10e66d5b1,
    parms: &[1, 1],
    returns: 0,
    fields: &["player_physic", "SendFlags", "origin", "physics_nofriction_time", "teleport_time"],
    globals: &["physics_current_player", "physics_frame_begin_origin", "g_nofriction_cpm_hacks", "physics_nofriction", "physics_teleport_time", "time"],
    calls: &[],
    strings: &[],
    run: RuleRun::Acts(physics_mark_as_teleported),
};

/// `void(entity pl, float tptime)`.
fn physics_mark_as_teleported(env: &mut RuleEnv, args: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    const PLAYER_PHYSIC: usize = 0;
    const SENDFLAGS: usize = 1;
    const ORIGIN: usize = 2;
    const NOFRICTION_TIME: usize = 3;
    const TELEPORT_TIME: usize = 4;
    const G_CURRENT: usize = 0;
    const G_BEGIN_ORIGIN: usize = 1;
    const G_CPM_HACKS: usize = 2;
    const G_NOFRICTION: usize = 3;
    const G_TELEPORT_TIME: usize = 4;
    const G_TIME: usize = 5;
    let (pl, tptime) = (args[0][0], args[1][0]);
    physics_send(env, pl, (PLAYER_PHYSIC, SENDFLAGS), 4096)?;
    let current = env.global(G_CURRENT) == pl;
    if current {
        let origin = env.field_vec(pl, ORIGIN)?;
        env.set_global_vec(G_BEGIN_ORIGIN, origin);
    }
    if Vm::truth(tptime) {
        let hacks = env.global_true(G_CPM_HACKS);
        match (current, hacks) {
            (true, true) => env.set_global(G_NOFRICTION, tptime),
            (true, false) => env.set_global(G_TELEPORT_TIME, tptime),
            (false, true) => env.set_field(pl, NOFRICTION_TIME, tptime)?,
            (false, false) => env.set_field_float(pl, TELEPORT_TIME, env.global_float(G_TIME) + f32::from_bits(tptime))?,
        }
    }
    Ok(Some([env.vm.globals[0]; 3]))
}

/// `physics_player_damage_handle` (`server/physics.qc`): a hit stops
/// the player's friction a moment (`_damage` × 0.002 s, from 0.05 to
/// 0.2), unless it is already stopped: for the moving player
/// (`physics_current_player`) in the move's global, for another in its
/// field. Then the chain goes on (`physics_player_damage_handle_next`),
/// whose result it returns. Switched by `sv_rust_damage_handlers`.
pub(super) const PHYSICS_PLAYER_DAMAGE_HANDLE: Rule = Rule {
    function: "physics_player_damage_handle",
    cvar: "sv_rust_damage_handlers",
    code: 0xd885a32a07510e59,
    parms: &[1, 1, 1, 1, 3, 3],
    returns: 1,
    fields: &["physics_nofriction_time"],
    globals: &["physics_current_player", "self", "physics_nofriction", "physics_player_damage_handle_next"],
    calls: &[],
    strings: &[],
    run: RuleRun::Acts(physics_player_damage_handle),
};

/// `float(entity inflictor, entity attacker, float _damage, float
/// deathtype, vector hitloc, vector force)`.
fn physics_player_damage_handle(env: &mut RuleEnv, args: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    const NOFRICTION_TIME: usize = 0;
    const G_CURRENT: usize = 0;
    const G_SELF: usize = 1;
    const G_NOFRICTION: usize = 2;
    const G_NEXT: usize = 3;
    let stop = rexuiz_game::quakec::bound(0.05, f32::from_bits(args[2][0]) * 0.002, 0.2);
    let me = env.global(G_SELF);
    if env.global(G_CURRENT) == me {
        if !env.global_true(G_NOFRICTION) {
            env.set_global_float(G_NOFRICTION, stop);
        }
    } else if !env.field_true(me, NOFRICTION_TIME)? {
        env.set_field_float(me, NOFRICTION_TIME, stop)?;
    }
    Ok(Some(env.call_function(env.global(G_NEXT) as usize, args)?))
}

/// `physics_unstuck_to` (`client-server/physics.qc`): `self` moved back
/// from `origin + v` toward its origin as far as its box goes, kept there
/// (returns 1) unless that spot is in a solid too (0). Switched by
/// `sv_rust_physics_status`.
pub(super) const PHYSICS_UNSTUCK_TO: Rule = Rule {
    function: "physics_unstuck_to",
    cvar: "sv_rust_physics_status",
    code: 0x585c495565437735,
    parms: &[3],
    returns: 1,
    fields: &["origin", "mins", "maxs"],
    globals: &["self", "trace_endpos", "trace_startsolid"],
    calls: &["vm_tracebox", "setorigin"],
    strings: &[],
    run: RuleRun::Acts(|env, a| {
        let me = env.global(0);
        let v = [0, 1, 2].map(|i| f32::from_bits(a[0][i]));
        let unstuck = unstuck_to(env, me, v, (0, 1, 2), (1, 2), (0, 1))?;
        Ok(float(if unstuck { 1.0 } else { 0.0 }))
    }),
};

/// `physics_unstuck_to(v)` for entity `me`: fields `origin`, `mins`,
/// `maxs`, globals `trace_endpos`, `trace_startsolid`, calls
/// `vm_tracebox`, `setorigin` (the rule's keys).
fn unstuck_to(env: &mut RuleEnv, me: u32, v: [f32; 3], (origin, mins, maxs): (usize, usize, usize), (g_endpos, g_startsolid): (usize, usize), (f_trace, f_setorigin): (usize, usize)) -> anyhow::Result<bool> {
    /// `TRACE_MOVE_NOMONSTERS`.
    const NOMONSTERS: f32 = 1.0;
    let o = add(env.field_vec(me, origin)?, v);
    let (lo, hi, at) = (env.field_vector(me, mins)?, env.field_vector(me, maxs)?, env.field_vector(me, origin)?);
    env.call(f_trace, &[vec3(o), lo, hi, at, arg(NOMONSTERS), ent(me)])?;
    let (lo, hi) = (env.field_vector(me, mins)?, env.field_vector(me, maxs)?);
    let end = vec3(env.global_vec(g_endpos));
    env.call(f_trace, &[end, lo, hi, end, arg(NOMONSTERS), ent(me)])?;
    if env.global_true(g_startsolid) {
        return Ok(false);
    }
    let end = vec3(env.global_vec(g_endpos));
    env.call(f_setorigin, &[ent(me), end])?;
    Ok(true)
}

/// `physics_unstuck` (`client-server/physics.qc`): `self`, when its box
/// is in a solid, moved out by its own height up, then down, by its
/// width along y both ways, then x (`physics_unstuck_to`); as a last
/// hope (crouching allowed, a crouching box, not crouching yet) made to
/// crouch if that box fits. Switched by `sv_rust_physics_status`.
pub(super) const PHYSICS_UNSTUCK: Rule = Rule {
    function: "physics_unstuck",
    cvar: "sv_rust_physics_status",
    code: 0x80f09d8402df5785,
    parms: &[],
    returns: 0,
    fields: &["origin", "mins", "maxs", "crouch_mins", "crouch_maxs", "view_ofs", "crouch_view_ofs"],
    globals: &["trace_endpos", "trace_startsolid", "self", "sv_disable_crouch", "physics_crouch"],
    calls: &["vm_tracebox", "setorigin", "setsize"],
    strings: &[],
    run: RuleRun::Acts(|env, _| {
        const ORIGIN: usize = 0;
        const MINS: usize = 1;
        const MAXS: usize = 2;
        const CROUCH_MINS: usize = 3;
        const CROUCH_MAXS: usize = 4;
        const VIEW_OFS: usize = 5;
        const CROUCH_VIEW_OFS: usize = 6;
        const G_STARTSOLID: usize = 1;
        const G_SELF: usize = 2;
        const G_NO_CROUCH: usize = 3;
        const G_CROUCH: usize = 4;
        const F_TRACE: usize = 0;
        const F_SETSIZE: usize = 2;
        /// `TRACE_MOVE_NOMONSTERS`.
        const NOMONSTERS: f32 = 1.0;
        let done = |env: &RuleEnv| Ok(Some([env.vm.globals[0]; 3]));
        let me = env.global(G_SELF);
        let at = env.field_vector(me, ORIGIN)?;
        env.call(F_TRACE, &[at, env.field_vector(me, MINS)?, env.field_vector(me, MAXS)?, at, arg(NOMONSTERS), ent(me)])?;
        if !env.global_true(G_STARTSOLID) {
            return done(env);
        }
        let v = sub(env.field_vec(me, MAXS)?, env.field_vec(me, MINS)?);
        for (dir, k) in [([0.0, 0.0, 1.0], 2), ([0.0, 0.0, -1.0], 2), ([0.0, 1.0, 0.0], 1), ([0.0, -1.0, 0.0], 1), ([1.0, 0.0, 0.0], 0), ([-1.0, 0.0, 0.0], 0)] {
            let me = env.global(G_SELF);
            if unstuck_to(env, me, scale(dir, v[k]), (ORIGIN, MINS, MAXS), (0, G_STARTSOLID), (F_TRACE, 1))? {
                return done(env);
            }
        }
        if env.global_true(G_NO_CROUCH) {
            return done(env);
        }
        let me = env.global(G_SELF);
        if env.field_vec(me, CROUCH_MINS)? == env.field_vec(me, CROUCH_MAXS)? || env.global_true(G_CROUCH) {
            return done(env);
        }
        let at = env.field_vector(me, ORIGIN)?;
        let (lo, hi) = (env.field_vector(me, CROUCH_MINS)?, env.field_vector(me, CROUCH_MAXS)?);
        env.call(F_TRACE, &[at, lo, hi, at, arg(NOMONSTERS), ent(me)])?;
        if env.global_true(G_STARTSOLID) {
            return done(env);
        }
        let me = env.global(G_SELF);
        let (lo, hi) = (env.field_vector(me, CROUCH_MINS)?, env.field_vector(me, CROUCH_MAXS)?);
        env.call(F_SETSIZE, &[ent(me), lo, hi])?;
        env.set_global_float(G_CROUCH, 1.0);
        let me = env.global(G_SELF);
        let eye = env.field_vec(me, CROUCH_VIEW_OFS)?;
        env.set_field_vec(me, VIEW_OFS, eye)?;
        done(env)
    }),
};

/// `physics_dodging` (`client-server/physics.qc`), each move of `self`:
/// with `g_dodging` (or frozen, `DEAD_FREEZE`, with `g_dodging_frozen`),
/// on the ground and past its last dodge, a move key tapped twice within
/// 0.2 s (`last_*_KEY_time`, the keys held in `lastkeys`; frozen, any
/// move key) dodges out of the water: off the ground (and no double jump
/// after it), the speed set along the tapped directions
/// (`g_dodging_horiz_speed`, a diagonal by sqrt(0.5)) plus
/// `g_dodging_up_speed` upward (`g_dodging_frozen_factor` frozen), the
/// jump sound (`g_dodging_sound`) and animation, the next dodge after
/// `g_dodging_delay` (`g_dodging_frozen_delay`). Switched by
/// `sv_rust_physics_dodging`.
pub(super) const PHYSICS_DODGING: Rule = Rule {
    function: "physics_dodging",
    cvar: "sv_rust_physics_dodging",
    code: 0x4c040b0c47661246,
    parms: &[],
    returns: 0,
    fields: &[
        "last_dodging_time",
        "lastkeys",
        "last_FORWARD_KEY_time",
        "last_BACKWARD_KEY_time",
        "last_RIGHT_KEY_time",
        "last_LEFT_KEY_time",
        "angles",
        "flags",
        "playersound_jump",
        "anim_jump",
    ],
    globals: &[
        "self",
        "physics_deadflag",
        "g_dodging",
        "g_dodging_frozen",
        "physics_flags",
        "physics_movement",
        "physics_waterlevel",
        "v_forward",
        "v_right",
        "v_up",
        "g_dodging_horiz_speed",
        "g_dodging_up_speed",
        "g_dodging_frozen_factor",
        "physics_velocity",
        "g_dodging_sound",
        "g_dodging_frozen_delay",
        "g_dodging_delay",
    ],
    calls: &["makevectors", "sound_random_by_str", "player_sound", "anim_set"],
    strings: &[],
    run: RuleRun::Acts(physics_dodging),
};

/// `void()`.
fn physics_dodging(env: &mut RuleEnv, _: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    const LAST_DODGING_TIME: usize = 0;
    const LASTKEYS: usize = 1;
    /// The key times, forward, backward, right and left.
    const KEY_TIME: [usize; 4] = [2, 3, 4, 5];
    const ANGLES: usize = 6;
    const FLAGS: usize = 7;
    const PLAYERSOUND_JUMP: usize = 8;
    const ANIM_JUMP: usize = 9;
    const G_SELF: usize = 0;
    const G_DEADFLAG: usize = 1;
    const G_DODGING: usize = 2;
    const G_FROZEN_ALLOWED: usize = 3;
    const G_FLAGS: usize = 4;
    const G_MOVEMENT: usize = 5;
    const G_WATERLEVEL: usize = 6;
    const G_V_FORWARD: usize = 7;
    const G_V_RIGHT: usize = 8;
    const G_V_UP: usize = 9;
    const G_HORIZ_SPEED: usize = 10;
    const G_UP_SPEED: usize = 11;
    const G_FROZEN_FACTOR: usize = 12;
    const G_VELOCITY: usize = 13;
    const G_SOUND: usize = 14;
    const G_FROZEN_DELAY: usize = 15;
    const G_DELAY: usize = 16;
    const F_MAKEVECTORS: usize = 0;
    const F_SOUND_RANDOM: usize = 1;
    const F_PLAYER_SOUND: usize = 2;
    const F_ANIM_SET: usize = 3;
    /// `DEAD_FREEZE`, `FLAG_ONGROUND`, `FLAG_DOUBLEJUMP`,
    /// `VM_WATERLEVEL_SWIMMING`, `CHAN_PLAYER`, `VOL_BASE`, `ATTN_NORM`.
    const DEAD_FREEZE: f32 = 5.0;
    const FLAG_ONGROUND: i32 = 512;
    const FLAG_DOUBLEJUMP: i32 = 2097152;
    const WATERLEVEL_SWIMMING: f32 = 2.0;
    const CHAN_PLAYER: f32 = 7.0;
    const VOL_BASE: f32 = 0.7;
    const ATTN_NORM: f32 = 0.5;
    /// The keys' bits in `lastkeys`: `KEY_FORWARD`, `KEY_BACKWARD`,
    /// `KEY_RIGHT`, `KEY_LEFT`.
    const KEYS: [i32; 4] = [1, 2, 8, 4];
    /// The time within which a second tap dodges, in seconds.
    const DODGING_TIMEOUT: f32 = 0.2;
    let done = |env: &RuleEnv| Ok(Some([env.vm.globals[0]; 3]));
    let frozen = env.global_float(G_DEADFLAG) == DEAD_FREEZE;
    if !frozen && !env.global_true(G_DODGING) {
        return done(env);
    }
    if frozen {
        if !env.global_true(G_FROZEN_ALLOWED) {
            return done(env);
        }
    } else if env.global_true(G_DEADFLAG) {
        return done(env);
    }
    let mut tap = [0.0f32; 3];
    let mut detected = false;
    let me = env.global(G_SELF);
    if env.field_float(me, LAST_DODGING_TIME)? > 0.0 {
        return done(env);
    }
    if bitand(env.global_float(G_FLAGS), FLAG_ONGROUND) == 0.0 {
        return done(env);
    }
    let movement = env.global_vec(G_MOVEMENT);
    if frozen {
        if movement[1] > 0.0 {
            tap[1] = 1.0;
        } else if movement[1] < 0.0 {
            tap[1] = -1.0;
        }
        if movement[0] > 0.0 {
            tap[0] = 1.0;
        } else if movement[0] < 0.0 {
            tap[0] = -1.0;
        }
        detected = tap[0] != 0.0 || tap[1] != 0.0;
    } else {
        // Forward, backward, right, left: the axis, its sign, and the
        // opposite key cleared.
        for (k, (axis, sign, opposite)) in [(0, 1.0f32, 1), (0, -1.0, 0), (1, 1.0, 3), (1, -1.0, 2)].into_iter().enumerate() {
            let held = if sign > 0.0 { movement[axis] > 0.0 } else { movement[axis] < 0.0 };
            let keys = env.field_float(me, LASTKEYS)?;
            if held {
                if bitand(keys, KEYS[k]) == 0.0 {
                    // Forward taps only when tapped twice; the others turn
                    // the direction at the first tap.
                    let again = env.field_float(me, KEY_TIME[k])? > 0.0;
                    if k == 0 {
                        if again {
                            tap[axis] = sign;
                            detected = true;
                        }
                    } else {
                        tap[axis] = sign;
                        if again {
                            detected = true;
                        }
                    }
                    env.set_field_float(me, KEY_TIME[k], DODGING_TIMEOUT)?;
                }
                let keys = bitor(env.field_float(me, LASTKEYS)?, KEYS[k]);
                env.set_field_float(me, LASTKEYS, keys)?;
                let keys = bitand(env.field_float(me, LASTKEYS)?, !KEYS[opposite]);
                env.set_field_float(me, LASTKEYS, keys)?;
            } else {
                env.set_field_float(me, LASTKEYS, bitand(keys, !KEYS[k]))?;
            }
        }
    }
    if !detected {
        return done(env);
    }
    if env.global_float(G_WATERLEVEL) >= WATERLEVEL_SWIMMING {
        return done(env);
    }
    env.call(F_MAKEVECTORS, &[env.field_vector(me, ANGLES)?])?;
    let flags = bitand(env.field_float(me, FLAGS)?, !FLAG_ONGROUND);
    env.set_field_float(me, FLAGS, flags)?;
    let flags = bitor(env.field_float(me, FLAGS)?, FLAG_DOUBLEJUMP);
    env.set_field_float(me, FLAGS, flags)?;
    if tap[0] != 0.0 && tap[1] != 0.0 {
        tap = scale(tap, (0.5f64).sqrt() as f32);
    }
    let horiz = env.global_float(G_HORIZ_SPEED);
    let mut dodge = add(scale(scale(env.global_vec(G_V_FORWARD), horiz), tap[0]), scale(scale(env.global_vec(G_V_RIGHT), horiz), tap[1]));
    dodge = add(dodge, scale(env.global_vec(G_V_UP), env.global_float(G_UP_SPEED)));
    if frozen {
        dodge = scale(dodge, env.global_float(G_FROZEN_FACTOR));
    }
    let mut velocity = env.global_vec(G_VELOCITY);
    velocity[0] = dodge[0];
    velocity[1] = dodge[1];
    velocity[2] += dodge[2];
    env.set_global_vec(G_VELOCITY, velocity);
    if env.global_true(G_SOUND) {
        let name = env.call(F_SOUND_RANDOM, &[[env.field(me, PLAYERSOUND_JUMP)?, 0, 0]])?;
        let me = env.global(G_SELF);
        env.call(F_PLAYER_SOUND, &[ent(me), arg(CHAN_PLAYER), name, arg(VOL_BASE), arg(ATTN_NORM)])?;
    }
    let me = env.global(G_SELF);
    let anim = env.field_vector(me, ANIM_JUMP)?;
    env.call(F_ANIM_SET, &[ent(me), anim, arg(1.0), arg(0.0), arg(1.0)])?;
    let me = env.global(G_SELF);
    let delay = env.global_float(if frozen { G_FROZEN_DELAY } else { G_DELAY });
    env.set_field_float(me, LAST_DODGING_TIME, delay)?;
    done(env)
}

/// `float() physics_jump_velocity_mod` (`server/physics.qc`): the modes'
/// jump velocity factor (`plugin_chain_JumpVelocityMod`). Switched by
/// `sv_rust_physics_jump`, as `physics_on_jump_hook`.
pub(super) const PHYSICS_JUMP_VELOCITY_MOD: Rule = Rule {
    function: "physics_jump_velocity_mod",
    cvar: "sv_rust_physics_jump",
    code: 0x2d93ede9ee8c82db,
    parms: &[],
    returns: 1,
    fields: &[],
    globals: &[],
    calls: &["plugin_chain_JumpVelocityMod"],
    strings: &[],
    run: RuleRun::Acts(|env, _| Ok(Some([env.call(0, &[])?[0], 0, 0]))),
};

/// `physics_on_jump_hook` (`server/physics.qc`), on a jump: `self`'s
/// body plays its jump (crouched: its crouched jump) animation, and with
/// `g_jump_grunt` its jump voice (`playersound_jump`).
pub(super) const PHYSICS_ON_JUMP_HOOK: Rule = Rule {
    function: "physics_on_jump_hook",
    cvar: "sv_rust_physics_jump",
    code: 0xc8683e06911cd101,
    parms: &[],
    returns: 0,
    fields: &["body", "anim_duckjump", "anim_jump", "playersound_jump"],
    globals: &["self", "physics_crouch", "g_jump_grunt"],
    calls: &["anim_set", "sound_random_by_str", "player_sound"],
    strings: &[],
    run: RuleRun::Acts(|env, _| {
        const BODY: usize = 0;
        const ANIM_DUCKJUMP: usize = 1;
        const ANIM_JUMP: usize = 2;
        const PLAYERSOUND_JUMP: usize = 3;
        /// `CHAN_PLAYER`, `VOL_BASE`, `ATTN_NORM`.
        const CHAN_PLAYER: f32 = 7.0;
        const VOL_BASE: f32 = 0.7;
        const ATTN_NORM: f32 = 0.5;
        let me = env.global(0);
        let anim = if env.global_true(1) { ANIM_DUCKJUMP } else { ANIM_JUMP };
        let body = env.field(me, BODY)?;
        let frames = env.field_vector(me, anim)?;
        env.call(0, &[ent(body), frames, arg(0.0), arg(1.0), arg(1.0)])?;
        if env.global_true(2) {
            let me = env.global(0);
            let voice = env.call(1, &[[env.field(me, PLAYERSOUND_JUMP)?, 0, 0]])?;
            let me = env.global(0);
            env.call(2, &[ent(me), arg(CHAN_PLAYER), [voice[0], 0, 0], arg(VOL_BASE), arg(ATTN_NORM)])?;
        }
        Ok(Some([env.vm.globals[0]; 3]))
    }),
};
