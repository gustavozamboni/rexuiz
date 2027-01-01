//! The port-o-launch (`server/weapon/porto.qc`): its two shots that make
//! the in- and out-portals where they land, bouncing off slick walls and
//! player clips, failing elsewhere. Switched by `sv_rust_weapon_porto`,
//! the weapon's requests (`weapon_porto`) by `sv_rust_weapon_think`.
//!
//! A shot's `effects` has `VM_EF_RED` for the in-portal's. A shot whose
//! owner is gone is left to the QuakeC (`Ok(None)`), whose
//! `entity_abort` stops there.

use super::{arg, ent, float, vec3};
use crate::vm::{Rule, RuleEnv, RuleRun, Vm};
use rexuiz_game::quakec::{add, bitand, bitor, dot, scale, sub};

/// `VM_EF_RED`: the in-portal's shot.
const EF_RED: i32 = 128;
/// `PROJECTILE_PORTO_RED`, `PROJECTILE_PORTO_BLUE`.
const PROJECTILE_PORTO_RED: f32 = 18.0;
const PROJECTILE_PORTO_BLUE: f32 = 17.0;
/// `CHAN_PROJECTILE`, `VOL_BASE`, `ATTN_NORM`.
const CHAN_PROJECTILE: f32 = 4.0;
const VOL_BASE: f32 = 0.7;
const ATTN_NORM: f32 = 0.5;

fn truth_f(x: f32) -> bool {
    Vm::truth(x.to_bits())
}

fn red(env: &RuleEnv, shot: u32, effects: usize) -> anyhow::Result<bool> {
    Ok(truth_f(bitand(env.field_float(shot, effects)?, EF_RED)))
}

/// `void(void) weapon_porto_success`: the shot (`self`) made its
/// portal: its owner's shot of that colour forgotten. It goes, but with
/// `g_balance_porto_old` a first one comes back as the other colour
/// (`HITTYPE_BOUNCE` then), the owner's out-shot.
pub(super) const WEAPON_PORTO_SUCCESS: Rule = Rule {
    function: "weapon_porto_success",
    cvar: "sv_rust_weapon_porto",
    code: 0x25810429d339d27f,
    parms: &[],
    returns: 0,
    fields: &["owner", "effects", "porto_current_in", "porto_current_out", "projectiledeathtype"],
    globals: &["self", "g_balance_porto_old", "HITTYPE_BOUNCE"],
    calls: &["remove", "projectile_update_with_type"],
    strings: &[],
    run: RuleRun::Acts(weapon_porto_success),
};

fn weapon_porto_success(env: &mut RuleEnv, _: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    const OWNER: usize = 0;
    const EFFECTS: usize = 1;
    const CURRENT_IN: usize = 2;
    const CURRENT_OUT: usize = 3;
    const DEATHTYPE: usize = 4;
    const G_SELF: usize = 0;
    const G_OLD: usize = 1;
    const G_BOUNCE: usize = 2;
    const F_REMOVE: usize = 0;
    const F_UPDATE: usize = 1;
    let me = env.global(G_SELF);
    let owner = env.field(me, OWNER)?;
    if !Vm::truth(owner) {
        return Ok(None);
    }
    let current = if red(env, me, EFFECTS)? { CURRENT_IN } else { CURRENT_OUT };
    // `NULL`, the never written global that is 0.
    env.set_field(owner, current, 0)?;
    let bounce = env.global_float(G_BOUNCE) as i32;
    if !truth_f(env.global_float(G_OLD)) || truth_f(bitand(env.field_float(me, DEATHTYPE)?, bounce)) {
        env.call(F_REMOVE, &[ent(me)])?;
        return Ok(Some([env.vm.globals[0]; 3]));
    }
    env.set_field_float(me, DEATHTYPE, bitor(env.field_float(me, DEATHTYPE)?, bounce))?;
    env.set_field(env.field(me, OWNER)?, CURRENT_OUT, me)?;
    // `BITXOR_ASSIGN`: `e + (RED - 2 * (e & RED))`.
    let e = env.field_float(me, EFFECTS)?;
    let flipped = e + (EF_RED as f32 - 2.0 * bitand(env.field_float(me, EFFECTS)?, EF_RED));
    env.set_field_float(me, EFFECTS, flipped)?;
    let kind = if red(env, me, EFFECTS)? { PROJECTILE_PORTO_RED } else { PROJECTILE_PORTO_BLUE };
    env.call(F_UPDATE, &[ent(me), arg(kind)])?;
    Ok(Some([env.vm.globals[0]; 3]))
}

