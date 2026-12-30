//! The default hooks of `plugin_*` var functions (`server/plugin.qc` and
//! the files that declare them): what runs when no mode or mutator chains
//! in. Each does nothing, returns one of its parameters, or returns a
//! constant; called on every player and weapon frame, they are among the
//! QuakeC's most frequent calls. A mode that hooks one replaces the
//! function the var global points at, so these then stop running.
//! Switched together by `sv_rust_plugin_defaults`. The two bot hooks
//! (`plugin_chain_bot_aim`, `plugin_havocbot_role_goalrating_items_mod`)
//! stay in the QuakeC with the bots.

use super::float;
use crate::vm::{Rule, RuleEnv, RuleRun};

/// What every hook shares: its switch, and no fields, globals, calls or
/// strings.
const BASE: Rule = Rule {
    function: "",
    cvar: "sv_rust_plugin_defaults",
    code: 0,
    parms: &[],
    returns: 0,
    fields: &[],
    globals: &[],
    calls: &[],
    strings: &[],
    run: RuleRun::Acts(void),
};

/// A void hook: nothing done (a void rule returns `OFS_NULL`'s words, as
/// the VM's `DONE`).
fn void(env: &mut RuleEnv, _: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    Ok(Some([env.vm.globals[0]; 3]))
}

/// A hook returning its parameter `N` (a float, entity or string).
fn param<const N: usize>(_: &mut RuleEnv, a: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    Ok(Some([a[N][0], 0, 0]))
}

/// A hook returning 0 (`FALSE`).
fn zero(_: &mut RuleEnv, _: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    Ok(float(0.0))
}

/// A hook returning 1 (`TRUE`, or a factor unchanged).
fn one(_: &mut RuleEnv, _: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    Ok(float(1.0))
}

/// `float(entity plr, entity viewer, float palpha) plugin_chain_player_alpha_mod` (`server/plugin.qh`), with no mode hooked: returns its parameter 3 unchanged.
pub(super) const PLUGIN_CHAIN_PLAYER_ALPHA_MOD: Rule = Rule {
    function: "plugin_chain_player_alpha_mod",
    code: 0x5cf440938becc662,
    parms: &[1, 1, 1],
    returns: 1,
    run: RuleRun::Acts(param::<2>),
    ..BASE
};

/// `entity(entity pl) plugin_chain_player_entity` (`server/plugin.qh`), with no mode hooked: returns its parameter 1 unchanged.
pub(super) const PLUGIN_CHAIN_PLAYER_ENTITY: Rule = Rule {
    function: "plugin_chain_player_entity",
    code: 0x677d5903c01c5330,
    parms: &[1],
    returns: 1,
    run: RuleRun::Acts(param::<0>),
    ..BASE
};

/// `float() plugin_chain_physics_max_speed_mod` (`server/plugin.qh`), with no mode hooked: returns 1.
pub(super) const PLUGIN_CHAIN_PHYSICS_MAX_SPEED_MOD: Rule = Rule {
    function: "plugin_chain_physics_max_speed_mod",
    code: 0x7896c658de033b27,
    parms: &[],
    returns: 1,
    run: RuleRun::Acts(one),
    ..BASE
};

/// `void(void) plugin_chain_player_think` (`server/plugin.qh`), with no mode hooked: does nothing.
pub(super) const PLUGIN_CHAIN_PLAYER_THINK: Rule = Rule {
    function: "plugin_chain_player_think",
    code: 0x9e78edd730ae4354,
    parms: &[],
    returns: 0,
    run: RuleRun::Acts(void),
    ..BASE
};

/// `void() plugin_physics_frame_begin_hook` (`server/plugin.qh`), with no mode hooked: does nothing.
pub(super) const PLUGIN_PHYSICS_FRAME_BEGIN_HOOK: Rule = Rule {
    function: "plugin_physics_frame_begin_hook",
    code: 0x9e78edd730ae4354,
    parms: &[],
    returns: 0,
    run: RuleRun::Acts(void),
    ..BASE
};

/// `void() plugin_chain_player_effects` (`server/plugin.qh`), with no mode hooked: does nothing.
pub(super) const PLUGIN_CHAIN_PLAYER_EFFECTS: Rule = Rule {
    function: "plugin_chain_player_effects",
    code: 0x9e78edd730ae4354,
    parms: &[],
    returns: 0,
    run: RuleRun::Acts(void),
    ..BASE
};

