//! The waypoint sprites (`marker_*`, `server/marker.qc`): markers over
//! items, players and places, their texts, health bars, fading, owner
//! links and radar icons. Their network message (`marker_SendEntity`)
//! stays QuakeC. Switched by `sv_rust_marker`.

use super::{arg, ent, qdiv};
use crate::vm::{Rule, RuleEnv, RuleRun, Vm};
use rexuiz_game::quakec::{bitand, bitor, bound};

const FIELDS: &[&str] = &[
    "target",
    "target2",
    "target3",
    "SendFlags",
    "max_health",
    "health",
    "pain_finished",
    "origin",
    "team",
    "cnt",
    "colormod",
    "fade_time",
    "teleport_time",
    "owner",
    "owned_by_field",
    "exteriormodeltoclient",
    "maxs",
    "view_ofs",
    "nextthink",
    "enemy",
    "classname",
    "color",
    // `clientcamera`: read by `marker_Customize`, not ported (it
    // decides what a real client is sent).
    "clientcamera",
    "waypointsprite_visible_for_player",
    "currentammo",
    "fade_rate",
    "think",
    "customizeentityforclient",
    "reset2",
    "waypointsprite_attachedforcarrier",
    "waypointsprite_deployed_fixed",
    "waypointsprite_deployed_personal",
    "waypointsprite_attached",
];
const TARGET: usize = 0;
const TARGET2: usize = 1;
const TARGET3: usize = 2;
const SENDFLAGS: usize = 3;
const MAX_HEALTH: usize = 4;
const HEALTH: usize = 5;
const PAIN_FINISHED: usize = 6;
const ORIGIN: usize = 7;
const TEAM: usize = 8;
const CNT: usize = 9;
const COLORMOD: usize = 10;
const FADE_TIME: usize = 11;
const TELEPORT_TIME: usize = 12;
const OWNER: usize = 13;
const OWNED_BY_FIELD: usize = 14;
const EXTERIOR: usize = 15;
const MAXS: usize = 16;
const VIEW_OFS: usize = 17;
const NEXTTHINK: usize = 18;
const ENEMY: usize = 19;
const CLASSNAME: usize = 20;
const COLOR: usize = 21;
const VISIBLE_FOR: usize = 23;
const CURRENTAMMO: usize = 24;
const FADE_RATE: usize = 25;
const THINK: usize = 26;
const CUSTOMIZE: usize = 27;
const RESET2: usize = 28;
const ATTACHED_FOR_CARRIER: usize = 29;
const DEPLOYED_FIXED: usize = 30;
const DEPLOYED_PERSONAL: usize = 31;
const ATTACHED: usize = 32;

const GLOBALS: &[&str] = &[
    "self",
    "other",
    "time",
    "waypointsprite_limitedrange",
    "waypointsprite_deployed_lifetime",
    "waypointsprite_deadlifetime",
    "team_teams",
];
const G_SELF: usize = 0;
const G_OTHER: usize = 1;
const G_TIME: usize = 2;
const G_LIMITEDRANGE: usize = 3;
const G_DEPLOYED_LIFETIME: usize = 4;
const G_DEADLIFETIME: usize = 5;
const G_TEAMS: usize = 6;

const CALLS: &[&str] = &[
    "setorigin",
    "remove",
    "marker_FadeOutIn",
    "player_entity",
    "marker_UpdateOrigin",
    "marker_Kill",
    "cvar",
    "spawn",
    "marker_Think",
    "marker_Customize",
    "marker_visible_for_player",
    "marker_Reset",
    "net_link_entity",
    "marker_SendEntity",
    "marker_Spawn",
    "marker_Disown",
    "marker_DetachCarrier",
];
const F_SETORIGIN: usize = 0;
const F_REMOVE: usize = 1;
const F_FADE: usize = 2;
const F_PLAYER_ENTITY: usize = 3;
const F_UPDATE_ORIGIN: usize = 4;
const F_KILL: usize = 5;
const F_CVAR: usize = 6;
const F_SPAWN: usize = 7;
const F_THINK: usize = 8;
const F_CUSTOMIZE: usize = 9;
const F_VISIBLE: usize = 10;
const F_RESET: usize = 11;
const F_LINK: usize = 12;
const F_SEND: usize = 13;
const F_MARKER_SPAWN: usize = 14;
const F_DISOWN: usize = 15;
const F_DETACH: usize = 16;

