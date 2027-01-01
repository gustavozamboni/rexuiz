//! The world's setup and teardown (`server/world.qc`): its static and
//! dynamic inits (each part's init in the QuakeC's order, the cached
//! cvars), a reset of every entity and player (a match or round
//! restart), the server's shutdown (persistent data saved once), a
//! restored save game, the restart asked after too long a run, and the
//! wait for the local client. Switched by `sv_rust_world_setup`.
//!
//! Compatibility kept from the QuakeC as compiled:
//! - the reset walks the entities through the `self` global, which each
//!   `reset` or `reset2` may change: the walk goes on from whatever
//!   `self` holds after the call;
//! - the client loops stop at the first entity past `client_max_count`
//!   (`num_for_edict`), as the `CLIENT_FOR_EACH` macros do.

use super::{arg, ent};
use crate::vm::{Rule, RuleEnv, RuleRun, Vm};
use rexuiz_game::quakec::bitand;

/// A void function's result: the return slot left as it is.
fn void(env: &RuleEnv) -> anyhow::Result<Option<[u32; 3]>> {
    Ok(Some([env.vm.globals[0]; 3]))
}

/// A float result of a call.
fn f(v: [u32; 3]) -> f32 {
    f32::from_bits(v[0])
}

/// `VM_CLIENTTYPE_NOTACLIENT` and `VM_CLIENTTYPE_REAL`.
const CLIENTTYPE_NOTACLIENT: f32 = 3.0;
const CLIENTTYPE_REAL: f32 = 1.0;
/// `PRINT_INFO`.
const PRINT_INFO: f32 = 1.0;
/// `FLAG_CLIENT`.
const FLAG_CLIENT: i32 = 8;

/// Calls `calls[k]` with no arguments for each `k` in order.
fn call_each(env: &mut RuleEnv, ks: std::ops::Range<usize>) -> anyhow::Result<()> {
    for k in ks {
        env.call(k, &[])?;
    }
    Ok(())
}

/// `void(void) world_static_init`: the inits run once per server start,
/// in the QuakeC's order: `world_dedicated` from `_sv_init`; the
/// match's start delay (`g_start_delay`) outside warmup; the vote, UDP,
/// report and timeout parts outside a campaign.
pub(super) const WORLD_STATIC_INIT: Rule = Rule {
    function: "world_static_init",
    cvar: "sv_rust_world_setup",
    code: 0x76f16ed27808dc5f,
    parms: &[],
    returns: 0,
    fields: &[],
    globals: &["world_dedicated", "warmup_active", "map_starttime", "g_campaign"],
    calls: &[
        "vm_cvar", "cvar",
        // 2..6: before the start delay.
        "minstagib_init", "weapon_extra_init", "item_init", "warmup_init",
        // 6..17: after it.
        "rune_init", "walkietalkie_init", "akimbo_init", "hat_init", "Radio_Init", "badass_init", "damage_indicator_init", "monster_monsters_init", "warpzone_init", "weapon_selectable_init", "weapon_two_weapons_init",
        // 17..22: outside a campaign.
        "game_type_vote_init", "udp_chat_init", "udp_punch_hole_init", "report_init", "timeout_init",
        // 22..40: the rest.
        "sysinfo_init", "footsteps_init", "jetpack_init", "laser_init", "teleport_init", "casing_init", "warfog_init", "hint_init", "ability_init", "voip_init", "damage_score_init", "weapon_score_init", "IP2C_InitSV", "cheat_init", "soulmates_init", "pin_init", "handover_init", "stat_init",
    ],
    strings: &["_sv_init", "g_start_delay"],
    run: RuleRun::Acts(|env, _| {
        let dedicated = env.call(0, &[env.string(0)])?;
        env.set_global(0, dedicated[0]);
        call_each(env, 2..6)?;
        if !Vm::truth(env.global(1)) {
            let delay = env.call(1, &[env.string(1)])?;
            env.set_global(2, delay[0]);
        }
        call_each(env, 6..17)?;
        if !Vm::truth(env.global(3)) {
            call_each(env, 17..22)?;
        }
        call_each(env, 22..40)?;
        void(env)
    }),
};

