//! What every map entity goes through before its spawn function
//! (`entity_spawn_pre`, `server/entity.qc`, the engine's
//! `SV_OnEntityPreSpawnFunction`), under the cvar `sv_rust_entity_spawn`.

use crate::vm::{Rule, RuleEnv, RuleRun};

/// `entity_spawn_pre()` (`server/entity.qc`), with `self` the entity
/// about to spawn (nothing for the world):
/// - the game type patterns cached once (`g_gametype_patterns`, else
///   guessed: `team|ctf` in teams, `tournament|duel` with 2 players at
///   most, `ffa`);
/// - an entity with a `gametypefilter`, `gametype`, `not_gametype` or
///   `cvarfilter` is left to the QuakeC, before anything changes (rare,
///   and all strings: the QuakeC then caches the patterns as above);
/// - Radiant's special angles `0 -1 0` and `0 -2 0` made pitches of -90
///   and 90;
/// - each set `originjitter`, `anglesjitter` component and `anglejitter`
///   moves it by up to that much, one `random()` each, in the QuakeC's
///   order;
/// - its `count` multiplied by `g_spawncountmultiply_<classname>` when
///   set;
/// - replaced as `g_spawnreplace_<classname>` says, else as
///   `sv_spawnreplace_<classname>` (then `g_spawnreplace_` again),
///   through `entity_spawn_replace`;
/// - the plugins' hook, then `entity_not_per_player` and
///   `entity_per_player_force` cleared.
pub(super) const ENTITY_SPAWN_PRE: Rule = Rule {
    function: "SV_OnEntityPreSpawnFunction",
    cvar: "sv_rust_entity_spawn",
    code: 0x01f93b8b7225c995,
    parms: &[],
    returns: 0,
    fields: &["gametypefilter", "gametype", "not_gametype", "cvarfilter", "angles", "origin", "originjitter", "anglesjitter", "anglejitter", "count", "classname"],
    globals: &["self", "entity_gametype_patterns", "team_teams", "entity_not_per_player", "entity_per_player_force"],
    calls: &["cvar_string", "cvar", "random", "vm_strcat", "entity_spawn_replace", "plugin_chain_entity_spawn_pre"],
    strings: &["g_gametype_patterns", "team|ctf", "g_maxplayers", "tournament|duel", "ffa", "g_spawncountmultiply_", "g_spawnreplace_", "sv_spawnreplace_"],
    run: RuleRun::Acts(entity_spawn_pre),
};

