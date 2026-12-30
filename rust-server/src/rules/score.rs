//! The scores' order (`server/score.qc`), its arithmetic in
//! [`rexuiz_game::score`].

use super::{arg, float};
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

/// `score_team_string(tm, shortString)` (`server/score.qc`): a team's
/// scores (`tm` 1 to 16) or, for 0, the team fields' labels, as a
/// status string. Its tests read `flags & MASK == PRIO` as FTEQCC
/// compiles them, `flags & (MASK == PRIO)`: the primary and secondary
/// parts AND with 0 and add nothing, the third (`shortString` 0) ANDs
/// with 1 twice: fields with flag 1 (lower is better). Labels go over
/// `SCORE_FILEDS_MAX` (20) team fields, past the 2 there are, through
/// the arrays' getters as the QuakeC (what they read there is theirs);
/// scores over `SCORE_TEAM_FIELDS_MAX` (2). The getters, `ftos`,
/// `strcat` and the labels are called in the QuakeC's order, the last
/// comma cut. `sv_rust_score_strings`.
pub(super) const SCORE_TEAM_STRING: Rule = Rule {
    function: "score_team_string",
    cvar: "sv_rust_score_strings",
    code: 0x5d6edd2b5273c17a,
    parms: &[1, 1],
    returns: 1,
    fields: &[],
    globals: &[],
    calls: &["score_team_flags##GET", "score_team_label##GET", "score_teem_keepers##GET", "scores##GETFP", "score_log_label", "vm_ftos", "vm_strcat", "vm_strlen", "vm_substring"],
    strings: &["", ","],
    run: RuleRun::Acts(score_team_string),
};

