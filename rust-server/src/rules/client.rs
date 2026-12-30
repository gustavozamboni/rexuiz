//! Small client helpers (`server/client.qc`, `server/thirdview.qc`,
//! `server/spectator.qc`, `server/player/body.qc`), switched by
//! `sv_rust_client_helpers`, and the respawn and spawn point helpers
//! (`server/player.qc`, `server/spawn.qc`), switched by `sv_rust_spawn`.

use super::{arg, ent};
use crate::vm::{Rule, RuleRun};

/// A void rule's return: the QuakeC's `OFS_RETURN` left as it was.
macro_rules! void {
    ($env:expr) => {
        Ok(Some([$env.vm.globals[0]; 3]))
    };
}

/// `client_check_spectator_block` (`server/client.qc`): a spectator or
/// observer `self` kicked (told, then dropped) once it has watched
/// longer than `g_maxplayers_spectator_blocktime`. Switched by
/// `sv_rust_client_helpers`.
pub(super) const CLIENT_CHECK_SPECTATOR_BLOCK: Rule = Rule {
    function: "client_check_spectator_block",
    cvar: "sv_rust_client_helpers",
    code: 0xbac46d97fe1b3ddd,
    parms: &[],
    returns: 0,
    fields: &["classname", "spectatortime"],
    globals: &["self", "g_maxplayers_spectator_blocktime", "time"],
    calls: &["vm_sprint", "dropclient"],
    strings: &["^7You were kicked from the server because you are spectator and spectators aren't allowed at the moment.\n"],
    run: RuleRun::Acts(|env, _| {
        let me = env.global(0);
        if env.field_is(me, 0, b"spectator")? || env.field_is(me, 0, b"observer")? {
            if env.global_float(2) > env.field_float(me, 1)? + env.global_float(1) {
                env.call(0, &[ent(me), env.string(0)])?;
                let me = env.global(0);
                env.call(1, &[ent(me)])?;
            }
        }
        void!(env)
    }),
};

/// `thirdview_set(pl, t, back, up)` (`server/thirdview.qc`): player
/// `pl`'s view put behind (`back`) and above (`up`) it for `t` seconds,
/// sent to its client only (`weapon_model_customize`) by an entity
/// linked for that long (`thirdview_send`). Switched by
/// `sv_rust_client_helpers`.
pub(super) const THIRDVIEW_SET: Rule = Rule {
    function: "thirdview_set",
    cvar: "sv_rust_client_helpers",
    code: 0xafdf086272070210,
    parms: &[1, 1, 1, 1],
    returns: 0,
    fields: &["cnt", "owner", "delay", "customizeentityforclient", "view_ofs"],
    globals: &["time"],
    calls: &["spawn", "weapon_model_customize", "net_link_entity", "thirdview_send"],
    strings: &[],
    run: RuleRun::Acts(|env, a| {
        let e = env.call(0, &[])?[0];
        env.set_field_float(e, 0, env.global_float(0))?;
        env.set_field(e, 1, a[0][0])?;
        env.set_field(e, 2, a[1][0])?;
        env.set_field(e, 3, env.function(1))?;
        let mut view_ofs = env.field_vector(e, 4)?;
        view_ofs[0] = a[2][0];
        view_ofs[1] = a[3][0];
        env.set_field_vec(e, 4, view_ofs.map(f32::from_bits))?;
        env.call(2, &[ent(e), arg(0.0), a[1], [env.function(3), 0, 0]])?;
        void!(env)
    }),
};

/// `thirdview_send(to, f)` (`server/thirdview.qc`): the third-person
/// view entity `self` sent: its offsets (shorts) and the time it still
/// lasts (a coordinate). Returns `TRUE`. Switched by
/// `sv_rust_client_helpers`.
pub(super) const THIRDVIEW_SEND: Rule = Rule {
    function: "thirdview_send",
    cvar: "sv_rust_client_helpers",
    code: 0x31578a5e8beb59a1,
    parms: &[1, 1],
    returns: 1,
    fields: &["view_ofs", "delay", "cnt"],
    globals: &["self", "MSG_ENTITY", "time"],
    calls: &["vm_WriteByte", "vm_WriteShort", "vm_WriteCoord"],
    strings: &[],
    run: RuleRun::Acts(|env, _| {
        /// `NET_CSQC_3RDVIEW`, a constant the program folds.
        const NET_CSQC_3RDVIEW: f32 = 39.0;
        let msg = [env.global(1), 0, 0];
        env.call(0, &[msg, arg(NET_CSQC_3RDVIEW)])?;
        let me = env.global(0);
        let view_ofs = env.field_vector(me, 0)?;
        env.call(1, &[msg, [view_ofs[0], 0, 0]])?;
        let me = env.global(0);
        let view_ofs = env.field_vector(me, 0)?;
        env.call(1, &[msg, [view_ofs[1], 0, 0]])?;
        let me = env.global(0);
        let left = env.field_float(me, 1)? - (env.global_float(2) - env.field_float(me, 2)?);
        env.call(2, &[msg, arg(left)])?;
        Ok(Some(arg(1.0)))
    }),
};

