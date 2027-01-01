//! The grappling hook (`server/hook.qc`) and its pull
//! (`client-server/physics/hook.qc`): the hook a player throws, what it
//! catches and follows, its damage, its messages to the clients, and
//! the player's move along its rope. Switched by `sv_rust_hook`, with
//! `physics_hook` by `sv_rust_hook_physics`.
//!
//! A hook is two entities: the missile (`classname "grapplinghook"`,
//! the player's `.hook`) and its sender (the missile's `.hook`), which
//! thinks every frame for it and carries its network messages.
//!
//! The vector arithmetic keeps QuakeC's `f32` steps in its order; `~x`
//! is QuakeC's `-1 - x` then `&`, and `/ 200` was compiled by fteqcc
//! into `* 0.005`, kept as is.

use super::{arg, ent, float, qdiv, vec3};
use crate::vm::{Rule, RuleEnv, RuleRun, Vm};
use rexuiz_game::quakec::{add, bitand, bitor, dot, scale, sub};

/// `VM_MOVETYPE_NONE`, `VM_MOVETYPE_FOLLOW`.
const MOVETYPE_NONE: f32 = 0.0;
const MOVETYPE_FOLLOW: f32 = 12.0;
/// `VM_MOVETYPE_FLY`, `VM_MOVETYPE_TOSS`.
const MOVETYPE_FLY: f32 = 5.0;
const MOVETYPE_TOSS: f32 = 6.0;
/// `VM_SOLID_NOT`, `VM_SOLID_CORPSE`.
const SOLID_NOT: f32 = 0.0;
const SOLID_CORPSE: f32 = 5.0;
/// `VM_DPCONTENTS_SOLID | VM_DPCONTENTS_BODY | VM_DPCONTENTS_CORPSE`.
const HOOK_HITCONTENTS: f32 = 97.0;
/// `VM_EF_LOWPRECISION`.
const EF_LOWPRECISION: f32 = 4194304.0;
/// `HOOK_WEAPON`, the weapon's number.
const HOOK_WEAPON: f32 = 12.0;
/// `CHAN_PROJECTILE`, `CHAN_WEAPON2`, `VOL_BASE`, `ATTN_NORM`.
const CHAN_PROJECTILE: f32 = 4.0;
const CHAN_WEAPON2: f32 = 5.0;
const VOL_BASE: f32 = 0.7;
const ATTN_NORM: f32 = 0.5;
/// `NET_CSQC_HOOK`, `NET_CSQC_PHYSICS_HOOK`, `MSG_ENTITY`.
const NET_CSQC_HOOK: f32 = 35.0;
const NET_CSQC_PHYSICS_HOOK: f32 = 24.0;
const MSG_ENTITY: f32 = 5.0;
/// `FLAG_ONGROUND`.
const FLAG_ONGROUND: i32 = 512;
/// The hook's `.state` once it holds on to something.
const LATCHED: f32 = 1.0;

fn truth_f(x: f32) -> bool {
    Vm::truth(x.to_bits())
}

/// `x &= ~bit` as QuakeC computes it: `x & (-1 - bit)`.
fn clear_bit(x: f32, bit: f32) -> f32 {
    bitand(x, (-1.0 - bit) as i32)
}

/// QuakeC's `a != b` on vectors: any component differs (a NaN too).
fn vec_ne(a: [f32; 3], b: [f32; 3]) -> bool {
    a[0] != b[0] || a[1] != b[1] || a[2] != b[2]
}

/// `void(entity ent, entity e) hook_follow`: the hook `ent` follows
/// `e` from now on (`MOVETYPE_FOLLOW`), its place and angles kept
/// relative to `e`'s; a hook thrown before the match starts is taken
/// back from `self` (sic, the QuakeC's), and a living player caught
/// hears `sv_announcer_extra_hooked` with the thrower.
pub(super) const HOOK_FOLLOW: Rule = Rule {
    function: "hook_follow",
    cvar: "sv_rust_hook",
    code: 0xf93082dc695f8ffd,
    parms: &[1, 1],
    returns: 0,
    fields: &[
        "movetype",
        "solid",
        "aiment",
        "takedamage",
        "hook_attack_time",
        "punchangle",
        "angles",
        "view_ofs",
        "origin",
        "v_angle",
        "aiment_classname",
        "classname",
        "aiment_deadflag",
        "deadflag",
        "owner",
    ],
    globals: &["self", "time", "g_balance_grapplehook_damage_interval", "map_starttime", "sv_announcer_extra_hooked"],
    calls: &["str_zone_ifneeded", "hook_remove", "announce"],
    strings: &["player", ""],
    run: RuleRun::Acts(hook_follow),
};

fn hook_follow(env: &mut RuleEnv, args: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    const MOVETYPE: usize = 0;
    const SOLID: usize = 1;
    const AIMENT: usize = 2;
    const TAKEDAMAGE: usize = 3;
    const ATTACK_TIME: usize = 4;
    const PUNCHANGLE: usize = 5;
    const ANGLES: usize = 6;
    const VIEW_OFS: usize = 7;
    const ORIGIN: usize = 8;
    const V_ANGLE: usize = 9;
    const AIMENT_CLASSNAME: usize = 10;
    const CLASSNAME: usize = 11;
    const AIMENT_DEADFLAG: usize = 12;
    const DEADFLAG: usize = 13;
    const OWNER: usize = 14;
    const G_SELF: usize = 0;
    const G_TIME: usize = 1;
    const G_INTERVAL: usize = 2;
    const G_STARTTIME: usize = 3;
    const G_ANNOUNCER: usize = 4;
    const F_ZONE: usize = 0;
    const F_REMOVE: usize = 1;
    const F_ANNOUNCE: usize = 2;
    const S_PLAYER: usize = 0;
    const S_EMPTY: usize = 1;
    let (hook, e) = (args[0][0], args[1][0]);
    env.set_field_float(hook, MOVETYPE, MOVETYPE_FOLLOW)?;
    env.set_field_float(hook, SOLID, SOLID_NOT)?;
    env.set_field(hook, AIMENT, e)?;
    let aiment = env.field(hook, AIMENT)?;
    if env.field_true(aiment, TAKEDAMAGE)? {
        env.set_field_float(hook, ATTACK_TIME, env.global_float(G_TIME) + env.global_float(G_INTERVAL))?;
    }
    env.set_field_vec(hook, PUNCHANGLE, env.field_vec(e, ANGLES)?)?;
    env.set_field_vec(hook, VIEW_OFS, sub(env.field_vec(hook, ORIGIN)?, env.field_vec(e, ORIGIN)?))?;
    env.set_field_vec(hook, V_ANGLE, sub(env.field_vec(hook, ANGLES)?, env.field_vec(e, ANGLES)?))?;
    let classname = env.field(e, CLASSNAME)?;
    let zoned = env.call(F_ZONE, &[[classname, 0, 0]])?[0];
    env.set_field(hook, AIMENT_CLASSNAME, zoned)?;
    env.set_field_float(hook, AIMENT_DEADFLAG, env.field_float(e, DEADFLAG)?)?;
    if env.global_float(G_TIME) < env.global_float(G_STARTTIME) {
        env.call(F_REMOVE, &[ent(env.global(G_SELF))])?;
    }
    let announcer = env.global(G_ANNOUNCER);
    if env.vm.string(announcer as i32) != env.vm.string(env.string(S_EMPTY)[0] as i32)
        && env.vm.string(env.field(e, CLASSNAME)? as i32) == env.vm.string(env.string(S_PLAYER)[0] as i32)
        && env.field_float(e, DEADFLAG)? == 0.0
    {
        let empty = env.string(S_EMPTY);
        env.call(F_ANNOUNCE, &[ent(e), [announcer, 0, 0], empty])?;
        let owner = env.field(hook, OWNER)?;
        env.call(F_ANNOUNCE, &[ent(owner), [env.global(G_ANNOUNCER), 0, 0], empty])?;
    }
    Ok(Some([env.vm.globals[0]; 3]))
}

/// `float(entity ent) hook_lost_follow`: whether the entity the hook
/// follows was freed, or is no longer what it caught (another class
/// name or another `deadflag`).
pub(super) const HOOK_LOST_FOLLOW: Rule = Rule {
    function: "hook_lost_follow",
    cvar: "sv_rust_hook",
    code: 0x980f79e4648a9c90,
    parms: &[1],
    returns: 1,
    fields: &["aiment", "classname", "aiment_classname", "deadflag", "aiment_deadflag"],
    globals: &[],
    calls: &["wasfreed"],
    strings: &[],
    run: RuleRun::Acts(hook_lost_follow),
};

fn hook_lost_follow(env: &mut RuleEnv, args: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    const AIMENT: usize = 0;
    const CLASSNAME: usize = 1;
    const AIMENT_CLASSNAME: usize = 2;
    const DEADFLAG: usize = 3;
    const AIMENT_DEADFLAG: usize = 4;
    const F_WASFREED: usize = 0;
    let hook = args[0][0];
    if !env.field_true(hook, AIMENT)? {
        return Ok(float(0.0));
    }
    let aiment = env.field(hook, AIMENT)?;
    if Vm::truth(env.call(F_WASFREED, &[ent(aiment)])?[0]) {
        return Ok(float(1.0));
    }
    let aiment = env.field(hook, AIMENT)?;
    let lost = env.vm.string(env.field(aiment, CLASSNAME)? as i32) != env.vm.string(env.field(hook, AIMENT_CLASSNAME)? as i32)
        || env.field_float(env.field(hook, AIMENT)?, DEADFLAG)? != env.field_float(hook, AIMENT_DEADFLAG)?;
    Ok(float(if lost { 1.0 } else { 0.0 }))
}

/// `void(entity _hook) hook_remove`: takes a hook back, its sender
/// too; its owner forgets it only when it is still its hook. Anything
/// but a `"grapplinghook"` (`world` too) is left alone.
pub(super) const HOOK_REMOVE: Rule = Rule {
    function: "hook_remove",
    cvar: "sv_rust_hook",
    code: 0x45554b9a17c855a1,
    parms: &[1],
    returns: 0,
    fields: &["classname", "owner", "hook", "aiment_classname"],
    globals: &["world"],
    calls: &["str_unzone_ifneeded", "remove"],
    strings: &["grapplinghook"],
    run: RuleRun::Acts(hook_remove),
};

fn hook_remove(env: &mut RuleEnv, args: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    const CLASSNAME: usize = 0;
    const OWNER: usize = 1;
    const HOOK: usize = 2;
    const AIMENT_CLASSNAME: usize = 3;
    const G_WORLD: usize = 0;
    const F_UNZONE: usize = 0;
    const F_REMOVE: usize = 1;
    const S_HOOK: usize = 0;
    let hook = args[0][0];
    if hook == env.global(G_WORLD) {
        return Ok(Some([env.vm.globals[0]; 3]));
    }
    if env.vm.string(env.field(hook, CLASSNAME)? as i32) != env.vm.string(env.string(S_HOOK)[0] as i32) {
        return Ok(Some([env.vm.globals[0]; 3]));
    }
    let mut owner = env.field(hook, OWNER)?;
    if env.field(owner, HOOK)? != hook {
        owner = 0;
    }
    let name = env.field(hook, AIMENT_CLASSNAME)?;
    env.call(F_UNZONE, &[[name, 0, 0]])?;
    let sender = env.field(hook, HOOK)?;
    env.call(F_REMOVE, &[ent(sender)])?;
    env.call(F_REMOVE, &[ent(hook)])?;
    if Vm::truth(owner) {
        env.set_field(owner, HOOK, env.global(G_WORLD))?;
    }
    Ok(Some([env.vm.globals[0]; 3]))
}

/// `void() hook_stop`: the hook (`self`) holds on where it is: impact
/// effect and sound, latched (`state 1`), no longer moving nor
/// touching, its rope length to be set again (`-1`) and sent.
pub(super) const HOOK_STOP: Rule = Rule {
    function: "hook_stop",
    cvar: "sv_rust_hook",
    code: 0x85d2c8a4a04f588,
    parms: &[],
    returns: 0,
    fields: &["origin", "state", "hook", "think", "nextthink", "touch", "velocity", "movetype", "hook_length", "SendFlags"],
    globals: &["self", "time"],
    calls: &["particleeffectnum", "pointparticles", "vm_sound", "hook_think", "stdproc_nothing"],
    strings: &["grapple_impact", "weapons/hook_impact.wav"],
    run: RuleRun::Acts(hook_stop),
};

