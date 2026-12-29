//! The scores' order (`server/score.qc`), its arithmetic in
//! [`rexuiz_game::score`].

use super::float;
use crate::vm::{Rule, RuleCtx, RuleEnv, RuleRun, Vm};
use rexuiz_game::quakec::bitand;
use rexuiz_game::score::{FIELDS, TEAM_FIELDS, compare_players, status_part};

/// `score_compare_players` (`server/score.qc`): which of two players
/// ranks first, comparing their score fields (`scores[]`) by the
/// priorities of their flags (`score_flags[]`). Sorting the scoreboard
/// calls it most, the server's costliest QuakeC with its array getters.
/// Switched by `sv_rust_score_compare`.
pub(super) const SCORE_COMPARE_PLAYERS: Rule = Rule {
    function: "score_compare_players",
    cvar: "sv_rust_score_compare",
    code: 0x651c294861d0c4e3,
    parms: &[1, 1],
    returns: 1,
    fields: &["scores"],
    globals: &["score_flags"],
    calls: &[],
    strings: &[],
    run: RuleRun::Reads(score_compare_players),
};

/// `score_compare_teams` (`server/score.qc`): the same for two teams'
/// score keepers, their first fields by the team flags
/// (`score_team_flags[]`). Switched by `sv_rust_score_compare` too.
pub(super) const SCORE_COMPARE_TEAMS: Rule = Rule {
    function: "score_compare_teams",
    cvar: "sv_rust_score_compare",
    code: 0x6b7e83f425615d6a,
    parms: &[1, 1],
    returns: 1,
    fields: &["scores"],
    globals: &["score_team_flags"],
    calls: &[],
    strings: &[],
    run: RuleRun::Reads(score_compare_teams),
};

/// `float(entity t1, entity t2)`.
fn score_compare_players(ctx: &RuleCtx, a: &[[u32; 3]]) -> Option<[u32; 3]> {
    compare(ctx, a, FIELDS)
}

/// `float(entity t1, entity t2)`.
fn score_compare_teams(ctx: &RuleCtx, a: &[[u32; 3]]) -> Option<[u32; 3]> {
    compare(ctx, a, TEAM_FIELDS)
}

/// Two score keepers compared by their first `n` score fields and the
/// rule's flags array. A world entity ranks after any other.
fn compare(ctx: &RuleCtx, a: &[[u32; 3]], n: usize) -> Option<[u32; 3]> {
    let (t1, t2) = (a[0][0], a[1][0]);
    if t1 == 0 || t2 == 0 {
        // `(!t2) - !t1`.
        let not = |e: u32| if e == 0 { 1.0f32 } else { 0.0 };
        return float(not(t2) - not(t1));
    }
    let mut fields = Vec::with_capacity(n);
    for i in 0..n {
        fields.push((ctx.field_float_at(t1, 0, i)?, ctx.field_float_at(t2, 0, i)?, ctx.global_float_at(0, i)));
    }
    float(compare_players(fields.into_iter()))
}

/// `score_player_string` (`server/score.qc`): a player's scores as a
/// status string, `"12,3"`: the primary fields, then the secondary
/// unless `shortString` is 2, then the others if it is 0; for the world,
/// the fields' labels (by `score_log_label`). The server's status and
/// each client's (`score_winning_condition_helper`) every frame. The
/// strings are made by the same builtins, in the same order, so the
/// temporary strings keep their numbers; the score arrays are read
/// directly, not through FTEQCC's getters. `sv_rust_score_strings`.
pub(super) const SCORE_PLAYER_STRING: Rule = Rule {
    function: "score_player_string",
    cvar: "sv_rust_score_strings",
    code: 0x987dcd5785dcbad4,
    parms: &[1, 1],
    returns: 1,
    fields: &["scorekeeper", "scores"],
    globals: &["score_flags", "score_label"],
    calls: &["vm_ftos", "vm_strcat", "vm_strlen", "vm_substring", "score_log_label"],
    strings: &["", ","],
    run: RuleRun::Acts(score_player_string),
};

