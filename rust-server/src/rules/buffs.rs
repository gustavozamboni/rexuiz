//! RocketMinsta's buffs on damage (`server/rm/buffs.qc`), their
//! arithmetic in [`rexuiz_game::buffs`] and [`rexuiz_game::damage`].

use super::{arg, ent, float, vec3};
use crate::vm::{Rule, RuleCtx, RuleEnv, RuleRun};
use rexuiz_game::damage::{Tenacity, tenacity_damage};

/// `rm_buffs_tenacity_damage` (`server/rm/buffs.qc`): the damage a
/// player with the Tenacity buff takes. `sv_rust_tenacity`.
pub(super) const RM_BUFFS_TENACITY_DAMAGE: Rule = Rule {
    function: "rm_buffs_tenacity_damage",
    cvar: "sv_rust_tenacity",
    code: 0x3c8a3c1608184729,
    parms: &[1, 1, 1, 1],
    returns: 1,
    fields: &["effective_buffs"],
    globals: &["g_buffs_tenacity_takedamage", "g_buffs_tenacity_takedamage_aoe", "g_buffs_tenacity_takedamage_self"],
    calls: &[],
    strings: &[],
    run: RuleRun::Reads(rm_buffs_tenacity_damage),
};

/// `float(entity targ, entity attacker, float damage, float deathtype)`.
fn rm_buffs_tenacity_damage(ctx: &RuleCtx, a: &[[u32; 3]]) -> Option<[u32; 3]> {
    let (target, attacker) = (a[0][0], a[1][0]);
    let f = |k: usize| f32::from_bits(a[k][0]);
    let t = Tenacity { direct: ctx.global_float(0), area: ctx.global_float(1), own: ctx.global_float(2) };
    float(tenacity_damage(ctx.field_float(target, 0)?, target == attacker, f(2), f(3), t))
}

/// `rm_buffs_ignite_damage` (`server/rm/buffs.qc`): an Ignite attacker's hit sets fire to the target, and does less itself. `sv_rust_buffs_ignite`.
pub(super) const RM_BUFFS_IGNITE_DAMAGE: Rule = Rule {
    function: "rm_buffs_ignite_damage",
    cvar: "sv_rust_buffs_ignite",
    code: 0x2688cca777d0912f,
    parms: &[1, 1, 1, 1, 1],
    returns: 1,
    fields: &["classname", "effective_buffs"],
    globals: &["g_buffs_ignite_damage_fire", "g_buffs_ignite_burntime", "g_buffs_ignite_damage_base"],
    calls: &["team_is_different_teams", "rm_buffs_tenacity_damage", "fire_add_damage"],
    strings: &[],
    run: RuleRun::Acts(rm_buffs_ignite_damage),
};

/// `float(entity targ, entity attacker, entity inflictor, float damage,
/// float deathtype)`: the damage left.
fn rm_buffs_ignite_damage(env: &mut RuleEnv, a: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    use rexuiz_game::buffs::*;
    use rexuiz_game::damage::*;
    // Fields.
    const CLASSNAME: usize = 0;
    const EFFECTIVE_BUFFS: usize = 1;
    // Globals.
    const G_G_BUFFS_IGNITE_DAMAGE_FIRE: usize = 0;
    const G_G_BUFFS_IGNITE_BURNTIME: usize = 1;
    const G_G_BUFFS_IGNITE_DAMAGE_BASE: usize = 2;
    // Functions.
    const F_TEAM_IS_DIFFERENT_TEAMS: usize = 0;
    const F_RM_BUFFS_TENACITY_DAMAGE: usize = 1;
    const F_FIRE_ADD_DAMAGE: usize = 2;
    let f = |v: [u32; 3]| f32::from_bits(v[0]);
    let (targ, attacker, inflictor) = (a[0][0], a[1][0], a[2][0]);
    let (mut damage, deathtype) = (f(a[3]), f(a[4]));
    if damage != 0.0
        && targ != attacker
        && targ != inflictor
        && env.field_is(attacker, CLASSNAME, b"player")?
        && bitand(deathtype, DEATH_WEAPONMASK) != NADGET_TRANSLOC
        && (!(deathtype >= DEATH_SPECIAL_START) || deathtype == DEATH_RM_ARC)
        && present(env.field_float(attacker, EFFECTIVE_BUFFS)?, IGNITE)
    {
        let diffteam = crate::vm::Vm::truth(env.call(F_TEAM_IS_DIFFERENT_TEAMS, &[ent(attacker), ent(targ)])?[0]);
        if diffteam || present(env.field_float(attacker, EFFECTIVE_BUFFS)?, MEDIC) {
            let fdamage = damage * env.global_float(G_G_BUFFS_IGNITE_DAMAGE_FIRE);
            if !diffteam || f(env.call(F_RM_BUFFS_TENACITY_DAMAGE, &[ent(targ), ent(attacker), arg(fdamage), arg(DEATH_RM_IGNITE)])?) != 0.0 {
                let burntime = env.global_float(G_G_BUFFS_IGNITE_BURNTIME);
                env.call(F_FIRE_ADD_DAMAGE, &[ent(targ), ent(attacker), arg(fdamage), arg(burntime), arg(DEATH_RM_IGNITE)])?;
            }
            damage *= env.global_float(G_G_BUFFS_IGNITE_DAMAGE_BASE);
        }
    }
    Ok(Some(arg(damage)))
}

