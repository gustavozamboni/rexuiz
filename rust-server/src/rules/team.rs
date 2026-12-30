//! Team choice, team names and colours, and the unbalanced-teams note
//! (`server/team.qc`), switched by `sv_rust_team`.

use super::{arg, ent, vec3};
use crate::vm::{Rule, RuleRun};
use rexuiz_game::quakec::{bitand, min};

/// `team_find_smallest(pl)` (`server/team.qc`): the team (1 to 4) that
/// player `pl` should join: the teams are counted (`team_teams_count`;
/// with `bot_would_leave`, a human counts each team's bots as 1/256 of
/// a player, as `* 255.0/256` compiles: two products), the smallest
/// playing one wins; `pl`'s own team on a tie, else the lowest team
/// score among the smallest, else one of those drawn at random; 1 when
/// none. The counts are left in `team1` to `team4` as the QuakeC does.
/// Switched by `sv_rust_team`.
pub(super) const TEAM_FIND_SMALLEST: Rule = Rule {
    function: "team_find_smallest",
    cvar: "sv_rust_team",
    code: 0x73f20faeed92086a,
    parms: &[1],
    returns: 1,
    fields: &["team"],
    globals: &[
        "team1",
        "team2",
        "team3",
        "team4",
        "team1_bots",
        "team2_bots",
        "team3_bots",
        "team4_bots",
        "score_team1",
        "score_team2",
        "score_team3",
        "score_team4",
        "COLOR_TEAM1",
        "COLOR_TEAM2",
        "COLOR_TEAM3",
        "COLOR_TEAM4",
        "bot_would_leave",
    ],
    calls: &["team_teams_count", "clienttype", "min", "random"],
    strings: &[],
    run: RuleRun::Acts(|env, a| {
        const G_TEAM: usize = 0;
        const G_BOTS: usize = 4;
        const G_SCORE: usize = 8;
        const G_COLOR: usize = 12;
        const G_WOULD_LEAVE: usize = 16;
        /// `VM_CLIENTTYPE_BOT`, a constant the program folds.
        const BOT: f32 = 2.0;
        let pl = a[0][0];
        env.call(0, &[ent(pl)])?;
        // 999999999 as a float.
        let mut smallest = 999999999.0f32;
        let mut smallest_score = 999999999.0f32;
        if env.global_true(G_WOULD_LEAVE) && f32::from_bits(env.call(1, &[ent(pl)])?[0]) != BOT {
            for t in 0..4 {
                let away = env.global_float(G_BOTS + t) * 255.0 * 0.00390625;
                env.set_global_float(G_TEAM + t, env.global_float(G_TEAM + t) - away);
            }
        }
        for t in 0..4 {
            let n = env.global_float(G_TEAM + t);
            if n >= 0.0 && n < smallest {
                smallest = n;
            }
        }
        let team = env.field_float(pl, 0)?;
        for t in 0..4 {
            if env.global_float(G_TEAM + t) == smallest && team == env.global_float(G_COLOR + t) {
                return Ok(Some(arg((t + 1) as f32)));
            }
        }
        for t in 0..4 {
            if env.global_float(G_TEAM + t) == smallest {
                smallest_score = min(&[smallest_score, env.global_float(G_SCORE + t)]);
            }
        }
        let candidate = |env: &crate::vm::RuleEnv, t: usize| env.global_float(G_TEAM + t) == smallest && smallest_score == env.global_float(G_SCORE + t);
        let mut draw = 0.0f32;
        for t in 0..4 {
            if candidate(env, t) {
                draw += 1.0;
            }
        }
        draw *= f32::from_bits(env.call(3, &[])?[0]);
        for t in 0..4 {
            if candidate(env, t) {
                if draw <= 1.0 {
                    return Ok(Some(arg((t + 1) as f32)));
                }
                draw -= 1.0;
            }
        }
        Ok(Some(arg(1.0)))
    }),
};

