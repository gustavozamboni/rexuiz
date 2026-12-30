//! How much a bot wants an item (`server/item.qc`): the ratings
//! `havocbot_goalrating_items` asks of each weapon and commodity on the
//! map, for each bot, each time it chooses a goal. Both only read.

use super::{float, qdiv};
use crate::vm::{Rule, RuleCtx, RuleRun, Vm};
use rexuiz_game::quakec::{bitand, bound, max};

/// `WEAPON_LAST_EXTRA`: the last weapon number, extras included
/// (`WEAPON_MELEE` 19 + `WEAPON_EXTRA_COUNT_MAX` 20).
const WEAPON_LAST_EXTRA: f32 = 39.0;
/// `WEAPON_COUNT_EXTRA`: the size of the `bot_weapons_*` arrays.
const WEAPON_COUNT_EXTRA: usize = 40;
/// `ITEM_SHELLS`, `ITEM_NAILS`, `ITEM_ROCKETS`, `ITEM_CELLS`
/// (`client-server/item.qh`): the ammunition a weapon info uses.
const ITEM_SHELLS: i32 = 256;
const ITEM_NAILS: i32 = 512;
const ITEM_ROCKETS: i32 = 1024;
const ITEM_CELLS: i32 = 2048;

/// The value of float `x` as an integer for QuakeC's `&` against an
/// integer-valued float field.
fn bits(x: f32) -> i32 {
    x as i32
}

/// `weapon_pickupevalfunc` (`server/item.qc`): how much `player` wants
/// weapon `item`. A weapon held already rates 0, unless weapon stay is
/// off and the item is a placed one (`spawnshieldtime`), when a bot with
/// ammunition still rates it by its skill (`bound(0, skill / 10, 1) *
/// 0.5`). With custom weapon priorities (`bot_custom_weapon`, the
/// `bot_ai_custom_weapon_priority_*` cvars all set), a weapon on one of
/// the three lists rates by its highest place there, from
/// `BOT_PICKUP_RATING_HIGH` (first) down toward `BOT_PICKUP_RATING_LOW`;
/// otherwise by the item's `bot_pickupbasevalue`. Switched by
/// `sv_rust_pickup_eval`.
pub(super) const WEAPON_PICKUPEVALFUNC: Rule = Rule {
    function: "weapon_pickupevalfunc",
    cvar: "sv_rust_pickup_eval",
    code: 0xef0c4f6bc1e85c6f,
    parms: &[1, 1],
    returns: 1,
    fields: &["weapons", "spawnshieldtime", "ammo_cells", "ammo_shells", "ammo_nails", "ammo_rockets", "enemy", "weapon", "weapons_extra", "bot_pickupbasevalue"],
    globals: &[
        "g_weapon_stay",
        "skill",
        "bot_custom_weapon",
        "weapon_info_chain",
        "bot_weapons_far",
        "bot_weapons_mid",
        "bot_weapons_close",
        "BOT_PICKUP_RATING_LOW",
        "BOT_PICKUP_RATING_HIGH",
    ],
    calls: &[],
    strings: &[],
    run: RuleRun::Reads(weapon_pickupevalfunc),
};

/// `float(entity player, entity item)`.
fn weapon_pickupevalfunc(ctx: &RuleCtx, a: &[[u32; 3]]) -> Option<[u32; 3]> {
    const WEAPONS: usize = 0;
    const SPAWNSHIELDTIME: usize = 1;
    const AMMO_CELLS: usize = 2;
    const AMMO_SHELLS: usize = 3;
    const AMMO_NAILS: usize = 4;
    const AMMO_ROCKETS: usize = 5;
    const ENEMY: usize = 6;
    const WEAPON: usize = 7;
    const WEAPONS_EXTRA: usize = 8;
    const BASEVALUE: usize = 9;
    const G_WEAPON_STAY: usize = 0;
    const G_SKILL: usize = 1;
    const G_CUSTOM: usize = 2;
    const G_CHAIN: usize = 3;
    const G_FAR: usize = 4;
    const G_MID: usize = 5;
    const G_CLOSE: usize = 6;
    const G_LOW: usize = 7;
    const G_HIGH: usize = 8;
    let (player, item) = (a[0][0], a[1][0]);
    let item_weapons = ctx.field_float(item, WEAPONS)?;
    let c = if bitand(ctx.field_float(player, WEAPONS)?, bits(item_weapons)) == item_weapons {
        // Held already: worth it only for its ammunition.
        if ctx.global_true(G_WEAPON_STAY) || !ctx.field_true(item, SPAWNSHIELDTIME)? {
            0.0
        } else if [AMMO_CELLS, AMMO_SHELLS, AMMO_NAILS, AMMO_ROCKETS].iter().map(|&k| ctx.field_true(player, k)).collect::<Option<Vec<_>>>()?.contains(&true) {
            // Skilled bots grab more.
            bound(0.0, ctx.global_float(G_SKILL) / 10.0, 1.0) * 0.5
        } else {
            0.0
        }
    } else {
        1.0
    };
    if ctx.global_true(G_CUSTOM) && c != 0.0 {
        let mut e = ctx.global(G_CHAIN);
        while Vm::truth(e) {
            if ctx.field_true(e, WEAPON)? {
                // A weapon info neither of whose weapon sets holds the
                // item's (both tested, as the QuakeC's nested `if`s).
                let other_weapons = bitand(ctx.field_float(e, WEAPONS)?, bits(item_weapons)) != item_weapons;
                let item_extra = ctx.field_float(item, WEAPONS_EXTRA)?;
                let other_extra = bitand(ctx.field_float(e, WEAPONS_EXTRA)?, bits(item_extra)) != item_extra;
                if !(other_weapons && other_extra) {
                    let weapon = ctx.field_float(e, WEAPON)?;
                    let found = (0..WEAPON_COUNT_EXTRA).find(|&j| {
                        ctx.global_float_at(G_FAR, j) == weapon || ctx.global_float_at(G_MID, j) == weapon || ctx.global_float_at(G_CLOSE, j) == weapon
                    });
                    if let Some(j) = found {
                        let position = WEAPON_LAST_EXTRA - j as f32;
                        let (low, high) = (ctx.global_float(G_LOW), ctx.global_float(G_HIGH));
                        return float((low + (high - low) * (position / WEAPON_LAST_EXTRA)) * c);
                    }
                }
            }
            e = ctx.field(e, ENEMY)?;
        }
    }
    float(ctx.field_float(item, BASEVALUE)? * c)
}

