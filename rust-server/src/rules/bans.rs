//! The server's bans (`server/ban.qc`): the list of banned addresses
//! and their expiry (kept in `g_banned_list` across maps), its view,
//! the checks of clients against it, the bans of clients and addresses,
//! their removal, and the `kickban`, `ban`, `bans` and `unban` admin
//! commands. Switched by `sv_rust_bans`; the online ban lists
//! (`g_ban_sync_uri`) stay in QuakeC.
//!
//! Compatibility kept from the QuakeC as compiled:
//! - the list is read and written through the arrays' accessors
//!   (`ban_ip##GET`, `ban_expire##SET`, ...), in the same order;
//! - `(n - 1) / 2` is `(n - 1) * 0.5`;
//! - a `kickban` or `ban` argument of 0 falls back to its default
//!   (`g_ban_default_bantime`, `g_ban_default_masksize`) without being
//!   skipped, so the reason starts at it;
//! - `ban_client_banned` leaves the parsed address (`net_ip_pref*`) set
//!   when it finds a ban.

use super::{arg, ent};
use crate::vm::{Rule, RuleEnv, RuleRun, Vm};
use rexuiz_game::quakec::bitand;

/// A void function's result: the return slot left as it is.
fn void(env: &RuleEnv) -> anyhow::Result<Option<[u32; 3]>> {
    Ok(Some([env.vm.globals[0]; 3]))
}

/// A float result of a call.
fn f(v: [u32; 3]) -> f32 {
    f32::from_bits(v[0])
}

/// Whether the strings `a` and `b` have the same text (`==` on strings).
fn same(env: &RuleEnv, a: u32, b: u32) -> bool {
    env.vm.string(a as i32) == env.vm.string(b as i32)
}

/// A string as an argument.
fn s(v: u32) -> [u32; 3] {
    [v, 0, 0]
}

/// `BAN_MAX`: the most bans kept.
const BAN_MAX: f32 = 64.0;
/// `FLAG_CLIENT` and `VM_CLIENTTYPE_REAL`.
const FLAG_CLIENT: i32 = 8;
const CLIENTTYPE_REAL: f32 = 1.0;

/// Ban `i`'s expiry time (`ban_expire##GET`, the rule's call `get`).
fn expire(env: &mut RuleEnv, get: usize, i: f32) -> anyhow::Result<f32> {
    Ok(f(env.call(get, &[arg(i)])?))
}

/// `void(void) ban_save`: the bans still running, as `1 ip seconds ...`,
/// kept in `g_banned_list` (emptied when there are none), once loaded.
pub(super) const BAN_SAVE: Rule = Rule {
    function: "ban_save",
    cvar: "sv_rust_bans",
    code: 0x2642104051de2ee0,
    parms: &[],
    returns: 0,
    fields: &[],
    globals: &["ban_loaded", "ban_count", "time"],
    calls: &["ban_expire##GET", "ban_ip##GET", "vm_strcat", "vm_ftos", "vm_strlen", "cvar_set"],
    strings: &["1", " ", "g_banned_list", ""],
    run: RuleRun::Acts(|env, _| {
        if !env.global_true(0) {
            return void(env);
        }
        let mut out = env.string(0);
        let mut i = 0.0f32;
        while i < env.global_float(1) {
            if env.global_float(2) > expire(env, 0, i)? {
                i += 1.0;
                continue;
            }
            let ip = env.call(1, &[arg(i)])?;
            out = env.call(2, &[out, env.string(1), ip])?;
            let left = expire(env, 0, i)? - env.global_float(2);
            let left = env.call(3, &[arg(left)])?;
            out = env.call(2, &[out, env.string(1), left])?;
            i += 1.0;
        }
        let value = if f(env.call(4, &[out])?) <= 1.0 { env.string(3) } else { out };
        env.call(5, &[env.string(2), value])?;
        void(env)
    }),
};

