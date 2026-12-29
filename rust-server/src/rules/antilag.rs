//! Lag compensation (`server/antilag.qc`): players and the entities on
//! the antilag chain are taken back to where the shooter saw them, then
//! put back. Switched by `sv_rust_antilag`; the recording and the search
//! of the past (`antilag_record`, `antilag_find`, `antilag_teleported`
//! and `antilag_takebackorigin`) read and write the QuakeC's arrays and
//! stay in the QuakeC.

use super::{ent, qdiv, vec3};
use crate::vm::{Rule, RuleEnv, RuleRun, Vm};
use rexuiz_game::quakec::{add, scale, sub};

/// `FL_CLIENT`.
const FL_CLIENT: i32 = 8;
/// `VM_MOVETYPE_FOLLOW`: a player following another (a spectator's
/// body, a vehicle's driver) is moved back even when it shoots.
const MOVETYPE_FOLLOW: f32 = 12.0;

/// The next player after `e` (`PLAYER_FOR_EACH`: a client among the
/// first `client_max_count` entities, `FL_CLIENT`, `classname`
/// "player"), 0 at the end. `flags` and `classname` are the rule's field
/// keys, `nextent` and `vm_num_for_edict` its calls, `client_max_count`
/// its global.
fn next_player(env: &mut RuleEnv, mut e: u32, (flags, classname): (usize, usize), (f_nextent, f_num): (usize, usize), g_max: usize) -> anyhow::Result<u32> {
    loop {
        e = env.call(f_nextent, &[ent(e)])?[0];
        if !Vm::truth(e) || !(f32::from_bits(env.call(f_num, &[ent(e)])?[0]) <= env.global_float(g_max)) {
            return Ok(0);
        }
        if rexuiz_game::quakec::bitand(env.field_float(e, flags)?, FL_CLIENT) != 0.0 && env.field_is(e, classname, b"player")? {
            return Ok(e);
        }
    }
}

/// `antilag_begin` (`server/antilag.qc`): before `source` shoots, its
/// latency (a real client's `ping`, in milliseconds, at most 0.4 s; none
/// for bots) picks the past (`antilag_find`); the shooter's
/// `dphitcontentsmask` is kept and set to solid, bodies and corpses so
/// its shot can hit corpses; with a latency, every other player (and the
/// shooter too when it follows something) and the chain are taken back
/// (`antilag_takeback`).
pub(super) const ANTILAG_BEGIN: Rule = Rule {
    function: "antilag_begin",
    cvar: "sv_rust_antilag",
    code: 0xf15ad7a4da4d0f59,
    parms: &[1],
    returns: 0,
    fields: &["ping", "dphitcontentsmask", "flags", "classname", "movetype", "antilag_chain"],
    globals: &["antilag_lag", "time", "antilag_context_index", "antilag_source", "antilag_oldhitmask", "client_max_count", "_antilag_chain"],
    calls: &["clienttype", "min", "antilag_find", "nextent", "vm_num_for_edict", "antilag_takeback"],
    strings: &[],
    run: RuleRun::Acts(antilag_begin),
};

/// `void(entity source)`.
fn antilag_begin(env: &mut RuleEnv, args: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    const PING: usize = 0;
    const DPHITCONTENTSMASK: usize = 1;
    const FLAGS: usize = 2;
    const CLASSNAME: usize = 3;
    const MOVETYPE: usize = 4;
    const ANTILAG_CHAIN: usize = 5;
    const G_LAG: usize = 0;
    const G_TIME: usize = 1;
    const G_CONTEXT_INDEX: usize = 2;
    const G_SOURCE: usize = 3;
    const G_OLDHITMASK: usize = 4;
    const G_CLIENT_MAX_COUNT: usize = 5;
    const G_CHAIN: usize = 6;
    const F_CLIENTTYPE: usize = 0;
    const F_MIN: usize = 1;
    const F_FIND: usize = 2;
    const F_NEXTENT: usize = 3;
    const F_NUM_FOR_EDICT: usize = 4;
    const F_TAKEBACK: usize = 5;
    /// `VM_CLIENTTYPE_REAL`.
    const CLIENTTYPE_REAL: f32 = 1.0;
    /// `VM_DPCONTENTS_SOLID | VM_DPCONTENTS_BODY | VM_DPCONTENTS_CORPSE`.
    const HIT_CORPSES: f32 = 97.0;
    let source = args[0][0];
    if f32::from_bits(env.call(F_CLIENTTYPE, &[ent(source)])?[0]) != CLIENTTYPE_REAL {
        env.set_global_float(G_LAG, 0.0);
    } else {
        let ms = env.field_float(source, PING)? * 0.001;
        let lag = env.call(F_MIN, &[[0.4f32.to_bits(), 0, 0], [ms.to_bits(), 0, 0]])?[0];
        env.set_global(G_LAG, lag);
    }
    let past = env.global_float(G_TIME) - env.global_float(G_LAG);
    let index = env.call(F_FIND, &[ent(source), [past.to_bits(), 0, 0]])?[0];
    env.set_global(G_CONTEXT_INDEX, index);
    env.set_global(G_SOURCE, source);
    if Vm::truth(source) {
        let mask = env.field(source, DPHITCONTENTSMASK)?;
        env.set_global(G_OLDHITMASK, mask);
        env.set_field_float(source, DPHITCONTENTSMASK, HIT_CORPSES)?;
    }
    if env.global_true(G_LAG) {
        let mut e = 0;
        loop {
            e = next_player(env, e, (FLAGS, CLASSNAME), (F_NEXTENT, F_NUM_FOR_EDICT), G_CLIENT_MAX_COUNT)?;
            if e == 0 {
                break;
            }
            if e != source || env.field_float(e, MOVETYPE)? == MOVETYPE_FOLLOW {
                env.call(F_TAKEBACK, &[ent(e), [past.to_bits(), 0, 0]])?;
            }
        }
        let mut e = env.global(G_CHAIN);
        while Vm::truth(e) {
            env.call(F_TAKEBACK, &[ent(e), [past.to_bits(), 0, 0]])?;
            e = env.field(e, ANTILAG_CHAIN)?;
        }
    }
    Ok(Some([env.vm.globals[0]; 3]))
}

