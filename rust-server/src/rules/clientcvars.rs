//! A client's settings (`server/client.qc`): `client_cvars_parse`, run
//! for each `sentcvar name value` a client sends (switched by
//! `sv_rust_client_cvars`), and its saved state at connection
//! (`client_parms_decode`, by `sv_rust_client_put`).

use super::{arg, ent, qdiv};
use crate::vm::{Rule, RuleEnv, RuleRun, Vm};
use rexuiz_game::quakec::{bitand, bitor};

// Fields.
const CLIENT_FLAGS: usize = 0;
const DETAILREDUCTION: usize = 1;
const GUNALPHA: usize = 2;
const WEAPONPRIORITY: usize = 3;
const SWITCHWEAPON: usize = 4;
const VOICE_DIRECTIONAL: usize = 5;
const VOICE_ATTENUATION: usize = 6;
const GUNALIGN: usize = 7;
const WEAPONENTITY: usize = 8;
const CNT: usize = 9;
const CLID: usize = 10;
const SCOREKEEPER: usize = 11;

// Globals.
const G_SELF: usize = 0;
const G_TICRATE: usize = 1;
const G_HEX_DIGITS: usize = 2;

// Calls.
const F_ARGV: usize = 0;
const F_STRCAT: usize = 1;
const F_STOF: usize = 2;
const F_UNZONE: usize = 3;
const F_ZONE: usize = 4;
const F_FORCE_COMPLETE: usize = 5;
const F_WEAPON_BEST: usize = 6;
const F_SUBSTRING: usize = 7;
const F_PRIORITIES: usize = 8;
const F_ALLOW_INCOMPLETE: usize = 9;
const F_STUFFCMD: usize = 10;
const F_CVAR: usize = 11;
const F_MAX: usize = 12;
const F_CEIL: usize = 13;
const F_FTOS: usize = 14;
const F_DMG_INFLICTOR_SETUP: usize = 15;
const F_ID_IS_VALID: usize = 16;
const F_STAT_PLAYER_ADD: usize = 17;
const F_RANK_LOAD: usize = 18;
const F_NUM_FOR_EDICT: usize = 19;
const F_PRINT: usize = 20;
const F_STRFTIME: usize = 21;
const F_RANDOM: usize = 22;
const F_FLOOR: usize = 23;
const F_PHYSICS_SYNC: usize = 24;
const F_VOIP_ENABLE: usize = 25;
const F_VOIP_DISABLE: usize = 26;

/// The setting names and texts, in [`CLIENT_CVARS_PARSE`]'s `strings`.
const NAMES: [&[u8]; 20] = [
    b"cl_autoswitch",
    b"cl_playerdetailreduction",
    b"cl_gunalpha",
    b"cl_weaponpriority",
    b"cl_autotaunt",
    b"cl_voice",
    b"cl_voice_directional",
    b"cl_voice_directional_taunt_attenuation",
    b"cl_gunalign",
    b"cl_gunalign_force_center",
    b"cl_simpleitems",
    b"cl_netfps",
    b"cl_showweaponspawns",
    b"_cl_rate",
    b"cl_damage_screen_effects",
    b"_cl_id",
    b"cl_nopogostick",
    b"voipvolume",
    b"rm_showspec",
    b"rm_anonspec",
];
const S_VOICE_CMD: usize = 20;
const S_INPUTTIMEOUT: usize = 21;
const S_SETA_NETFPS: usize = 22;
const S_NEWLINE: usize = 23;
const S_RATE: usize = 24;
const S_WARNING: usize = 25;
const S_INVALID_ID: usize = 26;
const S_TIME_FORMAT: usize = 27;
const S_SETA_ID: usize = 28;

