//! RocketMinsta's buffs' modifiers (`server/rm/buffs.qc`), each on its
//! plugin chain: Stealth's alpha, Haste's fire rate and speed, Supply's
//! pickups and clip, Wrath's and Supply's nadget factors, Guard's health
//! and armour; Endurance's damage over time. Switched by
//! `sv_rust_buffs_mods`.
//!
//! A buff counts when it is in effect (`RM_BUFFS_PRESENT`: every bit in
//! `effective_buffs`).

use super::{arg, ent, float, vec3};
use crate::vm::{Rule, RuleEnv, RuleRun, Vm};
use rexuiz_game::buffs::present;
use rexuiz_game::quakec::{bound, max, min};

const SUPPLY: i32 = 1 << 1;
const GUARD: i32 = 1 << 2;
const HASTE: i32 = 1 << 3;
const WRATH: i32 = 1 << 8;
const STEALTH: i32 = 1 << 14;

fn has(env: &RuleEnv, e: u32, field: usize, buff: i32) -> anyhow::Result<bool> {
    Ok(present(env.field_float(e, field)?, buff))
}

fn f(a: [u32; 3]) -> f32 {
    f32::from_bits(a[0])
}

/// `float(entity plr, entity viewer, float a) rm_buffs_player_alpha_mod`:
/// a Stealth player's alpha, from `g_buffs_stealth_alpha` back to whole
/// over `g_buffs_stealth_regaintime` since it last fired
/// (`buff_stealth_time`), before its chain's next.
pub(super) const RM_BUFFS_PLAYER_ALPHA_MOD: Rule = Rule {
    function: "rm_buffs_player_alpha_mod",
    cvar: "sv_rust_buffs_mods",
    code: 0xaddee76fe280ea9a,
    parms: &[1, 1, 1],
    returns: 1,
    fields: &["effective_buffs", "buff_stealth_time"],
    globals: &["time", "g_buffs_stealth_alpha", "g_buffs_stealth_regaintime"],
    calls: &["rm_buffs_player_alpha_mod_next"],
    strings: &[],
    run: RuleRun::Acts(|env, args| {
        let (plr, mut a) = (args[0][0], f(args[2]));
        if has(env, plr, 0, STEALTH)? {
            let faded = 1.0 - env.global_float(1);
            let since = super::qdiv(env.global_float(0) - env.field_float(plr, 1)?, env.global_float(2));
            a *= 1.0 - faded * bound(0.0, since, 1.0);
        }
        Ok(Some(env.call(0, &[args[0], args[1], arg(a)])?))
    }),
};

/// `float(float secondary, float attacktime) rm_buffs_WeaponPrepareAttack`:
/// firing (`self`) shows a stealthy player again (`buff_stealth_time`).
pub(super) const RM_BUFFS_WEAPON_PREPARE_ATTACK: Rule = Rule {
    function: "rm_buffs_WeaponPrepareAttack",
    cvar: "sv_rust_buffs_mods",
    code: 0x12764ed422d0c31e,
    parms: &[1, 1],
    returns: 1,
    fields: &["buff_stealth_time"],
    globals: &["self", "time"],
    calls: &["rm_buffs_WeaponPrepareAttack_next"],
    strings: &[],
    run: RuleRun::Acts(|env, args| {
        let me = env.global(0);
        env.set_field_float(me, 0, env.global_float(1))?;
        Ok(Some(env.call(0, &[args[0], args[1]])?))
    }),
};

/// `void(entity capturer) rm_buffs_capturing`: capturing shows a
/// stealthy player again.
pub(super) const RM_BUFFS_CAPTURING: Rule = Rule {
    function: "rm_buffs_capturing",
    cvar: "sv_rust_buffs_mods",
    code: 0xee6193a6c9351cf9,
    parms: &[1],
    returns: 0,
    fields: &["buff_stealth_time"],
    globals: &["time"],
    calls: &["rm_buffs_capturing_next"],
    strings: &[],
    run: RuleRun::Acts(|env, args| {
        env.set_field_float(args[0][0], 0, env.global_float(0))?;
        env.call(0, &[args[0]])?;
        Ok(Some([env.vm.globals[0]; 3]))
    }),
};

