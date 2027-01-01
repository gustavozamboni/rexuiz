//! Warp zones, `client-server/warpzone.qc` (shared with the client's
//! QuakeC) and `server/warpzone.qc`: their transforms (angles and shift
//! accumulated through several zones), the traces through them, finding
//! a zone from a box, and their particles' trails. Behind
//! `sv_rust_warpzones`.
//!
//! The QuakeC calls the transforms through function globals (a `_stub`
//! until `warpzone_init` puts the `_real` one in): the rules call them
//! the same way, by the global's name.

use super::{arg, ent, float, qdiv, vec3};
use crate::vm::{Rule, RuleEnv, RuleRun, Vm};
use rexuiz_game::quakec::{add, dot, sub};

/// `VM_SOLID_TRIGGER`, `VM_SOLID_BSP`, `VM_SOLID_NOT`.
const SOLID_TRIGGER: f32 = 1.0;
const SOLID_BSP: f32 = 4.0;
const SOLID_NOT: f32 = 0.0;
/// `TRACE_MOVE_NOMONSTERS`.
const MOVE_NOMONSTERS: f32 = 1.0;

/// A void function's result: the return slot left as it is.
fn void(env: &RuleEnv) -> anyhow::Result<Option<[u32; 3]>> {
    Ok(Some([env.vm.globals[0]; 3]))
}

fn vector(v: [u32; 3]) -> [f32; 3] {
    v.map(f32::from_bits)
}

/// `void(entity acc) warpzone_accumulator_clear`: no turn, no shift.
pub(super) const WARPZONE_ACCUMULATOR_CLEAR: Rule = Rule {
    function: "warpzone_accumulator_clear",
    cvar: "sv_rust_warpzones",
    code: 0x8da8c847172532ae,
    parms: &[1],
    returns: 0,
    fields: &["warpzone_transform", "warpzone_shift"],
    globals: &[],
    calls: &[],
    strings: &[],
    run: RuleRun::Acts(|env, args| {
        env.set_field_vec(args[0][0], 0, [0.0; 3])?;
        env.set_field_vec(args[0][0], 1, [0.0; 3])?;
        void(env)
    }),
};

/// Adds the transform `t` and shift `s` after the accumulator's own:
/// `anglestransform_multiply` and `_get_post_shift`, both from the
/// accumulator's values before the change.
fn accumulate(env: &mut RuleEnv, acc: u32, t: [u32; 3], s: [u32; 3]) -> anyhow::Result<()> {
    const TRANSFORM: usize = 0;
    const SHIFT: usize = 1;
    const F_MULTIPLY: usize = 0;
    const F_POST_SHIFT: usize = 1;
    let tr = env.call(F_MULTIPLY, &[t, vec3(env.field_vec(acc, TRANSFORM)?)])?;
    let st = env.call(F_POST_SHIFT, &[t, s, vec3(env.field_vec(acc, TRANSFORM)?), vec3(env.field_vec(acc, SHIFT)?)])?;
    env.set_field_vec(acc, TRANSFORM, vector(tr))?;
    env.set_field_vec(acc, SHIFT, vector(st))
}

/// `void(entity acc, vector t, vector s)
/// warpzone_accumulator_add_transform`: `t` then `s` after the
/// accumulator's transform.
pub(super) const WARPZONE_ACCUMULATOR_ADD_TRANSFORM: Rule = Rule {
    function: "warpzone_accumulator_add_transform",
    cvar: "sv_rust_warpzones",
    code: 0x8476e0c869dc4347,
    parms: &[1, 3, 3],
    returns: 0,
    fields: &["warpzone_transform", "warpzone_shift"],
    globals: &[],
    calls: &["anglestransform_multiply", "anglestransform_multiply_get_post_shift"],
    strings: &[],
    run: RuleRun::Acts(|env, args| {
        accumulate(env, args[0][0], args[1], args[2])?;
        void(env)
    }),
};

/// `void(entity acc, entity wz) warpzone_accumulator_add`: a zone's
/// transform and shift after the accumulator's.
pub(super) const WARPZONE_ACCUMULATOR_ADD: Rule = Rule {
    function: "warpzone_accumulator_add",
    cvar: "sv_rust_warpzones",
    code: 0xa03eb02f1c5ebed2,
    parms: &[1, 1],
    returns: 0,
    fields: &["warpzone_transform", "warpzone_shift"],
    globals: &[],
    calls: &["anglestransform_multiply", "anglestransform_multiply_get_post_shift"],
    strings: &[],
    run: RuleRun::Acts(|env, args| {
        let wz = args[1][0];
        let (t, s) = (vec3(env.field_vec(wz, 0)?), vec3(env.field_vec(wz, 1)?));
        accumulate(env, args[0][0], t, s)?;
        void(env)
    }),
};

/// `vector(vector org, vector ang) warpzone_camera_transform`: the view
/// from a zone (`self`) seen through it: the origin and the view's
/// vectors (`v_forward`, `v_right`, `v_up`) transformed, `trace_endpos`
/// the zone's target origin. Returns the origin.
pub(super) const WARPZONE_CAMERA_TRANSFORM: Rule = Rule {
    function: "warpzone_camera_transform",
    cvar: "sv_rust_warpzones",
    code: 0x6145a18bcd36c382,
    parms: &[3, 3],
    returns: 3,
    fields: &["warpzone_targetorigin"],
    globals: &["self", "v_forward", "v_right", "v_up", "trace_endpos"],
    calls: &["warpzone_transform_origin", "warpzone_transform_velocity"],
    strings: &[],
    run: RuleRun::Acts(|env, args| {
        let (vf, vr, vu) = (env.global_vec(1), env.global_vec(2), env.global_vec(3));
        let org = env.call(0, &[[env.global(0), 0, 0], args[0]])?;
        let vf = env.call(1, &[[env.global(0), 0, 0], vec3(vf)])?;
        let vr = env.call(1, &[[env.global(0), 0, 0], vec3(vr)])?;
        let vu = env.call(1, &[[env.global(0), 0, 0], vec3(vu)])?;
        env.set_global_vec(4, env.field_vec(env.global(0), 0)?);
        env.set_global_vec(1, vector(vf));
        env.set_global_vec(2, vector(vr));
        env.set_global_vec(3, vector(vu));
        Ok(Some(org))
    }),
};

/// `void(entity e, vector my_org, vector my_ang, vector other_org,
/// vector other_ang) warpzone_setup`: a zone at `my_org` facing `my_ang`
/// leading to `other_org` facing `other_ang`: its transform (the other
/// angles over its own turned around), shift, both ends' origins, angles
/// and forward vectors, and its camera (`warpzone_camera_transform`).
pub(super) const WARPZONE_SETUP: Rule = Rule {
    function: "warpzone_setup",
    cvar: "sv_rust_warpzones",
    code: 0x178fc5f0c3fce717,
    parms: &[1, 3, 3, 3, 3],
    returns: 0,
    fields: &[
        "warpzone_transform",
        "warpzone_shift",
        "warpzone_origin",
        "warpzone_targetorigin",
        "warpzone_angles",
        "warpzone_targetangles",
        "warpzone_forward",
        "warpzone_targetforward",
        "camera_transform",
    ],
    globals: &["v_forward"],
    calls: &[
        "anglestransform_turn_direction_fr",
        "anglestransform_right_divide",
        "anglestransform_pre_post_shift_get_post_shift",
        "makevectors",
        "warpzone_camera_transform",
    ],
    strings: &[],
    run: RuleRun::Acts(|env, args| {
        let (e, my_org, my_ang, other_org, other_ang) = (args[0][0], args[1], args[2], args[3], args[4]);
        let turned = env.call(0, &[my_ang])?;
        let t = env.call(1, &[other_ang, turned])?;
        env.set_field_vec(e, 0, vector(t))?;
        let s = env.call(2, &[my_org, vec3(env.field_vec(e, 0)?), other_org])?;
        env.set_field_vec(e, 1, vector(s))?;
        env.set_field_vec(e, 2, vector(my_org))?;
        env.set_field_vec(e, 3, vector(other_org))?;
        env.set_field_vec(e, 4, vector(my_ang))?;
        env.set_field_vec(e, 5, vector(other_ang))?;
        env.call(3, &[my_ang])?;
        env.set_field_vec(e, 6, env.global_vec(0))?;
        env.call(3, &[other_ang])?;
        env.set_field_vec(e, 7, env.global_vec(0))?;
        env.set_field(e, 8, env.function(4))?;
        void(env)
    }),
};

/// `v`'s distance in front of a plane: the zone's fields `origin` (key
/// 0) and `forward` (key 1).
fn plane_dist(env: &mut RuleEnv, args: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    let wz = args[0][0];
    Ok(float(dot(sub(vector(args[1]), env.field_vec(wz, 0)?), env.field_vec(wz, 1)?)))
}

/// `float(entity wz, vector v) warpzone_plane_dist`: `v`'s distance in
/// front of the zone's plane.
pub(super) const WARPZONE_PLANE_DIST: Rule = Rule {
    function: "warpzone_plane_dist",
    cvar: "sv_rust_warpzones",
    code: 0x5175cfe4676d466d,
    parms: &[1, 3],
    returns: 1,
    fields: &["warpzone_origin", "warpzone_forward"],
    globals: &[],
    calls: &[],
    strings: &[],
    run: RuleRun::Acts(plane_dist),
};

/// `float(entity wz, vector v) warpzone_target_plane_dist`: in front of
/// its target's plane.
pub(super) const WARPZONE_TARGET_PLANE_DIST: Rule = Rule {
    function: "warpzone_target_plane_dist",
    cvar: "sv_rust_warpzones",
    code: 0x7876652ba49a414b,
    parms: &[1, 3],
    returns: 1,
    fields: &["warpzone_targetorigin", "warpzone_targetforward"],
    globals: &[],
    calls: &[],
    strings: &[],
    run: RuleRun::Acts(plane_dist),
};

/// A vector through a zone's transform (field key 0) with the rule's
/// call key 0 (`anglestransform_apply` or `_apply_to_angles`), the
/// transform inverted first (call key 1, `anglestransform_invert`) if
/// `invert`.
fn through(env: &mut RuleEnv, wz: u32, v: [u32; 3], invert: bool) -> anyhow::Result<[u32; 3]> {
    let mut t = vec3(env.field_vec(wz, 0)?);
    if invert {
        t = env.call(1, &[t])?;
    }
    env.call(0, &[t, v])
}

/// `vector(entity wz, vector v) warpzone_transform_origin_real`: a point
/// through the zone (turned, then shifted).
pub(super) const WARPZONE_TRANSFORM_ORIGIN_REAL: Rule = Rule {
    function: "warpzone_transform_origin_real",
    cvar: "sv_rust_warpzones",
    code: 0x8b6c071f570fb079,
    parms: &[1, 3],
    returns: 3,
    fields: &["warpzone_transform", "warpzone_shift"],
    globals: &[],
    calls: &["anglestransform_apply"],
    strings: &[],
    run: RuleRun::Acts(|env, args| {
        let shift = env.field_vec(args[0][0], 1)?;
        let turned = through(env, args[0][0], args[1], false)?;
        Ok(Some(vec3(add(shift, vector(turned)))))
    }),
};

/// `vector(entity wz, vector v) warpzone_transform_velocity_real`: a
/// direction through the zone (turned).
pub(super) const WARPZONE_TRANSFORM_VELOCITY_REAL: Rule = Rule {
    function: "warpzone_transform_velocity_real",
    cvar: "sv_rust_warpzones",
    code: 0x80fa86bf35957a3c,
    parms: &[1, 3],
    returns: 3,
    fields: &["warpzone_transform"],
    globals: &[],
    calls: &["anglestransform_apply"],
    strings: &[],
    run: RuleRun::Acts(|env, args| Ok(Some(through(env, args[0][0], args[1], false)?))),
};

/// `vector(entity wz, vector v) warpzone_transform_angles`: angles
/// through the zone.
pub(super) const WARPZONE_TRANSFORM_ANGLES: Rule = Rule {
    function: "warpzone_transform_angles",
    cvar: "sv_rust_warpzones",
    code: 0xc92f43a2dcf78307,
    parms: &[1, 3],
    returns: 3,
    fields: &["warpzone_transform"],
    globals: &[],
    calls: &["anglestransform_apply_to_angles"],
    strings: &[],
    run: RuleRun::Acts(|env, args| Ok(Some(through(env, args[0][0], args[1], false)?))),
};

/// `vector(entity wz, vector ang) warpzone_transform_vangles`: view
/// angles through the zone, normalized (`anglestransform_normalize`, its
/// roll kept).
pub(super) const WARPZONE_TRANSFORM_VANGLES: Rule = Rule {
    function: "warpzone_transform_vangles",
    cvar: "sv_rust_warpzones",
    code: 0x122aed364f33601e,
    parms: &[1, 3],
    returns: 3,
    fields: &["warpzone_transform"],
    globals: &[],
    calls: &["anglestransform_apply_to_vangles", "anglestransform_invert", "anglestransform_normalize"],
    strings: &[],
    run: RuleRun::Acts(|env, args| {
        let ang = through(env, args[0][0], args[1], false)?;
        Ok(Some(env.call(2, &[ang, arg(0.0)])?))
    }),
};

/// `vector(entity wz, vector v) warpzone_untransform_origin_real`: a
/// point back through the zone (unshifted, turned back), the view's
/// vectors kept.
pub(super) const WARPZONE_UNTRANSFORM_ORIGIN_REAL: Rule = Rule {
    function: "warpzone_untransform_origin_real",
    cvar: "sv_rust_warpzones",
    code: 0xaf6d8d1664f0bf80,
    parms: &[1, 3],
    returns: 3,
    fields: &["warpzone_transform", "warpzone_shift"],
    globals: &["v_forward", "v_right", "v_up"],
    calls: &["anglestransform_apply", "anglestransform_invert"],
    strings: &[],
    run: RuleRun::Acts(|env, args| {
        let saved = [env.global_vec(0), env.global_vec(1), env.global_vec(2)];
        let inverse = env.call(1, &[vec3(env.field_vec(args[0][0], 0)?)])?;
        let v = sub(vector(args[1]), env.field_vec(args[0][0], 1)?);
        let v = env.call(0, &[inverse, vec3(v)])?;
        for (k, s) in saved.into_iter().enumerate() {
            env.set_global_vec(k, s);
        }
        Ok(Some(v))
    }),
};

/// `vector(entity wz, vector v) warpzone_untransform_velocity`: a
/// direction back through the zone.
pub(super) const WARPZONE_UNTRANSFORM_VELOCITY: Rule = Rule {
    function: "warpzone_untransform_velocity",
    cvar: "sv_rust_warpzones",
    code: 0x34d6712cccc7aae7,
    parms: &[1, 3],
    returns: 3,
    fields: &["warpzone_transform"],
    globals: &[],
    calls: &["anglestransform_apply", "anglestransform_invert"],
    strings: &[],
    run: RuleRun::Acts(|env, args| Ok(Some(through(env, args[0][0], args[1], true)?))),
};

/// `vector(entity wz, vector v) warpzone_untransform_angles`: angles back
/// through the zone.
pub(super) const WARPZONE_UNTRANSFORM_ANGLES: Rule = Rule {
    function: "warpzone_untransform_angles",
    cvar: "sv_rust_warpzones",
    code: 0xedbb77e5a6f4bc08,
    parms: &[1, 3],
    returns: 3,
    fields: &["warpzone_transform"],
    globals: &[],
    calls: &["anglestransform_apply_to_angles", "anglestransform_invert"],
    strings: &[],
    run: RuleRun::Acts(|env, args| Ok(Some(through(env, args[0][0], args[1], true)?))),
};

/// `vector(entity wz, vector ang) warpzone_untransform_vangles`: view
/// angles back through the zone, without their roll, normalized (pitch
/// flipped past 90°), the roll cancelled (`anglestransform_cancel_roll`)
/// then put back.
pub(super) const WARPZONE_UNTRANSFORM_VANGLES: Rule = Rule {
    function: "warpzone_untransform_vangles",
    cvar: "sv_rust_warpzones",
    code: 0x54e31764d2023601,
    parms: &[1, 3],
    returns: 3,
    fields: &["warpzone_transform"],
    globals: &[],
    calls: &["anglestransform_apply_to_vangles", "anglestransform_invert", "anglestransform_normalize", "anglestransform_cancel_roll"],
    strings: &[],
    run: RuleRun::Acts(|env, args| {
        let mut ang = vector(args[1]);
        let roll = ang[2];
        ang[2] = 0.0;
        let ang = through(env, args[0][0], vec3(ang), true)?;
        let ang = env.call(2, &[ang, arg(1.0)])?;
        let mut ang = vector(env.call(3, &[ang])?);
        ang[2] = roll;
        Ok(Some(vec3(ang)))
    }),
};

/// `float() warpzone_box_touches_brush_recurse`: whether the box
/// (`warpzone_box_touches_brush_mins`, `_maxs`, at the origin) touches
/// `warpzone_box_touches_brush_ent`: what it touches first is made not
/// solid for the next try, then put back. Returns 1 or 0.
pub(super) const WARPZONE_BOX_TOUCHES_BRUSH_RECURSE: Rule = Rule {
    function: "warpzone_box_touches_brush_recurse",
    cvar: "sv_rust_warpzones",
    code: 0xed3b9d17b714d5d8,
    parms: &[],
    returns: 1,
    fields: &["solid"],
    globals: &["warpzone_box_touches_brush_mins", "warpzone_box_touches_brush_maxs", "warpzone_box_touches_brush_ent", "warpzone_box_touches_brush_ignore", "trace_ent"],
    calls: &["vm_tracebox", "warpzone_box_touches_brush_recurse"],
    strings: &[],
    run: RuleRun::Acts(|env, _| {
        let (mins, maxs) = (env.global_vec(0), env.global_vec(1));
        env.call(0, &[vec3([0.0; 3]), vec3(mins), vec3(maxs), vec3([0.0; 3]), arg(MOVE_NOMONSTERS), [env.global(3), 0, 0]])?;
        let hit = env.global(4);
        if !Vm::truth(hit) {
            return Ok(float(0.0));
        }
        if hit == env.global(2) {
            return Ok(float(1.0));
        }
        let solid = env.field(hit, 0)?;
        env.set_field_float(hit, 0, SOLID_NOT)?;
        let f = env.call(1, &[])?;
        env.set_field(hit, 0, solid)?;
        Ok(Some(f))
    }),
};

/// `float(vector mi, vector ma, entity e, entity ig)
/// warpzone_box_touches_brush`: whether the box touches the brush `e`
/// (always for one without a model), `e` solid (`VM_SOLID_BSP`) for the
/// test, `ig` ignored. Returns 1 or 0.
pub(super) const WARPZONE_BOX_TOUCHES_BRUSH: Rule = Rule {
    function: "warpzone_box_touches_brush",
    cvar: "sv_rust_warpzones",
    code: 0x1e39b8d50942a051,
    parms: &[3, 3, 1, 1],
    returns: 1,
    fields: &["modelindex", "solid"],
    globals: &["warpzone_box_touches_brush_mins", "warpzone_box_touches_brush_maxs", "warpzone_box_touches_brush_ent", "warpzone_box_touches_brush_ignore"],
    calls: &["warpzone_box_touches_brush_recurse"],
    strings: &[],
    run: RuleRun::Acts(|env, args| {
        let e = args[2][0];
        if !env.field_true(e, 0)? {
            return Ok(float(1.0));
        }
        let solid = env.field(e, 1)?;
        env.set_field_float(e, 1, SOLID_BSP)?;
        env.set_global_vec(0, vector(args[0]));
        env.set_global_vec(1, vector(args[1]));
        env.set_global(2, e);
        env.set_global(3, args[3][0]);
        let f = env.call(0, &[])?;
        env.set_field(e, 1, solid)?;
        Ok(Some(f))
    }),
};

