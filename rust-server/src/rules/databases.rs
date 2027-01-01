//! The key-value databases (`common/db.qc`, `server/db.qc`,
//! `client-server/db.qc`): string buffers whose entries 1 to 8192 are
//! buckets of `\key\value` info strings (a key's bucket its CRC16 modulo
//! 8192, plus 1, more past 8192 when full), entry 0 `modified` once
//! written; their files (`server.db`, `server-temp.db` with
//! `developer`), and the search of keys and values. Switched by
//! `sv_rust_databases`.
//!
//! Compatibility kept from the QuakeC as compiled:
//! - a file saved with another bucket count is read pair by pair into
//!   the new buckets (slow, like the QuakeC);
//! - an empty line of a file keeps its bucket empty but counts;
//! - the search stops a bucket at its first empty key or value.

use super::arg;
use crate::vm::{Rule, RuleEnv, RuleRun, Vm};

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

/// `DB_BUCKETS`: the buckets of a database.
const DB_BUCKETS: f32 = 8192.0;
/// The longest `key` plus `value` an info string of a bucket holds.
const DB_ENTRY_MAX: f32 = 16380.0;
/// `FILE_READ` and `FILE_WRITE`.
const FILE_READ: f32 = 0.0;
const FILE_WRITE: f32 = 2.0;

/// `void(float db, string pFilename) db_save`: the database written to
/// `pFilename` (the bucket count, then each bucket on its line); an
/// error printed when the file cannot be opened.
pub(super) const DB_SAVE: Rule = Rule {
    function: "db_save",
    cvar: "sv_rust_databases",
    code: 0x716dba16a35b7a90,
    parms: &[1, 1],
    returns: 0,
    fields: &[],
    globals: &[],
    calls: &["vm_buf_getsize", "fopen", "vm_strcat", "print", "vm_ftos", "fputs", "vm_bufstr_get", "fclose"],
    strings: &["^1Can't write DB to ", "\n"],
    run: RuleRun::Acts(|env, a| {
        const C_STRCAT: usize = 2;
        const C_FPUTS: usize = 5;
        let (db, name) = (a[0], a[1]);
        let n = f(env.call(0, &[db])?);
        let fh = env.call(1, &[name, arg(FILE_WRITE)])?;
        if f(fh) < 0.0 {
            let text = env.call(C_STRCAT, &[env.string(0), name])?;
            env.call(3, &[text])?;
            return void(env);
        }
        let count = env.call(4, &[arg(DB_BUCKETS)])?;
        let line = env.call(C_STRCAT, &[count, env.string(1)])?;
        env.call(C_FPUTS, &[fh, line])?;
        let mut i = 1.0f32;
        while i < n {
            let bucket = env.call(6, &[db, arg(i)])?;
            env.call(C_FPUTS, &[fh, bucket])?;
            env.call(C_FPUTS, &[fh, env.string(1)])?;
            i += 1.0;
        }
        env.call(7, &[fh])?;
        void(env)
    }),
};

