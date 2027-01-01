//! Items: picking them up (`server/item.qc`). Each acts, so the
//! lockstep games check them.

use super::{arg, ent};
use crate::vm::{Rule, RuleEnv, RuleRun, Vm};
use rexuiz_game::damage::{ATTN_NORM, CHAN_AUTO, VM_CLIENTTYPE_REAL, VOL_BASE};
use rexuiz_game::quakec::{bitand, bitor, max, min};

/// `FLAG_WEAPON`, `FLAG_ITEM`, `FLAG_NO_WEAPON_STAY`, `FL_CLIENT`.
const FLAG_WEAPON: i32 = 8192;
const FLAG_ITEM: i32 = 256;
const FLAG_NO_WEAPON_STAY: i32 = 131072;
const FL_CLIENT: i32 = 8;
/// `IT_KEYS`: the gold, silver and blood keys.
const IT_KEYS: i32 = 458752;
/// `VM_DPCONTENTS_NODROP`.
const DPCONTENTS_NODROP: i32 = 128;
/// `PRINT_CENTER`, `PRINT_INFO`.
const PRINT_CENTER: f32 = 0.0;
const PRINT_INFO: f32 = 1.0;
/// `VM_SOLID_NOT`, `VM_SOLID_TRIGGER`.
const SOLID_NOT: f32 = 0.0;
const SOLID_TRIGGER: f32 = 1.0;
/// The ammunition's minus counted as infinite
/// (`g_pickup_ammo_negative_is_infinite`).
const AMMO_INFINITE: f32 = 999999.0;

/// QuakeC's truth of a float.
fn t(x: f32) -> bool {
    Vm::truth(x.to_bits())
}

/// `a & b` on floats, true or not.
fn and(a: f32, b: f32) -> bool {
    t(bitand(a, b as i32))
}

/// `item_powerup_give_to` (`server/item.qc`): a powerup's time
/// (`field_finished`, such as `strength_finished`) from item `item` to
/// `player`: added to what is left with `g_powerup_addition`, else
/// started anew unless the player's lasts longer. Switched by
/// `sv_rust_items`, as the other item rules.
pub(super) const ITEM_POWERUP_GIVE_TO: Rule = Rule {
    function: "item_powerup_give_to",
    cvar: "sv_rust_items",
    code: 0x79932315e9bb6c61,
    parms: &[1, 1, 1],
    returns: 1,
    fields: &[],
    globals: &["g_powerup_addition", "time"],
    calls: &[],
    strings: &[],
    run: RuleRun::Acts(item_powerup_give_to),
};

/// `float(entity item, entity player, .float field_finished)`.
fn item_powerup_give_to(env: &mut RuleEnv, a: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    let (item, player, field) = (a[0][0], a[1][0], a[2][0]);
    let Some(given) = env.field_by_ofs(item, field)?.map(f32::from_bits) else { return Ok(None) };
    let now = env.global_float(1);
    if t(given) {
        let had = f32::from_bits(env.field_by_ofs(player, field)?.unwrap_or(0));
        if env.global_true(0) {
            env.set_field_by_ofs(player, field, (max(&[had, now]) + given).to_bits())?;
            return Ok(Some(arg(1.0)));
        } else if had + 0.5 < now + given || !t(had) {
            env.set_field_by_ofs(player, field, (now + given).to_bits())?;
            return Ok(Some(arg(1.0)));
        }
    }
    Ok(Some(arg(0.0)))
}

/// `item_give_to` (`server/item.qc`): what `item` gives `player`, by
/// the plugins or else: with weapon stay (`g_weapon_stay`), a weapon
/// held taken as akimbo or for its ammunition; at most
/// `g_pickup_weapons_max` weapons; the ammunition up to the
/// `g_pickup_*_max`; the weapons, items, powerups, health and armour
/// (healing in RocketMinsta); keys, shared with the team when
/// `sv_gameplayfix_keys_vanish`. Then the sound, the switch to a better
/// weapon, and the item's targets. 1 if anything was taken. Switched
/// by `sv_rust_items`.
pub(super) const ITEM_GIVE_TO: Rule = Rule {
    function: "item_give_to",
    cvar: "sv_rust_items",
    code: 0xead11e8ea2f3a26f,
    parms: &[1, 1],
    returns: 1,
    fields: &[
        "spawnshieldtime",
        "items",
        "noise",
        "switchweapon",
        "target",
        "classname",
        "flags",
        "team",
        "netname",
        "client_flags",
        "weapons",
        "weapons_extra",
        "weapon",
        "enemy",
        "ammo_shells",
        "ammo_nails",
        "ammo_rockets",
        "ammo_cells",
        "ammo_fuel",
        "pauserotfuel_finished",
        "health",
        "armorvalue",
        "max_health",
        "max_armorvalue",
        "pauserothealth_finished",
        "pauserotarmor_finished",
        "strength_finished",
        "akimbo_finished",
        "invincible_finished",
        "speed_finished",
        "invisibility_finished",
    ],
    globals: &[
        "time",
        "map_starttime",
        "plugin_chain_item_give_to_picked",
        "plugin_chain_item_give_to_switch",
        "self",
        "activator",
        "sv_gameplayfix_keys_vanish",
        "client_max_count",
        "team_teams",
        "g_weapon_stay",
        "g_pickup_weapons_max",
        "weapon_info_chain",
        "g_use_ammunition",
        "g_pickup_shells_max",
        "g_pickup_nails_max",
        "g_pickup_rockets_max",
        "g_pickup_cells_max",
        "g_pickup_ammo_negative_is_infinite",
        "g_pickup_weapon_ammo_limit",
        "g_pickup_fuel_max",
        "g_balance_pause_fuel_rot",
        "rm_active",
        "g_balance_pause_health_rot",
        "g_balance_pause_armor_rot",
        "DEATH_RM_ITEM",
    ],
    calls: &[
        "plugin_chain_item_give_to_handle",
        "vm_sound",
        "weapon_best",
        "weapon_switch_force",
        "trigger_use_targets",
        "nextent",
        "vm_num_for_edict",
        "item_give_to",
        "clienttype",
        "print_to",
        "akimbo_weapon_give",
        "vm_ftos",
        "print_to_spec",
        "plugin_chain_item_give_factor",
        "weapon_give",
        "item_powerup_give_to",
        "rm_heal",
        "vm_substring",
        "weapon_info",
    ],
    strings: &["key_share", "You got the ^2{1}", "You can carry only {1} weapons.\nDrop extra weapons to take this one.", ""],
    run: RuleRun::Acts(item_give_to),
};

