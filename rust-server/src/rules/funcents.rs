//! The map's effect and special brush entities of `server/func.qc`
//! (stardust, point particles and sparks, rain and snow, ladders, water,
//! no wall jump zones, magic walls) and the generic squishing blocked
//! function. Behind `sv_rust_func_entities`.
//!
//! Compatibility kept from the QuakeC as compiled:
//! - a string test `!= ""` compares the text, `if (s)` the reference;
//! - `a || b` and `a && b` short-circuit, their truth that of a float
//!   (`-0` false, NaN true: [`Vm::truth`]);
//! - `self.count * (self.size_x / 1024)` is computed with the folded
//!   `1/1024` (`0.0009765625`), left to right.

use super::{arg, ent, float, qdiv, vec3};
use crate::vm::{Rule, RuleEnv, RuleRun, Vm};
use rexuiz_game::quakec::{add, bitand, bitor, scale, sub};

/// A void function's result: the return slot left as it is.
fn void(env: &RuleEnv) -> anyhow::Result<Option<[u32; 3]>> {
    Ok(Some([env.vm.globals[0]; 3]))
}

/// A string value as an argument.
fn s(v: u32) -> [u32; 3] {
    [v, 0, 0]
}

/// A vector argument or result.
fn vector(v: [u32; 3]) -> [f32; 3] {
    v.map(f32::from_bits)
}

/// Whether string value `a` has the text of string key `k`.
fn is(env: &RuleEnv, a: u32, k: usize) -> bool {
    env.vm.string(a as i32) == env.vm.string(env.string(k)[0] as i32)
}

/// `VM_SOLID_NOT`, `VM_SOLID_BSP`.
const SOLID_NOT: f32 = 0.0;
const SOLID_BSP: f32 = 4.0;
/// `VM_MOVETYPE_NONE`.
const MOVETYPE_NONE: f32 = 0.0;
/// `NET_CSQC_POINTPARTICLES`, `NET_CSQC_RAINSNOW`: values of the
/// `NET_CSQC_` enum.
const NET_CSQC_POINTPARTICLES: f32 = 5.0;
const NET_CSQC_RAINSNOW: f32 = 6.0;
/// `ATTN_NORM`.
const ATTN_NORM: f32 = 0.5;

/// `void() spawnfunc_func_stardust`: the stardust effect
/// (`VM_EF_STARDUST`, 2048).
pub(super) const SPAWNFUNC_FUNC_STARDUST: Rule = Rule {
    function: "spawnfunc_func_stardust",
    cvar: "sv_rust_func_entities",
    code: 0x492e29f06366716c,
    parms: &[],
    returns: 0,
    fields: &["effects"],
    globals: &["self"],
    calls: &[],
    strings: &[],
    run: RuleRun::Acts(|env, _| {
        env.set_field_float(env.global(0), 0, 2048.0)?;
        void(env)
    }),
};

/// `float(entity to, float fl) func_pointparticles_send`: a particle
/// emitter to a client (`NET_CSQC_POINTPARTICLES`): its flags (the 4 low
/// bits asked for, and set here: 0x10 an absolute count when turned on,
/// 0x20 a movement, 0x40 water level or count, 0x80 a box), then as
/// flagged its state's rate (2, 0 when off), origin (4), and its model,
/// box, effect, movement, water level, count, sound and background
/// music script (1). TRUE.
pub(super) const FUNC_POINTPARTICLES_SEND: Rule = Rule {
    function: "func_pointparticles_send",
    cvar: "sv_rust_func_entities",
    code: 0x9784d633018f5de3,
    parms: &[1, 1],
    returns: 1,
    fields: &[
        "spawnflags",
        "movedir",
        "velocity",
        "waterlevel",
        "count",
        "mins",
        "maxs",
        "state",
        "impulse",
        "origin",
        "model",
        "modelindex",
        "cnt",
        "noise",
        "atten",
        "volume",
        "bgmscript",
        "bgmscriptattack",
        "bgmscriptdecay",
        "bgmscriptsustain",
        "bgmscriptrelease",
    ],
    globals: &["self", "MSG_ENTITY"],
    calls: &["vm_WriteByte", "vm_WriteCoord", "vm_WriteShort", "vm_WriteString", "net_compress_vec"],
    strings: &["null"],
    run: RuleRun::Acts(pointparticles_send),
};

fn pointparticles_send(env: &mut RuleEnv, args: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    const SPAWNFLAGS: usize = 0;
    const MOVEDIR: usize = 1;
    const VELOCITY: usize = 2;
    const WATERLEVEL: usize = 3;
    const COUNT: usize = 4;
    const MINS: usize = 5;
    const MAXS: usize = 6;
    const STATE: usize = 7;
    const IMPULSE: usize = 8;
    const ORIGIN: usize = 9;
    const MODEL: usize = 10;
    const MODELINDEX: usize = 11;
    const CNT: usize = 12;
    const NOISE: usize = 13;
    const ATTEN: usize = 14;
    const VOLUME: usize = 15;
    const BGMSCRIPT: usize = 16;
    const ATTACK: usize = 17;
    const DECAY: usize = 18;
    const SUSTAIN: usize = 19;
    const RELEASE: usize = 20;
    const F_BYTE: usize = 0;
    const F_COORD: usize = 1;
    const F_SHORT: usize = 2;
    const F_STRING: usize = 3;
    const F_COMPRESS: usize = 4;
    let me = env.global(0);
    let msg = [env.global(1), 0, 0];
    env.call(F_BYTE, &[msg, arg(NET_CSQC_POINTPARTICLES)])?;
    let mut fl = bitand(f32::from_bits(args[1][0]), 0x0F);
    if bitand(env.field_float(me, SPAWNFLAGS)?, 2) != 0.0 {
        fl = bitor(fl, 0x10);
    }
    if env.field_vec(me, MOVEDIR)? != [0.0; 3] || env.field_vec(me, VELOCITY)? != [0.0; 3] {
        fl = bitor(fl, 0x20);
    }
    if env.field_true(me, WATERLEVEL)? || env.field_float(me, COUNT)? != 1.0 {
        fl = bitor(fl, 0x40);
    }
    if env.field_vec(me, MINS)? != [0.0; 3] || env.field_vec(me, MAXS)? != [0.0; 3] {
        fl = bitor(fl, 0x80);
    }
    env.call(F_BYTE, &[msg, arg(fl)])?;
    let coord = |env: &mut RuleEnv, x: f32| env.call(F_COORD, &[msg, arg(x)]).map(|_| ());
    if bitand(fl, 2) != 0.0 {
        let rate = if env.field_true(me, STATE)? { env.field_float(me, IMPULSE)? } else { 0.0 };
        coord(env, rate)?;
    }
    if bitand(fl, 4) != 0.0 {
        for x in env.field_vec(me, ORIGIN)? {
            coord(env, x)?;
        }
    }
    if bitand(fl, 1) != 0.0 {
        let model = env.field(me, MODEL)?;
        if !is(env, model, 0) {
            env.call(F_SHORT, &[msg, arg(env.field_float(me, MODELINDEX)?)])?;
            if bitand(fl, 0x80) != 0.0 {
                for x in env.field_vec(me, MINS)?.into_iter().chain(env.field_vec(me, MAXS)?) {
                    coord(env, x)?;
                }
            }
        } else {
            env.call(F_SHORT, &[msg, arg(0.0)])?;
            if bitand(fl, 0x80) != 0.0 {
                for x in env.field_vec(me, MAXS)? {
                    coord(env, x)?;
                }
            }
        }
        env.call(F_SHORT, &[msg, arg(env.field_float(me, CNT)?)])?;
        if bitand(fl, 0x20) != 0.0 {
            for k in [VELOCITY, MOVEDIR] {
                let packed = env.call(F_COMPRESS, &[vec3(env.field_vec(me, k)?)])?;
                env.call(F_SHORT, &[msg, [packed[0], 0, 0]])?;
            }
        }
        if bitand(fl, 0x40) != 0.0 {
            env.call(F_SHORT, &[msg, arg(env.field_float(me, WATERLEVEL)? * 16.0)])?;
            env.call(F_BYTE, &[msg, arg(env.field_float(me, COUNT)? * 16.0)])?;
        }
        env.call(F_STRING, &[msg, s(env.field(me, NOISE)?)])?;
        if !env.vm.string(env.field(me, NOISE)? as i32).is_empty() {
            env.call(F_BYTE, &[msg, arg((env.field_float(me, ATTEN)? * 64.0).floor())])?;
            env.call(F_BYTE, &[msg, arg((env.field_float(me, VOLUME)? * 255.0).floor())])?;
        }
        env.call(F_STRING, &[msg, s(env.field(me, BGMSCRIPT)?)])?;
        if !env.vm.string(env.field(me, BGMSCRIPT)? as i32).is_empty() {
            for (k, by) in [(ATTACK, 64.0), (DECAY, 64.0), (SUSTAIN, 255.0), (RELEASE, 64.0)] {
                env.call(F_BYTE, &[msg, arg((env.field_float(me, k)? * by).floor())])?;
            }
        }
    }
    Ok(float(1.0))
}

