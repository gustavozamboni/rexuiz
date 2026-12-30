//! Small helpers shared by every mode (`common/str.qc`, `server/net.qc`),
//! switched by `sv_rust_common_helpers`.

use super::float;
use super::ent;
use rexuiz_game::quakec::sub;
use crate::vm::{Rule, RuleEnv, RuleRun, Vm};

/// Whether string `s` is empty (`""` or null; `NE_S` compares texts).
fn is_empty(env: &RuleEnv, s: u32) -> bool {
    env.vm.string(s as i32).is_empty()
}

/// `str_zone_ifneeded` (`common/str.qc`): a lasting copy of `s`
/// (`vm_strzone`), or the constant `""` for an empty one.
pub(super) const STR_ZONE_IFNEEDED: Rule = Rule {
    function: "str_zone_ifneeded",
    cvar: "sv_rust_common_helpers",
    code: 0x095a249923e82201,
    parms: &[1],
    returns: 1,
    fields: &[],
    globals: &[],
    calls: &["vm_strzone"],
    strings: &[""],
    run: RuleRun::Acts(|env, a| {
        if !is_empty(env, a[0][0]) {
            let s = env.call(0, &[a[0]])?[0];
            return Ok(Some([s, 0, 0]));
        }
        Ok(Some(env.string(0)))
    }),
};

/// `str_unzone_ifneeded` (`common/str.qc`): `s` freed (`vm_strunzone`)
/// unless empty.
pub(super) const STR_UNZONE_IFNEEDED: Rule = Rule {
    function: "str_unzone_ifneeded",
    cvar: "sv_rust_common_helpers",
    code: 0x880c59aa4fb867e0,
    parms: &[1],
    returns: 0,
    fields: &[],
    globals: &[],
    calls: &["vm_strunzone"],
    strings: &[],
    run: RuleRun::Acts(|env, a| {
        if !is_empty(env, a[0][0]) {
            env.call(0, &[a[0]])?;
        }
        Ok(Some([env.vm.globals[0]; 3]))
    }),
};

/// `net_invert_log_length` (`server/net.qc`): the 7-bit code (0 to 127)
/// of length `x` in the logarithmic table `net_log_table`: the nearer
/// of the two entries around it (the upper one on a tie), searched by
/// halves.
pub(super) const NET_INVERT_LOG_LENGTH: Rule = Rule {
    function: "net_invert_log_length",
    cvar: "sv_rust_common_helpers",
    code: 0x4190631264d1081b,
    parms: &[1],
    returns: 1,
    fields: &[],
    globals: &["net_log_table"],
    calls: &[],
    strings: &[],
    run: RuleRun::Acts(|env, a| {
        const G_TABLE: usize = 0;
        /// The table's last entry.
        const LAST: usize = 127;
        let x = f32::from_bits(a[0][0]);
        let at = |env: &RuleEnv, i: f32| f32::from_bits(env.global_at(G_TABLE, i as usize));
        if x >= at(env, LAST as f32) {
            return Ok(float(LAST as f32));
        }
        if x <= at(env, 0.0) {
            return Ok(float(0.0));
        }
        let (mut l, mut r) = (0.0f32, LAST as f32);
        while r - l > 1.0 {
            let m = ((l + r) * 0.5).floor();
            if at(env, m) < x {
                l = m;
            } else {
                r = m;
            }
        }
        let lerr = x - at(env, l);
        let rerr = at(env, r) - x;
        Ok(float(if lerr < rerr { l } else { r }))
    }),
};

/// `cvar_ext` (`server/cvar.qc`): the value of cvar `cvarname` through
/// the server's overrides. A `g_` cvar is read, the first one set, from
/// `force__<name>` (the doubled `_` is the QuakeC's), then for each
/// profile prefix and each game prefix `rm_<profile>_<game>_<name>`
/// (with RM only) and `<profile>_<game>_<name>`, then per profile
/// `rm_<profile>_<name>` (RM) and `<profile>_<name>`, then per game
/// `<game>_<name>`, else itself. The strings are built and the cvars read
/// by the same builtins as the QuakeC (`cvar_orig`, `cvar_string_orig`).
pub(super) const CVAR_EXT: Rule = Rule {
    function: "cvar_ext",
    cvar: "sv_rust_common_helpers",
    code: 0x99326efa396f2e46,
    parms: &[1],
    returns: 1,
    fields: &[],
    globals: &["cvar_orig", "cvar_string_orig", "cvar_profile_prefix_len", "cvar_game_prefix_len", "rm_active", "cvar_profile_prefix", "cvar_game_prefix"],
    calls: &["vm_substring", "vm_strcat"],
    strings: &["g_", "force_", "_", "rm_"],
    run: RuleRun::Acts(|env, a| cvar_lookup(env, a, false)),
};

/// `string(string cvarname) cvar_string_ext` (`server/cvar.qc`): the text
/// of cvar `cvarname` through the same overrides as `cvar_ext` (the
/// first set one's text, else `cvarname`'s). Switched by
/// `sv_rust_common_helpers`.
pub(super) const CVAR_STRING_EXT: Rule = Rule {
    function: "cvar_string_ext",
    code: 0xe3eab9c3b04d237d,
    run: RuleRun::Acts(|env, a| cvar_lookup(env, a, true)),
    ..CVAR_EXT
};

