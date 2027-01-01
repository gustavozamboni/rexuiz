//! Weight buttons (`server/func_weight_button.qc`), behind
//! `sv_rust_weight_buttons`, and fixed cameras (`server/func_camera.qc`),
//! behind `sv_rust_cameras`.
//!
//! Compatibility kept from the QuakeC as compiled:
//! - `a && b` and `a || b` short-circuit, their truth that of a float
//!   ([`Vm::truth`]);
//! - `self.model != ""` compares the texts (`NE_S`): a null string is
//!   empty;
//! - `FLAG_ONGROUND_OR_SLICK` is a global variable, read each time;
//! - a camera without a target, or whose target does not exist, calls
//!   `objerror` in the QuakeC: those cases stay with it.

use super::{arg, ent, vec3};
use crate::vm::{Rule, RuleEnv, RuleRun, Vm};
use rexuiz_game::quakec::{add, bitand, scale, sub};

/// A void function's result: the return slot left as it is.
fn void(env: &RuleEnv) -> anyhow::Result<Option<[u32; 3]>> {
    Ok(Some([env.vm.globals[0]; 3]))
}

/// `VM_MOVETYPE_WALK`, `VM_MOVETYPE_TOSS`, `VM_MOVETYPE_QCWALK`.
const MOVETYPE_WALK: f32 = 3.0;
const MOVETYPE_TOSS: f32 = 6.0;
const MOVETYPE_QCWALK: f32 = 128.0;

/// `VM_SOLID_NOT`, `VM_SOLID_BSP`.
const SOLID_NOT: f32 = 0.0;
const SOLID_BSP: f32 = 4.0;

/// `NET_CSQC_FUNC_CAMERA`: the camera's entity type on the wire.
const NET_CSQC_FUNC_CAMERA: f32 = 33.0;

/// `INITPRIO_FIRST`: a value of the `INITPRIO_` enum.
const INITPRIO_FIRST: f32 = 0.0;

/// `activator` set to the button's `pusher` while its targets are used
/// (`trigger_use_targets`), then put back.
fn use_targets(env: &mut RuleEnv, activator: usize, pusher: usize, call: usize) -> anyhow::Result<()> {
    let old = env.global(activator);
    let p = env.field(env.global(0), pusher)?;
    env.set_global(activator, p);
    env.call(call, &[])?;
    env.set_global(activator, old);
    Ok(())
}

/// Whether a movetype is one a weight button feels: `TOSS`, `QCWALK` or
/// `WALK` (checked in that order, as compiled).
fn heavy(movetype: f32) -> bool {
    movetype == MOVETYPE_TOSS || movetype == MOVETYPE_QCWALK || movetype == MOVETYPE_WALK
}

/// `void(void) func_weight_button_reset`: the button back up at once
/// (`pos1`), its think cleared, released.
pub(super) const FUNC_WEIGHT_BUTTON_RESET: Rule = Rule {
    function: "func_weight_button_reset",
    cvar: "sv_rust_weight_buttons",
    code: 0x70a9abb34a49b05a,
    parms: &[],
    returns: 0,
    fields: &["pos1", "nextthink", "think", "state"],
    globals: &["self"],
    calls: &["setorigin"],
    strings: &[],
    run: RuleRun::Acts(|env, _| {
        let me = env.global(0);
        let pos1 = env.field_vector(me, 0)?;
        env.call(0, &[ent(me), pos1])?;
        let me = env.global(0);
        env.set_field_float(me, 1, 0.0)?;
        env.set_field(me, 2, 0)?;
        env.set_field_float(me, 3, 0.0)?;
        void(env)
    }),
};

/// `void(void) func_weight_button_unpressed`: released: its targets used
/// (by its last `pusher`), then back up to `pos1` at its speed.
pub(super) const FUNC_WEIGHT_BUTTON_UNPRESSED: Rule = Rule {
    function: "func_weight_button_unpressed",
    cvar: "sv_rust_weight_buttons",
    code: 0x51fd7aa7b60ae75b,
    parms: &[],
    returns: 0,
    fields: &["state", "pusher", "pos1", "angles", "speed"],
    globals: &["self", "activator"],
    calls: &["trigger_use_targets", "func_calc_move"],
    strings: &[],
    run: RuleRun::Acts(|env, _| {
        env.set_field_float(env.global(0), 0, 0.0)?;
        use_targets(env, 1, 1, 0)?;
        let me = env.global(0);
        let (pos1, angles, speed) = (env.field_vector(me, 2)?, env.field_vector(me, 3)?, env.field(me, 4)?);
        env.call(1, &[pos1, angles, [speed, 0, 0], [0, 0, 0]])?;
        void(env)
    }),
};