/// `void(void) weapoon_porto_fail` (sic): the shot (`self`) made no
/// portal and goes, its owner's shot of that colour forgotten; with
/// `g_balance_porto_old` an out-shot failing after an in-portal alone
/// clears its owner's portals.
pub(super) const WEAPOON_PORTO_FAIL: Rule = Rule {
    function: "weapoon_porto_fail",
    cvar: "sv_rust_weapon_porto",
    code: 0xea2cbfed0ab68ee4,
    parms: &[],
    returns: 0,
    fields: &["owner", "effects", "portal_out", "portal_in", "porto_current_in", "porto_current_out"],
    globals: &["self", "g_balance_porto_old"],
    calls: &["portal_clear_all", "remove"],
    strings: &[],
    run: RuleRun::Acts(weapoon_porto_fail),
};

fn weapoon_porto_fail(env: &mut RuleEnv, _: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    const OWNER: usize = 0;
    const EFFECTS: usize = 1;
    const PORTAL_OUT: usize = 2;
    const PORTAL_IN: usize = 3;
    const CURRENT_IN: usize = 4;
    const CURRENT_OUT: usize = 5;
    const G_SELF: usize = 0;
    const G_OLD: usize = 1;
    const F_CLEAR_ALL: usize = 0;
    const F_REMOVE: usize = 1;
    let me = env.global(G_SELF);
    if !env.field_true(me, OWNER)? {
        return Ok(None);
    }
    if truth_f(env.global_float(G_OLD))
        && !red(env, me, EFFECTS)?
        && !env.field_true(env.field(me, OWNER)?, PORTAL_OUT)?
        && env.field_true(env.field(me, OWNER)?, PORTAL_IN)?
    {
        env.call(F_CLEAR_ALL, &[ent(env.field(me, OWNER)?)])?;
    }
    let me = env.global(G_SELF);
    let current = if red(env, me, EFFECTS)? { CURRENT_IN } else { CURRENT_OUT };
    env.set_field(env.field(me, OWNER)?, current, 0)?;
    env.call(F_REMOVE, &[ent(me)])?;
    Ok(Some([env.vm.globals[0]; 3]))
}

/// `void(void) weapon_porto_think`: a shot (`self`) out of time fails,
/// with no plane hit (`trace_plane_normal` zeroed); one whose owner is
/// now another player (`playerid`) just goes.
pub(super) const WEAPON_PORTO_THINK: Rule = Rule {
    function: "weapon_porto_think",
    cvar: "sv_rust_weapon_porto",
    code: 0x31d1e3e745981327,
    parms: &[],
    returns: 0,
    fields: &["owner", "playerid"],
    globals: &["self", "trace_plane_normal"],
    calls: &["remove", "weapoon_porto_fail"],
    strings: &[],
    run: RuleRun::Acts(weapon_porto_think),
};

fn weapon_porto_think(env: &mut RuleEnv, _: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    const OWNER: usize = 0;
    const PLAYERID: usize = 1;
    const G_SELF: usize = 0;
    const G_PLANE_NORMAL: usize = 1;
    const F_REMOVE: usize = 0;
    const F_FAIL: usize = 1;
    env.set_global_vec(G_PLANE_NORMAL, [0.0; 3]);
    let me = env.global(G_SELF);
    if env.field_float(env.field(me, OWNER)?, PLAYERID)? != env.field_float(me, PLAYERID)? {
        env.call(F_REMOVE, &[ent(me)])?;
    } else {
        env.call(F_FAIL, &[])?;
    }
    Ok(Some([env.vm.globals[0]; 3]))
}

