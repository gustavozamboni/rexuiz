//! The server's cvar setup (`server/cvar.qc`): the profiles and game
//! prefixes whose cvars override the `g_` ones (`cvar_init`, their
//! inheritance through `<name>_inherit`, their DLCs), the override's
//! name (`cvar_name`), the cvar builtins swapped in and out
//! (`cvar_preinit`), the safe values, the temporary cvar changes undone
//! at the next map (`cvar_settemp`, `cvar_settemp_restore`) and the
//! list of changed settings shown to clients (`cvar_changes_init`).
//! Switched by `sv_rust_cvar_setup`; `cvar_ext` and `cvar_string_ext`
//! stay under `sv_rust_common_helpers`.
//!
//! Compatibility kept from the QuakeC as compiled:
//! - the prefix arrays are read and written through their accessors
//!   (`cvar_profile_prefix##GET`, ...);
//! - the `force` override is `force__<name>` (a doubled `_`);
//! - `cvar_settemp` in a campaign sets the cvar first, then records it
//!   like elsewhere;
//! - `cvar_settemp_restore` stops 3 words early (`i < n - 3`), so the
//!   last change recorded (the first made) is not undone.

use super::arg;
use crate::vm::{Rule, RuleEnv, RuleRun};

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

/// Whether string `a` is empty (`== ""`).
fn empty(env: &RuleEnv, a: u32) -> bool {
    env.vm.string(a as i32).is_empty()
}

/// `CVAR_INHERITANCE_DEEP`: the most profiles, and game prefixes, kept.
const INHERITANCE_DEEP: f32 = 8.0;

/// `string(string cvarname) cvar_name`: the name of the cvar that
/// `cvar_ext` reads for `cvarname`: the first set of `force__<name>`,
/// `rm_<profile>_<game>_<name>` (RM only), `<profile>_<game>_<name>`,
/// `rm_<profile>_<name>` (RM), `<profile>_<name>`, `<game>_<name>`, else
/// `cvarname` (always for a name not starting with `g_`).
pub(super) const CVAR_NAME: Rule = Rule {
    function: "cvar_name",
    cvar: "sv_rust_cvar_setup",
    code: 0xc331f25804d272aa,
    parms: &[1],
    returns: 1,
    fields: &[],
    globals: &["cvar_profile_prefix_len", "cvar_game_prefix_len", "rm_active"],
    calls: &["vm_substring", "vm_strcat", "cvar_string_orig", "cvar_profile_prefix##GET", "cvar_game_prefix##GET"],
    strings: &["g_", "force_", "_", "rm_"],
    run: RuleRun::Acts(|env, a| {
        const C_STRCAT: usize = 1;
        let name = a[0];
        let head = env.call(0, &[name, arg(0.0), arg(2.0)])?;
        if !same(env, head[0], env.string(0)[0]) {
            return Ok(Some(name));
        }
        // `s` when the cvar of that name is set.
        let set = |env: &mut RuleEnv, s: [u32; 3]| -> anyhow::Result<Option<[u32; 3]>> {
            let text = env.call(2, &[s])?;
            Ok(if empty(env, text[0]) { None } else { Some(s) })
        };
        let under = env.string(2);
        let s = env.call(C_STRCAT, &[env.string(1), under, name])?;
        if let Some(s) = set(env, s)? {
            return Ok(Some(s));
        }
        let mut i = 0.0f32;
        while i < env.global_float(0) {
            let mut j = 0.0f32;
            while j < env.global_float(1) {
                if env.global_true(2) {
                    let p = env.call(3, &[arg(i)])?;
                    let g = env.call(4, &[arg(j)])?;
                    let s = env.call(C_STRCAT, &[env.string(3), p, under, g, under, name])?;
                    if let Some(s) = set(env, s)? {
                        return Ok(Some(s));
                    }
                }
                let p = env.call(3, &[arg(i)])?;
                let g = env.call(4, &[arg(j)])?;
                let s = env.call(C_STRCAT, &[p, under, g, under, name])?;
                if let Some(s) = set(env, s)? {
                    return Ok(Some(s));
                }
                j += 1.0;
            }
            if env.global_true(2) {
                let p = env.call(3, &[arg(i)])?;
                let s = env.call(C_STRCAT, &[env.string(3), p, under, name])?;
                if let Some(s) = set(env, s)? {
                    return Ok(Some(s));
                }
            }
            let p = env.call(3, &[arg(i)])?;
            let s = env.call(C_STRCAT, &[p, under, name])?;
            if let Some(s) = set(env, s)? {
                return Ok(Some(s));
            }
            i += 1.0;
        }
        let mut j = 0.0f32;
        while j < env.global_float(1) {
            let g = env.call(4, &[arg(j)])?;
            let s = env.call(C_STRCAT, &[g, under, name])?;
            if let Some(s) = set(env, s)? {
                return Ok(Some(s));
            }
            j += 1.0;
        }
        Ok(Some(name))
    }),
};

