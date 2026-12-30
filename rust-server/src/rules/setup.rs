//! What the map entities' spawn functions share (`server/entity.qc`,
//! `server/model.qc`, `server/func.qc`, `server/trigger.qc`): their
//! direction, model, setup queued for once the map is spawned, a mover's
//! brush, end positions and squish damage, a trigger's brush. Switched
//! by `sv_rust_entity_setup`.

use super::{arg, ent};
use crate::vm::{Rule, RuleEnv, RuleRun};
use rexuiz_assets::math::normalize;

fn done(env: &RuleEnv) -> anyhow::Result<Option<[u32; 3]>> {
    Ok(Some([env.vm.globals[0]; 3]))
}

/// `VM_SOLID_TRIGGER`, `VM_SOLID_BSP`, `VM_MOVETYPE_NONE`,
/// `VM_MOVETYPE_PUSH` (`client-server/vm.qh`).
const SOLID_TRIGGER: f32 = 1.0;
const SOLID_BSP: f32 = 4.0;
const MOVETYPE_NONE: f32 = 0.0;
const MOVETYPE_PUSH: f32 = 7.0;

pub(super) const ENTITY_MOVEDIR_SETUP: Rule = Rule {
    function: "entity_movedir_setup",
    cvar: "sv_rust_entity_setup",
    code: 0xbff2648344e7c767,
    parms: &[],
    returns: 0,
    fields: &["movedir", "angles"],
    globals: &["self", "v_forward"],
    calls: &["makevectors"],
    strings: &[],
    run: RuleRun::Acts(entity_movedir_setup),
};

/// `entity_movedir_setup` (`server/entity.qc`): its direction of
/// motion, its `movedir` made of length 1, else forward from its angles
/// (`makevectors`, which also sets `v_right` and `v_up`); its angles
/// then cleared.
fn entity_movedir_setup(env: &mut RuleEnv, _: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    const MOVEDIR: usize = 0;
    const ANGLES: usize = 1;
    const G_SELF: usize = 0;
    const G_FORWARD: usize = 1;
    let me = env.global(G_SELF);
    let dir = env.field_vec(me, MOVEDIR)?;
    if dir != [0.0; 3] {
        env.set_field_vec(me, MOVEDIR, normalize(dir))?;
    } else {
        let angles = env.field_vector(me, ANGLES)?;
        env.call(0, &[angles])?;
        let me = env.global(G_SELF);
        let forward = env.global_vec(G_FORWARD);
        env.set_field_vec(me, MOVEDIR, forward)?;
    }
    let me = env.global(G_SELF);
    env.set_field_vec(me, ANGLES, [0.0; 3])?;
    done(env)
}

pub(super) const ENTITY_INITIALIZE: Rule = Rule {
    function: "entity_initialize",
    cvar: "sv_rust_entity_setup",
    code: 0x8082111073d8ba3f,
    parms: &[1, 1, 1],
    returns: 0,
    fields: &["classname", "enemy", "think", "cnt"],
    globals: &["initialize_entities_done"],
    calls: &["spawn"],
    strings: &["initialize_entity"],
    run: RuleRun::Acts(entity_initialize),
};

/// `entity_initialize(for_e, func, order)` (`server/entity.qc`): queues
/// `func` to run as `for_e` once the map is spawned
/// (`entity_initialize_run`), in `order` (`INITPRIO_*`): an
/// `initialize_entity` holding them.
fn entity_initialize(env: &mut RuleEnv, a: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    const CLASSNAME: usize = 0;
    const ENEMY: usize = 1;
    const THINK: usize = 2;
    const CNT: usize = 3;
    const G_DONE: usize = 0;
    let e = env.call(0, &[])?[0];
    let name = env.string(0)[0];
    env.set_field(e, CLASSNAME, name)?;
    env.set_field(e, ENEMY, a[0][0])?;
    env.set_field(e, THINK, a[1][0])?;
    env.set_field(e, CNT, a[2][0])?;
    env.set_global_float(G_DONE, 0.0);
    done(env)
}

pub(super) const MODEL_SETUP: Rule = Rule {
    function: "model_setup",
    cvar: "sv_rust_entity_setup",
    code: 0xab6ca6f0e23a9bd6,
    parms: &[],
    returns: 0,
    fields: &["model", "origin"],
    globals: &["self"],
    calls: &["precache_model", "setmodel", "entity_initialize", "model_lod_attach", "setorigin", "model_setup_size"],
    strings: &[],
    run: RuleRun::Acts(model_setup),
};

