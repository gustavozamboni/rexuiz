//! The players' visibility (`server/player.qc`) and their frame's end
//! (`server/client.qc`).

use super::float;
use crate::vm::{Rule, RuleEnv, RuleRun, Vm};
use rexuiz_game::quakec::{sub, vlen};

/// `1 / 330` as FTEQCC folds `x / 330` into `x * (1 / 330)`.
const INV_330: f32 = 1.0 / 330.0;

/// `player_alpha` (`server/player.qc`): how visible player `plr` (an
/// akimbo ghost counts as its owner) is to `viewer` (or to whom a
/// spectating viewer follows), from 0.01 to 1, or -1 when not at all:
/// observers are seen only by themselves, spectators by no one, the
/// dead fully; a teammate sharing a clip group fades within 320 units;
/// then the plugins' `plugin_chain_player_alpha_mod` (invisibility,
/// cloaks, war fog...) have their say, and the player itself or a
/// flag carrier stays at 0.01 at least. Sending entities and the bots'
/// targeting call it. Switched by `sv_rust_player_alpha`.
pub(super) const PLAYER_ALPHA: Rule = Rule {
    function: "player_alpha",
    cvar: "sv_rust_player_alpha",
    code: 0x3e1bf317dd81402d,
    parms: &[1, 1],
    returns: 1,
    fields: &["classname", "deadflag", "clientcamera", "enemy", "clipgroup", "origin"],
    globals: &[],
    calls: &["akimbo_owner", "plugin_chain_player_alpha_mod", "plugin_player_is_carrier"],
    strings: &[],
    run: RuleRun::Acts(player_alpha),
};

/// `float(entity plr, entity viewer)`.
fn player_alpha(env: &mut RuleEnv, a: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    const CLASSNAME: usize = 0;
    const DEADFLAG: usize = 1;
    const CLIENTCAMERA: usize = 2;
    const ENEMY: usize = 3;
    const CLIPGROUP: usize = 4;
    const ORIGIN: usize = 5;
    const F_AKIMBO_OWNER: usize = 0;
    const F_ALPHA_MOD: usize = 1;
    const F_IS_CARRIER: usize = 2;
    let (plr, mut viewer) = (a[0][0], a[1][0]);
    let plr = env.call(F_AKIMBO_OWNER, &[[plr, 0, 0]])?[0];
    let mut alpha = 1.0f32;
    if env.field_is(plr, CLASSNAME, b"observer")? {
        return Ok(float(if plr == viewer { alpha } else { -1.0 }));
    } else if env.field_is(plr, CLASSNAME, b"spectator")? {
        return Ok(float(-1.0));
    }
    if env.field_true(plr, DEADFLAG)? {
        return Ok(float(alpha));
    }
    // `SPECTATOR_IS_SPECTATOR`: one following another sees what it sees.
    if env.field(viewer, CLIENTCAMERA)? != viewer {
        viewer = env.field(viewer, ENEMY)?;
    }
    let clipgroup = env.field_float(plr, CLIPGROUP)?;
    if Vm::truth(clipgroup.to_bits()) && clipgroup == env.field_float(viewer, CLIPGROUP)? && plr != viewer {
        let d = vlen(sub(env.field_vec(plr, ORIGIN)?, env.field_vec(viewer, ORIGIN)?));
        if d < 320.0 {
            alpha *= (d + 10.0) * INV_330;
        }
    }
    let mut seen = f32::from_bits(env.call(F_ALPHA_MOD, &[[plr, 0, 0], [viewer, 0, 0], [alpha.to_bits(), 0, 0]])?[0]);
    let kept = plr == viewer || Vm::truth(env.call(F_IS_CARRIER, &[[plr, 0, 0]])?[0]);
    if kept && seen < 0.01 {
        seen = 0.01;
    } else if seen <= 0.0 {
        seen = -1.0;
    }
    Ok(float(seen))
}

/// `PlayerPostThink`, the game's `client_post_think`
/// (`server/client.qc`), what ends a client's frame: a name with nothing
/// visible becomes "Empty Name"; an impulse goes to the map vote, the
/// player or the observer; a player's `player_post_think`; then its
/// buttons and moves, whose change (or death) resets its idle time.
/// Human players and spectators of a team, whose idle time can get them
/// moved or kicked (`sv_maxidle`, `sv_maxidle_forcespec`), are left to
/// the QuakeC code. Switched by `sv_rust_post_think`.
pub(super) const PLAYER_POST_THINK: Rule = Rule {
    function: "PlayerPostThink",
    cvar: "sv_rust_post_think",
    code: 0xd86506a7fde9d254,
    parms: &[],
    returns: 0,
    fields: &[
        "netname",
        "classname",
        "team",
        "impulse",
        "ltime",
        "button0",
        "button2",
        "button3",
        "button4",
        "button5",
        "movement",
        "buttons_old",
        "movement_old",
        "v_angle",
        "v_angle_old",
        "deadflag",
        "parm_idlesince",
    ],
    globals: &["self", "frametime", "map_finished", "time", "DEAD_NO", "BUTTON_HOOK", "BUTTON_USE"],
    calls: &["vm_strdecolorize", "vm_strreplace", "vm_strlen", "clienttype", "map_vote_impulse", "player_impulse", "spectator_impulse", "player_post_think"],
    strings: &["", " ", "\u{a0}", "\u{e0a0}", "Empty Name"],
    run: RuleRun::Acts(player_post_think),
};