/// `team_join_best(pl, forcebestteam)` (`server/team.qc`): player `pl`
/// put on a team: none outside team games; its own team if that one
/// plays (unless `forcebestteam`), else the smallest
/// (`team_find_smallest`), then the teams' balance checked
/// (`team_balance_audit`). Switched by `sv_rust_team`.
pub(super) const TEAM_JOIN_BEST: Rule = Rule {
    function: "team_join_best",
    cvar: "sv_rust_team",
    code: 0xdb38ca0a3c8de517,
    parms: &[1, 1],
    returns: 0,
    fields: &["team"],
    globals: &["team_teams", "team1", "team2", "team3", "team4", "COLOR_TEAM1", "COLOR_TEAM2", "COLOR_TEAM3", "COLOR_TEAM4"],
    calls: &["team_teams_allowed", "team_find_smallest", "team_index", "player_set_team", "team_balance_audit", "error"],
    strings: &["smallest team: invalid team\n"],
    run: RuleRun::Acts(|env, a| {
        const G_TEAM: usize = 1;
        const G_COLOR: usize = 5;
        let pl = a[0][0];
        if !env.global_true(0) {
            env.set_field_float(pl, 0, 0.0)?;
            return Ok(Some([env.vm.globals[0]; 3]));
        }
        env.call(0, &[ent(pl)])?;
        // `player_set_team(pl, team_index(to), team_index(pl.team), FALSE)`.
        let set_team = |env: &mut crate::vm::RuleEnv, to: f32| -> anyhow::Result<()> {
            let to = env.call(2, &[arg(to)])?;
            let from = env.call(2, &[[env.field(pl, 0)?, 0, 0]])?;
            env.call(3, &[ent(pl), [to[0], 0, 0], [from[0], 0, 0], arg(0.0)])?;
            Ok(())
        };
        if !crate::vm::Vm::truth(a[1][0]) {
            let team = env.field_float(pl, 0)?;
            let selected = (0..4).find(|&t| env.global_float(G_TEAM + t) >= 0.0 && team == env.global_float(G_COLOR + t)).map_or(-1.0, |_| team);
            if selected > 0.0 {
                set_team(env, selected)?;
                return Ok(Some([env.vm.globals[0]; 3]));
            }
        }
        let smallest = f32::from_bits(env.call(1, &[ent(pl)])?[0]);
        match (1..=4).find(|&t| smallest == t as f32) {
            Some(t) => set_team(env, env.global_float(G_COLOR + t - 1))?,
            None => {
                env.call(5, &[env.string(0)])?;
            }
        }
        env.call(4, &[arg(0.0)])?;
        Ok(Some([env.vm.globals[0]; 3]))
    }),
};

/// The team (`COLOR_TEAM1` to `COLOR_TEAM4`) of `t`, by the globals
/// the program reads: its index 0 to 3, `None` for any other colour.
fn team_of(env: &crate::vm::RuleEnv, color: usize, t: f32) -> Option<usize> {
    (0..4).find(|&k| t == env.global_float(color + k))
}

const COLORS: &[&str] = &["COLOR_TEAM1", "COLOR_TEAM2", "COLOR_TEAM3", "COLOR_TEAM4"];

/// `team_teams_set_allowed(_team)` (`server/team.qc`): team `_team`
/// allowed (`at1` to `at4`), and `team_teams` their number. Switched
/// by `sv_rust_team`.
pub(super) const TEAM_TEAMS_SET_ALLOWED: Rule = Rule {
    function: "team_teams_set_allowed",
    cvar: "sv_rust_team",
    code: 0x3ba9130de08bddf4,
    parms: &[1],
    returns: 0,
    fields: &[],
    globals: &["COLOR_TEAM1", "COLOR_TEAM2", "COLOR_TEAM3", "COLOR_TEAM4", "at1", "at2", "at3", "at4", "team_teams"],
    calls: &[],
    strings: &[],
    run: RuleRun::Acts(|env, a| {
        if let Some(k) = team_of(env, 0, f32::from_bits(a[0][0])) {
            env.set_global_float(4 + k, 1.0);
        }
        let n = env.global_float(4) + env.global_float(5) + env.global_float(6) + env.global_float(7);
        env.set_global_float(8, n);
        Ok(Some([env.vm.globals[0]; 3]))
    }),
};

/// `team_teams_set_count(n)` (`server/team.qc`): the first `n` teams
/// allowed, the others not (`at1` to `at4`), and `team_teams` their
/// number. Switched by `sv_rust_team`.
pub(super) const TEAM_TEAMS_SET_COUNT: Rule = Rule {
    function: "team_teams_set_count",
    cvar: "sv_rust_team",
    code: 0x535b9116a5800cfe,
    parms: &[1],
    returns: 0,
    fields: &[],
    globals: &["at1", "at2", "at3", "at4", "team_teams"],
    calls: &[],
    strings: &[],
    run: RuleRun::Acts(|env, a| {
        let n = f32::from_bits(a[0][0]);
        for k in (0..4).rev() {
            env.set_global_float(k, 0.0);
        }
        for k in 0..4 {
            if n > k as f32 {
                env.set_global_float(k, 1.0);
            }
        }
        let sum = env.global_float(0) + env.global_float(1) + env.global_float(2) + env.global_float(3);
        env.set_global_float(4, sum);
        Ok(Some([env.vm.globals[0]; 3]))
    }),
};

/// `team_colormod(teamcolor)` (`server/team.qc`): the colour a team's
/// models are tinted with, `'0 0 0'` (none) for no team. Switched by
/// `sv_rust_team`.
pub(super) const TEAM_COLORMOD: Rule = Rule {
    function: "team_colormod",
    cvar: "sv_rust_team",
    code: 0x3aa21f63e93df60f,
    parms: &[1],
    returns: 3,
    fields: &[],
    globals: COLORS,
    calls: &[],
    strings: &[],
    run: RuleRun::Acts(|env, a| {
        const MODS: [[f32; 3]; 4] = [[1.8, 0.6, 0.6], [0.6, 0.6, 1.8], [1.4, 1.4, 0.2], [1.4, 0.2, 1.4]];
        Ok(Some(vec3(team_of(env, 0, f32::from_bits(a[0][0])).map_or([0.0; 3], |k| MODS[k]))))
    }),
};