/// `rm_buffs_arc_damage` (`server/rm/buffs.qc`): an Arc attacker's hit arcs to the target's neighbours. `sv_rust_buffs_arc`.
pub(super) const RM_BUFFS_ARC_DAMAGE: Rule = Rule {
    function: "rm_buffs_arc_damage",
    cvar: "sv_rust_buffs_arc",
    code: 0x64ecaec1be088489,
    parms: &[1, 1, 1, 1],
    returns: 1,
    fields: &["effective_buffs", "buffs_arc_hit"],
    globals: &["g_buffs_arc_multiplier_hg", "g_buffs_arc_multiplier", "g_buffs_arc_range", "g_buffs_arc_pushback", "COLOR_TEAM2"],
    calls: &["arc_damage"],
    strings: &[],
    run: RuleRun::Acts(rm_buffs_arc_damage),
};

/// `void(entity targ, entity attacker, float damage, float deathtype)`.
fn rm_buffs_arc_damage(env: &mut RuleEnv, a: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    use rexuiz_game::buffs::*;
    use rexuiz_game::damage::*;
    // Fields.
    const EFFECTIVE_BUFFS: usize = 0;
    const BUFFS_ARC_HIT: usize = 1;
    // Globals.
    const G_G_BUFFS_ARC_MULTIPLIER_HG: usize = 0;
    const G_G_BUFFS_ARC_MULTIPLIER: usize = 1;
    const G_G_BUFFS_ARC_RANGE: usize = 2;
    const G_G_BUFFS_ARC_PUSHBACK: usize = 3;
    const G_COLOR_TEAM2: usize = 4;
    // Functions.
    const F_ARC_DAMAGE: usize = 0;
    let f = |v: [u32; 3]| f32::from_bits(v[0]);
    let done = |env: &RuleEnv| -> anyhow::Result<Option<[u32; 3]>> { Ok(Some([env.vm.globals[0]; 3])) };
    let (targ, attacker) = (a[0][0], a[1][0]);
    let (damage, deathtype) = (f(a[2]), f(a[3]));
    if !present(env.field_float(attacker, EFFECTIVE_BUFFS)?, ARC) {
        return done(env);
    }
    let nadget = bitand(deathtype, DEATH_WEAPONMASK);
    let mul = env.global_float(if nadget >= NADGET_START && nadget <= NADGET_END { G_G_BUFFS_ARC_MULTIPLIER_HG } else { G_G_BUFFS_ARC_MULTIPLIER });
    if mul <= 0.0 {
        return done(env);
    }
    let (range, pushback, color) = (env.global_float(G_G_BUFFS_ARC_RANGE), env.global_float(G_G_BUFFS_ARC_PUSHBACK), env.global_float(G_COLOR_TEAM2));
    let hitfield = env.field_ofs(BUFFS_ARC_HIT);
    env.call(F_ARC_DAMAGE, &[ent(targ), ent(attacker), arg(damage), arg(DEATH_RM_ARC), arg(range), arg(mul), arg(pushback), arg(color), [hitfield, 0, 0]])?;
    done(env)
}

