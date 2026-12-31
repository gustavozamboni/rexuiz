//! The end of match map vote (`server/map_vote.qc`): the maps offered
//! (suggestions, then the map list), the clients' votes, what is sent
//! to them, the count and the decision (the top two kept, a winner).
//! Switched by `sv_rust_map_vote`; `map_vote_think`, which runs it
//! each frame, is in `score.rs` (`sv_rust_check_rules`).
//!
//! Each rule names the same fields, globals, calls and strings (the
//! lists below), so their indices are this module's constants. The
//! vote's arrays (`map_vote_maps[]`, …) are read and written through
//! the compiler's accessors (`##GET`, `##SET`), as the QuakeC does.
//! Every client walk sets `other` to each entity it visits, as
//! `CLIENT_FOR_EACH` does.

use super::{arg, ent};
use crate::vm::{Rule, RuleEnv, RuleRun, Vm};
use rexuiz_game::quakec::{bitand, bitor};

/// A void function's return: its first return slot unchanged.
macro_rules! void {
    ($env:expr) => {
        Ok(Some([$env.vm.globals[0]; 3]))
    };
}

const FIELDS: &[&str] = &["flags", "impulse", "mapvote", "SendFlags"];
const FLAGS: usize = 0;
const IMPULSE: usize = 1;
const MAPVOTE: usize = 2;
const SEND_FLAGS: usize = 3;

const GLOBALS: &[&str] = &[
    "other",
    "client_max_count",
    "map_vote_count",
    "map_vote_count_real",
    "map_vote_maxlen",
    "map_vote_suggestion_ptr",
    "map_vote_initialized",
    "map_vote_detail",
    "map_vote_abstain",
    "map_vote_keeptwotime",
    "map_vote_timeout",
    "map_vote_message",
    "map_vote_voters",
    "map_vote_ent",
    "map_vote_run",
    // Kept for the indices below; read by `score.rs`'s `map_vote_think`.
    "map_vote_nextthink",
    "time",
    "self",
    "msg_entity",
    "MSG_ONE",
    "SVC_TEMPENTITY",
    "MSG_ENTITY",
    "map_info_map_image",
    "rm_game_type_vote_run",
    "rm_active",
    "map_already_changed",
    "map_intermission_running",
    "player_count",
    "random_selection_chosen_float",
    "random_selection_best_priority",
];
const G_OTHER: usize = 0;
const G_CLIENT_MAX: usize = 1;
const G_COUNT: usize = 2;
const G_COUNT_REAL: usize = 3;
const G_MAXLEN: usize = 4;
const G_SUGGESTION_PTR: usize = 5;
const G_INITIALIZED: usize = 6;
const G_DETAIL: usize = 7;
const G_ABSTAIN: usize = 8;
const G_KEEPTWOTIME: usize = 9;
const G_TIMEOUT: usize = 10;
const G_MESSAGE: usize = 11;
const G_VOTERS: usize = 12;
const G_ENT: usize = 13;
const G_RUN: usize = 14;
const G_TIME: usize = 16;
const G_SELF: usize = 17;
const G_MSG_ENTITY: usize = 18;
const G_MSG_ONE: usize = 19;
const G_SVC_TEMPENTITY: usize = 20;
const G_MSG_ENTITY_DEST: usize = 21;
const G_IMAGE: usize = 22;
const G_RM_VOTE_RUN: usize = 23;
const G_RM_ACTIVE: usize = 24;
const G_ALREADY_CHANGED: usize = 25;
const G_INTERMISSION: usize = 26;
const G_CHOSEN_FLOAT: usize = 28;
const G_BEST_PRIORITY: usize = 29;