/// `void(entity spot) rm_buffs_player_spawn`: a player (`self`) spawning
/// gets its Shiki point (`rm_buffs_meodp_point_attach`). Its chain's
/// next is not called, as in the QuakeC.
pub(super) const RM_BUFFS_PLAYER_SPAWN: Rule = Rule {
    function: "rm_buffs_player_spawn",
    cvar: "sv_rust_buffs_mods",
    code: 0xf825fe06059d608e,
    parms: &[1],
    returns: 0,
    fields: &[],
    globals: &["self"],
    calls: &["rm_buffs_meodp_point_attach", "rm_buffs_meodp_death_player"],
    strings: &[],
    run: RuleRun::Acts(|env, _| {
        let death = env.function(1);
        env.call(0, &[ent(env.global(0)), [death, 0, 0]])?;
        Ok(Some([env.vm.globals[0]; 3]))
    }),
};

/// `float(float f) rm_buffs_weapon_clip_capacity_mod`: Supply's clips
/// half again as large (rounded down), before its chain's next.
pub(super) const RM_BUFFS_WEAPON_CLIP_CAPACITY_MOD: Rule = Rule {
    function: "rm_buffs_weapon_clip_capacity_mod",
    cvar: "sv_rust_buffs_mods",
    code: 0x519e721840c1a7fd,
    parms: &[1],
    returns: 1,
    fields: &["effective_buffs"],
    globals: &["self"],
    calls: &["rm_buffs_weapon_clip_capacity_mod_next"],
    strings: &[],
    run: RuleRun::Acts(|env, args| {
        let mut c = f(args[0]);
        if has(env, env.global(0), 0, SUPPLY)? {
            c = (c * 1.5).floor();
        }
        Ok(Some(env.call(0, &[arg(c)])?))
    }),
};

/// A factor of `self` after its chain's next, times a Haste factor
/// (`g_buffs_haste_refire_rate`, `_move_rate`) with Haste.
fn haste_factor(env: &mut RuleEnv) -> anyhow::Result<Option<[u32; 3]>> {
    let factor = f(env.call(0, &[])?);
    if has(env, env.global(0), 0, HASTE)? {
        return Ok(float(factor * env.global_float(1)));
    }
    Ok(float(factor))
}

/// `float() rm_buffs_weapon_rate_factor`: Haste fires faster.
pub(super) const RM_BUFFS_WEAPON_RATE_FACTOR: Rule = Rule {
    function: "rm_buffs_weapon_rate_factor",
    cvar: "sv_rust_buffs_mods",
    code: 0x71ecd0e7cd15be16,
    parms: &[],
    returns: 1,
    fields: &["effective_buffs"],
    globals: &["self", "g_buffs_haste_refire_rate"],
    calls: &["rm_buffs_weapon_rate_factor_next"],
    strings: &[],
    run: RuleRun::Acts(|env, _| haste_factor(env)),
};

/// `float() rm_buffs_physics_max_speed_mod`: Haste runs faster.
pub(super) const RM_BUFFS_PHYSICS_MAX_SPEED_MOD: Rule = Rule {
    function: "rm_buffs_physics_max_speed_mod",
    cvar: "sv_rust_buffs_mods",
    code: 0x171c948336b0c624,
    parms: &[],
    returns: 1,
    fields: &["effective_buffs"],
    globals: &["self", "g_buffs_haste_move_rate"],
    calls: &["rm_buffs_physics_max_speed_mod_next"],
    strings: &[],
    run: RuleRun::Acts(|env, _| haste_factor(env)),
};

/// `float(entity to, float f) rm_buffs_item_give_factor`: Supply's
/// pickups give `g_buffs_supply_pickup_multiplier` times more, before
/// its chain's next.
pub(super) const RM_BUFFS_ITEM_GIVE_FACTOR: Rule = Rule {
    function: "rm_buffs_item_give_factor",
    cvar: "sv_rust_buffs_mods",
    code: 0x1198109dc1c35cb7,
    parms: &[1, 1],
    returns: 1,
    fields: &["effective_buffs"],
    globals: &["g_buffs_supply_pickup_multiplier"],
    calls: &["rm_buffs_item_give_factor_next"],
    strings: &[],
    run: RuleRun::Acts(|env, args| {
        let mut factor = f(args[1]);
        if has(env, args[0][0], 0, SUPPLY)? {
            factor *= env.global_float(0);
        }
        Ok(Some(env.call(0, &[args[0], arg(factor)])?))
    }),
};

