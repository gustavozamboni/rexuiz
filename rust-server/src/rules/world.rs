//! The world's per-frame chores (`server/slowmo.qc`, `server/entity.qc`,
//! `server/dlc.qc`, `server/func.qc`), switched by `sv_rust_world_frame`;
//! the extended responses (`sv_rust_extresponse`), the match's end
//! (`sv_rust_check_rules`) and the warp zones' stand-ins when a map has
//! none (`server/warpzone.qc`, `sv_rust_warpzone`).

use super::{arg, ent, float, qdiv, vec3};
use rexuiz_game::quakec::{add, bitor, sub, vlen};
use crate::vm::{Rule, RuleEnv, RuleRun, Vm};

/// `slowmo_update` (`server/slowmo.qc`), each frame: `slowmo` set to
/// `slowmo_factor` times the modes' factor
/// (`plugin_chain_slowmo_update_mod(1)`) and written to the `slowmo`
/// cvar (`ftos`).
pub(super) const SLOWMO_UPDATE: Rule = Rule {
    function: "slowmo_update",
    cvar: "sv_rust_world_frame",
    code: 0xd203d46a2175849f,
    parms: &[],
    returns: 0,
    fields: &[],
    globals: &["plugin_chain_slowmo_update_mod", "slowmo_factor", "slowmo"],
    calls: &["vm_ftos", "vm_cvar_set"],
    strings: &["slowmo"],
    run: RuleRun::Acts(|env, _| {
        const G_MOD: usize = 0;
        const G_FACTOR: usize = 1;
        const G_SLOWMO: usize = 2;
        let f = env.global(G_MOD) as usize;
        let tempo = f32::from_bits(env.call_function(f, &[arg(1.0)])?[0]);
        env.set_global_float(G_SLOWMO, env.global_float(G_FACTOR) * tempo);
        let text = env.call(0, &[[env.global(G_SLOWMO), 0, 0]])?;
        env.call(1, &[env.string(0), text])?;
        Ok(Some([env.vm.globals[0]; 3]))
    }),
};

/// `dlc_slowmo_update_mod` (`server/dlc.qc`): no time (0) while the DLC
/// downloads pause the game (`dlc_pause`), else the next mode's factor
/// of `tempo`.
pub(super) const DLC_SLOWMO_UPDATE_MOD: Rule = Rule {
    function: "dlc_slowmo_update_mod",
    cvar: "sv_rust_world_frame",
    code: 0xc371ad2b8c9261b0,
    parms: &[1],
    returns: 1,
    fields: &[],
    globals: &["dlc_pause", "dlc_slowmo_update_mod_NextLink"],
    calls: &[],
    strings: &[],
    run: RuleRun::Acts(|env, a| {
        if env.global_true(0) {
            return Ok(float(0.0));
        }
        let next = env.global(1) as usize;
        Ok(Some([env.call_function(next, &[a[0]])?[0], 0, 0]))
    }),
};

/// `entity_initialize_run` (`server/entity.qc`), each frame until none
/// is left: the delayed initializations (`initialize_entity`) run by
/// priority (`cnt`, `INITPRIO_FIRST` 0 to `INITPRIO_LAST` 8), each its
/// `think` with `self` its entity (`enemy`), then removed; once one ran,
/// the next frame checks again.
pub(super) const ENTITY_INITIALIZE_RUN: Rule = Rule {
    function: "entity_initialize_run",
    cvar: "sv_rust_world_frame",
    code: 0x0d3c683948abdafc,
    parms: &[],
    returns: 0,
    fields: &["classname", "cnt", "enemy", "think"],
    globals: &["initialize_entities_done", "self"],
    calls: &["find", "remove"],
    strings: &["initialize_entity"],
    run: RuleRun::Acts(|env, _| {
        const CLASSNAME: usize = 0;
        const CNT: usize = 1;
        const ENEMY: usize = 2;
        const THINK: usize = 3;
        const G_DONE: usize = 0;
        const G_SELF: usize = 1;
        const F_FIND: usize = 0;
        const F_REMOVE: usize = 1;
        /// `INITPRIO_FIRST`, `INITPRIO_LAST`.
        const FIRST: f32 = 0.0;
        const LAST: f32 = 8.0;
        if env.global_true(G_DONE) {
            return Ok(Some([env.vm.globals[0]; 3]));
        }
        let oldself = env.global(G_SELF);
        env.set_global_float(G_DONE, 1.0);
        let classname = [env.field_ofs(CLASSNAME), 0, 0];
        let mut i = FIRST;
        while i <= LAST {
            let mut e = env.call(F_FIND, &[ent(0), classname, env.string(0)])?[0];
            while e != 0 {
                if env.field_float(e, CNT)? == i {
                    let target = env.field(e, ENEMY)?;
                    env.set_global(G_SELF, target);
                    let think = env.field(e, THINK)?;
                    env.call_function(think as usize, &[])?;
                    env.call(F_REMOVE, &[ent(e)])?;
                    env.set_global_float(G_DONE, 0.0);
                }
                e = env.call(F_FIND, &[ent(e), classname, env.string(0)])?[0];
            }
            i += 1.0;
        }
        env.set_global(G_SELF, oldself);
        Ok(Some([env.vm.globals[0]; 3]))
    }),
};

