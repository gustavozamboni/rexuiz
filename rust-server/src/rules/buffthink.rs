//! RocketMinsta's buffs on a player each frame (`server/rm/buffs.qc`):
//! the buffs in effect, what a buff gained or lost does, the model over
//! the player's head, the Medic's team waypoint; buffs given and cleared.
//! Switched by `sv_rust_buffs_think`.

use super::{arg, ent, float, vec3};
use crate::vm::{Rule, RuleEnv, RuleRun, Vm};
use rexuiz_game::buffs::{CONDUIT, ENDURANCE, MEDIC, VAMPIRE, present};
use rexuiz_game::quakec::{add, bitand, bitor, max};

/// The buffs' bits this file uses besides [`rexuiz_game::buffs`]'s.
const SUPPLY: i32 = 1 << 1;
const GUARD: i32 = 1 << 2;
const ADEPT: i32 = 1 << 9;
const STEALTH: i32 = 1 << 14;
/// `RM_BUFFS_MODEL_OVERHEAD_OFFSET`.
const OVERHEAD_OFFSET: [f32; 3] = [0.0, 0.0, 70.0];

fn truth_f(x: f32) -> bool {
    Vm::truth(x.to_bits())
}

/// `void(void) rm_buffs_player_think` (after its chain's next): `self`'s
/// buffs in effect, the enabled ones (`g_buffs_enabled`, `_baseline`)
/// and its linker's, none with `nobuffs`, the baseline always. A buff
/// gained or lost since the last frame (`oldbuffs`): Supply cuts the
/// clip (`g_buffs_supply_clip_limit_multiplier`, the weapons reset with
/// unlimited ammunition) and gives ammunition; Guard raises health and
/// armour; Vampire's, Adept's, Stealth's, Conduit's and Endurance's
/// states start again. Then the model over its head (made, updated or
/// removed), the Vampire's and Conduit's turns, the Medic's waypoint; a
/// negative Endurance pool back to 0.
pub(super) const RM_BUFFS_PLAYER_THINK: Rule = Rule {
    function: "rm_buffs_player_think",
    cvar: "sv_rust_buffs_think",
    code: 0x8f54a4603fbd81aa,
    parms: &[],
    returns: 0,
    fields: &[
        "buffstat",
        "buffs",
        "hg_linker",
        "nobuffs",
        "effective_buffs",
        "oldbuffs",
        "ammoclipmax",
        "items",
        "ammoclip",
        "ammo_cells",
        "ammo_shells",
        "ammo_rockets",
        "ammo_nails",
        "health",
        "armorvalue",
        "buff_vamp_ticks",
        "buff_vamp_healthpool",
        "buff_vamp_nexttick",
        "hg_stealth_saved",
        "buff_stealth_time",
        "buff_conduit_hpool",
        "buff_conduit_apool",
        "buff_endur_dmgpool",
        "buff_model",
        "origin",
        "owner",
        "customizeentityforclient",
        "buff_teamwp",
    ],
    globals: &[
        "self",
        "g_buffs_enabled",
        "g_buffs_baseline",
        "g_buffs_supply_clip_limit_multiplier",
        "g_use_ammunition",
        "g_buffs_supply_grant_ammo",
        "g_buffs_guard_pickup_health",
        "g_buffs_guard_pickup_armor",
    ],
    calls: &[
        "rm_buffs_player_think_next",
        "weapon_action",
        "spawn",
        "rm_buffs_TypeToIndex",
        "setsize",
        "Buffs_Model_Overhead_Customize",
        "net_link_entity",
        "Buffs_Model_Send",
        "setorigin",
        "Buffs_Model_Update",
        "remove",
        "Buffs_ApplyVampire",
        "Buffs_ApplyConduit",
        "rm_buffs_TypeToColor",
        "Buffs_SetTeamWaypoint",
        "Buffs_RemoveTeamWaypoint",
    ],
    strings: &["HEALER"],
    run: RuleRun::Acts(rm_buffs_player_think),
};

