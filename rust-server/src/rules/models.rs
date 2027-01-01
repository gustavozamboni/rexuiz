//! The map models (`server/model.qc`): their spawn setup (scale, size,
//! solidity, the use that recolours them), their levels of detail, their
//! drop to the floor by spawn flags, and the movable ones (pushed, slowed
//! on the ground, reset). Switched by `sv_rust_models`; `model_setup` and
//! `model_client_send` are in [`super::setup`] and [`super::send`].
//!
//! Compatibility kept from the QuakeC as compiled:
//! - `model_setup_size(m)` sizes `self`, never `m`;
//! - a movable model's slowing is `v - (v * frametime) * friction`, its
//!   height speed kept;
//! - `trace_endpos - '0 0 1' * mins_z` keeps its `0 * mins_z` terms;
//! - `self.lodmodel1 = self.lodmodel2 = ""` writes `lodmodel2` first.

use super::{arg, ent, vec3};
use crate::vm::{Rule, RuleEnv, RuleRun, Vm};
use rexuiz_game::quakec::{bitand, bitor, scale, sub};

/// A void function's result: the return slot left as it is.
fn void(env: &RuleEnv) -> anyhow::Result<Option<[u32; 3]>> {
    Ok(Some([env.vm.globals[0]; 3]))
}

/// A float result of a call.
fn f(v: [u32; 3]) -> f32 {
    f32::from_bits(v[0])
}

/// `TRACE_MOVE_NOMONSTERS`.
const MOVE_NOMONSTERS: f32 = 1.0;
/// `FLAG_ONGROUND`.
const FLAG_ONGROUND: i32 = 512;
/// `DAMAGE_AIM`.
const DAMAGE_AIM: f32 = 2.0;
/// `VM_MOVETYPE_NONE` and `VM_SOLID_NOT`.
const NONE: f32 = 0.0;
/// `CULLTRACEMODE_NONE` as compiled in these progs.
const CULLTRACEMODE_NONE: f32 = 4.0;
/// `INITPRIO_DROPTOFLOOR`.
const INITPRIO_DROPTOFLOOR: f32 = 5.0;
/// `RENDER_COLORMAPPED`.
const RENDER_COLORMAPPED: i32 = 1024;

/// `setsize(self, mins * scale, maxs * scale)`, or unscaled without a
/// scale: shared by `model_setup_size` and `model_setup_no_lod`.
fn size_self(env: &mut RuleEnv, setsize: usize, scale_f: usize, mins: usize, maxs: usize) -> anyhow::Result<()> {
    let me = env.global(0);
    let (lo, hi) = if env.field_true(me, scale_f)? {
        let s = env.field_float(me, scale_f)?;
        let lo = scale(env.field_vec(me, mins)?, s);
        let s = env.field_float(me, scale_f)?;
        let hi = scale(env.field_vec(me, maxs)?, s);
        (vec3(lo), vec3(hi))
    } else {
        (env.field_vector(me, mins)?, env.field_vector(me, maxs)?)
    };
    env.call(setsize, &[ent(me), lo, hi])?;
    Ok(())
}

/// `void(entity m) model_setup_size`: `self` (not `m`) sized by its box
/// times its scale, or its box without a scale.
pub(super) const MODEL_SETUP_SIZE: Rule = Rule {
    function: "model_setup_size",
    cvar: "sv_rust_models",
    code: 0x896b0fe66798ad92,
    parms: &[1],
    returns: 0,
    fields: &["scale", "mins", "maxs"],
    globals: &["self"],
    calls: &["setsize"],
    strings: &[],
    run: RuleRun::Acts(|env, _| {
        size_self(env, 0, 0, 1, 2)?;
        void(env)
    }),
};

