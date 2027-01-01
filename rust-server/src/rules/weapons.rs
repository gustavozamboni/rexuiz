//! Weapons: the small lookups every weapon frame makes many times
//! (`common/weapon.qc`, `server/akimbo.qc`, `server/weapon/melee.qc`).
//! Those read the game and change nothing, so compare mode checks them
//! call by call. And the weapon's frame (`weapon_frame`, `weapon_action`
//! in `server/weapon.qc`), which acts: checked by the lockstep games.

use super::{arg, ent, float, qdiv, vec3};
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
        Ok(qdiv(left * qdiv(1.0, rate), env.global_float(G_SWITCHDELAY)))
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
            let f = qdiv(time - start, env.field_float(owner, to(0))? - env.field_float(owner, from(0))?);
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

/// `weapon_model_exterior_think` (`server/weapon/model.qc`), each frame
/// of each player's exterior weapon model (the gun the others see):
/// removed once its owner has another, emptied while its owner is
/// really dead, set up again (`weapon_model_exterior_dlc_reset`) when
/// the owner's weapon, body model or death state changes, then coloured
/// as its owner and turned: by `sv_qcanimation_melee_exterior` along
/// the melee morphs, or back to its resting angles. Switched by
/// `sv_rust_weapon_model_exterior`.
pub(super) const WEAPON_MODEL_EXTERIOR_THINK: Rule = Rule {
    function: "weapon_model_exterior_think",
    cvar: "sv_rust_weapon_model_exterior",
    code: 0xaf13cab48eb04727,
    parms: &[],
    returns: 0,
    fields: &[
        "nextthink",
        "owner",
        "exteriorweaponentity",
        "deadflag",
        "model",
        "cnt",
        "weapon",
        "dmg",
        "body",
        "modelindex_lod0",
        "dlc_reset",
        "effects",
        "realowner",
        "colormap",
        "weaponentity",
        "wframe",
        "frame",
        "anim_melee",
        "anim_shoot",
        "weapon_morph0time",
        "weapon_morph1time",
        "weapon_morph2time",
        "angles",
        "oldorigin",
    ],
    globals: &["self", "time", "DEAD_RESPAWNING", "sv_qcanimation_melee_exterior"],
    calls: &["remove", "akimbo_owner", "weapon_model_exterior_dlc_reset", "bound"],
    strings: &[""],
    run: RuleRun::Acts(weapon_model_exterior_think),
};

/// `void(void)`, `self` the exterior weapon model. The melee turn is
/// computed as the program does (`bound` called, the vector multiplied
/// part by part), so the floats match to the bit.
fn weapon_model_exterior_think(env: &mut RuleEnv, _: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    const NEXTTHINK: usize = 0;
    const OWNER: usize = 1;
    const EXTERIOR: usize = 2;
    const DEADFLAG: usize = 3;
    const MODEL: usize = 4;
    const CNT: usize = 5;
    const WEAPON: usize = 6;
    const DMG: usize = 7;
    const BODY: usize = 8;
    const MODELINDEX_LOD0: usize = 9;
    const DLC_RESET: usize = 10;
    const EFFECTS: usize = 11;
    const REALOWNER: usize = 12;
    const COLORMAP: usize = 13;
    const WEAPONENTITY: usize = 14;
    const WFRAME: usize = 15;
    const FRAME: usize = 16;
    const ANIM_MELEE: usize = 17;
    const ANIM_SHOOT: usize = 18;
    const MORPH0TIME: usize = 19;
    const MORPH1TIME: usize = 20;
    const MORPH2TIME: usize = 21;
    const ANGLES: usize = 22;
    const OLDORIGIN: usize = 23;
    const G_SELF: usize = 0;
    const G_TIME: usize = 1;
    const G_DEAD_RESPAWNING: usize = 2;
    const G_MELEE_EXTERIOR: usize = 3;
    const F_REMOVE: usize = 0;
    const F_AKIMBO_OWNER: usize = 1;
    const F_DLC_RESET: usize = 2;
    const F_BOUND: usize = 3;
    const S_EMPTY: usize = 0;
    /// `VM_EF_ADDITIVE | VM_EF_RED | VM_EF_BLUE | VM_EF_LOWPRECISION |
    /// VM_EF_FULLBRIGHT`.
    const BODY_EFFECTS: i32 = 4195040;
    /// `WEAPON_FRAME_MELEE`, `WEAPON_FRAME_FIRE2`, `WEAPON_MELEE`.
    const FRAME_MELEE: f32 = 4.0;
    const FRAME_FIRE2: f32 = 1.0;
    const WEAPON_MELEE: f32 = 19.0;

    let me = env.global(G_SELF);
    let time = env.global_float(G_TIME);
    env.set_field_float(me, NEXTTHINK, time)?;
    if env.field(env.field(me, OWNER)?, EXTERIOR)? != me {
        env.call(F_REMOVE, &[ent(me)])?;
        return Ok(Some([env.vm.globals[0]; 3]));
    }
    // `PLAYER_REALLY_DEAD(self.owner)`.
    let dead = env.field_float(env.field(me, OWNER)?, DEADFLAG)?;
    if dead > 0.0 && dead <= env.global_float(G_DEAD_RESPAWNING) {
        env.set_field(me, MODEL, env.string(S_EMPTY)[0])?;
        return Ok(Some([env.vm.globals[0]; 3]));
    }
    let o = env.field(me, OWNER)?;
    let ao = env.call(F_AKIMBO_OWNER, &[ent(o)])?[0];
    let lod = |env: &RuleEnv| -> anyhow::Result<f32> { env.field_float(env.field(ao, BODY)?, MODELINDEX_LOD0) };
    // Checked in the program's order, each test only when the last one
    // did not already decide.
    let changed = env.field_float(me, CNT)? != env.field_float(o, WEAPON)?
        || env.field_float(me, DMG)? != lod(env)?
        || env.field_float(me, DEADFLAG)? != env.field_float(o, DEADFLAG)?;
    if changed {
        env.set_field(me, CNT, env.field(o, WEAPON)?)?;
        env.set_field_float(me, DMG, lod(env)?)?;
        env.set_field(me, DEADFLAG, env.field(o, DEADFLAG)?)?;
        env.set_field(me, DLC_RESET, env.function(F_DLC_RESET))?;
        let reset = env.field(me, DLC_RESET)?;
        env.call_function(reset as usize, &[])?;
    }
    let body = env.field(env.field(me, REALOWNER)?, BODY)?;
    env.set_field_float(me, EFFECTS, bitand(env.field_float(body, EFFECTS)?, BODY_EFFECTS))?;
    env.set_field(me, COLORMAP, env.field(o, COLORMAP)?)?;
    let wi = env.field(o, WEAPONENTITY)?;
    let melee = env.field_float(wi, WFRAME)? == FRAME_MELEE
        || (env.field_float(o, WEAPON)? == WEAPON_MELEE && env.field_float(wi, FRAME)? == FRAME_FIRE2);
    if !melee {
        env.set_field_vec(me, ANGLES, env.field_vec(me, OLDORIGIN)?)?;
    } else if env.field_vec(ao, ANIM_MELEE)? == env.field_vec(ao, ANIM_SHOOT)? {
        let t1 = env.field_float(o, MORPH1TIME)?;
        let f = if time < t1 {
            qdiv(time - env.field_float(o, MORPH0TIME)?, t1 - env.field_float(o, MORPH0TIME)?)
        } else {
            1.0 - qdiv(time - t1, env.field_float(o, MORPH2TIME)? - t1)
        };
        let f = f32::from_bits(env.call(F_BOUND, &[arg(0.0), arg(f), arg(1.0)])?[0]);
        let v = env.global_vec(G_MELEE_EXTERIOR);
        env.set_field_vec(me, ANGLES, [v[0] * f, v[1] * f, v[2] * f])?;
    }
    Ok(Some([env.vm.globals[0]; 3]))
}

/// `bullet` (`server/bullet.qc`), every shotgun pellet, machine gun and
/// rifle bullet: a projectile, or with `bullet_hit_scan` a trace along
/// its whole flight (falling with `gravityfactor`, through warpzones and,
/// while it can leave them, through walls and bodies), hitting what it
/// meets on the way. Switched by `sv_rust_bullet`.
pub(super) const BULLET: Rule = Rule {
    function: "bullet",
    cvar: "sv_rust_bullet",
    code: 0xbc3dc4ae8d109025,
    parms: &[3, 3, 3, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1],
    returns: 0,
    fields: &[
        "owner",
        "clipgroup",
        "existsonlyfor",
        "classname",
        "think",
        "nextthink",
        "touch",
        "velocity",
        "oldvelocity",
        "oldorigin",
        "wframe",
        "gravity",
        "origin",
        "armorvalue",
        "dmg_radius",
    ],
    globals: &[
        "self",
        "bullet_hit_scan",
        "g_antilag_bullets_time",
        "g_projectile_use_clipgroup",
        "entity_per_player_entities",
        "g_ballistics_materialconstant",
        "bullet_projectile",
        "time",
        "bullet_trace_callback_ent",
        "bullet_trace_callback_eff",
        "warpzone_trace_toss_velocity",
        "trace_fraction",
        "trace_endpos",
        "trace_ent",
        "other",
        "warpzone_trace_transform",
    ],
    calls: &[
        "spawn",
        "akimbo_owner",
        "clienttype",
        "projectile",
        "stdproc_remove",
        "bullet_touch",
        "projectile_setup",
        "randomvec",
        "weapon_setup_projectile_velocity",
        "warpzone_trace_toss_trough_zone",
        "warpzone_trace_line_trough_zone",
        "warpzone_transform_velocity",
        "bullet_trace_callback",
        "setorigin",
        "projectile_no_impact_check",
        "bullet_hit",
        "bullet_leave_solid",
        "bullet_leave_solid_think",
        "remove",
    ],
    strings: &["bullet"],
    run: RuleRun::Acts(bullet),
};

/// `void(vector start, vector start_visual, vector dir, float spread,
/// float pSpeed, float lifetime, float _damage, float headshotbonus, float
/// force, float impacttype, float dtype, float gravityfactor, float
/// bulletconstant)`; the last five come in `EXTPARM#0`…`#4`. `self` (the
/// global, which the calls may change) is read again wherever the
/// program reads it, and put back to the caller's at the end.
fn bullet(env: &mut RuleEnv, args: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    const OWNER: usize = 0;
    const CLIPGROUP: usize = 1;
    const EXISTSONLYFOR: usize = 2;
    const CLASSNAME: usize = 3;
    const THINK: usize = 4;
    const NEXTTHINK: usize = 5;
    const TOUCH: usize = 6;
    const VELOCITY: usize = 7;
    const OLDVELOCITY: usize = 8;
    const OLDORIGIN: usize = 9;
    const WFRAME: usize = 10;
    const GRAVITY: usize = 11;
    const ORIGIN: usize = 12;
    const ARMORVALUE: usize = 13;
    const DMG_RADIUS: usize = 14;
    const G_SELF: usize = 0;
    const G_HIT_SCAN: usize = 1;
    const G_ANTILAG: usize = 2;
    const G_USE_CLIPGROUP: usize = 3;
    const G_PER_PLAYER: usize = 4;
    const G_MATERIALCONSTANT: usize = 5;
    const G_BULLET_PROJECTILE: usize = 6;
    const G_TIME: usize = 7;
    const G_CALLBACK_ENT: usize = 8;
    const G_CALLBACK_EFF: usize = 9;
    const G_TOSS_VELOCITY: usize = 10;
    const G_TRACE_FRACTION: usize = 11;
    const G_TRACE_ENDPOS: usize = 12;
    const G_TRACE_ENT: usize = 13;
    const G_OTHER: usize = 14;
    const G_WARPZONE_TRANSFORM: usize = 15;
    const F_SPAWN: usize = 0;
    const F_AKIMBO_OWNER: usize = 1;
    const F_CLIENTTYPE: usize = 2;
    const F_PROJECTILE: usize = 3;
    const F_STDPROC_REMOVE: usize = 4;
    const F_BULLET_TOUCH: usize = 5;
    const F_PROJECTILE_SETUP: usize = 6;
    const F_RANDOMVEC: usize = 7;
    const F_SETUP_VELOCITY: usize = 8;
    const F_TRACE_TOSS: usize = 9;
    const F_TRACE_LINE: usize = 10;
    const F_TRANSFORM_VELOCITY: usize = 11;
    const F_TRACE_CALLBACK: usize = 12;
    const F_SETORIGIN: usize = 13;
    const F_NO_IMPACT_CHECK: usize = 14;
    const F_BULLET_HIT: usize = 15;
    const F_LEAVE_SOLID: usize = 16;
    const F_LEAVE_SOLID_THINK: usize = 17;
    const F_REMOVE: usize = 18;
    const S_BULLET: usize = 0;
    /// `VM_CLIENTTYPE_NOTACLIENT`.
    const NOTACLIENT: f32 = 3.0;
    /// `VM_MOVETYPE_FLY`, `VM_MOVETYPE_TOSS`.
    const MOVETYPE_FLY: f32 = 5.0;
    const MOVETYPE_TOSS: f32 = 6.0;
    /// The toss trace's steps: `hit_scan_time / 200` is compiled as a
    /// multiplication by this.
    const TOSS_STEPS: f32 = 200.0;
    const PER_TOSS_STEP: f32 = 0.005;

    let vec_of = |v: [u32; 3]| v.map(f32::from_bits);
    let start = vec_of(args[0]);
    let start_visual = args[1];
    let dir = vec_of(args[2]);
    let [spread, speed, lifetime, damage, headshotbonus, force, impacttype, dtype, gravityfactor, bulletconstant] =
        [3, 4, 5, 6, 7, 8, 9, 10, 11, 12].map(|k| f32::from_bits(args[k][0]));
    let oldself_akimbo = env.global(G_SELF);
    let antilag = env.global_float(G_ANTILAG);
    let proj;
    if Vm::truth(env.global(G_HIT_SCAN)) && antilag <= 0.0 {
        proj = env.call(F_SPAWN, &[])?[0];
        let owner = env.call(F_AKIMBO_OWNER, &[ent(env.global(G_SELF))])?[0];
        env.set_global(G_SELF, owner);
        env.set_field(proj, OWNER, owner)?;
        if Vm::truth(env.global(G_USE_CLIPGROUP)) {
            env.set_field(proj, CLIPGROUP, env.field(owner, CLIPGROUP)?)?;
        }
        if Vm::truth(env.global(G_PER_PLAYER)) && Vm::truth(owner) {
            if f32::from_bits(env.call(F_CLIENTTYPE, &[ent(owner)])?[0]) == NOTACLIENT {
                env.set_field(proj, EXISTSONLYFOR, env.field(owner, EXISTSONLYFOR)?)?;
            } else {
                env.set_field(proj, EXISTSONLYFOR, owner)?;
            }
        }
    } else {
        let me = env.global(G_SELF);
        proj = env.call(F_PROJECTILE, &[arg(1.0), [env.global(G_BULLET_PROJECTILE), 0, 0], arg(1.0), ent(me)])?[0];
        env.set_field(proj, CLASSNAME, env.string(S_BULLET)[0])?;
        env.set_field(proj, THINK, env.function(F_STDPROC_REMOVE))?;
        let time = env.global_float(G_TIME);
        env.set_field_float(proj, NEXTTHINK, (time + lifetime) - env.global_float(G_ANTILAG))?;
        env.set_field(proj, TOUCH, env.function(F_BULLET_TOUCH))?;
    }
    let materialconstant = qdiv(env.global_float(G_MATERIALCONSTANT), bulletconstant);
    let movetype = if Vm::truth(gravityfactor.to_bits()) { MOVETYPE_TOSS } else { MOVETYPE_FLY };
    env.call(
        F_PROJECTILE_SETUP,
        &[
            ent(proj),
            vec3(start),
            arg(impacttype),
            arg(dtype),
            arg(damage),
            arg(headshotbonus),
            arg(materialconstant),
            arg(force),
            arg(gravityfactor),
            arg(movetype),
        ],
    )?;
    let r = vec_of(env.call(F_RANDOMVEC, &[])?);
    let v = [0, 1, 2].map(|i| (dir[i] + r[i] * spread) * speed);
    env.set_field_vec(proj, VELOCITY, v)?;
    env.call(F_SETUP_VELOCITY, &[ent(proj)])?;
    env.set_field_vec(proj, OLDVELOCITY, env.field_vec(proj, VELOCITY)?)?;
    let oldself = env.global(G_SELF);
    if Vm::truth(env.global(G_HIT_SCAN)) {
        env.set_field_vec(proj, OLDORIGIN, vec_of(start_visual))?;
        env.set_field_float(proj, WFRAME, 1.0)?;
        env.set_global(G_SELF, proj);
        let antilag = env.global_float(G_ANTILAG);
        let (hit_scan_time, checks, mut proj_remove) = if antilag > 0.0 { (antilag, 1.0, false) } else { (lifetime, 100.0, true) };
        let mut i = 0.0f32;
        while i < checks {
            let me = env.global(G_SELF);
            env.set_global(G_CALLBACK_ENT, me);
            if Vm::truth(env.field(proj, GRAVITY)?) {
                let callback = if env.global_float(G_CALLBACK_EFF) >= 0.0 { env.function(F_TRACE_CALLBACK) } else { 0 };
                let me = env.global(G_SELF);
                env.call(
                    F_TRACE_TOSS,
                    &[ent(me), ent(oldself), arg(hit_scan_time * PER_TOSS_STEP), arg(TOSS_STEPS), ent(0), [callback, 0, 0]],
                )?;
                let me = env.global(G_SELF);
                env.set_field_vec(me, VELOCITY, env.global_vec(G_TOSS_VELOCITY))?;
            } else {
                let me = env.global(G_SELF);
                let pv = env.field_vec(proj, VELOCITY)?;
                let end = [0, 1, 2].map(|k| start[k] + pv[k] * hit_scan_time);
                let callback = env.function(F_TRACE_CALLBACK);
                env.call(F_TRACE_LINE, &[vec3(env.field_vec(me, ORIGIN)?), vec3(end), arg(0.0), ent(me), ent(0), [callback, 0, 0]])?;
                let me = env.global(G_SELF);
                let velocity = env.field_vec(me, VELOCITY)?;
                let transform = env.global(G_WARPZONE_TRANSFORM);
                let v = env.call(F_TRANSFORM_VELOCITY, &[ent(transform), vec3(velocity)])?;
                env.set_field_vec(me, VELOCITY, vec_of(v))?;
            }
            if env.global_float(G_TRACE_FRACTION) == 1.0 {
                if !proj_remove {
                    let me = env.global(G_SELF);
                    env.call(F_SETORIGIN, &[ent(me), vec3(env.global_vec(G_TRACE_ENDPOS))])?;
                }
                break;
            }
            let me = env.global(G_SELF);
            env.call(F_SETORIGIN, &[ent(me), vec3(env.global_vec(G_TRACE_ENDPOS))])?;
            env.set_global(G_OTHER, env.global(G_TRACE_ENT));
            // `PROJECTILE_OWNER_CHECK()`: the shooter, or one of its clip
            // group.
            let other = env.global(G_OTHER);
            let me = env.global(G_SELF);
            let own = (Vm::truth(other) && other == env.field(me, OWNER)?)
                || (Vm::truth(env.field(me, CLIPGROUP)?) && env.field_float(other, CLIPGROUP)? == env.field_float(me, CLIPGROUP)?);
            if !own {
                if Vm::truth(env.call(F_NO_IMPACT_CHECK, &[])?[0]) {
                    proj_remove = true;
                    break;
                }
                env.call(F_BULLET_HIT, &[])?;
            }
            // Armour stops it.
            let other = env.global(G_OTHER);
            if Vm::truth(other) && env.field_float(other, ARMORVALUE)? > 0.0 {
                proj_remove = true;
                break;
            }
            let me = env.global(G_SELF);
            let velocity = env.field_vec(me, VELOCITY)?;
            let radius = env.field(me, DMG_RADIUS)?;
            if !Vm::truth(env.call(F_LEAVE_SOLID, &[ent(me), vec3(velocity), [radius, 0, 0]])?[0]) {
                proj_remove = true;
                break;
            }
            env.call(F_LEAVE_SOLID_THINK, &[])?;
            i += 1.0;
        }
        if proj_remove {
            env.call(F_REMOVE, &[ent(proj)])?;
        }
    }
    env.set_global(G_SELF, oldself_akimbo);
    Ok(Some([env.vm.globals[0]; 3]))
}

/// `projectile_setup` (`server/projectile.qc`), every projectile of every
/// weapon as it is fired: its death type, impact effect, movement (a
/// falling one with `_gravity`), start (moved back from its owner's
/// middle to the first wall when it has a size), damage, force and the
/// bots' dodging. Switched by `sv_rust_projectile_setup`.
pub(super) const PROJECTILE_SETUP: Rule = Rule {
    function: "projectile_setup",
    cvar: "sv_rust_projectile_setup",
    code: 0x346659147f35a0ef,
    parms: &[1, 3, 1, 1, 1, 1, 1, 1, 1, 1],
    returns: 0,
    fields: &[
        "projectiledeathtype",
        "species",
        "movetype",
        "gravity",
        "owner",
        "solid",
        "mins",
        "maxs",
        "absmax",
        "absmin",
        "origin",
        "csqcprojectile_oldorigin",
        "dmg",
        "dmg_force",
        "dmg_radius",
        "dmg_edge",
        "bot_dodge",
        "bot_dodgerating",
    ],
    globals: &["trace_endpos"],
    calls: &["vm_tracebox", "setorigin"],
    strings: &[],
    run: RuleRun::Acts(projectile_setup),
};

/// `void(entity e, vector _origin, float impacttype, float deathtype,
/// float _dmg, float _dmg_edge, float _dmg_radius, float _force, float
/// _gravity, float _movetype)`; the last two come in `EXTPARM#0` and
/// `#1`. The middles are computed part by part as the program does.
fn projectile_setup(env: &mut RuleEnv, args: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    const PROJECTILEDEATHTYPE: usize = 0;
    const SPECIES: usize = 1;
    const MOVETYPE: usize = 2;
    const GRAVITY: usize = 3;
    const OWNER: usize = 4;
    const SOLID: usize = 5;
    const MINS: usize = 6;
    const MAXS: usize = 7;
    const ABSMAX: usize = 8;
    const ABSMIN: usize = 9;
    const ORIGIN: usize = 10;
    const OLDORIGIN: usize = 11;
    const DMG: usize = 12;
    const DMG_FORCE: usize = 13;
    const DMG_RADIUS: usize = 14;
    const DMG_EDGE: usize = 15;
    const BOT_DODGE: usize = 16;
    const BOT_DODGERATING: usize = 17;
    const G_TRACE_ENDPOS: usize = 0;
    const F_TRACEBOX: usize = 0;
    const F_SETORIGIN: usize = 1;
    // `VM_MOVETYPE_*`, `VM_SOLID_BSP`, `TRACE_MOVE_NOMONSTERS`.
    const MOVETYPE_FLY: f32 = 5.0;
    const MOVETYPE_TOSS: f32 = 6.0;
    const MOVETYPE_BOUNCE: f32 = 10.0;
    const MOVETYPE_BOUNCEMISSILE: f32 = 11.0;
    const SOLID_BSP: f32 = 4.0;
    const MOVE_NOMONSTERS: f32 = 1.0;

    let e = args[0][0];
    let origin = args[1];
    let [impacttype, deathtype, dmg, dmg_edge, dmg_radius, force, gravity, movetype] = [2, 3, 4, 5, 6, 7, 8, 9].map(|k| args[k][0]);
    env.set_field(e, PROJECTILEDEATHTYPE, deathtype)?;
    env.set_field(e, SPECIES, impacttype)?;
    env.set_field(e, MOVETYPE, movetype)?;
    if Vm::truth(gravity) {
        env.set_field(e, GRAVITY, gravity)?;
        let m = env.field_float(e, MOVETYPE)?;
        if m == MOVETYPE_FLY {
            env.set_field_float(e, MOVETYPE, MOVETYPE_TOSS)?;
        } else if m == MOVETYPE_BOUNCEMISSILE {
            env.set_field_float(e, MOVETYPE, MOVETYPE_BOUNCE)?;
        }
    } else {
        let m = env.field_float(e, MOVETYPE)?;
        if m == MOVETYPE_TOSS || m == MOVETYPE_BOUNCE {
            env.set_field_float(e, GRAVITY, 1.0)?;
        }
    }
    let owner = env.field(e, OWNER)?;
    let set_origin = |env: &mut RuleEnv, at: [u32; 3]| env.call(F_SETORIGIN, &[ent(e), at]);
    if Vm::truth(owner) && env.field_float(owner, SOLID)? != SOLID_BSP {
        let (mins, maxs) = (env.field_vec(e, MINS)?, env.field_vec(e, MAXS)?);
        if mins != maxs || mins != [0.0; 3] {
            let v = [0, 1, 2].map(|i| (mins[i] + maxs[i]) * 0.5);
            let (absmax, absmin) = (env.field_vec(owner, ABSMAX)?, env.field_vec(owner, ABSMIN)?);
            let from = [0, 1, 2].map(|i| (absmax[i] + absmin[i]) * 0.5 - v[i]);
            let o = origin.map(f32::from_bits);
            let to = [0, 1, 2].map(|i| o[i] - v[i]);
            env.call(F_TRACEBOX, &[vec3(from), vec3(mins), vec3(maxs), vec3(to), arg(MOVE_NOMONSTERS), ent(0)])?;
            let end = vec3(env.global_vec(G_TRACE_ENDPOS));
            set_origin(env, end)?;
        } else {
            set_origin(env, origin)?;
        }
    } else {
        set_origin(env, origin)?;
    }
    env.set_field_vec(e, OLDORIGIN, env.field_vec(e, ORIGIN)?)?;
    env.set_field(e, DMG, dmg)?;
    env.set_field(e, DMG_FORCE, force)?;
    env.set_field(e, DMG_RADIUS, dmg_radius)?;
    env.set_field(e, DMG_EDGE, dmg_edge)?;
    env.set_field_float(e, BOT_DODGE, 1.0)?;
    env.set_field(e, BOT_DODGERATING, dmg)?;
    Ok(Some([env.vm.globals[0]; 3]))
}

/// `bullet_hit` (`server/bullet.qc`), a bullet meeting `other`: damage
/// by the energy it has left (a body it has not hit yet), the hit
/// counted for the accuracy stats, a headshot or "awesome" announced, an
/// impact effect on a wall. Switched by `sv_rust_bullet_hit`.
pub(super) const BULLET_HIT: Rule = Rule {
    function: "bullet_hit",
    cvar: "sv_rust_bullet_hit",
    code: 0xa33b0092ce01b2ce,
    parms: &[],
    returns: 0,
    fields: &[
        "velocity",
        "oldvelocity",
        "enemy",
        "takedamage",
        "dmg_edge",
        "origin",
        "dmg",
        "owner",
        "projectiledeathtype",
        "dmg_force",
        "solid",
        "species",
    ],
    globals: &[
        "self",
        "other",
        "damage_headshot",
        "damage_yoda",
        "damage_headshotbonus",
        "bullet_from",
        "bullet_to",
    ],
    calls: &[
        "vlen",
        "bound",
        "pow",
        "effect_curveparticles_end",
        "weapon_score_hits",
        "normalize",
        "damage",
        "announce",
        "max",
        "effect_impact",
    ],
    strings: &["announcer/male/headshot.wav", "^1Head^3Shot", "announcer/male/awesome.wav", "^5Awesome"],
    run: RuleRun::Acts(bullet_hit),
};

/// `void(void)`, `self` the bullet. `self` and `other` are read again
/// wherever the program reads them (the calls may change them), the
/// vectors computed part by part.
fn bullet_hit(env: &mut RuleEnv, _: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    const VELOCITY: usize = 0;
    const OLDVELOCITY: usize = 1;
    const ENEMY: usize = 2;
    const TAKEDAMAGE: usize = 3;
    const DMG_EDGE: usize = 4;
    const ORIGIN: usize = 5;
    const DMG: usize = 6;
    const OWNER: usize = 7;
    const DEATHTYPE: usize = 8;
    const DMG_FORCE: usize = 9;
    const SOLID: usize = 10;
    const SPECIES: usize = 11;
    const G_SELF: usize = 0;
    const G_OTHER: usize = 1;
    const G_HEADSHOT: usize = 2;
    const G_YODA: usize = 3;
    const G_HEADSHOTBONUS: usize = 4;
    const G_FROM: usize = 5;
    const G_TO: usize = 6;
    const F_VLEN: usize = 0;
    const F_BOUND: usize = 1;
    const F_POW: usize = 2;
    const F_CURVES_END: usize = 3;
    const F_SCORE_HITS: usize = 4;
    const F_NORMALIZE: usize = 5;
    const F_DAMAGE: usize = 6;
    const F_ANNOUNCE: usize = 7;
    const F_MAX: usize = 8;
    const F_IMPACT: usize = 9;
    const S_HEADSHOT: usize = 0;
    const S_HEADSHOT_TEXT: usize = 1;
    const S_AWESOME: usize = 2;
    const S_AWESOME_TEXT: usize = 3;
    /// `VM_SOLID_BSP`.
    const SOLID_BSP: f32 = 4.0;

    let float_of = |r: [u32; 3]| f32::from_bits(r[0]);
    let vec_of = |v: [u32; 3]| v.map(f32::from_bits);
    let me = |env: &RuleEnv| env.global(G_SELF);
    let other = |env: &RuleEnv| env.global(G_OTHER);
    let speed = float_of(env.call(F_VLEN, &[vec3(env.field_vec(me(env), VELOCITY)?)])?);
    let old = float_of(env.call(F_VLEN, &[vec3(env.field_vec(me(env), OLDVELOCITY)?)])?);
    let bounded = env.call(F_BOUND, &[arg(0.0), arg(qdiv(speed, old)), arg(1.0)])?;
    // The energy left.
    let f = float_of(env.call(F_POW, &[bounded, arg(2.0)])?);
    let o = other(env);
    if Vm::truth(o) && o != env.field(me(env), ENEMY)? && Vm::truth(env.field(o, TAKEDAMAGE)?) {
        env.call(F_CURVES_END, &[])?;
        env.set_global(G_HEADSHOT, 0f32.to_bits());
        env.set_global(G_YODA, 0f32.to_bits());
        let s = me(env);
        env.set_global(G_HEADSHOTBONUS, env.field(s, DMG_EDGE)?);
        let (origin, velocity) = (env.field_vec(s, ORIGIN)?, env.field_vec(s, VELOCITY)?);
        env.set_global_vec(G_FROM, [0, 1, 2].map(|i| origin[i] - 0.1 * velocity[i]));
        env.set_global_vec(G_TO, [0, 1, 2].map(|i| origin[i] + 0.1 * velocity[i]));
        let d = env.field_float(s, DMG)? * f;
        let (owner, deathtype) = (env.field(s, OWNER)?, env.field(s, DEATHTYPE)?);
        env.call(F_SCORE_HITS, &[ent(owner), ent(other(env)), [deathtype, 0, 0], arg(1.0), arg(d)])?;
        let s = me(env);
        let (owner, deathtype, origin, force) =
            (env.field(s, OWNER)?, env.field(s, DEATHTYPE)?, env.field_vec(s, ORIGIN)?, env.field_float(s, DMG_FORCE)?);
        let n = vec_of(env.call(F_NORMALIZE, &[vec3(env.field_vec(s, VELOCITY)?)])?);
        let push = [0, 1, 2].map(|i| (force * n[i]) * f);
        env.call(F_DAMAGE, &[ent(other(env)), ent(me(env)), ent(owner), arg(d), [deathtype, 0, 0], vec3(origin), vec3(push)])?;
        env.set_global(G_HEADSHOTBONUS, 0f32.to_bits());
        if env.field_float(me(env), DMG_EDGE)? != 0.0 {
            if Vm::truth(env.global(G_HEADSHOT)) {
                let owner = env.field(me(env), OWNER)?;
                env.call(F_ANNOUNCE, &[ent(owner), env.string(S_HEADSHOT), env.string(S_HEADSHOT_TEXT)])?;
            }
            if Vm::truth(env.global(G_YODA)) {
                let owner = env.field(me(env), OWNER)?;
                env.call(F_ANNOUNCE, &[ent(owner), env.string(S_AWESOME), env.string(S_AWESOME_TEXT)])?;
            }
        }
    }
    if env.field_float(other(env), SOLID)? == SOLID_BSP {
        env.call(F_CURVES_END, &[])?;
        let s = me(env);
        let origin = env.field_vec(s, ORIGIN)?;
        let d = env.field_float(s, DMG)? * f;
        let force = float_of(env.call(F_MAX, &[arg(1.0), [env.field(s, DMG_FORCE)?, 0, 0]])?);
        let n = vec_of(env.call(F_NORMALIZE, &[vec3(env.field_vec(me(env), VELOCITY)?)])?);
        let push = [0, 1, 2].map(|i| (force * n[i]) * f);
        let s = me(env);
        let species = env.field(s, SPECIES)?;
        env.call(F_IMPACT, &[vec3(origin), arg(d), arg(0.0), arg(0.0), vec3(push), [species, 0, 0], ent(s)])?;
    }
    let s = me(env);
    env.set_field(s, ENEMY, other(env))?;
    Ok(Some([env.vm.globals[0]; 3]))
}

/// `bullet_leave_solid` (`server/bullet.qc`), a bullet going through a
/// wall or a body: how far its energy takes it (`constant` the
/// material's resistance), where it comes out (traced in up to three
/// steps of a unit), then the bullet held there (velocity zero, on the
/// ground) until `bullet_leave_solid_think` lets it go on with the
/// speed it has left. Returns 1 when it comes out, 0 when it stays in.
/// Switched by `sv_rust_bullet_leave_solid`, with the think.
pub(super) const BULLET_LEAVE_SOLID: Rule = Rule {
    function: "bullet_leave_solid",
    cvar: "sv_rust_bullet_leave_solid",
    code: 0x367ab04327e955ad,
    parms: &[1, 3, 1],
    returns: 1,
    fields: &["origin", "pos1", "cnt", "nextthink", "think", "velocity", "flags", "pos2"],
    globals: &["self", "g_ballistics_mindistance", "trace_fraction", "trace_startsolid", "trace_endpos", "time"],
    calls: &["vlen", "normalize", "vm_traceline", "sqrt", "bullet_leave_solid_think"],
    strings: &[],
    run: RuleRun::Acts(bullet_leave_solid),
};

/// `float(entity e, vector vel, float constant)`; `e` is unused, the
/// bullet is `self`, as in the program. The energies, distances and
/// times are computed in the program's order (`0.5 * v0 * v0`,
/// `dst / (0.5 * (v0 + vs))`).
fn bullet_leave_solid(env: &mut RuleEnv, args: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    const ORIGIN: usize = 0;
    const POS1: usize = 1;
    const CNT: usize = 2;
    const NEXTTHINK: usize = 3;
    const THINK: usize = 4;
    const VELOCITY: usize = 5;
    const FLAGS: usize = 6;
    const POS2: usize = 7;
    const G_SELF: usize = 0;
    const G_MINDISTANCE: usize = 1;
    const G_TRACE_FRACTION: usize = 2;
    const G_TRACE_STARTSOLID: usize = 3;
    const G_TRACE_ENDPOS: usize = 4;
    const G_TIME: usize = 5;
    const F_VLEN: usize = 0;
    const F_NORMALIZE: usize = 1;
    const F_TRACELINE: usize = 2;
    const F_SQRT: usize = 3;
    const F_THINK: usize = 4;
    /// `TRACE_MOVE_NORMAL`, `FLAG_ONGROUND`.
    const MOVE_NORMAL: f32 = 0.0;
    const FLAG_ONGROUND: i32 = 512;
    let no = || Ok(Some(arg(0.0)));

    let float_of = |r: [u32; 3]| f32::from_bits(r[0]);
    let vec_of = |v: [u32; 3]| v.map(f32::from_bits);
    let vel = vec_of(args[1]);
    let constant = f32::from_bits(args[2][0]);
    let v0 = float_of(env.call(F_VLEN, &[vec3(vel)])?);
    let e0 = 0.5 * v0 * v0;
    let maxdist = qdiv(e0, constant);
    if maxdist <= env.global_float(G_MINDISTANCE) {
        return no();
    }
    let dir = vec_of(env.call(F_NORMALIZE, &[vec3(vel)])?);
    let me = env.global(G_SELF);
    let origin = env.field_vec(me, ORIGIN)?;
    let n = vec_of(env.call(F_NORMALIZE, &[vec3(vel)])?);
    let v = [0, 1, 2].map(|k| origin[k] + n[k] * maxdist);
    let origin = env.field_vec(env.global(G_SELF), ORIGIN)?;
    let mut org = [0, 1, 2].map(|k| origin[k] + dir[k]);
    let mut i = 1.0f32;
    while i < 4.0 {
        let me = env.global(G_SELF);
        env.call(F_TRACELINE, &[vec3(org), vec3(v), arg(MOVE_NORMAL), ent(me)])?;
        if env.global_float(G_TRACE_FRACTION) > 0.0 {
            break;
        }
        org = [0, 1, 2].map(|k| org[k] + dir[k]);
        i += 1.0;
    }
    if Vm::truth(env.global(G_TRACE_STARTSOLID)) {
        let me = env.global(G_SELF);
        let back = env.field_vec(me, ORIGIN)?;
        env.call(F_TRACELINE, &[vec3(env.global_vec(G_TRACE_ENDPOS)), vec3(back), arg(MOVE_NORMAL), ent(me)])?;
        if env.global_float(G_TRACE_FRACTION) == 1.0 {
            // Never got out.
            return no();
        }
    } else {
        env.set_global_vec(G_TRACE_ENDPOS, org);
    }
    let me = env.global(G_SELF);
    let end = env.global_vec(G_TRACE_ENDPOS);
    env.set_field_vec(me, POS1, end)?;
    let origin = env.field_vec(me, ORIGIN)?;
    let dst = float_of(env.call(F_VLEN, &[vec3([0, 1, 2].map(|k| end[k] - origin[k]))])?);
    let es = e0 - constant * dst;
    if es <= 0.0 {
        return no();
    }
    let vs = float_of(env.call(F_SQRT, &[arg(2.0 * es)])?);
    let velfactor = qdiv(vs, v0);
    let dt = qdiv(dst, 0.5 * (v0 + vs));
    let me = env.global(G_SELF);
    env.set_field(me, CNT, env.field(me, NEXTTHINK)?)?;
    env.set_field(me, THINK, env.function(F_THINK))?;
    env.set_field_float(me, NEXTTHINK, env.global_float(G_TIME) + dt)?;
    let vel = vel.map(|x| x * velfactor);
    env.set_field_vec(me, VELOCITY, [0.0; 3])?;
    env.set_field_float(me, FLAGS, bitor(env.field_float(me, FLAGS)?, FLAG_ONGROUND))?;
    env.set_field_vec(me, POS2, vel)?;
    Ok(Some(arg(1.0)))
}

/// `bullet_leave_solid_think` (`server/bullet.qc`), a bullet coming out
/// of a wall or a body: put where it comes out, let go with the speed it
/// has left (removed at the end of its life), an exit effect when it was
/// a wall. Switched by `sv_rust_bullet_leave_solid`.
pub(super) const BULLET_LEAVE_SOLID_THINK: Rule = Rule {
    function: "bullet_leave_solid_think",
    cvar: "sv_rust_bullet_leave_solid",
    code: 0x30681e7bcbd049f1,
    parms: &[],
    returns: 0,
    fields: &["pos1", "velocity", "pos2", "think", "nextthink", "cnt", "flags", "enemy", "solid", "oldvelocity", "origin", "dmg_force", "species"],
    globals: &["self", "time"],
    calls: &["setorigin", "stdproc_remove", "max", "vlen", "bound", "pow", "normalize", "effect_impact", "projectile_update"],
    strings: &[],
    run: RuleRun::Acts(bullet_leave_solid_think),
};

/// `void(void)`, `self` the bullet. The exit push is `max(1, dmg_force)
/// * normalize(velocity) * -f`, `-f` compiled as `0 - f`.
fn bullet_leave_solid_think(env: &mut RuleEnv, _: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    const POS1: usize = 0;
    const VELOCITY: usize = 1;
    const POS2: usize = 2;
    const THINK: usize = 3;
    const NEXTTHINK: usize = 4;
    const CNT: usize = 5;
    const FLAGS: usize = 6;
    const ENEMY: usize = 7;
    const SOLID: usize = 8;
    const OLDVELOCITY: usize = 9;
    const ORIGIN: usize = 10;
    const DMG_FORCE: usize = 11;
    const SPECIES: usize = 12;
    const G_SELF: usize = 0;
    const G_TIME: usize = 1;
    const F_SETORIGIN: usize = 0;
    const F_REMOVE: usize = 1;
    const F_MAX: usize = 2;
    const F_VLEN: usize = 3;
    const F_BOUND: usize = 4;
    const F_POW: usize = 5;
    const F_NORMALIZE: usize = 6;
    const F_IMPACT: usize = 7;
    const F_UPDATE: usize = 8;
    /// `~FLAG_ONGROUND`, `VM_SOLID_BSP`.
    const NOT_ONGROUND: i32 = -513;
    const SOLID_BSP: f32 = 4.0;

    let float_of = |r: [u32; 3]| f32::from_bits(r[0]);
    let vec_of = |v: [u32; 3]| v.map(f32::from_bits);
    let me = env.global(G_SELF);
    env.call(F_SETORIGIN, &[ent(me), vec3(env.field_vec(me, POS1)?)])?;
    let me = env.global(G_SELF);
    env.set_field_vec(me, VELOCITY, env.field_vec(me, POS2)?)?;
    env.set_field(me, THINK, env.function(F_REMOVE))?;
    let next = env.call(F_MAX, &[[env.global(G_TIME), 0, 0], [env.field(me, CNT)?, 0, 0]])?;
    env.set_field(me, NEXTTHINK, next[0])?;
    let me = env.global(G_SELF);
    env.set_field_float(me, FLAGS, bitand(env.field_float(me, FLAGS)?, NOT_ONGROUND))?;
    if env.field_float(env.field(me, ENEMY)?, SOLID)? == SOLID_BSP {
        let speed = float_of(env.call(F_VLEN, &[vec3(env.field_vec(me, VELOCITY)?)])?);
        let me = env.global(G_SELF);
        let old = float_of(env.call(F_VLEN, &[vec3(env.field_vec(me, OLDVELOCITY)?)])?);
        let bounded = env.call(F_BOUND, &[arg(0.0), arg(qdiv(speed, old)), arg(1.0)])?;
        let f = float_of(env.call(F_POW, &[bounded, arg(2.0)])?);
        let me = env.global(G_SELF);
        let origin = env.field_vec(me, ORIGIN)?;
        let force = float_of(env.call(F_MAX, &[arg(1.0), [env.field(me, DMG_FORCE)?, 0, 0]])?);
        let me = env.global(G_SELF);
        let n = vec_of(env.call(F_NORMALIZE, &[vec3(env.field_vec(me, VELOCITY)?)])?);
        let back = 0.0 - f;
        let push = [0, 1, 2].map(|k| (force * n[k]) * back);
        let me = env.global(G_SELF);
        let species = env.field(me, SPECIES)?;
        env.call(F_IMPACT, &[vec3(origin), arg(0.0), arg(0.0), arg(0.0), vec3(push), [species, 0, 0], ent(me)])?;
    }
    let me = env.global(G_SELF);
    env.call(F_UPDATE, &[ent(me)])?;
    Ok(Some([env.vm.globals[0]; 3]))
}

/// `projectile` (`server/projectile.qc`), a new projectile entity of a
/// weapon: owned by the shooter (an akimbo ghost's player), sized and
/// sent to the clients as its type, seen only by its owner's view with
/// `entity_per_player_entities`, solid against walls and bodies.
/// Returns it. Switched by `sv_rust_projectile`.
pub(super) const PROJECTILE: Rule = Rule {
    function: "projectile",
    cvar: "sv_rust_projectile",
    code: 0xb8e53a9cd4e54d0e,
    parms: &[1, 1, 1, 1],
    returns: 1,
    fields: &[
        "culltracemode",
        "clipgroup",
        "realowner",
        "owner",
        "team",
        "csqcprojectile_clientanimate",
        "csqcprojectile_type",
        "flags",
        "classname",
        "existsonlyfor",
        "reset",
        "solid",
        "dphitcontentsmask",
    ],
    globals: &["sv_projectile_tracecull", "g_projectile_use_clipgroup", "entity_per_player_entities"],
    calls: &["spawn", "akimbo_owner", "projectile_set_size", "net_link_entity", "projectile_send", "clienttype", "stdproc_remove"],
    strings: &["projectile"],
    run: RuleRun::Acts(projectile),
};

/// `entity(float clientanimate, float type, float docull, entity
/// _owner)`.
fn projectile(env: &mut RuleEnv, args: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    const CULLTRACEMODE: usize = 0;
    const CLIPGROUP: usize = 1;
    const REALOWNER: usize = 2;
    const OWNER: usize = 3;
    const TEAM: usize = 4;
    const CLIENTANIMATE: usize = 5;
    const TYPE: usize = 6;
    const FLAGS: usize = 7;
    const CLASSNAME: usize = 8;
    const EXISTSONLYFOR: usize = 9;
    const RESET: usize = 10;
    const SOLID: usize = 11;
    const HITCONTENTS: usize = 12;
    const G_TRACECULL: usize = 0;
    const G_USE_CLIPGROUP: usize = 1;
    const G_PER_PLAYER: usize = 2;
    const F_SPAWN: usize = 0;
    const F_AKIMBO_OWNER: usize = 1;
    const F_SET_SIZE: usize = 2;
    const F_LINK: usize = 3;
    const F_SEND: usize = 4;
    const F_CLIENTTYPE: usize = 5;
    const F_REMOVE: usize = 6;
    const S_PROJECTILE: usize = 0;
    /// `CULLTRACEMODE_NONE`, `FLAG_PROJECTILE`, `VM_CLIENTTYPE_NOTACLIENT`,
    /// `VM_SOLID_SLIDEBOX`, `VM_DPCONTENTS_SOLID | VM_DPCONTENTS_BODY |
    /// VM_DPCONTENTS_CORPSE`.
    const CULL_NONE: f32 = 4.0;
    const FLAG_PROJECTILE: f32 = 32768.0;
    const NOTACLIENT: f32 = 3.0;
    const SOLID_SLIDEBOX: f32 = 3.0;
    const HIT_CONTENTS: f32 = 97.0;

    let [clientanimate, kind, docull, owner] = [0, 1, 2, 3].map(|k| args[k][0]);
    let e = env.call(F_SPAWN, &[])?[0];
    if !Vm::truth(env.global(G_TRACECULL)) {
        env.set_field_float(e, CULLTRACEMODE, CULL_NONE)?;
    }
    if Vm::truth(env.global(G_USE_CLIPGROUP)) {
        env.set_field(e, CLIPGROUP, env.field(owner, CLIPGROUP)?)?;
    }
    let real = env.call(F_AKIMBO_OWNER, &[ent(owner)])?[0];
    env.set_field(e, OWNER, real)?;
    env.set_field(e, REALOWNER, real)?;
    env.set_field(e, TEAM, env.field(env.field(e, OWNER)?, TEAM)?)?;
    env.call(F_SET_SIZE, &[ent(e), [kind, 0, 0]])?;
    let send = env.function(F_SEND);
    env.call(F_LINK, &[ent(e), [docull, 0, 0], arg(0.0), [send, 0, 0]])?;
    env.set_field(e, CLIENTANIMATE, clientanimate)?;
    env.set_field(e, TYPE, kind)?;
    env.set_field_float(e, FLAGS, FLAG_PROJECTILE)?;
    env.set_field(e, CLASSNAME, env.string(S_PROJECTILE)[0])?;
    if Vm::truth(env.global(G_PER_PLAYER)) && Vm::truth(owner) {
        if f32::from_bits(env.call(F_CLIENTTYPE, &[ent(owner)])?[0]) == NOTACLIENT {
            env.set_field(e, EXISTSONLYFOR, env.field(owner, EXISTSONLYFOR)?)?;
        } else {
            env.set_field(e, EXISTSONLYFOR, owner)?;
        }
    }
    env.set_field(e, RESET, env.function(F_REMOVE))?;
    env.set_field_float(e, SOLID, SOLID_SLIDEBOX)?;
    env.set_field_float(e, HITCONTENTS, HIT_CONTENTS)?;
    Ok(Some([e, 0, 0]))
}

/// `projectile_no_impact_check` (`server/projectile.qc`), whether a
/// projectile's touch is not a real impact: a surface marked no impact
/// (the sky), also behind a world touch of a sized projectile (traced
/// along a tick of its flight). Returns 1 when it is not. Switched by
/// `sv_rust_projectile_no_impact`.
pub(super) const PROJECTILE_NO_IMPACT_CHECK: Rule = Rule {
    function: "projectile_no_impact_check",
    cvar: "sv_rust_projectile_no_impact",
    code: 0x3c69bf6fcca82,
    parms: &[],
    returns: 1,
    fields: &["size", "velocity", "maxs", "mins", "origin"],
    globals: &["self", "other", "world", "trace_dphitq3surfaceflags", "sys_ticrate", "trace_fraction"],
    calls: &["normalize", "vlen", "vm_traceline"],
    strings: &[],
    run: RuleRun::Acts(projectile_no_impact_check),
};

/// `float()`, `self` the projectile, `other` what it touched. The tick
/// vector is computed part by part as the program does.
fn projectile_no_impact_check(env: &mut RuleEnv, _: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    const SIZE: usize = 0;
    const VELOCITY: usize = 1;
    const MAXS: usize = 2;
    const MINS: usize = 3;
    const ORIGIN: usize = 4;
    const G_SELF: usize = 0;
    const G_OTHER: usize = 1;
    const G_WORLD: usize = 2;
    const G_SURFACEFLAGS: usize = 3;
    const G_TICRATE: usize = 4;
    const G_TRACE_FRACTION: usize = 5;
    const F_NORMALIZE: usize = 0;
    const F_VLEN: usize = 1;
    const F_TRACELINE: usize = 2;
    /// `Q3SURFACEFLAG_NOIMPACT`, `TRACE_MOVE_NORMAL`.
    const NOIMPACT: i32 = 16;
    const MOVE_NORMAL: f32 = 0.0;

    let vec_of = |v: [u32; 3]| v.map(f32::from_bits);
    let noimpact = |env: &RuleEnv| bitand(env.global_float(G_SURFACEFLAGS), NOIMPACT) != 0.0;
    if noimpact(env) {
        return Ok(Some(arg(1.0)));
    }
    let me = env.global(G_SELF);
    if env.global(G_OTHER) == env.global(G_WORLD) && env.field_vec(me, SIZE)? != [0.0; 3] {
        let ticrate = env.global_float(G_TICRATE);
        let tic = env.field_vec(me, VELOCITY)?.map(|x| x * ticrate);
        let n = vec_of(env.call(F_NORMALIZE, &[vec3(tic)])?);
        let me = env.global(G_SELF);
        let (maxs, mins) = (env.field_vec(me, MAXS)?, env.field_vec(me, MINS)?);
        let len = f32::from_bits(env.call(F_VLEN, &[vec3([0, 1, 2].map(|k| maxs[k] - mins[k]))])?[0]);
        let tic = [0, 1, 2].map(|k| tic[k] + n[k] * len);
        let me = env.global(G_SELF);
        let origin = env.field_vec(me, ORIGIN)?;
        let from = [0, 1, 2].map(|k| origin[k] - tic[k]);
        let to = [0, 1, 2].map(|k| origin[k] + tic[k]);
        env.call(F_TRACELINE, &[vec3(from), vec3(to), arg(MOVE_NORMAL), ent(me)])?;
        if env.global_float(G_TRACE_FRACTION) < 0.0 && noimpact(env) {
            return Ok(Some(arg(1.0)));
        }
    }
    Ok(Some(arg(0.0)))
}

/// `bullet_touch` (`server/bullet.qc`), a bullet projectile touching
/// something: skipped while it is going through a wall, then
/// `PROJECTILE_TOUCH` (the plugins, its owner, a push it is leaving, no
/// impact), then a hit and, when it has the energy, on through.
/// Switched by `sv_rust_bullet_touch`.
pub(super) const BULLET_TOUCH: Rule = Rule {
    function: "bullet_touch",
    cvar: "sv_rust_bullet_touch",
    code: 0xad67fa6edb43169,
    parms: &[],
    returns: 0,
    fields: &["think", "owner", "clipgroup", "lastpushtime", "velocity", "origin", "solid", "dmg_radius", "projectiledeathtype"],
    globals: &["self", "other", "time", "trace_plane_normal", "trace_ent"],
    calls: &[
        "bullet_leave_solid_think",
        "plugin_chain_projectile_touch_handle",
        "setorigin",
        "projectile_no_impact_check",
        "stdproc_remove",
        "projectile_update_next_frame",
        "bullet_hit",
        "bullet_leave_solid",
        "remove",
    ],
    strings: &[],
    run: RuleRun::Acts(bullet_touch),
};

/// `void(void)`, `self` the bullet, `other` what it touched.
fn bullet_touch(env: &mut RuleEnv, _: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    const THINK: usize = 0;
    const OWNER: usize = 1;
    const CLIPGROUP: usize = 2;
    const LASTPUSHTIME: usize = 3;
    const VELOCITY: usize = 4;
    const ORIGIN: usize = 5;
    const SOLID: usize = 6;
    const DMG_RADIUS: usize = 7;
    const DEATHTYPE: usize = 8;
    const G_SELF: usize = 0;
    const G_OTHER: usize = 1;
    const G_TIME: usize = 2;
    const G_PLANE_NORMAL: usize = 3;
    const G_TRACE_ENT: usize = 4;
    const F_LEAVE_THINK: usize = 0;
    const F_TOUCH_HANDLE: usize = 1;
    const F_SETORIGIN: usize = 2;
    const F_NO_IMPACT: usize = 3;
    const F_REMOVE_SELF: usize = 4;
    const F_NEXT_FRAME: usize = 5;
    const F_HIT: usize = 6;
    const F_LEAVE: usize = 7;
    const F_REMOVE: usize = 8;
    /// `VM_SOLID_TRIGGER`, `HITTYPE_BOUNCE`.
    const SOLID_TRIGGER: f32 = 1.0;
    const HITTYPE_BOUNCE: i32 = 1024;
    let done = |env: &RuleEnv| Ok(Some([env.vm.globals[0]; 3]));

    if env.field(env.global(G_SELF), THINK)? == env.function(F_LEAVE_THINK) {
        return done(env);
    }
    // `PROJECTILE_TOUCH`.
    if Vm::truth(env.call(F_TOUCH_HANDLE, &[])?[0]) {
        return done(env);
    }
    let (me, other) = (env.global(G_SELF), env.global(G_OTHER));
    let own = (Vm::truth(other) && other == env.field(me, OWNER)?)
        || (Vm::truth(env.field(me, CLIPGROUP)?) && env.field_float(other, CLIPGROUP)? == env.field_float(me, CLIPGROUP)?);
    if own {
        return done(env);
    }
    if env.field_float(me, LASTPUSHTIME)? >= env.global_float(G_TIME) {
        let (v, n) = (env.field_vec(me, VELOCITY)?, env.global_vec(G_PLANE_NORMAL));
        if v[0] * n[0] + v[1] * n[1] + v[2] * n[2] > 0.0 {
            env.call(F_SETORIGIN, &[ent(me), vec3(env.field_vec(me, ORIGIN)?)])?;
            return done(env);
        }
    }
    if Vm::truth(env.call(F_NO_IMPACT, &[])?[0]) {
        env.call(F_REMOVE_SELF, &[])?;
        return done(env);
    }
    let hit = env.global(G_TRACE_ENT);
    if Vm::truth(hit) && env.field_float(hit, SOLID)? > SOLID_TRIGGER {
        let me = env.global(G_SELF);
        env.call(F_NEXT_FRAME, &[ent(me)])?;
    }
    env.call(F_HIT, &[])?;
    let me = env.global(G_SELF);
    let (velocity, radius) = (env.field_vec(me, VELOCITY)?, env.field(me, DMG_RADIUS)?);
    if !Vm::truth(env.call(F_LEAVE, &[ent(me), vec3(velocity), [radius, 0, 0]])?[0]) {
        let me = env.global(G_SELF);
        env.call(F_REMOVE, &[ent(me)])?;
        return done(env);
    }
    let me = env.global(G_SELF);
    env.set_field_float(me, DEATHTYPE, bitor(env.field_float(me, DEATHTYPE)?, HITTYPE_BOUNCE))?;
    done(env)
}

/// `weapon_shotgun_attack` (`server/weapon/shotgun.qc`), the shotgun's
/// primary attack: a shell from the magazine (with
/// `g_balance_shotgun_magazinecapacity`, else ready again when it is
/// empty), its pellets fired, the ammunition spent, the muzzle flash, a
/// casing thrown out. Switched by `sv_rust_weapon_shotgun_attack`.
pub(super) const WEAPON_SHOTGUN_ATTACK: Rule = Rule {
    function: "weapon_shotgun_attack",
    cvar: "sv_rust_weapon_shotgun_attack",
    code: 0x11e75130f748b156,
    parms: &[],
    returns: 0,
    fields: &["sg_ammoclip", "items", "ammo_shells"],
    globals: &[
        "self",
        "g_balance_shotgun_magazinecapacity",
        "g_balance_shotgun_primary_speed",
        "v_forward",
        "v_right",
        "v_up",
        "g_balance_shotgun_recoil",
        "g_balance_shotgun_primary_bullets",
        "weapon_shotorg",
        "weapon_shotorg_visual",
        "weapon_shotdir",
        "g_balance_shotgun_primary_spread",
        "g_balance_shotgun_primary_damage",
        "g_balance_shotgun_primary_damage_headshot",
        "g_balance_shotgun_primary_force",
        "g_balance_shotgun_primary_gravityfactor",
        "g_balance_shotgun_primary_bulletconstant",
        "g_balance_shotgun_primary_ammo",
    ],
    calls: &[
        "weapon_ready",
        "particleeffectnum",
        "bullet_begin",
        "weapon_setup_shotdir",
        "bullet",
        "bullet_end",
        "pointparticles",
        "random",
        "vectoangles",
        "casing_spawn",
        "weapon_flash",
    ],
    strings: &["tr_bullet", "weapons/shotgun_fire.wav", "shotgun_muzzleflash"],
    run: RuleRun::Acts(|env, _| weapon_shotgun_attack(env, false)),
};

/// `weapon_shotgun_attack2` (`server/weapon/shotgun.qc`), the shotgun's
/// secondary attack: as the primary, with the secondary's settings, but
/// its ammunition taken (or ready again without enough) before it
/// fires. Switched by `sv_rust_weapon_shotgun_attack`.
pub(super) const WEAPON_SHOTGUN_ATTACK2: Rule = Rule {
    function: "weapon_shotgun_attack2",
    cvar: "sv_rust_weapon_shotgun_attack",
    code: 0x91bf87e0d72a5fdc,
    parms: &[],
    returns: 0,
    fields: &["sg_ammoclip", "items", "ammo_shells"],
    globals: &[
        "self",
        "g_balance_shotgun_magazinecapacity",
        "g_balance_shotgun_secondary_speed",
        "v_forward",
        "v_right",
        "v_up",
        "g_balance_shotgun_recoil",
        "g_balance_shotgun_secondary_bullets",
        "weapon_shotorg",
        "weapon_shotorg_visual",
        "weapon_shotdir",
        "g_balance_shotgun_secondary_spread",
        "g_balance_shotgun_secondary_damage",
        "g_balance_shotgun_secondary_damage_headshot",
        "g_balance_shotgun_secondary_force",
        "g_balance_shotgun_secondary_gravityfactor",
        "g_balance_shotgun_secondary_bulletconstant",
        "g_balance_shotgun_secondary_ammo",
        "HITTYPE_SECONDARY",
    ],
    calls: &[
        "weapon_ready",
        "particleeffectnum",
        "bullet_begin",
        "weapon_setup_shotdir",
        "bullet",
        "bullet_end",
        "pointparticles",
        "random",
        "vectoangles",
        "casing_spawn",
        "weapon_flash",
    ],
    strings: &["tr_bullet", "weapons/shotgun_fire.wav", "shotgun_muzzleflash"],
    run: RuleRun::Acts(|env, _| weapon_shotgun_attack(env, true)),
};

/// `void(void)`, `self` the player; `secondary` for the secondary
/// attack, whose rule lists the secondary's settings in the same order
/// and `HITTYPE_SECONDARY` last. The casing's velocity is computed part
/// by part as the program does, the random numbers drawn in its order.
fn weapon_shotgun_attack(env: &mut RuleEnv, secondary: bool) -> anyhow::Result<Option<[u32; 3]>> {
    const SG_AMMOCLIP: usize = 0;
    const ITEMS: usize = 1;
    const AMMO_SHELLS: usize = 2;
    const G_SELF: usize = 0;
    const G_MAGAZINE: usize = 1;
    const G_SPEED: usize = 2;
    const G_V_FORWARD: usize = 3;
    const G_V_RIGHT: usize = 4;
    const G_V_UP: usize = 5;
    const G_RECOIL: usize = 6;
    const G_BULLETS: usize = 7;
    const G_SHOTORG: usize = 8;
    const G_SHOTORG_VISUAL: usize = 9;
    const G_SHOTDIR: usize = 10;
    const G_SPREAD: usize = 11;
    const G_DAMAGE: usize = 12;
    const G_HEADSHOT: usize = 13;
    const G_FORCE: usize = 14;
    const G_GRAVITY: usize = 15;
    const G_BULLETCONSTANT: usize = 16;
    const G_AMMO: usize = 17;
    /// Only in the secondary's rule.
    const G_HITTYPE_SECONDARY: usize = 18;
    const F_READY: usize = 0;
    const F_EFFECTNUM: usize = 1;
    const F_BEGIN: usize = 2;
    const F_SHOTDIR: usize = 3;
    const F_BULLET: usize = 4;
    const F_END: usize = 5;
    const F_POINTPARTICLES: usize = 6;
    const F_RANDOM: usize = 7;
    const F_VECTOANGLES: usize = 8;
    const F_CASING: usize = 9;
    const F_FLASH: usize = 10;
    const S_TRACER: usize = 0;
    const S_FIRE: usize = 1;
    const S_MUZZLE: usize = 2;
    /// `PROJECTILE_BULLET`, `EFFECT_IMPACT_PELLET`, `WEAPON_SHOTGUN`,
    /// `ITEM_UNLIMITED_WEAPON_AMMO`, `WEAPON_FLASH_SHOTGUN`.
    const PROJECTILE_BULLET: f32 = 1.0;
    const IMPACT_PELLET: f32 = 1.0;
    const WEAPON_SHOTGUN: f32 = 2.0;
    const UNLIMITED_AMMO: i32 = 1;
    const FLASH_SHOTGUN: f32 = 2.0;
    /// A bullet's life, in seconds.
    const LIFETIME: f32 = 5.0;

    let g = |env: &RuleEnv, k: usize| [env.global(k), 0, 0];
    let random = |env: &mut RuleEnv| -> anyhow::Result<f32> { Ok(f32::from_bits(env.call(F_RANDOM, &[])?[0])) };
    if Vm::truth(env.global(G_MAGAZINE)) {
        let me = env.global(G_SELF);
        if env.field_float(me, SG_AMMOCLIP)? < 1.0 {
            env.call(F_READY, &[])?;
            return Ok(Some([env.vm.globals[0]; 3]));
        }
        env.set_field_float(me, SG_AMMOCLIP, env.field_float(me, SG_AMMOCLIP)? - 1.0)?;
    }
    if secondary {
        let me = env.global(G_SELF);
        if bitand(env.field_float(me, ITEMS)?, UNLIMITED_AMMO) == 0.0 {
            if env.field_float(me, AMMO_SHELLS)? < env.global_float(G_AMMO) {
                env.call(F_READY, &[])?;
                return Ok(Some([env.vm.globals[0]; 3]));
            }
            env.set_field_float(me, AMMO_SHELLS, env.field_float(me, AMMO_SHELLS)? - env.global_float(G_AMMO))?;
        }
    }
    let tracer = env.call(F_EFFECTNUM, &[env.string(S_TRACER)])?;
    env.call(F_BEGIN, &[g(env, G_SPEED), arg(PROJECTILE_BULLET), tracer])?;
    let me = env.global(G_SELF);
    env.call(
        F_SHOTDIR,
        &[ent(me), vec3(env.global_vec(G_V_FORWARD)), g(env, G_RECOIL), env.string(S_FIRE), g(env, G_BULLETS)],
    )?;
    let mut sc = 0.0f32;
    while sc < env.global_float(G_BULLETS) {
        let args = [
            vec3(env.global_vec(G_SHOTORG)),
            vec3(env.global_vec(G_SHOTORG_VISUAL)),
            vec3(env.global_vec(G_SHOTDIR)),
            g(env, G_SPREAD),
            g(env, G_SPEED),
            arg(LIFETIME),
            g(env, G_DAMAGE),
            g(env, G_HEADSHOT),
            g(env, G_FORCE),
            arg(IMPACT_PELLET),
            arg(if secondary { bitor(WEAPON_SHOTGUN, env.global_float(G_HITTYPE_SECONDARY) as i32) } else { WEAPON_SHOTGUN }),
            g(env, G_GRAVITY),
            g(env, G_BULLETCONSTANT),
        ];
        env.call(F_BULLET, &args)?;
        sc += 1.0;
    }
    env.call(F_END, &[])?;
    let me = env.global(G_SELF);
    if !secondary && bitand(env.field_float(me, ITEMS)?, UNLIMITED_AMMO) == 0.0 {
        env.set_field_float(me, AMMO_SHELLS, env.field_float(me, AMMO_SHELLS)? - env.global_float(G_AMMO))?;
    }
    let muzzle = env.call(F_EFFECTNUM, &[env.string(S_MUZZLE)])?;
    let dir = env.global_vec(G_SHOTDIR).map(|x| x * 1000.0);
    env.call(F_POINTPARTICLES, &[muzzle, vec3(env.global_vec(G_SHOTORG_VISUAL)), vec3(dir), g(env, G_AMMO)])?;
    // The casing's velocity.
    let s = random(env)? * 50.0 + 50.0;
    let right = env.global_vec(G_V_RIGHT);
    let mut v = right.map(|x| s * x);
    let s = random(env)? * 25.0 + 25.0;
    let forward = env.global_vec(G_V_FORWARD);
    v = [0, 1, 2].map(|k| v[k] - forward[k] * s);
    let s = random(env)? * 5.0 - 30.0;
    let up = env.global_vec(G_V_UP);
    v = [0, 1, 2].map(|k| v[k] - s * up[k]);
    let angles = env.call(F_VECTOANGLES, &[vec3(env.global_vec(G_V_FORWARD))])?;
    let me = env.global(G_SELF);
    env.call(F_CASING, &[vec3(v), arg(2.0), angles, vec3([0.0, 250.0, 0.0]), arg(100.0), arg(1.0), ent(me)])?;
    env.call(F_FLASH, &[arg(FLASH_SHOTGUN)])?;
    Ok(Some([env.vm.globals[0]; 3]))
}

/// `bullet_begin` (`server/bullet.qc`), before a weapon's bullets:
/// whether they are traced at once (`g_antilag_bullets`, for bullets at
/// least that fast), with the players moved back by the shooter's
/// latency (`antilag_begin`), their projectile type and trail effect.
/// Switched by `sv_rust_bullet_begin`, with `bullet_end`.
pub(super) const BULLET_BEGIN: Rule = Rule {
    function: "bullet_begin",
    cvar: "sv_rust_bullet_begin",
    code: 0x54ce5fc201f75bb6,
    parms: &[1, 1, 1],
    returns: 0,
    fields: &[],
    globals: &["self", "g_antilag_bullets", "bullet_hit_scan", "bullet_projectile", "bullet_trace_callback_eff"],
    calls: &["akimbo_owner", "antilag_begin"],
    strings: &[],
    run: RuleRun::Acts(bullet_begin),
};

/// `void(float pSpeed, float projectiletype, float traceeffects)`.
fn bullet_begin(env: &mut RuleEnv, args: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    const G_SELF: usize = 0;
    const G_ANTILAG: usize = 1;
    const G_HIT_SCAN: usize = 2;
    const G_PROJECTILE: usize = 3;
    const G_EFFECT: usize = 4;
    const F_AKIMBO_OWNER: usize = 0;
    const F_ANTILAG_BEGIN: usize = 1;
    let antilag = env.global(G_ANTILAG);
    let hit_scan = Vm::truth(antilag) && f32::from_bits(args[0][0]) >= f32::from_bits(antilag);
    env.set_global(G_HIT_SCAN, if hit_scan { 1f32 } else { 0f32 }.to_bits());
    env.set_global(G_PROJECTILE, args[1][0]);
    env.set_global(G_EFFECT, args[2][0]);
    if hit_scan {
        let o = env.call(F_AKIMBO_OWNER, &[ent(env.global(G_SELF))])?;
        env.call(F_ANTILAG_BEGIN, &[o])?;
    }
    Ok(Some([env.vm.globals[0]; 3]))
}

/// `bullet_end` (`server/bullet.qc`), after a weapon's bullets: their
/// trails ended, the players put back after a traced shot. Switched by
/// `sv_rust_bullet_begin`.
pub(super) const BULLET_END: Rule = Rule {
    function: "bullet_end",
    cvar: "sv_rust_bullet_begin",
    code: 0xe6bdb034e3a0e0c5,
    parms: &[],
    returns: 0,
    fields: &[],
    globals: &["bullet_hit_scan"],
    calls: &["effect_curveparticles_end", "antilag_end"],
    strings: &[],
    run: RuleRun::Acts(bullet_end),
};

/// `void(void)`.
fn bullet_end(env: &mut RuleEnv, _: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    const G_HIT_SCAN: usize = 0;
    const F_CURVES_END: usize = 0;
    const F_ANTILAG_END: usize = 1;
    env.call(F_CURVES_END, &[])?;
    if Vm::truth(env.global(G_HIT_SCAN)) {
        env.call(F_ANTILAG_END, &[])?;
    }
    Ok(Some([env.vm.globals[0]; 3]))
}

/// `weapon_uzi_attack` (`server/weapon/uzi.qc`), one machine gun bullet:
/// the nails spent (more for the first of a burst), the magazine
/// (`g_balance_uzi_magazinecapacity`), the shake and the cooldown after
/// the burst, the first (with the "meodp" buff's hit scan) or a
/// sustained bullet, the muzzle flash and a casing. Switched by
/// `sv_rust_weapon_uzi_attack`.
pub(super) const WEAPON_UZI_ATTACK: Rule = Rule {
    function: "weapon_uzi_attack",
    cvar: "sv_rust_weapon_uzi_attack",
    code: 0x8c9db8a95941eb83,
    parms: &[1],
    returns: 0,
    fields: &["items", "bulletcounter", "ammo_nails", "uzi_ammoclip", "weapon"],
    globals: &[
        "self",
        "time",
        "g_balance_uzi_first_ammo",
        "g_balance_uzi_sustained_ammo",
        "g_balance_uzi_magazinecapacity",
        "g_balance_uzi_speed",
        "v_forward",
        "v_right",
        "v_up",
        "g_balance_uzi_recoil",
        "g_balance_uzi_first_refire",
        "weapon_shotorg",
        "weapon_shotorg_visual",
        "weapon_shotdir",
        "g_balance_uzi_first_spread",
        "g_balance_uzi_first_damage",
        "g_balance_uzi_first_damage_headshot",
        "g_balance_uzi_first_force",
        "g_balance_uzi_first_gravityfactor",
        "g_balance_uzi_bulletconstant",
        "g_balance_uzi_sustained_spread",
        "g_balance_uzi_sustained_damage",
        "g_balance_uzi_sustained_damage_headshot",
        "g_balance_uzi_sustained_force",
        "g_balance_uzi_sustained_gravityfactor",
    ],
    calls: &[
        "particleeffectnum",
        "bullet_begin",
        "weapon_setup_shotdir",
        "weapon_shake",
        "attack_finished_for##GETFP",
        "weapon_rate_factor",
        "rm_buffs_meodp_hitscan_begin",
        "bullet",
        "rm_buffs_meodp_hitscan_end",
        "bullet_end",
        "pointparticles",
        "weapon_flash",
        "random",
        "vectoangles",
        "casing_spawn",
    ],
    strings: &["tr_bullet", "weapons/uzi_fire.wav", "uzi_muzzleflash"],
    run: RuleRun::Acts(weapon_uzi_attack),
};

/// `void(float deathtype)`, `self` the player. The casing's velocity is
/// computed part by part as the program does, the random numbers drawn
/// in its order.
fn weapon_uzi_attack(env: &mut RuleEnv, args: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    const ITEMS: usize = 0;
    const BULLETCOUNTER: usize = 1;
    const AMMO_NAILS: usize = 2;
    const UZI_AMMOCLIP: usize = 3;
    const WEAPON: usize = 4;
    const G_SELF: usize = 0;
    const G_TIME: usize = 1;
    const G_FIRST_AMMO: usize = 2;
    const G_SUSTAINED_AMMO: usize = 3;
    const G_MAGAZINE: usize = 4;
    const G_SPEED: usize = 5;
    const G_V_FORWARD: usize = 6;
    const G_V_RIGHT: usize = 7;
    const G_V_UP: usize = 8;
    const G_RECOIL: usize = 9;
    const G_FIRST_REFIRE: usize = 10;
    const G_SHOTORG: usize = 11;
    const G_SHOTORG_VISUAL: usize = 12;
    const G_SHOTDIR: usize = 13;
    /// `g_balance_uzi_first_*` (spread, damage, headshot, force,
    /// gravity), then the bullet constant, then `_sustained_*`.
    const G_FIRST: usize = 14;
    const G_BULLETCONSTANT: usize = 19;
    const G_SUSTAINED: usize = 20;
    const F_EFFECTNUM: usize = 0;
    const F_BEGIN: usize = 1;
    const F_SHOTDIR: usize = 2;
    const F_SHAKE: usize = 3;
    const F_FINISHED: usize = 4;
    const F_RATE_FACTOR: usize = 5;
    const F_MEODP_BEGIN: usize = 6;
    const F_BULLET: usize = 7;
    const F_MEODP_END: usize = 8;
    const F_END: usize = 9;
    const F_POINTPARTICLES: usize = 10;
    const F_FLASH: usize = 11;
    const F_RANDOM: usize = 12;
    const F_VECTOANGLES: usize = 13;
    const F_CASING: usize = 14;
    const S_TRACER: usize = 0;
    const S_FIRE: usize = 1;
    const S_MUZZLE: usize = 2;
    /// `ITEM_UNLIMITED_WEAPON_AMMO`, `PROJECTILE_BULLET`,
    /// `EFFECT_IMPACT_BULLET`, `WEAPON_FIRST`, `WEAPON_FLASH_UZI`.
    const UNLIMITED_AMMO: i32 = 1;
    const PROJECTILE_BULLET: f32 = 1.0;
    const IMPACT_BULLET: f32 = 2.0;
    const WEAPON_FIRST: f32 = 1.0;
    const FLASH_UZI: f32 = 1.0;
    /// A bullet's life, in seconds.
    const LIFETIME: f32 = 5.0;

    let deathtype = args[0];
    let g = |env: &RuleEnv, k: usize| [env.global(k), 0, 0];
    let random = |env: &mut RuleEnv| -> anyhow::Result<f32> { Ok(f32::from_bits(env.call(F_RANDOM, &[])?[0])) };
    let me = env.global(G_SELF);
    if bitand(env.field_float(me, ITEMS)?, UNLIMITED_AMMO) == 0.0 {
        let cost = if env.field_float(me, BULLETCOUNTER)? == 1.0 { G_FIRST_AMMO } else { G_SUSTAINED_AMMO };
        env.set_field_float(me, AMMO_NAILS, env.field_float(me, AMMO_NAILS)? - env.global_float(cost))?;
    }
    if Vm::truth(env.global(G_MAGAZINE)) {
        env.set_field_float(me, UZI_AMMOCLIP, env.field_float(me, UZI_AMMOCLIP)? - 1.0)?;
    }
    let tracer = env.call(F_EFFECTNUM, &[env.string(S_TRACER)])?;
    env.call(F_BEGIN, &[g(env, G_SPEED), arg(PROJECTILE_BULLET), tracer])?;
    let me = env.global(G_SELF);
    env.call(F_SHOTDIR, &[ent(me), vec3(env.global_vec(G_V_FORWARD)), g(env, G_RECOIL), env.string(S_FIRE), arg(1.0)])?;
    env.call(F_SHAKE, &[arg(1.0)])?;
    // `WEAPON_ATTACK_FINISHED(self) = time + first_refire * rate`: the
    // field is chosen before the rate is asked.
    let me = env.global(G_SELF);
    let index = env.field_float(me, WEAPON)? - WEAPON_FIRST;
    let ofs = env.call(F_FINISHED, &[arg(index)])?[0];
    let rate = f32::from_bits(env.call(F_RATE_FACTOR, &[])?[0]);
    let at = env.global_float(G_TIME) + env.global_float(G_FIRST_REFIRE) * rate;
    env.set_field_by_ofs(me, ofs, at.to_bits())?;
    let bullet = |env: &mut RuleEnv, set: usize| -> anyhow::Result<()> {
        let args = [
            vec3(env.global_vec(G_SHOTORG)),
            vec3(env.global_vec(G_SHOTORG_VISUAL)),
            vec3(env.global_vec(G_SHOTDIR)),
            g(env, set),
            g(env, G_SPEED),
            arg(LIFETIME),
            g(env, set + 1),
            g(env, set + 2),
            g(env, set + 3),
            arg(IMPACT_BULLET),
            deathtype,
            g(env, set + 4),
            g(env, G_BULLETCONSTANT),
        ];
        env.call(F_BULLET, &args)?;
        Ok(())
    };
    if env.field_float(env.global(G_SELF), BULLETCOUNTER)? == 1.0 {
        let pts = env.call(F_MEODP_BEGIN, &[ent(env.global(G_SELF))])?;
        bullet(env, G_FIRST)?;
        env.call(F_MEODP_END, &[pts])?;
    } else {
        bullet(env, G_SUSTAINED)?;
    }
    env.call(F_END, &[])?;
    let muzzle = env.call(F_EFFECTNUM, &[env.string(S_MUZZLE)])?;
    let dir = env.global_vec(G_SHOTDIR).map(|x| x * 1000.0);
    env.call(F_POINTPARTICLES, &[muzzle, vec3(env.global_vec(G_SHOTORG_VISUAL)), vec3(dir), arg(1.0)])?;
    env.call(F_FLASH, &[arg(FLASH_UZI)])?;
    // The casing's velocity.
    let s = random(env)? * 50.0 + 50.0;
    let right = env.global_vec(G_V_RIGHT);
    let mut v = right.map(|x| s * x);
    let s = random(env)? * 25.0 + 25.0;
    let forward = env.global_vec(G_V_FORWARD);
    v = [0, 1, 2].map(|k| v[k] - forward[k] * s);
    let s = random(env)? * 5.0 - 70.0;
    let up = env.global_vec(G_V_UP);
    v = [0, 1, 2].map(|k| v[k] - s * up[k]);
    let angles = env.call(F_VECTOANGLES, &[vec3(env.global_vec(G_V_FORWARD))])?;
    let me = env.global(G_SELF);
    env.call(F_CASING, &[vec3(v), arg(2.0), angles, vec3([0.0, 250.0, 0.0]), arg(100.0), arg(2.0), ent(me)])?;
    Ok(Some([env.vm.globals[0]; 3]))
}

/// `weapon_laser_attack` (`server/weapon/laser.qc`), a laser shot: aimed
/// up by the attack's `shotangle`, the recoil and sound, the muzzle
/// flash, then the bolt (`laser_projectile`). Both attacks pass
/// `issec` TRUE to the bolt, as the program does. Switched by
/// `sv_rust_weapon_laser_attack`.
pub(super) const WEAPON_LASER_ATTACK: Rule = Rule {
    function: "weapon_laser_attack",
    cvar: "sv_rust_weapon_laser_attack",
    code: 0x110b6e68f6039d9d,
    parms: &[1],
    returns: 0,
    fields: &[],
    globals: &[
        "self",
        "MATH_DEG2RAD",
        "v_forward",
        "v_up",
        "g_balance_laser_recoil",
        "weapon_shotorg_visual",
        "weapon_shotdir",
        "g_balance_laser_primary_shotangle",
        "g_balance_laser_primary_speed",
        "g_balance_laser_primary_damage",
        "g_balance_laser_primary_edgedamage",
        "g_balance_laser_primary_radius",
        "g_balance_laser_primary_force",
        "g_balance_laser_primary_lifetime",
        "g_balance_laser_secondary_shotangle",
        "g_balance_laser_secondary_speed",
        "g_balance_laser_secondary_damage",
        "g_balance_laser_secondary_edgedamage",
        "g_balance_laser_secondary_radius",
        "g_balance_laser_secondary_force",
        "g_balance_laser_secondary_lifetime",
    ],
    calls: &["cos", "sin", "weapon_setup_shotdir", "particleeffectnum", "pointparticles", "laser_projectile"],
    strings: &["weapons/lasergun_fire.wav", "laser_muzzleflash"],
    run: RuleRun::Acts(weapon_laser_attack),
};

/// `void(float issecondary)`, `self` the player.
fn weapon_laser_attack(env: &mut RuleEnv, args: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    const G_SELF: usize = 0;
    const G_DEG2RAD: usize = 1;
    const G_V_FORWARD: usize = 2;
    const G_V_UP: usize = 3;
    const G_RECOIL: usize = 4;
    const G_SHOTORG_VISUAL: usize = 5;
    const G_SHOTDIR: usize = 6;
    /// `g_balance_laser_primary_*`: shotangle, speed, damage, edgedamage,
    /// radius, force, lifetime; `_secondary_*` after them.
    const G_PRIMARY: usize = 7;
    const G_SECONDARY: usize = 14;
    const F_COS: usize = 0;
    const F_SIN: usize = 1;
    const F_SHOTDIR: usize = 2;
    const F_EFFECTNUM: usize = 3;
    const F_POINTPARTICLES: usize = 4;
    const F_LASER_PROJECTILE: usize = 5;
    const S_FIRE: usize = 0;
    const S_MUZZLE: usize = 1;

    let g = |env: &RuleEnv, k: usize| [env.global(k), 0, 0];
    let set = if Vm::truth(args[0][0]) { G_SECONDARY } else { G_PRIMARY };
    let a = env.global_float(set);
    let c = f32::from_bits(env.call(F_COS, &[arg(a * env.global_float(G_DEG2RAD))])?[0]);
    let forward = env.global_vec(G_V_FORWARD).map(|x| x * c);
    let s = f32::from_bits(env.call(F_SIN, &[arg(a * env.global_float(G_DEG2RAD))])?[0]);
    let up = env.global_vec(G_V_UP).map(|x| x * s);
    let s_forward = [0, 1, 2].map(|k| forward[k] + up[k]);
    let me = env.global(G_SELF);
    env.call(F_SHOTDIR, &[ent(me), vec3(s_forward), g(env, G_RECOIL), env.string(S_FIRE), arg(1.0)])?;
    let muzzle = env.call(F_EFFECTNUM, &[env.string(S_MUZZLE)])?;
    let dir = env.global_vec(G_SHOTDIR).map(|x| x * 1000.0);
    env.call(F_POINTPARTICLES, &[muzzle, vec3(env.global_vec(G_SHOTORG_VISUAL)), vec3(dir), arg(1.0)])?;
    let args = [
        vec3(env.global_vec(G_SHOTDIR)),
        g(env, set + 1),
        g(env, set + 2),
        g(env, set + 3),
        g(env, set + 4),
        g(env, set + 5),
        arg(0.0),
        arg(1.0),
        g(env, set + 6),
    ];
    env.call(F_LASER_PROJECTILE, &args)?;
    Ok(Some([env.vm.globals[0]; 3]))
}

/// `laser_projectile` (`server/laser.qc`), a laser bolt (an exploding
/// one, RocketMinsta's, with `expl`): its damage, speed and life, and
/// it explodes on touch. Returns it. Switched by
/// `sv_rust_laser_projectile`.
pub(super) const LASER_PROJECTILE: Rule = Rule {
    function: "laser_projectile",
    cvar: "sv_rust_laser_projectile",
    code: 0x2ba27a3f91fcb16a,
    parms: &[3, 1, 1, 1, 1, 1, 1, 1, 1],
    returns: 1,
    fields: &["team", "velocity", "touch", "think", "nextthink"],
    globals: &["self", "weapon_shotorg", "time"],
    calls: &["projectile", "projectile_setup", "weapon_setup_projectile_velocity", "projectile_touch_explode", "stdproc_remove"],
    strings: &[],
    run: RuleRun::Acts(laser_projectile),
};

/// `entity(vector _shotdir, float _speed, float _dmg, float _dmg_edge,
/// float _dmg_radius, float _force, float expl, float issec, float
/// lifetime)`; `lifetime` comes in `EXTPARM#0`.
fn laser_projectile(env: &mut RuleEnv, args: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    const TEAM: usize = 0;
    const VELOCITY: usize = 1;
    const TOUCH: usize = 2;
    const THINK: usize = 3;
    const NEXTTHINK: usize = 4;
    const G_SELF: usize = 0;
    const G_SHOTORG: usize = 1;
    const G_TIME: usize = 2;
    const F_PROJECTILE: usize = 0;
    const F_SETUP: usize = 1;
    const F_SETUP_VELOCITY: usize = 2;
    const F_TOUCH: usize = 3;
    const F_REMOVE: usize = 4;
    /// `PROJECTILE_RM_LASER`, `PROJECTILE_LASER`, `WEAPON_LASER`,
    /// `HITTYPE_SECONDARY`, `EFFECT_IMPACT_LASER`, `VM_MOVETYPE_FLY`.
    const PROJECTILE_RM_LASER: f32 = 29.0;
    const PROJECTILE_LASER: f32 = 16.0;
    const WEAPON_LASER: f32 = 1.0;
    const HITTYPE_SECONDARY: i32 = 256;
    const IMPACT_LASER: f32 = 3.0;
    const MOVETYPE_FLY: f32 = 5.0;

    let dir = args[0].map(f32::from_bits);
    let speed = f32::from_bits(args[1][0]);
    let [dmg, edge, radius, force] = [2, 3, 4, 5].map(|k| args[k][0]);
    let kind = if Vm::truth(args[6][0]) { PROJECTILE_RM_LASER } else { PROJECTILE_LASER };
    let me = env.global(G_SELF);
    let missile = env.call(F_PROJECTILE, &[arg(1.0), arg(kind), arg(1.0), ent(me)])?[0];
    let deathtype = bitor(WEAPON_LASER, if Vm::truth(args[7][0]) { HITTYPE_SECONDARY } else { 0 });
    env.call(
        F_SETUP,
        &[
            ent(missile),
            vec3(env.global_vec(G_SHOTORG)),
            arg(IMPACT_LASER),
            arg(deathtype),
            [dmg, 0, 0],
            [edge, 0, 0],
            [radius, 0, 0],
            [force, 0, 0],
            arg(0.0),
            arg(MOVETYPE_FLY),
        ],
    )?;
    let me = env.global(G_SELF);
    env.set_field(missile, TEAM, env.field(me, TEAM)?)?;
    env.set_field_vec(missile, VELOCITY, dir.map(|x| x * speed))?;
    env.call(F_SETUP_VELOCITY, &[ent(missile)])?;
    env.set_field(missile, TOUCH, env.function(F_TOUCH))?;
    env.set_field(missile, THINK, env.function(F_REMOVE))?;
    env.set_field_float(missile, NEXTTHINK, env.global_float(G_TIME) + f32::from_bits(args[8][0]))?;
    Ok(Some([missile, 0, 0]))
}

/// `projectile_touch_explode` (`server/projectile.qc`), most weapons'
/// projectiles touching something: `PROJECTILE_TOUCH` (the plugins, its
/// owner, a push it is leaving, no impact), then it explodes. Switched by
/// `sv_rust_projectile_explode`, with `projectile_explode`.
pub(super) const PROJECTILE_TOUCH_EXPLODE: Rule = Rule {
    function: "projectile_touch_explode",
    cvar: "sv_rust_projectile_explode",
    code: 0x1580efc07b1d7697,
    parms: &[],
    returns: 0,
    fields: &["owner", "clipgroup", "lastpushtime", "velocity", "origin", "solid"],
    globals: &["self", "other", "time", "trace_plane_normal", "trace_ent"],
    calls: &[
        "plugin_chain_projectile_touch_handle",
        "setorigin",
        "projectile_no_impact_check",
        "stdproc_remove",
        "projectile_update_next_frame",
        "projectile_explode",
    ],
    strings: &[],
    run: RuleRun::Acts(projectile_touch_explode),
};

/// `void(void)`, `self` the projectile, `other` what it touched.
fn projectile_touch_explode(env: &mut RuleEnv, _: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    const F_EXPLODE: usize = 5;
    if projectile_touch(env)? {
        env.call(F_EXPLODE, &[])?;
    }
    Ok(Some([env.vm.globals[0]; 3]))
}

/// `PROJECTILE_TOUCH` (`server/projectile.qh`), what a projectile's touch
/// does first: whether it goes on. Not when a plugin took the touch, nor
/// on its owner or its own clip group, nor through a push it is leaving
/// (put back where it is), nor on a sky or a no-impact surface (then
/// removed); a solid hit makes it sent again at the next frame. A rule
/// that uses it names first the fields `owner`, `clipgroup`,
/// `lastpushtime`, `velocity`, `origin`, `solid`, the globals `self`,
/// `other`, `time`, `trace_plane_normal`, `trace_ent`, and the calls
/// `plugin_chain_projectile_touch_handle`, `setorigin`,
/// `projectile_no_impact_check`, `stdproc_remove`,
/// `projectile_update_next_frame`.
pub(super) fn projectile_touch(env: &mut RuleEnv) -> anyhow::Result<bool> {
    const OWNER: usize = 0;
    const CLIPGROUP: usize = 1;
    const LASTPUSHTIME: usize = 2;
    const VELOCITY: usize = 3;
    const ORIGIN: usize = 4;
    const SOLID: usize = 5;
    const G_SELF: usize = 0;
    const G_OTHER: usize = 1;
    const G_TIME: usize = 2;
    const G_PLANE_NORMAL: usize = 3;
    const G_TRACE_ENT: usize = 4;
    const F_TOUCH_HANDLE: usize = 0;
    const F_SETORIGIN: usize = 1;
    const F_NO_IMPACT: usize = 2;
    const F_REMOVE_SELF: usize = 3;
    const F_NEXT_FRAME: usize = 4;
    /// `VM_SOLID_TRIGGER`.
    const SOLID_TRIGGER: f32 = 1.0;

    if Vm::truth(env.call(F_TOUCH_HANDLE, &[])?[0]) {
        return Ok(false);
    }
    let (me, other) = (env.global(G_SELF), env.global(G_OTHER));
    let own = (Vm::truth(other) && other == env.field(me, OWNER)?)
        || (Vm::truth(env.field(me, CLIPGROUP)?) && env.field_float(other, CLIPGROUP)? == env.field_float(me, CLIPGROUP)?);
    if own {
        return Ok(false);
    }
    if env.field_float(me, LASTPUSHTIME)? >= env.global_float(G_TIME) {
        let (v, n) = (env.field_vec(me, VELOCITY)?, env.global_vec(G_PLANE_NORMAL));
        if v[0] * n[0] + v[1] * n[1] + v[2] * n[2] > 0.0 {
            env.call(F_SETORIGIN, &[ent(me), vec3(env.field_vec(me, ORIGIN)?)])?;
            return Ok(false);
        }
    }
    if Vm::truth(env.call(F_NO_IMPACT, &[])?[0]) {
        env.call(F_REMOVE_SELF, &[])?;
        return Ok(false);
    }
    let hit = env.global(G_TRACE_ENT);
    if Vm::truth(hit) && env.field_float(hit, SOLID)? > SOLID_TRIGGER {
        let me = env.global(G_SELF);
        env.call(F_NEXT_FRAME, &[ent(me)])?;
    }
    Ok(true)
}

/// `projectile_explode` (`server/projectile.qc`), a projectile
/// exploding: no longer hurt, its blast (`damage_radius` with its damage,
/// edge damage, radius, force, impact and death type, `other` hit
/// directly), then removed. Switched by `sv_rust_projectile_explode`.
pub(super) const PROJECTILE_EXPLODE: Rule = Rule {
    function: "projectile_explode",
    cvar: "sv_rust_projectile_explode",
    code: 0x9582edaca15ce02a,
    parms: &[],
    returns: 0,
    fields: &["event_damage", "takedamage", "realowner", "dmg", "dmg_edge", "dmg_radius", "dmg_force", "species", "projectiledeathtype"],
    globals: &["self", "other", "world", "DAMAGE_NO"],
    calls: &["damage_radius", "stdproc_remove"],
    strings: &[],
    run: RuleRun::Acts(projectile_explode),
};

/// `void(void)`, `self` the projectile. `event_damage` is set to `NULL`,
/// the never written global that is 0.
fn projectile_explode(env: &mut RuleEnv, _: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    const EVENT_DAMAGE: usize = 0;
    const TAKEDAMAGE: usize = 1;
    const REALOWNER: usize = 2;
    const DMG: usize = 3;
    const DMG_EDGE: usize = 4;
    const DMG_RADIUS: usize = 5;
    const DMG_FORCE: usize = 6;
    const SPECIES: usize = 7;
    const DEATHTYPE: usize = 8;
    const G_SELF: usize = 0;
    const G_OTHER: usize = 1;
    const G_WORLD: usize = 2;
    const G_DAMAGE_NO: usize = 3;
    const F_RADIUS: usize = 0;
    const F_REMOVE_SELF: usize = 1;

    let me = env.global(G_SELF);
    env.set_field(me, EVENT_DAMAGE, 0)?;
    env.set_field(me, TAKEDAMAGE, env.global(G_DAMAGE_NO))?;
    let f = |env: &RuleEnv, k: usize| -> anyhow::Result<[u32; 3]> { Ok([env.field(me, k)?, 0, 0]) };
    let args = [
        ent(me),
        f(env, REALOWNER)?,
        f(env, DMG)?,
        f(env, DMG_EDGE)?,
        f(env, DMG_RADIUS)?,
        ent(env.global(G_WORLD)),
        f(env, DMG_FORCE)?,
        f(env, SPECIES)?,
        f(env, DEATHTYPE)?,
        ent(env.global(G_OTHER)),
    ];
    env.call(F_RADIUS, &args)?;
    env.call(F_REMOVE_SELF, &[])?;
    Ok(Some([env.vm.globals[0]; 3]))
}

/// `weapon_rocketlauncher_attack` (`server/weapon/rocketlauncher.qc`), a
/// rocket fired: the rocket spent, the flash, recoil and sound, the
/// muzzle flash, then the rocket (started 3 units back so that it hits
/// a wall at the right point; guided, detonated by its owner, shot down
/// by its health), pushed ahead with `g_balance_rocketlauncher_premove`.
/// Switched by `sv_rust_weapon_rocketlauncher_attack`.
pub(super) const WEAPON_ROCKETLAUNCHER_ATTACK: Rule = Rule {
    function: "weapon_rocketlauncher_attack",
    cvar: "sv_rust_weapon_rocketlauncher_attack",
    code: 0xf230347516c497e8,
    parms: &[],
    returns: 0,
    fields: &[
        "items",
        "ammo_rockets",
        "owner",
        "classname",
        "realowner",
        "lastrocket",
        "spawnshieldtime",
        "pushltime",
        "takedamage",
        "damageforcescale",
        "health",
        "event_damage",
        "velocity",
        "touch",
        "think",
        "nextthink",
        "cnt",
        "entremove",
    ],
    globals: &[
        "self",
        "time",
        "v_forward",
        "weapon_shotorg",
        "weapon_shotorg_visual",
        "weapon_shotdir",
        "g_balance_rocketlauncher_ammo",
        "g_balance_rocketlauncher_recoil",
        "g_balance_rocketlauncher_guiderate",
        "g_balance_rocketlauncher_speedaccel",
        "g_balance_rocketlauncher_damage",
        "g_balance_rocketlauncher_edgedamage",
        "g_balance_rocketlauncher_radius",
        "g_balance_rocketlauncher_force",
        "g_balance_rocketlauncher_detonatedelay",
        "g_balance_rocketlauncher_guidedelay",
        "DAMAGE_YES",
        "g_balance_rocketlauncher_damageforcescale",
        "g_balance_rocketlauncher_health",
        "g_balance_rocketlauncher_speedstart",
        "g_weaponspeedfactor",
        "g_balance_rocketlauncher_lifetime",
        "g_balance_rocketlauncher_premove",
    ],
    calls: &[
        "weapon_flash",
        "weapon_setup_shotdir",
        "particleeffectnum",
        "pointparticles",
        "projectile",
        "projectile_setup",
        "warpzone_refsys_copy",
        "weapon_rocketlauncher_damage",
        "weapon_setup_projectile_velocity",
        "weapon_rocketlauncher_touch",
        "weapon_rocketlauncher_think",
        "weapon_rocketlauncher_unregister",
        "projectile_premove",
    ],
    strings: &["weapons/rocket_fire.wav", "rocketlauncher_muzzleflash", "rocket"],
    run: RuleRun::Acts(weapon_rocketlauncher_attack),
};

/// `void(void)`, `self` the player. Vectors are computed part by part as
/// the program does (`shotdir * speedstart * g_weaponspeedfactor`).
fn weapon_rocketlauncher_attack(env: &mut RuleEnv, _: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    const ITEMS: usize = 0;
    const AMMO_ROCKETS: usize = 1;
    const OWNER: usize = 2;
    const CLASSNAME: usize = 3;
    const REALOWNER: usize = 4;
    const LASTROCKET: usize = 5;
    const SPAWNSHIELDTIME: usize = 6;
    const PUSHLTIME: usize = 7;
    const TAKEDAMAGE: usize = 8;
    const DAMAGEFORCESCALE: usize = 9;
    const HEALTH: usize = 10;
    const EVENT_DAMAGE: usize = 11;
    const VELOCITY: usize = 12;
    const TOUCH: usize = 13;
    const THINK: usize = 14;
    const NEXTTHINK: usize = 15;
    const CNT: usize = 16;
    const ENTREMOVE: usize = 17;
    const G_SELF: usize = 0;
    const G_TIME: usize = 1;
    const G_V_FORWARD: usize = 2;
    const G_SHOTORG: usize = 3;
    const G_SHOTORG_VISUAL: usize = 4;
    const G_SHOTDIR: usize = 5;
    const G_AMMO: usize = 6;
    const G_RECOIL: usize = 7;
    const G_GUIDERATE: usize = 8;
    const G_SPEEDACCEL: usize = 9;
    const G_DAMAGE: usize = 10;
    const G_EDGEDAMAGE: usize = 11;
    const G_RADIUS: usize = 12;
    const G_FORCE: usize = 13;
    const G_DETONATEDELAY: usize = 14;
    const G_GUIDEDELAY: usize = 15;
    const G_DAMAGE_YES: usize = 16;
    const G_DAMAGEFORCESCALE: usize = 17;
    const G_HEALTH: usize = 18;
    const G_SPEEDSTART: usize = 19;
    const G_SPEEDFACTOR: usize = 20;
    const G_LIFETIME: usize = 21;
    const G_PREMOVE: usize = 22;
    const F_FLASH: usize = 0;
    const F_SHOTDIR: usize = 1;
    const F_EFFECTNUM: usize = 2;
    const F_POINTPARTICLES: usize = 3;
    const F_PROJECTILE: usize = 4;
    const F_SETUP: usize = 5;
    const F_REFSYS_COPY: usize = 6;
    const F_DAMAGE: usize = 7;
    const F_SETUP_VELOCITY: usize = 8;
    const F_TOUCH: usize = 9;
    const F_THINK: usize = 10;
    const F_UNREGISTER: usize = 11;
    const F_PREMOVE: usize = 12;
    const S_FIRE: usize = 0;
    const S_MUZZLE: usize = 1;
    const S_ROCKET: usize = 2;
    /// `ITEM_UNLIMITED_WEAPON_AMMO`, `WEAPON_FLASH_ROCKET`,
    /// `PROJECTILE_ROCKET`, `EFFECT_IMPACT_ROCKET`,
    /// `WEAPON_ROCKET_LAUNCHER`, `VM_MOVETYPE_FLY`.
    const UNLIMITED_AMMO: i32 = 1;
    const FLASH_ROCKET: f32 = 3.0;
    const PROJECTILE_ROCKET: f32 = 19.0;
    const IMPACT_ROCKET: f32 = 5.0;
    const WEAPON_ROCKET_LAUNCHER: f32 = 9.0;
    const MOVETYPE_FLY: f32 = 5.0;

    let g = |env: &RuleEnv, k: usize| [env.global(k), 0, 0];
    let me = env.global(G_SELF);
    if bitand(env.field_float(me, ITEMS)?, UNLIMITED_AMMO) == 0.0 {
        env.set_field_float(me, AMMO_ROCKETS, env.field_float(me, AMMO_ROCKETS)? - env.global_float(G_AMMO))?;
    }
    env.call(F_FLASH, &[arg(FLASH_ROCKET)])?;
    let me = env.global(G_SELF);
    env.call(F_SHOTDIR, &[ent(me), vec3(env.global_vec(G_V_FORWARD)), g(env, G_RECOIL), env.string(S_FIRE), arg(1.0)])?;
    let muzzle = env.call(F_EFFECTNUM, &[env.string(S_MUZZLE)])?;
    let dir = env.global_vec(G_SHOTDIR).map(|x| x * 1000.0);
    env.call(F_POINTPARTICLES, &[muzzle, vec3(env.global_vec(G_SHOTORG_VISUAL)), vec3(dir), arg(1.0)])?;
    // A client animated rocket: neither guided nor accelerating.
    let animate = env.global_float(G_GUIDERATE) == 0.0 && env.global_float(G_SPEEDACCEL) == 0.0;
    let me = env.global(G_SELF);
    let missile = env.call(F_PROJECTILE, &[arg(if animate { 1.0 } else { 0.0 }), arg(PROJECTILE_ROCKET), arg(0.0), ent(me)])?[0];
    let (org, fwd) = (env.global_vec(G_SHOTORG), env.global_vec(G_V_FORWARD));
    let start = [0, 1, 2].map(|k| org[k] - fwd[k] * 3.0);
    env.call(
        F_SETUP,
        &[
            ent(missile),
            vec3(start),
            arg(IMPACT_ROCKET),
            arg(WEAPON_ROCKET_LAUNCHER),
            g(env, G_DAMAGE),
            g(env, G_EDGEDAMAGE),
            g(env, G_RADIUS),
            g(env, G_FORCE),
            arg(0.0),
            arg(MOVETYPE_FLY),
        ],
    )?;
    env.call(F_REFSYS_COPY, &[ent(missile), ent(env.field(missile, OWNER)?)])?;
    let me = env.global(G_SELF);
    let time = env.global_float(G_TIME);
    env.set_field(missile, CLASSNAME, env.string(S_ROCKET)[0])?;
    env.set_field(missile, REALOWNER, me)?;
    env.set_field(missile, LASTROCKET, me)?;
    env.set_field(me, LASTROCKET, missile)?;
    let delay = env.global_float(G_DETONATEDELAY);
    env.set_field_float(missile, SPAWNSHIELDTIME, if delay >= 0.0 { time + delay } else { -1.0 })?;
    env.set_field_float(missile, PUSHLTIME, time + env.global_float(G_GUIDEDELAY))?;
    env.set_field(missile, TAKEDAMAGE, env.global(G_DAMAGE_YES))?;
    env.set_field(missile, DAMAGEFORCESCALE, env.global(G_DAMAGEFORCESCALE))?;
    env.set_field(missile, HEALTH, env.global(G_HEALTH))?;
    env.set_field(missile, EVENT_DAMAGE, env.function(F_DAMAGE))?;
    let (speed, factor) = (env.global_float(G_SPEEDSTART), env.global_float(G_SPEEDFACTOR));
    env.set_field_vec(missile, VELOCITY, env.global_vec(G_SHOTDIR).map(|x| x * speed * factor))?;
    env.call(F_SETUP_VELOCITY, &[ent(missile)])?;
    env.set_field(missile, TOUCH, env.function(F_TOUCH))?;
    env.set_field(missile, THINK, env.function(F_THINK))?;
    let time = env.global_float(G_TIME);
    env.set_field_float(missile, NEXTTHINK, time)?;
    env.set_field_float(missile, CNT, time + env.global_float(G_LIFETIME))?;
    env.set_field(missile, ENTREMOVE, env.function(F_UNREGISTER))?;
    if Vm::truth(env.global(G_PREMOVE)) {
        env.call(F_PREMOVE, &[ent(missile), g(env, G_PREMOVE)])?;
    }
    Ok(Some([env.vm.globals[0]; 3]))
}

/// `weapon_rocketlauncher_touch` (`server/weapon/rocketlauncher.qc`), a
/// rocket touching something: `PROJECTILE_TOUCH`, then
/// `weapon_rocketlauncher_explode`. The same code as
/// `projectile_touch_explode` (its calls in the same order, the last one
/// the rocket's own explosion). Switched by
/// `sv_rust_weapon_rocketlauncher_touch`, with the explosion and
/// `weapon_rocketlauncher_unregister`.
pub(super) const WEAPON_ROCKETLAUNCHER_TOUCH: Rule = Rule {
    function: "weapon_rocketlauncher_touch",
    cvar: "sv_rust_weapon_rocketlauncher_touch",
    code: 0x7d2bd134dc0ba9b5,
    calls: &[
        "plugin_chain_projectile_touch_handle",
        "setorigin",
        "projectile_no_impact_check",
        "stdproc_remove",
        "projectile_update_next_frame",
        "weapon_rocketlauncher_explode",
    ],
    ..PROJECTILE_TOUCH_EXPLODE
};

/// `weapon_rocketlauncher_explode` (`server/weapon/rocketlauncher.qc`), a
/// rocket exploding: "AirShot" announced to its owner when it hits an
/// enemy player in the air, then the blast as the owner's (not an akimbo
/// ghost's). Switched by `sv_rust_weapon_rocketlauncher_touch`.
pub(super) const WEAPON_ROCKETLAUNCHER_EXPLODE: Rule = Rule {
    function: "weapon_rocketlauncher_explode",
    cvar: "sv_rust_weapon_rocketlauncher_touch",
    code: 0x83eef53aa7d444f4,
    parms: &[],
    returns: 0,
    fields: &["takedamage", "classname", "owner", "realowner"],
    globals: &["self", "other", "DAMAGE_AIM"],
    calls: &["team_is_different_teams", "physics_is_flying", "announce", "projectile_explode"],
    strings: &["player", "announcer/male/airshot.wav", "^5Air^1Shot"],
    run: RuleRun::Acts(weapon_rocketlauncher_explode),
};

/// `void(void)`, `self` the rocket, `other` what it hit.
fn weapon_rocketlauncher_explode(env: &mut RuleEnv, _: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    const TAKEDAMAGE: usize = 0;
    const CLASSNAME: usize = 1;
    const OWNER: usize = 2;
    const REALOWNER: usize = 3;
    const G_SELF: usize = 0;
    const G_OTHER: usize = 1;
    const G_DAMAGE_AIM: usize = 2;
    const F_DIFFERENT_TEAMS: usize = 0;
    const F_FLYING: usize = 1;
    const F_ANNOUNCE: usize = 2;
    const F_EXPLODE: usize = 3;
    const S_PLAYER: usize = 0;
    const S_AIRSHOT: usize = 1;
    const S_AIRSHOT_TEXT: usize = 2;

    let other = env.global(G_OTHER);
    if env.field_float(other, TAKEDAMAGE)? == env.global_float(G_DAMAGE_AIM) {
        let classname = env.field(other, CLASSNAME)? as i32;
        let player = env.string(S_PLAYER)[0] as i32;
        if env.vm.string(classname) == env.vm.string(player) {
            let owner = env.field(env.global(G_SELF), OWNER)?;
            if Vm::truth(env.call(F_DIFFERENT_TEAMS, &[ent(owner), ent(env.global(G_OTHER))])?[0])
                && Vm::truth(env.call(F_FLYING, &[ent(env.global(G_OTHER))])?[0])
            {
                let owner = env.field(env.global(G_SELF), OWNER)?;
                env.call(F_ANNOUNCE, &[ent(owner), env.string(S_AIRSHOT), env.string(S_AIRSHOT_TEXT)])?;
            }
        }
    }
    let me = env.global(G_SELF);
    env.set_field(me, REALOWNER, env.field(me, OWNER)?)?;
    env.call(F_EXPLODE, &[])?;
    Ok(Some([env.vm.globals[0]; 3]))
}

/// `weapon_rocketlauncher_unregister` (`server/weapon/rocketlauncher.qc`),
/// a rocket removed: no longer its owner's last rocket (to guide or
/// detonate). Switched by `sv_rust_weapon_rocketlauncher_touch`.
pub(super) const WEAPON_ROCKETLAUNCHER_UNREGISTER: Rule = Rule {
    function: "weapon_rocketlauncher_unregister",
    cvar: "sv_rust_weapon_rocketlauncher_touch",
    code: 0x9e9200734d9642de,
    parms: &[],
    returns: 0,
    fields: &["owner", "lastrocket"],
    globals: &["self", "world"],
    calls: &[],
    strings: &[],
    run: RuleRun::Acts(weapon_rocketlauncher_unregister),
};

/// `void(void)`, `self` the rocket.
fn weapon_rocketlauncher_unregister(env: &mut RuleEnv, _: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    const OWNER: usize = 0;
    const LASTROCKET: usize = 1;
    const G_SELF: usize = 0;
    const G_WORLD: usize = 1;
    let me = env.global(G_SELF);
    if Vm::truth(env.field(me, OWNER)?) && env.field(env.field(me, LASTROCKET)?, LASTROCKET)? == me {
        let last = env.field(me, LASTROCKET)?;
        env.set_field(last, LASTROCKET, env.global(G_WORLD))?;
    }
    Ok(Some([env.vm.globals[0]; 3]))
}

/// `weapon_rocketlauncher_think` (`server/weapon/rocketlauncher.qc`), a
/// rocket's every frame: it explodes at the end of its life (as a
/// bounce, hitting nothing), accelerates up to its speed, is steered
/// toward where its owner aims while the owner holds the launcher (the
/// last rocket, not released, after `g_balance_rocketlauncher_guidedelay`,
/// alive; a turn limited per frame), and is detonated when asked to
/// later. Switched by `sv_rust_weapon_rocketlauncher_think`.
pub(super) const WEAPON_ROCKETLAUNCHER_THINK: Rule = Rule {
    function: "weapon_rocketlauncher_think",
    cvar: "sv_rust_weapon_rocketlauncher_think",
    code: 0xccee33fb1a5bf8a5,
    parms: &[],
    returns: 0,
    fields: &[
        "nextthink",
        "cnt",
        "projectiledeathtype",
        "angles",
        "velocity",
        "owner",
        "weapon",
        "lastrocket",
        "rl_release",
        "rl_detonate_later",
        "pushltime",
        "deadflag",
        "v_angle",
        "realowner",
        "punchangle",
        "origin",
        "count",
    ],
    globals: &[
        "self",
        "other",
        "world",
        "time",
        "frametime",
        "v_forward",
        "weapon_shotdir",
        "weapon_shotorg",
        "DEAD_NO",
        "g_balance_rocketlauncher_speed",
        "g_weaponspeedfactor",
        "g_balance_rocketlauncher_speedaccel",
        "g_balance_rocketlauncher_guiderate",
        "g_balance_rocketlauncher_guideratedelay",
        "g_balance_rocketlauncher_guidegoal",
    ],
    calls: &[
        "weapon_rocketlauncher_explode",
        "makevectors",
        "min",
        "weapon_rocketlauncher_remote_explode",
        "bound",
        "vlen",
        "weapon_setup_shotdir",
        "warpzone_refsys_transform_velocity",
        "warpzone_refsys_transform_origin",
        "normalize",
        "weapon_rocketlauncher_rocket_steerto",
        "particleeffectnum",
        "pointparticles",
        "vm_sound",
    ],
    strings: &["", "rocket_guide", "weapons/rocket_mode.wav"],
    run: RuleRun::Acts(weapon_rocketlauncher_think),
};

/// `void(void)`, `self` the rocket. Vectors are computed part by part in
/// the program's order: `angles_x * '-1 0 0' + angles_y * '0 1 0'` keeps
/// its products by 0 (a NaN or an infinite angle gives NaN, -0 stays),
/// dot products add x, y then z.
#[allow(clippy::neg_multiply)]
fn weapon_rocketlauncher_think(env: &mut RuleEnv, _: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    const NEXTTHINK: usize = 0;
    const CNT: usize = 1;
    const DEATHTYPE: usize = 2;
    const ANGLES: usize = 3;
    const VELOCITY: usize = 4;
    const OWNER: usize = 5;
    const WEAPON: usize = 6;
    const LASTROCKET: usize = 7;
    const RL_RELEASE: usize = 8;
    const RL_DETONATE_LATER: usize = 9;
    const PUSHLTIME: usize = 10;
    const DEADFLAG: usize = 11;
    const V_ANGLE: usize = 12;
    const REALOWNER: usize = 13;
    const PUNCHANGLE: usize = 14;
    const ORIGIN: usize = 15;
    const COUNT: usize = 16;
    const G_SELF: usize = 0;
    const G_OTHER: usize = 1;
    const G_WORLD: usize = 2;
    const G_TIME: usize = 3;
    const G_FRAMETIME: usize = 4;
    const G_V_FORWARD: usize = 5;
    const G_SHOTDIR: usize = 6;
    const G_SHOTORG: usize = 7;
    const G_DEAD_NO: usize = 8;
    const G_SPEED: usize = 9;
    const G_SPEEDFACTOR: usize = 10;
    const G_SPEEDACCEL: usize = 11;
    const G_GUIDERATE: usize = 12;
    const G_GUIDERATEDELAY: usize = 13;
    const G_GUIDEGOAL: usize = 14;
    const F_EXPLODE: usize = 0;
    const F_MAKEVECTORS: usize = 1;
    const F_MIN: usize = 2;
    const F_REMOTE_EXPLODE: usize = 3;
    const F_BOUND: usize = 4;
    const F_VLEN: usize = 5;
    const F_SHOTDIR: usize = 6;
    const F_TRANSFORM_VELOCITY: usize = 7;
    const F_TRANSFORM_ORIGIN: usize = 8;
    const F_NORMALIZE: usize = 9;
    const F_STEERTO: usize = 10;
    const F_EFFECTNUM: usize = 11;
    const F_POINTPARTICLES: usize = 12;
    const F_SOUND: usize = 13;
    const S_EMPTY: usize = 0;
    const S_GUIDE: usize = 1;
    const S_MODE: usize = 2;
    /// `HITTYPE_BOUNCE`, `WEAPON_ROCKET_LAUNCHER`, `CHAN_WEAPON2`,
    /// `VOL_BASE`, `ATTN_NORM`.
    const HITTYPE_BOUNCE: i32 = 1024;
    const WEAPON_ROCKET_LAUNCHER: f32 = 9.0;
    const CHAN_WEAPON2: f32 = 5.0;
    const VOL_BASE: f32 = 0.7;
    const ATTN_NORM: f32 = 0.5;
    let float = |x: [u32; 3]| f32::from_bits(x[0]);
    let dot = |a: [f32; 3], b: [f32; 3]| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];

    let me = env.global(G_SELF);
    env.set_field_float(me, NEXTTHINK, env.global_float(G_TIME))?;
    if env.global_float(G_TIME) > env.field_float(me, CNT)? {
        env.set_global(G_OTHER, env.global(G_WORLD));
        env.set_field_float(me, DEATHTYPE, bitor(env.field_float(me, DEATHTYPE)?, HITTYPE_BOUNCE))?;
        env.call(F_EXPLODE, &[])?;
        return Ok(Some([env.vm.globals[0]; 3]));
    }
    // Accelerate.
    let angles = env.field_vec(me, ANGLES)?;
    let (ax, ay) = (angles[0], angles[1]);
    let flat = [ax * -1.0 + ay * 0.0, ax * 0.0 + ay * 1.0, ax * 0.0 + ay * 0.0];
    env.call(F_MAKEVECTORS, &[vec3(flat)])?;
    let me = env.global(G_SELF);
    let factor = env.global_float(G_SPEEDFACTOR);
    let velspeed = env.global_float(G_SPEED) * factor - dot(env.field_vec(me, VELOCITY)?, env.global_vec(G_V_FORWARD));
    if velspeed > 0.0 {
        let velocity = env.field_vec(me, VELOCITY)?;
        let most = env.global_float(G_SPEEDACCEL) * factor * env.global_float(G_FRAMETIME);
        let add = float(env.call(F_MIN, &[arg(most), arg(velspeed)])?);
        let fwd = env.global_vec(G_V_FORWARD);
        env.set_field_vec(me, VELOCITY, [0, 1, 2].map(|k| velocity[k] + fwd[k] * add))?;
    }
    let me = env.global(G_SELF);
    if env.field_float(env.field(me, OWNER)?, WEAPON)? != WEAPON_ROCKET_LAUNCHER {
        return Ok(Some([env.vm.globals[0]; 3]));
    }
    let last = me == env.field(env.field(me, LASTROCKET)?, LASTROCKET)?;
    if last
        && !Vm::truth(env.field(env.field(me, OWNER)?, RL_RELEASE)?)
        && Vm::truth(env.global(G_GUIDERATE))
        && env.global_float(G_TIME) > env.field_float(me, PUSHLTIME)?
        && env.field_float(env.field(me, OWNER)?, DEADFLAG)? == env.global_float(G_DEAD_NO)
    {
        let delay = env.global_float(G_GUIDERATEDELAY);
        let f = if Vm::truth(env.global(G_GUIDERATEDELAY)) {
            let x = qdiv(env.global_float(G_TIME) - env.field_float(me, PUSHLTIME)?, delay);
            float(env.call(F_BOUND, &[arg(0.0), arg(x), arg(1.0)])?)
        } else {
            1.0
        };
        let me = env.global(G_SELF);
        let speed = float(env.call(F_VLEN, &[vec3(env.field_vec(me, VELOCITY)?)])?);
        let me = env.global(G_SELF);
        env.call(F_MAKEVECTORS, &[vec3(env.field_vec(env.field(me, OWNER)?, V_ANGLE)?)])?;
        let me = env.global(G_SELF);
        let punch = env.field_vec(env.field(me, REALOWNER)?, PUNCHANGLE)?;
        let realowner = env.field(me, REALOWNER)?;
        env.call(F_SHOTDIR, &[ent(realowner), vec3(env.global_vec(G_V_FORWARD)), arg(0.0), env.string(S_EMPTY), arg(0.0)])?;
        let me = env.global(G_SELF);
        env.set_field_vec(env.field(me, REALOWNER)?, PUNCHANGLE, punch)?;
        let owner = env.field(me, OWNER)?;
        let desireddir = env.call(F_TRANSFORM_VELOCITY, &[ent(owner), ent(me), vec3(env.global_vec(G_SHOTDIR))])?.map(f32::from_bits);
        let me = env.global(G_SELF);
        let owner = env.field(me, OWNER)?;
        let desiredorigin = env.call(F_TRANSFORM_ORIGIN, &[ent(owner), ent(me), vec3(env.global_vec(G_SHOTORG))])?.map(f32::from_bits);
        let me = env.global(G_SELF);
        let olddir = env.call(F_NORMALIZE, &[vec3(env.field_vec(me, VELOCITY)?)])?;
        // Steer toward a point `guidegoal` ahead of the rocket's
        // projection on the line of aim.
        let me = env.global(G_SELF);
        let origin = env.field_vec(me, ORIGIN)?;
        let along = dot([0, 1, 2].map(|k| origin[k] - desiredorigin[k]), desireddir) + env.global_float(G_GUIDEGOAL);
        let goal = [0, 1, 2].map(|k| desiredorigin[k] + along * desireddir[k]);
        let origin = env.field_vec(me, ORIGIN)?;
        let todir = env.call(F_NORMALIZE, &[vec3([0, 1, 2].map(|k| goal[k] - origin[k]))])?;
        let turn = env.global_float(G_GUIDERATE) * f * env.global_float(G_FRAMETIME);
        let turn = env.call(F_MIN, &[arg(180.0), arg(turn)])?;
        let newdir = env.call(F_STEERTO, &[olddir, todir, turn])?.map(f32::from_bits);
        let me = env.global(G_SELF);
        env.set_field_vec(me, VELOCITY, newdir.map(|x| x * speed))?;
        if !Vm::truth(env.field(me, COUNT)?) {
            let effect = env.call(F_EFFECTNUM, &[env.string(S_GUIDE)])?;
            let me = env.global(G_SELF);
            env.call(F_POINTPARTICLES, &[effect, vec3(env.field_vec(me, ORIGIN)?), vec3(env.field_vec(me, VELOCITY)?), arg(1.0)])?;
            let me = env.global(G_SELF);
            let owner = env.field(me, OWNER)?;
            env.call(F_SOUND, &[ent(owner), arg(CHAN_WEAPON2), env.string(S_MODE), arg(VOL_BASE), arg(ATTN_NORM)])?;
            let me = env.global(G_SELF);
            env.set_field_float(me, COUNT, 1.0)?;
        }
    }
    let me = env.global(G_SELF);
    if Vm::truth(env.field(me, RL_DETONATE_LATER)?) {
        env.call(F_REMOTE_EXPLODE, &[])?;
    }
    Ok(Some([env.vm.globals[0]; 3]))
}

/// `weapon_rocketlauncher_remote_explode`
/// (`server/weapon/rocketlauncher.qc`), a rocket detonated by its owner
/// (alive, still guiding a rocket): once `spawnshieldtime` is past, or,
/// a negative one (`g_balance_rocketlauncher_detonatedelay` below 0),
/// when the owner is out of the blast radius. Switched by
/// `sv_rust_weapon_rocketlauncher_think`, with the think and the
/// steering.
pub(super) const WEAPON_ROCKETLAUNCHER_REMOTE_EXPLODE: Rule = Rule {
    function: "weapon_rocketlauncher_remote_explode",
    cvar: "sv_rust_weapon_rocketlauncher_think",
    code: 0x38640267bad01e21,
    parms: &[],
    returns: 0,
    fields: &["owner", "deadflag", "lastrocket", "spawnshieldtime", "origin", "projectiledeathtype"],
    globals: &["self", "other", "world", "time", "DEAD_NO", "g_balance_rocketlauncher_radius"],
    calls: &["entity_nearest_point_on_box", "vlen", "weapon_rocketlauncher_explode"],
    strings: &[],
    run: RuleRun::Acts(weapon_rocketlauncher_remote_explode),
};

/// `void(void)`, `self` the rocket.
fn weapon_rocketlauncher_remote_explode(env: &mut RuleEnv, _: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    const OWNER: usize = 0;
    const DEADFLAG: usize = 1;
    const LASTROCKET: usize = 2;
    const SPAWNSHIELDTIME: usize = 3;
    const ORIGIN: usize = 4;
    const DEATHTYPE: usize = 5;
    const G_SELF: usize = 0;
    const G_OTHER: usize = 1;
    const G_WORLD: usize = 2;
    const G_TIME: usize = 3;
    const G_DEAD_NO: usize = 4;
    const G_RADIUS: usize = 5;
    const F_NEAREST: usize = 0;
    const F_VLEN: usize = 1;
    const F_EXPLODE: usize = 2;
    /// `HITTYPE_BOUNCE`.
    const HITTYPE_BOUNCE: i32 = 1024;
    let done = |env: &RuleEnv| Ok(Some([env.vm.globals[0]; 3]));

    let me = env.global(G_SELF);
    if env.field_float(env.field(me, OWNER)?, DEADFLAG)? != env.global_float(G_DEAD_NO) || !Vm::truth(env.field(env.field(me, LASTROCKET)?, LASTROCKET)?) {
        return done(env);
    }
    let now = if env.field_float(me, SPAWNSHIELDTIME)? >= 0.0 {
        env.global_float(G_TIME) >= env.field_float(me, SPAWNSHIELDTIME)?
    } else {
        // The safety device: never in its owner's face.
        let origin = env.field_vec(me, ORIGIN)?;
        let near = env.call(F_NEAREST, &[ent(env.field(me, OWNER)?), vec3(origin)])?.map(f32::from_bits);
        let me = env.global(G_SELF);
        let origin = env.field_vec(me, ORIGIN)?;
        let d = f32::from_bits(env.call(F_VLEN, &[vec3([0, 1, 2].map(|k| near[k] - origin[k]))])?[0]);
        d > env.global_float(G_RADIUS)
    };
    if now {
        env.set_global(G_OTHER, env.global(G_WORLD));
        let me = env.global(G_SELF);
        env.set_field_float(me, DEATHTYPE, bitor(env.field_float(me, DEATHTYPE)?, HITTYPE_BOUNCE))?;
        env.call(F_EXPLODE, &[])?;
    }
    done(env)
}

/// `weapon_rocketlauncher_rocket_steerto`
/// (`server/weapon/rocketlauncher.qc`), a guided rocket's new direction:
/// `goaldir` when within `maxturn_angle` degrees of `thisdir`, else
/// turned toward it by that angle (by 45° steps, then the rest). Switched
/// by `sv_rust_weapon_rocketlauncher_think`.
pub(super) const WEAPON_ROCKETLAUNCHER_ROCKET_STEERTO: Rule = Rule {
    function: "weapon_rocketlauncher_rocket_steerto",
    cvar: "sv_rust_weapon_rocketlauncher_think",
    code: 0x608ca11ff356e534,
    parms: &[3, 3, 1],
    returns: 3,
    fields: &[],
    globals: &["MATH_DEG2RAD"],
    calls: &["cos", "weapon_rocketlauncher_rocket_steerto", "normalize", "tan"],
    strings: &[],
    run: RuleRun::Acts(weapon_rocketlauncher_rocket_steerto),
};

/// `vector(vector thisdir, vector goaldir, float maxturn_angle)`, both
/// directions normalized; the angle in degrees. `45 * MATH_DEG2RAD` is
/// computed afresh each time, as the program does.
fn weapon_rocketlauncher_rocket_steerto(env: &mut RuleEnv, args: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    const G_DEG2RAD: usize = 0;
    const F_COS: usize = 0;
    const F_STEERTO: usize = 1;
    const F_NORMALIZE: usize = 2;
    const F_TAN: usize = 3;
    let dot = |a: [f32; 3], b: [f32; 3]| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];

    let mut thisdir = args[0].map(f32::from_bits);
    let goaldir = args[1].map(f32::from_bits);
    let mut angle = f32::from_bits(args[2][0]) * env.global_float(G_DEG2RAD);
    let cos = f32::from_bits(env.call(F_COS, &[arg(angle)])?[0]);
    if dot(thisdir, goaldir) > cos {
        return Ok(Some(args[1]));
    }
    while angle > 45.0 * env.global_float(G_DEG2RAD) {
        thisdir = env.call(F_STEERTO, &[vec3(thisdir), vec3(goaldir), arg(45.0)])?.map(f32::from_bits);
        angle -= 45.0 * env.global_float(G_DEG2RAD);
    }
    let v = [0, 1, 2].map(|k| goaldir[k] - thisdir[k]);
    let along = dot(v, goaldir);
    let steerdir = env.call(F_NORMALIZE, &[vec3([0, 1, 2].map(|k| v[k] + along * thisdir[k]))])?.map(f32::from_bits);
    let tan = f32::from_bits(env.call(F_TAN, &[arg(angle)])?[0]);
    let turned = env.call(F_NORMALIZE, &[vec3([0, 1, 2].map(|k| steerdir[k] * tan + thisdir[k]))])?;
    Ok(Some(turned))
}

/// `weapon_rocketlauncher_damage` (`server/weapon/rocketlauncher.qc`), a
/// rocket shot at: its health lowered, and once none is left it
/// explodes (`damage_prepare_explosion`, the attacker's). Switched by
/// `sv_rust_weapon_rocketlauncher_touch`.
pub(super) const WEAPON_ROCKETLAUNCHER_DAMAGE: Rule = Rule {
    function: "weapon_rocketlauncher_damage",
    cvar: "sv_rust_weapon_rocketlauncher_touch",
    code: 0x603dbb347b4c75c2,
    parms: &[1, 1, 1, 1, 3, 3],
    returns: 0,
    fields: &["health"],
    globals: &["self"],
    calls: &["damage_prepare_explosion", "weapon_rocketlauncher_explode"],
    strings: &[],
    run: RuleRun::Acts(weapon_rocketlauncher_damage),
};

/// `void(entity inflictor, entity attacker, float _damage, float
/// deathtype, vector hitloc, vector force)`, `self` the rocket.
fn weapon_rocketlauncher_damage(env: &mut RuleEnv, args: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    const HEALTH: usize = 0;
    const G_SELF: usize = 0;
    const F_PREPARE: usize = 0;
    const F_EXPLODE: usize = 1;
    let me = env.global(G_SELF);
    if env.field_float(me, HEALTH)? <= 0.0 {
        return Ok(Some([env.vm.globals[0]; 3]));
    }
    env.set_field_float(me, HEALTH, env.field_float(me, HEALTH)? - f32::from_bits(args[2][0]))?;
    if env.field_float(me, HEALTH)? <= 0.0 {
        env.call(F_PREPARE, &[args[1], [env.function(F_EXPLODE), 0, 0]])?;
    }
    Ok(Some([env.vm.globals[0]; 3]))
}

/// `weapon_grenadelauncher_attack` (`server/weapon/grenadelauncher.qc`),
/// a mortar grenade: the rocket ammunition and a magazine round spent,
/// the recoil and sound, shot straight ahead (no true aim), raised by
/// `g_balance_grenadelauncher_primary_up`, then the grenade (bouncing
/// with `_primary_bounce`, else exploding on touch), its fuse, pushed
/// ahead with `_primary_premove`. Switched by
/// `sv_rust_weapon_grenadelauncher_attack`, with the secondary attack.
pub(super) const WEAPON_GRENADELAUNCHER_ATTACK: Rule = Rule {
    function: "weapon_grenadelauncher_attack",
    cvar: "sv_rust_weapon_grenadelauncher_attack",
    code: 0x447992b8bec40e96,
    parms: &[],
    returns: 0,
    fields: &["items", "ammo_rockets", "gl_ammoclip", "nextthink", "think", "use", "touch", "velocity"],
    globals: &[
        "self",
        "time",
        "v_forward",
        "v_up",
        "weapon_shotorg",
        "weapon_shotorg_visual",
        "weapon_shotdir",
        "g_balance_grenadelauncher_magazinecapacity",
        "g_balance_grenadelauncher_recoil",
        "g_balance_grenadelauncher_primary_ammo",
        "g_balance_grenadelauncher_primary_up",
        "g_balance_grenadelauncher_primary_bounce",
        "g_balance_grenadelauncher_primary_damage",
        "g_balance_grenadelauncher_primary_edgedamage",
        "g_balance_grenadelauncher_primary_radius",
        "g_balance_grenadelauncher_primary_force",
        "g_balance_grenadelauncher_primary_lifetime",
        "g_balance_grenadelauncher_primary_speed",
        "g_balance_grenadelauncher_primary_speed_up",
        "g_balance_grenadelauncher_primary_premove",
    ],
    calls: &[
        "weapon_setup_shotdir",
        "normalize",
        "particleeffectnum",
        "pointparticles",
        "projectile",
        "projectile_setup",
        "projectile_think2use",
        "weapon_grenadelauncher_explode",
        "weapon_grenadelauncher_touch1",
        "weapon_grenadelauncher_touch2",
        "weapon_setup_projectile_velocity",
        "projectile_premove",
    ],
    strings: &["weapons/grenade_fire.wav", "grenadelauncher_muzzleflash"],
    run: RuleRun::Acts(weapon_grenadelauncher_attack),
};

/// The grenade launcher's two attacks' globals and functions, in the
/// order both rules name them.
mod gl {
    pub const ITEMS: usize = 0;
    pub const AMMO_ROCKETS: usize = 1;
    pub const GL_AMMOCLIP: usize = 2;
    pub const NEXTTHINK: usize = 3;
    pub const THINK: usize = 4;
    pub const USE: usize = 5;
    pub const TOUCH: usize = 6;
    pub const VELOCITY: usize = 7;
    pub const G_SELF: usize = 0;
    pub const G_TIME: usize = 1;
    pub const G_V_FORWARD: usize = 2;
    pub const G_V_UP: usize = 3;
    pub const G_SHOTORG: usize = 4;
    pub const G_SHOTORG_VISUAL: usize = 5;
    pub const G_SHOTDIR: usize = 6;
    pub const G_MAGAZINE: usize = 7;
    pub const G_RECOIL: usize = 8;
    pub const G_AMMO: usize = 9;
    pub const F_SHOTDIR: usize = 0;
    pub const F_NORMALIZE: usize = 1;
    pub const F_EFFECTNUM: usize = 2;
    pub const F_POINTPARTICLES: usize = 3;
    pub const F_PROJECTILE: usize = 4;
    pub const F_SETUP: usize = 5;
    pub const F_THINK2USE: usize = 6;
    pub const F_EXPLODE: usize = 7;
    pub const S_FIRE: usize = 0;
    pub const S_MUZZLE: usize = 1;
    /// `ITEM_UNLIMITED_WEAPON_AMMO`, `PROJECTILE_GRENADE`,
    /// `PROJECTILE_GRENADE_BOUNCING`, `EFFECT_IMPACT_GRENADE`,
    /// `WEAPON_GRENADE_LAUNCHER`, `VM_MOVETYPE_TOSS`, `VM_MOVETYPE_BOUNCE`.
    pub const UNLIMITED_AMMO: i32 = 1;
    pub const PROJECTILE_GRENADE: f32 = 10.0;
    pub const PROJECTILE_GRENADE_BOUNCING: f32 = 11.0;
    pub const IMPACT_GRENADE: f32 = 4.0;
    pub const WEAPON_GRENADE_LAUNCHER: f32 = 4.0;
    pub const MOVETYPE_TOSS: f32 = 6.0;
    pub const MOVETYPE_BOUNCE: f32 = 10.0;
}

/// Both grenade attacks up to the grenade: the ammunition, the magazine,
/// the shot, straight ahead. Leaves `weapon_shotdir` set.
fn grenade_shot(env: &mut RuleEnv) -> anyhow::Result<()> {
    use gl::*;
    let me = env.global(G_SELF);
    if bitand(env.field_float(me, ITEMS)?, UNLIMITED_AMMO) == 0.0 {
        env.set_field_float(me, AMMO_ROCKETS, env.field_float(me, AMMO_ROCKETS)? - env.global_float(G_AMMO))?;
    }
    if Vm::truth(env.global(G_MAGAZINE)) {
        env.set_field_float(me, GL_AMMOCLIP, env.field_float(me, GL_AMMOCLIP)? - 1.0)?;
    }
    env.call(F_SHOTDIR, &[ent(me), vec3(env.global_vec(G_V_FORWARD)), [env.global(G_RECOIL), 0, 0], env.string(S_FIRE), arg(1.0)])?;
    // No true aim for grenades.
    env.set_global_vec(G_SHOTDIR, env.global_vec(G_V_FORWARD));
    Ok(())
}

/// The muzzle flash along `weapon_shotdir`.
fn grenade_muzzle(env: &mut RuleEnv) -> anyhow::Result<()> {
    use gl::*;
    let muzzle = env.call(F_EFFECTNUM, &[env.string(S_MUZZLE)])?;
    let dir = env.global_vec(G_SHOTDIR).map(|x| x * 1000.0);
    env.call(F_POINTPARTICLES, &[muzzle, vec3(env.global_vec(G_SHOTORG_VISUAL)), vec3(dir), arg(1.0)])?;
    Ok(())
}

/// `void(void)`, `self` the player.
fn weapon_grenadelauncher_attack(env: &mut RuleEnv, _: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    use gl::*;
    const G_UP: usize = 10;
    const G_BOUNCE: usize = 11;
    const G_DAMAGE: usize = 12;
    const G_LIFETIME: usize = 16;
    const G_SPEED: usize = 17;
    const G_SPEED_UP: usize = 18;
    const G_PREMOVE: usize = 19;
    const F_TOUCH1: usize = 8;
    const F_TOUCH2: usize = 9;
    const F_SETUP_VELOCITY: usize = 10;
    const F_PREMOVE: usize = 11;

    grenade_shot(env)?;
    if Vm::truth(env.global(G_UP)) {
        let (dir, up) = (env.global_vec(G_SHOTDIR), env.global_float(G_UP));
        // `'0 0 1' * up`, its products by 0 kept.
        let raised = [dir[0] + 0.0 * up, dir[1] + 0.0 * up, dir[2] + up];
        let dir = env.call(F_NORMALIZE, &[vec3(raised)])?;
        env.set_global_vec(G_SHOTDIR, dir.map(f32::from_bits));
    }
    grenade_muzzle(env)?;
    let bounce = Vm::truth(env.global(G_BOUNCE));
    let kind = if bounce { PROJECTILE_GRENADE_BOUNCING } else { PROJECTILE_GRENADE };
    let me = env.global(G_SELF);
    let gren = env.call(F_PROJECTILE, &[arg(1.0), arg(kind), arg(1.0), ent(me)])?[0];
    let movetype = if Vm::truth(env.global(G_BOUNCE)) { MOVETYPE_BOUNCE } else { MOVETYPE_TOSS };
    let g = |env: &RuleEnv, k: usize| [env.global(k), 0, 0];
    env.call(
        F_SETUP,
        &[
            ent(gren),
            vec3(env.global_vec(G_SHOTORG)),
            arg(IMPACT_GRENADE),
            arg(WEAPON_GRENADE_LAUNCHER),
            g(env, G_DAMAGE),
            g(env, G_DAMAGE + 1),
            g(env, G_DAMAGE + 2),
            g(env, G_DAMAGE + 3),
            arg(1.0),
            arg(movetype),
        ],
    )?;
    env.set_field_float(gren, NEXTTHINK, env.global_float(G_TIME) + env.global_float(G_LIFETIME))?;
    env.set_field(gren, THINK, env.function(F_THINK2USE))?;
    env.set_field(gren, USE, env.function(F_EXPLODE))?;
    let touch = if Vm::truth(env.global(G_BOUNCE)) { F_TOUCH2 } else { F_TOUCH1 };
    env.set_field(gren, TOUCH, env.function(touch))?;
    let (dir, up) = (env.global_vec(G_SHOTDIR), env.global_vec(G_V_UP));
    let (speed, speed_up) = (env.global_float(G_SPEED), env.global_float(G_SPEED_UP));
    env.set_field_vec(gren, VELOCITY, [0, 1, 2].map(|k| dir[k] * speed + up[k] * speed_up))?;
    env.call(F_SETUP_VELOCITY, &[ent(gren)])?;
    if Vm::truth(env.global(G_PREMOVE)) {
        env.call(F_PREMOVE, &[ent(gren), g(env, G_PREMOVE)])?;
    }
    Ok(Some([env.vm.globals[0]; 3]))
}

/// `weapon_grenadelauncher_attack2` (`server/weapon/grenadelauncher.qc`),
/// a mortar's secondary grenade: as the primary one, never
/// raised, always bouncing, and it can be shot (its health, then it
/// explodes). Switched by `sv_rust_weapon_grenadelauncher_attack`.
pub(super) const WEAPON_GRENADELAUNCHER_ATTACK2: Rule = Rule {
    function: "weapon_grenadelauncher_attack2",
    cvar: "sv_rust_weapon_grenadelauncher_attack",
    code: 0xf41243f98b7229c3,
    parms: &[],
    returns: 0,
    fields: &[
        "items",
        "ammo_rockets",
        "gl_ammoclip",
        "nextthink",
        "think",
        "use",
        "touch",
        "velocity",
        "takedamage",
        "health",
        "damageforcescale",
        "event_damage",
    ],
    globals: &[
        "self",
        "time",
        "v_forward",
        "v_up",
        "weapon_shotorg",
        "weapon_shotorg_visual",
        "weapon_shotdir",
        "g_balance_grenadelauncher_magazinecapacity",
        "g_balance_grenadelauncher_recoil",
        "g_balance_grenadelauncher_secondary_ammo",
        "g_balance_grenadelauncher_secondary_damage",
        "g_balance_grenadelauncher_secondary_edgedamage",
        "g_balance_grenadelauncher_secondary_radius",
        "g_balance_grenadelauncher_secondary_force",
        "g_balance_grenadelauncher_secondary_lifetime",
        "DAMAGE_YES",
        "g_balance_grenadelauncher_secondary_health",
        "g_balance_grenadelauncher_secondary_damageforcescale",
        "g_balance_grenadelauncher_secondary_speed",
        "g_balance_grenadelauncher_secondary_speed_up",
    ],
    calls: &[
        "weapon_setup_shotdir",
        "normalize",
        "particleeffectnum",
        "pointparticles",
        "projectile",
        "projectile_setup",
        "projectile_think2use",
        "weapon_grenadelauncher_explode",
        "weapon_grenadelauncher_touch2",
        "weapon_grenadelauncher_damage",
        "weapon_setup_projectile_velocity",
    ],
    strings: &["weapons/grenade_fire.wav", "grenadelauncher_muzzleflash"],
    run: RuleRun::Acts(weapon_grenadelauncher_attack2),
};

/// `void(void)`, `self` the player.
fn weapon_grenadelauncher_attack2(env: &mut RuleEnv, _: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    use gl::*;
    const TAKEDAMAGE: usize = 8;
    const HEALTH: usize = 9;
    const DAMAGEFORCESCALE: usize = 10;
    const EVENT_DAMAGE: usize = 11;
    const G_DAMAGE: usize = 10;
    const G_LIFETIME: usize = 14;
    const G_DAMAGE_YES: usize = 15;
    const G_HEALTH: usize = 16;
    const G_DAMAGEFORCESCALE: usize = 17;
    const G_SPEED: usize = 18;
    const G_SPEED_UP: usize = 19;
    const F_TOUCH2: usize = 8;
    const F_DAMAGE: usize = 9;
    const F_SETUP_VELOCITY: usize = 10;
    /// `HITTYPE_SECONDARY`.
    const HITTYPE_SECONDARY: i32 = 256;

    grenade_shot(env)?;
    grenade_muzzle(env)?;
    let me = env.global(G_SELF);
    let gren = env.call(F_PROJECTILE, &[arg(1.0), arg(PROJECTILE_GRENADE_BOUNCING), arg(1.0), ent(me)])?[0];
    let g = |env: &RuleEnv, k: usize| [env.global(k), 0, 0];
    env.call(
        F_SETUP,
        &[
            ent(gren),
            vec3(env.global_vec(G_SHOTORG)),
            arg(IMPACT_GRENADE),
            arg(bitor(WEAPON_GRENADE_LAUNCHER, HITTYPE_SECONDARY)),
            g(env, G_DAMAGE),
            g(env, G_DAMAGE + 1),
            g(env, G_DAMAGE + 2),
            g(env, G_DAMAGE + 3),
            arg(1.0),
            arg(MOVETYPE_BOUNCE),
        ],
    )?;
    env.set_field_float(gren, NEXTTHINK, env.global_float(G_TIME) + env.global_float(G_LIFETIME))?;
    env.set_field(gren, THINK, env.function(F_THINK2USE))?;
    env.set_field(gren, USE, env.function(F_EXPLODE))?;
    env.set_field(gren, TOUCH, env.function(F_TOUCH2))?;
    env.set_field(gren, TAKEDAMAGE, env.global(G_DAMAGE_YES))?;
    env.set_field(gren, HEALTH, env.global(G_HEALTH))?;
    env.set_field(gren, DAMAGEFORCESCALE, env.global(G_DAMAGEFORCESCALE))?;
    env.set_field(gren, EVENT_DAMAGE, env.function(F_DAMAGE))?;
    let (dir, up) = (env.global_vec(G_SHOTDIR), env.global_vec(G_V_UP));
    let (speed, speed_up) = (env.global_float(G_SPEED), env.global_float(G_SPEED_UP));
    env.set_field_vec(gren, VELOCITY, [0, 1, 2].map(|k| dir[k] * speed + up[k] * speed_up))?;
    env.call(F_SETUP_VELOCITY, &[ent(gren)])?;
    Ok(Some([env.vm.globals[0]; 3]))
}

/// `projectile_think2use` (`server/projectile.qc`), a projectile's fuse:
/// its `use` called with no `other` nor `activator` (both put back
/// after). Switched by `sv_rust_weapon_grenadelauncher_attack`.
pub(super) const PROJECTILE_THINK2USE: Rule = Rule {
    function: "projectile_think2use",
    cvar: "sv_rust_weapon_grenadelauncher_attack",
    code: 0x642a19c681c88eba,
    parms: &[],
    returns: 0,
    fields: &["use"],
    globals: &["self", "other", "activator", "world"],
    calls: &[],
    strings: &[],
    run: RuleRun::Acts(projectile_think2use),
};

/// `void(void)`, `self` the projectile.
fn projectile_think2use(env: &mut RuleEnv, _: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    const USE: usize = 0;
    const G_SELF: usize = 0;
    const G_OTHER: usize = 1;
    const G_ACTIVATOR: usize = 2;
    const G_WORLD: usize = 3;
    let (other, activator) = (env.global(G_OTHER), env.global(G_ACTIVATOR));
    env.set_global(G_ACTIVATOR, env.global(G_WORLD));
    env.set_global(G_OTHER, env.global(G_WORLD));
    let use_ = env.field(env.global(G_SELF), USE)?;
    env.call_function(use_ as usize, &[])?;
    env.set_global(G_OTHER, other);
    env.set_global(G_ACTIVATOR, activator);
    Ok(Some([env.vm.globals[0]; 3]))
}

/// `weapon_grenadelauncher_touch1` (`server/weapon/grenadelauncher.qc`),
/// a mortar grenade touching something: `PROJECTILE_TOUCH`, then
/// `weapon_grenadelauncher_explode`. Switched by
/// `sv_rust_weapon_grenadelauncher_touch`, with the other touch, the
/// explosion and the damage.
pub(super) const WEAPON_GRENADELAUNCHER_TOUCH1: Rule = Rule {
    function: "weapon_grenadelauncher_touch1",
    cvar: "sv_rust_weapon_grenadelauncher_touch",
    code: 0x22aca4b24ea4ee35,
    calls: &[
        "plugin_chain_projectile_touch_handle",
        "setorigin",
        "projectile_no_impact_check",
        "stdproc_remove",
        "projectile_update_next_frame",
        "weapon_grenadelauncher_explode",
    ],
    ..PROJECTILE_TOUCH_EXPLODE
};

/// `weapon_grenadelauncher_touch2` (`server/weapon/grenadelauncher.qc`),
/// a bouncing grenade touching something: `PROJECTILE_TOUCH`, then it
/// explodes on what can be aimed at (or anything hurt with
/// `g_balance_grenadelauncher_secondary_trigger_type`), else bounces: one
/// of six sounds, its fuse shortened to
/// `_secondary_bounce_lifetime`, a bounce for its death type. Switched by
/// `sv_rust_weapon_grenadelauncher_touch`.
pub(super) const WEAPON_GRENADELAUNCHER_TOUCH2: Rule = Rule {
    function: "weapon_grenadelauncher_touch2",
    cvar: "sv_rust_weapon_grenadelauncher_touch",
    code: 0x1b63ae50eccdaf14,
    parms: &[],
    returns: 0,
    fields: &["owner", "clipgroup", "lastpushtime", "velocity", "origin", "solid", "takedamage", "nextthink", "projectiledeathtype"],
    globals: &[
        "self",
        "other",
        "time",
        "trace_plane_normal",
        "trace_ent",
        "DAMAGE_AIM",
        "DAMAGE_YES",
        "g_balance_grenadelauncher_secondary_trigger_type",
        "g_balance_grenadelauncher_secondary_bounce_lifetime",
    ],
    calls: &[
        "plugin_chain_projectile_touch_handle",
        "setorigin",
        "projectile_no_impact_check",
        "stdproc_remove",
        "projectile_update_next_frame",
        "projectile_explode",
        "random",
        "sound_spam",
        "min",
    ],
    strings: &[
        "weapons/grenade_bounce1.wav",
        "weapons/grenade_bounce2.wav",
        "weapons/grenade_bounce3.wav",
        "weapons/grenade_bounce4.wav",
        "weapons/grenade_bounce5.wav",
        "weapons/grenade_bounce6.wav",
    ],
    run: RuleRun::Acts(weapon_grenadelauncher_touch2),
};

/// `void(void)`, `self` the grenade, `other` what it touched.
fn weapon_grenadelauncher_touch2(env: &mut RuleEnv, _: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    const TAKEDAMAGE: usize = 6;
    const NEXTTHINK: usize = 7;
    const DEATHTYPE: usize = 8;
    const G_SELF: usize = 0;
    const G_OTHER: usize = 1;
    const G_TIME: usize = 2;
    const G_DAMAGE_AIM: usize = 5;
    const G_DAMAGE_YES: usize = 6;
    const G_TRIGGER_TYPE: usize = 7;
    const G_BOUNCE_LIFETIME: usize = 8;
    const F_EXPLODE: usize = 5;
    const F_RANDOM: usize = 6;
    const F_SOUND_SPAM: usize = 7;
    const F_MIN: usize = 8;
    /// `CHAN_PROJECTILE`, `VOL_BASE`, `ATTN_NORM`, `HITTYPE_BOUNCE`.
    const CHAN_PROJECTILE: f32 = 4.0;
    const VOL_BASE: f32 = 0.7;
    const ATTN_NORM: f32 = 0.5;
    const HITTYPE_BOUNCE: i32 = 1024;

    if !projectile_touch(env)? {
        return Ok(Some([env.vm.globals[0]; 3]));
    }
    let other = env.global(G_OTHER);
    let explode = Vm::truth(other) && {
        let takedamage = env.field_float(other, TAKEDAMAGE)?;
        takedamage == env.global_float(G_DAMAGE_AIM) || (takedamage == env.global_float(G_DAMAGE_YES) && Vm::truth(env.global(G_TRIGGER_TYPE)))
    };
    if explode {
        env.call(F_EXPLODE, &[])?;
        return Ok(Some([env.vm.globals[0]; 3]));
    }
    let r = f32::from_bits(env.call(F_RANDOM, &[])?[0]) * 6.0;
    // Below 1 the first sound, … from 5 on the sixth.
    let sample = [1.0, 2.0, 3.0, 4.0, 5.0].iter().position(|&k| r < k).unwrap_or(5);
    let me = env.global(G_SELF);
    env.call(F_SOUND_SPAM, &[ent(me), arg(CHAN_PROJECTILE), env.string(sample), arg(VOL_BASE), arg(ATTN_NORM)])?;
    if Vm::truth(env.global(G_BOUNCE_LIFETIME)) {
        let me = env.global(G_SELF);
        let soon = env.global_float(G_TIME) + env.global_float(G_BOUNCE_LIFETIME);
        let next = env.call(F_MIN, &[arg(soon), [env.field(me, NEXTTHINK)?, 0, 0]])?;
        env.set_field(me, NEXTTHINK, next[0])?;
    }
    let me = env.global(G_SELF);
    env.set_field_float(me, DEATHTYPE, bitor(env.field_float(me, DEATHTYPE)?, HITTYPE_BOUNCE))?;
    Ok(Some([env.vm.globals[0]; 3]))
}

/// `weapon_grenadelauncher_explode` (`server/weapon/grenadelauncher.qc`),
/// a grenade exploding: "AirShot" announced to its owner when it hits an
/// enemy player alive in the air, then the blast. Switched by
/// `sv_rust_weapon_grenadelauncher_touch`.
pub(super) const WEAPON_GRENADELAUNCHER_EXPLODE: Rule = Rule {
    function: "weapon_grenadelauncher_explode",
    cvar: "sv_rust_weapon_grenadelauncher_touch",
    code: 0xfeff020fba998ad0,
    parms: &[],
    returns: 0,
    fields: &["takedamage", "classname", "owner", "deadflag"],
    globals: &["self", "other", "DAMAGE_AIM", "DEAD_NO"],
    calls: &["team_is_different_teams", "physics_is_flying", "announce", "projectile_explode"],
    strings: &["player", "announcer/male/airshot.wav", "^5Air^3Shot"],
    run: RuleRun::Acts(weapon_grenadelauncher_explode),
};

/// `void(void)`, `self` the grenade, `other` what it hit.
fn weapon_grenadelauncher_explode(env: &mut RuleEnv, _: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    const TAKEDAMAGE: usize = 0;
    const CLASSNAME: usize = 1;
    const OWNER: usize = 2;
    const DEADFLAG: usize = 3;
    const G_SELF: usize = 0;
    const G_OTHER: usize = 1;
    const G_DAMAGE_AIM: usize = 2;
    const G_DEAD_NO: usize = 3;
    const F_DIFFERENT_TEAMS: usize = 0;
    const F_FLYING: usize = 1;
    const F_ANNOUNCE: usize = 2;
    const F_EXPLODE: usize = 3;
    const S_PLAYER: usize = 0;
    const S_AIRSHOT: usize = 1;
    const S_AIRSHOT_TEXT: usize = 2;

    let other = env.global(G_OTHER);
    if env.field_float(other, TAKEDAMAGE)? == env.global_float(G_DAMAGE_AIM) {
        let classname = env.field(other, CLASSNAME)? as i32;
        let player = env.string(S_PLAYER)[0] as i32;
        if env.vm.string(classname) == env.vm.string(player) {
            let owner = env.field(env.global(G_SELF), OWNER)?;
            if Vm::truth(env.call(F_DIFFERENT_TEAMS, &[ent(owner), ent(env.global(G_OTHER))])?[0])
                && env.field_float(env.global(G_OTHER), DEADFLAG)? == env.global_float(G_DEAD_NO)
                && Vm::truth(env.call(F_FLYING, &[ent(env.global(G_OTHER))])?[0])
            {
                let owner = env.field(env.global(G_SELF), OWNER)?;
                env.call(F_ANNOUNCE, &[ent(owner), env.string(S_AIRSHOT), env.string(S_AIRSHOT_TEXT)])?;
            }
        }
    }
    env.call(F_EXPLODE, &[])?;
    Ok(Some([env.vm.globals[0]; 3]))
}

/// `weapon_grenadelauncher_damage` (`server/weapon/grenadelauncher.qc`),
/// a secondary grenade shot at: its health lowered, and once none is left
/// it explodes (`damage_prepare_explosion` with its `think`, the
/// attacker's). Switched by `sv_rust_weapon_grenadelauncher_touch`.
pub(super) const WEAPON_GRENADELAUNCHER_DAMAGE: Rule = Rule {
    function: "weapon_grenadelauncher_damage",
    cvar: "sv_rust_weapon_grenadelauncher_touch",
    code: 0xd274ab593e7f127c,
    parms: &[1, 1, 1, 1, 3, 3],
    returns: 0,
    fields: &["health", "think"],
    globals: &["self"],
    calls: &["damage_prepare_explosion"],
    strings: &[],
    run: RuleRun::Acts(weapon_grenadelauncher_damage),
};

/// `void(entity inflictor, entity attacker, float _damage, float
/// deathtype, vector hitloc, vector force)`, `self` the grenade.
fn weapon_grenadelauncher_damage(env: &mut RuleEnv, args: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    const HEALTH: usize = 0;
    const THINK: usize = 1;
    const G_SELF: usize = 0;
    const F_PREPARE: usize = 0;
    let me = env.global(G_SELF);
    if env.field_float(me, HEALTH)? <= 0.0 {
        return Ok(Some([env.vm.globals[0]; 3]));
    }
    env.set_field_float(me, HEALTH, env.field_float(me, HEALTH)? - f32::from_bits(args[2][0]))?;
    if env.field_float(me, HEALTH)? <= 0.0 {
        env.call(F_PREPARE, &[args[1], [env.field(me, THINK)?, 0, 0]])?;
    }
    Ok(Some([env.vm.globals[0]; 3]))
}

/// `weapon_electro_attack` (`server/weapon/electro.qc`), an electro
/// beam bolt: the cells spent, the recoil and sound, the muzzle flash,
/// then the bolt (`plasma_prim`, exploding on touch or at the end of its
/// life). Switched by `sv_rust_weapon_electro_attack`, with the
/// secondary attack.
pub(super) const WEAPON_ELECTRO_ATTACK: Rule = Rule {
    function: "weapon_electro_attack",
    cvar: "sv_rust_weapon_electro_attack",
    code: 0x3c17ed44242b50f5,
    parms: &[],
    returns: 0,
    fields: &["items", "ammo_cells", "classname", "use", "think", "nextthink", "velocity", "touch"],
    globals: &[
        "self",
        "time",
        "v_forward",
        "v_up",
        "weapon_shotorg",
        "weapon_shotorg_visual",
        "weapon_shotdir",
        "g_balance_electro_primary_ammo",
        "g_balance_electro_primary_recoil",
        "g_balance_electro_primary_damage",
        "g_balance_electro_primary_edgedamage",
        "g_balance_electro_primary_radius",
        "g_balance_electro_primary_force",
        "g_balance_electro_primary_lifetime",
        "g_balance_electro_primary_speed",
    ],
    calls: &[
        "weapon_setup_shotdir",
        "particleeffectnum",
        "pointparticles",
        "projectile",
        "projectile_setup",
        "weapon_electro_explode",
        "projectile_think2use",
        "weapon_setup_projectile_velocity",
        "weapon_electro_touch_explode",
    ],
    strings: &["weapons/electro_fire.wav", "electro_muzzleflash", "plasma_prim"],
    run: RuleRun::Acts(weapon_electro_attack),
};

/// The electro's two attacks' fields, globals, functions and strings, in
/// the order both rules name them first.
mod electro {
    pub const ITEMS: usize = 0;
    pub const AMMO_CELLS: usize = 1;
    pub const CLASSNAME: usize = 2;
    pub const USE: usize = 3;
    pub const THINK: usize = 4;
    pub const NEXTTHINK: usize = 5;
    pub const VELOCITY: usize = 6;
    pub const TOUCH: usize = 7;
    pub const G_SELF: usize = 0;
    pub const G_TIME: usize = 1;
    pub const G_V_FORWARD: usize = 2;
    pub const G_V_UP: usize = 3;
    pub const G_SHOTORG: usize = 4;
    pub const G_SHOTORG_VISUAL: usize = 5;
    pub const G_SHOTDIR: usize = 6;
    /// Then `_recoil`, `_damage`, `_edgedamage`, `_radius`, `_force`,
    /// `_lifetime`, `_speed`.
    pub const G_AMMO: usize = 7;
    pub const F_SHOTDIR: usize = 0;
    pub const F_EFFECTNUM: usize = 1;
    pub const F_POINTPARTICLES: usize = 2;
    pub const F_PROJECTILE: usize = 3;
    pub const F_SETUP: usize = 4;
    pub const F_EXPLODE: usize = 5;
    pub const F_THINK2USE: usize = 6;
    pub const F_SETUP_VELOCITY: usize = 7;
    pub const F_TOUCH: usize = 8;
    pub const S_FIRE: usize = 0;
    pub const S_MUZZLE: usize = 1;
    pub const S_CLASSNAME: usize = 2;
    /// `ITEM_UNLIMITED_WEAPON_AMMO`, `WEAPON_ELECTRO`.
    pub const UNLIMITED_AMMO: i32 = 1;
    pub const WEAPON_ELECTRO: f32 = 5.0;
}

/// Both electro attacks: the cells, the shot (straight ahead with
/// `forward`), the muzzle flash and the bolt (`kind`, `cull`), set up
/// with `impact`, `deathtype`, `bounce`, `movetype`. Returns the bolt,
/// its class, use, think and fuse set.
#[allow(clippy::too_many_arguments)]
fn electro_shot(env: &mut RuleEnv, forward: bool, kind: f32, cull: f32, impact: f32, deathtype: f32, bounce: f32, movetype: f32) -> anyhow::Result<u32> {
    use electro::*;
    let g = |env: &RuleEnv, k: usize| [env.global(k), 0, 0];
    let me = env.global(G_SELF);
    if bitand(env.field_float(me, ITEMS)?, UNLIMITED_AMMO) == 0.0 {
        env.set_field_float(me, AMMO_CELLS, env.field_float(me, AMMO_CELLS)? - env.global_float(G_AMMO))?;
    }
    env.call(F_SHOTDIR, &[ent(me), vec3(env.global_vec(G_V_FORWARD)), g(env, G_AMMO + 1), env.string(S_FIRE), arg(1.0)])?;
    if forward {
        // No true aim, as for grenades.
        env.set_global_vec(G_SHOTDIR, env.global_vec(G_V_FORWARD));
    }
    let muzzle = env.call(F_EFFECTNUM, &[env.string(S_MUZZLE)])?;
    let dir = env.global_vec(G_SHOTDIR).map(|x| x * 1000.0);
    env.call(F_POINTPARTICLES, &[muzzle, vec3(env.global_vec(G_SHOTORG_VISUAL)), vec3(dir), arg(1.0)])?;
    let me = env.global(G_SELF);
    let proj = env.call(F_PROJECTILE, &[arg(1.0), arg(kind), arg(cull), ent(me)])?[0];
    env.call(
        F_SETUP,
        &[
            ent(proj),
            vec3(env.global_vec(G_SHOTORG)),
            arg(impact),
            arg(deathtype),
            g(env, G_AMMO + 2),
            g(env, G_AMMO + 3),
            g(env, G_AMMO + 4),
            g(env, G_AMMO + 5),
            arg(bounce),
            arg(movetype),
        ],
    )?;
    env.set_field(proj, CLASSNAME, env.string(S_CLASSNAME)[0])?;
    env.set_field(proj, USE, env.function(F_EXPLODE))?;
    env.set_field(proj, THINK, env.function(F_THINK2USE))?;
    env.set_field_float(proj, NEXTTHINK, env.global_float(G_TIME) + env.global_float(G_AMMO + 6))?;
    Ok(proj)
}

/// `void(void)`, `self` the player.
fn weapon_electro_attack(env: &mut RuleEnv, _: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    use electro::*;
    /// `PROJECTILE_ELECTRO_BEAM`, `EFFECT_IMPACT_PLASMA`, `VM_MOVETYPE_FLY`.
    const PROJECTILE_ELECTRO_BEAM: f32 = 7.0;
    const IMPACT_PLASMA: f32 = 7.0;
    const MOVETYPE_FLY: f32 = 5.0;
    let proj = electro_shot(env, false, PROJECTILE_ELECTRO_BEAM, 1.0, IMPACT_PLASMA, WEAPON_ELECTRO, 0.0, MOVETYPE_FLY)?;
    let speed = env.global_float(G_AMMO + 7);
    env.set_field_vec(proj, VELOCITY, env.global_vec(G_SHOTDIR).map(|x| x * speed))?;
    env.call(F_SETUP_VELOCITY, &[ent(proj)])?;
    env.set_field(proj, TOUCH, env.function(F_TOUCH))?;
    Ok(Some([env.vm.globals[0]; 3]))
}

/// `weapon_electro_attack2` (`server/weapon/electro.qc`), an electro
/// ball: the cells spent, shot straight ahead (no true aim), spread at
/// random, bouncing (`plasma`, for combos), and it can be shot. Switched
/// by `sv_rust_weapon_electro_attack`.
pub(super) const WEAPON_ELECTRO_ATTACK2: Rule = Rule {
    function: "weapon_electro_attack2",
    cvar: "sv_rust_weapon_electro_attack",
    code: 0xf7b1251187488626,
    parms: &[],
    returns: 0,
    fields: &["items", "ammo_cells", "classname", "use", "think", "nextthink", "velocity", "touch", "takedamage", "damageforcescale", "health", "event_damage"],
    globals: &[
        "self",
        "time",
        "v_forward",
        "v_up",
        "weapon_shotorg",
        "weapon_shotorg_visual",
        "weapon_shotdir",
        "g_balance_electro_secondary_ammo",
        "g_balance_electro_secondary_recoil",
        "g_balance_electro_secondary_damage",
        "g_balance_electro_secondary_edgedamage",
        "g_balance_electro_secondary_radius",
        "g_balance_electro_secondary_force",
        "g_balance_electro_secondary_lifetime",
        "g_balance_electro_secondary_speed",
        "g_balance_electro_secondary_spread",
        "g_balance_electro_secondary_speed_up",
        "DAMAGE_YES",
        "g_balance_electro_secondary_damageforcescale",
        "g_balance_electro_secondary_health",
    ],
    calls: &[
        "weapon_setup_shotdir",
        "particleeffectnum",
        "pointparticles",
        "projectile",
        "projectile_setup",
        "weapon_electro_explode",
        "projectile_think2use",
        "weapon_setup_projectile_velocity",
        "weapon_electro_touch",
        "randomvec",
        "weapon_electro_damage",
    ],
    strings: &["weapons/electro_fire2.wav", "electro_muzzleflash", "plasma"],
    run: RuleRun::Acts(weapon_electro_attack2),
};

/// `void(void)`, `self` the player. The velocity is computed part by part
/// in the program's order: `(shotdir + randomvec() * spread) * speed +
/// v_up * speed_up`.
fn weapon_electro_attack2(env: &mut RuleEnv, _: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    use electro::*;
    const TAKEDAMAGE: usize = 8;
    const DAMAGEFORCESCALE: usize = 9;
    const HEALTH: usize = 10;
    const EVENT_DAMAGE: usize = 11;
    const G_SPREAD: usize = 15;
    const G_SPEED_UP: usize = 16;
    const G_DAMAGE_YES: usize = 17;
    const G_DAMAGEFORCESCALE: usize = 18;
    const G_HEALTH: usize = 19;
    const F_RANDOMVEC: usize = 9;
    const F_DAMAGE: usize = 10;
    /// `PROJECTILE_ELECTRO`, `EFFECT_IMPACT_PLASMA_BALL`,
    /// `HITTYPE_SECONDARY`, `VM_MOVETYPE_BOUNCE`.
    const PROJECTILE_ELECTRO: f32 = 6.0;
    const IMPACT_PLASMA_BALL: f32 = 9.0;
    const HITTYPE_SECONDARY: i32 = 256;
    const MOVETYPE_BOUNCE: f32 = 10.0;
    let deathtype = bitor(WEAPON_ELECTRO, HITTYPE_SECONDARY);
    // No culling: it has a sound.
    let proj = electro_shot(env, true, PROJECTILE_ELECTRO, 0.0, IMPACT_PLASMA_BALL, deathtype, 1.0, MOVETYPE_BOUNCE)?;
    let random = env.call(F_RANDOMVEC, &[])?.map(f32::from_bits);
    let spread = env.global_float(G_SPREAD);
    let dir = env.global_vec(G_SHOTDIR);
    let speed = env.global_float(G_AMMO + 7);
    let (up, speed_up) = (env.global_vec(G_V_UP), env.global_float(G_SPEED_UP));
    env.set_field_vec(proj, VELOCITY, [0, 1, 2].map(|k| (dir[k] + random[k] * spread) * speed + up[k] * speed_up))?;
    env.call(F_SETUP_VELOCITY, &[ent(proj)])?;
    env.set_field(proj, TOUCH, env.function(F_TOUCH))?;
    env.set_field(proj, TAKEDAMAGE, env.global(G_DAMAGE_YES))?;
    env.set_field(proj, DAMAGEFORCESCALE, env.global(G_DAMAGEFORCESCALE))?;
    env.set_field(proj, HEALTH, env.global(G_HEALTH))?;
    env.set_field(proj, EVENT_DAMAGE, env.function(F_DAMAGE))?;
    Ok(Some([env.vm.globals[0]; 3]))
}

/// `weapon_electro_combo_prepare` (`server/weapon/electro.qc`), an
/// electro ball made a combo: owned by who set it off, no longer hurt, a
/// `plasma_chain` exploding after `_delay` seconds with the combo's
/// damage. Switched by `sv_rust_weapon_electro_combo`, with the other
/// combo, explosion, touch and damage functions.
pub(super) const WEAPON_ELECTRO_COMBO_PREPARE: Rule = Rule {
    function: "weapon_electro_combo_prepare",
    cvar: "sv_rust_weapon_electro_combo",
    code: 0x203f9a81705692e4,
    parms: &[1, 1, 1],
    returns: 0,
    fields: &["realowner", "owner", "takedamage", "classname", "think", "dmg", "dmg_edge", "dmg_force", "dmg_radius", "species", "projectiledeathtype", "nextthink"],
    globals: &[
        "time",
        "DAMAGE_NO",
        "g_balance_electro_combo_damage",
        "g_balance_electro_combo_edgedamage",
        "g_balance_electro_combo_force",
        "g_balance_electro_combo_radius",
    ],
    calls: &["weapon_electro_explode_combo"],
    strings: &["plasma_chain"],
    run: RuleRun::Acts(weapon_electro_combo_prepare),
};

/// `void(entity e, entity own, float _delay)`.
fn weapon_electro_combo_prepare(env: &mut RuleEnv, args: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    const REALOWNER: usize = 0;
    const OWNER: usize = 1;
    const TAKEDAMAGE: usize = 2;
    const CLASSNAME: usize = 3;
    const THINK: usize = 4;
    const DMG: usize = 5;
    const SPECIES: usize = 9;
    const DEATHTYPE: usize = 10;
    const NEXTTHINK: usize = 11;
    const G_TIME: usize = 0;
    const G_DAMAGE_NO: usize = 1;
    const G_DAMAGE: usize = 2;
    const F_EXPLODE_COMBO: usize = 0;
    const S_CHAIN: usize = 0;
    /// `EFFECT_IMPACT_PLASMA_COMBO`, `WEAPON_ELECTRO`, `HITTYPE_BOUNCE`.
    const IMPACT_PLASMA_COMBO: f32 = 8.0;
    const WEAPON_ELECTRO: f32 = 5.0;
    const HITTYPE_BOUNCE: i32 = 1024;
    let (e, own) = (args[0][0], args[1][0]);
    env.set_field(e, OWNER, own)?;
    env.set_field(e, REALOWNER, own)?;
    env.set_field(e, TAKEDAMAGE, env.global(G_DAMAGE_NO))?;
    env.set_field(e, CLASSNAME, env.string(S_CHAIN)[0])?;
    env.set_field(e, THINK, env.function(F_EXPLODE_COMBO))?;
    // `dmg`, `dmg_edge`, `dmg_force`, `dmg_radius` from the combo's
    // damage, edge damage, force, radius.
    for k in 0..4 {
        env.set_field(e, DMG + k, env.global(G_DAMAGE + k))?;
    }
    env.set_field_float(e, SPECIES, IMPACT_PLASMA_COMBO)?;
    env.set_field_float(e, DEATHTYPE, bitor(WEAPON_ELECTRO, HITTYPE_BOUNCE))?;
    env.set_field_float(e, NEXTTHINK, env.global_float(G_TIME) + f32::from_bits(args[2][0]))?;
    Ok(Some([env.vm.globals[0]; 3]))
}

/// `weapon_electro_trigger_combo` (`server/weapon/electro.qc`), the
/// electro balls (`plasma`) within `rad` of `org`, in sight of it, made
/// combos owned by `own`, each exploding as late as it is far
/// (`g_balance_electro_combo_speed`). Switched by
/// `sv_rust_weapon_electro_combo`.
pub(super) const WEAPON_ELECTRO_TRIGGER_COMBO: Rule = Rule {
    function: "weapon_electro_trigger_combo",
    cvar: "sv_rust_weapon_electro_combo",
    code: 0xbe0248de32b1df12,
    parms: &[3, 1, 1],
    returns: 0,
    fields: &["classname", "origin", "chain"],
    globals: &["trace_fraction", "trace_ent", "g_balance_electro_combo_speed"],
    calls: &["findradius", "vm_traceline", "vlen", "weapon_electro_combo_prepare"],
    strings: &["plasma"],
    run: RuleRun::Acts(weapon_electro_trigger_combo),
};

/// `void(vector org, float rad, entity own)`.
fn weapon_electro_trigger_combo(env: &mut RuleEnv, args: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    const CLASSNAME: usize = 0;
    const ORIGIN: usize = 1;
    const CHAIN: usize = 2;
    const G_FRACTION: usize = 0;
    const G_TRACE_ENT: usize = 1;
    const G_SPEED: usize = 2;
    const F_FINDRADIUS: usize = 0;
    const F_TRACELINE: usize = 1;
    const F_VLEN: usize = 2;
    const F_PREPARE: usize = 3;
    const S_PLASMA: usize = 0;
    /// `TRACE_MOVE_NORMAL`.
    const MOVE_NORMAL: f32 = 0.0;
    let org = args[0].map(f32::from_bits);
    let own = args[2][0];
    let mut e = env.call(F_FINDRADIUS, &[vec3(org), args[1]])?[0];
    while Vm::truth(e) {
        let plasma = env.string(S_PLASMA)[0] as i32;
        if env.vm.string(env.field(e, CLASSNAME)? as i32) == env.vm.string(plasma) {
            // In sight of the combo ball.
            env.call(F_TRACELINE, &[vec3(org), vec3(env.field_vec(e, ORIGIN)?), arg(MOVE_NORMAL), ent(e)])?;
            if env.global_float(G_FRACTION) == 1.0 || env.global(G_TRACE_ENT) == e {
                let origin = env.field_vec(e, ORIGIN)?;
                let far = f32::from_bits(env.call(F_VLEN, &[vec3([0, 1, 2].map(|k| origin[k] - org[k]))])?[0]);
                env.call(F_PREPARE, &[ent(e), ent(own), arg(qdiv(far, env.global_float(G_SPEED)))])?;
            }
        }
        e = env.field(e, CHAIN)?;
    }
    Ok(Some([env.vm.globals[0]; 3]))
}

/// `weapon_electro_explode` (`server/weapon/electro.qc`), an electro
/// bolt or ball exploding: "AirShot" announced to its owner when it hits
/// an enemy player alive in the air, a bolt sets off the balls near
/// (`g_balance_electro_primary_comboradius`), then the blast. Switched by
/// `sv_rust_weapon_electro_combo`.
pub(super) const WEAPON_ELECTRO_EXPLODE: Rule = Rule {
    function: "weapon_electro_explode",
    cvar: "sv_rust_weapon_electro_combo",
    code: 0xf11444c815be8cf9,
    parms: &[],
    returns: 0,
    fields: &["takedamage", "classname", "owner", "deadflag", "projectiledeathtype", "origin"],
    globals: &["self", "other", "DAMAGE_AIM", "DEAD_NO", "g_balance_electro_primary_comboradius"],
    calls: &["team_is_different_teams", "physics_is_flying", "announce", "projectile_explode", "weapon_electro_trigger_combo"],
    strings: &["player", "announcer/male/electrobitch.wav", "^5Air^5Shot"],
    run: RuleRun::Acts(weapon_electro_explode),
};

/// `void(void)`, `self` the bolt or ball, `other` what it hit.
fn weapon_electro_explode(env: &mut RuleEnv, _: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    const TAKEDAMAGE: usize = 0;
    const CLASSNAME: usize = 1;
    const OWNER: usize = 2;
    const DEADFLAG: usize = 3;
    const DEATHTYPE: usize = 4;
    const ORIGIN: usize = 5;
    const G_SELF: usize = 0;
    const G_OTHER: usize = 1;
    const G_DAMAGE_AIM: usize = 2;
    const G_DEAD_NO: usize = 3;
    const G_COMBORADIUS: usize = 4;
    const F_DIFFERENT_TEAMS: usize = 0;
    const F_FLYING: usize = 1;
    const F_ANNOUNCE: usize = 2;
    const F_EXPLODE: usize = 3;
    const F_TRIGGER_COMBO: usize = 4;
    const S_PLAYER: usize = 0;
    const S_AIRSHOT: usize = 1;
    const S_AIRSHOT_TEXT: usize = 2;
    /// `HITTYPE_SECONDARY`.
    const HITTYPE_SECONDARY: i32 = 256;

    let other = env.global(G_OTHER);
    if env.field_float(other, TAKEDAMAGE)? == env.global_float(G_DAMAGE_AIM) {
        let classname = env.field(other, CLASSNAME)? as i32;
        let player = env.string(S_PLAYER)[0] as i32;
        if env.vm.string(classname) == env.vm.string(player) {
            let owner = env.field(env.global(G_SELF), OWNER)?;
            if Vm::truth(env.call(F_DIFFERENT_TEAMS, &[ent(owner), ent(env.global(G_OTHER))])?[0])
                && env.field_float(env.global(G_OTHER), DEADFLAG)? == env.global_float(G_DEAD_NO)
                && Vm::truth(env.call(F_FLYING, &[ent(env.global(G_OTHER))])?[0])
            {
                let owner = env.field(env.global(G_SELF), OWNER)?;
                env.call(F_ANNOUNCE, &[ent(owner), env.string(S_AIRSHOT), env.string(S_AIRSHOT_TEXT)])?;
            }
        }
    }
    let me = env.global(G_SELF);
    if bitand(env.field_float(me, DEATHTYPE)?, HITTYPE_SECONDARY) == 0.0 {
        let args = [vec3(env.field_vec(me, ORIGIN)?), [env.global(G_COMBORADIUS), 0, 0], ent(env.field(me, OWNER)?)];
        env.call(F_TRIGGER_COMBO, &args)?;
    }
    env.call(F_EXPLODE, &[])?;
    Ok(Some([env.vm.globals[0]; 3]))
}

/// `weapon_electro_explode_combo` (`server/weapon/electro.qc`), a combo
/// exploding: it sets off the balls near
/// (`g_balance_electro_combo_comboradius`), then its blast. Switched by
/// `sv_rust_weapon_electro_combo`.
pub(super) const WEAPON_ELECTRO_EXPLODE_COMBO: Rule = Rule {
    function: "weapon_electro_explode_combo",
    cvar: "sv_rust_weapon_electro_combo",
    code: 0x376b6a4a5fc2d095,
    parms: &[],
    returns: 0,
    fields: &["origin", "owner"],
    globals: &["self", "g_balance_electro_combo_comboradius"],
    calls: &["weapon_electro_trigger_combo", "projectile_explode"],
    strings: &[],
    run: RuleRun::Acts(weapon_electro_explode_combo),
};

/// `void(void)`, `self` the combo.
fn weapon_electro_explode_combo(env: &mut RuleEnv, _: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    const ORIGIN: usize = 0;
    const OWNER: usize = 1;
    const G_SELF: usize = 0;
    const G_COMBORADIUS: usize = 1;
    const F_TRIGGER_COMBO: usize = 0;
    const F_EXPLODE: usize = 1;
    let me = env.global(G_SELF);
    let args = [vec3(env.field_vec(me, ORIGIN)?), [env.global(G_COMBORADIUS), 0, 0], ent(env.field(me, OWNER)?)];
    env.call(F_TRIGGER_COMBO, &args)?;
    env.call(F_EXPLODE, &[])?;
    Ok(Some([env.vm.globals[0]; 3]))
}

/// `weapon_electro_touch_explode` (`server/weapon/electro.qc`), an
/// electro bolt touching something: `PROJECTILE_TOUCH`, then
/// `weapon_electro_explode`. Switched by `sv_rust_weapon_electro_combo`.
pub(super) const WEAPON_ELECTRO_TOUCH_EXPLODE: Rule = Rule {
    function: "weapon_electro_touch_explode",
    cvar: "sv_rust_weapon_electro_combo",
    code: 0xfbf37f6339a63f17,
    calls: &[
        "plugin_chain_projectile_touch_handle",
        "setorigin",
        "projectile_no_impact_check",
        "stdproc_remove",
        "projectile_update_next_frame",
        "weapon_electro_explode",
    ],
    ..PROJECTILE_TOUCH_EXPLODE
};

/// `weapon_electro_touch` (`server/weapon/electro.qc`), an electro ball
/// touching something: `PROJECTILE_TOUCH`, then it explodes on what can
/// be aimed at, else bounces (a sound, a bounce for its death type).
/// Switched by `sv_rust_weapon_electro_combo`.
pub(super) const WEAPON_ELECTRO_TOUCH: Rule = Rule {
    function: "weapon_electro_touch",
    cvar: "sv_rust_weapon_electro_combo",
    code: 0xac05fe018b8fd369,
    parms: &[],
    returns: 0,
    fields: &["owner", "clipgroup", "lastpushtime", "velocity", "origin", "solid", "takedamage", "projectiledeathtype"],
    globals: &["self", "other", "time", "trace_plane_normal", "trace_ent", "DAMAGE_AIM"],
    calls: &[
        "plugin_chain_projectile_touch_handle",
        "setorigin",
        "projectile_no_impact_check",
        "stdproc_remove",
        "projectile_update_next_frame",
        "weapon_electro_explode",
        "sound_spam",
    ],
    strings: &["weapons/electro_bounce.wav"],
    run: RuleRun::Acts(weapon_electro_touch),
};

/// `void(void)`, `self` the ball, `other` what it touched.
fn weapon_electro_touch(env: &mut RuleEnv, _: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    const TAKEDAMAGE: usize = 6;
    const DEATHTYPE: usize = 7;
    const G_SELF: usize = 0;
    const G_OTHER: usize = 1;
    const G_DAMAGE_AIM: usize = 5;
    const F_EXPLODE: usize = 5;
    const F_SOUND_SPAM: usize = 6;
    const S_BOUNCE: usize = 0;
    /// `CHAN_PROJECTILE`, `VOL_BASE`, `ATTN_NORM`, `HITTYPE_BOUNCE`.
    const CHAN_PROJECTILE: f32 = 4.0;
    const VOL_BASE: f32 = 0.7;
    const ATTN_NORM: f32 = 0.5;
    const HITTYPE_BOUNCE: i32 = 1024;
    if !projectile_touch(env)? {
        return Ok(Some([env.vm.globals[0]; 3]));
    }
    if env.field_float(env.global(G_OTHER), TAKEDAMAGE)? == env.global_float(G_DAMAGE_AIM) {
        env.call(F_EXPLODE, &[])?;
        return Ok(Some([env.vm.globals[0]; 3]));
    }
    let me = env.global(G_SELF);
    env.call(F_SOUND_SPAM, &[ent(me), arg(CHAN_PROJECTILE), env.string(S_BOUNCE), arg(VOL_BASE), arg(ATTN_NORM)])?;
    let me = env.global(G_SELF);
    env.set_field_float(me, DEATHTYPE, bitor(env.field_float(me, DEATHTYPE)?, HITTYPE_BOUNCE))?;
    Ok(Some([env.vm.globals[0]; 3]))
}

/// `weapon_electro_damage` (`server/weapon/electro.qc`), an electro
/// ball shot at: its health lowered, and once none is left a combo owned
/// by the bolt's or combo's owner when one hit it, else it explodes at
/// the next frame. Switched by `sv_rust_weapon_electro_combo`.
pub(super) const WEAPON_ELECTRO_DAMAGE: Rule = Rule {
    function: "weapon_electro_damage",
    cvar: "sv_rust_weapon_electro_combo",
    code: 0xfab1493e02bb2727,
    parms: &[1, 1, 1, 1, 3, 3],
    returns: 0,
    fields: &["health", "classname", "owner", "nextthink", "takedamage", "use", "think"],
    globals: &["self", "time", "DAMAGE_NO"],
    calls: &["weapon_electro_combo_prepare", "weapon_electro_explode", "projectile_think2use"],
    strings: &["plasma_chain", "plasma_prim"],
    run: RuleRun::Acts(weapon_electro_damage),
};

/// `void(entity inflictor, entity attacker, float _damage, float
/// deathtype, vector hitloc, vector force)`, `self` the ball.
fn weapon_electro_damage(env: &mut RuleEnv, args: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    const HEALTH: usize = 0;
    const CLASSNAME: usize = 1;
    const OWNER: usize = 2;
    const NEXTTHINK: usize = 3;
    const TAKEDAMAGE: usize = 4;
    const USE: usize = 5;
    const THINK: usize = 6;
    const G_SELF: usize = 0;
    const G_TIME: usize = 1;
    const G_DAMAGE_NO: usize = 2;
    const F_PREPARE: usize = 0;
    const F_EXPLODE: usize = 1;
    const F_THINK2USE: usize = 2;
    const S_CHAIN: usize = 0;
    const S_PRIM: usize = 1;
    let me = env.global(G_SELF);
    if env.field_float(me, HEALTH)? <= 0.0 {
        return Ok(Some([env.vm.globals[0]; 3]));
    }
    env.set_field_float(me, HEALTH, env.field_float(me, HEALTH)? - f32::from_bits(args[2][0]))?;
    // Not `> 0`: a NaN health stays.
    #[allow(clippy::neg_cmp_op_on_partial_ord)]
    if !(env.field_float(me, HEALTH)? <= 0.0) {
        return Ok(Some([env.vm.globals[0]; 3]));
    }
    let inflictor = args[0][0];
    let class = env.field(inflictor, CLASSNAME)? as i32;
    let is = |env: &RuleEnv, k: usize| env.vm.string(class) == env.vm.string(env.string(k)[0] as i32);
    if is(env, S_CHAIN) || is(env, S_PRIM) {
        // Owned by who set off the combo.
        let owner = env.field(inflictor, OWNER)?;
        env.call(F_PREPARE, &[ent(me), ent(owner), arg(0.0)])?;
    } else {
        env.set_field(me, NEXTTHINK, env.global(G_TIME))?;
        env.set_field(me, TAKEDAMAGE, env.global(G_DAMAGE_NO))?;
        env.set_field(me, USE, env.function(F_EXPLODE))?;
        env.set_field(me, THINK, env.function(F_THINK2USE))?;
    }
    Ok(Some([env.vm.globals[0]; 3]))
}

/// `weapon_hagar_attack` (`server/weapon/hagar.qc`), a hagar rocket:
/// the rockets spent, the recoil and sound, the muzzle flash, then the
/// rocket, spread at random, exploding on touch or at the end of its
/// life, pushed ahead with `g_balance_hagar_primary_premove`. Switched by
/// `sv_rust_weapon_hagar_attack`, with the secondary attack.
pub(super) const WEAPON_HAGAR_ATTACK: Rule = Rule {
    function: "weapon_hagar_attack",
    cvar: "sv_rust_weapon_hagar_attack",
    code: 0xb8c30e5df27f1c9d,
    parms: &[],
    returns: 0,
    fields: &["items", "ammo_rockets", "touch", "use", "think", "nextthink", "velocity"],
    globals: &[
        "self",
        "time",
        "v_forward",
        "weapon_shotorg",
        "weapon_shotorg_visual",
        "weapon_shotdir",
        "g_balance_hagar_recoil",
        "g_balance_hagar_primary_ammo",
        "g_balance_hagar_primary_damage",
        "g_balance_hagar_primary_edgedamage",
        "g_balance_hagar_primary_radius",
        "g_balance_hagar_primary_force",
        "g_balance_hagar_primary_lifetime",
        "g_balance_hagar_primary_spread",
        "g_balance_hagar_primary_speed",
        "g_balance_hagar_primary_premove",
    ],
    calls: &[
        "weapon_setup_shotdir",
        "particleeffectnum",
        "pointparticles",
        "projectile",
        "projectile_setup",
        "projectile_explode",
        "projectile_think2use",
        "randomvec",
        "weapon_setup_projectile_velocity",
        "projectile_touch_explode",
        "projectile_premove",
    ],
    strings: &["weapons/hagar_fire.wav", "hagar_muzzleflash"],
    run: RuleRun::Acts(weapon_hagar_attack),
};

/// The hagar's two attacks' fields, globals, functions and strings, in
/// the order both rules name them first.
mod hagar {
    pub const ITEMS: usize = 0;
    pub const AMMO_ROCKETS: usize = 1;
    pub const TOUCH: usize = 2;
    pub const USE: usize = 3;
    pub const THINK: usize = 4;
    pub const NEXTTHINK: usize = 5;
    pub const VELOCITY: usize = 6;
    pub const G_SELF: usize = 0;
    pub const G_TIME: usize = 1;
    pub const G_V_FORWARD: usize = 2;
    pub const G_SHOTORG: usize = 3;
    pub const G_SHOTORG_VISUAL: usize = 4;
    pub const G_SHOTDIR: usize = 5;
    pub const G_RECOIL: usize = 6;
    /// Then `_damage`, `_edgedamage`, `_radius`, `_force`.
    pub const G_AMMO: usize = 7;
    pub const F_SHOTDIR: usize = 0;
    pub const F_EFFECTNUM: usize = 1;
    pub const F_POINTPARTICLES: usize = 2;
    pub const F_PROJECTILE: usize = 3;
    pub const F_SETUP: usize = 4;
    pub const F_EXPLODE: usize = 5;
    pub const F_THINK2USE: usize = 6;
    pub const F_RANDOMVEC: usize = 7;
    pub const F_SETUP_VELOCITY: usize = 8;
    pub const S_FIRE: usize = 0;
    pub const S_MUZZLE: usize = 1;
    /// `ITEM_UNLIMITED_WEAPON_AMMO`, `PROJECTILE_HAGAR`,
    /// `PROJECTILE_HAGAR_STICK`, `EFFECT_IMPACT_HAGAR`, `WEAPON_HAGAR`.
    pub const UNLIMITED_AMMO: i32 = 1;
    pub const PROJECTILE_HAGAR: f32 = 12.0;
    pub const PROJECTILE_HAGAR_STICK: f32 = 13.0;
    pub const IMPACT_HAGAR: f32 = 6.0;
    pub const WEAPON_HAGAR: f32 = 8.0;
}

/// Both hagar attacks up to the muzzle flash: the rockets spent, the
/// shot (straight ahead when `forward`).
fn hagar_shot(env: &mut RuleEnv, forward: impl Fn(&RuleEnv) -> bool) -> anyhow::Result<()> {
    use hagar::*;
    let me = env.global(G_SELF);
    if bitand(env.field_float(me, ITEMS)?, UNLIMITED_AMMO) == 0.0 {
        env.set_field_float(me, AMMO_ROCKETS, env.field_float(me, AMMO_ROCKETS)? - env.global_float(G_AMMO))?;
    }
    env.call(F_SHOTDIR, &[ent(me), vec3(env.global_vec(G_V_FORWARD)), [env.global(G_RECOIL), 0, 0], env.string(S_FIRE), arg(1.0)])?;
    if forward(env) {
        // No true aim, as for grenades.
        env.set_global_vec(G_SHOTDIR, env.global_vec(G_V_FORWARD));
    }
    let muzzle = env.call(F_EFFECTNUM, &[env.string(S_MUZZLE)])?;
    let dir = env.global_vec(G_SHOTDIR).map(|x| x * 1000.0);
    env.call(F_POINTPARTICLES, &[muzzle, vec3(env.global_vec(G_SHOTORG_VISUAL)), vec3(dir), arg(1.0)])?;
    Ok(())
}

/// The rocket of a hagar attack set up with `kind`, `deathtype`,
/// `gravity` and `movetype` (`g_balance_hagar_*_damage` and so on after
/// `G_AMMO`).
fn hagar_missile(env: &mut RuleEnv, kind: f32, deathtype: f32, gravity: [u32; 3], movetype: f32) -> anyhow::Result<u32> {
    use hagar::*;
    let me = env.global(G_SELF);
    let missile = env.call(F_PROJECTILE, &[arg(1.0), arg(kind), arg(1.0), ent(me)])?[0];
    let g = |env: &RuleEnv, k: usize| [env.global(k), 0, 0];
    env.call(
        F_SETUP,
        &[
            ent(missile),
            vec3(env.global_vec(G_SHOTORG)),
            arg(IMPACT_HAGAR),
            arg(deathtype),
            g(env, G_AMMO + 1),
            g(env, G_AMMO + 2),
            g(env, G_AMMO + 3),
            g(env, G_AMMO + 4),
            gravity,
            arg(movetype),
        ],
    )?;
    Ok(missile)
}

/// `void(void)`, `self` the player. The velocity is computed part by part
/// in the program's order: `(shotdir + randomvec() * spread) * speed`.
fn weapon_hagar_attack(env: &mut RuleEnv, _: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    use hagar::*;
    const G_LIFETIME: usize = 12;
    const G_SPREAD: usize = 13;
    const G_SPEED: usize = 14;
    const G_PREMOVE: usize = 15;
    const F_TOUCH: usize = 9;
    const F_PREMOVE: usize = 10;
    /// `VM_MOVETYPE_FLY`.
    const MOVETYPE_FLY: f32 = 5.0;
    hagar_shot(env, |_| false)?;
    let missile = hagar_missile(env, PROJECTILE_HAGAR, WEAPON_HAGAR, arg(0.0), MOVETYPE_FLY)?;
    env.set_field(missile, TOUCH, env.function(F_TOUCH))?;
    env.set_field(missile, USE, env.function(F_EXPLODE))?;
    env.set_field(missile, THINK, env.function(F_THINK2USE))?;
    env.set_field_float(missile, NEXTTHINK, env.global_float(G_TIME) + env.global_float(G_LIFETIME))?;
    let random = env.call(F_RANDOMVEC, &[])?.map(f32::from_bits);
    let (spread, speed, dir) = (env.global_float(G_SPREAD), env.global_float(G_SPEED), env.global_vec(G_SHOTDIR));
    env.set_field_vec(missile, VELOCITY, [0, 1, 2].map(|k| (dir[k] + random[k] * spread) * speed))?;
    env.call(F_SETUP_VELOCITY, &[ent(missile)])?;
    if Vm::truth(env.global(G_PREMOVE)) {
        env.call(F_PREMOVE, &[ent(missile), [env.global(G_PREMOVE), 0, 0]])?;
    }
    Ok(Some([env.vm.globals[0]; 3]))
}

/// `weapon_hagar_attack2` (`server/weapon/hagar.qc`), a hagar secondary
/// rocket: sticking where it lands (`g_balance_hagar_secondary_mode`,
/// shot straight ahead, no true aim) or bouncing once, its life
/// `_lifetime_min` plus up to `_lifetime_rand` at random, spread at
/// random and thrown up by `_up`. Switched by
/// `sv_rust_weapon_hagar_attack`.
pub(super) const WEAPON_HAGAR_ATTACK2: Rule = Rule {
    function: "weapon_hagar_attack2",
    cvar: "sv_rust_weapon_hagar_attack",
    code: 0x5539c22a9f7bdb7f,
    parms: &[],
    returns: 0,
    fields: &["items", "ammo_rockets", "touch", "use", "think", "nextthink", "velocity", "cnt"],
    globals: &[
        "self",
        "time",
        "v_forward",
        "weapon_shotorg",
        "weapon_shotorg_visual",
        "weapon_shotdir",
        "g_balance_hagar_recoil",
        "g_balance_hagar_secondary_ammo",
        "g_balance_hagar_secondary_damage",
        "g_balance_hagar_secondary_edgedamage",
        "g_balance_hagar_secondary_radius",
        "g_balance_hagar_secondary_force",
        "g_balance_hagar_secondary_mode",
        "g_balance_hagar_secondary_gravity",
        "g_balance_hagar_secondary_lifetime_min",
        "g_balance_hagar_secondary_lifetime_rand",
        "g_balance_hagar_secondary_spread",
        "g_balance_hagar_secondary_speed",
        "g_balance_hagar_secondary_up",
    ],
    calls: &[
        "weapon_setup_shotdir",
        "particleeffectnum",
        "pointparticles",
        "projectile",
        "projectile_setup",
        "projectile_explode",
        "projectile_think2use",
        "randomvec",
        "weapon_setup_projectile_velocity",
        "weapon_hagar_touch_stick",
        "weapon_hagar_touch2",
        "random",
    ],
    strings: &["weapons/hagar_fire.wav", "hagar_muzzleflash"],
    run: RuleRun::Acts(weapon_hagar_attack2),
};

/// `void(void)`, `self` the player. The velocity is computed part by part
/// in the program's order: `(shotdir + randomvec() * spread) * speed +
/// '0 0 1' * up`, its products by 0 kept.
fn weapon_hagar_attack2(env: &mut RuleEnv, _: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    use hagar::*;
    const CNT: usize = 7;
    const G_MODE: usize = 12;
    const G_GRAVITY: usize = 13;
    const G_LIFETIME_MIN: usize = 14;
    const G_LIFETIME_RAND: usize = 15;
    const G_SPREAD: usize = 16;
    const G_SPEED: usize = 17;
    const G_UP: usize = 18;
    const F_TOUCH_STICK: usize = 9;
    const F_TOUCH2: usize = 10;
    const F_RANDOM: usize = 11;
    /// `HITTYPE_SECONDARY`, `VM_MOVETYPE_FLY`, `VM_MOVETYPE_BOUNCEMISSILE`.
    const HITTYPE_SECONDARY: i32 = 256;
    const MOVETYPE_FLY: f32 = 5.0;
    const MOVETYPE_BOUNCEMISSILE: f32 = 11.0;
    let sticky = |env: &RuleEnv| Vm::truth(env.global(G_MODE));
    hagar_shot(env, sticky)?;
    let kind = if sticky(env) { PROJECTILE_HAGAR_STICK } else { PROJECTILE_HAGAR };
    let me = env.global(G_SELF);
    let missile = env.call(F_PROJECTILE, &[arg(1.0), arg(kind), arg(1.0), ent(me)])?[0];
    let deathtype = bitor(WEAPON_HAGAR, HITTYPE_SECONDARY);
    let movetype = if sticky(env) { MOVETYPE_FLY } else { MOVETYPE_BOUNCEMISSILE };
    let g = |env: &RuleEnv, k: usize| [env.global(k), 0, 0];
    env.call(
        F_SETUP,
        &[
            ent(missile),
            vec3(env.global_vec(G_SHOTORG)),
            arg(IMPACT_HAGAR),
            arg(deathtype),
            g(env, G_AMMO + 1),
            g(env, G_AMMO + 2),
            g(env, G_AMMO + 3),
            g(env, G_AMMO + 4),
            g(env, G_GRAVITY),
            arg(movetype),
        ],
    )?;
    let touch = if sticky(env) { F_TOUCH_STICK } else { F_TOUCH2 };
    env.set_field(missile, TOUCH, env.function(touch))?;
    env.set_field_float(missile, CNT, 0.0)?;
    env.set_field(missile, USE, env.function(F_EXPLODE))?;
    env.set_field(missile, THINK, env.function(F_THINK2USE))?;
    let at = env.global_float(G_TIME) + env.global_float(G_LIFETIME_MIN);
    let r = f32::from_bits(env.call(F_RANDOM, &[])?[0]);
    env.set_field_float(missile, NEXTTHINK, at + r * env.global_float(G_LIFETIME_RAND))?;
    let random = env.call(F_RANDOMVEC, &[])?.map(f32::from_bits);
    let (spread, speed, dir) = (env.global_float(G_SPREAD), env.global_float(G_SPEED), env.global_vec(G_SHOTDIR));
    let up = env.global_float(G_UP);
    let lift = [0.0 * up, 0.0 * up, up];
    env.set_field_vec(missile, VELOCITY, [0, 1, 2].map(|k| (dir[k] + random[k] * spread) * speed + lift[k]))?;
    env.call(F_SETUP_VELOCITY, &[ent(missile)])?;
    Ok(Some([env.vm.globals[0]; 3]))
}

/// `weapon_hagar_touch2` (`server/weapon/hagar.qc`), a bouncing hagar
/// rocket touching something: `PROJECTILE_TOUCH`, then it explodes on
/// what can be aimed at or at its second touch, else bounces (an effect,
/// no owner any more, a bounce for its death type). Switched by
/// `sv_rust_weapon_hagar_touch`, with the sticky touch and think.
pub(super) const WEAPON_HAGAR_TOUCH2: Rule = Rule {
    function: "weapon_hagar_touch2",
    cvar: "sv_rust_weapon_hagar_touch",
    code: 0x25ee5432fab332fe,
    parms: &[],
    returns: 0,
    fields: &["owner", "clipgroup", "lastpushtime", "velocity", "origin", "solid", "cnt", "takedamage", "projectiledeathtype"],
    globals: &["self", "other", "time", "trace_plane_normal", "trace_ent", "DAMAGE_AIM", "world"],
    calls: &[
        "plugin_chain_projectile_touch_handle",
        "setorigin",
        "projectile_no_impact_check",
        "stdproc_remove",
        "projectile_update_next_frame",
        "projectile_explode",
        "particleeffectnum",
        "pointparticles",
    ],
    strings: &["hagar_bounce"],
    run: RuleRun::Acts(weapon_hagar_touch2),
};

/// `void(void)`, `self` the rocket, `other` what it touched.
fn weapon_hagar_touch2(env: &mut RuleEnv, _: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    const OWNER: usize = 0;
    const VELOCITY: usize = 3;
    const ORIGIN: usize = 4;
    const CNT: usize = 6;
    const TAKEDAMAGE: usize = 7;
    const DEATHTYPE: usize = 8;
    const G_SELF: usize = 0;
    const G_OTHER: usize = 1;
    const G_DAMAGE_AIM: usize = 5;
    const G_WORLD: usize = 6;
    const F_EXPLODE: usize = 5;
    const F_EFFECTNUM: usize = 6;
    const F_POINTPARTICLES: usize = 7;
    const S_BOUNCE: usize = 0;
    /// `HITTYPE_BOUNCE`.
    const HITTYPE_BOUNCE: i32 = 1024;
    if !projectile_touch(env)? {
        return Ok(Some([env.vm.globals[0]; 3]));
    }
    let me = env.global(G_SELF);
    if env.field_float(me, CNT)? > 0.0 || env.field_float(env.global(G_OTHER), TAKEDAMAGE)? == env.global_float(G_DAMAGE_AIM) {
        env.call(F_EXPLODE, &[])?;
        return Ok(Some([env.vm.globals[0]; 3]));
    }
    env.set_field_float(me, CNT, env.field_float(me, CNT)? + 1.0)?;
    let effect = env.call(F_EFFECTNUM, &[env.string(S_BOUNCE)])?;
    let me = env.global(G_SELF);
    env.call(F_POINTPARTICLES, &[effect, vec3(env.field_vec(me, ORIGIN)?), vec3(env.field_vec(me, VELOCITY)?), arg(1.0)])?;
    let me = env.global(G_SELF);
    env.set_field(me, OWNER, env.global(G_WORLD))?;
    env.set_field_float(me, DEATHTYPE, bitor(env.field_float(me, DEATHTYPE)?, HITTYPE_BOUNCE))?;
    Ok(Some([env.vm.globals[0]; 3]))
}

/// `weapon_hagar_touch_stick` (`server/weapon/hagar.qc`), a sticky hagar
/// rocket touching something: `PROJECTILE_TOUCH`, then it explodes on
/// what can be aimed at, else sticks to it, watching for someone near
/// until `g_balance_hagar_secondary_sticked_lifetime` is over. Switched
/// by `sv_rust_weapon_hagar_touch`.
pub(super) const WEAPON_HAGAR_TOUCH_STICK: Rule = Rule {
    function: "weapon_hagar_touch_stick",
    cvar: "sv_rust_weapon_hagar_touch",
    code: 0xb5f98cdaaf55b5ea,
    parms: &[],
    returns: 0,
    fields: &["owner", "clipgroup", "lastpushtime", "velocity", "origin", "solid", "takedamage", "nextthink", "think", "cnt"],
    globals: &["self", "other", "time", "trace_plane_normal", "trace_ent", "DAMAGE_AIM", "g_balance_hagar_secondary_sticked_lifetime"],
    calls: &[
        "plugin_chain_projectile_touch_handle",
        "setorigin",
        "projectile_no_impact_check",
        "stdproc_remove",
        "projectile_update_next_frame",
        "projectile_explode",
        "vectoangles",
        "projectile_stick",
        "weapon_hagar_sticked_think",
    ],
    strings: &[],
    run: RuleRun::Acts(weapon_hagar_touch_stick),
};

/// `void(void)`, `self` the rocket, `other` what it touched.
fn weapon_hagar_touch_stick(env: &mut RuleEnv, _: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    const VELOCITY: usize = 3;
    const TAKEDAMAGE: usize = 6;
    const NEXTTHINK: usize = 7;
    const THINK: usize = 8;
    const CNT: usize = 9;
    const G_SELF: usize = 0;
    const G_OTHER: usize = 1;
    const G_TIME: usize = 2;
    const G_DAMAGE_AIM: usize = 5;
    const G_STICKED_LIFETIME: usize = 6;
    const F_EXPLODE: usize = 5;
    const F_VECTOANGLES: usize = 6;
    const F_STICK: usize = 7;
    const F_STICKED_THINK: usize = 8;
    if !projectile_touch(env)? {
        return Ok(Some([env.vm.globals[0]; 3]));
    }
    if env.field_float(env.global(G_OTHER), TAKEDAMAGE)? == env.global_float(G_DAMAGE_AIM) {
        env.call(F_EXPLODE, &[])?;
        return Ok(Some([env.vm.globals[0]; 3]));
    }
    let me = env.global(G_SELF);
    let angles = env.call(F_VECTOANGLES, &[vec3(env.field_vec(me, VELOCITY)?)])?;
    env.call(F_STICK, &[ent(env.global(G_SELF)), ent(env.global(G_OTHER)), angles])?;
    let me = env.global(G_SELF);
    env.set_field(me, NEXTTHINK, env.global(G_TIME))?;
    env.set_field(me, THINK, env.function(F_STICKED_THINK))?;
    env.set_field_float(me, CNT, env.global_float(G_TIME) + env.global_float(G_STICKED_LIFETIME))?;
    Ok(Some([env.vm.globals[0]; 3]))
}

/// `weapon_hagar_sticked_think` (`server/weapon/hagar.qc`), a stuck
/// hagar rocket's every frame: it explodes once its life is over, or
/// when something that can be hurt, neither a projectile nor a corpse, is
/// within half its blast radius. Switched by `sv_rust_weapon_hagar_touch`.
pub(super) const WEAPON_HAGAR_STICKED_THINK: Rule = Rule {
    function: "weapon_hagar_sticked_think",
    cvar: "sv_rust_weapon_hagar_touch",
    code: 0xd49ca56bc0355951,
    parms: &[],
    returns: 0,
    fields: &["cnt", "origin", "takedamage", "flags", "chain", "solid", "nextthink"],
    globals: &["self", "time", "g_balance_hagar_secondary_radius"],
    calls: &["projectile_explode", "findradius"],
    strings: &[],
    run: RuleRun::Acts(weapon_hagar_sticked_think),
};

/// `void(void)`, `self` the rocket.
fn weapon_hagar_sticked_think(env: &mut RuleEnv, _: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    const CNT: usize = 0;
    const ORIGIN: usize = 1;
    const TAKEDAMAGE: usize = 2;
    const FLAGS: usize = 3;
    const CHAIN: usize = 4;
    const SOLID: usize = 5;
    const NEXTTHINK: usize = 6;
    const G_SELF: usize = 0;
    const G_TIME: usize = 1;
    const G_RADIUS: usize = 2;
    const F_EXPLODE: usize = 0;
    const F_FINDRADIUS: usize = 1;
    /// `FLAG_PROJECTILE`, `VM_SOLID_CORPSE`.
    const FLAG_PROJECTILE: i32 = 32768;
    const SOLID_CORPSE: f32 = 5.0;
    let me = env.global(G_SELF);
    if env.global_float(G_TIME) > env.field_float(me, CNT)? {
        env.call(F_EXPLODE, &[])?;
        return Ok(Some([env.vm.globals[0]; 3]));
    }
    let mut e = env.call(F_FINDRADIUS, &[vec3(env.field_vec(me, ORIGIN)?), arg(env.global_float(G_RADIUS) * 0.5)])?[0];
    while Vm::truth(e) {
        if e != env.global(G_SELF)
            && Vm::truth(env.field(e, TAKEDAMAGE)?)
            && bitand(env.field_float(e, FLAGS)?, FLAG_PROJECTILE) == 0.0
            && env.field_float(e, SOLID)? != SOLID_CORPSE
        {
            env.call(F_EXPLODE, &[])?;
            return Ok(Some([env.vm.globals[0]; 3]));
        }
        e = env.field(e, CHAIN)?;
    }
    let me = env.global(G_SELF);
    env.set_field(me, NEXTTHINK, env.global(G_TIME))?;
    Ok(Some([env.vm.globals[0]; 3]))
}

/// `bullet_railgun` (`server/bullet.qc`), a rail shot (the nex, the
/// minstanex): traced from `start` to just past `end`, through everything
/// it hits up to a wall (each made not solid for the next trace, then
/// solid again), then each hit hurt as `self`'s akimbo owner, its damage
/// and force lowered with the distance
/// (`bullet_exponential_falloff`). The trace's end, entity and surface
/// are kept for the caller. Switched by `sv_rust_bullet_railgun`, with
/// the falloff.
pub(super) const BULLET_RAILGUN: Rule = Rule {
    function: "bullet_railgun",
    cvar: "sv_rust_bullet_railgun",
    code: 0x267e24f22889b0fd,
    parms: &[3, 3, 1, 1, 1, 1, 1, 1, 1],
    returns: 0,
    fields: &[
        "clipgroup",
        "existsonlyfor",
        "owner",
        "railgunhit",
        "railgunhitloc",
        "railgunhittransform",
        "warpzone_shift",
        "warpzone_transform",
        "railgunhitsolidbackup",
        "solid",
        "origin",
        "takedamage",
    ],
    globals: &[
        "self",
        "g_projectile_use_clipgroup",
        "entity_per_player_entities",
        "bullet_railgun_projectile",
        "trace_ent",
        "trace_fraction",
        "trace_endpos",
        "trace_dphitq3surfaceflags",
        "warpzone_trace_transform",
        "bullet_from",
        "bullet_to",
    ],
    calls: &[
        "akimbo_owner",
        "normalize",
        "warpzone_trace_line",
        "spawn",
        "findfloat",
        "warpzone_transform_origin",
        "remove",
        "vlen",
        "bullet_exponential_falloff",
        "weapon_score_hits",
        "damage",
    ],
    strings: &[],
    run: RuleRun::Acts(bullet_railgun),
};

/// `void(vector start, vector end, float bdamage, float bforce, float
/// mindist, float maxdist, float halflifedist, float forcehalflifedist,
/// float deathtype)`; `deathtype` comes in `EXTPARM#0`. `self` is its
/// akimbo owner meanwhile, as in the program, and put back at the end.
fn bullet_railgun(env: &mut RuleEnv, args: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    const CLIPGROUP: usize = 0;
    const EXISTSONLYFOR: usize = 1;
    const OWNER: usize = 2;
    const RAILGUNHIT: usize = 3;
    const RAILGUNHITLOC: usize = 4;
    const RAILGUNHITTRANSFORM: usize = 5;
    const WARPZONE_SHIFT: usize = 6;
    const WARPZONE_TRANSFORM: usize = 7;
    const SOLIDBACKUP: usize = 8;
    const SOLID: usize = 9;
    const ORIGIN: usize = 10;
    const TAKEDAMAGE: usize = 11;
    const G_SELF: usize = 0;
    const G_USE_CLIPGROUP: usize = 1;
    const G_PER_PLAYER: usize = 2;
    const G_PROJECTILE: usize = 3;
    const G_TRACE_ENT: usize = 4;
    const G_FRACTION: usize = 5;
    const G_ENDPOS: usize = 6;
    const G_Q3FLAGS: usize = 7;
    const G_TRACE_TRANSFORM: usize = 8;
    const G_FROM: usize = 9;
    const G_TO: usize = 10;
    const F_AKIMBO_OWNER: usize = 0;
    const F_NORMALIZE: usize = 1;
    const F_TRACE: usize = 2;
    const F_SPAWN: usize = 3;
    const F_FINDFLOAT: usize = 4;
    const F_TRANSFORM_ORIGIN: usize = 5;
    const F_REMOVE: usize = 6;
    const F_VLEN: usize = 7;
    const F_FALLOFF: usize = 8;
    const F_SCORE_HITS: usize = 9;
    const F_DAMAGE: usize = 10;
    /// `VM_SOLID_NOT`, `VM_SOLID_BSP`.
    const SOLID_NOT: f32 = 0.0;
    const SOLID_BSP: f32 = 4.0;

    let start = args[0].map(f32::from_bits);
    let (bdamage, bforce) = (f32::from_bits(args[2][0]), f32::from_bits(args[3][0]));
    let [mindist, maxdist, halflife, forcehalflife] = [4, 5, 6, 7].map(|k| args[k]);
    let deathtype = args[8];
    let oldself = env.global(G_SELF);
    let owner = env.call(F_AKIMBO_OWNER, &[ent(oldself)])?[0];
    env.set_global(G_SELF, owner);
    let proj = env.global(G_PROJECTILE);
    if Vm::truth(env.global(G_USE_CLIPGROUP)) {
        env.set_field(proj, CLIPGROUP, env.field(env.global(G_SELF), CLIPGROUP)?)?;
    }
    if Vm::truth(env.global(G_PER_PLAYER)) {
        env.set_field(proj, EXISTSONLYFOR, env.global(G_SELF))?;
    }
    let proj_owner = env.call(F_AKIMBO_OWNER, &[ent(env.global(G_SELF))])?[0];
    env.set_field(proj, OWNER, proj_owner)?;
    let end = args[1].map(f32::from_bits);
    let dir = env.call(F_NORMALIZE, &[vec3([0, 1, 2].map(|k| end[k] - start[k]))])?.map(f32::from_bits);
    // A little into the wall, to hit it later.
    let end = [0, 1, 2].map(|k| end[k] + dir[k]);
    // Every obstacle made not solid for the next trace, up to a wall.
    loop {
        env.call(F_TRACE, &[vec3(start), vec3(end), arg(0.0), ent(env.global(G_PROJECTILE))])?;
        let hit = env.global(G_TRACE_ENT);
        if hit == 0 || env.global_float(G_FRACTION) == 1.0 {
            break;
        }
        env.set_field_float(hit, RAILGUNHIT, 1.0)?;
        env.set_field_vec(hit, RAILGUNHITLOC, env.global_vec(G_ENDPOS))?;
        let transform = env.call(F_SPAWN, &[])?[0];
        env.set_field(hit, RAILGUNHITTRANSFORM, transform)?;
        let hit = env.global(G_TRACE_ENT);
        let trace_transform = env.global(G_TRACE_TRANSFORM);
        let transform = env.field(hit, RAILGUNHITTRANSFORM)?;
        env.set_field_vec(transform, WARPZONE_SHIFT, env.field_vec(trace_transform, WARPZONE_SHIFT)?)?;
        let transform = env.field(hit, RAILGUNHITTRANSFORM)?;
        env.set_field_vec(transform, WARPZONE_TRANSFORM, env.field_vec(env.global(G_TRACE_TRANSFORM), WARPZONE_TRANSFORM)?)?;
        env.set_field(hit, SOLIDBACKUP, env.field(hit, SOLID)?)?;
        if env.field_float(hit, SOLID)? == SOLID_BSP {
            break;
        }
        env.set_field_float(hit, SOLID, SOLID_NOT)?;
    }
    let endpoint = env.global_vec(G_ENDPOS);
    let endent = env.global(G_TRACE_ENT);
    let endflags = env.global(G_Q3FLAGS);
    let railgunhit = [env.field_ofs(RAILGUNHIT), 0, 0];
    // Every one hit solid again.
    let mut e = env.call(F_FINDFLOAT, &[[0; 3], railgunhit, arg(1.0)])?[0];
    while Vm::truth(e) {
        env.set_field(e, SOLID, env.field(e, SOLIDBACKUP)?)?;
        e = env.call(F_FINDFLOAT, &[ent(e), railgunhit, arg(1.0)])?[0];
    }
    // Every one hit hurt.
    let mut e = env.call(F_FINDFLOAT, &[[0; 3], railgunhit, arg(1.0)])?[0];
    while Vm::truth(e) {
        let hitloc = env.field_vec(e, RAILGUNHITLOC)?;
        env.set_field_vec(e, RAILGUNHITLOC, [0.0; 3])?;
        env.set_field_float(e, SOLIDBACKUP, SOLID_NOT)?;
        env.set_field_float(e, RAILGUNHIT, 0.0)?;
        // Through the warp zones, so that a team hit counts as a miss.
        let from = env.call(F_TRANSFORM_ORIGIN, &[ent(env.field(e, RAILGUNHITTRANSFORM)?), vec3(start)])?;
        env.set_global_vec(G_FROM, from.map(f32::from_bits));
        let to = env.call(F_TRANSFORM_ORIGIN, &[ent(env.field(e, RAILGUNHITTRANSFORM)?), vec3(end)])?;
        env.set_global_vec(G_TO, to.map(f32::from_bits));
        env.call(F_REMOVE, &[ent(env.field(e, RAILGUNHITTRANSFORM)?)])?;
        env.set_field(e, RAILGUNHITTRANSFORM, 0)?;
        let away = |env: &mut RuleEnv| -> anyhow::Result<[u32; 3]> {
            let (origin, from) = (env.field_vec(e, ORIGIN)?, env.global_vec(G_FROM));
            env.call(F_VLEN, &[vec3([0, 1, 2].map(|k| origin[k] - from[k]))])
        };
        let d = away(env)?;
        let f = f32::from_bits(env.call(F_FALLOFF, &[mindist, maxdist, halflife, d])?[0]);
        let d = away(env)?;
        let ffs = f32::from_bits(env.call(F_FALLOFF, &[mindist, maxdist, forcehalflife, d])?[0]);
        if Vm::truth(env.field(e, TAKEDAMAGE)?) {
            let d = bdamage * f;
            env.call(F_SCORE_HITS, &[ent(env.global(G_SELF)), ent(e), deathtype, arg(1.0), arg(d)])?;
            let (to, from) = (env.global_vec(G_TO), env.global_vec(G_FROM));
            let dir = env.call(F_NORMALIZE, &[vec3([0, 1, 2].map(|k| to[k] - from[k]))])?.map(f32::from_bits);
            let force = dir.map(|x| x * bforce * ffs);
            let me = env.global(G_SELF);
            env.call(F_DAMAGE, &[ent(e), ent(me), ent(me), arg(d), deathtype, vec3(hitloc), vec3(force)])?;
        }
        e = env.call(F_FINDFLOAT, &[ent(e), railgunhit, arg(1.0)])?[0];
    }
    env.set_global_vec(G_ENDPOS, endpoint);
    env.set_global(G_TRACE_ENT, endent);
    env.set_global(G_Q3FLAGS, endflags);
    env.set_global(G_SELF, oldself);
    Ok(Some([env.vm.globals[0]; 3]))
}

/// `bullet_exponential_falloff` (`server/bullet.qc`), a rail shot's
/// damage or force factor at `d`: halved every `halflifedist` units
/// (between `mindist` and `maxdist`) away from `mindist`, or, with a
/// negative `halflifedist`, from `maxdist`; 1 when it is 0. Switched by
/// `sv_rust_bullet_railgun`.
pub(super) const BULLET_EXPONENTIAL_FALLOFF: Rule = Rule {
    function: "bullet_exponential_falloff",
    cvar: "sv_rust_bullet_railgun",
    code: 0x2e1f86e87805b791,
    parms: &[1, 1, 1, 1],
    returns: 1,
    fields: &[],
    globals: &[],
    calls: &["bound", "pow"],
    strings: &[],
    run: RuleRun::Acts(bullet_exponential_falloff),
};

/// `float(float mindist, float maxdist, float halflifedist, float d)`.
fn bullet_exponential_falloff(env: &mut RuleEnv, args: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    const F_BOUND: usize = 0;
    const F_POW: usize = 1;
    let [mindist, maxdist, halflife, d] = [0, 1, 2, 3].map(|k| f32::from_bits(args[k][0]));
    let from = if halflife > 0.0 {
        mindist
    } else if halflife < 0.0 {
        maxdist
    } else {
        return Ok(Some(arg(1.0)));
    };
    let at = f32::from_bits(env.call(F_BOUND, &[arg(mindist), arg(d), arg(maxdist)])?[0]);
    let f = env.call(F_POW, &[arg(0.5), arg(qdiv(at - from, halflife))])?;
    Ok(Some([f[0], 0, 0]))
}

/// `weapon_nex_attack` (`server/weapon/nex.qc`), a nex shot: the rail
/// (`bullet_railgun`, with lag compensation and the headshot bonus), the
/// announcements (a headshot, "Amazing" for a kill in the air or two at
/// once, "Impressive" for two hits in a row), the wall burnt, the beam,
/// then the cells and a magazine round spent. Switched by
/// `sv_rust_weapon_nex_attack`.
pub(super) const WEAPON_NEX_ATTACK: Rule = Rule {
    function: "weapon_nex_attack",
    cvar: "sv_rust_weapon_nex_attack",
    code: 0xc0c690540c939268,
    parms: &[],
    returns: 0,
    fields: &["nex_lasthit", "solid", "items", "ammo_cells", "nex_ammoclip"],
    globals: &[
        "self",
        "v_forward",
        "weapon_shotorg",
        "weapon_shotorg_visual",
        "weapon_shotdir",
        "damage_yoda",
        "damage_headshot",
        "damage_goodhits",
        "damage_headshotbonus",
        "g_balance_nex_recoil",
        "g_balance_nex_damage_headshot",
        "g_balance_nex_damage",
        "g_balance_nex_force",
        "g_balance_nex_damagefalloff_mindist",
        "g_balance_nex_damagefalloff_maxdist",
        "g_balance_nex_damagefalloff_halflife",
        "g_balance_nex_damagefalloff_forcehalflife",
        "trace_ent",
        "trace_dphitq3surfaceflags",
        "trace_endpos",
        "warpzone_trace_transform",
        "sv_announcer_extra_twohits",
        "g_balance_nex_ammo",
        "g_balance_nex_magazinecapacity",
    ],
    calls: &[
        "physics_is_flying",
        "akimbo_owner",
        "antilag_begin",
        "rm_buffs_meodp_hitscan_begin",
        "weapon_setup_shotdir",
        "bullet_railgun",
        "rm_buffs_meodp_hitscan_end",
        "antilag_end",
        "announce",
        "warpzone_transform_velocity",
        "effect_impact",
        "warpzone_untransform_origin",
        "warpzone_draw_effect_triangle",
        "weapon_nex_beam_particles",
    ],
    strings: &[
        "weapons/nexfire.wav",
        "announcer/male/headshot.wav",
        "^1Head^3Shot",
        "announcer/male/yoda.wav",
        "^5Amazing",
        "",
        "^5Impressive",
    ],
    run: RuleRun::Acts(weapon_nex_attack),
};

/// `void(void)`, `self` the player (or its akimbo ghost).
fn weapon_nex_attack(env: &mut RuleEnv, _: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    const NEX_LASTHIT: usize = 0;
    const SOLID: usize = 1;
    const ITEMS: usize = 2;
    const AMMO_CELLS: usize = 3;
    const NEX_AMMOCLIP: usize = 4;
    const G_SELF: usize = 0;
    const G_V_FORWARD: usize = 1;
    const G_SHOTORG: usize = 2;
    const G_SHOTORG_VISUAL: usize = 3;
    const G_SHOTDIR: usize = 4;
    const G_YODA: usize = 5;
    const G_HEADSHOT: usize = 6;
    const G_GOODHITS: usize = 7;
    const G_HEADSHOTBONUS: usize = 8;
    const G_RECOIL: usize = 9;
    const G_DAMAGE_HEADSHOT: usize = 10;
    const G_DAMAGE: usize = 11;
    const G_FORCE: usize = 12;
    /// Then `_maxdist`, `_halflife`, `_forcehalflife`.
    const G_MINDIST: usize = 13;
    const G_TRACE_ENT: usize = 17;
    const G_Q3FLAGS: usize = 18;
    const G_ENDPOS: usize = 19;
    const G_TRACE_TRANSFORM: usize = 20;
    const G_TWOHITS: usize = 21;
    const G_AMMO: usize = 22;
    const G_MAGAZINE: usize = 23;
    const F_FLYING: usize = 0;
    const F_AKIMBO_OWNER: usize = 1;
    const F_ANTILAG_BEGIN: usize = 2;
    const F_MEODP_BEGIN: usize = 3;
    const F_SHOTDIR: usize = 4;
    const F_RAILGUN: usize = 5;
    const F_MEODP_END: usize = 6;
    const F_ANTILAG_END: usize = 7;
    const F_ANNOUNCE: usize = 8;
    const F_TRANSFORM_VELOCITY: usize = 9;
    const F_IMPACT: usize = 10;
    const F_UNTRANSFORM_ORIGIN: usize = 11;
    const F_TRIANGLE: usize = 12;
    const F_BEAM: usize = 13;
    const S_FIRE: usize = 0;
    const S_HEADSHOT: usize = 1;
    const S_HEADSHOT_TEXT: usize = 2;
    const S_YODA: usize = 3;
    const S_YODA_TEXT: usize = 4;
    const S_EMPTY: usize = 5;
    const S_TWOHITS_TEXT: usize = 6;
    /// `WORLD_MAX_SHOT_DISTANCE`, `WEAPON_NEX`, `VM_SOLID_BSP`,
    /// `Q3SURFACEFLAG_NOIMPACT`, `EFFECT_IMPACT_NEX`,
    /// `ITEM_UNLIMITED_WEAPON_AMMO`.
    const MAX_SHOT_DISTANCE: f32 = 32768.0;
    const WEAPON_NEX: f32 = 7.0;
    const SOLID_BSP: f32 = 4.0;
    const NOIMPACT: i32 = 16;
    const IMPACT_NEX: f32 = 13.0;
    const UNLIMITED_AMMO: i32 = 1;
    let g = |env: &RuleEnv, k: usize| [env.global(k), 0, 0];

    // Before the rail, whose traces it would spoil.
    let flying = env.call(F_FLYING, &[ent(env.global(G_SELF))])?[0];
    let owner = env.call(F_AKIMBO_OWNER, &[ent(env.global(G_SELF))])?;
    env.call(F_ANTILAG_BEGIN, &[owner])?;
    let pts = env.call(F_MEODP_BEGIN, &[ent(env.global(G_SELF))])?;
    let me = env.global(G_SELF);
    env.call(F_SHOTDIR, &[ent(me), vec3(env.global_vec(G_V_FORWARD)), g(env, G_RECOIL), env.string(S_FIRE), arg(1.0)])?;
    env.set_global_float(G_YODA, 0.0);
    env.set_global_float(G_HEADSHOT, 0.0);
    env.set_global_float(G_GOODHITS, 0.0);
    env.set_global(G_HEADSHOTBONUS, env.global(G_DAMAGE_HEADSHOT));
    let (org, dir) = (env.global_vec(G_SHOTORG), env.global_vec(G_SHOTDIR));
    let end = [0, 1, 2].map(|k| org[k] + dir[k] * MAX_SHOT_DISTANCE);
    let args = [
        vec3(org),
        vec3(end),
        g(env, G_DAMAGE),
        g(env, G_FORCE),
        g(env, G_MINDIST),
        g(env, G_MINDIST + 1),
        g(env, G_MINDIST + 2),
        g(env, G_MINDIST + 3),
        arg(WEAPON_NEX),
    ];
    env.call(F_RAILGUN, &args)?;
    env.set_global_float(G_HEADSHOTBONUS, 0.0);
    env.call(F_MEODP_END, &[pts])?;
    env.call(F_ANTILAG_END, &[])?;
    // The announcements; `Vm::truth` stands for the program's `AND` of
    // floats.
    if Vm::truth(env.global(G_HEADSHOT)) {
        let owner = env.call(F_AKIMBO_OWNER, &[ent(env.global(G_SELF))])?;
        env.call(F_ANNOUNCE, &[owner, env.string(S_HEADSHOT), env.string(S_HEADSHOT_TEXT)])?;
    } else if (Vm::truth(env.global(G_YODA)) && Vm::truth(flying)) || env.global_float(G_YODA) > 1.0 {
        env.call(F_ANNOUNCE, &[ent(env.global(G_SELF)), env.string(S_YODA), env.string(S_YODA_TEXT)])?;
    } else if Vm::truth(env.global(G_GOODHITS)) && Vm::truth(env.field(env.global(G_SELF), NEX_LASTHIT)?) && {
        let (twohits, empty) = (env.global(G_TWOHITS) as i32, env.string(S_EMPTY)[0] as i32);
        env.vm.string(twohits) != env.vm.string(empty)
    } {
        env.call(F_ANNOUNCE, &[ent(env.global(G_SELF)), g(env, G_TWOHITS), env.string(S_TWOHITS_TEXT)])?;
        // Only every second time.
        env.set_global_float(G_GOODHITS, 0.0);
    }
    let me = env.global(G_SELF);
    env.set_field(me, NEX_LASTHIT, env.global(G_GOODHITS))?;
    // Flash and burn the wall.
    if env.field_float(env.global(G_TRACE_ENT), SOLID)? == SOLID_BSP && bitand(env.global_float(G_Q3FLAGS), NOIMPACT) == 0.0 {
        let v = env.call(F_TRANSFORM_VELOCITY, &[ent(env.global(G_TRACE_TRANSFORM)), vec3(env.global_vec(G_SHOTDIR))])?.map(f32::from_bits);
        let force = env.global_float(G_FORCE);
        let args = [
            vec3(env.global_vec(G_ENDPOS)),
            g(env, G_DAMAGE),
            arg(0.0),
            arg(0.0),
            vec3(v.map(|x| force * x)),
            arg(IMPACT_NEX),
            ent(env.global(G_SELF)),
        ];
        env.call(F_IMPACT, &args)?;
    }
    // The beam and the muzzle flash, drawn by the clients.
    let to = env.call(F_UNTRANSFORM_ORIGIN, &[ent(env.global(G_TRACE_TRANSFORM)), vec3(env.global_vec(G_ENDPOS))])?;
    let args = [vec3(env.global_vec(G_SHOTORG)), vec3(env.global_vec(G_SHOTORG_VISUAL)), to, [env.function(F_BEAM), 0, 0]];
    env.call(F_TRIANGLE, &args)?;
    let me = env.global(G_SELF);
    if bitand(env.field_float(me, ITEMS)?, UNLIMITED_AMMO) == 0.0 {
        env.set_field_float(me, AMMO_CELLS, env.field_float(me, AMMO_CELLS)? - env.global_float(G_AMMO))?;
    }
    if Vm::truth(env.global(G_MAGAZINE)) {
        env.set_field_float(me, NEX_AMMOCLIP, env.field_float(me, NEX_AMMOCLIP)? - 1.0)?;
    }
    Ok(Some([env.vm.globals[0]; 3]))
}

/// `weapon_crylink_projectile_link_remove` (`server/weapon/crylink.qc`),
/// a crylink bolt leaving its ring of linked bolts (its `entremove`): its
/// neighbours (`enemy` before it, `aiment` after it) linked together.
/// Switched by `sv_rust_weapon_crylink_touch`.
pub(super) const WEAPON_CRYLINK_LINK_REMOVE: Rule = Rule {
    function: "weapon_crylink_projectile_link_remove",
    cvar: "sv_rust_weapon_crylink_touch",
    code: 0x9c5cb9b13d3056a0,
    parms: &[],
    returns: 0,
    fields: &["enemy", "aiment"],
    globals: &["self"],
    calls: &[],
    strings: &[],
    run: RuleRun::Acts(weapon_crylink_link_remove),
};

/// `void(void)`, `self` the bolt being removed.
fn weapon_crylink_link_remove(env: &mut RuleEnv, _: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    const ENEMY: usize = 0;
    const AIMENT: usize = 1;
    const G_SELF: usize = 0;
    let me = env.global(G_SELF);
    let enemy = env.field(me, ENEMY)?;
    if Vm::truth(enemy) {
        env.set_field(enemy, AIMENT, env.field(me, AIMENT)?)?;
    }
    let aiment = env.field(me, AIMENT)?;
    if Vm::truth(aiment) {
        env.set_field(aiment, ENEMY, env.field(me, ENEMY)?)?;
    }
    Ok(Some([env.vm.globals[0]; 3]))
}

/// `weapon_crylink_projectile_link_explode` (`server/weapon/crylink.qc`),
/// every other bolt of `self`'s ring exploding with it: each first moved
/// to where it is at this touch (`move_correction`, the trace's
/// fraction, of this frame's move: those after `self` in the entity list
/// have not moved yet, those before it are moved back), then exploded
/// with what it hit as `other`. Switched by
/// `sv_rust_weapon_crylink_touch`.
pub(super) const WEAPON_CRYLINK_LINK_EXPLODE: Rule = Rule {
    function: "weapon_crylink_projectile_link_explode",
    cvar: "sv_rust_weapon_crylink_touch",
    code: 0xc88c1e4343e7e93d,
    parms: &[1],
    returns: 0,
    fields: &["aiment", "origin", "mins", "maxs", "velocity"],
    globals: &["self", "other", "frametime", "trace_endpos", "trace_ent"],
    calls: &["vm_num_for_edict", "vm_tracebox", "setorigin", "projectile_explode"],
    strings: &[],
    run: RuleRun::Acts(weapon_crylink_link_explode),
};

/// `void(float move_correction)`. `self` and `other` are put back at the
/// end.
fn weapon_crylink_link_explode(env: &mut RuleEnv, args: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    const AIMENT: usize = 0;
    const ORIGIN: usize = 1;
    const MINS: usize = 2;
    const MAXS: usize = 3;
    const VELOCITY: usize = 4;
    const G_SELF: usize = 0;
    const G_OTHER: usize = 1;
    const G_FRAMETIME: usize = 2;
    const G_ENDPOS: usize = 3;
    const G_TRACE_ENT: usize = 4;
    const F_NUM: usize = 0;
    const F_TRACEBOX: usize = 1;
    const F_SETORIGIN: usize = 2;
    const F_EXPLODE: usize = 3;
    /// `TRACE_MOVE_NORMAL`.
    const MOVE_NORMAL: f32 = 0.0;
    /// The program's loop has the VM's runaway limit; this one stops
    /// with an error after as many bolts as entities could exist.
    const MAX_LINKS: usize = 1 << 16;

    let correction = f32::from_bits(args[0][0]);
    let self_num = f32::from_bits(env.call(F_NUM, &[ent(env.global(G_SELF))])?[0]);
    let (oldself, oldother) = (env.global(G_SELF), env.global(G_OTHER));
    let mut e = env.field(oldself, AIMENT)?;
    let mut links = 0;
    while e != oldself {
        links += 1;
        anyhow::ensure!(links <= MAX_LINKS, "a crylink ring that does not close");
        let num = f32::from_bits(env.call(F_NUM, &[ent(e)])?[0]);
        // Moved back when the engine has already moved it this frame,
        // ahead when not (with no gravity, as in the program).
        let factor = if num < self_num { correction - 1.0 } else { correction };
        let (origin, v, frametime) = (env.field_vec(e, ORIGIN)?, env.field_vec(e, VELOCITY)?, env.global_float(G_FRAMETIME));
        let end = [0, 1, 2].map(|k| origin[k] + v[k] * frametime * factor);
        let args = [vec3(origin), vec3(env.field_vec(e, MINS)?), vec3(env.field_vec(e, MAXS)?), vec3(end), arg(MOVE_NORMAL), ent(e)];
        env.call(F_TRACEBOX, &args)?;
        env.call(F_SETORIGIN, &[ent(e), vec3(env.global_vec(G_ENDPOS))])?;
        env.set_global(G_SELF, e);
        env.set_global(G_OTHER, env.global(G_TRACE_ENT));
        // The next one is read before this one is removed.
        e = env.field(e, AIMENT)?;
        env.call(F_EXPLODE, &[])?;
    }
    env.set_global(G_SELF, oldself);
    env.set_global(G_OTHER, oldother);
    Ok(Some([env.vm.globals[0]; 3]))
}

/// `weapon_crylink_touch` (`server/weapon/crylink.qc`), a crylink bolt
/// touching something: after `PROJECTILE_TOUCH`, on something that can
/// be hurt or with no bounce left, it explodes (with all its ring when
/// `g_balance_crylink_primary_link_explode`, or `_secondary_` for a
/// secondary bolt, is set); otherwise it bounces with a blast lowered by
/// its bounce factor (`lip`), a bounce fewer, no longer its owner's.
/// Switched by `sv_rust_weapon_crylink_touch`.
pub(super) const WEAPON_CRYLINK_TOUCH: Rule = Rule {
    function: "weapon_crylink_touch",
    cvar: "sv_rust_weapon_crylink_touch",
    code: 0xc178cf00d3f8fa1b,
    parms: &[],
    returns: 0,
    fields: &[
        "owner",
        "clipgroup",
        "lastpushtime",
        "velocity",
        "origin",
        "solid",
        "takedamage",
        "cnt",
        "projectiledeathtype",
        "realowner",
        "dmg",
        "lip",
        "dmg_edge",
        "dmg_radius",
        "dmg_force",
    ],
    globals: &[
        "self",
        "other",
        "time",
        "trace_plane_normal",
        "trace_ent",
        "DAMAGE_NO",
        "g_balance_crylink_primary_link_explode",
        "g_balance_crylink_secondary_link_explode",
        "trace_fraction",
        "world",
    ],
    calls: &[
        "plugin_chain_projectile_touch_handle",
        "setorigin",
        "projectile_no_impact_check",
        "stdproc_remove",
        "projectile_update_next_frame",
        "weapon_crylink_projectile_link_explode",
        "projectile_explode",
        "damage_radius",
    ],
    strings: &[],
    run: RuleRun::Acts(weapon_crylink_touch),
};

/// `void(void)`, `self` the bolt, `other` what it touched.
fn weapon_crylink_touch(env: &mut RuleEnv, _: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    const TAKEDAMAGE: usize = 6;
    const CNT: usize = 7;
    const DEATHTYPE: usize = 8;
    const REALOWNER: usize = 9;
    const DMG: usize = 10;
    const LIP: usize = 11;
    const DMG_EDGE: usize = 12;
    const DMG_RADIUS: usize = 13;
    const DMG_FORCE: usize = 14;
    const OWNER: usize = 0;
    const G_SELF: usize = 0;
    const G_OTHER: usize = 1;
    const G_DAMAGE_NO: usize = 5;
    const G_PRIMARY_LINK: usize = 6;
    const G_SECONDARY_LINK: usize = 7;
    const G_FRACTION: usize = 8;
    const G_WORLD: usize = 9;
    const F_LINK_EXPLODE: usize = 5;
    const F_EXPLODE: usize = 6;
    const F_RADIUS: usize = 7;
    /// `HITTYPE_SECONDARY`, `HITTYPE_BOUNCE`, `EFFECT_IMPACT_CRYLINK_BIG`.
    const SECONDARY: i32 = 256;
    const BOUNCE: i32 = 1024;
    const IMPACT_BIG: f32 = 11.0;

    if !projectile_touch(env)? {
        return Ok(Some([env.vm.globals[0]; 3]));
    }
    let (me, other) = (env.global(G_SELF), env.global(G_OTHER));
    let hurt = Vm::truth(other) && env.field_float(other, TAKEDAMAGE)? != env.global_float(G_DAMAGE_NO);
    if hurt || env.field_float(me, CNT)? <= 0.0 {
        if hurt {
            let secondary = bitand(env.field_float(me, DEATHTYPE)?, SECONDARY) != 0.0;
            let link = if secondary { G_SECONDARY_LINK } else { G_PRIMARY_LINK };
            if Vm::truth(env.global(link)) {
                env.call(F_LINK_EXPLODE, &[[env.global(G_FRACTION), 0, 0]])?;
            }
        }
        env.call(F_EXPLODE, &[])?;
        return Ok(Some([env.vm.globals[0]; 3]));
    }
    let lip = env.field_float(me, LIP)?;
    let args = [
        ent(me),
        [env.field(me, REALOWNER)?, 0, 0],
        arg(env.field_float(me, DMG)? * lip),
        arg(env.field_float(me, DMG_EDGE)? * lip),
        [env.field(me, DMG_RADIUS)?, 0, 0],
        ent(env.global(G_WORLD)),
        arg(env.field_float(me, DMG_FORCE)? * lip),
        arg(IMPACT_BIG),
        [env.field(me, DEATHTYPE)?, 0, 0],
        ent(other),
    ];
    env.call(F_RADIUS, &args)?;
    let me = env.global(G_SELF);
    env.set_field_float(me, CNT, env.field_float(me, CNT)? - 1.0)?;
    env.set_field(me, OWNER, env.global(G_WORLD))?;
    env.set_field_float(me, DEATHTYPE, bitor(env.field_float(me, DEATHTYPE)?, BOUNCE))?;
    Ok(Some([env.vm.globals[0]; 3]))
}

/// `weapon_crylink_velocity_change` (`server/weapon/crylink.qc`), a
/// spread crylink bolt turned straight ahead after
/// `g_balance_crylink_*_spread_time`, unless it has bounced, then left
/// to its lifetime. Switched by `sv_rust_weapon_crylink_attack`.
pub(super) const WEAPON_CRYLINK_VELOCITY_CHANGE: Rule = Rule {
    function: "weapon_crylink_velocity_change",
    cvar: "sv_rust_weapon_crylink_attack",
    code: 0x98d8f003d2f6dc17,
    parms: &[],
    returns: 0,
    fields: &["projectiledeathtype", "velocity", "movedir", "nextthink", "delay", "think"],
    globals: &["self", "world"],
    calls: &["warpzone_refsys_transform_velocity", "projectile_update", "stdproc_remove"],
    strings: &[],
    run: RuleRun::Acts(weapon_crylink_velocity_change),
};

/// `void(void)`, `self` the bolt.
fn weapon_crylink_velocity_change(env: &mut RuleEnv, _: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    const DEATHTYPE: usize = 0;
    const VELOCITY: usize = 1;
    const MOVEDIR: usize = 2;
    const NEXTTHINK: usize = 3;
    const DELAY: usize = 4;
    const THINK: usize = 5;
    const G_SELF: usize = 0;
    const G_WORLD: usize = 1;
    const F_TRANSFORM: usize = 0;
    const F_UPDATE: usize = 1;
    const F_REMOVE: usize = 2;
    /// `HITTYPE_BOUNCE`.
    const BOUNCE: i32 = 1024;

    let me = env.global(G_SELF);
    if bitand(env.field_float(me, DEATHTYPE)?, BOUNCE) == 0.0 {
        let args = [ent(env.global(G_WORLD)), ent(me), vec3(env.field_vec(me, MOVEDIR)?)];
        let v = env.call(F_TRANSFORM, &args)?;
        // Stored on the `self` taken before the call, as the program does.
        env.set_field_vec(me, VELOCITY, v.map(f32::from_bits))?;
        env.call(F_UPDATE, &[ent(env.global(G_SELF))])?;
    }
    let me = env.global(G_SELF);
    env.set_field(me, NEXTTHINK, env.field(me, DELAY)?)?;
    env.set_field(me, THINK, env.function(F_REMOVE))?;
    Ok(Some([env.vm.globals[0]; 3]))
}

/// `weapon_crylink_attack` (`server/weapon/crylink.qc`), the crylink's
/// primary: the cells, the shot, the muzzle flash, then
/// `g_balance_crylink_primary_shots` bolts in a star around the middle
/// one, linked in a ring, each bouncing `_bounces` times, turned straight
/// after `_spread_time` when set. Switched by
/// `sv_rust_weapon_crylink_attack`.
pub(super) const WEAPON_CRYLINK_ATTACK: Rule = Rule {
    function: "weapon_crylink_attack",
    cvar: "sv_rust_weapon_crylink_attack",
    code: 0xd87b98f0e9ca05f1,
    parms: &[],
    returns: 0,
    fields: &["items", "ammo_cells", "enemy", "aiment", "lip", "velocity", "touch", "think", "nextthink", "movedir", "delay", "cnt", "entremove"],
    globals: &[
        "self",
        "time",
        "v_forward",
        "v_right",
        "v_up",
        "weapon_shotorg",
        "weapon_shotorg_visual",
        "weapon_shotdir",
        "g_sideview",
        "g_balance_crylink_primary_ammo",
        "g_balance_crylink_primary_recoil",
        "g_balance_crylink_primary_shots",
        "g_balance_crylink_primary_damage",
        "g_balance_crylink_primary_edgedamage",
        "g_balance_crylink_primary_radius",
        "g_balance_crylink_primary_force",
        "g_balance_crylink_primary_bouncedamagefactor",
        "g_balance_crylink_primary_spread",
        "g_balance_crylink_primary_speed",
        "g_balance_crylink_primary_middle_lifetime",
        "g_balance_crylink_primary_star_lifetime",
        "g_balance_crylink_primary_spread_time",
        "g_balance_crylink_primary_bounces",
        "g_balance_crylink_secondary_ammo",
        "g_balance_crylink_secondary_recoil",
        "g_balance_crylink_secondary_shots",
        "g_balance_crylink_secondary_damage",
        "g_balance_crylink_secondary_edgedamage",
        "g_balance_crylink_secondary_radius",
        "g_balance_crylink_secondary_force",
        "g_balance_crylink_secondary_bouncedamagefactor",
        "g_balance_crylink_secondary_spread",
        "g_balance_crylink_secondary_speed",
        "g_balance_crylink_secondary_middle_lifetime",
        "g_balance_crylink_secondary_line_lifetime",
        "g_balance_crylink_secondary_spread_time",
        "g_balance_crylink_secondary_bounces",
    ],
    calls: &[
        "weapon_setup_shotdir",
        "particleeffectnum",
        "pointparticles",
        "spawn",
        "projectile",
        "projectile_setup",
        "makevectors",
        "weapon_setup_projectile_velocity",
        "weapon_crylink_touch",
        "stdproc_remove",
        "weapon_crylink_velocity_change",
        "weapon_crylink_projectile_link_remove",
        "remove",
    ],
    strings: &["weapons/crylink_fire.wav", "crylink_muzzleflash", "weapons/crylink_fire2.wav"],
    run: RuleRun::Acts(weapon_crylink_attack),
};

/// `weapon_crylink_attack2` (`server/weapon/crylink.qc`), the crylink's
/// secondary: as the primary with the `g_balance_crylink_secondary_*`
/// settings, its bolts in a line across (upwards with `g_sideview`),
/// the middle one living `_middle_lifetime`. Switched by
/// `sv_rust_weapon_crylink_attack`.
pub(super) const WEAPON_CRYLINK_ATTACK2: Rule = Rule {
    function: "weapon_crylink_attack2",
    code: 0x568abe048b7da9a8,
    run: RuleRun::Acts(weapon_crylink_attack2),
    ..WEAPON_CRYLINK_ATTACK
};

/// `void(void)`, `self` the player.
fn weapon_crylink_attack(env: &mut RuleEnv, _: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    crylink_attack(env, false)
}

/// `void(void)`, `self` the player.
fn weapon_crylink_attack2(env: &mut RuleEnv, _: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    crylink_attack(env, true)
}

/// Both crylink attacks, the program's two copies of one loop.
fn crylink_attack(env: &mut RuleEnv, secondary: bool) -> anyhow::Result<Option<[u32; 3]>> {
    const ITEMS: usize = 0;
    const AMMO_CELLS: usize = 1;
    const ENEMY: usize = 2;
    const AIMENT: usize = 3;
    const LIP: usize = 4;
    const VELOCITY: usize = 5;
    const TOUCH: usize = 6;
    const THINK: usize = 7;
    const NEXTTHINK: usize = 8;
    const MOVEDIR: usize = 9;
    const DELAY: usize = 10;
    const CNT: usize = 11;
    const ENTREMOVE: usize = 12;
    const G_SELF: usize = 0;
    const G_TIME: usize = 1;
    const G_V_FORWARD: usize = 2;
    const G_V_RIGHT: usize = 3;
    const G_V_UP: usize = 4;
    const G_SHOTORG: usize = 5;
    const G_SHOTORG_VISUAL: usize = 6;
    const G_SHOTDIR: usize = 7;
    const G_SIDEVIEW: usize = 8;
    /// The primary's settings, the secondary's 14 globals further.
    const G_PRIMARY: usize = 9;
    const AMMO: usize = 0;
    const RECOIL: usize = 1;
    const SHOTS: usize = 2;
    const DAMAGE: usize = 3;
    const EDGEDAMAGE: usize = 4;
    const RADIUS: usize = 5;
    const FORCE: usize = 6;
    const BOUNCEFACTOR: usize = 7;
    const SPREAD: usize = 8;
    const SPEED: usize = 9;
    const MIDDLE_LIFETIME: usize = 10;
    /// `_star_lifetime` or `_line_lifetime`.
    const LIFETIME: usize = 11;
    const SPREAD_TIME: usize = 12;
    const BOUNCES: usize = 13;
    const F_SHOTDIR: usize = 0;
    const F_EFFECTNUM: usize = 1;
    const F_POINTPARTICLES: usize = 2;
    const F_SPAWN: usize = 3;
    const F_PROJECTILE: usize = 4;
    const F_SETUP: usize = 5;
    const F_MAKEVECTORS: usize = 6;
    const F_SETUP_VELOCITY: usize = 7;
    const F_TOUCH: usize = 8;
    const F_REMOVE_SELF: usize = 9;
    const F_VELOCITY_CHANGE: usize = 10;
    const F_LINK_REMOVE: usize = 11;
    const F_REMOVE: usize = 12;
    const S_FIRE: usize = 0;
    const S_MUZZLE: usize = 1;
    const S_FIRE2: usize = 2;
    /// `ITEM_UNLIMITED_WEAPON_AMMO`, `PROJECTILE_CRYLINK`,
    /// `EFFECT_IMPACT_CRYLINK_BIG`, `EFFECT_IMPACT_CRYLINK`,
    /// `WEAPON_CRYLINK`, `HITTYPE_SECONDARY`, `VM_MOVETYPE_BOUNCEMISSILE`,
    /// `VM_MOVETYPE_FLY`.
    const UNLIMITED_AMMO: i32 = 1;
    const PROJECTILE_CRYLINK: f32 = 4.0;
    const IMPACT_BIG: f32 = 11.0;
    const IMPACT: f32 = 10.0;
    const WEAPON_CRYLINK: f32 = 6.0;
    const SECONDARY: i32 = 256;
    const BOUNCEMISSILE: f32 = 11.0;
    const FLY: f32 = 5.0;
    let base = if secondary { G_PRIMARY + 14 } else { G_PRIMARY };
    let s = |env: &RuleEnv, k: usize| env.global_float(base + k);
    let g = |env: &RuleEnv, k: usize| [env.global(base + k), 0, 0];

    let me = env.global(G_SELF);
    if bitand(env.field_float(me, ITEMS)?, UNLIMITED_AMMO) == 0.0 {
        env.set_field_float(me, AMMO_CELLS, env.field_float(me, AMMO_CELLS)? - s(env, AMMO))?;
    }
    let me = env.global(G_SELF);
    let fire = env.string(if secondary { S_FIRE2 } else { S_FIRE });
    env.call(F_SHOTDIR, &[ent(me), vec3(env.global_vec(G_V_FORWARD)), g(env, RECOIL), fire, g(env, SHOTS)])?;
    // The primary's star is spread along the shot's own axes.
    let (right, up) = (env.global_vec(G_V_RIGHT), env.global_vec(G_V_UP));
    let muzzle = env.call(F_EFFECTNUM, &[env.string(S_MUZZLE)])?;
    let dir = env.global_vec(G_SHOTDIR).map(|x| x * 1000.0);
    env.call(F_POINTPARTICLES, &[muzzle, vec3(env.global_vec(G_SHOTORG_VISUAL)), vec3(dir), g(env, SHOTS)])?;
    // A stand-in first link, removed once the ring is closed.
    let tmp = env.call(F_SPAWN, &[])?[0];
    let (mut prev, mut proj) = (tmp, 0);
    let mut counter = 0.0f32;
    while counter < s(env, SHOTS) {
        let me = env.global(G_SELF);
        proj = env.call(F_PROJECTILE, &[arg(1.0), arg(PROJECTILE_CRYLINK), arg(1.0), ent(me)])?[0];
        env.set_field(proj, ENEMY, prev)?;
        env.set_field(prev, AIMENT, proj)?;
        let (impact, deathtype) = if secondary {
            (IMPACT, bitor(WEAPON_CRYLINK, SECONDARY))
        } else {
            (IMPACT_BIG, WEAPON_CRYLINK)
        };
        let movetype = if Vm::truth(env.global(base + BOUNCEFACTOR)) { BOUNCEMISSILE } else { FLY };
        let args = [
            ent(proj),
            vec3(env.global_vec(G_SHOTORG)),
            arg(impact),
            arg(deathtype),
            g(env, DAMAGE),
            g(env, EDGEDAMAGE),
            g(env, RADIUS),
            g(env, FORCE),
            arg(0.0),
            arg(movetype),
        ];
        env.call(F_SETUP, &args)?;
        env.set_field(proj, LIP, env.global(base + BOUNCEFACTOR))?;
        let (speed, spread, shotdir) = (s(env, SPEED), s(env, SPREAD), env.global_vec(G_SHOTDIR));
        let velocity = if secondary {
            // A line across, the middle bolt straight ahead.
            let f = qdiv(counter + 0.5, s(env, SHOTS)) * 2.0 - 1.0;
            let across = env.global_vec(if Vm::truth(env.global(G_SIDEVIEW)) { G_V_UP } else { G_V_RIGHT });
            [0, 1, 2].map(|k| (shotdir[k] + f * across[k] * spread) * speed)
        } else {
            // A star around the middle bolt: a circle's point for each.
            let (mut sy, mut sz) = (0.0f32, 0.0f32);
            if counter != 0.0 {
                let a = 0.75 + qdiv(counter - 0.5, s(env, SHOTS) - 1.0);
                env.call(F_MAKEVECTORS, &[vec3([0.0 * a, 360.0 * a, 0.0 * a])])?;
                let forward = env.global_vec(G_V_FORWARD);
                (sy, sz) = (forward[0], forward[1]);
            }
            let (sy, sz) = (sy * spread, sz * spread);
            [0, 1, 2].map(|k| (shotdir[k] + right[k] * sy + up[k] * sz) * speed)
        };
        env.set_field_vec(proj, VELOCITY, velocity)?;
        env.call(F_SETUP_VELOCITY, &[ent(proj)])?;
        env.set_field(proj, TOUCH, env.function(F_TOUCH))?;
        env.set_field(proj, THINK, env.function(F_REMOVE_SELF))?;
        let middle = if secondary { counter == (s(env, SHOTS) - 1.0) * 0.5 } else { counter == 0.0 };
        let lifetime = s(env, if middle { MIDDLE_LIFETIME } else { LIFETIME });
        env.set_field_float(proj, NEXTTHINK, env.global_float(G_TIME) + lifetime)?;
        if Vm::truth(env.global(base + SPREAD_TIME)) {
            let (dir, speed) = (env.global_vec(G_SHOTDIR), s(env, SPEED));
            env.set_field_vec(proj, MOVEDIR, dir.map(|x| x * speed))?;
            env.set_field(proj, DELAY, env.field(proj, NEXTTHINK)?)?;
            env.set_field_float(proj, NEXTTHINK, env.global_float(G_TIME) + s(env, SPREAD_TIME))?;
            env.set_field(proj, THINK, env.function(F_VELOCITY_CHANGE))?;
        }
        env.set_field(proj, CNT, env.global(base + BOUNCES))?;
        env.set_field(proj, ENTREMOVE, env.function(F_LINK_REMOVE))?;
        counter += 1.0;
        prev = proj;
    }
    // The ring closed: the last bolt and the first linked together.
    let first = env.field(tmp, AIMENT)?;
    env.set_field(first, ENEMY, proj)?;
    env.set_field(proj, AIMENT, env.field(tmp, AIMENT)?)?;
    env.call(F_REMOVE, &[ent(tmp)])?;
    Ok(Some([env.vm.globals[0]; 3]))
}

/// `projectile_update` (`server/projectile.qc`), a projectile's new
/// origin sent to the clients (`SendFlags` bit 1), when it is sent as a
/// projectile. Switched by `sv_rust_projectile_update`, with the other
/// `projectile_update_*`.
pub(super) const PROJECTILE_UPDATE: Rule = Rule {
    function: "projectile_update",
    cvar: "sv_rust_projectile_update",
    code: 0xf3c2c30595037d03,
    parms: &[1],
    returns: 0,
    fields: &["SendEntity", "SendFlags", "csqcprojectile_sendangles", "csqcprojectile_type"],
    globals: &[],
    calls: &["projectile_send"],
    strings: &[],
    run: RuleRun::Acts(projectile_update),
};

/// `void(entity e)`.
fn projectile_update(env: &mut RuleEnv, args: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    projectile_send_flags(env, args[0][0], 1, None, false)?;
    Ok(Some([env.vm.globals[0]; 3]))
}

/// `projectile_update_angles` (`server/projectile.qc`), a projectile's
/// new angles sent (`SendFlags` bit 4). Switched by
/// `sv_rust_projectile_update`.
pub(super) const PROJECTILE_UPDATE_ANGLES: Rule = Rule {
    function: "projectile_update_angles",
    code: 0x2b682d783b8027b6,
    run: RuleRun::Acts(projectile_update_angles),
    ..PROJECTILE_UPDATE
};

/// `void(entity e)`.
fn projectile_update_angles(env: &mut RuleEnv, args: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    projectile_send_flags(env, args[0][0], 4, None, true)?;
    Ok(Some([env.vm.globals[0]; 3]))
}

/// `projectile_update_with_type` (`server/projectile.qc`), a projectile
/// sent again whole as another kind `t` (`SendFlags` bits 1 and 2).
/// Switched by `sv_rust_projectile_update`.
pub(super) const PROJECTILE_UPDATE_WITH_TYPE: Rule = Rule {
    function: "projectile_update_with_type",
    code: 0x7fba3c7c683097b4,
    parms: &[1, 1],
    run: RuleRun::Acts(projectile_update_with_type),
    ..PROJECTILE_UPDATE
};

/// `void(entity e, float t)`.
fn projectile_update_with_type(env: &mut RuleEnv, args: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    projectile_send_flags(env, args[0][0], 3, Some(args[1][0]), false)?;
    Ok(Some([env.vm.globals[0]; 3]))
}

/// What the three `projectile_update*` share, on a rule with
/// `PROJECTILE_UPDATE`'s lists: when `e` is sent as a projectile, its
/// kind set to `kind` first, then `bits` added to its `SendFlags`, then
/// its angles marked to be sent with `angles`.
fn projectile_send_flags(env: &mut RuleEnv, e: u32, bits: i32, kind: Option<u32>, angles: bool) -> anyhow::Result<()> {
    const SENDENTITY: usize = 0;
    const SENDFLAGS: usize = 1;
    const SENDANGLES: usize = 2;
    const KIND: usize = 3;
    const F_SEND: usize = 0;
    if env.field(e, SENDENTITY)? != env.function(F_SEND) {
        return Ok(());
    }
    if let Some(kind) = kind {
        env.set_field(e, KIND, kind)?;
    }
    env.set_field_float(e, SENDFLAGS, bitor(env.field_float(e, SENDFLAGS)?, bits))?;
    if angles {
        env.set_field_float(e, SENDANGLES, 1.0)?;
    }
    Ok(())
}

/// `projectile_update_next_frame` (`server/projectile.qc`), a projectile
/// sent again at the next frame: its think put aside for
/// `projectile_update_think`, unless already. Switched by
/// `sv_rust_projectile_update`.
pub(super) const PROJECTILE_UPDATE_NEXT_FRAME: Rule = Rule {
    function: "projectile_update_next_frame",
    cvar: "sv_rust_projectile_update",
    code: 0x4e57214e9e097104,
    parms: &[1],
    returns: 0,
    fields: &["SendEntity", "think", "csqcprojectile_oldthink", "csqcprojectile_oldnextthink", "nextthink"],
    globals: &["self", "time"],
    calls: &["projectile_send", "projectile_update_think", "projectile_update", "max"],
    strings: &[],
    run: RuleRun::Acts(projectile_update_next_frame),
};

/// `void(entity e)`.
fn projectile_update_next_frame(env: &mut RuleEnv, args: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    const SENDENTITY: usize = 0;
    const THINK: usize = 1;
    const OLDTHINK: usize = 2;
    const OLDNEXTTHINK: usize = 3;
    const NEXTTHINK: usize = 4;
    const G_TIME: usize = 1;
    const F_SEND: usize = 0;
    const F_UPDATE_THINK: usize = 1;
    let e = args[0][0];
    if env.field(e, SENDENTITY)? == env.function(F_SEND) && env.field(e, THINK)? != env.function(F_UPDATE_THINK) {
        env.set_field(e, OLDTHINK, env.field(e, THINK)?)?;
        env.set_field(e, OLDNEXTTHINK, env.field(e, NEXTTHINK)?)?;
        env.set_field(e, THINK, env.function(F_UPDATE_THINK))?;
        env.set_field(e, NEXTTHINK, env.global(G_TIME))?;
    }
    Ok(Some([env.vm.globals[0]; 3]))
}

/// `projectile_update_think` (`server/projectile.qc`), the think a
/// projectile was given to be sent again: sent, then its own think put
/// back, run now when it was already due, else at its time (or now).
/// Switched by `sv_rust_projectile_update`.
pub(super) const PROJECTILE_UPDATE_THINK: Rule = Rule {
    function: "projectile_update_think",
    code: 0x1ba0a3fdd64dab80,
    parms: &[],
    run: RuleRun::Acts(projectile_update_think),
    ..PROJECTILE_UPDATE_NEXT_FRAME
};

/// `void()`, `self` the projectile.
fn projectile_update_think(env: &mut RuleEnv, _: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    const THINK: usize = 1;
    const OLDTHINK: usize = 2;
    const OLDNEXTTHINK: usize = 3;
    const NEXTTHINK: usize = 4;
    const G_SELF: usize = 0;
    const G_TIME: usize = 1;
    const F_UPDATE: usize = 2;
    const F_MAX: usize = 3;
    env.call(F_UPDATE, &[ent(env.global(G_SELF))])?;
    let me = env.global(G_SELF);
    env.set_field(me, THINK, env.field(me, OLDTHINK)?)?;
    let old = env.field_float(me, OLDNEXTTHINK)?;
    if old != 0.0 && old < env.global_float(G_TIME) {
        env.set_field_float(me, NEXTTHINK, 0.0)?;
        let think = env.field(me, THINK)?;
        env.call_function(think as usize, &[])?;
        return Ok(Some([env.vm.globals[0]; 3]));
    }
    let next = env.call(F_MAX, &[[env.global(G_TIME), 0, 0], [env.field(me, OLDNEXTTHINK)?, 0, 0]])?;
    // Stored on the `self` taken before the call, as the program does.
    env.set_field(me, NEXTTHINK, next[0])?;
    Ok(Some([env.vm.globals[0]; 3]))
}

/// `weapon_setup_projectile_velocity` (`server/weapon.qc`), a missile's
/// launch speed: its own velocity scaled by `g_weaponspeedfactor` and
/// combined with its owner's (`weapon_calculate_projectile_velocity`, by
/// `g_projectiles_newton_style`), and gravity for a tossed or bouncing
/// one with none. An unowned missile is the program's error. Switched by
/// `sv_rust_weapon_setup_projectile_velocity`, with the calculation.
pub(super) const WEAPON_SETUP_PROJECTILE_VELOCITY: Rule = Rule {
    function: "weapon_setup_projectile_velocity",
    cvar: "sv_rust_weapon_setup_projectile_velocity",
    code: 0x7fb6e213e69b7be4,
    parms: &[1],
    returns: 0,
    fields: &["owner", "velocity", "gravity", "movetype"],
    globals: &[],
    calls: &["error", "weapon_calculate_projectile_velocity"],
    strings: &["Unowned missile"],
    run: RuleRun::Acts(weapon_setup_projectile_velocity),
};

/// `void(entity missile)`.
fn weapon_setup_projectile_velocity(env: &mut RuleEnv, args: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    const OWNER: usize = 0;
    const VELOCITY: usize = 1;
    const GRAVITY: usize = 2;
    const MOVETYPE: usize = 3;
    const F_ERROR: usize = 0;
    const F_CALCULATE: usize = 1;
    const S_UNOWNED: usize = 0;
    /// `VM_MOVETYPE_TOSS`, `VM_MOVETYPE_BOUNCE`.
    const TOSS: f32 = 6.0;
    const BOUNCE: f32 = 10.0;
    let missile = args[0][0];
    if !Vm::truth(env.field(missile, OWNER)?) {
        env.call(F_ERROR, &[env.string(S_UNOWNED)])?;
    }
    let owner = env.field(missile, OWNER)?;
    let args = [vec3(env.field_vec(owner, VELOCITY)?), vec3(env.field_vec(missile, VELOCITY)?)];
    let v = env.call(F_CALCULATE, &args)?;
    env.set_field_vec(missile, VELOCITY, v.map(f32::from_bits))?;
    if Vm::truth(env.field(missile, GRAVITY)?) {
        return Ok(Some([env.vm.globals[0]; 3]));
    }
    let movetype = env.field_float(missile, MOVETYPE)?;
    if movetype == TOSS || movetype == BOUNCE {
        env.set_field_float(missile, GRAVITY, 1.0)?;
    }
    Ok(Some([env.vm.globals[0]; 3]))
}

/// `weapon_calculate_projectile_velocity` (`server/weapon.qc`), a
/// missile's velocity `mvelocity` (scaled by `g_weaponspeedfactor`)
/// combined with its shooter's `pvelocity` by
/// `g_projectiles_newton_style`: 0 (or an unknown style) ignores the
/// shooter, 1 adds it, 2 keeps the direction with the speed it would
/// have relative to the shooter, 3 adds the shooter's speed along it; 2
/// and 3 bounded by `g_projectiles_newton_style_2_minfactor` and
/// `_maxfactor` of its own speed. Switched by
/// `sv_rust_weapon_setup_projectile_velocity`.
pub(super) const WEAPON_CALCULATE_PROJECTILE_VELOCITY: Rule = Rule {
    function: "weapon_calculate_projectile_velocity",
    cvar: "sv_rust_weapon_setup_projectile_velocity",
    code: 0xf20d18ca0bbcd9b5,
    parms: &[3, 3],
    returns: 3,
    fields: &[],
    globals: &["g_weaponspeedfactor", "g_projectiles_newton_style", "g_projectiles_newton_style_2_minfactor", "g_projectiles_newton_style_2_maxfactor"],
    calls: &["normalize", "vlen", "max", "sqrt", "bound"],
    strings: &[],
    run: RuleRun::Acts(weapon_calculate_projectile_velocity),
};

/// `vector(vector pvelocity, vector mvelocity)`.
fn weapon_calculate_projectile_velocity(env: &mut RuleEnv, args: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    const G_SPEEDFACTOR: usize = 0;
    const G_STYLE: usize = 1;
    const G_MINFACTOR: usize = 2;
    const G_MAXFACTOR: usize = 3;
    const F_NORMALIZE: usize = 0;
    const F_VLEN: usize = 1;
    const F_MAX: usize = 2;
    const F_SQRT: usize = 3;
    const F_BOUND: usize = 4;
    let float = |r: [u32; 3]| f32::from_bits(r[0]);
    let dot = |a: [f32; 3], b: [f32; 3]| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
    let pvelocity = args[0].map(f32::from_bits);
    let factor = env.global_float(G_SPEEDFACTOR);
    let mvelocity = args[1].map(|x| f32::from_bits(x) * factor);
    let mdirection = env.call(F_NORMALIZE, &[vec3(mvelocity)])?.map(f32::from_bits);
    let mspeed = float(env.call(F_VLEN, &[vec3(mvelocity)])?);
    let style = env.global_float(G_STYLE);
    let bounded = |env: &mut RuleEnv, outspeed: f32| -> anyhow::Result<[f32; 3]> {
        let (min, max) = (mspeed * env.global_float(G_MINFACTOR), mspeed * env.global_float(G_MAXFACTOR));
        let outspeed = float(env.call(F_BOUND, &[arg(min), arg(outspeed), arg(max)])?);
        Ok(mdirection.map(|x| x * outspeed))
    };
    let out = if style == 0.0 {
        mvelocity
    } else if style == 1.0 {
        [0, 1, 2].map(|k| pvelocity[k] + mvelocity[k])
    } else if style == 2.0 {
        let pcos = dot(pvelocity, mdirection);
        let pspeed = float(env.call(F_VLEN, &[vec3(pvelocity)])?);
        let under = mspeed * mspeed - pspeed * pspeed + pcos * pcos;
        let under = env.call(F_MAX, &[arg(0.0), arg(under)])?;
        let outspeed = pcos + float(env.call(F_SQRT, &[under])?);
        bounded(env, outspeed)?
    } else if style == 3.0 {
        let outspeed = mspeed + dot(mdirection, pvelocity);
        bounded(env, outspeed)?
    } else {
        mvelocity
    };
    Ok(Some(out.map(f32::to_bits)))
}

/// `weapon_score_fires` (`server/weapon/score.qc`), the shots of a
/// weapon counted for its accuracy (`bullets_fired`, the
/// `maxdamage_fired` stat), and its best-weapon score updated when it is
/// the player's best (`g_score_bestweapon`); not in warmup nor before the
/// match. Switched by `sv_rust_weapon_score`.
pub(super) const WEAPON_SCORE_FIRES: Rule = Rule {
    function: "weapon_score_fires",
    cvar: "sv_rust_weapon_score",
    code: 0xf0986900ec683e62,
    parms: &[1, 1, 1],
    returns: 0,
    fields: &["maxdamage_fired", "scorekeeper", "deadflag", "iscreature", "team", "damage_hits"],
    globals: &["warmup_active", "time", "map_starttime", "g_score_bestweapon", "WEAPON_SCORE", "team_teams", "DEAD_NO"],
    calls: &["bullets_fired##GETFP", "bullets_hit##GETFP", "actual_damage##GETFP", "scores##GETFP", "rint", "score_player_set"],
    strings: &[],
    run: RuleRun::Acts(weapon_score_fires),
};

/// `weapon_score_hits` (`server/weapon/score.qc`), a hit counted for a
/// weapon's accuracy (`bullets_hit`, `actual_damage`, the `damage_hits`
/// stat) when the target is a living creature other than the attacker
/// and not a team mate; the best-weapon score updated when this weapon
/// has done the most damage. Not in warmup nor before the match.
/// Switched by `sv_rust_weapon_score`.
pub(super) const WEAPON_SCORE_HITS: Rule = Rule {
    function: "weapon_score_hits",
    code: 0x00d603755734c936,
    parms: &[1, 1, 1, 1, 1],
    run: RuleRun::Acts(weapon_score_hits),
    ..WEAPON_SCORE_FIRES
};

mod score {
    pub const MAXDAMAGE_FIRED: usize = 0;
    pub const SCOREKEEPER: usize = 1;
    pub const DEADFLAG: usize = 2;
    pub const ISCREATURE: usize = 3;
    pub const TEAM: usize = 4;
    pub const DAMAGE_HITS: usize = 5;
    pub const G_WARMUP: usize = 0;
    pub const G_TIME: usize = 1;
    pub const G_STARTTIME: usize = 2;
    pub const G_BESTWEAPON: usize = 3;
    pub const G_WEAPON_SCORE: usize = 4;
    pub const G_TEAMS: usize = 5;
    pub const G_DEAD_NO: usize = 6;
    pub const F_FIRED: usize = 0;
    pub const F_HIT: usize = 1;
    pub const F_DAMAGE: usize = 2;
    pub const F_SCORES: usize = 3;
    pub const F_RINT: usize = 4;
    pub const F_SET: usize = 5;
    /// `DEATH_SPECIAL_START`, `DEATH_WEAPONMASK`, `WEAPON_FIRST`, the
    /// last weapon (`WEAPON_COUNT_EXTRA` - 1).
    pub const SPECIAL_START: f32 = 10000.0;
    pub const WEAPONMASK: i32 = 255;
    pub const FIRST: f32 = 1.0;
    pub const LAST: f32 = 39.0;
}

/// `DEATH_WEAPONOF(deathtype)`: the weapon of a death type, 0 for the
/// special deaths.
fn death_weaponof(deathtype: f32) -> f32 {
    if deathtype >= score::SPECIAL_START { 0.0 } else { bitand(deathtype, score::WEAPONMASK) }
}

/// `e.(array[index])` for a field array, its field found by the
/// program's `##GETFP` function `getfp` (one of `score`'s `F_*`).
fn field_array(env: &mut RuleEnv, getfp: usize, e: u32, index: f32) -> anyhow::Result<f32> {
    let ofs = env.call(getfp, &[arg(index)])?[0];
    let v = env.field_by_ofs(e, ofs)?.ok_or_else(|| anyhow::anyhow!("a field array read past the fields"))?;
    Ok(f32::from_bits(v))
}

/// `e.(array[index]) = v`, as `field_array`.
fn set_field_array(env: &mut RuleEnv, getfp: usize, e: u32, index: f32, v: f32) -> anyhow::Result<()> {
    let ofs = env.call(getfp, &[arg(index)])?[0];
    env.set_field_by_ofs(e, ofs, v.to_bits())
}

/// `void(entity attacker, float deathtype, float shots)`.
fn weapon_score_fires(env: &mut RuleEnv, args: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    use score::*;
    let attacker = args[0][0];
    let (deathtype, shots) = (f32::from_bits(args[1][0]), f32::from_bits(args[2][0]));
    let w = death_weaponof(deathtype);
    // `!(time >= start)`, not `time < start`: a NaN counts nothing.
    #[allow(clippy::neg_cmp_op_on_partial_ord)]
    if Vm::truth(env.global(G_WARMUP)) || !(env.global_float(G_TIME) >= env.global_float(G_STARTTIME)) || !(FIRST..=LAST).contains(&w) {
        return Ok(Some([env.vm.globals[0]; 3]));
    }
    let f = field_array(env, F_FIRED, attacker, w)? + shots;
    set_field_array(env, F_FIRED, attacker, w, f)?;
    let fired = field_array(env, F_FIRED, attacker, w)?;
    let r = f32::from_bits(env.call(F_RINT, &[arg(fired)])?[0]);
    env.set_field_float(attacker, MAXDAMAGE_FIRED, w + 64.0 * r)?;
    let s = env.field(attacker, SCOREKEEPER)?;
    if Vm::truth(env.global(G_BESTWEAPON)) && Vm::truth(s) {
        let best = bitand(field_array(env, F_SCORES, s, env.global_float(G_WEAPON_SCORE))?, 63);
        if w == best {
            let hit = field_array(env, F_HIT, attacker, w)?;
            let r = f32::from_bits(env.call(F_RINT, &[arg(qdiv(hit * 100.0, f))])?[0]);
            env.call(F_SET, &[ent(attacker), [env.global(G_WEAPON_SCORE), 0, 0], arg(r * 64.0 + w)])?;
        }
    }
    Ok(Some([env.vm.globals[0]; 3]))
}

/// `void(entity attacker, entity targ, float deathtype, float hits, float
/// _damage)`.
fn weapon_score_hits(env: &mut RuleEnv, args: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    use score::*;
    let (attacker, targ) = (args[0][0], args[1][0]);
    let [deathtype, hits, damage] = [2, 3, 4].map(|k| f32::from_bits(args[k][0]));
    let w = death_weaponof(deathtype);
    let counted = env.field_float(targ, DEADFLAG)? == env.global_float(G_DEAD_NO)
        && Vm::truth(env.field(targ, ISCREATURE)?)
        && targ != attacker
        && (env.global_float(G_TEAMS) == 0.0 || env.field_float(targ, TEAM)? != env.field_float(attacker, TEAM)?)
        && !Vm::truth(env.global(G_WARMUP))
        && env.global_float(G_TIME) >= env.global_float(G_STARTTIME)
        && (FIRST..=LAST).contains(&w);
    if !counted {
        return Ok(Some([env.vm.globals[0]; 3]));
    }
    let h = field_array(env, F_HIT, attacker, w)? + hits;
    set_field_array(env, F_HIT, attacker, w, h)?;
    let d = field_array(env, F_DAMAGE, attacker, w)? + damage;
    set_field_array(env, F_DAMAGE, attacker, w, d)?;
    let s = env.field(attacker, SCOREKEEPER)?;
    if Vm::truth(env.global(G_BESTWEAPON)) && Vm::truth(s) {
        let best = bitand(field_array(env, F_SCORES, s, env.global_float(G_WEAPON_SCORE))?, 63);
        if field_array(env, F_DAMAGE, attacker, best)? <= d {
            let h100 = h * 100.0;
            let fired = field_array(env, F_FIRED, attacker, w)?;
            let r = f32::from_bits(env.call(F_RINT, &[arg(qdiv(h100, fired))])?[0]);
            env.call(F_SET, &[ent(attacker), [env.global(G_WEAPON_SCORE), 0, 0], arg(r * 64.0 + w)])?;
        }
    }
    let hit = field_array(env, F_HIT, attacker, w)?;
    let r = f32::from_bits(env.call(F_RINT, &[arg(hit)])?[0]);
    env.set_field_float(attacker, DAMAGE_HITS, w + 64.0 * r)?;
    Ok(Some([env.vm.globals[0]; 3]))
}

/// What the weapon dispatchers (`weapon_laser`, `weapon_shotgun`, ...,
/// `float(float req)`) share. Each runs only the request
/// `WEAPON_REQUEST_THINK` (a player's weapon, every frame) in Rust; every
/// other request (the bots' aim, precaches, cvar caches, death messages,
/// ...) is left to the QuakeC with `Ok(None)` before anything changes.
mod dispatch {
    /// `WEAPON_REQUEST_THINK`, `WEAPON_FRAME_FIRE1`, `WEAPON_FRAME_FIRE2`,
    /// `WEAPON_STATE_READY`.
    pub const THINK: f32 = 2.0;
    pub const FIRE1: f32 = 0.0;
    pub const FIRE2: f32 = 1.0;
    pub const STATE_READY: f32 = 4.0;
    /// The first fields of a magazine weapon's rule.
    pub const SWITCHWEAPON: usize = 0;
    pub const WEAPON: usize = 1;
    pub const WEAPONENTITY: usize = 2;
    pub const STATE: usize = 3;
    pub const AMMOCLIP: usize = 4;
    /// The first global of every dispatcher rule.
    pub const G_SELF: usize = 0;
}

/// `self`'s button held, read through a field variable such as
/// `sg_buttonatck1` (global `k`), which `g_balance_*_swap_buttons` may
/// point at the other button.
fn dispatch_button(env: &RuleEnv, k: usize) -> anyhow::Result<bool> {
    let ofs = env.global(k);
    let v = env.field_by_ofs(env.global(dispatch::G_SELF), ofs)?.ok_or_else(|| anyhow::anyhow!("a button read past the fields"))?;
    Ok(Vm::truth(v))
}

/// `weapon_prepareattack(secondary, refire)` (call `prepare`) with the
/// global `refire` as it is now.
fn dispatch_prepare(env: &mut RuleEnv, prepare: usize, secondary: f32, refire: usize) -> anyhow::Result<bool> {
    Ok(Vm::truth(env.call(prepare, &[arg(secondary), [env.global(refire), 0, 0]])?[0]))
}

/// A dispatcher's death messages: for `WEAPON_REQUEST_SUICIDEMESSAGE`
/// (5) or `_KILLMESSAGE` (6), `weapon_deathtypestring` (the rule's global
/// after `weapon_deathtype`, `globals.0`) set to its string
/// `strings.1 + pick(...)`, `pick` given whether it is a kill and the
/// death's `HITTYPE_SECONDARY` (0x100), `_SPLASH` (0x200) and `_BOUNCE`
/// (0x400) bits; true then (the dispatcher returns `TRUE`).
fn dispatch_death_message(env: &mut RuleEnv, args: &[[u32; 3]], (g_deathtype, s_base): (usize, usize), pick: impl Fn(bool, bool, bool, bool) -> usize) -> anyhow::Result<bool> {
    let req = f32::from_bits(args[0][0]);
    if req != 5.0 && req != 6.0 {
        return Ok(false);
    }
    let deathtype = env.global_float(g_deathtype);
    let bit = |b: i32| bitand(deathtype, b) != 0.0;
    let k = pick(req == 6.0, bit(0x100), bit(0x200), bit(0x400));
    let text = env.string(s_base + k)[0];
    env.set_global(g_deathtype + 1, text);
    Ok(true)
}

/// `weapon_thinkf(frame, time, then)` (call `thinkf`), `time` the global
/// `animtime` as it is now, `then` a function value.
fn dispatch_thinkf(env: &mut RuleEnv, thinkf: usize, frame: f32, animtime: usize, then: u32) -> anyhow::Result<()> {
    env.call(thinkf, &[arg(frame), [env.global(animtime), 0, 0], [then, 0, 0]])?;
    Ok(())
}

/// A magazine weapon's think around its shots: a forced reload when the
/// magazine (`clip`, the weapon's own field) is below 0, or empty with a
/// button held (`held`), if the weapon is out and ready; otherwise the
/// shots (`fire`) when there is no magazine (global `magazine`) or a
/// round left; then `ammoclip`, the round count shown, from `clip`, -1
/// for none.
fn dispatch_magazine(
    env: &mut RuleEnv,
    clip: usize,
    magazine: usize,
    held: impl Fn(&RuleEnv) -> anyhow::Result<bool>,
    reload: usize,
    fire: impl FnOnce(&mut RuleEnv) -> anyhow::Result<()>,
) -> anyhow::Result<()> {
    use dispatch::*;
    let me = env.global(G_SELF);
    let mag = Vm::truth(env.global(magazine));
    let rounds = env.field(me, clip)?;
    if mag && (f32::from_bits(rounds) < 0.0 || (!Vm::truth(rounds) && held(env)?)) {
        if env.field_float(me, SWITCHWEAPON)? == env.field_float(me, WEAPON)? && env.field_float(env.field(me, WEAPONENTITY)?, STATE)? == STATE_READY {
            env.call(reload, &[])?;
        }
    } else if !mag || f32::from_bits(rounds) > 0.0 {
        fire(env)?;
    }
    if Vm::truth(env.global(magazine)) {
        let me = env.global(G_SELF);
        env.set_field(me, AMMOCLIP, env.field(me, clip)?)?;
        if env.field_float(me, AMMOCLIP)? <= 0.0 {
            env.set_field_float(me, AMMOCLIP, -1.0)?;
        }
    }
    Ok(())
}

/// `weapon_laser` (`server/weapon/laser.qc`), its think: a bolt for the
/// primary, a secondary bolt with `g_balance_laser_secondary`, else the
/// secondary button switches back to the previous weapon. Switched by
/// `sv_rust_weapon_think`, with the other dispatchers.
pub(super) const WEAPON_LASER: Rule = Rule {
    function: "weapon_laser",
    cvar: "sv_rust_weapon_think",
    code: 0x2dff8f698fa0f9f4,
    parms: &[1],
    returns: 1,
    fields: &["button0", "button3", "switchweapon", "cnt"],
    globals: &[
        "self",
        "g_balance_laser_primary_refire",
        "g_balance_laser_primary_animtime",
        "g_balance_laser_secondary",
        "g_balance_laser_secondary_refire",
        "g_balance_laser_secondary_animtime",
        "weapon_deathtype",
        "weapon_deathtypestring",
    ],
    calls: &["weapon_prepareattack", "weapon_thinkf", "weapon_ready", "weapon_laser_attack", "weapon_switch"],
    strings: &["lasered himself to hell", "was lasered to death by"],
    run: RuleRun::Acts(weapon_laser),
};

/// `float(float req)`, `self` the player.
fn weapon_laser(env: &mut RuleEnv, args: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    // The death messages (`WEAPON_REQUEST_SUICIDEMESSAGE`, `_KILLMESSAGE`).
    if dispatch_death_message(env, args, (6, 0), |kill, secondary, splash, bounce| {
        let _ = (secondary, splash, bounce);
        if kill { 1 } else { 0 }
    })? {
        return Ok(Some(arg(1.0)));
    }
    // Its other requests do nothing (setup, reload, reset, clear).
    if matches!(f32::from_bits(args[0][0]), 1.0 | 7.0 | 8.0 | 9.0) {
        return Ok(Some(arg(1.0)));
    }
    use dispatch::*;
    const BUTTON0: usize = 0;
    const BUTTON3: usize = 1;
    const SWITCHWEAPON_: usize = 2;
    const CNT: usize = 3;
    const G_P_REFIRE: usize = 1;
    const G_P_ANIMTIME: usize = 2;
    const G_SECONDARY: usize = 3;
    const G_S_REFIRE: usize = 4;
    const G_S_ANIMTIME: usize = 5;
    const F_PREPARE: usize = 0;
    const F_THINKF: usize = 1;
    const F_READY: usize = 2;
    const F_ATTACK: usize = 3;
    const F_SWITCH: usize = 4;
    /// `WEAPON_LASER`.
    const WEAPON_LASER_: f32 = 1.0;
    if f32::from_bits(args[0][0]) != THINK {
        return Ok(None);
    }
    if Vm::truth(env.field(env.global(G_SELF), BUTTON0)?) && dispatch_prepare(env, F_PREPARE, 0.0, G_P_REFIRE)? {
        env.call(F_ATTACK, &[arg(0.0)])?;
        dispatch_thinkf(env, F_THINKF, FIRE1, G_P_ANIMTIME, env.function(F_READY))?;
    }
    if Vm::truth(env.field(env.global(G_SELF), BUTTON3)?) {
        if Vm::truth(env.global(G_SECONDARY)) {
            if dispatch_prepare(env, F_PREPARE, 0.0, G_S_REFIRE)? {
                env.call(F_ATTACK, &[arg(1.0)])?;
                dispatch_thinkf(env, F_THINKF, FIRE2, G_S_ANIMTIME, env.function(F_READY))?;
            }
        } else if env.field_float(env.global(G_SELF), SWITCHWEAPON_)? == WEAPON_LASER_ {
            // Not while already switching.
            let me = env.global(G_SELF);
            env.call(F_SWITCH, &[[env.field(me, CNT)?, 0, 0]])?;
        }
    }
    Ok(Some(arg(1.0)))
}

/// `weapon_shotgun` (`server/weapon/shotgun.qc`), its think: the
/// magazine, the shot, the melee secondary. Switched by
/// `sv_rust_weapon_think`.
pub(super) const WEAPON_SHOTGUN: Rule = Rule {
    function: "weapon_shotgun",
    cvar: "sv_rust_weapon_think",
    code: 0xa180b0a064919a7f,
    parms: &[1],
    returns: 1,
    fields: &["switchweapon", "weapon", "weaponentity", "state", "ammoclip", "sg_ammoclip", "ammo_shells", "sg_ammoclip"],
    globals: &[
        "self",
        "g_balance_shotgun_magazinecapacity",
        "sg_buttonatck1",
        "sg_buttonatck2",
        "g_balance_shotgun_primary_refire",
        "g_balance_shotgun_primary_animtime",
        "g_balance_shotgun_secondary",
        "g_balance_shotgun_secondary_refire",
        "g_balance_shotgun_secondary_animtime",
        "weapon_deathtype",
        "weapon_deathtypestring",
        "g_balance_shotgun_magazinecapacity",
        "g_balance_shotgun_primary_ammo",
        "g_balance_shotgun_secondary_ammo",
    ],
    calls: &["weapon_prepareattack", "weapon_thinkf", "weapon_ready", "weapon_shotgun_reload", "weapon_shotgun_attack", "weapon_shotgun_attack2", "weapon_shotgun_fire2_02", "weapon_clip_setup", "weapon_clip_reset", "weapon_shotgun_reload"],
    strings: &["did the impossible", "was gunned by"],
    run: RuleRun::Acts(weapon_shotgun),
};

/// `float(float req)`, `self` the player.
fn weapon_shotgun(env: &mut RuleEnv, args: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    // The death messages (`WEAPON_REQUEST_SUICIDEMESSAGE`, `_KILLMESSAGE`).
    if dispatch_death_message(env, args, (9, 0), |kill, secondary, splash, bounce| {
        let _ = (secondary, splash, bounce);
        if kill { 1 } else { 0 }
    })? {
        return Ok(Some(arg(1.0)));
    }
    // Its other requests: the magazine set up (`WEAPON_REQUEST_SETUP`,
    // `weapon_clip_setup`), reloaded, reset (`weapon_clip_reset`) for a
    // new life; nothing to clear.
    match f32::from_bits(args[0][0]) {
        1.0 => {
            let (ammo, clip) = ([env.field_ofs(6), 0, 0], [env.field_ofs(7), 0, 0]);
            let (capacity, first, second) = ([env.global(11), 0, 0], [env.global(12), 0, 0], [env.global(13), 0, 0]);
            env.call(7, &[capacity, ammo, clip, first, second])?;
            return Ok(Some(arg(1.0)));
        }
        7.0 => {
            env.call(9, &[])?;
            return Ok(Some(arg(1.0)));
        }
        8.0 => {
            let (capacity, clip) = ([env.global(11), 0, 0], [env.field_ofs(7), 0, 0]);
            env.call(8, &[capacity, clip])?;
            return Ok(Some(arg(1.0)));
        }
        9.0 => return Ok(Some(arg(1.0))),
        _ => {}
    }
    use dispatch::*;
    const CLIP: usize = 5;
    const G_MAGAZINE: usize = 1;
    const G_BUTTON1: usize = 2;
    const G_BUTTON2: usize = 3;
    const G_P_REFIRE: usize = 4;
    const G_P_ANIMTIME: usize = 5;
    const G_SECONDARY: usize = 6;
    const G_S_REFIRE: usize = 7;
    const G_S_ANIMTIME: usize = 8;
    const F_PREPARE: usize = 0;
    const F_THINKF: usize = 1;
    const F_READY: usize = 2;
    const F_RELOAD: usize = 3;
    const F_ATTACK: usize = 4;
    const F_ATTACK2: usize = 5;
    const F_FIRE2_02: usize = 6;
    if f32::from_bits(args[0][0]) != THINK {
        return Ok(None);
    }
    let held = |env: &RuleEnv| Ok(dispatch_button(env, G_BUTTON1)? || dispatch_button(env, G_BUTTON2)?);
    dispatch_magazine(env, CLIP, G_MAGAZINE, held, F_RELOAD, |env| {
        if dispatch_button(env, G_BUTTON1)? && dispatch_prepare(env, F_PREPARE, 0.0, G_P_REFIRE)? {
            env.call(F_ATTACK, &[])?;
            dispatch_thinkf(env, F_THINKF, FIRE1, G_P_ANIMTIME, env.function(F_READY))?;
        }
        if dispatch_button(env, G_BUTTON2)? && Vm::truth(env.global(G_SECONDARY)) && dispatch_prepare(env, F_PREPARE, 1.0, G_S_REFIRE)? {
            env.call(F_ATTACK2, &[])?;
            dispatch_thinkf(env, F_THINKF, FIRE2, G_S_ANIMTIME, env.function(F_FIRE2_02))?;
        }
        Ok(())
    })?;
    Ok(Some(arg(1.0)))
}

/// `weapon_uzi` (`server/weapon/uzi.qc`), its think: the magazine, the
/// sustained fire, the first-shot burst. Switched by
/// `sv_rust_weapon_think`.
pub(super) const WEAPON_UZI: Rule = Rule {
    function: "weapon_uzi",
    cvar: "sv_rust_weapon_think",
    code: 0x9802c7327d4e8460,
    parms: &[1],
    returns: 1,
    fields: &["switchweapon", "weapon", "weaponentity", "state", "ammoclip", "uzi_ammoclip", "bulletcounter", "ammo_nails", "uzi_ammoclip"],
    globals: &[
        "self",
        "g_balance_uzi_magazinecapacity",
        "uzi_buttonatck1",
        "uzi_buttonatck2",
        "g_balance_uzi_sustained_refire",
        "g_balance_uzi_first",
        "g_balance_uzi_first_refire",
        "weapon_deathtype",
        "weapon_deathtypestring",
        "g_balance_uzi_magazinecapacity",
        "g_balance_uzi_first_ammo",
        "g_balance_uzi_sustained_ammo",
    ],
    calls: &["weapon_prepareattack", "weapon_thinkf", "weapon_ready", "weapon_uzi_reload", "weapon_uzi_attack", "weapon_uzi_fire1_02", "weapon_clip_setup", "weapon_clip_reset", "weapon_uzi_reload"],
    strings: &["did the impossible", "was sniped by", "was riddled full of holes by"],
    run: RuleRun::Acts(weapon_uzi),
};

/// `float(float req)`, `self` the player.
fn weapon_uzi(env: &mut RuleEnv, args: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    // The death messages (`WEAPON_REQUEST_SUICIDEMESSAGE`, `_KILLMESSAGE`).
    if dispatch_death_message(env, args, (7, 0), |kill, secondary, splash, bounce| {
        let _ = (secondary, splash, bounce);
        if !kill { 0 } else if secondary { 1 } else { 2 }
    })? {
        return Ok(Some(arg(1.0)));
    }
    // Its other requests: the magazine set up (`WEAPON_REQUEST_SETUP`,
    // `weapon_clip_setup`), reloaded, reset (`weapon_clip_reset`) for a
    // new life; nothing to clear.
    match f32::from_bits(args[0][0]) {
        1.0 => {
            let (ammo, clip) = ([env.field_ofs(7), 0, 0], [env.field_ofs(8), 0, 0]);
            let (capacity, first, second) = ([env.global(9), 0, 0], [env.global(10), 0, 0], [env.global(11), 0, 0]);
            env.call(6, &[capacity, ammo, clip, first, second])?;
            return Ok(Some(arg(1.0)));
        }
        7.0 => {
            env.call(8, &[])?;
            return Ok(Some(arg(1.0)));
        }
        8.0 => {
            let (capacity, clip) = ([env.global(9), 0, 0], [env.field_ofs(8), 0, 0]);
            env.call(7, &[capacity, clip])?;
            return Ok(Some(arg(1.0)));
        }
        9.0 => return Ok(Some(arg(1.0))),
        _ => {}
    }
    use dispatch::*;
    const CLIP: usize = 5;
    const BULLETCOUNTER: usize = 6;
    const G_MAGAZINE: usize = 1;
    const G_BUTTON1: usize = 2;
    const G_BUTTON2: usize = 3;
    const G_SUSTAINED_REFIRE: usize = 4;
    const G_FIRST: usize = 5;
    const G_FIRST_REFIRE: usize = 6;
    const F_PREPARE: usize = 0;
    const F_THINKF: usize = 1;
    const F_READY: usize = 2;
    const F_RELOAD: usize = 3;
    const F_ATTACK: usize = 4;
    const F_FIRE1_02: usize = 5;
    /// `WEAPON_UZI`, `WEAPON_UZI | HITTYPE_SECONDARY`.
    const WEAPON_UZI_: f32 = 3.0;
    const WEAPON_UZI_SECONDARY: f32 = 259.0;
    if f32::from_bits(args[0][0]) != THINK {
        return Ok(None);
    }
    let held = |env: &RuleEnv| Ok(dispatch_button(env, G_BUTTON1)? || dispatch_button(env, G_BUTTON2)?);
    dispatch_magazine(env, CLIP, G_MAGAZINE, held, F_RELOAD, |env| {
        // No refire for either: the attack itself sets `attack_finished`.
        if dispatch_button(env, G_BUTTON1)? && Vm::truth(env.call(F_PREPARE, &[arg(0.0), arg(0.0)])?[0]) {
            env.set_field_float(env.global(G_SELF), BULLETCOUNTER, 1.0)?;
            env.call(F_ATTACK, &[arg(WEAPON_UZI_)])?;
            dispatch_thinkf(env, F_THINKF, FIRE1, G_SUSTAINED_REFIRE, env.function(F_FIRE1_02))?;
        }
        if dispatch_button(env, G_BUTTON2)? && Vm::truth(env.global(G_FIRST)) && Vm::truth(env.call(F_PREPARE, &[arg(1.0), arg(0.0)])?[0]) {
            env.set_field_float(env.global(G_SELF), BULLETCOUNTER, 1.0)?;
            env.call(F_ATTACK, &[arg(WEAPON_UZI_SECONDARY)])?;
            dispatch_thinkf(env, F_THINKF, FIRE2, G_FIRST_REFIRE, env.function(F_READY))?;
        }
        Ok(())
    })?;
    Ok(Some(arg(1.0)))
}

/// `weapon_grenadelauncher` (`server/weapon/grenadelauncher.qc`), its
/// think: the magazine, the grenade, the bouncing secondary. Switched by
/// `sv_rust_weapon_think`.
pub(super) const WEAPON_GRENADELAUNCHER: Rule = Rule {
    function: "weapon_grenadelauncher",
    cvar: "sv_rust_weapon_think",
    code: 0x267bcd3597138a45,
    parms: &[1],
    returns: 1,
    fields: &["switchweapon", "weapon", "weaponentity", "state", "ammoclip", "gl_ammoclip", "ammo_rockets", "gl_ammoclip"],
    globals: &[
        "self",
        "g_balance_grenadelauncher_magazinecapacity",
        "gl_buttonatck1",
        "gl_buttonatck2",
        "g_balance_grenadelauncher_primary_refire",
        "g_balance_grenadelauncher_primary_animtime",
        "g_balance_grenadelauncher_secondary",
        "g_balance_grenadelauncher_secondary_refire",
        "g_balance_grenadelauncher_secondary_animtime",
        "weapon_deathtype",
        "weapon_deathtypestring",
        "g_balance_grenadelauncher_magazinecapacity",
        "g_balance_grenadelauncher_primary_ammo",
        "g_balance_grenadelauncher_secondary_ammo",
    ],
    calls: &["weapon_prepareattack", "weapon_thinkf", "weapon_ready", "weapon_grenadelauncher_reload", "weapon_grenadelauncher_attack", "weapon_grenadelauncher_attack2", "weapon_clip_setup", "weapon_clip_reset", "weapon_grenadelauncher_reload"],
    strings: &["tried out his own grenade", "detonated", "didn't see #'s grenade", "almost dodged #'s grenade", "ate #'s grenade"],
    run: RuleRun::Acts(weapon_grenadelauncher),
};

/// `float(float req)`, `self` the player.
fn weapon_grenadelauncher(env: &mut RuleEnv, args: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    // The death messages (`WEAPON_REQUEST_SUICIDEMESSAGE`, `_KILLMESSAGE`).
    if dispatch_death_message(env, args, (9, 0), |kill, secondary, splash, bounce| {
        let _ = (secondary, splash, bounce);
        match (kill, secondary, splash, bounce) { (false, true, _, _) => 0, (false, false, _, _) => 1, (true, _, true, true) => 2, (true, _, true, false) => 3, _ => 4 }
    })? {
        return Ok(Some(arg(1.0)));
    }
    // Its other requests: the magazine set up (`WEAPON_REQUEST_SETUP`,
    // `weapon_clip_setup`), reloaded, reset (`weapon_clip_reset`) for a
    // new life; nothing to clear.
    match f32::from_bits(args[0][0]) {
        1.0 => {
            let (ammo, clip) = ([env.field_ofs(6), 0, 0], [env.field_ofs(7), 0, 0]);
            let (capacity, first, second) = ([env.global(11), 0, 0], [env.global(12), 0, 0], [env.global(13), 0, 0]);
            env.call(6, &[capacity, ammo, clip, first, second])?;
            return Ok(Some(arg(1.0)));
        }
        7.0 => {
            env.call(8, &[])?;
            return Ok(Some(arg(1.0)));
        }
        8.0 => {
            let (capacity, clip) = ([env.global(11), 0, 0], [env.field_ofs(7), 0, 0]);
            env.call(7, &[capacity, clip])?;
            return Ok(Some(arg(1.0)));
        }
        9.0 => return Ok(Some(arg(1.0))),
        _ => {}
    }
    use dispatch::*;
    const CLIP: usize = 5;
    const G_MAGAZINE: usize = 1;
    const G_BUTTON1: usize = 2;
    const G_BUTTON2: usize = 3;
    const G_P_REFIRE: usize = 4;
    const G_P_ANIMTIME: usize = 5;
    const G_SECONDARY: usize = 6;
    const G_S_REFIRE: usize = 7;
    const G_S_ANIMTIME: usize = 8;
    const F_PREPARE: usize = 0;
    const F_THINKF: usize = 1;
    const F_READY: usize = 2;
    const F_RELOAD: usize = 3;
    const F_ATTACK: usize = 4;
    const F_ATTACK2: usize = 5;
    if f32::from_bits(args[0][0]) != THINK {
        return Ok(None);
    }
    let held = |env: &RuleEnv| Ok(dispatch_button(env, G_BUTTON1)? || dispatch_button(env, G_BUTTON2)?);
    dispatch_magazine(env, CLIP, G_MAGAZINE, held, F_RELOAD, |env| {
        if dispatch_button(env, G_BUTTON1)? && dispatch_prepare(env, F_PREPARE, 0.0, G_P_REFIRE)? {
            env.call(F_ATTACK, &[])?;
            dispatch_thinkf(env, F_THINKF, FIRE1, G_P_ANIMTIME, env.function(F_READY))?;
        }
        if dispatch_button(env, G_BUTTON2)? && Vm::truth(env.global(G_SECONDARY)) && dispatch_prepare(env, F_PREPARE, 1.0, G_S_REFIRE)? {
            env.call(F_ATTACK2, &[])?;
            dispatch_thinkf(env, F_THINKF, FIRE2, G_S_ANIMTIME, env.function(F_READY))?;
        }
        Ok(())
    })?;
    Ok(Some(arg(1.0)))
}

/// `weapon_electro` (`server/weapon/electro.qc`), its think: the bolt,
/// the balls (`g_balance_electro_secondary_count` of them, then not
/// again before `_refire2`). Switched by `sv_rust_weapon_think`.
pub(super) const WEAPON_ELECTRO: Rule = Rule {
    function: "weapon_electro",
    cvar: "sv_rust_weapon_think",
    code: 0x64d59c12b4d93fa3,
    parms: &[1],
    returns: 1,
    fields: &["electro_secondarytime", "electro_count", "electro_secondarytime"],
    globals: &[
        "self",
        "time",
        "electro_buttonatck1",
        "electro_buttonatck2",
        "g_balance_electro_primary_refire",
        "g_balance_electro_primary_animtime",
        "g_balance_electro_secondary",
        "g_balance_electro_secondary_refire",
        "g_balance_electro_secondary_animtime",
        "g_balance_electro_secondary_count",
        "g_balance_electro_secondary_refire2",
        "weapon_deathtype",
        "weapon_deathtypestring",
        "time",
    ],
    calls: &["weapon_prepareattack", "weapon_thinkf", "weapon_ready", "weapon_electro_attack", "weapon_electro_attack2", "weapon_electro_checkattack"],
    strings: &["could not remember where he put plasma", "played with plasma", "just noticed #'s blue ball", "got in touch with #'s blue ball", "felt the electrifying air of #'s combo", "got too close to #'s blue beam", "was blasted by #'s blue beam"],
    run: RuleRun::Acts(weapon_electro),
};

/// `float(float req)`, `self` the player.
fn weapon_electro(env: &mut RuleEnv, args: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    // The death messages (`WEAPON_REQUEST_SUICIDEMESSAGE`, `_KILLMESSAGE`).
    if dispatch_death_message(env, args, (11, 0), |kill, secondary, splash, bounce| {
        let _ = (secondary, splash, bounce);
        match (kill, secondary, splash, bounce) { (false, true, _, _) => 0, (false, false, _, _) => 1, (true, true, true, _) => 2, (true, true, false, _) => 3, (true, false, _, true) => 4, (true, false, true, false) => 5, _ => 6 }
    })? {
        return Ok(Some(arg(1.0)));
    }
    // Its other requests: a new life may fire the secondary at once
    // (`WEAPON_REQUEST_RESETPLAYER`); nothing to set up, reload or clear.
    match f32::from_bits(args[0][0]) {
        1.0 | 7.0 | 9.0 => return Ok(Some(arg(1.0))),
        8.0 => {
            let me = env.global(dispatch::G_SELF);
            env.set_field(me, 2, env.global(13))?;
            return Ok(Some(arg(1.0)));
        }
        _ => {}
    }
    use dispatch::*;
    const SECONDARYTIME: usize = 0;
    const COUNT: usize = 1;
    const G_TIME: usize = 1;
    const G_BUTTON1: usize = 2;
    const G_BUTTON2: usize = 3;
    const G_P_REFIRE: usize = 4;
    const G_P_ANIMTIME: usize = 5;
    const G_SECONDARY: usize = 6;
    const G_S_REFIRE: usize = 7;
    const G_S_ANIMTIME: usize = 8;
    const G_S_COUNT: usize = 9;
    const G_S_REFIRE2: usize = 10;
    const F_PREPARE: usize = 0;
    const F_THINKF: usize = 1;
    const F_READY: usize = 2;
    const F_ATTACK: usize = 3;
    const F_ATTACK2: usize = 4;
    const F_CHECKATTACK: usize = 5;
    if f32::from_bits(args[0][0]) != THINK {
        return Ok(None);
    }
    if dispatch_button(env, G_BUTTON1)? && dispatch_prepare(env, F_PREPARE, 0.0, G_P_REFIRE)? {
        env.call(F_ATTACK, &[])?;
        dispatch_thinkf(env, F_THINKF, FIRE1, G_P_ANIMTIME, env.function(F_READY))?;
    }
    if dispatch_button(env, G_BUTTON2)?
        && env.global_float(G_TIME) >= env.field_float(env.global(G_SELF), SECONDARYTIME)?
        && Vm::truth(env.global(G_SECONDARY))
        && dispatch_prepare(env, F_PREPARE, 1.0, G_S_REFIRE)?
    {
        env.call(F_ATTACK2, &[])?;
        env.set_field(env.global(G_SELF), COUNT, env.global(G_S_COUNT))?;
        dispatch_thinkf(env, F_THINKF, FIRE2, G_S_ANIMTIME, env.function(F_CHECKATTACK))?;
        let next = env.global_float(G_TIME) + env.global_float(G_S_REFIRE2);
        env.set_field_float(env.global(G_SELF), SECONDARYTIME, next)?;
    }
    Ok(Some(arg(1.0)))
}

/// `weapon_crylink` (`server/weapon/crylink.qc`), its think: the star,
/// the line. Switched by `sv_rust_weapon_think`.
pub(super) const WEAPON_CRYLINK: Rule = Rule {
    function: "weapon_crylink",
    cvar: "sv_rust_weapon_think",
    code: 0x29087718854a5c5a,
    parms: &[1],
    returns: 1,
    fields: &[],
    globals: &[
        "self",
        "crylink_buttonatck1",
        "crylink_buttonatck2",
        "g_balance_crylink_primary_refire",
        "g_balance_crylink_primary_animtime",
        "g_balance_crylink_secondary_refire",
        "g_balance_crylink_secondary_animtime",
        "weapon_deathtype",
        "weapon_deathtypestring",
    ],
    calls: &["weapon_prepareattack", "weapon_thinkf", "weapon_ready", "weapon_crylink_attack", "weapon_crylink_attack2"],
    strings: &["succeeded at self-destructing himself with the Crylink", "could not hide from #'s Crylink", "was too close to #'s Crylink", "took a close look at #'s Crylink"],
    run: RuleRun::Acts(weapon_crylink),
};

/// `float(float req)`, `self` the player.
fn weapon_crylink(env: &mut RuleEnv, args: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    // The death messages (`WEAPON_REQUEST_SUICIDEMESSAGE`, `_KILLMESSAGE`).
    if dispatch_death_message(env, args, (7, 0), |kill, secondary, splash, bounce| {
        let _ = (secondary, splash, bounce);
        if !kill { 0 } else if bounce { 1 } else if splash { 2 } else { 3 }
    })? {
        return Ok(Some(arg(1.0)));
    }
    // Its other requests do nothing (setup, reload, reset, clear).
    if matches!(f32::from_bits(args[0][0]), 1.0 | 7.0 | 8.0 | 9.0) {
        return Ok(Some(arg(1.0)));
    }
    use dispatch::*;
    const G_BUTTON1: usize = 1;
    const G_BUTTON2: usize = 2;
    const G_P_REFIRE: usize = 3;
    const G_P_ANIMTIME: usize = 4;
    const G_S_REFIRE: usize = 5;
    const G_S_ANIMTIME: usize = 6;
    const F_PREPARE: usize = 0;
    const F_THINKF: usize = 1;
    const F_READY: usize = 2;
    const F_ATTACK: usize = 3;
    const F_ATTACK2: usize = 4;
    if f32::from_bits(args[0][0]) != THINK {
        return Ok(None);
    }
    if dispatch_button(env, G_BUTTON1)? && dispatch_prepare(env, F_PREPARE, 0.0, G_P_REFIRE)? {
        env.call(F_ATTACK, &[])?;
        dispatch_thinkf(env, F_THINKF, FIRE1, G_P_ANIMTIME, env.function(F_READY))?;
    }
    if dispatch_button(env, G_BUTTON2)? && dispatch_prepare(env, F_PREPARE, 1.0, G_S_REFIRE)? {
        env.call(F_ATTACK2, &[])?;
        dispatch_thinkf(env, F_THINKF, FIRE2, G_S_ANIMTIME, env.function(F_READY))?;
    }
    Ok(Some(arg(1.0)))
}

/// `weapon_nex` (`server/weapon/nex.qc`), its think: the magazine and
/// the shot, on the primary button only. Switched by
/// `sv_rust_weapon_think`.
pub(super) const WEAPON_NEX: Rule = Rule {
    function: "weapon_nex",
    cvar: "sv_rust_weapon_think",
    code: 0x179b1974a89569f8,
    parms: &[1],
    returns: 1,
    fields: &["switchweapon", "weapon", "weaponentity", "state", "ammoclip", "nex_ammoclip", "button0", "ammo_cells", "nex_ammoclip"],
    globals: &["self", "g_balance_nex_magazinecapacity", "g_balance_nex_refire", "g_balance_nex_animtime", "weapon_deathtype", "weapon_deathtypestring", "g_balance_nex_magazinecapacity", "g_balance_nex_ammo", "g_balance_nex_ammo"],
    calls: &["weapon_prepareattack", "weapon_thinkf", "weapon_ready", "weapon_nex_reload", "weapon_nex_attack", "weapon_clip_setup", "weapon_clip_reset", "weapon_nex_reload"],
    strings: &["did the impossible", "has been vaporized by"],
    run: RuleRun::Acts(weapon_nex),
};

/// `float(float req)`, `self` the player.
fn weapon_nex(env: &mut RuleEnv, args: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    // The death messages (`WEAPON_REQUEST_SUICIDEMESSAGE`, `_KILLMESSAGE`).
    if dispatch_death_message(env, args, (4, 0), |kill, secondary, splash, bounce| {
        let _ = (secondary, splash, bounce);
        if kill { 1 } else { 0 }
    })? {
        return Ok(Some(arg(1.0)));
    }
    // Its other requests: the magazine set up (`WEAPON_REQUEST_SETUP`,
    // `weapon_clip_setup`), reloaded, reset (`weapon_clip_reset`) for a
    // new life; nothing to clear.
    match f32::from_bits(args[0][0]) {
        1.0 => {
            let (ammo, clip) = ([env.field_ofs(7), 0, 0], [env.field_ofs(8), 0, 0]);
            let (capacity, first, second) = ([env.global(6), 0, 0], [env.global(7), 0, 0], [env.global(8), 0, 0]);
            env.call(5, &[capacity, ammo, clip, first, second])?;
            return Ok(Some(arg(1.0)));
        }
        7.0 => {
            env.call(7, &[])?;
            return Ok(Some(arg(1.0)));
        }
        8.0 => {
            let (capacity, clip) = ([env.global(6), 0, 0], [env.field_ofs(8), 0, 0]);
            env.call(6, &[capacity, clip])?;
            return Ok(Some(arg(1.0)));
        }
        9.0 => return Ok(Some(arg(1.0))),
        _ => {}
    }
    use dispatch::*;
    const CLIP: usize = 5;
    const BUTTON0: usize = 6;
    const G_MAGAZINE: usize = 1;
    const G_REFIRE: usize = 2;
    const G_ANIMTIME: usize = 3;
    const F_PREPARE: usize = 0;
    const F_THINKF: usize = 1;
    const F_READY: usize = 2;
    const F_RELOAD: usize = 3;
    const F_ATTACK: usize = 4;
    if f32::from_bits(args[0][0]) != THINK {
        return Ok(None);
    }
    let held = |env: &RuleEnv| Ok(Vm::truth(env.field(env.global(G_SELF), BUTTON0)?));
    dispatch_magazine(env, CLIP, G_MAGAZINE, held, F_RELOAD, |env| {
        if Vm::truth(env.field(env.global(G_SELF), BUTTON0)?) && dispatch_prepare(env, F_PREPARE, 0.0, G_REFIRE)? {
            env.call(F_ATTACK, &[])?;
            dispatch_thinkf(env, F_THINKF, FIRE1, G_ANIMTIME, env.function(F_READY))?;
        }
        Ok(())
    })?;
    Ok(Some(arg(1.0)))
}

/// `weapon_hagar` (`server/weapon/hagar.qc`), its think: the rockets,
/// the secondary (a burst with `g_balance_hagar_secondary_burst`). As in
/// the program, the primary's animation lasts its refire and the
/// secondary's refire and animation are crossed. Switched by
/// `sv_rust_weapon_think`.
pub(super) const WEAPON_HAGAR: Rule = Rule {
    function: "weapon_hagar",
    cvar: "sv_rust_weapon_think",
    code: 0xf3763d9b9d304a02,
    parms: &[1],
    returns: 1,
    fields: &[],
    globals: &[
        "self",
        "hagar_buttonatck1",
        "hagar_buttonatck2",
        "g_balance_hagar_primary_refire",
        "g_balance_hagar_secondary",
        "g_balance_hagar_secondary_animtime",
        "g_balance_hagar_secondary_burst",
        "g_balance_hagar_secondary_refire",
        "weapon_deathtype",
        "weapon_deathtypestring",
    ],
    calls: &["weapon_prepareattack", "weapon_thinkf", "weapon_ready", "weapon_hagar_attack", "weapon_hagar_attack2", "weapon_hagar_burst_2"],
    strings: &["played with tiny rockets", "hoped #'s missiles wouldn't bounce", "was pummeled by"],
    run: RuleRun::Acts(weapon_hagar),
};

/// `float(float req)`, `self` the player.
fn weapon_hagar(env: &mut RuleEnv, args: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    // The death messages (`WEAPON_REQUEST_SUICIDEMESSAGE`, `_KILLMESSAGE`).
    if dispatch_death_message(env, args, (8, 0), |kill, secondary, splash, bounce| {
        let _ = (secondary, splash, bounce);
        if !kill { 0 } else if bounce { 1 } else { 2 }
    })? {
        return Ok(Some(arg(1.0)));
    }
    // Its other requests do nothing (setup, reload, reset, clear).
    if matches!(f32::from_bits(args[0][0]), 1.0 | 7.0 | 8.0 | 9.0) {
        return Ok(Some(arg(1.0)));
    }
    use dispatch::*;
    const G_BUTTON1: usize = 1;
    const G_BUTTON2: usize = 2;
    const G_P_REFIRE: usize = 3;
    const G_SECONDARY: usize = 4;
    const G_S_ANIMTIME: usize = 5;
    const G_S_BURST: usize = 6;
    const G_S_REFIRE: usize = 7;
    const F_PREPARE: usize = 0;
    const F_THINKF: usize = 1;
    const F_READY: usize = 2;
    const F_ATTACK: usize = 3;
    const F_ATTACK2: usize = 4;
    const F_BURST_2: usize = 5;
    if f32::from_bits(args[0][0]) != THINK {
        return Ok(None);
    }
    if dispatch_button(env, G_BUTTON1)? && dispatch_prepare(env, F_PREPARE, 0.0, G_P_REFIRE)? {
        env.call(F_ATTACK, &[])?;
        dispatch_thinkf(env, F_THINKF, FIRE1, G_P_REFIRE, env.function(F_READY))?;
    }
    if dispatch_button(env, G_BUTTON2)? && Vm::truth(env.global(G_SECONDARY)) && dispatch_prepare(env, F_PREPARE, 1.0, G_S_ANIMTIME)? {
        env.call(F_ATTACK2, &[])?;
        let then = env.function(if Vm::truth(env.global(G_S_BURST)) { F_BURST_2 } else { F_READY });
        dispatch_thinkf(env, F_THINKF, FIRE2, G_S_REFIRE, then)?;
    }
    Ok(Some(arg(1.0)))
}

/// `weapon_rocketlauncher` (`server/weapon/rocketlauncher.qc`), its
/// think: a rocket once the button was let go since the last (or with
/// `g_balance_rocketlauncher_guidestop`), and the secondary marks every
/// rocket of the player's to be detonated (`rl_detonate_later`), with a
/// sound when one was not yet. Switched by `sv_rust_weapon_think`.
pub(super) const WEAPON_ROCKETLAUNCHER: Rule = Rule {
    function: "weapon_rocketlauncher",
    cvar: "sv_rust_weapon_think",
    code: 0x7e0e90611cd5a255,
    parms: &[1],
    returns: 1,
    fields: &["rl_release", "classname", "lastrocket", "rl_detonate_later", "rl_release", "lastrocket"],
    globals: &[
        "self",
        "world",
        "rl_buttonatck1",
        "rl_buttonatck2",
        "g_balance_rocketlauncher_guidestop",
        "g_balance_rocketlauncher_refire",
        "g_balance_rocketlauncher_animtime",
        "weapon_deathtype",
        "weapon_deathtypestring",
    ],
    calls: &["weapon_prepareattack", "weapon_thinkf", "weapon_ready", "weapon_rocketlauncher_attack", "find", "vm_sound"],
    strings: &["rocket", "weapons/rocket_det.wav", "exploded", "got too close to #'s rocket", "almost dodged #'s rocket", "ate #'s rocket"],
    run: RuleRun::Acts(weapon_rocketlauncher),
};

/// `float(float req)`, `self` the player.
fn weapon_rocketlauncher(env: &mut RuleEnv, args: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    // The death messages (`WEAPON_REQUEST_SUICIDEMESSAGE`, `_KILLMESSAGE`).
    if dispatch_death_message(env, args, (7, 2), |kill, secondary, splash, bounce| {
        let _ = (secondary, splash, bounce);
        if !kill { 0 } else if bounce { 1 } else if splash { 2 } else { 3 }
    })? {
        return Ok(Some(arg(1.0)));
    }
    // Its other requests: the trigger released at setup, held and the
    // guided rocket let go for a new life (no revenge from the grave);
    // nothing to reload or clear.
    match f32::from_bits(args[0][0]) {
        1.0 => {
            let me = env.global(dispatch::G_SELF);
            env.set_field_float(me, 4, 1.0)?;
            return Ok(Some(arg(1.0)));
        }
        8.0 => {
            let me = env.global(dispatch::G_SELF);
            env.set_field_float(me, 4, 0.0)?;
            env.set_field(me, 5, 0)?;
            return Ok(Some(arg(1.0)));
        }
        7.0 | 9.0 => return Ok(Some(arg(1.0))),
        _ => {}
    }
    use dispatch::*;
    const RL_RELEASE: usize = 0;
    const CLASSNAME: usize = 1;
    const LASTROCKET: usize = 2;
    const DETONATE_LATER: usize = 3;
    const G_WORLD: usize = 1;
    const G_BUTTON1: usize = 2;
    const G_BUTTON2: usize = 3;
    const G_GUIDESTOP: usize = 4;
    const G_REFIRE: usize = 5;
    const G_ANIMTIME: usize = 6;
    const F_PREPARE: usize = 0;
    const F_THINKF: usize = 1;
    const F_READY: usize = 2;
    const F_ATTACK: usize = 3;
    const F_FIND: usize = 4;
    const F_SOUND: usize = 5;
    const S_ROCKET: usize = 0;
    const S_DETONATE: usize = 1;
    /// `CHAN_WEAPON2`, `VOL_BASE`, `ATTN_NORM`.
    const CHAN_WEAPON2: f32 = 5.0;
    const VOL_BASE: f32 = 0.7;
    const ATTN_NORM: f32 = 0.5;
    if f32::from_bits(args[0][0]) != THINK {
        return Ok(None);
    }
    if dispatch_button(env, G_BUTTON1)? {
        let released = Vm::truth(env.field(env.global(G_SELF), RL_RELEASE)?) || Vm::truth(env.global(G_GUIDESTOP));
        if released && dispatch_prepare(env, F_PREPARE, 0.0, G_REFIRE)? {
            env.call(F_ATTACK, &[])?;
            dispatch_thinkf(env, F_THINKF, FIRE1, G_ANIMTIME, env.function(F_READY))?;
            env.set_field_float(env.global(G_SELF), RL_RELEASE, 0.0)?;
        }
    } else {
        env.set_field_float(env.global(G_SELF), RL_RELEASE, 1.0)?;
    }
    if dispatch_button(env, G_BUTTON2)? {
        let mut found = false;
        let classname = [env.field_ofs(CLASSNAME), 0, 0];
        let mut rock = env.global(G_WORLD);
        loop {
            rock = env.call(F_FIND, &[ent(rock), classname, env.string(S_ROCKET)])?[0];
            if !Vm::truth(rock) {
                break;
            }
            if env.field(rock, LASTROCKET)? == env.global(G_SELF) && !Vm::truth(env.field(rock, DETONATE_LATER)?) {
                env.set_field_float(rock, DETONATE_LATER, 1.0)?;
                found = true;
            }
        }
        if found {
            let me = env.global(G_SELF);
            env.call(F_SOUND, &[ent(me), arg(CHAN_WEAPON2), env.string(S_DETONATE), arg(VOL_BASE), arg(ATTN_NORM)])?;
        }
    }
    Ok(Some(arg(1.0)))
}

/// `projectile_check` (`server/projectile.qc`), from `EndFrame` each
/// frame: every projectile (`FLAG_PROJECTILE`) that moved is sent again;
/// one stuck to something (`VM_MOVETYPE_FOLLOW`) sends its new angles,
/// and falls (`VM_MOVETYPE_TOSS`) from where it was once what it stuck
/// to is gone. Switched by `sv_rust_projectile_check`.
pub(super) const PROJECTILE_CHECK: Rule = Rule {
    function: "projectile_check",
    cvar: "sv_rust_projectile_check",
    code: 0xf5f2d86e5ed820f3,
    parms: &[],
    returns: 0,
    fields: &["flags", "csqcprojectile_clientanimate", "origin", "csqcprojectile_oldorigin", "movetype", "angles", "csqcprojectile_oldangles", "aiment"],
    globals: &[],
    calls: &["findflags", "projectile_update", "projectile_update_angles", "wasfreed", "setorigin"],
    strings: &[],
    run: RuleRun::Acts(projectile_check),
};

/// `void(void)`.
fn projectile_check(env: &mut RuleEnv, _: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    const FLAGS: usize = 0;
    const CLIENTANIMATE: usize = 1;
    const ORIGIN: usize = 2;
    const OLDORIGIN: usize = 3;
    const MOVETYPE: usize = 4;
    const ANGLES: usize = 5;
    const OLDANGLES: usize = 6;
    const AIMENT: usize = 7;
    const F_FINDFLAGS: usize = 0;
    const F_UPDATE: usize = 1;
    const F_UPDATE_ANGLES: usize = 2;
    const F_WASFREED: usize = 3;
    const F_SETORIGIN: usize = 4;
    /// `FLAG_PROJECTILE`, `FLAG_ONGROUND`.
    const FLAG_PROJECTILE: f32 = 32768.0;
    const ONGROUND: i32 = 512;
    /// `VM_MOVETYPE_FOLLOW`, `VM_MOVETYPE_TOSS`.
    const FOLLOW: f32 = 12.0;
    const TOSS: f32 = 6.0;
    // `!=` on vectors: any component differs (a NaN always does).
    let differ = |a: [f32; 3], b: [f32; 3]| a[0] != b[0] || a[1] != b[1] || a[2] != b[2];
    let flags = env.field_ofs(FLAGS);
    let mut e = 0;
    loop {
        e = env.call(F_FINDFLAGS, &[ent(e), [flags, 0, 0], arg(FLAG_PROJECTILE)])?[0];
        if !Vm::truth(e) {
            break;
        }
        if !Vm::truth(env.field(e, CLIENTANIMATE)?) || bitand(env.field_float(e, FLAGS)?, ONGROUND) != 0.0 {
            if differ(env.field_vec(e, ORIGIN)?, env.field_vec(e, OLDORIGIN)?) {
                env.call(F_UPDATE, &[ent(e)])?;
            }
        } else if env.field_float(e, MOVETYPE)? == FOLLOW {
            if differ(env.field_vec(e, ANGLES)?, env.field_vec(e, OLDANGLES)?) {
                env.call(F_UPDATE_ANGLES, &[ent(e)])?;
                env.set_field_vec(e, OLDANGLES, env.field_vector(e, ANGLES)?.map(f32::from_bits))?;
            }
            let aiment = env.field(e, AIMENT)?;
            if aiment == 0 || Vm::truth(env.call(F_WASFREED, &[ent(aiment)])?[0]) {
                env.set_field(e, AIMENT, 0)?;
                env.set_field_float(e, MOVETYPE, TOSS)?;
                env.call(F_SETORIGIN, &[ent(e), env.field_vector(e, OLDORIGIN)?])?;
                env.call(F_UPDATE, &[ent(e)])?;
            }
        }
        env.set_field_vec(e, OLDORIGIN, env.field_vector(e, ORIGIN)?.map(f32::from_bits))?;
    }
    Ok(Some([env.vm.globals[0]; 3]))
}

/// `projectile_premove` (`server/projectile.qc`), a new projectile moved
/// on by `delta` seconds (`g_balance_*_premove`), half its gravity
/// before and half after, kept out of what it hits. Switched by
/// `sv_rust_projectile_premove`.
pub(super) const PROJECTILE_PREMOVE: Rule = Rule {
    function: "projectile_premove",
    cvar: "sv_rust_projectile_premove",
    code: 0x930bd806caa88f30,
    parms: &[1, 1],
    returns: 0,
    fields: &["movetype", "gravity", "velocity", "origin", "mins", "maxs"],
    globals: &["sv_gravity", "trace_endpos", "trace_fraction"],
    calls: &["vm_tracebox", "setorigin", "normalize"],
    strings: &[],
    run: RuleRun::Acts(projectile_premove),
};

/// `void(entity proj, float delta)`.
fn projectile_premove(env: &mut RuleEnv, args: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    const MOVETYPE: usize = 0;
    const GRAVITY: usize = 1;
    const VELOCITY: usize = 2;
    const ORIGIN: usize = 3;
    const MINS: usize = 4;
    const MAXS: usize = 5;
    const G_GRAVITY: usize = 0;
    const G_TRACE_ENDPOS: usize = 1;
    const G_TRACE_FRACTION: usize = 2;
    const F_TRACEBOX: usize = 0;
    const F_SETORIGIN: usize = 1;
    const F_NORMALIZE: usize = 2;
    /// `VM_MOVETYPE_TOSS`, `VM_MOVETYPE_BOUNCE`, `TRACE_MOVE_NOMONSTERS`.
    const TOSS: f32 = 6.0;
    const BOUNCE: f32 = 10.0;
    const NOMONSTERS: f32 = 1.0;
    let (proj, delta) = (args[0][0], f32::from_bits(args[1][0]));
    let mut g = 0.0;
    let movetype = env.field_float(proj, MOVETYPE)?;
    if movetype == TOSS || movetype == BOUNCE {
        let gravity = env.field(proj, GRAVITY)?;
        g = (if Vm::truth(gravity) { f32::from_bits(gravity) } else { 1.0 }) * env.global_float(G_GRAVITY);
        let z = env.field_vec(proj, VELOCITY)?[2];
        let v = env.field_vector(proj, VELOCITY)?;
        env.set_field_vec(proj, VELOCITY, [f32::from_bits(v[0]), f32::from_bits(v[1]), z - 0.5 * g * delta])?;
    }
    let (o, vel) = (env.field_vec(proj, ORIGIN)?, env.field_vec(proj, VELOCITY)?);
    let v = [o[0] + vel[0] * delta, o[1] + vel[1] * delta, o[2] + vel[2] * delta];
    let tracebox = |env: &mut RuleEnv| -> anyhow::Result<()> {
        let args = [env.field_vector(proj, ORIGIN)?, env.field_vector(proj, MINS)?, env.field_vector(proj, MAXS)?, vec3(v), arg(NOMONSTERS), ent(proj)];
        env.call(F_TRACEBOX, &args)?;
        Ok(())
    };
    tracebox(env)?;
    env.call(F_SETORIGIN, &[ent(proj), vec3(env.global_vec(G_TRACE_ENDPOS))])?;
    if env.global_float(G_TRACE_FRACTION) < 1.0 {
        // Inside a surface: moved back a little, not to fall through it.
        tracebox(env)?;
        let (end, o) = (env.global_vec(G_TRACE_ENDPOS), env.field_vec(proj, ORIGIN)?);
        if end[0] != o[0] || end[1] != o[1] || end[2] != o[2] {
            let n = env.call(F_NORMALIZE, &[vec3(env.field_vec(proj, VELOCITY)?)])?.map(f32::from_bits);
            let o = env.field_vec(proj, ORIGIN)?;
            let back = [o[0] - 0.125 * n[0], o[1] - 0.125 * n[1], o[2] - 0.125 * n[2]];
            env.call(F_SETORIGIN, &[ent(proj), vec3(back)])?;
        }
    }
    if Vm::truth(g.to_bits()) {
        let z = env.field_vec(proj, VELOCITY)?[2];
        let v = env.field_vector(proj, VELOCITY)?;
        env.set_field_vec(proj, VELOCITY, [f32::from_bits(v[0]), f32::from_bits(v[1]), z - 0.5 * g * delta])?;
    }
    Ok(Some([env.vm.globals[0]; 3]))
}

/// `weapon_ready` (`server/weapon.qc`), a weapon back to idle: its
/// entity ready (`WEAPON_STATE_READY`), and this again in 1000000 s.
/// Switched by `sv_rust_weapon_ready`.
pub(super) const WEAPON_READY: Rule = Rule {
    function: "weapon_ready",
    cvar: "sv_rust_weapon_ready",
    code: 0xc938905a40dbeb29,
    parms: &[],
    returns: 0,
    fields: &["weaponentity", "state"],
    globals: &["self"],
    calls: &["weapon_thinkf", "weapon_ready"],
    strings: &[],
    run: RuleRun::Acts(weapon_ready),
};

/// `void(void)`.
fn weapon_ready(env: &mut RuleEnv, _: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    const WEAPONENTITY: usize = 0;
    const STATE: usize = 1;
    const G_SELF: usize = 0;
    const F_THINKF: usize = 0;
    const F_READY: usize = 1;
    /// `WEAPON_STATE_READY`, `WEAPON_FRAME_IDLE`.
    const READY: f32 = 4.0;
    const IDLE: f32 = 2.0;
    let we = env.field(env.global(G_SELF), WEAPONENTITY)?;
    if we != 0 {
        env.set_field_float(we, STATE, READY)?;
    }
    env.call(F_THINKF, &[arg(IDLE), arg(1000000.0), [env.function(F_READY), 0, 0]])?;
    Ok(Some([env.vm.globals[0]; 3]))
}

/// `weapon_rate_factor` (`server/weapon.qc`), how much longer than its
/// time a weapon's next shot waits: `1 / g_weaponratefactor` (0 when it
/// is 0, as the VM divides) times the plugins' factor, for the owner of
/// an akimbo ghost. Switched by `sv_rust_weapon_rate_factor`.
pub(super) const WEAPON_RATE_FACTOR: Rule = Rule {
    function: "weapon_rate_factor",
    cvar: "sv_rust_weapon_rate_factor",
    code: 0x77caab0a89390b6b,
    parms: &[],
    returns: 1,
    fields: &[],
    globals: &["self", "g_weaponratefactor", "plugin_chain_weapon_rate_factor"],
    calls: &["akimbo_owner"],
    strings: &[],
    run: RuleRun::Acts(weapon_rate_factor),
};

/// `float(void)`.
fn weapon_rate_factor(env: &mut RuleEnv, _: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    const G_SELF: usize = 0;
    const G_RATE: usize = 1;
    const G_PLUGIN: usize = 2;
    const F_OWNER: usize = 0;
    let old = env.global(G_SELF);
    let owner = env.call(F_OWNER, &[ent(old)])?[0];
    env.set_global(G_SELF, owner);
    let base = qdiv(1.0, env.global_float(G_RATE));
    let plugin = f32::from_bits(env.call_function(env.global(G_PLUGIN) as usize, &[])?[0]);
    env.set_global(G_SELF, old);
    Ok(Some(arg(base * plugin)))
}

/// `weapon_rate_factor_for` (`server/weapon.qc`), `weapon_rate_factor`
/// for `o`. Switched by `sv_rust_weapon_rate_factor`.
pub(super) const WEAPON_RATE_FACTOR_FOR: Rule = Rule {
    function: "weapon_rate_factor_for",
    cvar: "sv_rust_weapon_rate_factor",
    code: 0x7478a039e84b22de,
    parms: &[1],
    returns: 1,
    fields: &[],
    globals: &["self"],
    calls: &["weapon_rate_factor"],
    strings: &[],
    run: RuleRun::Acts(weapon_rate_factor_for),
};

/// `float(entity o)`.
fn weapon_rate_factor_for(env: &mut RuleEnv, args: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    const G_SELF: usize = 0;
    const F_RATE: usize = 0;
    let old = env.global(G_SELF);
    env.set_global(G_SELF, args[0][0]);
    let f = env.call(F_RATE, &[])?[0];
    env.set_global(G_SELF, old);
    Ok(Some([f, 0, 0]))
}

/// `weapon_switch_force` (`server/weapon.qc`), `e` switching to weapon
/// `w`: the list of weapons shown to `self`, and the one it had switched
/// to kept as the previous (`cnt`) unless `w` is 0 or the same. Switched
/// by `sv_rust_weapon_switch`.
pub(super) const WEAPON_SWITCH_FORCE: Rule = Rule {
    function: "weapon_switch_force",
    cvar: "sv_rust_weapon_switch",
    code: 0x0d7c6328df2799b2,
    parms: &[1, 1],
    returns: 0,
    fields: &["switchweapon", "cnt"],
    globals: &["self"],
    calls: &["weapon_show_list"],
    strings: &[],
    run: RuleRun::Acts(weapon_switch_force),
};

/// `void(entity e, float w)`.
fn weapon_switch_force(env: &mut RuleEnv, args: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    const SWITCHWEAPON: usize = 0;
    const CNT: usize = 1;
    const G_SELF: usize = 0;
    const F_SHOW: usize = 0;
    let (e, w) = (args[0][0], args[1][0]);
    env.call(F_SHOW, &[ent(env.global(G_SELF))])?;
    let switched = env.field(e, SWITCHWEAPON)?;
    if Vm::truth(switched) && Vm::truth(w) && f32::from_bits(w) != f32::from_bits(switched) {
        env.set_field(e, CNT, switched)?;
    }
    env.set_field(e, SWITCHWEAPON, w)?;
    Ok(Some([env.vm.globals[0]; 3]))
}

/// `weapon_shake` (`server/weapon.qc`), a shot's random kick of `r`
/// degrees at most on the view (`punchangle`), unless recoil is off
/// (`g_norecoil`) or done otherwise (`g_recoil_extra`). Switched by
/// `sv_rust_weapon_shake`.
pub(super) const WEAPON_SHAKE: Rule = Rule {
    function: "weapon_shake",
    cvar: "sv_rust_weapon_shake",
    code: 0x322f18fe8d41a80f,
    parms: &[1],
    returns: 0,
    fields: &["punchangle"],
    globals: &["self", "g_norecoil", "g_recoil_extra"],
    calls: &["random"],
    strings: &[],
    run: RuleRun::Acts(weapon_shake),
};

/// `void(float r)`.
fn weapon_shake(env: &mut RuleEnv, args: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    const PUNCHANGLE: usize = 0;
    const G_SELF: usize = 0;
    const G_NORECOIL: usize = 1;
    const G_RECOIL_EXTRA: usize = 2;
    const F_RANDOM: usize = 0;
    if env.global_true(G_NORECOIL) || env.global_true(G_RECOIL_EXTRA) {
        return Ok(Some([env.vm.globals[0]; 3]));
    }
    let r = f32::from_bits(args[0][0]);
    // `'1 0 0' * r * (random() - 0.5) + ...`: the vector times `r`
    // first, then the random, per component (keeping the products by 0).
    let t = f32::from_bits(env.call(F_RANDOM, &[])?[0]) - 0.5;
    let a = [1.0 * r, 0.0 * r, 0.0 * r].map(|c| c * t);
    let t = f32::from_bits(env.call(F_RANDOM, &[])?[0]) - 0.5;
    let b = [0.0 * r, 1.0 * r, 0.0 * r].map(|c| c * t);
    let me = env.global(G_SELF);
    let p = env.field_vec(me, PUNCHANGLE)?;
    env.set_field_vec(me, PUNCHANGLE, [p[0] + a[0] + b[0], p[1] + a[1] + b[1], p[2] + a[2] + b[2]])?;
    Ok(Some([env.vm.globals[0]; 3]))
}

/// `projectile_stick` (`server/projectile.qc`), projectile `e` stuck at
/// angles `a` to `to` (`VM_MOVETYPE_FOLLOW`, keeping its place and
/// angles relative to it), or in place on the world (`VM_MOVETYPE_NONE`),
/// then sent again. Not on a trigger nor when already stuck. Switched by
/// `sv_rust_projectile_stick`.
pub(super) const PROJECTILE_STICK: Rule = Rule {
    function: "projectile_stick",
    cvar: "sv_rust_projectile_stick",
    code: 0x6ff4be0f37dfaca9,
    parms: &[1, 1, 3],
    returns: 0,
    fields: &["solid", "movetype", "angles", "aiment", "v_angle", "punchangle", "view_ofs", "origin", "flags", "velocity", "csqcprojectile_clientanimate"],
    globals: &[],
    calls: &["projectile_update", "projectile_update_angles"],
    strings: &[],
    run: RuleRun::Acts(projectile_stick),
};

/// `void(entity e, entity to, vector a)`.
fn projectile_stick(env: &mut RuleEnv, args: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    const SOLID: usize = 0;
    const MOVETYPE: usize = 1;
    const ANGLES: usize = 2;
    const AIMENT: usize = 3;
    const V_ANGLE: usize = 4;
    const PUNCHANGLE: usize = 5;
    const VIEW_OFS: usize = 6;
    const ORIGIN: usize = 7;
    const FLAGS: usize = 8;
    const VELOCITY: usize = 9;
    const CLIENTANIMATE: usize = 10;
    const F_UPDATE: usize = 0;
    const F_UPDATE_ANGLES: usize = 1;
    /// `VM_SOLID_TRIGGER`, `VM_SOLID_CORPSE`, `VM_MOVETYPE_FOLLOW`,
    /// `VM_MOVETYPE_NONE`, `~FLAG_ONGROUND`.
    const SOLID_TRIGGER: f32 = 1.0;
    const SOLID_CORPSE: f32 = 5.0;
    const FOLLOW: f32 = 12.0;
    const NONE: f32 = 0.0;
    const NOT_ONGROUND: i32 = -513;
    let (e, to, a) = (args[0][0], args[1][0], args[2]);
    let movetype = env.field_float(e, MOVETYPE)?;
    if env.field_float(to, SOLID)? == SOLID_TRIGGER || movetype == FOLLOW || movetype == NONE {
        return Ok(Some([env.vm.globals[0]; 3]));
    }
    env.set_field_vec(e, ANGLES, a.map(f32::from_bits))?;
    if Vm::truth(to) {
        env.set_field(e, AIMENT, to)?;
        env.set_field_float(e, MOVETYPE, FOLLOW)?;
        env.set_field_vec(e, V_ANGLE, env.field_vector(e, ANGLES)?.map(f32::from_bits))?;
        let mut v = env.field_vec(e, V_ANGLE)?;
        v[1] -= env.field_vec(to, ANGLES)?[1];
        env.set_field_vec(e, V_ANGLE, v)?;
        // `-to.angles` is compiled `'0 0 0' - to.angles` (`0 - 0` is
        // `+0`, not `-0`), then `punchangle_y *= -1`.
        let t = env.field_vec(to, ANGLES)?;
        let mut p = t.map(|x| 0.0 - x);
        p[1] *= -1.0;
        env.set_field_vec(e, PUNCHANGLE, p)?;
        let (o, t) = (env.field_vec(e, ORIGIN)?, env.field_vec(to, ORIGIN)?);
        env.set_field_vec(e, VIEW_OFS, [o[0] - t[0], o[1] - t[1], o[2] - t[2]])?;
        env.set_field_float(e, FLAGS, bitand(env.field_float(e, FLAGS)?, NOT_ONGROUND))?;
        env.set_field_float(e, SOLID, SOLID_CORPSE)?;
    } else {
        env.set_field_float(e, MOVETYPE, NONE)?;
    }
    env.set_field_vec(e, VELOCITY, [0.0; 3])?;
    env.set_field_float(e, CLIENTANIMATE, 0.0)?;
    env.call(F_UPDATE, &[ent(e)])?;
    env.call(F_UPDATE_ANGLES, &[ent(e)])?;
    Ok(Some([env.vm.globals[0]; 3]))
}

/// `projectile_update_after_teleport` (`server/projectile.qc`), a
/// projectile sent again from where a teleporter or warpzone put it:
/// its new origin (`SendFlags` bit 1), the time, and as `oldorigin` a
/// unit behind it so that clients do not draw its trail across. Switched
/// by `sv_rust_projectile_update`.
pub(super) const PROJECTILE_UPDATE_AFTER_TELEPORT: Rule = Rule {
    function: "projectile_update_after_teleport",
    cvar: "sv_rust_projectile_update",
    code: 0x49fc950eade4be4c,
    parms: &[1],
    returns: 0,
    fields: &["SendEntity", "SendFlags", "teleport_time", "oldorigin", "origin", "velocity"],
    globals: &["time"],
    calls: &["projectile_send", "normalize"],
    strings: &[],
    run: RuleRun::Acts(projectile_update_after_teleport),
};

/// `void(entity e)`.
fn projectile_update_after_teleport(env: &mut RuleEnv, args: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    const SENDENTITY: usize = 0;
    const SENDFLAGS: usize = 1;
    const TELEPORT_TIME: usize = 2;
    const OLDORIGIN: usize = 3;
    const ORIGIN: usize = 4;
    const VELOCITY: usize = 5;
    const G_TIME: usize = 0;
    const F_SEND: usize = 0;
    const F_NORMALIZE: usize = 1;
    let e = args[0][0];
    if env.field(e, SENDENTITY)? != env.function(F_SEND) {
        return Ok(Some([env.vm.globals[0]; 3]));
    }
    env.set_field_float(e, SENDFLAGS, bitor(env.field_float(e, SENDFLAGS)?, 1))?;
    env.set_field(e, TELEPORT_TIME, env.global(G_TIME))?;
    let o = env.field_vec(e, ORIGIN)?;
    let n = env.call(F_NORMALIZE, &[vec3(env.field_vec(e, VELOCITY)?)])?.map(f32::from_bits);
    env.set_field_vec(e, OLDORIGIN, [o[0] - n[0], o[1] - n[1], o[2] - n[2]])?;
    Ok(Some([env.vm.globals[0]; 3]))
}

/// `weapon_switch` (`server/weapon.qc`), `self` asking for weapon `imp`:
/// switched to it when carried (with ammo, unless
/// `g_weapon_switch_to_empty`), else only the list of weapons shown.
/// Switched by `sv_rust_weapon_switch`.
pub(super) const WEAPON_SWITCH: Rule = Rule {
    function: "weapon_switch",
    cvar: "sv_rust_weapon_switch",
    code: 0xcaf54c13528c5f8c,
    parms: &[1],
    returns: 0,
    fields: &["switchweapon"],
    globals: &["self", "g_weapon_switch_to_empty"],
    calls: &["weapon_carried", "weapon_switch_force", "weapon_show_list"],
    strings: &[],
    run: RuleRun::Acts(weapon_switch),
};

/// `void(float imp)`.
fn weapon_switch(env: &mut RuleEnv, args: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    const SWITCHWEAPON: usize = 0;
    const G_SELF: usize = 0;
    const G_TO_EMPTY: usize = 1;
    const F_CARRIED: usize = 0;
    const F_FORCE: usize = 1;
    const F_SHOW: usize = 2;
    let imp = args[0];
    if env.field_float(env.global(G_SELF), SWITCHWEAPON)? == f32::from_bits(imp[0]) {
        return Ok(Some([env.vm.globals[0]; 3]));
    }
    let need_ammo = if env.global_true(G_TO_EMPTY) { 0.0 } else { 1.0 };
    let carried = env.call(F_CARRIED, &[ent(env.global(G_SELF)), imp, arg(need_ammo), arg(1.0)])?[0];
    if Vm::truth(carried) {
        env.call(F_FORCE, &[ent(env.global(G_SELF)), imp])?;
    } else {
        env.call(F_SHOW, &[ent(env.global(G_SELF))])?;
    }
    Ok(Some([env.vm.globals[0]; 3]))
}

/// `weapon_setup` (`server/weapon.qc`), `self` holding weapon `windex`:
/// its ammunition item bits (`ITEM_AMMO`) shown, its model named, the
/// magazine display cleared, then the weapon's own setup request.
/// Switched by `sv_rust_weapon_setup`.
pub(super) const WEAPON_SETUP: Rule = Rule {
    function: "weapon_setup",
    cvar: "sv_rust_weapon_setup",
    code: 0x0895500f56041319,
    parms: &[1],
    returns: 0,
    fields: &["items", "weapon", "weaponname", "mdl", "ammoclip", "ammoclipmax"],
    globals: &["self"],
    calls: &["weapon_info", "weapon_action"],
    strings: &[],
    run: RuleRun::Acts(weapon_setup),
};

/// `void(float windex)`.
fn weapon_setup(env: &mut RuleEnv, args: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    const ITEMS: usize = 0;
    const WEAPON: usize = 1;
    const WEAPONNAME: usize = 2;
    const MDL: usize = 3;
    const AMMOCLIP: usize = 4;
    const AMMOCLIPMAX: usize = 5;
    const G_SELF: usize = 0;
    const F_INFO: usize = 0;
    const F_ACTION: usize = 1;
    /// `ITEM_AMMO` (shells, nails, rockets, cells, superweapon), and
    /// `WEAPON_REQUEST_SETUP`.
    const ITEM_AMMO: i32 = 7936;
    const REQUEST_SETUP: f32 = 1.0;
    let windex = args[0];
    let wi = env.call(F_INFO, &[windex])?[0];
    let me = env.global(G_SELF);
    env.set_field_float(me, ITEMS, bitand(env.field_float(me, ITEMS)?, !ITEM_AMMO))?;
    let ammo = bitand(env.field_float(wi, ITEMS)?, ITEM_AMMO);
    env.set_field_float(me, ITEMS, bitor(env.field_float(me, ITEMS)?, ammo as i32))?;
    env.set_field(me, WEAPON, windex[0])?;
    env.set_field(me, WEAPONNAME, env.field(wi, MDL)?)?;
    env.set_field_float(me, AMMOCLIP, 0.0)?;
    env.set_field_float(me, AMMOCLIPMAX, 0.0)?;
    env.call(F_ACTION, &[windex, arg(REQUEST_SETUP)])?;
    Ok(Some([env.vm.globals[0]; 3]))
}

/// `weapon_clear` (`server/weapon.qc`), `self` holding no weapon (kept
/// at -1, the "no weapon at all" mark): its weapon entity cleared, or
/// ready when it switches to none either. Switched by
/// `sv_rust_weapon_setup`.
pub(super) const WEAPON_CLEAR: Rule = Rule {
    function: "weapon_clear",
    cvar: "sv_rust_weapon_setup",
    code: 0x9cbf9753236fd5db,
    parms: &[],
    returns: 0,
    fields: &["weapon", "weaponentity", "switchweapon", "state", "effects"],
    globals: &["self"],
    calls: &[],
    strings: &[],
    run: RuleRun::Acts(weapon_clear),
};

/// `void(void)`.
fn weapon_clear(env: &mut RuleEnv, _: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    const WEAPON: usize = 0;
    const WEAPONENTITY: usize = 1;
    const SWITCHWEAPON: usize = 2;
    const STATE: usize = 3;
    const EFFECTS: usize = 4;
    const G_SELF: usize = 0;
    /// `WEAPON_STATE_CLEAR`, `WEAPON_STATE_READY`.
    const CLEAR: f32 = 0.0;
    const READY: f32 = 4.0;
    let me = env.global(G_SELF);
    if env.field_float(me, WEAPON)? != -1.0 {
        env.set_field_float(me, WEAPON, 0.0)?;
    }
    let we = env.field(me, WEAPONENTITY)?;
    if !Vm::truth(we) {
        return Ok(Some([env.vm.globals[0]; 3]));
    }
    let holding = Vm::truth(env.field(me, WEAPON)?) || Vm::truth(env.field(me, SWITCHWEAPON)?);
    env.set_field_float(we, STATE, if holding { CLEAR } else { READY })?;
    let we = env.field(me, WEAPONENTITY)?;
    env.set_field_float(we, EFFECTS, 0.0)?;
    Ok(Some([env.vm.globals[0]; 3]))
}

/// `weapon_give` (`server/weapon.qc`), weapon `wep` added to what `e`
/// carries (none for 0); `other`, when a player, shown its weapons and,
/// a person, told "You got the ^2…" with `name`. Switched by
/// `sv_rust_weapon_setup`.
pub(super) const WEAPON_GIVE: Rule = Rule {
    function: "weapon_give",
    cvar: "sv_rust_weapon_setup",
    code: 0xce19d5198fabd94c,
    parms: &[1, 1, 1],
    returns: 0,
    fields: &["weapons", "weapons_extra", "classname"],
    globals: &["self", "other"],
    calls: &["weapon_info", "weapon_show_list", "clienttype", "print_to"],
    strings: &["You got the ^2{1}", ""],
    run: RuleRun::Acts(weapon_give),
};

/// `void(entity e, float wep, string name)`.
fn weapon_give(env: &mut RuleEnv, args: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    const WEAPONS: usize = 0;
    const WEAPONS_EXTRA: usize = 1;
    const CLASSNAME: usize = 2;
    const G_SELF: usize = 0;
    const G_OTHER: usize = 1;
    const F_INFO: usize = 0;
    const F_SHOW: usize = 1;
    const F_CLIENTTYPE: usize = 2;
    const F_PRINT_TO: usize = 3;
    const S_YOU_GOT: usize = 0;
    const S_EMPTY: usize = 1;
    /// `VM_CLIENTTYPE_REAL`, `PRINT_INFO`.
    const REAL: f32 = 1.0;
    const PRINT_INFO: f32 = 1.0;
    let (e, wep, name) = (args[0][0], args[1], args[2][0]);
    if !Vm::truth(wep[0]) {
        return Ok(Some([env.vm.globals[0]; 3]));
    }
    let wi = env.call(F_INFO, &[wep])?[0];
    let w = bitor(env.field_float(e, WEAPONS)?, env.field_float(wi, WEAPONS)? as i32);
    env.set_field_float(e, WEAPONS, w)?;
    let w = bitor(env.field_float(e, WEAPONS_EXTRA)?, env.field_float(wi, WEAPONS_EXTRA)? as i32);
    env.set_field_float(e, WEAPONS_EXTRA, w)?;
    let oldself = env.global(G_SELF);
    env.set_global(G_SELF, e);
    if env.field_is(env.global(G_OTHER), CLASSNAME, b"player")? {
        env.call(F_SHOW, &[ent(env.global(G_OTHER))])?;
        if f32::from_bits(env.call(F_CLIENTTYPE, &[ent(env.global(G_OTHER))])?[0]) == REAL {
            let (text, empty) = (env.string(S_YOU_GOT), env.string(S_EMPTY));
            env.call(F_PRINT_TO, &[ent(env.global(G_OTHER)), arg(PRINT_INFO), text, [name, 0, 0], empty, empty])?;
        }
    }
    env.set_global(G_SELF, oldself);
    Ok(Some([env.vm.globals[0]; 3]))
}

/// `weapon_throwable` (`server/weapon.qc`), whether weapon `w` may be
/// thrown: 0 for no weapon bit, and for a start weapon whose ammunition
/// is unlimited (superweapons with `ITEM_UNLIMITED_SUPERWEAPONS`, others
/// with `ITEM_UNLIMITED_WEAPON_AMMO` in `player_start_items`) or that
/// takes none (unless `g_weapon_throw_noammo`); else 1. Switched by
/// `sv_rust_weapon_throwable`.
pub(super) const WEAPON_THROWABLE: Rule = Rule {
    function: "weapon_throwable",
    cvar: "sv_rust_weapon_throwable",
    code: 0xca047c717212b47d,
    parms: &[1],
    returns: 1,
    fields: &["weapons", "weapons_extra"],
    globals: &["player_start_weapons", "player_start_weapons_extra", "player_start_items", "g_weapon_throw_noammo"],
    calls: &["weapon_info", "weapon_ammo_item_code"],
    strings: &[],
    run: RuleRun::Acts(weapon_throwable),
};

/// `float(float w)`.
fn weapon_throwable(env: &mut RuleEnv, args: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    const WEAPONS: usize = 0;
    const WEAPONS_EXTRA: usize = 1;
    const G_START_WEAPONS: usize = 0;
    const G_START_WEAPONS_EXTRA: usize = 1;
    const G_START_ITEMS: usize = 2;
    const G_THROW_NOAMMO: usize = 3;
    const F_INFO: usize = 0;
    const F_AMMO_CODE: usize = 1;
    /// `ITEM_SUPERWEAPON`, `ITEM_UNLIMITED_WEAPON_AMMO`,
    /// `ITEM_UNLIMITED_SUPERWEAPONS`.
    const SUPERWEAPON: f32 = 4096.0;
    const UNLIMITED_AMMO: i32 = 1;
    const UNLIMITED_SUPERWEAPONS: i32 = 2;
    let no = Ok(Some(arg(0.0)));
    let wi = env.call(F_INFO, &[args[0]])?[0];
    if !Vm::truth(env.field(wi, WEAPONS)?) && !Vm::truth(env.field(wi, WEAPONS_EXTRA)?) {
        return no;
    }
    let wa = f32::from_bits(env.call(F_AMMO_CODE, &[args[0]])?[0]);
    // `a || b` on the two masks, the second only when the first is 0.
    let start = bitand(env.global_float(G_START_WEAPONS), env.field_float(wi, WEAPONS)? as i32) != 0.0
        || bitand(env.global_float(G_START_WEAPONS_EXTRA), env.field_float(wi, WEAPONS_EXTRA)? as i32) != 0.0;
    if start {
        let items = env.global_float(G_START_ITEMS);
        if wa == SUPERWEAPON && bitand(items, UNLIMITED_SUPERWEAPONS) != 0.0 {
            return no;
        }
        if wa != SUPERWEAPON && bitand(items, UNLIMITED_AMMO) != 0.0 {
            return no;
        }
        // Start weapons that take no ammunition (the laser) stay.
        if wa == 0.0 && !Vm::truth(env.global(G_THROW_NOAMMO)) {
            return no;
        }
    }
    Ok(Some(arg(1.0)))
}

/// `weapon_carried` (`server/weapon.qc`), whether `cl` holds weapon
/// `wpn` (TRUE 1, FALSE 0) and, with `andammo`, has the ammunition to
/// fire it (`ITEM_UNLIMITED_WEAPON_AMMO`, or `weapon_ammo_check` run as
/// `cl`). With `complain`, at most every 0.2 s (`hasweapon_complain_spam`),
/// a person is told why not: an invalid weapon; no ammunition, with the
/// "unavailable" sound; a weapon the map spawns but `cl` lacks (and, with
/// `g_showweaponspawns` and `self`'s `CLIENT_FLAG_SHOWWEAPONS`, markers on
/// its spawn points); or one the map lacks. Switched by
/// `sv_rust_weapon_carried`.
pub(super) const WEAPON_CARRIED: Rule = Rule {
    function: "weapon_carried",
    cvar: "sv_rust_weapon_carried",
    code: 0x0f3ad5ee19164ba0,
    parms: &[1, 1, 1, 1],
    returns: 1,
    fields: &["hasweapon_complain_spam", "weapon", "weapons", "weapons_extra", "items", "message", "client_flags", "model2", "enemy", "origin"],
    globals: &["self", "time", "weapon_spawned_list", "weapon_spawned_extra_list", "g_showweaponspawns", "weapon_spawn_chain", "world"],
    calls: &["weapon_info", "weapon_ammo_check", "clienttype", "sound_play2", "print_to", "marker_Spawn"],
    strings: &[
        "weapons/unavailable.wav",
        "You don't have any ammo for the ^2{1}",
        "",
        "You do not have the ^2{1}",
        "Requested weapon is ^1NOT AVAILABLE^7 in this map",
        "Invalid weapon",
    ],
    run: RuleRun::Acts(weapon_carried),
};

/// `float(entity cl, float wpn, float andammo, float complain)`.
fn weapon_carried(env: &mut RuleEnv, args: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    const SPAM: usize = 0;
    const WEAPON: usize = 1;
    const WEAPONS: usize = 2;
    const WEAPONS_EXTRA: usize = 3;
    const ITEMS: usize = 4;
    const MESSAGE: usize = 5;
    const CLIENT_FLAGS: usize = 6;
    const MODEL2: usize = 7;
    const ENEMY: usize = 8;
    const ORIGIN: usize = 9;
    const G_SELF: usize = 0;
    const G_TIME: usize = 1;
    const G_SPAWNED: usize = 2;
    const G_SPAWNED_EXTRA: usize = 3;
    const G_SHOWWEAPONSPAWNS: usize = 4;
    const G_SPAWN_CHAIN: usize = 5;
    const G_WORLD: usize = 6;
    const F_INFO: usize = 0;
    const F_AMMO_CHECK: usize = 1;
    const F_CLIENTTYPE: usize = 2;
    const F_SOUND2: usize = 3;
    const F_PRINT_TO: usize = 4;
    const F_MARKER: usize = 5;
    const S_UNAVAILABLE: usize = 0;
    const S_NO_AMMO: usize = 1;
    const S_EMPTY: usize = 2;
    const S_NOT_HAVE: usize = 3;
    const S_NOT_IN_MAP: usize = 4;
    const S_INVALID: usize = 5;
    /// `VM_CLIENTTYPE_REAL`, `PRINT_INFO`, `ITEM_UNLIMITED_WEAPON_AMMO`,
    /// `CLIENT_FLAG_SHOWWEAPONS`.
    const REAL: f32 = 1.0;
    const PRINT_INFO: f32 = 1.0;
    const UNLIMITED_AMMO: i32 = 1;
    const SHOWWEAPONS: i32 = 2;
    let (cl, wpn, andammo) = (args[0][0], args[1], args[2][0]);
    let mut complain = args[3][0];
    let time = env.global_float(G_TIME);
    if time < env.field_float(cl, SPAM)? {
        complain = 0.0f32.to_bits();
    }
    let complain = Vm::truth(complain);
    if complain {
        env.set_field_float(cl, SPAM, time + 0.2)?;
    }
    let real = |env: &mut RuleEnv| -> anyhow::Result<bool> { Ok(f32::from_bits(env.call(F_CLIENTTYPE, &[ent(cl)])?[0]) == REAL) };
    let wi = env.call(F_INFO, &[wpn])?[0];
    let empty = env.string(S_EMPTY);
    if !Vm::truth(env.field(wi, WEAPON)?) {
        if complain && real(env)? {
            env.call(F_PRINT_TO, &[ent(cl), arg(PRINT_INFO), env.string(S_INVALID), empty, empty, empty])?;
        }
        return Ok(Some(arg(0.0)));
    }
    // `a || b` on the two masks, the second only when the first is 0.
    let has = bitand(env.field_float(cl, WEAPONS)?, env.field_float(wi, WEAPONS)? as i32) != 0.0
        || bitand(env.field_float(cl, WEAPONS_EXTRA)?, env.field_float(wi, WEAPONS_EXTRA)? as i32) != 0.0;
    if has {
        if Vm::truth(andammo) {
            let enough = if bitand(env.field_float(cl, ITEMS)?, UNLIMITED_AMMO) != 0.0 {
                true
            } else {
                let oldself = env.global(G_SELF);
                env.set_global(G_SELF, cl);
                let f = env.call(F_AMMO_CHECK, &[ent(wi)])?[0];
                env.set_global(G_SELF, oldself);
                Vm::truth(f)
            };
            if !enough {
                if complain && real(env)? {
                    env.call(F_SOUND2, &[ent(cl), env.string(S_UNAVAILABLE)])?;
                    let message = [env.field(wi, MESSAGE)?, 0, 0];
                    env.call(F_PRINT_TO, &[ent(cl), arg(PRINT_INFO), env.string(S_NO_AMMO), message, empty, empty])?;
                }
                return Ok(Some(arg(0.0)));
            }
        }
        return Ok(Some(arg(1.0)));
    }
    if complain && real(env)? {
        let spawned = bitand(env.global_float(G_SPAWNED), env.field_float(wi, WEAPONS)? as i32) != 0.0
            || bitand(env.global_float(G_SPAWNED_EXTRA), env.field_float(wi, WEAPONS_EXTRA)? as i32) != 0.0;
        if spawned {
            let message = [env.field(wi, MESSAGE)?, 0, 0];
            env.call(F_PRINT_TO, &[ent(cl), arg(PRINT_INFO), env.string(S_NOT_HAVE), message, empty, empty])?;
            // `self`'s flag, as the QuakeC reads it, not `cl`'s.
            if Vm::truth(env.global(G_SHOWWEAPONSPAWNS)) && bitand(env.field_float(env.global(G_SELF), CLIENT_FLAGS)?, SHOWWEAPONS) != 0.0 {
                let s = [env.field(wi, MODEL2)?, 0, 0];
                let mut e = env.global(G_SPAWN_CHAIN);
                while Vm::truth(e) {
                    // The spawn point of another weapon is skipped.
                    let w = env.field_float(e, WEAPONS)?;
                    let other = !Vm::truth(w.to_bits()) || w != env.field_float(wi, WEAPONS)?;
                    let x = env.field_float(e, WEAPONS_EXTRA)?;
                    let other_extra = !Vm::truth(x.to_bits()) || x != env.field_float(wi, WEAPONS_EXTRA)?;
                    if !(other && other_extra) {
                        let world = [env.global(G_WORLD), 0, 0];
                        let origin = env.field_vector(e, ORIGIN)?;
                        let enemy = [env.field_ofs(ENEMY), 0, 0];
                        env.call(F_MARKER, &[s, arg(1.0), arg(0.0), world, origin, ent(cl), arg(0.0), world, enemy, arg(0.0)])?;
                    }
                    e = env.field(e, ENEMY)?;
                }
            }
        } else {
            env.call(F_PRINT_TO, &[ent(cl), arg(PRINT_INFO), env.string(S_NOT_IN_MAP), empty, empty, empty])?;
        }
        env.call(F_SOUND2, &[ent(cl), env.string(S_UNAVAILABLE)])?;
    }
    Ok(Some(arg(0.0)))
}

/// `weapon_shotorg_adjust` (`server/weapon.qc`), a weapon's shot origin
/// `vecs` (forward, left, up from the view) moved for the akimbo ghost
/// `_akimbo_active` (2 mirrored, 3 centred; its side 1.2 times as far),
/// `g_shootfromeye` (from the eye) or `g_shootfromcenter` (centred, 4
/// lower), and, for the `visual` origin, the owner's `cl_gunalign`. The
/// `-y` of the QuakeC is `0 - y`: a 0 stays +0. Switched by
/// `sv_rust_weapon_shotorg`.
pub(super) const WEAPON_SHOTORG_ADJUST: Rule = Rule {
    function: "weapon_shotorg_adjust",
    cvar: "sv_rust_weapon_shotorg",
    code: 0xc9c2049092b2c020,
    parms: &[3, 1, 1, 1],
    returns: 3,
    fields: &["owner", "cvar_cl_gunalign"],
    globals: &["self", "g_shootfromeye", "g_shootfromcenter"],
    calls: &["weapon_shotorg_adjustfromclient"],
    strings: &[],
    run: RuleRun::Acts(weapon_shotorg_adjust),
};

/// `vector(vector vecs, float y_is_right, float visual, float _akimbo_active)`.
fn weapon_shotorg_adjust(env: &mut RuleEnv, args: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    const OWNER: usize = 0;
    const GUNALIGN: usize = 1;
    const G_SELF: usize = 0;
    const G_FROMEYE: usize = 1;
    const G_FROMCENTER: usize = 2;
    const F_FROMCLIENT: usize = 0;
    /// `cl_gunalign`'s bit allowing a centred gun.
    const ALLOW_CENTER: i32 = 8;
    let [mut x, mut y, mut z] = args[0].map(f32::from_bits);
    let (y_is_right, visual, akimbo) = (args[1], Vm::truth(args[2][0]), args[3][0]);
    let vecs = |x: f32, y: f32, z: f32| Ok(Some([x, y, z].map(f32::to_bits)));
    let eye = Vm::truth(env.global(G_FROMEYE));
    let center = Vm::truth(env.global(G_FROMCENTER));
    if Vm::truth(akimbo) {
        let akimbo = f32::from_bits(akimbo);
        if akimbo == 2.0 {
            y = 0.0 - y;
        } else if akimbo == 3.0 {
            y = 0.0;
        }
        if !visual {
            if eye {
                z = 0.0;
            } else if center {
                z -= 4.0;
            }
        }
        y *= 1.2;
        return vecs(x, y, z);
    }
    let from_client = |env: &mut RuleEnv, allow: [u32; 3]| env.call(F_FROMCLIENT, &[args[0], y_is_right, allow]);
    if eye || center {
        if visual {
            return Ok(Some(from_client(env, arg(1.0))?));
        }
        y = 0.0;
        z = if eye { 0.0 } else { z - 4.0 };
        return vecs(x, y, z);
    }
    if visual {
        let owner = env.field(env.global(G_SELF), OWNER)?;
        let allow = bitand(env.field_float(owner, GUNALIGN)?, ALLOW_CENTER);
        let v = from_client(env, arg(allow))?;
        [x, y, z] = v.map(f32::from_bits);
    }
    vecs(x, y, z)
}

/// `weapon_shotorg_adjustfromclient` (`server/weapon.qc`), a shot origin
/// `vecs` on the side the owner's `cl_gunalign` (its low 3 bits) asks: 1
/// right (unchanged), 2 left (`0 - y`), 4 left, or centred (no side, 4
/// lower) when `allowcenter`; any other value as 3, centred when
/// `allowcenter`, else right. `y_is_right` is unused. Switched by
/// `sv_rust_weapon_shotorg`.
pub(super) const WEAPON_SHOTORG_ADJUSTFROMCLIENT: Rule = Rule {
    function: "weapon_shotorg_adjustfromclient",
    cvar: "sv_rust_weapon_shotorg",
    code: 0x23a97164c0f6431d,
    parms: &[3, 1, 1],
    returns: 3,
    fields: &["owner", "cvar_cl_gunalign"],
    globals: &["self"],
    calls: &[],
    strings: &[],
    run: RuleRun::Acts(weapon_shotorg_adjustfromclient),
};

/// `vector(vector vecs, float y_is_right, float allowcenter)`.
fn weapon_shotorg_adjustfromclient(env: &mut RuleEnv, args: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    const OWNER: usize = 0;
    const GUNALIGN: usize = 1;
    const G_SELF: usize = 0;
    let [x, mut y, mut z] = args[0].map(f32::from_bits);
    let allowcenter = Vm::truth(args[2][0]);
    let owner = env.field(env.global(G_SELF), OWNER)?;
    let align = bitand(env.field_float(owner, GUNALIGN)?, 7);
    if align == 2.0 || (align == 4.0 && !allowcenter) {
        y = 0.0 - y;
    } else if align != 1.0 && allowcenter {
        y = 0.0;
        z -= 4.0;
    }
    Ok(Some([x, y, z].map(f32::to_bits)))
}

/// `weapon_attach_to_shotorg` (`server/weapon.qc`), a shot's muzzle
/// flash `flash` owned by `self`, turned at random: with
/// `sv_qcweaponanimation` 50 ahead of the shot origin along the shot,
/// else attached to the view weapon's "shot" tag at `offset`, seen only
/// by the (akimbo) owner, and a copy attached to the weapon others see
/// (at its `oldorigin` plus `offset` when that is set ahead). Switched by
/// `sv_rust_weapon_shotorg`.
pub(super) const WEAPON_ATTACH_TO_SHOTORG: Rule = Rule {
    function: "weapon_attach_to_shotorg",
    cvar: "sv_rust_weapon_shotorg",
    code: 0xf5f52ed96f77e155,
    parms: &[1, 3],
    returns: 0,
    fields: &["owner", "angles", "weaponentity", "viewmodelforclient", "oldorigin", "exteriorweaponentity"],
    globals: &["self", "sv_qcweaponanimation", "weapon_shotorg", "weapon_shotdir"],
    calls: &["random", "setorigin", "vectoangles", "weapon_setattachment", "spawn", "copyentity", "akimbo_owner", "setattachment"],
    strings: &["shot", ""],
    run: RuleRun::Acts(weapon_attach_to_shotorg),
};

/// `void(entity flash, vector offset)`.
fn weapon_attach_to_shotorg(env: &mut RuleEnv, args: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    const OWNER: usize = 0;
    const ANGLES: usize = 1;
    const WEAPONENTITY: usize = 2;
    const VIEWMODELFORCLIENT: usize = 3;
    const OLDORIGIN: usize = 4;
    const EXTERIOR: usize = 5;
    const G_SELF: usize = 0;
    const G_QCANIMATION: usize = 1;
    const G_SHOTORG: usize = 2;
    const G_SHOTDIR: usize = 3;
    const F_RANDOM: usize = 0;
    const F_SETORIGIN: usize = 1;
    const F_VECTOANGLES: usize = 2;
    const F_SETATTACHMENT_TAG: usize = 3;
    const F_SPAWN: usize = 4;
    const F_COPYENTITY: usize = 5;
    const F_AKIMBO_OWNER: usize = 6;
    const F_SETATTACHMENT: usize = 7;
    const S_SHOT: usize = 0;
    const S_EMPTY: usize = 1;
    let (flash, offset) = (args[0][0], args[1]);
    let me = env.global(G_SELF);
    env.set_field(flash, OWNER, me)?;
    // `angles_z`, a turn at random.
    let spin = |env: &mut RuleEnv| -> anyhow::Result<()> {
        let turn = f32::from_bits(env.call(F_RANDOM, &[])?[0]) * 360.0;
        let mut angles = env.field_vector(flash, ANGLES)?.map(f32::from_bits);
        angles[2] = turn;
        env.set_field_vec(flash, ANGLES, angles)
    };
    spin(env)?;
    if Vm::truth(env.global(G_QCANIMATION)) {
        let (org, dir) = (env.global_vec(G_SHOTORG), env.global_vec(G_SHOTDIR));
        let at = [0, 1, 2].map(|k| org[k] + dir[k] * 50.0);
        env.call(F_SETORIGIN, &[ent(flash), vec3(at)])?;
        let angles = env.call(F_VECTOANGLES, &[vec3(dir)])?;
        env.set_field_vec(flash, ANGLES, angles.map(f32::from_bits))?;
        spin(env)?;
        return Ok(Some([env.vm.globals[0]; 3]));
    }
    let we = env.field(me, WEAPONENTITY)?;
    env.call(F_SETATTACHMENT_TAG, &[ent(flash), ent(we), env.string(S_SHOT)])?;
    env.call(F_SETORIGIN, &[ent(flash), offset])?;
    let xflash = env.call(F_SPAWN, &[])?[0];
    env.call(F_COPYENTITY, &[ent(flash), ent(xflash)])?;
    let owner = env.call(F_AKIMBO_OWNER, &[ent(me)])?[0];
    env.set_field(flash, VIEWMODELFORCLIENT, owner)?;
    let we = env.field(me, WEAPONENTITY)?;
    if env.field_float(we, OLDORIGIN)? > 0.0 {
        let exterior = env.field(me, EXTERIOR)?;
        env.call(F_SETATTACHMENT, &[ent(xflash), ent(exterior), env.string(S_EMPTY)])?;
        let we = env.field(me, WEAPONENTITY)?;
        let old = env.field_vec(we, OLDORIGIN)?;
        let off = offset.map(f32::from_bits);
        env.call(F_SETORIGIN, &[ent(xflash), vec3([0, 1, 2].map(|k| old[k] + off[k]))])?;
    } else {
        let exterior = env.field(me, EXTERIOR)?;
        env.call(F_SETATTACHMENT_TAG, &[ent(xflash), ent(exterior), env.string(S_SHOT)])?;
    }
    Ok(Some([env.vm.globals[0]; 3]))
}

/// `weaypon_cycle_get` (`server/weapon.qc`, so spelled), the weapon of
/// the list `weaponorder` (weapon numbers) that `pl` switches to: going
/// `dir` (0 the first it can use, above 0 the one after its
/// `switchweapon`, below 0 the one before; else the first), only those of
/// impulse `imp` (when `imp >= 0`) the map spawns or `pl` holds, and that
/// `weapon_carried` finds with ammunition (unless
/// `g_weapon_switch_to_empty`); 0 for none. With `complain`, the list is
/// shown and, by turns (`self`'s `weaponcomplainindex`), one of them
/// says why it can't be used. Switched by `sv_rust_weapon_cycle`.
pub(super) const WEAYPON_CYCLE_GET: Rule = Rule {
    function: "weaypon_cycle_get",
    cvar: "sv_rust_weapon_cycle",
    code: 0x25760e36cf5935fc,
    parms: &[1, 1, 1, 1, 1],
    returns: 1,
    fields: &["impulse", "weapons", "weapons_extra", "switchweapon", "weaponcomplainindex"],
    globals: &["self", "weapon_spawned_list", "weapon_spawned_extra_list", "g_weapon_switch_to_empty"],
    calls: &["tokenize_console", "argv", "vm_stof", "weapon_info", "weapon_carried", "weapon_show_list", "math_mod"],
    strings: &[],
    run: RuleRun::Acts(weaypon_cycle_get),
};

/// `float(entity pl, string weaponorder, float dir, float imp, float complain)`.
fn weaypon_cycle_get(env: &mut RuleEnv, args: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    const IMPULSE: usize = 0;
    const WEAPONS: usize = 1;
    const WEAPONS_EXTRA: usize = 2;
    const SWITCHWEAPON: usize = 3;
    const COMPLAININDEX: usize = 4;
    const G_SELF: usize = 0;
    const G_SPAWNED: usize = 1;
    const G_SPAWNED_EXTRA: usize = 2;
    const G_TO_EMPTY: usize = 3;
    const F_TOKENIZE: usize = 0;
    const F_ARGV: usize = 1;
    const F_STOF: usize = 2;
    const F_INFO: usize = 3;
    const F_CARRIED: usize = 4;
    const F_SHOW_LIST: usize = 5;
    const F_MOD: usize = 6;
    let (pl, order) = (args[0][0], args[1]);
    let (dir, imp, complain) = (f32::from_bits(args[2][0]), f32::from_bits(args[3][0]), Vm::truth(args[4][0]));
    let n = f32::from_bits(env.call(F_TOKENIZE, &[order])?[0]);
    // The `i`th weapon of the list, if it is one to look at: of the
    // impulse asked, and spawned by the map or held by `pl`.
    let want = |env: &mut RuleEnv, i: f32| -> anyhow::Result<Option<f32>> {
        let word = env.call(F_ARGV, &[arg(i)])?;
        let w = env.call(F_STOF, &[word])?[0];
        let wi = env.call(F_INFO, &[[w, 0, 0]])?[0];
        if imp >= 0.0 && env.field_float(wi, IMPULSE)? != imp {
            return Ok(None);
        }
        let (bits, extra) = (env.field_float(wi, WEAPONS)?, env.field_float(wi, WEAPONS_EXTRA)?);
        let seen = bitand(bits, env.global_float(G_SPAWNED) as i32) != 0.0
            || bitand(extra, env.global_float(G_SPAWNED_EXTRA) as i32) != 0.0
            || bitand(bits, env.field_float(pl, WEAPONS)? as i32) != 0.0
            || bitand(extra, env.field_float(pl, WEAPONS_EXTRA)? as i32) != 0.0;
        Ok(seen.then_some(f32::from_bits(w)))
    };
    let andammo = |env: &RuleEnv| arg(if Vm::truth(env.global(G_TO_EMPTY)) { 0.0 } else { 1.0 });
    let (mut first_valid, mut prev_valid) = (0.0f32, 0.0f32);
    let (mut switchtonext, mut switchtolast) = (dir == 0.0, false);
    let mut c = 0.0f32;
    let mut i = 0.0f32;
    while i < n {
        if let Some(w) = want(env, i)? {
            c += 1.0;
            let ammo = andammo(env);
            if Vm::truth(env.call(F_CARRIED, &[ent(pl), arg(w), ammo, arg(0.0)])?[0]) {
                if switchtonext {
                    return Ok(Some(arg(w)));
                }
                if !Vm::truth(first_valid.to_bits()) {
                    first_valid = w;
                }
                if w == env.field_float(pl, SWITCHWEAPON)? {
                    if dir >= 0.0 {
                        switchtonext = true;
                    } else if Vm::truth(prev_valid.to_bits()) {
                        return Ok(Some(arg(prev_valid)));
                    } else {
                        switchtolast = true;
                    }
                }
                prev_valid = w;
            }
        }
        i += 1.0;
    }
    // One complaint, for one weapon of the button pressed.
    if complain {
        env.call(F_SHOW_LIST, &[ent(pl)])?;
        let me = env.global(G_SELF);
        let index = env.field_float(me, COMPLAININDEX)? + 1.0;
        env.set_field_float(me, COMPLAININDEX, index)?;
        if Vm::truth(c.to_bits()) {
            let index = env.field(me, COMPLAININDEX)?;
            c = f32::from_bits(env.call(F_MOD, &[[index, 0, 0], arg(c)])?[0]) + 1.0;
        }
        let mut i = 0.0f32;
        while i < n {
            if let Some(w) = want(env, i)? {
                c -= 1.0;
                if c <= 0.0 {
                    let ammo = andammo(env);
                    env.call(F_CARRIED, &[ent(pl), arg(w), ammo, arg(1.0)])?;
                    break;
                }
            }
            i += 1.0;
        }
    }
    if Vm::truth(first_valid.to_bits()) {
        return Ok(Some(arg(if switchtolast { prev_valid } else { first_valid })));
    }
    Ok(Some(arg(0.0)))
}

/// `weapon_best` (`server/weapon.qc`), the first weapon of `e`'s own
/// priority list (`cl_weaponpriority`) that `e` can use, 0 for none.
/// Switched by `sv_rust_weapon_cycle`.
pub(super) const WEAPON_BEST: Rule = Rule {
    function: "weapon_best",
    cvar: "sv_rust_weapon_cycle",
    code: 0xaf6db8259ce41004,
    parms: &[1],
    returns: 1,
    fields: &["cvar_cl_weaponpriority"],
    globals: &[],
    calls: &["weaypon_cycle_get"],
    strings: &[],
    run: RuleRun::Acts(weapon_best),
};

/// `float(entity e)`.
fn weapon_best(env: &mut RuleEnv, args: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    const PRIORITY: usize = 0;
    const F_CYCLE_GET: usize = 0;
    let e = args[0][0];
    let order = [env.field(e, PRIORITY)?, 0, 0];
    let w = env.call(F_CYCLE_GET, &[ent(e), order, arg(0.0), arg(-1.0), arg(0.0)])?;
    Ok(Some(w))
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


/// `weapon_clip_reload` (`server/weapon/clip.qc`): player `self`'s
/// magazine (field `clipfield`, from ammunition field `ammofield`)
/// reloaded unless full: without enough ammunition for either attack
/// (`ammo1`, `ammo2`; unlimited ammunition always has) it is marked for
/// a later reload and, unless `g_weapon_switch_to_empty`, the best
/// weapon taken (not while akimbo); else, unless the gun is already
/// reloading, the gun ready to be switched away, `reloadsound` played,
/// the next attack put off `reloadtime` and a second more, and the
/// reload frame run until `reloadandready`. Switched by
/// `sv_rust_weapon_clip`.
pub(super) const WEAPON_CLIP_RELOAD: Rule = Rule {
    function: "weapon_clip_reload",
    cvar: "sv_rust_weapon_clip",
    code: 0x4579aa2f64363b85,
    parms: &[1, 1, 1, 1, 1, 1, 1],
    returns: 0,
    fields: &["ammoclipmax", "items", "weaponentity", "wframe", "state", "weapon"],
    globals: &["self", "time", "g_weapon_switch_to_empty"],
    calls: &[
        "weapon_clip_checkmaxbullets",
        "vm_sound",
        "attack_finished_for##GETFP",
        "max",
        "weapon_thinkf",
        "min",
        "akimbo_active",
        "weapon_best",
        "weapon_switch_force",
    ],
    strings: &[],
    run: RuleRun::Acts(|env, a| {
        const AMMOCLIPMAX: usize = 0;
        const ITEMS: usize = 1;
        const WEAPONENTITY: usize = 2;
        const WFRAME: usize = 3;
        const STATE: usize = 4;
        const WEAPON: usize = 5;
        const G_SELF: usize = 0;
        const G_TIME: usize = 1;
        const G_SWITCH_TO_EMPTY: usize = 2;
        const F_CHECKMAX: usize = 0;
        const F_SOUND: usize = 1;
        const F_FINISHED: usize = 2;
        const F_MAX: usize = 3;
        const F_THINKF: usize = 4;
        const F_MIN: usize = 5;
        const F_AKIMBO: usize = 6;
        const F_BEST: usize = 7;
        const F_SWITCH: usize = 8;
        /// `ITEM_UNLIMITED_WEAPON_AMMO`, `WEAPON_FRAME_RELOAD`,
        /// `WEAPON_STATE_READY`, `WEAPON_FIRST`, `CHAN_WEAPON2`,
        /// `VOL_BASE`, `ATTN_NORM`; -1 marks a magazine to reload later.
        const UNLIMITED_AMMO: i32 = 1;
        const FRAME_RELOAD: f32 = 3.0;
        const STATE_READY: f32 = 4.0;
        const WEAPON_FIRST: f32 = 1.0;
        const CHAN_WEAPON2: f32 = 5.0;
        const VOL_BASE: f32 = 0.7;
        const ATTN_NORM: f32 = 0.5;
        const RELOAD_LATER: f32 = -1.0;
        let (ammofield, clipfield) = (a[0][0], a[1][0]);
        let done = |env: &RuleEnv| Ok(Some([env.vm.globals[0]; 3]));
        let read = |env: &RuleEnv, e: u32, ofs: u32| -> anyhow::Result<f32> {
            let v = env.field_by_ofs(e, ofs)?.ok_or_else(|| anyhow::anyhow!("weapon_clip_reload: field {ofs} past the entity's"))?;
            Ok(f32::from_bits(v))
        };
        env.call(F_CHECKMAX, &[a[0], a[1], a[2], a[3]])?;
        let me = env.global(G_SELF);
        if read(env, me, clipfield)? >= env.field_float(me, AMMOCLIPMAX)? {
            return done(env);
        }
        if bitand(env.field_float(me, ITEMS)?, UNLIMITED_AMMO) == 0.0 {
            let ammo = read(env, me, ammofield)?;
            let least = f32::from_bits(env.call(F_MIN, &[a[2], a[3]])?[0]);
            if ammo < least {
                if !env.global_true(G_SWITCH_TO_EMPTY) {
                    let me = env.global(G_SELF);
                    env.set_field_by_ofs(me, clipfield, RELOAD_LATER.to_bits())?;
                    if f32::from_bits(env.call(F_AKIMBO, &[ent(me)])?[0]) < 2.0 {
                        let me = env.global(G_SELF);
                        let best = env.call(F_BEST, &[ent(me)])?;
                        let me = env.global(G_SELF);
                        env.call(F_SWITCH, &[ent(me), best])?;
                    }
                }
                return done(env);
            }
        }
        let me = env.global(G_SELF);
        let gun = env.field(me, WEAPONENTITY)?;
        if gun != 0 {
            if env.field_float(gun, WFRAME)? == FRAME_RELOAD {
                return done(env);
            }
            env.set_field_float(gun, STATE, STATE_READY)?;
        }
        env.call(F_SOUND, &[ent(me), arg(CHAN_WEAPON2), a[4], arg(VOL_BASE), arg(ATTN_NORM)])?;
        let me = env.global(G_SELF);
        let ofs = env.call(F_FINISHED, &[arg(env.field_float(me, WEAPON)? - WEAPON_FIRST)])?[0];
        let finished = read(env, me, ofs)?;
        let latest = f32::from_bits(env.call(F_MAX, &[arg(env.global_float(G_TIME)), arg(finished)])?[0]);
        let t = latest + f32::from_bits(a[5][0]) + 1.0;
        let me = env.global(G_SELF);
        let ofs = env.call(F_FINISHED, &[arg(env.field_float(me, WEAPON)? - WEAPON_FIRST)])?[0];
        env.set_field_by_ofs(me, ofs, t.to_bits())?;
        env.call(F_THINKF, &[arg(FRAME_RELOAD), a[5], a[6]])?;
        let me = env.global(G_SELF);
        env.set_field_by_ofs(me, clipfield, RELOAD_LATER.to_bits())?;
        done(env)
    }),
};

/// `weapon_clip_checkmaxbullets` (`server/weapon/clip.qc`): player
/// `self`'s magazine (field `clipfield`) cut down to the most it may
/// hold: its size, or with limited ammunition the shots left in field
/// `ammofield` at the cheaper attack's cost (`ammo1`, `ammo2`). Returns
/// whether it holds that much. Switched by `sv_rust_weapon_clip`.
pub(super) const WEAPON_CLIP_CHECKMAXBULLETS: Rule = Rule {
    function: "weapon_clip_checkmaxbullets",
    cvar: "sv_rust_weapon_clip",
    code: 0x598d08768a38bbcc,
    parms: &[1, 1, 1, 1],
    returns: 1,
    fields: &["items", "ammoclipmax"],
    globals: &["self"],
    calls: &["min", "floor"],
    strings: &[],
    run: RuleRun::Acts(|env, a| {
        const ITEMS: usize = 0;
        const AMMOCLIPMAX: usize = 1;
        /// `ITEM_UNLIMITED_WEAPON_AMMO`.
        const UNLIMITED_AMMO: i32 = 1;
        let (ammofield, clipfield) = (a[0][0], a[1][0]);
        let read = |env: &RuleEnv, e: u32, ofs: u32| -> anyhow::Result<f32> {
            let v = env.field_by_ofs(e, ofs)?.ok_or_else(|| anyhow::anyhow!("weapon_clip_checkmaxbullets: field {ofs} past the entity's"))?;
            Ok(f32::from_bits(v))
        };
        let me = env.global(0);
        let maxbulls = if bitand(env.field_float(me, ITEMS)?, UNLIMITED_AMMO) != 0.0 {
            env.field_float(me, AMMOCLIPMAX)?
        } else {
            let size = env.field_float(me, AMMOCLIPMAX)?;
            let ammo = read(env, me, ammofield)?;
            let cost = f32::from_bits(env.call(0, &[a[2], a[3]])?[0]);
            let shots = env.call(1, &[arg(qdiv(ammo, cost))])?;
            f32::from_bits(env.call(0, &[arg(size), shots])?[0])
        };
        let me = env.global(0);
        if read(env, me, clipfield)? > maxbulls {
            env.set_field_by_ofs(me, clipfield, maxbulls.to_bits())?;
        }
        Ok(float(if read(env, me, clipfield)? == maxbulls { 1.0 } else { 0.0 }))
    }),
};

/// `weapon_uzi_fire1_02` (`server/weapon/uzi.qc`), the machine gun's
/// sustained fire frame: ready again when the weapon is being switched,
/// the player may not fire or the magazine is empty; while the primary
/// button is held, another bullet (or the best weapon taken when the
/// nails run short) and this frame again; else ready after the refire.
/// Switched by `sv_rust_weapon_uzi_attack`.
pub(super) const WEAPON_UZI_FIRE1_02: Rule = Rule {
    function: "weapon_uzi_fire1_02",
    cvar: "sv_rust_weapon_uzi_attack",
    code: 0xca40bf843b96f5f2,
    parms: &[],
    returns: 0,
    fields: &["weapon", "switchweapon", "uzi_ammoclip", "items", "bulletcounter", "ammo_nails"],
    globals: &[
        "self",
        "g_balance_uzi_magazinecapacity",
        "uzi_buttonatck1",
        "g_balance_uzi_sustained_ammo",
        "g_balance_uzi_sustained_refire",
    ],
    calls: &[
        "weapon_ready",
        "player_can_fire",
        "weapon_uzi_attack",
        "weapon_thinkf",
        "weapon_uzi_fire1_02",
        "weapon_best",
        "weapon_switch_force",
    ],
    strings: &[],
    run: RuleRun::Acts(|env, _| {
        const WEAPON: usize = 0;
        const SWITCHWEAPON: usize = 1;
        const UZI_AMMOCLIP: usize = 2;
        const ITEMS: usize = 3;
        const BULLETCOUNTER: usize = 4;
        const AMMO_NAILS: usize = 5;
        const G_SELF: usize = 0;
        const G_MAGAZINE: usize = 1;
        const G_BUTTON: usize = 2;
        const G_AMMO: usize = 3;
        const G_REFIRE: usize = 4;
        const F_READY: usize = 0;
        const F_CAN_FIRE: usize = 1;
        const F_ATTACK: usize = 2;
        const F_THINKF: usize = 3;
        const F_SELF: usize = 4;
        const F_BEST: usize = 5;
        const F_SWITCH: usize = 6;
        /// `ITEM_UNLIMITED_WEAPON_AMMO`, `WEAPON_UZI`,
        /// `WEAPON_FRAME_FIRE1`.
        const UNLIMITED_AMMO: i32 = 1;
        const WEAPON_UZI: f32 = 3.0;
        const FRAME_FIRE1: f32 = 0.0;
        let done = |env: &RuleEnv| Ok(Some([env.vm.globals[0]; 3]));
        let me = env.global(G_SELF);
        let stop = env.field_float(me, WEAPON)? != env.field_float(me, SWITCHWEAPON)?
            || !Vm::truth(env.call(F_CAN_FIRE, &[ent(me), arg(1.0)])?[0])
            || (env.global_true(G_MAGAZINE) && env.field_float(env.global(G_SELF), UZI_AMMOCLIP)? <= 0.0);
        if stop {
            env.call(F_READY, &[])?;
            return done(env);
        }
        let me = env.global(G_SELF);
        let button = env.global(G_BUTTON);
        let held = env.field_by_ofs(me, button)?.ok_or_else(|| anyhow::anyhow!("weapon_uzi_fire1_02: field {button} past the entity's"))?;
        if Vm::truth(held) {
            if bitand(env.field_float(me, ITEMS)?, UNLIMITED_AMMO) == 0.0 && !(env.field_float(me, AMMO_NAILS)? >= env.global_float(G_AMMO)) {
                let best = env.call(F_BEST, &[ent(me)])?;
                let me = env.global(G_SELF);
                env.call(F_SWITCH, &[ent(me), best])?;
                env.call(F_READY, &[])?;
                return done(env);
            }
            env.set_field_float(me, BULLETCOUNTER, env.field_float(me, BULLETCOUNTER)? + 1.0)?;
            env.call(F_ATTACK, &[arg(WEAPON_UZI)])?;
            let again = env.function(F_SELF);
            env.call(F_THINKF, &[arg(FRAME_FIRE1), [env.global(G_REFIRE), 0, 0], [again, 0, 0]])?;
        } else {
            let ready = env.function(F_READY);
            env.call(F_THINKF, &[arg(FRAME_FIRE1), [env.global(G_REFIRE), 0, 0], [ready, 0, 0]])?;
        }
        done(env)
    }),
};

/// `weapon_nex_whoosh` (`server/weapon/nex.qc`): the whoosh of a beam
/// from `start` to `end` played to each real client but the shooter
/// `self`, those it hit and those watching the shooter: at the beam's
/// point nearest to it, louder the nearer (silent from 512 units), one
/// of three sounds drawn at random, from one sound entity removed
/// afterwards. `msg_entity` is the loop's client, left as the QuakeC
/// leaves it. Switched by `sv_rust_weapon_nex_attack`.
pub(super) const WEAPON_NEX_WHOOSH: Rule = Rule {
    function: "weapon_nex_whoosh",
    cvar: "sv_rust_weapon_nex_attack",
    code: 0xb64ebf3f06c2d5c3,
    parms: &[3, 3],
    returns: 0,
    fields: &["flags", "railgunhit", "clientcamera", "origin"],
    globals: &["self", "msg_entity", "client_max_count"],
    calls: &["normalize", "vlen", "nextent", "vm_num_for_edict", "clienttype", "bound", "random", "floor", "vm_ftos", "vm_strcat", "sound_to_at", "spawn", "remove"],
    strings: &["weapons/nexwhoosh", ".wav"],
    run: RuleRun::Acts(|env, a| {
        const FLAGS: usize = 0;
        const RAILGUNHIT: usize = 1;
        const CLIENTCAMERA: usize = 2;
        const ORIGIN: usize = 3;
        const G_SELF: usize = 0;
        const G_MSG_ENTITY: usize = 1;
        const G_MAX: usize = 2;
        const F_NORMALIZE: usize = 0;
        const F_VLEN: usize = 1;
        const F_NEXTENT: usize = 2;
        const F_NUM: usize = 3;
        const F_CLIENTTYPE: usize = 4;
        const F_BOUND: usize = 5;
        const F_RANDOM: usize = 6;
        const F_FLOOR: usize = 7;
        const F_FTOS: usize = 8;
        const F_STRCAT: usize = 9;
        const F_SOUND_TO_AT: usize = 10;
        const F_SPAWN: usize = 11;
        const F_REMOVE: usize = 12;
        /// `FLAG_CLIENT`, `VM_CLIENTTYPE_REAL`, `MSG_ONE`,
        /// `CHAN_PROJECTILE`, `VOL_BASE`, `ATTN_NONE`, and 1/512.
        const FLAG_CLIENT: i32 = 8;
        const CLIENTTYPE_REAL: f32 = 1.0;
        const MSG_ONE: f32 = 1.0;
        const CHAN_PROJECTILE: f32 = 4.0;
        const VOL_BASE: f32 = 0.7;
        const ATTN_NONE: f32 = 0.0;
        const PER_512: f32 = 0.001953125;
        let fl = |r: [u32; 3]| f32::from_bits(r[0]);
        let vec = |r: [u32; 3]| r.map(f32::from_bits);
        let (start, end) = (vec(a[0]), vec(a[1]));
        let mut pseudo = 0u32;
        let dir = vec(env.call(F_NORMALIZE, &[vec3(rexuiz_game::quakec::sub(end, start))])?);
        let length = env.call(F_VLEN, &[vec3(rexuiz_game::quakec::sub(start, end))])?;
        env.set_global(G_MSG_ENTITY, 0);
        loop {
            let e = env.call(F_NEXTENT, &[ent(env.global(G_MSG_ENTITY))])?[0];
            env.set_global(G_MSG_ENTITY, e);
            if e == 0 || !(fl(env.call(F_NUM, &[ent(e)])?) <= env.global_float(G_MAX)) {
                break;
            }
            if bitand(env.field_float(e, FLAGS)?, FLAG_CLIENT) == 0.0 || fl(env.call(F_CLIENTTYPE, &[ent(e)])?) != CLIENTTYPE_REAL {
                continue;
            }
            let me = env.global(G_SELF);
            if e == me || env.field_true(e, RAILGUNHIT)? {
                continue;
            }
            if env.field(e, CLIENTCAMERA)? == me && e != me {
                continue;
            }
            let to = rexuiz_game::quakec::sub(env.field_vec(e, ORIGIN)?, start);
            let along = to[0] * dir[0] + to[1] * dir[1] + to[2] * dir[2];
            let at = fl(env.call(F_BOUND, &[arg(0.0), arg(along), length])?);
            let beampos = [0, 1, 2].map(|k| start[k] + dir[k] * at);
            let gap = fl(env.call(F_VLEN, &[vec3(rexuiz_game::quakec::sub(beampos, env.field_vec(e, ORIGIN)?))])?);
            let f = fl(env.call(F_BOUND, &[arg(0.0), arg(1.0 - gap * PER_512), arg(1.0)])?);
            if f <= 0.0 {
                continue;
            }
            let r = fl(env.call(F_RANDOM, &[])?);
            let n = fl(env.call(F_FLOOR, &[arg(r * 3.0)])?);
            let n = env.call(F_FTOS, &[arg(n + 1.0)])?;
            let (head, tail) = (env.string(0), env.string(1));
            let snd = env.call(F_STRCAT, &[head, n, tail])?;
            if pseudo == 0 {
                pseudo = env.call(F_SPAWN, &[])?[0];
            }
            env.call(F_SOUND_TO_AT, &[arg(MSG_ONE), ent(pseudo), vec3(beampos), arg(CHAN_PROJECTILE), snd, arg(VOL_BASE * f), arg(ATTN_NONE)])?;
        }
        if pseudo != 0 {
            env.call(F_REMOVE, &[ent(pseudo)])?;
        }
        Ok(Some([env.vm.globals[0]; 3]))
    }),
};

/// Player `me`'s next attack with its weapon put off: the time in
/// `WEAPON_ATTACK_FINISHED(me)` less `reloadtime` and a second (call
/// `finished`, `attack_finished_for##GETFP`; field `weapon`).
fn attack_finished_back(env: &mut RuleEnv, me: u32, (finished, weapon): (usize, usize), reloadtime: f32) -> anyhow::Result<()> {
    /// `WEAPON_FIRST`.
    const WEAPON_FIRST: f32 = 1.0;
    let ofs = env.call(finished, &[arg(env.field_float(me, weapon)? - WEAPON_FIRST)])?[0];
    let now = f32::from_bits(env.field_by_ofs(me, ofs)?.ok_or_else(|| anyhow::anyhow!("attack_finished_for: field {ofs} past the entity's"))?);
    let t = now - reloadtime - 1.0;
    let ofs = env.call(finished, &[arg(env.field_float(me, weapon)? - WEAPON_FIRST)])?[0];
    env.set_field_by_ofs(me, ofs, t.to_bits())
}

/// `weapon_clip_reloadandready` (`server/weapon/clip.qc`), at the end of
/// a reload: player `self`'s magazine (field `clipfield`) filled to its
/// size and cut to the ammunition left (`weapon_clip_checkmaxbullets`),
/// the next attack put back by `reloadtime` and a second, the gun ready.
/// Switched by `sv_rust_weapon_clip`.
pub(super) const WEAPON_CLIP_RELOADANDREADY: Rule = Rule {
    function: "weapon_clip_reloadandready",
    cvar: "sv_rust_weapon_clip",
    code: 0x042197749f52e719,
    parms: &[1, 1, 1, 1, 1],
    returns: 0,
    fields: &["ammoclipmax", "weapon"],
    globals: &["self"],
    calls: &["weapon_clip_checkmaxbullets", "attack_finished_for##GETFP", "weapon_ready"],
    strings: &[],
    run: RuleRun::Acts(|env, a| {
        const AMMOCLIPMAX: usize = 0;
        const WEAPON: usize = 1;
        let me = env.global(0);
        let size = env.field(me, AMMOCLIPMAX)?;
        env.set_field_by_ofs(me, a[1][0], size)?;
        env.call(0, &[a[0], a[1], a[2], a[3]])?;
        let me = env.global(0);
        attack_finished_back(env, me, (1, WEAPON), f32::from_bits(a[4][0]))?;
        env.call(2, &[])?;
        Ok(Some([env.vm.globals[0]; 3]))
    }),
};

/// `weapon_shotgun_reloadandready` (`server/weapon/shotgun.qc`), at the
/// end of the shotgun's reload: without `g_balance_shotgun_reloadtime_shell`
/// the whole magazine (`weapon_clip_reloadandready`); with it one shell
/// more each `g_balance_shotgun_reloadtime_shell` seconds, until it is
/// full or out of ammunition or an attack button is held, then ready.
/// Switched by `sv_rust_weapon_clip`.
pub(super) const WEAPON_SHOTGUN_RELOADANDREADY: Rule = Rule {
    function: "weapon_shotgun_reloadandready",
    cvar: "sv_rust_weapon_clip",
    code: 0x3208f9ca3f55f683,
    parms: &[],
    returns: 0,
    fields: &["sg_ammoclip", "ammo_shells", "weapon"],
    globals: &[
        "self",
        "g_balance_shotgun_reloadtime_shell",
        "g_balance_shotgun_magazinecapacity",
        "g_balance_shotgun_primary_ammo",
        "g_balance_shotgun_secondary_ammo",
        "g_balance_shotgun_reloadtime",
        "sg_buttonatck1",
        "sg_buttonatck2",
    ],
    calls: &["max", "min", "weapon_clip_checkmaxbullets", "attack_finished_for##GETFP", "weapon_ready", "weapon_thinkf", "weapon_clip_reloadandready", "weapon_shotgun_reloadandready"],
    strings: &[],
    run: RuleRun::Acts(|env, _| {
        const CLIP: usize = 0;
        const SHELLS: usize = 1;
        const WEAPON: usize = 2;
        const G_SELF: usize = 0;
        const G_SHELL_TIME: usize = 1;
        const G_CAPACITY: usize = 2;
        const G_PRIMARY: usize = 3;
        const G_SECONDARY: usize = 4;
        const G_RELOADTIME: usize = 5;
        const G_BUTTON1: usize = 6;
        const G_BUTTON2: usize = 7;
        const F_MAX: usize = 0;
        const F_MIN: usize = 1;
        const F_CHECKMAX: usize = 2;
        const F_FINISHED: usize = 3;
        const F_READY: usize = 4;
        const F_THINKF: usize = 5;
        const F_RELOADANDREADY: usize = 6;
        const F_SELF: usize = 7;
        /// `WEAPON_FRAME_RELOAD`.
        const FRAME_RELOAD: f32 = 3.0;
        let (shells, clip) = ([env.field_ofs(SHELLS), 0, 0], [env.field_ofs(CLIP), 0, 0]);
        let (primary, secondary) = ([env.global(G_PRIMARY), 0, 0], [env.global(G_SECONDARY), 0, 0]);
        if !env.global_true(G_SHELL_TIME) {
            env.call(F_RELOADANDREADY, &[shells, clip, primary, secondary, [env.global(G_RELOADTIME), 0, 0]])?;
            return Ok(Some([env.vm.globals[0]; 3]));
        }
        let me = env.global(G_SELF);
        let more = env.field_float(me, CLIP)? + 1.0;
        let at_least = env.call(F_MAX, &[arg(1.0), arg(more)])?;
        let t = env.call(F_MIN, &[[env.global(G_CAPACITY), 0, 0], at_least])?;
        env.set_field(me, CLIP, t[0])?;
        let done = Vm::truth(env.call(F_CHECKMAX, &[shells, clip, primary, secondary])?[0]) || dispatch_button(env, G_BUTTON1)? || dispatch_button(env, G_BUTTON2)?;
        if done {
            let me = env.global(G_SELF);
            attack_finished_back(env, me, (F_FINISHED, WEAPON), env.global_float(G_RELOADTIME))?;
            env.call(F_READY, &[])?;
        } else {
            let then = env.function(F_SELF);
            env.call(F_THINKF, &[arg(FRAME_RELOAD), [env.global(G_SHELL_TIME), 0, 0], [then, 0, 0]])?;
        }
        Ok(Some([env.vm.globals[0]; 3]))
    }),
};


/// `akimbo_active` (`server/akimbo.qc`): which hand `e` is when its
/// player dual-wields: 2 and up for a ghost by its place on the player's
/// chain of ghosts (`akimbo_ghost`), 1 for the player itself while its
/// first ghost holds a gun, else 0. Switched by `sv_rust_akimbo`.
pub(super) const AKIMBO_ACTIVE: Rule = Rule {
    function: "akimbo_active",
    cvar: "sv_rust_akimbo",
    code: 0x21b4b8c42f25b408,
    parms: &[1],
    returns: 1,
    fields: &["owner", "akimbo_ghost", "weaponentity"],
    globals: &[],
    calls: &[],
    strings: &[],
    run: RuleRun::Acts(|env, a| {
        const OWNER: usize = 0;
        const GHOST: usize = 1;
        const WEAPONENTITY: usize = 2;
        let e = a[0][0];
        let owner = env.field(e, OWNER)?;
        let e2 = env.field(if owner != 0 { owner } else { e }, GHOST)?;
        if e2 == 0 {
            return Ok(float(0.0));
        }
        let mut n = 2.0f32;
        let mut e3 = e2;
        while e3 != 0 {
            if e3 == e {
                return Ok(float(n));
            }
            n += 1.0;
            e3 = env.field(e3, GHOST)?;
        }
        Ok(float(if env.field(e2, WEAPONENTITY)? != 0 { 1.0 } else { 0.0 }))
    }),
};

/// `akimbo_weapon_rate_factor` (`server/akimbo.qc`): `self`'s fire rate
/// factor: `g_akimbo_weaponratefactor` while it dual-wields (its ghost
/// holds a gun, its own is neither lowered nor raised) a weapon of
/// `g_akimbo_weaponratefactor_for` (or `_for_extra`), else 1; times the
/// next mode's factor (`akimbo_weapon_rate_factor_next`). Switched by
/// `sv_rust_akimbo`.
pub(super) const AKIMBO_WEAPON_RATE_FACTOR: Rule = Rule {
    function: "akimbo_weapon_rate_factor",
    cvar: "sv_rust_akimbo",
    code: 0x1ce5fddc0af4ce14,
    parms: &[],
    returns: 1,
    fields: &["akimbo_ghost", "weaponentity", "state", "weapon", "weapons"],
    globals: &["self", "g_akimbo_weaponratefactor_for", "g_akimbo_weaponratefactor_for_extra", "g_akimbo_weaponratefactor", "akimbo_weapon_rate_factor_next"],
    calls: &["weapon_info"],
    strings: &[],
    run: RuleRun::Acts(|env, _| {
        const GHOST: usize = 0;
        const WEAPONENTITY: usize = 1;
        const STATE: usize = 2;
        const WEAPON: usize = 3;
        const WEAPONS: usize = 4;
        const G_SELF: usize = 0;
        const G_FOR: usize = 1;
        const G_FOR_EXTRA: usize = 2;
        const G_FACTOR: usize = 3;
        const G_NEXT: usize = 4;
        /// `WEAPON_STATE_DROP`, `WEAPON_STATE_RAISE`.
        const STATE_DROP: f32 = 2.0;
        const STATE_RAISE: f32 = 1.0;
        let mut f = 1.0f32;
        let me = env.global(G_SELF);
        let ghost = env.field(me, GHOST)?;
        if ghost != 0 && env.field(ghost, WEAPONENTITY)? != 0 {
            let gun = env.field(me, WEAPONENTITY)?;
            let state = env.field_float(gun, STATE)?;
            if state != STATE_DROP && state != STATE_RAISE {
                let wi = env.call(0, &[[env.field(me, WEAPON)?, 0, 0]])?[0];
                let weapons = env.field_float(wi, WEAPONS)?;
                if bitand(weapons, env.global_float(G_FOR) as i32) != 0.0 || bitand(weapons, env.global_float(G_FOR_EXTRA) as i32) != 0.0 {
                    f = env.global_float(G_FACTOR);
                }
            }
        }
        let next = env.global(G_NEXT) as usize;
        let g = f32::from_bits(env.call_function(next, &[])?[0]);
        Ok(float(f * g))
    }),
};

/// `bullet_trace_callback` (`server/bullet.qc`), for each piece of a
/// traced bullet's path (`start` to `hit`, through warp zones): longer
/// than 16 units, its trail (`effect_curveparticles_from_tracetoss`,
/// effect `bullet_trace_callback_eff`), the first piece after a warp
/// zone (`wframe` set) from the bullet's `oldorigin` carried through the
/// zone (`warpzone_transform_origin`). Switched by `sv_rust_bullet_begin`.
pub(super) const BULLET_TRACE_CALLBACK: Rule = Rule {
    function: "bullet_trace_callback",
    cvar: "sv_rust_bullet_begin",
    code: 0x4214432b1d60b7f9,
    parms: &[3, 3, 3],
    returns: 0,
    fields: &["wframe", "oldorigin", "velocity"],
    globals: &["bullet_trace_callback_ent", "warpzone_trace_transform", "warpzone_transform_origin", "bullet_trace_callback_eff"],
    calls: &["vlen", "effect_curveparticles_from_tracetoss"],
    strings: &[],
    run: RuleRun::Acts(|env, a| {
        const WFRAME: usize = 0;
        const OLDORIGIN: usize = 1;
        const VELOCITY: usize = 2;
        const G_ENT: usize = 0;
        const G_TRANSFORM: usize = 1;
        const G_TRANSFORM_ORIGIN: usize = 2;
        const G_EFF: usize = 3;
        const F_VLEN: usize = 0;
        const F_TRAIL: usize = 1;
        let (start, hit) = (a[0].map(f32::from_bits), a[1].map(f32::from_bits));
        let length = f32::from_bits(env.call(F_VLEN, &[vec3(rexuiz_game::quakec::sub(hit, start))])?[0]);
        if !(length > 16.0) {
            return Ok(Some([env.vm.globals[0]; 3]));
        }
        let e = env.global(G_ENT);
        let from = if env.field_true(e, WFRAME)? {
            env.set_field_float(e, WFRAME, 0.0)?;
            let old = env.field_vector(e, OLDORIGIN)?;
            let f = env.global(G_TRANSFORM_ORIGIN) as usize;
            env.call_function(f, &[ent(env.global(G_TRANSFORM)), old])?
        } else {
            a[0]
        };
        let e = env.global(G_ENT);
        let velocity = env.field_vector(e, VELOCITY)?;
        env.call(F_TRAIL, &[[env.global(G_EFF), 0, 0], from, a[1], velocity])?;
        Ok(Some([env.vm.globals[0]; 3]))
    }),
};

/// `akimbo_weapon_setup_shotdir_hanlde` (`server/akimbo.qc`): the next
/// mode's handling of shot direction `v` for `e` (sound `snd`), then `v`
/// kept as `weapon_shotdir`; returns 1 (handled). Switched by
/// `sv_rust_akimbo`.
pub(super) const AKIMBO_WEAPON_SETUP_SHOTDIR_HANLDE: Rule = Rule {
    function: "akimbo_weapon_setup_shotdir_hanlde",
    cvar: "sv_rust_akimbo",
    code: 0x2e7de5553be3f486,
    parms: &[1, 3, 1],
    returns: 1,
    fields: &[],
    globals: &["akimbo_weapon_setup_shotdir_hanlde_next", "weapon_shotdir"],
    calls: &[],
    strings: &[],
    run: RuleRun::Acts(|env, a| {
        let next = env.global(0) as usize;
        env.call_function(next, &[a[0], a[1], a[2]])?;
        env.set_global_vec(1, a[1].map(f32::from_bits));
        Ok(float(1.0))
    }),
};

/// `weapon_clip_reset(capacity, ammofield)` (`server/weapon/clip.qc`):
/// `self`'s magazine field set full (the modes' capacity,
/// `plugin_chain_weapon_clip_capacity_mod`), or 0 without one. Switched by
/// `sv_rust_weapon_clip`, as `weapon_clip_setup`.
pub(super) const WEAPON_CLIP_RESET: Rule = Rule {
    function: "weapon_clip_reset",
    cvar: "sv_rust_weapon_clip",
    code: 0x7b396cadb22201ad,
    parms: &[1, 1],
    returns: 0,
    fields: &[],
    globals: &["self"],
    calls: &["plugin_chain_weapon_clip_capacity_mod"],
    strings: &[],
    run: RuleRun::Acts(|env, a| {
        let (capacity, field) = (a[0], a[1][0]);
        let value = if Vm::truth(capacity[0]) { env.call(0, &[capacity])?[0] } else { 0 };
        env.set_field_by_ofs(env.global(0), field, value)?;
        Ok(Some([env.vm.globals[0]; 3]))
    }),
};

/// `weapon_clip_setup(capacity, ammofield, clipfield, ammo1, ammo2)`
/// (`server/weapon/clip.qc`): with a magazine, `self`'s `ammoclipmax`
/// (the modes' capacity), the magazine cut to the ammunition
/// (`weapon_clip_checkmaxbullets`), and an empty one marked -1 (to be
/// reloaded).
pub(super) const WEAPON_CLIP_SETUP: Rule = Rule {
    function: "weapon_clip_setup",
    cvar: "sv_rust_weapon_clip",
    code: 0x0df45d1ad879e647,
    parms: &[1, 1, 1, 1, 1],
    returns: 0,
    fields: &["ammoclipmax"],
    globals: &["self"],
    calls: &["plugin_chain_weapon_clip_capacity_mod", "weapon_clip_checkmaxbullets"],
    strings: &[],
    run: RuleRun::Acts(|env, a| {
        if Vm::truth(a[0][0]) {
            let max = f32::from_bits(env.call(0, &[a[0]])?[0]);
            env.set_field_float(env.global(0), 0, max)?;
            env.call(1, &[a[1], a[2], a[3], a[4]])?;
            let me = env.global(0);
            let clip = env.field_by_ofs(me, a[2][0])?.ok_or_else(|| anyhow::anyhow!("weapon_clip_setup: field {} past the entity's", a[2][0]))?;
            if !Vm::truth(clip) {
                env.set_field_by_ofs(me, a[2][0], (-1.0f32).to_bits())?;
            }
        }
        Ok(Some([env.vm.globals[0]; 3]))
    }),
};

/// `akimbo_clear(e)` (`server/akimbo.qc`): `e`'s ghost (second gun)
/// removed if it has one. Switched by `sv_rust_akimbo`, as
/// `akimbo_player_clear`.
pub(super) const AKIMBO_CLEAR: Rule = Rule {
    function: "akimbo_clear",
    cvar: "sv_rust_akimbo",
    code: 0xb451d550311340e5,
    parms: &[1],
    returns: 0,
    fields: &["akimbo_ghost"],
    globals: &[],
    calls: &["akimbo_ghost_remove"],
    strings: &[],
    run: RuleRun::Acts(|env, a| {
        if env.field(a[0][0], 0)? != 0 {
            env.call(0, &[a[0]])?;
        }
        Ok(Some([env.vm.globals[0]; 3]))
    }),
};

/// `akimbo_player_clear(killed)` (`server/akimbo.qc`), chained into a
/// player's clearing: `self`'s ghost removed (`akimbo_clear`), then the
/// next hook.
pub(super) const AKIMBO_PLAYER_CLEAR: Rule = Rule {
    function: "akimbo_player_clear",
    cvar: "sv_rust_akimbo",
    code: 0xfb47f4942003f209,
    parms: &[1],
    returns: 0,
    fields: &[],
    globals: &["self", "akimbo_player_clear_next"],
    calls: &["akimbo_clear"],
    strings: &[],
    run: RuleRun::Acts(|env, a| {
        env.call(0, &[ent(env.global(0))])?;
        let next = env.global(1) as usize;
        env.call_function(next, &[a[0]])?;
        Ok(Some([env.vm.globals[0]; 3]))
    }),
};

/// A magazine weapon's `weapon_X_reloadandready` (`fields`: its
/// ammunition, its magazine; `globals`: its primary's and secondary's
/// ammunition, its reload time): `weapon_clip_reloadandready` with them.
/// Switched by `sv_rust_weapon_clip`.
const fn clip_reloadandready(function: &'static str, code: u64, fields: &'static [&'static str], globals: &'static [&'static str]) -> Rule {
    Rule {
        function,
        cvar: "sv_rust_weapon_clip",
        code,
        parms: &[],
        returns: 0,
        fields,
        globals,
        calls: &["weapon_clip_reloadandready"],
        strings: &[],
        run: RuleRun::Acts(|env, _| {
            let (ammo, clip) = ([env.field_ofs(0), 0, 0], [env.field_ofs(1), 0, 0]);
            let g = |env: &RuleEnv, k: usize| [env.global(k), 0, 0];
            env.call(0, &[ammo, clip, g(env, 0), g(env, 1), g(env, 2)])?;
            Ok(Some([env.vm.globals[0]; 3]))
        }),
    }
}

/// A magazine weapon's `weapon_X_reload` (lists as for
/// `clip_reloadandready`, `calls.1` its `weapon_X_reloadandready`):
/// `weapon_clip_reload` with them and the reload sound. Switched by
/// `sv_rust_weapon_clip`.
const fn clip_reload(function: &'static str, code: u64, fields: &'static [&'static str], globals: &'static [&'static str], calls: &'static [&'static str]) -> Rule {
    Rule {
        function,
        cvar: "sv_rust_weapon_clip",
        code,
        parms: &[],
        returns: 0,
        fields,
        globals,
        calls,
        strings: &["weapons/campingrifle_reload.wav"],
        run: RuleRun::Acts(|env, _| {
            let (ammo, clip) = ([env.field_ofs(0), 0, 0], [env.field_ofs(1), 0, 0]);
            let g = |env: &RuleEnv, k: usize| [env.global(k), 0, 0];
            let then = [env.function(1), 0, 0];
            env.call(0, &[ammo, clip, g(env, 0), g(env, 1), env.string(0), g(env, 2), then])?;
            Ok(Some([env.vm.globals[0]; 3]))
        }),
    }
}

pub(super) const WEAPON_UZI_RELOADANDREADY: Rule =
    clip_reloadandready("weapon_uzi_reloadandready", 0x6ff46caaa7520ebd, &["ammo_nails", "uzi_ammoclip"], &["g_balance_uzi_first_ammo", "g_balance_uzi_sustained_ammo", "g_balance_uzi_reloadtime"]);
pub(super) const WEAPON_UZI_RELOAD: Rule = clip_reload(
    "weapon_uzi_reload",
    0x9a52b5ccdb0dab4b,
    &["ammo_nails", "uzi_ammoclip"],
    &["g_balance_uzi_first_ammo", "g_balance_uzi_sustained_ammo", "g_balance_uzi_reloadtime"],
    &["weapon_clip_reload", "weapon_uzi_reloadandready"],
);
pub(super) const WEAPON_NEX_RELOADANDREADY: Rule = clip_reloadandready("weapon_nex_reloadandready", 0x5b0ea2fcb8b758b7, &["ammo_cells", "nex_ammoclip"], &["g_balance_nex_ammo", "g_balance_nex_ammo", "g_balance_nex_reloadtime"]);
pub(super) const WEAPON_NEX_RELOAD: Rule =
    clip_reload("weapon_nex_reload", 0xcaceeb5ef85900a, &["ammo_cells", "nex_ammoclip"], &["g_balance_nex_ammo", "g_balance_nex_ammo", "g_balance_nex_reloadtime"], &["weapon_clip_reload", "weapon_nex_reloadandready"]);
pub(super) const WEAPON_GRENADELAUNCHER_RELOADANDREADY: Rule = clip_reloadandready(
    "weapon_grenadelauncher_reloadandready",
    0x2e7a80e31735cd56,
    &["ammo_rockets", "gl_ammoclip"],
    &["g_balance_grenadelauncher_primary_ammo", "g_balance_grenadelauncher_secondary_ammo", "g_balance_grenadelauncher_reloadtime"],
);
pub(super) const WEAPON_GRENADELAUNCHER_RELOAD: Rule = clip_reload(
    "weapon_grenadelauncher_reload",
    0x28b6e676b82b382c,
    &["ammo_rockets", "gl_ammoclip"],
    &["g_balance_grenadelauncher_primary_ammo", "g_balance_grenadelauncher_secondary_ammo", "g_balance_grenadelauncher_reloadtime"],
    &["weapon_clip_reload", "weapon_grenadelauncher_reloadandready"],
);
pub(super) const WEAPON_HLAC_RELOADANDREADY: Rule =
    clip_reloadandready("weapon_hlac_reloadandready", 0x93ddf5fb218bc489, &["ammo_cells", "hlac_ammoclip"], &["g_balance_hlac_primary_ammo", "g_balance_hlac_secondary_ammo", "g_balance_hlac_reloadtime"]);
pub(super) const WEAPON_HLAC_RELOAD: Rule = clip_reload(
    "weapon_hlac_reload",
    0x1292404b11fdb357,
    &["ammo_cells", "hlac_ammoclip"],
    &["g_balance_hlac_primary_ammo", "g_balance_hlac_secondary_ammo", "g_balance_hlac_reloadtime"],
    &["weapon_clip_reload", "weapon_hlac_reloadandready"],
);
pub(super) const WEAPON_CAMPINGRIFLE_RELOADANDREADY: Rule = clip_reloadandready(
    "weapon_campingrifle_reloadandready",
    0xc434dce2ee2f9cd9,
    &["ammo_nails", "campingrifle_ammoclip"],
    &["g_balance_campingrifle_primary_ammo", "g_balance_campingrifle_secondary_ammo", "g_balance_campingrifle_reloadtime"],
);
pub(super) const WEAPON_CAMPINGRIFLE_RELOAD: Rule = clip_reload(
    "weapon_campingrifle_reload",
    0x5cc9fd0b5612c9f6,
    &["ammo_nails", "campingrifle_ammoclip"],
    &["g_balance_campingrifle_primary_ammo", "g_balance_campingrifle_secondary_ammo", "g_balance_campingrifle_reloadtime"],
    &["weapon_clip_reload", "weapon_campingrifle_reloadandready"],
);

/// `weapon_shotgun_reload` (`server/weapon/shotgun.qc`): the shotgun's
/// `weapon_clip_reload`; with `g_balance_shotgun_reloadtime_shell` (a
/// shell at a time) the magazine keeps its shells meanwhile. Switched by
/// `sv_rust_weapon_clip`.
pub(super) const WEAPON_SHOTGUN_RELOAD: Rule = Rule {
    function: "weapon_shotgun_reload",
    cvar: "sv_rust_weapon_clip",
    code: 0xee9dc05fa521bc70,
    parms: &[],
    returns: 0,
    fields: &["ammo_shells", "sg_ammoclip"],
    globals: &["g_balance_shotgun_primary_ammo", "g_balance_shotgun_secondary_ammo", "g_balance_shotgun_reloadtime", "self", "g_balance_shotgun_reloadtime_shell"],
    calls: &["weapon_clip_reload", "weapon_shotgun_reloadandready"],
    strings: &["weapons/campingrifle_reload.wav"],
    run: RuleRun::Acts(|env, _| {
        let me = env.global(3);
        let kept = env.field(me, 1)?;
        let (ammo, clip) = ([env.field_ofs(0), 0, 0], [env.field_ofs(1), 0, 0]);
        let g = |env: &RuleEnv, k: usize| [env.global(k), 0, 0];
        let then = [env.function(1), 0, 0];
        env.call(0, &[ammo, clip, g(env, 0), g(env, 1), env.string(0), g(env, 2), then])?;
        if env.global_true(4) {
            let me = env.global(3);
            env.set_field(me, 1, kept)?;
        }
        Ok(Some([env.vm.globals[0]; 3]))
    }),
};

/// The HLAC's rules' fields, globals, functions and strings, in the
/// order each of them names them.
mod hlac {
    pub const FIELDS: &[&str] = &["items", "ammo_cells", "bulletcounter", "crouch", "flags", "velocity", "touch", "think", "nextthink", "hlac_ammoclip", "weapon", "switchweapon"];
    pub const ITEMS: usize = 0;
    pub const AMMO_CELLS: usize = 1;
    pub const BULLETCOUNTER: usize = 2;
    pub const CROUCH: usize = 3;
    pub const FLAGS: usize = 4;
    pub const VELOCITY: usize = 5;
    pub const TOUCH: usize = 6;
    pub const THINK: usize = 7;
    pub const NEXTTHINK: usize = 8;
    pub const CLIP: usize = 9;
    pub const WEAPON: usize = 10;
    pub const SWITCHWEAPON: usize = 11;
    pub const GLOBALS: &[&str] = &[
        "self",
        "time",
        "v_forward",
        "weapon_shotorg",
        "weapon_shotorg_visual",
        "weapon_shotdir",
        "g_balance_hlac_magazinecapacity",
        "hlac_buttonatck1",
        "g_balance_hlac_primary_ammo",
        "g_balance_hlac_primary_spread_min",
        "g_balance_hlac_primary_spread_add",
        "g_balance_hlac_primary_spread_max",
        "g_balance_hlac_primary_spread_crouchmod",
        "g_balance_hlac_primary_recoil",
        "g_balance_hlac_primary_damage",
        "g_balance_hlac_primary_edgedamage",
        "g_balance_hlac_primary_radius",
        "g_balance_hlac_primary_force",
        "g_balance_hlac_primary_speed",
        "g_balance_hlac_primary_lifetime",
        "g_balance_hlac_primary_premove",
        "g_balance_hlac_primary_refire",
        "g_balance_hlac_primary_animtime",
        "g_balance_hlac_secondary_ammo",
        "g_balance_hlac_secondary_spread",
        "g_balance_hlac_secondary_spread_crouchmod",
        "g_balance_hlac_secondary_recoil",
        "g_balance_hlac_secondary_damage",
        "g_balance_hlac_secondary_edgedamage",
        "g_balance_hlac_secondary_radius",
        "g_balance_hlac_secondary_force",
        "g_balance_hlac_secondary_speed",
        "g_balance_hlac_secondary_lifetime",
        "g_balance_hlac_secondary_shots",
    ];
    pub const G_SELF: usize = 0;
    pub const G_TIME: usize = 1;
    pub const G_V_FORWARD: usize = 2;
    pub const G_SHOTORG: usize = 3;
    pub const G_SHOTORG_VISUAL: usize = 4;
    pub const G_SHOTDIR: usize = 5;
    pub const G_MAGAZINE: usize = 6;
    pub const G_BUTTON1: usize = 7;
    pub const G_P_AMMO: usize = 8;
    pub const G_P_SPREAD_MIN: usize = 9;
    pub const G_P_SPREAD_ADD: usize = 10;
    pub const G_P_SPREAD_MAX: usize = 11;
    pub const G_P_CROUCHMOD: usize = 12;
    pub const G_P_RECOIL: usize = 13;
    /// Then `_edgedamage`, `_radius`, `_force`, `_speed`, `_lifetime`.
    pub const G_P_DAMAGE: usize = 14;
    pub const G_P_PREMOVE: usize = 20;
    pub const G_P_REFIRE: usize = 21;
    pub const G_P_ANIMTIME: usize = 22;
    pub const G_S_AMMO: usize = 23;
    pub const G_S_SPREAD: usize = 24;
    pub const G_S_CROUCHMOD: usize = 25;
    pub const G_S_RECOIL: usize = 26;
    /// Then `_edgedamage`, `_radius`, `_force`, `_speed`, `_lifetime`.
    pub const G_S_DAMAGE: usize = 27;
    pub const G_S_SHOTS: usize = 33;
    pub const CALLS: &[&str] = &[
        "min",
        "weapon_setup_shotdir",
        "weapon_shake",
        "particleeffectnum",
        "pointparticles",
        "projectile",
        "projectile_setup",
        "randomvec",
        "weapon_setup_projectile_velocity",
        "projectile_touch_explode",
        "stdproc_remove",
        "projectile_premove",
        "weapon_hlac_attack2f",
        "weapon_ready",
        "player_can_fire",
        "attack_finished_for##GETFP",
        "weapon_rate_factor",
        "weapon_hlac_attack",
        "weapon_thinkf",
        "weapon_hlack_fire1_02",
        "weapon_best",
        "weapon_switch_force",
    ];
    pub const F_MIN: usize = 0;
    pub const F_SHOTDIR: usize = 1;
    pub const F_SHAKE: usize = 2;
    pub const F_EFFECTNUM: usize = 3;
    pub const F_POINTPARTICLES: usize = 4;
    pub const F_PROJECTILE: usize = 5;
    pub const F_SETUP: usize = 6;
    pub const F_RANDOMVEC: usize = 7;
    pub const F_SETUP_VELOCITY: usize = 8;
    pub const F_TOUCH_EXPLODE: usize = 9;
    pub const F_REMOVE: usize = 10;
    pub const F_PREMOVE: usize = 11;
    pub const F_ATTACK2F: usize = 12;
    pub const F_READY: usize = 13;
    pub const F_CAN_FIRE: usize = 14;
    pub const F_FINISHED: usize = 15;
    pub const F_RATE: usize = 16;
    pub const F_ATTACK: usize = 17;
    pub const F_THINKF: usize = 18;
    pub const F_FIRE1_02: usize = 19;
    pub const F_BEST: usize = 20;
    pub const F_SWITCH: usize = 21;
    pub const STRINGS: &[&str] = &["weapons/lasergun_fire.wav", "laser_muzzleflash"];
    pub const S_FIRE: usize = 0;
    pub const S_MUZZLE: usize = 1;
    /// `ITEM_UNLIMITED_WEAPON_AMMO`, `FLAG_ONGROUND_OR_SLICK`,
    /// `PROJECTILE_HLAC`, `EFFECT_IMPACT_LASER`, `WEAPON_HLAC`,
    /// `HITTYPE_SECONDARY`, `VM_MOVETYPE_FLY`, `WEAPON_FIRST`,
    /// `WEAPON_FRAME_FIRE1`.
    pub const UNLIMITED_AMMO: i32 = 1;
    pub const ONGROUND_OR_SLICK: i32 = 524800;
    pub const PROJECTILE_HLAC: f32 = 14.0;
    pub const IMPACT_LASER: f32 = 3.0;
    pub const WEAPON_HLAC: f32 = 13.0;
    pub const SECONDARY: f32 = 256.0;
    pub const MOVETYPE_FLY: f32 = 5.0;
    pub const WEAPON_FIRST: f32 = 1.0;
    pub const FRAME_FIRE1: f32 = 0.0;
}

/// A rule of the HLAC's, with the lists of `mod hlac`.
const fn hlac_rule(function: &'static str, code: u64, run: fn(&mut RuleEnv, &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>>) -> Rule {
    Rule { function, cvar: "sv_rust_weapon_hlac_attack", code, parms: &[], returns: 0, fields: hlac::FIELDS, globals: hlac::GLOBALS, calls: hlac::CALLS, strings: hlac::STRINGS, run: RuleRun::Acts(run) }
}

/// The spread multiplied by the global `crouchmod` when player `me`
/// crouches on the ground.
fn hlac_crouched(env: &RuleEnv, me: u32, spread: f32, crouchmod: usize) -> anyhow::Result<f32> {
    use hlac::*;
    if Vm::truth(env.field(me, CROUCH)?) && bitand(env.field_float(me, FLAGS)?, ONGROUND_OR_SLICK) != 0.0 {
        return Ok(spread * env.global_float(crouchmod));
    }
    Ok(spread)
}

/// An HLAC bolt from player `self` (the shot set up), its numbers from
/// the global `set` on (`_damage`, `_edgedamage`, `_radius`, `_force`,
/// `_speed`, `_lifetime`), spread at random by `spread`. Returns it.
fn hlac_bolt(env: &mut RuleEnv, set: usize, deathtype: f32, spread: f32) -> anyhow::Result<u32> {
    use hlac::*;
    let g = |env: &RuleEnv, k: usize| [env.global(k), 0, 0];
    let me = env.global(G_SELF);
    let bolt = env.call(F_PROJECTILE, &[arg(1.0), arg(PROJECTILE_HLAC), arg(1.0), ent(me)])?[0];
    let args = [ent(bolt), vec3(env.global_vec(G_SHOTORG)), arg(IMPACT_LASER), arg(deathtype), g(env, set), g(env, set + 1), g(env, set + 2), g(env, set + 3), arg(0.0), arg(MOVETYPE_FLY)];
    env.call(F_SETUP, &args)?;
    let r = env.call(F_RANDOMVEC, &[])?.map(f32::from_bits);
    let dir = env.global_vec(G_SHOTDIR);
    let speed = env.global_float(set + 4);
    env.set_field_vec(bolt, VELOCITY, [0, 1, 2].map(|k| (dir[k] + r[k] * spread) * speed))?;
    env.call(F_SETUP_VELOCITY, &[ent(bolt)])?;
    env.set_field(bolt, TOUCH, env.function(F_TOUCH_EXPLODE))?;
    env.set_field(bolt, THINK, env.function(F_REMOVE))?;
    env.set_field_float(bolt, NEXTTHINK, env.global_float(G_TIME) + env.global_float(set + 5))?;
    Ok(bolt)
}

/// The shot's sound, kick (`recoil`, global) and muzzle flash, for
/// `shots` bolts.
fn hlac_shot(env: &mut RuleEnv, recoil: usize, shots: f32) -> anyhow::Result<()> {
    use hlac::*;
    let me = env.global(G_SELF);
    env.call(F_SHOTDIR, &[ent(me), vec3(env.global_vec(G_V_FORWARD)), [env.global(recoil), 0, 0], env.string(S_FIRE), arg(shots)])?;
    env.call(F_SHAKE, &[arg(1.0)])?;
    let muzzle = env.call(F_EFFECTNUM, &[env.string(S_MUZZLE)])?;
    let dir = env.global_vec(G_SHOTDIR).map(|x| x * 1000.0);
    env.call(F_POINTPARTICLES, &[muzzle, vec3(env.global_vec(G_SHOTORG_VISUAL)), vec3(dir), arg(1.0)])?;
    Ok(())
}

/// `weapon_hlac_attack` (`server/weapon/hlac.qc`): a bolt, its spread
/// growing with the burst (`bulletcounter`) up to its most, less when
/// crouching; moved ahead by `g_balance_hlac_primary_premove`. Switched
/// by `sv_rust_weapon_hlac_attack`.
pub(super) const WEAPON_HLAC_ATTACK: Rule = hlac_rule("weapon_hlac_attack", 0x52d59a061dc613f0, |env, _| {
    use hlac::*;
    let me = env.global(G_SELF);
    if bitand(env.field_float(me, ITEMS)?, UNLIMITED_AMMO) == 0.0 {
        env.set_field_float(me, AMMO_CELLS, env.field_float(me, AMMO_CELLS)? - env.global_float(G_P_AMMO))?;
    }
    let spread = env.global_float(G_P_SPREAD_MIN) + env.global_float(G_P_SPREAD_ADD) * env.field_float(me, BULLETCOUNTER)?;
    let spread = f32::from_bits(env.call(F_MIN, &[arg(spread), [env.global(G_P_SPREAD_MAX), 0, 0]])?[0]);
    let me = env.global(G_SELF);
    let spread = hlac_crouched(env, me, spread, G_P_CROUCHMOD)?;
    hlac_shot(env, G_P_RECOIL, 1.0)?;
    let bolt = hlac_bolt(env, G_P_DAMAGE, WEAPON_HLAC, spread)?;
    if env.global_true(G_P_PREMOVE) {
        env.call(F_PREMOVE, &[ent(bolt), [env.global(G_P_PREMOVE), 0, 0]])?;
    }
    Ok(Some([env.vm.globals[0]; 3]))
});

/// `weapon_hlac_attack2f`: one bolt of the secondary's (its spread less
/// when crouching).
pub(super) const WEAPON_HLAC_ATTACK2F: Rule = hlac_rule("weapon_hlac_attack2f", 0xc45e95e5e343dc66, |env, _| {
    use hlac::*;
    let me = env.global(G_SELF);
    let spread = hlac_crouched(env, me, env.global_float(G_S_SPREAD), G_S_CROUCHMOD)?;
    hlac_bolt(env, G_S_DAMAGE, WEAPON_HLAC + SECONDARY, spread)?;
    Ok(Some([env.vm.globals[0]; 3]))
});

/// `weapon_hlac_attack2`: `g_balance_hlac_secondary_shots` bolts at once
/// (no more than the magazine holds, taken from it).
pub(super) const WEAPON_HLAC_ATTACK2: Rule = hlac_rule("weapon_hlac_attack2", 0xc1890d9bb25dee33, |env, _| {
    use hlac::*;
    let me = env.global(G_SELF);
    if bitand(env.field_float(me, ITEMS)?, UNLIMITED_AMMO) == 0.0 {
        env.set_field_float(me, AMMO_CELLS, env.field_float(me, AMMO_CELLS)? - env.global_float(G_S_AMMO))?;
    }
    let n = if env.global_true(G_MAGAZINE) {
        let n = f32::from_bits(env.call(F_MIN, &[[env.global(G_S_SHOTS), 0, 0], [env.field(me, CLIP)?, 0, 0]])?[0]);
        let me = env.global(G_SELF);
        env.set_field_float(me, CLIP, env.field_float(me, CLIP)? - n)?;
        n
    } else {
        env.global_float(G_S_SHOTS)
    };
    hlac_shot(env, G_S_RECOIL, n)?;
    let mut i = n;
    while i > 0.0 {
        env.call(F_ATTACK2F, &[])?;
        i -= 1.0;
    }
    Ok(Some([env.vm.globals[0]; 3]))
});

/// `weapon_hlack_fire1_02`: the primary held, the next bolt of the burst
/// (from the magazine; the best weapon taken when out of cells), else
/// the gun ready after its animation.
pub(super) const WEAPON_HLACK_FIRE1_02: Rule = hlac_rule("weapon_hlack_fire1_02", 0xf8680722ebf41402, |env, _| {
    use hlac::*;
    let done = |env: &RuleEnv| Ok(Some([env.vm.globals[0]; 3]));
    let me = env.global(G_SELF);
    if env.field_float(me, WEAPON)? != env.field_float(me, SWITCHWEAPON)? || !Vm::truth(env.call(F_CAN_FIRE, &[ent(me), arg(1.0)])?[0]) {
        env.call(F_READY, &[])?;
        return done(env);
    }
    let me = env.global(G_SELF);
    if env.global_true(G_MAGAZINE) {
        if env.field_float(me, CLIP)? <= 0.0 {
            env.call(F_READY, &[])?;
            return done(env);
        }
        env.set_field_float(me, CLIP, env.field_float(me, CLIP)? - 1.0)?;
    }
    let button = env.global(G_BUTTON1);
    let held = env.field_by_ofs(me, button)?.ok_or_else(|| anyhow::anyhow!("weapon_hlack_fire1_02: field {button} past the entity's"))?;
    if !Vm::truth(held) {
        let ready = env.function(F_READY);
        env.call(F_THINKF, &[arg(FRAME_FIRE1), [env.global(G_P_ANIMTIME), 0, 0], [ready, 0, 0]])?;
        return done(env);
    }
    if bitand(env.field_float(me, ITEMS)?, UNLIMITED_AMMO) == 0.0 && env.field_float(me, AMMO_CELLS)? < env.global_float(G_P_AMMO) {
        let best = env.call(F_BEST, &[ent(me)])?;
        let me = env.global(G_SELF);
        env.call(F_SWITCH, &[ent(me), best])?;
        env.call(F_READY, &[])?;
        return done(env);
    }
    let ofs = env.call(F_FINISHED, &[arg(env.field_float(me, WEAPON)? - WEAPON_FIRST)])?[0];
    let rate = f32::from_bits(env.call(F_RATE, &[])?[0]);
    let t = env.global_float(G_TIME) + env.global_float(G_P_REFIRE) * rate;
    let me = env.global(G_SELF);
    env.set_field_by_ofs(me, ofs, t.to_bits())?;
    env.call(F_ATTACK, &[])?;
    let me = env.global(G_SELF);
    env.set_field_float(me, BULLETCOUNTER, env.field_float(me, BULLETCOUNTER)? + 1.0)?;
    let again = env.function(F_FIRE1_02);
    env.call(F_THINKF, &[arg(FRAME_FIRE1), [env.global(G_P_REFIRE), 0, 0], [again, 0, 0]])?;
    done(env)
});

/// `weapon_hlac` (`server/weapon/hlac.qc`), its think: the magazine, the
/// burst (its spread grows), the secondary's volley. Switched by
/// `sv_rust_weapon_think`.
pub(super) const WEAPON_HLAC: Rule = Rule {
    function: "weapon_hlac",
    cvar: "sv_rust_weapon_think",
    code: 0x9a4c5522333abbda,
    parms: &[1],
    returns: 1,
    fields: &["switchweapon", "weapon", "weaponentity", "state", "ammoclip", "hlac_ammoclip", "bulletcounter", "ammo_cells", "hlac_ammoclip"],
    globals: &[
        "self",
        "g_balance_hlac_magazinecapacity",
        "hlac_buttonatck1",
        "hlac_buttonatck2",
        "g_balance_hlac_primary_refire",
        "g_balance_hlac_secondary",
        "g_balance_hlac_secondary_refire",
        "g_balance_hlac_secondary_animtime",
        "weapon_deathtype",
        "weapon_deathtypestring",
        "g_balance_hlac_magazinecapacity",
        "g_balance_hlac_primary_ammo",
        "g_balance_hlac_secondary_ammo",
    ],
    calls: &["weapon_prepareattack", "weapon_thinkf", "weapon_ready", "weapon_hlac_reload", "weapon_hlac_attack", "weapon_hlac_attack2", "weapon_clip_setup", "weapon_clip_reset", "weapon_hlack_fire1_02"],
    strings: &["should have used a smaller gun", "was cut down by"],
    run: RuleRun::Acts(weapon_hlac),
};

/// `float(float req)`, `self` the player.
fn weapon_hlac(env: &mut RuleEnv, args: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    if dispatch_death_message(env, args, (8, 0), |kill, _, _, _| if kill { 1 } else { 0 })? {
        return Ok(Some(arg(1.0)));
    }
    // Its other requests: the magazine set up, reloaded, reset for a
    // new life; nothing to clear.
    match f32::from_bits(args[0][0]) {
        1.0 => {
            let (ammo, clip) = ([env.field_ofs(7), 0, 0], [env.field_ofs(8), 0, 0]);
            let (capacity, first, second) = ([env.global(10), 0, 0], [env.global(11), 0, 0], [env.global(12), 0, 0]);
            env.call(6, &[capacity, ammo, clip, first, second])?;
            return Ok(Some(arg(1.0)));
        }
        7.0 => {
            env.call(3, &[])?;
            return Ok(Some(arg(1.0)));
        }
        8.0 => {
            let (capacity, clip) = ([env.global(10), 0, 0], [env.field_ofs(8), 0, 0]);
            env.call(7, &[capacity, clip])?;
            return Ok(Some(arg(1.0)));
        }
        9.0 => return Ok(Some(arg(1.0))),
        _ => {}
    }
    use dispatch::*;
    const CLIP: usize = 5;
    const BULLETCOUNTER: usize = 6;
    const G_MAGAZINE: usize = 1;
    const G_BUTTON1: usize = 2;
    const G_BUTTON2: usize = 3;
    const G_P_REFIRE: usize = 4;
    const G_SECONDARY: usize = 5;
    const G_S_REFIRE: usize = 6;
    const G_S_ANIMTIME: usize = 7;
    const F_PREPARE: usize = 0;
    const F_THINKF: usize = 1;
    const F_READY: usize = 2;
    const F_RELOAD: usize = 3;
    const F_ATTACK: usize = 4;
    const F_ATTACK2: usize = 5;
    const F_FIRE1_02: usize = 8;
    if f32::from_bits(args[0][0]) != THINK {
        return Ok(None);
    }
    let held = |env: &RuleEnv| Ok(dispatch_button(env, G_BUTTON1)? || dispatch_button(env, G_BUTTON2)?);
    dispatch_magazine(env, CLIP, G_MAGAZINE, held, F_RELOAD, |env| {
        if dispatch_button(env, G_BUTTON1)? && dispatch_prepare(env, F_PREPARE, 0.0, G_P_REFIRE)? {
            env.set_field_float(env.global(G_SELF), BULLETCOUNTER, 0.0)?;
            env.call(F_ATTACK, &[])?;
            dispatch_thinkf(env, F_THINKF, FIRE1, G_P_REFIRE, env.function(F_FIRE1_02))?;
        }
        if dispatch_button(env, G_BUTTON2)? && Vm::truth(env.global(G_SECONDARY)) && dispatch_prepare(env, F_PREPARE, 1.0, G_S_REFIRE)? {
            env.call(F_ATTACK2, &[])?;
            dispatch_thinkf(env, F_THINKF, FIRE2, G_S_ANIMTIME, env.function(F_READY))?;
        }
        Ok(())
    })?;
    Ok(Some(arg(1.0)))
}

/// `weapon_campingrifle_fire` (`server/weapon/campingrifle.qc`), a rifle
/// bullet: the nails spent, the shot's sound and kick (the secondary's
/// with `HITTYPE_SECONDARY`), the muzzle flash; zoomed in, the shot
/// leaves from the eye straight ahead; the casing; a round less in the
/// magazine. As in the program, both attacks use the primary's gravity.
/// Switched by `sv_rust_weapon_campingrifle_attack`.
pub(super) const WEAPON_CAMPINGRIFLE_FIRE: Rule = Rule {
    function: "weapon_campingrifle_fire",
    cvar: "sv_rust_weapon_campingrifle_attack",
    code: 0xaf416af4655dc278,
    parms: &[1, 1, 1, 1, 1, 1, 1, 1, 1],
    returns: 0,
    fields: &["items", "ammo_nails", "button4", "origin", "view_ofs", "campingrifle_ammoclip", "ammo_nails", "campingrifle_ammoclip"],
    globals: &[
        "self",
        "v_forward",
        "v_right",
        "v_up",
        "weapon_shotorg",
        "weapon_shotorg_visual",
        "weapon_shotdir",
        "g_balance_campingrifle_primary_recoil",
        "g_balance_campingrifle_secondary_recoil",
        "g_balance_campingrifle_primary_gravityfactor",
        "g_balance_campingrifle_primary_ammo",
        "g_balance_campingrifle_secondary_ammo",
    ],
    calls: &["particleeffectnum", "bullet_begin", "weapon_setup_shotdir", "pointparticles", "bullet", "bullet_end", "random", "vectoangles", "casing_spawn", "weapon_clip_checkmaxbullets"],
    strings: &["tr_rifle", "weapons/campingrifle_fire2.wav", "weapons/campingrifle_fire.wav", "shotgun_muzzleflash"],
    run: RuleRun::Acts(|env, a| {
        const ITEMS: usize = 0;
        const AMMO_NAILS: usize = 1;
        const BUTTON_ZOOM: usize = 2;
        const ORIGIN: usize = 3;
        const VIEW_OFS: usize = 4;
        const CLIP: usize = 5;
        const G_SELF: usize = 0;
        const G_V_FORWARD: usize = 1;
        const G_V_RIGHT: usize = 2;
        const G_V_UP: usize = 3;
        const G_SHOTORG: usize = 4;
        const G_SHOTORG_VISUAL: usize = 5;
        const G_SHOTDIR: usize = 6;
        const G_P_RECOIL: usize = 7;
        const G_S_RECOIL: usize = 8;
        const G_GRAVITY: usize = 9;
        const G_P_AMMO: usize = 10;
        const G_S_AMMO: usize = 11;
        const F_EFFECTNUM: usize = 0;
        const F_BEGIN: usize = 1;
        const F_SHOTDIR: usize = 2;
        const F_POINTPARTICLES: usize = 3;
        const F_BULLET: usize = 4;
        const F_END: usize = 5;
        const F_RANDOM: usize = 6;
        const F_VECTOANGLES: usize = 7;
        const F_CASING: usize = 8;
        const F_CHECKMAX: usize = 9;
        const S_TRACER: usize = 0;
        const S_FIRE2: usize = 1;
        const S_FIRE: usize = 2;
        const S_MUZZLE: usize = 3;
        /// `ITEM_UNLIMITED_WEAPON_AMMO`, `PROJECTILE_BULLET_GLOWING`,
        /// `EFFECT_IMPACT_BULLET`, `HITTYPE_SECONDARY`.
        const UNLIMITED_AMMO: i32 = 1;
        const PROJECTILE_BULLET_GLOWING: f32 = 3.0;
        const IMPACT_BULLET: f32 = 2.0;
        const SECONDARY: i32 = 0x100;
        let p = |k: usize| f32::from_bits(a[k][0]);
        let (spread, damage, headshot, force, speed, lifetime, ammo, deathtype, constant) = (a[0], a[1], p(2), a[3], a[4], a[5], p(6), a[7], a[8]);
        let g = |env: &RuleEnv, k: usize| [env.global(k), 0, 0];
        let random = |env: &mut RuleEnv| -> anyhow::Result<f32> { Ok(f32::from_bits(env.call(F_RANDOM, &[])?[0])) };
        let me = env.global(G_SELF);
        if bitand(env.field_float(me, ITEMS)?, UNLIMITED_AMMO) == 0.0 {
            env.set_field_float(me, AMMO_NAILS, env.field_float(me, AMMO_NAILS)? - ammo)?;
        }
        let tracer = env.call(F_EFFECTNUM, &[env.string(S_TRACER)])?;
        env.call(F_BEGIN, &[speed, arg(PROJECTILE_BULLET_GLOWING), tracer])?;
        let secondary = bitand(f32::from_bits(deathtype[0]), SECONDARY) != 0.0;
        let (recoil, sound) = if secondary { (G_S_RECOIL, S_FIRE2) } else { (G_P_RECOIL, S_FIRE) };
        let me = env.global(G_SELF);
        env.call(F_SHOTDIR, &[ent(me), vec3(env.global_vec(G_V_FORWARD)), g(env, recoil), env.string(sound), arg(1.0)])?;
        let muzzle = env.call(F_EFFECTNUM, &[env.string(S_MUZZLE)])?;
        let dir = env.global_vec(G_SHOTDIR).map(|x| x * 2000.0);
        env.call(F_POINTPARTICLES, &[muzzle, vec3(env.global_vec(G_SHOTORG_VISUAL)), vec3(dir), arg(1.0)])?;
        let me = env.global(G_SELF);
        if Vm::truth(env.field(me, BUTTON_ZOOM)?) {
            // Zoomed: from the eye, the shot's start brought onto the
            // view's line.
            let forward = env.global_vec(G_V_FORWARD);
            env.set_global_vec(G_SHOTDIR, forward);
            let (origin, view_ofs) = (env.field_vec(me, ORIGIN)?, env.field_vec(me, VIEW_OFS)?);
            let eye = [0, 1, 2].map(|k| origin[k] + view_ofs[k]);
            let shotorg = env.global_vec(G_SHOTORG);
            let t = [0, 1, 2].map(|k| shotorg[k] - origin[k] - view_ofs[k]);
            let along = t[0] * forward[0] + t[1] * forward[1] + t[2] * forward[2];
            env.set_global_vec(G_SHOTORG, [0, 1, 2].map(|k| eye[k] + along * forward[k]));
        }
        let ratio = qdiv(headshot, f32::from_bits(damage[0]));
        let args = [
            vec3(env.global_vec(G_SHOTORG)),
            vec3(env.global_vec(G_SHOTORG_VISUAL)),
            vec3(env.global_vec(G_SHOTDIR)),
            spread,
            speed,
            lifetime,
            damage,
            arg(ratio),
            force,
            arg(IMPACT_BULLET),
            deathtype,
            g(env, G_GRAVITY),
            constant,
        ];
        env.call(F_BULLET, &args)?;
        env.call(F_END, &[])?;
        // The casing's velocity, part by part as for the machine gun's.
        let s = random(env)? * 50.0 + 50.0;
        let right = env.global_vec(G_V_RIGHT);
        let mut v = right.map(|x| s * x);
        let s = random(env)? * 25.0 + 25.0;
        let forward = env.global_vec(G_V_FORWARD);
        v = [0, 1, 2].map(|k| v[k] - forward[k] * s);
        let s = random(env)? * 5.0 - 70.0;
        let up = env.global_vec(G_V_UP);
        v = [0, 1, 2].map(|k| v[k] - s * up[k]);
        let angles = env.call(F_VECTOANGLES, &[vec3(env.global_vec(G_V_FORWARD))])?;
        let me = env.global(G_SELF);
        env.call(F_CASING, &[vec3(v), arg(2.0), angles, vec3([0.0, 250.0, 0.0]), arg(100.0), arg(2.0), ent(me)])?;
        let me = env.global(G_SELF);
        env.set_field_float(me, CLIP, env.field_float(me, CLIP)? - 1.0)?;
        let (nails, clip) = ([env.field_ofs(6), 0, 0], [env.field_ofs(7), 0, 0]);
        env.call(F_CHECKMAX, &[nails, clip, g(env, G_P_AMMO), g(env, G_S_AMMO)])?;
        Ok(Some([env.vm.globals[0]; 3]))
    }),
};

/// `weapon_campingrifle_attack`, the bolt-action shot (with the "more
/// damage or penetration" buff's hitscan around it), and
/// `weapon_campingrifle_attack2`, the automatic one: `weapon_campingrifle_fire`
/// with each one's numbers. Switched by `sv_rust_weapon_campingrifle_attack`.
pub(super) const WEAPON_CAMPINGRIFLE_ATTACK: Rule = Rule {
    function: "weapon_campingrifle_attack",
    cvar: "sv_rust_weapon_campingrifle_attack",
    code: 0xe49414cb5af025bd,
    parms: &[],
    returns: 0,
    fields: &[],
    globals: &[
        "self",
        "g_balance_campingrifle_primary_spread",
        "g_balance_campingrifle_primary_damage",
        "g_balance_campingrifle_primary_headshotaddeddamage",
        "g_balance_campingrifle_primary_force",
        "g_balance_campingrifle_primary_speed",
        "g_balance_campingrifle_primary_lifetime",
        "g_balance_campingrifle_primary_ammo",
        "g_balance_campingrifle_primary_bulletconstant",
    ],
    calls: &["rm_buffs_meodp_hitscan_begin", "weapon_campingrifle_fire", "rm_buffs_meodp_hitscan_end"],
    strings: &[],
    run: RuleRun::Acts(|env, _| {
        /// `WEAPON_CAMPINGRIFLE`.
        const WEAPON_CAMPINGRIFLE: f32 = 15.0;
        let pts = env.call(0, &[ent(env.global(0))])?;
        let g = |env: &RuleEnv, k: usize| [env.global(k), 0, 0];
        let args = [g(env, 1), g(env, 2), g(env, 3), g(env, 4), g(env, 5), g(env, 6), g(env, 7), arg(WEAPON_CAMPINGRIFLE), g(env, 8)];
        env.call(1, &args)?;
        env.call(2, &[pts])?;
        Ok(Some([env.vm.globals[0]; 3]))
    }),
};

pub(super) const WEAPON_CAMPINGRIFLE_ATTACK2: Rule = Rule {
    function: "weapon_campingrifle_attack2",
    cvar: "sv_rust_weapon_campingrifle_attack",
    code: 0xc466645b35374561,
    parms: &[],
    returns: 0,
    fields: &[],
    globals: &[
        "g_balance_campingrifle_secondary_spread",
        "g_balance_campingrifle_secondary_damage",
        "g_balance_campingrifle_secondary_headshotaddeddamage",
        "g_balance_campingrifle_secondary_force",
        "g_balance_campingrifle_secondary_speed",
        "g_balance_campingrifle_secondary_lifetime",
        "g_balance_campingrifle_secondary_ammo",
        "g_balance_campingrifle_secondary_bulletconstant",
    ],
    calls: &["weapon_campingrifle_fire"],
    strings: &[],
    run: RuleRun::Acts(|env, _| {
        /// `WEAPON_CAMPINGRIFLE | HITTYPE_SECONDARY`.
        const DEATHTYPE: f32 = 271.0;
        let g = |env: &RuleEnv, k: usize| [env.global(k), 0, 0];
        let args = [g(env, 0), g(env, 1), g(env, 2), g(env, 3), g(env, 4), g(env, 5), g(env, 6), arg(DEATHTYPE), g(env, 7)];
        env.call(0, &args)?;
        Ok(Some([env.vm.globals[0]; 3]))
    }),
};

/// `weapon_campingrifle_checkreloadandready`: after a shot, ready (twice
/// when rounds are left, as the program does), else reloading.
/// Switched by `sv_rust_weapon_clip`.
pub(super) const WEAPON_CAMPINGRIFLE_CHECKRELOADANDREADY: Rule = Rule {
    function: "weapon_campingrifle_checkreloadandready",
    cvar: "sv_rust_weapon_clip",
    code: 0xb01b4c9d95466c0b,
    parms: &[],
    returns: 0,
    fields: &["campingrifle_ammoclip"],
    globals: &["self"],
    calls: &["weapon_ready", "weapon_campingrifle_reload"],
    strings: &[],
    run: RuleRun::Acts(|env, _| {
        env.call(0, &[])?;
        if env.field_float(env.global(0), 0)? <= 0.0 {
            env.call(1, &[])?;
        } else {
            env.call(0, &[])?;
        }
        Ok(Some([env.vm.globals[0]; 3]))
    }),
};

/// `weapon_campingrifle` (`server/weapon/campingrifle.qc`), its think:
/// the magazine (always on), the shots paced by a burst allowance
/// (`campingrifle_accumulator`, at most `g_balance_campingrifle_bursttime`
/// behind), a reload after the last round. Switched by
/// `sv_rust_weapon_think`.
pub(super) const WEAPON_CAMPINGRIFLE: Rule = Rule {
    function: "weapon_campingrifle",
    cvar: "sv_rust_weapon_think",
    code: 0x21f128f65cde3cd9,
    parms: &[1],
    returns: 1,
    fields: &["switchweapon", "weapon", "weaponentity", "state", "ammoclip", "campingrifle_ammoclip", "campingrifle_accumulator", "ammo_nails"],
    globals: &[
        "self",
        "time",
        "cr_buttonatck1",
        "cr_buttonatck2",
        "g_balance_campingrifle_magazinecapacity",
        "g_balance_campingrifle_bursttime",
        "g_balance_campingrifle_primary_burstcost",
        "g_balance_campingrifle_primary_refire",
        "g_balance_campingrifle_primary_animtime",
        "g_balance_campingrifle_secondary_burstcost",
        "g_balance_campingrifle_secondary_refire",
        "g_balance_campingrifle_secondary_animtime",
        "g_balance_campingrifle_primary_ammo",
        "g_balance_campingrifle_secondary_ammo",
        "weapon_deathtype",
        "weapon_deathtypestring",
    ],
    calls: &[
        "weapon_prepareattack",
        "weapon_thinkf",
        "weapon_campingrifle_checkreloadandready",
        "weapon_campingrifle_reload",
        "weapon_campingrifle_attack",
        "weapon_campingrifle_attack2",
        "weapon_clip_setup",
        "weapon_clip_reset",
        "bound",
    ],
    strings: &[
        "shot himself automatically",
        "sniped himself somehow",
        "failed to hide from #'s bullet hail",
        "died in #'s bullet hail",
        "failed to hide from #'s rifle",
        "got hit in the head by #",
        "was sniped by #",
    ],
    run: RuleRun::Acts(weapon_campingrifle),
};

/// `float(float req)`, `self` the player.
fn weapon_campingrifle(env: &mut RuleEnv, args: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    use dispatch::*;
    const CLIP: usize = 5;
    const ACCUMULATOR: usize = 6;
    const AMMO_NAILS: usize = 7;
    const G_TIME: usize = 1;
    const G_BUTTON1: usize = 2;
    const G_BUTTON2: usize = 3;
    const G_MAGAZINE: usize = 4;
    const G_BURSTTIME: usize = 5;
    const G_P_BURSTCOST: usize = 6;
    const G_P_REFIRE: usize = 7;
    const G_P_ANIMTIME: usize = 8;
    const G_S_BURSTCOST: usize = 9;
    const G_S_REFIRE: usize = 10;
    const G_S_ANIMTIME: usize = 11;
    const G_P_AMMO: usize = 12;
    const G_S_AMMO: usize = 13;
    const G_DEATHTYPE: usize = 14;
    const G_DEATHTYPESTRING: usize = 15;
    const F_PREPARE: usize = 0;
    const F_THINKF: usize = 1;
    const F_CHECKRELOAD: usize = 2;
    const F_RELOAD: usize = 3;
    const F_ATTACK: usize = 4;
    const F_ATTACK2: usize = 5;
    const F_SETUP: usize = 6;
    const F_RESET: usize = 7;
    const F_BOUND: usize = 8;
    let g = |env: &RuleEnv, k: usize| [env.global(k), 0, 0];
    let req = f32::from_bits(args[0][0]);
    match req {
        1.0 => {
            let (ammo, clip) = ([env.field_ofs(AMMO_NAILS), 0, 0], [env.field_ofs(CLIP), 0, 0]);
            env.call(F_SETUP, &[g(env, G_MAGAZINE), ammo, clip, g(env, G_P_AMMO), g(env, G_S_AMMO)])?;
            return Ok(Some(arg(1.0)));
        }
        5.0 | 6.0 => {
            let deathtype = env.global_float(G_DEATHTYPE);
            let bit = |b: i32| bitand(deathtype, b) != 0.0;
            let (secondary, bounce, headshot) = (bit(0x100), bit(0x400), bit(0x800));
            let k = match (req == 6.0, secondary, bounce, headshot) {
                (false, true, _, _) => 0,
                (false, false, _, _) => 1,
                (true, true, true, _) => 2,
                (true, true, false, _) => 3,
                (true, false, true, _) => 4,
                (true, false, false, true) => 5,
                _ => 6,
            };
            env.set_global(G_DEATHTYPESTRING, env.string(k)[0]);
            return Ok(Some(arg(1.0)));
        }
        7.0 => {
            env.call(F_RELOAD, &[])?;
            return Ok(Some(arg(1.0)));
        }
        8.0 => {
            let me = env.global(G_SELF);
            env.set_field_float(me, ACCUMULATOR, env.global_float(G_TIME) - env.global_float(G_BURSTTIME))?;
            let clip = [env.field_ofs(CLIP), 0, 0];
            env.call(F_RESET, &[g(env, G_MAGAZINE), clip])?;
            return Ok(Some(arg(1.0)));
        }
        9.0 => return Ok(Some(arg(1.0))),
        THINK => {}
        _ => return Ok(None),
    }
    let me = env.global(G_SELF);
    let rounds = env.field(me, CLIP)?;
    let held = dispatch_button(env, G_BUTTON1)? || dispatch_button(env, G_BUTTON2)?;
    if f32::from_bits(rounds) < 0.0 || (!Vm::truth(rounds) && held) {
        if env.field_float(me, SWITCHWEAPON)? == env.field_float(me, WEAPON)? && env.field_float(env.field(me, WEAPONENTITY)?, STATE)? == STATE_READY {
            env.call(F_RELOAD, &[])?;
        }
    } else if f32::from_bits(rounds) > 0.0 {
        let time = env.global_float(G_TIME);
        let acc = env.call(F_BOUND, &[arg(time - env.global_float(G_BURSTTIME)), [env.field(me, ACCUMULATOR)?, 0, 0], arg(time)])?[0];
        env.set_field(me, ACCUMULATOR, acc)?;
        for (button, cost, secondary, refire, attack, frame, animtime) in
            [(G_BUTTON1, G_P_BURSTCOST, 0.0, G_P_REFIRE, F_ATTACK, FIRE1, G_P_ANIMTIME), (G_BUTTON2, G_S_BURSTCOST, 1.0, G_S_REFIRE, F_ATTACK2, FIRE2, G_S_ANIMTIME)]
        {
            if !dispatch_button(env, button)? {
                continue;
            }
            let me = env.global(G_SELF);
            if !(env.global_float(G_TIME) >= env.field_float(me, ACCUMULATOR)? + env.global_float(cost)) {
                continue;
            }
            if !dispatch_prepare(env, F_PREPARE, secondary, refire)? {
                continue;
            }
            env.call(attack, &[])?;
            dispatch_thinkf(env, F_THINKF, frame, animtime, env.function(F_CHECKRELOAD))?;
            let me = env.global(G_SELF);
            env.set_field_float(me, ACCUMULATOR, env.field_float(me, ACCUMULATOR)? + env.global_float(cost))?;
        }
    }
    if env.global_true(G_MAGAZINE) {
        let me = env.global(G_SELF);
        env.set_field(me, AMMOCLIP, env.field(me, CLIP)?)?;
        if env.field_float(me, AMMOCLIP)? <= 0.0 {
            env.set_field_float(me, AMMOCLIP, -1.0)?;
        }
    }
    Ok(Some(arg(1.0)))
}

/// The fireball's rules' fields, globals, functions and strings, in the
/// order each of them names them; `PROJECTILE_TOUCH`'s first.
mod fireball {
    pub const FIELDS: &[&str] = &[
        "owner",
        "clipgroup",
        "lastpushtime",
        "velocity",
        "origin",
        "solid",
        "takedamage",
        "projectiledeathtype",
        "realowner",
        "cnt",
        "pushltime",
        "nextthink",
        "waterlevel",
        "mins",
        "maxs",
        "health",
        "classname",
        "chain",
        "fireball_impactvec",
        "items",
        "ammo_rockets",
        "bulletcounter",
        "use",
        "think",
        "team",
        "event_damage",
        "damageforcescale",
        "touch",
    ];
    pub const OWNER: usize = 0;
    pub const VELOCITY: usize = 3;
    pub const ORIGIN: usize = 4;
    pub const SOLID: usize = 5;
    pub const TAKEDAMAGE: usize = 6;
    pub const DEATHTYPE: usize = 7;
    pub const REALOWNER: usize = 8;
    pub const CNT: usize = 9;
    pub const PUSHLTIME: usize = 10;
    pub const NEXTTHINK: usize = 11;
    pub const WATERLEVEL: usize = 12;
    pub const MINS: usize = 13;
    pub const MAXS: usize = 14;
    pub const HEALTH: usize = 15;
    pub const CLASSNAME: usize = 16;
    pub const CHAIN: usize = 17;
    pub const IMPACTVEC: usize = 18;
    pub const ITEMS: usize = 19;
    pub const AMMO_ROCKETS: usize = 20;
    pub const BULLETCOUNTER: usize = 21;
    pub const USE: usize = 22;
    pub const THINK: usize = 23;
    pub const TEAM: usize = 24;
    pub const EVENT_DAMAGE: usize = 25;
    pub const DAMAGEFORCESCALE: usize = 26;
    pub const TOUCH: usize = 27;
    pub const GLOBALS: &[&str] = &[
        "self",
        "other",
        "time",
        "trace_plane_normal",
        "trace_ent",
        "DAMAGE_AIM",
        "DAMAGE_YES",
        "trace_fraction",
        "trace_endpos",
        "random_selection_chosen_ent",
        "v_forward",
        "v_up",
        "v_right",
        "weapon_shotorg",
        "weapon_shotorg_visual",
        "weapon_shotdir",
        "g_balance_fireball_primary_ammo",
        "g_balance_fireball_primary_damage",
        "g_balance_fireball_primary_damagetime",
        "g_balance_fireball_primary_damageforcescale",
        "g_balance_fireball_primary_laserradius",
        "g_balance_fireball_primary_laserdamage",
        "g_balance_fireball_primary_laseredgedamage",
        "g_balance_fireball_primary_laserburntime",
        "g_balance_fireball_primary_lifetime",
        "g_balance_fireball_primary_recoil",
        "g_balance_fireball_primary_speed",
        "g_balance_fireball_primary_speed_up",
        "g_balance_fireball_secondary_ammo",
        "g_balance_fireball_secondary_animtime",
        "g_balance_fireball_secondary_bfgdamage",
        "g_balance_fireball_secondary_bfgforce",
        "g_balance_fireball_secondary_bfgradius",
        "g_balance_fireball_secondary_damage",
        "g_balance_fireball_secondary_edgedamage",
        "g_balance_fireball_secondary_radius",
        "g_balance_fireball_secondary_force",
        "g_balance_fireball_secondary_damageforcescale",
        "g_balance_fireball_secondary_health",
        "g_balance_fireball_secondary_laserradius",
        "g_balance_fireball_secondary_laserdamage",
        "g_balance_fireball_secondary_laseredgedamage",
        "g_balance_fireball_secondary_laserburntime",
        "g_balance_fireball_secondary_lifetime",
        "g_balance_fireball_secondary_recoil",
        "g_balance_fireball_secondary_speed",
    ];
    pub const G_SELF: usize = 0;
    pub const G_OTHER: usize = 1;
    pub const G_TIME: usize = 2;
    pub const G_TRACE_ENT: usize = 4;
    pub const G_DAMAGE_AIM: usize = 5;
    pub const G_DAMAGE_YES: usize = 6;
    pub const G_TRACE_FRACTION: usize = 7;
    pub const G_TRACE_ENDPOS: usize = 8;
    pub const G_CHOSEN: usize = 9;
    pub const G_V_FORWARD: usize = 10;
    pub const G_V_UP: usize = 11;
    pub const G_V_RIGHT: usize = 12;
    pub const G_SHOTORG: usize = 13;
    pub const G_SHOTORG_VISUAL: usize = 14;
    pub const G_SHOTDIR: usize = 15;
    pub const G_P_AMMO: usize = 16;
    pub const G_P_DAMAGE: usize = 17;
    pub const G_P_DAMAGETIME: usize = 18;
    pub const G_P_FORCESCALE: usize = 19;
    /// Then `_laserdamage`, `_laseredgedamage`, `_laserburntime`.
    pub const G_P_LASER: usize = 20;
    pub const G_P_LIFETIME: usize = 24;
    pub const G_P_RECOIL: usize = 25;
    pub const G_P_SPEED: usize = 26;
    pub const G_P_SPEED_UP: usize = 27;
    pub const G_S_AMMO: usize = 28;
    pub const G_S_ANIMTIME: usize = 29;
    pub const G_S_BFGDAMAGE: usize = 30;
    pub const G_S_BFGFORCE: usize = 31;
    pub const G_S_BFGRADIUS: usize = 32;
    /// Then `_edgedamage`, `_radius`, `_force`.
    pub const G_S_DAMAGE: usize = 33;
    pub const G_S_FORCESCALE: usize = 37;
    pub const G_S_HEALTH: usize = 38;
    /// Then `_laserdamage`, `_laseredgedamage`, `_laserburntime`.
    pub const G_S_LASER: usize = 39;
    pub const G_S_LIFETIME: usize = 43;
    pub const G_S_RECOIL: usize = 44;
    pub const G_S_SPEED: usize = 45;
    pub const CALLS: &[&str] = &[
        "plugin_chain_projectile_touch_handle",
        "setorigin",
        "projectile_no_impact_check",
        "stdproc_remove",
        "projectile_update_next_frame",
        "weapon_fireball_explode",
        "projectile_explode",
        "effect_model_spawn",
        "findradius",
        "team_is_different_teams",
        "vm_traceline",
        "vlen",
        "sqrt",
        "normalize",
        "damage",
        "particleeffectnum",
        "pointparticles",
        "random_selection_init",
        "random",
        "fire_is_burning",
        "random_selection_add",
        "fire_add_damage",
        "weapon_fireball_laser_play",
        "damage_prepare_explosion",
        "weapon_setup_shotdir",
        "projectile",
        "projectile_setup",
        "weapon_fireball_think",
        "weapon_fireball_damage",
        "weapon_setup_projectile_velocity",
        "weapon_fireball_touchexplode",
        "weapon_fireball_attack_effect",
        "weapon_fireball_attack2",
        "weapon_thinkf",
        "weapon_ready",
        "weapon_fireball_attack2_frame1",
        "weapon_fireball_attack2_frame2",
        "weapon_fireball_attack2_frame3",
        "weapon_fireball_attack2_frame4",
        "vm_sound",
        "remove",
        "weapon_score_hits",
        "math_mod",
        "weapon_fireball_mine_touch",
        "weapon_fireball_mine_think",
    ];
    pub const F_EXPLODE_SELF: usize = 5;
    pub const F_PROJECTILE_EXPLODE: usize = 6;
    pub const F_EFFECT_MODEL: usize = 7;
    pub const F_FINDRADIUS: usize = 8;
    pub const F_DIFFERENT_TEAMS: usize = 9;
    pub const F_TRACELINE: usize = 10;
    pub const F_VLEN: usize = 11;
    pub const F_SQRT: usize = 12;
    pub const F_NORMALIZE: usize = 13;
    pub const F_DAMAGE: usize = 14;
    pub const F_EFFECTNUM: usize = 15;
    pub const F_POINTPARTICLES: usize = 16;
    pub const F_SELECTION_INIT: usize = 17;
    pub const F_RANDOM: usize = 18;
    pub const F_IS_BURNING: usize = 19;
    pub const F_SELECTION_ADD: usize = 20;
    pub const F_FIRE_ADD_DAMAGE: usize = 21;
    pub const F_LASER_PLAY: usize = 22;
    pub const F_PREPARE_EXPLOSION: usize = 23;
    pub const F_SHOTDIR: usize = 24;
    pub const F_PROJECTILE: usize = 25;
    pub const F_SETUP: usize = 26;
    pub const F_THINK: usize = 27;
    pub const F_DAMAGE_EVENT: usize = 28;
    pub const F_SETUP_VELOCITY: usize = 29;
    pub const F_TOUCHEXPLODE: usize = 30;
    pub const F_EFFECT: usize = 31;
    pub const F_ATTACK2: usize = 32;
    pub const F_THINKF: usize = 33;
    pub const F_READY: usize = 34;
    /// `weapon_fireball_attack2_frame1` to `_frame4`.
    pub const F_FRAME1: usize = 35;
    pub const F_SOUND: usize = 39;
    pub const F_REMOVE: usize = 40;
    pub const F_SCORE_HITS: usize = 41;
    pub const F_MOD: usize = 42;
    pub const F_MINE_TOUCH: usize = 43;
    pub const F_MINE_THINK: usize = 44;
    pub const STRINGS: &[&str] = &[
        "player",
        "models/sphere/sphere.md3",
        "fireball_bfgdamage",
        "fireball_laser",
        "weapons/fireball_fire2.wav",
        "fireball_muzzleflash",
        "",
        "fireball_preattack_muzzleflash",
        "weapons/fireball_prefire2.wav",
        "weapons/fireball_fire.wav",
    ];
    pub const S_PLAYER: usize = 0;
    pub const S_SPHERE: usize = 1;
    pub const S_BFGDAMAGE: usize = 2;
    pub const S_LASER: usize = 3;
    pub const S_FIRE2: usize = 4;
    pub const S_MUZZLE: usize = 5;
    pub const S_EMPTY: usize = 6;
    pub const S_PREATTACK: usize = 7;
    pub const S_PREFIRE2: usize = 8;
    pub const S_FIRE: usize = 9;
    /// `ITEM_UNLIMITED_WEAPON_AMMO`, `HITTYPE_SPLASH`, `_BOUNCE`,
    /// `_HEADSHOT`, `TRACE_MOVE_NORMAL`, `PROJECTILE_FIREBALL`,
    /// `PROJECTILE_FIREMINE`, `EFFECT_IMPACT_FIREBALL`, `WEAPON_FIREBALL`,
    /// `HITTYPE_SECONDARY`, `VM_MOVETYPE_FLY`, `VM_MOVETYPE_BOUNCE`,
    /// `VM_SOLID_CORPSE`, `WEAPON_FRAME_FIRE1`, `CHAN_WEAPON`,
    /// `VOL_BASE`, `ATTN_NORM`.
    pub const UNLIMITED_AMMO: i32 = 1;
    pub const SPLASH: i32 = 0x200;
    pub const BOUNCE: i32 = 0x400;
    pub const HEADSHOT: i32 = 0x800;
    pub const MOVE_NORMAL: f32 = 0.0;
    pub const PROJECTILE_FIREBALL: f32 = 8.0;
    pub const PROJECTILE_FIREMINE: f32 = 9.0;
    pub const IMPACT_FIREBALL: f32 = 12.0;
    pub const WEAPON_FIREBALL: f32 = 16.0;
    pub const SECONDARY: f32 = 256.0;
    pub const MOVETYPE_FLY: f32 = 5.0;
    pub const MOVETYPE_BOUNCE: f32 = 10.0;
    pub const SOLID_CORPSE: f32 = 5.0;
    pub const FRAME_FIRE1: f32 = 0.0;
    pub const CHAN_WEAPON: f32 = 1.0;
    pub const VOL_BASE: f32 = 0.7;
    pub const ATTN_NORM: f32 = 0.5;
    /// The lasers' period, in seconds.
    pub const TICK: f32 = 0.1;
}

/// A rule of the fireball's, with the lists of `mod fireball`.
const fn fireball_rule(function: &'static str, code: u64, parms: &'static [u8], run: fn(&mut RuleEnv, &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>>) -> Rule {
    Rule {
        function,
        cvar: "sv_rust_weapon_fireball",
        code,
        parms,
        returns: 0,
        fields: fireball::FIELDS,
        globals: fireball::GLOBALS,
        calls: fireball::CALLS,
        strings: fireball::STRINGS,
        run: RuleRun::Acts(run),
    }
}

/// `ENTITY_CENTER(e)`: its origin and the middle of its box.
fn fireball_center(env: &RuleEnv, e: u32) -> anyhow::Result<[f32; 3]> {
    use fireball::*;
    let (o, a, b) = (env.field_vec(e, ORIGIN)?, env.field_vec(e, MINS)?, env.field_vec(e, MAXS)?);
    Ok([0, 1, 2].map(|k| o[k] + (a[k] + b[k]) * 0.5))
}

/// Whether the fire (projectile `self`) may hurt `e` found near it: not
/// its owner, something to aim at, and not a player of its owner's team.
fn fireball_target(env: &mut RuleEnv, e: u32) -> anyhow::Result<bool> {
    use fireball::*;
    let me = env.global(G_SELF);
    if e == env.field(me, OWNER)? || env.field_float(e, TAKEDAMAGE)? != env.global_float(G_DAMAGE_AIM) {
        return Ok(false);
    }
    if env.vm.string(env.field(e, CLASSNAME)? as i32) != env.vm.string(env.string(S_PLAYER)[0] as i32) || !Vm::truth(env.field(me, OWNER)?) {
        return Ok(true);
    }
    Ok(Vm::truth(env.call(F_DIFFERENT_TEAMS, &[ent(e), ent(me)])?[0]))
}

fn fireball_trace(env: &mut RuleEnv, from: [f32; 3], to: [f32; 3]) -> anyhow::Result<()> {
    use fireball::*;
    let me = env.global(fireball::G_SELF);
    env.call(F_TRACELINE, &[vec3(from), vec3(to), arg(MOVE_NORMAL), ent(me)])?;
    Ok(())
}

/// `weapon_fireball_explode` (`server/weapon/fireball.qc`), a fireball
/// exploding: unless it burnt out (`cnt`), a sphere, then each target in
/// view within `g_balance_fireball_secondary_bfgradius` hurt (less the
/// farther: one less the root of the distance's share); then its blast
/// (`projectile_explode`). Switched by `sv_rust_weapon_fireball`.
pub(super) const WEAPON_FIREBALL_EXPLODE: Rule = fireball_rule("weapon_fireball_explode", 0xd584c11085b0c02a, &[], |env, _| {
    use fireball::*;
    let me = env.global(G_SELF);
    if !Vm::truth(env.field(me, CNT)?) {
        let o = fireball_center(env, me)?;
        let zero = vec3([0.0; 3]);
        let radius = [env.global(G_S_BFGRADIUS), 0, 0];
        env.call(F_EFFECT_MODEL, &[env.string(S_SPHERE), arg(0.0), arg(0.0), vec3(o), zero, zero, zero, arg(0.0), radius, arg(0.2), arg(0.05), arg(0.25)])?;
        let mut e = env.call(F_FINDRADIUS, &[vec3(o), [env.global(G_S_BFGRADIUS), 0, 0]])?[0];
        while Vm::truth(e) {
            if fireball_target(env, e)? {
                let e_o = fireball_center(env, e)?;
                fireball_trace(env, o, e_o)?;
                let hidden = env.global_float(G_TRACE_FRACTION) != 1.0 && env.global(G_TRACE_ENT) != e;
                if !hidden {
                    let dist = f32::from_bits(env.call(F_VLEN, &[vec3([0, 1, 2].map(|k| o[k] - e_o[k]))])?[0]);
                    let root = f32::from_bits(env.call(F_SQRT, &[arg(qdiv(dist, env.global_float(G_S_BFGRADIUS)))])?[0]);
                    let points = 1.0 - root;
                    // (`points <= 0` skips it: a NaN does not.)
                    if !matches!(points.partial_cmp(&0.0), Some(std::cmp::Ordering::Less | std::cmp::Ordering::Equal)) {
                        let dir = env.call(F_NORMALIZE, &[vec3([0, 1, 2].map(|k| e_o[k] - o[k]))])?.map(f32::from_bits);
                        let me = env.global(G_SELF);
                        let deathtype = bitor(bitor(env.field_float(me, DEATHTYPE)?, BOUNCE), SPLASH);
                        let force = env.global_float(G_S_BFGFORCE);
                        let args = [ent(e), ent(me), ent(env.field(me, REALOWNER)?), arg(env.global_float(G_S_BFGDAMAGE) * points), arg(deathtype), vec3(e_o), vec3(dir.map(|x| force * x))];
                        env.call(F_DAMAGE, &args)?;
                        let effect = env.call(F_EFFECTNUM, &[env.string(S_BFGDAMAGE)])?;
                        env.call(F_POINTPARTICLES, &[effect, vec3(e_o), vec3(dir.map(|x| -1.0 * x)), arg(1.0)])?;
                    }
                }
            }
            e = env.field(e, CHAIN)?;
        }
    }
    env.call(F_PROJECTILE_EXPLODE, &[])?;
    Ok(Some([env.vm.globals[0]; 3]))
});

/// `weapon_fireball_touchexplode`: `PROJECTILE_TOUCH`, then it explodes.
pub(super) const WEAPON_FIREBALL_TOUCHEXPLODE: Rule = fireball_rule("weapon_fireball_touchexplode", 0x8d95de1401a22ce2, &[], |env, _| {
    if projectile_touch(env)? {
        env.call(fireball::F_EXPLODE_SELF, &[])?;
    }
    Ok(Some([env.vm.globals[0]; 3]))
});

/// `weapon_fireball_laser_play(dt, dist, damage, edgedamage, burntime)`:
/// one target within `dist` set on fire (`fire_add_damage`), drawn at
/// random, the nearer and the not yet burning the likelier: a random
/// point of its box in view, the fire's damage from `damage` (near) to
/// `edgedamage` (at `dist`) for `burntime` seconds.
pub(super) const WEAPON_FIREBALL_LASER_PLAY: Rule = fireball_rule("weapon_fireball_laser_play", 0x3a1d516ef2294b59, &[1, 1, 1, 1, 1], |env, a| {
    use fireball::*;
    let p = |k: usize| f32::from_bits(a[k][0]);
    let (dist, damage, edgedamage, burntime) = (p(1), p(2), p(3), p(4));
    let me = env.global(G_SELF);
    let o = fireball_center(env, me)?;
    env.call(F_SELECTION_INIT, &[])?;
    let mut e = env.call(F_FINDRADIUS, &[vec3(o), a[1]])?[0];
    while Vm::truth(e) {
        if fireball_target(env, e)? {
            let mut q = fireball_center(env, e)?;
            for k in 0..3 {
                let low = env.field_vec(e, MINS)?[k];
                let r = f32::from_bits(env.call(F_RANDOM, &[])?[0]);
                let size = env.field_vec(e, MAXS)?[k] - env.field_vec(e, MINS)?[k];
                q[k] += low + r * size;
            }
            let d = f32::from_bits(env.call(F_VLEN, &[vec3([0, 1, 2].map(|k| o[k] - q[k]))])?[0]);
            if d < dist {
                fireball_trace(env, o, q)?;
                if !(env.global_float(G_TRACE_FRACTION) < 1.0 && env.global(G_TRACE_ENT) != e) {
                    env.set_field_vec(e, IMPACTVEC, q)?;
                    let weight = qdiv(1.0, 1.0 + d);
                    let burning = Vm::truth(env.call(F_IS_BURNING, &[ent(e)])?[0]);
                    env.call(F_SELECTION_ADD, &[ent(e), arg(0.0), [0, 0, 0], arg(weight), arg(if burning { 0.0 } else { 1.0 })])?;
                }
            }
        }
        e = env.field(e, CHAIN)?;
    }
    let chosen = env.global(G_CHOSEN);
    if Vm::truth(chosen) {
        let at = env.field_vec(chosen, IMPACTVEC)?;
        let d = f32::from_bits(env.call(F_VLEN, &[vec3([0, 1, 2].map(|k| o[k] - at[k]))])?[0]);
        let d = damage + (edgedamage - damage) * qdiv(d, dist);
        let me = env.global(G_SELF);
        let deathtype = bitor(env.field_float(me, DEATHTYPE)?, BOUNCE);
        env.call(F_FIRE_ADD_DAMAGE, &[ent(chosen), ent(env.field(me, REALOWNER)?), arg(d * burntime), arg(burntime), arg(deathtype)])?;
        let effect = env.call(F_EFFECTNUM, &[env.string(S_LASER)])?;
        let at = env.field_vec(env.global(G_CHOSEN), IMPACTVEC)?;
        env.call(F_POINTPARTICLES, &[effect, vec3(o), vec3([0, 1, 2].map(|k| at[k] - o[k])), arg(1.0)])?;
    }
    Ok(Some([env.vm.globals[0]; 3]))
});

/// The lasers of a fire at the global `set` on (`_laserradius`,
/// `_laserdamage`, `_laseredgedamage`, `_laserburntime`), then again in
/// a tenth of a second.
fn fireball_lasers(env: &mut RuleEnv, set: usize) -> anyhow::Result<()> {
    use fireball::*;
    let g = |env: &RuleEnv, k: usize| [env.global(k), 0, 0];
    env.call(F_LASER_PLAY, &[arg(TICK), g(env, set), g(env, set + 1), g(env, set + 2), g(env, set + 3)])?;
    let me = env.global(G_SELF);
    env.set_field_float(me, NEXTTHINK, env.global_float(G_TIME) + TICK)?;
    Ok(())
}

/// `weapon_fireball_think`: past its life, it burns out and explodes;
/// else its lasers.
pub(super) const WEAPON_FIREBALL_THINK: Rule = fireball_rule("weapon_fireball_think", 0xbe0b52e7586163e1, &[], |env, _| {
    use fireball::*;
    let me = env.global(G_SELF);
    if env.global_float(G_TIME) > env.field_float(me, PUSHLTIME)? {
        env.set_field_float(me, CNT, 1.0)?;
        env.call(F_EXPLODE_SELF, &[])?;
        return Ok(Some([env.vm.globals[0]; 3]));
    }
    fireball_lasers(env, G_S_LASER)?;
    Ok(Some([env.vm.globals[0]; 3]))
});

/// `weapon_fireball_damage(inflictor, attacker, damage, deathtype,
/// hitloc, force)`: a fireball shot at loses health; with none left it
/// burns out and blows up at the next frame, the attacker's.
pub(super) const WEAPON_FIREBALL_DAMAGE: Rule = fireball_rule("weapon_fireball_damage", 0x636dabaa4438932b, &[1, 1, 1, 1, 3, 3], |env, a| {
    use fireball::*;
    let me = env.global(G_SELF);
    if env.field_float(me, HEALTH)? <= 0.0 {
        return Ok(Some([env.vm.globals[0]; 3]));
    }
    env.set_field_float(me, HEALTH, env.field_float(me, HEALTH)? - f32::from_bits(a[2][0]))?;
    if env.field_float(me, HEALTH)? <= 0.0 {
        env.set_field_float(me, CNT, 1.0)?;
        let explode = env.function(F_PROJECTILE_EXPLODE);
        env.call(F_PREPARE_EXPLOSION, &[a[1], [explode, 0, 0]])?;
    }
    Ok(Some([env.vm.globals[0]; 3]))
});

/// `weapon_fireball_attack2`: the fireball, shot straight, its lasers at
/// once; it can be shot down.
pub(super) const WEAPON_FIREBALL_ATTACK2: Rule = fireball_rule("weapon_fireball_attack2", 0x440084271720a2f2, &[], |env, _| {
    use fireball::*;
    let g = |env: &RuleEnv, k: usize| [env.global(k), 0, 0];
    let me = env.global(G_SELF);
    env.call(F_SHOTDIR, &[ent(me), vec3(env.global_vec(G_V_FORWARD)), g(env, G_S_RECOIL), env.string(S_FIRE2), arg(1.0)])?;
    let muzzle = env.call(F_EFFECTNUM, &[env.string(S_MUZZLE)])?;
    let dir = env.global_vec(G_SHOTDIR).map(|x| x * 1000.0);
    env.call(F_POINTPARTICLES, &[muzzle, vec3(env.global_vec(G_SHOTORG_VISUAL)), vec3(dir), arg(1.0)])?;
    let me = env.global(G_SELF);
    let proj = env.call(F_PROJECTILE, &[arg(1.0), arg(PROJECTILE_FIREBALL), arg(1.0), ent(me)])?[0];
    let args = [
        ent(proj),
        vec3(env.global_vec(G_SHOTORG)),
        arg(IMPACT_FIREBALL),
        arg(WEAPON_FIREBALL + SECONDARY),
        g(env, G_S_DAMAGE),
        g(env, G_S_DAMAGE + 1),
        g(env, G_S_DAMAGE + 2),
        g(env, G_S_DAMAGE + 3),
        arg(0.0),
        arg(MOVETYPE_FLY),
    ];
    env.call(F_SETUP, &args)?;
    let time = env.global_float(G_TIME);
    env.set_field_float(proj, PUSHLTIME, time + env.global_float(G_S_LIFETIME))?;
    env.set_field(proj, USE, env.function(F_EXPLODE_SELF))?;
    env.set_field(proj, THINK, env.function(F_THINK))?;
    env.set_field_float(proj, NEXTTHINK, time)?;
    env.set_field(proj, HEALTH, env.global(G_S_HEALTH))?;
    let me = env.global(G_SELF);
    env.set_field(proj, TEAM, env.field(me, TEAM)?)?;
    env.set_field(proj, EVENT_DAMAGE, env.function(F_DAMAGE_EVENT))?;
    env.set_field(proj, TAKEDAMAGE, env.global(G_DAMAGE_YES))?;
    env.set_field(proj, DAMAGEFORCESCALE, env.global(G_S_FORCESCALE))?;
    let speed = env.global_float(G_S_SPEED);
    env.set_field_vec(proj, VELOCITY, env.global_vec(G_SHOTDIR).map(|x| x * speed))?;
    env.call(F_SETUP_VELOCITY, &[ent(proj)])?;
    env.set_field(proj, TOUCH, env.function(F_TOUCHEXPLODE))?;
    Ok(Some([env.vm.globals[0]; 3]))
});

/// `weapon_fireball_attack_effect(i, f_diff)`: the shot set up without
/// sound nor kick, its start moved by `f_diff` (up, right) on the gun's
/// four barrels, the barrel's flash before the fireball.
pub(super) const WEAPON_FIREBALL_ATTACK_EFFECT: Rule = fireball_rule("weapon_fireball_attack_effect", 0xe55834b2eccd3232, &[1, 3], |env, a| {
    use fireball::*;
    let me = env.global(G_SELF);
    env.call(F_SHOTDIR, &[ent(me), vec3(env.global_vec(G_V_FORWARD)), arg(0.0), env.string(S_EMPTY), arg(0.0)])?;
    let (x, y) = (f32::from_bits(a[1][0]), f32::from_bits(a[1][1]));
    let (up, right, org) = (env.global_vec(G_V_UP), env.global_vec(G_V_RIGHT), env.global_vec(G_SHOTORG));
    env.set_global_vec(G_SHOTORG, [0, 1, 2].map(|k| org[k] + (x * up[k] + y * right[k])));
    let flash = env.call(F_EFFECTNUM, &[env.string(S_PREATTACK)])?;
    let dir = env.global_vec(G_SHOTDIR).map(|x| x * 1000.0);
    env.call(F_POINTPARTICLES, &[flash, vec3(env.global_vec(G_SHOTORG_VISUAL)), vec3(dir), arg(1.0)])?;
    Ok(Some([env.vm.globals[0]; 3]))
});

/// The secondary's frames before the shot: a barrel's flash (`i`,
/// `f_diff`), then the next frame after `g_balance_fireball_secondary_animtime`.
fn fireball_frame(env: &mut RuleEnv, i: f32, f_diff: [f32; 3], next: u32) -> anyhow::Result<Option<[u32; 3]>> {
    use fireball::*;
    env.call(F_EFFECT, &[arg(i), vec3(f_diff)])?;
    env.call(F_THINKF, &[arg(FRAME_FIRE1), [env.global(G_S_ANIMTIME), 0, 0], [next, 0, 0]])?;
    Ok(Some([env.vm.globals[0]; 3]))
}

/// `weapon_fireball_attack2_frame0`: the rockets spent, a barrel's
/// flash, the charging sound.
pub(super) const WEAPON_FIREBALL_ATTACK2_FRAME0: Rule = fireball_rule("weapon_fireball_attack2_frame0", 0x1193beb85bddeee2, &[], |env, _| {
    use fireball::*;
    let me = env.global(G_SELF);
    if bitand(env.field_float(me, ITEMS)?, UNLIMITED_AMMO) == 0.0 {
        env.set_field_float(me, AMMO_ROCKETS, env.field_float(me, AMMO_ROCKETS)? - env.global_float(G_S_AMMO))?;
    }
    env.call(F_EFFECT, &[arg(0.0), vec3([-1.25, -3.75, 0.0])])?;
    let me = env.global(G_SELF);
    env.call(F_SOUND, &[ent(me), arg(CHAN_WEAPON), env.string(S_PREFIRE2), arg(VOL_BASE), arg(ATTN_NORM)])?;
    let next = env.function(F_FRAME1);
    env.call(F_THINKF, &[arg(FRAME_FIRE1), [env.global(G_S_ANIMTIME), 0, 0], [next, 0, 0]])?;
    Ok(Some([env.vm.globals[0]; 3]))
});

pub(super) const WEAPON_FIREBALL_ATTACK2_FRAME1: Rule = fireball_rule("weapon_fireball_attack2_frame1", 0xd14ca0727534e960, &[], |env, _| {
    let next = env.function(fireball::F_FRAME1 + 1);
    fireball_frame(env, 1.0, [1.25, -3.75, 0.0], next)
});

pub(super) const WEAPON_FIREBALL_ATTACK2_FRAME2: Rule = fireball_rule("weapon_fireball_attack2_frame2", 0x377eefc2e8c88bea, &[], |env, _| {
    let next = env.function(fireball::F_FRAME1 + 2);
    fireball_frame(env, 0.0, [-1.25, 3.75, 0.0], next)
});

pub(super) const WEAPON_FIREBALL_ATTACK2_FRAME3: Rule = fireball_rule("weapon_fireball_attack2_frame3", 0xe8e7bb65f9045d97, &[], |env, _| {
    let next = env.function(fireball::F_FRAME1 + 3);
    fireball_frame(env, 0.0, [1.25, 3.75, 0.0], next)
});

/// `weapon_fireball_attack2_frame4`: the fireball, then ready.
pub(super) const WEAPON_FIREBALL_ATTACK2_FRAME4: Rule = fireball_rule("weapon_fireball_attack2_frame4", 0xfad6bf7bf2e3442, &[], |env, _| {
    use fireball::*;
    env.call(F_ATTACK2, &[])?;
    let ready = env.function(F_READY);
    env.call(F_THINKF, &[arg(FRAME_FIRE1), [env.global(G_S_ANIMTIME), 0, 0], [ready, 0, 0]])?;
    Ok(Some([env.vm.globals[0]; 3]))
});

/// `weapon_fireball_mine_think`: a fire mine gone past its life or in
/// water; away from its owner for three thinks it may hurt them too;
/// its lasers.
pub(super) const WEAPON_FIREBALL_MINE_THINK: Rule = fireball_rule("weapon_fireball_mine_think", 0x6bbb44905849fb2d, &[], |env, _| {
    use fireball::*;
    let me = env.global(G_SELF);
    if env.global_float(G_TIME) > env.field_float(me, PUSHLTIME)? || env.field_float(me, WATERLEVEL)? > 0.0 {
        env.call(F_REMOVE, &[ent(me)])?;
        return Ok(Some([env.vm.globals[0]; 3]));
    }
    let owner = env.field(me, OWNER)?;
    if Vm::truth(owner) {
        let (a, b) = (fireball_center(env, me)?, fireball_center(env, owner)?);
        let gap = f32::from_bits(env.call(F_VLEN, &[vec3([0, 1, 2].map(|k| a[k] - b[k]))])?[0]);
        if gap > env.global_float(G_P_LASER) {
            env.set_field_float(me, CNT, env.field_float(me, CNT)? + 1.0)?;
            if env.field_float(me, CNT)? == 3.0 {
                env.set_field(me, OWNER, 0)?;
            }
        } else {
            env.set_field_float(me, CNT, 0.0)?;
        }
    }
    fireball_lasers(env, G_P_LASER)?;
    Ok(Some([env.vm.globals[0]; 3]))
});

/// `weapon_fireball_mine_touch`: `PROJECTILE_TOUCH`, then something to
/// aim at set on fire (the hit counted, the mine gone) unless the fire
/// refuses; else it bounces (its death type a bounce's).
pub(super) const WEAPON_FIREBALL_MINE_TOUCH: Rule = fireball_rule("weapon_fireball_mine_touch", 0x97bd728297fa7491, &[], |env, _| {
    use fireball::*;
    if !projectile_touch(env)? {
        return Ok(Some([env.vm.globals[0]; 3]));
    }
    let other = env.global(G_OTHER);
    if env.field_float(other, TAKEDAMAGE)? == env.global_float(G_DAMAGE_AIM) {
        let me = env.global(G_SELF);
        let deathtype = bitor(env.field_float(me, DEATHTYPE)?, HEADSHOT);
        let args = [ent(other), ent(env.field(me, REALOWNER)?), [env.global(G_P_DAMAGE), 0, 0], [env.global(G_P_DAMAGETIME), 0, 0], arg(deathtype)];
        if f32::from_bits(env.call(F_FIRE_ADD_DAMAGE, &args)?[0]) >= 0.0 {
            let me = env.global(G_SELF);
            let args = [ent(env.field(me, REALOWNER)?), ent(env.global(G_OTHER)), [env.field(me, DEATHTYPE)?, 0, 0], arg(1.0), [env.global(G_P_DAMAGE), 0, 0]];
            env.call(F_SCORE_HITS, &args)?;
            let me = env.global(G_SELF);
            env.call(F_REMOVE, &[ent(me)])?;
            return Ok(Some([env.vm.globals[0]; 3]));
        }
    }
    let me = env.global(G_SELF);
    env.set_field_float(me, DEATHTYPE, bitor(env.field_float(me, DEATHTYPE)?, BOUNCE))?;
    Ok(Some([env.vm.globals[0]; 3]))
});

/// `weapon_fireball_attack1`: a fire mine from one of the four barrels
/// in turn (a trace to it, from the shot's start), thrown up a little,
/// bouncing.
pub(super) const WEAPON_FIREBALL_ATTACK1: Rule = fireball_rule("weapon_fireball_attack1", 0x51ba10a2c4346b27, &[], |env, _| {
    use fireball::*;
    let g = |env: &RuleEnv, k: usize| [env.global(k), 0, 0];
    let me = env.global(G_SELF);
    if bitand(env.field_float(me, ITEMS)?, UNLIMITED_AMMO) == 0.0 {
        env.set_field_float(me, AMMO_ROCKETS, env.field_float(me, AMMO_ROCKETS)? - env.global_float(G_P_AMMO))?;
    }
    let c = f32::from_bits(env.call(F_MOD, &[[env.field(me, BULLETCOUNTER)?, 0, 0], arg(4.0)])?[0]);
    let me = env.global(G_SELF);
    env.set_field_float(me, BULLETCOUNTER, env.field_float(me, BULLETCOUNTER)? + 1.0)?;
    let f_diff = if c == 0.0 {
        [-1.25, -3.75]
    } else if c == 1.0 {
        [1.25, -3.75]
    } else if c == 2.0 {
        [-1.25, 3.75]
    } else {
        [1.25, 3.75]
    };
    env.call(F_SHOTDIR, &[ent(me), vec3(env.global_vec(G_V_FORWARD)), g(env, G_P_RECOIL), env.string(S_FIRE), arg(1.0)])?;
    let (up, right, org) = (env.global_vec(G_V_UP), env.global_vec(G_V_RIGHT), env.global_vec(G_SHOTORG));
    let to = [0, 1, 2].map(|k| (org[k] + f_diff[0] * up[k]) + f_diff[1] * right[k]);
    fireball_trace(env, org, to)?;
    env.set_global_vec(G_SHOTORG, env.global_vec(G_TRACE_ENDPOS));
    let muzzle = env.call(F_EFFECTNUM, &[env.string(S_MUZZLE)])?;
    let dir = env.global_vec(G_SHOTDIR).map(|x| x * 1000.0);
    env.call(F_POINTPARTICLES, &[muzzle, vec3(env.global_vec(G_SHOTORG_VISUAL)), vec3(dir), arg(1.0)])?;
    let me = env.global(G_SELF);
    let proj = env.call(F_PROJECTILE, &[arg(1.0), arg(PROJECTILE_FIREMINE), arg(1.0), ent(me)])?[0];
    let args = [ent(proj), vec3(env.global_vec(G_SHOTORG)), arg(0.0), arg(WEAPON_FIREBALL), g(env, G_P_DAMAGE), arg(0.0), arg(0.0), arg(0.0), arg(1.0), arg(MOVETYPE_BOUNCE)];
    env.call(F_SETUP, &args)?;
    env.set_field_float(proj, SOLID, SOLID_CORPSE)?;
    env.set_field(proj, TOUCH, env.function(F_MINE_TOUCH))?;
    env.set_field(proj, THINK, env.function(F_MINE_THINK))?;
    let time = env.global_float(G_TIME);
    env.set_field_float(proj, NEXTTHINK, time)?;
    env.set_field(proj, DAMAGEFORCESCALE, env.global(G_P_FORCESCALE))?;
    let (dir, up) = (env.global_vec(G_SHOTDIR), env.global_vec(G_V_UP));
    let (speed, speed_up) = (env.global_float(G_P_SPEED), env.global_float(G_P_SPEED_UP));
    env.set_field_vec(proj, VELOCITY, [0, 1, 2].map(|k| dir[k] * speed + up[k] * speed_up))?;
    env.set_field_float(proj, PUSHLTIME, time + env.global_float(G_P_LIFETIME))?;
    env.call(F_SETUP_VELOCITY, &[ent(proj)])?;
    Ok(Some([env.vm.globals[0]; 3]))
});

/// `weapon_fireball` (`server/weapon/fireball.qc`), its think: the fire
/// mines, the fireball (its charge, then not again before
/// `g_balance_fireball_secondary_refire2`). Switched by
/// `sv_rust_weapon_think`.
pub(super) const WEAPON_FIREBALL: Rule = Rule {
    function: "weapon_fireball",
    cvar: "sv_rust_weapon_think",
    code: 0x376c1ff1f0496648,
    parms: &[1],
    returns: 1,
    fields: &["bulletcounter", "fireball_secondarytime"],
    globals: &[
        "self",
        "time",
        "fireball_buttonatck1",
        "fireball_buttonatck2",
        "g_balance_fireball_primary_refire",
        "g_balance_fireball_primary_animtime",
        "g_balance_fireball_secondary_refire",
        "g_balance_fireball_secondary_refire2",
        "weapon_deathtype",
        "weapon_deathtypestring",
    ],
    calls: &["weapon_prepareattack", "weapon_thinkf", "weapon_ready", "weapon_fireball_attack1", "weapon_fireball_attack2_frame0"],
    strings: &[
        "should have used a smaller gun",
        "forgot about some firemine",
        "could not hide from #'s fireball",
        "saw the pretty lights of #'s fireball",
        "got too close to #'s fireball",
        "tasted #'s fireball",
        "tried to catch #'s firemine",
        "fatefully ignored #'s firemine",
    ],
    run: RuleRun::Acts(weapon_fireball),
};

/// `float(float req)`, `self` the player.
fn weapon_fireball(env: &mut RuleEnv, args: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    use dispatch::*;
    const BULLETCOUNTER: usize = 0;
    const SECONDARYTIME: usize = 1;
    const G_TIME: usize = 1;
    const G_BUTTON1: usize = 2;
    const G_BUTTON2: usize = 3;
    const G_P_REFIRE: usize = 4;
    const G_P_ANIMTIME: usize = 5;
    const G_S_REFIRE: usize = 6;
    const G_S_REFIRE2: usize = 7;
    const G_DEATHTYPE: usize = 8;
    const G_DEATHTYPESTRING: usize = 9;
    const F_PREPARE: usize = 0;
    const F_THINKF: usize = 1;
    const F_READY: usize = 2;
    const F_ATTACK1: usize = 3;
    const F_FRAME0: usize = 4;
    let req = f32::from_bits(args[0][0]);
    match req {
        1.0 => {
            env.set_field_float(env.global(G_SELF), BULLETCOUNTER, 0.0)?;
            return Ok(Some(arg(1.0)));
        }
        5.0 | 6.0 => {
            let deathtype = env.global_float(G_DEATHTYPE);
            let bit = |b: i32| bitand(deathtype, b) != 0.0;
            let k = match (req == 6.0, bit(0x100), bit(0x400), bit(0x200), bit(0x800)) {
                (false, true, ..) => 0,
                (false, false, ..) => 1,
                (true, true, true, true, _) => 2,
                (true, true, true, false, _) => 3,
                (true, true, false, true, _) => 4,
                (true, true, false, false, _) => 5,
                (true, false, _, _, true) => 6,
                _ => 7,
            };
            env.set_global(G_DEATHTYPESTRING, env.string(k)[0]);
            return Ok(Some(arg(1.0)));
        }
        7.0 | 9.0 => return Ok(Some(arg(1.0))),
        8.0 => {
            env.set_field(env.global(G_SELF), SECONDARYTIME, env.global(G_TIME))?;
            return Ok(Some(arg(1.0)));
        }
        THINK => {}
        _ => return Ok(None),
    }
    if dispatch_button(env, G_BUTTON1)? && dispatch_prepare(env, F_PREPARE, 0.0, G_P_REFIRE)? {
        env.call(F_ATTACK1, &[])?;
        dispatch_thinkf(env, F_THINKF, FIRE2, G_P_ANIMTIME, env.function(F_READY))?;
    }
    if dispatch_button(env, G_BUTTON2)? && env.global_float(G_TIME) >= env.field_float(env.global(G_SELF), SECONDARYTIME)? && dispatch_prepare(env, F_PREPARE, 1.0, G_S_REFIRE)? {
        env.call(F_FRAME0, &[])?;
        let next = env.global_float(G_TIME) + env.global_float(G_S_REFIRE2);
        env.set_field_float(env.global(G_SELF), SECONDARYTIME, next)?;
    }
    Ok(Some(arg(1.0)))
}

/// `weapon_melee_attack_think` (`server/weapon/melee.qc`), a melee
/// strike's tick: gone when spent or its player left; a trace ahead of
/// the player (lag compensated, through warpzones) that hurts what it
/// hits, a share of the damage each tick (all of it with `_onehit`,
/// then the strike ends). A kick (`g_balance_melee 2`, no extra damage)
/// aims with the body's angles and pushes up. Switched by
/// `sv_rust_weapon_melee`.
pub(super) const WEAPON_MELEE_ATTACK_THINK: Rule = Rule {
    function: "weapon_melee_attack_think",
    cvar: "sv_rust_weapon_melee",
    code: 0x704959e3f0817ce,
    parms: &[],
    returns: 0,
    fields: &["cnt", "owner", "playerid", "dmg", "angles", "v_angle", "count", "takedamage", "delay", "nextthink"],
    globals: &[
        "self",
        "weapon_shotorg",
        "weapon_shotdir",
        "v_forward",
        "trace_fraction",
        "trace_ent",
        "trace_endpos",
        "warpzone_trace_transform",
        "g_balance_melee",
        "g_balance_melee_kick_onehit",
        "g_balance_melee_kick_force",
        "g_balance_melee_kick_force_up",
        "g_balance_melee_kick_damage",
        "g_balance_melee_onehit",
        "g_balance_melee_force",
        "g_balance_melee_damage",
        "g_balance_melee_distance",
        "g_balance_melee_ticrate",
    ],
    calls: &["remove", "makevectors", "antilag_begin", "weapon_setup_shotdir", "warpzone_trace_line", "antilag_end", "weapon_score_hits", "warpzone_transform_velocity", "damage"],
    strings: &[""],
    run: RuleRun::Acts(|env, _| {
        const CNT: usize = 0;
        const OWNER: usize = 1;
        const PLAYERID: usize = 2;
        const DMG: usize = 3;
        const ANGLES: usize = 4;
        const V_ANGLE: usize = 5;
        const COUNT: usize = 6;
        const TAKEDAMAGE: usize = 7;
        const DELAY: usize = 8;
        const NEXTTHINK: usize = 9;
        const G_SELF: usize = 0;
        const G_SHOTORG: usize = 1;
        const G_SHOTDIR: usize = 2;
        const G_V_FORWARD: usize = 3;
        const G_TRACE_FRACTION: usize = 4;
        const G_TRACE_ENT: usize = 5;
        const G_TRACE_ENDPOS: usize = 6;
        const G_TRANSFORM: usize = 7;
        const G_MELEE: usize = 8;
        /// `_kick_onehit`, `_kick_force`, `_kick_force_up`, `_kick_damage`.
        const G_KICK: usize = 9;
        const G_ONEHIT: usize = 13;
        const G_FORCE: usize = 14;
        const G_DAMAGE: usize = 15;
        const G_DISTANCE: usize = 16;
        const G_TICRATE: usize = 17;
        const F_REMOVE: usize = 0;
        const F_MAKEVECTORS: usize = 1;
        const F_ANTILAG_BEGIN: usize = 2;
        const F_SHOTDIR: usize = 3;
        const F_TRACE: usize = 4;
        const F_ANTILAG_END: usize = 5;
        const F_SCORE_HITS: usize = 6;
        const F_TRANSFORM: usize = 7;
        const F_DAMAGE: usize = 8;
        /// `WEAPON_MELEE`, `TRACE_MOVE_NORMAL`.
        const WEAPON_MELEE: f32 = 19.0;
        const MOVE_NORMAL: f32 = 0.0;
        let done = |env: &RuleEnv| Ok(Some([env.vm.globals[0]; 3]));
        let me = env.global(G_SELF);
        if env.field_float(me, CNT)? < 0.0 || env.field_float(env.field(me, OWNER)?, PLAYERID)? != env.field_float(me, PLAYERID)? {
            env.call(F_REMOVE, &[ent(me)])?;
            return done(env);
        }
        env.set_field_float(me, CNT, env.field_float(me, CNT)? - 1.0)?;
        let (onehit, force, force_up, damage) = if env.global_float(G_MELEE) == 2.0 && !Vm::truth(env.field(me, DMG)?) {
            env.call(F_MAKEVECTORS, &[vec3(env.field_vec(env.field(me, OWNER)?, ANGLES)?)])?;
            (env.global_float(G_KICK), env.global_float(G_KICK + 1), env.global_float(G_KICK + 2), env.global_float(G_KICK + 3))
        } else {
            env.call(F_MAKEVECTORS, &[vec3(env.field_vec(env.field(me, OWNER)?, V_ANGLE)?)])?;
            let me = env.global(G_SELF);
            let damage = if Vm::truth(env.field(me, DMG)?) { env.field_float(me, DMG)? } else { env.global_float(G_DAMAGE) };
            (env.global_float(G_ONEHIT), env.global_float(G_FORCE), 0.0, damage)
        };
        let me = env.global(G_SELF);
        let factor = if Vm::truth(onehit.to_bits()) { 1.0 } else { qdiv(1.0, env.field_float(me, COUNT)?) };
        env.call(F_ANTILAG_BEGIN, &[ent(env.field(me, OWNER)?)])?;
        let me = env.global(G_SELF);
        let owner = env.field(me, OWNER)?;
        let shots = if Vm::truth(env.field(me, DMG)?) { 1.0 } else { 0.0 };
        env.call(F_SHOTDIR, &[ent(owner), vec3(env.global_vec(G_V_FORWARD)), arg(0.0), env.string(0), arg(shots)])?;
        let (org, dir) = (env.global_vec(G_SHOTORG), env.global_vec(G_SHOTDIR));
        let distance = env.global_float(G_DISTANCE);
        let from = [0, 1, 2].map(|k| org[k] - dir[k] * 20.0);
        let to = [0, 1, 2].map(|k| org[k] + dir[k] * distance);
        let me = env.global(G_SELF);
        env.call(F_TRACE, &[vec3(from), vec3(to), arg(MOVE_NORMAL), ent(me)])?;
        env.call(F_ANTILAG_END, &[])?;
        let hit = env.global(G_TRACE_ENT);
        if env.global_float(G_TRACE_FRACTION) < 1.0 && Vm::truth(hit) && Vm::truth(env.field(hit, TAKEDAMAGE)?) {
            let me = env.global(G_SELF);
            if Vm::truth(env.field(me, DMG)?) {
                let owner = env.field(me, OWNER)?;
                env.call(F_SCORE_HITS, &[ent(owner), ent(env.global(G_TRACE_ENT)), arg(WEAPON_MELEE), arg(1.0), arg(damage * factor)])?;
            }
            let me = env.global(G_SELF);
            let (attacker, inflictor) = (env.field(me, OWNER)?, env.field(me, OWNER)?);
            let amount = damage * factor;
            let v = env.call(F_TRANSFORM, &[[env.global(G_TRANSFORM), 0, 0], vec3(env.global_vec(G_SHOTDIR))])?.map(f32::from_bits);
            let push = [0, 1, 2].map(|k| v[k] * force * factor + [0.0, 0.0, 1.0][k] * force_up * factor);
            let args = [ent(env.global(G_TRACE_ENT)), ent(attacker), ent(inflictor), arg(amount), arg(WEAPON_MELEE), vec3(env.global_vec(G_TRACE_ENDPOS)), vec3(push)];
            env.call(F_DAMAGE, &args)?;
            if Vm::truth(onehit.to_bits()) {
                let me = env.global(G_SELF);
                env.call(F_REMOVE, &[ent(me)])?;
                return done(env);
            }
        }
        let me = env.global(G_SELF);
        env.set_field_float(me, DELAY, env.field_float(me, DELAY)? + env.global_float(G_TICRATE))?;
        env.set_field(me, NEXTTHINK, env.field(me, DELAY)?)?;
        done(env)
    }),
};

/// `weapon_melee_attack(melee_type, extradmg, snd)`: a melee strike (a
/// kick, type 2, once for an akimbo player) by the player (the akimbo
/// owner): its sound, the strike's entity ticking `g_balance_melee_time`
/// long from `g_balance_melee_delay` on; a kick shows the player from
/// behind for its animation. Switched by `sv_rust_weapon_melee`.
pub(super) const WEAPON_MELEE_ATTACK: Rule = Rule {
    function: "weapon_melee_attack",
    cvar: "sv_rust_weapon_melee",
    code: 0xd31d8e44f7d6efc4,
    parms: &[1, 1, 1],
    returns: 0,
    fields: &["owner", "think", "delay", "nextthink", "cnt", "count", "dphitcontentsmask", "dmg", "playerid"],
    globals: &["self", "time", "g_balance_melee_delay", "g_balance_melee_time", "g_balance_melee_ticrate", "g_balance_melee_animtime"],
    calls: &["akimbo_active", "akimbo_owner", "vm_sound", "spawn", "weapon_melee_attack_think", "ceil", "max", "thirdview_set"],
    strings: &[],
    run: RuleRun::Acts(|env, a| {
        const OWNER: usize = 0;
        const THINK: usize = 1;
        const DELAY: usize = 2;
        const NEXTTHINK: usize = 3;
        const CNT: usize = 4;
        const COUNT: usize = 5;
        const CONTENTS: usize = 6;
        const DMG: usize = 7;
        const PLAYERID: usize = 8;
        const G_SELF: usize = 0;
        const G_TIME: usize = 1;
        const G_DELAY: usize = 2;
        const G_TIME_LONG: usize = 3;
        const G_TICRATE: usize = 4;
        const G_ANIMTIME: usize = 5;
        const F_AKIMBO_ACTIVE: usize = 0;
        const F_AKIMBO_OWNER: usize = 1;
        const F_SOUND: usize = 2;
        const F_SPAWN: usize = 3;
        const F_THINK: usize = 4;
        const F_CEIL: usize = 5;
        const F_MAX: usize = 6;
        const F_THIRDVIEW: usize = 7;
        /// `CHAN_WEAPON`, `VOL_BASE`, `ATTN_NORM`, and
        /// `VM_DPCONTENTS_SOLID | _BODY | _CORPSE`.
        const CHAN_WEAPON: f32 = 1.0;
        const VOL_BASE: f32 = 0.7;
        const ATTN_NORM: f32 = 0.5;
        const CONTENTS_HIT: f32 = 97.0;
        let done = |env: &RuleEnv| Ok(Some([env.vm.globals[0]; 3]));
        let kick = f32::from_bits(a[0][0]) == 2.0;
        if kick && f32::from_bits(env.call(F_AKIMBO_ACTIVE, &[ent(env.global(G_SELF))])?[0]) > 1.0 {
            return done(env);
        }
        let owner = env.call(F_AKIMBO_OWNER, &[ent(env.global(G_SELF))])?;
        env.call(F_SOUND, &[owner, arg(CHAN_WEAPON), a[2], arg(VOL_BASE), arg(ATTN_NORM)])?;
        let melee = env.call(F_SPAWN, &[])?[0];
        let owner = env.call(F_AKIMBO_OWNER, &[ent(env.global(G_SELF))])?[0];
        env.set_field(melee, OWNER, owner)?;
        env.set_field(melee, THINK, env.function(F_THINK))?;
        let at = env.global_float(G_TIME) + env.global_float(G_DELAY);
        env.set_field_float(melee, NEXTTHINK, at)?;
        env.set_field_float(melee, DELAY, at)?;
        let ticks = env.call(F_CEIL, &[arg(qdiv(env.global_float(G_TIME_LONG), env.global_float(G_TICRATE)))])?;
        let n = env.call(F_MAX, &[arg(1.0), arg(1.0 + f32::from_bits(ticks[0]))])?[0];
        env.set_field(melee, COUNT, n)?;
        env.set_field(melee, CNT, n)?;
        env.set_field_float(melee, CONTENTS, CONTENTS_HIT)?;
        env.set_field(melee, DMG, a[1][0])?;
        env.set_field(melee, PLAYERID, env.field(env.field(melee, OWNER)?, PLAYERID)?)?;
        if kick {
            env.call(F_THIRDVIEW, &[ent(env.global(G_SELF)), [env.global(G_ANIMTIME), 0, 0], arg(100.0), arg(10.0)])?;
        }
        done(env)
    }),
};

/// `weapon_melee_ready`: the gun ready, its animation's count reset.
/// Switched by `sv_rust_weapon_melee`.
pub(super) const WEAPON_MELEE_READY: Rule = Rule {
    function: "weapon_melee_ready",
    cvar: "sv_rust_weapon_melee",
    code: 0xdbd633dbcc314baf,
    parms: &[],
    returns: 0,
    fields: &["weaponentity", "cnt"],
    globals: &["self"],
    calls: &["weapon_ready"],
    strings: &[],
    run: RuleRun::Acts(|env, _| {
        env.call(0, &[])?;
        let gun = env.field(env.global(0), 0)?;
        if Vm::truth(gun) {
            env.set_field_float(gun, 1, 0.0)?;
        }
        Ok(Some([env.vm.globals[0]; 3]))
    }),
};

/// `weapon_melee_attack_check`: a melee strike with the weapon out (or
/// with none, for kicks), when the gun is ready: as `WEAPON_MELEE` for
/// `weapon_prepareattack`, its animation, then the weapon back. Switched
/// by `sv_rust_weapon_melee`.
pub(super) const WEAPON_MELEE_ATTACK_CHECK: Rule = Rule {
    function: "weapon_melee_attack_check",
    cvar: "sv_rust_weapon_melee",
    code: 0x9aa3c48e5348c35d,
    parms: &[],
    returns: 0,
    fields: &["weapon", "switchweapon", "weapon_think"],
    globals: &["self", "g_balance_melee", "g_balance_melee_refire", "g_balance_melee_animtime", "sv_sound_melee"],
    calls: &["weapon_ready", "weapon_prepareattack", "weapon_melee_attack", "weapon_thinkf", "weapon_melee_ready"],
    strings: &[],
    run: RuleRun::Acts(|env, _| {
        const WEAPON: usize = 0;
        const SWITCHWEAPON: usize = 1;
        const WEAPON_THINK: usize = 2;
        const G_SELF: usize = 0;
        const G_MELEE: usize = 1;
        const G_REFIRE: usize = 2;
        const G_ANIMTIME: usize = 3;
        const G_SOUND: usize = 4;
        const F_READY: usize = 0;
        const F_PREPARE: usize = 1;
        const F_ATTACK: usize = 2;
        const F_THINKF: usize = 3;
        const F_MELEE_READY: usize = 4;
        /// `WEAPON_MELEE`, `WEAPON_FRAME_MELEE`, `WEAPON_FRAME_MELEE2`.
        const WEAPON_MELEE: f32 = 19.0;
        const FRAME_MELEE: f32 = 4.0;
        const FRAME_MELEE2: f32 = 5.0;
        let done = |env: &RuleEnv| Ok(Some([env.vm.globals[0]; 3]));
        let me = env.global(G_SELF);
        if env.field_float(me, WEAPON)? != env.field_float(me, SWITCHWEAPON)? {
            return done(env);
        }
        if !Vm::truth(env.field(me, WEAPON)?) && env.global_float(G_MELEE) != 2.0 {
            return done(env);
        }
        let saved = env.field(me, WEAPON)?;
        env.set_field_float(me, WEAPON, WEAPON_MELEE)?;
        env.set_field_float(me, SWITCHWEAPON, WEAPON_MELEE)?;
        if !Vm::truth(saved) || env.field(me, WEAPON_THINK)? == env.function(F_READY) {
            if Vm::truth(env.call(F_PREPARE, &[arg(0.0), [env.global(G_REFIRE), 0, 0]])?[0]) {
                env.call(F_ATTACK, &[[env.global(G_MELEE), 0, 0], arg(0.0), [env.global(G_SOUND), 0, 0]])?;
                let frame = if env.global_float(G_MELEE) == 2.0 { FRAME_MELEE2 } else { FRAME_MELEE };
                let then = env.function(F_MELEE_READY);
                env.call(F_THINKF, &[arg(frame), [env.global(G_ANIMTIME), 0, 0], [then, 0, 0]])?;
            }
        }
        let me = env.global(G_SELF);
        env.set_field(me, WEAPON, saved)?;
        env.set_field(me, SWITCHWEAPON, saved)?;
        done(env)
    }),
};

/// `float(entity pl, float hittype) weapon_tuba_note`
/// (`server/weapon/tuba.qc`): the note a player plays, in semitones from
/// C: picked by the keys held (`movement`, a 3 by 3 pad: forward eb e
/// B, none f c d, back Gb G G#), an octave down crouching and up
/// jumping, a fifth up for the second attack, and a minor third up for
/// the tubas in Eb (the second and fourth teams, or an odd
/// `clientcolors` without teams). Switched by `sv_rust_weapon_tuba`,
/// with the next one.
pub(super) const WEAPON_TUBA_NOTE: Rule = Rule {
    function: "weapon_tuba_note",
    cvar: "sv_rust_weapon_tuba",
    code: 0x29f6a418c99096fd,
    parms: &[1, 1],
    returns: 1,
    fields: &["movement", "button5", "button2", "team", "clientcolors"],
    globals: &["HITTYPE_SECONDARY", "team_teams", "COLOR_TEAM2", "COLOR_TEAM4"],
    calls: &[],
    strings: &[],
    run: RuleRun::Acts(weapon_tuba_note),
};

fn weapon_tuba_note(env: &mut RuleEnv, args: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    const MOVEMENT: usize = 0;
    const CROUCH: usize = 1;
    const JUMP: usize = 2;
    const TEAM: usize = 3;
    const CLIENTCOLORS: usize = 4;
    const G_SECONDARY: usize = 0;
    const G_TEAMS: usize = 1;
    const G_TEAM2: usize = 2;
    const G_TEAM4: usize = 3;
    let (pl, hittype) = (args[0][0], f32::from_bits(args[1][0]));
    let movement = env.field_vec(pl, MOVEMENT)?;
    let mut movestate = 5.0f32;
    if movement[0] < 0.0 {
        movestate -= 3.0;
    }
    if movement[0] > 0.0 {
        movestate += 3.0;
    }
    if movement[1] < 0.0 {
        movestate -= 1.0;
    }
    if movement[1] > 0.0 {
        movestate += 1.0;
    }
    // The `switch`, a chain of `==`: no note for another state.
    let notes = [(1.0, -6.0), (2.0, -5.0), (3.0, -4.0), (4.0, 5.0), (5.0, 0.0), (6.0, 2.0), (7.0, 3.0), (8.0, 4.0), (9.0, -1.0)];
    let mut note = notes.iter().find(|&&(state, _)| state == movestate).map_or(0.0f32, |&(_, n)| n);
    let truth = |x: f32| Vm::truth(x.to_bits());
    if env.field_true(pl, CROUCH)? {
        note -= 12.0;
    }
    if env.field_true(pl, JUMP)? {
        note += 12.0;
    }
    if truth(bitand(hittype, env.global_float(G_SECONDARY) as i32)) {
        note += 7.0;
    }
    let eb = if truth(env.global_float(G_TEAMS)) {
        env.field_float(pl, TEAM)? == env.global_float(G_TEAM2) || env.field_float(pl, TEAM)? == env.global_float(G_TEAM4)
    } else {
        truth(bitand(env.field_float(pl, CLIENTCOLORS)?, 1))
    };
    if eb {
        note += 3.0;
    }
    Ok(float(note))
}

/// `void(float hittype) weapon_tuba_attack`: `self` plays its note
/// (`weapons/tuba_noteN.wav`, alternating its two weapon channels, at
/// `VOL_BASE * g_balance_tuba_volume` and `g_balance_tuba_attenuation`)
/// and hurts around it (`g_balance_tuba_damage`, `_edgedamage`,
/// `_radius`, `_force`, sparing its team), a smoke ring rising from the
/// tuba's bell.
pub(super) const WEAPON_TUBA_ATTACK: Rule = Rule {
    function: "weapon_tuba_attack",
    cvar: "sv_rust_weapon_tuba",
    code: 0x196b0774fbdb189b,
    parms: &[1],
    returns: 0,
    fields: &["tuba_notecount", "exteriorweaponentity"],
    globals: &[
        "self",
        "world",
        "v_forward",
        "v_right",
        "v_up",
        "HITTYPE_NOTEAMDAMAGE",
        "g_balance_tuba_volume",
        "g_balance_tuba_attenuation",
        "g_balance_tuba_damage",
        "g_balance_tuba_edgedamage",
        "g_balance_tuba_radius",
        "g_balance_tuba_force",
    ],
    calls: &["weapon_setup_shotdir", "weapon_tuba_note", "vm_ftos", "vm_strcat", "bound", "vm_sound", "damage_radius", "gettaginfo", "particleeffectnum", "pointparticles"],
    strings: &["", "weapons/tuba_note", ".wav", "smoke_ring"],
    run: RuleRun::Acts(weapon_tuba_attack),
};

fn weapon_tuba_attack(env: &mut RuleEnv, args: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    use rexuiz_game::quakec::{add, scale};
    const NOTECOUNT: usize = 0;
    const EXTERIOR: usize = 1;
    const G_SELF: usize = 0;
    const G_WORLD: usize = 1;
    const G_FORWARD: usize = 2;
    const G_RIGHT: usize = 3;
    const G_UP: usize = 4;
    const G_NOTEAMDAMAGE: usize = 5;
    const G_VOLUME: usize = 6;
    const G_ATTENUATION: usize = 7;
    const G_DAMAGE: usize = 8;
    const G_EDGEDAMAGE: usize = 9;
    const G_RADIUS: usize = 10;
    const G_FORCE: usize = 11;
    const F_SHOTDIR: usize = 0;
    const F_NOTE: usize = 1;
    const F_FTOS: usize = 2;
    const F_STRCAT: usize = 3;
    const F_BOUND: usize = 4;
    const F_SOUND: usize = 5;
    const F_RADIUS: usize = 6;
    const F_TAGINFO: usize = 7;
    const F_EFFECTNUM: usize = 8;
    const F_PARTICLES: usize = 9;
    const S_EMPTY: usize = 0;
    const S_NOTE: usize = 1;
    const S_WAV: usize = 2;
    const S_SMOKE: usize = 3;
    /// `CHAN_WEAPON`, `CHAN_WEAPON2`, `VOL_BASE`, `WEAPON_TUBA`.
    const CHAN_WEAPON: f32 = 1.0;
    const CHAN_WEAPON2: f32 = 5.0;
    const VOL_BASE: f32 = 0.7;
    const WEAPON_TUBA: i32 = 14;
    let hittype = args[0];
    let me = env.global(G_SELF);
    let forward = env.global_vec(G_FORWARD);
    env.call(F_SHOTDIR, &[ent(me), vec3(forward), arg(2.0), env.string(S_EMPTY), arg(1.0)])?;
    let me = env.global(G_SELF);
    let channel = if env.field_true(me, NOTECOUNT)? {
        env.set_field_float(me, NOTECOUNT, 0.0)?;
        CHAN_WEAPON
    } else {
        env.set_field_float(me, NOTECOUNT, 1.0)?;
        CHAN_WEAPON2
    };
    let note = env.call(F_NOTE, &[ent(me), hittype])?;
    let note = env.call(F_FTOS, &[note])?;
    let sample = env.call(F_STRCAT, &[env.string(S_NOTE), note, env.string(S_WAV)])?;
    let volume = env.call(F_BOUND, &[arg(0.0), arg(VOL_BASE * env.global_float(G_VOLUME)), arg(1.0)])?;
    let me = env.global(G_SELF);
    env.call(F_SOUND, &[ent(me), arg(channel), sample, volume, [env.global(G_ATTENUATION), 0, 0]])?;
    let deathtype = bitor(bitor(f32::from_bits(hittype[0]), WEAPON_TUBA), env.global_float(G_NOTEAMDAMAGE) as i32);
    let me = env.global(G_SELF);
    let g = |env: &RuleEnv, k: usize| [env.global(k), 0, 0];
    let world = ent(env.global(G_WORLD));
    env.call(
        F_RADIUS,
        &[ent(me), ent(me), g(env, G_DAMAGE), g(env, G_EDGEDAMAGE), g(env, G_RADIUS), world, g(env, G_FORCE), arg(0.0), arg(deathtype), world],
    )?;
    let gun = env.field(env.global(G_SELF), EXTERIOR)?;
    let o = env.call(F_TAGINFO, &[ent(gun), arg(0.0)])?.map(f32::from_bits);
    let effect = env.call(F_EFFECTNUM, &[env.string(S_SMOKE)])?;
    let up = env.global_vec(G_UP);
    let at = add(add(add(o, scale(up, 45.0)), scale(env.global_vec(G_RIGHT), -6.0)), scale(env.global_vec(G_FORWARD), 8.0));
    env.call(F_PARTICLES, &[effect, vec3(at), vec3(scale(env.global_vec(G_UP), 100.0)), arg(1.0)])?;
    Ok(Some([env.vm.globals[0]; 3]))
}

/// `float(float req) weapon_tuba`, the tuba's requests, `self` the
/// player: its think plays a note with either attack button, every
/// `g_balance_tuba_refire`; its death messages. The bots' aim, the
/// precache of its 46 notes and the settings' cache are left to the
/// QuakeC. Switched by `sv_rust_weapon_think`.
pub(super) const WEAPON_TUBA: Rule = Rule {
    function: "weapon_tuba",
    cvar: "sv_rust_weapon_think",
    code: 0xb34f5bb1a35a6b91,
    parms: &[1],
    returns: 1,
    fields: &["button0", "button3"],
    globals: &["self", "g_balance_tuba_refire", "g_balance_tuba_animtime", "HITTYPE_SECONDARY", "weapon_deathtypestring"],
    calls: &["weapon_prepareattack", "weapon_tuba_attack", "weapon_thinkf", "weapon_ready"],
    strings: &["hurt his own ears with the @!#%'n Tuba", "died of #'s great playing on the @!#%'n Tuba"],
    run: RuleRun::Acts(weapon_tuba),
};

fn weapon_tuba(env: &mut RuleEnv, args: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    const BUTTON_ATCK: usize = 0;
    const BUTTON_ATCK2: usize = 1;
    const G_SELF: usize = 0;
    const G_REFIRE: usize = 1;
    const G_ANIMTIME: usize = 2;
    const G_SECONDARY: usize = 3;
    const G_DEATHTYPESTRING: usize = 4;
    const F_PREPARE: usize = 0;
    const F_ATTACK: usize = 1;
    const F_THINKF: usize = 2;
    const F_READY: usize = 3;
    let req = f32::from_bits(args[0][0]);
    match req {
        // The bots' aim, the precache, the settings' cache.
        3.0 | 4.0 | 10.0 => return Ok(None),
        5.0 | 6.0 => {
            env.set_global(G_DEATHTYPESTRING, env.string(if req == 5.0 { 0 } else { 1 })[0]);
            return Ok(Some(arg(1.0)));
        }
        2.0 => {}
        _ => return Ok(Some(arg(1.0))),
    }
    for (button, secondary, hittype) in [(BUTTON_ATCK, 0.0, None), (BUTTON_ATCK2, 1.0, Some(G_SECONDARY))] {
        let me = env.global(G_SELF);
        if env.field_true(me, button)? && Vm::truth(env.call(F_PREPARE, &[arg(secondary), [env.global(G_REFIRE), 0, 0]])?[0]) {
            let hittype = hittype.map_or(arg(0.0), |k| [env.global(k), 0, 0]);
            env.call(F_ATTACK, &[hittype])?;
            env.call(F_THINKF, &[arg(secondary), [env.global(G_ANIMTIME), 0, 0], [env.function(F_READY), 0, 0]])?;
        }
    }
    Ok(Some(arg(1.0)))
}
