//! The rest of the clients' life in `server/client.qc`: the engine's
//! kill command and level parameters, the setup of every client's
//! settings at the world's start, the checks before a connection (the
//! ban, the connections per address, the abusers), the cvars asked of a
//! new client and the waits for its answer, a player found by number or
//! name in a command, the demo marker of a record. Switched by
//! `sv_rust_client_setup`.
//!
//! Compatibility kept from the QuakeC as compiled:
//! - `SetChangeParms` keeps `parm_idlesince - time` in `parm1`;
//! - the strings compare their texts (`==` on strings), the tests of a
//!   string or an entity (`if (s)`) their reference;
//! - `client_cvars_request_wait` passes a client's number (a float)
//!   where `print` takes a string, as compiled;
//! - `TIME_ENCODE(dt)` is `floor(dt * 125 + 0.4)` in single precision.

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

/// `VM_CLIENTTYPE_REAL`.
const CLIENTTYPE_REAL: f32 = 1.0;
/// `FLAG_CLIENT`.
const FLAG_CLIENT: i32 = 8;
/// The first level parameter of a new client (`SetNewParms`): a year
/// back (366 days), its idle time.
const PARM1_NEW: f32 = -31_622_400.0;
/// `TIME_FACTOR` and the rounding of `TIME_ENCODE`.
const TIME_FACTOR: f32 = 125.0;
const TIME_ROUND: f32 = 0.4;
/// The countdown of a cvar request: 5 tries a second apart.
const REQUEST_TRIES: f32 = 5.0;

/// The next entity of a `CLIENT_FOR_EACH` walk after `e` (the flag is
/// tested by the caller), 0 at the end: `nextent` and
/// `vm_num_for_edict` are the calls `nextent` and `num`, the bound the
/// global `max`.
fn next_slot(env: &mut RuleEnv, nextent: usize, num: usize, max: usize, e: u32) -> anyhow::Result<u32> {
    let n = env.call(nextent, &[ent(e)])?[0];
    if !Vm::truth(n) {
        return Ok(0);
    }
    Ok(if f(env.call(num, &[ent(n)])?) <= env.global_float(max) { n } else { 0 })
}

/// `void(void) ClientKill`: the engine's `kill` command, a team change
/// to none (`client_team_change_kill(0)`).
pub(super) const CLIENT_KILL: Rule = Rule {
    function: "ClientKill",
    cvar: "sv_rust_client_setup",
    code: 0x9a59edf0b3281932,
    parms: &[],
    returns: 0,
    fields: &[],
    globals: &[],
    calls: &["client_team_change_kill"],
    strings: &[],
    run: RuleRun::Acts(|env, _| {
        env.call(0, &[arg(0.0)])?;
        void(env)
    }),
};

/// `void(void) SetNewParms`: a new client's level parameters: its idle
/// start a year back (`parm1`), none muted (`parm2`), no ability class
/// (`parm3`), `parm4` cleared, then the game type's own
/// (`plugin_client_parms_new`).
pub(super) const SET_NEW_PARMS: Rule = Rule {
    function: "SetNewParms",
    cvar: "sv_rust_client_setup",
    code: 0xcf3546a1d522a72e,
    parms: &[],
    returns: 0,
    fields: &[],
    globals: &["parm1", "parm2", "parm3", "parm4", "plugin_client_parms_new"],
    calls: &[],
    strings: &[],
    run: RuleRun::Acts(|env, _| {
        let next = env.global(4);
        if next == 0 {
            return Ok(None);
        }
        env.set_global_float(0, PARM1_NEW);
        for k in 1..4 {
            env.set_global_float(k, 0.0);
        }
        env.call_function(next as usize, &[])?;
        void(env)
    }),
};

