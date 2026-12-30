//! Match flow helpers: the scores registered (`server/score.qc`), the
//! winners marked (`server/world.qc`), a team's players spawned and its
//! note (`server/team.qc`), a game type's settings
//! (`server/game/type.qc`), switched by `sv_rust_score_helpers`; and the
//! warmup (`server/warmup.qc`), switched by `sv_rust_warmup_rules`.

use super::antilag::next_player;
use super::{arg, ent};
use crate::vm::{Rule, RuleEnv, RuleRun, Vm};
use rexuiz_game::quakec::{bitand, bitor, max};

/// A void rule's return: the QuakeC's `OFS_RETURN` left as it was.
macro_rules! void {
    ($env:expr) => {
        Ok(Some([$env.vm.globals[0]; 3]))
    };
}

/// `SCORE_FLAG_SORT_PRIO_MASK` and `SCORE_FLAG_SORT_PRIO_PRIMARY`:
/// constants the program folds.
const SORT_PRIO_MASK: i32 = 12;
const SORT_PRIO_PRIMARY: f32 = 8.0;

/// `score_register(label, scoreflags)` (`server/score.qc`): a player
/// score column registered under `label` with its flags (the primary
/// one also kept as `score_primary`, its field, and
/// `score_flags_primary`); its index returned. More than
/// `SCORE_FILEDS_MAX` (20) is an error. Switched by
/// `sv_rust_score_helpers`.
pub(super) const SCORE_REGISTER: Rule = Rule {
    function: "score_register",
    cvar: "sv_rust_score_helpers",
    code: 0x3f87e8ab5eb7fdbe,
    parms: &[1, 1],
    returns: 1,
    fields: &[],
    globals: &["score_registered", ".score_primary", "score_flags_primary"],
    calls: &["error", "score_label##SET", "score_flags##SET", "scores##GETFP"],
    strings: &["Scores overflow!"],
    run: RuleRun::Acts(|env, a| {
        const MAX: f32 = 20.0;
        if env.global_float(0) >= MAX {
            env.call(0, &[env.string(0)])?;
        }
        let n = [env.global(0), 0, 0];
        env.call(1, &[n, a[0]])?;
        env.call(2, &[n, a[1]])?;
        let flags = f32::from_bits(a[1][0]);
        if bitand(flags, SORT_PRIO_MASK) == SORT_PRIO_PRIMARY {
            let field = env.call(3, &[n])?[0];
            env.set_global(1, field);
            env.set_global(2, a[1][0]);
        }
        env.set_global_float(0, env.global_float(0) + 1.0);
        Ok(Some(arg(env.global_float(0) - 1.0)))
    }),
};

/// `score_register_team_score(label, scoreflags)` (`server/score.qc`):
/// a team score column registered, as `score_register` (the primary one
/// kept as `score_team_primary`, read from the players' `scores` array
/// as the QuakeC does, and `score_team_primary_scorefield`). More than
/// `SCORE_TEAM_FIELDS_MAX` (2) is an error. Switched by
/// `sv_rust_score_helpers`.
pub(super) const SCORE_REGISTER_TEAM_SCORE: Rule = Rule {
    function: "score_register_team_score",
    cvar: "sv_rust_score_helpers",
    code: 0x6c5c0f0149c21ef2,
    parms: &[1, 1],
    returns: 1,
    fields: &[],
    globals: &["score_team_registered", ".score_team_primary", "score_team_primary_scorefield", "score_team_flags_primary"],
    calls: &["error", "score_team_label##SET", "score_team_flags##SET", "scores##GETFP"],
    strings: &["Team scores overflow!"],
    run: RuleRun::Acts(|env, a| {
        const MAX: f32 = 2.0;
        if env.global_float(0) >= MAX {
            env.call(0, &[env.string(0)])?;
        }
        let n = [env.global(0), 0, 0];
        env.call(1, &[n, a[0]])?;
        env.call(2, &[n, a[1]])?;
        let flags = f32::from_bits(a[1][0]);
        if bitand(flags, SORT_PRIO_MASK) == SORT_PRIO_PRIMARY {
            let field = env.call(3, &[n])?[0];
            env.set_global(1, field);
            env.set_global(2, n[0]);
            env.set_global(3, a[1][0]);
        }
        env.set_global_float(0, env.global_float(0) + 1.0);
        Ok(Some(arg(env.global_float(0) - 1.0)))
    }),
};

