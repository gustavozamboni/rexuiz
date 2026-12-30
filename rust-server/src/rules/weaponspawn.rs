//! A weapon's spawn (`weapon_defaultspawnfunc`, `server/weapon.qc`):
//! each `weapon_*` of a map and each weapon dropped at a death. Switched
//! by `sv_rust_weapon_spawn`.
//!
//! A map weapon replaced by several (`g_weaponreplace_<name>` listing
//! two or more), by an item, or by an unknown name is left to the
//! QuakeC (it reads the same list again first), as are the rare paths
//! that spawn copies or print.

use super::{arg, ent};
use crate::vm::{Rule, RuleEnv, RuleRun, Vm};

const FIELDS: &[&str] = &[
    "classname",
    "netname",
    "weapon",
    "respawntime",
    "respawntimejitter",
    "items",
    "weapons",
    "weapons_extra",
    "count",
    "flags",
    "team",
    "model",
    "lodmodel1",
    "message",
    "bot_pickupbasevalue",
    "enemy",
];
const CLASSNAME: usize = 0;
const NETNAME: usize = 1;
const WEAPON: usize = 2;
const RESPAWNTIME: usize = 3;
const RESPAWNTIMEJITTER: usize = 4;
const ITEMS: usize = 5;
const WEAPONS: usize = 6;
const WEAPONS_EXTRA: usize = 7;
const COUNT: usize = 8;
const FLAGS: usize = 9;
const TEAM: usize = 10;
const MODEL: usize = 11;
const LODMODEL1: usize = 12;
const MESSAGE: usize = 13;
const BOT_PICKUPBASEVALUE: usize = 14;
const ENEMY: usize = 15;

const GLOBALS: &[&str] = &[
    "self",
    "item_start_failed",
    "g_pickup_weapons",
    "g_pickup_respawntime_powerup",
    "g_pickup_respawntimejitter_powerup",
    "g_pickup_respawntime_weapon",
    "g_pickup_respawntimejitter_weapon",
    "g_weapon_pickup_no_ammo",
    "weapon_spawn_chain",
];
const G_SELF: usize = 0;
const G_FAILED: usize = 1;
const G_PICKUP_WEAPONS: usize = 2;
const G_RESPAWN_POWERUP: usize = 3;
const G_JITTER_POWERUP: usize = 4;
const G_RESPAWN_WEAPON: usize = 5;
const G_JITTER_WEAPON: usize = 6;
const G_NO_AMMO: usize = 7;
const G_CHAIN: usize = 8;

const CALLS: &[&str] = &[
    "weapon_info",
    "vm_strcat",
    "cvar_string",
    "remove",
    "tokenize_console",
    "argv",
    "weapon_info_by_name",
    "plugin_chain_WeaponSpawnHandle",
    "item_counter_field",
    "item_counter_field_name",
    "cvar",
    "item_start",
    "weapon_pickupevalfunc",
    "weapon_precache",
];
const F_INFO: usize = 0;
const F_STRCAT: usize = 1;
const F_CVAR_STRING: usize = 2;
const F_REMOVE: usize = 3;
const F_TOKENIZE: usize = 4;
const F_ARGV: usize = 5;
const F_INFO_BY_NAME: usize = 6;
const F_SPAWN_HANDLE: usize = 7;
const F_COUNTER_FIELD: usize = 8;
const F_COUNTER_NAME: usize = 9;
const F_CVAR: usize = 10;
const F_ITEM_START: usize = 11;
const F_EVAL: usize = 12;
const F_PRECACHE: usize = 13;

const STRINGS: &[&str] = &["g_weaponreplace_", "weapons/weaponpickup.wav", "g_pickup_"];
const S_REPLACE: usize = 0;
const S_PICKUP_SOUND: usize = 1;
const S_PICKUP: usize = 2;

