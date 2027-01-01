//! Angle transforms, `client-server/anglestransform.qc` (shared with the
//! client's QuakeC): rotations given as Euler angles (pitch, yaw, roll),
//! applied to vectors, combined, inverted and brought back in range. The
//! warp zones are built on them. Behind `sv_rust_angles_transforms`.
//!
//! Compatibility: QuakeC's `-x` on a float compiles to `0 - x`, read from
//! the program's null slot (global 0): the rules read it there too, so
//! `-0` and `0` come out as in QuakeC.

use super::{arg, vec3};
use crate::vm::{Rule, RuleEnv, RuleRun};
use rexuiz_game::quakec::{add, scale, sub};

fn vector(v: [u32; 3]) -> [f32; 3] {
    v.map(f32::from_bits)
}

/// The null slot's value as a float: what QuakeC's unary minus subtracts
/// from.
fn zero(env: &RuleEnv) -> f32 {
    f32::from_bits(env.vm.globals[0])
}

/// `vector(vector transform, vector v) anglestransform_apply`: `v` turned
/// by `transform`: along its forward, left (`-v_y` to its right) and up
/// vectors (`makevectors`), summed in that order. Call keys: 0
/// `makevectors`; globals 0..3 `v_forward`, `v_right`, `v_up`.
fn apply(env: &mut RuleEnv, transform: [f32; 3], v: [f32; 3]) -> anyhow::Result<[f32; 3]> {
    env.call(0, &[vec3(transform)])?;
    let z = zero(env);
    let (f, r, u) = (env.global_vec(0), env.global_vec(1), env.global_vec(2));
    Ok(add(add(scale(f, v[0]), scale(r, z - v[1])), scale(u, v[2])))
}

/// The view vector globals [`apply`] reads.
const VIEW_VECTORS: &[&str] = &["v_forward", "v_right", "v_up"];

/// `anglestransform_apply`: see [`apply`].
pub(super) const ANGLESTRANSFORM_APPLY: Rule = Rule {
    function: "anglestransform_apply",
    cvar: "sv_rust_angles_transforms",
    code: 0x37fc492d2391893b,
    parms: &[3, 3],
    returns: 3,
    fields: &[],
    globals: VIEW_VECTORS,
    calls: &["makevectors"],
    strings: &[],
    run: RuleRun::Acts(|env, args| Ok(Some(vec3(apply(env, vector(args[0]), vector(args[1]))?)))),
};

/// The angles whose forward and up vectors are `forward` and `up`
/// (`vectoangles2`, call key 1), their pitch negated (`0 - x`).
fn angles_of(env: &mut RuleEnv, forward: [f32; 3], up: [f32; 3]) -> anyhow::Result<[f32; 3]> {
    let mut a = vector(env.call(1, &[vec3(forward), vec3(up)])?);
    a[0] = zero(env) - a[0];
    Ok(a)
}

/// `vector(vector t1, vector t2) anglestransform_multiply`: `t2` then
/// `t1`: `t2`'s forward and up vectors turned by `t1` (through
/// `anglestransform_apply`, call key 2), as angles.
pub(super) const ANGLESTRANSFORM_MULTIPLY: Rule = Rule {
    function: "anglestransform_multiply",
    cvar: "sv_rust_angles_transforms",
    code: 0x3917b90f11bc498c,
    parms: &[3, 3],
    returns: 3,
    fields: &[],
    globals: VIEW_VECTORS,
    calls: &["makevectors", "vectoangles2", "anglestransform_apply"],
    strings: &[],
    run: RuleRun::Acts(|env, args| {
        env.call(0, &[args[1]])?;
        let (forward, up) = (env.global_vec(0), env.global_vec(2));
        let forward = vector(env.call(2, &[args[0], vec3(forward)])?);
        let up = vector(env.call(2, &[args[0], vec3(up)])?);
        Ok(Some(vec3(angles_of(env, forward, up)?)))
    }),
};

/// `vector(vector transform) anglestransform_invert`: the inverse turn,
/// from the transposed matrix of `transform`'s vectors (its forward
/// vector the first column, its up vector the last; the right vector
/// negated as a left one).
pub(super) const ANGLESTRANSFORM_INVERT: Rule = Rule {
    function: "anglestransform_invert",
    cvar: "sv_rust_angles_transforms",
    code: 0x6515ca199c9de1c8,
    parms: &[3],
    returns: 3,
    fields: &[],
    globals: VIEW_VECTORS,
    calls: &["makevectors", "vectoangles2"],
    strings: &[],
    run: RuleRun::Acts(|env, args| {
        env.call(0, &[args[0]])?;
        let z = zero(env);
        let (f, r, u) = (env.global_vec(0), env.global_vec(1), env.global_vec(2));
        let forward = [f[0], z - r[0], u[0]];
        let up = [f[2], z - r[2], u[2]];
        Ok(Some(vec3(angles_of(env, forward, up)?)))
    }),
};

