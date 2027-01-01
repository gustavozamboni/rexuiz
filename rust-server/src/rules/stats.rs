//! The match statistics (`server/stat.qc`): with `sv_stat`, each
//! player's name, play time, score and weapon accuracy kept in a
//! database during the match, then sent as JSON to `sv_stat_url` (or
//! printed with `sv_stat_debug`) when the server shuts down. Switched by
//! `sv_rust_stats`; `stat_frag_add` and `stat_player_score` run under
//! `sv_rust_score_helpers`, `stat_player_index_by_id` under
//! `sv_rust_print`.
//!
//! Compatibility kept from the QuakeC as compiled:
//! - every text is built by the same calls in the same order, so the
//!   temporary strings are the same;
//! - `if (x)` on a float tests its bits (-0 is true), on a string or an
//!   entity its reference;
//! - the weapons counted are 1 to 39 (`WEAPON_FIRST` to
//!   `WEAPON_COUNT_EXTRA - 1`), a spawned extra weapon tested on
//!   `weapons_extra`, a starting extra weapon on `weapons`.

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

/// A string result as an argument.
fn s(v: u32) -> [u32; 3] {
    [v, 0, 0]
}

/// `VM_CLIENTTYPE_BOT`.
const CLIENTTYPE_BOT: f32 = 2.0;
/// `FLAG_CLIENT`.
const FLAG_CLIENT: i32 = 8;
/// `WEAPON_FIRST` and `WEAPON_COUNT_EXTRA`.
const WEAPON_FIRST: f32 = 1.0;
const WEAPON_COUNT_EXTRA: f32 = 40.0;
/// `URI_GET_DISCARD`: a posted answer not read.
const URI_GET_DISCARD: f32 = 0.0;

/// Field `ofs` of `e` (an array accessor's answer): past the entity's
/// fields the QuakeC stops with its error.
fn field_at(env: &RuleEnv, e: u32, ofs: u32) -> anyhow::Result<u32> {
    match env.field_by_ofs(e, ofs)? {
        Some(v) => Ok(v),
        None => anyhow::bail!("field {ofs} past the entity's fields"),
    }
}

/// `void(void) stat_client_connect`: a bot connecting gets an id
/// (`BOTCLIENTID<entity number>`) and its statistics when
/// `sv_stat_bots` is set, then the next connection hook runs.
pub(super) const STAT_CLIENT_CONNECT: Rule = Rule {
    function: "stat_client_connect",
    cvar: "sv_rust_stats",
    code: 0xfcaf641cdf26cd6a,
    parms: &[],
    returns: 0,
    fields: &["clid"],
    globals: &["self", "sv_stat_bots", "stat_client_connect_next"],
    calls: &["clienttype", "vm_num_for_edict", "vm_ftos", "vm_strcat", "str_zone_ifneeded", "stat_player_add"],
    strings: &["", "BOTCLIENTID"],
    run: RuleRun::Acts(|env, _| {
        let next = env.global(2);
        if next == 0 {
            return Ok(None);
        }
        let me = env.global(0);
        let bot = f(env.call(0, &[ent(me)])?) == CLIENTTYPE_BOT;
        if bot && env.global_true(1) && same(env, env.field(me, 0)?, env.string(0)[0]) {
            let n = env.call(1, &[ent(me)])?;
            let t = env.call(2, &[n])?;
            let id = env.call(3, &[env.string(1), t])?;
            let id = env.call(4, &[id])?;
            env.set_field(me, 0, id[0])?;
            env.call(5, &[ent(me)])?;
        }
        env.call_function(next as usize, &[])?;
        void(env)
    }),
};