fn rm_buffs_player_think(env: &mut RuleEnv, _: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    const BUFFSTAT: usize = 0;
    const BUFFS: usize = 1;
    const HG_LINKER: usize = 2;
    const NOBUFFS: usize = 3;
    const EFFECTIVE: usize = 4;
    const OLDBUFFS: usize = 5;
    const AMMOCLIPMAX: usize = 6;
    const ITEMS: usize = 7;
    const AMMOCLIP: usize = 8;
    const AMMO: [usize; 4] = [9, 10, 11, 12];
    const HEALTH: usize = 13;
    const ARMORVALUE: usize = 14;
    const VAMP: [usize; 3] = [15, 16, 17];
    const HG_STEALTH_SAVED: usize = 18;
    const STEALTH_TIME: usize = 19;
    const CONDUIT_HPOOL: usize = 20;
    const CONDUIT_APOOL: usize = 21;
    const ENDUR_DMGPOOL: usize = 22;
    const BUFF_MODEL: usize = 23;
    const ORIGIN: usize = 24;
    const OWNER: usize = 25;
    const CUSTOMIZE: usize = 26;
    const BUFF_TEAMWP: usize = 27;
    const G_SELF: usize = 0;
    const G_ENABLED: usize = 1;
    const G_BASELINE: usize = 2;
    const G_CLIP_MULTIPLIER: usize = 3;
    const G_USE_AMMUNITION: usize = 4;
    const G_GRANT_AMMO: usize = 5;
    const G_GUARD_HEALTH: usize = 6;
    const G_GUARD_ARMOR: usize = 7;
    const F_NEXT: usize = 0;
    const F_WEAPON_ACTION: usize = 1;
    const F_SPAWN: usize = 2;
    const F_TYPE_TO_INDEX: usize = 3;
    const F_SETSIZE: usize = 4;
    const F_CUSTOMIZE: usize = 5;
    const F_LINK: usize = 6;
    const F_SEND: usize = 7;
    const F_SETORIGIN: usize = 8;
    const F_MODEL_UPDATE: usize = 9;
    const F_REMOVE: usize = 10;
    const F_VAMPIRE: usize = 11;
    const F_CONDUIT: usize = 12;
    const F_TYPE_TO_COLOR: usize = 13;
    const F_SET_WAYPOINT: usize = 14;
    const F_REMOVE_WAYPOINT: usize = 15;
    const S_HEALER: usize = 0;
    /// `ITEM_UNLIMITED_WEAPON_AMMO`; the weapons' numbers, `1` to
    /// `WEAPON_LAST`.
    const UNLIMITED_WEAPON_AMMO: i32 = 1;
    const WEAPON_LAST: f32 = 39.0;
    /// `WEAPON_REQUEST_RESETPLAYER`.
    const WEAPON_REQUEST_RESETPLAYER: f32 = 8.0;
    env.call(F_NEXT, &[])?;
    let me = env.global(G_SELF);
    let enabled = bitor(env.global_float(G_ENABLED), env.global_float(G_BASELINE) as i32);
    env.set_field_float(me, BUFFSTAT, bitand(env.field_float(me, BUFFS)?, enabled as i32))?;
    let linker = env.field(me, HG_LINKER)?;
    if Vm::truth(linker) {
        let stat = bitor(env.field_float(me, BUFFSTAT)?, env.field_float(linker, BUFFS)? as i32);
        env.set_field_float(me, BUFFSTAT, stat)?;
    }
    if env.field_true(me, NOBUFFS)? {
        env.set_field_float(me, EFFECTIVE, 0.0)?;
    } else {
        let effective = bitor(env.field_float(me, BUFFSTAT)?, env.global_float(G_BASELINE) as i32);
        env.set_field_float(me, EFFECTIVE, effective)?;
    }
    if env.field_float(me, BUFFS)? != env.field_float(me, OLDBUFFS)? {
        // `ON_BUFF_ADDED(b)`, `ON_BUFF_REMOVED(b)`.
        let has = |env: &RuleEnv, k: usize, b: i32| -> anyhow::Result<bool> { Ok(truth_f(bitand(env.field_float(me, k)?, b))) };
        let added = |env: &RuleEnv, b: i32| -> anyhow::Result<bool> { Ok(has(env, BUFFS, b)? && !has(env, OLDBUFFS, b)?) };
        let removed = |env: &RuleEnv, b: i32| -> anyhow::Result<bool> { Ok(has(env, OLDBUFFS, b)? && !has(env, BUFFS, b)?) };
        if added(env, SUPPLY)? {
            let clip = (env.field_float(me, AMMOCLIPMAX)? * env.global_float(G_CLIP_MULTIPLIER)).floor();
            env.set_field_float(me, AMMOCLIPMAX, clip)?;
            if truth_f(bitand(env.field_float(me, ITEMS)?, UNLIMITED_WEAPON_AMMO)) && env.field_float(me, AMMOCLIP)? > 0.0 && env.field_float(me, AMMOCLIPMAX)? > 0.0 {
                let mut i = 1.0;
                while i <= WEAPON_LAST {
                    env.call(F_WEAPON_ACTION, &[arg(i), arg(WEAPON_REQUEST_RESETPLAYER)])?;
                    i += 1.0;
                }
            }
            if truth_f(env.global_float(G_USE_AMMUNITION)) {
                let a = env.global_float(G_GRANT_AMMO);
                for k in AMMO {
                    env.set_field_float(me, k, env.field_float(me, k)? + a)?;
                }
            }
        }
        if added(env, GUARD)? {
            let health = max(&[env.global_float(G_GUARD_HEALTH), env.field_float(me, HEALTH)?]);
            env.set_field_float(me, HEALTH, health)?;
            let armor = max(&[env.global_float(G_GUARD_ARMOR), env.field_float(me, ARMORVALUE)?]);
            env.set_field_float(me, ARMORVALUE, armor)?;
        }
        if removed(env, VAMPIRE)? || added(env, VAMPIRE)? {
            for k in VAMP {
                env.set_field_float(me, k, 0.0)?;
            }
        }
        if removed(env, ADEPT)? {
            env.set_field_float(me, HG_STEALTH_SAVED, 0.0)?;
        }
        if added(env, STEALTH)? {
            env.set_field_float(me, STEALTH_TIME, -1000.0)?;
        }
        if removed(env, CONDUIT)? {
            env.set_field_float(me, CONDUIT_HPOOL, 0.0)?;
            env.set_field_float(me, CONDUIT_APOOL, 0.0)?;
        }
        if removed(env, ENDURANCE)? {
            env.set_field_float(me, ENDUR_DMGPOOL, 0.0)?;
        }
        env.set_field_float(me, OLDBUFFS, env.field_float(me, BUFFS)?)?;
    }
    if truth_f(env.field_float(me, BUFFSTAT)?) {
        if !env.field_true(me, BUFF_MODEL)? {
            let m = env.call(F_SPAWN, &[])?[0];
            // Its index, unused, as the QuakeC.
            env.call(F_TYPE_TO_INDEX, &[[env.field(me, BUFFSTAT)?, 0, 0]])?;
            env.call(F_SETSIZE, &[ent(m), vec3([0.0, 0.0, -40.0]), vec3([0.0, 0.0, 40.0])])?;
            env.set_field(m, OWNER, me)?;
            env.set_field(m, CUSTOMIZE, env.function(F_CUSTOMIZE))?;
            env.call(F_LINK, &[ent(m), arg(0.0), arg(0.0), [env.function(F_SEND), 0, 0]])?;
            env.set_field(me, BUFF_MODEL, m)?;
        }
        let model = env.field(me, BUFF_MODEL)?;
        env.set_field(model, BUFFS, env.field(me, BUFFSTAT)?)?;
        let at = add(env.field_vec(me, ORIGIN)?, OVERHEAD_OFFSET);
        env.call(F_SETORIGIN, &[ent(env.field(me, BUFF_MODEL)?), vec3(at)])?;
        env.call(F_MODEL_UPDATE, &[ent(env.field(me, BUFF_MODEL)?)])?;
    } else if env.field_true(me, BUFF_MODEL)? {
        env.call(F_REMOVE, &[ent(env.field(me, BUFF_MODEL)?)])?;
        env.set_field(me, BUFF_MODEL, 0)?;
    }
    env.call(F_VAMPIRE, &[])?;
    env.call(F_CONDUIT, &[])?;
    let me = env.global(G_SELF);
    let wp = env.field(me, BUFF_TEAMWP)?;
    if !Vm::truth(wp) {
        if present(env.field_float(me, EFFECTIVE)?, MEDIC) {
            let c = env.call(F_TYPE_TO_COLOR, &[arg(MEDIC as f32)])?;
            env.call(F_SET_WAYPOINT, &[ent(me), env.string(S_HEALER), c, arg(MEDIC as f32)])?;
        }
    } else {
        let bits = env.field_float(wp, BUFFS)?;
        if bitand(env.field_float(me, EFFECTIVE)?, bits as i32) != bits {
            env.call(F_REMOVE_WAYPOINT, &[ent(me)])?;
        }
    }
    let me = env.global(G_SELF);
    if env.field_float(me, ENDUR_DMGPOOL)? < 0.0 {
        env.set_field_float(me, ENDUR_DMGPOOL, 0.0)?;
    }
    Ok(Some([env.vm.globals[0]; 3]))
}