/// `void() fucn_pointparticles_use` (sic): the emitter turned on or off
/// (`state`), its rate sent again (`SendFlags` 2).
pub(super) const FUCN_POINTPARTICLES_USE: Rule = Rule {
    function: "fucn_pointparticles_use",
    cvar: "sv_rust_func_entities",
    code: 0xaa487302fa89f7b1,
    parms: &[],
    returns: 0,
    fields: &["state", "SendFlags"],
    globals: &["self"],
    calls: &[],
    strings: &[],
    run: RuleRun::Acts(|env, _| {
        let me = env.global(0);
        let on = env.field_true(me, 0)?;
        env.set_field_float(me, 0, if on { 0.0 } else { 1.0 })?;
        let flags = bitor(env.field_float(me, 1)?, 2);
        env.set_field_float(me, 1, flags)?;
        void(env)
    }),
};

/// `void() func_pointparticles_reset`: the emitter on if it starts so
/// (spawn flag 1), else off; its rate sent again.
pub(super) const FUNC_POINTPARTICLES_RESET: Rule = Rule {
    function: "func_pointparticles_reset",
    cvar: "sv_rust_func_entities",
    code: 0x453e32cbbf8840f7,
    parms: &[],
    returns: 0,
    fields: &["spawnflags", "state", "SendFlags"],
    globals: &["self"],
    calls: &[],
    strings: &[],
    run: RuleRun::Acts(|env, _| {
        let me = env.global(0);
        let on = bitand(env.field_float(me, 0)?, 1) != 0.0;
        env.set_field_float(me, 1, if on { 1.0 } else { 0.0 })?;
        let flags = bitor(env.field_float(me, 2)?, 2);
        env.set_field_float(me, 2, flags)?;
        void(env)
    }),
};

/// `void() spawnfunc_func_pointparticles`: a particle emitter: its model
/// set and sound precached if given; its defaults (music sustain 1,
/// attenuation `ATTN_NORM`, volume, count and rate 1; negative sustain
/// and attenuation made 0); without a model, its box moved to its
/// origin; its effect (`cnt`) from its name (`mdl`); sent to clients
/// ([`FUNC_POINTPARTICLES_SEND`]); turned on and off when targeted (on
/// at the start if spawn flag 1), else on; spawn flag 1 then its state;
/// its think ([`world`](super::world)'s `func_pointparticles_think`) at
/// once.
pub(super) const SPAWNFUNC_FUNC_POINTPARTICLES: Rule = Rule {
    function: "spawnfunc_func_pointparticles",
    cvar: "sv_rust_func_entities",
    code: 0xd2cb0c5851b1bc5b,
    parms: &[],
    returns: 0,
    fields: &[
        "model",
        "noise",
        "bgmscriptsustain",
        "atten",
        "volume",
        "count",
        "impulse",
        "modelindex",
        "origin",
        "mins",
        "maxs",
        "cnt",
        "mdl",
        "nottargeted",
        "targetname",
        "use",
        "reset",
        "state",
        "spawnflags",
        "think",
        "nextthink",
    ],
    globals: &["self", "time"],
    calls: &[
        "setmodel",
        "precache_sound",
        "setorigin",
        "setsize",
        "particleeffectnum",
        "net_link_entity",
        "func_pointparticles_send",
        "fucn_pointparticles_use",
        "func_pointparticles_reset",
        "func_pointparticles_think",
    ],
    strings: &[],
    run: RuleRun::Acts(spawn_pointparticles),
};

fn spawn_pointparticles(env: &mut RuleEnv, _: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    const MODEL: usize = 0;
    const NOISE: usize = 1;
    const SUSTAIN: usize = 2;
    const ATTEN: usize = 3;
    const VOLUME: usize = 4;
    const COUNT: usize = 5;
    const IMPULSE: usize = 6;
    const MODELINDEX: usize = 7;
    const ORIGIN: usize = 8;
    const MINS: usize = 9;
    const MAXS: usize = 10;
    const CNT: usize = 11;
    const MDL: usize = 12;
    const NOTTARGETED: usize = 13;
    const TARGETNAME: usize = 14;
    const USE: usize = 15;
    const RESET: usize = 16;
    const STATE: usize = 17;
    const SPAWNFLAGS: usize = 18;
    const THINK: usize = 19;
    const NEXTTHINK: usize = 20;
    const G_SELF: usize = 0;
    const G_TIME: usize = 1;
    let me = env.global(G_SELF);
    if !env.vm.string(env.field(me, MODEL)? as i32).is_empty() {
        env.call(0, &[ent(me), s(env.field(me, MODEL)?)])?;
    }
    let me = env.global(G_SELF);
    if !env.vm.string(env.field(me, NOISE)? as i32).is_empty() {
        env.call(1, &[s(env.field(me, NOISE)?)])?;
    }
    let me = env.global(G_SELF);
    if !env.field_true(me, SUSTAIN)? {
        env.set_field_float(me, SUSTAIN, 1.0)?;
    } else if env.field_float(me, SUSTAIN)? < 0.0 {
        env.set_field_float(me, SUSTAIN, 0.0)?;
    }
    if !env.field_true(me, ATTEN)? {
        env.set_field_float(me, ATTEN, ATTN_NORM)?;
    } else if env.field_float(me, ATTEN)? < 0.0 {
        env.set_field_float(me, ATTEN, 0.0)?;
    }
    for k in [VOLUME, COUNT, IMPULSE] {
        if !env.field_true(me, k)? {
            env.set_field_float(me, k, 1.0)?;
        }
    }
    if !env.field_true(me, MODELINDEX)? {
        let at = add(env.field_vec(me, ORIGIN)?, env.field_vec(me, MINS)?);
        env.call(2, &[ent(me), vec3(at)])?;
        let me = env.global(G_SELF);
        let size = sub(env.field_vec(me, MAXS)?, env.field_vec(me, MINS)?);
        env.call(3, &[ent(me), vec3([0.0; 3]), vec3(size)])?;
    }
    let me = env.global(G_SELF);
    if !env.field_true(me, CNT)? {
        let effect = env.call(4, &[s(env.field(me, MDL)?)])?[0];
        env.set_field(me, CNT, effect)?;
    }
    let me = env.global(G_SELF);
    let send = env.function(6);
    env.call(5, &[ent(me), arg(0.0), arg(0.0), [send, 0, 0]])?;
    let me = env.global(G_SELF);
    // `TARGET_IS_TARGETED`: not `nottargeted` and a `targetname`.
    let targeted = !env.field_true(me, NOTTARGETED)? && !env.vm.string(env.field(me, TARGETNAME)? as i32).is_empty();
    if targeted {
        env.set_field(me, USE, env.function(7))?;
        env.set_field(me, RESET, env.function(8))?;
        let reset = env.field(me, RESET)?;
        env.call_function(reset as usize, &[])?;
    } else {
        env.set_field_float(me, STATE, 1.0)?;
    }
    let me = env.global(G_SELF);
    let on = env.field_true(me, STATE)?;
    env.set_field_float(me, SPAWNFLAGS, if on { 1.0 } else { 0.0 })?;
    env.set_field(me, THINK, env.function(9))?;
    env.set_field(me, NEXTTHINK, env.global(G_TIME))?;
    void(env)
}

/// `void() spawnfunc_func_sparks`: a point particle emitter of sparks
/// (`TE_SPARK`): `cnt` sparks a burst (25 under 1), `wait` the chance a
/// burst (0.25 under 0.05), 10 × `wait` bursts a second, falling.
pub(super) const SPAWNFUNC_FUNC_SPARKS: Rule = Rule {
    function: "spawnfunc_func_sparks",
    cvar: "sv_rust_func_entities",
    code: 0xca22c2f5ee28b04,
    parms: &[],
    returns: 0,
    fields: &["cnt", "wait", "count", "mins", "maxs", "velocity", "mdl", "impulse"],
    globals: &["self"],
    calls: &["spawnfunc_func_pointparticles"],
    strings: &["TE_SPARK"],
    run: RuleRun::Acts(|env, _| {
        const CNT: usize = 0;
        const WAIT: usize = 1;
        let me = env.global(0);
        if env.field_float(me, CNT)? < 1.0 {
            env.set_field_float(me, CNT, 25.0)?;
        }
        // `0.05` as compiled.
        if env.field_float(me, WAIT)? < f32::from_bits(0x3d4c_cccd) {
            env.set_field_float(me, WAIT, 0.25)?;
        }
        env.set_field(me, 2, env.field(me, CNT)?)?;
        env.set_field_vec(me, 3, [0.0; 3])?;
        env.set_field_vec(me, 4, [0.0; 3])?;
        env.set_field_vec(me, 5, [0.0, 0.0, -1.0])?;
        env.set_field(me, 6, env.string(0)[0])?;
        let impulse = 10.0 * env.field_float(me, WAIT)?;
        env.set_field_float(me, 7, impulse)?;
        env.set_field_float(me, WAIT, 0.0)?;
        env.set_field_float(me, CNT, 0.0)?;
        env.call(0, &[])?;
        void(env)
    }),
};