/// `cvar_ext(cvarname)`, or with `string` `cvar_string_ext(cvarname)`:
/// the overrides searched in order (see [`CVAR_EXT`]); the rules share
/// their keys.
fn cvar_lookup(env: &mut RuleEnv, a: &[[u32; 3]], string: bool) -> anyhow::Result<Option<[u32; 3]>> {
    const G_ORIG: usize = 0;
    const G_STRING_ORIG: usize = 1;
    const G_PROFILES: usize = 2;
    const G_GAMES: usize = 3;
    const G_RM: usize = 4;
    const G_PROFILE: usize = 5;
    const G_GAME: usize = 6;
    const F_SUBSTRING: usize = 0;
    const F_STRCAT: usize = 1;
    let name = a[0];
    // The text of cvar `s` (`cvar_string_orig`).
    let text = |env: &mut RuleEnv, s: [u32; 3]| -> anyhow::Result<u32> {
        let f = env.global(G_STRING_ORIG) as usize;
        Ok(env.call_function(f, &[s])?[0])
    };
    // Cvar `s`'s value: its number (`cvar_orig`), or its text already
    // read (`val`) for `cvar_string_ext`.
    let value = |env: &mut RuleEnv, s: [u32; 3], val: u32| -> anyhow::Result<Option<[u32; 3]>> {
        if string {
            return Ok(Some([val, 0, 0]));
        }
        let f = env.global(G_ORIG) as usize;
        Ok(Some([env.call_function(f, &[s])?[0], 0, 0]))
    };
    // Cvar `s`'s value when it is set (its text not empty).
    let lookup = |env: &mut RuleEnv, s: [u32; 3]| -> anyhow::Result<Option<[u32; 3]>> {
        let val = text(env, s)?;
        if is_empty(env, val) { Ok(None) } else { value(env, s, val) }
    };
    // `cvarname` itself, the last resort.
    let itself = |env: &mut RuleEnv| -> anyhow::Result<Option<[u32; 3]>> {
        if string {
            return Ok(Some([text(env, name)?, 0, 0]));
        }
        let f = env.global(G_ORIG) as usize;
        Ok(Some([env.call_function(f, &[name])?[0], 0, 0]))
    };
    let head = env.call(F_SUBSTRING, &[name, super::arg(0.0), super::arg(2.0)])?[0];
    if env.vm.string(head as i32) != b"g_" {
        return itself(env);
    }
    let under = env.string(2);
    let s = env.call(F_STRCAT, &[env.string(1), under, name])?;
    if let Some(v) = lookup(env, s)? {
        return Ok(Some(v));
    }
    let profile = |env: &RuleEnv, i: f32| [env.global_at(G_PROFILE, i as usize), 0, 0];
    let game = |env: &RuleEnv, j: f32| [env.global_at(G_GAME, j as usize), 0, 0];
    let mut i = 0.0f32;
    while i < env.global_float(G_PROFILES) {
        let mut j = 0.0f32;
        while j < env.global_float(G_GAMES) {
            if env.global_true(G_RM) {
                let s = env.call(F_STRCAT, &[env.string(3), profile(env, i), under, game(env, j), under, name])?;
                if let Some(v) = lookup(env, s)? {
                    return Ok(Some(v));
                }
            }
            let s = env.call(F_STRCAT, &[profile(env, i), under, game(env, j), under, name])?;
            if let Some(v) = lookup(env, s)? {
                return Ok(Some(v));
            }
            j += 1.0;
        }
        if env.global_true(G_RM) {
            let s = env.call(F_STRCAT, &[env.string(3), profile(env, i), under, name])?;
            if let Some(v) = lookup(env, s)? {
                return Ok(Some(v));
            }
        }
        let s = env.call(F_STRCAT, &[profile(env, i), under, name])?;
        if let Some(v) = lookup(env, s)? {
            return Ok(Some(v));
        }
        i += 1.0;
    }
    let mut j = 0.0f32;
    while j < env.global_float(G_GAMES) {
        let s = env.call(F_STRCAT, &[game(env, j), under, name])?;
        if let Some(v) = lookup(env, s)? {
            return Ok(Some(v));
        }
        j += 1.0;
    }
    itself(env)
}

/// `net_compress_vec` (`server/net.qc`): vector `vec` packed in 16 bits
/// for the network: 4 bits of pitch (-90 to 90; 0 straight down or up,
/// its yaw then 31 down or 30 up), 5 of yaw, 7 of logarithmic length
/// (`net_invert_log_length`); 0 for the zero vector. The divisions by 180
/// and 360 are the compiler's multiplications by their rounded inverses.
pub(super) const NET_COMPRESS_VEC: Rule = Rule {
    function: "net_compress_vec",
    cvar: "sv_rust_common_helpers",
    code: 0xc2eb81c2f53f40fb,
    parms: &[3],
    returns: 1,
    fields: &[],
    globals: &[],
    calls: &["vlen", "vectoangles", "floor", "net_invert_log_length"],
    strings: &[],
    run: RuleRun::Acts(|env, a| {
        const F_VLEN: usize = 0;
        const F_VECTOANGLES: usize = 1;
        const F_FLOOR: usize = 2;
        const F_LOG_LENGTH: usize = 3;
        let vec = a[0];
        let call_f = |env: &mut RuleEnv, f: usize, x: [u32; 3]| -> anyhow::Result<f32> { Ok(f32::from_bits(env.call(f, &[x])?[0])) };
        if call_f(env, F_VLEN, vec)? == 0.0 {
            return Ok(float(0.0));
        }
        let ang = env.call(F_VECTOANGLES, &[vec])?.map(f32::from_bits);
        // `-x` is compiled as `0 - x`.
        let mut pitch_angle = 0.0 - ang[0];
        if pitch_angle < -90.0 {
            pitch_angle += 360.0;
        }
        // The QuakeC's check of a bogus pitch (below -90 and above 90 at
        // once) can never hold.
        let p = call_f(env, F_FLOOR, super::arg(0.5 + (pitch_angle + 90.0) * 16.0 * 0.005_555_555_7))?;
        let pitch = rexuiz_game::quakec::bitand(p, 15);
        let yaw = if pitch == 0.0 {
            if f32::from_bits(vec[2]) < 0.0 { 31.0 } else { 30.0 }
        } else {
            let y = call_f(env, F_FLOOR, super::arg(0.5 + ang[1] * 32.0 * 0.002_777_777_8))?;
            rexuiz_game::quakec::bitand(y, 31)
        };
        let length = call_f(env, F_VLEN, vec)?;
        let len = call_f(env, F_LOG_LENGTH, super::arg(length))?;
        Ok(float(pitch * 4096.0 + yaw * 128.0 + len))
    }),
};

