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

/// `VM_CLIENTTYPE_DISCONNECTED`: `clienttype` of a slot nobody holds.
const CLIENTTYPE_DISCONNECTED: f32 = 0.0;
/// `SCORE_FILEDS_MAX` (sic): the player score fields.
const SCORE_FIELDS_MAX: f32 = 20.0;

/// Field `scorefield` of `scores[]` on `e`, through `scores##GETFP`
/// (call `getfp`).
fn score_read(env: &mut RuleEnv, getfp: usize, e: u32, scorefield: f32) -> anyhow::Result<f32> {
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