/// `float(entity to, float sf) func_rainsnow_send`: a rain or snow area
/// to a client (`NET_CSQC_RAINSNOW`): rain or snow (`state`), its box,
/// falling velocity (`dest`, packed), count and colour. TRUE.
pub(super) const FUNC_RAINSNOW_SEND: Rule = Rule {
    function: "func_rainsnow_send",
    cvar: "sv_rust_func_entities",
    code: 0x1ec5b579901d7d7,
    parms: &[1, 1],
    returns: 1,
    fields: &["state", "origin", "mins", "maxs", "dest", "count", "cnt"],
    globals: &["self", "MSG_ENTITY"],
    calls: &["vm_WriteByte", "vm_WriteCoord", "vm_WriteShort", "net_compress_vec"],
    strings: &[],
    run: RuleRun::Acts(|env, _| {
        let me = env.global(0);
        let msg = [env.global(1), 0, 0];
        env.call(0, &[msg, arg(NET_CSQC_RAINSNOW)])?;
        env.call(0, &[msg, arg(env.field_float(me, 0)?)])?;
        let (origin, mins, maxs) = (env.field_vec(me, 1)?, env.field_vec(me, 2)?, env.field_vec(me, 3)?);
        for k in 0..3 {
            env.call(1, &[msg, arg(origin[k] + mins[k])])?;
        }
        for k in 0..3 {
            env.call(1, &[msg, arg(maxs[k] - mins[k])])?;
        }
        let packed = env.call(3, &[vec3(env.field_vec(me, 4)?)])?;
        env.call(2, &[msg, [packed[0], 0, 0]])?;
        env.call(2, &[msg, arg(env.field_float(me, 5)?)])?;
        env.call(0, &[msg, arg(env.field_float(me, 6)?)])?;
        Ok(float(1.0))
    }),
};

/// Rain (`state` 1, falling by default at `fall`) or snow (0): an
/// invisible area, its falling velocity (`dest`) from `velocity`, colour
/// (`cnt`, 12 by default), particles a second (`count`, 2000 for 1024 ×
/// 1024 by default, scaled to its size, between 1 and 65535), sent to
/// clients ([`FUNC_RAINSNOW_SEND`]).
fn spawn_rainsnow(env: &mut RuleEnv, fall: f32, state: f32) -> anyhow::Result<Option<[u32; 3]>> {
    const DEST: usize = 0;
    const VELOCITY: usize = 1;
    const ANGLES: usize = 2;
    const MOVETYPE: usize = 3;
    const SOLID: usize = 4;
    const CNT: usize = 5;
    const COUNT: usize = 6;
    const SIZE: usize = 7;
    const STATE: usize = 8;
    let me = env.global(0);
    env.set_field_vec(me, DEST, env.field_vec(me, VELOCITY)?)?;
    env.set_field_vec(me, VELOCITY, [0.0; 3])?;
    if env.field_vec(me, DEST)? == [0.0; 3] {
        env.set_field_vec(me, DEST, [0.0, 0.0, fall])?;
    }
    env.set_field_vec(me, ANGLES, [0.0; 3])?;
    env.set_field_float(me, MOVETYPE, MOVETYPE_NONE)?;
    env.set_field_float(me, SOLID, SOLID_NOT)?;
    env.call(0, &[])?;
    let me = env.global(0);
    if !env.field_true(me, CNT)? {
        env.set_field_float(me, CNT, 12.0)?;
    }
    if !env.field_true(me, COUNT)? {
        env.set_field_float(me, COUNT, 2000.0)?;
    }
    let size = env.field_vec(me, SIZE)?;
    // `0.01` and `1/1024` as compiled.
    let count = f32::from_bits(0x3c23_d70a) * env.field_float(me, COUNT)? * (size[0] * 0.000_976_562_5) * (size[1] * 0.000_976_562_5);
    env.set_field_float(me, COUNT, count)?;
    if env.field_float(me, COUNT)? < 1.0 {
        env.set_field_float(me, COUNT, 1.0)?;
    }
    if env.field_float(me, COUNT)? > 65535.0 {
        env.set_field_float(me, COUNT, 65535.0)?;
    }
    env.set_field_float(me, STATE, state)?;
    let send = env.function(2);
    env.call(1, &[ent(me), arg(0.0), arg(0.0), [send, 0, 0]])?;
    void(env)
}

/// `void() spawnfunc_func_rain`: rain falling inside the area
/// ([`spawn_rainsnow`], at `'0 0 -700'` by default).
pub(super) const SPAWNFUNC_FUNC_RAIN: Rule = Rule {
    function: "spawnfunc_func_rain",
    cvar: "sv_rust_func_entities",
    code: 0x5111cce61f50e747,
    parms: &[],
    returns: 0,
    fields: &["dest", "velocity", "angles", "movetype", "solid", "cnt", "count", "size", "state"],
    globals: &["self"],
    calls: &["model_setup", "net_link_entity", "func_rainsnow_send"],
    strings: &[],
    run: RuleRun::Acts(|env, _| spawn_rainsnow(env, -700.0, 1.0)),
};

/// `void() spawnfunc_func_snow`: snow falling inside the area
/// ([`spawn_rainsnow`], at `'0 0 -300'` by default).
pub(super) const SPAWNFUNC_FUNC_SNOW: Rule = Rule {
    function: "spawnfunc_func_snow",
    cvar: "sv_rust_func_entities",
    code: 0x44f162055df6c4d6,
    parms: &[],
    returns: 0,
    fields: &["dest", "velocity", "angles", "movetype", "solid", "cnt", "count", "size", "state"],
    globals: &["self"],
    calls: &["model_setup", "net_link_entity", "func_rainsnow_send"],
    strings: &[],
    run: RuleRun::Acts(|env, _| spawn_rainsnow(env, -300.0, 0.0)),
};

/// `void() func_ladder_touch`: a creature (`iscreature`) whose box is
/// really in the brush (`trigger_exact_hit`) on the ladder (or in the
/// water) for 0.1 s more (`ladder_time`), this one (`ladder_entity`).
pub(super) const FUNC_LADDER_TOUCH: Rule = Rule {
    function: "func_ladder_touch",
    cvar: "sv_rust_func_entities",
    code: 0xb6d46c099a8a5fec,
    parms: &[],
    returns: 0,
    fields: &["iscreature", "ladder_time", "ladder_entity"],
    globals: &["self", "other", "time"],
    calls: &["trigger_exact_hit"],
    strings: &[],
    run: RuleRun::Acts(|env, _| {
        if !env.field_true(env.global(1), 0)? {
            return void(env);
        }
        if !Vm::truth(env.call(0, &[])?[0]) {
            return void(env);
        }
        // `0.1` as compiled.
        let until = env.global_float(2) + f32::from_bits(0x3dcc_cccd);
        env.set_field_float(env.global(1), 1, until)?;
        env.set_field(env.global(1), 2, env.global(0))?;
        void(env)
    }),
};

/// A trigger's brush (`trigger_solid_brush_init`) touched by `touch`
/// (call key 1).
fn solid_brush_touched(env: &mut RuleEnv) -> anyhow::Result<Option<[u32; 3]>> {
    env.call(0, &[])?;
    let touch = env.function(1);
    env.set_field(env.global(0), 0, touch)?;
    void(env)
}

/// `void() spawnfunc_func_ladder`: a ladder brush
/// ([`FUNC_LADDER_TOUCH`]).
pub(super) const SPAWNFUNC_FUNC_LADDER: Rule = Rule {
    function: "spawnfunc_func_ladder",
    cvar: "sv_rust_func_entities",
    code: 0x2295b65d20b77e0a,
    parms: &[],
    returns: 0,
    fields: &["touch"],
    globals: &["self"],
    calls: &["trigger_solid_brush_init", "func_ladder_touch"],
    strings: &[],
    run: RuleRun::Acts(|env, _| solid_brush_touched(env)),
};

/// `void() spawnfunc_func_water`: a water brush, climbed as a ladder
/// ([`FUNC_LADDER_TOUCH`]).
pub(super) const SPAWNFUNC_FUNC_WATER: Rule = Rule {
    function: "spawnfunc_func_water",
    cvar: "sv_rust_func_entities",
    code: 0x2295b65d20b77e0a,
    parms: &[],
    returns: 0,
    fields: &["touch"],
    globals: &["self"],
    calls: &["trigger_solid_brush_init", "func_ladder_touch"],
    strings: &[],
    run: RuleRun::Acts(|env, _| solid_brush_touched(env)),
};

/// `void() func_nowalljump_touch`: a player no wall jump until the next
/// frame (`lastwj`).
pub(super) const FUNC_NOWALLJUMP_TOUCH: Rule = Rule {
    function: "func_nowalljump_touch",
    cvar: "sv_rust_func_entities",
    code: 0xecf662116b5cbeae,
    parms: &[],
    returns: 0,
    fields: &["classname", "lastwj"],
    globals: &["other", "time", "frametime"],
    calls: &[],
    strings: &["player"],
    run: RuleRun::Acts(|env, _| {
        let other = env.global(0);
        if is(env, env.field(other, 0)?, 0) {
            let until = env.global_float(1) + env.global_float(2);
            env.set_field_float(other, 1, until)?;
        }
        void(env)
    }),
};

/// `void() spawnfunc_func_nowalljump`: a brush where players cannot wall
/// jump ([`FUNC_NOWALLJUMP_TOUCH`]).
pub(super) const SPAWNFUNC_FUNC_NOWALLJUMP: Rule = Rule {
    function: "spawnfunc_func_nowalljump",
    cvar: "sv_rust_func_entities",
    code: 0x74dc9d06a7ea006f,
    parms: &[],
    returns: 0,
    fields: &["touch"],
    globals: &["self"],
    calls: &["trigger_solid_brush_init", "func_nowalljump_touch"],
    strings: &[],
    run: RuleRun::Acts(|env, _| solid_brush_touched(env)),
};

/// The magic wall's fields: keys of `alpha`, `solid`, `alpha_solid`,
/// `alpha_nonsolid`, `speed` first in each rule's list.
const ALPHA: usize = 0;
const SOLID: usize = 1;
const ALPHA_SOLID: usize = 2;
const ALPHA_NONSOLID: usize = 3;
const SPEED: usize = 4;

