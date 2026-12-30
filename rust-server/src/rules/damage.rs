//! Damage: who may hurt whom (`server/team.qc`), every hit's way in and
//! splash damage (`server/damage.qc`), the players' and corpses' damage
//! (`server/player.qc`); their arithmetic in [`rexuiz_game::damage`].

use super::{arg, ent, float, qdiv, vec3};
use crate::vm::{Rule, RuleCtx, RuleEnv, RuleRun};
use rexuiz_game::damage::different_teams;
use rexuiz_game::quakec::{add, bitand, scale};

/// `team_is_different_teams` (`server/team.qc`): whether two entities
/// are foes, asked on every hit, kill and pickup. `sv_rust_teams`.
pub(super) const TEAM_IS_DIFFERENT_TEAMS: Rule = Rule {
    function: "team_is_different_teams",
    cvar: "sv_rust_teams",
    code: 0xe27f1ec50243b78b,
    parms: &[1, 1],
    returns: 1,
    fields: &["team"],
    globals: &["team_teams"],
    calls: &[],
    strings: &[],
    run: RuleRun::Reads(team_is_different_teams),
};

/// `float(entity a, entity b)`.
fn team_is_different_teams(ctx: &RuleCtx, a: &[[u32; 3]]) -> Option<[u32; 3]> {
    let (x, y) = (a[0][0], a[1][0]);
    let foes = different_teams(ctx.global_true(0), x, ctx.field_float(x, 0)?, y, ctx.field_float(y, 0)?);
    float(if foes { 1.0 } else { 0.0 })
}

/// `damage` (`server/damage.qc`): every hit's way in. The Medic buff,
/// god mode, the always lethal death types, independent players,
/// friendly fire and the damage mirrored back, self damage, the
/// plugins' modifiers, head shots, the hit sounds and counts, the
/// push, the stealth lost, then the target's `event_damage`.
/// `sv_rust_damage`.
pub(super) const DAMAGE: Rule = Rule {
    function: "damage",
    cvar: "sv_rust_damage",
    code: 0x87c9504cb6069038,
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
    strings: &[],
    run: RuleRun::Acts(damage),
};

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

/// `player_damage` (`server/player.qc`): the players' `event_damage`.
/// The plugins' handling, RocketMinsta's plasma lock, buffs and cloak,
/// the armour's share, the pain (sounds, animation, bots' aim thrown
/// off), the kick of the view, who pushed whom, and death: obituary,
/// weapon thrown, corpse, respawn time. `sv_rust_player_damage`.
pub(super) const PLAYER_DAMAGE: Rule = Rule {
    function: "player_damage",
    cvar: "sv_rust_player_damage",
    code: 0xb33c00898663b7c7,
    parms: &[1, 1, 1, 1, 3, 3],
    returns: 1,
    fields: &[
        "hg_plasmalock",
        "hg_stealth",
        "hg_stealth_protectionexpiretime",
        "hg_shield",
        "effective_buffs",
        "team",
        "health",
        "armorvalue",
        "spawnshieldtime",
        "pauseregen_finished",
        "pain_finished",
        "classname",
        "anim_pain1",
        "anim_pain2",
        "playersound_pain100",
        "playersound_pain75",
        "playersound_pain50",
        "playersound_pain25",
        "v_angle",
        "punchangle",
        "angles",
        "dmg_inflictor",
        "dmg_save",
        "dmg_take",
        "absmin",
        "absmax",
        "netname",
        "pusher",
        "pushltime",
        "weapon",
        "playersound_drown",
        "playersound_death",
        "killindicator",
        "origin",
        "switchweapon",
        "avelocity",
        "solid",
        "flags",
        "deadflag",
        "death_time",
        "respawn_countdown",
        "anim_die1",
        "anim_die2",
        "body",
        "dead_frame",
        "anim_dead1",
        "anim_dead2",
        "stand_maxs",
        "crouch_maxs",
        "crouch",
        "stand_mins",
        "crouch_mins",
        "event_damage",
        "think",
        "fade_time",
        "nextthink",
    ],
    globals: &[
        "self",
        "time",
        "rm_active",
        "plugin_chain_player_damage_mod",
        "g_nadgets_cloak_damagereduction_factor",
        "g_balance_armor_blockpercent",
        "team_teams",
        "damage_headshot",
        "g_spawnfrags",
        "g_balance_pause_health_regen",
        "g_balance_laser_primary_damage",
        "g_balance_selfdamagepercent",
        "skill",
        "g_player_damage_punchangle",
        "v_forward",
        "v_right",
        "g_maxpushtime",
        "g_player_death_sound",
        "sv_sound_frag",
        "g_respawn_mapsettings",
        "g_respawn_mapsettings_delay",
        "g_respawn_mapsettings_waves",
        "g_respawn_delay",
        "g_respawn_waves",
        "g_player_corpse_fade_time",
    ],
    calls: &[
        "plugin_chain_player_damage_handle",
        "rm_buffs_arc_damage",
        "rm_buffs_ignite_damage",
        "rm_buffs_tenacity_damage",
        "team_is_different_teams",
        "nadget_Shield_Adept_ExtendRenew",
        "violence_gib_splash_at",
        "plugin_chain_ArmorBlockPercentMod",
        "vm_sound",
        "rm_damage_indicator",
        "rm_damage_received_indicator",
        "rm_buffs_vampire_damage",
        "rm_buffs_wrath_damage",
        "rm_buffs_endurance_damage",
        "rm_buffs_conduit_damage",
        "random",
        "player_body_animation_set",
        "player_sound",
        "sound_random_by_str",
        "makevectors",
        "setorigin",
        "print",
        "player_dmg_inflictor_fix",
        "plugin_player_death_handle",
        "rm_buffs_reaper_frag",
        "debris_throw",
        "pointparticles",
        "particleeffectnum",
        "entity_drop_entities",
        "plugin_chain_player_death_weapon_throw_handle",
        "weapon_throw",
        "randomvec",
        "player_obituary",
        "clienttype",
        "sound_play2",
        "player_clear",
        "physics_set_view_offsets",
        "physics_set_sizes",
        "player_corpse_damage",
        "player_corpse_think",
        "client_kill_now_team_change",
    ],
    strings: &["misc/armorimpact.wav", "misc/bodyimpact2.wav", "misc/bodyimpact1.wav", "player_damage:", " have wrong dmg_inflictor\n", "rocket_explode"],
    run: RuleRun::Acts(player_damage),
};