fn hook_stop(env: &mut RuleEnv, _: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    const ORIGIN: usize = 0;
    const STATE: usize = 1;
    const HOOK: usize = 2;
    const THINK: usize = 3;
    const NEXTTHINK: usize = 4;
    const TOUCH: usize = 5;
    const VELOCITY: usize = 6;
    const MOVETYPE: usize = 7;
    const LENGTH: usize = 8;
    const SENDFLAGS: usize = 9;
    const G_SELF: usize = 0;
    const G_TIME: usize = 1;
    const F_EFFECTNUM: usize = 0;
    const F_PARTICLES: usize = 1;
    const F_SOUND: usize = 2;
    const F_THINK: usize = 3;
    const F_NOTHING: usize = 4;
    const S_IMPACT: usize = 0;
    const S_SOUND: usize = 1;
    let effect = env.call(F_EFFECTNUM, &[env.string(S_IMPACT)])?;
    let me = env.global(G_SELF);
    env.call(F_PARTICLES, &[effect, vec3(env.field_vec(me, ORIGIN)?), vec3([0.0; 3]), arg(1.0)])?;
    let me = env.global(G_SELF);
    env.call(F_SOUND, &[ent(me), arg(CHAN_PROJECTILE), env.string(S_SOUND), arg(VOL_BASE), arg(ATTN_NORM)])?;
    let me = env.global(G_SELF);
    env.set_field_float(me, STATE, LATCHED)?;
    let think = env.function(F_THINK);
    env.set_field(env.field(me, HOOK)?, THINK, think)?;
    env.set_field_float(env.field(me, HOOK)?, NEXTTHINK, env.global_float(G_TIME))?;
    env.set_field(me, TOUCH, env.function(F_NOTHING))?;
    env.set_field_vec(me, VELOCITY, [0.0; 3])?;
    env.set_field_float(me, MOVETYPE, MOVETYPE_NONE)?;
    env.set_field_float(me, LENGTH, -1.0)?;
    let sender = env.field(me, HOOK)?;
    env.set_field_float(sender, SENDFLAGS, bitor(env.field_float(sender, SENDFLAGS)?, 16))?;
    Ok(Some([env.vm.globals[0]; 3]))
}

/// `float(entity to, float sf) hook_send`: the hook's message to a
/// client, sent by its sender (`self`). The low four bits of `sf` say
/// what goes (1 the owner's number, 2 the rope's start on the gun,
/// 4 the hook's end, 8 the hand's end), and 16, the rope's length,
/// goes too to the owner of a latched hook. Returns `TRUE`.
pub(super) const HOOK_SEND: Rule = Rule {
    function: "hook_send",
    cvar: "sv_rust_hook",
    code: 0x47b9ca26cc7d9471,
    parms: &[1, 1],
    returns: 1,
    fields: &["owner", "state", "weapon", "pos1", "pos2", "hook_length"],
    globals: &["self"],
    calls: &["vm_WriteByte", "vm_num_for_edict", "weapon_shotorg_adjust", "vm_WriteChar", "vm_WriteCoord"],
    strings: &[],
    run: RuleRun::Acts(hook_send),
};

fn hook_send(env: &mut RuleEnv, args: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    const OWNER: usize = 0;
    const STATE: usize = 1;
    const WEAPON: usize = 2;
    const POS1: usize = 3;
    const POS2: usize = 4;
    const LENGTH: usize = 5;
    const G_SELF: usize = 0;
    const F_BYTE: usize = 0;
    const F_NUM: usize = 1;
    const F_ADJUST: usize = 2;
    const F_CHAR: usize = 3;
    const F_COORD: usize = 4;
    let (to, sf) = (args[0][0], f32::from_bits(args[1][0]));
    let hook = env.field(env.global(G_SELF), OWNER)?;
    env.call(F_BYTE, &[arg(MSG_ENTITY), arg(NET_CSQC_HOOK)])?;
    let mut sf = bitand(sf, 15);
    if to == env.field(hook, OWNER)? && env.field_float(hook, STATE)? == LATCHED {
        sf = bitor(sf, 16);
    }
    env.call(F_BYTE, &[arg(MSG_ENTITY), arg(sf)])?;
    if truth_f(bitand(sf, 1)) {
        let n = env.call(F_NUM, &[ent(env.field(hook, OWNER)?)])?;
        env.call(F_BYTE, &[arg(MSG_ENTITY), n])?;
    }
    if truth_f(bitand(sf, 2)) {
        let v = if env.field_float(env.field(hook, OWNER)?, WEAPON)? == HOOK_WEAPON {
            let me = env.global(G_SELF);
            env.set_global(G_SELF, hook);
            let v = env.call(F_ADJUST, &[vec3([26.0, 9.0, -16.0]), arg(1.0), arg(1.0), arg(0.0)]);
            env.set_global(G_SELF, me);
            v?
        } else {
            vec3([8.0, -8.0, -12.0])
        };
        for c in v {
            env.call(F_CHAR, &[arg(MSG_ENTITY), [c, 0, 0]])?;
        }
    }
    for (bit, k) in [(4, POS1), (8, POS2)] {
        if truth_f(bitand(sf, bit)) {
            for c in env.field_vec(hook, k)? {
                env.call(F_COORD, &[arg(MSG_ENTITY), arg(c)])?;
            }
        }
    }
    if truth_f(bitand(sf, 16)) {
        env.call(F_COORD, &[arg(MSG_ENTITY), arg(env.field_float(hook, LENGTH)?)])?;
    }
    Ok(float(1.0))
}

/// `void(entity _hook, vector v, vector v0, vector dir) hook_pull_aiment`:
/// with `g_grappling_hook_tarzan 2`, what the rope takes from the
/// player's speed along it (`v - v0` on `dir`) pulls what the hook
/// caught when it can be pushed, in the ratio of their
/// `pushfactor`s, by half (times `g_balance_grapplehook_onground_pullfactor`
/// on the ground); the player is then its pusher.
pub(super) const HOOK_PULL_AIMENT: Rule = Rule {
    function: "hook_pull_aiment",
    cvar: "sv_rust_hook_physics",
    code: 0x7e28f0df0531fcaf,
    parms: &[1, 3, 3, 3],
    returns: 0,
    fields: &["aiment", "pushfactor", "flags", "velocity", "owner", "pusher", "pushltime"],
    globals: &["g_balance_grapplehook_onground_pullfactor", "time", "g_maxpushtime"],
    calls: &[],
    strings: &[],
    run: RuleRun::Acts(hook_pull_aiment),
};

fn hook_pull_aiment(env: &mut RuleEnv, args: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    const AIMENT: usize = 0;
    const PUSHFACTOR: usize = 1;
    const FLAGS: usize = 2;
    const VELOCITY: usize = 3;
    const OWNER: usize = 4;
    const PUSHER: usize = 5;
    const PUSHLTIME: usize = 6;
    const G_ONGROUND: usize = 0;
    const G_TIME: usize = 1;
    const G_MAXPUSHTIME: usize = 2;
    let hook = args[0][0];
    let [v, v0, dir] = [args[1], args[2], args[3]].map(|a| a.map(f32::from_bits));
    if !truth_f(env.field_float(env.field(hook, AIMENT)?, PUSHFACTOR)?) {
        return Ok(Some([env.vm.globals[0]; 3]));
    }
    let dv = scale(dir, dot(sub(v, v0), dir));
    let mut pullfactor = 0.5f32;
    if truth_f(bitand(env.field_float(env.field(hook, AIMENT)?, FLAGS)?, FLAG_ONGROUND)) {
        pullfactor = 0.5 * env.global_float(G_ONGROUND);
    }
    let aiment = env.field(hook, AIMENT)?;
    let ratio = qdiv(env.field_float(aiment, PUSHFACTOR)?, env.field_float(env.field(hook, OWNER)?, PUSHFACTOR)?);
    let pull = scale(scale(dv, ratio), pullfactor);
    env.set_field_vec(aiment, VELOCITY, sub(env.field_vec(aiment, VELOCITY)?, pull))?;
    env.set_field(env.field(hook, AIMENT)?, PUSHER, env.field(hook, OWNER)?)?;
    env.set_field_float(env.field(hook, AIMENT)?, PUSHLTIME, env.global_float(G_TIME) + env.global_float(G_MAXPUSHTIME))?;
    Ok(Some([env.vm.globals[0]; 3]))
}

/// `entity(void) hook_get`: `self`'s hook when it is latched, else
/// `world`.
pub(super) const HOOK_GET: Rule = Rule {
    function: "hook_get",
    cvar: "sv_rust_hook_physics",
    code: 0x4d9eda611244f983,
    parms: &[],
    returns: 1,
    fields: &["hook", "state"],
    globals: &["self", "world"],
    calls: &[],
    strings: &[],
    run: RuleRun::Acts(hook_get),
};

fn hook_get(env: &mut RuleEnv, _: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    const HOOK: usize = 0;
    const STATE: usize = 1;
    const G_SELF: usize = 0;
    const G_WORLD: usize = 1;
    let hook = env.field(env.global(G_SELF), HOOK)?;
    if Vm::truth(hook) && env.field_float(hook, STATE)? == LATCHED {
        return Ok(Some(ent(hook)));
    }
    Ok(Some(ent(env.global(G_WORLD))))
}

/// `void() hook_think`, the sender's think (`self`), every frame: its
/// hook (`self.owner`) goes when its player died or threw another, when
/// it lost what it followed or its player can no longer fire. Else a
/// latched hook hurts what it holds every
/// `g_balance_grapplehook_damage_interval` (and goes once that is
/// gone), and the rope's two ends (`pos1` at the hook, `pos2` at the
/// gun's tag `_` or 12 units above the player) are sent when they
/// moved, all of it after a teleport.
pub(super) const HOOK_THINK: Rule = Rule {
    function: "hook_think",
    cvar: "sv_rust_hook",
    code: 0x747f96b3a5f378f7,
    parms: &[],
    returns: 0,
    fields: &[
        "owner",
        "deadflag",
        "hook",
        "nextthink",
        "weapon",
        "exteriorweaponentity",
        "origin",
        "v_angle",
        "state",
        "aiment",
        "hook_attack_time",
        "takedamage",
        "angles",
        "pos1",
        "pos2",
        "SendFlags",
        "teleport_time",
    ],
    globals: &["self", "time", "v_forward", "v_up", "g_balance_grapplehook_damage_interval", "g_balance_grapplehook_damage"],
    calls: &[
        "remove",
        "hook_lost_follow",
        "player_can_fire",
        "hook_remove",
        "gettagindex",
        "gettaginfo",
        "makevectors",
        "damage",
        "warpzone_refsys_transform_origin",
        "warpzone_refsys_transform_angles",
    ],
    strings: &["_"],
    run: RuleRun::Acts(hook_think),
};

fn hook_think(env: &mut RuleEnv, _: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    const G_SELF: usize = 0;
    let sender = env.global(G_SELF);
    let missile = env.field(sender, 0)?;
    env.set_global(G_SELF, missile);
    let done = hook_think_on(env, missile);
    env.set_global(G_SELF, sender);
    done?;
    Ok(Some([env.vm.globals[0]; 3]))
}