/// `commodity_pickupevalfunc` (`server/item.qc`): how much `player`
/// wants ammunition, armour or health `item`: for each kind the item
/// gives and the player lacks, the share it lacks of the most it can
/// carry (`g_pickup_*_max`, the item's `max_armorvalue`, `max_health`),
/// summed, times the item's `bot_pickupbasevalue`. Ammunition counts only
/// for a kind one of the player's weapons uses: of a weapon info's
/// `items`, the first of shells, nails, rockets and cells. Switched by
/// `sv_rust_pickup_eval`.
pub(super) const COMMODITY_PICKUPEVALFUNC: Rule = Rule {
    function: "commodity_pickupevalfunc",
    cvar: "sv_rust_pickup_eval",
    code: 0x5d38f08e75059fd3,
    parms: &[1, 1],
    returns: 1,
    fields: &[
        "enemy",
        "weapon",
        "weapons",
        "weapons_extra",
        "items",
        "ammo_shells",
        "ammo_nails",
        "ammo_rockets",
        "ammo_cells",
        "armorvalue",
        "max_armorvalue",
        "health",
        "max_health",
        "bot_pickupbasevalue",
    ],
    globals: &["weapon_info_chain", "g_pickup_shells_max", "g_pickup_nails_max", "g_pickup_rockets_max", "g_pickup_cells_max"],
    calls: &[],
    strings: &[],
    run: RuleRun::Reads(commodity_pickupevalfunc),
};

/// `float(entity player, entity item)`.
fn commodity_pickupevalfunc(ctx: &RuleCtx, a: &[[u32; 3]]) -> Option<[u32; 3]> {
    const ENEMY: usize = 0;
    const WEAPON: usize = 1;
    const WEAPONS: usize = 2;
    const WEAPONS_EXTRA: usize = 3;
    const ITEMS: usize = 4;
    const AMMO_SHELLS: usize = 5;
    const AMMO_CELLS: usize = 8;
    const ARMORVALUE: usize = 9;
    const MAX_ARMORVALUE: usize = 10;
    const HEALTH: usize = 11;
    const MAX_HEALTH: usize = 12;
    const BASEVALUE: usize = 13;
    const G_CHAIN: usize = 0;
    const G_SHELLS_MAX: usize = 1;
    let (player, item) = (a[0][0], a[1][0]);
    // Shells, nails, rockets, cells: whether a weapon held uses them.
    let mut need = [false; 4];
    let mut e = ctx.global(G_CHAIN);
    while Vm::truth(e) {
        if ctx.field_true(e, WEAPON)? {
            let held = bitand(ctx.field_float(e, WEAPONS)?, bits(ctx.field_float(player, WEAPONS)?)) != 0.0
                || bitand(ctx.field_float(e, WEAPONS_EXTRA)?, bits(ctx.field_float(player, WEAPONS_EXTRA)?)) != 0.0;
            if held {
                let items = ctx.field_float(e, ITEMS)?;
                // The first kind only (`else if`).
                if let Some(k) = [ITEM_SHELLS, ITEM_NAILS, ITEM_ROCKETS, ITEM_CELLS].iter().position(|&bit| bitand(items, bit) != 0.0) {
                    need[k] = true;
                }
            }
        }
        e = ctx.field(e, ENEMY)?;
    }
    let mut c = 0.0f32;
    // The share lacked of `most`, added when `has < most`.
    let mut lack = |has: f32, most: f32| {
        if has < most {
            c += max(&[0.0, 1.0 - qdiv(has, most)]);
        }
    };
    for k in 0..4 {
        let field = AMMO_SHELLS + k;
        if need[k] && ctx.field_true(item, field)? {
            lack(ctx.field_float(player, field)?, ctx.global_float(G_SHELLS_MAX + k));
        }
    }
    debug_assert_eq!(AMMO_SHELLS + 3, AMMO_CELLS);
    if ctx.field_true(item, ARMORVALUE)? {
        lack(ctx.field_float(player, ARMORVALUE)?, ctx.field_float(item, MAX_ARMORVALUE)?);
    }
    if ctx.field_true(item, HEALTH)? {
        lack(ctx.field_float(player, HEALTH)?, ctx.field_float(item, MAX_HEALTH)?);
    }
    float(ctx.field_float(item, BASEVALUE)? * c)
}