/// `void(entity inflictor, entity attacker, float _damage, float
/// deathtype, vector hitloc, vector force)`, on `self`, statement for
/// statement: every field and global read where the QuakeC reads it,
/// `self` too, which the functions called may change; the builtins
/// (`random`, `vm_sound`…) called in the same order, so the games' random
/// numbers stay the same.
fn player_damage(env: &mut RuleEnv, a: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    use rexuiz_game::damage::*;
    use rexuiz_game::quakec::{bound, dot, max, min};
    // Fields.
    const HG_PLASMALOCK: usize = 0;
    const HG_STEALTH: usize = 1;
    const HG_STEALTH_PROTECTIONEXPIRETIME: usize = 2;
    const HG_SHIELD: usize = 3;
    const EFFECTIVE_BUFFS: usize = 4;
    const TEAM: usize = 5;
    const HEALTH: usize = 6;
    const ARMORVALUE: usize = 7;
    const SPAWNSHIELDTIME: usize = 8;
    const PAUSEREGEN_FINISHED: usize = 9;
    const PAIN_FINISHED: usize = 10;
    const CLASSNAME: usize = 11;
    const ANIM_PAIN1: usize = 12;
    const ANIM_PAIN2: usize = 13;
    const PLAYERSOUND_PAIN100: usize = 14;
    const PLAYERSOUND_PAIN75: usize = 15;
    const PLAYERSOUND_PAIN50: usize = 16;
    const PLAYERSOUND_PAIN25: usize = 17;
    const V_ANGLE: usize = 18;
    const PUNCHANGLE: usize = 19;
    const ANGLES: usize = 20;
    const DMG_INFLICTOR: usize = 21;
    const DMG_SAVE: usize = 22;
    const DMG_TAKE: usize = 23;
    const ABSMIN: usize = 24;
    const ABSMAX: usize = 25;
    const NETNAME: usize = 26;
    const PUSHER: usize = 27;
    const PUSHLTIME: usize = 28;
    const WEAPON: usize = 29;
    const PLAYERSOUND_DROWN: usize = 30;
    const PLAYERSOUND_DEATH: usize = 31;
    const KILLINDICATOR: usize = 32;
    const ORIGIN: usize = 33;
    const SWITCHWEAPON: usize = 34;
    const AVELOCITY: usize = 35;
    const SOLID: usize = 36;
    const FLAGS: usize = 37;
    const DEADFLAG: usize = 38;
    const DEATH_TIME: usize = 39;
    const RESPAWN_COUNTDOWN: usize = 40;
    const ANIM_DIE1: usize = 41;
    const ANIM_DIE2: usize = 42;
    const BODY: usize = 43;
    const DEAD_FRAME: usize = 44;
    const ANIM_DEAD1: usize = 45;
    const ANIM_DEAD2: usize = 46;
    const STAND_MAXS: usize = 47;
    const CROUCH_MAXS: usize = 48;
    const CROUCH: usize = 49;
    const STAND_MINS: usize = 50;
    const CROUCH_MINS: usize = 51;
    const EVENT_DAMAGE: usize = 52;
    const THINK: usize = 53;
    const FADE_TIME: usize = 54;
    const NEXTTHINK: usize = 55;
    // Globals.
    const G_SELF: usize = 0;
    const G_TIME: usize = 1;
    const G_RM_ACTIVE: usize = 2;
    const G_PLUGIN_CHAIN_PLAYER_DAMAGE_MOD: usize = 3;
    const G_G_NADGETS_CLOAK_DAMAGEREDUCTION_FACTOR: usize = 4;
    const G_G_BALANCE_ARMOR_BLOCKPERCENT: usize = 5;
    const G_TEAM_TEAMS: usize = 6;
    const G_DAMAGE_HEADSHOT: usize = 7;
    const G_G_SPAWNFRAGS: usize = 8;
    const G_G_BALANCE_PAUSE_HEALTH_REGEN: usize = 9;
    const G_G_BALANCE_LASER_PRIMARY_DAMAGE: usize = 10;
    const G_G_BALANCE_SELFDAMAGEPERCENT: usize = 11;
    const G_SKILL: usize = 12;
    const G_G_PLAYER_DAMAGE_PUNCHANGLE: usize = 13;
    const G_V_FORWARD: usize = 14;
    const G_V_RIGHT: usize = 15;
    const G_G_MAXPUSHTIME: usize = 16;
    const G_G_PLAYER_DEATH_SOUND: usize = 17;
    const G_SV_SOUND_FRAG: usize = 18;
    const G_G_RESPAWN_MAPSETTINGS: usize = 19;
    const G_G_RESPAWN_MAPSETTINGS_DELAY: usize = 20;
    const G_G_RESPAWN_MAPSETTINGS_WAVES: usize = 21;
    const G_G_RESPAWN_DELAY: usize = 22;
    const G_G_RESPAWN_WAVES: usize = 23;
    const G_G_PLAYER_CORPSE_FADE_TIME: usize = 24;
    // Strings.
    const S_ARMORIMPACT: usize = 0;
    const S_BODYIMPACT2: usize = 1;
    const S_BODYIMPACT1: usize = 2;
    const S_PRINT_HEAD: usize = 3;
    const S_PRINT_TAIL: usize = 4;
    const S_ROCKET_EXPLODE: usize = 5;
    // Functions.
    const F_PLUGIN_CHAIN_PLAYER_DAMAGE_HANDLE: usize = 0;
    const F_RM_BUFFS_ARC_DAMAGE: usize = 1;
    const F_RM_BUFFS_IGNITE_DAMAGE: usize = 2;
    const F_RM_BUFFS_TENACITY_DAMAGE: usize = 3;
    const F_TEAM_IS_DIFFERENT_TEAMS: usize = 4;
    const F_NADGET_SHIELD_ADEPT_EXTENDRENEW: usize = 5;
    const F_VIOLENCE_GIB_SPLASH_AT: usize = 6;
    const F_PLUGIN_CHAIN_ARMORBLOCKPERCENTMOD: usize = 7;
    const F_VM_SOUND: usize = 8;
    const F_RM_DAMAGE_INDICATOR: usize = 9;
    const F_RM_DAMAGE_RECEIVED_INDICATOR: usize = 10;
    const F_RM_BUFFS_VAMPIRE_DAMAGE: usize = 11;
    const F_RM_BUFFS_WRATH_DAMAGE: usize = 12;
    const F_RM_BUFFS_ENDURANCE_DAMAGE: usize = 13;
    const F_RM_BUFFS_CONDUIT_DAMAGE: usize = 14;
    const F_RANDOM: usize = 15;
    const F_PLAYER_BODY_ANIMATION_SET: usize = 16;
    const F_PLAYER_SOUND: usize = 17;
    const F_SOUND_RANDOM_BY_STR: usize = 18;
    const F_MAKEVECTORS: usize = 19;
    const F_SETORIGIN: usize = 20;
    const F_PRINT: usize = 21;
    const F_PLAYER_DMG_INFLICTOR_FIX: usize = 22;
    const F_PLUGIN_PLAYER_DEATH_HANDLE: usize = 23;
    const F_RM_BUFFS_REAPER_FRAG: usize = 24;
    const F_DEBRIS_THROW: usize = 25;
    const F_POINTPARTICLES: usize = 26;
    const F_PARTICLEEFFECTNUM: usize = 27;
    const F_ENTITY_DROP_ENTITIES: usize = 28;
    const F_PLUGIN_CHAIN_PLAYER_DEATH_WEAPON_THROW_HANDLE: usize = 29;
    const F_WEAPON_THROW: usize = 30;
    const F_RANDOMVEC: usize = 31;
    const F_PLAYER_OBITUARY: usize = 32;
    const F_CLIENTTYPE: usize = 33;
    const F_SOUND_PLAY2: usize = 34;
    const F_PLAYER_CLEAR: usize = 35;
    const F_PHYSICS_SET_VIEW_OFFSETS: usize = 36;
    const F_PHYSICS_SET_SIZES: usize = 37;
    const F_PLAYER_CORPSE_DAMAGE: usize = 38;
    const F_PLAYER_CORPSE_THINK: usize = 39;
    const F_CLIENT_KILL_NOW_TEAM_CHANGE: usize = 40;

    let f = |v: [u32; 3]| f32::from_bits(v[0]);
    let (inflictor, mut attacker) = (a[0][0], a[1][0]);
    let (mut damage, deathtype) = (f(a[2]), f(a[3]));
    let hitloc = a[4].map(f32::from_bits);
    let mut force = a[5].map(f32::from_bits);
    let done = |env: &RuleEnv| -> anyhow::Result<Option<[u32; 3]>> { Ok(Some([env.vm.globals[0]; 3])) };
    let is_true = |r: [u32; 3]| crate::vm::Vm::truth(r[0]);
    let me = |env: &RuleEnv| env.global(G_SELF);
    let now = env.global_float(G_TIME);
    let rm = env.global_true(G_RM_ACTIVE);
    // `vm_sound(self, chan, sample, VOL_BASE, ATTN_NORM)`.
    let sound = |env: &mut RuleEnv, chan: f32, sample: [u32; 3]| -> anyhow::Result<()> {
        env.call(F_VM_SOUND, &[ent(env.global(G_SELF)), arg(chan), sample, arg(VOL_BASE), arg(ATTN_NORM)])?;
        Ok(())
    };

    env.set_global_float(G_PLUGIN_CHAIN_PLAYER_DAMAGE_MOD, 1.0);
    if is_true(env.call(F_PLUGIN_CHAIN_PLAYER_DAMAGE_HANDLE, &[ent(inflictor), ent(attacker), arg(damage), arg(deathtype), vec3(hitloc), vec3(force)])?) {
        return done(env);
    }
    if rm {
        let unlocked = [DEATH_TEAMCHANGE, DEATH_AUTOTEAMCHANGE, DEATH_KILL, DEATH_FALL, DEATH_DROWN, DEATH_ROT, DEATH_HURTTRIGGER];
        if now < env.field_float(me(env), HG_PLASMALOCK)? && !unlocked.contains(&deathtype) {
            damage = 0.0;
            force = [0.0; 3];
        }
        if me(env) != attacker
            && (!(deathtype >= DEATH_SPECIAL_START) || deathtype == DEATH_RM_MEODP)
            && deathtype != DEATH_RM_ARC
            && bitand(deathtype, DEATH_WEAPONMASK) != NADGET_SHIELD
        {
            env.call(F_RM_BUFFS_ARC_DAMAGE, &[ent(me(env)), ent(attacker), arg(damage), arg(deathtype)])?;
        }
        if damage != 0.0 {
            damage = f(env.call(F_RM_BUFFS_IGNITE_DAMAGE, &[ent(me(env)), ent(attacker), ent(inflictor), arg(damage), arg(deathtype)])?);
            damage = f(env.call(F_RM_BUFFS_TENACITY_DAMAGE, &[ent(me(env)), ent(attacker), arg(damage), arg(deathtype)])?);
            if env.field_true(me(env), HG_STEALTH)? && now < env.field_float(me(env), HG_STEALTH_PROTECTIONEXPIRETIME)? {
                damage *= env.global_float(G_G_NADGETS_CLOAK_DAMAGEREDUCTION_FACTOR);
            }
        }
        if damage != 0.0
            && bitand(deathtype, DEATH_WEAPONMASK) == NADGET_SHIELD
            && bitand(deathtype, HITTYPE_SECONDARY) != 0.0
            && env.field_true(attacker, HG_SHIELD)?
            && is_true(env.call(F_TEAM_IS_DIFFERENT_TEAMS, &[ent(me(env)), ent(attacker)])?)
            && bitand(env.field_float(attacker, EFFECTIVE_BUFFS)?, RM_BUFFS_ADEPT) == RM_BUFFS_ADEPT as f32
        {
            env.call(F_NADGET_SHIELD_ADEPT_EXTENDRENEW, &[ent(attacker)])?;
        }
    }
    damage *= env.global_float(G_PLUGIN_CHAIN_PLAYER_DAMAGE_MOD);
    env.call(F_VIOLENCE_GIB_SPLASH_AT, &[vec3(hitloc), vec3(force), arg(2.0), arg(bound(0.0, damage, 200.0) / 16.0), ent(me(env)), ent(attacker)])?;
    let block = damage * f(env.call(F_PLUGIN_CHAIN_ARMORBLOCKPERCENTMOD, &[])?) * env.global_float(G_G_BALANCE_ARMOR_BLOCKPERCENT);
    let save = bound(0.0, block, env.field_float(me(env), ARMORVALUE)?);
    let mut take = bound(0.0, damage - save, damage);
    if save > 10.0 {
        let s = env.string(S_ARMORIMPACT);
        sound(env, CHAN_PROJECTILE, s)?;
    } else if take > 30.0 {
        let s = env.string(S_BODYIMPACT2);
        sound(env, CHAN_PROJECTILE, s)?;
    } else if take > 10.0 {
        let s = env.string(S_BODYIMPACT1);
        sound(env, CHAN_PROJECTILE, s)?;
    }
    for (above, back) in [(50.0, -0.1), (100.0, -0.2)] {
        if take > above {
            env.call(F_VIOLENCE_GIB_SPLASH_AT, &[vec3(hitloc), vec3(scale(force, back)), arg(3.0), arg(1.0), ent(me(env)), ent(attacker)])?;
        }
    }
    if rm {
        if attacker != me(env) {
            let kind = if env.global_true(G_TEAM_TEAMS) && env.field_float(attacker, TEAM)? == env.field_float(me(env), TEAM)? {
                RM_DAMAGE_FRIENDLY_FIRE
            } else if env.global_true(G_DAMAGE_HEADSHOT) {
                RM_DAMAGE_CRITICAL
            } else {
                RM_DAMAGE_DEFAULT
            };
            env.call(F_RM_DAMAGE_INDICATOR, &[ent(attacker), vec3(hitloc), arg(take), arg(save), arg(kind)])?;
        }
        env.call(F_RM_DAMAGE_RECEIVED_INDICATOR, &[ent(me(env)), arg(take), arg(save)])?;
        let cdmg = min(&[env.field_float(me(env), HEALTH)?, take]);
        env.call(F_RM_BUFFS_VAMPIRE_DAMAGE, &[ent(me(env)), ent(attacker), arg(cdmg), arg(deathtype)])?;
        env.call(F_RM_BUFFS_WRATH_DAMAGE, &[ent(me(env)), ent(attacker), arg(cdmg + save), arg(deathtype)])?;
        take = f(env.call(F_RM_BUFFS_ENDURANCE_DAMAGE, &[ent(me(env)), ent(attacker), arg(take), arg(deathtype)])?);
        env.call(F_RM_BUFFS_CONDUIT_DAMAGE, &[ent(me(env)), ent(attacker), arg(take), arg(save), arg(deathtype), arg(0.0)])?;
    }
    if now >= env.field_float(me(env), SPAWNSHIELDTIME)? || env.global_true(G_G_SPAWNFRAGS) {
        let armor = env.field_float(me(env), ARMORVALUE)? - save;
        env.set_field_float(me(env), ARMORVALUE, armor)?;
        let health = env.field_float(me(env), HEALTH)? - take;
        env.set_field_float(me(env), HEALTH, health)?;
        // Regeneration paused.
        let paused = max(&[env.field_float(me(env), PAUSEREGEN_FINISHED)?, now + env.global_float(G_G_BALANCE_PAUSE_HEALTH_REGEN)]);
        env.set_field_float(me(env), PAUSEREGEN_FINISHED, paused)?;
        if now > env.field_float(me(env), PAIN_FINISHED)? {
            env.set_field_float(me(env), PAIN_FINISHED, now + 0.5)?;
            if !env.field_is(me(env), CLASSNAME, b"body")? {
                let anim = if f(env.call(F_RANDOM, &[])?) > 0.5 { ANIM_PAIN1 } else { ANIM_PAIN2 };
                let anim = env.field_ofs(anim);
                env.call(F_PLAYER_BODY_ANIMATION_SET, &[ent(me(env)), [anim, 0, 0], arg(0.0), arg(1.0), arg(1.0), arg(2.0)])?;
            }
            // No pain sounds for laser jumps, unless two more would kill.
            let laser = !(deathtype >= DEATH_SPECIAL_START) && bitand(deathtype, DEATH_WEAPONMASK) == WEAPON_LASER;
            let lethal = 2.0 * env.global_float(G_G_BALANCE_LASER_PRIMARY_DAMAGE) * env.global_float(G_G_BALANCE_SELFDAMAGEPERCENT) + 1.0;
            if !laser || attacker != me(env) || env.field_float(me(env), HEALTH)? < lethal {
                let health = env.field_float(me(env), HEALTH)?;
                let pain = if health > 75.0 {
                    Some(PLAYERSOUND_PAIN100)
                } else if health > 50.0 {
                    Some(PLAYERSOUND_PAIN75)
                } else if health > 25.0 {
                    Some(PLAYERSOUND_PAIN50)
                } else if health > 1.0 {
                    Some(PLAYERSOUND_PAIN25)
                } else {
                    None
                };
                if let Some(k) = pain {
                    let sounds = env.field(me(env), k)?;
                    let sample = env.call(F_SOUND_RANDOM_BY_STR, &[[sounds, 0, 0]])?;
                    env.call(F_PLAYER_SOUND, &[ent(me(env)), arg(CHAN_PAIN), sample, arg(VOL_BASE), arg(ATTN_NORM)])?;
                }
            }
            // The bots' aim thrown off.
            let shake = qdiv(damage * 5.0, bound(0.0, env.global_float(G_SKILL), 100.0) + 1.0);
            for c in 0..2 {
                let angle = env.field_vec(me(env), V_ANGLE)?[c];
                let angle = angle + (f(env.call(F_RANDOM, &[])?) * 2.0 - 1.0) * shake;
                let mut v = env.field_vec(me(env), V_ANGLE)?;
                v[c] = angle;
                env.set_field_vec(me(env), V_ANGLE, v)?;
            }
        }
    }
    let punch = env.global_float(G_G_PLAYER_DAMAGE_PUNCHANGLE);
    if punch != 0.0 && (force[0] != 0.0 || force[1] != 0.0) {
        let yaw = env.field_vec(me(env), ANGLES)?[1];
        env.call(F_MAKEVECTORS, &[vec3(scale([0.0, 1.0, 0.0], yaw))])?;
        let fdir = rexuiz_assets::math::normalize(add(scale([1.0, 0.0, 0.0], force[0]), scale([0.0, 1.0, 0.0], force[1])));
        let mut kick = env.field_vec(me(env), PUNCHANGLE)?;
        kick[0] += dot(fdir, env.global_vec(G_V_FORWARD)) * env.global_float(G_G_PLAYER_DAMAGE_PUNCHANGLE) * damage;
        env.set_field_vec(me(env), PUNCHANGLE, kick)?;
        let mut kick = env.field_vec(me(env), PUNCHANGLE)?;
        kick[1] -= dot(fdir, env.global_vec(G_V_RIGHT)) * env.global_float(G_G_PLAYER_DAMAGE_PUNCHANGLE) * damage;
        env.set_field_vec(me(env), PUNCHANGLE, kick)?;
    }
    if env.field(me(env), DMG_INFLICTOR)? != 0 {
        let v = env.field_float(me(env), DMG_SAVE)? + save;
        env.set_field_float(me(env), DMG_SAVE, v)?;
        let v = env.field_float(me(env), DMG_TAKE)? + damage;
        env.set_field_float(me(env), DMG_TAKE, v)?;
        let shown = env.field(me(env), DMG_INFLICTOR)?;
        if env.field_is(shown, CLASSNAME, b"dmg_inflictor")? {
            let middle = scale(add(env.field_vec(inflictor, ABSMIN)?, env.field_vec(inflictor, ABSMAX)?), 0.5);
            let shown = env.field(me(env), DMG_INFLICTOR)?;
            env.call(F_SETORIGIN, &[ent(shown), vec3(middle)])?;
        } else {
            let (head, tail) = (env.string(S_PRINT_HEAD), env.string(S_PRINT_TAIL));
            let name = env.field(me(env), NETNAME)?;
            env.call(F_PRINT, &[head, [name, 0, 0], tail])?;
            env.call(F_PLAYER_DMG_INFLICTOR_FIX, &[])?;
        }
    }
    // Who pushed whom: self damage keeps the last pusher, as it may be a
    // way out of a lava pit.
    if attacker == me(env) {
    } else if env.field_is(attacker, CLASSNAME, b"player")? {
        env.set_field(me(env), PUSHER, attacker)?;
        env.set_field_float(me(env), PUSHLTIME, now + env.global_float(G_G_MAXPUSHTIME))?;
    } else if now < env.field_float(me(env), PUSHLTIME)? {
        attacker = env.field(me(env), PUSHER)?;
        let until = max(&[env.field_float(me(env), PUSHLTIME)?, now + 0.6]);
        env.set_field_float(me(env), PUSHLTIME, until)?;
    } else {
        env.set_field_float(me(env), PUSHLTIME, 0.0)?;
    }
    if env.field_float(me(env), HEALTH)? < 1.0 && !is_true(env.call(F_PLUGIN_PLAYER_DEATH_HANDLE, &[ent(attacker), ent(inflictor), arg(deathtype)])?) {
        if rm {
            env.call(F_RM_BUFFS_REAPER_FRAG, &[ent(attacker), ent(me(env))])?;
        }
        let mut defer_team_change = false;
        let switchweapon_save = env.field(me(env), WEAPON)?;
        env.call(F_DEBRIS_THROW, &[vec3(force)])?;
        if env.global_true(G_G_PLAYER_DEATH_SOUND) {
            let k = if deathtype == DEATH_DROWN { PLAYERSOUND_DROWN } else { PLAYERSOUND_DEATH };
            let sounds = env.field(me(env), k)?;
            let sample = env.call(F_SOUND_RANDOM_BY_STR, &[[sounds, 0, 0]])?;
            sound(env, CHAN_PAIN, sample)?;
        }
        // The kill indicator goes.
        if env.field(me(env), KILLINDICATOR)? != 0 {
            let indicator = env.field(me(env), KILLINDICATOR)?;
            if env.field_true(indicator, TEAM)? {
                defer_team_change = true;
            }
            if env.field_is(me(env), CLASSNAME, b"body")? && deathtype == DEATH_KILL {
                // For the lemmings fans, a small harmless explosion.
                let name = env.string(S_ROCKET_EXPLODE);
                let effect = env.call(F_PARTICLEEFFECTNUM, &[name])?;
                let origin = env.field_vector(me(env), ORIGIN)?;
                env.call(F_POINTPARTICLES, &[effect, origin, [0; 3], arg(1.0)])?;
            }
        }
        env.call(F_ENTITY_DROP_ENTITIES, &[ent(me(env))])?;
        if !is_true(env.call(F_PLUGIN_CHAIN_PLAYER_DEATH_WEAPON_THROW_HANDLE, &[])?) {
            let v = env.call(F_RANDOMVEC, &[])?.map(f32::from_bits);
            env.call(F_WEAPON_THROW, &[vec3(add(scale(v, 125.0), [0.0, 0.0, 200.0])), arg(0.0)])?;
        }
        env.set_field(me(env), SWITCHWEAPON, switchweapon_save)?;
        env.call(F_PLAYER_OBITUARY, &[ent(attacker), ent(inflictor), ent(me(env)), arg(deathtype)])?;
        let frag = env.global(G_SV_SOUND_FRAG);
        if !env.vm.string(frag as i32).is_empty()
            && f(env.call(F_CLIENTTYPE, &[ent(attacker)])?) == VM_CLIENTTYPE_REAL
            && attacker != me(env)
            && is_true(env.call(F_TEAM_IS_DIFFERENT_TEAMS, &[ent(attacker), ent(me(env))])?)
        {
            let frag = env.global(G_SV_SOUND_FRAG);
            env.call(F_SOUND_PLAY2, &[ent(attacker), [frag, 0, 0]])?;
        }
        env.call(F_PLAYER_CLEAR, &[arg(1.0)])?;
        // The corpse upright, not spinning, viewed from the floor,
        // shootable, not stuck to the floor, dying.
        let mut angles = env.field_vec(me(env), ANGLES)?;
        angles[0] = 0.0;
        env.set_field_vec(me(env), ANGLES, angles)?;
        let mut angles = env.field_vec(me(env), ANGLES)?;
        angles[2] = 0.0;
        env.set_field_vec(me(env), ANGLES, angles)?;
        env.set_field_vec(me(env), AVELOCITY, [0.0; 3])?;
        env.call(F_PHYSICS_SET_VIEW_OFFSETS, &[ent(me(env)), vec3([0.0, 0.0, -8.0]), vec3([0.0, 0.0, -8.0])])?;
        env.set_field_float(me(env), SOLID, VM_SOLID_CORPSE)?;
        let flags = env.field_float(me(env), FLAGS)?;
        env.set_field_float(me(env), FLAGS, bitand(flags, !FLAG_ONGROUND))?;
        env.set_field_float(me(env), DEADFLAG, DEAD_DYING)?;
        // When to allow respawn.
        let (mut sdelay, mut waves) = (0.0f32, 0.0f32);
        if env.global_true(G_G_RESPAWN_MAPSETTINGS) {
            sdelay = env.global_float(G_G_RESPAWN_MAPSETTINGS_DELAY);
            waves = env.global_float(G_G_RESPAWN_MAPSETTINGS_WAVES);
        }
        if sdelay == 0.0 {
            sdelay = env.global_float(G_G_RESPAWN_DELAY);
        }
        if waves == 0.0 {
            waves = env.global_float(G_G_RESPAWN_WAVES);
        }
        let death_time = if waves != 0.0 { ((now + sdelay) / waves).ceil() * waves } else { now + sdelay };
        env.set_field_float(me(env), DEATH_TIME, death_time)?;
        // From 10 down, or no count down.
        let countdown = if sdelay + waves >= 5.0 && env.field_float(me(env), DEATH_TIME)? - now > 1.75 { 10.0 } else { -1.0 };
        env.set_field_float(me(env), RESPAWN_COUNTDOWN, countdown)?;
        let (die, dead) = if f(env.call(F_RANDOM, &[])?) < 0.5 { (ANIM_DIE1, ANIM_DEAD1) } else { (ANIM_DIE2, ANIM_DEAD2) };
        let die = env.field_ofs(die);
        env.call(F_PLAYER_BODY_ANIMATION_SET, &[ent(me(env)), [die, 0, 0], arg(0.0), arg(1.0), arg(1.0), arg(3.0)])?;
        let (body, frame) = (env.field(me(env), BODY)?, env.field_vec(me(env), dead)?[0]);
        env.set_field_float(body, DEAD_FRAME, frame)?;
        let mut stand_maxs = env.field_vec(me(env), STAND_MAXS)?;
        let mut crouch_maxs = env.field_vec(me(env), CROUCH_MAXS)?;
        stand_maxs[2] = 5.0;
        crouch_maxs[2] = 5.0;
        env.set_field_float(me(env), CROUCH, 0.0)?;
        let (stand_mins, crouch_mins) = (env.field_vector(me(env), STAND_MINS)?, env.field_vector(me(env), CROUCH_MINS)?);
        env.call(F_PHYSICS_SET_SIZES, &[ent(me(env)), stand_mins, vec3(stand_maxs), crouch_mins, vec3(crouch_maxs)])?;
        // Corpse damage from now on, called at once in case it gibs.
        let corpse_damage = env.function(F_PLAYER_CORPSE_DAMAGE);
        env.set_field(me(env), EVENT_DAMAGE, corpse_damage)?;
        let event = env.field(me(env), EVENT_DAMAGE)?;
        env.call_function(event as usize, &[ent(inflictor), ent(attacker), arg(0.0), arg(deathtype), vec3(hitloc), vec3(force)])?;
        let body = env.field(me(env), BODY)?;
        if body != 0 {
            let think = env.function(F_PLAYER_CORPSE_THINK);
            env.set_field(body, THINK, think)?;
            let body = env.field(me(env), BODY)?;
            env.set_field_float(body, FADE_TIME, now + env.global_float(G_G_PLAYER_CORPSE_FADE_TIME))?;
            let body = env.field(me(env), BODY)?;
            env.set_field_float(body, NEXTTHINK, now)?;
        }
        if defer_team_change {
            let indicator = env.field(me(env), KILLINDICATOR)?;
            let team = env.field(indicator, TEAM)?;
            env.call(F_CLIENT_KILL_NOW_TEAM_CHANGE, &[ent(me(env)), [team, 0, 0]])?;
        }
    }
    done(env)
}

