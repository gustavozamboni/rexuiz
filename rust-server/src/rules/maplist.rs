//! The map list (`server/map.qc`): the maps played in turn
//! (`g_maplist`, kept filtered in `_g_maplist`, `_g_maplist1`, …), the
//! next one chosen (in order, at random, shuffled), the recent ones,
//! the next map forced (`nextmap`, the campaign, `quit_when_empty`, …)
//! and the change. Switched by `sv_rust_map_list`.
//!
//! Each rule names the same fields, globals, calls and strings (the
//! lists below), so their indices are this module's constants. The list
//! is a string buffer (`str_array_*`, the `bufstr` built-ins).

use super::{arg, ent, qdiv};
use crate::vm::{Rule, RuleEnv, RuleRun, Vm};
use rexuiz_game::quakec::bitand;

/// A void function's return: its first return slot unchanged.
macro_rules! void {
    ($env:expr) => {
        Ok(Some([$env.vm.globals[0]; 3]))
    };
}

const FIELDS: &[&str] = &["flags", "nextthink"];
const FLAGS: usize = 0;
const NEXTTHINK: usize = 1;

const GLOBALS: &[&str] = &[
    "map_list_array",
    "map_count",
    "map_current",
    "mapname",
    "map_name_stored",
    "player_count",
    "rm_active",
    "map_info_count",
    "map_info_filter_mask",
    "map_list_init_done",
    "g_campaign",
    "campaign_map_transition",
    "bot_count",
    "map_already_changed",
    "redirection_target",
    "game_type_vote_mapinfo_mask",
    "map_vote_initialized",
    "client_max_count",
    "self",
    "time",
    "frametime",
];
const G_ARRAY: usize = 0;
const G_COUNT: usize = 1;
const G_CURRENT: usize = 2;
const G_MAPNAME: usize = 3;
const G_STORED: usize = 4;
const G_PLAYER_COUNT: usize = 5;
const G_RM_ACTIVE: usize = 6;
const G_INFO_COUNT: usize = 7;
const G_FILTER_MASK: usize = 8;
const G_INIT_DONE: usize = 9;
const G_CAMPAIGN: usize = 10;
const G_TRANSITION: usize = 11;
const G_BOT_COUNT: usize = 12;
const G_ALREADY_CHANGED: usize = 13;
const G_REDIRECTION: usize = 14;
const G_VOTE_MASK: usize = 15;
const G_VOTE_INITIALIZED: usize = 16;
const G_CLIENT_MAX: usize = 17;
const G_SELF: usize = 18;
const G_TIME: usize = 19;
const G_FRAMETIME: usize = 20;

const CALLS: &[&str] = &[
    "vm_bufstr_get",
    "vm_buf_getsize",
    "vm_buf_create",
    "vm_buf_del",
    "vm_bufstr_add",
    "vm_bufstr_set",
    "registercvar",
    "cvar",
    "cvar_string",
    "cvar_set",
    "fopen",
    "fgets",
    "fclose",
    "vm_stof",
    "vm_strcat",
    "vm_strlen",
    "vm_ftos",
    "str_car",
    "str_cdr",
    "str_unzone_ifneeded",
    "str_zone_ifneeded",
    "print",
    "map_info_load_map",
    "math_mod",
    "map_check",
    "random",
    "floor",
    "pow",
    "ceil",
    "map_list_save",
    "map_is_recent",
    "map_info_check_map",
    "map_has_right_size",
    "map_next_set",
    "map_info_enumerate",
    "rm_game_type_vote_map_info_mask",
    "map_info_filter_game_type",
    "map_info_filter_list_lookup",
    "map_info_glob_item",
    "game_type_current",
    "map_info_type_from_game_type",
    "tokenizebyseparator",
    "argv",
    "map_info_required_flags",
    "map_info_forbidden_flags",
    "map_list_allowed_maps",
    "vm_strstrofs",
    "map_list_filter",
    "map_list_shuffle",
    "map_list_load",
    "map_list_reset",
    "error",
    "map_list_get_position",
    "bound",
    "map_list_init",
    "map_list_method_shuffle",
    "map_list_method_random",
    "map_list_method_iterate",
    "map_goto_set_index",
    "campaign_postintermission",
    "localcmd",
    "plugin_map_restart",
    "rm_game_type_vote",
    "map_change",
    "map_list_next_get",
    "map_info_get_game_types",
    "map_do_next_override",
    "nextent",
    "vm_num_for_edict",
    "clienttype",
    "stuffcmd",
    "game_type_vote_think",
    "map_vote_start",
];
const F_GET: usize = 0;
const F_SIZE: usize = 1;
const F_CREATE: usize = 2;
const F_DELETE: usize = 3;
const F_ADD: usize = 4;
const F_SET: usize = 5;
const F_REGISTERCVAR: usize = 6;
const F_CVAR: usize = 7;
const F_CVAR_STRING: usize = 8;
const F_CVAR_SET: usize = 9;
const F_FOPEN: usize = 10;
const F_FGETS: usize = 11;
const F_FCLOSE: usize = 12;
const F_STOF: usize = 13;
const F_STRCAT: usize = 14;
const F_STRLEN: usize = 15;
const F_FTOS: usize = 16;
const F_CAR: usize = 17;
const F_CDR: usize = 18;
const F_UNZONE: usize = 19;
const F_ZONE: usize = 20;
const F_PRINT: usize = 21;
const F_LOAD_MAP: usize = 22;
const F_MOD: usize = 23;
const F_CHECK: usize = 24;
const F_RANDOM: usize = 25;
const F_FLOOR: usize = 26;
const F_POW: usize = 27;
const F_CEIL: usize = 28;
const F_SAVE: usize = 29;
const F_IS_RECENT: usize = 30;
const F_CHECK_MAP: usize = 31;
const F_RIGHT_SIZE: usize = 32;
const F_NEXT_SET: usize = 33;
const F_ENUMERATE: usize = 34;
const F_RM_MASK: usize = 35;
const F_FILTER_GAME_TYPE: usize = 36;
const F_LOOKUP: usize = 37;
const F_GLOB_ITEM: usize = 38;
const F_GAME_TYPE_CURRENT: usize = 39;
const F_TYPE_FROM_GAME_TYPE: usize = 40;
const F_TOKENIZE: usize = 41;
const F_ARGV: usize = 42;
const F_REQUIRED: usize = 43;
const F_FORBIDDEN: usize = 44;
const F_ALLOWED: usize = 45;
const F_STRSTROFS: usize = 46;
const F_FILTER: usize = 47;
const F_SHUFFLE: usize = 48;
const F_LOAD: usize = 49;
const F_RESET: usize = 50;
const F_ERROR: usize = 51;
const F_POSITION: usize = 52;
const F_BOUND: usize = 53;
const F_INIT: usize = 54;
const F_METHOD_SHUFFLE: usize = 55;
const F_METHOD_RANDOM: usize = 56;
const F_METHOD_ITERATE: usize = 57;
const F_SET_INDEX: usize = 58;
const F_CAMPAIGN_POST: usize = 59;
const F_LOCALCMD: usize = 60;
const F_PLUGIN_RESTART: usize = 61;
const F_RM_VOTE: usize = 62;
const F_CHANGE: usize = 63;
const F_NEXT_GET: usize = 64;
const F_GAME_TYPES: usize = 65;
const F_NEXT_OVERRIDE: usize = 66;
const F_NEXTENT: usize = 67;
const F_NUM_FOR_EDICT: usize = 68;
const F_CLIENTTYPE: usize = 69;
const F_STUFFCMD: usize = 70;
const F_TYPE_VOTE_THINK: usize = 71;
const F_VOTE_START: usize = 72;