/// `void(void) world_dynamic_init`: the inits run at each map start (and
/// on a restored save game), in the QuakeC's order: the fall and lava
/// damage cvars cached, each part's init, the hook's without its
/// offhand default (`hook_init(FALSE)`), `slowmo_factor` from
/// `g_slowmo`.
pub(super) const WORLD_DYNAMIC_INIT: Rule = Rule {
    function: "world_dynamic_init",
    cvar: "sv_rust_world_setup",
    code: 0x774fe81d93cefed3,
    parms: &[],
    returns: 0,
    fields: &[],
    globals: &["g_balance_falldamage_deadminspeed", "g_balance_falldamage_factor", "g_balance_falldamage_minspeed", "g_balance_falldamage_maxdamage", "g_lava_damage_factor", "g_lava_fire_factor", "g_lava_fire_time", "slowmo_factor"],
    calls: &[
        "cvar",
        // 1..10: before the hook.
        "weapon_init", "damage_init", "fire_init", "physics_init", "bot_init", "spawn_init", "client_initialize", "spectator_init", "team_init",
        "hook_init",
        // 11..22: after it.
        "turret_readcvars", "marker_Init", "vote_init", "push_init", "player_init", "backpack_init", "pinata_init", "chat_init", "announce_init", "waypoint_init", "player_info_init",
    ],
    strings: &["g_balance_falldamage_deadminspeed", "g_balance_falldamage_factor", "g_balance_falldamage_minspeed", "g_balance_falldamage_maxdamage", "g_lava_damage_factor", "g_lava_fire_factor", "g_lava_fire_time", "g_slowmo"],
    run: RuleRun::Acts(|env, _| {
        for k in 0..7 {
            let v = env.call(0, &[env.string(k)])?;
            env.set_global(k, v[0]);
        }
        call_each(env, 1..10)?;
        env.call(10, &[arg(0.0)])?;
        call_each(env, 11..22)?;
        let v = env.call(0, &[env.string(7)])?;
        env.set_global(7, v[0]);
        void(env)
    }),
};

/// `void(void) world_end_of_time`: the server asks for a restart (told
/// to everyone) when its time runs too far for float precision.
pub(super) const WORLD_END_OF_TIME: Rule = Rule {
    function: "world_end_of_time",
    cvar: "sv_rust_world_setup",
    code: 0xcd5c816c803c549,
    parms: &[],
    returns: 0,
    fields: &[],
    globals: &[],
    calls: &["print_all", "localcmd"],
    strings: &["The server has been running for too long. Restart required", "", "\nrestart\n"],
    run: RuleRun::Acts(|env, _| {
        let empty = env.string(1);
        env.call(0, &[arg(PRINT_INFO), env.string(0), empty, empty, empty])?;
        env.call(1, &[env.string(2)])?;
        void(env)
    }),
};

/// The next client slot after `e` (`CLIENT_FOR_EACH`): `nextent`, while
/// its number is at most `client_max_count`; 0 past them.
fn next_client(env: &mut RuleEnv, nextent: usize, num: usize, max_global: usize, e: u32) -> anyhow::Result<u32> {
    let n = env.call(nextent, &[ent(e)])?[0];
    if n == 0 {
        return Ok(0);
    }
    if f(env.call(num, &[ent(n)])?) <= env.global_float(max_global) {
        Ok(n)
    } else {
        Ok(0)
    }
}

/// `void(void) world_wait_local_client`: each frame until the listen
/// server's own client (`netaddress` "local") is connected: its setup
/// commands sent (`client_send_stuff`), then this waiting entity
/// removed.
pub(super) const WORLD_WAIT_LOCAL_CLIENT: Rule = Rule {
    function: "world_wait_local_client",
    cvar: "sv_rust_world_setup",
    code: 0x28cb8bc4e3818a2e,
    parms: &[],
    returns: 0,
    fields: &["flags", "netaddress", "nextthink"],
    globals: &["self", "client_max_count", "time"],
    calls: &["nextent", "vm_num_for_edict", "clienttype", "client_send_stuff", "remove"],
    strings: &["local"],
    run: RuleRun::Acts(|env, _| {
        let mut e = 0;
        loop {
            e = next_client(env, 0, 1, 1, e)?;
            if e == 0 {
                break;
            }
            if bitand(env.field_float(e, 0)?, FLAG_CLIENT) == 0.0 {
                continue;
            }
            if f(env.call(2, &[ent(e)])?) != CLIENTTYPE_REAL {
                continue;
            }
            let address = env.field(e, 1)?;
            if env.vm.string(address as i32) == env.vm.string(env.string(0)[0] as i32) {
                env.call(3, &[ent(e)])?;
                env.call(4, &[ent(env.global(0))])?;
                return void(env);
            }
        }
        let me = env.global(0);
        if me == 0 {
            return Ok(None);
        }
        env.set_field(me, 2, env.global(2))?;
        void(env)
    }),
};

/// `void(void) RestoreGame`: a loaded save game: the database, map
/// information and map list restored, the dynamic inits again, the
/// DLCs reloaded when not all ready, the single player game type, and
/// an entity waiting for the local client (`world_wait_local_client`).
pub(super) const RESTORE_GAME: Rule = Rule {
    function: "RestoreGame",
    cvar: "sv_rust_world_setup",
    code: 0x55cdc2af57ef3f73,
    parms: &[],
    returns: 0,
    fields: &["nextthink", "think"],
    globals: &["time"],
    calls: &["db_init", "map_info_on_restore", "map_list_on_restore", "world_dynamic_init", "dlc_ready_all", "dlc_reload", "game_type_from_name", "game_type_switch", "game_type_readcvars", "spawn", "world_wait_local_client"],
    strings: &["single"],
    run: RuleRun::Acts(|env, _| {
        call_each(env, 0..4)?;
        if !Vm::truth(env.call(4, &[])?[0]) {
            env.call(5, &[])?;
        }
        let t = env.call(6, &[env.string(0)])?;
        env.call(7, &[t])?;
        env.call(8, &[])?;
        let e = env.call(9, &[])?[0];
        env.set_field(e, 0, env.global(0))?;
        env.set_field(e, 1, env.function(10))?;
        void(env)
    }),
};

