//! RocketMinsta's buff pickups (`server/rm/buffs.qc`): who may take one,
//! their cooldowns, waypoints, turns, touches and resets. Switched by
//! `sv_rust_buffs_pickup`.
//!
//! A pickup is active (`buff_active`) or counting down its cooldown
//! (`buff_activetime`, seconds left); its owner is the player holding its
//! buffs until they lose them or die.

use super::{arg, ent, float, vec3};
use crate::vm::{Rule, RuleEnv, RuleRun, Vm};
use rexuiz_game::quakec::{bitand, bitor, max, min};

fn truth_f(x: f32) -> bool {
    Vm::truth(x.to_bits())
}

fn done(env: &RuleEnv) -> anyhow::Result<Option<[u32; 3]>> {
    Ok(Some([env.vm.globals[0]; 3]))
}

/// A pickup's buffs are several (`buffs & (buffs - 1)`): its "dual"
/// delays apply.
fn dual(env: &RuleEnv, buff: u32, buffs: usize) -> anyhow::Result<bool> {
    let b = env.field_float(buff, buffs)?;
    Ok(truth_f(bitand(b, (b - 1.0) as i32)))
}

/// `float Buffs_BuffPickup_PickupAllowed(entity buff, entity plr)`: the
/// player lacks some of the pickup's buffs, and has none, or may stack
/// them (`g_buffs_stack`), or replace them (`g_buffs_replace`; above 1,
/// only while holding the use button, `BUTTON_USE`). Returns 1 or 0.
pub(super) const BUFFS_BUFF_PICKUP_PICKUP_ALLOWED: Rule = Rule {
    function: "Buffs_BuffPickup_PickupAllowed",
    cvar: "sv_rust_buffs_pickup",
    code: 0x445302694ec8db90,
    parms: &[1, 1],
    returns: 1,
    fields: &["buffs"],
    globals: &["g_buffs_replace", "BUTTON_USE", "g_buffs_stack"],
    calls: &[],
    strings: &[],
    run: RuleRun::Acts(|env, args| {
        let (buff, plr) = (args[0][0], args[1][0]);
        let mut replace = env.global_float(0);
        if replace > 1.0 {
            // `BUTTON_USE`, a `var .float`: the field it names now.
            let Some(button) = env.field_by_ofs(plr, env.global(1))? else { return Ok(None) };
            replace = f32::from_bits(button);
        }
        let (mine, theirs) = (env.field_float(plr, 0)?, env.field_float(buff, 0)?);
        let lacks = bitand(mine, theirs as i32) != theirs;
        let may = !truth_f(mine) || truth_f(env.global_float(2)) || truth_f(replace);
        Ok(float(if lacks && may { 1.0 } else { 0.0 }))
    }),
};

/// `float Buffs_BuffPickup_Waypoint_VisibleForPlayer(entity plr)`: a
/// pickup's waypoint (`self`) to a player: while the pickup is active or
/// counting down, and the player may take it.
pub(super) const BUFFS_BUFF_PICKUP_WAYPOINT_VISIBLE_FOR_PLAYER: Rule = Rule {
    function: "Buffs_BuffPickup_Waypoint_VisibleForPlayer",
    cvar: "sv_rust_buffs_pickup",
    code: 0x768b3851fcb9ad3b,
    parms: &[1],
    returns: 1,
    fields: &["owner", "buff_active", "buff_activetime"],
    globals: &["self"],
    calls: &["Buffs_BuffPickup_PickupAllowed", "marker_visible_for_player"],
    strings: &[],
    run: RuleRun::Acts(|env, args| {
        let owner = env.field(env.global(0), 0)?;
        let idle = !env.field_true(owner, 1)? && !env.field_true(owner, 2)?;
        if idle || !Vm::truth(env.call(0, &[ent(owner), args[0]])?[0]) {
            return Ok(float(0.0));
        }
        Ok(Some(env.call(1, &[args[0]])?))
    }),
};