/// `cvar_profile_add(profile)` or `cvar_game_add(_game)`: `name` kept as
/// the last prefix (not twice, at most [`INHERITANCE_DEEP`]), then the
/// ones it inherits (`<name>_inherit`, a list of words) added through
/// the rule's own function. The rules share their keys: global 0 the
/// count, calls 0 and 1 the array's accessors, call 5 the function.
fn prefix_add(env: &mut RuleEnv, a: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    let name = a[0];
    if env.global_float(0) == INHERITANCE_DEEP {
        return void(env);
    }
    let mut i = 0.0f32;
    while i < env.global_float(0) {
        let s = env.call(0, &[arg(i)])?;
        if same(env, s[0], name[0]) {
            return void(env);
        }
        i += 1.0;
    }
    let zoned = env.call(2, &[name])?;
    let len = env.global_float(0);
    env.call(1, &[arg(len), zoned])?;
    env.set_global_float(0, len + 1.0);
    let key = env.call(3, &[name, env.string(0)])?;
    let mut inherit = env.call(4, &[key])?;
    while !empty(env, inherit[0]) {
        let s = env.call(6, &[inherit])?;
        inherit = env.call(7, &[inherit])?;
        if !empty(env, s[0]) {
            env.call(5, &[s])?;
        }
    }
    void(env)
}

/// `void(string profile) cvar_profile_add`: a profile whose cvars
/// override the `g_` ones, and the ones it inherits (see [`prefix_add`]).
pub(super) const CVAR_PROFILE_ADD: Rule = Rule {
    function: "cvar_profile_add",
    cvar: "sv_rust_cvar_setup",
    code: 0x55a30b31d9666ff0,
    parms: &[1],
    returns: 0,
    fields: &[],
    globals: &["cvar_profile_prefix_len"],
    calls: &[
        "cvar_profile_prefix##GET",
        "cvar_profile_prefix##SET",
        "str_zone_ifneeded",
        "vm_strcat",
        "cvar_string_orig",
        "cvar_profile_add",
        "str_car",
        "str_cdr",
    ],
    strings: &["_inherit"],
    run: RuleRun::Acts(prefix_add),
};

/// `void(string _game) cvar_game_add`: a game type's prefix, and the
/// ones it inherits (see [`prefix_add`]).
pub(super) const CVAR_GAME_ADD: Rule = Rule {
    function: "cvar_game_add",
    cvar: "sv_rust_cvar_setup",
    code: 0x5dde749767730294,
    parms: &[1],
    returns: 0,
    fields: &[],
    globals: &["cvar_game_prefix_len"],
    calls: &[
        "cvar_game_prefix##GET",
        "cvar_game_prefix##SET",
        "str_zone_ifneeded",
        "vm_strcat",
        "cvar_string_orig",
        "cvar_game_add",
        "str_car",
        "str_cdr",
    ],
    strings: &["_inherit"],
    run: RuleRun::Acts(prefix_add),
};

