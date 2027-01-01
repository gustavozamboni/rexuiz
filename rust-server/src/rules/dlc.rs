//! The DLC packages, `common/dlc.qc`, `server/dlc.qc` and
//! `menu-server/dlc.qc`: their names and files, the ones a map or the
//! server needs (`dlc_require`), their settings files, and what is sent
//! to clients. Behind `sv_rust_dlc`.
//!
//! The rules make their strings with the same builtins (`strcat`,
//! `vm_substring`, `str_car`, ...) in the same order as the QuakeC, so the
//! temporary strings, and the values the globals keep, are the same.
//! QuakeC's `==` on strings compares their text, as [`same`] does.

use super::{arg, ent, float};
use crate::vm::{Rule, RuleEnv, RuleRun, Vm};

/// A void function's result: the return slot left as it is.
fn void(env: &RuleEnv) -> anyhow::Result<Option<[u32; 3]>> {
    Ok(Some([env.vm.globals[0]; 3]))
}

/// A string value as an argument or a result.
fn s(v: u32) -> [u32; 3] {
    [v, 0, 0]
}

/// Whether strings `a` and `b` (values) have the same text.
fn same(env: &RuleEnv, a: u32, b: u32) -> bool {
    env.vm.string(a as i32) == env.vm.string(b as i32)
}

/// Whether string value `a` is empty (QuakeC's `a == ""`).
fn empty(env: &RuleEnv, a: u32) -> bool {
    env.vm.string(a as i32).is_empty()
}

/// A float result of a call.
fn f(v: [u32; 3]) -> f32 {
    f32::from_bits(v[0])
}

/// `string(string s) dlc_trimquotes`: `s` without the double quotes
/// around it, if it starts and ends with one.
pub(super) const DLC_TRIMQUOTES: Rule = Rule {
    function: "dlc_trimquotes",
    cvar: "sv_rust_dlc",
    code: 0x552104ae1d54cf8e,
    parms: &[1],
    returns: 1,
    fields: &[],
    globals: &[],
    calls: &["vm_substring", "vm_strlen"],
    strings: &["\""],
    run: RuleRun::Acts(|env, args| {
        let mut text = args[0];
        let first = env.call(0, &[text, arg(0.0), arg(1.0)])?;
        if same(env, first[0], env.string(0)[0]) {
            let last = f(env.call(1, &[text])?) - 1.0;
            let end = env.call(0, &[text, arg(last), arg(1.0)])?;
            if same(env, end[0], env.string(0)[0]) {
                let length = f(env.call(1, &[text])?) - 2.0;
                text = env.call(0, &[text, arg(1.0), arg(length)])?;
            }
        }
        Ok(Some(s(text[0])))
    }),
};

/// `string(string s) dlc_trimcommentary`: `s` cut at its first `//` or
/// `#` comment (the earlier of the two) not inside the quoted part.
///
/// Compatibility: a comment at the very start (offset 0) is not seen, and
/// "inside the quotes" only means after the first quote with another
/// quote further on, as in QuakeC.
pub(super) const DLC_TRIMCOMMENTARY: Rule = Rule {
    function: "dlc_trimcommentary",
    cvar: "sv_rust_dlc",
    code: 0x41ecc9a968ab120e,
    parms: &[1],
    returns: 1,
    fields: &[],
    globals: &[],
    calls: &["vm_strstrofs", "vm_substring"],
    strings: &["\"", "//", "#"],
    run: RuleRun::Acts(|env, args| {
        let mut text = args[0];
        let quote = f(env.call(0, &[text, env.string(0), arg(0.0)])?);
        // The first `mark` from offset 1 on, outside the quotes, or -1.
        let find = |env: &mut RuleEnv, text: [u32; 3], mark: usize| -> anyhow::Result<f32> {
            let mut n = -1.0f32;
            loop {
                n = f(env.call(0, &[text, env.string(mark), arg(n + 1.0)])?);
                if n <= 0.0 {
                    return Ok(-1.0);
                }
                let outside = quote < 0.0 || f(env.call(0, &[text, env.string(0), arg(n)])?) < 0.0 || quote > n;
                if outside {
                    return Ok(n);
                }
            }
        };
        let doubleslash = find(env, text, 1)?;
        let hash = find(env, text, 2)?;
        if doubleslash > 0.0 {
            text = env.call(1, &[text, arg(0.0), arg(doubleslash)])?;
        }
        if hash > 0.0 && (doubleslash < 0.0 || hash < doubleslash) {
            text = env.call(1, &[text, arg(0.0), arg(hash)])?;
        }
        Ok(Some(s(text[0])))
    }),
};

/// `string(string s) dlc_trimspaces`: `s` without the spaces and tabs at
/// its start and end.
pub(super) const DLC_TRIMSPACES: Rule = Rule {
    function: "dlc_trimspaces",
    cvar: "sv_rust_dlc",
    code: 0x6e7112cccf9ab777,
    parms: &[1],
    returns: 1,
    fields: &[],
    globals: &[],
    calls: &["vm_substring", "vm_strlen"],
    strings: &[" ", "\t"],
    run: RuleRun::Acts(|env, args| {
        let blank = |env: &RuleEnv, c: u32| same(env, c, env.string(0)[0]) || same(env, c, env.string(1)[0]);
        let mut text = args[0];
        loop {
            let c = env.call(0, &[text, arg(0.0), arg(1.0)])?;
            if !blank(env, c[0]) {
                break;
            }
            text = env.call(0, &[text, arg(1.0), arg(-1.0)])?;
        }
        loop {
            let n = f(env.call(1, &[text])?) - 1.0;
            if n < 0.0 {
                break;
            }
            let c = env.call(0, &[text, arg(n), arg(1.0)])?;
            if !blank(env, c[0]) {
                break;
            }
            text = env.call(0, &[text, arg(0.0), arg(n)])?;
        }
        Ok(Some(s(text[0])))
    }),
};

/// `float(string s) dlc_findspace`: the offset of the first space or tab
/// after the start (`min` of both, call key 1), or -1.
pub(super) const DLC_FINDSPACE: Rule = Rule {
    function: "dlc_findspace",
    cvar: "sv_rust_dlc",
    code: 0x9868070106565ab5,
    parms: &[1],
    returns: 1,
    fields: &[],
    globals: &[],
    calls: &["vm_strstrofs", "min"],
    strings: &[" ", "\t"],
    run: RuleRun::Acts(|env, args| {
        let space = f(env.call(0, &[args[0], env.string(0), arg(0.0)])?);
        let tab = f(env.call(0, &[args[0], env.string(1), arg(0.0)])?);
        let separator = if space > 0.0 && tab > 0.0 {
            f(env.call(1, &[arg(space), arg(tab)])?)
        } else if space > 0.0 {
            space
        } else if tab > 0.0 {
            tab
        } else {
            -1.0
        };
        Ok(float(separator))
    }),
};

/// `string(string dlc_name) dlc_pk3_name`: `zzz-rexdlc_<name>.pk3`.
pub(super) const DLC_PK3_NAME: Rule = Rule {
    function: "dlc_pk3_name",
    cvar: "sv_rust_dlc",
    code: 0xfa786e640cbaa846,
    parms: &[1],
    returns: 1,
    fields: &[],
    globals: &[],
    calls: &["vm_strcat"],
    strings: &["zzz-rexdlc_", ".pk3"],
    run: RuleRun::Acts(|env, args| Ok(Some(env.call(0, &[env.string(0), args[0], env.string(1)])?))),
};

/// `string(string dlc_name) dlc_serverpackage_name`:
/// `rexdlc_<name>.serverpackage`, the file a DLC's package holds.
pub(super) const DLC_SERVERPACKAGE_NAME: Rule = Rule {
    function: "dlc_serverpackage_name",
    cvar: "sv_rust_dlc",
    code: 0xc3e0810fed638202,
    parms: &[1],
    returns: 1,
    fields: &[],
    globals: &[],
    calls: &["vm_strcat"],
    strings: &["rexdlc_", ".serverpackage"],
    run: RuleRun::Acts(|env, args| Ok(Some(env.call(0, &[env.string(0), args[0], env.string(1)])?))),
};

/// `string(string dlc_name) dlc_url`: the package's address in the
/// repository found (`dlc_repo`).
pub(super) const DLC_URL: Rule = Rule {
    function: "dlc_url",
    cvar: "sv_rust_dlc",
    code: 0xeec90d31bfe13d44,
    parms: &[1],
    returns: 1,
    fields: &[],
    globals: &["dlc_repo"],
    calls: &["dlc_pk3_name", "vm_strcat"],
    strings: &[],
    run: RuleRun::Acts(|env, args| {
        let pk3 = env.call(0, &[args[0]])?;
        Ok(Some(env.call(1, &[s(env.global(0)), pk3])?))
    }),
};

/// `float(string dlc_name) dlc_ready`: whether its package is loaded (its
/// `.serverpackage` file found).
pub(super) const DLC_READY: Rule = Rule {
    function: "dlc_ready",
    cvar: "sv_rust_dlc",
    code: 0x9cb5ad39c1dd5ad2,
    parms: &[1],
    returns: 1,
    fields: &[],
    globals: &[],
    calls: &["dlc_serverpackage_name", "file_exists"],
    strings: &[],
    run: RuleRun::Acts(|env, args| {
        let name = env.call(0, &[args[0]])?;
        Ok(Some(env.call(1, &[name])?))
    }),
};