/// `float(float i) ban_delete`: ban `i` removed (the online lists told
/// when it was running), the list saved; false for no such ban.
pub(super) const BAN_DELETE: Rule = Rule {
    function: "ban_delete",
    cvar: "sv_rust_bans",
    code: 0xb2213849ee42d401,
    parms: &[1],
    returns: 1,
    fields: &[],
    globals: &["ban_count"],
    calls: &["ban_expire##GET", "ban_ip##GET", "ban_online_list_send_unban", "str_unzone_ifneeded", "ban_expire##SET", "ban_ip##SET", "ban_save"],
    strings: &[""],
    run: RuleRun::Acts(|env, a| {
        let i = f32::from_bits(a[0][0]);
        if i < 0.0 || i >= env.global_float(0) || expire(env, 0, i)? == 0.0 {
            return Ok(super::float(0.0));
        }
        if expire(env, 0, i)? > 0.0 {
            let ip = env.call(1, &[arg(i)])?;
            env.call(2, &[ip])?;
            let ip = env.call(1, &[arg(i)])?;
            env.call(3, &[ip])?;
        }
        env.call(4, &[arg(i), arg(0.0)])?;
        env.call(5, &[arg(i), env.string(0)])?;
        env.call(6, &[])?;
        Ok(super::float(1.0))
    }),
};

/// `void(void) ban_load`: the bans read back from `g_banned_list` (the
/// old ones deleted first), then, with `g_ban_sync_uri` and a nonzero
/// `g_ban_sync_interval`, the online lists' syncer started.
pub(super) const BAN_LOAD: Rule = Rule {
    function: "ban_load",
    cvar: "sv_rust_bans",
    code: 0x1bf1a60aedc9cde7,
    parms: &[],
    returns: 0,
    fields: &["classname", "think", "nextthink"],
    globals: &["ban_count", "ban_loaded", "time"],
    calls: &[
        "ban_delete",
        "cvar_string",
        "tokenize_console",
        "argv",
        "vm_stof",
        "str_zone_ifneeded",
        "ban_ip##SET",
        "ban_expire##SET",
        "cvar",
        "spawn",
        "ban_online_list_think",
    ],
    strings: &["g_banned_list", "g_ban_sync_uri", "", "g_ban_sync_interval", "bansyncer"],
    run: RuleRun::Acts(|env, _| {
        const G_COUNT: usize = 0;
        const C_ARGV: usize = 3;
        const C_STOF: usize = 4;
        let mut i = 0.0f32;
        while i < env.global_float(G_COUNT) {
            env.call(0, &[arg(i)])?;
            i += 1.0;
        }
        env.set_global_float(G_COUNT, 0.0);
        env.set_global_float(1, 1.0);
        let list = env.call(1, &[env.string(0)])?;
        let n = f(env.call(2, &[list])?);
        let version = env.call(C_ARGV, &[arg(0.0)])?;
        if f(env.call(C_STOF, &[version])?) == 1.0 {
            env.set_global_float(G_COUNT, (n - 1.0) * 0.5);
            let mut i = 0.0f32;
            while i < env.global_float(G_COUNT) {
                let ip = env.call(C_ARGV, &[arg(2.0 * i + 1.0)])?;
                let ip = env.call(5, &[ip])?;
                env.call(6, &[arg(i), ip])?;
                let left = env.call(C_ARGV, &[arg(2.0 * i + 2.0)])?;
                let left = f(env.call(C_STOF, &[left])?);
                env.call(7, &[arg(i), arg(env.global_float(2) + left)])?;
                i += 1.0;
            }
        }
        let uri = env.call(1, &[env.string(1)])?;
        if same(env, uri[0], env.string(2)[0]) {
            return void(env);
        }
        if f(env.call(8, &[env.string(3)])?) == 0.0 {
            return void(env);
        }
        let e = env.call(9, &[])?[0];
        env.set_field(e, 0, env.string(4)[0])?;
        let think = env.function(10);
        env.set_field(e, 1, think)?;
        let at = env.global_float(2) + 1.0;
        env.set_field_float(e, 2, at)?;
        void(env)
    }),
};