/// `entity(vector mi, vector ma) warpzone_find`: the first zone of the
/// chain (`warpzone_chain_begin`, `warpzone_chain`) whose box overlaps
/// the box and whose brush it touches. Returns it, or the world.
pub(super) const WARPZONE_FIND: Rule = Rule {
    function: "warpzone_find",
    cvar: "sv_rust_warpzones",
    code: 0x63f24e53266a83d1,
    parms: &[3, 3],
    returns: 1,
    fields: &["warpzone_chain", "mins", "origin", "maxs"],
    globals: &["warpzone_chain_begin"],
    calls: &["math_boxes_overlap", "warpzone_box_touches_brush"],
    strings: &[],
    run: RuleRun::Acts(|env, args| {
        let mut e = env.global(0);
        while Vm::truth(e) {
            let (o, mins, maxs) = (env.field_vec(e, 2)?, env.field_vec(e, 1)?, env.field_vec(e, 3)?);
            let overlap = env.call(0, &[args[0], args[1], vec3(add(mins, o)), vec3(add(maxs, o))])?;
            if Vm::truth(overlap[0]) && Vm::truth(env.call(1, &[args[0], args[1], ent(e), ent(0)])?[0]) {
                return Ok(Some(ent(e)));
            }
            e = env.field(e, 0)?;
        }
        Ok(Some(ent(0)))
    }),
};

/// Every zone of the chain made `solid`.
fn make_all(env: &mut RuleEnv, solid: f32) -> anyhow::Result<Option<[u32; 3]>> {
    let mut e = env.global(0);
    while Vm::truth(e) {
        env.set_field_float(e, 1, solid)?;
        e = env.field(e, 0)?;
    }
    void(env)
}

/// `void() warpzone_make_all_solid`: every zone solid (`VM_SOLID_BSP`),
/// for traces to stop on them.
pub(super) const WARPZONE_MAKE_ALL_SOLID: Rule = Rule {
    function: "warpzone_make_all_solid",
    cvar: "sv_rust_warpzones",
    code: 0xbdc69184805d2020,
    parms: &[],
    returns: 0,
    fields: &["warpzone_chain", "solid"],
    globals: &["warpzone_chain_begin"],
    calls: &[],
    strings: &[],
    run: RuleRun::Acts(|env, _| make_all(env, SOLID_BSP)),
};

/// `void() warpzone_make_all_other`: every zone a trigger again.
pub(super) const WARPZONE_MAKE_ALL_OTHER: Rule = Rule {
    function: "warpzone_make_all_other",
    cvar: "sv_rust_warpzones",
    code: 0x7faf76e5b78d62a3,
    parms: &[],
    returns: 0,
    fields: &["warpzone_chain", "solid"],
    globals: &["warpzone_chain_begin"],
    calls: &[],
    strings: &[],
    run: RuleRun::Acts(|env, _| make_all(env, SOLID_TRIGGER)),
};

/// `void() warpzone_trace_init_transform`: the traces' accumulator
/// (`warpzone_trace_transform`, spawned the first time) cleared.
pub(super) const WARPZONE_TRACE_INIT_TRANSFORM: Rule = Rule {
    function: "warpzone_trace_init_transform",
    cvar: "sv_rust_warpzones",
    code: 0xd93ef44c3b99aad0,
    parms: &[],
    returns: 0,
    fields: &["classname"],
    globals: &["warpzone_trace_transform"],
    calls: &["spawn", "warpzone_accumulator_clear"],
    strings: &["warpzone_trace_transform"],
    run: RuleRun::Acts(|env, _| {
        if !Vm::truth(env.global(0)) {
            let e = env.call(0, &[])?[0];
            env.set_global(0, e);
            env.set_field(env.global(0), 0, env.string(0)[0])?;
        }
        env.call(1, &[[env.global(0), 0, 0]])?;
        void(env)
    }),
};

/// `void(entity wz) warpzone_trace_add_transform`: a zone added to the
/// traces' accumulator.
pub(super) const WARPZONE_TRACE_ADD_TRANSFORM: Rule = Rule {
    function: "warpzone_trace_add_transform",
    cvar: "sv_rust_warpzones",
    code: 0x534effa30344c080,
    parms: &[1],
    returns: 0,
    fields: &[],
    globals: &["warpzone_trace_transform"],
    calls: &["warpzone_accumulator_add"],
    strings: &[],
    run: RuleRun::Acts(|env, args| {
        env.call(0, &[[env.global(0), 0, 0], args[0]])?;
        void(env)
    }),
};

/// `void(vector org, vector min, vector max, vector end, float
/// nomonsters, entity forent) warpzone_trace_box_real`: a box traced
/// through any zone (`warpzone_trace_box_trough_zone`, no callback).
pub(super) const WARPZONE_TRACE_BOX_REAL: Rule = Rule {
    function: "warpzone_trace_box_real",
    cvar: "sv_rust_warpzones",
    code: 0x21dbf1fcde80215b,
    parms: &[3, 3, 3, 3, 1, 1],
    returns: 0,
    fields: &[],
    globals: &[],
    calls: &["warpzone_trace_box_trough_zone"],
    strings: &[],
    run: RuleRun::Acts(|env, args| {
        env.call(0, &[args[0], args[1], args[2], args[3], args[4], args[5], ent(0), ent(0)])?;
        void(env)
    }),
};

/// `void(vector org, vector end, float nomonsters, entity forent)
/// warpzone_trace_line_real`: a line traced through any zone.
pub(super) const WARPZONE_TRACE_LINE_REAL: Rule = Rule {
    function: "warpzone_trace_line_real",
    cvar: "sv_rust_warpzones",
    code: 0x7b0443638840ba76,
    parms: &[3, 3, 1, 1],
    returns: 0,
    fields: &[],
    globals: &[],
    calls: &["warpzone_trace_box_real"],
    strings: &[],
    run: RuleRun::Acts(|env, args| {
        env.call(0, &[args[0], vec3([0.0; 3]), vec3([0.0; 3]), args[1], args[2], args[3]])?;
        void(env)
    }),
};

/// `void(vector from, vector endpos, vector to)
/// warpzone_trail_particles_trace_callback`: a trail
/// (`warpzone_trail_particles_trace_callback_eff`, of its `_own`) on each
/// piece of a trace.
pub(super) const WARPZONE_TRAIL_PARTICLES_TRACE_CALLBACK: Rule = Rule {
    function: "warpzone_trail_particles_trace_callback",
    cvar: "sv_rust_warpzones",
    code: 0xe27ba46ccfcac2f2,
    parms: &[3, 3, 3],
    returns: 0,
    fields: &[],
    globals: &["warpzone_trail_particles_trace_callback_own", "warpzone_trail_particles_trace_callback_eff"],
    calls: &["trailparticles"],
    strings: &[],
    run: RuleRun::Acts(|env, args| {
        env.call(0, &[[env.global(0), 0, 0], [env.global(1), 0, 0], args[0], args[1]])?;
        void(env)
    }),
};

/// `void(entity own, float eff, vector org, vector org_visual, vector
/// end) warpzone_trail_particles`: effect `eff`'s trail from `org` (seen
/// from `org_visual`) to `end`, through the zones
/// (`warpzone_trace_triangle`).
pub(super) const WARPZONE_TRAIL_PARTICLES: Rule = Rule {
    function: "warpzone_trail_particles",
    cvar: "sv_rust_warpzones",
    code: 0x2abaa4e9ba909306,
    parms: &[1, 1, 3, 3, 3],
    returns: 0,
    fields: &[],
    globals: &["warpzone_trail_particles_trace_callback_own", "warpzone_trail_particles_trace_callback_eff"],
    calls: &["warpzone_trace_triangle", "warpzone_trail_particles_trace_callback"],
    strings: &[],
    run: RuleRun::Acts(|env, args| {
        env.set_global(0, args[0][0]);
        env.set_global(1, args[1][0]);
        env.call(0, &[args[2], args[3], args[4], arg(MOVE_NOMONSTERS), ent(0), [env.function(1), 0, 0]])?;
        void(env)
    }),
};

/// `void(vector org, vector mi, vector ma, vector end, float nomonsters,
/// entity forent, entity zone, warpzone_trace_callback_t cb)
/// warpzone_trace_box_trough_zone_real`: a box traced from `org` to
/// `end`, going on through each zone hit (at most 10 pieces), only
/// through `zone` if one is given. Each piece is given to `cb`. The
/// trace globals are then the last piece's, `trace_fraction` over the
/// whole way, `trace_startsolid` the first piece's; the zones crossed are
/// counted (`warpzone_trace_warpcount`) and their transforms accumulated
/// (`warpzone_trace_transform`), `warpzone_trace_dir` the last piece's
/// direction. Starting in another zone than `zone`: a zero-length trace,
/// in solid. The view's vectors are kept.
pub(super) const WARPZONE_TRACE_BOX_TROUGH_ZONE_REAL: Rule = Rule {
    function: "warpzone_trace_box_trough_zone_real",
    cvar: "sv_rust_warpzones",
    code: 0xc4c8f4a27a4278a,
    parms: &[3, 3, 3, 3, 1, 1, 1, 1],
    returns: 0,
    fields: &["classname"],
    globals: &["v_forward", "v_right", "v_up", "warpzone_trace_warpcount", "trace_fraction", "trace_endpos", "trace_startsolid", "warpzone_trace_dir", "trace_ent"],
    calls: &[
        "warpzone_trace_init_transform",
        "warpzone_find",
        "warpzone_trace_add_transform",
        "warpzone_transform_origin",
        "warpzone_make_all_solid",
        "normalize",
        "vm_tracebox",
        "warpzone_make_all_other",
    ],
    strings: &[],
    run: RuleRun::Acts(trace_box_trough_zone),
};

fn trace_box_trough_zone(env: &mut RuleEnv, args: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    const CLASSNAME: usize = 0;
    const G_FORWARD: usize = 0;
    const G_RIGHT: usize = 1;
    const G_UP: usize = 2;
    const G_WARPCOUNT: usize = 3;
    const G_FRACTION: usize = 4;
    const G_ENDPOS: usize = 5;
    const G_STARTSOLID: usize = 6;
    const G_DIR: usize = 7;
    const G_ENT: usize = 8;
    const F_INIT: usize = 0;
    const F_FIND: usize = 1;
    const F_ADD: usize = 2;
    const F_TRANSFORM: usize = 3;
    const F_SOLID: usize = 4;
    const F_NORMALIZE: usize = 5;
    const F_TRACEBOX: usize = 6;
    const F_OTHER: usize = 7;
    let (mut org, mi, ma, mut end) = (vector(args[0]), args[1], args[2], vector(args[3]));
    let (nomonsters, forent, zone, cb) = (args[4], args[5], args[6][0], args[7][0]);
    let saved = [env.global_vec(G_FORWARD), env.global_vec(G_RIGHT), env.global_vec(G_UP)];
    env.set_global_float(G_WARPCOUNT, 0.0);
    env.call(F_INIT, &[])?;
    let mut wz = env.call(F_FIND, &[vec3(add(org, vector(mi))), vec3(add(org, vector(ma)))])?[0];
    let sol;
    if Vm::truth(wz) && Vm::truth(zone) && wz != zone {
        // Starting in another zone: a zero-length trace (`goto fail`).
        sol = 1.0;
        env.set_global_float(G_FRACTION, 0.0);
        env.set_global_vec(G_ENDPOS, org);
    } else {
        if Vm::truth(wz) {
            env.call(F_ADD, &[ent(wz)])?;
            org = vector(env.call(F_TRANSFORM, &[ent(wz), vec3(org)])?);
            end = vector(env.call(F_TRANSFORM, &[ent(wz), vec3(end)])?);
        }
        env.call(F_SOLID, &[])?;
        let mut s = -1.0;
        let mut frac = 0.0;
        let mut i = 10.0;
        while i != 0.0 {
            let dir = env.call(F_NORMALIZE, &[vec3(sub(end, org))])?;
            env.set_global_vec(G_DIR, vector(dir));
            env.call(F_TRACEBOX, &[vec3(org), mi, ma, vec3(end), nomonsters, forent])?;
            if Vm::truth(cb) {
                env.call_function(cb as usize, &[vec3(org), vec3(env.global_vec(G_ENDPOS)), vec3(end)])?;
            }
            if s < 0.0 {
                s = env.global_float(G_STARTSOLID);
            }
            frac += (1.0 - frac) * env.global_float(G_FRACTION);
            env.set_global_float(G_FRACTION, frac);
            let hit = env.global(G_ENT);
            if env.global_float(G_FRACTION) >= 1.0 {
                if env.field_is(hit, CLASSNAME, b"trigger_warpzone")? {
                    env.set_global(G_ENT, 0);
                }
                break;
            }
            if !env.field_is(hit, CLASSNAME, b"trigger_warpzone")? || hit == wz {
                break;
            }
            wz = hit;
            if Vm::truth(zone) && wz != zone {
                break;
            }
            env.call(F_ADD, &[ent(wz)])?;
            org = vector(env.call(F_TRANSFORM, &[ent(wz), vec3(env.global_vec(G_ENDPOS))])?);
            end = vector(env.call(F_TRANSFORM, &[ent(wz), vec3(end)])?);
            env.set_global_float(G_WARPCOUNT, env.global_float(G_WARPCOUNT) + 1.0);
            i -= 1.0;
        }
        if i == 0.0 {
            env.set_global(G_ENT, 0);
        }
        env.call(F_OTHER, &[])?;
        sol = s;
    }
    env.set_global_float(G_STARTSOLID, sol);
    for (k, v) in [G_FORWARD, G_RIGHT, G_UP].into_iter().zip(saved) {
        env.set_global_vec(k, v);
    }
    void(env)
}

/// The trace globals and view vectors `warpzone_save_trace_globals`
/// copies to its `warpzone_*_saved` globals (and `_restore_` back): the
/// trace's 13, then the saved ones in the same order; their sizes in
/// [`SAVED_TRACE_SIZES`].
const SAVED_TRACE_GLOBALS: &[&str] = &[
    "trace_allsolid",
    "trace_startsolid",
    "trace_fraction",
    "trace_endpos",
    "trace_plane_normal",
    "trace_plane_dist",
    "trace_ent",
    "trace_dpstartcontents",
    "trace_dphitcontents",
    "trace_dphitq3surfaceflags",
    "v_forward",
    "v_up",
    "v_right",
    "warpzone_trace_allsolid_saved",
    "warpzone_trace_startsolid_saved",
    "warpzone_trace_fraction_saved",
    "warpzone_trace_endpos_saved",
    "warpzone_trace_plane_normal_saved",
    "warpzone_trace_plane_dist_saved",
    "warpzone_trace_ent_saved",
    "warpzone_trace_dpstartcontents_saved",
    "warpzone_trace_dphitcontents_saved",
    "warpzone_trace_dphitq3surfaceflags_saved",
    "warpzone_v_forward_saved",
    "warpzone_v_up_saved",
    "warpzone_v_right_saved",
];

/// The sizes of [`SAVED_TRACE_GLOBALS`]' 13 pairs.
const SAVED_TRACE_SIZES: [usize; 13] = [1, 1, 1, 3, 3, 1, 1, 1, 1, 1, 3, 3, 3];

/// Copies each saved global, the trace's to the saved one (`save`) or
/// back, bit for bit.
fn copy_trace(env: &mut RuleEnv, save: bool) -> anyhow::Result<Option<[u32; 3]>> {
    let n = SAVED_TRACE_SIZES.len();
    for (k, &size) in SAVED_TRACE_SIZES.iter().enumerate() {
        let (from, to) = if save { (k, n + k) } else { (n + k, k) };
        if size == 3 {
            let v = env.global_vec(from);
            env.set_global_vec(to, v);
        } else {
            let v = env.global(from);
            env.set_global(to, v);
        }
    }
    void(env)
}

/// `void() warpzone_save_trace_globals`: the trace's globals and the
/// view's vectors kept aside.
pub(super) const WARPZONE_SAVE_TRACE_GLOBALS: Rule = Rule {
    function: "warpzone_save_trace_globals",
    cvar: "sv_rust_warpzones",
    code: 0xc83702ca0c91b7db,
    parms: &[],
    returns: 0,
    fields: &[],
    globals: SAVED_TRACE_GLOBALS,
    calls: &[],
    strings: &[],
    run: RuleRun::Acts(|env, _| copy_trace(env, true)),
};

/// `void() warpzone_restore_trace_globals`: put back.
pub(super) const WARPZONE_RESTORE_TRACE_GLOBALS: Rule = Rule {
    function: "warpzone_restore_trace_globals",
    cvar: "sv_rust_warpzones",
    code: 0x5a43cac5f230e15b,
    parms: &[],
    returns: 0,
    fields: &[],
    globals: SAVED_TRACE_GLOBALS,
    calls: &[],
    strings: &[],
    run: RuleRun::Acts(|env, _| copy_trace(env, false)),
};

/// `void(entity e) warpzone_projectile_store`: its origin, velocity and
/// angles kept (`warpzone_old*`), where the next impact check traces from.
pub(super) const WARPZONE_PROJECTILE_STORE: Rule = Rule {
    function: "warpzone_projectile_store",
    cvar: "sv_rust_warpzones",
    code: 0xb4b17663bb699872,
    parms: &[1],
    returns: 0,
    fields: &["origin", "velocity", "angles", "warpzone_oldorigin", "warpzone_oldvelocity", "warpzone_oldangles"],
    globals: &[],
    calls: &[],
    strings: &[],
    run: RuleRun::Acts(|env, args| {
        let e = args[0][0];
        for k in 0..3 {
            let v = env.field_vec(e, k)?;
            env.set_field_vec(e, 3 + k, v)?;
        }
        void(env)
    }),
};

/// `void(entity teleporter, entity player, vector to, vector to_angles,
/// vector to_velocity) warzpone_teleport_player` (its name misspelt in
/// QuakeC): anything moved (`teleport_origin_set`, no effect), turned and
/// given its velocity; a player off the ground; a projectile updated
/// (`projectile_update_after_teleport`).
pub(super) const WARZPONE_TELEPORT_PLAYER: Rule = Rule {
    function: "warzpone_teleport_player",
    cvar: "sv_rust_warpzones",
    code: 0xce428f01b321ae5e,
    parms: &[1, 1, 3, 3, 3],
    returns: 0,
    fields: &["angles", "velocity", "classname", "flags"],
    globals: &[],
    calls: &["makevectors", "teleport_origin_set", "projectile_update_after_teleport"],
    strings: &[],
    run: RuleRun::Acts(|env, args| {
        /// `~FLAG_ONGROUND`.
        const NOT_ONGROUND: i32 = -513;
        let player = args[1][0];
        env.call(0, &[args[3]])?;
        env.call(1, &[ent(player), args[2], arg(0.0)])?;
        env.set_field_vec(player, 0, vector(args[3]))?;
        env.set_field_vec(player, 1, vector(args[4]))?;
        if env.field_is(player, 2, b"player")? {
            let flags = rexuiz_game::quakec::bitand(env.field_float(player, 3)?, NOT_ONGROUND);
            env.set_field_float(player, 3, flags)?;
        }
        env.call(2, &[ent(player)])?;
        void(env)
    }),
};

/// `float(entity to, float sf) warpzone_teleported_send`: a player's turn
/// through a zone (`self`, its `owner`'s view): its angles (the zone's
/// transform), the owner's pitch and yaw, the zone's number
/// (`NET_CSQC_WARPZONE_TELEPORTED`). Returns `TRUE`.
pub(super) const WARPZONE_TELEPORTED_SEND: Rule = Rule {
    function: "warpzone_teleported_send",
    cvar: "sv_rust_warpzones",
    code: 0x3927e204760efabe,
    parms: &[1, 1],
    returns: 1,
    fields: &["angles", "owner", "v_angle", "enemy"],
    globals: &["self"],
    calls: &["vm_WriteByte", "vm_WriteCoord", "vm_num_for_edict"],
    strings: &[],
    run: RuleRun::Acts(|env, _| {
        /// `MSG_ENTITY`, `NET_CSQC_WARPZONE_TELEPORTED`.
        const MSG_ENTITY: f32 = 5.0;
        const NET_CSQC_WARPZONE_TELEPORTED: f32 = 31.0;
        let me = env.global(0);
        env.call(0, &[arg(MSG_ENTITY), arg(NET_CSQC_WARPZONE_TELEPORTED)])?;
        for x in env.field_vec(me, 0)? {
            env.call(1, &[arg(MSG_ENTITY), arg(x)])?;
        }
        let view = env.field_vec(env.field(me, 1)?, 2)?;
        env.call(1, &[arg(MSG_ENTITY), arg(view[0])])?;
        let view = env.field_vec(env.field(env.global(0), 1)?, 2)?;
        env.call(1, &[arg(MSG_ENTITY), arg(view[1])])?;
        let n = env.call(2, &[ent(env.field(env.global(0), 3)?)])?;
        env.call(1, &[arg(MSG_ENTITY), n])?;
        Ok(float(1.0))
    }),
};