/// `void(void) model_setup_no_lod`: its model (if any) loaded and set,
/// linked at its origin, sized as `model_setup_size`; no levels of
/// detail.
pub(super) const MODEL_SETUP_NO_LOD: Rule = Rule {
    function: "model_setup_no_lod",
    cvar: "sv_rust_models",
    code: 0x59932f72facf8197,
    parms: &[],
    returns: 0,
    fields: &["model", "origin", "scale", "mins", "maxs"],
    globals: &["self"],
    calls: &["precache_model", "setmodel", "setorigin", "setsize"],
    strings: &[],
    run: RuleRun::Acts(|env, _| {
        let me = env.global(0);
        let model = env.field(me, 0)?;
        if !env.vm.string(model as i32).is_empty() {
            env.call(0, &[[model, 0, 0]])?;
            let me = env.global(0);
            let model = env.field(me, 0)?;
            env.call(1, &[ent(me), [model, 0, 0]])?;
        }
        let me = env.global(0);
        let at = env.field_vector(me, 1)?;
        env.call(2, &[ent(me), at])?;
        size_self(env, 3, 2, 3, 4)?;
        void(env)
    }),
};

/// `float(void) model_lod_customize`: the model's detail for the client
/// `other`, by its distance to the model's box: the full model nearer
/// than `loddistance1`, the first level nearer than `loddistance2` (or
/// without a second level), else the second. Returns 1 (always sent).
pub(super) const MODEL_LOD_CUSTOMIZE: Rule = Rule {
    function: "model_lod_customize",
    cvar: "sv_rust_models",
    code: 0x812ddb4922427a9e,
    parms: &[],
    returns: 1,
    fields: &["origin", "loddistance1", "loddistance2", "modelindex", "modelindex_lod0", "modelindex_lod1", "modelindex_lod2"],
    globals: &["self", "other"],
    calls: &["entity_nearest_point_on_box", "vlen"],
    strings: &[],
    run: RuleRun::Acts(|env, _| {
        let at = env.field_vector(env.global(1), 0)?;
        let near = env.call(0, &[ent(env.global(0)), at])?;
        let at = env.field_vec(env.global(1), 0)?;
        let d = f(env.call(1, &[vec3(sub(near.map(f32::from_bits), at))])?);
        let me = env.global(0);
        let lod = if d < env.field_float(me, 1)? {
            4
        } else if env.field_float(me, 6)? == 0.0 || d < env.field_float(me, 2)? {
            5
        } else {
            6
        };
        let index = env.field(me, lod)?;
        env.set_field(me, 3, index)?;
        Ok(Some(arg(1.0)))
    }),
};