/// `void Buffs_BuffPickup_SpawnWaypoint(entity e)`: a pickup's waypoint
/// (`buff_waypoint`, `marker_Spawn` above it, named and coloured by its
/// buffs, its name kept in `netname`), its countdown shown.
pub(super) const BUFFS_BUFF_PICKUP_SPAWN_WAYPOINT: Rule = Rule {
    function: "Buffs_BuffPickup_SpawnWaypoint",
    cvar: "sv_rust_buffs_pickup",
    code: 0xfbfe489bb9f5a265,
    parms: &[1],
    returns: 0,
    fields: &["buffs", "netname", "team", "buff_waypoint", "waypointsprite_visible_for_player", "buff_activetime"],
    globals: &["time"],
    calls: &[
        "rm_buffs_TypeToColor",
        "str_unzone_ifneeded",
        "rm_buffs_TypeToExpandedName",
        "str_zone_ifneeded",
        "marker_Spawn",
        "marker_text_update",
        "marker_UpdateTeamRadar",
        "Buffs_BuffPickup_Waypoint_VisibleForPlayer",
        "marker_UpdateBuildFinished",
    ],
    strings: &["+"],
    run: RuleRun::Acts(buffs_buff_pickup_spawn_waypoint),
};

fn buffs_buff_pickup_spawn_waypoint(env: &mut RuleEnv, args: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    const BUFFS: usize = 0;
    const NETNAME: usize = 1;
    const TEAM: usize = 2;
    const WAYPOINT: usize = 3;
    const VISIBLE: usize = 4;
    const ACTIVETIME: usize = 5;
    const G_TIME: usize = 0;
    const F_COLOR: usize = 0;
    const F_UNZONE: usize = 1;
    const F_EXPANDED: usize = 2;
    const F_ZONE: usize = 3;
    const F_SPAWN: usize = 4;
    const F_TEXT: usize = 5;
    const F_RADAR: usize = 6;
    const F_VISIBLE: usize = 7;
    const F_BUILD: usize = 8;
    /// `RADARICON_FLAG`.
    const RADARICON_FLAG: f32 = 1.0;
    let e = args[0][0];
    let c = env.call(F_COLOR, &[[env.field(e, BUFFS)?, 0, 0]])?;
    env.call(F_UNZONE, &[[env.field(e, NETNAME)?, 0, 0]])?;
    let name = env.call(F_EXPANDED, &[[env.field(e, BUFFS)?, 0, 0], env.string(0), arg(0.0)])?;
    let zoned = env.call(F_ZONE, &[name])?;
    env.set_field(e, NETNAME, zoned[0])?;
    let field = [env.field_ofs(WAYPOINT), 0, 0];
    env.call(F_SPAWN, &[[env.field(e, NETNAME)?, 0, 0], arg(0.0), arg(0.0), ent(e), vec3([0.0, 0.0, 40.0]), ent(0), [env.field(e, TEAM)?, 0, 0], ent(e), field, arg(1.0)])?;
    env.call(F_TEXT, &[ent(env.field(e, WAYPOINT)?), c, c, c])?;
    env.call(F_RADAR, &[ent(env.field(e, WAYPOINT)?), arg(RADARICON_FLAG), c])?;
    env.set_field(env.field(e, WAYPOINT)?, VISIBLE, env.function(F_VISIBLE))?;
    if env.field_true(e, ACTIVETIME)? {
        let at = env.global_float(G_TIME) + env.field_float(e, ACTIVETIME)?;
        env.call(F_BUILD, &[ent(env.field(e, WAYPOINT)?), arg(at)])?;
    }
    done(env)
}

/// `void(entity buff, float cd) rm_buffs_set_cooldown`: a pickup counts
/// down `cd` seconds (at least 0), its waypoint made if missing and
/// showing the countdown; active when there is none.
pub(super) const RM_BUFFS_SET_COOLDOWN: Rule = Rule {
    function: "rm_buffs_set_cooldown",
    cvar: "sv_rust_buffs_pickup",
    code: 0xf7c743290ee56e91,
    parms: &[1, 1],
    returns: 0,
    fields: &["buff_waypoint", "buff_activetime", "buff_active"],
    globals: &["time"],
    calls: &["Buffs_BuffPickup_SpawnWaypoint", "marker_UpdateBuildFinished"],
    strings: &[],
    run: RuleRun::Acts(|env, args| {
        let buff = args[0][0];
        let cd = max(&[0.0, f32::from_bits(args[1][0])]);
        if !env.field_true(buff, 0)? {
            env.call(0, &[ent(buff)])?;
        }
        let at = env.global_float(0) + cd;
        env.call(1, &[ent(env.field(buff, 0)?), arg(at)])?;
        env.set_field_float(buff, 1, cd)?;
        env.set_field_float(buff, 2, if truth_f(cd) { 0.0 } else { 1.0 })?;
        done(env)
    }),
};

