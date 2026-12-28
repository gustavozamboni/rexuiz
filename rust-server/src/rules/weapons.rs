//! Weapons: the small lookups every weapon frame makes many times
//! (`common/weapon.qc`, `server/akimbo.qc`, `server/weapon/melee.qc`).
//! They read the game and change nothing, so compare mode checks them
//! call by call.

use super::float;
use crate::vm::{Rule, RuleCtx, RuleRun, Vm};
use rexuiz_game::quakec::{array_index, bitand};

/// `WEAPON_FIRST`: the first weapon number.
const WEAPON_FIRST: f32 = 1.0;
/// `WEAPON_LAST_EXTRA`: the last one, the 20 extra weapons included,
/// and so the size of `_weapon_info[]`.
const WEAPON_LAST_EXTRA: usize = 39;
/// Links followed in an `owner` or `akimbo_ghost` chain before giving
/// the call back to the QuakeC, whose loop would end in its runaway
/// check on a cycle.
const CHAIN_MAX: usize = 1024;

/// `weapon_info` (`common/weapon.qc`): the entity describing weapon
/// `id`, or the dummy one (weapon 0) for none. About a hundred calls
/// per frame with bots. Switched by `sv_rust_weapon_info`.
pub(super) const WEAPON_INFO: Rule = Rule {
    function: "weapon_info",
    cvar: "sv_rust_weapon_info",
    parms: &[1],
    returns: 1,
    fields: &[],
    globals: &["_weapon_info", "weapon_info_dummy"],
    calls: &[],
    strings: &[],
    run: RuleRun::Reads(weapon_info_rule),
};

/// `entity(float id)`.
fn weapon_info_rule(ctx: &RuleCtx, a: &[[u32; 3]]) -> Option<[u32; 3]> {
    Some([weapon_info(ctx, f32::from_bits(a[0][0]), 0, 1)?, 0, 0])
}

/// `weapon_info(id)`, its globals `_weapon_info` and
/// `weapon_info_dummy` at `table` and `dummy` in the rule's: `None`
/// while the dummy is not spawned yet (`weapon_info_dummy_get` spawns
/// it, which the QuakeC does).
fn weapon_info(ctx: &RuleCtx, id: f32, table: usize, dummy: usize) -> Option<u32> {
    let dummy = || Some(ctx.global(dummy)).filter(|&e| Vm::truth(e));
    if id < WEAPON_FIRST || id > WEAPON_LAST_EXTRA as f32 {
        return dummy();
    }
    // `_weapon_info[id - 1]`, through the array's getter.
    let w = ctx.global_at(table, array_index(id - 1.0, WEAPON_LAST_EXTRA));
    if Vm::truth(w) { Some(w) } else { dummy() }
}

/// `akimbo_owner` (`server/akimbo.qc`): the player whose akimbo ghost
/// `e` is, else `e`. Switched by `sv_rust_akimbo`, as the next two.
pub(super) const AKIMBO_OWNER: Rule = Rule {
    function: "akimbo_owner",
    cvar: "sv_rust_akimbo",
    parms: &[1],
    returns: 1,
    fields: &["owner", "akimbo_ghost"],
    globals: &[],
    calls: &[],
    strings: &[],
    run: RuleRun::Reads(akimbo_owner_rule),
};

/// `entity(entity e)`.
fn akimbo_owner_rule(ctx: &RuleCtx, a: &[[u32; 3]]) -> Option<[u32; 3]> {
    Some([akimbo_owner(ctx, a[0][0], 0, 1)?, 0, 0])
}

/// `akimbo_owner(e)`, the fields `owner` and `akimbo_ghost` at `owner`
/// and `ghost` in the rule's.
fn akimbo_owner(ctx: &RuleCtx, e: u32, owner: usize, ghost: usize) -> Option<u32> {
    let o = ctx.field(e, owner)?;
    if Vm::truth(o) {
        let mut e2 = ctx.field(o, ghost)?;
        for _ in 0..CHAIN_MAX {
            if !Vm::truth(e2) {
                return Some(e);
            }
            if e2 == e {
                return Some(o);
            }
            e2 = ctx.field(e2, ghost)?;
        }
        return None;
    }
    Some(e)
}

/// `akimbo_ghost_get_if_exists` (`server/akimbo.qc`): the akimbo ghost
/// of `e`'s top owner `deep - 1` ghosts down (the first below 3), if
/// there is one, else the world.
pub(super) const AKIMBO_GHOST_GET_IF_EXISTS: Rule = Rule {
    function: "akimbo_ghost_get_if_exists",
    cvar: "sv_rust_akimbo",
    parms: &[1, 1],
    returns: 1,
    fields: &["owner", "akimbo_ghost"],
    globals: &[],
    calls: &[],
    strings: &[],
    run: RuleRun::Reads(akimbo_ghost_get_if_exists_rule),
};