/// `ITEM_SUPERWEAPON` (`client-server/item.qh`), `FLAG_WEAPON`,
/// `FLAG_NO_WEAPON_STAY` (`client-server/flag.qh`).
const ITEM_SUPERWEAPON: f32 = 4096.0;
const FLAG_WEAPON: f32 = 8192.0;
const FLAG_NO_WEAPON_STAY: i32 = 131072;
/// A negative `count` gives this much ammunition.
const UNLIMITED: f32 = 999999.0;

pub(super) const WEAPON_DEFAULTSPAWNFUNC: Rule = Rule {
    function: "weapon_defaultspawnfunc",
    cvar: "sv_rust_weapon_spawn",
    code: 0xae22e37764ed8064,
    parms: &[1],
    returns: 0,
    fields: FIELDS,
    globals: GLOBALS,
    calls: CALLS,
    strings: STRINGS,
    run: RuleRun::Acts(weapon_defaultspawnfunc),
};

fn done(env: &RuleEnv) -> anyhow::Result<Option<[u32; 3]>> {
    Ok(Some([env.vm.globals[0]; 3]))
}

/// `remove(self)`; `item_start_failed` when `failed`.
fn drop_self(env: &mut RuleEnv, failed: bool) -> anyhow::Result<Option<[u32; 3]>> {
    let me = env.global(G_SELF);
    env.call(F_REMOVE, &[ent(me)])?;
    if failed {
        env.set_global_float(G_FAILED, 1.0);
    }
    done(env)
}

fn info(env: &mut RuleEnv, wpn: f32) -> anyhow::Result<u32> {
    Ok(env.call(F_INFO, &[arg(wpn)])?[0])
}

