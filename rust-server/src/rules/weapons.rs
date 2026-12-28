//! Weapons: the small lookups every weapon frame makes many times
//! (`common/weapon.qc`, `server/akimbo.qc`, `server/weapon/melee.qc`).
//! Those read the game and change nothing, so compare mode checks them
//! call by call. And the weapon's frame (`weapon_frame`, `weapon_action`
//! in `server/weapon.qc`), which acts: checked by the lockstep games.

use super::{arg, ent, float, vec3};
use crate::vm::{Rule, RuleCtx, RuleEnv, RuleRun, Vm};
use rexuiz_game::quakec::{array_index, bitand, bitor};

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
    code: 0xa89ab33616321e20,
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
    code: 0x12ca367a020eabe3,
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
    code: 0x154e2ca146f8dbbb,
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
    code: 0x1b441c163b2864de,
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
    code: 0xd54394617167edbb,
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

/// `weapon_action` (`server/weapon.qc`): weapon `wpn`'s handler
/// (`weapon_func` of its info) asked `wrequest` (think, clear, reset…)
/// for `self`, as if `self` held it. About 30 calls per frame with 16
/// bots. Switched by `sv_rust_weapon_frame`, as `weapon_frame`.
pub(super) const WEAPON_ACTION: Rule = Rule {
    function: "weapon_action",
    cvar: "sv_rust_weapon_frame",
    code: 0x9b1bba3c98cfce1e,
    parms: &[1, 1],
    returns: 1,
    fields: &["weapon", "weapon_func"],
    globals: &["self"],
    calls: &["weapon_info"],
    strings: &[],
    run: RuleRun::Acts(weapon_action),
};

/// `float(float wpn, float wrequest)`.
fn weapon_action(env: &mut RuleEnv, a: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    const WEAPON: usize = 0;
    const WEAPON_FUNC: usize = 1;
    const G_SELF: usize = 0;
    const F_WEAPON_INFO: usize = 0;
    let (wpn, wrequest) = (a[0], a[1]);
    let held = env.field(env.global(G_SELF), WEAPON)?;
    env.set_field(env.global(G_SELF), WEAPON, wpn[0])?;
    let wi = env.call(F_WEAPON_INFO, &[wpn])?[0];
    let handler = env.field(wi, WEAPON_FUNC)?;
    let r = env.call_function(handler as usize, &[wrequest])?;
    env.set_field(env.global(G_SELF), WEAPON, held)?;
    Ok(Some(r))
}

/// `weapon_frame` (`server/weapon.qc`): a player's weapon each frame:
/// the plugins' handling, the switch to `switchweapon` (at once, or
/// lowered then raised over `g_balance_weaponswitchdelay`; an akimbo
/// ghost only to a weapon it has), a weapon lost replaced by the best
/// left, then up to 5 rounds of the weapon's think and its scheduled
/// `weapon_think` (several shots in a frame for a fast weapon on a slow
/// server). Firing ends the spawn shield. The items say whether the
/// weapon held is low on or out of ammunition (`ITEM_LOW_AMMO`,
/// `ITEM_NO_AMMO`, by `weapon_ammo_check`), unless ammunition is
/// unlimited. `sv_rust_weapon_frame`.
pub(super) const WEAPON_FRAME: Rule = Rule {
    function: "weapon_frame",
    cvar: "sv_rust_weapon_frame",
    code: 0x3fedf432d206d2ea,
    parms: &[],
    returns: 1,
    fields: &[
        "ammoclip",
        "v_angle",
        "weaponentity",
        "health",
        "switchweapon",
        "weapon",
        "items",
        "weaponname",
        "state",
        "weapons",
        "weapons_extra",
        "spawnshieldtime",
        "weapon_nextthink",
        "weapon_think",
    ],
    globals: &["self", "g_balance_weaponswitchdelay", "time", "frametime", "v_forward", "v_right", "v_up", ".anim_draw"],
    calls: &[
        "makevectors",
        "plugin_chain_weapon_frame_handle",
        "plugin_chain_weapon_frame_switch_mod",
        "akimbo_active",
        "akimbo_weapon_have",
        "weapon_action",
        "weapon_setup",
        "weapon_thinkf",
        "weapon_ready",
        "player_body_animation_set",
        "vm_sound",
        "weapon_clear",
        "weapon_info",
        "weapon_best",
        "weapon_switch_force",
        "weapon_ammo_check",
    ],
    strings: &["", "weapons/weapon_switch.wav"],
    run: RuleRun::Acts(weapon_frame),
};

/// `void(void)`.
fn weapon_frame(env: &mut RuleEnv, _: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    use super::{arg, ent, vec3};
    use rexuiz_game::damage::{ATTN_NORM, VOL_BASE};
    // Fields.
    const AMMOCLIP: usize = 0;
    const V_ANGLE: usize = 1;
    const WEAPONENTITY: usize = 2;
    const HEALTH: usize = 3;
    const SWITCHWEAPON: usize = 4;
    const WEAPON: usize = 5;
    const ITEMS: usize = 6;
    const WEAPONNAME: usize = 7;
    const STATE: usize = 8;
    const WEAPONS: usize = 9;
    const WEAPONS_EXTRA: usize = 10;
    const SPAWNSHIELDTIME: usize = 11;
    const WEAPON_NEXTTHINK: usize = 12;
    const WEAPON_THINK: usize = 13;
    // Globals.
    const G_SELF: usize = 0;
    const G_SWITCHDELAY: usize = 1;
    const G_TIME: usize = 2;
    const G_FRAMETIME: usize = 3;
    const G_V_FORWARD: usize = 4;
    const G_V_RIGHT: usize = 5;
    const G_V_UP: usize = 6;
    const G_ANIM_DRAW: usize = 7;
    // Functions.
    const F_MAKEVECTORS: usize = 0;
    const F_HANDLE: usize = 1;
    const F_SWITCH_MOD: usize = 2;
    const F_AKIMBO_ACTIVE: usize = 3;
    const F_AKIMBO_WEAPON_HAVE: usize = 4;
    const F_WEAPON_ACTION: usize = 5;
    const F_WEAPON_SETUP: usize = 6;
    const F_WEAPON_THINKF: usize = 7;
    const F_WEAPON_READY: usize = 8;
    const F_PLAYER_BODY_ANIMATION_SET: usize = 9;
    const F_VM_SOUND: usize = 10;
    const F_WEAPON_CLEAR: usize = 11;
    const F_WEAPON_INFO: usize = 12;
    const F_WEAPON_BEST: usize = 13;
    const F_WEAPON_SWITCH_FORCE: usize = 14;
    const F_WEAPON_AMMO_CHECK: usize = 15;
    // Strings.
    const S_EMPTY: usize = 0;
    const S_SWITCH_SOUND: usize = 1;
    // `WEAPON_STATE_*`, `WEAPON_REQUEST_*`, `WEAPON_FRAME_*`, `CHAN_WEAPON2`.
    const STATE_CLEAR: f32 = 0.0;
    const STATE_RAISE: f32 = 1.0;
    const STATE_DROP: f32 = 2.0;
    const STATE_INUSE: f32 = 3.0;
    const STATE_READY: f32 = 4.0;
    const REQUEST_THINK: f32 = 2.0;
    const REQUEST_CLEAR: f32 = 9.0;
    const FRAME_IDLE: f32 = 2.0;
    const FRAME_DONTCHANGE: f32 = -1.0;
    const CHAN_WEAPON2: f32 = 5.0;
    // `ITEM_*` (`client-server/item.qh`, constants the program folds).
    const ITEM_UNLIMITED_WEAPON_AMMO: i32 = 1;
    const ITEM_LOW_AMMO: i32 = 4;
    const ITEM_NO_AMMO: i32 = 8;
    const ITEM_AMMO: i32 = 7936;
    /// `weapon_ammo_check`'s answers: none left, low; else enough.
    const AMMO_NONE: f32 = 0.0;
    const AMMO_LOW: f32 = 1.0;
    // `self` is read anew at each use, as the QuakeC does.
    let me = |env: &RuleEnv| env.global(G_SELF);
    let truth = Vm::truth;
    // A function without a result leaves global 0 in `OFS_RETURN`.
    let done = |env: &RuleEnv| Ok(Some([env.vm.globals[0]; 3]));

    env.set_field_float(me(env), AMMOCLIP, 0.0)?;
    let angle = env.field_vector(me(env), V_ANGLE)?;
    env.call(F_MAKEVECTORS, &[angle])?;
    let items = env.field_float(me(env), ITEMS)?;
    env.set_field_float(me(env), ITEMS, bitand(items, !(ITEM_LOW_AMMO | ITEM_NO_AMMO)))?;
    if truth(env.call(F_HANDLE, &[])?[0]) {
        return done(env);
    }
    if !truth(env.field(me(env), WEAPONENTITY)?) || env.field_float(me(env), HEALTH)? < 1.0 {
        return done(env);
    }
    let switch = env.field(me(env), SWITCHWEAPON)?;
    let switch = env.call(F_SWITCH_MOD, &[[switch, 0, 0]])?[0];
    if !env.field_true(me(env), WEAPON)? {
        let items = env.field_float(me(env), ITEMS)?;
        env.set_field_float(me(env), ITEMS, bitand(items, !ITEM_AMMO))?;
        let empty = env.string(S_EMPTY)[0];
        env.set_field(me(env), WEAPONNAME, empty)?;
    }
    let saved = [env.global_vec(G_V_FORWARD), env.global_vec(G_V_RIGHT), env.global_vec(G_V_UP)];
    let restore = |env: &mut RuleEnv| {
        env.set_global_vec(G_V_FORWARD, saved[0]);
        env.set_global_vec(G_V_RIGHT, saved[1]);
        env.set_global_vec(G_V_UP, saved[2]);
    };
    // The switch.
    if env.field_float(me(env), WEAPON)? != f32::from_bits(switch) {
        let weapon = |env: &RuleEnv| -> anyhow::Result<[u32; 3]> { Ok([env.field(me(env), WEAPON)?, 0, 0]) };
        let ready = env.function(F_WEAPON_READY);
        if !env.global_true(G_SWITCHDELAY) {
            let aw = env.call(F_AKIMBO_ACTIVE, &[ent(me(env))])?[0];
            if f32::from_bits(aw) > 1.0 && !truth(env.call(F_AKIMBO_WEAPON_HAVE, &[ent(me(env)), [switch, 0, 0], [aw, 0, 0]])?[0]) {
                return done(env);
            }
            env.call(F_WEAPON_ACTION, &[weapon(env)?, arg(REQUEST_CLEAR)])?;
            env.call(F_WEAPON_SETUP, &[[switch, 0, 0]])?;
            env.call(F_WEAPON_THINKF, &[arg(FRAME_IDLE), arg(0.0), [ready, 0, 0]])?;
        } else if env.field_float(env.field(me(env), WEAPONENTITY)?, STATE)? == STATE_CLEAR {
            let draw = vec3(env.global_vec(G_ANIM_DRAW));
            env.call(F_PLAYER_BODY_ANIMATION_SET, &[ent(me(env)), draw, arg(0.0), arg(1.0), arg(1.0), arg(1.0)])?;
            env.set_field_float(env.field(me(env), WEAPONENTITY)?, STATE, STATE_RAISE)?;
            env.call(F_WEAPON_ACTION, &[weapon(env)?, arg(REQUEST_CLEAR)])?;
            env.call(F_WEAPON_SETUP, &[[switch, 0, 0]])?;
            let delay = env.global(G_SWITCHDELAY);
            env.call(F_WEAPON_THINKF, &[arg(FRAME_IDLE), [delay, 0, 0], [ready, 0, 0]])?;
        } else if env.field_float(env.field(me(env), WEAPONENTITY)?, STATE)? == STATE_READY {
            env.call(F_WEAPON_ACTION, &[weapon(env)?, arg(REQUEST_CLEAR)])?;
            let sample = env.string(S_SWITCH_SOUND);
            env.call(F_VM_SOUND, &[ent(me(env)), arg(CHAN_WEAPON2), sample, arg(VOL_BASE), arg(ATTN_NORM)])?;
            env.set_field_float(env.field(me(env), WEAPONENTITY)?, STATE, STATE_DROP)?;
            let delay = env.global(G_SWITCHDELAY);
            let clear = env.function(F_WEAPON_CLEAR);
            env.call(F_WEAPON_THINKF, &[arg(FRAME_DONTCHANGE), [delay, 0, 0], [clear, 0, 0]])?;
        }
    }
    let mut wi = 0;
    if env.field_true(me(env), WEAPON)? {
        wi = env.call(F_WEAPON_INFO, &[[env.field(me(env), WEAPON)?, 0, 0]])?[0];
        if !truth(bitand(env.field_float(me(env), ITEMS)?, ITEM_UNLIMITED_WEAPON_AMMO).to_bits()) {
            let ammo = f32::from_bits(env.call(F_WEAPON_AMMO_CHECK, &[ent(wi)])?[0]);
            let flag = if ammo == AMMO_NONE {
                Some(ITEM_NO_AMMO)
            } else if ammo == AMMO_LOW {
                Some(ITEM_LOW_AMMO)
            } else {
                None
            };
            if let Some(flag) = flag {
                let items = env.field_float(me(env), ITEMS)?;
                env.set_field_float(me(env), ITEMS, bitor(items, flag))?;
            }
        }
    }
    // Up to 5 rounds, while the weapon's next think is due.
    let mut i = 0.0f32;
    while i < 5.0 {
        if truth(wi) {
            let lost = |k: usize| -> anyhow::Result<bool> {
                let mine = env.field_float(me(env), k)?;
                Ok(!truth(bitand(mine, env.field_float(wi, k)? as i32).to_bits()))
            };
            if lost(WEAPONS)? && lost(WEAPONS_EXTRA)? && (env.field_true(me(env), WEAPON)? || env.field_true(me(env), WEAPONS)? || env.field_true(me(env), WEAPONS_EXTRA)?) {
                let best = env.call(F_WEAPON_BEST, &[ent(me(env))])?;
                env.call(F_WEAPON_SWITCH_FORCE, &[ent(me(env)), best])?;
                wi = env.call(F_WEAPON_INFO, &[[env.field(me(env), WEAPON)?, 0, 0]])?[0];
            }
        }
        if truth(wi) {
            restore(env);
            env.call(F_WEAPON_ACTION, &[[env.field(me(env), WEAPON)?, 0, 0], arg(REQUEST_THINK)])?;
            if env.field_float(me(env), SPAWNSHIELDTIME)? > env.global_float(G_TIME) && env.field_float(env.field(me(env), WEAPONENTITY)?, STATE)? == STATE_INUSE {
                let now = env.global(G_TIME);
                env.set_field(me(env), SPAWNSHIELDTIME, now)?;
            }
        }
        if env.global_float(G_TIME) + env.global_float(G_FRAMETIME) * 0.5 >= env.field_float(me(env), WEAPON_NEXTTHINK)? {
            if truth(env.field(me(env), WEAPON_THINK)?) {
                restore(env);
                let think = env.field(me(env), WEAPON_THINK)?;
                env.call_function(think as usize, &[])?;
            }
        } else {
            break;
        }
        i += 1.0;
    }
    done(env)
}