/// `team_color(teem)` (`server/team.qc`): a team's colour, white for
/// no team. Switched by `sv_rust_team`.
pub(super) const TEAM_COLOR: Rule = Rule {
    function: "team_color",
    code: 0xa4726d7192b372b8,
    run: RuleRun::Acts(|env, a| {
        const COLOURS: [[f32; 3]; 4] = [[1.0, 0.0625, 0.0625], [0.0625, 0.0625, 1.0], [1.0, 1.0, 0.0625], [1.0, 0.0625, 1.0]];
        Ok(Some(vec3(team_of(env, 0, f32::from_bits(a[0][0])).map_or([1.0; 3], |k| COLOURS[k]))))
    }),
    ..TEAM_COLORMOD
};

/// `team_color_name(t)` (`server/team.qc`): "Red", "Blue", "Yellow" or
/// "Pink", "Neutral" for no team. Switched by `sv_rust_team`.
pub(super) const TEAM_COLOR_NAME: Rule = Rule {
    function: "team_color_name",
    cvar: "sv_rust_team",
    code: 0xcce483d8750d7f3e,
    parms: &[1],
    returns: 1,
    fields: &[],
    globals: COLORS,
    calls: &[],
    strings: &["Red", "Blue", "Yellow", "Pink", "Neutral"],
    run: RuleRun::Acts(|env, a| Ok(Some(env.string(team_of(env, 0, f32::from_bits(a[0][0])).unwrap_or(4))))),
};

/// `team_name_by_no(t)` (`server/team.qc`): "Red Team" to "Pink Team"
/// for teams 1 to 4, "Neutral Team" otherwise. Switched by
/// `sv_rust_team`.
pub(super) const TEAM_NAME_BY_NO: Rule = Rule {
    function: "team_name_by_no",
    cvar: "sv_rust_team",
    code: 0x5cb8ed9b120b19d9,
    parms: &[1],
    returns: 1,
    fields: &[],
    globals: &[],
    calls: &[],
    strings: &["Red Team", "Blue Team", "Yellow Team", "Pink Team", "Neutral Team"],
    run: RuleRun::Acts(|env, a| {
        let t = f32::from_bits(a[0][0]);
        Ok(Some(env.string((1..=4).find(|&k| t == k as f32).map_or(4, |k| k - 1))))
    }),
};

/// `team_from_index(i)` (`server/team.qc`): the team of index 0 to 3,
/// 0 for any other. Switched by `sv_rust_team`.
pub(super) const TEAM_FROM_INDEX: Rule = Rule {
    function: "team_from_index",
    cvar: "sv_rust_team",
    code: 0xa1a227fcb7f6e26a,
    parms: &[1],
    returns: 1,
    fields: &[],
    globals: COLORS,
    calls: &[],
    strings: &[],
    run: RuleRun::Acts(|env, a| {
        let i = f32::from_bits(a[0][0]);
        Ok(Some(arg((0..4).find(|&k| i == k as f32).map_or(0.0, |k| env.global_float(k)))))
    }),
};

/// `team_name(t)` (`server/team.qc`): the team's colour name and
/// " Team". Switched by `sv_rust_team`.
pub(super) const TEAM_NAME: Rule = Rule {
    function: "team_name",
    cvar: "sv_rust_team",
    code: 0x748e06cc2facf1e7,
    parms: &[1],
    returns: 1,
    fields: &[],
    globals: &[],
    calls: &["team_color_name", "vm_strcat"],
    strings: &[" Team"],
    run: RuleRun::Acts(|env, a| {
        let name = env.call(0, &[a[0]])?;
        Ok(Some(env.call(1, &[[name[0], 0, 0], env.string(0)])?))
    }),
};

/// `team_colored_name(t)` (`server/team.qc`): the team's colour code,
/// colour name and " Team^7". Switched by `sv_rust_team`.
pub(super) const TEAM_COLORED_NAME: Rule = Rule {
    function: "team_colored_name",
    cvar: "sv_rust_team",
    code: 0x953b8662a0d9a1b5,
    parms: &[1],
    returns: 1,
    fields: &[],
    globals: &[],
    calls: &["team_color_code", "team_color_name", "vm_strcat"],
    strings: &[" Team^7"],
    run: RuleRun::Acts(|env, a| {
        let code = env.call(0, &[a[0]])?;
        let name = env.call(1, &[a[0]])?;
        Ok(Some(env.call(2, &[[code[0], 0, 0], [name[0], 0, 0], env.string(0)])?))
    }),
};

/// `team_note_think()` (`server/team.qc`): once its time (`dmg`) has
/// passed, the teams balanced (`team_balance_audit(TRUE)`); until
/// then, the note sent again each second. Switched by `sv_rust_team`.
pub(super) const TEAM_NOTE_THINK: Rule = Rule {
    function: "team_note_think",
    cvar: "sv_rust_team",
    code: 0xfecb70c96a0a2c85,
    parms: &[],
    returns: 0,
    fields: &["dmg", "nextthink", "SendFlags"],
    globals: &["self", "time"],
    calls: &["team_balance_audit"],
    strings: &[],
    run: RuleRun::Acts(|env, _| {
        let me = env.global(0);
        let time = env.global_float(1);
        if time > env.field_float(me, 0)? {
            env.call(0, &[arg(1.0)])?;
            return Ok(Some([env.vm.globals[0]; 3]));
        }
        env.set_field_float(me, 1, time + 1.0)?;
        env.set_field_float(me, 2, 1.0)?;
        Ok(Some([env.vm.globals[0]; 3]))
    }),
};