/// `float(float c) plugin_chain_player_colors_mod` (`server/plugin.qh`), with no mode hooked: returns its parameter 1 unchanged.
pub(super) const PLUGIN_CHAIN_PLAYER_COLORS_MOD: Rule = Rule {
    function: "plugin_chain_player_colors_mod",
    code: 0x677d5903c01c5330,
    parms: &[1],
    returns: 1,
    run: RuleRun::Acts(param::<0>),
    ..BASE
};

/// `void() plugin_chain_player_health_armor_mods_set` (`server/plugin.qh`), with no mode hooked: does nothing.
pub(super) const PLUGIN_CHAIN_PLAYER_HEALTH_ARMOR_MODS_SET: Rule = Rule {
    function: "plugin_chain_player_health_armor_mods_set",
    code: 0x9e78edd730ae4354,
    parms: &[],
    returns: 0,
    run: RuleRun::Acts(void),
    ..BASE
};

/// `float() plugin_chain_weapon_frame_handle` (`server/plugin.qh`), with no mode hooked: returns 0.
pub(super) const PLUGIN_CHAIN_WEAPON_FRAME_HANDLE: Rule = Rule {
    function: "plugin_chain_weapon_frame_handle",
    code: 0xb321b820ff349d24,
    parms: &[],
    returns: 1,
    run: RuleRun::Acts(zero),
    ..BASE
};

/// `float(float f) plugin_chain_weapon_frame_switch_mod` (`server/plugin.qh`), with no mode hooked: returns its parameter 1 unchanged.
pub(super) const PLUGIN_CHAIN_WEAPON_FRAME_SWITCH_MOD: Rule = Rule {
    function: "plugin_chain_weapon_frame_switch_mod",
    code: 0x677d5903c01c5330,
    parms: &[1],
    returns: 1,
    run: RuleRun::Acts(param::<0>),
    ..BASE
};

/// `float() plugin_physics_player_allowed_to_move` (`server/plugin.qh`), with no mode hooked: returns 1.
pub(super) const PLUGIN_PHYSICS_PLAYER_ALLOWED_TO_MOVE: Rule = Rule {
    function: "plugin_physics_player_allowed_to_move",
    code: 0x7896c658de033b27,
    parms: &[],
    returns: 1,
    run: RuleRun::Acts(one),
    ..BASE
};

/// `float(entity plr) plugin_player_is_carrier` (`server/plugin.qh`), with no mode hooked: returns 0.
pub(super) const PLUGIN_PLAYER_IS_CARRIER: Rule = Rule {
    function: "plugin_player_is_carrier",
    code: 0x726001cf6efcafa2,
    parms: &[1],
    returns: 1,
    run: RuleRun::Acts(zero),
    ..BASE
};

/// `float(float secondary, float attacktime) plugin_chain_WeaponPrepareAttack` (`server/plugin.qh`), with no mode hooked: returns 1.
pub(super) const PLUGIN_CHAIN_WEAPONPREPAREATTACK: Rule = Rule {
    function: "plugin_chain_WeaponPrepareAttack",
    code: 0x59e4cb8ac29312e7,
    parms: &[1, 1],
    returns: 1,
    run: RuleRun::Acts(one),
    ..BASE
};

/// `float(entity e, entity who) plugin_chain_trace_walk_skip_entity` (`server/plugin.qh`), with no mode hooked: returns 0.
pub(super) const PLUGIN_CHAIN_TRACE_WALK_SKIP_ENTITY: Rule = Rule {
    function: "plugin_chain_trace_walk_skip_entity",
    code: 0x157f100357348be4,
    parms: &[1, 1],
    returns: 1,
    run: RuleRun::Acts(zero),
    ..BASE
};

/// `float() plugin_chain_weapon_rate_factor` (`server/plugin.qh`), with no mode hooked: returns 1.
pub(super) const PLUGIN_CHAIN_WEAPON_RATE_FACTOR: Rule = Rule {
    function: "plugin_chain_weapon_rate_factor",
    code: 0x7896c658de033b27,
    parms: &[],
    returns: 1,
    run: RuleRun::Acts(one),
    ..BASE
};