/// `void(void) weapon_porto_touch`: a shot (`self`) touches `other`
/// (not a plugin's, not a portal, which handles it). On a creature it
/// goes on but standing on solid ground that is neither slick, a player
/// clip nor without impact; on another entity only through a content.
/// A shot whose owner is now another player goes; on a slick wall or a
/// player clip it bounces (its `right_vector` and angles reflected);
/// without impact it fails; else it makes its portal
/// (`portal_spawn_in_portal_at_trace`, `_out_`) or fails.
pub(super) const WEAPON_PORTO_TOUCH: Rule = Rule {
    function: "weapon_porto_touch",
    cvar: "sv_rust_weapon_porto",
    code: 0xdf5d35a31188dd9b,
    parms: &[],
    returns: 0,
    fields: &["classname", "iscreature", "origin", "mins", "owner", "playerid", "right_vector", "angles", "velocity", "effects", "portal_id", "portal_in"],
    globals: &[
        "self",
        "other",
        "trace_plane_normal",
        "trace_fraction",
        "trace_dphitq3surfaceflags",
        "trace_dphitcontents",
        "Q3SURFACEFLAG_SLICK",
        "Q3SURFACEFLAG_NOIMPACT",
    ],
    calls: &[
        "plugin_chain_projectile_touch_handle",
        "vm_traceline",
        "vm_sound",
        "remove",
        "sound_spam",
        "vectoangles",
        "weapoon_porto_fail",
        "portal_spawn_in_portal_at_trace",
        "print_to_spec",
        "weapon_porto_success",
        "portal_spawn_out_portal_at_trace",
    ],
    strings: &["portal", "porto/unsupported.wav", "porto/bounce.wav", "porto/create.wav", "^1In^7-portal created", "", "^4Out^7-portal created"],
    run: RuleRun::Acts(weapon_porto_touch),
};