/// `float(string s) dlc_requested`: whether `s` (not empty) is in the
/// DLC list (`dlc_list`).
pub(super) const DLC_REQUESTED: Rule = Rule {
    function: "dlc_requested",
    cvar: "sv_rust_dlc",
    code: 0x8d2d834035e4bb28,
    parms: &[1],
    returns: 1,
    fields: &[],
    globals: &["dlc_list"],
    calls: &["vm_strcat", "vm_strstrofs"],
    strings: &[" "],
    run: RuleRun::Acts(|env, args| {
        if empty(env, args[0][0]) {
            return Ok(float(0.0));
        }
        let space = env.string(0);
        let list = env.call(0, &[space, s(env.global(0)), space])?;
        let word = env.call(0, &[space, args[0], space])?;
        let at = f(env.call(1, &[list, word, arg(0.0)])?);
        Ok(float(if at >= 0.0 { 1.0 } else { 0.0 }))
    }),
};

/// `pk3` (from `whichpack`) without its `dlcache/` folder. Call key
/// `substring` is `vm_substring`, string key `dlcache` is `dlcache/`.
fn strip_dlcache(env: &mut RuleEnv, pk3: [u32; 3], substring: usize, dlcache: usize) -> anyhow::Result<[u32; 3]> {
    let folder = env.call(substring, &[pk3, arg(0.0), arg(8.0)])?;
    if same(env, folder[0], env.string(dlcache)[0]) {
        return env.call(substring, &[pk3, arg(8.0), arg(-1.0)]);
    }
    Ok(pk3)
}

/// The DLC pack file `pk3` (without folder) is: `zzz-rexdlc_<name>.pk3`,
/// not a base one, with its `.serverpackage` there; else `None`. Call
/// keys: `vm_substring`, `vm_strlen`, `dlc_serverpackage_name`,
/// `file_exists` from `first`; strings `zzz-rexdlc_`, `zzz-rexdlc_base`
/// from `text`.
fn dlc_name_of(env: &mut RuleEnv, pk3: [u32; 3], first: usize, text: usize) -> anyhow::Result<Option<[u32; 3]>> {
    let (substring, strlen, package, exists) = (first, first + 1, first + 2, first + 3);
    let prefix = env.call(substring, &[pk3, arg(0.0), arg(11.0)])?;
    let is_dlc = same(env, prefix[0], env.string(text)[0]) && {
        let base = env.call(substring, &[pk3, arg(0.0), arg(15.0)])?;
        !same(env, base[0], env.string(text + 1)[0])
    };
    if is_dlc {
        let length = f(env.call(strlen, &[pk3])?) - 15.0;
        let name = env.call(substring, &[pk3, arg(11.0), arg(length)])?;
        if !empty(env, name[0]) {
            let file = env.call(package, &[name])?;
            if Vm::truth(env.call(exists, &[file])?[0]) {
                return Ok(Some(name));
            }
        }
    }
    Ok(None)
}

/// [`strip_dlcache`] then [`dlc_name_of`] (strings `dlcache/`,
/// `zzz-rexdlc_`, `zzz-rexdlc_base` from `text + 1`): the DLC and the
/// pack's name without its folder.
fn dlc_of_pack(env: &mut RuleEnv, pk3: [u32; 3], first: usize, text: usize) -> anyhow::Result<(Option<[u32; 3]>, [u32; 3])> {
    let pk3 = strip_dlcache(env, pk3, first, text + 1)?;
    Ok((dlc_name_of(env, pk3, first, text + 2)?, pk3))
}

/// `string(string file) dlc_by_file`: the DLC whose package holds `file`
/// (see [`dlc_of_pack`]), or `""`.
pub(super) const DLC_BY_FILE: Rule = Rule {
    function: "dlc_by_file",
    cvar: "sv_rust_dlc",
    code: 0x58dfee835e00ff30,
    parms: &[1],
    returns: 1,
    fields: &[],
    globals: &[],
    calls: &["whichpack", "vm_substring", "vm_strlen", "dlc_serverpackage_name", "file_exists"],
    strings: &["", "dlcache/", "zzz-rexdlc_", "zzz-rexdlc_base"],
    run: RuleRun::Acts(|env, args| {
        let pk3 = env.call(0, &[args[0]])?;
        if empty(env, pk3[0]) {
            return Ok(Some(env.string(0)));
        }
        let (name, _) = dlc_of_pack(env, pk3, 1, 0)?;
        Ok(Some(s(name.map_or(env.string(0)[0], |n| n[0]))))
    }),
};

/// `void(string s) dlc_precache_sound`: a sound the clients load from the
/// DLCs (`dlc_sounds`, sent again: `SendFlags` 8), once, then precached.
pub(super) const DLC_PRECACHE_SOUND: Rule = Rule {
    function: "dlc_precache_sound",
    cvar: "sv_rust_dlc",
    code: 0x3ec61f7fb86b37c4,
    parms: &[1],
    returns: 0,
    fields: &["SendFlags"],
    globals: &["dlc_sounds", "dlc"],
    calls: &["str_car", "str_cdr", "vm_strcat", "str_unzone_ifneeded", "str_zone_ifneeded", "precache_sound"],
    strings: &[" "],
    run: RuleRun::Acts(|env, args| {
        let mut l = s(env.global(0));
        while !empty(env, l[0]) {
            let head = env.call(0, &[l])?;
            l = env.call(1, &[l])?;
            if same(env, head[0], args[0][0]) {
                return void(env);
            }
        }
        let sounds = env.call(2, &[s(env.global(0)), env.string(0), args[0]])?;
        env.call(3, &[s(env.global(0))])?;
        let zoned = env.call(4, &[sounds])?;
        env.set_global(0, zoned[0]);
        let dlc = env.global(1);
        let flags = rexuiz_game::quakec::bitor(env.field_float(dlc, 0)?, 8);
        env.set_field_float(env.global(1), 0, flags)?;
        env.call(5, &[args[0]])?;
        void(env)
    }),
};

/// `float(string cmd, float argc) dlc_cmd_game_handle`: the server
/// commands `dlc_require`/`require_dlc` (deprecated: ignored with an
/// argument), `dlc_reload`, `dlc_reset`, `dlc_pause` and `dlc_unpause`
/// (`slowmo_update`); others to the next handler.
pub(super) const DLC_CMD_GAME_HANDLE: Rule = Rule {
    function: "dlc_cmd_game_handle",
    cvar: "sv_rust_dlc",
    code: 0xa995efaacb6c2708,
    parms: &[1, 1],
    returns: 1,
    fields: &[],
    globals: &["dlc_pause"],
    calls: &["argv", "dlc_reload", "dlc_reset_all", "slowmo_update", "dlc_cmd_game_handle_NextLink"],
    strings: &["dlc_require", "require_dlc", "", "dlc_reload", "dlc_reset", "dlc_pause", "dlc_unpause"],
    run: RuleRun::Acts(|env, args| {
        let cmd = args[0][0];
        let is = |env: &RuleEnv, k: usize| same(env, cmd, env.string(k)[0]);
        if is(env, 0) || is(env, 1) {
            let first = env.call(0, &[arg(1.0)])?[0];
            if !empty(env, first) {
                return Ok(float(1.0));
            }
        }
        if is(env, 3) {
            env.call(1, &[])?;
            return Ok(float(1.0));
        }
        if is(env, 4) {
            env.call(2, &[])?;
            return Ok(float(1.0));
        }
        if is(env, 5) {
            env.set_global_float(0, 1.0);
            return Ok(float(1.0));
        }
        if is(env, 6) {
            env.set_global_float(0, 0.0);
            env.call(3, &[])?;
            return Ok(float(1.0));
        }
        Ok(Some(env.call(4, &[args[0], args[1]])?))
    }),
};

/// `void(string repos) dlc_set_repos`: repositories to try
/// (`dlc_repo_check_list`), until one works (`dlc_repo_finded`).
pub(super) const DLC_SET_REPOS: Rule = Rule {
    function: "dlc_set_repos",
    cvar: "sv_rust_dlc",
    code: 0x9d675f96de562df8,
    parms: &[1],
    returns: 0,
    fields: &[],
    globals: &["dlc_repo_finded", "dlc_repo_check_list"],
    calls: &["vm_strcat", "str_unzone_ifneeded", "str_zone_ifneeded"],
    strings: &[" "],
    run: RuleRun::Acts(|env, args| {
        if Vm::truth(env.global(0)) {
            return void(env);
        }
        let list = env.call(0, &[s(env.global(1)), env.string(0), args[0]])?;
        env.call(1, &[s(env.global(1))])?;
        env.set_global(1, list[0]);
        let zoned = env.call(2, &[s(env.global(1))])?;
        env.set_global(1, zoned[0]);
        void(env)
    }),
};