/// `float() warpzone_teleported_customize`: sent only to its owner or
/// whoever watches it (`clientcamera`).
pub(super) const WARPZONE_TELEPORTED_CUSTOMIZE: Rule = Rule {
    function: "warpzone_teleported_customize",
    cvar: "sv_rust_warpzones",
    code: 0xda14bc90efbc60c1,
    parms: &[],
    returns: 1,
    fields: &["clientcamera", "owner"],
    globals: &["self", "other"],
    calls: &[],
    strings: &[],
    run: RuleRun::Acts(|env, _| {
        let seen = env.field(env.global(1), 0)? == env.field(env.global(0), 1)?;
        Ok(float(if seen { 1.0 } else { 0.0 }))
    }),
};

/// `vector(entity e) warpzone_entity_origin_offset`: the point of `e`
/// that goes through a zone: a player's or observer's eye (`view_ofs`
/// within its box), anything else's box middle.
pub(super) const WARPZONE_ENTITY_ORIGIN_OFFSET: Rule = Rule {
    function: "warpzone_entity_origin_offset",
    cvar: "sv_rust_warpzones",
    code: 0x2de537e9a2307902,
    parms: &[1],
    returns: 3,
    fields: &["classname", "view_ofs", "mins", "maxs"],
    globals: &[],
    calls: &["bound"],
    strings: &[],
    run: RuleRun::Acts(|env, args| {
        let e = args[0][0];
        if env.field_is(e, 0, b"player")? || env.field_is(e, 0, b"observer")? {
            let mut ofs = env.field_vec(e, 1)?;
            for k in 0..3 {
                let (lo, hi) = (env.field_vec(e, 2)?[k], env.field_vec(e, 3)?[k]);
                ofs[k] = f32::from_bits(env.call(0, &[arg(lo), arg(ofs[k]), arg(hi)])?[0]);
            }
            return Ok(Some(vec3(ofs)));
        }
        let middle = add(env.field_vec(e, 2)?, env.field_vec(e, 3)?);
        Ok(Some(vec3(rexuiz_game::quakec::scale(middle, 0.5))))
    }),
};

/// `float(entity wz, entity e) warpzone_teleport`: `e` through the zone:
/// its point (`warpzone_entity_origin_offset`), velocity and angles (a
/// client's view angles) transformed; still in the target zone, put
/// 0.125 out of its plane; moved out of solid (`warpzone_move_out_of_solid`,
/// but noclip and observers); up a sloped target at least at half the
/// gravity. Then its reference systems (and whatever follows it) added,
/// teleported (`warzpone_teleport_player`), stored as a projectile, its
/// teleport times set, the next teleport back held until it has moved
/// past where it came out. A player or observer gets a
/// `warpzone_teleported` entity sending the turn to its view. Returns 1,
/// or 0 when there is no room.
pub(super) const WARPZONE_TELEPORT: Rule = Rule {
    function: "warpzone_teleport",
    cvar: "sv_rust_warpzones",
    code: 0xdd774db263b1347f,
    parms: &[1, 1],
    returns: 1,
    fields: &[
        "origin",
        "velocity",
        "angles",
        "v_angle",
        "enemy",
        "warpzone_forward",
        "movetype",
        "classname",
        "flags",
        "aiment",
        "warpzone_teleport_time",
        "warpzone_teleport_finishtime",
        "warpzone_teleport_zone",
        "SendEntity",
        "SendFlags",
        "think",
        "nextthink",
        "owner",
        "effects",
        "warpzone_transform",
        "customizeentityforclient",
    ],
    globals: &["warpzone_move_out_of_solid_origin", "sv_gravity", "time", "frametime"],
    calls: &[
        "warpzone_entity_origin_offset",
        "warpzone_transform_origin",
        "warpzone_transform_velocity",
        "clienttype",
        "warpzone_transform_vangles",
        "warpzone_transform_angles",
        "warpzone_find",
        "warpzone_plane_dist",
        "min",
        "warpzone_move_out_of_solid",
        "warpzone_refsys_add",
        "findentity",
        "warzpone_teleport_player",
        "warpzone_projectile_store",
        "spawn",
        "setmodel",
        "warpzone_teleported_send",
        "stdproc_remove",
        "warpzone_teleported_customize",
    ],
    strings: &["null", "warpzone_teleported"],
    run: RuleRun::Acts(warpzone_teleport),
};

fn warpzone_teleport(env: &mut RuleEnv, args: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    const ORIGIN: usize = 0;
    const VELOCITY: usize = 1;
    const ANGLES: usize = 2;
    const V_ANGLE: usize = 3;
    const ENEMY: usize = 4;
    const FORWARD: usize = 5;
    const MOVETYPE: usize = 6;
    const CLASSNAME: usize = 7;
    const FLAGS: usize = 8;
    const AIMENT: usize = 9;
    const TELEPORT_TIME: usize = 10;
    const FINISHTIME: usize = 11;
    const ZONE: usize = 12;
    const SEND_ENTITY: usize = 13;
    const SEND_FLAGS: usize = 14;
    const THINK: usize = 15;
    const NEXTTHINK: usize = 16;
    const OWNER: usize = 17;
    const EFFECTS: usize = 18;
    const TRANSFORM: usize = 19;
    const CUSTOMIZE: usize = 20;
    const G_OUT_ORIGIN: usize = 0;
    const G_GRAVITY: usize = 1;
    const G_TIME: usize = 2;
    const G_FRAMETIME: usize = 3;
    const F_OFFSET: usize = 0;
    const F_ORIGIN: usize = 1;
    const F_VELOCITY: usize = 2;
    const F_CLIENTTYPE: usize = 3;
    const F_VANGLES: usize = 4;
    const F_ANGLES: usize = 5;
    const F_FIND: usize = 6;
    const F_PLANE_DIST: usize = 7;
    const F_MIN: usize = 8;
    const F_OUT_OF_SOLID: usize = 9;
    const F_REFSYS_ADD: usize = 10;
    const F_FINDENTITY: usize = 11;
    const F_TELEPORT_PLAYER: usize = 12;
    const F_STORE: usize = 13;
    const F_SPAWN: usize = 14;
    const F_SETMODEL: usize = 15;
    const F_SEND: usize = 16;
    const F_REMOVE: usize = 17;
    const F_CUSTOMIZE: usize = 18;
    const S_NULL: usize = 0;
    const S_TELEPORTED: usize = 1;
    /// `VM_CLIENTTYPE_NOTACLIENT`, `VM_MOVETYPE_NOCLIP`,
    /// `VM_MOVETYPE_FOLLOW`, `FLAG_PROJECTILE`, `VM_EF_NODEPTHTEST`,
    /// every send flag (`0xFFFFFF`).
    const NOTACLIENT: f32 = 3.0;
    const MOVETYPE_NOCLIP: f32 = 8.0;
    const MOVETYPE_FOLLOW: f32 = 12.0;
    const FLAG_PROJECTILE: i32 = 32768;
    const EF_NODEPTHTEST: f32 = 8192.0;
    const ALL_SEND_FLAGS: f32 = 16_777_215.0;
    let scale = rexuiz_game::quakec::scale;
    let (wz, e) = (args[0][0], args[1][0]);
    let ofs = vector(env.call(F_OFFSET, &[ent(e)])?);
    let o0 = add(env.field_vec(e, ORIGIN)?, ofs);
    let v0 = env.field_vec(e, VELOCITY)?;
    let a0 = env.field_vec(e, ANGLES)?;
    let mut o1 = vector(env.call(F_ORIGIN, &[ent(wz), vec3(o0)])?);
    let o10 = o1;
    let mut v1 = vector(env.call(F_VELOCITY, &[ent(wz), vec3(v0)])?);
    let client = f32::from_bits(env.call(F_CLIENTTYPE, &[ent(e)])?[0]);
    let a1 = if client == NOTACLIENT {
        env.call(F_ANGLES, &[ent(wz), vec3(a0)])?
    } else {
        env.call(F_VANGLES, &[ent(wz), vec3(env.field_vec(e, V_ANGLE)?)])?
    };
    let w2 = env.call(F_FIND, &[vec3(o1), vec3(o1)])?[0];
    if Vm::truth(w2) && w2 == env.field(wz, ENEMY)? {
        let d = env.call(F_PLANE_DIST, &[ent(w2), vec3(o1)])?;
        let least = f32::from_bits(env.call(F_MIN, &[d, arg(0.0)])?[0]);
        o1 = add(o1, scale(env.field_vec(w2, FORWARD)?, 0.125 - least));
    }
    if env.field_float(e, MOVETYPE)? != MOVETYPE_NOCLIP && !env.field_is(e, CLASSNAME, b"observer")? {
        let out = env.call(F_OUT_OF_SOLID, &[ent(wz), ent(e), vec3(sub(o1, ofs)), vec3(ofs)])?;
        if !Vm::truth(out[0]) {
            return Ok(float(0.0));
        }
        o1 = add(env.global_vec(G_OUT_ORIGIN), ofs);
    }
    if env.field_true(wz, ENEMY)? && env.field_vec(env.field(wz, ENEMY)?, FORWARD)?[2] != 0.0 {
        let s = env.global_float(G_GRAVITY) * 0.5;
        let s2 = dot(v1, env.field_vec(env.field(wz, ENEMY)?, FORWARD)?);
        if s2 < s {
            v1 = add(v1, scale(env.field_vec(env.field(wz, ENEMY)?, FORWARD)?, s - s2));
        }
    }
    env.call(F_REFSYS_ADD, &[ent(e), ent(wz)])?;
    if rexuiz_game::quakec::bitand(env.field_float(e, FLAGS)?, FLAG_PROJECTILE) == 0.0 {
        let mut h = 0;
        loop {
            h = env.call(F_FINDENTITY, &[ent(h), [env.field_ofs(AIMENT), 0, 0], ent(e)])?[0];
            if !Vm::truth(h) {
                break;
            }
            if env.field_float(h, MOVETYPE)? == MOVETYPE_FOLLOW {
                env.call(F_REFSYS_ADD, &[ent(h), ent(wz)])?;
            }
        }
    }
    env.call(F_TELEPORT_PLAYER, &[ent(wz), ent(e), vec3(sub(o1, ofs)), a1, vec3(v1)])?;
    env.call(F_STORE, &[ent(e)])?;
    let time = env.global_float(G_TIME);
    env.set_field_float(e, TELEPORT_TIME, time)?;
    env.set_field_float(e, FINISHTIME, env.global_float(G_TIME))?;
    env.set_field(e, ZONE, wz)?;
    let dt = dot(sub(o1, o10), v1) * qdiv(1.0, dot(v1, v1));
    if dt < env.global_float(G_FRAMETIME) {
        let finish = env.field_float(e, FINISHTIME)? + (env.global_float(G_FRAMETIME) - dt);
        env.set_field_float(e, FINISHTIME, finish)?;
    }
    if env.field_is(e, CLASSNAME, b"player")? || env.field_is(e, CLASSNAME, b"observer")? {
        let ts = env.call(F_SPAWN, &[])?[0];
        env.call(F_SETMODEL, &[ent(ts), env.string(S_NULL)])?;
        env.set_field(ts, SEND_ENTITY, env.function(F_SEND))?;
        env.set_field_float(ts, SEND_FLAGS, ALL_SEND_FLAGS)?;
        env.set_field(ts, THINK, env.function(F_REMOVE))?;
        env.set_field_float(ts, NEXTTHINK, env.global_float(G_TIME) + 1.0)?;
        env.set_field(ts, OWNER, e)?;
        env.set_field(ts, ENEMY, wz)?;
        env.set_field_float(ts, EFFECTS, EF_NODEPTHTEST)?;
        env.set_field(ts, CLASSNAME, env.string(S_TELEPORTED)[0])?;
        env.set_field_vec(ts, ANGLES, env.field_vec(wz, TRANSFORM)?)?;
        env.set_field(ts, CUSTOMIZE, env.function(F_CUSTOMIZE))?;
    }
    Ok(float(1.0))
}

/// `float() warpzone_shadow_customizeentity`: a shadow (`self`, of its
/// `owner`, still its `wz_shadow`) shown to everyone but its owner, as
/// its owner's body (`body`) is shown to them (its own customize asked,
/// with `self` the body), with its model, alpha and effects.
pub(super) const WARPZONE_SHADOW_CUSTOMIZEENTITY: Rule = Rule {
    function: "warpzone_shadow_customizeentity",
    cvar: "sv_rust_warpzones",
    code: 0xd01dce19d493711e,
    parms: &[],
    returns: 1,
    fields: &["owner", "wz_shadow", "body", "customizeentityforclient", "modelindex", "alpha", "effects"],
    globals: &["self", "other"],
    calls: &[],
    strings: &[],
    run: RuleRun::Acts(|env, _| {
        const OWNER: usize = 0;
        const WZ_SHADOW: usize = 1;
        const BODY: usize = 2;
        const CUSTOMIZE: usize = 3;
        const G_SELF: usize = 0;
        const G_OTHER: usize = 1;
        let me = env.global(G_SELF);
        let owner = env.field(me, OWNER)?;
        if env.global(G_OTHER) == owner || env.field(owner, WZ_SHADOW)? != me {
            return Ok(float(0.0));
        }
        let mut o = env.field(me, OWNER)?;
        if env.field_true(o, BODY)? {
            o = env.field(o, BODY)?;
        }
        let customize = env.field(o, CUSTOMIZE)?;
        if Vm::truth(customize) {
            let e = env.global(G_SELF);
            env.set_global(G_SELF, o);
            let f = env.call_function(env.field(env.global(G_SELF), CUSTOMIZE)? as usize, &[])?;
            env.set_global(G_SELF, e);
            if !Vm::truth(f[0]) {
                return Ok(float(0.0));
            }
        }
        let me = env.global(G_SELF);
        for k in 4..7 {
            let v = env.field(o, k)?;
            env.set_field(me, k, v)?;
        }
        Ok(float(1.0))
    }),
};

/// `void() warpzone_shadow_think`: a shadow (`self`) showing its owner
/// (`owner`, through the zone `enemy`) on the zone's other side, each
/// frame: removed (with its weapon, out of antilag) once its owner left
/// the zone or has another shadow. Else its owner's body (`body`, its
/// angles added) copied: model and levels of detail, a composite model's
/// torso (`weaponentity` tagged to the body, kept in a weapon entity of
/// its own), box, frame, colours, skin, solidity, angles and origin
/// through the zone, and scale (both scales multiplied, 0 counting as 1,
/// for a separate body).
pub(super) const WARPZONE_SHADOW_THINK: Rule = Rule {
    function: "warpzone_shadow_think",
    cvar: "sv_rust_warpzones",
    code: 0xebffbf29b8029f73,
    parms: &[],
    returns: 0,
    fields: &[
        "owner",
        "wz_shadow",
        "angles",
        "body",
        "origin",
        "mins",
        "maxs",
        "enemy",
        "weaponentity",
        "nextthink",
        "modelindex",
        "model",
        "tag_entity",
        "customizeentityforclient",
        "tag_index",
        "modelindex_lod0",
        "modelindex_lod1",
        "modelindex_lod2",
        "frame",
        "colormap",
        "color",
        "skin",
        "scale",
        "solid",
    ],
    globals: &["self", "time"],
    calls: &[
        "warpzone_find",
        "antilag_have",
        "antilag_remove",
        "remove",
        "setmodel",
        "spawn",
        "warpzone_shadow_customizeentity",
        "setorigin",
        "setsize",
        "warpzone_transform_angles",
        "warpzone_transform_origin",
    ],
    strings: &[],
    run: RuleRun::Acts(warpzone_shadow_think),
};

fn warpzone_shadow_think(env: &mut RuleEnv, _: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    const OWNER: usize = 0;
    const WZ_SHADOW: usize = 1;
    const ANGLES: usize = 2;
    const BODY: usize = 3;
    const ORIGIN: usize = 4;
    const MINS: usize = 5;
    const MAXS: usize = 6;
    const ENEMY: usize = 7;
    const WEAPONENTITY: usize = 8;
    const NEXTTHINK: usize = 9;
    const MODELINDEX: usize = 10;
    const MODEL: usize = 11;
    const TAG_ENTITY: usize = 12;
    const CUSTOMIZE: usize = 13;
    const TAG_INDEX: usize = 14;
    const LOD0: usize = 15;
    const LOD1: usize = 16;
    const LOD2: usize = 17;
    const FRAME: usize = 18;
    const COLORMAP: usize = 19;
    const COLOR: usize = 20;
    const SKIN: usize = 21;
    const SCALE: usize = 22;
    const SOLID: usize = 23;
    const G_SELF: usize = 0;
    const G_TIME: usize = 1;
    const F_FIND: usize = 0;
    const F_ANTILAG_HAVE: usize = 1;
    const F_ANTILAG_REMOVE: usize = 2;
    const F_REMOVE: usize = 3;
    const F_SETMODEL: usize = 4;
    const F_SPAWN: usize = 5;
    const F_CUSTOMIZE: usize = 6;
    const F_SETORIGIN: usize = 7;
    const F_SETSIZE: usize = 8;
    const F_ANGLES: usize = 9;
    const F_ORIGIN: usize = 10;
    let s = |env: &RuleEnv| env.global(G_SELF);
    let mut remove_needed = env.field(env.field(s(env), OWNER)?, WZ_SHADOW)? != s(env);
    let o = env.field(s(env), OWNER)?;
    let mut a = env.field_vec(o, ANGLES)?;
    let b = if env.field_true(o, BODY)? {
        let b = env.field(o, BODY)?;
        a = add(a, env.field_vec(b, ANGLES)?);
        b
    } else {
        o
    };
    let (oo, omins, omaxs) = (env.field_vec(o, ORIGIN)?, env.field_vec(o, MINS)?, env.field_vec(o, MAXS)?);
    let found = env.call(F_FIND, &[vec3(add(oo, omins)), vec3(add(env.field_vec(o, ORIGIN)?, omaxs))])?[0];
    if found != env.field(s(env), ENEMY)? {
        env.set_field(env.field(s(env), OWNER)?, WZ_SHADOW, 0)?;
        remove_needed = true;
    }
    if remove_needed {
        if Vm::truth(env.call(F_ANTILAG_HAVE, &[ent(s(env))])?[0]) {
            env.call(F_ANTILAG_REMOVE, &[ent(s(env))])?;
        }
        if env.field_true(s(env), WEAPONENTITY)? {
            env.call(F_REMOVE, &[ent(env.field(s(env), WEAPONENTITY)?)])?;
        }
        env.call(F_REMOVE, &[ent(s(env))])?;
        return void(env);
    }
    env.set_field_float(s(env), NEXTTHINK, env.global_float(G_TIME))?;
    if env.field_float(s(env), MODELINDEX)? != env.field_float(b, MODELINDEX)? {
        env.call(F_SETMODEL, &[ent(s(env)), [env.field(b, MODEL)?, 0, 0]])?;
        env.set_field(s(env), MODELINDEX, env.field(b, MODELINDEX)?)?;
    }
    let bwe = env.field(b, WEAPONENTITY)?;
    if Vm::truth(bwe) && env.field(bwe, TAG_ENTITY)? == b {
        if !env.field_true(s(env), WEAPONENTITY)? {
            let we = env.call(F_SPAWN, &[])?[0];
            env.set_field(s(env), WEAPONENTITY, we)?;
            env.set_field(env.field(s(env), WEAPONENTITY)?, TAG_ENTITY, s(env))?;
            env.set_field(env.field(s(env), WEAPONENTITY)?, CUSTOMIZE, env.function(F_CUSTOMIZE))?;
        }
        let we = env.field(s(env), WEAPONENTITY)?;
        let bwe = env.field(b, WEAPONENTITY)?;
        env.set_field(we, TAG_INDEX, env.field(bwe, TAG_INDEX)?)?;
        env.call(F_SETMODEL, &[ent(we), [env.field(bwe, MODEL)?, 0, 0]])?;
        for k in [MODELINDEX, LOD0, LOD1, LOD2, FRAME, COLORMAP] {
            env.set_field(we, k, env.field(bwe, k)?)?;
        }
        for k in [COLOR, ANGLES] {
            env.set_field_vec(we, k, env.field_vec(bwe, k)?)?;
        }
        for k in [SKIN, SCALE] {
            env.set_field(we, k, env.field(bwe, k)?)?;
        }
        env.call(F_SETORIGIN, &[ent(we), vec3(env.field_vec(bwe, ORIGIN)?)])?;
    } else if env.field_true(s(env), WEAPONENTITY)? {
        env.call(F_REMOVE, &[ent(env.field(s(env), WEAPONENTITY)?)])?;
        env.set_field(s(env), WEAPONENTITY, 0)?;
    }
    for k in [LOD0, LOD1, LOD2] {
        env.set_field(s(env), k, env.field(b, k)?)?;
    }
    env.call(F_SETSIZE, &[ent(s(env)), vec3(env.field_vec(o, MINS)?), vec3(env.field_vec(o, MAXS)?)])?;
    env.set_field(s(env), FRAME, env.field(b, FRAME)?)?;
    env.set_field(s(env), COLORMAP, env.field(b, COLORMAP)?)?;
    env.set_field_vec(s(env), COLOR, env.field_vec(b, COLOR)?)?;
    let angles = env.call(F_ANGLES, &[ent(env.field(s(env), ENEMY)?), vec3(a)])?;
    env.set_field_vec(s(env), ANGLES, vector(angles))?;
    env.set_field(s(env), SKIN, env.field(b, SKIN)?)?;
    env.set_field(s(env), SOLID, env.field(o, SOLID)?)?;
    let at = if o == b {
        env.set_field(s(env), SCALE, env.field(o, SCALE)?)?;
        env.field_vec(o, ORIGIN)?
    } else {
        let os = if env.field_true(o, SCALE)? { env.field_float(o, SCALE)? } else { 1.0 };
        let bs = if env.field_true(b, SCALE)? { env.field_float(b, SCALE)? } else { 1.0 };
        env.set_field_float(s(env), SCALE, os * bs)?;
        add(env.field_vec(o, ORIGIN)?, env.field_vec(b, ORIGIN)?)
    };
    let to = env.call(F_ORIGIN, &[ent(env.field(s(env), ENEMY)?), vec3(at)])?;
    env.call(F_SETORIGIN, &[ent(s(env)), to])?;
    void(env)
}