// `item_give_to`'s fields.
const SPAWNSHIELDTIME: usize = 0;
const ITEMS: usize = 1;
const NOISE: usize = 2;
const SWITCHWEAPON: usize = 3;
const TARGET: usize = 4;
const CLASSNAME: usize = 5;
const FLAGS: usize = 6;
const TEAM: usize = 7;
const NETNAME: usize = 8;
const CLIENT_FLAGS: usize = 9;
const WEAPONS: usize = 10;
const WEAPONS_EXTRA: usize = 11;
const WEAPON: usize = 12;
const ENEMY: usize = 13;
const AMMO_SHELLS: usize = 14;
const AMMO_NAILS: usize = 15;
const AMMO_ROCKETS: usize = 16;
const AMMO_CELLS: usize = 17;
const AMMO_FUEL: usize = 18;
const PAUSEROTFUEL_FINISHED: usize = 19;
const HEALTH: usize = 20;
const ARMORVALUE: usize = 21;
const MAX_HEALTH: usize = 22;
const MAX_ARMORVALUE: usize = 23;
const PAUSEROTHEALTH_FINISHED: usize = 24;
const PAUSEROTARMOR_FINISHED: usize = 25;
/// `strength_finished` to `invisibility_finished`, in the QuakeC's order.
const POWERUPS: [usize; 5] = [26, 27, 28, 29, 30];
// Its globals.
const G_TIME: usize = 0;
const G_MAP_STARTTIME: usize = 1;
const G_PICKED: usize = 2;
const G_SWITCH: usize = 3;
const G_SELF: usize = 4;
const G_ACTIVATOR: usize = 5;
const G_KEYS_VANISH: usize = 6;
const G_CLIENT_MAX_COUNT: usize = 7;
const G_TEAM_TEAMS: usize = 8;
const G_WEAPON_STAY: usize = 9;
const G_WEAPONS_MAX: usize = 10;
const G_WEAPON_INFO_CHAIN: usize = 11;
const G_USE_AMMUNITION: usize = 12;
/// `g_pickup_shells_max` to `g_pickup_cells_max`, with [`AMMO`].
const G_AMMO_MAX: [usize; 4] = [13, 14, 15, 16];
const G_NEGATIVE_IS_INFINITE: usize = 17;
const G_WEAPON_AMMO_LIMIT: usize = 18;
const G_FUEL_MAX: usize = 19;
const G_PAUSE_FUEL_ROT: usize = 20;
const G_RM_ACTIVE: usize = 21;
const G_PAUSE_HEALTH_ROT: usize = 22;
const G_PAUSE_ARMOR_ROT: usize = 23;
const G_DEATH_RM_ITEM: usize = 24;
/// `ITEM_FUEL_REGEN | ITEM_JETPACK | ITEM_UNLIMITED_AMMO`
/// (`client-server/item.qh`, folded by the compiler): the items an item
/// gives besides its powerups and keys.
const ITEM_PICKUPS: i32 = 32 | 16 | 3;
/// The ammunition's fields, in the QuakeC's order.
const AMMO: [usize; 4] = [AMMO_SHELLS, AMMO_NAILS, AMMO_ROCKETS, AMMO_CELLS];
// Its functions.
const F_HANDLE: usize = 0;
const F_SOUND: usize = 1;
const F_WEAPON_BEST: usize = 2;
const F_WEAPON_SWITCH_FORCE: usize = 3;
const F_TRIGGER_USE_TARGETS: usize = 4;
const F_NEXTENT: usize = 5;
const F_NUM_FOR_EDICT: usize = 6;
const F_ITEM_GIVE_TO: usize = 7;
const F_CLIENTTYPE: usize = 8;
const F_PRINT_TO: usize = 9;
const F_AKIMBO_WEAPON_GIVE: usize = 10;
const F_FTOS: usize = 11;
const F_PRINT_TO_SPEC: usize = 12;
const F_GIVE_FACTOR: usize = 13;
const F_WEAPON_GIVE: usize = 14;
const F_POWERUP_GIVE_TO: usize = 15;
const F_RM_HEAL: usize = 16;
const F_SUBSTRING: usize = 17;
const F_WEAPON_INFO: usize = 18;
// Its strings.
const S_KEY_SHARE: usize = 0;
const S_YOU_GOT: usize = 1;
const S_CARRY_ONLY: usize = 2;
const S_EMPTY: usize = 3;

/// Whether string `s` (a string value) is `"dropped"` from its first 7
/// characters, through `vm_substring` as `str_sub(s, 0, 7)`: a temporary
/// string, as the QuakeC makes.
/// `substring` is function `k` of the rule's.
fn dropped(env: &mut RuleEnv, substring: usize, s: u32) -> anyhow::Result<bool> {
    let sub = env.call(substring, &[[s, 0, 0], arg(0.0), arg(7.0)])?[0];
    Ok(env.vm.string(sub as i32) == b"dropped")
}

/// The weapon infos of `weapon_info_chain` with a weapon
/// (`WEAPON_INFO_FOR_EACH`), read as the loop goes.
fn next_info(env: &RuleEnv, e: u32) -> anyhow::Result<u32> {
    env.field(e, ENEMY)
}

/// `float(entity item, entity player)`.
fn item_give_to(env: &mut RuleEnv, a: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    let (item, player) = (a[0][0], a[1][0]);
    let f = |env: &RuleEnv, e: u32, k: usize| env.field_float(e, k);
    let mut pickedup = false;
    let mut switch = false;
    if env.global_float(G_TIME) < env.global_float(G_MAP_STARTTIME) {
        return Ok(Some(arg(0.0)));
    }
    let mut skip = false;
    if t(f32::from_bits(env.call(F_HANDLE, &[ent(item), ent(player)])?[0])) {
        pickedup = env.global_true(G_PICKED);
        env.set_global_float(G_PICKED, 0.0);
        switch = env.global_true(G_SWITCH);
        env.set_global_float(G_SWITCH, 0.0);
    } else {
        // Weapon stay: a weapon held taken as akimbo, or for its ammunition.
        let mut rest = true;
        if env.global_true(G_WEAPON_STAY) && !and(f(env, item, FLAGS)?, FLAG_NO_WEAPON_STAY as f32) && and(f(env, item, FLAGS)?, FLAG_WEAPON as f32) {
            let mut e = env.global(G_WEAPON_INFO_CHAIN);
            while Vm::truth(e) {
                if env.field_true(e, WEAPON)? {
                    let three = |env: &RuleEnv, k: usize| -> anyhow::Result<bool> { Ok(and(bitand(f(env, e, k)?, f(env, item, k)? as i32), f(env, player, k)?)) };
                    if three(env, WEAPONS)? || three(env, WEAPONS_EXTRA)? {
                        let (weapon, netname) = (env.field(e, WEAPON)?, env.field(item, NETNAME)?);
                        if t(f32::from_bits(env.call(F_AKIMBO_WEAPON_GIVE, &[ent(player), [weapon, 0, 0], [netname, 0, 0]])?[0])) {
                            pickedup = true;
                        }
                    }
                }
                e = next_info(env, e)?;
            }
            if !pickedup && (and(f(env, player, WEAPONS)?, f(env, item, WEAPONS)?) || and(f(env, player, WEAPONS_EXTRA)?, f(env, item, WEAPONS_EXTRA)?)) {
                let stay = env.global_float(G_WEAPON_STAY);
                let more = stay == 2.0 && env.global_true(G_USE_AMMUNITION) && {
                    let classname = env.field(item, CLASSNAME)?;
                    !dropped(env, F_SUBSTRING, classname)?
                };
                let lacking = more && {
                    let mut lacking = false;
                    for k in [AMMO_SHELLS, AMMO_NAILS, AMMO_ROCKETS, AMMO_CELLS] {
                        if f(env, player, k)? < f(env, item, k)? {
                            lacking = true;
                            break;
                        }
                    }
                    lacking
                };
                if lacking {
                    for k in [AMMO_SHELLS, AMMO_NAILS, AMMO_ROCKETS, AMMO_CELLS] {
                        let v = max(&[f(env, player, k)?, f(env, item, k)?]);
                        env.set_field_float(player, k, v)?;
                    }
                    pickedup = true;
                    skip = true;
                } else {
                    let stay = env.global_float(G_WEAPON_STAY);
                    let go = stay != 1.0 || {
                        let classname = env.field(item, CLASSNAME)?;
                        !dropped(env, F_SUBSTRING, classname)?
                    };
                    if go {
                        skip = true;
                    }
                }
                rest = !skip;
            }
        }
        if rest {
            give_rest(env, item, player, &mut pickedup, &mut switch, &mut skip)?;
        }
    }
    // Keys.
    if !skip && env.field_true(item, SPAWNSHIELDTIME)? {
        let it = bitand(f(env, item, ITEMS)?, IT_KEYS);
        if t(it) {
            // A player with these keys already: `goto skip`.
            if bitand(f(env, player, ITEMS)?, it as i32) != it {
                if env.global_true(G_KEYS_VANISH) && !env.field_is(item, CLASSNAME, b"key_share")? {
                    let (cn, target) = (env.field(item, CLASSNAME)?, env.field(item, TARGET)?);
                    let share = env.string(S_KEY_SHARE)[0];
                    env.set_field(item, CLASSNAME, share)?;
                    let mut e = 0u32;
                    loop {
                        e = env.call(F_NEXTENT, &[ent(e)])?[0];
                        if !Vm::truth(e) || !(f32::from_bits(env.call(F_NUM_FOR_EDICT, &[ent(e)])?[0]) <= env.global_float(G_CLIENT_MAX_COUNT)) {
                            break;
                        }
                        if !and(f(env, e, FLAGS)?, FL_CLIENT as f32) || !env.field_is(e, CLASSNAME, b"player")? {
                            continue;
                        }
                        if e != player && (!env.global_true(G_TEAM_TEAMS) || f(env, e, TEAM)? == f(env, player, TEAM)?) {
                            env.call(F_ITEM_GIVE_TO, &[ent(item), ent(e)])?;
                        }
                    }
                    env.set_field(item, CLASSNAME, cn)?;
                    env.set_field(item, TARGET, target)?;
                }
                you_got(env, item, player)?;
                pickedup = true;
                let items = bitor(f(env, player, ITEMS)?, it as i32);
                env.set_field_float(player, ITEMS, items)?;
            }
        }
    }
    // `:skip`.
    if !pickedup {
        return Ok(Some(arg(0.0)));
    }
    let noise = env.field(item, NOISE)?;
    env.call(F_SOUND, &[ent(player), arg(CHAN_AUTO), [noise, 0, 0], arg(VOL_BASE), arg(ATTN_NORM)])?;
    if switch {
        let current = f(env, player, SWITCHWEAPON)?;
        if current != f32::from_bits(env.call(F_WEAPON_BEST, &[ent(player)])?[0]) {
            let best = env.call(F_WEAPON_BEST, &[ent(player)])?;
            env.call(F_WEAPON_SWITCH_FORCE, &[ent(player), best])?;
        }
    }
    if !env.field_is(item, TARGET, b"")? {
        let (oldself, oldactivator) = (env.global(G_SELF), env.global(G_ACTIVATOR));
        env.set_global(G_SELF, item);
        env.set_global(G_ACTIVATOR, player);
        env.call(F_TRIGGER_USE_TARGETS, &[])?;
        env.set_global(G_SELF, oldself);
        env.set_global(G_ACTIVATOR, oldactivator);
    }
    Ok(Some(arg(1.0)))
}