/// `float() dlc_ready_all`: whether every DLC of the list (`dlc_list`) is
/// loaded; if so, the repository checker (`dlc_repo_checker`) is removed.
pub(super) const DLC_READY_ALL: Rule = Rule {
    function: "dlc_ready_all",
    cvar: "sv_rust_dlc",
    code: 0x1940952866bfb25a,
    parms: &[],
    returns: 1,
    fields: &[],
    globals: &["dlc_list", "dlc_repo_checker"],
    calls: &["str_car", "str_cdr", "dlc_ready", "remove"],
    strings: &[],
    run: RuleRun::Acts(|env, _| {
        let mut list = s(env.global(0));
        while !empty(env, list[0]) {
            let name = env.call(0, &[list])?;
            list = env.call(1, &[list])?;
            if !empty(env, name[0]) && !Vm::truth(env.call(2, &[name])?[0]) {
                return Ok(float(0.0));
            }
        }
        if Vm::truth(env.global(1)) {
            env.call(3, &[ent(env.global(1))])?;
            env.set_global(1, 0);
        }
        Ok(float(1.0))
    }),
};

/// `void() dlc_finish`: the settings the DLCs changed put back
/// (`dlc_unload_settemps`).
pub(super) const DLC_FINISH: Rule = Rule {
    function: "dlc_finish",
    cvar: "sv_rust_dlc",
    code: 0x25983ef73c1dd089,
    parms: &[],
    returns: 0,
    fields: &[],
    globals: &[],
    calls: &["dlc_unload_settemps"],
    strings: &[],
    run: RuleRun::Acts(|env, _| {
        env.call(0, &[])?;
        void(env)
    }),
};

/// `float(string dlc_name, float force_local) dlc_load`: the DLC added
/// to the list (`dlc_list`, once) and loaded: TRUE if it already is.
/// Else downloaded (`curl --pak`): from the repository found, or, not
/// found yet (or `force_local`), by its bare name, queued
/// (`dlc_load_queue`) and, unless `force_local`, a repository checker
/// started (`dlc_repo_checker`, in 2 s). FALSE.
pub(super) const DLC_LOAD: Rule = Rule {
    function: "dlc_load",
    cvar: "sv_rust_dlc",
    code: 0x5061acd894f9320d,
    parms: &[1, 1],
    returns: 1,
    fields: &["think", "nextthink"],
    globals: &["dlc_list", "dlc_repo_finded", "dlc_load_queue", "dlc_repo_checker", "time"],
    calls: &["str_car", "str_cdr", "vm_strcat", "str_zone_ifneeded", "str_unzone_ifneeded", "dlc_ready", "dlc_url", "localcmd", "dlc_pk3_name", "spawn", "dlc_find_working_repo"],
    strings: &[" ", "\ncurl --pak ", "\n"],
    run: RuleRun::Acts(|env, args| {
        const G_LIST: usize = 0;
        const G_FINDED: usize = 1;
        const G_QUEUE: usize = 2;
        const G_CHECKER: usize = 3;
        const G_TIME: usize = 4;
        let (name, force_local) = (args[0], Vm::truth(args[1][0]));
        let mut list = s(env.global(G_LIST));
        let mut listed = false;
        while !empty(env, list[0]) {
            let word = env.call(0, &[list])?;
            list = env.call(1, &[list])?;
            if same(env, word[0], name[0]) {
                listed = true;
                break;
            }
        }
        if !listed {
            let added = env.call(2, &[s(env.global(G_LIST)), env.string(0), name])?;
            let zoned = env.call(3, &[added])?;
            env.call(4, &[s(env.global(G_LIST))])?;
            env.set_global(G_LIST, zoned[0]);
        }
        if Vm::truth(env.call(5, &[name])?[0]) {
            return Ok(float(1.0));
        }
        if Vm::truth(env.global(G_FINDED)) && !force_local {
            let url = env.call(6, &[name])?;
            env.call(7, &[env.string(1), url, env.string(2)])?;
            return Ok(float(0.0));
        }
        if !force_local && !Vm::truth(env.global(G_CHECKER)) {
            let checker = env.call(9, &[])?[0];
            env.set_global(G_CHECKER, checker);
            env.set_field(env.global(G_CHECKER), 0, env.function(10))?;
            let at = env.global_float(G_TIME) + 2.0;
            env.set_field_float(env.global(G_CHECKER), 1, at)?;
        }
        let pk3 = env.call(8, &[name])?;
        env.call(7, &[env.string(1), pk3, env.string(2)])?;
        let queue = env.call(2, &[s(env.global(G_QUEUE)), env.string(0), name])?;
        env.call(4, &[s(env.global(G_QUEUE))])?;
        let zoned = env.call(3, &[queue])?;
        env.set_global(G_QUEUE, zoned[0]);
        Ok(float(0.0))
    }),
};

/// `float() dlc_load_queue_submit`: once a repository works, each queued
/// DLC (`dlc_load_queue`) loaded from it; the queue emptied. TRUE.
///
/// Compatibility: QuakeC loops forever on an empty word with nothing
/// after it (stopped by the VM's runaway loop limit, an error): so does
/// the rule, as an error.
pub(super) const DLC_LOAD_QUEUE_SUBMIT: Rule = Rule {
    function: "dlc_load_queue_submit",
    cvar: "sv_rust_dlc",
    code: 0xa51c00c54cd1aed7,
    parms: &[],
    returns: 1,
    fields: &[],
    globals: &["dlc_load_queue"],
    calls: &["str_car", "str_cdr", "dlc_load", "str_unzone_ifneeded"],
    strings: &[""],
    run: RuleRun::Acts(|env, _| {
        let queue = s(env.global(0));
        let mut head = env.call(0, &[queue])?;
        let mut tail = env.call(1, &[s(env.global(0))])?;
        loop {
            if empty(env, head[0]) {
                if empty(env, tail[0]) {
                    anyhow::bail!("dlc_load_queue_submit: runaway loop on an empty DLC queue");
                }
                head = env.call(0, &[tail])?;
                tail = env.call(1, &[tail])?;
                continue;
            }
            env.call(2, &[head, arg(0.0)])?;
            if empty(env, tail[0]) {
                break;
            }
            head = env.call(0, &[tail])?;
            tail = env.call(1, &[tail])?;
        }
        env.call(3, &[s(env.global(0))])?;
        env.set_global(0, env.string(0)[0]);
        Ok(float(1.0))
    }),
};

/// `void(float id, float status, string data)
/// dlc_find_working_repo_callback`: the answer from the repository being
/// checked (`dlc_repo_check`): it works (`status` 0, printed): it is the
/// repository (`dlc_repo`, `dlc_repo_finded`) and the queue loads from
/// it; else (printed) the next one is checked, if any.
pub(super) const DLC_FIND_WORKING_REPO_CALLBACK: Rule = Rule {
    function: "dlc_find_working_repo_callback",
    cvar: "sv_rust_dlc",
    code: 0xec27b4f4a6301e4d,
    parms: &[1, 1, 1],
    returns: 0,
    fields: &[],
    globals: &["dlc_repo_finded", "dlc_repo_check", "dlc_repo_check_list", "dlc_repo"],
    calls: &["vm_ftos", "print", "str_unzone_ifneeded", "dlc_find_working_repo", "dlc_load_queue_submit"],
    strings: &["DLC repository failed: ", " ", "\n", "", "DLC repository succeeded: "],
    run: RuleRun::Acts(|env, args| {
        const G_FINDED: usize = 0;
        const G_CHECK: usize = 1;
        const G_LIST: usize = 2;
        const G_REPO: usize = 3;
        if Vm::truth(env.global(G_FINDED)) {
            return void(env);
        }
        if !Vm::truth(args[1][0]) {
            env.call(2, &[s(env.global(G_REPO))])?;
            env.set_global(G_REPO, env.global(G_CHECK));
            env.set_global(G_CHECK, env.string(3)[0]);
            env.call(1, &[env.string(4), s(env.global(G_REPO)), env.string(2)])?;
            env.set_global_float(G_FINDED, 1.0);
            env.call(4, &[])?;
            return void(env);
        }
        let status = env.call(0, &[args[1]])?;
        env.call(1, &[env.string(0), s(env.global(G_CHECK)), env.string(1), status, env.string(2)])?;
        env.call(2, &[s(env.global(G_CHECK))])?;
        env.set_global(G_CHECK, env.string(3)[0]);
        if !empty(env, env.global(G_LIST)) {
            env.call(3, &[])?;
        }
        void(env)
    }),
};

