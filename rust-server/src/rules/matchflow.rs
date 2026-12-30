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