/// `model_setup` (`server/model.qc`): its model (if any) loaded and set,
/// its levels of detail attached once the map is spawned
/// (`model_lod_attach`, `INITPRIO_FINDTARGET` 4); linked at its origin
/// and sized (`model_setup_size`).
fn model_setup(env: &mut RuleEnv, _: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    const MODEL: usize = 0;
    const ORIGIN: usize = 1;
    const G_SELF: usize = 0;
    /// `INITPRIO_FINDTARGET` (`server/entity.qh`).
    const INITPRIO_FINDTARGET: f32 = 4.0;
    let me = env.global(G_SELF);
    let model = env.field(me, MODEL)?;
    if !env.vm.string(model as i32).is_empty() {
        env.call(0, &[[model, 0, 0]])?;
        let me = env.global(G_SELF);
        let model = env.field(me, MODEL)?;
        env.call(1, &[ent(me), [model, 0, 0]])?;
        let me = env.global(G_SELF);
        let lod = env.function(3);
        env.call(2, &[ent(me), [lod, 0, 0], arg(INITPRIO_FINDTARGET)])?;
    }
    let me = env.global(G_SELF);
    let at = env.field_vector(me, ORIGIN)?;
    env.call(4, &[ent(me), at])?;
    let me = env.global(G_SELF);
    env.call(5, &[ent(me)])?;
    done(env)
}

pub(super) const FUNC_MOVING_BRUSH_INIT: Rule = Rule {
    function: "func_moving_brush_init",
    cvar: "sv_rust_entity_setup",
    code: 0x3d2af9af56771f90,
    parms: &[],
    returns: 1,
    fields: &["solid", "movetype", "modelindex"],
    globals: &["self"],
    calls: &["model_setup", "vm_objerror"],
    strings: &["func_moving_brush_init: no brushes found!"],
    run: RuleRun::Acts(func_moving_brush_init),
};

/// `func_moving_brush_init` (`server/func.qc`): a mover's brush, solid
/// as a map model, its model set up, pushing what it moves. 1, or 0
/// without brushes (the entity aborted: `entity_abort`, the engine's
/// `objerror`).
fn func_moving_brush_init(env: &mut RuleEnv, _: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    const SOLID: usize = 0;
    const MOVETYPE: usize = 1;
    const MODELINDEX: usize = 2;
    const G_SELF: usize = 0;
    let me = env.global(G_SELF);
    env.set_field_float(me, SOLID, SOLID_BSP)?;
    env.call(0, &[])?;
    let me = env.global(G_SELF);
    env.set_field_float(me, MOVETYPE, MOVETYPE_PUSH)?;
    if env.field_float(me, MODELINDEX)? == 0.0 {
        let text = env.string(0);
        env.call(1, &[text])?;
        return Ok(Some([0.0f32.to_bits(), 0, 0]));
    }
    Ok(Some([1.0f32.to_bits(), 0, 0]))
}

pub(super) const FUNC_POS_SETUP: Rule = Rule {
    function: "func_pos_setup",
    cvar: "sv_rust_entity_setup",
    code: 0xa02c5b25ba850429,
    parms: &[],
    returns: 0,
    fields: &["pos1", "pos2", "origin", "movedir", "size", "lip"],
    globals: &["self"],
    calls: &["cvar"],
    strings: &["sv_gameplayfix_doorpositionq3"],
    run: RuleRun::Acts(func_pos_setup),
};

/// `a * b` of two vectors (`MUL_V`): their dot product, summed left to
/// right in single precision as the VM sums it.
fn dot(a: [f32; 3], b: [f32; 3]) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

/// `f * v` (`MUL_FV`): each component.
fn scale(f: f32, v: [f32; 3]) -> [f32; 3] {
    v.map(|c| f * c)
}

fn add(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    std::array::from_fn(|i| a[i] + b[i])
}