const STRINGS: &[&str] = &[
    "",
    "_g_maplist_index",
    ".sizes",
    "_g_maplist_mostrecent",
    "g_maplist_mostrecent_count",
    "Loading map: ",
    "Building map list...\n",
    "g_maplist_exclude",
    " excluded from map list\n",
    "Total available maps: ",
    "g_maplist_shuffle",
    "_g_maplist1",
    "_g_maplist_gametype",
    "_g_maplist_source",
    "_g_maplist_source_exclude",
    "Map list refiltering required...\n",
    "empty maplist, cannot select a new map",
    "g_maplist_selectrandom",
    "quit_when_empty",
    "quit\n",
    "quit_and_redirect",
    "restart\n",
    "Have nextmap override (",
    ")\n",
    "nextmap override successful\n",
    "nextmap override don't support game mode\n",
    "Maplist contains no single playable map!  Resetting it to default map list.\n",
    "Everything is broken - not even the default map list works. Please report this to the developers.",
    "The map you chose is not available on this server.",
    "Map switch initiated.",
    "Hm... no. For some reason I like THIS map more.",
    "Map switch will happen after scoreboard.",
    "\nscreenshot\necho \"^5A screenshot has been taken at request of the server.\"\n",
    "_g_maplist",
    "g_maplist",
    "0",
    "nextmap",
    "timelimit",
    "-1",
    "maps/",
    " ",
    "\n",
    "Map ",
];
const S_EMPTY: usize = 0;
const S_INDEX: usize = 1;
const S_SIZES: usize = 2;
const S_MOSTRECENT: usize = 3;
const S_MOSTRECENT_COUNT: usize = 4;
const S_LOADING: usize = 5;
const S_BUILDING: usize = 6;
const S_EXCLUDE: usize = 7;
const S_EXCLUDED: usize = 8;
const S_TOTAL: usize = 9;
const S_SHUFFLE: usize = 10;
const S_LIST1: usize = 11;
const S_GAMETYPE: usize = 12;
const S_SOURCE: usize = 13;
const S_SOURCE_EXCLUDE: usize = 14;
const S_REFILTERING: usize = 15;
const S_EMPTY_LIST: usize = 16;
const S_SELECTRANDOM: usize = 17;
const S_QUIT_WHEN_EMPTY: usize = 18;
const S_QUIT: usize = 19;
const S_REDIRECT: usize = 20;
const S_RESTART: usize = 21;
const S_HAVE_NEXTMAP: usize = 22;
const S_CLOSE: usize = 23;
const S_NEXTMAP_OK: usize = 24;
const S_NEXTMAP_BAD: usize = 25;
const S_NO_PLAYABLE: usize = 26;
const S_BROKEN: usize = 27;
const S_NOT_AVAILABLE: usize = 28;
const S_INITIATED: usize = 29;
const S_NO: usize = 30;
const S_AFTER_SCOREBOARD: usize = 31;
const S_SCREENSHOT: usize = 32;
const S_LIST: usize = 33;
const S_MAPLIST: usize = 34;
const S_ZERO: usize = 35;
const S_NEXTMAP: usize = 36;
const S_TIMELIMIT: usize = 37;
const S_MINUS_ONE: usize = 38;
const S_MAPS: usize = 39;
const S_SPACE: usize = 40;
const S_NEWLINE: usize = 41;
const S_MAP: usize = 42;