fn weapon_porto_touch(env: &mut RuleEnv, _: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    const CLASSNAME: usize = 0;
    const ISCREATURE: usize = 1;
    const ORIGIN: usize = 2;
    const MINS: usize = 3;
    const OWNER: usize = 4;
    const PLAYERID: usize = 5;
    const RIGHT_VECTOR: usize = 6;
    const ANGLES: usize = 7;
    const VELOCITY: usize = 8;
    const EFFECTS: usize = 9;
    const PORTAL_ID: usize = 10;
    const PORTAL_IN: usize = 11;
    const G_SELF: usize = 0;
    const G_OTHER: usize = 1;
    const G_PLANE_NORMAL: usize = 2;
    const G_FRACTION: usize = 3;
    const G_Q3FLAGS: usize = 4;
    const G_CONTENTS: usize = 5;
    const G_SLICK: usize = 6;
    const G_NOIMPACT: usize = 7;
    const F_TOUCH_HANDLE: usize = 0;
    const F_TRACELINE: usize = 1;
    const F_SOUND: usize = 2;
    const F_REMOVE: usize = 3;
    const F_SOUND_SPAM: usize = 4;
    const F_VECTOANGLES: usize = 5;
    const F_FAIL: usize = 6;
    const F_SPAWN_IN: usize = 7;
    const F_PRINT_TO_SPEC: usize = 8;
    const F_SUCCESS: usize = 9;
    const F_SPAWN_OUT: usize = 10;
    const S_PORTAL: usize = 0;
    const S_UNSUPPORTED: usize = 1;
    const S_BOUNCE: usize = 2;
    const S_CREATE: usize = 3;
    const S_IN_CREATED: usize = 4;
    const S_EMPTY: usize = 5;
    const S_OUT_CREATED: usize = 6;
    /// `TRACE_MOVE_WORLDONLY`, `VM_DPCONTENTS_PLAYERCLIP`, `PRINT_CENTER`.
    const MOVE_WORLDONLY: f32 = 3.0;
    const PLAYERCLIP: i32 = 256;
    const PRINT_CENTER: f32 = 0.0;
    if Vm::truth(env.call(F_TOUCH_HANDLE, &[])?[0]) {
        return Ok(Some([env.vm.globals[0]; 3]));
    }
    let other = env.global(G_OTHER);
    if env.vm.string(env.field(other, CLASSNAME)? as i32) == env.vm.string(env.string(S_PORTAL)[0] as i32) {
        return Ok(Some([env.vm.globals[0]; 3]));
    }
    let norm = env.global_vec(G_PLANE_NORMAL);
    let flag = |env: &RuleEnv, k: usize| truth_f(bitand(env.global_float(G_Q3FLAGS), env.global_float(k) as i32));
    let slick_or_clip = |env: &RuleEnv| flag(env, G_SLICK) || truth_f(bitand(env.global_float(G_CONTENTS), PLAYERCLIP));
    if Vm::truth(other) {
        if env.field_true(other, ISCREATURE)? {
            let feet = |env: &RuleEnv| -> anyhow::Result<[f32; 3]> {
                let mins_z = env.field_vec(other, MINS)?[2];
                Ok(add(env.field_vec(other, ORIGIN)?, scale([0.0, 0.0, 1.0], mins_z)))
            };
            let from = add(feet(env)?, [0.0, 0.0, 1.0]);
            let to = add(feet(env)?, [0.0, 0.0, -1.0]);
            let me = env.global(G_SELF);
            env.call(F_TRACELINE, &[vec3(from), vec3(to), arg(MOVE_WORLDONLY), ent(me)])?;
            if env.global_float(G_FRACTION) >= 1.0 || slick_or_clip(env) || flag(env, G_NOIMPACT) {
                return Ok(Some([env.vm.globals[0]; 3]));
            }
        } else if env.global_float(G_CONTENTS) == 0.0 {
            return Ok(Some([env.vm.globals[0]; 3]));
        }
    }
    let me = env.global(G_SELF);
    let sound = |env: &mut RuleEnv, f: usize, s: usize| -> anyhow::Result<()> {
        let me = env.global(G_SELF);
        env.call(f, &[ent(me), arg(CHAN_PROJECTILE), env.string(s), arg(VOL_BASE), arg(ATTN_NORM)])?;
        Ok(())
    };
    if env.field_float(env.field(me, OWNER)?, PLAYERID)? != env.field_float(me, PLAYERID)? {
        sound(env, F_SOUND, S_UNSUPPORTED)?;
        env.call(F_REMOVE, &[ent(env.global(G_SELF))])?;
    } else if slick_or_clip(env) {
        sound(env, F_SOUND_SPAM, S_BOUNCE)?;
        // Reflected on the plane: `v - 2 * n * (v * n)`.
        let me = env.global(G_SELF);
        let reflect = |v: [f32; 3], n: [f32; 3]| sub(v, scale(scale(n, 2.0), dot(v, n)));
        let n = env.global_vec(G_PLANE_NORMAL);
        env.set_field_vec(me, RIGHT_VECTOR, reflect(env.field_vec(me, RIGHT_VECTOR)?, n))?;
        let v = reflect(env.field_vec(me, VELOCITY)?, env.global_vec(G_PLANE_NORMAL));
        let angles = env.call(F_VECTOANGLES, &[vec3(v)])?.map(f32::from_bits);
        env.set_field_vec(me, ANGLES, angles)?;
    } else if flag(env, G_NOIMPACT) {
        sound(env, F_SOUND, S_UNSUPPORTED)?;
        env.call(F_FAIL, &[])?;
    } else {
        let is_in = red(env, me, EFFECTS)?;
        let owner = env.field(me, OWNER)?;
        let right = env.field_vec(me, RIGHT_VECTOR)?;
        let made = env.call(if is_in { F_SPAWN_IN } else { F_SPAWN_OUT }, &[ent(owner), vec3(right)])?;
        if Vm::truth(made[0]) {
            let me = env.global(G_SELF);
            if is_in {
                let id = env.field(env.field(env.field(me, OWNER)?, PORTAL_IN)?, PORTAL_ID)?;
                env.set_field(me, PORTAL_ID, id)?;
            }
            sound(env, F_SOUND, S_CREATE)?;
            if !is_in {
                env.set_global_vec(G_PLANE_NORMAL, norm);
            }
            let owner = env.field(env.global(G_SELF), OWNER)?;
            let (text, empty) = (env.string(if is_in { S_IN_CREATED } else { S_OUT_CREATED }), env.string(S_EMPTY));
            env.call(F_PRINT_TO_SPEC, &[ent(owner), arg(PRINT_CENTER), text, empty, empty, empty])?;
            env.call(F_SUCCESS, &[])?;
        } else {
            sound(env, F_SOUND, S_UNSUPPORTED)?;
            if is_in {
                env.set_global_vec(G_PLANE_NORMAL, norm);
            }
            env.call(F_FAIL, &[])?;
        }
    }
    Ok(Some([env.vm.globals[0]; 3]))
}