/// The ammunition a weapon costs from, by `ITEM_*` bit in its
/// `items`: `ITEM_SHELLS`, `ITEM_CELLS`, `ITEM_ROCKETS`, `ITEM_NAILS`,
/// the first found taken (with the player's field each counts in,
/// as places in [`AMMO_FIELDS`]).
const AMMO_KINDS: [(i32, usize); 4] = [(256, 1), (2048, 2), (1024, 3), (512, 4)];
/// The fields of the ammunition checks: `items`, then the player's
/// ammunition, then the weapon's costs.
const AMMO_FIELDS: &[&str] = &["items", "ammo_shells", "ammo_cells", "ammo_rockets", "ammo_nails"];

/// Of weapon entity `wi` (its `items` at field 0): the player's
/// ammunition field its cost comes from, if any.
fn ammo_kind(ctx: &RuleCtx, wi: u32) -> Option<Option<usize>> {
    let items = ctx.field_float(wi, 0)?;
    Some(AMMO_KINDS.iter().find(|&&(bit, _)| Vm::truth(bitand(items, bit).to_bits())).map(|&(_, k)| k))
}

/// `weapon_ammo_check` (`server/weapon.qc`): whether `self` has the
/// ammunition for weapon entity `wi`'s primary cost (`ammo_rockets`):
/// `0` too little, `1` low (at most `g_weapon_ammo_<kind>_low`), `2`
/// enough or free. Reads only. Switched by `sv_rust_weapon_ammo`, as
/// the next.
pub(super) const WEAPON_AMMO_CHECK: Rule = Rule {
    function: "weapon_ammo_check",
    cvar: "sv_rust_weapon_ammo",
    code: 0x9e05afebf7b21834,
    parms: &[1],
    returns: 1,
    fields: AMMO_FIELDS,
    globals: &["self", "g_weapon_ammo_shells_low", "g_weapon_ammo_cells_low", "g_weapon_ammo_rockets_low", "g_weapon_ammo_bullets_low"],
    calls: &[],
    strings: &[],
    run: RuleRun::Reads(weapon_ammo_check),
};

/// `float(entity wi)`. The low marks are globals 1 to 4, in the order
/// of the ammunition fields 1 to 4. The weapon's cost is its
/// `ammo_rockets` (field 3).
fn weapon_ammo_check(ctx: &RuleCtx, a: &[[u32; 3]]) -> Option<[u32; 3]> {
    let (wi, me) = (a[0][0], ctx.global(0));
    let cost = ctx.field_float(wi, 3)?;
    if Vm::truth(cost.to_bits())
        && let Some(k) = ammo_kind(ctx, wi)?
    {
        let have = ctx.field_float(me, k)?;
        if cost > have {
            return float(0.0);
        }
        if have <= ctx.global_float(k) {
            return float(1.0);
        }
    }
    float(2.0)
}

/// `weapon_ammo_check_secondary` (`server/weapon.qc`): whether `self`
/// has the ammunition for one attack of weapon `w`, primary (its
/// `ammo_shells` cost) or `secondary` (its `ammo_nails`). Reads only.
pub(super) const WEAPON_AMMO_CHECK_SECONDARY: Rule = Rule {
    function: "weapon_ammo_check_secondary",
    cvar: "sv_rust_weapon_ammo",
    code: 0xa176453d1d9547da,
    parms: &[1, 1],
    returns: 1,
    fields: AMMO_FIELDS,
    globals: &["self", "_weapon_info", "weapon_info_dummy"],
    calls: &[],
    strings: &[],
    run: RuleRun::Reads(weapon_ammo_check_secondary),
};

/// `float(float w, float secondary)`: `1` or `0` (a comparison's
/// result), `1` for a weapon that costs nothing. `None` before the
/// weapons' dummy is spawned, as [`weapon_info`].
fn weapon_ammo_check_secondary(ctx: &RuleCtx, a: &[[u32; 3]]) -> Option<[u32; 3]> {
    let me = ctx.global(0);
    let e = weapon_info(ctx, f32::from_bits(a[0][0]), 1, 2)?;
    // The cost: `ammo_nails` for the secondary attack, else
    // `ammo_shells`.
    let cost = ctx.field_float(e, if Vm::truth(a[1][0]) { 4 } else { 1 })?;
    if Vm::truth(cost.to_bits())
        && let Some(k) = ammo_kind(ctx, e)?
    {
        return float(if cost <= ctx.field_float(me, k)? { 1.0 } else { 0.0 });
    }
    float(1.0)
}

/// `weapon_prepareattack` (`server/weapon.qc`), before every attack:
/// whether `self` may attack now, `secondary` or not, and if so marks
/// its weapon in use and pushes the weapon's next attack time
/// `attacktime` later (scaled by the rate factor; a negative
/// `attacktime` checks neither the time nor the weapon's state). Without
/// the ammunition, it switches to the best weapon instead. Switched by
/// `sv_rust_weapon_prepareattack`.
pub(super) const WEAPON_PREPAREATTACK: Rule = Rule {
    function: "weapon_prepareattack",
    cvar: "sv_rust_weapon_prepareattack",
    code: 0xf08a2d0399253731,
    parms: &[1, 1],
    returns: 1,
    fields: &["weapon", "weaponentity", "state", "switchweapon", "items", "ltime", "cvar_cl_weaponpriority"],
    globals: &["self", "time", "timeout_status"],
    calls: &[
        "plugin_chain_WeaponPrepareAttack",
        "attack_finished_for##GETFP",
        "player_can_fire",
        "weapon_ammo_check_secondary",
        "akimbo_active",
        "weapon_best",
        "weaypon_cycle_get",
        "weapon_switch_force",
        "weapon_rate_factor",
    ],
    strings: &[],
    run: RuleRun::Acts(weapon_prepareattack),
};