const STRINGS: &[&str] = &["g_waypointsprite_limitedrange", "g_waypointsprite_deployed_lifetime", "g_waypointsprite_deadlifetime", "sprite_waypoint"];
const S_CVARS: usize = 0;
const S_CLASS: usize = 3;

fn done(env: &RuleEnv) -> anyhow::Result<Option<[u32; 3]>> {
    Ok(Some([env.vm.globals[0]; 3]))
}

fn me(env: &RuleEnv) -> u32 {
    env.global(G_SELF)
}

fn time(env: &RuleEnv) -> f32 {
    env.global_float(G_TIME)
}

/// `e.SendFlags |= bits`.
fn send(env: &mut RuleEnv, e: u32, bits: i32) -> anyhow::Result<()> {
    let f = bitor(env.field_float(e, SENDFLAGS)?, bits);
    env.set_field_float(e, SENDFLAGS, f)
}

/// Whether two string values hold different text (`!=` on strings).
fn differ(env: &RuleEnv, a: u32, b: u32) -> bool {
    env.vm.string(a as i32) != env.vm.string(b as i32)
}

macro_rules! marker_rule {
    ($rule:ident, $name:literal, $code:literal, $parms:expr, $returns:literal, $run:ident) => {
        pub(super) const $rule: Rule = Rule {
            function: $name,
            cvar: "sv_rust_marker",
            code: $code,
            parms: $parms,
            returns: $returns,
            fields: FIELDS,
            globals: GLOBALS,
            calls: CALLS,
            strings: STRINGS,
            run: RuleRun::Acts($run),
        };
    };
}

marker_rule!(MARKER_UPDATE_SPRITES, "marker_UpdateSprites", 0x87056714832e89ab, &[1, 1, 1, 1], 0, update_sprites);
/// `marker_UpdateSprites(e, m1, m2, m3)`: its three texts (to others, to
/// its team, to all), each sent (flags 2, 4, 8) when its text changes.
fn update_sprites(env: &mut RuleEnv, a: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    let e = a[0][0];
    for (k, (field, bit)) in [(TARGET, 2), (TARGET2, 4), (TARGET3, 8)].into_iter().enumerate() {
        let m = a[k + 1][0];
        if differ(env, m, env.field(e, field)?) {
            env.set_field(e, field, m)?;
            send(env, e, bit)?;
        }
    }
    done(env)
}

marker_rule!(MARKER_UPDATE_HEALTH, "marker_UpdateHealth", 0x6a61fc581986d99d, &[1, 1], 0, update_health);
/// `marker_UpdateHealth(e, f)`: its health bar, `f` bounded by its
/// maximum, sent (flag 0x80) on a change or when it showed a build time.
fn update_health(env: &mut RuleEnv, a: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    let e = a[0][0];
    let f = bound(0.0, f32::from_bits(a[1][0]), env.field_float(e, MAX_HEALTH)?);
    if f != env.field_float(e, HEALTH)? || env.field_float(e, PAIN_FINISHED)? != 0.0 {
        env.set_field_float(e, HEALTH, f)?;
        env.set_field_float(e, PAIN_FINISHED, 0.0)?;
        send(env, e, 0x80)?;
    }
    done(env)
}

marker_rule!(MARKER_UPDATE_MAX_HEALTH, "marker_UpdateMaxHealth", 0x7de8ccfa708cf404, &[1, 1], 0, update_max_health);
/// `marker_UpdateMaxHealth(e, f)`: its bar's maximum, sent as the
/// health.
fn update_max_health(env: &mut RuleEnv, a: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    let e = a[0][0];
    let f = f32::from_bits(a[1][0]);
    if f != env.field_float(e, MAX_HEALTH)? || env.field_float(e, PAIN_FINISHED)? != 0.0 {
        env.set_field_float(e, MAX_HEALTH, f)?;
        env.set_field_float(e, PAIN_FINISHED, 0.0)?;
        send(env, e, 0x80)?;
    }
    done(env)
}