/// `func_pointparticles_think` (`server/func.qc`), each frame: a moved
/// particle emitter `self` marks its origin to send (`SendFlags` 4) and
/// keeps it as `oldorigin`; it thinks again next frame.
pub(super) const FUNC_POINTPARTICLES_THINK: Rule = Rule {
    function: "func_pointparticles_think",
    cvar: "sv_rust_world_frame",
    code: 0xa7fb7a2f70353e3d,
    parms: &[],
    returns: 0,
    fields: &["origin", "oldorigin", "SendFlags", "nextthink"],
    globals: &["self", "time"],
    calls: &[],
    strings: &[],
    run: RuleRun::Acts(|env, _| {
        const ORIGIN: usize = 0;
        const OLDORIGIN: usize = 1;
        const SENDFLAGS: usize = 2;
        const NEXTTHINK: usize = 3;
        let me = env.global(0);
        let origin = env.field_vec(me, ORIGIN)?;
        if origin != env.field_vec(me, OLDORIGIN)? {
            let flags = rexuiz_game::quakec::bitor(env.field_float(me, SENDFLAGS)?, 4);
            env.set_field_float(me, SENDFLAGS, flags)?;
            env.set_field_vec(me, OLDORIGIN, origin)?;
        }
        env.set_field_float(me, NEXTTHINK, env.global_float(1))?;
        Ok(Some([env.vm.globals[0]; 3]))
    }),
};

/// `extresponse_update` (`menu-server/extresponse.qc`), each frame:
/// every extended response the engine received (`getextresponse`, a
/// null string when none is left) handled (`extresponse_parse`).
/// Switched by `sv_rust_extresponse`, as the next two.
pub(super) const EXTRESPONSE_UPDATE: Rule = Rule {
    function: "extresponse_update",
    cvar: "sv_rust_extresponse",
    code: 0x8211a02fe7106820,
    parms: &[],
    returns: 0,
    fields: &[],
    globals: &[],
    calls: &["getextresponse", "extresponse_parse"],
    strings: &[],
    run: RuleRun::Acts(|env, _| {
        loop {
            let s = env.call(0, &[])?[0];
            if s == 0 {
                break;
            }
            env.call(1, &[[s, 0, 0]])?;
        }
        Ok(Some([env.vm.globals[0]; 3]))
    }),
};

/// `extresponse_parse` (`menu-server/extresponse.qc`): `response`
/// tokenized; the handler registered for its second word
/// (`extresponse_find_handler`) called with the word count and the
/// response, `self` its entity (`enemy`), then put back.
pub(super) const EXTRESPONSE_PARSE: Rule = Rule {
    function: "extresponse_parse",
    cvar: "sv_rust_extresponse",
    code: 0xbc9980328c2981cc,
    parms: &[1],
    returns: 0,
    fields: &["er_func", "enemy"],
    globals: &["self"],
    calls: &["tokenize_console", "argv", "extresponse_find_handler"],
    strings: &[],
    run: RuleRun::Acts(|env, a| {
        const ER_FUNC: usize = 0;
        const ENEMY: usize = 1;
        const G_SELF: usize = 0;
        let n = env.call(0, &[a[0]])?;
        let word = env.call(1, &[arg(1.0)])?;
        let e = env.call(2, &[word])?[0];
        if e != 0 && env.field(e, ER_FUNC)? != 0 {
            let oldself = env.global(G_SELF);
            let target = env.field(e, ENEMY)?;
            env.set_global(G_SELF, target);
            let f = env.field(e, ER_FUNC)?;
            env.call_function(f as usize, &[[n[0], 0, 0], a[0]])?;
            env.set_global(G_SELF, oldself);
        }
        Ok(Some([env.vm.globals[0]; 3]))
    }),
};