/// `client_send_stuff(cl)` (`server/client.qc`): the server's commands
/// for the clients (`client_stuff`, then reloading the particle effects)
/// sent to `cl`, then its cvars fixed (`client_fix_cvars`). Switched by
/// `sv_rust_client_helpers`.
pub(super) const CLIENT_SEND_STUFF: Rule = Rule {
    function: "client_send_stuff",
    cvar: "sv_rust_client_helpers",
    code: 0x21e648fef53dced1,
    parms: &[1],
    returns: 0,
    fields: &[],
    globals: &["client_stuff"],
    calls: &["vm_strcat", "stuffcmd", "client_fix_cvars"],
    strings: &["\n", "cl_particles_reloadeffects\n"],
    run: RuleRun::Acts(|env, a| {
        let text = env.call(0, &[[env.global(0), 0, 0], env.string(0)])?;
        env.call(1, &[a[0], [text[0], 0, 0]])?;
        env.call(1, &[a[0], env.string(1)])?;
        env.call(2, &[a[0]])?;
        void!(env)
    }),
};

/// `client_fix_cvars(e)` (`server/client.qc`): client `e` told to drop
/// its key bind map, plus the modes' own fixes
/// (`plugin_client_fix_cvars`). Switched by `sv_rust_client_helpers`.
pub(super) const CLIENT_FIX_CVARS: Rule = Rule {
    function: "client_fix_cvars",
    cvar: "sv_rust_client_helpers",
    code: 0xb3fd4934b17dd459,
    parms: &[1],
    returns: 0,
    fields: &[],
    globals: &[],
    calls: &["plugin_client_fix_cvars", "vm_strcat", "stuffcmd"],
    strings: &["\nin_bindmap 0 0\n", "\n"],
    run: RuleRun::Acts(|env, a| {
        let fixes = env.call(0, &[a[0]])?;
        let text = env.call(1, &[env.string(0), [fixes[0], 0, 0], env.string(1)])?;
        env.call(2, &[a[0], [text[0], 0, 0]])?;
        void!(env)
    }),
};

/// `player_body_dlc_reset` (`server/player/body.qc`): a player's body
/// `self` (not the player itself) after a DLC change: the player's
/// sounds updated and its model's name forgotten, as the player.
/// Switched by `sv_rust_client_helpers`.
pub(super) const PLAYER_BODY_DLC_RESET: Rule = Rule {
    function: "player_body_dlc_reset",
    cvar: "sv_rust_client_helpers",
    code: 0x12195b6b478a62b2,
    parms: &[],
    returns: 0,
    fields: &["owner"],
    globals: &["self"],
    calls: &["player_sound_update", "player_body_reset"],
    strings: &[],
    run: RuleRun::Acts(|env, _| {
        let e = env.global(0);
        let owner = env.field(e, 0)?;
        if owner == e {
            return void!(env);
        }
        env.set_global(0, owner);
        env.call(0, &[])?;
        let me = env.global(0);
        env.call(1, &[ent(me)])?;
        env.set_global(0, e);
        void!(env)
    }),
};

/// `player_body_reset(pl)` (`server/player/body.qc`): player `pl`'s
/// body, if any, forgets its model's name (unzoned). Switched by
/// `sv_rust_client_helpers`.
pub(super) const PLAYER_BODY_RESET: Rule = Rule {
    function: "player_body_reset",
    cvar: "sv_rust_client_helpers",
    code: 0x2acf83437deacc55,
    parms: &[1],
    returns: 0,
    fields: &["body", "playermodel"],
    globals: &[],
    calls: &["str_unzone_ifneeded"],
    strings: &[""],
    run: RuleRun::Acts(|env, a| {
        let pl = a[0][0];
        if env.field(pl, 0)? == 0 {
            return void!(env);
        }
        let model = env.field(env.field(pl, 0)?, 1)?;
        env.call(0, &[[model, 0, 0]])?;
        let body = env.field(pl, 0)?;
        env.set_field(body, 1, env.string(0)[0])?;
        void!(env)
    }),
};