/// `string(float tm, float shortString)`.
fn score_team_string(env: &mut RuleEnv, a: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    const F_FLAGS: usize = 0;
    const F_LABEL: usize = 1;
    const F_KEEPERS: usize = 2;
    const F_SCORES: usize = 3;
    const F_LOG_LABEL: usize = 4;
    const F_FTOS: usize = 5;
    const F_STRCAT: usize = 6;
    const F_STRLEN: usize = 7;
    const F_SUBSTRING: usize = 8;
    let (tm, short) = (f32::from_bits(a[0][0]), f32::from_bits(a[1][0]));
    let comma = env.string(1);
    let mut out = env.string(0);
    let flags = |env: &mut RuleEnv, i: usize| -> anyhow::Result<f32> { Ok(f32::from_bits(env.call(F_FLAGS, &[[(i as f32).to_bits(), 0, 0]])?[0])) };
    let (count, keeper) = if tm == 0.0 {
        (FIELDS, None)
    } else {
        let sk = env.call(F_KEEPERS, &[[(tm - 1.0).to_bits(), 0, 0]])?[0];
        if !Vm::truth(sk) {
            return Ok(Some(out));
        }
        (TEAM_FIELDS, Some(sk))
    };
    // The primary part, then the secondary unless `shortString` is 2 or
    // more: each field's flags read, ANDed with 0.
    for part in 0..2 {
        if part == 1 && short >= 2.0 {
            continue;
        }
        for i in 0..count {
            let _ = bitand(flags(env, i)?, 0);
        }
    }
    if short < 1.0 {
        for i in 0..count {
            if bitand(flags(env, i)?, 1) == 0.0 || bitand(flags(env, i)?, 1) == 0.0 {
                continue;
            }
            let piece = match keeper {
                None => {
                    let f = flags(env, i)?;
                    let label = env.call(F_LABEL, &[[(i as f32).to_bits(), 0, 0]])?;
                    env.call(F_LOG_LABEL, &[label, [f.to_bits(), 0, 0]])?
                }
                Some(sk) => {
                    let field = env.call(F_SCORES, &[[(i as f32).to_bits(), 0, 0]])?[0];
                    let Some(score) = env.field_by_ofs(sk, field)? else { return Ok(None) };
                    env.call(F_FTOS, &[[score, 0, 0]])?
                }
            };
            out = env.call(F_STRCAT, &[out, piece, comma])?;
        }
    }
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

/// `VM_CLIENTTYPE_DISCONNECTED`: `clienttype` of a slot nobody holds.
const CLIENTTYPE_DISCONNECTED: f32 = 0.0;
/// `SCORE_FILEDS_MAX` (sic): the player score fields.
const SCORE_FIELDS_MAX: f32 = 20.0;

/// Field `scorefield` of `scores[]` on `e`, through `scores##GETFP`
/// (call `getfp`).
pub(super) fn score_read(env: &mut RuleEnv, getfp: usize, e: u32, scorefield: f32) -> anyhow::Result<f32> {
    let ofs = env.call(getfp, &[super::arg(scorefield)])?[0];
    let v = env.field_by_ofs(e, ofs)?.ok_or_else(|| anyhow::anyhow!("scores[{scorefield}] past the fields"))?;
    Ok(f32::from_bits(v))
}

/// `scores[scorefield]` of `e` set to `v`, its offset asked again from
/// `scores##GETFP` as the QuakeC does.
fn score_write(env: &mut RuleEnv, getfp: usize, e: u32, scorefield: f32, v: f32) -> anyhow::Result<()> {
    let ofs = env.call(getfp, &[super::arg(scorefield)])?[0];
    env.set_field_by_ofs(e, ofs, v.to_bits())
}

/// Whether a string the QuakeC compares with `""` is empty.
fn is_empty(env: &RuleEnv, s: u32) -> bool {
    env.vm.string(s as i32).is_empty()
}

/// `score_player_add` (`server/score.qc`): `score` added to player
/// `player`'s score field `scorefield` (0 to 19) and the new value
/// returned; nothing (0) for a free slot, a wrong field (with a
/// backtrace), before the scores exist or once the map is over. A change
/// of a labelled field is sent later (`score_send_delayed`, bit
/// `2^scorefield`). Switched by `sv_rust_score_helpers`.
pub(super) const SCORE_PLAYER_ADD: Rule = Rule {
    function: "score_player_add",
    cvar: "sv_rust_score_helpers",
    code: 0x9cc7b923f534b084,
    parms: &[1, 1, 1],
    returns: 1,
    fields: &[],
    globals: &["score_initialized", "map_finished"],
    calls: &["clienttype", "backtrace", "score_keeper_get", "score_label##GET", "pow", "score_send_delayed", "scores##GETFP"],
    strings: &["incorrect score field"],
    run: RuleRun::Acts(score_player_add),
};

/// `float(entity player, float scorefield, float score)`.
fn score_player_add(env: &mut RuleEnv, args: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    const G_INITIALIZED: usize = 0;
    const G_FINISHED: usize = 1;
    const F_TYPE: usize = 0;
    const F_BACKTRACE: usize = 1;
    const F_KEEPER: usize = 2;
    const F_LABEL: usize = 3;
    const F_POW: usize = 4;
    const F_SEND: usize = 5;
    const F_GETFP: usize = 6;
    let (player, scorefield, score) = (args[0], f32::from_bits(args[1][0]), f32::from_bits(args[2][0]));
    if f32::from_bits(env.call(F_TYPE, &[player])?[0]) == CLIENTTYPE_DISCONNECTED {
        return Ok(float(0.0));
    }
    if scorefield < 0.0 || scorefield >= SCORE_FIELDS_MAX {
        let text = env.string(0);
        env.call(F_BACKTRACE, &[text])?;
        return Ok(float(0.0));
    }
    if !env.global_true(G_INITIALIZED) || env.global_true(G_FINISHED) {
        return Ok(float(0.0));
    }
    let s = env.call(F_KEEPER, &[player])?[0];
    if score != 0.0 {
        let label = env.call(F_LABEL, &[super::arg(scorefield)])?[0];
        if !is_empty(env, label) {
            let bit = env.call(F_POW, &[super::arg(2.0), super::arg(scorefield)])?;
            env.call(F_SEND, &[super::ent(s), bit])?;
        }
    }
    let newscore = score_read(env, F_GETFP, s, scorefield)? + score;
    score_write(env, F_GETFP, s, scorefield, newscore)?;
    Ok(float(newscore))
}

/// `score_player_set` (`server/score.qc`): player `player`'s score
/// field `scorefield` set to `score`, sent later whatever its label, and
/// `score` returned; nothing (0) as for `score_player_add`. Switched by
/// `sv_rust_score_helpers`.
pub(super) const SCORE_PLAYER_SET: Rule = Rule {
    function: "score_player_set",
    cvar: "sv_rust_score_helpers",
    code: 0x1b04ad43cb8d0039,
    parms: &[1, 1, 1],
    returns: 1,
    fields: &[],
    globals: &["score_initialized", "map_finished"],
    calls: &["clienttype", "backtrace", "score_keeper_get", "pow", "score_send_delayed", "scores##GETFP"],
    strings: &["incorrect score field"],
    run: RuleRun::Acts(score_player_set),
};

/// `float(entity player, float scorefield, float score)`.
fn score_player_set(env: &mut RuleEnv, args: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    const G_INITIALIZED: usize = 0;
    const G_FINISHED: usize = 1;
    const F_TYPE: usize = 0;
    const F_BACKTRACE: usize = 1;
    const F_KEEPER: usize = 2;
    const F_POW: usize = 3;
    const F_SEND: usize = 4;
    const F_GETFP: usize = 5;
    let (player, scorefield, score) = (args[0], f32::from_bits(args[1][0]), f32::from_bits(args[2][0]));
    if f32::from_bits(env.call(F_TYPE, &[player])?[0]) == CLIENTTYPE_DISCONNECTED {
        return Ok(float(0.0));
    }
    if scorefield < 0.0 || scorefield >= SCORE_FIELDS_MAX {
        let text = env.string(0);
        env.call(F_BACKTRACE, &[text])?;
        return Ok(float(0.0));
    }
    if !env.global_true(G_INITIALIZED) || env.global_true(G_FINISHED) {
        return Ok(float(0.0));
    }
    let s = env.call(F_KEEPER, &[player])?[0];
    let bit = env.call(F_POW, &[super::arg(2.0), super::arg(scorefield)])?;
    env.call(F_SEND, &[super::ent(s), bit])?;
    score_write(env, F_GETFP, s, scorefield, score)?;
    Ok(Some([args[2][0], 0, 0]))
}

/// `score_touch` (`server/score.qc`): player `e`'s team score field
/// (`SP_TEAM`) set to its team. Switched by `sv_rust_score_helpers`.
pub(super) const SCORE_TOUCH: Rule = Rule {
    function: "score_touch",
    cvar: "sv_rust_score_helpers",
    code: 0xdd1b58bf639b70f8,
    parms: &[1],
    returns: 0,
    fields: &["team"],
    globals: &["SP_TEAM"],
    calls: &["score_player_set"],
    strings: &[],
    run: RuleRun::Acts(|env, args| {
        let team = env.field(args[0][0], 0)?;
        let field = env.global(0);
        env.call(0, &[args[0], [field, 0, 0], [team, 0, 0]])?;
        Ok(Some([env.vm.globals[0]; 3]))
    }),
};

/// `score_team_add_to` (`server/score.qc`): `score` (none once the map
/// is over) added to team `t`'s (1 to 15) score field `scorefield`, the
/// new value returned; 0 before the scores exist, and 0 with a message
/// for a wrong or unknown team. A labelled field's change marks the team
/// keeper's `SendFlags`. Switched by `sv_rust_score_helpers`.
pub(super) const SCORE_TEAM_ADD_TO: Rule = Rule {
    function: "score_team_add_to",
    cvar: "sv_rust_score_helpers",
    code: 0x21265915f572b7f5,
    parms: &[1, 1, 1],
    returns: 1,
    fields: &["SendFlags"],
    globals: &["map_finished", "score_initialized"],
    calls: &["print", "score_teem_keepers##GET", "score_team_label##GET", "pow", "scores##GETFP"],
    strings: &["Adding score to invalid team!\n", "Adding score to unknown team!\n"],
    run: RuleRun::Acts(score_team_add_to),
};

/// `float(float t, float scorefield, float score)`.
fn score_team_add_to(env: &mut RuleEnv, args: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    const SENDFLAGS: usize = 0;
    const G_FINISHED: usize = 0;
    const G_INITIALIZED: usize = 1;
    const F_PRINT: usize = 0;
    const F_KEEPERS: usize = 1;
    const F_LABEL: usize = 2;
    const F_POW: usize = 3;
    const F_GETFP: usize = 4;
    let (t, scorefield) = (f32::from_bits(args[0][0]), f32::from_bits(args[1][0]));
    let mut score = f32::from_bits(args[2][0]);
    if env.global_true(G_FINISHED) {
        score = 0.0;
    }
    if !env.global_true(G_INITIALIZED) {
        return Ok(float(0.0));
    }
    if t <= 0.0 || t >= 16.0 {
        let text = env.string(0);
        env.call(F_PRINT, &[text])?;
        return Ok(float(0.0));
    }
    let s = env.call(F_KEEPERS, &[super::arg(t - 1.0)])?[0];
    if s == 0 {
        let text = env.string(1);
        env.call(F_PRINT, &[text])?;
        return Ok(float(0.0));
    }
    if score != 0.0 {
        let label = env.call(F_LABEL, &[super::arg(scorefield)])?[0];
        if !is_empty(env, label) {
            let flags = env.field_float(s, SENDFLAGS)?;
            let bit = f32::from_bits(env.call(F_POW, &[super::arg(2.0), super::arg(scorefield)])?[0]);
            env.set_field_float(s, SENDFLAGS, rexuiz_game::quakec::bitor(flags, bit as i32))?;
        }
    }
    let newscore = score_read(env, F_GETFP, s, scorefield)? + score;
    score_write(env, F_GETFP, s, scorefield, newscore)?;
    Ok(float(newscore))
}

/// `score_team_add` (`server/score.qc`): `score_team_add_to` for
/// `player`'s team; 0 for a free slot. Switched by
/// `sv_rust_score_helpers`.
pub(super) const SCORE_TEAM_ADD: Rule = Rule {
    function: "score_team_add",
    cvar: "sv_rust_score_helpers",
    code: 0x54151402d8040b1d,
    parms: &[1, 1, 1],
    returns: 1,
    fields: &["team"],
    globals: &[],
    calls: &["clienttype", "score_team_add_to"],
    strings: &[],
    run: RuleRun::Acts(|env, args| {
        if f32::from_bits(env.call(0, &[args[0]])?[0]) == CLIENTTYPE_DISCONNECTED {
            return Ok(float(0.0));
        }
        let team = env.field(args[0][0], 0)?;
        let r = env.call(1, &[[team, 0, 0], args[1], args[2]])?;
        Ok(Some([r[0], 0, 0]))
    }),
};

/// `score_player_team_add` (`server/score.qc`): `score` added to
/// `player`'s field `pscorefield` and, in team games (team keepers
/// exist), to its team's `tscorefield`; the last new value returned.
/// Switched by `sv_rust_score_helpers`.
pub(super) const SCORE_PLAYER_TEAM_ADD: Rule = Rule {
    function: "score_player_team_add",
    cvar: "sv_rust_score_helpers",
    code: 0xcb66df0f5212c0f0,
    parms: &[1, 1, 1, 1],
    returns: 1,
    fields: &[],
    globals: &["score_team_entities_count"],
    calls: &["score_player_add", "score_team_add"],
    strings: &[],
    run: RuleRun::Acts(|env, args| {
        let mut r = env.call(0, &[args[0], args[1], args[3]])?[0];
        if env.global_true(0) {
            r = env.call(1, &[args[0], args[2], args[3]])?[0];
        }
        Ok(Some([r, 0, 0]))
    }),
};

/// `score_give_frag` (`server/score.qc`): a death counted for `targ`
/// and, unless the map is over, `attacker` gone or players independent,
/// the frag for `attacker`: a suicide, a team kill (-1 kill) or a kill
/// by the sign of `f`; then `f` as the modes change it
/// (`plugin_chain_score_give_frag_mod`) added to its score with
/// `score_have_score`. Switched by `sv_rust_score_helpers`.
pub(super) const SCORE_GIVE_FRAG: Rule = Rule {
    function: "score_give_frag",
    cvar: "sv_rust_score_helpers",
    code: 0x33bbca624bef94d7,
    parms: &[1, 1, 1],
    returns: 0,
    fields: &[],
    globals: &["map_finished", "SP_DEATHS", "player_independent", "SP_SUICIDES", "SP_KILLS", "score_have_score", "SP_SCORE", "ST_SCORE"],
    calls: &["score_player_add", "clienttype", "plugin_chain_score_give_frag_mod", "score_player_team_add"],
    strings: &[],
    run: RuleRun::Acts(score_give_frag),
};

/// `void(entity attacker, entity targ, float f)`.
fn score_give_frag(env: &mut RuleEnv, args: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    use super::arg;
    const G_FINISHED: usize = 0;
    const G_DEATHS: usize = 1;
    const G_INDEPENDENT: usize = 2;
    const G_SUICIDES: usize = 3;
    const G_KILLS: usize = 4;
    const G_HAVE_SCORE: usize = 5;
    const G_SCORE: usize = 6;
    const G_TSCORE: usize = 7;
    const F_ADD: usize = 0;
    const F_TYPE: usize = 1;
    const F_MOD: usize = 2;
    const F_TEAM_ADD: usize = 3;
    let (attacker, targ, f) = (args[0], args[1], f32::from_bits(args[2][0]));
    if env.global_true(G_FINISHED) {
        return Ok(Some([env.vm.globals[0]; 3]));
    }
    let deaths = env.global(G_DEATHS);
    env.call(F_ADD, &[targ, [deaths, 0, 0], arg(1.0)])?;
    if f32::from_bits(env.call(F_TYPE, &[attacker])?[0]) == CLIENTTYPE_DISCONNECTED || env.global_true(G_INDEPENDENT) {
        return Ok(Some([env.vm.globals[0]; 3]));
    }
    let (field, n) = if f < 0.0 {
        if targ[0] == attacker[0] { (G_SUICIDES, 1.0) } else { (G_KILLS, -1.0) }
    } else {
        (G_KILLS, 1.0)
    };
    let field = env.global(field);
    env.call(F_ADD, &[attacker, [field, 0, 0], arg(n)])?;
    let f = env.call(F_MOD, &[attacker, targ, args[2]])?;
    if Vm::truth(f[0]) && env.global_true(G_HAVE_SCORE) {
        let (sp, st) = (env.global(G_SCORE), env.global(G_TSCORE));
        env.call(F_TEAM_ADD, &[attacker, [sp, 0, 0], [st, 0, 0], f])?;
    }
    Ok(Some([env.vm.globals[0]; 3]))
}

/// `score_keeper_get` (`server/score.qc`): player `player`'s score
/// keeper; a wrong one (not thinking `score_send_delayed_think`, or none,
/// with a backtrace) told and replaced by its own keeper found among the
/// "scorekeeper" entities, else a new one (`score_attach`, `score_touch`).
/// Switched by `sv_rust_score_helpers`.
pub(super) const SCORE_KEEPER_GET: Rule = Rule {
    function: "score_keeper_get",
    cvar: "sv_rust_score_helpers",
    code: 0x93ad3060afe7e117,
    parms: &[1],
    returns: 1,
    fields: &["scorekeeper", "think", "netname", "classname", "owner"],
    globals: &["score_send_delayed_think"],
    calls: &["print", "find", "score_attach", "score_touch", "backtrace"],
    strings: &["player ", " have wrong scorekeeper, fixing\n", "scorekeeper", "Adding score to unknown player!"],
    run: RuleRun::Acts(score_keeper_get),
};

/// `entity(entity player)`.
fn score_keeper_get(env: &mut RuleEnv, args: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    use super::ent;
    const SCOREKEEPER: usize = 0;
    const THINK: usize = 1;
    const NETNAME: usize = 2;
    const CLASSNAME: usize = 3;
    const OWNER: usize = 4;
    const G_THINK: usize = 0;
    const F_PRINT: usize = 0;
    const F_FIND: usize = 1;
    const F_ATTACH: usize = 2;
    const F_TOUCH: usize = 3;
    const F_BACKTRACE: usize = 4;
    let player = args[0][0];
    let e = env.field(player, SCOREKEEPER)?;
    if e == 0 {
        let text = env.string(3);
        env.call(F_BACKTRACE, &[text])?;
    } else if env.field(e, THINK)? == env.global(G_THINK) {
        return Ok(Some([e, 0, 0]));
    }
    let name = env.field(player, NETNAME)?;
    let (a, b) = (env.string(0), env.string(1));
    env.call(F_PRINT, &[a, [name, 0, 0], b])?;
    let class = [env.field_ofs(CLASSNAME), 0, 0];
    let mut e = 0;
    loop {
        let wanted = env.string(2);
        e = env.call(F_FIND, &[ent(e), class, wanted])?[0];
        if e == 0 {
            break;
        }
        if env.field(e, OWNER)? == player {
            env.set_field(player, SCOREKEEPER, e)?;
            return Ok(Some([e, 0, 0]));
        }
    }
    env.set_field(player, SCOREKEEPER, 0)?;
    env.call(F_ATTACH, &[ent(player)])?;
    env.call(F_TOUCH, &[ent(player)])?;
    let e = env.field(player, SCOREKEEPER)?;
    Ok(Some([e, 0, 0]))
}

/// `SCORE_FLAG_NOCLEAR`, `SCORE_FLAG_HIDDEN` (`common/constants.qh`): a
/// field kept by `score_clear`, a field never sent.
const SCORE_FLAG_NOCLEAR: i32 = 16;
const SCORE_FLAG_HIDDEN: i32 = 32;
/// `SCORE_TEAM_FIELDS_MAX`: the team score fields.
const SCORE_TEAM_FIELDS_MAX: f32 = 2.0;

/// `score_send_delayed_think` (`server/score.qc`): a score keeper's
/// pending bits (kept in its `flags`) sent now (`SendFlags`), the next
/// sending not before a second. Switched by `sv_rust_score_helpers`.
pub(super) const SCORE_SEND_DELAYED_THINK: Rule = Rule {
    function: "score_send_delayed_think",
    cvar: "sv_rust_score_helpers",
    code: 0x5b6488c0249b03ce,
    parms: &[],
    returns: 0,
    fields: &["SendFlags", "flags", "lastshot_time"],
    globals: &["self", "time"],
    calls: &[],
    strings: &[],
    run: RuleRun::Acts(|env, _| {
        let me = env.global(0);
        let flags = env.field_float(me, 1)?;
        let sent = env.field_float(me, 0)?;
        env.set_field_float(me, 0, rexuiz_game::quakec::bitor(sent, flags as i32))?;
        env.set_field_float(me, 1, 0.0)?;
        env.set_field_float(me, 2, env.global_float(1) + 1.0)?;
        Ok(Some([env.vm.globals[0]; 3]))
    }),
};

/// `score_send_delayed` (`server/score.qc`): bits `f` of score keeper
/// `e` to send at its next think, not before `lastshot_time`. The
/// QuakeC reads the hidden flag at `score_flags[f]`, `f` being the bit
/// and not the field; kept as is. Switched by `sv_rust_score_helpers`.
pub(super) const SCORE_SEND_DELAYED: Rule = Rule {
    function: "score_send_delayed",
    cvar: "sv_rust_score_helpers",
    code: 0xa764cd930699a505,
    parms: &[1, 1],
    returns: 0,
    fields: &["flags", "nextthink", "lastshot_time"],
    globals: &["time"],
    calls: &["score_flags##GET"],
    strings: &[],
    run: RuleRun::Acts(|env, args| {
        let (e, f) = (args[0][0], f32::from_bits(args[1][0]));
        let flags = f32::from_bits(env.call(0, &[args[1]])?[0]);
        if bitand(flags, SCORE_FLAG_HIDDEN) != 0.0 {
            return Ok(Some([env.vm.globals[0]; 3]));
        }
        let pending = env.field_float(e, 0)?;
        env.set_field_float(e, 0, rexuiz_game::quakec::bitor(pending, f as i32))?;
        if !env.field_true(e, 1)? {
            let at = rexuiz_game::quakec::max(&[env.field_float(e, 2)?, env.global_float(0)]);
            env.set_field_float(e, 1, at)?;
        }
        Ok(Some([env.vm.globals[0]; 3]))
    }),
};

/// `score_clear` (`server/score.qc`): player `player`'s scores (but its
/// team and the `SCORE_FLAG_NOCLEAR` fields) zeroed, its play time too,
/// its rank handed out first (`rank_distribute`); the labelled fields
/// that change are sent later. Nothing in team games or when a mode
/// forbids it (`plugin_ClearScoreAllowed`). Switched by
/// `sv_rust_score_helpers`.
pub(super) const SCORE_CLEAR: Rule = Rule {
    function: "score_clear",
    cvar: "sv_rust_score_helpers",
    code: 0xa77aeda0fc778708,
    parms: &[1],
    returns: 0,
    fields: &["scorekeeper", "play_time"],
    globals: &["score_team_entities_count", "SP_TEAM"],
    calls: &["plugin_ClearScoreAllowed", "rank_distribute", "score_flags##GET", "scores##GETFP", "score_label##GET", "pow", "score_send_delayed"],
    strings: &[],
    run: RuleRun::Acts(|env, args| {
        const F_ALLOWED: usize = 0;
        const F_RANK: usize = 1;
        const F_FLAGS: usize = 2;
        const F_GETFP: usize = 3;
        if env.global_true(0) {
            return Ok(Some([env.vm.globals[0]; 3]));
        }
        if !Vm::truth(env.call(F_ALLOWED, &[])?[0]) {
            return Ok(Some([env.vm.globals[0]; 3]));
        }
        let player = args[0][0];
        let sk = env.field(player, 0)?;
        env.call(F_RANK, &[args[0]])?;
        env.set_field_float(player, 1, 0.0)?;
        let team = env.global_float(1);
        clear_fields(env, sk, team, F_FLAGS, F_GETFP)?;
        Ok(Some([env.vm.globals[0]; 3]))
    }),
};

/// `score_clear`'s loop: the player score fields of keeper `sk` but
/// the `SCORE_FLAG_NOCLEAR` ones (from `score_flags##GET`, call `flags`)
/// zeroed, but field `keep`; a labelled field that is not zero is sent
/// later, `keep` included. Calls `getfp` `scores##GETFP`, then
/// `getfp + 1` `score_label##GET`, `getfp + 2` `pow`, `getfp + 3`
/// `score_send_delayed`.
fn clear_fields(env: &mut RuleEnv, sk: u32, keep: f32, flags: usize, getfp: usize) -> anyhow::Result<()> {
    use super::{arg, ent};
    let mut i = 0.0f32;
    while i < SCORE_FIELDS_MAX {
        let f = f32::from_bits(env.call(flags, &[arg(i)])?[0]);
        if bitand(f, SCORE_FLAG_NOCLEAR) == 0.0 {
            if score_read(env, getfp, sk, i)? != 0.0 {
                let label = env.call(getfp + 1, &[arg(i)])?[0];
                if !is_empty(env, label) {
                    let bit = env.call(getfp + 2, &[arg(2.0), arg(i)])?;
                    env.call(getfp + 3, &[ent(sk), bit])?;
                }
            }
            if i != keep {
                score_write(env, getfp, sk, i, 0.0)?;
            }
        }
        i += 1.0;
    }
    Ok(())
}

/// `score_clear_all` (`server/score.qc`): every client slot's play
/// time zeroed, and its scores but the team and `SCORE_FLAG_NOCLEAR`
/// fields; then each team keeper's scores, a labelled team field that
/// changes sent at once (`SendFlags`). Switched by
/// `sv_rust_score_helpers`.
pub(super) const SCORE_CLEAR_ALL: Rule = Rule {
    function: "score_clear_all",
    cvar: "sv_rust_score_helpers",
    code: 0xfb8737121fff777b,
    parms: &[],
    returns: 0,
    fields: &["play_time", "scorekeeper", "SendFlags"],
    globals: &["client_max_count", "SP_TEAM"],
    calls: &[
        "nextent",
        "vm_num_for_edict",
        "score_flags##GET",
        "scores##GETFP",
        "score_label##GET",
        "pow",
        "score_send_delayed",
        "score_teem_keepers##GET",
        "score_team_label##GET",
    ],
    strings: &[],
    run: RuleRun::Acts(|env, _| {
        use super::{arg, ent};
        const PLAY_TIME: usize = 0;
        const SCOREKEEPER: usize = 1;
        const SENDFLAGS: usize = 2;
        const F_NEXT: usize = 0;
        const F_NUM: usize = 1;
        const F_FLAGS: usize = 2;
        const F_GETFP: usize = 3;
        const F_LABEL: usize = 4;
        const F_POW: usize = 5;
        const F_SEND: usize = 6;
        const F_KEEPERS: usize = 7;
        const F_TEAM_LABEL: usize = 8;
        let mut p = 0;
        loop {
            p = env.call(F_NEXT, &[ent(p)])?[0];
            if p == 0 || f32::from_bits(env.call(F_NUM, &[ent(p)])?[0]) > env.global_float(0) {
                break;
            }
            env.set_field_float(p, PLAY_TIME, 0.0)?;
            let sk = env.field(p, SCOREKEEPER)?;
            if sk == 0 {
                continue;
            }
            let mut i = 0.0f32;
            while i < SCORE_FIELDS_MAX {
                let f = f32::from_bits(env.call(F_FLAGS, &[arg(i)])?[0]);
                if bitand(f, SCORE_FLAG_NOCLEAR) == 0.0 && i != env.global_float(1) {
                    if score_read(env, F_GETFP, sk, i)? != 0.0 {
                        let label = env.call(F_LABEL, &[arg(i)])?[0];
                        if !is_empty(env, label) {
                            let bit = env.call(F_POW, &[arg(2.0), arg(i)])?;
                            env.call(F_SEND, &[ent(sk), bit])?;
                        }
                    }
                    score_write(env, F_GETFP, sk, i, 0.0)?;
                }
                i += 1.0;
            }
        }
        let mut t = 0.0f32;
        while t < 16.0 {
            let sk = env.call(F_KEEPERS, &[arg(t)])?[0];
            if sk != 0 {
                let mut i = 0.0f32;
                while i < SCORE_TEAM_FIELDS_MAX {
                    if score_read(env, F_GETFP, sk, i)? != 0.0 {
                        let label = env.call(F_TEAM_LABEL, &[arg(i)])?[0];
                        if !is_empty(env, label) {
                            let sent = env.field_float(sk, SENDFLAGS)?;
                            let bit = f32::from_bits(env.call(F_POW, &[arg(2.0), arg(i)])?[0]);
                            env.set_field_float(sk, SENDFLAGS, rexuiz_game::quakec::bitor(sent, bit as i32))?;
                        }
                    }
                    score_write(env, F_GETFP, sk, i, 0.0)?;
                    i += 1.0;
                }
            }
            t += 1.0;
        }
        Ok(Some([env.vm.globals[0]; 3]))
    }),
};

/// `score_attach` (`server/score.qc`): a score keeper spawned for
/// `player` (classname "scorekeeper", owned by it, thinking
/// `score_send_delayed_think`, sent by `score_send_entity` to all);
/// a backtrace instead when it has one. Switched by
/// `sv_rust_score_helpers`.
pub(super) const SCORE_ATTACH: Rule = Rule {
    function: "score_attach",
    cvar: "sv_rust_score_helpers",
    code: 0x6e16206be2a496e5,
    parms: &[1],
    returns: 0,
    fields: &["scorekeeper", "classname", "owner", "think"],
    globals: &[],
    calls: &["backtrace", "spawn", "score_send_delayed_think", "net_link_entity", "score_send_entity"],
    strings: &["player already has a scorekeeper", "scorekeeper"],
    run: RuleRun::Acts(|env, args| {
        use super::{arg, ent};
        let player = args[0][0];
        if env.field_true(player, 0)? {
            let text = env.string(0);
            env.call(0, &[text])?;
            return Ok(Some([env.vm.globals[0]; 3]));
        }
        let sk = env.call(1, &[])?[0];
        env.set_field(sk, 1, env.string(1)[0])?;
        env.set_field(sk, 2, player)?;
        env.set_field(sk, 3, env.function(2))?;
        let send = env.function(4);
        env.call(3, &[ent(sk), arg(0.0), arg(0.0), [send, 0, 0]])?;
        env.set_field(player, 0, sk)?;
        Ok(Some([env.vm.globals[0]; 3]))
    }),
};

/// `score_detach` (`server/score.qc`): `player`'s score keeper removed
/// and forgotten; a backtrace when it has none. Switched by
/// `sv_rust_score_helpers`.
pub(super) const SCORE_DETACH: Rule = Rule {
    function: "score_detach",
    cvar: "sv_rust_score_helpers",
    code: 0x71f1e3908f06fbca,
    parms: &[1],
    returns: 0,
    fields: &["scorekeeper"],
    globals: &[],
    calls: &["remove", "backtrace"],
    strings: &["player has no scorekeeper"],
    run: RuleRun::Acts(|env, args| {
        let player = args[0][0];
        let sk = env.field(player, 0)?;
        if sk != 0 {
            env.call(0, &[[sk, 0, 0]])?;
            env.set_field(player, 0, 0)?;
        } else {
            let text = env.string(0);
            env.call(1, &[text])?;
        }
        Ok(Some([env.vm.globals[0]; 3]))
    }),
};

/// `SCORE_FLAG_LOWER_IS_BETTER`, `SCORE_FLAG_SORT_PRIO_MASK`,
/// `SCORE_FLAG_ZERO_IS_WORST` (`common/constants.qh`).
const SCORE_FLAG_LOWER_IS_BETTER: i32 = 1;
const SCORE_FLAG_SORT_PRIO_MASK: i32 = 12;
const SCORE_FLAG_ZERO_IS_WORST: i32 = 64;

/// `score_field_compare` (`server/score.qc`): `previous` (x: the order
/// so far, y: its priority) updated by field `field` of `t1` and `t2`
/// when the column sorts (`fieldflags`) with a priority not below
/// `previous_y`. The QuakeC's `fieldflags & SCORE_FLAG_SORT_PRIO_MASK <
/// previous_y` reads `fieldflags & (12 < previous_y)`: kept so. Zero
/// ranks last with `SCORE_FLAG_ZERO_IS_WORST`; the difference is
/// reversed with `SCORE_FLAG_LOWER_IS_BETTER`. Switched by
/// `sv_rust_score_helpers`.
pub(super) const SCORE_FIELD_COMPARE: Rule = Rule {
    function: "score_field_compare",
    cvar: "sv_rust_score_helpers",
    code: 0xe892d2832d44f015,
    parms: &[1, 1, 1, 1, 3],
    returns: 3,
    fields: &[],
    globals: &[],
    calls: &[],
    strings: &[],
    run: RuleRun::Acts(|env, args| {
        let (t1, t2, field, flags) = (args[0][0], args[1][0], args[2][0], f32::from_bits(args[3][0]));
        let mut previous = args[4].map(f32::from_bits);
        let done = |p: [f32; 3]| Ok(Some(p.map(f32::to_bits)));
        if bitand(flags, SCORE_FLAG_SORT_PRIO_MASK) == 0.0 {
            return done(previous);
        }
        let below = if (SCORE_FLAG_SORT_PRIO_MASK as f32) < previous[1] { 1 } else { 0 };
        if bitand(flags, below) != 0.0 {
            return done(previous);
        }
        let read = |env: &RuleEnv, e: u32| -> anyhow::Result<f32> {
            Ok(f32::from_bits(env.field_by_ofs(e, field)?.ok_or_else(|| anyhow::anyhow!("score field past the fields"))?))
        };
        let (a, b) = (read(env, t1)?, read(env, t2)?);
        if a == b {
            return done(previous);
        }
        previous[1] = bitand(flags, SCORE_FLAG_SORT_PRIO_MASK);
        if bitand(flags, SCORE_FLAG_ZERO_IS_WORST) != 0.0 {
            if a == 0.0 {
                previous[0] = -1.0;
                return done(previous);
            } else if b == 0.0 {
                previous[0] = 1.0;
                return done(previous);
            }
        }
        previous[0] = if bitand(flags, SCORE_FLAG_LOWER_IS_BETTER) != 0.0 { b - a } else { a - b };
        done(previous)
    }),
};

/// `score_compare_players_team` (`server/score.qc`): two players
/// ordered by their teams' scores when the teams are scored and differ
/// (the team numbers break a tie), else by their own scores. Switched by
/// `sv_rust_score_helpers`.
pub(super) const SCORE_COMPARE_PLAYERS_TEAM: Rule = Rule {
    function: "score_compare_players_team",
    cvar: "sv_rust_score_helpers",
    code: 0x581acdfb12d056c5,
    parms: &[1, 1],
    returns: 1,
    fields: &["team", "scorekeeper"],
    globals: &["score_team_entities_count"],
    calls: &["score_teem_keepers##GET", "score_compare_teams", "score_compare_players"],
    strings: &[],
    run: RuleRun::Acts(|env, args| {
        use super::{arg, ent};
        let (p1, p2) = (args[0][0], args[1][0]);
        if env.global_true(0) {
            let (team1, team2) = (env.field_float(p1, 0)?, env.field_float(p2, 0)?);
            if team1 != team2 {
                let t1 = env.call(0, &[arg(team1 - 1.0)])?[0];
                let t2 = env.call(0, &[arg(env.field_float(p2, 0)? - 1.0)])?[0];
                let r = f32::from_bits(env.call(1, &[ent(t1), ent(t2)])?[0]);
                if r == 0.0 {
                    return Ok(float(env.field_float(p1, 0)? - env.field_float(p2, 0)?));
                }
                return Ok(float(r));
            }
        }
        let (k1, k2) = (env.field(p1, 1)?, env.field(p2, 1)?);
        let r = env.call(2, &[ent(k1), ent(k2)])?[0];
        Ok(Some([r, 0, 0]))
    }),
};

/// `score_sort` (`server/score.qc`): every client's field `field`
/// zeroed, then the players with a score keeper ranked 1, 2, … in it by
/// `score_compare_players_team` (a selection sort, the first best kept
/// on ties) and chained (`chain`) in that order; the first returned.
/// Switched by `sv_rust_score_helpers`.
pub(super) const SCORE_SORT: Rule = Rule {
    function: "score_sort",
    cvar: "sv_rust_score_helpers",
    code: 0x4d13a2eafabe239d,
    parms: &[1],
    returns: 1,
    fields: &["flags", "classname", "scorekeeper", "chain"],
    globals: &["client_max_count"],
    calls: &["nextent", "vm_num_for_edict", "score_compare_players_team"],
    strings: &[],
    run: RuleRun::Acts(|env, args| {
        use super::ent;
        const FLAGS: usize = 0;
        const CLASSNAME: usize = 1;
        const SCOREKEEPER: usize = 2;
        const CHAIN: usize = 3;
        const FL_CLIENT: i32 = 8;
        let field = args[0][0];
        let clients = |env: &mut RuleEnv| -> anyhow::Result<Vec<u32>> {
            let (mut p, mut all) = (0, Vec::new());
            loop {
                p = env.call(0, &[ent(p)])?[0];
                if p == 0 || f32::from_bits(env.call(1, &[ent(p)])?[0]) > env.global_float(0) {
                    return Ok(all);
                }
                if bitand(env.field_float(p, FLAGS)?, FL_CLIENT) != 0.0 {
                    all.push(p);
                }
            }
        };
        for p in clients(env)? {
            env.set_field_by_ofs(p, field, 0)?;
        }
        let mut plist = 0;
        for p in clients(env)? {
            if env.field_is(p, CLASSNAME, b"player")? && env.field(p, SCOREKEEPER)? != 0 {
                env.set_field(p, CHAIN, plist)?;
                plist = p;
            }
        }
        let (mut pfirst, mut plast, mut i) = (0, 0, 0.0f32);
        while plist != 0 {
            let (mut pbest, mut pbestprev, mut p) = (plist, 0, plist);
            loop {
                let pprev = p;
                p = env.field(p, CHAIN)?;
                if p == 0 {
                    break;
                }
                if f32::from_bits(env.call(2, &[ent(p), ent(pbest)])?[0]) > 0.0 {
                    pbest = p;
                    pbestprev = pprev;
                }
            }
            let next = env.field(pbest, CHAIN)?;
            if pbestprev == 0 {
                plist = next;
            } else {
                env.set_field(pbestprev, CHAIN, next)?;
            }
            env.set_field(pbest, CHAIN, 0)?;
            i += 1.0;
            env.set_field_by_ofs(pbest, field, i.to_bits())?;
            if pfirst == 0 {
                pfirst = pbest;
            }
            if plast != 0 {
                env.set_field(plast, CHAIN, pbest)?;
            }
            plast = pbest;
        }
        Ok(Some([pfirst, 0, 0]))
    }),
};

/// `score_team_comparable_value` (`server/score.qc`): team `t`'s primary
/// score, higher being better (negated with
/// `SCORE_FLAG_LOWER_IS_BETTER`), -999999999 for a missing team or a
/// zero that is worst; a wrong team is 0 once the map is over, an error
/// before. Switched by `sv_rust_score_helpers`.
pub(super) const SCORE_TEAM_COMPARABLE_VALUE: Rule = Rule {
    function: "score_team_comparable_value",
    cvar: "sv_rust_score_helpers",
    code: 0xbb08a4fa25d4ef78,
    parms: &[1],
    returns: 1,
    fields: &[],
    globals: &["map_finished", "score_team_flags_primary", ".score_team_primary"],
    calls: &["error", "score_teem_keepers##GET"],
    strings: &["Reading score of invalid team!"],
    run: RuleRun::Acts(|env, args| {
        /// -999999999 as a float.
        const WORST: f32 = -999999999.0;
        let t = f32::from_bits(args[0][0]);
        if t <= 0.0 || t >= 16.0 {
            if env.global_true(0) {
                return Ok(float(0.0));
            }
            let text = env.string(0);
            env.call(0, &[text])?;
        }
        let sk = env.call(1, &[super::arg(t - 1.0)])?[0];
        if sk == 0 {
            return Ok(float(WORST));
        }
        // `score_team_primary` is a field variable: the field it holds.
        let ofs = env.global(2);
        let mut s = f32::from_bits(env.field_by_ofs(sk, ofs)?.ok_or_else(|| anyhow::anyhow!("primary score past the fields"))?);
        let flags = env.global_float(1);
        if bitand(flags, SCORE_FLAG_ZERO_IS_WORST) != 0.0 && s == 0.0 {
            return Ok(float(WORST));
        }
        if bitand(flags, SCORE_FLAG_LOWER_IS_BETTER) != 0.0 {
            s = 0.0 - s;
        }
        Ok(float(s))
    }),
};

/// `MSG_ENTITY`: the entity message being written.
const MSG_ENTITY: f32 = 5.0;

/// The `longflags` of the first `n` score fields of `e`: bit `2^i` for
/// a value past a signed byte (above 127 or at most -128). Calls
/// `getfp` `scores##GETFP`.
fn long_flags(env: &mut RuleEnv, getfp: usize, e: u32, n: f32) -> anyhow::Result<f32> {
    let (mut longflags, mut i, mut p) = (0.0f32, 0.0f32, 1.0f32);
    while i < n {
        let score = score_read(env, getfp, e, i)?;
        if score > 127.0 || score <= -128.0 {
            longflags = rexuiz_game::quakec::bitor(longflags, p as i32);
        }
        i += 1.0;
        p *= 2.0;
    }
    Ok(longflags)
}

/// The fields of `e` among the first `n` whose bit is in `sendflags`,
/// each as 3 bytes when in `longflags`, else 1. Calls `getfp`
/// `scores##GETFP`, `int24` `net_write_int24` and `char`
/// `vm_WriteChar`.
fn write_scores(env: &mut RuleEnv, calls: [usize; 3], e: u32, n: f32, sendflags: f32, longflags: f32) -> anyhow::Result<()> {
    use super::arg;
    let [getfp, int24, char] = calls;
    let (mut i, mut p) = (0.0f32, 1.0f32);
    while i < n {
        if bitand(sendflags, p as i32) != 0.0 {
            let score = score_read(env, getfp, e, i)?;
            let write = if bitand(longflags, p as i32) != 0.0 { int24 } else { char };
            env.call(write, &[arg(MSG_ENTITY), arg(score)])?;
        }
        i += 1.0;
        p *= 2.0;
    }
    Ok(())
}

/// `score_send_entity` (`server/score.qc`): score keeper `self` sent:
/// `NET_CSQC_SCORES`, its owner's number, then by the highest bit sent
/// either 4, the flags and `longflags` as coordinates and up to 20
/// fields, or 2, both as shorts and up to 16, or 1, both as bytes and
/// up to 8; each field sent as 3 bytes past a signed byte, else 1.
/// Switched by `sv_rust_score_helpers`.
pub(super) const SCORE_SEND_ENTITY: Rule = Rule {
    function: "score_send_entity",
    cvar: "sv_rust_score_helpers",
    code: 0x6633b8e09905c6b9,
    parms: &[1, 1],
    returns: 1,
    fields: &["owner"],
    globals: &["self"],
    calls: &["vm_WriteByte", "vm_num_for_edict", "scores##GETFP", "vm_WriteCoord", "net_write_int24", "vm_WriteChar", "vm_WriteShort"],
    strings: &[],
    run: RuleRun::Acts(|env, args| {
        use super::{arg, ent};
        const NET_CSQC_SCORES: f32 = 3.0;
        const F_BYTE: usize = 0;
        const F_NUM: usize = 1;
        const F_GETFP: usize = 2;
        const F_COORD: usize = 3;
        const F_INT24: usize = 4;
        const F_CHAR: usize = 5;
        const F_SHORT: usize = 6;
        let me = env.global(0);
        let sendflags = f32::from_bits(args[1][0]);
        env.call(F_BYTE, &[arg(MSG_ENTITY), arg(NET_CSQC_SCORES)])?;
        let owner = env.field(me, 0)?;
        let num = env.call(F_NUM, &[ent(owner)])?;
        env.call(F_BYTE, &[arg(MSG_ENTITY), num])?;
        let longflags = long_flags(env, F_GETFP, me, SCORE_FIELDS_MAX)?;
        let n = if bitand(sendflags, 0xF0000) != 0.0 {
            env.call(F_BYTE, &[arg(MSG_ENTITY), arg(4.0)])?;
            env.call(F_COORD, &[arg(MSG_ENTITY), arg(sendflags)])?;
            env.call(F_COORD, &[arg(MSG_ENTITY), arg(longflags)])?;
            SCORE_FIELDS_MAX
        } else if bitand(sendflags, 0xFF00) != 0.0 {
            env.call(F_BYTE, &[arg(MSG_ENTITY), arg(2.0)])?;
            env.call(F_SHORT, &[arg(MSG_ENTITY), arg(bitand(sendflags, 0xFFFF))])?;
            env.call(F_SHORT, &[arg(MSG_ENTITY), arg(bitand(longflags, 0xFFFF))])?;
            16.0
        } else {
            env.call(F_BYTE, &[arg(MSG_ENTITY), arg(1.0)])?;
            env.call(F_BYTE, &[arg(MSG_ENTITY), arg(bitand(sendflags, 0xFF))])?;
            env.call(F_BYTE, &[arg(MSG_ENTITY), arg(bitand(longflags, 0xFF))])?;
            8.0
        };
        write_scores(env, [F_GETFP, F_INT24, F_CHAR], me, n, sendflags, longflags)?;
        Ok(float(1.0))
    }),
};

/// `score_team_send` (`server/score.qc`): team score keeper `self`
/// sent: `NET_CSQC_TEAMSCORES`, its team, the flags and `longflags` as
/// bytes, then its 2 fields whose bit is sent, as
/// [`SCORE_SEND_ENTITY`] does. Switched by `sv_rust_score_helpers`.
pub(super) const SCORE_TEAM_SEND: Rule = Rule {
    function: "score_team_send",
    cvar: "sv_rust_score_helpers",
    code: 0x4f6674437b1b9ac9,
    parms: &[1, 1],
    returns: 1,
    fields: &["team"],
    globals: &["self"],
    calls: &["vm_WriteByte", "scores##GETFP", "net_write_int24", "vm_WriteChar"],
    strings: &[],
    run: RuleRun::Acts(|env, args| {
        use super::arg;
        const NET_CSQC_TEAMSCORES: f32 = 4.0;
        let me = env.global(0);
        let sendflags = args[1];
        env.call(0, &[arg(MSG_ENTITY), arg(NET_CSQC_TEAMSCORES)])?;
        let team = env.field_float(me, 0)?;
        env.call(0, &[arg(MSG_ENTITY), arg(team)])?;
        let longflags = long_flags(env, 1, me, SCORE_TEAM_FIELDS_MAX)?;
        env.call(0, &[arg(MSG_ENTITY), sendflags])?;
        env.call(0, &[arg(MSG_ENTITY), arg(longflags)])?;
        write_scores(env, [1, 2, 3], me, SCORE_TEAM_FIELDS_MAX, f32::from_bits(sendflags[0]), longflags)?;
        Ok(float(1.0))
    }),
};

/// `score_winning_condition` (`server/score.qc`): whether the leader
/// (as `score_winning_condition_helper` found it) has won: reached
/// `limit` or led by `_leadlimit` (not with zero as worst), never on a
/// tie. The winners are marked first (`winning`, the team's players),
/// the team values kept for the modes (`score_team1` to 4), the scores
/// negated when lower is better, and a new top score announced to the
/// countdown (`plugin_score_winning_condition_countdown`). Switched by
/// `sv_rust_score_helpers`.
pub(super) const SCORE_WINNING_CONDITION: Rule = Rule {
    function: "score_winning_condition",
    cvar: "sv_rust_score_helpers",
    code: 0xec73771efbff1381,
    parms: &[1, 1],
    returns: 1,
    fields: &["winning", "team"],
    globals: &[
        "team_teams",
        "score_team1",
        "score_team2",
        "score_team3",
        "score_team4",
        "score_winning_condition_helper_winner",
        "score_winning_condition_helper_winnerteam",
        "score_winning_condition_helper_lowerisbetter",
        "score_winning_condition_helper_topscore",
        "score_winning_condition_helper_secondscore",
        "score_winning_condition_helper_zeroisworst",
        "score_leaderfrags",
        "score_winning_condition_helper_equality",
    ],
    calls: &["score_team_comparable_value", "world_winners_clear", "world_winners_set", "plugin_score_winning_condition_countdown"],
    strings: &[],
    run: RuleRun::Acts(|env, args| {
        use super::arg;
        const WINNING: usize = 0;
        const TEAM: usize = 1;
        const G_TEAMS: usize = 0;
        const G_TEAM1: usize = 1;
        const G_WINNER: usize = 5;
        const G_WINNERTEAM: usize = 6;
        const G_LOWER: usize = 7;
        const G_TOP: usize = 8;
        const G_SECOND: usize = 9;
        const G_ZERO: usize = 10;
        const G_LEADER: usize = 11;
        const G_EQUALITY: usize = 12;
        /// `COLOR_TEAM1` to `COLOR_TEAM4`.
        const TEAMS: [f32; 4] = [5.0, 14.0, 13.0, 10.0];
        let (mut limit, mut leadlimit) = (f32::from_bits(args[0][0]), f32::from_bits(args[1][0]));
        if env.global_true(G_TEAMS) {
            for (k, t) in TEAMS.into_iter().enumerate() {
                let v = env.call(0, &[arg(t)])?[0];
                env.set_global(G_TEAM1 + k, v);
            }
        }
        env.call(1, &[])?;
        let winner = env.global(G_WINNER);
        if winner != 0 {
            env.set_field_float(winner, WINNING, 1.0)?;
        }
        if env.global_float(G_WINNERTEAM) >= 0.0 {
            let (team, value) = (env.field_ofs(TEAM), env.global(G_WINNERTEAM));
            env.call(2, &[[team, 0, 0], [value, 0, 0]])?;
        }
        if env.global_true(G_LOWER) {
            env.set_global_float(G_TOP, 0.0 - env.global_float(G_TOP));
            env.set_global_float(G_SECOND, 0.0 - env.global_float(G_SECOND));
            limit = 0.0 - limit;
        }
        if env.global_true(G_ZERO) {
            leadlimit = 0.0;
        }
        let top = env.global_float(G_TOP);
        if limit != 0.0 && env.global_float(G_LEADER) != top {
            env.set_global_float(G_LEADER, top);
            env.call(3, &[arg(limit - top)])?;
        }
        if env.global_true(G_EQUALITY) {
            return Ok(float(0.0));
        }
        if top != 0.0 {
            if limit != 0.0 && top >= limit {
                return Ok(float(1.0));
            }
            if leadlimit != 0.0 && top - env.global_float(G_SECOND) >= leadlimit {
                return Ok(float(1.0));
            }
        }
        Ok(float(0.0))
    }),
};

/// `score_winning_condition_helper` (`server/score.qc`): each frame,
/// the leader and the second found (the teams' keepers in team games,
/// else the players', by `score_compare_teams` or
/// `score_compare_players`; none on a tie), their primary scores (a
/// time divided by 10, a zero that is worst as ±999999999), and the
/// status strings rebuilt: `worldstatus` (mode, version, the score
/// columns and the teams' scores) and each client's `clientstatus`
/// (its score string, with `:human`/`:bot` and `:spectator` when
/// `g_full_getstatus_responses`, else "-666" for a non-player). The
/// QuakeC tests the time flag (64, as `SCORE_FLAG_ZERO_IS_WORST`) on
/// the team flags in both modes: kept so. Switched by
/// `sv_rust_score_helpers`.
pub(super) const SCORE_WINNING_CONDITION_HELPER: Rule = Rule {
    function: "score_winning_condition_helper",
    cvar: "sv_rust_score_helpers",
    code: 0x0bcec2d686d837b1,
    parms: &[],
    returns: 0,
    fields: &["flags", "classname", "scorekeeper", "clientstatus"],
    globals: &[
        "game_type",
        "score_team_entities_count",
        "score_winning_condition_helper_winnerteam",
        "score_winning_condition_helper_secondteam",
        "score_winning_condition_helper_equality",
        "score_winning_condition_helper_topscore",
        "score_winning_condition_helper_secondscore",
        "score_winning_condition_helper_lowerisbetter",
        "score_winning_condition_helper_zeroisworst",
        "score_winning_condition_helper_winner",
        "score_winning_condition_helper_second",
        "score_team_flags_primary",
        "score_flags_primary",
        "worldstatus",
        "client_max_count",
        // `var .float` field variables: the compiler names their
        // globals with a leading dot.
        ".score_team_primary",
        ".score_primary",
    ],
    calls: &[
        "game_type_name",
        "cvar_string",
        "vm_strcat",
        "score_player_string",
        "vm_cvar",
        "score_team_string",
        "score_teem_keepers##GET",
        "vm_ftos",
        "score_compare_teams",
        "str_unzone_ifneeded",
        "str_zone_ifneeded",
        "nextent",
        "vm_num_for_edict",
        "clienttype",
        "score_compare_players",
    ],
    strings: &["rexuizversion", ":", "::", "g_full_getstatus_responses", ":human", ":bot", ":spectator", "-666"],
    run: RuleRun::Acts(score_winning_condition_helper),
};

fn score_winning_condition_helper(env: &mut RuleEnv, _: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    use super::{arg, ent};
    const FLAGS: usize = 0;
    const CLASSNAME: usize = 1;
    const SCOREKEEPER: usize = 2;
    const CLIENTSTATUS: usize = 3;
    const G_GAME_TYPE: usize = 0;
    const G_TEAM_COUNT: usize = 1;
    const G_WINNERTEAM: usize = 2;
    const G_SECONDTEAM: usize = 3;
    const G_EQUALITY: usize = 4;
    const G_TOP: usize = 5;
    const G_SECOND: usize = 6;
    const G_LOWER: usize = 7;
    const G_ZERO: usize = 8;
    const G_WINNER: usize = 9;
    const G_SECONDP: usize = 10;
    const G_TEAM_FLAGS: usize = 11;
    const G_FLAGS: usize = 12;
    const G_WORLDSTATUS: usize = 13;
    const G_MAX: usize = 14;
    const G_TEAM_PRIMARY: usize = 15;
    const G_PRIMARY: usize = 16;
    const F_TYPE_NAME: usize = 0;
    const F_CVAR_STRING: usize = 1;
    const F_STRCAT: usize = 2;
    const F_PLAYER_STRING: usize = 3;
    const F_CVAR: usize = 4;
    const F_TEAM_STRING: usize = 5;
    const F_KEEPERS: usize = 6;
    const F_FTOS: usize = 7;
    const F_COMPARE_TEAMS: usize = 8;
    const F_UNZONE: usize = 9;
    const F_ZONE: usize = 10;
    const F_NEXT: usize = 11;
    const F_NUM: usize = 12;
    const F_CLIENTTYPE: usize = 13;
    const F_COMPARE_PLAYERS: usize = 14;
    const FL_CLIENT: i32 = 8;
    /// `SCORE_FLAG_TIME` as the QuakeC reads it.
    const SCORE_FLAG_TIME: i32 = 64;
    const CLIENTTYPE_REAL: f32 = 1.0;
    /// 999999999 as a float.
    const BEST: f32 = 999999999.0;
    let game_type = [env.global(G_GAME_TYPE), 0, 0];
    let mut s = env.call(F_TYPE_NAME, &[game_type])?;
    let version_name = env.string(0);
    let version = env.call(F_CVAR_STRING, &[version_name])?;
    let colon = env.string(1);
    s = env.call(F_STRCAT, &[s, colon, version])?;
    let columns = env.call(F_PLAYER_STRING, &[ent(0), arg(2.0)])?;
    let colons = env.string(2);
    s = env.call(F_STRCAT, &[s, colons, columns])?;
    let full_name = env.string(3);
    let fullstatus = Vm::truth(env.call(F_CVAR, &[full_name])?[0]);
    let primary = |env: &RuleEnv, e: u32, g: usize| -> anyhow::Result<f32> {
        let ofs = env.global(g);
        Ok(f32::from_bits(env.field_by_ofs(e, ofs)?.ok_or_else(|| anyhow::anyhow!("primary score past the fields"))?))
    };
    let below = |env: &mut RuleEnv, f: usize, a: u32, b: u32| -> anyhow::Result<bool> {
        Ok(f32::from_bits(env.call(f, &[ent(a), ent(b)])?[0]) < 0.0)
    };
    if env.global_true(G_TEAM_COUNT) {
        let teams = env.call(F_TEAM_STRING, &[arg(0.0), arg(1.0)])?;
        let colon = env.string(1);
        s = env.call(F_STRCAT, &[s, colon, teams])?;
        let mut t = 0.0f32;
        while t < 16.0 {
            if env.call(F_KEEPERS, &[arg(t)])?[0] != 0 {
                let number = env.call(F_FTOS, &[arg(t + 1.0)])?;
                let team = env.call(F_TEAM_STRING, &[arg(t + 1.0), arg(1.0)])?;
                let colon = env.string(1);
                s = env.call(F_STRCAT, &[s, colon, number, colon, team])?;
            }
            t += 1.0;
        }
        env.set_global_float(G_WINNERTEAM, -1.0);
        env.set_global_float(G_SECONDTEAM, -1.0);
        let (mut winner, mut second) = (0, 0);
        let mut t = 0.0f32;
        while t < 16.0 {
            let sk = env.call(F_KEEPERS, &[arg(t)])?[0];
            if below(env, F_COMPARE_TEAMS, winner, sk)? {
                let w = env.global(G_WINNERTEAM);
                env.set_global(G_SECONDTEAM, w);
                env.set_global_float(G_WINNERTEAM, t + 1.0);
                second = winner;
                winner = sk;
            } else if below(env, F_COMPARE_TEAMS, second, sk)? {
                env.set_global_float(G_SECONDTEAM, t + 1.0);
                second = sk;
            }
            t += 1.0;
        }
        let tie = f32::from_bits(env.call(F_COMPARE_TEAMS, &[ent(winner), ent(second)])?[0]) == 0.0;
        env.set_global_float(G_EQUALITY, if tie { 1.0 } else { 0.0 });
        if tie {
            env.set_global_float(G_SECONDTEAM, -1.0);
            env.set_global_float(G_WINNERTEAM, -1.0);
        }
        let (top, next) = (primary(env, winner, G_TEAM_PRIMARY)?, primary(env, second, G_TEAM_PRIMARY)?);
        env.set_global_float(G_TOP, top);
        env.set_global_float(G_SECOND, next);
        let flags = env.global_float(G_TEAM_FLAGS);
        env.set_global_float(G_LOWER, bitand(flags, SCORE_FLAG_LOWER_IS_BETTER));
        env.set_global_float(G_ZERO, bitand(flags, SCORE_FLAG_ZERO_IS_WORST));
        env.set_global(G_WINNER, 0);
        env.set_global(G_SECONDP, 0);
    } else {
        env.set_global(G_WINNER, 0);
        env.set_global(G_SECONDP, 0);
        let (mut winner, mut second) = (0, 0);
        let mut p = 0;
        loop {
            p = env.call(F_NEXT, &[ent(p)])?[0];
            if p == 0 || f32::from_bits(env.call(F_NUM, &[ent(p)])?[0]) > env.global_float(G_MAX) {
                break;
            }
            if bitand(env.field_float(p, FLAGS)?, FL_CLIENT) == 0.0 || !env.field_is(p, CLASSNAME, b"player")? {
                continue;
            }
            let sk = env.field(p, SCOREKEEPER)?;
            if below(env, F_COMPARE_PLAYERS, winner, sk)? {
                let w = env.global(G_WINNER);
                env.set_global(G_SECONDP, w);
                env.set_global(G_WINNER, p);
                second = winner;
                winner = sk;
            } else if below(env, F_COMPARE_PLAYERS, second, sk)? {
                env.set_global(G_SECONDP, p);
                second = sk;
            }
        }
        let tie = f32::from_bits(env.call(F_COMPARE_PLAYERS, &[ent(winner), ent(second)])?[0]) == 0.0;
        env.set_global_float(G_EQUALITY, if tie { 1.0 } else { 0.0 });
        if tie {
            env.set_global(G_SECONDP, 0);
            env.set_global(G_WINNER, 0);
        }
        let (top, next) = (primary(env, winner, G_PRIMARY)?, primary(env, second, G_PRIMARY)?);
        env.set_global_float(G_TOP, top);
        env.set_global_float(G_SECOND, next);
        let flags = env.global_float(G_FLAGS);
        env.set_global_float(G_LOWER, bitand(flags, SCORE_FLAG_LOWER_IS_BETTER));
        env.set_global_float(G_ZERO, bitand(flags, SCORE_FLAG_ZERO_IS_WORST));
        env.set_global_float(G_WINNERTEAM, -1.0);
        env.set_global_float(G_SECONDTEAM, -1.0);
    }
    if bitand(env.global_float(G_TEAM_FLAGS), SCORE_FLAG_TIME) != 0.0 {
        env.set_global_float(G_TOP, env.global_float(G_TOP) / 10.0);
    }
    let zero_worst = bitand(env.global_float(G_FLAGS), SCORE_FLAG_ZERO_IS_WORST) != 0.0;
    let worst = if env.global_true(G_LOWER) { BEST } else { -BEST };
    if env.global_float(G_TOP) == 0.0 {
        if zero_worst {
            env.set_global_float(G_TOP, worst);
        }
        env.set_global_float(G_EQUALITY, 0.0);
    }
    if env.global_float(G_SECOND) == 0.0 && zero_worst {
        env.set_global_float(G_SECOND, worst);
    }
    let old = env.global(G_WORLDSTATUS);
    env.call(F_UNZONE, &[[old, 0, 0]])?;
    let kept = env.call(F_ZONE, &[s])?[0];
    env.set_global(G_WORLDSTATUS, kept);
    let mut p = 0;
    loop {
        p = env.call(F_NEXT, &[ent(p)])?[0];
        if p == 0 || f32::from_bits(env.call(F_NUM, &[ent(p)])?[0]) > env.global_float(G_MAX) {
            break;
        }
        if bitand(env.field_float(p, FLAGS)?, FL_CLIENT) == 0.0 {
            continue;
        }
        let status = if fullstatus {
            let mut s = env.call(F_PLAYER_STRING, &[ent(p), arg(1.0)])?;
            let kind = if f32::from_bits(env.call(F_CLIENTTYPE, &[ent(p)])?[0]) == CLIENTTYPE_REAL { 4 } else { 5 };
            let kind = env.string(kind);
            s = env.call(F_STRCAT, &[s, kind])?;
            if !env.field_is(p, CLASSNAME, b"player")? {
                let spectator = env.string(6);
                s = env.call(F_STRCAT, &[s, spectator])?;
            }
            s
        } else if env.field_is(p, CLASSNAME, b"player")? {
            env.call(F_PLAYER_STRING, &[ent(p), arg(2.0)])?
        } else {
            env.string(7)
        };
        let old = env.field(p, CLIENTSTATUS)?;
        env.call(F_UNZONE, &[[old, 0, 0]])?;
        let kept = env.call(F_ZONE, &[status])?[0];
        env.set_field(p, CLIENTSTATUS, kept)?;
    }
    Ok(Some([env.vm.globals[0]; 3]))
}

/// `world_check_rules` (`server/world.qc`), each frame: the votes; on a
/// finished map with nobody left, the map vote; else the limits read
/// (`timelimit` in minutes, `fraglimit`, `leadlimit`; written back in a
/// campaign; none in warmup or before the start), the leader found, the
/// countdown to the start (its announcer sounds and status, or the RM
/// big prints) or the time left, overtime (`timelimit` stretched to the
/// sudden death's end, its message once) or the end when the time is
/// up (overtime instead on a tie when the mode allows it), and the end
/// on the mode's winning condition or once sudden death is over or
/// broken. A negative `timelimit` ends the match at once. Switched by
/// `sv_rust_check_rules`.
pub(super) const WORLD_CHECK_RULES: Rule = Rule {
    function: "world_check_rules",
    cvar: "sv_rust_check_rules",
    code: 0x8b0fa1cbb1d5eaca,
    parms: &[],
    returns: 0,
    fields: &[],
    globals: &[
        "map_finished",
        "player_count",
        "score_leadlimit",
        "g_campaign",
        "warmup_active",
        "time",
        "map_starttime",
        "frametime",
        "rm_active",
        "game_type",
        "world_check_rules_suddendeathend",
        "world_check_rules_suddendeathwarning",
        "score_winning_condition_helper_equality",
        "world_check_time_remaining",
    ],
    calls: &[
        "vote_think",
        "map_vote_think",
        "map_vote_start",
        "cvar",
        "vm_cvar",
        "vm_ftos",
        "vm_cvar_set",
        "score_winning_condition_helper",
        "floor",
        "vm_strcat",
        "sound_play2all",
        "rm_bigprint_all",
        "game_type_name_long",
        "game_status_set",
        "cvar_set",
        "plugin_SuddenDeathMessageMod",
        "plugin_OvertimeAllowed",
        "world_overtime",
        "map_finish",
        "plugin_winning_condition",
        "world_check_5min_remaining",
    ],
    strings: &[
        "timelimit",
        "fraglimit",
        "leadlimit",
        "announcer/robotic/",
        ".wav",
        " ",
        "",
        " starts in: ",
        "^1Game starts in {1} seconds",
        "^xFB0Begin!",
        "It's time to kick some ass!",
        "^1Begin!",
        "announcer/robotic/begin.wav",
        "^3Now playing ^1OVERTIME^3!\n\n^3Keep fragging until we have a ^1winner^3!",
    ],
    run: RuleRun::Acts(|env, _| world_check_rules(env)),
};

/// The body of [`WORLD_CHECK_RULES`], in the QuakeC's call order.
fn world_check_rules(env: &mut RuleEnv) -> anyhow::Result<Option<[u32; 3]>> {
    const G_FINISHED: usize = 0;
    const G_PLAYER_COUNT: usize = 1;
    const G_LEADLIMIT: usize = 2;
    const G_CAMPAIGN: usize = 3;
    const G_WARMUP: usize = 4;
    const G_TIME: usize = 5;
    const G_STARTTIME: usize = 6;
    const G_FRAMETIME: usize = 7;
    const G_RM: usize = 8;
    const G_GAME_TYPE: usize = 9;
    const G_SDE: usize = 10;
    const G_SD_WARNING: usize = 11;
    const G_EQUALITY: usize = 12;
    const G_TIME_REMAINING: usize = 13;
    const F_VOTE: usize = 0;
    const F_MAP_VOTE: usize = 1;
    const F_MAP_VOTE_START: usize = 2;
    const F_CVAR: usize = 3;
    const F_VM_CVAR: usize = 4;
    const F_FTOS: usize = 5;
    const F_VM_CVAR_SET: usize = 6;
    const F_HELPER: usize = 7;
    const F_FLOOR: usize = 8;
    const F_STRCAT: usize = 9;
    const F_PLAY2ALL: usize = 10;
    const F_BIGPRINT: usize = 11;
    const F_TYPE_NAME: usize = 12;
    const F_STATUS: usize = 13;
    const F_CVAR_SET: usize = 14;
    const F_SD_MESSAGE: usize = 15;
    const F_OVERTIME_ALLOWED: usize = 16;
    const F_OVERTIME: usize = 17;
    const F_FINISH: usize = 18;
    const F_WINNING: usize = 19;
    const F_5MIN: usize = 20;
    const S_TIMELIMIT: usize = 0;
    const S_FRAGLIMIT: usize = 1;
    const S_LEADLIMIT: usize = 2;
    const S_EMPTY: usize = 6;
    /// `timelimit` is in minutes; written back, the compiler's 1/60.
    const MINUTE: f32 = 60.0;
    const PER_MINUTE: f32 = 0.016666668;
    let fl = |r: [u32; 3]| f32::from_bits(r[0]);
    let done = |env: &RuleEnv| Ok(Some([env.vm.globals[0]; 3]));
    let finish = |env: &mut RuleEnv| -> anyhow::Result<Option<[u32; 3]>> {
        env.call(F_FINISH, &[])?;
        Ok(Some([env.vm.globals[0]; 3]))
    };
    env.call(F_VOTE, &[])?;
    env.call(F_MAP_VOTE, &[])?;
    if env.global_true(G_FINISHED) {
        if env.global_float(G_PLAYER_COUNT) == 0.0 {
            env.call(F_MAP_VOTE_START, &[])?;
        }
        return done(env);
    }
    let name = env.string(S_TIMELIMIT);
    let mut timelimit = fl(env.call(F_CVAR, &[name])?) * MINUTE;
    let name = env.string(S_FRAGLIMIT);
    let fraglimit = fl(env.call(F_CVAR, &[name])?);
    let name = env.string(S_LEADLIMIT);
    let lead = env.call(F_CVAR, &[name])?[0];
    env.set_global(G_LEADLIMIT, lead);
    if env.global_true(G_CAMPAIGN) {
        // The QuakeC reads `score_leadlimit` again, which nothing between
        // changes.
        let leadlimit = env.global_float(G_LEADLIMIT);
        for (k, value) in [(S_TIMELIMIT, timelimit), (S_FRAGLIMIT, fraglimit), (S_LEADLIMIT, leadlimit)] {
            let name = env.string(k);
            if fl(env.call(F_VM_CVAR, &[name])?) != value {
                let text = env.call(F_FTOS, &[arg(value)])?;
                let name = env.string(k);
                env.call(F_VM_CVAR_SET, &[name, text])?;
            }
        }
    }
    let mut fraglimit = fraglimit;
    let warmup_or_before = env.global_true(G_WARMUP) || env.global_float(G_TIME) <= env.global_float(G_STARTTIME);
    if warmup_or_before {
        if timelimit > 0.0 {
            timelimit = 0.0;
        }
        if fraglimit > 0.0 {
            fraglimit = 0.0;
        }
        env.set_global_float(G_LEADLIMIT, 0.0);
    }
    env.call(F_HELPER, &[])?;
    if timelimit > 0.0 {
        timelimit += env.global_float(G_STARTTIME);
    } else if timelimit < 0.0 {
        return finish(env);
    }
    let (time, start) = (env.global_float(G_TIME), env.global_float(G_STARTTIME));
    if time < start + env.global_float(G_FRAMETIME) {
        if !env.global_true(G_WARMUP) || time + 10.0 >= start {
            let f = start - time;
            if f >= 1.0 {
                let before = fl(env.call(F_FLOOR, &[arg(f - env.global_float(G_FRAMETIME))])?);
                if before != fl(env.call(F_FLOOR, &[arg(f)])?) {
                    let seconds = |env: &mut RuleEnv| -> anyhow::Result<[u32; 3]> {
                        let n = env.call(F_FLOOR, &[arg(f)])?;
                        env.call(F_FTOS, &[n])
                    };
                    if f < 4.0 {
                        let n = seconds(env)?;
                        let (head, tail) = (env.string(3), env.string(4));
                        let sound = env.call(F_STRCAT, &[head, n, tail])?;
                        env.call(F_PLAY2ALL, &[sound])?;
                    }
                    let empty = env.string(S_EMPTY);
                    if env.global_true(G_RM) {
                        env.call(F_BIGPRINT, &[env.string(5), empty, arg(1.0)])?;
                        let mode = env.call(F_TYPE_NAME, &[[env.global(G_GAME_TYPE), 0, 0]])?;
                        let n = seconds(env)?;
                        let line = env.call(F_STRCAT, &[mode, env.string(7), n])?;
                        env.call(F_BIGPRINT, &[line, empty, arg(1.0)])?;
                    } else {
                        let n = seconds(env)?;
                        env.call(F_STATUS, &[env.string(8), arg(2.0), n, empty, empty])?;
                    }
                }
            }
            if env.global_float(G_TIME) >= env.global_float(G_STARTTIME) {
                let empty = env.string(S_EMPTY);
                if env.global_true(G_RM) {
                    env.call(F_BIGPRINT, &[env.string(9), env.string(10), arg(1.0)])?;
                } else {
                    env.call(F_STATUS, &[env.string(11), arg(1.0), empty, empty, empty])?;
                }
                env.call(F_PLAY2ALL, &[env.string(12)])?;
                let five = env.function(F_5MIN);
                env.set_global(G_TIME_REMAINING, five);
            }
        }
    } else if Vm::truth(timelimit.to_bits()) {
        let f = env.global(G_TIME_REMAINING);
        env.call_function(f as usize, &[arg(timelimit)])?;
    }
    if env.global_true(G_SDE) {
        let minutes = (env.global_float(G_SDE) - env.global_float(G_STARTTIME)) * PER_MINUTE;
        let text = env.call(F_FTOS, &[arg(minutes)])?;
        env.call(F_CVAR_SET, &[env.string(S_TIMELIMIT), text])?;
        if !env.global_true(G_SD_WARNING) {
            env.set_global_float(G_SD_WARNING, 1.0);
            let sdm = env.call(F_SD_MESSAGE, &[env.string(13)])?;
            if !env.vm.string(sdm[0] as i32).is_empty() {
                let empty = env.string(S_EMPTY);
                env.call(F_STATUS, &[sdm, arg(1.0), empty, empty, empty])?;
            }
        }
    } else if Vm::truth(timelimit.to_bits()) && env.global_float(G_TIME) >= timelimit {
        if !Vm::truth(env.call(F_OVERTIME_ALLOWED, &[])?[0]) || !env.global_true(G_EQUALITY) {
            return finish(env);
        }
        env.call(F_OVERTIME, &[])?;
    }
    if Vm::truth(env.call(F_WINNING, &[arg(fraglimit), [env.global(G_LEADLIMIT), 0, 0]])?[0]) {
        return finish(env);
    }
    if env.global_true(G_SDE) && (env.global_float(G_TIME) >= env.global_float(G_SDE) || !env.global_true(G_EQUALITY)) {
        return finish(env);
    }
    done(env)
}

/// `world_check_5min_remaining` and `world_check_1min_remaining`
/// (`server/world.qc`), the time left checked each frame through
/// `world_check_time_remaining`: once `timelimit` is 5 (1) minutes away
/// or less, the announcer says so and the next check takes over (the
/// 1 minute one, then `world_check_0min_remaining`, which does
/// nothing). Switched by `sv_rust_check_rules`.
const fn minutes_remaining(
    function: &'static str,
    code: u64,
    sound: &'static [&'static str],
    calls: &'static [&'static str],
    run: fn(&mut RuleEnv, &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>>,
) -> Rule {
    Rule { function, cvar: "sv_rust_check_rules", code, parms: &[1], returns: 0, fields: &[], globals: &["time", "world_check_time_remaining"], calls, strings: sound, run: RuleRun::Acts(run) }
}