/// `float(entity to, float sf) weapon_porto_send`: the porto's
/// indicator to its player (`NET_CSQC_PORTO`). Returns `TRUE`.
pub(super) const WEAPON_PORTO_SEND: Rule = Rule {
    function: "weapon_porto_send",
    cvar: "sv_rust_weapon_porto",
    code: 0x6b6f46ef99b6109c,
    parms: &[1, 1],
    returns: 1,
    fields: &[],
    globals: &[],
    calls: &["vm_WriteByte"],
    strings: &[],
    run: RuleRun::Acts(weapon_porto_send),
};

fn weapon_porto_send(env: &mut RuleEnv, _: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    /// `MSG_ENTITY`, `NET_CSQC_PORTO`.
    const MSG_ENTITY: f32 = 5.0;
    const NET_CSQC_PORTO: f32 = 41.0;
    env.call(0, &[arg(MSG_ENTITY), arg(NET_CSQC_PORTO)])?;
    Ok(float(1.0))
}

/// `void(float out) weapon_porto_attack`: `self` shoots an in-shot
/// (red) or, with `out`, an out-shot, always from its eye, bouncing
/// (`MOVETYPE_BOUNCEMISSILE`) at `g_balance_porto_primary_speed` (faster
/// with strength) for `_lifetime`, its `right_vector` kept for the
/// portal's orientation.
pub(super) const WEAPON_PORTO_ATTACK: Rule = Rule {
    function: "weapon_porto_attack",
    cvar: "sv_rust_weapon_porto",
    code: 0xfaf92ef2cf9b242b,
    parms: &[1],
    returns: 0,
    fields: &[
        "origin",
        "view_ofs",
        "movetype",
        "playerid",
        "classname",
        "bot_dodge",
        "bot_dodgerating",
        "porto_current_out",
        "effects",
        "porto_current_in",
        "scale",
        "nextthink",
        "think",
        "touch",
        "velocity",
        "items",
        "right_vector",
        "dphitcontentsmask",
    ],
    globals: &[
        "self",
        "time",
        "v_forward",
        "v_right",
        "weapon_shotorg",
        "weapon_shotdir",
        "g_balance_porto_primary_lifetime",
        "g_balance_porto_primary_speed",
        "g_balance_powerup_strength_force",
    ],
    calls: &[
        "weapon_setup_shotdir",
        "projectile",
        "setorigin",
        "weapon_porto_think",
        "weapon_porto_touch",
        "weapon_setup_projectile_velocity",
        "vectoangles",
        "makevectors",
    ],
    strings: &["porto/fire.wav", "porto"],
    run: RuleRun::Acts(weapon_porto_attack),
};