/// The `client_flags` bits: `CLIENT_FLAG_AUTOSWITCH` (16), `_AUTOTAUNT`
/// (32), `_SIMPLEITEMS` (8), `_SHOWWEAPONS` (2), `_SCREENDAMAGE` (4),
/// `_NOPOGOSTICK` (64), `_RM_SHOWSPEC` (128), `_RM_ANONSPEC` (256).
/// Cleared with `& ~bit`, which FTEQCC folds into `& (-1 - bit)`.
fn set_flag(env: &mut RuleEnv, on: bool, bit: i32) -> anyhow::Result<()> {
    let me = env.global(G_SELF);
    let flags = env.field_float(me, CLIENT_FLAGS)?;
    let v = if on { bitor(flags, bit) } else { bitand(flags, -1 - bit) };
    let me = env.global(G_SELF);
    env.set_field_float(me, CLIENT_FLAGS, v)
}

/// `stof(val)`, as the builtin reads it.
fn stof(env: &mut RuleEnv, val: [u32; 3]) -> anyhow::Result<f32> {
    Ok(f32::from_bits(env.call(F_STOF, &[val])?[0]))
}

/// `stuffcmd(self, strcat(head, ftos(v), "\n"))`.
fn stuff_number(env: &mut RuleEnv, head: usize, v: f32) -> anyhow::Result<()> {
    let text = env.call(F_FTOS, &[arg(v)])?;
    let (head, newline) = (env.string(head), env.string(S_NEWLINE));
    let line = env.call(F_STRCAT, &[head, text, newline])?;
    let me = env.global(G_SELF);
    env.call(F_STUFFCMD, &[ent(me), line])?;
    Ok(())
}

/// `max(a / sys_ticrate, 1.8 / cvar("sv_clmovement_inputtimeout"))`
/// rounded up, the network rate a client must keep.
fn required(env: &mut RuleEnv, a: f32) -> anyhow::Result<f32> {
    let first = qdiv(a, env.global_float(G_TICRATE));
    let name = env.string(S_INPUTTIMEOUT);
    let timeout = f32::from_bits(env.call(F_CVAR, &[name])?[0]);
    let most = env.call(F_MAX, &[arg(first), arg(qdiv(1.8, timeout))])?;
    Ok(f32::from_bits(env.call(F_CEIL, &[most])?[0]))
}

/// `client_cvars_parse()`: `self`'s setting `argv(1)` set to `argv(2)`.
/// Flags (auto switch and taunt, simple items, weapon spawns, damage
/// effects, no pogo stick, spectator showing and anonymity) on for a
/// non-zero value; detail reduction, gun alpha and taunt attenuation
/// stored; the weapon priority completed (and the best weapon taken),
/// the numbered ones (`cl_weaponpriorityN`) kept incomplete; voices
/// directional (asked again) or not (-1, then kept); the gun aligned
/// (bits 0-2, bit 3 forced to the center), its weapon model redrawn; a
/// network rate (`cl_netfps`, `_cl_rate`) too low or high corrected on
/// the client; a missing client id (`_cl_id` while `clid` is empty)
/// set from a valid one, otherwise made from the time and four random
/// hex digits and sent back, the player's stats and rank (for a scored
/// player) then loaded; voice chat switched. Other names do nothing.
pub(super) const CLIENT_CVARS_PARSE: Rule = Rule {
    function: "client_cvars_parse",
    cvar: "sv_rust_client_cvars",
    code: 0x1d600083e781f488,
    parms: &[],
    returns: 0,
    fields: &[
        "client_flags",
        "cvar_cl_playerdetailreduction",
        "cvar_cl_gunalpha",
        "cvar_cl_weaponpriority",
        "switchweapon",
        "cvar_cl_voice_directional",
        "cvar_cl_voice_directional_taunt_attenuation",
        "cvar_cl_gunalign",
        "weaponentity",
        "cnt",
        "clid",
        "scorekeeper",
    ],
    globals: &["self", "sys_ticrate", "DIGIT_HEX_DIGITS"],
    calls: &[
        "argv",
        "vm_strcat",
        "vm_stof",
        "str_unzone_ifneeded",
        "str_zone_ifneeded",
        "weapon_fix_order_force_complete",
        "weapon_best",
        "vm_substring",
        "cvar_cl_weaponpriorities##GETFP",
        "weapon_fix_order_allow_incomplete",
        "stuffcmd",
        "cvar",
        "max",
        "ceil",
        "vm_ftos",
        "player_dmg_inflictor_setup",
        "client_id_is_valid",
        "stat_player_add",
        "rank_load",
        "vm_num_for_edict",
        "print",
        "strftime",
        "random",
        "floor",
        "physics_sync",
        "voip_enable",
        "voip_disable",
    ],
    strings: &[
        "cl_autoswitch",
        "cl_playerdetailreduction",
        "cl_gunalpha",
        "cl_weaponpriority",
        "cl_autotaunt",
        "cl_voice",
        "cl_voice_directional",
        "cl_voice_directional_taunt_attenuation",
        "cl_gunalign",
        "cl_gunalign_force_center",
        "cl_simpleitems",
        "cl_netfps",
        "cl_showweaponspawns",
        "_cl_rate",
        "cl_damage_screen_effects",
        "_cl_id",
        "cl_nopogostick",
        "voipvolume",
        "rm_showspec",
        "rm_anonspec",
        "sendcvar cl_voice_directional\nsendcvar cl_voice_directional_taunt_attenuation\n",
        "sv_clmovement_inputtimeout",
        "seta cl_netfps ",
        "\n",
        "rate ",
        "Warning, client #",
        " send invalid id ",
        "%y%m%d%H%M%S",
        "seta _cl_id ",
    ],
    run: RuleRun::Acts(client_cvars_parse),
};