/// `float(float secondary, float attacktime)`: `1` or `0`. The next
/// attack time is the field `attack_finished_for[weapon - 1]`, reached
/// through the array's getter as the program does (an error past the
/// fields, as there).
fn weapon_prepareattack(env: &mut RuleEnv, a: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    const WEAPON: usize = 0;
    const WEAPONENTITY: usize = 1;
    const STATE: usize = 2;
    const SWITCHWEAPON: usize = 3;
    const ITEMS: usize = 4;
    const LTIME: usize = 5;
    const PRIORITY: usize = 6;
    const G_SELF: usize = 0;
    const G_TIME: usize = 1;
    const G_TIMEOUT: usize = 2;
    const F_PLUGIN: usize = 0;
    const F_FINISHED: usize = 1;
    const F_CAN_FIRE: usize = 2;
    const F_AMMO: usize = 3;
    const F_AKIMBO_ACTIVE: usize = 4;
    const F_BEST: usize = 5;
    const F_CYCLE: usize = 6;
    const F_SWITCH_FORCE: usize = 7;
    const F_RATE_FACTOR: usize = 8;
    /// `WEAPON_STATE_READY`, `WEAPON_STATE_INUSE`.
    const STATE_READY: f32 = 4.0;
    const STATE_INUSE: f32 = 3.0;
    /// `timeout_status` while the game is paused.
    const PAUSED: f32 = 2.0;
    /// `ITEM_UNLIMITED_WEAPON_AMMO`.
    const UNLIMITED_AMMO: i32 = 1;
    const NO: Option<[u32; 3]> = Some([0, 0, 0]);

    let (secondary, attacktime) = (a[0], f32::from_bits(a[1][0]));
    if !Vm::truth(env.call(F_PLUGIN, &[secondary, a[1]])?[0]) {
        return Ok(NO);
    }
    let me = env.global(G_SELF);
    let time = env.global_float(G_TIME);
    // `attack_finished_for[self.weapon - WEAPON_FIRST]`'s offset.
    let finished = |env: &mut RuleEnv| -> anyhow::Result<u32> {
        let index = env.field_float(me, WEAPON)? - WEAPON_FIRST;
        Ok(env.call(F_FINISHED, &[arg(index)])?[0])
    };
    let read = |env: &RuleEnv, ofs: u32| -> anyhow::Result<f32> {
        let v = env.field_by_ofs(me, ofs)?.ok_or_else(|| anyhow::anyhow!("weapon_prepareattack: field {ofs} past the entity's"))?;
        Ok(f32::from_bits(v))
    };
    if attacktime >= 0.0 {
        let ofs = finished(env)?;
        if read(env, ofs)? > time {
            return Ok(NO);
        }
        if env.field_float(env.field(me, WEAPONENTITY)?, STATE)? != STATE_READY {
            return Ok(NO);
        }
    }
    if env.field_float(me, SWITCHWEAPON)? != env.field_float(me, WEAPON)? {
        return Ok(NO);
    }
    if env.global_float(G_TIMEOUT) == PAUSED {
        return Ok(NO);
    }
    if !Vm::truth(env.call(F_CAN_FIRE, &[ent(me), arg(1.0)])?[0]) {
        return Ok(NO);
    }
    if !Vm::truth(bitand(env.field_float(me, ITEMS)?, UNLIMITED_AMMO).to_bits()) && !Vm::truth(env.call(F_AMMO, &[[env.field(me, WEAPON)?, 0, 0], secondary])?[0]) {
        // Out of ammunition: to the best weapon, else the next by the
        // player's priority (unless holding two or more).
        if f32::from_bits(env.call(F_AKIMBO_ACTIVE, &[ent(me)])?[0]) < 2.0 {
            let mut f = env.call(F_BEST, &[ent(me)])?[0];
            if f32::from_bits(f) == env.field_float(me, WEAPON)? {
                let priority = env.field(me, PRIORITY)?;
                f = env.call(F_CYCLE, &[ent(me), [priority, 0, 0], arg(-1.0), arg(-1.0), arg(0.0)])?[0];
            }
            if f32::from_bits(f) > 0.0 {
                env.call(F_SWITCH_FORCE, &[ent(me), [f, 0, 0]])?;
            }
        }
        return Ok(NO);
    }
    env.set_field_float(env.field(me, WEAPONENTITY)?, STATE, STATE_INUSE)?;
    if attacktime >= 0.0 {
        // Not fired continuously: the timer starts now.
        let ofs = finished(env)?;
        if read(env, ofs)? <= env.field_float(me, LTIME)? {
            let ofs = finished(env)?;
            env.set_field_by_ofs(me, ofs, time.to_bits())?;
        }
        let at = finished(env)?;
        let ofs = finished(env)?;
        let before = read(env, ofs)?;
        let rate = f32::from_bits(env.call(F_RATE_FACTOR, &[])?[0]);
        env.set_field_by_ofs(me, at, (before + attacktime * rate).to_bits())?;
    }
    Ok(Some([1.0f32.to_bits(), 0, 0]))
}

/// `weapon_setup_shotdir` (`server/weapon.qc`), before every shot:
/// where the shot of `ent` (or of the player whose akimbo ghost it is)
/// starts (`weapon_shotorg`, kept out of walls; `weapon_shotorg_visual`
/// for the effects) and goes (`weapon_shotdir`), from `s_forward` and
/// the weapon's offset; the recoil (`g_recoil_extra`'s spread and view
/// kick, else a plain kick of `recoil` degrees); the weapon's sound
/// `snd` once a frame; `maxhits` counted in the accuracy stats.
/// Switched by `sv_rust_weapon_shotdir`.
pub(super) const WEAPON_SETUP_SHOTDIR: Rule = Rule {
    function: "weapon_setup_shotdir",
    cvar: "sv_rust_weapon_shotdir",
    code: 0x2f9b75048047eaca,
    parms: &[1, 3, 1, 1, 1],
    returns: 0,
    fields: &["weapon", "weaponentity", "movedir", "shotorg_visual", "origin", "view_ofs", "flags", "crouch", "punchangle", "dphitcontentsmask", "lastshot_time"],
    globals: &[
        "v_forward",
        "v_right",
        "v_up",
        "g_shootforward",
        "weapon_shotorg",
        "weapon_shotorg_visual",
        "trace_fraction",
        "trace_endpos",
        "g_norecoil",
        "g_recoil_extra",
        "g_topview",
        "g_sideview",
        "g_recoil_extra_spread",
        "g_recoil_extra_spread_crouch_factor",
        "g_recoil_extra_spread_fly_factor",
        "g_recoil_extra_crouch_factor",
        "g_recoil_extra_fly_factor",
        "weapon_shotdir",
        "warpzone_trace_transform",
        "time",
        "MATH_DEG2RAD",
    ],
    calls: &[
        "akimbo_owner",
        "weapon_score_fires",
        "vm_traceline",
        "normalize",
        "plugin_chain_weapon_setup_shotdir_hanlde",
        "vm_sound",
        "warpzone_trace_line",
        "warpzone_untransform_origin",
        "randomvec",
        "vectoangles",
        "makevectors",
        "sin",
        "fabs",
        "max",
        "min",
    ],
    strings: &[],
    run: RuleRun::Acts(weapon_setup_shotdir),
};

/// `void(entity ent, vector s_forward, float recoil, string snd,
/// float maxhits)`, with `v_forward`, `v_right` and `v_up` the view's
/// (`makevectors` of the shooter's angles). Each vector is computed as
/// the program does, part by part and in its order; `-y` is `0 - y` as
/// compiled (`+0`, not `-0`, for `0`); the math builtins are the
/// engine's.
fn weapon_setup_shotdir(env: &mut RuleEnv, a: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    const WEAPON: usize = 0;
    const WEAPONENTITY: usize = 1;
    const MOVEDIR: usize = 2;
    const SHOTORG_VISUAL: usize = 3;
    const ORIGIN: usize = 4;
    const VIEW_OFS: usize = 5;
    const FLAGS: usize = 6;
    const CROUCH: usize = 7;
    const PUNCHANGLE: usize = 8;
    const HITCONTENTS: usize = 9;
    const LASTSHOT_TIME: usize = 10;
    const G_V_FORWARD: usize = 0;
    const G_V_RIGHT: usize = 1;
    const G_V_UP: usize = 2;
    const G_SHOOTFORWARD: usize = 3;
    const G_SHOTORG: usize = 4;
    const G_SHOTORG_VISUAL: usize = 5;
    const G_TRACE_FRACTION: usize = 6;
    const G_TRACE_ENDPOS: usize = 7;
    const G_NORECOIL: usize = 8;
    const G_RECOIL_EXTRA: usize = 9;
    const G_TOPVIEW: usize = 10;
    const G_SIDEVIEW: usize = 11;
    const G_SPREAD: usize = 12;
    const G_SPREAD_CROUCH: usize = 13;
    const G_SPREAD_FLY: usize = 14;
    const G_KICK_CROUCH: usize = 15;
    const G_KICK_FLY: usize = 16;
    const G_SHOTDIR: usize = 17;
    const G_WARPZONE_TRANSFORM: usize = 18;
    const G_TIME: usize = 19;
    const G_DEG2RAD: usize = 20;
    const F_AKIMBO_OWNER: usize = 0;
    const F_SCORE_FIRES: usize = 1;
    const F_TRACELINE: usize = 2;
    const F_NORMALIZE: usize = 3;
    const F_PLUGIN: usize = 4;
    const F_SOUND: usize = 5;
    const F_WARPZONE_TRACE: usize = 6;
    const F_WARPZONE_UNTRANSFORM: usize = 7;
    const F_RANDOMVEC: usize = 8;
    const F_VECTOANGLES: usize = 9;
    const F_MAKEVECTORS: usize = 10;
    const F_SIN: usize = 11;
    const F_FABS: usize = 12;
    const F_MAX: usize = 13;
    const F_MIN: usize = 14;
    /// `FLAG_ONGROUND`.
    const ONGROUND: i32 = 512;
    /// `TRACE_MOVE_NORMAL`, `TRACE_MOVE_NOMONSTERS`.
    const MOVE_NORMAL: f32 = 0.0;
    const MOVE_NOMONSTERS: f32 = 1.0;
    /// `VM_DPCONTENTS_SOLID | VM_DPCONTENTS_BODY | VM_DPCONTENTS_CORPSE`.
    const SHOT_CONTENTS: f32 = 97.0;
    /// `WORLD_MAX_SHOT_DISTANCE`.
    const MAX_SHOT_DISTANCE: f32 = 32768.0;
    /// `CHAN_WEAPON`, `VOL_BASE`, `ATTN_NORM`.
    const CHAN_WEAPON: f32 = 1.0;
    const VOL_BASE: f32 = 0.7;
    const ATTN_NORM: f32 = 0.5;

    let add = |x: [f32; 3], y: [f32; 3]| [x[0] + y[0], x[1] + y[1], x[2] + y[2]];
    let sub = |x: [f32; 3], y: [f32; 3]| [x[0] - y[0], x[1] - y[1], x[2] - y[2]];
    let mul = |x: [f32; 3], f: f32| [x[0] * f, x[1] * f, x[2] * f];
    let vec_of = |v: [u32; 3]| v.map(f32::from_bits);
    let float_of = |v: [u32; 3]| f32::from_bits(v[0]);

    let ent_orig = a[0][0];
    let mut s_forward = vec_of(a[1]);
    let recoil = f32::from_bits(a[2][0]);
    let snd = a[3][0];
    let maxhits = f32::from_bits(a[4][0]);
    let me = env.call(F_AKIMBO_OWNER, &[ent(ent_orig)])?[0];
    if maxhits > 0.0 {
        env.call(F_SCORE_FIRES, &[ent(me), [env.field(me, WEAPON)?, 0, 0], a[4]])?;
    }
    let we = env.field(ent_orig, WEAPONENTITY)?;
    let vecs = if env.field_float(we, MOVEDIR)? > 0.0 {
        let v = env.field_vec(we, MOVEDIR)?;
        [v[0], 0.0 - v[1], v[2]]
    } else {
        [0.0; 3]
    };
    let visual = env.field_vec(env.field(ent_orig, WEAPONENTITY)?, SHOTORG_VISUAL)?;
    let visual = [visual[0], 0.0 - visual[1], visual[2]];
    let (forward, right, up) = (env.global_vec(G_V_FORWARD), env.global_vec(G_V_RIGHT), env.global_vec(G_V_UP));
    let dv = add(mul(right, vecs[1]), mul(up, vecs[2]));
    let o = add(env.field_vec(me, ORIGIN)?, env.field_vec(me, VIEW_OFS)?);
    let shotorg = add(o, mul(forward, env.global_float(G_SHOOTFORWARD)));
    env.set_global_vec(G_SHOTORG, shotorg);
    let shown = add(add(shotorg, add(mul(right, visual[1]), mul(up, visual[2]))), mul(forward, 48.0));
    env.set_global_vec(G_SHOTORG_VISUAL, shown);
    let shotorg = add(shotorg, dv);
    env.set_global_vec(G_SHOTORG, shotorg);
    // Kept out of the walls between the eye and the gun.
    env.call(F_TRACELINE, &[vec3(o), vec3(shotorg), arg(MOVE_NORMAL), ent(me)])?;
    if env.global_float(G_TRACE_FRACTION) < 1.0 {
        let end = env.global_vec(G_TRACE_ENDPOS);
        let back = vec_of(env.call(F_NORMALIZE, &[vec3(sub(o, end))])?);
        env.set_global_vec(G_SHOTORG, add(end, back));
    }
    if !env.global_true(G_NORECOIL) {
        let onground = |env: &RuleEnv| -> anyhow::Result<bool> { Ok(Vm::truth(bitand(env.field_float(me, FLAGS)?, ONGROUND).to_bits())) };
        if env.global_true(G_RECOIL_EXTRA) && !env.global_true(G_TOPVIEW) && !env.global_true(G_SIDEVIEW) {
            let spread = mul(vec_of(env.call(F_RANDOMVEC, &[])?), env.global_float(G_SPREAD));
            let factor = if onground(env)? {
                if env.field_true(me, CROUCH)? { env.global_float(G_SPREAD_CROUCH) } else { 1.0 }
            } else {
                env.global_float(G_SPREAD_FLY)
            };
            let spread = mul(mul(spread, factor), env.field_float(me, PUNCHANGLE)?);
            let angles = vec_of(env.call(F_VECTOANGLES, &[vec3(add(s_forward, spread))])?);
            let angles = [0.0 - angles[0], angles[1], angles[2]];
            let px = env.field_float(me, PUNCHANGLE)?;
            env.call(F_MAKEVECTORS, &[vec3(add(angles, [px * 1.0, px * 0.0, px * 0.0]))])?;
            s_forward = env.global_vec(G_V_FORWARD);
            let sine = env.call(F_SIN, &[arg(env.field_float(me, PUNCHANGLE)? * env.global_float(G_DEG2RAD))])?;
            let abs = float_of(env.call(F_FABS, &[sine])?);
            let f = env.call(F_MAX, &[arg(0.0), arg(1.0 - abs)])?;
            let px = env.field_float(me, PUNCHANGLE)?;
            let kick = recoil * float_of(f) * env.global_float(G_RECOIL_EXTRA);
            let factor = if onground(env)? {
                if env.field_true(me, CROUCH)? { env.global_float(G_KICK_CROUCH) } else { 1.0 }
            } else {
                env.global_float(G_KICK_FLY)
            };
            env.set_field_float(me, PUNCHANGLE, px - kick * factor)?;
        } else {
            // `recoil * -1` as the program multiplies, not a negation
            // (which differs for a NaN).
            #[allow(clippy::neg_multiply)]
            let kick = recoil * -1.0;
            let kicked = env.call(F_MIN, &[arg(env.field_float(me, PUNCHANGLE)?), arg(kick)])?;
            env.set_field(me, PUNCHANGLE, kicked[0])?;
        }
    }
    if Vm::truth(env.call(F_PLUGIN, &[ent(me), vec3(s_forward), [snd, 0, 0]])?[0]) {
    } else if vecs == [0.0; 3] {
        env.set_global_vec(G_SHOTDIR, s_forward);
    } else {
        // Toward what the eye sees, through warpzones.
        let saved = env.field(me, HITCONTENTS)?;
        env.set_field_float(me, HITCONTENTS, SHOT_CONTENTS)?;
        let far = add(o, mul(s_forward, MAX_SHOT_DISTANCE));
        env.call(F_WARPZONE_TRACE, &[vec3(o), vec3(far), arg(MOVE_NOMONSTERS), ent(me)])?;
        env.set_field(me, HITCONTENTS, saved)?;
        let transform = env.global(G_WARPZONE_TRANSFORM);
        let end = env.call(F_WARPZONE_UNTRANSFORM, &[ent(transform), vec3(env.global_vec(G_TRACE_ENDPOS))])?;
        let dir = env.call(F_NORMALIZE, &[vec3(sub(vec_of(end), env.global_vec(G_SHOTORG)))])?;
        env.set_global_vec(G_SHOTDIR, vec_of(dir));
    }
    let time = env.global_float(G_TIME);
    if env.field_float(me, LASTSHOT_TIME)? < time {
        if !env.vm.string(snd as i32).is_empty() {
            env.call(F_SOUND, &[ent(me), arg(CHAN_WEAPON), [snd, 0, 0], arg(VOL_BASE), arg(ATTN_NORM)])?;
        }
        env.set_field_float(me, LASTSHOT_TIME, time)?;
    }
    Ok(Some([env.vm.globals[0]; 3]))
}