/// `spectator_init` (`server/spectator.qc`): the spectators' note
/// (`spectator_note`) made once, shown only to spectators. Switched by
/// `sv_rust_client_helpers`.
pub(super) const SPECTATOR_INIT: Rule = Rule {
    function: "spectator_init",
    cvar: "sv_rust_client_helpers",
    code: 0x6e74cbf775d7d4d4,
    parms: &[],
    returns: 0,
    fields: &["customizeentityforclient"],
    globals: &["spectator_note"],
    calls: &["Spectator_Note_Message", "note_new", "Spectator_Note_Customize"],
    strings: &[],
    run: RuleRun::Acts(|env, _| {
        if env.global(0) == 0 {
            let note = env.call(1, &[[env.function(0), 0, 0]])?[0];
            env.set_global(0, note);
            env.set_field(note, 0, env.function(2))?;
        }
        void!(env)
    }),
};

/// `client_cvars_request_send(cl)` (`server/client.qc`): client `cl`
/// asked for the cvars the server reads (the RM ones too on RM
/// servers). Switched by `sv_rust_client_helpers`.
pub(super) const CLIENT_CVARS_REQUEST_SEND: Rule = Rule {
    function: "client_cvars_request_send",
    cvar: "sv_rust_client_helpers",
    code: 0x410169a4a011fc92,
    parms: &[1],
    returns: 0,
    fields: &[],
    globals: &["rm_active"],
    calls: &["stuffcmd"],
    strings: &[
        "sendcvar cl_autoswitch\nsendcvar cl_playerdetailreduction\nsendcvar cl_gunalpha\nsendcvar cl_weaponpriority\nsendcvar cl_weaponpriority0\nsendcvar cl_weaponpriority1\nsendcvar cl_weaponpriority2\nsendcvar cl_weaponpriority3\nsendcvar cl_weaponpriority4\nsendcvar cl_weaponpriority5\nsendcvar cl_weaponpriority6\nsendcvar cl_weaponpriority7\nsendcvar cl_weaponpriority8\nsendcvar cl_weaponpriority9\nsendcvar cl_autotaunt\nsendcvar cl_voice\nsendcvar cl_netfps\nsendcvar cl_simpleitems\nsendcvar _cl_rate\nsendcvar cl_nopogostick\nsendcvar voipvolume\nsendcvar cl_gunalign\nsendcvar cl_gunalign_force_center\nsendcvar cl_showweaponspawns\nsendcvar cl_damage_screen_effects\nsendcvar _cl_id\n",
        "sendcvar rm_showspec; sendcvar rm_anonspec\n",
    ],
    run: RuleRun::Acts(|env, a| {
        env.call(0, &[a[0], env.string(0)])?;
        if env.global_true(0) {
            env.call(0, &[a[0], env.string(1)])?;
        }
        void!(env)
    }),
};

/// `client_init_spawn` (`server/client.qc`): the entity sending every
/// client the game's settings (`client_init`, `client_init_send`).
/// Switched by `sv_rust_client_helpers`.
pub(super) const CLIENT_INIT_SPAWN: Rule = Rule {
    function: "client_init_spawn",
    cvar: "sv_rust_client_helpers",
    code: 0xf99829ac96cb9635,
    parms: &[],
    returns: 0,
    fields: &[],
    globals: &["client_init"],
    calls: &["spawn", "net_link_entity", "client_init_send"],
    strings: &[],
    run: RuleRun::Acts(|env, _| {
        let e = env.call(0, &[])?[0];
        env.set_global(0, e);
        env.call(1, &[ent(e), arg(0.0), arg(0.0), [env.function(2), 0, 0]])?;
        void!(env)
    }),
};

/// `spectator_player_start` (`server/spectator.qc`): a client `self`
/// watching itself moves on to watch the next player. Switched by
/// `sv_rust_client_helpers`.
pub(super) const SPECTATOR_PLAYER_START: Rule = Rule {
    function: "spectator_player_start",
    cvar: "sv_rust_client_helpers",
    code: 0x897863a688e5d699,
    parms: &[],
    returns: 0,
    fields: &["clientcamera"],
    globals: &["self"],
    calls: &["spectator_spectate_next"],
    strings: &[],
    run: RuleRun::Acts(|env, _| {
        let me = env.global(0);
        if env.field(me, 0)? == me {
            env.call(0, &[])?;
        }
        void!(env)
    }),
};

/// `client_id_is_valid(s)` (`server/client.qc`): whether `s` is a
/// client id: 16 upper-case hexadecimal digits. Switched by
/// `sv_rust_client_helpers`.
pub(super) const CLIENT_ID_IS_VALID: Rule = Rule {
    function: "client_id_is_valid",
    cvar: "sv_rust_client_helpers",
    code: 0xb2b92da4f6257291,
    parms: &[1],
    returns: 1,
    fields: &[],
    globals: &[],
    calls: &["vm_strlen", "vm_substring", "vm_strstrofs"],
    strings: &["0123456789ABCDEF"],
    run: RuleRun::Acts(|env, a| {
        let n = f32::from_bits(env.call(0, &[a[0]])?[0]);
        if n != 16.0 {
            return Ok(Some(arg(0.0)));
        }
        let mut i = 0.0f32;
        while i < n {
            let c = env.call(1, &[a[0], arg(i), arg(1.0)])?;
            let at = f32::from_bits(env.call(2, &[env.string(0), [c[0], 0, 0], arg(0.0)])?[0]);
            if at < 0.0 {
                return Ok(Some(arg(0.0)));
            }
            i += 1.0;
        }
        Ok(Some(arg(1.0)))
    }),
};