/// `entity(entity e, float deep)`.
fn akimbo_ghost_get_if_exists_rule(ctx: &RuleCtx, a: &[[u32; 3]]) -> Option<[u32; 3]> {
    Some([akimbo_ghost_get_if_exists(ctx, a[0][0], f32::from_bits(a[1][0]), 0, 1)?, 0, 0])
}

/// `akimbo_ghost_get_if_exists(e, deep)`, the fields as in
/// [`akimbo_owner`].
fn akimbo_ghost_get_if_exists(ctx: &RuleCtx, mut e: u32, deep: f32, owner: usize, ghost: usize) -> Option<u32> {
    let mut links = 0;
    loop {
        let o = ctx.field(e, owner)?;
        if !Vm::truth(o) {
            break;
        }
        e = o;
        links += 1;
        if links > CHAIN_MAX {
            return None;
        }
    }
    let mut i = 2.0f32;
    while i < deep && Vm::truth(e) {
        e = ctx.field(e, ghost)?;
        i += 1.0;
        links += 1;
        if links > CHAIN_MAX {
            return None;
        }
    }
    if Vm::truth(e) {
        e = ctx.field(e, ghost)?;
    }
    Some(e)
}

/// `akimbo_weapon_have` (`server/akimbo.qc`): whether akimbo copy
/// `deep` (2 the first ghost, 3 the second) of player `e` holds weapon
/// `wpn`: a ghost owning it, or the Akimbo powerup (`akimbo_finished`)
/// lending every supported weapon to the first.
pub(super) const AKIMBO_WEAPON_HAVE: Rule = Rule {
    function: "akimbo_weapon_have",
    cvar: "sv_rust_akimbo",
    parms: &[1, 1, 1],
    returns: 1,
    fields: &["owner", "akimbo_ghost", "weapons", "weapons_extra", "akimbo_finished"],
    globals: &["_weapon_info", "weapon_info_dummy", "akimbo_supported_weapons", "time"],
    calls: &[],
    strings: &[],
    run: RuleRun::Reads(akimbo_weapon_have),
};

/// `float(entity e, float wpn, float deep)`.
fn akimbo_weapon_have(ctx: &RuleCtx, a: &[[u32; 3]]) -> Option<[u32; 3]> {
    let (e, wpn, deep) = (a[0][0], f32::from_bits(a[1][0]), f32::from_bits(a[2][0]));
    let (weapons, extra) = (2, 3);
    let wi = weapon_info(ctx, wpn, 0, 1)?;
    let wi_weapons = ctx.field_float(wi, weapons)?;
    let wi_extra = ctx.field_float(wi, extra)?;
    let supported = ctx.global_float(2) as i32;
    if !Vm::truth(bitand(wi_weapons, supported).to_bits()) && !Vm::truth(wi_extra.to_bits()) {
        return float(0.0);
    }
    let ag = akimbo_ghost_get_if_exists(ctx, e, 0.0, 0, 1)?;
    let owns = Vm::truth(ag) && {
        let overlap = |k: usize, mine: f32| ctx.field_float(ag, k).map(|f| Vm::truth(bitand(f, mine as i32).to_bits()));
        overlap(weapons, wi_weapons)? || overlap(extra, wi_extra)?
    };
    let powered = ctx.field_float(e, 4)? > ctx.global_float(3);
    let yes = |b: bool| float(if b { 1.0 } else { 0.0 });
    if owns {
        if powered { yes(deep <= 3.0) } else { yes(deep == 2.0) }
    } else if powered {
        yes(deep == 2.0)
    } else {
        float(0.0)
    }
}

/// `weapon_melee_possible` (`server/weapon/melee.qc`): whether `self`
/// may strike with melee now (`reload`: through the reload button),
/// from the `g_balance_melee*` settings and the melee ability of its
/// akimbo owner, who must not crouch unless allowed. Switched by
/// `sv_rust_melee_possible`.
pub(super) const WEAPON_MELEE_POSSIBLE: Rule = Rule {
    function: "weapon_melee_possible",
    cvar: "sv_rust_melee_possible",
    parms: &[1],
    returns: 1,
    fields: &["owner", "akimbo_ghost", "crouch", "abilities"],
    globals: &["self", "g_balance_melee_button_reload", "g_balance_melee_allow_crouched", "g_balance_melee", "WEAPON_MELEE_ABILITY"],
    calls: &[],
    strings: &[],
    run: RuleRun::Reads(weapon_melee_possible),
};

/// `float(float reload)`.
fn weapon_melee_possible(ctx: &RuleCtx, a: &[[u32; 3]]) -> Option<[u32; 3]> {
    let no = float(0.0);
    if Vm::truth(a[0][0]) && !ctx.global_true(1) {
        return no;
    }
    let ao = akimbo_owner(ctx, ctx.global(0), 0, 1)?;
    if ctx.field_true(ao, 2)? && !ctx.global_true(2) {
        return no;
    }
    let ability = bitand(ctx.field_float(ao, 3)?, ctx.global_float(4) as i32);
    if ctx.global_true(3) || Vm::truth(ability.to_bits()) { float(1.0) } else { no }
}