/// `void(float killed) rm_buffs_player_clear`: `self` loses its buffs,
/// their model and waypoint, before its chain's next and the Shiki's
/// point (`rm_buffs_meodp_point_detach`).
pub(super) const RM_BUFFS_PLAYER_CLEAR: Rule = Rule {
    function: "rm_buffs_player_clear",
    cvar: "sv_rust_buffs_think",
    code: 0x6a14aea8cc7456b,
    parms: &[1],
    returns: 0,
    fields: &["buff_model", "buff_teamwp", "effective_buffs", "buffs"],
    globals: &["self"],
    calls: &["remove", "Buffs_RemoveTeamWaypoint", "rm_buffs_player_clear_next", "rm_buffs_meodp_point_detach"],
    strings: &[],
    run: RuleRun::Acts(rm_buffs_player_clear),
};

fn rm_buffs_player_clear(env: &mut RuleEnv, args: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    const BUFF_MODEL: usize = 0;
    const BUFF_TEAMWP: usize = 1;
    const EFFECTIVE: usize = 2;
    const BUFFS: usize = 3;
    const G_SELF: usize = 0;
    const F_REMOVE: usize = 0;
    const F_REMOVE_WAYPOINT: usize = 1;
    const F_NEXT: usize = 2;
    const F_DETACH: usize = 3;
    let me = env.global(G_SELF);
    if env.field_true(me, BUFF_MODEL)? {
        env.call(F_REMOVE, &[ent(env.field(me, BUFF_MODEL)?)])?;
        env.set_field(me, BUFF_MODEL, 0)?;
    }
    if env.field_true(me, BUFF_TEAMWP)? {
        env.call(F_REMOVE_WAYPOINT, &[ent(me)])?;
    }
    let me = env.global(G_SELF);
    env.set_field_float(me, EFFECTIVE, 0.0)?;
    env.set_field_float(me, BUFFS, 0.0)?;
    env.call(F_NEXT, &[args[0]])?;
    env.call(F_DETACH, &[ent(env.global(G_SELF))])?;
    Ok(Some([env.vm.globals[0]; 3]))
}