/// `void() dlc_find_working_repo` (the checker's think): unless all DLCs
/// are loaded or a check runs, the next repository of the list
/// (`dlc_repo_check_list`) checked: its `dlc_list.txt` fetched
/// (`uri_get`, answered by [`DLC_FIND_WORKING_REPO_CALLBACK`], whose
/// handler is registered the first time: `URI_FIND_WORKING_REPO`).
pub(super) const DLC_FIND_WORKING_REPO: Rule = Rule {
    function: "dlc_find_working_repo",
    cvar: "sv_rust_dlc",
    code: 0xb062e60f7340f694,
    parms: &[],
    returns: 0,
    fields: &[],
    globals: &["URI_FIND_WORKING_REPO", "dlc_repo_check", "dlc_repo_check_list"],
    calls: &["uri_register_handler", "dlc_find_working_repo_callback", "dlc_ready_all", "vm_strcat", "str_unzone_ifneeded", "str_car", "str_cdr", "str_zone_ifneeded", "print", "uri_get"],
    strings: &["", "Checking repo ", "\n", "dlc_list.txt"],
    run: RuleRun::Acts(|env, _| {
        const G_URI: usize = 0;
        const G_CHECK: usize = 1;
        const G_LIST: usize = 2;
        if !Vm::truth(env.global(G_URI)) {
            let callback = env.function(1);
            let handler = env.call(0, &[[callback, 0, 0]])?;
            env.set_global(G_URI, handler[0]);
        }
        if Vm::truth(env.call(2, &[])?[0]) {
            return void(env);
        }
        if !empty(env, env.global(G_CHECK)) {
            return void(env);
        }
        let copy = env.call(3, &[s(env.global(G_LIST)), env.string(0)])?;
        env.call(4, &[s(env.global(G_LIST))])?;
        env.set_global(G_LIST, copy[0]);
        loop {
            let check = env.call(5, &[s(env.global(G_LIST))])?;
            env.set_global(G_CHECK, check[0]);
            let rest = env.call(6, &[s(env.global(G_LIST))])?;
            env.set_global(G_LIST, rest[0]);
            if !empty(env, env.global(G_CHECK)) || empty(env, env.global(G_LIST)) {
                break;
            }
        }
        let list = env.call(7, &[s(env.global(G_LIST))])?;
        env.set_global(G_LIST, list[0]);
        let check = env.call(7, &[s(env.global(G_CHECK))])?;
        env.set_global(G_CHECK, check[0]);
        if !empty(env, env.global(G_CHECK)) {
            env.call(8, &[env.string(1), s(env.global(G_CHECK)), env.string(2)])?;
            let url = env.call(3, &[s(env.global(G_CHECK)), env.string(3)])?;
            env.call(9, &[url, [env.global(G_URI), 0, 0]])?;
        }
        void(env)
    }),
};

/// `void(string name, string value) dlc_settemp`: cvar `name` (its real
/// name: `cvar_name`) set to `value` for this map: its old value kept in
/// `_dlc_settemp_name<n>`/`_dlc_settemp_savevalue<n>` (n counted by
/// `_dlc_settemps_count`) to put back. In a campaign, set for good.
pub(super) const DLC_SETTEMP: Rule = Rule {
    function: "dlc_settemp",
    cvar: "sv_rust_dlc",
    code: 0xf84962dd739cbfe9,
    parms: &[1, 1],
    returns: 0,
    fields: &[],
    globals: &["g_campaign"],
    calls: &["cvar_name", "cvar_set", "cvar", "vm_ftos", "vm_strcat", "registercvar", "cvar_string"],
    strings: &["_dlc_settemps_count", "_dlc_settemp_name", "_dlc_settemp_savevalue", ""],
    run: RuleRun::Acts(|env, args| {
        let name = env.call(0, &[args[0]])?;
        let value = args[1];
        if Vm::truth(env.global(0)) {
            env.call(1, &[name, value])?;
            return void(env);
        }
        let n = f(env.call(2, &[env.string(0)])?);
        let number = env.call(3, &[arg(n)])?;
        let s1 = env.call(4, &[env.string(1), number])?;
        let number = env.call(3, &[arg(n)])?;
        let s2 = env.call(4, &[env.string(2), number])?;
        env.call(5, &[s1, env.string(3)])?;
        env.call(5, &[s2, env.string(3)])?;
        env.call(1, &[s1, name])?;
        let old = env.call(6, &[name])?;
        env.call(1, &[s2, old])?;
        env.call(5, &[name, env.string(3)])?;
        env.call(1, &[name, value])?;
        let count = env.call(3, &[arg(n + 1.0)])?;
        env.call(1, &[env.string(0), count])?;
        void(env)
    }),
};

/// `float(string s) dlc_load_settemps_from`: the settings file `s`, line
/// by line (spaces trimmed; `#` and `/` lines skipped; `name value`):
/// `require`, `require_ge`, `require_le` lines (a profile present, a
/// `date_` cvar with its leading 0 ignored, or a cvar equal, at least or
/// at most a value) stop it with FALSE when not met; `player_model_precache`
/// and `model_precache` precache; the forced and allowed player models
/// merged into one allowed list (`dlc_rexext_forcemodel`) unless the
/// server forces none; other cvars set for the map
/// ([`DLC_SETTEMP`]). FALSE if it cannot be opened, else TRUE.
pub(super) const DLC_LOAD_SETTEMPS_FROM: Rule = Rule {
    function: "dlc_load_settemps_from",
    cvar: "sv_rust_dlc",
    code: 0x24681c8154bee62b,
    parms: &[1],
    returns: 1,
    fields: &[],
    globals: &["dlc_load_player_model_not_forced", "dlc_rexext_forcemodel"],
    calls: &[
        "fopen",
        "print",
        "fgets",
        "dlc_trimspaces",
        "vm_substring",
        "dlc_findspace",
        "dlc_trimcommentary",
        "dlc_trimquotes",
        "cvar_profile_presents",
        "fclose",
        "cvar_string",
        "cvar",
        "vm_stof",
        "player_body_precache",
        "precache_model",
        "vm_strcat",
        "vm_strstrofs",
        "dlc_settemp",
        "str_unzone_ifneeded",
        "str_zone_ifneeded",
    ],
    strings: &[
        "Loading settings from ",
        "\n",
        "#",
        "/",
        "require",
        "require_ge",
        "require_le",
        "g_profile",
        "date_",
        "0",
        "player_model_precache",
        "model_precache",
        "g_player_forcemodel",
        "g_player_allowed_models",
        " ",
        "",
    ],
    run: RuleRun::Acts(load_settemps_from),
};