/// [`hook_think`] with `self` the hook (`me`).
fn hook_think_on(env: &mut RuleEnv, me: u32) -> anyhow::Result<()> {
    const OWNER: usize = 0;
    const DEADFLAG: usize = 1;
    const HOOK: usize = 2;
    const NEXTTHINK: usize = 3;
    const WEAPON: usize = 4;
    const EXTERIOR: usize = 5;
    const ORIGIN: usize = 6;
    const V_ANGLE: usize = 7;
    const STATE: usize = 8;
    const AIMENT: usize = 9;
    const ATTACK_TIME: usize = 10;
    const TAKEDAMAGE: usize = 11;
    const ANGLES: usize = 12;
    const POS1: usize = 13;
    const POS2: usize = 14;
    const SENDFLAGS: usize = 15;
    const TELEPORT_TIME: usize = 16;
    const G_TIME: usize = 1;
    const G_FORWARD: usize = 2;
    const G_UP: usize = 3;
    const G_INTERVAL: usize = 4;
    const G_DAMAGE: usize = 5;
    const F_REMOVE: usize = 0;
    const F_LOST: usize = 1;
    const F_CAN_FIRE: usize = 2;
    const F_HOOK_REMOVE: usize = 3;
    const F_TAGINDEX: usize = 4;
    const F_TAGINFO: usize = 5;
    const F_MAKEVECTORS: usize = 6;
    const F_DAMAGE: usize = 7;
    const F_REFSYS_ORIGIN: usize = 8;
    const F_REFSYS_ANGLES: usize = 9;
    const S_TAG: usize = 0;
    let owner = env.field(me, OWNER)?;
    if env.field_true(owner, DEADFLAG)? || env.field(env.field(me, OWNER)?, HOOK)? != me {
        // The QuakeC's "how did that happen?": both go.
        env.call(F_REMOVE, &[ent(env.field(me, HOOK)?)])?;
        env.call(F_REMOVE, &[ent(me)])?;
        return Ok(());
    }
    let lost = Vm::truth(env.call(F_LOST, &[ent(me)])?[0])
        || !Vm::truth(env.call(F_CAN_FIRE, &[ent(env.field(me, OWNER)?), arg(0.0)])?[0]);
    if lost {
        env.call(F_HOOK_REMOVE, &[ent(me)])?;
        return Ok(());
    }
    env.set_field_float(env.field(me, HOOK)?, NEXTTHINK, env.global_float(G_TIME))?;
    let org = if env.field_float(env.field(me, OWNER)?, WEAPON)? == HOOK_WEAPON {
        let gun = env.field(env.field(me, OWNER)?, EXTERIOR)?;
        let gun2 = env.field(env.field(me, OWNER)?, EXTERIOR)?;
        let tag = env.call(F_TAGINDEX, &[ent(gun2), env.string(S_TAG)])?;
        let at = env.call(F_TAGINFO, &[ent(gun), tag])?.map(f32::from_bits);
        let forward = scale(env.global_vec(G_FORWARD), 20.0);
        let at = add(at, forward);
        add(at, scale(env.global_vec(G_UP), 3.0))
    } else {
        add(env.field_vec(env.field(me, OWNER)?, ORIGIN)?, [0.0, 0.0, 12.0])
    };
    let angle = env.field_vec(env.field(me, OWNER)?, V_ANGLE)?;
    env.call(F_MAKEVECTORS, &[vec3(angle)])?;
    if env.field_float(me, STATE)? == LATCHED && env.field_true(me, AIMENT)? {
        if truth_f(env.global_float(G_INTERVAL))
            && env.field_true(me, ATTACK_TIME)?
            && env.field_true(env.field(me, AIMENT)?, TAKEDAMAGE)?
        {
            while env.field_float(me, ATTACK_TIME)? <= env.global_float(G_TIME) {
                let (aiment, owner) = (env.field(me, AIMENT)?, env.field(me, OWNER)?);
                let origin = env.field_vec(me, ORIGIN)?;
                env.call(
                    F_DAMAGE,
                    &[ent(aiment), ent(owner), ent(owner), arg(env.global_float(G_DAMAGE)), arg(HOOK_WEAPON), vec3(origin), vec3([0.0; 3])],
                )?;
                let t = env.field_float(me, ATTACK_TIME)? + env.global_float(G_INTERVAL);
                env.set_field_float(me, ATTACK_TIME, t)?;
            }
        }
        if !env.field_true(me, AIMENT)? {
            env.call(F_HOOK_REMOVE, &[ent(me)])?;
            return Ok(());
        }
    }
    let owner = env.field(me, OWNER)?;
    let origin = env.field_vec(me, ORIGIN)?;
    let mut myorg = env.call(F_REFSYS_ORIGIN, &[ent(me), ent(owner), vec3(origin)])?.map(f32::from_bits);
    let owner = env.field(me, OWNER)?;
    let angles = env.field_vec(me, ANGLES)?;
    let a = env.call(F_REFSYS_ANGLES, &[ent(me), ent(owner), vec3(angles)])?.map(f32::from_bits);
    env.call(F_MAKEVECTORS, &[vec3(add(scale([-1.0, 0.0, 0.0], a[0]), scale([0.0, 1.0, 0.0], a[1])))])?;
    myorg = add(myorg, scale(env.global_vec(G_FORWARD), -9.0));
    if vec_ne(myorg, env.field_vec(me, POS1)?) {
        env.set_field_vec(me, POS1, myorg)?;
        let sender = env.field(me, HOOK)?;
        env.set_field_float(sender, SENDFLAGS, bitor(env.field_float(sender, SENDFLAGS)?, 4))?;
    }
    if vec_ne(org, env.field_vec(me, POS2)?) {
        env.set_field_vec(me, POS2, org)?;
        let sender = env.field(me, HOOK)?;
        env.set_field_float(sender, SENDFLAGS, bitor(env.field_float(sender, SENDFLAGS)?, 8))?;
    }
    if env.field_float(env.field(me, OWNER)?, TELEPORT_TIME)? == env.global_float(G_TIME) {
        let sender = env.field(me, HOOK)?;
        env.set_field_float(sender, SENDFLAGS, bitor(env.field_float(sender, SENDFLAGS)?, 28))?;
    }
    Ok(())
}

/// `void(void) hook_touch`: the hook (`self`) touches `other`. Not
/// when a plugin took the touch, nor on its owner or its own clip
/// group. It goes on a no-impact hit, on a living team mate with
/// `g_balance_grapplehook_team_friendly` in a team game, and on the
/// world through a `NOIMPACT` surface (traced a tick along its
/// speed). Else it latches (`hook_stop`), and follows what moves.
pub(super) const HOOK_TOUCH: Rule = Rule {
    function: "hook_touch",
    cvar: "sv_rust_hook",
    code: 0xa851a0c0c67910ab,
    parms: &[],
    returns: 0,
    fields: &["owner", "clipgroup", "team", "classname", "deadflag", "velocity", "maxs", "mins", "origin", "movetype"],
    globals: &[
        "self",
        "other",
        "world",
        "team_teams",
        "g_balance_grapplehook_team_friendly",
        "sys_ticrate",
        "trace_fraction",
        "trace_dphitq3surfaceflags",
        "Q3SURFACEFLAG_NOIMPACT",
    ],
    calls: &[
        "plugin_chain_projectile_touch_handle",
        "projectile_no_impact_check",
        "hook_remove",
        "normalize",
        "vlen",
        "vm_traceline",
        "hook_stop",
        "hook_follow",
    ],
    strings: &["player"],
    run: RuleRun::Acts(hook_touch),
};

fn hook_touch(env: &mut RuleEnv, _: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    const OWNER: usize = 0;
    const CLIPGROUP: usize = 1;
    const TEAM: usize = 2;
    const CLASSNAME: usize = 3;
    const DEADFLAG: usize = 4;
    const VELOCITY: usize = 5;
    const MAXS: usize = 6;
    const MINS: usize = 7;
    const ORIGIN: usize = 8;
    const MOVETYPE: usize = 9;
    const G_SELF: usize = 0;
    const G_OTHER: usize = 1;
    const G_WORLD: usize = 2;
    const G_TEAMS: usize = 3;
    const G_FRIENDLY: usize = 4;
    const G_TICRATE: usize = 5;
    const G_FRACTION: usize = 6;
    const G_Q3FLAGS: usize = 7;
    const G_NOIMPACT: usize = 8;
    const F_TOUCH_HANDLE: usize = 0;
    const F_NO_IMPACT: usize = 1;
    const F_HOOK_REMOVE: usize = 2;
    const F_NORMALIZE: usize = 3;
    const F_VLEN: usize = 4;
    const F_TRACELINE: usize = 5;
    const F_STOP: usize = 6;
    const F_FOLLOW: usize = 7;
    const S_PLAYER: usize = 0;
    /// `TRACE_MOVE_NORMAL`.
    const MOVE_NORMAL: f32 = 0.0;
    let done = Ok(Some([env.vm.globals[0]; 3]));
    if Vm::truth(env.call(F_TOUCH_HANDLE, &[])?[0]) {
        return Ok(Some([env.vm.globals[0]; 3]));
    }
    let (me, other) = (env.global(G_SELF), env.global(G_OTHER));
    let own = (Vm::truth(other) && other == env.field(me, OWNER)?)
        || (env.field_true(me, CLIPGROUP)? && env.field_float(other, CLIPGROUP)? == env.field_float(me, CLIPGROUP)?);
    if own {
        return done;
    }
    if Vm::truth(env.call(F_NO_IMPACT, &[])?[0]) {
        env.call(F_HOOK_REMOVE, &[ent(env.global(G_SELF))])?;
        return Ok(Some([env.vm.globals[0]; 3]));
    }
    let (me, other) = (env.global(G_SELF), env.global(G_OTHER));
    if truth_f(env.global_float(G_TEAMS))
        && truth_f(env.global_float(G_FRIENDLY))
        && env.field_float(other, TEAM)? == env.field_float(env.field(me, OWNER)?, TEAM)?
        && env.vm.string(env.field(other, CLASSNAME)? as i32) == env.vm.string(env.string(S_PLAYER)[0] as i32)
        && !env.field_true(other, DEADFLAG)?
    {
        env.call(F_HOOK_REMOVE, &[ent(me)])?;
        return Ok(Some([env.vm.globals[0]; 3]));
    }
    if other == env.global(G_WORLD) {
        let mut tic = scale(env.field_vec(me, VELOCITY)?, env.global_float(G_TICRATE));
        let dir = env.call(F_NORMALIZE, &[vec3(tic)])?.map(f32::from_bits);
        let size = sub(env.field_vec(me, MAXS)?, env.field_vec(me, MINS)?);
        let len = f32::from_bits(env.call(F_VLEN, &[vec3(size)])?[0]);
        tic = add(tic, scale(dir, len));
        let origin = env.field_vec(me, ORIGIN)?;
        let (from, to) = (sub(origin, tic), add(env.field_vec(me, ORIGIN)?, tic));
        env.call(F_TRACELINE, &[vec3(from), vec3(to), arg(MOVE_NORMAL), ent(me)])?;
        if env.global_float(G_FRACTION) < 1.0
            && truth_f(bitand(env.global_float(G_Q3FLAGS), env.global_float(G_NOIMPACT) as i32))
        {
            env.call(F_HOOK_REMOVE, &[ent(env.global(G_SELF))])?;
            return Ok(Some([env.vm.globals[0]; 3]));
        }
    }
    env.call(F_STOP, &[])?;
    let other = env.global(G_OTHER);
    if Vm::truth(other) && env.field_float(other, MOVETYPE)? != MOVETYPE_NONE {
        env.call(F_FOLLOW, &[ent(env.global(G_SELF)), ent(other)])?;
    }
    Ok(Some([env.vm.globals[0]; 3]))
}

/// `void(entity inflictor, entity attacker, float _damage, float
/// deathtype, vector hitloc, vector force) hook_damage`: the hook
/// (`self`) loses health, its owner's own shots at
/// `g_balance_selfdamagepercent`. Broken, it goes; a foe who broke it
/// is its owner's pusher, and the owner takes
/// `g_balance_grapplehook_break_damage` (by the same ratio).
pub(super) const HOOK_DAMAGE: Rule = Rule {
    function: "hook_damage",
    cvar: "sv_rust_hook",
    code: 0x5d7e1be65780686c,
    parms: &[1, 1, 1, 1, 3, 3],
    returns: 0,
    fields: &["health", "owner", "pusher", "pushltime", "origin"],
    globals: &["self", "g_balance_selfdamagepercent", "time", "g_maxpushtime", "g_balance_grapplehook_break_damage"],
    calls: &["damage", "hook_remove"],
    strings: &[],
    run: RuleRun::Acts(hook_damage),
};