/// `float(entity plr, float bfs, float tm) rm_buffs_give`: the buffs of
/// `bfs` the player has not yet, given and announced
/// (`rm_buffs_notify`). Returns them, 0 for none.
pub(super) const RM_BUFFS_GIVE: Rule = Rule {
    function: "rm_buffs_give",
    cvar: "sv_rust_buffs_think",
    code: 0xae4ce174bcf88d9f,
    parms: &[1, 1, 1],
    returns: 1,
    fields: &["buffs"],
    globals: &[],
    calls: &["rm_buffs_notify"],
    strings: &[],
    run: RuleRun::Acts(rm_buffs_give),
};

fn rm_buffs_give(env: &mut RuleEnv, args: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    let (plr, tm) = (args[0][0], args[2]);
    // `bfs &= ~plr.buffs`: QuakeC's `~x` is `-1 - x`.
    let bfs = bitand(f32::from_bits(args[1][0]), (-1.0 - env.field_float(plr, 0)?) as i32);
    if !truth_f(bfs) {
        return Ok(float(0.0));
    }
    env.set_field_float(plr, 0, bitor(env.field_float(plr, 0)?, bfs as i32))?;
    env.call(0, &[ent(plr), arg(bfs), tm])?;
    Ok(float(bfs))
}

/// `float Buffs_Model_Send(entity to, float sf)`: a buff model (`self`)
/// to a client (`NET_CSQC_RM_BUFFMODEL`): what `sf` asks of its owner
/// (to its owner, itself, to the others, its owner's body's body), its
/// state, buffs, origin and team; a player's never its state nor team, a
/// pickup's no owner. Returns `TRUE`.
pub(super) const BUFFS_MODEL_SEND: Rule = Rule {
    function: "Buffs_Model_Send",
    cvar: "sv_rust_buffs_think",
    code: 0xb46f13271122fd3a,
    parms: &[1, 1],
    returns: 1,
    fields: &["owner", "flags", "body", "buff_active", "buffs", "origin", "team"],
    globals: &["self", "MSG_ENTITY"],
    calls: &["vm_WriteByte", "vm_num_for_edict", "vm_WriteCoord"],
    strings: &[],
    run: RuleRun::Acts(buffs_model_send),
};