/// `rm_buffs_vampire_damage` (`server/rm/buffs.qc`): a Vampire attacker heals by the damage done, at once or over time. `sv_rust_buffs_vampire`.
pub(super) const RM_BUFFS_VAMPIRE_DAMAGE: Rule = Rule {
    function: "rm_buffs_vampire_damage",
    cvar: "sv_rust_buffs_vampire",
    code: 0xd6a0492d88bcb91e,
    parms: &[1, 1, 1, 1],
    returns: 1,
    fields: &["effective_buffs", "buff_vamp_ticks", "buff_vamp_healthpool"],
    globals: &["g_buffs_vampire_time", "g_buffs_vampire_factor", "g_buffs_vampire_limit", "g_buffs_vampire_pauserot"],
    calls: &["rm_heal"],
    strings: &[],
    run: RuleRun::Acts(rm_buffs_vampire_damage),
};

/// `void(entity targ, entity a, float damage, float deathtype)`.
fn rm_buffs_vampire_damage(env: &mut RuleEnv, a: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    use rexuiz_game::buffs::*;
    use rexuiz_game::damage::*;
    // Fields.
    const EFFECTIVE_BUFFS: usize = 0;
    const BUFF_VAMP_TICKS: usize = 1;
    const BUFF_VAMP_HEALTHPOOL: usize = 2;
    // Globals.
    const G_G_BUFFS_VAMPIRE_TIME: usize = 0;
    const G_G_BUFFS_VAMPIRE_FACTOR: usize = 1;
    const G_G_BUFFS_VAMPIRE_LIMIT: usize = 2;
    const G_G_BUFFS_VAMPIRE_PAUSEROT: usize = 3;
    // Functions.
    const F_RM_HEAL: usize = 0;
    let f = |v: [u32; 3]| f32::from_bits(v[0]);
    let done = |env: &RuleEnv| -> anyhow::Result<Option<[u32; 3]>> { Ok(Some([env.vm.globals[0]; 3])) };
    let attacker = a[1][0];
    let damage = f(a[2]);
    if damage <= 0.0 || !present(env.field_float(attacker, EFFECTIVE_BUFFS)?, VAMPIRE) {
        return done(env);
    }
    // A sanity check: ticks without a pool or a pool without ticks.
    let (ticks, pool) = (env.field_true(attacker, BUFF_VAMP_TICKS)?, env.field_true(attacker, BUFF_VAMP_HEALTHPOOL)?);
    if ticks != pool {
        env.set_field_float(attacker, BUFF_VAMP_HEALTHPOOL, 0.0)?;
        env.set_field_float(attacker, BUFF_VAMP_TICKS, 0.0)?;
    }
    let (ticks, factor) = (env.global_float(G_G_BUFFS_VAMPIRE_TIME), env.global_float(G_G_BUFFS_VAMPIRE_FACTOR));
    if ticks > 0.0 {
        // The duration refreshed, the pool grown.
        env.set_field_float(attacker, BUFF_VAMP_TICKS, ticks)?;
        let pool = env.field_float(attacker, BUFF_VAMP_HEALTHPOOL)? + damage * factor;
        env.set_field_float(attacker, BUFF_VAMP_HEALTHPOOL, pool)?;
    } else {
        // Healing at once.
        let (limit, pauserot) = (env.global_float(G_G_BUFFS_VAMPIRE_LIMIT), env.global_float(G_G_BUFFS_VAMPIRE_PAUSEROT));
        let args = [ent(attacker), ent(0), ent(attacker), arg(damage * factor), arg(0.0), arg(limit), arg(0.0), arg(DEATH_RM_VAMPIRE), arg(pauserot), arg(0.0), [0; 3], [0; 3]];
        env.call(F_RM_HEAL, &args)?;
    }
    done(env)
}

/// `rm_buffs_endurance_damage` (`server/rm/buffs.qc`): an Endurance target takes part of a hit now, part over time. `sv_rust_buffs_endurance`.
pub(super) const RM_BUFFS_ENDURANCE_DAMAGE: Rule = Rule {
    function: "rm_buffs_endurance_damage",
    cvar: "sv_rust_buffs_endurance",
    code: 0x7a8a47ba536251b3,
    parms: &[1, 1, 1, 1],
    returns: 1,
    fields: &["effective_buffs"],
    globals: &["g_buffs_endurance_damage_dot_duration", "g_buffs_endurance_damage_direct", "g_buffs_endurance_damage_dot"],
    calls: &["rm_buffs_endurance_dot_apply"],
    strings: &[],
    run: RuleRun::Acts(rm_buffs_endurance_damage),
};