const CALLS: &[&str] = &[
    "nextent",
    "vm_num_for_edict",
    "clienttype",
    "map_vote_maps##GET",
    "map_vote_maps##SET",
    "map_vote_pictures##GET",
    "map_vote_pictures##SET",
    "map_vote_maps_suggested##SET",
    "map_vote_suggestions##GET",
    "map_vote_suggestions##SET",
    "map_vote_votes##GET",
    "map_vote_votes##SET",
    "cvar",
    "map_info_fix_name",
    "map_is_recent",
    "map_info_check_map",
    "random",
    "floor",
    "str_unzone_ifneeded",
    "str_zone_ifneeded",
    "vm_strcat",
    "vm_strlen",
    "map_info_get_by_name",
    "map_vote_clear_all_votes",
    "min",
    "map_vote_add_votable",
    "map_list_next_get",
    "map_list_reset",
    "map_vote_spawn",
    "vm_WriteByte",
    "vm_WritePicture",
    "rm_game_type_vote_picture_send",
    "argv",
    "vm_stof",
    "map_vote_send_picture",
    "map_vote_suggest",
    "vm_sprint",
    "game_type_current",
    "game_type_name_long",
    "vm_WriteString",
    "vm_WriteCoord",
    "vm_WriteShort",
    "map_vote_mask",
    "plugin_map_vote_send_map_name_mod",
    "whichpack",
    "vm_strstrofs",
    "vm_substring",
    "spawn",
    "net_link_entity",
    "map_vote_send",
    "client_fix_cvars",
    "remove",
    "map_next_set",
    "rm_game_type_vote",
    "map_change",
    "map_vote_finished",
    "random_selection_init",
    "random_selection_add",
    "error",
    "vm_ftos",
    "map_vote_touch_mask",
    "map_vote_check_rules2",
    "map_vote_check_rules1",
    "rm_game_type_vote_impulse",
    "map_vote_touch_votes",
    "map_info_enumerate",
    "rm_game_type_vote_map_info_mask",
    "map_info_type_from_game_type",
    "map_info_required_flags",
    "map_info_forbidden_flags",
    "map_info_filter_game_type",
];
const F_NEXTENT: usize = 0;
const F_NUM_FOR_EDICT: usize = 1;
const F_CLIENTTYPE: usize = 2;
const F_MAPS_GET: usize = 3;
const F_MAPS_SET: usize = 4;
const F_PICTURES_GET: usize = 5;
const F_PICTURES_SET: usize = 6;
const F_SUGGESTED_SET: usize = 7;
const F_SUGGESTIONS_GET: usize = 8;
const F_SUGGESTIONS_SET: usize = 9;
const F_VOTES_GET: usize = 10;
const F_VOTES_SET: usize = 11;
const F_CVAR: usize = 12;
const F_FIX_NAME: usize = 13;
const F_IS_RECENT: usize = 14;
const F_CHECK_MAP: usize = 15;
const F_RANDOM: usize = 16;
const F_FLOOR: usize = 17;
const F_UNZONE: usize = 18;
const F_ZONE: usize = 19;
const F_STRCAT: usize = 20;
const F_STRLEN: usize = 21;
const F_GET_BY_NAME: usize = 22;
const F_CLEAR_ALL_VOTES: usize = 23;
const F_MIN: usize = 24;
const F_ADD_VOTABLE: usize = 25;
const F_LIST_NEXT_GET: usize = 26;
const F_LIST_RESET: usize = 27;
const F_SPAWN_VOTE: usize = 28;
const F_WRITE_BYTE: usize = 29;
const F_WRITE_PICTURE: usize = 30;
const F_RM_PICTURE_SEND: usize = 31;
const F_ARGV: usize = 32;
const F_STOF: usize = 33;
const F_SEND_PICTURE: usize = 34;
const F_SUGGEST: usize = 35;
const F_SPRINT: usize = 36;
const F_GAME_TYPE_CURRENT: usize = 37;
const F_GAME_TYPE_NAME_LONG: usize = 38;
const F_WRITE_STRING: usize = 39;
const F_WRITE_COORD: usize = 40;
const F_WRITE_SHORT: usize = 41;
const F_MASK: usize = 42;
const F_SEND_MAP_NAME_MOD: usize = 43;
const F_WHICHPACK: usize = 44;
const F_STRSTROFS: usize = 45;
const F_SUBSTRING: usize = 46;
const F_SPAWN: usize = 47;
const F_NET_LINK_ENTITY: usize = 48;
const F_SEND: usize = 49;
const F_FIX_CVARS: usize = 50;
const F_REMOVE: usize = 51;
const F_NEXT_SET: usize = 52;
const F_RM_VOTE: usize = 53;
const F_MAP_CHANGE: usize = 54;
const F_FINISHED: usize = 55;
const F_SELECTION_INIT: usize = 56;
const F_SELECTION_ADD: usize = 57;
const F_ERROR: usize = 58;
const F_FTOS: usize = 59;
const F_TOUCH_MASK: usize = 60;
const F_CHECK_RULES2: usize = 61;
const F_CHECK_RULES1: usize = 62;
const F_RM_IMPULSE: usize = 63;
const F_TOUCH_VOTES: usize = 64;
const F_ENUMERATE: usize = 65;
const F_RM_MASK: usize = 66;
const F_TYPE_FROM_GAME_TYPE: usize = 67;
const F_REQUIRED_FLAGS: usize = 68;
const F_FORBIDDEN_FLAGS: usize = 69;
const F_FILTER_GAME_TYPE: usize = 70;

const STRINGS: &[&str] = &[
    "",
    "That's not how to use this command.",
    "g_maplist_votable_suggestions",
    "Suggestions are not accepted on this server.",
    "Can't suggest - voting is already in progress!",
    "The map you suggested is not available on this server.",
    "g_maplist_votable_override_mostrecent",
    "This server does not allow for recent maps to be played again. Please be patient for some rounds.",
    "The map you suggested does not support the current game mode.",
    "This map was already suggested.",
    "Suggestion of ",
    " accepted.",
    "g_maplist_votable_nodetail",
    "g_maplist_votable_abstain",
    "g_maplist_votable",
    "don't care",
    "g_maplist_votable_keeptwotime",
    "g_maplist_votable_timeout",
    "Choose a map and press its key!",
    "mv_getpic",
    "suggestmap",
    ".tga",
    ".jpg",
    ".png",
    "No first place in map vote... WTF?",
    "Now decide between the TOP TWO!",
    ":vote:keeptwo:",
    ":didn't vote:",
    ":",
    "::",
    "/",
    "gfx/m_nomap",
    "\n",
];
const S_EMPTY: usize = 0;
const S_NO_USE: usize = 1;
const S_SUGGESTIONS: usize = 2;
const S_NOT_ACCEPTED: usize = 3;
const S_IN_PROGRESS: usize = 4;
const S_NOT_AVAILABLE: usize = 5;
const S_OVERRIDE_RECENT: usize = 6;
const S_RECENT: usize = 7;
const S_NO_MODE: usize = 8;
const S_ALREADY: usize = 9;
const S_SUGGESTION_OF: usize = 10;
const S_ACCEPTED: usize = 11;
const S_NODETAIL: usize = 12;
const S_ABSTAIN: usize = 13;
const S_VOTABLE: usize = 14;
const S_DONT_CARE: usize = 15;
const S_KEEPTWOTIME: usize = 16;
const S_TIMEOUT: usize = 17;
const S_CHOOSE: usize = 18;
const S_GETPIC: usize = 19;
const S_SUGGESTMAP: usize = 20;
const S_TGA: usize = 21;
const S_JPG: usize = 22;
const S_PNG: usize = 23;
const S_NO_FIRST: usize = 24;
const S_TOP_TWO: usize = 25;
const S_KEEPTWO: usize = 26;
const S_DIDNT_VOTE: usize = 27;
const S_COLON: usize = 28;
const S_COLONS: usize = 29;
const S_SLASH: usize = 30;
const S_NOMAP: usize = 31;
const S_NEWLINE: usize = 32;