marker_rule!(MARKER_UPDATE_BUILD_FINISHED, "marker_UpdateBuildFinished", 0x4708b84862829230, &[1, 1], 0, update_build_finished);
/// `marker_UpdateBuildFinished(e, f)`: a build time shown instead of
/// health (`pain_finished`, no maximum), sent as the health.
fn update_build_finished(env: &mut RuleEnv, a: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    let e = a[0][0];
    let f = f32::from_bits(a[1][0]);
    if f != env.field_float(e, PAIN_FINISHED)? || env.field_float(e, MAX_HEALTH)? != 0.0 {
        env.set_field_float(e, MAX_HEALTH, 0.0)?;
        env.set_field_float(e, PAIN_FINISHED, f)?;
        send(env, e, 0x80)?;
    }
    done(env)
}

marker_rule!(MARKER_UPDATE_ORIGIN, "marker_UpdateOrigin", 0xb093ce913a1e2a20, &[1, 3], 0, update_origin);
/// `marker_UpdateOrigin(e, o)`: moved to `o`, sent (flag 64), when it
/// moves.
fn update_origin(env: &mut RuleEnv, a: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    let e = a[0][0];
    let o = a[1].map(f32::from_bits);
    if o != env.field_vec(e, ORIGIN)? {
        env.call(F_SETORIGIN, &[ent(e), a[1]])?;
        send(env, e, 64)?;
    }
    done(env)
}

marker_rule!(MARKER_UPDATE_RULE, "marker_UpdateRule", 0x1cf8e608a10a8cf4, &[1, 1], 0, update_rule);
/// `marker_UpdateRule(e, t)`: its team, sent (flag 1), unchecked.
fn update_rule(env: &mut RuleEnv, a: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    let e = a[0][0];
    env.set_field(e, TEAM, a[1][0])?;
    send(env, e, 1)?;
    done(env)
}

marker_rule!(MARKER_UPDATE_TEAM_RADAR, "marker_UpdateTeamRadar", 0x55f5caa2fd45bd73, &[1, 1, 3], 0, update_team_radar);
/// `marker_UpdateTeamRadar(e, icon, col)`: its radar icon (its low 8
/// bits) and colour, sent (flag 32), unchecked.
fn update_team_radar(env: &mut RuleEnv, a: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    let e = a[0][0];
    env.set_field_float(e, CNT, bitand(f32::from_bits(a[1][0]), 0xFF))?;
    env.set_field_vec(e, COLORMOD, a[2].map(f32::from_bits))?;
    send(env, e, 32)?;
    done(env)
}

marker_rule!(MARKER_PING, "marker_Ping", 0x7ee937237c6a00cb, &[1], 0, ping);
/// `marker_Ping(e)`: a radar circle (icon flag 0x80), always sent.
fn ping(env: &mut RuleEnv, a: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    let e = a[0][0];
    let c = bitor(env.field_float(e, CNT)?, 0x80);
    env.set_field_float(e, CNT, c)?;
    send(env, e, 32)?;
    done(env)
}

marker_rule!(MARKER_FADE_OUT_IN, "marker_FadeOutIn", 0x9d3e0c3e229b70c1, &[1, 1], 0, fade_out_in);
/// `marker_FadeOutIn(e, t)`: gone in `t` seconds; one already fading
/// later goes sooner, its fade shortened in proportion. Sent (flag 16).
fn fade_out_in(env: &mut RuleEnv, a: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    let e = a[0][0];
    let t = f32::from_bits(a[1][0]);
    let now = time(env);
    if env.field_float(e, FADE_TIME)? == 0.0 {
        env.set_field_float(e, FADE_TIME, t)?;
        env.set_field_float(e, TELEPORT_TIME, now + t)?;
    } else if t < env.field_float(e, TELEPORT_TIME)? - now {
        let current = env.field_float(e, TELEPORT_TIME)? - now;
        env.set_field_float(e, TELEPORT_TIME, now + t)?;
        let fade = qdiv(env.field_float(e, FADE_TIME)? * t, current);
        env.set_field_float(e, FADE_TIME, fade)?;
    }
    send(env, e, 16)?;
    done(env)
}

marker_rule!(MARKER_INIT, "marker_Init", 0x6a70921c764cd098, &[], 0, init);
/// `marker_Init()`: the markers' cvars cached
/// (`g_waypointsprite_limitedrange`, `_deployed_lifetime`,
/// `_deadlifetime`).
fn init(env: &mut RuleEnv, _: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    for k in 0..3 {
        let name = env.string(S_CVARS + k);
        let v = env.call(F_CVAR, &[name])?[0];
        env.set_global(G_LIMITEDRANGE + k, v);
    }
    done(env)
}

