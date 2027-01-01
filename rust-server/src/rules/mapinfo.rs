//! The maps' information (`menu-server/map_info.qc`,
//! `server/map_info.qc`): the maps found, filtered and sorted, their
//! flags and recent maps. Switched by `sv_rust_map_info`.

use super::{arg, qdiv};
use crate::vm::{Rule, RuleEnv, RuleRun, Vm};
use rexuiz_game::quakec::{bitand, bitor};

/// A void function's return: its first return slot unchanged.
macro_rules! void {
    ($env:expr) => {
        Ok(Some([$env.vm.globals[0]; 3]))
    };
}

/// `map_info_forbidden_flags`: the flags of maps that may not be
/// played: `MAP_INFO_FLAG_FORBIDDEN`, hidden ones unless
/// `g_maplist_allow_hidden`, frustrating ones unless
/// `g_maplist_allow_frustrating`.
pub(super) const MAP_INFO_FORBIDDEN_FLAGS: Rule = Rule {
    function: "map_info_forbidden_flags",
    cvar: "sv_rust_map_info",
    code: 0xca8f28a59750dbdc,
    parms: &[],
    returns: 1,
    fields: &[],
    globals: &["MAP_INFO_FLAG_FORBIDDEN", "MAP_INFO_FLAG_HIDDEN", "MAP_INFO_FLAG_FRUSTRATING"],
    calls: &["cvar"],
    strings: &["g_maplist_allow_hidden", "g_maplist_allow_frustrating"],
    run: RuleRun::Acts(|env, _| {
        let mut flags = env.global_float(0);
        for (k, g) in [(0, 1), (1, 2)] {
            let name = env.string(k);
            if !Vm::truth(env.call(0, &[name])?[0]) {
                flags = bitor(flags, env.global_float(g) as i32);
            }
        }
        Ok(Some(arg(flags)))
    }),
};

/// `map_info_required_flags`: the flags maps must have: frustrating
/// ones only with `g_maplist_allow_frustrating` above 1.
pub(super) const MAP_INFO_REQUIRED_FLAGS: Rule = Rule {
    function: "map_info_required_flags",
    cvar: "sv_rust_map_info",
    code: 0x77fc3e7323c9d666,
    parms: &[],
    returns: 1,
    fields: &[],
    globals: &["MAP_INFO_FLAG_FRUSTRATING"],
    calls: &["cvar"],
    strings: &["g_maplist_allow_frustrating"],
    run: RuleRun::Acts(|env, _| {
        let name = env.string(0);
        let mut flags = 0.0;
        if f32::from_bits(env.call(0, &[name])?[0]) > 1.0 {
            flags = bitor(flags, env.global_float(0) as i32);
        }
        Ok(Some(arg(flags)))
    }),
};

/// `map_is_recent(m)`: `TRUE` if map `m` is a word of
/// `_g_maplist_mostrecent`.
pub(super) const MAP_IS_RECENT: Rule = Rule {
    function: "map_is_recent",
    cvar: "sv_rust_map_info",
    code: 0x6aff37193472d793,
    parms: &[1],
    returns: 1,
    fields: &[],
    globals: &[],
    calls: &["cvar_string", "vm_strcat", "vm_strstrofs"],
    strings: &["_g_maplist_mostrecent", " "],
    run: RuleRun::Acts(|env, a| {
        let (name, space) = (env.string(0), env.string(1));
        let recent = env.call(0, &[name])?;
        let recent = env.call(1, &[space, recent, space])?;
        let map = env.call(1, &[space, a[0], space])?;
        let at = f32::from_bits(env.call(2, &[recent, map, arg(0.0)])?[0]);
        Ok(Some(arg(if at >= 0.0 { 1.0 } else { 0.0 })))
    }),
};

/// `map_info_glob_item(i)`: the name of the map file `i` found
/// (`maps/NAME.bsp` without `maps/` and `.bsp`).
pub(super) const MAP_INFO_GLOB_ITEM: Rule = Rule {
    function: "map_info_glob_item",
    cvar: "sv_rust_map_info",
    code: 0x4e7d5ba65bbca425,
    parms: &[1],
    returns: 1,
    fields: &[],
    globals: &["map_info_globhandle"],
    calls: &["search_getfilename", "vm_strlen", "vm_substring"],
    strings: &[],
    run: RuleRun::Acts(|env, a| {
        let file = env.call(0, &[[env.global(0), 0, 0], a[0]])?;
        let length = f32::from_bits(env.call(1, &[file])?[0]);
        Ok(Some(env.call(2, &[file, arg(5.0), arg(length - 9.0)])?))
    }),
};

/// `map_info_filter_list_lookup(i)`: the found map at place `i` of the
/// filtered list.
pub(super) const MAP_INFO_FILTER_LIST_LOOKUP: Rule = Rule {
    function: "map_info_filter_list_lookup",
    cvar: "sv_rust_map_info",
    code: 0x5bd27f46bc489bff,
    parms: &[1],
    returns: 1,
    fields: &[],
    globals: &["map_info_filtered"],
    calls: &["vm_bufstr_get", "vm_stof"],
    strings: &[],
    run: RuleRun::Acts(|env, a| {
        let item = env.call(0, &[[env.global(0), 0, 0], a[0]])?;
        Ok(Some(env.call(1, &[item])?))
    }),
};

/// `map_info_filter_list_swap(i, j)`: places `i` and `j` of the
/// filtered list swapped (for the sort).
pub(super) const MAP_INFO_FILTER_LIST_SWAP: Rule = Rule {
    function: "map_info_filter_list_swap",
    cvar: "sv_rust_map_info",
    code: 0x5a3b427ed98690fc,
    // The third, unused: the sort passes it.
    parms: &[1, 1, 1],
    returns: 0,
    fields: &[],
    globals: &["map_info_filtered"],
    calls: &["vm_bufstr_get", "vm_bufstr_set"],
    strings: &[],
    run: RuleRun::Acts(|env, a| {
        let list = [env.global(0), 0, 0];
        let first = env.call(0, &[list, a[0]])?;
        let second = env.call(0, &[[env.global(0), 0, 0], a[1]])?;
        env.call(1, &[[env.global(0), 0, 0], a[0], second])?;
        env.call(1, &[[env.global(0), 0, 0], a[1], first])?;
        void!(env)
    }),
};

/// `map_info_filter_list_cmp(i, j)`: the names of the maps at places
/// `i` and `j` of the filtered list compared, case ignored.
pub(super) const MAP_INFO_FILTER_LIST_CMP: Rule = Rule {
    function: "map_info_filter_list_cmp",
    cvar: "sv_rust_map_info",
    code: 0x65ee8b72842e30a2,
    // The third, unused: the sort passes it.
    parms: &[1, 1, 1],
    returns: 1,
    fields: &[],
    globals: &["map_info_filtered"],
    calls: &["vm_bufstr_get", "vm_stof", "map_info_glob_item", "vm_strcasecmp"],
    strings: &[],
    run: RuleRun::Acts(|env, a| {
        let mut names = [[0u32; 3]; 2];
        for (name, place) in names.iter_mut().zip([a[0], a[1]]) {
            let item = env.call(0, &[[env.global(0), 0, 0], place])?;
            let item = env.call(1, &[item])?;
            *name = env.call(2, &[item])?;
        }
        Ok(Some(env.call(3, &[names[0], names[1]])?))
    }),
};

/// `map_info_bsp_name_by_id(i)`: the name of the map at place `i` of
/// the filtered list.
pub(super) const MAP_INFO_BSP_NAME_BY_ID: Rule = Rule {
    function: "map_info_bsp_name_by_id",
    cvar: "sv_rust_map_info",
    code: 0xe0ca0ed03c5332d0,
    parms: &[1],
    returns: 1,
    fields: &[],
    globals: &[],
    calls: &["map_info_filter_list_lookup", "map_info_glob_item"],
    strings: &[],
    run: RuleRun::Acts(|env, a| {
        let item = env.call(0, &[a[0]])?;
        Ok(Some(env.call(1, &[item])?))
    }),
};

