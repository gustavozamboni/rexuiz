//! The game's rules done in Rust: QuakeC functions of Rexuiz's
//! `progs.dat` that the VM runs as Rust code ([`crate::vm::Rule`]), their
//! arithmetic shared with the viewer through the `rexuiz-game` crate.
//! The program is unchanged: a `progs.dat` whose function is missing or
//! has other parameters keeps its QuakeC.
//!
//! Settings, read each frame:
//!
//! - `sv_rust_rules` (default 1): 0 runs every rule's QuakeC, 1 the Rust
//!   rules, 2 both, the QuakeC result used and any Rust result that
//!   differs logged (the first 5 per rule and map) and counted. Rules
//!   that change the game's state ([`RuleRun::Acts`]) cannot run twice:
//!   2 runs their QuakeC, and the lockstep test checks them
//!   (`rust_rules_keep_games_identical` in `server.rs`);
//! - one cvar per rule (default 1), 0 giving that rule alone back to
//!   QuakeC, in every mode: see [`RULES`].
//!
//! The console command `rust_rules` lists them with their counts.

use crate::console::Cvars;
use crate::vm::{Rule, RuleCtx, RuleEnv, RuleMode, RuleRun, Vm};
#[cfg(test)]
use crate::progs::{OFS_PARM0, OFS_RETURN};
use rexuiz_game::damage::{Tenacity, different_teams, tenacity_damage};
use rexuiz_game::health::{Drift, drift_seconds, rot_regen};

/// The rules, by QuakeC function.
pub static RULES: &[Rule] = &[
    // `player_calc_rot_regen` (`server/player.qc`): health, armour and
    // jetpack fuel moving towards their stable values each frame.
    // Switched by `sv_rust_rot_regen`.
    Rule {
        function: "player_calc_rot_regen",
        cvar: "sv_rust_rot_regen",
        parms: &[1; 10],
        returns: 1,
        fields: &[],
        globals: &[],
        calls: &[],
        run: RuleRun::Reads(player_calc_rot_regen),
    },
    // `team_is_different_teams` (`server/team.qc`): whether two entities
    // are foes, asked on every hit, kill and pickup. `sv_rust_teams`.
    Rule {
        function: "team_is_different_teams",
        cvar: "sv_rust_teams",
        parms: &[1, 1],
        returns: 1,
        fields: &["team"],
        globals: &["team_teams"],
        calls: &[],
        run: RuleRun::Reads(team_is_different_teams),
    },
    // `rm_buffs_tenacity_damage` (`server/rm/buffs.qc`): the damage a
    // player with the Tenacity buff takes. `sv_rust_tenacity`.
    Rule {
        function: "rm_buffs_tenacity_damage",
        cvar: "sv_rust_tenacity",
        parms: &[1, 1, 1, 1],
        returns: 1,
        fields: &["effective_buffs"],
        globals: &["g_buffs_tenacity_takedamage", "g_buffs_tenacity_takedamage_aoe", "g_buffs_tenacity_takedamage_self"],
        calls: &[],
        run: RuleRun::Reads(rm_buffs_tenacity_damage),
    },
    // `player_regen` (`server/player.qc`): each frame, a player's health
    // and armour drift with the plugins' modifiers, and a player rotted
    // below 1 health dies (`event_damage` with `DEATH_ROT`). Its drift is
    // the Rust `player_calc_rot_regen`'s. `sv_rust_player_regen`.
    Rule {
        function: "player_regen",
        cvar: "sv_rust_player_regen",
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
        run: RuleRun::Acts(player_regen),
    },
    // `damage` (`server/damage.qc`): every hit's way in. The Medic buff,
    // god mode, the always lethal death types, independent players,
    // friendly fire and the damage mirrored back, self damage, the
    // plugins' modifiers, head shots, the hit sounds and counts, the
    // push, the stealth lost, then the target's `event_damage`.
    // `sv_rust_damage`.
    Rule {
        function: "damage",
        cvar: "sv_rust_damage",
        parms: &[1, 1, 1, 1, 1, 3, 3],
        returns: 1,
        fields: &[
            "flags",
            "killcount",
            "existsonlyfor",
            "classname",
            "armorvalue",
            "spawnshieldtime",
            "health",
            "clipgroup",
            "team",
            "saboteur",
            "deadflag",
            "dmg_team",
            "takedamage",
            "origin",
            "mins",
            "maxs",
            "view_ofs",
            "buttonchat",
            "typehitsound",
            "hitsound",
            "items",
            "teamkill_complain",
            "teamkill_soundtime",
            "teamkill_soundsource",
            "damageforcescale",
            "velocity",
            "buff_stealth_time",
            "hg_stealth",
            "hg_stealthalpha",
            "hg_stealth_saved",
            "hg_stealthtime",
            "event_damage",
            "lastdamage",
        ],
        globals: &[
            "self",
            "time",
            "rm_active",
            "g_campaign",
            "map_finished",
            "team_teams",
            "g_teamdamage_threshold",
            "g_mirrordamage",
            "g_mirrorforce",
            "g_friendlyfire",
            "g_friendlyfire_force",
            "g_balance_selfdamagepercent",
            "plugin_chain_damage_mod",
            "plugin_chain_damage_mod_force",
            "plugin_chain_damage_mod_mirror",
            "plugin_chain_damage_mod_force_mirror",
            "bullet_from",
            "bullet_to",
            "damage_headshotbonus",
            "damage_goodhits",
            "damage_gooddamage",
            "damage_yoda",
            "damage_headshot",
        ],
        calls: &[
            "rm_buffs_medic_damage",
            "team_is_different_teams",
            "plugin_team_ignored_for",
            "plugin_chain_damage_mods_set",
            "trace_hits_box",
            "physics_is_flying",
            "projectile_update",
            "rm_damage_indicator",
            "plugin_chain_damage_force_done",
            "plugin_chain_MirrorDamageHandle",
            "damage",
        ],
        run: RuleRun::Acts(damage),
    },
];

