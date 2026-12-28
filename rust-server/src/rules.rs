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
        strings: &[],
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
        strings: &[],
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
        strings: &[],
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
        strings: &[],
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
        strings: &[],
        run: RuleRun::Acts(damage),
    },
    // `player_damage` (`server/player.qc`): the players' `event_damage`.
    // The plugins' handling, RocketMinsta's plasma lock, buffs and cloak,
    // the armour's share, the pain (sounds, animation, bots' aim thrown
    // off), the kick of the view, who pushed whom, and death: obituary,
    // weapon thrown, corpse, respawn time. `sv_rust_player_damage`.
    Rule {
        function: "player_damage",
        cvar: "sv_rust_player_damage",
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
    },
    // `damage_radius` (`server/damage.qc`): splash damage. Every entity
    // that takes damage within the radius, through warp zones, hurt by
    // how near it is and by how much of it the blast sees (a few lines
    // traced to random points of its box), pushed away; then the entity
    // hit directly, in full. `sv_rust_damage_radius`.
    Rule {
        function: "damage_radius",
        cvar: "sv_rust_damage_radius",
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
    },
    // `rm_buffs_ignite_damage` (`server/rm/buffs.qc`): an Ignite attacker's hit sets fire to the target, and does less itself. `sv_rust_buffs_ignite`.
    Rule {
        function: "rm_buffs_ignite_damage",
        cvar: "sv_rust_buffs_ignite",
        parms: &[1, 1, 1, 1, 1],
        returns: 1,
        fields: &["classname", "effective_buffs"],
        globals: &["g_buffs_ignite_damage_fire", "g_buffs_ignite_burntime", "g_buffs_ignite_damage_base"],
        calls: &["team_is_different_teams", "rm_buffs_tenacity_damage", "fire_add_damage"],
        strings: &[],
        run: RuleRun::Acts(rm_buffs_ignite_damage),
    },
    // `rm_buffs_arc_damage` (`server/rm/buffs.qc`): an Arc attacker's hit arcs to the target's neighbours. `sv_rust_buffs_arc`.
    Rule {
        function: "rm_buffs_arc_damage",
        cvar: "sv_rust_buffs_arc",
        parms: &[1, 1, 1, 1],
        returns: 1,
        fields: &["effective_buffs", "buffs_arc_hit"],
        globals: &["g_buffs_arc_multiplier_hg", "g_buffs_arc_multiplier", "g_buffs_arc_range", "g_buffs_arc_pushback", "COLOR_TEAM2"],
        calls: &["arc_damage"],
        strings: &[],
        run: RuleRun::Acts(rm_buffs_arc_damage),
    },
    // `rm_buffs_vampire_damage` (`server/rm/buffs.qc`): a Vampire attacker heals by the damage done, at once or over time. `sv_rust_buffs_vampire`.
    Rule {
        function: "rm_buffs_vampire_damage",
        cvar: "sv_rust_buffs_vampire",
        parms: &[1, 1, 1, 1],
        returns: 1,
        fields: &["effective_buffs", "buff_vamp_ticks", "buff_vamp_healthpool"],
        globals: &["g_buffs_vampire_time", "g_buffs_vampire_factor", "g_buffs_vampire_limit", "g_buffs_vampire_pauserot"],
        calls: &["rm_heal"],
        strings: &[],
        run: RuleRun::Acts(rm_buffs_vampire_damage),
    },
    // `rm_buffs_endurance_damage` (`server/rm/buffs.qc`): an Endurance target takes part of a hit now, part over time. `sv_rust_buffs_endurance`.
    Rule {
        function: "rm_buffs_endurance_damage",
        cvar: "sv_rust_buffs_endurance",
        parms: &[1, 1, 1, 1],
        returns: 1,
        fields: &["effective_buffs"],
        globals: &["g_buffs_endurance_damage_dot_duration", "g_buffs_endurance_damage_direct", "g_buffs_endurance_damage_dot"],
        calls: &["rm_buffs_endurance_dot_apply"],
        strings: &[],
        run: RuleRun::Acts(rm_buffs_endurance_damage),
    },
    // `rm_buffs_conduit_damage` (`server/rm/buffs.qc`): a Conduit target pools what it takes (or is healed), to give back. `sv_rust_buffs_conduit`.
    Rule {
        function: "rm_buffs_conduit_damage",
        cvar: "sv_rust_buffs_conduit",
        parms: &[1, 1, 1, 1, 1, 1],
        returns: 1,
        fields: &["effective_buffs", "buff_conduit_hpool", "buff_conduit_apool", "buff_conduit_dpool"],
        globals: &["g_buffs_conduit_factor_heal_to_heal", "g_buffs_conduit_factor_damage_to_heal", "g_buffs_conduit_factor_heal_to_damage", "g_buffs_conduit_factor_damage_to_damage"],
        calls: &[],
        strings: &[],
        run: RuleRun::Acts(rm_buffs_conduit_damage),
    },
    // `rm_buffs_reaper_frag` (`server/rm/buffs.qc`): a kill by or of a Reaper gives the victim's buffs to the killer. `sv_rust_buffs_reaper`.
    Rule {
        function: "rm_buffs_reaper_frag",
        cvar: "sv_rust_buffs_reaper",
        parms: &[1, 1],
        returns: 1,
        fields: &["effective_buffs", "buffs"],
        globals: &["g_buffs_reaper_buff_banmask"],
        calls: &["rm_buffs_give"],
        strings: &[],
        run: RuleRun::Acts(rm_buffs_reaper_frag),
    },
    // `rm_buffs_medic_damage` (`server/rm/buffs.qc`): a Medic's hits on team mates and on himself heal, and hurt foes less. `sv_rust_buffs_medic`.
    Rule {
        function: "rm_buffs_medic_damage",
        cvar: "sv_rust_buffs_medic",
        parms: &[1, 1, 1, 1, 1, 3, 3],
        returns: 1,
        fields: &["iscreature", "effective_buffs", "team", "hg_shield"],
        globals: &["team_teams", "g_buffs_medic_healfactor", "g_buffs_medic_selfhealfactor", "g_buffs_medic_forcefactor_self", "g_buffs_medic_forcefactor_team", "g_buffs_medic_maxhealth", "g_buffs_medic_pauserot", "g_buffs_medic_damagefactor"],
        calls: &["rm_buffs_ignite_damage", "rm_heal", "rm_buffs_vampire_damage", "rm_buffs_arc_damage"],
        strings: &[],
        run: RuleRun::Acts(rm_buffs_medic_damage),
    },
    // `player_corpse_damage` (`server/player.qc`): corpses take some damage, and gib past `g_player_corpse_health_limit`. `sv_rust_corpse_damage`.
    Rule {
        function: "player_corpse_damage",
        cvar: "sv_rust_corpse_damage",
        parms: &[1, 1, 1, 1, 3, 3],
        returns: 1,
        fields: &["body", "owner", "health", "classname", "weaponentity", "exteriorweaponentity", "nextthink", "think", "takedamage", "event_damage", "solid"],
        globals: &["self", "time", "g_player_corpse_health_limit"],
        calls: &["violence_gib_splash_at", "vm_sound", "violence_gib_splash", "remove", "stdproc_remove", "player_body_remove", "physics_set_view_offsets"],
        strings: &["misc/bodyimpact2.wav", "misc/bodyimpact1.wav"],
        run: RuleRun::Acts(player_corpse_damage),
    },
    // `rm_heal` (`server/rm.qc`): healing, the other way of damage (the
    // Medic, the Vampire, items): health and armour up to their limits,
    // rot paused, the Conduit fed, effects and sounds, a push.
    // `sv_rust_heal`.
    Rule {
        function: "rm_heal",
        cvar: "sv_rust_heal",
        parms: &[1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 3, 3],
        returns: 1,
        fields: &["classname", "health", "armorvalue", "pauserothealth_finished", "pauserotarmor_finished", "heal_next_particle", "damageforcescale", "velocity"],
        globals: &["time", "g_balance_health_limit", "g_balance_armor_limit", "g_balance_pause_health_rot", "g_balance_pause_armor_rot"],
        calls: &["rm_buffs_conduit_damage", "clienttype", "rm_damage_indicator", "rm_damage_received_indicator", "rm_effect_heal", "vm_sound"],
        strings: &["misc/mediumhealth.wav", "misc/armor10.wav"],
        run: RuleRun::Acts(rm_heal),
    },
];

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
            let shake = damage * 5.0 / (bound(0.0, env.global_float(G_SKILL), 100.0) + 1.0);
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
            let mut power = 1.0 - ((vlen(diff) - 2.0) / rad);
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
                    nearest = scale(hitloc, 1.0 / max(&[1.0, hits]));
                    let hitratio = hits / total;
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
