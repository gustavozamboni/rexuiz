//! What a player's physics frame does around the move, on the server
//! (`server/physics.qc`): its hooks at the start and the end, the speed
//! mod, the landing, and the triggers the move went through.

use super::{arg, ent, float, qdiv, vec3};
use crate::vm::{Rule, RuleEnv, RuleRun, Vm};
use rexuiz_assets::math::normalize;
use rexuiz_game::quakec::{add, bitand, bitor, dot, max, min, scale, sub, vlen};

/// `CHAN_PLAYER`, `VOL_BASE`, `ATTN_NORM`: constants the program folds.
const CHAN_PLAYER: f32 = 7.0;
const VOL_BASE: f32 = 0.7;
const ATTN_NORM: f32 = 0.5;

/// QuakeC's truth of a float: either zero false, `NaN` true.
fn truth(x: f32) -> bool {
    Vm::truth(x.to_bits())
}

/// `!= '0 0 0'`: either zero is zero, `NaN` differs.
fn nonzero(v: [f32; 3]) -> bool {
    v.iter().any(|&c| c != 0.0)
}

/// `physics_triggers(v1, v2, r, stackprotect)` (`server/physics.qc`):
/// `self` touches the triggers and corpse-solid entities (projectiles)
/// its box meets moving from `v1` to `v2`, found within `r` of the end.
/// When the boxes at both ends do not overlap, the way is halved and
/// each half done in turn (at most 10 deep). Skipped: itself, its clip
/// group, its own projectiles, entities that exist for another player.
/// Each touch sees `self` at `v2` (moved back after, unless the touch
/// moved it), with the move's speed and view angles, `frametime` 0 (the
/// frame's in `physics_frametime`) and `trace_fraction` 1, and the
/// speed and view angles it leaves become the move's. An empty box or
/// too deep a halving is left to the QuakeC, which prints it. Switched
/// by `sv_rust_physics_frame`, with the next four.
pub(super) const PHYSICS_TRIGGERS: Rule = Rule {
    function: "physics_triggers",
    cvar: "sv_rust_physics_frame",
    code: 0x43158a4c5588ac2f,
    parms: &[3, 3, 1, 1],
    returns: 0,
    fields: &["mins", "maxs", "clipgroup", "solid", "owner", "flags", "existsonlyfor", "origin", "touch", "velocity", "v_angle", "physics_chain"],
    globals: &["self", "other", "frametime", "physics_frametime", "physics_velocity", "physics_v_angle", "trace_fraction"],
    calls: &["vm_findradius_field", "setorigin", "physics_triggers"],
    strings: &[],
    run: RuleRun::Acts(physics_triggers),
};

/// `void(vector, vector, float, float)`.
fn physics_triggers(env: &mut RuleEnv, args: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    // Fields.
    const MINS: usize = 0;
    const MAXS: usize = 1;
    const CLIPGROUP: usize = 2;
    const SOLID: usize = 3;
    const OWNER: usize = 4;
    const FLAGS: usize = 5;
    const EXISTSONLYFOR: usize = 6;
    const ORIGIN: usize = 7;
    const TOUCH: usize = 8;
    const VELOCITY: usize = 9;
    const V_ANGLE: usize = 10;
    const PHYSICS_CHAIN: usize = 11;
    // Globals.
    const G_SELF: usize = 0;
    const G_OTHER: usize = 1;
    const G_FRAMETIME: usize = 2;
    const G_PHYSICS_FRAMETIME: usize = 3;
    const G_VELOCITY: usize = 4;
    const G_V_ANGLE: usize = 5;
    const G_TRACE_FRACTION: usize = 6;
    // Functions.
    const F_FINDRADIUS_FIELD: usize = 0;
    const F_SETORIGIN: usize = 1;
    const F_TRIGGERS: usize = 2;
    // `VM_SOLID_TRIGGER`, `VM_SOLID_CORPSE`, `FLAG_PROJECTILE`.
    const SOLID_TRIGGER: f32 = 1.0;
    const SOLID_CORPSE: f32 = 5.0;
    const FLAG_PROJECTILE: i32 = 32768;
    // `math_boxes_overlap`, inlined.
    let overlap = |m1: [f32; 3], m2: [f32; 3], m3: [f32; 3], m4: [f32; 3]| (0..3).all(|k| m2[k] >= m3[k] && m1[k] <= m4[k]);
    let [v1, v2] = [args[0], args[1]].map(|a| a.map(f32::from_bits));
    let (r, stackprotect) = (f32::from_bits(args[2][0]), f32::from_bits(args[3][0]));
    let me = env.global(G_SELF);
    let (mins, maxs) = (env.field_vec(me, MINS)?, env.field_vec(me, MAXS)?);
    if mins[0] == maxs[0] || mins[1] == maxs[1] || mins[2] == maxs[2] || stackprotect > 10.0 {
        return Ok(None);
    }
    let stackprotect = stackprotect + 1.0;
    let v2_absmins = add(v2, mins);
    let v2_absmaxs = add(v2, maxs);
    if !overlap(add(v1, mins), add(v1, maxs), v2_absmins, v2_absmaxs) {
        // Halved: the second half is a jump back to the top in the
        // compiled code, the same as a call.
        let m = scale(add(v1, v2), 0.5);
        env.call(F_TRIGGERS, &[vec3(v1), vec3(m), arg(r), arg(stackprotect)])?;
        env.call(F_TRIGGERS, &[vec3(m), vec3(v2), arg(r), arg(stackprotect)])?;
        return Ok(Some([env.vm.globals[0]; 3]));
    }
    let chain = env.field_ofs(PHYSICS_CHAIN);
    let mut e = env.call(F_FINDRADIUS_FIELD, &[vec3(scale(add(v2_absmins, v2_absmaxs), 0.5)), arg(r), [chain, 0, 0]])?[0];
    let (oldself, oldother) = (me, env.global(G_OTHER));
    while Vm::truth(e) {
        let skip = e == oldself
            || (truth(env.field_float(e, CLIPGROUP)?) && env.field_float(oldself, CLIPGROUP)? == env.field_float(e, CLIPGROUP)?)
            || (env.field_float(e, SOLID)? != SOLID_TRIGGER && env.field_float(e, SOLID)? != SOLID_CORPSE)
            || (env.field(e, OWNER)? == oldself && truth(bitand(env.field_float(e, FLAGS)?, FLAG_PROJECTILE)))
            || (Vm::truth(env.field(e, EXISTSONLYFOR)?) && env.field(e, EXISTSONLYFOR)? != oldself);
        if !skip {
            let origin = env.field_vec(e, ORIGIN)?;
            let hit = overlap(add(origin, env.field_vec(e, MINS)?), add(env.field_vec(e, ORIGIN)?, env.field_vec(e, MAXS)?), v2_absmins, v2_absmaxs);
            if hit && Vm::truth(env.field(e, TOUCH)?) {
                env.set_global(G_OTHER, oldself);
                env.set_global(G_SELF, e);
                let old_origin = env.field_vec(oldself, ORIGIN)?;
                let oldframetime = env.global(G_FRAMETIME);
                env.set_global(G_PHYSICS_FRAMETIME, oldframetime);
                env.set_global_float(G_FRAMETIME, 0.0);
                env.call(F_SETORIGIN, &[ent(oldself), vec3(v2)])?;
                env.set_field_vec(oldself, VELOCITY, env.global_vec(G_VELOCITY))?;
                env.set_field_vec(oldself, V_ANGLE, env.global_vec(G_V_ANGLE))?;
                env.set_global_float(G_TRACE_FRACTION, 1.0);
                let touch = env.field(env.global(G_SELF), TOUCH)?;
                env.call_function(touch as usize, &[])?;
                if env.field_vec(oldself, ORIGIN)? == v2 {
                    env.call(F_SETORIGIN, &[ent(oldself), vec3(old_origin)])?;
                }
                env.set_global_vec(G_VELOCITY, env.field_vec(oldself, VELOCITY)?);
                env.set_global_vec(G_V_ANGLE, env.field_vec(oldself, V_ANGLE)?);
                env.set_global(G_FRAMETIME, oldframetime);
            }
        }
        // The chain as the touches left it.
        e = env.field(e, PHYSICS_CHAIN)?;
    }
    env.set_global(G_SELF, oldself);
    env.set_global(G_OTHER, oldother);
    Ok(Some([env.vm.globals[0]; 3]))
}

/// `physics_frame_end_hook` (`server/physics.qc`): the ladder state
/// kept for the next frame, then for a solid player or an observer with
/// a box the triggers met from where the frame began
/// (`physics_triggers`, half the box's diagonal around).
pub(super) const PHYSICS_FRAME_END_HOOK: Rule = Rule {
    function: "physics_frame_end_hook",
    cvar: "sv_rust_physics_frame",
    code: 0x54eba54d8476259a,
    parms: &[],
    returns: 0,
    fields: &["last_physics_ladder", "solid", "classname", "mins", "maxs", "origin"],
    globals: &["self", "physics_ladder", "physics_is_player", "physics_frame_begin_origin"],
    calls: &["physics_triggers"],
    strings: &[],
    run: RuleRun::Acts(physics_frame_end_hook),
};

/// `void(void)`.
fn physics_frame_end_hook(env: &mut RuleEnv, _: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    const LAST_PHYSICS_LADDER: usize = 0;
    const SOLID: usize = 1;
    const CLASSNAME: usize = 2;
    const MINS: usize = 3;
    const MAXS: usize = 4;
    const ORIGIN: usize = 5;
    const G_SELF: usize = 0;
    const G_LADDER: usize = 1;
    const G_IS_PLAYER: usize = 2;
    const G_BEGIN_ORIGIN: usize = 3;
    const F_TRIGGERS: usize = 0;
    const SOLID_NOT: f32 = 0.0;
    let me = env.global(G_SELF);
    env.set_field(me, LAST_PHYSICS_LADDER, env.global(G_LADDER))?;
    let moving = (env.global_true(G_IS_PLAYER) && env.field_float(me, SOLID)? != SOLID_NOT) || env.field_is(me, CLASSNAME, b"observer")?;
    let (mins, maxs) = (env.field_vec(me, MINS)?, env.field_vec(me, MAXS)?);
    if moving && mins != maxs {
        let origin = env.field_vec(me, ORIGIN)?;
        let r = vlen(sub(maxs, mins)) * 0.5;
        env.call(F_TRIGGERS, &[vec3(env.global_vec(G_BEGIN_ORIGIN)), vec3(origin), arg(r), arg(0.0)])?;
    }
    Ok(Some([env.vm.globals[0]; 3]))
}

/// `physics_frame_begin_hook` (`server/physics.qc`): the plugins' hook,
/// where the frame begins, then the view kicks fading:
/// `punchangle` by `g_punchangle_decrease_speed` degrees a second (in
/// proportion to the time since the last shot over
/// `g_punchangle_decrease_delay`), `punchvector` by 30 units a second.
/// A player not dead faces its view's yaw, upright; in side and top
/// views its movement is the one the physics turned.
pub(super) const PHYSICS_FRAME_BEGIN_HOOK: Rule = Rule {
    function: "physics_frame_begin_hook",
    cvar: "sv_rust_physics_frame",
    code: 0x521738dd33372588,
    parms: &[],
    returns: 0,
    fields: &["origin", "punchangle", "lastshot_time", "punchvector", "deadflag", "angles", "movement"],
    globals: &[
        "self",
        "physics_frame_begin_origin",
        "g_punchangle_decrease_delay",
        "time",
        "g_punchangle_decrease_speed",
        "frametime",
        "DEAD_RESPAWNING",
        "physics_v_angle",
        "g_sideview",
        "g_topview",
        "physics_movement",
    ],
    calls: &["plugin_physics_frame_begin_hook"],
    strings: &[],
    run: RuleRun::Acts(physics_frame_begin_hook),
};