/// `MAGICWALL_ALPHAFIELD(e)`: the alpha the wall `e` heads to: solid
/// (`alpha_solid`) or not (`alpha_nonsolid`).
fn wall_alpha(env: &RuleEnv, e: u32) -> anyhow::Result<u32> {
    let k = if env.field_float(e, SOLID)? == SOLID_BSP { ALPHA_SOLID } else { ALPHA_NONSOLID };
    env.field(e, k)
}

/// `alpha = approach(alpha, MAGICWALL_ALPHAFIELD(self), speed *
/// frametime)` (call key `approach`, global key `frametime`).
fn wall_fade(env: &mut RuleEnv, approach: usize, frametime: usize) -> anyhow::Result<()> {
    let me = env.global(0);
    let target = wall_alpha(env, me)?;
    let step = env.field_float(me, SPEED)? * env.global_float(frametime);
    let alpha = env.call(approach, &[[env.field(me, ALPHA)?, 0, 0], [target, 0, 0], arg(step)])?[0];
    env.set_field(me, ALPHA, alpha)?;
    Ok(())
}

/// `void() func_magicwall_think_transition`: the wall fading on; then,
/// still between invisible and its solid alpha, again next frame; else
/// done (`think1`, if any).
pub(super) const FUNC_MAGICWALL_THINK_TRANSITION: Rule = Rule {
    function: "func_magicwall_think_transition",
    cvar: "sv_rust_func_entities",
    code: 0x52e53c1a540ff923,
    parms: &[],
    returns: 0,
    fields: &["alpha", "solid", "alpha_solid", "alpha_nonsolid", "speed", "nextthink", "think1"],
    globals: &["self", "frametime", "time"],
    calls: &["approach"],
    strings: &[],
    run: RuleRun::Acts(|env, _| {
        wall_fade(env, 0, 1)?;
        let me = env.global(0);
        if env.field_true(me, ALPHA)? && env.field_float(me, ALPHA)? < env.field_float(me, ALPHA_SOLID)? {
            env.set_field(me, 5, env.global(2))?;
        } else if Vm::truth(env.field(me, 6)?) {
            env.call_function(env.field(me, 6)? as usize, &[])?;
        }
        void(env)
    }),
};

/// `void(float sol, void() done) func_magicwall_start_transition`: the
/// wall solid or not (`sol`; what stands in it dropped when not); at
/// once (negative `speed`: its alpha set, `done` called) or fading
/// ([`FUNC_MAGICWALL_THINK_TRANSITION`], then `done`).
pub(super) const FUNC_MAGICWALL_START_TRANSITION: Rule = Rule {
    function: "func_magicwall_start_transition",
    cvar: "sv_rust_func_entities",
    code: 0x46b2b0477e7a9d35,
    parms: &[1, 1],
    returns: 0,
    fields: &["alpha", "solid", "alpha_solid", "alpha_nonsolid", "speed", "think", "think1", "nextthink"],
    globals: &["self", "time"],
    calls: &["entity_drop_entities", "func_magicwall_think_transition"],
    strings: &[],
    run: RuleRun::Acts(|env, args| {
        let (sol, done) = (args[0][0], args[1][0]);
        let me = env.global(0);
        env.set_field(me, SOLID, sol)?;
        if !Vm::truth(sol) {
            env.call(0, &[ent(me)])?;
        }
        let me = env.global(0);
        if env.field_float(me, SPEED)? < 0.0 {
            let alpha = wall_alpha(env, me)?;
            env.set_field(me, ALPHA, alpha)?;
            if Vm::truth(done) {
                env.call_function(done as usize, &[])?;
            }
            return void(env);
        }
        env.set_field(me, 5, env.function(1))?;
        env.set_field(me, 6, done)?;
        env.set_field(me, 7, env.global(1))?;
        void(env)
    }),
};

/// `float() func_magicwall_customize`: the wall sent while visible.
pub(super) const FUNC_MAGICWALL_CUSTOMIZE: Rule = Rule {
    function: "func_magicwall_customize",
    cvar: "sv_rust_func_entities",
    code: 0x419dcd8c97ccc263,
    parms: &[],
    returns: 1,
    fields: &["alpha"],
    globals: &["self"],
    calls: &[],
    strings: &[],
    run: RuleRun::Acts(|env, _| Ok(float(if env.field_float(env.global(0), 0)? > 0.0 { 1.0 } else { 0.0 }))),
};

/// `void() func_magicwall_think`: the wall fading to its state's alpha,
/// each frame.
pub(super) const FUNC_MAGICWALL_THINK: Rule = Rule {
    function: "func_magicwall_think",
    cvar: "sv_rust_func_entities",
    code: 0x2ecfd296d03f1634,
    parms: &[],
    returns: 0,
    fields: &["alpha", "solid", "alpha_solid", "alpha_nonsolid", "speed", "nextthink"],
    globals: &["self", "frametime", "time"],
    calls: &["approach"],
    strings: &[],
    run: RuleRun::Acts(|env, _| {
        env.set_field(env.global(0), 5, env.global(2))?;
        wall_fade(env, 0, 1)?;
        void(env)
    }),
};

/// `void() func_magicwall_reset`: the wall back to how it started
/// (`oldsolid`), its alpha set, thinking nothing.
pub(super) const FUNC_MAGICWALL_RESET: Rule = Rule {
    function: "func_magicwall_reset",
    cvar: "sv_rust_func_entities",
    code: 0x20d71fa100f61183,
    parms: &[],
    returns: 0,
    fields: &["alpha", "solid", "alpha_solid", "alpha_nonsolid", "speed", "oldsolid", "think"],
    globals: &["self"],
    calls: &["stdproc_nothing"],
    strings: &[],
    run: RuleRun::Acts(|env, _| {
        let me = env.global(0);
        env.set_field(me, SOLID, env.field(me, 5)?)?;
        let alpha = wall_alpha(env, me)?;
        env.set_field(me, ALPHA, alpha)?;
        env.set_field(me, 6, env.function(0))?;
        void(env)
    }),
};

/// `void() func_magicwall_use_toggle`: the wall turned solid or not, for
/// good; the waypoints through it linked again.
pub(super) const FUNC_MAGICWALL_USE_TOGGLE: Rule = Rule {
    function: "func_magicwall_use_toggle",
    cvar: "sv_rust_func_entities",
    code: 0x4df38d3af436df11,
    parms: &[],
    returns: 0,
    fields: &["solid", "origin"],
    globals: &["self"],
    calls: &["func_magicwall_start_transition", "waypoint_relink_door"],
    strings: &[],
    run: RuleRun::Acts(|env, _| {
        let me = env.global(0);
        let sol = if env.field_float(me, 0)? == SOLID_BSP { SOLID_NOT } else { SOLID_BSP };
        env.call(0, &[arg(sol), [0; 3]])?;
        let me = env.global(0);
        env.call(1, &[ent(me), vec3(env.field_vec(me, 1)?)])?;
        void(env)
    }),
};

/// `void() func_magicwall_think_transition_start`: the wall back to how
/// it started (`oldsolid`).
pub(super) const FUNC_MAGICWALL_THINK_TRANSITION_START: Rule = Rule {
    function: "func_magicwall_think_transition_start",
    cvar: "sv_rust_func_entities",
    code: 0xdd65f1f99eb81845,
    parms: &[],
    returns: 0,
    fields: &["oldsolid"],
    globals: &["self"],
    calls: &["func_magicwall_start_transition"],
    strings: &[],
    run: RuleRun::Acts(|env, _| {
        let old = env.field(env.global(0), 0)?;
        env.call(0, &[[old, 0, 0], [0; 3]])?;
        void(env)
    }),
};

/// `void() func_magicwall_think_transition_schedule_back`: the wall back
/// to how it started in `wait` seconds.
pub(super) const FUNC_MAGICWALL_THINK_TRANSITION_SCHEDULE_BACK: Rule = Rule {
    function: "func_magicwall_think_transition_schedule_back",
    cvar: "sv_rust_func_entities",
    code: 0x78543b545f5760b2,
    parms: &[],
    returns: 0,
    fields: &["nextthink", "wait", "think"],
    globals: &["self", "time"],
    calls: &["func_magicwall_think_transition_start"],
    strings: &[],
    run: RuleRun::Acts(|env, _| {
        let me = env.global(0);
        let at = env.global_float(1) + env.field_float(me, 1)?;
        env.set_field_float(me, 0, at)?;
        env.set_field(me, 2, env.function(0))?;
        void(env)
    }),
};

/// `void() func_magicwall_use`: the wall changed: while already changed,
/// its way back (a think other than the fading) put off by `wait`; else
/// turned the other way from how it started, back after `wait` unless
/// negative.
pub(super) const FUNC_MAGICWALL_USE: Rule = Rule {
    function: "func_magicwall_use",
    cvar: "sv_rust_func_entities",
    code: 0xf60c06692830bccc,
    parms: &[],
    returns: 0,
    fields: &["oldsolid", "solid", "think", "nextthink", "wait"],
    globals: &["self", "time"],
    calls: &["func_magicwall_think_transition", "func_magicwall_start_transition", "func_magicwall_think_transition_schedule_back"],
    strings: &[],
    run: RuleRun::Acts(|env, _| {
        let me = env.global(0);
        let old = env.field_float(me, 0)?;
        if old != env.field_float(me, 1)? {
            let think = env.field(me, 2)?;
            if Vm::truth(think) && think != env.function(0) {
                let at = env.global_float(1) + env.field_float(me, 4)?;
                env.set_field_float(me, 3, at)?;
            }
            return void(env);
        }
        let sol = if old == SOLID_BSP { SOLID_NOT } else { SOLID_BSP };
        let done = if env.field_float(me, 4)? >= 0.0 { env.function(2) } else { 0 };
        env.call(1, &[arg(sol), [done, 0, 0]])?;
        void(env)
    }),
};