/// `score_basics(sprio, stprio, score_enabled)` (`server/score.qc`):
/// the score columns every game has: all labels and flags cleared, then
/// team, the team score (with `score_enabled`), kills and suicides
/// (unless `player_independent`), deaths (lower is better), the score
/// (with `score_enabled`) and on RM servers the play time. Switched by
/// `sv_rust_score_helpers`.
pub(super) const SCORE_BASICS: Rule = Rule {
    function: "score_basics",
    cvar: "sv_rust_score_helpers",
    code: 0xf6136b2a18ba4587,
    parms: &[1, 1, 1],
    returns: 0,
    fields: &[],
    globals: &[
        "score_have_score",
        "score_preinitialized",
        "score_registered",
        "score_team_registered",
        "SP_TEAM",
        "ST_SCORE",
        "player_independent",
        "SP_KILLS",
        "SP_DEATHS",
        "SP_SUICIDES",
        "SP_SCORE",
        "rm_active",
        "SP_PLAYTIME",
    ],
    calls: &["score_label##SET", "score_flags##SET", "score_team_label##SET", "score_team_flags##SET", "score_register", "score_register_team_score"],
    strings: &["", "team", "score", "kills", "deaths", "suicides", "playtime"],
    run: RuleRun::Acts(|env, a| {
        /// `SCORE_FLAG_LOWER_IS_BETTER`, a constant the program folds.
        const LOWER_IS_BETTER: f32 = 1.0;
        let enabled = Vm::truth(a[2][0]);
        env.set_global(0, a[2][0]);
        env.set_global_float(1, 1.0);
        env.set_global_float(2, 0.0);
        env.set_global_float(3, 0.0);
        for i in 0..20 {
            env.call(0, &[arg(i as f32), env.string(0)])?;
            env.call(1, &[arg(i as f32), arg(0.0)])?;
        }
        for i in 0..2 {
            env.call(2, &[arg(i as f32), env.string(0)])?;
            env.call(3, &[arg(i as f32), arg(0.0)])?;
        }
        let register = |env: &mut RuleEnv, label: usize, flags: [u32; 3], to: usize| -> anyhow::Result<()> {
            let n = env.call(4, &[env.string(label), flags])?[0];
            env.set_global(to, n);
            Ok(())
        };
        register(env, 1, arg(0.0), 4)?;
        if enabled {
            let n = env.call(5, &[env.string(2), a[1]])?[0];
            env.set_global(5, n);
        }
        if !env.global_true(6) {
            register(env, 3, arg(0.0), 7)?;
        }
        register(env, 4, arg(LOWER_IS_BETTER), 8)?;
        if !env.global_true(6) {
            register(env, 5, arg(LOWER_IS_BETTER), 9)?;
        }
        if enabled {
            register(env, 2, a[0], 10)?;
        }
        if env.global_true(11) {
            register(env, 6, arg(0.0), 12)?;
        }
        void!(env)
    }),
};