/// `MAP_VOTE_COUNT`: the most maps offered.
const MAP_VOTE_COUNT: f32 = 10.0;
/// `FL_CLIENT`.
const FL_CLIENT: i32 = 8;
/// `CLIENTTYPE_REAL`.
const CLIENTTYPE_REAL: f32 = 1.0;
/// `NET_TE_CSQC_PICTURE`, `NET_CSQC_MAPVOTE`.
const NET_TE_CSQC_PICTURE: f32 = 100.0;
const NET_CSQC_MAPVOTE: f32 = 13.0;

/// A rule of this module: its shared lists, `function` run by `run`.
const fn rule(function: &'static str, code: u64, parms: &'static [u8], returns: usize, run: fn(&mut RuleEnv, &[[u32; 3]]) -> Out) -> Rule {
    Rule { function, cvar: "sv_rust_map_vote", code, parms, returns, fields: FIELDS, globals: GLOBALS, calls: CALLS, strings: STRINGS, run: RuleRun::Acts(run) }
}

type Out = anyhow::Result<Option<[u32; 3]>>;

fn float(v: [u32; 3]) -> f32 {
    f32::from_bits(v[0])
}

/// Two strings compared by their text, as `==` does.
fn same(env: &RuleEnv, a: [u32; 3], b: [u32; 3]) -> bool {
    env.vm.string(a[0] as i32) == env.vm.string(b[0] as i32)
}

fn is_empty(env: &RuleEnv, v: [u32; 3]) -> bool {
    env.vm.string(v[0] as i32).is_empty()
}

fn maps(env: &mut RuleEnv, i: f32) -> anyhow::Result<[u32; 3]> {
    env.call(F_MAPS_GET, &[arg(i)])
}

fn votes(env: &mut RuleEnv, i: f32) -> anyhow::Result<f32> {
    Ok(float(env.call(F_VOTES_GET, &[arg(i)])?))
}

fn cvar(env: &mut RuleEnv, k: usize) -> anyhow::Result<f32> {
    let name = env.string(k);
    Ok(float(env.call(F_CVAR, &[name])?))
}

/// The next client of a walk `other` started at `world`: among the
/// first `client_max_count` entities, with `FL_CLIENT`, real ones only
/// with `real` (`CLIENT_FOR_EACH`, `CLIENT_FOR_EACH_REAL`). `other` is
/// set to each entity visited; `None` at the walk's end.
fn next_client(env: &mut RuleEnv, real: bool) -> anyhow::Result<Option<u32>> {
    loop {
        let h = env.call(F_NEXTENT, &[ent(env.global(G_OTHER))])?[0];
        env.set_global(G_OTHER, h);
        if !Vm::truth(h) || float(env.call(F_NUM_FOR_EDICT, &[ent(h)])?) > env.global_float(G_CLIENT_MAX) {
            return Ok(None);
        }
        if bitand(env.field_float(h, FLAGS)?, FL_CLIENT) == 0.0 {
            continue;
        }
        if real && float(env.call(F_CLIENTTYPE, &[ent(h)])?) != CLIENTTYPE_REAL {
            continue;
        }
        return Ok(Some(h));
    }
}

/// `map_vote_clear_all_votes`: every client's vote and impulse cleared.
pub(super) const MAP_VOTE_CLEAR_ALL_VOTES: Rule = rule("map_vote_clear_all_votes", 0x2beee814162b554a, &[], 0, |env, _| {
    env.set_global(G_OTHER, 0);
    while let Some(e) = next_client(env, false)? {
        env.set_field_float(e, IMPULSE, 0.0)?;
        env.set_field_float(e, MAPVOTE, 0.0)?;
    }
    void!(env)
});