/// `void() func_magicwall_touch`: a living player touching the wall
/// uses its targets.
pub(super) const FUNC_MAGICWALL_TOUCH: Rule = Rule {
    function: "func_magicwall_touch",
    cvar: "sv_rust_func_entities",
    code: 0xfbc425958f02b5e7,
    parms: &[],
    returns: 0,
    fields: &["classname", "deadflag"],
    globals: &["other", "activator"],
    calls: &["trigger_use_targets"],
    strings: &["player"],
    run: RuleRun::Acts(|env, _| {
        let other = env.global(0);
        if is(env, env.field(other, 0)?, 0) && !env.field_true(other, 1)? {
            let old = env.global(1);
            env.set_global(1, other);
            env.call(0, &[])?;
            env.set_global(1, old);
        }
        void(env)
    }),
};

/// `void() spawnfunc_func_magicwall`: a solid brush that fades out and
/// back (or in, when it starts hidden: spawn flag 4) when used, back
/// after `wait` (or `delay` without targets; 3 by default), at `speed`
/// alpha a second (1 by default; negative at once), toggled for good
/// with spawn flag 8; its alphas when solid (1 by default) and not (0).
pub(super) const SPAWNFUNC_FUNC_MAGICWALL: Rule = Rule {
    function: "spawnfunc_func_magicwall",
    cvar: "sv_rust_func_entities",
    code: 0xe562e7c76befe2af,
    parms: &[],
    returns: 0,
    fields: &[
        "alpha",
        "solid",
        "alpha_solid",
        "alpha_nonsolid",
        "speed",
        "wait",
        "target",
        "delay",
        "oldsolid",
        "spawnflags",
        "customizeentityforclient",
        "think",
        "reset",
        "use",
        "touch",
        "nextthink",
    ],
    globals: &["self", "time"],
    calls: &["model_init", "func_magicwall_customize", "func_magicwall_think", "func_magicwall_reset", "func_magicwall_use_toggle", "func_magicwall_use", "func_magicwall_touch"],
    strings: &[],
    run: RuleRun::Acts(|env, _| {
        const WAIT: usize = 5;
        const TARGET: usize = 6;
        const DELAY: usize = 7;
        const OLDSOLID: usize = 8;
        const SPAWNFLAGS: usize = 9;
        env.call(0, &[arg(SOLID_BSP)])?;
        let me = env.global(0);
        if env.field_float(me, ALPHA_SOLID)? <= 0.0 {
            env.set_field_float(me, ALPHA_SOLID, 1.0)?;
        }
        if env.field_float(me, ALPHA_NONSOLID)? < 0.0 {
            env.set_field_float(me, ALPHA_NONSOLID, 0.0)?;
        }
        if !env.field_true(me, WAIT)? && env.vm.string(env.field(me, TARGET)? as i32).is_empty() {
            env.set_field(me, WAIT, env.field(me, DELAY)?)?;
        }
        if !env.field_true(me, WAIT)? {
            env.set_field_float(me, WAIT, 3.0)?;
        }
        if !env.field_true(me, SPEED)? {
            env.set_field_float(me, SPEED, 1.0)?;
        }
        let hidden = bitand(env.field_float(me, SPAWNFLAGS)?, 4) != 0.0;
        env.set_field_float(me, OLDSOLID, if hidden { SOLID_NOT } else { SOLID_BSP })?;
        env.set_field(me, 10, env.function(1))?;
        env.set_field(me, 11, env.function(2))?;
        env.set_field(me, 12, env.function(3))?;
        let toggle = bitand(env.field_float(me, SPAWNFLAGS)?, 8) != 0.0;
        env.set_field(me, 13, env.function(if toggle { 4 } else { 5 }))?;
        env.set_field(me, 14, env.function(6))?;
        env.call_function(env.field(me, 12)? as usize, &[])?;
        let me = env.global(0);
        env.set_field(me, 15, env.global(1))?;
        void(env)
    }),
};

/// `void() func_generic_plat_blocked`: what blocks a squishing mover
/// (that takes damage): killed if dead already (10000), else hurt by
/// `dmg` every `dmgtime` (`dmgtime2`), at its centre.
pub(super) const FUNC_GENERIC_PLAT_BLOCKED: Rule = Rule {
    function: "func_generic_plat_blocked",
    cvar: "sv_rust_func_entities",
    code: 0x28cbcc4bf899869f,
    parms: &[],
    returns: 0,
    fields: &["takedamage", "deadflag", "origin", "mins", "maxs", "dmgtime2", "dmg", "dmgtime"],
    globals: &["self", "other", "time"],
    calls: &["damage"],
    strings: &[],
    run: RuleRun::Acts(|env, _| {
        /// `DAMAGE_NO`, `DEAD_NO`, `DEATH_HURTTRIGGER`.
        const DAMAGE_NO: f32 = 0.0;
        const DEAD_NO: f32 = 0.0;
        const DEATH_HURTTRIGGER: f32 = 10003.0;
        let (me, other) = (env.global(0), env.global(1));
        if env.field_float(other, 0)? == DAMAGE_NO {
            return void(env);
        }
        // `ENTITY_CENTER(other)`.
        let center = |env: &RuleEnv| -> anyhow::Result<[f32; 3]> {
            let half = scale(add(env.field_vec(other, 3)?, env.field_vec(other, 4)?), 0.5);
            Ok(add(env.field_vec(other, 2)?, half))
        };
        if env.field_float(other, 1)? != DEAD_NO {
            let at = center(env)?;
            env.call(0, &[ent(other), ent(me), ent(me), arg(10000.0), arg(DEATH_HURTTRIGGER), vec3(at), vec3([0.0; 3])])?;
        } else if env.field_float(me, 5)? < env.global_float(2) {
            let dmg = env.field_float(me, 6)?;
            let at = center(env)?;
            env.call(0, &[ent(other), ent(me), ent(me), arg(dmg), arg(DEATH_HURTTRIGGER), vec3(at), vec3([0.0; 3])])?;
            let me = env.global(0);
            let until = env.global_float(2) + env.field_float(me, 7)?;
            env.set_field_float(me, 5, until)?;
        }
        void(env)
    }),
};

/// `entity(vector fmins, vector fmaxs) func_spawn_field`: a door's
/// trigger field (`doortriggerfield`, touched by
/// `func_door_trigger_touch`), owned by it, for the same players
/// (`existsonlyfor`), the box given grown by `sv_door_trigger_field`.
pub(super) const FUNC_SPAWN_FIELD: Rule = Rule {
    function: "func_spawn_field",
    cvar: "sv_rust_func_entities",
    code: 0xcd2574801b5e429c,
    parms: &[3, 3],
    returns: 1,
    fields: &["classname", "movetype", "solid", "owner", "touch", "existsonlyfor"],
    globals: &["self"],
    calls: &["spawn", "func_door_trigger_touch", "cvar_string", "vm_stov", "setsize"],
    strings: &["doortriggerfield", "sv_door_trigger_field"],
    run: RuleRun::Acts(|env, args| {
        /// `VM_SOLID_TRIGGER`.
        const SOLID_TRIGGER: f32 = 1.0;
        let (fmins, fmaxs) = (vector(args[0]), vector(args[1]));
        let trigger = env.call(0, &[])?[0];
        env.set_field(trigger, 0, env.string(0)[0])?;
        env.set_field_float(trigger, 1, MOVETYPE_NONE)?;
        env.set_field_float(trigger, 2, SOLID_TRIGGER)?;
        env.set_field(trigger, 3, env.global(0))?;
        env.set_field(trigger, 4, env.function(1))?;
        let only = env.field(env.global(0), 5)?;
        env.set_field(trigger, 5, only)?;
        let text = env.call(2, &[env.string(1)])?;
        let v = vector(env.call(3, &[text])?);
        env.call(4, &[ent(trigger), vec3(sub(fmins, v)), vec3(add(fmaxs, v))])?;
        Ok(Some(ent(trigger)))
    }),
};

/// `float(entity e1, entity e2) func_doors_touching`: whether two door
/// parts touch (their boxes), for the same players, with the same name
/// when both have one.
pub(super) const FUNC_DOORS_TOUCHING: Rule = Rule {
    function: "func_doors_touching",
    cvar: "sv_rust_func_entities",
    code: 0x70c95a76d6debaf5,
    parms: &[1, 1],
    returns: 1,
    fields: &["absmin", "absmax", "existsonlyfor", "targetname"],
    globals: &[],
    calls: &[],
    strings: &[],
    run: RuleRun::Acts(|env, args| {
        let (e1, e2) = (args[0][0], args[1][0]);
        let (min1, max1, min2, max2) = (env.field_vec(e1, 0)?, env.field_vec(e1, 1)?, env.field_vec(e2, 0)?, env.field_vec(e2, 1)?);
        if (0..3).any(|k| min1[k] > max2[k]) || (0..3).any(|k| max1[k] < min2[k]) {
            return Ok(float(0.0));
        }
        if env.field(e1, 2)? != env.field(e2, 2)? {
            return Ok(float(0.0));
        }
        let (n1, n2) = (env.vm.string(env.field(e1, 3)? as i32), env.vm.string(env.field(e2, 3)? as i32));
        if !n1.is_empty() && !n2.is_empty() && n1 != n2 {
            return Ok(float(0.0));
        }
        Ok(float(1.0))
    }),
};