/// `void(void) stat_init`: at the world's start, no statistics in a
/// single team, single player or campaign game; otherwise a database
/// when `sv_stat` is set (else `stat_db` -1), `sv_stat_bots` cached, and
/// [`STAT_CLIENT_CONNECT`] chained to the connection hooks.
pub(super) const STAT_INIT: Rule = Rule {
    function: "stat_init",
    cvar: "sv_rust_stats",
    code: 0x5eee21d8f3c8837f,
    parms: &[],
    returns: 0,
    fields: &[],
    globals: &["team_teams", "g_maxplayers", "g_campaign", "stat_db", "sv_stat_bots", "stat_client_connect_next", "plugin_chain_client_connect"],
    calls: &["cvar", "db_create", "stat_client_connect"],
    strings: &["sv_stat", "sv_stat_bots"],
    run: RuleRun::Acts(|env, _| {
        if env.global_float(0) == 1.0 || env.global_float(1) == 1.0 || env.global_true(2) {
            return void(env);
        }
        env.set_global_float(3, -1.0);
        if !Vm::truth(env.call(0, &[env.string(0)])?[0]) {
            return void(env);
        }
        let db = env.call(1, &[])?;
        env.set_global(3, db[0]);
        let bots = env.call(0, &[env.string(1)])?;
        env.set_global(4, bots[0]);
        let chain = env.global(6);
        env.set_global(5, chain);
        let hook = env.function(2);
        env.set_global(6, hook);
        void(env)
    }),
};

/// `void(entity plr) stat_player_add`: `plr`'s statistics kept (not
/// after the match, nor without an id): its place in the list (added,
/// with its id, name and index, when new), its score (with a score
/// keeper and scores), its play time, and for each weapon it fired its
/// shots and hits.
pub(super) const STAT_PLAYER_ADD: Rule = Rule {
    function: "stat_player_add",
    cvar: "sv_rust_stats",
    code: 0xd5c60f0995c65ba2,
    parms: &[1],
    returns: 0,
    fields: &["clid", "netname", "scorekeeper", "play_time"],
    globals: &["stat_db", "map_finished", "stat_players_count", "score_have_score", "SP_SCORE"],
    calls: &["vm_ftos", "vm_strcat", "db_get", "db_put", "scores##GETFP", "bullets_fired##GETFP", "bullets_hit##GETFP"],
    strings: &["", "player/", "/id", "/name", "/index", "/score", "/time", "/accuracy_shots/", "/accuracy_hits/"],
    run: RuleRun::Acts(|env, a| {
        const F_CLID: usize = 0;
        const F_NETNAME: usize = 1;
        const F_SCOREKEEPER: usize = 2;
        const F_PLAY_TIME: usize = 3;
        const G_DB: usize = 0;
        const G_COUNT: usize = 2;
        const C_FTOS: usize = 0;
        const C_STRCAT: usize = 1;
        const C_PUT: usize = 3;
        let plr = a[0][0];
        if env.global_float(G_DB) < 0.0 || env.global_true(1) {
            return void(env);
        }
        if same(env, env.field(plr, F_CLID)?, env.string(0)[0]) {
            return void(env);
        }
        // The key `player/<i><suffix>`.
        let key = |env: &mut RuleEnv, i: f32, suffix: usize| -> anyhow::Result<[u32; 3]> {
            let t = env.call(C_FTOS, &[arg(i)])?;
            env.call(C_STRCAT, &[env.string(1), t, env.string(suffix)])
        };
        let put = |env: &mut RuleEnv, k: [u32; 3], v: [u32; 3]| -> anyhow::Result<()> {
            env.call(C_PUT, &[s(env.global(G_DB)), k, v])?;
            Ok(())
        };
        let mut i = 0.0f32;
        while i < env.global_float(G_COUNT) {
            let k = key(env, i, 2)?;
            let id = env.call(2, &[s(env.global(G_DB)), k])?;
            if same(env, id[0], env.field(plr, F_CLID)?) {
                break;
            }
            i += 1.0;
        }
        if i == env.global_float(G_COUNT) {
            env.set_global_float(G_COUNT, env.global_float(G_COUNT) + 1.0);
            let k = key(env, i, 2)?;
            put(env, k, s(env.field(plr, F_CLID)?))?;
            let k = key(env, i, 3)?;
            put(env, k, s(env.field(plr, F_NETNAME)?))?;
            let k = env.call(C_STRCAT, &[env.string(1), s(env.field(plr, F_CLID)?), env.string(4)])?;
            let v = env.call(C_FTOS, &[arg(i)])?;
            put(env, k, v)?;
        }
        if env.field_true(plr, F_SCOREKEEPER)? && env.global_true(3) {
            let k = key(env, i, 5)?;
            let keeper = env.field(plr, F_SCOREKEEPER)?;
            let ofs = env.call(4, &[s(env.global(4))])?[0];
            let score = field_at(env, keeper, ofs)?;
            let v = env.call(C_FTOS, &[s(score)])?;
            put(env, k, v)?;
        }
        let k = key(env, i, 6)?;
        let v = env.call(C_FTOS, &[s(env.field(plr, F_PLAY_TIME)?)])?;
        put(env, k, v)?;
        let mut w = WEAPON_FIRST;
        while w < WEAPON_COUNT_EXTRA {
            let ofs = env.call(5, &[arg(w)])?[0];
            if f32::from_bits(field_at(env, plr, ofs)?) > 0.0 {
                for (suffix, accessor) in [(7, 5), (8, 6)] {
                    let t = env.call(C_FTOS, &[arg(i)])?;
                    let tw = env.call(C_FTOS, &[arg(w)])?;
                    let k = env.call(C_STRCAT, &[env.string(1), t, env.string(suffix), tw])?;
                    let ofs = env.call(accessor, &[arg(w)])?[0];
                    let v = env.call(C_FTOS, &[s(field_at(env, plr, ofs)?)])?;
                    put(env, k, v)?;
                }
            }
            w += 1.0;
        }
        void(env)
    }),
};