fn client_cvars_parse(env: &mut RuleEnv, _: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    let name = env.call(F_ARGV, &[arg(1.0)])?;
    let name = env.call(F_STRCAT, &[name])?;
    let val = env.call(F_ARGV, &[arg(2.0)])?;
    let val = env.call(F_STRCAT, &[val])?;
    let s = env.vm.string(name[0] as i32).to_vec();
    let which = NAMES.iter().position(|n| *n == s.as_slice());
    match which {
        Some(0) => {
            let on = stof(env, val)? != 0.0;
            set_flag(env, on, 16)?;
        }
        Some(k @ (1 | 2)) => {
            let me = env.global(G_SELF);
            let v = stof(env, val)?;
            env.set_field_float(me, if k == 1 { DETAILREDUCTION } else { GUNALPHA }, v)?;
        }
        Some(3) => {
            let me = env.global(G_SELF);
            let old = env.field(me, WEAPONPRIORITY)?;
            env.call(F_UNZONE, &[[old, 0, 0]])?;
            let me = env.global(G_SELF);
            let fixed = env.call(F_FORCE_COMPLETE, &[val])?;
            let kept = env.call(F_ZONE, &[fixed])?;
            env.set_field(me, WEAPONPRIORITY, kept[0])?;
            let me = env.global(G_SELF);
            let best = env.call(F_WEAPON_BEST, &[ent(me)])?;
            env.set_field(me, SWITCHWEAPON, best[0])?;
        }
        _ if which.is_none() && s.starts_with(NAMES[3]) => {
            // `cl_weaponpriority0` to `9`: kept as given.
            let digit = env.call(F_SUBSTRING, &[name, arg(17.0), arg(1.0)])?;
            let ind = env.call(F_STOF, &[digit])?;
            let ofs = env.call(F_PRIORITIES, &[ind])?[0];
            let me = env.global(G_SELF);
            let old = env.field_by_ofs(me, ofs)?.ok_or_else(|| anyhow::anyhow!("cvar_cl_weaponpriorities past the fields"))?;
            env.call(F_UNZONE, &[[old, 0, 0]])?;
            let ofs = env.call(F_PRIORITIES, &[ind])?[0];
            let me = env.global(G_SELF);
            let fixed = env.call(F_ALLOW_INCOMPLETE, &[val])?;
            let kept = env.call(F_ZONE, &[fixed])?;
            env.set_field_by_ofs(me, ofs, kept[0])?;
        }
        Some(4) => {
            let on = stof(env, val)? != 0.0;
            set_flag(env, on, 32)?;
        }
        Some(5) => {
            let f = stof(env, val)?;
            let me = env.global(G_SELF);
            if f <= 0.0 {
                env.set_field_float(me, VOICE_DIRECTIONAL, -1.0)?;
            } else {
                let text = env.string(S_VOICE_CMD);
                env.call(F_STUFFCMD, &[ent(me), text])?;
                let me = env.global(G_SELF);
                env.set_field_float(me, VOICE_DIRECTIONAL, 0.0)?;
            }
        }
        Some(6) => {
            let me = env.global(G_SELF);
            if env.field_float(me, VOICE_DIRECTIONAL)? >= 0.0 {
                let v = stof(env, val)?;
                env.set_field_float(me, VOICE_DIRECTIONAL, v)?;
            }
        }
        Some(7) => {
            let me = env.global(G_SELF);
            let v = stof(env, val)?;
            env.set_field_float(me, VOICE_ATTENUATION, v)?;
        }
        Some(k @ (8 | 9)) => {
            let me = env.global(G_SELF);
            let v = stof(env, val)?;
            if k == 8 {
                let old = env.field_float(me, GUNALIGN)?;
                env.set_field_float(me, GUNALIGN, bitand(v, 7) + bitand(old, 8))?;
            } else {
                let me = env.global(G_SELF);
                let old = env.field_float(me, GUNALIGN)?;
                let new = if v != 0.0 { bitor(old, 8) } else { bitand(old, -9) };
                env.set_field_float(me, GUNALIGN, new)?;
            }
            let me = env.global(G_SELF);
            let weapon = env.field(me, WEAPONENTITY)?;
            if Vm::truth(weapon) {
                env.set_field_float(weapon, CNT, 0.0)?;
            }
        }
        Some(10) => {
            let on = stof(env, val)? != 0.0;
            set_flag(env, on, 8)?;
        }
        Some(11) => {
            let f = stof(env, val)?;
            let a = if env.global_float(G_TICRATE) < 0.0125 { 1.0 } else { 1.5 };
            let reqfps = required(env, a)?;
            if f < reqfps {
                stuff_number(env, S_SETA_NETFPS, reqfps)?;
            } else if f > 125.0 {
                let most = env.call(F_MAX, &[arg(125.0), arg(reqfps)])?;
                stuff_number(env, S_SETA_NETFPS, f32::from_bits(most[0]))?;
            }
        }
        Some(12) => {
            let on = stof(env, val)? != 0.0;
            set_flag(env, on, 2)?;
        }
        Some(13) => {
            let f = stof(env, val)?;
            let reqrate = required(env, 1.5)? * 125.0;
            if f < reqrate {
                stuff_number(env, S_RATE, reqrate)?;
            }
        }
        Some(14) => {
            let on = stof(env, val)? != 0.0;
            set_flag(env, on, 4)?;
            env.call(F_DMG_INFLICTOR_SETUP, &[])?;
        }
        Some(15) if {
            let me = env.global(G_SELF);
            env.vm.string(env.field(me, CLID)? as i32).is_empty()
        } =>
        {
            client_id(env, val)?;
        }
        Some(16) => {
            let on = stof(env, val)? != 0.0;
            set_flag(env, on, 64)?;
            let me = env.global(G_SELF);
            env.call(F_PHYSICS_SYNC, &[ent(me)])?;
        }
        Some(17) => {
            let on = stof(env, val)? > 0.0;
            let me = env.global(G_SELF);
            env.call(if on { F_VOIP_ENABLE } else { F_VOIP_DISABLE }, &[ent(me)])?;
        }
        Some(18) => {
            let on = stof(env, val)? != 0.0;
            set_flag(env, on, 128)?;
        }
        Some(19) => {
            let on = stof(env, val)? != 0.0;
            set_flag(env, on, 256)?;
        }
        _ => {}
    }
    Ok(Some([env.vm.globals[0]; 3]))
}