/// A float argument's slots.
fn arg(x: f32) -> [u32; 3] {
    [x.to_bits(), 0, 0]
}

/// An entity argument's slots.
fn ent(e: u32) -> [u32; 3] {
    [e, 0, 0]
}

/// A vector argument's slots.
fn vec3(v: [f32; 3]) -> [u32; 3] {
    v.map(f32::to_bits)
}

/// `void(entity targ, entity inflictor, entity attacker, float _damage,
/// float deathtype, vector hitloc, vector force)`. Statement for
/// statement the QuakeC's: every field and global read where it reads
/// it, `self` too, which the functions called may change. Gives way to
/// the QuakeC in a campaign (god mode's cheat counting).
fn damage(env: &mut RuleEnv, a: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    use rexuiz_game::damage::*;
    // Fields.
    const FLAGS: usize = 0;
    const KILLCOUNT: usize = 1;
    const EXISTSONLYFOR: usize = 2;
    const CLASSNAME: usize = 3;
    const ARMORVALUE: usize = 4;
    const SPAWNSHIELDTIME: usize = 5;
    const HEALTH: usize = 6;
    const CLIPGROUP: usize = 7;
    const TEAM: usize = 8;
    const SABOTEUR: usize = 9;
    const DEADFLAG: usize = 10;
    const DMG_TEAM: usize = 11;
    const TAKEDAMAGE: usize = 12;
    const ORIGIN: usize = 13;
    const MINS: usize = 14;
    const MAXS: usize = 15;
    const VIEW_OFS: usize = 16;
    const BUTTON_CHAT: usize = 17;
    const TYPEHITSOUND: usize = 18;
    const HITSOUND: usize = 19;
    const ITEMS: usize = 20;
    const TEAMKILL_COMPLAIN: usize = 21;
    const TEAMKILL_SOUNDTIME: usize = 22;
    const TEAMKILL_SOUNDSOURCE: usize = 23;
    const DAMAGEFORCESCALE: usize = 24;
    const VELOCITY: usize = 25;
    const BUFF_STEALTH_TIME: usize = 26;
    const HG_STEALTH: usize = 27;
    const HG_STEALTHALPHA: usize = 28;
    const HG_STEALTH_SAVED: usize = 29;
    const HG_STEALTHTIME: usize = 30;
    const EVENT_DAMAGE: usize = 31;
    const LASTDAMAGE: usize = 32;
    // Globals.
    const SELF: usize = 0;
    const TIME: usize = 1;
    const RM_ACTIVE: usize = 2;
    const G_CAMPAIGN: usize = 3;
    const MAP_FINISHED: usize = 4;
    const TEAM_TEAMS: usize = 5;
    const TEAMDAMAGE_THRESHOLD: usize = 6;
    const MIRRORDAMAGE: usize = 7;
    const MIRRORFORCE: usize = 8;
    const FRIENDLYFIRE: usize = 9;
    const FRIENDLYFIRE_FORCE: usize = 10;
    const SELFDAMAGEPERCENT: usize = 11;
    const DAMAGE_MOD: usize = 12;
    const DAMAGE_MOD_FORCE: usize = 13;
    const DAMAGE_MOD_MIRROR: usize = 14;
    const DAMAGE_MOD_FORCE_MIRROR: usize = 15;
    const BULLET_FROM: usize = 16;
    const BULLET_TO: usize = 17;
    const HEADSHOTBONUS: usize = 18;
    const GOODHITS: usize = 19;
    const GOODDAMAGE: usize = 20;
    const YODA: usize = 21;
    const HEADSHOT: usize = 22;
    // Functions.
    const MEDIC: usize = 0;
    const DIFFERENT_TEAMS: usize = 1;
    const TEAM_IGNORED_FOR: usize = 2;
    const DAMAGE_MODS_SET: usize = 3;
    const TRACE_HITS_BOX: usize = 4;
    const IS_FLYING: usize = 5;
    const PROJECTILE_UPDATE: usize = 6;
    const DAMAGE_INDICATOR: usize = 7;
    const FORCE_DONE: usize = 8;
    const MIRROR_HANDLE: usize = 9;
    const DAMAGE: usize = 10;

    if env.global_true(G_CAMPAIGN) {
        return Ok(None);
    }
    let f = |v: [u32; 3]| f32::from_bits(v[0]);
    let (targ, inflictor, attacker) = (a[0][0], a[1][0], a[2][0]);
    let (mut damage, mut deathtype) = (f(a[3]), f(a[4]));
    let hitloc = a[5].map(f32::from_bits);
    let mut force = a[6].map(f32::from_bits);
    // A function without a result leaves `OFS_RETURN` as `DONE` does
    // (global 0 in its three slots), at each `return`.
    let done = |env: &RuleEnv| -> anyhow::Result<Option<[u32; 3]>> { Ok(Some([env.vm.globals[0]; 3])) };
    let is_true = |r: [u32; 3]| crate::vm::Vm::truth(r[0]);
    let (mut mirrordamage, mut mirrorforce) = (0.0f32, 0.0f32);
    if env.global_true(RM_ACTIVE) {
        damage = f(env.call(MEDIC, &[ent(targ), ent(attacker), ent(inflictor), arg(damage), arg(deathtype), vec3(hitloc), vec3(force)])?);
        if damage < 0.0 {
            return done(env);
        }
    }
    if bitand(env.field_float(targ, FLAGS)?, FLAG_GODMODE) != 0.0 && deathtype != DEATH_HURTTRIGGER && deathtype != DEATH_TEAMCHANGE {
        damage = 0.0;
    }
    if env.global_true(MAP_FINISHED) || env.field_float(targ, KILLCOUNT)? == -666.0 {
        return done(env);
    }
    let only_for = env.field(targ, EXISTSONLYFOR)?;
    if only_for != 0 {
        let inflictor_for = env.field(inflictor, EXISTSONLYFOR)?;
        if inflictor_for != 0 && only_for != inflictor_for {
            return done(env);
        }
    }
    let oldself = env.global(SELF);
    env.set_global(SELF, targ);
    let targ_player = env.field_is(targ, CLASSNAME, b"player")?;
    if bitand(deathtype, HITTYPE_NOTEAMDAMAGE) != 0.0 && targ_player && !is_true(env.call(DIFFERENT_TEAMS, &[ent(targ), ent(attacker)])?) {
        env.set_global(SELF, oldself);
        return done(env);
    }
    if deathtype == DEATH_KILL || deathtype == DEATH_TEAMCHANGE || deathtype == DEATH_AUTOTEAMCHANGE {
        // Always lethal: the victim made ready to die.
        env.set_field_float(targ, ARMORVALUE, 0.0)?;
        env.set_field_float(targ, SPAWNSHIELDTIME, 0.0)?;
        env.set_field_float(targ, HEALTH, 0.9)?;
        let flags = env.field_float(targ, FLAGS)?;
        env.set_field_float(targ, FLAGS, flags - bitand(flags, FLAG_GODMODE))?;
        damage = 100000.0;
    } else if deathtype == DEATH_MIRRORDAMAGE || deathtype == DEATH_ROT {
        // No processing.
    } else {
        if env.field_is(targ, CLASSNAME, b"player")? {
            let independent = |env: &RuleEnv, e: u32| Ok::<bool, anyhow::Error>(env.field_float(e, CLIPGROUP)? == PLAYER_INDEPENDENT_CLIPGROUP);
            if env.field_is(attacker, CLASSNAME, b"player")? && targ != attacker && (independent(env, attacker)? || independent(env, targ)?) {
                damage = 0.0;
                force = [0.0; 3];
            } else if env.field_float(attacker, TEAM)? == env.field_float(targ, TEAM)?
                && !env.field_true(targ, SABOTEUR)?
                && !is_true(env.call(TEAM_IGNORED_FOR, &[ent(targ)])?)
                && attacker != targ
                && env.global_true(TEAM_TEAMS)
                && env.field_float(targ, DEADFLAG)? == 0.0
            {
                let hit = team_hit(env.field_float(attacker, DMG_TEAM)?, env.global_float(TEAMDAMAGE_THRESHOLD), damage, env.global_float(MIRRORDAMAGE));
                env.set_field_float(attacker, DMG_TEAM, hit.dmg_team)?;
                mirrordamage = hit.mirrored;
                mirrorforce = env.global_float(MIRRORFORCE) * vlen(force);
                damage = env.global_float(FRIENDLYFIRE) * damage;
                force = scale(force, env.global_float(FRIENDLYFIRE_FORCE));
            }
        }
        if targ == attacker {
            damage *= env.global_float(SELFDAMAGEPERCENT);
        }
        for k in [DAMAGE_MOD, DAMAGE_MOD_FORCE, DAMAGE_MOD_MIRROR, DAMAGE_MOD_FORCE_MIRROR] {
            env.set_global_float(k, 1.0);
        }
        env.call(DAMAGE_MODS_SET, &[ent(targ), ent(attacker), arg(deathtype)])?;
        damage *= env.global_float(DAMAGE_MOD);
        force = scale(force, env.global_float(DAMAGE_MOD_FORCE));
        mirrordamage *= env.global_float(DAMAGE_MOD_MIRROR);
        mirrorforce *= env.global_float(DAMAGE_MOD_FORCE_MIRROR);
        // The hit counted.
        if attacker != 0 && env.field_float(targ, DEADFLAG)? == 0.0 && env.field_float(targ, TAKEDAMAGE)? == DAMAGE_AIM && targ != attacker {
            if env.field_is(targ, CLASSNAME, b"player")? {
                let (low, high) = head_box(env.field_vec(targ, ORIGIN)?, env.field_vec(targ, MINS)?, env.field_vec(targ, MAXS)?, env.field_vec(targ, VIEW_OFS)?);
                let line = [vec3(env.global_vec(BULLET_FROM)), vec3(env.global_vec(BULLET_TO)), vec3(low), vec3(high)];
                if is_true(env.call(TRACE_HITS_BOX, &line)?) {
                    deathtype = bitor(deathtype, HITTYPE_HEADSHOT);
                }
            }
            if bitand(deathtype, HITTYPE_HEADSHOT) != 0.0 {
                damage *= 1.0 + env.global_float(HEADSHOTBONUS);
            }
            if env.field_is(targ, CLASSNAME, b"player")? {
                let foe = is_true(env.call(DIFFERENT_TEAMS, &[ent(targ), ent(attacker)])?)
                    || env.field_true(targ, SABOTEUR)?
                    || is_true(env.call(TEAM_IGNORED_FOR, &[ent(targ)])?);
                if foe {
                    if damage > 0.0 {
                        let sound = if env.field_true(targ, BUTTON_CHAT)? { TYPEHITSOUND } else { HITSOUND };
                        let n = env.field_float(attacker, sound)?;
                        env.set_field_float(attacker, sound, n + 1.0)?;
                        let n = env.global_float(GOODHITS);
                        env.set_global_float(GOODHITS, n + 1.0);
                        let n = env.global_float(GOODDAMAGE);
                        env.set_global_float(GOODDAMAGE, n + damage);
                        // `!DEATH_ISSPECIAL(deathtype)`.
                        if !(deathtype >= DEATH_SPECIAL_START) {
                            if is_true(env.call(IS_FLYING, &[ent(targ)])?) {
                                // `max(1, damage_yoda)`.
                                let yoda = rexuiz_game::quakec::max(&[1.0, env.global_float(YODA)]);
                                env.set_global_float(YODA, yoda);
                            }
                            if bitand(env.field_float(targ, ITEMS)?, IT_INVISIBILITY) != 0.0 {
                                env.set_global_float(YODA, 2.0);
                            }
                            if bitand(deathtype, HITTYPE_HEADSHOT) != 0.0 {
                                env.set_global_float(HEADSHOT, 1.0);
                            }
                        }
                    }
                } else {
                    if deathtype != DEATH_FIRE {
                        let n = env.field_float(attacker, TYPEHITSOUND)?;
                        env.set_field_float(attacker, TYPEHITSOUND, n + 1.0)?;
                    }
                    let now = env.global_float(TIME);
                    if mirrordamage > 0.0 && now > env.field_float(attacker, TEAMKILL_COMPLAIN)? {
                        env.set_field_float(attacker, TEAMKILL_COMPLAIN, now + 5.0)?;
                        env.set_field_float(attacker, TEAMKILL_SOUNDTIME, now + 0.4)?;
                        env.set_field(attacker, TEAMKILL_SOUNDSOURCE, targ)?;
                    }
                }
            }
        }
    }
    // The push.
    let me = env.global(SELF);
    if env.field_true(me, DAMAGEFORCESCALE)? && vlen(force) != 0.0 {
        let push = scale(force, env.field_float(me, DAMAGEFORCESCALE)?);
        let velocity = add(env.field_vec(me, VELOCITY)?, push);
        env.set_field_vec(me, VELOCITY, velocity)?;
        if bitand(env.field_float(me, FLAGS)?, FLAG_PROJECTILE) != 0.0 {
            let flags = env.field_float(me, FLAGS)?;
            env.set_field_float(me, FLAGS, bitand(flags, !FLAG_ONGROUND))?;
            env.call(PROJECTILE_UPDATE, &[ent(env.global(SELF))])?;
        }
    }
    if env.global_true(RM_ACTIVE) {
        if !env.field_is(targ, CLASSNAME, b"player")? {
            env.call(DAMAGE_INDICATOR, &[ent(attacker), vec3(hitloc), arg(damage), arg(0.0), arg(RM_DAMAGE_NOTPLAYER)])?;
        }
        let me = env.global(SELF);
        if damage > 0.0 && deathtype != DEATH_RM_ENDURANCE && (!env.global_true(TEAM_TEAMS) || env.field_float(me, TEAM)? != env.field_float(attacker, TEAM)?) {
            let now = env.global_float(TIME);
            env.set_field_float(me, BUFF_STEALTH_TIME, now)?;
            if env.field_true(me, HG_STEALTH)? && env.field_float(me, HG_STEALTHALPHA)? > 0.2 {
                env.set_field_float(me, HG_STEALTH, 0.0)?;
                env.set_field_float(me, HG_STEALTH_SAVED, 0.0)?;
                // No action delay if forcefully decloaked.
                env.set_field_float(me, HG_STEALTHTIME, 0.0)?;
            }
        }
    }
    let me = env.global(SELF);
    if damage != 0.0 || (env.field_true(me, DAMAGEFORCESCALE)? && vlen(force) != 0.0) {
        let event = env.field(me, EVENT_DAMAGE)?;
        if event != 0 {
            env.call_function(event as usize, &[ent(inflictor), ent(attacker), arg(damage), arg(deathtype), vec3(hitloc), vec3(force)])?;
            let (me, now) = (env.global(SELF), env.global_float(TIME));
            env.set_field_float(me, LASTDAMAGE, now)?;
        }
    }
    env.set_global(SELF, oldself);
    env.call(FORCE_DONE, &[ent(targ), ent(attacker), arg(damage), vec3(force)])?;
    // The damage mirrored back, if any.
    if mirrordamage > 0.0 || mirrorforce > 0.0 {
        let eye = add(env.field_vec(attacker, ORIGIN)?, env.field_vec(attacker, VIEW_OFS)?);
        let away = rexuiz_assets::math::normalize([eye[0] - hitloc[0], eye[1] - hitloc[1], eye[2] - hitloc[2]]);
        force = scale(away, mirrorforce);
        if !is_true(env.call(MIRROR_HANDLE, &[ent(attacker), ent(inflictor), arg(mirrordamage), vec3(force)])?) {
            let origin = env.field_vec(attacker, ORIGIN)?;
            env.call(DAMAGE, &[ent(attacker), ent(inflictor), ent(attacker), arg(mirrordamage), arg(DEATH_MIRRORDAMAGE), vec3(origin), vec3(force)])?;
        }
    }
    done(env)
}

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

