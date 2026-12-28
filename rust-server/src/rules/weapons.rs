//! Weapons: the small lookups every weapon frame makes many times
//! (`common/weapon.qc`, `server/akimbo.qc`, `server/weapon/melee.qc`).
//! Those read the game and change nothing, so compare mode checks them
//! call by call. And the weapon's frame (`weapon_frame`, `weapon_action`
//! in `server/weapon.qc`), which acts: checked by the lockstep games.

use super::float;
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