/// `FL_CLIENT`, `CLIENTTYPE_REAL`.
const FL_CLIENT: i32 = 8;
const CLIENTTYPE_REAL: f32 = 1.0;
/// `FILE_READ`.
const FILE_READ: f32 = 0.0;
/// The tries of the random and shuffled choices.
const TRIES: f32 = 42.0;
/// The longest text kept in one `_g_maplistN` cvar.
const CVAR_TEXT: f32 = 16380.0;

/// A rule of this module: its shared lists, `function` run by `run`.
const fn rule(function: &'static str, code: u64, parms: &'static [u8], returns: usize, run: fn(&mut RuleEnv, &[[u32; 3]]) -> Out) -> Rule {
    Rule { function, cvar: "sv_rust_map_list", code, parms, returns, fields: FIELDS, globals: GLOBALS, calls: CALLS, strings: STRINGS, run: RuleRun::Acts(run) }
}

type Out = anyhow::Result<Option<[u32; 3]>>;

fn float(v: [u32; 3]) -> f32 {
    f32::from_bits(v[0])
}

fn truth(v: [u32; 3]) -> bool {
    Vm::truth(v[0])
}

/// Two strings compared by their text, as `==` does.
fn same(env: &RuleEnv, a: [u32; 3], b: [u32; 3]) -> bool {
    env.vm.string(a[0] as i32) == env.vm.string(b[0] as i32)
}

fn is_empty(env: &RuleEnv, v: [u32; 3]) -> bool {
    env.vm.string(v[0] as i32).is_empty()
}

fn g(env: &RuleEnv, k: usize) -> [u32; 3] {
    [env.global(k), 0, 0]
}

/// Map `i` of the list (`str_array_get(map_list_array, i)`).
fn list_get(env: &mut RuleEnv, i: f32) -> anyhow::Result<[u32; 3]> {
    let array = g(env, G_ARRAY);
    env.call(F_GET, &[array, arg(i)])
}

fn size(env: &mut RuleEnv, array: [u32; 3]) -> anyhow::Result<f32> {
    Ok(float(env.call(F_SIZE, &[array])?))
}

/// `str_array_add(array, value, TRUE)`.
fn add(env: &mut RuleEnv, array: [u32; 3], value: [u32; 3]) -> anyhow::Result<()> {
    env.call(F_ADD, &[array, value, arg(1.0)])?;
    Ok(())
}

fn cvar(env: &mut RuleEnv, k: usize) -> anyhow::Result<f32> {
    let name = env.string(k);
    Ok(float(env.call(F_CVAR, &[name])?))
}

fn cvar_string(env: &mut RuleEnv, k: usize) -> anyhow::Result<[u32; 3]> {
    let name = env.string(k);
    env.call(F_CVAR_STRING, &[name])
}

fn register(env: &mut RuleEnv, name: [u32; 3], value: [u32; 3]) -> anyhow::Result<()> {
    env.call(F_REGISTERCVAR, &[name, value])?;
    Ok(())
}

fn print(env: &mut RuleEnv, parts: &[[u32; 3]]) -> anyhow::Result<()> {
    env.call(F_PRINT, parts)?;
    Ok(())
}

/// The map change, told as done.
fn changed(env: &mut RuleEnv) -> Out {
    env.set_global_float(G_ALREADY_CHANGED, 1.0);
    Ok(Some(arg(1.0)))
}

/// `map_list_get_position`: the current map's place in the list:
/// `_g_maplist_index` if it holds it, else its first place, else
/// `_g_maplist_index` anyway (the rotation goes on from there).
pub(super) const MAP_LIST_GET_POSITION: Rule = rule("map_list_get_position", 0x1d6e46f28fb80010, &[], 1, |env, _| {
    let idx = cvar(env, S_INDEX)?;
    let mapname = g(env, G_MAPNAME);
    if idx >= 0.0 && idx < env.global_float(G_COUNT) {
        let m = list_get(env, idx)?;
        if same(env, mapname, m) {
            return Ok(Some(arg(idx)));
        }
    }
    let mut pos = 0.0;
    while pos < env.global_float(G_COUNT) {
        let m = list_get(env, pos)?;
        if same(env, mapname, m) {
            return Ok(Some(arg(pos)));
        }
        pos += 1.0;
    }
    Ok(Some(arg(idx)))
});

/// `map_has_right_size(map)`: `TRUE` unless `maps/MAP.sizes` (its first
/// two lines: the fewest and most players) leaves the players out.
pub(super) const MAP_HAS_RIGHT_SIZE: Rule = rule("map_has_right_size", 0x7f97388ac8ca56ff, &[1], 1, |env, a| {
    let (maps, sizes) = (env.string(S_MAPS), env.string(S_SIZES));
    let name = env.call(F_STRCAT, &[maps, a[0], sizes])?;
    let fh = arg(float(env.call(F_FOPEN, &[name, arg(FILE_READ)])?));
    if float(fh) < 0.0 {
        return Ok(Some(arg(1.0)));
    }
    let line = env.call(F_FGETS, &[fh])?;
    let min = float(env.call(F_STOF, &[line])?);
    let line = env.call(F_FGETS, &[fh])?;
    let max = float(env.call(F_STOF, &[line])?);
    env.call(F_FCLOSE, &[fh])?;
    let players = env.global_float(G_PLAYER_COUNT);
    Ok(Some(arg(if players < min || players > max { 0.0 } else { 1.0 })))
});