fn hook_damage(env: &mut RuleEnv, args: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    const HEALTH: usize = 0;
    const OWNER: usize = 1;
    const PUSHER: usize = 2;
    const PUSHLTIME: usize = 3;
    const ORIGIN: usize = 4;
    const G_SELF: usize = 0;
    const G_SELFDAMAGE: usize = 1;
    const G_TIME: usize = 2;
    const G_MAXPUSHTIME: usize = 3;
    const G_BREAK: usize = 4;
    const F_DAMAGE: usize = 0;
    const F_HOOK_REMOVE: usize = 1;
    let (inflictor, attacker, damage) = (args[0][0], args[1][0], f32::from_bits(args[2][0]));
    let me = env.global(G_SELF);
    if !(env.field_float(me, HEALTH)? > 0.0) {
        return Ok(Some([env.vm.globals[0]; 3]));
    }
    let f = if attacker == env.field(me, OWNER)? { env.global_float(G_SELFDAMAGE) } else { 1.0 };
    env.set_field_float(me, HEALTH, env.field_float(me, HEALTH)? - damage * f)?;
    if env.field_float(me, HEALTH)? <= 0.0 {
        if attacker != env.field(me, OWNER)? {
            env.set_field(env.field(me, OWNER)?, PUSHER, attacker)?;
            env.set_field_float(env.field(me, OWNER)?, PUSHLTIME, env.global_float(G_TIME) + env.global_float(G_MAXPUSHTIME))?;
        }
        if truth_f(env.global_float(G_BREAK)) && truth_f(f) {
            let owner = env.field(me, OWNER)?;
            let hurt = env.global_float(G_BREAK) * f;
            let origin = env.field_vec(env.field(me, OWNER)?, ORIGIN)?;
            env.call(
                F_DAMAGE,
                &[ent(owner), ent(inflictor), ent(attacker), arg(hurt), arg(HOOK_WEAPON), vec3(origin), vec3([0.0; 3])],
            )?;
        }
        env.call(F_HOOK_REMOVE, &[ent(env.global(G_SELF))])?;
    }
    Ok(Some([env.vm.globals[0]; 3]))
}

/// `void(void) hook_fire`: `self` throws its hook, from its gun when
/// it holds the hook weapon (`weapon_setup_shot`), else from 8 units
/// below its eyes. The missile (`"grapplinghook"`) flies at
/// `g_balance_grapplehook_speed_fly` (falling with
/// `g_balance_grapplehook_gravity`), with
/// `g_balance_grapplehook_health`; its sender is linked to the clients
/// and thinks at once.
pub(super) const HOOK_FIRE: Rule = Rule {
    function: "hook_fire",
    cvar: "sv_rust_hook",
    code: 0x7dd5494c57cad203,
    parms: &[],
    returns: 0,
    fields: &[
        "v_angle",
        "weapon",
        "origin",
        "view_ofs",
        "owner",
        "hook",
        "classname",
        "movetype",
        "solid",
        "dphitcontentsmask",
        "state",
        "velocity",
        "angles",
        "touch",
        "think",
        "nextthink",
        "effects",
        "health",
        "event_damage",
        "takedamage",
        "damageforcescale",
    ],
    globals: &[
        "self",
        "v_forward",
        "weapon_shotorg",
        "weapon_shotdir",
        "weapon_shotorg_visual",
        "g_balance_grapplehook_gravity",
        "g_balance_grapplehook_speed_fly",
        "time",
        "g_balance_grapplehook_health",
        "DAMAGE_AIM",
    ],
    calls: &[
        "makevectors",
        "vm_sound",
        "weapon_setup_shotdir",
        "particleeffectnum",
        "pointparticles",
        "warpzone_refsys_spawn_same_refsys",
        "spawn",
        "net_link_entity",
        "hook_send",
        "setmodel",
        "setsize",
        "setorigin",
        "weapon_setup_projectile_velocity",
        "vectoangles",
        "hook_touch",
        "hook_think",
        "hook_damage",
    ],
    strings: &["weapons/hook_fire.wav", "", "grapple_muzzleflash", "grapplinghook", "models/hook.md3"],
    run: RuleRun::Acts(hook_fire),
};

fn hook_fire(env: &mut RuleEnv, _: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    const V_ANGLE: usize = 0;
    const WEAPON: usize = 1;
    const ORIGIN: usize = 2;
    const VIEW_OFS: usize = 3;
    const OWNER: usize = 4;
    const HOOK: usize = 5;
    const CLASSNAME: usize = 6;
    const MOVETYPE: usize = 7;
    const SOLID: usize = 8;
    const HITCONTENTS: usize = 9;
    const STATE: usize = 10;
    const VELOCITY: usize = 11;
    const ANGLES: usize = 12;
    const TOUCH: usize = 13;
    const THINK: usize = 14;
    const NEXTTHINK: usize = 15;
    const EFFECTS: usize = 16;
    const HEALTH: usize = 17;
    const EVENT_DAMAGE: usize = 18;
    const TAKEDAMAGE: usize = 19;
    const FORCESCALE: usize = 20;
    const G_SELF: usize = 0;
    const G_FORWARD: usize = 1;
    const G_SHOTORG: usize = 2;
    const G_SHOTDIR: usize = 3;
    const G_SHOTORG_VISUAL: usize = 4;
    const G_GRAVITY: usize = 5;
    const G_SPEED: usize = 6;
    const G_TIME: usize = 7;
    const G_HEALTH: usize = 8;
    const G_DAMAGE_AIM: usize = 9;
    const F_MAKEVECTORS: usize = 0;
    const F_SOUND: usize = 1;
    const F_SETUP_SHOTDIR: usize = 2;
    const F_EFFECTNUM: usize = 3;
    const F_PARTICLES: usize = 4;
    const F_SPAWN_SAME: usize = 5;
    const F_SPAWN: usize = 6;
    const F_LINK: usize = 7;
    const F_SEND: usize = 8;
    const F_SETMODEL: usize = 9;
    const F_SETSIZE: usize = 10;
    const F_SETORIGIN: usize = 11;
    const F_PROJECTILE_VELOCITY: usize = 12;
    const F_VECTOANGLES: usize = 13;
    const F_TOUCH: usize = 14;
    const F_THINK: usize = 15;
    const F_DAMAGE: usize = 16;
    const S_SOUND: usize = 0;
    const S_EMPTY: usize = 1;
    const S_FLASH: usize = 2;
    const S_CLASS: usize = 3;
    const S_MODEL: usize = 4;
    let me = env.global(G_SELF);
    env.call(F_MAKEVECTORS, &[vec3(env.field_vec(me, V_ANGLE)?)])?;
    let me = env.global(G_SELF);
    env.call(F_SOUND, &[ent(me), arg(CHAN_WEAPON2), env.string(S_SOUND), arg(VOL_BASE), arg(ATTN_NORM)])?;
    let me = env.global(G_SELF);
    if env.field_float(me, WEAPON)? == HOOK_WEAPON {
        let forward = env.global_vec(G_FORWARD);
        env.call(F_SETUP_SHOTDIR, &[ent(me), vec3(forward), arg(0.0), env.string(S_EMPTY), arg(0.0)])?;
    } else {
        let eye = add(env.field_vec(me, ORIGIN)?, env.field_vec(me, VIEW_OFS)?);
        env.set_global_vec(G_SHOTORG, sub(eye, [0.0, 0.0, 8.0]));
        env.set_global_vec(G_SHOTDIR, env.global_vec(G_FORWARD));
    }
    let effect = env.call(F_EFFECTNUM, &[env.string(S_FLASH)])?;
    env.call(F_PARTICLES, &[effect, vec3(env.global_vec(G_SHOTORG_VISUAL)), vec3([0.0; 3]), arg(1.0)])?;
    let me = env.global(G_SELF);
    let missile = env.call(F_SPAWN_SAME, &[ent(me)])?[0];
    env.set_field(missile, OWNER, env.global(G_SELF))?;
    let sender = env.call(F_SPAWN, &[])?[0];
    env.set_field(missile, HOOK, sender)?;
    env.set_field(env.field(missile, HOOK)?, OWNER, missile)?;
    let sender = env.field(missile, HOOK)?;
    let send = env.function(F_SEND);
    env.call(F_LINK, &[ent(sender), arg(0.0), arg(0.0), [send, 0, 0]])?;
    env.set_field(env.global(G_SELF), HOOK, missile)?;
    env.set_field(missile, CLASSNAME, env.string(S_CLASS)[0])?;
    let movetype = if truth_f(env.global_float(G_GRAVITY)) { MOVETYPE_TOSS } else { MOVETYPE_FLY };
    env.set_field_float(missile, MOVETYPE, movetype)?;
    env.set_field_float(missile, SOLID, SOLID_CORPSE)?;
    env.set_field_float(missile, HITCONTENTS, HOOK_HITCONTENTS)?;
    env.call(F_SETMODEL, &[ent(missile), env.string(S_MODEL)])?;
    env.call(F_SETSIZE, &[ent(missile), vec3([-3.0; 3]), vec3([3.0; 3])])?;
    env.call(F_SETORIGIN, &[ent(missile), vec3(env.global_vec(G_SHOTORG))])?;
    env.set_field_float(missile, STATE, 0.0)?;
    env.set_field_vec(missile, VELOCITY, scale(env.global_vec(G_SHOTDIR), env.global_float(G_SPEED)))?;
    env.call(F_PROJECTILE_VELOCITY, &[ent(missile)])?;
    let angles = env.call(F_VECTOANGLES, &[vec3(env.field_vec(missile, VELOCITY)?)])?.map(f32::from_bits);
    env.set_field_vec(missile, ANGLES, angles)?;
    env.set_field(missile, TOUCH, env.function(F_TOUCH))?;
    env.set_field(env.field(missile, HOOK)?, THINK, env.function(F_THINK))?;
    env.set_field_float(env.field(missile, HOOK)?, NEXTTHINK, env.global_float(G_TIME) + 0.1)?;
    env.set_field_float(missile, EFFECTS, EF_LOWPRECISION)?;
    env.set_field_float(missile, HEALTH, env.global_float(G_HEALTH))?;
    env.set_field(missile, EVENT_DAMAGE, env.function(F_DAMAGE))?;
    env.set_field_float(missile, TAKEDAMAGE, env.global_float(G_DAMAGE_AIM))?;
    env.set_field_float(missile, FORCESCALE, 0.0)?;
    let me = env.global(G_SELF);
    env.set_global(G_SELF, env.field(missile, HOOK)?);
    let done = env.call(F_THINK, &[]);
    env.set_global(G_SELF, me);
    done?;
    Ok(Some([env.vm.globals[0]; 3]))
}

/// `void() hook_player_think`, after the player's think it hooks
/// (`hook_player_think_next`): with the off-hand hook
/// (`g_grappling_hook` or the `hook` ability) and outside a time-out,
/// the hook button throws a hook once per press and its release takes
/// it back, crouching lets the rope out; without it, the button
/// switches to the hook weapon once per press. A throw (`hook_fire`)
/// first takes back the hook out.
pub(super) const HOOK_PLAYER_THINK: Rule = Rule {
    function: "hook_player_think",
    cvar: "sv_rust_hook",
    code: 0xaedd1d0c97b4cbb,
    parms: &[],
    returns: 0,
    fields: &["hook", "hook_state", "button5", "hook_switchweapon", "weapon", "switchweapon", "abilities"],
    globals: &[
        "self",
        "hook_player_think_next",
        "BUTTON_HOOK",
        "g_grappling_hook",
        "HOOK_ABILITY",
        "timeout_status",
        "HOOK_FIRING",
        "HOOK_REMOVING",
        "HOOK_PULLING",
        "HOOK_RELEASING",
        "HOOK_WAITING_FOR_RELEASE",
    ],
    calls: &["player_can_fire", "hook_remove", "hook_fire", "weapon_switch"],
    strings: &[],
    run: RuleRun::Acts(hook_player_think),
};