/// `map_info_get_by_id(i)`: the map at place `i` of the filtered list
/// read into the `map_info_map_*` globals; `TRUE` if it could be.
pub(super) const MAP_INFO_GET_BY_ID: Rule = Rule {
    function: "map_info_get_by_id",
    cvar: "sv_rust_map_info",
    code: 0xcace4532faa6bd1b,
    parms: &[1],
    returns: 1,
    fields: &[],
    globals: &[],
    calls: &["map_info_bsp_name_by_id", "map_info_get_by_name"],
    strings: &[],
    run: RuleRun::Acts(|env, a| {
        let name = env.call(0, &[a[0]])?;
        let found = env.call(1, &[name, arg(0.0), arg(0.0)])?;
        Ok(Some(arg(if Vm::truth(found[0]) { 1.0 } else { 0.0 })))
    }),
};

/// `map_info_check_map(m)`: whether map `m` can be played
/// (`map_info_check_map_keep_temps`), its information then cleared.
pub(super) const MAP_INFO_CHECK_MAP: Rule = Rule {
    function: "map_info_check_map",
    cvar: "sv_rust_map_info",
    code: 0x540bd649ffc40025,
    parms: &[1],
    returns: 1,
    fields: &[],
    globals: &[],
    calls: &["map_info_check_map_keep_temps", "map_info_clear_temps"],
    strings: &[],
    run: RuleRun::Acts(|env, a| {
        let result = env.call(0, &[a[0]])?;
        env.call(1, &[])?;
        Ok(Some(arg(f32::from_bits(result[0]))))
    }),
};

/// `map_info_get_game_types(m)`: the game types map `m` supports
/// (`map_info_map_supported_game_types`), 0 if it cannot be read; its
/// information then cleared.
pub(super) const MAP_INFO_GET_GAME_TYPES: Rule = Rule {
    function: "map_info_get_game_types",
    cvar: "sv_rust_map_info",
    code: 0x2fbe2ba719527fea,
    parms: &[1],
    returns: 1,
    fields: &[],
    globals: &["map_info_map_supported_game_types"],
    calls: &["map_info_get_by_name", "map_info_clear_temps"],
    strings: &[],
    run: RuleRun::Acts(|env, a| {
        if !Vm::truth(env.call(0, &[a[0], arg(1.0), arg(0.0)])?[0]) {
            return Ok(Some(arg(0.0)));
        }
        let types = env.global(0);
        env.call(1, &[])?;
        Ok(Some([types, 0, 0]))
    }),
};

/// `map_info_fix_name(m)`: the map name `m` stands for
/// (`map_info_find_name`), or the null string.
pub(super) const MAP_INFO_FIX_NAME: Rule = Rule {
    function: "map_info_fix_name",
    cvar: "sv_rust_map_info",
    code: 0x663750eb94e65a89,
    parms: &[1],
    returns: 1,
    fields: &[],
    globals: &["map_info_find_name_match"],
    calls: &["map_info_find_name"],
    strings: &[],
    run: RuleRun::Acts(|env, a| {
        env.call(0, &[a[0]])?;
        Ok(Some([env.global(0), 0, 0]))
    }),
};

/// `map_info_clear_temps`: the map read last forgotten: its texts the
/// null string, its game types and features none.
pub(super) const MAP_INFO_CLEAR_TEMPS: Rule = Rule {
    function: "map_info_clear_temps",
    cvar: "sv_rust_map_info",
    code: 0x9705efacd03d5860,
    parms: &[],
    returns: 0,
    fields: &[],
    globals: &[
        "map_info_map_bspname",
        "map_info_map_title",
        "map_info_map_description",
        "map_info_map_author",
        "map_info_map_clientstuff",
        "map_info_map_image",
        "map_info_map_supported_game_types",
        "map_info_map_supported_features",
    ],
    calls: &[],
    strings: &[],
    run: RuleRun::Acts(|env, _| {
        for g in 0..8 {
            env.set_global(g, 0);
        }
        void!(env)
    }),
};

/// `map_info_cache_destroy`: the maps' cache (a database of names and
/// a buffer of data) freed, if there is one.
pub(super) const MAP_INFO_CACHE_DESTROY: Rule = Rule {
    function: "map_info_cache_destroy",
    cvar: "sv_rust_map_info",
    code: 0xb0329586e46b7dcb,
    parms: &[],
    returns: 0,
    fields: &[],
    globals: &["map_info_cache_active", "map_info_cache_db_name_to_index", "map_info_cache_buf_index_to_map_data"],
    calls: &["db_close", "vm_buf_del"],
    strings: &[],
    run: RuleRun::Acts(|env, _| {
        if !env.global_true(0) {
            return void!(env);
        }
        env.call(0, &[[env.global(1), 0, 0]])?;
        env.call(1, &[[env.global(2), 0, 0]])?;
        env.set_global_float(0, 0.0);
        void!(env)
    }),
};

/// `map_info_cache_create`: a new, empty maps' cache, the previous one
/// freed.
pub(super) const MAP_INFO_CACHE_CREATE: Rule = Rule {
    function: "map_info_cache_create",
    cvar: "sv_rust_map_info",
    code: 0x1b9a472960d0faff,
    parms: &[],
    returns: 0,
    fields: &[],
    globals: &["map_info_cache_active", "map_info_cache_db_name_to_index", "map_info_cache_buf_index_to_map_data"],
    calls: &["map_info_cache_destroy", "db_create", "vm_buf_create"],
    strings: &[],
    run: RuleRun::Acts(|env, _| {
        env.call(0, &[])?;
        let db = env.call(1, &[])?;
        env.set_global(1, db[0]);
        let buf = env.call(2, &[])?;
        env.set_global(2, buf[0]);
        env.set_global_float(0, 1.0);
        void!(env)
    }),
};

/// `map_info_enumerate`: the map files (`maps/*.bsp`) searched again,
/// the previous search ended and the cache emptied.
pub(super) const MAP_INFO_ENUMERATE: Rule = Rule {
    function: "map_info_enumerate",
    cvar: "sv_rust_map_info",
    code: 0x78445372f8b196fc,
    parms: &[],
    returns: 0,
    fields: &[],
    globals: &["map_info_globopen", "map_info_globhandle", "map_info_globcount"],
    calls: &["search_end", "map_info_cache_create", "search_begin", "search_getsize"],
    strings: &["maps/*.bsp"],
    run: RuleRun::Acts(|env, _| {
        if env.global_true(0) {
            env.call(0, &[[env.global(1), 0, 0]])?;
        }
        env.call(1, &[])?;
        let pattern = env.string(0);
        let handle = env.call(2, &[pattern, arg(1.0), arg(1.0)])?;
        env.set_global(1, handle[0]);
        let count = env.call(3, &[[env.global(1), 0, 0]])?;
        env.set_global(2, count[0]);
        env.set_global_float(0, 1.0);
        void!(env)
    }),
};

/// `map_info_filter_free`: the filtered list freed, if there is one.
pub(super) const MAP_INFO_FILTER_FREE: Rule = Rule {
    function: "map_info_filter_free",
    cvar: "sv_rust_map_info",
    code: 0xe2045bc443781648,
    parms: &[],
    returns: 0,
    fields: &[],
    globals: &["map_info_filtered_allocated", "map_info_filtered"],
    calls: &["vm_buf_del"],
    strings: &[],
    run: RuleRun::Acts(|env, _| {
        if env.global_true(0) {
            env.call(0, &[[env.global(1), 0, 0]])?;
            env.set_global_float(0, 0.0);
        }
        void!(env)
    }),
};

/// `map_info_shutdown`: everything about the maps freed: the map read
/// last, the filtered list, the cache, the search (its handle `-1`).
pub(super) const MAP_INFO_SHUTDOWN: Rule = Rule {
    function: "map_info_shutdown",
    cvar: "sv_rust_map_info",
    code: 0x8672e9f1f9ee6ab1,
    parms: &[],
    returns: 0,
    fields: &[],
    globals: &["map_info_globopen", "map_info_globhandle"],
    calls: &["map_info_clear_temps", "map_info_filter_free", "map_info_cache_destroy", "search_end"],
    strings: &[],
    run: RuleRun::Acts(|env, _| {
        env.call(0, &[])?;
        env.call(1, &[])?;
        env.call(2, &[])?;
        if env.global_true(0) {
            env.call(3, &[[env.global(1), 0, 0]])?;
            env.set_global_float(1, -1.0);
            env.set_global_float(0, 0.0);
        }
        void!(env)
    }),
};