/// `void() func_door_init_startopen`: a door starting open: moved to its
/// open place (`pos2`), its two places swapped.
pub(super) const FUNC_DOOR_INIT_STARTOPEN: Rule = Rule {
    function: "func_door_init_startopen",
    cvar: "sv_rust_func_entities",
    code: 0x7af6684d2264d409,
    parms: &[],
    returns: 0,
    fields: &["pos1", "pos2", "origin"],
    globals: &["self"],
    calls: &["setorigin"],
    strings: &[],
    run: RuleRun::Acts(|env, _| {
        let me = env.global(0);
        env.call(0, &[ent(me), vec3(env.field_vec(me, 1)?)])?;
        let me = env.global(0);
        env.set_field_vec(me, 1, env.field_vec(me, 0)?)?;
        env.set_field_vec(me, 0, env.field_vec(me, 2)?)?;
        void(env)
    }),
};

/// `void() func_door_reset`: a door back closed (`pos1`), still, at the
/// bottom (`FUNC_STATE_BOTTOM`), thinking nothing.
pub(super) const FUNC_DOOR_RESET: Rule = Rule {
    function: "func_door_reset",
    cvar: "sv_rust_func_entities",
    code: 0x4f34fe57e1c173c1,
    parms: &[],
    returns: 0,
    fields: &["pos1", "velocity", "state", "think"],
    globals: &["self"],
    calls: &["setorigin", "stdproc_nothing"],
    strings: &[],
    run: RuleRun::Acts(|env, _| {
        /// `FUNC_STATE_BOTTOM`.
        const FUNC_STATE_BOTTOM: f32 = 1.0;
        let me = env.global(0);
        env.call(0, &[ent(me), vec3(env.field_vec(me, 0)?)])?;
        let me = env.global(0);
        env.set_field_vec(me, 1, [0.0; 3])?;
        env.set_field_float(me, 2, FUNC_STATE_BOTTOM)?;
        env.set_field(me, 3, env.function(1))?;
        void(env)
    }),
};

/// `float(entity e, entity who) func_door_trace_walk_skip_entity` (a
/// plugin of `plugin_chain_trace_walk_skip_entity`): a door the walk
/// traces of `who` (the bots) go through: one that opens by itself (not
/// toggled, or not relinking its waypoints), without keys or with a key
/// `who` has, not targeted. Else the next plugin's answer.
pub(super) const FUNC_DOOR_TRACE_WALK_SKIP_ENTITY: Rule = Rule {
    function: "func_door_trace_walk_skip_entity",
    cvar: "sv_rust_func_entities",
    code: 0xdee627ecf8f7a91a,
    parms: &[1, 1],
    returns: 1,
    fields: &["classname", "spawnflags", "items", "targetname", "nottargeted"],
    globals: &["trace_ent"],
    calls: &["func_door_trace_walk_skip_entity_next"],
    strings: &["door_rotating", "door"],
    run: RuleRun::Acts(|env, args| {
        /// `FUNC_DOOR_TOGGLE`, `FUNC_DOOR_NO_RELINK_WAYPOINTS`.
        const TOGGLE: i32 = 32;
        const NO_RELINK: i32 = 65536;
        let t = env.global(0);
        let class = env.field(t, 0)?;
        if is(env, class, 0) || is(env, class, 1) {
            let flags = env.field_float(t, 1)?;
            let opens = bitand(flags, TOGGLE) == 0.0 || bitand(flags, NO_RELINK) != 0.0;
            let keys = env.field_float(t, 2)?;
            let unlocked = keys == 0.0 || bitand(keys, env.field_float(args[1][0], 2)? as i32) != 0.0;
            let free = env.vm.string(env.field(t, 3)? as i32).is_empty() || env.field_true(t, 4)?;
            if opens && unlocked && free {
                return Ok(float(1.0));
            }
        }
        Ok(Some(env.call(0, &[args[0], args[1]])?))
    }),
};

/// `void() func_door_init`: once: the key door's sound precached, the
/// walk trace plugin ([`FUNC_DOOR_TRACE_WALK_SKIP_ENTITY`]) chained.
pub(super) const FUNC_DOOR_INIT: Rule = Rule {
    function: "func_door_init",
    cvar: "sv_rust_func_entities",
    code: 0x4381cd716c79fbe3,
    parms: &[],
    returns: 0,
    fields: &[],
    globals: &["func_door_init_done", "func_door_trace_walk_skip_entity_next", "plugin_chain_trace_walk_skip_entity"],
    calls: &["precache_sound", "func_door_trace_walk_skip_entity"],
    strings: &["kh/destroy.wav"],
    run: RuleRun::Acts(|env, _| {
        if Vm::truth(env.global(0)) {
            return void(env);
        }
        env.call(0, &[env.string(0)])?;
        env.set_global_float(0, 1.0);
        env.set_global(1, env.global(2));
        let skip = env.function(1);
        env.set_global(2, skip);
        void(env)
    }),
};

/// `void() func_fourier_controller_think`: a fourier mover's controller,
/// every 0.1 s: its owner's next place, its start (`destvec`) plus each
/// wave of its `netname` (frequency, phase, x, y, z), sized by `height`;
/// the owner's velocity to get there in 0.1 s.
pub(super) const FUNC_FOURIER_CONTROLLER_THINK: Rule = Rule {
    function: "func_fourier_controller_think",
    cvar: "sv_rust_func_entities",
    code: 0xa1357d51414dbb1a,
    parms: &[],
    returns: 0,
    fields: &["nextthink", "owner", "netname", "cnt", "phase", "destvec", "height", "velocity", "origin"],
    globals: &["self", "time", "v_forward"],
    calls: &["tokenize_console", "argv", "vm_stof", "makevectors"],
    strings: &[],
    run: RuleRun::Acts(|env, _| {
        const NEXTTHINK: usize = 0;
        const OWNER: usize = 1;
        // `0.1` and `1/5` as compiled.
        let tenth = f32::from_bits(0x3dcc_cccd);
        let fifth = f32::from_bits(0x3e4c_cccd);
        let me = env.global(0);
        env.set_field_float(me, NEXTTHINK, env.global_float(1) + tenth)?;
        let owner = env.field(me, OWNER)?;
        let words = f32::from_bits(env.call(0, &[s(env.field(owner, 2)?)])?[0]);
        let n = (words * fifth).floor();
        let me = env.global(0);
        let owner = env.field(me, OWNER)?;
        let t = env.field_float(me, NEXTTHINK)? * env.field_float(owner, 3)? + env.field_float(owner, 4)? * 360.0;
        let mut v = env.field_vec(env.field(env.global(0), OWNER)?, 5)?;
        // `stof(argv(k))`.
        let word = |env: &mut RuleEnv, k: f32| -> anyhow::Result<f32> {
            let text = env.call(1, &[arg(k)])?;
            Ok(f32::from_bits(env.call(2, &[s(text[0])])?[0]))
        };
        let mut i = 0.0f32;
        while i < n {
            let frequency = t * word(env, i * 5.0)?;
            let angle = frequency + word(env, i * 5.0 + 1.0)? * 360.0;
            env.call(3, &[vec3(scale([0.0, 1.0, 0.0], angle))])?;
            let x = scale([1.0, 0.0, 0.0], word(env, i * 5.0 + 2.0)?);
            let xy = add(x, scale([0.0, 1.0, 0.0], word(env, i * 5.0 + 3.0)?));
            let xyz = add(xy, scale([0.0, 0.0, 1.0], word(env, i * 5.0 + 4.0)?));
            let height = env.field_float(env.field(env.global(0), OWNER)?, 6)?;
            let wave = scale(scale(xyz, height), env.global_vec(2)[1]);
            v = add(v, wave);
            i += 1.0;
        }
        let owner = env.field(env.global(0), OWNER)?;
        let velocity = scale(sub(v, env.field_vec(owner, 8)?), 10.0);
        env.set_field_vec(owner, 7, velocity)?;
        void(env)
    }),
};

/// A mover's squishing and setup shared by `spawnfunc_func_fourier` and
/// `spawnfunc_func_vectormamamam`: its sound looped from the start (if
/// any), its squishing (`func_generic_squish_setup`, every 0.25 s by
/// default), its waves (`netname`, `"1 0 0 0 1"` by default), and its
/// brush (`func_moving_brush_init`): whether it has one. Keys: fields
/// `noise`, `dmg`, `dmgtime`, `dmgtime2`, `netname` from `fields`; calls
/// `precache_sound`, `sound_to`, `func_generic_squish_setup`,
/// `func_moving_brush_init` from `calls`; globals `self`, `time`,
/// `MSG_INIT`; strings `"1 0 0 0 1"` at `text`. `between` runs after the
/// sound (the defaults).
fn mover_setup(env: &mut RuleEnv, fields: usize, calls: usize, text: usize, between: impl FnOnce(&mut RuleEnv) -> anyhow::Result<()>) -> anyhow::Result<bool> {
    /// `CHAN_TRIGGER`, `VOL_BASE`, `ATTN_IDLE`.
    const CHAN_TRIGGER: f32 = 3.0;
    const VOL_BASE: f32 = f32::from_bits(0x3f33_3333);
    const ATTN_IDLE: f32 = 2.0;
    let (noise, dmg, dmgtime, dmgtime2, netname) = (fields, fields + 1, fields + 2, fields + 3, fields + 4);
    let me = env.global(0);
    if !env.vm.string(env.field(me, noise)? as i32).is_empty() {
        env.call(calls, &[s(env.field(me, noise)?)])?;
        let me = env.global(0);
        let sound = env.field(me, noise)?;
        env.call(calls + 1, &[[env.global(2), 0, 0], ent(me), arg(CHAN_TRIGGER), s(sound), arg(VOL_BASE), arg(ATTN_IDLE)])?;
    }
    between(env)?;
    env.call(calls + 2, &[])?;
    let me = env.global(0);
    if env.field_true(me, dmg)? && !env.field_true(me, dmgtime)? {
        env.set_field_float(me, dmgtime, 0.25)?;
    }
    env.set_field(me, dmgtime2, env.global(1))?;
    if env.vm.string(env.field(me, netname)? as i32).is_empty() {
        env.set_field(me, netname, env.string(text)[0])?;
    }
    Ok(Vm::truth(env.call(calls + 3, &[])?[0]))
}