fn load_settemps_from(env: &mut RuleEnv, args: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    const G_NOT_FORCED: usize = 0;
    const G_FORCEMODEL: usize = 1;
    const F_FOPEN: usize = 0;
    const F_PRINT: usize = 1;
    const F_FGETS: usize = 2;
    const F_TRIMSPACES: usize = 3;
    const F_SUBSTRING: usize = 4;
    const F_FINDSPACE: usize = 5;
    const F_TRIMCOMMENTARY: usize = 6;
    const F_TRIMQUOTES: usize = 7;
    const F_PROFILE: usize = 8;
    const F_FCLOSE: usize = 9;
    const F_CVAR_STRING: usize = 10;
    const F_CVAR: usize = 11;
    const F_STOF: usize = 12;
    const F_BODY_PRECACHE: usize = 13;
    const F_PRECACHE_MODEL: usize = 14;
    const F_STRCAT: usize = 15;
    const F_STRSTROFS: usize = 16;
    const F_SETTEMP: usize = 17;
    const F_UNZONE: usize = 18;
    const F_ZONE: usize = 19;
    const S_LOADING: usize = 0;
    const S_NEWLINE: usize = 1;
    const S_HASH: usize = 2;
    const S_SLASH: usize = 3;
    const S_REQUIRE: usize = 4;
    const S_REQUIRE_GE: usize = 5;
    const S_REQUIRE_LE: usize = 6;
    const S_PROFILE: usize = 7;
    const S_DATE: usize = 8;
    const S_ZERO: usize = 9;
    const S_PLAYER_MODEL_PRECACHE: usize = 10;
    const S_MODEL_PRECACHE: usize = 11;
    const S_FORCEMODEL: usize = 12;
    const S_ALLOWED: usize = 13;
    const S_SPACE: usize = 14;
    const S_EMPTY: usize = 15;
    /// `FILE_READ`.
    const FILE_READ: f32 = 0.0;
    let is = |env: &RuleEnv, v: [u32; 3], k: usize| same(env, v[0], env.string(k)[0]);
    let file = f(env.call(F_FOPEN, &[args[0], arg(FILE_READ)])?);
    if file < 0.0 {
        return Ok(float(0.0));
    }
    env.call(F_PRINT, &[env.string(S_LOADING), args[0], env.string(S_NEWLINE)])?;
    let mut r = 1.0f32;
    if !Vm::truth(env.global(G_NOT_FORCED)) {
        let forced = env.call(F_CVAR_STRING, &[env.string(S_FORCEMODEL)])?;
        let none = (is(env, forced, S_EMPTY) || is(env, forced, S_ZERO)) && {
            let allowed = env.call(F_CVAR_STRING, &[env.string(S_ALLOWED)])?;
            is(env, allowed, S_EMPTY)
        };
        env.set_global_float(G_NOT_FORCED, if none { 1.0 } else { -1.0 });
        let allowed = env.call(F_CVAR_STRING, &[env.string(S_ALLOWED)])?;
        let zoned = env.call(F_ZONE, &[allowed])?;
        env.set_global(G_FORCEMODEL, zoned[0]);
    }
    // `value` cleaned: comment cut, spaces trimmed, quotes removed.
    let value_of = |env: &mut RuleEnv, line: [u32; 3], separator: f32| -> anyhow::Result<[u32; 3]> {
        let rest = env.call(F_SUBSTRING, &[line, arg(separator + 1.0), arg(-1.0)])?;
        let v = env.call(F_TRIMCOMMENTARY, &[rest])?;
        let v = env.call(F_TRIMSPACES, &[v])?;
        env.call(F_TRIMQUOTES, &[v])
    };
    // Whether `value` is already one of the allowed models: `" list "`
    // holds `" value "`.
    let listed = |env: &mut RuleEnv, value: [u32; 3]| -> anyhow::Result<bool> {
        let space = env.string(S_SPACE);
        let list = env.call(F_STRCAT, &[space, s(env.global(G_FORCEMODEL)), space])?;
        let word = env.call(F_STRCAT, &[space, value, space])?;
        Ok(f(env.call(F_STRSTROFS, &[list, word, arg(0.0)])?) >= 0.0)
    };
    // The allowed models with `value` too, zoned.
    let merge = |env: &mut RuleEnv, value: [u32; 3]| -> anyhow::Result<[u32; 3]> {
        let merged = env.call(F_STRCAT, &[s(env.global(G_FORCEMODEL)), env.string(S_SPACE), value])?;
        env.call(F_UNZONE, &[s(env.global(G_FORCEMODEL))])?;
        Ok(merged)
    };
    loop {
        let read = env.call(F_FGETS, &[arg(file)])?;
        let mut line = env.call(F_TRIMSPACES, &[read])?;
        if !Vm::truth(line[0]) {
            break;
        }
        let c = env.call(F_SUBSTRING, &[line, arg(0.0), arg(1.0)])?;
        if is(env, c, S_HASH) || is(env, c, S_SLASH) {
            continue;
        }
        let mut separator = f(env.call(F_FINDSPACE, &[line])?);
        if separator < 0.0 {
            continue;
        }
        let mut name = env.call(F_SUBSTRING, &[line, arg(0.0), arg(separator)])?;
        if is(env, name, S_REQUIRE) || is(env, name, S_REQUIRE_GE) || is(env, name, S_REQUIRE_LE) {
            let rest = env.call(F_SUBSTRING, &[line, arg(separator + 1.0), arg(-1.0)])?;
            line = env.call(F_TRIMSPACES, &[rest])?;
            separator = f(env.call(F_FINDSPACE, &[line])?);
            if separator < 0.0 {
                continue;
            }
            let req = name;
            name = env.call(F_SUBSTRING, &[line, arg(0.0), arg(separator)])?;
            let value = value_of(env, line, separator)?;
            let met = if is(env, req, S_REQUIRE) {
                if is(env, name, S_PROFILE) {
                    Vm::truth(env.call(F_PROFILE, &[value])?[0])
                } else {
                    let prefix = env.call(F_SUBSTRING, &[name, arg(0.0), arg(5.0)])?;
                    if is(env, prefix, S_DATE) {
                        // A leading 0 of a date ignored on both sides.
                        let mut s1 = env.call(F_CVAR_STRING, &[name])?;
                        let mut s2 = value;
                        let first = env.call(F_SUBSTRING, &[s1, arg(0.0), arg(1.0)])?;
                        if is(env, first, S_ZERO) {
                            s1 = env.call(F_SUBSTRING, &[s1, arg(1.0), arg(-1.0)])?;
                        }
                        let first = env.call(F_SUBSTRING, &[s2, arg(0.0), arg(1.0)])?;
                        if is(env, first, S_ZERO) {
                            s2 = env.call(F_SUBSTRING, &[s2, arg(1.0), arg(-1.0)])?;
                        }
                        same(env, s1[0], s2[0])
                    } else {
                        let now = env.call(F_CVAR_STRING, &[name])?;
                        same(env, now[0], value[0])
                    }
                }
            } else if is(env, req, S_REQUIRE_GE) {
                let now = f(env.call(F_CVAR, &[name])?);
                !(now < f(env.call(F_STOF, &[value])?))
            } else if is(env, req, S_REQUIRE_LE) {
                let now = f(env.call(F_CVAR, &[name])?);
                !(now > f(env.call(F_STOF, &[value])?))
            } else {
                true
            };
            if !met {
                r = 0.0;
                break;
            }
            continue;
        }
        let mut value = value_of(env, line, separator)?;
        if is(env, name, S_PLAYER_MODEL_PRECACHE) {
            env.call(F_BODY_PRECACHE, &[value])?;
            continue;
        }
        if is(env, name, S_MODEL_PRECACHE) {
            env.call(F_PRECACHE_MODEL, &[value])?;
            continue;
        }
        if is(env, name, S_FORCEMODEL) && !is(env, value, S_ZERO) {
            if env.global_float(G_NOT_FORCED) > 0.0 || listed(env, value)? {
                continue;
            }
            if !empty(env, env.global(G_FORCEMODEL)) {
                name = env.string(S_ALLOWED);
                env.call(F_SETTEMP, &[env.string(S_FORCEMODEL), env.string(S_ZERO)])?;
                value = merge(env, value)?;
            }
            let zoned = env.call(F_ZONE, &[value])?;
            env.set_global(G_FORCEMODEL, zoned[0]);
        } else if is(env, name, S_ALLOWED) {
            if env.global_float(G_NOT_FORCED) > 0.0 || listed(env, value)? {
                continue;
            }
            env.call(F_SETTEMP, &[env.string(S_FORCEMODEL), env.string(S_ZERO)])?;
            value = merge(env, value)?;
            let zoned = env.call(F_ZONE, &[value])?;
            env.set_global(G_FORCEMODEL, zoned[0]);
        }
        env.call(F_SETTEMP, &[name, value])?;
    }
    env.call(F_FCLOSE, &[arg(file)])?;
    Ok(float(r))
}

/// `void(string dlc_name) dlc_exec_cfg`: the DLC's settings
/// (`rexdlc_<name>_settemps.cfg`), then its server config
/// (`rexdlc_<name>_server.cfg`) executed if there.
pub(super) const DLC_EXEC_CFG: Rule = Rule {
    function: "dlc_exec_cfg",
    cvar: "sv_rust_dlc",
    code: 0xa4f3622b8190fc75,
    parms: &[1],
    returns: 0,
    fields: &[],
    globals: &[],
    calls: &["vm_strcat", "dlc_load_settemps_from", "file_exists", "localcmd"],
    strings: &["rexdlc_", "_settemps.cfg", "_server.cfg", "exec rexdlc_", "\n"],
    run: RuleRun::Acts(|env, args| {
        let settemps = env.call(0, &[env.string(0), args[0], env.string(1)])?;
        env.call(1, &[settemps])?;
        let server = env.call(0, &[env.string(0), args[0], env.string(2)])?;
        if Vm::truth(env.call(2, &[server])?[0]) {
            let exec = env.call(0, &[env.string(3), args[0], env.string(2), env.string(4)])?;
            env.call(3, &[exec])?;
        }
        void(env)
    }),
};

/// `void() dlc_unload_settemps`: every cvar a DLC set for the map put
/// back (`_dlc_settemp_name<i>` to `_dlc_settemp_savevalue<i>`), the
/// count reset, the allowed models forgotten. Not in a campaign.
pub(super) const DLC_UNLOAD_SETTEMPS: Rule = Rule {
    function: "dlc_unload_settemps",
    cvar: "sv_rust_dlc",
    code: 0xa23a809204445dd9,
    parms: &[],
    returns: 0,
    fields: &[],
    globals: &["g_campaign", "dlc_rexext_forcemodel", "dlc_load_player_model_not_forced"],
    calls: &["cvar", "vm_ftos", "vm_strcat", "cvar_string", "cvar_set", "str_unzone_ifneeded"],
    strings: &["_dlc_settemps_count", "_dlc_settemp_name", "_dlc_settemp_savevalue", "0", ""],
    run: RuleRun::Acts(|env, _| {
        if Vm::truth(env.global(0)) {
            return void(env);
        }
        let n = f(env.call(0, &[env.string(0)])?);
        let mut i = 0.0f32;
        while i < n {
            let number = env.call(1, &[arg(i)])?;
            let key = env.call(2, &[env.string(1), number])?;
            let name = env.call(3, &[key])?;
            let number = env.call(1, &[arg(i)])?;
            let key = env.call(2, &[env.string(2), number])?;
            let saved = env.call(3, &[key])?;
            env.call(4, &[name, saved])?;
            i += 1.0;
        }
        env.call(4, &[env.string(0), env.string(3)])?;
        env.call(5, &[s(env.global(1))])?;
        env.set_global(1, env.string(4)[0]);
        env.set_global_float(2, 0.0);
        void(env)
    }),
};

/// `void() dlc_load_exts`: the DLC settings put back, then each
/// extension's settings (`rexext_*.cfg`) loaded; those met are added to
/// the packages the clients download (`sv_curl_serverpackages`), once.
pub(super) const DLC_LOAD_EXTS: Rule = Rule {
    function: "dlc_load_exts",
    cvar: "sv_rust_dlc",
    code: 0x8423197b07f6cc2a,
    parms: &[],
    returns: 0,
    fields: &[],
    globals: &[],
    calls: &["dlc_unload_settemps", "search_begin", "search_getsize", "search_getfilename", "dlc_load_settemps_from", "vm_cvar_string", "str_car", "str_cdr", "cvar_string", "vm_strcat", "vm_cvar_set", "search_end"],
    strings: &["rexext_*.cfg", "sv_curl_serverpackages", " "],
    run: RuleRun::Acts(|env, _| {
        env.call(0, &[])?;
        let search = env.call(1, &[env.string(0), arg(1.0), arg(1.0)])?;
        if f(search) < 0.0 {
            return void(env);
        }
        let n = f(env.call(2, &[search])?);
        let mut i = 0.0f32;
        while i < n {
            let file = env.call(3, &[search, arg(i)])?;
            if Vm::truth(env.call(4, &[file])?[0]) {
                let mut add = true;
                let mut tail = env.call(5, &[env.string(1)])?;
                while !empty(env, tail[0]) {
                    let head = env.call(6, &[tail])?;
                    tail = env.call(7, &[tail])?;
                    if same(env, head[0], file[0]) {
                        add = false;
                        break;
                    }
                }
                if add {
                    let packages = env.call(8, &[env.string(1)])?;
                    let packages = env.call(9, &[packages, env.string(2), file])?;
                    env.call(10, &[env.string(1), packages])?;
                }
            }
            i += 1.0;
        }
        env.call(11, &[search])?;
        void(env)
    }),
};