/// `map_vote_suggest(m)`: map `m` suggested for the next vote, or why
/// not: no name, suggestions off (`g_maplist_votable_suggestions`), the
/// vote under way, no such map, a recent map (unless
/// `g_maplist_votable_override_mostrecent`), not for this game type,
/// already suggested. Past `MAP_VOTE_COUNT` suggestions, it replaces a
/// random one.
pub(super) const MAP_VOTE_SUGGEST: Rule = rule("map_vote_suggest", 0x90a2ae7a95b68df1, &[1], 1, |env, a| {
    let mut m = a[0];
    if is_empty(env, m) {
        return Ok(Some(env.string(S_NO_USE)));
    }
    if cvar(env, S_SUGGESTIONS)? == 0.0 {
        return Ok(Some(env.string(S_NOT_ACCEPTED)));
    }
    if env.global_true(G_INITIALIZED) {
        return Ok(Some(env.string(S_IN_PROGRESS)));
    }
    m = env.call(F_FIX_NAME, &[m])?;
    if !Vm::truth(m[0]) {
        return Ok(Some(env.string(S_NOT_AVAILABLE)));
    }
    if cvar(env, S_OVERRIDE_RECENT)? == 0.0 && Vm::truth(env.call(F_IS_RECENT, &[m])?[0]) {
        return Ok(Some(env.string(S_RECENT)));
    }
    if !Vm::truth(env.call(F_CHECK_MAP, &[m])?[0]) {
        return Ok(Some(env.string(S_NO_MODE)));
    }
    let mut i = 0.0;
    while i < env.global_float(G_SUGGESTION_PTR) {
        let s = env.call(F_SUGGESTIONS_GET, &[arg(i)])?;
        if same(env, s, m) {
            return Ok(Some(env.string(S_ALREADY)));
        }
        i += 1.0;
    }
    let ptr = env.global_float(G_SUGGESTION_PTR);
    if ptr >= MAP_VOTE_COUNT {
        let x = float(env.call(F_RANDOM, &[])?);
        i = float(env.call(F_FLOOR, &[arg(x * ptr)])?);
    } else {
        i = ptr;
        env.set_global_float(G_SUGGESTION_PTR, ptr + 1.0);
    }
    let old = env.call(F_SUGGESTIONS_GET, &[arg(i)])?;
    if !is_empty(env, old) {
        let old = env.call(F_SUGGESTIONS_GET, &[arg(i)])?;
        env.call(F_UNZONE, &[old])?;
    }
    let kept = env.call(F_ZONE, &[m])?;
    env.call(F_SUGGESTIONS_SET, &[arg(i), kept])?;
    let (head, tail) = (env.string(S_SUGGESTION_OF), env.string(S_ACCEPTED));
    Ok(Some(env.call(F_STRCAT, &[head, m, tail])?))
});

/// `map_vote_add_votable(map, suggested)`: `map` offered (once), its
/// picture (`map_info_map_image`, else `gfx/m_nomap`) kept with it, the
/// longest name's length updated.
pub(super) const MAP_VOTE_ADD_VOTABLE: Rule = rule("map_vote_add_votable", 0x2ff64c439f84dc1b, &[1, 1], 0, |env, a| {
    let (map, suggested) = (a[0], a[1]);
    if is_empty(env, map) {
        return void!(env);
    }
    let mut j = 0.0;
    while j < env.global_float(G_COUNT) {
        let m = maps(env, j)?;
        if same(env, m, map) {
            return void!(env);
        }
        j += 1.0;
    }
    if float(env.call(F_STRLEN, &[map])?) > env.global_float(G_MAXLEN) {
        let length = env.call(F_STRLEN, &[map])?;
        env.set_global(G_MAXLEN, length[0]);
    }
    let kept = env.call(F_ZONE, &[map])?;
    env.call(F_MAPS_SET, &[arg(env.global_float(G_COUNT)), kept])?;
    env.call(F_GET_BY_NAME, &[map, arg(0.0), arg(0.0)])?;
    let mut picture = [env.global(G_IMAGE), 0, 0];
    if is_empty(env, picture) {
        picture = env.string(S_NOMAP);
    }
    let kept = env.call(F_ZONE, &[picture])?;
    env.call(F_PICTURES_SET, &[arg(env.global_float(G_COUNT)), kept])?;
    env.call(F_SUGGESTED_SET, &[arg(env.global_float(G_COUNT)), suggested])?;
    env.set_global_float(G_COUNT, env.global_float(G_COUNT) + 1.0);
    void!(env)
});