fn weapon_porto_attack(env: &mut RuleEnv, args: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    const ORIGIN: usize = 0;
    const VIEW_OFS: usize = 1;
    const MOVETYPE: usize = 2;
    const PLAYERID: usize = 3;
    const CLASSNAME: usize = 4;
    const BOT_DODGE: usize = 5;
    const BOT_DODGERATING: usize = 6;
    const CURRENT_OUT: usize = 7;
    const EFFECTS: usize = 8;
    const CURRENT_IN: usize = 9;
    const SCALE: usize = 10;
    const NEXTTHINK: usize = 11;
    const THINK: usize = 12;
    const TOUCH: usize = 13;
    const VELOCITY: usize = 14;
    const ITEMS: usize = 15;
    const RIGHT_VECTOR: usize = 16;
    const HITCONTENTS: usize = 17;
    const G_SELF: usize = 0;
    const G_TIME: usize = 1;
    const G_FORWARD: usize = 2;
    const G_RIGHT: usize = 3;
    const G_SHOTORG: usize = 4;
    const G_SHOTDIR: usize = 5;
    const G_LIFETIME: usize = 6;
    const G_SPEED: usize = 7;
    const G_STRENGTH_FORCE: usize = 8;
    const F_SHOTDIR: usize = 0;
    const F_PROJECTILE: usize = 1;
    const F_SETORIGIN: usize = 2;
    const F_THINK: usize = 3;
    const F_TOUCH: usize = 4;
    const F_VELOCITY: usize = 5;
    const F_VECTOANGLES: usize = 6;
    const F_MAKEVECTORS: usize = 7;
    const S_SOUND: usize = 0;
    const S_PORTO: usize = 1;
    /// `VM_MOVETYPE_BOUNCEMISSILE`, `ITEM_STRENGTH`,
    /// `VM_DPCONTENTS_SOLID | VM_DPCONTENTS_BODY | VM_DPCONTENTS_PLAYERCLIP`.
    const MOVETYPE_BOUNCEMISSILE: f32 = 11.0;
    const ITEM_STRENGTH: i32 = 4194304;
    const PORTO_HITCONTENTS: f32 = 289.0;
    let out = Vm::truth(args[0][0]);
    let me = env.global(G_SELF);
    let forward = env.global_vec(G_FORWARD);
    env.call(F_SHOTDIR, &[ent(me), vec3(forward), arg(4.0), env.string(S_SOUND), arg(0.0)])?;
    let forward = env.global_vec(G_FORWARD);
    env.set_global_vec(G_SHOTDIR, forward);
    let me = env.global(G_SELF);
    let eye = add(env.field_vec(me, ORIGIN)?, env.field_vec(me, VIEW_OFS)?);
    let off = sub(sub(env.global_vec(G_SHOTORG), env.field_vec(me, ORIGIN)?), env.field_vec(me, VIEW_OFS)?);
    let along = scale(forward, dot(off, forward));
    env.set_global_vec(G_SHOTORG, add(eye, along));
    let kind = if out { PROJECTILE_PORTO_BLUE } else { PROJECTILE_PORTO_RED };
    let gren = env.call(F_PROJECTILE, &[arg(1.0), arg(kind), arg(1.0), ent(me)])?[0];
    env.set_field_float(gren, MOVETYPE, MOVETYPE_BOUNCEMISSILE)?;
    let me = env.global(G_SELF);
    env.set_field(gren, PLAYERID, env.field(me, PLAYERID)?)?;
    env.set_field(gren, CLASSNAME, env.string(S_PORTO)[0])?;
    env.set_field_float(gren, BOT_DODGE, 1.0)?;
    env.set_field_float(gren, BOT_DODGERATING, 200.0)?;
    if out {
        env.set_field(me, CURRENT_OUT, gren)?;
    } else {
        env.set_field_float(gren, EFFECTS, EF_RED as f32)?;
        env.set_field(me, CURRENT_IN, gren)?;
    }
    env.set_field_float(gren, SCALE, 4.0)?;
    env.call(F_SETORIGIN, &[ent(gren), vec3(env.global_vec(G_SHOTORG))])?;
    env.set_field_float(gren, NEXTTHINK, env.global_float(G_TIME) + env.global_float(G_LIFETIME))?;
    env.set_field(gren, THINK, env.function(F_THINK))?;
    env.set_field(gren, TOUCH, env.function(F_TOUCH))?;
    env.set_field_vec(gren, VELOCITY, scale(env.global_vec(G_SHOTDIR), env.global_float(G_SPEED)))?;
    let me = env.global(G_SELF);
    if truth_f(bitand(env.field_float(me, ITEMS)?, ITEM_STRENGTH)) {
        env.set_field_vec(gren, VELOCITY, scale(env.field_vec(gren, VELOCITY)?, env.global_float(G_STRENGTH_FORCE)))?;
    }
    env.call(F_VELOCITY, &[ent(gren)])?;
    let me = env.global(G_SELF);
    env.set_field(gren, PLAYERID, env.field(me, PLAYERID)?)?;
    let angles = env.call(F_VECTOANGLES, &[vec3(env.field_vec(gren, VELOCITY)?)])?;
    env.call(F_MAKEVECTORS, &[angles])?;
    env.set_field_vec(gren, RIGHT_VECTOR, env.global_vec(G_RIGHT))?;
    env.set_field_float(gren, HITCONTENTS, PORTO_HITCONTENTS)?;
    Ok(Some([env.vm.globals[0]; 3]))
}