/// The check `AHEAD` seconds before `timelimit` (`a[0]`).
fn check_remaining<const AHEAD: u32>(env: &mut RuleEnv, a: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    if env.global_float(0) + AHEAD as f32 >= f32::from_bits(a[0][0]) {
        let sound = env.string(0);
        env.call(0, &[sound])?;
        let next = env.function(1);
        env.set_global(1, next);
    }
    Ok(Some([env.vm.globals[0]; 3]))
}

/// `world_check_5min_remaining`, see [`minutes_remaining`].
pub(super) const WORLD_CHECK_5MIN_REMAINING: Rule = minutes_remaining(
    "world_check_5min_remaining",
    0x41e660ec501329ff,
    &["announcer/robotic/5minutesremain.wav"],
    &["sound_play2all", "world_check_1min_remaining"],
    check_remaining::<300>,
);

/// `world_check_1min_remaining`, see [`minutes_remaining`].
pub(super) const WORLD_CHECK_1MIN_REMAINING: Rule = minutes_remaining(
    "world_check_1min_remaining",
    0x8455f65eba46a215,
    &["announcer/robotic/1minuteremains.wav"],
    &["sound_play2all", "world_check_0min_remaining"],
    check_remaining::<60>,
);

/// `world_overtime` (`server/world.qc`), the time up on a tie: unless
/// the mode handles it, another timed overtime (while fewer than
/// `g_timelimit_overtimes` were added, `g_timelimit_overtime` minutes
/// added to `timelimit`, announced), else, once, sudden death for
/// `g_timelimit_suddendeath` more minutes. Switched by
/// `sv_rust_check_rules`.
pub(super) const WORLD_OVERTIME: Rule = Rule {
    function: "world_overtime",
    cvar: "sv_rust_check_rules",
    code: 0x79fbf840be9df96b,
    parms: &[],
    returns: 0,
    fields: &[],
    globals: &["world_check_rules_overtimesadded", "world_check_rules_suddendeathend", "map_starttime"],
    calls: &["plugin_OvertimeHandle", "cvar", "vm_ftos", "cvar_set", "vm_strcat", "game_status_set"],
    strings: &[
        "g_timelimit_overtimes",
        "g_timelimit_overtime",
        "timelimit",
        " ^3minute",
        " ^3minutes",
        "^3Now playing ^1OVERTIME^3!\n\n^3Added ^1{1} ",
        " to the game!",
        "",
        "g_timelimit_suddendeath",
    ],
    run: RuleRun::Acts(|env, _| {
        const G_ADDED: usize = 0;
        const G_SDE: usize = 1;
        const G_STARTTIME: usize = 2;
        const F_HANDLE: usize = 0;
        const F_CVAR: usize = 1;
        const F_FTOS: usize = 2;
        const F_CVAR_SET: usize = 3;
        const F_STRCAT: usize = 4;
        const F_STATUS: usize = 5;
        const S_OVERTIMES: usize = 0;
        const S_OVERTIME: usize = 1;
        const S_TIMELIMIT: usize = 2;
        const S_EMPTY: usize = 7;
        const S_SUDDENDEATH: usize = 8;
        let done = |env: &RuleEnv| Ok(Some([env.vm.globals[0]; 3]));
        let cvar = |env: &mut RuleEnv, k: usize| -> anyhow::Result<f32> {
            let name = env.string(k);
            Ok(f32::from_bits(env.call(F_CVAR, &[name])?[0]))
        };
        if Vm::truth(env.call(F_HANDLE, &[])?[0]) {
            return done(env);
        }
        let added = env.global_float(G_ADDED);
        let timed = added >= 0.0 && added < cvar(env, S_OVERTIMES)? && cvar(env, S_OVERTIME)? != 0.0;
        if timed {
            env.set_global_float(G_ADDED, env.global_float(G_ADDED) + 1.0);
            let tl = cvar(env, S_TIMELIMIT)? + cvar(env, S_OVERTIME)?;
            let text = env.call(F_FTOS, &[arg(tl)])?;
            env.call(F_CVAR_SET, &[env.string(S_TIMELIMIT), text])?;
            let plural = if cvar(env, S_OVERTIME)? == 1.0 { env.string(3) } else { env.string(4) };
            let line = env.call(F_STRCAT, &[env.string(5), plural, env.string(6)])?;
            let minutes = cvar(env, S_OVERTIME)?;
            let minutes = env.call(F_FTOS, &[arg(minutes)])?;
            let empty = env.string(S_EMPTY);
            env.call(F_STATUS, &[line, arg(1.0), minutes, empty, empty])?;
        } else if !env.global_true(G_SDE) {
            let tl = cvar(env, S_TIMELIMIT)? + cvar(env, S_SUDDENDEATH)?;
            env.set_global_float(G_SDE, env.global_float(G_STARTTIME) + 60.0 * tl);
            let text = env.call(F_FTOS, &[arg(tl)])?;
            env.call(F_CVAR_SET, &[env.string(S_TIMELIMIT), text])?;
        }
        done(env)
    }),
};