/// `damage_radius` (`server/damage.qc`): splash damage. Every entity
/// that takes damage within the radius, through warp zones, hurt by
/// how near it is and by how much of it the blast sees (a few lines
/// traced to random points of its box), pushed away; then the entity
/// hit directly, in full. `sv_rust_damage_radius`.
pub(super) const DAMAGE_RADIUS: Rule = Rule {
    function: "damage_radius",
    cvar: "sv_rust_damage_radius",
    code: 0x1364d575aae5f980,
    parms: &[1, 1, 1, 1, 1, 1, 1, 1, 1, 1],
    returns: 1,
    fields: &[
        "origin",
        "mins",
        "maxs",
        "velocity",
        "flags",
        "takedamage",
        "warpzone_findradius_nearest",
        "warpzone_findradius_dist",
        "classname",
        "view_ofs",
        "size",
        "chain",
    ],
    globals: &[
        "damage_radius_running",
        "trace_fraction",
        "trace_ent",
        "g_throughfloor_damage",
        "g_throughfloor_force",
    ],
    calls: &[
        "backtrace",
        "effect_impact",
        "warpzone_find_radius",
        "setsize",
        "warpzone_transform_origin",
        "warpzone_untransform_origin",
        "warpzone_trace_line",
        "random",
        "weapon_score_hits",
        "damage",
        "entity_nearest_point_on_box",
    ],
    strings: &["damage_radius called recursively!\n"],
    run: RuleRun::Acts(damage_radius),
};