/// `float(float tempo) plugin_chain_slowmo_update_mod` (`server/plugin.qh`), with no mode hooked: returns its parameter 1 unchanged.
pub(super) const PLUGIN_CHAIN_SLOWMO_UPDATE_MOD: Rule = Rule {
    function: "plugin_chain_slowmo_update_mod",
    code: 0x677d5903c01c5330,
    parms: &[1],
    returns: 1,
    run: RuleRun::Acts(param::<0>),
    ..BASE
};

/// `void() plugin_chain_world_frame_start` (`server/plugin.qh`), with no mode hooked: does nothing.
pub(super) const PLUGIN_CHAIN_WORLD_FRAME_START: Rule = Rule {
    function: "plugin_chain_world_frame_start",
    code: 0x9e78edd730ae4354,
    parms: &[],
    returns: 0,
    run: RuleRun::Acts(void),
    ..BASE
};

/// `float(float fr) plugin_chain_weapon_animation_is_melee` (`server/plugin.qh`), with no mode hooked: returns 0.
pub(super) const PLUGIN_CHAIN_WEAPON_ANIMATION_IS_MELEE: Rule = Rule {
    function: "plugin_chain_weapon_animation_is_melee",
    code: 0x726001cf6efcafa2,
    parms: &[1],
    returns: 1,
    run: RuleRun::Acts(zero),
    ..BASE
};

/// `float(entity e, vector v, string snd) plugin_chain_weapon_setup_shotdir_hanlde` (`server/plugin.qh`), with no mode hooked: returns 0.
pub(super) const PLUGIN_CHAIN_WEAPON_SETUP_SHOTDIR_HANLDE: Rule = Rule {
    function: "plugin_chain_weapon_setup_shotdir_hanlde",
    code: 0xb8449539492eb9dc,
    parms: &[1, 3, 1],
    returns: 1,
    run: RuleRun::Acts(zero),
    ..BASE
};

/// `void(entity targ, entity attacker, float damage, vector force) plugin_chain_damage_force_done` (`server/plugin.qh`), with no mode hooked: does nothing.
pub(super) const PLUGIN_CHAIN_DAMAGE_FORCE_DONE: Rule = Rule {
    function: "plugin_chain_damage_force_done",
    code: 0x9678b35bbf3df0be,
    parms: &[1, 1, 1, 3],
    returns: 0,
    run: RuleRun::Acts(void),
    ..BASE
};

/// `void(entity targ, entity attacker, float deathtype) plugin_chain_damage_mods_set` (`server/plugin.qh`), with no mode hooked: does nothing.
pub(super) const PLUGIN_CHAIN_DAMAGE_MODS_SET: Rule = Rule {
    function: "plugin_chain_damage_mods_set",
    code: 0x2c0ad65e2d3e656a,
    parms: &[1, 1, 1],
    returns: 0,
    run: RuleRun::Acts(void),
    ..BASE
};

/// `float(entity plr) plugin_team_ignored_for` (`server/plugin.qh`), with no mode hooked: returns 0.
pub(super) const PLUGIN_TEAM_IGNORED_FOR: Rule = Rule {
    function: "plugin_team_ignored_for",
    code: 0x726001cf6efcafa2,
    parms: &[1],
    returns: 1,
    run: RuleRun::Acts(zero),
    ..BASE
};

/// `float() plugin_chain_ArmorBlockPercentMod` (`server/plugin.qh`), with no mode hooked: returns 1.
pub(super) const PLUGIN_CHAIN_ARMORBLOCKPERCENTMOD: Rule = Rule {
    function: "plugin_chain_ArmorBlockPercentMod",
    code: 0x7896c658de033b27,
    parms: &[],
    returns: 1,
    run: RuleRun::Acts(one),
    ..BASE
};

/// `float(entity inflictor, entity attacker, float damage, float deathtype, vector hitloc, vector force) plugin_chain_player_damage_handle` (`server/plugin.qh`), with no mode hooked: returns 0.
pub(super) const PLUGIN_CHAIN_PLAYER_DAMAGE_HANDLE: Rule = Rule {
    function: "plugin_chain_player_damage_handle",
    code: 0x43b58eca735c1e24,
    parms: &[1, 1, 1, 1, 3, 3],
    returns: 1,
    run: RuleRun::Acts(zero),
    ..BASE
};