/// `string(string label, float fl) score_log_label` (`server/score.qc`):
/// a score's label in the match log, `<` added when lower is better
/// (`SCORE_FLAG_LOWER_IS_BETTER`). Its sort-priority marks (`!!`, `!`)
/// never show: the QuakeC tests `fl & (MASK == PRIMARY)`, `==` binding
/// first, so `fl & 0`. Switched by `sv_rust_score_strings`.
pub(super) const SCORE_LOG_LABEL: Rule = Rule {
    function: "score_log_label",
    cvar: "sv_rust_score_strings",
    code: 0xd45ad71f208b8265,
    parms: &[1, 1],
    returns: 1,
    fields: &[],
    globals: &[],
    calls: &["vm_strcat"],
    strings: &["<"],
    run: RuleRun::Acts(|env, a| {
        /// `SCORE_FLAG_LOWER_IS_BETTER`.
        const LOWER_IS_BETTER: i32 = 1;
        let mut label = a[0];
        if bitand(f32::from_bits(a[1][0]), LOWER_IS_BETTER) != 0.0 {
            label = [env.call(0, &[label, env.string(0)])?[0], 0, 0];
        }
        Ok(Some(label))
    }),
};

/// `vote_think` (`server/vote.qc`), each frame: a called vote counted
/// once its time is over (`vote_count`). Switched by
/// `sv_rust_check_rules`, as `map_vote_think`.
pub(super) const VOTE_THINK: Rule = Rule {
    function: "vote_think",
    cvar: "sv_rust_check_rules",
    code: 0xb250fe1d4253e197,
    parms: &[],
    returns: 0,
    fields: &[],
    globals: &["vote_finished", "time"],
    calls: &["vote_count"],
    strings: &[],
    run: RuleRun::Acts(|env, _| {
        if env.global_float(0) > 0.0 && env.global_float(1) > env.global_float(0) {
            env.call(0, &[])?;
        }
        Ok(Some([env.vm.globals[0]; 3]))
    }),
};

