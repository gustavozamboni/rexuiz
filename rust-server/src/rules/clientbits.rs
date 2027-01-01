//! Client versions and small pieces of the players' setup: the game
//! client a player uses (`server/client_version.qc`: its score column
//! `cv` or `cvhidden`, the `clientversion` command, the bots' version,
//! a version set before the player has scores kept by a helper until
//! then), which entities have lag compensation (`antilag_have`), an
//! animation line of a model's file (`anim_parseline`), the cvar caches
//! of `player_info_init`, `spawn_init` and `player_sound_init` (which
//! also precaches the default sounds), the spectator note's update and
//! the world's spawn function. Switched by `sv_rust_client_bits`.
//!
//! Compatibility kept from the QuakeC as compiled: a version set by a
//! player without scores is kept for `self`, not for the player given;
//! the version field moves to the score column (`clientversion` is a
//! field variable, its global `.clientversion`), its old values copied
//! to the players; the animation field parameter takes 3 slots.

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

/// `FL_CLIENT`.
const FL_CLIENT: i32 = 8;
/// `VM_CLIENTTYPE_REAL`, `_BOT` and `_NOTACLIENT`.
const CLIENTTYPE_NOTACLIENT: f32 = 3.0;
const CLIENTTYPE_REAL: f32 = 1.0;
const CLIENTTYPE_BOT: f32 = 2.0;
/// `CLIENT_VERSION_*`: unknown, old Nexuiz, Nexuiz, Rexuiz, new Rexuiz,
/// a bot.
const CLIENT_VERSION_UNKNOWN: f32 = 0.0;
const CLIENT_VERSION_OLDNEXUIZ: f32 = 1.0;
const CLIENT_VERSION_NEXUIZ: f32 = 2.0;
const CLIENT_VERSION_REXUIZ: f32 = 3.0;
const CLIENT_VERSION_NEWREXUIZ: f32 = 4.0;
const CLIENT_VERSION_BOT: f32 = 7.0;
/// `SCORE_FLAG_NOCLEAR`.
const SCORE_FLAG_NOCLEAR: f32 = 16.0;

/// `void() client_version_basics_end`: the version's score column
/// registered (`cvhidden` with `sv_clientversion_hidden`, else `cv`),
/// the `clientversion` field moved to it with each real player's old
/// value copied there (when it was a field before), then the chain.
pub(super) const CLIENT_VERSION_BASICS_END: Rule = Rule {
    function: "client_version_basics_end",
    cvar: "sv_rust_client_bits",
    code: 0x8f3c2dea33c0dcac,
    parms: &[],
    returns: 0,
    fields: &["flags", "classname"],
    globals: &[".clientversion", "CLIENT_SCORE_VERSION", "client_max_count"],
    calls: &["cvar", "score_register", "scores##GETFP", "nextent", "vm_num_for_edict", "clienttype", "score_player_set", "client_version_basics_end_next"],
    strings: &["sv_clientversion_hidden", "cvhidden", "cv", "player"],
    run: RuleRun::Acts(|env, _| {
        const G_FIELD: usize = 0;
        const G_SCORE: usize = 1;
        let old = env.global(G_FIELD);
        let hidden = Vm::truth(env.call(0, &[env.string(0)])?[0]);
        let name = env.string(if hidden { 1 } else { 2 });
        let score = env.call(1, &[name, arg(SCORE_FLAG_NOCLEAR)])?;
        env.set_global(G_SCORE, score[0]);
        let field = env.call(2, &[[env.global(G_SCORE), 0, 0]])?;
        env.set_global(G_FIELD, field[0]);
        if old != 0 {
            let mut e = 0u32;
            loop {
                e = env.call(3, &[ent(e)])?[0];
                if !Vm::truth(e) || !(f(env.call(4, &[ent(e)])?) <= env.global_float(2)) {
                    break;
                }
                if bitand(env.field_float(e, 0)?, FL_CLIENT) == 0.0 || f(env.call(5, &[ent(e)])?) != CLIENTTYPE_REAL {
                    continue;
                }
                if !same(env, env.field(e, 1)?, env.string(3)[0]) {
                    continue;
                }
                let value = env.field_by_ofs(e, old)?.unwrap_or(0);
                env.call(6, &[ent(e), [env.global(G_SCORE), 0, 0], [value, 0, 0]])?;
                let value = env.field_by_ofs(e, old)?.unwrap_or(0);
                let field = env.global(G_FIELD);
                env.set_field_by_ofs(e, field, value)?;
            }
        }
        env.call(7, &[])?;
        void(env)
    }),
};