marker_rule!(MARKER_KILL, "marker_Kill", 0xd8d327dce2d58338, &[1], 0, kill);
/// `marker_Kill(wp)`: removed, its owner's link to it cleared.
fn kill(env: &mut RuleEnv, a: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    let wp = a[0][0];
    if !Vm::truth(wp) {
        return done(env);
    }
    let owner = env.field(wp, OWNER)?;
    if Vm::truth(owner) {
        let link = env.field(wp, OWNED_BY_FIELD)?;
        env.set_field_by_ofs(owner, link, 0)?;
    }
    env.call(F_REMOVE, &[ent(wp)])?;
    done(env)
}

marker_rule!(MARKER_DISOWN, "marker_Disown", 0x76c447cdb1d048ca, &[1, 1], 0, disown);
/// `marker_Disown(wp, fadetime)`: no longer its owner's (nor following
/// it), fading out in `fadetime`.
fn disown(env: &mut RuleEnv, a: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    let wp = a[0][0];
    if !Vm::truth(wp) {
        return done(env);
    }
    let owner = env.field(wp, OWNER)?;
    if Vm::truth(owner) {
        if env.field(wp, EXTERIOR)? == owner {
            env.set_field(wp, EXTERIOR, 0)?;
        }
        let link = env.field(wp, OWNED_BY_FIELD)?;
        env.set_field_by_ofs(owner, link, 0)?;
        env.set_field(wp, OWNER, 0)?;
        env.call(F_FADE, &[ent(wp), a[1]])?;
    }
    done(env)
}

marker_rule!(MARKER_THINK, "marker_Think", 0x977239a7f4b3db24, &[], 0, think);
/// `marker_Think()`, each frame: over the top of the player it follows
/// (by its offset), removed once faded out.
fn think(env: &mut RuleEnv, _: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    let e = me(env);
    let remove = env.field_float(e, FADE_TIME)? != 0.0 && time(env) >= env.field_float(e, TELEPORT_TIME)?;
    let follows = env.field(e, EXTERIOR)?;
    if Vm::truth(follows) {
        let p = env.call(F_PLAYER_ENTITY, &[ent(follows)])?[0];
        let (top, o) = (env.field_vec(p, MAXS)?[2], env.field_vec(p, ORIGIN)?);
        // `'0 0 1' * e.maxs_z + e.origin`, each component as the VM.
        let v = [0.0 * top + o[0], 0.0 * top + o[1], 1.0 * top + o[2]];
        let e = me(env);
        let ofs = env.field_vec(e, VIEW_OFS)?;
        let at: [f32; 3] = std::array::from_fn(|i| v[i] + ofs[i]);
        env.call(F_UPDATE_ORIGIN, &[ent(e), at.map(f32::to_bits)])?;
    }
    let e = me(env);
    if remove {
        env.call(F_KILL, &[ent(e)])?;
    } else {
        let now = time(env);
        env.set_field_float(e, NEXTTHINK, now)?;
    }
    done(env)
}

marker_rule!(MARKER_VISIBLE_FOR_PLAYER, "marker_visible_for_player", 0xfd79c83da58fb9df, &[1], 1, visible_for_player);
/// `marker_visible_for_player(e)`: whether `e` sees the marker (`self`):
/// a personal one only its target (`other`); a team one with the text
/// for its side (team or others), or the text for all with a colour; an
/// observer without a team only that text for all.
fn visible_for_player(env: &mut RuleEnv, a: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    let (s, e) = (me(env), a[0][0]);
    let yes = |v: bool| Ok(Some([if v { 1.0f32 } else { 0.0 }.to_bits(), 0, 0]));
    let enemy = env.field(s, ENEMY)?;
    if Vm::truth(enemy) && enemy != env.global(G_OTHER) {
        return yes(false);
    }
    let team = env.field_float(s, TEAM)?;
    if team != 0.0 {
        let empty = |env: &RuleEnv, k: usize| -> anyhow::Result<bool> { Ok(env.vm.string(env.field(s, k)? as i32).is_empty()) };
        let theirs = env.field_float(e, TEAM)?;
        if env.field_is(e, CLASSNAME, b"observer")? && theirs <= 0.0 {
            if empty(env, TARGET3)? {
                return yes(false);
            }
        } else {
            let no_all = env.field_vec(s, COLOR)? == [0.0; 3] || empty(env, TARGET3)?;
            if team != theirs && empty(env, TARGET)? && no_all {
                return yes(false);
            }
            if team == theirs && empty(env, TARGET2)? && no_all {
                return yes(false);
            }
        }
    }
    yes(true)
}