/// `weapon_model_think` (`server/weapon/model.qc`), each frame of each
/// player's weapon model (the first-person gun): set up again for a new
/// weapon (its models, animations and the shot, casing and muzzle
/// places from its tags), coloured and faded as its owner, then moved
/// for the weapon's state: lowered while switching, else (with
/// `sv_qcweaponanimation` or a melee frame) along its morphs, a new idle
/// morph drawn at random when they are over. Switched by
/// `sv_rust_weapon_model_think`.
pub(super) const WEAPON_MODEL_THINK: Rule = Rule {
    function: "weapon_model_think",
    cvar: "sv_rust_weapon_model_think",
    code: 0x8906c7467ba258cc,
    parms: &[],
    returns: 0,
    fields: &[
        "nextthink",
        "frame",
        "anim_idle",
        "owner",
        "weaponentity",
        "deadflag",
        "model",
        "cnt",
        "weapon",
        "weaponname",
        "dlc_reset",
        "angles",
        "movedir",
        "spawnorigin",
        "view_ofs",
        "state",
        "shotorg_visual",
        "effects",
        "realowner",
        "body",
        "colormap",
        "alpha",
        "cvar_cl_gunalpha",
        "wframe",
        "weapon_nextthink",
        "anim_fire1",
        "anim_fire2",
        "anim_reload",
        "viewmodelforclient",
        "exteriorweaponentity",
        "colormod",
        "oldorigin",
        "origin",
        "weapon_morph0time",
        "weapon_morph0angles",
        "weapon_morph0origin",
        "weapon_morph1time",
        "weapon_morph1angles",
        "weapon_morph1origin",
        "weapon_morph2time",
        "weapon_morph2angles",
        "weapon_morph2origin",
        "weapon_morph3time",
        "weapon_morph3angles",
        "weapon_morph3origin",
        "weapon_morph4time",
        "weapon_morph4angles",
        "weapon_morph4origin",
    ],
    globals: &[
        "self",
        "time",
        "map_intermission_running",
        "DEAD_RESPAWNING",
        "sv_qcweaponanimation",
        "weapon_offset",
        "weapon_adjust",
        "v_forward",
        "v_right",
        "v_up",
        "g_weaponratefactor",
        "g_balance_weaponswitchdelay",
        "sv_debug_weapon_tags",
    ],
    calls: &[
        "weapon_model_remove",
        "vm_strcat",
        "setmodel",
        "weapon_gettagindex",
        "makevectors",
        "akimbo_active",
        "weapon_shotorg_adjust",
        "setorigin",
        "anim_set",
        "player_alpha",
        "akimbo_owner",
        "weapon_rate_factor_for",
        "pow",
        "weapon_info",
        "weapon_model_dlc_reset",
        "spawn",
        "gettaginfo",
        "setattachment",
        "print",
        "remove",
        "random",
        "randomvec",
    ],
    strings: &[
        "",
        "models/weapons/v_",
        ".md3",
        "shot",
        "models/weapons/h_",
        ".dpm",
        "weapon",
        "models/ebomb.mdl",
        "shell",
        "handle",
        "WARNING: weapon model ",
        " does not support the 'shot' tag, will display shots TOTALLY wrong\n",
        " does not support the 'shell' tag, will display casings wrong\n",
        " does not support the 'handle' tag and neither does the v_ model support the 'shot' tag, will display muzzle flashes TOTALLY wrong\n",
    ],
    run: RuleRun::Acts(weapon_model_think),
};