/// `map_mark_as_recent(m)`: `m` put first in `_g_maplist_mostrecent`,
/// which keeps `g_maplist_mostrecent_count` maps (none below 1).
pub(super) const MAP_MARK_AS_RECENT: Rule = rule("map_mark_as_recent", 0xeb9548260384ed33, &[1], 0, |env, a| {
    let (name, empty) = (env.string(S_MOSTRECENT), env.string(S_EMPTY));
    register(env, name, empty)?;
    let mut n = cvar(env, S_MOSTRECENT_COUNT)?;
    if n < 1.0 {
        env.call(F_CVAR_SET, &[name, empty])?;
        return void!(env);
    }
    let mut tail = env.call(F_CVAR_STRING, &[name])?;
    let mut list = a[0];
    n -= 1.0;
    let space = env.string(S_SPACE);
    let mut i = 0.0;
    while i < n && !is_empty(env, tail) {
        let head = env.call(F_CAR, &[tail])?;
        tail = env.call(F_CDR, &[tail])?;
        list = env.call(F_STRCAT, &[list, space, head])?;
        i += 1.0;
    }
    env.call(F_CVAR_SET, &[name, list])?;
    void!(env)
});

/// `map_check(position, pass)`: whether map `position` may come next:
/// not a recent one (first pass), one for this game type, with the
/// right number of players (but on the second pass).
pub(super) const MAP_CHECK: Rule = rule("map_check", 0xb72602730d773637, &[1, 1], 1, |env, a| {
    let pass = float(a[1]);
    let m = list_get(env, float(a[0]))?;
    if pass <= 1.0 && truth(env.call(F_IS_RECENT, &[m])?) {
        return Ok(Some(arg(0.0)));
    }
    if !truth(env.call(F_CHECK_MAP, &[m])?) {
        return Ok(Some(arg(0.0)));
    }
    if pass == 2.0 {
        return Ok(Some(arg(1.0)));
    }
    Ok(Some(arg(if truth(env.call(F_RIGHT_SIZE, &[m])?) { 1.0 } else { 0.0 })))
});

/// `map_next_set(name)`: the map to load next (`map_name_stored`).
pub(super) const MAP_NEXT_SET: Rule = rule("map_next_set", 0xedbb4e8ff45a1881, &[1], 0, |env, a| {
    let stored = g(env, G_STORED);
    env.call(F_UNZONE, &[stored])?;
    let kept = env.call(F_ZONE, &[a[0]])?;
    env.set_global(G_STORED, kept[0]);
    void!(env)
});

/// `map_goto_set_index(position)`: map `position` of the list next,
/// its place kept in `_g_maplist_index`.
pub(super) const MAP_GOTO_SET_INDEX: Rule = rule("map_goto_set_index", 0x686493ade3abc43c, &[1], 0, |env, a| {
    let (name, empty) = (env.string(S_INDEX), env.string(S_EMPTY));
    register(env, name, empty)?;
    let text = env.call(F_FTOS, &[a[0]])?;
    env.call(F_CVAR_SET, &[name, text])?;
    let m = list_get(env, float(a[0]))?;
    env.call(F_NEXT_SET, &[m])?;
    void!(env)
});

/// `map_change`: the next map loaded (`map_info_load_map`), told.
pub(super) const MAP_CHANGE: Rule = rule("map_change", 0xf96343a03feb627a, &[], 0, |env, _| {
    let (head, newline, stored) = (env.string(S_LOADING), env.string(S_NEWLINE), g(env, G_STORED));
    print(env, &[head, stored, newline])?;
    let stored = g(env, G_STORED);
    env.call(F_LOAD_MAP, &[stored])?;
    void!(env)
});

/// `map_list_method_iterate`: the first map after the current one that
/// may come next (`map_check`, first pass then second), else -1.
pub(super) const MAP_LIST_METHOD_ITERATE: Rule = rule("map_list_method_iterate", 0x9ec769fedf67df3a, &[], 1, |env, _| {
    for pass in [1.0, 2.0] {
        let mut i = 1.0;
        while i < env.global_float(G_COUNT) {
            let at = arg(i + env.global_float(G_CURRENT));
            let index = env.call(F_MOD, &[at, g(env, G_COUNT)])?;
            if truth(env.call(F_CHECK, &[index, arg(pass)])?) {
                return Ok(Some(index));
            }
            i += 1.0;
        }
    }
    Ok(Some(arg(-1.0)))
});

/// `map_list_method_random`: another map than the current one at random
/// that may come next, 43 tries, else -1.
pub(super) const MAP_LIST_METHOD_RANDOM: Rule = rule("map_list_method_random", 0x2f9525b7f65fc1dd, &[], 1, |env, _| {
    let mut i = 0.0;
    while i <= TRIES {
        let x = float(env.call(F_RANDOM, &[])?);
        let step = env.call(F_FLOOR, &[arg(x * (env.global_float(G_COUNT) - 1.0) + 1.0)])?;
        let at = arg(env.global_float(G_CURRENT) + float(step));
        let index = env.call(F_MOD, &[at, g(env, G_COUNT)])?;
        if truth(env.call(F_CHECK, &[index, arg(1.0)])?) {
            return Ok(Some(index));
        }
        i += 1.0;
    }
    Ok(Some(arg(-1.0)))
});