/// `string(void) stat_weapon_list`: the weapons of the match as JSON,
/// `[[number, "name"], ...]`: those spawned on the map or given at the
/// start.
pub(super) const STAT_WEAPON_LIST: Rule = Rule {
    function: "stat_weapon_list",
    cvar: "sv_rust_stats",
    code: 0x3699e5577baaeba7,
    parms: &[],
    returns: 1,
    fields: &["weapons", "weapons_extra", "netname"],
    globals: &["weapon_spawned_list", "weapon_spawned_extra_list", "player_start_weapons", "player_start_weapons_extra"],
    calls: &["weapon_info", "vm_strcat", "vm_ftos"],
    strings: &["[", ", ", ", \"", "\"]", "]"],
    run: RuleRun::Acts(|env, _| {
        let mut json = env.string(0);
        let mut comma = false;
        let mut w = WEAPON_FIRST;
        while w < WEAPON_COUNT_EXTRA {
            let e = env.call(0, &[arg(w)])?[0];
            let listed = |env: &RuleEnv, field: usize, global: usize| -> anyhow::Result<bool> {
                Ok(bitand(env.field_float(e, field)?, env.global_float(global) as i32) != 0.0)
            };
            let kept = listed(env, 0, 0)? || listed(env, 1, 1)? || listed(env, 0, 2)? || listed(env, 0, 3)?;
            if kept {
                if comma {
                    json = env.call(1, &[json, env.string(1)])?;
                } else {
                    comma = true;
                }
                let t = env.call(2, &[arg(w)])?;
                let name = s(env.field(e, 2)?);
                json = env.call(1, &[json, env.string(0), t, env.string(2), name, env.string(3)])?;
            }
            w += 1.0;
        }
        let json = env.call(1, &[json, env.string(4)])?;
        Ok(Some(json))
    }),
};

/// `string(float i) stat_player_accuracy`: player `i`'s accuracy as
/// JSON, `[[weapon, shots, hits], ...]`, for the weapons it fired.
pub(super) const STAT_PLAYER_ACCURACY: Rule = Rule {
    function: "stat_player_accuracy",
    cvar: "sv_rust_stats",
    code: 0x50e01d8d631d02d1,
    parms: &[1],
    returns: 1,
    fields: &[],
    globals: &["stat_db"],
    calls: &["vm_ftos", "vm_strcat", "db_get", "vm_stof"],
    strings: &["[", "player/", "/accuracy_shots/", "/accuracy_hits/", ", ", "]"],
    run: RuleRun::Acts(|env, a| {
        let i = a[0];
        let mut json = env.string(0);
        let mut comma = false;
        let mut w = WEAPON_FIRST;
        // The number kept at `player/<i><suffix><w>`.
        let read = |env: &mut RuleEnv, w: f32, suffix: usize| -> anyhow::Result<[u32; 3]> {
            let t = env.call(0, &[i])?;
            let tw = env.call(0, &[arg(w)])?;
            let k = env.call(1, &[env.string(1), t, env.string(suffix), tw])?;
            let v = env.call(2, &[s(env.global(0)), k])?;
            env.call(3, &[v])
        };
        while w < WEAPON_COUNT_EXTRA {
            let shots = read(env, w, 2)?;
            if Vm::truth(shots[0]) {
                if comma {
                    json = env.call(1, &[json, env.string(4)])?;
                } else {
                    comma = true;
                }
                let hits = read(env, w, 3)?;
                let tw = env.call(0, &[arg(w)])?;
                let ts = env.call(0, &[shots])?;
                let th = env.call(0, &[hits])?;
                json = env.call(1, &[json, env.string(0), tw, env.string(4), ts, env.string(4), th, env.string(5)])?;
            }
            w += 1.0;
        }
        let json = env.call(1, &[json, env.string(5)])?;
        Ok(Some(json))
    }),
};