/// The end of a waiting mover's setup: thinking nothing (until far
/// away), sent with less precision (`VM_EF_LOWPRECISION`). Keys: fields
/// `nextthink`, `ltime`, `think`, `effects` from `fields`; call
/// `stdproc_nothing` at `nothing`.
fn mover_wait(env: &mut RuleEnv, fields: usize, nothing: usize) -> anyhow::Result<()> {
    /// `VM_EF_LOWPRECISION`.
    const EF_LOWPRECISION: i32 = 4_194_304;
    let me = env.global(0);
    // `999999999` as compiled: 1e9.
    let at = env.field_float(me, fields + 1)? + 1.0e9;
    env.set_field_float(me, fields, at)?;
    env.set_field(me, fields + 2, env.function(nothing))?;
    let effects = bitor(env.field_float(me, fields + 3)?, EF_LOWPRECISION);
    env.set_field_float(me, fields + 3, effects)?;
    Ok(())
}

/// `void() spawnfunc_func_fourier`: a brush moving in added up sine
/// waves (`netname`), a cycle in `speed` seconds (4 by default), sized
/// by `height` (32): its controller
/// ([`FUNC_FOURIER_CONTROLLER_THINK`]) starts in a second.
pub(super) const SPAWNFUNC_FUNC_FOURIER: Rule = Rule {
    function: "spawnfunc_func_fourier",
    cvar: "sv_rust_func_entities",
    code: 0x7eed89d24251e3b3,
    parms: &[],
    returns: 0,
    fields: &["noise", "dmg", "dmgtime", "dmgtime2", "netname", "speed", "height", "destvec", "origin", "cnt", "classname", "owner", "nextthink", "ltime", "think", "effects"],
    globals: &["self", "time", "MSG_INIT"],
    calls: &["precache_sound", "sound_to", "func_generic_squish_setup", "func_moving_brush_init", "spawn", "func_fourier_controller_think", "stdproc_nothing"],
    strings: &["1 0 0 0 1", "func_fourier_controller"],
    run: RuleRun::Acts(|env, _| {
        let has_brush = mover_setup(env, 0, 0, 0, |env| {
            let me = env.global(0);
            if !env.field_true(me, 5)? {
                env.set_field_float(me, 5, 4.0)?;
            }
            if !env.field_true(me, 6)? {
                env.set_field_float(me, 6, 32.0)?;
            }
            env.set_field_vec(me, 7, env.field_vec(me, 8)?)?;
            let cnt = qdiv(360.0, env.field_float(me, 5)?);
            env.set_field_float(me, 9, cnt)?;
            Ok(())
        })?;
        if !has_brush {
            return void(env);
        }
        let controller = env.call(4, &[])?[0];
        env.set_field(controller, 10, env.string(1)[0])?;
        env.set_field(controller, 11, env.global(0))?;
        env.set_field_float(controller, 12, env.global_float(1) + 1.0)?;
        env.set_field(controller, 14, env.function(5))?;
        mover_wait(env, 12, 6)?;
        void(env)
    }),
};

/// The four references of a vectormamamam: `wp00`..`wp03`, their
/// normals and factors, each one's spawn flag (1, 2, 4, 8: along its
/// normal rather than across).
const MAMAMAM_REFERENCES: [(usize, usize, usize, i32); 4] = [(1, 5, 9, 1), (2, 6, 10, 2), (3, 7, 11, 4), (4, 8, 12, 8)];

/// `vector(entity o, float t) func_vectormamamam_origin`: where the
/// references of `o` put it in `t` seconds: each one's place then
/// (`origin + t * velocity`), along its normal (`targetnormal`, spawn
/// flag) or across it, times its factor, added up.
pub(super) const FUNC_VECTORMAMAMAM_ORIGIN: Rule = Rule {
    function: "func_vectormamamam_origin",
    cvar: "sv_rust_func_entities",
    code: 0xda1590548b03c7dc,
    parms: &[1, 1],
    returns: 3,
    fields: &[
        "spawnflags",
        "wp00",
        "wp01",
        "wp02",
        "wp03",
        "targetnormal",
        "target2normal",
        "target3normal",
        "target4normal",
        "targetfactor",
        "target2factor",
        "target3factor",
        "target4factor",
        "origin",
        "velocity",
    ],
    globals: &[],
    calls: &[],
    strings: &[],
    run: RuleRun::Acts(|env, args| Ok(Some(vec3(mamamam_origin(env, args[0][0], f32::from_bits(args[1][0]))?)))),
};

fn mamamam_origin(env: &RuleEnv, o: u32, t: f32) -> anyhow::Result<[f32; 3]> {
    use rexuiz_game::quakec::dot;
    let f = env.field_float(o, 0)?;
    let mut v = [0.0f32; 3];
    for (wp, normal, factor, flag) in MAMAMAM_REFERENCES {
        let e = env.field(o, wp)?;
        if e == 0 {
            continue;
        }
        let p = add(env.field_vec(e, 13)?, scale(env.field_vec(e, 14)?, t));
        let n = env.field_vec(o, normal)?;
        let k = env.field_float(o, factor)?;
        let along = scale(n, dot(p, n));
        v = add(v, if bitand(f, flag) != 0.0 { scale(along, k) } else { scale(sub(p, along), k) });
    }
    Ok(v)
}

/// `void() func_vectormamamam_controller_think`: a vectormamamam's
/// controller, every 0.1 s: its owner's velocity to reach, in 0.1 s,
/// where its references will put it.
pub(super) const FUNC_VECTORMAMAMAM_CONTROLLER_THINK: Rule = Rule {
    function: "func_vectormamamam_controller_think",
    cvar: "sv_rust_func_entities",
    code: 0x7ce45e3d5343d0d,
    parms: &[],
    returns: 0,
    fields: &["nextthink", "owner", "velocity", "destvec", "origin"],
    globals: &["self", "time"],
    calls: &["func_vectormamamam_origin"],
    strings: &[],
    run: RuleRun::Acts(|env, _| {
        let tenth = f32::from_bits(0x3dcc_cccd);
        let me = env.global(0);
        env.set_field_float(me, 0, env.global_float(1) + tenth)?;
        let owner = env.field(me, 1)?;
        let start = env.field_vec(owner, 3)?;
        let to = vector(env.call(0, &[ent(owner), arg(tenth)])?);
        let owner = env.field(env.global(0), 1)?;
        let velocity = scale(sub(add(start, to), env.field_vec(owner, 4)?), 10.0);
        env.set_field_vec(owner, 2, velocity)?;
        void(env)
    }),
};

/// `void() func_vectormamamam_findtarget`: a vectormamamam's references
/// found (`target`..`target4`); none: removed (`objerror`). Its start
/// (`destvec`) from its place, and its controller
/// ([`FUNC_VECTORMAMAMAM_CONTROLLER_THINK`]) in a second.
///
/// Compatibility: the start subtracts where the references put the
/// mover's `owner`, not the mover, as in QuakeC.
pub(super) const FUNC_VECTORMAMAMAM_FINDTARGET: Rule = Rule {
    function: "func_vectormamamam_findtarget",
    cvar: "sv_rust_func_entities",
    code: 0x44793d5f50992838,
    parms: &[],
    returns: 0,
    fields: &["target", "target2", "target3", "target4", "wp00", "wp01", "wp02", "wp03", "targetname", "destvec", "origin", "owner", "classname", "nextthink", "think"],
    globals: &["self", "time"],
    calls: &["find", "vm_objerror", "func_vectormamamam_origin", "spawn", "func_vectormamamam_controller_think"],
    strings: &["No reference entity found, so there is nothing to move. Aborting.", "func_vectormamamam_controller"],
    run: RuleRun::Acts(|env, _| {
        for k in 0..4 {
            let me = env.global(0);
            let target = env.field(me, k)?;
            if !env.vm.string(target as i32).is_empty() {
                let found = env.call(0, &[ent(0), [env.field_ofs(8), 0, 0], s(target)])?[0];
                env.set_field(env.global(0), 4 + k, found)?;
            }
        }
        let me = env.global(0);
        if (4..8).map(|k| env.field(me, k)).collect::<anyhow::Result<Vec<_>>>()?.iter().all(|&e| e == 0) {
            env.call(1, &[env.string(0)])?;
            return void(env);
        }
        let origin = env.field_vec(me, 10)?;
        let owner = env.field(me, 11)?;
        let at = vector(env.call(2, &[ent(owner), arg(0.0)])?);
        let me = env.global(0);
        env.set_field_vec(me, 9, sub(origin, at))?;
        let controller = env.call(3, &[])?[0];
        env.set_field(controller, 12, env.string(1)[0])?;
        env.set_field(controller, 11, env.global(0))?;
        env.set_field_float(controller, 13, env.global_float(1) + 1.0)?;
        env.set_field(controller, 14, env.function(4))?;
        void(env)
    }),
};