/// `map_info_find_name(s)`: the place in the filtered list of map `s`
/// (case ignored, the list sorted), or `-1`; `map_info_find_name_match`
/// its name, `map_info_find_name_first_result` the place searched.
///
/// Compatibility: Rexuiz tests the prefix the other way round from the
/// original (`strcasecmp(...) == 0` where `!= 0` was meant). A name no
/// map has gives the next map in the list (`gotomap nosuchmap` picks
/// the next one), a prefix of exactly one map gives none, and a prefix
/// shared by two maps gives none either. Kept as the QuakeC does it.
pub(super) const MAP_INFO_FIND_NAME: Rule = Rule {
    function: "map_info_find_name",
    cvar: "sv_rust_map_info",
    code: 0x2864891486ce59e6,
    parms: &[1],
    returns: 1,
    fields: &[],
    globals: &["map_info_count", "map_info_find_name_match", "map_info_find_name_first_result"],
    calls: &["floor", "map_info_filter_list_lookup", "map_info_glob_item", "vm_strcasecmp", "vm_strlen", "vm_substring"],
    strings: &[],
    run: RuleRun::Acts(|env, a| {
        let s = a[0];
        let name_at = |env: &mut RuleEnv, i: f32| -> anyhow::Result<[u32; 3]> {
            let item = env.call(1, &[arg(i)])?;
            env.call(2, &[item])
        };
        let cmp = |env: &mut RuleEnv, x: [u32; 3], y: [u32; 3]| -> anyhow::Result<f32> { Ok(f32::from_bits(env.call(3, &[x, y])?[0])) };
        // `name`'s first letters, as many as `s` has.
        let head = |env: &mut RuleEnv, name: [u32; 3]| -> anyhow::Result<[u32; 3]> {
            let length = env.call(4, &[s])?;
            env.call(5, &[name, arg(0.0), length])
        };
        let (mut l, mut r) = (0.0f32, env.global_float(0));
        while l != r {
            let m = f32::from_bits(env.call(0, &[arg((l + r) * 0.5)])?[0]);
            let name = name_at(env, m)?;
            env.set_global(1, name[0]);
            let order = cmp(env, [env.global(1), 0, 0], s)?;
            if order == 0.0 {
                return Ok(Some(arg(m)));
            }
            if order < 0.0 {
                l = m + 1.0;
            } else {
                r = m;
            }
        }
        let name = name_at(env, l)?;
        env.set_global(1, name[0]);
        env.set_global_float(2, l);
        let none = |env: &mut RuleEnv, first: bool| -> anyhow::Result<Option<[u32; 3]>> {
            env.set_global(1, 0);
            if first {
                env.set_global_float(2, -1.0);
            }
            Ok(Some(arg(-1.0)))
        };
        if l == env.global_float(0) {
            return none(env, true);
        }
        let start = head(env, [env.global(1), 0, 0])?;
        if cmp(env, start, s)? == 0.0 {
            return none(env, true);
        }
        if l == env.global_float(0) - 1.0 {
            return Ok(Some(arg(l)));
        }
        let next = name_at(env, l + 1.0)?;
        let start = head(env, next)?;
        if cmp(env, start, s)? == 0.0 {
            return none(env, false);
        }
        Ok(Some(arg(l)))
    }),
};

/// `map_info_filter_game_type(type, required, forbidden, abort)`: the
/// filtered list made again: the maps found that support one of the
/// game types `type`, with all the flags `required` and none of
/// `forbidden`, then sorted. With `abort`, a map whose information had
/// to be generated stops it (`map_info_progress` set, 0 returned) for
/// the next frame to go on; 1 once done.
pub(super) const MAP_INFO_FILTER_GAME_TYPE: Rule = Rule {
    function: "map_info_filter_game_type",
    cvar: "sv_rust_map_info",
    code: 0xcc9604312a6f37df,
    parms: &[1, 1, 1, 1],
    returns: 1,
    fields: &[],
    globals: &[
        "map_info_filtered_allocated",
        "map_info_filtered",
        "map_info_count",
        "map_info_filter_mask",
        "map_info_globcount",
        "map_info_progress",
        "map_info_map_supported_game_types",
        "map_info_map_flags",
    ],
    calls: &[
        "vm_buf_create",
        "map_info_glob_item",
        "map_info_get_by_name",
        "vm_ftos",
        "vm_bufstr_set",
        "map_info_clear_temps",
        "map_info_heapsort",
        "map_info_filter_list_swap",
        "map_info_filter_list_cmp",
    ],
    strings: &[],
    run: RuleRun::Acts(|env, a| {
        let [kind, required, forbidden, abort] = [a[0][0], a[1][0], a[2][0], a[3][0]].map(f32::from_bits);
        if !env.global_true(0) {
            env.set_global_float(0, 1.0);
            let list = env.call(0, &[])?;
            env.set_global(1, list[0]);
        }
        env.set_global_float(2, 0.0);
        env.set_global_float(3, kind);
        let (mut i, mut j) = (0.0f32, -1.0f32);
        while i < env.global_float(4) {
            let name = env.call(1, &[arg(i)])?;
            let got = f32::from_bits(env.call(2, &[name, arg(1.0), arg(0.0)])?[0]);
            if got == 2.0 && Vm::truth(abort.to_bits()) {
                env.set_global_float(5, qdiv(i, env.global_float(4)));
                return Ok(Some(arg(0.0)));
            }
            let flags = env.global_float(7);
            if bitand(env.global_float(6), kind as i32) != 0.0 && bitand(flags, forbidden as i32) == 0.0 && bitand(flags, required as i32) == required {
                j += 1.0;
                let text = env.call(3, &[arg(i)])?;
                env.call(4, &[[env.global(1), 0, 0], arg(j), text])?;
            }
            i += 1.0;
        }
        env.set_global_float(2, j + 1.0);
        env.call(5, &[])?;
        let (swap, cmp) = (env.function(7), env.function(8));
        env.call(6, &[[env.global(2), 0, 0], [swap, 0, 0], [cmp, 0, 0], [0; 3]])?;
        Ok(Some(arg(1.0)))
    }),
};

/// `map_info_check_map_keep_temps(s)`: 1 if map `s` can be read and
/// supports the filter's game types (`map_info_filter_mask`, else the
/// current game type's), 0 otherwise; its information kept.
pub(super) const MAP_INFO_CHECK_MAP_KEEP_TEMPS: Rule = Rule {
    function: "map_info_check_map_keep_temps",
    cvar: "sv_rust_map_info",
    code: 0xa239966a8fb90b6f,
    parms: &[1],
    returns: 1,
    fields: &[],
    globals: &["map_info_filter_mask", "map_info_map_supported_game_types"],
    calls: &["map_info_get_by_name", "game_type_current", "map_info_type_from_game_type"],
    strings: &[],
    run: RuleRun::Acts(|env, a| {
        if env.vm.string(a[0][0] as i32).is_empty() || !Vm::truth(env.call(0, &[a[0], arg(1.0), arg(0.0)])?[0]) {
            return Ok(Some(arg(0.0)));
        }
        let mask = if env.global_true(0) {
            env.global_float(0)
        } else {
            let current = env.call(1, &[])?;
            f32::from_bits(env.call(2, &[current])?[0])
        };
        Ok(Some(arg(if bitand(env.global_float(1), mask as i32) == 0.0 { 0.0 } else { 1.0 })))
    }),
};