/// `void(void)`, `self` the weapon model. Every value is computed as the
/// program does, in its order and part by part (`QCWEAPONANIMATION_ORIGIN`,
/// the lerps between morphs), so the floats match to the bit; `NULL` is
/// the world.
fn weapon_model_think(env: &mut RuleEnv, _: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    const NEXTTHINK: usize = 0;
    const FRAME: usize = 1;
    const ANIM_IDLE: usize = 2;
    const OWNER: usize = 3;
    const WEAPONENTITY: usize = 4;
    const DEADFLAG: usize = 5;
    const MODEL: usize = 6;
    const CNT: usize = 7;
    const WEAPON: usize = 8;
    const WEAPONNAME: usize = 9;
    const DLC_RESET: usize = 10;
    const ANGLES: usize = 11;
    const MOVEDIR: usize = 12;
    const SPAWNORIGIN: usize = 13;
    const VIEW_OFS: usize = 14;
    const STATE: usize = 15;
    const SHOTORG_VISUAL: usize = 16;
    const EFFECTS: usize = 17;
    const REALOWNER: usize = 18;
    const BODY: usize = 19;
    const COLORMAP: usize = 20;
    const ALPHA: usize = 21;
    const GUNALPHA: usize = 22;
    const WFRAME: usize = 23;
    const WEAPON_NEXTTHINK: usize = 24;
    const ANIM_FIRE1: usize = 25;
    const ANIM_FIRE2: usize = 26;
    const ANIM_RELOAD: usize = 27;
    const VIEWMODELFORCLIENT: usize = 28;
    const EXTERIOR: usize = 29;
    const COLORMOD: usize = 30;
    const OLDORIGIN: usize = 31;
    const ORIGIN: usize = 32;
    /// `weapon_morph<n>time`, `angles`, `origin`: `MORPH + 3 * n + 0, 1, 2`.
    const MORPH: usize = 33;
    const G_SELF: usize = 0;
    const G_TIME: usize = 1;
    const G_INTERMISSION: usize = 2;
    const G_DEAD_RESPAWNING: usize = 3;
    const G_QCANIMATION: usize = 4;
    const G_WEAPON_OFFSET: usize = 5;
    const G_WEAPON_ADJUST: usize = 6;
    const G_V_FORWARD: usize = 7;
    const G_V_RIGHT: usize = 8;
    const G_V_UP: usize = 9;
    const G_RATEFACTOR: usize = 10;
    const G_SWITCHDELAY: usize = 11;
    const G_DEBUG_TAGS: usize = 12;
    const F_MODEL_REMOVE: usize = 0;
    const F_STRCAT: usize = 1;
    const F_SETMODEL: usize = 2;
    const F_GETTAGINDEX: usize = 3;
    const F_MAKEVECTORS: usize = 4;
    const F_AKIMBO_ACTIVE: usize = 5;
    const F_SHOTORG_ADJUST: usize = 6;
    const F_SETORIGIN: usize = 7;
    const F_ANIM_SET: usize = 8;
    const F_PLAYER_ALPHA: usize = 9;
    const F_AKIMBO_OWNER: usize = 10;
    const F_RATE_FACTOR_FOR: usize = 11;
    const F_POW: usize = 12;
    const F_WEAPON_INFO: usize = 13;
    const F_DLC_RESET: usize = 14;
    const F_SPAWN: usize = 15;
    const F_GETTAGINFO: usize = 16;
    const F_SETATTACHMENT: usize = 17;
    const F_PRINT: usize = 18;
    const F_REMOVE: usize = 19;
    const F_RANDOM: usize = 20;
    const F_RANDOMVEC: usize = 21;
    const S_EMPTY: usize = 0;
    const S_V: usize = 1;
    const S_MD3: usize = 2;
    const S_SHOT: usize = 3;
    const S_H: usize = 4;
    const S_DPM: usize = 5;
    const S_WEAPON: usize = 6;
    const S_EBOMB: usize = 7;
    const S_SHELL: usize = 8;
    const S_HANDLE: usize = 9;
    const S_WARNING: usize = 10;
    const S_NO_SHOT: usize = 11;
    const S_NO_SHELL: usize = 12;
    const S_NO_HANDLE: usize = 13;
    // `WEAPON_STATE_*`.
    const STATE_CLEAR: f32 = 0.0;
    const STATE_RAISE: f32 = 1.0;
    const STATE_DROP: f32 = 2.0;
    const STATE_READY: f32 = 4.0;
    /// `WEAPON_FRAME_MELEE`.
    const FRAME_MELEE: f32 = 4.0;
    /// `VM_EF_ADDITIVE | VM_EF_RED | VM_EF_BLUE`.
    const BODY_EFFECTS: i32 = 224;
    /// The animation of a model without a weapon.
    const NO_ANIM: [f32; 3] = [0.0, 1.0, 0.01];

    let add = |x: [f32; 3], y: [f32; 3]| [x[0] + y[0], x[1] + y[1], x[2] + y[2]];
    let sub = |x: [f32; 3], y: [f32; 3]| [x[0] - y[0], x[1] - y[1], x[2] - y[2]];
    let mul = |x: [f32; 3], f: f32| [x[0] * f, x[1] * f, x[2] * f];
    let vec_of = |v: [u32; 3]| v.map(f32::from_bits);
    let float_of = |v: [u32; 3]| f32::from_bits(v[0]);
    // `makevectors(a_x * '-1 0 0' + a_y * '0 1 0' + a_z * '0 0 1')`.
    let view = |env: &mut RuleEnv, a: [f32; 3]| -> anyhow::Result<()> {
        let v = [0, 1, 2].map(|i| a[0] * [-1.0, 0.0, 0.0][i] + a[1] * [0.0, 1.0, 0.0][i] + a[2] * [0.0, 0.0, 1.0][i]);
        env.call(F_MAKEVECTORS, &[vec3(v)])?;
        Ok(())
    };
    let me = env.global(G_SELF);
    // `QCWEAPONANIMATION_ORIGIN(self)`.
    let qc_origin = |env: &RuleEnv| -> anyhow::Result<[f32; 3]> {
        let v = env.field_vec(me, VIEW_OFS)?;
        if !env.global_true(G_QCANIMATION) {
            return Ok(v);
        }
        let o = env.global_vec(G_WEAPON_OFFSET);
        let (f, r, u, adj) = (env.global_vec(G_V_FORWARD), env.global_vec(G_V_RIGHT), env.global_vec(G_V_UP), env.global_vec(G_WEAPON_ADJUST));
        let (p, q, s) = (o[0] + v[0], o[1] + v[1], o[2] + v[2]);
        Ok([0, 1, 2].map(|i| ((p * f[i] - q * r[i]) + s * u[i]) + adj[i]))
    };
    let set_origin = |env: &mut RuleEnv, o: [f32; 3]| -> anyhow::Result<()> {
        env.call(F_SETORIGIN, &[ent(me), vec3(o)])?;
        Ok(())
    };
    let tag = |env: &mut RuleEnv, name: usize| -> anyhow::Result<u32> { Ok(env.call(F_GETTAGINDEX, &[ent(me), env.string(name)])?[0]) };
    let warn = |env: &mut RuleEnv, what: usize| -> anyhow::Result<()> {
        let model = env.field(me, MODEL)?;
        env.call(F_PRINT, &[env.string(S_WARNING), [model, 0, 0], env.string(what)])?;
        Ok(())
    };
    let time = env.global_float(G_TIME);
    let done = |env: &RuleEnv| -> anyhow::Result<Option<[u32; 3]>> { Ok(Some([env.vm.globals[0]; 3])) };

    env.set_field_float(me, NEXTTHINK, time)?;
    if env.global_true(G_INTERMISSION) {
        env.set_field(me, FRAME, env.field(me, ANIM_IDLE)?)?;
    }
    let owner = env.field(me, OWNER)?;
    if env.field(owner, WEAPONENTITY)? != me {
        env.call(F_MODEL_REMOVE, &[ent(me)])?;
        return done(env);
    }
    // `PLAYER_REALLY_DEAD(self.owner)`.
    let dead = env.field_float(owner, DEADFLAG)?;
    if dead > 0.0 && dead <= env.global_float(G_DEAD_RESPAWNING) {
        let empty = env.string(S_EMPTY)[0];
        env.set_field(me, MODEL, empty)?;
        let we = env.field(me, WEAPONENTITY)?;
        if Vm::truth(we) {
            env.set_field(we, MODEL, empty)?;
        }
        return done(env);
    }
    if env.field_float(me, CNT)? != env.field_float(owner, WEAPON)? || env.field_float(me, DEADFLAG)? != env.field_float(owner, DEADFLAG)? {
        env.set_field(me, DEADFLAG, env.field(owner, DEADFLAG)?)?;
        let name = env.field(owner, WEAPONNAME)?;
        if !env.vm.string(name as i32).is_empty() && Vm::truth(env.field(owner, WEAPON)?) {
            env.set_field(me, CNT, env.field(owner, WEAPON)?)?;
            // A child entity is hidden until it is known to be used.
            let we = env.field(me, WEAPONENTITY)?;
            if Vm::truth(we) {
                env.set_field(we, MODEL, env.string(S_EMPTY)[0])?;
            }
            let model_of = |env: &mut RuleEnv, prefix: usize, suffix: usize| -> anyhow::Result<[u32; 3]> {
                let name = env.field(env.field(me, OWNER)?, WEAPONNAME)?;
                env.call(F_STRCAT, &[env.string(prefix), [name, 0, 0], env.string(suffix)])
            };
            let v_model = model_of(env, S_V, S_MD3)?;
            env.call(F_SETMODEL, &[ent(me), v_model])?;
            let v_shot_idx = tag(env, S_SHOT)?;
            env.set_field(me, DLC_RESET, 0)?;
            if env.global_true(G_QCANIMATION) {
                env.set_field_vec(me, ANGLES, [0.0; 3])?;
                view(env, env.field_vec(me, ANGLES)?)?;
                let o = env.global_vec(G_WEAPON_OFFSET);
                let (f, r, u, adj) = (env.global_vec(G_V_FORWARD), env.global_vec(G_V_RIGHT), env.global_vec(G_V_UP), env.global_vec(G_WEAPON_ADJUST));
                env.set_field_vec(me, MOVEDIR, [0, 1, 2].map(|i| ((o[0] * f[i] - o[1] * r[i]) + o[2] * u[i]) + adj[i]))?;
                let mut movedir = env.field_vec(me, MOVEDIR)?;
                movedir[0] += 32.0;
                env.set_field_vec(me, MOVEDIR, movedir)?;
                env.set_field_vec(me, SPAWNORIGIN, env.field_vec(me, MOVEDIR)?)?;
            } else {
                let h_model = model_of(env, S_H, S_DPM)?;
                env.call(F_SETMODEL, &[ent(me), h_model])?;
                let e = env.call(F_WEAPON_INFO, &[[env.field(env.field(me, OWNER)?, WEAPON)?, 0, 0]])?[0];
                for k in [ANIM_FIRE1, ANIM_FIRE2, ANIM_IDLE, ANIM_RELOAD] {
                    env.set_field_vec(me, k, env.field_vec(e, k)?)?;
                }
                // A "weapon" tag: the v_ model attached to it (an
                // invisible hand); else a really animated model.
                if Vm::truth(tag(env, S_WEAPON)?) {
                    if !Vm::truth(env.field(me, WEAPONENTITY)?) {
                        let spawned = env.call(F_SPAWN, &[])?[0];
                        env.set_field(me, WEAPONENTITY, spawned)?;
                    }
                    let we = env.field(me, WEAPONENTITY)?;
                    let v_model = model_of(env, S_V, S_MD3)?;
                    env.call(F_SETMODEL, &[ent(we), v_model])?;
                    env.set_field(me, DLC_RESET, env.function(F_DLC_RESET))?;
                    let reset = env.field(me, DLC_RESET)?;
                    env.call_function(reset as usize, &[])?;
                } else {
                    let we = env.field(me, WEAPONENTITY)?;
                    if Vm::truth(we) {
                        env.call(F_REMOVE, &[ent(we)])?;
                    }
                    env.set_field(me, WEAPONENTITY, 0)?;
                }
                set_origin(env, [0.0; 3])?;
                env.set_field_vec(me, ANGLES, [0.0; 3])?;
                env.set_field_float(me, FRAME, 0.0)?;
                env.set_field(me, VIEWMODELFORCLIENT, 0)?;
                let debug = |env: &mut RuleEnv, holder: u32, colour: [f32; 3], name: usize| -> anyhow::Result<()> {
                    if !Vm::truth(env.field(holder, EXTERIOR)?) {
                        let spawned = env.call(F_SPAWN, &[])?[0];
                        env.set_field(holder, EXTERIOR, spawned)?;
                    }
                    let marker = env.field(holder, EXTERIOR)?;
                    env.call(F_SETMODEL, &[ent(marker), env.string(S_EBOMB)])?;
                    env.set_field_vec(env.field(holder, EXTERIOR)?, COLORMOD, colour)?;
                    let marker = env.field(holder, EXTERIOR)?;
                    env.call(F_SETATTACHMENT, &[ent(marker), ent(me), env.string(name)])?;
                    Ok(())
                };
                let idx = tag(env, S_SHOT)?;
                if Vm::truth(idx) {
                    let at = env.call(F_GETTAGINFO, &[ent(me), [idx, 0, 0]])?;
                    env.set_field_vec(me, MOVEDIR, vec_of(at))?;
                    if env.global_true(G_DEBUG_TAGS) {
                        debug(env, me, [1.0, 0.0, 0.0], S_SHOT)?;
                    }
                } else {
                    warn(env, S_NO_SHOT)?;
                    env.set_field_vec(me, MOVEDIR, [0.0; 3])?;
                }
                let idx = tag(env, S_SHELL)?;
                if Vm::truth(idx) {
                    let at = env.call(F_GETTAGINFO, &[ent(me), [idx, 0, 0]])?;
                    env.set_field_vec(me, SPAWNORIGIN, vec_of(at))?;
                    if env.global_true(G_DEBUG_TAGS) {
                        let holder = env.field(me, EXTERIOR)?;
                        debug(env, holder, [1.0, 1.0, 0.0], S_SHELL)?;
                    }
                } else {
                    warn(env, S_NO_SHELL)?;
                    env.set_field_vec(me, SPAWNORIGIN, env.field_vec(me, MOVEDIR)?)?;
                }
                if Vm::truth(v_shot_idx) {
                    env.set_field_vec(me, OLDORIGIN, [0.0; 3])?;
                } else {
                    let name = if Vm::truth(env.field(me, WEAPONENTITY)?) { S_WEAPON } else { S_HANDLE };
                    let idx = tag(env, name)?;
                    if Vm::truth(idx) {
                        let movedir = env.field_vec(me, MOVEDIR)?;
                        let at = env.call(F_GETTAGINFO, &[ent(me), [idx, 0, 0]])?;
                        env.set_field_vec(me, OLDORIGIN, sub(movedir, vec_of(at)))?;
                    } else {
                        // No way to recover from this.
                        warn(env, S_NO_HANDLE)?;
                        env.set_field_vec(me, OLDORIGIN, [0.0; 3])?;
                    }
                }
                let viewer = env.call(F_AKIMBO_OWNER, &[ent(env.field(me, OWNER)?)])?[0];
                env.set_field(me, VIEWMODELFORCLIENT, viewer)?;
            }
        } else {
            env.set_field(me, MODEL, env.string(S_EMPTY)[0])?;
            env.set_field_float(me, CNT, 0.0)?;
            let we = env.field(me, WEAPONENTITY)?;
            if Vm::truth(we) {
                env.call(F_REMOVE, &[ent(we)])?;
            }
            env.set_field(me, WEAPONENTITY, 0)?;
            for k in [MOVEDIR, SPAWNORIGIN, OLDORIGIN] {
                env.set_field_vec(me, k, [0.0; 3])?;
            }
            for k in [ANIM_FIRE1, ANIM_FIRE2, ANIM_IDLE, ANIM_RELOAD] {
                env.set_field_vec(me, k, NO_ANIM)?;
            }
        }
        env.set_field_vec(me, VIEW_OFS, [0.0; 3])?;
        if env.field_float(me, MOVEDIR)? >= 0.0 {
            let v0 = env.field_vec(me, MOVEDIR)?;
            let akimbo = env.call(F_AKIMBO_ACTIVE, &[ent(env.field(me, OWNER)?)])?;
            let adjust = |env: &mut RuleEnv, visual: f32| env.call(F_SHOTORG_ADJUST, &[vec3(v0), arg(0.0), arg(visual), akimbo]);
            let shot = adjust(env, 0.0)?;
            env.set_field_vec(me, MOVEDIR, vec_of(shot))?;
            let shown = adjust(env, 1.0)?;
            env.set_field_vec(me, SHOTORG_VISUAL, vec_of(shown))?;
            let shown = adjust(env, 1.0)?;
            env.set_field_vec(me, VIEW_OFS, sub(vec_of(shown), v0))?;
        }
        // The casings' place moved by the same.
        env.set_field_vec(me, SPAWNORIGIN, add(env.field_vec(me, SPAWNORIGIN)?, env.field_vec(me, VIEW_OFS)?))?;
        if env.global_true(G_QCANIMATION) {
            // An instant switch.
            if env.field_float(me, STATE)? == STATE_READY {
                env.set_field_vec(me, ANGLES, [0.0; 3])?;
                view(env, env.field_vec(me, ANGLES)?)?;
                let o = qc_origin(env)?;
                set_origin(env, o)?;
            }
        } else {
            set_origin(env, env.field_vec(me, VIEW_OFS)?)?;
            let idle = env.field_vec(me, ANIM_IDLE)?;
            env.call(F_ANIM_SET, &[ent(me), vec3(idle), arg(1.0), arg(0.0), arg(1.0)])?;
        }
        for n in 0..=4 {
            env.set_field_float(me, MORPH + 3 * n, 0.0)?;
        }
    }
    let body = env.field(env.field(me, REALOWNER)?, BODY)?;
    env.set_field_float(me, EFFECTS, bitand(env.field_float(body, EFFECTS)?, BODY_EFFECTS))?;
    let owner = env.field(me, OWNER)?;
    env.set_field(me, COLORMAP, env.field(owner, COLORMAP)?)?;
    let viewer = env.call(F_AKIMBO_OWNER, &[ent(owner)])?;
    let alpha = env.call(F_PLAYER_ALPHA, &[ent(owner), viewer])?;
    env.set_field(me, ALPHA, alpha[0])?;
    let owner = env.field(me, OWNER)?;
    if Vm::truth(env.field(owner, GUNALPHA)?) {
        env.set_field_float(me, ALPHA, env.field_float(me, ALPHA)? * env.field_float(owner, GUNALPHA)?)?;
    }
    let we = env.field(me, WEAPONENTITY)?;
    if Vm::truth(we) {
        for k in [EFFECTS, ALPHA, COLORMAP] {
            env.set_field(env.field(me, WEAPONENTITY)?, k, env.field(me, k)?)?;
        }
    }
    env.set_field_vec(me, ANGLES, [0.0; 3])?;
    let qc = env.global_true(G_QCANIMATION) || env.field_float(me, WFRAME)? >= FRAME_MELEE;
    let state = env.field_float(me, STATE)?;
    let switching = !env.global_true(G_INTERMISSION) && env.global_true(G_SWITCHDELAY);
    // Lowered by `f` (0 up, 1 down), and placed for it.
    let lowered = |env: &mut RuleEnv, f: f32| -> anyhow::Result<Option<[u32; 3]>> {
        let mut angles = env.field_vec(me, ANGLES)?;
        angles[0] = -90.0 * f * f;
        env.set_field_vec(me, ANGLES, angles)?;
        if qc {
            view(env, env.field_vec(me, ANGLES)?)?;
            let o = qc_origin(env)?;
            set_origin(env, o)?;
        }
        done(env)
    };
    // How far the switch is: `(weapon_nextthink - time) * g_weaponratefactor
    // * (1 / weapon_rate_factor_for(owner)) / g_balance_weaponswitchdelay`.
    let switched = |env: &mut RuleEnv| -> anyhow::Result<f32> {
        let owner = env.field(me, OWNER)?;
        let left = (env.field_float(owner, WEAPON_NEXTTHINK)? - time) * env.global_float(G_RATEFACTOR);
        let rate = float_of(env.call(F_RATE_FACTOR_FOR, &[ent(env.field(me, OWNER)?)])?);
        Ok(left * (1.0 / rate) / env.global_float(G_SWITCHDELAY))
    };
    if state == STATE_RAISE && switching {
        let f = switched(env)?;
        return lowered(env, f);
    }
    if state == STATE_DROP && switching {
        let f = 1.0 - switched(env)?;
        return lowered(env, f);
    }
    if state == STATE_CLEAR {
        return lowered(env, 1.0);
    }
    if !qc {
        return done(env);
    }
    // Between morphs `n - 1` and `n`.
    for n in 1..=4 {
        let owner = env.field(me, OWNER)?;
        if time < env.field_float(owner, MORPH + 3 * n)? {
            let from = |k: usize| MORPH + 3 * (n - 1) + k;
            let to = |k: usize| MORPH + 3 * n + k;
            let start = env.field_float(owner, from(0))?;
            let f = (time - start) / (env.field_float(owner, to(0))? - env.field_float(owner, from(0))?);
            let f = 1.0 - float_of(env.call(F_POW, &[arg(1.0 - f), arg(3.0)])?);
            let owner = env.field(me, OWNER)?;
            let angles = add(mul(env.field_vec(owner, from(1))?, 1.0 - f), mul(env.field_vec(owner, to(1))?, f));
            env.set_field_vec(me, ANGLES, angles)?;
            let origin = add(mul(env.field_vec(owner, from(2))?, 1.0 - f), mul(env.field_vec(owner, to(2))?, f));
            set_origin(env, origin)?;
            return done(env);
        }
    }
    // A new idle morph.
    let owner = env.field(me, OWNER)?;
    env.set_field_float(owner, MORPH, time)?;
    env.set_field_vec(owner, MORPH + 1, env.field_vec(me, ANGLES)?)?;
    env.set_field_vec(owner, MORPH + 2, env.field_vec(me, ORIGIN)?)?;
    // Morph `n` at `at`, its angles a random vector times `scale`, plus
    // `offset` if any (none: `'0 0 0'`).
    let morph = |env: &mut RuleEnv, n: usize, at: f32, angles: Option<(f32, Option<[f32; 3]>)>| -> anyhow::Result<()> {
        let k = MORPH + 3 * n;
        env.set_field_float(env.field(me, OWNER)?, k, at)?;
        let angles = match angles {
            Some((scale, offset)) => {
                let r = mul(vec_of(env.call(F_RANDOMVEC, &[])?), scale);
                offset.map_or(r, |offset| add(r, offset))
            }
            None => [0.0; 3],
        };
        env.set_field_vec(env.field(me, OWNER)?, k + 1, angles)?;
        view(env, env.field_vec(env.field(me, OWNER)?, k + 1)?)?;
        let o = qc_origin(env)?;
        env.set_field_vec(env.field(me, OWNER)?, k + 2, o)?;
        Ok(())
    };
    let r = float_of(env.call(F_RANDOM, &[])?);
    let t;
    if r < 0.1 {
        // The gun turned left, to look at it.
        t = 2.0f32;
        morph(env, 1, time + t * 0.2, Some((3.0, Some([-5.0, 30.0, 0.0]))))?;
        morph(env, 2, time + t * 0.6, Some((3.0, Some([-5.0, 30.0, 0.0]))))?;
        morph(env, 3, time + t, None)?;
    } else if r < 0.2 {
        // Raised a bit.
        t = 2.0;
        morph(env, 1, time + t * 0.2, Some((3.0, Some([30.0, -10.0, 0.0]))))?;
        morph(env, 2, time + t * 0.5, Some((3.0, Some([30.0, -10.0, 5.0]))))?;
        morph(env, 3, time + t, None)?;
    } else if r < 0.3 {
        // Tweaked a bit.
        t = 5.0;
        morph(env, 1, time + t * 0.3, Some((6.0, None)))?;
        morph(env, 2, time + t * 0.7, Some((6.0, None)))?;
        morph(env, 3, time + t, None)?;
    } else {
        // Held mostly steady.
        t = float_of(env.call(F_RANDOM, &[])?) * 6.0 + 4.0;
        morph(env, 1, time + t * 0.2, Some((1.0, None)))?;
        morph(env, 2, time + t * 0.5, Some((1.0, None)))?;
        morph(env, 3, time + t * 0.7, Some((1.0, None)))?;
    }
    morph(env, 4, time + t, None)?;
    done(env)
}