/// "You got the ^2…" for a human player.
fn you_got(env: &mut RuleEnv, item: u32, player: u32) -> anyhow::Result<()> {
    if f32::from_bits(env.call(F_CLIENTTYPE, &[ent(player)])?[0]) == VM_CLIENTTYPE_REAL {
        let (text, empty, netname) = (env.string(S_YOU_GOT), env.string(S_EMPTY), env.field(item, NETNAME)?);
        env.call(F_PRINT_TO, &[ent(player), arg(PRINT_INFO), text, [netname, 0, 0], empty, empty])?;
    }
    Ok(())
}

/// The part of `item_give_to` past weapon stay: the switch wanted, the
/// weapons' limit, ammunition, weapons, items, powerups, health and
/// armour. `skip` set by the weapons' limit (`goto skip`).
fn give_rest(env: &mut RuleEnv, item: u32, player: u32, pickedup: &mut bool, switch: &mut bool, skip: &mut bool) -> anyhow::Result<()> {
    let f = |env: &RuleEnv, e: u32, k: usize| env.field_float(e, k);
    // With autoswitch, a player on his best weapon goes to a better one.
    if and(f(env, player, CLIENT_FLAGS)?, 16.0) {
        let current = f(env, player, SWITCHWEAPON)?;
        if current == f32::from_bits(env.call(F_WEAPON_BEST, &[ent(player)])?[0]) {
            *switch = true;
        }
    }
    let sw = env.field(player, SWITCHWEAPON)?;
    let e = env.call(F_WEAPON_INFO, &[[sw, 0, 0]])?[0];
    if !(and(f(env, player, WEAPONS)?, f(env, e, WEAPONS)?) || and(f(env, player, WEAPONS_EXTRA)?, f(env, e, WEAPONS_EXTRA)?)) {
        *switch = true;
    }
    let mut weapons_full = false;
    let mut akimbo_picked = false;
    if env.global_true(G_WEAPONS_MAX) && and(f(env, item, FLAGS)?, FLAG_WEAPON as f32) {
        let mut count = 0.0f32;
        let mut e = env.global(G_WEAPON_INFO_CHAIN);
        while Vm::truth(e) {
            if env.field_true(e, WEAPON)? && (and(f(env, player, WEAPONS)?, f(env, e, WEAPONS)?) || and(f(env, player, WEAPONS_EXTRA)?, f(env, e, WEAPONS_EXTRA)?)) {
                if and(f(env, item, WEAPONS)?, f(env, e, WEAPONS)?) || and(f(env, item, WEAPONS_EXTRA)?, f(env, e, WEAPONS_EXTRA)?) {
                    let (weapon, netname) = (env.field(e, WEAPON)?, env.field(e, NETNAME)?);
                    if t(f32::from_bits(env.call(F_AKIMBO_WEAPON_GIVE, &[ent(player), [weapon, 0, 0], [netname, 0, 0]])?[0])) {
                        akimbo_picked = true;
                        *pickedup = true;
                    }
                }
                if !weapons_full {
                    count += 1.0;
                    if count >= env.global_float(G_WEAPONS_MAX) && !akimbo_picked {
                        let max_weapons = env.global(G_WEAPONS_MAX);
                        let n = env.call(F_FTOS, &[[max_weapons, 0, 0]])?;
                        let (text, empty) = (env.string(S_CARRY_ONLY), env.string(S_EMPTY));
                        env.call(F_PRINT_TO_SPEC, &[ent(player), arg(PRINT_CENTER), text, [n[0], 0, 0], empty, empty])?;
                        weapons_full = true;
                    }
                }
            }
            e = next_info(env, e)?;
        }
        if weapons_full && !akimbo_picked {
            *skip = true;
            return Ok(());
        }
    }
    // Ammunition and fuel.
    if env.field_true(item, SPAWNSHIELDTIME)? && env.global_true(G_USE_AMMUNITION) {
        for (k, g_max) in AMMO.into_iter().zip(G_AMMO_MAX) {
            if !env.field_true(item, k)? {
                continue;
            }
            let has = f(env, player, k)?;
            if !(has < max(&[env.global_float(g_max), f(env, item, k)?])) {
                continue;
            }
            let factor = f32::from_bits(env.call(F_GIVE_FACTOR, &[ent(player), arg(1.0)])?[0]);
            let mut amount = factor * f(env, item, k)?;
            if amount < 0.0 && !env.global_true(G_NEGATIVE_IS_INFINITE) {
                amount = 0.0;
            }
            let me = env.global(G_SELF);
            let limited = and(f(env, item, FLAGS)?, FLAG_WEAPON as f32)
                && env.global_true(G_WEAPON_AMMO_LIMIT)
                && (and(f(env, player, WEAPONS)?, f(env, me, WEAPONS)?) || and(f(env, player, WEAPONS_EXTRA)?, f(env, me, WEAPONS_EXTRA)?));
            if limited {
                if f(env, player, k)? < amount {
                    env.set_field_float(player, k, max(&[0.0, amount]))?;
                    *pickedup = true;
                }
            } else {
                let sum = f(env, player, k)? + amount;
                let v = min(&[sum, max(&[env.global_float(g_max), f(env, item, k)?])]);
                env.set_field_float(player, k, v)?;
                if f(env, player, k)? < 0.0 && env.global_true(G_NEGATIVE_IS_INFINITE) {
                    env.set_field_float(player, k, AMMO_INFINITE)?;
                }
                *pickedup = true;
            }
        }
        if env.field_true(item, AMMO_FUEL)? && f(env, player, AMMO_FUEL)? < env.global_float(G_FUEL_MAX) {
            *pickedup = true;
            let v = min(&[f(env, player, AMMO_FUEL)? + f(env, item, AMMO_FUEL)?, env.global_float(G_FUEL_MAX)]);
            env.set_field_float(player, AMMO_FUEL, v)?;
            let v = max(&[f(env, player, PAUSEROTFUEL_FINISHED)?, env.global_float(G_TIME) + env.global_float(G_PAUSE_FUEL_ROT)]);
            env.set_field_float(player, PAUSEROTFUEL_FINISHED, v)?;
        }
    }
    // Weapons: new ones given, held ones taken as akimbo.
    if and(f(env, item, FLAGS)?, FLAG_WEAPON as f32) && !weapons_full {
        let mut e = env.global(G_WEAPON_INFO_CHAIN);
        while Vm::truth(e) {
            if env.field_true(e, WEAPON)? && (and(f(env, item, WEAPONS)?, f(env, e, WEAPONS)?) || and(f(env, item, WEAPONS_EXTRA)?, f(env, e, WEAPONS_EXTRA)?)) {
                let (weapon, netname) = (env.field(e, WEAPON)?, env.field(item, NETNAME)?);
                if !and(f(env, player, WEAPONS)?, f(env, e, WEAPONS)?) && !and(f(env, player, WEAPONS_EXTRA)?, f(env, e, WEAPONS_EXTRA)?) {
                    *pickedup = true;
                    env.call(F_WEAPON_GIVE, &[ent(player), [weapon, 0, 0], [netname, 0, 0]])?;
                } else if t(f32::from_bits(env.call(F_AKIMBO_WEAPON_GIVE, &[ent(player), [weapon, 0, 0], [netname, 0, 0]])?[0])) {
                    *pickedup = true;
                }
            }
            e = next_info(env, e)?;
        }
    }
    // Items ([`ITEM_PICKUPS`]) the player lacks.
    let items = f(env, item, ITEMS)?;
    let it = bitand(items - bitand(items, f(env, player, ITEMS)? as i32), ITEM_PICKUPS);
    if t(it) {
        *pickedup = true;
        let v = bitor(f(env, player, ITEMS)?, it as i32);
        env.set_field_float(player, ITEMS, v)?;
        you_got(env, item, player)?;
    }
    if env.field_true(item, SPAWNSHIELDTIME)? {
        for k in POWERUPS {
            let field = env.field_ofs(k);
            if t(f32::from_bits(env.call(F_POWERUP_GIVE_TO, &[ent(item), ent(player), [field, 0, 0]])?[0])) {
                *pickedup = true;
            }
        }
        if env.global_true(G_RM_ACTIVE) {
            // RocketMinsta heals.
            if env.field_true(item, HEALTH)? || env.field_true(item, ARMORVALUE)? {
                let factor = f32::from_bits(env.call(F_GIVE_FACTOR, &[ent(player), arg(1.0)])?[0]);
                let (health, armor) = (f(env, item, HEALTH)? * factor, f(env, item, ARMORVALUE)? * factor);
                let (hlimit, alimit) = (env.field(item, MAX_HEALTH)?, env.field(item, MAX_ARMORVALUE)?);
                let pause_health = if env.field_true(item, HEALTH)? { env.global(G_PAUSE_HEALTH_ROT) } else { 0.0f32.to_bits() };
                let pause_armor = if env.field_true(item, ARMORVALUE)? { env.global(G_PAUSE_ARMOR_ROT) } else { 0.0f32.to_bits() };
                let death = env.global(G_DEATH_RM_ITEM);
                env.call(
                    F_RM_HEAL,
                    &[ent(player), ent(item), ent(player), arg(health), arg(armor), [hlimit, 0, 0], [alimit, 0, 0], [death, 0, 0], [pause_health, 0, 0], [pause_armor, 0, 0], [0; 3], [0; 3]],
                )?;
                *pickedup = true;
            }
        } else {
            for (k, limit, pause, g_pause) in [(HEALTH, MAX_HEALTH, PAUSEROTHEALTH_FINISHED, G_PAUSE_HEALTH_ROT), (ARMORVALUE, MAX_ARMORVALUE, PAUSEROTARMOR_FINISHED, G_PAUSE_ARMOR_ROT)] {
                if env.field_true(item, k)? && f(env, player, k)? < f(env, item, limit)? {
                    *pickedup = true;
                    let (has, given) = (f(env, player, k)?, f(env, item, k)?);
                    let factor = f32::from_bits(env.call(F_GIVE_FACTOR, &[ent(player), arg(1.0)])?[0]);
                    let v = min(&[has + given * factor, f(env, item, limit)?]);
                    env.set_field_float(player, k, v)?;
                    let v = max(&[f(env, player, pause)?, env.global_float(G_TIME) + env.global_float(g_pause)]);
                    env.set_field_float(player, pause, v)?;
                }
            }
        }
    }
    Ok(())
}