/// `void(void) ban_view`: each running ban printed:
/// `#i: ip is still banned for n seconds`.
pub(super) const BAN_VIEW: Rule = Rule {
    function: "ban_view",
    cvar: "sv_rust_bans",
    code: 0xf0b2796355b84972,
    parms: &[],
    returns: 0,
    fields: &[],
    globals: &["ban_count", "time"],
    calls: &["ban_expire##GET", "vm_ftos", "vm_strcat", "ban_ip##GET", "print"],
    strings: &["#", ": ", " is still banned for ", " seconds", "\n"],
    run: RuleRun::Acts(|env, _| {
        let mut i = 0.0f32;
        while i < env.global_float(0) {
            if env.global_float(1) > expire(env, 0, i)? {
                i += 1.0;
                continue;
            }
            let t = env.call(1, &[arg(i)])?;
            let msg = env.call(2, &[env.string(0), t, env.string(1)])?;
            let ip = env.call(3, &[arg(i)])?;
            let msg = env.call(2, &[msg, ip, env.string(2)])?;
            let left = expire(env, 0, i)? - env.global_float(1);
            let left = env.call(1, &[arg(left)])?;
            let msg = env.call(2, &[msg, left, env.string(3)])?;
            env.call(4, &[msg, env.string(4)])?;
            i += 1.0;
        }
        void(env)
    }),
};

/// `float(entity client, float idx) ban_client_banned`: whether a
/// running ban (ban `idx`, or any below 0) matches the client's address
/// or one of its prefixes (the list loaded first if needed). An address
/// that does not parse is no ban (printed unless local or a bot's).
pub(super) const BAN_CLIENT_BANNED: Rule = Rule {
    function: "ban_client_banned",
    cvar: "sv_rust_bans",
    code: 0x2b44f90012b559b4,
    parms: &[1, 1],
    returns: 1,
    fields: &["netaddress"],
    globals: &["ban_loaded", "ban_count", "time", "net_ip_pref1", "net_ip_pref2", "net_ip_pref3", "net_ip_pref4"],
    calls: &["ban_load", "net_ip_parse", "print", "ban_expire##GET", "ban_ip##GET", "net_ip_clean"],
    strings: &["local", "null/botclient", "ban_client_banned: cannot parse ip address: ", "\n"],
    run: RuleRun::Acts(|env, a| {
        let client = a[0][0];
        let idx = f32::from_bits(a[1][0]);
        if !env.global_true(0) {
            env.call(0, &[])?;
        }
        let address = env.field(client, 0)?;
        if !Vm::truth(env.call(1, &[s(address)])?[0]) {
            let address = env.field(client, 0)?;
            if !same(env, address, env.string(0)[0]) && !same(env, address, env.string(1)[0]) {
                env.call(2, &[env.string(2), s(address), env.string(3)])?;
            }
            return Ok(super::float(0.0));
        }
        let (from, to) = if idx < 0.0 { (0.0, env.global_float(1)) } else { (idx, idx + 1.0) };
        let mut i = from;
        while i < to {
            if env.global_float(2) > expire(env, 3, i)? {
                i += 1.0;
                continue;
            }
            let ip = env.call(4, &[arg(i)])?[0];
            for k in 3..7 {
                if same(env, env.global(k), ip) {
                    return Ok(super::float(1.0));
                }
            }
            i += 1.0;
        }
        env.call(5, &[])?;
        Ok(super::float(0.0))
    }),
};

/// `float(entity client) ban_maybe_enforce`: outside a campaign, a
/// banned client dropped (announced to everyone); whether it was.
pub(super) const BAN_MAYBE_ENFORCE: Rule = Rule {
    function: "ban_maybe_enforce",
    cvar: "sv_rust_bans",
    code: 0xff69c4610a55466e,
    parms: &[1],
    returns: 1,
    fields: &["netaddress"],
    globals: &["g_campaign"],
    calls: &["ban_client_banned", "vm_strcat", "dropclient", "bprint"],
    strings: &["^1NOTE:^7 banned client ", " just tried to enter\n"],
    run: RuleRun::Acts(|env, a| {
        let client = a[0][0];
        if env.global_true(0) {
            return Ok(super::float(0.0));
        }
        if !Vm::truth(env.call(0, &[ent(client), arg(-1.0)])?[0]) {
            return Ok(super::float(0.0));
        }
        let address = s(env.field(client, 0)?);
        let text = env.call(1, &[env.string(0), address, env.string(1)])?;
        env.call(2, &[ent(client)])?;
        env.call(3, &[text])?;
        Ok(super::float(1.0))
    }),
};

