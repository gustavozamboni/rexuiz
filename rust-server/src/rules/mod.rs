//! The game's rules done in Rust: QuakeC functions of Rexuiz's
//! `progs.dat` that the VM runs as Rust code ([`crate::vm::Rule`]), their
//! arithmetic shared with the viewer through the `rexuiz-game` crate.
//! The program is unchanged: a `progs.dat` whose function is missing or
//! has other parameters keeps its QuakeC.
//!
//! Settings, read each frame:
//!
//! - `sv_rust_rules` (default 1): 0 runs every rule's QuakeC, 1 the Rust
//!   rules, 2 both, the QuakeC result used and any Rust result that
//!   differs logged (the first 5 per rule and map) and counted. Rules
//!   that change the game's state ([`RuleRun::Acts`]) cannot run twice:
//!   2 runs their QuakeC, and the lockstep test checks them
//!   (`rust_rules_keep_games_identical` in `server.rs`);
//! - one cvar per rule (default 1), 0 giving that rule alone back to
//!   QuakeC, in every mode: see [`RULES`].
//!
//! The console command `rust_rules` lists them with their counts.
//!
//! By area, each rule's declaration beside its code: `health` (health
//! and armour over time, healing), `damage` (hits, splash, players' and
//! corpses' damage, teams), `buffs` (RocketMinsta's buffs on damage) and
//! `score` (the scoreboard's order), `weapons` (the weapons' lookups and
//! frame), `items` (pickups), `bots` (their aim), `player` (its
//! visibility and the end of its frame), `physics` (its moves) and
//! `frame` (the hooks around a move, the triggers it meets).

mod anim;
mod common;
mod antilag;
mod arrays;
mod body;
mod effects;
mod sound;
mod bots;
mod buffmods;
mod buffgive;
mod buffnames;
mod buffpickup;
mod buffthink;
mod buffs;
mod damage;
mod frame;
mod health;
mod helpers;
mod door;
mod doorrot;
mod doorsecret;
mod entity;
mod init;
mod jumppad;
mod marker;
mod random;
mod mover;
mod moverspawn;
mod setup;
mod train;
mod triggerspawn;
mod itemspawn;
mod items;
mod physics;
mod player;
mod powerup;
mod score;
mod spawnpoint;
mod client;
mod clientcvars;
mod cmd;
mod vote;
mod mapinfo;
mod maplist;
mod mapvote;
mod send;
mod hook;
mod hudmsg;
mod rmfx;
mod portal;
mod warpzone;
mod anglestransform;
mod dlc;
mod funcents;
mod misc;
mod porto;
mod func;
mod matchflow;
mod plugin;
mod physnet;
mod pickup;
mod print;
mod team;
mod trigger;
mod weapons;
mod weaponspawn;
mod worldprecache;
mod world;

use crate::console::Cvars;
use crate::vm::{Rule, RuleMode, RuleRun, Vm};
#[cfg(test)]
use crate::progs::{OFS_PARM0, OFS_RETURN};