/// `item_touch` (`server/item.qc`): an item touched. One in a no-drop
/// brush or on a no-impact surface is removed (or, with a target name,
/// made untouchable); a living player other than its owner gets what
/// it gives, then it is removed if dropped, or else respawns later (one
/// of its team chosen at random) unless weapon stay keeps it.
/// `sv_rust_items`.
pub(super) const ITEM_TOUCH: Rule = Rule {
    function: "item_touch",
    cvar: "sv_rust_items",
    code: 0x33a4b854a0bc0440,
    parms: &[],
    returns: 1,
    fields: &["targetname", "solid", "touch", "classname", "deadflag", "owner", "origin", "spawnshieldtime", "flags", "team", "existsonlyfor", "cnt"],
    globals: &[
        "item_touch_picked",
        "trace_fraction",
        "trace_dpstartcontents",
        "trace_dphitcontents",
        "sv_gameplayfix_item_ignore_nodrop",
        "trace_dphitq3surfaceflags",
        "Q3SURFACEFLAG_NOIMPACT",
        "sv_gameplayfix_item_ignore_noimpact",
        "self",
        "other",
        "g_weapon_stay",
        "random_selection_chosen_ent",
    ],
    calls: &["remove", "item_give_to", "particleeffectnum", "pointparticles", "vm_substring", "random_selection_init", "findfloat", "item_show", "random_selection_add", "item_schedule_respawn"],
    strings: &["item_pickup"],
    run: RuleRun::Acts(item_touch),
};