/// `client_cvars_free` (`server/client.qc`): client `self`'s zoned
/// cvar texts (weapon priorities, its id) freed and emptied. Switched by
/// `sv_rust_client_helpers`.
pub(super) const CLIENT_CVARS_FREE: Rule = Rule {
    function: "client_cvars_free",
    cvar: "sv_rust_client_helpers",
    code: 0x888148e764a52e3a,
    parms: &[],
    returns: 0,
    fields: &["cvar_cl_weaponpriority", "clid"],
    globals: &["self"],
    calls: &["str_unzone_ifneeded", "cvar_cl_weaponpriorities##GETFP"],
    strings: &[""],
    run: RuleRun::Acts(|env, _| {
        let empty = env.string(0)[0];
        let me = env.global(0);
        let s = env.field(me, 0)?;
        env.call(0, &[[s, 0, 0]])?;
        env.set_field(env.global(0), 0, empty)?;
        for i in 0..10 {
            let ofs = env.call(1, &[arg(i as f32)])?[0];
            let s = env.field_by_ofs(env.global(0), ofs)?.ok_or_else(|| anyhow::anyhow!("no weapon priority field {i}"))?;
            env.call(0, &[[s, 0, 0]])?;
            let ofs = env.call(1, &[arg(i as f32)])?[0];
            let me = env.global(0);
            env.set_field_by_ofs(me, ofs, empty)?;
        }
        let me = env.global(0);
        let s = env.field(me, 1)?;
        env.call(0, &[[s, 0, 0]])?;
        env.set_field(env.global(0), 1, empty)?;
        void!(env)
    }),
};

/// `spawnpoint_use` (`server/spawn.qc`): a spawn point used by a
/// trigger, in a team game with team spawns, takes the activator's team
/// and marks the spawns used. Switched by `sv_rust_spawn`.
pub(super) const SPAWNPOINT_USE: Rule = Rule {
    function: "spawnpoint_use",
    cvar: "sv_rust_spawn",
    code: 0x8ffe49d1f1d651f5,
    parms: &[],
    returns: 0,
    fields: &["team"],
    globals: &["team_teams", "spawn_have_team_spawns", "self", "activator", "spawn_has_been_used"],
    calls: &[],
    strings: &[],
    run: RuleRun::Acts(|env, _| {
        if env.global_true(0) && env.global_true(1) {
            let team = env.field(env.global(3), 0)?;
            env.set_field(env.global(2), 0, team)?;
            env.set_global_float(4, 1.0);
        }
        void!(env)
    }),
};

/// `player_respawn` (`server/player.qc`): player `self`'s body left
/// behind as a corpse (`player_body_detach(TRUE, MOVETYPE_TOSS)`), then
/// the player put back in the game (`PutClientInServer`). Switched by
/// `sv_rust_spawn`.
pub(super) const PLAYER_RESPAWN: Rule = Rule {
    function: "player_respawn",
    cvar: "sv_rust_spawn",
    code: 0xdfc8daeb5f6ac235,
    parms: &[],
    returns: 0,
    fields: &[],
    globals: &[],
    calls: &["player_body_detach", "PutClientInServer"],
    strings: &[],
    run: RuleRun::Acts(|env, _| {
        /// `VM_MOVETYPE_TOSS`, a constant the program folds.
        const MOVETYPE_TOSS: f32 = 6.0;
        env.call(0, &[arg(1.0), arg(MOVETYPE_TOSS)])?;
        env.call(1, &[])?;
        void!(env)
    }),
};

/// `player_spawn_spot` (`server/player.qc`): where player `self`
/// spawns, as the modes choose (`plugin_player_spawn_spot`). Switched by
/// `sv_rust_spawn`.
pub(super) const PLAYER_SPAWN_SPOT: Rule = Rule {
    function: "player_spawn_spot",
    cvar: "sv_rust_spawn",
    code: 0xaeeff4ae53e4282c,
    parms: &[],
    returns: 1,
    fields: &[],
    globals: &[],
    calls: &["plugin_player_spawn_spot"],
    strings: &[],
    run: RuleRun::Acts(|env, _| {
        let spot = env.call(0, &[])?;
        Ok(Some([spot[0], 0, 0]))
    }),
};