/// `map_list_save`: the list kept in `_g_maplist`, cut into
/// `_g_maplistN` past 16380 characters, an empty one after the last.
///
/// Compatibility: the QuakeC's unbraced `else` sets `_g_maplistN` for
/// every part, the first too (`_g_maplist0`), and registers
/// `_g_maplist` with the parts' count after the first.
pub(super) const MAP_LIST_SAVE: Rule = rule("map_list_save", 0xfb235261d3dc028b, &[], 0, |env, _| {
    let (list, empty, space) = (env.string(S_LIST), env.string(S_EMPTY), env.string(S_SPACE));
    register(env, list, empty)?;
    let mut list_num = 0.0f32;
    let n = size(env, g(env, G_ARRAY))?;
    let mut ml = empty;
    let mut ml_len = 0.0f32;
    // `_g_maplistN` set to `text`.
    let set_part = |env: &mut RuleEnv, number: f32, text: [u32; 3]| -> anyhow::Result<()> {
        let number = env.call(F_FTOS, &[arg(number)])?;
        let name = env.call(F_STRCAT, &[list, number])?;
        env.call(F_CVAR_SET, &[name, text])?;
        Ok(())
    };
    let register_count = |env: &mut RuleEnv, number: f32| -> anyhow::Result<()> {
        let number = env.call(F_FTOS, &[arg(number)])?;
        register(env, list, number)
    };
    let mut i = 0.0;
    while i < n {
        let m = list_get(env, i)?;
        let m_len = float(env.call(F_STRLEN, &[m])?) + 1.0;
        if m_len + ml_len > CVAR_TEXT {
            if list_num == 0.0 {
                env.call(F_CVAR_SET, &[list, ml])?;
            } else {
                register_count(env, list_num)?;
            }
            set_part(env, list_num, ml)?;
            ml = empty;
            list_num += 1.0;
        }
        ml = env.call(F_STRCAT, &[ml, space, m])?;
        ml_len += m_len;
        i += 1.0;
    }
    if list_num == 0.0 {
        env.call(F_CVAR_SET, &[list, ml])?;
    } else {
        register_count(env, list_num)?;
        set_part(env, list_num, ml)?;
    }
    list_num += 1.0;
    register_count(env, list_num)?;
    set_part(env, list_num, empty)?;
    void!(env)
});

/// `map_list_method_shuffle(exponent)`: the current map put back at a
/// random place of the list (further with a higher `exponent`), until
/// the one now there may come next (43 tries; the list saved); else -1.
pub(super) const MAP_LIST_METHOD_SHUFFLE: Rule = rule("map_list_method_shuffle", 0xc9694821885bc0a9, &[1], 1, |env, a| {
    let exponent = float(a[0]);
    let mut i = 0.0;
    while i <= TRIES {
        let list = env.call(F_CREATE, &[])?;
        let x = env.call(F_RANDOM, &[])?;
        let place = float(env.call(F_POW, &[x, arg(qdiv(1.0, exponent))])?);
        let place = place * (env.global_float(G_COUNT) - 1.0);
        let place = float(env.call(F_CEIL, &[arg(place)])?) + 1.0;
        let mut j = 1.0;
        while j < place {
            let m = list_get(env, j)?;
            add(env, list, m)?;
            j += 1.0;
        }
        let m = list_get(env, 0.0)?;
        add(env, list, m)?;
        j = place;
        while j < env.global_float(G_COUNT) {
            let m = list_get(env, j)?;
            add(env, list, m)?;
            j += 1.0;
        }
        env.call(F_DELETE, &[g(env, G_ARRAY)])?;
        env.set_global(G_ARRAY, list[0]);
        env.set_global_float(G_CURRENT, place - 1.0);
        if truth(env.call(F_CHECK, &[g(env, G_CURRENT), arg(1.0)])?) {
            env.call(F_SAVE, &[])?;
            return Ok(Some(g(env, G_CURRENT)));
        }
        i += 1.0;
    }
    Ok(Some(arg(-1.0)))
});

/// `map_list_filter`: the list's maps that may be played (second pass of
/// `map_check`) kept.
pub(super) const MAP_LIST_FILTER: Rule = rule("map_list_filter", 0x8629ada3da61bfe6, &[], 0, |env, _| {
    let n = size(env, g(env, G_ARRAY))?;
    let list = env.call(F_CREATE, &[])?;
    let mut i = 0.0;
    while i < n {
        if truth(env.call(F_CHECK, &[arg(i), arg(2.0)])?) {
            let m = list_get(env, i)?;
            add(env, list, m)?;
        }
        i += 1.0;
    }
    env.call(F_DELETE, &[g(env, G_ARRAY)])?;
    env.set_global(G_ARRAY, list[0]);
    let count = size(env, g(env, G_ARRAY))?;
    env.set_global_float(G_COUNT, count);
    void!(env)
});