/// `void(void)`.
fn item_touch(env: &mut RuleEnv, _: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    // Fields.
    const TARGETNAME: usize = 0;
    const SOLID: usize = 1;
    const TOUCH: usize = 2;
    const CLASSNAME: usize = 3;
    const DEADFLAG: usize = 4;
    const OWNER: usize = 5;
    const ORIGIN: usize = 6;
    const SPAWNSHIELDTIME: usize = 7;
    const FLAGS: usize = 8;
    const TEAM: usize = 9;
    const EXISTSONLYFOR: usize = 10;
    const CNT: usize = 11;
    // Globals.
    const G_PICKED: usize = 0;
    const G_TRACE_FRACTION: usize = 1;
    const G_STARTCONTENTS: usize = 2;
    const G_HITCONTENTS: usize = 3;
    const G_IGNORE_NODROP: usize = 4;
    const G_Q3FLAGS: usize = 5;
    const G_NOIMPACT: usize = 6;
    const G_IGNORE_NOIMPACT: usize = 7;
    const G_SELF: usize = 8;
    const G_OTHER: usize = 9;
    const G_WEAPON_STAY: usize = 10;
    const G_CHOSEN: usize = 11;
    // Functions.
    const F_REMOVE: usize = 0;
    const F_ITEM_GIVE_TO: usize = 1;
    const F_PARTICLEEFFECTNUM: usize = 2;
    const F_POINTPARTICLES: usize = 3;
    const F_SUBSTRING: usize = 4;
    const F_SELECTION_INIT: usize = 5;
    const F_FINDFLOAT: usize = 6;
    const F_ITEM_SHOW: usize = 7;
    const F_SELECTION_ADD: usize = 8;
    const F_SCHEDULE_RESPAWN: usize = 9;
    // Strings.
    const S_ITEM_PICKUP: usize = 0;
    let me = |env: &RuleEnv| env.global(G_SELF);
    let done = |env: &RuleEnv| Ok(Some([env.vm.globals[0]; 3]));
    env.set_global_float(G_PICKED, 0.0);
    let contents = bitor(env.global_float(G_STARTCONTENTS), env.global_float(G_HITCONTENTS) as i32);
    let nodrop = and(contents, DPCONTENTS_NODROP as f32) && !env.global_true(G_IGNORE_NODROP);
    let noimpact = || and(env.global_float(G_Q3FLAGS), env.global_float(G_NOIMPACT)) && !env.global_true(G_IGNORE_NOIMPACT);
    if env.global_float(G_TRACE_FRACTION) < 1.0 && (nodrop || noimpact()) {
        if env.field_is(me(env), TARGETNAME, b"")? {
            env.call(F_REMOVE, &[ent(me(env))])?;
            return done(env);
        }
        env.set_field_float(me(env), SOLID, SOLID_NOT)?;
        env.set_field(me(env), TOUCH, 0)?;
    }
    let other = env.global(G_OTHER);
    if !env.field_is(other, CLASSNAME, b"player")? || env.field_true(other, DEADFLAG)? || env.field_float(me(env), SOLID)? != SOLID_TRIGGER || env.field(me(env), OWNER)? == other {
        return done(env);
    }
    let other = env.global(G_OTHER);
    if !Vm::truth(env.call(F_ITEM_GIVE_TO, &[ent(me(env)), ent(other)])?[0]) {
        return done(env);
    }
    env.set_global_float(G_PICKED, 1.0);
    let effect = env.call(F_PARTICLEEFFECTNUM, &[env.string(S_ITEM_PICKUP)])?;
    let origin = env.field_vector(me(env), ORIGIN)?;
    env.call(F_POINTPARTICLES, &[effect, origin, [0; 3], arg(1.0)])?;
    let classname = env.field(me(env), CLASSNAME)?;
    if dropped(env, F_SUBSTRING, classname)? {
        env.call(F_REMOVE, &[ent(me(env))])?;
        return done(env);
    }
    if !env.field_true(me(env), SPAWNSHIELDTIME)? {
        return done(env);
    }
    let flags = env.field_float(me(env), FLAGS)?;
    if and(flags, FLAG_WEAPON as f32) && !and(env.field_float(me(env), FLAGS)?, FLAG_NO_WEAPON_STAY as f32) && env.global_true(G_WEAPON_STAY) {
        return done(env);
    }
    let chosen = if env.field_true(me(env), TEAM)? {
        env.call(F_SELECTION_INIT, &[])?;
        let mut head = 0u32;
        loop {
            let team = env.field(me(env), TEAM)?;
            let team_field = env.field_ofs(TEAM);
            head = env.call(F_FINDFLOAT, &[ent(head), [team_field, 0, 0], [team, 0, 0]])?[0];
            if !Vm::truth(head) {
                break;
            }
            if env.field(head, EXISTSONLYFOR)? == env.field(me(env), EXISTSONLYFOR)? && and(env.field_float(head, FLAGS)?, FLAG_ITEM as f32) {
                env.call(F_ITEM_SHOW, &[ent(head), arg(-1.0)])?;
                let cnt = env.field(head, CNT)?;
                env.call(F_SELECTION_ADD, &[ent(head), arg(0.0), [0; 3], [cnt, 0, 0], arg(0.0)])?;
            }
        }
        env.global(G_CHOSEN)
    } else {
        me(env)
    };
    env.call(F_SCHEDULE_RESPAWN, &[ent(chosen)])?;
    done(env)
}

/// `ITEM_RESPAWN_TICKS`: seconds of countdown before a powerup comes
/// back.
const ITEM_RESPAWN_TICKS: f32 = 10.0;
/// `FLAG_POWERUP` in `flags`.
const FLAG_POWERUP: i32 = 16384;

/// `item_show` (`server/item.qc`): item `e` shown (`mode` above 0: its
/// model, touchable), hidden (below 0: no model, fully transparent),
/// or waiting to respawn (0: a ghost at `g_ghost_items` alpha when
/// set, else no model); never shielded from spawning on; powerups
/// (`strength_finished` or `invincible_finished` set) glowing, and every
/// item bright with `g_fullbrightitems`; then linked again (`setorigin`).
pub(super) const ITEM_SHOW: Rule = Rule {
    function: "item_show",
    cvar: "sv_rust_item_respawn",
    code: 0x96ffe1c03ef6f14b,
    parms: &[1, 1],
    returns: 0,
    fields: &["effects", "model", "mdl", "solid", "alpha", "spawnshieldtime", "strength_finished", "invincible_finished", "origin"],
    globals: &["g_ghost_items", "g_fullbrightitems"],
    calls: &["setorigin"],
    strings: &[],
    run: RuleRun::Acts(item_show),
};

/// `void(entity e, float mode)`.
fn item_show(env: &mut RuleEnv, args: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    const EFFECTS: usize = 0;
    const MODEL: usize = 1;
    const MDL: usize = 2;
    const SOLID: usize = 3;
    const ALPHA: usize = 4;
    const SPAWNSHIELDTIME: usize = 5;
    const STRENGTH_FINISHED: usize = 6;
    const INVINCIBLE_FINISHED: usize = 7;
    const ORIGIN: usize = 8;
    const G_GHOST_ITEMS: usize = 0;
    const G_FULLBRIGHTITEMS: usize = 1;
    const F_SETORIGIN: usize = 0;
    /// The effects an item's show sets again: `VM_EF_ADDITIVE |
    /// VM_EF_FULLBRIGHT | VM_EF_STARDUST`.
    const SHOWN: i32 = 2592;
    /// A powerup's glow: `VM_EF_ADDITIVE | VM_EF_FULLBRIGHT`.
    const GLOW: i32 = 544;
    /// `VM_EF_FULLBRIGHT`.
    const FULLBRIGHT: i32 = 512;
    /// `VM_SOLID_NOT`, `VM_SOLID_TRIGGER`.
    const SOLID_NOT: f32 = 0.0;
    const SOLID_TRIGGER: f32 = 1.0;
    let (e, mode) = (args[0][0], f32::from_bits(args[1][0]));
    let effects = bitand(env.field_float(e, EFFECTS)?, !SHOWN);
    env.set_field_float(e, EFFECTS, effects)?;
    let mdl = env.field(e, MDL)?;
    // (model, solid, alpha): the null string is 0.
    let (model, solid, alpha) = if mode > 0.0 {
        (mdl, SOLID_TRIGGER, 0)
    } else if mode < 0.0 {
        (0, SOLID_NOT, (-1.0f32).to_bits())
    } else if env.global_true(G_GHOST_ITEMS) {
        (mdl, SOLID_NOT, env.global(G_GHOST_ITEMS))
    } else {
        (0, SOLID_NOT, 0)
    };
    env.set_field(e, MODEL, model)?;
    env.set_field_float(e, SOLID, solid)?;
    env.set_field(e, ALPHA, alpha)?;
    env.set_field_float(e, SPAWNSHIELDTIME, 1.0)?;
    if env.field_true(e, STRENGTH_FINISHED)? || env.field_true(e, INVINCIBLE_FINISHED)? {
        let effects = bitor(env.field_float(e, EFFECTS)?, GLOW);
        env.set_field_float(e, EFFECTS, effects)?;
    }
    if env.global_true(G_FULLBRIGHTITEMS) {
        let effects = bitor(env.field_float(e, EFFECTS)?, FULLBRIGHT);
        env.set_field_float(e, EFFECTS, effects)?;
    }
    let origin = env.field_vector(e, ORIGIN)?;
    env.call(F_SETORIGIN, &[ent(e), origin])?;
    Ok(Some([env.vm.globals[0]; 3]))
}