/// `float(string profile) cvar_profile_presents`: whether `profile` is
/// one of the server's profiles.
pub(super) const CVAR_PROFILE_PRESENTS: Rule = Rule {
    function: "cvar_profile_presents",
    cvar: "sv_rust_cvar_setup",
    code: 0x26b85b6157878510,
    parms: &[1],
    returns: 1,
    fields: &[],
    globals: &["cvar_profile_prefix_len"],
    calls: &["cvar_profile_prefix##GET"],
    strings: &[],
    run: RuleRun::Acts(|env, a| {
        let mut i = 0.0f32;
        while i < env.global_float(0) {
            let s = env.call(0, &[arg(i)])?;
            if same(env, s[0], a[0][0]) {
                return Ok(super::float(1.0));
            }
            i += 1.0;
        }
        Ok(super::float(0.0))
    }),
};

/// `void(void) cvar_profile_dlc_load`: each profile's DLCs
/// (`<profile>_dlc`, a list of words) required.
pub(super) const CVAR_PROFILE_DLC_LOAD: Rule = Rule {
    function: "cvar_profile_dlc_load",
    cvar: "sv_rust_cvar_setup",
    code: 0xc9ee463d6ff2488d,
    parms: &[],
    returns: 0,
    fields: &[],
    globals: &["cvar_profile_prefix_len"],
    calls: &["cvar_profile_prefix##GET", "vm_strcat", "cvar_string_orig", "str_car", "str_cdr", "dlc_require"],
    strings: &["_dlc"],
    run: RuleRun::Acts(|env, _| {
        let mut i = 0.0f32;
        while i < env.global_float(0) {
            let p = env.call(0, &[arg(i)])?;
            let key = env.call(1, &[p, env.string(0)])?;
            let mut s = env.call(2, &[key])?;
            while !empty(env, s[0]) {
                let dlc = env.call(3, &[s])?;
                s = env.call(4, &[s])?;
                if !empty(env, dlc[0]) {
                    env.call(5, &[dlc])?;
                }
            }
            i += 1.0;
        }
        void(env)
    }),
};

/// `void(string profile) cvar_init`: the builtins kept (`cvar_orig`,
/// `cvar_string_orig`), the `force` profile, the game type's prefix and
/// the profiles of `profile` (words, `+` between them too) added, the
/// lookups through the overrides swapped in (`cvar = cvar_ext`,
/// `cvar_string = cvar_string_ext`), the profiles' DLCs required.
pub(super) const CVAR_INIT: Rule = Rule {
    function: "cvar_init",
    cvar: "sv_rust_cvar_setup",
    code: 0xf7bd38f9b2677ee1,
    parms: &[1],
    returns: 0,
    fields: &[],
    globals: &["cvar", "cvar_string", "cvar_orig", "cvar_string_orig"],
    calls: &[
        "cvar_profile_add",
        "vm_strreplace",
        "game_type_current",
        "game_type_name",
        "cvar_game_add",
        "str_car",
        "str_cdr",
        "cvar_ext",
        "cvar_string_ext",
        "cvar_profile_dlc_load",
    ],
    strings: &["force", "+", " "],
    run: RuleRun::Acts(|env, a| {
        const C_PROFILE_ADD: usize = 0;
        let cvar = env.global(0);
        env.set_global(2, cvar);
        let cvar_string = env.global(1);
        env.set_global(3, cvar_string);
        env.call(C_PROFILE_ADD, &[env.string(0)])?;
        let mut profile = env.call(1, &[env.string(1), env.string(2), a[0]])?;
        let game = env.call(2, &[])?;
        let game = env.call(3, &[game])?;
        env.call(4, &[game])?;
        while !empty(env, profile[0]) {
            let s = env.call(5, &[profile])?;
            profile = env.call(6, &[profile])?;
            if !empty(env, s[0]) {
                env.call(C_PROFILE_ADD, &[s])?;
            }
        }
        let ext = env.function(7);
        env.set_global(0, ext);
        let ext = env.function(8);
        env.set_global(1, ext);
        env.call(9, &[])?;
        void(env)
    }),
};

