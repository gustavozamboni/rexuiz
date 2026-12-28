//! The player physics shared by the server and the client QuakeC
//! (`client-server/physics.qc`), as the server runs it.

use super::{arg, ent, vec3};
use crate::vm::{Rule, RuleEnv, RuleRun, Vm};
use rexuiz_game::quakec::{bitand, bitor, dot, scale, sub};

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