/// `string(entity pl, float shortString)`.
fn score_player_string(env: &mut RuleEnv, a: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    const SCOREKEEPER: usize = 0;
    const SCORES: usize = 1;
    const G_FLAGS: usize = 0;
    const G_LABEL: usize = 1;
    const F_FTOS: usize = 0;
    const F_STRCAT: usize = 1;
    const F_STRLEN: usize = 2;
    const F_SUBSTRING: usize = 3;
    const F_LOG_LABEL: usize = 4;
    const S_EMPTY: usize = 0;
    const S_COMMA: usize = 1;
    let (pl, short) = (a[0][0], f32::from_bits(a[1][0]));
    let comma = env.string(S_COMMA);
    let mut out = env.string(S_EMPTY);
    let sk = if pl == 0 { 0 } else { env.field(pl, SCOREKEEPER)? };
    if pl != 0 && !Vm::truth(sk) {
        return Ok(Some(out));
    }
    for part in 0..3 {
        for i in 0..FIELDS {
            let flags = f32::from_bits(env.global_at(G_FLAGS, i));
            if !status_part(flags, part, short) {
                continue;
            }
            let piece = if pl == 0 {
                let label = env.global_at(G_LABEL, i);
                env.call(F_LOG_LABEL, &[[label, 0, 0], [flags.to_bits(), 0, 0]])?
            } else {
                let Some(score) = env.field_by_ofs(sk, env.field_ofs(SCORES) + i as u32)? else { return Ok(None) };
                env.call(F_FTOS, &[[score, 0, 0]])?
            };
            out = env.call(F_STRCAT, &[out, piece, comma])?;
        }
    }
    // Without the last comma.
    let length = f32::from_bits(env.call(F_STRLEN, &[out])?[0]);
    out = env.call(F_SUBSTRING, &[out, [0.0f32.to_bits(), 0, 0], [(length - 1.0).to_bits(), 0, 0]])?;
    Ok(Some(out))
}

/// `world_winners_clear` (`server/world.qc`): before the winners are
/// marked, no client (`FL_CLIENT`, among the first `client_max_count`
/// entities in use) is one (`winning` 0). Switched by
/// `sv_rust_winners_clear`.
pub(super) const WORLD_WINNERS_CLEAR: Rule = Rule {
    function: "world_winners_clear",
    cvar: "sv_rust_winners_clear",
    code: 0xf76c999ad5f29fee,
    parms: &[],
    returns: 0,
    fields: &["flags", "winning"],
    globals: &["client_max_count"],
    calls: &["nextent", "vm_num_for_edict"],
    strings: &[],
    run: RuleRun::Acts(world_winners_clear),
};

/// `void(void)`.
fn world_winners_clear(env: &mut RuleEnv, _: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    const FLAGS: usize = 0;
    const WINNING: usize = 1;
    const G_CLIENT_MAX_COUNT: usize = 0;
    const F_NEXTENT: usize = 0;
    const F_NUM_FOR_EDICT: usize = 1;
    /// `FL_CLIENT`.
    const FL_CLIENT: i32 = 8;
    let mut e = 0;
    loop {
        e = env.call(F_NEXTENT, &[[e, 0, 0]])?[0];
        if !Vm::truth(e) || !(f32::from_bits(env.call(F_NUM_FOR_EDICT, &[[e, 0, 0]])?[0]) <= env.global_float(G_CLIENT_MAX_COUNT)) {
            break;
        }
        if bitand(env.field_float(e, FLAGS)?, FL_CLIENT) != 0.0 {
            env.set_field_float(e, WINNING, 0.0)?;
        }
    }
    Ok(Some([env.vm.globals[0]; 3]))
}

/// `damage_score_player_damage_handle` (`server/damage/score.qc`): an
/// attacker with a score counts the damage it deals (`DAMAGE_SCORE`) to
/// another, out of teams or to another team, unless by the Port-O-Launch
/// (`WEAPON_PORTO`, 10). Then the chain goes on
/// (`damage_score_player_damage_handle_next`), whose result it returns.
/// Switched by `sv_rust_damage_handlers`.
pub(super) const DAMAGE_SCORE_PLAYER_DAMAGE_HANDLE: Rule = Rule {
    function: "damage_score_player_damage_handle",
    cvar: "sv_rust_damage_handlers",
    code: 0x0ec410f67b5db980,
    parms: &[1, 1, 1, 1, 3, 3],
    returns: 1,
    fields: &["scorekeeper", "team"],
    globals: &["team_teams", "self", "DAMAGE_SCORE", "damage_score_player_damage_handle_next"],
    calls: &["score_player_add"],
    strings: &[],
    run: RuleRun::Acts(damage_score_player_damage_handle),
};

/// `float(entity inflictor, entity attacker, float _damage, float
/// deathtype, vector hitloc, vector force)`.
fn damage_score_player_damage_handle(env: &mut RuleEnv, args: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    const SCOREKEEPER: usize = 0;
    const TEAM: usize = 1;
    const G_TEAMS: usize = 0;
    const G_SELF: usize = 1;
    const G_DAMAGE_SCORE: usize = 2;
    const G_NEXT: usize = 3;
    const F_SCORE_PLAYER_ADD: usize = 0;
    /// `WEAPON_PORTO`.
    const PORTO: f32 = 10.0;
    let attacker = args[1][0];
    let me = env.global(G_SELF);
    if env.field_true(attacker, SCOREKEEPER)?
        && (!env.global_true(G_TEAMS) || env.field_float(attacker, TEAM)? != env.field_float(me, TEAM)?)
        && attacker != me
        && f32::from_bits(args[3][0]) != PORTO
    {
        env.call(F_SCORE_PLAYER_ADD, &[[attacker, 0, 0], [env.global(G_DAMAGE_SCORE), 0, 0], args[2]])?;
    }
    Ok(Some(env.call_function(env.global(G_NEXT) as usize, args)?))
}