/// `vector(vector transform) anglestransform_turn_direction_fr`: turned
/// 180 degrees around its up vector (an in-direction made an
/// out-direction): pitch and roll negated, yaw plus 180.
pub(super) const ANGLESTRANSFORM_TURN_DIRECTION_FR: Rule = Rule {
    function: "anglestransform_turn_direction_fr",
    cvar: "sv_rust_angles_transforms",
    code: 0xb67b92cf67583bc2,
    parms: &[3],
    returns: 3,
    fields: &[],
    globals: &[],
    calls: &[],
    strings: &[],
    run: RuleRun::Acts(|env, args| {
        let z = zero(env);
        let t = vector(args[0]);
        Ok(Some(vec3([z - t[0], 180.0 + t[1], z - t[2]])))
    }),
};

/// `vector(vector to_transform, vector from_transform)
/// anglestransform_right_divide`: `to_transform` after the inverse of
/// `from_transform`.
pub(super) const ANGLESTRANSFORM_RIGHT_DIVIDE: Rule = Rule {
    function: "anglestransform_right_divide",
    cvar: "sv_rust_angles_transforms",
    code: 0x83151603e22310f3,
    parms: &[3, 3],
    returns: 3,
    fields: &[],
    globals: &[],
    calls: &["anglestransform_invert", "anglestransform_multiply"],
    strings: &[],
    run: RuleRun::Acts(|env, args| {
        let inverse = env.call(0, &[args[1]])?;
        Ok(Some(env.call(1, &[args[0], inverse])?))
    }),
};

/// `1/360` and `1/30` as the compiler folded them (`x / 360` is compiled
/// as `x * (1/360)`).
const ONE_360TH: u32 = 0x3b36_0b61;
const ONE_30TH: u32 = 0x3d08_8889;

/// `vector(vector t, float minimize_roll) anglestransform_normalize`:
/// each angle brought into -180..180 (`rint`, call key 0); then, if the
/// roll (with `minimize_roll`: above 90 or down to -90) or else the pitch
/// (outside -90..90; exactly -90, looking straight down, kept) is out of
/// range, the same turn the other way round: pitch mirrored around ±90,
/// yaw and roll turned 180 degrees.
pub(super) const ANGLESTRANSFORM_NORMALIZE: Rule = Rule {
    function: "anglestransform_normalize",
    cvar: "sv_rust_angles_transforms",
    code: 0x8836c5217093998f,
    parms: &[3, 1],
    returns: 3,
    fields: &[],
    globals: &[],
    calls: &["rint"],
    strings: &[],
    run: RuleRun::Acts(|env, args| {
        let mut t = vector(args[0]);
        for a in &mut t {
            let turns = f32::from_bits(env.call(0, &[arg(*a * f32::from_bits(ONE_360TH))])?[0]);
            *a -= 360.0 * turns;
        }
        Ok(Some(vec3(normalize_flip(t, f32::from_bits(args[1][0]) != 0.0))))
    }),
};

/// [`ANGLESTRANSFORM_NORMALIZE`]'s flip, once the angles are in range.
pub fn normalize_flip(mut t: [f32; 3], minimize_roll: bool) -> [f32; 3] {
    let need_flip = if minimize_roll { t[2] > 90.0 || t[2] <= -90.0 } else { t[0] > 90.0 || t[0] < -90.0 };
    if need_flip {
        t[0] = if t[0] >= 0.0 { 180.0 - t[0] } else { -180.0 - t[0] };
        if t[1] > 0.0 {
            t[1] -= 180.0;
        } else {
            t[1] += 180.0;
        }
        if t[2] > 0.0 {
            t[2] -= 180.0;
        } else {
            t[2] += 180.0;
        }
    }
    t
}

/// `vector(vector t) anglestransform_cancel_roll`: looking (within 30
/// degrees) straight down, the roll moved into the yaw (added); straight
/// up, taken from it; the roll then 0. Otherwise unchanged. `fabs` is call
/// key 0.
pub(super) const ANGLESTRANSFORM_CANCEL_ROLL: Rule = Rule {
    function: "anglestransform_cancel_roll",
    cvar: "sv_rust_angles_transforms",
    code: 0xc88541f2ba0839d4,
    parms: &[3],
    returns: 3,
    fields: &[],
    globals: &[],
    calls: &["fabs"],
    strings: &[],
    run: RuleRun::Acts(|env, args| {
        let mut t = vector(args[0]);
        let near = |env: &mut RuleEnv, pitch: f32| -> anyhow::Result<bool> {
            let f = f32::from_bits(env.call(0, &[arg(t[0] - pitch)])?[0]) * f32::from_bits(ONE_30TH);
            Ok(f < 1.0)
        };
        if near(env, -90.0)? {
            t[1] += t[2];
            t[2] = 0.0;
        } else if near(env, 90.0)? {
            t[1] -= t[2];
            t[2] = 0.0;
        }
        Ok(Some(vec3(t)))
    }),
};