/// `void() dlc_reset_all`: each entity's `dlc_reset` run (as `self`),
/// the weapons registered again, and those placed on the map or given at
/// spawn precached (`WEAPON_REQUEST_PRECACHE`).
pub(super) const DLC_RESET_ALL: Rule = Rule {
    function: "dlc_reset_all",
    cvar: "sv_rust_dlc",
    code: 0x97df806873506b52,
    parms: &[],
    returns: 0,
    fields: &["dlc_reset", "weapon", "weapons", "weapons_extra", "weapon_func", "enemy"],
    globals: &["self", "weapon_info_chain", "weapon_spawned_list", "player_start_weapons", "weapon_spawned_extra_list", "player_start_weapons_extra"],
    calls: &["nextent", "weapon_register_weapons"],
    strings: &[],
    run: RuleRun::Acts(|env, _| {
        use rexuiz_game::quakec::bitand;
        let saved = env.global(0);
        let first = env.call(0, &[ent(0)])?[0];
        env.set_global(0, first);
        while Vm::truth(env.global(0)) {
            let reset = env.field(env.global(0), 0)?;
            if Vm::truth(reset) {
                env.call_function(env.field(env.global(0), 0)? as usize, &[])?;
            }
            let next = env.call(0, &[ent(env.global(0))])?[0];
            env.set_global(0, next);
        }
        env.set_global(0, saved);
        env.call(1, &[])?;
        let mut e = env.global(1);
        while Vm::truth(e) {
            if env.field_true(e, 1)? {
                let (weapons, extra) = (env.field_float(e, 2)? as i32, env.field_float(e, 3)? as i32);
                let wanted = bitand(env.global_float(2), weapons) != 0.0
                    || bitand(env.global_float(3), weapons) != 0.0
                    || bitand(env.global_float(4), extra) != 0.0
                    || bitand(env.global_float(5), extra) != 0.0;
                if wanted {
                    // `WEAPON_REQUEST_PRECACHE`, a constant.
                    let request = 4.0;
                    env.call_function(env.field(e, 4)? as usize, &[arg(request)])?;
                }
            }
            e = env.field(e, 5)?;
        }
        void(env)
    }),
};

/// The DLCs' settings and configs once they are all loaded (`localcmd`
/// flushed, extensions, each DLC's [`DLC_EXEC_CFG`]); keys: calls
/// `localcmd`, `dlc_load_exts`, `str_car`, `str_cdr`, `dlc_exec_cfg` from
/// `first`; global `dlc_list` at `list`; string `"\n"` at `newline`.
fn exec_all(env: &mut RuleEnv, first: usize, list: usize, newline: usize) -> anyhow::Result<()> {
    let mut l = s(env.global(list));
    env.call(first, &[env.string(newline)])?;
    env.call(first + 1, &[])?;
    while !empty(env, l[0]) {
        let name = env.call(first + 2, &[l])?;
        l = env.call(first + 3, &[l])?;
        if !empty(env, name[0]) {
            env.call(first + 4, &[name])?;
        }
    }
    Ok(())
}

/// `void() DLCWait` (`dlc_wait_think`): once every DLC is loaded, their
/// settings and configs ([`exec_all`]); the renderer restarted (game
/// paused meanwhile) if the server is past its start (`_sv_init`); the
/// waiter removed and the DLCs reset (`sv_cmd dlc_reset`). Else printed,
/// again in a second.
pub(super) const DLC_WAIT: Rule = Rule {
    function: "DLCWait",
    cvar: "sv_rust_dlc",
    code: 0x4e6a2ebd0bd50341,
    parms: &[],
    returns: 0,
    fields: &["nextthink"],
    globals: &["dlc_list", "self", "dlc_wait", "time"],
    calls: &["dlc_ready_all", "localcmd", "dlc_load_exts", "str_car", "str_cdr", "dlc_exec_cfg", "cvar", "remove", "print"],
    strings: &["\n", "_sv_init", "sv_cmd dlc_pause; r_restart; cl_cmd r_restart; sv_cmd dlc_unpause\n", "sv_cmd dlc_reset\n", "Some DLC is not ready\n"],
    run: RuleRun::Acts(|env, _| {
        if Vm::truth(env.call(0, &[])?[0]) {
            exec_all(env, 1, 0, 0)?;
            if !Vm::truth(env.call(6, &[env.string(1)])?[0]) {
                env.call(1, &[env.string(2)])?;
            }
            env.call(7, &[ent(env.global(1))])?;
            env.set_global(2, 0);
            env.call(1, &[env.string(3)])?;
            return void(env);
        }
        env.call(8, &[env.string(4)])?;
        let at = env.global_float(3) + 1.0;
        env.set_field_float(env.global(1), 0, at)?;
        void(env)
    }),
};

/// `float(entity to, float sf) dlc_SendEntity` (`dlc_send`): the DLC
/// list to a client (`NET_CSQC_DLC_LIST`): its flags (bits 4, the local
/// client, and 8, sounds, set here), then as flagged the repository (1),
/// the DLCs and extra packs (2) and the sounds (8). TRUE.
pub(super) const DLC_SEND_ENTITY: Rule = Rule {
    function: "dlc_SendEntity",
    cvar: "sv_rust_dlc",
    code: 0x2f623144400e73ad,
    parms: &[1, 1],
    returns: 1,
    fields: &["netaddress"],
    globals: &["MSG_ENTITY", "dlc_sounds", "dlc_list_send", "dlc_extra_pk3_list"],
    calls: &["vm_WriteByte", "cvar_string", "vm_WriteString"],
    strings: &["local", "sv_dlc_repository"],
    run: RuleRun::Acts(|env, args| {
        use rexuiz_game::quakec::{bitand, bitor};
        /// `NET_CSQC_DLC_LIST`, a value of the `NET_CSQC_` enum.
        const NET_CSQC_DLC_LIST: f32 = 27.0;
        let msg = [env.global(0), 0, 0];
        env.call(0, &[msg, arg(NET_CSQC_DLC_LIST)])?;
        let mut sf = bitand(f(args[1]), -13);
        if same(env, env.field(args[0][0], 0)?, env.string(0)[0]) {
            sf = bitor(sf, 4);
        }
        if !empty(env, env.global(1)) {
            sf = bitor(sf, 8);
        }
        env.call(0, &[msg, arg(sf)])?;
        if bitand(sf, 1) != 0.0 {
            let repository = env.call(1, &[env.string(1)])?;
            env.call(2, &[msg, repository])?;
        }
        if bitand(sf, 2) != 0.0 {
            env.call(2, &[msg, s(env.global(2))])?;
            env.call(2, &[msg, s(env.global(3))])?;
        }
        if bitand(sf, 8) != 0.0 {
            env.call(2, &[msg, s(env.global(1))])?;
        }
        Ok(float(1.0))
    }),
};

/// `void(string dlc_name) dlc_require_server_only`: the DLC loaded for
/// the server only: its settings now if it is there, else a waiter
/// (`dlc_wait`, [`DLC_WAIT`] in 0.2 s) unless one runs.
pub(super) const DLC_REQUIRE_SERVER_ONLY: Rule = Rule {
    function: "dlc_require_server_only",
    cvar: "sv_rust_dlc",
    code: 0x6511836038458472,
    parms: &[1],
    returns: 0,
    fields: &["think", "nextthink"],
    globals: &["dlc_wait", "time"],
    calls: &["dlc_load", "dlc_exec_cfg", "spawn", "DLCWait"],
    strings: &[],
    run: RuleRun::Acts(|env, args| {
        if Vm::truth(env.call(0, &[args[0], arg(0.0)])?[0]) {
            env.call(1, &[args[0]])?;
            return void(env);
        }
        if !Vm::truth(env.global(0)) {
            let wait = env.call(2, &[])?[0];
            env.set_global(0, wait);
            env.set_field(env.global(0), 0, env.function(3))?;
            let at = env.global_float(1) + f32::from_bits(0x3e4c_cccd);
            env.set_field_float(env.global(0), 1, at)?;
        }
        void(env)
    }),
};