/// `score_basics_end` (`server/score.qc`): the scores' setup finished:
/// the modes' own part, the teams allowed, the score info entity sent
/// again (or made, `score_info_send`), each playing team's score entity
/// (Red, Blue, Yellow, Pink) and, when the primary column is the score,
/// the ranks. Switched by `sv_rust_score_helpers`.
pub(super) const SCORE_BASICS_END: Rule = Rule {
    function: "score_basics_end",
    cvar: "sv_rust_score_helpers",
    code: 0x4bf1100dfc3a4809,
    parms: &[],
    returns: 0,
    fields: &["SendFlags", "classname"],
    globals: &["score_initialized", "team1", "team2", "team3", "team4", "COLOR_TEAM1", "COLOR_TEAM2", "COLOR_TEAM3", "COLOR_TEAM4", "SP_SCORE"],
    calls: &[
        "plugin_chain_score_basics_end",
        "team_teams_allowed",
        "score_spawn_team",
        "score_label##GET",
        "score_flags##GET",
        "rank_init",
        "spawn",
        "net_link_entity",
        "score_info_send",
    ],
    strings: &["Red", "Blue", "Yellow", "Pink", "score", "ent_client_scoreinfo"],
    run: RuleRun::Acts(|env, _| {
        env.call(0, &[])?;
        env.call(1, &[ent(0)])?;
        let info = env.global(0);
        if info != 0 {
            env.set_field_float(info, 0, bitor(env.field_float(info, 0)?, 1))?;
        } else {
            let e = env.call(6, &[])?[0];
            env.set_global(0, e);
            env.set_field(e, 1, env.string(5)[0])?;
            env.call(7, &[ent(e), arg(0.0), arg(0.0), [env.function(8), 0, 0]])?;
        }
        for t in 0..4 {
            if env.global_float(1 + t) >= 0.0 {
                env.call(2, &[[env.global(5 + t), 0, 0], env.string(t)])?;
            }
        }
        let sp_score = [env.global(9), 0, 0];
        let label = env.call(3, &[sp_score])?[0];
        if env.vm.string(label as i32) == b"score" {
            let flags = f32::from_bits(env.call(4, &[sp_score])?[0]);
            if flags == SORT_PRIO_PRIMARY {
                env.call(5, &[])?;
            }
        }
        void!(env)
    }),
};

/// `world_winners_set(fld, value)` (`server/world.qc`): each player's
/// `winning` set to whether its field `fld` equals `value`. Switched by
/// `sv_rust_score_helpers`.
pub(super) const WORLD_WINNERS_SET: Rule = Rule {
    function: "world_winners_set",
    cvar: "sv_rust_score_helpers",
    code: 0x0b56210e417d3807,
    parms: &[1, 1],
    returns: 0,
    fields: &["flags", "classname", "winning"],
    globals: &["client_max_count"],
    calls: &["nextent", "vm_num_for_edict"],
    strings: &[],
    run: RuleRun::Acts(|env, a| winners(env, a, false)),
};

/// `world_winners_add(fld, value)` (`server/world.qc`): each player
/// whose field `fld` equals `value` marked `winning`, the others left
/// as they are. Switched by `sv_rust_score_helpers`.
pub(super) const WORLD_WINNERS_ADD: Rule = Rule {
    function: "world_winners_add",
    cvar: "sv_rust_score_helpers",
    code: 0x4f87cf7f3789153a,
    run: RuleRun::Acts(|env, a| winners(env, a, true)),
    ..WORLD_WINNERS_SET
};

/// The players marked winning by their field `a[0]` equal to `a[1]`:
/// only added, or set on everyone.
fn winners(env: &mut RuleEnv, a: &[[u32; 3]], add: bool) -> anyhow::Result<Option<[u32; 3]>> {
    let value = f32::from_bits(a[1][0]);
    let mut e = 0;
    loop {
        e = next_player(env, e, (0, 1), (0, 1), 0)?;
        if e == 0 {
            break;
        }
        let x = f32::from_bits(env.field_by_ofs(e, a[0][0])?.ok_or_else(|| anyhow::anyhow!("no field at {}", a[0][0]))?);
        if add {
            if x == value {
                env.set_field_float(e, 2, 1.0)?;
            }
        } else {
            env.set_field_float(e, 2, if x == value { 1.0 } else { 0.0 })?;
        }
    }
    void!(env)
}