/// `void(void) cvar_preinit`: the plain cvar builtins in `cvar`,
/// `cvar_string` and `cvar_set`.
pub(super) const CVAR_PREINIT: Rule = Rule {
    function: "cvar_preinit",
    cvar: "sv_rust_cvar_setup",
    code: 0xb946a7009095e0f1,
    parms: &[],
    returns: 0,
    fields: &[],
    globals: &["cvar", "cvar_string", "cvar_set"],
    calls: &["vm_cvar", "vm_cvar_string", "vm_cvar_set"],
    strings: &[],
    run: RuleRun::Acts(|env, _| {
        for k in 0..3 {
            let builtin = env.function(k);
            env.set_global(k, builtin);
        }
        void(env)
    }),
};

/// `float(string s) cvar_value_issafe`: 1 when `s` holds none of
/// `"`, `\`, `;`, `$`, a carriage return or a newline (each searched in
/// that order), else 0.
pub(super) const CVAR_VALUE_ISSAFE: Rule = Rule {
    function: "cvar_value_issafe",
    cvar: "sv_rust_cvar_setup",
    code: 0xe7dcd5488ee8cff5,
    parms: &[1],
    returns: 1,
    fields: &[],
    globals: &[],
    calls: &["vm_strstrofs"],
    strings: &["\"", "\\", ";", "$", "\r", "\n"],
    run: RuleRun::Acts(|env, a| {
        for k in 0..6 {
            if f(env.call(0, &[a[0], env.string(k), arg(0.0)])?) >= 0.0 {
                return Ok(super::float(0.0));
            }
        }
        Ok(super::float(1.0))
    }),
};

/// `void(string pKey, string pValue) cvar_settemp`: cvar `pKey` set to
/// `pValue` until the next map: its old value kept in a new cvar named
/// by `settemp_var` (which then gets an `x` more), both recorded at the
/// head of `settemp_list` (`1 key saved ...`). In a campaign the value
/// is also set through `cvar_set` first; nothing is recorded when the
/// value is already that.
pub(super) const CVAR_SETTEMP: Rule = Rule {
    function: "cvar_settemp",
    cvar: "sv_rust_cvar_setup",
    code: 0x2954f4f0e4c86bd2,
    parms: &[1, 1],
    returns: 0,
    fields: &[],
    globals: &["g_campaign"],
    calls: &["cvar_set", "vm_cvar_string", "vm_strcat", "vm_cvar_set", "registercvar"],
    strings: &["settemp_var", "settemp_list", "1 ", " ", "", "x"],
    run: RuleRun::Acts(|env, a| {
        const C_STRING: usize = 1;
        const C_SET: usize = 3;
        let (key, value) = (a[0], a[1]);
        if env.global_true(0) {
            env.call(0, &[key, value])?;
        }
        let now = env.call(C_STRING, &[key])?;
        if same(env, now[0], value[0]) {
            return void(env);
        }
        let var = env.call(C_STRING, &[env.string(0)])?;
        let list = env.call(C_STRING, &[env.string(1)])?;
        let sp = env.string(3);
        let list = env.call(2, &[env.string(2), key, sp, var, sp, list])?;
        env.call(C_SET, &[env.string(1), list])?;
        let var = env.call(C_STRING, &[env.string(0)])?;
        env.call(4, &[var, env.string(4)])?;
        env.call(4, &[key, env.string(4)])?;
        let var = env.call(C_STRING, &[env.string(0)])?;
        let old = env.call(C_STRING, &[key])?;
        env.call(C_SET, &[var, old])?;
        let var = env.call(C_STRING, &[env.string(0)])?;
        let var = env.call(2, &[var, env.string(5)])?;
        env.call(C_SET, &[env.string(0), var])?;
        env.call(C_SET, &[key, value])?;
        void(env)
    }),
};