/// The rules, by QuakeC function.
pub static RULES: &[Rule] = &[
    health::PLAYER_CALC_ROT_REGEN,
    damage::TEAM_IS_DIFFERENT_TEAMS,
    buffnames::RM_BUFFS_TYPE_TO_NAME,
    buffnames::RM_BUFFS_NAME_TO_TYPE,
    buffnames::RM_BUFFS_TYPE_TO_FULL_NAME,
    buffnames::RM_BUFFS_NAME_TO_FULL_NAME,
    buffnames::RM_BUFFS_TYPE_TO_COLOR,
    buffnames::RM_BUFFS_TYPE_TO_INDEX,
    buffnames::RM_BUFFS_PARSE_LIST,
    buffnames::RM_BUFFS_TYPE_TO_LIST,
    buffnames::RM_BUFFS_TYPE_TO_EXPANDED_NAME,
    buffthink::RM_BUFFS_PLAYER_THINK,
    buffthink::RM_BUFFS_PLAYER_CLEAR,
    buffthink::RM_BUFFS_GIVE,
    buffthink::BUFFS_MODEL_SEND,
    buffthink::BUFFS_MODEL_UPDATE,
    buffthink::BUFFS_MODEL_OVERHEAD_CUSTOMIZE,
    buffthink::BUFFS_TEAM_WAYPOINT_VISIBLE_FOR_PLAYER,
    buffthink::BUFFS_SET_TEAM_WAYPOINT,
    buffthink::BUFFS_REMOVE_TEAM_WAYPOINT,
    buffthink::BUFFS_APPLY_VAMPIRE,
    buffthink::BUFFS_APPLY_CONDUIT,
    buffmods::RM_BUFFS_PLAYER_ALPHA_MOD,
    buffmods::RM_BUFFS_WEAPON_PREPARE_ATTACK,
    buffmods::RM_BUFFS_CAPTURING,
    buffmods::RM_BUFFS_PLAYER_SPAWN,
    buffmods::RM_BUFFS_WEAPON_CLIP_CAPACITY_MOD,
    buffmods::RM_BUFFS_WEAPON_RATE_FACTOR,
    buffmods::RM_BUFFS_PHYSICS_MAX_SPEED_MOD,
    buffmods::RM_BUFFS_ITEM_GIVE_FACTOR,
    buffmods::RM_BUFFS_NADGET_POWER,
    buffmods::RM_BUFFS_NADGET_COOLDOWN,
    buffmods::RM_BUFFS_NADGET_REGEN_DAMAGE_PAUSE,
    buffmods::RM_BUFFS_NADGET_BONUS_MULTIPLIER,
    buffmods::RM_BUFFS_NADGET_REGEN,
    buffmods::RM_BUFFS_PLAYER_HEALTH_ARMOR_MODS_SET,
    buffmods::RM_BUFFS_ENDURANCE_DOT_GET_FILTER,
    buffmods::RM_BUFFS_ENDURANCE_DOT_THINK,
    buffmods::RM_BUFFS_ENDURANCE_DOT_GET,
    buffmods::RM_BUFFS_ENDURANCE_DOT_APPLY,
    buffpickup::BUFFS_BUFF_PICKUP_PICKUP_ALLOWED,
    buffpickup::BUFFS_BUFF_PICKUP_WAYPOINT_VISIBLE_FOR_PLAYER,
    buffpickup::BUFFS_BUFF_PICKUP_SPAWN_WAYPOINT,
    buffpickup::RM_BUFFS_SET_COOLDOWN,
    buffpickup::RM_BUFFS_SET_INITIAL_COOLDOWN,
    buffpickup::BUFFS_BUFF_PICKUP_SET_REACTIVATE_COOLDOWN,
    buffpickup::BUFFS_BUFF_PICKUP_GET_SHORTEST_COOLDOWN,
    buffpickup::BUFFS_BUFF_PICKUP_THINK,
    buffpickup::BUFFS_BUFF_PICKUP_RESET_WAYPOINT,
    buffpickup::BUFFS_BUFF_PICKUP_RESET,
    buffpickup::BUFFS_BUFF_PICKUP_GIVE_TO,
    buffpickup::BUFFS_BUFF_PICKUP_TOUCH,
    buffpickup::BUFFS_BUFF_PICKUP_TEAM_SWAP,
    buffpickup::RM_BUFFS_PICKUP_REMOVE,
    buffmods::RM_BUFFS_WRATH_DAMAGE,
    buffgive::BUFFS_DESCRIPTION,
    buffgive::RM_BUFFS_NOTIFY,
    buffgive::TARGET_BUFFS_USE,
    buffs::RM_BUFFS_TENACITY_DAMAGE,
    hudmsg::RM_DAMAGE_INDICATOR,
    hudmsg::RM_DAMAGE_RECEIVED_INDICATOR,
    hudmsg::RM_BIGPRINT,
    hudmsg::RM_BIGPRINT_SPEC,
    hudmsg::RM_BIGPRINT_ALL,
    hudmsg::RM_BIGPRINT_ALL_PLAYER_SPEC,
    hudmsg::RM_HUD_FLASH,
    hudmsg::RM_HUD_FLASH_TEAMCOLOR,
    hudmsg::RM_HUD_FLASH_SPEC,
    hudmsg::RM_HUD_FLASH_TEAMCOLOR_SPEC,
    hudmsg::RM_HUD_FLASH_DEFAULT,
    hudmsg::RM_HUD_FLASH_DEFAULT_SPEC,
    hudmsg::RM_HUD_FLASH_TEAMCOLOR_DEFAULT,
    hudmsg::RM_HUD_FLASH_TEAMCOLOR_DEFAULT_SPEC,
    rmfx::RM_EFFECT_HEAL_EMITTER_SEND,
    rmfx::RM_EFFECT_HEAL_EMITTER_CUSTOMIZE,
    rmfx::RM_EFFECT_HEAL_EMITTER_THINK,
    rmfx::RM_EFFECT_HEAL_EMITTER,
    rmfx::RM_EFFECT_HEAL,
    rmfx::RM_RANDOMBIT,
    rmfx::RM_RANDOMBITS,
    health::PLAYER_REGEN,
    damage::DAMAGE,
    damage::PLAYER_DAMAGE,
    damage::DAMAGE_RADIUS,
    buffs::RM_BUFFS_IGNITE_DAMAGE,
    buffs::RM_BUFFS_ARC_DAMAGE,
    buffs::RM_BUFFS_VAMPIRE_DAMAGE,
    buffs::RM_BUFFS_ENDURANCE_DAMAGE,
    buffs::RM_BUFFS_CONDUIT_DAMAGE,
    buffs::RM_BUFFS_REAPER_FRAG,
    buffs::RM_BUFFS_MEDIC_DAMAGE,
    damage::PLAYER_CORPSE_DAMAGE,
    health::RM_HEAL,
    score::SCORE_COMPARE_PLAYERS,
    score::SCORE_COMPARE_TEAMS,
    score::SCORE_PLAYER_STRING,
    score::SCORE_TEAM_STRING,
    weapons::WEAPON_INFO,
    weapons::AKIMBO_OWNER,
    weapons::AKIMBO_GHOST_GET_IF_EXISTS,
    weapons::AKIMBO_WEAPON_HAVE,
    weapons::AKIMBO_ACTIVE,
    weapons::AKIMBO_WEAPON_RATE_FACTOR,
    weapons::AKIMBO_WEAPON_SETUP_SHOTDIR_HANLDE,
    weapons::WEAPON_MELEE_POSSIBLE,
    weapons::WEAPON_ACTION,
    weapons::WEAPON_FRAME,
    items::ITEM_POWERUP_GIVE_TO,
    items::ITEM_GIVE_TO,
    items::ITEM_TOUCH,
    bots::BOT_AIM_DIR,
    bots::BOT_AIM,
    bots::BOT_AIM_SHOULDATTACK,
    bots::HAVOCBOT_AIM,
    bots::HAVOCBOT_CHOOSEENEMY,
    player::PLAYER_ALPHA,
    player::PLAYER_POST_THINK,
    physics::PHYSICS_UPDATE_STATUS,
    physics::PHYSICS_UNSTUCK_TO,
    physics::PHYSICS_UNSTUCK,
    physics::PHYSICS_DODGING,
    physics::PHYSICS_ACCELERATE,
    physics::PHYSICS_AIR_ACCELERATE,
    physics::PHYSICS_AIRCONTROL,
    physics::PHYSICS_MOVE,
    physics::PHYSICS_PLAYER_TOUCH_WALL,
    physics::PHYSICS_PLAYER_JUMP,
    physics::PHYSICS_CHECK_WATER_JUMP,
    physics::PHYSICS_CHECK_LADDER_SURFACE,
    physics::PHYSICS_IMPACT,
    physics::PUSH_TOUCH,
    physics::MATH_BOXES_OVERLAP,
    physics::PHYSICS_IS_FLYING,
    physics::PHYSICS_ABILITIES_START,
    physics::PHYSICS_ABILITIES_END,
    player::PLAYER_INFO_THINK,
    player::CHAT_BUBBLE_THINK,
    player::FIRE_IS_BURNING,
    player::FIRE_APPLY_EFFECT,
    player::WEAPON_MELEE_PLAYER_THINK,
    score::WORLD_WINNERS_CLEAR,
    player::PLAYER_POST_THINK_BODY,
    frame::END_FRAME,
    frame::START_FRAME,
    frame::WORLD_CREATURE_FRAME,
    player::PLAYER_INFO_CUSTOMIZE,
    player::PLAYER_BODY_BASE_CUSTOMIZE,
    player::PLAYER_BODY_TORSO_CUSTOMIZE,
    player::WEAPON_MODEL_CUSTOMIZE,
    player::PLAYER_BODY_CUSTOMIZE,
    player::PLAYER_INFO_SPEC_CUSTOMIZE,
    player::WEAPON_MODEL_EXTERIOR_CUSTOMIZE,
    antilag::ANTILAG_BEGIN,
    antilag::ANTILAG_END,
    antilag::ANTILAG_TAKEBACK,
    antilag::ANTILAG_RESTORE,
    antilag::ANTILAG_ADD,
    antilag::ANTILAG_REMOVE,
    antilag::ANTILAG_LERP,
    antilag::ANTILAG_RECORD,
    antilag::ANTILAG_FIND,
    antilag::ANTILAG_TAKEBACKORIGIN,
    antilag::ANTILAG_TELEPORTED,
    powerup::POWERUP_COUNTDOWN,
    powerup::POWERUP_INVINCIBLE_PLAYER_EFFECTS,
    powerup::POWERUP_STRENGTH_PLAYER_EFFECTS,
    powerup::POWERUP_AKIMBO_PLAYER_EFFECTS,
    powerup::POWERUP_SPEED_PLAYER_EFFECTS,
    powerup::POWERUP_INVISIBILITY_PLAYER_EFFECTS,
    powerup::POWERUP_INVINCIBLE_DAMAGE_MODS_SET,
    powerup::POWERUP_STRENGTH_DAMAGE_MODS_SET,
    powerup::POWERUP_STRENGTH_SHOT,
    powerup::POWERUP_SPEED_RATE_FACTOR,
    powerup::POWERUP_SPEED_MAX_SPEED_MOD,
    powerup::POWERUP_INVISIBILITY_ALPHA_MOD,
    powerup::POWERUP_DROP,
    powerup::POWERUP_PLAYER_CLEAR,
    items::ITEM_SHOW,
    items::ITEM_RESPAWN,
    items::ITEM_SCHEDULE_RESPAWN_IN,
    items::ITEM_SCHEDULE_RESPAWN,
    items::ITEM_SCHEDULE_INITIAL_RESPAWN,
    items::ITEM_RESET,
    items::ITEM_CUSTOMIZE,
    items::ITEM_GLOW_CUSTOMIZE,
    items::ITEM_PRECACHE,
    items::ITEM_FIND_TEAM,
    init::POWERUP_INIT,
    powerup::POWERUP_PRECACHE,
    powerup::POWERUP_INVINCIBLE_INIT,
    powerup::POWERUP_STRENGTH_INIT,
    powerup::POWERUP_AKIMBO_INIT,
    powerup::POWERUP_SPEED_INIT,
    powerup::POWERUP_INVISIBILITY_INIT,
    trigger::TRIGGER_MULTIPLE_TOUCH,
    trigger::SPAWNFUNC_TRIGGER_MULTIPLE,
    trigger::TRIGGER_PUSH_TOUCH,
    trigger::TELEPORT_TOUCH,
    trigger::TELEPORT,
    trigger::TELEPORT_DEATH,
    trigger::TRIGGER_USE_TARGETS_EX,
    trigger::TRIGGER_USE_TARGETS,
    trigger::TRIGGER_USE_TARGETS_PREVENT_REUSE,
    trigger::TRIGGER_DELAY_THINK,
    common::STR_ZONE_IFNEEDED,
    common::STR_UNZONE_IFNEEDED,
    common::NET_INVERT_LOG_LENGTH,
    common::CVAR_EXT,
    common::CVAR_STRING_EXT,
    common::NET_COMPRESS_VEC,
    common::GAME_TYPE_NAME,
    world::SLOWMO_UPDATE,
    world::DLC_SLOWMO_UPDATE_MOD,
    world::ENTITY_INITIALIZE_RUN,
    world::FUNC_POINTPARTICLES_THINK,
    world::EXTRESPONSE_UPDATE,
    world::EXTRESPONSE_PARSE,
    world::EXTRESPONSE_FIND_HANDLER,
    world::WORLD_REDIRECTION_THINK,
    world::WORLD_CHECK_RULES_RUN_OUT_SPAWNS,
    world::PLUGIN_WINNING_CONDITION,
    world::PLUGIN_SCORE_WINNING_CONDITION_COUNTDOWN,
    world::WARPZONE_TRANSFORM_ORIGIN_STUB,
    world::WARPZONE_UNTRANSFORM_ORIGIN_STUB,
    world::WARPZONE_NEAREST_POINT_ON_BOX,
    world::WARPZONE_FIND_RADIUS_STUB,
    world::WARPZONE_TRACE_TOSS_TROUGH_ZONE_STUB,
    world::GAME_STATUS_SET,
    world::GAME_STATUS_THINK,
    func::FUNC_BOBBING_CONTROLLER_THINK,
    func::FUNC_CALC_MOVE,
    func::FUNC_CALC_MOVE_DONE,
    func::FUNC_DOORS_LINK,
    door::FUNC_DOOR_HIT_TOP,
    door::FUNC_DOOR_HIT_BOTTOM,
    door::FUNC_DOOR_GO_DOWN,
    door::FUNC_DOOR_GO_UP,
    door::FUNC_DOOR_FIRE,
    door::FUNC_DOOR_USE,
    door::FUNC_DOOR_TRIGGER_TOUCH,
    door::FUNC_DOOR_DAMAGE,
    door::FUNC_DOOR_TOUCH,
    door::FUNC_DOOR_BLOCKED,
    doorrot::FUNC_DOOR_ROTATING_HIT_TOP,
    doorrot::FUNC_DOOR_ROTATING_HIT_BOTTOM,
    doorrot::FUNC_DOOR_ROTATING_GO_DOWN,
    doorrot::FUNC_DOOR_ROTATING_GO_UP,
    doorrot::FUNC_DOOR_ROTATING_RESET,
    doorrot::FUNC_DOOR_ROTATING_INIT_STARTOPEN,
    doorrot::SPAWNFUNC_FUNC_DOOR_ROTATING,
    doorsecret::FUNC_DOOR_SECRET_USE,
    doorsecret::FUNC_DOOR_SECRET_MOVE1,
    doorsecret::FUNC_DOOR_SECRET_MOVE2,
    doorsecret::FUNC_DOOR_SECRET_MOVE3,
    doorsecret::FUNC_DOOR_SECRET_MOVE4,
    doorsecret::FUNC_DOOR_SECRET_MOVE5,
    doorsecret::FUNC_DOOR_SECRET_MOVE6,
    doorsecret::FUNC_DOOR_SECRET_DONE,
    doorsecret::FUNC_SECRET_BLOCKED,
    doorsecret::FUNC_SECRET_TOUCH,
    doorsecret::FUNC_SECRET_RESET,
    doorsecret::FUNC_DOOR_SECRET_EVENT_DAMAGE,
    doorsecret::SPAWNFUNC_FUNC_DOOR_SECRET,
    mover::FUNC_BUTTON_WAIT,
    mover::FUNC_BUTTON_DONE,
    mover::FUNC_BUTTON_RETURN,
    mover::FUNC_BUTTON_FIRE,
    mover::FUNC_BUTTON_RESET,
    mover::FUNC_BUTTON_USE,
    mover::FUNC_BUTTON_TOUCH,
    mover::FUNC_BUTTON_DAMAGE,
    mover::FUNC_PLAT_SPAWN_INSIDE_TRIGGER,
    mover::FUNC_PLAT_HIT_TOP,
    mover::FUNC_PLAT_HIT_BOTTOM,
    mover::FUNC_PLAT_GO_DOWN,
    mover::FUNC_PLAT_GO_UP,
    mover::FUNC_PLAT_CENTER_TOUCH,
    mover::FUNC_PLAT_TRIGGER_USE,
    mover::FUNC_PLAT_CRUSH,
    mover::FUNC_PLAT_USE,
    mover::FUNC_PLAT_RESET,
    moverspawn::SPAWNFUNC_FUNC_PLAT,
    moverspawn::SPAWNFUNC_FUNC_BUTTON,
    moverspawn::SPAWNFUNC_FUNC_DOOR,
    moverspawn::SPAWNFUNC_FUNC_ROTATING,
    moverspawn::SPAWNFUNC_FUNC_BOBBING,
    train::FUNC_TRAIN_WAIT,
    train::FUNC_TRAIN_NEXT,
    train::FUNC_TRAIN_FIND,
    train::SPAWNFUNC_FUNC_TRAIN,
    jumppad::TRIGGER_PUSH_CALCULATE_VELOCITY,
    jumppad::TRIGGER_PUSH_VELOCITY_CALCULATE_VELOCITY,
    jumppad::TRIGGER_PUSH_FINDTARGET,
    setup::ENTITY_MOVEDIR_SETUP,
    setup::ENTITY_INITIALIZE,
    setup::MODEL_SETUP,
    setup::FUNC_MOVING_BRUSH_INIT,
    setup::FUNC_POS_SETUP,
    setup::FUNC_GENERIC_SQUISH_SETUP,
    setup::TRIGGER_SOLID_BRUSH_INIT,
    setup::FUNC_DOOR_RM_HACK,
    triggerspawn::SPAWNFUNC_TRIGGER_HURT,
    triggerspawn::TRIGGER_PUSH_INIT,
    triggerspawn::SPAWNFUNC_TRIGGER_PUSH,
    triggerspawn::TELEPORT_SETUP,
    triggerspawn::SPAWNFUNC_TARGET_SPEAKER,
    arrays::WEAPON_INFO_GET,
    arrays::WEAPON_INFO_SET,
    arrays::ABILITY_INITIATORS_GET,
    arrays::ABILITY_INITIATORS_SET,
    arrays::ACTUAL_DAMAGE_GETFP,
    arrays::ACTUAL_DAMAGE_SETF,
    arrays::ANTILAG_ORIGINS_GETFP,
    arrays::ANTILAG_ORIGINS_SETF,
    arrays::ANTILAG_TIMES_GET,
    arrays::ANTILAG_TIMES_SET,
    arrays::ATTACK_FINISHED_FOR_GETFP,
    arrays::ATTACK_FINISHED_FOR_SETF,
    arrays::BAN_EXPIRE_GET,
    arrays::BAN_EXPIRE_SET,
    arrays::BAN_IP_GET,
    arrays::BAN_IP_SET,
    arrays::BAN_ONLINE_LIST_REQUEST_WAITING_GET,
    arrays::BAN_ONLINE_LIST_REQUEST_WAITING_SET,
    arrays::BOT_CMD_PARM_TYPE_GET,
    arrays::BOT_CMD_PARM_TYPE_SET,
    arrays::BOT_CMD_STRING_GET,
    arrays::BOT_CMD_STRING_SET,
    arrays::BOT_PLACENAMES_GETFP,
    arrays::BOT_PLACENAMES_SETF,
    arrays::BOT_PLACES_GETFP,
    arrays::BOT_PLACES_SETF,
    arrays::BOT_WEAPONS_CLOSE_GET,
    arrays::BOT_WEAPONS_CLOSE_SET,
    arrays::BOT_WEAPONS_FAR_GET,
    arrays::BOT_WEAPONS_FAR_SET,
    arrays::BOT_WEAPONS_MID_GET,
    arrays::BOT_WEAPONS_MID_SET,
    arrays::BULLETS_FIRED_GETFP,
    arrays::BULLETS_FIRED_SETF,
    arrays::BULLETS_HIT_GETFP,
    arrays::BULLETS_HIT_SETF,
    arrays::CAMPAIGN_BOTS_GET,
    arrays::CAMPAIGN_BOTS_SET,
    arrays::CAMPAIGN_BOTSKILL_GET,
    arrays::CAMPAIGN_BOTSKILL_SET,
    arrays::CAMPAIGN_FRAGLIMIT_GET,
    arrays::CAMPAIGN_FRAGLIMIT_SET,
    arrays::CAMPAIGN_GAMETYPE_GET,
    arrays::CAMPAIGN_GAMETYPE_SET,
    arrays::CAMPAIGN_LONGDESC_GET,
    arrays::CAMPAIGN_LONGDESC_SET,
    arrays::CAMPAIGN_MAPNAME_GET,
    arrays::CAMPAIGN_MAPNAME_SET,
    arrays::CAMPAIGN_MUTATORS_GET,
    arrays::CAMPAIGN_MUTATORS_SET,
    arrays::CAMPAIGN_SHORTDESC_GET,
    arrays::CAMPAIGN_SHORTDESC_SET,
    arrays::CMD_LSMAPS2_REPLY_GET,
    arrays::CMD_LSMAPS2_REPLY_SET,
    arrays::CMD_LSMAPS_REPLY_GET,
    arrays::CMD_LSMAPS_REPLY_SET,
    arrays::CMD_MAPLIST_REPLY_GET,
    arrays::CMD_MAPLIST_REPLY_SET,
    arrays::CMD_RECORDS_REPLY_GET,
    arrays::CMD_RECORDS_REPLY_SET,
    arrays::CVAR_CL_WEAPONPRIORITIES_GETFP,
    arrays::CVAR_CL_WEAPONPRIORITIES_SETF,
    arrays::CVAR_GAME_PREFIX_GET,
    arrays::CVAR_GAME_PREFIX_SET,
    arrays::CVAR_PROFILE_PREFIX_GET,
    arrays::CVAR_PROFILE_PREFIX_SET,
    arrays::G_BUFFS_REPLACEMENTS_GET,
    arrays::G_BUFFS_REPLACEMENTS_SET,
    arrays::G_BUFFS_USED_GET,
    arrays::G_BUFFS_USED_SET,
    arrays::G_BUFFS_USED_DUAL_GET,
    arrays::G_BUFFS_USED_DUAL_SET,
    arrays::GAME_TYPE_VOTE_DESCRIPTIONS_GET,
    arrays::GAME_TYPE_VOTE_DESCRIPTIONS_SET,
    arrays::GAME_TYPE_VOTE_PROFILES_GET,
    arrays::GAME_TYPE_VOTE_PROFILES_SET,
    arrays::GAME_TYPE_VOTE_TYPES_GET,
    arrays::GAME_TYPE_VOTE_TYPES_SET,
    arrays::GAME_TYPE_VOTE_VOTES_GET,
    arrays::GAME_TYPE_VOTE_VOTES_SET,
    arrays::JB_TORTURE_THINKS_GET,
    arrays::JB_TORTURE_THINKS_SET,
    arrays::MAP_VOTE_MAPS_GET,
    arrays::MAP_VOTE_MAPS_SET,
    arrays::MAP_VOTE_MAPS_SUGGESTED_GET,
    arrays::MAP_VOTE_MAPS_SUGGESTED_SET,
    arrays::MAP_VOTE_PICTURES_GET,
    arrays::MAP_VOTE_PICTURES_SET,
    arrays::MAP_VOTE_SUGGESTIONS_GET,
    arrays::MAP_VOTE_SUGGESTIONS_SET,
    arrays::MAP_VOTE_VOTES_GET,
    arrays::MAP_VOTE_VOTES_SET,
    arrays::MASTERLIST_URIS_GET,
    arrays::MASTERLIST_URIS_SET,
    arrays::NET_LOG_TABLE_GET,
    arrays::NET_LOG_TABLE_SET,
    arrays::PROJECTILE_INFO_SIZES_GET,
    arrays::PROJECTILE_INFO_SIZES_SET,
    arrays::PROJECTILE_INFO_TYPE_GET,
    arrays::PROJECTILE_INFO_TYPE_SET,
    arrays::RM_BUFFS_TEAMFOUND_GET,
    arrays::RM_BUFFS_TEAMFOUND_SET,
    arrays::RM_GAME_TYPE_VOTE_TYPES_GET,
    arrays::RM_GAME_TYPE_VOTE_TYPES_SET,
    arrays::RM_GAME_TYPE_VOTE_VOTES_GET,
    arrays::RM_GAME_TYPE_VOTE_VOTES_SET,
    arrays::SCORE_FLAGS_GET,
    arrays::SCORE_FLAGS_SET,
    arrays::SCORE_LABEL_GET,
    arrays::SCORE_LABEL_SET,
    arrays::SCORE_TEAM_FLAGS_GET,
    arrays::SCORE_TEAM_FLAGS_SET,
    arrays::SCORE_TEAM_LABEL_GET,
    arrays::SCORE_TEAM_LABEL_SET,
    arrays::SCORE_TEEM_KEEPERS_GET,
    arrays::SCORE_TEEM_KEEPERS_SET,
    arrays::SCORES_GETFP,
    arrays::SCORES_SETF,
    arrays::STATECHAIN_STACK_GETFP,
    arrays::STATECHAIN_STACK_SETF,
    arrays::SV_WALKIETALKIE_GET,
    arrays::SV_WALKIETALKIE_SET,
    arrays::TARGET_LOCATION_NEAREST_ENTITY_GET,
    arrays::TARGET_LOCATION_NEAREST_ENTITY_SET,
    arrays::TARGET_LOCATION_NEAREST_LENGTH_GET,
    arrays::TARGET_LOCATION_NEAREST_LENGTH_SET,
    arrays::URI_HANDLERS_GET,
    arrays::URI_HANDLERS_SET,
    arrays::WALKIETALKIE_BLOCK_GET,
    arrays::WALKIETALKIE_BLOCK_SET,
    arrays::WEAPON_EXTRA_AMMO_TYPE_GET,
    arrays::WEAPON_EXTRA_AMMO_TYPE_SET,
    arrays::WEAPON_EXTRA_CLIP_GETFP,
    arrays::WEAPON_EXTRA_CLIP_SETF,
    arrays::WEAPON_EXTRA_MAGAZINECAPACITY_GET,
    arrays::WEAPON_EXTRA_MAGAZINECAPACITY_SET,
    arrays::WEAPON_EXTRA_MODEL_GET,
    arrays::WEAPON_EXTRA_MODEL_SET,
    arrays::WEAPON_EXTRA_NAME_GET,
    arrays::WEAPON_EXTRA_NAME_SET,
    arrays::WEAPON_EXTRA_PRIMARY_AMMO_GET,
    arrays::WEAPON_EXTRA_PRIMARY_AMMO_SET,
    arrays::WEAPON_EXTRA_PRIMARY_ANIMTIME_GET,
    arrays::WEAPON_EXTRA_PRIMARY_ANIMTIME_SET,
    arrays::WEAPON_EXTRA_PRIMARY_BOUNCES_GET,
    arrays::WEAPON_EXTRA_PRIMARY_BOUNCES_SET,
    arrays::WEAPON_EXTRA_PRIMARY_BURST_GET,
    arrays::WEAPON_EXTRA_PRIMARY_BURST_SET,
    arrays::WEAPON_EXTRA_PRIMARY_DAMAGE_GET,
    arrays::WEAPON_EXTRA_PRIMARY_DAMAGE_SET,
    arrays::WEAPON_EXTRA_PRIMARY_EFFECT_GET,
    arrays::WEAPON_EXTRA_PRIMARY_EFFECT_SET,
    arrays::WEAPON_EXTRA_PRIMARY_FLASH_GET,
    arrays::WEAPON_EXTRA_PRIMARY_FLASH_SET,
    arrays::WEAPON_EXTRA_PRIMARY_FORCE_GET,
    arrays::WEAPON_EXTRA_PRIMARY_FORCE_SET,
    arrays::WEAPON_EXTRA_PRIMARY_GRAVITY_GET,
    arrays::WEAPON_EXTRA_PRIMARY_GRAVITY_SET,
    arrays::WEAPON_EXTRA_PRIMARY_HEADSHOTADDEDDAMAGE_GET,
    arrays::WEAPON_EXTRA_PRIMARY_HEADSHOTADDEDDAMAGE_SET,
    arrays::WEAPON_EXTRA_PRIMARY_IMPACT_TYPE_GET,
    arrays::WEAPON_EXTRA_PRIMARY_IMPACT_TYPE_SET,
    arrays::WEAPON_EXTRA_PRIMARY_LIFETIME_GET,
    arrays::WEAPON_EXTRA_PRIMARY_LIFETIME_SET,
    arrays::WEAPON_EXTRA_PRIMARY_MUZZLE_GET,
    arrays::WEAPON_EXTRA_PRIMARY_MUZZLE_SET,
    arrays::WEAPON_EXTRA_PRIMARY_RADIUS_GET,
    arrays::WEAPON_EXTRA_PRIMARY_RADIUS_SET,
    arrays::WEAPON_EXTRA_PRIMARY_RECOIL_GET,
    arrays::WEAPON_EXTRA_PRIMARY_RECOIL_SET,
    arrays::WEAPON_EXTRA_PRIMARY_REFIRE_GET,
    arrays::WEAPON_EXTRA_PRIMARY_REFIRE_SET,
    arrays::WEAPON_EXTRA_PRIMARY_SHOTS_GET,
    arrays::WEAPON_EXTRA_PRIMARY_SHOTS_SET,
    arrays::WEAPON_EXTRA_PRIMARY_SOUND_GET,
    arrays::WEAPON_EXTRA_PRIMARY_SOUND_SET,
    arrays::WEAPON_EXTRA_PRIMARY_SPEED_GET,
    arrays::WEAPON_EXTRA_PRIMARY_SPEED_SET,
    arrays::WEAPON_EXTRA_PRIMARY_SPREAD_GET,
    arrays::WEAPON_EXTRA_PRIMARY_SPREAD_SET,
    arrays::WEAPON_EXTRA_PRIMARY_TYPE_GET,
    arrays::WEAPON_EXTRA_PRIMARY_TYPE_SET,
    arrays::WEAPON_EXTRA_PRIMARY_UP_GET,
    arrays::WEAPON_EXTRA_PRIMARY_UP_SET,
    arrays::WEAPON_EXTRA_RELOADTIME_GET,
    arrays::WEAPON_EXTRA_RELOADTIME_SET,
    arrays::WEAPON_EXTRA_SECONDARY_AMMO_GET,
    arrays::WEAPON_EXTRA_SECONDARY_AMMO_SET,
    arrays::WEAPON_EXTRA_SECONDARY_ANIMTIME_GET,
    arrays::WEAPON_EXTRA_SECONDARY_ANIMTIME_SET,
    arrays::WEAPON_EXTRA_SECONDARY_BOUNCES_GET,
    arrays::WEAPON_EXTRA_SECONDARY_BOUNCES_SET,
    arrays::WEAPON_EXTRA_SECONDARY_BURST_GET,
    arrays::WEAPON_EXTRA_SECONDARY_BURST_SET,
    arrays::WEAPON_EXTRA_SECONDARY_DAMAGE_GET,
    arrays::WEAPON_EXTRA_SECONDARY_DAMAGE_SET,
    arrays::WEAPON_EXTRA_SECONDARY_EFFECT_GET,
    arrays::WEAPON_EXTRA_SECONDARY_EFFECT_SET,
    arrays::WEAPON_EXTRA_SECONDARY_FLASH_GET,
    arrays::WEAPON_EXTRA_SECONDARY_FLASH_SET,
    arrays::WEAPON_EXTRA_SECONDARY_FORCE_GET,
    arrays::WEAPON_EXTRA_SECONDARY_FORCE_SET,
    arrays::WEAPON_EXTRA_SECONDARY_GRAVITY_GET,
    arrays::WEAPON_EXTRA_SECONDARY_GRAVITY_SET,
    arrays::WEAPON_EXTRA_SECONDARY_HEADSHOTADDEDDAMAGE_GET,
    arrays::WEAPON_EXTRA_SECONDARY_HEADSHOTADDEDDAMAGE_SET,
    arrays::WEAPON_EXTRA_SECONDARY_IMPACT_TYPE_GET,
    arrays::WEAPON_EXTRA_SECONDARY_IMPACT_TYPE_SET,
    arrays::WEAPON_EXTRA_SECONDARY_LIFETIME_GET,
    arrays::WEAPON_EXTRA_SECONDARY_LIFETIME_SET,
    arrays::WEAPON_EXTRA_SECONDARY_MUZZLE_GET,
    arrays::WEAPON_EXTRA_SECONDARY_MUZZLE_SET,
    arrays::WEAPON_EXTRA_SECONDARY_RADIUS_GET,
    arrays::WEAPON_EXTRA_SECONDARY_RADIUS_SET,
    arrays::WEAPON_EXTRA_SECONDARY_RECOIL_GET,
    arrays::WEAPON_EXTRA_SECONDARY_RECOIL_SET,
    arrays::WEAPON_EXTRA_SECONDARY_REFIRE_GET,
    arrays::WEAPON_EXTRA_SECONDARY_REFIRE_SET,
    arrays::WEAPON_EXTRA_SECONDARY_SHOTS_GET,
    arrays::WEAPON_EXTRA_SECONDARY_SHOTS_SET,
    arrays::WEAPON_EXTRA_SECONDARY_SOUND_GET,
    arrays::WEAPON_EXTRA_SECONDARY_SOUND_SET,
    arrays::WEAPON_EXTRA_SECONDARY_SPEED_GET,
    arrays::WEAPON_EXTRA_SECONDARY_SPEED_SET,
    arrays::WEAPON_EXTRA_SECONDARY_SPREAD_GET,
    arrays::WEAPON_EXTRA_SECONDARY_SPREAD_SET,
    arrays::WEAPON_EXTRA_SECONDARY_TYPE_GET,
    arrays::WEAPON_EXTRA_SECONDARY_TYPE_SET,
    arrays::WEAPON_EXTRA_SECONDARY_UP_GET,
    arrays::WEAPON_EXTRA_SECONDARY_UP_SET,
    weaponspawn::WEAPON_DEFAULTSPAWNFUNC,
    body::PLAYER_BODY_INIT,
    body::anim::PLAYER_BODY_ANIMATION_SETUP,
    body::anim::PLAYER_BODY_ANIMATION_LOAD,
    body::lod::PLAYER_BODY_SETUP_LOD,
    body::lod::PLAYER_BODY_MODEL_LIST_ALLOWED,
    body::lod::PLAYER_BODY_MODEL_ALLOWED,
    body::lod::PLAYER_BODY_ALLOWED_SKIN,
    body::lod::PLAYER_BODY_MODEL_CHECK,
    body::lod::PLAYER_SPECIES_SETUP,
    worldprecache::WORLD_PRECACHE,
    worldprecache::WORLD_INIT,
    marker::MARKER_UPDATE_SPRITES,
    marker::MARKER_UPDATE_HEALTH,
    marker::MARKER_UPDATE_MAX_HEALTH,
    marker::MARKER_UPDATE_BUILD_FINISHED,
    marker::MARKER_UPDATE_ORIGIN,
    marker::MARKER_UPDATE_RULE,
    marker::MARKER_UPDATE_TEAM_RADAR,
    marker::MARKER_PING,
    marker::MARKER_FADE_OUT_IN,
    marker::MARKER_INIT,
    marker::MARKER_KILL,
    marker::MARKER_DISOWN,
    marker::MARKER_THINK,
    marker::MARKER_VISIBLE_FOR_PLAYER,
    marker::MARKER_RESET,
    marker::MARKER_SPAWN,
    marker::MARKER_SPAWN_FIXED,
    marker::MARKER_DEPLOY_FIXED,
    marker::MARKER_DEPLOY_PERSONAL,
    marker::MARKER_ATTACH,
    marker::MARKER_ATTACH_CARRIER,
    marker::MARKER_DETACH_CARRIER,
    marker::MARKER_CLEAR_PERSONAL,
    marker::MARKER_CLEAR_OWNED,
    marker::MARKER_PLAYER_DEAD,
    marker::MARKER_PLAYER_GONE,
    random::RANDOM_2,
    random::RANDOM_SPREAD_VECTOR,
    random::RANDOM_POS,
    random::RANDOM_SEED_THINK,
    random::RANDOM_SEED_SPAWN,
    random::RANDOM_QUEUE_END,
    random::RANDOM_QUEUE_START,
    random::RANDOM_QUEUE_PUSH,
    random::RANDOM_QUEUE_NEXT,
    random::RANDOM_QUEUE_NEXT_CIRCLE,
    random::RANDOM_QUEUE_ENT,
    random::RANDOM_QUEUE_FLOAT,
    helpers::FILE_EXISTS,
    helpers::MATH_CROSS,
    helpers::ENTITY_FADE_THINK,
    helpers::ENTITY_FADE_VANISH_OR_REMOVE,
    helpers::ENTITY_NEAREST_POINT_ON_BOX,
    helpers::TRIGGER_EXACT_HIT_RECURSE,
    helpers::TRIGGER_EXACT_HIT,
    helpers::DEBRIS_THROW,
    helpers::WEAPON_MODEL_REMOVE,
    helpers::WEAPON_PORTO_REMOVE,
    helpers::WEAPON_AMMO_ITEM_CODE,
    helpers::WEAPON_SHOTGUN_FIRE2_02,
    helpers::WEAPON_SHOTGUN_FIRE2_03,
    helpers::CLIENT_PUT,
    helpers::CLIENT_CONNECT,
    helpers::CLIENT_DISCONNECT,
    helpers::WEAPON_SHOW_LIST,
    helpers::ITEM_SPAWNFUNC_FOR,
    helpers::CHAT_FORMATMESSAGE,
    helpers::ENTITY_DROP_ENTITIES,
    helpers::AKIMBO_WEAPON_THROW,
    helpers::AKIMBO_WEAPON_GIVE,
    helpers::WEAPON_THROWN_THINK,
    helpers::ITEM_COUNTER_FIELD_NAME,
    helpers::ITEM_COUNTER_FIELD,
    helpers::ITEM_GENERIC_PICKUPEVALFUNC,
    helpers::WARPZONE_REFSYS_TRANSFORM_VELOCITY_STUB,
    helpers::WARPZONE_REFSYS_TRANSFORM_ORIGIN_STUB,
    helpers::WARPZONE_REFSYS_COPY_STUB,
    helpers::ENTITY_MOVE_OUT_OF_SOLID_WITH_TYPE,
    helpers::ENTITY_MOVE_OUT_OF_SOLID_TO,
    helpers::TARGET_LOCATION_FIND_NEAREST,
    helpers::COLORMAP_PALETTE_COLOR,
    helpers::WORLD_GET_MIN_MAX,
    spawnpoint::SPAWN_RELOCATE,
    clientcvars::CLIENT_CVARS_PARSE,
    clientcvars::CLIENT_PARMS_DECODE,
    send::PROJECTILE_SEND,
    send::MODEL_CLIENT_SEND,
    send::EFFECT_MODEL_SEND,
    send::TELEPORT_PREDICTION_SEND,
    send::TRIGGER_PUSH_PREDICTION_SEND,
    send::GAME_STATUS_SEND,
    send::WARPZONE_SEND,
    send::SCORE_INFO_SEND,
    send::CLIENT_INIT_SEND,
    cmd::SV_PARSECLIENTCOMMAND,
    vote::VOTE_CMD,
    vote::VOTE_NETNAME,
    vote::VOTE_CHECK_NASTY,
    vote::VOTE_PARSE,
    vote::VOTE_STOP,
    vote::VOTE_ACCEPT,
    vote::VOTE_REJECT,
    vote::VOTE_TIMEOUT,
    vote::VOTE_COMMAND_IN_LIST,
    vote::VOTE_ALLOWED,
    vote::VOTE_RESET,
    vote::VOTE_CLIENT_CONNECT,
    vote::VOTE_CLIENT_DISCONNECT,
    vote::VOTE_NOTE_MESSAGE,
    vote::VOTE_COUNT,
    vote::VOTE_SPAM,
    vote::VOTE_CHECK_DUP_IP,
    vote::VOTE_VALIDATE_MAP,
    vote::VOTE_REMAP,
    vote::VOTE_KICK_VICTIM_GET,
    vote::VOTE_INIT,
    vote::VOTE_HELP,
    mapinfo::MAP_INFO_FORBIDDEN_FLAGS,
    mapinfo::MAP_INFO_REQUIRED_FLAGS,
    mapinfo::MAP_IS_RECENT,
    mapinfo::MAP_INFO_GLOB_ITEM,
    mapinfo::MAP_INFO_FILTER_LIST_LOOKUP,
    mapinfo::MAP_INFO_FILTER_LIST_SWAP,
    mapinfo::MAP_INFO_FILTER_LIST_CMP,
    mapinfo::MAP_INFO_BSP_NAME_BY_ID,
    mapinfo::MAP_INFO_GET_BY_ID,
    mapinfo::MAP_INFO_CHECK_MAP,
    mapinfo::MAP_INFO_GET_GAME_TYPES,
    mapinfo::MAP_INFO_FIX_NAME,
    mapinfo::MAP_INFO_CLEAR_TEMPS,
    mapinfo::MAP_INFO_CACHE_DESTROY,
    mapinfo::MAP_INFO_CACHE_CREATE,
    mapinfo::MAP_INFO_ENUMERATE,
    mapinfo::MAP_INFO_FILTER_FREE,
    mapinfo::MAP_INFO_SHUTDOWN,
    mapinfo::MAP_INFO_FIND_NAME,
    mapinfo::MAP_INFO_FILTER_GAME_TYPE,
    mapinfo::MAP_INFO_CHECK_MAP_KEEP_TEMPS,
    mapinfo::MAP_INFO_MAP_RESET,
    mapinfo::MAP_INFO_TYPE_FROM_GAME_TYPE,
    mapinfo::MAP_INFO_HEAPSORT,
    mapinfo::MAP_INFO_CACHE_STORE,
    mapinfo::MAP_INFO_CACHE_RETRIEVE,
    mapinfo::MAP_INFO_GET_BY_NAME,
    mapinfo::MAP_INFO_MATCHACL,
    mapinfo::MAP_INFO_UNQUOTE,
    mapinfo::MAP_INFO_PARSE_SET_TEMP,
    mapvote::MAP_VOTE_CLEAR_ALL_VOTES,
    mapvote::MAP_VOTE_SUGGEST,
    mapvote::MAP_VOTE_ADD_VOTABLE,
    mapvote::MAP_VOTE_INIT,
    mapvote::MAP_VOTE_SEND_PICTURE,
    mapvote::MAP_VOTE_CLIENT_COMMAND,
    mapvote::MAP_VOTE_MASK,
    mapvote::MAP_VOTE_SEND,
    mapvote::MAP_VOTE_SPAWN,
    mapvote::MAP_VOTE_TOUCH_MASK,
    mapvote::MAP_VOTE_TOUCH_VOTES,
    mapvote::MAP_VOTE_FINISHED,
    mapvote::MAP_VOTE_CHECK_RULES1,
    mapvote::MAP_VOTE_CHECK_RULES2,
    mapvote::MAP_VOTE_TICK,
    mapvote::MAP_VOTE_IMPULSE,
    mapvote::MAP_VOTE_START,
    maplist::MAP_LIST_GET_POSITION,
    maplist::MAP_HAS_RIGHT_SIZE,
    maplist::MAP_MARK_AS_RECENT,
    maplist::MAP_CHECK,
    maplist::MAP_NEXT_SET,
    maplist::MAP_GOTO_SET_INDEX,
    maplist::MAP_CHANGE,
    maplist::MAP_LIST_METHOD_ITERATE,
    maplist::MAP_LIST_METHOD_RANDOM,
    maplist::MAP_LIST_SAVE,
    maplist::MAP_LIST_METHOD_SHUFFLE,
    maplist::MAP_LIST_FILTER,
    maplist::MAP_LIST_ALLOWED_MAPS,
    maplist::MAP_LIST_LOAD,
    maplist::MAP_LIST_RESET,
    maplist::MAP_LIST_INIT,
    maplist::MAP_LIST_ON_RESTORE,
    maplist::MAP_LIST_NEXT_GET,
    maplist::MAP_DO_NEXT_OVERRIDE,
    maplist::MAP_GOTO_NEXT,
    maplist::MAP_GOTO,
    maplist::MAP_LIST_SHUFFLE,
    maplist::MAP_INTERMISSION_SCREENSHOT,
    maplist::MAP_INTERMISSION_THINK,
    trigger::TRIGGER_HURT_TOUCH,
    trigger::TELEPORT_FINDTARGET,
    client::CLIENT_CHECK_SPECTATOR_BLOCK,
    client::THIRDVIEW_SET,
    client::THIRDVIEW_SEND,
    client::CLIENT_SEND_STUFF,
    client::CLIENT_FIX_CVARS,
    client::PLAYER_BODY_DLC_RESET,
    client::PLAYER_BODY_RESET,
    client::SPECTATOR_INIT,
    client::CLIENT_CVARS_REQUEST_SEND,
    client::CLIENT_INIT_SPAWN,
    client::SPECTATOR_PLAYER_START,
    client::CLIENT_ID_IS_VALID,
    client::CLIENT_CVARS_FREE,
    client::SPAWNPOINT_USE,
    client::PLAYER_RESPAWN,
    client::PLAYER_SPAWN_SPOT,
    print::PRINT_TO,
    print::ANNOUNCE_FORCE,
    print::ANNOUNCE,
    print::NOTIFICATION,
    print::CHAT_PRINT,
    print::CMD_PRINT_TO,
    print::CMD_FLOODCHECK,
    print::NET_WRITE_INT24,
    print::NET_WRITE_COLOR,
    print::NET_WRITE_VECTOR,
    print::NET_IP_CLEAN,
    print::STAT_PLAYER_INDEX_BY_ID,
    print::STAT_PLAYER_SCORE,
    print::CHAT_BUBBLE_SPAWN,
    matchflow::MAP_FINISH,
    matchflow::SCORE_REGISTER,
    matchflow::SCORE_REGISTER_TEAM_SCORE,
    matchflow::SCORE_BASICS,
    matchflow::SCORE_BASICS_END,
    matchflow::WORLD_WINNERS_SET,
    matchflow::WORLD_WINNERS_ADD,
    matchflow::TEAM_SPAWN_PLAYERS,
    matchflow::TEAM_NOTE_CUSTOMIZE,
    matchflow::GAME_TYPE_VALUE,
    matchflow::WARMUP_SERVER_FRAME,
    matchflow::WARMUP_PLAYER_EQUIP_HANDLE,
    team::TEAM_FIND_SMALLEST,
    team::TEAM_JOIN_BEST,
    team::TEAM_TEAMS_SET_ALLOWED,
    team::TEAM_TEAMS_SET_COUNT,
    team::TEAM_COLORMOD,
    team::TEAM_COLOR,
    team::TEAM_COLOR_NAME,
    team::TEAM_NAME_BY_NO,
    team::TEAM_FROM_INDEX,
    team::TEAM_NAME,
    team::TEAM_COLORED_NAME,
    team::TEAM_NOTE_THINK,
    team::TEAM_NOTE_MESSAGE,
    team::TEAM_NOTE_REMOVE,
    team::TEAM_NOTE_RESET,
    team::SV_CHANGE_TEAM,
    team::TEAM_BALANCE_AUDIT,
    team::TEAM_CHANGE,
    team::TEAM_SHUFFLE_PLAYER_OUT,
    physnet::PHYSICS_SEND,
    physnet::PHYSICS_STEP_ON_SKY,
    physnet::PHYSICS_IN_NODROP,
    physnet::PHYSICS_SYNC,
    physnet::PHYSICS_CLIENT_CONNECT_REAL,
    physnet::PHYSICS_CLIENT_DISCONNECT_REAL,
    physnet::PHYSICS_CVAR,
    physnet::PHYSICS_SIDEVIEW_PLAYER_ALPHA_MOD,
    physnet::PHYSICS_WEAPON_SWITCH_MOD,
    physnet::PHYSICS_CLIMB_INIT,
    physnet::PHYSICS_ABILITY_INIT,
    entity::ENTITY_SPAWN_PRE,
    effects::EFFECT_IMPACT,
    effects::EFFECT_CURVEPARTICLES_END,
    effects::EFFECT_CURVEPARTICLES,
    effects::EFFECT_CURVEPARTICLES_FROM_TRACETOSS,
    weapons::BULLET_TRACE_CALLBACK,
    damage::DAMAGE_INDICATOR_DAMAGE_FORCE_DONE,
    damage::DAMAGE_INDICATOR_REMOVE,
    plugin::PLUGIN_CHAIN_PLAYER_ALPHA_MOD,
    plugin::PLUGIN_CHAIN_PLAYER_ENTITY,
    plugin::PLUGIN_CHAIN_PHYSICS_MAX_SPEED_MOD,
    plugin::PLUGIN_CHAIN_PLAYER_THINK,
    plugin::PLUGIN_PHYSICS_FRAME_BEGIN_HOOK,
    plugin::PLUGIN_CHAIN_PLAYER_EFFECTS,
    plugin::PLUGIN_CHAIN_PLAYER_COLORS_MOD,
    plugin::PLUGIN_CHAIN_PLAYER_HEALTH_ARMOR_MODS_SET,
    plugin::PLUGIN_CHAIN_WEAPON_FRAME_HANDLE,
    plugin::PLUGIN_CHAIN_WEAPON_FRAME_SWITCH_MOD,
    plugin::PLUGIN_PHYSICS_PLAYER_ALLOWED_TO_MOVE,
    plugin::PLUGIN_PLAYER_IS_CARRIER,
    plugin::PLUGIN_CHAIN_WEAPONPREPAREATTACK,
    plugin::PLUGIN_CHAIN_TRACE_WALK_SKIP_ENTITY,
    plugin::PLUGIN_CHAIN_WEAPON_RATE_FACTOR,
    plugin::PLUGIN_CHAIN_SLOWMO_UPDATE_MOD,
    plugin::PLUGIN_CHAIN_WORLD_FRAME_START,
    plugin::PLUGIN_CHAIN_WEAPON_ANIMATION_IS_MELEE,
    plugin::PLUGIN_CHAIN_WEAPON_SETUP_SHOTDIR_HANLDE,
    plugin::PLUGIN_CHAIN_DAMAGE_FORCE_DONE,
    plugin::PLUGIN_CHAIN_DAMAGE_MODS_SET,
    plugin::PLUGIN_TEAM_IGNORED_FOR,
    plugin::PLUGIN_CHAIN_ARMORBLOCKPERCENTMOD,
    plugin::PLUGIN_CHAIN_PLAYER_DAMAGE_HANDLE,
    plugin::PLUGIN_CHAIN_PLAYER_CAN_FIRE,
    plugin::PLUGIN_SPAWN_SCORE_GOOD,
    plugin::PLUGIN_CHAIN_PROJECTILE_TOUCH_HANDLE,
    plugin::PLUGIN_CHAIN_PLAYER_CLEAR,
    plugin::PLUGIN_CHAIN_WEAPON_CLIP_CAPACITY_MOD,
    plugin::PLUGIN_CHAIN_TELEPORT_ORIGIN_SET,
    plugin::PLUGIN_CHAIN_PLAYER_DEATH_WEAPON_THROW_HANDLE,
    plugin::PLUGIN_CHAIN_PLAYER_EQUIP_HANDLE,
    plugin::PLUGIN_CHAIN_PLAYER_SPAWN,
    plugin::PLUGIN_CHAIN_SCORE_GIVE_FRAG_MOD,
    plugin::PLUGIN_PLAYER_DEATH_HANDLE,
    plugin::PLUGIN_CHAIN_PLAYER_BODY_MODEL_LIST_ALLOWED_MOD,
    plugin::PLUGIN_CHAIN_WEAPON_THROW_ALLOWED,
    plugin::PLUGIN_CHAIN_JUMPVELOCITYMOD,
    plugin::PLUGIN_CHAIN_ITEM_GIVE_FACTOR,
    plugin::PLUGIN_CHAIN_ITEM_GIVE_TO_HANDLE,
    plugin::PLUGIN_CHAIN_PUBLICPLAYERCHAT,
    plugin::PLUGIN_CHAIN_WEAPONSPAWNHANDLE,
    common::TRACE_TOSS,
    common::TRACE_HITS_BOX_1D,
    common::TRACE_HITS_BOX,
    common::TRIGGER_TRACEBOX_HITS_HURT,
    common::STDPROC_REMOVE,
    common::WEAPON_DUMMY_FUNC,
    common::NET_LINK_ENTITY,
    common::STR_CAR,
    common::PROJECTILE_SET_SIZE,
    common::TELEPORT_ORIGIN_SET,
    score::SCORE_LOG_LABEL,
    score::VOTE_THINK,
    score::MAP_VOTE_THINK,
    effects::WEAPON_FLASH_SPAWN,
    effects::WEAPON_FLASH,
    effects::WEAPON_FLASH_UZI_GO,
    common::PRINT_TO_SPEC,
    common::PRINT_ALL,
    common::STR_CDR,
    common::RANDOM_SELECTION_INIT,
    common::RANDOM_SELECTION_ADD,
    common::ENTITY_FADE_SETUP,
    common::TELEPORT_BIT_SET,
    common::PORTAL_CLEAR_ALL,
    common::PORTAL_CLEAR_ALL_LATER,
    common::PORTAL_CLEAR_ALL_PORTALS_ONLY,
    common::PORTAL_CLEAR_ALL_LATER_PORTALS_ONLY,
    common::STAT_FRAG_ADD,
    sound::SOUND_RANDOM_BY_STR,
    weapons::WEAPON_CLIP_RESET,
    weapons::WEAPON_CLIP_SETUP,
    weapons::AKIMBO_CLEAR,
    weapons::AKIMBO_PLAYER_CLEAR,
    physics::PHYSICS_JUMP_VELOCITY_MOD,
    physics::PHYSICS_ON_JUMP_HOOK,
    physics::PHYSICS_SET_SIZES,
    physics::PHYSICS_SET_VIEW_OFFSETS,
    physics::PHYSICS_CLEAR,
    physics::PHYSICS_MARK_AS_TELEPORTED,
    player::CLIENT_VIEW_ANGLES_SET,
    player::SPECTATOR_CAMERA_ADJUST,
    player::SPECTATOR_CAMERA_UNADJUST,
    physics::PHYSICS_PLAYER_DAMAGE_HANDLE,
    score::DAMAGE_SCORE_PLAYER_DAMAGE_HANDLE,
    player::PLAYER_CLEAR,
    effects::CASING_SPAWN,
    effects::VIOLENCE_GIB_SPLASH_AT,
    effects::VIOLENCE_GIB_SPLASH,
    player::PLAYER_CAN_FIRE,
    player::PLAYER_CALC_REGEN,
    player::PLAYER_CALC_ROT,
    player::PLAYER_REAL_CUSTOMIZE,
    player::PLAYER_ENTITY,
    player::PLAYER_INFO_HEALTH_ARMOR_UPDATE,
    player::PLAYER_INFO_SPEC_UPDATE,
    player::TEAM_INDEX,
    player::TEAM_COLOR_CODE,
    player::CLIENT_PUT_TO_SPOT,
    player::PLAYER_PHYSICS_SETUP,
    player::PLAYER_SET_COLORS,
    player::PLAYER_SET_TEAM,
    player::PLAYER_OBITUARY_PRINT_ALL,
    player::PLAYER_OBITUARY_PRINT_CENTER,
    player::PLAYER_TO_SPEC,
    player::PLAYER_SPAWN,
    player::PLAYER_LEAVE,
    player::PLAYER_NAME,
    player::PLAYER_INFO_SEND,
    player::PLAYER_BODY_COPY,
    player::PLAYER_BODY_DETACH,
    player::PLAYER_IMPULSE,
    player::FIRE_ADD_DAMAGE,
    player::FIRE_APPLY_DAMAGE,
    player::FIRE_BURNER_THINK,
    player::FIRE_MOVE,
    player::PLAYER_CORPSE_THINK,
    player::PLAYER_DMG_INFLICTOR_SETUP,
    player::PLAYER_DMG_INFLICTOR_FIX,
    player::SPECTATOR_IMPULSE,
    player::SPECTATOR_THINK,
    player::SPECTATOR_SPECTATE_NEXT,
    player::SPECTATOR_TO_PLAYER,
    player::TEAM_TEAMS_COUNT,
    player::TIMEOUT_EVALUATE_TIMEOUT,
    player::TIMEOUT_HANDLER_THINK,
    player::CLIENT_TEAM_CHANGE_KILL,
    player::CLIENT_KILLINDICATOR_THINK,
    player::WEAPON_THROW,
    player::WEAPON_THROW_NEW,
    player::ITEM_DROP_REQUIRED,
    player::ITEM_RESPAWN_COUNTDOWN,
    player::PLAYER_INFO_SPEC_MESSAGE,
    player::CLIENT_JOIN_ALLOWED,
    player::TEAM_TEAMS_ALLOWED,
    player::SPECTATOR_OBSERVER_THINK,
    player::SPECTATOR_PLAYER_THINK,
    player::TEAM_FAST_SWITCH_ALLOWED,
    player::TIMEOUT_TEXT,
    player::PLAYER_SOUND_LOAD,
    player::PLAYER_INFO_ATTACH,
    player::READY_COUNT,
    player::TEAM_NEXT,
    player::PLAYER_BODY_SPAWN,
    player::PLAYER_BODY_REMOVE,
    player::ITEM_DROP_TO_FLOOR,
    player::CHAT_MESSAGE_FORBIDDEN,
    player::READY_NAGGER_SEND,
    player::CLIENT_MUTE_IFNEEDED,
    player::WEAPON_MODEL_SPAWN,
    player::WEAPON_MODEL_ATTACH_TO_PLAYER,
    player::WEAPON_MODEL_EXTERIOR_DLC_RESET,
    player::WEAPON_GETTAGINDEX,
    player::WEAPON_SETATTACHMENT,
    player::WEAPON_MODEL_DLC_RESET,
    player::SPECTATOR_OBSERVER_SPAWN,
    player::PLAYER_OBITUARY,
    player::CLIENT_TEAM_CHANGE,
    player::PLAYER_BODY_ANIMATION_COPY,
    player::ITEM_START,
    player::FOOTSTEPS_WORLD_FRAME_START,
    player::SPAWN_SCORE,
    player::SPAWN_FILTER_OUT_OF_BAD_SPOTS,
    player::SPAWN_WEIGHTED_POINT,
    player::SPAWN_SELECT,
    player::SPAWN_SELECT_SIMPLE,
    player::PLUGIN_PLAYER_SPAWN_SPOT,
    player::CLIENT_KILL_NOW,
    player::CLIENT_KILL_NOW_TEAM_CHANGE,
    player::SPECTATOR_PLAYER_STOP,
    player::SPECTATOR_UPDATE,
    player::PLAYER_INFO_DETACH,
    player::SPECTATOR_CAMERA_SETUP,
    sound::SOUND_TO_AT,
    sound::SOUND_TO,
    sound::SOUND_AT,
    sound::SOUND_STOP_TO,
    sound::SOUND_STOP,
    sound::SOUND_PLAY2,
    sound::SOUND_SPAM,
    sound::SOUND_PLAY2TEAM,
    sound::SOUND_PLAY2ALL,
    sound::SOUND_RANDOM,
    sound::PLAYER_SOUND,
    sound::PLAYER_SOUND_STOP,
    sound::PLAYER_SOUND_SAMPLE_FIELD,
    sound::PLAYER_VOICE_MESSAGE_SAMPLE_FIELD,
    sound::PLAYER_SOUND_CLEAR,
    sound::PLAYER_SOUND_COPY,
    sound::PLAYER_SOUND_UPDATE,
    sound::PLAYER_SOUND_VOICE_MESSAGE,
    score::SCORE_PLAYER_ADD,
    score::SCORE_PLAYER_SET,
    score::SCORE_TOUCH,
    score::SCORE_TEAM_ADD_TO,
    score::SCORE_TEAM_ADD,
    score::SCORE_PLAYER_TEAM_ADD,
    score::SCORE_GIVE_FRAG,
    score::SCORE_KEEPER_GET,
    score::SCORE_SEND_DELAYED_THINK,
    score::SCORE_SEND_DELAYED,
    score::SCORE_CLEAR,
    score::SCORE_CLEAR_ALL,
    score::SCORE_ATTACH,
    score::SCORE_DETACH,
    score::SCORE_FIELD_COMPARE,
    score::SCORE_COMPARE_PLAYERS_TEAM,
    score::SCORE_SORT,
    score::SCORE_TEAM_COMPARABLE_VALUE,
    score::SCORE_SEND_ENTITY,
    score::SCORE_TEAM_SEND,
    score::SCORE_WINNING_CONDITION,
    score::SCORE_WINNING_CONDITION_HELPER,
    score::WORLD_CHECK_RULES,
    score::WORLD_CHECK_5MIN_REMAINING,
    score::WORLD_CHECK_1MIN_REMAINING,
    score::WORLD_OVERTIME,
    frame::PHYSICS_TRIGGERS,
    frame::PHYSICS_FRAME_END_HOOK,
    frame::PHYSICS_FRAME_BEGIN_HOOK,
    frame::PHYSICS_MAX_SPEED_MOD,
    frame::PHYSICS_CHECK_GROUND_HOOK,
    frame::PHYSICS_PLAYER_FRAME,
    frame::PHYSICS_PLAYER,
    frame::PHYSICS_PLAYER_PRE,
    player::PLAYER_THINK,
    player::PLAYER_PRE_THINK,
    player::PLAYER_BODY_ANIMATION,
    player::PLAYER_BODY_MODEL_SETUP,
    player::PLAYER_BODY_ANIMATION_SET,
    anim::ANIM_SET,
    anim::ANIM_UPDATE,
    player::PLAYER_EFFECTS,
    player::PLAYER_RESPAWN_COUNTDOWN,
    weapons::AKIMBO_WEAPON_FRAME,
    weapons::WEAPON_THINKF,
    weapons::WEAPON_AMMO_CHECK,
    weapons::WEAPON_AMMO_CHECK_SECONDARY,
    weapons::WEAPON_PREPAREATTACK,
    weapons::WEAPON_SETUP_SHOTDIR,
    weapons::WEAPON_MODEL_THINK,
    weapons::WEAPON_MODEL_EXTERIOR_THINK,
    weapons::BULLET,
    weapons::PROJECTILE_SETUP,
    weapons::BULLET_HIT,
    weapons::BULLET_LEAVE_SOLID,
    weapons::BULLET_LEAVE_SOLID_THINK,
    weapons::PROJECTILE,
    weapons::PROJECTILE_NO_IMPACT_CHECK,
    weapons::BULLET_TOUCH,
    weapons::WEAPON_SHOTGUN_ATTACK,
    weapons::WEAPON_SHOTGUN_ATTACK2,
    weapons::WEAPON_CLIP_RELOAD,
    weapons::WEAPON_CLIP_CHECKMAXBULLETS,
    weapons::WEAPON_CLIP_RELOADANDREADY,
    weapons::WEAPON_SHOTGUN_RELOADANDREADY,
    weapons::WEAPON_UZI_FIRE1_02,
    weapons::WEAPON_NEX_WHOOSH,
    weapons::BULLET_BEGIN,
    weapons::BULLET_END,
    weapons::WEAPON_UZI_ATTACK,
    weapons::WEAPON_LASER_ATTACK,
    weapons::LASER_PROJECTILE,
    weapons::PROJECTILE_TOUCH_EXPLODE,
    weapons::PROJECTILE_EXPLODE,
    weapons::WEAPON_ROCKETLAUNCHER_ATTACK,
    weapons::WEAPON_ROCKETLAUNCHER_TOUCH,
    weapons::WEAPON_ROCKETLAUNCHER_EXPLODE,
    weapons::WEAPON_ROCKETLAUNCHER_UNREGISTER,
    weapons::WEAPON_ROCKETLAUNCHER_THINK,
    weapons::WEAPON_ROCKETLAUNCHER_REMOTE_EXPLODE,
    weapons::WEAPON_ROCKETLAUNCHER_ROCKET_STEERTO,
    weapons::WEAPON_ROCKETLAUNCHER_DAMAGE,
    weapons::WEAPON_GRENADELAUNCHER_ATTACK,
    weapons::WEAPON_GRENADELAUNCHER_ATTACK2,
    weapons::PROJECTILE_THINK2USE,
    weapons::WEAPON_GRENADELAUNCHER_TOUCH1,
    weapons::WEAPON_GRENADELAUNCHER_TOUCH2,
    weapons::WEAPON_GRENADELAUNCHER_EXPLODE,
    weapons::WEAPON_GRENADELAUNCHER_DAMAGE,
    weapons::WEAPON_ELECTRO_ATTACK,
    weapons::WEAPON_ELECTRO_ATTACK2,
    weapons::WEAPON_ELECTRO_COMBO_PREPARE,
    weapons::WEAPON_ELECTRO_TRIGGER_COMBO,
    weapons::WEAPON_ELECTRO_EXPLODE,
    weapons::WEAPON_ELECTRO_EXPLODE_COMBO,
    weapons::WEAPON_ELECTRO_TOUCH_EXPLODE,
    weapons::WEAPON_ELECTRO_TOUCH,
    weapons::WEAPON_ELECTRO_DAMAGE,
    weapons::WEAPON_HAGAR_ATTACK,
    weapons::WEAPON_HAGAR_ATTACK2,
    weapons::WEAPON_HAGAR_TOUCH2,
    weapons::WEAPON_HAGAR_TOUCH_STICK,
    weapons::WEAPON_HAGAR_STICKED_THINK,
    weapons::BULLET_RAILGUN,
    weapons::BULLET_EXPONENTIAL_FALLOFF,
    weapons::WEAPON_NEX_ATTACK,
    weapons::WEAPON_CRYLINK_LINK_REMOVE,
    weapons::WEAPON_CRYLINK_LINK_EXPLODE,
    weapons::WEAPON_CRYLINK_TOUCH,
    weapons::WEAPON_CRYLINK_VELOCITY_CHANGE,
    weapons::WEAPON_CRYLINK_ATTACK,
    weapons::WEAPON_CRYLINK_ATTACK2,
    weapons::PROJECTILE_UPDATE,
    weapons::PROJECTILE_UPDATE_ANGLES,
    weapons::PROJECTILE_UPDATE_WITH_TYPE,
    weapons::PROJECTILE_UPDATE_NEXT_FRAME,
    weapons::PROJECTILE_UPDATE_THINK,
    weapons::WEAPON_SETUP_PROJECTILE_VELOCITY,
    weapons::WEAPON_CALCULATE_PROJECTILE_VELOCITY,
    weapons::WEAPON_SCORE_FIRES,
    weapons::WEAPON_SCORE_HITS,
    weapons::WEAPON_LASER,
    weapons::WEAPON_SHOTGUN,
    weapons::WEAPON_UZI,
    weapons::WEAPON_GRENADELAUNCHER,
    weapons::WEAPON_ELECTRO,
    weapons::WEAPON_CRYLINK,
    weapons::WEAPON_NEX,
    weapons::WEAPON_UZI_RELOADANDREADY,
    weapons::WEAPON_UZI_RELOAD,
    weapons::WEAPON_NEX_RELOADANDREADY,
    weapons::WEAPON_NEX_RELOAD,
    weapons::WEAPON_GRENADELAUNCHER_RELOADANDREADY,
    weapons::WEAPON_GRENADELAUNCHER_RELOAD,
    weapons::WEAPON_HLAC_RELOADANDREADY,
    weapons::WEAPON_HLAC_RELOAD,
    weapons::WEAPON_CAMPINGRIFLE_RELOADANDREADY,
    weapons::WEAPON_CAMPINGRIFLE_RELOAD,
    weapons::WEAPON_SHOTGUN_RELOAD,
    weapons::WEAPON_HLAC_ATTACK,
    weapons::WEAPON_HLAC_ATTACK2F,
    weapons::WEAPON_HLAC_ATTACK2,
    weapons::WEAPON_HLACK_FIRE1_02,
    weapons::WEAPON_HLAC,
    weapons::WEAPON_CAMPINGRIFLE_FIRE,
    weapons::WEAPON_CAMPINGRIFLE_ATTACK,
    weapons::WEAPON_CAMPINGRIFLE_ATTACK2,
    weapons::WEAPON_CAMPINGRIFLE_CHECKRELOADANDREADY,
    weapons::WEAPON_CAMPINGRIFLE,
    weapons::WEAPON_FIREBALL_EXPLODE,
    weapons::WEAPON_FIREBALL_TOUCHEXPLODE,
    weapons::WEAPON_FIREBALL_LASER_PLAY,
    weapons::WEAPON_FIREBALL_THINK,
    weapons::WEAPON_FIREBALL_DAMAGE,
    weapons::WEAPON_FIREBALL_ATTACK2,
    weapons::WEAPON_FIREBALL_ATTACK_EFFECT,
    weapons::WEAPON_FIREBALL_ATTACK2_FRAME0,
    weapons::WEAPON_FIREBALL_ATTACK2_FRAME1,
    weapons::WEAPON_FIREBALL_ATTACK2_FRAME2,
    weapons::WEAPON_FIREBALL_ATTACK2_FRAME3,
    weapons::WEAPON_FIREBALL_ATTACK2_FRAME4,
    weapons::WEAPON_FIREBALL_MINE_THINK,
    weapons::WEAPON_FIREBALL_MINE_TOUCH,
    weapons::WEAPON_FIREBALL_ATTACK1,
    weapons::WEAPON_FIREBALL,
    weapons::WEAPON_MELEE_ATTACK_THINK,
    weapons::WEAPON_MELEE_ATTACK,
    weapons::WEAPON_MELEE_READY,
    weapons::WEAPON_MELEE_ATTACK_CHECK,
    hook::HOOK_FOLLOW,
    hook::HOOK_LOST_FOLLOW,
    hook::HOOK_REMOVE,
    hook::HOOK_STOP,
    hook::HOOK_SEND,
    hook::HOOK_PULL_AIMENT,
    hook::HOOK_GET,
    hook::HOOK_THINK,
    hook::HOOK_TOUCH,
    hook::HOOK_DAMAGE,
    hook::HOOK_FIRE,
    hook::HOOK_PLAYER_THINK,
    hook::HOOK_CLIENT_CONNECT_REAL,
    hook::HOOK_DAMAGE_MODS_SET,
    hook::HOOK_PLAYER_CLEAR,
    hook::HOOK_ENTITY_PRE_SPAWN,
    hook::HOOK_PHYSICS_PRE,
    hook::HOOK_PHYSICS_POST,
    hook::HOOK_PHYSICS_SEND,
    hook::PHYSICS_HOOK,
    init::HOOK_INIT,
    hook::HOOK_INIT_COMMON,
    hook::PHYSICS_HOOK_ENABLE,
    hook::HOOK_ABILITY_INIT,
    hook::WEAPON_HOOK_EXPLODE_THINK,
    hook::WEAPON_HOOK_EXPLODE2,
    hook::WEAPON_HOOK_TOUCH2,
    hook::WEAPON_HOOK_ATTACK2,
    hook::WEAPON_HOOK,
    porto::WEAPON_PORTO_SUCCESS,
    porto::WEAPOON_PORTO_FAIL,
    porto::WEAPON_PORTO_THINK,
    porto::WEAPON_PORTO_TOUCH,
    porto::WEAPON_PORTO_SEND,
    porto::WEAPON_PORTO_ATTACK,
    porto::WEAPON_PORTO,
    portal::PORTAL_MAKE_BROKEN_PORTAL,
    portal::PORTAL_MAKE_WAITING_PORTAL,
    portal::PORTAL_MAKE_IN_PORTAL,
    portal::PORTAL_MAKE_OUT_PORTAL,
    portal::PORTAL_DISCONNECT,
    portal::PORTAL_CONNECT,
    portal::PORTAL_REMOVE,
    portal::PORTAL_DAMAGE,
    portal::PORTAL_THINK,
    portal::PORTAL_CUSTOMIZE,
    portal::PORTAL_SET_IN_PORTAL,
    portal::PORTAL_SET_OUT_PORTAL,
    portal::PORTAL_REMOVE_LATER_THINK,
    portal::PORTAL_REMOVE_LATER,
    portal::PORTAL_PLAYER_EDGE_DISTANCE,
    portal::PORTAL_WILL_HIT_PLANE,
    portal::PORTAL_CAMERA_TRANSFORM,
    portal::PORTAL_FIND_SAVE_ORIGIN,
    portal::PORTAL_SPAWN,
    portal::PORTAL_SPAWN_IN_PORTAL_AT_TRACE,
    portal::PORTAL_SPAWN_OUT_PORTAL_AT_TRACE,
    portal::PORTAL_SEND,
    portal::PORTAL_TELEPORT_PLAYER,
    portal::PORTAL_TOUCH,
    portal::PORTAL_INIT,
    portal::PORTAL_CHECK_WIRE_FRAME_BOX,
    funcents::SPAWNFUNC_FUNC_STARDUST,
    funcents::FUNC_POINTPARTICLES_SEND,
    funcents::FUCN_POINTPARTICLES_USE,
    funcents::FUNC_POINTPARTICLES_RESET,
    funcents::SPAWNFUNC_FUNC_POINTPARTICLES,
    funcents::SPAWNFUNC_FUNC_SPARKS,
    funcents::FUNC_RAINSNOW_SEND,
    funcents::SPAWNFUNC_FUNC_RAIN,
    funcents::SPAWNFUNC_FUNC_SNOW,
    funcents::FUNC_LADDER_TOUCH,
    funcents::SPAWNFUNC_FUNC_LADDER,
    funcents::SPAWNFUNC_FUNC_WATER,
    funcents::FUNC_NOWALLJUMP_TOUCH,
    funcents::SPAWNFUNC_FUNC_NOWALLJUMP,
    funcents::FUNC_MAGICWALL_THINK_TRANSITION,
    funcents::FUNC_MAGICWALL_START_TRANSITION,
    funcents::FUNC_MAGICWALL_CUSTOMIZE,
    funcents::FUNC_MAGICWALL_THINK,
    funcents::FUNC_MAGICWALL_RESET,
    funcents::FUNC_MAGICWALL_USE_TOGGLE,
    funcents::FUNC_MAGICWALL_THINK_TRANSITION_START,
    funcents::FUNC_MAGICWALL_THINK_TRANSITION_SCHEDULE_BACK,
    funcents::FUNC_MAGICWALL_USE,
    funcents::FUNC_MAGICWALL_TOUCH,
    funcents::SPAWNFUNC_FUNC_MAGICWALL,
    funcents::FUNC_GENERIC_PLAT_BLOCKED,
    funcents::FUNC_SPAWN_FIELD,
    funcents::FUNC_DOORS_TOUCHING,
    funcents::FUNC_DOOR_INIT_STARTOPEN,
    funcents::FUNC_DOOR_RESET,
    funcents::FUNC_DOOR_TRACE_WALK_SKIP_ENTITY,
    funcents::FUNC_DOOR_INIT,
    funcents::FUNC_FOURIER_CONTROLLER_THINK,
    funcents::SPAWNFUNC_FUNC_FOURIER,
    funcents::FUNC_VECTORMAMAMAM_ORIGIN,
    funcents::FUNC_VECTORMAMAMAM_CONTROLLER_THINK,
    funcents::FUNC_VECTORMAMAMAM_FINDTARGET,
    funcents::SPAWNFUNC_FUNC_VECTORMAMAMAM,
    funcents::FUNC_MOVEENTITY_THINK,
    funcents::FUNC_MOVEENTITY_USE,
    funcents::SPAWNFUNC_FUNC_MOVEENTITY,
    funcents::FUNC_TIMER_THINK,
    funcents::FUNC_TIMER_USE,
    funcents::FUNC_TIMER_RESET,
    funcents::SPAWNFUNC_FUNC_TIMER,
    misc::SPAWNFUNC_MISC_GAMEMODEL,
    misc::SPAWNFUNC_MISC_MODELS,
    misc::SPAWNFUNC_MISC_CLIENTMODEL,
    misc::MISC_ATTACH_SAMEORIGIN,
    misc::MISC_FOLLOW_SAMEORIGIN,
    misc::MISC_FOLLOW_INIT,
    misc::SPAWNFUNC_MISC_FOLLOW,
    misc::MISC_SPIKESHOOTER_SPIKE_TOUCH,
    misc::MISC_SPIKESHOOTER_USE,
    misc::SPAWNFUNC_MISC_SPIKESHOOTER,
    misc::MISC_LIGHTNING_SPARK,
    misc::MISC_LIGHTNING_USE,
    misc::MISC_LIGHTNING_FINDTARGET,
    misc::SPAWNFUNC_MISC_LIGHTNING,
    misc::SPAWNFUNC_MISC_TELEPORTER,
    misc::MISC_LASER_AIM,
    misc::MISC_LASER_INIT,
    misc::MISC_LASER_THINK,
    misc::MISC_LASER_SEND,
    misc::MISC_LASER_USE,
    misc::MISC_LASER_RESET,
    misc::SPAWNFUNC_MISC_LASER,
    misc::SPAWNFUNC_MISC_TREE,
    misc::SPAWNFUNC_MISC_BARREL_EXPLOSIVE,
    dlc::DLC_TRIMQUOTES,
    dlc::DLC_TRIMCOMMENTARY,
    dlc::DLC_TRIMSPACES,
    dlc::DLC_FINDSPACE,
    dlc::DLC_PK3_NAME,
    dlc::DLC_SERVERPACKAGE_NAME,
    dlc::DLC_URL,
    dlc::DLC_READY,
    dlc::DLC_REQUESTED,
    dlc::DLC_BY_FILE,
    dlc::DLC_PRECACHE_SOUND,
    dlc::DLC_CMD_GAME_HANDLE,
    dlc::DLC_SET_REPOS,
    dlc::DLC_READY_ALL,
    dlc::DLC_FINISH,
    dlc::DLC_LOAD,
    dlc::DLC_LOAD_QUEUE_SUBMIT,
    dlc::DLC_FIND_WORKING_REPO_CALLBACK,
    dlc::DLC_FIND_WORKING_REPO,
    dlc::DLC_SETTEMP,
    dlc::DLC_LOAD_SETTEMPS_FROM,
    dlc::DLC_EXEC_CFG,
    dlc::DLC_UNLOAD_SETTEMPS,
    dlc::DLC_LOAD_EXTS,
    dlc::DLC_RESET_ALL,
    dlc::DLC_WAIT,
    dlc::DLC_SEND_ENTITY,
    dlc::DLC_REQUIRE_SERVER_ONLY,
    dlc::DLC_REQUIRE,
    dlc::DLC_ADD_DLC_OR_PK3_BY_FILE,
    dlc::DLC_EXTRA_PK3_LIST_BUILD,
    dlc::DLC_INIT,
    dlc::DLC_WAIT_RELOAD_THINK,
    dlc::DLC_RELOAD,
    anglestransform::ANGLESTRANSFORM_APPLY,
    anglestransform::ANGLESTRANSFORM_MULTIPLY,
    anglestransform::ANGLESTRANSFORM_INVERT,
    anglestransform::ANGLESTRANSFORM_TURN_DIRECTION_FR,
    anglestransform::ANGLESTRANSFORM_RIGHT_DIVIDE,
    anglestransform::ANGLESTRANSFORM_NORMALIZE,
    anglestransform::ANGLESTRANSFORM_CANCEL_ROLL,
    anglestransform::ANGLESTRANSFORM_APPLY_TO_ANGLES,
    anglestransform::ANGLESTRANSFORM_APPLY_TO_VANGLES,
    anglestransform::ANGLESTRANSFORM_MULTIPLY_GET_POST_SHIFT,
    anglestransform::ANGLESTRANSFORM_PRE_POST_SHIFT_GET_POST_SHIFT,
    warpzone::WARPZONE_ACCUMULATOR_CLEAR,
    warpzone::WARPZONE_ACCUMULATOR_ADD_TRANSFORM,
    warpzone::WARPZONE_ACCUMULATOR_ADD,
    warpzone::WARPZONE_CAMERA_TRANSFORM,
    warpzone::WARPZONE_SETUP,
    warpzone::WARPZONE_PLANE_DIST,
    warpzone::WARPZONE_TARGET_PLANE_DIST,
    warpzone::WARPZONE_TRANSFORM_ORIGIN_REAL,
    warpzone::WARPZONE_TRANSFORM_VELOCITY_REAL,
    warpzone::WARPZONE_TRANSFORM_ANGLES,
    warpzone::WARPZONE_TRANSFORM_VANGLES,
    warpzone::WARPZONE_UNTRANSFORM_ORIGIN_REAL,
    warpzone::WARPZONE_UNTRANSFORM_VELOCITY,
    warpzone::WARPZONE_UNTRANSFORM_ANGLES,
    warpzone::WARPZONE_UNTRANSFORM_VANGLES,
    warpzone::WARPZONE_BOX_TOUCHES_BRUSH_RECURSE,
    warpzone::WARPZONE_BOX_TOUCHES_BRUSH,
    warpzone::WARPZONE_FIND,
    warpzone::WARPZONE_MAKE_ALL_SOLID,
    warpzone::WARPZONE_MAKE_ALL_OTHER,
    warpzone::WARPZONE_TRACE_INIT_TRANSFORM,
    warpzone::WARPZONE_TRACE_ADD_TRANSFORM,
    warpzone::WARPZONE_TRACE_BOX_REAL,
    warpzone::WARPZONE_TRACE_LINE_REAL,
    warpzone::WARPZONE_TRAIL_PARTICLES_TRACE_CALLBACK,
    warpzone::WARPZONE_TRAIL_PARTICLES,
    warpzone::WARPZONE_TRACE_BOX_TROUGH_ZONE_REAL,
    warpzone::WARPZONE_SAVE_TRACE_GLOBALS,
    warpzone::WARPZONE_RESTORE_TRACE_GLOBALS,
    warpzone::WARPZONE_PROJECTILE_STORE,
    warpzone::WARZPONE_TELEPORT_PLAYER,
    warpzone::WARPZONE_TELEPORTED_SEND,
    warpzone::WARPZONE_TELEPORTED_CUSTOMIZE,
    warpzone::WARPZONE_ENTITY_ORIGIN_OFFSET,
    warpzone::WARPZONE_TELEPORT,
    warpzone::WARPZONE_SHADOW_CUSTOMIZEENTITY,
    warpzone::WARPZONE_SHADOW_THINK,
    warpzone::WARPZONE_SHADOW_EVENT_DAMAGE,
    warpzone::WARPZONE_TOUCH,
    warpzone::WARPZONE_PROJECTILE_IMPACT_CHECK,
    warpzone::WARPZONE_FIND_RADIUS_RECURSE,
    warpzone::WARPZONE_FIND_RADIUS_REAL,
    warpzone::WARPZONE_PLANE_AND_LINE_CROSS,
    warpzone::WARPZONE_TRACE_TRIANGLE_CALLBACK,
    warpzone::WARPZONE_TRACE_TRIANGLE,
    warpzone::WARPZONE_FIND_NEAREST_ORIGIN_REAL,
    warpzone::WARPZONE_FIND_NEAREST_ORIGIN_STUB,
    warpzone::WARPZONE_CHAIN_ADD,
    warpzone::WARPZONE_TRACE_LINE_TROUGH_ZONE_REAL,
    warpzone::WARPZONE_TRANSFORM_VELOCITY_STUB,
    warpzone::WARPZONE_TRACE_BOX_TROUGH_ZONE_STUB,
    warpzone::WARPZONE_TRACE_LINE_TROUGH_ZONE_STUB,
    warpzone::WARPZONE_DRAW_EFFECT_TRIANGLE_REAL,
    warpzone::WARPZONE_DRAW_EFFECT_TRIANGLE_STUB,
    warpzone::WARPZONE_INIT,
    warpzone::WARPZONE_ENABLE,
    warpzone::WARPZONE_SHUTDOWN,
    warpzone::WARPZONE_PROJECTILE_TOUCH_HANDLE,
    warpzone::WARPZONE_INIT_FIND_TARGET,
    warpzone::WARPZONE_POSITION_INIT_FIND_TARGET,
    warpzone::WARPZONE_INIT_UPDATE_TRANSFORM,
    warpzone::WARPZONE_INIT_FINALIZE_TRANSFORM,
    warpzone::WARPZONE_INIT_DELAYED,
    warpzone::WARPZONE_TRACE_TOSS_TROUGH_ZONE_REAL,
    warpzone::WARPZONE_TRACE_TOSS_REAL,
    warpzone::WARPZONE_TRACE_TOSS_STUB,
    warpzone::WARPZONE_DAMAGE_MODS_SET,
    warpzone::WARPZONE_REFSYS_GC,
    warpzone::WARPZONE_REFSYS_ADD,
    warpzone::WARPZONE_REFSYS_TRANSFORM_ORIGIN_REAL,
    warpzone::WARPZONE_REFSYS_TRANSFORM_VELOCITY_REAL,
    warpzone::WARPZONE_REFSYS_TRANSFORM_ANGLES_REAL,
    warpzone::WARPZONE_REFSYS_COPY_REAL,
    warpzone::WARPZONE_REFSYS_SPAWN_SAME_REFSYS_REAL,
    warpzone::WARPZONE_REFSYS_TRANSFORM_ANGLES_STUB,
    warpzone::WARPZONE_REFSYS_SPAWN_SAME_REFSYS_STUB,
    warpzone::WARPZONE_ENABLE_HOOK,
    warpzone::WARPZONE_INIT_HOOK,
    warpzone::WARPZONE_SHUTDOWN_HOOK,
    warpzone::WARPZONE_DLC_LOAD,
    warpzone::WARPZONE_SPAWN,
    warpzone::WARPZONE_POSITION_SPAWN,
    warpzone::WARPZONE_MOVE_OUT_OF_SOLID,
    weapons::WEAPON_TUBA_NOTE,
    weapons::WEAPON_TUBA_ATTACK,
    weapons::WEAPON_TUBA,
    weapons::WEAPON_HAGAR,
    weapons::WEAPON_ROCKETLAUNCHER,
    weapons::PROJECTILE_CHECK,
    weapons::PROJECTILE_PREMOVE,
    weapons::WEAPON_READY,
    weapons::WEAPON_RATE_FACTOR,
    weapons::WEAPON_RATE_FACTOR_FOR,
    weapons::WEAPON_SWITCH_FORCE,
    weapons::WEAPON_SHAKE,
    weapons::PROJECTILE_STICK,
    weapons::PROJECTILE_UPDATE_AFTER_TELEPORT,
    weapons::WEAPON_SWITCH,
    weapons::WEAPON_SETUP,
    weapons::WEAPON_CLEAR,
    weapons::WEAPON_GIVE,
    weapons::WEAPON_THROWABLE,
    weapons::WEAPON_CARRIED,
    weapons::WEAPON_SHOTORG_ADJUST,
    weapons::WEAPON_SHOTORG_ADJUSTFROMCLIENT,
    weapons::WEAPON_ATTACH_TO_SHOTORG,
    weapons::WEAYPON_CYCLE_GET,
    weapons::WEAPON_BEST,
    pickup::WEAPON_PICKUPEVALFUNC,
    pickup::COMMODITY_PICKUPEVALFUNC,
    init::ITEM_INIT,
    init::PHYSICS_INIT,
    init::PLAYER_INIT,
    init::WEAPON_INIT,
    init::WEAPON_REGISTER_WEAPONS,
    itemspawn::ITEM_ROCKETS_SPAWN,
    itemspawn::ITEM_BULLETS_SPAWN,
    itemspawn::ITEM_CELLS_SPAWN,
    itemspawn::ITEM_SHELLS_SPAWN,
    itemspawn::ITEM_ARMOR_SMALL_SPAWN,
    itemspawn::ITEM_ARMOR_MEDIUM_SPAWN,
    itemspawn::ITEM_ARMOR_BIG_SPAWN,
    itemspawn::ITEM_ARMOR_LARGE_SPAWN,
    itemspawn::ITEM_HEALTH_SMALL_SPAWN,
    itemspawn::ITEM_HEALTH_MEDIUM_SPAWN,
    itemspawn::ITEM_HEALTH_LARGE_SPAWN,
    itemspawn::ITEM_HEALTH_MEGA_SPAWN,
    itemspawn::ITEM_STRENGTH_SPAWN,
    itemspawn::ITEM_AKIMBO_SPAWN,
    itemspawn::ITEM_INVINCIBLE_SPAWN,
    itemspawn::ITEM_INVISIBILITY_SPAWN,
    itemspawn::ITEM_SPEED_SPAWN,
];

