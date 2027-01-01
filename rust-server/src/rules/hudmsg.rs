//! RocketMinsta's messages to a client's HUD (`server/rm/damage.qc`,
//! `server/rm/bigprint.qc`, `server/rm/hud_flash.qc`): the damage
//! numbers, the big prints and the screen flashes, written as temporary
//! entities (`SVC_TEMPENTITY`) to one real client (`MSG_ONE`). Switched by
//! `sv_rust_hud_messages`.
//!
//! Bots get none: each message first checks `clienttype` is
//! `VM_CLIENTTYPE_REAL`.

use super::common::next_real_client;
use super::{arg, ent, vec3};
use crate::vm::{Rule, RuleEnv, RuleRun, Vm};

/// `VM_CLIENTTYPE_REAL`, `MSG_ONE`, `SVC_TEMPENTITY`.
const CLIENTTYPE_REAL: f32 = 1.0;
const MSG_ONE: f32 = 1.0;
const SVC_TEMPENTITY: f32 = 23.0;

/// The temporary entities' numbers (`NET_TE_CSQC_RM_*`).
const TE_HUDFLASH: f32 = 126.0;
const TE_HUDFLASH_TEAMCOLOR: f32 = 127.0;
const TE_DAMAGE_INDICATOR: f32 = 128.0;
const TE_DAMAGE_RECEIVED_INDICATOR: f32 = 129.0;
const TE_BIGPRINT: f32 = 132.0;

/// `RM_HUD_FLASH_DEFAULT_TIME` (seconds), `_INT`, `_ALPHA`.
const FLASH_TIME: f32 = 1.5;
const FLASH_INT: f32 = 0.5;
const FLASH_ALPHA: f32 = 0.4;

fn done(env: &RuleEnv) -> anyhow::Result<Option<[u32; 3]>> {
    Ok(Some([env.vm.globals[0]; 3]))
}

fn f(v: [u32; 3]) -> f32 {
    f32::from_bits(v[0])
}

fn real(env: &mut RuleEnv, f_clienttype: usize, e: u32) -> anyhow::Result<bool> {
    Ok(f(env.call(f_clienttype, &[ent(e)])?) == CLIENTTYPE_REAL)
}

/// The message's start: `msg_entity` set (global key `g_msg_entity`), the
/// temporary entity's header written with `vm_WriteByte` (call key
/// `f_byte`).
fn header(env: &mut RuleEnv, g_msg_entity: usize, f_byte: usize, to: u32, te: f32) -> anyhow::Result<()> {
    env.set_global(g_msg_entity, to);
    env.call(f_byte, &[arg(MSG_ONE), arg(SVC_TEMPENTITY)])?;
    env.call(f_byte, &[arg(MSG_ONE), arg(te)])?;
    Ok(())
}

/// A damage amount as sent: tenths, rounded by the engine's conversion
/// of `x * 10 + 0.5` to a short.
fn tenths(x: f32) -> f32 {
    x * 10.0 + 0.5
}

/// `void(entity to, vector o, float _damage, float admg, float type)
/// rm_damage_indicator`: a damage number at `o` (`_damage` to health,
/// `admg` to armour) for a real client that has `o` in its PVS and in
/// sight from its eye; the trace's results are kept.
pub(super) const RM_DAMAGE_INDICATOR: Rule = Rule {
    function: "rm_damage_indicator",
    cvar: "sv_rust_hud_messages",
    code: 0x4777f9d961c06f25,
    parms: &[1, 3, 1, 1, 1],
    returns: 0,
    fields: &["origin", "view_ofs"],
    globals: &["trace_fraction", "trace_ent", "trace_endpos", "trace_plane_normal", "trace_startsolid", "msg_entity"],
    calls: &["clienttype", "checkpvs", "vm_traceline", "vm_WriteByte", "vm_WriteShort"],
    strings: &[],
    run: RuleRun::Acts(|env, args| {
        const G_FRACTION: usize = 0;
        const G_ENT: usize = 1;
        const G_ENDPOS: usize = 2;
        const G_NORMAL: usize = 3;
        const G_STARTSOLID: usize = 4;
        const G_MSG_ENTITY: usize = 5;
        /// `TRACE_MOVE_NOMONSTERS`.
        const MOVE_NOMONSTERS: f32 = 1.0;
        let (to, o) = (args[0][0], args[1]);
        if !real(env, 0, to)? || !Vm::truth(env.call(1, &[o, ent(to)])?[0]) {
            return done(env);
        }
        let kept = (env.global(G_FRACTION), env.global(G_ENT), env.global_vec(G_ENDPOS), env.global_vec(G_NORMAL), env.global(G_STARTSOLID));
        let eye = rexuiz_game::quakec::add(env.field_vec(to, 0)?, env.field_vec(to, 1)?);
        env.call(2, &[vec3(eye), o, arg(MOVE_NOMONSTERS), ent(to)])?;
        let cansee = env.global_float(G_FRACTION) == 1.0;
        env.set_global(G_FRACTION, kept.0);
        env.set_global(G_ENT, kept.1);
        env.set_global_vec(G_ENDPOS, kept.2);
        env.set_global_vec(G_NORMAL, kept.3);
        env.set_global(G_STARTSOLID, kept.4);
        if !cansee {
            return done(env);
        }
        header(env, G_MSG_ENTITY, 3, to, TE_DAMAGE_INDICATOR)?;
        env.call(3, &[arg(MSG_ONE), args[4]])?;
        for k in 0..3 {
            env.call(4, &[arg(MSG_ONE), [o[k], 0, 0]])?;
        }
        env.call(4, &[arg(MSG_ONE), arg(tenths(f(args[2])))])?;
        env.call(4, &[arg(MSG_ONE), arg(tenths(f(args[3])))])?;
        done(env)
    }),
};