/// `game_type_name` (`common/game_type.qc`): the short name of game type
/// `g` (`GAME_TYPE_*`, 1 to 23), "dm" for an unknown one.
pub(super) const GAME_TYPE_NAME: Rule = Rule {
    function: "game_type_name",
    cvar: "sv_rust_common_helpers",
    code: 0xcf416a32de5a8aef,
    parms: &[1],
    returns: 1,
    fields: &[],
    globals: &[],
    calls: &[],
    strings: &[
        "dm", "tdm", "dom", "ctf", "catf", "ctft", "conq", "kh", "khca", "khft", "ons", "race", "nexball", "cts", "ft", "ca", "surv", "lms", "coop", "sr", "chess",
        "jb", "single",
    ],
    run: RuleRun::Acts(|env, a| {
        // `GAME_TYPE_DEATHMATCH` (1) to `GAME_TYPE_SINGLE` (23), in the
        // enum's order, which the strings follow.
        let g = f32::from_bits(a[0][0]);
        let k = if g >= 1.0 && g <= 23.0 && g.fract() == 0.0 { g as usize - 1 } else { 0 };
        Ok(Some(env.string(k)))
    }),
};

/// `trace_toss` (`server/trace.qc`): the path entity `ent` would fly
/// (`vm_tracetoss`, ignoring `ignore`) with its velocity scaled by
/// `toss_frametime * 20` and its gravity by `toss_frametime² * 400`
/// (the engine's tracetoss steps a 0.05 s frame), both put back after.
pub(super) const TRACE_TOSS: Rule = Rule {
    function: "trace_toss",
    cvar: "sv_rust_common_helpers",
    code: 0x883028075d2810ab,
    parms: &[1, 1, 1, 1],
    returns: 0,
    fields: &["velocity", "gravity"],
    globals: &[],
    calls: &["vm_tracetoss"],
    strings: &[],
    run: RuleRun::Acts(|env, a| {
        const VELOCITY: usize = 0;
        const GRAVITY: usize = 1;
        let (e, ft) = (a[0][0], f32::from_bits(a[2][0]));
        let v0 = env.field_vector(e, VELOCITY)?;
        let g0 = env.field(e, GRAVITY)?;
        let v = rexuiz_game::quakec::scale(rexuiz_game::quakec::scale(env.field_vec(e, VELOCITY)?, ft), 20.0);
        env.set_field_vec(e, VELOCITY, v)?;
        let g = env.field_float(e, GRAVITY)? * (ft * ft * 400.0);
        env.set_field_float(e, GRAVITY, g)?;
        env.call(0, &[[e, 0, 0], a[1]])?;
        for (i, w) in v0.into_iter().enumerate() {
            env.set_field_by_ofs(e, env.field_ofs(VELOCITY) + i as u32, w)?;
        }
        env.set_field(e, GRAVITY, g0)?;
        Ok(Some([env.vm.globals[0]; 3]))
    }),
};

/// `float(float end, float thmi, float thma) trace_hits_box_1d`
/// (`server/trace.qc`): along one axis, whether a segment from 0 to `end`
/// meets `[thmi, thma]`, narrowing the part of the segment inside
/// (`trace_hits_box_a0`, `trace_hits_box_a1`, fractions of it).
pub(super) const TRACE_HITS_BOX_1D: Rule = Rule {
    function: "trace_hits_box_1d",
    cvar: "sv_rust_common_helpers",
    code: 0x716bbdc9027e2256,
    parms: &[1, 1, 1],
    returns: 1,
    fields: &[],
    globals: &["trace_hits_box_a0", "trace_hits_box_a1"],
    calls: &[],
    strings: &[],
    run: RuleRun::Acts(|env, a| {
        let [end, thmi, thma] = [a[0], a[1], a[2]].map(|x| f32::from_bits(x[0]));
        Ok(float(if hits_box_1d(env, end, thmi, thma) { 1.0 } else { 0.0 }))
    }),
};