/// `void(void) SetChangeParms`: the level parameters kept for the next
/// map: `parm_idlesince - time` (`parm1`), `muted` (`parm2`),
/// `ability_class` (`parm3`), then the game type's own
/// (`plugin_client_parms_change`).
pub(super) const SET_CHANGE_PARMS: Rule = Rule {
    function: "SetChangeParms",
    cvar: "sv_rust_client_setup",
    code: 0xc82949fe27062ba8,
    parms: &[],
    returns: 0,
    fields: &["parm_idlesince", "muted", "ability_class"],
    globals: &["self", "time", "parm1", "parm2", "parm3", "plugin_client_parms_change"],
    calls: &[],
    strings: &[],
    run: RuleRun::Acts(|env, _| {
        let next = env.global(5);
        if next == 0 {
            return Ok(None);
        }
        let me = env.global(0);
        let idle = env.field_float(me, 0)? - env.global_float(1);
        env.set_global_float(2, idle);
        let muted = env.field(me, 1)?;
        env.set_global(3, muted);
        let class = env.field(me, 2)?;
        env.set_global(4, class);
        env.call_function(next as usize, &[])?;
        void(env)
    }),
};

/// `void(entity e, string args, float set)
/// client_ability_hookuseswap_init`: the hook and use buttons swapped
/// for everyone (`client_ability_hookuseswap`) when registered with no
/// player.
pub(super) const CLIENT_ABILITY_HOOKUSESWAP_INIT: Rule = Rule {
    function: "client_ability_hookuseswap_init",
    cvar: "sv_rust_client_setup",
    code: 0xdec0774060e27dd5,
    parms: &[1, 1, 1],
    returns: 0,
    fields: &[],
    globals: &["client_ability_hookuseswap"],
    calls: &[],
    strings: &[],
    run: RuleRun::Acts(|env, a| {
        if !Vm::truth(a[0][0]) {
            env.set_global_float(0, 1.0);
        }
        void(env)
    }),
};

/// The cvars `client_initialize` caches, with their global's place in
/// [`CLIENT_INITIALIZE`]'s list (after `voip_setup_all` for the last
/// six).
const CACHED_BEFORE_VOIP: [(usize, usize); 5] = [(1, 1), (2, 2), (3, 3), (4, 4), (5, 5)];
const CACHED_AFTER_VOIP: [(usize, usize); 6] = [(6, 6), (7, 7), (8, 8), (9, 9), (10, 10), (11, 11)];

/// `void() client_initialize`: the clients' settings at the world's
/// start: the abuser's name (`sv_abuserplayername`, zoned once), the
/// cached cvars (kill delay, banned team changes, player limits, public
/// voice chat; after the voice setup, the timeouts, idle limits,
/// connections per address, the hook and use swap and the fog
/// interval), the fog (the world's unless set), which button hooks and
/// which uses, the `hookuseswap` ability, the client version checks.
pub(super) const CLIENT_INITIALIZE: Rule = Rule {
    function: "client_initialize",
    cvar: "sv_rust_client_setup",
    code: 0xbe79170e1c49bd90,
    parms: &[],
    returns: 0,
    fields: &["fog", "buttonuse", "button6"],
    globals: &[
        "client_abuserplayername",
        "g_balance_kill_delay",
        "g_changeteam_banned",
        "g_maxplayers",
        "g_maxplayers_spectator_blocktime",
        "g_voice_chat_public",
        "sv_timeout_number",
        "sv_maxidle",
        "sv_maxidle_forcespec",
        "sv_maxconnects_per_address",
        "g_buttons_hookuse_swap",
        "sv_foginterval",
        "client_fog",
        "BUTTON_HOOK",
        "BUTTON_USE",
        "CLIENT_ABILITY_HOOKUSESWAP",
    ],
    calls: &["cvar_string", "str_zone_ifneeded", "cvar", "voip_setup_all", "ability_register", "client_version_init", "client_ability_hookuseswap_init"],
    strings: &[
        "sv_abuserplayername",
        "g_balance_kill_delay",
        "g_changeteam_banned",
        "g_maxplayers",
        "g_maxplayers_spectator_blocktime",
        "g_voice_chat_public",
        "sv_timeout_number",
        "sv_maxidle",
        "sv_maxidle_forcespec",
        "sv_maxconnects_per_address",
        "g_buttons_hookuse_swap",
        "sv_foginterval",
        "",
        "hookuseswap",
    ],
    run: RuleRun::Acts(|env, _| {
        const G_ABUSER: usize = 0;
        const G_SWAP: usize = 10;
        const G_FOG: usize = 12;
        const G_HOOK: usize = 13;
        const G_USE: usize = 14;
        const G_ABILITY: usize = 15;
        if !env.global_true(G_ABUSER) {
            let name = env.call(0, &[env.string(0)])?;
            let zoned = env.call(1, &[name])?;
            env.set_global(G_ABUSER, zoned[0]);
        }
        for (g, s) in CACHED_BEFORE_VOIP {
            let v = env.call(2, &[env.string(s)])?;
            env.set_global(g, v[0]);
        }
        env.call(3, &[])?;
        for (g, s) in CACHED_AFTER_VOIP {
            let v = env.call(2, &[env.string(s)])?;
            env.set_global(g, v[0]);
        }
        if same(env, env.global(G_FOG), env.string(12)[0]) {
            let fog = env.field(0, 0)?;
            env.set_global(G_FOG, fog);
        }
        let (buttonuse, button6) = (env.field_ofs(1), env.field_ofs(2));
        if env.global_true(G_SWAP) {
            env.set_global(G_HOOK, buttonuse);
            env.set_global(G_USE, button6);
        } else {
            env.set_global(G_HOOK, button6);
            env.set_global(G_USE, buttonuse);
        }
        let init = [env.function(6), 0, 0];
        let class = env.call(4, &[env.string(13), init])?;
        env.set_global(G_ABILITY, class[0]);
        env.call(5, &[])?;
        void(env)
    }),
};