/// `float(entity targ, entity attacker, float damage, float deathtype)`:
/// the damage taken now.
fn rm_buffs_endurance_damage(env: &mut RuleEnv, a: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    use rexuiz_game::buffs::*;
    use rexuiz_game::damage::*;
    // Fields.
    const EFFECTIVE_BUFFS: usize = 0;
    // Globals.
    const G_G_BUFFS_ENDURANCE_DAMAGE_DOT_DURATION: usize = 0;
    const G_G_BUFFS_ENDURANCE_DAMAGE_DIRECT: usize = 1;
    const G_G_BUFFS_ENDURANCE_DAMAGE_DOT: usize = 2;
    // Functions.
    const F_RM_BUFFS_ENDURANCE_DOT_APPLY: usize = 0;
    let f = |v: [u32; 3]| f32::from_bits(v[0]);
    let (targ, attacker) = (a[0][0], a[1][0]);
    let (damage, deathtype) = (f(a[2]), f(a[3]));
    if deathtype == DEATH_RM_ENDURANCE || damage <= 0.0 || !present(env.field_float(targ, EFFECTIVE_BUFFS)?, ENDURANCE) {
        return Ok(Some(arg(damage)));
    }
    let ticks = env.global_float(G_G_BUFFS_ENDURANCE_DAMAGE_DOT_DURATION);
    let (direct, dot) = endurance_split(damage, env.global_float(G_G_BUFFS_ENDURANCE_DAMAGE_DIRECT), env.global_float(G_G_BUFFS_ENDURANCE_DAMAGE_DOT));
    if dot > 0.0 {
        env.call(F_RM_BUFFS_ENDURANCE_DOT_APPLY, &[ent(targ), ent(attacker), arg(ticks), arg(dot)])?;
    }
    Ok(Some(arg(direct)))
}

/// `rm_buffs_conduit_damage` (`server/rm/buffs.qc`): a Conduit target pools what it takes (or is healed), to give back. `sv_rust_buffs_conduit`.
pub(super) const RM_BUFFS_CONDUIT_DAMAGE: Rule = Rule {
    function: "rm_buffs_conduit_damage",
    cvar: "sv_rust_buffs_conduit",
    code: 0x07333a5bde0af3da,
    parms: &[1, 1, 1, 1, 1, 1],
    returns: 1,
    fields: &["effective_buffs", "buff_conduit_hpool", "buff_conduit_apool", "buff_conduit_dpool"],
    globals: &["g_buffs_conduit_factor_heal_to_heal", "g_buffs_conduit_factor_damage_to_heal", "g_buffs_conduit_factor_heal_to_damage", "g_buffs_conduit_factor_damage_to_damage"],
    calls: &[],
    strings: &[],
    run: RuleRun::Acts(rm_buffs_conduit_damage),
};

/// `void(entity targ, entity attacker, float hdamage, float adamage,
/// float deathtype, float is_heal)`.
fn rm_buffs_conduit_damage(env: &mut RuleEnv, a: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    use rexuiz_game::buffs::*;
    use rexuiz_game::damage::*;
    // Fields.
    const EFFECTIVE_BUFFS: usize = 0;
    const BUFF_CONDUIT_HPOOL: usize = 1;
    const BUFF_CONDUIT_APOOL: usize = 2;
    const BUFF_CONDUIT_DPOOL: usize = 3;
    // Globals.
    const G_G_BUFFS_CONDUIT_FACTOR_HEAL_TO_HEAL: usize = 0;
    const G_G_BUFFS_CONDUIT_FACTOR_DAMAGE_TO_HEAL: usize = 1;
    const G_G_BUFFS_CONDUIT_FACTOR_HEAL_TO_DAMAGE: usize = 2;
    const G_G_BUFFS_CONDUIT_FACTOR_DAMAGE_TO_DAMAGE: usize = 3;
    let f = |v: [u32; 3]| f32::from_bits(v[0]);
    let done = |env: &RuleEnv| -> anyhow::Result<Option<[u32; 3]>> { Ok(Some([env.vm.globals[0]; 3])) };
    let targ = a[0][0];
    let (hdamage, adamage, deathtype, is_heal) = (f(a[2]), f(a[3]), f(a[4]), crate::vm::Vm::truth(a[5][0]));
    if hdamage + adamage == 0.0 || !present(env.field_float(targ, EFFECTIVE_BUFFS)?, CONDUIT) {
        return done(env);
    }
    if deathtype == DEATH_RM_CONDUIT || bitand(deathtype, DEATH_WEAPONMASK) == NADGET_LINKER {
        return done(env);
    }
    let c = Conduit {
        heal_to_heal: env.global_float(G_G_BUFFS_CONDUIT_FACTOR_HEAL_TO_HEAL),
        damage_to_heal: env.global_float(G_G_BUFFS_CONDUIT_FACTOR_DAMAGE_TO_HEAL),
        heal_to_damage: env.global_float(G_G_BUFFS_CONDUIT_FACTOR_HEAL_TO_DAMAGE),
        damage_to_damage: env.global_float(G_G_BUFFS_CONDUIT_FACTOR_DAMAGE_TO_DAMAGE),
    };
    for (k, more) in [BUFF_CONDUIT_HPOOL, BUFF_CONDUIT_APOOL, BUFF_CONDUIT_DPOOL].into_iter().zip(conduit_pools(c, hdamage, adamage, is_heal)) {
        let pool = env.field_float(targ, k)? + more;
        env.set_field_float(targ, k, pool)?;
    }
    done(env)
}