/// `team_spawn_players(t)` (`server/team.qc`): each client of team `t`
/// not playing yet made a player and put in the game
/// (`PutClientInServer`). Switched by `sv_rust_score_helpers`.
pub(super) const TEAM_SPAWN_PLAYERS: Rule = Rule {
    function: "team_spawn_players",
    cvar: "sv_rust_score_helpers",
    code: 0x5e3606a6b2b94b11,
    parms: &[1],
    returns: 0,
    fields: &["flags", "team", "classname"],
    globals: &["client_max_count", "self"],
    calls: &["nextent", "vm_num_for_edict", "PutClientInServer"],
    strings: &["player"],
    run: RuleRun::Acts(|env, a| {
        /// `FL_CLIENT`, a constant the program folds.
        const FL_CLIENT: i32 = 8;
        let team = f32::from_bits(a[0][0]);
        let mut e = 0;
        loop {
            e = env.call(0, &[ent(e)])?[0];
            if e == 0 || !(f32::from_bits(env.call(1, &[ent(e)])?[0]) <= env.global_float(0)) {
                break;
            }
            if bitand(env.field_float(e, 0)?, FL_CLIENT) != 0.0 && env.field_float(e, 1)? == team && !env.field_is(e, 2, b"player")? {
                env.set_field(e, 2, env.string(0)[0])?;
                let oldself = env.global(1);
                env.set_global(1, e);
                env.call(2, &[])?;
                env.set_global(1, oldself);
            }
        }
        void!(env)
    }),
};

/// `team_note_customize` (`server/team.qc`): a team note `self` shown
/// to client `other` when its team's bit is set in `cnt` (1 red, 2 blue,
/// 4 yellow, 8 pink; none for no team). Switched by
/// `sv_rust_score_helpers`.
pub(super) const TEAM_NOTE_CUSTOMIZE: Rule = Rule {
    function: "team_note_customize",
    cvar: "sv_rust_score_helpers",
    code: 0x1d9e51361221a471,
    parms: &[],
    returns: 1,
    fields: &["team", "cnt"],
    globals: &["self", "other", "COLOR_TEAM1", "COLOR_TEAM2", "COLOR_TEAM3", "COLOR_TEAM4"],
    calls: &[],
    strings: &[],
    run: RuleRun::Acts(|env, _| {
        let team = env.field_float(env.global(1), 0)?;
        for (k, bit) in [(2, 1), (3, 2), (4, 4), (5, 8)] {
            if team == env.global_float(k) {
                let cnt = env.field_float(env.global(0), 1)?;
                return Ok(Some(arg(bitand(cnt, bit))));
            }
        }
        Ok(Some(arg(0.0)))
    }),
};

/// `game_type_value(s)` (`server/game/type.qc`): a setting of the game
/// type: `g_<type>_<s>` if set, else `g_<s>`, at least 0. Switched by
/// `sv_rust_score_helpers`.
pub(super) const GAME_TYPE_VALUE: Rule = Rule {
    function: "game_type_value",
    cvar: "sv_rust_score_helpers",
    code: 0xfa4e1e608314ec53,
    parms: &[1],
    returns: 1,
    fields: &[],
    globals: &[],
    calls: &["game_type_current", "game_type_name", "vm_strcat", "cvar_string", "vm_stof", "cvar"],
    strings: &["g_", "_"],
    run: RuleRun::Acts(|env, a| {
        let current = env.call(0, &[])?;
        let name = env.call(1, &[[current[0], 0, 0]])?;
        let key = env.call(2, &[env.string(0), [name[0], 0, 0], env.string(1), a[0]])?;
        let s = env.call(3, &[[key[0], 0, 0]])?[0];
        let x = if !env.vm.string(s as i32).is_empty() {
            f32::from_bits(env.call(4, &[[s, 0, 0]])?[0])
        } else {
            let key = env.call(2, &[env.string(0), a[0]])?;
            f32::from_bits(env.call(5, &[[key[0], 0, 0]])?[0])
        };
        Ok(Some(arg(max(&[0.0, x]))))
    }),
};