/// `item_respawn` (`server/item.qc`): item `self` back (`item_show`
/// 1), with strength's, the shield's or every other item's respawn
/// sound, linked again and its respawn particles at its middle.
pub(super) const ITEM_RESPAWN: Rule = Rule {
    function: "item_respawn",
    cvar: "sv_rust_item_respawn",
    code: 0x92ff251ac0a63b3b,
    parms: &[],
    returns: 0,
    fields: &["items", "origin", "mins", "maxs"],
    globals: &["self"],
    calls: &["item_show", "vm_sound", "setorigin", "particleeffectnum", "pointparticles"],
    strings: &["misc/strength_respawn.wav", "misc/shield_respawn.wav", "misc/itemrespawn.wav", "item_respawn"],
    run: RuleRun::Acts(item_respawn),
};

/// `void(void)`.
fn item_respawn(env: &mut RuleEnv, _: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    const ITEMS: usize = 0;
    const ORIGIN: usize = 1;
    const MINS: usize = 2;
    const MAXS: usize = 3;
    const G_SELF: usize = 0;
    const F_SHOW: usize = 0;
    const F_SOUND: usize = 1;
    const F_SETORIGIN: usize = 2;
    const F_EFFECTNUM: usize = 3;
    const F_POINTPARTICLES: usize = 4;
    const S_STRENGTH: usize = 0;
    const S_SHIELD: usize = 1;
    const S_ITEM: usize = 2;
    const S_PARTICLES: usize = 3;
    /// `CHAN_TRIGGER`; `ITEM_STRENGTH`, `ITEM_INVINCIBLE`.
    const CHAN_TRIGGER: f32 = 3.0;
    const STRENGTH: f32 = 4194304.0;
    const INVINCIBLE: f32 = 16384.0;
    let me = env.global(G_SELF);
    env.call(F_SHOW, &[ent(me), arg(1.0)])?;
    let me = env.global(G_SELF);
    let items = env.field_float(me, ITEMS)?;
    let sound = env.string(if items == STRENGTH {
        S_STRENGTH
    } else if items == INVINCIBLE {
        S_SHIELD
    } else {
        S_ITEM
    });
    env.call(F_SOUND, &[ent(me), arg(CHAN_TRIGGER), sound, arg(VOL_BASE), arg(ATTN_NORM)])?;
    let me = env.global(G_SELF);
    let origin = env.field_vector(me, ORIGIN)?;
    env.call(F_SETORIGIN, &[ent(me), origin])?;
    let name = env.string(S_PARTICLES);
    let effect = env.call(F_EFFECTNUM, &[name])?;
    let me = env.global(G_SELF);
    let (o, mins, maxs) = (env.field_vec(me, ORIGIN)?, env.field_vec(me, MINS)?, env.field_vec(me, MAXS)?);
    let middle = std::array::from_fn(|k| o[k] + 0.5 * (mins[k] + maxs[k]));
    env.call(F_POINTPARTICLES, &[[effect[0], 0, 0], middle.map(f32::to_bits), [0; 3], arg(1.0)])?;
    Ok(Some([env.vm.globals[0]; 3]))
}

/// `item_schedule_respawn_in` (`server/item.qc`): item `e` respawns in
/// `t` seconds: a powerup due in 10 or more counts the last 10 down
/// (`item_respawn_countdown`, from `count` 0), the others just respawn
/// (`item_respawn`).
pub(super) const ITEM_SCHEDULE_RESPAWN_IN: Rule = Rule {
    function: "item_schedule_respawn_in",
    cvar: "sv_rust_item_respawn",
    code: 0x70703f914bd1d43b,
    parms: &[1, 1],
    returns: 0,
    fields: &["flags", "think", "nextthink", "count"],
    globals: &["time"],
    calls: &["max", "item_respawn_countdown", "item_respawn"],
    strings: &[],
    run: RuleRun::Acts(item_schedule_respawn_in),
};

/// `void(entity e, float t)`.
fn item_schedule_respawn_in(env: &mut RuleEnv, args: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    const FLAGS: usize = 0;
    const THINK: usize = 1;
    const NEXTTHINK: usize = 2;
    const COUNT: usize = 3;
    const G_TIME: usize = 0;
    const F_MAX: usize = 0;
    const F_COUNTDOWN: usize = 1;
    const F_RESPAWN: usize = 2;
    let (e, t) = (args[0][0], f32::from_bits(args[1][0]));
    if bitand(env.field_float(e, FLAGS)?, FLAG_POWERUP) != 0.0 && t >= ITEM_RESPAWN_TICKS {
        let countdown = env.function(F_COUNTDOWN);
        env.set_field(e, THINK, countdown)?;
        let wait = f32::from_bits(env.call(F_MAX, &[arg(0.0), arg(t - ITEM_RESPAWN_TICKS)])?[0]);
        env.set_field_float(e, NEXTTHINK, env.global_float(G_TIME) + wait)?;
        env.set_field_float(e, COUNT, 0.0)?;
    } else {
        let respawn = env.function(F_RESPAWN);
        env.set_field(e, THINK, respawn)?;
        env.set_field_float(e, NEXTTHINK, env.global_float(G_TIME) + t)?;
    }
    Ok(Some([env.vm.globals[0]; 3]))
}

/// `ITEM_RESPAWNTIME(e)`: `e.respawntime + random_2() *
/// e.respawntimejitter`, the time read before the random draw.
fn respawn_time(env: &mut RuleEnv, e: u32, (respawntime, jitter): (usize, usize), f_random: usize) -> anyhow::Result<f32> {
    let t = env.field_float(e, respawntime)?;
    let r = f32::from_bits(env.call(f_random, &[])?[0]);
    Ok(t + r * env.field_float(e, jitter)?)
}

/// `item_schedule_respawn` (`server/item.qc`): item `e`, taken, never
/// comes back with a negative `respawntime` (hidden), at once with none
/// (shown), else waits hidden (`item_show` 0) its respawn time plus
/// jitter (`item_schedule_respawn_in`).
pub(super) const ITEM_SCHEDULE_RESPAWN: Rule = Rule {
    function: "item_schedule_respawn",
    cvar: "sv_rust_item_respawn",
    code: 0xba5368344bdd831e,
    parms: &[1],
    returns: 0,
    fields: &["respawntime", "respawntimejitter"],
    globals: &[],
    calls: &["item_show", "random_2", "item_schedule_respawn_in"],
    strings: &[],
    run: RuleRun::Acts(item_schedule_respawn),
};