/// `team_note_message()` (`server/team.qc`): the unbalanced-teams note's
/// text, with the seconds left before the autobalance when one is due
/// (`dmg`, rounded up). Switched by `sv_rust_team`.
pub(super) const TEAM_NOTE_MESSAGE: Rule = Rule {
    function: "team_note_message",
    cvar: "sv_rust_team",
    code: 0x8a1a107e60183772,
    parms: &[],
    returns: 0,
    fields: &["message", "dmg"],
    globals: &["self", "time"],
    calls: &["ceil", "vm_ftos", "vm_strcat"],
    strings: &["^1Teamnumbers are unbalanced!\n^2Press ^3{menu_showteamselect}^2 to adjust", "\n^2Autobalance in ^1", "^2 seconds"],
    run: RuleRun::Acts(|env, _| {
        let me = env.global(0);
        let text = env.string(0)[0];
        env.set_field(me, 0, text)?;
        let dmg = env.field_float(me, 1)?;
        if dmg != 0.0 {
            let up = env.call(0, &[arg(dmg - env.global_float(1))])?;
            let n = env.call(1, &[[up[0], 0, 0]])?;
            let s = env.call(2, &[[text, 0, 0], env.string(1), [n[0], 0, 0], env.string(2)])?;
            env.set_field(me, 0, s[0])?;
        }
        Ok(Some([env.vm.globals[0]; 3]))
    }),
};

/// `team_note_remove()` (`server/team.qc`): the unbalanced-teams note
/// removed, if there is one. Switched by `sv_rust_team`.
pub(super) const TEAM_NOTE_REMOVE: Rule = Rule {
    function: "team_note_remove",
    cvar: "sv_rust_team",
    code: 0xf9f9f01f80ad2900,
    parms: &[],
    returns: 0,
    fields: &[],
    globals: &["team_note", "world"],
    calls: &["remove"],
    strings: &[],
    run: RuleRun::Acts(|env, _| {
        let note = env.global(0);
        if note != 0 {
            env.call(0, &[ent(note)])?;
            let world = env.global(1);
            env.set_global(0, world);
        }
        Ok(Some([env.vm.globals[0]; 3]))
    }),
};

/// `team_note_reset()` (`server/team.qc`): the teams' balance checked
/// again (`team_balance_audit(TRUE)`). Switched by `sv_rust_team`.
pub(super) const TEAM_NOTE_RESET: Rule = Rule {
    function: "team_note_reset",
    cvar: "sv_rust_team",
    code: 0xa8dd2a6485c55f28,
    parms: &[],
    returns: 0,
    fields: &[],
    globals: &[],
    calls: &["team_balance_audit"],
    strings: &[],
    run: RuleRun::Acts(|env, _| {
        env.call(0, &[arg(1.0)])?;
        Ok(Some([env.vm.globals[0]; 3]))
    }),
};

/// `SV_ChangeTeam(_color)` (`server/team.qc`), called by the engine for
/// a client's `color` command: the colours set (`player_set_colors`)
/// unless two teams or more play. Switched by `sv_rust_team`.
pub(super) const SV_CHANGE_TEAM: Rule = Rule {
    function: "SV_ChangeTeam",
    cvar: "sv_rust_team",
    code: 0x615182528c7d791a,
    parms: &[1],
    returns: 0,
    fields: &[],
    globals: &["team_teams", "self"],
    calls: &["player_set_colors"],
    strings: &[],
    run: RuleRun::Acts(|env, a| {
        if env.global_float(0) > 1.0 {
            return Ok(Some([env.vm.globals[0]; 3]));
        }
        let me = env.global(1);
        env.call(0, &[ent(me), a[0]])?;
        Ok(Some([env.vm.globals[0]; 3]))
    }),
};