/// `void(void)`.
fn player_post_think(env: &mut RuleEnv, _: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    const NETNAME: usize = 0;
    const CLASSNAME: usize = 1;
    const TEAM: usize = 2;
    const IMPULSE: usize = 3;
    const LTIME: usize = 4;
    /// `button0`, `button2` to `button5`: attack, jump, attack 2, zoom
    /// and crouch.
    const BUTTONS: [usize; 5] = [5, 6, 7, 8, 9];
    const MOVEMENT: usize = 10;
    const BUTTONS_OLD: usize = 11;
    const MOVEMENT_OLD: usize = 12;
    const V_ANGLE: usize = 13;
    const V_ANGLE_OLD: usize = 14;
    const DEADFLAG: usize = 15;
    const IDLESINCE: usize = 16;
    const G_SELF: usize = 0;
    const G_FRAMETIME: usize = 1;
    const G_MAP_FINISHED: usize = 2;
    const G_TIME: usize = 3;
    const G_DEAD_NO: usize = 4;
    /// Fields chosen at run time (`var .float`).
    const G_BUTTON_HOOK: usize = 5;
    const G_BUTTON_USE: usize = 6;
    const F_STRDECOLORIZE: usize = 0;
    const F_STRREPLACE: usize = 1;
    const F_STRLEN: usize = 2;
    const F_CLIENTTYPE: usize = 3;
    const F_MAP_VOTE_IMPULSE: usize = 4;
    const F_PLAYER_IMPULSE: usize = 5;
    const F_SPECTATOR_IMPULSE: usize = 6;
    const F_PLAYER_POST_THINK: usize = 7;
    const S_EMPTY: usize = 0;
    /// A space, a no-break space and Rexuiz's font's blank.
    const S_BLANKS: [usize; 3] = [1, 2, 3];
    const S_EMPTY_NAME: usize = 4;
    /// `VM_CLIENTTYPE_REAL`.
    const CLIENTTYPE_REAL: f32 = 1.0;
    let done = |env: &RuleEnv| Ok(Some([env.vm.globals[0]; 3]));
    let me = env.global(G_SELF);
    // A human whose idle time counts: the QuakeC code, before anything
    // is done.
    if env.global_true(G_FRAMETIME)
        && f32::from_bits(env.call(F_CLIENTTYPE, &[[me, 0, 0]])?[0]) == CLIENTTYPE_REAL
        && (env.field_is(me, CLASSNAME, b"player")? || env.field_float(me, TEAM)? < 0.0)
    {
        return Ok(None);
    }
    // A name with nothing to see.
    let mut name = env.call(F_STRDECOLORIZE, &[[env.field(me, NETNAME)?, 0, 0]])?;
    for blank in S_BLANKS {
        name = env.call(F_STRREPLACE, &[env.string(blank), env.string(S_EMPTY), name])?;
    }
    let seen = env.call(F_STRDECOLORIZE, &[name])?;
    if f32::from_bits(env.call(F_STRLEN, &[seen])?[0]) < 1.0 {
        let me = env.global(G_SELF);
        env.set_field(me, NETNAME, env.string(S_EMPTY_NAME)[0])?;
    }
    let me = env.global(G_SELF);
    if env.field_true(me, IMPULSE)? {
        if env.global_true(G_MAP_FINISHED) {
            env.call(F_MAP_VOTE_IMPULSE, &[])?;
        } else if env.field_is(me, CLASSNAME, b"player")? {
            env.call(F_PLAYER_IMPULSE, &[])?;
        } else if env.field_is(me, CLASSNAME, b"observer")? {
            env.call(F_SPECTATOR_IMPULSE, &[])?;
        }
        let me = env.global(G_SELF);
        env.set_field_float(me, IMPULSE, 0.0)?;
    }
    let me = env.global(G_SELF);
    if env.field_is(me, CLASSNAME, b"player")? {
        env.call(F_PLAYER_POST_THINK, &[])?;
    }
    // Its buttons and moves, to tell an idle client.
    let me = env.global(G_SELF);
    env.set_field_float(me, LTIME, env.global_float(G_TIME))?;
    let flag = |b: bool| if b { 1.0 } else { 0.0 };
    let field = |env: &RuleEnv, ofs: u32| -> anyhow::Result<f32> { Ok(f32::from_bits(env.field_by_ofs(me, ofs)?.unwrap_or(0))) };
    let movement = env.field_vec(me, MOVEMENT)?;
    let mut buttons = env.field_float(me, BUTTONS[0])?;
    for (k, weight) in BUTTONS.into_iter().zip([1.0, 2.0, 4.0, 8.0, 16.0]).skip(1) {
        buttons += weight * env.field_float(me, k)?;
    }
    buttons += 32.0 * field(env, env.global(G_BUTTON_HOOK))?;
    buttons += 64.0 * field(env, env.global(G_BUTTON_USE))?;
    buttons += 128.0 * flag(movement[0] < 0.0);
    buttons += 256.0 * flag(movement[0] > 0.0);
    buttons += 512.0 * flag(movement[1] < 0.0);
    buttons += 1024.0 * flag(movement[1] > 0.0);
    let v_angle = env.field_vec(me, V_ANGLE)?;
    if buttons != env.field_float(me, BUTTONS_OLD)?
        || movement != env.field_vec(me, MOVEMENT_OLD)?
        || v_angle != env.field_vec(me, V_ANGLE_OLD)?
        || env.field_float(me, DEADFLAG)? != env.global_float(G_DEAD_NO)
    {
        env.set_field_float(me, IDLESINCE, env.global_float(G_TIME))?;
    }
    env.set_field_float(me, BUTTONS_OLD, buttons)?;
    env.set_field_vec(me, MOVEMENT_OLD, movement)?;
    env.set_field_vec(me, V_ANGLE_OLD, v_angle)?;
    done(env)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_fade_constant_is_fteqccs() {
        assert_eq!(INV_330.to_bits(), 0x3b46980c);
    }
}