/// `map_info_map_reset`: the map's information before reading it: no
/// title, description or author (`<TITLE>`…), no game types, features
/// or flags, empty client commands and fog, zero bounds, no DLC
/// (`_map_dlc`).
pub(super) const MAP_INFO_MAP_RESET: Rule = Rule {
    function: "map_info_map_reset",
    cvar: "sv_rust_map_info",
    code: 0xbb18392239442326,
    parms: &[],
    returns: 0,
    fields: &[],
    globals: &[
        "map_info_map_title",
        "map_info_map_description",
        "map_info_map_author",
        "map_info_map_supported_game_types",
        "map_info_map_supported_features",
        "map_info_map_flags",
        "map_info_map_clientstuff",
        "map_info_map_fog",
        "map_info_map_mins",
        "map_info_map_maxs",
    ],
    calls: &["cvar_set"],
    strings: &["<TITLE>", "<DESCRIPTION>", "<AUTHOR>", "", "_map_dlc"],
    run: RuleRun::Acts(|env, _| {
        for k in 0..3 {
            env.set_global(k, env.string(k)[0]);
        }
        for g in 3..6 {
            env.set_global_float(g, 0.0);
        }
        env.set_global(6, env.string(3)[0]);
        env.set_global(7, env.string(3)[0]);
        for g in [8, 9] {
            let at = env.global_ofs(g);
            env.vm.globals[at..at + 3].copy_from_slice(&[0; 3]);
        }
        let (name, empty) = (env.string(4), env.string(3));
        env.call(0, &[name, empty])?;
        Ok(Some([env.vm.globals[0]; 3]))
    }),
};

/// `map_info_type_from_game_type(t)`: the map type (`MAP_INFO_TYPE_*`)
/// game type `t` plays on, 0 for none. The pairs are the program's
/// constants (`GAME_TYPE_*`, `MAP_INFO_TYPE_*`).
pub(super) const MAP_INFO_TYPE_FROM_GAME_TYPE: Rule = Rule {
    function: "map_info_type_from_game_type",
    cvar: "sv_rust_map_info",
    code: 0xe7fbbd04cb3d4917,
    parms: &[1],
    returns: 1,
    fields: &[],
    globals: &[],
    calls: &[],
    strings: &[],
    run: RuleRun::Acts(|_, a| {
        const TYPES: [(f32, f32); 23] = [
            (1.0, 16.0),
            (2.0, 32.0),
            (15.0, 32.0),
            (16.0, 32.0),
            (3.0, 64.0),
            (4.0, 1.0),
            (5.0, 1.0),
            (6.0, 1.0),
            (7.0, 256.0),
            (8.0, 1024.0),
            (9.0, 1024.0),
            (10.0, 1024.0),
            (11.0, 4.0),
            (12.0, 8.0),
            (14.0, 4096.0),
            (17.0, 32768.0),
            (18.0, 16.0),
            (19.0, 65536.0),
            (23.0, 65536.0),
            (13.0, 2048.0),
            (20.0, 2.0),
            (21.0, 8192.0),
            (22.0, 131072.0),
        ];
        let t = f32::from_bits(a[0][0]);
        Ok(Some(arg(TYPES.iter().find(|&&(game, _)| game == t).map_or(0.0, |&(_, map)| map))))
    }),
};

/// `map_info_heapsort(n, swap, cmp, pass)`: places 0 to `n - 1` sorted
/// in place by heap sort, through the functions `swap(i, j, pass)` and
/// `cmp(i, j, pass)` (below 0: `i` first). The same comparisons and
/// swaps in the same order as the QuakeC, as they act on the program.
pub(super) const MAP_INFO_HEAPSORT: Rule = Rule {
    function: "map_info_heapsort",
    cvar: "sv_rust_map_info",
    code: 0x91267c50f143ab43,
    parms: &[1, 1, 1, 1],
    returns: 0,
    fields: &[],
    globals: &[],
    calls: &["floor"],
    strings: &[],
    run: RuleRun::Acts(|env, a| {
        let (n, swap, cmp, pass) = (f32::from_bits(a[0][0]), a[1][0] as usize, a[2][0] as usize, a[3]);
        let order = |env: &mut RuleEnv, i: f32, j: f32| -> anyhow::Result<f32> { Ok(f32::from_bits(env.call_function(cmp, &[arg(i), arg(j), pass])?[0])) };
        // Sift `root` down while its children stand before `last`.
        let sift = |env: &mut RuleEnv, mut root: f32, last: f32| -> anyhow::Result<()> {
            while root * 2.0 + 1.0 <= last {
                let mut child = root * 2.0 + 1.0;
                if child < last && order(env, child, child + 1.0)? < 0.0 {
                    child += 1.0;
                }
                if order(env, root, child)? < 0.0 {
                    env.call_function(swap, &[arg(root), arg(child), pass])?;
                    root = child;
                } else {
                    break;
                }
            }
            Ok(())
        };
        let mut start = f32::from_bits(env.call(0, &[arg((n - 2.0) * 0.5)])?[0]);
        while start >= 0.0 {
            sift(env, start, n - 1.0)?;
            start -= 1.0;
        }
        let mut end = n - 1.0;
        while end > 0.0 {
            env.call_function(swap, &[arg(0.0), arg(end), pass])?;
            end -= 1.0;
            sift(env, 0.0, end)?;
        }
        Ok(Some([env.vm.globals[0]; 3]))
    }),
};

/// `map_info_cache_store`: the map read last kept in the cache (its
/// place from the names' database, a new one at the buffer's end):
/// name, title, description, author, game types, features, flags and
/// image, eight strings in a row.
pub(super) const MAP_INFO_CACHE_STORE: Rule = Rule {
    function: "map_info_cache_store",
    cvar: "sv_rust_map_info",
    code: 0xb4331fb93b0b5833,
    parms: &[],
    returns: 0,
    fields: &[],
    globals: &[
        "map_info_cache_active",
        "map_info_cache_db_name_to_index",
        "map_info_cache_buf_index_to_map_data",
        "map_info_map_bspname",
        "map_info_map_title",
        "map_info_map_description",
        "map_info_map_author",
        "map_info_map_supported_game_types",
        "map_info_map_supported_features",
        "map_info_map_flags",
        "map_info_map_image",
    ],
    calls: &["db_get", "vm_buf_getsize", "vm_ftos", "db_put", "vm_bufstr_set", "vm_stof"],
    strings: &[],
    run: RuleRun::Acts(|env, _| {
        if !env.global_true(0) {
            return Ok(Some([env.vm.globals[0]; 3]));
        }
        let found = env.call(0, &[[env.global(1), 0, 0], [env.global(3), 0, 0]])?;
        let mut i = if env.vm.string(found[0] as i32).is_empty() {
            let i = env.call(1, &[[env.global(2), 0, 0]])?;
            let text = env.call(2, &[i])?;
            env.call(3, &[[env.global(1), 0, 0], [env.global(3), 0, 0], text])?;
            f32::from_bits(i[0])
        } else {
            f32::from_bits(env.call(5, &[found])?[0])
        };
        for g in 3..11 {
            let value = if (7..10).contains(&g) { env.call(2, &[[env.global(g), 0, 0]])? } else { [env.global(g), 0, 0] };
            env.call(4, &[[env.global(2), 0, 0], arg(i), value])?;
            i += 1.0;
        }
        Ok(Some([env.vm.globals[0]; 3]))
    }),
};

/// `map_info_cache_retrieve(map)`: the map's information from the cache
/// into the `map_info_map_*` globals; 1 if it was kept there, else 0.
pub(super) const MAP_INFO_CACHE_RETRIEVE: Rule = Rule {
    function: "map_info_cache_retrieve",
    cvar: "sv_rust_map_info",
    code: 0xe8ade4e6c8b7be33,
    parms: &[1],
    returns: 1,
    fields: &[],
    globals: &[
        "map_info_cache_active",
        "map_info_cache_db_name_to_index",
        "map_info_cache_buf_index_to_map_data",
        "map_info_map_bspname",
        "map_info_map_title",
        "map_info_map_description",
        "map_info_map_author",
        "map_info_map_supported_game_types",
        "map_info_map_supported_features",
        "map_info_map_flags",
        "map_info_map_image",
    ],
    calls: &["db_get", "vm_stof", "vm_bufstr_get"],
    strings: &[],
    run: RuleRun::Acts(|env, a| {
        if !env.global_true(0) {
            return Ok(Some(arg(0.0)));
        }
        let found = env.call(0, &[[env.global(1), 0, 0], a[0]])?;
        if env.vm.string(found[0] as i32).is_empty() {
            return Ok(Some(arg(0.0)));
        }
        let mut i = f32::from_bits(env.call(1, &[found])?[0]);
        for g in 3..11 {
            let item = env.call(2, &[[env.global(2), 0, 0], arg(i)])?;
            let value = if (7..10).contains(&g) { env.call(1, &[item])?[0] } else { item[0] };
            env.set_global(g, value);
            if g < 10 {
                i += 1.0;
            }
        }
        Ok(Some(arg(1.0)))
    }),
};