/// `string(float i, string reason) ban_enforce`: every real client ban
/// `i` matches dropped (announced to everyone); the reason, when given,
/// gets their names (`reason: affects a, b`).
pub(super) const BAN_ENFORCE: Rule = Rule {
    function: "ban_enforce",
    cvar: "sv_rust_bans",
    code: 0x8e4a23c699c26d9c,
    parms: &[1, 1],
    returns: 1,
    fields: &["flags", "netname"],
    globals: &["client_max_count"],
    calls: &["nextent", "vm_num_for_edict", "clienttype", "ban_client_banned", "vm_strcat", "dropclient", "bprint"],
    strings: &["", ": affects ", ", ", "^1NOTE:^7 banned client ", "^7 has to go\n"],
    run: RuleRun::Acts(|env, a| {
        const C_STRCAT: usize = 4;
        let i = a[0];
        let mut reason = a[1];
        let mut text = env.string(0);
        let empty = env.string(0)[0];
        let mut e = 0u32;
        loop {
            e = env.call(0, &[ent(e)])?[0];
            if !Vm::truth(e) || !(f(env.call(1, &[ent(e)])?) <= env.global_float(0)) {
                break;
            }
            if bitand(env.field_float(e, 0)?, FLAG_CLIENT) == 0.0 || f(env.call(2, &[ent(e)])?) != CLIENTTYPE_REAL {
                continue;
            }
            if !Vm::truth(env.call(3, &[ent(e), i])?[0]) {
                continue;
            }
            if !same(env, reason[0], empty) {
                let joint = if same(env, text[0], empty) { 1 } else { 2 };
                reason = env.call(C_STRCAT, &[reason, env.string(joint)])?;
                reason = env.call(C_STRCAT, &[reason, s(env.field(e, 1)?)])?;
            }
            let name = s(env.field(e, 1)?);
            text = env.call(C_STRCAT, &[text, env.string(3), name, env.string(4)])?;
            env.call(5, &[ent(e)])?;
        }
        env.call(6, &[text])?;
        Ok(Some(reason))
    }),
};

/// After a ban of `ip`: the online lists told, when asked (`dosync`) and
/// with a reason not starting with `~` (an unauthenticated banner).
fn ban_sync(env: &mut RuleEnv, a: &[[u32; 3]], reason: [u32; 3], (c_substring, c_send): (usize, usize), (s_empty, s_tilde): (usize, usize)) -> anyhow::Result<()> {
    if Vm::truth(a[3][0]) && !same(env, reason[0], env.string(s_empty)[0]) {
        let first = env.call(c_substring, &[reason, arg(0.0), arg(1.0)])?;
        if !same(env, first[0], env.string(s_tilde)[0]) {
            env.call(c_send, &[a[0], a[1], reason])?;
        }
    }
    Ok(())
}

/// `float(string ip, float bantime, string reason, float dosync)
/// ban_insert`: `ip` banned for `bantime` seconds: an existing ban
/// prolonged (false), else a free slot, or the one ending first when
/// none is free, unless that one lasts longer (false, printed); the
/// matching clients dropped, the online lists told.
pub(super) const BAN_INSERT: Rule = Rule {
    function: "ban_insert",
    cvar: "sv_rust_bans",
    code: 0x2fd326804673e27d,
    parms: &[1, 1, 1, 1],
    returns: 1,
    fields: &[],
    globals: &["ban_count", "time"],
    calls: &[
        "ban_ip##GET",
        "ban_expire##GET",
        "ban_expire##SET",
        "ban_enforce",
        "vm_substring",
        "ban_online_list_send",
        "print",
        "ban_delete",
        "str_zone_ifneeded",
        "ban_ip##SET",
        "max",
        "ban_save",
    ],
    strings: &["", "~", " could not get banned due to no free ban slot\n"],
    run: RuleRun::Acts(|env, a| {
        const G_COUNT: usize = 0;
        const G_TIME: usize = 1;
        const C_GET: usize = 1;
        let ip = a[0];
        let bantime = f32::from_bits(a[1][0]);
        let mut i = 0.0f32;
        while i < env.global_float(G_COUNT) {
            let banned = env.call(0, &[arg(i)])?;
            if same(env, banned[0], ip[0]) {
                let until = env.global_float(G_TIME) + bantime;
                if until > expire(env, C_GET, i)? {
                    env.call(2, &[arg(i), arg(env.global_float(G_TIME) + bantime)])?;
                }
                let reason = env.call(3, &[arg(i), a[2]])?;
                ban_sync(env, a, reason, (4, 5), (0, 1))?;
                return Ok(super::float(0.0));
            }
            i += 1.0;
        }
        let mut i = 0.0f32;
        while i < env.global_float(G_COUNT) {
            if env.global_float(G_TIME) > expire(env, C_GET, i)? {
                break;
            }
            i += 1.0;
        }
        if i >= BAN_MAX {
            i = 0.0;
            let mut best = expire(env, C_GET, i)?;
            let mut j = 1.0f32;
            while j < env.global_float(G_COUNT) {
                if expire(env, C_GET, j)? < best {
                    i = j;
                    best = expire(env, C_GET, i)?;
                }
                j += 1.0;
            }
        }
        if i < env.global_float(G_COUNT) && expire(env, C_GET, i)? > env.global_float(G_TIME) + bantime {
            env.call(6, &[ip, env.string(2)])?;
            return Ok(super::float(0.0));
        }
        env.call(7, &[arg(i)])?;
        env.call(2, &[arg(i), arg(env.global_float(G_TIME) + bantime)])?;
        let zoned = env.call(8, &[ip])?;
        env.call(9, &[arg(i), zoned])?;
        let count = env.call(10, &[s(env.global(G_COUNT)), arg(i + 1.0)])?;
        env.set_global(G_COUNT, count[0]);
        env.call(11, &[])?;
        let reason = env.call(3, &[arg(i), a[2]])?;
        ban_sync(env, a, reason, (4, 5), (0, 1))?;
        Ok(super::float(1.0))
    }),
};