/// `void(entity inflictor, entity attacker, float _damage, float
/// deathtype, vector hitloc, vector force)
/// warpzone_shadow_event_damage`: a shadow hit passes the damage to its
/// owner (if it can take damage), the place and force back through the
/// zone; never a radius damage's (`damage_radius_running`). The shadow's
/// own velocity is cleared.
pub(super) const WARPZONE_SHADOW_EVENT_DAMAGE: Rule = Rule {
    function: "warpzone_shadow_event_damage",
    cvar: "sv_rust_warpzones",
    code: 0x86d4920c48f8ce52,
    parms: &[1, 1, 1, 1, 3, 3],
    returns: 0,
    fields: &["owner", "takedamage", "enemy", "velocity"],
    globals: &["damage_radius_running", "self"],
    calls: &["warpzone_untransform_origin", "warpzone_untransform_velocity", "damage"],
    strings: &[],
    run: RuleRun::Acts(|env, args| {
        if Vm::truth(env.global(0)) {
            return void(env);
        }
        let me = env.global(1);
        if !env.field_true(env.field(me, 0)?, 1)? {
            return void(env);
        }
        let owner = env.field(me, 0)?;
        let hitloc = env.call(0, &[ent(env.field(env.global(1), 2)?), args[4]])?;
        let force = env.call(1, &[ent(env.field(env.global(1), 2)?), args[5]])?;
        env.call(2, &[ent(owner), args[0], args[1], args[2], args[3], hitloc, force])?;
        env.set_field_vec(env.global(1), 3, [0.0; 3])?;
        void(env)
    }),
};

/// `void() warpzone_touch`: `other` touching a zone (`self`). Never
/// another zone, nor what teleported this frame
/// (`warpzone_teleport_finishtime`), is outside the brush, follows
/// something or is tagged to it. On the front side, not through yet: a
/// visible thing gets a shadow (`wz_shadow`, a `wzshadow` thinking each
/// frame, taking damage for it, in antilag like it). Past the plane,
/// anything moving goes through (`warpzone_teleport`); then, but for an
/// observer, the zone's targets are used (`target` and `target3`, with
/// `activator` the thing), then its other end's (`target` and `target2`,
/// `self` that end); each target field emptied for the use and put back
/// if the use left it empty.
pub(super) const WARPZONE_TOUCH: Rule = Rule {
    function: "warpzone_touch",
    cvar: "sv_rust_warpzones",
    code: 0x7cda7a9dd46be3f1,
    parms: &[],
    returns: 0,
    fields: &[
        "classname",
        "warpzone_teleport_finishtime",
        "absmin",
        "absmax",
        "movetype",
        "tag_entity",
        "origin",
        "modelindex",
        "wz_shadow",
        "enemy",
        "customizeentityforclient",
        "nextthink",
        "think",
        "owner",
        "solid",
        "takedamage",
        "event_damage",
        "target",
        "target3",
        "target2",
    ],
    globals: &["self", "other", "time", "activator"],
    calls: &[
        "warpzone_box_touches_brush",
        "warpzone_entity_origin_offset",
        "warpzone_plane_dist",
        "spawn",
        "warpzone_shadow_customizeentity",
        "warpzone_shadow_think",
        "warpzone_shadow_event_damage",
        "antilag_have",
        "antilag_add",
        "warpzone_teleport",
        "trigger_use_targets",
    ],
    strings: &["wzshadow"],
    run: RuleRun::Acts(warpzone_touch),
};

fn warpzone_touch(env: &mut RuleEnv, _: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    const CLASSNAME: usize = 0;
    const FINISHTIME: usize = 1;
    const ABSMIN: usize = 2;
    const ABSMAX: usize = 3;
    const MOVETYPE: usize = 4;
    const TAG_ENTITY: usize = 5;
    const ORIGIN: usize = 6;
    const MODELINDEX: usize = 7;
    const WZ_SHADOW: usize = 8;
    const ENEMY: usize = 9;
    const CUSTOMIZE: usize = 10;
    const NEXTTHINK: usize = 11;
    const THINK: usize = 12;
    const OWNER: usize = 13;
    const SOLID: usize = 14;
    const TAKEDAMAGE: usize = 15;
    const EVENT_DAMAGE: usize = 16;
    const TARGET: usize = 17;
    const TARGET3: usize = 18;
    const TARGET2: usize = 19;
    const G_SELF: usize = 0;
    const G_OTHER: usize = 1;
    const G_TIME: usize = 2;
    const G_ACTIVATOR: usize = 3;
    const F_TOUCHES: usize = 0;
    const F_OFFSET: usize = 1;
    const F_PLANE_DIST: usize = 2;
    const F_SPAWN: usize = 3;
    const F_SHADOW_CUSTOMIZE: usize = 4;
    const F_SHADOW_THINK: usize = 5;
    const F_SHADOW_DAMAGE: usize = 6;
    const F_ANTILAG_HAVE: usize = 7;
    const F_ANTILAG_ADD: usize = 8;
    const F_TELEPORT: usize = 9;
    const F_USE_TARGETS: usize = 10;
    /// `VM_MOVETYPE_FOLLOW`, `VM_MOVETYPE_NONE`.
    const MOVETYPE_FOLLOW: f32 = 12.0;
    const MOVETYPE_NONE: f32 = 0.0;
    let (me, other) = (env.global(G_SELF), env.global(G_OTHER));
    if env.field_is(other, CLASSNAME, b"trigger_warpzone")? || env.global_float(G_TIME) <= env.field_float(other, FINISHTIME)? {
        return void(env);
    }
    let (absmin, absmax) = (env.field_vec(other, ABSMIN)?, env.field_vec(other, ABSMAX)?);
    if !Vm::truth(env.call(F_TOUCHES, &[vec3(absmin), vec3(absmax), ent(me), ent(other)])?[0]) {
        return void(env);
    }
    let (me, other) = (env.global(G_SELF), env.global(G_OTHER));
    if env.field_float(other, MOVETYPE)? == MOVETYPE_FOLLOW || env.field_true(other, TAG_ENTITY)? {
        return void(env);
    }
    let origin = env.field_vec(other, ORIGIN)?;
    let ofs = env.call(F_OFFSET, &[ent(other)])?;
    let d = f32::from_bits(env.call(F_PLANE_DIST, &[ent(me), vec3(add(origin, vector(ofs)))])?[0]);
    let (me, other) = (env.global(G_SELF), env.global(G_OTHER));
    if d >= 0.0 {
        if env.field_true(other, MODELINDEX)? {
            let e = env.field(other, WZ_SHADOW)?;
            if !Vm::truth(e) || env.field(e, ENEMY)? != me {
                let e = env.call(F_SPAWN, &[])?[0];
                env.set_field(other, WZ_SHADOW, e)?;
                env.set_field(e, CLASSNAME, env.string(0)[0])?;
                env.set_field(e, ENEMY, me)?;
                env.set_field(e, CUSTOMIZE, env.function(F_SHADOW_CUSTOMIZE))?;
                env.set_field_float(e, NEXTTHINK, env.global_float(G_TIME))?;
                env.set_field(e, THINK, env.function(F_SHADOW_THINK))?;
                env.set_field(e, OWNER, other)?;
                env.set_field(e, SOLID, env.field(other, SOLID)?)?;
                if env.field_true(other, TAKEDAMAGE)? {
                    env.set_field(e, TAKEDAMAGE, env.field(other, TAKEDAMAGE)?)?;
                    env.set_field(e, EVENT_DAMAGE, env.function(F_SHADOW_DAMAGE))?;
                }
                if Vm::truth(env.call(F_ANTILAG_HAVE, &[ent(other)])?[0]) {
                    env.call(F_ANTILAG_ADD, &[ent(e)])?;
                }
            }
        }
        return void(env);
    }
    if env.field_float(other, MOVETYPE)? == MOVETYPE_NONE {
        return void(env);
    }
    if env.field_is(other, CLASSNAME, b"observer")? {
        env.call(F_TELEPORT, &[ent(me), ent(other)])?;
        return void(env);
    }
    if !Vm::truth(env.call(F_TELEPORT, &[ent(me), ent(other)])?[0]) {
        return void(env);
    }
    // Uses the targets of `self` (fields `first` and `second`) emptied,
    // each put back if the use left it empty.
    let use_targets = |env: &mut RuleEnv, first: usize, second: usize| -> anyhow::Result<()> {
        let me = env.global(G_SELF);
        let save1 = env.field(me, first)?;
        env.set_field(me, first, 0)?;
        let save2 = env.field(me, second)?;
        env.set_field(me, second, 0)?;
        env.call(F_USE_TARGETS, &[])?;
        let me = env.global(G_SELF);
        if !env.field_true(me, first)? {
            env.set_field(me, first, save1)?;
        }
        if !env.field_true(me, second)? {
            env.set_field(me, second, save2)?;
        }
        Ok(())
    };
    env.set_global(G_ACTIVATOR, env.global(G_OTHER));
    use_targets(env, TARGET, TARGET3)?;
    let oldself = env.global(G_SELF);
    env.set_global(G_SELF, env.field(oldself, ENEMY)?);
    use_targets(env, TARGET, TARGET2)?;
    env.set_global(G_SELF, oldself);
    void(env)
}

/// `float() warpzone_projectile_impact_check`: a projectile (`self`)
/// that hit a zone goes through it instead: traced again from where it
/// was (`warpzone_oldorigin`, a frame at `warpzone_oldvelocity`) through
/// that zone only, its angles and velocity turned. Hitting something
/// right behind the zone: `FALSE`. Too close to the target's plane: moved
/// out along its direction, back where it was if that is in solid
/// (`FALSE`). Else its reference systems added, stored, its teleport
/// time set: `TRUE` (the impact is aborted). The trace globals are kept
/// around finding the zone.
///
/// Compatibility: the distance to move out divides by the projectile's
/// own `warpzone_targetforward` (normally zero), not the zone's, as in
/// QuakeC.
pub(super) const WARPZONE_PROJECTILE_IMPACT_CHECK: Rule = Rule {
    function: "warpzone_projectile_impact_check",
    cvar: "sv_rust_warpzones",
    code: 0xd081bf4d75c04686,
    parms: &[],
    returns: 1,
    fields: &["origin", "mins", "maxs", "velocity", "angles", "warpzone_oldorigin", "warpzone_oldvelocity", "warpzone_targetforward", "warpzone_teleport_time"],
    globals: &["self", "frametime", "trace_endpos", "warpzone_trace_transform", "trace_fraction", "time"],
    calls: &[
        "warpzone_save_trace_globals",
        "warpzone_find",
        "warpzone_restore_trace_globals",
        "warpzone_trace_box_trough_zone",
        "setorigin",
        "warpzone_transform_angles",
        "warpzone_transform_velocity",
        "vlen",
        "max",
        "warpzone_target_plane_dist",
        "normalize",
        "entity_move_out_of_solid_with_type",
        "warpzone_refsys_add",
        "warpzone_projectile_store",
    ],
    strings: &[],
    run: RuleRun::Acts(projectile_impact_check),
};

fn projectile_impact_check(env: &mut RuleEnv, _: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    const ORIGIN: usize = 0;
    const MINS: usize = 1;
    const MAXS: usize = 2;
    const VELOCITY: usize = 3;
    const ANGLES: usize = 4;
    const OLDORIGIN: usize = 5;
    const OLDVELOCITY: usize = 6;
    const TARGETFORWARD: usize = 7;
    const TELEPORT_TIME: usize = 8;
    const G_SELF: usize = 0;
    const G_FRAMETIME: usize = 1;
    const G_ENDPOS: usize = 2;
    const G_TRANSFORM: usize = 3;
    const G_FRACTION: usize = 4;
    const G_TIME: usize = 5;
    const F_SAVE: usize = 0;
    const F_FIND: usize = 1;
    const F_RESTORE: usize = 2;
    const F_TRACE: usize = 3;
    const F_SETORIGIN: usize = 4;
    const F_ANGLES: usize = 5;
    const F_VELOCITY: usize = 6;
    const F_VLEN: usize = 7;
    const F_MAX: usize = 8;
    const F_TARGET_DIST: usize = 9;
    const F_NORMALIZE: usize = 10;
    const F_OUT_OF_SOLID: usize = 11;
    const F_REFSYS_ADD: usize = 12;
    const F_STORE: usize = 13;
    /// `TRACE_MOVE_NORMAL`, `TRACE_MOVE_WORLDONLY` (for
    /// `entity_move_out_of_solid`).
    const MOVE_NORMAL: f32 = 0.0;
    const MOVE_WORLDONLY: f32 = 3.0;
    let scale = rexuiz_game::quakec::scale;
    let s = |env: &RuleEnv| env.global(G_SELF);
    env.call(F_SAVE, &[])?;
    let (o, mins, maxs) = (env.field_vec(s(env), ORIGIN)?, env.field_vec(s(env), MINS)?, env.field_vec(s(env), MAXS)?);
    let wz = env.call(F_FIND, &[vec3(add(o, mins)), vec3(add(env.field_vec(s(env), ORIGIN)?, maxs))])?[0];
    env.call(F_RESTORE, &[])?;
    if !Vm::truth(wz) {
        return Ok(float(0.0));
    }
    let me = s(env);
    let (o0, v0, a0) = (env.field_vec(me, ORIGIN)?, env.field_vec(me, VELOCITY)?, env.field_vec(me, ANGLES)?);
    let old = env.field_vec(me, OLDORIGIN)?;
    let end = add(env.field_vec(me, OLDORIGIN)?, scale(env.field_vec(me, OLDVELOCITY)?, env.global_float(G_FRAMETIME)));
    env.call(
        F_TRACE,
        &[vec3(old), vec3(env.field_vec(me, MINS)?), vec3(env.field_vec(me, MAXS)?), vec3(end), arg(MOVE_NORMAL), ent(me), ent(wz), ent(0)],
    )?;
    env.call(F_SETORIGIN, &[ent(s(env)), vec3(env.global_vec(G_ENDPOS))])?;
    let angles = env.call(F_ANGLES, &[[env.global(G_TRANSFORM), 0, 0], vec3(env.field_vec(s(env), ANGLES)?)])?;
    env.set_field_vec(s(env), ANGLES, vector(angles))?;
    let velocity = env.call(F_VELOCITY, &[[env.global(G_TRANSFORM), 0, 0], vec3(env.field_vec(s(env), VELOCITY)?)])?;
    env.set_field_vec(s(env), VELOCITY, vector(velocity))?;
    if env.global_float(G_FRACTION) < 1.0 {
        return Ok(float(0.0));
    }
    let lo = env.call(F_VLEN, &[vec3(env.field_vec(s(env), MINS)?)])?;
    let hi = env.call(F_VLEN, &[vec3(env.field_vec(s(env), MAXS)?)])?;
    let mpd = f32::from_bits(env.call(F_MAX, &[lo, hi])?[0]);
    let pd = f32::from_bits(env.call(F_TARGET_DIST, &[ent(wz), vec3(env.field_vec(s(env), ORIGIN)?)])?[0]);
    if pd < mpd {
        let dir = vector(env.call(F_NORMALIZE, &[vec3(env.field_vec(s(env), VELOCITY)?)])?);
        let dpd = dot(dir, env.field_vec(s(env), TARGETFORWARD)?);
        let origin = env.field_vec(s(env), ORIGIN)?;
        let dir = vector(env.call(F_NORMALIZE, &[vec3(env.field_vec(s(env), VELOCITY)?)])?);
        env.call(F_SETORIGIN, &[ent(s(env)), vec3(add(origin, scale(dir, qdiv(mpd - pd, dpd))))])?;
        if !Vm::truth(env.call(F_OUT_OF_SOLID, &[ent(s(env)), arg(MOVE_WORLDONLY)])?[0]) {
            env.call(F_SETORIGIN, &[ent(s(env)), vec3(o0)])?;
            env.set_field_vec(s(env), ANGLES, a0)?;
            env.set_field_vec(s(env), VELOCITY, v0)?;
            return Ok(float(0.0));
        }
    }
    env.call(F_REFSYS_ADD, &[ent(s(env)), ent(wz)])?;
    env.call(F_STORE, &[ent(s(env))])?;
    env.set_field_float(s(env), TELEPORT_TIME, env.global_float(G_TIME))?;
    Ok(float(1.0))
}

/// `void(vector org, float rad, vector org0, vector transform, vector
/// shift, float needlineofsight) warpzone_find_radius_recurse`: marks
/// (`warpzone_findradius_hit`) what is within `rad` of `org` (in sight of
/// it if `needlineofsight`), keeping each one's nearest point to `org0`
/// (the search's first origin seen through the zones crossed so far),
/// its offset, the search's origin and radius, and the zones' transform
/// and shift — the nearest finding winning. Through each zone met (its
/// other end marked so it is not crossed back), it searches on from
/// where a line through the zone ends, with what is left of the radius
/// (less 8 each time). Reference systems (`warpzone_refsys`) are only
/// marked.
pub(super) const WARPZONE_FIND_RADIUS_RECURSE: Rule = Rule {
    function: "warpzone_find_radius_recurse",
    cvar: "sv_rust_warpzones",
    code: 0xb7fc5458bd122930,
    parms: &[3, 1, 3, 3, 3, 1],
    returns: 0,
    fields: &[
        "chain",
        "origin",
        "mins",
        "maxs",
        "warpzone_findradius_hit",
        "warpzone_findradius_nearest",
        "warpzone_findradius_dist",
        "warpzone_findradius_findorigin",
        "warpzone_findradius_findradius",
        "classname",
        "warpzone_findradius_next",
        "enemy",
        "warpzone_transform",
        "warpzone_shift",
        "warpzone_targetorigin",
    ],
    globals: &["trace_fraction", "trace_endpos"],
    calls: &[
        "findradius",
        "warpzone_nearest_point_on_box",
        "vm_traceline",
        "vlen",
        "warpzone_transform_origin",
        "anglestransform_multiply",
        "anglestransform_multiply_get_post_shift",
        "bound",
        "warpzone_find_radius_recurse",
    ],
    strings: &[],
    run: RuleRun::Acts(find_radius_recurse),
};