/// `map_list_allowed_maps(required, forbidden)`: a new list of the maps
/// for the current game type (or Rexuiz's game type vote's) with those
/// flags.
pub(super) const MAP_LIST_ALLOWED_MAPS: Rule = rule("map_list_allowed_maps", 0x5a02b1030ee6f774, &[1, 1], 1, |env, a| {
    let (required, forbidden) = (a[0], a[1]);
    env.call(F_ENUMERATE, &[])?;
    let mask = if env.global_true(G_RM_ACTIVE) {
        env.call(F_RM_MASK, &[])?
    } else {
        let game = env.call(F_GAME_TYPE_CURRENT, &[])?;
        env.call(F_TYPE_FROM_GAME_TYPE, &[game])?
    };
    env.call(F_FILTER_GAME_TYPE, &[mask, required, forbidden, arg(0.0)])?;
    let list = env.call(F_CREATE, &[])?;
    let mut i = 0.0;
    while i < env.global_float(G_INFO_COUNT) {
        let k = env.call(F_LOOKUP, &[arg(i)])?;
        let m = env.call(F_GLOB_ITEM, &[k])?;
        add(env, list, m)?;
        i += 1.0;
    }
    Ok(Some(list))
});

/// `map_list_load`: the list read back from `_g_maplist`, `_g_maplist1`,
/// … up to an empty one.
pub(super) const MAP_LIST_LOAD: Rule = rule("map_list_load", 0x7cb668a24bc86b85, &[], 0, |env, _| {
    let mut list_num = 0.0;
    let mut list = cvar_string(env, S_LIST)?;
    if Vm::truth(env.call(F_SIZE, &[g(env, G_ARRAY)])?[0]) {
        env.call(F_DELETE, &[g(env, G_ARRAY)])?;
        let array = env.call(F_CREATE, &[])?;
        env.set_global(G_ARRAY, array[0]);
    }
    let space = env.string(S_SPACE);
    while !is_empty(env, list) {
        let n = float(env.call(F_TOKENIZE, &[list, space])?);
        let mut i = 0.0;
        while i < n {
            let m = env.call(F_ARGV, &[arg(i)])?;
            add(env, g(env, G_ARRAY), m)?;
            i += 1.0;
        }
        list_num += 1.0;
        let number = env.call(F_FTOS, &[arg(list_num)])?;
        let name = env.string(S_LIST);
        let name = env.call(F_STRCAT, &[name, number])?;
        list = env.call(F_CVAR_STRING, &[name])?;
    }
    let count = size(env, g(env, G_ARRAY))?;
    env.set_global_float(G_COUNT, count);
    void!(env)
});

/// `map_list_reset`: the list made again from the maps allowed, without
/// `g_maplist_exclude`'s, those that may be played kept, shuffled with
/// `g_maplist_shuffle`; its first map current; saved.
pub(super) const MAP_LIST_RESET: Rule = rule("map_list_reset", 0x75d4a25c0f402607, &[], 0, |env, _| {
    let message = env.string(S_BUILDING);
    print(env, &[message])?;
    let space = env.string(S_SPACE);
    let exclude = cvar_string(env, S_EXCLUDE)?;
    let exclude = env.call(F_STRCAT, &[space, exclude, space])?;
    env.call(F_DELETE, &[g(env, G_ARRAY)])?;
    let array = env.call(F_CREATE, &[])?;
    env.set_global(G_ARRAY, array[0]);
    let required = env.call(F_REQUIRED, &[])?;
    let forbidden = env.call(F_FORBIDDEN, &[])?;
    let allowed = env.call(F_ALLOWED, &[required, forbidden])?;
    let n = size(env, allowed)?;
    let mut i = 0.0;
    while i < n {
        let h = env.call(F_GET, &[allowed, arg(i)])?;
        let word = env.call(F_STRCAT, &[space, h, space])?;
        if float(env.call(F_STRSTROFS, &[exclude, word, arg(0.0)])?) >= 0.0 {
            let (head, tail) = (env.string(S_MAP), env.string(S_EXCLUDED));
            print(env, &[head, h, tail])?;
        } else {
            add(env, g(env, G_ARRAY), h)?;
        }
        i += 1.0;
    }
    let count = size(env, g(env, G_ARRAY))?;
    env.set_global_float(G_COUNT, count);
    env.call(F_DELETE, &[allowed])?;
    env.call(F_FILTER, &[])?;
    let total = env.call(F_FTOS, &[g(env, G_COUNT)])?;
    let (head, newline) = (env.string(S_TOTAL), env.string(S_NEWLINE));
    print(env, &[head, total, newline])?;
    if Vm::truth(cvar(env, S_SHUFFLE)?.to_bits()) {
        env.call(F_SHUFFLE, &[])?;
    }
    env.set_global_float(G_CURRENT, 0.0);
    let (name, zero) = (env.string(S_INDEX), env.string(S_ZERO));
    register(env, name, zero)?;
    env.call(F_CVAR_SET, &[name, zero])?;
    env.call(F_SAVE, &[])?;
    void!(env)
});