/// `extresponse_find_handler` (`menu-server/extresponse.qc`): the
/// handler registered for `command` (`netname`, along the `owner`
/// chain from `extresponse_chain`), world when none.
pub(super) const EXTRESPONSE_FIND_HANDLER: Rule = Rule {
    function: "extresponse_find_handler",
    cvar: "sv_rust_extresponse",
    code: 0x374b041685ab244f,
    parms: &[1],
    returns: 1,
    fields: &["netname", "owner"],
    globals: &["extresponse_chain"],
    calls: &[],
    strings: &[],
    run: RuleRun::Acts(|env, a| {
        let mut e = env.global(0);
        while e != 0 {
            let name = env.field(e, 0)?;
            // `EQ_S` compares the texts.
            if env.vm.string(name as i32) == env.vm.string(a[0][0] as i32) {
                break;
            }
            e = env.field(e, 1)?;
        }
        Ok(Some([e, 0, 0]))
    }),
};

/// `world_redirection_think` (`server/world.qc`), each frame: 0 unless a
/// redirection is under way (`redirection_target`, "self" to restart).
/// The first time the server leaves the public list (`sv_public` -2),
/// gives up after 0.6 s and tells everyone; then each second it sends
/// every real client (`self` the loop's client, left where the loop
/// stopped, as the QuakeC does) to reconnect or connect to the target,
/// and quits once the time is up or no one is left. Returns 1 meanwhile.
/// Switched by `sv_rust_world_frame`.
pub(super) const WORLD_REDIRECTION_THINK: Rule = Rule {
    function: "world_redirection_think",
    cvar: "sv_rust_world_frame",
    code: 0x7dc5ff834ed1ea2b,
    parms: &[],
    returns: 1,
    fields: &["flags", "netname"],
    globals: &["redirection_target", "redirection_timeout", "time", "redirection_nextthink", "self", "client_max_count", "cvar_set"],
    calls: &["nextent", "vm_num_for_edict", "clienttype", "print", "stuffcmd", "vm_strcat", "vm_ftos", "localcmd", "print_all"],
    strings: &[
        "",
        "Redirecting: sending connect command to ",
        "\n",
        "self",
        "\ndisconnect; reconnect\n",
        "\ndisconnect; connect ",
        "Redirecting: ",
        " clients left.\n",
        "\nwait; wait; wait; quit\n",
        "sv_public",
        "-2",
        "^3SERVER NOTICE:^7 restarting the server",
        "^3SERVER NOTICE:^7 redirecting everyone to {1}",
    ],
    run: RuleRun::Acts(|env, _| {
        const FLAGS: usize = 0;
        const NETNAME: usize = 1;
        const G_TARGET: usize = 0;
        const G_TIMEOUT: usize = 1;
        const G_TIME: usize = 2;
        const G_NEXTTHINK: usize = 3;
        const G_SELF: usize = 4;
        const G_MAX: usize = 5;
        const G_CVAR_SET: usize = 6;
        const F_NEXTENT: usize = 0;
        const F_NUM: usize = 1;
        const F_CLIENTTYPE: usize = 2;
        const F_PRINT: usize = 3;
        const F_STUFFCMD: usize = 4;
        const F_STRCAT: usize = 5;
        const F_FTOS: usize = 6;
        const F_LOCALCMD: usize = 7;
        const F_PRINT_ALL: usize = 8;
        /// `FLAG_CLIENT`, `VM_CLIENTTYPE_REAL`, `PRINT_INFO`.
        const FLAG_CLIENT: i32 = 8;
        const CLIENTTYPE_REAL: f32 = 1.0;
        const PRINT_INFO: f32 = 1.0;
        let target = |env: &RuleEnv| env.vm.string(env.global(G_TARGET) as i32).to_vec();
        if target(env).is_empty() {
            return Ok(float(0.0));
        }
        if !env.global_true(G_TIMEOUT) {
            let set = env.global(G_CVAR_SET) as usize;
            env.call_function(set, &[env.string(9), env.string(10)])?;
            env.set_global_float(G_TIMEOUT, env.global_float(G_TIME) + 0.6);
            let empty = env.string(0);
            if target(env) == b"self" {
                env.call(F_PRINT_ALL, &[arg(PRINT_INFO), env.string(11), empty, empty, empty])?;
            } else {
                env.call(F_PRINT_ALL, &[arg(PRINT_INFO), env.string(12), [env.global(G_TARGET), 0, 0], empty, empty])?;
            }
        }
        if env.global_float(G_TIME) < env.global_float(G_NEXTTHINK) {
            return Ok(float(1.0));
        }
        env.set_global_float(G_NEXTTHINK, env.global_float(G_TIME) + 1.0);
        let mut found = 0.0f32;
        env.set_global(G_SELF, 0);
        loop {
            let e = env.call(F_NEXTENT, &[ent(env.global(G_SELF))])?[0];
            env.set_global(G_SELF, e);
            if e == 0 || !(f32::from_bits(env.call(F_NUM, &[ent(e)])?[0]) <= env.global_float(G_MAX)) {
                break;
            }
            if rexuiz_game::quakec::bitand(env.field_float(e, FLAGS)?, FLAG_CLIENT) == 0.0 || f32::from_bits(env.call(F_CLIENTTYPE, &[ent(e)])?[0]) != CLIENTTYPE_REAL {
                continue;
            }
            let e = env.global(G_SELF);
            env.call(F_PRINT, &[env.string(1), [env.field(e, NETNAME)?, 0, 0], env.string(2)])?;
            let e = env.global(G_SELF);
            if target(env) == b"self" {
                env.call(F_STUFFCMD, &[ent(e), env.string(4)])?;
            } else {
                let text = env.call(F_STRCAT, &[env.string(5), [env.global(G_TARGET), 0, 0], env.string(2)])?;
                let e = env.global(G_SELF);
                env.call(F_STUFFCMD, &[ent(e), text])?;
            }
            found += 1.0;
        }
        let count = env.call(F_FTOS, &[arg(found)])?;
        env.call(F_PRINT, &[env.string(6), count, env.string(7)])?;
        if env.global_float(G_TIME) > env.global_float(G_TIMEOUT) || found == 0.0 {
            env.call(F_LOCALCMD, &[env.string(8)])?;
        }
        Ok(float(1.0))
    }),
};