/// `map_vote_init`: the vote's maps (`g_maplist_votable` of them, one
/// left for "don't care" with `g_maplist_votable_abstain`): suggestions
/// first (up to `g_maplist_votable_suggestions`), then the map list's
/// next maps (from its start if none came), 100 tries each; the top two
/// kept after `g_maplist_votable_keeptwotime` (with 3 maps or more),
/// the vote over after `g_maplist_votable_timeout`; its entity spawned.
pub(super) const MAP_VOTE_INIT: Rule = rule("map_vote_init", 0x469ba81ec033d200, &[], 0, |env, _| {
    env.call(F_CLEAR_ALL_VOTES, &[])?;
    env.set_global_float(G_COUNT, 0.0);
    let nodetail = cvar(env, S_NODETAIL)?;
    env.set_global_float(G_DETAIL, if Vm::truth(nodetail.to_bits()) { 0.0 } else { 1.0 });
    let abstain = cvar(env, S_ABSTAIN)?;
    env.set_global_float(G_ABSTAIN, abstain);
    let votable = cvar(env, S_VOTABLE)?;
    let most = if env.global_true(G_ABSTAIN) { MAP_VOTE_COUNT - 1.0 } else { MAP_VOTE_COUNT };
    let nmax = float(env.call(F_MIN, &[arg(most), arg(votable)])?);
    let suggestions = cvar(env, S_SUGGESTIONS)?;
    let smax = float(env.call(F_MIN, &[arg(nmax), arg(suggestions), arg(env.global_float(G_SUGGESTION_PTR))])?);
    if env.global_true(G_SUGGESTION_PTR) {
        let mut i = 0.0;
        while i < 100.0 && env.global_float(G_COUNT) < smax {
            let x = float(env.call(F_RANDOM, &[])?);
            let k = float(env.call(F_FLOOR, &[arg(x * env.global_float(G_SUGGESTION_PTR))])?);
            let m = env.call(F_SUGGESTIONS_GET, &[arg(k)])?;
            env.call(F_ADD_VOTABLE, &[m, arg(1.0)])?;
            i += 1.0;
        }
    }
    let from_list = |env: &mut RuleEnv| -> anyhow::Result<()> {
        let mut i = 0.0;
        while i < 100.0 && env.global_float(G_COUNT) < nmax {
            let m = env.call(F_LIST_NEXT_GET, &[])?;
            env.call(F_ADD_VOTABLE, &[m, arg(0.0)])?;
            i += 1.0;
        }
        Ok(())
    };
    from_list(env)?;
    if env.global_float(G_COUNT) == 0.0 {
        env.call(F_LIST_RESET, &[])?;
        from_list(env)?;
    }
    env.set_global(G_COUNT_REAL, env.global(G_COUNT));
    if env.global_true(G_ABSTAIN) {
        let m = env.string(S_DONT_CARE);
        env.call(F_ADD_VOTABLE, &[m, arg(0.0)])?;
    }
    let keeptwo = cvar(env, S_KEEPTWOTIME)?;
    env.set_global_float(G_KEEPTWOTIME, env.global_float(G_TIME) + keeptwo);
    let timeout = cvar(env, S_TIMEOUT)?;
    env.set_global_float(G_TIMEOUT, env.global_float(G_TIME) + timeout);
    if env.global_float(G_COUNT_REAL) < 3.0 || env.global_float(G_KEEPTWOTIME) <= env.global_float(G_TIME) {
        env.set_global_float(G_KEEPTWOTIME, 0.0);
    }
    env.set_global(G_MESSAGE, env.string(S_CHOOSE)[0]);
    env.call(F_SPAWN_VOTE, &[])?;
    void!(env)
});

/// `map_vote_send_picture(id)`: map `id`'s picture sent to `self`.
pub(super) const MAP_VOTE_SEND_PICTURE: Rule = rule("map_vote_send_picture", 0xc6f8df689182d86d, &[1], 0, |env, a| {
    let id = a[0];
    env.set_global(G_MSG_ENTITY, env.global(G_SELF));
    let one = [env.global(G_MSG_ONE), 0, 0];
    let tempentity = [env.global(G_SVC_TEMPENTITY), 0, 0];
    env.call(F_WRITE_BYTE, &[one, tempentity])?;
    env.call(F_WRITE_BYTE, &[one, arg(NET_TE_CSQC_PICTURE)])?;
    env.call(F_WRITE_BYTE, &[one, id])?;
    let picture = env.call(F_PICTURES_GET, &[id])?;
    env.call(F_WRITE_PICTURE, &[one, picture, arg(3072.0)])?;
    void!(env)
});

/// `map_vote_client_command(cmd)`: `TRUE` for the vote's commands during
/// the intermission: `mv_getpic N` (a map's picture, or the game type
/// vote's) and `suggestmap MAP` (answered to `self`).
pub(super) const MAP_VOTE_CLIENT_COMMAND: Rule = rule("map_vote_client_command", 0xb6ff2efe8124b2a0, &[1], 1, |env, a| {
    let cmd = a[0];
    if !env.global_true(G_INTERMISSION) {
        return Ok(Some(arg(0.0)));
    }
    let getpic = env.string(S_GETPIC);
    if same(env, cmd, getpic) {
        if env.global_true(G_RM_VOTE_RUN) {
            env.call(F_RM_PICTURE_SEND, &[])?;
            return Ok(Some(arg(1.0)));
        }
        let word = env.call(F_ARGV, &[arg(1.0)])?;
        let id = env.call(F_STOF, &[word])?;
        env.call(F_SEND_PICTURE, &[id])?;
        return Ok(Some(arg(1.0)));
    }
    let suggestmap = env.string(S_SUGGESTMAP);
    if same(env, cmd, suggestmap) {
        let word = env.call(F_ARGV, &[arg(1.0)])?;
        let answer = env.call(F_SUGGEST, &[word])?;
        let newline = env.string(S_NEWLINE);
        let line = env.call(F_STRCAT, &[answer, newline])?;
        env.call(F_SPRINT, &[ent(env.global(G_SELF)), line])?;
        return Ok(Some(arg(1.0)));
    }
    Ok(Some(arg(0.0)))
});

/// `map_vote_mask`: a bit per map still offered (bit `i` for map `i`).
pub(super) const MAP_VOTE_MASK: Rule = rule("map_vote_mask", 0xce8390b907de1074, &[], 1, |env, _| {
    let (mut mask, mut i, mut power) = (0.0f32, 0.0f32, 1.0f32);
    while i < env.global_float(G_COUNT) {
        let m = maps(env, i)?;
        if !is_empty(env, m) {
            mask = bitor(mask, power as i32);
        }
        i += 1.0;
        power *= 2.0;
    }
    Ok(Some(arg(mask)))
});