/// `map_list_init`: once, the list read back, filtered again (and
/// shuffled with `g_maplist_shuffle`) when `g_maplist`,
/// `g_maplist_exclude` or the game type changed since, made again if
/// empty (an error if still empty); the current map's place found.
pub(super) const MAP_LIST_INIT: Rule = rule("map_list_init", 0xef479c326f38021c, &[], 0, |env, _| {
    if env.global_true(G_INIT_DONE) {
        return void!(env);
    }
    env.set_global_float(G_INIT_DONE, 1.0);
    let (list, list1, empty) = (env.string(S_LIST), env.string(S_LIST1), env.string(S_EMPTY));
    register(env, list, empty)?;
    register(env, list1, empty)?;
    let array = env.call(F_CREATE, &[])?;
    env.set_global(G_ARRAY, array[0]);
    env.call(F_LOAD, &[])?;
    let s = cvar_string(env, S_MAPLIST)?;
    let se = cvar_string(env, S_EXCLUDE)?;
    let gt = env.call(F_FTOS, &[g(env, G_FILTER_MASK)])?;
    let (gametype, source, source_exclude) = (env.string(S_GAMETYPE), env.string(S_SOURCE), env.string(S_SOURCE_EXCLUDE));
    for name in [gametype, source, source_exclude] {
        register(env, name, empty)?;
    }
    let mut changed = false;
    for (name, value) in [(source, s), (source_exclude, se), (gametype, gt)] {
        let was = env.call(F_CVAR_STRING, &[name])?;
        if !same(env, value, was) {
            changed = true;
            break;
        }
    }
    if changed {
        let message = env.string(S_REFILTERING);
        print(env, &[message])?;
        env.call(F_CVAR_SET, &[gametype, gt])?;
        env.call(F_CVAR_SET, &[list, s])?;
        env.call(F_CVAR_SET, &[list1, empty])?;
        env.call(F_LOAD, &[])?;
        env.call(F_FILTER, &[])?;
        env.call(F_SAVE, &[])?;
        env.call(F_CVAR_SET, &[source, s])?;
        env.call(F_CVAR_SET, &[source_exclude, se])?;
        if Vm::truth(cvar(env, S_SHUFFLE)?.to_bits()) {
            env.call(F_SHUFFLE, &[])?;
        }
    }
    if env.global_float(G_COUNT) == 0.0 {
        env.call(F_RESET, &[])?;
    }
    if env.global_float(G_COUNT) == 0.0 {
        let message = env.string(S_EMPTY_LIST);
        env.call(F_ERROR, &[message])?;
    }
    let position = env.call(F_POSITION, &[])?;
    let current = env.call(F_BOUND, &[arg(0.0), position, arg(env.global_float(G_COUNT) - 1.0)])?;
    env.set_global(G_CURRENT, current[0]);
    void!(env)
});

/// `map_list_on_restore`: the list made ready again after a saved game
/// is loaded, if it was.
pub(super) const MAP_LIST_ON_RESTORE: Rule = rule("map_list_on_restore", 0x957e43616adcf414, &[], 0, |env, _| {
    if env.global_true(G_INIT_DONE) {
        env.set_global_float(G_INIT_DONE, 0.0);
        env.call(F_INIT, &[])?;
    }
    void!(env)
});

/// `map_list_next_get`: the next map's name (set as next), chosen
/// shuffled (`g_maplist_shuffle`), at random (`g_maplist_selectrandom`)
/// or in order, else the current one if it may be played; `""` if none.
pub(super) const MAP_LIST_NEXT_GET: Rule = rule("map_list_next_get", 0xe1689f42de61321d, &[], 1, |env, _| {
    env.call(F_INIT, &[])?;
    let mut next = -1.0;
    if cvar(env, S_SHUFFLE)? > 0.0 {
        let exponent = cvar(env, S_SHUFFLE)? + 1.0;
        next = float(env.call(F_METHOD_SHUFFLE, &[arg(exponent)])?);
    }
    if next == -1.0 && Vm::truth(cvar(env, S_SELECTRANDOM)?.to_bits()) {
        next = float(env.call(F_METHOD_RANDOM, &[])?);
    }
    if next == -1.0 {
        next = float(env.call(F_METHOD_ITERATE, &[])?);
    }
    if next == -1.0 && truth(env.call(F_CHECK, &[g(env, G_CURRENT), arg(2.0)])?) {
        next = env.global_float(G_CURRENT);
    }
    if next >= 0.0 {
        env.call(F_SET_INDEX, &[arg(next)])?;
        return Ok(Some(list_get(env, next)?));
    }
    Ok(Some(env.string(S_EMPTY)))
});

/// `map_do_next_override`: `TRUE` when the next map is not the vote's:
/// the campaign's (or its end), the server quitting when only bots are
/// left (`quit_when_empty`) or for another (`quit_and_redirect`), a
/// restart asked by a plugin, or `nextmap` (if it has the game type;
/// Rexuiz's game type vote then starts, else the map changes).
pub(super) const MAP_DO_NEXT_OVERRIDE: Rule = rule("map_do_next_override", 0xe1b949df2b5fea40, &[], 1, |env, _| {
    if env.global_true(G_CAMPAIGN) {
        env.call(F_CAMPAIGN_POST, &[])?;
        if !env.global_true(G_TRANSITION) {
            return changed(env);
        }
    }
    if Vm::truth(cvar(env, S_QUIT_WHEN_EMPTY)?.to_bits()) && env.global_float(G_PLAYER_COUNT) <= env.global_float(G_BOT_COUNT) {
        let quit = env.string(S_QUIT);
        env.call(F_LOCALCMD, &[quit])?;
        return changed(env);
    }
    let target = cvar_string(env, S_REDIRECT)?;
    if !is_empty(env, target) {
        let target = cvar_string(env, S_REDIRECT)?;
        let kept = env.call(F_ZONE, &[target])?;
        env.set_global(G_REDIRECTION, kept[0]);
        return changed(env);
    }
    if truth(env.call(F_PLUGIN_RESTART, &[])?) {
        let restart = env.string(S_RESTART);
        env.call(F_LOCALCMD, &[restart])?;
        return changed(env);
    }
    let next = cvar_string(env, S_NEXTMAP)?;
    if !is_empty(env, next) {
        let (head, tail) = (env.string(S_HAVE_NEXTMAP), env.string(S_CLOSE));
        print(env, &[head, next, tail])?;
        if truth(env.call(F_CHECK_MAP, &[next])?) {
            let message = env.string(S_NEXTMAP_OK);
            print(env, &[message])?;
            env.call(F_NEXT_SET, &[next])?;
            if env.global_true(G_RM_ACTIVE) {
                env.call(F_RM_VOTE, &[next])?;
                return Ok(Some(arg(1.0)));
            }
            env.call(F_CHANGE, &[])?;
            return changed(env);
        }
        let message = env.string(S_NEXTMAP_BAD);
        print(env, &[message])?;
    }
    Ok(Some(arg(0.0)))
});