/// `string(void) stat_player_list`: the players as JSON, one a line:
/// `["id", "name", time, score, accuracy]`.
pub(super) const STAT_PLAYER_LIST: Rule = Rule {
    function: "stat_player_list",
    cvar: "sv_rust_stats",
    code: 0x7bdd8f43f1d849f6,
    parms: &[],
    returns: 1,
    fields: &[],
    globals: &["stat_players_count", "stat_db"],
    calls: &["vm_strcat", "vm_ftos", "db_get", "uri_escape", "stat_player_score", "stat_player_accuracy"],
    strings: &["[", ",\n", "\n", "player/", "/id", "/name", "    [\"", "\", \"", "\", ", "/time", ", ", "]", "\n  ]"],
    run: RuleRun::Acts(|env, _| {
        let mut json = env.string(0);
        let mut i = 0.0f32;
        // The text kept at `player/<i><suffix>`.
        let read = |env: &mut RuleEnv, i: f32, suffix: usize| -> anyhow::Result<[u32; 3]> {
            let t = env.call(1, &[arg(i)])?;
            let k = env.call(0, &[env.string(3), t, env.string(suffix)])?;
            env.call(2, &[s(env.global(1)), k])
        };
        while i < env.global_float(0) {
            json = env.call(0, &[json, env.string(if Vm::truth(i.to_bits()) { 1 } else { 2 })])?;
            let id = read(env, i, 4)?;
            let id = env.call(3, &[id])?;
            let name = read(env, i, 5)?;
            let name = env.call(3, &[name])?;
            json = env.call(0, &[json, env.string(6), id, env.string(7), name, env.string(8)])?;
            let time = read(env, i, 9)?;
            json = env.call(0, &[json, time, env.string(10)])?;
            let score = env.call(4, &[arg(i)])?;
            let accuracy = env.call(5, &[arg(i)])?;
            json = env.call(0, &[json, score, env.string(10), accuracy, env.string(11)])?;
            i += 1.0;
        }
        let json = env.call(0, &[json, env.string(12)])?;
        Ok(Some(json))
    }),
};