/// [`TRACE_HITS_BOX_1D`]'s test, its globals in its slots 0 and 1
/// (`min` and `max` as the builtins, the first argument kept on ties).
fn hits_box_1d(env: &mut RuleEnv, end: f32, thmi: f32, thma: f32) -> bool {
    use rexuiz_game::quakec::{max, min};
    const G_A0: usize = 0;
    const G_A1: usize = 1;
    if end == 0.0 {
        // Still: inside unless the box is all on one side.
        return !(0.0 < thmi) && !(0.0 > thma);
    }
    let (lo, hi) = (super::qdiv(thmi, end), super::qdiv(thma, end));
    let a0 = max(&[env.global_float(G_A0), min(&[lo, hi])]);
    env.set_global_float(G_A0, a0);
    let a1 = min(&[env.global_float(G_A1), max(&[lo, hi])]);
    env.set_global_float(G_A1, a1);
    !(env.global_float(G_A0) > env.global_float(G_A1))
}

/// `float(vector start, vector end, vector thmi, vector thma)
/// trace_hits_box` (`server/trace.qc`): whether the segment `start` to
/// `end` meets the box `thmi`..`thma`, axis by axis
/// (`trace_hits_box_1d`), the part inside left in `trace_hits_box_a0`
/// and `trace_hits_box_a1`.
pub(super) const TRACE_HITS_BOX: Rule = Rule {
    function: "trace_hits_box",
    cvar: "sv_rust_common_helpers",
    code: 0x0a0eafbe4d74541c,
    parms: &[3, 3, 3, 3],
    returns: 1,
    fields: &[],
    globals: &["trace_hits_box_a0", "trace_hits_box_a1"],
    calls: &[],
    strings: &[],
    run: RuleRun::Acts(|env, a| {
        let [start, end, thmi, thma] = [a[0], a[1], a[2], a[3]].map(|v| v.map(f32::from_bits));
        let (end, thmi, thma) = (sub(end, start), sub(thmi, start), sub(thma, start));
        env.set_global_float(0, 0.0);
        env.set_global_float(1, 1.0);
        let hits = (0..3).all(|i| hits_box_1d(env, end[i], thmi[i], thma[i]));
        Ok(float(if hits { 1.0 } else { 0.0 }))
    }),
};

/// `float(vector start, vector mi, vector ma, vector end)
/// trigger_tracebox_hits_hurt` (`server/trigger.qc`): whether the box
/// `mi`..`ma` moved from `start` to `end` meets a `trigger_hurt` (the
/// chain from `trigger_hurt_first`, `trace_box_hits_box`).
pub(super) const TRIGGER_TRACEBOX_HITS_HURT: Rule = Rule {
    function: "trigger_tracebox_hits_hurt",
    cvar: "sv_rust_common_helpers",
    code: 0x5600581c8a974613,
    parms: &[3, 3, 3, 3],
    returns: 1,
    fields: &["absmin", "absmax", "trigger_hurt_next"],
    globals: &["trigger_hurt_first"],
    calls: &["trace_box_hits_box"],
    strings: &[],
    run: RuleRun::Acts(|env, a| {
        let mut th = env.global(0);
        while th != 0 {
            let (absmin, absmax) = (env.field_vector(th, 0)?, env.field_vector(th, 1)?);
            if Vm::truth(env.call(0, &[a[0], a[1], a[2], a[3], absmin, absmax])?[0]) {
                return Ok(float(1.0));
            }
            th = env.field(th, 2)?;
        }
        Ok(float(0.0))
    }),
};

/// `stdproc_remove` (`server/stdproc.qc`), a think that removes `self`,
/// after its `entremove` hook if any.
pub(super) const STDPROC_REMOVE: Rule = Rule {
    function: "stdproc_remove",
    cvar: "sv_rust_common_helpers",
    code: 0x7f7be71bc6f76632,
    parms: &[],
    returns: 0,
    fields: &["entremove"],
    globals: &["self"],
    calls: &["remove"],
    strings: &[],
    run: RuleRun::Acts(|env, _| {
        let hook = env.field(env.global(0), 0)?;
        if Vm::truth(hook) {
            env.call_function(hook as usize, &[])?;
        }
        env.call(0, &[[env.global(0), 0, 0]])?;
        Ok(Some([env.vm.globals[0]; 3]))
    }),
};

/// `float(float wpn) weapon_dummy_func` (`server/weapon/common.qc`), the
/// function of an unused weapon slot: 0.
pub(super) const WEAPON_DUMMY_FUNC: Rule = Rule {
    function: "weapon_dummy_func",
    cvar: "sv_rust_common_helpers",
    code: 0x726001cf6efcafa2,
    parms: &[1],
    returns: 1,
    fields: &[],
    globals: &[],
    calls: &[],
    strings: &[],
    run: RuleRun::Acts(|_, _| Ok(float(0.0))),
};