/// `akimbo_weapon_frame` (`server/akimbo.qc`), each frame of a living
/// player: its akimbo ghosts 2 and 3, each holding the player's weapon
/// if the player has a second (third) one of it. A ghost follows the
/// player's switch when it can (else holds nothing), takes the player's
/// state (ammunition, fire buttons, health, view, place...), is set up
/// with the weapon the first time (model, raise), and runs its weapon's
/// frame with the player's weapons; the ammunition it spent goes back to
/// the player. A ghost without the weapon is hidden. Switched by
/// `sv_rust_akimbo_weapon_frame`.
pub(super) const AKIMBO_WEAPON_FRAME: Rule = Rule {
    function: "akimbo_weapon_frame",
    cvar: "sv_rust_akimbo_weapon_frame",
    code: 0x750dfd9cde5da902,
    parms: &[],
    returns: 0,
    fields: &[
        "switchweapon",
        "weaponentity",
        "weapon",
        "ltime",
        "ammo_shells",
        "ammo_cells",
        "ammo_nails",
        "ammo_rockets",
        "button0",
        "button3",
        "deadflag",
        "colormap",
        "effects",
        "alpha",
        "health",
        "v_angle",
        "angles",
        "origin",
        "cnt",
        "items",
        "weapons",
        "weapons_extra",
        "modelindex",
        "owner",
        "cvar_cl_gunalpha",
        "state",
        "think",
    ],
    globals: &["self", "g_balance_weaponswitchdelay"],
    calls: &[
        "akimbo_ghost_get_if_exists",
        "akimbo_weapon_have",
        "akimbo_ghost_get",
        "weapon_frame",
        "weapon_model_spawn",
        "weapon_setup",
        "weapon_thinkf",
        "weapon_ready",
        "akimbo_ghost_hide",
    ],
    strings: &[],
    run: RuleRun::Acts(akimbo_weapon_frame),
};