/// `team_balance_audit(force)` (`server/team.qc`): the teams' balance
/// checked, not during the intermission, a campaign, bots against
/// humans in two teams nor with ranked balance. The allowed teams'
/// players are counted (`team_teams_allowed`, `team_teams_count`); with
/// none, the unbalanced-teams note goes; with fewer than two teams,
/// nothing. A team is too big past the smallest's count plus one
/// (flags 1, 2, 4, 8 by team); with none too big the note goes. Unless
/// `force` or `g_balance_teams_force` < 0, the note shows the flags
/// (made when missing, with an autobalance `g_balance_teams_force`
/// seconds later when set); else a player of each team too big is moved
/// (`team_shuffle_player_out`), and when forced the balance is checked
/// again unforced. Switched by `sv_rust_team`.
pub(super) const TEAM_BALANCE_AUDIT: Rule = Rule {
    function: "team_balance_audit",
    cvar: "sv_rust_team",
    code: 0xe297c131514fd0fb,
    parms: &[1],
    returns: 0,
    fields: &["cnt", "SendFlags", "think", "nextthink", "customizeentityforclient", "dmg", "reset"],
    globals: &[
        "map_intermission_running",
        "g_campaign",
        "bot_vs_human",
        "team_teams",
        "g_balance_teams_use_rank",
        "rank_available",
        "world",
        "team1",
        "team2",
        "team3",
        "team4",
        "team_note",
        "g_balance_teams_force",
        "time",
    ],
    calls: &[
        "team_teams_allowed",
        "team_teams_count",
        "team_note_remove",
        "note_new",
        "team_shuffle_player_out",
        "team_balance_audit",
        "team_note_think",
        "team_note_message",
        "team_note_customize",
        "team_note_reset",
    ],
    strings: &[],
    run: RuleRun::Acts(|env, a| {
        const F_CNT: usize = 0;
        const F_SENDFLAGS: usize = 1;
        const F_THINK: usize = 2;
        const F_NEXTTHINK: usize = 3;
        const F_CUSTOMIZE: usize = 4;
        const F_DMG: usize = 5;
        const F_RESET: usize = 6;
        const G_INTERMISSION: usize = 0;
        const G_CAMPAIGN: usize = 1;
        const G_BOT_VS_HUMAN: usize = 2;
        const G_TEAM_TEAMS: usize = 3;
        const G_USE_RANK: usize = 4;
        const G_RANK_AVAILABLE: usize = 5;
        const G_WORLD: usize = 6;
        const G_TEAM: usize = 7;
        const G_NOTE: usize = 11;
        const G_FORCE: usize = 12;
        const G_TIME: usize = 13;
        let done = |env: &crate::vm::RuleEnv| Ok(Some([env.vm.globals[0]; 3]));
        let force = f32::from_bits(a[0][0]);
        if env.global_true(G_INTERMISSION) || env.global_true(G_CAMPAIGN) {
            return done(env);
        }
        if env.global_true(G_BOT_VS_HUMAN) && env.global_float(G_TEAM_TEAMS) == 2.0 {
            return done(env);
        }
        if env.global_true(G_USE_RANK) && env.global_true(G_RANK_AVAILABLE) {
            return done(env);
        }
        let world = env.global(G_WORLD);
        env.call(0, &[ent(world)])?;
        let world = env.global(G_WORLD);
        env.call(1, &[ent(world)])?;
        let (mut teams, mut players, mut smallest) = (0.0f32, 0.0f32, 0.0f32);
        for t in 0..4 {
            let n = env.global_float(G_TEAM + t);
            if n >= 0.0 {
                teams += 1.0;
                players += n;
                if t == 0 || n < smallest {
                    smallest = n;
                }
            }
        }
        if players <= 0.0 {
            env.call(2, &[])?;
            return done(env);
        }
        if teams < 2.0 {
            return done(env);
        }
        let toomany = smallest + 1.0;
        let mut flags = 0.0f32;
        for t in 0..4 {
            let bit = if env.global_float(G_TEAM + t) > toomany { (1 << t) as f32 } else { 0.0 };
            flags = if t == 0 { bit } else { flags + bit };
        }
        if flags == 0.0 {
            env.call(2, &[])?;
        }
        if force == 0.0 && env.global_float(G_FORCE) >= 0.0 {
            if flags != 0.0 {
                if env.global(G_NOTE) == 0 {
                    let message = env.function(7);
                    let note = env.call(3, &[[message, 0, 0]])?[0];
                    env.set_global(G_NOTE, note);
                    let customize = env.function(8);
                    env.set_field(note, F_CUSTOMIZE, customize)?;
                    if env.global_true(G_FORCE) {
                        env.set_field_float(note, F_DMG, env.global_float(G_TIME) + env.global_float(G_FORCE))?;
                        let reset = env.function(9);
                        env.set_field(note, F_RESET, reset)?;
                    }
                }
                let note = env.global(G_NOTE);
                env.set_field_float(note, F_CNT, flags)?;
                env.set_field_float(note, F_SENDFLAGS, 1.0)?;
                if env.global_true(G_FORCE) {
                    let think = env.function(6);
                    env.set_field(note, F_THINK, think)?;
                    env.set_field_float(note, F_NEXTTHINK, env.global_float(G_TIME))?;
                }
            }
            return done(env);
        }
        for t in 0..4 {
            if env.global_float(G_TEAM + t) > toomany {
                env.call(4, &[arg((t + 1) as f32)])?;
            }
        }
        if force != 0.0 {
            env.call(5, &[arg(0.0)])?;
        }
        done(env)
    }),
};