/// `float(string pFilename) db_load`: a new database (-1 when no buffer
/// is left) filled from `pFilename` when it opens: line by line with the
/// same bucket count, else pair by pair (`\key\value`, unescaped).
pub(super) const DB_LOAD: Rule = Rule {
    function: "db_load",
    cvar: "sv_rust_databases",
    code: 0x8963b684966e222,
    parms: &[1],
    returns: 1,
    fields: &[],
    globals: &[],
    calls: &["vm_buf_create", "fopen", "fgets", "vm_stof", "vm_bufstr_set", "fclose", "tokenizebyseparator", "argv", "uri_unescape", "db_put"],
    strings: &["\\"],
    run: RuleRun::Acts(|env, a| {
        const C_FGETS: usize = 2;
        const C_ARGV: usize = 7;
        let db = env.call(0, &[])?;
        if f(db) < 0.0 {
            return Ok(super::float(-1.0));
        }
        let fh = env.call(1, &[a[0], arg(FILE_READ)])?;
        if f(fh) < 0.0 {
            return Ok(Some(db));
        }
        let head = env.call(C_FGETS, &[fh])?;
        if f(env.call(3, &[head])?) == DB_BUCKETS {
            let mut i = 1.0f32;
            loop {
                let l = env.call(C_FGETS, &[fh])?;
                if !Vm::truth(l[0]) {
                    break;
                }
                if !empty(env, l[0]) {
                    env.call(4, &[db, arg(i), l])?;
                }
                i += 1.0;
            }
        } else {
            loop {
                let l = env.call(C_FGETS, &[fh])?;
                if !Vm::truth(l[0]) {
                    break;
                }
                let n = f(env.call(6, &[l, env.string(0)])?);
                let mut j = 2.0f32;
                while j < n {
                    let key = env.call(C_ARGV, &[arg(j - 1.0)])?;
                    let value = env.call(C_ARGV, &[arg(j)])?;
                    let value = env.call(8, &[value])?;
                    env.call(9, &[db, key, value])?;
                    j += 2.0;
                }
            }
        }
        env.call(5, &[fh])?;
        Ok(Some(db))
    }),
};

/// `void() db_init`: the server's database read from `server.db`, an
/// empty temporary one made.
pub(super) const DB_INIT: Rule = Rule {
    function: "db_init",
    cvar: "sv_rust_databases",
    code: 0x8ca18549cb64815a,
    parms: &[],
    returns: 0,
    fields: &[],
    globals: &["db_server", "db_temp"],
    calls: &["db_load", "db_create"],
    strings: &["server.db"],
    run: RuleRun::Acts(|env, _| {
        let db = env.call(0, &[env.string(0)])?;
        env.set_global(0, db[0]);
        let db = env.call(1, &[])?;
        env.set_global(1, db[0]);
        void(env)
    }),
};

/// `float(float db) db_is_modified`: whether the database was written
/// (its entry 0 `modified`).
pub(super) const DB_IS_MODIFIED: Rule = Rule {
    function: "db_is_modified",
    cvar: "sv_rust_databases",
    code: 0x38ad00681e47ad76,
    parms: &[1],
    returns: 1,
    fields: &[],
    globals: &[],
    calls: &["vm_bufstr_get"],
    strings: &["modified"],
    run: RuleRun::Acts(|env, a| {
        let s = env.call(0, &[a[0], arg(0.0)])?;
        Ok(super::float(if same(env, s[0], env.string(0)[0]) { 1.0 } else { 0.0 }))
    }),
};

/// `void() db_shutdown`: the server's database saved when written, the
/// temporary one with `developer`, both closed.
pub(super) const DB_SHUTDOWN: Rule = Rule {
    function: "db_shutdown",
    cvar: "sv_rust_databases",
    code: 0xe64419f3e3c21e2d,
    parms: &[],
    returns: 0,
    fields: &[],
    globals: &["db_server", "db_temp"],
    calls: &["db_is_modified", "db_save", "cvar", "db_close"],
    strings: &["server.db", "developer", "server-temp.db"],
    run: RuleRun::Acts(|env, _| {
        let server = [env.global(0), 0, 0];
        if Vm::truth(env.call(0, &[server])?[0]) {
            let server = [env.global(0), 0, 0];
            env.call(1, &[server, env.string(0)])?;
        }
        if Vm::truth(env.call(2, &[env.string(1)])?[0]) {
            let temp = [env.global(1), 0, 0];
            env.call(1, &[temp, env.string(2)])?;
        }
        let server = [env.global(0), 0, 0];
        env.call(3, &[server])?;
        let temp = [env.global(1), 0, 0];
        env.call(3, &[temp])?;
        void(env)
    }),
};