/// A float result's slots.
fn float(x: f32) -> Option<[u32; 3]> {
    Some([x.to_bits(), 0, 0])
}

/// `float(entity a, entity b)`.
fn team_is_different_teams(ctx: &RuleCtx, a: &[[u32; 3]]) -> Option<[u32; 3]> {
    let (x, y) = (a[0][0], a[1][0]);
    let foes = different_teams(ctx.global_true(0), x, ctx.field_float(x, 0)?, y, ctx.field_float(y, 0)?);
    float(if foes { 1.0 } else { 0.0 })
}

/// `float(entity targ, entity attacker, float damage, float deathtype)`.
fn rm_buffs_tenacity_damage(ctx: &RuleCtx, a: &[[u32; 3]]) -> Option<[u32; 3]> {
    let (target, attacker) = (a[0][0], a[1][0]);
    let f = |k: usize| f32::from_bits(a[k][0]);
    let t = Tenacity { direct: ctx.global_float(0), area: ctx.global_float(1), own: ctx.global_float(2) };
    float(tenacity_damage(ctx.field_float(target, 0)?, target == attacker, f(2), f(3), t))
}

/// `float(float current, float regenstable, float regenfactor, float
/// regenlinear, float regenframetime, float rotstable, float rotfactor,
/// float rotlinear, float rotframetime, float limit)`.
fn player_calc_rot_regen(_: &RuleCtx, a: &[[u32; 3]]) -> Option<[u32; 3]> {
    let f = |k: usize| f32::from_bits(a[k][0]);
    let regen = Drift { stable: f(1), factor: f(2), linear: f(3), seconds: f(4) };
    let rot = Drift { stable: f(5), factor: f(6), linear: f(7), seconds: f(8) };
    float(rot_regen(f(0), regen, rot, f(9)))
}