/// `map_info_get_by_name(file, allow_generate, game_type)`: map `file`'s
/// information read into the `map_info_map_*` globals, from the cache
/// (without `game_type`) or its `maps/FILE.mapinfo`; 1 if read, 2 if
/// the file had to be generated first (with `allow_generate`), 0 if it
/// cannot be read or supports no game type. Its image is the first of
/// `maps/`, `levelshots/`, `gfx/…_mini` that exists, else
/// `gfx/m_nomap`.
///
/// Lines: comments (`#`, `//`, `_`) and empty ones skipped; `title`,
/// `description`, `author`, `has weapons`, `hidden`, `forbidden`,
/// `frustrating`, `type` or `gametype` (with the `g_*_use_*_maps`
/// switches), `size` (checked, told if wrong). Only while the map's
/// settings load (`map_info_load_map_settings_processing`):
/// `settemp_for_type` and `clientsettemp_for_type` for `all` or the
/// types of `game_type`, `require_dlc`, `fog` and `cdtrack`.
///
/// Compatibility: `fog` and `cdtrack` check the safety of their keyword
/// rather than their value, as the QuakeC does, so they always pass.
/// With `game_type` the map must support it, or the program stops
/// (`error`). A generated file picks a random track; a list that
/// excludes every track loops in the QuakeC until its runaway limit,
/// here an error after a million draws.
pub(super) const MAP_INFO_GET_BY_NAME: Rule = Rule {
    function: "map_info_get_by_name",
    cvar: "sv_rust_map_info",
    code: 0xde7e513b6258aceb,
    parms: &[1, 1, 1],
    returns: 1,
    fields: &[],
    globals: &[
        "map_info_map_bspname",
        "map_info_map_image",
        "map_info_map_title",
        "map_info_map_description",
        "map_info_map_author",
        "map_info_map_worldspawn_music",
        "map_info_map_supported_features",
        "map_info_map_flags",
        "map_info_map_supported_game_types",
        "map_info_map_clientstuff",
        "map_info_map_fog",
        "map_info_map_mins",
        "map_info_map_maxs",
        "map_info_load_map_settings_processing",
        "MAP_INFO_FEATURE_WEAPONS",
        "MAP_INFO_FLAG_HIDDEN",
        "MAP_INFO_FLAG_FORBIDDEN",
        "MAP_INFO_FLAG_FRUSTRATING",
        "MAP_INFO_TYPE_DEATHMATCH",
        "MAP_INFO_TYPE_TEAM_DEATHMATCH",
        "MAP_INFO_TYPE_DOMINATION",
        "MAP_INFO_TYPE_CTF",
        "MAP_INFO_TYPE_KEYHUNT",
        "MAP_INFO_TYPE_RACE",
        "MAP_INFO_TYPE_ONSLAUGHT",
        "MAP_INFO_TYPE_NEXBALL",
        "MAP_INFO_TYPE_CTS",
    ],
    calls: &[
        "cvar_string",
        "vm_strstrofs",
        "print",
        "map_info_cache_retrieve",
        "vm_strcat",
        "file_exists",
        "file_exists_image",
        "fopen",
        "map_info_map_reset",
        "map_info_generate",
        "fputs",
        "vm_strlen",
        "vm_substring",
        "fclose",
        "error",
        "fgets",
        "str_car",
        "str_cdr",
        "game_type_from_name",
        "map_info_type_from_game_type",
        "cvar",
        "vm_stof",
        "map_info_parse_set_temp",
        "cvar_value_issafe",
        "cvar_set",
        "vm_ftos",
        "map_info_cache_store",
        "tokenize_console",
        "random",
        "floor",
        "argv",
    ],
    strings: &[
        "g_mapinfo_settemp_acl",
        "",
        "/",
        "Invalid character in map name, ignored\n",
        "maps/",
        ".bsp",
        ".mapinfo",
        "title ",
        "\n",
        "description ",
        "author ",
        ".wav",
        ".ogg",
        "cdtrack ",
        "g_cdtracks_remaplist",
        "g_cdtracks_dontusebydefault",
        " ",
        "has weapons\n",
        "// uncomment this if you added weapon pickups: has weapons\n",
        "frustrating\n",
        "type dm 30 20\n",
        "type tdm 50 20 2\n",
        "type dom 200 20\n",
        "type ctf 300 20 10\n",
        "type kh 1000 20 3\n",
        "type rc 20 5 7 15\n",
        "type ons 20\n",
        "type nexball 5 20\n",
        "type cts 20 -1\n",
        "// optional: fog density red green blue alpha mindist maxdist\n",
        "// optional: settemp_for_type (all|gametypename) cvarname value\n",
        "// optional: clientsettemp_for_type (all|gametypename) cvarname value\n",
        "// optional: size mins_x mins_y mins_z maxs_x maxs_y maxs_z\n",
        "// optional: hidden\n",
        "... but I just wrote it!",
        "#",
        "//",
        "_",
        "title",
        "description",
        "author",
        "has",
        "weapons",
        "hidden",
        "forbidden",
        "frustrating",
        "type",
        "gametype",
        "g_tdm_use_dm_maps",
        "g_cts_use_race_maps",
        "g_tdm_use_ctf_maps",
        "g_dm_use_tdm_maps",
        "g_kh_use_tdm_maps",
        "size",
        "Map ",
        " contains an incorrect size line (not enough params), syntax: size mins_x mins_y mins_z maxs_x maxs_y maxs_z\n",
        " contains an incorrect size line (too many params), syntax: size mins_x mins_y mins_z maxs_x maxs_y maxs_z\n",
        " contains an incorrect size line, mins have to be < maxs\n",
        "settemp_for_type",
        "all",
        "clientsettemp_for_type",
        "cl_cmd settemp \"",
        "\" \"",
        "\"\n",
        " contains a potentially harmful client setting, ignored\n",
        "require_dlc",
        "_map_dlc",
        "fog",
        " contains a potentially harmful fog setting, ignored\n",
        "cdtrack",
        "cd loop \"",
        " contains a potentially harmful cdtrack, ignored\n",
        "map_info_map_supported_game_types = ",
        "pGametypeToSet = ",
        "Can't select the requested game type. Bailing out.",
        "levelshots/",
        "gfx/",
        "_mini",
        "gfx/m_nomap",
    ],
    run: RuleRun::Acts(map_info_get_by_name),
};