fn find_radius_recurse(env: &mut RuleEnv, args: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    const CHAIN: usize = 0;
    const ORIGIN: usize = 1;
    const MINS: usize = 2;
    const MAXS: usize = 3;
    const HIT: usize = 4;
    const NEAREST: usize = 5;
    const DIST: usize = 6;
    const FINDORIGIN: usize = 7;
    const FINDRADIUS: usize = 8;
    const CLASSNAME: usize = 9;
    const NEXT: usize = 10;
    const ENEMY: usize = 11;
    const TRANSFORM: usize = 12;
    const SHIFT: usize = 13;
    const TARGETORIGIN: usize = 14;
    const G_FRACTION: usize = 0;
    const G_ENDPOS: usize = 1;
    const F_FINDRADIUS: usize = 0;
    const F_NEAREST: usize = 1;
    const F_TRACELINE: usize = 2;
    const F_VLEN: usize = 3;
    const F_ORIGIN: usize = 4;
    const F_MULTIPLY: usize = 5;
    const F_POST_SHIFT: usize = 6;
    const F_BOUND: usize = 7;
    const F_RECURSE: usize = 8;
    let (org, rad, org0, transform, shift, sight) = (vector(args[0]), f32::from_bits(args[1][0]), vector(args[2]), args[3], args[4], args[5]);
    if rad <= 0.0 {
        return void(env);
    }
    let vlen = |env: &mut RuleEnv, v: [f32; 3]| -> anyhow::Result<f32> { Ok(f32::from_bits(env.call(F_VLEN, &[vec3(v)])?[0])) };
    let mut e = env.call(F_FINDRADIUS, &[vec3(org), arg(rad)])?[0];
    let mut wz = 0;
    while Vm::truth(e) {
        let o = env.field_vec(e, ORIGIN)?;
        let lo = add(o, env.field_vec(e, MINS)?);
        let hi = add(env.field_vec(e, ORIGIN)?, env.field_vec(e, MAXS)?);
        let p = vector(env.call(F_NEAREST, &[vec3(lo), vec3(hi), vec3(org0)])?);
        if Vm::truth(sight[0]) {
            env.call(F_TRACELINE, &[vec3(org), vec3(p), arg(MOVE_NOMONSTERS), ent(e)])?;
            if env.global_float(G_FRACTION) < 1.0 {
                e = env.field(e, CHAIN)?;
                continue;
            }
        }
        let nearer = !env.field_true(e, HIT)? || {
            let had = vlen(env, env.field_vec(e, DIST)?)?;
            had > vlen(env, sub(org0, p))?
        };
        if nearer {
            env.set_field_vec(e, NEAREST, p)?;
            env.set_field_vec(e, DIST, sub(org0, p))?;
            env.set_field_vec(e, FINDORIGIN, org)?;
            env.set_field_float(e, FINDRADIUS, rad)?;
            if env.field_is(e, CLASSNAME, b"warpzone_refsys")? {
                // Ignored: its own transform must stay.
            } else if env.field_is(e, CLASSNAME, b"trigger_warpzone")? {
                env.set_field(e, NEXT, wz)?;
                wz = e;
                env.set_field_float(e, HIT, 1.0)?;
                env.set_field_vec(env.field(e, ENEMY)?, DIST, [0.0; 3])?;
                env.set_field_float(env.field(e, ENEMY)?, HIT, 1.0)?;
            } else {
                env.set_field_vec(e, TRANSFORM, vector(transform))?;
                env.set_field_vec(e, SHIFT, vector(shift))?;
                env.set_field_float(e, HIT, 1.0)?;
            }
        }
        e = env.field(e, CHAIN)?;
    }
    let mut e = wz;
    while Vm::truth(e) {
        let org0_new = env.call(F_ORIGIN, &[ent(e), vec3(org)])?;
        env.call(F_TRACELINE, &[vec3(env.field_vec(e, TARGETORIGIN)?), org0_new, arg(MOVE_NOMONSTERS), ent(e)])?;
        let org_new = env.global_vec(G_ENDPOS);
        let transform_new = env.call(F_MULTIPLY, &[vec3(env.field_vec(e, TRANSFORM)?), transform])?;
        let shift_new = env.call(F_POST_SHIFT, &[vec3(env.field_vec(e, TRANSFORM)?), vec3(env.field_vec(e, SHIFT)?), transform, shift])?;
        let gone = vlen(env, sub(org_new, vector(org0_new)))?;
        let left = env.call(F_BOUND, &[arg(0.0), arg(rad - gone), arg(rad - 8.0)])?;
        env.call(F_RECURSE, &[vec3(org_new), left, org0_new, transform_new, shift_new, sight])?;
        env.set_field_float(e, HIT, 0.0)?;
        env.set_field_float(env.field(e, ENEMY)?, HIT, 0.0)?;
        e = env.field(e, NEXT)?;
    }
    void(env)
}

/// `entity(vector org, float rad, float needlineofsight)
/// warpzone_find_radius_real`: what is within `rad` of `org`, through
/// the zones (`warpzone_find_radius_recurse`), as a chain (`chain`), the
/// marks cleared. Returns its first entity.
pub(super) const WARPZONE_FIND_RADIUS_REAL: Rule = Rule {
    function: "warpzone_find_radius_real",
    cvar: "sv_rust_warpzones",
    code: 0xcccd7c066ebeb3f8,
    parms: &[3, 1, 1],
    returns: 1,
    fields: &["warpzone_findradius_hit", "chain"],
    globals: &[],
    calls: &["warpzone_find_radius_recurse", "findchainfloat"],
    strings: &[],
    run: RuleRun::Acts(|env, args| {
        env.call(0, &[args[0], args[1], args[0], vec3([0.0; 3]), vec3([0.0; 3]), args[2]])?;
        let e0 = env.call(1, &[[env.field_ofs(0), 0, 0], arg(1.0)])?[0];
        let mut e = e0;
        while Vm::truth(e) {
            env.set_field_float(e, 0, 0.0)?;
            e = env.field(e, 1)?;
        }
        Ok(Some(ent(e0)))
    }),
};

/// `vector(vector planep, vector planen, vector linep, vector linev)
/// warpzone_plane_and_line_cross`: where the line (`linep` along
/// `linev`) crosses the plane (through `planep`, normal `planen`); each
/// coordinate the line's own where it does not move along it. Computed
/// term by term in QuakeC's order.
pub(super) const WARPZONE_PLANE_AND_LINE_CROSS: Rule = Rule {
    function: "warpzone_plane_and_line_cross",
    cvar: "sv_rust_warpzones",
    code: 0x6b066ee4b06dac4,
    parms: &[3, 3, 3, 3],
    returns: 3,
    fields: &[],
    globals: &[],
    calls: &[],
    strings: &[],
    run: RuleRun::Acts(|_, args| Ok(Some(vec3(plane_and_line_cross(vector(args[0]), vector(args[1]), vector(args[2]), vector(args[3])))))),
};

/// [`WARPZONE_PLANE_AND_LINE_CROSS`]'s computation.
pub fn plane_and_line_cross(p: [f32; 3], n: [f32; 3], l: [f32; 3], v: [f32; 3]) -> [f32; 3] {
    let denom = n[0] * v[0] + n[1] * v[1] + n[2] * v[2];
    let mut cross = [0.0; 3];
    // For coordinate `k`, the other two `a` and `b` in QuakeC's order.
    for (k, a, b) in [(0, 1, 2), (1, 0, 2), (2, 1, 0)] {
        cross[k] = if v[k] == 0.0 {
            l[k]
        } else {
            qdiv(v[k] * (p[k] * n[k] + n[a] * (p[a] - l[a]) + n[b] * (p[b] - l[b])) + l[k] * (n[a] * v[a] + n[b] * v[b]), denom)
        };
    }
    cross
}

/// `void(vector from, vector endpos, vector to)
/// warpzone_trace_triangle_callback`: each piece of a trace seen from a
/// visual origin (`warpzone_trace_triangle_visual_from`, through the
/// zones crossed): where it ends seen from there (crossing the zone's
/// plane, or the trace's direction's, when the piece stopped), given to
/// the real callback (`warpzone_trace_triangle_real_callback`), then
/// taken back through the zones as the next visual origin.
pub(super) const WARPZONE_TRACE_TRIANGLE_CALLBACK: Rule = Rule {
    function: "warpzone_trace_triangle_callback",
    cvar: "sv_rust_warpzones",
    code: 0xaa98ded3881c952c,
    parms: &[3, 3, 3],
    returns: 0,
    fields: &["classname", "warpzone_forward"],
    globals: &["warpzone_trace_transform", "warpzone_trace_triangle_visual_from", "trace_fraction", "trace_ent", "warpzone_trace_dir", "warpzone_trace_triangle_real_callback"],
    calls: &["warpzone_transform_origin", "warpzone_plane_and_line_cross", "warpzone_untransform_origin"],
    strings: &[],
    run: RuleRun::Acts(|env, args| {
        const G_TRANSFORM: usize = 0;
        const G_VISUAL_FROM: usize = 1;
        const G_FRACTION: usize = 2;
        const G_ENT: usize = 3;
        const G_DIR: usize = 4;
        const G_CALLBACK: usize = 5;
        let (endpos, to) = (args[1], vector(args[2]));
        let o = vector(env.call(0, &[[env.global(G_TRANSFORM), 0, 0], vec3(env.global_vec(G_VISUAL_FROM))])?);
        let to_visual = if env.global_float(G_FRACTION) < 1.0 {
            let hit = env.global(G_ENT);
            let normal = if Vm::truth(hit) && env.field_is(hit, 0, b"trigger_warpzone")? {
                env.field_vec(env.global(G_ENT), 1)?
            } else {
                env.global_vec(G_DIR)
            };
            env.call(1, &[endpos, vec3(normal), vec3(o), vec3(sub(o, to))])?
        } else {
            endpos
        };
        let callback = env.global(G_CALLBACK);
        if Vm::truth(callback) {
            env.call_function(callback as usize, &[vec3(o), to_visual, vec3(to)])?;
        }
        let back = env.call(2, &[[env.global(G_TRANSFORM), 0, 0], to_visual])?;
        env.set_global_vec(G_VISUAL_FROM, vector(back));
        void(env)
    }),
};

/// `void(vector org, vector org_visual, vector end, float nomonsters,
/// entity forent, warpzone_trace_callback_t cb) warpzone_trace_triangle`:
/// a line traced through the zones, its pieces seen from `org_visual`
/// and given to `cb` (`warpzone_trace_triangle_callback`); when it
/// stops short, traced on from just past where it stopped, its end and
/// visual origin through the zones crossed, at most 10 times, until it
/// reaches its end (within a unit).
pub(super) const WARPZONE_TRACE_TRIANGLE: Rule = Rule {
    function: "warpzone_trace_triangle",
    cvar: "sv_rust_warpzones",
    code: 0xbaaa167eb2d174d2,
    parms: &[3, 3, 3, 1, 1, 1],
    returns: 0,
    fields: &[],
    globals: &["warpzone_trace_triangle_visual_from", "warpzone_trace_triangle_real_callback", "trace_fraction", "warpzone_trace_transform", "trace_endpos", "warpzone_trace_dir"],
    calls: &["warpzone_trace_box_trough_zone", "warpzone_trace_triangle_callback", "warpzone_transform_origin", "vlen"],
    strings: &[],
    run: RuleRun::Acts(|env, args| {
        const G_VISUAL_FROM: usize = 0;
        const G_CALLBACK: usize = 1;
        const G_FRACTION: usize = 2;
        const G_TRANSFORM: usize = 3;
        const G_ENDPOS: usize = 4;
        const G_DIR: usize = 5;
        let (mut org, mut end) = (vector(args[0]), vector(args[2]));
        env.set_global_vec(G_VISUAL_FROM, vector(args[1]));
        env.set_global(G_CALLBACK, args[5][0]);
        let mut antiloop = 0.0f32;
        while antiloop < 10.0 {
            let cb = env.function(1);
            env.call(0, &[vec3(org), vec3([0.0; 3]), vec3([0.0; 3]), vec3(end), args[3], args[4], ent(0), [cb, 0, 0]])?;
            if env.global_float(G_FRACTION) == 1.0 {
                break;
            }
            end = vector(env.call(2, &[[env.global(G_TRANSFORM), 0, 0], vec3(end)])?);
            let left = f32::from_bits(env.call(3, &[vec3(sub(env.global_vec(G_ENDPOS), end))])?[0]);
            if left < 1.0 {
                break;
            }
            org = add(env.global_vec(G_ENDPOS), env.global_vec(G_DIR));
            let from = env.call(2, &[[env.global(G_TRANSFORM), 0, 0], vec3(env.global_vec(G_VISUAL_FROM))])?;
            env.set_global_vec(G_VISUAL_FROM, vector(from));
            antiloop += 1.0;
        }
        void(env)
    }),
};

/// `warpzone_find_nearest_origin_length` for a straight way from `from`
/// to `to`: its length, or -1 when `trace_check` is above 1 and a line
/// (the rule's call key 0) does not reach `to`.
fn nearest_origin_straight(env: &mut RuleEnv, from: [f32; 3], to: [f32; 3], trace_check: f32, vlen_key: usize, length_key: usize, endpos_key: usize) -> anyhow::Result<()> {
    let vlen = |env: &mut RuleEnv, v: [f32; 3]| -> anyhow::Result<f32> { Ok(f32::from_bits(env.call(vlen_key, &[vec3(v)])?[0])) };
    let length = if trace_check > 1.0 {
        env.call(0, &[vec3(from), vec3(to), arg(MOVE_NOMONSTERS), ent(0)])?;
        if vlen(env, sub(env.global_vec(endpos_key), to))? < 1.0 { vlen(env, sub(to, from))? } else { -1.0 }
    } else {
        vlen(env, sub(to, from))?
    };
    env.set_global_float(length_key, length);
    Ok(())
}

/// `vector(vector from, vector to, float trace_check)
/// warpzone_find_nearest_origin_real`: `to`, or its image through a zone
/// if nearer from `from` (`warpzone_find_nearest_origin_length` that
/// length; -1 for none in sight). With `trace_check`, an image counts
/// only if a line through the zones reaches it; above 1, `to` itself too.
///
/// Compatibility: the image's line is checked against `to`, not the
/// image, as in QuakeC.
pub(super) const WARPZONE_FIND_NEAREST_ORIGIN_REAL: Rule = Rule {
    function: "warpzone_find_nearest_origin_real",
    cvar: "sv_rust_warpzones",
    code: 0x64fba3427f431c3d,
    parms: &[3, 3, 1],
    returns: 3,
    fields: &["warpzone_chain"],
    globals: &["warpzone_find_nearest_origin_length", "trace_endpos", "warpzone_chain_begin"],
    calls: &["warpzone_trace_line", "vlen", "warpzone_transform_origin"],
    strings: &[],
    run: RuleRun::Acts(|env, args| {
        const G_LENGTH: usize = 0;
        const G_ENDPOS: usize = 1;
        const G_BEGIN: usize = 2;
        let (from, to, trace_check) = (vector(args[0]), vector(args[1]), f32::from_bits(args[2][0]));
        nearest_origin_straight(env, from, to, trace_check, 1, G_LENGTH, G_ENDPOS)?;
        let vlen = |env: &mut RuleEnv, v: [f32; 3]| -> anyhow::Result<f32> { Ok(f32::from_bits(env.call(1, &[vec3(v)])?[0])) };
        let mut nearest = to;
        let mut e = env.global(G_BEGIN);
        while Vm::truth(e) {
            let warped = vector(env.call(2, &[ent(e), vec3(to)])?);
            let length = vlen(env, sub(warped, from))?;
            if length < env.global_float(G_LENGTH) || env.global_float(G_LENGTH) < 0.0 {
                if trace_check != 0.0 {
                    env.call(0, &[vec3(from), vec3(warped), arg(MOVE_NOMONSTERS), ent(0)])?;
                    if vlen(env, sub(env.global_vec(G_ENDPOS), to))? < 1.0 {
                        env.set_global_float(G_LENGTH, length);
                        nearest = warped;
                    }
                } else {
                    env.set_global_float(G_LENGTH, length);
                    nearest = warped;
                }
            }
            e = env.field(e, 0)?;
        }
        Ok(Some(vec3(nearest)))
    }),
};

/// `vector(vector from, vector to, float trace_check)
/// warpzone_find_nearest_origin_stub`: without zones, `to`, its length
/// (`warpzone_find_nearest_origin_length`) as the real one's.
pub(super) const WARPZONE_FIND_NEAREST_ORIGIN_STUB: Rule = Rule {
    function: "warpzone_find_nearest_origin_stub",
    cvar: "sv_rust_warpzones",
    code: 0xe168a1e8ba49e75,
    parms: &[3, 3, 1],
    returns: 3,
    fields: &[],
    globals: &["warpzone_find_nearest_origin_length", "trace_endpos"],
    calls: &["vm_traceline", "vlen"],
    strings: &[],
    run: RuleRun::Acts(|env, args| {
        nearest_origin_straight(env, vector(args[0]), vector(args[1]), f32::from_bits(args[2][0]), 1, 0, 1)?;
        Ok(Some(args[1]))
    }),
};

/// `void(entity wz) warpzone_chain_add`: the zone put first in the chain
/// (`warpzone_chain_begin`, `warpzone_chain`), unless already in it.
pub(super) const WARPZONE_CHAIN_ADD: Rule = Rule {
    function: "warpzone_chain_add",
    cvar: "sv_rust_warpzones",
    code: 0x3a6bd979d8c88072,
    parms: &[1],
    returns: 0,
    fields: &["warpzone_chain"],
    globals: &["warpzone_chain_begin"],
    calls: &[],
    strings: &[],
    run: RuleRun::Acts(|env, args| {
        let wz = args[0][0];
        let mut e = env.global(0);
        while Vm::truth(e) {
            if e == wz {
                return void(env);
            }
            e = env.field(e, 0)?;
        }
        env.set_field(wz, 0, env.global(0))?;
        env.set_global(0, wz);
        void(env)
    }),
};

/// `void(vector org, vector end, float nomonsters, entity forent, entity
/// zone, warpzone_trace_callback_t cb)
/// warpzone_trace_line_trough_zone_real`: a line through the zones.
pub(super) const WARPZONE_TRACE_LINE_TROUGH_ZONE_REAL: Rule = Rule {
    function: "warpzone_trace_line_trough_zone_real",
    cvar: "sv_rust_warpzones",
    code: 0x87f22b892937cfa4,
    parms: &[3, 3, 1, 1, 1, 1],
    returns: 0,
    fields: &[],
    globals: &[],
    calls: &["warpzone_trace_box_trough_zone_real"],
    strings: &[],
    run: RuleRun::Acts(|env, args| {
        env.call(0, &[args[0], vec3([0.0; 3]), vec3([0.0; 3]), args[1], args[2], args[3], args[4], args[5]])?;
        void(env)
    }),
};

/// `vector(entity wz, vector v) warpzone_transform_velocity_stub`:
/// without zones, `v`.
pub(super) const WARPZONE_TRANSFORM_VELOCITY_STUB: Rule = Rule {
    function: "warpzone_transform_velocity_stub",
    cvar: "sv_rust_warpzones",
    code: 0x67e86aee465fade3,
    parms: &[1, 3],
    returns: 3,
    fields: &[],
    globals: &[],
    calls: &[],
    strings: &[],
    run: RuleRun::Acts(|_, args| Ok(Some(args[1]))),
};