/// `void(entity inflictor, entity attacker, float coredamage, float
/// edgedamage, float rad, entity ignore, float forceintensity, float
/// impacttype, float deathtype, entity directhitentity)`, statement for
/// statement, the builtins and functions called in the QuakeC's order.
fn damage_radius(env: &mut RuleEnv, a: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    use rexuiz_game::damage::*;
    use rexuiz_game::quakec::{bound, max, sub};
    // Fields.
    const ORIGIN: usize = 0;
    const MINS: usize = 1;
    const MAXS: usize = 2;
    const VELOCITY: usize = 3;
    const FLAGS: usize = 4;
    const TAKEDAMAGE: usize = 5;
    const WARPZONE_FINDRADIUS_NEAREST: usize = 6;
    const WARPZONE_FINDRADIUS_DIST: usize = 7;
    const CLASSNAME: usize = 8;
    const VIEW_OFS: usize = 9;
    const SIZE: usize = 10;
    const CHAIN: usize = 11;
    // Globals.
    const G_DAMAGE_RADIUS_RUNNING: usize = 0;
    const G_TRACE_FRACTION: usize = 1;
    const G_TRACE_ENT: usize = 2;
    const G_G_THROUGHFLOOR_DAMAGE: usize = 3;
    const G_G_THROUGHFLOOR_FORCE: usize = 4;
    // Functions.
    const F_BACKTRACE: usize = 0;
    const F_EFFECT_IMPACT: usize = 1;
    const F_WARPZONE_FIND_RADIUS: usize = 2;
    const F_SETSIZE: usize = 3;
    const F_WARPZONE_TRANSFORM_ORIGIN: usize = 4;
    const F_WARPZONE_UNTRANSFORM_ORIGIN: usize = 5;
    const F_WARPZONE_TRACE_LINE: usize = 6;
    const F_RANDOM: usize = 7;
    const F_WEAPON_SCORE_HITS: usize = 8;
    const F_DAMAGE: usize = 9;
    const F_ENTITY_NEAREST_POINT_ON_BOX: usize = 10;
    // Strings.
    const S_RECURSIVE: usize = 0;
    // `TRACE_MOVE_NOMONSTERS`.
    const NOMONSTERS: f32 = 1.0;
    let f = |v: [u32; 3]| f32::from_bits(v[0]);
    let v = |v: [u32; 3]| v.map(f32::from_bits);
    let (inflictor, attacker) = (a[0][0], a[1][0]);
    let (coredamage, edgedamage, rad) = (f(a[2]), f(a[3]), f(a[4]));
    let ignore = a[5][0];
    let (forceintensity, impacttype, deathtype) = (f(a[6]), f(a[7]), f(a[8]));
    let directhitentity = a[9][0];
    let done = |env: &RuleEnv| -> anyhow::Result<Option<[u32; 3]>> { Ok(Some([env.vm.globals[0]; 3])) };

    if env.global_true(G_DAMAGE_RADIUS_RUNNING) {
        let text = env.string(S_RECURSIVE);
        env.call(F_BACKTRACE, &[text])?;
        return done(env);
    }
    env.set_global_float(G_DAMAGE_RADIUS_RUNNING, 1.0);
    let middle = |env: &RuleEnv, e: u32| -> anyhow::Result<[f32; 3]> { Ok(scale(add(env.field_vec(e, MINS)?, env.field_vec(e, MAXS)?), 0.5)) };
    let blastorigin = add(env.field_vec(inflictor, ORIGIN)?, middle(env, inflictor)?);
    if bitand(deathtype, HITTYPE_NOINFO) == 0.0 {
        let velocity = env.field_vec(inflictor, VELOCITY)?;
        let force = if vlen(velocity) == 0.0 { [0.0, 0.0, -1.0] } else { rexuiz_assets::math::normalize(velocity) };
        let (radius, push) = if forceintensity >= 0.0 { (rad, scale(force, forceintensity)) } else { (-rad, scale(force, -forceintensity)) };
        env.call(F_EFFECT_IMPACT, &[vec3(blastorigin), arg(coredamage), arg(edgedamage), arg(radius), vec3(push), arg(impacttype), ent(attacker)])?;
    }
    let record_damage = bitand(env.field_float(attacker, FLAGS)?, FLAG_CLIENT) != 0.0;
    let mut targ = env.call(F_WARPZONE_FIND_RADIUS, &[vec3(blastorigin), arg(rad), arg(0.0)])?[0];
    while targ != 0 {
        if targ != inflictor && ignore != targ && directhitentity != targ && env.field_true(targ, TAKEDAMAGE)? {
            // The distance to the nearest point of the target (not its
            // origin): a touch does full damage.
            let mut nearest = env.field_vec(targ, WARPZONE_FINDRADIUS_NEAREST)?;
            let diff = env.field_vec(targ, WARPZONE_FINDRADIUS_DIST)?;
            // Rounded up a little, as a fraction of the radius.
            let mut power = 1.0 - qdiv(vlen(diff) - 2.0, rad);
            if power > 0.0 {
                if power > 1.0 {
                    power = 1.0;
                }
                let mut finaldmg = coredamage * power + edgedamage * (1.0 - power);
                if finaldmg > 0.0 || forceintensity > 0.0 {
                    let mut restoremaxs = None;
                    // A player's own blast from his eyes.
                    let center = if env.field_is(targ, CLASSNAME, b"player")? && attacker == targ {
                        if env.field_vec(targ, VIEW_OFS)?[2] > env.field_vec(targ, MAXS)?[2] {
                            restoremaxs = Some(env.field_vec(targ, MAXS)?);
                            let mut maxs = env.field_vec(targ, MAXS)?;
                            maxs[2] = env.field_vec(targ, VIEW_OFS)?[2];
                            env.set_field_vec(targ, MAXS, maxs)?;
                            let (mins, maxs) = (env.field_vector(targ, MINS)?, env.field_vector(targ, MAXS)?);
                            env.call(F_SETSIZE, &[ent(targ), mins, maxs])?;
                        }
                        add(env.field_vec(targ, ORIGIN)?, env.field_vec(targ, VIEW_OFS)?)
                    } else {
                        add(env.field_vec(targ, ORIGIN)?, middle(env, targ)?)
                    };
                    let from = v(env.call(F_WARPZONE_TRANSFORM_ORIGIN, &[ent(targ), vec3(blastorigin)])?);
                    let mut force = rexuiz_assets::math::normalize(sub(center, from));
                    force = scale(scale(force, if coredamage != 0.0 { finaldmg / coredamage } else { 1.0 }), forceintensity);
                    // Lines of sight to points of the box: a hit if any
                    // gets through.
                    let mut hits = 0.0f32;
                    let total = if env.field_is(targ, CLASSNAME, b"player")? { bound(1.0, finaldmg, 10.0) } else { bound(1.0, finaldmg / 10.0, 5.0) }.ceil();
                    let mut hitloc = nearest;
                    let mut c = 0.0f32;
                    while c < total {
                        let to = env.call(F_WARPZONE_UNTRANSFORM_ORIGIN, &[ent(targ), vec3(nearest)])?;
                        env.call(F_WARPZONE_TRACE_LINE, &[vec3(blastorigin), to, arg(NOMONSTERS), ent(inflictor)])?;
                        if env.global_float(G_TRACE_FRACTION) == 1.0 || env.global(G_TRACE_ENT) == targ {
                            hits += 1.0;
                            hitloc = if hits > 1.0 { add(hitloc, nearest) } else { nearest };
                        }
                        for k in 0..3 {
                            let base = env.field_vec(targ, ORIGIN)?[k] + env.field_vec(targ, MINS)?[k];
                            nearest[k] = base + f(env.call(F_RANDOM, &[])?) * env.field_vec(targ, SIZE)?[k];
                        }
                        c += 1.0;
                    }
                    if let Some(maxs) = restoremaxs {
                        let mins = env.field_vector(targ, MINS)?;
                        env.call(F_SETSIZE, &[ent(targ), mins, vec3(maxs)])?;
                    }
                    nearest = scale(hitloc, qdiv(1.0, max(&[1.0, hits])));
                    let hitratio = qdiv(hits, total);
                    let through_damage = env.global_float(G_G_THROUGHFLOOR_DAMAGE);
                    finaldmg *= bound(0.0, through_damage + (1.0 - through_damage) * hitratio, 1.0);
                    let through_force = env.global_float(G_G_THROUGHFLOOR_FORCE);
                    force = scale(force, bound(0.0, through_force + (1.0 - through_force) * hitratio, 1.0));
                    if hits != 0.0 || env.global_true(G_G_THROUGHFLOOR_DAMAGE) || env.global_true(G_G_THROUGHFLOOR_FORCE) {
                        if record_damage {
                            env.call(F_WEAPON_SCORE_HITS, &[ent(attacker), ent(targ), arg(deathtype), arg(1.0), arg(finaldmg)])?;
                        }
                        let kind = if deathtype >= DEATH_SPECIAL_START { deathtype } else { bitor(deathtype, HITTYPE_SPLASH) };
                        env.call(F_DAMAGE, &[ent(targ), ent(inflictor), ent(attacker), arg(finaldmg), arg(kind), vec3(nearest), vec3(force)])?;
                    }
                }
            }
        }
        targ = env.field(targ, CHAIN)?;
    }
    if directhitentity != 0 && env.field_true(directhitentity, TAKEDAMAGE)? {
        let at = env.call(F_ENTITY_NEAREST_POINT_ON_BOX, &[ent(directhitentity), vec3(blastorigin)])?;
        let toward = add(sub(env.field_vec(directhitentity, ORIGIN)?, blastorigin), middle(env, directhitentity)?);
        let force = scale(rexuiz_assets::math::normalize(toward), forceintensity);
        env.call(F_DAMAGE, &[ent(directhitentity), ent(inflictor), ent(attacker), arg(coredamage), arg(deathtype), at, vec3(force)])?;
        env.call(F_WEAPON_SCORE_HITS, &[ent(attacker), ent(directhitentity), arg(deathtype), arg(1.0), arg(coredamage)])?;
    }
    env.set_global_float(G_DAMAGE_RADIUS_RUNNING, 0.0);
    done(env)
}