/// `warmup_server_frame` (`server/warmup.qc`): each frame, after the
/// next hook, the warmup ends (`ready_restart`) once its limit passes:
/// `g_warmup_limit` seconds if positive, or with 0 the `timelimit`
/// minutes when set. Switched by `sv_rust_warmup_rules`.
pub(super) const WARMUP_SERVER_FRAME: Rule = Rule {
    function: "warmup_server_frame",
    cvar: "sv_rust_warmup_rules",
    code: 0x92aaccaa1d98c6de,
    parms: &[],
    returns: 0,
    fields: &[],
    globals: &["warmup_server_frame_next", "warmup_active", "g_warmup_limit", "time"],
    calls: &["ready_restart", "cvar"],
    strings: &["timelimit"],
    run: RuleRun::Acts(|env, _| {
        let next = env.global(0);
        env.call_function(next as usize, &[])?;
        if !env.global_true(1) {
            return void!(env);
        }
        let (limit, time) = (env.global_float(2), env.global_float(3));
        let mut over = limit > 0.0 && time >= limit;
        if !over && limit == 0.0 {
            // `cvar("timelimit")` read twice when set, as the QuakeC does.
            if f32::from_bits(env.call(1, &[env.string(0)])?[0]) > 0.0 {
                over = time >= f32::from_bits(env.call(1, &[env.string(0)])?[0]) * 60.0;
            }
        }
        if over {
            env.call(0, &[])?;
        }
        void!(env)
    }),
};

/// `warmup_player_equip_handle` (`server/warmup.qc`): unless the next
/// hook equips the player `self`, during the warmup it gets the warmup's
/// ammo, health and armor (and every gun spawned on the map, with
/// `g_warmup_allguns`); `TRUE` when equipped. Switched by
/// `sv_rust_warmup_rules`.
pub(super) const WARMUP_PLAYER_EQUIP_HANDLE: Rule = Rule {
    function: "warmup_player_equip_handle",
    cvar: "sv_rust_warmup_rules",
    code: 0xb40a9739aef17225,
    parms: &[],
    returns: 1,
    fields: &["ammo_shells", "ammo_nails", "ammo_rockets", "ammo_cells", "ammo_fuel", "health", "armorvalue", "weapons", "weapons_extra"],
    globals: &[
        "warmup_player_equip_handle_next",
        "warmup_active",
        "self",
        "warmup_start_ammo_shells",
        "warmup_start_ammo_nails",
        "warmup_start_ammo_rockets",
        "warmup_start_ammo_cells",
        "warmup_start_ammo_fuel",
        "warmup_start_health",
        "warmup_start_armorvalue",
        "g_warmup_allguns",
        "player_start_weapons",
        "weapon_spawned_list",
        "player_start_weapons_extra",
        "weapon_spawned_extra_list",
    ],
    calls: &[],
    strings: &[],
    run: RuleRun::Acts(|env, _| {
        let next = env.global(0);
        if Vm::truth(env.call_function(next as usize, &[])?[0]) {
            return Ok(Some(arg(1.0)));
        }
        if !env.global_true(1) {
            return Ok(Some(arg(0.0)));
        }
        let me = env.global(2);
        // Ammo, health and armor, from the seven warmup globals in turn.
        for k in 0..7 {
            env.set_field(me, k, env.global(3 + k))?;
        }
        if env.global_true(10) {
            env.set_field_float(me, 7, bitor(env.global_float(11), env.global_float(12) as i32))?;
            env.set_field_float(me, 8, bitor(env.global_float(13), env.global_float(14) as i32))?;
        }
        Ok(Some(arg(1.0)))
    }),
};