/// A float argument's slots.
/// QuakeC's `/` (`DIV_F`): 0 for a division by 0 (or -0), as the VM
/// gives, where Rust gives an infinity or NaN. Every division of the
/// rules by a value that is not a constant goes through it.
pub(super) fn qdiv(a: f32, b: f32) -> f32 {
    if b != 0.0 { a / b } else { 0.0 }
}

pub(super) fn arg(x: f32) -> [u32; 3] {
    [x.to_bits(), 0, 0]
}

/// An entity argument's slots.
pub(super) fn ent(e: u32) -> [u32; 3] {
    [e, 0, 0]
}

/// A vector argument's slots.
pub(super) fn vec3(v: [f32; 3]) -> [u32; 3] {
    v.map(f32::to_bits)
}

/// A float result's slots.
pub(super) fn float(x: f32) -> Option<[u32; 3]> {
    Some([x.to_bits(), 0, 0])
}

/// Each rule's mode from the settings.
pub fn set_modes(vm: &mut Vm, cvars: &Cvars) {
    let mode = match cvars.number("sv_rust_rules") as i32 {
        0 => RuleMode::QuakeC,
        2 => RuleMode::Compare,
        _ => RuleMode::Rust,
    };
    for state in &mut vm.rules {
        state.mode = if cvars.number(state.rule.cvar) == 0.0 { RuleMode::QuakeC } else { mode };
    }
}