fn map_info_get_by_name(env: &mut RuleEnv, a: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    // Globals.
    const BSPNAME: usize = 0;
    const IMAGE: usize = 1;
    const TITLE: usize = 2;
    const DESCRIPTION: usize = 3;
    const AUTHOR: usize = 4;
    const MUSIC: usize = 5;
    const FEATURES: usize = 6;
    const FLAGS: usize = 7;
    const TYPES: usize = 8;
    const CLIENTSTUFF: usize = 9;
    const FOG: usize = 10;
    const MINS: usize = 11;
    const MAXS: usize = 12;
    const PROCESSING: usize = 13;
    const WEAPONS: usize = 14;
    const HIDDEN: usize = 15;
    const FORBIDDEN: usize = 16;
    const FRUSTRATING: usize = 17;
    const DM: usize = 18;
    const TDM: usize = 19;
    const CTF: usize = 21;
    const KH: usize = 22;
    const RACE: usize = 23;
    const CTS: usize = 26;
    // `FILE_READ` and `FILE_WRITE`: unnamed constants in the program.
    const FILE_READ: f32 = 0.0;
    const FILE_WRITE: f32 = 2.0;
    // Calls.
    const CVAR_STRING: usize = 0;
    const STRSTROFS: usize = 1;
    const PRINT: usize = 2;
    const CACHE_RETRIEVE: usize = 3;
    const STRCAT: usize = 4;
    const FILE_EXISTS: usize = 5;
    const IMAGE_EXISTS: usize = 6;
    const FOPEN: usize = 7;
    const MAP_RESET: usize = 8;
    const GENERATE: usize = 9;
    const FPUTS: usize = 10;
    const STRLEN: usize = 11;
    const SUBSTRING: usize = 12;
    const FCLOSE: usize = 13;
    const ERROR: usize = 14;
    const FGETS: usize = 15;
    const CAR: usize = 16;
    const CDR: usize = 17;
    const FROM_NAME: usize = 18;
    const TYPE_FROM: usize = 19;
    const CVAR: usize = 20;
    const STOF: usize = 21;
    const PARSE_SET_TEMP: usize = 22;
    const ISSAFE: usize = 23;
    const CVAR_SET: usize = 24;
    const FTOS: usize = 25;
    const CACHE_STORE: usize = 26;
    const TOKENIZE: usize = 27;
    const RANDOM: usize = 28;
    const FLOOR: usize = 29;
    const ARGV: usize = 30;

    let (file, allow, kind) = (a[0], a[1][0], f32::from_bits(a[2][0]));
    let text = |env: &RuleEnv, v: [u32; 3]| env.vm.string(v[0] as i32).to_vec();
    let is = |env: &RuleEnv, v: [u32; 3], k: usize| env.vm.string(v[0] as i32) == env.vm.string(env.string(k)[0] as i32);
    let float = |v: [u32; 3]| f32::from_bits(v[0]);
    let g = |env: &RuleEnv, k: usize| [env.global(k), 0, 0];
    let name = env.string(0);
    let acl = env.call(CVAR_STRING, &[name])?;
    if text(env, file).is_empty() {
        return Ok(Some(arg(0.0)));
    }
    let slash = env.string(2);
    if float(env.call(STRSTROFS, &[file, slash, arg(0.0)])?) >= 0.0 {
        let message = env.string(3);
        env.call(PRINT, &[message])?;
        return Ok(Some(arg(0.0)));
    }
    if kind == 0.0 && Vm::truth(env.call(CACHE_RETRIEVE, &[file])?[0]) {
        return Ok(Some(arg(1.0)));
    }
    let mut r = 1.0f32;
    env.set_global(BSPNAME, file[0]);
    let (maps, bsp) = (env.string(4), env.string(5));
    let path = env.call(STRCAT, &[maps, file, bsp])?;
    if !Vm::truth(env.call(FILE_EXISTS, &[path])?[0]) {
        return Ok(Some(arg(0.0)));
    }
    // The image: the first that exists.
    let image = env.call(STRCAT, &[maps, g(env, BSPNAME)])?;
    env.set_global(IMAGE, image[0]);
    if !Vm::truth(env.call(IMAGE_EXISTS, &[g(env, IMAGE)])?[0]) {
        let shots = env.string(75);
        let image = env.call(STRCAT, &[shots, g(env, BSPNAME)])?;
        env.set_global(IMAGE, image[0]);
        if !Vm::truth(env.call(IMAGE_EXISTS, &[g(env, IMAGE)])?[0]) {
            let (gfx, mini) = (env.string(76), env.string(77));
            let image = env.call(STRCAT, &[gfx, g(env, BSPNAME), mini])?;
            env.set_global(IMAGE, image[0]);
            if !Vm::truth(env.call(IMAGE_EXISTS, &[g(env, IMAGE)])?[0]) {
                env.set_global(IMAGE, env.string(78)[0]);
            }
        }
    }
    let mapinfo = env.string(6);
    let path = env.call(STRCAT, &[maps, file, mapinfo])?;
    let mut fh = float(env.call(FOPEN, &[path, arg(FILE_READ)])?);
    if fh < 0.0 {
        if !Vm::truth(allow) {
            return Ok(Some(arg(0.0)));
        }
        env.call(MAP_RESET, &[])?;
        r = float(env.call(GENERATE, &[file])?);
        if !Vm::truth(r.to_bits()) {
            return Ok(Some(arg(0.0)));
        }
        fh = float(env.call(FOPEN, &[path, arg(FILE_WRITE)])?);
        let put = |env: &mut RuleEnv, line: [u32; 3]| -> anyhow::Result<()> {
            env.call(FPUTS, &[arg(fh), line])?;
            Ok(())
        };
        let newline = env.string(8);
        for (head, value) in [(7, TITLE), (9, DESCRIPTION), (10, AUTHOR)] {
            let head = env.string(head);
            let line = env.call(STRCAT, &[head, g(env, value), newline])?;
            put(env, line)?;
        }
        let cdtrack = env.string(13);
        if !text(env, g(env, MUSIC)).is_empty() {
            let ext = |env: &mut RuleEnv| -> anyhow::Result<[u32; 3]> {
                let length = float(env.call(STRLEN, &[g(env, MUSIC)])?);
                env.call(SUBSTRING, &[g(env, MUSIC), arg(length - 4.0), arg(4.0)])
            };
            let wav = ext(env)?;
            let known = is(env, wav, 11) || {
                let ogg = ext(env)?;
                is(env, ogg, 12)
            };
            let line = if known {
                let length = float(env.call(STRLEN, &[g(env, MUSIC)])?);
                let stem = env.call(SUBSTRING, &[g(env, MUSIC), arg(0.0), arg(length - 4.0)])?;
                env.call(STRCAT, &[cdtrack, stem, newline])?
            } else {
                env.call(STRCAT, &[cdtrack, g(env, MUSIC), newline])?
            };
            put(env, line)?;
        } else {
            let name = env.string(14);
            let list = env.call(CVAR_STRING, &[name])?;
            let n = float(env.call(TOKENIZE, &[list])?);
            let (name, space) = (env.string(15), env.string(16));
            let unused = env.call(CVAR_STRING, &[name])?;
            let unused = env.call(STRCAT, &[space, unused, space])?;
            let mut draws = 0u32;
            let i = loop {
                draws += 1;
                anyhow::ensure!(draws <= 1_000_000, "map_info_get_by_name: no track left to pick");
                let x = float(env.call(RANDOM, &[])?);
                let i = float(env.call(FLOOR, &[arg(x * n)])?);
                let word = env.call(ARGV, &[arg(i)])?;
                let word = env.call(STRCAT, &[space, word, space])?;
                if float(env.call(STRSTROFS, &[unused, word, arg(0.0)])?) < 0.0 {
                    break i;
                }
            };
            let number = env.call(FTOS, &[arg(i + 1.0)])?;
            let line = env.call(STRCAT, &[cdtrack, number, newline])?;
            put(env, line)?;
        }
        let has = if bitand(env.global_float(FEATURES), env.global_float(WEAPONS) as i32) != 0.0 { 17 } else { 18 };
        let line = env.string(has);
        put(env, line)?;
        if bitand(env.global_float(FLAGS), env.global_float(FRUSTRATING) as i32) != 0.0 {
            let line = env.string(19);
            put(env, line)?;
        }
        for (k, ty) in (20..29).zip(DM..DM + 9) {
            if bitand(env.global_float(TYPES), env.global_float(ty) as i32) != 0.0 {
                let line = env.string(k);
                put(env, line)?;
            }
        }
        for k in 29..34 {
            let line = env.string(k);
            put(env, line)?;
        }
        env.call(FCLOSE, &[arg(fh)])?;
        r = 2.0;
        fh = float(env.call(FOPEN, &[path, arg(FILE_READ)])?);
        if fh < 0.0 {
            let message = env.string(34);
            env.call(ERROR, &[message])?;
        }
    }
    env.call(MAP_RESET, &[])?;
    let bit_or = |env: &mut RuleEnv, target: usize, flag: usize| env.set_global_float(target, bitor(env.global_float(target), env.global_float(flag) as i32));
    let has_bit = |env: &RuleEnv, flag: usize| bitand(env.global_float(TYPES), env.global_float(flag) as i32) != 0.0;
    // A map line told as wrong.
    let tell = |env: &mut RuleEnv, k: usize| -> anyhow::Result<()> {
        let (head, tail) = (env.string(54), env.string(k));
        env.call(PRINT, &[head, file, tail])?;
        Ok(())
    };
    // The next word of `s`: `(word, rest)`.
    let split = |env: &mut RuleEnv, s: [u32; 3]| -> anyhow::Result<([u32; 3], [u32; 3])> {
        let word = env.call(CAR, &[s])?;
        let rest = env.call(CDR, &[s])?;
        Ok((word, rest))
    };
    // `t` names `all` with a game type, or one of `kind`'s.
    let for_type = |env: &mut RuleEnv, t: [u32; 3]| -> anyhow::Result<bool> {
        if is(env, t, 59) && kind != 0.0 {
            return Ok(true);
        }
        let game = env.call(FROM_NAME, &[t])?;
        let types = float(env.call(TYPE_FROM, &[game])?);
        Ok(bitand(types, kind as i32) != 0.0)
    };
    let safe = |env: &mut RuleEnv, v: [u32; 3]| -> anyhow::Result<bool> { Ok(Vm::truth(env.call(ISSAFE, &[v])?[0])) };
    loop {
        let line = env.call(FGETS, &[arg(fh)])?;
        if !Vm::truth(line[0]) {
            break;
        }
        if text(env, line).is_empty() {
            continue;
        }
        let mut skip = false;
        for (length, mark) in [(1.0, 35), (2.0, 36), (1.0, 37)] {
            let head = env.call(SUBSTRING, &[line, arg(0.0), arg(length)])?;
            if is(env, head, mark) {
                skip = true;
                break;
            }
        }
        if skip {
            continue;
        }
        let (t, mut s) = split(env, line)?;
        if is(env, t, 38) {
            env.set_global(TITLE, s[0]);
        } else if is(env, t, 39) {
            env.set_global(DESCRIPTION, s[0]);
        } else if is(env, t, 40) {
            env.set_global(AUTHOR, s[0]);
        } else if is(env, t, 41) {
            let (t, _) = split(env, s)?;
            if is(env, t, 42) {
                bit_or(env, FEATURES, WEAPONS);
            }
        } else if is(env, t, 43) {
            bit_or(env, FLAGS, HIDDEN);
        } else if is(env, t, 44) {
            bit_or(env, FLAGS, FORBIDDEN);
        } else if is(env, t, 45) {
            bit_or(env, FLAGS, FRUSTRATING);
        } else if is(env, t, 46) || is(env, t, 47) {
            let (t, _) = split(env, s)?;
            let game = env.call(FROM_NAME, &[t])?;
            let f = float(env.call(TYPE_FROM, &[game])?);
            env.set_global_float(TYPES, bitor(env.global_float(TYPES), f as i32));
            for (when, switch, add) in [(DM, 48, TDM), (RACE, 49, CTS), (CTF, 50, TDM), (TDM, 51, DM), (TDM, 52, KH)] {
                if has_bit(env, when) {
                    let name = env.string(switch);
                    if Vm::truth(env.call(CVAR, &[name])?[0]) {
                        bit_or(env, TYPES, add);
                    }
                }
            }
        } else if is(env, t, 53) {
            let mut v = [0.0f32; 6];
            for x in v.iter_mut().take(5) {
                let (t, rest) = split(env, s)?;
                s = rest;
                *x = float(env.call(STOF, &[t])?);
            }
            if text(env, s).is_empty() {
                tell(env, 55)?;
            } else {
                let (t, rest) = split(env, s)?;
                s = rest;
                v[5] = float(env.call(STOF, &[t])?);
                if !text(env, s).is_empty() {
                    tell(env, 56)?;
                } else if v[0] >= v[3] || v[1] >= v[4] || v[2] >= v[5] {
                    tell(env, 57)?;
                } else {
                    let (mins, maxs) = (env.global_ofs(MINS), env.global_ofs(MAXS));
                    for k in 0..3 {
                        env.vm.globals[mins + k] = v[k].to_bits();
                        env.vm.globals[maxs + k] = v[k + 3].to_bits();
                    }
                }
            }
        } else if env.global_true(PROCESSING) {
            if is(env, t, 58) {
                let (t, s) = split(env, s)?;
                if for_type(env, t)? {
                    env.call(PARSE_SET_TEMP, &[file, acl, s, arg(1.0)])?;
                }
            } else if is(env, t, 60) {
                let (t, s) = split(env, s)?;
                if for_type(env, t)? {
                    let (t, s) = split(env, s)?;
                    if !safe(env, t)? || !safe(env, s)? {
                        tell(env, 64)?;
                    } else {
                        let (open, middle, close) = (env.string(61), env.string(62), env.string(63));
                        let stuff = env.call(STRCAT, &[g(env, CLIENTSTUFF), open, t, middle, s, close])?;
                        env.set_global(CLIENTSTUFF, stuff[0]);
                    }
                }
            } else if is(env, t, 65) {
                let name = env.string(66);
                env.call(CVAR_SET, &[name, s])?;
            } else if is(env, t, 67) {
                if !safe(env, t)? {
                    tell(env, 68)?;
                } else {
                    env.set_global(FOG, s[0]);
                }
            } else if is(env, t, 69) && Vm::truth(kind.to_bits()) {
                if !safe(env, t)? {
                    tell(env, 71)?;
                } else {
                    let (open, close) = (env.string(70), env.string(63));
                    let stuff = env.call(STRCAT, &[g(env, CLIENTSTUFF), open, s, close])?;
                    env.set_global(CLIENTSTUFF, stuff[0]);
                }
            }
        }
    }
    env.call(FCLOSE, &[arg(fh)])?;
    if Vm::truth(kind.to_bits()) && bitand(env.global_float(TYPES), kind as i32) == 0.0 {
        let newline = env.string(8);
        let types = env.call(FTOS, &[g(env, TYPES)])?;
        let head = env.string(72);
        env.call(PRINT, &[head, types, newline])?;
        let wanted = env.call(FTOS, &[arg(kind)])?;
        let head = env.string(73);
        env.call(PRINT, &[head, wanted, newline])?;
        let message = env.string(74);
        env.call(ERROR, &[message])?;
    }
    env.call(CACHE_STORE, &[])?;
    Ok(Some(arg(if env.global_float(TYPES) != 0.0 { r } else { 0.0 })))
}