/// `void(entity buff) rm_buffs_set_initial_cooldown`: a pickup's first
/// cooldown, `g_buffs_activate_delay` (`_dual` for several buffs).
pub(super) const RM_BUFFS_SET_INITIAL_COOLDOWN: Rule = Rule {
    function: "rm_buffs_set_initial_cooldown",
    cvar: "sv_rust_buffs_pickup",
    code: 0x21ef53dce9d90e55,
    parms: &[1],
    returns: 0,
    fields: &["buffs"],
    globals: &["g_buffs_activate_delay_dual", "g_buffs_activate_delay"],
    calls: &["rm_buffs_set_cooldown"],
    strings: &[],
    run: RuleRun::Acts(|env, args| {
        let cd = env.global(if dual(env, args[0][0], 0)? { 0 } else { 1 });
        env.call(0, &[args[0], [cd, 0, 0]])?;
        done(env)
    }),
};

/// `void Buffs_BuffPickup_SetReactivateCooldown(entity buff)`: a pickup
/// taken back counts down `g_buffs_reactivate_delay` (`_dual` for
/// several buffs) and a frame.
pub(super) const BUFFS_BUFF_PICKUP_SET_REACTIVATE_COOLDOWN: Rule = Rule {
    function: "Buffs_BuffPickup_SetReactivateCooldown",
    cvar: "sv_rust_buffs_pickup",
    code: 0x4ae830604ee4fb3c,
    parms: &[1],
    returns: 0,
    fields: &["buffs"],
    globals: &["g_buffs_reactivate_delay_dual", "g_buffs_reactivate_delay", "frametime"],
    calls: &["rm_buffs_set_cooldown"],
    strings: &[],
    run: RuleRun::Acts(|env, args| {
        let cd = env.global_float(if dual(env, args[0][0], 0)? { 0 } else { 1 }) + env.global_float(2);
        env.call(0, &[args[0], arg(cd)])?;
        done(env)
    }),
};

/// `float Buffs_BuffPickup_GetShortestCooldown(void)`: the shortest of
/// the four delays.
pub(super) const BUFFS_BUFF_PICKUP_GET_SHORTEST_COOLDOWN: Rule = Rule {
    function: "Buffs_BuffPickup_GetShortestCooldown",
    cvar: "sv_rust_buffs_pickup",
    code: 0x4e25d419b8cfd288,
    parms: &[],
    returns: 1,
    fields: &[],
    globals: &["g_buffs_activate_delay", "g_buffs_activate_delay_dual", "g_buffs_reactivate_delay", "g_buffs_reactivate_delay_dual"],
    calls: &[],
    strings: &[],
    run: RuleRun::Acts(|env, _| {
        let g = |k: usize| env.global_float(k);
        Ok(float(min(&[g(0), min(&[g(1), min(&[g(2), g(3)])])])))
    }),
};

/// `void Buffs_BuffPickup_Think(void)`, each frame from the first second
/// on: a pickup (`self`) forgets a stale lock (`buff_lockon`), starts its
/// cooldown once, renames its waypoint when its buffs changed; taken
/// back from an owner who lost its buffs or died (the owner's
/// `buff_cdoverride` as its cooldown if set); counts down and becomes
/// active with a sound; gets its waypoint when active; turns.
pub(super) const BUFFS_BUFF_PICKUP_THINK: Rule = Rule {
    function: "Buffs_BuffPickup_Think",
    cvar: "sv_rust_buffs_pickup",
    code: 0x41c9077094e9523a,
    parms: &[],
    returns: 0,
    fields: &[
        "buff_lockon",
        "buff_lockon_updatetime",
        "buff_activetime_updated",
        "buff_activetime",
        "buffs",
        "oldbuffs",
        "buff_waypoint",
        "SendFlags",
        "buff_active",
        "owner",
        "deadflag",
        "buff_cdoverride",
        "nextthink",
        "angles",
    ],
    globals: &["self", "time", "frametime"],
    calls: &["rm_buffs_set_cooldown", "marker_Disown", "Buffs_BuffPickup_SpawnWaypoint", "Buffs_BuffPickup_SetReactivateCooldown", "vm_sound", "Buffs_Model_Update"],
    strings: &["misc/strength_respawn.wav"],
    run: RuleRun::Acts(buffs_buff_pickup_think),
};