/// `void(void)`. `self` is left on the last ghost run between the two
/// ghosts, as the program leaves it, so the second ghost's set-up clears
/// the first ghost's weapon's `cnt` (`prevself`); `self` is the player
/// again at the end. The fields go across bit for bit.
fn akimbo_weapon_frame(env: &mut RuleEnv, _: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    const SWITCHWEAPON: usize = 0;
    const WEAPONENTITY: usize = 1;
    const WEAPON: usize = 2;
    const LTIME: usize = 3;
    const AMMO_SHELLS: usize = 4;
    const AMMO_ROCKETS: usize = 7;
    const BUTTON0: usize = 8;
    const BUTTON3: usize = 9;
    const DEADFLAG: usize = 10;
    const COLORMAP: usize = 11;
    const EFFECTS: usize = 12;
    const ALPHA: usize = 13;
    const HEALTH: usize = 14;
    const V_ANGLE: usize = 15;
    const ANGLES: usize = 16;
    const ORIGIN: usize = 17;
    const CNT: usize = 18;
    const ITEMS: usize = 19;
    const WEAPONS: usize = 20;
    const WEAPONS_EXTRA: usize = 21;
    const MODELINDEX: usize = 22;
    const OWNER: usize = 23;
    const CVAR_CL_GUNALPHA: usize = 24;
    const STATE: usize = 25;
    const THINK: usize = 26;
    const G_SELF: usize = 0;
    const G_SWITCHDELAY: usize = 1;
    const F_GHOST_IF_EXISTS: usize = 0;
    const F_WEAPON_HAVE: usize = 1;
    const F_GHOST_GET: usize = 2;
    const F_WEAPON_FRAME: usize = 3;
    const F_MODEL_SPAWN: usize = 4;
    const F_WEAPON_SETUP: usize = 5;
    const F_THINKF: usize = 6;
    const F_WEAPON_READY: usize = 7;
    const F_GHOST_HIDE: usize = 8;
    /// The ghosts run, by number (`2` and `3`; `0` holds the weapons).
    const GHOSTS: [f32; 2] = [2.0, 3.0];
    /// `WEAPON_STATE_RAISE`.
    const STATE_RAISE: f32 = 1.0;
    /// `WEAPON_FRAME_IDLE`.
    const FRAME_IDLE: f32 = 2.0;
    /// The fields a ghost takes from its player (floats, then vectors);
    /// the ammunition (from `AMMO_SHELLS` to `AMMO_ROCKETS`) also goes
    /// back.
    const TAKEN: [usize; 14] = [LTIME, AMMO_SHELLS, AMMO_SHELLS + 1, AMMO_SHELLS + 2, AMMO_ROCKETS, BUTTON0, BUTTON3, DEADFLAG, COLORMAP, EFFECTS, ALPHA, HEALTH, CNT, ITEMS];

    let pl = env.global(G_SELF);
    let have = |env: &mut RuleEnv, weapon: u32, i: f32| -> anyhow::Result<bool> {
        Ok(Vm::truth(env.call(F_WEAPON_HAVE, &[ent(pl), [weapon, 0, 0], arg(i)])?[0]))
    };
    for i in GHOSTS {
        let mut ghost = env.call(F_GHOST_IF_EXISTS, &[ent(pl), arg(i)])?[0];
        let weapon = if Vm::truth(ghost) {
            let switch = env.field(ghost, SWITCHWEAPON)?;
            if f32::from_bits(switch) != env.field_float(pl, SWITCHWEAPON)? {
                if have(env, switch, i)? {
                    env.set_field(ghost, SWITCHWEAPON, env.field(pl, SWITCHWEAPON)?)?;
                } else {
                    env.set_field_float(ghost, SWITCHWEAPON, 0.0)?;
                }
            }
            if Vm::truth(env.field(ghost, WEAPONENTITY)?) { env.field(ghost, WEAPON)? } else { env.field(pl, WEAPON)? }
        } else {
            env.field(pl, WEAPON)?
        };
        let prevself = env.global(G_SELF);
        if !(Vm::truth(weapon) && have(env, weapon, i)?) {
            if Vm::truth(ghost) && Vm::truth(env.field(ghost, WEAPONENTITY)?) {
                env.call(F_GHOST_HIDE, &[ent(ghost)])?;
            }
            continue;
        }
        if !Vm::truth(ghost) {
            ghost = env.call(F_GHOST_GET, &[ent(pl), arg(i)])?[0];
        }
        env.set_global(G_SELF, ghost);
        let me = |env: &RuleEnv| env.global(G_SELF);
        for k in TAKEN {
            env.set_field(me(env), k, env.field(pl, k)?)?;
        }
        for k in [V_ANGLE, ANGLES, ORIGIN] {
            env.set_field_vec(me(env), k, env.field_vec(pl, k)?)?;
        }
        if !Vm::truth(env.field(me(env), WEAPONENTITY)?) {
            env.set_field(me(env), WEAPON, weapon)?;
            env.set_field(me(env), SWITCHWEAPON, weapon)?;
            env.set_field(me(env), MODELINDEX, env.field(pl, MODELINDEX)?)?;
            env.set_field(me(env), OWNER, pl)?;
            env.set_field(me(env), CVAR_CL_GUNALPHA, env.field(pl, CVAR_CL_GUNALPHA)?)?;
            env.call(F_MODEL_SPAWN, &[])?;
            env.set_field_float(env.field(me(env), WEAPONENTITY)?, STATE, STATE_RAISE)?;
            env.call(F_WEAPON_SETUP, &[[env.field(me(env), WEAPON)?, 0, 0]])?;
            // The weapon entity's own think, run at once.
            let weaponentity = env.field(me(env), WEAPONENTITY)?;
            env.set_global(G_SELF, weaponentity);
            let think = env.field(weaponentity, THINK)?;
            env.call_function(think as usize, &[])?;
            env.set_global(G_SELF, ghost);
            let ready = env.function(F_WEAPON_READY);
            env.call(F_THINKF, &[arg(FRAME_IDLE), [env.global(G_SWITCHDELAY), 0, 0], [ready, 0, 0]])?;
            env.set_field_float(env.field(prevself, WEAPONENTITY)?, CNT, 0.0)?;
        }
        // Its weapon's frame with the player's weapons.
        let (weapons, extra) = (env.field(me(env), WEAPONS)?, env.field(me(env), WEAPONS_EXTRA)?);
        env.set_field(me(env), WEAPONS, env.field(pl, WEAPONS)?)?;
        env.set_field(me(env), WEAPONS_EXTRA, env.field(pl, WEAPONS_EXTRA)?)?;
        env.call(F_WEAPON_FRAME, &[])?;
        env.set_field(me(env), WEAPONS, weapons)?;
        env.set_field(me(env), WEAPONS_EXTRA, extra)?;
        for k in AMMO_SHELLS..=AMMO_ROCKETS {
            env.set_field(pl, k, env.field(me(env), k)?)?;
        }
    }
    env.set_global(G_SELF, pl);
    Ok(Some([env.vm.globals[0]; 3]))
}


/// `weapon_thinkf` (`server/weapon.qc`): a weapon's next step, which
/// every firing, reload and switch goes through. It shows the step's
/// frame (the weapon model's animation, or with `sv_qcweaponanimation`
/// and for melee frames the morphs the client draws), schedules the
/// step's function after its time scaled by the rate factor, and plays
/// the player body's attack animation. Switched by
/// `sv_rust_weapon_thinkf`.
pub(super) const WEAPON_THINKF: Rule = Rule {
    function: "weapon_thinkf",
    cvar: "sv_rust_weapon_thinkf",
    code: 0x7b91af44b3663559,
    parms: &[1, 1, 1],
    returns: 0,
    fields: &[
        "weaponentity",
        "wframe",
        "weapon_morph0time",
        "weapon_morph0angles",
        "weapon_morph0origin",
        "weapon_morph1time",
        "weapon_morph1angles",
        "weapon_morph1origin",
        "weapon_morph2time",
        "weapon_morph2angles",
        "weapon_morph2origin",
        "weapon_morph3time",
        "weapon_morph3angles",
        "weapon_morph3origin",
        "weapon_morph4time",
        "weapon_morph4angles",
        "weapon_morph4origin",
        "angles",
        "origin",
        "view_ofs",
        "frame",
        "anim_idle",
        "anim_fire1",
        "anim_fire2",
        "anim_reload",
        "weapon_think",
        "state",
        "weapon_nextthink",
        "crouch",
        "body",
        "anim_melee2",
        "animstate_endtime",
    ],
    globals: &[
        "self",
        "time",
        "frametime",
        "v_forward",
        "v_right",
        "v_up",
        "sv_qcweaponanimation",
        "weapon_offset",
        "weapon_adjust",
        "g_weaponratefactor",
        "sv_qcanimation_melee_morph1angles",
        "sv_qcanimation_melee_morph1origin",
        "sv_qcanimation_melee_morph2angles",
        "sv_qcanimation_melee_morph2origin",
        "sv_qcanimation_melee2_morph1angles",
        "sv_qcanimation_melee2_morph1origin",
        "sv_qcanimation_melee2_morph2angles",
        "sv_qcanimation_melee2_morph2origin",
        ".anim_melee",
        ".anim_shoot",
        ".anim_duckidle",
    ],
    calls: &[
        "makevectors",
        "anim_set",
        "weapon_ready",
        "backtrace",
        "weapon_rate_factor",
        "player_body_animation_set",
        "plugin_chain_weapon_animation_is_melee",
    ],
    strings: &["Tried to override initial weapon think function - should this really happen?"],
    run: RuleRun::Acts(weapon_thinkf),
};