/// `player_corpse_damage` (`server/player.qc`): corpses take some damage, and gib past `g_player_corpse_health_limit`. `sv_rust_corpse_damage`.
pub(super) const PLAYER_CORPSE_DAMAGE: Rule = Rule {
    function: "player_corpse_damage",
    cvar: "sv_rust_corpse_damage",
    code: 0x2e9dd85047b4fa28,
    parms: &[1, 1, 1, 1, 3, 3],
    returns: 1,
    fields: &["body", "owner", "health", "classname", "weaponentity", "exteriorweaponentity", "nextthink", "think", "takedamage", "event_damage", "solid"],
    globals: &["self", "time", "g_player_corpse_health_limit"],
    calls: &["violence_gib_splash_at", "vm_sound", "violence_gib_splash", "remove", "stdproc_remove", "player_body_remove", "physics_set_view_offsets"],
    strings: &["misc/bodyimpact2.wav", "misc/bodyimpact1.wav"],
    run: RuleRun::Acts(player_corpse_damage),
};

/// `void(entity inflictor, entity attacker, float _damage, float
/// deathtype, vector hitloc, vector force)`, on `self`.
fn player_corpse_damage(env: &mut RuleEnv, a: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    use rexuiz_game::damage::*;
    use rexuiz_game::quakec::{bound, max};
    // Fields.
    const BODY: usize = 0;
    const OWNER: usize = 1;
    const HEALTH: usize = 2;
    const CLASSNAME: usize = 3;
    const WEAPONENTITY: usize = 4;
    const EXTERIORWEAPONENTITY: usize = 5;
    const NEXTTHINK: usize = 6;
    const THINK: usize = 7;
    const TAKEDAMAGE: usize = 8;
    const EVENT_DAMAGE: usize = 9;
    const SOLID: usize = 10;
    // Globals.
    const G_SELF: usize = 0;
    const G_TIME: usize = 1;
    const G_G_PLAYER_CORPSE_HEALTH_LIMIT: usize = 2;
    // Functions.
    const F_VIOLENCE_GIB_SPLASH_AT: usize = 0;
    const F_VM_SOUND: usize = 1;
    const F_VIOLENCE_GIB_SPLASH: usize = 2;
    const F_REMOVE: usize = 3;
    const F_STDPROC_REMOVE: usize = 4;
    const F_PLAYER_BODY_REMOVE: usize = 5;
    const F_PHYSICS_SET_VIEW_OFFSETS: usize = 6;
    // Strings.
    const S_0: usize = 0;
    const S_1: usize = 1;
    let f = |v: [u32; 3]| f32::from_bits(v[0]);
    let done = |env: &RuleEnv| -> anyhow::Result<Option<[u32; 3]>> { Ok(Some([env.vm.globals[0]; 3])) };
    let me = |env: &RuleEnv| env.global(G_SELF);
    let (_inflictor, attacker) = (a[0][0], a[1][0]);
    let mut damage = f(a[2]);
    let (hitloc, force) = (a[4].map(f32::from_bits), a[5].map(f32::from_bits));
    env.call(F_VIOLENCE_GIB_SPLASH_AT, &[vec3(hitloc), vec3(force), arg(2.0), arg(bound(0.0, damage, 200.0) / 16.0), ent(me(env)), ent(attacker)])?;
    // Damage resistance: most of a bullet's ignored.
    damage = max(&[damage - 5.0, 1.0]);
    let body = env.field(me(env), BODY)?;
    let owner = env.field(body, OWNER)?;
    let sample = if damage > 30.0 { Some(S_0) } else if damage > 10.0 { Some(S_1) } else { None };
    if let Some(k) = sample {
        let s = env.string(k);
        env.call(F_VM_SOUND, &[ent(me(env)), arg(CHAN_PROJECTILE), s, arg(VOL_BASE), arg(ATTN_NORM)])?;
    }
    for (above, back) in [(50.0, -0.1), (100.0, -0.2)] {
        if damage > above {
            env.call(F_VIOLENCE_GIB_SPLASH_AT, &[vec3(hitloc), vec3(scale(force, back)), arg(3.0), arg(1.0), ent(me(env)), ent(attacker)])?;
        }
    }
    let health = env.field_float(owner, HEALTH)? - damage;
    env.set_field_float(owner, HEALTH, health)?;
    if env.field_float(owner, HEALTH)? <= env.global_float(G_G_PLAYER_CORPSE_HEALTH_LIMIT) {
        env.call(F_VIOLENCE_GIB_SPLASH, &[ent(me(env)), arg(1.0), arg(1.0), ent(attacker)])?;
        if env.field_is(me(env), CLASSNAME, b"body_detached")? {
            // A detached body.
            if env.field(me(env), BODY)? != 0 {
                for k in [WEAPONENTITY, EXTERIORWEAPONENTITY] {
                    let body = env.field(me(env), BODY)?;
                    if env.field(body, k)? != 0 {
                        let weapon = env.field(body, k)?;
                        env.call(F_REMOVE, &[ent(weapon)])?;
                    }
                }
                let body = env.field(me(env), BODY)?;
                env.call(F_REMOVE, &[ent(body)])?;
            }
            let now = env.global_float(G_TIME);
            env.set_field_float(me(env), NEXTTHINK, now)?;
            let remove = env.function(F_STDPROC_REMOVE);
            env.set_field(me(env), THINK, remove)?;
        } else {
            // A player's: the view just above the floor.
            env.call(F_PLAYER_BODY_REMOVE, &[])?;
            env.call(F_PHYSICS_SET_VIEW_OFFSETS, &[ent(owner), vec3([0.0, 0.0, 4.0]), vec3([0.0, 0.0, 4.0])])?;
        }
        env.set_field_float(me(env), TAKEDAMAGE, 0.0)?;
        env.set_field(me(env), EVENT_DAMAGE, 0)?;
        env.set_field_float(me(env), SOLID, 0.0)?;
    }
    done(env)
}