/// `map_goto_next`: once, the next map of the list loaded; the list made
/// again if none can be played (an error if still none).
pub(super) const MAP_GOTO_NEXT: Rule = rule("map_goto_next", 0x5a4ba45843c6b975, &[], 0, |env, _| {
    if env.global_true(G_ALREADY_CHANGED) {
        return void!(env);
    }
    env.set_global_float(G_ALREADY_CHANGED, 1.0);
    for allow_reset in [true, false] {
        let next = env.call(F_NEXT_GET, &[])?;
        if !is_empty(env, next) {
            break;
        }
        if allow_reset {
            let message = env.string(S_NO_PLAYABLE);
            print(env, &[message])?;
            env.call(F_RESET, &[])?;
        } else {
            let message = env.string(S_BROKEN);
            env.call(F_ERROR, &[message])?;
        }
    }
    env.call(F_CHANGE, &[])?;
    void!(env)
});

/// `map_goto(m)`: map `m` set as `nextmap` (the time limit off) if it has
/// the current game type (or the game type vote's), and loaded at once
/// once the vote started or the map changed; the answer to tell.
pub(super) const MAP_GOTO: Rule = rule("map_goto", 0xc0baefc4712d36f7, &[1], 1, |env, a| {
    let m = a[0];
    let types = float(env.call(F_GAME_TYPES, &[m])?);
    let game = env.call(F_GAME_TYPE_CURRENT, &[])?;
    let kind = float(env.call(F_TYPE_FROM_GAME_TYPE, &[game])?);
    let mask = rexuiz_game::quakec::bitor(kind, env.global_float(G_VOTE_MASK) as i32);
    if bitand(types, mask as i32) == 0.0 {
        return Ok(Some(env.string(S_NOT_AVAILABLE)));
    }
    let (nextmap, timelimit, off) = (env.string(S_NEXTMAP), env.string(S_TIMELIMIT), env.string(S_MINUS_ONE));
    env.call(F_CVAR_SET, &[nextmap, m])?;
    env.call(F_CVAR_SET, &[timelimit, off])?;
    if env.global_true(G_VOTE_INITIALIZED) || env.global_true(G_ALREADY_CHANGED) {
        let answer = if truth(env.call(F_NEXT_OVERRIDE, &[])?) { S_INITIATED } else { S_NO };
        return Ok(Some(env.string(answer)));
    }
    Ok(Some(env.string(S_AFTER_SCOREBOARD)))
});

/// `map_list_shuffle`: the list's maps swapped at random, each with any.
pub(super) const MAP_LIST_SHUFFLE: Rule = rule("map_list_shuffle", 0x76700eb708e83fcc, &[], 0, |env, _| {
    let n = size(env, g(env, G_ARRAY))?;
    let mut i = 0.0;
    while i < n {
        let x = float(env.call(F_RANDOM, &[])?);
        let j = float(env.call(F_FLOOR, &[arg(x * n)])?);
        if i != j {
            let s1 = list_get(env, i)?;
            let s2 = list_get(env, j)?;
            let array = g(env, G_ARRAY);
            env.call(F_SET, &[array, arg(i), s2])?;
            env.call(F_SET, &[array, arg(j), s1])?;
        }
        i += 1.0;
    }
    void!(env)
});

/// `map_intermission_screenshot`: each real client asked to take a
/// screenshot (`sv_autoscreenshot`).
pub(super) const MAP_INTERMISSION_SCREENSHOT: Rule = rule("map_intermission_screenshot", 0xffa29a303ee24b51, &[], 0, |env, _| {
    let mut e = 0;
    loop {
        e = env.call(F_NEXTENT, &[ent(e)])?[0];
        if !Vm::truth(e) || float(env.call(F_NUM_FOR_EDICT, &[ent(e)])?) > env.global_float(G_CLIENT_MAX) {
            break;
        }
        if bitand(env.field_float(e, FLAGS)?, FL_CLIENT) == 0.0 || float(env.call(F_CLIENTTYPE, &[ent(e)])?) != CLIENTTYPE_REAL {
            continue;
        }
        let text = env.string(S_SCREENSHOT);
        env.call(F_STUFFCMD, &[ent(e), text])?;
    }
    void!(env)
});

/// `map_intermission_think`: each frame of the intermission, the game
/// type vote's turn, else the map vote started.
pub(super) const MAP_INTERMISSION_THINK: Rule = rule("map_intermission_think", 0xc79793caca029ad8, &[], 0, |env, _| {
    let me = env.global(G_SELF);
    env.set_field_float(me, NEXTTHINK, env.global_float(G_TIME) + env.global_float(G_FRAMETIME))?;
    if truth(env.call(F_TYPE_VOTE_THINK, &[])?) {
        return void!(env);
    }
    env.call(F_VOTE_START, &[])?;
    void!(env)
});