/// `void(void)`.
fn entity_spawn_pre(env: &mut RuleEnv, _: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    const GAMETYPEFILTER: usize = 0;
    const GAMETYPE: usize = 1;
    const NOT_GAMETYPE: usize = 2;
    const CVARFILTER: usize = 3;
    const ANGLES: usize = 4;
    const ORIGIN: usize = 5;
    const ORIGINJITTER: usize = 6;
    const ANGLESJITTER: usize = 7;
    const ANGLEJITTER: usize = 8;
    const COUNT: usize = 9;
    const CLASSNAME: usize = 10;
    const G_SELF: usize = 0;
    const G_PATTERNS: usize = 1;
    const G_TEAMS: usize = 2;
    const G_NOT_PER_PLAYER: usize = 3;
    const G_PER_PLAYER_FORCE: usize = 4;
    const F_CVAR_STRING: usize = 0;
    const F_CVAR: usize = 1;
    const F_RANDOM: usize = 2;
    const F_STRCAT: usize = 3;
    const F_REPLACE: usize = 4;
    const F_HOOK: usize = 5;
    const S_PATTERNS: usize = 0;
    const S_TEAM: usize = 1;
    const S_MAXPLAYERS: usize = 2;
    const S_DUEL: usize = 3;
    const S_FFA: usize = 4;
    const S_MULTIPLY: usize = 5;
    const S_G_REPLACE: usize = 6;
    const S_SV_REPLACE: usize = 7;
    let me = env.global(G_SELF);
    if me == 0 {
        return Ok(Some([env.vm.globals[0]; 3]));
    }
    let empty = |env: &RuleEnv, k: usize| -> anyhow::Result<bool> { Ok(env.vm.string(env.field(me, k)? as i32).is_empty()) };
    for filter in [GAMETYPEFILTER, GAMETYPE, NOT_GAMETYPE, CVARFILTER] {
        if !empty(env, filter)? {
            return Ok(None);
        }
    }
    if env.vm.string(env.global(G_PATTERNS) as i32).is_empty() {
        let name = env.string(S_PATTERNS);
        let patterns = env.call(F_CVAR_STRING, &[name])?[0];
        env.set_global(G_PATTERNS, patterns);
        if env.vm.string(patterns as i32).is_empty() {
            let guess = if env.global_true(G_TEAMS) {
                S_TEAM
            } else {
                let name = env.string(S_MAXPLAYERS);
                if f32::from_bits(env.call(F_CVAR, &[name])?[0]) == 2.0 { S_DUEL } else { S_FFA }
            };
            env.set_global(G_PATTERNS, env.string(guess)[0]);
        }
    }
    // Radiant's straight up and down.
    let mut angles = env.field_vec(me, ANGLES)?;
    if angles == [0.0, -1.0, 0.0] {
        angles = [-90.0, 0.0, 0.0];
        env.set_field_vec(me, ANGLES, angles)?;
    } else if angles == [0.0, -2.0, 0.0] {
        angles = [90.0, 0.0, 0.0];
        env.set_field_vec(me, ANGLES, angles)?;
    }
    // Jitter: `x + (random() * 2 - 1) * j`, each component read and
    // written in turn as the QuakeC does.
    let jitter = |env: &mut RuleEnv, at: usize, i: usize, by: f32| -> anyhow::Result<()> {
        if by != 0.0 {
            let r = f32::from_bits(env.call(F_RANDOM, &[])?[0]);
            let mut v = env.field_vec(me, at)?;
            v[i] += (r * 2.0 - 1.0) * by;
            env.set_field_vec(me, at, v)?;
        }
        Ok(())
    };
    let origin_jitter = env.field_vec(me, ORIGINJITTER)?;
    for (i, &by) in origin_jitter.iter().enumerate() {
        jitter(env, ORIGIN, i, by)?;
    }
    let angles_jitter = env.field_vec(me, ANGLESJITTER)?;
    for (i, &by) in angles_jitter.iter().enumerate() {
        jitter(env, ANGLES, i, by)?;
    }
    let by = env.field_float(me, ANGLEJITTER)?;
    jitter(env, ANGLES, 1, by)?;
    // The count multiplier of its class.
    let classname = [env.field(me, CLASSNAME)?, 0, 0];
    let prefix = env.string(S_MULTIPLY);
    let name = env.call(F_STRCAT, &[prefix, classname])?;
    let multiply = f32::from_bits(env.call(F_CVAR, &[name])?[0]);
    if multiply != 0.0 {
        let count = env.field_float(me, COUNT)?;
        env.set_field_float(me, COUNT, count * multiply)?;
    }
    // Its replacement (`classname` read again each time: a replacement
    // changes it).
    let replace = |env: &mut RuleEnv, prefix: usize| -> anyhow::Result<bool> {
        let classname = [env.field(me, CLASSNAME)?, 0, 0];
        let prefix = env.string(prefix);
        let name = env.call(F_STRCAT, &[prefix, classname])?;
        let with = env.call(F_CVAR_STRING, &[name])?;
        Ok(f32::from_bits(env.call(F_REPLACE, &[with])?[0]) != 0.0)
    };
    if !replace(env, S_G_REPLACE)? && replace(env, S_SV_REPLACE)? {
        replace(env, S_G_REPLACE)?;
    }
    env.call(F_HOOK, &[])?;
    env.set_global_float(G_NOT_PER_PLAYER, 0.0);
    env.set_global_float(G_PER_PLAYER_FORCE, 0.0);
    Ok(Some([env.vm.globals[0]; 3]))
}