fn buffs_buff_pickup_think(env: &mut RuleEnv, _: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    const LOCKON: usize = 0;
    const LOCKON_UPDATETIME: usize = 1;
    const ACTIVETIME_UPDATED: usize = 2;
    const ACTIVETIME: usize = 3;
    const BUFFS: usize = 4;
    const OLDBUFFS: usize = 5;
    const WAYPOINT: usize = 6;
    const SEND_FLAGS: usize = 7;
    const ACTIVE: usize = 8;
    const OWNER: usize = 9;
    const DEADFLAG: usize = 10;
    const CDOVERRIDE: usize = 11;
    const NEXTTHINK: usize = 12;
    const ANGLES: usize = 13;
    const G_SELF: usize = 0;
    const G_TIME: usize = 1;
    const G_FRAMETIME: usize = 2;
    const F_SET_COOLDOWN: usize = 0;
    const F_DISOWN: usize = 1;
    const F_SPAWN_WAYPOINT: usize = 2;
    const F_REACTIVATE: usize = 3;
    const F_SOUND: usize = 4;
    const F_MODEL_UPDATE: usize = 5;
    /// `CHAN_TRIGGER`, `VOL_BASE`, `ATTN_NORM`.
    const CHAN_TRIGGER: f32 = 3.0;
    const VOL_BASE: f32 = 0.7;
    const ATTN_NORM: f32 = 0.5;
    if env.global_float(G_TIME) < 1.0 {
        return done(env);
    }
    let me = env.global(G_SELF);
    if env.field_true(me, LOCKON)? && env.global_float(G_TIME) > env.field_float(me, LOCKON_UPDATETIME)? {
        env.set_field(me, LOCKON, 0)?;
    }
    if !env.field_true(me, ACTIVETIME_UPDATED)? {
        env.call(F_SET_COOLDOWN, &[ent(me), [env.field(me, ACTIVETIME)?, 0, 0]])?;
        env.set_field_float(me, ACTIVETIME_UPDATED, 1.0)?;
    }
    if env.field_float(me, BUFFS)? != env.field_float(me, OLDBUFFS)? {
        if env.field_true(me, WAYPOINT)? {
            env.call(F_DISOWN, &[ent(env.field(me, WAYPOINT)?), arg(1.0)])?;
            env.call(F_SPAWN_WAYPOINT, &[ent(me)])?;
        }
        env.set_field_float(me, SEND_FLAGS, bitor(env.field_float(me, SEND_FLAGS)?, 4))?;
        env.set_field_float(me, OLDBUFFS, env.field_float(me, BUFFS)?)?;
    }
    if !env.field_true(me, ACTIVE)? && !env.field_true(me, ACTIVETIME)? {
        let owner = env.field(me, OWNER)?;
        let buffs = env.field_float(me, BUFFS)?;
        if bitand(env.field_float(owner, BUFFS)?, buffs as i32) != buffs || env.field_true(owner, DEADFLAG)? {
            if env.field_true(owner, CDOVERRIDE)? {
                let cd = max(&[0.0, env.field_float(owner, CDOVERRIDE)?]) + env.global_float(G_FRAMETIME);
                env.call(F_SET_COOLDOWN, &[ent(me), arg(cd)])?;
                env.set_field_float(env.field(me, OWNER)?, CDOVERRIDE, 0.0)?;
            } else {
                env.call(F_REACTIVATE, &[ent(me)])?;
            }
            env.set_field(me, OWNER, 0)?;
        }
    }
    if env.field_true(me, ACTIVETIME)? {
        let left = max(&[0.0, env.field_float(me, ACTIVETIME)? - env.global_float(G_FRAMETIME)]);
        env.set_field_float(me, ACTIVETIME, left)?;
        if !env.field_true(me, ACTIVETIME)? {
            env.set_field_float(me, ACTIVE, 1.0)?;
            env.call(F_SOUND, &[ent(me), arg(CHAN_TRIGGER), env.string(0), arg(VOL_BASE), arg(ATTN_NORM)])?;
        }
    }
    if env.field_true(me, ACTIVE)? && !env.field_true(me, WAYPOINT)? {
        env.call(F_SPAWN_WAYPOINT, &[ent(me)])?;
    }
    env.set_field_float(me, NEXTTHINK, env.global_float(G_TIME))?;
    let mut angles = env.field_vec(me, ANGLES)?;
    angles[1] = env.global_float(G_TIME) * 110.1;
    env.set_field_vec(me, ANGLES, angles)?;
    env.call(F_MODEL_UPDATE, &[ent(me)])?;
    done(env)
}

