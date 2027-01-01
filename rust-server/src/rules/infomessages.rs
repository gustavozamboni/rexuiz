//! The server's information messages (`server/infomessages.qc`):
//! `sv_infomessage1`, `2`, ... printed to everyone in turn every
//! `sv_infomessages_interval` minutes, the next one kept across maps in
//! `_sv_infomessage_current` and the time left before it in
//! `_sv_infomessages_firstintervalfactor` (a part of the interval).
//! Switched by `sv_rust_info_messages`.
//!
//! Compatibility kept from the QuakeC as compiled: past the last
//! message the turn starts over at 1 at once (the QuakeC's tail call),
//! and an empty `sv_infomessage1` only waits.

use super::{arg, qdiv};
use crate::vm::{Rule, RuleEnv, RuleRun};

/// A void function's result: the return slot left as it is.
fn void(env: &RuleEnv) -> anyhow::Result<Option<[u32; 3]>> {
    Ok(Some([env.vm.globals[0]; 3]))
}

/// A float result of a call.
fn f(v: [u32; 3]) -> f32 {
    f32::from_bits(v[0])
}

/// `void() infomessages_think`: message `cnt` printed to everyone, the
/// next one's number kept, the next turn in `dmg` seconds; past the last
/// one, message 1.
pub(super) const INFOMESSAGES_THINK: Rule = Rule {
    function: "infomessages_think",
    cvar: "sv_rust_info_messages",
    code: 0x11b3762b2d09338d,
    parms: &[],
    returns: 0,
    fields: &["cnt", "nextthink", "dmg"],
    globals: &["self", "time"],
    calls: &["vm_ftos", "vm_strcat", "cvar_string", "bprint", "cvar_set"],
    strings: &["sv_infomessage", "", "\u{1}^5 * ^7", "\n", "_sv_infomessage_current"],
    run: RuleRun::Acts(|env, _| {
        const C_FTOS: usize = 0;
        const C_STRCAT: usize = 1;
        let me = env.global(0);
        // The next turn, in `dmg` seconds.
        let later = |env: &mut RuleEnv| -> anyhow::Result<()> {
            let at = env.global_float(1) + env.field_float(me, 2)?;
            env.set_field_float(me, 1, at)
        };
        loop {
            let n = env.call(C_FTOS, &[arg(env.field_float(me, 0)?)])?;
            let name = env.call(C_STRCAT, &[env.string(0), n])?;
            let msg = env.call(2, &[name])?;
            if env.vm.string(msg[0] as i32).is_empty() {
                if env.field_float(me, 0)? == 1.0 {
                    later(env)?;
                    return void(env);
                }
                env.set_field_float(me, 0, 1.0)?;
                continue;
            }
            let text = env.call(C_STRCAT, &[env.string(2), msg, env.string(3)])?;
            env.call(3, &[text])?;
            let cnt = env.field_float(me, 0)? + 1.0;
            env.set_field_float(me, 0, cnt)?;
            let n = env.call(C_FTOS, &[arg(env.field_float(me, 0)?)])?;
            env.call(4, &[env.string(4), n])?;
            later(env)?;
            return void(env);
        }
    }),
};

/// `void() infomessages_init`: with `sv_infomessages_interval` minutes
/// above 0, the messages' entity (`infomessage`) started at the kept
/// message (1 at first, the cvar then registered), its first turn after
/// the kept part of the interval (all of it when none).
pub(super) const INFOMESSAGES_INIT: Rule = Rule {
    function: "infomessages_init",
    cvar: "sv_rust_info_messages",
    code: 0x667ccc513b4789b7,
    parms: &[],
    returns: 0,
    fields: &["cnt", "think", "dmg", "nextthink"],
    globals: &["infomessage", "time"],
    calls: &["cvar", "spawn", "registercvar", "infomessages_think"],
    strings: &["sv_infomessages_interval", "_sv_infomessages_firstintervalfactor", "_sv_infomessage_current", "1"],
    run: RuleRun::Acts(|env, _| {
        const C_CVAR: usize = 0;
        let interval = f(env.call(C_CVAR, &[env.string(0)])?) * 60.0;
        if interval <= 0.0 {
            return void(env);
        }
        let mut factor = f(env.call(C_CVAR, &[env.string(1)])?);
        if factor <= 0.0 {
            factor = 1.0;
        }
        let first = interval * factor;
        let e = env.call(1, &[])?[0];
        env.set_global(0, e);
        let current = f(env.call(C_CVAR, &[env.string(2)])?);
        env.set_field_float(e, 0, current)?;
        if env.field_float(e, 0)? <= 0.0 {
            env.call(2, &[env.string(2), env.string(3)])?;
            env.set_field_float(e, 0, 1.0)?;
        }
        let think = env.function(3);
        env.set_field(e, 1, think)?;
        env.set_field_float(e, 2, interval)?;
        let at = env.global_float(1) + first;
        env.set_field_float(e, 3, at)?;
        void(env)
    }),
};

/// `void() infomessages_shutdown`: the part of the interval left before
/// the next message kept in `_sv_infomessages_firstintervalfactor` (0
/// without messages: `infomessage` is then the world, its interval 0).
pub(super) const INFOMESSAGES_SHUTDOWN: Rule = Rule {
    function: "infomessages_shutdown",
    cvar: "sv_rust_info_messages",
    code: 0x9aeac459819ee6ec,
    parms: &[],
    returns: 0,
    fields: &["nextthink", "dmg"],
    globals: &["infomessage", "time"],
    calls: &["vm_ftos", "cvar_set"],
    strings: &["_sv_infomessages_firstintervalfactor"],
    run: RuleRun::Acts(|env, _| {
        let e = env.global(0);
        let left = env.field_float(e, 0)? - env.global_float(1);
        let part = qdiv(left, env.field_float(e, 1)?);
        let text = env.call(0, &[arg(part)])?;
        env.call(1, &[env.string(0), text])?;
        void(env)
    }),
};