/// `void(void)`.
fn physics_frame_begin_hook(env: &mut RuleEnv, _: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    const ORIGIN: usize = 0;
    const PUNCHANGLE: usize = 1;
    const LASTSHOT_TIME: usize = 2;
    const PUNCHVECTOR: usize = 3;
    const DEADFLAG: usize = 4;
    const ANGLES: usize = 5;
    const MOVEMENT: usize = 6;
    const G_SELF: usize = 0;
    const G_BEGIN_ORIGIN: usize = 1;
    const G_DECREASE_DELAY: usize = 2;
    const G_TIME: usize = 3;
    const G_DECREASE_SPEED: usize = 4;
    const G_FRAMETIME: usize = 5;
    const G_DEAD_RESPAWNING: usize = 6;
    const G_V_ANGLE: usize = 7;
    const G_SIDEVIEW: usize = 8;
    const G_TOPVIEW: usize = 9;
    const G_MOVEMENT: usize = 10;
    const F_PLUGIN_HOOK: usize = 0;
    env.call(F_PLUGIN_HOOK, &[])?;
    let me = env.global(G_SELF);
    env.set_global_vec(G_BEGIN_ORIGIN, env.field_vec(me, ORIGIN)?);
    // A kick's length less `by`: shortened, or gone.
    let fade = |env: &mut RuleEnv, k: usize, by: f32| -> anyhow::Result<()> {
        let kick = env.field_vec(me, k)?;
        let f = vlen(kick) - by;
        env.set_field_vec(me, k, if f > 0.0 { scale(normalize(kick), f) } else { [0.0; 3] })
    };
    if nonzero(env.field_vec(me, PUNCHANGLE)?) {
        let delay = env.global_float(G_DECREASE_DELAY);
        let f = if truth(delay) { min(&[1.0, (env.global_float(G_TIME) - env.field_float(me, LASTSHOT_TIME)?) / delay]) } else { 1.0 };
        let by = env.global_float(G_DECREASE_SPEED) * f * env.global_float(G_FRAMETIME);
        fade(env, PUNCHANGLE, by)?;
    }
    if nonzero(env.field_vec(me, PUNCHVECTOR)?) {
        let by = 30.0 * env.global_float(G_FRAMETIME);
        fade(env, PUNCHVECTOR, by)?;
    }
    // `PLAYER_REALLY_DEAD`.
    let dead = env.field_float(me, DEADFLAG)? > 0.0 && env.field_float(me, DEADFLAG)? <= env.global_float(G_DEAD_RESPAWNING);
    if !dead {
        env.set_field_vec(me, ANGLES, [0.0, env.global_vec(G_V_ANGLE)[1], 0.0])?;
    }
    if env.global_true(G_SIDEVIEW) || env.global_true(G_TOPVIEW) {
        env.set_field_vec(me, MOVEMENT, env.global_vec(G_MOVEMENT))?;
    }
    Ok(Some([env.vm.globals[0]; 3]))
}

/// `physics_max_speed_mod` (`server/physics.qc`): how much faster than
/// `sv_maxspeed` `self` may go: an observer's `spectatorspeed` times
/// `sv_spectator_speed_multiplier`, a player's from the plugins. When
/// the top speed that gives changes, the client's `cl_forwardspeed`,
/// `cl_backspeed`, `cl_sidespeed` and `cl_upspeed` are set to it.
pub(super) const PHYSICS_MAX_SPEED_MOD: Rule = Rule {
    function: "physics_max_speed_mod",
    cvar: "sv_rust_physics_frame",
    code: 0x11888998960afdd6,
    parms: &[],
    returns: 1,
    fields: &["classname", "spectatorspeed", "speed", "last_maxspeedmod"],
    globals: &["self", "sv_spectator_speed_multiplier", "sv_maxspeed", "sv_maxairspeed"],
    calls: &["plugin_chain_physics_max_speed_mod", "vm_ftos", "vm_strcat", "stuffcmd"],
    strings: &["cl_forwardspeed ", "cl_backspeed ", "cl_sidespeed ", "cl_upspeed ", "\n"],
    run: RuleRun::Acts(physics_max_speed_mod),
};

/// `float(void)`.
fn physics_max_speed_mod(env: &mut RuleEnv, _: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    const CLASSNAME: usize = 0;
    const SPECTATORSPEED: usize = 1;
    const SPEED: usize = 2;
    const LAST_MAXSPEEDMOD: usize = 3;
    const G_SELF: usize = 0;
    const G_SPECTATOR_MULTIPLIER: usize = 1;
    const G_MAXSPEED: usize = 2;
    const G_MAXAIRSPEED: usize = 3;
    const F_PLUGIN_CHAIN: usize = 0;
    const F_FTOS: usize = 1;
    const F_STRCAT: usize = 2;
    const F_STUFFCMD: usize = 3;
    const S_NEWLINE: usize = 4;
    let me = env.global(G_SELF);
    let maxspd_mod = if env.field_is(me, CLASSNAME, b"observer")? {
        env.field_float(me, SPECTATORSPEED)? * env.global_float(G_SPECTATOR_MULTIPLIER)
    } else {
        f32::from_bits(env.call(F_PLUGIN_CHAIN, &[])?[0])
    };
    let spd = max(&[env.global_float(G_MAXSPEED), env.global_float(G_MAXAIRSPEED)]) * maxspd_mod;
    if env.field_float(me, SPEED)? != spd {
        env.set_field_float(me, SPEED, spd)?;
        let temps = env.call(F_FTOS, &[arg(spd)])?[0];
        for name in 0..4 {
            let command = env.call(F_STRCAT, &[env.string(name), [temps, 0, 0], env.string(S_NEWLINE)])?[0];
            env.call(F_STUFFCMD, &[ent(me), [command, 0, 0]])?;
        }
    }
    env.set_field_float(me, LAST_MAXSPEEDMOD, maxspd_mod)?;
    Ok(float(maxspd_mod))
}

/// `physics_check_ground_hook` (`server/physics.qc`), when the move
/// met a ground: the entity takes the move's flags and water level. A
/// player that was flying makes a sound: out of the water, or landing
/// (not on a ladder, after 0.3 s in the air, unless the surface says
/// no steps, a metal one sounding metal). Whether it flies is kept, and
/// when on the ground its time. A player jumping again
/// (`g_jump_nofalldamage`) loses its fall speed, so no fall damage.
pub(super) const PHYSICS_CHECK_GROUND_HOOK: Rule = Rule {
    function: "physics_check_ground_hook",
    cvar: "sv_rust_physics_frame",
    code: 0x9f0fff5bf3f8857f,
    parms: &[],
    returns: 0,
    fields: &["flags", "waterlevel", "wasFlying", "nextstep", "ladder_time", "lastground", "origin", "mins", "maxs", "oldvelocity"],
    globals: &[
        "self",
        "physics_flags",
        "physics_waterlevel",
        "physics_is_player",
        "time",
        "FLAG_ONGROUND_OR_SLICK",
        "trace_dphitq3surfaceflags",
        "Q3SURFACEFLAG_NOSTEPS",
        "Q3SURFACEFLAG_METALSTEPS",
        "physics_cantjump",
        "physics_button_jump",
        "sv_pogostick",
        "g_jump_nofalldamage",
    ],
    calls: &["vm_sound", "vm_tracebox", "sound_random", "physics_is_flying"],
    strings: &["misc/outwater.wav", "misc/metalhitground", "misc/hitground"],
    run: RuleRun::Acts(physics_check_ground_hook),
};

/// `void(void)`.
fn physics_check_ground_hook(env: &mut RuleEnv, _: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    // Fields.
    const FLAGS: usize = 0;
    const WATERLEVEL: usize = 1;
    const WASFLYING: usize = 2;
    const NEXTSTEP: usize = 3;
    const LADDER_TIME: usize = 4;
    const LASTGROUND: usize = 5;
    const ORIGIN: usize = 6;
    const MINS: usize = 7;
    const MAXS: usize = 8;
    const OLDVELOCITY: usize = 9;
    // Globals.
    const G_SELF: usize = 0;
    const G_FLAGS: usize = 1;
    const G_WATERLEVEL: usize = 2;
    const G_IS_PLAYER: usize = 3;
    const G_TIME: usize = 4;
    const G_ONGROUND_OR_SLICK: usize = 5;
    const G_TRACE_Q3SURFACEFLAGS: usize = 6;
    const G_SURF_NOSTEPS: usize = 7;
    const G_SURF_METALSTEPS: usize = 8;
    const G_CANTJUMP: usize = 9;
    const G_BUTTON_JUMP: usize = 10;
    const G_POGOSTICK: usize = 11;
    const G_JUMP_NOFALLDAMAGE: usize = 12;
    // Functions and strings.
    const F_SOUND: usize = 0;
    const F_TRACEBOX: usize = 1;
    const F_SOUND_RANDOM: usize = 2;
    const F_IS_FLYING: usize = 3;
    const S_OUTWATER: usize = 0;
    const S_METALHITGROUND: usize = 1;
    const S_HITGROUND: usize = 2;
    const MOVE_NOMONSTERS: f32 = 1.0;
    const FLAG_JUMPRELEASED: i32 = 4096;
    let me = env.global(G_SELF);
    let time = env.global_float(G_TIME);
    let surface = |env: &RuleEnv, g: usize| truth(bitand(env.global_float(G_TRACE_Q3SURFACEFLAGS), env.global_float(g) as i32));
    env.set_field(me, FLAGS, env.global(G_FLAGS))?;
    env.set_field(me, WATERLEVEL, env.global(G_WATERLEVEL))?;
    if env.global_true(G_IS_PLAYER) && truth(env.field_float(me, WASFLYING)?) {
        if truth(env.field_float(me, WATERLEVEL)?) {
            env.set_field_float(me, NEXTSTEP, time + 0.5)?;
            env.call(F_SOUND, &[ent(me), arg(CHAN_PLAYER), env.string(S_OUTWATER), arg(VOL_BASE), arg(ATTN_NORM)])?;
        } else if truth(bitand(env.field_float(me, FLAGS)?, env.global_float(G_ONGROUND_OR_SLICK) as i32))
            && time >= env.field_float(me, LADDER_TIME)?
            && env.field_float(me, LASTGROUND)? < time - 0.3
        {
            env.set_field_float(me, NEXTSTEP, time + 0.2)?;
            env.set_global_float(G_TRACE_Q3SURFACEFLAGS, 0.0);
            let (o, mins, maxs) = (env.field_vec(me, ORIGIN)?, env.field_vec(me, MINS)?, env.field_vec(me, MAXS)?);
            let end = sub(env.field_vec(me, ORIGIN)?, [0.0, 0.0, 1.0]);
            env.call(F_TRACEBOX, &[vec3(o), vec3(mins), vec3(maxs), vec3(end), arg(MOVE_NOMONSTERS), ent(me)])?;
            if !surface(env, G_SURF_NOSTEPS) {
                let name = if surface(env, G_SURF_METALSTEPS) { S_METALHITGROUND } else { S_HITGROUND };
                let sound = env.call(F_SOUND_RANDOM, &[env.string(name), arg(4.0)])?[0];
                env.call(F_SOUND, &[ent(me), arg(CHAN_PLAYER), [sound, 0, 0], arg(VOL_BASE), arg(ATTN_NORM)])?;
            }
        }
    }
    let flying = env.call(F_IS_FLYING, &[ent(me)])?[0];
    env.set_field(me, WASFLYING, flying)?;
    if env.global_true(G_IS_PLAYER)
        && !env.global_true(G_CANTJUMP)
        && env.global_true(G_BUTTON_JUMP)
        && (env.global_true(G_POGOSTICK) || truth(bitand(env.global_float(G_FLAGS), FLAG_JUMPRELEASED)))
        && env.global_true(G_JUMP_NOFALLDAMAGE)
    {
        let mut old = env.field_vec(me, OLDVELOCITY)?;
        old[2] = 0.0;
        env.set_field_vec(me, OLDVELOCITY, old)?;
    }
    if !truth(env.field_float(me, WASFLYING)?) {
        env.set_field_float(me, LASTGROUND, time)?;
    }
    Ok(Some([env.vm.globals[0]; 3]))
}