/// A nadget factor of `plr`: the global's value with Wrath, else 1.
fn wrath_or_one(env: &mut RuleEnv, args: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    Ok(float(if has(env, args[0][0], 0, WRATH)? { env.global_float(0) } else { 1.0 }))
}

macro_rules! wrath_rule {
    ($name:ident, $function:literal, $code:literal, $global:literal, $doc:literal) => {
        #[doc = $doc]
        pub(super) const $name: Rule = Rule {
            function: $function,
            cvar: "sv_rust_buffs_mods",
            code: $code,
            parms: &[1],
            returns: 1,
            fields: &["effective_buffs"],
            globals: &[$global],
            calls: &[],
            strings: &[],
            run: RuleRun::Acts(wrath_or_one),
        };
    };
}

wrath_rule!(RM_BUFFS_NADGET_POWER, "rm_buffs_nadget_power", 0xd80ab5d8526f66f, "g_buffs_wrath_hgpower", "`float(entity plr) rm_buffs_nadget_power`: Wrath's nadget power.");
wrath_rule!(RM_BUFFS_NADGET_COOLDOWN, "rm_buffs_nadget_cooldown", 0x35f023729e3f4a97, "g_buffs_wrath_hgcooldown", "`float(entity plr) rm_buffs_nadget_cooldown`: Wrath's nadget cooldown factor.");
wrath_rule!(
    RM_BUFFS_NADGET_REGEN_DAMAGE_PAUSE,
    "rm_buffs_nadget_regen_damage_pause",
    0x8a6a04ef6548bab1,
    "g_buffs_wrath_hgregen_damagepause",
    "`float(entity plr) rm_buffs_nadget_regen_damage_pause`: Wrath's pause of the nadget's regeneration after damage."
);
wrath_rule!(
    RM_BUFFS_NADGET_BONUS_MULTIPLIER,
    "rm_buffs_nadget_bonus_multiplier",
    0x3eef84d2d7f5ad0,
    "g_buffs_wrath_hgbonusmultiplier",
    "`float(entity plr) rm_buffs_nadget_bonus_multiplier`: Wrath's nadget bonus factor."
);

/// `float(entity plr) rm_buffs_nadget_regen`: the nadget's regeneration
/// factor, Supply's (`g_buffs_supply_hg_regenscale`) times Wrath's
/// (`g_buffs_wrath_hgregen`).
pub(super) const RM_BUFFS_NADGET_REGEN: Rule = Rule {
    function: "rm_buffs_nadget_regen",
    cvar: "sv_rust_buffs_mods",
    code: 0x5815a8cceb0b2c7b,
    parms: &[1],
    returns: 1,
    fields: &["effective_buffs"],
    globals: &["g_buffs_supply_hg_regenscale", "g_buffs_wrath_hgregen"],
    calls: &[],
    strings: &[],
    run: RuleRun::Acts(|env, args| {
        let plr = args[0][0];
        let mut scale = 1.0;
        if has(env, plr, 0, SUPPLY)? {
            scale *= env.global_float(0);
        }
        if has(env, plr, 0, WRATH)? {
            scale *= env.global_float(1);
        }
        Ok(float(scale))
    }),
};