/// `string(float db, string pKey) db_get`: `pKey`'s value (unescaped)
/// from its buckets, else a null string.
pub(super) const DB_GET: Rule = Rule {
    function: "db_get",
    cvar: "sv_rust_databases",
    code: 0x15ceb49eac83f5c,
    parms: &[1, 1],
    returns: 1,
    fields: &[],
    globals: &[],
    calls: &["crc16", "math_mod", "vm_buf_getsize", "vm_bufstr_get", "infoget", "uri_unescape"],
    strings: &[""],
    run: RuleRun::Acts(|env, a| {
        let (db, key) = (a[0], a[1]);
        let crc = env.call(0, &[arg(0.0), key])?;
        let mut h = f(env.call(1, &[crc, arg(DB_BUCKETS)])?) + 1.0;
        let n = f(env.call(2, &[db])?);
        while h < n {
            let bucket = env.call(3, &[db, arg(h)])?;
            let s = env.call(4, &[bucket, key])?;
            if !same(env, s[0], env.string(0)[0]) {
                let value = env.call(5, &[s])?;
                return Ok(Some(value));
            }
            h += DB_BUCKETS;
        }
        Ok(Some([0, 0, 0]))
    }),
};

/// `void(float db, string pKey, string pValue) db_put`: `pKey` removed
/// from all its buckets, then, when `pValue` is not empty, set (escaped)
/// in the first of them with room (a new one past the last), the
/// database marked written. Nothing when the key and value are too long
/// for an info string.
pub(super) const DB_PUT: Rule = Rule {
    function: "db_put",
    cvar: "sv_rust_databases",
    code: 0xb0b26384cd413eb5,
    parms: &[1, 1, 1],
    returns: 0,
    fields: &[],
    globals: &[],
    calls: &["uri_escape", "vm_strlen", "crc16", "math_mod", "vm_buf_getsize", "vm_bufstr_get", "infoadd", "vm_bufstr_set"],
    strings: &["", "modified"],
    run: RuleRun::Acts(|env, a| {
        const C_STRLEN: usize = 1;
        const C_SIZE: usize = 4;
        const C_GET: usize = 5;
        const C_INFOADD: usize = 6;
        const C_SET: usize = 7;
        let (db, key) = (a[0], a[1]);
        let value = env.call(0, &[a[2]])?;
        let lk = f(env.call(C_STRLEN, &[key])?);
        let lv = f(env.call(C_STRLEN, &[value])?);
        if lk + lv > DB_ENTRY_MAX {
            return void(env);
        }
        let crc = env.call(2, &[arg(0.0), key])?;
        let mut h = f(env.call(3, &[crc, arg(DB_BUCKETS)])?) + 1.0;
        let mut i = h;
        let n = f(env.call(C_SIZE, &[db])?);
        while i < n {
            let s = env.call(C_GET, &[db, arg(i)])?;
            let cleared = env.call(C_INFOADD, &[s, key, env.string(0)])?;
            env.call(C_SET, &[db, arg(i), cleared])?;
            i += DB_BUCKETS;
        }
        if same(env, value[0], env.string(0)[0]) {
            return void(env);
        }
        let mut s = env.call(C_GET, &[db, arg(h)])?;
        loop {
            let ls = f(env.call(C_STRLEN, &[s])?);
            let lk = f(env.call(C_STRLEN, &[key])?);
            let lv = f(env.call(C_STRLEN, &[value])?);
            if !(ls + lk + lv > DB_ENTRY_MAX) {
                break;
            }
            h += DB_BUCKETS;
            if h >= f(env.call(C_SIZE, &[db])?) {
                s = env.string(0);
                break;
            }
            s = env.call(C_GET, &[db, arg(h)])?;
        }
        let added = env.call(C_INFOADD, &[s, key, value])?;
        env.call(C_SET, &[db, arg(h), added])?;
        env.call(C_SET, &[db, arg(0.0), env.string(1)])?;
        void(env)
    }),
};