/// `team_change(pl, dteam, nobalance)` (`server/team.qc`): player `pl`
/// moved to team `dteam`, if that team is allowed. Refused (a notice
/// to real clients) in a campaign for a player already on a team, or
/// with `g_changeteam_banned` for one who has played. Unless
/// `nobalance`, with `g_balance_teams_prevent_imbalance` or
/// `g_balance_teams_force`, a move to another team is refused (a chat
/// line to real clients) when the new team, counted without bots, has
/// more players than the old one (only for a player already on a team)
/// or than any allowed team. A player alive on the move is killed
/// (`DEATH_TEAMCHANGE`), a spectator without a team brought in; then
/// the voice chat set up, and unless `nobalance`, a human's move from a
/// team sends a bot of the new team back to its spawn
/// (`PutClientInServer` with team -1) and the balance is checked. As
/// the QuakeC, "alive" counts `deadflag` 0 or past `DEAD_RESPAWNING`.
/// Switched by `sv_rust_team`.
pub(super) const TEAM_CHANGE: Rule = Rule {
    function: "team_change",
    cvar: "sv_rust_team",
    code: 0xb807690159803363,
    parms: &[1, 1, 1],
    returns: 0,
    fields: &["team", "wasplayer", "classname", "deadflag", "origin", "flags"],
    globals: &[
        "COLOR_TEAM1",
        "COLOR_TEAM2",
        "COLOR_TEAM3",
        "COLOR_TEAM4",
        "team1",
        "team2",
        "team3",
        "team4",
        "team1_bots",
        "team2_bots",
        "team3_bots",
        "team4_bots",
        "g_campaign",
        "g_changeteam_banned",
        "g_balance_teams_prevent_imbalance",
        "g_balance_teams_force",
        "g_balance_teams_use_rank",
        "rank_available",
        "self",
        "DEATH_TEAMCHANGE",
        "DEAD_RESPAWNING",
        "world",
        "client_max_count",
    ],
    calls: &[
        "team_teams_allowed",
        "clienttype",
        "print_to",
        "team_teams_count",
        "team_index",
        "player_set_team",
        "damage",
        "voip_setup",
        "spectator_to_player",
        "nextent",
        "vm_num_for_edict",
        "PutClientInServer",
        "team_balance_audit",
    ],
    strings: &["Team changes not allowed", "", "^1Cannot change to a team with higher rank", "^1Cannot change to a larger team", "player"],
    run: RuleRun::Acts(|env, a| {
        const F_TEAM: usize = 0;
        const F_WASPLAYER: usize = 1;
        const F_CLASSNAME: usize = 2;
        const F_DEADFLAG: usize = 3;
        const F_ORIGIN: usize = 4;
        const F_FLAGS: usize = 5;
        const G_COLOR: usize = 0;
        const G_TEAM: usize = 4;
        const G_BOTS: usize = 8;
        const G_CAMPAIGN: usize = 12;
        const G_BANNED: usize = 13;
        const G_PREVENT: usize = 14;
        const G_FORCE: usize = 15;
        const G_USE_RANK: usize = 16;
        const G_RANK_AVAILABLE: usize = 17;
        const G_SELF: usize = 18;
        const G_DEATH: usize = 19;
        const G_RESPAWNING: usize = 20;
        const G_WORLD: usize = 21;
        const G_MAX: usize = 22;
        const C_CLIENTTYPE: usize = 1;
        /// `VM_CLIENTTYPE_REAL`, `VM_CLIENTTYPE_BOT`, `PRINT_INFO`,
        /// `PRINT_CHAT`, `FL_CLIENT`: constants the program folds.
        const REAL: f32 = 1.0;
        const BOT: f32 = 2.0;
        const PRINT_INFO: f32 = 1.0;
        const PRINT_CHAT: f32 = 2.0;
        const FL_CLIENT: i32 = 8;
        let done = |env: &crate::vm::RuleEnv| Ok(Some([env.vm.globals[0]; 3]));
        let (pl, dteam, nobalance) = (a[0][0], f32::from_bits(a[1][0]), crate::vm::Vm::truth(a[2][0]));
        let is_real = |env: &mut crate::vm::RuleEnv, e: u32| -> anyhow::Result<bool> { Ok(f32::from_bits(env.call(C_CLIENTTYPE, &[ent(e)])?[0]) == REAL) };
        let print = |env: &mut crate::vm::RuleEnv, level: f32, text: usize| -> anyhow::Result<()> {
            let empty = env.string(1);
            env.call(2, &[ent(pl), arg(level), env.string(text), empty, empty, empty])?;
            Ok(())
        };
        env.call(0, &[ent(pl)])?;
        if let Some(t) = team_of(env, G_COLOR, dteam) {
            if env.global_float(G_TEAM + t) < 0.0 {
                return done(env);
            }
        }
        let teamchange = env.field_float(pl, F_TEAM)? > 0.0;
        if (env.global_true(G_CAMPAIGN) && teamchange) || (env.global_true(G_BANNED) && env.field_true(pl, F_WASPLAYER)?) {
            if is_real(env, pl)? {
                print(env, PRINT_INFO, 0)?;
            }
            return done(env);
        }
        if !nobalance && (env.global_true(G_PREVENT) || env.global_true(G_FORCE)) && env.field_float(pl, F_TEAM)? != dteam {
            env.call(3, &[ent(pl)])?;
            let cr: Vec<f32> = (0..4).map(|t| env.global_float(G_TEAM + t) - env.global_float(G_BOTS + t)).collect();
            let scount = team_of(env, G_COLOR, env.field_float(pl, F_TEAM)?).map_or(0.0, |t| cr[t]);
            let dcount = (0..4).find(|&t| dteam == env.global_float(G_COLOR + t) && env.global_float(G_TEAM + t) >= 0.0).map_or(0.0, |t| cr[t]);
            let largeteam = (teamchange && scount < dcount) || cr.iter().any(|&c| c >= 0.0 && dcount > c);
            if largeteam {
                if is_real(env, pl)? {
                    let ranked = env.global_true(G_USE_RANK) && env.global_true(G_RANK_AVAILABLE);
                    print(env, PRINT_CHAT, if ranked { 2 } else { 3 })?;
                }
                return done(env);
            }
        }
        if env.field_float(pl, F_TEAM)? == dteam {
            return done(env);
        }
        let oldself = env.global(G_SELF);
        let to = env.call(4, &[arg(dteam)])?[0];
        let from = env.call(4, &[[env.field(pl, F_TEAM)?, 0, 0]])?[0];
        env.call(5, &[ent(pl), [to, 0, 0], [from, 0, 0], arg(0.0)])?;
        if env.field_is(pl, F_CLASSNAME, b"player")? {
            let dead = env.field_float(pl, F_DEADFLAG)?;
            if dead == 0.0 || dead > env.global_float(G_RESPAWNING) {
                let origin = env.field_vector(pl, F_ORIGIN)?;
                let death = env.global(G_DEATH);
                env.call(6, &[ent(pl), ent(pl), ent(pl), arg(100000.0), [death, 0, 0], origin, vec3([0.0; 3])])?;
            }
        } else if !teamchange {
            env.set_global(G_SELF, pl);
            env.call(8, &[])?;
            env.set_global(G_SELF, oldself);
        }
        env.call(7, &[ent(pl)])?;
        if nobalance {
            return done(env);
        }
        if teamchange && is_real(env, pl)? {
            let mut e = env.global(G_WORLD);
            loop {
                e = env.call(9, &[ent(e)])?[0];
                if e == 0 || !(f32::from_bits(env.call(10, &[ent(e)])?[0]) <= env.global_float(G_MAX)) {
                    break;
                }
                if bitand(env.field_float(e, F_FLAGS)?, FL_CLIENT) == 0.0 || !env.field_is(e, F_CLASSNAME, b"player")? {
                    continue;
                }
                if f32::from_bits(env.call(C_CLIENTTYPE, &[ent(e)])?[0]) == BOT && env.field_float(e, F_TEAM)? == dteam {
                    env.set_field_float(e, F_TEAM, -1.0)?;
                    env.set_global(G_SELF, e);
                    env.call(11, &[])?;
                    env.set_global(G_SELF, oldself);
                    break;
                }
            }
        }
        env.call(12, &[arg(0.0)])?;
        done(env)
    }),
};