/// `physics_player_frame` (`client-server/physics.qc`): one physics
/// frame of a player or an observer. The wall-jump and dodging timers
/// run down; in side view the yaw snaps to 0 or 180 and the keys turn
/// into a move in the view's plane, in top view the move follows the
/// map's angle. After the begin hook and the speed mod, a player runs
/// the plugins' hook (`physics_plug`, which may take the whole frame),
/// its status, then a dead one only stops (on the ground) or slows (in
/// water); a live one crouches or stands up (when there is room), lands,
/// jumps or lets the button go (and dodges), may jump out of the water,
/// and runs the player plugins' hook (`physics_player_plug`, which may
/// take the move). Then, unless it does not move or follows: a water jump
/// keeps its push; on the ground it walks (friction, then acceleration,
/// half speed crouched, along the ground's slope with
/// `g_walk_align_to_ground`); flying or noclipping, it moves freely;
/// swimming, it swims (drifting down without keys, rising when frozen);
/// on a ladder it climbs (a water ladder setting the water level);
/// otherwise it moves in the air (with the CPMA and Warsow options).
/// Last the move itself (`physics_move`, without gravity when flying,
/// straight through when noclipping), the view height lowered under a
/// ceiling with `g_adjust_view_offset`, and the end hook. Switched by
/// `sv_rust_physics_player`, with the next one.
pub(super) const PHYSICS_PLAYER_FRAME: Rule = Rule {
    function: "physics_player_frame",
    cvar: "sv_rust_physics_player",
    code: 0xe1936c780787eca2,
    parms: &[],
    returns: 0,
    fields: &[
        "lastwj",
        "last_FORWARD_KEY_time",
        "last_BACKWARD_KEY_time",
        "last_LEFT_KEY_time",
        "last_RIGHT_KEY_time",
        "last_dodging_time",
        "view_ofs",
        "crouch_view_ofs",
        "crouch_mins",
        "crouch_maxs",
        "stand_mins",
        "stand_maxs",
        "stand_view_ofs",
        "origin",
        "movedir",
        "mins",
        "maxs",
    ],
    globals: &[
        "self",
        "frametime",
        "physics_gravity_factor",
        "g_dodging",
        "g_sideview",
        "g_topview",
        "g_topview_angles",
        "physics_v_angle",
        "physics_movement",
        "sv_maxspeed",
        "physics_is_player",
        "physics_plug",
        "physics_deadflag",
        "DEAD_NO",
        "DEAD_FREEZE",
        "physics_flags",
        "physics_velocity",
        "physics_waterlevel",
        "sv_friction",
        "physics_button_crouch",
        "sv_disable_crouch",
        "physics_crouch",
        "trace_startsolid",
        "trace_fraction",
        "physics_button_jump",
        "physics_ladder",
        "physics_ladder_normal",
        "physics_player_plug",
        "physics_movetype",
        "physics_teleport_time",
        "physics_groundvelocity_dotproduct",
        "v_forward",
        "v_right",
        "g_nofriction_cpm_hacks",
        "physics_nofriction",
        "physics_skimming",
        "sv_stopspeed",
        "sv_accelerate",
        "g_walk_align_to_ground",
        "physics_ground_normal",
        "sv_gravity",
        "g_maxwaterspeed",
        "g_waterfriction",
        "g_waterfriction_use_waterlevel",
        "g_wateraccelerate",
        "sv_jumpvelocity",
        "physics_ladder_iswater",
        "physics_ladder_speed",
        "physics_ladder_watertype",
        "physics_watertype",
        "physics_ladder_top",
        "sv_maxairspeed",
        "sv_airaccelerate",
        "sv_airaccel_qw",
        "sv_airstopaccelerate",
        "sv_maxairstrafespeed",
        "sv_airstrafeaccelerate",
        "sv_warsowbunny_turnaccel",
        "sv_airaccel_sideways_friction",
        "sv_aircontrol",
        "g_adjust_view_offset",
        "trace_endpos",
    ],
    calls: &[
        "makevectors",
        "physics_frame_begin_hook",
        "physics_max_speed_mod",
        "physics_update_status",
        "setsize",
        "physics_on_crouch_hook",
        "vm_tracebox",
        "physics_check_ground_hook",
        "physics_player_jump",
        "physics_dodging",
        "physics_check_ladder_surface",
        "physics_check_water_jump",
        "physics_accelerate",
        "physics_air_accelerate",
        "physics_aircontrol",
        "setorigin",
        "physics_move",
        "vm_traceline",
        "physics_frame_end_hook",
    ],
    strings: &[],
    run: RuleRun::Acts(physics_player_frame),
};