/// `float(float req) weapon_porto`, the porto's requests, `self` the
/// player. Its think: the attack shoots an in-shot when none is out;
/// the second attack an out-shot, or with `g_balance_porto_old` clears
/// the player's portals and shots. Its setup gives a real client the
/// old porto's indicator; its reset forgets the shots; its clear removes
/// the indicator, the portals at death with
/// `g_balance_porto_remove_on_death`, and the shots. The bots' aim, the
/// precaches and the settings' cache are left to the QuakeC. Switched
/// by `sv_rust_weapon_think`.
pub(super) const WEAPON_PORTO: Rule = Rule {
    function: "weapon_porto",
    cvar: "sv_rust_weapon_think",
    code: 0x267d948dfe3c50ef,
    parms: &[1],
    returns: 1,
    fields: &["button0", "button3", "porto_current_in", "porto_current_out", "porto_indicator", "viewmodelforclient", "health", "deadflag"],
    globals: &[
        "self",
        "g_balance_porto_primary_refire",
        "g_balance_porto_primary_animtime",
        "g_balance_porto_old",
        "g_balance_porto_remove_on_death",
        "DEAD_NO",
        "weapon_deathtypestring",
        "weapon_fragprefix",
        "weapon_fragannounce",
        "sv_announcer_extra_telefrag",
    ],
    calls: &["weapon_prepareattack", "weapon_porto_attack", "weapon_thinkf", "weapon_ready", "portal_clear_all", "weapon_porto_remove", "clienttype", "spawn", "net_link_entity", "weapon_porto_send", "remove"],
    strings: &["did the impossible", "^6TELE", "was telefragged by"],
    run: RuleRun::Acts(weapon_porto),
};