marker_rule!(MARKER_RESET, "marker_Reset", 0xb3d78643ba316e7e, &[], 0, reset);
/// `marker_Reset()`, at a match's reset: one fading out goes at once.
fn reset(env: &mut RuleEnv, _: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    let e = me(env);
    if env.field_float(e, FADE_TIME)? != 0.0 {
        env.call(F_KILL, &[ent(e)])?;
    }
    done(env)
}

marker_rule!(MARKER_SPAWN, "marker_Spawn", 0xba09be2eef432ffe, &[1, 1, 1, 1, 3, 1, 1, 1, 1, 1], 1, spawn);
/// `marker_Spawn(spr, lifetime, maxdistance, ref, ofs, showto, t, own,
/// ownfield, hideable)`: a new marker (class `sprite_waypoint`) fading
/// over `lifetime` (none: 0), seen up to `maxdistance` (0: anywhere),
/// following `ref` at `ofs` (else at `ofs`), for `showto` only (else
/// all), of team `t` (its text then the team's, else the others'),
/// linked from `own.ownfield` (replacing and removing the previous
/// one), hideable by the client; thinking each frame, networked.
fn spawn(env: &mut RuleEnv, a: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    let (spr, lifetime, maxdistance, reference, ofs, showto, t, own, ownfield, hideable) = (a[0][0], a[1][0], a[2][0], a[3][0], a[4], a[5][0], a[6][0], a[7][0], a[8][0], a[9][0]);
    let wp = env.call(F_SPAWN, &[])?[0];
    let class = env.string(S_CLASS)[0];
    env.set_field(wp, CLASSNAME, class)?;
    let life = f32::from_bits(lifetime);
    let now = time(env);
    env.set_field_float(wp, TELEPORT_TIME, now + life)?;
    env.set_field(wp, FADE_TIME, lifetime)?;
    env.set_field(wp, EXTERIOR, reference)?;
    if Vm::truth(reference) {
        env.set_field_vec(wp, VIEW_OFS, ofs.map(f32::from_bits))?;
        let (o, d) = (env.field_vec(reference, ORIGIN)?, ofs.map(f32::from_bits));
        let at: [f32; 3] = std::array::from_fn(|i| o[i] + d[i]);
        env.call(F_SETORIGIN, &[ent(wp), at.map(f32::to_bits)])?;
    } else {
        env.call(F_SETORIGIN, &[ent(wp), ofs])?;
    }
    env.set_field(wp, ENEMY, showto)?;
    env.set_field(wp, TEAM, t)?;
    env.set_field(wp, OWNER, own)?;
    env.set_field(wp, CURRENTAMMO, hideable)?;
    if Vm::truth(own) {
        let old = env.field_by_ofs(own, ownfield)?.ok_or_else(|| anyhow::anyhow!("marker_Spawn: no field {ownfield}"))?;
        if Vm::truth(old) {
            env.call(F_REMOVE, &[ent(old)])?;
        }
        env.set_field_by_ofs(own, ownfield, wp)?;
        env.set_field(wp, OWNED_BY_FIELD, ownfield)?;
    }
    env.set_field(wp, FADE_RATE, maxdistance)?;
    let f = env.function(F_THINK);
    env.set_field(wp, THINK, f)?;
    env.set_field_float(wp, NEXTTHINK, now)?;
    let text = if Vm::truth(t) { TARGET2 } else { TARGET };
    env.set_field(wp, text, spr)?;
    for (k, f) in [(CUSTOMIZE, F_CUSTOMIZE), (VISIBLE_FOR, F_VISIBLE), (RESET2, F_RESET)] {
        let v = env.function(f);
        env.set_field(wp, k, v)?;
    }
    let sender = env.function(F_SEND);
    env.call(F_LINK, &[ent(wp), arg(0.0), arg(0.0), [sender, 0, 0]])?;
    Ok(Some([wp, 0, 0]))
}