/// `void(void)`.
fn physics_player_frame(env: &mut RuleEnv, _: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    // Fields.
    const LASTWJ: usize = 0;
    const FORWARD_KEY_TIME: usize = 1;
    const RIGHT_KEY_TIME: usize = 4;
    const DODGING_TIME: usize = 5;
    const VIEW_OFS: usize = 6;
    const CROUCH_VIEW_OFS: usize = 7;
    const CROUCH_MINS: usize = 8;
    const CROUCH_MAXS: usize = 9;
    const STAND_MINS: usize = 10;
    const STAND_MAXS: usize = 11;
    const STAND_VIEW_OFS: usize = 12;
    const ORIGIN: usize = 13;
    const MOVEDIR: usize = 14;
    const MINS: usize = 15;
    const MAXS: usize = 16;
    // Globals.
    const G_SELF: usize = 0;
    const G_FRAMETIME: usize = 1;
    const G_GRAVITY_FACTOR: usize = 2;
    const G_DODGING: usize = 3;
    const G_SIDEVIEW: usize = 4;
    const G_TOPVIEW: usize = 5;
    const G_TOPVIEW_ANGLES: usize = 6;
    const G_V_ANGLE: usize = 7;
    const G_MOVEMENT: usize = 8;
    const G_MAXSPEED: usize = 9;
    const G_IS_PLAYER: usize = 10;
    const G_PLUG: usize = 11;
    const G_DEADFLAG: usize = 12;
    const G_DEAD_NO: usize = 13;
    const G_DEAD_FREEZE: usize = 14;
    const G_FLAGS: usize = 15;
    const G_VELOCITY: usize = 16;
    const G_WATERLEVEL: usize = 17;
    const G_FRICTION: usize = 18;
    const G_BUTTON_CROUCH: usize = 19;
    const G_DISABLE_CROUCH: usize = 20;
    const G_CROUCH: usize = 21;
    const G_TRACE_STARTSOLID: usize = 22;
    const G_TRACE_FRACTION: usize = 23;
    const G_BUTTON_JUMP: usize = 24;
    const G_LADDER: usize = 25;
    const G_LADDER_NORMAL: usize = 26;
    const G_PLAYER_PLUG: usize = 27;
    const G_MOVETYPE: usize = 28;
    const G_TELEPORT_TIME: usize = 29;
    const G_GROUND_DOT: usize = 30;
    const G_V_FORWARD: usize = 31;
    const G_V_RIGHT: usize = 32;
    const G_CPM_HACKS: usize = 33;
    const G_NOFRICTION: usize = 34;
    const G_SKIMMING: usize = 35;
    const G_STOPSPEED: usize = 36;
    const G_ACCELERATE: usize = 37;
    const G_ALIGN_TO_GROUND: usize = 38;
    const G_GROUND_NORMAL: usize = 39;
    const G_GRAVITY: usize = 40;
    const G_MAXWATERSPEED: usize = 41;
    const G_WATERFRICTION: usize = 42;
    const G_WATERFRICTION_USE_LEVEL: usize = 43;
    const G_WATERACCELERATE: usize = 44;
    const G_JUMPVELOCITY: usize = 45;
    const G_LADDER_ISWATER: usize = 46;
    const G_LADDER_SPEED: usize = 47;
    const G_LADDER_WATERTYPE: usize = 48;
    const G_WATERTYPE: usize = 49;
    const G_LADDER_TOP: usize = 50;
    const G_MAXAIRSPEED: usize = 51;
    const G_AIRACCELERATE: usize = 52;
    const G_AIRACCEL_QW: usize = 53;
    const G_AIRSTOPACCELERATE: usize = 54;
    const G_MAXAIRSTRAFESPEED: usize = 55;
    const G_AIRSTRAFEACCELERATE: usize = 56;
    const G_TURNACCEL: usize = 57;
    const G_SIDEWAYS_FRICTION: usize = 58;
    const G_AIRCONTROL: usize = 59;
    const G_ADJUST_VIEW_OFFSET: usize = 60;
    const G_TRACE_ENDPOS: usize = 61;
    // Functions.
    const F_MAKEVECTORS: usize = 0;
    const F_BEGIN_HOOK: usize = 1;
    const F_MAX_SPEED_MOD: usize = 2;
    const F_UPDATE_STATUS: usize = 3;
    const F_SETSIZE: usize = 4;
    const F_ON_CROUCH_HOOK: usize = 5;
    const F_TRACEBOX: usize = 6;
    const F_CHECK_GROUND_HOOK: usize = 7;
    const F_PLAYER_JUMP: usize = 8;
    const F_DODGING: usize = 9;
    const F_CHECK_LADDER_SURFACE: usize = 10;
    const F_CHECK_WATER_JUMP: usize = 11;
    const F_ACCELERATE: usize = 12;
    const F_AIR_ACCELERATE: usize = 13;
    const F_AIRCONTROL: usize = 14;
    const F_SETORIGIN: usize = 15;
    const F_MOVE: usize = 16;
    const F_TRACELINE: usize = 17;
    const F_END_HOOK: usize = 18;
    // `FLAG_FLY | FLAG_SWIM`, `FLAG_SWIM` (noclip), `FLAG_ONGROUND`,
    // `FLAG_WATERJUMP`, `FLAG_JUMPRELEASED`, `FLAG_SLICK`.
    const FLAG_FLY_SWIM: i32 = 3;
    const FLAG_SWIM: i32 = 2;
    const FLAG_ONGROUND: i32 = 512;
    const FLAG_WATERJUMP: i32 = 2048;
    const FLAG_JUMPRELEASED: i32 = 4096;
    const FLAG_SLICK: i32 = 524288;
    // `VM_WATERLEVEL_*`, `CONTENT_EMPTY`.
    const WATERLEVEL_WETFEET: f32 = 1.0;
    const WATERLEVEL_SWIMMING: f32 = 2.0;
    const WATERLEVEL_SUBMERGED: f32 = 3.0;
    const CONTENT_EMPTY: f32 = -1.0;
    // `VM_MOVETYPE_NONE`, `_FOLLOW`, `_QCWALK`.
    const MOVETYPE_NONE: f32 = 0.0;
    const MOVETYPE_FOLLOW: f32 = 12.0;
    const MOVETYPE_QCWALK: f32 = 128.0;
    // `TRACE_MOVE_WORLDONLY`.
    const WORLDONLY: f32 = 3.0;
    const Y: [f32; 3] = [0.0, 1.0, 0.0];
    const UP: [f32; 3] = [0.0, 0.0, 1.0];
    /// How the frame left its body: the `end` label (the move) or the
    /// `finish` one (the end hook only).
    enum Exit {
        End,
        Finish,
    }
    let frametime = |env: &RuleEnv| env.global_float(G_FRAMETIME);
    let flags = |env: &RuleEnv| env.global_float(G_FLAGS);
    let set_flags = |env: &mut RuleEnv, f: f32| env.set_global_float(G_FLAGS, f);
    // `physics_ladder || (physics_ladder_normal != '0 0 0' &&
    // physics_check_ladder_surface())`.
    let on_ladder = |env: &mut RuleEnv| -> anyhow::Result<bool> {
        Ok(env.global_true(G_LADDER) || (nonzero(env.global_vec(G_LADDER_NORMAL)) && Vm::truth(env.call(F_CHECK_LADDER_SURFACE, &[])?[0])))
    };
    // The axes of the view, its yaw only in side view.
    let view_vectors = |env: &mut RuleEnv| -> anyhow::Result<()> {
        let angles = if env.global_true(G_SIDEVIEW) { scale(Y, env.global_vec(G_V_ANGLE)[1]) } else { env.global_vec(G_V_ANGLE) };
        env.call(F_MAKEVECTORS, &[vec3(angles)])?;
        Ok(())
    };
    // `v_forward * movement_x + v_right * movement_y`, then
    // `+ '0 0 1' * movement_z` when `up`.
    let wish = |env: &RuleEnv, up: bool| {
        let m = env.global_vec(G_MOVEMENT);
        let v = add(scale(env.global_vec(G_V_FORWARD), m[0]), scale(env.global_vec(G_V_RIGHT), m[1]));
        if up { add(v, scale(UP, m[2])) } else { v }
    };
    let accelerate = |env: &mut RuleEnv, dir: [f32; 3], speed: f32, speed0: f32, accel: f32, qw: f32, sidefric: f32| -> anyhow::Result<()> {
        env.call(F_ACCELERATE, &[vec3(dir), arg(speed), arg(speed0), arg(accel), arg(qw), arg(sidefric)])?;
        Ok(())
    };
    let gravity_factor_save = env.global(G_GRAVITY_FACTOR);
    let me = env.global(G_SELF);
    let run_down = |env: &mut RuleEnv, k: usize| -> anyhow::Result<()> {
        let t = env.field_float(me, k)?;
        if t > 0.0 {
            env.set_field_float(me, k, t - frametime(env))?;
        }
        Ok(())
    };
    run_down(env, LASTWJ)?;
    if env.global_true(G_DODGING) {
        for k in FORWARD_KEY_TIME..=RIGHT_KEY_TIME {
            run_down(env, k)?;
        }
    }
    run_down(env, DODGING_TIME)?;
    if env.global_true(G_SIDEVIEW) {
        let mut angle = env.global_vec(G_V_ANGLE);
        let yaw = angle[1];
        angle[1] = if (90.0..270.0).contains(&yaw) || (-270.0..-90.0).contains(&yaw) { 180.0 } else { 0.0 };
        env.set_global_vec(G_V_ANGLE, angle);
        let maxspeed = env.global_float(G_MAXSPEED);
        let mut m = env.global_vec(G_MOVEMENT);
        if truth(m[0]) {
            // `-sv_maxspeed` is `0 - sv_maxspeed` in the compiled code.
            if m[0] > 0.0 {
                m[2] = maxspeed;
            } else if m[0] < 0.0 {
                m[2] = 0.0 - maxspeed;
            }
            m[0] = 0.0;
        }
        if angle[1] == 0.0 {
            if m[1] > 0.0 {
                m[0] = maxspeed;
            } else if m[1] < 0.0 {
                m[0] = 0.0 - maxspeed;
            }
        } else if m[1] > 0.0 {
            m[0] = 0.0 - maxspeed;
        } else if m[1] < 0.0 {
            m[0] = maxspeed;
        }
        m[1] = 0.0;
        env.set_global_vec(G_MOVEMENT, m);
    } else if env.global_true(G_TOPVIEW) {
        let mut angle = env.global_vec(G_V_ANGLE);
        angle[0] = 0.0;
        env.set_global_vec(G_V_ANGLE, angle);
        let turn = scale(Y, env.global_vec(G_TOPVIEW_ANGLES)[1]);
        env.call(F_MAKEVECTORS, &[vec3(sub(angle, turn))])?;
        let m = env.global_vec(G_MOVEMENT);
        let left = sub([0.0; 3], env.global_vec(G_V_RIGHT));
        let moved = add(add(scale(left, m[1]), scale(env.global_vec(G_V_FORWARD), m[0])), scale(UP, m[2]));
        env.set_global_vec(G_MOVEMENT, moved);
    }
    env.call(F_BEGIN_HOOK, &[])?;
    let maxspd_mod = f32::from_bits(env.call(F_MAX_SPEED_MOD, &[])?[0]);
    let exit = 'body: {
        if env.global_true(G_IS_PLAYER) {
            let plug = env.global(G_PLUG);
            if Vm::truth(plug) && Vm::truth(env.call_function(plug as usize, &[])?[0]) {
                break 'body Exit::Finish;
            }
            env.call(F_UPDATE_STATUS, &[])?;
            let deadflag = env.global_float(G_DEADFLAG);
            if deadflag != env.global_float(G_DEAD_NO) && deadflag != env.global_float(G_DEAD_FREEZE) {
                if truth(bitand(flags(env), FLAG_ONGROUND)) {
                    env.set_global_vec(G_VELOCITY, [0.0; 3]);
                } else if env.global_float(G_WATERLEVEL) >= WATERLEVEL_SWIMMING {
                    let f = 1.0 - frametime(env) * env.global_float(G_FRICTION);
                    env.set_global_vec(G_VELOCITY, scale(env.global_vec(G_VELOCITY), f));
                }
                break 'body Exit::End;
            }
            if env.global_true(G_BUTTON_CROUCH) {
                if !env.global_true(G_DISABLE_CROUCH) && !env.global_true(G_CROUCH) {
                    env.set_global_float(G_CROUCH, 1.0);
                    env.set_field_vec(me, VIEW_OFS, env.field_vec(me, CROUCH_VIEW_OFS)?)?;
                    let (mins, maxs) = (env.field_vec(me, CROUCH_MINS)?, env.field_vec(me, CROUCH_MAXS)?);
                    env.call(F_SETSIZE, &[ent(me), vec3(mins), vec3(maxs)])?;
                    env.call(F_ON_CROUCH_HOOK, &[])?;
                }
            } else if env.global_true(G_CROUCH) {
                // Room to stand up: the box from the crouched top to the
                // standing one, in the standing box's width.
                let v = [0.0, 0.0, env.field_vec(me, STAND_MAXS)?[2] - env.field_vec(me, CROUCH_MINS)?[2]];
                let origin = env.field_vec(me, ORIGIN)?;
                let (mins, maxs) = (env.field_vec(me, STAND_MINS)?, sub(env.field_vec(me, STAND_MAXS)?, v));
                env.call(F_TRACEBOX, &[vec3(origin), vec3(mins), vec3(maxs), vec3(add(env.field_vec(me, ORIGIN)?, v)), arg(0.0), ent(me)])?;
                if !env.global_true(G_TRACE_STARTSOLID) && env.global_float(G_TRACE_FRACTION) == 1.0 {
                    env.set_global_float(G_CROUCH, 0.0);
                    env.set_field_vec(me, VIEW_OFS, env.field_vec(me, STAND_VIEW_OFS)?)?;
                    let (mins, maxs) = (env.field_vec(me, STAND_MINS)?, env.field_vec(me, STAND_MAXS)?);
                    env.call(F_SETSIZE, &[ent(me), vec3(mins), vec3(maxs)])?;
                }
            }
            env.call(F_CHECK_GROUND_HOOK, &[])?;
            if env.global_true(G_BUTTON_JUMP) {
                env.call(F_PLAYER_JUMP, &[])?;
            } else {
                set_flags(env, bitor(flags(env), FLAG_JUMPRELEASED));
                env.call(F_DODGING, &[])?;
            }
            if env.global_float(G_WATERLEVEL) == WATERLEVEL_SWIMMING
                && !on_ladder(env)?
                && env.global_float(G_DEADFLAG) == env.global_float(G_DEAD_NO)
            {
                env.call(F_CHECK_WATER_JUMP, &[])?;
            }
            let plug = env.global(G_PLAYER_PLUG);
            if Vm::truth(plug) && Vm::truth(env.call_function(plug as usize, &[arg(maxspd_mod)])?[0]) {
                break 'body Exit::End;
            }
        }
        let movetype = env.global_float(G_MOVETYPE);
        if movetype == MOVETYPE_NONE || movetype == MOVETYPE_FOLLOW {
            break 'body Exit::Finish;
        }
        let maxspeed = |env: &RuleEnv| env.global_float(G_MAXSPEED) * maxspd_mod;
        if truth(bitand(flags(env), FLAG_WATERJUMP)) {
            // Out of the water: pushed against the wall until it falls,
            // leaves the water or the 2 s pass.
            let movedir = env.field_vec(me, MOVEDIR)?;
            let mut velocity = env.global_vec(G_VELOCITY);
            velocity[0] = movedir[0];
            velocity[1] = movedir[1];
            env.set_global_vec(G_VELOCITY, velocity);
            if env.global_float(G_TELEPORT_TIME) < 0.0 || env.global_float(G_WATERLEVEL) == 0.0 || velocity[2] < 0.0 {
                set_flags(env, bitand(flags(env), !FLAG_WATERJUMP));
                env.set_global_float(G_TELEPORT_TIME, 0.0);
            }
        } else if truth(bitand(flags(env), FLAG_ONGROUND)) && env.global_float(G_GROUND_DOT) <= 0.0 {
            // Walking.
            env.call(F_MAKEVECTORS, &[vec3(scale(Y, env.global_vec(G_V_ANGLE)[1]))])?;
            let wishvel = wish(env, false);
            if env.global_true(G_CPM_HACKS) && env.global_true(G_NOFRICTION) && env.global_true(G_SKIMMING) {
                env.set_global(G_NOFRICTION, env.global(G_SKIMMING));
            }
            let mut v = env.global_vec(G_VELOCITY);
            v[2] = 0.0;
            let f = vlen(v);
            if f > 0.0 {
                let friction = if truth(bitand(flags(env), FLAG_SLICK)) || env.global_float(G_NOFRICTION) > 0.0 {
                    0.0
                } else {
                    env.global_float(G_FRICTION)
                };
                let stopspeed = env.global_float(G_STOPSPEED);
                let f = if f < stopspeed {
                    1.0 - frametime(env) * qdiv(stopspeed, f) * friction
                } else {
                    1.0 - frametime(env) * friction
                };
                let mut velocity = env.global_vec(G_VELOCITY);
                if f > 0.0 {
                    velocity = scale(velocity, f);
                } else {
                    velocity[0] = 0.0;
                    velocity[1] = 0.0;
                }
                env.set_global_vec(G_VELOCITY, velocity);
            }
            let wishdir = normalize(wishvel);
            let mut wishspeed = vlen(wishvel);
            if wishspeed > maxspeed(env) {
                wishspeed = maxspeed(env);
            }
            if env.global_true(G_CROUCH) {
                wishspeed *= 0.5;
            }
            if env.global_float(G_TELEPORT_TIME) <= 0.0 {
                accelerate(env, wishdir, wishspeed, wishspeed, env.global_float(G_ACCELERATE) * maxspd_mod, 1.0, 0.0)?;
            }
            let normal = env.global_vec(G_GROUND_NORMAL);
            if env.global_true(G_ALIGN_TO_GROUND) && normal != UP {
                let velocity = env.global_vec(G_VELOCITY);
                let f = vlen(velocity);
                let velocity = sub(velocity, scale(normal, dot(velocity, normal)));
                env.set_global_vec(G_VELOCITY, scale(normalize(velocity), f));
            }
        } else if truth(bitand(flags(env), FLAG_FLY_SWIM)) {
            // Flying or noclipping.
            let f = 1.0 - frametime(env) * env.global_float(G_FRICTION);
            env.set_global_vec(G_VELOCITY, scale(env.global_vec(G_VELOCITY), f));
            view_vectors(env)?;
            let wishvel = wish(env, true);
            let wishdir = normalize(wishvel);
            let mut wishspeed = vlen(wishvel);
            if wishspeed > maxspeed(env) {
                wishspeed = maxspeed(env);
            }
            if env.global_float(G_TELEPORT_TIME) <= 0.0 {
                accelerate(env, wishdir, wishspeed, wishspeed, env.global_float(G_ACCELERATE) * maxspd_mod, 1.0, 0.0)?;
            }
        } else if env.global_float(G_WATERLEVEL) >= WATERLEVEL_SWIMMING {
            // Swimming.
            set_flags(env, bitand(flags(env), !FLAG_ONGROUND));
            view_vectors(env)?;
            env.set_global_float(G_GRAVITY_FACTOR, 0.0);
            if env.global_true(G_BUTTON_JUMP) {
                let mut m = env.global_vec(G_MOVEMENT);
                m[2] = env.global_float(G_MAXSPEED);
                env.set_global_vec(G_MOVEMENT, m);
            }
            let mut wishvel = wish(env, true);
            let gravity = env.global_float(G_GRAVITY);
            if env.global_float(G_DEADFLAG) == env.global_float(G_DEAD_FREEZE) {
                // Frozen: floats up.
                let accel = env.global_float(G_ACCELERATE);
                if env.global_float(G_WATERLEVEL) >= WATERLEVEL_SWIMMING {
                    accelerate(env, UP, 0.0, gravity * 0.25, accel, 1.0, 0.0)?;
                } else {
                    accelerate(env, UP, gravity * 0.25, gravity * 0.25, accel, 1.0, 0.0)?;
                }
            } else if wishvel == [0.0; 3] {
                // Drifts down; `-sv_gravity` is `0 - sv_gravity`.
                wishvel[2] = (0.0 - gravity) * 0.075;
            }
            let wishdir = normalize(wishvel);
            let mut wishspeed = vlen(wishvel);
            let top = env.global_float(G_MAXWATERSPEED) * maxspd_mod;
            if wishspeed > top {
                wishspeed = env.global_float(G_MAXWATERSPEED) * maxspd_mod;
            }
            let level = if env.global_true(G_WATERFRICTION_USE_LEVEL) { env.global_float(G_WATERLEVEL) - 1.0 } else { 1.0 };
            let f = max(&[0.0, 1.0 - frametime(env) * env.global_float(G_WATERFRICTION) * level]);
            env.set_global_vec(G_VELOCITY, scale(env.global_vec(G_VELOCITY), f));
            accelerate(env, wishdir, wishspeed, wishspeed, env.global_float(G_WATERACCELERATE) * maxspd_mod, 1.0, 0.0)?;
        } else if on_ladder(env)? {
            // On a ladder, or in a water volume made of ladders.
            set_flags(env, bitand(flags(env), !FLAG_ONGROUND));
            view_vectors(env)?;
            let mut wishvel = wish(env, true);
            if env.global_true(G_BUTTON_JUMP) {
                wishvel[2] += env.global_float(G_JUMPVELOCITY);
            }
            env.set_global_float(G_GRAVITY_FACTOR, 0.0);
            let f = max(&[0.0, 1.0 - frametime(env) * env.global_float(G_FRICTION)]);
            env.set_global_vec(G_VELOCITY, scale(env.global_vec(G_VELOCITY), f));
            if env.global_true(G_LADDER_ISWATER) {
                let f = vlen(wishvel);
                let speed = env.global_float(G_LADDER_SPEED);
                if f > speed {
                    wishvel = scale(wishvel, qdiv(speed, f));
                }
                env.set_global(G_WATERTYPE, env.global(G_LADDER_WATERTYPE));
                let top = env.global_float(G_LADDER_TOP);
                let z = env.field_vec(me, ORIGIN)?[2];
                let (mins, maxs) = (env.field_vec(me, MINS)?[2], env.field_vec(me, MAXS)?[2]);
                let level = if z + env.field_vec(me, VIEW_OFS)?[2] < top {
                    WATERLEVEL_SUBMERGED
                } else if z + (mins + maxs) * 0.5 < top {
                    WATERLEVEL_SWIMMING
                } else if z + mins + 1.0 < top {
                    WATERLEVEL_WETFEET
                } else {
                    env.set_global_float(G_WATERTYPE, CONTENT_EMPTY);
                    0.0
                };
                env.set_global_float(G_WATERLEVEL, level);
            }
            let wishdir = normalize(wishvel);
            let mut wishspeed = vlen(wishvel);
            if wishspeed > maxspeed(env) {
                wishspeed = maxspeed(env);
            }
            if env.global_float(G_TELEPORT_TIME) <= 0.0 {
                accelerate(env, wishdir, wishspeed, wishspeed, env.global_float(G_ACCELERATE) * maxspd_mod, 1.0, 0.0)?;
            }
        } else {
            // In the air.
            let maxspd_mod2 = min(&[1.0, maxspd_mod]);
            let maxairspd = env.global_float(G_MAXAIRSPEED) * maxspd_mod;
            let mut airaccel = env.global_float(G_AIRACCELERATE) * maxspd_mod2;
            env.call(F_MAKEVECTORS, &[vec3(scale(Y, env.global_vec(G_V_ANGLE)[1]))])?;
            let wishvel = scale(wish(env, false), maxspd_mod);
            let wishdir = normalize(wishvel);
            let mut wishspeed = vlen(wishvel);
            let mut wishspeed0 = wishspeed;
            if wishspeed0 > maxspeed(env) {
                wishspeed0 = maxspeed(env);
            }
            if wishspeed > maxairspd {
                wishspeed = maxairspd;
            }
            if env.global_true(G_CROUCH) {
                wishspeed *= 0.5;
            }
            if env.global_float(G_TELEPORT_TIME) <= 0.0 {
                let mut airaccelqw = env.global_float(G_AIRACCEL_QW);
                let accelerating = dot(env.global_vec(G_VELOCITY), wishdir) > 0.0;
                let wishspeed2 = wishspeed;
                // CPMA: stopping, and strafing without forward keys.
                let airstop = env.global_float(G_AIRSTOPACCELERATE);
                if truth(airstop) && dot(env.global_vec(G_VELOCITY), wishdir) < 0.0 {
                    airaccel = airstop * maxspd_mod2;
                }
                let m = env.global_vec(G_MOVEMENT);
                if m[0] == 0.0 && m[1] != 0.0 {
                    let strafespeed = env.global_float(G_MAXAIRSTRAFESPEED);
                    if truth(strafespeed) {
                        wishspeed = min(&[wishspeed, strafespeed * maxspd_mod2]);
                        if strafespeed < env.global_float(G_MAXAIRSPEED) {
                            airaccelqw = 1.0;
                        }
                    }
                    let strafeaccel = env.global_float(G_AIRSTRAFEACCELERATE);
                    if truth(strafeaccel) {
                        airaccel = strafeaccel * maxspd_mod2;
                        if strafeaccel > env.global_float(G_AIRACCELERATE) {
                            airaccelqw = 1.0;
                        }
                    }
                }
                if env.global_true(G_TURNACCEL) && accelerating && m[1] == 0.0 && m[0] != 0.0 {
                    env.call(F_AIR_ACCELERATE, &[vec3(wishdir), arg(wishspeed)])?;
                } else {
                    let sidefric = qdiv(env.global_float(G_SIDEWAYS_FRICTION), maxairspd);
                    accelerate(env, wishdir, wishspeed, wishspeed0, airaccel, airaccelqw, sidefric)?;
                }
                if env.global_true(G_AIRCONTROL) {
                    env.call(F_AIRCONTROL, &[vec3(wishdir), arg(wishspeed2)])?;
                }
            }
        }
        Exit::End
    };
    if let Exit::End = exit {
        if truth(bitand(flags(env), FLAG_FLY_SWIM)) {
            if truth(bitand(flags(env), FLAG_SWIM)) {
                // Noclip: straight through.
                let to = add(env.field_vec(me, ORIGIN)?, scale(env.global_vec(G_VELOCITY), frametime(env)));
                env.call(F_SETORIGIN, &[ent(me), vec3(to)])?;
            } else {
                // Flying: no gravity.
                let gravity = env.global(G_GRAVITY);
                env.set_global_float(G_GRAVITY, 0.0);
                env.call(F_MOVE, &[])?;
                env.set_global(G_GRAVITY, gravity);
            }
        } else if env.global_float(G_MOVETYPE) == MOVETYPE_QCWALK {
            env.call(F_MOVE, &[])?;
        }
        env.set_global(G_GRAVITY_FACTOR, gravity_factor_save);
        if env.global_true(G_ADJUST_VIEW_OFFSET) && env.global_true(G_IS_PLAYER) {
            // The view lowered under a ceiling, 2 units below it.
            let ofs = if env.global_true(G_CROUCH) { CROUCH_VIEW_OFS } else { STAND_VIEW_OFS };
            let origin = env.field_vec(me, ORIGIN)?;
            let end = add(add(origin, env.field_vec(me, ofs)?), [0.0, 0.0, 2.0]);
            env.call(F_TRACELINE, &[vec3(origin), vec3(end), arg(WORLDONLY), ent(me)])?;
            if env.global_float(G_TRACE_FRACTION) < 1.0 {
                let view_ofs = sub(sub(env.global_vec(G_TRACE_ENDPOS), env.field_vec(me, ORIGIN)?), [0.0, 0.0, 2.0]);
                env.set_field_vec(me, VIEW_OFS, view_ofs)?;
            }
        }
    }
    env.call(F_END_HOOK, &[])?;
    Ok(Some([env.vm.globals[0]; 3]))
}

