//! Health and armour over time, and healing: rules of `server/player.qc`
//! and `server/rm.qc`, their arithmetic in [`rexuiz_game::health`].

use super::{arg, ent, float, vec3};
use crate::vm::{Rule, RuleCtx, RuleEnv, RuleRun};
use rexuiz_game::health::{Drift, drift_seconds, rot_regen};

/// `player_calc_rot_regen` (`server/player.qc`): health, armour and
/// jetpack fuel moving towards their stable values each frame.
/// Switched by `sv_rust_rot_regen`.
pub(super) const PLAYER_CALC_ROT_REGEN: Rule = Rule {
    function: "player_calc_rot_regen",
    cvar: "sv_rust_rot_regen",
    code: 0x75953f4f5acd9a02,
    parms: &[1; 10],
    returns: 1,
    fields: &[],
    globals: &[],
    calls: &[],
    strings: &[],
    run: RuleRun::Reads(player_calc_rot_regen),
};

/// `float(float current, float regenstable, float regenfactor, float
/// regenlinear, float regenframetime, float rotstable, float rotfactor,
/// float rotlinear, float rotframetime, float limit)`.
fn player_calc_rot_regen(_: &RuleCtx, a: &[[u32; 3]]) -> Option<[u32; 3]> {
    let f = |k: usize| f32::from_bits(a[k][0]);
    let regen = Drift { stable: f(1), factor: f(2), linear: f(3), seconds: f(4) };
    let rot = Drift { stable: f(5), factor: f(6), linear: f(7), seconds: f(8) };
    float(rot_regen(f(0), regen, rot, f(9)))
}

/// `player_regen` (`server/player.qc`): each frame, a player's health
/// and armour drift with the plugins' modifiers, and a player rotted
/// below 1 health dies (`event_damage` with `DEATH_ROT`). Its drift is
/// the Rust `player_calc_rot_regen`'s. `sv_rust_player_regen`.
pub(super) const PLAYER_REGEN: Rule = Rule {
    function: "player_regen",
    cvar: "sv_rust_player_regen",
    code: 0x5276c41d2b602549,
    parms: &[],
    returns: 1,
    fields: &["health", "armorvalue", "pauseregen_finished", "pauserothealth_finished", "pauserotarmor_finished", "origin", "event_damage"],
    globals: &[
        "self",
        "time",
        "frametime",
        "plugin_player_health_armor_rot_regen",
        "plugin_player_health_max_mod",
        "plugin_player_armor_health_limit_mod",
        "plugin_player_regen_mod",
        "plugin_player_rot_mod",
        "g_balance_health_limit",
        "g_balance_health_rotstable",
        "g_balance_health_regenstable",
        "g_balance_health_regen",
        "g_balance_health_regenlinear",
        "g_balance_health_rot",
        "g_balance_health_rotlinear",
        "g_balance_armor_limit",
        "g_balance_armor_regenstable",
        "g_balance_armor_regen",
        "g_balance_armor_regenlinear",
        "g_balance_armor_rotstable",
        "g_balance_armor_rot",
        "g_balance_armor_rotlinear",
        "DEATH_ROT",
    ],
    calls: &["plugin_chain_player_health_armor_mods_set"],
    strings: &[],
    run: RuleRun::Acts(player_regen),
};