/// `void(string dlc_name) dlc_require`: a DLC the clients need too: its
/// package added to their downloads (`sv_curl_serverpackages`, once) and,
/// if new, to the list sent (`dlc_list_send`, through the `dlc` entity,
/// made and linked the first time, else sent again: `SendFlags` 2), then
/// loaded ([`DLC_REQUIRE_SERVER_ONLY`]).
pub(super) const DLC_REQUIRE: Rule = Rule {
    function: "dlc_require",
    cvar: "sv_rust_dlc",
    code: 0xf8480f56279c26d8,
    parms: &[1],
    returns: 0,
    fields: &["SendFlags"],
    globals: &["dlc_list_send", "dlc"],
    calls: &["vm_cvar_string", "str_car", "str_cdr", "vm_strcat", "cvar_string", "dlc_serverpackage_name", "vm_cvar_set", "spawn", "net_link_entity", "dlc_SendEntity", "str_zone_ifneeded", "str_unzone_ifneeded", "dlc_require_server_only"],
    strings: &["sv_curl_serverpackages", "rexdlc_", ".serverpackage", " "],
    run: RuleRun::Acts(|env, args| {
        let name = args[0];
        let mut list = env.call(0, &[env.string(0)])?;
        let mut add = true;
        while !empty(env, list[0]) {
            let word = env.call(1, &[list])?;
            list = env.call(2, &[list])?;
            let package = env.call(3, &[env.string(1), name, env.string(2)])?;
            if same(env, word[0], package[0]) {
                add = false;
                break;
            }
        }
        if add {
            let packages = env.call(4, &[env.string(0)])?;
            let package = env.call(5, &[name])?;
            let packages = env.call(3, &[packages, env.string(3), package])?;
            env.call(6, &[env.string(0), packages])?;
        }
        let mut list = s(env.global(0));
        while !empty(env, list[0]) {
            let word = env.call(1, &[list])?;
            list = env.call(2, &[list])?;
            if same(env, word[0], name[0]) {
                return void(env);
            }
        }
        if !Vm::truth(env.global(1)) {
            let dlc = env.call(7, &[])?[0];
            env.set_global(1, dlc);
            let send = env.function(9);
            env.call(8, &[ent(env.global(1)), arg(0.0), arg(0.0), [send, 0, 0]])?;
        } else {
            let flags = rexuiz_game::quakec::bitor(env.field_float(env.global(1), 0)?, 2);
            env.set_field_float(env.global(1), 0, flags)?;
        }
        let added = env.call(3, &[s(env.global(0)), env.string(3), name])?;
        let zoned = env.call(10, &[added])?;
        env.call(11, &[s(env.global(0))])?;
        env.set_global(0, zoned[0]);
        env.call(12, &[name])?;
        void(env)
    }),
};

/// `void(string file) dlc_add_dlc_or_pk3_by_file`: what the clients need
/// for `file`: its DLC required ([`DLC_REQUIRE`]) if it comes from one,
/// else the file added to their downloads (`sv_curl_serverpackages`)
/// unless a listed file already comes from the same pack.
pub(super) const DLC_ADD_DLC_OR_PK3_BY_FILE: Rule = Rule {
    function: "dlc_add_dlc_or_pk3_by_file",
    cvar: "sv_rust_dlc",
    code: 0xfeb9307184ead68c,
    parms: &[1],
    returns: 0,
    fields: &[],
    globals: &[],
    calls: &["vm_substring", "vm_strlen", "dlc_serverpackage_name", "file_exists", "whichpack", "dlc_require", "vm_cvar_string", "str_car", "str_cdr", "vm_strcat", "vm_cvar_set"],
    strings: &["", "dlcache/", "zzz-rexdlc_", "zzz-rexdlc_base", "sv_curl_serverpackages", " "],
    run: RuleRun::Acts(|env, args| {
        let pk3 = env.call(4, &[args[0]])?;
        if empty(env, pk3[0]) {
            return void(env);
        }
        let (dlc, pk3) = dlc_of_pack(env, pk3, 0, 0)?;
        if let Some(dlc) = dlc {
            env.call(5, &[dlc])?;
            return void(env);
        }
        let packages = env.call(6, &[env.string(4)])?;
        let mut tail = packages;
        while !empty(env, tail[0]) {
            let head = env.call(7, &[tail])?;
            tail = env.call(8, &[tail])?;
            if empty(env, head[0]) {
                continue;
            }
            let check = env.call(4, &[head])?;
            let check = strip_dlcache(env, check, 0, 1)?;
            if same(env, pk3[0], check[0]) {
                return void(env);
            }
        }
        let packages = env.call(9, &[packages, env.string(5), args[0]])?;
        env.call(10, &[env.string(4), packages])?;
        void(env)
    }),
};

/// `void() dlc_extra_pk3_list_build`: the packs the clients need besides
/// the DLCs (`dlc_extra_pk3_list`, sent with the DLC list): the map's,
/// then each listed download's that is not a DLC, as `pack:file`. Empty
/// if it holds `;`, `"` or `\` (it goes into a command).
pub(super) const DLC_EXTRA_PK3_LIST_BUILD: Rule = Rule {
    function: "dlc_extra_pk3_list_build",
    cvar: "sv_rust_dlc",
    code: 0xfae7f711f20ff1ad,
    parms: &[],
    returns: 0,
    fields: &[],
    globals: &["mapname", "dlc_extra_pk3_list"],
    calls: &["vm_substring", "vm_strcat", "str_unzone_ifneeded", "whichpack", "cvar_string", "str_car", "str_cdr", "str_zone_ifneeded", "vm_strstrofs"],
    strings: &["maps/", ".bsp", ":", "sv_curl_serverpackages", "", "dlcache/", "zzz-rexdlc_", " ", ";", "\"", "\\"],
    run: RuleRun::Acts(|env, _| {
        const G_MAPNAME: usize = 0;
        const G_LIST: usize = 1;
        let map_file = env.call(1, &[env.string(0), s(env.global(G_MAPNAME)), env.string(1)])?;
        env.call(2, &[s(env.global(G_LIST))])?;
        let bsp = env.call(1, &[env.string(0), s(env.global(G_MAPNAME)), env.string(1)])?;
        let pack = env.call(3, &[bsp])?;
        let list = env.call(1, &[pack, env.string(2), map_file])?;
        env.set_global(G_LIST, list[0]);
        let mut tail = env.call(4, &[env.string(3)])?;
        while !empty(env, tail[0]) {
            let head = env.call(5, &[tail])?;
            tail = env.call(6, &[tail])?;
            if empty(env, head[0]) {
                continue;
            }
            let pk3 = env.call(3, &[head])?;
            let pk3 = strip_dlcache(env, pk3, 0, 5)?;
            if empty(env, pk3[0]) {
                continue;
            }
            let prefix = env.call(0, &[pk3, arg(0.0), arg(11.0)])?;
            if !same(env, prefix[0], env.string(6)[0]) {
                let list = env.call(1, &[s(env.global(G_LIST)), env.string(7), pk3, env.string(2), head])?;
                env.set_global(G_LIST, list[0]);
            }
        }
        let zoned = env.call(7, &[s(env.global(G_LIST))])?;
        env.set_global(G_LIST, zoned[0]);
        let mut dangerous = false;
        for k in [8, 9, 10] {
            if f(env.call(8, &[s(env.global(G_LIST)), env.string(k), arg(0.0)])?) >= 0.0 {
                dangerous = true;
                break;
            }
        }
        if dangerous {
            env.set_global(G_LIST, env.string(4)[0]);
        }
        void(env)
    }),
};

/// `void() dlc_init`: at map start: the settings count registered, the
/// repositories set (`sv_dlc_repository`), the DLC and extension
/// packages dropped from the downloads, then required again: the extra
/// DLCs (`sv_dlc_extra`), the server-only ones (`sv_dlc_server_only` and
/// the base list), the map's (`_map_dlc`, or its pack if a DLC); the
/// extra packs listed; the command and slow motion handlers chained; the
/// `dlc` entity made and linked; the base data DLCs required when their
/// files are missing.
pub(super) const DLC_INIT: Rule = Rule {
    function: "dlc_init",
    cvar: "sv_rust_dlc",
    code: 0x46a1bddfd382d2d0,
    parms: &[],
    returns: 0,
    fields: &[],
    globals: &["mapname", "dlc_cmd_game_handle_NextLink", "plugin_chain_cmd_game_handle", "dlc_slowmo_update_mod_NextLink", "plugin_chain_slowmo_update_mod", "dlc"],
    calls: &[
        "vm_substring",
        "vm_strlen",
        "dlc_serverpackage_name",
        "file_exists",
        "registercvar",
        "cvar_string",
        "dlc_set_repos",
        "vm_cvar_string",
        "str_car",
        "str_cdr",
        "vm_strstrofs",
        "vm_strcat",
        "vm_cvar_set",
        "dlc_require",
        "dlc_require_server_only",
        "whichpack",
        "print",
        "dlc_extra_pk3_list_build",
        "dlc_cmd_game_handle",
        "dlc_slowmo_update_mod",
        "spawn",
        "net_link_entity",
        "dlc_SendEntity",
    ],
    strings: &[
        "",
        "dlcache/",
        "zzz-rexdlc_",
        "zzz-rexdlc_base",
        "_dlc_settemps_count",
        "0",
        "sv_dlc_repository",
        "sv_curl_serverpackages",
        "rexdlc_",
        "rexext_",
        " ",
        "sv_dlc_extra",
        "sv_dlc_server_only",
        " survival_pack survival_pack2 survival_pack3 spdemo_v6 classiccampaign classiccampaign-p1 classiccampaign-p2 classiccampaign-p3 rextutor shootingrange nexball_pack player-rexus players_v3 chess map_pack rexsp_v2",
        "_map_dlc",
        "maps/",
        ".bsp",
        "Map from DLC: ",
        "\n",
        "maps/soylent.bsp",
        "base-maps",
        "rexdlc_base-maps.serverpackage",
        "datapatches",
        "textures/evil_metal/walltek3.jpg",
        "base-textures",
        "models/ebomb.mdl",
        "base-models",
        "effectinfo.txt",
        "base-gfx",
    ],
    run: RuleRun::Acts(dlc_init),
};