/// `map_finish` (`server/map.qc`): the match ends. The stats are shut
/// down, the ranks given out, the end announced ("Game finished!", and
/// the winning team or player when there is one, as the modes reword it,
/// for 30 seconds) with its sound; the intermission starts: clients stop
/// moving, taking damage and showing their weapons; real ones hear
/// `sv_intermission_cdtrack`. The map changes after `sv_mapchange_delay`
/// (at least a frame, or a second with `sv_autoscreenshot`, whose
/// screenshot comes after 0.8 s) with players, else at once (-1). Votes
/// are reset, the stats dumped, each winner named, the clients told the
/// game is over (`NET_TE_CSQC_GAMEOVER`, 113), the campaign told, the
/// `sv_hook_gameend` alias run and `timelimit` set to -1. Its second
/// client loop walks with the global `other`, which keeps the entity that
/// ended it, as the QuakeC. Switched by `sv_rust_map_finish`.
pub(super) const MAP_FINISH: Rule = Rule {
    function: "map_finish",
    cvar: "sv_rust_map_finish",
    code: 0x0c70c1ebaed1a102,
    parms: &[],
    returns: 0,
    fields: &["netname", "flags", "solid", "movetype", "takedamage", "weaponentity", "effects", "think", "nextthink", "winning"],
    globals: &[
        "map_finished", "team_teams", "score_winning_condition_helper_winnerteam", "score_winning_condition_helper_winner", "map_intermission_running", "client_max_count", "DAMAGE_NO", "player_count",
        "map_intermission_exittime", "time", "map_intermission", "frametime", "other", "MSG_BROADCAST", "SVC_TEMPENTITY", "g_campaign",
    ],
    calls: &[
        "stat_shutdown", "rank_distribute", "team_colored_name", "vm_strcat", "plugin_map_finish_message_mod", "game_status_set", "sound_play2all", "nextent", "vm_num_for_edict", "clienttype",
        "cvar_string", "stuffcmd", "cvar", "spawn", "map_intermission_think", "defer", "map_intermission_screenshot", "max", "vote_reset", "world_dump_stats", "print_all", "vm_WriteByte",
        "campaign_preintermission", "localcmd", "cvar_set",
    ],
    strings: &[
        "^2Game finished!", "\n{1}^2 wins!", "\nThe winner is {1}", "", "misc/menu2.wav", "sv_intermission_cdtrack", "\ncd loop ", "\n", "sv_mapchange_delay", "sv_autoscreenshot", "{1} ^7wins.",
        "\nsv_hook_gameend;", "timelimit", "-1",
    ],
    run: RuleRun::Acts(map_finish),
};