/// `map_vote_send(to, sf)`: the vote's entity sent to `to`: with bit 1
/// its start (game type, maps with their pictures and the packs that
/// hold them, abstain, details, time out, mask; bit 2 then left out),
/// bit 2 the mask, bit 4 the votes (each map's with details) and `to`'s.
/// Always `TRUE`.
pub(super) const MAP_VOTE_SEND: Rule = rule("map_vote_send", 0x1c34b185a88bf274, &[1, 1], 1, |env, a| {
    let (to, mut sf) = (a[0][0], float(a[1]));
    if bitand(sf, 1) != 0.0 {
        sf = bitand(sf, -3);
    }
    let dest = [env.global(G_MSG_ENTITY_DEST), 0, 0];
    env.call(F_WRITE_BYTE, &[dest, arg(NET_CSQC_MAPVOTE)])?;
    env.call(F_WRITE_BYTE, &[dest, arg(sf)])?;
    let write_mask = |env: &mut RuleEnv| -> anyhow::Result<()> {
        let mask = env.call(F_MASK, &[])?;
        let writer = if env.global_float(G_COUNT) <= 8.0 { F_WRITE_BYTE } else { F_WRITE_SHORT };
        env.call(writer, &[dest, mask])?;
        Ok(())
    };
    if bitand(sf, 1) != 0.0 {
        let game = env.call(F_GAME_TYPE_CURRENT, &[])?;
        let name = env.call(F_GAME_TYPE_NAME_LONG, &[game])?;
        env.call(F_WRITE_STRING, &[dest, name])?;
        for g in [G_COUNT, G_ABSTAIN, G_DETAIL] {
            env.call(F_WRITE_BYTE, &[dest, [env.global(g), 0, 0]])?;
        }
        env.call(F_WRITE_COORD, &[dest, [env.global(G_TIMEOUT), 0, 0]])?;
        write_mask(env)?;
        let mut i = 0.0;
        while i < env.global_float(G_COUNT) {
            let m = maps(env, i)?;
            if !is_empty(env, m) {
                if env.global_true(G_ABSTAIN) && i == env.global_float(G_COUNT) - 1.0 {
                    // Abstaining needs no text nor pack.
                    let empty = env.string(S_EMPTY);
                    env.call(F_WRITE_STRING, &[dest, empty])?;
                    env.call(F_WRITE_STRING, &[dest, empty])?;
                } else {
                    let m = maps(env, i)?;
                    let name = env.call(F_SEND_MAP_NAME_MOD, &[m])?;
                    env.call(F_WRITE_STRING, &[dest, name])?;
                    let picture = env.call(F_PICTURES_GET, &[arg(i)])?;
                    env.call(F_WRITE_STRING, &[dest, picture])?;
                    let mut pack = env.string(S_EMPTY);
                    for (n, ext) in [S_TGA, S_JPG, S_PNG].into_iter().enumerate() {
                        if n > 0 && !is_empty(env, pack) {
                            break;
                        }
                        let ext = env.string(ext);
                        let file = env.call(F_STRCAT, &[picture, ext])?;
                        pack = env.call(F_WHICHPACK, &[file])?;
                    }
                    // The pack's name without its folders.
                    let slash = env.string(S_SLASH);
                    let mut o = float(env.call(F_STRSTROFS, &[pack, slash, arg(0.0)])?) + 1.0;
                    while o > 0.0 {
                        pack = env.call(F_SUBSTRING, &[pack, arg(o), arg(999.0)])?;
                        o = float(env.call(F_STRSTROFS, &[pack, slash, arg(0.0)])?) + 1.0;
                    }
                    env.call(F_WRITE_STRING, &[dest, pack])?;
                }
            }
            i += 1.0;
        }
    }
    if bitand(sf, 2) != 0.0 {
        write_mask(env)?;
    }
    if bitand(sf, 4) != 0.0 {
        if env.global_true(G_DETAIL) {
            let mut i = 0.0;
            while i < env.global_float(G_COUNT) {
                let m = maps(env, i)?;
                if !is_empty(env, m) {
                    let v = votes(env, i)?;
                    env.call(F_WRITE_BYTE, &[dest, arg(v)])?;
                }
                i += 1.0;
            }
        }
        let mine = env.field(to, MAPVOTE)?;
        env.call(F_WRITE_BYTE, &[dest, [mine, 0, 0]])?;
    }
    Ok(Some(arg(1.0)))
});

/// `map_vote_spawn`: the vote's entity (`map_vote_ent`), sent to every
/// client by [`MAP_VOTE_SEND`].
pub(super) const MAP_VOTE_SPAWN: Rule = rule("map_vote_spawn", 0x4c43c19f8a0b3b19, &[], 0, |env, _| {
    let e = env.call(F_SPAWN, &[])?;
    env.set_global(G_ENT, e[0]);
    let send = env.function(F_SEND);
    env.call(F_NET_LINK_ENTITY, &[e, arg(0.0), arg(0.0), [send, 0, 0]])?;
    void!(env)
});