/// `string(void) stat_to_json`: the match's statistics as JSON: the map,
/// the server's id (`sv_stat_server_id`), the game and rank types, the
/// players, the weapons, the frags (`[killer, victim]` indexes).
pub(super) const STAT_TO_JSON: Rule = Rule {
    function: "stat_to_json",
    cvar: "sv_rust_stats",
    code: 0xa7f2dd2cf1cb0df,
    parms: &[],
    returns: 1,
    fields: &[],
    globals: &["mapname", "game_type", "stat_frags_count", "stat_db"],
    calls: &["uri_escape", "cvar_string", "vm_strcat", "game_type_name", "rank_type", "stat_player_list", "stat_weapon_list", "vm_ftos", "db_get", "str_car", "vm_stof", "str_cdr"],
    strings: &[
        "{\n",
        "sv_stat_server_id",
        "  \"map\": \"",
        "\",\n",
        "  \"server_id\": \"",
        "  \"game_type\": \"",
        "  \"rank_type\": \"",
        "  \"players\": ",
        ",\n",
        "  \"weapons\": ",
        "  \"frags\": [\n    ",
        ", ",
        "",
        "frags/",
        "[",
        "]",
        "\n  ]\n",
        "}\n",
    ],
    run: RuleRun::Acts(|env, _| {
        const C_ESCAPE: usize = 0;
        const C_STRCAT: usize = 2;
        const C_FTOS: usize = 7;
        const C_STOF: usize = 10;
        let mut json = env.string(0);
        let map = env.call(C_ESCAPE, &[s(env.global(0))])?;
        let id = env.call(1, &[env.string(1)])?;
        let id = env.call(C_ESCAPE, &[id])?;
        json = env.call(C_STRCAT, &[json, env.string(2), map, env.string(3), env.string(4), id, env.string(3)])?;
        let game = env.call(3, &[s(env.global(1))])?;
        let game = env.call(C_ESCAPE, &[game])?;
        let rank = env.call(4, &[])?;
        let rank = env.call(C_ESCAPE, &[rank])?;
        json = env.call(C_STRCAT, &[json, env.string(5), game, env.string(3), env.string(6), rank, env.string(3)])?;
        json = env.call(C_STRCAT, &[json, env.string(7)])?;
        let players = env.call(5, &[])?;
        json = env.call(C_STRCAT, &[json, players])?;
        json = env.call(C_STRCAT, &[json, env.string(8)])?;
        json = env.call(C_STRCAT, &[json, env.string(9)])?;
        let weapons = env.call(6, &[])?;
        json = env.call(C_STRCAT, &[json, weapons])?;
        json = env.call(C_STRCAT, &[json, env.string(8)])?;
        json = env.call(C_STRCAT, &[json, env.string(10)])?;
        let mut i = 0.0f32;
        while i < env.global_float(2) {
            json = env.call(C_STRCAT, &[json, env.string(if Vm::truth(i.to_bits()) { 11 } else { 12 })])?;
            let t = env.call(C_FTOS, &[arg(i)])?;
            let k = env.call(C_STRCAT, &[env.string(13), t])?;
            let frag = env.call(8, &[s(env.global(3)), k])?;
            let killer = env.call(9, &[frag])?;
            let killer = env.call(C_STOF, &[killer])?;
            let victim = env.call(11, &[frag])?;
            let victim = env.call(C_STOF, &[victim])?;
            let killer = env.call(C_FTOS, &[killer])?;
            let victim = env.call(C_FTOS, &[victim])?;
            json = env.call(C_STRCAT, &[json, env.string(14), killer, env.string(11), victim, env.string(15)])?;
            i += 1.0;
        }
        json = env.call(C_STRCAT, &[json, env.string(16)])?;
        let json = env.call(C_STRCAT, &[json, env.string(17)])?;
        Ok(Some(json))
    }),
};

/// `void(void) stat_shutdown`: when the server shuts down with
/// statistics on, each player's kept a last time, then the JSON printed
/// (`sv_stat_debug`) and posted to `sv_stat_url` (its answer not read).
pub(super) const STAT_SHUTDOWN: Rule = Rule {
    function: "stat_shutdown",
    cvar: "sv_rust_stats",
    code: 0x776c4d160487936,
    parms: &[],
    returns: 0,
    fields: &["flags", "classname"],
    globals: &["stat_db", "client_max_count"],
    calls: &["cvar_string", "nextent", "vm_num_for_edict", "stat_player_add", "stat_to_json", "cvar", "print", "uri_post"],
    strings: &["sv_stat_url", "player", "sv_stat_debug", "", "application/json"],
    run: RuleRun::Acts(|env, _| {
        if env.global_float(0) < 0.0 {
            return void(env);
        }
        let url = env.call(0, &[env.string(0)])?;
        let mut e = 0u32;
        loop {
            e = env.call(1, &[ent(e)])?[0];
            if !Vm::truth(e) || !(f(env.call(2, &[ent(e)])?) <= env.global_float(1)) {
                break;
            }
            if bitand(env.field_float(e, 0)?, FLAG_CLIENT) != 0.0 && env.field_is(e, 1, b"player")? {
                env.call(3, &[ent(e)])?;
            }
        }
        let json = env.call(4, &[])?;
        if Vm::truth(env.call(5, &[env.string(2)])?[0]) {
            env.call(6, &[json])?;
        }
        if !same(env, url[0], env.string(3)[0]) {
            env.call(7, &[url, super::arg(URI_GET_DISCARD), env.string(4), json])?;
        }
        void(env)
    }),
};