/// `void()`.
fn map_finish(env: &mut RuleEnv, _: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    const NETNAME: usize = 0;
    const FLAGS: usize = 1;
    const SOLID: usize = 2;
    const MOVETYPE: usize = 3;
    const TAKEDAMAGE: usize = 4;
    const WEAPONENTITY: usize = 5;
    const EFFECTS: usize = 6;
    const THINK: usize = 7;
    const NEXTTHINK: usize = 8;
    const WINNING: usize = 9;
    const G_MAP_FINISHED: usize = 0;
    const G_TEAM_TEAMS: usize = 1;
    const G_WINNERTEAM: usize = 2;
    const G_WINNER: usize = 3;
    const G_RUNNING: usize = 4;
    const G_CLIENT_MAX: usize = 5;
    const G_DAMAGE_NO: usize = 6;
    const G_PLAYER_COUNT: usize = 7;
    const G_EXITTIME: usize = 8;
    const G_TIME: usize = 9;
    const G_INTERMISSION: usize = 10;
    const G_FRAMETIME: usize = 11;
    const G_OTHER: usize = 12;
    const G_MSG_BROADCAST: usize = 13;
    const G_SVC_TEMPENTITY: usize = 14;
    const G_CAMPAIGN: usize = 15;
    const F_STAT_SHUTDOWN: usize = 0;
    const F_RANK_DISTRIBUTE: usize = 1;
    const F_TEAM_COLORED_NAME: usize = 2;
    const F_STRCAT: usize = 3;
    const F_MESSAGE_MOD: usize = 4;
    const F_GAME_STATUS_SET: usize = 5;
    const F_SOUND_PLAY2ALL: usize = 6;
    const F_NEXTENT: usize = 7;
    const F_NUM_FOR_EDICT: usize = 8;
    const F_CLIENTTYPE: usize = 9;
    const F_CVAR_STRING: usize = 10;
    const F_STUFFCMD: usize = 11;
    const F_CVAR: usize = 12;
    const F_SPAWN: usize = 13;
    const F_INTERMISSION_THINK: usize = 14;
    const F_DEFER: usize = 15;
    const F_SCREENSHOT: usize = 16;
    const F_MAX: usize = 17;
    const F_VOTE_RESET: usize = 18;
    const F_DUMP_STATS: usize = 19;
    const F_PRINT_ALL: usize = 20;
    const F_WRITEBYTE: usize = 21;
    const F_CAMPAIGN: usize = 22;
    const F_LOCALCMD: usize = 23;
    const F_CVAR_SET: usize = 24;
    const S_EMPTY: usize = 3;
    /// `FL_CLIENT`, `VM_EF_NODRAW`, `VM_CLIENTTYPE_REAL`, `PRINT_INFO`.
    const FL_CLIENT: i32 = 8;
    const EF_NODRAW: f32 = 16.0;
    const REAL: f32 = 1.0;
    const PRINT_INFO: f32 = 1.0;
    // `CLIENT_FOR_EACH`: the next entity after `e`, and whether it is
    // still among the clients' slots (0 or past them ends the loop).
    let step = |env: &mut RuleEnv, e: u32| -> anyhow::Result<(u32, bool)> {
        let next = env.call(F_NEXTENT, &[ent(e)])?[0];
        if !Vm::truth(next) {
            return Ok((next, false));
        }
        let num = f32::from_bits(env.call(F_NUM_FOR_EDICT, &[ent(next)])?[0]);
        Ok((next, num <= env.global_float(G_CLIENT_MAX)))
    };
    env.call(F_STAT_SHUTDOWN, &[])?;
    env.set_global_float(G_MAP_FINISHED, 1.0);
    env.call(F_RANK_DISTRIBUTE, &[[0; 3]])?;
    let mut message = env.string(0);
    let what = if env.global_true(G_TEAM_TEAMS) {
        let team = [env.global(G_WINNERTEAM), 0, 0];
        let what = env.call(F_TEAM_COLORED_NAME, &[team])?;
        if env.global_float(G_WINNERTEAM) > 0.0 {
            let wins = env.string(1);
            message = env.call(F_STRCAT, &[message, wins])?;
        }
        what
    } else {
        let winner = env.global(G_WINNER);
        let what = [env.field(winner, NETNAME)?, 0, 0];
        if Vm::truth(env.global(G_WINNER)) {
            let wins = env.string(2);
            message = env.call(F_STRCAT, &[message, wins])?;
        }
        what
    };
    message = env.call(F_MESSAGE_MOD, &[message])?;
    if env.vm.string(message[0] as i32) != b"" {
        let empty = env.string(S_EMPTY);
        env.call(F_GAME_STATUS_SET, &[message, arg(30.0), what, empty, empty])?;
    }
    let sound = env.string(4);
    env.call(F_SOUND_PLAY2ALL, &[sound])?;
    env.set_global_float(G_RUNNING, 1.0);
    let mut e = 0;
    loop {
        let (next, more) = step(env, e)?;
        e = next;
        if !more {
            break;
        }
        if bitand(env.field_float(e, FLAGS)?, FL_CLIENT) == 0.0 {
            continue;
        }
        // `VM_SOLID_NOT`, `VM_MOVETYPE_NONE`.
        env.set_field_float(e, SOLID, 0.0)?;
        env.set_field_float(e, MOVETYPE, 0.0)?;
        env.set_field(e, TAKEDAMAGE, env.global(G_DAMAGE_NO))?;
        let view = env.field(e, WEAPONENTITY)?;
        if Vm::truth(view) {
            env.set_field_float(view, EFFECTS, EF_NODRAW)?;
            let part = env.field(env.field(e, WEAPONENTITY)?, WEAPONENTITY)?;
            if Vm::truth(part) {
                env.set_field_float(part, EFFECTS, EF_NODRAW)?;
            }
        }
        if f32::from_bits(env.call(F_CLIENTTYPE, &[ent(e)])?[0]) == REAL {
            let name = env.string(5);
            let track = env.call(F_CVAR_STRING, &[name])?;
            if env.vm.string(track[0] as i32) != b"" {
                let (head, tail) = (env.string(6), env.string(7));
                let command = env.call(F_STRCAT, &[head, track, tail])?;
                env.call(F_STUFFCMD, &[ent(e), command])?;
            }
        }
    }
    if env.global_float(G_PLAYER_COUNT) > 0.0 {
        let name = env.string(8);
        let delay = f32::from_bits(env.call(F_CVAR, &[name])?[0]);
        env.set_global_float(G_EXITTIME, env.global_float(G_TIME) + delay);
    } else {
        env.set_global_float(G_EXITTIME, -1.0);
    }
    let intermission = env.call(F_SPAWN, &[])?[0];
    env.set_global(G_INTERMISSION, intermission);
    env.set_field(intermission, THINK, env.function(F_INTERMISSION_THINK))?;
    let name = env.string(9);
    let screenshot = f32::from_bits(env.call(F_CVAR, &[name])?[0]) != 0.0;
    if screenshot {
        let shot = env.function(F_SCREENSHOT);
        env.call(F_DEFER, &[arg(0.8), [shot, 0, 0]])?;
    }
    let intermission = env.global(G_INTERMISSION);
    let name = env.string(8);
    let delay = env.call(F_CVAR, &[name])?;
    let least = if screenshot { arg(1.0) } else { [env.global(G_FRAMETIME), 0, 0] };
    let wait = f32::from_bits(env.call(F_MAX, &[least, delay])?[0]);
    env.set_field_float(intermission, NEXTTHINK, env.global_float(G_TIME) + wait)?;
    env.call(F_VOTE_RESET, &[])?;
    env.call(F_DUMP_STATS, &[arg(1.0)])?;
    env.set_global(G_OTHER, 0);
    loop {
        let other = env.global(G_OTHER);
        let next = env.call(F_NEXTENT, &[ent(other)])?[0];
        env.set_global(G_OTHER, next);
        if !Vm::truth(next) {
            break;
        }
        let other = env.global(G_OTHER);
        if !(f32::from_bits(env.call(F_NUM_FOR_EDICT, &[ent(other)])?[0]) <= env.global_float(G_CLIENT_MAX)) {
            break;
        }
        let other = env.global(G_OTHER);
        if bitand(env.field_float(other, FLAGS)?, FL_CLIENT) == 0.0 || !env.field_true(other, WINNING)? {
            continue;
        }
        let name = [env.field(other, NETNAME)?, 0, 0];
        let (text, empty) = (env.string(10), env.string(S_EMPTY));
        env.call(F_PRINT_ALL, &[arg(PRINT_INFO), text, name, empty, empty])?;
    }
    let broadcast = [env.global(G_MSG_BROADCAST), 0, 0];
    env.call(F_WRITEBYTE, &[broadcast, [env.global(G_SVC_TEMPENTITY), 0, 0]])?;
    let broadcast = [env.global(G_MSG_BROADCAST), 0, 0];
    env.call(F_WRITEBYTE, &[broadcast, arg(113.0)])?;
    if env.global_true(G_CAMPAIGN) {
        env.call(F_CAMPAIGN, &[])?;
    }
    let command = env.string(11);
    env.call(F_LOCALCMD, &[command])?;
    let (name, value) = (env.string(12), env.string(13));
    env.call(F_CVAR_SET, &[name, value])?;
    Ok(Some([env.vm.globals[0]; 3]))
}