/// `net_link_entity(e, docull, dt, sendfunc)` (`server/net.qc`): `e` sent
/// to clients by `sendfunc` (all of it changed, `SendFlags` 0xffffff):
/// named "net_linked" without a name; without a model, given the null
/// one (keeping its size) so the engine sends it; drawn through walls
/// when `docull` is 0 (`VM_EF_NODEPTHTEST`); removed after `dt` seconds
/// if `dt` is set.
pub(super) const NET_LINK_ENTITY: Rule = Rule {
    function: "net_link_entity",
    cvar: "sv_rust_common_helpers",
    code: 0x68f5d2f4e32b761c,
    parms: &[1, 1, 1, 1],
    returns: 0,
    fields: &["classname", "modelindex", "mins", "maxs", "model", "SendEntity", "SendFlags", "nextthink", "think", "effects"],
    globals: &["time"],
    calls: &["setmodel", "setsize", "stdproc_remove"],
    strings: &["", "net_linked", "null"],
    run: RuleRun::Acts(|env, a| {
        const CLASSNAME: usize = 0;
        const MODELINDEX: usize = 1;
        const MINS: usize = 2;
        const MAXS: usize = 3;
        const MODEL: usize = 4;
        const SENDENTITY: usize = 5;
        const SENDFLAGS: usize = 6;
        const NEXTTHINK: usize = 7;
        const THINK: usize = 8;
        const EFFECTS: usize = 9;
        /// All of an entity changed; `VM_EF_NODEPTHTEST`.
        const ALL: f32 = 16777215.0;
        const EF_NODEPTHTEST: i32 = 8192;
        let (e, docull, dt) = (a[0][0], f32::from_bits(a[1][0]), f32::from_bits(a[2][0]));
        if env.field_is(e, CLASSNAME, b"")? {
            env.set_field(e, CLASSNAME, env.string(1)[0])?;
        }
        if env.field_float(e, MODELINDEX)? == 0.0 {
            let (mins, maxs) = (env.field_vector(e, MINS)?, env.field_vector(e, MAXS)?);
            env.call(0, &[ent(e), env.string(2)])?;
            env.call(1, &[ent(e), mins, maxs])?;
        } else if env.field_is(e, MODEL, b"")? {
            env.set_field(e, MODEL, env.string(2)[0])?;
        }
        env.set_field(e, SENDENTITY, a[3][0])?;
        env.set_field_float(e, SENDFLAGS, ALL)?;
        if !Vm::truth(docull.to_bits()) {
            let effects = rexuiz_game::quakec::bitor(env.field_float(e, EFFECTS)?, EF_NODEPTHTEST);
            env.set_field_float(e, EFFECTS, effects)?;
        }
        if Vm::truth(dt.to_bits()) {
            env.set_field_float(e, NEXTTHINK, env.global_float(0) + dt)?;
            let remove = env.function(2);
            env.set_field(e, THINK, remove)?;
        }
        Ok(Some([env.vm.globals[0]; 3]))
    }),
};

/// `string(string s) str_car` (`common/str.qc`): the first word of `s`,
/// leading spaces skipped (one at a time, the QuakeC's recursion compiled
/// to a loop); `s` itself without a space.
pub(super) const STR_CAR: Rule = Rule {
    function: "str_car",
    cvar: "sv_rust_common_helpers",
    code: 0xbcf1182252241a76,
    parms: &[1],
    returns: 1,
    fields: &[],
    globals: &[],
    calls: &["vm_strstrofs", "vm_substring"],
    strings: &[" "],
    run: RuleRun::Acts(|env, a| {
        let mut s = a[0];
        loop {
            let o = f32::from_bits(env.call(0, &[s, env.string(0), super::arg(0.0)])?[0]);
            if o < 0.0 {
                return Ok(Some(s));
            }
            if o < 1.0 {
                s = [env.call(1, &[s, super::arg(1.0), super::arg(-1.0)])?[0], 0, 0];
                continue;
            }
            return Ok(Some([env.call(1, &[s, super::arg(0.0), super::arg(o)])?[0], 0, 0]));
        }
    }),
};

/// `projectile_set_size(e, csqcid)` (`client-server/projectile.qc`): `e`
/// sized for its projectile type, from the packed `sizes` of its
/// `projectile_info` (bits 0-5 the half width, 6-11 the bottom and 12-17
/// the top, each above 32 meaning 64 less, the top only when the bottom
/// is). Switched by `sv_rust_projectile`.
pub(super) const PROJECTILE_SET_SIZE: Rule = Rule {
    function: "projectile_set_size",
    cvar: "sv_rust_projectile",
    code: 0xae9faaf67faa8313,
    parms: &[1, 1],
    returns: 0,
    fields: &[],
    globals: &[],
    calls: &["projectile_info_sizes##GET", "setsize"],
    strings: &[],
    run: RuleRun::Acts(|env, a| {
        use rexuiz_game::quakec::bitand;
        let f = f32::from_bits(env.call(0, &[super::arg(f32::from_bits(a[1][0]) - 1.0)])?[0]);
        let half = bitand(f, 0x3F);
        let mut bottom = bitand(f, 0xFC0) * 0.015625;
        let mut top = bitand(f, 0x3F000) * 0.000_244_140_63;
        if bottom > 32.0 {
            bottom -= 64.0;
            if top > 32.0 {
                top -= 64.0;
            }
        }
        let mins = [0.0 - half, 0.0 - half, bottom];
        env.call(1, &[a[0], super::vec3(mins), super::vec3([half, half, top])])?;
        Ok(Some([env.vm.globals[0]; 3]))
    }),
};

/// `teleport_origin_set(e, v, t)` (`server/teleport.qc`): `e` put at `v`
/// and kept there (`oldorigin`), its past wiped for antilag, the modes
/// told, its movement marked as teleported for `t` seconds
/// (`physics_mark_as_teleported`), the teleport bit flipped for clients,
/// a projectile's and the bots' tracking updated. Switched by
/// `sv_rust_teleport`.
pub(super) const TELEPORT_ORIGIN_SET: Rule = Rule {
    function: "teleport_origin_set",
    cvar: "sv_rust_teleport",
    code: 0xcbee8e813843fca1,
    parms: &[1, 3, 1],
    returns: 0,
    fields: &["oldorigin", "origin"],
    globals: &[],
    calls: &["setorigin", "antilag_teleported", "plugin_chain_teleport_origin_set", "physics_mark_as_teleported", "teleport_bit_set", "projectile_update_after_teleport", "navigation_teleported"],
    strings: &[],
    run: RuleRun::Acts(|env, a| {
        let e = a[0];
        env.call(0, &[e, a[1]])?;
        let origin = env.field_vec(e[0], 1)?;
        env.set_field_vec(e[0], 0, origin)?;
        env.call(1, &[e])?;
        env.call(2, &[e])?;
        env.call(3, &[e, a[2]])?;
        env.call(4, &[e])?;
        env.call(5, &[e])?;
        env.call(6, &[e])?;
        Ok(Some([env.vm.globals[0]; 3]))
    }),
};