/// `physics_player` (`client-server/physics.qc`): a player's physics
/// frame, or with `g_physics_fixed` as many 8 ms frames as the time
/// since the last one holds, the rest kept in
/// `physics_frametime_accumulator` (`frametime` 0.008 during them).
pub(super) const PHYSICS_PLAYER: Rule = Rule {
    function: "physics_player",
    cvar: "sv_rust_physics_player",
    code: 0x89bb92c1e4d3ac05,
    parms: &[],
    returns: 0,
    fields: &[],
    globals: &["g_physics_fixed", "frametime", "physics_frametime_accumulator"],
    calls: &["physics_player_frame"],
    strings: &[],
    run: RuleRun::Acts(physics_player),
};

/// `void(void)`.
fn physics_player(env: &mut RuleEnv, _: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    const G_FIXED: usize = 0;
    const G_FRAMETIME: usize = 1;
    const G_ACCUMULATOR: usize = 2;
    const F_FRAME: usize = 0;
    const STEP: f32 = 0.008;
    if env.global_true(G_FIXED) {
        let oldframetime = env.global(G_FRAMETIME);
        let mut f = env.global_float(G_FRAMETIME) + env.global_float(G_ACCUMULATOR);
        env.set_global_float(G_FRAMETIME, STEP);
        while f >= STEP {
            env.call(F_FRAME, &[])?;
            f -= STEP;
        }
        env.set_global_float(G_ACCUMULATOR, f);
        env.set_global(G_FRAMETIME, oldframetime);
    } else {
        env.call(F_FRAME, &[])?;
    }
    Ok(Some([env.vm.globals[0]; 3]))
}

/// `SV_PlayerPhysics` (`server/physics.qc`'s `physics_player_pre`), the
/// engine's call for each player's move: the teleport timer, the
/// movetype from the match state and the cheats, a bot's thinking and
/// its side or top view keys, then the player loaded into the
/// `physics_*` globals, `physics_player` run (the abilities and the
/// pogostick setting changed around it) and the globals stored back,
/// with a climbing sound.
pub(super) const PHYSICS_PLAYER_PRE: Rule = Rule {
    function: "SV_PlayerPhysics",
    cvar: "sv_rust_physics_player_pre",
    code: 0x159d8ddedbe88b64,
    parms: &[],
    returns: 0,
    fields: &[
        "teleport_time",
        "player_physic",
        "SendFlags",
        "classname",
        "movetype",
        "flags",
        "movement",
        "v_angle",
        "velocity",
        "frametime_accumulator",
        "deadflag",
        "crouch",
        "button2",
        "button5",
        "ladder_time",
        "ladder_entity",
        "gravity",
        "PlayerPhysplug",
        "speed",
        "watertype",
        "origin",
        "maxs",
        "waterlevel",
        "skimming_time",
        "physics_nofriction_time",
        "cpmdoublejump",
        "client_flags",
        "ladder_normal",
        "lastground",
        "playersound_jump",
    ],
    globals: &[
        "self",
        "time",
        "map_starttime",
        "map_restart_active",
        "map_finished",
        "g_sideview",
        "g_topview",
        "g_topview_angles",
        "sv_maxspeed",
        "v_forward",
        "v_right",
        "physics_current_player",
        "physics_flags",
        "physics_velocity",
        "physics_frametime_accumulator",
        "physics_cantjump",
        "physics_deadflag",
        "physics_crouch",
        "physics_button_jump",
        "physics_button_crouch",
        "physics_v_angle",
        "physics_is_player",
        "physics_ladder",
        "physics_ladder_iswater",
        "physics_gravity_factor",
        "physics_teleport_time",
        "physics_plug",
        "physics_ladder_speed",
        "physics_ladder_watertype",
        "physics_ladder_top",
        "physics_movement",
        "physics_movetype",
        "physics_waterlevel",
        "physics_watertype",
        "physics_skimming",
        "physics_nofriction",
        "physics_cpmdoublejump_time",
        "sv_pogostick",
        "physics_ladder_normal",
        "physics_lastflags",
        "FLAG_ONGROUND_OR_SLICK",
    ],
    calls: &[
        "cheat_assign",
        "clienttype",
        "bot_think",
        "makevectors",
        "plugin_physics_player_allowed_to_move",
        "physics_abilities_start",
        "physics_player",
        "physics_abilities_end",
        "sound_random_by_str",
        "player_sound",
    ],
    strings: &["NOCLIP", "FLY"],
    run: RuleRun::Acts(physics_player_pre),
};