/// `void(vector org, vector mi, vector ma, vector end, float nomonsters,
/// entity forent, entity zone, warpzone_trace_callback_t cb)
/// warpzone_trace_box_trough_zone_stub`: without zones, a box traced
/// (`vm_tracebox`), its one piece given to `cb` (ending where it hit).
pub(super) const WARPZONE_TRACE_BOX_TROUGH_ZONE_STUB: Rule = Rule {
    function: "warpzone_trace_box_trough_zone_stub",
    cvar: "sv_rust_warpzones",
    code: 0xad37172d29709b2a,
    parms: &[3, 3, 3, 3, 1, 1, 1, 1],
    returns: 0,
    fields: &[],
    globals: &["trace_endpos"],
    calls: &["vm_tracebox"],
    strings: &[],
    run: RuleRun::Acts(|env, args| {
        env.call(0, &[args[0], args[1], args[2], args[3], args[4], args[5]])?;
        if Vm::truth(args[7][0]) {
            let end = vec3(env.global_vec(0));
            env.call_function(args[7][0] as usize, &[args[0], end, end])?;
        }
        void(env)
    }),
};

/// `void(vector org, vector end, float nomonsters, entity forent, entity
/// zone, warpzone_trace_callback_t cb)
/// warpzone_trace_line_trough_zone_stub`: a line (`vm_traceline`), so.
pub(super) const WARPZONE_TRACE_LINE_TROUGH_ZONE_STUB: Rule = Rule {
    function: "warpzone_trace_line_trough_zone_stub",
    cvar: "sv_rust_warpzones",
    code: 0x9ed02a29c3110996,
    parms: &[3, 3, 1, 1, 1, 1],
    returns: 0,
    fields: &[],
    globals: &["trace_endpos"],
    calls: &["vm_traceline"],
    strings: &[],
    run: RuleRun::Acts(|env, args| {
        env.call(0, &[args[0], args[1], args[2], args[3]])?;
        if Vm::truth(args[5][0]) {
            let end = vec3(env.global_vec(0));
            env.call_function(args[5][0] as usize, &[args[0], end, end])?;
        }
        void(env)
    }),
};

/// `void(vector org, vector org_visual, vector end,
/// warpzone_trace_callback_t cb) warpzone_draw_effect_triangle_real`: an
/// effect's line through the zones (`warpzone_trace_triangle`).
pub(super) const WARPZONE_DRAW_EFFECT_TRIANGLE_REAL: Rule = Rule {
    function: "warpzone_draw_effect_triangle_real",
    cvar: "sv_rust_warpzones",
    code: 0xa0db5e1b9794b7f1,
    parms: &[3, 3, 3, 1],
    returns: 0,
    fields: &[],
    globals: &[],
    calls: &["warpzone_trace_triangle"],
    strings: &[],
    run: RuleRun::Acts(|env, args| {
        env.call(0, &[args[0], args[1], args[2], arg(MOVE_NOMONSTERS), ent(0), args[3]])?;
        void(env)
    }),
};

/// `void(vector org, vector org_visual, vector end,
/// warpzone_trace_callback_t cb) warpzone_draw_effect_triangle_stub`:
/// without zones, `cb` from `org_visual` to `end`.
pub(super) const WARPZONE_DRAW_EFFECT_TRIANGLE_STUB: Rule = Rule {
    function: "warpzone_draw_effect_triangle_stub",
    cvar: "sv_rust_warpzones",
    code: 0x435ad54cfaad777e,
    parms: &[3, 3, 3, 1],
    returns: 0,
    fields: &[],
    globals: &[],
    calls: &[],
    strings: &[],
    run: RuleRun::Acts(|env, args| {
        env.call_function(args[3][0] as usize, &[args[1], args[2], args[2]])?;
        void(env)
    }),
};

/// The function globals `warpzone_init` and `warpzone_enable` set, in
/// order; then `warpzone_chain_begin`.
const WARPZONE_FUNCTION_GLOBALS: &[&str] = &[
    "warpzone_find_nearest_origin",
    "warpzone_find_radius",
    "warpzone_draw_effect_triangle",
    "warpzone_trace_box",
    "warpzone_trace_line",
    "warpzone_trace_box_trough_zone",
    "warpzone_trace_line_trough_zone",
    "warpzone_untransform_origin",
    "warpzone_transform_origin",
    "warpzone_transform_velocity",
    "warpzone_chain_begin",
];

/// Each function global set to the rule's call `k` (in
/// [`WARPZONE_FUNCTION_GLOBALS`]' order), then the hook (call key 10).
fn set_functions(env: &mut RuleEnv) -> anyhow::Result<()> {
    for k in 0..10 {
        let f = env.function(k);
        env.set_global(k, f);
    }
    Ok(())
}

/// `void() warpzone_init`: no zone yet: the functions without zones
/// (`_stub`, the engine's traces), an empty chain, then
/// `warpzone_init_hook`.
pub(super) const WARPZONE_INIT: Rule = Rule {
    function: "warpzone_init",
    cvar: "sv_rust_warpzones",
    code: 0xfb707cbcb9964db8,
    parms: &[],
    returns: 0,
    fields: &[],
    globals: WARPZONE_FUNCTION_GLOBALS,
    calls: &[
        "warpzone_find_nearest_origin_stub",
        "warpzone_find_radius_stub",
        "warpzone_draw_effect_triangle_stub",
        "vm_tracebox",
        "vm_traceline",
        "warpzone_trace_box_trough_zone_stub",
        "warpzone_trace_line_trough_zone_stub",
        "warpzone_untransform_origin_stub",
        "warpzone_transform_origin_stub",
        "warpzone_transform_velocity_stub",
        "warpzone_init_hook",
    ],
    strings: &[],
    run: RuleRun::Acts(|env, _| {
        set_functions(env)?;
        env.set_global(10, 0);
        env.call(10, &[])?;
        void(env)
    }),
};

/// `void() warpzone_enable`: zones there: the functions through them
/// (`_real`), then `warpzone_enable_hook`.
pub(super) const WARPZONE_ENABLE: Rule = Rule {
    function: "warpzone_enable",
    cvar: "sv_rust_warpzones",
    code: 0x6e642b4ca9501b54,
    parms: &[],
    returns: 0,
    fields: &[],
    globals: WARPZONE_FUNCTION_GLOBALS,
    calls: &[
        "warpzone_find_nearest_origin_real",
        "warpzone_find_radius_real",
        "warpzone_draw_effect_triangle_real",
        "warpzone_trace_box_real",
        "warpzone_trace_line_real",
        "warpzone_trace_box_trough_zone_real",
        "warpzone_trace_line_trough_zone_real",
        "warpzone_untransform_origin_real",
        "warpzone_transform_origin_real",
        "warpzone_transform_velocity_real",
        "warpzone_enable_hook",
    ],
    strings: &[],
    run: RuleRun::Acts(|env, _| {
        set_functions(env)?;
        env.call(10, &[])?;
        void(env)
    }),
};

/// `void() warpzone_shutdown`: `warpzone_shutdown_hook`.
pub(super) const WARPZONE_SHUTDOWN: Rule = Rule {
    function: "warpzone_shutdown",
    cvar: "sv_rust_warpzones",
    code: 0x9a95caca9db5f1b7,
    parms: &[],
    returns: 0,
    fields: &[],
    globals: &[],
    calls: &["warpzone_shutdown_hook"],
    strings: &[],
    run: RuleRun::Acts(|env, _| {
        env.call(0, &[])?;
        void(env)
    }),
};

/// `float(entity w, entity e, vector o, vector ofs)
/// warpzone_move_out_of_solid`: a place for `e` at `o` (its point
/// `ofs` away), coming out of zone `w`: `o` itself if `e`'s box fits;
/// else, the box's diagonal away along each try direction, a box traced
/// back to `o` that does not start in solid, its end kept
/// (`warpzone_move_out_of_solid_origin`) once a line from that side
/// reaches the point. The tries: the 26 axis and diagonal directions,
/// or, out of a zone with a target (`enemy`), 16 around and ahead of its
/// forward direction. Returns 1, or 0 (the point in solid, or no try
/// fit).
pub(super) const WARPZONE_MOVE_OUT_OF_SOLID: Rule = Rule {
    function: "warpzone_move_out_of_solid",
    cvar: "sv_rust_warpzones",
    code: 0x753bac0d5cbd86b3,
    parms: &[1, 1, 3, 3],
    returns: 1,
    fields: &["mins", "maxs", "enemy", "warpzone_forward"],
    globals: &["trace_startsolid", "warpzone_move_out_of_solid_origin", "trace_endpos", "trace_fraction", "v_forward", "v_right", "v_up"],
    calls: &["vm_traceline", "vm_tracebox", "vlen", "vectoangles", "makevectors"],
    strings: &[],
    run: RuleRun::Acts(move_out_of_solid),
};

/// [`WARPZONE_MOVE_OUT_OF_SOLID`]'s fixed tries, in QuakeC's order.
const OUT_OF_SOLID_DIRECTIONS: [[f32; 3]; 26] = [
    [0.0, 0.0, 1.0],
    [0.0, 1.0, 0.0],
    [1.0, 0.0, 0.0],
    [0.0, 0.0, -1.0],
    [0.0, -1.0, 0.0],
    [-1.0, 0.0, 0.0],
    [0.0, 1.0, 1.0],
    [1.0, 1.0, 0.0],
    [1.0, 0.0, 1.0],
    [0.0, -1.0, -1.0],
    [-1.0, -1.0, 0.0],
    [-1.0, 0.0, -1.0],
    [0.0, -1.0, 1.0],
    [-1.0, 1.0, 0.0],
    [1.0, 0.0, -1.0],
    [0.0, 1.0, -1.0],
    [1.0, -1.0, 0.0],
    [-1.0, 0.0, 1.0],
    [-1.0, -1.0, -1.0],
    [-1.0, -1.0, 1.0],
    [-1.0, 1.0, -1.0],
    [1.0, -1.0, -1.0],
    [-1.0, 1.0, 1.0],
    [1.0, 1.0, -1.0],
    [1.0, -1.0, 1.0],
    [1.0, 1.0, 1.0],
];

fn move_out_of_solid(env: &mut RuleEnv, args: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    const MINS: usize = 0;
    const MAXS: usize = 1;
    const ENEMY: usize = 2;
    const FORWARD: usize = 3;
    const G_STARTSOLID: usize = 0;
    const G_OUT: usize = 1;
    const G_ENDPOS: usize = 2;
    const G_FRACTION: usize = 3;
    const G_FORWARD: usize = 4;
    const G_RIGHT: usize = 5;
    const G_UP: usize = 6;
    const F_TRACELINE: usize = 0;
    const F_TRACEBOX: usize = 1;
    const F_VLEN: usize = 2;
    const F_VECTOANGLES: usize = 3;
    const F_MAKEVECTORS: usize = 4;
    let scale = rexuiz_game::quakec::scale;
    let (w, e, o) = (args[0][0], args[1][0], vector(args[2]));
    let o2 = add(o, vector(args[3]));
    env.call(F_TRACELINE, &[vec3(o2), vec3(o2), arg(MOVE_NOMONSTERS), ent(e)])?;
    if truth(env.global(G_STARTSOLID)) {
        return Ok(float(0.0));
    }
    let tracebox = |env: &mut RuleEnv, from: [f32; 3]| -> anyhow::Result<()> {
        let (mins, maxs) = (env.field_vec(e, MINS)?, env.field_vec(e, MAXS)?);
        env.call(F_TRACEBOX, &[vec3(from), vec3(mins), vec3(maxs), vec3(o), arg(MOVE_NOMONSTERS), ent(e)])?;
        Ok(())
    };
    tracebox(env, o)?;
    if !truth(env.global(G_STARTSOLID)) {
        env.set_global_vec(G_OUT, o);
        return Ok(float(1.0));
    }
    let diagonal = add(sub([0.0; 3], env.field_vec(e, MINS)?), env.field_vec(e, MAXS)?);
    let s = f32::from_bits(env.call(F_VLEN, &[vec3(diagonal)])?[0]);
    // `CHECKDIR(x)`: the box from `x` times the diagonal away; a line
    // from that side to the point.
    let check = |env: &mut RuleEnv, x: [f32; 3]| -> anyhow::Result<bool> {
        tracebox(env, add(o, scale(x, s)))?;
        if truth(env.global(G_STARTSOLID)) {
            return Ok(false);
        }
        env.set_global_vec(G_OUT, env.global_vec(G_ENDPOS));
        env.call(F_TRACELINE, &[vec3(add(o2, scale(x, s))), vec3(o2), arg(MOVE_NOMONSTERS), ent(e)])?;
        Ok(env.global_float(G_FRACTION) == 1.0)
    };
    let outdir = if env.field_true(w, ENEMY)? { env.field_vec(env.field(w, ENEMY)?, FORWARD)? } else { [0.0; 3] };
    if outdir == [0.0; 3] {
        for x in OUT_OF_SOLID_DIRECTIONS {
            if check(env, x)? {
                return Ok(float(1.0));
            }
        }
        return Ok(float(0.0));
    }
    let angles = env.call(F_VECTOANGLES, &[vec3(outdir)])?;
    env.call(F_MAKEVECTORS, &[angles])?;
    let (f, r, u) = (env.global_vec(G_FORWARD), env.global_vec(G_RIGHT), env.global_vec(G_UP));
    // `-v` is `'0 0 0' - v` in QuakeC, then left to right.
    let neg = |v: [f32; 3]| sub([0.0; 3], v);
    let tries = [
        u,
        neg(u),
        r,
        neg(r),
        add(u, r),
        sub(neg(u), r),
        sub(r, u),
        add(neg(r), u),
        add(u, f),
        add(neg(u), f),
        add(r, f),
        add(neg(r), f),
        add(add(u, r), f),
        add(sub(neg(u), r), f),
        add(sub(r, u), f),
        add(add(neg(r), u), f),
    ];
    for x in tries {
        if check(env, x)? {
            return Ok(float(1.0));
        }
    }
    Ok(float(0.0))
}

/// QuakeC's truth of a float global's bits (`IF`, `IFNOT`).
fn truth(bits: u32) -> bool {
    Vm::truth(bits)
}

/// `float() warpzone_projectile_touch_handle`: a projectile touching a
/// zone, or teleported by one now (`warpzone_projectile_impact_check`),
/// is updated (`projectile_update_after_teleport`) and touches nothing;
/// so too one already teleported this frame, put back where it was. Else
/// the next handler's answer.
pub(super) const WARPZONE_PROJECTILE_TOUCH_HANDLE: Rule = Rule {
    function: "warpzone_projectile_touch_handle",
    cvar: "sv_rust_warpzones",
    code: 0x5651106c250405d2,
    parms: &[],
    returns: 1,
    fields: &["classname", "warpzone_teleport_time", "warpzone_oldorigin", "velocity", "warpzone_oldvelocity", "angles", "warpzone_oldangles"],
    globals: &["self", "other", "time"],
    calls: &["projectile_update_after_teleport", "warpzone_projectile_impact_check", "setorigin", "warpzone_projectile_touch_handle_next"],
    strings: &[],
    run: RuleRun::Acts(|env, _| {
        let (me, other) = (env.global(0), env.global(1));
        let handled = env.field_is(other, 0, b"trigger_warpzone")? || Vm::truth(env.call(1, &[])?[0]) || {
            if env.field_float(me, 1)? == env.global_float(2) {
                env.call(2, &[ent(me), vec3(env.field_vec(me, 2)?)])?;
                env.set_field_vec(me, 3, env.field_vec(me, 4)?)?;
                env.set_field_vec(me, 5, env.field_vec(me, 6)?)?;
                true
            } else {
                false
            }
        };
        if !handled {
            let next = env.call(3, &[])?;
            return Ok(float(f32::from_bits(next[0])));
        }
        env.call(0, &[ent(env.global(0))])?;
        Ok(float(1.0))
    }),
};

/// `void() warpzone_init_find_target`: the zone's orientation
/// (`aiment`, its `killtarget`: an error if missing) and its other end
/// (`enemy`, its `target`, which gets it as its own other end).
pub(super) const WARPZONE_INIT_FIND_TARGET: Rule = Rule {
    function: "warpzone_init_find_target",
    cvar: "sv_rust_warpzones",
    code: 0xf41d5fb48b3e85b9,
    parms: &[],
    returns: 0,
    fields: &["killtarget", "aiment", "targetname", "target", "enemy"],
    globals: &["self"],
    calls: &["find", "error"],
    strings: &["", "Warp zone with nonexisting killtarget"],
    run: RuleRun::Acts(|env, _| {
        let me = env.global(0);
        let empty = env.vm.string(env.string(0)[0] as i32).to_vec();
        let targetname = [env.field_ofs(2), 0, 0];
        if env.vm.string(env.field(me, 0)? as i32) != empty.as_slice() {
            let found = env.call(0, &[ent(0), targetname, [env.field(me, 0)?, 0, 0]])?[0];
            env.set_field(me, 1, found)?;
            if env.field(me, 1)? == 0 {
                env.call(1, &[env.string(1)])?;
                return void(env);
            }
        }
        if env.vm.string(env.field(me, 3)? as i32) != empty.as_slice() {
            let e = env.call(0, &[ent(0), targetname, [env.field(me, 3)?, 0, 0]])?[0];
            if Vm::truth(e) {
                env.set_field(me, 4, e)?;
                env.set_field(env.field(me, 4)?, 4, me)?;
            }
        }
        void(env)
    }),
};

/// `void() warpzone_position_init_find_target`: a
/// `trigger_warpzone_position` gives its zone (`target`) its
/// orientation (`aiment`); an error without target, with a missing one,
/// or one already oriented.
pub(super) const WARPZONE_POSITION_INIT_FIND_TARGET: Rule = Rule {
    function: "warpzone_position_init_find_target",
    cvar: "sv_rust_warpzones",
    code: 0x7cf9a744f296a7bd,
    parms: &[],
    returns: 0,
    fields: &["target", "enemy", "targetname", "aiment"],
    globals: &["self"],
    calls: &["find", "error"],
    strings: &["", "Warp zone position with no target", "Warp zone position with nonexisting target", "Warp zone position targeting already oriented warpzone"],
    run: RuleRun::Acts(|env, _| {
        let me = env.global(0);
        if env.vm.string(env.field(me, 0)? as i32) == env.vm.string(env.string(0)[0] as i32) {
            env.call(1, &[env.string(1)])?;
            return void(env);
        }
        let found = env.call(0, &[ent(0), [env.field_ofs(2), 0, 0], [env.field(me, 0)?, 0, 0]])?[0];
        env.set_field(me, 1, found)?;
        if env.field(me, 1)? == 0 {
            env.call(1, &[env.string(2)])?;
            return void(env);
        }
        if Vm::truth(env.field(env.field(me, 1)?, 3)?) {
            env.call(1, &[env.string(3)])?;
            return void(env);
        }
        env.set_field(env.field(me, 1)?, 3, me)?;
        void(env)
    }),
};

/// `void() warpzone_init_update_transform`: the zone's plane
/// (`warpzone_origin`, `warpzone_angles`) from its brush's triangles
/// (but `texture/common/trigger`): their area-weighted normal and
/// centre; at its orientation (`aiment`) projected onto that plane and
/// turned against it (printing when it was not), else at the centre
/// facing out (rolled by `movedir` if set). An error without its other
/// end pointing back, or with neither orientation nor surface.
///
/// Compatibility: `ang_x = -ang_x` is `0 - ang_x`, as compiled.
pub(super) const WARPZONE_INIT_UPDATE_TRANSFORM: Rule = Rule {
    function: "warpzone_init_update_transform",
    cvar: "sv_rust_warpzones",
    code: 0xf42680f43fb7ec8a,
    parms: &[],
    returns: 0,
    fields: &["enemy", "origin", "mins", "maxs", "aiment", "angles", "movedir", "warpzone_origin", "warpzone_angles"],
    globals: &["self", "v_forward", "v_up"],
    calls: &["error", "vm_getsurfacetexture", "vm_getsurfacenumtriangles", "vm_getsurfacetriangle", "vm_getsurfacepoint", "vlen", "vm_vtos", "print", "normalize", "makevectors", "vectoangles"],
    strings: &[
        "Invalid warp zone detected. Killed.",
        "texture/common/trigger",
        "trigger_warpzone near ",
        " is nonplanar. BEWARE.\n",
        "Position target of trigger_warpzone near ",
        " points into trigger_warpzone. BEWARE.\n",
        " has been turned to match plane orientation (",
        " -> ",
        "\n",
        " has been moved to match the plane (",
        ").\n",
        "cannot infer origin/angles for this warpzone, please use a killtarget or a trigger_warpzone_position",
    ],
    run: RuleRun::Acts(init_update_transform),
};