/// `map_vote_touch_mask`: the mask to send again.
pub(super) const MAP_VOTE_TOUCH_MASK: Rule = rule("map_vote_touch_mask", 0x6168fb314a17da0, &[], 0, |env, _| {
    let e = env.global(G_ENT);
    let flags = bitor(env.field_float(e, SEND_FLAGS)?, 2);
    env.set_field_float(e, SEND_FLAGS, flags)?;
    void!(env)
});

/// `map_vote_touch_votes(voter)`: the votes to send again.
pub(super) const MAP_VOTE_TOUCH_VOTES: Rule = rule("map_vote_touch_votes", 0x4fbbdab1fdcb17d6, &[1], 0, |env, _| {
    let e = env.global(G_ENT);
    let flags = bitor(env.field_float(e, SEND_FLAGS)?, 4);
    env.set_field_float(e, SEND_FLAGS, flags)?;
    void!(env)
});

/// `map_vote_finished(n)`: map `n` won: the real clients' settings
/// fixed, the vote's entity removed, `n` set as the next map; with
/// Rexuiz's game type vote it starts (when it does, the map stays),
/// else the map changes. Always `TRUE`.
pub(super) const MAP_VOTE_FINISHED: Rule = rule("map_vote_finished", 0x4eec5b8333f54bbc, &[1], 1, |env, a| {
    let n = a[0];
    env.set_global(G_OTHER, 0);
    while let Some(e) = next_client(env, true)? {
        env.call(F_FIX_CVARS, &[ent(e)])?;
    }
    env.call(F_REMOVE, &[ent(env.global(G_ENT))])?;
    env.set_global(G_ENT, 0);
    let m = env.call(F_MAPS_GET, &[n])?;
    env.call(F_NEXT_SET, &[m])?;
    if env.global_true(G_RM_ACTIVE) {
        env.call(F_CLEAR_ALL_VOTES, &[])?;
        let m = env.call(F_MAPS_GET, &[n])?;
        if Vm::truth(env.call(F_RM_VOTE, &[m])?[0]) {
            return Ok(Some(arg(1.0)));
        }
    }
    env.call(F_MAP_CHANGE, &[])?;
    env.set_global_float(G_ALREADY_CHANGED, 1.0);
    Ok(Some(arg(1.0)))
});

/// `map_vote_check_rules1`: the votes counted again, and the voters
/// (real clients).
pub(super) const MAP_VOTE_CHECK_RULES1: Rule = rule("map_vote_check_rules1", 0xfd8a0f6ced93daa8, &[], 0, |env, _| {
    let mut i = 0.0;
    while i < env.global_float(G_COUNT) {
        let m = maps(env, i)?;
        if !is_empty(env, m) {
            env.call(F_VOTES_SET, &[arg(i), arg(0.0)])?;
        }
        i += 1.0;
    }
    env.set_global_float(G_VOTERS, 0.0);
    env.set_global(G_OTHER, 0);
    while let Some(e) = next_client(env, true)? {
        env.set_global_float(G_VOTERS, env.global_float(G_VOTERS) + 1.0);
        let vote = env.field_float(e, MAPVOTE)?;
        if Vm::truth(vote.to_bits()) {
            let i = vote - 1.0;
            let v = votes(env, i)?;
            env.call(F_VOTES_SET, &[arg(i), arg(v + 1.0)])?;
        }
    }
    void!(env)
});