/// `float(entity plr, float wep) plugin_chain_player_can_fire` (`server/plugin.qh`), with no mode hooked: returns 1.
pub(super) const PLUGIN_CHAIN_PLAYER_CAN_FIRE: Rule = Rule {
    function: "plugin_chain_player_can_fire",
    code: 0x59e4cb8ac29312e7,
    parms: &[1, 1],
    returns: 1,
    run: RuleRun::Acts(one),
    ..BASE
};

/// `float(entity spot) plugin_spawn_score_good` (`server/plugin.qh`), with no mode hooked: returns 1.
pub(super) const PLUGIN_SPAWN_SCORE_GOOD: Rule = Rule {
    function: "plugin_spawn_score_good",
    code: 0xc3bf27245373a0b9,
    parms: &[1],
    returns: 1,
    run: RuleRun::Acts(one),
    ..BASE
};

/// `float() plugin_chain_projectile_touch_handle` (`server/plugin.qh`), with no mode hooked: returns 0.
pub(super) const PLUGIN_CHAIN_PROJECTILE_TOUCH_HANDLE: Rule = Rule {
    function: "plugin_chain_projectile_touch_handle",
    code: 0xb321b820ff349d24,
    parms: &[],
    returns: 1,
    run: RuleRun::Acts(zero),
    ..BASE
};

/// `void(float killed) plugin_chain_player_clear` (`server/plugin.qh`), with no mode hooked: does nothing.
pub(super) const PLUGIN_CHAIN_PLAYER_CLEAR: Rule = Rule {
    function: "plugin_chain_player_clear",
    code: 0x62e0b0bd50678efe,
    parms: &[1],
    returns: 0,
    run: RuleRun::Acts(void),
    ..BASE
};

/// `float(float f) plugin_chain_weapon_clip_capacity_mod` (`server/plugin.qh`), with no mode hooked: returns its parameter 1 unchanged.
pub(super) const PLUGIN_CHAIN_WEAPON_CLIP_CAPACITY_MOD: Rule = Rule {
    function: "plugin_chain_weapon_clip_capacity_mod",
    code: 0x677d5903c01c5330,
    parms: &[1],
    returns: 1,
    run: RuleRun::Acts(param::<0>),
    ..BASE
};

/// `void(entity e) plugin_chain_teleport_origin_set` (`server/plugin.qh`), with no mode hooked: does nothing.
pub(super) const PLUGIN_CHAIN_TELEPORT_ORIGIN_SET: Rule = Rule {
    function: "plugin_chain_teleport_origin_set",
    code: 0x62e0b0bd50678efe,
    parms: &[1],
    returns: 0,
    run: RuleRun::Acts(void),
    ..BASE
};

/// `float() plugin_chain_player_death_weapon_throw_handle` (`server/plugin.qh`), with no mode hooked: returns 0.
pub(super) const PLUGIN_CHAIN_PLAYER_DEATH_WEAPON_THROW_HANDLE: Rule = Rule {
    function: "plugin_chain_player_death_weapon_throw_handle",
    code: 0xb321b820ff349d24,
    parms: &[],
    returns: 1,
    run: RuleRun::Acts(zero),
    ..BASE
};

/// `float(void) plugin_chain_player_equip_handle` (`server/plugin.qh`), with no mode hooked: returns 0.
pub(super) const PLUGIN_CHAIN_PLAYER_EQUIP_HANDLE: Rule = Rule {
    function: "plugin_chain_player_equip_handle",
    code: 0xb321b820ff349d24,
    parms: &[],
    returns: 1,
    run: RuleRun::Acts(zero),
    ..BASE
};

/// `void(entity spot) plugin_chain_player_spawn` (`server/plugin.qh`), with no mode hooked: does nothing.
pub(super) const PLUGIN_CHAIN_PLAYER_SPAWN: Rule = Rule {
    function: "plugin_chain_player_spawn",
    code: 0x62e0b0bd50678efe,
    parms: &[1],
    returns: 0,
    run: RuleRun::Acts(void),
    ..BASE
};