/// `void(float fr, float t, void() func)`: `fr` a `WEAPON_FRAME_*`
/// (`-1` keeps the weapon entity's frame), `t` the step's time in
/// seconds, `func` the step's function. `v_forward`, `v_right` and
/// `v_up` are given back as they were. Each value is computed as the
/// program does, in its order (`(t * 0.1) + time`, a vector's parts one
/// by one), so the floats match to the bit.
fn weapon_thinkf(env: &mut RuleEnv, a: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    const WEAPONENTITY: usize = 0;
    const WFRAME: usize = 1;
    /// `weapon_morph<n>time`, `angles` and `origin` are
    /// `MORPH + 3 * n + 0, 1, 2`.
    const MORPH: usize = 2;
    const ANGLES: usize = 17;
    const ORIGIN: usize = 18;
    const VIEW_OFS: usize = 19;
    const FRAME: usize = 20;
    /// `anim_idle`, `anim_fire1`, `anim_fire2`, `anim_reload`, by frame
    /// (`IDLE`, `FIRE1`, `FIRE2`, `RELOAD`).
    const ANIM_IDLE: usize = 21;
    const ANIM_FIRE1: usize = 22;
    const ANIM_FIRE2: usize = 23;
    const ANIM_RELOAD: usize = 24;
    const WEAPON_THINK: usize = 25;
    const STATE: usize = 26;
    const WEAPON_NEXTTHINK: usize = 27;
    const CROUCH: usize = 28;
    const BODY: usize = 29;
    const ANIM_MELEE2: usize = 30;
    const ANIMSTATE_ENDTIME: usize = 31;
    const G_SELF: usize = 0;
    const G_TIME: usize = 1;
    const G_FRAMETIME: usize = 2;
    const G_V_FORWARD: usize = 3;
    const G_V_RIGHT: usize = 4;
    const G_V_UP: usize = 5;
    const G_QCANIMATION: usize = 6;
    const G_WEAPON_OFFSET: usize = 7;
    const G_WEAPON_ADJUST: usize = 8;
    const G_RATEFACTOR: usize = 9;
    /// `sv_qcanimation_melee_morph1angles`, `…1origin`, `…2angles`,
    /// `…2origin`, then the same of `melee2`.
    const G_MELEE: usize = 10;
    const G_MELEE2: usize = 14;
    const G_ANIM_MELEE: usize = 18;
    const G_ANIM_SHOOT: usize = 19;
    const G_ANIM_DUCKIDLE: usize = 20;
    const F_MAKEVECTORS: usize = 0;
    const F_ANIM_SET: usize = 1;
    const F_WEAPON_READY: usize = 2;
    const F_BACKTRACE: usize = 3;
    const F_RATE_FACTOR: usize = 4;
    const F_BODY_ANIMATION_SET: usize = 5;
    const F_IS_MELEE: usize = 6;
    const S_OVERRIDE: usize = 0;
    // `WEAPON_FRAME_*`.
    const DONTCHANGE: f32 = -1.0;
    const FIRE1: f32 = 0.0;
    const FIRE2: f32 = 1.0;
    const IDLE: f32 = 2.0;
    const RELOAD: f32 = 3.0;
    const MELEE: f32 = 4.0;
    const MELEE2: f32 = 5.0;
    /// `WEAPON_STATE_RAISE`.
    const STATE_RAISE: f32 = 1.0;

    let (mut fr, mut t, func) = (f32::from_bits(a[0][0]), f32::from_bits(a[1][0]), a[2][0]);
    let me = env.global(G_SELF);
    let time = env.global_float(G_TIME);
    let restartanim = if fr == DONTCHANGE {
        fr = env.field_float(env.field(me, WEAPONENTITY)?, WFRAME)?;
        false
    } else {
        fr != IDLE
    };
    let saved = [G_V_FORWARD, G_V_RIGHT, G_V_UP].map(|k| env.global_vec(k));
    let we = env.field(me, WEAPONENTITY)?;
    if Vm::truth(we) {
        env.set_field_float(we, WFRAME, fr)?;
        if env.global_true(G_QCANIMATION) || fr >= MELEE {
            if fr != IDLE {
                // Morph `n`: its angles, time and the weapon's place
                // seen from them (`QCWEAPONANIMATION_ORIGIN`, plus
                // `add`).
                let morph = |env: &mut RuleEnv, n: usize, angles: [f32; 3], at: f32, add: Option<[f32; 3]>| -> anyhow::Result<()> {
                    let k = MORPH + 3 * n;
                    env.set_field_vec(me, k + 1, angles)?;
                    env.set_field_float(me, k, at)?;
                    let [x, y, z] = env.field_vec(me, k + 1)?;
                    let view = [0, 1, 2].map(|i| x * [-1.0, 0.0, 0.0][i] + y * [0.0, 1.0, 0.0][i] + z * [0.0, 0.0, 1.0][i]);
                    env.call(F_MAKEVECTORS, &[vec3(view)])?;
                    let we = env.field(me, WEAPONENTITY)?;
                    let mut origin = if env.global_true(G_QCANIMATION) {
                        let (o, v) = (env.global_vec(G_WEAPON_OFFSET), env.field_vec(we, VIEW_OFS)?);
                        let (f, r, u, adj) = (env.global_vec(G_V_FORWARD), env.global_vec(G_V_RIGHT), env.global_vec(G_V_UP), env.global_vec(G_WEAPON_ADJUST));
                        let (p, q, s) = (o[0] + v[0], o[1] + v[1], o[2] + v[2]);
                        [0, 1, 2].map(|i| ((p * f[i] - q * r[i]) + s * u[i]) + adj[i])
                    } else {
                        env.field_vec(we, VIEW_OFS)?
                    };
                    if let Some(add) = add {
                        origin = [0, 1, 2].map(|i| origin[i] + add[i]);
                    }
                    env.set_field_vec(me, k + 2, origin)
                };
                env.set_field_float(me, MORPH, time)?;
                env.set_field_vec(me, MORPH + 1, env.field_vec(we, ANGLES)?)?;
                env.set_field_vec(me, MORPH + 2, env.field_vec(we, ORIGIN)?)?;
                for n in 1..=4 {
                    morph(env, n, [0.0; 3], time + t, None)?;
                }
                if fr == FIRE1 || fr == FIRE2 {
                    let pitch = if fr == FIRE1 { 5.0 } else { 10.0 };
                    morph(env, 1, [pitch, 0.0, 0.0], time + t * 0.1, None)?;
                    // The idle effect, delayed.
                    env.set_field_float(me, MORPH + 3 * 4, time + t + 1.0)?;
                } else if fr == RELOAD {
                    morph(env, 1, [-10.0, 40.0, 0.0], time + t * 0.05, None)?;
                    morph(env, 2, [-10.0, 40.0, 5.0], time + t * 0.15, None)?;
                    morph(env, 3, [-10.0, 40.0, 0.0], time + t * 0.25, None)?;
                } else if fr == MELEE || fr == MELEE2 {
                    let g = if fr == MELEE { G_MELEE } else { G_MELEE2 };
                    morph(env, 1, env.global_vec(g), time + t * 0.25, Some(env.global_vec(g + 1)))?;
                    morph(env, 2, env.global_vec(g + 2), time + t * 0.65, Some(env.global_vec(g + 3)))?;
                }
            }
        } else {
            // Another frame (or none) keeps the animation `'0 0 0'`.
            let anim = [(IDLE, ANIM_IDLE), (FIRE1, ANIM_FIRE1), (FIRE2, ANIM_FIRE2), (RELOAD, ANIM_RELOAD)]
                .into_iter()
                .find(|&(f, _)| f == fr)
                .map(|(_, k)| env.field_vec(we, k))
                .transpose()?
                .unwrap_or([0.0; 3]);
            let anim = [anim[0], anim[1], anim[2] * env.global_float(G_RATEFACTOR)];
            let restart = arg(if restartanim { 1.0 } else { 0.0 });
            env.call(F_ANIM_SET, &[ent(we), vec3(anim), arg(if restartanim { 0.0 } else { 1.0 }), restart, restart])?;
        }
        let we = env.field(me, WEAPONENTITY)?;
        let inner = env.field(we, WEAPONENTITY)?;
        if Vm::truth(inner) {
            env.set_field_float(inner, FRAME, env.field_float(we, FRAME)? + 1.0)?;
        }
    }
    for (k, v) in [G_V_FORWARD, G_V_RIGHT, G_V_UP].into_iter().zip(saved) {
        env.set_global_vec(k, v);
    }
    let ready = env.function(F_WEAPON_READY);
    let think = env.field(me, WEAPON_THINK)?;
    if think == ready && func != ready && env.field_float(env.field(me, WEAPONENTITY)?, STATE)? == STATE_RAISE {
        env.call(F_BACKTRACE, &[env.string(S_OVERRIDE)])?;
    }
    t *= f32::from_bits(env.call(F_RATE_FACTOR, &[])?[0]);
    if env.field(me, WEAPON_THINK)? == ready {
        env.set_field_float(me, WEAPON_NEXTTHINK, time)?;
    }
    let next = env.field_float(me, WEAPON_NEXTTHINK)?;
    let slack = env.global_float(G_FRAMETIME) * 1.5;
    if next < time - slack || next > time + slack {
        env.set_field_float(me, WEAPON_NEXTTHINK, time)?;
    }
    env.set_field_float(me, WEAPON_NEXTTHINK, env.field_float(me, WEAPON_NEXTTHINK)? + t)?;
    env.set_field(me, WEAPON_THINK, func)?;
    // The body's attack animation; it stands the player up, so not
    // while crouching unless the body holds the weapon.
    let body_weapon = |env: &RuleEnv| -> anyhow::Result<bool> { Ok(Vm::truth(env.field(env.field(me, BODY)?, WEAPONENTITY)?)) };
    if !(restartanim && Vm::truth(t.to_bits()) && (!env.field_true(me, CROUCH)? || body_weapon(env)?)) {
        return Ok(Some([env.vm.globals[0]; 3]));
    }
    let body_anim = |env: &mut RuleEnv, g: usize, group: f32| -> anyhow::Result<()> {
        let anim = env.global_vec(g);
        env.call(F_BODY_ANIMATION_SET, &[ent(me), vec3(anim), arg(0.0), arg(1.0), arg(1.0), arg(group)])?;
        Ok(())
    };
    if fr == MELEE2 {
        let anim = env.field_vec(me, ANIM_MELEE2)?;
        env.call(F_ANIM_SET, &[ent(env.field(me, BODY)?), vec3(anim), arg(0.0), arg(1.0), arg(1.0)])?;
    } else if fr == MELEE || Vm::truth(env.call(F_IS_MELEE, &[arg(fr)])?[0]) {
        body_anim(env, G_ANIM_MELEE, 1.0)?;
        let body = env.field(me, BODY)?;
        if Vm::truth(body) {
            env.set_field_float(body, ANIMSTATE_ENDTIME, time + t)?;
        }
        if fr != MELEE {
            env.set_field_float(me, MORPH, time)?;
            env.set_field_float(me, MORPH + 3, time + t * 0.25)?;
            env.set_field_float(me, MORPH + 6, time + t * 0.65)?;
        }
    } else {
        body_anim(env, G_ANIM_SHOOT, 1.0)?;
    }
    if body_weapon(env)? && env.field_true(me, CROUCH)? {
        body_anim(env, G_ANIM_DUCKIDLE, 2.0)?;
    }
    Ok(Some([env.vm.globals[0]; 3]))
}