/// `void(void) func_weight_button_wait`: pressed, every `sys_ticrate`:
/// still pressed while its `pusher` stands on it (on the ground or
/// sliding, on it; or a walking pusher not rising whose box, traced
/// down by twice a tick of the button's speed, meets it or overlaps it
/// from a solid start), or while another tossed or walking thing stands
/// on it (found within half its diagonal of its centre, the first one
/// becoming its `pusher`). Otherwise [`FUNC_WEIGHT_BUTTON_UNPRESSED`] at
/// its next think, its `pusher` cleared.
pub(super) const FUNC_WEIGHT_BUTTON_WAIT: Rule = Rule {
    function: "func_weight_button_wait",
    cvar: "sv_rust_weight_buttons",
    code: 0x44e5410d26e5e39a,
    parms: &[],
    returns: 0,
    fields: &["absmax", "absmin", "pusher", "flags", "groundentity", "movetype", "velocity", "origin", "mins", "maxs", "speed", "nextthink", "ltime", "think", "chain"],
    globals: &["self", "FLAG_ONGROUND_OR_SLICK", "sys_ticrate", "trace_ent", "trace_startsolid"],
    calls: &["vlen", "vm_tracebox", "findradius", "math_boxes_overlap", "func_weight_button_unpressed"],
    strings: &[],
    run: RuleRun::Acts(|env, _| {
        const ABSMAX: usize = 0;
        const ABSMIN: usize = 1;
        const PUSHER: usize = 2;
        const FLAGS: usize = 3;
        const GROUNDENTITY: usize = 4;
        const MOVETYPE: usize = 5;
        const VELOCITY: usize = 6;
        const ORIGIN: usize = 7;
        const MINS: usize = 8;
        const MAXS: usize = 9;
        const SPEED: usize = 10;
        const NEXTTHINK: usize = 11;
        const LTIME: usize = 12;
        const THINK: usize = 13;
        const CHAIN: usize = 14;
        let me = env.global(0);
        let half = scale(sub(env.field_vec(me, ABSMAX)?, env.field_vec(me, ABSMIN)?), 0.5);
        let r = env.call(0, &[vec3(half)])?;
        let mut pressed = false;
        let me = env.global(0);
        let pusher = env.field(me, PUSHER)?;
        if bitand(env.field_float(pusher, FLAGS)?, env.global_float(1) as i32) != 0.0 && env.field(pusher, GROUNDENTITY)? == me {
            pressed = true;
        }
        if !pressed && env.field_float(pusher, MOVETYPE)? == MOVETYPE_QCWALK && env.field_vec(pusher, VELOCITY)?[2] <= 0.0 {
            let origin = env.field_vec(pusher, ORIGIN)?;
            let down = scale([0.0, 0.0, 2.0], env.field_float(me, SPEED)? * env.global_float(2));
            let (mins, maxs) = (env.field_vector(pusher, MINS)?, env.field_vector(pusher, MAXS)?);
            env.call(1, &[vec3(origin), mins, maxs, vec3(sub(origin, down)), arg(0.0), ent(pusher)])?;
            let me = env.global(0);
            if env.global(3) == me {
                pressed = true;
            } else if Vm::truth(env.global(4)) {
                let pusher = env.field(me, PUSHER)?;
                let a = add(env.field_vec(me, ORIGIN)?, env.field_vec(me, MINS)?);
                let b = add(env.field_vec(me, ORIGIN)?, env.field_vec(me, MAXS)?);
                let c = add(env.field_vec(pusher, ORIGIN)?, env.field_vec(pusher, MINS)?);
                let d = add(env.field_vec(pusher, ORIGIN)?, env.field_vec(pusher, MAXS)?);
                if Vm::truth(env.call(3, &[vec3(a), vec3(b), vec3(c), vec3(d)])?[0]) {
                    pressed = true;
                }
            }
        }
        if !pressed {
            let me = env.global(0);
            let centre = add(env.field_vec(me, ORIGIN)?, scale(add(env.field_vec(me, MINS)?, env.field_vec(me, MAXS)?), 0.5));
            let mut e = env.call(2, &[vec3(centre), r])?[0];
            while e != 0 {
                if heavy(env.field_float(e, MOVETYPE)?) && bitand(env.field_float(e, FLAGS)?, env.global_float(1) as i32) != 0.0 && env.field(e, GROUNDENTITY)? == env.global(0) {
                    env.set_field(env.global(0), PUSHER, e)?;
                    pressed = true;
                    break;
                }
                e = env.field(e, CHAIN)?;
            }
        }
        let me = env.global(0);
        if !pressed {
            env.set_field(me, THINK, env.function(4))?;
            env.set_field(me, PUSHER, 0)?;
        }
        let next = env.field_float(me, LTIME)? + env.global_float(2);
        env.set_field_float(me, NEXTTHINK, next)?;
        void(env)
    }),
};