/// `void() rm_buffs_player_health_armor_mods_set`, after its chain's
/// next: a Guard player (`self`) rots and regenerates towards
/// `g_buffs_guard_health` and `g_buffs_guard_armor` instead of the usual
/// (`player_calc_rot_regen`), the usual rot and regeneration turned off
/// (`plugin_player_health_armor_rot_regen`); its health below 1, it dies
/// of rot. As the QuakeC, the health regenerates at
/// `g_buffs_guard_armor_regen`.
pub(super) const RM_BUFFS_PLAYER_HEALTH_ARMOR_MODS_SET: Rule = Rule {
    function: "rm_buffs_player_health_armor_mods_set",
    cvar: "sv_rust_buffs_mods",
    code: 0x7047b2fdfe18058,
    parms: &[],
    returns: 0,
    fields: &["effective_buffs", "health", "pauseregen_finished", "pauserothealth_finished", "event_damage", "origin", "armorvalue", "pauserotarmor_finished"],
    globals: &[
        "self",
        "time",
        "frametime",
        "plugin_player_health_armor_rot_regen",
        "g_balance_health_limit",
        "plugin_player_armor_health_limit_mod",
        "g_buffs_guard_health",
        "plugin_player_health_max_mod",
        "plugin_player_regen_mod",
        "plugin_player_rot_mod",
        "g_buffs_guard_armor_regen",
        "g_balance_health_regenlinear",
        "g_balance_health_rot",
        "g_balance_health_rotlinear",
        "DEATH_ROT",
        "g_balance_armor_limit",
        "g_balance_armor_rotstable",
        "g_buffs_guard_armor",
        "g_balance_armor_regenlinear",
        "g_balance_armor_rot",
        "g_balance_armor_rotlinear",
    ],
    calls: &["rm_buffs_player_health_armor_mods_set_next", "player_calc_rot_regen"],
    strings: &[],
    run: RuleRun::Acts(rm_buffs_player_health_armor_mods_set),
};

fn rm_buffs_player_health_armor_mods_set(env: &mut RuleEnv, _: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    const EFFECTIVE: usize = 0;
    const HEALTH: usize = 1;
    const PAUSEREGEN: usize = 2;
    const PAUSEROTHEALTH: usize = 3;
    const EVENT_DAMAGE: usize = 4;
    const ORIGIN: usize = 5;
    const ARMORVALUE: usize = 6;
    const PAUSEROTARMOR: usize = 7;
    const G_SELF: usize = 0;
    const G_TIME: usize = 1;
    const G_FRAMETIME: usize = 2;
    const G_ROT_REGEN: usize = 3;
    const G_HEALTH_LIMIT: usize = 4;
    const G_LIMIT_MOD: usize = 5;
    const G_GUARD_HEALTH: usize = 6;
    const G_MAX_MOD: usize = 7;
    const G_REGEN_MOD: usize = 8;
    const G_ROT_MOD: usize = 9;
    const G_GUARD_ARMOR_REGEN: usize = 10;
    const G_HEALTH_REGENLINEAR: usize = 11;
    const G_HEALTH_ROT: usize = 12;
    const G_HEALTH_ROTLINEAR: usize = 13;
    const G_DEATH_ROT: usize = 14;
    const G_ARMOR_LIMIT: usize = 15;
    const G_ARMOR_ROTSTABLE: usize = 16;
    const G_GUARD_ARMOR: usize = 17;
    const G_ARMOR_REGENLINEAR: usize = 18;
    const G_ARMOR_ROT: usize = 19;
    const G_ARMOR_ROTLINEAR: usize = 20;
    const F_NEXT: usize = 0;
    const F_ROT_REGEN: usize = 1;
    env.call(F_NEXT, &[])?;
    let me = env.global(G_SELF);
    if !has(env, me, EFFECTIVE, GUARD)? {
        return Ok(Some([env.vm.globals[0]; 3]));
    }
    env.set_global_float(G_ROT_REGEN, 0.0);
    let g = |env: &RuleEnv, k: usize| env.global_float(k);
    let after = |env: &RuleEnv, e: u32, k: usize| -> anyhow::Result<f32> { Ok(if env.global_float(G_TIME) > env.field_float(e, k)? { 1.0 } else { 0.0 }) };
    let limith = g(env, G_HEALTH_LIMIT) * g(env, G_LIMIT_MOD);
    let maxh = g(env, G_GUARD_HEALTH) * g(env, G_MAX_MOD);
    let minh = g(env, G_GUARD_HEALTH) * g(env, G_MAX_MOD);
    let regen = g(env, G_REGEN_MOD) * g(env, G_FRAMETIME) * after(env, me, PAUSEREGEN)?;
    let rot = g(env, G_ROT_MOD) * g(env, G_FRAMETIME) * after(env, me, PAUSEROTHEALTH)?;
    let health = env.call(
        F_ROT_REGEN,
        &[
            [env.field(me, HEALTH)?, 0, 0],
            arg(minh),
            [env.global(G_GUARD_ARMOR_REGEN), 0, 0],
            [env.global(G_HEALTH_REGENLINEAR), 0, 0],
            arg(regen),
            arg(maxh),
            [env.global(G_HEALTH_ROT), 0, 0],
            [env.global(G_HEALTH_ROTLINEAR), 0, 0],
            arg(rot),
            arg(limith),
        ],
    )?;
    env.set_field(me, HEALTH, health[0])?;
    let me = env.global(G_SELF);
    if env.field_float(me, HEALTH)? < 1.0 {
        let hurt = env.field(me, EVENT_DAMAGE)?;
        let origin = env.field_vec(me, ORIGIN)?;
        env.call_function(hurt as usize, &[ent(me), ent(me), arg(1.0), [env.global(G_DEATH_ROT), 0, 0], vec3(origin), vec3([0.0; 3])])?;
    }
    let me = env.global(G_SELF);
    let limita = g(env, G_ARMOR_LIMIT) * g(env, G_LIMIT_MOD);
    let regen = g(env, G_REGEN_MOD) * g(env, G_FRAMETIME) * after(env, me, PAUSEREGEN)?;
    let most = max(&[g(env, G_ARMOR_ROTSTABLE), g(env, G_GUARD_ARMOR)]);
    let rot = g(env, G_ROT_MOD) * g(env, G_FRAMETIME) * after(env, me, PAUSEROTARMOR)?;
    let armor = env.call(
        F_ROT_REGEN,
        &[
            [env.field(me, ARMORVALUE)?, 0, 0],
            [env.global(G_GUARD_ARMOR), 0, 0],
            [env.global(G_GUARD_ARMOR_REGEN), 0, 0],
            [env.global(G_ARMOR_REGENLINEAR), 0, 0],
            arg(regen),
            arg(most),
            [env.global(G_ARMOR_ROT), 0, 0],
            [env.global(G_ARMOR_ROTLINEAR), 0, 0],
            arg(rot),
            arg(limita),
        ],
    )?;
    env.set_field(me, ARMORVALUE, armor[0])?;
    Ok(Some([env.vm.globals[0]; 3]))
}