/// `world_check_rules_run_out_spawns` (`server/world.qc`): in a team
/// game with team spawns, once a spawn has been used, whether teams have
/// run out of spawns and lives: a team counts while one of its players
/// is alive or a spawn (`info_player_deathmatch`) is its own
/// (`score_team1`..`4` set to 0 or 1). No team left: a draw
/// (`world_check_rules_equality`); one left: the others' team scores
/// (both fields) lose 1000 (teams allowed, `team1`..`4` >= 0) and it
/// wins (`world_winners_add`). Returns whether the match is over.
/// Switched by `sv_rust_check_rules`, as the next two.
pub(super) const WORLD_CHECK_RULES_RUN_OUT_SPAWNS: Rule = Rule {
    function: "world_check_rules_run_out_spawns",
    cvar: "sv_rust_check_rules",
    code: 0xd4711eb8012ac748,
    parms: &[],
    returns: 1,
    fields: &["flags", "classname", "deadflag", "team"],
    globals: &["team_teams", "spawn_have_team_spawns", "spawn_has_been_used", "score_team1", "score_team2", "score_team3", "score_team4", "client_max_count", "DEAD_NO", "world_check_rules_equality", "team1", "team2", "team3", "team4"],
    calls: &["nextent", "vm_num_for_edict", "find", "world_winners_clear", "team_teams_allowed", "score_team_add_to", "world_winners_add"],
    strings: &["info_player_deathmatch"],
    run: RuleRun::Acts(|env, _| {
        const FLAGS: usize = 0;
        const CLASSNAME: usize = 1;
        const DEADFLAG: usize = 2;
        const TEAM: usize = 3;
        const G_TEAMS: usize = 0;
        const G_TEAM_SPAWNS: usize = 1;
        const G_USED: usize = 2;
        const G_SCORE_TEAM1: usize = 3;
        const G_MAX: usize = 7;
        const G_DEAD_NO: usize = 8;
        const G_EQUALITY: usize = 9;
        const G_TEAM1: usize = 10;
        const F_NEXTENT: usize = 0;
        const F_NUM: usize = 1;
        const F_FIND: usize = 2;
        const F_WINNERS_CLEAR: usize = 3;
        const F_TEAMS_ALLOWED: usize = 4;
        const F_TEAM_ADD_TO: usize = 5;
        const F_WINNERS_ADD: usize = 6;
        /// `COLOR_TEAM1`..`4`, in the order of `score_team1`..`4`.
        const COLORS: [f32; 4] = [5.0, 14.0, 13.0, 10.0];
        /// `SCORE_TEAM_FIELDS_MAX`; a lost team's penalty.
        const TEAM_FIELDS: f32 = 2.0;
        const PENALTY: f32 = -1000.0;
        if !env.global_true(G_TEAMS) || !env.global_true(G_TEAM_SPAWNS) {
            return Ok(float(0.0));
        }
        if !env.global_true(G_USED) {
            return Ok(float(0.0));
        }
        for i in (0..4).rev() {
            env.set_global_float(G_SCORE_TEAM1 + i, 0.0);
        }
        // The first of the four teams `e` is in counts.
        let count = |env: &mut RuleEnv, e: u32| -> anyhow::Result<()> {
            let team = env.field_float(e, TEAM)?;
            if let Some(i) = COLORS.iter().position(|&c| team == c) {
                env.set_global_float(G_SCORE_TEAM1 + i, 1.0);
            }
            Ok(())
        };
        let mut e = 0;
        loop {
            e = super::antilag::next_player(env, e, (FLAGS, CLASSNAME), (F_NEXTENT, F_NUM), G_MAX)?;
            if e == 0 {
                break;
            }
            if env.field_float(e, DEADFLAG)? == env.global_float(G_DEAD_NO) {
                count(env, e)?;
            }
        }
        let mut e = 0;
        loop {
            e = env.call(F_FIND, &[ent(e), [env.field_ofs(CLASSNAME), 0, 0], env.string(0)])?[0];
            if e == 0 {
                break;
            }
            count(env, e)?;
        }
        env.call(F_WINNERS_CLEAR, &[])?;
        let left = |env: &RuleEnv| (0..4).fold(0.0, |n, i| n + env.global_float(G_SCORE_TEAM1 + i));
        if left(env) == 0.0 {
            env.set_global_float(G_EQUALITY, 1.0);
            return Ok(float(1.0));
        }
        if left(env) != 1.0 {
            return Ok(float(0.0));
        }
        let mut t = 0.0;
        for (i, &c) in COLORS.iter().enumerate() {
            if env.global_true(G_SCORE_TEAM1 + i) {
                t = c;
            }
        }
        env.call(F_TEAMS_ALLOWED, &[ent(0)])?;
        let mut field = 0.0f32;
        while field < TEAM_FIELDS {
            for (i, &c) in COLORS.iter().enumerate() {
                if t != c && env.global_float(G_TEAM1 + i) >= 0.0 {
                    env.call(F_TEAM_ADD_TO, &[arg(c), arg(field), arg(PENALTY)])?;
                }
            }
            field += 1.0;
        }
        env.call(F_WINNERS_ADD, &[[env.field_ofs(TEAM), 0, 0], arg(t)])?;
        Ok(float(1.0))
    }),
};

