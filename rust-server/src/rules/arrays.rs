//! The compiler's accessors of arrays (`name##GET`, `name##SET` for a
//! global array; `name##GETFP`, `name##SETF` for a per-entity one,
//! `.float name[N]`): weapons' and projectiles' tables, per-shot
//! counters, scores, votes, bans and more. Switched by
//! `sv_rust_field_arrays`.
//!
//! Each searches its element with `index < k` for `k` from 1 to `N - 1`
//! (see [`array_index`]): the integer part of a fraction, the first
//! below 1, the last past the end or for `NaN`. The elements are the
//! array's consecutive globals or fields (a vector's 3 apart), which is
//! checked from its first and last element's offsets: otherwise the
//! call is left to the QuakeC.

use crate::vm::{Rule, RuleEnv};
use rexuiz_game::quakec::array_index;

/// The element's offset from the first, or `None` when the array's
/// elements are not consecutive (`last` not `(len - 1) * step` after
/// `first`).
fn element(first: u32, last: u32, index: u32, len: usize, step: u32) -> Option<u32> {
    (last.wrapping_sub(first) == (len as u32 - 1) * step).then(|| array_index(f32::from_bits(index), len) as u32 * step)
}

/// `name##GET(index)`: a global array's element.
pub(super) fn global_get(env: &mut RuleEnv, a: &[[u32; 3]], len: usize) -> anyhow::Result<Option<[u32; 3]>> {
    let (first, last) = (env.global_ofs(0), env.global_ofs(1));
    let Some(k) = element(first as u32, last as u32, a[0][0], len, 1) else { return Ok(None) };
    Ok(Some([env.vm.globals[first + k as usize], 0, 0]))
}

/// `name##SET(index, value)`: a global array's element set.
pub(super) fn global_set(env: &mut RuleEnv, a: &[[u32; 3]], len: usize) -> anyhow::Result<Option<[u32; 3]>> {
    let (first, last) = (env.global_ofs(0), env.global_ofs(1));
    let Some(k) = element(first as u32, last as u32, a[0][0], len, 1) else { return Ok(None) };
    env.vm.globals[first + k as usize] = a[1][0];
    Ok(Some([env.vm.globals[0]; 3]))
}

/// `name##GETFP(index)`: a per-entity array's element as a field
/// reference.
pub(super) fn field_getfp(env: &mut RuleEnv, a: &[[u32; 3]], len: usize, step: u32) -> anyhow::Result<Option<[u32; 3]>> {
    let (first, last) = (env.field_ofs(0), env.field_ofs(1));
    let Some(k) = element(first, last, a[0][0], len, step) else { return Ok(None) };
    Ok(Some([first + k, 0, 0]))
}

/// `name##SETF(e, index, value)`: `e`'s element set (a vector's 3
/// slots).
pub(super) fn field_setf(env: &mut RuleEnv, a: &[[u32; 3]], len: usize, step: u32) -> anyhow::Result<Option<[u32; 3]>> {
    let (first, last) = (env.field_ofs(0), env.field_ofs(1));
    let Some(k) = element(first, last, a[1][0], len, step) else { return Ok(None) };
    for i in 0..step {
        env.set_field_by_ofs(a[0][0], first + k + i, a[2][i as usize])?;
    }
    Ok(Some([env.vm.globals[0]; 3]))
}

macro_rules! global_get_rule {
    ($rule:ident, $name:literal, $code:literal, $first:literal, $last:literal, $len:literal, $step:literal) => {
        pub(super) const $rule: Rule = Rule {
            function: $name,
            cvar: "sv_rust_field_arrays",
            code: $code,
            parms: &[1],
            returns: 1,
            fields: &[],
            globals: &[$first, $last],
            calls: &[],
            strings: &[],
            run: crate::vm::RuleRun::Acts({
                fn run(env: &mut RuleEnv, a: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
                    global_get(env, a, $len)
                }
                run
            }),
        };
    };
}

macro_rules! global_set_rule {
    ($rule:ident, $name:literal, $code:literal, $first:literal, $last:literal, $len:literal, $step:literal) => {
        pub(super) const $rule: Rule = Rule {
            function: $name,
            cvar: "sv_rust_field_arrays",
            code: $code,
            parms: &[1, 1],
            returns: 0,
            fields: &[],
            globals: &[$first, $last],
            calls: &[],
            strings: &[],
            run: crate::vm::RuleRun::Acts({
                fn run(env: &mut RuleEnv, a: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
                    global_set(env, a, $len)
                }
                run
            }),
        };
    };
}

macro_rules! field_getfp_rule {
    ($rule:ident, $name:literal, $code:literal, $first:literal, $last:literal, $len:literal, $step:literal) => {
        pub(super) const $rule: Rule = Rule {
            function: $name,
            cvar: "sv_rust_field_arrays",
            code: $code,
            parms: &[1],
            returns: 1,
            fields: &[$first, $last],
            globals: &[],
            calls: &[],
            strings: &[],
            run: crate::vm::RuleRun::Acts({
                fn run(env: &mut RuleEnv, a: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
                    field_getfp(env, a, $len, $step)
                }
                run
            }),
        };
    };
}

macro_rules! field_setf_rule {
    ($rule:ident, $name:literal, $code:literal, $first:literal, $last:literal, $len:literal, $step:literal) => {
        pub(super) const $rule: Rule = Rule {
            function: $name,
            cvar: "sv_rust_field_arrays",
            code: $code,
            parms: if $step == 3 { &[1, 1, 3] } else { &[1, 1, 1] },
            returns: 0,
            fields: &[$first, $last],
            globals: &[],
            calls: &[],
            strings: &[],
            run: crate::vm::RuleRun::Acts({
                fn run(env: &mut RuleEnv, a: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
                    field_setf(env, a, $len, $step)
                }
                run
            }),
        };
    };
}