/// `antilag_end` (`server/antilag.qc`): after the shot, the players and
/// the chain taken back by `antilag_begin` are put back
/// (`antilag_restore`), and the shooter gets its `dphitcontentsmask`
/// back.
pub(super) const ANTILAG_END: Rule = Rule {
    function: "antilag_end",
    cvar: "sv_rust_antilag",
    code: 0x74007274bd7ff81e,
    parms: &[],
    returns: 0,
    fields: &["flags", "classname", "movetype", "antilag_chain", "dphitcontentsmask"],
    globals: &["antilag_lag", "antilag_source", "client_max_count", "_antilag_chain", "antilag_oldhitmask"],
    calls: &["nextent", "vm_num_for_edict", "antilag_restore"],
    strings: &[],
    run: RuleRun::Acts(antilag_end),
};

/// `void(void)`.
fn antilag_end(env: &mut RuleEnv, _: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    const FLAGS: usize = 0;
    const CLASSNAME: usize = 1;
    const MOVETYPE: usize = 2;
    const ANTILAG_CHAIN: usize = 3;
    const DPHITCONTENTSMASK: usize = 4;
    const G_LAG: usize = 0;
    const G_SOURCE: usize = 1;
    const G_CLIENT_MAX_COUNT: usize = 2;
    const G_CHAIN: usize = 3;
    const G_OLDHITMASK: usize = 4;
    const F_NEXTENT: usize = 0;
    const F_NUM_FOR_EDICT: usize = 1;
    const F_RESTORE: usize = 2;
    if env.global_true(G_LAG) {
        let mut e = 0;
        loop {
            e = next_player(env, e, (FLAGS, CLASSNAME), (F_NEXTENT, F_NUM_FOR_EDICT), G_CLIENT_MAX_COUNT)?;
            if e == 0 {
                break;
            }
            // The source is read again for each player.
            if e != env.global(G_SOURCE) || env.field_float(e, MOVETYPE)? == MOVETYPE_FOLLOW {
                env.call(F_RESTORE, &[ent(e)])?;
            }
        }
        let mut e = env.global(G_CHAIN);
        while Vm::truth(e) {
            env.call(F_RESTORE, &[ent(e)])?;
            e = env.field(e, ANTILAG_CHAIN)?;
        }
    }
    let source = env.global(G_SOURCE);
    if Vm::truth(source) {
        let mask = env.global(G_OLDHITMASK);
        env.set_field(source, DPHITCONTENTSMASK, mask)?;
    }
    Ok(Some([env.vm.globals[0]; 3]))
}

/// `antilag_takeback` (`server/antilag.qc`): `e`'s origin kept
/// (`antilag_saved_origin`) and `e` moved to where it was at time `t`
/// (`antilag_takebackorigin`).
pub(super) const ANTILAG_TAKEBACK: Rule = Rule {
    function: "antilag_takeback",
    cvar: "sv_rust_antilag",
    code: 0x814b5ed959fcd942,
    parms: &[1, 1],
    returns: 0,
    fields: &["antilag_saved_origin", "origin"],
    globals: &[],
    calls: &["antilag_takebackorigin", "setorigin"],
    strings: &[],
    run: RuleRun::Acts(antilag_takeback),
};

/// `void(entity e, float t)`.
fn antilag_takeback(env: &mut RuleEnv, args: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    const SAVED_ORIGIN: usize = 0;
    const ORIGIN: usize = 1;
    const F_TAKEBACKORIGIN: usize = 0;
    const F_SETORIGIN: usize = 1;
    let e = args[0][0];
    let origin = env.field_vector(e, ORIGIN)?;
    let ofs = env.field_ofs(SAVED_ORIGIN);
    for (i, v) in origin.into_iter().enumerate() {
        env.set_field_by_ofs(e, ofs + i as u32, v)?;
    }
    let to = env.call(F_TAKEBACKORIGIN, &[ent(e), args[1]])?;
    env.call(F_SETORIGIN, &[ent(e), to])?;
    Ok(Some([env.vm.globals[0]; 3]))
}