/// Each rule's mode from the settings.
pub fn set_modes(vm: &mut Vm, cvars: &Cvars) {
    let mode = match cvars.number("sv_rust_rules") as i32 {
        0 => RuleMode::QuakeC,
        2 => RuleMode::Compare,
        _ => RuleMode::Rust,
    };
    for state in &mut vm.rules {
        state.mode = if cvars.number(state.rule.cvar) == 0.0 { RuleMode::QuakeC } else { mode };
    }
}

/// The `rust_rules` listing: each rule, its mode and counts since the
/// map started, then those the program left to QuakeC.
pub fn listing(vm: &Vm) -> String {
    let mut text = String::new();
    for s in &vm.rules {
        let acts = matches!(s.rule.run, RuleRun::Acts(_));
        let mode = match s.mode {
            RuleMode::QuakeC => "QuakeC",
            RuleMode::Rust => "Rust",
            RuleMode::Compare if acts => "QuakeC (acts: checked in lockstep tests, not compared)",
            RuleMode::Compare => "compare",
        };
        text += &format!(
            "{} ({} {}): {mode}, {} calls, {} by Rust, {} differences, {} without a Rust result\n",
            s.rule.function,
            s.rule.cvar,
            if s.mode == RuleMode::QuakeC { 0 } else { 1 },
            s.calls,
            s.rust,
            s.mismatches,
            s.invalid
        );
    }
    for rule in RULES.iter().filter(|r| !vm.rules.iter().any(|s| s.rule.function == r.function)) {
        text += &format!("{}: QuakeC, not in this progs.dat or with other parameters\n", rule.function);
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_rule_has_its_cvar() {
        let known = |name: &str| crate::engine_cvars::ENGINE_CVARS.iter().any(|c| c.0 == name);
        assert!(known("sv_rust_rules"));
        for rule in RULES {
            assert!(known(rule.cvar), "{} has no cvar {}", rule.function, rule.cvar);
        }
    }

    /// Rexuiz's own `progs.dat`, its rules installed.
    fn rexuiz_vm() -> Vm {
        let home = std::env::var("HOME").unwrap();
        let mut vfs = rexuiz_assets::vfs::Vfs::new();
        vfs.mount_game_dir(std::path::Path::new(&format!("{home}/Rexuiz/data"))).unwrap();
        let progs = crate::progs::Progs::parse(&vfs.read("progs.dat").expect("progs.dat")).unwrap();
        let mut vm = Vm::new(progs, crate::offsets::ENGINE_FIELDS, crate::offsets::ENGINE_GLOBALS, 4);
        assert!(vm.install_rules(RULES).is_empty(), "every rule fits this progs.dat");
        vm
    }

    /// Rule `name` against its QuakeC, the arguments `args` (floats or
    /// entity numbers, one slot each) set as the callers set them: the
    /// same bits.
    fn same_as_quakec(vm: &mut Vm, name: &str, args: &[u32]) {
        let i = vm.rules.iter().position(|r| r.rule.function == name).unwrap();
        let f = vm.rules[i].function;
        for (k, &a) in args.iter().enumerate() {
            let at = if k < 8 { OFS_PARM0 + k * 3 } else { vm.progs.global(&format!("EXTPARM#{}", k - 8)).unwrap().ofs as usize };
            vm.globals[at] = a;
        }
        let rust = vm.rule_result(i).expect("a Rust result")[0];
        vm.execute(f, &mut NoBuiltins).unwrap();
        assert_eq!(rust, vm.globals[OFS_RETURN], "{name}{args:?}: Rust {}, QuakeC {}", f32::from_bits(rust), vm.float(OFS_RETURN));
    }

    #[test]
    #[ignore = "needs the Rexuiz data in ~/Rexuiz/data"]
    fn rot_regen_gives_the_quakec_results() {
        let mut vm = rexuiz_vm();
        let values = [-5.0, 0.0, 0.1, 1.0, 24.9, 25.0, 74.8, 99.76, 99.8, 100.0, 100.2, 100.25, 120.0, 150.0, 199.9, 250.0, 1000.0];
        let rates = [(0.0, 0.0), (0.1, 0.0), (0.005, 0.0), (0.1, 1.0), (0.0, 4.5), (2.0, 0.0)];
        let times = [0.0, 0.0078125, 0.0333, 0.05, 1.0];
        let mut tried = 0;
        for &current in &values {
            for &(factor, linear) in &rates {
                for &t in &times {
                    for &(regen_t, rot_t) in &[(t, t), (t, 0.0), (0.0, t)] {
                        let args: [f32; 10] = [current, 100.0, factor, linear, regen_t, 100.0 + linear * 10.0, factor, linear, rot_t, 200.0];
                        same_as_quakec(&mut vm, "player_calc_rot_regen", &args.map(f32::to_bits));
                        tried += 1;
                    }
                }
            }
        }
        assert_eq!(tried, 1530);
    }

    #[test]
    #[ignore = "needs the Rexuiz data in ~/Rexuiz/data"]
    fn damage_rules_give_the_quakec_results() {
        let mut vm = rexuiz_vm();
        let field = |vm: &Vm, name: &str| vm.progs.field(name).unwrap().ofs;
        let global = |vm: &Vm, name: &str| vm.progs.global(name).unwrap().ofs as usize;
        let (team, buffs) = (field(&vm, "team"), field(&vm, "effective_buffs"));
        // Entities 1 to 3: teams 5, 5, 14.
        for (e, t) in [(1, 5.0), (2, 5.0), (3, 14.0)] {
            vm.set_field_float(e, team, t);
        }
        for teams in [0.0, 1.0, -0.0] {
            let at = global(&vm, "team_teams");
            vm.globals[at] = f32::to_bits(teams);
            for a in 1..4u32 {
                for b in 1..4u32 {
                    same_as_quakec(&mut vm, "team_is_different_teams", &[a, b]);
                }
            }
        }
        for (name, value) in [("g_buffs_tenacity_takedamage", 0.6), ("g_buffs_tenacity_takedamage_aoe", 0.35), ("g_buffs_tenacity_takedamage_self", 0.8)] {
            let at = global(&vm, name);
            vm.globals[at] = f32::to_bits(value);
        }
        let deathtypes = [0.0, 3.0, 3.0 + 512.0, 99.0, 100.0, 105.0, 113.0, 114.0, 105.0 + 256.0, 9999.0, 10000.0, 10021.0, 10022.0, 10023.0, 10021.0 + 512.0];
        for b in [0.0, 128.0, 127.0, 128.0 + 1.0 + 4096.0, 32767.0] {
            vm.set_field_float(1, buffs, b);
            for attacker in [1u32, 2] {
                for &dt in &deathtypes {
                    for damage in [0.0f32, 1.0, 37.5, 100.0] {
                        same_as_quakec(&mut vm, "rm_buffs_tenacity_damage", &[1, attacker, damage.to_bits(), f32::to_bits(dt)]);
                    }
                }
            }
        }
    }

    /// `min` and `max` (#94, #95), all the function calls.
    struct NoBuiltins;
    impl crate::vm::Builtins for NoBuiltins {
        fn call(&mut self, vm: &mut Vm, number: u32) -> anyhow::Result<()> {
            let (a, b) = (vm.parm_float(0), vm.parm_float(1));
            match number {
                94 => vm.set_return_float(if a < b { a } else { b }),
                95 => vm.set_return_float(if a > b { a } else { b }),
                n => anyhow::bail!("built-in #{n}"),
            }
            Ok(())
        }
    }
}