/// `void(void)`. `self` is read again after each call, as the program
/// does.
fn physics_player_pre(env: &mut RuleEnv, _: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    const TELEPORT_TIME: usize = 0;
    const PLAYER_PHYSIC: usize = 1;
    const SEND_FLAGS: usize = 2;
    const CLASSNAME: usize = 3;
    const MOVETYPE: usize = 4;
    const FLAGS: usize = 5;
    const MOVEMENT: usize = 6;
    const V_ANGLE: usize = 7;
    const VELOCITY: usize = 8;
    const FRAMETIME_ACCUMULATOR: usize = 9;
    const DEADFLAG: usize = 10;
    const CROUCH: usize = 11;
    const BUTTON_JUMP: usize = 12;
    const BUTTON_CROUCH: usize = 13;
    const LADDER_TIME: usize = 14;
    const LADDER_ENTITY: usize = 15;
    const GRAVITY: usize = 16;
    const PLAYER_PHYSPLUG: usize = 17;
    const SPEED: usize = 18;
    const WATERTYPE: usize = 19;
    const ORIGIN: usize = 20;
    const MAXS: usize = 21;
    const WATERLEVEL: usize = 22;
    const SKIMMING_TIME: usize = 23;
    const NOFRICTION_TIME: usize = 24;
    const CPMDOUBLEJUMP: usize = 25;
    const CLIENT_FLAGS: usize = 26;
    const LADDER_NORMAL: usize = 27;
    const LASTGROUND: usize = 28;
    const PLAYERSOUND_JUMP: usize = 29;

    const G_SELF: usize = 0;
    const G_TIME: usize = 1;
    const G_MAP_STARTTIME: usize = 2;
    const G_MAP_RESTART_ACTIVE: usize = 3;
    const G_MAP_FINISHED: usize = 4;
    const G_SIDEVIEW: usize = 5;
    const G_TOPVIEW: usize = 6;
    const G_TOPVIEW_ANGLES: usize = 7;
    const G_MAXSPEED: usize = 8;
    const G_V_FORWARD: usize = 9;
    const G_V_RIGHT: usize = 10;
    const G_CURRENT_PLAYER: usize = 11;
    const G_FLAGS: usize = 12;
    const G_VELOCITY: usize = 13;
    const G_ACCUMULATOR: usize = 14;
    const G_CANTJUMP: usize = 15;
    const G_DEADFLAG: usize = 16;
    const G_CROUCH: usize = 17;
    const G_BUTTON_JUMP: usize = 18;
    const G_BUTTON_CROUCH: usize = 19;
    const G_V_ANGLE: usize = 20;
    const G_IS_PLAYER: usize = 21;
    const G_LADDER: usize = 22;
    const G_LADDER_ISWATER: usize = 23;
    const G_GRAVITY_FACTOR: usize = 24;
    const G_TELEPORT_TIME: usize = 25;
    const G_PLUG: usize = 26;
    const G_LADDER_SPEED: usize = 27;
    const G_LADDER_WATERTYPE: usize = 28;
    const G_LADDER_TOP: usize = 29;
    const G_MOVEMENT: usize = 30;
    const G_MOVETYPE: usize = 31;
    const G_WATERLEVEL: usize = 32;
    const G_WATERTYPE: usize = 33;
    const G_SKIMMING: usize = 34;
    const G_NOFRICTION: usize = 35;
    const G_CPMDOUBLEJUMP: usize = 36;
    const G_POGOSTICK: usize = 37;
    const G_LADDER_NORMAL: usize = 38;
    const G_LASTFLAGS: usize = 39;
    const G_ONGROUND_OR_SLICK: usize = 40;

    const F_CHEAT_ASSIGN: usize = 0;
    const F_CLIENTTYPE: usize = 1;
    const F_BOT_THINK: usize = 2;
    const F_MAKEVECTORS: usize = 3;
    const F_ALLOWED_TO_MOVE: usize = 4;
    const F_ABILITIES_START: usize = 5;
    const F_PLAYER: usize = 6;
    const F_ABILITIES_END: usize = 7;
    const F_SOUND_RANDOM: usize = 8;
    const F_PLAYER_SOUND: usize = 9;

    const S_NOCLIP: usize = 0;
    const S_FLY: usize = 1;

    // The program's constants.
    const MOVETYPE_NONE: f32 = 0.0;
    const MOVETYPE_FLY: f32 = 5.0;
    const MOVETYPE_NOCLIP: f32 = 8.0;
    const MOVETYPE_FOLLOW: f32 = 12.0;
    const MOVETYPE_QCWALK: f32 = 128.0;
    const FLAG_FLY: f32 = 1.0;
    const FLAG_SWIM: f32 = 2.0;
    /// `~FLAG_FLY`, `~FLAG_SWIM`, `~FLAG_ONGROUND`.
    const NOT_FLY: i32 = -2;
    const NOT_SWIM: i32 = -3;
    const NOT_ONGROUND: i32 = -513;
    const FLAG_CLIMB: i32 = 1_048_576;
    const CLIENT_FLAG_NOPOGOSTICK: i32 = 64;
    const CLIENTTYPE_BOT: f32 = 2.0;

    let me = |env: &RuleEnv| env.global(G_SELF);
    let time = |env: &RuleEnv| env.global_float(G_TIME);
    let flags_and = |env: &mut RuleEnv, mask: i32| -> anyhow::Result<()> {
        let e = env.global(G_SELF);
        let f = bitand(env.field_float(e, FLAGS)?, mask);
        env.set_field_float(e, FLAGS, f)
    };
    let cheat = |env: &mut RuleEnv, flag: f32, text: usize| -> anyhow::Result<()> {
        let e = env.global(G_SELF);
        let field = [env.field_ofs(FLAGS), 0, 0];
        let text = env.string(text);
        env.call(F_CHEAT_ASSIGN, &[ent(e), field, arg(flag), text])?;
        Ok(())
    };

    // The teleport timer runs out.
    let e = me(env);
    let teleport = env.field_float(e, TELEPORT_TIME)?;
    if truth(teleport) && time(env) > teleport {
        env.set_field_float(e, TELEPORT_TIME, 0.0)?;
    }
    let mut pogostick_save = 0u32;
    let physic = env.field(e, PLAYER_PHYSIC)?;
    if Vm::truth(physic) {
        let f = bitor(env.field_float(physic, SEND_FLAGS)?, 4);
        env.set_field_float(physic, SEND_FLAGS, f)?;
    }

    if env.field_is(e, CLASSNAME, b"player")? {
        // Allowed to move once the match runs (or restarts), not after
        // it, and when no plugin holds it.
        let mut allowed = false;
        let started = time(env) >= env.global_float(G_MAP_STARTTIME) || env.global_true(G_MAP_RESTART_ACTIVE);
        if started && !env.global_true(G_MAP_FINISHED) && Vm::truth(env.call(F_ALLOWED_TO_MOVE, &[])?[0]) {
            allowed = true;
        }
        let movetype = env.field_float(me(env), MOVETYPE)?;
        if movetype == MOVETYPE_NOCLIP {
            flags_and(env, NOT_FLY)?;
            cheat(env, FLAG_SWIM, S_NOCLIP)?;
            env.set_field_float(me(env), MOVETYPE, MOVETYPE_QCWALK)?;
        } else if movetype == MOVETYPE_FLY {
            flags_and(env, NOT_SWIM)?;
            cheat(env, FLAG_FLY, S_FLY)?;
            env.set_field_float(me(env), MOVETYPE, MOVETYPE_QCWALK)?;
        } else if movetype == MOVETYPE_FOLLOW {
        } else if allowed {
            env.set_field_float(me(env), MOVETYPE, MOVETYPE_QCWALK)?;
        } else {
            env.set_global_vec(G_VELOCITY, [0.0; 3]);
            env.set_field_float(me(env), MOVETYPE, MOVETYPE_NONE)?;
        }
    } else if env.field_is(e, CLASSNAME, b"observer")? {
        env.set_field_float(e, MOVETYPE, MOVETYPE_QCWALK)?;
        let f = bitor(env.field_float(e, FLAGS)?, FLAG_SWIM as i32);
        env.set_field_float(e, FLAGS, f)?;
        flags_and(env, NOT_ONGROUND)?;
    }

    if f32::from_bits(env.call(F_CLIENTTYPE, &[ent(me(env))])?[0]) == CLIENTTYPE_BOT {
        env.call(F_BOT_THINK, &[])?;
        if env.global_true(G_SIDEVIEW) {
            // The bot's keys turned for the side view: forward and back
            // along the view's side, up and down as forward and back.
            let e = me(env);
            if env.field_vec(e, MOVEMENT)? != [0.0; 3] {
                let mut m = env.field_vec(e, MOVEMENT)?;
                m[1] = 0.0;
                env.set_field_vec(e, MOVEMENT, m)?;
                let angle = env.field_vec(e, V_ANGLE)?;
                env.call(F_MAKEVECTORS, &[vec3(angle)])?;
                let e = me(env);
                let f: f32 = if env.global_vec(G_V_FORWARD)[0] > 0.0 { 1.0 } else { -1.0 };
                let mut m = env.field_vec(e, MOVEMENT)?;
                let speed = env.global_float(G_MAXSPEED);
                if m[0] > 0.0 {
                    m[1] = f * speed;
                } else if m[0] < 0.0 {
                    m[1] = (0.0 - f) * speed;
                }
                m[0] = 0.0;
                if m[2] > 0.0 {
                    m[0] = speed;
                } else if m[2] < 0.0 {
                    m[0] = 0.0 - speed;
                }
                m[2] = 0.0;
                env.set_field_vec(e, MOVEMENT, m)?;
            }
        } else if env.global_true(G_TOPVIEW) {
            // Turned to the top view's angle; the view is the last
            // player's `physics_v_angle`, as the program reads it.
            let e = me(env);
            if env.field_vec(e, MOVEMENT)? != [0.0; 3] {
                let yaw = env.global_vec(G_TOPVIEW_ANGLES)[1];
                let angle = add(sub([0.0; 3], env.global_vec(G_V_ANGLE)), [yaw * 0.0, yaw * 1.0, yaw * 0.0]);
                env.call(F_MAKEVECTORS, &[vec3(angle)])?;
                let e = me(env);
                let m = env.field_vec(e, MOVEMENT)?;
                let turned = sub(scale(env.global_vec(G_V_RIGHT), m[1]), scale(env.global_vec(G_V_FORWARD), m[0]));
                let moved = add(turned, [m[2] * 0.0, m[2] * 0.0, m[2] * 1.0]);
                env.set_field_vec(e, MOVEMENT, moved)?;
            }
        }
    }

    // The player into the globals.
    let e = me(env);
    env.set_global(G_CURRENT_PLAYER, e);
    env.set_global(G_FLAGS, env.field(e, FLAGS)?);
    env.set_global_vec(G_VELOCITY, env.field_vec(e, VELOCITY)?);
    env.set_global(G_ACCUMULATOR, env.field(e, FRAMETIME_ACCUMULATOR)?);
    env.set_global(G_CANTJUMP, env.field(e, DEADFLAG)?);
    env.set_global(G_DEADFLAG, env.field(e, DEADFLAG)?);
    env.set_global(G_CROUCH, env.field(e, CROUCH)?);
    env.set_global(G_BUTTON_JUMP, env.field(e, BUTTON_JUMP)?);
    env.set_global(G_BUTTON_CROUCH, env.field(e, BUTTON_CROUCH)?);
    env.set_global_vec(G_V_ANGLE, env.field_vec(e, V_ANGLE)?);
    let is_player = env.field_is(e, CLASSNAME, b"player")?;
    env.set_global_float(G_IS_PLAYER, if is_player { 1.0 } else { 0.0 });
    let on_ladder = time(env) < env.field_float(e, LADDER_TIME)?;
    env.set_global_float(G_LADDER, if on_ladder { 1.0 } else { 0.0 });
    let ladder = env.field(e, LADDER_ENTITY)?;
    let water = env.field_is(ladder, CLASSNAME, b"func_water")?;
    env.set_global_float(G_LADDER_ISWATER, if water { 1.0 } else { 0.0 });
    let gravity = env.field(e, GRAVITY)?;
    env.set_global(G_GRAVITY_FACTOR, if Vm::truth(gravity) { gravity } else { 1.0f32.to_bits() });
    env.set_global_float(G_TELEPORT_TIME, env.field_float(e, TELEPORT_TIME)? - time(env));
    env.set_global(G_PLUG, env.field(e, PLAYER_PHYSPLUG)?);
    if env.global_true(G_LADDER_ISWATER) {
        let ladder = env.field(e, LADDER_ENTITY)?;
        env.set_global(G_LADDER_SPEED, env.field(ladder, SPEED)?);
        env.set_global(G_LADDER_WATERTYPE, env.field(ladder, WATERTYPE)?);
        let top = env.field_vec(ladder, ORIGIN)?[2] + env.field_vec(ladder, MAXS)?[2];
        env.set_global_float(G_LADDER_TOP, top);
    }
    env.set_global_vec(G_MOVEMENT, env.field_vec(e, MOVEMENT)?);
    env.set_global(G_MOVETYPE, env.field(e, MOVETYPE)?);
    env.set_global(G_WATERLEVEL, env.field(e, WATERLEVEL)?);
    env.set_global(G_WATERTYPE, env.field(e, WATERTYPE)?);
    env.set_global(G_SKIMMING, env.field(e, SKIMMING_TIME)?);
    env.set_global(G_NOFRICTION, env.field(e, NOFRICTION_TIME)?);
    env.set_global(G_CPMDOUBLEJUMP, env.field(e, CPMDOUBLEJUMP)?);
    if truth(bitand(env.field_float(e, CLIENT_FLAGS)?, CLIENT_FLAG_NOPOGOSTICK)) {
        pogostick_save = env.global(G_POGOSTICK);
        env.set_global_float(G_POGOSTICK, 0.0);
    }

    // The move.
    env.call(F_ABILITIES_START, &[])?;
    let e = me(env);
    env.set_global_vec(G_LADDER_NORMAL, env.field_vec(e, LADDER_NORMAL)?);
    env.call(F_PLAYER, &[])?;
    let e = me(env);
    env.set_field_vec(e, LADDER_NORMAL, env.global_vec(G_LADDER_NORMAL))?;
    env.call(F_ABILITIES_END, &[])?;
    if Vm::truth(pogostick_save) {
        env.set_global(G_POGOSTICK, pogostick_save);
    }

    // The globals back into the player.
    let e = me(env);
    env.set_field(e, FRAMETIME_ACCUMULATOR, env.global(G_ACCUMULATOR))?;
    if truth(bitand(env.global_float(G_FLAGS), env.global_float(G_ONGROUND_OR_SLICK) as i32)) {
        env.set_field(e, LASTGROUND, env.global(G_TIME))?;
    }
    env.set_field_float(e, TELEPORT_TIME, time(env) + env.global_float(G_TELEPORT_TIME))?;
    env.set_field(e, NOFRICTION_TIME, env.global(G_NOFRICTION))?;
    env.set_field(e, CROUCH, env.global(G_CROUCH))?;
    if truth(bitand(env.global_float(G_FLAGS), FLAG_CLIMB)) && !truth(bitand(env.global_float(G_LASTFLAGS), FLAG_CLIMB)) {
        // Starting to climb: a jump sound.
        let sounds = env.field(e, PLAYERSOUND_JUMP)?;
        let sound = env.call(F_SOUND_RANDOM, &[[sounds, 0, 0]])?;
        let e = me(env);
        env.call(F_PLAYER_SOUND, &[ent(e), arg(CHAN_PLAYER), [sound[0], 0, 0], arg(VOL_BASE), arg(ATTN_NORM)])?;
    }
    let e = me(env);
    env.set_field(e, FLAGS, env.global(G_FLAGS))?;
    env.set_field_vec(e, VELOCITY, env.global_vec(G_VELOCITY))?;
    env.set_field(e, WATERLEVEL, env.global(G_WATERLEVEL))?;
    env.set_field(e, WATERTYPE, env.global(G_WATERTYPE))?;
    env.set_field(e, CPMDOUBLEJUMP, env.global(G_CPMDOUBLEJUMP))?;
    env.set_field(e, SKIMMING_TIME, env.global(G_SKIMMING))?;
    env.set_global(G_CURRENT_PLAYER, 0);
    Ok(Some([env.vm.globals[0]; 3]))
}