/// `damage_indicator_damage_force_done` (`server/damage/indicator.qc`),
/// after damage is dealt (and the next mode's hook): unless `targ` hurt
/// itself or is a projectile (without `g_damageindicator_projectiles`),
/// the damage shown over it adds up in an indicator per attacker (at
/// most 6 per target, chained by `dmg_indicator`; a new one spawned and
/// networked as needed), placed at the target's middle and kept for
/// `g_damageindicator_accumulate_interval`. Switched by
/// `sv_rust_damage_indicator`.
pub(super) const DAMAGE_INDICATOR_DAMAGE_FORCE_DONE: Rule = Rule {
    function: "damage_indicator_damage_force_done",
    cvar: "sv_rust_damage_indicator",
    code: 0xebce483d18b2cc06,
    parms: &[1, 1, 1, 3],
    returns: 0,
    fields: &["flags", "dmg_indicator", "enemy", "origin", "maxs", "mins", "SendFlags", "dmg", "nextthink", "think", "owner", "customizeentityforclient"],
    globals: &["damage_indicator_damage_force_done_next", "g_damageindicator_projectiles", "time", "g_damageindicator_accumulate_interval"],
    calls: &["setorigin", "spawn", "net_link_entity", "damage_indicator_remove", "damage_indicator_customize", "damageindicator_send"],
    strings: &[],
    run: RuleRun::Acts(|env, a| {
        const FLAGS: usize = 0;
        const DMG_INDICATOR: usize = 1;
        const ENEMY: usize = 2;
        const ORIGIN: usize = 3;
        const MAXS: usize = 4;
        const MINS: usize = 5;
        const SENDFLAGS: usize = 6;
        const DMG: usize = 7;
        const NEXTTHINK: usize = 8;
        const THINK: usize = 9;
        const OWNER: usize = 10;
        const CUSTOMIZE: usize = 11;
        const G_NEXT: usize = 0;
        const G_PROJECTILES: usize = 1;
        const G_TIME: usize = 2;
        const G_INTERVAL: usize = 3;
        const F_SETORIGIN: usize = 0;
        const F_SPAWN: usize = 1;
        const F_LINK: usize = 2;
        const F_REMOVE: usize = 3;
        const F_CUSTOMIZE: usize = 4;
        const F_SEND: usize = 5;
        /// `FLAG_PROJECTILE`; more than 6 indicators on a target are
        /// not made.
        const FLAG_PROJECTILE: i32 = 32768;
        const MOST: f32 = 5.0;
        let done = |env: &RuleEnv| Ok(Some([env.vm.globals[0]; 3]));
        let (targ, attacker) = (a[0][0], a[1][0]);
        let next = env.global(G_NEXT) as usize;
        env.call_function(next, &[a[0], a[1], a[2], a[3]])?;
        if targ == attacker {
            return done(env);
        }
        if !env.global_true(G_PROJECTILES) && bitand(env.field_float(targ, FLAGS)?, FLAG_PROJECTILE) != 0.0 {
            return done(env);
        }
        let mut i = 0.0f32;
        let mut e = env.field(targ, DMG_INDICATOR)?;
        while e != 0 {
            if i > MOST {
                return done(env);
            }
            if env.field(e, ENEMY)? == attacker {
                break;
            }
            e = env.field(e, DMG_INDICATOR)?;
            i += 1.0;
        }
        if e == 0 {
            e = env.call(F_SPAWN, &[])?[0];
            let chain = env.field(targ, DMG_INDICATOR)?;
            env.set_field(e, DMG_INDICATOR, chain)?;
            let remove = env.function(F_REMOVE);
            env.set_field(e, THINK, remove)?;
            env.set_field(e, OWNER, targ)?;
            env.set_field(e, ENEMY, attacker)?;
            let customize = env.function(F_CUSTOMIZE);
            env.set_field(e, CUSTOMIZE, customize)?;
            let send = env.function(F_SEND);
            env.call(F_LINK, &[ent(e), arg(0.0), arg(0.0), [send, 0, 0]])?;
            env.set_field(targ, DMG_INDICATOR, e)?;
        }
        let middle = scale(add(env.field_vec(targ, MAXS)?, env.field_vec(targ, MINS)?), 0.5);
        let at = add(env.field_vec(targ, ORIGIN)?, middle);
        env.call(F_SETORIGIN, &[ent(e), vec3(at)])?;
        env.set_field_float(e, SENDFLAGS, 1.0)?;
        let dmg = env.field_float(e, DMG)? + f32::from_bits(a[2][0]);
        env.set_field_float(e, DMG, dmg)?;
        env.set_field_float(e, NEXTTHINK, env.global_float(G_TIME) + env.global_float(G_INTERVAL))?;
        done(env)
    }),
};