/// The real clients after `e` (`CLIENT_FOR_EACH_REAL`: among the first
/// `client_max_count` entities, `FL_CLIENT` and `clienttype` real), 0 at
/// the end. `flags` is the rule's field key; `nextent`,
/// `vm_num_for_edict` and `clienttype` its calls; `client_max_count` its
/// global.
pub(super) fn next_real_client(env: &mut RuleEnv, mut e: u32, flags: usize, (f_nextent, f_num, f_clienttype): (usize, usize, usize), g_max: usize) -> anyhow::Result<u32> {
    /// `FL_CLIENT`, `VM_CLIENTTYPE_REAL`.
    const FL_CLIENT: i32 = 8;
    const CLIENTTYPE_REAL: f32 = 1.0;
    loop {
        e = env.call(f_nextent, &[ent(e)])?[0];
        if !Vm::truth(e) || !(f32::from_bits(env.call(f_num, &[ent(e)])?[0]) <= env.global_float(g_max)) {
            return Ok(0);
        }
        if rexuiz_game::quakec::bitand(env.field_float(e, flags)?, FL_CLIENT) != 0.0 && f32::from_bits(env.call(f_clienttype, &[ent(e)])?[0]) == CLIENTTYPE_REAL {
            return Ok(e);
        }
    }
}

/// `print_to_spec(cl, type, s, arg1, arg2, arg3)` (`server/print.qc`): a
/// message to a player's real spectators (watching it, not itself) and,
/// when real, to it (`print_to`).
pub(super) const PRINT_TO_SPEC: Rule = Rule {
    function: "print_to_spec",
    cvar: "sv_rust_common_helpers",
    code: 0x2f2f5bc3152b35ec,
    parms: &[1, 1, 1, 1, 1, 1],
    returns: 0,
    fields: &["classname", "flags", "clientcamera"],
    globals: &["client_max_count"],
    calls: &["nextent", "vm_num_for_edict", "clienttype", "print_to"],
    strings: &[],
    run: RuleRun::Acts(|env, a| {
        const CLASSNAME: usize = 0;
        const FLAGS: usize = 1;
        const CLIENTCAMERA: usize = 2;
        const F_CLIENTTYPE: usize = 2;
        const F_PRINT_TO: usize = 3;
        let cl = a[0][0];
        let message = |e: u32| [ent(e), a[1], a[2], a[3], a[4], a[5]];
        if env.field_is(cl, CLASSNAME, b"player")? {
            let mut spec = 0;
            loop {
                spec = next_real_client(env, spec, FLAGS, (0, 1, F_CLIENTTYPE), 0)?;
                if spec == 0 {
                    break;
                }
                if env.field(spec, CLIENTCAMERA)? == cl && spec != cl {
                    env.call(F_PRINT_TO, &message(spec))?;
                }
            }
        }
        if f32::from_bits(env.call(F_CLIENTTYPE, &[ent(cl)])?[0]) == 1.0 {
            env.call(F_PRINT_TO, &message(cl))?;
        }
        Ok(Some([env.vm.globals[0]; 3]))
    }),
};

/// `print_all(type, s, arg1, arg2, arg3)` (`server/print.qc`): a message
/// to every real client (`print_to`), and on a dedicated server to the
/// console (`print_text_prepare`); a chat message (`PRINT_CHAT`) passed to
/// the modes too (`plugin_chain_PublicPlayerChat`).
pub(super) const PRINT_ALL: Rule = Rule {
    function: "print_all",
    cvar: "sv_rust_common_helpers",
    code: 0x304046cd46aa65b6,
    parms: &[1, 1, 1, 1, 1],
    returns: 0,
    fields: &["flags"],
    globals: &["client_max_count", "world_dedicated"],
    calls: &["nextent", "vm_num_for_edict", "clienttype", "print_to", "print_text_prepare", "vm_strcat", "print", "plugin_chain_PublicPlayerChat"],
    strings: &["\n"],
    run: RuleRun::Acts(|env, a| {
        const G_DEDICATED: usize = 1;
        /// `PRINT_CHAT`, a constant the program folds.
        const PRINT_CHAT: f32 = 2.0;
        const F_PRINT_TO: usize = 3;
        const F_PREPARE: usize = 4;
        const F_STRCAT: usize = 5;
        const F_PRINT: usize = 6;
        const F_PUBLIC_CHAT: usize = 7;
        let mut e = 0;
        loop {
            e = next_real_client(env, e, 0, (0, 1, 2), 0)?;
            if e == 0 {
                break;
            }
            env.call(F_PRINT_TO, &[ent(e), a[0], a[1], a[2], a[3], a[4]])?;
        }
        if env.global_true(G_DEDICATED) {
            let text = env.call(F_PREPARE, &[a[1], a[2], a[3], a[4]])?;
            let s = env.call(F_STRCAT, &[text, env.string(0)])?;
            env.call(F_PRINT, &[s])?;
            if f32::from_bits(a[0][0]) == PRINT_CHAT {
                env.call(F_PUBLIC_CHAT, &[ent(0), s])?;
            }
        }
        Ok(Some([env.vm.globals[0]; 3]))
    }),
};