/// `void(entity e)`.
fn item_schedule_respawn(env: &mut RuleEnv, args: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    const RESPAWNTIME: usize = 0;
    const JITTER: usize = 1;
    const F_SHOW: usize = 0;
    const F_RANDOM: usize = 1;
    const F_IN: usize = 2;
    let e = args[0][0];
    let respawntime = env.field_float(e, RESPAWNTIME)?;
    if respawntime < 0.0 {
        env.call(F_SHOW, &[ent(e), arg(-1.0)])?;
    } else if respawntime == 0.0 {
        env.call(F_SHOW, &[ent(e), arg(1.0)])?;
    } else {
        env.call(F_SHOW, &[ent(e), arg(0.0)])?;
        let t = respawn_time(env, e, (RESPAWNTIME, JITTER), F_RANDOM)?;
        env.call(F_IN, &[ent(e), arg(t)])?;
    }
    Ok(Some([env.vm.globals[0]; 3]))
}

/// `item_schedule_initial_respawn` (`server/item.qc`): a powerup first
/// appears its respawn time (plus jitter) after the match starts
/// (`map_starttime`), hidden until then.
pub(super) const ITEM_SCHEDULE_INITIAL_RESPAWN: Rule = Rule {
    function: "item_schedule_initial_respawn",
    cvar: "sv_rust_item_respawn",
    code: 0x64d9f527caf988fb,
    parms: &[1],
    returns: 0,
    fields: &["respawntime", "respawntimejitter"],
    globals: &["map_starttime", "time"],
    calls: &["item_show", "max", "random_2", "item_schedule_respawn_in"],
    strings: &[],
    run: RuleRun::Acts(item_schedule_initial_respawn),
};

/// `void(entity e)`.
fn item_schedule_initial_respawn(env: &mut RuleEnv, args: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    const RESPAWNTIME: usize = 0;
    const JITTER: usize = 1;
    const G_MAP_STARTTIME: usize = 0;
    const G_TIME: usize = 1;
    const F_SHOW: usize = 0;
    const F_MAX: usize = 1;
    const F_RANDOM: usize = 2;
    const F_IN: usize = 3;
    let e = args[0][0];
    env.call(F_SHOW, &[ent(e), arg(0.0)])?;
    let start = env.global_float(G_MAP_STARTTIME) - env.global_float(G_TIME);
    let wait = f32::from_bits(env.call(F_MAX, &[arg(0.0), arg(start)])?[0]);
    let t = respawn_time(env, e, (RESPAWNTIME, JITTER), F_RANDOM)?;
    env.call(F_IN, &[ent(e), arg(wait + t)])?;
    Ok(Some([env.vm.globals[0]; 3]))
}

/// `item_reset` (`server/item.qc`): at a match's reset, item `self`'s
/// waypoint goes (`marker_Kill`); it shows as its team and state say
/// (a team's: hidden when its `state` is set, else shown; the others:
/// shown unless `state`), back at its place (where it lies for a still
/// item, its `spawnorigin` for the others), no think; a powerup waits
/// its first respawn (`item_schedule_initial_respawn`) unless each
/// player has their own items (`entity_per_player_entities`).
pub(super) const ITEM_RESET: Rule = Rule {
    function: "item_reset",
    cvar: "sv_rust_item_respawn",
    code: 0x250e5d4919dbe4c4,
    parms: &[],
    returns: 0,
    fields: &["waypointsprite_attached", "team", "state", "movetype", "origin", "spawnorigin", "think", "nextthink", "flags"],
    globals: &["self", "entity_per_player_entities"],
    calls: &["marker_Kill", "item_show", "setorigin", "item_schedule_initial_respawn", "stdproc_nothing"],
    strings: &[],
    run: RuleRun::Acts(item_reset),
};

/// `void(void)`.
fn item_reset(env: &mut RuleEnv, _: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    const SPRITE: usize = 0;
    const TEAM: usize = 1;
    const STATE: usize = 2;
    const MOVETYPE: usize = 3;
    const ORIGIN: usize = 4;
    const SPAWNORIGIN: usize = 5;
    const THINK: usize = 6;
    const NEXTTHINK: usize = 7;
    const FLAGS: usize = 8;
    const G_SELF: usize = 0;
    const G_PER_PLAYER: usize = 1;
    const F_KILL: usize = 0;
    const F_SHOW: usize = 1;
    const F_SETORIGIN: usize = 2;
    const F_INITIAL: usize = 3;
    const F_NOTHING: usize = 4;
    /// `VM_MOVETYPE_NONE`.
    const MOVETYPE_NONE: f32 = 0.0;
    let me = env.global(G_SELF);
    let sprite = env.field(me, SPRITE)?;
    if Vm::truth(sprite) {
        env.call(F_KILL, &[ent(sprite)])?;
    }
    let me = env.global(G_SELF);
    let mode = if env.field_true(me, TEAM)? {
        if env.field_true(me, STATE)? { -1.0 } else { 1.0 }
    } else if env.field_true(me, STATE)? {
        0.0
    } else {
        1.0
    };
    env.call(F_SHOW, &[ent(me), arg(mode)])?;
    let me = env.global(G_SELF);
    let place = if env.field_float(me, MOVETYPE)? == MOVETYPE_NONE { ORIGIN } else { SPAWNORIGIN };
    let to = env.field_vector(me, place)?;
    env.call(F_SETORIGIN, &[ent(me), to])?;
    let me = env.global(G_SELF);
    let nothing = env.function(F_NOTHING);
    env.set_field(me, THINK, nothing)?;
    env.set_field_float(me, NEXTTHINK, 0.0)?;
    if bitand(env.field_float(me, FLAGS)?, FLAG_POWERUP) != 0.0 && !env.global_true(G_PER_PLAYER) {
        env.call(F_INITIAL, &[ent(me)])?;
    }
    Ok(Some([env.vm.globals[0]; 3]))
}

/// `float(void) item_customize` (`server/item.qc`), an item (`self`)
/// as a client (`other`) sees it: its simple model
/// (`modelindex_lod1`) for a client asking for simple items
/// (`CLIENT_FLAG_SIMPLEITEMS`), else its full one. Returns `TRUE`.
/// Switched by `sv_rust_item_customize`, with the next one.
pub(super) const ITEM_CUSTOMIZE: Rule = Rule {
    function: "item_customize",
    cvar: "sv_rust_item_customize",
    code: 0x6396d86a50904ad3,
    parms: &[],
    returns: 1,
    fields: &["client_flags", "modelindex", "modelindex_lod1", "modelindex_lod0"],
    globals: &["self", "other"],
    calls: &[],
    strings: &[],
    run: RuleRun::Acts(item_customize),
};

fn item_customize(env: &mut RuleEnv, _: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    const CLIENT_FLAGS: usize = 0;
    const MODELINDEX: usize = 1;
    const LOD1: usize = 2;
    const LOD0: usize = 3;
    const G_SELF: usize = 0;
    const G_OTHER: usize = 1;
    /// `CLIENT_FLAG_SIMPLEITEMS`.
    const SIMPLEITEMS: i32 = 8;
    let (me, other) = (env.global(G_SELF), env.global(G_OTHER));
    let simple = Vm::truth(bitand(env.field_float(other, CLIENT_FLAGS)?, SIMPLEITEMS).to_bits());
    let model = env.field(me, if simple { LOD1 } else { LOD0 })?;
    env.set_field(me, MODELINDEX, model)?;
    Ok(Some(arg(1.0)))
}