/// `void(void) cvar_settemp_restore`: the cvars `cvar_settemp` changed
/// put back from `settemp_list` (but the last entry, see the module),
/// the list emptied (`0`).
pub(super) const CVAR_SETTEMP_RESTORE: Rule = Rule {
    function: "cvar_settemp_restore",
    cvar: "sv_rust_cvar_setup",
    code: 0x9e7251dc5c48a380,
    parms: &[],
    returns: 0,
    fields: &[],
    globals: &[],
    calls: &["vm_cvar_string", "tokenize_console", "argv", "vm_cvar_set"],
    strings: &["settemp_list", "0"],
    run: RuleRun::Acts(|env, _| {
        let list = env.call(0, &[env.string(0)])?;
        let n = f(env.call(1, &[list])?);
        let mut i = 0.0f32;
        while i < n - 3.0 {
            let key = env.call(2, &[arg(i + 1.0)])?;
            let saved = env.call(2, &[arg(i + 2.0)])?;
            let old = env.call(0, &[saved])?;
            env.call(3, &[key, old])?;
            i += 3.0;
        }
        env.call(3, &[env.string(0), env.string(1)])?;
        void(env)
    }),
};

/// The cvars `cvar_changes_init` leaves out, in the QuakeC's order:
/// (whether a prefix, its string's key after [`CHANGES_FIRST`]).
const CHANGES_SKIPPED: [(bool, usize); 82] = [
    (false, 0),
    (false, 1),
    (false, 2),
    (false, 3),
    (true, 4),
    (false, 5),
    (true, 6),
    (true, 7),
    (true, 8),
    (true, 9),
    (true, 10),
    (true, 11),
    (true, 12),
    (true, 13),
    (true, 14),
    (true, 15),
    (true, 16),
    (true, 17),
    (true, 18),
    (true, 19),
    (true, 20),
    (true, 21),
    (true, 22),
    (true, 23),
    (true, 24),
    (true, 25),
    (true, 26),
    (true, 27),
    (true, 28),
    (true, 29),
    (true, 30),
    (true, 31),
    (true, 32),
    (true, 33),
    (true, 34),
    (true, 35),
    (true, 36),
    (true, 37),
    (true, 38),
    (true, 39),
    (true, 40),
    (true, 41),
    (true, 42),
    (true, 43),
    (true, 44),
    (true, 45),
    (true, 46),
    (true, 47),
    (true, 48),
    (false, 49),
    (false, 50),
    (false, 51),
    (false, 52),
    (false, 53),
    (false, 54),
    (false, 55),
    (false, 56),
    (false, 57),
    (false, 58),
    (false, 59),
    (false, 60),
    (false, 61),
    (false, 62),
    (false, 63),
    (false, 64),
    (false, 65),
    (false, 66),
    (true, 67),
    (false, 68),
    (false, 69),
    (false, 70),
    (false, 71),
    (false, 72),
    (true, 73),
    (false, 74),
    (false, 75),
    (true, 76),
    (false, 77),
    (false, 78),
    (false, 79),
    (false, 80),
    (false, 81),
];

/// The key of the first skipped cvar's string in `CVAR_CHANGES_INIT`.
const CHANGES_FIRST: usize = 8;