fn dlc_init(env: &mut RuleEnv, _: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    const G_MAPNAME: usize = 0;
    const G_CMD_NEXT: usize = 1;
    const G_CMD_CHAIN: usize = 2;
    const G_SLOWMO_NEXT: usize = 3;
    const G_SLOWMO_CHAIN: usize = 4;
    const G_DLC: usize = 5;
    const F_EXISTS: usize = 3;
    const F_REGISTERCVAR: usize = 4;
    const F_CVAR_STRING: usize = 5;
    const F_SET_REPOS: usize = 6;
    const F_VM_CVAR_STRING: usize = 7;
    const F_CAR: usize = 8;
    const F_CDR: usize = 9;
    const F_STRSTROFS: usize = 10;
    const F_STRCAT: usize = 11;
    const F_VM_CVAR_SET: usize = 12;
    const F_REQUIRE: usize = 13;
    const F_SERVER_ONLY: usize = 14;
    const F_WHICHPACK: usize = 15;
    const F_PRINT: usize = 16;
    const F_EXTRA: usize = 17;
    const F_CMD: usize = 18;
    const F_SLOWMO: usize = 19;
    const F_SPAWN: usize = 20;
    const F_LINK: usize = 21;
    const F_SEND: usize = 22;
    env.call(F_REGISTERCVAR, &[env.string(4), env.string(5)])?;
    let repos = env.call(F_CVAR_STRING, &[env.string(6)])?;
    env.call(F_SET_REPOS, &[repos])?;
    let mut packages = env.call(F_VM_CVAR_STRING, &[env.string(7)])?;
    let mut without = env.string(0);
    while !empty(env, packages[0]) {
        let name = env.call(F_CAR, &[packages])?;
        packages = env.call(F_CDR, &[packages])?;
        if empty(env, name[0]) {
            continue;
        }
        let keep = f(env.call(F_STRSTROFS, &[name, env.string(8), arg(0.0)])?) != 0.0
            && f(env.call(F_STRSTROFS, &[name, env.string(9), arg(0.0)])?) != 0.0;
        if keep {
            without = env.call(F_STRCAT, &[without, env.string(10), name])?;
        }
    }
    env.call(F_VM_CVAR_SET, &[env.string(7), without])?;
    // Each word of `list`, if not empty, to `call`.
    let each = |env: &mut RuleEnv, mut list: [u32; 3], call: usize| -> anyhow::Result<()> {
        while !empty(env, list[0]) {
            let name = env.call(F_CAR, &[list])?;
            list = env.call(F_CDR, &[list])?;
            if !empty(env, name[0]) {
                env.call(call, &[name])?;
            }
        }
        Ok(())
    };
    let extra = env.call(F_CVAR_STRING, &[env.string(11)])?;
    each(env, extra, F_REQUIRE)?;
    let server_only = env.call(F_CVAR_STRING, &[env.string(12)])?;
    let server_only = env.call(F_STRCAT, &[server_only, env.string(13)])?;
    each(env, server_only, F_SERVER_ONLY)?;
    let map_dlc = env.call(F_CVAR_STRING, &[env.string(14)])?;
    if !empty(env, map_dlc[0]) {
        env.call(F_REQUIRE, &[map_dlc])?;
    }
    let bsp = env.call(F_STRCAT, &[env.string(15), s(env.global(G_MAPNAME)), env.string(16)])?;
    let map_pk3 = env.call(F_WHICHPACK, &[bsp])?;
    let map_pk3 = strip_dlcache(env, map_pk3, 0, 1)?;
    if !empty(env, map_pk3[0]) {
        if let Some(name) = dlc_name_of(env, map_pk3, 0, 2)? {
            env.call(F_PRINT, &[env.string(17), name, env.string(18)])?;
            env.call(F_REQUIRE, &[name])?;
        }
    }
    env.call(F_EXTRA, &[])?;
    env.set_global(G_CMD_NEXT, env.global(G_CMD_CHAIN));
    let cmd = env.function(F_CMD);
    env.set_global(G_CMD_CHAIN, cmd);
    env.set_global(G_SLOWMO_NEXT, env.global(G_SLOWMO_CHAIN));
    let slowmo = env.function(F_SLOWMO);
    env.set_global(G_SLOWMO_CHAIN, slowmo);
    let dlc = env.call(F_SPAWN, &[])?[0];
    env.set_global(G_DLC, dlc);
    let send = env.function(F_SEND);
    env.call(F_LINK, &[ent(env.global(G_DLC)), arg(0.0), arg(0.0), [send, 0, 0]])?;
    let exists = |env: &mut RuleEnv, k: usize| -> anyhow::Result<bool> { Ok(Vm::truth(env.call(F_EXISTS, &[env.string(k)])?[0])) };
    if !exists(env, 19)? {
        env.call(F_SERVER_ONLY, &[env.string(20)])?;
    } else if !exists(env, 21)? {
        env.call(F_SERVER_ONLY, &[env.string(22)])?;
    }
    for (file, dlc) in [(23, 24), (25, 26), (27, 28)] {
        if !exists(env, file)? {
            env.call(F_SERVER_ONLY, &[env.string(dlc)])?;
        }
    }
    void(env)
}

/// `void() dlc_wait_reload_think`: after a reload, once every DLC is
/// loaded: their settings and configs, the DLCs reset (`sv_cmd
/// dlc_reset`), the renderer restarted if the server is past its start,
/// the waiter removed and the extra packs listed again. Else again in a
/// second.
pub(super) const DLC_WAIT_RELOAD_THINK: Rule = Rule {
    function: "dlc_wait_reload_think",
    cvar: "sv_rust_dlc",
    code: 0xe3053f08d9e5e473,
    parms: &[],
    returns: 0,
    fields: &["nextthink"],
    globals: &["dlc_list", "self", "dlc_wait_reload", "time"],
    calls: &["dlc_ready_all", "localcmd", "dlc_load_exts", "str_car", "str_cdr", "dlc_exec_cfg", "cvar", "remove", "dlc_extra_pk3_list_build"],
    strings: &["\n", "sv_cmd dlc_reset\n", "_sv_init", "sv_cmd dlc_pause; r_restart; cl_cmd r_restart; sv_cmd dlc_unpause\n"],
    run: RuleRun::Acts(|env, _| {
        if Vm::truth(env.call(0, &[])?[0]) {
            env.call(1, &[env.string(0)])?;
            env.call(2, &[])?;
            // The list read after the extensions, as in QuakeC.
            let mut list = s(env.global(0));
            while !empty(env, list[0]) {
                let name = env.call(3, &[list])?;
                list = env.call(4, &[list])?;
                if !empty(env, name[0]) {
                    env.call(5, &[name])?;
                }
            }
            env.call(1, &[env.string(1)])?;
            if !Vm::truth(env.call(6, &[env.string(2)])?[0]) {
                env.call(1, &[env.string(3)])?;
            }
            env.call(7, &[ent(env.global(1))])?;
            env.set_global(2, 0);
            env.call(8, &[])?;
            return void(env);
        }
        let at = env.global_float(3) + 1.0;
        env.set_field_float(env.global(1), 0, at)?;
        void(env)
    }),
};

/// `void() dlc_reload` (`sv_cmd dlc_reload`): each listed DLC loaded
/// again, each sent one required again, and a waiter
/// ([`DLC_WAIT_RELOAD_THINK`] in 0.2 s) unless one runs.
pub(super) const DLC_RELOAD: Rule = Rule {
    function: "dlc_reload",
    cvar: "sv_rust_dlc",
    code: 0xda8d19b4fcbde68f,
    parms: &[],
    returns: 0,
    fields: &["think", "nextthink"],
    globals: &["dlc_list", "dlc_list_send", "dlc_wait_reload", "time"],
    calls: &["str_car", "str_cdr", "dlc_load", "dlc_require", "spawn", "dlc_wait_reload_think"],
    strings: &[],
    run: RuleRun::Acts(|env, _| {
        let mut list = s(env.global(0));
        while !empty(env, list[0]) {
            let name = env.call(0, &[list])?;
            list = env.call(1, &[list])?;
            if !empty(env, name[0]) {
                env.call(2, &[name, arg(0.0)])?;
            }
        }
        let mut list = s(env.global(1));
        while !empty(env, list[0]) {
            let name = env.call(0, &[list])?;
            list = env.call(1, &[list])?;
            if !empty(env, name[0]) {
                env.call(3, &[name])?;
            }
        }
        if !Vm::truth(env.global(2)) {
            let wait = env.call(4, &[])?[0];
            env.set_global(2, wait);
            env.set_field(env.global(2), 0, env.function(5))?;
            let at = env.global_float(3) + f32::from_bits(0x3e4c_cccd);
            env.set_field_float(env.global(2), 1, at)?;
        }
        void(env)
    }),
};