/// `marker_Spawn(spr, lifetime, maxdistance, ref, ofs, 0, t, self,
/// ownfield, hideable)` through the QuakeC function (or its rule).
#[allow(clippy::too_many_arguments)]
fn spawn_for(env: &mut RuleEnv, spr: u32, lifetime: f32, maxdistance: f32, reference: u32, ofs: [u32; 3], t: f32, own: u32, ownfield: u32, hideable: f32) -> anyhow::Result<Option<[u32; 3]>> {
    let wp = env.call(F_MARKER_SPAWN, &[[spr, 0, 0], arg(lifetime), arg(maxdistance), ent(reference), ofs, ent(0), arg(t), ent(own), [ownfield, 0, 0], arg(hideable)])?[0];
    Ok(Some([wp, 0, 0]))
}

/// A deployed marker's team: its owner's in a team game.
fn deploy_team(env: &RuleEnv, e: u32) -> anyhow::Result<f32> {
    Ok(if env.global_true(G_TEAMS) { env.field_float(e, TEAM)? } else { 0.0 })
}

/// A deployed marker's range: `g_waypointsprite_limitedrange` if
/// limited, else none.
fn deploy_range(env: &RuleEnv, limited: u32) -> f32 {
    if f32::from_bits(limited) != 0.0 { env.global_float(G_LIMITEDRANGE) } else { 0.0 }
}

marker_rule!(MARKER_SPAWN_FIXED, "marker_SpawnFixed", 0xa50f1b17baf425de, &[1, 3, 1, 1], 1, spawn_fixed);
/// `marker_SpawnFixed(spr, ofs, own, ownfield)`: a lasting, hideable
/// marker at `ofs` for all, linked from `own.ownfield`.
fn spawn_fixed(env: &mut RuleEnv, a: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    spawn_for(env, a[0][0], 0.0, 0.0, 0, a[1], 0.0, a[2][0], a[3][0], 1.0)
}

marker_rule!(MARKER_DEPLOY_FIXED, "marker_DeployFixed", 0x4383ceea907f8573, &[1, 1, 3], 1, deploy_fixed);
/// `marker_DeployFixed(spr, limited_range, ofs)`: a player's marker at
/// `ofs` (`waypointsprite_deployed_fixed`), its team's in a team game,
/// fading over `g_waypointsprite_deployed_lifetime`.
fn deploy_fixed(env: &mut RuleEnv, a: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    let e = me(env);
    let t = deploy_team(env, e)?;
    let range = deploy_range(env, a[1][0]);
    let (life, field) = (env.global_float(G_DEPLOYED_LIFETIME), env.field_ofs(DEPLOYED_FIXED));
    spawn_for(env, a[0][0], life, range, 0, a[2], t, e, field, 0.0)
}

marker_rule!(MARKER_DEPLOY_PERSONAL, "marker_DeployPersonal", 0xa5e4beb28fc4a834, &[1, 3], 1, deploy_personal);
/// `marker_DeployPersonal(spr, ofs)`: a player's lasting marker at
/// `ofs` (`waypointsprite_deployed_personal`).
fn deploy_personal(env: &mut RuleEnv, a: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    let e = me(env);
    let field = env.field_ofs(DEPLOYED_PERSONAL);
    spawn_for(env, a[0][0], 0.0, 0.0, 0, a[1], 0.0, e, field, 0.0)
}

marker_rule!(MARKER_ATTACH, "marker_Attach", 0xaf183e44f188c88e, &[1, 1], 1, attach);
/// `marker_Attach(spr, limited_range)`: a marker over the player
/// (`waypointsprite_attached`), none while it carries one as a carrier.
fn attach(env: &mut RuleEnv, a: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    let e = me(env);
    if Vm::truth(env.field(e, ATTACHED_FOR_CARRIER)?) {
        return Ok(Some([0, 0, 0]));
    }
    let t = deploy_team(env, e)?;
    let range = deploy_range(env, a[1][0]);
    let top = env.field_vec(e, MAXS)?[2];
    // `'0 0 1' * self.maxs_z`.
    let ofs = [0.0 * top, 0.0 * top, top].map(f32::to_bits);
    let (life, field) = (env.global_float(G_DEPLOYED_LIFETIME), env.field_ofs(ATTACHED));
    spawn_for(env, a[0][0], life, range, e, ofs, t, e, field, 0.0)
}