/// `void()`, on `self`. Every value is read where the QuakeC reads it:
/// `event_damage` may change the player, the plugins' modifiers and the
/// time pauses before the armour's turn.
fn player_regen(env: &mut RuleEnv, _: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    // Fields.
    const HEALTH: usize = 0;
    const ARMOR: usize = 1;
    const PAUSE_REGEN: usize = 2;
    const PAUSE_ROT_HEALTH: usize = 3;
    const PAUSE_ROT_ARMOR: usize = 4;
    const ORIGIN: usize = 5;
    const EVENT_DAMAGE: usize = 6;
    // Globals.
    const SELF: usize = 0;
    const TIME: usize = 1;
    const FRAMETIME: usize = 2;
    const ROT_REGEN: usize = 3;
    const MAX_MOD: usize = 4;
    const LIMIT_MOD: usize = 5;
    const REGEN_MOD: usize = 6;
    const ROT_MOD: usize = 7;
    const DEATH_ROT: usize = 22;
    for k in [ROT_REGEN, MAX_MOD, LIMIT_MOD, REGEN_MOD, ROT_MOD] {
        env.set_global_float(k, 1.0);
    }
    env.call(0, &[])?;
    if env.global_true(ROT_REGEN) {
        let g = |env: &RuleEnv, k: usize| env.global_float(k);
        let me = env.global(SELF);
        let limit = g(env, 8) * g(env, LIMIT_MOD);
        let rot_stable = g(env, 9) * g(env, MAX_MOD);
        let regen_stable = g(env, 10) * g(env, MAX_MOD);
        let (now, frame) = (g(env, TIME), g(env, FRAMETIME));
        let regen = Drift { stable: regen_stable, factor: g(env, 11), linear: g(env, 12), seconds: drift_seconds(g(env, REGEN_MOD), frame, now, env.field_float(me, PAUSE_REGEN)?) };
        let rot = Drift { stable: rot_stable, factor: g(env, 13), linear: g(env, 14), seconds: drift_seconds(g(env, ROT_MOD), frame, now, env.field_float(me, PAUSE_ROT_HEALTH)?) };
        let health = rot_regen(env.field_float(me, HEALTH)?, regen, rot, limit);
        env.set_field_float(me, HEALTH, health)?;
        // Rotted to death: `self.event_damage(self, self, 1, DEATH_ROT,
        // self.origin, '0 0 0')`.
        if env.field_float(me, HEALTH)? < 1.0 {
            let event = env.field(me, EVENT_DAMAGE)? as usize;
            let args = [[me, 0, 0], [me, 0, 0], [1.0f32.to_bits(), 0, 0], [env.global(DEATH_ROT), 0, 0], env.field_vector(me, ORIGIN)?, [0, 0, 0]];
            env.call_function(event, &args)?;
        }
        let me = env.global(SELF);
        let limit = g(env, 15) * g(env, LIMIT_MOD);
        let (now, frame) = (g(env, TIME), g(env, FRAMETIME));
        let regen = Drift { stable: g(env, 16), factor: g(env, 17), linear: g(env, 18), seconds: drift_seconds(g(env, REGEN_MOD), frame, now, env.field_float(me, PAUSE_REGEN)?) };
        let rot = Drift { stable: g(env, 19), factor: g(env, 20), linear: g(env, 21), seconds: drift_seconds(g(env, ROT_MOD), frame, now, env.field_float(me, PAUSE_ROT_ARMOR)?) };
        let armor = rot_regen(env.field_float(me, ARMOR)?, regen, rot, limit);
        env.set_field_float(me, ARMOR, armor)?;
    }
    // A function without a result leaves `OFS_RETURN` as `DONE` does:
    // global 0 copied into its three slots.
    let zero = env.vm.globals[0];
    Ok(Some([zero; 3]))
}

/// `rm_heal` (`server/rm.qc`): healing, the other way of damage (the
/// Medic, the Vampire, items): health and armour up to their limits,
/// rot paused, the Conduit fed, effects and sounds, a push.
/// `sv_rust_heal`.
pub(super) const RM_HEAL: Rule = Rule {
    function: "rm_heal",
    cvar: "sv_rust_heal",
    code: 0x5cf84423d1b053f9,
    parms: &[1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 3, 3],
    returns: 1,
    fields: &["classname", "health", "armorvalue", "pauserothealth_finished", "pauserotarmor_finished", "heal_next_particle", "damageforcescale", "velocity"],
    globals: &["time", "g_balance_health_limit", "g_balance_armor_limit", "g_balance_pause_health_rot", "g_balance_pause_armor_rot"],
    calls: &["rm_buffs_conduit_damage", "clienttype", "rm_damage_indicator", "rm_damage_received_indicator", "rm_effect_heal", "vm_sound"],
    strings: &["misc/mediumhealth.wav", "misc/armor10.wav"],
    run: RuleRun::Acts(rm_heal),
};