/// `damage_indicator_remove` (`server/damage/indicator.qc`), an
/// indicator's think once its time is over: taken out of its target's
/// chain (searched through at most 7; past that the chain is dropped as
/// broken), then removed. Switched by `sv_rust_damage_indicator`.
pub(super) const DAMAGE_INDICATOR_REMOVE: Rule = Rule {
    function: "damage_indicator_remove",
    cvar: "sv_rust_damage_indicator",
    code: 0x5721fa856eedde78,
    parms: &[],
    returns: 0,
    fields: &["owner", "dmg_indicator"],
    globals: &["self"],
    calls: &["remove"],
    strings: &[],
    run: RuleRun::Acts(|env, _| {
        const OWNER: usize = 0;
        const DMG_INDICATOR: usize = 1;
        /// Links searched before the chain is taken as broken.
        const MOST: f32 = 7.0;
        let me = env.global(0);
        let mut i = 0.0f32;
        let mut e = env.field(me, OWNER)?;
        while e != 0 && i < MOST {
            if env.field(e, DMG_INDICATOR)? == me {
                let next = env.field(me, DMG_INDICATOR)?;
                env.set_field(e, DMG_INDICATOR, next)?;
                break;
            }
            e = env.field(e, DMG_INDICATOR)?;
            i += 1.0;
        }
        if i == MOST {
            let owner = env.field(me, OWNER)?;
            env.set_field(owner, DMG_INDICATOR, 0)?;
        }
        env.call(0, &[ent(me)])?;
        Ok(Some([env.vm.globals[0]; 3]))
    }),
};