/// `void Buffs_BuffPickup_ResetWaypoint(void)`: a pickup's (`self`)
/// waypoint removed, and made again while it counts down.
pub(super) const BUFFS_BUFF_PICKUP_RESET_WAYPOINT: Rule = Rule {
    function: "Buffs_BuffPickup_ResetWaypoint",
    cvar: "sv_rust_buffs_pickup",
    code: 0x502318a2714ab34b,
    parms: &[],
    returns: 0,
    fields: &["buff_waypoint", "buff_activetime"],
    globals: &["self"],
    calls: &["marker_Kill", "Buffs_BuffPickup_SpawnWaypoint"],
    strings: &[],
    run: RuleRun::Acts(|env, _| {
        let me = env.global(0);
        if env.field_true(me, 0)? {
            env.call(0, &[ent(env.field(me, 0)?)])?;
        }
        let me = env.global(0);
        if env.field_true(me, 1)? {
            env.call(1, &[ent(me)])?;
        }
        done(env)
    }),
};

/// `void Buffs_BuffPickup_Reset(void)`: a pickup (`self`) without owner,
/// its first cooldown again, its waypoint reset, its cooldown to start.
pub(super) const BUFFS_BUFF_PICKUP_RESET: Rule = Rule {
    function: "Buffs_BuffPickup_Reset",
    cvar: "sv_rust_buffs_pickup",
    code: 0xa385e52ca7626e14,
    parms: &[],
    returns: 0,
    fields: &["owner", "buff_activetime_updated"],
    globals: &["self"],
    calls: &["rm_buffs_set_initial_cooldown", "Buffs_BuffPickup_ResetWaypoint", "Buffs_Model_Update"],
    strings: &[],
    run: RuleRun::Acts(|env, _| {
        let me = env.global(0);
        env.set_field(me, 0, 0)?;
        env.call(0, &[ent(me)])?;
        env.call(1, &[])?;
        let me = env.global(0);
        env.set_field_float(me, 1, 0.0)?;
        env.call(2, &[ent(me)])?;
        done(env)
    }),
};

/// `void Buffs_BuffPickup_GiveTo(entity plr)`: an unowned pickup
/// (`self`) the player may take gives it its buffs (`rm_buffs_give`, its
/// others dropped with `g_buffs_replace`) and becomes theirs, inactive.
pub(super) const BUFFS_BUFF_PICKUP_GIVE_TO: Rule = Rule {
    function: "Buffs_BuffPickup_GiveTo",
    cvar: "sv_rust_buffs_pickup",
    code: 0x50cd4edfb9f063ef,
    parms: &[1],
    returns: 0,
    fields: &["owner", "buff_active", "buffs", "team"],
    globals: &["self", "g_buffs_replace"],
    calls: &["Buffs_BuffPickup_PickupAllowed", "rm_buffs_give"],
    strings: &[],
    run: RuleRun::Acts(|env, args| {
        let (me, plr) = (env.global(0), args[0][0]);
        if env.field_true(me, 0)? || !Vm::truth(env.call(0, &[ent(me), ent(plr)])?[0]) {
            return done(env);
        }
        let me = env.global(0);
        env.set_field(me, 0, plr)?;
        env.set_field_float(me, 1, 0.0)?;
        if truth_f(env.global_float(1)) {
            env.set_field_float(plr, 2, 0.0)?;
        }
        let me = env.global(0);
        env.call(1, &[ent(plr), [env.field(me, 2)?, 0, 0], [env.field(me, 3)?, 0, 0]])?;
        done(env)
    }),
};