/// `void(entity client, float bantime, float masksize, string reason)
/// ban_kick`: the client's address banned for `bantime` seconds, its
/// first `masksize` numbers (1 to 3, else all 4); an address that does
/// not parse only gets the client dropped (told why).
pub(super) const BAN_KICK: Rule = Rule {
    function: "ban_kick",
    cvar: "sv_rust_bans",
    code: 0xf9f220ad722fb7c5,
    parms: &[1, 1, 1, 1],
    returns: 0,
    fields: &["netaddress"],
    globals: &["net_ip_pref1", "net_ip_pref2", "net_ip_pref3", "net_ip_pref4"],
    calls: &["net_ip_parse", "ban_insert", "net_ip_clean", "vm_strcat", "vm_sprint", "dropclient"],
    strings: &["Kickbanned: ", "\n"],
    run: RuleRun::Acts(|env, a| {
        let client = a[0][0];
        let mask = f32::from_bits(a[2][0]);
        let address = s(env.field(client, 0)?);
        if !Vm::truth(env.call(0, &[address])?[0]) {
            let text = env.call(3, &[env.string(0), a[3], env.string(1)])?;
            env.call(4, &[ent(client), text])?;
            env.call(5, &[ent(client)])?;
            return void(env);
        }
        let prefix = if mask == 1.0 {
            0
        } else if mask == 2.0 {
            1
        } else if mask == 3.0 {
            2
        } else {
            3
        };
        env.call(1, &[s(env.global(prefix)), a[1], a[3], arg(1.0)])?;
        env.call(2, &[])?;
        void(env)
    }),
};

