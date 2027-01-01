//! RocketMinsta's buffs' names, colours and lists
//! (`client-server/rm/buffs.qc`), from the table in
//! [`rexuiz_game::buffs`]. Switched by `sv_rust_buffs_names`.
//!
//! The names returned are the program's string constants, as the
//! QuakeC's; the texts it builds (`strcat`, `rgb_to_hexcolor`) are built
//! by the same calls, so its temporary strings are the same.

use super::{arg, float, vec3};
use crate::vm::{Rule, RuleEnv, RuleRun};
use rexuiz_game::buffs::{DEFS, FIRST, LAST, color, def, name_to_type};
use rexuiz_game::quakec::{bitand, bitor};

/// The strings every rule here lists: the short names, then the full
/// names, in the buffs' order, then the others below.
const STRINGS: &[&str] = &[
    "arc", "supply", "guard", "haste", "medic", "ignite", "vampire", "tenacity", "wrath", "adept", "meodp", "conduit", "reaper", "endurance", "stealth", "Arc", "Supply", "Guard", "Haste", "Medic", "Ignite", "Vampire", "Tenacity", "Wrath", "Adept", "Shiki", "Conduit", "Reaper", "Endurance", "Stealth", "unknown", "Unknown Buff", "Unknown", "", "all", " ",
];
const S_FULL: usize = 15;
const S_UNKNOWN_NAME: usize = 30;
const S_UNKNOWN_BUFF: usize = 31;
const S_UNKNOWN: usize = 32;
const S_EMPTY: usize = 33;
const S_ALL: usize = 34;
const S_SPACE: usize = 35;
/// `RM_BUFFS_LAST * 2 - 1`: every buff, `all` in a list.
const ALL_BUFFS: f32 = (LAST * 2 - 1) as f32;

const fn names_rule(function: &'static str, code: u64, parms: &'static [u8], returns: usize, calls: &'static [&'static str], run: fn(&mut RuleEnv, &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>>) -> Rule {
    Rule { function, cvar: "sv_rust_buffs_names", code, parms, returns, fields: &[], globals: &[], calls, strings: STRINGS, run: RuleRun::Acts(run) }
}

fn buff_arg(args: &[[u32; 3]]) -> f32 {
    f32::from_bits(args[0][0])
}

/// `string(float buff) rm_buffs_TypeToName`: a buff's short name, else
/// `unknown`.
pub(super) const RM_BUFFS_TYPE_TO_NAME: Rule = names_rule("rm_buffs_TypeToName", 0x1f954d1cda21e9e3, &[1], 1, &[], |env, args| {
    Ok(Some(env.string(def(buff_arg(args)).map_or(S_UNKNOWN_NAME, |(k, _)| k))))
});

/// `float(string name) rm_buffs_NameToType`: the bit of a buff's short
/// name (or of the old names `bash`, `focus`), else 0.
pub(super) const RM_BUFFS_NAME_TO_TYPE: Rule = names_rule("rm_buffs_NameToType", 0x2155407fff215699, &[1], 1, &[], |env, args| {
    Ok(float(name_to_type(env.vm.string(args[0][0] as i32))))
});

/// `string(float buff) rm_buffs_TypeToFullName`: a buff's full name,
/// else `NULL` (string 0).
pub(super) const RM_BUFFS_TYPE_TO_FULL_NAME: Rule = names_rule("rm_buffs_TypeToFullName", 0xf7ccbaa1146e1989, &[1], 1, &[], |env, args| {
    Ok(Some(def(buff_arg(args)).map_or([0; 3], |(k, _)| env.string(S_FULL + k))))
});

/// `string(string t) rm_buffs_NameToFullName`: the full name of a
/// buff's short name (not the old names), else `Unknown Buff`.
pub(super) const RM_BUFFS_NAME_TO_FULL_NAME: Rule = names_rule("rm_buffs_NameToFullName", 0x8b13d2c0e1644fb9, &[1], 1, &[], |env, args| {
    let name = env.vm.string(args[0][0] as i32);
    let k = DEFS.iter().position(|d| d.name.as_bytes() == name);
    Ok(Some(env.string(k.map_or(S_UNKNOWN_BUFF, |k| S_FULL + k))))
});

/// `vector rm_buffs_TypeToColor(float buff)`: a buff's colour, or the
/// mean of those of the buffs in `buff` ([`color`]).
pub(super) const RM_BUFFS_TYPE_TO_COLOR: Rule = names_rule("rm_buffs_TypeToColor", 0x4b08b6e70dd7edda, &[1], 3, &[], |_, args| Ok(Some(vec3(color(buff_arg(args))))));