/// `float() client_preconnect_abort`: before `self` connects, whether
/// it is refused: not when already checked (`just_connected`); yes when
/// banned (`ban_maybe_enforce`) or over `sv_maxconnects_per_address`
/// clients from its address (told, then dropped). Otherwise it is marked
/// checked, with no team (-1), and an abuser (`abuser` 1, else -1) when
/// named `sv_abuserplayername` or when its address followed by a dot
/// starts with one of the `sv_abuser_nets` patterns (printed).
pub(super) const CLIENT_PRECONNECT_ABORT: Rule = Rule {
    function: "client_preconnect_abort",
    cvar: "sv_rust_client_setup",
    code: 0xbf04abe4008a99b4,
    parms: &[],
    returns: 1,
    fields: &["just_connected", "flags", "netaddress", "team", "abuser", "netname"],
    globals: &["self", "sv_maxconnects_per_address", "client_max_count", "client_abuserplayername"],
    calls: &["ban_maybe_enforce", "nextent", "vm_num_for_edict", "vm_strcat", "vm_sprint", "dropclient", "cvar_string", "str_car", "str_cdr", "vm_strstrofs", "print"],
    strings: &["^1Connections limit for ", " exceeded\n", "sv_abuser_nets", ".", "", "Abuser connected with address ", " and pattern ", "\n"],
    run: RuleRun::Acts(|env, _| {
        const F_JUST: usize = 0;
        const F_FLAGS: usize = 1;
        const F_ADDRESS: usize = 2;
        const F_TEAM: usize = 3;
        const F_ABUSER: usize = 4;
        const F_NETNAME: usize = 5;
        const G_MAX_PER: usize = 1;
        const G_MAX: usize = 2;
        const G_ABUSER_NAME: usize = 3;
        let me = env.global(0);
        if env.field_true(me, F_JUST)? {
            return Ok(super::float(0.0));
        }
        if Vm::truth(env.call(0, &[ent(me)])?[0]) {
            return Ok(super::float(1.0));
        }
        if env.global_float(G_MAX_PER) > 0.0 {
            let mut n = 0.0f32;
            let mut e = 0;
            loop {
                e = next_slot(env, 1, 2, G_MAX, e)?;
                if e == 0 {
                    break;
                }
                if bitand(env.field_float(e, F_FLAGS)?, FLAG_CLIENT) == 0.0 {
                    continue;
                }
                if same(env, env.field(e, F_ADDRESS)?, env.field(me, F_ADDRESS)?) {
                    n += 1.0;
                }
            }
            if n + 1.0 > env.global_float(G_MAX_PER) {
                let address = [env.field(me, F_ADDRESS)?, 0, 0];
                let text = env.call(3, &[env.string(0), address, env.string(1)])?;
                env.call(4, &[ent(me), text])?;
                env.call(5, &[ent(me)])?;
                return Ok(super::float(1.0));
            }
        }
        env.set_field_float(me, F_JUST, 1.0)?;
        env.set_field_float(me, F_TEAM, -1.0)?;
        env.set_field_float(me, F_ABUSER, -1.0)?;
        let mut tail = env.call(6, &[env.string(2)])?;
        let address = [env.field(me, F_ADDRESS)?, 0, 0];
        let check = env.call(3, &[address, env.string(3)])?;
        if same(env, env.field(me, F_NETNAME)?, env.global(G_ABUSER_NAME)) {
            env.set_field_float(me, F_ABUSER, 1.0)?;
        }
        let empty = env.string(4);
        while !same(env, tail[0], empty[0]) {
            let head = env.call(7, &[tail])?;
            tail = env.call(8, &[tail])?;
            if same(env, head[0], empty[0]) {
                continue;
            }
            if f(env.call(9, &[check, head, arg(0.0)])?) == 0.0 {
                env.set_field_float(me, F_ABUSER, 1.0)?;
                env.call(10, &[env.string(5), check, env.string(6), head, env.string(7)])?;
                break;
            }
        }
        Ok(super::float(0.0))
    }),
};