/// `string(string s) str_cdr` (`common/str.qc`): `s` after its first
/// word (leading spaces skipped one at a time, the recursion compiled to
/// a loop); none (`NULL`) without a space.
pub(super) const STR_CDR: Rule = Rule {
    function: "str_cdr",
    cvar: "sv_rust_common_helpers",
    code: 0x4dd7b245f9764727,
    parms: &[1],
    returns: 1,
    fields: &[],
    globals: &[],
    calls: &["vm_strstrofs", "vm_substring"],
    strings: &[" "],
    run: RuleRun::Acts(|env, a| {
        let mut s = a[0];
        loop {
            let o = f32::from_bits(env.call(0, &[s, env.string(0), super::arg(0.0)])?[0]);
            if o < 0.0 {
                return Ok(Some([0; 3]));
            }
            if o < 1.0 {
                s = [env.call(1, &[s, super::arg(1.0), super::arg(-1.0)])?[0], 0, 0];
                continue;
            }
            return Ok(Some([env.call(1, &[s, super::arg(o + 1.0), super::arg(-1.0)])?[0], 0, 0]));
        }
    }),
};

/// `random_selection_init` (`server/random.qc`): a new weighted draw,
/// nothing chosen yet (best priority -1).
pub(super) const RANDOM_SELECTION_INIT: Rule = Rule {
    function: "random_selection_init",
    cvar: "sv_rust_common_helpers",
    code: 0xd481588755519ee3,
    parms: &[],
    returns: 0,
    fields: &[],
    globals: &["random_selection_totalweight", "random_selection_chosen_ent", "random_selection_chosen_float", "random_selection_chosen_string", "random_selection_best_priority"],
    calls: &[],
    strings: &[],
    run: RuleRun::Acts(|env, _| {
        env.set_global_float(0, 0.0);
        env.set_global(1, 0);
        env.set_global_float(2, 0.0);
        env.set_global(3, 0);
        env.set_global_float(4, -1.0);
        Ok(Some([env.vm.globals[0]; 3]))
    }),
};

/// `random_selection_add(e, f, s, weight, priority)`
/// (`server/random.qc`): a candidate of the draw: a higher priority
/// replaces everything; the same one is chosen with chance `weight` over
/// the total weight so far (one `random()`).
pub(super) const RANDOM_SELECTION_ADD: Rule = Rule {
    function: "random_selection_add",
    cvar: "sv_rust_common_helpers",
    code: 0x5bf6f9f139e8ce58,
    parms: &[1, 1, 1, 1, 1],
    returns: 0,
    fields: &[],
    globals: &["random_selection_totalweight", "random_selection_chosen_ent", "random_selection_chosen_float", "random_selection_chosen_string", "random_selection_best_priority"],
    calls: &["random"],
    strings: &[],
    run: RuleRun::Acts(|env, a| {
        const G_TOTAL: usize = 0;
        const G_ENT: usize = 1;
        const G_FLOAT: usize = 2;
        const G_STRING: usize = 3;
        const G_BEST: usize = 4;
        let (weight, priority) = (f32::from_bits(a[3][0]), f32::from_bits(a[4][0]));
        let choose = |env: &mut RuleEnv| {
            env.set_global(G_ENT, a[0][0]);
            env.set_global(G_FLOAT, a[1][0]);
            env.set_global(G_STRING, a[2][0]);
        };
        if priority > env.global_float(G_BEST) {
            env.set_global_float(G_BEST, priority);
            choose(env);
            env.set_global_float(G_TOTAL, weight);
        } else if priority == env.global_float(G_BEST) {
            env.set_global_float(G_TOTAL, env.global_float(G_TOTAL) + weight);
            let r = f32::from_bits(env.call(0, &[])?[0]);
            if r * env.global_float(G_TOTAL) <= weight {
                choose(env);
            }
        }
        Ok(Some([env.vm.globals[0]; 3]))
    }),
};

/// `entity_fade_setup(ent, when, fadetime)` (`server/entity.qc`): `ent`
/// fades out over `fadetime` seconds from `when` (`entity_fade_think`).
pub(super) const ENTITY_FADE_SETUP: Rule = Rule {
    function: "entity_fade_setup",
    cvar: "sv_rust_common_helpers",
    code: 0x7ff812daf08fce2b,
    parms: &[1, 1, 1],
    returns: 0,
    fields: &["fade_rate", "fade_time", "think", "nextthink"],
    globals: &[],
    calls: &["entity_fade_think"],
    strings: &[],
    run: RuleRun::Acts(|env, a| {
        let e = a[0][0];
        env.set_field_float(e, 0, super::qdiv(1.0, f32::from_bits(a[2][0])))?;
        env.set_field(e, 1, a[1][0])?;
        let think = env.function(0);
        env.set_field(e, 2, think)?;
        env.set_field(e, 3, a[1][0])?;
        Ok(Some([env.vm.globals[0]; 3]))
    }),
};