/// `void(entity to, float _damage, float admg)
/// rm_damage_received_indicator`: the damage a real client took.
pub(super) const RM_DAMAGE_RECEIVED_INDICATOR: Rule = Rule {
    function: "rm_damage_received_indicator",
    cvar: "sv_rust_hud_messages",
    code: 0x60fe0ce14007cb3b,
    parms: &[1, 1, 1],
    returns: 0,
    fields: &[],
    globals: &["msg_entity"],
    calls: &["clienttype", "vm_WriteByte", "vm_WriteShort"],
    strings: &[],
    run: RuleRun::Acts(|env, args| {
        let to = args[0][0];
        if !real(env, 0, to)? {
            return done(env);
        }
        header(env, 0, 1, to, TE_DAMAGE_RECEIVED_INDICATOR)?;
        env.call(2, &[arg(MSG_ONE), arg(tenths(f(args[1])))])?;
        env.call(2, &[arg(MSG_ONE), arg(tenths(f(args[2])))])?;
        done(env)
    }),
};

/// `void(entity e, string bigstring, string comment, float staytime)
/// rm_bigprint`: a big centred text and its comment, for `staytime`
/// seconds (sent as a short), to a real client.
pub(super) const RM_BIGPRINT: Rule = Rule {
    function: "rm_bigprint",
    cvar: "sv_rust_hud_messages",
    code: 0xc77e109a38cf341f,
    parms: &[1, 1, 1, 1],
    returns: 0,
    fields: &[],
    globals: &["msg_entity"],
    calls: &["clienttype", "vm_WriteByte", "vm_WriteString", "vm_WriteShort"],
    strings: &[],
    run: RuleRun::Acts(|env, args| {
        let to = args[0][0];
        if !real(env, 0, to)? {
            return done(env);
        }
        header(env, 0, 1, to, TE_BIGPRINT)?;
        env.call(2, &[arg(MSG_ONE), args[1]])?;
        env.call(2, &[arg(MSG_ONE), args[2]])?;
        env.call(3, &[arg(MSG_ONE), args[3]])?;
        done(env)
    }),
};

/// The real clients a big print goes to, in turn: `pick` tells which
/// (from the client).
fn bigprint_to(env: &mut RuleEnv, args: &[[u32; 3]], pick: fn(&mut RuleEnv, u32) -> anyhow::Result<bool>) -> anyhow::Result<Option<[u32; 3]>> {
    const FLAGS: usize = 0;
    const F_NEXTENT: usize = 0;
    const F_NUM: usize = 1;
    const F_CLIENTTYPE: usize = 2;
    const F_BIGPRINT: usize = 3;
    const G_MAX: usize = 0;
    let mut e = 0;
    loop {
        e = next_real_client(env, e, FLAGS, (F_NEXTENT, F_NUM, F_CLIENTTYPE), G_MAX)?;
        if e == 0 {
            return done(env);
        }
        if pick(env, e)? {
            env.call(F_BIGPRINT, &[ent(e), args[0], args[1], args[2]])?;
        }
    }
}

/// `void(entity pl, string msg, string comment, float staytime)
/// rm_bigprint_spec`: a big print to a player and the real clients
/// whose `enemy` it is (its spectators).
pub(super) const RM_BIGPRINT_SPEC: Rule = Rule {
    function: "rm_bigprint_spec",
    cvar: "sv_rust_hud_messages",
    code: 0x73522a5caa251de2,
    parms: &[1, 1, 1, 1],
    returns: 0,
    fields: &["flags", "enemy"],
    globals: &["client_max_count"],
    calls: &["nextent", "vm_num_for_edict", "clienttype", "rm_bigprint"],
    strings: &[],
    run: RuleRun::Acts(|env, args| {
        const ENEMY: usize = 1;
        let pl = args[0][0];
        let mut e = 0;
        loop {
            e = next_real_client(env, e, 0, (0, 1, 2), 0)?;
            if e == 0 {
                return done(env);
            }
            if e == pl || env.field(e, ENEMY)? == pl {
                env.call(3, &[ent(e), args[1], args[2], args[3]])?;
            }
        }
    }),
};