/// `void Buffs_BuffPickup_Touch(void)`: a living player (`other`) of the
/// pickup's team (if it has one) touching it: an inactive pickup locks
/// on to them for half a second (`g_buffs_lockon`), an active one gives
/// itself to them, unless locked on to another.
pub(super) const BUFFS_BUFF_PICKUP_TOUCH: Rule = Rule {
    function: "Buffs_BuffPickup_Touch",
    cvar: "sv_rust_buffs_pickup",
    code: 0x588a49d546c4dfd2,
    parms: &[],
    returns: 0,
    fields: &["team", "classname", "deadflag", "buff_active", "buff_lockon", "buff_lockon_updatetime"],
    globals: &["self", "other", "g_buffs_lockon", "time"],
    calls: &["Buffs_BuffPickup_GiveTo"],
    strings: &["player"],
    run: RuleRun::Acts(buffs_buff_pickup_touch),
};

fn buffs_buff_pickup_touch(env: &mut RuleEnv, _: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    const TEAM: usize = 0;
    const CLASSNAME: usize = 1;
    const DEADFLAG: usize = 2;
    const ACTIVE: usize = 3;
    const LOCKON: usize = 4;
    const LOCKON_UPDATETIME: usize = 5;
    let (me, other) = (env.global(0), env.global(1));
    if env.field_true(me, TEAM)? && env.field_float(other, TEAM)? != env.field_float(me, TEAM)? {
        return done(env);
    }
    if env.vm.string(env.field(other, CLASSNAME)? as i32) != env.vm.string(env.string(0)[0] as i32) {
        return done(env);
    }
    if env.field_true(other, DEADFLAG)? {
        return done(env);
    }
    if !env.field_true(me, ACTIVE)? {
        let lock = env.field(me, LOCKON)?;
        if truth_f(env.global_float(2)) && (!Vm::truth(lock) || lock == other) {
            env.set_field(me, LOCKON, other)?;
            env.set_field_float(me, LOCKON_UPDATETIME, env.global_float(3) + 0.5)?;
        }
        return done(env);
    }
    let lock = env.field(me, LOCKON)?;
    if Vm::truth(lock) && lock != other {
        return done(env);
    }
    env.call(0, &[ent(other)])?;
    env.set_field(env.global(0), LOCKON, 0)?;
    done(env)
}

/// `void Buffs_BuffPickup_TeamSwap(void)`: a team pickup (`self`) and its
/// waypoint pass to the next team (`team_next`).
pub(super) const BUFFS_BUFF_PICKUP_TEAM_SWAP: Rule = Rule {
    function: "Buffs_BuffPickup_TeamSwap",
    cvar: "sv_rust_buffs_pickup",
    code: 0xa8a5b334071fa0b2,
    parms: &[],
    returns: 0,
    fields: &["team", "buff_waypoint"],
    globals: &["self"],
    calls: &["team_next"],
    strings: &[],
    run: RuleRun::Acts(|env, _| {
        let me = env.global(0);
        let team = env.call(0, &[[env.field(me, 0)?, 0, 0]])?[0];
        env.set_field(me, 0, team)?;
        let wp = env.field(me, 1)?;
        if Vm::truth(wp) {
            env.set_field(wp, 0, env.field(me, 0)?)?;
        }
        done(env)
    }),
};

/// `void(void) rm_buffs_pickup_remove`: a pickup (`self`) removed with
/// its waypoint.
pub(super) const RM_BUFFS_PICKUP_REMOVE: Rule = Rule {
    function: "rm_buffs_pickup_remove",
    cvar: "sv_rust_buffs_pickup",
    code: 0x1651bebfccf4aae8,
    parms: &[],
    returns: 0,
    fields: &["buff_waypoint"],
    globals: &["self"],
    calls: &["marker_Kill", "remove"],
    strings: &[],
    run: RuleRun::Acts(|env, _| {
        let me = env.global(0);
        if env.field_true(me, 0)? {
            env.call(0, &[ent(env.field(me, 0)?)])?;
        }
        env.call(1, &[ent(env.global(0))])?;
        done(env)
    }),
};