/// The `rust_rules` listing: each rule, its mode and counts since the
/// map started, then those the program left to QuakeC.
pub fn listing(vm: &Vm) -> String {
    let mut text = String::new();
    for s in &vm.rules {
        let acts = matches!(s.rule.run, RuleRun::Acts(_));
        let mode = match s.mode {
            RuleMode::QuakeC => "QuakeC",
            RuleMode::Rust => "Rust",
            RuleMode::Compare if acts => "QuakeC (acts: checked in lockstep tests, not compared)",
            RuleMode::Compare => "compare",
        };
        text += &format!(
            "{} ({} {}): {mode}, {} calls, {} by Rust, {} differences, {} without a Rust result\n",
            s.rule.function,
            s.rule.cvar,
            if s.mode == RuleMode::QuakeC { 0 } else { 1 },
            s.calls,
            s.rust,
            s.mismatches,
            s.invalid
        );
    }
    for rule in RULES.iter().filter(|r| !vm.rules.iter().any(|s| s.rule.function == r.function)) {
        text += &format!("{}: QuakeC, not in this progs.dat or with other parameters\n", rule.function);
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Two rules for one function: only the last would run (the VM keeps
    /// one per function), the other never.
    #[test]
    fn one_rule_per_function() {
        let mut seen = std::collections::HashSet::new();
        let twice: Vec<&str> = RULES.iter().map(|r| r.function).filter(|f| !seen.insert(*f)).collect();
        assert!(twice.is_empty(), "two rules for {twice:?}");
    }

    #[test]
    fn every_rule_has_its_cvar() {
        let known = |name: &str| crate::engine_cvars::ENGINE_CVARS.iter().any(|c| c.0 == name);
        assert!(known("sv_rust_rules"));
        for rule in RULES {
            assert!(known(rule.cvar), "{} has no cvar {}", rule.function, rule.cvar);
        }
    }

    /// Rexuiz's own `progs.dat`, or the one in `REXUIZ_TEST_PROGS`
    /// (`build-progs.sh`), its rules installed: all of them on the
    /// latter, the submodule's; an older release may keep some in
    /// QuakeC (their tests then skipped).
    fn rexuiz_vm() -> Vm {
        let home = std::env::var("HOME").unwrap();
        let mut vfs = rexuiz_assets::vfs::Vfs::new();
        vfs.mount_game_dir(std::path::Path::new(&format!("{home}/Rexuiz/data"))).unwrap();
        let built = std::env::var_os("REXUIZ_TEST_PROGS");
        if let Some(dir) = &built {
            vfs.mount_game_dir(std::path::Path::new(dir)).unwrap();
        }
        let progs = crate::progs::Progs::parse(&vfs.read("progs.dat").expect("progs.dat")).unwrap();
        let mut vm = Vm::new(progs, crate::offsets::ENGINE_FIELDS, crate::offsets::ENGINE_GLOBALS, 16);
        let left = vm.install_rules(RULES);
        assert!(left.iter().all(|(_, why)| built.is_none() && why.starts_with("its QuakeC code")), "rules left to QuakeC: {left:?}");
        vm
    }

    /// Rule `name` against its QuakeC, the arguments `args` (floats or
    /// entity numbers, one slot each) set as the callers set them: the
    /// same bits.
    fn same_as_quakec(vm: &mut Vm, name: &str, args: &[u32]) {
        let Some(i) = vm.rules.iter().position(|r| r.rule.function == name) else {
            eprintln!("{name}: left to QuakeC by this program, not compared");
            return;
        };
        let f = vm.rules[i].function;
        for (k, &a) in args.iter().enumerate() {
            let at = if k < 8 { OFS_PARM0 + k * 3 } else { vm.progs.global(&format!("EXTPARM#{}", k - 8)).unwrap().ofs as usize };
            vm.globals[at] = a;
        }
        let rust = vm.rule_result(i).expect("a Rust result")[0];
        // The QuakeC alone, the functions it calls included.
        let modes: Vec<RuleMode> = vm.rules.iter().map(|r| r.mode).collect();
        vm.rules.iter_mut().for_each(|r| r.mode = RuleMode::QuakeC);
        vm.execute(f, &mut NoBuiltins).unwrap();
        vm.rules.iter_mut().zip(modes).for_each(|(r, m)| r.mode = m);
        assert_eq!(rust, vm.globals[OFS_RETURN], "{name}{args:?}: Rust {}, QuakeC {}", f32::from_bits(rust), vm.float(OFS_RETURN));
    }

    #[test]
    #[ignore = "needs the Rexuiz data in ~/Rexuiz/data"]
    fn rot_regen_gives_the_quakec_results() {
        let mut vm = rexuiz_vm();
        let values = [-5.0, 0.0, 0.1, 1.0, 24.9, 25.0, 74.8, 99.76, 99.8, 100.0, 100.2, 100.25, 120.0, 150.0, 199.9, 250.0, 1000.0];
        let rates = [(0.0, 0.0), (0.1, 0.0), (0.005, 0.0), (0.1, 1.0), (0.0, 4.5), (2.0, 0.0)];
        let times = [0.0, 0.0078125, 0.0333, 0.05, 1.0];
        let mut tried = 0;
        for &current in &values {
            for &(factor, linear) in &rates {
                for &t in &times {
                    for &(regen_t, rot_t) in &[(t, t), (t, 0.0), (0.0, t)] {
                        let args: [f32; 10] = [current, 100.0, factor, linear, regen_t, 100.0 + linear * 10.0, factor, linear, rot_t, 200.0];
                        same_as_quakec(&mut vm, "player_calc_rot_regen", &args.map(f32::to_bits));
                        tried += 1;
                    }
                }
            }
        }
        assert_eq!(tried, 1530);
    }

    #[test]
    #[ignore = "needs the Rexuiz data in ~/Rexuiz/data"]
    fn damage_rules_give_the_quakec_results() {
        let mut vm = rexuiz_vm();
        let field = |vm: &Vm, name: &str| vm.progs.field(name).unwrap().ofs;
        let global = |vm: &Vm, name: &str| vm.progs.global(name).unwrap().ofs as usize;
        let (team, buffs) = (field(&vm, "team"), field(&vm, "effective_buffs"));
        // Entities 1 to 3: teams 5, 5, 14.
        for (e, t) in [(1, 5.0), (2, 5.0), (3, 14.0)] {
            vm.set_field_float(e, team, t);
        }
        for teams in [0.0, 1.0, -0.0] {
            let at = global(&vm, "team_teams");
            vm.globals[at] = f32::to_bits(teams);
            for a in 1..4u32 {
                for b in 1..4u32 {
                    same_as_quakec(&mut vm, "team_is_different_teams", &[a, b]);
                }
            }
        }
        for (name, value) in [("g_buffs_tenacity_takedamage", 0.6), ("g_buffs_tenacity_takedamage_aoe", 0.35), ("g_buffs_tenacity_takedamage_self", 0.8)] {
            let at = global(&vm, name);
            vm.globals[at] = f32::to_bits(value);
        }
        let deathtypes = [0.0, 3.0, 3.0 + 512.0, 99.0, 100.0, 105.0, 113.0, 114.0, 105.0 + 256.0, 9999.0, 10000.0, 10021.0, 10022.0, 10023.0, 10021.0 + 512.0];
        for b in [0.0, 128.0, 127.0, 128.0 + 1.0 + 4096.0, 32767.0] {
            vm.set_field_float(1, buffs, b);
            for attacker in [1u32, 2] {
                for &dt in &deathtypes {
                    for damage in [0.0f32, 1.0, 37.5, 100.0] {
                        same_as_quakec(&mut vm, "rm_buffs_tenacity_damage", &[1, attacker, damage.to_bits(), f32::to_bits(dt)]);
                    }
                }
            }
        }
    }

    #[test]
    #[ignore = "needs the Rexuiz data in ~/Rexuiz/data"]
    fn weapon_rules_give_the_quakec_results() {
        let mut vm = rexuiz_vm();
        let field = |vm: &Vm, name: &str| vm.progs.field(name).unwrap().ofs;
        let global = |vm: &Vm, name: &str| vm.progs.global(name).unwrap().ofs as usize;
        let (owner, ghost, weapons, extra) = (field(&vm, "owner"), field(&vm, "akimbo_ghost"), field(&vm, "weapons"), field(&vm, "weapons_extra"));
        let (finished, crouch, abilities) = (field(&vm, "akimbo_finished"), field(&vm, "crouch"), field(&vm, "abilities"));
        let (table, dummy) = (global(&vm, "_weapon_info"), global(&vm, "weapon_info_dummy"));
        // Weapon infos 10 (laser), 11 (shotgun), 12 (an extra weapon at
        // the end); dummy 13. The rest of the table empty.
        for (k, e, w, x) in [(0, 10, 1.0, 0.0), (1, 11, 2.0, 0.0), (38, 12, 0.0, 524288.0)] {
            vm.globals[table + k] = e;
            vm.set_field_float(e, weapons, w);
            vm.set_field_float(e, extra, x);
        }
        // Player 1 with ghosts 2 and 3; 4 owned by 1 but no ghost; 5
        // owned by 4; 6 alone.
        let ents = [(1, 0, 2), (2, 1, 3), (3, 1, 0), (4, 1, 0), (5, 4, 0), (6, 0, 0)];
        for (e, o, g) in ents {
            vm.set_field_int(e, owner, o);
            vm.set_field_int(e, ghost, g);
        }
        let ids = [-1.0f32, -0.0, 0.0, 0.5, 1.0, 1.5, 2.0, 3.0, 37.9, 38.9, 39.0, 39.5, 40.0, f32::NAN, f32::INFINITY, f32::NEG_INFINITY];
        // Without the dummy, only ids that find an info: the QuakeC
        // would spawn the dummy.
        vm.globals[dummy] = 0;
        for id in [1.0f32, 1.5, 2.0, 2.9, 39.0] {
            same_as_quakec(&mut vm, "weapon_info", &[id.to_bits()]);
        }
        vm.globals[dummy] = 13;
        for &id in &ids {
            same_as_quakec(&mut vm, "weapon_info", &[id.to_bits()]);
        }
        for e in 0..8 {
            same_as_quakec(&mut vm, "akimbo_owner", &[e]);
            for deep in [0.0f32, 2.0, 3.0, 4.0, 10.0, f32::NAN] {
                same_as_quakec(&mut vm, "akimbo_ghost_get_if_exists", &[e, deep.to_bits()]);
            }
        }
        let g_akimbo_supported_weapons = global(&vm, "akimbo_supported_weapons");
        let time = global(&vm, "time");
        vm.globals[time] = 50.0f32.to_bits();
        for supported in [0.0f32, 1.0, 3.0] {
            vm.globals[g_akimbo_supported_weapons] = supported.to_bits();
            for (gw, gx) in [(0.0f32, 0.0f32), (2.0, 0.0), (0.0, 524288.0), (3.0, 524288.0)] {
                vm.set_field_float(2, weapons, gw);
                vm.set_field_float(2, extra, gx);
                for powered in [0.0f32, 50.0, 60.0] {
                    for e in [1, 2, 4, 6] {
                        vm.set_field_float(e, finished, powered);
                        for &wpn in &[0.0f32, 1.0, 2.0, 3.0, 39.0] {
                            for deep in [1.0f32, 2.0, 3.0, 4.0] {
                                same_as_quakec(&mut vm, "akimbo_weapon_have", &[e, wpn.to_bits(), deep.to_bits()]);
                            }
                        }
                    }
                }
            }
        }
        let g_weapon_melee_ability = global(&vm, "WEAPON_MELEE_ABILITY");
        let g_g_balance_melee_button_reload = global(&vm, "g_balance_melee_button_reload");
        let g_g_balance_melee_allow_crouched = global(&vm, "g_balance_melee_allow_crouched");
        let g_g_balance_melee = global(&vm, "g_balance_melee");
        let self_ = global(&vm, "self");
        vm.globals[g_weapon_melee_ability] = 4.0f32.to_bits();
        for (button, crouched, melee) in [(0.0f32, 0.0f32, 0.0f32), (1.0, 0.0, 1.0), (0.0, 1.0, 2.0), (1.0, 1.0, 0.0), (-0.0, 0.0, -0.0)] {
            vm.globals[g_g_balance_melee_button_reload] = button.to_bits();
            vm.globals[g_g_balance_melee_allow_crouched] = crouched.to_bits();
            vm.globals[g_g_balance_melee] = melee.to_bits();
            for (c, ab) in [(0.0f32, 0.0f32), (1.0, 4.0), (0.0, 5.0), (1.0, 3.0)] {
                vm.set_field_float(1, crouch, c);
                vm.set_field_float(1, abilities, ab);
                for s in [1, 2, 4, 6] {
                    vm.globals[self_] = s;
                    for reload in [0.0f32, 1.0, -0.0] {
                        same_as_quakec(&mut vm, "weapon_melee_possible", &[reload.to_bits()]);
                    }
                }
            }
        }
    }

    /// `min` and `max` (#94, #95), all the function calls.
    struct NoBuiltins;
    impl crate::vm::Builtins for NoBuiltins {
        fn call(&mut self, vm: &mut Vm, number: u32) -> anyhow::Result<()> {
            let (a, b) = (vm.parm_float(0), vm.parm_float(1));
            match number {
                94 => vm.set_return_float(if a < b { a } else { b }),
                95 => vm.set_return_float(if a > b { a } else { b }),
                n => anyhow::bail!("built-in #{n}"),
            }
            Ok(())
        }
    }
}