fn init_update_transform(env: &mut RuleEnv, _: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    const ENEMY: usize = 0;
    const ORIGIN: usize = 1;
    const MINS: usize = 2;
    const MAXS: usize = 3;
    const AIMENT: usize = 4;
    const ANGLES: usize = 5;
    const MOVEDIR: usize = 6;
    const WZ_ORIGIN: usize = 7;
    const WZ_ANGLES: usize = 8;
    const G_FORWARD: usize = 1;
    const G_UP: usize = 2;
    const F_ERROR: usize = 0;
    const F_TEXTURE: usize = 1;
    const F_NUMTRIANGLES: usize = 2;
    const F_TRIANGLE: usize = 3;
    const F_POINT: usize = 4;
    const F_VLEN: usize = 5;
    const F_VTOS: usize = 6;
    const F_PRINT: usize = 7;
    const F_NORMALIZE: usize = 8;
    const F_MAKEVECTORS: usize = 9;
    const F_VECTOANGLES: usize = 10;
    let scale = rexuiz_game::quakec::scale;
    let me = env.global(0);
    let enemy = env.field(me, ENEMY)?;
    if enemy == 0 || env.field(enemy, ENEMY)? != me {
        env.call(F_ERROR, &[env.string(0)])?;
        return void(env);
    }
    let mut org = env.field_vec(me, ORIGIN)?;
    if org == [0.0; 3] {
        org = scale(add(env.field_vec(me, MINS)?, env.field_vec(me, MAXS)?), 0.5);
    }
    let mut ang = [0.0f32; 3];
    let (mut norm, mut point, mut area) = ([0.0f32; 3], [0.0f32; 3], 0.0f32);
    let vlen = |env: &mut RuleEnv, v: [f32; 3]| -> anyhow::Result<f32> { Ok(f32::from_bits(env.call(F_VLEN, &[vec3(v)])?[0])) };
    let trigger = env.vm.string(env.string(1)[0] as i32).to_vec();
    let mut i_s = 0.0f32;
    loop {
        let tex = env.call(F_TEXTURE, &[ent(me), arg(i_s)])?[0];
        if !Vm::truth(tex) {
            break;
        }
        if env.vm.string(tex as i32) == trigger.as_slice() {
            i_s += 1.0;
            continue;
        }
        let n_t = f32::from_bits(env.call(F_NUMTRIANGLES, &[ent(me), arg(i_s)])?[0]);
        let mut i_t = 0.0f32;
        while i_t < n_t {
            let tri = vector(env.call(F_TRIANGLE, &[ent(me), arg(i_s), arg(i_t)])?);
            let a = vector(env.call(F_POINT, &[ent(me), arg(i_s), arg(tri[0])])?);
            let b = vector(env.call(F_POINT, &[ent(me), arg(i_s), arg(tri[1])])?);
            let c = vector(env.call(F_POINT, &[ent(me), arg(i_s), arg(tri[2])])?);
            let (p, q) = (sub(b, a), sub(c, a));
            let n = add(
                add(scale([1.0, 0.0, 0.0], q[1] * p[2] - q[2] * p[1]), scale([0.0, 1.0, 0.0], q[2] * p[0] - q[0] * p[2])),
                scale([0.0, 0.0, 1.0], q[0] * p[1] - q[1] * p[0]),
            );
            area += vlen(env, n)?;
            norm = add(norm, n);
            let l = vlen(env, n)?;
            point = add(point, scale(add(add(a, b), c), l));
            i_t += 1.0;
        }
        i_s += 1.0;
    }
    // `print(a, vtos(v), b)` and the like: the strings and vectors in
    // order, the vectors through `vtos` first, left to right.
    enum Part {
        S(usize),
        V([f32; 3]),
    }
    let print = |env: &mut RuleEnv, parts: &[Part]| -> anyhow::Result<()> {
        let mut args = Vec::with_capacity(parts.len());
        for part in parts {
            args.push(match *part {
                Part::S(k) => env.string(k),
                Part::V(v) => [env.call(F_VTOS, &[vec3(v)])?[0], 0, 0],
            });
        }
        env.call(F_PRINT, &args)?;
        Ok(())
    };
    let zero = f32::from_bits(env.vm.globals[0]);
    if area > 0.0 {
        norm = scale(norm, qdiv(1.0, area));
        point = scale(point, qdiv(1.0, 3.0 * area));
        if vlen(env, norm)? < 0.99 {
            let at = env.field_vec(env.field(me, AIMENT)?, ORIGIN)?;
            print(env, &[Part::S(2), Part::V(at), Part::S(3)])?;
            area = 0.0;
        }
        norm = vector(env.call(F_NORMALIZE, &[vec3(norm)])?);
    }
    let aiment = env.field(me, AIMENT)?;
    if Vm::truth(aiment) {
        org = env.field_vec(aiment, ORIGIN)?;
        ang = env.field_vec(aiment, ANGLES)?;
        if area > 0.0 {
            org = sub(org, scale(norm, dot(sub(org, point), norm)));
            env.call(F_MAKEVECTORS, &[vec3(ang)])?;
            if dot(norm, env.global_vec(G_FORWARD)) < 0.0 {
                let at = env.field_vec(env.field(me, AIMENT)?, ORIGIN)?;
                print(env, &[Part::S(4), Part::V(at), Part::S(5)])?;
                norm = scale(norm, -1.0);
            }
            ang = vector(env.call(F_VECTOANGLES, &[vec3(norm), vec3(env.global_vec(G_UP))])?);
            ang[0] = zero - ang[0];
            if dot(norm, env.global_vec(G_FORWARD)) < 0.99 {
                let a = env.field(me, AIMENT)?;
                let (at, was) = (env.field_vec(a, ORIGIN)?, env.field_vec(a, ANGLES)?);
                print(env, &[Part::S(2), Part::V(at), Part::S(6), Part::V(was), Part::S(7), Part::V(ang), Part::S(8)])?;
            }
            let at = env.field_vec(env.field(me, AIMENT)?, ORIGIN)?;
            if vlen(env, sub(org, at))? > 0.5 {
                print(env, &[Part::S(2), Part::V(at), Part::S(9), Part::V(at), Part::S(7), Part::V(org), Part::S(10)])?;
            }
        }
    } else if area > 0.0 {
        org = point;
        let movedir = env.field_vec(me, MOVEDIR)?;
        ang = if movedir != [0.0; 3] {
            vector(env.call(F_VECTOANGLES, &[vec3(norm), vec3(movedir)])?)
        } else {
            vector(env.call(F_VECTOANGLES, &[vec3(norm)])?)
        };
        ang[0] = zero - ang[0];
    } else {
        env.call(F_ERROR, &[env.string(11)])?;
    }
    env.set_field_vec(me, WZ_ORIGIN, org)?;
    env.set_field_vec(me, WZ_ANGLES, ang)?;
    void(env)
}

/// `void() warpzone_init_finalize_transform`: the zone set up
/// (`warpzone_setup`) from its plane to its other end's, touching
/// (`warpzone_touch`), with a teleporting waypoint 32 units before it and
/// below, linked to one past its other end (for the bots).
pub(super) const WARPZONE_INIT_FINALIZE_TRANSFORM: Rule = Rule {
    function: "warpzone_init_finalize_transform",
    cvar: "sv_rust_warpzones",
    code: 0x47f5527adc711977,
    parms: &[],
    returns: 0,
    fields: &["warpzone_origin", "warpzone_angles", "enemy", "touch", "wp00", "wp00mincost", "nearestwaypoint", "nearestwaypointtimeout"],
    globals: &["self", "v_forward", "v_up", "WAYPOINTFLAG_GENERATED", "WAYPOINTFLAG_TELEPORT", "WAYPOINTFLAG_NORELINK", "time"],
    calls: &["warpzone_setup", "warpzone_touch", "makevectors", "waypoint_spawn"],
    strings: &[],
    run: RuleRun::Acts(|env, _| {
        let scale = rexuiz_game::quakec::scale;
        let me = env.global(0);
        let (o, a) = (env.field_vec(me, 0)?, env.field_vec(me, 1)?);
        let enemy = env.field(me, 2)?;
        let (eo, ea) = (env.field_vec(enemy, 0)?, env.field_vec(env.field(me, 2)?, 1)?);
        env.call(0, &[ent(me), vec3(o), vec3(a), vec3(eo), vec3(ea)])?;
        env.set_field(me, 3, env.function(1))?;
        env.call(2, &[vec3(env.field_vec(me, 1)?)])?;
        let v = sub(sub(env.field_vec(me, 0)?, scale(env.global_vec(1), 32.0)), scale(env.global_vec(2), 32.0));
        let flags = rexuiz_game::quakec::bitor(rexuiz_game::quakec::bitor(env.global_float(3), env.global_float(4) as i32), env.global_float(5) as i32);
        let w = env.call(3, &[vec3(v), vec3(v), arg(flags)])?[0];
        env.call(2, &[vec3(env.field_vec(env.field(me, 2)?, 1)?)])?;
        let v = sub(add(env.field_vec(env.field(me, 2)?, 0)?, scale(env.global_vec(1), 32.0)), scale(env.global_vec(2), 32.0));
        let dw = env.call(3, &[vec3(v), vec3(v), arg(env.global_float(3))])?[0];
        env.set_field(w, 4, dw)?;
        env.set_field_float(w, 5, 0.0)?;
        env.set_field(me, 6, w)?;
        env.set_field_float(me, 7, env.global_float(6) + 1000000000.0)?;
        void(env)
    }),
};

/// `void() warpzone_init_delayed`: once the map is loaded, each zone's
/// targets found, then the positions', then each zone's plane, then each
/// set up (`self` each in turn, restored).
pub(super) const WARPZONE_INIT_DELAYED: Rule = Rule {
    function: "warpzone_init_delayed",
    cvar: "sv_rust_warpzones",
    code: 0x81105df8a3a99e19,
    parms: &[],
    returns: 0,
    fields: &["warpzone_next"],
    globals: &["self", "warpzone_first", "warpzone_position_first"],
    calls: &["warpzone_init_find_target", "warpzone_position_init_find_target", "warpzone_init_update_transform", "warpzone_init_finalize_transform"],
    strings: &[],
    run: RuleRun::Acts(|env, _| {
        let saved = env.global(0);
        for (first, call) in [(1, 0), (2, 1), (1, 2), (1, 3)] {
            env.set_global(0, env.global(first));
            while Vm::truth(env.global(0)) {
                env.call(call, &[])?;
                let next = env.field(env.global(0), 0)?;
                env.set_global(0, next);
            }
        }
        env.set_global(0, saved);
        void(env)
    }),
};

/// `void(entity e, entity forent, float toss_frametime, float
/// toss_count, entity zone, warpzone_trace_callback_t cb)
/// warpzone_trace_toss_trough_zone_real`: `e`'s fall traced
/// (`trace_toss`) through the zones (only `zone` if set), each piece
/// given to `cb`; its time (`warpzone_trace_toss_time`) and its final
/// velocity (`warpzone_trace_toss_velocity`) kept, with the transform.
/// `e`'s origin, velocity and `v_*` restored. Starting in a zone other
/// than `zone`: a trace of length 0.
pub(super) const WARPZONE_TRACE_TOSS_TROUGH_ZONE_REAL: Rule = Rule {
    function: "warpzone_trace_toss_trough_zone_real",
    cvar: "sv_rust_warpzones",
    code: 0xaee4d84b58514233,
    parms: &[1, 1, 1, 1, 1, 1],
    returns: 0,
    fields: &["origin", "velocity", "mins", "maxs", "gravity", "classname"],
    globals: &["v_forward", "v_right", "v_up", "warpzone_trace_warpcount", "warpzone_trace_toss_time", "trace_endpos", "warpzone_trace_toss_velocity", "sv_gravity", "trace_fraction", "trace_ent"],
    calls: &["warpzone_trace_init_transform", "warpzone_find", "warpzone_trace_add_transform", "warpzone_transform_origin", "setorigin", "warpzone_transform_velocity", "warpzone_make_all_solid", "trace_toss", "vlen", "warpzone_make_all_other"],
    strings: &[],
    run: RuleRun::Acts(toss_trough_zone),
};

fn toss_trough_zone(env: &mut RuleEnv, args: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    const ORIGIN: usize = 0;
    const VELOCITY: usize = 1;
    const MINS: usize = 2;
    const MAXS: usize = 3;
    const GRAVITY: usize = 4;
    const CLASSNAME: usize = 5;
    const G_FORWARD: usize = 0;
    const G_RIGHT: usize = 1;
    const G_UP: usize = 2;
    const G_WARPCOUNT: usize = 3;
    const G_TOSS_TIME: usize = 4;
    const G_ENDPOS: usize = 5;
    const G_TOSS_VELOCITY: usize = 6;
    const G_GRAVITY: usize = 7;
    const G_FRACTION: usize = 8;
    const G_ENT: usize = 9;
    const F_INIT: usize = 0;
    const F_FIND: usize = 1;
    const F_ADD: usize = 2;
    const F_ORIGIN: usize = 3;
    const F_SETORIGIN: usize = 4;
    const F_VELOCITY: usize = 5;
    const F_SOLID: usize = 6;
    const F_TOSS: usize = 7;
    const F_VLEN: usize = 8;
    const F_OTHER: usize = 9;
    let (e, zone, cb) = (args[0][0], args[4][0], args[5][0]);
    let (vf, vr, vu) = (env.global_vec(G_FORWARD), env.global_vec(G_RIGHT), env.global_vec(G_UP));
    let o0 = env.field_vec(e, ORIGIN)?;
    let v0 = env.field_vec(e, VELOCITY)?;
    env.set_global_float(G_WARPCOUNT, 0.0);
    env.call(F_INIT, &[])?;
    let lo = add(env.field_vec(e, ORIGIN)?, env.field_vec(e, MINS)?);
    let hi = add(env.field_vec(e, ORIGIN)?, env.field_vec(e, MAXS)?);
    let mut wz = env.call(F_FIND, &[vec3(lo), vec3(hi)])?[0];
    let mut failed = false;
    if Vm::truth(wz) {
        if Vm::truth(zone) && wz != zone {
            // In another zone: a trace of length 0.
            env.set_global_float(G_TOSS_TIME, 0.0);
            env.set_global_vec(G_ENDPOS, o0);
            failed = true;
        } else {
            env.call(F_ADD, &[ent(wz)])?;
            let o = env.call(F_ORIGIN, &[ent(wz), vec3(env.field_vec(e, ORIGIN)?)])?;
            env.call(F_SETORIGIN, &[ent(e), o])?;
            let v = env.call(F_VELOCITY, &[ent(wz), vec3(env.field_vec(e, VELOCITY)?)])?;
            env.set_field_vec(e, VELOCITY, vector(v))?;
        }
    }
    if !failed {
        env.call(F_SOLID, &[])?;
        let g = env.global_float(G_GRAVITY) * env.field_float(e, GRAVITY)?;
        env.set_global_float(G_TOSS_TIME, 0.0);
        loop {
            env.call(F_TOSS, &[args[0], args[1], args[2], args[3]])?;
            if Vm::truth(cb) {
                let end = vec3(env.global_vec(G_ENDPOS));
                env.call_function(cb as usize, &[vec3(env.field_vec(e, ORIGIN)?), end, end])?;
            }
            env.set_field_vec(e, ORIGIN, env.global_vec(G_ENDPOS))?;
            let mut v = env.field_vec(e, VELOCITY)?;
            v[2] -= env.global_float(G_TOSS_TIME) * g;
            env.set_field_vec(e, VELOCITY, v)?;
            let gone = f32::from_bits(env.call(F_VLEN, &[vec3(sub(env.field_vec(e, ORIGIN)?, o0))])?[0]);
            let speed = f32::from_bits(env.call(F_VLEN, &[vec3(env.field_vec(e, VELOCITY)?)])?[0]);
            env.set_global_float(G_TOSS_TIME, env.global_float(G_TOSS_TIME) + qdiv(gone, speed));
            if env.global_float(G_FRACTION) >= 1.0 {
                break;
            }
            let hit = env.global(G_ENT);
            if !env.field_is(hit, CLASSNAME, b"trigger_warpzone")? || hit == wz {
                break;
            }
            wz = hit;
            if Vm::truth(zone) && wz != zone {
                break;
            }
            env.call(F_ADD, &[ent(wz)])?;
            let o = env.call(F_ORIGIN, &[ent(wz), vec3(env.field_vec(e, ORIGIN)?)])?;
            env.set_field_vec(e, ORIGIN, vector(o))?;
            let v = env.call(F_VELOCITY, &[ent(wz), vec3(env.field_vec(e, VELOCITY)?)])?;
            env.set_field_vec(e, VELOCITY, vector(v))?;
            env.set_global_float(G_WARPCOUNT, env.global_float(G_WARPCOUNT) + 1.0);
        }
        env.call(F_OTHER, &[])?;
    }
    env.set_global_vec(G_TOSS_VELOCITY, env.field_vec(e, VELOCITY)?);
    env.set_global_vec(G_FORWARD, vf);
    env.set_global_vec(G_RIGHT, vr);
    env.set_global_vec(G_UP, vu);
    env.set_field_vec(e, VELOCITY, v0)?;
    env.set_field_vec(e, ORIGIN, o0)?;
    void(env)
}

/// `void(entity e, entity forent, float toss_frametime, float
/// toss_count) warpzone_trace_toss_real`: through any zone, no callback.
pub(super) const WARPZONE_TRACE_TOSS_REAL: Rule = Rule {
    function: "warpzone_trace_toss_real",
    cvar: "sv_rust_warpzones",
    code: 0x57d75031f30eb6f4,
    parms: &[1, 1, 1, 1],
    returns: 0,
    fields: &[],
    globals: &[],
    calls: &["warpzone_trace_toss_trough_zone_real"],
    strings: &[],
    run: RuleRun::Acts(|env, args| {
        env.call(0, &[args[0], args[1], args[2], args[3], ent(0), vec3([0.0; 3])])?;
        void(env)
    }),
};

/// Without zones: `e`'s fall traced (`trace_toss`), given to `cb` if
/// any, its final velocity (`warpzone_trace_toss_velocity`) its own less
/// gravity over the time to its end at its speed.
///
/// Compatibility: that time is `self`'s, not `e`'s, as in QuakeC.
fn toss_stub(env: &mut RuleEnv, args: &[[u32; 3]], cb: u32) -> anyhow::Result<Option<[u32; 3]>> {
    let e = args[0][0];
    env.call(0, &[args[0], args[1], args[2], args[3]])?;
    if Vm::truth(cb) {
        let end = vec3(env.global_vec(1));
        env.call_function(cb as usize, &[vec3(env.field_vec(e, 0)?), end, end])?;
    }
    env.set_global_vec(2, env.field_vec(e, 1)?);
    let me = env.global(4);
    let gone = f32::from_bits(env.call(1, &[vec3(sub(env.global_vec(1), env.field_vec(me, 0)?))])?[0]);
    let speed = f32::from_bits(env.call(1, &[vec3(env.field_vec(me, 1)?)])?[0]);
    let mut v = env.global_vec(2);
    v[2] -= env.global_float(3) * qdiv(gone, speed);
    env.set_global_vec(2, v);
    void(env)
}

/// `void(entity e, entity forent, float toss_frametime, float
/// toss_count) warpzone_trace_toss_stub`: see [`toss_stub`], no callback.
pub(super) const WARPZONE_TRACE_TOSS_STUB: Rule = Rule {
    function: "warpzone_trace_toss_stub",
    cvar: "sv_rust_warpzones",
    code: 0x7088b9848cabb201,
    parms: &[1, 1, 1, 1],
    returns: 0,
    fields: &["origin", "velocity"],
    globals: &["trace_endpos", "trace_endpos", "warpzone_trace_toss_velocity", "sv_gravity", "self"],
    calls: &["trace_toss", "vlen"],
    strings: &[],
    run: RuleRun::Acts(|env, args| toss_stub(env, args, 0)),
};