/// `map_info_matchacl(acl, name)`: the verdict of the first entry of the
/// space-separated `acl` that matches `name`: 1 (`name` or `+name`), -1
/// (`-name`), 0 when none does.
///
/// Compatibility: an entry ending in `*` compares its prefix with the
/// start of the previous entry's compared text (empty at first), not of
/// `name`, as Rexuiz's QuakeC does: only a bare `*` (or `+*`, `-*`)
/// matches anything, at the first entry.
pub(super) const MAP_INFO_MATCHACL: Rule = Rule {
    function: "map_info_matchacl",
    cvar: "sv_rust_map_info",
    code: 0xe93b6e392e8f1c66,
    parms: &[1, 1],
    returns: 1,
    fields: &[],
    globals: &[],
    calls: &["str_car", "str_cdr", "vm_substring", "vm_strlen"],
    strings: &["", "-", "+", "*"],
    run: RuleRun::Acts(|env, a| {
        const CAR: usize = 0;
        const CDR: usize = 1;
        const SUBSTRING: usize = 2;
        const STRLEN: usize = 3;
        let (mut acl, name) = (a[0], a[1]);
        let mut s = env.string(0);
        let is = |env: &RuleEnv, v: [u32; 3], k: usize| env.vm.string(v[0] as i32) == env.vm.string(env.string(k)[0] as i32);
        let float = |v: [u32; 3]| f32::from_bits(v[0]);
        while !env.vm.string(acl[0] as i32).is_empty() {
            let mut t = env.call(CAR, &[acl])?;
            acl = env.call(CDR, &[acl])?;
            let mut verdict = 1.0;
            // The sign: `-` denies, `+` allows, as no sign does.
            let first = env.call(SUBSTRING, &[t, arg(0.0), arg(1.0)])?;
            let signed = if is(env, first, 1) {
                verdict = -1.0;
                true
            } else {
                let first = env.call(SUBSTRING, &[t, arg(0.0), arg(1.0)])?;
                is(env, first, 2)
            };
            if signed {
                let length = float(env.call(STRLEN, &[t])?);
                t = env.call(SUBSTRING, &[t, arg(1.0), arg(length - 1.0)])?;
            }
            let last = env.call(SUBSTRING, &[t, arg(-1.0), arg(1.0)])?;
            if is(env, last, 3) {
                let length = float(env.call(STRLEN, &[t])?);
                t = env.call(SUBSTRING, &[t, arg(0.0), arg(length - 1.0)])?;
                let length = float(env.call(STRLEN, &[t])?);
                s = env.call(SUBSTRING, &[s, arg(0.0), arg(length)])?;
            } else {
                s = name;
            }
            if env.vm.string(s[0] as i32) == env.vm.string(t[0] as i32) {
                return Ok(Some(arg(verdict)));
            }
        }
        Ok(Some(arg(0.0)))
    }),
};