/// `void(void) func_weight_button_pressed`: pressed down: its targets
/// used (by its `pusher`), then [`FUNC_WEIGHT_BUTTON_WAIT`] every
/// `sys_ticrate`.
pub(super) const FUNC_WEIGHT_BUTTON_PRESSED: Rule = Rule {
    function: "func_weight_button_pressed",
    cvar: "sv_rust_weight_buttons",
    code: 0x31cbc7897b4217fb,
    parms: &[],
    returns: 0,
    fields: &["state", "pusher", "think", "nextthink", "ltime"],
    globals: &["self", "activator", "sys_ticrate"],
    calls: &["trigger_use_targets", "func_weight_button_wait"],
    strings: &[],
    run: RuleRun::Acts(|env, _| {
        use_targets(env, 1, 1, 0)?;
        let me = env.global(0);
        env.set_field_float(me, 0, 1.0)?;
        env.set_field(me, 2, env.function(1))?;
        let next = env.field_float(me, 4)? + env.global_float(2);
        env.set_field_float(me, 3, next)?;
        void(env)
    }),
};

/// `void(void) func_weight_button_touch`: something not rising, tossed
/// or walking, lands on the released button: it becomes its `pusher`,
/// and the button goes down to `pos2` at its speed, then
/// [`FUNC_WEIGHT_BUTTON_PRESSED`].
pub(super) const FUNC_WEIGHT_BUTTON_TOUCH: Rule = Rule {
    function: "func_weight_button_touch",
    cvar: "sv_rust_weight_buttons",
    code: 0x3a52dfdbb9c21bf0,
    parms: &[],
    returns: 0,
    fields: &["state", "velocity", "movetype", "pusher", "pos2", "angles", "speed"],
    globals: &["self", "other"],
    calls: &["func_calc_move", "func_weight_button_pressed"],
    strings: &[],
    run: RuleRun::Acts(|env, _| {
        let me = env.global(0);
        if Vm::truth(env.field(me, 0)?) {
            return void(env);
        }
        let other = env.global(1);
        if env.field_vec(other, 1)?[2] > 0.0 {
            return void(env);
        }
        if !heavy(env.field_float(other, 2)?) {
            return void(env);
        }
        env.set_field(me, 3, other)?;
        let (pos2, angles, speed) = (env.field_vector(me, 4)?, env.field_vector(me, 5)?, env.field(me, 6)?);
        env.call(0, &[pos2, angles, [speed, 0, 0], [env.function(1), 0, 0]])?;
        void(env)
    }),
};

/// `void(void) spawnfunc_func_weight_button`: a button pressed by
/// weight: its move direction, a moving brush (none if that fails),
/// touched by [`FUNC_WEIGHT_BUTTON_TOUCH`], reset by
/// [`FUNC_WEIGHT_BUTTON_RESET`]; speed 100 and lip 2 by default; then
/// its two positions.
pub(super) const SPAWNFUNC_FUNC_WEIGHT_BUTTON: Rule = Rule {
    function: "spawnfunc_func_weight_button",
    cvar: "sv_rust_weight_buttons",
    code: 0x1b0b9a5f0256f6b6,
    parms: &[],
    returns: 0,
    fields: &["touch", "reset", "speed", "lip"],
    globals: &["self"],
    calls: &["entity_movedir_setup", "func_moving_brush_init", "func_pos_setup", "func_weight_button_touch", "func_weight_button_reset"],
    strings: &[],
    run: RuleRun::Acts(|env, _| {
        env.call(0, &[])?;
        if !Vm::truth(env.call(1, &[])?[0]) {
            return void(env);
        }
        let me = env.global(0);
        env.set_field(me, 0, env.function(3))?;
        env.set_field(me, 1, env.function(4))?;
        if !Vm::truth(env.field(me, 2)?) {
            env.set_field_float(me, 2, 100.0)?;
        }
        if !Vm::truth(env.field(me, 3)?) {
            env.set_field_float(me, 3, 2.0)?;
        }
        env.call(2, &[])?;
        void(env)
    }),
};