marker_rule!(MARKER_ATTACH_CARRIER, "marker_AttachCarrier", 0x1520e063da801d6c, &[1, 1], 1, attach_carrier);
/// `marker_AttachCarrier(spr, carrier)`: its attached marker replaced
/// by a lasting carrier's one (`waypointsprite_attachedforcarrier`), of
/// its team, over it at the top of `self`'s box.
fn attach_carrier(env: &mut RuleEnv, a: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    let carrier = a[1][0];
    let old = env.field(carrier, ATTACHED)?;
    env.call(F_KILL, &[ent(old)])?;
    let top = env.field_vec(me(env), MAXS)?[2];
    let ofs = [0.0 * top, 0.0 * top, top].map(f32::to_bits);
    let t = env.field_float(carrier, TEAM)?;
    let field = env.field_ofs(ATTACHED_FOR_CARRIER);
    spawn_for(env, a[0][0], 0.0, 0.0, carrier, ofs, t, carrier, field, 0.0)
}

marker_rule!(MARKER_DETACH_CARRIER, "marker_DetachCarrier", 0xec2c4760936a7771, &[1], 0, detach_carrier);
/// `marker_DetachCarrier(carrier)`: its carrier's marker left to fade
/// over `g_waypointsprite_deadlifetime`.
fn detach_carrier(env: &mut RuleEnv, a: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    let m = env.field(a[0][0], ATTACHED_FOR_CARRIER)?;
    let dead = env.global(G_DEADLIFETIME);
    env.call(F_DISOWN, &[ent(m), [dead, 0, 0]])?;
    done(env)
}

/// `marker_Kill(self.<k>)`.
fn kill_own(env: &mut RuleEnv, k: usize) -> anyhow::Result<()> {
    let m = env.field(me(env), k)?;
    env.call(F_KILL, &[ent(m)])?;
    Ok(())
}

/// `marker_Disown(self.<k>, waypointsprite_deadlifetime)`.
fn disown_own(env: &mut RuleEnv, k: usize) -> anyhow::Result<()> {
    let m = env.field(me(env), k)?;
    let dead = env.global(G_DEADLIFETIME);
    env.call(F_DISOWN, &[ent(m), [dead, 0, 0]])?;
    Ok(())
}

fn detach_own(env: &mut RuleEnv) -> anyhow::Result<()> {
    let e = me(env);
    env.call(F_DETACH, &[ent(e)])?;
    Ok(())
}

marker_rule!(MARKER_CLEAR_PERSONAL, "marker_ClearPersonal", 0xe15a2c77f372a61e, &[], 0, clear_personal);
/// `marker_ClearPersonal()`: the player's personal marker removed.
fn clear_personal(env: &mut RuleEnv, _: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    kill_own(env, DEPLOYED_PERSONAL)?;
    done(env)
}

marker_rule!(MARKER_CLEAR_OWNED, "marker_ClearOwned", 0x0edbe75c1bc51b63, &[], 0, clear_owned);
/// `marker_ClearOwned()`: its deployed, personal and attached markers
/// removed.
fn clear_owned(env: &mut RuleEnv, _: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    for k in [DEPLOYED_FIXED, DEPLOYED_PERSONAL, ATTACHED] {
        kill_own(env, k)?;
    }
    done(env)
}

marker_rule!(MARKER_PLAYER_DEAD, "marker_PlayerDead", 0xe83c111f087b78f0, &[], 0, player_dead);
/// `marker_PlayerDead()`: its attached and carrier markers left to fade.
fn player_dead(env: &mut RuleEnv, _: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    disown_own(env, ATTACHED)?;
    detach_own(env)?;
    done(env)
}

marker_rule!(MARKER_PLAYER_GONE, "marker_PlayerGone", 0x5e6f499420acb3cf, &[], 0, player_gone);
/// `marker_PlayerGone()`: a leaving player's deployed and attached
/// markers left to fade, its personal one removed, its carrier one
/// left to fade.
fn player_gone(env: &mut RuleEnv, _: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    disown_own(env, DEPLOYED_FIXED)?;
    kill_own(env, DEPLOYED_PERSONAL)?;
    disown_own(env, ATTACHED)?;
    detach_own(env)?;
    done(env)
}