/// `float(string command) ban_cmd`: the ban admin commands (not in a
/// campaign): `help`; `kickban #n [seconds] [mask] [reason]` (a client
/// number from 1 to `client_max_count`); `ban ip [seconds] [reason]`;
/// `bans`; `unban n`. Whether the command was one of them, complete.
pub(super) const BAN_CMD: Rule = Rule {
    function: "ban_cmd",
    cvar: "sv_rust_bans",
    code: 0x6cfeadec1e2f3726,
    parms: &[1],
    returns: 1,
    fields: &[],
    globals: &["g_campaign", "client_max_count"],
    calls: &[
        "tokenize_console",
        "argv",
        "print",
        "vm_stof",
        "vm_edict_num",
        "cvar",
        "argv_start_index",
        "vm_strlen",
        "vm_substring",
        "ban_kick",
        "ban_insert",
        "ban_view",
        "ban_delete",
    ],
    strings: &[
        "help",
        "  kickban # n m p reason - kickban player n for m seconds, using mask size p (1 to 4)\n",
        "  ban ip m reason - ban an IP or range (incomplete IP, like 1.2.3) for m seconds\n",
        "  bans - list all existing bans\n",
        "  unban n - delete the entry #n from the bans list\n",
        "kickban",
        "g_ban_default_bantime",
        "g_ban_default_masksize",
        "",
        "ban",
        "bans",
        "unban",
    ],
    run: RuleRun::Acts(|env, a| {
        const C_ARGV: usize = 1;
        const C_STOF: usize = 3;
        const C_CVAR: usize = 5;
        let command = a[0];
        if env.global_true(0) {
            return Ok(super::float(0.0));
        }
        let argc = f(env.call(0, &[command])?);
        // Whether word 0 is string `k`.
        let is = |env: &mut RuleEnv, k: usize| -> anyhow::Result<bool> {
            let w = env.call(C_ARGV, &[arg(0.0)])?;
            Ok(same(env, w[0], env.string(k)[0]))
        };
        // `GETARG(v, d)`: the number at `at` (skipped when not 0), else
        // the default cvar `d`.
        let get = |env: &mut RuleEnv, at: &mut f32, d: usize| -> anyhow::Result<f32> {
            if argc > *at {
                let w = env.call(C_ARGV, &[arg(*at)])?;
                let v = f(env.call(C_STOF, &[w])?);
                if v != 0.0 {
                    *at += 1.0;
                    return Ok(v);
                }
            }
            Ok(f(env.call(C_CVAR, &[env.string(d)])?))
        };
        // `RESTARG(v)`: the command's text from word `at`, else "".
        let rest = |env: &mut RuleEnv, at: f32| -> anyhow::Result<[u32; 3]> {
            if !(argc > at) {
                return Ok(env.string(8));
            }
            let start = env.call(6, &[arg(at)])?;
            let length = f(env.call(7, &[command])?);
            let start2 = f(env.call(6, &[arg(at)])?);
            env.call(8, &[command, start, arg(length - start2)])
        };
        if is(env, 0)? {
            for k in 1..5 {
                env.call(2, &[env.string(k)])?;
            }
            return Ok(super::float(1.0));
        }
        if is(env, 5)? {
            if argc >= 3.0 {
                let w = env.call(C_ARGV, &[arg(2.0)])?;
                let n = f(env.call(C_STOF, &[w])?);
                if n > env.global_float(1) || n < 1.0 {
                    return Ok(super::float(1.0));
                }
                let client = env.call(4, &[arg(n)])?;
                let mut at = 3.0f32;
                let bantime = get(env, &mut at, 6)?;
                let mask = get(env, &mut at, 7)?;
                let reason = rest(env, at)?;
                env.call(9, &[client, arg(bantime), arg(mask), reason])?;
                return Ok(super::float(1.0));
            }
        } else if is(env, 9)? {
            if argc >= 2.0 {
                let ip = env.call(C_ARGV, &[arg(1.0)])?;
                let mut at = 2.0f32;
                let bantime = get(env, &mut at, 6)?;
                let reason = rest(env, at)?;
                env.call(10, &[ip, arg(bantime), reason, arg(1.0)])?;
                return Ok(super::float(1.0));
            }
        } else if is(env, 10)? {
            env.call(11, &[])?;
            return Ok(super::float(1.0));
        } else if is(env, 11)? && argc >= 2.0 {
            let w = env.call(C_ARGV, &[arg(1.0)])?;
            let who = env.call(C_STOF, &[w])?;
            env.call(12, &[who])?;
            return Ok(super::float(1.0));
        }
        Ok(super::float(0.0))
    }),
};

/// `void(void) ban_init`: outside a campaign, the bans loaded and the
/// online lists' answer handlers registered (`BAN_URIS_MAX` of them, the
/// first kept in `BAN_URI_GET`).
pub(super) const BAN_INIT: Rule = Rule {
    function: "ban_init",
    cvar: "sv_rust_bans",
    code: 0x1fa3777fa74c8f33,
    parms: &[],
    returns: 0,
    fields: &[],
    globals: &["g_campaign", "BAN_URI_GET", "BAN_URIS_MAX"],
    calls: &["ban_load", "uri_register_handler", "ban_online_list_uri_callback"],
    strings: &[],
    run: RuleRun::Acts(|env, _| {
        if env.global_true(0) {
            return void(env);
        }
        env.call(0, &[])?;
        let handler = [env.function(2), 0, 0];
        let first = env.call(1, &[handler])?;
        env.set_global(1, first[0]);
        let mut i = 1.0f32;
        while i < env.global_float(2) {
            env.call(1, &[handler])?;
            i += 1.0;
        }
        void(env)
    }),
};