/// `float(entity e) rm_buffs_endurance_dot_get_filter`: `e` is the
/// damage over time of `other` on `self` (`buff_endur_dot`).
pub(super) const RM_BUFFS_ENDURANCE_DOT_GET_FILTER: Rule = Rule {
    function: "rm_buffs_endurance_dot_get_filter",
    cvar: "sv_rust_buffs_mods",
    code: 0x9ff6e5d306da5cc1,
    parms: &[1],
    returns: 1,
    fields: &["owner", "enemy", "classname"],
    globals: &["self", "other"],
    calls: &[],
    strings: &["buff_endur_dot"],
    run: RuleRun::Acts(|env, args| {
        let e = args[0][0];
        let mine = env.field(e, 0)? == env.global(1) && env.field(e, 1)? == env.global(0);
        let named = env.vm.string(env.field(e, 2)? as i32) == env.vm.string(env.string(0)[0] as i32);
        Ok(float(if mine && named { 1.0 } else { 0.0 }))
    }),
};

/// `void(void) rm_buffs_endurance_dot_think`: each second, an Endurance
/// damage over time (`self`) hurts its target (`enemy`) its pool's share
/// of a tick, at most what the target still owes; it goes once its
/// target is dead, nothing is left or its ticks are spent.
pub(super) const RM_BUFFS_ENDURANCE_DOT_THINK: Rule = Rule {
    function: "rm_buffs_endurance_dot_think",
    cvar: "sv_rust_buffs_mods",
    code: 0xf510c96ce5897d88,
    parms: &[],
    returns: 0,
    fields: &["buff_endur_ticks", "enemy", "deadflag", "buff_endur_dmgpool", "owner", "origin", "nextthink"],
    globals: &["self", "time", "DEATH_RM_ENDURANCE"],
    calls: &["remove", "damage"],
    strings: &[],
    run: RuleRun::Acts(rm_buffs_endurance_dot_think),
};