/// A mover's two ends (`func_pos_setup`, `server/func.qc`): `pos1` where
/// it is, `pos2` its size along its direction less its `lip` away: by
/// default, each axis of its size taken on its own (as the QuakeC writes
/// it, `movedir * (size_x * '1 0 0') * '1 0 0'` and so on: each axis
/// moves by its part of the direction times its size); with
/// `sv_gameplayfix_doorpositionq3` (`q3`), Quake 3's single length
/// along the direction (`|movedir| * size - lip`).
pub(super) fn pos2(pos1: [f32; 3], movedir: [f32; 3], size: [f32; 3], lip: f32, q3: bool) -> [f32; 3] {
    if q3 {
        let v = movedir.map(f32::abs);
        return add(pos1, scale(dot(v, size) - lip, movedir));
    }
    let axis = |i: usize| -> [f32; 3] {
        let mut unit = [0.0f32; 3];
        unit[i] = 1.0;
        scale(dot(movedir, scale(size[i], unit)), unit)
    };
    let p = add(add(add(pos1, axis(0)), axis(1)), axis(2));
    let back = scale(lip, movedir);
    std::array::from_fn(|i| p[i] - back[i])
}

/// `func_pos_setup` (`server/func.qc`): a mover's two ends, see [`pos2`].
fn func_pos_setup(env: &mut RuleEnv, _: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    const POS1: usize = 0;
    const POS2: usize = 1;
    const ORIGIN: usize = 2;
    const MOVEDIR: usize = 3;
    const SIZE: usize = 4;
    const LIP: usize = 5;
    const G_SELF: usize = 0;
    let me = env.global(G_SELF);
    let origin = env.field_vec(me, ORIGIN)?;
    env.set_field_vec(me, POS1, origin)?;
    let name = env.string(0);
    let q3 = f32::from_bits(env.call(0, &[name])?[0]) != 0.0;
    let me = env.global(G_SELF);
    let (pos1, movedir, size, lip) = (env.field_vec(me, POS1)?, env.field_vec(me, MOVEDIR)?, env.field_vec(me, SIZE)?, env.field_float(me, LIP)?);
    env.set_field_vec(me, POS2, pos2(pos1, movedir, size, lip, q3))?;
    done(env)
}

pub(super) const FUNC_GENERIC_SQUISH_SETUP: Rule = Rule {
    function: "func_generic_squish_setup",
    cvar: "sv_rust_entity_setup",
    code: 0x9532582d440a1cd5,
    parms: &[],
    returns: 0,
    fields: &["dmg", "message", "message2", "blocked"],
    globals: &["self"],
    calls: &["func_generic_plat_blocked"],
    strings: &["was squished", "was squished by"],
    run: RuleRun::Acts(func_generic_squish_setup),
};

/// `func_generic_squish_setup` (`server/func.qc`): a mover that hurts
/// (`dmg` above 0) squishes what blocks it (`func_generic_plat_blocked`),
/// with its default death messages.
fn func_generic_squish_setup(env: &mut RuleEnv, _: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    const DMG: usize = 0;
    const MESSAGE: usize = 1;
    const MESSAGE2: usize = 2;
    const BLOCKED: usize = 3;
    let me = env.global(0);
    if env.field_float(me, DMG)? <= 0.0 {
        return done(env);
    }
    for (k, s) in [(MESSAGE, 0), (MESSAGE2, 1)] {
        if env.vm.string(env.field(me, k)? as i32).is_empty() {
            let text = env.string(s)[0];
            env.set_field(me, k, text)?;
        }
    }
    let f = env.function(0);
    env.set_field(me, BLOCKED, f)?;
    done(env)
}

pub(super) const TRIGGER_SOLID_BRUSH_INIT: Rule = Rule {
    function: "trigger_solid_brush_init",
    cvar: "sv_rust_entity_setup",
    code: 0xbfba9b8398d04c7a,
    parms: &[],
    returns: 0,
    fields: &["movedir", "angles", "movetype", "solid", "modelindex", "model"],
    globals: &["self", "trigger_solid_brush_init_done", "g_trigger_collisions_exact", "g_trigger_collisions_exact_extend"],
    calls: &["cvar", "entity_movedir_setup", "model_setup"],
    strings: &["g_trigger_collisions_exact", "g_trigger_collisions_exact_extend", ""],
    run: RuleRun::Acts(trigger_solid_brush_init),
};