/// `EndFrame` (`world_frame_end`, `server/world.qc`): at the end of
/// each frame, each real client (`FL_CLIENT`, `clienttype` 1, among the
/// first `client_max_count` entities in use) hears its hit sound of the
/// frame: the one of the player it watches when spectating; the typing
/// hit (`misc/typehit.wav`) first, else the client's hit effect
/// (`NET_TE_CSQC_HIT`). Then every client's are cleared, and the
/// players' places recorded for the antilag (`antilag_record`, at the
/// next frame's time). `self` is left past the last client, as the
/// QuakeC's loop leaves it. Switched by `sv_rust_frame_end`.
pub(super) const END_FRAME: Rule = Rule {
    function: "EndFrame",
    cvar: "sv_rust_frame_end",
    code: 0x0bba1c68553a1cfb,
    parms: &[],
    returns: 0,
    fields: &["flags", "clientcamera", "typehitsound", "hitsound"],
    globals: &["self", "client_max_count", "msg_entity", "MSG_ONE", "SVC_TEMPENTITY", "time", "frametime"],
    calls: &["nextent", "vm_num_for_edict", "clienttype", "sound_play2", "vm_WriteByte", "antilag_record"],
    strings: &["misc/typehit.wav"],
    run: RuleRun::Acts(end_frame),
};

/// `void(void)`.
fn end_frame(env: &mut RuleEnv, _: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    const FLAGS: usize = 0;
    const CLIENTCAMERA: usize = 1;
    const TYPEHITSOUND: usize = 2;
    const HITSOUND: usize = 3;
    const G_SELF: usize = 0;
    const G_CLIENT_MAX_COUNT: usize = 1;
    const G_MSG_ENTITY: usize = 2;
    const G_MSG_ONE: usize = 3;
    const G_SVC_TEMPENTITY: usize = 4;
    const G_TIME: usize = 5;
    const G_FRAMETIME: usize = 6;
    const F_NEXTENT: usize = 0;
    const F_NUM_FOR_EDICT: usize = 1;
    const F_CLIENTTYPE: usize = 2;
    const F_SOUND_PLAY2: usize = 3;
    const F_WRITEBYTE: usize = 4;
    const F_ANTILAG_RECORD: usize = 5;
    const S_TYPEHIT: usize = 0;
    /// `FL_CLIENT`, `CLIENTTYPE_REAL`, `NET_TE_CSQC_HIT`.
    const FL_CLIENT: i32 = 8;
    const CLIENTTYPE_REAL: f32 = 1.0;
    const TE_CSQC_HIT: f32 = 118.0;
    // `for (self = world; (self = nextent(self)) && num_for_edict(self)
    // <= client_max_count; )`, `self` the global all along.
    let next_client = |env: &mut RuleEnv| -> anyhow::Result<bool> {
        let e = env.call(F_NEXTENT, &[ent(env.global(G_SELF))])?[0];
        env.set_global(G_SELF, e);
        Ok(Vm::truth(e) && f32::from_bits(env.call(F_NUM_FOR_EDICT, &[ent(e)])?[0]) <= env.global_float(G_CLIENT_MAX_COUNT))
    };
    env.set_global(G_SELF, 0);
    while next_client(env)? {
        let me = env.global(G_SELF);
        if bitand(env.field_float(me, FLAGS)?, FL_CLIENT) == 0.0 || f32::from_bits(env.call(F_CLIENTTYPE, &[ent(me)])?[0]) != CLIENTTYPE_REAL {
            continue;
        }
        let camera = env.field(me, CLIENTCAMERA)?;
        // A spectator hears the player it watches.
        let heard = if camera != me { camera } else { me };
        if env.field_true(heard, TYPEHITSOUND)? {
            env.call(F_SOUND_PLAY2, &[ent(me), env.string(S_TYPEHIT)])?;
        } else if env.field_true(heard, HITSOUND)? {
            env.set_global(G_MSG_ENTITY, me);
            env.call(F_WRITEBYTE, &[arg(env.global_float(G_MSG_ONE)), arg(env.global_float(G_SVC_TEMPENTITY))])?;
            env.call(F_WRITEBYTE, &[arg(env.global_float(G_MSG_ONE)), arg(TE_CSQC_HIT)])?;
        }
    }
    env.set_global(G_SELF, 0);
    while next_client(env)? {
        let me = env.global(G_SELF);
        if bitand(env.field_float(me, FLAGS)?, FL_CLIENT) != 0.0 {
            env.set_field_float(me, HITSOUND, 0.0)?;
            env.set_field_float(me, TYPEHITSOUND, 0.0)?;
        }
    }
    let at = env.global_float(G_TIME) + env.global_float(G_FRAMETIME);
    env.call(F_ANTILAG_RECORD, &[arg(at)])?;
    Ok(Some([env.vm.globals[0]; 3]))
}

/// `StartFrame` (`world_frame_start`, `server/world.qc`): at the start
/// of each frame, the extended responses, the slow motion and the
/// projectiles' checks are updated; each entity moving by the QuakeC
/// (`VM_MOVETYPE_QCWALK`) whose think is due runs it (`nextthink`
/// cleared first, `self` the entity, put back after); then, unless the
/// server redirects its players elsewhere (`world_redirection_think`),
/// the entities waiting for their setup, `sys_ticrate`, the creatures'
/// frame, the game's rules, the plugins' frame start and the bots.
/// Switched by `sv_rust_frame_start`.
pub(super) const START_FRAME: Rule = Rule {
    function: "StartFrame",
    cvar: "sv_rust_frame_start",
    code: 0xc3292718d1eaf073,
    parms: &[],
    returns: 0,
    fields: &["movetype", "think", "nextthink"],
    globals: &["self", "time", "sys_ticrate"],
    calls: &[
        "extresponse_update",
        "slowmo_update",
        "projectile_check",
        "findfloat",
        "world_redirection_think",
        "entity_initialize_run",
        "cvar",
        "world_creature_frame",
        "world_check_rules",
        "plugin_chain_world_frame_start",
        "bot_serverframe",
    ],
    strings: &["sys_ticrate"],
    run: RuleRun::Acts(start_frame),
};

/// `void(void)`.
fn start_frame(env: &mut RuleEnv, _: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    const MOVETYPE: usize = 0;
    const THINK: usize = 1;
    const NEXTTHINK: usize = 2;
    const G_SELF: usize = 0;
    const G_TIME: usize = 1;
    const G_TICRATE: usize = 2;
    const F_EXTRESPONSE: usize = 0;
    const F_SLOWMO: usize = 1;
    const F_PROJECTILE_CHECK: usize = 2;
    const F_FINDFLOAT: usize = 3;
    const F_REDIRECTION: usize = 4;
    const F_INITIALIZE: usize = 5;
    const F_CVAR: usize = 6;
    const F_CREATURES: usize = 7;
    const F_RULES: usize = 8;
    const F_PLUGINS: usize = 9;
    const F_BOTS: usize = 10;
    const S_TICRATE: usize = 0;
    /// `VM_MOVETYPE_QCWALK`.
    const QCWALK: f32 = 128.0;
    let done = Ok(Some([env.vm.globals[0]; 3]));
    env.call(F_EXTRESPONSE, &[])?;
    env.call(F_SLOWMO, &[])?;
    env.call(F_PROJECTILE_CHECK, &[])?;
    let oldself = env.global(G_SELF);
    let movetype = env.field_ofs(MOVETYPE);
    let mut e = 0;
    loop {
        e = env.call(F_FINDFLOAT, &[ent(e), [movetype, 0, 0], arg(QCWALK)])?[0];
        if !Vm::truth(e) {
            break;
        }
        if Vm::truth(env.field(e, THINK)?) && env.field_true(e, NEXTTHINK)? && env.field_float(e, NEXTTHINK)? <= env.global_float(G_TIME) {
            env.set_global(G_SELF, e);
            env.set_field_float(e, NEXTTHINK, 0.0)?;
            let think = env.field(env.global(G_SELF), THINK)?;
            env.call_function(think as usize, &[])?;
        }
    }
    env.set_global(G_SELF, oldself);
    if Vm::truth(env.call(F_REDIRECTION, &[])?[0]) {
        return done;
    }
    env.call(F_INITIALIZE, &[])?;
    let ticrate = env.call(F_CVAR, &[env.string(S_TICRATE)])?[0];
    env.set_global(G_TICRATE, ticrate);
    env.call(F_CREATURES, &[])?;
    env.call(F_RULES, &[])?;
    env.call(F_PLUGINS, &[])?;
    env.call(F_BOTS, &[])?;
    done
}