/// `void(entity targ, entity attacker, float deathtype)
/// warpzone_damage_mods_set`: a zone's shadow (`wzshadow`) gets no damage
/// modifier (all four set to 1), so the real one's are not applied
/// twice; anything else, the next handler's.
pub(super) const WARPZONE_DAMAGE_MODS_SET: Rule = Rule {
    function: "warpzone_damage_mods_set",
    cvar: "sv_rust_warpzones",
    code: 0xf34bbfeedd9ee6b,
    parms: &[1, 1, 1],
    returns: 0,
    fields: &["classname"],
    globals: &["plugin_chain_damage_mod_force_mirror", "plugin_chain_damage_mod_mirror", "plugin_chain_damage_mod_force", "plugin_chain_damage_mod"],
    calls: &["warpzone_damage_mods_set_next"],
    strings: &[],
    run: RuleRun::Acts(|env, args| {
        if env.field_is(args[0][0], 0, b"wzshadow")? {
            for k in 0..4 {
                env.set_global_float(k, 1.0);
            }
            return void(env);
        }
        env.call(0, &[args[0], args[1], args[2]])?;
        void(env)
    }),
};

/// `void() warpzone_refsys_gc`: a reference system thinks each second,
/// removed once its owner has another.
pub(super) const WARPZONE_REFSYS_GC: Rule = Rule {
    function: "warpzone_refsys_gc",
    cvar: "sv_rust_warpzones",
    code: 0x6cd45dc012c4b5bc,
    parms: &[],
    returns: 0,
    fields: &["nextthink", "owner", "WarpZone_refsys"],
    globals: &["self", "time"],
    calls: &["remove"],
    strings: &[],
    run: RuleRun::Acts(|env, _| {
        let me = env.global(0);
        env.set_field_float(me, 0, env.global_float(1) + 1.0)?;
        if env.field(env.field(me, 1)?, 2)? != env.global(0) {
            env.call(0, &[ent(env.global(0))])?;
        }
        void(env)
    }),
};

/// A new reference system for `me` (`WarpZone_refsys`, a
/// `warpzone_refsys` it owns, collected by [`WARPZONE_REFSYS_GC`] a
/// second later). Keys: the rule's fields `WarpZone_refsys`,
/// `classname`, `owner`, `think`, `nextthink`; global `time`; calls
/// `spawn`, `warpzone_refsys_gc`; string `warpzone_refsys`.
fn new_refsys(env: &mut RuleEnv, me: u32) -> anyhow::Result<()> {
    let s = env.call(0, &[])?[0];
    env.set_field(me, 0, s)?;
    env.set_field(env.field(me, 0)?, 1, env.string(0)[0])?;
    env.set_field(env.field(me, 0)?, 2, me)?;
    env.set_field(env.field(me, 0)?, 3, env.function(1))?;
    let at = env.global_float(0) + 1.0;
    env.set_field_float(env.field(me, 0)?, 4, at)?;
    Ok(())
}

/// `void(entity me, entity wz) warpzone_refsys_add`: `me`'s reference
/// system (new if it has none of its own, cleared) through zone `wz`
/// too, if set.
pub(super) const WARPZONE_REFSYS_ADD: Rule = Rule {
    function: "warpzone_refsys_add",
    cvar: "sv_rust_warpzones",
    code: 0xbb020958b50d0cd8,
    parms: &[1, 1],
    returns: 0,
    fields: &["WarpZone_refsys", "classname", "owner", "think", "nextthink"],
    globals: &["time"],
    calls: &["spawn", "warpzone_refsys_gc", "warpzone_accumulator_clear", "warpzone_accumulator_add"],
    strings: &["warpzone_refsys"],
    run: RuleRun::Acts(|env, args| {
        let (me, wz) = (args[0][0], args[1][0]);
        if env.field(env.field(me, 0)?, 2)? != me {
            new_refsys(env, me)?;
            env.call(2, &[ent(env.field(me, 0)?)])?;
        }
        if Vm::truth(wz) {
            env.call(3, &[ent(env.field(me, 0)?), ent(wz)])?;
        }
        void(env)
    }),
};

/// A vector from `from`'s reference system to `to`'s: undone through
/// the first (call key 0), done through the second (call key 1).
fn refsys_transform(env: &mut RuleEnv, args: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    let mut v = args[2];
    let from = env.field(args[0][0], 0)?;
    if Vm::truth(from) {
        v = env.call(0, &[ent(env.field(args[0][0], 0)?), v])?;
    }
    if Vm::truth(env.field(args[1][0], 0)?) {
        v = env.call(1, &[ent(env.field(args[1][0], 0)?), v])?;
    }
    Ok(Some(v))
}

/// `vector(entity from, entity to, vector org)
/// warpzone_refsys_transform_origin_real`: a point seen by `from` as
/// `to` sees it, through their reference systems.
pub(super) const WARPZONE_REFSYS_TRANSFORM_ORIGIN_REAL: Rule = Rule {
    function: "warpzone_refsys_transform_origin_real",
    cvar: "sv_rust_warpzones",
    code: 0x4b1932a24d949d09,
    parms: &[1, 1, 3],
    returns: 3,
    fields: &["WarpZone_refsys"],
    globals: &[],
    calls: &["warpzone_untransform_origin", "warpzone_transform_origin"],
    strings: &[],
    run: RuleRun::Acts(refsys_transform),
};

/// `vector(entity from, entity to, vector vel)
/// warpzone_refsys_transform_velocity_real`: so, a velocity.
pub(super) const WARPZONE_REFSYS_TRANSFORM_VELOCITY_REAL: Rule = Rule {
    function: "warpzone_refsys_transform_velocity_real",
    cvar: "sv_rust_warpzones",
    code: 0xa518a7f06ad0f8b1,
    parms: &[1, 1, 3],
    returns: 3,
    fields: &["WarpZone_refsys"],
    globals: &[],
    calls: &["warpzone_untransform_velocity", "warpzone_transform_velocity"],
    strings: &[],
    run: RuleRun::Acts(refsys_transform),
};

/// `vector(entity from, entity to, vector ang)
/// warpzone_refsys_transform_angles_real`: so, angles.
pub(super) const WARPZONE_REFSYS_TRANSFORM_ANGLES_REAL: Rule = Rule {
    function: "warpzone_refsys_transform_angles_real",
    cvar: "sv_rust_warpzones",
    code: 0x135a71e9b268a8c5,
    parms: &[1, 1, 3],
    returns: 3,
    fields: &["WarpZone_refsys"],
    globals: &[],
    calls: &["warpzone_untransform_angles", "warpzone_transform_angles"],
    strings: &[],
    run: RuleRun::Acts(refsys_transform),
};

/// `e` given a copy of `e_orig`'s reference system (its transform and
/// shift), or none. Keys as [`new_refsys`], then fields `warpzone_shift`
/// and `warpzone_transform`.
fn refsys_copy(env: &mut RuleEnv, e: u32, orig: u32) -> anyhow::Result<()> {
    if Vm::truth(env.field(orig, 0)?) {
        new_refsys(env, e)?;
        for k in [5, 6] {
            let v = env.field_vec(env.field(orig, 0)?, k)?;
            env.set_field_vec(env.field(e, 0)?, k, v)?;
        }
    } else {
        env.set_field(e, 0, 0)?;
    }
    Ok(())
}

/// `void(entity e, entity e_orig) warpzone_refsys_copy_real`: see
/// [`refsys_copy`].
pub(super) const WARPZONE_REFSYS_COPY_REAL: Rule = Rule {
    function: "warpzone_refsys_copy_real",
    cvar: "sv_rust_warpzones",
    code: 0x637cec5b6ca58dfa,
    parms: &[1, 1],
    returns: 0,
    fields: &["WarpZone_refsys", "classname", "owner", "think", "nextthink", "warpzone_shift", "warpzone_transform"],
    globals: &["time"],
    calls: &["spawn", "warpzone_refsys_gc"],
    strings: &["warpzone_refsys"],
    run: RuleRun::Acts(|env, args| {
        refsys_copy(env, args[0][0], args[1][0])?;
        void(env)
    }),
};

/// `entity(entity me) warpzone_refsys_spawn_same_refsys_real`: a new
/// entity in `me`'s reference system.
pub(super) const WARPZONE_REFSYS_SPAWN_SAME_REFSYS_REAL: Rule = Rule {
    function: "warpzone_refsys_spawn_same_refsys_real",
    cvar: "sv_rust_warpzones",
    code: 0x3c0e52326adcfae7,
    parms: &[1],
    returns: 1,
    fields: &["WarpZone_refsys", "classname", "owner", "think", "nextthink", "warpzone_shift", "warpzone_transform"],
    globals: &["time"],
    calls: &["spawn", "warpzone_refsys_gc"],
    strings: &["warpzone_refsys"],
    run: RuleRun::Acts(|env, args| {
        let e = env.call(0, &[])?[0];
        refsys_copy(env, e, args[0][0])?;
        Ok(Some(ent(e)))
    }),
};

/// `vector(entity from, entity to, vector v)
/// warpzone_refsys_transform_{origin,velocity,angles}_stub`, all one
/// code: without zones, `v`.
const fn refsys_transform_stub(function: &'static str) -> Rule {
    Rule {
        function,
        cvar: "sv_rust_warpzones",
        code: 0x43cd1fe2aaa1fc70,
        parms: &[1, 1, 3],
        returns: 3,
        fields: &[],
        globals: &[],
        calls: &[],
        strings: &[],
        run: RuleRun::Acts(|_, args| Ok(Some(args[2]))),
    }
}

/// `warpzone_refsys_transform_angles_stub`: see [`refsys_transform_stub`].
pub(super) const WARPZONE_REFSYS_TRANSFORM_ANGLES_STUB: Rule = refsys_transform_stub("warpzone_refsys_transform_angles_stub");

/// `entity(entity e) warpzone_refsys_spawn_same_refsys_stub`: without
/// zones, a new entity.
pub(super) const WARPZONE_REFSYS_SPAWN_SAME_REFSYS_STUB: Rule = Rule {
    function: "warpzone_refsys_spawn_same_refsys_stub",
    cvar: "sv_rust_warpzones",
    code: 0x5224991100833215,
    parms: &[1],
    returns: 1,
    fields: &[],
    globals: &[],
    calls: &["spawn"],
    strings: &[],
    run: RuleRun::Acts(|env, _| Ok(Some(ent(env.call(0, &[])?[0])))),
};

/// The function globals the hooks set, in order.
const REFSYS_FUNCTION_GLOBALS: &[&str] = &[
    "warpzone_refsys_transform_angles",
    "warpzone_refsys_spawn_same_refsys",
    "warpzone_refsys_transform_origin",
    "warpzone_refsys_transform_velocity",
    "warpzone_refsys_copy",
    "warpzone_trace_toss",
    "warpzone_trace_toss_trough_zone",
    "warpzone_damage_mods_set_next",
    "plugin_chain_damage_mods_set",
    "warpzone_projectile_touch_handle_next",
    "plugin_chain_projectile_touch_handle",
    "warpzone_sound_transition",
];

/// `void() warpzone_enable_hook`: the reference systems and toss traces
/// through the zones (`_real`), and the zones' damage modifiers and
/// projectile touches first in their chains.
pub(super) const WARPZONE_ENABLE_HOOK: Rule = Rule {
    function: "warpzone_enable_hook",
    cvar: "sv_rust_warpzones",
    code: 0x38380ecc1fb4f8ea,
    parms: &[],
    returns: 0,
    fields: &[],
    globals: REFSYS_FUNCTION_GLOBALS,
    calls: &[
        "warpzone_refsys_transform_angles_real",
        "warpzone_refsys_spawn_same_refsys_real",
        "warpzone_refsys_transform_origin_real",
        "warpzone_refsys_transform_velocity_real",
        "warpzone_refsys_copy_real",
        "warpzone_trace_toss_real",
        "warpzone_trace_toss_trough_zone_real",
        "warpzone_damage_mods_set",
        "warpzone_projectile_touch_handle",
    ],
    strings: &[],
    run: RuleRun::Acts(|env, _| {
        for k in 0..7 {
            let f = env.function(k);
            env.set_global(k, f);
        }
        // Each handler's next is the chain's head, then the head is it.
        for (next, head, f) in [(7, 8, 7), (9, 10, 8)] {
            env.set_global(next, env.global(head));
            let f = env.function(f);
            env.set_global(head, f);
        }
        void(env)
    }),
};

/// `void() warpzone_init_hook`: no zone yet: the reference systems and
/// toss traces without zones (`_stub`); no transition sound.
pub(super) const WARPZONE_INIT_HOOK: Rule = Rule {
    function: "warpzone_init_hook",
    cvar: "sv_rust_warpzones",
    code: 0xd60a204390e92eb8,
    parms: &[],
    returns: 0,
    fields: &[],
    globals: REFSYS_FUNCTION_GLOBALS,
    calls: &[
        "warpzone_refsys_transform_angles_stub",
        "warpzone_refsys_spawn_same_refsys_stub",
        "warpzone_refsys_transform_origin_stub",
        "warpzone_refsys_transform_velocity_stub",
        "warpzone_refsys_copy_stub",
        "warpzone_trace_toss_stub",
        "warpzone_trace_toss_trough_zone_stub",
    ],
    strings: &[],
    run: RuleRun::Acts(|env, _| {
        for k in 0..7 {
            let f = env.function(k);
            env.set_global(k, f);
        }
        env.set_global_float(11, 0.0);
        void(env)
    }),
};

/// `void() warpzone_shutdown_hook`: nothing.
pub(super) const WARPZONE_SHUTDOWN_HOOK: Rule = Rule {
    function: "warpzone_shutdown_hook",
    cvar: "sv_rust_warpzones",
    code: 0x9e78edd730ae4354,
    parms: &[],
    returns: 0,
    fields: &[],
    globals: &[],
    calls: &[],
    strings: &[],
    run: RuleRun::Acts(|env, _| void(env)),
};

/// `void() warpzone_dlc_load`: a zone whose brush has a
/// `texture/common/warpzone` or `textures/common/camera` surface needs
/// the warp zone DLC (`dlc_require(DLC_WARPZONE)`).
pub(super) const WARPZONE_DLC_LOAD: Rule = Rule {
    function: "warpzone_dlc_load",
    cvar: "sv_rust_warpzones",
    code: 0x4b070855f0382325,
    parms: &[],
    returns: 0,
    fields: &[],
    globals: &["self"],
    calls: &["vm_getsurfacetexture", "dlc_require"],
    // `DLC_WARPZONE` is a macro: the string `warpzone`.
    strings: &["texture/common/warpzone", "textures/common/camera", "warpzone"],
    run: RuleRun::Acts(|env, _| {
        let me = env.global(0);
        let mut i = 0.0f32;
        loop {
            let tex = env.call(0, &[ent(me), arg(i)])?[0];
            if !Vm::truth(tex) {
                break;
            }
            let name = env.vm.string(tex as i32);
            if name == env.vm.string(env.string(0)[0] as i32) || name == env.vm.string(env.string(1)[0] as i32) {
                env.call(1, &[env.string(2)])?;
                break;
            }
            i += 1.0;
        }
        void(env)
    }),
};

/// `void() warpzone_spawn` (`trigger_warpzone`): a zone: its scale
/// (`modelscale`, else 1), its brush model set and scaled, a trigger sent
/// to clients ([`WARPZONE_SEND`], drawn through walls) with no model;
/// first in the zones (`warpzone_first`, `warpzone_next`); the first one
/// enables the zones (`warpzone_enable`) and sets them up once the map is
/// loaded (`warpzone_init_delayed`). In the chain, its DLC required.
pub(super) const WARPZONE_SPAWN: Rule = Rule {
    function: "warpzone_spawn",
    cvar: "sv_rust_warpzones",
    code: 0x39943fa9864aaa28,
    parms: &[],
    returns: 0,
    fields: &["scale", "modelscale", "model", "origin", "mins", "maxs", "movetype", "solid", "SendEntity", "SendFlags", "effects", "warpzone_next"],
    globals: &["self", "warpzone_first"],
    calls: &["precache_model", "setmodel", "setorigin", "setsize", "warpzone_send", "warpzone_enable", "warpzone_init_delayed", "entity_initialize", "warpzone_chain_add", "warpzone_dlc_load"],
    strings: &[""],
    run: RuleRun::Acts(|env, _| {
        const SCALE: usize = 0;
        const MODEL: usize = 2;
        const ORIGIN: usize = 3;
        const MINS: usize = 4;
        const MAXS: usize = 5;
        const EF_NODEPTHTEST: i32 = 8192;
        /// `VM_MOVETYPE_NONE`.
        const MOVETYPE_NONE: f32 = 0.0;
        let me = env.global(0);
        if !truth(env.field(me, SCALE)?) {
            env.set_field(me, SCALE, env.field(me, 1)?)?;
        }
        if !truth(env.field(me, SCALE)?) {
            env.set_field_float(me, SCALE, 1.0)?;
        }
        let m = env.field(me, MODEL)?;
        let empty = env.vm.string(env.string(0)[0] as i32).to_vec();
        let place = |env: &mut RuleEnv, model: Option<u32>| -> anyhow::Result<()> {
            if let Some(model) = model {
                env.call(0, &[[model, 0, 0]])?;
                env.call(1, &[ent(me), [model, 0, 0]])?;
            }
            env.call(2, &[ent(me), vec3(env.field_vec(me, ORIGIN)?)])?;
            let (mut lo, mut hi) = (env.field_vec(me, MINS)?, env.field_vec(me, MAXS)?);
            if truth(env.field(me, SCALE)?) {
                lo = rexuiz_game::quakec::scale(lo, env.field_float(me, SCALE)?);
                hi = rexuiz_game::quakec::scale(env.field_vec(me, MAXS)?, env.field_float(me, SCALE)?);
            }
            env.call(3, &[ent(me), vec3(lo), vec3(hi)])?;
            Ok(())
        };
        let model = env.field(me, MODEL)?;
        let set = env.vm.string(model as i32) != empty.as_slice();
        place(env, set.then(|| model))?;
        env.set_field_float(me, 6, MOVETYPE_NONE)?;
        env.set_field_float(me, 7, SOLID_TRIGGER)?;
        env.set_field(me, MODEL, env.string(0)[0])?;
        let set = env.vm.string(m as i32) != empty.as_slice();
        place(env, set.then_some(m))?;
        env.set_field(me, 8, env.function(4))?;
        env.set_field_float(me, 9, 16777215.0)?;
        let effects = rexuiz_game::quakec::bitor(env.field_float(me, 10)?, EF_NODEPTHTEST);
        env.set_field_float(me, 10, effects)?;
        env.set_field(me, 11, env.global(1))?;
        if !Vm::truth(env.global(1)) {
            env.call(5, &[])?;
            let delayed = env.function(6);
            // `INITPRIO_FINDTARGET`, a value of an enum: 4.
            env.call(7, &[ent(env.global(0)), [delayed, 0, 0], arg(4.0)])?;
        }
        env.set_global(1, env.global(0));
        env.call(8, &[ent(env.global(0))])?;
        env.call(9, &[])?;
        void(env)
    }),
};

/// `void() warpzone_position_spawn` (`trigger_warpzone_position`): first
/// in the positions (`warpzone_position_first`, `warpzone_next`).
pub(super) const WARPZONE_POSITION_SPAWN: Rule = Rule {
    function: "warpzone_position_spawn",
    cvar: "sv_rust_warpzones",
    code: 0x6841b1cba31118ab,
    parms: &[],
    returns: 0,
    fields: &["warpzone_next"],
    globals: &["self", "warpzone_position_first"],
    calls: &[],
    strings: &[],
    run: RuleRun::Acts(|env, _| {
        let me = env.global(0);
        env.set_field(me, 0, env.global(1))?;
        env.set_global(1, me);
        void(env)
    }),
};