fn hook_player_think(env: &mut RuleEnv, _: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    const HOOK: usize = 0;
    const STATE: usize = 1;
    const CROUCH: usize = 2;
    const SWITCHED: usize = 3;
    const WEAPON: usize = 4;
    const SWITCHWEAPON: usize = 5;
    const ABILITIES: usize = 6;
    const G_SELF: usize = 0;
    const G_NEXT: usize = 1;
    const G_BUTTON_HOOK: usize = 2;
    const G_GRAPPLING: usize = 3;
    const G_ABILITY: usize = 4;
    const G_TIMEOUT: usize = 5;
    const G_FIRING: usize = 6;
    const G_REMOVING: usize = 7;
    const G_PULLING: usize = 8;
    const G_RELEASING: usize = 9;
    const G_WAITING: usize = 10;
    const F_CAN_FIRE: usize = 0;
    const F_HOOK_REMOVE: usize = 1;
    const F_FIRE: usize = 2;
    const F_SWITCH: usize = 3;
    env.call_function(env.global(G_NEXT) as usize, &[])?;
    let me = env.global(G_SELF);
    let Some(button) = env.field_by_ofs(me, env.global(G_BUTTON_HOOK))? else { return Ok(None) };
    let button = f32::from_bits(button);
    let me = env.global(G_SELF);
    if !Vm::truth(env.call(F_CAN_FIRE, &[ent(me), arg(0.0)])?[0]) {
        return Ok(Some([env.vm.globals[0]; 3]));
    }
    let me = env.global(G_SELF);
    let [firing, removing, pulling, releasing, waiting] =
        [G_FIRING, G_REMOVING, G_PULLING, G_RELEASING, G_WAITING].map(|k| env.global_float(k));
    let set = |env: &mut RuleEnv, f: &dyn Fn(f32) -> f32| -> anyhow::Result<()> {
        let s = env.field_float(me, STATE)?;
        env.set_field_float(me, STATE, f(s))
    };
    let grappling = truth_f(env.global_float(G_GRAPPLING))
        || truth_f(bitand(env.field_float(me, ABILITIES)?, env.global_float(G_ABILITY) as i32));
    if grappling && env.global_float(G_TIMEOUT) != 2.0 && env.field_float(me, WEAPON)? != HOOK_WEAPON {
        // The off-hand hook.
        if truth_f(button) {
            let out = env.field_true(me, HOOK)? || truth_f(bitand(env.field_float(me, STATE)?, waiting as i32));
            if !out {
                set(env, &|s| bitor(s, firing as i32))?;
            }
            set(env, &|s| bitor(s, waiting as i32))?;
        } else {
            set(env, &|s| bitor(s, removing as i32))?;
            set(env, &|s| clear_bit(s, waiting))?;
        }
        set(env, &|s| clear_bit(s, releasing))?;
        if env.field_true(me, CROUCH)? {
            set(env, &|s| clear_bit(s, pulling))?;
        } else {
            set(env, &|s| bitor(s, pulling as i32))?;
        }
    } else if !grappling && env.field_float(me, SWITCHWEAPON)? != HOOK_WEAPON {
        if truth_f(button) && !env.field_true(me, SWITCHED)? {
            env.call(F_SWITCH, &[arg(HOOK_WEAPON)])?;
        }
    }
    env.set_field_float(me, SWITCHED, button)?;
    if !grappling && env.field_float(me, WEAPON)? != HOOK_WEAPON {
        set(env, &|s| clear_bit(s, firing))?;
        set(env, &|s| bitor(s, removing as i32))?;
    }
    if truth_f(bitand(env.field_float(me, STATE)?, firing as i32)) {
        if env.field_true(me, HOOK)? {
            env.call(F_HOOK_REMOVE, &[ent(env.field(me, HOOK)?)])?;
        }
        env.call(F_FIRE, &[])?;
        set(env, &|s| clear_bit(s, firing))?;
    } else if truth_f(bitand(env.field_float(me, STATE)?, removing as i32)) {
        if env.field_true(me, HOOK)? {
            env.call(F_HOOK_REMOVE, &[ent(env.field(me, HOOK)?)])?;
        }
        set(env, &|s| clear_bit(s, removing))?;
    }
    Ok(Some([env.vm.globals[0]; 3]))
}

/// `void hook_client_connect_real(void)`: binds `+hook` to `+button6`
/// on the client again (an old server or a demo could have changed
/// it), then the next connect hook.
pub(super) const HOOK_CLIENT_CONNECT_REAL: Rule = Rule {
    function: "hook_client_connect_real",
    cvar: "sv_rust_hook",
    code: 0x899d8c58295214d5,
    parms: &[],
    returns: 0,
    fields: &[],
    globals: &["self", "hook_client_connect_real_next"],
    calls: &["stuffcmd"],
    strings: &["alias +hook +button6\n", "alias -hook -button6\n"],
    run: RuleRun::Acts(hook_client_connect_real),
};

fn hook_client_connect_real(env: &mut RuleEnv, _: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    const G_SELF: usize = 0;
    const G_NEXT: usize = 1;
    const F_STUFFCMD: usize = 0;
    for s in 0..2 {
        let me = env.global(G_SELF);
        env.call(F_STUFFCMD, &[ent(me), env.string(s)])?;
    }
    env.call_function(env.global(G_NEXT) as usize, &[])?;
    Ok(Some([env.vm.globals[0]; 3]))
}

/// `void hook_damage_mods_set(entity targ, entity attacker, float
/// deathtype)`: a player hurt by what its hook holds lets go ("STOP
/// THAT, you parasite!"); a player hanging on a latched hook takes no
/// fall damage. Then the next damage hook.
pub(super) const HOOK_DAMAGE_MODS_SET: Rule = Rule {
    function: "hook_damage_mods_set",
    cvar: "sv_rust_hook",
    code: 0xa0ab282727d253d4,
    parms: &[1, 1, 1],
    returns: 0,
    fields: &["classname", "hook", "aiment", "state"],
    globals: &["hook_damage_mods_set_next", "DEATH_FALL", "plugin_chain_damage_mod", "plugin_chain_damage_mod_force"],
    calls: &["hook_remove"],
    strings: &["player"],
    run: RuleRun::Acts(hook_damage_mods_set),
};

fn hook_damage_mods_set(env: &mut RuleEnv, args: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    const CLASSNAME: usize = 0;
    const HOOK: usize = 1;
    const AIMENT: usize = 2;
    const STATE: usize = 3;
    const G_NEXT: usize = 0;
    const G_DEATH_FALL: usize = 1;
    const G_MOD: usize = 2;
    const G_MOD_FORCE: usize = 3;
    const F_HOOK_REMOVE: usize = 0;
    const S_PLAYER: usize = 0;
    let (targ, attacker, deathtype) = (args[0][0], args[1][0], f32::from_bits(args[2][0]));
    if env.vm.string(env.field(targ, CLASSNAME)? as i32) == env.vm.string(env.string(S_PLAYER)[0] as i32)
        && env.field_true(targ, HOOK)?
    {
        if env.field_true(env.field(targ, HOOK)?, AIMENT)? && env.field(env.field(targ, HOOK)?, AIMENT)? == attacker {
            env.call(F_HOOK_REMOVE, &[ent(env.field(targ, HOOK)?)])?;
        }
        if env.field_true(env.field(targ, HOOK)?, STATE)?
            && !Vm::truth(attacker)
            && deathtype == env.global_float(G_DEATH_FALL)
        {
            env.set_global_float(G_MOD, 0.0);
            env.set_global_float(G_MOD_FORCE, 0.0);
        }
    }
    env.call_function(env.global(G_NEXT) as usize, &[ent(targ), ent(attacker), arg(deathtype)])?;
    Ok(Some([env.vm.globals[0]; 3]))
}

/// `void(float killed) hook_player_clear`: a cleared player's hook
/// goes, then the next clear hook.
pub(super) const HOOK_PLAYER_CLEAR: Rule = Rule {
    function: "hook_player_clear",
    cvar: "sv_rust_hook",
    code: 0xa586066c38db98a4,
    parms: &[1],
    returns: 0,
    fields: &["hook"],
    globals: &["self", "hook_player_clear_next"],
    calls: &["hook_remove"],
    strings: &[],
    run: RuleRun::Acts(hook_player_clear),
};

fn hook_player_clear(env: &mut RuleEnv, args: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    const HOOK: usize = 0;
    const G_SELF: usize = 0;
    const G_NEXT: usize = 1;
    const F_HOOK_REMOVE: usize = 0;
    let killed = args[0];
    let hook = env.field(env.global(G_SELF), HOOK)?;
    env.call(F_HOOK_REMOVE, &[ent(hook)])?;
    env.call_function(env.global(G_NEXT) as usize, &[killed])?;
    Ok(Some([env.vm.globals[0]; 3]))
}

/// `void(void) hook_entity_pre_spawn`: with the off-hand hook
/// (`g_grappling_hook`) the map's hook weapons (`weapon_hook`) are
/// taken away; anything else goes to the next spawn hook.
pub(super) const HOOK_ENTITY_PRE_SPAWN: Rule = Rule {
    function: "hook_entity_pre_spawn",
    cvar: "sv_rust_hook",
    code: 0x432450960b13586e,
    parms: &[],
    returns: 0,
    fields: &["classname"],
    globals: &["self", "g_grappling_hook", "hook_entity_pre_spawn_next"],
    calls: &["remove"],
    strings: &["weapon_hook"],
    run: RuleRun::Acts(hook_entity_pre_spawn),
};

fn hook_entity_pre_spawn(env: &mut RuleEnv, _: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    const CLASSNAME: usize = 0;
    const G_SELF: usize = 0;
    const G_GRAPPLING: usize = 1;
    const G_NEXT: usize = 2;
    const F_REMOVE: usize = 0;
    const S_WEAPON: usize = 0;
    let me = env.global(G_SELF);
    if truth_f(env.global_float(G_GRAPPLING))
        && env.vm.string(env.field(me, CLASSNAME)? as i32) == env.vm.string(env.string(S_WEAPON)[0] as i32)
    {
        env.call(F_REMOVE, &[ent(me)])?;
        return Ok(Some([env.vm.globals[0]; 3]));
    }
    env.call_function(env.global(G_NEXT) as usize, &[])?;
    Ok(Some([env.vm.globals[0]; 3]))
}

/// `void(entity _hook, entity pl) hook_physics_pre`: before the rope's
/// pull, the player's place and speed are taken into the hook's frame
/// (through a warp zone), its place saved, and the rope's length read.
pub(super) const HOOK_PHYSICS_PRE: Rule = Rule {
    function: "hook_physics_pre",
    cvar: "sv_rust_hook_physics",
    code: 0x1719be166bc561e5,
    parms: &[1, 1],
    returns: 0,
    fields: &["origin", "hook_length"],
    globals: &["hook_physics_pre_origin_save", "physics_velocity", "physics_hook_old_length"],
    calls: &["warpzone_refsys_transform_origin", "warpzone_refsys_transform_velocity"],
    strings: &[],
    run: RuleRun::Acts(hook_physics_pre),
};

fn hook_physics_pre(env: &mut RuleEnv, args: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    const ORIGIN: usize = 0;
    const LENGTH: usize = 1;
    const G_SAVE: usize = 0;
    const G_VELOCITY: usize = 1;
    const G_OLD_LENGTH: usize = 2;
    const F_ORIGIN: usize = 0;
    const F_VELOCITY: usize = 1;
    let (hook, pl) = (args[0][0], args[1][0]);
    env.set_global_vec(G_SAVE, env.field_vec(pl, ORIGIN)?);
    let origin = env.field_vec(pl, ORIGIN)?;
    let moved = env.call(F_ORIGIN, &[ent(pl), ent(hook), vec3(origin)])?.map(f32::from_bits);
    env.set_field_vec(pl, ORIGIN, moved)?;
    let v = env.call(F_VELOCITY, &[ent(pl), ent(hook), vec3(env.global_vec(G_VELOCITY))])?.map(f32::from_bits);
    env.set_global_vec(G_VELOCITY, v);
    env.set_global_float(G_OLD_LENGTH, env.field_float(hook, LENGTH)?);
    Ok(Some([env.vm.globals[0]; 3]))
}

/// `void(entity _hook, entity pl) hook_physics_post`: after the pull,
/// the speed back into the player's frame, its place put back (not
/// through `setorigin`), the rope's new length kept and sent.
pub(super) const HOOK_PHYSICS_POST: Rule = Rule {
    function: "hook_physics_post",
    cvar: "sv_rust_hook_physics",
    code: 0xea49a0dacbb8140,
    parms: &[1, 1],
    returns: 0,
    fields: &["origin", "hook_length", "hook", "SendFlags"],
    globals: &["hook_physics_pre_origin_save", "physics_velocity", "physics_hook_old_length"],
    calls: &["warpzone_refsys_transform_velocity"],
    strings: &[],
    run: RuleRun::Acts(hook_physics_post),
};

fn hook_physics_post(env: &mut RuleEnv, args: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    const ORIGIN: usize = 0;
    const LENGTH: usize = 1;
    const HOOK: usize = 2;
    const SENDFLAGS: usize = 3;
    const G_SAVE: usize = 0;
    const G_VELOCITY: usize = 1;
    const G_OLD_LENGTH: usize = 2;
    const F_VELOCITY: usize = 0;
    let (hook, pl) = (args[0][0], args[1][0]);
    let v = env.call(F_VELOCITY, &[ent(hook), ent(pl), vec3(env.global_vec(G_VELOCITY))])?.map(f32::from_bits);
    env.set_global_vec(G_VELOCITY, v);
    env.set_field_vec(pl, ORIGIN, env.global_vec(G_SAVE))?;
    env.set_field_float(hook, LENGTH, env.global_float(G_OLD_LENGTH))?;
    let sender = env.field(hook, HOOK)?;
    env.set_field_float(sender, SENDFLAGS, bitor(env.field_float(sender, SENDFLAGS)?, 16))?;
    Ok(Some([env.vm.globals[0]; 3]))
}