/// `plugin_winning_condition` (`server/plugin.qh`), the default when no
/// mode sets its own: over when teams ran out of spawns
/// (`world_check_rules_run_out_spawns`, announced to everyone), else
/// `score_winning_condition(fraglimit, _leadlimit)`.
pub(super) const PLUGIN_WINNING_CONDITION: Rule = Rule {
    function: "plugin_winning_condition",
    cvar: "sv_rust_check_rules",
    code: 0x72b8df687d9d29a6,
    parms: &[1, 1],
    returns: 1,
    fields: &[],
    globals: &[],
    calls: &["world_check_rules_run_out_spawns", "bprint", "score_winning_condition"],
    strings: &["Hey! Someone ran out of spawns!\n"],
    run: RuleRun::Acts(|env, a| {
        if Vm::truth(env.call(0, &[])?[0]) {
            env.call(1, &[env.string(0)])?;
            return Ok(float(1.0));
        }
        Ok(Some([env.call(2, &[a[0], a[1]])?[0], 0, 0]))
    }),
};

/// `plugin_score_winning_condition_countdown` (`server/plugin.qh`), the
/// default: the announcer's "3, 2, 1 frags left" to everyone.
pub(super) const PLUGIN_SCORE_WINNING_CONDITION_COUNTDOWN: Rule = Rule {
    function: "plugin_score_winning_condition_countdown",
    cvar: "sv_rust_check_rules",
    code: 0xd52478a62d88dc83,
    parms: &[1],
    returns: 0,
    fields: &[],
    globals: &[],
    calls: &["sound_play2all"],
    strings: &["announcer/robotic/1fragleft.wav", "announcer/robotic/2fragsleft.wav", "announcer/robotic/3fragsleft.wav"],
    run: RuleRun::Acts(|env, a| {
        let left = f32::from_bits(a[0][0]);
        if let Some(k) = [1.0, 2.0, 3.0].iter().position(|&n| left == n) {
            env.call(0, &[env.string(k)])?;
        }
        Ok(Some([env.vm.globals[0]; 3]))
    }),
};