/// `void() client_version_set_delayed`: a kept version given to its
/// player once it has scores (checked every 0.1 s); the helper removed
/// then, or at once for a player no longer a real client.
pub(super) const CLIENT_VERSION_SET_DELAYED: Rule = Rule {
    function: "client_version_set_delayed",
    cvar: "sv_rust_client_bits",
    code: 0xb0ab2c8b7ab26001,
    parms: &[],
    returns: 0,
    fields: &["owner", "scorekeeper", "cnt", "clientversion", "nextthink"],
    globals: &["self", "CLIENT_SCORE_VERSION", "time"],
    calls: &["clienttype", "print", "remove", "score_player_set"],
    strings: &["client_version_set_delayed: invalid client\n"],
    run: RuleRun::Acts(|env, _| {
        let me = env.global(0);
        let owner = env.field(me, 0)?;
        if f(env.call(0, &[ent(owner)])?) != CLIENTTYPE_REAL {
            env.call(1, &[env.string(0)])?;
            env.call(2, &[ent(me)])?;
            return void(env);
        }
        let owner = env.field(me, 0)?;
        if Vm::truth(env.field(owner, 1)?) {
            let owner = env.field(me, 0)?;
            let v = env.field(me, 2)?;
            env.call(3, &[ent(owner), [env.global(1), 0, 0], [v, 0, 0]])?;
            let owner = env.field(me, 0)?;
            let v = env.field(me, 2)?;
            env.set_field(owner, 3, v)?;
            env.call(2, &[ent(me)])?;
            return void(env);
        }
        let at = env.global_float(2) + 0.1;
        env.set_field_float(me, 4, at)?;
        void(env)
    }),
};

/// `void(entity cl, string s) client_version_set`: the version named
/// `s` (`newrexuiz`, `rexuiz`, `nexuiz`, `oldnexuiz`, else unknown) in
/// `cl`'s score column and `clientversion`; for a player without scores
/// yet, kept by a `client_version_set` helper of `self` (a new one,
/// trying every 0.1 s, or the one it has).
pub(super) const CLIENT_VERSION_SET: Rule = Rule {
    function: "client_version_set",
    cvar: "sv_rust_client_bits",
    code: 0x1d05ae05c80a829d,
    parms: &[1, 1],
    returns: 0,
    fields: &["scorekeeper", "clientversion", "classname", "owner", "cnt", "think", "nextthink"],
    globals: &["self", "CLIENT_SCORE_VERSION", "time"],
    calls: &["score_player_set", "find", "spawn", "client_version_set_delayed"],
    strings: &["newrexuiz", "rexuiz", "nexuiz", "oldnexuiz", "client_version_set"],
    run: RuleRun::Acts(|env, a| {
        let (cl, s) = (a[0][0], a[1][0]);
        let v = [CLIENT_VERSION_NEWREXUIZ, CLIENT_VERSION_REXUIZ, CLIENT_VERSION_NEXUIZ, CLIENT_VERSION_OLDNEXUIZ]
            .into_iter()
            .enumerate()
            .find(|&(k, _)| same(env, s, env.string(k)[0]))
            .map_or(CLIENT_VERSION_UNKNOWN, |(_, v)| v);
        if Vm::truth(env.field(cl, 0)?) {
            env.call(0, &[ent(cl), [env.global(1), 0, 0], arg(v)])?;
            env.set_field_float(cl, 1, v)?;
            return void(env);
        }
        let mut e = 0u32;
        loop {
            e = env.call(1, &[ent(e), [env.field_ofs(2), 0, 0], env.string(4)])?[0];
            if !Vm::truth(e) {
                break;
            }
            if env.field(e, 3)? == env.global(0) {
                env.set_field_float(e, 4, v)?;
                return void(env);
            }
        }
        let e = env.call(2, &[])?[0];
        env.set_field(e, 2, env.string(4)[0])?;
        let me = env.global(0);
        env.set_field(e, 3, me)?;
        let think = env.function(3);
        env.set_field(e, 5, think)?;
        let at = env.global_float(2) + 0.1;
        env.set_field_float(e, 6, at)?;
        env.set_field_float(e, 4, v)?;
        void(env)
    }),
};