fn buffs_model_send(env: &mut RuleEnv, args: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    const OWNER: usize = 0;
    const FLAGS: usize = 1;
    const BODY: usize = 2;
    const BUFF_ACTIVE: usize = 3;
    const BUFFS: usize = 4;
    const ORIGIN: usize = 5;
    const TEAM: usize = 6;
    const G_SELF: usize = 0;
    const G_MSG_ENTITY: usize = 1;
    const F_BYTE: usize = 0;
    const F_NUM: usize = 1;
    const F_COORD: usize = 2;
    /// `FLAG_ITEM`, `NET_CSQC_RM_BUFFMODEL`.
    const FLAG_ITEM: i32 = 256;
    const NET_CSQC_RM_BUFFMODEL: f32 = 49.0;
    let (to, mut sf) = (args[0][0], f32::from_bits(args[1][0]));
    let me = env.global(G_SELF);
    let mut o = env.field(me, OWNER)?;
    if truth_f(bitand(env.field_float(me, FLAGS)?, FLAG_ITEM)) {
        o = 0;
    } else if Vm::truth(o) {
        // `sf &= ~(2 | 16)`.
        sf = bitand(sf, -19);
    }
    let msg = [env.global(G_MSG_ENTITY), 0, 0];
    env.call(F_BYTE, &[msg, arg(NET_CSQC_RM_BUFFMODEL)])?;
    env.call(F_BYTE, &[msg, arg(sf)])?;
    let bit = |b: i32| truth_f(bitand(sf, b));
    if bit(1) {
        let shown = if to == o { o } else { env.field(env.field(o, BODY)?, BODY)? };
        let number = env.call(F_NUM, &[ent(shown)])?;
        env.call(F_BYTE, &[msg, number])?;
    }
    let me = env.global(G_SELF);
    if bit(2) {
        env.call(F_BYTE, &[msg, [env.field(me, BUFF_ACTIVE)?, 0, 0]])?;
    }
    if bit(4) {
        env.call(F_COORD, &[msg, [env.field(me, BUFFS)?, 0, 0]])?;
    }
    if bit(8) {
        for k in 0..3 {
            let c = env.field_vec(me, ORIGIN)?[k];
            env.call(F_COORD, &[msg, arg(c)])?;
        }
    }
    if bit(16) {
        env.call(F_BYTE, &[msg, [env.field(me, TEAM)?, 0, 0]])?;
    }
    Ok(float(1.0))
}

/// `void Buffs_Model_Update(entity e)`: a buff model's changes since it
/// was last sent marked to send: its state (2), buffs (4), origin (8),
/// team (16).
pub(super) const BUFFS_MODEL_UPDATE: Rule = Rule {
    function: "Buffs_Model_Update",
    cvar: "sv_rust_buffs_think",
    code: 0xd6a71e8c7c4d7a87,
    parms: &[1],
    returns: 0,
    fields: &["buff_active", "buff_active_old", "buffs", "oldbuffs", "origin", "oldorigin", "team", "oldteam", "SendFlags"],
    globals: &[],
    calls: &[],
    strings: &[],
    run: RuleRun::Acts(buffs_model_update),
};

fn buffs_model_update(env: &mut RuleEnv, args: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    const SEND_FLAGS: usize = 8;
    let e = args[0][0];
    let mark = |env: &mut RuleEnv, bit: i32| -> anyhow::Result<()> {
        let flags = bitor(env.field_float(e, SEND_FLAGS)?, bit);
        env.set_field_float(e, SEND_FLAGS, flags)
    };
    for (now, old, bit) in [(0, 1, 2), (2, 3, 4)] {
        if env.field_float(e, now)? != env.field_float(e, old)? {
            env.set_field_float(e, old, env.field_float(e, now)?)?;
            mark(env, bit)?;
        }
    }
    if env.field_vec(e, 4)? != env.field_vec(e, 5)? {
        env.set_field_vec(e, 5, env.field_vec(e, 4)?)?;
        mark(env, 8)?;
    }
    if env.field_float(e, 7)? != env.field_float(e, 6)? {
        env.set_field_float(e, 7, env.field_float(e, 6)?)?;
        mark(env, 16)?;
    }
    Ok(Some([env.vm.globals[0]; 3]))
}