/// `void(void) SV_Shutdown`: the engine's last call before the progs
/// exit, once (`map_finished` 2): the DLCs finished; with the world
/// initialized, bans, bots, map information, info messages, the modes,
/// the database, the campaign and temporary cvars saved or put back
/// (told on the console); a note when the world never initialized;
/// `require_spawnfunc_prefix` cleared.
pub(super) const SV_SHUTDOWN: Rule = Rule {
    function: "SV_Shutdown",
    cvar: "sv_rust_world_setup",
    code: 0xb99283486a5e6e01,
    parms: &[],
    returns: 0,
    fields: &[],
    globals: &["map_finished", "world_initialized", "require_spawnfunc_prefix"],
    calls: &["dlc_finish", "ban_save", "print", "bot_endgame", "map_info_shutdown", "infomessages_shutdown", "plugin_chain_shutdown", "db_shutdown", "campaign_restart", "cvar_settemp_restore"],
    strings: &["done!\n", "Saving persistent data...\n", "NOTE: crashed before even initializing the world, not saving persistent data\n"],
    run: RuleRun::Acts(|env, _| {
        if env.global_float(0) > 1.0 {
            return void(env);
        }
        env.call(0, &[])?;
        env.set_global_float(0, 2.0);
        if env.global_float(1) > 0.0 {
            env.set_global_float(1, 0.0);
            env.call(1, &[])?;
            env.call(2, &[env.string(0)])?;
            call_each(env, 3..7)?;
            env.call(2, &[env.string(1)])?;
            call_each(env, 7..10)?;
        } else if env.global_float(1) == 0.0 {
            env.call(2, &[env.string(2)])?;
        }
        env.set_global_float(2, 0.0);
        void(env)
    }),
};

/// `void(float dorespawn) world_reset`: a match or round restart: the
/// modes' reset first; every non-client entity's `reset` (or its saved
/// team back without one), then every non-client entity's `reset2`;
/// with `dorespawn`, each player stopped, its kill count cleared and
/// respawned (`PutClientInServer`). `self` is put back.
pub(super) const WORLD_RESET: Rule = Rule {
    function: "world_reset",
    cvar: "sv_rust_world_setup",
    code: 0x914e37f29b166984,
    parms: &[1],
    returns: 0,
    fields: &["reset", "team_saved", "team", "reset2", "flags", "classname", "killcount", "velocity", "avelocity", "movement"],
    globals: &["self", "client_max_count"],
    calls: &["plugin_world_reset", "nextent", "clienttype", "vm_num_for_edict", "PutClientInServer"],
    strings: &["player"],
    run: RuleRun::Acts(|env, a| {
        const RESET: usize = 0;
        const TEAM_SAVED: usize = 1;
        const TEAM: usize = 2;
        const RESET2: usize = 3;
        let old = env.global(0);
        env.call(0, &[])?;
        // The two walks over the non-client entities, `self` the cursor.
        for pass in 0..2 {
            env.set_global(0, 0);
            loop {
                let next = env.call(1, &[ent(env.global(0))])?[0];
                env.set_global(0, next);
                if next == 0 {
                    break;
                }
                if f(env.call(2, &[ent(next)])?) != CLIENTTYPE_NOTACLIENT {
                    continue;
                }
                let hook = env.field(next, if pass == 0 { RESET } else { RESET2 })?;
                if Vm::truth(hook) {
                    env.call_function(hook as usize, &[])?;
                    continue;
                }
                if pass == 0 && env.field_true(next, TEAM_SAVED)? {
                    let team = env.field(next, TEAM_SAVED)?;
                    env.set_field(next, TEAM, team)?;
                }
            }
        }
        if Vm::truth(a[0][0]) {
            env.set_global(0, 0);
            loop {
                let next = next_client(env, 1, 3, 1, env.global(0))?;
                // The cursor holds `nextent`'s entity even past the
                // clients, as the macro's assignment does.
                if next == 0 {
                    break;
                }
                env.set_global(0, next);
                if bitand(env.field_float(next, 4)?, FLAG_CLIENT) == 0.0 {
                    continue;
                }
                let class = env.field(next, 5)?;
                if env.vm.string(class as i32) != env.vm.string(env.string(0)[0] as i32) {
                    continue;
                }
                env.set_field_float(next, 6, 0.0)?;
                env.set_field_vec(next, 7, [0.0; 3])?;
                env.set_field_vec(next, 8, [0.0; 3])?;
                env.set_field_vec(next, 9, [0.0; 3])?;
                env.call(4, &[])?;
            }
        }
        env.set_global(0, old);
        void(env)
    }),
};