/// `vector(entity wz, vector v) warpzone_transform_origin_stub` and its
/// `untransform` twin (`server/warpzone.qc`): with no warp zones
/// loaded, a point carried through one stays where it is. Switched by
/// `sv_rust_warpzone`, as the rest of this group.
pub(super) const WARPZONE_TRANSFORM_ORIGIN_STUB: Rule = Rule {
    function: "warpzone_transform_origin_stub",
    cvar: "sv_rust_warpzone",
    code: 0x67e86aee465fade3,
    parms: &[1, 3],
    returns: 3,
    fields: &[],
    globals: &[],
    calls: &[],
    strings: &[],
    run: RuleRun::Acts(|_, a| Ok(Some(a[1]))),
};

/// See [`WARPZONE_TRANSFORM_ORIGIN_STUB`].
pub(super) const WARPZONE_UNTRANSFORM_ORIGIN_STUB: Rule = Rule {
    function: "warpzone_untransform_origin_stub",
    ..WARPZONE_TRANSFORM_ORIGIN_STUB
};

/// `warpzone_nearest_point_on_box(mi, ma, org)` (`server/warpzone.qc`):
/// the point of the box `mi`..`ma` nearest to `org` (each coordinate
/// bounded, as the `bound` builtin).
pub(super) const WARPZONE_NEAREST_POINT_ON_BOX: Rule = Rule {
    function: "warpzone_nearest_point_on_box",
    cvar: "sv_rust_warpzone",
    code: 0x66136e6e3de1713a,
    parms: &[3, 3, 3],
    returns: 3,
    fields: &[],
    globals: &[],
    calls: &[],
    strings: &[],
    run: RuleRun::Acts(|_, a| {
        let [mi, ma, org] = [a[0], a[1], a[2]].map(|v| v.map(f32::from_bits));
        Ok(Some(vec3(std::array::from_fn(|i| rexuiz_game::quakec::bound(mi[i], org[i], ma[i])))))
    }),
};

/// `entity(vector org, float rad, float needlineofsight)
/// warpzone_find_radius_stub` (`server/warpzone.qc`): with no warp
/// zones, `findradius(org, rad)`, each found entity told its nearest
/// point to `org` (`warpzone_findradius_nearest`) and the way there
/// (`warpzone_findradius_dist`).
pub(super) const WARPZONE_FIND_RADIUS_STUB: Rule = Rule {
    function: "warpzone_find_radius_stub",
    cvar: "sv_rust_warpzone",
    code: 0xb813f343b5d377f3,
    parms: &[3, 1, 1],
    returns: 1,
    fields: &["warpzone_findradius_nearest", "origin", "mins", "maxs", "warpzone_findradius_dist", "chain"],
    globals: &[],
    calls: &["findradius", "warpzone_nearest_point_on_box"],
    strings: &[],
    run: RuleRun::Acts(|env, a| {
        const NEAREST: usize = 0;
        const ORIGIN: usize = 1;
        const MINS: usize = 2;
        const MAXS: usize = 3;
        const DIST: usize = 4;
        const CHAIN: usize = 5;
        let org = a[0].map(f32::from_bits);
        let list = env.call(0, &[a[0], a[1]])?[0];
        let mut e = list;
        while e != 0 {
            let (origin, mins, maxs) = (env.field_vec(e, ORIGIN)?, env.field_vec(e, MINS)?, env.field_vec(e, MAXS)?);
            let nearest = env.call(1, &[vec3(add(origin, mins)), vec3(add(origin, maxs)), a[0]])?;
            env.set_field_vec(e, NEAREST, nearest.map(f32::from_bits))?;
            let dist = sub(env.field_vec(e, NEAREST)?, org);
            env.set_field_vec(e, DIST, dist)?;
            e = env.field(e, CHAIN)?;
        }
        Ok(Some([list, 0, 0]))
    }),
};