fn weapon_porto(env: &mut RuleEnv, args: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    const BUTTON_ATCK: usize = 0;
    const BUTTON_ATCK2: usize = 1;
    const CURRENT_IN: usize = 2;
    const CURRENT_OUT: usize = 3;
    const INDICATOR: usize = 4;
    const VIEWMODELFORCLIENT: usize = 5;
    const HEALTH: usize = 6;
    const DEADFLAG: usize = 7;
    const G_SELF: usize = 0;
    const G_REFIRE: usize = 1;
    const G_ANIMTIME: usize = 2;
    const G_OLD: usize = 3;
    const G_REMOVE_ON_DEATH: usize = 4;
    const G_DEAD_NO: usize = 5;
    const G_DEATHTYPESTRING: usize = 6;
    const G_FRAGPREFIX: usize = 7;
    const G_FRAGANNOUNCE: usize = 8;
    const G_TELEFRAG: usize = 9;
    const F_PREPARE: usize = 0;
    const F_ATTACK: usize = 1;
    const F_THINKF: usize = 2;
    const F_READY: usize = 3;
    const F_CLEAR_ALL: usize = 4;
    const F_REMOVE_SHOTS: usize = 5;
    const F_CLIENTTYPE: usize = 6;
    const F_SPAWN: usize = 7;
    const F_LINK: usize = 8;
    const F_SEND: usize = 9;
    const F_REMOVE: usize = 10;
    const S_SUICIDE: usize = 0;
    const S_PREFIX: usize = 1;
    const S_KILL: usize = 2;
    /// `VM_CLIENTTYPE_REAL`.
    const CLIENTTYPE_REAL: f32 = 1.0;
    let req = f32::from_bits(args[0][0]);
    let me = env.global(G_SELF);
    let done = Ok(Some(arg(1.0)));
    let old = truth_f(env.global_float(G_OLD));
    match req {
        // The bots' aim, the precache, the settings' cache.
        3.0 | 4.0 | 10.0 => return Ok(None),
        2.0 => {}
        1.0 => {
            if old && !env.field_true(me, INDICATOR)? && f32::from_bits(env.call(F_CLIENTTYPE, &[ent(me)])?[0]) == CLIENTTYPE_REAL {
                let indicator = env.call(F_SPAWN, &[])?[0];
                env.set_field(me, INDICATOR, indicator)?;
                let send = env.function(F_SEND);
                env.call(F_LINK, &[ent(env.field(me, INDICATOR)?), arg(0.0), arg(0.0), [send, 0, 0]])?;
                env.set_field(env.field(me, INDICATOR)?, VIEWMODELFORCLIENT, me)?;
            }
            return done;
        }
        5.0 => {
            env.set_global(G_DEATHTYPESTRING, env.string(S_SUICIDE)[0]);
            return done;
        }
        6.0 => {
            env.set_global(G_FRAGPREFIX, env.string(S_PREFIX)[0]);
            env.set_global(G_DEATHTYPESTRING, env.string(S_KILL)[0]);
            env.set_global(G_FRAGANNOUNCE, env.global(G_TELEFRAG));
            return done;
        }
        8.0 => {
            env.set_field(me, CURRENT_IN, 0)?;
            env.set_field(me, CURRENT_OUT, 0)?;
            return done;
        }
        9.0 => {
            if env.field_true(me, INDICATOR)? {
                env.call(F_REMOVE, &[ent(env.field(me, INDICATOR)?)])?;
                env.set_field(me, INDICATOR, 0)?;
            }
            if truth_f(env.global_float(G_REMOVE_ON_DEATH))
                && (env.field_float(me, HEALTH)? <= 0.0 || env.field_float(me, DEADFLAG)? != env.global_float(G_DEAD_NO))
            {
                env.call(F_CLEAR_ALL, &[ent(me)])?;
            }
            env.call(F_REMOVE_SHOTS, &[ent(env.global(G_SELF))])?;
            return done;
        }
        _ => return done,
    }
    let prepare = |env: &mut RuleEnv| -> anyhow::Result<bool> { Ok(Vm::truth(env.call(F_PREPARE, &[arg(0.0), [env.global(G_REFIRE), 0, 0]])?[0])) };
    let shoot = |env: &mut RuleEnv, out: f32| -> anyhow::Result<()> {
        env.call(F_ATTACK, &[arg(out)])?;
        env.call(F_THINKF, &[arg(0.0), [env.global(G_ANIMTIME), 0, 0], [env.function(F_READY), 0, 0]])?;
        Ok(())
    };
    if env.field_true(me, BUTTON_ATCK)? && !env.field_true(me, CURRENT_IN)? && prepare(env)? {
        shoot(env, 0.0)?;
    }
    let me = env.global(G_SELF);
    if env.field_true(me, BUTTON_ATCK2)? {
        if truth_f(env.global_float(G_OLD)) {
            env.call(F_CLEAR_ALL, &[ent(me)])?;
            env.call(F_REMOVE_SHOTS, &[ent(env.global(G_SELF))])?;
        } else if !env.field_true(me, CURRENT_OUT)? && prepare(env)? {
            shoot(env, 1.0)?;
        }
    }
    done
}