/// `map_info_unquote(s)`: `s` without the spaces and double quotes at
/// either end; `""` when it holds nothing else.
pub(super) const MAP_INFO_UNQUOTE: Rule = Rule {
    function: "map_info_unquote",
    cvar: "sv_rust_map_info",
    code: 0x1747d547ea66ce69,
    parms: &[1],
    returns: 1,
    fields: &[],
    globals: &[],
    calls: &["vm_strlen", "vm_substring"],
    strings: &[" ", "\"", ""],
    run: RuleRun::Acts(|env, a| {
        const STRLEN: usize = 0;
        const SUBSTRING: usize = 1;
        let s = a[0];
        let float = |v: [u32; 3]| f32::from_bits(v[0]);
        // Neither a space nor a quote: each test as the QuakeC's.
        let kept = |env: &RuleEnv, ch: [u32; 3]| {
            let text = env.vm.string(ch[0] as i32);
            text != env.vm.string(env.string(0)[0] as i32) && text != env.vm.string(env.string(1)[0] as i32)
        };
        let l = float(env.call(STRLEN, &[s])?);
        let mut i = 0.0f32;
        while i < l {
            let ch = env.call(SUBSTRING, &[s, arg(i), arg(1.0)])?;
            if kept(env, ch) {
                let mut j = float(env.call(STRLEN, &[s])?) - i - 1.0;
                while j > 0.0 {
                    let ch = env.call(SUBSTRING, &[s, arg(i + j), arg(1.0)])?;
                    if kept(env, ch) {
                        return Ok(Some(env.call(SUBSTRING, &[s, arg(i), arg(j + 1.0)])?));
                    }
                    j -= 1.0;
                }
                return Ok(Some(env.call(SUBSTRING, &[s, arg(i), arg(1.0)])?));
            }
            i += 1.0;
        }
        Ok(Some(env.string(2)))
    }),
};

/// `map_info_parse_set_temp(map, acl, line, depth)`: a map setting
/// (`name value`) set until the map changes (`cvar_settemp`), or the
/// lines of the file `#include FILE` names, read as settings, while
/// `depth` allows (comments and empty lines skipped). A setting is
/// refused, and told, when its name or value is unsafe, its name starts
/// with `g_mapinfo_`, or `acl` does not allow it
/// ([`MAP_INFO_MATCHACL`]). With `g_mapinfo_settemp_force`, a `g_` name
/// but `g_profile…` sets `force_NAME`.
pub(super) const MAP_INFO_PARSE_SET_TEMP: Rule = Rule {
    function: "map_info_parse_set_temp",
    cvar: "sv_rust_map_info",
    code: 0xc19100a2d78ae3a0,
    parms: &[1, 1, 1, 1],
    returns: 0,
    fields: &[],
    globals: &[],
    calls: &["str_car", "str_cdr", "fopen", "print", "fgets", "vm_substring", "map_info_parse_set_temp", "fclose", "cvar_value_issafe", "map_info_matchacl", "cvar", "vm_strcat", "cvar_settemp"],
    strings: &[
        "#include",
        "Map ",
        " references not existing config file ",
        "\n",
        " uses too many levels of inclusion\n",
        " contains a potentially harmful setting, ignored\n",
        "g_mapinfo_",
        " contains a denied setting, ignored\n",
        "g_mapinfo_settemp_force",
        "g_",
        "g_profile",
        "force_",
        "",
        "#",
        "//",
        "_",
    ],
    run: RuleRun::Acts(|env, a| {
        const CAR: usize = 0;
        const CDR: usize = 1;
        const FOPEN: usize = 2;
        const PRINT: usize = 3;
        const FGETS: usize = 4;
        const SUBSTRING: usize = 5;
        const ITSELF: usize = 6;
        const FCLOSE: usize = 7;
        const ISSAFE: usize = 8;
        const MATCHACL: usize = 9;
        const CVAR: usize = 10;
        const STRCAT: usize = 11;
        const SETTEMP: usize = 12;
        let (file, acl, line, depth) = (a[0], a[1], a[2], f32::from_bits(a[3][0]));
        let is = |env: &RuleEnv, v: [u32; 3], k: usize| env.vm.string(v[0] as i32) == env.vm.string(env.string(k)[0] as i32);
        let float = |v: [u32; 3]| f32::from_bits(v[0]);
        let tell = |env: &mut RuleEnv, k: usize| -> anyhow::Result<()> {
            let (head, tail) = (env.string(1), env.string(k));
            env.call(PRINT, &[head, file, tail])?;
            Ok(())
        };
        let mut t = env.call(CAR, &[line])?;
        let s = env.call(CDR, &[line])?;
        if is(env, t, 0) {
            if depth <= 0.0 {
                tell(env, 4)?;
                return Ok(Some([env.vm.globals[0]; 3]));
            }
            // `FILE_READ`, an unnamed constant in the program.
            let fh = float(env.call(FOPEN, &[s, arg(0.0)])?);
            if fh < 0.0 {
                let (head, middle, newline) = (env.string(1), env.string(2), env.string(3));
                env.call(PRINT, &[head, file, middle, s, newline])?;
                return Ok(Some([env.vm.globals[0]; 3]));
            }
            loop {
                let s = env.call(FGETS, &[arg(fh)])?;
                if !Vm::truth(s[0]) {
                    break;
                }
                if is(env, s, 12) {
                    continue;
                }
                let mut skip = false;
                for (length, mark) in [(1.0, 13), (2.0, 14), (1.0, 15)] {
                    let head = env.call(SUBSTRING, &[s, arg(0.0), arg(length)])?;
                    if is(env, head, mark) {
                        skip = true;
                        break;
                    }
                }
                if !skip {
                    env.call(ITSELF, &[file, acl, s, arg(depth - 1.0)])?;
                }
            }
            env.call(FCLOSE, &[arg(fh)])?;
        } else if !Vm::truth(env.call(ISSAFE, &[t])?[0]) || !Vm::truth(env.call(ISSAFE, &[s])?[0]) {
            tell(env, 5)?;
        } else if {
            let head = env.call(SUBSTRING, &[t, arg(0.0), arg(10.0)])?;
            is(env, head, 6)
        } {
            tell(env, 5)?;
        } else if float(env.call(MATCHACL, &[acl, t])?) <= 0.0 {
            tell(env, 7)?;
        } else {
            let name = env.string(8);
            let mut force = Vm::truth(env.call(CVAR, &[name])?[0]);
            if force {
                let head = env.call(SUBSTRING, &[t, arg(0.0), arg(2.0)])?;
                force = is(env, head, 9);
            }
            if force {
                let head = env.call(SUBSTRING, &[t, arg(0.0), arg(9.0)])?;
                force = !is(env, head, 10);
            }
            if force {
                let prefix = env.string(11);
                t = env.call(STRCAT, &[prefix, t])?;
            }
            env.call(SETTEMP, &[t, s])?;
        }
        Ok(Some([env.vm.globals[0]; 3]))
    }),
};
