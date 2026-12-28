//! The scores' order (`server/score.qc`), its arithmetic in
//! [`rexuiz_game::score`].

use super::float;
use crate::vm::{Rule, RuleCtx, RuleRun};
use rexuiz_game::score::{FIELDS, TEAM_FIELDS, compare_players};

/// `score_compare_players` (`server/score.qc`): which of two players
/// ranks first, comparing their score fields (`scores[]`) by the
/// priorities of their flags (`score_flags[]`). Sorting the scoreboard
/// calls it most, the server's costliest QuakeC with its array getters.
/// Switched by `sv_rust_score_compare`.
pub(super) const SCORE_COMPARE_PLAYERS: Rule = Rule {
    function: "score_compare_players",
    cvar: "sv_rust_score_compare",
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