/// `float(string cmd, float tokens) client_version_cmd_client_handle`:
/// `clientversion NAME` printed and set for `self`; other commands to
/// the chain.
pub(super) const CLIENT_VERSION_CMD_CLIENT_HANDLE: Rule = Rule {
    function: "client_version_cmd_client_handle",
    cvar: "sv_rust_client_bits",
    code: 0xfa0557c59d81d228,
    parms: &[1, 1],
    returns: 1,
    fields: &["netname"],
    globals: &["self"],
    calls: &["argv", "print", "client_version_set", "client_version_cmd_client_handle_next"],
    strings: &["clientversion", "Game client for ", ": ", "\n"],
    run: RuleRun::Acts(|env, a| {
        if same(env, a[0][0], env.string(0)[0]) && f32::from_bits(a[1][0]) == 2.0 {
            let s = env.call(0, &[arg(1.0)])?;
            let me = env.global(0);
            let name = env.field(me, 0)?;
            env.call(1, &[env.string(1), [name, 0, 0], env.string(2), s, env.string(3)])?;
            env.call(2, &[ent(me), s])?;
            return Ok(super::float(1.0));
        }
        let r = env.call(3, &[a[0], a[1]])?;
        Ok(Some(r))
    }),
};

/// `void() client_version_client_connect`: a bot's version (`7`) in its
/// score column, then the chain.
pub(super) const CLIENT_VERSION_CLIENT_CONNECT: Rule = Rule {
    function: "client_version_client_connect",
    cvar: "sv_rust_client_bits",
    code: 0xd521b677c14418c1,
    parms: &[],
    returns: 0,
    fields: &[],
    globals: &["self", "CLIENT_SCORE_VERSION"],
    calls: &["clienttype", "score_player_set", "client_version_client_connect_next"],
    strings: &[],
    run: RuleRun::Acts(|env, _| {
        let me = env.global(0);
        if f(env.call(0, &[ent(me)])?) == CLIENTTYPE_BOT {
            let me = env.global(0);
            env.call(1, &[ent(me), [env.global(1), 0, 0], arg(CLIENT_VERSION_BOT)])?;
        }
        env.call(2, &[])?;
        void(env)
    }),
};

/// `void() client_version_init`: once, the version's hooks put at the
/// head of the score basics', client commands' and connections' chains.
pub(super) const CLIENT_VERSION_INIT: Rule = Rule {
    function: "client_version_init",
    cvar: "sv_rust_client_bits",
    code: 0x202704a30b1bf896,
    parms: &[],
    returns: 0,
    fields: &[],
    globals: &[
        "client_version_init_done",
        "plugin_chain_score_basics_end",
        "client_version_basics_end_next",
        "plugin_chain_cmd_client_handle",
        "client_version_cmd_client_handle_next",
        "plugin_chain_client_connect",
        "client_version_client_connect_next",
    ],
    calls: &["client_version_basics_end", "client_version_cmd_client_handle", "client_version_client_connect"],
    strings: &[],
    run: RuleRun::Acts(|env, _| {
        if env.global_true(0) {
            return void(env);
        }
        env.set_global_float(0, 1.0);
        for k in 0..3 {
            let (chain, next) = (1 + 2 * k, 2 + 2 * k);
            let head = env.global(chain);
            env.set_global(next, head);
            let hook = env.function(k);
            env.set_global(chain, hook);
        }
        void(env)
    }),
};

/// `float(entity e) antilag_have`: whether `e` has lag compensation: a
/// client's player, or an entity of the antilag chain.
pub(super) const ANTILAG_HAVE: Rule = Rule {
    function: "antilag_have",
    cvar: "sv_rust_client_bits",
    code: 0x5cec5c57a9d874dd,
    parms: &[1],
    returns: 1,
    fields: &["classname", "antilag_chain"],
    globals: &["_antilag_chain"],
    calls: &["clienttype"],
    strings: &["player"],
    run: RuleRun::Acts(|env, a| {
        let e = a[0][0];
        if f(env.call(0, &[ent(e)])?) != CLIENTTYPE_NOTACLIENT && same(env, env.field(e, 0)?, env.string(0)[0]) {
            return Ok(super::float(1.0));
        }
        let mut e0 = env.global(0);
        while Vm::truth(e0) {
            if e0 == e {
                return Ok(super::float(1.0));
            }
            e0 = env.field(e0, 1)?;
        }
        Ok(super::float(0.0))
    }),
};

/// A rule caching cvars into globals of the same names, in order.
macro_rules! cvar_cache_rule {
    ($name:ident, $function:literal, $code:literal, $doc:literal, [$($cvar:literal),*]) => {
        #[doc = $doc]
        pub(super) const $name: Rule = Rule {
            function: $function,
            cvar: "sv_rust_client_bits",
            code: $code,
            parms: &[],
            returns: 0,
            fields: &[],
            globals: &[$($cvar),*],
            calls: &["cvar"],
            strings: &[$($cvar),*],
            run: RuleRun::Acts(|env, _| {
                for k in 0..[$($cvar),*].len() {
                    let v = env.call(0, &[env.string(k)])?;
                    env.set_global(k, v[0]);
                }
                void(env)
            }),
        };
    };
}