/// `map_vote_think` (`server/map_vote.qc`), each frame: the RM game type
/// vote run (the map changed once it ends), else the map vote every 0.5
/// s while it runs and the map has not changed: set up the first time
/// (the next map forced, or no vote without `g_maplist_votable` or
/// players: the next map), then a tick.
pub(super) const MAP_VOTE_THINK: Rule = Rule {
    function: "map_vote_think",
    cvar: "sv_rust_check_rules",
    code: 0x0d3abd4b236031ab,
    parms: &[],
    returns: 0,
    fields: &[],
    globals: &["rm_game_type_vote_run", "map_already_changed", "map_vote_run", "time", "map_vote_nextthink", "map_vote_initialized", "player_count"],
    calls: &["rm_game_type_vote_think", "map_change", "map_vote_tick", "map_do_next_override", "cvar", "map_goto_next", "map_vote_init"],
    strings: &["g_maplist_votable"],
    run: RuleRun::Acts(|env, _| {
        const G_RM_RUN: usize = 0;
        const G_CHANGED: usize = 1;
        const G_RUN: usize = 2;
        const G_TIME: usize = 3;
        const G_NEXTTHINK: usize = 4;
        const G_INITIALIZED: usize = 5;
        const G_PLAYER_COUNT: usize = 6;
        const F_RM_THINK: usize = 0;
        const F_CHANGE: usize = 1;
        const F_TICK: usize = 2;
        const F_OVERRIDE: usize = 3;
        const F_CVAR: usize = 4;
        const F_GOTO_NEXT: usize = 5;
        const F_INIT: usize = 6;
        let done = |env: &RuleEnv| Ok(Some([env.vm.globals[0]; 3]));
        if env.global_true(G_RM_RUN) {
            if !Vm::truth(env.call(F_RM_THINK, &[])?[0]) {
                env.call(F_CHANGE, &[])?;
                env.set_global_float(G_CHANGED, 1.0);
            }
            return done(env);
        }
        if !env.global_true(G_RUN) || env.global_true(G_CHANGED) || env.global_float(G_TIME) < env.global_float(G_NEXTTHINK) {
            return done(env);
        }
        env.set_global_float(G_NEXTTHINK, env.global_float(G_TIME) + 0.5);
        if !env.global_true(G_INITIALIZED) {
            env.set_global_float(G_INITIALIZED, 1.0);
            if Vm::truth(env.call(F_OVERRIDE, &[])?[0]) {
                return done(env);
            }
            let votable = f32::from_bits(env.call(F_CVAR, &[env.string(0)])?[0]);
            if votable == 0.0 || env.global_float(G_PLAYER_COUNT) <= 0.0 {
                env.call(F_GOTO_NEXT, &[])?;
                return done(env);
            }
            env.call(F_INIT, &[])?;
        }
        env.call(F_TICK, &[])?;
        done(env)
    }),
};