/// `rm_buffs_reaper_frag` (`server/rm/buffs.qc`): a kill by or of a Reaper gives the victim's buffs to the killer. `sv_rust_buffs_reaper`.
pub(super) const RM_BUFFS_REAPER_FRAG: Rule = Rule {
    function: "rm_buffs_reaper_frag",
    cvar: "sv_rust_buffs_reaper",
    code: 0x8ccaddf1852bd6d9,
    parms: &[1, 1],
    returns: 1,
    fields: &["effective_buffs", "buffs"],
    globals: &["g_buffs_reaper_buff_banmask"],
    calls: &["rm_buffs_give"],
    strings: &[],
    run: RuleRun::Acts(rm_buffs_reaper_frag),
};

/// `void(entity targ, entity attacker)`.
fn rm_buffs_reaper_frag(env: &mut RuleEnv, a: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    use rexuiz_game::buffs::*;
    // Fields.
    const EFFECTIVE_BUFFS: usize = 0;
    const BUFFS: usize = 1;
    // Globals.
    const G_G_BUFFS_REAPER_BUFF_BANMASK: usize = 0;
    // Functions.
    const F_RM_BUFFS_GIVE: usize = 0;
    let done = |env: &RuleEnv| -> anyhow::Result<Option<[u32; 3]>> { Ok(Some([env.vm.globals[0]; 3])) };
    let (targ, attacker) = (a[0][0], a[1][0]);
    if !present(env.field_float(attacker, EFFECTIVE_BUFFS)?, REAPER) && !present(env.field_float(targ, EFFECTIVE_BUFFS)?, REAPER) {
        return done(env);
    }
    let buffs = reaped(env.field_float(targ, BUFFS)?, env.global_float(G_G_BUFFS_REAPER_BUFF_BANMASK));
    env.call(F_RM_BUFFS_GIVE, &[ent(attacker), arg(buffs), arg(0.0)])?;
    done(env)
}

/// `rm_buffs_medic_damage` (`server/rm/buffs.qc`): a Medic's hits on team mates and on himself heal, and hurt foes less. `sv_rust_buffs_medic`.
pub(super) const RM_BUFFS_MEDIC_DAMAGE: Rule = Rule {
    function: "rm_buffs_medic_damage",
    cvar: "sv_rust_buffs_medic",
    code: 0xe0c943ef04ae83a3,
    parms: &[1, 1, 1, 1, 1, 3, 3],
    returns: 1,
    fields: &["iscreature", "effective_buffs", "team", "hg_shield"],
    globals: &["team_teams", "g_buffs_medic_healfactor", "g_buffs_medic_selfhealfactor", "g_buffs_medic_forcefactor_self", "g_buffs_medic_forcefactor_team", "g_buffs_medic_maxhealth", "g_buffs_medic_pauserot", "g_buffs_medic_damagefactor"],
    calls: &["rm_buffs_ignite_damage", "rm_heal", "rm_buffs_vampire_damage", "rm_buffs_arc_damage"],
    strings: &[],
    run: RuleRun::Acts(rm_buffs_medic_damage),
};