/// `void(void) cvar_changes_init`: `cvar_changes`, the settings that
/// differ from their defaults shown to clients (`name "value" //
/// "default"` lines, the temporary `_` cvars and the
/// [`CHANGES_SKIPPED`] ones left out, cut to one line past 16384
/// characters), headed by whether the server runs at default settings.
pub(super) const CVAR_CHANGES_INIT: Rule = Rule {
    function: "cvar_changes_init",
    cvar: "sv_rust_cvar_setup",
    code: 0xc61aa9a4c559502d,
    parms: &[],
    returns: 0,
    fields: &[],
    globals: &["cvar_changes"],
    calls: &[
        "str_unzone_ifneeded",
        "vm_buf_create",
        "buf_cvarlist",
        "vm_buf_getsize",
        "vm_bufstr_get",
        "vm_cvar_string",
        "cvar_defstring",
        "vm_strlen",
        "vm_substring",
        "vm_strcat",
        "vm_buf_del",
        "str_zone_ifneeded",
    ],
    strings: &[
        "",
        "_",
        " \"",
        "\" // \"",
        "\"\n",
        "// too many settings have been changed to show them here\n",
        "// this server runs at default settings\n",
        "// this server runs at modified settings:\n",
        "gamecfg",
        "g_configversion",
        "halflifebsp",
        "slowmo",
        "sv_mapformat",
        "fov",
        "bgm",
        "date_",
        "amb",
        "snd",
        "show",
        "scr",
        "sens",
        "cl_",
        "conn",
        "cros",
        "cs",
        "cu",
        "cvar",
        "con",
        "ch",
        "g_campaign",
        "gl_",
        "joy",
        "m",
        "net_slist_",
        "r_",
        "sbar_",
        "hud_",
        "userbind",
        "v",
        "mod",
        "g_ban_",
        "g_chat_flood_",
        "g_chat_forbidden_",
        "g_voice_flood_",
        "rcon_",
        "settemp_",
        "sv_allowdownloads_",
        "sv_autodemo",
        "sv_curl_",
        "sv_logscore_",
        "sv_master",
        "sv_world",
        "sv_infomessage",
        "sv_abuser_",
        "sv_player_mute_namepattern",
        "sv_ircbot",
        "sv_udpchat",
        "g_banned_list",
        "log_dest_udp",
        "log_file",
        "savedgamecfg",
        "sv_heartbeatperiod",
        "sv_vote_master_password",
        "sys_colortranslation",
        "sys_first_run",
        "sys_specialcharactertranslation",
        "timestamps",
        "sv_progs",
        "sv_sysinfo_checker",
        "sv_stepheight",
        "sv_gravity",
        "sv_maxairspeed",
        "sv_maxspeed",
        "sv_friction",
        "sv_accelerate",
        "sv_airaccel",
        "sv_stopspeed",
        "sv_airstopaccelerate",
        "sv_airstrafeaccelerate",
        "sv_maxairstrafespeed",
        "sv_aircontrol",
        "sv_warsowbunny",
        "sv_jumpvelocity",
        "sv_gameplayfix_q2airaccelerate",
        "sv_water",
        "timelimit",
        "fraglimit",
        "hostname",
        "g_maplist",
        "sv_motd",
    ],
    run: RuleRun::Acts(|env, _| {
        const G_CHANGES: usize = 0;
        const C_STRLEN: usize = 7;
        const C_STRCAT: usize = 9;
        let changes = env.global(G_CHANGES);
        env.call(0, &[[changes, 0, 0]])?;
        env.set_global(G_CHANGES, 0);
        let h = env.call(1, &[])?;
        env.call(2, &[h, env.string(0), env.string(1)])?;
        let n = f(env.call(3, &[h])?);
        let mut i = 0.0f32;
        'cvars: while i < n {
            let k = env.call(4, &[h, arg(i)])?;
            let v = env.call(5, &[k])?;
            let d = env.call(6, &[k])?;
            i += 1.0;
            if same(env, v[0], d[0]) {
                continue;
            }
            for &(prefix, key) in CHANGES_SKIPPED.iter() {
                let p = env.string(CHANGES_FIRST + key);
                let hit = if prefix {
                    let len = env.call(C_STRLEN, &[p])?;
                    let head = env.call(8, &[k, arg(0.0), len])?;
                    same(env, head[0], p[0])
                } else {
                    same(env, k[0], p[0])
                };
                if hit {
                    continue 'cvars;
                }
            }
            let changes = [env.global(G_CHANGES), 0, 0];
            let changes = env.call(C_STRCAT, &[changes, k, env.string(2), v, env.string(3), d, env.string(4)])?;
            env.set_global(G_CHANGES, changes[0]);
            if f(env.call(C_STRLEN, &[changes])?) > 16384.0 {
                env.set_global(G_CHANGES, env.string(5)[0]);
                break;
            }
        }
        env.call(10, &[h])?;
        let changes = env.global(G_CHANGES);
        if empty(env, changes) {
            env.set_global(G_CHANGES, env.string(6)[0]);
        } else {
            let changes = env.call(C_STRCAT, &[env.string(7), [changes, 0, 0]])?;
            env.set_global(G_CHANGES, changes[0]);
        }
        let changes = [env.global(G_CHANGES), 0, 0];
        let zoned = env.call(11, &[changes])?;
        env.set_global(G_CHANGES, zoned[0]);
        void(env)
    }),
};