global_get_rule!(WEAPON_INFO_GET, "_weapon_info##GET", 0x86dc7918435e5f5d, "_weapon_info", "_weapon_info[38]", 39, 1);
global_set_rule!(WEAPON_INFO_SET, "_weapon_info##SET", 0x4205a1bc41cfcfdb, "_weapon_info", "_weapon_info[38]", 39, 1);
global_get_rule!(ABILITY_INITIATORS_GET, "ability_initiators##GET", 0xa0d474d21677ef56, "ability_initiators", "ability_initiators[19]", 20, 1);
global_set_rule!(ABILITY_INITIATORS_SET, "ability_initiators##SET", 0x4eb876b3f8f8eb08, "ability_initiators", "ability_initiators[19]", 20, 1);
field_getfp_rule!(ACTUAL_DAMAGE_GETFP, "actual_damage##GETFP", 0xfd9846a6345b34aa, "actual_damage", "actual_damage[39]", 40, 1);
field_setf_rule!(ACTUAL_DAMAGE_SETF, "actual_damage##SETF", 0x7f7b57f611bce9b9, "actual_damage", "actual_damage[39]", 40, 1);
field_getfp_rule!(ANTILAG_ORIGINS_GETFP, "antilag_origins##GETFP", 0x842d7e6bca2df129, "antilag_origins", "antilag_origins[15]", 16, 3);
field_setf_rule!(ANTILAG_ORIGINS_SETF, "antilag_origins##SETF", 0x7d5e91b88c956002, "antilag_origins", "antilag_origins[15]", 16, 3);
global_get_rule!(ANTILAG_TIMES_GET, "antilag_times##GET", 0xa5871a7ce6e95270, "antilag_times", "antilag_times[15]", 16, 1);
global_set_rule!(ANTILAG_TIMES_SET, "antilag_times##SET", 0xbeb238c35e2d8f94, "antilag_times", "antilag_times[15]", 16, 1);
field_getfp_rule!(ATTACK_FINISHED_FOR_GETFP, "attack_finished_for##GETFP", 0xd6758a2ed0931742, "attack_finished_for", "attack_finished_for[39]", 40, 1);
field_setf_rule!(ATTACK_FINISHED_FOR_SETF, "attack_finished_for##SETF", 0x505fc57e064bd5f1, "attack_finished_for", "attack_finished_for[39]", 40, 1);
global_get_rule!(BAN_EXPIRE_GET, "ban_expire##GET", 0xbd70016d07b2051c, "ban_expire", "ban_expire[63]", 64, 1);
global_set_rule!(BAN_EXPIRE_SET, "ban_expire##SET", 0xa241fec60ddb8f4, "ban_expire", "ban_expire[63]", 64, 1);
global_get_rule!(BAN_IP_GET, "ban_ip##GET", 0x58dc279ba1d90e94, "ban_ip", "ban_ip[63]", 64, 1);
global_set_rule!(BAN_IP_SET, "ban_ip##SET", 0xb28453fe09c4b2ec, "ban_ip", "ban_ip[63]", 64, 1);
global_get_rule!(BAN_ONLINE_LIST_REQUEST_WAITING_GET, "ban_online_list_request_waiting##GET", 0xf3f75d44e93f646c, "ban_online_list_request_waiting", "ban_online_list_request_waiting[15]", 16, 1);
global_set_rule!(BAN_ONLINE_LIST_REQUEST_WAITING_SET, "ban_online_list_request_waiting##SET", 0xb1000820419b8dd0, "ban_online_list_request_waiting", "ban_online_list_request_waiting[15]", 16, 1);
global_get_rule!(BOT_CMD_PARM_TYPE_GET, "bot_cmd_parm_type##GET", 0x197bfc2914c1dec9, "bot_cmd_parm_type", "bot_cmd_parm_type[22]", 23, 1);
global_set_rule!(BOT_CMD_PARM_TYPE_SET, "bot_cmd_parm_type##SET", 0x4b0ec61bb2f0a14a, "bot_cmd_parm_type", "bot_cmd_parm_type[22]", 23, 1);
global_get_rule!(BOT_CMD_STRING_GET, "bot_cmd_string##GET", 0xdd8c557ff8be111d, "bot_cmd_string", "bot_cmd_string[22]", 23, 1);
global_set_rule!(BOT_CMD_STRING_SET, "bot_cmd_string##SET", 0x28d2d3c47864b928, "bot_cmd_string", "bot_cmd_string[22]", 23, 1);
field_getfp_rule!(BOT_PLACENAMES_GETFP, "bot_placenames##GETFP", 0x1706ae322dba60fb, "bot_placenames", "bot_placenames[3]", 4, 1);
field_setf_rule!(BOT_PLACENAMES_SETF, "bot_placenames##SETF", 0x92f74bdd8e7aa248, "bot_placenames", "bot_placenames[3]", 4, 1);
field_getfp_rule!(BOT_PLACES_GETFP, "bot_places##GETFP", 0x5ae7a12739279330, "bot_places", "bot_places[3]", 4, 1);
field_setf_rule!(BOT_PLACES_SETF, "bot_places##SETF", 0x3afab8b93f025f13, "bot_places", "bot_places[3]", 4, 1);
global_get_rule!(BOT_WEAPONS_CLOSE_GET, "bot_weapons_close##GET", 0x6b35718430fc2ada, "bot_weapons_close", "bot_weapons_close[39]", 40, 1);
global_set_rule!(BOT_WEAPONS_CLOSE_SET, "bot_weapons_close##SET", 0x45069d3963451022, "bot_weapons_close", "bot_weapons_close[39]", 40, 1);
global_get_rule!(BOT_WEAPONS_FAR_GET, "bot_weapons_far##GET", 0x1062bfc1577f9902, "bot_weapons_far", "bot_weapons_far[39]", 40, 1);
global_set_rule!(BOT_WEAPONS_FAR_SET, "bot_weapons_far##SET", 0x55e3d18eb5c54eba, "bot_weapons_far", "bot_weapons_far[39]", 40, 1);
global_get_rule!(BOT_WEAPONS_MID_GET, "bot_weapons_mid##GET", 0x88a9001d24899bfa, "bot_weapons_mid", "bot_weapons_mid[39]", 40, 1);
global_set_rule!(BOT_WEAPONS_MID_SET, "bot_weapons_mid##SET", 0x77baf017ebc5ba7a, "bot_weapons_mid", "bot_weapons_mid[39]", 40, 1);
field_getfp_rule!(BULLETS_FIRED_GETFP, "bullets_fired##GETFP", 0xf4a9b361a2a5aada, "bullets_fired", "bullets_fired[39]", 40, 1);
field_setf_rule!(BULLETS_FIRED_SETF, "bullets_fired##SETF", 0x6aaf3ad6c0b6659d, "bullets_fired", "bullets_fired[39]", 40, 1);
field_getfp_rule!(BULLETS_HIT_GETFP, "bullets_hit##GETFP", 0xba07c53a1a8b1eda, "bullets_hit", "bullets_hit[39]", 40, 1);
field_setf_rule!(BULLETS_HIT_SETF, "bullets_hit##SETF", 0x826d48d12ccb3b3d, "bullets_hit", "bullets_hit[39]", 40, 1);
global_get_rule!(CAMPAIGN_BOTS_GET, "campaign_bots##GET", 0x6a40fc16299c58e, "campaign_bots", "campaign_bots[63]", 64, 1);
global_set_rule!(CAMPAIGN_BOTS_SET, "campaign_bots##SET", 0x3439d9fd965158f2, "campaign_bots", "campaign_bots[63]", 64, 1);
global_get_rule!(CAMPAIGN_BOTSKILL_GET, "campaign_botskill##GET", 0xea8ab6949eb4e5d6, "campaign_botskill", "campaign_botskill[63]", 64, 1);
global_set_rule!(CAMPAIGN_BOTSKILL_SET, "campaign_botskill##SET", 0x67affbd6ae9ca4d2, "campaign_botskill", "campaign_botskill[63]", 64, 1);
global_get_rule!(CAMPAIGN_FRAGLIMIT_GET, "campaign_fraglimit##GET", 0xc5b01816c3d66f30, "campaign_fraglimit", "campaign_fraglimit[63]", 64, 1);
global_set_rule!(CAMPAIGN_FRAGLIMIT_SET, "campaign_fraglimit##SET", 0xe75f772ea5321618, "campaign_fraglimit", "campaign_fraglimit[63]", 64, 1);
global_get_rule!(CAMPAIGN_GAMETYPE_GET, "campaign_gametype##GET", 0xbb8f89405aea4856, "campaign_gametype", "campaign_gametype[63]", 64, 1);
global_set_rule!(CAMPAIGN_GAMETYPE_SET, "campaign_gametype##SET", 0xcb6c1cbb3cc931e2, "campaign_gametype", "campaign_gametype[63]", 64, 1);
global_get_rule!(CAMPAIGN_LONGDESC_GET, "campaign_longdesc##GET", 0x684e4ebcd241828e, "campaign_longdesc", "campaign_longdesc[63]", 64, 1);
global_set_rule!(CAMPAIGN_LONGDESC_SET, "campaign_longdesc##SET", 0x9ab51b9c4a30b52, "campaign_longdesc", "campaign_longdesc[63]", 64, 1);
global_get_rule!(CAMPAIGN_MAPNAME_GET, "campaign_mapname##GET", 0x43bae7a4d59739b8, "campaign_mapname", "campaign_mapname[63]", 64, 1);
global_set_rule!(CAMPAIGN_MAPNAME_SET, "campaign_mapname##SET", 0xa15e336796e41e78, "campaign_mapname", "campaign_mapname[63]", 64, 1);
global_get_rule!(CAMPAIGN_MUTATORS_GET, "campaign_mutators##GET", 0x113f8191e74c9c42, "campaign_mutators", "campaign_mutators[63]", 64, 1);
global_set_rule!(CAMPAIGN_MUTATORS_SET, "campaign_mutators##SET", 0xaf07a710231e10f6, "campaign_mutators", "campaign_mutators[63]", 64, 1);
global_get_rule!(CAMPAIGN_SHORTDESC_GET, "campaign_shortdesc##GET", 0x28cd0b5e8c54e698, "campaign_shortdesc", "campaign_shortdesc[63]", 64, 1);
global_set_rule!(CAMPAIGN_SHORTDESC_SET, "campaign_shortdesc##SET", 0x8462a6c940029008, "campaign_shortdesc", "campaign_shortdesc[63]", 64, 1);
global_get_rule!(CMD_LSMAPS2_REPLY_GET, "cmd_lsmaps2_reply##GET", 0xce982de51fc6c54a, "cmd_lsmaps2_reply", "cmd_lsmaps2_reply[3]", 4, 1);
global_set_rule!(CMD_LSMAPS2_REPLY_SET, "cmd_lsmaps2_reply##SET", 0x397aae726a930432, "cmd_lsmaps2_reply", "cmd_lsmaps2_reply[3]", 4, 1);
global_get_rule!(CMD_LSMAPS_REPLY_GET, "cmd_lsmaps_reply##GET", 0xdbc0cd462c12be26, "cmd_lsmaps_reply", "cmd_lsmaps_reply[3]", 4, 1);
global_set_rule!(CMD_LSMAPS_REPLY_SET, "cmd_lsmaps_reply##SET", 0x922e58edfb96c642, "cmd_lsmaps_reply", "cmd_lsmaps_reply[3]", 4, 1);
global_get_rule!(CMD_MAPLIST_REPLY_GET, "cmd_maplist_reply##GET", 0xad5cab13f13841e, "cmd_maplist_reply", "cmd_maplist_reply[3]", 4, 1);
global_set_rule!(CMD_MAPLIST_REPLY_SET, "cmd_maplist_reply##SET", 0xa9b2e211cb4e5dce, "cmd_maplist_reply", "cmd_maplist_reply[3]", 4, 1);
global_get_rule!(CMD_RECORDS_REPLY_GET, "cmd_records_reply##GET", 0xfe64dd7372ca6cba, "cmd_records_reply", "cmd_records_reply[31]", 32, 1);
global_set_rule!(CMD_RECORDS_REPLY_SET, "cmd_records_reply##SET", 0xbbe78cf23f557e, "cmd_records_reply", "cmd_records_reply[31]", 32, 1);
field_getfp_rule!(CVAR_CL_WEAPONPRIORITIES_GETFP, "cvar_cl_weaponpriorities##GETFP", 0x1988edb8735d1869, "cvar_cl_weaponpriorities", "cvar_cl_weaponpriorities[9]", 10, 1);
field_setf_rule!(CVAR_CL_WEAPONPRIORITIES_SETF, "cvar_cl_weaponpriorities##SETF", 0xa35fc245bb18f68c, "cvar_cl_weaponpriorities", "cvar_cl_weaponpriorities[9]", 10, 1);
global_get_rule!(CVAR_GAME_PREFIX_GET, "cvar_game_prefix##GET", 0x9468a74b048245ea, "cvar_game_prefix", "cvar_game_prefix[7]", 8, 1);
global_set_rule!(CVAR_GAME_PREFIX_SET, "cvar_game_prefix##SET", 0xce29da955c7521ec, "cvar_game_prefix", "cvar_game_prefix[7]", 8, 1);
global_get_rule!(CVAR_PROFILE_PREFIX_GET, "cvar_profile_prefix##GET", 0xbc2b22f4b3dd2c44, "cvar_profile_prefix", "cvar_profile_prefix[7]", 8, 1);
global_set_rule!(CVAR_PROFILE_PREFIX_SET, "cvar_profile_prefix##SET", 0xeadeab42943b53f6, "cvar_profile_prefix", "cvar_profile_prefix[7]", 8, 1);
global_get_rule!(G_BUFFS_REPLACEMENTS_GET, "g_buffs_replacements##GET", 0x3ae508d7072acd06, "g_buffs_replacements", "g_buffs_replacements[14]", 15, 1);
global_set_rule!(G_BUFFS_REPLACEMENTS_SET, "g_buffs_replacements##SET", 0x3ac2d615b2879d57, "g_buffs_replacements", "g_buffs_replacements[14]", 15, 1);
global_get_rule!(G_BUFFS_USED_GET, "g_buffs_used##GET", 0xa0471e34afa1feee, "g_buffs_used", "g_buffs_used[14]", 15, 1);
global_set_rule!(G_BUFFS_USED_SET, "g_buffs_used##SET", 0x3e414fdebda8a4ef, "g_buffs_used", "g_buffs_used[14]", 15, 1);
global_get_rule!(G_BUFFS_USED_DUAL_GET, "g_buffs_used_dual##GET", 0xd8a9091a597d2919, "g_buffs_used_dual", "g_buffs_used_dual[14]", 15, 1);
global_set_rule!(G_BUFFS_USED_DUAL_SET, "g_buffs_used_dual##SET", 0xdf888672606ab1f0, "g_buffs_used_dual", "g_buffs_used_dual[14]", 15, 1);
global_get_rule!(GAME_TYPE_VOTE_DESCRIPTIONS_GET, "game_type_vote_descriptions##GET", 0xed3e53372e7a5204, "game_type_vote_descriptions", "game_type_vote_descriptions[15]", 16, 1);
global_set_rule!(GAME_TYPE_VOTE_DESCRIPTIONS_SET, "game_type_vote_descriptions##SET", 0x40e64d3f09b5c3c0, "game_type_vote_descriptions", "game_type_vote_descriptions[15]", 16, 1);
global_get_rule!(GAME_TYPE_VOTE_PROFILES_GET, "game_type_vote_profiles##GET", 0xc1af85e459fa6588, "game_type_vote_profiles", "game_type_vote_profiles[15]", 16, 1);
global_set_rule!(GAME_TYPE_VOTE_PROFILES_SET, "game_type_vote_profiles##SET", 0x2045638c33582a24, "game_type_vote_profiles", "game_type_vote_profiles[15]", 16, 1);
global_get_rule!(GAME_TYPE_VOTE_TYPES_GET, "game_type_vote_types##GET", 0xb04b34244c67874e, "game_type_vote_types", "game_type_vote_types[15]", 16, 1);
global_set_rule!(GAME_TYPE_VOTE_TYPES_SET, "game_type_vote_types##SET", 0x38f9ba2f2b16aaaa, "game_type_vote_types", "game_type_vote_types[15]", 16, 1);
global_get_rule!(GAME_TYPE_VOTE_VOTES_GET, "game_type_vote_votes##GET", 0xc19aeb8dc037d702, "game_type_vote_votes", "game_type_vote_votes[15]", 16, 1);
global_set_rule!(GAME_TYPE_VOTE_VOTES_SET, "game_type_vote_votes##SET", 0x98b81fd1024bcf76, "game_type_vote_votes", "game_type_vote_votes[15]", 16, 1);
global_get_rule!(JB_TORTURE_THINKS_GET, "jb_torture_thinks##GET", 0x9c398fcabc0ed9fc, "jb_torture_thinks", "jb_torture_thinks[2]", 3, 1);
global_set_rule!(JB_TORTURE_THINKS_SET, "jb_torture_thinks##SET", 0xf38a3197a6e550c0, "jb_torture_thinks", "jb_torture_thinks[2]", 3, 1);
global_get_rule!(MAP_VOTE_MAPS_GET, "map_vote_maps##GET", 0xd1f4ac0fe8697244, "map_vote_maps", "map_vote_maps[9]", 10, 1);
global_set_rule!(MAP_VOTE_MAPS_SET, "map_vote_maps##SET", 0x3cdc2ca237430edf, "map_vote_maps", "map_vote_maps[9]", 10, 1);
global_get_rule!(MAP_VOTE_MAPS_SUGGESTED_GET, "map_vote_maps_suggested##GET", 0xd0d94f5f0dc73d50, "map_vote_maps_suggested", "map_vote_maps_suggested[9]", 10, 1);
global_set_rule!(MAP_VOTE_MAPS_SUGGESTED_SET, "map_vote_maps_suggested##SET", 0x7ac4167cb62c1d0b, "map_vote_maps_suggested", "map_vote_maps_suggested[9]", 10, 1);
global_get_rule!(MAP_VOTE_PICTURES_GET, "map_vote_pictures##GET", 0x8101bed8e5421568, "map_vote_pictures", "map_vote_pictures[9]", 10, 1);
global_set_rule!(MAP_VOTE_PICTURES_SET, "map_vote_pictures##SET", 0xd9f99ff62050710b, "map_vote_pictures", "map_vote_pictures[9]", 10, 1);
global_get_rule!(MAP_VOTE_SUGGESTIONS_GET, "map_vote_suggestions##GET", 0x3175d94b9075e85e, "map_vote_suggestions", "map_vote_suggestions[9]", 10, 1);
global_set_rule!(MAP_VOTE_SUGGESTIONS_SET, "map_vote_suggestions##SET", 0x3707335b3b47e7d, "map_vote_suggestions", "map_vote_suggestions[9]", 10, 1);
global_get_rule!(MAP_VOTE_VOTES_GET, "map_vote_votes##GET", 0x6858d8469923caf6, "map_vote_votes", "map_vote_votes[9]", 10, 1);
global_set_rule!(MAP_VOTE_VOTES_SET, "map_vote_votes##SET", 0xd15c80ac64be74bd, "map_vote_votes", "map_vote_votes[9]", 10, 1);
global_get_rule!(MASTERLIST_URIS_GET, "masterlist_uris##GET", 0xf75e9675640d819c, "masterlist_uris", "masterlist_uris[2]", 3, 1);
global_set_rule!(MASTERLIST_URIS_SET, "masterlist_uris##SET", 0xd2d9e65e9fb7de03, "masterlist_uris", "masterlist_uris[2]", 3, 1);
global_get_rule!(NET_LOG_TABLE_GET, "net_log_table##GET", 0x744f1dcaf6a37998, "net_log_table", "net_log_table[127]", 128, 1);
global_set_rule!(NET_LOG_TABLE_SET, "net_log_table##SET", 0x696ae4aec1efeefc, "net_log_table", "net_log_table[127]", 128, 1);
global_get_rule!(PROJECTILE_INFO_SIZES_GET, "projectile_info_sizes##GET", 0x8ba425745370c4ee, "projectile_info_sizes", "projectile_info_sizes[31]", 32, 1);
global_set_rule!(PROJECTILE_INFO_SIZES_SET, "projectile_info_sizes##SET", 0xeea47a605ea41de, "projectile_info_sizes", "projectile_info_sizes[31]", 32, 1);
global_get_rule!(PROJECTILE_INFO_TYPE_GET, "projectile_info_type##GET", 0x63fb1fb5a53df70e, "projectile_info_type", "projectile_info_type[31]", 32, 1);
global_set_rule!(PROJECTILE_INFO_TYPE_SET, "projectile_info_type##SET", 0x3dc2b06a06529a2a, "projectile_info_type", "projectile_info_type[31]", 32, 1);
global_get_rule!(RM_BUFFS_TEAMFOUND_GET, "rm_buffs_teamfound##GET", 0x1640e5f9b7c2d6ae, "rm_buffs_teamfound", "rm_buffs_teamfound[3]", 4, 1);
global_set_rule!(RM_BUFFS_TEAMFOUND_SET, "rm_buffs_teamfound##SET", 0x9632480cde13400e, "rm_buffs_teamfound", "rm_buffs_teamfound[3]", 4, 1);
global_get_rule!(RM_GAME_TYPE_VOTE_TYPES_GET, "rm_game_type_vote_types##GET", 0x97b1a85ca5beee0a, "rm_game_type_vote_types", "rm_game_type_vote_types[9]", 10, 1);
global_set_rule!(RM_GAME_TYPE_VOTE_TYPES_SET, "rm_game_type_vote_types##SET", 0xd50187ba630a9c4d, "rm_game_type_vote_types", "rm_game_type_vote_types[9]", 10, 1);
global_get_rule!(RM_GAME_TYPE_VOTE_VOTES_GET, "rm_game_type_vote_votes##GET", 0x9ff1284e6ce74ea2, "rm_game_type_vote_votes", "rm_game_type_vote_votes[9]", 10, 1);
global_set_rule!(RM_GAME_TYPE_VOTE_VOTES_SET, "rm_game_type_vote_votes##SET", 0x1d04743294c17b6d, "rm_game_type_vote_votes", "rm_game_type_vote_votes[9]", 10, 1);
global_get_rule!(SCORE_FLAGS_GET, "score_flags##GET", 0x4448ac27e9b4025e, "score_flags", "score_flags[19]", 20, 1);
global_set_rule!(SCORE_FLAGS_SET, "score_flags##SET", 0x32bc9f12ade29adc, "score_flags", "score_flags[19]", 20, 1);
global_get_rule!(SCORE_LABEL_GET, "score_label##GET", 0x1c9f6c51b76aae22, "score_label", "score_label[19]", 20, 1);
global_set_rule!(SCORE_LABEL_SET, "score_label##SET", 0xee0a2be3bbe23a6c, "score_label", "score_label[19]", 20, 1);
global_get_rule!(SCORE_TEAM_FLAGS_GET, "score_team_flags##GET", 0xefd63cdcc9c1f10, "score_team_flags", "score_team_flags[1]", 2, 1);
global_set_rule!(SCORE_TEAM_FLAGS_SET, "score_team_flags##SET", 0xebbcb6e62165a937, "score_team_flags", "score_team_flags[1]", 2, 1);
global_get_rule!(SCORE_TEAM_LABEL_GET, "score_team_label##GET", 0xa0c95f612eb53734, "score_team_label", "score_team_label[1]", 2, 1);
global_set_rule!(SCORE_TEAM_LABEL_SET, "score_team_label##SET", 0xabf8a4d84acc8f7f, "score_team_label", "score_team_label[1]", 2, 1);
global_get_rule!(SCORE_TEEM_KEEPERS_GET, "score_teem_keepers##GET", 0xc62d4f6e95fd3d96, "score_teem_keepers", "score_teem_keepers[15]", 16, 1);
global_set_rule!(SCORE_TEEM_KEEPERS_SET, "score_teem_keepers##SET", 0xb7a9b419317634a2, "score_teem_keepers", "score_teem_keepers[15]", 16, 1);
field_getfp_rule!(SCORES_GETFP, "scores##GETFP", 0xaef8115510a0e1f0, "scores", "scores[19]", 20, 1);
field_setf_rule!(SCORES_SETF, "scores##SETF", 0x3ba34414f9fff497, "scores", "scores[19]", 20, 1);
field_getfp_rule!(STATECHAIN_STACK_GETFP, "statechain_stack##GETFP", 0xe6cc81089bb21a46, "statechain_stack", "statechain_stack[15]", 16, 1);
field_setf_rule!(STATECHAIN_STACK_SETF, "statechain_stack##SETF", 0x7b3c83b3c9dd2cc5, "statechain_stack", "statechain_stack[15]", 16, 1);
global_get_rule!(SV_WALKIETALKIE_GET, "sv_walkietalkie##GET", 0x6c05c4c6e642898, "sv_walkietalkie", "sv_walkietalkie[9]", 10, 1);
global_set_rule!(SV_WALKIETALKIE_SET, "sv_walkietalkie##SET", 0x7a57b86723e9760f, "sv_walkietalkie", "sv_walkietalkie[9]", 10, 1);
global_get_rule!(TARGET_LOCATION_NEAREST_ENTITY_GET, "target_location_nearest_entity##GET", 0x6355ceb7a1acdbfe, "target_location_nearest_entity", "target_location_nearest_entity[3]", 4, 1);
global_set_rule!(TARGET_LOCATION_NEAREST_ENTITY_SET, "target_location_nearest_entity##SET", 0x607cea6067250aa4, "target_location_nearest_entity", "target_location_nearest_entity[3]", 4, 1);
global_get_rule!(TARGET_LOCATION_NEAREST_LENGTH_GET, "target_location_nearest_length##GET", 0xc962ca4e06cb15b0, "target_location_nearest_length", "target_location_nearest_length[3]", 4, 1);
global_set_rule!(TARGET_LOCATION_NEAREST_LENGTH_SET, "target_location_nearest_length##SET", 0x9d7e5ae7284f3e44, "target_location_nearest_length", "target_location_nearest_length[3]", 4, 1);
global_get_rule!(URI_HANDLERS_GET, "uri_handlers##GET", 0x34236705dbf7267e, "uri_handlers", "uri_handlers[31]", 32, 1);
global_set_rule!(URI_HANDLERS_SET, "uri_handlers##SET", 0x28e40371d352d152, "uri_handlers", "uri_handlers[31]", 32, 1);
global_get_rule!(WALKIETALKIE_BLOCK_GET, "walkietalkie_block##GET", 0xef1fb71090eaeba0, "walkietalkie_block", "walkietalkie_block[3]", 4, 1);
global_set_rule!(WALKIETALKIE_BLOCK_SET, "walkietalkie_block##SET", 0x90a4e321df54efc, "walkietalkie_block", "walkietalkie_block[3]", 4, 1);
global_get_rule!(WEAPON_EXTRA_AMMO_TYPE_GET, "weapon_extra_ammo_type##GET", 0x2d7772ff491efcc6, "weapon_extra_ammo_type", "weapon_extra_ammo_type[19]", 20, 1);
global_set_rule!(WEAPON_EXTRA_AMMO_TYPE_SET, "weapon_extra_ammo_type##SET", 0x581151fab3d080f8, "weapon_extra_ammo_type", "weapon_extra_ammo_type[19]", 20, 1);
field_getfp_rule!(WEAPON_EXTRA_CLIP_GETFP, "weapon_extra_clip##GETFP", 0x470dc52d3175c3e2, "weapon_extra_clip", "weapon_extra_clip[19]", 20, 1);
field_setf_rule!(WEAPON_EXTRA_CLIP_SETF, "weapon_extra_clip##SETF", 0xc3b73a11bd660eed, "weapon_extra_clip", "weapon_extra_clip[19]", 20, 1);
global_get_rule!(WEAPON_EXTRA_MAGAZINECAPACITY_GET, "weapon_extra_magazinecapacity##GET", 0x5b6e7c59cc53fc6a, "weapon_extra_magazinecapacity", "weapon_extra_magazinecapacity[19]", 20, 1);
global_set_rule!(WEAPON_EXTRA_MAGAZINECAPACITY_SET, "weapon_extra_magazinecapacity##SET", 0xb9f22bab152b6f6c, "weapon_extra_magazinecapacity", "weapon_extra_magazinecapacity[19]", 20, 1);
global_get_rule!(WEAPON_EXTRA_MODEL_GET, "weapon_extra_model##GET", 0xe71f5276c2a55e16, "weapon_extra_model", "weapon_extra_model[19]", 20, 1);
global_set_rule!(WEAPON_EXTRA_MODEL_SET, "weapon_extra_model##SET", 0x294287deec99b988, "weapon_extra_model", "weapon_extra_model[19]", 20, 1);
global_get_rule!(WEAPON_EXTRA_NAME_GET, "weapon_extra_name##GET", 0xd3bf6cf06bfd20de, "weapon_extra_name", "weapon_extra_name[19]", 20, 1);
global_set_rule!(WEAPON_EXTRA_NAME_SET, "weapon_extra_name##SET", 0xb980e972345cad5c, "weapon_extra_name", "weapon_extra_name[19]", 20, 1);
global_get_rule!(WEAPON_EXTRA_PRIMARY_AMMO_GET, "weapon_extra_primary_ammo##GET", 0x3af3576b62b3a882, "weapon_extra_primary_ammo", "weapon_extra_primary_ammo[19]", 20, 1);
global_set_rule!(WEAPON_EXTRA_PRIMARY_AMMO_SET, "weapon_extra_primary_ammo##SET", 0xc18b36b343ab9e64, "weapon_extra_primary_ammo", "weapon_extra_primary_ammo[19]", 20, 1);
global_get_rule!(WEAPON_EXTRA_PRIMARY_ANIMTIME_GET, "weapon_extra_primary_animtime##GET", 0x1afd86c6c757a576, "weapon_extra_primary_animtime", "weapon_extra_primary_animtime[19]", 20, 1);
global_set_rule!(WEAPON_EXTRA_PRIMARY_ANIMTIME_SET, "weapon_extra_primary_animtime##SET", 0x7208ecc95e642d28, "weapon_extra_primary_animtime", "weapon_extra_primary_animtime[19]", 20, 1);
global_get_rule!(WEAPON_EXTRA_PRIMARY_BOUNCES_GET, "weapon_extra_primary_bounces##GET", 0x93ffbd5b9b111faa, "weapon_extra_primary_bounces", "weapon_extra_primary_bounces[19]", 20, 1);
global_set_rule!(WEAPON_EXTRA_PRIMARY_BOUNCES_SET, "weapon_extra_primary_bounces##SET", 0xc4560a131a3632f4, "weapon_extra_primary_bounces", "weapon_extra_primary_bounces[19]", 20, 1);
global_get_rule!(WEAPON_EXTRA_PRIMARY_BURST_GET, "weapon_extra_primary_burst##GET", 0xd8996b3463e50f6e, "weapon_extra_primary_burst", "weapon_extra_primary_burst[19]", 20, 1);
global_set_rule!(WEAPON_EXTRA_PRIMARY_BURST_SET, "weapon_extra_primary_burst##SET", 0xf82447af8d7743b8, "weapon_extra_primary_burst", "weapon_extra_primary_burst[19]", 20, 1);
global_get_rule!(WEAPON_EXTRA_PRIMARY_DAMAGE_GET, "weapon_extra_primary_damage##GET", 0xc283a47e068f4612, "weapon_extra_primary_damage", "weapon_extra_primary_damage[19]", 20, 1);
global_set_rule!(WEAPON_EXTRA_PRIMARY_DAMAGE_SET, "weapon_extra_primary_damage##SET", 0xa8a1be9d1c4a2ad0, "weapon_extra_primary_damage", "weapon_extra_primary_damage[19]", 20, 1);
global_get_rule!(WEAPON_EXTRA_PRIMARY_EFFECT_GET, "weapon_extra_primary_effect##GET", 0x9db0f3278c4db6ea, "weapon_extra_primary_effect", "weapon_extra_primary_effect[19]", 20, 1);
global_set_rule!(WEAPON_EXTRA_PRIMARY_EFFECT_SET, "weapon_extra_primary_effect##SET", 0x1e1791d32bca3658, "weapon_extra_primary_effect", "weapon_extra_primary_effect[19]", 20, 1);
global_get_rule!(WEAPON_EXTRA_PRIMARY_FLASH_GET, "weapon_extra_primary_flash##GET", 0x6721c20662e52812, "weapon_extra_primary_flash", "weapon_extra_primary_flash[19]", 20, 1);
global_set_rule!(WEAPON_EXTRA_PRIMARY_FLASH_SET, "weapon_extra_primary_flash##SET", 0xa2b6c7fcd4ba9e4, "weapon_extra_primary_flash", "weapon_extra_primary_flash[19]", 20, 1);
global_get_rule!(WEAPON_EXTRA_PRIMARY_FORCE_GET, "weapon_extra_primary_force##GET", 0x60ef619b6affa612, "weapon_extra_primary_force", "weapon_extra_primary_force[19]", 20, 1);
global_set_rule!(WEAPON_EXTRA_PRIMARY_FORCE_SET, "weapon_extra_primary_force##SET", 0xc3f3523d4dce0ac4, "weapon_extra_primary_force", "weapon_extra_primary_force[19]", 20, 1);
global_get_rule!(WEAPON_EXTRA_PRIMARY_GRAVITY_GET, "weapon_extra_primary_gravity##GET", 0x49463daa364bf7ce, "weapon_extra_primary_gravity", "weapon_extra_primary_gravity[19]", 20, 1);
global_set_rule!(WEAPON_EXTRA_PRIMARY_GRAVITY_SET, "weapon_extra_primary_gravity##SET", 0x5d6635ec60b1f058, "weapon_extra_primary_gravity", "weapon_extra_primary_gravity[19]", 20, 1);
global_get_rule!(WEAPON_EXTRA_PRIMARY_HEADSHOTADDEDDAMAGE_GET, "weapon_extra_primary_headshotaddeddamage##GET", 0xc19660a46b4d677a, "weapon_extra_primary_headshotaddeddamage", "weapon_extra_primary_headshotaddeddamage[19]", 20, 1);
global_set_rule!(WEAPON_EXTRA_PRIMARY_HEADSHOTADDEDDAMAGE_SET, "weapon_extra_primary_headshotaddeddamage##SET", 0x7371244b79c3484c, "weapon_extra_primary_headshotaddeddamage", "weapon_extra_primary_headshotaddeddamage[19]", 20, 1);
global_get_rule!(WEAPON_EXTRA_PRIMARY_IMPACT_TYPE_GET, "weapon_extra_primary_impact_type##GET", 0x10ffffd80bf13a52, "weapon_extra_primary_impact_type", "weapon_extra_primary_impact_type[19]", 20, 1);
global_set_rule!(WEAPON_EXTRA_PRIMARY_IMPACT_TYPE_SET, "weapon_extra_primary_impact_type##SET", 0x4776dff48130e94, "weapon_extra_primary_impact_type", "weapon_extra_primary_impact_type[19]", 20, 1);
global_get_rule!(WEAPON_EXTRA_PRIMARY_LIFETIME_GET, "weapon_extra_primary_lifetime##GET", 0x73f0e7cc230e3446, "weapon_extra_primary_lifetime", "weapon_extra_primary_lifetime[19]", 20, 1);
global_set_rule!(WEAPON_EXTRA_PRIMARY_LIFETIME_SET, "weapon_extra_primary_lifetime##SET", 0xe97e6dd5ead07d5c, "weapon_extra_primary_lifetime", "weapon_extra_primary_lifetime[19]", 20, 1);
global_get_rule!(WEAPON_EXTRA_PRIMARY_MUZZLE_GET, "weapon_extra_primary_muzzle##GET", 0x681161934aed932a, "weapon_extra_primary_muzzle", "weapon_extra_primary_muzzle[19]", 20, 1);
global_set_rule!(WEAPON_EXTRA_PRIMARY_MUZZLE_SET, "weapon_extra_primary_muzzle##SET", 0x368db563941ab244, "weapon_extra_primary_muzzle", "weapon_extra_primary_muzzle[19]", 20, 1);
global_get_rule!(WEAPON_EXTRA_PRIMARY_RADIUS_GET, "weapon_extra_primary_radius##GET", 0xb1ee85c51404c0da, "weapon_extra_primary_radius", "weapon_extra_primary_radius[19]", 20, 1);
global_set_rule!(WEAPON_EXTRA_PRIMARY_RADIUS_SET, "weapon_extra_primary_radius##SET", 0x4c79f51ef67aa3c8, "weapon_extra_primary_radius", "weapon_extra_primary_radius[19]", 20, 1);
global_get_rule!(WEAPON_EXTRA_PRIMARY_RECOIL_GET, "weapon_extra_primary_recoil##GET", 0xba1f574f0d3bb4aa, "weapon_extra_primary_recoil", "weapon_extra_primary_recoil[19]", 20, 1);
global_set_rule!(WEAPON_EXTRA_PRIMARY_RECOIL_SET, "weapon_extra_primary_recoil##SET", 0x93bdb0d236b7dd7c, "weapon_extra_primary_recoil", "weapon_extra_primary_recoil[19]", 20, 1);
global_get_rule!(WEAPON_EXTRA_PRIMARY_REFIRE_GET, "weapon_extra_primary_refire##GET", 0xbf51296cfed3d62a, "weapon_extra_primary_refire", "weapon_extra_primary_refire[19]", 20, 1);
global_set_rule!(WEAPON_EXTRA_PRIMARY_REFIRE_SET, "weapon_extra_primary_refire##SET", 0x7d01aacc32f67360, "weapon_extra_primary_refire", "weapon_extra_primary_refire[19]", 20, 1);
global_get_rule!(WEAPON_EXTRA_PRIMARY_SHOTS_GET, "weapon_extra_primary_shots##GET", 0xb002fcf9faed6f6a, "weapon_extra_primary_shots", "weapon_extra_primary_shots[19]", 20, 1);
global_set_rule!(WEAPON_EXTRA_PRIMARY_SHOTS_SET, "weapon_extra_primary_shots##SET", 0x5eeffcdf09bf6c4, "weapon_extra_primary_shots", "weapon_extra_primary_shots[19]", 20, 1);
global_get_rule!(WEAPON_EXTRA_PRIMARY_SOUND_GET, "weapon_extra_primary_sound##GET", 0xfa7c517b77e830ce, "weapon_extra_primary_sound", "weapon_extra_primary_sound[19]", 20, 1);
global_set_rule!(WEAPON_EXTRA_PRIMARY_SOUND_SET, "weapon_extra_primary_sound##SET", 0xbce6b3de883bd410, "weapon_extra_primary_sound", "weapon_extra_primary_sound[19]", 20, 1);
global_get_rule!(WEAPON_EXTRA_PRIMARY_SPEED_GET, "weapon_extra_primary_speed##GET", 0x67ad43e4ecd8720e, "weapon_extra_primary_speed", "weapon_extra_primary_speed[19]", 20, 1);
global_set_rule!(WEAPON_EXTRA_PRIMARY_SPEED_SET, "weapon_extra_primary_speed##SET", 0x854b21819a7a5e28, "weapon_extra_primary_speed", "weapon_extra_primary_speed[19]", 20, 1);
global_get_rule!(WEAPON_EXTRA_PRIMARY_SPREAD_GET, "weapon_extra_primary_spread##GET", 0x2b6d2d095935d3c6, "weapon_extra_primary_spread", "weapon_extra_primary_spread[19]", 20, 1);
global_set_rule!(WEAPON_EXTRA_PRIMARY_SPREAD_SET, "weapon_extra_primary_spread##SET", 0xcf2cffb9e5cfca80, "weapon_extra_primary_spread", "weapon_extra_primary_spread[19]", 20, 1);
global_get_rule!(WEAPON_EXTRA_PRIMARY_TYPE_GET, "weapon_extra_primary_type##GET", 0x896342f8e264e9e, "weapon_extra_primary_type", "weapon_extra_primary_type[19]", 20, 1);
global_set_rule!(WEAPON_EXTRA_PRIMARY_TYPE_SET, "weapon_extra_primary_type##SET", 0xc01abfdd794c473c, "weapon_extra_primary_type", "weapon_extra_primary_type[19]", 20, 1);
global_get_rule!(WEAPON_EXTRA_PRIMARY_UP_GET, "weapon_extra_primary_up##GET", 0xa59872ec5f0e3ee2, "weapon_extra_primary_up", "weapon_extra_primary_up[19]", 20, 1);
global_set_rule!(WEAPON_EXTRA_PRIMARY_UP_SET, "weapon_extra_primary_up##SET", 0xfe3b7344c1e2bd2c, "weapon_extra_primary_up", "weapon_extra_primary_up[19]", 20, 1);
global_get_rule!(WEAPON_EXTRA_RELOADTIME_GET, "weapon_extra_reloadtime##GET", 0xa36cd9f3b16cf4fe, "weapon_extra_reloadtime", "weapon_extra_reloadtime[19]", 20, 1);
global_set_rule!(WEAPON_EXTRA_RELOADTIME_SET, "weapon_extra_reloadtime##SET", 0x1c8c9f99c215561c, "weapon_extra_reloadtime", "weapon_extra_reloadtime[19]", 20, 1);
global_get_rule!(WEAPON_EXTRA_SECONDARY_AMMO_GET, "weapon_extra_secondary_ammo##GET", 0x65f967b299c0aa52, "weapon_extra_secondary_ammo", "weapon_extra_secondary_ammo[19]", 20, 1);
global_set_rule!(WEAPON_EXTRA_SECONDARY_AMMO_SET, "weapon_extra_secondary_ammo##SET", 0x790dde138f251da0, "weapon_extra_secondary_ammo", "weapon_extra_secondary_ammo[19]", 20, 1);
global_get_rule!(WEAPON_EXTRA_SECONDARY_ANIMTIME_GET, "weapon_extra_secondary_animtime##GET", 0xa7587d91e7c1cd0e, "weapon_extra_secondary_animtime", "weapon_extra_secondary_animtime[19]", 20, 1);
global_set_rule!(WEAPON_EXTRA_SECONDARY_ANIMTIME_SET, "weapon_extra_secondary_animtime##SET", 0x3bb7204a0469268c, "weapon_extra_secondary_animtime", "weapon_extra_secondary_animtime[19]", 20, 1);
global_get_rule!(WEAPON_EXTRA_SECONDARY_BOUNCES_GET, "weapon_extra_secondary_bounces##GET", 0x55b3b1987d4df206, "weapon_extra_secondary_bounces", "weapon_extra_secondary_bounces[19]", 20, 1);
global_set_rule!(WEAPON_EXTRA_SECONDARY_BOUNCES_SET, "weapon_extra_secondary_bounces##SET", 0x9702c513b096dff8, "weapon_extra_secondary_bounces", "weapon_extra_secondary_bounces[19]", 20, 1);
global_get_rule!(WEAPON_EXTRA_SECONDARY_BURST_GET, "weapon_extra_secondary_burst##GET", 0x5bd08403a42fc672, "weapon_extra_secondary_burst", "weapon_extra_secondary_burst[19]", 20, 1);
global_set_rule!(WEAPON_EXTRA_SECONDARY_BURST_SET, "weapon_extra_secondary_burst##SET", 0xa4a921bd1314b6c, "weapon_extra_secondary_burst", "weapon_extra_secondary_burst[19]", 20, 1);
global_get_rule!(WEAPON_EXTRA_SECONDARY_DAMAGE_GET, "weapon_extra_secondary_damage##GET", 0x37c73a5d49078932, "weapon_extra_secondary_damage", "weapon_extra_secondary_damage[19]", 20, 1);
global_set_rule!(WEAPON_EXTRA_SECONDARY_DAMAGE_SET, "weapon_extra_secondary_damage##SET", 0xf4fb690831c1ed04, "weapon_extra_secondary_damage", "weapon_extra_secondary_damage[19]", 20, 1);
global_get_rule!(WEAPON_EXTRA_SECONDARY_EFFECT_GET, "weapon_extra_secondary_effect##GET", 0x4ae6449f6aba234a, "weapon_extra_secondary_effect", "weapon_extra_secondary_effect[19]", 20, 1);
global_set_rule!(WEAPON_EXTRA_SECONDARY_EFFECT_SET, "weapon_extra_secondary_effect##SET", 0xded6027711cd2ba4, "weapon_extra_secondary_effect", "weapon_extra_secondary_effect[19]", 20, 1);
global_get_rule!(WEAPON_EXTRA_SECONDARY_FLASH_GET, "weapon_extra_secondary_flash##GET", 0x54bd455b78c51436, "weapon_extra_secondary_flash", "weapon_extra_secondary_flash[19]", 20, 1);
global_set_rule!(WEAPON_EXTRA_SECONDARY_FLASH_SET, "weapon_extra_secondary_flash##SET", 0x6d3a43a98142ea0, "weapon_extra_secondary_flash", "weapon_extra_secondary_flash[19]", 20, 1);
global_get_rule!(WEAPON_EXTRA_SECONDARY_FORCE_GET, "weapon_extra_secondary_force##GET", 0x2d0b62f9f191cfde, "weapon_extra_secondary_force", "weapon_extra_secondary_force[19]", 20, 1);
global_set_rule!(WEAPON_EXTRA_SECONDARY_FORCE_SET, "weapon_extra_secondary_force##SET", 0xa40640da89f5de48, "weapon_extra_secondary_force", "weapon_extra_secondary_force[19]", 20, 1);
global_get_rule!(WEAPON_EXTRA_SECONDARY_GRAVITY_GET, "weapon_extra_secondary_gravity##GET", 0x4f74db9387979732, "weapon_extra_secondary_gravity", "weapon_extra_secondary_gravity[19]", 20, 1);
global_set_rule!(WEAPON_EXTRA_SECONDARY_GRAVITY_SET, "weapon_extra_secondary_gravity##SET", 0x325c2ef7a25aba5c, "weapon_extra_secondary_gravity", "weapon_extra_secondary_gravity[19]", 20, 1);
global_get_rule!(WEAPON_EXTRA_SECONDARY_HEADSHOTADDEDDAMAGE_GET, "weapon_extra_secondary_headshotaddeddamage##GET", 0x7e7639257a4d98fe, "weapon_extra_secondary_headshotaddeddamage", "weapon_extra_secondary_headshotaddeddamage[19]", 20, 1);
global_set_rule!(WEAPON_EXTRA_SECONDARY_HEADSHOTADDEDDAMAGE_SET, "weapon_extra_secondary_headshotaddeddamage##SET", 0x41744bf3febc2840, "weapon_extra_secondary_headshotaddeddamage", "weapon_extra_secondary_headshotaddeddamage[19]", 20, 1);
global_get_rule!(WEAPON_EXTRA_SECONDARY_IMPACT_TYPE_GET, "weapon_extra_secondary_impact_type##GET", 0x5aef2f2b062d8afe, "weapon_extra_secondary_impact_type", "weapon_extra_secondary_impact_type[19]", 20, 1);
global_set_rule!(WEAPON_EXTRA_SECONDARY_IMPACT_TYPE_SET, "weapon_extra_secondary_impact_type##SET", 0x2d5beb3267709268, "weapon_extra_secondary_impact_type", "weapon_extra_secondary_impact_type[19]", 20, 1);
global_get_rule!(WEAPON_EXTRA_SECONDARY_LIFETIME_GET, "weapon_extra_secondary_lifetime##GET", 0xaaad00be635974ce, "weapon_extra_secondary_lifetime", "weapon_extra_secondary_lifetime[19]", 20, 1);
global_set_rule!(WEAPON_EXTRA_SECONDARY_LIFETIME_SET, "weapon_extra_secondary_lifetime##SET", 0xde86ba91662d9ab8, "weapon_extra_secondary_lifetime", "weapon_extra_secondary_lifetime[19]", 20, 1);
global_get_rule!(WEAPON_EXTRA_SECONDARY_MUZZLE_GET, "weapon_extra_secondary_muzzle##GET", 0x5fd97ca08b74f75a, "weapon_extra_secondary_muzzle", "weapon_extra_secondary_muzzle[19]", 20, 1);
global_set_rule!(WEAPON_EXTRA_SECONDARY_MUZZLE_SET, "weapon_extra_secondary_muzzle##SET", 0x4a9ef653a7b32928, "weapon_extra_secondary_muzzle", "weapon_extra_secondary_muzzle[19]", 20, 1);
global_get_rule!(WEAPON_EXTRA_SECONDARY_RADIUS_GET, "weapon_extra_secondary_radius##GET", 0x41313e8e0b0c277a, "weapon_extra_secondary_radius", "weapon_extra_secondary_radius[19]", 20, 1);
global_set_rule!(WEAPON_EXTRA_SECONDARY_RADIUS_SET, "weapon_extra_secondary_radius##SET", 0x2a1975cc19cc3b2c, "weapon_extra_secondary_radius", "weapon_extra_secondary_radius[19]", 20, 1);
global_get_rule!(WEAPON_EXTRA_SECONDARY_RECOIL_GET, "weapon_extra_secondary_recoil##GET", 0xa8203a6cc90603ca, "weapon_extra_secondary_recoil", "weapon_extra_secondary_recoil[19]", 20, 1);
global_set_rule!(WEAPON_EXTRA_SECONDARY_RECOIL_SET, "weapon_extra_secondary_recoil##SET", 0xdc92be509ba4adb8, "weapon_extra_secondary_recoil", "weapon_extra_secondary_recoil[19]", 20, 1);
global_get_rule!(WEAPON_EXTRA_SECONDARY_REFIRE_GET, "weapon_extra_secondary_refire##GET", 0x612020a92bcd492, "weapon_extra_secondary_refire", "weapon_extra_secondary_refire[19]", 20, 1);
global_set_rule!(WEAPON_EXTRA_SECONDARY_REFIRE_SET, "weapon_extra_secondary_refire##SET", 0x9b9882efe3dfca3c, "weapon_extra_secondary_refire", "weapon_extra_secondary_refire[19]", 20, 1);
global_get_rule!(WEAPON_EXTRA_SECONDARY_SHOTS_GET, "weapon_extra_secondary_shots##GET", 0x5ff88b9cceb3a5e6, "weapon_extra_secondary_shots", "weapon_extra_secondary_shots[19]", 20, 1);
global_set_rule!(WEAPON_EXTRA_SECONDARY_SHOTS_SET, "weapon_extra_secondary_shots##SET", 0xa845accdb42e5468, "weapon_extra_secondary_shots", "weapon_extra_secondary_shots[19]", 20, 1);
global_get_rule!(WEAPON_EXTRA_SECONDARY_SOUND_GET, "weapon_extra_secondary_sound##GET", 0xe7ee9d24b8ab8e32, "weapon_extra_secondary_sound", "weapon_extra_secondary_sound[19]", 20, 1);
global_set_rule!(WEAPON_EXTRA_SECONDARY_SOUND_SET, "weapon_extra_secondary_sound##SET", 0xda519881cc230cf4, "weapon_extra_secondary_sound", "weapon_extra_secondary_sound[19]", 20, 1);
global_get_rule!(WEAPON_EXTRA_SECONDARY_SPEED_GET, "weapon_extra_secondary_speed##GET", 0x3cc26a874198c0aa, "weapon_extra_secondary_speed", "weapon_extra_secondary_speed[19]", 20, 1);
global_set_rule!(WEAPON_EXTRA_SECONDARY_SPEED_SET, "weapon_extra_secondary_speed##SET", 0x9933cc775feb0064, "weapon_extra_secondary_speed", "weapon_extra_secondary_speed[19]", 20, 1);
global_get_rule!(WEAPON_EXTRA_SECONDARY_SPREAD_GET, "weapon_extra_secondary_spread##GET", 0xc12cbb21948fc7a6, "weapon_extra_secondary_spread", "weapon_extra_secondary_spread[19]", 20, 1);
global_set_rule!(WEAPON_EXTRA_SECONDARY_SPREAD_SET, "weapon_extra_secondary_spread##SET", 0x2c19d0dc93f2d8c, "weapon_extra_secondary_spread", "weapon_extra_secondary_spread[19]", 20, 1);
global_get_rule!(WEAPON_EXTRA_SECONDARY_TYPE_GET, "weapon_extra_secondary_type##GET", 0x30664bd7eeb8678e, "weapon_extra_secondary_type", "weapon_extra_secondary_type[19]", 20, 1);
global_set_rule!(WEAPON_EXTRA_SECONDARY_TYPE_SET, "weapon_extra_secondary_type##SET", 0x2f8e524ce8c03328, "weapon_extra_secondary_type", "weapon_extra_secondary_type[19]", 20, 1);
global_get_rule!(WEAPON_EXTRA_SECONDARY_UP_GET, "weapon_extra_secondary_up##GET", 0x227a2ba203805162, "weapon_extra_secondary_up", "weapon_extra_secondary_up[19]", 20, 1);
global_set_rule!(WEAPON_EXTRA_SECONDARY_UP_SET, "weapon_extra_secondary_up##SET", 0xfb2073ee188b6a48, "weapon_extra_secondary_up", "weapon_extra_secondary_up[19]", 20, 1);