/// `float Buffs_Model_Overhead_Customize(void)`: the model over a
/// player's head (`self`) as a client (`other`) sees it: always but by
/// a creature, hidden from foes while its owner is stealthy, and when
/// its owner is nearly invisible to them (`player_alpha` below 0.15).
pub(super) const BUFFS_MODEL_OVERHEAD_CUSTOMIZE: Rule = Rule {
    function: "Buffs_Model_Overhead_Customize",
    cvar: "sv_rust_buffs_think",
    code: 0x28ed2c76a544630d,
    parms: &[],
    returns: 1,
    fields: &["iscreature", "owner", "hg_stealth"],
    globals: &["self", "other"],
    calls: &["team_is_different_teams", "player_alpha"],
    strings: &[],
    run: RuleRun::Acts(|env, _| {
        let (me, other) = (env.global(0), env.global(1));
        if !env.field_true(other, 0)? {
            return Ok(float(1.0));
        }
        let owner = env.field(me, 1)?;
        if env.field_true(owner, 2)? && Vm::truth(env.call(0, &[ent(owner), ent(other)])?[0]) {
            return Ok(float(0.0));
        }
        let owner = env.field(env.global(0), 1)?;
        let alpha = f32::from_bits(env.call(1, &[ent(owner), ent(env.global(1))])?[0]);
        Ok(float(if alpha < 0.15 { 0.0 } else { 1.0 }))
    }),
};

/// `float Buffs_TeamWaypoint_VisibleForPlayer(entity plr)`: a Medic's
/// waypoint (`self`), never to the Medic, else as a marker.
pub(super) const BUFFS_TEAM_WAYPOINT_VISIBLE_FOR_PLAYER: Rule = Rule {
    function: "Buffs_TeamWaypoint_VisibleForPlayer",
    cvar: "sv_rust_buffs_think",
    code: 0x9e3f45da5e9c3bd,
    parms: &[1],
    returns: 1,
    fields: &["owner"],
    globals: &["self"],
    calls: &["marker_visible_for_player"],
    strings: &[],
    run: RuleRun::Acts(|env, args| {
        if args[0][0] == env.field(env.global(0), 0)? {
            return Ok(float(0.0));
        }
        Ok(Some(env.call(0, &[args[0]])?))
    }),
};

/// `void Buffs_SetTeamWaypoint(entity plr, string txt, vector clr,
/// float btype)`: the player's team waypoint (`buff_teamwp`), made once
/// (`marker_Spawn` over its head, shown to its team mates), coloured and
/// named, for the buffs `btype`.
pub(super) const BUFFS_SET_TEAM_WAYPOINT: Rule = Rule {
    function: "Buffs_SetTeamWaypoint",
    cvar: "sv_rust_buffs_think",
    code: 0xbdc4f20d257b3aa5,
    parms: &[1, 1, 3, 1],
    returns: 0,
    fields: &["buff_teamwp", "team", "waypointsprite_visible_for_player", "buffs"],
    globals: &[],
    calls: &["marker_Spawn", "Buffs_TeamWaypoint_VisibleForPlayer", "marker_UpdateTeamRadar", "marker_text_update"],
    strings: &[],
    run: RuleRun::Acts(buffs_set_team_waypoint),
};

fn buffs_set_team_waypoint(env: &mut RuleEnv, args: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    const BUFF_TEAMWP: usize = 0;
    const TEAM: usize = 1;
    const VISIBLE: usize = 2;
    const BUFFS: usize = 3;
    const F_MARKER_SPAWN: usize = 0;
    const F_VISIBLE: usize = 1;
    const F_RADAR: usize = 2;
    const F_TEXT: usize = 3;
    /// `RADARICON_GENERATOR`.
    const RADARICON_GENERATOR: f32 = 1.0;
    let (plr, txt, clr, btype) = (args[0][0], args[1], args[2], args[3]);
    let mut wp = env.field(plr, BUFF_TEAMWP)?;
    if !Vm::truth(wp) {
        let team = [env.field(plr, TEAM)?, 0, 0];
        let field = [env.field_ofs(BUFF_TEAMWP), 0, 0];
        wp = env.call(F_MARKER_SPAWN, &[txt, arg(0.0), arg(0.0), ent(plr), vec3([0.0, 0.0, 120.0]), ent(0), team, ent(plr), field, arg(1.0)])?[0];
        env.set_field(wp, VISIBLE, env.function(F_VISIBLE))?;
    }
    env.call(F_RADAR, &[ent(wp), arg(RADARICON_GENERATOR), clr])?;
    env.call(F_TEXT, &[ent(wp), clr, clr, clr])?;
    env.set_field(wp, BUFFS, btype[0])?;
    Ok(Some([env.vm.globals[0]; 3]))
}