/// `float(entity targ, entity attacker, entity inflictor, float damage,
/// float deathtype, vector hitloc, vector force)`: the damage left, or -1
/// when the hit healed.
fn rm_buffs_medic_damage(env: &mut RuleEnv, a: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    use rexuiz_game::buffs::*;
    use rexuiz_game::damage::*;
    // Fields.
    const ISCREATURE: usize = 0;
    const EFFECTIVE_BUFFS: usize = 1;
    const TEAM: usize = 2;
    const HG_SHIELD: usize = 3;
    // Globals.
    const G_TEAM_TEAMS: usize = 0;
    const G_G_BUFFS_MEDIC_HEALFACTOR: usize = 1;
    const G_G_BUFFS_MEDIC_SELFHEALFACTOR: usize = 2;
    const G_G_BUFFS_MEDIC_FORCEFACTOR_SELF: usize = 3;
    const G_G_BUFFS_MEDIC_FORCEFACTOR_TEAM: usize = 4;
    const G_G_BUFFS_MEDIC_MAXHEALTH: usize = 5;
    const G_G_BUFFS_MEDIC_PAUSEROT: usize = 6;
    const G_G_BUFFS_MEDIC_DAMAGEFACTOR: usize = 7;
    // Functions.
    const F_RM_BUFFS_IGNITE_DAMAGE: usize = 0;
    const F_RM_HEAL: usize = 1;
    const F_RM_BUFFS_VAMPIRE_DAMAGE: usize = 2;
    const F_RM_BUFFS_ARC_DAMAGE: usize = 3;
    let f = |v: [u32; 3]| f32::from_bits(v[0]);
    let (targ, attacker, inflictor) = (a[0][0], a[1][0], a[2][0]);
    let (mut damage, deathtype) = (f(a[3]), f(a[4]));
    let (hitloc, mut force) = (a[5].map(f32::from_bits), a[6].map(f32::from_bits));
    // `DEATH_RM_ISPROJECTED`: carried on by Arc, Ignite, Endurance.
    let projected = deathtype == DEATH_RM_ARC || deathtype == DEATH_RM_IGNITE || deathtype == DEATH_RM_ENDURANCE;
    if !env.field_true(targ, ISCREATURE)? || deathtype == DEATH_RM_ENDURANCE || (deathtype >= DEATH_SPECIAL_START && !projected) {
        return Ok(Some(arg(damage)));
    }
    if !present(env.field_float(attacker, EFFECTIVE_BUFFS)?, MEDIC) {
        return Ok(Some(arg(damage)));
    }
    if (env.global_true(G_TEAM_TEAMS) && env.field_float(attacker, TEAM)? == env.field_float(targ, TEAM)?) || attacker == targ {
        // Arc and Ignite scale off the first heal: kept as it is.
        let mut heal = damage;
        if !projected {
            heal = damage * env.global_float(G_G_BUFFS_MEDIC_HEALFACTOR);
            if attacker == targ {
                heal *= env.global_float(G_G_BUFFS_MEDIC_SELFHEALFACTOR);
            }
        }
        let push = env.global_float(if attacker == targ { G_G_BUFFS_MEDIC_FORCEFACTOR_SELF } else { G_G_BUFFS_MEDIC_FORCEFACTOR_TEAM });
        force = scale(force, push);
        heal = f(env.call(F_RM_BUFFS_IGNITE_DAMAGE, &[ent(targ), ent(attacker), ent(inflictor), arg(heal), arg(deathtype)])?);
        let (maxhealth, pauserot) = (env.global_float(G_G_BUFFS_MEDIC_MAXHEALTH), env.global_float(G_G_BUFFS_MEDIC_PAUSEROT));
        let args = [ent(targ), ent(inflictor), ent(attacker), arg(heal), arg(0.0), arg(maxhealth), arg(0.0), arg(deathtype), arg(pauserot), arg(0.0), vec3(hitloc), vec3(force)];
        heal = f(env.call(F_RM_HEAL, &args)?);
        if attacker != targ {
            let own = heal * env.global_float(G_G_BUFFS_MEDIC_SELFHEALFACTOR);
            env.call(F_RM_BUFFS_VAMPIRE_DAMAGE, &[ent(attacker), ent(attacker), arg(own), arg(deathtype)])?;
        }
        if !projected {
            env.call(F_RM_BUFFS_ARC_DAMAGE, &[ent(targ), ent(attacker), arg(heal), arg(deathtype)])?;
        }
        return Ok(Some(arg(-1.0)));
    } else if !env.field_true(attacker, HG_SHIELD)? && !projected {
        damage *= env.global_float(G_G_BUFFS_MEDIC_DAMAGEFACTOR);
    }
    Ok(Some(arg(damage)))
}