/// `antilag_restore` (`server/antilag.qc`): `e` back where
/// `antilag_takeback` found it.
pub(super) const ANTILAG_RESTORE: Rule = Rule {
    function: "antilag_restore",
    cvar: "sv_rust_antilag",
    code: 0x8113b2a05e4b3ea0,
    parms: &[1],
    returns: 0,
    fields: &["antilag_saved_origin"],
    globals: &[],
    calls: &["setorigin"],
    strings: &[],
    run: RuleRun::Acts(antilag_restore),
};

/// `void(entity e)`.
fn antilag_restore(env: &mut RuleEnv, args: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    const SAVED_ORIGIN: usize = 0;
    const F_SETORIGIN: usize = 0;
    let e = args[0][0];
    let to = env.field_vector(e, SAVED_ORIGIN)?;
    env.call(F_SETORIGIN, &[ent(e), to])?;
    Ok(Some([env.vm.globals[0]; 3]))
}

/// `antilag_add` (`server/antilag.qc`): `e` put first on the antilag
/// chain, its past origins all set to the present
/// (`antilag_teleported`).
pub(super) const ANTILAG_ADD: Rule = Rule {
    function: "antilag_add",
    cvar: "sv_rust_antilag",
    code: 0x1b75a515a5d12830,
    parms: &[1],
    returns: 0,
    fields: &["antilag_chain"],
    globals: &["_antilag_chain"],
    calls: &["antilag_teleported"],
    strings: &[],
    run: RuleRun::Acts(antilag_add),
};

/// `void(entity e)`.
fn antilag_add(env: &mut RuleEnv, args: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    const ANTILAG_CHAIN: usize = 0;
    const G_CHAIN: usize = 0;
    const F_TELEPORTED: usize = 0;
    let e = args[0][0];
    let first = env.global(G_CHAIN);
    env.set_field(e, ANTILAG_CHAIN, first)?;
    env.set_global(G_CHAIN, e);
    env.call(F_TELEPORTED, &[ent(e)])?;
    Ok(Some([env.vm.globals[0]; 3]))
}

/// `antilag_remove` (`server/antilag.qc`): `e` taken off the antilag
/// chain, if it is on it.
pub(super) const ANTILAG_REMOVE: Rule = Rule {
    function: "antilag_remove",
    cvar: "sv_rust_antilag",
    code: 0x4d6959458b724304,
    parms: &[1],
    returns: 0,
    fields: &["antilag_chain"],
    globals: &["_antilag_chain"],
    calls: &[],
    strings: &[],
    run: RuleRun::Acts(antilag_remove),
};

/// `void(entity e)`.
fn antilag_remove(env: &mut RuleEnv, args: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    const ANTILAG_CHAIN: usize = 0;
    const G_CHAIN: usize = 0;
    let e = args[0][0];
    let first = env.global(G_CHAIN);
    if first == e {
        let next = env.field(e, ANTILAG_CHAIN)?;
        env.set_global(G_CHAIN, next);
        return Ok(Some([env.vm.globals[0]; 3]));
    }
    if !Vm::truth(first) {
        return Ok(Some([env.vm.globals[0]; 3]));
    }
    let mut e0 = first;
    loop {
        let next = env.field(e0, ANTILAG_CHAIN)?;
        if !Vm::truth(next) {
            break;
        }
        if next == e {
            let after = env.field(e, ANTILAG_CHAIN)?;
            env.set_field(e0, ANTILAG_CHAIN, after)?;
            break;
        }
        e0 = next;
    }
    Ok(Some([env.vm.globals[0]; 3]))
}

/// `antilag_lerp` (`server/antilag.qc`): the point between `v0` (at
/// `t0`) and `v1` (at `t1`) for time `t`, `v0 + (v1 - v0) * ((t - t0) /
/// (t1 - t0))`, a division by 0 giving 0 as in the VM.
pub(super) const ANTILAG_LERP: Rule = Rule {
    function: "antilag_lerp",
    cvar: "sv_rust_antilag",
    code: 0xe506c4e5bfbd8702,
    parms: &[1, 3, 1, 3, 1],
    returns: 3,
    fields: &[],
    globals: &[],
    calls: &[],
    strings: &[],
    run: RuleRun::Acts(antilag_lerp),
};

/// `vector(float t0, vector v0, float t1, vector v1, float t)`.
fn antilag_lerp(_: &mut RuleEnv, args: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    let f = |a: [u32; 3]| f32::from_bits(a[0]);
    let v = |a: [u32; 3]| a.map(f32::from_bits);
    let (t0, v0, t1, v1, t) = (f(args[0]), v(args[1]), f(args[2]), v(args[3]), f(args[4]));
    Ok(Some(vec3(add(v0, scale(sub(v1, v0), qdiv(t - t0, t1 - t0))))))
}