/// `vector(vector transform, vector v) anglestransform_apply_to_angles`:
/// entity angles `v` (pitch up) turned by `transform`, the pitch negated
/// before and after.
pub(super) const ANGLESTRANSFORM_APPLY_TO_ANGLES: Rule = Rule {
    function: "anglestransform_apply_to_angles",
    cvar: "sv_rust_angles_transforms",
    code: 0x7b5738230ec78177,
    parms: &[3, 3],
    returns: 3,
    fields: &[],
    globals: &[],
    calls: &["anglestransform_multiply"],
    strings: &[],
    run: RuleRun::Acts(|env, args| {
        let mut v = vector(args[1]);
        v[0] = zero(env) - v[0];
        let mut v = vector(env.call(0, &[args[0], vec3(v)])?);
        v[0] = zero(env) - v[0];
        Ok(Some(vec3(v)))
    }),
};

/// `vector(vector transform, vector v) anglestransform_apply_to_vangles`:
/// view angles `v` turned by `transform`.
pub(super) const ANGLESTRANSFORM_APPLY_TO_VANGLES: Rule = Rule {
    function: "anglestransform_apply_to_vangles",
    cvar: "sv_rust_angles_transforms",
    code: 0x71e02ba8f02e0f7f,
    parms: &[3, 3],
    returns: 3,
    fields: &[],
    globals: &[],
    calls: &["anglestransform_multiply"],
    strings: &[],
    run: RuleRun::Acts(|env, args| Ok(Some(env.call(0, &[args[0], args[1]])?))),
};

/// `vector(vector t0, vector st0, vector t1, vector st1)
/// anglestransform_multiply_get_post_shift`: the shift of `t1` (shift
/// `st1`) then `t0` (shift `st0`): `st0 + t0(st1)`.
pub(super) const ANGLESTRANSFORM_MULTIPLY_GET_POST_SHIFT: Rule = Rule {
    function: "anglestransform_multiply_get_post_shift",
    cvar: "sv_rust_angles_transforms",
    code: 0xf6b44cea099695cb,
    parms: &[3, 3, 3, 3],
    returns: 3,
    fields: &[],
    globals: &[],
    calls: &["anglestransform_apply"],
    strings: &[],
    run: RuleRun::Acts(|env, args| {
        let turned = vector(env.call(0, &[args[0], args[3]])?);
        Ok(Some(vec3(add(vector(args[1]), turned))))
    }),
};

/// `vector(vector sf, vector t, vector st)
/// anglestransform_pre_post_shift_get_post_shift`: a shift `sf` before
/// turn `t` and `st` after, as one after: `st - t(sf)`.
pub(super) const ANGLESTRANSFORM_PRE_POST_SHIFT_GET_POST_SHIFT: Rule = Rule {
    function: "anglestransform_pre_post_shift_get_post_shift",
    cvar: "sv_rust_angles_transforms",
    code: 0x26828e7552253abc,
    parms: &[3, 3, 3],
    returns: 3,
    fields: &[],
    globals: &[],
    calls: &["anglestransform_apply"],
    strings: &[],
    run: RuleRun::Acts(|env, args| {
        let turned = vector(env.call(0, &[args[1], args[0]])?);
        Ok(Some(vec3(sub(vector(args[2]), turned))))
    }),
};

#[cfg(test)]
mod tests {
    use super::normalize_flip;

    #[test]
    fn flips_only_out_of_range() {
        // Pitch: exactly -90 kept, beyond it flipped.
        assert_eq!(normalize_flip([-90.0, 10.0, 0.0], false), [-90.0, 10.0, 0.0]);
        assert_eq!(normalize_flip([120.0, 10.0, 5.0], false), [60.0, -170.0, -175.0]);
        assert_eq!(normalize_flip([-120.0, -10.0, -5.0], false), [-60.0, 170.0, 175.0]);
        // Roll: exactly -90 flipped, 90 kept.
        assert_eq!(normalize_flip([0.0, 0.0, 90.0], true), [0.0, 0.0, 90.0]);
        assert_eq!(normalize_flip([0.0, 0.0, -90.0], true), [180.0, 180.0, 90.0]);
    }
}