/// `float(void) item_glow_customize`, a powerup (`self`) as a client
/// (`other`) sees it: glowing in its colour (`colormod`) but for the
/// clients older than Nexuiz's (`clientversion` below
/// `CLIENT_VERSION_NEXUIZ`, 2), then its model as `item_customize`
/// picks it when it has two. Returns `TRUE`.
pub(super) const ITEM_GLOW_CUSTOMIZE: Rule = Rule {
    function: "item_glow_customize",
    cvar: "sv_rust_item_customize",
    code: 0xc914d69a58170a9a,
    parms: &[],
    returns: 1,
    fields: &["scorekeeper", "clientversion", "glowmod", "colormod", "modelindex_lod0", "modelindex_lod1"],
    globals: &["self", "other"],
    calls: &["item_customize"],
    strings: &[],
    run: RuleRun::Acts(item_glow_customize),
};

fn item_glow_customize(env: &mut RuleEnv, _: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    const SCOREKEEPER: usize = 0;
    const CLIENTVERSION: usize = 1;
    const GLOWMOD: usize = 2;
    const COLORMOD: usize = 3;
    const LOD0: usize = 4;
    const LOD1: usize = 5;
    const G_SELF: usize = 0;
    const G_OTHER: usize = 1;
    const F_CUSTOMIZE: usize = 0;
    /// `CLIENT_VERSION_NEXUIZ`.
    const CLIENT_VERSION_NEXUIZ: f32 = 2.0;
    let (me, other) = (env.global(G_SELF), env.global(G_OTHER));
    let keeper = env.field(other, SCOREKEEPER)?;
    let glow = if env.field_float(keeper, CLIENTVERSION)? < CLIENT_VERSION_NEXUIZ { [0.0; 3] } else { env.field_vec(me, COLORMOD)? };
    env.set_field_vec(me, GLOWMOD, glow)?;
    if env.field_float(me, LOD0)? != env.field_float(me, LOD1)? {
        env.call(F_CUSTOMIZE, &[])?;
    }
    Ok(Some(arg(1.0)))
}

/// `void(string _model, string defmodel, string snd) item_precache`:
/// an item's model, its default model when another, and its sound,
/// loaded once; the empty names skipped. Switched by
/// `sv_rust_item_precache`.
pub(super) const ITEM_PRECACHE: Rule = Rule {
    function: "item_precache",
    cvar: "sv_rust_item_precache",
    code: 0xe761afa0926faaf4,
    parms: &[1, 1, 1],
    returns: 0,
    fields: &[],
    globals: &[],
    calls: &["precache_model", "precache_sound"],
    strings: &[""],
    run: RuleRun::Acts(item_precache),
};

fn item_precache(env: &mut RuleEnv, args: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    const F_MODEL: usize = 0;
    const F_SOUND: usize = 1;
    const S_EMPTY: usize = 0;
    let (model, defmodel, snd) = (args[0][0], args[1][0], args[2][0]);
    let text = |env: &RuleEnv, s: u32| env.vm.string(s as i32).to_vec();
    let empty = text(env, env.string(S_EMPTY)[0]);
    if text(env, model) != empty {
        env.call(F_MODEL, &[[model, 0, 0]])?;
    }
    if text(env, defmodel) != text(env, model) {
        env.call(F_MODEL, &[[defmodel, 0, 0]])?;
    }
    if text(env, snd) != empty {
        env.call(F_SOUND, &[[snd, 0, 0]])?;
    }
    Ok(Some([env.vm.globals[0]; 3]))
}

/// `void(void) item_find_team`, once the items are spawned: each team
/// of items (the hidden ones, `VM_EF_NODRAW`, sharing a `team` and an
/// `existsonlyfor`) shows one of them, picked at random weighted by
/// their `cnt` (`random_selection_add`); the others stay hidden
/// (`state 1`). A powerup picked first respawns later
/// (`item_schedule_initial_respawn`), but with per player entities.
/// The thinker (`item_team_linker`) then goes. Switched by
/// `sv_rust_item_team`.
pub(super) const ITEM_FIND_TEAM: Rule = Rule {
    function: "item_find_team",
    cvar: "sv_rust_item_team",
    code: 0xf0a71a48c91675ef,
    parms: &[],
    returns: 0,
    fields: &["flags", "effects", "team", "existsonlyfor", "cnt", "state"],
    globals: &["random_selection_chosen_ent", "entity_per_player_entities", "item_team_linker"],
    calls: &["findflags", "random_selection_init", "random_selection_add", "item_show", "item_schedule_initial_respawn", "remove"],
    strings: &[],
    run: RuleRun::Acts(item_find_team),
};

fn item_find_team(env: &mut RuleEnv, _: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    const FLAGS: usize = 0;
    const EFFECTS: usize = 1;
    const TEAM: usize = 2;
    const EXISTSONLYFOR: usize = 3;
    const CNT: usize = 4;
    const STATE: usize = 5;
    const G_CHOSEN: usize = 0;
    const G_PER_PLAYER: usize = 1;
    const G_LINKER: usize = 2;
    const F_FINDFLAGS: usize = 0;
    const F_INIT: usize = 1;
    const F_ADD: usize = 2;
    const F_SHOW: usize = 3;
    const F_INITIAL_RESPAWN: usize = 4;
    const F_REMOVE: usize = 5;
    /// `FLAG_ITEM`, `FLAG_POWERUP`, `VM_EF_NODRAW`.
    const FLAG_ITEM: f32 = 256.0;
    const FLAG_POWERUP: i32 = 16384;
    const EF_NODRAW: i32 = 16;
    let flags = [env.field_ofs(FLAGS), 0, 0];
    let next = |env: &mut RuleEnv, e: u32| -> anyhow::Result<u32> { Ok(env.call(F_FINDFLAGS, &[ent(e), flags, arg(FLAG_ITEM)])?[0]) };
    let truth = |x: f32| Vm::truth(x.to_bits());
    let mut e = next(env, 0)?;
    while Vm::truth(e) {
        if truth(bitand(env.field_float(e, EFFECTS)?, EF_NODRAW)) && env.field_true(e, TEAM)? {
            env.call(F_INIT, &[])?;
            let mut e2 = e;
            while Vm::truth(e2) {
                if env.field_float(e2, TEAM)? == env.field_float(e, TEAM)? && env.field(e2, EXISTSONLYFOR)? == env.field(e, EXISTSONLYFOR)? {
                    let cnt = [env.field(e2, CNT)?, 0, 0];
                    env.call(F_ADD, &[ent(e2), arg(0.0), [0; 3], cnt, arg(0.0)])?;
                    env.set_field_float(e2, EFFECTS, bitand(env.field_float(e2, EFFECTS)?, -17))?;
                    env.call(F_SHOW, &[ent(e2), arg(-1.0)])?;
                    env.set_field_float(e2, STATE, 1.0)?;
                }
                e2 = next(env, e2)?;
            }
            let chosen = env.global(G_CHOSEN);
            env.set_field_float(chosen, STATE, 0.0)?;
            env.call(F_SHOW, &[ent(env.global(G_CHOSEN)), arg(1.0)])?;
            let chosen = env.global(G_CHOSEN);
            if truth(bitand(env.field_float(chosen, FLAGS)?, FLAG_POWERUP)) && !truth(env.global_float(G_PER_PLAYER)) {
                env.call(F_INITIAL_RESPAWN, &[ent(chosen)])?;
            }
        }
        e = next(env, e)?;
    }
    env.call(F_REMOVE, &[ent(env.global(G_LINKER))])?;
    env.set_global(G_LINKER, 0);
    Ok(Some([env.vm.globals[0]; 3]))
}