/// `void(void) client_cvars_request`: `self`'s weapon priority reset to
/// the complete default order, its waiting entity (if any) taken out of
/// the chain of waits and removed; a real client is then asked for its
/// cvars (`client_cvars_request_send`) and a new wait joins the chain:
/// 5 tries, a second apart (`client_cvars_request_wait`).
pub(super) const CLIENT_CVARS_REQUEST: Rule = Rule {
    function: "client_cvars_request",
    cvar: "sv_rust_client_setup",
    code: 0x721be4e7136b8dc9,
    parms: &[],
    returns: 0,
    fields: &["cvar_cl_weaponpriority", "owner", "enemy", "think", "cnt", "nextthink"],
    globals: &["self", "client_cvars_request_wait_chain", "time"],
    calls: &["str_unzone_ifneeded", "weapon_fix_order_force_complete", "str_zone_ifneeded", "remove", "clienttype", "client_cvars_request_send", "spawn", "client_cvars_request_wait"],
    strings: &[""],
    run: RuleRun::Acts(|env, _| {
        const F_PRIORITY: usize = 0;
        const F_OWNER: usize = 1;
        const F_ENEMY: usize = 2;
        const F_THINK: usize = 3;
        const F_CNT: usize = 4;
        const F_NEXTTHINK: usize = 5;
        const G_CHAIN: usize = 1;
        let me = env.global(0);
        let old = [env.field(me, F_PRIORITY)?, 0, 0];
        env.call(0, &[old])?;
        let order = env.call(1, &[env.string(0)])?;
        let zoned = env.call(2, &[order])?;
        env.set_field(me, F_PRIORITY, zoned[0])?;
        let chain = env.global(G_CHAIN);
        if env.field(chain, F_OWNER)? == me {
            let e = chain;
            let next = env.field(chain, F_ENEMY)?;
            env.set_global(G_CHAIN, next);
            env.call(3, &[ent(e)])?;
        } else {
            let mut e = chain;
            loop {
                let next = env.field(e, F_ENEMY)?;
                if !Vm::truth(next) {
                    break;
                }
                if env.field(next, F_OWNER)? == me {
                    let after = env.field(next, F_ENEMY)?;
                    env.set_field(e, F_ENEMY, after)?;
                    env.call(3, &[ent(next)])?;
                    break;
                }
                e = next;
            }
        }
        if f(env.call(4, &[ent(me)])?) != CLIENTTYPE_REAL {
            return void(env);
        }
        env.call(5, &[ent(me)])?;
        let e = env.call(6, &[])?[0];
        let chain = env.global(G_CHAIN);
        env.set_field(e, F_ENEMY, chain)?;
        env.set_field(e, F_OWNER, me)?;
        env.set_global(G_CHAIN, e);
        let wait = env.function(7);
        env.set_field(e, F_THINK, wait)?;
        env.set_field_float(e, F_CNT, REQUEST_TRIES)?;
        let at = env.global_float(2) + 1.0;
        env.set_field_float(e, F_NEXTTHINK, at)?;
        void(env)
    }),
};

