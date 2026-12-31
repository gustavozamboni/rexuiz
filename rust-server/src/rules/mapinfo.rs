//! The maps' information (`menu-server/map_info.qc`,
//! `server/map_info.qc`): the maps found, filtered and sorted, their
//! flags and recent maps. Switched by `sv_rust_map_info`.

use super::arg;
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
                env.set_global_float(5, i / env.global_float(4));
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