/// `warpzone_trace_toss_trough_zone_stub(e, forent, toss_frametime,
/// toss_count, zone, cb)` (`server/warpzone.qc`): with no warp zones,
/// `trace_toss`, the callback `cb` (if any) told the whole path, and the
/// speed at its end (`warpzone_trace_toss_velocity`: `e`'s, less gravity
/// over the time `self` would take, the QuakeC's own mix of `e` and
/// `self`).
pub(super) const WARPZONE_TRACE_TOSS_TROUGH_ZONE_STUB: Rule = Rule {
    function: "warpzone_trace_toss_trough_zone_stub",
    cvar: "sv_rust_warpzone",
    code: 0x9fd31038c6fe0d1e,
    parms: &[1, 1, 1, 1, 1, 1],
    returns: 0,
    fields: &["origin", "velocity"],
    globals: &["trace_endpos", "warpzone_trace_toss_velocity", "self", "sv_gravity"],
    calls: &["trace_toss"],
    strings: &[],
    run: RuleRun::Acts(|env, a| {
        const ORIGIN: usize = 0;
        const VELOCITY: usize = 1;
        const G_ENDPOS: usize = 0;
        const G_TOSS_VELOCITY: usize = 1;
        const G_SELF: usize = 2;
        const G_GRAVITY: usize = 3;
        let e = a[0][0];
        env.call(0, &[a[0], a[1], a[2], a[3]])?;
        let cb = a[5][0];
        if Vm::truth(cb) {
            let (origin, endpos) = (env.field_vector(e, ORIGIN)?, vec3(env.global_vec(G_ENDPOS)));
            env.call_function(cb as usize, &[origin, endpos, endpos])?;
        }
        let velocity = env.field_vec(e, VELOCITY)?;
        env.set_global_vec(G_TOSS_VELOCITY, velocity);
        let me = env.global(G_SELF);
        let way = vlen(sub(env.global_vec(G_ENDPOS), env.field_vec(me, ORIGIN)?));
        let speed = vlen(env.field_vec(me, VELOCITY)?);
        let mut v = env.global_vec(G_TOSS_VELOCITY);
        v[2] -= env.global_float(G_GRAVITY) * qdiv(way, speed);
        env.set_global_vec(G_TOSS_VELOCITY, v);
        Ok(Some([env.vm.globals[0]; 3]))
    }),
};

/// `game_status_set(status, delay, arg1, arg2, arg3)`
/// (`server/game/status.qc`): the game's status line (`game_status`,
/// spawned on first use) set to `status` with its arguments for `delay`
/// seconds and one more. On RM servers it is printed big to everyone
/// instead (`rm_bigprint_all`, after a blank one; the first line and the
/// rest apart, split where the raw `status` has its first newline),
/// unless the same status and first two arguments already show long
/// enough; elsewhere it is sent to the clients (`game_status_send`;
/// `SendFlags` 1 for a new text, 2 for the time). The strings are zoned
/// as the QuakeC does; `!=` compares their texts. Switched by
/// `sv_rust_game_status`, as `GameStatus_Think`.
pub(super) const GAME_STATUS_SET: Rule = Rule {
    function: "game_status_set",
    cvar: "sv_rust_game_status",
    code: 0x8cc1f53c6a1e088a,
    parms: &[1, 1, 1, 1, 1],
    returns: 0,
    fields: &["message", "nextthink", "target", "target2", "target3", "think", "SendFlags", "alpha"],
    globals: &["rm_active", "game_status", "time"],
    calls: &[
        "vm_strstrofs",
        "print_text_prepare",
        "rm_bigprint_all",
        "vm_substring",
        "str_unzone_ifneeded",
        "str_zone_ifneeded",
        "GameStatus_Think",
        "spawn",
        "net_link_entity",
        "game_status_send",
    ],
    strings: &["\n", " ", ""],
    run: RuleRun::Acts(game_status_set),
};