/// `float(entity to, float sendflags) func_camera_send`: the camera to a
/// client (`NET_CSQC_FUNC_CAMERA`): its origin, model, box and scale (a
/// byte of 16ths, 1..255), then its target's origin and angles (the
/// target's `mangle` and `angles` plus its own `mangle`), its spawnflags'
/// low byte and its solid. Returns 1.
pub(super) const FUNC_CAMERA_SEND: Rule = Rule {
    function: "func_camera_send",
    cvar: "sv_rust_cameras",
    code: 0x3f2aa4e41ec9fc92,
    parms: &[1, 1],
    returns: 1,
    fields: &["origin", "modelindex", "mins", "maxs", "scale", "enemy", "mangle", "angles", "spawnflags", "solid"],
    globals: &["self", "MSG_ENTITY"],
    calls: &["vm_WriteByte", "vm_WriteCoord", "vm_WriteShort", "bound"],
    strings: &[],
    run: RuleRun::Acts(|env, _| {
        const ORIGIN: usize = 0;
        const MINS: usize = 2;
        const MAXS: usize = 3;
        const ENEMY: usize = 5;
        const MANGLE: usize = 6;
        const ANGLES: usize = 7;
        let msg = [env.global(1), 0, 0];
        env.call(0, &[msg, arg(NET_CSQC_FUNC_CAMERA)])?;
        for k in 0..3 {
            let x = env.field_vec(env.global(0), ORIGIN)?[k];
            env.call(1, &[msg, arg(x)])?;
        }
        let modelindex = env.field_float(env.global(0), 1)?;
        env.call(2, &[msg, arg(modelindex)])?;
        for field in [MINS, MAXS] {
            for k in 0..3 {
                let x = env.field_vec(env.global(0), field)?[k];
                env.call(1, &[msg, arg(x)])?;
            }
        }
        let scaled = env.field_float(env.global(0), 4)? * 16.0;
        let b = env.call(3, &[arg(1.0), arg(scaled), arg(255.0)])?;
        env.call(0, &[msg, b])?;
        for k in 0..3 {
            let enemy = env.field(env.global(0), ENEMY)?;
            let x = env.field_vec(enemy, ORIGIN)?[k];
            env.call(1, &[msg, arg(x)])?;
        }
        for k in 0..3 {
            let me = env.global(0);
            let enemy = env.field(me, ENEMY)?;
            let x = env.field_vec(enemy, MANGLE)?[k] + env.field_vec(enemy, ANGLES)?[k] + env.field_vec(me, MANGLE)?[k];
            env.call(1, &[msg, arg(x)])?;
        }
        let flags = bitand(env.field_float(env.global(0), 8)?, 255);
        env.call(0, &[msg, arg(flags)])?;
        let solid = env.field_float(env.global(0), 9)?;
        env.call(0, &[msg, arg(solid)])?;
        Ok(Some(arg(1.0)))
    }),
};

/// `void() func_camera_init`: the camera's `enemy`, the first entity
/// named by its `target`. Without a target, or with none found, the
/// QuakeC aborts the entity (left to it).
pub(super) const FUNC_CAMERA_INIT: Rule = Rule {
    function: "func_camera_init",
    cvar: "sv_rust_cameras",
    code: 0x98414b4e28e9cfc8,
    parms: &[],
    returns: 0,
    fields: &["target", "enemy", "targetname"],
    globals: &["self"],
    calls: &["find"],
    strings: &[],
    run: RuleRun::Acts(|env, _| {
        let me = env.global(0);
        let target = env.field(me, 0)?;
        if env.vm.string(target as i32).is_empty() {
            return Ok(None);
        }
        let targetname = env.field_ofs(2);
        let found = env.call(0, &[ent(0), [targetname, 0, 0], [target, 0, 0]])?[0];
        if found == 0 {
            return Ok(None);
        }
        env.set_field(env.global(0), 1, found)?;
        void(env)
    }),
};