/// `_cl_id val` for a client without one: kept if valid, otherwise
/// (told unless empty) the time (`%y%m%d%H%M%S`) and four random hex
/// digits, sent back to be saved; the player's stats then added, its
/// rank loaded if scored.
fn client_id(env: &mut RuleEnv, val: [u32; 3]) -> anyhow::Result<()> {
    if Vm::truth(env.call(F_ID_IS_VALID, &[val])?[0]) {
        let me = env.global(G_SELF);
        let kept = env.call(F_ZONE, &[val])?;
        env.set_field(me, CLID, kept[0])?;
        let me = env.global(G_SELF);
        env.call(F_STAT_PLAYER_ADD, &[ent(me)])?;
    } else {
        if !env.vm.string(val[0] as i32).is_empty() {
            let me = env.global(G_SELF);
            let number = env.call(F_NUM_FOR_EDICT, &[ent(me)])?;
            let number = env.call(F_FTOS, &[number])?;
            let (warning, invalid, newline) = (env.string(S_WARNING), env.string(S_INVALID_ID), env.string(S_NEWLINE));
            env.call(F_PRINT, &[warning, number, invalid, val, newline])?;
        }
        let me = env.global(G_SELF);
        let format = env.string(S_TIME_FORMAT);
        let stamp = env.call(F_STRFTIME, &[arg(1.0), format])?;
        env.set_field(me, CLID, stamp[0])?;
        for _ in 0..4 {
            let me = env.global(G_SELF);
            let id = env.field(me, CLID)?;
            let r = f32::from_bits(env.call(F_RANDOM, &[])?[0]);
            let at = env.call(F_FLOOR, &[arg(r * 16.0)])?;
            let digits = [env.global(G_HEX_DIGITS), 0, 0];
            let digit = env.call(F_SUBSTRING, &[digits, at, arg(1.0)])?;
            let id = env.call(F_STRCAT, &[[id, 0, 0], digit])?;
            env.set_field(me, CLID, id[0])?;
        }
        let me = env.global(G_SELF);
        let id = env.field(me, CLID)?;
        let kept = env.call(F_ZONE, &[[id, 0, 0]])?;
        env.set_field(me, CLID, kept[0])?;
        let me = env.global(G_SELF);
        let id = env.field(me, CLID)?;
        let (head, newline) = (env.string(S_SETA_ID), env.string(S_NEWLINE));
        let line = env.call(F_STRCAT, &[head, [id, 0, 0], newline])?;
        let me = env.global(G_SELF);
        env.call(F_STUFFCMD, &[ent(me), line])?;
        let me = env.global(G_SELF);
        env.call(F_STAT_PLAYER_ADD, &[ent(me)])?;
    }
    let me = env.global(G_SELF);
    if Vm::truth(env.field(me, SCOREKEEPER)?) {
        env.call(F_RANK_LOAD, &[])?;
    }
    Ok(())
}