fn game_status_set(env: &mut RuleEnv, a: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    const MESSAGE: usize = 0;
    const NEXTTHINK: usize = 1;
    const TARGET: usize = 2;
    const THINK: usize = 5;
    const SENDFLAGS: usize = 6;
    const ALPHA: usize = 7;
    const G_RM: usize = 0;
    const G_STATUS: usize = 1;
    const G_TIME: usize = 2;
    const F_STRSTROFS: usize = 0;
    const F_PREPARE: usize = 1;
    const F_BIGPRINT: usize = 2;
    const F_SUBSTRING: usize = 3;
    const F_UNZONE: usize = 4;
    const F_ZONE: usize = 5;
    const F_THINK: usize = 6;
    const F_SPAWN: usize = 7;
    const F_LINK: usize = 8;
    const F_SEND: usize = 9;
    let mut status = a[0][0];
    let delay = f32::from_bits(a[1][0]);
    let args = [a[2][0], a[3][0], a[4][0]];
    let differs = |env: &RuleEnv, x: u32, y: u32| env.vm.string(x as i32) != env.vm.string(y as i32);
    // The new text and arguments stored, the old ones unzoned.
    let store = |env: &mut RuleEnv, status: u32| -> anyhow::Result<()> {
        let gs = env.global(G_STATUS);
        let old = env.field(gs, MESSAGE)?;
        env.call(F_UNZONE, &[[old, 0, 0]])?;
        let zoned = env.call(F_ZONE, &[[status, 0, 0]])?[0];
        env.set_field(gs, MESSAGE, zoned)?;
        for i in 0..3 {
            let old = env.field(env.global(G_STATUS), TARGET + i)?;
            env.call(F_UNZONE, &[[old, 0, 0]])?;
        }
        for (i, arg) in args.iter().enumerate() {
            let zoned = env.call(F_ZONE, &[[*arg, 0, 0]])?[0];
            let gs = env.global(G_STATUS);
            env.set_field(gs, TARGET + i, zoned)?;
        }
        Ok(())
    };
    if env.global_true(G_RM) {
        let gs = env.global(G_STATUS);
        let show = gs == 0
            || differs(env, env.field(gs, MESSAGE)?, status)
            || env.field_float(gs, NEXTTHINK)? + 1.0 < env.global_float(G_TIME) + delay
            || differs(env, env.field(gs, TARGET)?, args[0])
            || differs(env, env.field(gs, TARGET + 1)?, args[1]);
        if show {
            let split = f32::from_bits(env.call(F_STRSTROFS, &[[status, 0, 0], env.string(0), arg(0.0)])?[0]);
            status = env.call(F_PREPARE, &[[status, 0, 0], [args[0], 0, 0], [args[1], 0, 0], [args[2], 0, 0]])?[0];
            env.call(F_BIGPRINT, &[env.string(1), env.string(1), arg(delay)])?;
            if split >= 0.0 {
                let first = env.call(F_SUBSTRING, &[[status, 0, 0], arg(0.0), arg(split)])?;
                let rest = env.call(F_SUBSTRING, &[[status, 0, 0], arg(split + 1.0), arg(-1.0)])?;
                env.call(F_BIGPRINT, &[[first[0], 0, 0], [rest[0], 0, 0], arg(delay)])?;
            } else {
                env.call(F_BIGPRINT, &[[status, 0, 0], env.string(2), arg(delay)])?;
            }
            if env.global(G_STATUS) == 0 {
                let e = env.call(F_SPAWN, &[])?[0];
                env.set_global(G_STATUS, e);
            }
            store(env, status)?;
            let gs = env.global(G_STATUS);
            env.set_field_float(gs, NEXTTHINK, env.global_float(G_TIME) + delay)?;
            env.set_field(gs, THINK, env.function(F_THINK))?;
        }
        return Ok(Some([env.vm.globals[0]; 3]));
    }
    if env.global(G_STATUS) == 0 {
        let e = env.call(F_SPAWN, &[])?[0];
        env.set_global(G_STATUS, e);
        env.call(F_LINK, &[ent(e), arg(0.0), arg(0.0), [env.function(F_SEND), 0, 0]])?;
    }
    let gs = env.global(G_STATUS);
    if differs(env, env.field(gs, MESSAGE)?, status) || differs(env, env.field(gs, TARGET)?, args[0]) || differs(env, env.field(gs, TARGET + 1)?, args[1]) {
        store(env, status)?;
        let gs = env.global(G_STATUS);
        let flags = bitor(env.field_float(gs, SENDFLAGS)?, 1);
        env.set_field_float(gs, SENDFLAGS, flags)?;
    }
    let gs = env.global(G_STATUS);
    env.set_field_float(gs, ALPHA, delay + 1.0)?;
    env.set_field_float(gs, NEXTTHINK, env.global_float(G_TIME) + delay + 1.0)?;
    env.set_field(gs, THINK, env.function(F_THINK))?;
    let flags = bitor(env.field_float(gs, SENDFLAGS)?, 2);
    env.set_field_float(gs, SENDFLAGS, flags)?;
    Ok(Some([env.vm.globals[0]; 3]))
}

/// `game_status_think` (`GameStatus_Think`, `server/game/status.qc`):
/// the status line `self` timed out: its text unzoned, the entity gone
/// and `game_status` cleared. Switched by `sv_rust_game_status`.
pub(super) const GAME_STATUS_THINK: Rule = Rule {
    function: "GameStatus_Think",
    cvar: "sv_rust_game_status",
    code: 0x8fe31a7c762d4bff,
    parms: &[],
    returns: 0,
    fields: &["message"],
    globals: &["self", "game_status"],
    calls: &["str_unzone_ifneeded", "remove"],
    strings: &[],
    run: RuleRun::Acts(|env, _| {
        let me = env.global(0);
        let message = env.field(me, 0)?;
        env.call(0, &[[message, 0, 0]])?;
        env.call(1, &[ent(me)])?;
        env.set_global(1, 0);
        Ok(Some([env.vm.globals[0]; 3]))
    }),
};