/// `vector(vector org, vector ang) func_camera_transform`: a fixed view
/// from the camera's target: `trace_endpos` its origin, `v_forward`,
/// `v_right` and `v_up` from its angles plus its `mangle`. Returns its
/// origin.
pub(super) const FUNC_CAMERA_TRANSFORM: Rule = Rule {
    function: "func_camera_transform",
    cvar: "sv_rust_cameras",
    code: 0xc75b0068c57bacef,
    parms: &[3, 3],
    returns: 3,
    fields: &["enemy", "origin", "angles", "mangle"],
    globals: &["self", "trace_endpos"],
    calls: &["makevectors"],
    strings: &[],
    run: RuleRun::Acts(|env, _| {
        let enemy = env.field(env.global(0), 0)?;
        let origin = env.field_vec(enemy, 1)?;
        env.set_global_vec(1, origin);
        let enemy = env.field(env.global(0), 0)?;
        let angles = add(env.field_vec(enemy, 2)?, env.field_vec(enemy, 3)?);
        env.call(0, &[vec3(angles)])?;
        Ok(Some(vec3(env.global_vec(1))))
    }),
};

/// `void(void) spawnfunc_func_camera`: a fixed camera brush: its scale
/// (`modelscale`, else 1), its model if any, its box scaled, solid BSP
/// unless set (a negative solid meaning none), sent to clients by
/// [`FUNC_CAMERA_SEND`] with every flag, viewed through
/// [`FUNC_CAMERA_TRANSFORM`], its target found first of all
/// ([`FUNC_CAMERA_INIT`]); the warp zones' DLC loaded.
pub(super) const SPAWNFUNC_FUNC_CAMERA: Rule = Rule {
    function: "spawnfunc_func_camera",
    cvar: "sv_rust_cameras",
    code: 0x5feafadd258905a0,
    parms: &[],
    returns: 0,
    fields: &["scale", "modelscale", "model", "origin", "mins", "maxs", "solid", "SendEntity", "SendFlags", "camera_transform"],
    globals: &["self"],
    calls: &["precache_model", "setmodel", "setorigin", "setsize", "entity_initialize", "warpzone_dlc_load", "func_camera_send", "func_camera_transform", "func_camera_init"],
    strings: &[],
    run: RuleRun::Acts(|env, _| {
        const SCALE: usize = 0;
        const MODEL: usize = 2;
        const SOLID: usize = 6;
        let me = env.global(0);
        if !Vm::truth(env.field(me, SCALE)?) {
            let modelscale = env.field(me, 1)?;
            env.set_field(me, SCALE, modelscale)?;
        }
        if !Vm::truth(env.field(me, SCALE)?) {
            env.set_field_float(me, SCALE, 1.0)?;
        }
        let model = env.field(me, MODEL)?;
        if !env.vm.string(model as i32).is_empty() {
            env.call(0, &[[model, 0, 0]])?;
            let me = env.global(0);
            let model = env.field(me, MODEL)?;
            env.call(1, &[ent(me), [model, 0, 0]])?;
        }
        let me = env.global(0);
        let origin = env.field_vector(me, 3)?;
        env.call(2, &[ent(me), origin])?;
        let me = env.global(0);
        if Vm::truth(env.field(me, SCALE)?) {
            let mins = scale(env.field_vec(me, 4)?, env.field_float(me, SCALE)?);
            let maxs = scale(env.field_vec(me, 5)?, env.field_float(me, SCALE)?);
            env.call(3, &[ent(me), vec3(mins), vec3(maxs)])?;
        } else {
            let (mins, maxs) = (env.field_vector(me, 4)?, env.field_vector(me, 5)?);
            env.call(3, &[ent(me), mins, maxs])?;
        }
        let me = env.global(0);
        if !Vm::truth(env.field(me, SOLID)?) {
            env.set_field_float(me, SOLID, SOLID_BSP)?;
        } else if env.field_float(me, SOLID)? < 0.0 {
            env.set_field_float(me, SOLID, SOLID_NOT)?;
        }
        env.set_field(me, 7, env.function(6))?;
        env.set_field_float(me, 8, 16777215.0)?;
        env.set_field(me, 9, env.function(7))?;
        env.call(4, &[ent(me), [env.function(8), 0, 0], arg(INITPRIO_FIRST)])?;
        env.call(5, &[])?;
        void(env)
    }),
};