/// `void(void) model_lod_attach`: once the map is spawned, the model's
/// levels of detail: distances 1000 and 2000 by default; the models of
/// its `lodtarget1` and `lodtarget2` entities taken (those removed),
/// none with a negative `loddebug`; each level loaded and its model
/// index kept, the full model and box put back; customized per client
/// with a first level.
pub(super) const MODEL_LOD_ATTACH: Rule = Rule {
    function: "model_lod_attach",
    cvar: "sv_rust_models",
    code: 0x762f716c8ae31d02,
    parms: &[],
    returns: 0,
    fields: &["loddistance1", "loddistance2", "modelindex_lod0", "modelindex", "lodtarget1", "lodtarget2", "targetname", "lodmodel1", "lodmodel2", "model", "mins", "maxs", "modelindex_lod1", "modelindex_lod2", "customizeentityforclient"],
    globals: &["self"],
    calls: &["find", "remove", "cvar", "precache_model", "setmodel", "setsize", "model_lod_customize"],
    strings: &["loddebug", ""],
    run: RuleRun::Acts(|env, _| {
        const LODDISTANCE1: usize = 0;
        const LODDISTANCE2: usize = 1;
        const LOD0: usize = 2;
        const MODELINDEX: usize = 3;
        const TARGETNAME: usize = 6;
        const MODEL: usize = 9;
        const MINS: usize = 10;
        const MAXS: usize = 11;
        const LOD1: usize = 12;
        const LOD2: usize = 13;
        let me = env.global(0);
        if !env.field_true(me, LODDISTANCE1)? {
            env.set_field_float(me, LODDISTANCE1, 1000.0)?;
        }
        if !env.field_true(me, LODDISTANCE2)? {
            env.set_field_float(me, LODDISTANCE2, 2000.0)?;
        }
        let index = env.field(me, MODELINDEX)?;
        env.set_field(me, LOD0, index)?;
        // (target field, model field)
        for (target, model) in [(4, 7), (5, 8)] {
            let me = env.global(0);
            let name = env.field(me, target)?;
            if env.vm.string(name as i32).is_empty() {
                continue;
            }
            let e = env.call(0, &[ent(0), [env.field_ofs(TARGETNAME), 0, 0], [name, 0, 0]])?[0];
            if Vm::truth(e) {
                let m = env.field(e, MODEL)?;
                env.set_field(env.global(0), model, m)?;
                env.call(1, &[ent(e)])?;
            }
        }
        if f(env.call(2, &[env.string(0)])?) < 0.0 {
            let me = env.global(0);
            let empty = env.string(1)[0];
            env.set_field(me, 8, empty)?;
            env.set_field(me, 7, empty)?;
        }
        let me = env.global(0);
        let lod1 = env.field(me, 7)?;
        if !env.vm.string(lod1 as i32).is_empty() {
            let (mi, ma) = (env.field_vector(me, MINS)?, env.field_vector(me, MAXS)?);
            for (model, index) in [(7, LOD1), (8, LOD2)] {
                let me = env.global(0);
                let m = env.field(me, model)?;
                if model == 8 && env.vm.string(m as i32).is_empty() {
                    break;
                }
                env.call(3, &[[m, 0, 0]])?;
                let me = env.global(0);
                let m = env.field(me, model)?;
                env.call(4, &[ent(me), [m, 0, 0]])?;
                let me = env.global(0);
                let i = env.field(me, MODELINDEX)?;
                env.set_field(me, index, i)?;
            }
            let me = env.global(0);
            let lod0 = env.field(me, LOD0)?;
            env.set_field(me, MODELINDEX, lod0)?;
            env.call(5, &[ent(me), mi, ma])?;
        }
        let me = env.global(0);
        if env.field_true(me, LOD1)? {
            env.set_field(me, 14, env.function(6))?;
        }
        void(env)
    }),
};

/// `void(void) model_setcolormaptoactivator`: a used model takes its
/// activator's team colours (none without a team), or random colours
/// outside team games; coloured (`RENDER_COLORMAPPED`), sent again when
/// networked by `model_client_send`, and seen as teleported.
pub(super) const MODEL_SETCOLORMAPTOACTIVATOR: Rule = Rule {
    function: "model_setcolormaptoactivator",
    cvar: "sv_rust_models",
    code: 0xc6665c28608865dc,
    parms: &[],
    returns: 0,
    fields: &["team", "colormap", "SendEntity", "SendFlags"],
    globals: &["self", "activator", "team_teams"],
    calls: &["random", "floor", "teleport_bit_set", "model_client_send"],
    strings: &[],
    run: RuleRun::Acts(|env, _| {
        const COLORMAP: usize = 1;
        let colormap = if Vm::truth(env.global(2)) {
            let activator = env.global(1);
            if env.field_true(activator, 0)? { (env.field_float(activator, 0)? - 1.0) * 17.0 } else { 0.0 }
        } else {
            let r = f(env.call(0, &[])?);
            f(env.call(1, &[arg(r * 256.0)])?)
        };
        let me = env.global(0);
        if me == 0 {
            // A write to the world: the QuakeC stops with its error.
            return Ok(None);
        }
        env.set_field_float(me, COLORMAP, colormap)?;
        let c = bitor(env.field_float(me, COLORMAP)?, RENDER_COLORMAPPED);
        env.set_field_float(me, COLORMAP, c)?;
        if env.field(me, 2)? == env.function(3) {
            let flags = bitor(env.field_float(me, 3)?, 1);
            env.set_field_float(me, 3, flags)?;
        }
        env.call(2, &[ent(env.global(0))])?;
        void(env)
    }),
};