/// `void(void) client_cvars_request_wait`: each second after a client
/// was asked for its cvars (`self` the wait, `owner` the client, `cnt`
/// the tries left): asked again while it has no answer (`clid` unset)
/// and tries are left; with none left, told to reconnect (at 0) or, a
/// real client, dropped (below); once answered or dropped, the wait
/// leaves the chain and is removed.
pub(super) const CLIENT_CVARS_REQUEST_WAIT: Rule = Rule {
    function: "client_cvars_request_wait",
    cvar: "sv_rust_client_setup",
    code: 0x824963fc1b5ea238,
    parms: &[],
    returns: 0,
    fields: &["nextthink", "cnt", "owner", "clid", "enemy"],
    globals: &["self", "time", "client_cvars_request_wait_chain"],
    calls: &["clienttype", "vm_num_for_edict", "print", "dropclient", "remove", "vm_ftos", "stuffcmd", "client_cvars_request_send"],
    strings: &["", "client #", " don't answer to requests, dropping\n", "requesting reconnect for client #", "\n", "disconnect;reconnect\n", "requesting cvars for client #"],
    run: RuleRun::Acts(|env, _| {
        const F_NEXTTHINK: usize = 0;
        const F_CNT: usize = 1;
        const F_OWNER: usize = 2;
        const F_CLID: usize = 3;
        const F_ENEMY: usize = 4;
        const G_CHAIN: usize = 2;
        let me = env.global(0);
        let at = env.global_float(1) + 1.0;
        env.set_field_float(me, F_NEXTTHINK, at)?;
        let cnt = env.field_float(me, F_CNT)? - 1.0;
        env.set_field_float(me, F_CNT, cnt)?;
        let empty = env.string(0)[0];
        let owner = env.field(me, F_OWNER)?;
        let answered = !same(env, env.field(owner, F_CLID)?, empty);
        if !(answered || env.field_float(me, F_CNT)? <= 0.0) {
            let owner = env.field(me, F_OWNER)?;
            let num = env.call(1, &[ent(owner)])?;
            let text = env.call(5, &[num])?;
            env.call(2, &[env.string(6), text, env.string(4)])?;
            let owner = env.field(me, F_OWNER)?;
            env.call(7, &[ent(owner)])?;
            return void(env);
        }
        let owner = env.field(me, F_OWNER)?;
        if same(env, env.field(owner, F_CLID)?, empty) && env.field_float(me, F_CNT)? <= 0.0 {
            if env.field_float(me, F_CNT)? <= -1.0 {
                let owner = env.field(me, F_OWNER)?;
                if f(env.call(0, &[ent(owner)])?) == CLIENTTYPE_REAL {
                    let owner = env.field(me, F_OWNER)?;
                    // As compiled: the number itself passed as a string.
                    let num = env.call(1, &[ent(owner)])?;
                    env.call(2, &[env.string(1), num, env.string(2)])?;
                    let owner = env.field(me, F_OWNER)?;
                    env.call(3, &[ent(owner)])?;
                }
            } else {
                let owner = env.field(me, F_OWNER)?;
                let num = env.call(1, &[ent(owner)])?;
                let text = env.call(5, &[num])?;
                env.call(2, &[env.string(3), text, env.string(4)])?;
                let owner = env.field(me, F_OWNER)?;
                env.call(6, &[ent(owner), env.string(5)])?;
                return void(env);
            }
        }
        let chain = env.global(G_CHAIN);
        if chain == me {
            let next = env.field(chain, F_ENEMY)?;
            env.set_global(G_CHAIN, next);
        } else {
            let mut e = chain;
            loop {
                let next = env.field(e, F_ENEMY)?;
                if !Vm::truth(next) {
                    break;
                }
                if next == me {
                    let after = env.field(me, F_ENEMY)?;
                    env.set_field(e, F_ENEMY, after)?;
                    break;
                }
                e = next;
            }
        }
        env.call(4, &[ent(me)])?;
        void(env)
    }),
};