/// `float(entity to, float sf) hook_physics_send`: the rope's settings
/// to the clients' prediction, the eight `g_balance_grapplehook_*` and
/// `g_grappling_hook_tarzan` as coordinates. Returns `TRUE`.
pub(super) const HOOK_PHYSICS_SEND: Rule = Rule {
    function: "hook_physics_send",
    cvar: "sv_rust_hook",
    code: 0xd9d500a0102daab9,
    parms: &[1, 1],
    returns: 1,
    fields: &[],
    globals: &[
        "g_balance_grapplehook_airfriction",
        "g_balance_grapplehook_dontpull",
        "g_balance_grapplehook_force_rubber",
        "g_balance_grapplehook_force_rubber_overstretch",
        "g_balance_grapplehook_length_min",
        "g_balance_grapplehook_speed_pull",
        "g_balance_grapplehook_stretch",
        "g_grappling_hook_tarzan",
    ],
    calls: &["vm_WriteByte", "vm_WriteCoord"],
    strings: &[],
    run: RuleRun::Acts(hook_physics_send),
};

fn hook_physics_send(env: &mut RuleEnv, _: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    const F_BYTE: usize = 0;
    const F_COORD: usize = 1;
    env.call(F_BYTE, &[arg(MSG_ENTITY), arg(NET_CSQC_PHYSICS_HOOK)])?;
    for k in 0..8 {
        env.call(F_COORD, &[arg(MSG_ENTITY), [env.global(k), 0, 0]])?;
    }
    Ok(float(1.0))
}

/// `float(float maxspd_mod) physics_hook`, the hook's link in the
/// player's move (`physics_player_plug`), after the next one
/// (`physics_hook_next`, whose result it returns): a latched hook pulls
/// `self`. With `g_grappling_hook_tarzan` the rope shortens by
/// `g_balance_grapplehook_speed_pull` a second (not while crouching,
/// down to `g_balance_grapplehook_length_min`) and pulls as a rubber
/// band stretched over `g_balance_grapplehook_stretch`
/// (`force_rubber`, plus `force_rubber_overstretch` while moving away),
/// with `airfriction`; at 2 and more it pulls what it holds too, and
/// `dontpull` keeps the player's speed. Without it the player flies to
/// 50 units before the hook, at `speed_pull` slowing over the last 200
/// units, stopping under 50.
pub(super) const PHYSICS_HOOK: Rule = Rule {
    function: "physics_hook",
    cvar: "sv_rust_hook_physics",
    code: 0xc3531e5f6d2ac9d0,
    parms: &[1],
    returns: 1,
    fields: &["origin"],
    globals: &[
        "self",
        "physics_hook_next",
        "g_grappling_hook_tarzan",
        "physics_hook_old_length",
        "physics_velocity",
        "physics_button_crouch",
        "g_balance_grapplehook_speed_pull",
        "frametime",
        "g_balance_grapplehook_length_min",
        "g_balance_grapplehook_stretch",
        "g_balance_grapplehook_airfriction",
        "g_balance_grapplehook_force_rubber_overstretch",
        "g_balance_grapplehook_force_rubber",
        "g_balance_grapplehook_dontpull",
    ],
    calls: &["hook_get", "hook_physics_pre", "vlen", "normalize", "bound", "max", "hook_pull_aiment", "hook_physics_post"],
    strings: &[],
    run: RuleRun::Acts(physics_hook),
};

fn physics_hook(env: &mut RuleEnv, args: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    const ORIGIN: usize = 0;
    const G_SELF: usize = 0;
    const G_NEXT: usize = 1;
    const G_TARZAN: usize = 2;
    const G_OLD_LENGTH: usize = 3;
    const G_VELOCITY: usize = 4;
    const G_CROUCH: usize = 5;
    const G_SPEED_PULL: usize = 6;
    const G_FRAMETIME: usize = 7;
    const G_LENGTH_MIN: usize = 8;
    const G_STRETCH: usize = 9;
    const G_AIRFRICTION: usize = 10;
    const G_OVERSTRETCH: usize = 11;
    const G_RUBBER: usize = 12;
    const G_DONTPULL: usize = 13;
    const F_GET: usize = 0;
    const F_PRE: usize = 1;
    const F_VLEN: usize = 2;
    const F_NORMALIZE: usize = 3;
    const F_BOUND: usize = 4;
    const F_MAX: usize = 5;
    const F_PULL_AIMENT: usize = 6;
    const F_POST: usize = 7;
    let hook = env.call(F_GET, &[])?[0];
    let next = env.global(G_NEXT);
    let r = if Vm::truth(next) { env.call_function(next as usize, &[args[0]])?[0] } else { 0 };
    if !Vm::truth(hook) {
        return Ok(Some([r; 3]));
    }
    let me = env.global(G_SELF);
    env.call(F_PRE, &[ent(hook), ent(me)])?;
    let me = env.global(G_SELF);
    let to_hook = sub(env.field_vec(hook, ORIGIN)?, env.field_vec(me, ORIGIN)?);
    let mut dist = f32::from_bits(env.call(F_VLEN, &[vec3(to_hook)])?[0]);
    let me = env.global(G_SELF);
    let to_hook = sub(env.field_vec(hook, ORIGIN)?, env.field_vec(me, ORIGIN)?);
    let dir = env.call(F_NORMALIZE, &[vec3(to_hook)])?.map(f32::from_bits);
    let frametime = |env: &RuleEnv| env.global_float(G_FRAMETIME);
    if truth_f(env.global_float(G_TARZAN)) {
        if env.global_float(G_OLD_LENGTH) < 0.0 {
            env.set_global_float(G_OLD_LENGTH, dist);
        }
        let v0 = env.global_vec(G_VELOCITY);
        let mut v = v0;
        let newlength = if !truth_f(env.global_float(G_CROUCH)) {
            let shorter = env.global_float(G_OLD_LENGTH) - env.global_float(G_SPEED_PULL) * frametime(env);
            f32::from_bits(env.call(F_MAX, &[arg(shorter), arg(env.global_float(G_LENGTH_MIN))])?[0])
        } else {
            env.global_float(G_OLD_LENGTH)
        };
        let stretch = qdiv(dist - newlength, env.global_float(G_STRETCH));
        let spd = f32::from_bits(env.call(F_BOUND, &[arg(0.0), arg(stretch), arg(1.0)])?[0]);
        env.set_global_float(G_OLD_LENGTH, newlength);
        v = scale(v, 1.0 - frametime(env) * env.global_float(G_AIRFRICTION));
        if dot(v, dir) < 0.0 {
            v = add(v, scale(dir, frametime(env) * spd * env.global_float(G_OVERSTRETCH)));
        }
        v = add(v, scale(dir, frametime(env) * spd * env.global_float(G_RUBBER)));
        if env.global_float(G_TARZAN) >= 2.0 {
            env.call(F_PULL_AIMENT, &[ent(hook), vec3(v), vec3(v0), vec3(dir)])?;
            if !truth_f(env.global_float(G_DONTPULL)) {
                env.set_global_vec(G_VELOCITY, v);
            }
        } else {
            env.set_global_vec(G_VELOCITY, v);
        }
    } else {
        let end = sub(env.field_vec(hook, ORIGIN)?, scale(dir, 50.0));
        dist = f32::from_bits(env.call(F_VLEN, &[vec3(sub(end, env.field_vec(hook, ORIGIN)?))])?[0]);
        let mut spd = if dist < 200.0 {
            // fteqcc's `/ 200` as `* 0.005`.
            dist * (env.global_float(G_SPEED_PULL) * 0.005)
        } else {
            env.global_float(G_SPEED_PULL)
        };
        if spd < 50.0 {
            spd = 0.0;
        }
        env.set_global_vec(G_VELOCITY, scale(dir, spd));
    }
    let me = env.global(G_SELF);
    env.call(F_POST, &[ent(hook), ent(me)])?;
    Ok(Some([r; 3]))
}

/// `ITEM_UNLIMITED_WEAPON_AMMO`.
const ITEM_UNLIMITED_WEAPON_AMMO: i32 = 1;

/// `void(void) weapon_hook_explode_think` (`server/weapon/hook.qc`),
/// the gravity bomb's blast (`self`), every 0.05 second for
/// `g_balance_hook_secondary_duration`: what is left of its damage
/// falls as `(1 - t / duration) ^ g_balance_hook_secondary_power`, each
/// blast the share lost since the last one (`cnt`), counted as a shot
/// of its owner; its later blasts tell no death (`HITTYPE_NOINFO`).
/// Switched by `sv_rust_weapon_hook`, with the next four.
pub(super) const WEAPON_HOOK_EXPLODE_THINK: Rule = Rule {
    function: "weapon_hook_explode_think",
    cvar: "sv_rust_weapon_hook",
    code: 0x46b25f01301bfa57,
    parms: &[],
    returns: 0,
    fields: &["teleport_time", "cnt", "owner", "dmg", "dmg_edge", "dmg_radius", "dmg_force", "projectiledeathtype", "nextthink"],
    globals: &["self", "time", "g_balance_hook_secondary_duration", "g_balance_hook_secondary_power", "world", "HITTYPE_NOINFO"],
    calls: &["bound", "pow", "weapon_score_fires", "damage_radius", "remove"],
    strings: &[],
    run: RuleRun::Acts(weapon_hook_explode_think),
};

fn weapon_hook_explode_think(env: &mut RuleEnv, _: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    const TELEPORT_TIME: usize = 0;
    const CNT: usize = 1;
    const OWNER: usize = 2;
    const DMG: usize = 3;
    const DMG_EDGE: usize = 4;
    const DMG_RADIUS: usize = 5;
    const DMG_FORCE: usize = 6;
    const DEATHTYPE: usize = 7;
    const NEXTTHINK: usize = 8;
    const G_SELF: usize = 0;
    const G_TIME: usize = 1;
    const G_DURATION: usize = 2;
    const G_POWER: usize = 3;
    const G_WORLD: usize = 4;
    const G_NOINFO: usize = 5;
    const F_BOUND: usize = 0;
    const F_POW: usize = 1;
    const F_SCORE: usize = 2;
    const F_RADIUS: usize = 3;
    const F_REMOVE: usize = 4;
    /// `EFFECT_IMPACT_HOOKBOOMB`.
    const IMPACT_HOOKBOMB: f32 = 14.0;
    let me = env.global(G_SELF);
    let dt = env.global_float(G_TIME) - env.field_float(me, TELEPORT_TIME)?;
    let left = 1.0 - qdiv(dt, env.global_float(G_DURATION));
    let left = env.call(F_BOUND, &[arg(0.0), arg(left), arg(1.0)])?;
    let next = f32::from_bits(env.call(F_POW, &[left, [env.global(G_POWER), 0, 0]])?[0]);
    let me = env.global(G_SELF);
    let f = env.field_float(me, CNT)? - next;
    env.set_field_float(me, CNT, next)?;
    env.call(F_SCORE, &[ent(env.field(me, OWNER)?), arg(HOOK_WEAPON), arg(1.0)])?;
    let me = env.global(G_SELF);
    let owner = env.field(me, OWNER)?;
    let args = [
        ent(me),
        ent(owner),
        arg(env.field_float(me, DMG)? * f),
        arg(env.field_float(me, DMG_EDGE)? * f),
        [env.field(me, DMG_RADIUS)?, 0, 0],
        ent(env.field(me, OWNER)?),
        arg(env.field_float(me, DMG_FORCE)? * f),
        arg(IMPACT_HOOKBOMB),
        [env.field(me, DEATHTYPE)?, 0, 0],
        ent(env.global(G_WORLD)),
    ];
    env.call(F_RADIUS, &args)?;
    let me = env.global(G_SELF);
    env.set_field_float(me, DEATHTYPE, bitor(env.field_float(me, DEATHTYPE)?, env.global_float(G_NOINFO) as i32))?;
    if dt < env.global_float(G_DURATION) {
        env.set_field_float(me, NEXTTHINK, env.global_float(G_TIME) + 0.05)?;
    } else {
        env.call(F_REMOVE, &[ent(me)])?;
    }
    Ok(Some([env.vm.globals[0]; 3]))
}