/// `void(void) model_dropbyspawnflags`: the model put on the floor below
/// (4096 units at most), by its spawn flags: 1 its origin, 2 its box,
/// 3 its origin raised by its box's bottom; its origin sent again when
/// networked by `model_client_send`.
pub(super) const MODEL_DROPBYSPAWNFLAGS: Rule = Rule {
    function: "model_dropbyspawnflags",
    cvar: "sv_rust_models",
    code: 0xb8f2f91a6c8d037f,
    parms: &[],
    returns: 0,
    fields: &["spawnflags", "origin", "mins", "maxs", "SendEntity", "SendFlags"],
    globals: &["self", "trace_endpos"],
    calls: &["vm_traceline", "setorigin", "vm_tracebox", "model_client_send"],
    strings: &[],
    run: RuleRun::Acts(|env, _| {
        const ORIGIN: usize = 1;
        let me = env.global(0);
        let align = bitand(env.field_float(me, 0)?, 3);
        let down = [0.0, 0.0, 4096.0];
        if align == 1.0 || align == 3.0 {
            let from = env.field_vector(me, ORIGIN)?;
            let to = sub(env.field_vec(me, ORIGIN)?, down);
            env.call(0, &[from, vec3(to), arg(MOVE_NOMONSTERS), ent(me)])?;
            let me = env.global(0);
            let mut at = env.global_vec(1);
            if align == 3.0 {
                let raise = scale([0.0, 0.0, 1.0], env.field_vec(me, 2)?[2]);
                at = sub(at, raise);
            }
            env.call(1, &[ent(me), vec3(at)])?;
        } else if align == 2.0 {
            let from = env.field_vector(me, ORIGIN)?;
            let (mi, ma) = (env.field_vector(me, 2)?, env.field_vector(me, 3)?);
            let to = sub(env.field_vec(me, ORIGIN)?, down);
            env.call(2, &[from, mi, ma, vec3(to), arg(MOVE_NOMONSTERS), ent(me)])?;
            let me = env.global(0);
            let at = vec3(env.global_vec(1));
            env.call(1, &[ent(me), at])?;
        }
        let me = env.global(0);
        if env.field(me, 4)? == env.function(3) {
            if me == 0 {
                return Ok(None);
            }
            let flags = bitor(env.field_float(me, 5)?, 2);
            env.set_field_float(me, 5, flags)?;
        }
        void(env)
    }),
};

/// `void(void) model_think`: each frame, a movable model (`enemy`)
/// slowed by its friction on the ground (its height speed kept), its
/// origin sent again when it moved and networked by `model_client_send`.
pub(super) const MODEL_THINK: Rule = Rule {
    function: "model_think",
    cvar: "sv_rust_models",
    code: 0x5818dc5651c7dbbc,
    parms: &[],
    returns: 0,
    fields: &["enemy", "flags", "velocity", "friction", "SendEntity", "origin", "pos1", "SendFlags", "nextthink"],
    globals: &["self", "frametime", "time"],
    calls: &["model_client_send"],
    strings: &[],
    run: RuleRun::Acts(|env, _| {
        const VELOCITY: usize = 2;
        const ORIGIN: usize = 5;
        const POS1: usize = 6;
        let e = env.field(env.global(0), 0)?;
        if bitand(env.field_float(e, 1)?, FLAG_ONGROUND) != 0.0 {
            if e == 0 {
                return Ok(None);
            }
            let z = env.field_vec(e, VELOCITY)?[2];
            let v = env.field_vec(e, VELOCITY)?;
            let slow = scale(scale(v, env.global_float(1)), env.field_float(e, 3)?);
            let mut v = sub(v, slow);
            v[2] = z;
            env.set_field_vec(e, VELOCITY, v)?;
        }
        if env.field(e, 4)? == env.function(0) {
            let (o, p) = (env.field_vec(e, ORIGIN)?, env.field_vec(e, POS1)?);
            if o[0] != p[0] || o[1] != p[1] || o[2] != p[2] {
                if e == 0 {
                    return Ok(None);
                }
                env.set_field_vec(e, POS1, o)?;
                let flags = bitor(env.field_float(e, 7)?, 2);
                env.set_field_float(e, 7, flags)?;
            }
        }
        let me = env.global(0);
        if me == 0 {
            return Ok(None);
        }
        env.set_field(me, 8, env.global(2))?;
        void(env)
    }),
};