fn rm_buffs_endurance_dot_think(env: &mut RuleEnv, _: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    const TICKS: usize = 0;
    const ENEMY: usize = 1;
    const DEADFLAG: usize = 2;
    const POOL: usize = 3;
    const OWNER: usize = 4;
    const ORIGIN: usize = 5;
    const NEXTTHINK: usize = 6;
    const G_SELF: usize = 0;
    const G_TIME: usize = 1;
    const G_DEATH: usize = 2;
    const F_REMOVE: usize = 0;
    const F_DAMAGE: usize = 1;
    let done = |env: &mut RuleEnv| -> anyhow::Result<Option<[u32; 3]>> {
        env.call(F_REMOVE, &[ent(env.global(G_SELF))])?;
        Ok(Some([env.vm.globals[0]; 3]))
    };
    let me = env.global(G_SELF);
    let targ = env.field(me, ENEMY)?;
    if env.field_true(targ, DEADFLAG)? {
        return done(env);
    }
    let share = super::qdiv(env.field_float(me, POOL)?, env.field_float(me, TICKS)?);
    let hurt = min(&[share, env.field_float(targ, POOL)?]);
    if hurt <= 0.0 {
        return done(env);
    }
    let (owner, origin) = (env.field(me, OWNER)?, env.field_vec(targ, ORIGIN)?);
    env.call(F_DAMAGE, &[ent(targ), ent(me), ent(owner), arg(hurt), [env.global(G_DEATH), 0, 0], vec3(origin), vec3([0.0; 3])])?;
    env.set_field_float(targ, POOL, env.field_float(targ, POOL)? - hurt)?;
    let me = env.global(G_SELF);
    env.set_field_float(me, POOL, env.field_float(me, POOL)? - hurt)?;
    env.set_field_float(me, TICKS, env.field_float(me, TICKS)? - 1.0)?;
    if !Vm::truth(env.field(me, TICKS)?) {
        return done(env);
    }
    env.set_field_float(me, NEXTTHINK, env.global_float(G_TIME) + 1.0)?;
    Ok(Some([env.vm.globals[0]; 3]))
}

/// `entity(entity targ, entity attacker) rm_buffs_endurance_dot_get`:
/// the damage over time of `attacker` on `targ` (`rm_findfilter`), else
/// a new one, thinking in a second. Returns it.
pub(super) const RM_BUFFS_ENDURANCE_DOT_GET: Rule = Rule {
    function: "rm_buffs_endurance_dot_get",
    cvar: "sv_rust_buffs_mods",
    code: 0xb989879d8a7cc81c,
    parms: &[1, 1],
    returns: 1,
    fields: &["classname", "owner", "enemy", "reset", "think", "nextthink"],
    globals: &["self", "other", "time"],
    calls: &["rm_findfilter", "rm_buffs_endurance_dot_get_filter", "spawn", "stdproc_remove", "rm_buffs_endurance_dot_think"],
    strings: &["buff_endur_dot"],
    run: RuleRun::Acts(rm_buffs_endurance_dot_get),
};