/// `weapon_defaultspawnfunc(wpn)`: a map weapon (not dropped, not
/// already a replacement) is first replaced by `g_weaponreplace_<name>`
/// ("0": removed; one weapon: that one; empty: kept). None with
/// `g_pickup_weapons` 0; a mutator (`plugin_chain_WeaponSpawnHandle`)
/// may take it over. Then: its respawn times (a superweapon's as a
/// powerup's) unless set; its weapons; for each of its ammunitions its
/// `count` (999999 below 0) or `g_pickup_<ammo>` unless set (none with
/// `g_weapon_pickup_no_ammo` but for dropped ones); one without
/// ammunition, a superweapon or a team's does not stay once taken; an
/// item (`item_start`) with its model, pickup sound and rating; a map
/// weapon is loaded and chained (`weapon_spawn_chain`).
fn weapon_defaultspawnfunc(env: &mut RuleEnv, a: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    let mut wpn = f32::from_bits(a[0][0]);
    let me = env.global(G_SELF);
    let class = env.vm.string(env.field(me, CLASSNAME)? as i32);
    let dropped_or_replaced = class == b"droppedweapon" || class == b"replacedweapon";
    if !dropped_or_replaced {
        let e = info(env, wpn)?;
        let (prefix, name) = (env.string(S_REPLACE), env.field(e, NETNAME)?);
        let key = env.call(F_STRCAT, &[prefix, [name, 0, 0]])?;
        let list = env.call(F_CVAR_STRING, &[key])?;
        if env.vm.string(list[0] as i32) == b"0" {
            return drop_self(env, true);
        }
        let t = f32::from_bits(env.call(F_TOKENIZE, &[list])?[0]);
        if t >= 2.0 {
            return Ok(None);
        }
        if t >= 1.0 {
            let first = env.call(F_ARGV, &[arg(0.0)])?;
            let e = env.call(F_INFO_BY_NAME, &[first])?[0];
            if e == 0 {
                return Ok(None);
            }
            wpn = env.field_float(e, WEAPON)?;
        }
        if wpn == 0.0 {
            return drop_self(env, true);
        }
    }
    if !env.global_true(G_PICKUP_WEAPONS) {
        return drop_self(env, false);
    }
    if Vm::truth(env.call(F_SPAWN_HANDLE, &[arg(wpn)])?[0]) {
        return done(env);
    }
    let me = env.global(G_SELF);
    if env.field_float(me, RESPAWNTIME)? == 0.0 {
        let e = info(env, wpn)?;
        let (time, jitter) = if env.field_float(e, ITEMS)? == ITEM_SUPERWEAPON { (G_RESPAWN_POWERUP, G_JITTER_POWERUP) } else { (G_RESPAWN_WEAPON, G_JITTER_WEAPON) };
        let me = env.global(G_SELF);
        let (time, jitter) = (env.global(time), env.global(jitter));
        env.set_field(me, RESPAWNTIME, time)?;
        env.set_field(me, RESPAWNTIMEJITTER, jitter)?;
    }
    let e = info(env, wpn)?;
    let me = env.global(G_SELF);
    let (weapons, extra) = (env.field(e, WEAPONS)?, env.field(e, WEAPONS_EXTRA)?);
    env.set_field(me, WEAPONS, weapons)?;
    env.set_field(me, WEAPONS_EXTRA, extra)?;
    let items = env.field_float(e, ITEMS)?;
    if items != 0.0 && items != ITEM_SUPERWEAPON {
        let dropped = env.vm.string(env.field(me, CLASSNAME)? as i32) == b"droppedweapon";
        if !env.global_true(G_NO_AMMO) || dropped {
            let mut j = 1.0f32;
            for _ in 0..24 {
                if (items as i32) & (j as i32) != 0 {
                    let ammo = env.call(F_COUNTER_FIELD, &[arg(j)])?[0];
                    if Vm::truth(ammo) {
                        let me = env.global(G_SELF);
                        let count = env.field_float(me, COUNT)?;
                        if count > 0.0 {
                            env.set_field_by_ofs(me, ammo, count.to_bits())?;
                        } else if count < 0.0 {
                            env.set_field_by_ofs(me, ammo, UNLIMITED.to_bits())?;
                        }
                        let have = env.field_by_ofs(me, ammo)?.map_or(0.0, f32::from_bits);
                        if have == 0.0 {
                            let name = env.call(F_COUNTER_NAME, &[arg(j)])?;
                            let prefix = env.string(S_PICKUP);
                            let key = env.call(F_STRCAT, &[prefix, name])?;
                            let v = env.call(F_CVAR, &[key])?[0];
                            let me = env.global(G_SELF);
                            env.set_field_by_ofs(me, ammo, v)?;
                        }
                    }
                }
                j *= 2.0;
            }
        }
    } else {
        let me = env.global(G_SELF);
        let flags = env.field_float(me, FLAGS)? as i32 | FLAG_NO_WEAPON_STAY;
        env.set_field_float(me, FLAGS, flags as f32)?;
    }
    let me = env.global(G_SELF);
    if env.field_float(me, TEAM)? != 0.0 {
        let flags = env.field_float(me, FLAGS)? as i32 | FLAG_NO_WEAPON_STAY;
        env.set_field_float(me, FLAGS, flags as f32)?;
    }
    let eval = env.function(F_EVAL);
    let args = [
        [env.field(e, MODEL)?, 0, 0],
        [env.field(e, LODMODEL1)?, 0, 0],
        env.string(S_PICKUP_SOUND),
        [env.field(me, RESPAWNTIME)?, 0, 0],
        [env.field(me, RESPAWNTIMEJITTER)?, 0, 0],
        [env.field(e, MESSAGE)?, 0, 0],
        arg(0.0),
        arg(FLAG_WEAPON),
        [eval, 0, 0],
        [env.field(e, BOT_PICKUPBASEVALUE)?, 0, 0],
    ];
    env.call(F_ITEM_START, &args)?;
    let me = env.global(G_SELF);
    if !env.global_true(G_FAILED) && env.vm.string(env.field(me, CLASSNAME)? as i32) != b"droppedweapon" {
        let w = env.field(e, WEAPON)?;
        env.call(F_PRECACHE, &[[w, 0, 0]])?;
        let me = env.global(G_SELF);
        let chain = env.global(G_CHAIN);
        env.set_field(me, ENEMY, chain)?;
        env.set_global(G_CHAIN, me);
    }
    done(env)
}