/// `void(void) model_reset`: a movable model (`enemy`) back where it
/// spawned (`spawnorigin`), stopped.
pub(super) const MODEL_RESET: Rule = Rule {
    function: "model_reset",
    cvar: "sv_rust_models",
    code: 0xb99b0f2d38390fa4,
    parms: &[],
    returns: 0,
    fields: &["enemy", "spawnorigin", "velocity"],
    globals: &["self"],
    calls: &["setorigin"],
    strings: &[],
    run: RuleRun::Acts(|env, _| {
        let me = env.global(0);
        let e = env.field(me, 0)?;
        let at = env.field_vector(me, 1)?;
        env.call(0, &[ent(e), at])?;
        let e = env.field(env.global(0), 0)?;
        if e == 0 {
            return Ok(None);
        }
        env.set_field_vec(e, 2, [0.0; 3])?;
        void(env)
    }),
};

/// `void(void) model_movable_init`: a model with a positive
/// `pushfactor` pushed by damage (that much) and by touches
/// (`push_touch`), with a helper entity slowing it each frame
/// (`model_think`) and putting it back on a reset (`model_reset`).
pub(super) const MODEL_MOVABLE_INIT: Rule = Rule {
    function: "model_movable_init",
    cvar: "sv_rust_models",
    code: 0x26a3e27fa1807a61,
    parms: &[],
    returns: 0,
    fields: &["pushfactor", "damageforcescale", "takedamage", "touch", "enemy", "think", "nextthink", "pos1", "origin", "spawnorigin", "reset"],
    globals: &["self", "time"],
    calls: &["spawn", "push_touch", "model_think", "model_reset"],
    strings: &[],
    run: RuleRun::Acts(|env, _| {
        let me = env.global(0);
        if !(env.field_float(me, 0)? > 0.0) {
            return void(env);
        }
        if me == 0 {
            return Ok(None);
        }
        let push = env.field(me, 0)?;
        env.set_field(me, 1, push)?;
        env.set_field_float(me, 2, DAMAGE_AIM)?;
        env.set_field(me, 3, env.function(1))?;
        let e = env.call(0, &[])?[0];
        env.set_field(e, 4, env.global(0))?;
        env.set_field(e, 5, env.function(2))?;
        env.set_field(e, 6, env.global(1))?;
        let o = env.field_vec(env.global(0), 8)?;
        env.set_field_vec(e, 7, o)?;
        let o = env.field_vec(env.global(0), 8)?;
        env.set_field_vec(e, 9, o)?;
        env.set_field(e, 10, env.function(3))?;
        void(env)
    }),
};

/// `void(void) model_init_common_delayed`: once the map is spawned, the
/// model dropped by its spawn flags, made movable, and never culled by
/// traces when it does not move.
pub(super) const MODEL_INIT_COMMON_DELAYED: Rule = Rule {
    function: "model_init_common_delayed",
    cvar: "sv_rust_models",
    code: 0x937ed649e1ead6df,
    parms: &[],
    returns: 0,
    fields: &["movetype", "culltracemode"],
    globals: &["self"],
    calls: &["model_dropbyspawnflags", "model_movable_init"],
    strings: &[],
    run: RuleRun::Acts(|env, _| {
        env.call(0, &[])?;
        env.call(1, &[])?;
        let me = env.global(0);
        if env.field_float(me, 0)? == NONE {
            if me == 0 {
                return Ok(None);
            }
            env.set_field_float(me, 1, CULLTRACEMODE_NONE)?;
        }
        void(env)
    }),
};