/// `void(void) weapon_hook_explode2`: the gravity bomb (`self`) goes
/// off: no longer hurt nor touching, unseen, sparing its owner's team
/// (`HITTYPE_NOTEAMDAMAGE`), still, its blasts starting now at full
/// strength (`cnt 1`).
pub(super) const WEAPON_HOOK_EXPLODE2: Rule = Rule {
    function: "weapon_hook_explode2",
    cvar: "sv_rust_weapon_hook",
    code: 0x722a549eed2a86a8,
    parms: &[],
    returns: 0,
    fields: &["event_damage", "touch", "effects", "projectiledeathtype", "think", "nextthink", "teleport_time", "cnt", "movetype"],
    globals: &["self", "time", "HITTYPE_NOTEAMDAMAGE"],
    calls: &["stdproc_nothing", "weapon_hook_explode_think"],
    strings: &[],
    run: RuleRun::Acts(weapon_hook_explode2),
};

fn weapon_hook_explode2(env: &mut RuleEnv, _: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    const EVENT_DAMAGE: usize = 0;
    const TOUCH: usize = 1;
    const EFFECTS: usize = 2;
    const DEATHTYPE: usize = 3;
    const THINK: usize = 4;
    const NEXTTHINK: usize = 5;
    const TELEPORT_TIME: usize = 6;
    const CNT: usize = 7;
    const MOVETYPE: usize = 8;
    const G_SELF: usize = 0;
    const G_TIME: usize = 1;
    const G_NOTEAMDAMAGE: usize = 2;
    const F_NOTHING: usize = 0;
    const F_THINK: usize = 1;
    /// `VM_EF_NODRAW`.
    const EF_NODRAW: i32 = 16;
    let me = env.global(G_SELF);
    // `NULL`, the never written global that is 0.
    env.set_field(me, EVENT_DAMAGE, 0)?;
    env.set_field(me, TOUCH, env.function(F_NOTHING))?;
    env.set_field_float(me, EFFECTS, bitor(env.field_float(me, EFFECTS)?, EF_NODRAW))?;
    env.set_field_float(me, DEATHTYPE, bitor(env.field_float(me, DEATHTYPE)?, env.global_float(G_NOTEAMDAMAGE) as i32))?;
    env.set_field(me, THINK, env.function(F_THINK))?;
    let now = env.global(G_TIME);
    env.set_field(me, NEXTTHINK, now)?;
    env.set_field(me, TELEPORT_TIME, now)?;
    env.set_field_float(me, CNT, 1.0)?;
    env.set_field_float(me, MOVETYPE, MOVETYPE_NONE)?;
    Ok(Some([env.vm.globals[0]; 3]))
}

/// `void(void) weapon_hook_touch2`: the gravity bomb touches
/// (`PROJECTILE_TOUCH`), then goes off (`self.use`).
pub(super) const WEAPON_HOOK_TOUCH2: Rule = Rule {
    function: "weapon_hook_touch2",
    cvar: "sv_rust_weapon_hook",
    code: 0xe7a67a620b1b5775,
    parms: &[],
    returns: 0,
    fields: &["owner", "clipgroup", "lastpushtime", "velocity", "origin", "solid", "use"],
    globals: &["self", "other", "time", "trace_plane_normal", "trace_ent"],
    calls: &["plugin_chain_projectile_touch_handle", "setorigin", "projectile_no_impact_check", "stdproc_remove", "projectile_update_next_frame"],
    strings: &[],
    run: RuleRun::Acts(weapon_hook_touch2),
};

fn weapon_hook_touch2(env: &mut RuleEnv, _: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    const USE: usize = 6;
    const G_SELF: usize = 0;
    if super::weapons::projectile_touch(env)? {
        let f = env.field(env.global(G_SELF), USE)?;
        env.call_function(f as usize, &[])?;
    }
    Ok(Some([env.vm.globals[0]; 3]))
}

/// `void(void) weapon_hook_attack2`: `self` throws a gravity bomb
/// (`g_balance_hook_secondary_*`), straight up at
/// `g_balance_hook_secondary_speed`, falling, going off when it touches
/// or after `_lifetime`; it costs `_ammo` cells without unlimited ammo.
pub(super) const WEAPON_HOOK_ATTACK2: Rule = Rule {
    function: "weapon_hook_attack2",
    cvar: "sv_rust_weapon_hook",
    code: 0x5a9a52b5833cdaed,
    parms: &[],
    returns: 0,
    fields: &["items", "ammo_cells", "nextthink", "think", "use", "touch", "velocity"],
    globals: &[
        "self",
        "time",
        "v_forward",
        "weapon_shotorg",
        "HITTYPE_SECONDARY",
        "g_balance_hook_secondary_ammo",
        "g_balance_hook_secondary_damage",
        "g_balance_hook_secondary_edgedamage",
        "g_balance_hook_secondary_radius",
        "g_balance_hook_secondary_force",
        "g_balance_hook_secondary_gravity",
        "g_balance_hook_secondary_lifetime",
        "g_balance_hook_secondary_speed",
    ],
    calls: &[
        "weapon_setup_shotdir",
        "projectile",
        "projectile_setup",
        "projectile_think2use",
        "weapon_hook_explode2",
        "weapon_hook_touch2",
        "weapon_setup_projectile_velocity",
    ],
    strings: &["weapons/hookbomb_fire.wav"],
    run: RuleRun::Acts(weapon_hook_attack2),
};

fn weapon_hook_attack2(env: &mut RuleEnv, _: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    const ITEMS: usize = 0;
    const AMMO_CELLS: usize = 1;
    const NEXTTHINK: usize = 2;
    const THINK: usize = 3;
    const USE: usize = 4;
    const TOUCH: usize = 5;
    const VELOCITY: usize = 6;
    const G_SELF: usize = 0;
    const G_TIME: usize = 1;
    const G_FORWARD: usize = 2;
    const G_SHOTORG: usize = 3;
    const G_SECONDARY: usize = 4;
    const G_AMMO: usize = 5;
    const G_DAMAGE: usize = 6;
    const G_GRAVITY: usize = 10;
    const G_LIFETIME: usize = 11;
    const G_SPEED: usize = 12;
    const F_SHOTDIR: usize = 0;
    const F_PROJECTILE: usize = 1;
    const F_SETUP: usize = 2;
    const F_THINK2USE: usize = 3;
    const F_EXPLODE2: usize = 4;
    const F_TOUCH2: usize = 5;
    const F_VELOCITY: usize = 6;
    const S_SOUND: usize = 0;
    /// `PROJECTILE_HOOKBOMB`.
    const PROJECTILE_HOOKBOMB: f32 = 15.0;
    let me = env.global(G_SELF);
    if !truth_f(bitand(env.field_float(me, ITEMS)?, ITEM_UNLIMITED_WEAPON_AMMO)) {
        env.set_field_float(me, AMMO_CELLS, env.field_float(me, AMMO_CELLS)? - env.global_float(G_AMMO))?;
    }
    let forward = env.global_vec(G_FORWARD);
    env.call(F_SHOTDIR, &[ent(me), vec3(forward), arg(4.0), env.string(S_SOUND), arg(0.0)])?;
    let me = env.global(G_SELF);
    let gren = env.call(F_PROJECTILE, &[arg(1.0), arg(PROJECTILE_HOOKBOMB), arg(1.0), ent(me)])?[0];
    let g = |env: &RuleEnv, k: usize| [env.global(k), 0, 0];
    let deathtype = bitor(HOOK_WEAPON, env.global_float(G_SECONDARY) as i32);
    env.call(
        F_SETUP,
        &[
            ent(gren),
            vec3(env.global_vec(G_SHOTORG)),
            arg(0.0),
            arg(deathtype),
            g(env, G_DAMAGE),
            g(env, G_DAMAGE + 1),
            g(env, G_DAMAGE + 2),
            g(env, G_DAMAGE + 3),
            g(env, G_GRAVITY),
            arg(MOVETYPE_TOSS),
        ],
    )?;
    env.set_field_float(gren, NEXTTHINK, env.global_float(G_TIME) + env.global_float(G_LIFETIME))?;
    env.set_field(gren, THINK, env.function(F_THINK2USE))?;
    env.set_field(gren, USE, env.function(F_EXPLODE2))?;
    env.set_field(gren, TOUCH, env.function(F_TOUCH2))?;
    env.set_field_vec(gren, VELOCITY, scale([0.0, 0.0, 1.0], env.global_float(G_SPEED)))?;
    env.call(F_VELOCITY, &[ent(gren)])?;
    Ok(Some([env.vm.globals[0]; 3]))
}

/// `float(float req) weapon_hook`, the hook weapon's requests, `self`
/// the player. Its think: the attack button or the hook button throws
/// the hook (`HOOK_FIRING`, for `hook_player_think`) when none is out
/// nor waiting for the button's release, after `hook_refire`, for
/// `g_balance_hook_primary_fuel` cells; the second attack throws a
/// gravity bomb (`g_balance_hook_secondary`). While it is out its next
/// throw waits `g_balance_hook_primary_refire`; latched, it lets go
/// after `_hooked_time_max`, and burns `_hooked_fuel` cells a second
/// after `_hooked_time_free` (then lets go and switches to the best
/// weapon when they are out). Crouching lets the rope out (pulled again
/// with a button), the buttons' release takes the hook back. The
/// precache and the settings' cache are left to the QuakeC. Switched by
/// `sv_rust_weapon_think`.
pub(super) const WEAPON_HOOK: Rule = Rule {
    function: "weapon_hook",
    cvar: "sv_rust_weapon_think",
    code: 0x900865372f2894a5,
    parms: &[1],
    returns: 1,
    fields: &["button0", "button3", "button5", "hook", "hook_state", "hook_refire", "state", "items", "ammo_cells", "hook_time_hooked", "hook_time_fueldecrease"],
    globals: &[
        "self",
        "time",
        "BUTTON_HOOK",
        "g_balance_hook_secondary",
        "g_balance_hook_secondary_refire",
        "g_balance_hook_secondary_animtime",
        "g_balance_hook_primary_refire",
        "g_balance_hook_primary_hooked_time_max",
        "g_balance_hook_primary_hooked_fuel",
        "g_balance_hook_primary_hooked_time_free",
        "g_balance_hook_primary_fuel",
        "g_balance_hook_primary_animtime",
        "HOOK_FIRING",
        "HOOK_REMOVING",
        "HOOK_PULLING",
        "HOOK_RELEASING",
        "HOOK_WAITING_FOR_RELEASE",
        "weapon_deathtype",
        "weapon_deathtypestring",
        "weapon_fragprefix",
        "HITTYPE_SECONDARY",
    ],
    calls: &["weapon_prepareattack", "weapon_hook_attack2", "weapon_thinkf", "weapon_ready", "max", "weapon_best", "weapon_switch_force"],
    strings: &["did the impossible", "has run into #'s gravity bomb", "was hooked by", "^xF44HOOK"],
    run: RuleRun::Acts(weapon_hook),
};