/// `float(entity attacker, entity targ, float f) plugin_chain_score_give_frag_mod` (`server/plugin.qh`), with no mode hooked: returns its parameter 3 unchanged.
pub(super) const PLUGIN_CHAIN_SCORE_GIVE_FRAG_MOD: Rule = Rule {
    function: "plugin_chain_score_give_frag_mod",
    code: 0x5cf440938becc662,
    parms: &[1, 1, 1],
    returns: 1,
    run: RuleRun::Acts(param::<2>),
    ..BASE
};

/// `float(entity attacker, entity inflictor, float deathtype) plugin_player_death_handle` (`server/plugin.qh`), with no mode hooked: returns 0.
pub(super) const PLUGIN_PLAYER_DEATH_HANDLE: Rule = Rule {
    function: "plugin_player_death_handle",
    code: 0x29b40c6132b1b12e,
    parms: &[1, 1, 1],
    returns: 1,
    run: RuleRun::Acts(zero),
    ..BASE
};

/// `string(string l) plugin_chain_player_body_model_list_allowed_mod` (`server/plugin.qh`), with no mode hooked: returns its parameter 1 unchanged.
pub(super) const PLUGIN_CHAIN_PLAYER_BODY_MODEL_LIST_ALLOWED_MOD: Rule = Rule {
    function: "plugin_chain_player_body_model_list_allowed_mod",
    code: 0x677d5903c01c5330,
    parms: &[1],
    returns: 1,
    run: RuleRun::Acts(param::<0>),
    ..BASE
};

/// `float(float dropped) plugin_chain_weapon_throw_allowed` (`server/plugin.qh`), with no mode hooked: returns 1.
pub(super) const PLUGIN_CHAIN_WEAPON_THROW_ALLOWED: Rule = Rule {
    function: "plugin_chain_weapon_throw_allowed",
    code: 0xc3bf27245373a0b9,
    parms: &[1],
    returns: 1,
    run: RuleRun::Acts(one),
    ..BASE
};

/// `float() plugin_chain_JumpVelocityMod` (`server/plugin.qh`), with no mode hooked: returns 1.
pub(super) const PLUGIN_CHAIN_JUMPVELOCITYMOD: Rule = Rule {
    function: "plugin_chain_JumpVelocityMod",
    code: 0x7896c658de033b27,
    parms: &[],
    returns: 1,
    run: RuleRun::Acts(one),
    ..BASE
};

/// `float(entity to, float f) plugin_chain_item_give_factor` (`server/plugin.qh`), with no mode hooked: returns its parameter 2 unchanged.
pub(super) const PLUGIN_CHAIN_ITEM_GIVE_FACTOR: Rule = Rule {
    function: "plugin_chain_item_give_factor",
    code: 0x264aed64e4595cd1,
    parms: &[1, 1],
    returns: 1,
    run: RuleRun::Acts(param::<1>),
    ..BASE
};

/// `float(entity item, entity player) plugin_chain_item_give_to_handle` (`server/plugin.qh`), with no mode hooked: returns 0.
pub(super) const PLUGIN_CHAIN_ITEM_GIVE_TO_HANDLE: Rule = Rule {
    function: "plugin_chain_item_give_to_handle",
    code: 0x157f100357348be4,
    parms: &[1, 1],
    returns: 1,
    run: RuleRun::Acts(zero),
    ..BASE
};

/// `void(entity source, string msg) plugin_chain_PublicPlayerChat` (`server/plugin.qh`), with no mode hooked: does nothing.
pub(super) const PLUGIN_CHAIN_PUBLICPLAYERCHAT: Rule = Rule {
    function: "plugin_chain_PublicPlayerChat",
    code: 0x44a413d5826d1d14,
    parms: &[1, 1],
    returns: 0,
    run: RuleRun::Acts(void),
    ..BASE
};

/// `float(float wpn) plugin_chain_WeaponSpawnHandle` (`server/plugin.qh`), with no mode hooked: returns 0.
pub(super) const PLUGIN_CHAIN_WEAPONSPAWNHANDLE: Rule = Rule {
    function: "plugin_chain_WeaponSpawnHandle",
    code: 0x726001cf6efcafa2,
    parms: &[1],
    returns: 1,
    run: RuleRun::Acts(zero),
    ..BASE
};