/// `world_creature_frame` (`server/world.qc`): each frame, every
/// creature (`iscreature`) not in noclip:
/// - in water: marked `FLAG_INWATER` (its water damage due at once);
///   not under: a gasp when its air ran low (under 9 s left), its air
///   back to 12 s, a splash (`misc/outwater.wav`) when it moves through
///   shallow water above 220 units/s (at most every 1.5 s); under, out
///   of air and alive: drowning (5, `DEATH_DROWN`, every 0.5 s); every
///   0.1 s, lava (`g_lava_damage_factor` and fire by `g_lava_fire_*`
///   per water level) or slime (2 per level) hurts, with its sound at
///   most every 0.5 s;
/// - out of water: the mark cleared and its air back to 12 s;
/// - then falling damage from the speed lost since the last frame:
///   less `g_balance_falldamage_minspeed` (`_deadminspeed` for the
///   dead) times `g_balance_falldamage_factor`, at most
///   `g_balance_falldamage_maxdamage` for the living (`DEATH_FALL`).
///
/// `self` is each creature in turn, put back after. Switched by
/// `sv_rust_creature_frame`.
pub(super) const WORLD_CREATURE_FRAME: Rule = Rule {
    function: "world_creature_frame",
    cvar: "sv_rust_creature_frame",
    code: 0x63ff4d0084279c28,
    parms: &[],
    returns: 0,
    fields: &[
        "iscreature",
        "movetype",
        "waterlevel",
        "flags",
        "air_finished",
        "playersound_gasp",
        "nextstep",
        "velocity",
        "dmgtime",
        "watertype",
        "watersound_finished",
        "origin",
        "oldvelocity",
        "deadflag",
        "pain_finished",
    ],
    globals: &[
        "self",
        "time",
        "g_lava_damage_factor",
        "DEATH_LAVA",
        "g_lava_fire_factor",
        "g_lava_fire_time",
        "DEATH_SLIME",
        "DEATH_DROWN",
        "g_balance_falldamage_deadminspeed",
        "g_balance_falldamage_factor",
        "g_balance_falldamage_minspeed",
        "g_balance_falldamage_maxdamage",
        "DEATH_FALL",
    ],
    calls: &["findfloat", "sound_random_by_str", "vm_sound", "damage", "fire_add_damage"],
    strings: &["misc/outwater.wav", "player/lava.wav", "player/slime.wav"],
    run: RuleRun::Acts(world_creature_frame),
};

/// `void(void)`.
fn world_creature_frame(env: &mut RuleEnv, _: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    const ISCREATURE: usize = 0;
    const MOVETYPE: usize = 1;
    const WATERLEVEL: usize = 2;
    const FLAGS: usize = 3;
    const AIR_FINISHED: usize = 4;
    const PLAYERSOUND_GASP: usize = 5;
    const NEXTSTEP: usize = 6;
    const VELOCITY: usize = 7;
    const DMGTIME: usize = 8;
    const WATERTYPE: usize = 9;
    const WATERSOUND_FINISHED: usize = 10;
    const ORIGIN: usize = 11;
    const OLDVELOCITY: usize = 12;
    const DEADFLAG: usize = 13;
    const PAIN_FINISHED: usize = 14;
    const G_SELF: usize = 0;
    const G_TIME: usize = 1;
    const G_LAVA_DAMAGE: usize = 2;
    const G_DEATH_LAVA: usize = 3;
    const G_LAVA_FIRE: usize = 4;
    const G_LAVA_FIRE_TIME: usize = 5;
    const G_DEATH_SLIME: usize = 6;
    const G_DEATH_DROWN: usize = 7;
    const G_FALL_DEADMINSPEED: usize = 8;
    const G_FALL_FACTOR: usize = 9;
    const G_FALL_MINSPEED: usize = 10;
    const G_FALL_MAXDAMAGE: usize = 11;
    const G_DEATH_FALL: usize = 12;
    const F_FINDFLOAT: usize = 0;
    const F_SOUND_RANDOM: usize = 1;
    const F_SOUND: usize = 2;
    const F_DAMAGE: usize = 3;
    const F_FIRE_ADD_DAMAGE: usize = 4;
    const S_OUTWATER: usize = 0;
    const S_LAVA: usize = 1;
    const S_SLIME: usize = 2;
    /// `VM_MOVETYPE_NOCLIP`, `FLAG_INWATER`, `VM_WATERLEVEL_SUBMERGED`,
    /// `CONTENT_LAVA`, `CONTENT_SLIME`; `VOL_BASE * 0.25` as folded.
    const NOCLIP: f32 = 8.0;
    const FLAG_INWATER: i32 = 16;
    const SUBMERGED: f32 = 3.0;
    const CONTENT_LAVA: f32 = -5.0;
    const CONTENT_SLIME: f32 = -4.0;
    const VOL_SPLASH: f32 = 0.175;
    let oldself = env.global(G_SELF);
    let iscreature = env.field_ofs(ISCREATURE);
    let next = |env: &mut RuleEnv, e: u32| -> anyhow::Result<u32> { Ok(env.call(F_FINDFLOAT, &[ent(e), [iscreature, 0, 0], arg(1.0)])?[0]) };
    let world = [0u32; 3];
    let zero = [0u32; 3];
    let first = next(env, 0)?;
    env.set_global(G_SELF, first);
    // `self` read from the global each time, as the QuakeC does.
    let me = |env: &RuleEnv| env.global(G_SELF);
    let time = |env: &RuleEnv| env.global_float(G_TIME);
    let hurt = |env: &mut RuleEnv, amount: f32, death: usize| -> anyhow::Result<()> {
        let s = me(env);
        let origin = env.field_vector(s, ORIGIN)?;
        env.call(F_DAMAGE, &[ent(s), world, world, arg(amount), arg(env.global_float(death)), origin, zero])?;
        Ok(())
    };
    while Vm::truth(me(env)) {
        if env.field_float(me(env), MOVETYPE)? != NOCLIP {
            if env.field_true(me(env), WATERLEVEL)? {
                if bitand(env.field_float(me(env), FLAGS)?, FLAG_INWATER) == 0.0 {
                    let flags = bitor(env.field_float(me(env), FLAGS)?, FLAG_INWATER);
                    env.set_field_float(me(env), FLAGS, flags)?;
                    env.set_field_float(me(env), DMGTIME, time(env) - 0.1)?;
                }
                if env.field_float(me(env), WATERLEVEL)? != SUBMERGED {
                    if env.field_float(me(env), AIR_FINISHED)? < time(env) + 9.0 {
                        let gasp = env.call(F_SOUND_RANDOM, &[[env.field(me(env), PLAYERSOUND_GASP)?, 0, 0]])?[0];
                        env.call(F_SOUND, &[ent(me(env)), arg(CHAN_PLAYER), [gasp, 0, 0], arg(VOL_BASE), arg(ATTN_NORM)])?;
                        env.set_field_float(me(env), NEXTSTEP, time(env) + 1.5)?;
                    }
                    env.set_field_float(me(env), AIR_FINISHED, time(env) + 12.0)?;
                    if env.field_float(me(env), NEXTSTEP)? < time(env)
                        && env.field_float(me(env), WATERLEVEL)? < SUBMERGED
                        && vlen(env.field_vec(me(env), VELOCITY)?) > 220.0
                    {
                        env.set_field_float(me(env), NEXTSTEP, time(env) + 1.5)?;
                        env.call(F_SOUND, &[ent(me(env)), arg(CHAN_PLAYER), env.string(S_OUTWATER), arg(VOL_SPLASH), arg(ATTN_NORM)])?;
                    }
                } else if env.field_float(me(env), AIR_FINISHED)? < time(env)
                    && !env.field_true(me(env), DEADFLAG)?
                    && env.field_float(me(env), PAIN_FINISHED)? < time(env)
                {
                    hurt(env, 5.0, G_DEATH_DROWN)?;
                    env.set_field_float(me(env), PAIN_FINISHED, time(env) + 0.5)?;
                }
                if env.field_float(me(env), DMGTIME)? < time(env) {
                    let dmgtime = env.field_float(me(env), DMGTIME)? + 0.1;
                    env.set_field_float(me(env), DMGTIME, dmgtime)?;
                    let watertype = env.field_float(me(env), WATERTYPE)?;
                    let sound = if watertype == CONTENT_LAVA {
                        Some(S_LAVA)
                    } else if watertype == CONTENT_SLIME {
                        Some(S_SLIME)
                    } else {
                        None
                    };
                    if let Some(sound) = sound {
                        if env.field_float(me(env), WATERSOUND_FINISHED)? < time(env) {
                            env.set_field_float(me(env), WATERSOUND_FINISHED, time(env) + 0.5)?;
                            env.call(F_SOUND, &[ent(me(env)), arg(CHAN_PLAYER), env.string(sound), arg(VOL_BASE), arg(ATTN_NORM)])?;
                        }
                        if sound == S_LAVA {
                            let amount = env.global_float(G_LAVA_DAMAGE) * env.field_float(me(env), WATERLEVEL)?;
                            hurt(env, amount, G_DEATH_LAVA)?;
                            let fire = env.global_float(G_LAVA_FIRE) * env.field_float(me(env), WATERLEVEL)?;
                            let s = me(env);
                            env.call(F_FIRE_ADD_DAMAGE, &[ent(s), world, arg(fire), arg(env.global_float(G_LAVA_FIRE_TIME)), arg(env.global_float(G_DEATH_LAVA))])?;
                        } else {
                            let amount = 2.0 * env.field_float(me(env), WATERLEVEL)?;
                            hurt(env, amount, G_DEATH_SLIME)?;
                        }
                    }
                }
            } else {
                if bitand(env.field_float(me(env), FLAGS)?, FLAG_INWATER) != 0.0 {
                    let flags = bitand(env.field_float(me(env), FLAGS)?, !FLAG_INWATER);
                    env.set_field_float(me(env), FLAGS, flags)?;
                    env.set_field_float(me(env), DMGTIME, 0.0)?;
                }
                env.set_field_float(me(env), AIR_FINISHED, time(env) + 12.0)?;
            }
            // Falling damage: the speed lost since the last frame.
            let lost = vlen(env.field_vec(me(env), OLDVELOCITY)?) - vlen(env.field_vec(me(env), VELOCITY)?);
            if lost > 0.0 {
                let dm = if env.field_true(me(env), DEADFLAG)? {
                    (lost - env.global_float(G_FALL_DEADMINSPEED)) * env.global_float(G_FALL_FACTOR)
                } else {
                    min(&[(lost - env.global_float(G_FALL_MINSPEED)) * env.global_float(G_FALL_FACTOR), env.global_float(G_FALL_MAXDAMAGE)])
                };
                if dm > 0.0 {
                    hurt(env, dm, G_DEATH_FALL)?;
                }
            }
            let v = env.field_vector(me(env), VELOCITY)?;
            env.set_field_vec(me(env), OLDVELOCITY, v.map(f32::from_bits))?;
        }
        let e = next(env, me(env))?;
        env.set_global(G_SELF, e);
    }
    env.set_global(G_SELF, oldself);
    Ok(Some([env.vm.globals[0]; 3]))
}