/// `entity(float tokens, float idx) client_entity_from_argv`: the client
/// a command names from word `idx` of `tokens`: `#n` (or `#` then `n`,
/// the next word) by its entity number, a client only; otherwise by its
/// name, exactly, then with colours removed, when only one client has
/// it. `client_entity_from_argv_firsttoken` is left at the word after
/// the name (-1 when there are no words left). The world when none.
pub(super) const CLIENT_ENTITY_FROM_ARGV: Rule = Rule {
    function: "client_entity_from_argv",
    cvar: "sv_rust_client_setup",
    code: 0xc51d86777f050ea2,
    parms: &[1, 1],
    returns: 1,
    fields: &["flags", "netname"],
    globals: &["client_entity_from_argv_firsttoken", "client_max_count"],
    calls: &["argv", "vm_substring", "vm_stof", "vm_ftos", "vm_edict_num", "nextent", "vm_num_for_edict", "vm_strdecolorize"],
    strings: &["#", ""],
    run: RuleRun::Acts(|env, a| {
        const F_FLAGS: usize = 0;
        const F_NETNAME: usize = 1;
        const G_FIRST: usize = 0;
        const G_MAX: usize = 1;
        let tokens = f32::from_bits(a[0][0]);
        let mut idx = f32::from_bits(a[1][0]);
        env.set_global_float(G_FIRST, -1.0);
        let world = Ok(Some([0, 0, 0]));
        if !(tokens > idx) {
            return world;
        }
        let word = env.call(0, &[arg(idx)])?;
        let first = env.call(1, &[word, arg(0.0), arg(1.0)])?;
        if same(env, first[0], env.string(0)[0]) {
            let word = env.call(0, &[arg(idx)])?;
            let mut s = env.call(1, &[word, arg(1.0), arg(-1.0)])?;
            idx += 1.0;
            if same(env, s[0], env.string(1)[0]) && tokens > idx {
                s = env.call(0, &[arg(idx)])?;
                idx += 1.0;
            }
            env.set_global_float(G_FIRST, idx);
            let n = env.call(2, &[s])?;
            let back = env.call(3, &[n])?;
            if !same(env, s[0], back[0]) {
                return world;
            }
            let n = env.call(2, &[s])?;
            let e = env.call(4, &[n])?[0];
            if bitand(env.field_float(e, F_FLAGS)?, FLAG_CLIENT) != 0.0 {
                return Ok(Some([e, 0, 0]));
            }
            return world;
        }
        let mut s = env.call(0, &[arg(idx)])?;
        idx += 1.0;
        env.set_global_float(G_FIRST, idx);
        for decolorized in [false, true] {
            if decolorized {
                s = env.call(7, &[s])?;
            }
            let (mut n, mut found, mut head) = (0.0f32, 0u32, 0u32);
            loop {
                head = next_slot(env, 5, 6, G_MAX, head)?;
                if head == 0 {
                    break;
                }
                if bitand(env.field_float(head, F_FLAGS)?, FLAG_CLIENT) == 0.0 {
                    continue;
                }
                let name = env.field(head, F_NETNAME)?;
                let name = if decolorized { env.call(7, &[[name, 0, 0]])?[0] } else { name };
                if same(env, name, s[0]) {
                    found = head;
                    n += 1.0;
                }
            }
            if n == 1.0 {
                return Ok(Some([found, 0, 0]));
            }
        }
        world
    }),
};

/// `void(entity pl, float tstart, float dt) client_write_recordmarker`:
/// a record's marker in `pl`'s demo (for demotc-race-record-extractor):
/// `//<GAME TYPE> RECORD SET <time> <tstart> <dt>`.
pub(super) const CLIENT_WRITE_RECORDMARKER: Rule = Rule {
    function: "client_write_recordmarker",
    cvar: "sv_rust_client_setup",
    code: 0xfef0a136a899639f,
    parms: &[1, 1, 1],
    returns: 0,
    fields: &[],
    globals: &["game_type"],
    calls: &["game_type_name", "vm_strtoupper", "floor", "time_mmsssss", "vm_strcat", "vm_ftos", "stuffcmd"],
    strings: &["//", " RECORD SET ", " ", "\n"],
    run: RuleRun::Acts(|env, a| {
        let pl = a[0][0];
        let (tstart, dt) = (f32::from_bits(a[1][0]), f32::from_bits(a[2][0]));
        let name = env.call(0, &[[env.global(0), 0, 0]])?;
        let upper = env.call(1, &[name])?;
        let encoded = env.call(2, &[arg(dt * TIME_FACTOR + TIME_ROUND)])?;
        let time = env.call(3, &[encoded])?;
        let head = env.call(4, &[env.string(0), upper, env.string(1), time])?;
        let start = env.call(5, &[arg(tstart)])?;
        let length = env.call(5, &[arg(dt)])?;
        let line = env.call(4, &[head, env.string(2), start, env.string(2), length, env.string(3)])?;
        env.call(6, &[ent(pl), line])?;
        void(env)
    }),
};