fn rm_buffs_endurance_dot_get(env: &mut RuleEnv, args: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    const CLASSNAME: usize = 0;
    const OWNER: usize = 1;
    const ENEMY: usize = 2;
    const RESET: usize = 3;
    const THINK: usize = 4;
    const NEXTTHINK: usize = 5;
    const G_SELF: usize = 0;
    const G_OTHER: usize = 1;
    const G_TIME: usize = 2;
    const F_FINDFILTER: usize = 0;
    const F_FILTER: usize = 1;
    const F_SPAWN: usize = 2;
    const F_STDPROC_REMOVE: usize = 3;
    const F_THINK: usize = 4;
    let (targ, attacker) = (args[0][0], args[1][0]);
    let (oldself, oldother) = (env.global(G_SELF), env.global(G_OTHER));
    env.set_global(G_SELF, targ);
    env.set_global(G_OTHER, attacker);
    let filter = env.function(F_FILTER);
    let found = env.call(F_FINDFILTER, &[ent(0), [filter, 0, 0]]);
    env.set_global(G_SELF, oldself);
    env.set_global(G_OTHER, oldother);
    let dot = found?[0];
    if Vm::truth(dot) {
        return Ok(Some([dot, 0, 0]));
    }
    let e = env.call(F_SPAWN, &[])?[0];
    env.set_field(e, CLASSNAME, env.string(0)[0])?;
    env.set_field(e, OWNER, attacker)?;
    env.set_field(e, ENEMY, targ)?;
    env.set_field(e, RESET, env.function(F_STDPROC_REMOVE))?;
    env.set_field(e, THINK, env.function(F_THINK))?;
    env.set_field_float(e, NEXTTHINK, env.global_float(G_TIME) + 1.0)?;
    Ok(Some([e, 0, 0]))
}

/// `entity(entity targ, entity attacker, float ticks, float damage)
/// rm_buffs_endurance_dot_apply`: `damage` more owed by `targ` to the
/// damage over time of `attacker` on it, over `ticks` seconds. Returns
/// that damage over time.
pub(super) const RM_BUFFS_ENDURANCE_DOT_APPLY: Rule = Rule {
    function: "rm_buffs_endurance_dot_apply",
    cvar: "sv_rust_buffs_mods",
    code: 0x453112ec979f1c9b,
    parms: &[1, 1, 1, 1],
    returns: 1,
    fields: &["buff_endur_dmgpool", "buff_endur_ticks"],
    globals: &[],
    calls: &["rm_buffs_endurance_dot_get"],
    strings: &[],
    run: RuleRun::Acts(|env, args| {
        let (targ, damage) = (args[0][0], f(args[3]));
        env.set_field_float(targ, 0, env.field_float(targ, 0)? + damage)?;
        let dot = env.call(0, &[args[0], args[1]])?[0];
        env.set_field_float(dot, 0, env.field_float(dot, 0)? + damage)?;
        env.set_field(dot, 1, args[2][0])?;
        Ok(Some([dot, 0, 0]))
    }),
};

/// `void(entity targ, entity attacker, float damage, float deathtype)
/// rm_buffs_wrath_damage`: a Wrath attacker's nadget regenerates from the
/// damage it deals (`g_buffs_wrath_hgregen_fromdamage` per point, up to
/// its storage limit), in the primary context and, when `self` has a
/// secondary nadget (`hg_type2`), in that one too.
///
/// Compatibility: the factor is tested as the QuakeC does, on its bits
/// (a `-0` factor counts as set).
pub(super) const RM_BUFFS_WRATH_DAMAGE: Rule = Rule {
    function: "rm_buffs_wrath_damage",
    cvar: "sv_rust_buffs_mods",
    code: 0xd54f474086ad0608,
    parms: &[1, 1, 1, 1],
    returns: 0,
    fields: &["effective_buffs", "hg_type2"],
    globals: &["g_buffs_wrath_hgregen_fromdamage", "self"],
    calls: &["nadget_SetContext", "nadget_StorageLimit", "nadget_AdvanceRegen"],
    strings: &[],
    run: RuleRun::Acts(|env, args| {
        let (attacker, damage) = (args[1][0], f(args[2]));
        let wrath = if has(env, attacker, 0, WRATH)? { 1.0 } else { 0.0 } * env.global_float(0);
        if !Vm::truth(wrath.to_bits()) {
            return Ok(Some([env.vm.globals[0]; 3]));
        }
        let regen = |env: &mut RuleEnv, secondary: f32| -> anyhow::Result<()> {
            env.call(0, &[arg(secondary)])?;
            let limit = env.call(1, &[ent(attacker)])?;
            env.call(2, &[ent(attacker), arg(damage * wrath), limit])?;
            Ok(())
        };
        regen(env, 0.0)?;
        if env.field_true(env.global(1), 1)? {
            regen(env, 1.0)?;
        }
        Ok(Some([env.vm.globals[0]; 3]))
    }),
};