/// `map_vote_check_rules2`: `TRUE` once the vote is decided
/// ([`MAP_VOTE_FINISHED`]): a single map, no second place, the time
/// out, or a majority for the first (abstentions left out). Else, when
/// the time to keep two comes or the second can no longer be caught,
/// all but the top two are taken off ("don't care" stays). Ties are
/// broken at random (`random_selection_*`).
pub(super) const MAP_VOTE_CHECK_RULES2: Rule = rule("map_vote_check_rules2", 0x7b023b4091c8748f, &[], 1, |env, _| {
    if env.global_float(G_COUNT_REAL) == 1.0 {
        return Ok(Some(env.call(F_FINISHED, &[arg(0.0)])?));
    }
    let mut voters_real = env.global_float(G_VOTERS);
    if env.global_true(G_ABSTAIN) {
        voters_real -= votes(env, env.global_float(G_COUNT) - 1.0)?;
    }
    // The most voted map but `but`, at random among ties: (map, votes).
    let best = |env: &mut RuleEnv, but: Option<f32>| -> anyhow::Result<(f32, f32)> {
        env.call(F_SELECTION_INIT, &[])?;
        let mut i = 0.0;
        while i < env.global_float(G_COUNT_REAL) {
            let m = maps(env, i)?;
            if !is_empty(env, m) && but != Some(i) {
                let v = votes(env, i)?;
                env.call(F_SELECTION_ADD, &[ent(0), arg(i), [0; 3], arg(1.0), arg(v)])?;
            }
            i += 1.0;
        }
        Ok((env.global_float(G_CHOSEN_FLOAT), env.global_float(G_BEST_PRIORITY)))
    };
    let (first, first_votes) = best(env, None)?;
    let (second, second_votes) = best(env, Some(first))?;
    if first == -1.0 {
        let message = env.string(S_NO_FIRST);
        env.call(F_ERROR, &[message])?;
    }
    if second == -1.0 || env.global_float(G_TIME) > env.global_float(G_TIMEOUT) || voters_real - first_votes < first_votes {
        return Ok(Some(env.call(F_FINISHED, &[arg(first)])?));
    }
    if env.global_true(G_KEEPTWOTIME) && (env.global_float(G_TIME) > env.global_float(G_KEEPTWOTIME) || voters_real - first_votes - second_votes < second_votes) {
        env.call(F_TOUCH_MASK, &[])?;
        env.set_global(G_MESSAGE, env.string(S_TOP_TWO)[0]);
        env.set_global_float(G_KEEPTWOTIME, 0.0);
        // The result's text, built as the QuakeC does (it is not used).
        let colon = env.string(S_COLON);
        let m = maps(env, first)?;
        let head = env.string(S_KEEPTWO);
        let mut result = env.call(F_STRCAT, &[head, m])?;
        let n = env.call(F_FTOS, &[arg(first_votes)])?;
        result = env.call(F_STRCAT, &[result, colon, n])?;
        let m = maps(env, second)?;
        result = env.call(F_STRCAT, &[result, colon, m])?;
        let n = env.call(F_FTOS, &[arg(second_votes)])?;
        let colons = env.string(S_COLONS);
        result = env.call(F_STRCAT, &[result, colon, n, colons])?;
        let mut didnt_vote = env.global_float(G_VOTERS);
        let mut i = 0.0;
        while i < env.global_float(G_COUNT) {
            let m = maps(env, i)?;
            if !is_empty(env, m) {
                didnt_vote -= votes(env, i)?;
                if i != first && i != second {
                    let m = maps(env, i)?;
                    result = env.call(F_STRCAT, &[result, colon, m])?;
                    let v = votes(env, i)?;
                    let n = env.call(F_FTOS, &[arg(v)])?;
                    result = env.call(F_STRCAT, &[result, colon, n])?;
                    if i < env.global_float(G_COUNT_REAL) {
                        let m = maps(env, i)?;
                        env.call(F_UNZONE, &[m])?;
                        let empty = env.string(S_EMPTY);
                        env.call(F_MAPS_SET, &[arg(i), empty])?;
                    }
                }
            }
            i += 1.0;
        }
        let n = env.call(F_FTOS, &[arg(didnt_vote)])?;
        let tail = env.string(S_DIDNT_VOTE);
        env.call(F_STRCAT, &[result, tail, n])?;
    }
    Ok(Some(arg(0.0)))
});

/// `map_vote_tick`: the vote decided if it can be, else the votes for
/// maps taken off cleared and the votes counted.
pub(super) const MAP_VOTE_TICK: Rule = rule("map_vote_tick", 0x51fd75a5b302cbc, &[], 0, |env, _| {
    if Vm::truth(env.call(F_CHECK_RULES2, &[])?[0]) {
        return void!(env);
    }
    env.set_global(G_OTHER, 0);
    while let Some(e) = next_client(env, true)? {
        let vote = env.field_float(e, MAPVOTE)?;
        let m = maps(env, vote - 1.0)?;
        if is_empty(env, m) {
            env.set_field_float(e, MAPVOTE, 0.0)?;
        }
    }
    env.call(F_CHECK_RULES1, &[])?;
    void!(env)
});

/// `map_vote_impulse`: `self`'s impulse as its vote for that map (1 to
/// `map_vote_count`, one still offered), or for the game type vote.
pub(super) const MAP_VOTE_IMPULSE: Rule = rule("map_vote_impulse", 0xd88802044af44700, &[], 0, |env, _| {
    if env.global_true(G_RM_VOTE_RUN) {
        env.call(F_RM_IMPULSE, &[])?;
        return void!(env);
    }
    let me = env.global(G_SELF);
    let impulse = env.field_float(me, IMPULSE)?;
    if env.global_true(G_RUN) && impulse >= 1.0 && impulse <= env.global_float(G_COUNT) {
        let impulse = env.field_float(me, IMPULSE)?;
        let m = maps(env, impulse - 1.0)?;
        if !is_empty(env, m) {
            let impulse = env.field(me, IMPULSE)?;
            env.set_field(me, MAPVOTE, impulse)?;
            env.call(F_CHECK_RULES1, &[])?;
            env.call(F_TOUCH_VOTES, &[ent(me)])?;
        }
    }
    void!(env)
});

/// `map_vote_start`: the maps listed and filtered for the current game
/// type (or Rexuiz's game type vote's); the vote runs if any is left.
pub(super) const MAP_VOTE_START: Rule = rule("map_vote_start", 0x9837cbe6437497d, &[], 0, |env, _| {
    if env.global_true(G_RUN) {
        return void!(env);
    }
    env.call(F_ENUMERATE, &[])?;
    let mask = if env.global_true(G_RM_ACTIVE) {
        env.call(F_RM_MASK, &[])?
    } else {
        let game = env.call(F_GAME_TYPE_CURRENT, &[])?;
        env.call(F_TYPE_FROM_GAME_TYPE, &[game])?
    };
    let required = env.call(F_REQUIRED_FLAGS, &[])?;
    let forbidden = env.call(F_FORBIDDEN_FLAGS, &[])?;
    if Vm::truth(env.call(F_FILTER_GAME_TYPE, &[mask, required, forbidden, arg(1.0)])?[0]) {
        env.set_global_float(G_RUN, 1.0);
    }
    void!(env)
});
