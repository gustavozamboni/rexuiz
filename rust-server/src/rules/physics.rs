//! The player physics shared by the server and the client QuakeC
//! (`client-server/physics.qc`), as the server runs it.

use super::{arg, ent, vec3};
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
        let fmin = (savespeed - vel_straight * vel_straight) / dot(vel_perpend, vel_perpend);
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
        let f = max(&[0.0, (topspeed - curspeed) / (topspeed - maxspeed)]);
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