/// `void Buffs_RemoveTeamWaypoint(entity plr)`: the player's team
/// waypoint let go, fading for half a second (`marker_Disown`).
pub(super) const BUFFS_REMOVE_TEAM_WAYPOINT: Rule = Rule {
    function: "Buffs_RemoveTeamWaypoint",
    cvar: "sv_rust_buffs_think",
    code: 0xfe215278857a9b6c,
    parms: &[1],
    returns: 0,
    fields: &["buff_teamwp"],
    globals: &[],
    calls: &["marker_Disown"],
    strings: &[],
    run: RuleRun::Acts(|env, args| {
        let wp = env.field(args[0][0], 0)?;
        env.call(0, &[ent(wp), arg(0.5)])?;
        Ok(Some([env.vm.globals[0]; 3]))
    }),
};

/// `void Buffs_ApplyVampire(void)`: once a second (`buff_vamp_nexttick`)
/// while it has ticks left, `self` heals a share of its Vampire pool
/// (`rm_heal`, up to `g_buffs_vampire_limit`, pausing the rot for
/// `g_buffs_vampire_pauserot`).
pub(super) const BUFFS_APPLY_VAMPIRE: Rule = Rule {
    function: "Buffs_ApplyVampire",
    cvar: "sv_rust_buffs_think",
    code: 0xf262c0a435a7d6a6,
    parms: &[],
    returns: 0,
    fields: &["buff_vamp_ticks", "buff_vamp_nexttick", "buff_vamp_healthpool"],
    globals: &["self", "time", "g_buffs_vampire_limit", "DEATH_RM_VAMPIRE", "g_buffs_vampire_pauserot"],
    calls: &["rm_heal"],
    strings: &[],
    run: RuleRun::Acts(buffs_apply_vampire),
};

fn buffs_apply_vampire(env: &mut RuleEnv, _: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    const TICKS: usize = 0;
    const NEXTTICK: usize = 1;
    const HEALTHPOOL: usize = 2;
    const G_SELF: usize = 0;
    const G_TIME: usize = 1;
    const G_LIMIT: usize = 2;
    const G_DEATH: usize = 3;
    const G_PAUSEROT: usize = 4;
    let me = env.global(G_SELF);
    if !(env.field_float(me, TICKS)? > 0.0 && env.global_float(G_TIME) > env.field_float(me, NEXTTICK)?) {
        return Ok(Some([env.vm.globals[0]; 3]));
    }
    let heal = super::qdiv(env.field_float(me, HEALTHPOOL)?, env.field_float(me, TICKS)?);
    let (limit, death, pauserot) = (env.global(G_LIMIT), env.global(G_DEATH), env.global(G_PAUSEROT));
    env.call(0, &[ent(me), ent(0), ent(me), arg(heal), arg(0.0), [limit, 0, 0], arg(0.0), [death, 0, 0], [pauserot, 0, 0], arg(0.0), vec3([0.0; 3]), vec3([0.0; 3])])?;
    let me = env.global(G_SELF);
    env.set_field_float(me, HEALTHPOOL, env.field_float(me, HEALTHPOOL)? - heal)?;
    env.set_field_float(me, TICKS, env.field_float(me, TICKS)? - 1.0)?;
    env.set_field_float(me, NEXTTICK, env.global_float(G_TIME) + 1.0)?;
    Ok(Some([env.vm.globals[0]; 3]))
}

/// `void Buffs_ApplyConduit(void)`: at most every half second
/// (`buff_conduit_next`), a Conduit (`self`) spends its pools: the
/// health and armour on its living team mates, the damage on its living
/// foes, each within `g_buffs_conduit_range` of the model over its head
/// (through warpzones), an arc drawn to each; a sound for each kind
/// done. Its pools are emptied, also when it lost the Conduit.
pub(super) const BUFFS_APPLY_CONDUIT: Rule = Rule {
    function: "Buffs_ApplyConduit",
    cvar: "sv_rust_buffs_think",
    code: 0x2941237ce444e48c,
    parms: &[],
    returns: 0,
    fields: &["buff_conduit_next", "buff_conduit_hpool", "buff_conduit_apool", "buff_conduit_dpool", "effective_buffs", "origin", "flags", "classname", "deadflag", "view_ofs"],
    globals: &["self", "time", "client_max_count", "warpzone_find_nearest_origin_length", "g_buffs_conduit_range", "DEATH_RM_CONDUIT"],
    calls: &["nextent", "vm_num_for_edict", "team_is_different_teams", "warpzone_find_nearest_origin", "arc_effect", "rm_heal", "damage", "vm_sound"],
    strings: &["kh/capture.wav", "misc/arc1.wav"],
    run: RuleRun::Acts(buffs_apply_conduit),
};