/// `void(float sol) model_init_common`: a model recoloured when used
/// (`model_setcolormaptoactivator`), its delayed setup queued
/// (`INITPRIO_DROPTOFLOOR`), solid as `sol` unless it says (a negative
/// solidity meaning not solid).
pub(super) const MODEL_INIT_COMMON: Rule = Rule {
    function: "model_init_common",
    cvar: "sv_rust_models",
    code: 0x3dd84c292236bb3d,
    parms: &[1],
    returns: 0,
    fields: &["use", "solid"],
    globals: &["self"],
    calls: &["entity_initialize", "model_setcolormaptoactivator", "model_init_common_delayed"],
    strings: &[],
    run: RuleRun::Acts(|env, a| {
        let me = env.global(0);
        if me == 0 {
            return Ok(None);
        }
        env.set_field(me, 0, env.function(1))?;
        env.call(0, &[ent(me), [env.function(2), 0, 0], arg(INITPRIO_DROPTOFLOOR)])?;
        let me = env.global(0);
        if me == 0 {
            return Ok(None);
        }
        if !env.field_true(me, 1)? {
            env.set_field(me, 1, a[0][0])?;
        } else if env.field_float(me, 1)? < 0.0 {
            env.set_field_float(me, 1, NONE)?;
        }
        void(env)
    }),
};

/// Both model inits' start: `scale` from `modelscale` when it has none.
fn scale_from_modelscale(env: &mut RuleEnv) -> anyhow::Result<bool> {
    let me = env.global(0);
    if !env.field_true(me, 0)? {
        if me == 0 {
            return Ok(false);
        }
        let s = env.field(me, 1)?;
        env.set_field(me, 0, s)?;
    }
    Ok(true)
}

/// `void(float sol) model_init`: a server-side map model: its scale
/// (from `modelscale`), its model set up with levels of detail
/// (`model_setup`), the common setup (`model_init_common`).
pub(super) const MODEL_INIT: Rule = Rule {
    function: "model_init",
    cvar: "sv_rust_models",
    code: 0xa4b744095b57058c,
    parms: &[1],
    returns: 0,
    fields: &["scale", "modelscale"],
    globals: &["self"],
    calls: &["model_setup", "model_init_common"],
    strings: &[],
    run: RuleRun::Acts(|env, a| {
        if !scale_from_modelscale(env)? {
            return Ok(None);
        }
        env.call(0, &[])?;
        env.call(1, &[a[0]])?;
        void(env)
    }),
};

/// `void(float sol) model_client_init`: a map model drawn by the client:
/// its scale, its model set up without levels of detail, the common
/// setup, its background music envelope's sustain (1 by default, at
/// least 0), networked (`model_client_send`, always sent).
pub(super) const MODEL_CLIENT_INIT: Rule = Rule {
    function: "model_client_init",
    cvar: "sv_rust_models",
    code: 0xc60598f5200dfdcf,
    parms: &[1],
    returns: 0,
    fields: &["scale", "modelscale", "bgmscriptsustain"],
    globals: &["self"],
    calls: &["model_setup_no_lod", "model_init_common", "net_link_entity", "model_client_send"],
    strings: &[],
    run: RuleRun::Acts(|env, a| {
        if !scale_from_modelscale(env)? {
            return Ok(None);
        }
        env.call(0, &[])?;
        env.call(1, &[a[0]])?;
        let me = env.global(0);
        let unset = !env.field_true(me, 2)?;
        if unset || env.field_float(me, 2)? < 0.0 {
            if me == 0 {
                return Ok(None);
            }
            env.set_field_float(me, 2, if unset { 1.0 } else { 0.0 })?;
        }
        let me = env.global(0);
        env.call(2, &[ent(me), arg(1.0), arg(0.0), [env.function(3), 0, 0]])?;
        void(env)
    }),
};