cvar_cache_rule!(PLAYER_INFO_INIT, "player_info_init", 0x76f25cde102e8a2a, "`void() player_info_init`: `g_showenemynames` cached.", ["g_showenemynames"]);
cvar_cache_rule!(SPAWN_INIT, "spawn_init", 0x453e6fc203636fb8, "`void() spawn_init`: `g_spawn_furthest` and `g_spawn_znudge` cached.", ["g_spawn_furthest", "g_spawn_znudge"]);

/// `void() player_sound_init`: the voice flood cvars cached, the default
/// player sounds precached.
pub(super) const PLAYER_SOUND_INIT: Rule = Rule {
    function: "player_sound_init",
    cvar: "sv_rust_client_bits",
    code: 0x7a1cdb2be943207c,
    parms: &[],
    returns: 0,
    fields: &[],
    globals: &["g_voice_flood_spv", "g_voice_flood_spv_team"],
    calls: &["cvar", "player_sound_precache"],
    strings: &["g_voice_flood_spv", "g_voice_flood_spv_team", "sound/player/default.sounds"],
    run: RuleRun::Acts(|env, _| {
        for k in 0..2 {
            let v = env.call(0, &[env.string(k)])?;
            env.set_global(k, v[0]);
        }
        env.call(1, &[env.string(2)])?;
        void(env)
    }),
};

/// `void() spectator_note_update`: the spectator note sent again.
pub(super) const SPECTATOR_NOTE_UPDATE: Rule = Rule {
    function: "spectator_note_update",
    cvar: "sv_rust_client_bits",
    code: 0x4cfea836023c885,
    parms: &[],
    returns: 0,
    fields: &["SendFlags"],
    globals: &["spectator_note"],
    calls: &[],
    strings: &[],
    run: RuleRun::Acts(|env, _| {
        let note = env.global(0);
        env.set_field_float(note, 0, 1.0)?;
        void(env)
    }),
};

/// `void() spawnfunc_worldspawn`: the world set up (`world_init`).
pub(super) const SPAWNFUNC_WORLDSPAWN: Rule = Rule {
    function: "spawnfunc_worldspawn",
    cvar: "sv_rust_client_bits",
    code: 0xc392254da1118af3,
    parms: &[],
    returns: 0,
    fields: &[],
    globals: &[],
    calls: &["world_init"],
    strings: &[],
    run: RuleRun::Acts(|env, _| {
        env.call(0, &[])?;
        void(env)
    }),
};

/// `void(entity e, float animfile, .vector field) anim_parseline`: the
/// next line of `animfile` as `e`'s animation `field` (first frame,
/// frame count, frames per second); `0 1 2` for bogus values, and for a
/// line of fewer than 3 words, which also sets `anim_parseerror`.
pub(super) const ANIM_PARSELINE: Rule = Rule {
    function: "anim_parseline",
    cvar: "sv_rust_client_bits",
    code: 0xbb874bf0429f3e6d,
    parms: &[1, 1, 3],
    returns: 0,
    fields: &[],
    globals: &["anim_parseerror"],
    calls: &["fgets", "tokenize_console", "argv", "vm_stof"],
    strings: &[],
    run: RuleRun::Acts(|env, a| {
        let (e, file, field) = (a[0][0], a[1], a[2][0]);
        // `e.field = v`, the three words.
        let store = |env: &mut RuleEnv, v: [f32; 3]| -> anyhow::Result<()> {
            for (k, x) in v.into_iter().enumerate() {
                env.set_field_by_ofs(e, field + k as u32, x.to_bits())?;
            }
            Ok(())
        };
        let line = env.call(0, &[file])?;
        let c = f(env.call(1, &[line])?);
        if c < 3.0 {
            env.set_global_float(0, 1.0);
            store(env, [0.0, 1.0, 2.0])?;
            return void(env);
        }
        let mut anim = [0.0f32; 3];
        for (k, x) in anim.iter_mut().enumerate() {
            let w = env.call(2, &[arg(k as f32)])?;
            *x = f(env.call(3, &[w])?);
        }
        if anim[0] < 0.0 || anim[1] < 1.0 || anim[2] < 0.001 {
            anim = [0.0, 1.0, 2.0];
        }
        store(env, anim)?;
        void(env)
    }),
};