/// `void(string bigstring, string comment, float staytime)
/// rm_bigprint_all`: a big print to every real client.
pub(super) const RM_BIGPRINT_ALL: Rule = Rule {
    function: "rm_bigprint_all",
    cvar: "sv_rust_hud_messages",
    code: 0x496f7fc04124a472,
    parms: &[1, 1, 1],
    returns: 0,
    fields: &["flags"],
    globals: &["client_max_count"],
    calls: &["nextent", "vm_num_for_edict", "clienttype", "rm_bigprint"],
    strings: &[],
    run: RuleRun::Acts(|env, args| bigprint_to(env, args, |_, _| Ok(true))),
};

/// `void(string bigstring, string comment, float staytime)
/// rm_bigprint_all_player_spec`: a big print to the real players and
/// spectators (not observers).
pub(super) const RM_BIGPRINT_ALL_PLAYER_SPEC: Rule = Rule {
    function: "rm_bigprint_all_player_spec",
    cvar: "sv_rust_hud_messages",
    code: 0x467468d39367c288,
    parms: &[1, 1, 1],
    returns: 0,
    fields: &["flags", "classname"],
    globals: &["client_max_count"],
    calls: &["nextent", "vm_num_for_edict", "clienttype", "rm_bigprint"],
    strings: &[],
    run: RuleRun::Acts(|env, args| bigprint_to(env, args, |env, e| Ok(env.field_is(e, 1, b"player")? || env.field_is(e, 1, b"spectator")?))),
};

/// `void(entity e, vector flashcolor, float staytime, float intensivity,
/// float alph) rm_hud_flash`: a real client's screen flashes a colour.
pub(super) const RM_HUD_FLASH: Rule = Rule {
    function: "rm_hud_flash",
    cvar: "sv_rust_hud_messages",
    code: 0xbf85503b5078584f,
    parms: &[1, 3, 1, 1, 1],
    returns: 0,
    fields: &[],
    globals: &["msg_entity"],
    calls: &["clienttype", "vm_WriteByte", "vm_WriteCoord"],
    strings: &[],
    run: RuleRun::Acts(|env, args| {
        let to = args[0][0];
        if !real(env, 0, to)? {
            return done(env);
        }
        header(env, 0, 1, to, TE_HUDFLASH)?;
        let c = args[1];
        for v in [c[0], c[1], c[2], args[2][0], args[3][0], args[4][0]] {
            env.call(2, &[arg(MSG_ONE), [v, 0, 0]])?;
        }
        done(env)
    }),
};

/// `void(entity e, float staytime, float intensivity, float alph)
/// rm_hud_flash_teamcolor`: a real client's screen flashes its team's
/// colour.
pub(super) const RM_HUD_FLASH_TEAMCOLOR: Rule = Rule {
    function: "rm_hud_flash_teamcolor",
    cvar: "sv_rust_hud_messages",
    code: 0xb273505eb1229bbd,
    parms: &[1, 1, 1, 1],
    returns: 0,
    fields: &[],
    globals: &["msg_entity"],
    calls: &["clienttype", "vm_WriteByte", "vm_WriteCoord"],
    strings: &[],
    run: RuleRun::Acts(|env, args| {
        let to = args[0][0];
        if !real(env, 0, to)? {
            return done(env);
        }
        header(env, 0, 1, to, TE_HUDFLASH_TEAMCOLOR)?;
        for v in [args[1][0], args[2][0], args[3][0]] {
            env.call(2, &[arg(MSG_ONE), [v, 0, 0]])?;
        }
        done(env)
    }),
};

/// The real clients watching `pl` or being it
/// (`SPECTATOR_IS_SPECTATING_OR_ITSELF`: their `clientcamera` is `pl`),
/// each given `flash` (call key 3) with `rest` after it.
fn flash_spec(env: &mut RuleEnv, pl: u32, rest: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    const CLIENTCAMERA: usize = 1;
    let mut e = 0;
    loop {
        e = next_real_client(env, e, 0, (0, 1, 2), 0)?;
        if e == 0 {
            return done(env);
        }
        if env.field(e, CLIENTCAMERA)? == pl {
            let mut a = vec![ent(e)];
            a.extend_from_slice(rest);
            env.call(3, &a)?;
        }
    }
}