/// `team_shuffle_player_out(source_team)` (`server/team.qc`): one
/// client moved from team `source_team` (1 to 4) to the smallest
/// allowed team, announced to all. By `g_balance_teams_movetype`: 1 a
/// random one, 2 the best scoring (`SP_SCORE`), else the worst; a bot
/// rather than a human. The counts are moved as the QuakeC does: the
/// smallest team gains one, and the source team *gains* 1, 2, 3 or 4
/// (its number) instead of losing one. The client is cleared
/// (`player_clear`), put on its new team, killed if alive
/// (`DEATH_AUTOTEAMCHANGE`) and told its new team. A warning is
/// broadcast when there is no smallest team, no one to move, or a team
/// number out of range. Switched by `sv_rust_team`.
pub(super) const TEAM_SHUFFLE_PLAYER_OUT: Rule = Rule {
    function: "team_shuffle_player_out",
    cvar: "sv_rust_team",
    code: 0x2dc1bc5b5549d3d9,
    parms: &[1],
    returns: 0,
    fields: &["flags", "team", "scorekeeper", "deadflag", "origin"],
    globals: &[
        "team1",
        "team2",
        "team3",
        "team4",
        "COLOR_TEAM1",
        "COLOR_TEAM2",
        "COLOR_TEAM3",
        "COLOR_TEAM4",
        "world",
        "client_max_count",
        "g_balance_teams_movetype",
        "random_selection_chosen_ent",
        "SP_SCORE",
        "self",
        "DEAD_NO",
        "DEATH_AUTOTEAMCHANGE",
    ],
    calls: &[
        "print_all",
        "bprint",
        "random_selection_init",
        "random_selection_add",
        "nextent",
        "vm_num_for_edict",
        "clienttype",
        "scores##GETFP",
        "player_clear",
        "player_set_team",
        "damage",
        "team_colored_name",
        "print_to_spec",
    ],
    strings: &[
        "Rebalancing Teams",
        "",
        "warning: no smallest team\n",
        "warning: couldn't find a player to move from team\n",
        "warning: destination team invalid\n",
        "warning: source team invalid\n",
        "You have been moved into a different team to improve team balance\nYou are now on: {1}",
    ],
    run: RuleRun::Acts(|env, a| {
        const F_FLAGS: usize = 0;
        const F_TEAM: usize = 1;
        const F_SCOREKEEPER: usize = 2;
        const F_DEADFLAG: usize = 3;
        const F_ORIGIN: usize = 4;
        const G_TEAM: usize = 0;
        const G_COLOR: usize = 4;
        const G_WORLD: usize = 8;
        const G_MAX: usize = 9;
        const G_MOVETYPE: usize = 10;
        const G_CHOSEN: usize = 11;
        const G_SP_SCORE: usize = 12;
        const G_SELF: usize = 13;
        const G_DEAD_NO: usize = 14;
        const G_DEATH: usize = 15;
        const C_BPRINT: usize = 1;
        const C_CLIENTTYPE: usize = 6;
        /// `PRINT_INFO`, `PRINT_CENTER`, `VM_CLIENTTYPE_BOT`,
        /// `FL_CLIENT`: constants the program folds.
        const PRINT_INFO: f32 = 1.0;
        const PRINT_CENTER: f32 = 0.0;
        const BOT: f32 = 2.0;
        const FL_CLIENT: i32 = 8;
        let done = |env: &crate::vm::RuleEnv| Ok(Some([env.vm.globals[0]; 3]));
        let source = f32::from_bits(a[0][0]);
        let empty = env.string(1);
        env.call(0, &[arg(PRINT_INFO), env.string(0), empty, empty, empty])?;
        let (mut smallest, mut count) = (0.0f32, 999999999.0f32);
        for t in 0..4 {
            let n = env.global_float(G_TEAM + t);
            if n >= 0.0 && n < count {
                smallest = (t + 1) as f32;
                count = n;
            }
        }
        if smallest == 0.0 {
            env.call(C_BPRINT, &[env.string(2)])?;
            return done(env);
        }
        let steam = (1..=4).find(|&t| source == t as f32).map_or(0.0, |t| env.global_float(G_COLOR + t - 1));
        // The clients (`CLIENT_FOR_EACH`), in entity order.
        let mut clients = Vec::new();
        let mut e = env.global(G_WORLD);
        loop {
            e = env.call(4, &[ent(e)])?[0];
            if e == 0 || !(f32::from_bits(env.call(5, &[ent(e)])?[0]) <= env.global_float(G_MAX)) {
                break;
            }
            if bitand(env.field_float(e, F_FLAGS)?, FL_CLIENT) != 0.0 {
                clients.push(e);
            }
        }
        let world = env.global(G_WORLD);
        let (mut bot, mut player) = (world, world);
        let movetype = env.global_float(G_MOVETYPE);
        if movetype == 1.0 {
            for want_bot in [true, false] {
                env.call(2, &[])?;
                for &e in &clients {
                    if env.field_float(e, F_TEAM)? == steam && (f32::from_bits(env.call(C_CLIENTTYPE, &[ent(e)])?[0]) == BOT) == want_bot {
                        env.call(3, &[ent(e), arg(0.0), empty, arg(1.0), arg(1.0)])?;
                    }
                }
                let chosen = env.global(G_CHOSEN);
                if want_bot {
                    bot = chosen;
                } else {
                    player = chosen;
                }
            }
        } else {
            let best = movetype == 2.0;
            let (mut bot_score, mut player_score) = (0.0f32, 0.0f32);
            for &e in &clients {
                let keeper = env.field(e, F_SCOREKEEPER)?;
                let field = env.global_float(G_SP_SCORE);
                let score = super::score::score_read(env, 7, keeper, field)?;
                if env.field_float(e, F_TEAM)? != steam {
                    continue;
                }
                let better = |selected: u32, selected_score: f32| selected == 0 || if best { score > selected_score } else { score < selected_score };
                if f32::from_bits(env.call(C_CLIENTTYPE, &[ent(e)])?[0]) == BOT {
                    if better(bot, bot_score) {
                        bot = e;
                        bot_score = score;
                    }
                } else if better(player, player_score) {
                    player = e;
                    player_score = score;
                }
            }
        }
        let selected = if bot != world { bot } else { player };
        if selected == 0 {
            env.call(C_BPRINT, &[env.string(3)])?;
            return done(env);
        }
        let Some(to) = (1..=4).find(|&t| smallest == t as f32) else {
            env.call(C_BPRINT, &[env.string(4)])?;
            return done(env);
        };
        env.set_global_float(G_TEAM + to - 1, env.global_float(G_TEAM + to - 1) + 1.0);
        let Some(from) = (1..=4).find(|&t| source == t as f32) else {
            env.call(C_BPRINT, &[env.string(5)])?;
            return done(env);
        };
        env.set_global_float(G_TEAM + from - 1, env.global_float(G_TEAM + from - 1) + from as f32);
        let oldself = env.global(G_SELF);
        env.set_global(G_SELF, selected);
        env.call(8, &[arg(0.0)])?;
        env.set_global(G_SELF, oldself);
        env.call(9, &[ent(selected), arg(smallest), arg(source), arg(0.0)])?;
        if env.field_float(selected, F_DEADFLAG)? == env.global_float(G_DEAD_NO) {
            let origin = env.field_vector(selected, F_ORIGIN)?;
            let death = env.global(G_DEATH);
            env.call(10, &[ent(selected), ent(selected), ent(selected), arg(100000.0), [death, 0, 0], origin, vec3([0.0; 3])])?;
        }
        let team = env.field(selected, F_TEAM)?;
        let name = env.call(11, &[[team, 0, 0]])?[0];
        env.call(12, &[ent(selected), arg(PRINT_CENTER), env.string(6), [name, 0, 0], empty, empty])?;
        done(env)
    }),
};