/// `void() spawnfunc_func_vectormamamam`: a brush moved by up to four
/// references (`target`..`target4`), each along or across its normal
/// (normalized), times its factor (1 by default); its references found
/// once all is spawned ([`FUNC_VECTORMAMAMAM_FINDTARGET`]).
pub(super) const SPAWNFUNC_FUNC_VECTORMAMAMAM: Rule = Rule {
    function: "spawnfunc_func_vectormamamam",
    cvar: "sv_rust_func_entities",
    code: 0x23287e89df9a35ed,
    parms: &[],
    returns: 0,
    fields: &[
        "noise",
        "dmg",
        "dmgtime",
        "dmgtime2",
        "netname",
        "targetfactor",
        "target2factor",
        "target3factor",
        "target4factor",
        "targetnormal",
        "target2normal",
        "target3normal",
        "target4normal",
        "nextthink",
        "ltime",
        "think",
        "effects",
    ],
    globals: &["self", "time", "MSG_INIT"],
    calls: &["precache_sound", "sound_to", "func_generic_squish_setup", "func_moving_brush_init", "vlen", "normalize", "stdproc_nothing", "entity_initialize", "func_vectormamamam_findtarget"],
    strings: &["1 0 0 0 1"],
    run: RuleRun::Acts(|env, _| {
        let has_brush = mover_setup(env, 0, 0, 0, |env| {
            for k in 5..9 {
                let me = env.global(0);
                if !env.field_true(me, k)? {
                    env.set_field_float(me, k, 1.0)?;
                }
            }
            for k in 9..13 {
                let me = env.global(0);
                let normal = env.field_vec(me, k)?;
                if Vm::truth(env.call(4, &[vec3(normal)])?[0]) {
                    let me = env.global(0);
                    let unit = vector(env.call(5, &[vec3(env.field_vec(me, k)?)])?);
                    env.set_field_vec(me, k, unit)?;
                }
            }
            Ok(())
        })?;
        if !has_brush {
            return void(env);
        }
        mover_wait(env, 13, 6)?;
        let me = env.global(0);
        let find = env.function(8);
        // `INITPRIO_FINDTARGET`, a value of an enum: 4.
        env.call(7, &[ent(me), [find, 0, 0], arg(4.0)])?;
        void(env)
    }),
};

/// `void() func_moveentity_think`: the entity moved (`enemy`) heading to
/// this one's place at `speed` units a second, each frame until there.
pub(super) const FUNC_MOVEENTITY_THINK: Rule = Rule {
    function: "func_moveentity_think",
    cvar: "sv_rust_func_entities",
    code: 0x2532ffdc5e309cd0,
    parms: &[],
    returns: 0,
    fields: &["enemy", "origin", "speed", "nextthink"],
    globals: &["self", "frametime", "time"],
    calls: &["approach", "setorigin"],
    strings: &[],
    run: RuleRun::Acts(|env, _| {
        let me = env.global(0);
        let mut v = env.field_vec(env.field(me, 0)?, 1)?;
        let f = env.field_float(me, 2)? * env.global_float(1);
        for k in 0..3 {
            let to = env.field_vec(env.global(0), 1)?[k];
            v[k] = f32::from_bits(env.call(0, &[arg(v[k]), arg(to), arg(f)])?[0]);
        }
        let me = env.global(0);
        env.call(1, &[ent(env.field(me, 0)?), vec3(v)])?;
        let me = env.global(0);
        if v == env.field_vec(me, 1)? {
            return void(env);
        }
        env.set_field(me, 3, env.global(2))?;
        void(env)
    }),
};

/// `void() func_moveentity_use`: the entity named by `target` moved
/// here ([`FUNC_MOVEENTITY_THINK`] at once), if found.
pub(super) const FUNC_MOVEENTITY_USE: Rule = Rule {
    function: "func_moveentity_use",
    cvar: "sv_rust_func_entities",
    code: 0x37af40c60c416eec,
    parms: &[],
    returns: 0,
    fields: &["enemy", "target", "targetname", "think"],
    globals: &["self"],
    calls: &["find"],
    strings: &[],
    run: RuleRun::Acts(|env, _| {
        let me = env.global(0);
        let found = env.call(0, &[ent(0), [env.field_ofs(2), 0, 0], s(env.field(me, 1)?)])?[0];
        env.set_field(env.global(0), 0, found)?;
        let me = env.global(0);
        if env.field(me, 0)? == 0 {
            return void(env);
        }
        env.call_function(env.field(me, 3)? as usize, &[])?;
        void(env)
    }),
};

/// `void() spawnfunc_func_moveentity`: an entity that, used, moves its
/// target here.
pub(super) const SPAWNFUNC_FUNC_MOVEENTITY: Rule = Rule {
    function: "spawnfunc_func_moveentity",
    cvar: "sv_rust_func_entities",
    code: 0x67185a5c8260ee7c,
    parms: &[],
    returns: 0,
    fields: &["use", "think"],
    globals: &["self"],
    calls: &["func_moveentity_use", "func_moveentity_think"],
    strings: &[],
    run: RuleRun::Acts(|env, _| {
        let me = env.global(0);
        env.set_field(me, 0, env.function(0))?;
        env.set_field(me, 1, env.function(1))?;
        void(env)
    }),
};

/// `void() func_timer_think`: a timer's targets used (by who started it:
/// `enemy`), again in `wait` seconds.
pub(super) const FUNC_TIMER_THINK: Rule = Rule {
    function: "func_timer_think",
    cvar: "sv_rust_func_entities",
    code: 0x21267cab34e682ae,
    parms: &[],
    returns: 0,
    fields: &["enemy", "nextthink", "wait"],
    globals: &["self", "activator", "time"],
    calls: &["trigger_use_targets"],
    strings: &[],
    run: RuleRun::Acts(|env, _| {
        let enemy = env.field(env.global(0), 0)?;
        env.set_global(1, enemy);
        env.call(0, &[])?;
        let me = env.global(0);
        let at = env.global_float(2) + env.field_float(me, 2)?;
        env.set_field_float(me, 1, at)?;
        void(env)
    }),
};

/// `void() func_timer_use`: a timer stopped if it runs, else started at
/// once ([`FUNC_TIMER_THINK`]), for the activator.
pub(super) const FUNC_TIMER_USE: Rule = Rule {
    function: "func_timer_use",
    cvar: "sv_rust_func_entities",
    code: 0x703fd5687781a273,
    parms: &[],
    returns: 0,
    fields: &["enemy", "nextthink"],
    globals: &["self", "activator"],
    calls: &["func_timer_think"],
    strings: &[],
    run: RuleRun::Acts(|env, _| {
        let me = env.global(0);
        env.set_field(me, 0, env.global(1))?;
        if env.field_true(me, 1)? {
            env.set_field_float(me, 1, 0.0)?;
            return void(env);
        }
        env.call(0, &[])?;
        void(env)
    }),
};

/// `void() func_timer_reset`: a timer stopped, or started (next tick)
/// if it starts on (spawn flag 1).
pub(super) const FUNC_TIMER_RESET: Rule = Rule {
    function: "func_timer_reset",
    cvar: "sv_rust_func_entities",
    code: 0x769c6e97ca3e909b,
    parms: &[],
    returns: 0,
    fields: &["enemy", "spawnflags", "nextthink"],
    globals: &["self", "time", "sys_ticrate"],
    calls: &[],
    strings: &[],
    run: RuleRun::Acts(|env, _| {
        let me = env.global(0);
        env.set_field(me, 0, 0)?;
        let at = if bitand(env.field_float(me, 1)?, 1) != 0.0 { env.global_float(1) + env.global_float(2) } else { 0.0 };
        env.set_field_float(me, 2, at)?;
        void(env)
    }),
};

/// `void() spawnfunc_func_timer`: a timer using its targets every `wait`
/// seconds while on (from the start with spawn flag 1); one for each
/// player when targeted.
pub(super) const SPAWNFUNC_FUNC_TIMER: Rule = Rule {
    function: "spawnfunc_func_timer",
    cvar: "sv_rust_func_entities",
    code: 0xbdcb5908f270308f,
    parms: &[],
    returns: 0,
    fields: &["think", "use", "reset", "spawnflags", "nextthink", "targetname"],
    globals: &["self", "time", "sys_ticrate", "entity_per_player_force"],
    calls: &["func_timer_think", "func_timer_use", "func_timer_reset"],
    strings: &[],
    run: RuleRun::Acts(|env, _| {
        let me = env.global(0);
        env.set_field(me, 0, env.function(0))?;
        env.set_field(me, 1, env.function(1))?;
        env.set_field(me, 2, env.function(2))?;
        if bitand(env.field_float(me, 3)?, 1) != 0.0 {
            env.set_field_float(me, 4, env.global_float(1) + env.global_float(2))?;
        }
        if !env.vm.string(env.field(me, 5)? as i32).is_empty() {
            env.set_global_float(3, 1.0);
        }
        void(env)
    }),
};