/// `float() db_create`: a new empty database (a string buffer).
pub(super) const DB_CREATE: Rule = Rule {
    function: "db_create",
    cvar: "sv_rust_databases",
    code: 0x6c9944fa19544972,
    parms: &[],
    returns: 1,
    fields: &[],
    globals: &[],
    calls: &["vm_buf_create"],
    strings: &[],
    run: RuleRun::Acts(|env, _| Ok(Some(env.call(0, &[])?))),
};

/// `void(float db) db_close`: the database's buffer freed.
pub(super) const DB_CLOSE: Rule = Rule {
    function: "db_close",
    cvar: "sv_rust_databases",
    code: 0x75d17b10c08b844e,
    parms: &[1],
    returns: 0,
    fields: &[],
    globals: &[],
    calls: &["vm_buf_del"],
    strings: &[],
    run: RuleRun::Acts(|env, a| {
        env.call(0, &[a[0]])?;
        void(env)
    }),
};

/// `void(float db, string s_key, string s_value, void(string k, string
/// v) cb) db_for_each_key_like`: `cb(key, value)` (the value unescaped)
/// for each entry whose key holds `s_key` and whose escaped value holds
/// `s_value` (either empty for any), bucket by bucket.
pub(super) const DB_FOR_EACH_KEY_LIKE: Rule = Rule {
    function: "db_for_each_key_like",
    cvar: "sv_rust_databases",
    code: 0x293e3c83f1af5792,
    parms: &[1, 1, 1, 1],
    returns: 0,
    fields: &[],
    globals: &[],
    calls: &["vm_buf_getsize", "uri_escape", "vm_bufstr_get", "vm_strstrofs", "vm_substring", "uri_unescape"],
    strings: &["", "\\"],
    run: RuleRun::Acts(|env, a| {
        const C_STRSTROFS: usize = 3;
        const C_SUBSTRING: usize = 4;
        let (db, key) = (a[0], a[1]);
        let cb = a[3][0] as usize;
        let n = f(env.call(0, &[db])?);
        let value = env.call(1, &[a[2]])?;
        let none = env.string(0)[0];
        let slash = env.string(1);
        // Whether `s` holds `part` from `at` on (any `s` for an empty `part`).
        let holds = |env: &mut RuleEnv, s: [u32; 3], part: [u32; 3], at: f32| -> anyhow::Result<bool> {
            if same(env, part[0], none) {
                return Ok(true);
            }
            Ok(f(env.call(C_STRSTROFS, &[s, part, arg(at)])?) >= 0.0)
        };
        let mut i = 1.0f32;
        while i < n {
            let mut l = env.call(2, &[db, arg(i)])?;
            i += 1.0;
            if !(holds(env, l, key, 1.0)? && holds(env, l, value, 3.0)?) {
                continue;
            }
            while !same(env, l[0], none) {
                let k_e = f(env.call(C_STRSTROFS, &[l, slash, arg(1.0)])?);
                if k_e <= 2.0 {
                    break;
                }
                let v_e = f(env.call(C_STRSTROFS, &[l, slash, arg(k_e + 1.0)])?);
                if v_e == k_e + 1.0 {
                    break;
                }
                let k = env.call(C_SUBSTRING, &[l, arg(1.0), arg(k_e - 1.0)])?;
                let v = if v_e >= 0.0 {
                    env.call(C_SUBSTRING, &[l, arg(k_e + 1.0), arg(v_e - k_e - 1.0)])?
                } else {
                    env.call(C_SUBSTRING, &[l, arg(k_e + 1.0), arg(-1.0)])?
                };
                if same(env, v[0], none) {
                    break;
                }
                if holds(env, k, key, 0.0)? && holds(env, v, value, 0.0)? {
                    let unescaped = env.call(5, &[v])?;
                    env.call_function(cb, &[k, unescaped])?;
                }
                if v_e >= 0.0 {
                    l = env.call(C_SUBSTRING, &[l, arg(v_e), arg(-1.0)])?;
                } else {
                    break;
                }
            }
        }
        void(env)
    }),
};