/// `float(float buff) rm_buffs_TypeToIndex`: a buff's index (its bit's),
/// else -1.
pub(super) const RM_BUFFS_TYPE_TO_INDEX: Rule = names_rule("rm_buffs_TypeToIndex", 0xe5c7f09f9220cfe2, &[1], 1, &[], |_, args| {
    Ok(float(def(buff_arg(args)).map_or(-1.0, |(k, _)| k as f32)))
});

/// `float(string bufflist) rm_buffs_ParseList`: the buffs of a list of
/// short names (`tokenize`d), every buff once `all` is met; unknown
/// names count for nothing.
pub(super) const RM_BUFFS_PARSE_LIST: Rule = names_rule("rm_buffs_ParseList", 0xe8754cd821e2f930, &[1], 1, &["tokenize", "argv"], |env, args| {
    const F_TOKENIZE: usize = 0;
    const F_ARGV: usize = 1;
    let tokens = f32::from_bits(env.call(F_TOKENIZE, &[args[0]])?[0]);
    let mut buffs = 0.0;
    let mut i = 0.0;
    while i < tokens {
        // `argv` twice, as the QuakeC: each its own temporary string.
        let token = env.call(F_ARGV, &[arg(i)])?[0];
        if env.vm.string(token as i32) == env.vm.string(env.string(S_ALL)[0] as i32) {
            return Ok(float(ALL_BUFFS));
        }
        let token = env.call(F_ARGV, &[arg(i)])?[0];
        buffs = bitor(buffs, name_to_type(env.vm.string(token as i32)) as i32);
        i += 1.0;
    }
    Ok(float(buffs))
});

/// `string(float bffs) rm_buffs_TypeToList`: the short names of the
/// buffs in `bffs`, in their bits' order, a space between; the empty
/// string for none.
pub(super) const RM_BUFFS_TYPE_TO_LIST: Rule = names_rule("rm_buffs_TypeToList", 0xe5c70a040f952c8a, &[1], 1, &["vm_strcat"], |env, args| {
    const F_STRCAT: usize = 0;
    let buffs = buff_arg(args);
    let mut s = env.string(S_EMPTY);
    let mut b = FIRST as f32;
    while b <= LAST as f32 {
        if bitand(buffs, b as i32) != 0.0 {
            let n = env.string(def(b).map_or(S_UNKNOWN_NAME, |(k, _)| k));
            s = if env.vm.string(s[0] as i32).is_empty() { n } else { env.call(F_STRCAT, &[s, env.string(S_SPACE), n])? };
        }
        b *= 2.0;
    }
    Ok(Some(s))
});

/// `string(float buff, string sep, float colorfactor)
/// rm_buffs_TypeToExpandedName`: a buff's full name, coloured
/// (`rgb_to_hexcolor` of its colour faded to white by `1 - colorfactor`)
/// with a `colorfactor`; for several buffs, theirs joined by `sep`;
/// `Unknown` for none.
pub(super) const RM_BUFFS_TYPE_TO_EXPANDED_NAME: Rule = names_rule("rm_buffs_TypeToExpandedName", 0xb3117717836b6ccd, &[1, 1, 1], 1, &["rgb_to_hexcolor", "vm_strcat"], |env, args| {
    let (sep, factor) = (args[1], f32::from_bits(args[2][0]));
    expanded_name(env, buff_arg(args), sep, factor).map(Some)
});

fn expanded_name(env: &mut RuleEnv, buff: f32, sep: [u32; 3], factor: f32) -> anyhow::Result<[u32; 3]> {
    const F_HEXCOLOR: usize = 0;
    const F_STRCAT: usize = 1;
    if let Some((k, d)) = def(buff) {
        let name = env.string(S_FULL + k);
        if factor == 0.0 {
            return Ok(name);
        }
        let white = 1.0 - factor;
        let faded = d.color.map(|c| c * factor + white * 1.0);
        let code = env.call(F_HEXCOLOR, &[vec3(faded)])?;
        return env.call(F_STRCAT, &[code, name]);
    }
    let mut r = env.string(S_EMPTY);
    let mut first = true;
    let mut o = FIRST as f32;
    while o <= LAST as f32 {
        if bitand(buff, o as i32) != 0.0 {
            if first {
                r = expanded_name(env, o, sep, factor)?;
                first = false;
            } else {
                let next = expanded_name(env, o, sep, factor)?;
                r = env.call(F_STRCAT, &[r, sep, next])?;
            }
        }
        o *= 2.0;
    }
    Ok(if env.vm.string(r[0] as i32).is_empty() { env.string(S_UNKNOWN) } else { r })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_strings_follow_the_table() {
        for (k, d) in DEFS.iter().enumerate() {
            assert_eq!(STRINGS[k], d.name);
            assert_eq!(STRINGS[S_FULL + k], d.full_name);
        }
        assert_eq!(STRINGS[S_SPACE], " ");
    }
}