/// `float(entity targ, entity inflictor, entity healer, float heal, float
/// aheal, float hlimit, float alimit, float healtype, float pauserot,
/// float pausearot, vector hitloc, vector force)`: the health and armour
/// given.
fn rm_heal(env: &mut RuleEnv, a: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    use rexuiz_game::damage::*;
    use rexuiz_game::quakec::{max, min};
    // Fields.
    const CLASSNAME: usize = 0;
    const HEALTH: usize = 1;
    const ARMORVALUE: usize = 2;
    const PAUSEROTHEALTH_FINISHED: usize = 3;
    const PAUSEROTARMOR_FINISHED: usize = 4;
    const HEAL_NEXT_PARTICLE: usize = 5;
    const DAMAGEFORCESCALE: usize = 6;
    const VELOCITY: usize = 7;
    // Globals.
    const G_TIME: usize = 0;
    const G_G_BALANCE_HEALTH_LIMIT: usize = 1;
    const G_G_BALANCE_ARMOR_LIMIT: usize = 2;
    const G_G_BALANCE_PAUSE_HEALTH_ROT: usize = 3;
    const G_G_BALANCE_PAUSE_ARMOR_ROT: usize = 4;
    // Functions.
    const F_RM_BUFFS_CONDUIT_DAMAGE: usize = 0;
    const F_CLIENTTYPE: usize = 1;
    const F_RM_DAMAGE_INDICATOR: usize = 2;
    const F_RM_DAMAGE_RECEIVED_INDICATOR: usize = 3;
    const F_RM_EFFECT_HEAL: usize = 4;
    const F_VM_SOUND: usize = 5;
    // Strings.
    const S_MEDIUMHEALTH: usize = 0;
    const S_ARMOR10: usize = 1;
    let f = |v: [u32; 3]| f32::from_bits(v[0]);
    let (targ, healer) = (a[0][0], a[2][0]);
    let (mut heal, mut aheal, mut hlimit, mut alimit, healtype, mut pauserot, mut pausearot) = (f(a[3]), f(a[4]), f(a[5]), f(a[6]), f(a[7]), f(a[8]), f(a[9]));
    let (hitloc, force) = (a[10].map(f32::from_bits), a[11].map(f32::from_bits));
    if env.field_is(targ, CLASSNAME, b"player")? {
        // A limit of 0: the game's.
        let health_limit = env.global_float(G_G_BALANCE_HEALTH_LIMIT);
        hlimit = if hlimit != 0.0 { min(&[health_limit, hlimit]) } else { health_limit };
        let armor_limit = env.global_float(G_G_BALANCE_ARMOR_LIMIT);
        alimit = if alimit != 0.0 { min(&[armor_limit, alimit]) } else { armor_limit };
    }
    let silent = healtype == DEATH_RM_ITEM;
    if pauserot < 0.0 {
        pauserot = env.global_float(G_G_BALANCE_PAUSE_HEALTH_ROT);
    }
    if pausearot < 0.0 {
        pausearot = env.global_float(G_G_BALANCE_PAUSE_ARMOR_ROT);
    }
    heal = max(&[0.0, min(&[heal, hlimit - env.field_float(targ, HEALTH)?])]);
    aheal = max(&[0.0, min(&[aheal, alimit - env.field_float(targ, ARMORVALUE)?])]);
    let now = env.global_float(G_TIME);
    let health = env.field_float(targ, HEALTH)? + heal;
    env.set_field_float(targ, HEALTH, health)?;
    let paused = max(&[env.field_float(targ, PAUSEROTHEALTH_FINISHED)?, now + pauserot]);
    env.set_field_float(targ, PAUSEROTHEALTH_FINISHED, paused)?;
    let armor = env.field_float(targ, ARMORVALUE)? + aheal;
    env.set_field_float(targ, ARMORVALUE, armor)?;
    let paused = max(&[env.field_float(targ, PAUSEROTARMOR_FINISHED)?, now + pausearot]);
    env.set_field_float(targ, PAUSEROTARMOR_FINISHED, paused)?;
    if env.field_is(targ, CLASSNAME, b"player")? {
        env.call(F_RM_BUFFS_CONDUIT_DAMAGE, &[ent(targ), ent(healer), arg(heal), arg(aheal), arg(healtype), arg(1.0)])?;
    }
    if heal != 0.0 || aheal != 0.0 {
        if healer != 0 && f(env.call(F_CLIENTTYPE, &[ent(healer)])?) == VM_CLIENTTYPE_REAL && targ != healer {
            env.call(F_RM_DAMAGE_INDICATOR, &[ent(healer), vec3(hitloc), arg(heal), arg(aheal), arg(RM_DAMAGE_HEAL)])?;
        }
        if f(env.call(F_CLIENTTYPE, &[ent(targ)])?) == VM_CLIENTTYPE_REAL {
            env.call(F_RM_DAMAGE_RECEIVED_INDICATOR, &[ent(targ), arg(-0.1 - heal), arg(-0.1 - aheal)])?;
        }
        if !silent {
            if now > env.field_float(targ, HEAL_NEXT_PARTICLE)? {
                env.call(F_RM_EFFECT_HEAL, &[ent(targ)])?;
                env.set_field_float(targ, HEAL_NEXT_PARTICLE, now + 0.2)?;
            }
            for (amount, k) in [(heal, S_MEDIUMHEALTH), (aheal, S_ARMOR10)] {
                if amount != 0.0 {
                    let sample = env.string(k);
                    env.call(F_VM_SOUND, &[ent(targ), arg(CHAN_AUTO), sample, arg(VOL_BASE), arg(ATTN_NORM)])?;
                }
            }
        }
    }
    // The push.
    if env.field_true(targ, DAMAGEFORCESCALE)? && vlen(force) != 0.0 {
        let velocity = add(env.field_vec(targ, VELOCITY)?, scale(force, env.field_float(targ, DAMAGEFORCESCALE)?));
        env.set_field_vec(targ, VELOCITY, velocity)?;
    }
    Ok(Some(arg(heal + aheal)))
}