/// `void(entity pl, vector flashcolor, float staytime, float intensivity,
/// float alph) rm_hud_flash_spec`: a flash to a player and its real
/// spectators.
pub(super) const RM_HUD_FLASH_SPEC: Rule = Rule {
    function: "rm_hud_flash_spec",
    cvar: "sv_rust_hud_messages",
    code: 0x1c1f5823140e6f0f,
    parms: &[1, 3, 1, 1, 1],
    returns: 0,
    fields: &["flags", "clientcamera"],
    globals: &["client_max_count"],
    calls: &["nextent", "vm_num_for_edict", "clienttype", "rm_hud_flash"],
    strings: &[],
    run: RuleRun::Acts(|env, args| flash_spec(env, args[0][0], &args[1..5])),
};

/// `void(entity pl, float staytime, float intensivity, float alph)
/// rm_hud_flash_teamcolor_spec`: a team colour flash to a player and its
/// real spectators.
pub(super) const RM_HUD_FLASH_TEAMCOLOR_SPEC: Rule = Rule {
    function: "rm_hud_flash_teamcolor_spec",
    cvar: "sv_rust_hud_messages",
    code: 0x9c3b029e4ea4d8f7,
    parms: &[1, 1, 1, 1],
    returns: 0,
    fields: &["flags", "clientcamera"],
    globals: &["client_max_count"],
    calls: &["nextent", "vm_num_for_edict", "clienttype", "rm_hud_flash_teamcolor"],
    strings: &[],
    run: RuleRun::Acts(|env, args| flash_spec(env, args[0][0], &args[1..4])),
};

/// `void(entity e, vector flashcolor) rm_hud_flash_default`: a flash for
/// the default time, intensity and alpha.
pub(super) const RM_HUD_FLASH_DEFAULT: Rule = Rule {
    function: "rm_hud_flash_default",
    cvar: "sv_rust_hud_messages",
    code: 0xc022287bd9f19b21,
    parms: &[1, 3],
    returns: 0,
    fields: &[],
    globals: &[],
    calls: &["rm_hud_flash"],
    strings: &[],
    run: RuleRun::Acts(|env, args| {
        env.call(0, &[args[0], args[1], arg(FLASH_TIME), arg(FLASH_INT), arg(FLASH_ALPHA)])?;
        done(env)
    }),
};

/// `void(entity e, vector flashcolor) rm_hud_flash_default_spec`: the
/// same to a player and its real spectators.
pub(super) const RM_HUD_FLASH_DEFAULT_SPEC: Rule = Rule {
    function: "rm_hud_flash_default_spec",
    cvar: "sv_rust_hud_messages",
    code: 0xdae140b7e103a3d5,
    parms: &[1, 3],
    returns: 0,
    fields: &[],
    globals: &[],
    calls: &["rm_hud_flash_spec"],
    strings: &[],
    run: RuleRun::Acts(|env, args| {
        env.call(0, &[args[0], args[1], arg(FLASH_TIME), arg(FLASH_INT), arg(FLASH_ALPHA)])?;
        done(env)
    }),
};

/// `void(entity e) rm_hud_flash_teamcolor_default`: a team colour flash
/// with the defaults.
pub(super) const RM_HUD_FLASH_TEAMCOLOR_DEFAULT: Rule = Rule {
    function: "rm_hud_flash_teamcolor_default",
    cvar: "sv_rust_hud_messages",
    code: 0x2145ad5c0f9673d5,
    parms: &[1],
    returns: 0,
    fields: &[],
    globals: &[],
    calls: &["rm_hud_flash_teamcolor"],
    strings: &[],
    run: RuleRun::Acts(|env, args| {
        env.call(0, &[args[0], arg(FLASH_TIME), arg(FLASH_INT), arg(FLASH_ALPHA)])?;
        done(env)
    }),
};

/// `void(entity e) rm_hud_flash_teamcolor_default_spec`: the same to a
/// player and its real spectators.
pub(super) const RM_HUD_FLASH_TEAMCOLOR_DEFAULT_SPEC: Rule = Rule {
    function: "rm_hud_flash_teamcolor_default_spec",
    cvar: "sv_rust_hud_messages",
    code: 0x7e3cece5fd83cc81,
    parms: &[1],
    returns: 0,
    fields: &[],
    globals: &[],
    calls: &["rm_hud_flash_teamcolor_spec"],
    strings: &[],
    run: RuleRun::Acts(|env, args| {
        env.call(0, &[args[0], arg(FLASH_TIME), arg(FLASH_INT), arg(FLASH_ALPHA)])?;
        done(env)
    }),
};