fn buffs_apply_conduit(env: &mut RuleEnv, _: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    const NEXT: usize = 0;
    const POOLS: [usize; 3] = [1, 2, 3];
    const EFFECTIVE: usize = 4;
    const ORIGIN: usize = 5;
    const FLAGS: usize = 6;
    const CLASSNAME: usize = 7;
    const DEADFLAG: usize = 8;
    const VIEW_OFS: usize = 9;
    const G_SELF: usize = 0;
    const G_TIME: usize = 1;
    const G_MAX: usize = 2;
    const G_LENGTH: usize = 3;
    const G_RANGE: usize = 4;
    const G_DEATH: usize = 5;
    const F_NEXTENT: usize = 0;
    const F_NUM: usize = 1;
    const F_DIFFERENT: usize = 2;
    const F_NEAREST: usize = 3;
    const F_ARC: usize = 4;
    const F_HEAL: usize = 5;
    const F_DAMAGE: usize = 6;
    const F_SOUND: usize = 7;
    const S_CAPTURE: usize = 0;
    const S_ARC: usize = 1;
    /// `CHAN_AUTO`, `ATTN_NORM`.
    const CHAN_AUTO: f32 = 0.0;
    const ATTN_NORM: f32 = 0.5;
    let me = env.global(G_SELF);
    if env.global_float(G_TIME) < env.field_float(me, NEXT)? {
        return Ok(Some([env.vm.globals[0]; 3]));
    }
    let [heal_h, heal_a, damage] = POOLS.map(|k| env.field_float(me, k).unwrap_or(0.0));
    let doheal = truth_f(heal_h) || truth_f(heal_a);
    let empty = |env: &mut RuleEnv| -> anyhow::Result<Option<[u32; 3]>> {
        let me = env.global(G_SELF);
        for k in POOLS {
            env.set_field_float(me, k, 0.0)?;
        }
        Ok(Some([env.vm.globals[0]; 3]))
    };
    if !doheal && !truth_f(damage) {
        return Ok(Some([env.vm.globals[0]; 3]));
    }
    if !present(env.field_float(me, EFFECTIVE)?, CONDUIT) {
        return empty(env);
    }
    let buff_org = add(env.field_vec(me, ORIGIN)?, OVERHEAD_OFFSET);
    let (mut healed, mut damaged) = (false, false);
    let mut plr = 0;
    loop {
        plr = super::antilag::next_player(env, plr, (FLAGS, CLASSNAME), (F_NEXTENT, F_NUM), G_MAX)?;
        if plr == 0 {
            break;
        }
        let me = env.global(G_SELF);
        if me == plr || env.field_true(plr, DEADFLAG)? {
            continue;
        }
        let sameteam = !Vm::truth(env.call(F_DIFFERENT, &[ent(me), ent(plr)])?[0]);
        if (sameteam && !doheal) || (!sameteam && !truth_f(damage)) {
            continue;
        }
        let eye = add(env.field_vec(plr, ORIGIN)?, env.field_vec(plr, VIEW_OFS)?);
        let o = env.call(F_NEAREST, &[vec3(buff_org), vec3(eye), arg(2.0)])?;
        let length = env.global_float(G_LENGTH);
        if length < 0.0 || length > env.global_float(G_RANGE) {
            continue;
        }
        env.call(F_ARC, &[vec3(buff_org), o, arg(0.0)])?;
        let me = env.global(G_SELF);
        let death = [env.global(G_DEATH), 0, 0];
        if sameteam {
            env.call(F_HEAL, &[ent(plr), ent(me), ent(me), arg(heal_h), arg(heal_a), arg(0.0), arg(0.0), death, arg(0.0), arg(0.0), o, vec3([0.0; 3])])?;
            healed = true;
        } else {
            let eye = add(env.field_vec(plr, ORIGIN)?, env.field_vec(plr, VIEW_OFS)?);
            env.call(F_DAMAGE, &[ent(plr), ent(me), ent(me), arg(damage), death, vec3(eye), vec3([0.0; 3])])?;
            damaged = true;
        }
    }
    if healed || damaged {
        for (done, sound) in [(healed, S_CAPTURE), (damaged, S_ARC)] {
            if done {
                let me = env.global(G_SELF);
                env.call(F_SOUND, &[ent(me), arg(CHAN_AUTO), env.string(sound), arg(0.4), arg(ATTN_NORM)])?;
            }
        }
        let me = env.global(G_SELF);
        env.set_field_float(me, NEXT, env.global_float(G_TIME) + 0.5)?;
    }
    empty(env)
}