/// `teleport_bit_set(e)` (`server/teleport.qc`): `e`'s teleport bit
/// (`VM_EF_TELEPORT_BIT`) flipped, at most once a frame, so clients do
/// not interpolate its jump. Switched by `sv_rust_teleport`.
pub(super) const TELEPORT_BIT_SET: Rule = Rule {
    function: "teleport_bit_set",
    cvar: "sv_rust_teleport",
    code: 0xe46ce2e4a6109861,
    parms: &[1],
    returns: 0,
    fields: &["teleport_bit_time", "effects"],
    globals: &["time"],
    calls: &[],
    strings: &[],
    run: RuleRun::Acts(|env, a| {
        /// `VM_EF_TELEPORT_BIT`.
        const TELEPORT_BIT: f32 = 2097152.0;
        let e = a[0][0];
        if env.field_float(e, 0)? < env.global_float(0) {
            // `BITXOR_ASSIGN`: `f + (bit - 2 * (f & bit))`.
            let f = env.field_float(e, 1)?;
            let flipped = f + (TELEPORT_BIT - 2.0 * rexuiz_game::quakec::bitand(f, TELEPORT_BIT as i32));
            env.set_field_float(e, 1, flipped)?;
            env.set_field_float(e, 0, env.global_float(0))?;
        }
        Ok(Some([env.vm.globals[0]; 3]))
    }),
};

/// `portal_clear_all(own)` and `portal_clear_all_later(own)`
/// (`server/portal.qc`), through `portal_clear_all_portals_only` and
/// `portal_clear_all_later_portals_only`: `own`'s in and out portals
/// removed (`portal_remove`), now or at the next frame
/// (`portal_remove_later`). Switched by `sv_rust_portal`.
pub(super) const PORTAL_CLEAR_ALL: Rule = Rule {
    function: "portal_clear_all",
    cvar: "sv_rust_portal",
    code: 0x34259798a186b3dd,
    parms: &[1],
    returns: 0,
    fields: &[],
    globals: &[],
    calls: &["portal_clear_all_portals_only"],
    strings: &[],
    run: RuleRun::Acts(|env, a| {
        env.call(0, &[a[0]])?;
        Ok(Some([env.vm.globals[0]; 3]))
    }),
};

/// See [`PORTAL_CLEAR_ALL`].
pub(super) const PORTAL_CLEAR_ALL_LATER: Rule = Rule {
    function: "portal_clear_all_later",
    code: 0xd7b2b25bc773a0b0,
    calls: &["portal_clear_all_later_portals_only"],
    ..PORTAL_CLEAR_ALL
};

/// See [`PORTAL_CLEAR_ALL`].
pub(super) const PORTAL_CLEAR_ALL_PORTALS_ONLY: Rule = Rule {
    function: "portal_clear_all_portals_only",
    cvar: "sv_rust_portal",
    code: 0x93c5825e595a73ec,
    parms: &[1],
    returns: 0,
    fields: &["portal_in", "portal_out"],
    globals: &[],
    calls: &["portal_remove"],
    strings: &[],
    run: RuleRun::Acts(|env, a| {
        for field in [0, 1] {
            let portal = env.field(a[0][0], field)?;
            if portal != 0 {
                env.call(0, &[ent(portal), super::arg(0.0)])?;
            }
        }
        Ok(Some([env.vm.globals[0]; 3]))
    }),
};

/// See [`PORTAL_CLEAR_ALL`].
pub(super) const PORTAL_CLEAR_ALL_LATER_PORTALS_ONLY: Rule = Rule {
    function: "portal_clear_all_later_portals_only",
    code: 0x193a6b4e6ab88e92,
    calls: &["portal_remove_later"],
    ..PORTAL_CLEAR_ALL_PORTALS_ONLY
};

/// `stat_frag_add(p1, p2, deathtype)` (`server/stat.qc`): a frag kept in
/// the statistics database (`frags/<count>` = the two players' indexes,
/// -1 for none), when it is open and both have an id. Switched by
/// `sv_rust_score_helpers`.
pub(super) const STAT_FRAG_ADD: Rule = Rule {
    function: "stat_frag_add",
    cvar: "sv_rust_score_helpers",
    code: 0xdd9df5df0af14df7,
    parms: &[1, 1, 1],
    returns: 0,
    fields: &["clid"],
    globals: &["stat_db", "stat_frags_count"],
    calls: &["stat_player_index_by_id", "vm_ftos", "vm_strcat", "db_put"],
    strings: &["frags/", " "],
    run: RuleRun::Acts(|env, a| {
        const G_DB: usize = 0;
        const G_COUNT: usize = 1;
        let done = |env: &RuleEnv| Ok(Some([env.vm.globals[0]; 3]));
        if env.global_float(G_DB) < 0.0 {
            return done(env);
        }
        let mut index = [[0u32; 3]; 2];
        for (i, p) in [a[0][0], a[1][0]].into_iter().enumerate() {
            index[i] = if p != 0 {
                if env.field_is(p, 0, b"")? {
                    return done(env);
                }
                let id = [env.field(p, 0)?, 0, 0];
                [env.call(0, &[id])?[0], 0, 0]
            } else {
                super::arg(-1.0)
            };
        }
        let count = env.call(1, &[[env.global(G_COUNT), 0, 0]])?;
        let key = env.call(2, &[env.string(0), count])?;
        let i1 = env.call(1, &[index[0]])?;
        let i2 = env.call(1, &[index[1]])?;
        let value = env.call(2, &[i1, env.string(1), i2])?;
        env.call(3, &[[env.global(G_DB), 0, 0], key, value])?;
        env.set_global_float(G_COUNT, env.global_float(G_COUNT) + 1.0);
        done(env)
    }),
};