/// `trigger_solid_brush_init` (`server/trigger.qc`): a trigger's brush.
/// The first reads `g_trigger_collisions_exact(_extend)`. One with
/// angles and no direction gets one (its one-way side); its model set
/// up, still, kept only for exact collisions (and a solid not below 0),
/// its model name cleared, a trigger.
fn trigger_solid_brush_init(env: &mut RuleEnv, _: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    const MOVEDIR: usize = 0;
    const ANGLES: usize = 1;
    const MOVETYPE: usize = 2;
    const SOLID: usize = 3;
    const MODELINDEX: usize = 4;
    const MODEL: usize = 5;
    const G_SELF: usize = 0;
    const G_INIT_DONE: usize = 1;
    const G_EXACT: usize = 2;
    const G_EXACT_EXTEND: usize = 3;
    if !env.global_true(G_INIT_DONE) {
        env.set_global_float(G_INIT_DONE, 1.0);
        for (g, s) in [(G_EXACT, 0), (G_EXACT_EXTEND, 1)] {
            let name = env.string(s);
            let v = env.call(0, &[name])?[0];
            env.set_global(g, v);
        }
    }
    let me = env.global(G_SELF);
    if env.field_vec(me, MOVEDIR)? == [0.0; 3] && env.field_vec(me, ANGLES)? != [0.0; 3] {
        env.call(1, &[])?;
    }
    env.call(2, &[])?;
    let me = env.global(G_SELF);
    env.set_field_float(me, MOVETYPE, MOVETYPE_NONE)?;
    if !env.global_true(G_EXACT) || env.field_float(me, SOLID)? < 0.0 {
        env.set_field_float(me, MODELINDEX, 0.0)?;
    }
    let empty = env.string(2)[0];
    env.set_field(me, MODEL, empty)?;
    env.set_field_float(me, SOLID, SOLID_TRIGGER)?;
    done(env)
}

pub(super) const FUNC_DOOR_RM_HACK: Rule = Rule {
    function: "func_door_rm_hack",
    cvar: "sv_rust_entity_setup",
    code: 0x90f137c49a7c0b41,
    parms: &[],
    returns: 0,
    fields: &["targetname", "jaildoormode", "spawnflags"],
    globals: &["self", "game_type"],
    calls: &["print"],
    strings: &["jail_red", "jail_blue", "Jailbreak door force open\n"],
    run: RuleRun::Acts(func_door_rm_hack),
};

/// `func_door_rm_hack` (`server/func.qc`): out of Jailbreak, a jail's
/// door (`jail_red`, `jail_blue`) not in mode 2 starts open
/// (`FUNC_DOOR_START_OPEN`), with a notice.
fn func_door_rm_hack(env: &mut RuleEnv, _: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    const TARGETNAME: usize = 0;
    const JAILDOORMODE: usize = 1;
    const SPAWNFLAGS: usize = 2;
    /// `GAME_TYPE_JAILBREAK` (`common/game_type.qh`),
    /// `FUNC_DOOR_START_OPEN` (`server/func.qc`).
    const GAME_TYPE_JAILBREAK: f32 = 22.0;
    const START_OPEN: i32 = 1;
    let me = env.global(0);
    if env.global_float(1) == GAME_TYPE_JAILBREAK {
        return done(env);
    }
    let name = env.vm.string(env.field(me, TARGETNAME)? as i32);
    if name != b"jail_red" && name != b"jail_blue" {
        return done(env);
    }
    if env.field_float(me, JAILDOORMODE)? != 2.0 {
        let text = env.string(2);
        env.call(0, &[text])?;
        let me = env.global(0);
        let f = env.field_float(me, SPAWNFLAGS)? as i32 | START_OPEN;
        env.set_field_float(me, SPAWNFLAGS, f as f32)?;
    }
    done(env)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A door 64 wide moving along x by its width less a lip of 8.
    #[test]
    fn moves_by_its_size_less_its_lip() {
        assert_eq!(pos2([10.0, 0.0, 0.0], [1.0, 0.0, 0.0], [64.0, 32.0, 128.0], 8.0, false), [66.0, 0.0, 0.0]);
        assert_eq!(pos2([10.0, 0.0, 0.0], [1.0, 0.0, 0.0], [64.0, 32.0, 128.0], 8.0, true), [66.0, 0.0, 0.0]);
    }

    /// Slanted: each axis on its own by default, one length in Quake 3's
    /// way.
    #[test]
    fn slanted_moves_differ_by_the_option() {
        let d = [0.6, 0.0, 0.8];
        assert_eq!(pos2([0.0; 3], d, [10.0, 0.0, 20.0], 0.0, false), [0.6 * 10.0, 0.0, 0.8 * 20.0]);
        assert_eq!(pos2([0.0; 3], d, [10.0, 0.0, 20.0], 0.0, true), [0.6 * (0.6 * 10.0 + 0.8 * 20.0), 0.0, 0.8 * (0.6 * 10.0 + 0.8 * 20.0)]);
    }
}