fn weapon_hook(env: &mut RuleEnv, args: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    const BUTTON_ATCK: usize = 0;
    const BUTTON_ATCK2: usize = 1;
    const BUTTON_CROUCH: usize = 2;
    const HOOK: usize = 3;
    const HOOK_STATE: usize = 4;
    const REFIRE: usize = 5;
    const STATE: usize = 6;
    const ITEMS: usize = 7;
    const AMMO_CELLS: usize = 8;
    const TIME_HOOKED: usize = 9;
    const FUELDECREASE: usize = 10;
    const G_SELF: usize = 0;
    const G_TIME: usize = 1;
    const G_BUTTON_HOOK: usize = 2;
    const G_SECONDARY: usize = 3;
    const G_S_REFIRE: usize = 4;
    const G_S_ANIMTIME: usize = 5;
    const G_P_REFIRE: usize = 6;
    const G_TIME_MAX: usize = 7;
    const G_HOOKED_FUEL: usize = 8;
    const G_TIME_FREE: usize = 9;
    const G_FUEL: usize = 10;
    const G_P_ANIMTIME: usize = 11;
    const G_FIRING: usize = 12;
    const G_REMOVING: usize = 13;
    const G_PULLING: usize = 14;
    const G_RELEASING: usize = 15;
    const G_WAITING: usize = 16;
    const G_DEATHTYPE: usize = 17;
    const G_DEATHTYPESTRING: usize = 18;
    const G_FRAGPREFIX: usize = 19;
    const G_HITTYPE_SECONDARY: usize = 20;
    const F_PREPARE: usize = 0;
    const F_ATTACK2: usize = 1;
    const F_THINKF: usize = 2;
    const F_READY: usize = 3;
    const F_MAX: usize = 4;
    const F_BEST: usize = 5;
    const F_SWITCH_FORCE: usize = 6;
    const S_SUICIDE: usize = 0;
    const S_BOMB: usize = 1;
    const S_HOOKED: usize = 2;
    const S_PREFIX: usize = 3;
    let req = f32::from_bits(args[0][0]);
    let me = env.global(G_SELF);
    let done = Ok(Some(arg(1.0)));
    let state = |env: &RuleEnv| env.field_float(me, HOOK_STATE);
    let set_state = |env: &mut RuleEnv, s: f32| env.set_field_float(me, HOOK_STATE, s);
    match req {
        // `WEAPON_REQUEST_AIM`, the reload and clear: nothing.
        3.0 | 7.0 | 9.0 => return done,
        // `WEAPON_REQUEST_SETUP`.
        1.0 => {
            let s = clear_bit(state(env)?, env.global_float(G_WAITING));
            set_state(env, s)?;
            return done;
        }
        5.0 => {
            env.set_global(G_DEATHTYPESTRING, env.string(S_SUICIDE)[0]);
            return done;
        }
        6.0 => {
            if truth_f(bitand(env.global_float(G_DEATHTYPE), env.global_float(G_HITTYPE_SECONDARY) as i32)) {
                env.set_global(G_DEATHTYPESTRING, env.string(S_BOMB)[0]);
            } else {
                env.set_global(G_DEATHTYPESTRING, env.string(S_HOOKED)[0]);
                env.set_global(G_FRAGPREFIX, env.string(S_PREFIX)[0]);
            }
            return done;
        }
        // `WEAPON_REQUEST_RESETPLAYER`.
        8.0 => {
            env.set_field(me, REFIRE, env.global(G_TIME))?;
            return done;
        }
        2.0 => {}
        // The precache (`hook_init`), the settings' cache.
        _ => return Ok(None),
    }
    let Some(button_hook) = env.field_by_ofs(me, env.global(G_BUTTON_HOOK))? else { return Ok(None) };
    let button_hook = Vm::truth(button_hook);
    let pressed = |env: &RuleEnv| -> anyhow::Result<bool> { Ok(env.field_true(me, BUTTON_ATCK)? || button_hook) };
    let [firing, removing, pulling, releasing, waiting] =
        [G_FIRING, G_REMOVING, G_PULLING, G_RELEASING, G_WAITING].map(|k| env.global_float(k));
    let bit = |s: f32, b: f32| truth_f(bitand(s, b as i32));
    if pressed(env)?
        && !env.field_true(me, HOOK)?
        && !bit(state(env)?, waiting)
        && !bit(state(env)?, firing)
        && env.global_float(G_TIME) > env.field_float(me, REFIRE)?
        && Vm::truth(env.call(F_PREPARE, &[arg(0.0), arg(-1.0)])?[0])
    {
        if !truth_f(bitand(env.field_float(me, ITEMS)?, ITEM_UNLIMITED_WEAPON_AMMO)) {
            env.set_field_float(me, AMMO_CELLS, env.field_float(me, AMMO_CELLS)? - env.global_float(G_FUEL))?;
        }
        let s = bitor(state(env)?, firing as i32);
        set_state(env, s)?;
        env.call(F_THINKF, &[arg(0.0), [env.global(G_P_ANIMTIME), 0, 0], [env.function(F_READY), 0, 0]])?;
    }
    if env.field_true(me, BUTTON_ATCK2)?
        && truth_f(env.global_float(G_SECONDARY))
        && Vm::truth(env.call(F_PREPARE, &[arg(1.0), [env.global(G_S_REFIRE), 0, 0]])?[0])
    {
        env.call(F_ATTACK2, &[])?;
        env.call(F_THINKF, &[arg(1.0), [env.global(G_S_ANIMTIME), 0, 0], [env.function(F_READY), 0, 0]])?;
    }
    if env.field_true(me, HOOK)? {
        let later = arg(env.global_float(G_TIME) + env.global_float(G_P_REFIRE));
        let r = env.call(F_MAX, &[[env.field(me, REFIRE)?, 0, 0], later])?[0];
        env.set_field(me, REFIRE, r)?;
    }
    let hook = env.field(me, HOOK)?;
    if Vm::truth(hook) && env.field_float(hook, STATE)? == LATCHED {
        let now = env.global_float(G_TIME);
        if env.global_float(G_TIME_MAX) > 0.0 && now > env.field_float(me, TIME_HOOKED)? + env.global_float(G_TIME_MAX) {
            let s = bitor(state(env)?, removing as i32);
            set_state(env, s)?;
        }
        if env.global_float(G_HOOKED_FUEL) > 0.0
            && now > env.field_float(me, FUELDECREASE)?
            && !truth_f(bitand(env.field_float(me, ITEMS)?, ITEM_UNLIMITED_WEAPON_AMMO))
        {
            let burnt = |env: &RuleEnv| -> anyhow::Result<f32> {
                Ok((env.global_float(G_TIME) - env.field_float(me, FUELDECREASE)?) * env.global_float(G_HOOKED_FUEL))
            };
            if env.field_float(me, AMMO_CELLS)? >= burnt(env)? {
                let left = env.field_float(me, AMMO_CELLS)? - burnt(env)?;
                env.set_field_float(me, AMMO_CELLS, left)?;
                env.set_field(me, FUELDECREASE, env.global(G_TIME))?;
            } else {
                env.set_field_float(me, AMMO_CELLS, 0.0)?;
                let s = bitor(state(env)?, removing as i32);
                set_state(env, s)?;
                let best = env.call(F_BEST, &[ent(me)])?;
                env.call(F_SWITCH_FORCE, &[ent(me), best])?;
            }
        }
    } else {
        env.set_field(me, TIME_HOOKED, env.global(G_TIME))?;
        env.set_field_float(me, FUELDECREASE, env.global_float(G_TIME) + env.global_float(G_TIME_FREE))?;
    }
    if env.field_true(me, BUTTON_CROUCH)? {
        let s = clear_bit(state(env)?, pulling);
        set_state(env, s)?;
        let s = if pressed(env)? { clear_bit(state(env)?, releasing) } else { bitor(state(env)?, releasing as i32) };
        set_state(env, s)?;
    } else {
        let s = bitor(state(env)?, pulling as i32);
        set_state(env, s)?;
        let s = clear_bit(state(env)?, releasing);
        set_state(env, s)?;
        if pressed(env)? {
            if env.field_true(me, HOOK)? {
                let s = bitor(state(env)?, waiting as i32);
                set_state(env, s)?;
            }
        } else {
            let s = bitor(state(env)?, removing as i32);
            set_state(env, s)?;
            let s = clear_bit(state(env)?, waiting);
            set_state(env, s)?;
        }
    }
    done
}

/// `void(void) hook_init_common`, once a map: the rope's pull hooked on
/// the player's move (`physics_hook_enable`), its settings' sender for
/// the clients' prediction (`hook_physics_sender`), the hook's model and
/// sounds precached, and its functions hooked on the plugin chains
/// (connect, damage, think, clear, spawn). Switched by
/// `sv_rust_hook_init`, with the next two.
pub(super) const HOOK_INIT_COMMON: Rule = Rule {
    function: "hook_init_common",
    cvar: "sv_rust_hook_init",
    code: 0x85bcf440dc96d57,
    parms: &[],
    returns: 0,
    fields: &[],
    globals: &[
        "hook_init_done",
        "hook_physics_sender",
        "plugin_chain_client_connect_real",
        "hook_client_connect_real_next",
        "plugin_chain_damage_mods_set",
        "hook_damage_mods_set_next",
        "plugin_chain_player_think",
        "hook_player_think_next",
        "plugin_chain_player_clear",
        "hook_player_clear_next",
        "plugin_chain_entity_spawn_pre",
        "hook_entity_pre_spawn_next",
    ],
    calls: &[
        "physics_hook_enable",
        "spawn",
        "net_link_entity",
        "hook_physics_send",
        "precache_model",
        "precache_sound",
        "hook_client_connect_real",
        "hook_damage_mods_set",
        "hook_player_think",
        "hook_player_clear",
        "hook_entity_pre_spawn",
    ],
    strings: &["models/hook.md3", "weapons/hook_fire.wav", "weapons/hook_impact.wav"],
    run: RuleRun::Acts(hook_init_common),
};

fn hook_init_common(env: &mut RuleEnv, _: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    const G_DONE: usize = 0;
    const G_SENDER: usize = 1;
    /// The `(chain, next)` pairs.
    const G_CHAINS: usize = 2;
    const F_ENABLE: usize = 0;
    const F_SPAWN: usize = 1;
    const F_LINK: usize = 2;
    const F_SEND: usize = 3;
    const F_PRECACHE_MODEL: usize = 4;
    const F_PRECACHE_SOUND: usize = 5;
    /// The chains' functions.
    const F_CHAINS: usize = 6;
    const S_MODEL: usize = 0;
    const S_FIRE: usize = 1;
    const S_IMPACT: usize = 2;
    if Vm::truth(env.global(G_DONE)) {
        return Ok(Some([env.vm.globals[0]; 3]));
    }
    env.call(F_ENABLE, &[])?;
    let sender = env.call(F_SPAWN, &[])?[0];
    env.set_global(G_SENDER, sender);
    let send = env.function(F_SEND);
    env.call(F_LINK, &[ent(sender), arg(0.0), arg(0.0), [send, 0, 0]])?;
    env.set_global_float(G_DONE, 1.0);
    env.call(F_PRECACHE_MODEL, &[env.string(S_MODEL)])?;
    env.call(F_PRECACHE_SOUND, &[env.string(S_FIRE)])?;
    env.call(F_PRECACHE_SOUND, &[env.string(S_IMPACT)])?;
    for i in 0..5 {
        let (chain, next) = (G_CHAINS + 2 * i, G_CHAINS + 2 * i + 1);
        env.set_global(next, env.global(chain));
        let f = env.function(F_CHAINS + i);
        env.set_global(chain, f);
    }
    Ok(Some([env.vm.globals[0]; 3]))
}

/// `void(void) physics_hook_enable` (`client-server/physics/hook.qc`),
/// once: `physics_hook` hooked on the player's move
/// (`physics_player_plug`).
pub(super) const PHYSICS_HOOK_ENABLE: Rule = Rule {
    function: "physics_hook_enable",
    cvar: "sv_rust_hook_init",
    code: 0x3ad0c63a6b21234c,
    parms: &[],
    returns: 0,
    fields: &[],
    globals: &["physics_hook_enabled", "physics_player_plug", "physics_hook_next"],
    calls: &["physics_hook"],
    strings: &[],
    run: RuleRun::Acts(physics_hook_enable),
};

fn physics_hook_enable(env: &mut RuleEnv, _: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    const G_ENABLED: usize = 0;
    const G_PLUG: usize = 1;
    const G_NEXT: usize = 2;
    const F_PHYSICS_HOOK: usize = 0;
    if Vm::truth(env.global(G_ENABLED)) {
        return Ok(Some([env.vm.globals[0]; 3]));
    }
    env.set_global_float(G_ENABLED, 1.0);
    env.set_global(G_NEXT, env.global(G_PLUG));
    let f = env.function(F_PHYSICS_HOOK);
    env.set_global(G_PLUG, f);
    Ok(Some([env.vm.globals[0]; 3]))
}

/// `void(entity e, string args, float set) hook_ability_init`: the
/// `hook` ability's set up, for the whole game (`e` world) only.
pub(super) const HOOK_ABILITY_INIT: Rule = Rule {
    function: "hook_ability_init",
    cvar: "sv_rust_hook_init",
    code: 0x66c9f6ebb41bbe2a,
    parms: &[1, 1, 1],
    returns: 0,
    fields: &[],
    globals: &[],
    calls: &["hook_init_common"],
    strings: &[],
    run: RuleRun::Acts(hook_ability_init),
};

fn hook_ability_init(env: &mut RuleEnv, args: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    const F_COMMON: usize = 0;
    if !Vm::truth(args[0][0]) {
        env.call(F_COMMON, &[])?;
    }
    Ok(Some([env.vm.globals[0]; 3]))
}