/// `client_parms_decode()`: a connecting client's saved state. For the
/// first client, each `_override_parmN` cvar set (not empty) replaces
/// `parmN` (1 to 16) and is emptied. Then `self` idles since `parm1`
/// (`-(86400 * 366)`, never saved, meaning now), muted by `parm2` (told),
/// of ability class `parm3`, and allowed a minute of idling after
/// `sv_maxidle` for the map's loading; the plugins and voice chat are
/// told. Switched by `sv_rust_client_put`.
pub(super) const CLIENT_PARMS_DECODE: Rule = Rule {
    function: "client_parms_decode",
    cvar: "sv_rust_client_put",
    code: 0x0eb7c2fda952de85,
    parms: &[],
    returns: 0,
    fields: &["parm_idlesince", "muted", "ability_class"],
    globals: &["self", "parm1", "parm2", "parm3", "time", "sv_maxidle"],
    calls: &["vm_num_for_edict", "cvar_string", "cvar", "cvar_set", "vm_ftos", "print", "max", "plugin_client_parms_decode", "voip_setup"],
    strings: &[
        "_override_parm1",
        "_override_parm2",
        "_override_parm3",
        "_override_parm4",
        "_override_parm5",
        "_override_parm6",
        "_override_parm7",
        "_override_parm8",
        "_override_parm9",
        "_override_parm10",
        "_override_parm11",
        "_override_parm12",
        "_override_parm13",
        "_override_parm14",
        "_override_parm15",
        "_override_parm16",
        "",
        "Client #",
        " muted by parm2\n",
    ],
    run: RuleRun::Acts(|env, _| {
        const IDLESINCE: usize = 0;
        const MUTED: usize = 1;
        const ABILITY_CLASS: usize = 2;
        const G_SELF: usize = 0;
        const G_PARM1: usize = 1;
        const G_PARM2: usize = 2;
        const G_PARM3: usize = 3;
        const G_TIME: usize = 4;
        const G_MAXIDLE: usize = 5;
        const F_NUM_FOR_EDICT: usize = 0;
        const F_CVAR_STRING: usize = 1;
        const F_CVAR: usize = 2;
        const F_CVAR_SET: usize = 3;
        const F_FTOS: usize = 4;
        const F_PRINT: usize = 5;
        const F_MAX: usize = 6;
        const F_PLUGINS: usize = 7;
        const F_VOIP_SETUP: usize = 8;
        let me = env.global(G_SELF);
        let number = env.call(F_NUM_FOR_EDICT, &[ent(me)])?;
        if f32::from_bits(number[0]) == 1.0 {
            // `parm1` to `parm16` follow each other.
            let parm1 = env.global_ofs(G_PARM1);
            for k in 0..16 {
                let name = env.string(k);
                let value = env.call(F_CVAR_STRING, &[name])?;
                if !env.vm.string(value[0] as i32).is_empty() {
                    let v = env.call(F_CVAR, &[name])?;
                    env.vm.globals[parm1 + k] = v[0];
                    let empty = env.string(16);
                    env.call(F_CVAR_SET, &[name, empty])?;
                }
            }
        }
        let me = env.global(G_SELF);
        env.set_field(me, IDLESINCE, env.global(G_PARM1))?;
        let me = env.global(G_SELF);
        if env.field_float(me, IDLESINCE)? == -(86400.0 * 366.0) {
            let me = env.global(G_SELF);
            env.set_field(me, IDLESINCE, env.global(G_TIME))?;
        }
        if env.global_true(G_PARM2) {
            let me = env.global(G_SELF);
            let number = env.call(F_NUM_FOR_EDICT, &[ent(me)])?;
            let number = env.call(F_FTOS, &[number])?;
            let (head, tail) = (env.string(17), env.string(18));
            env.call(F_PRINT, &[head, number, tail])?;
            let me = env.global(G_SELF);
            env.set_field_float(me, MUTED, 1.0)?;
        }
        let me = env.global(G_SELF);
        env.set_field(me, ABILITY_CLASS, env.global(G_PARM3))?;
        let me = env.global(G_SELF);
        let idle = env.field(me, IDLESINCE)?;
        let least = env.global_float(G_TIME) - env.global_float(G_MAXIDLE) + 60.0;
        let v = env.call(F_MAX, &[[idle, 0, 0], arg(least)])?;
        env.set_field(me, IDLESINCE, v[0])?;
        env.call(F_PLUGINS, &[])?;
        let me = env.global(G_SELF);
        env.call(F_VOIP_SETUP, &[ent(me)])?;
        Ok(Some([env.vm.globals[0]; 3]))
    }),
};
